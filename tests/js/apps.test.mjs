// Trang Ứng dụng (src/lib/apps.svelte.js): kết quả gỡ, dọn thư mục khi gỡ xong muộn, lựa chọn ở tab Còn sót lại, lượt đo, tổng dung lượng.
import test from 'node:test';
import assert from 'node:assert/strict';

const answers = new Map();
const calls = [];
const handlers = new Map(); // tên sự kiện -> hàm nhận của app
const callbacks = [];
const saved = new Map();
globalThis.localStorage = {
  getItem: (k) => (saved.has(k) ? saved.get(k) : null),
  setItem: (k, v) => saved.set(k, String(v)),
  removeItem: (k) => saved.delete(k),
};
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
const DAY = 864e5;
const app = (id, more = {}) => ({ id, kind: 'win32', name: id.split('|').pop(), publisher: '', version: '1', installed: 1, est_bytes: 0, location: '', location_gone: false, last_used: 0, usage_known: true, launches: 0, icon: '', command: '', can_uninstall: true, ...more });
const left = (path, more = {}) => ({ path, package: null, kind: 'folder', area: 'AppData\\Roaming', owner: 'X', reason: '', sure: true, shared: null, bytes: 10, files: 1, newest: 0, partial: false, ...more });
// việc gỡ dở của lần mở trước: một app đã mất, một app còn, một app vừa cập nhật (đổi mã), một việc quá cũ, một mục hỏng
const jobs = {
  'w|m64|Gone': { name: 'Gone', n: 2, at: Date.now() - DAY },
  'w|m64|Here': { name: 'Here', n: 1, at: Date.now() - DAY },
  's|New_1.0_x64__a': { name: 'Updated', n: 1, at: Date.now() - DAY },
  'w|m64|Old': { name: 'Old', n: 1, at: Date.now() - 9 * DAY },
  bad: null,
};
saved.set('apps:jobs', JSON.stringify(jobs));

const emit = (event, payload) => handlers.get(event)?.({ event, payload });
const { apps, isStale, leftId } = await import('../../src/lib/apps.svelte.js');
const { store } = await import('../../src/lib/store.svelte.js');
const { toasts } = await import('../../src/lib/toasts.svelte.js');

let machine = [app('w|m64|Here'), app('s|New_2.0_x64__a', { name: 'Updated' }), app('w|m64|A', { location: 'D:\\A' }), app('w|m64|Game', { location: 'D:\\Steam\\Game' })];
answers.set('apps_list', () => ({ apps: structuredClone(machine), took_ms: 1, store_error: null, usage_full: true, usage_since: 1 }));
answers.set('leftovers_delete', ({ items }) => items.map((f) => ({ path: f.path, ok: true })));
const reset = () => { calls.length = 0; toasts.list.length = 0; };
const count = (cmd) => calls.filter(([c]) => c === cmd).length;
const wait = (ms = 0) => new Promise((r) => setTimeout(r, ms));
const end = (id, state, more = {}) => emit('app_uninstall', { id, name: id.split('|').pop(), state, via: '', late: false, restart: false, error: null, took_ms: 1, ...more });
const folders = [{ path: 'C:\\data\\A', owner: 'A', shared: null, bytes: 7 }];
const jobsNow = () => Object.keys(JSON.parse(saved.get('apps:jobs')));

test('việc gỡ dở của lần mở trước: nhắc đúng app đã mất, một lần', async () => {
  apps.ensure();
  await wait();
  assert.deepEqual(toasts.list.map((x) => [x.kind, x.title.includes('Gone')]), [['info', true]]);
  assert.deepEqual(jobsNow(), []);
  toasts.list[0].action.run();
  assert.equal(apps.wantTab, 'left');
  assert.equal(count('leftovers_delete'), 0);
  reset();
  await apps.load();
  assert.equal(toasts.list.length, 0);
});

test('gỡ xong ngay thì dọn các thư mục đã chọn', async () => {
  reset();
  await apps.start(machine[2], folders);
  assert.deepEqual([apps.removing, jobsNow()], ['w|m64|A', ['w|m64|A']]);
  await assert.rejects(async () => apps.start(machine[3]));
  end('w|m64|A', 'removed', { restart: true });
  await wait();
  assert.deepEqual([apps.removing, jobsNow(), count('leftovers_delete'), apps.leftStale], ['', [], 1, true]);
  assert.equal(toasts.list[0].details.length, 2, 'thư mục đã dọn + cần khởi động lại');
  assert.ok(!apps.list.some((a) => a.id === 'w|m64|A'));
});

