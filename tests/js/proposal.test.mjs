// Popup xem lại đề xuất kết thúc tiến trình / đóng cổng: đối chiếu với lúc trợ lý viết. Backend trả đúng dữ liệu của test.
import test from 'node:test';
import assert from 'node:assert/strict';

const answers = new Map();
const mockCall = (cmd, fn) => answers.set(cmd, fn);
globalThis.window = {
  addEventListener() {},
  dispatchEvent() {},
  __TAURI_INTERNALS__: { transformCallback: () => 0, invoke: async (cmd, args) => (answers.has(cmd) ? answers.get(cmd)(args) : null) },
};
const { REVIEW_KINDS } = await import('../../src/lib/reviewKinds.js');
const { freePorts } = await import('../../src/lib/procEnd.js');

test('kết thúc tiến trình: PID chỉ đúng khi còn là tiến trình trợ lý đã xem', async () => {
  const at = 1_000_000;
  const proc = (pid, name, started) => ({ target: String(pid), pid, name, exe: '', desc: '', mem: 1, children: 0, started });
  let answer = [];
  mockCall('proc_lookup', () => answer);
  const item = (pid, name = '') => ({ key: String(pid), label: `PID ${pid}`, target: String(pid), pid, name, reason: 'treo' });
  const load = async (items, found, review = { at }) => {
    answer = found;
    return (await REVIEW_KINDS.ket_thuc.load(items, review)).map((r) => [r.key, r.checked, !!r.blocked]);
  };
  assert.deepEqual(await load([item(5, 'node.exe')], [proc(5, 'node.exe', at - 10)]), [['node.exe', true, false]]);
  assert.deepEqual(await load([item(5)], [proc(5, 'WINWORD.EXE', at + 60_000)]), [['pid:5', false, true]]); // mở sau
  assert.deepEqual(await load([item(5, 'node.exe')], [proc(5, 'WINWORD.EXE', at - 10)]), [['pid:5', false, true]]); // tên khác
  assert.deepEqual(await load([item(5, 'node.exe')], [proc(5, 'node.exe', at - 10)], { at: 0 }), [['pid:5', false, true]]); // không rõ lúc viết
  // theo tên thì tiến trình mở sau vẫn tính; PID đã đổi chủ không kéo theo cả nhóm
  const word = { key: 'winword.exe', label: 'WINWORD.EXE', target: 'WINWORD.EXE', name: 'WINWORD.EXE', reason: '' };
  assert.deepEqual(await load([item(5, 'node.exe'), word], [proc(5, 'WINWORD.EXE', at + 60_000), { ...proc(5, 'WINWORD.EXE', at + 60_000), target: 'WINWORD.EXE' }]),
    [['winword.exe', true, false], ['pid:5', false, true]]);
});

test('đóng cổng: chương trình mở sau khi trợ lý viết thì không tích sẵn', async () => {
  const at = 1_000_000;
  const row = async (start_ms) => {
    mockCall('ports_list', () => ({ uses: [{ port: 3000, proto: 'tcp', pid: 7, name: 'node.exe', start_ms, reach: 'local', block: '' }] }));
    const [r] = await REVIEW_KINDS.dong_cong.load([{ key: '3000', label: '', port: 3000, reason: '' }], { at });
    return [r.checked, r.warn, !!r.blocked];
  };
  assert.deepEqual(await row(at - 1), [true, false, false]);
  assert.deepEqual(await row(at + 60_000), [false, true, false]);
});

test('kết thúc: gửi đúng các tiến trình đã hiện trong popup, cái đã thoát theo cha không phải lỗi', async () => {
  const proc = (pid, blocked) => ({ target: 'chrome.exe', pid, name: 'chrome.exe', exe: '', desc: '', mem: pid, children: 0, started: pid * 10, ...(blocked ? { blocked } : {}) });
  mockCall('proc_lookup', () => [proc(1), proc(2), proc(3, 'của app này')]);
  const item = { key: 'chrome.exe', label: 'chrome.exe', target: 'chrome.exe', name: 'chrome.exe', reason: '' };
  const rows = await REVIEW_KINDS.ket_thuc.load([item], { at: 1_000_000 });
  let sent;
  const run = async (res) => {
    mockCall('proc_kill', (args) => ((sent = args), res));
    return (await REVIEW_KINDS.ket_thuc.run(rows, { tree: true })).get('chrome.exe');
  };
  assert.deepEqual(await run([{ pid: 1, ok: true }, { pid: 2, ok: false, code: 'gone', error: 'x' }]), { ok: true });
  assert.deepEqual(sent, { targets: [{ pid: 1, start_ms: 10 }, { pid: 2, start_ms: 20 }], tree: true, ask: true });
  // chưa đóng (đang hỏi lưu): hàng còn đó để người dùng quyết, không báo xong
  assert.equal((await run([{ pid: 1, ok: false, code: 'open', error: 'x' }, { pid: 2, ok: false, code: 'open', error: 'x' }])).ok, false);
  assert.equal((await run([{ pid: 1, ok: true }, { pid: 2, ok: false, code: 'running', error: 'còn chạy' }])).ok, false);
  assert.equal((await run([{ pid: 1, ok: true }])).ok, false); // thiếu kết quả của một tiến trình
  assert.deepEqual(await run([{ pid: 1, ok: true, left: [{ pid: 9, code: 'own', error: '' }] }, { pid: 2, ok: true }]), { ok: true });
});

