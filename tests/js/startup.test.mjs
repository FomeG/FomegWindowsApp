// Trang Khởi động / Dịch vụ / Dọn dẹp: lần quét chạy song song với thao tác, đọc lại danh sách, thông báo theo trạng thái thật.
import test from 'node:test';
import assert from 'node:assert/strict';

const answers = new Map();
const calls = [];
globalThis.window = {
  addEventListener() {},
  dispatchEvent() {},
  __TAURI_INTERNALS__: { transformCallback: () => 0, invoke: async (cmd, args) => (calls.push(cmd), answers.has(cmd) ? answers.get(cmd)(args) : null) },
};
const { store } = await import('../../src/lib/store.svelte.js');
const { toasts } = await import('../../src/lib/toasts.svelte.js');
const { cleanup } = await import('../../src/lib/cleanup.svelte.js');
const { REVIEW_KINDS } = await import('../../src/lib/reviewKinds.js');
const { win } = await import('../../src/lib/win.svelte.js');

const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const count = (cmd) => calls.filter((c) => c === cmd).length;
const item = (id, on, more = {}) => ({ id, name: id, kind: 'Run', key1: '', command: '', file_path: '', on, ...more });
const svc = (name, start_type, state, more = {}) => ({ id: `Svc:${name}|`, kind: 'Svc', key1: name, name: name.toUpperCase(), start_type, state, pid: state === 'running' ? 9 : 0, ...more });
// "máy": lệnh scan đọc ngay lúc gọi rồi trả lời sau `slow` ms, như backend thật
let machine;
let slow = 30;
answers.set('scan', async () => {
  const r = structuredClone(machine);
  await wait(slow);
  return { took_ms: 1, timings: [], warnings: ['cảnh báo'], ...r };
});
answers.set('toggle_items', async ({ items, on }) => {
  await wait(5);
  return items.map((x) => {
    const it = machine.startup.find((m) => m.id === x.id);
    it.on = on;
    return { id: x.id, ok: true, item: { ...it } };
  });
});
const last = () => toasts.list.at(-1);
const reset = () => { calls.length = 0; toasts.list.length = 0; };

test('tắt một mục trong lúc quét: không bật ngược lại, quét thêm đúng một lần', async () => {
  machine = { startup: [item('a', true), item('b', true)], services: [] };
  await store.scan();
  reset();
  const scan = store.scan({ quiet: true });
  assert.equal(store.scan({ quiet: true }), scan, 'gọi lúc đang quét thì chờ chung');
  await store.toggle([store.startupById.get('a')], false);
  await scan;
  assert.equal(store.startupById.get('a').on, false);
  assert.equal(count('scan'), 2);
  assert.ok(!toasts.list.some((x) => x.kind === 'warn'), 'tự quét thì không báo lại cảnh báo');

  // bấm liên tục: vẫn chỉ quét hai lần, mục vừa bấm giữ đúng trạng thái đang hiện
  reset();
  const again = store.scan({ quiet: true });
  let on = false;
  let done = false;
  again.then(() => (done = true));
  while (!done) { on = !on; await store.toggle([store.startupById.get('b')], on); await wait(3); }
  assert.equal(count('scan'), 2);
  assert.equal(store.startupById.get('b').on, on);
});

test('đọc lại: gỡ app lúc đang quét thì quét lại, danh sách mới thì không quét thừa', async () => {
  machine = { startup: [item('a', true), item('gone', true)], services: [] };
  reset();
  const scan = store.scan({ quiet: true });
  await wait(5);
  machine.startup = [item('a', true)];
  await store.rescan();
  await scan;
  assert.deepEqual(store.startup.map((x) => x.id), ['a']);
  assert.equal(count('scan'), 2);
  store.freshen();
  assert.equal(count('scan'), 2, 'vừa đọc xong');
  store.scannedAt = Date.now() - 10 * 60_000;
  store.freshen();
  await store.scan({ quiet: true });
  assert.equal(count('scan'), 3);
  assert.ok(Date.now() - store.scannedAt < 1000);
});

test('popup đề xuất đối chiếu với Windows lúc này', async () => {
  machine = { startup: [item('Zalo', false)], services: [svc('fax', 'demand', 'stopped')] };
  await store.scan({ quiet: true });
  machine = { startup: [item('Zalo', true), item('Mới', true)], services: [svc('fax', 'demand', 'running')] };
  const ask = (target) => ({ key: target.toLowerCase(), label: target, reason: '' });
  const rows = await REVIEW_KINDS.tat_khoi_dong.load([ask('Zalo'), ask('Mới')]);
  assert.deepEqual(rows.map((r) => [r.label, r.checked]), [['Zalo', true], ['Mới', true]]);
  const [s] = await REVIEW_KINDS.dich_vu.load([{ key: 'fax', name: 'fax', op: 'stop', label: 'fax', reason: '' }]);
  assert.equal(s.blocked, '');
});

