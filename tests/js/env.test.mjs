// Trang Biến môi trường: bản nháp + thay đổi từ chương trình khác (src/lib/env.svelte.js)
import test from 'node:test';
import assert from 'node:assert/strict';

const { env, rebase, splitEntries } = await import('../../src/lib/env.svelte.js');
const l = (s) => s.split(' ').filter(Boolean);
const run = (base, draft, cur) => rebase(l(base), l(draft), l(cur)).join(' ');

test('áp phần đã sửa lên danh sách mới', () => {
  assert.equal(run('A B C', 'A C', 'A B C P Q'), 'A C P Q', 'bỏ B, giữ mục trình cài đặt vừa thêm');
  assert.equal(run('A B C', 'A X B C', 'P A B C'), 'P A X B C', 'mục mới nằm sau mục đứng trước nó');
  assert.equal(run('A B', 'X A B', 'A B P'), 'X A B P');
  assert.equal(run('A B C', 'C B A', 'A P B C'), 'C P B A', 'giữ thứ tự đã sắp, mục lạ đứng yên');
  assert.equal(run('A B C', 'A B C X', 'A C'), 'A C X', 'mục bị chương trình khác bỏ thì không quay lại');
  assert.equal(run('A B', 'A B X', 'A B x\\'), 'A B x\\', 'cả hai cùng thêm: một bản');
  assert.equal(run('A B A', 'A B', 'A B A P'), 'A B P', 'mục trùng: bỏ bản sau');
  assert.equal(run('A B', 'A Y', 'A B P'), 'A Y P', 'sửa tại chỗ = bỏ rồi thêm');
  assert.equal(run('A B', '', 'A B P'), 'P');
  assert.equal(run('A B', 'A B', 'P'), 'P');
  // hoàn tác một thay đổi cũ: base = sau, draft = trước
  assert.equal(run('A X', 'A B X', 'A X P'), 'A B X P');
});

test('dán nhiều thư mục thành nhiều mục', () => {
  assert.deepEqual(splitEntries('C:\\a;C:\\b'), ['C:\\a', 'C:\\b']);
  assert.deepEqual(splitEntries(' C:\\a \r\n\r\nC:\\b;'), ['C:\\a', 'C:\\b']);
  assert.deepEqual(splitEntries(' ; '), []);
});

const variable = (name, value, list = true) => ({ id: `user:${name.toLowerCase()}`, scope: 'user', name, value, list, entries: list ? value.split(';').map((raw) => ({ raw, expanded: raw })) : [] });

test('bản nháp: giữ theo từng biến, tự mất khi trở lại như cũ', () => {
  const v = variable('Path', 'A;B');
  const t = variable('EDITOR', 'vim', false);
  env.vars = [v, t];
  env.edit(v, { rows: [...env.rowsOf(v), env.newRow('C')] });
  env.edit(t, { text: 'code' });
  assert.deepEqual([env.drafts.size, env.rowsOf(v).length, env.textOf(t)], [2, 3, 'code']);
  env.edit(v, { rows: env.rowsOf(v).slice(0, 2) });
  env.edit(t, { text: 'vim' });
  assert.equal(env.drafts.size, 0);
});
