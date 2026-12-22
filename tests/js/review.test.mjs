// Popup xem lại đề xuất của trợ lý: phần logic của các bộ xử lý (reviewKinds.js), backend giả.
import test from 'node:test';
import assert from 'node:assert/strict';

const { REVIEW_KINDS } = await import('../../src/lib/reviewKinds.js');
const { env, applyOps } = await import('../../src/lib/env.svelte.js');

const entry = (raw, more) => ({ raw, expanded: raw.replace(/%win%/i, 'C:\\Windows'), exists: true, dup: false, other: false, ...more });
const path = (...entries) => {
  const list = entries.map((e) => (typeof e === 'string' ? entry(e) : e));
  return { scope: 'user', name: 'Path', value: list.map((e) => e.raw).join(';'), list: true, entries: list };
};
const remove = (value) => ({ op: 'remove', value });
const gone = (raw) => entry(raw, { exists: false });

test('Path: bỏ mục trùng thì giữ bản đầu', () => {
  assert.equal(applyOps(path('C:\\T', 'C:\\O', 'C:\\T'), [remove('C:\\T')]), 'C:\\T;C:\\O');
  assert.equal(applyOps(path('C:\\A', 'C:\\T\\', 'c:\\t', '%win%', 'C:\\Windows'), [remove('C:\\T'), remove('C:\\Windows')]), 'C:\\A;C:\\T\\;%win%');
  // hai dòng cùng bỏ một thư mục, mỗi dòng một cách viết
  assert.equal(applyOps(path('C:\\T', 'C:\\T\\', 'c:\\t'), [remove('C:\\T\\'), remove('c:\\t')]), 'C:\\T');
});

test('Path: một bản, thư mục đã mất hoặc đã có trong Path hệ thống thì bỏ hẳn', () => {
  assert.equal(applyOps(path('C:\\T', 'C:\\O'), [remove('c:\\t\\')]), 'C:\\O');
  assert.equal(applyOps(path(gone('C:\\T'), 'C:\\O', gone('C:\\T\\')), [remove('C:\\T')]), 'C:\\O');
  assert.equal(applyOps(path(entry('C:\\T', { other: true }), 'C:\\O', entry('C:\\T', { other: true, dup: true })), [remove('C:\\T')]), 'C:\\O');
});

test('biến môi trường: nhiều thao tác trên một biến áp theo thứ tự', () => {
  const set = (value) => ({ op: 'set', value });
  assert.equal(applyOps(path('C:\\A'), [set('C:\\B;C:\\C'), { op: 'add', value: 'C:\\D' }, remove('C:\\B')]), 'C:\\C;C:\\D');
  assert.equal(applyOps(null, [{ op: 'add', value: 'C:\\D' }]), 'C:\\D');
  assert.equal(applyOps({ ...path(), name: 'X', value: '1', list: false }, [set('2;')]), '2;');
  assert.equal(applyOps(path('C:\\A'), [{ op: 'del' }]), null);
});

test('biến môi trường: mục cần xem kỹ không được tích sẵn', async () => {
  const v = path('C:\\Dup', 'C:\\Live', gone('C:\\Gone'), 'C:\\Dup');
  env.load = async () => {};
  env.find = () => v;
  const row = async (op, value) => (await REVIEW_KINDS.bien_moi_truong.load([{ key: 'k', scope: 'user', name: 'Path', op, value, label: '', reason: '' }]))[0];
  const flags = ({ checked, warn, blocked }) => [checked, warn, !!blocked];
  assert.deepEqual(flags(await row('remove', 'C:\\Dup')), [true, false, false]);
  assert.match((await row('remove', 'C:\\Dup')).sub, /1/);
  assert.deepEqual(flags(await row('remove', 'C:\\Gone')), [true, false, false]);
  assert.deepEqual(flags(await row('remove', 'C:\\Live')), [false, true, false]);
  assert.deepEqual(flags(await row('set', 'C:\\X')), [false, true, false]);
  assert.deepEqual(flags(await row('remove', 'C:\\None')), [false, false, true]);
  // chưa biết còn hay không (ổ mạng, ổ đang rút, %TÊN% không được thay): nói lý do, không tích sẵn
  const u = path(...['net', 'drive', 'literal'].map((note, i) => entry('C:\\U' + i, { exists: null, note })));
  env.find = () => u;
  const subs = [];
  for (const e of u.entries) {
    const r = await row('remove', e.raw);
    assert.deepEqual(flags(r), [false, true, false]);
    subs.push(r.sub);
  }
  assert.equal(new Set(subs.filter(Boolean)).size, 3);
});

test('xoá: hai cách viết của một thư mục thành một hàng, mục nên xem kỹ không tích sẵn', async () => {
  const rows = await REVIEW_KINDS.xoa.load([
    { path: 'C:\\Cache\\old', reason: 'cũ' },
    { path: 'C:/Cache/old/', reason: 'cache' },
    { path: 'C:\\Users\\An\\Documents\\x', reason: '' },
  ]);
  assert.deepEqual(rows.map((r) => [r.key, r.reason, r.checked, r.warn]), [
    ['c:\\cache\\old', 'cũ · cache', true, false],
    ['c:\\users\\an\\documents\\x', '', false, true],
  ]);
});
