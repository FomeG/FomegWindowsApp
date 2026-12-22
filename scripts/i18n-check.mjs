// Kiểm tra đa ngôn ngữ: node scripts/i18n-check.mjs [tệp…]  (chạy ở thư mục gốc)
// 1) biên dịch các .svelte đã cho (bắt lỗi cú pháp), 2) khoá t('…') thiếu ở vi / en,
// 3) khoá lệch giữa vi và en (toàn bộ từ điển), 4) dòng còn chữ tiếng Việt viết cứng (ngoài comment),
// 5) backend: khoá tr!("…") thiếu trong src-tauri/locales/*.yml, khoá thiếu vi / en.
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, relative, extname } from 'node:path';
import { pathToFileURL } from 'node:url';
import { compile } from 'svelte/compiler';

const ROOT = process.cwd();
const SRC = join(ROOT, 'src');
const VN = /[àáảãạăằắẳẵặâầấẩẫậèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵđ]/i;
const SKIP = /(^|[\\/])(i18n|paraglide)[\\/]|mock[^\\/]*\.js$|i18n\.svelte\.js$/;

function walk(dir, exts = ['.svelte', '.js'], out = []) {
  for (const n of readdirSync(dir)) {
    const p = join(dir, n);
    if (statSync(p).isDirectory()) walk(p, exts, out);
    else if (exts.includes(extname(p))) out.push(p);
  }
  return out;
}

async function dict(locale) {
  const files = readdirSync(join(SRC, 'lib/i18n', locale)).filter((f) => f !== 'index.js');
  const all = {};
  const owner = {};
  for (const f of files) {
    const mod = await import(pathToFileURL(join(SRC, 'lib/i18n', locale, f)).href + '?t=' + Date.now());
    for (const k of Object.keys(mod.default)) {
      if (k in all) console.log(`TRÙNG KHOÁ ${locale}: ${k} (${owner[k]} và ${f})`);
      all[k] = mod.default[k];
      owner[k] = f;
    }
  }
  return all;
}

