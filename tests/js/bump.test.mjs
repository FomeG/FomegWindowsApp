// scripts/bump.mjs: thứ tự version, bản thử, và không sửa dở khi một tệp sai dạng
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { FILES, compare, next, plan } from '../../scripts/bump.mjs';

const real = () => Object.fromEntries(FILES.map((f) => [f, readFileSync(new URL(`../../${f}`, import.meta.url), 'utf8')]));
const at = (v) => {
  const f = real();
  const cur = JSON.parse(f['package.json']).version;
  f['package.json'] = f['package.json'].replace(`"version": "${cur}"`, `"version": "${v}"`);
  return f;
};

test('thứ tự version theo SemVer', () => {
  const order = ['0.3.9', '0.4.0-alpha', '0.4.0-beta', '0.4.0-beta.1', '0.4.0-beta.2', '0.4.0-beta.10', '0.4.0-rc.1', '0.4.0', '0.4.1', '0.10.0', '1.0.0'];
  for (let i = 0; i < order.length; i++) for (let j = 0; j < order.length; j++) assert.equal(Math.sign(compare(order[i], order[j])), Math.sign(i - j), `${order[i]} / ${order[j]}`);
});

test('patch / minor / major, kể cả từ bản thử', () => {
  const f = (v) => ['patch', 'minor', 'major'].map((k) => next(v, k));
  assert.deepEqual(f('0.3.1'), ['0.3.2', '0.4.0', '1.0.0']);
  assert.deepEqual(f('0.4.0-beta.2'), ['0.4.0', '0.4.0', '1.0.0']);
  assert.deepEqual(f('0.4.1-rc.1'), ['0.4.1', '0.5.0', '1.0.0']);
  assert.deepEqual(f('1.0.0-rc.1'), ['1.0.0', '1.0.0', '1.0.0']);
});

test('sửa đủ các tệp thật, giữ xuống dòng, link so sánh nối tiếp nhau qua bản thử', () => {
  const files = real();
  const a = plan(files, '9.0.0-beta.1', '2030-01-02');
  assert.deepEqual(Object.keys(a.out).sort(), [...FILES].sort());
  for (const f of FILES) assert.equal(a.out[f].includes('\r\n'), files[f].includes('\r\n'), f);
  for (const n of ['fomeg-windows-app', 'fomeg-windows-app-mcp']) assert.match(a.out['Cargo.lock'], new RegExp(`name = "${n}"\\r?\\nversion = "9\\.0\\.0-beta\\.1"`));
  assert.match(a.out['CHANGELOG.vi.md'], /^## \[Unreleased\]\r?\n\r?\n## \[9\.0\.0-beta\.1\] - 2030-01-02$/m);

  const b = plan({ ...files, ...a.out }, 'patch', '2030-01-03');
  assert.equal(b.to, '9.0.0');
  for (const f of ['CHANGELOG.md', 'CHANGELOG.vi.md']) {
    assert.match(b.out[f], /^\[unreleased\]: \S+\/compare\/v9\.0\.0\.\.\.HEAD\r?$/im);
    assert.match(b.out[f], /^\[9\.0\.0\]: \S+\/compare\/v9\.0\.0-beta\.1\.\.\.v9\.0\.0\r?$/m);
  }
});

test('version nhỏ hơn, bằng hoặc sai dạng bị từ chối', () => {
  const files = at('0.4.0-beta.2');
  for (const v of ['0.4.0-beta.1', '0.4.0-beta.2', '0.3.9']) assert.throws(() => plan(files, v, '2030-01-02'), /phải lớn hơn/, v);
  for (const v of [undefined, '', 'latest', '1.2', '01.2.3', '1.2.3-', '1.2.3-beta..1', '1.2.3-01', '1.2.3+b']) assert.throws(() => plan(files, v, '2030-01-02'), /Cách dùng/, String(v));
  assert.equal(plan(files, '0.4.0', '2030-01-02').to, '0.4.0');
});

test('một tệp sai dạng thì không có nội dung nào để ghi', () => {
  assert.throws(() => plan({ ...real(), 'mcp/Cargo.toml': '[package]\nname = "x"\n' }, '9.0.0', '2030-01-02'), /mcp\/Cargo\.toml/);
  assert.throws(() => plan({ ...real(), 'Cargo.lock': real()['Cargo.lock'].replace('name = "fomeg-windows-app-mcp"', 'name = "x"') }, '9.0.0', '2030-01-02'), /fomeg-windows-app-mcp/);
});
