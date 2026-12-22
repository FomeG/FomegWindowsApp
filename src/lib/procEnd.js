// Kết thúc tiến trình: phần dùng chung của trang Tiến trình, trang Cổng và popup đề xuất của trợ lý.
import * as api from './api.js';
import { t } from './i18n.svelte.js';

/** Đích gửi backend: PID + lúc bắt đầu, lấy từ chính đối tượng đang hiện (không tra lại theo PID, vì Windows dùng lại PID). */
export const procRef = (p) => ({ pid: p.pid, start_ms: p.start_ms || p.started || 0 });

/** svchost của Windows: một tiến trình chứa nhiều dịch vụ. */
export const isServiceHost = (p) => p.kind === 'windows' && (p.name || '').toLowerCase() === 'svchost.exe';

/** Đọc kết quả proc_kill. `gone` = đã thoát trước khi kịp kết thúc: cũng không còn chạy, nên không phải lỗi.
 *  -> { ended: [pid], gone: [pid], open: [pid] được yêu cầu đóng nhưng chưa đóng, own: số tiến trình của app này được giữ lại, errors: [chữ] } */
export function killOutcome(res, nameOf = () => '') {
  const out = { ended: [], gone: [], open: [], own: 0, errors: [] };
  const line = (pid, text) => {
    const name = nameOf(pid);
    out.errors.push(`PID ${pid}${name ? ` (${name})` : ''}: ${text || t('procs.err.generic')}`);
  };
  for (const x of res) {
    if (x.ok) out.ended.push(x.pid);
    else if (x.code === 'gone') out.gone.push(x.pid);
    else if (x.code === 'own') out.own++;
    else if (x.code === 'open') out.open.push(x.pid);
    else line(x.pid, x.error);
    for (const l of x.left || []) {
      if (l.code === 'own') out.own++;
      else line(l.pid, l.error);
    }
  }
  return out;
}

/** Danh sách cổng; lần đo gần nhất chưa có tên của chương trình nào đó thì đợi lần đo tới rồi đọc lại một lần. */
export async function readPorts() {
  let r = await api.portsList(true);
  if (r?.pending) {
    await new Promise((done) => setTimeout(done, 600));
    r = await api.portsList(true);
  }
  return r?.uses || [];
}

/** Kết thúc các chương trình đang giữ cổng. `uses` = các dòng PortUse người dùng đã xác nhận. Chương trình đã thôi giữ
 *  cổng thì không đụng tới. -> Map cổng -> '' (cổng đã trống) | lý do chưa trống */
export async function freePorts(uses) {
  const id = (u) => `${u.pid}:${u.proto}:${u.port}`;
  const before = new Set(((await api.portsList(true))?.uses || []).map(id));
  const held = uses.filter((u) => before.has(id(u)));
  const targets = [...new Map(held.map((u) => [u.pid, procRef(u)])).values()];
  const by = new Map(((targets.length && (await api.procKill(targets))) || []).map((x) => [x.pid, x]));
  // đọc lại: chương trình có thể được mở lại ngay (dịch vụ giám sát, nodemon…) và giữ cổng tiếp
  const after = (await readPorts()).filter((u) => uses.some((v) => v.port === u.port && v.proto === u.proto));
  return new Map([...new Set(uses.map((u) => u.port))].map((port) => {
    const still = after.filter((u) => u.port === port);
    if (!still.length) return [port, ''];
    const bad = held.filter((u) => u.port === port).map((u) => by.get(u.pid) ?? { pid: u.pid }).find((x) => !x.ok && x.code !== 'gone');
    if (bad) return [port, `PID ${bad.pid}: ${bad.error || t('procs.err.no_reply')}`];
    return [port, t('ports.err.held_again', { procs: [...new Set(still.map((u) => `${u.name || '?'} (${u.pid})`))].join(', ') })];
  }));
}
