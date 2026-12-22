// Trang Ổ cứng (src/lib/du.svelte.js): bắt đầu / đóng chồng nhau, kết quả đã mất, đo lại, quét lại giữ các thư mục đang mở.
import test from 'node:test';
import assert from 'node:assert/strict';

const answers = new Map();
const calls = [];
const handlers = [];
const events = {}; // tên sự kiện -> hàm nhận
answers.set('plugin:event|listen', ({ event, handler }) => ((events[event] = handlers[handler]), handler));
globalThis.document = { hidden: false, addEventListener() {}, documentElement: { dataset: {} } };
globalThis.window = {
  addEventListener() {},
  dispatchEvent() {},
  __TAURI_INTERNALS__: { transformCallback: (fn) => handlers.push(fn) - 1, invoke: async (cmd, args) => (calls.push([cmd, args]), answers.has(cmd) ? answers.get(cmd)(args) : null) },
};
const { du } = await import('../../src/lib/du.svelte.js');
const { win } = await import('../../src/lib/win.svelte.js');
const { toasts } = await import('../../src/lib/toasts.svelte.js');

const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const node = (id, name, more = {}) => ({ id, name, size: 10, alloc: 10, files: 1, dirs: 0, own_files: 0, own_size: 0, own_alloc: 0, mtime: 0, done: true, kids: 0, ...more });
const progress = (scan, root, more = {}) => ({ scan, root, files: 1, dirs: 1, bytes: 10, errors: 0, elapsed_ms: 1, done: true, cancelled: false, ...more });

// "backend": giữ một lần quét; cây cố định gốc -> A -> B
let current = null;
let seq = 0;
const TREE = { 0: ['', [1]], 1: ['A', [2]], 2: ['B', []] };
answers.set('du_progress', () => (current ? progress(current.id, current.root) : null));
answers.set('du_drives', () => []);
answers.set('du_exists', () => true);
answers.set('du_start', async ({ root }) => {
  const id = ++seq;
  await wait(root.startsWith('CHẬM') ? 40 : 5);
  if (root.includes('sai')) throw 'Không tìm thấy đường dẫn.';
  if (id !== seq) return null;
  current = { id, root };
  return progress(id, root);
});
answers.set('du_close', () => { seq++; current = null; });
answers.set('du_children', ({ scan, ids }) => {
  if (current?.id !== scan) return null;
  const base = scan * 100; // id của lần quét sau khác lần trước
  const path = (n) => (n === 0 ? current.root : n === 1 ? `${current.root}\\A` : `${current.root}\\A\\B`);
  return ids.map((id) => (id ? id - base : 0)).filter((n) => TREE[n]).map((n) => ({
    node: node(n ? base + n : 0, TREE[n][0], { kids: TREE[n][1].length }),
    path: path(n),
    children: TREE[n][1].map((c) => node(base + c, TREE[c][0], { kids: TREE[c][1].length })),
    more: 0,
  }));
});
const open = () => [...du.expanded].map((id) => du.paths.get(id)).sort();
const settle = () => wait(30);

test('gõ sai đường dẫn không làm mất kết quả đang hiện', async () => {
  await du.start('C:\\X');
  await settle();
  const id = du.scan;
  assert.equal(du.nodes.get(0).kids, 1);
  await du.start('C:\\sai');
  assert.deepEqual([du.scan, du.root, du.starting, toasts.list.at(-1).kind], [id, 'C:\\X', '', 'error']);
  await du.refresh();
  assert.equal(du.scan, id);
});

test('hai lần bắt đầu chồng nhau: lần bấm sau thắng, lần cũ trả lời muộn bị bỏ', async () => {
  const slow = du.start('CHẬM:\\Y');
  await wait(5);
  assert.equal(du.starting, 'CHẬM:\\Y');
  await du.start('C:\\Z');
  assert.deepEqual([du.root, du.starting], ['C:\\Z', '']);
  await slow;
  assert.deepEqual([du.root, du.scan === current.id], ['C:\\Z', true]);
});

test('đóng trong lúc đang mở thư mục chậm: không hiện lại', async () => {
  const slow = du.start('CHẬM:\\Y');
  await wait(5);
  await du.close();
  await slow;
  assert.deepEqual([du.scan, du.root, du.starting, current], [0, '', '', null]);
});

test('backend không còn lần quét này: đóng cây và nói rõ, không để lại cây chết', async () => {
  await du.start('C:\\X');
  await settle();
  toasts.list.length = 0;
  current = null;
  await du.refresh();
  assert.deepEqual([du.scan, du.nodes.size, toasts.list.length], [0, 0, 1]);
  // đã bị lần khác thay: theo lần đó, không báo
  await du.start('C:\\X');
  await settle();
  toasts.list.length = 0;
  current = { id: ++seq, root: 'D:\\Khác' };
  await du.refresh();
  await settle();
  assert.deepEqual([du.root, du.scan, toasts.list.length], ['D:\\Khác', seq, 0]);
});

