// latest.json cho app tự cập nhật (release.yml gọi sau khi ký bộ cài):
//   node scripts/latest-json.mjs <version> <setup.exe> <notes.md> <owner/repo> > latest.json      (khoá công khai: env PUB)
//
// Đọc <setup.exe>.sig và tự kiểm chữ ký bằng khoá công khai nhúng trong app TRƯỚC khi có gì được công bố: ký nhầm khoá, tệp bị đổi
// sau khi ký hoặc chữ ký ghi version khác thì dừng ở đây, thay vì mọi app đã cài đều từ chối bản cập nhật.
// Chữ ký là minisign (tauri signer sign): tệp .sig và khoá công khai đều là base64 của nguyên văn tệp minisign.
import { createHash, createPublicKey, verify } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { basename } from 'node:path';
import { fileURLToPath } from 'node:url';

const lines = (b64) => Buffer.from(b64.trim(), 'base64').toString('utf8').split(/\r?\n/);
const TRUSTED = 'trusted comment: ';
// phần đầu cố định của khoá công khai Ed25519 dạng DER (SPKI), theo sau là 32 byte khoá
const SPKI = Buffer.from('302a300506032b6570032100', 'hex');

/** Kiểm chữ ký minisign; sai thì ném lỗi. Trả về trusted comment (đã được ký kèm). */
export function checkSignature(data, sigB64, pubB64) {
  const pub = Buffer.from(lines(pubB64)[1] ?? '', 'base64');
  if (pub.length !== 42 || pub.toString('latin1', 0, 2) !== 'Ed') throw new Error('Khoá công khai không đúng dạng minisign');
  const [, sigLine = '', comment = '', globalLine = ''] = lines(sigB64);
  const sig = Buffer.from(sigLine, 'base64');
  // "ED" = ký trên BLAKE2b-512 của tệp (cách duy nhất Tauri dùng)
  if (sig.length !== 74 || sig.toString('latin1', 0, 2) !== 'ED' || !comment.startsWith(TRUSTED)) throw new Error('Tệp .sig không đúng dạng minisign');
  if (!sig.subarray(2, 10).equals(pub.subarray(2, 10))) throw new Error('Bộ cài được ký bằng khoá khác với khoá công khai của app');
  const key = createPublicKey({ key: Buffer.concat([SPKI, pub.subarray(10)]), format: 'der', type: 'spki' });
  const raw = sig.subarray(10);
  if (!verify(null, createHash('blake2b512').update(data).digest(), key, raw)) throw new Error('Chữ ký không khớp với bộ cài');
  const trusted = comment.slice(TRUSTED.length);
  if (!verify(null, Buffer.concat([raw, Buffer.from(trusted)]), key, Buffer.from(globalLine, 'base64'))) throw new Error('Ghi chú trong chữ ký đã bị sửa');
  return trusted;
}

/** Nội dung latest.json, cùng dạng với các bản đã phát hành (app cũ đọc windows-x86_64, app mới đọc windows-x86_64-nsis trước). */
export function latestJson({ version, name, signature, notes, repo, date = new Date() }) {
  const file = { signature: signature.trim(), url: `https://github.com/${repo}/releases/download/v${version}/${name}` };
  return { version, notes, pub_date: date.toISOString(), platforms: { 'windows-x86_64': file, 'windows-x86_64-nsis': file } };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [version, setup, notesFile, repo] = process.argv.slice(2);
  const signature = readFileSync(`${setup}.sig`, 'utf8');
  const trusted = checkSignature(readFileSync(setup), signature, process.env.PUB ?? '');
  if (!trusted.split('\t').includes(`version:${version}`)) throw new Error(`Chữ ký không ghi version ${version}: ${trusted}`);
  const notes = readFileSync(notesFile, 'utf8').trim();
  console.log(JSON.stringify(latestJson({ version, name: basename(setup), signature, notes, repo }), null, 2));
}
