// Cuộc trò chuyện đã lưu: báo khi không lưu được, và không bao giờ tắt (= xoá hết) mà không hỏi. Backend trả đúng dữ liệu của test.
import test from 'node:test';
import assert from 'node:assert/strict';

const answers = new Map();
const calls = [];
globalThis.window = {
  addEventListener() {},
  dispatchEvent() {},
  __TAURI_INTERNALS__: {
    transformCallback: () => 0,
    invoke: async (cmd, args) => {
      calls.push(cmd);
      return answers.get(cmd)?.(args) ?? null;
    },
  },
};
const { ai } = await import('../../src/lib/ai.svelte.js');
const { store } = await import('../../src/lib/store.svelte.js');
const { toasts } = await import('../../src/lib/toasts.svelte.js');

const provider = { model: 'm', effort: '', base_url: '', has_key: true };
const cfg = (keep_chats) => ({ provider: 'custom', keep_chats, providers: { custom: provider } });
const chat = (id) => ({ id, title: id, updated_ms: 1, turns: 1 });

test('không lưu được: báo một lần, ghi lại tới khi lưu được', () => {
  ai.cfg = cfg(true);
  const warned = [];
  toasts.warn = (title) => warned.push(title);
  const done = (more) => ai.onEvent({ chat_id: ai.chatId, kind: 'done', stop_reason: 'end_turn', usage: null, ...more });
  done({ save_error: 'đầy ổ' });
  done({ save_error: 'đầy ổ' });
  assert.equal(warned.length, 1);
  assert.equal(ai.saveError, 'đầy ổ');
  ai.onEvent({ chat_id: ai.chatId, kind: 'error', message: 'mất mạng' }); // lượt lỗi không lưu gì: chưa biết đã lưu lại được chưa
  assert.equal(ai.saveError, 'đầy ổ');
  done();
  assert.equal(ai.saveError, '');
});

test('danh sách không đọc được khác với không có cuộc nào', async () => {
  answers.set('ai_chats_list', () => { throw 'bị khoá'; });
  await ai.loadChats();
  assert.equal(ai.chats, null);
  assert.match(ai.chatsError, /bị khoá/);
  answers.set('ai_chats_list', () => ({ chats: [chat('c1')], locked: 2 }));
  await ai.loadChats();
  assert.deepEqual([ai.chats.length, ai.chatsLocked, ai.savedCount, ai.chatsError], [1, 2, 3, '']);
});

test('tắt lưu luôn hỏi khi còn cuộc đã lưu hoặc không biết còn hay không', async () => {
  const asked = [];
  let agree = false;
  store.confirm = async (o) => { asked.push(o.message); return agree; };
  answers.set('ai_set_config', () => cfg(false));
  const off = async (list) => {
    ai.cfg = cfg(true);
    ai.chats = null;
    answers.set('ai_chats_list', list);
    asked.length = calls.length = 0;
    const changed = await ai.setKeepChats(false);
    return [changed, asked.length, calls.includes('ai_set_config')];
  };
  assert.deepEqual(await off(() => { throw 'bị khoá'; }), [false, 1, false]);
  assert.deepEqual(await off(() => ({ chats: [], locked: 1 })), [false, 1, false]);
  assert.deepEqual(await off(() => ({ chats: [chat('c1')], locked: 0 })), [false, 1, false]);
  assert.deepEqual(await off(() => ({ chats: [], locked: 0 })), [true, 0, true]);
  agree = true;
  assert.deepEqual(await off(() => { throw 'bị khoá'; }), [true, 1, true]);
  assert.deepEqual([ai.savedCount, ai.chatsError], [0, '']);
});
