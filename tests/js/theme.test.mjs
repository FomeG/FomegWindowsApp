import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const css = readFileSync(new URL('../../src/app.css', import.meta.url), 'utf8');
const vars = (block) => Object.fromEntries([...block.matchAll(/--([\w-]+):\s*(#[0-9a-f]{6})\b/gi)].map((m) => [m[1], m[2]]));
const dark = vars(css.slice(css.indexOf("[data-theme='dark'] {"), css.indexOf("[data-theme='light'] {")));
const light = { ...dark, ...vars(css.slice(css.indexOf("[data-theme='light'] {"), css.indexOf('/* ===== Base'))) };

const lum = (hex) => {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const contrast = (a, b) => {
  const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
};

test('chữ mờ và công tắc tắt đủ tương phản ở cả hai theme', () => {
  for (const [name, v] of [['tối', dark], ['sáng', light]]) {
    for (const bg of ['bg', 'sidebar', 'panel', 'panel-2', 'row-hover', 'row-odd']) {
      for (const fg of ['muted', 'faint']) assert.ok(contrast(v[fg], v[bg]) >= 4.5, `${name}: --${fg} trên --${bg} chỉ ${contrast(v[fg], v[bg]).toFixed(2)}`);
    }
    for (const bg of ['bg', 'panel', 'row-hover']) assert.ok(contrast(v['switch-off'], v[bg]) >= 3, `${name}: --switch-off trên --${bg} chỉ ${contrast(v['switch-off'], v[bg]).toFixed(2)}`);
    assert.ok(contrast('#ffffff', v['switch-off']) >= 3, `${name}: núm công tắc`);
  }
});