test('đổi kiểu khởi động: thông báo và hàng theo điều Windows trả về', async () => {
  machine = { startup: [], services: [svc('spooler', 'auto', 'running'), svc('my', 'auto', 'running'), svc('cb_1a2b', 'demand', 'stopped', { per_user: true })] };
  await store.scan({ quiet: true });
  const of = (n) => store.services.find((s) => s.key1 === n);
  // bị từ chối: hàng theo lần đọc lại, không theo lúc trước khi bấm
  answers.set('service_set_mode', () => [{ name: 'spooler', ok: false, error: 'nhóm khởi động', service: svc('spooler', 'demand', 'running') }]);
  reset();
  await store.setMode([of('spooler')], 'delayed');
  assert.equal(of('spooler').start_type, 'demand');
  assert.deepEqual([last().kind, last().details], ['error', ['SPOOLER: nhóm khởi động']]);
  // tắt hẳn mà chưa dừng
  store.confirm = async () => true;
  answers.set('service_set_mode', () => [{ name: 'my', ok: true, service: svc('my', 'disabled', 'stopping', { pid: 9 }) }]);
  await store.setMode([of('my')], 'disabled');
  assert.deepEqual([last().kind, last().details.length], ['success', 1]);
  // dịch vụ riêng của từng tài khoản: nói rõ khi nào có hiệu lực
  answers.set('service_set_mode', () => [{ name: 'cb_1a2b', ok: true, service: svc('cb_1a2b', 'auto', 'stopped', { per_user: true }) }]);
  await store.setMode([of('cb_1a2b')], 'auto');
  assert.equal(last().details.length, 1);
  assert.equal(store.scannedAt, 0, 'trang Khởi động chưa có dòng này: lần mở sau đọc lại');
});

test('dịch vụ dừng chậm: báo "vẫn đang dừng" rồi tự hỏi lại tới khi xong', async () => {
  machine = { startup: [], services: [svc('my', 'auto', 'running'), svc('ok', 'auto', 'running')] };
  await store.scan({ quiet: true });
  const my = () => store.services.find((s) => s.key1 === 'my');
  answers.set('service_control', () => [{ name: 'my', ok: true, service: svc('my', 'auto', 'stopping', { pid: 9 }) }]);
  reset();
  assert.equal(store.followMoving(), undefined, 'không có dịch vụ nào đang chuyển trạng thái');
  await store.control([my()], 'stop');
  assert.equal(last().kind, 'info');
  let asked;
  answers.set('service_states', ({ names }) => ((asked = names), [{ name: 'my', state: 'stopped', pid: 0 }]));
  store.followMoving()(); // trang đóng ngay: không hỏi
  const stop = store.followMoving();
  await wait(1100);
  stop();
  assert.deepEqual(asked, ['my']);
  assert.equal(count('service_states'), 1);
  assert.deepEqual([my().state, my().pid], ['stopped', 0]);
  assert.equal(win.hidden, false);
});

test('mở trang từ Tổng quan: bộ lọc cũ không che danh sách', () => {
  Object.assign(store.servicesUi, { q: 'cũ', tab: 'stopped', start: 'disabled', third: true });
  store.openServices({ tab: 'running' });
  assert.deepEqual([store.page, store.servicesUi.q, store.servicesUi.tab, store.servicesUi.start, store.servicesUi.third], ['services', '', 'running', '', false]);
  Object.assign(store.startupUi, { q: 'cũ', onlyRunning: true, kinds: ['Run'] });
  store.openStartup({ tab: 'on' });
  assert.deepEqual([store.page, store.startupUi.q, store.startupUi.tab, store.startupUi.kinds.length, store.startupUi.onlyRunning], ['startup', '', 'on', 0, false]);
  store.startupUi.q = 'cũ';
  store.reveal('startup', 'a');
  assert.equal(store.startupUi.q, '');
});

test('dọn dẹp: lần quét đã cũ thì quét lại, không xoá theo số cũ', async () => {
  let id = 0;
  answers.set('cleanup_scan', async () => (await wait(10), { id: ++id, admin: true, took_ms: 1, items: [{ id: 'temp', name: 'Temp', group: 'temp', paths: ['x'], bytes: 5, files: 1, recent_bytes: 0, default_on: true, safety: 'safe' }] }));
  answers.set('cleanup_apply', () => ({ results: [{ id: 'temp', removed: 1, bytes: 5, skipped: 0, kept_recent: 0 }], items: [], took_ms: 1 }));
  const [a, b] = [cleanup.scan(), cleanup.scan()];
  assert.equal(a, b);
  await a;
  assert.equal(count('cleanup_scan'), 1);
  reset();
  cleanup.scannedAt = Date.now() - 26 * 60_000;
  assert.ok((await cleanup.clean(['temp'])).get('temp').error);
  assert.deepEqual([count('cleanup_scan'), count('cleanup_apply')], [1, 0]);
  assert.equal((await cleanup.clean(['temp'])).get('temp').error, undefined);
  assert.equal(count('cleanup_apply'), 1);
});
