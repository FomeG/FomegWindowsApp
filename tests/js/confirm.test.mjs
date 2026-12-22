// Bấm xác nhận trong popup đề xuất: lệnh gửi đi đúng những hàng đã tích, và mỗi hàng nhận đúng kết quả của nó. Backend giả.
import test from 'node:test';
import assert from 'node:assert/strict';

const answers = new Map();
const calls = [];
globalThis.window = {
  addEventListener() {},
  dispatchEvent() {},
  __TAURI_INTERNALS__: { transformCallback: () => 0, invoke: async (cmd, args) => (calls.push([cmd, args]), answers.has(cmd) ? answers.get(cmd)(args) : null) },
};
const { REVIEW_KINDS } = await import('../../src/lib/reviewKinds.js');
const { store } = await import('../../src/lib/store.svelte.js');

const sent = (cmd) => calls.filter(([c]) => c === cmd).map(([, args]) => args);
/** Kết quả của mỗi hàng: true, hoặc câu lỗi. */
const outcome = (map) => Object.fromEntries([...map].map(([k, v]) => [k, v.ok || v.error]));

test('xoá: gửi các đường dẫn đã tích và đúng cách xoá, lỗi của từng thư mục về đúng hàng', async () => {
  answers.set('du_lookup', ({ paths }) => paths.map((path) => ({ path, exists: true, is_dir: true, size: 1, files: 1 })));
  answers.set('du_delete_paths', ({ paths }) => paths.map((path) => ({ path, ok: !/khoa/i.test(path), error: /khoa/i.test(path) ? 'đang mở' : null })));
  const rows = await REVIEW_KINDS.xoa.load([{ path: 'D:\\Cache\\A', reason: '' }, { path: 'D:\\Cache\\Khoa', reason: '' }, { path: 'D:\\Giu', reason: '' }]);
  const res = await REVIEW_KINDS.xoa.run(rows.slice(0, 2), {});
  assert.deepEqual(outcome(res), { 'd:\\cache\\a': true, 'd:\\cache\\khoa': 'đang mở' });
  await REVIEW_KINDS.xoa.run(rows.slice(0, 1), { permanent: true });
  assert.deepEqual(sent('du_delete_paths'), [{ paths: ['D:\\Cache\\A', 'D:\\Cache\\Khoa'], permanent: false }, { paths: ['D:\\Cache\\A'], permanent: true }]);
});

test('dọn dẹp: đúng các mục đã tích của lần quét này, mục không có kết quả thì báo', async () => {
  const item = (id) => ({ id, name: id, group: 'temp', note: '', safety: 'safe', default_on: true, pending: false, error: null, bytes: 9, files: 1, recent_bytes: 0, recent_files: 0, newest: 0, paths: [`D:\\${id}`], parts: [{ kind: '', bytes: 9, files: 1, recent_bytes: 0, recent_files: 0 }] });
  answers.set('cleanup_scan', () => ({ id: 7, admin: true, system_drive: 'C:', took_ms: 1, items: ['a', 'b', 'c'].map(item) }));
  answers.set('cleanup_apply', () => ({ results: [{ id: 'a', removed: 1, bytes: 9, skipped: 0, kept_recent: 0, error: null }], items: [], took_ms: 1 }));
  const rows = await REVIEW_KINDS.don_dep.load(['a', 'b', 'c'].map((key) => ({ key, label: key, reason: '' })));
  const res = outcome(await REVIEW_KINDS.don_dep.run(rows.slice(0, 2), { keepRecent: true }));
  const [args] = sent('cleanup_apply');
  assert.deepEqual([args.id, args.items, args.keepRecent], [7, ['a', 'b'], true]);
  assert.equal(res.a, true);
  assert.equal(typeof res.b, 'string');
});

test('tắt khởi động: chỉ tắt mục đã tích, mục Windows không cho tắt giữ lý do', async () => {
  const it = (name) => ({ id: `Run:${name}`, name, kind: 'Run', key1: '', command: '', file_path: '', publisher: '', on: true });
  answers.set('scan', () => ({ took_ms: 1, timings: [], warnings: [], startup: ['Zalo', 'Steam', 'Khac'].map(it), services: [] }));
  answers.set('toggle_items', ({ items }) => items.map((x) => (x.name === 'Steam' ? { id: x.id, ok: false, error: 'không đủ quyền' } : { id: x.id, ok: true, item: { ...x, on: false } })));
  const rows = await REVIEW_KINDS.tat_khoi_dong.load([{ key: 'zalo', label: 'Zalo', reason: '' }, { key: 'steam', label: 'Steam', reason: '' }]);
  const res = outcome(await REVIEW_KINDS.tat_khoi_dong.run(rows));
  assert.equal(res['Run:Zalo'], true);
  assert.match(res['Run:Steam'], /không đủ quyền/);
  const all = sent('toggle_items');
  assert.deepEqual([all.flatMap((a) => a.items.map((x) => x.name)), all.every((a) => a.on === false)], [['Zalo', 'Steam'], true]);
  assert.equal(store.startupById.get('Run:Khac').on, true);
});