test('đề xuất bị cắt bớt vẫn hiện lý do của backend', async () => {
  mockCall('proc_lookup', () => [{ target: 'a.exe', pid: 0, name: '', exe: '', desc: '', mem: 0, children: 0, started: 0, blocked: 'Quá nhiều mục' }]);
  const [r] = await REVIEW_KINDS.ket_thuc.load([{ key: 'a.exe', label: 'a.exe', target: 'a.exe', name: 'a.exe', reason: '' }], { at: 1 });
  assert.equal(r.blocked, 'Quá nhiều mục');
});

test('giải phóng cổng: thành công là cổng đã trống', async () => {
  const use = (port, pid, more = {}) => ({ port, proto: 'tcp', pid, name: 'node.exe', start_ms: pid * 10, reach: 'local', block: '', ...more });
  const list = [use(3000, 7), use(5173, 7), use(8080, 8)];
  let reads, killed;
  const run = async (reading, res) => {
    reads = 0; killed = null;
    mockCall('ports_list', () => ({ uses: reading[Math.min(reads++, reading.length - 1)] }));
    mockCall('proc_kill', ({ targets }) => ((killed = targets), res));
    return [...(await freePorts(list))].map(([port, why]) => [port, !why]);
  };
  // một chương trình giữ hai cổng: kết thúc một lần
  assert.deepEqual(await run([list, []], [{ pid: 7, ok: true }, { pid: 8, ok: false, code: 'gone' }]), [[3000, true], [5173, true], [8080, true]]);
  assert.deepEqual(killed, [{ pid: 7, start_ms: 70 }, { pid: 8, start_ms: 80 }]);
  // chương trình đã tự thôi giữ cổng: không kết thúc gì
  assert.deepEqual(await run([[]], []), [[3000, true], [5173, true], [8080, true]]);
  assert.equal(killed, null);
  // không kết thúc được, và cổng bị giữ lại bởi bản vừa mở lại
  assert.deepEqual(await run([list, [use(3000, 9), use(8080, 8)]], [{ pid: 7, ok: true }, { pid: 8, ok: false, code: '', error: 'từ chối' }]),
    [[3000, false], [5173, true], [8080, false]]);
});

test('cổng của chương trình đã thoát: kết thúc tiến trình con người dùng đã thấy', async () => {
  const { ownersOf } = await import('../../src/lib/procEnd.js');
  const { endBlocked, procText } = await import('../../src/lib/ports.js');
  const kid = { pid: 23460, name: 'python.exe', start_ms: 5, block: '' };
  const gone = { proto: 'tcp', port: 8000, pid: 23456, name: '', start_ms: 0, block: 'gone', holders: [kid] };
  assert.equal(endBlocked(gone), null);
  assert.match(procText([gone]), /python\.exe \(23460\)/);
  assert.ok(endBlocked({ ...gone, holders: undefined }), 'không thấy tiến trình con thì không kết thúc được gì');
  assert.ok(endBlocked({ ...gone, holders: [{ ...kid, block: 'svchost' }] }));
  assert.deepEqual(ownersOf(gone), [kid]);
  const sent = [];
  let held = true;
  mockCall('ports_list', () => ({ uses: held ? [gone] : [] }));
  mockCall('proc_kill', ({ targets }) => {
    sent.push(...targets);
    held = false;
    return targets.map((x) => ({ pid: x.pid, ok: true }));
  });
  assert.deepEqual([...(await freePorts([gone]))], [[8000, '']]);
  assert.deepEqual(sent, [{ pid: 23460, start_ms: 5 }]);
});
