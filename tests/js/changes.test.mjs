// "Thay đổi gần đây": hoàn tác tìm mục trong danh sách vừa quét rồi gọi lệnh bật / tắt thường
import test from 'node:test';
import assert from 'node:assert/strict';

const answers = new Map();
const calls = [];
globalThis.window = {
  addEventListener() {},
  dispatchEvent() {},
  __TAURI_INTERNALS__: { transformCallback: () => 0, invoke: async (cmd, args) => (calls.push([cmd, args]), answers.has(cmd) ? answers.get(cmd)(args) : null) },
};
const { store } = await import('../../src/lib/store.svelte.js');
const { toasts } = await import('../../src/lib/toasts.svelte.js');
const { changes } = await import('../../src/lib/changes.svelte.js');

const item = (id, on) => ({ id, name: id.split('|')[1].toUpperCase(), kind: id.split(':')[0], key1: 'k', command: '', file_path: '', on });
const svc = (key1, start_type, more = {}) => ({ id: `Svc:${key1.toLowerCase()}|`, kind: 'Svc', key1, name: `${key1}!`, start_type, state: 'stopped', pid: 0, ...more });
let machine;
let history;
answers.set('scan', () => ({ took_ms: 1, timings: [], warnings: [], ...structuredClone(machine) }));
answers.set('changes_list', () => structuredClone(history));
answers.set('toggle_items', ({ items, on }) => items.map((x) => {
  const it = machine.startup.find((m) => m.id === x.id);
  it.on = on;
  return { id: x.id, ok: true, item: { ...it } };
}));
answers.set('service_set_mode', ({ names, mode }) => names.map((name) => {
  if (name === 'Locked') return { name, ok: false, error: 'từ chối' };
  const s = machine.services.find((m) => m.key1 === name);
  s.start_type = mode;
  return { name, ok: true, service: { ...s } };
}));
const step = (kind, key, before, after) => ({ kind, key, before, after });
const did = (cmd) => calls.filter(([c]) => c === cmd).map(([, a]) => a);
async function start(m, h) {
  machine = m;
  history = h;
  await store.scan();
  await changes.load();
  calls.length = 0;
  toasts.list.length = 0;
}

test('một mục: bật lại đúng mục, dịch vụ trở lại đúng kiểu khởi động cũ', async () => {
  await start({ startup: [item('Run:k|a', false)], services: [svc('Bits', 'demand'), svc('Clip_1a2b', 'disabled', { per_user: true })] }, [
    { id: 3, at: 3, steps: [step('svc', 'clip', 'auto', 'disabled')] },
    { id: 2, at: 2, steps: [step('svc', 'Bits', 'delayed', 'demand')] },
    { id: 1, at: 1, steps: [step('item', 'Run:k|a', 'on', 'off')] },
  ]);
  for (const c of [...changes.list]) await changes.undo(c);
  assert.equal(machine.startup[0].on, true);
  assert.deepEqual(machine.services.map((s) => s.start_type), ['delayed', 'auto']);
  assert.deepEqual(did('service_set_mode').map((a) => a.names[0]), ['Clip_1a2b', 'Bits'], 'bản theo lần đăng nhập vẫn tìm ra bằng tên gốc');
  assert.equal(did('scan').length, 3, 'quét lại trước khi đổi');
  assert.ok(changes.list.every((c) => !changes.left(c).length), 'hoàn tác rồi thì không bấm được nữa');
});

test('mục đã đổi ở nơi khác, đã mất hoặc lịch sử có mã lạ: không gọi lệnh nào', async () => {
  await start({ startup: [item('Run:k|a', false)], services: [svc('Bits', 'demand')] }, [
    { id: 1, at: 1, steps: [step('item', 'Run:k|a', 'on', 'off')] },
    { id: 2, at: 2, steps: [step('item', 'Run:k|mất', 'on', 'off')] },
    { id: 3, at: 3, steps: [step('svc', 'Bits', 'auto', 'disabled')] },
  ]);
  machine.startup[0].on = true; // Task Manager bật lại sau lần quét của app
  assert.equal(changes.left(changes.list[0]).length, 1);
  for (const c of [...changes.list]) await changes.undo(c);
  assert.equal(did('toggle_items').length + did('service_set_mode').length, 0);
  assert.equal(toasts.list.filter((x) => x.kind === 'warn').length, 3);
});

test('đổi hàng loạt: hỏi một lần, đặt lại từng mục về kiểu cũ của nó, báo mục lỗi và mục bỏ qua', async () => {
  await start({ startup: [], services: [svc('A', 'demand'), svc('B', 'demand'), svc('C', 'auto'), svc('Locked', 'demand')] }, [
    { id: 1, at: 1, steps: [step('svc', 'A', 'auto', 'demand'), step('svc', 'B', 'delayed', 'demand'), step('svc', 'C', 'auto', 'demand'), step('svc', 'Locked', 'auto', 'demand')] },
  ]);
  const answer = (yes) => { const n = setInterval(() => { if (store.confirmState) { clearInterval(n); asked = store.confirmState.items; store.confirmState.resolve(yes); } }, 2); };
  let asked;
  answer(false);
  await changes.undo(changes.list[0]);
  assert.equal(did('service_set_mode').length, 0);
  answer(true);
  await changes.undo(changes.list[0]);
  assert.deepEqual(asked.map((x) => x.label), ['A!', 'B!', 'Locked!']);
  assert.deepEqual(did('service_set_mode').map((a) => [a.names, a.mode]), [[['A', 'Locked'], 'auto'], [['B'], 'delayed']]);
  assert.deepEqual(machine.services.map((s) => s.start_type), ['auto', 'delayed', 'auto', 'demand']);
  const last = toasts.list.at(-1);
  assert.equal(last.kind, 'warn');
  assert.ok(last.details.some((d) => d.startsWith('Locked!: từ chối')) && last.details.length === 2, last.details.join(' | '));
});

test('câu mô tả và lọc theo trang', async () => {
  await start({ startup: [item('Run:k|a', false), { ...item('Service:bits|', false), key1: 'Bits' }], services: [svc('Bits', 'demand'), svc('X', 'demand')] }, [
    { id: 3, at: 3, steps: [step('svc', 'X', 'auto', 'demand'), step('svc', 'Bits', 'auto', 'demand')] },
    { id: 2, at: 2, steps: [step('svc', 'X', 'auto', 'demand')] },
    { id: 1, at: 1, steps: [step('item', 'Run:k|a', 'on', 'off')] },
  ]);
  assert.deepEqual(changes.forPage('services').map((c) => c.id), [3, 2]);
  assert.deepEqual(changes.forPage('startup').map((c) => c.id), [3, 1], 'dịch vụ không có trong trang Khởi động thì không kể ở đó');
  assert.deepEqual(changes.list.map((c) => changes.text(c)), ['2 dịch vụ → Thủ công', 'X!: Tự động → Thủ công', 'Tắt A']);
});
