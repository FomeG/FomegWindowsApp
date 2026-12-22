// Cây tiến trình: Windows dùng lại PID nên số của mẹ có thể đã thuộc chương trình khác
import test from 'node:test';
import assert from 'node:assert/strict';

const { buildRows, parentOf } = await import('../../src/lib/procview.js');

const proc = (pid, ppid, start_ms, name) => ({
  pid, ppid, start_ms, name, label: name, exe: '', lexe: '', hay: name.toLowerCase(), kind: 'background', cpu: 0, mem: 0, disk: 0, gpu: 0, thr: 1, hnd: 1,
});
const mapOf = (...list) => new Map(list.map((p) => [p.pid, p]));
const tree = (map, q = '') => buildRows(map, { mode: 'tree', q, chip: 'all', hideSys: false, sort: { key: 'pid', desc: false }, collapsed: new Set(), expanded: new Set(), windows: new Map(), now: 0 });

test('mẹ phải mở trước con, trừ System', () => {
  const m = mapOf(proc(4, 0, 500, 'System'), proc(8, 4, 400, 'Registry'), proc(20, 30, 1000, 'explorer.exe'), proc(30, 20, 2000, 'chrome.exe'));
  assert.equal(parentOf(m, m.get(30)).pid, 20);
  assert.equal(parentOf(m, m.get(20)), null);
  assert.equal(parentOf(m, m.get(8)).pid, 4);
  assert.equal(parentOf(m, m.get(4)), null);
});

test('PID của mẹ sang chính tiến trình con: nhánh không biến mất', () => {
  const m = mapOf(proc(20, 30, 1000, 'explorer.exe'), proc(30, 20, 2000, 'chrome.exe'), proc(40, 30, 3000, 'chrome.exe'));
  assert.deepEqual(tree(m).rows.map((r) => [r.pid, r.depth]), [[20, 0], [30, 1], [40, 2]]);
  assert.equal(tree(m, 'chrome').shown, 2);
});
