// Khung trò chuyện của trợ lý: trạng thái theo các sự kiện `ai` của backend.
import test from 'node:test';
import assert from 'node:assert/strict';

globalThis.document = { documentElement: { dataset: {} } };
globalThis.window = {
  addEventListener() {},
  dispatchEvent() {},
  __TAURI_INTERNALS__: { transformCallback: () => 0, invoke: async () => null },
};
const { ai } = await import('../../src/lib/ai.svelte.js');

ai.cfg = { provider: 'custom', keep_chats: false, providers: { custom: { model: 'm', effort: '', base_url: 'http://localhost/v1', has_key: true } } };
const on = (kind, more) => ai.onEvent({ chat_id: ai.chatId, kind, ...more });
const last = () => ai.msgs[ai.msgs.length - 1];

test('đang thử lại: hiện tới sự kiện kế tiếp', async () => {
  await ai.send('câu 1');
  on('retry');
  assert.equal(last().retrying, true);
  on('retry');
  on('thinking');
  assert.deepEqual([last().retrying, last().thinking], [false, true]);
  on('retry');
  on('delta', { text: 'xong' });
  assert.equal(last().retrying, false);
  on('done', { stop_reason: 'stop', usage: null, notes: ['no_lookups'] });
  assert.deepEqual([last().text, last().notes, last().streaming, ai.busy], ['xong', ['no_lookups'], false, false]);
});

test('hết lượt thử lại thì chỉ còn dòng lỗi, câu trả lời trống thì vẫn còn chỗ để nói rõ', async () => {
  await ai.send('câu 2');
  on('retry');
  on('error', { message: 'quá tải' });
  assert.deepEqual([last().role, last().text, ai.busy], ['error', 'quá tải', false]);
  assert.equal(ai.msgs.at(-2).role, 'user');
  await ai.send('câu 3');
  on('done', { stop_reason: 'end_turn', usage: null });
  assert.deepEqual([last().role, last().text, last().retrying, last().notes], ['assistant', '', false, []]);
});
