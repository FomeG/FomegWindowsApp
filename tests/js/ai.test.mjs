// Khung trò chuyện của trợ lý: trạng thái theo các sự kiện `ai` của backend.
import test from 'node:test';
import assert from 'node:assert/strict';

globalThis.document = { documentElement: { dataset: {} } };
const sent = []; // đối số của các lần gọi ai_send
globalThis.window = {
  addEventListener() {},
  dispatchEvent() {},
  __TAURI_INTERNALS__: { transformCallback: () => 0, invoke: async (cmd, args) => (cmd === 'ai_send' && sent.push(args), null) },
};
const { ai } = await import('../../src/lib/ai.svelte.js');
const { store } = await import('../../src/lib/store.svelte.js');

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

test('lỗi: câu hỏi quay lại ô nhập, sửa rồi gửi là thay câu cũ; xoá trống rồi viết câu khác thì không', async () => {
  await ai.newChat();
  await ai.send('câu A');
  on('error', { message: 'mất mạng' });
  assert.equal(ai.draft, 'câu A');
  ai.draft = 'câu A sửa';
  await ai.send();
  assert.deepEqual([sent.at(-1).text, sent.at(-1).replaces, ai.draft], ['câu A sửa', 'câu A', '']);
  assert.deepEqual(ai.msgs.map((m) => m.role), ['user', 'assistant']);
  on('error', { message: 'mất mạng' });
  ai.draft = '';
  ai.draft = 'câu B';
  await ai.send();
  assert.equal(sent.at(-1).replaces, null);
  assert.deepEqual(ai.msgs.map((m) => m.role), ['user', 'error', 'user', 'assistant']);
  // đang gõ dở câu kế tiếp: không ghi đè
  ai.draft = 'câu C';
  on('error', { message: 'mất mạng' });
  assert.equal(ai.draft, 'câu C');
  assert.equal(ai.unanswered, 2);
  // đã có phần trả lời: ô nhập để trống cho câu hỏi tiếp
  await ai.send();
  on('delta', { text: 'Một nửa' });
  on('error', { message: 'mất mạng' });
  assert.deepEqual([ai.draft, ai.msgs.at(-2).text, last().role], ['', 'Một nửa', 'error']);
});

test('dừng giữa lúc tra cứu rồi thử lại: gửi lại dữ liệu trang dù đã sang trang khác', async () => {
  await ai.newChat();
  store.page = 'ports';
  await ai.send('cổng nào lạ?');
  assert.equal(sent.at(-1).ports, true);
  on('tool', { id: 't', name: 'ports', label: 'cổng', args: {}, phase: 'start' });
  on('delta', { text: 'Có ' });
  store.page = 'procs';
  await ai.cancel();
  assert.deepEqual([last().text, last().stop, last().tools[0].stopped, ai.draft, ai.unanswered], ['Có ', 'cancelled', true, '', -1]);
  on('done', { stop_reason: 'cancelled', usage: null });
  assert.equal(ai.unanswered, 0);
  await ai.retry();
  assert.deepEqual([sent.at(-1).ports, sent.at(-1).replaces, ai.msgs.length], [true, 'cổng nào lạ?', 2]);
  // dữ liệu tới model rồi: hỏi tiếp từ trang Cổng thì không gửi lại ngay
  on('done', { stop_reason: 'stop', usage: null });
  assert.equal(ai.unanswered, -1);
  store.page = 'ports';
  await ai.send('còn gì nữa?');
  assert.deepEqual([sent.at(-1).ports, sent.at(-1).replaces], [false, null]);
  on('done', { stop_reason: 'stop', usage: null });
});

test('đang bôi đen chữ thì chưa dựng lại câu trả lời, xong lượt thì đủ chữ', async () => {
  await ai.newChat();
  await ai.send('câu 1');
  const wait = () => new Promise((r) => setTimeout(r, 90));
  on('delta', { text: 'một ' });
  await wait();
  ai.hold(true);
  on('delta', { text: 'hai ' });
  await wait();
  assert.equal(last().text, 'một ');
  ai.hold(false);
  assert.equal(last().text, 'một hai ');
  ai.hold(true);
  on('delta', { text: 'ba' });
  on('done', { stop_reason: 'stop', usage: null });
  assert.equal(last().text, 'một hai ba');
  ai.hold(false);
});

test('tắt "Gửi dòng lệnh": câu hỏi mẫu không kèm dòng lệnh', async () => {
  const invoke = window.__TAURI_INTERNALS__.invoke;
  window.__TAURI_INTERNALS__.invoke = async (cmd, args) => (cmd === 'mask_secrets' ? `che:${args.text}` : invoke(cmd, args));
  assert.match(await ai.safeCommand('app.exe --x'), /không gửi/);
  ai.cfg = { ...ai.cfg, command_lines: true };
  assert.equal(await ai.safeCommand('app.exe --x'), 'che:app.exe --x');
  assert.equal(await ai.safeCommand(''), '');
  window.__TAURI_INTERNALS__.invoke = invoke;
});

test('đang trả lời mà bấm Cuộc trò chuyện mới: hỏi trước, không đồng ý thì giữ nguyên', async () => {
  const confirm = store.confirm;
  let answer = false;
  store.confirm = async () => answer;
  await ai.newChat();
  await ai.send('câu dài');
  const id = ai.chatId;
  await ai.startNew();
  assert.deepEqual([ai.chatId, ai.busy], [id, true]);
  answer = true;
  await ai.startNew();
  assert.deepEqual([ai.chatId === id, ai.busy, ai.msgs.length, ai.draft], [false, false, 0, '']);
  store.confirm = confirm;
});
