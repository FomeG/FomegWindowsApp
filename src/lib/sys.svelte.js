// Store số liệu hệ thống (contract v2): mẫu `metrics` mới nhất, thông tin tĩnh, lịch sử dạng cột.
//
// Hiệu năng:
// - `m` là $state.raw: mỗi tick thay một đối tượng, component chỉ đọc trường cần.
// - Lịch sử `h` là các mảng thường (không reactive) + bộ đếm `hv`; biểu đồ vẽ lại khi `hv` đổi.
// - Độ dài lịch sử = prefs.historyMs (Cài đặt → Cập nhật & hiệu năng, 15 phút – 6 giờ). Như state.rs::History: 15 phút
//   gần nhất giữ mọi mẫu, phần cũ hơn gộp mỗi ô 5 s (giá trị cao nhất, `#thin`). Cắt và gộp theo lô (chỉ khi phần cần xử lý
//   đã quá ≥ 1 phút) để không splice mỗi tick.
// - Mọi chuỗi trong lịch sử có cùng độ dài với `h.t`; thiết bị/chuỗi chỉ có từ sự kiện sống
//   (từng lõi, engine GPU, VRAM) được đệm NaN cho phần lịch sử cũ (biểu đồ bỏ qua NaN).
// - Cửa sổ ẩn / thu nhỏ / tạm dừng thì không có sự kiện `metrics`; mẫu sống đầu tiên sau khoảng trống lấy phần backend đã
//   đo trong lúc đó bằng metrics_history({ since }) (`#fill`). Lịch sử còn trống (lần tải đầu lỗi / quá sớm) thì lấy hết.
// - Khoảng không ai đo (máy ngủ, "không lấy mẫu khi ẩn") nhận một điểm NaN ở giữa (`#gaps`): biểu đồ ngắt nét ở đó.
import * as api from './api.js';
import { prefs, loadPref, savePref } from './prefs.svelte.js';
import { toasts } from './toasts.svelte.js';
import { errText, lowerBound } from './format.js';
import { t } from './i18n.svelte.js';
import { win } from './win.svelte.js';

export const INTERVALS = [500, 1000, 2000, 5000, 0];
/** Độ dài lịch sử chọn được (ms): 15 phút, 30 phút, 1 giờ (mặc định), 3 giờ, 6 giờ – cùng danh sách với state.rs. */
export const HISTORY_CHOICES = [900_000, 1_800_000, 3_600_000, 10_800_000, 21_600_000];
export const HISTORY_DEFAULT = 3_600_000;
// Giống state.rs: 15 phút gần nhất giữ mọi mẫu, cũ hơn gộp mỗi ô 5 s (giá trị cao nhất, như Chart gộp theo cột pixel).
const FINE_MS = 15 * 60_000;
const COARSE_MS = 5000;
const BATCH_MS = 60_000; // cắt / gộp theo lô: chỉ khi phần cần xử lý đã quá ≥ 1 phút
const GAP_MS = 10_000; // mẫu sống cách mẫu trước hơn mức này = vừa ẩn / thu nhỏ / tạm dừng -> lấy phần thiếu từ backend

/** Độ dài lịch sử đang chọn (ms); giá trị lưu sai -> 1 giờ. */
export function historyLen() {
  return HISTORY_CHOICES.includes(prefs.historyMs) ? prefs.historyMs : HISTORY_DEFAULT;
}
/** Số điểm lịch sử giữ trong `ms` nếu cửa sổ mở suốt, ở chu kỳ hiện tại (tạm dừng: chu kỳ khi ẩn). */
export function historyPoints(ms) {
  const step = prefs.interval > 0 ? prefs.interval : prefs.idleMs || COARSE_MS;
  return Math.min(ms, FINE_MS) / step + Math.max(0, ms - FINE_MS) / Math.max(step, COARSE_MS);
}
/**
 * Byte cho một điểm lịch sử trên máy này: backend (HistPoint + Vec + chuỗi id, state.rs: ~150 B + ~80 B mỗi đĩa / card mạng /
 * GPU) + các mảng của giao diện (8 B mỗi số × ~1,25 dư của mảng, gồm cả từng lõi, engine GPU, VRAM).
 */
export function historyPointBytes() {
  const m = sys.m;
  const D = m?.disks?.length ?? 2, N = m?.nets?.length ?? 2, G = m?.gpus?.length ?? 1, L = m?.cpu?.cores?.length ?? 8;
  const E = m?.gpus ? m.gpus.reduce((s, g) => s + (g.engines?.length || 0), 0) : 4;
  return 150 + 80 * (D + N + G) + 10 * (3 + L + 3 * D + 2 * N + 3 * G + E);
}

