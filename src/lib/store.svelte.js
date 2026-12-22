// Store trung tâm: danh sách mục, dịch vụ, RAM, cài đặt, trạng thái quét.
//
// Nguyên tắc hiệu năng:
// - `startup` / `services` là $state.raw: mỗi thay đổi thay bằng mảng mới, mục không đổi giữ nguyên
//   tham chiếu nên các hàng không bị render lại.
// - RAM sống nằm trong SvelteMap `ram` (id -> MB), theo dõi theo từng key: mỗi tick chỉ ô RAM
//   của id thay đổi được cập nhật; danh sách lọc/sắp xếp không phụ thuộc RAM sống.
// - Sắp xếp/lọc theo RAM dùng `ramSnap` (Map thường) + bộ đếm `snapVersion`.
import { SvelteMap, SvelteSet } from 'svelte/reactivity';
import * as api from './api.js';
import { prefs } from './prefs.svelte.js';
import { toasts, summarize } from './toasts.svelte.js';
import { win } from './win.svelte.js';
import { START_LABELS, STATE_LABELS, errText, fmtTime, CRITICAL } from './format.js';
import { t } from './i18n.svelte.js';

/** Bộ nguồn "như Task Manager" (mặc định của app). Mặc định của NGƯỜI DÙNG: `prefs.startupKinds` (Cài đặt → Các trang). */
export const DEFAULT_KINDS = ['Run', 'Folder'];
const isAutoMode = (m) => m === 'auto' || m === 'delayed';
/** Dịch vụ đang giữa đường, chưa tới "đang chạy" / "đã dừng". */
const isMoving = (s) => s.state === 'starting' || s.state === 'stopping' || s.state === 'pending';
/** Danh sách cũ hơn mức này thì đọc lại khi mở trang / hiện cửa sổ (một lần quét ~0,4 s). */
const FRESH_MS = 90_000;
/** Hỏi lại dịch vụ đang chuyển trạng thái: mỗi giây một lần, tối đa chừng này. */
const MOVING_MS = 60_000;

class Store {
  // dữ liệu
  startup = $state.raw([]);
  services = $state.raw([]);
  startupById = $derived(new Map(this.startup.map((i) => [i.id, i])));
  servicesById = $derived(new Map(this.services.map((i) => [i.id, i])));
  /** Dịch vụ đang chạy trong một tiến trình (theo lần đọc dịch vụ gần nhất). */
  servicesIn(pid) {
    return pid ? this.services.filter((s) => s.pid === pid) : [];
  }

  // quét
  scanning = $state(false);
  loaded = $state(false);
  /** lúc đọc xong danh sách gần nhất (0 = coi như đã cũ) */
  scannedAt = $state(0);
  tookMs = $state(0);
  timings = $state.raw([]);
  warnings = $state.raw([]);

  // cài đặt
  settings = $state({ restart_apps: false, is_admin: true, admin_session: false, exe_protected: true, webview_shared: true, other_user: null, log_path: '', log_dir: '', log_dir_custom: false });
  settingsLoaded = $state(false);
  restartPending = $state(false);

  // RAM
  ram = new SvelteMap();
  ramSnap = new Map();
  snapVersion = $state(0);
  ramUsed = $state(0);
  ramTotal = $state(0);
  top = $state.raw([]);

  // trạng thái thao tác
  pending = new SvelteSet(); // id đang xử lý
  selStartup = new SvelteSet();
  selServices = new SvelteSet();
  /** tăng sau mỗi lần app bật / tắt, đổi kiểu khởi động, chạy / dừng: "Thay đổi gần đây" đọc lại */
  changeSeq = $state(0);

  // giao diện
  page = $state('dashboard');
  confirmState = $state(null);
  /** Yêu cầu mở trang tới một mục: { list: 'startup' | 'services', id } – trang đọc rồi xoá. */
  focus = $state(null);
  // Bộ lọc trang Khởi động: tab bật/tắt + các nguồn đang chọn (mặc định chỉ Registry Run + Thư mục Startup,
  // giống Task Manager; mỗi lần mở app đều về mặc định). kinds rỗng = mọi nguồn.
  startupUi = $state({ q: '', tab: 'all', kinds: [...prefs.startupKinds], showMs: false, onlyRunning: false, sort: { key: 'name', desc: false } });
  // Bộ lọc trang Dịch vụ: tab trạng thái chạy + kiểu khởi động + chỉ bên thứ ba.
  servicesUi = $state({ q: '', tab: 'all', start: '', third: false, sort: { key: 'name', desc: false } });

