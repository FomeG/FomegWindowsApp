// Nhãn & định dạng dùng chung. Chữ lấy từ từ điển (i18n.svelte.js, khoá common.*); số theo ngôn ngữ đang chọn.
import { i18n, t, labels } from './i18n.svelte.js';

export const KIND_LABELS = labels({
  Run: 'common.kind.run',
  RegMove: 'common.kind.regmove',
  Folder: 'common.kind.folder',
  Task: 'common.kind.task',
  Service: 'common.kind.service',
  Packaged: 'common.kind.packaged',
  Svc: 'common.kind.service',
});
export const KIND_ORDER = ['Run', 'RegMove', 'Folder', 'Task', 'Service', 'Packaged'];

export const START_LABELS = labels({
  auto: 'common.start.auto',
  delayed: 'common.start.delayed',
  demand: 'common.start.demand',
  disabled: 'common.start.disabled',
  boot: 'common.start.boot',
  system: 'common.start.system',
});
export const START_ORDER = { boot: 0, system: 1, auto: 2, delayed: 3, demand: 4, disabled: 5 };
export const MODE_OPTIONS = ['auto', 'delayed', 'demand', 'disabled'];

export const STATE_LABELS = labels({
  running: 'common.state.running',
  stopped: 'common.state.stopped',
  starting: 'common.state.starting',
  stopping: 'common.state.stopping',
  paused: 'common.state.paused',
  pending: 'common.state.pending',
});
export const STATE_ORDER = { running: 0, starting: 1, stopping: 2, pending: 3, paused: 4, stopped: 5 };

/** chuỗi phụ thuộc ngôn ngữ -> getter của đối tượng; dùng `CRITICAL.tip` */
export const CRITICAL = labels({ tip: 'common.critical_tip' });

// Bộ định dạng số theo ngôn ngữ, tạo một lần cho mỗi (ngôn ngữ, số chữ số thập phân).
// `useGrouping`: chỉ số đếm có dấu phân cách hàng nghìn; số kèm đơn vị thì không ("1010 KB", vì "1.010 KB" dễ đọc thành 1 phẩy 01).
const nfCache = new Map();
function nf(d, useGrouping = false) {
  const k = i18n.intl + d + useGrouping;
  let f = nfCache.get(k);
  if (!f) {
    f = new Intl.NumberFormat(i18n.intl, { maximumFractionDigits: d, minimumFractionDigits: d, useGrouping });
    nfCache.set(k, f);
  }
  return f;
}


/** So sánh chữ (sắp xếp tên): giữ quy tắc tiếng Việt cho mọi ngôn ngữ để thứ tự không nhảy khi đổi ngôn ngữ. */
export const collator = new Intl.Collator('vi', { sensitivity: 'base', numeric: true });

/** MB -> "45 MB" / "1,6 GB" / "–" */
export function fmtMB(mb) {
  if (!(mb >= 0.5)) return '–';
  if (mb >= 1023.5) return nf(1).format(mb / 1024) + ' GB'; // làm tròn sẽ ra 1024 MB
  return nf(0).format(mb) + ' MB';
}

export function ramClass(mb) {
  if (mb >= 1500) return 'ram-hi';
  if (mb >= 400) return 'ram-mid';
  return '';
}

export function fmtGB(bytes, digits = 1) {
  if (!bytes) return '0 GB';
  const v = bytes / 1073741824;
  return nf(digits).format(v) + ' GB';
}

export function fmtInt(n) {
  return nf(0, true).format(n || 0);
}

/**
 * Chữ dùng để tìm: chữ thường, bỏ dấu ("Tệp tạm" -> "tep tam"), để gõ có dấu hay không đều ra. Luôn gọi cho CẢ chữ gõ vào lẫn chữ
 * trong bảng. Ô tìm (SearchBox) vẫn giữ đúng chữ người dùng gõ.
 */
export function fold(s) {
  const low = (s || '').toLowerCase();
  return /[^\x00-\x7f]/.test(low) ? low.normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/đ/g, 'd') : low; // i18n-ignore
}

/** ms -> "0,4 s" / "12 s"; `long`: theo chữ của ngôn ngữ ("0,4 giây"). */
export function fmtSecs(ms, long = false) {
  const s = nf(ms < 9950 ? 1 : 0).format((ms || 0) / 1000);
  return long ? t('common.dur.s', { s }) : s + ' s';
}
/** ms -> "12,3 ms" */
export const fmtMs = (ms) => nf(ms < 99.95 ? 1 : 0).format(ms || 0) + ' ms';

