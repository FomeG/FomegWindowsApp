// npm run build:mcp – build fomeg-windows-app-mcp.exe (release) rồi chép vào target/mcp-embed/ để exe của app nhúng (src-tauri/build.rs, main.rs).
// Chỉ chép khi nội dung khác: tệp giữ nguyên thời gian sửa thì cargo không phải build lại app.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const target = resolve(root, process.env.CARGO_TARGET_DIR || 'target');
const EXE = 'fomeg-windows-app-mcp.exe';

// trên CI: đúng phiên bản thư viện trong Cargo.lock, lệch thì báo lỗi thay vì tự đổi
const locked = process.env.CI ? ['--locked'] : [];
const r = spawnSync('cargo', ['build', '--release', '-p', 'fomeg-windows-app-mcp', ...locked, ...process.argv.slice(2)], { cwd: root, stdio: 'inherit' });
if (r.status !== 0) process.exit(r.status ?? 1);

const built = readFileSync(join(target, 'release', EXE));
const embed = join(target, 'mcp-embed', EXE);
if (existsSync(embed) && readFileSync(embed).equals(built)) {
  console.log(`MCP không đổi: ${embed}`);
} else {
  mkdirSync(dirname(embed), { recursive: true });
  writeFileSync(embed, built);
  console.log(`Đã chép MCP để nhúng: ${embed} (${built.length} byte)`);
}