test('gỡ xong muộn (Steam, trình duyệt) thì hỏi, không tự xoá', async () => {
  reset();
  const asked = [];
  store.confirm = async (o) => asked.push(o) > 1;
  await apps.start(machine[3], folders, { permanent: true });
  end('w|m64|Game', 'waiting', { via: 'Steam' });
  assert.deepEqual([apps.removing, apps.waiting.get('w|m64|Game')], ['', { name: 'Game', via: 'Steam' }]);
  // nhả lượt gỡ: gỡ được app khác trong lúc chờ
  await apps.start(machine[0]);
  end('w|m64|Here', 'kept');
  assert.equal(toasts.list.at(-1).kind, 'error');
  end('w|m64|Game', 'removed', { late: true });
  await wait();
  assert.equal(count('leftovers_delete'), 0);
  assert.deepEqual([apps.waiting.size, jobsNow()], [0, []]);
  const offer = toasts.list.at(-1);
  offer.action.run();
  await wait();
  assert.equal(count('leftovers_delete'), 0, 'người dùng chọn Huỷ');
  assert.deepEqual(asked[0].items.map((x) => x.label), ['C:\\data\\A']);
  offer.action.run();
  await wait();
  assert.deepEqual(calls.filter(([c]) => c === 'leftovers_delete').map(([, a]) => a.permanent), [true]);
});

test('huỷ, thôi chờ, hết hạn: không xoá gì và quên việc khi hết hạn', async () => {
  reset();
  await apps.start(machine[0], folders);
  end('w|m64|Here', 'detached');
  assert.deepEqual([apps.removing, apps.waiting.size, toasts.list.at(-1).kind, jobsNow()], ['', 0, 'info', ['w|m64|Here']]);
  end('w|m64|Here', 'expired', { late: true });
  end('w|m64|Here', 'removed', { late: true }); // không còn thư mục nào được nhớ
  await wait();
  assert.deepEqual([count('leftovers_delete'), jobsNow()], [0, []]);
  answers.set('apps_uninstall', () => { throw 'không chạy được'; });
  await assert.rejects(async () => apps.start(machine[0], folders));
  answers.delete('apps_uninstall');
  assert.deepEqual([apps.removing, jobsNow()], ['', []]);
});

test('Còn sót lại: quét lại giữ lựa chọn của người dùng, kể cả khi một lần quét sót mục', async () => {
  reset();
  let found = [left('C:\\a'), left('C:\\b', { sure: false }), left('C:\\c'), left('C:\\d', { sure: false }), left('C:\\i', { kind: 'info' })];
  answers.set('leftovers_scan', () => ({ items: structuredClone(found), took_ms: 1, removed_known: 1, windowsapps_error: null, incomplete: false }));
  const chosen = () => [...apps.leftChosen].sort();
  await apps.scanLeft();
  assert.deepEqual([chosen(), apps.leftStale], [['C:\\a', 'C:\\c'], false]);
  apps.pickLeft(['C:\\a'], false);
  apps.pickLeft(['C:\\b', 'C:\\d'], true);
  const all = found;
  found = [left('C:\\c')];
  await apps.scanLeft();
  found = all;
  found[3].shared = 'App khác'; // app vừa cài nhận thư mục này: không giữ dấu tích cũ
  await apps.scanLeft();
  assert.deepEqual(chosen(), ['C:\\b', 'C:\\c']);
});

test('Còn sót lại: gỡ xong một app trong lúc đang dọn vẫn báo đủ kết quả', async () => {
  reset();
  store.confirm = async () => ({ ok: true, checked: false });
  let release;
  answers.set('leftovers_delete', ({ items }) => new Promise((r) => (release = () => r(items.map((f) => ({ path: f.path, ok: f.path !== 'C:\\c', error: f.path === 'C:\\c' ? 'đang dùng' : undefined }))))));
  const busy = apps.cleanLeft();
  await wait();
  assert.equal(apps.leftBusy, true);
  end('w|m64|Zed', 'removed');
  await apps.scanLeft(); // không quét khi đang dọn
  assert.equal(count('leftovers_scan'), 0);
  release();
  await busy;
  assert.deepEqual([apps.left.map(leftId), toasts.list.map((x) => x.kind), apps.leftStale], [['C:\\a', 'C:\\c', 'C:\\d', 'C:\\i'], ['success', 'success', 'error'], true]);
});

