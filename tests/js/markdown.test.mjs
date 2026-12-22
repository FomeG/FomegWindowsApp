import test from 'node:test';
import assert from 'node:assert/strict';

const { parseActionBlocks } = await import('../../src/lib/markdown.js');
const { ACTION_KINDS } = await import('../../src/lib/aiActions.js');
const { REVIEW_KINDS } = await import('../../src/lib/reviewKinds.js');

const FENCE = '```';
const items = (kind, body) => parseActionBlocks(`${FENCE}${kind}\n${body}\n${FENCE}`).flatMap((b) => b.items);

test('mỗi loại đề xuất đọc được dòng mẫu và có bộ xử lý trong popup', () => {
  const samples = {
    xoa: ['D:\\a\\b', { path: 'D:\\a\\b' }],
    dong_cong: ['cổng 5173', { port: 5173 }],
    don_dep: ['cache:google chrome', { key: 'cache:google chrome' }],
    tat_khoi_dong: ['Spotify', { name: 'Spotify' }],
    dich_vu: ['SysMain: thu_cong', { name: 'SysMain', op: 'demand' }],
    ket_thuc: ['chrome.exe', { target: 'chrome.exe' }],
    bien_moi_truong: ['user PATH -= C:\\Old\\bin', { scope: 'user', name: 'PATH', op: 'remove', value: 'C:\\Old\\bin' }],
  };
  assert.deepEqual(Object.keys(samples).sort(), Object.keys(ACTION_KINDS).sort(), 'loại mới cần thêm dòng mẫu ở đây');
  for (const [kind, [target, want]] of Object.entries(samples)) {
    assert.ok(REVIEW_KINDS[kind], `${kind}: thiếu bộ xử lý ở reviewKinds.js`);
    const [x] = items(kind, `${target} | lý do`);
    assert.partialDeepStrictEqual(x, { ...want, reason: 'lý do' });
  }
});

test('bỏ dòng hỏng và dòng trùng', () => {
  assert.equal(items('xoa', 'D:\\a\\b | rác\nd:\\A\\B | trùng\n\nD:\\c | rác').length, 2);
  assert.equal(items('dong_cong', '99999 | sai\nabc | sai').length, 0);
  assert.equal(items('dich_vu', 'SysMain: xoa_luon | sai').length, 0);
});