/** Mã phần tử của một hàng trong bảng cho `aria-activedescendant`: khoá của hàng có thể chứa dấu cách (đường dẫn), mã thì không được. */
export const rowDomId = (table, key) => `${table}-${String(key).replace(/\s/g, '_')}`;

/** Chỉ số đầu tiên có a[i] >= x trong mảng số tăng dần (tìm nhị phân). Dùng chung: Chart.svelte, sys.svelte.js. */
export function lowerBound(a, x) {
  let lo = 0, hi = a.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (a[mid] < x) lo = mid + 1; else hi = mid;
  }
  return lo;
}

export function fmtTime(t, seconds = true) {
  const d = new Date(t);
  const p = (n) => String(n).padStart(2, '0');
  return p(d.getHours()) + ':' + p(d.getMinutes()) + (seconds ? ':' + p(d.getSeconds()) : '');
}

export function errText(e) {
  if (e == null) return t('common.unknown_error');
  if (typeof e === 'string') return e;
  if (e.message) return e.message;
  try { return JSON.stringify(e); } catch { return String(e); }
}

/**
 * Lỗi thiếu quyền Admin: backend đặt ký tự ẩn này ở đầu câu (src-tauri/locales: errors.need_admin…), nên nhận ra được ở mọi ngôn ngữ
 * và cả khi câu lỗi được ghép vào câu khác. Dùng qua admin.helps(text).
 */
export const ADMIN_MARK = '\u2063';
export const needsAdmin = (text) => typeof text === 'string' && text.includes(ADMIN_MARK);
/** Người dùng vừa chọn Huỷ ở câu hỏi do Windows vẽ (cửa sổ Admin, core/ask.rs): không phải lỗi, toast bỏ qua. */
export const DECLINED_MARK = '\u2064';
export const declined = (text) => typeof text === 'string' && text.includes(DECLINED_MARK);

/** Mã những mục đã chọn mà bảng không hiện (bộ lọc, ô tìm). `id`: mục -> mã, như mã của hàng trong bảng. */
export function hiddenOf(chosen, rows, id = (x) => x.id) {
  if (!chosen.length) return new Set();
  const shown = new Set(rows.map((r) => r.id));
  return new Set(chosen.map(id).filter((k) => !shown.has(k)));
}

export async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    let ok = false;
    try { ok = document.execCommand('copy'); } catch {}
    ta.remove();
    return ok;
  }
}

/** Nhà phát hành của mục khởi động / dịch vụ để hiện, '' = không biết. */
export const makerText = (it) => it.publisher || (it.host ? t('startup.host', { exe: it.host }) : it.network ? t('startup.network') : '');
/** Vì sao không có nhà phát hành (chú thích khi trỏ chuột). */
export const makerTip = (it) => it.publisher || (it.host ? t('startup.host_tip', { exe: it.host }) : it.network ? t('startup.network_tip') : undefined);

// Chuỗi tìm kiếm của mỗi mục, đã qua fold (cache theo đối tượng; mục mới -> chuỗi mới).
const hayCache = new WeakMap();
export function haystack(it) {
  let h = hayCache.get(it);
  if (h === undefined) {
    h = fold([it.name, it.publisher, it.host, it.command, it.source, it.key1, it.key2, it.file_path, it.description].filter(Boolean).join('\n'));
    hayCache.set(it, h);
  }
  return h;
}

// ---------- v2: byte, tốc độ, phần trăm, thời lượng ----------
const UNITS = ['B', 'KB', 'MB', 'GB', 'TB'];

