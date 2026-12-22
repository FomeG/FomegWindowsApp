// Tăng version: npm run bump 0.3.1   (hoặc: npm run bump patch | minor | major; bản thử: npm run bump 0.4.0-beta.1)
// Nguồn duy nhất là package.json (tauri.conf.json và giao diện đọc từ đó). Script còn sửa version của 2 crate Rust
// (src-tauri, mcp) và Cargo.lock (chung cho workspace) / package-lock.json để CI không phải sửa gì. Giữ nguyên CRLF / LF của từng tệp.
// Tính xong nội dung mới của MỌI tệp rồi mới ghi: một tệp không đúng dạng thì chưa tệp nào bị đổi.
import { readFileSync, writeFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ID = '(?:0|[1-9]\\d*|\\d*[A-Za-z-][0-9A-Za-z-]*)';
const SEMVER = new RegExp(`^(?:0|[1-9]\\d*)(?:\\.(?:0|[1-9]\\d*)){2}(?:-${ID}(?:\\.${ID})*)?$`);
const CRATES = ['fomeg-windows-app', 'fomeg-windows-app-mcp'];
export const FILES = ['package.json', 'package-lock.json', 'src-tauri/Cargo.toml', 'mcp/Cargo.toml', 'Cargo.lock', 'CHANGELOG.md', 'CHANGELOG.vi.md'];

const parts = (v) => {
  const i = v.indexOf('-');
  return { nums: (i < 0 ? v : v.slice(0, i)).split('.').map(Number), pre: i < 0 ? [] : v.slice(i + 1).split('.') };
};

/** Thứ tự SemVer: 0.4.0-beta.1 < 0.4.0-beta.2 < 0.4.0-beta.10 < 0.4.0 < 0.4.1. */
export function compare(x, y) {
  const [a, b] = [parts(x), parts(y)];
  for (let i = 0; i < 3; i++) if (a.nums[i] !== b.nums[i]) return a.nums[i] - b.nums[i];
  if (!a.pre.length || !b.pre.length) return b.pre.length - a.pre.length;
  for (let i = 0; i < Math.max(a.pre.length, b.pre.length); i++) {
    const [p, q] = [a.pre[i], b.pre[i]];
    if (p === q) continue;
    if (p === undefined || q === undefined) return p === undefined ? -1 : 1;
    const [n, m] = [/^\d+$/.test(p), /^\d+$/.test(q)];
    if (n && m) return Number(p) - Number(q);
    if (n !== m) return n ? -1 : 1;
    return p < q ? -1 : 1;
  }
  return 0;
}

/** Version kế tiếp. Đang ở bản thử của đúng mức đó thì ra bản chính thức: 0.4.0-beta.2 + patch / minor = 0.4.0. */
export function next(v, kind) {
  const { nums: [a, b, c], pre } = parts(v);
  const beta = pre.length > 0;
  if (kind === 'major') return beta && !b && !c ? `${a}.0.0` : `${a + 1}.0.0`;
  if (kind === 'minor') return beta && !c ? `${a}.${b}.0` : `${a}.${b + 1}.0`;
  return beta ? `${a}.${b}.${c}` : `${a}.${b}.${c + 1}`;
}

const esc = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** Mục "## [Unreleased]" -> "## [to] - ngày", thêm "## [Unreleased]" trống ở trên, sửa link so sánh cuối tệp (Keep a Changelog). */
function changelog(s, to, date, note) {
  const un = s.match(/^## \[Unreleased\][^\n]*\n([\s\S]*?)(?=^## |^\[[^\]]+\]:|(?![\s\S]))/im);
  if (un && !/^[-*]\s+\S/m.test(un[1])) note.empty = true;
  const out = un
    ? s.replace(/^## \[Unreleased\][^\n]*\n/im, `## [Unreleased]\n\n## [${to}] - ${date}\n`)
    : s.replace(/^(## )/m, `## [${to}] - ${date}\n\n$1`);
  // [unreleased]: …/compare/vCUR...HEAD -> vTO...HEAD, thêm [to]: …/compare/vCUR...vTO
  return out.replace(/^\[unreleased\]:\s*(\S+)\/compare\/v(\S+?)\.\.\.HEAD$/im, (_m, base, prev) =>
    `[unreleased]: ${base}/compare/v${to}...HEAD\n[${to}]: ${base}/compare/v${prev}...v${to}`);
}

/**
 * Tính nội dung mới. `files` = { đường dẫn: nội dung } (tệp không có thì bỏ qua), `date` = YYYY-MM-DD.
 * Trả { cur, to, out: { đường dẫn: nội dung mới }, empty }; tham số sai hoặc tệp không đúng dạng thì ném lỗi, không đổi gì.
 */
export function plan(files, arg, date) {
  const cur = JSON.parse(files['package.json']).version;
  const to = ['patch', 'minor', 'major'].includes(arg) ? next(cur, arg) : arg;
  if (!to || !SEMVER.test(to))
    throw new Error(`Cách dùng: npm run bump <x.y.z | x.y.z-beta.1 | patch | minor | major>   (hiện tại: ${cur})`);
  if (compare(to, cur) <= 0)
    throw new Error(`Version mới (${to}) phải lớn hơn version hiện tại (${cur}): người dùng chỉ nhận bản lớn hơn.`);

  const out = {};
  const note = { empty: false };
  /** Hàm f nhận nội dung (đã đổi CRLF -> LF), trả nội dung mới. Không đổi được thì báo lỗi. */
  const edit = (file, f) => {
    const raw = files[file];
    if (raw === undefined) return;
    const src = raw.replace(/\r\n/g, '\n');
    const text = f(src);
    if (text === src) throw new Error(`Không tìm thấy version trong ${file}; chưa sửa tệp nào.`);
    out[file] = raw.includes('\r\n') ? text.replace(/\n/g, '\r\n') : text;
  };
  // version trong [package] của Cargo.toml (dòng version đầu tiên sau [package])
  const cargoToml = (s) => s.replace(/(\[package\][^[]*?\nversion\s*=\s*")([^"]+)(")/, `$1${to}$3`);
  edit('package.json', (s) => s.replace(/("version":\s*")[^"]+(")/, `$1${to}$2`));
  // package-lock.json: version ở gốc và ở packages[""]
  edit('package-lock.json', (s) => {
    const j = JSON.parse(s);
    j.version = to;
    if (j.packages?.['']) j.packages[''].version = to;
    return JSON.stringify(j, null, 2) + '\n';
  });
  edit('src-tauri/Cargo.toml', cargoToml);
  edit('mcp/Cargo.toml', cargoToml);
  // mục [[package]] name = "<crate>" trong Cargo.lock: phải đổi được cả hai
  for (const n of CRATES) {
    const now = out['Cargo.lock'] ?? files['Cargo.lock'];
    if (now === undefined) break;
    const re = new RegExp(`(\\[\\[package\\]\\]\\r?\\nname = "${n}"\\r?\\nversion = ")([^"]+)(")`);
    if (!re.test(now)) throw new Error(`Không tìm thấy ${n} trong Cargo.lock; chưa sửa tệp nào.`);
    out['Cargo.lock'] = now.replace(re, `$1${to}$3`);
  }
  // Unreleased chưa có gì -> vẫn tạo mục version (trống: release lấy commit); đã có mục version này (viết tay) -> để nguyên
  for (const file of ['CHANGELOG.md', 'CHANGELOG.vi.md'])
    if (files[file] !== undefined && !new RegExp(`^## \\[${esc(to)}\\]`, 'm').test(files[file])) edit(file, (s) => changelog(s, to, date, note));
  return { cur, to, out, empty: note.empty };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const files = Object.fromEntries(FILES.filter((f) => existsSync(f)).map((f) => [f, readFileSync(f, 'utf8')]));
  let p;
  try {
    // ngày theo giờ máy: `toISOString` là giờ UTC, ở Việt Nam trước 7 giờ sáng sẽ ra ngày hôm trước
    p = plan(files, process.argv[2], new Date().toLocaleDateString('sv-SE'));
  } catch (e) {
    console.error(e.message);
    process.exit(1);
  }
  const { cur, to, out, empty } = p;
  console.log(`Đổi version ${cur} -> ${to}:`);
  const done = [];
  try {
    for (const [f, text] of Object.entries(out)) {
      done.push(f);
      writeFileSync(f, text);
      console.log(`  ${f}`);
    }
  } catch (e) {
    for (const f of done) writeFileSync(f, files[f]);
    console.error(`Không ghi được (${e.message}); đã trả các tệp về như cũ.`);
    process.exit(1);
  }
  const merge = cur.includes('-') && !to.includes('-');
  console.log(
    `\nXong. Tiếp theo:\n` +
      (merge ? `  ⚠ người dùng không nhận các bản thử: gộp các mục [${to}-…] vào mục [${to}] trong CHANGELOG.vi.md + CHANGELOG.md\n` : '') +
      (empty && !merge ? `  ⚠ [Unreleased] đang trống: viết mục [${to}] trong CHANGELOG.vi.md + CHANGELOG.md (không thì release lấy tiêu đề commit)\n` : '') +
      `  xem trước ghi chú: npm run notes\n` +
      `  git commit -am "chore: release v${to}"\n  git push   rồi mở PR dev -> main; merge xong CI tự build và phát hành v${to}.`,
  );
}
