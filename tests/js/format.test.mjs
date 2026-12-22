import test from 'node:test';
import assert from 'node:assert/strict';

const { fmtBytes, fmtMB, fmtGB, fmtInt, fmtSecs, fmtMs, fmtBits, fold, haystack } = await import('../../src/lib/format.js');
const { i18n, guessLocale } = await import('../../src/lib/i18n.svelte.js');

test('cỡ tệp: lên đơn vị khi làm tròn đã đủ, không có dấu phân cách hàng nghìn', () => {
  assert.equal(fmtBytes(1023), '1023 B');
  assert.equal(fmtBytes(1024), '1,0 KB');
  assert.equal(fmtBytes(1_034_240), '1010 KB');
  assert.equal(fmtBytes(1_048_575), '1,0 MB', 'không phải 1024 KB');
  assert.equal(fmtBytes(5000 * 1024 ** 4), '5000 TB', 'hết đơn vị');
  assert.equal(fmtMB(1023.6), '1,0 GB');
  assert.equal(fmtMB(1010), '1010 MB');
  assert.equal(fmtGB(1863 * 1024 ** 3, 0), '1863 GB');
  assert.equal(fmtBits(124_990), '1,0 Mbps', 'không phải 1000 Kbps');
  assert.equal(fmtInt(12345), '12.345', 'số đếm vẫn có dấu phân cách');
});

test('thời gian viết theo ngôn ngữ', async () => {
  assert.equal(fmtSecs(430), '0,4 s');
  assert.equal(fmtSecs(9960), '10 s');
  assert.equal(fmtSecs(3100, true), '3,1 giây');
  assert.equal(fmtMs(12.34), '12,3 ms');
  await i18n.set('en', { persist: false });
  assert.equal(fmtSecs(430), '0.4 s');
  assert.equal(fmtBytes(1_034_240), '1010 KB');
  await i18n.set('vi', { persist: false });
});

test('tìm không cần dấu, và chữ có dấu dạng tách rời vẫn khớp', () => {
  assert.equal(fold('Tệp TẠM của Đức'), 'tep tam cua duc');
  assert.equal(fold('Tệp'.normalize('NFD')), 'tep');
  assert.equal(fold(null), '');
  const it = { name: 'Báo cáo lỗi Windows', publisher: 'Công ty A', command: 'C:\\A.EXE' };
  for (const q of ['bao cao', 'báo cáo', 'cong ty', 'c:\\a.exe']) assert.ok(haystack(it).includes(fold(q)), q);
});

test('lần mở đầu tiên: tiếng Việt cho máy có tiếng Việt hoặc đặt múi giờ Việt Nam', () => {
  assert.equal(guessLocale(['en-US', 'en'], 'Asia/Saigon'), 'vi');
  assert.equal(guessLocale(['en-US', 'vi-VN'], 'Europe/Paris'), 'vi');
  assert.equal(guessLocale(['vi'], ''), 'vi');
  assert.equal(guessLocale(['en-GB'], 'Asia/Bangkok'), 'en');
  assert.equal(guessLocale([], ''), 'en');
});
