// THIRD-PARTY-NOTICES.txt phải đúng với bộ thư viện đang dùng (so mã ghi trong tệp, không gọi cargo).
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { lockId } from '../../scripts/licenses.mjs';

const read = (p) => readFileSync(new URL(`../../${p}`, import.meta.url), 'utf8');

test('danh sách giấy phép khớp Cargo.lock và package-lock.json', () => {
  const at = /Package list: ([0-9a-f]{16})/.exec(read('THIRD-PARTY-NOTICES.txt'))?.[1];
  assert.equal(at, lockId(read('Cargo.lock'), read('package-lock.json')), 'thư viện đã đổi: chạy `npm run licenses`');
});

test('tăng phiên bản app không làm danh sách thành cũ, đổi thư viện thì có', () => {
  const cargo = read('Cargo.lock');
  const npm = read('package-lock.json');
  const id = lockId(cargo, npm);
  assert.equal(id, lockId(cargo.replace(/(name = "fomeg-windows-app"\r?\nversion = ")[^"]+/, '$19.9.9'), npm));
  assert.notEqual(id, lockId(cargo.replace(/(name = "serde"\r?\nversion = ")[^"]+/, '$19.9.9'), npm));
});

test('có đủ các phần không nằm trong Cargo / npm', () => {
  const text = read('THIRD-PARTY-NOTICES.txt');
  for (const n of ['RustWTM', 'Rust standard library', 'Microsoft Edge WebView2 SDK']) assert.ok(text.includes(`=== ${n}`), n);
});
