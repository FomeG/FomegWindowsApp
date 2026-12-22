// Nhật ký thay đổi (src/lib/changelog.js): trang "Có gì mới", thông báo sau khi cập nhật và nội dung bản phát hành đều đọc từ đây.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { notesFor, parseChangelog } from '../../src/lib/changelog.js';

test('đọc một tệp Keep a Changelog', () => {
  const md = [
    '# Changelog', '', 'Lời mở đầu.', '', '## [Unreleased]', '', '<!-- ghi chú', '- không phải mục -->', '',
    '## [1.2.0-beta.1] - 2026-12-01', '', 'Bản này gọn hơn.', '', '### Added', '', '- **Tiêu đề `đậm`.** Phần còn lại.', '  - mục con', '- Dòng thường:', '',
    '## v1.1.0', '', '### Fixed', '* **Sửa một lỗi.** Chi tiết.', '', '## Phần khác', '- không phải version', '', '[1.2.0]: https://example.com/x', '',
  ].join('\r\n');
  const list = parseChangelog(md);
  assert.deepEqual(list.map((e) => [e.version, e.date, e.summary, e.bullets]), [
    ['1.2.0-beta.1', '2026-12-01', 'Bản này gọn hơn.', ['Tiêu đề đậm', 'Dòng thường']],
    ['1.1.0', '', '', ['Sửa một lỗi']],
  ]);
  assert.match(list[0].body, /^### Added\n/);
  assert.doesNotMatch(list[1].body, /example\.com/);
  assert.deepEqual(parseChangelog(''), []);
});

test('ghi chú phát hành: lấy đúng ngôn ngữ, bản cũ không có dấu thì giữ nguyên', () => {
  const md = 'đầu\n<!-- vi -->\nTiếng Việt\n<!-- en -->\nEnglish\n<!-- end -->\nchân';
  assert.deepEqual([notesFor(md, 'vi'), notesFor(md, 'en'), notesFor('chữ cũ', 'vi'), notesFor(null, 'en')], ['Tiếng Việt', 'English', 'chữ cũ', '']);
});

test('hai tệp của app kể cùng các bản, cùng số mục, cùng thứ tự loại thay đổi', () => {
  const read = (f) => parseChangelog(readFileSync(new URL(`../../${f}`, import.meta.url), 'utf8'));
  const KINDS = { 'Thêm mới': 'Added', 'Thay đổi': 'Changed', 'Ngừng hỗ trợ': 'Deprecated', 'Đã gỡ bỏ': 'Removed', 'Sửa lỗi': 'Fixed', 'Bảo mật': 'Security' };
  /** Mỗi bản: [version, ngày, [loại, số mục]…] */
  const shape = (list) => list.map((e) => [e.version, e.date, ...e.body.split(/^### /m).slice(1).map((s) => {
    const kind = s.split('\n')[0].trim();
    return `${KINDS[kind] ?? kind} ${s.match(/^[-*] /gm)?.length ?? 0}`;
  })]);
  const [vi, en] = [read('CHANGELOG.vi.md'), read('CHANGELOG.md')];
  assert.ok(vi.length > 1);
  assert.deepEqual(shape(vi), shape(en));
  for (const e of [...vi, ...en]) if (e.version !== 'unreleased') assert.match(e.date, /^\d{4}-\d\d-\d\d$/, e.version);
});
