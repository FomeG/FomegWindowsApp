// Số liệu hệ thống (src/lib/sys.svelte.js): khoảng không ai đo thành chỗ ngắt nét, thông tin máy đọc lại khi ổ đĩa / GPU đổi,
// bộ đếm GPU hỏng không thành 0 %.
import test from 'node:test';
import assert from 'node:assert/strict';

const mem = new Map();
globalThis.localStorage = { getItem: (k) => mem.get(k) ?? null, setItem: (k, v) => mem.set(k, String(v)), removeItem: (k) => mem.delete(k) };
globalThis.document = { hidden: false, addEventListener() {}, documentElement: { dataset: {}, style: {}, classList: { toggle() {}, add() {}, remove() {} } } };
const answers = new Map();
const calls = [];
const handlers = [];
const events = new Map();
globalThis.window = {
  addEventListener() {},
  removeEventListener() {},
  dispatchEvent() {},
  __TAURI_INTERNALS__: {
    transformCallback: (fn) => handlers.push(fn) - 1,
    invoke: async (cmd, args) => {
      calls.push([cmd, args]);
      if (cmd === 'plugin:event|listen') events.set(args.event, handlers[args.handler]);
      return answers.has(cmd) ? answers.get(cmd)(args) : null;
    },
  },
};

const T0 = 1_800_000_000_000 - (1_800_000_000_000 % 5000);
const S = 1000, MIN = 60 * S;
const disk = (id, name = `Đĩa ${id}`) => ({ id, name, active: 1, read: 2, write: 3 });
const gpu = (id) => ({ id, name: `Card ${id}`, util: 7, engines: [{ name: '3D', util: 7 }], ded_used: 5, ded_total: 10, shared_used: 5, shared_total: 10 });
const sample = (t, more = {}) => ({ t, cpu: { total: 10, cores: [10, 10], mhz: 3000 }, mem: { used: 1, total: 2 }, disks: [disk('0')], nets: [], gpus: [gpu('0')], gpu_counters: true, ...more });
const info = (disks) => ({ disks: disks.map((id) => ({ id, name: `Đĩa ${id}`, ssd: null })), gpus: [{ id: '0', name: 'Card 0' }] });

// lịch sử lúc mở app: 60 mẫu, rồi 20 phút không đo, rồi 10 mẫu
const ts = [...Array(60).keys()].map((i) => T0 + i * S).concat([...Array(10).keys()].map((i) => T0 + 21 * MIN + i * S));
answers.set('metrics_history', ({ since }) => (since == null ? { t: ts, cpu: ts.map(() => 5), mem: ts.map(() => 5), disks: {}, nets: {}, gpus: {} } : { t: [], cpu: [], mem: [] }));
let present = ['0'];
answers.set('system_info', () => info(present));

const { sys } = await import('../../src/lib/sys.svelte.js');
const settle = () => new Promise((r) => setTimeout(r, 5));
const emit = (m) => events.get('metrics')({ event: 'metrics', payload: m });
const breaks = () => sys.h.t.filter((_, i) => Number.isNaN(sys.h.cpu[i]));
const aligned = () => [sys.h.cpu, sys.h.mem, ...sys.h.cores, ...Object.values(sys.h.disks).flatMap(Object.values), sys.h.gpus['0']?.util ?? sys.h.cpu].every((a) => a.length === sys.h.t.length);
const asked = () => calls.filter(([c, a]) => c === 'system_info' && a.refresh).length;

test('khoảng trống trong lịch sử lúc mở app: một chỗ ngắt ở giữa', async () => {
  sys.init();
  await settle();
  assert.equal(sys.h.t.length, 71);
  const mid = (T0 + 59 * S + T0 + 21 * MIN) / 2;
  assert.deepEqual(breaks(), [mid]);
  assert.ok(sys.h.t.every((t, i) => !i || t > sys.h.t[i - 1]));
});

test('máy ngủ lúc app đang mở: ngắt nét, và còn nguyên sau khi gộp phần cũ hơn 15 phút', async () => {
  let t = T0 + 22 * MIN;
  for (let i = 0; i < 5; i++) emit(sample(t + i * S));
  await settle();
  const before = breaks().length;
  t += 10 * MIN; // ngủ 10 phút
  emit(sample(t));
  await settle();
  assert.equal(breaks().length, before + 1);
  assert.ok(aligned());
  const at = breaks().at(-1);
  for (let i = 1; i <= 17 * 60; i++) emit(sample(t + i * S));
  await settle();
  assert.ok(sys.h.t.length < 71 + 6 + 17 * 60, 'đã gộp');
  assert.ok(breaks().includes(at));
  assert.ok(aligned());
});

test('app ẩn nhưng vẫn đo thưa: không ngắt', async () => {
  const last = sys.h.t.at(-1), n = breaks().length;
  const idle = [...Array(12).keys()].map((i) => last + (i + 1) * 5 * S);
  answers.set('metrics_history', () => ({ t: idle, cpu: idle.map(() => 5), mem: idle.map(() => 5) }));
  emit(sample(last + 65 * S));
  await settle();
  assert.equal(breaks().length, n);
  assert.ok(aligned());
  answers.set('metrics_history', () => ({ t: [], cpu: [], mem: [] }));
});

test('ổ vừa cắm: đọc lại thông tin máy đúng một lần; danh sách đĩa trống thì không', async () => {
  let t = sys.h.t.at(-1);
  assert.equal(asked(), 0);
  present = ['0', '1'];
  const two = { disks: [disk('0'), disk('1')] };
  emit(sample((t += S), two));
  emit(sample((t += S), two));
  await settle();
  emit(sample((t += S), two));
  assert.equal(asked(), 1);
  assert.equal(sys.info.disks.length, 2);
  emit(sample((t += S), { disks: [] })); // bộ đếm hỏng, không phải hết đĩa
  assert.equal(asked(), 1);
  // rút ra rồi cắm ổ khác cùng số: hai lần đổi, hai lần đọc
  present = ['0'];
  emit(sample((t += S)));
  await settle();
  present = ['0', '1'];
  emit(sample((t += S), two));
  await settle();
  assert.equal(asked(), 3);
  // backend trả danh sách khác `metrics`: không hỏi mãi
  present = ['0'];
  const three = { disks: [disk('0'), disk('1'), disk('2')] };
  for (let i = 0; i < 5; i++) { emit(sample((t += S), three)); await settle(); }
  assert.equal(asked(), 4);
});

test('bộ đếm GPU hỏng: biểu đồ để trống, không vẽ 0 %', () => {
  let t = sys.h.t.at(-1);
  assert.equal(sys.gpuOn, true);
  emit(sample((t += S), { gpu_counters: false, gpus: [{ ...gpu('0'), util: 0 }] }));
  const g = sys.h.gpus['0'];
  assert.equal(sys.gpuOn, false);
  assert.ok([g.util, g.ded, g.shared, g.eng['3D']].every((a) => Number.isNaN(a.at(-1))));
  assert.equal(sys.h.cpu.at(-1), 10);
  assert.ok(aligned());
});
