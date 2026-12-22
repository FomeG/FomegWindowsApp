// npm test         – kiểm tra nhanh hằng ngày: test Rust (bỏ các test machine_* chạm vào máy thật) + test JS + đa ngôn ngữ, chạy song song.
//                    Phần nào không đổi kể từ lần đạt gần nhất thì bỏ qua (dấu băm của nguồn nằm trong target/.check).
// npm run test:full – chạy tất cả, không bỏ qua gì.
import { createHash } from 'node:crypto';
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { constants, setPriority } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

process.chdir(resolve(fileURLToPath(import.meta.url), '../..'));
// tiến trình con kế thừa mức ưu tiên này: đang chơi game / làm việc khác không bị khựng
setPriority(constants.priority.PRIORITY_BELOW_NORMAL);

const full = process.argv.includes('--full');
const stamps = join(process.env.CARGO_TARGET_DIR || 'target', '.check');
mkdirSync(stamps, { recursive: true });

const cargo = (...args) => ['cargo', 'test', '-q', '-p', 'fomeg-windows-app', ...args];
const RUST = ['src-tauri/src', 'src-tauri/tests', 'src-tauri/locales', 'src-tauri/build.rs', 'src-tauri/Cargo.toml', 'src-tauri/app.manifest', 'src-tauri/tauri.conf.json', 'Cargo.toml', 'Cargo.lock'];
const parts = [
  ...(full
    ? [{ name: 'rust', inputs: RUST, cmd: cargo('--lib', '--test', 'ai_http', '--test', 'scan') }]
    : [
        { name: 'rust', inputs: RUST, cmd: cargo('--lib', '--', '--skip', 'machine_') },
        // tests/*.rs link cả thư viện lẫn exe của app (gấp đôi thời gian build): chỉ chạy khi phần AI đổi
        { name: 'ai', inputs: ['src-tauri/src/core/ai.rs', 'src-tauri/src/core/ai', 'src-tauri/src/core/agent_tools.rs', 'src-tauri/tests/ai_http.rs', 'Cargo.lock'], cmd: cargo('--test', 'ai_http') },
      ]),
  {
    name: 'js',
    // test JS đọc cả mã Rust (tên lệnh, cách mở chương trình), giấy phép, changelog, các script và chỗ ghi version
    inputs: [
      'src', 'tests/js', 'scripts', 'docs/contract-v2.md', 'src-tauri/src', 'src-tauri/Cargo.toml', 'src-tauri/tauri.conf.json', 'mcp/src', 'mcp/Cargo.toml',
      'Cargo.toml', 'Cargo.lock', 'package.json', 'package-lock.json', 'THIRD-PARTY-NOTICES.txt', 'CHANGELOG.md', 'CHANGELOG.vi.md',
    ],
    cmd: ['node', '--import', './tests/js/hook.mjs', '--test', '--test-force-exit', 'tests/js/*.test.mjs'],
  },
  { name: 'i18n', inputs: ['src', 'src-tauri/src', 'src-tauri/locales', 'scripts/i18n-check.mjs'], cmd: ['node', 'scripts/i18n-check.mjs'] },
];

function files(path) {
  if (!existsSync(path)) return [];
  if (statSync(path).isFile()) return [path];
  return readdirSync(path).sort().flatMap((n) => files(join(path, n)));
}

function hash({ cmd, inputs }) {
  const h = createHash('sha1').update(JSON.stringify(cmd));
  for (const f of inputs.flatMap(files)) h.update(`\0${f}\0`).update(readFileSync(f));
  return h.digest('hex');
}

function run(part) {
  const h = hash(part);
  const stamp = join(stamps, part.name);
  if (!full && existsSync(stamp) && readFileSync(stamp, 'utf8') === h) return { ...part, ok: true, info: 'không đổi, bỏ qua' };
  const t = performance.now();
  return new Promise((done) => {
    const child = spawn(part.cmd[0], part.cmd.slice(1), { stdio: ['ignore', 'pipe', 'pipe'] });
    let out = '';
    child.stdout.on('data', (d) => (out += d));
    child.stderr.on('data', (d) => (out += d));
    child.on('error', (e) => done({ ...part, ok: false, info: '', out: String(e) }));
    child.on('close', (code) => {
      const ok = code === 0;
      if (ok && !full) writeFileSync(stamp, h);
      done({ ...part, ok, info: `${((performance.now() - t) / 1000).toFixed(1)} s`, out: ok ? '' : out });
    });
  });
}

const t0 = performance.now();
const results = await Promise.all(parts.map(async (p) => {
  const r = await run(p);
  console.log(`${r.ok ? '✓' : '✗'} ${r.name.padEnd(5)} ${r.info}`);
  return r;
}));
for (const r of results) if (!r.ok) console.log(`\n--- ${r.name} ---\n${r.out.trim().split('\n').slice(-80).join('\n')}`);
console.log(`Tổng ${((performance.now() - t0) / 1000).toFixed(1)} s`);
process.exit(results.every((r) => r.ok) ? 0 : 1);
