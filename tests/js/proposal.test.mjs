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
  mockCall('ports_list', () => ({ uses: [{ port: 3000, proto: 'tcp', pid: 7, name: 'node.exe', reach: 'local', block: '' }] }));
  const row = async (started) => {
    mockCall('proc_lookup', () => [{ target: '7', pid: 7, name: 'node.exe', started }]);
    const [r] = await REVIEW_KINDS.dong_cong.load([{ key: '3000', label: '', port: 3000, reason: '' }], { at });
    return [r.checked, r.warn, !!r.blocked];
  };
  assert.deepEqual(await row(at - 1), [true, false, false]);
  assert.deepEqual(await row(at + 60_000), [false, true, false]);
});
