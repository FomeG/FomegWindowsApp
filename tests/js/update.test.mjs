// Theme đã lưu, và lúc nào popup bản cập nhật tự hiện.
import test from 'node:test';
import assert from 'node:assert/strict';

const saved = new Map([['theme', 'light'], ['app:lastVersion', '"9.9.9"']]);
globalThis.localStorage = { getItem: (k) => saved.get(k) ?? null, setItem: (k, v) => saved.set(k, v), get length() { return 0; } };
globalThis.document = { documentElement: { dataset: { theme: 'dark' } }, querySelector: () => null };
let found = null;
globalThis.window = {
  addEventListener() {},
  __TAURI_INTERNALS__: { transformCallback: () => 0, invoke: async (cmd) => (cmd === 'update_check' ? found : cmd === 'update_info' ? { enabled: true, version: '1.0.0', repo: 'a/b' } : null) },
};
const { prefs } = await import('../../src/lib/prefs.svelte.js');
const { updater } = await import('../../src/lib/update.svelte.js');

test('theme sáng đã lưu: trang và prefs cùng sáng, bấm một lần là sang tối', () => {
  assert.deepEqual([prefs.theme, document.documentElement.dataset.theme], ['light', 'light']);
  prefs.toggleTheme();
  assert.deepEqual([prefs.theme, document.documentElement.dataset.theme, saved.get('theme')], ['dark', 'dark', 'dark']);
});

test('"Để sau" chỉ ẩn đúng bản đó và nhiều nhất một ngày; "Bỏ qua" không giấu bản sau', async (t) => {
  t.mock.timers.enable({ apis: ['Date', 'setTimeout'], now: 1_000_000 });
  updater.info = { enabled: true, version: '1.0.0', repo: 'a/b' };
  const auto = async (version) => {
    found = { version, current: '1.0.0', notes: '', date_ms: 0 };
    await updater.check();
    return updater.show;
  };
  assert.equal(await auto('1.0.1'), true);
  updater.later();
  assert.equal(updater.show, false);
  t.mock.timers.setTime(1_000_000 + 6 * 3600_000);
  assert.equal(await auto('1.0.1'), false, 'cùng bản, chưa hết một ngày');
  assert.equal(await auto('1.0.2'), true, 'bản mới hơn thì báo');
  updater.later();
  t.mock.timers.setTime(1_000_000 + 31 * 3600_000);
  assert.equal(await auto('1.0.2'), true, 'hết một ngày thì nhắc lại');
  updater.skip();
  assert.equal(updater.show, false);
  assert.equal(await auto('1.0.2'), false);
  assert.equal(await auto('1.0.3'), true, 'bỏ qua 1.0.2 thì 1.0.3 vẫn báo');
});
