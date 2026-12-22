// Lần mở app đầu tiên (chưa lưu tuỳ chọn nào): theo Windows rồi nhớ luôn. Tệp riêng vì storage.js xét việc này lúc nạp module.
import test from 'node:test';
import assert from 'node:assert/strict';

const m = new Map();
globalThis.localStorage = {
  get length() { return m.size; },
  key: (i) => [...m.keys()][i] ?? null,
  getItem: (k) => m.get(k) ?? null,
  setItem: (k, v) => m.set(k, String(v)),
};
globalThis.matchMedia = () => ({ matches: true }); // Windows đang ở chế độ Sáng
Object.defineProperty(globalThis, 'navigator', { value: { languages: ['vi-VN', 'en-US'] }, configurable: true });

test('lần mở đầu tiên nhớ ngay theme và ngôn ngữ của Windows', async () => {
  const { prefs } = await import('../../src/lib/prefs.svelte.js');
  const { i18n } = await import('../../src/lib/i18n.svelte.js');
  await i18n.init();
  assert.equal(prefs.theme, 'light');
  assert.equal(document.documentElement.dataset.theme, 'light');
  assert.equal(i18n.locale, 'vi');
  assert.deepEqual([m.get('theme'), m.get('ui:locale')], ['light', '"vi"'], 'lần sau có khoá khác trong bộ nhớ thì vẫn giữ');
});
