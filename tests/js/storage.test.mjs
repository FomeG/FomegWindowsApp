// src/lib/storage.js: cửa sổ có quyền Admin gửi tuỳ chọn cho backend giữ
import { test } from 'node:test';
import assert from 'node:assert/strict';

test('tuỳ chọn: chỉ gửi khi được gắn, bản gửi cuối luôn là bản mới nhất', async () => {
  const m = new Map();
  globalThis.localStorage = {
    get length() { return m.size; },
    key: (i) => [...m.keys()][i] ?? null,
    getItem: (k) => m.get(k) ?? null,
    setItem: (k, v) => m.set(k, String(v)),
  };
  const { setItem, snapshot, mirrorTo } = await import('../../src/lib/storage.js');
  setItem('theme', 'light');
  assert.deepEqual(snapshot(), { theme: 'light' });

  const sent = [];
  const waiting = [];
  mirrorTo((all) => { sent.push(all); return new Promise((r) => waiting.push(r)); });
  setItem('ui:a', '1');
  setItem('ui:a', '2');
  setItem('ui:a', '3');
  assert.equal(sent.length, 1, 'đang gửi thì gom lại');
  waiting.shift()();
  await new Promise((r) => setTimeout(r));
  assert.equal(sent.length, 2);
  assert.deepEqual(sent[1], { theme: 'light', 'ui:a': '3' });
  waiting.shift()();
  await new Promise((r) => setTimeout(r));
  assert.equal(sent.length, 2, 'không gửi thừa');
});