test('dịch vụ: đổi kiểu và dừng đi bằng hai lệnh, mỗi dịch vụ đúng việc của nó', async () => {
  const svc = (key, start_type, state, more) => ({ id: `Svc:${key}|`, kind: 'Svc', key1: key, name: key, start_type, state, pid: state === 'running' ? 5 : 0, ...more });
  answers.set('scan', () => ({ took_ms: 1, timings: [], warnings: [], startup: [], services: [svc('A', 'auto', 'running'), svc('B', 'auto', 'running'), svc('Loi', 'auto', 'stopped'), svc('RpcSs', 'auto', 'running', { critical: true })] }));
  answers.set('service_set_mode', ({ names, mode }) => names.map((name) => (name === 'Loi' ? { name, ok: false, error: 'bị từ chối' } : { name, ok: true, start_type: mode })));
  answers.set('service_control', ({ names }) => names.map((name) => ({ name, ok: true, state: 'stopped' })));
  await store.scan({ quiet: true });
  const op = (name, what) => ({ key: `${name}:${what}`, name, op: what, label: name, reason: '' });
  const rows = await REVIEW_KINDS.dich_vu.load([op('A', 'demand'), op('Loi', 'demand'), op('B', 'stop'), op('RpcSs', 'stop')]);
  assert.deepEqual(rows.map((r) => !!r.blocked), [false, false, false, true]);
  const res = outcome(await REVIEW_KINDS.dich_vu.run(rows.filter((r) => !r.blocked)));
  assert.deepEqual([res['A:demand'], res['B:stop']], [true, true]);
  assert.match(res['Loi:demand'], /bị từ chối/);
  assert.deepEqual(sent('service_set_mode').map((a) => [a.names, a.mode]), [[['A', 'Loi'], 'demand']]);
  assert.deepEqual(sent('service_control').flatMap((a) => a.names), ['B']);
});

test('biến môi trường: các thao tác của một biến ghi một lần, không đè lên thay đổi của chương trình khác', async () => {
  const entry = (raw) => ({ raw, expanded: raw, exists: false, dup: false, other: false });
  const user = [
    { scope: 'user', name: 'Path', value: 'C:\\A;C:\\B', kind: 'expand', list: true, entries: ['C:\\A', 'C:\\B'].map(entry) },
    { scope: 'user', name: 'X', value: '1', kind: 'sz', list: false, entries: [] },
  ];
  answers.set('env_list', () => ({ vars: user, can_system: false, history: [], errors: {} }));
  answers.set('env_set', ({ name }) => ({ change: { id: 1 }, conflict: name === 'X' ? '2' : null }));
  const op = (name, what, value) => ({ key: `${name}:${what}:${value}`, scope: 'user', name, op: what, value, label: name, reason: '' });
  const rows = await REVIEW_KINDS.bien_moi_truong.load([op('path', 'remove', 'C:\\A'), op('path', 'add', 'C:\\C'), op('X', 'set', '3')]);
  const res = outcome(await REVIEW_KINDS.bien_moi_truong.run(rows));
  const all = sent('env_set');
  assert.deepEqual(all.map((a) => [a.scope, a.name, a.value, a.base]), [['user', 'Path', 'C:\\B;C:\\C', 'C:\\A;C:\\B'], ['user', 'X', '3', '1']]);
  assert.deepEqual(Object.values(res).map((v) => v === true), [true, true, false]);
});

test('gỡ cài đặt: chạy trình gỡ của đúng ứng dụng, chưa xoá thư mục nào; "xoá vĩnh viễn" không đi kèm khi không chọn thư mục', async () => {
  const { apps } = await import('../../src/lib/apps.svelte.js');
  const starts = [];
  const start = apps.start;
  apps.start = async (...a) => { starts.push(a); };
  answers.set('apps_related', () => [
    { path: 'D:\\Foo', package: null, kind: 'folder', area: 'x', owner: 'Foo', reason: '', sure: true, shared: null, bytes: 5, files: 1, newest: 0, partial: false },
    { path: 'C:\\Users', package: null, kind: 'info', area: 'x', owner: 'Foo', reason: 'dùng chung', sure: false, shared: null, bytes: 0, files: 0, newest: 0, partial: false },
  ]);
  const app = { id: 'w|m64|Foo', name: 'Foo', kind: 'win32' };
  const rows = await REVIEW_KINDS.go_cai.load([{ app }]);
  assert.deepEqual(rows.map((r) => [r.checked, !!r.blocked]), [[true, false], [false, true]]);
  assert.deepEqual(outcome(await REVIEW_KINDS.go_cai.run([rows[0]], { permanent: true })), { 'd:\\foo': true });
  await REVIEW_KINDS.go_cai.run([], { permanent: true });
  assert.deepEqual(starts, [
    [app, [{ path: 'D:\\Foo', owner: 'Foo', shared: null, bytes: 5 }], { permanent: true }],
    [app, [], { permanent: false }],
  ]);
  assert.equal(sent('leftovers_delete').length, 0);
  apps.start = start;
});
