import test from 'node:test';
import assert from 'node:assert/strict';

const { parseActionBlocks, renderMarkdown } = await import('../../src/lib/markdown.js');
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
    ket_thuc: ['12345 node.exe', { target: '12345', pid: 12345, name: 'node.exe' }],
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

// thẻ trong HTML đã dựng: số mục ở nút theo đúng thứ tự data-idx
const cards = (html) => html.split('<div class="md-del">').slice(1).map((c) => ({
  button: /data-idx="(\d+)"/.exec(c)?.[1],
  rows: c.split('</ul>')[0].split('<li>').length - 1,
  html: c,
}));
/** Thẻ và popup phải cùng số mục, nút của thẻ i mở đúng khối i. */
function sameAsPopup(src, want) {
  const shown = cards(renderMarkdown(src));
  const opened = parseActionBlocks(src);
  assert.deepEqual(shown.map((c) => c.rows), want);
  assert.deepEqual(opened.map((b) => b.items.length), want);
  shown.forEach((c, i) => assert.equal(c.button, want[i] ? String(i) : undefined));
  return opened;
}

test('thẻ và popup đọc cùng một danh sách mục', () => {
  // ký tự HTML trong đích: dấu ; của &amp; / &quot; không được tính là dấu ngăn mục Path
  const env = sameAsPopup(FENCE + 'bien_moi_truong\nuser Path += C:\\A & B\\bin | "thêm" <b>\n' + FENCE, [1]);
  assert.equal(env[0].items[0].value, 'C:\\A & B\\bin');
  sameAsPopup(FENCE + 'dich_vu\nSysMain -> thu_cong | SSD\n' + FENCE, [1]);
  assert.match(renderMarkdown(FENCE + 'xoa\nC:\\<img src=x> | <b>x</b>\n' + FENCE), /&lt;img src=x&gt;.*&lt;b&gt;x&lt;\/b&gt;/s);
  // khối thụt 4 dấu cách, trong trích dẫn, trong danh sách có dòng quên thụt lề
  const xoa = (dir) => FENCE + 'xoa\n' + dir + ' | rác\n' + FENCE;
  const two = sameAsPopup('    ' + xoa('C:\\A').replaceAll('\n', '\n    ') + '\n\n' + xoa('C:\\B'), [1, 1]);
  assert.deepEqual(two.map((b) => b.items[0].path), ['C:\\A', 'C:\\B']);
  sameAsPopup('> ' + xoa('C:\\A').replaceAll('\n', '\n> ') + '\n\n' + xoa('C:\\B'), [1, 1]);
  sameAsPopup('1. Cache:\n   ' + FENCE + 'xoa\nC:\\A | rác\n\nC:\\C | rác\n   ' + FENCE + '\n2. Khác', [2]);
});

test('khối chưa đóng hoặc không đọc được thì không có nút', () => {
  const cut = FENCE + 'xoa\nC:\\Users\\An\\App';
  assert.equal(cards(renderMarkdown(cut))[0].button, undefined);
  assert.match(renderMarkdown(cut), /ai\.card\.cut|chưa viết xong|not finished/);
  assert.match(renderMarkdown(cut, { done: false }), /Đang soạn|Writing/);
  const bad = sameAsPopup(FENCE + 'dong_cong\nkhông phải cổng\n' + FENCE, [0]);
  assert.equal(bad.length, 1);
  assert.match(renderMarkdown(FENCE + 'dong_cong\nkhông phải cổng\n' + FENCE), /không phải cổng/);
});

test('kết thúc tiến trình: PID, tên exe và cả hai', () => {
  const read = (line) => { const [x] = items('ket_thuc', line + ' | lý do'); return x && [x.pid, x.name]; };
  for (const line of ['12345 node.exe', 'PID 12345 (node.exe)', '12345 - node.exe', 'node.exe (PID 12345)', 'node.exe 12345']) {
    assert.deepEqual(read(line), [12345, 'node.exe'], line);
  }
  assert.deepEqual(read('PID 12345'), [12345, '']);
  assert.deepEqual(read('7-Zip.exe'), [undefined, '7-Zip.exe']);
  assert.deepEqual(read('360Safe.exe'), [undefined, '360Safe.exe']);
  assert.deepEqual(read('Ghi chú.exe'), [undefined, 'Ghi chú.exe']);
  assert.deepEqual(read('chrome.exe (30 tiến trình)'), [undefined, 'chrome.exe']);
  assert.equal(read('node.exe PID 1, 2, 3'), undefined); // không biến một PID thành mọi node.exe
  assert.equal(read('12 tiến trình Chrome'), undefined);
});

test('model bị lặp viết danh sách / trích dẫn lồng hàng nghìn tầng: vẫn hiện được, không văng lỗi', () => {
  for (const mark of ['>', '- ', '1. ']) {
    const html = renderMarkdown('đầu\n\n' + mark.repeat(8000) + 'cuối');
    assert.ok(html.startsWith('<p>đầu</p>') && html.includes('cuối'), mark);
  }
  // các tầng bình thường không đổi
  assert.equal(renderMarkdown('> a\n>> b').match(/<blockquote>/g).length, 2);
});

test('đường dẫn Windows trong câu chữ giữ nguyên dấu \\', () => {
  const text = (s) => renderMarkdown(s).replace(/<[^>]+>/g, '').replace(/&amp;/g, '&');
  for (const p of ['C:\\Users\\ADMIN\\.gradle', 'D:\\Game\\_CommonRedist\\_x', 'HKLM\\SOFTWARE\\_x', 'HKCU\\_x', '\\\\server\\share\\.cache', '%TEMP%\\.x', 'C:\\Program Files\\.foo', 'C:\\Temp\\*.log', 'D:\\.nuget', 'AppData\\Local\\.cache']) {
    assert.equal(text(p), p);
    assert.equal(renderMarkdown('**' + p + '** rất lớn'), '<p><strong>' + p + '</strong> rất lớn</p>');
    assert.ok(renderMarkdown('| a | b |\n|---|---|\n| ' + p + ' | 1 |').includes('<td>' + p + '</td>'), p);
  }
  assert.equal(renderMarkdown('**D:\\Game\\** lớn'), '<p><strong>D:\\Game\\</strong> lớn</p>');
  // ký tự thoát của markdown vẫn chạy khi không có đường dẫn (hoặc model đã tự thoát dấu \)
  assert.equal(text('snake\\_case \\*sao\\* 1\\. a\\|b'), 'snake_case *sao* 1. a|b');
  assert.equal(text('C:\\\\Users\\\\.gradle'), 'C:\\Users\\.gradle');
  assert.equal(renderMarkdown('[`npm i`](https://a.b)'), '<p><span class="md-link" title="https://a.b"><code>npm i</code></span></p>');
  assert.ok(!renderMarkdown('a\u00000\u0000b').includes('\u0000'));
});
