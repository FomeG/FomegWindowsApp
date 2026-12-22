// App có thể đang chạy quyền Admin: chương trình khác chỉ được mở bằng đường dẫn đầy đủ. Tên trần thì Windows tìm trong thư mục của app trước.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

test('backend không mở chương trình bằng tên trần', () => {
  const bad = [];
  let seen = 0;
  for (const root of ['src-tauri/src', 'mcp/src']) {
    for (const f of readdirSync(root, { recursive: true }).filter((n) => n.endsWith('.rs'))) {
      // chỉ phần mã của app: các bài test ở cuối tệp gọi cmd cho gọn
      const code = readFileSync(join(root, f), 'utf8').split('#[cfg(test)]\nmod tests')[0].split('#[cfg(test)]\r\nmod tests')[0];
      for (const m of code.matchAll(/Command::new\(\s*([^)]*)/g)) {
        seen++;
        if (m[1].startsWith('"')) bad.push(`${f}: ${m[0]}`);
      }
    }
  }
  assert.ok(seen > 3, 'có đọc được mã');
  assert.deepEqual(bad, []);
});