function pad(n) {
  return new Array(n).fill(NaN);
}

/** Các đĩa và GPU đang có, để biết system_info đã cũ chưa (`metrics` và `system_info` dùng chung id và tên). */
const devices = (x) => JSON.stringify([x?.disks, x?.gpus].map((l) => (l || []).map((d) => [d.id, d.name])));

class Sys {
  m = $state.raw(null); // mẫu metrics mới nhất
  info = $state.raw(null); // system_info()
  lastT = $state(0); // thời điểm (máy khách) nhận mẫu gần nhất
  now = $state(Date.now()); // đồng hồ 1 s cho "Cập nhật Ns trước"
  hv = $state(0); // phiên bản lịch sử

  /** Lịch sử: t, cpu, mem, cores[i], disks[id]{active,read,write}, nets[id]{rx,tx}, gpus[id]{util,eng{name},ded,shared} */
  h = { t: [], cpu: [], mem: [], cores: [], disks: {}, nets: {}, gpus: {} };
  #all = []; // mọi mảng chuỗi (để đệm/cắt đồng loạt)
  #started = false;
  #trayHint = false; // vừa thu xuống khay lần đầu: nhắc một lần khi cửa sổ hiện lại
  #histLoaded = false;
  #pending = []; // mẫu sống nhận trước khi có metrics_history
  #coarseEnd = 0; // h.t[0..#coarseEnd) đã gộp theo ô 5 s
  #filling = false; // đang lấp khoảng trống bằng metrics_history({ since })
  #slowest = Math.max(5000, prefs.interval || 0, prefs.idleMs || 0); // chu kỳ đo thưa nhất đã dùng trong phiên
  #asked = ''; // danh sách thiết bị đã đọc lại system_info

  /** Windows có cho số tải GPU không (false = bộ đếm hiệu năng hỏng / bị tắt: đừng hiện 0 %). */
  get gpuOn() {
    return this.m?.gpu_counters !== false;
  }