test('đo dung lượng: Làm mới đo lại từ đầu, số cũ còn hiện; rời trang thì không đo', async () => {
  reset();
  machine = [app('w|m64|S', { location: 'D:\\Steam', est_bytes: 5 }), app('w|m64|Game', { location: 'D:\\Steam\\Game' }), app('w|m64|Twin', { location: 'd:\\steam\\game', est_bytes: 3 }), app('w|m64|No', { est_bytes: 2 }), app('w|m64|Lost', { location: 'D:\\Lost', location_gone: true, est_bytes: 999 })];
  let done = [];
  answers.set('apps_measure', () => new Promise((r) => done.push(r)));
  apps.sizes.clear();
  await apps.load({ quiet: true });
  assert.deepEqual(calls.at(-1)[1].paths, ['D:\\Steam', 'd:\\steam\\game'], 'mỗi thư mục một lần, bỏ thư mục không còn');
  const gen = calls.at(-1)[1].gen;
  assert.equal(apps.total(), 5 + 3 + 2);
  emit('app_size', { gen, path: 'D:\\Steam\\Game', bytes: 40, files: 1, done: true });
  emit('app_size', { gen, path: 'D:\\Steam', bytes: 100, files: 1, done: true });
  assert.equal(apps.total(), 100 + 2, 'game nằm trong thư mục Steam chỉ tính một lần');
  await apps.load({ force: true });
  assert.equal(count('apps_measure_stop'), 0, 'lượt cũ đã báo hết');
  assert.deepEqual([count('apps_measure'), apps.measuring, apps.total()], [2, 2, 102]);
  await apps.load({ force: true });
  assert.deepEqual([count('apps_measure_stop'), count('apps_measure')], [1, 3]);
  emit('app_size', { gen, path: 'D:\\Steam', bytes: 1, files: 1, done: true }); // của lượt cũ
  await wait(2);
  emit('app_size', { gen: gen + 3, path: 'D:\\Steam', bytes: 1, files: 1, done: true });
  const cur = calls.at(-1)[1].gen;
  emit('app_size', { gen: cur, path: 'D:\\Steam', bytes: 60, files: 1, done: true });
  done.forEach((r) => r());
  await wait();
  assert.deepEqual([apps.measuring, apps.sizes.has('d:\\steam\\game'), apps.total()], [0, false, 60 + 2]);
  // mở lại trang: chỉ đo thư mục chưa có số hoặc đã quá 10 phút
  apps.sizes.get('d:\\steam').at -= 11 * 60_000;
  apps.pause();
  await apps.load({ quiet: true });
  assert.equal(count('apps_measure'), 3, 'trang đã đóng');
  apps.ensure();
  await wait();
  assert.deepEqual([count('apps_measure'), apps.size(machine[0]).bytes], [4, 60]);
  assert.deepEqual(apps.size(machine[4]), { bytes: 0, measured: false, gone: true });
});

test('mất trình gỡ: hỏi rồi mới bỏ khỏi danh sách; gói thiếu bản cài thì chỉ chỉ cách làm', async () => {
  reset();
  machine = [app('w|m64|Dead', { broken: 'gone' }), app('w|m64|Vc', { broken: 'setup' }), app('w|m64|Ok')];
  await apps.load({ quiet: true });
  answers.set('apps_remove_entry', () => { machine = machine.filter((a) => a.id !== 'w|m64|Dead'); return { name: 'Dead', backup: 'C:\\data\\dead.reg' }; });
  let asked = 0;
  const ask = async (id, yes) => {
    store.confirm = async () => { asked++; return yes; };
    apps.uninstall(apps.list.find((a) => a.id === id));
    await wait();
  };
  await ask('w|m64|Vc', true);
  assert.deepEqual([asked, count('apps_remove_entry'), toasts.list.map((x) => x.kind)], [0, 0, ['warn']]);
  await ask('w|m64|Dead', false);
  assert.deepEqual([asked, count('apps_remove_entry'), apps.list.length], [1, 0, 3]);
  toasts.list.length = 0;
  await ask('w|m64|Dead', true);
  assert.deepEqual(calls.find(([c]) => c === 'apps_remove_entry')[1], { id: 'w|m64|Dead' });
  assert.deepEqual([apps.list.map((a) => a.id), toasts.list.map((x) => x.kind), apps.leftStale], [['w|m64|Vc', 'w|m64|Ok'], ['success'], true]);
  assert.ok(toasts.list[0].details.some((x) => x.includes('dead.reg')));
  assert.equal(count('apps_uninstall'), 0);
});

test('lâu không dùng: không biết thì không tính, chưa thấy thì chỉ tới nơi lịch sử bắt đầu', () => {
  const now = 1000 * DAY;
  const full = { usageFull: true, usageSince: now - 200 * DAY };
  const old = app('a', { installed: now - 300 * DAY });
  const stale = (a, h = full) => isStale(a, h, now, 90);
  assert.equal(stale(old), true);
  assert.equal(stale({ ...old, usage_known: false }), false);
  assert.equal(stale(old, { ...full, usageSince: now - 30 * DAY }), false);
  assert.equal(stale(old, { ...full, usageSince: 0 }), false);
  assert.equal(stale(old, { ...full, usageFull: false }), false);
  assert.equal(stale({ ...old, installed: now - DAY }), false);
  assert.equal(stale({ ...old, launches: 3 }), false);
  assert.equal(stale({ ...old, last_used: now - 91 * DAY }, { usageFull: false, usageSince: 0 }), true);
});
