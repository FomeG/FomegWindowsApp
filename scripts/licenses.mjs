// `npm run licenses`: ghi lại THIRD-PARTY-NOTICES.txt = tên, phiên bản, giấy phép và nguyên văn giấy phép của mọi thư viện nằm
// trong app và máy chủ MCP. App nhúng tệp này lúc build (Cài đặt → Thông tin → Phần mềm nguồn mở). Chạy lại sau khi đổi thư
// viện: tests/js/licenses.test.mjs báo khi tệp cũ hơn Cargo.lock / package-lock.json.
// Thư viện chỉ dùng lúc build (build-dependencies, dev-dependencies) không có trong danh sách. Phần không nằm trong Cargo / npm
// (RustWTM, thư viện chuẩn của Rust, bộ nạp WebView2) viết tay ở scripts/notices-extra.txt.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.join(path.dirname(fileURLToPath(import.meta.url)), '..');
const OUT = path.join(ROOT, 'THIRD-PARTY-NOTICES.txt');
/** Gói npm có mã nằm trong giao diện đã build (vite và các gói còn lại chỉ dùng lúc build). */
const NPM = ['@tauri-apps/api', 'clsx', 'esm-env', 'svelte'];
const read = (f) => readFileSync(f, 'utf8').replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n');

/** Mã ngắn của danh sách thư viện: đổi khi thêm, bớt hay nâng thư viện, không đổi khi chỉ tăng phiên bản app. */
export function lockId(cargoLock, npmLock) {
  const rust = cargoLock.replace(/\r\n/g, '\n').split('[[package]]').filter((b) => /^source = /m.test(b))
    .map((b) => `${/^name = "(.+)"/m.exec(b)[1]} ${/^version = "(.+)"/m.exec(b)[1]}`);
  const npm = NPM.map((n) => `${n} ${JSON.parse(npmLock).packages[`node_modules/${n}`]?.version}`);
  return createHash('sha256').update([...rust, ...npm].sort().join('\n')).digest('hex').slice(0, 16);
}

/** Tệp giấy phép trong thư mục của một thư viện: { name, text }. */
function files(dir) {
  return readdirSync(dir)
    .filter((f) => /^(licen[sc]e|copying|copyright|notice|unlicense)/i.test(f) && statSync(path.join(dir, f)).isFile())
    .map((f) => ({ name: f, text: read(path.join(dir, f)).trim() }));
}

const isMit = (s) => /permission is hereby granted, free of charge/i.test(s);
const MIT = read(path.join(ROOT, 'scripts', 'notices-extra.txt')).match(/Permission is hereby granted[\s\S]*?DEALINGS IN THE\nSOFTWARE\./)[0];

/** Giấy phép app dùng: thư viện cho chọn ("A OR B") thì lấy MIT nếu có; cần cả hai ("A AND B") thì in mọi tệp. */
function pick(p) {
  const all = files(p.dir);
  const spdx = (p.license || '').replace(/\s*\/\s*/g, ' OR ');
  if (spdx.includes(' AND ') || !/\bMIT\b/.test(spdx)) return all.map((f) => f.text);
  const mit = all.find((f) => isMit(f.text));
  return mit ? [mit.text] : all.map((f) => f.text);
}

function rust() {
  const meta = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', 'x86_64-pc-windows-msvc'],
    { cwd: ROOT, encoding: 'utf8', maxBuffer: 1 << 28 }));
  const pkgs = new Map(meta.packages.map((p) => [p.id, p]));
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const seen = new Set();
  const todo = [...meta.workspace_members];
  while (todo.length) {
    const id = todo.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) todo.push(d.pkg);
  }
  return [...seen].map((id) => pkgs.get(id)).filter((p) => p.source)
    .map((p) => ({ name: p.name, version: p.version, license: p.license, repo: p.repository, authors: p.authors, dir: path.dirname(p.manifest_path) }));
}

function npm() {
  return NPM.map((n) => {
    const dir = path.join(ROOT, 'node_modules', n);
    const p = JSON.parse(read(path.join(dir, 'package.json')));
    const repo = (typeof p.repository === 'string' ? p.repository : p.repository?.url || '').replace(/^git\+/, '');
    return { name: n, version: p.version, license: p.license, repo, authors: [], dir };
  });
}

function build() {
  const list = [...rust(), ...npm()].sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0) || (a.version < b.version ? -1 : 1));
  for (const p of list) p.texts = pick(p);
  // thư viện không kèm tệp giấy phép: lấy của thư viện cùng kho mã, rồi nguyên văn chung của giấy phép đó
  for (const p of list.filter((x) => !x.texts.length)) {
    const kin = list.find((x) => x.texts.length && x.repo && x.repo === p.repo && x.license === p.license)
      || (p.license === 'MPL-2.0' && list.find((x) => x.texts.length && x.license === 'MPL-2.0'));
    if (kin) p.texts = kin.texts;
    else if (/\bMIT\b/.test(p.license)) p.texts = [`Copyright (c) ${p.authors.join(', ').replace(/ <[^>]*>/g, '') || `the ${p.name} authors`}\n\n${MIT}`];
    else throw new Error(`${p.name} ${p.version} (${p.license}): không tìm thấy nguyên văn giấy phép`);
  }
  // cùng một nội dung thì in một lần, kèm tên mọi thư viện dùng nó
  const groups = new Map();
  for (const p of list)
    for (const text of p.texts) {
      const key = text.replace(/\s+/g, ' ').toLowerCase();
      if (!groups.has(key)) groups.set(key, { text, used: [] });
      groups.get(key).used.push(`${p.name} ${p.version}`);
    }
  const id = lockId(read(path.join(ROOT, 'Cargo.lock')), read(path.join(ROOT, 'package-lock.json')));
  const line = '='.repeat(78);
  return [
    "THIRD-PARTY NOTICES – Vietnamese's Ultimate W App",
    '',
    `This app contains the open-source software listed below (${list.length} packages). Each part stays under its own licence.`,
    'Packages under MPL-2.0 are used unchanged; their source code is at the address next to the name.',
    `Made by "npm run licenses". Package list: ${id}`,
    '',
    line,
    'PACKAGES',
    line,
    ...list.map((p) => `${p.name} ${p.version} – ${p.license}${p.repo ? ` – ${p.repo}` : ''}`),
    '',
    line,
    'LICENCE TEXTS',
    line,
    '',
    read(path.join(ROOT, 'scripts', 'notices-extra.txt')).trim(),
    '',
    ...[...groups.values()].flatMap((g) => [`=== ${g.used.join(', ')}`, '', g.text, '']),
  ].map((s) => s.replace(/[ \t]+$/gm, '')).join('\n');
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const text = build();
  const old = existsSync(OUT) ? read(OUT) : '';
  if (old === text) console.log('THIRD-PARTY-NOTICES.txt: không đổi');
  else {
    writeFileSync(OUT, text);
    console.log(`THIRD-PARTY-NOTICES.txt: đã ghi ${Math.round(text.length / 1024)} KB`);
  }
}