  #started = false;
  #run = null; // lần quét đang chạy (nơi khác gọi scan() thì chờ chung)
  #loud = false; // lần quét này do người dùng bấm / lúc mở app: báo cảnh báo và lỗi
  #touched = new Set(); // id vừa bị thao tác của app đổi, từ lúc lần quét đang chạy bắt đầu
  #ops = 0; // số thao tác đang chờ backend
  #idle = [];
  #moving = new Map(); // tên dịch vụ -> lúc bắt đầu thấy nó đang chuyển trạng thái

  init() {
    if (this.#started) return;
    this.#started = true;
    api.getSettings()
      .then((s) => { this.settings = { ...this.settings, ...s }; this.settingsLoaded = true; })
      .catch((e) => toasts.error(t('startup.err.settings'), [errText(e)]));
    this.scan();
    api.listen('ram', (p) => this.onRam(p)).catch((e) => toasts.error(t('startup.err.ram'), [errText(e)]));
  }

  // ---------- quét ----------
  /** Props cho RefreshButton của các trang dùng danh sách khởi động / dịch vụ (F5 cũng gọi scan()). */
  get refreshProps() {
    const tip = [
      t('startup.refresh_tip'),
      this.scannedAt ? t('startup.read_at', { time: fmtTime(this.scannedAt) }) : '',
      ...this.timings.map(([l, ms]) => `${l}: ${ms} ms`),
    ].filter(Boolean).join('\n');
    return {
      onclick: () => this.scan(),
      busy: this.scanning,
      busyLabel: t('startup.scanning'),
      info: this.loaded && !this.scanning ? `${this.tookMs} ms` : '',
      title: tip,
    };
  }

  /** Đọc lại danh sách; đang đọc dở thì chờ chung lần đó. quiet = app tự đọc (trang vừa mở, popup đề xuất…): không quay nút Làm mới,
   *  không báo lại cảnh báo, không xếp lại theo RAM dưới tay người dùng. */
  scan({ quiet = false } = {}) {
    if (!quiet) this.#loud = this.scanning = true;
    this.#run ??= this.#read().finally(() => {
      this.#run = null;
      this.#loud = this.scanning = false;
    });
    return this.#run;
  }

  /** Vừa có thứ thêm / mất ở ngoài danh sách (gỡ ứng dụng, "Chạy app cùng Windows"): lần đọc đang dở cũng phải đọc lại. */
  rescan() {
    this.#touched.add('');
    return this.scan({ quiet: true });
  }

  /** Trang vừa mở hoặc cửa sổ vừa hiện lại: đọc lại nếu danh sách đã cũ (app có thể nằm ở khay nhiều ngày). */
  freshen() {
    if (this.loaded && !win.hidden && Date.now() - this.scannedAt > FRESH_MS) this.scan({ quiet: true });
  }

  async #read() {
    try {
      let r;
      // Bật / tắt trong lúc quét thì kết quả có thể là của trước lúc đó: đọc lại một lần (chỉ một, bấm liên tục cũng không quét mãi).
      for (const last of [false, true]) {
        if (this.#ops) await new Promise((ok) => this.#idle.push(ok));
        this.#touched.clear();
        r = await api.scan();
        if (last || (!this.#touched.size && !this.#ops)) break;
      }
      // vẫn vừa đổi tiếp: mục đó giữ như đang hiện
      const keep = (list, now) => (list || []).map((it) => (this.#touched.has(it.id) || this.pending.has(it.id) ? now.get(it.id) ?? it : it));
      this.startup = keep(r.startup, this.startupById);
      this.services = keep(r.services, this.servicesById);
      this.tookMs = r.took_ms || 0;
      this.timings = r.timings || [];
      this.warnings = r.warnings || [];
      if (this.#loud || !this.loaded) this.snapshotRam();
      this.loaded = true;
      this.scannedAt = this.#touched.size ? 0 : Date.now(); // còn thứ vừa đổi mà lần đọc này chưa chắc thấy: lần mở trang sau đọc lại
      this.#pruneSelection();
      if (this.#loud && this.warnings.length) toasts.warn(t('startup.scan_warn', { count: this.warnings.length }), this.warnings);
    } catch (e) {
      if (this.#loud || !this.loaded) toasts.error(t('startup.err.scan'), [errText(e)]);
    }
  }

  /** Khoá các hàng trong lúc backend làm; lần quét chạy song song biết hàng nào không được ghi đè. */
  #begin(ids) {
    this.#ops++;
    for (const id of ids) { this.pending.add(id); this.#touched.add(id); }
  }
  #end(ids) {
    for (const id of ids) { this.pending.delete(id); this.#touched.add(id); }
    if (!--this.#ops) for (const ok of this.#idle.splice(0)) ok();
    this.changeSeq++;
  }

  /** Gọi trong $effect của trang đang hiện dịch vụ: dịch vụ đang chuyển trạng thái được hỏi lại mỗi giây cho tới khi xong (tối đa 60
   *  giây), chỉ khi cửa sổ đang hiện. Trả hàm dọn cho $effect. */
  followMoving() {
    const names = this.services.filter((s) => isMoving(s) && !this.pending.has(s.id)).map((s) => s.key1);
    for (const n of this.#moving.keys()) if (!names.includes(n)) this.#moving.delete(n);
    for (const n of names) if (!this.#moving.has(n)) this.#moving.set(n, Date.now());
    const ask = names.filter((n) => Date.now() - this.#moving.get(n) < MOVING_MS);
    if (win.hidden || !ask.length) return;
    const timer = setTimeout(async () => {
      try {
        const rows = (await api.serviceStates(ask)) || [];
        this.#applyServices(new Map(rows.map((r) => [r.name, { state: r.state, pid: r.pid }])));
      } catch {} // không đọc được: thôi hỏi, hàng vẫn ghi "đang dừng" tới lần làm mới
    }, 1000);
    return () => clearTimeout(timer);
  }

  #pruneSelection() {
    for (const id of this.selStartup) if (!this.startupById.has(id)) this.selStartup.delete(id);
    for (const id of this.selServices) if (!this.servicesById.has(id)) this.selServices.delete(id);
  }

  // ---------- RAM ----------
  onRam(p) {
    if (!p) return;
    if (p.total) this.ramTotal = p.total;
    if (p.used != null) this.ramUsed = p.used;
    if (p.top) this.top = p.top;
    const items = p.items || [];
    if (p.reset) {
      const seen = new Set();
      for (const [id, mb] of items) {
        seen.add(id);
        if (this.ram.get(id) !== mb) this.ram.set(id, mb);
      }
      for (const id of [...this.ram.keys()]) if (!seen.has(id)) this.ram.delete(id);
      // lần đầu có dữ liệu RAM: chụp lại để sắp xếp theo RAM có ý nghĩa
      if (this.ramSnap.size === 0) this.snapshotRam();
    } else {
      for (const [id, mb] of items) this.ram.set(id, mb);
    }
  }

  /** Chụp RAM hiện tại để sắp xếp ổn định (hàng không nhảy khi RAM cập nhật). */
  snapshotRam() {
    this.ramSnap = new Map(this.ram);
    this.snapVersion++;
  }

  // ---------- thay thế phần tử ----------
  #replace(listName, updates) {
    if (!updates.size) return;
    this[listName] = this[listName].map((it) => updates.get(it.id) ?? it);
  }

  /** Cập nhật bản Svc và bản "Service" trong danh sách khởi động cho cùng tên dịch vụ. */
  #applyServices(svcByName) {
    if (!svcByName.size) return;
    const su = new Map();
    for (const s of this.services) {
      const n = svcByName.get(s.key1);
      if (n) su.set(s.id, { ...s, ...n, id: s.id, kind: 'Svc' });
    }
    this.#replace('services', su);
    const st = new Map();
    for (const it of this.startup) {
      if (it.kind !== 'Service') continue;
      const n = svcByName.get(it.key1);
      if (n) {
        st.set(it.id, {
          ...it,
          start_type: n.start_type ?? it.start_type,
          state: n.state ?? it.state,
          pid: n.pid ?? it.pid,
          shared: n.shared ?? it.shared,
          on: isAutoMode(n.start_type ?? it.start_type),
        });
      }
    }
    this.#replace('startup', st);
  }

  // ---------- bật/tắt mục khởi động ----------
  /** quiet: không báo toast. Trả Map id -> lỗi | '' (popup đề xuất của trợ lý tự báo). */
  async toggle(items, on, { quiet = false } = {}) {
    const todo = items.filter((it) => !this.pending.has(it.id) && it.on !== on);
    const results = new Map(items.filter((it) => it.on === on).map((it) => [it.id, '']));
    if (!todo.length) return results;
    // bản sao do phiên bản cũ của app cất ở phần registry của tài khoản, chương trình khác sửa được: cho xem đúng lệnh sẽ ghi lại
    // (cửa sổ Admin thì Windows hỏi, core/ask.rs)
    const old = on && !this.settings.admin_session ? todo.filter((it) => it.user_backup) : [];
    if (old.length) {
      const yes = await this.confirm({
        title: t('startup.confirm.restore_title'),
        message: [t('startup.confirm.restore', { count: old.length }), ...old.map((it) => `${it.name}\n${it.command}`)].join('\n\n'),
        okLabel: t('startup.confirm.restore_ok'),
      });
      if (!yes) return results;
    }
    const originals = new Map(todo.map((it) => [it.id, it]));
    // optimistic
    this.#replace('startup', new Map(todo.map((it) => [it.id, { ...it, on }])));
    const svcIds = this.#svcPendingIds(todo.filter((it) => it.kind === 'Service').map((it) => it.key1));
    const ids = [...new Set([...todo.map((it) => it.id), ...svcIds])];
    this.#begin(ids);
    let ok = 0;
    let perUser = false;
    const errors = [];
    try {
      const res = await api.toggleItems(todo, on);
      const upd = new Map();
      const svcSync = new Map();
      const byId = new Map((res || []).map((r) => [r.id, r]));
      for (const it of todo) {
        const r = byId.get(it.id);
        results.set(it.id, r && r.ok ? '' : r?.error || t('startup.err.no_response'));
        if (r && r.ok) {
          ok++;
          const ni = r.item ? { ...r.item } : { ...it, on };
          upd.set(it.id, ni);
          if (ni.kind === 'Service' && ni.key1) {
            svcSync.set(ni.key1, { start_type: ni.start_type, state: ni.state, pid: ni.pid });
            perUser ||= ni.per_user;
          }
        } else {
          upd.set(it.id, originals.get(it.id));
          errors.push(`${it.name}: ${r?.error || t('startup.err.no_response')}`);
        }
      }
      this.#replace('startup', upd);
      this.#applyServices(svcSync);
    } catch (e) {
      this.#replace('startup', originals);
      errors.length = 0;
      errors.push(errText(e));
      ok = 0;
      for (const it of todo) results.set(it.id, errText(e));
    } finally {
      this.#end(ids);
    }
    if (quiet) return results;
    if (todo.length === 1) {
      const name = todo[0].name;
      if (errors.length) toasts.error(t(on ? 'startup.toast.enable_failed' : 'startup.toast.disable_failed', { name }), errors);
      else toasts.success(t(on ? 'startup.toast.enabled' : 'startup.toast.disabled', { name }), perUser ? [t('startup.svc.toast.per_user')] : []);
    } else summarize(t(on ? 'startup.enable' : 'startup.disable'), t('startup.unit.items'), ok, errors, perUser ? [t('startup.svc.toast.per_user')] : []);
    return results;
  }

  // ---------- dịch vụ ----------
  #svcPendingIds(names) {
    const ids = [];
    for (const s of this.services) if (names.includes(s.key1)) ids.push(s.id);
    for (const s of this.startup) if (s.kind === 'Service' && names.includes(s.key1)) ids.push(s.id);
    return ids;
  }

  /** Từ 2 dịch vụ trở lên: hỏi trước, kể tên (một lần bấm ô đầu bảng chọn cả vài trăm dịch vụ). hidden: Set mã các mục đang bị ẩn. */
  #askServices(list, okLabel, key, hidden, note = '') {
    return this.confirm({ title: okLabel, message: [t(key, { count: list.length, n: list.length, mode: okLabel }), note].filter(Boolean).join('\n'), items: this.#askItems(list, hidden), okLabel, danger: true });
  }
  #askItems(list, hidden) {
    return list.map((s) => ({ label: s.name, side: s.key1 !== s.name ? s.key1 : '', hidden: hidden?.has(s.id) }));
  }

  /** svcs: mảng Svc item. mode: auto | delayed | demand | disabled.
   *  confirmed: nơi gọi đã hỏi rồi. quiet: không báo toast. hidden: Set mã các mục đang bị bộ lọc ẩn (câu hỏi nêu rõ).
   *  Trả Map tên dịch vụ -> lỗi | ''. */
  async setMode(svcs, mode, { confirmed = false, quiet = false, hidden } = {}) {
    const results = new Map(svcs.filter((s) => s.start_type === mode).map((s) => [s.key1, '']));
    let list = svcs.filter((s) => !this.pending.has(s.id) && s.start_type !== mode);
    const errors = [];
    // dịch vụ quan trọng: không cho Thủ công / Tắt hẳn; đang Thủ công / Tắt hẳn thì cũng không đổi (đổi rồi không đặt lại được);
    // đổi hàng loạt thì luôn bỏ qua
    const locked = (s) => s.critical && (mode === 'demand' || mode === 'disabled' || s.start_type === 'demand' || s.start_type === 'disabled' || svcs.length > 1);
    if (list.some(locked)) {
      for (const s of list) if (locked(s)) { errors.push(`${s.name}: ${CRITICAL.tip}`); results.set(s.key1, CRITICAL.tip); }
      list = list.filter((s) => !locked(s));
    }
    list = list.filter((s) => s.start_type !== 'boot' && s.start_type !== 'system');
    if (!list.length) {
      if (errors.length && !quiet) summarize(t('startup.svc.toast.change_to', { mode: START_LABELS[mode] }), t('startup.unit.services'), 0, errors);
      return results;
    }
    if (list.length > 1 && mode !== 'disabled' && !confirmed) {
      const off = list.filter((s) => s.start_type === 'disabled').length;
      if (!(await this.#askServices(list, START_LABELS[mode], 'startup.svc.confirm.mode', hidden, off ? t('startup.svc.confirm.was_off', { count: off, n: off }) : ''))) return results;
    } else if (mode === 'disabled' && !confirmed) {
      const yes = await this.confirm({
        title: t('startup.svc.confirm.title'),
        message: t('startup.svc.confirm.disable', { count: list.length }),
        items: this.#askItems(list, hidden),
        okLabel: t('startup.svc.disable_hard'),
        danger: true,
      });
      if (!yes) return results;
    }
    const names = list.map((s) => s.key1);
    const origByName = new Map(list.map((s) => [s.key1, { start_type: s.start_type, state: s.state, pid: s.pid }]));
    this.#applyServices(new Map(names.map((n) => [n, { start_type: mode }])));
    const ids = this.#svcPendingIds(names);
    this.#begin(ids);
    let ok = 0;
    const now = []; // dịch vụ đọc lại sau khi đổi: thông báo nói đúng điều Windows đang ghi, không nói điều đã yêu cầu
    try {
      const res = await api.serviceSetMode(names, mode);
      const byName = new Map((res || []).map((r) => [r.name, r]));
      const apply = new Map();
      for (const n of names) {
        const r = byName.get(n);
        results.set(n, r && r.ok ? '' : r?.error || t('startup.err.no_response'));
        if (r && r.ok) {
          ok++;
          apply.set(n, r.service ? { ...r.service } : { start_type: mode });
          now.push({ start_type: mode, ...r.service });
        } else {
          apply.set(n, r?.service ? { ...r.service } : origByName.get(n));
          const s = list.find((x) => x.key1 === n);
          errors.push(`${s?.name || n}: ${r?.error || t('startup.err.no_response')}`);
        }
      }
      this.#applyServices(apply);
      // vừa thành Tự động mà trang Khởi động chưa có dòng này: mở trang đó thì đọc lại
      const listed = new Set(this.startup.filter((it) => it.kind === 'Service').map((it) => it.key1));
      if (isAutoMode(mode) && names.some((n) => !listed.has(n))) this.scannedAt = 0;
    } catch (e) {
      this.#applyServices(origByName);
      errors.push(errText(e));
      for (const n of names) results.set(n, errText(e));
    } finally {
      this.#end(ids);
    }
    if (quiet) return results;
    const verb = t('startup.svc.toast.change_to', { mode: START_LABELS[mode] });
    const notes = now.some((s) => s.per_user) ? [t('startup.svc.toast.per_user')] : [];
    if (mode === 'disabled') {
      const left = now.filter((s) => s.state && s.state !== 'stopped');
      if (list.length === 1 && left.length) notes.push(t('startup.svc.toast.still', { state: STATE_LABELS[left[0].state] || left[0].state }));
      else if (left.length) notes.push(t('startup.svc.toast.still_n', { count: left.length, n: left.length }));
    }
    if (list.length === 1 && errors.length <= 1) {
      if (errors.length) toasts.error(t('startup.svc.toast.mode_failed', { name: list[0].name, mode: START_LABELS[mode] }), errors);
      else toasts.success(`${list[0].name}: ${START_LABELS[now[0].start_type] || START_LABELS[mode]}`, notes);
    } else summarize(verb, t('startup.unit.services'), ok, errors, notes);
    return results;
  }

  /** action: start | stop. quiet, hidden: như setMode. Trả Map tên dịch vụ -> lỗi | ''. */
  async control(svcs, action, { confirmed = false, quiet = false, hidden } = {}) {
    const done = (s) => (action === 'start' ? s.state === 'running' : s.state === 'stopped');
    const results = new Map(svcs.filter(done).map((s) => [s.key1, '']));
    let list = svcs.filter((s) => !this.pending.has(s.id) && !done(s));
    const errors = [];
    if (action === 'stop') {
      for (const s of list) if (s.critical) { errors.push(`${s.name}: ${CRITICAL.tip}`); results.set(s.key1, CRITICAL.tip); }
      list = list.filter((s) => !s.critical);
    }
    const verb = t(action === 'start' ? 'startup.svc.start' : 'startup.svc.stop');
    if (!list.length) {
      if (errors.length && !quiet) summarize(verb, t('startup.unit.services'), 0, errors);
      return results;
    }
    if (list.length > 1 && !confirmed && !(await this.#askServices(list, verb, action === 'start' ? 'startup.svc.confirm.start' : 'startup.svc.confirm.stop', hidden))) return results;
    const names = list.map((s) => s.key1);
    const ids = this.#svcPendingIds(names);
    this.#begin(ids);
    let ok = 0;
    let slow = 0; // hết 8 giây chờ mà vẫn đang chạy lên / đang dừng
    try {
      const res = await api.serviceControl(names, action);
      const byName = new Map((res || []).map((r) => [r.name, r]));
      const apply = new Map();
      for (const n of names) {
        const r = byName.get(n);
        if (r?.service) apply.set(n, { ...r.service });
        results.set(n, r && r.ok ? '' : r?.error || t('startup.err.no_response'));
        if (r && r.ok) {
          ok++;
          if (r.service && isMoving(r.service)) slow++;
        } else {
          const s = list.find((x) => x.key1 === n);
          errors.push(`${s?.name || n}: ${r?.error || t('startup.err.no_response')}`);
        }
      }
      this.#applyServices(apply);
    } catch (e) {
      errors.push(errText(e));
      for (const n of names) results.set(n, errText(e));
    } finally {
      this.#end(ids);
    }
    if (quiet) return results;
    if (list.length === 1 && errors.length <= 1) {
      const name = list[0].name;
      const start = action === 'start';
      if (errors.length) toasts.error(t(start ? 'startup.svc.toast.start_failed' : 'startup.svc.toast.stop_failed', { name }), errors);
      else if (slow) toasts.info(t(start ? 'startup.svc.toast.still_starting' : 'startup.svc.toast.still_stopping', { name }), [t('startup.svc.toast.follow')]);
      else toasts.success(t(start ? 'startup.svc.toast.started' : 'startup.svc.toast.stopped', { name }));
    } else summarize(verb, t('startup.unit.services'), ok, errors, slow ? [t('startup.svc.toast.slow', { count: slow, n: slow })] : []);
    return results;
  }

  // ---------- khác ----------
  async setRestartApps(on) {
    const prev = this.settings.restart_apps;
    this.settings.restart_apps = on;
    this.restartPending = true;
    try {
      await api.setRestartApps(on);
      toasts.success(t(on ? 'startup.toast.restart_apps_on' : 'startup.toast.restart_apps_off'));
    } catch (e) {
      this.settings.restart_apps = prev;
      toasts.error(t('startup.err.setting'), [errText(e)]);
    } finally {
      this.restartPending = false;
    }
  }

  async openLocation(item) {
    try { await api.openLocation(item); } catch (e) { toasts.error(t('startup.err.open_location'), [errText(e)]); }
  }

  /** Đổi thư mục log (null = mặc định). Trả true nếu thành công. */
  async setLogDir(dir) {
    try {
      const s = await api.setLogDir(dir);
      this.settings = { ...this.settings, ...s };
      return true;
    } catch (e) {
      toasts.error(t('settings.logs.err'), [errText(e)]);
      return false;
    }
  }

  async openLog() {
    try { await api.openLog(); } catch (e) { toasts.error(t('startup.err.open_log'), [errText(e)]); }
  }

  /** opts: { title, message, okLabel, danger, items?, checkLabel?, checked?, checkWarn?, checkDanger? }; message / okLabel có thể là
   *  hàm (checked) -> chữ (đổi ngay khi tích). items = [{ label, side?, tag?, hidden? }]: những mục sẽ bị tác động, hộp thoại kể 6 mục
   *  đầu (mục `hidden` = đang bị bộ lọc ẩn thì lên trước). checked = giá trị đầu của ô; checkWarn = dòng cảnh báo khi tích;
   *  checkDanger = nhãn đỏ khi tích. Có checkLabel thì trả về { ok, checked }. */
  confirm(opts) {
    return new Promise((resolve) => {
      this.confirmState = {
        ...opts,
        checked: !!opts.checked,
        resolve: (v) => {
          const checked = !!this.confirmState?.checked;
          this.confirmState = null;
          resolve(opts.checkLabel ? { ok: v, checked } : v);
        },
      };
    });
  }

  /** Mở trang Khởi động / Dịch vụ và chọn sẵn một mục (từ Tổng quan, ngăn chi tiết…). */
  reveal(list, id) {
    // chữ tìm cũ có thể che mất mục; đặt trước khi đổi trang vì ô tìm chỉ đọc nó lúc hiện ra
    (list === 'services' ? this.servicesUi : this.startupUi).q = '';
    this.focus = { list, id };
    this.page = list;
  }

  /** Mở trang Khởi động / Dịch vụ với đúng bộ lọc `f` (thẻ ở Tổng quan): ô lọc nào không nêu thì về rỗng, danh sách khớp con số trên thẻ. */
  openStartup(f = {}) {
    Object.assign(this.startupUi, { q: '', tab: 'all', kinds: [], showMs: false, onlyRunning: false, ...f });
    this.page = 'startup';
  }
  openServices(f = {}) {
    Object.assign(this.servicesUi, { q: '', tab: 'all', start: '', third: false, ...f });
    this.page = 'services';
  }
}

export const store = new Store();

// Store dùng chung (một bản duy nhất): sửa file khi dev -> tải lại cả trang, tránh hai bản cũ / mới cùng chạy sau HMR.
if (import.meta.hot) import.meta.hot.decline();