test('quét lại đúng gốc cũ thì các thư mục đang mở được mở lại; gốc khác thì không', async () => {
  await du.start('C:\\X');
  await settle();
  const a = [...du.paths].find(([, p]) => p === 'C:\\X\\A')[0];
  du.expand(a);
  await settle();
  const b = [...du.paths].find(([, p]) => p === 'C:\\X\\A\\B')[0];
  du.expand(b);
  await settle();
  await du.start('C:\\X');
  await settle();
  assert.deepEqual(open(), ['C:\\X', 'C:\\X\\A', 'C:\\X\\A\\B']);
  assert.ok(![...du.expanded].includes(a), 'nút của lần quét mới');
  await du.start('C:\\W');
  await settle();
  assert.deepEqual(open(), ['C:\\W']);
});

test('đo lại một thư mục: một lần mỗi lúc, dừng được, không báo "chưa đo hết" khi người dùng tự dừng', async () => {
  const a = [...du.paths].find(([, p]) => p.endsWith('\\A'))[0];
  let free;
  answers.set('du_sync_paths', ({ paths }) => new Promise((r) => (free = () => r({ inexact: paths }))));
  const run = du.measure(a);
  await wait(1);
  assert.equal(du.measuring.id, a);
  assert.equal(await du.measure(a), null);
  assert.equal(calls.at(-1)[1].budget_s, 300);
  free();
  assert.deepEqual(await run, ['C:\\W\\A']);
  assert.equal(du.measuring, null);
  const again = du.measure(a);
  await wait(1);
  du.cancel();
  free();
  assert.deepEqual(await again, []);
});

test('tệp lớn nhất: chỉ hỏi khi đang xem, lấy lại sau khi xoá, bỏ khi quét chỗ khác', async () => {
  const asked = () => calls.filter(([c]) => c === 'du_biggest').length;
  let list = [{ path: 'C:\\X\\A\\to.iso', name: 'to.iso', dir: 1, size: 9, alloc: 9, mtime: 0 }];
  answers.set('du_biggest', ({ scan }) => (current?.id === scan ? { files: list } : null));
  await du.start('C:\\X');
  await settle();
  assert.deepEqual([asked(), du.big], [0, null]);
  du.setView('big');
  await settle();
  assert.deepEqual([asked(), du.big.files], [1, list]);
  // xoá từ danh sách này: mục trong danh sách tệp của thư mục (đối tượng khác, cùng tên) cũng mất, tổng giảm đúng một
  const a = [...du.paths].find(([, p]) => p === 'C:\\X\\A')[0];
  du.files.set(a, { total: 5, items: [{ name: 'to.iso' }, { name: 'b' }], loading: false });
  const gone = list[0];
  list = [];
  await du.deletedFile(a, gone);
  await settle();
  assert.deepEqual([du.big.files, du.files.get(a).items.map((f) => f.name), du.files.get(a).total], [[], ['b'], 4]);
  await du.deletedFile(a, gone); // không có trong danh sách: tổng giữ nguyên
  assert.equal(du.files.get(a).total, 4);
  du.setView('tree');
  await du.start('C:\\W');
  await settle();
  const n = asked();
  await du.refresh();
  assert.deepEqual([asked(), du.big, n], [n, null, n]);
});

test('không ai xem trang (rời trang, cửa sổ khuất): chỉ theo tiến độ, cây lấy lại một lần khi xem lại', async () => {
  win.init();
  await du.init();
  await du.start('C:\\X');
  await settle();
  const asked = () => calls.filter(([c]) => c === 'du_children').length;
  const tick = async (more) => { events.du({ payload: progress(du.scan, du.root, more) }); await settle(); };

  du.show(true);
  await settle();
  let n = asked();
  await tick({ done: false, files: 5 });
  assert.equal(asked(), n + 1);

  events.window_state({ payload: { hidden: true } });
  await tick({ done: false, files: 6 });
  await tick({ done: false, files: 7 });
  assert.deepEqual([asked(), du.progress.files], [n + 1, 7]);
  events.window_state({ payload: { hidden: false } });
  await settle();
  assert.equal(asked(), n + 2);

  du.show(false);
  await tick({ done: false, files: 8 });
  await tick({ files: 9 }); // quét xong lúc đang ở trang khác
  assert.deepEqual([asked(), du.progress.files, du.scanning], [n + 2, 9, false]);
  await du.changed(['C:\\X\\A']); // xoá từ trang khác vẫn cập nhật
  n = asked();
  await tick({});
  du.show(true);
  await settle();
  assert.equal(asked(), n + 1);
  du.show(false);
  du.show(true); // không có gì đổi: không hỏi lại
  await settle();
  assert.equal(asked(), n + 1);
});