/** Bỏ comment (// … và /* … *\/ và <!-- … -->) nhưng giữ số dòng. */
function stripComments(src) {
  return src
    .replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, ' '))
    .replace(/<!--[\s\S]*?-->/g, (m) => m.replace(/[^\n]/g, ' '))
    .replace(/(^|[^:'"`\\])\/\/[^\n]*/g, (m, a) => a + ' '.repeat(m.length - a.length));
}

/** Chữ bên trong cặp ngoặc mở ở `open` (bỏ qua ngoặc nằm trong chuỗi); firstArg = chỉ lấy tham số đầu. */
function inside(src, open, firstArg) {
  let depth = 0;
  for (let i = open; i < src.length; i++) {
    const c = src[i];
    if (c === "'" || c === '"' || c === '`') {
      for (i++; i < src.length && src[i] !== c; i++) if (src[i] === '\\') i++;
    } else if ('([{'.includes(c)) depth++;
    else if (')]}'.includes(c)) {
      if (--depth === 0) return src.slice(open + 1, i);
    } else if (c === ',' && firstArg && depth === 1) return src.slice(open + 1, i);
  }
  return '';
}

/** Khoá dịch dùng trong một tệp: t('a.b'), t(x ? 'a.b' : 'a.c'), labels({ k: 'a.b' }); prefixes = t(`a.b.${x}`). */
function keysIn(src) {
  const keys = new Set();
  const prefixes = new Set();
  for (const m of src.matchAll(/(?<![\w$.])(t|labels)\(/g)) {
    const arg = inside(src, m.index + m[0].length - 1, m[1] === 't');
    // so sánh (d.kind === 'removable') không phải khoá: chỉ lấy chuỗi có dấu chấm
    for (const k of arg.matchAll(/(['"`])([a-z0-9_]+(?:\.[a-z0-9_]+)+)\1/g)) keys.add(k[2]);
    for (const k of arg.matchAll(/`([a-z0-9_]+(?:\.[a-z0-9_]+)*\.)[a-z0-9_]*\$\{/g)) prefixes.add(k[1]);
  }
  return { keys, prefixes };
}

const args = process.argv.slice(2);
const files = (args.length ? args.map((a) => join(ROOT, a)) : walk(SRC)).filter((f) => !SKIP.test(relative(SRC, f)) || args.length);
const vi = await dict('vi');
const en = await dict('en');
let problems = 0;

for (const f of files) {
  const rel = relative(ROOT, f);
  const src = readFileSync(f, 'utf8');
  if (f.endsWith('.svelte')) {
    try {
      compile(src, { filename: f, generate: 'client' });
    } catch (e) {
      problems++;
      console.log(`LỖI BIÊN DỊCH ${rel}: ${e.message}`);
    }
  }
  const { keys, prefixes } = keysIn(src);
  for (const p of prefixes) if (!Object.keys(vi).some((k) => k.startsWith(p))) { problems++; console.log(`THIẾU nhóm khoá  ${rel}: ${p}…`); }
  for (const k of keys) {
    const has = (d) => k in d || `${k}_other` in d || `${k}_one` in d;
    if (!has(vi)) { problems++; console.log(`THIẾU vi  ${rel}: ${k}`); }
    if (!has(en)) { problems++; console.log(`THIẾU en  ${rel}: ${k}`); }
  }
  if (!SKIP.test(relative(SRC, f))) {
    const raw = src.split('\n');
    const lines = stripComments(src).split('\n');
    lines.forEach((l, i) => {
      // dòng cố ý đọc chữ tiếng Việt (regex đọc câu trả lời của model / lỗi backend): ghi chú i18n-ignore
      if (/i18n-ignore/.test(raw[i] || '')) return;
      if (VN.test(l) && !/console\.(log|warn|error|info)/.test(l)) {
        problems++;
        console.log(`CHỮ VIỆT ${rel}:${i + 1}: ${l.trim().slice(0, 140)}`);
      }
    });
  }
}

if (!args.length) {
  // số nhiều: 'x' ở ngôn ngữ này tương ứng 'x_one' / 'x_other' ở ngôn ngữ kia
  const base = (k) => k.replace(/_(one|other)$/, '');
  const has = (d, k) => k in d || base(k) in d || `${base(k)}_other` in d;
  for (const k of Object.keys(vi)) if (!has(en, k)) { problems++; console.log(`CHỈ CÓ vi: ${k}`); }
  for (const k of Object.keys(en)) if (!has(vi, k)) { problems++; console.log(`CHỈ CÓ en: ${k}`); }

  // backend: mỗi khoá trong locales/*.yml có đủ vi + en; tr!("khoá") phải có trong đó (tr!(biến) không kiểm tra được ở đây)
  const yml = new Map();
  for (const f of readdirSync(join(ROOT, 'src-tauri/locales'))) {
    let key = '';
    for (const line of readFileSync(join(ROOT, 'src-tauri/locales', f), 'utf8').split(/\r?\n/)) {
      const top = line.match(/^([a-z0-9_.]+):\s*$/);
      if (top) yml.set((key = top[1]), new Set());
      const loc = line.match(/^ {2}(vi|en):\s*\S/);
      if (loc && key) yml.get(key).add(loc[1]);
    }
  }
  for (const [k, locales] of yml) if (locales.size !== 2) { problems++; console.log(`THIẾU vi / en trong locales/*.yml: ${k}`); }
  for (const f of walk(join(ROOT, 'src-tauri/src'), ['.rs'])) {
    for (const m of readFileSync(f, 'utf8').replace(/^\s*\/\/.*$/gm, '').matchAll(/\btr!\(\s*"([^"]+)"/g)) {
      if (!yml.has(m[1])) { problems++; console.log(`THIẾU tr! ${relative(ROOT, f)}: ${m[1]}`); }
    }
  }
}
console.log(problems ? `\n${problems} vấn đề.` : 'OK – không có vấn đề.');
process.exit(problems ? 1 : 0);
