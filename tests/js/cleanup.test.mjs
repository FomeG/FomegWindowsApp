// Trang Dọn dẹp (src/lib/cleanup.svelte.js) và popup đề xuất dọn: số liệu đến sớm, quét lại giữ lựa chọn, mục đang đo.
import test from 'node:test';
import assert from 'node:assert/strict';

const answers = new Map();
const calls = [];
const handlers = new Map(); // tên sự kiện -> hàm nhận của app
const callbacks = [];
globalThis.window = {
  addEventListener() {},
  dispatchEvent() {},
  __TAURI_INTERNALS__: {
    transformCallback: (fn) => callbacks.push(fn) - 1,
    invoke: async (cmd, args) => {
      if (cmd === 'plugin:event|listen') return handlers.set(args.event, callbacks[args.handler]).size;
      calls.push([cmd, args]);
      return answers.has(cmd) ? answers.get(cmd)(args) : null;
    },
  },
};
const emit = (event, payload) => handlers.get(event)?.({ event, payload });
const { cleanup } = await import('../../src/lib/cleanup.svelte.js');
const { REVIEW_KINDS } = await import('../../src/lib/reviewKinds.js');
const { toasts } = await import('../../src/lib/toasts.svelte.js');
const { hiddenOf } = await import('../../src/lib/format.js');

const count = (cmd) => calls.filter(([c]) => c === cmd).length;
const reset = () => { calls.length = 0; toasts.list.length = 0; };
const old = () => { cleanup.scannedAt = Date.now() - 26 * 60_000; };
const GB = 1024 ** 3;
const item = (id, paths, more = {}) => ({ id, name: id, group: 'temp', note: '', safety: 'safe', default_on: false, pending: false, error: null, bytes: GB, files: 3, recent_bytes: 0, recent_files: 0, newest: 0, paths, parts: paths.map(() => ({ kind: '', bytes: GB / paths.length, files: 1, recent_bytes: 0, recent_files: 0 })), ...more });
let seq = 0;
let machine = [];
answers.set('cleanup_scan', () => ({ id: ++seq, admin: true, system_drive: 'C:', took_ms: 1, items: structuredClone(machine) }));
answers.set('cleanup_apply', ({ items }) => ({ results: items.map((id) => ({ id, removed: 1, bytes: 5, skipped: 0, kept_recent: 0 })), items: [], took_ms: 1 }));

test('mục đo xong trước khi có câu trả lời của lần quét vẫn được nhận', async () => {
  answers.set('cleanup_scan', () => {
    const id = ++seq;
    emit('cleanup_item', { scan: id, item: item('big', ['C:\\big'], { bytes: 42 * GB }) });
    emit('cleanup_item', { scan: id - 1, item: item('small', ['C:\\s'], { bytes: 99 * GB }) }); // của lần quét trước
    return { id, admin: true, system_drive: 'C:', took_ms: 1, items: [item('big', ['C:\\big'], { bytes: 0, pending: true }), item('small', ['C:\\s'], { bytes: 0, pending: true })] };
  });
  await cleanup.scan();
  assert.deepEqual(cleanup.items.map((x) => [x.id, x.pending, x.bytes / GB]), [['big', false, 42], ['small', true, 0]]);
  emit('cleanup_item', { scan: seq, item: item('small', ['C:\\s'], { bytes: GB }) });
  assert.equal(cleanup.pendingCount, 0);
});