  init() {
    if (this.#started) return;
    this.#started = true;
    this.#all = [this.h.cpu, this.h.mem];
    api.systemInfo().then((i) => (this.info = i)).catch((e) => toasts.error(t('perf.toast.info_fail'), [errText(e)]));
    api.listen('metrics', (m) => this.onMetrics(m)).catch((e) => toasts.error(t('perf.toast.metrics_fail'), [errText(e)]));
    api.metricsHistory()
      .then((hist) => this.#loadHistory(hist))
      .catch(() => this.#loadHistory(null));
    if (prefs.interval !== 1000) this.setInterval(prefs.interval, true);
    if (prefs.idleMs !== 5000) this.setIdle(prefs.idleMs, true);
    // Backend mặc định 1 giờ, không lưu: gửi lại độ dài đã chọn (giá trị lưu sai được đưa về 1 giờ ở setHistory).
    if (prefs.historyMs !== HISTORY_DEFAULT) this.setHistory(prefs.historyMs, true);
    // Nút đóng thu xuống khay hệ thống (tuỳ chọn ở Cài đặt → Windows). Backend mặc định tắt cho tới khi được báo.
    api.setCloseToTray(prefs.trayOnClose).catch(() => {});
    api.listen('tray', (e) => {
      if (e?.hidden) {
        if (!loadPref('ui:trayHint', false)) this.#trayHint = true;
      } else {
        this.now = Date.now();
        if (this.#trayHint) {
          this.#trayHint = false;
          savePref('ui:trayHint', true);
          toasts.info(t('shell.tray.hint_title'), [t('shell.tray.hint')]);
        }
      }
    }).catch(() => {});

    // backend tự biết lúc cửa sổ thu nhỏ / ở khay (tray.rs); chỉ báo thêm khi chính trang bị WebView2 coi là khuất
    const vis = () => api.setVisible(!document.hidden).catch(() => {});
    document.addEventListener('visibilitychange', vis);
    if (document.hidden) vis();
    win.init();
    // Đồng hồ cho thanh trạng thái: không có hẹn giờ nào khi cửa sổ khuất.
    let clock = 0;
    const tick = (hidden) => {
      clearInterval(clock);
      if (hidden) return;
      this.now = Date.now();
      clock = setInterval(() => (this.now = Date.now()), 1000);
    };
    win.onChange(tick);
    tick(win.hidden);
  }

  /** Tiếp tục cập nhật với chu kỳ trước khi tạm dừng (mở app lúc đang tạm dừng: 1 giây). */
  resume() {
    return this.setInterval(this.#runMs);
  }
  #runMs = prefs.interval || 1000;

  async setInterval(ms, silent = false) {
    const prev = prefs.interval;
    if (ms) this.#runMs = ms;
    this.#slowest = Math.max(this.#slowest, ms);
    prefs.set('interval', ms);
    try {
      await api.setTickInterval(ms);
    } catch (e) {
      prefs.set('interval', prev);
      if (!silent) toasts.error(t('perf.toast.interval_fail'), [errText(e)]);
    }
  }

  async setIdle(ms, silent = false) {
    const prev = prefs.idleMs;
    this.#slowest = Math.max(this.#slowest, ms);
    prefs.set('idleMs', ms);
    try {
      await api.setIdleInterval(ms);
    } catch (e) {
      prefs.set('idleMs', prev);
      if (!silent) toasts.error(t('perf.toast.idle_fail'), [errText(e)]);
    }
  }

  /** Đổi độ dài lịch sử (Cài đặt → Cập nhật & hiệu năng). Ngắn hơn = giao diện bỏ ngay phần cũ, backend ở lần đo tới. */
  async setHistory(ms, silent = false) {
    if (!HISTORY_CHOICES.includes(ms)) ms = HISTORY_DEFAULT;
    const prev = historyLen();
    prefs.set('historyMs', ms);
    try {
      await api.setHistoryLen(ms);
      const ts = this.h.t;
      if (this.#dropOlder((ts.length ? ts[ts.length - 1] : Date.now()) - ms)) this.hv++;
    } catch (e) {
      prefs.set('historyMs', prev);
      if (!silent) toasts.error(t('perf.toast.history_fail'), [errText(e)]);
    }
  }

  // ---------- lịch sử ----------
  #series(arr) {
    this.#all.push(arr);
    return arr;
  }

  #loadHistory(hist) {
    const h = this.h;
    if (hist && Array.isArray(hist.t) && hist.t.length) {
      const n = hist.t.length;
      const take = (a) => (Array.isArray(a) && a.length === n ? a.slice() : pad(n));
      h.t.push(...hist.t);
      h.cpu.push(...take(hist.cpu));
      h.mem.push(...take(hist.mem));
      for (const [id, d] of Object.entries(hist.disks || {})) {
        h.disks[id] = { active: this.#series(take(d.active)), read: this.#series(take(d.read)), write: this.#series(take(d.write)) };
      }
      for (const [id, d] of Object.entries(hist.nets || {})) {
        h.nets[id] = { rx: this.#series(take(d.rx)), tx: this.#series(take(d.tx)) };
      }
      for (const [id, u] of Object.entries(hist.gpus || {})) {
        h.gpus[id] = { util: this.#series(take(u)), eng: {}, ded: this.#series(pad(n)), shared: this.#series(pad(n)) };
      }
    }
    this.#histLoaded = true;
    const last = h.t.length ? h.t[h.t.length - 1] : 0;
    if (last) this.#dropOlder(last - historyLen()); // backend có thể còn giữ dài hơn (chưa nhận set_history_len)
    for (const m of this.#pending) if (m.t > last) this.#push(m);
    this.#pending = [];
    this.#gaps(0);
    this.hv++;
  }

  // Ổ vừa cắm / rút, GPU đổi: thông tin tĩnh đã cũ, đọc lại một lần cho mỗi danh sách mới. Danh sách đĩa trống = bộ đếm hỏng,
  // không phải máy hết đĩa.
  #checkDevices(m) {
    if (!this.info || !m.disks?.length) return;
    const now = devices(m);
    if (now === this.#asked || now === devices(this.info)) return;
    this.#asked = now;
    api.systemInfo(true).then((i) => { if (now === this.#asked) this.info = i; }).catch(() => {});
  }

  onMetrics(m) {
    if (!m) return;
    this.m = m;
    this.lastT = Date.now();
    this.now = this.lastT;
    this.#checkDevices(m);
    if (!this.#histLoaded) {
      this.#pending.push(m);
      return;
    }
    // Vừa ẩn / thu nhỏ / tạm dừng (không có sự kiện trong lúc đó): lấy phần backend đã đo trong khoảng trống.
    // Chưa có lịch sử (metrics_history lỗi hoặc gọi trước mẫu đầu tiên của monitor): lấy hết những gì backend đang giữ.
    const n = this.h.t.length, last = n ? this.h.t[n - 1] : null;
    if (!this.#filling && (!n || m.t - last > Math.max(GAP_MS, 3 * (prefs.interval || 1000)))) this.#fill(last);
    this.#push(m);
    this.hv++;
  }

  #push(m) {
    const h = this.h;
    if (h.t.length && m.t <= h.t[h.t.length - 1]) this.#dropNewer(m.t);
    const n = h.t.length;
    h.t.push(m.t);
    h.cpu.push(m.cpu?.total ?? NaN);
    h.mem.push(m.mem?.used ?? NaN);
    const cores = m.cpu?.cores || [];
    for (let i = 0; i < cores.length; i++) {
      if (!h.cores[i]) h.cores[i] = this.#series(pad(n));
      h.cores[i].push(cores[i]);
    }
    for (const d of m.disks || []) {
      let s = h.disks[d.id];
      if (!s) s = h.disks[d.id] = { active: this.#series(pad(n)), read: this.#series(pad(n)), write: this.#series(pad(n)) };
      s.active.push(d.active); s.read.push(d.read); s.write.push(d.write);
    }
    for (const d of m.nets || []) {
      let s = h.nets[d.id];
      if (!s) s = h.nets[d.id] = { rx: this.#series(pad(n)), tx: this.#series(pad(n)) };
      s.rx.push(d.rx); s.tx.push(d.tx);
    }
    for (const g of m.gpus || []) {
      let s = h.gpus[g.id];
      if (!s) s = h.gpus[g.id] = { util: this.#series(pad(n)), eng: {}, ded: this.#series(pad(n)), shared: this.#series(pad(n)) };
      const known = m.gpu_counters !== false; // không đo được: để trống, không phải 0 %
      s.util.push(known ? g.util : NaN);
      s.ded.push(known ? g.ded_used : NaN);
      s.shared.push(known ? g.shared_used : NaN);
      for (const e of g.engines || []) {
        let a = s.eng[e.name];
        if (!a) a = s.eng[e.name] = this.#series(pad(n));
        a.push(known ? e.util : NaN);
      }
    }
    // chuỗi không có trong mẫu này (thiết bị biến mất) -> đệm để giữ thẳng hàng
    const len = n + 1;
    for (const a of this.#all) if (a.length < len) a.push(NaN);
    // cắt phần quá độ dài + gộp phần quá 15 phút, theo lô (như state.rs::History::push)
    const keepCut = m.t - historyLen();
    if (h.t[0] < keepCut - BATCH_MS) this.#dropOlder(keepCut);
    const fineCut = m.t - FINE_MS;
    if (h.t[this.#coarseEnd] < fineCut - BATCH_MS) this.#thin(this.#coarseEnd, lowerBound(h.t, fineCut));
  }

  /** Bỏ các điểm có t < cut ở mọi chuỗi. Trả true nếu có bỏ. */
  #dropOlder(cut) {
    const h = this.h, k = lowerBound(h.t, cut);
    if (!k) return false;
    h.t.splice(0, k);
    for (const a of this.#all) a.splice(0, k);
    this.#coarseEnd = Math.max(0, this.#coarseEnd - k);
    return true;
  }

  // Đồng hồ máy lùi: bỏ các điểm có t >= tm (như state.rs) thay vì bỏ qua mọi mẫu sống tới khi đồng hồ đuổi kịp.
  #dropNewer(tm) {
    const h = this.h, k = lowerBound(h.t, tm);
    h.t.length = k;
    for (const a of this.#all) if (a.length > k) a.length = k;
    this.#coarseEnd = Math.min(this.#coarseEnd, k);
  }

  // Gộp h.t[a..b) (đã cũ hơn 15 phút) thành một điểm mỗi ô 5 s, nối tiếp điểm gộp a - 1: giữ t của mẫu đầu ô và giá trị
  // cao nhất của từng chuỗi (NaN bị bỏ qua). Gộp lại một điểm đã gộp không đổi gì.
  #thin(a, b) {
    const h = this.h, all = [h.t, ...this.#all];
    let w = a - 1, slot = w >= 0 ? Math.floor(h.t[w] / COARSE_MS) : NaN;
    for (let i = a; i < b; i++) {
      const s = Math.floor(h.t[i] / COARSE_MS);
      if (s !== slot) {
        w++;
        slot = s;
        if (w !== i) for (const arr of all) arr[w] = arr[i];
      } else {
        for (const arr of this.#all) {
          const v = arr[i];
          if (v > arr[w] || arr[w] !== arr[w]) arr[w] = v;
        }
      }
    }
    const drop = b - (w + 1);
    if (drop > 0) for (const arr of all) arr.splice(w + 1, drop);
    this.#coarseEnd = Math.max(0, w + 1);
  }

  // from = t của điểm cuối trước khoảng trống; null = chưa có lịch sử -> lấy hết.
  async #fill(from) {
    this.#filling = true;
    try {
      this.#insert(from ?? -Infinity, await api.metricsHistory(from));
    } catch {
      // không lấp được: giữ khoảng trống
    } finally {
      this.#filling = false;
      this.#gaps(from ?? 0);
      this.hv++;
    }
  }

  // Hai điểm cách nhau quá xa (từ t = from trở đi) = khoảng không ai đo: thêm một điểm NaN ở GIỮA để biểu đồ ngắt nét. Không đặt
  // sát mẫu cuối: #thin gộp các điểm cùng ô 5 s và bỏ NaN, dấu sẽ mất sau 15 phút. Ngưỡng theo chu kỳ thưa nhất đã dùng.
  #gaps(from) {
    const h = this.h, limit = Math.max(GAP_MS, 3 * this.#slowest);
    const mark = (i) => h.cpu[i] !== h.cpu[i]; // mẫu thật luôn có số CPU
    for (let i = Math.max(1, lowerBound(h.t, from)); i < h.t.length; i++) {
      if (h.t[i] - h.t[i - 1] <= limit || mark(i) || mark(i - 1)) continue;
      h.t.splice(i, 0, Math.round((h.t[i - 1] + h.t[i]) / 2));
      for (const arr of this.#all) arr.splice(i, 0, NaN);
      if (i < this.#coarseEnd) this.#coarseEnd++;
      i++;
    }
  }

  // Chèn các điểm backend đo trong lúc không có sự kiện (from < t < mẫu sống đầu tiên sau khoảng trống).
  // Chuỗi chỉ có từ sự kiện sống (từng lõi, engine GPU, VRAM) nhận NaN = biểu đồ ngắt đoạn.
  #insert(from, hist) {
    const h = this.h;
    if (!Array.isArray(hist?.t) || !hist.t.length) return;
    const p = lowerBound(h.t, from + 1);
    const end = p < h.t.length ? h.t[p] : Infinity;
    const a = lowerBound(hist.t, from + 1), b = lowerBound(hist.t, end), k = b - a;
    if (k <= 0) return;
    const n = h.t.length, src = new Map();
    const col = (local, remote) => {
      if (Array.isArray(remote) && remote.length === hist.t.length) src.set(local, remote);
    };
    col(h.cpu, hist.cpu);
    col(h.mem, hist.mem);
    for (const [id, d] of Object.entries(hist.disks || {})) {
      const s = (h.disks[id] ??= { active: this.#series(pad(n)), read: this.#series(pad(n)), write: this.#series(pad(n)) });
      col(s.active, d?.active); col(s.read, d?.read); col(s.write, d?.write);
    }
    for (const [id, d] of Object.entries(hist.nets || {})) {
      const s = (h.nets[id] ??= { rx: this.#series(pad(n)), tx: this.#series(pad(n)) });
      col(s.rx, d?.rx); col(s.tx, d?.tx);
    }
    for (const [id, u] of Object.entries(hist.gpus || {})) {
      const s = (h.gpus[id] ??= { util: this.#series(pad(n)), eng: {}, ded: this.#series(pad(n)), shared: this.#series(pad(n)) });
      col(s.util, u);
    }
    const nan = pad(k);
    h.t.splice(p, 0, ...hist.t.slice(a, b));
    for (const arr of this.#all) arr.splice(p, 0, ...(src.get(arr)?.slice(a, b) ?? nan));
    this.#coarseEnd = 0; // lần đẩy tới gộp lại từ đầu (điểm đã gộp giữ nguyên)
    this.hv++;
  }
}

export const sys = new Sys();
// Chỉ bản dev: cho phép đo từ DevTools.
if (import.meta.env.DEV && typeof window !== 'undefined') window.__fomegSys = sys;

// Store dùng chung (một bản duy nhất): sửa file khi dev -> tải lại cả trang, tránh hai bản cũ / mới cùng chạy sau HMR.
if (import.meta.hot) import.meta.hot.decline();
