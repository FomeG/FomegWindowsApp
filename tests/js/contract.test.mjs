import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const read = (p) => readFileSync(new URL(`../../${p}`, import.meta.url), 'utf8');
const all = (text, re) => new Set([...text.matchAll(re)].map((m) => m[1]));
const missing = (from, to) => [...from].filter((x) => !to.has(x)).sort();

const { createMockBackend } = await import('../../src/lib/mock.js');
const rust = all(read('src-tauri/src/lib.rs').match(/generate_handler!\[([\s\S]*?)\]/)[1], /::(\w+)/g);
const api = all(read('src/lib/api.js'), /\bcall\('(\w+)'/g);
const mock = new Set(createMockBackend().commands);
const doc = read('docs/contract-v2.md');

test('lệnh của backend, api.js và mock khớp nhau', () => {
  assert.ok(rust.size > 50, 'không đọc được danh sách lệnh trong lib.rs');
  assert.deepEqual({ api: missing(api, rust), rust: missing(rust, api) }, { api: [], rust: [] }, 'api.js khác lib.rs');
  assert.deepEqual(missing(rust, mock), [], 'mock.js / mock-v2.js / mock-du.js thiếu lệnh');
});

test('mọi lệnh có trong docs/contract-v2.md', () => {
  assert.deepEqual([...rust].filter((c) => !new RegExp(`\\b${c}\\b`).test(doc)), []);
});

test('mọi sự kiện, công cụ của trợ lý và loại đề xuất có trong docs/contract-v2.md', async () => {
  const src = ['commands', 'monitor', 'tray', 'update'].map((f) => read(`src-tauri/src/${f}.rs`)).join('\n');
  const { ACTION_KINDS } = await import('../../src/lib/aiActions.js');
  const names = [...all(src, /emit\("(\w+)"/g), ...all(read('src-tauri/src/core/agent_tools.rs'), /tool\("(\w+)"/g), ...Object.keys(ACTION_KINDS)];
  assert.ok(names.length > 35, `chỉ thấy ${names.length} tên`);
  assert.deepEqual(names.filter((n) => !new RegExp(`\`${n}\\b`).test(doc)), []);
});

test('mock coi đúng những dịch vụ backend coi là quan trọng', () => {
  const list = (text, re) => (text.match(re)[1].match(/["'](\w+)["']/g) || []).map((x) => x.slice(1, -1)).sort();
  assert.deepEqual(list(read('src/lib/mock.js'), /const CRITICAL = new Set\(\[([\s\S]*?)\]\)/), list(read('src-tauri/src/core/mod.rs'), /pub const CRITICAL: &\[&str\] = &\[([\s\S]*?)\];/));
});