/** Byte -> "512 B" / "5,4 KB" / "12,9 GB" (hệ 1024 như Task Manager). */
export function fmtBytes(b, digits = 1) {
  if (!(b > 0)) return '0 B';
  let i = 0;
  let v = b;
  while (v >= 1023.5 && i < UNITS.length - 1) { v /= 1024; i++; } // từ 1023,5 làm tròn sẽ ra 1024
  return nf(i === 0 ? 0 : v >= 100 ? 0 : digits).format(v) + ' ' + UNITS[i];
}
/** Byte/giây -> "5,5 MB/s" */
export function fmtRate(b) {
  return fmtBytes(b) + '/s';
}
/** Byte/giây -> bit/giây kiểu Task Manager: "48 Kbps", "1,2 Mbps" */
export function fmtBits(b) {
  const bits = (b || 0) * 8;
  if (bits < 999.5) return nf(0).format(bits) + ' bps';
  if (bits < 999.5e3) return nf(bits < 1e4 ? 1 : 0).format(bits / 1e3) + ' Kbps';
  if (bits < 999.5e6) return nf(bits < 1e7 ? 1 : 0).format(bits / 1e6) + ' Mbps';
  return nf(1).format(bits / 1e9) + ' Gbps';
}
/** 27.43 -> "27%"; digits=1 -> "27,4%" */
export function fmtPct(v, digits = 0) {
  return nf(digits).format(v || 0) + '%';
}
/** Số giây -> "d:hh:mm:ss" (Task Manager) */
export function fmtUptime(s) {
  s = Math.max(0, Math.floor(s || 0));
  const d = Math.floor(s / 86400);
  const p = (n) => String(n).padStart(2, '0');
  return `${d}:${p(Math.floor((s % 86400) / 3600))}:${p(Math.floor((s % 3600) / 60))}:${p(s % 60)}`;
}
/** Số giây -> "3 ngày 4 giờ" / "2 giờ 5 phút" / "45 giây" (theo ngôn ngữ) */
export function fmtDuration(s) {
  s = Math.max(0, Math.floor(s || 0));
  if (s < 60) return t('common.dur.s', { s });
  if (s < 3600) return t('common.dur.m', { m: Math.floor(s / 60) });
  if (s < 86400) return t('common.dur.hm', { h: Math.floor(s / 3600), m: Math.floor((s % 3600) / 60) });
  return t('common.dur.dh', { d: Math.floor(s / 86400), h: Math.floor((s % 86400) / 3600) });
}
export function fmtGHz(mhz) {
  return nf(2).format((mhz || 0) / 1000) + ' GHz';
}

/** Loại đĩa (system_info.disks): '' khi chưa có thông tin hoặc ổ không trả lời (USB, thẻ nhớ, ổ ảo). */
export function diskType(info) {
  return info?.ssd == null ? '' : info.ssd ? 'SSD' : 'HDD';
}

/** Thanh RAM (system_info.mem_modules) -> các dòng đã gộp thanh giống nhau:
 *  "2 × Micron Technology 4ATF1G64HZ-3G2F1 · DDR4 · SODIMM · 8 GB · 3200 MT/s" */
export function memModuleLines(info) {
  const groups = new Map();
  for (const m of info?.mem_modules || []) {
    const parts = [[m.maker, m.part].filter(Boolean).join(' '), m.kind, m.form, fmtGB(m.size, 0), m.speed ? `${m.speed} MT/s` : ''].filter(Boolean);
    const key = parts.join(' · ');
    groups.set(key, (groups.get(key) || 0) + 1);
  }
  return [...groups].map(([k, n]) => (n > 1 ? `${n} × ${k}` : k));
}
/** Tóm tắt RAM: { speed, kind, form, used, slots } (giá trị rỗng/0 nếu firmware không khai báo). */
export function memSpec(info) {
  const ms = info?.mem_modules || [];
  const uniq = (k) => [...new Set(ms.map((m) => m[k]).filter(Boolean))].join(' / ');
  return { speed: Math.max(0, ...ms.map((m) => m.speed || 0)), kind: uniq('kind'), form: uniq('form'), used: ms.length, slots: info?.mem_slots || 0 };
}

// ---------- phạm vi của mục khởi động (ai bị ảnh hưởng) ----------
/** 'user' | 'machine' | 'system' | '' – suy ra từ khoá registry / loại mục. */
export function scopeOf(it) {
  if (it.kind === 'Service' || it.kind === 'Svc') return 'system';
  if (it.kind === 'Task') return '';
  const k = (it.key1 || '').slice(0, 4).toUpperCase();
  if (k === 'HKCU') return 'user';
  if (k === 'HKLM') return 'machine';
  return '';
}
export const SCOPE_LABELS = labels({ user: 'common.scope.user', machine: 'common.scope.machine', system: 'common.scope.system' });

/** Mục khởi động là mục "Chạy app cùng Windows" của chính app này – cùng quy tắc với autostart.rs::is_own. */
export function isOwnStart(it) {
  return (
    it?.kind === 'Run' &&
    (it.key3 || '').toLowerCase() === 'hkcu\\software\\microsoft\\windows\\currentversion\\run' &&
    (it.key2 || '').toLowerCase() === 'fomeg-windows-app' &&
    /(^|\\)fomeg-windows-app\.exe$/i.test(it.file_path || '')
  );
}