test('quét lại giữ phần đã chọn theo đường dẫn, không theo số thứ tự', async () => {
  answers.set('cleanup_scan', () => ({ id: ++seq, admin: true, system_drive: 'C:', took_ms: 1, items: structuredClone(machine) }));
  machine = [item('app', ['C:\\a', 'C:\\b', 'C:\\c']), item('two', ['C:\\x', 'C:\\y']), item('gone', ['C:\\g', 'C:\\h'])];
  await cleanup.scan();
  const by = (id) => cleanup.items.find((x) => x.id === id);
  cleanup.setParts(by('app'), new Set([1, 2]));
  cleanup.setParts(by('two'), new Set([0]));
  cleanup.setParts(by('gone'), new Set([0]));
  machine = [item('app', ['C:\\0', 'C:\\B', 'C:\\c']), item('two', ['C:\\X']), item('gone', ['C:\\h'])];
  await cleanup.scan();
  assert.deepEqual([...cleanup.selected(by('app'))], [1, 2]);
  machine = [item('app', ['C:\\0', 'C:\\1', 'C:\\b', 'C:\\c']), item('two', ['C:\\X']), item('gone', ['C:\\h'])];
  await cleanup.scan();
  assert.deepEqual([...cleanup.selected(by('app'))], [2, 3]);
  assert.ok(cleanup.chosen.has('two') && !cleanup.parts.has('two'), 'chỉ còn thư mục đã chọn: cả mục');
  assert.ok(!cleanup.chosen.has('gone'), 'thư mục đã chọn không còn: không tự chuyển sang thư mục khác');
});

test('trước khi hỏi dọn: lần quét cũ thì quét lại, không quét được thì không hỏi', async () => {
  reset();
  assert.equal(await cleanup.fresh(), true);
  assert.equal(count('cleanup_scan'), 0);
  old();
  assert.equal(await cleanup.fresh(), true);
  assert.equal(count('cleanup_scan'), 1);
  old();
  const ok = answers.get('cleanup_scan');
  answers.set('cleanup_scan', () => { throw 'Đang có một lượt quét khác.'; });
  assert.equal(await cleanup.fresh(), false);
  assert.equal(toasts.list.at(-1).kind, 'error');
  // hộp thoại mở quá lâu: không xoá theo số cũ, và không nói là đã quét lại
  reset();
  assert.ok((await cleanup.clean(['app'])).get('app').error);
  assert.deepEqual([count('cleanup_apply'), toasts.list.map((x) => x.kind)], [0, ['error']]);
  // popup của trợ lý: không quét được thì không cho dọn theo số cũ
  const rows = await REVIEW_KINDS.don_dep.load([{ key: 'app', label: 'app', reason: '' }]);
  assert.deepEqual([rows[0].blocked, rows[0].checked], ['Đang có một lượt quét khác.', false]);
  answers.set('cleanup_scan', ok);
  assert.equal((await REVIEW_KINDS.don_dep.load([{ key: 'app', label: 'app', reason: '' }]))[0].checked, true);
});

test('popup dọn: mục đo xong sau khi mở được cập nhật, tổng chưa đủ thì ghi "≥"', async () => {
  machine = [item('big', ['C:\\big'], { bytes: 0, pending: true }), item('small', ['C:\\s'])];
  await cleanup.scan();
  const K = REVIEW_KINDS.don_dep;
  const rows = await K.load([{ key: 'big', label: 'big', reason: '' }, { key: 'small', label: 'small', reason: '' }]);
  const o = { keepRecent: true };
  assert.match(K.summary(rows, o), /≥1/);
  emit('cleanup_item', { scan: seq, item: item('big', ['C:\\big'], { bytes: 42 * GB }) });
  assert.match(K.view(rows[0], o).side, /42/);
  assert.match(K.summary(rows, o), /43/);
  assert.doesNotMatch(K.summary(rows, o), /≥/);
  machine[0] = item('big', ['C:\\big'], { bytes: 0, pending: true });
  await cleanup.scan();
  emit('cleanup_item', { scan: seq, item: item('big', ['C:\\big'], { bytes: 0, files: 0 }) });
  assert.equal(K.view(rows[0], o).side, 'đã trống');
});

test('mục đã chọn mà bảng không hiện', () => {
  const a = { id: 'a' }, b = { id: 'b' };
  assert.deepEqual([...hiddenOf([a, b], [b])], ['a']);
  assert.equal(hiddenOf([], [b]).size, 0);
  assert.deepEqual([...hiddenOf([{ path: 'x' }], [{ id: 'y' }], (f) => f.path)], ['x']);
});
