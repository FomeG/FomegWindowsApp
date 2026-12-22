// Trạng thái trang Ứng dụng (giữ khi chuyển trang: không đọc lại mỗi lần mở).
//
// - load(): danh sách app thường + app Store (~0,1–0,3 s), rồi đo dung lượng thật các thư mục cài đặt ở nền
//   (sự kiện 'app_size', lớn trước, ghi nhớ 10 phút ở backend). Rời trang = dừng đo.
// - sizes: Map đường dẫn viết thường -> { bytes, files, done, at } + sizeV (đếm phiên bản, tránh tạo Map mới mỗi sự kiện).
// - uninstall(app): xác nhận kiểu Windows, chạy trình gỡ của chính app; backend báo 'app_uninstall' với `state` (docs/contract-v2.md):
//   gỡ xong, vẫn còn, hay còn chờ người dùng bấm trong Steam / trình duyệt. App còn được theo dõi 30 phút: gỡ xong MUỘN thì chỉ hỏi có dọn
//   các thư mục đã chọn không, không tự xoá.
import * as api from './api.js';
import { store } from './store.svelte.js';
import { toasts } from './toasts.svelte.js';
import { procs } from './procs.svelte.js';
import { ai } from './ai.svelte.js';
import { du } from './du.svelte.js';
import { prefs, loadPref, savePref } from './prefs.svelte.js';
import { SvelteMap, SvelteSet } from 'svelte/reactivity';
import { errText, fmtBytes, fmtInt } from './format.js';
import { t, labels } from './i18n.svelte.js';

export const KIND_LABELS = labels({ win32: 'apps.kind.win32', store: 'apps.kind.store' });
export const SCOPE_LABELS = labels({ machine: 'common.scope.machine', user: 'apps.scope.user' });

// lỗi "không còn tồn tại" của backend (vi hoặc en) = thư mục đã tự mất, coi như dọn xong
// (khớp lỏng bằng "." thay cho chữ có dấu: đây là chuỗi so với backend, không phải chữ hiển thị)
const GONE = /kh.ng c.n t.n t.i|no longer exists/i;
/** Dữ liệu app Store / WindowsApps: Windows tự quản, không "bỏ qua" theo tên app (không so tên nơi đã dịch). */
export const isStoreArea = (f) => f.area === 'WindowsApps' || /\\AppData\\Local\\Packages\\/i.test(f.path || '');

/** Trang Ổ cứng đang mở kết quả quét có các thư mục này: vẽ lại số mới. */
const diskChanged = (folders) => du.changed(folders.map((f) => f.path)).catch(() => {});

const DAY = 864e5;
/** Số đo cũ hơn chừng này thì đo lại khi mở trang (số cũ vẫn hiện cho tới khi có số mới). */
const SIZE_TTL = 10 * 60_000;
/** Việc gỡ dở (máy khởi động lại, app đóng giữa chừng) nhớ tối đa chừng này ngày. */
const JOB_DAYS = 3;

class Apps {
  list = $state.raw([]);
  loaded = $state(false);
  loading = $state(false);
  error = $state('');
  storeError = $state('');
  /** đọc được lịch sử chạy đầy đủ (BAM / Prefetch, cần Admin) */
  usageFull = $state(false);
  /** lịch sử chạy của Windows bắt đầu từ lúc này (ms, 0 = không rõ): "chưa thấy dùng" chỉ nói được từ đây */
  usageSince = $state(0);
  tookMs = $state(0);
  sizes = new Map();
  sizeV = $state(0);
  /** đang đo (số thư mục còn lại) */
  measuring = $state(0);
  /** id app đang gỡ (mỗi lúc một app) */
  removing = $state('');
  /** app còn chờ người dùng bấm trong chương trình khác, hoặc chờ Windows gỡ nốt: id -> { name, via } */
  waiting = new SvelteMap();
  /** tab mà một thông báo muốn mở ('left'); trang đọc rồi xoá */
  wantTab = $state('');
  /** trang đang mở */
  #active = false;
  /** thư mục liên quan theo id app: null = đang tìm; relV tăng khi có kết quả */
  related = new Map();
  relV = $state(0);
  /** thư mục sẽ dọn khi app gỡ xong: id -> { folders: [{ path, owner, shared, bytes }], permanent } (cách dọn chốt lúc bấm xác nhận).
   *  Giữ tới khi backend báo "removed" hoặc "expired". */
  #pending = new Map();
  // phần còn sót (tab "Còn sót lại")
  left = $state.raw(null);
  leftLoading = $state(false);
  leftError = $state('');
  leftInfo = $state.raw({ took_ms: 0, removed_known: 0, windowsapps_error: null, incomplete: false });
  #leftAt = 0;
  leftChosen = new SvelteSet();
  leftBusy = $state(false);
  /** vừa gỡ một app: kết quả đang hiện thiếu, tab đang mở thì quét lại (danh sách cũ vẫn hiện trong lúc quét) */
  leftStale = $state(false);
  /** mục người dùng đã tự tích / bỏ tích trong phiên này: mã -> { on, sure, shared } như lúc bấm */
  #touched = new Map();
  #gen = 0;
  #loads = 0;
  #unlisten = [];

  /** Dung lượng hiển thị: đo được > khai báo. { bytes, measured, partial } | { bytes: 0, gone } (thư mục khai không còn) | null */
  size(a) {
    this.sizeV;
    if (a.location_gone) return { bytes: 0, measured: false, gone: true };
    const m = a.location ? this.sizes.get(a.location.toLowerCase()) : null;
    if (m) return { bytes: m.bytes, measured: true, partial: !m.done, files: m.files };
    return a.est_bytes ? { bytes: a.est_bytes, measured: false } : null;
  }

  /** Tổng dung lượng: mỗi thư mục tính một lần (game nằm trong thư mục Steam, hai mục cùng khai một thư mục). */
  total(list = this.list) {
    const dirs = new Map();
    let sum = 0;
    for (const a of list) {
      const s = this.size(a);
      if (!s) continue;
      const dir = a.location.toLowerCase();
      if (!dir) sum += s.bytes;
      else if (!dirs.has(dir) || s.measured) dirs.set(dir, s);
    }
    for (const [dir, s] of dirs) {
      let up = dir;
      let held = false;
      while (!held && (up = up.slice(0, Math.max(0, up.lastIndexOf('\\'))))) held = !!dirs.get(up)?.measured;
      if (!held) sum += s.bytes;
    }
    return sum;
  }

  /** Mở trang: lần đầu đọc đầy đủ; các lần sau làm mới NGẦM (backend trả bản nhớ trong ~1 ms nếu chưa cài / gỡ gì,
   *  có thay đổi thì đọc lại) -> vừa hiện ngay vừa không bao giờ cũ. */
  ensure() {
    this.#active = true;
    if (!this.loaded) {
      if (!this.loading) this.load();
    } else this.load({ quiet: true });
  }

  /** Quay lại cửa sổ khi trang đang mở: có thể vừa gỡ / cài gì đó ở ngoài. */
  refocus() {
    if (this.#active && this.loaded) this.load({ quiet: true });
  }

  // nhiều sự kiện đo đến dồn dập (lúc đầu ~300): gom lại, bảng sắp xếp / vẽ lại tối đa ~8 lần mỗi giây
  #bump = 0;
  #sizesChanged() {
    if (!this.#bump) this.#bump = setTimeout(() => { this.#bump = 0; this.sizeV++; }, 120);
  }

  async #listen() {
    if (this.#unlisten.length) return;
    this.#unlisten = await Promise.all([
      api.listen('app_size', (e) => {
        if (e.gen !== this.#gen) return;
        this.sizes.set(e.path.toLowerCase(), { bytes: e.bytes, files: e.files, done: e.done, at: Date.now(), gen: e.gen });
        this.measuring = Math.max(0, this.measuring - 1);
        this.#sizesChanged();
      }),
      api.listen('app_uninstall', (r) => this.#uninstalled(r)),
    ]);
  }

  /** force = bấm Làm mới (đọc lại + đo lại hết); quiet = làm mới ngầm khi mở lại trang (không hiện "đang đọc"). */
  async load({ force = false, quiet = false } = {}) {
    if (this.loading) return;
    if (!quiet) this.loading = true;
    this.error = '';
    if (force) {
      this.#stopMeasure(); // lượt đo cũ chỉ còn báo các thư mục nhỏ: đo lại từ đầu
      this.related.clear();
      this.#relAt.clear();
    }
    const load = ++this.#loads;
    try {
      await this.#listen();
      const r = await api.appsList(force);
      if (load !== this.#loads) return; // đã có lần đọc mới hơn
      this.list = r.apps;
      this.storeError = r.store_error || '';
      this.usageFull = !!r.usage_full;
      this.usageSince = r.usage_since || 0;
      this.tookMs = r.took_ms;
      this.loaded = true;
      procs.wantIcons(r.apps.map((a) => a.icon).filter(Boolean));
      this.#unfinished();
      // rời trang trong lúc đọc: không đo gì nữa. Tắt "tự đo" trong Cài đặt: chỉ đo khi bấm Làm mới (force)
      if (this.#active && (force || (prefs.appsMeasure && !this.measuring))) this.#measure(force);
    } catch (e) {
      if (load === this.#loads) this.error = errText(e);
    } finally {
      if (!quiet) this.loading = false;
    }
  }

  /** Đo các thư mục chưa có kết quả hoặc có đã quá 10 phút (all = đo lại hết). Lớn (theo khai báo) trước. Số cũ vẫn hiện tới khi có số mới. */
  #measure(all = false) {
    const start = Date.now();
    const seen = new Set();
    const due = (m) => all || !m || start - m.at > SIZE_TTL;
    const paths = this.list
      .filter((a) => a.location && !a.location_gone && due(this.sizes.get(a.location.toLowerCase())))
      .sort((a, b) => b.est_bytes - a.est_bytes)
      .map((a) => a.location)
      .filter((p) => !seen.has(p.toLowerCase()) && seen.add(p.toLowerCase()));
    if (!paths.length) return;
    const gen = ++this.#gen;
    this.measuring = paths.length;
    api.appsMeasure(gen, paths).catch(() => {}).finally(() => {
      if (gen !== this.#gen) return;
      this.measuring = 0;
      // đo lại hết mà thư mục nào không có số mới (không đọc được nữa) thì số cũ không còn đúng
      if (all) for (const p of seen) if (this.sizes.has(p) && this.sizes.get(p).gen !== gen) this.sizes.delete(p);
      this.#sizesChanged();
    });
  }

  #stopMeasure() {
    if (!this.measuring) return;
    this.#gen++;
    this.measuring = 0;
    api.appsMeasureStop().catch(() => {});
  }

  /** Rời trang: dừng đo (kết quả đã có vẫn giữ). */
  pause() {
    this.#active = false;
    this.#stopMeasure();
  }

  /** App Store trong danh sách là của tài khoản đang chạy app, không phải của người đang đăng nhập: không gỡ ở đây (backend cũng từ chối). */
  notMine(a) {
    return a.kind === 'store' && !!store.settings.other_user;
  }

  /** Popup gỡ cài đặt (ActionReview, loại go_cai): liệt kê thư mục liên quan để chọn dọn sau khi gỡ. */
  uninstall(a) {
    if (!a) return;
    if (this.notMine(a)) return void toasts.warn(t('apps.toast.cant_uninstall_here', { name: a.name }), [t('apps.insp.other_user_note')]);
    if (!a.can_uninstall) {
      toasts.error(t('apps.toast.cant_uninstall_here', { name: a.name }), [a.system ? t('apps.toast.system_app') : t('apps.toast.no_remove')]);
      return;
    }
    if (this.removing) {
      const cur = this.list.find((x) => x.id === this.removing)?.name || t('apps.another_app');
      toasts.error(t('apps.toast.waiting_uninstaller', { name: cur }), [t('apps.toast.waiting_uninstaller_hint')]);
      return;
    }
    if (a.broken === 'gone') return void this.#removeEntry(a);
    if (a.broken === 'setup') return void toasts.warn(t('apps.toast.cant_uninstall_here', { name: a.name }), [t('apps.insp.setup_note')]);
    ai.review = { kind: 'go_cai', app: a, items: [{ key: a.id, label: t('apps.related.searching_label'), reason: '', app: a }] };
  }

  /** Trình gỡ không còn: chỉ bỏ dòng này khỏi danh sách của Windows (backend kiểm tra lại, lưu bản sao .reg rồi mới xoá). */
  async #removeEntry(a) {
    if (!(await store.confirm({ title: t('apps.entry.title', { name: a.name }), message: t('apps.entry.ask'), okLabel: t('apps.act.remove_entry'), danger: true }))) return;
    try {
      const r = await api.appsRemoveEntry(a.id);
      this.list = this.list.filter((x) => x.id !== a.id);
      this.related.delete(a.id);
      this.sizeV++;
      this.leftStale = true; // thư mục còn lại của nó giờ có thể hiện ở tab "Còn sót lại"
      toasts.success(t('apps.entry.done', { name: a.name }), [t('apps.entry.backup', { path: r.backup }), t('apps.toast.see_leftovers')]);
    } catch (e) {
      toasts.error(t('apps.entry.failed', { name: a.name }), [errText(e)]);
    }
    this.load({ quiet: true });
  }

  /** Chạy trình gỡ; `folders` được dọn khi gỡ xong thật – vào Thùng rác, hoặc vĩnh viễn nếu `permanent` (chọn trong popup
   *  lúc xác nhận, không đọc lại Cài đặt khi gỡ xong). Lỗi -> ném ra (popup báo). */
  async start(a, folders = [], { permanent = false } = {}) {
    if (this.removing) throw t('apps.err.busy');
    this.removing = a.id;
    this.waiting.delete(a.id);
    // ghi trước khi gọi: 'app_uninstall' (gỡ gói Store, luồng riêng) có thể tới trước khi lệnh trả về
    this.#pending.set(a.id, { folders, permanent: permanent && folders.length > 0 });
    this.#remember(a.id, folders.length ? { name: a.name, n: folders.length, at: Date.now() } : null);
    try {
      await api.appsUninstall(a.id);
    } catch (e) {
      this.#pending.delete(a.id);
      this.#remember(a.id, null);
      this.removing = '';
      throw e;
    }
  }

  // Thư mục đã chọn chỉ nằm trong bộ nhớ: trình gỡ khởi động lại máy là mất. Nhớ lại TÊN app và số thư mục (không nhớ đường dẫn, không bao giờ
  // tự xoá): lần mở trang sau mà app đã mất thì nhắc một lần, dẫn tới tab "Còn sót lại".
  #jobs() {
    const v = loadPref('apps:jobs', {});
    return v && typeof v === 'object' && !Array.isArray(v) ? v : {};
  }
  #remember(id, job) {
    const all = this.#jobs();
    if (!job && !(id in all)) return;
    if (job) all[id] = job;
    else delete all[id];
    savePref('apps:jobs', all);
  }
  #resumed = false;
  #unfinished() {
    if (this.#resumed) return;
    this.#resumed = true;
    const jobs = this.#jobs();
    const keep = {};
    const due = [];
    for (const [id, j] of Object.entries(jobs)) {
      if (this.#pending.has(id) || (this.storeError && id.startsWith('s|'))) keep[id] = j;
      // cùng tên với app đang cài = vừa được cập nhật
      else if (Date.now() - j?.at < JOB_DAYS * DAY && !this.list.some((a) => a.id === id || a.name === j.name)) due.push(j);
    }
    if (Object.keys(keep).length !== Object.keys(jobs).length) savePref('apps:jobs', keep);
    for (const j of due) {
      toasts.push({
        kind: 'info',
        title: t('apps.toast.unfinished', { name: j.name }),
        details: [t('apps.toast.unfinished_hint', { n: fmtInt(j.n), count: j.n })],
        timeout: 30_000,
        action: { label: t('apps.toast.open_leftovers'), run: () => (this.wantTab = 'left') },
      });
    }
  }

  /** Sự kiện 'app_uninstall' (`state`: docs/contract-v2.md). */
  #uninstalled(r) {
    if (this.removing === r.id && !r.late) this.removing = '';
    const job = this.#pending.get(r.id);
    const folders = job?.folders || [];
    const name = r.name;
    // còn được theo dõi tiếp: nói rõ các thư mục đã chọn sẽ ra sao
    const later = folders.length ? [t('apps.toast.ask_later', { n: fmtInt(folders.length), count: folders.length })] : [];
    if (r.state === 'waiting') {
      this.waiting.set(r.id, { name, via: r.via || '' });
      toasts.push({ kind: 'info', title: r.via ? t('apps.toast.waiting_via', { name, via: r.via }) : t('apps.toast.waiting_windows', { name }), details: later, timeout: 10_000 });
      return;
    }
    this.waiting.delete(r.id);
    if (r.state === 'detached') {
      toasts.push({ kind: 'info', title: t('apps.toast.detached', { name }), details: later, timeout: 10_000 });
      return;
    }
    if (r.state === 'kept') {
      if (r.error) toasts.error(t('apps.toast.uninstall_failed', { name }), [r.error]);
      else if (r.restart) toasts.warn(t('apps.toast.restart_to_finish', { name }), later);
      else toasts.error(t('apps.toast.still_installed', { name }), [t('apps.toast.still_installed_hint')]);
      return;
    }
    this.#pending.delete(r.id);
    if (r.state !== 'removed') {
      // hết hạn theo dõi, hoặc app vừa được cập nhật chứ không bị gỡ
      this.#remember(r.id, null);
      if (this.#active) this.load({ quiet: true });
      return;
    }
    const a = this.list.find((x) => x.id === r.id);
    this.list = this.list.filter((x) => x.id !== r.id);
    if (a?.location) this.sizes.delete(a.location.toLowerCase());
    this.related.delete(r.id);
    this.sizeV++;
    const restart = r.restart ? [t('apps.toast.restart')] : [];
    if (!folders.length) toasts.success(t('apps.toast.uninstalled', { name }), [...restart, t('apps.toast.see_leftovers')]);
    else if (r.late) this.#offerClean(r.id, name, folders, !!job.permanent, restart);
    else this.#cleanAfter(name, folders, !!job.permanent, restart).finally(() => this.#remember(r.id, null));
    this.leftStale = true; // lần mở tab sau quét lại
    if (store.loaded) store.rescan(); // mục khởi động / dịch vụ của app vừa gỡ
  }

  /** Gỡ xong MUỘN (người dùng bấm trong Steam, trình duyệt…; có khi nhiều phút sau): không tự xoá, để người dùng bấm. */
  #offerClean(id, name, folders, permanent, more) {
    const p = { n: fmtInt(folders.length), count: folders.length };
    this.#remember(id, null);
    toasts.push({
      kind: 'success',
      title: t('apps.toast.uninstalled', { name }),
      details: [t('apps.toast.late', p), ...more],
      timeout: 60_000,
      action: {
        label: t('apps.toast.late_clean', p),
        run: async () => {
          const ok = await store.confirm({
            title: t('apps.late.title', { name }),
            message: permanent ? t('apps.left.confirm.folders_permanent', p) : t('apps.left.confirm.folders', p),
            items: folders.map((f) => ({ label: f.path, side: fmtBytes(f.bytes) })),
            okLabel: permanent ? t('apps.left.clean_permanent') : t('apps.left.clean'),
            danger: true,
          });
          // backend đọc lại danh sách ứng dụng và bỏ thư mục nào một app đang cài dùng
          if (ok) this.#cleanAfter(name, folders, permanent);
        },
      },
    });
  }

  /** "Thôi chờ": trình gỡ đang chạy (backend nhả lượt gỡ), hoặc các app còn chờ trong chương trình khác (chỉ ẩn dòng chờ). App vẫn được theo dõi. */
  stopWaiting() {
    if (this.removing) api.appsUninstallStop().catch(() => {});
    else this.waiting.clear();
  }

  /** Gỡ xong: dọn các thư mục đã chọn (Thùng rác, hoặc vĩnh viễn nếu đã chọn trong popup); thư mục trình gỡ đã tự xoá
   *  thì coi như xong. more = dòng nói thêm (cần khởi động lại máy). */
  async #cleanAfter(name, folders, permanent, more = []) {
    try {
      const res = await api.leftoversDelete(folders.map(pick), permanent);
      diskChanged(folders);
      const gone = (x) => x.ok || GONE.test(x.error || '');
      const fail = res.filter((x) => !gone(x));
      const okPaths = new Set(res.filter(gone).map((x) => x.path.toLowerCase()));
      const bytes = folders.filter((f) => okPaths.has(f.path.toLowerCase())).reduce((n, f) => n + f.bytes, 0);
      const n = folders.length - fail.length;
      const p = { n: fmtInt(n), count: n, size: fmtBytes(bytes) };
      // không còn dòng "0 thư mục" khi mọi thư mục đều lỗi (đã có thông báo lỗi riêng)
      toasts.success(t('apps.toast.uninstalled', { name }), [...(n ? [permanent ? t('apps.toast.deleted_related', p) : t('apps.toast.cleaned_related', p)] : []), ...more]);
      if (fail.length) toasts.error(t('apps.toast.folders_failed', { n: fmtInt(fail.length), count: fail.length }), fail.slice(0, 4).map((x) => `${x.path}: ${x.error}`));
    } catch (e) {
      toasts.error(t('apps.toast.related_failed', { name }), [errText(e)]);
    }
  }

  /** Thư mục liên quan cho ngăn chi tiết. Nhớ 2 phút mỗi app (backend còn nhớ số đo 10 phút, lần sau ~1 ms);
   *  quá hạn thì giữ kết quả cũ trên màn hình trong lúc lấy bản mới. */
  #relAt = new Map();
  async loadRelated(a, force = false) {
    if (!a) return;
    const at = this.#relAt.get(a.id);
    if (!force && (this.related.has(a.id) && (at === undefined || Date.now() - at < 120_000))) return;
    this.#relAt.set(a.id, Date.now());
    if (!this.related.get(a.id)) {
      this.related.set(a.id, null);
      this.relV++;
    }
    let items = [];
    try { items = await api.appsRelated(a.id); } catch {}
    this.related.set(a.id, items);
    this.relV++;
  }

  // ---------- phần còn sót ----------
  /** Mở tab: lần đầu (hoặc vừa gỡ một app) thì quét; kết quả quá 2 phút thì quét lại ngầm (app có thể vừa được cài lại). */
  openLeft() {
    if (!this.left || this.leftStale || Date.now() - this.#leftAt > 120_000) this.scanLeft();
  }

  /** Người dùng tích / bỏ tích. */
  pickLeft(ids, on) {
    const by = new Map((this.left || []).map((f) => [leftId(f), f]));
    for (const id of ids) {
      if (on) this.leftChosen.add(id);
      else this.leftChosen.delete(id);
      const f = by.get(id);
      if (f) this.#touched.set(id, { on, sure: f.sure, shared: f.shared || null });
    }
  }

  /** Mục được tích sau khi quét: theo người dùng nếu đã tự chọn (một lần quét sót mục đó cũng không quên), không thì theo `sure`. Đã tích mà mục
   *  không còn như lúc bấm (một app khác vừa nhận thư mục này…) thì không giữ. */
  #picked(f) {
    if (f.kind === 'info') return false;
    const m = this.#touched.get(leftId(f));
    if (!m) return f.sure;
    return m.on && ((m.sure === f.sure && m.shared === (f.shared || null)) || f.sure);
  }

  async scanLeft() {
    if (this.leftLoading || this.leftBusy) return;
    this.leftLoading = true;
    this.leftStale = false;
    this.leftError = '';
    try {
      const r = await api.leftoversScan();
      const picked = r.items.filter((f) => this.#picked(f));
      this.left = r.items;
      this.leftInfo = r;
      this.#leftAt = Date.now();
      this.leftChosen.clear();
      for (const f of picked) this.leftChosen.add(leftId(f));
    } catch (e) {
      this.leftError = errText(e);
    } finally {
      this.leftLoading = false;
    }
  }

  /** Dọn các mục đã chọn: thư mục -> Thùng rác hoặc xoá vĩnh viễn (ô trong popup xác nhận, giá trị đầu theo Cài đặt),
   *  gói WindowsApps của tài khoản khác -> gỡ qua Windows. hidden: Set mã các mục đang bị ô tìm ẩn. */
  async cleanLeft(hidden) {
    const list = (this.left || []).filter((f) => this.leftChosen.has(leftId(f)) && f.kind !== 'info');
    if (!list.length || this.leftBusy) return;
    const folders = list.filter((f) => f.kind === 'folder');
    const pkgs = list.filter((f) => f.kind === 'package');
    const bytes = list.reduce((n, f) => n + f.bytes, 0);
    const nf = { n: fmtInt(folders.length), count: folders.length };
    const res = await store.confirm({
      title: t('apps.left.confirm.title', { n: fmtInt(list.length), count: list.length }),
      // chữ đổi ngay khi tích / bỏ tích "Xoá vĩnh viễn"
      message: (perm) => [
        !folders.length ? '' : perm ? t('apps.left.confirm.folders_permanent', nf) : t('apps.left.confirm.folders', nf),
        pkgs.length ? t('apps.left.confirm.packages', { n: fmtInt(pkgs.length), count: pkgs.length }) : '',
        t('apps.left.confirm.total', { size: fmtBytes(bytes) }),
      ].filter(Boolean).join(' '),
      items: list.map((f) => ({ label: f.path, side: fmtBytes(f.bytes), hidden: hidden?.has(leftId(f)) })),
      okLabel: (perm) => (perm ? t('apps.left.clean_permanent') : t('apps.left.clean')),
      danger: true,
      // chỉ thư mục mới có hai cách dọn; gói luôn do Windows gỡ
      ...(folders.length ? { checkLabel: t('ai.review.del.opt_permanent'), checked: prefs.leftoverMode === 'permanent', checkWarn: t('apps.left.confirm.permanent_warn'), checkDanger: true } : {}),
    });
    const ok = typeof res === 'object' ? res.ok : res;
    if (!ok) return;
    const permanent = typeof res === 'object' && !!res.checked;
    this.leftBusy = true;
    const done = new Set();
    const errs = [];
    try {
      if (folders.length) {
        const res = await api.leftoversDelete(folders.map(pick), permanent);
        diskChanged(folders);
        for (const x of res) {
          if (x.ok || GONE.test(x.error || '')) done.add(x.path.toLowerCase());
          else errs.push(`${x.path}: ${x.error}`);
        }
      }
      if (pkgs.length) {
        for (const x of await api.leftoversRemovePackages(pkgs.map((f) => f.package))) {
          if (x.ok) done.add(x.name.toLowerCase());
          else errs.push(`${x.name}: ${x.error}`);
        }
      }
    } catch (e) {
      errs.push(errText(e));
    } finally {
      this.leftBusy = false;
    }
    const freed = list.filter((f) => done.has(leftId(f).toLowerCase())).reduce((n, f) => n + f.bytes, 0);
    this.left = (this.left || []).filter((f) => !done.has(leftId(f).toLowerCase()));
    for (const id of [...this.leftChosen]) if (done.has(id.toLowerCase())) this.leftChosen.delete(id);
    for (const id of [...this.#touched.keys()]) if (done.has(id.toLowerCase())) this.#touched.delete(id);
    if (done.size) toasts.success(t('apps.left.toast.cleaned', { n: fmtInt(done.size), count: done.size, size: fmtBytes(freed) }), folders.length && !permanent ? [t('apps.left.toast.in_recycle')] : []);
    if (errs.length) toasts.error(t('apps.left.toast.failed', { n: fmtInt(errs.length), count: errs.length }), errs.slice(0, 5));
  }

  /** Không nhắc phần còn sót của một app đã gỡ nữa. */
  async forget(owner) {
    try {
      await api.leftoversForget(owner);
      this.left = (this.left || []).filter((f) => f.owner !== owner || isStoreArea(f));
    } catch (e) {
      toasts.error(t('apps.left.toast.forget_failed'), [errText(e)]);
    }
  }

  async modify(a) {
    try { await api.appsModify(a.id); } catch (e) { toasts.error(t('apps.toast.modify_failed', { name: a.name }), [errText(e)]); }
  }
  async open(a, what) {
    try { await api.appsOpen(a.id, what); } catch (e) { toasts.error(what === 'registry' ? t('apps.toast.open_registry_failed') : t('apps.toast.open_folder_failed'), [errText(e)]); }
  }
}

/** Lâu không dùng: lần dùng cuối > N ngày (Cài đặt, mặc định 90), hoặc chưa thấy dùng dù đã cài > N ngày VÀ Windows ghi đủ từ > N ngày trước.
 *  Không biết app có được dùng không (`usage_known` = false) thì không bao giờ tính. hist: { usageFull, usageSince } (chính store này). */
export const isStale = (a, hist, now = Date.now(), days = prefs.staleDays) => {
  const old = (ms) => ms > 0 && now - ms > days * DAY;
  return a.last_used > 0 ? old(a.last_used) : hist.usageFull && a.usage_known && !a.launches && old(a.installed) && old(hist.usageSince);
};
/** Biết gì đó về lần dùng cuối ("chưa thấy" cũng là biết). */
export const usedKnown = (a, hist) => a.last_used > 0 || a.launches > 0 || (a.usage_known && hist.usageFull);
/** "hôm nay", "3 ngày trước", "5 tháng trước"… */
export function ago(ms, now = Date.now()) {
  if (!ms) return '';
  const d = Math.max(0, Math.floor((now - ms) / DAY));
  if (d === 0) return t('apps.ago.today');
  if (d === 1) return t('apps.ago.yesterday');
  if (d < 60) return t('apps.ago.days', { count: d });
  if (d < 730) return t('apps.ago.months', { count: Math.floor(d / 30) });
  return t('apps.ago.years', { count: Math.floor(d / 365) });
}

/** Mục gửi cho backend khi dọn: đúng những gì dòng đó đang hiện. */
const pick = (f) => ({ path: f.path, owner: f.owner || '', shared: f.shared || null });

/** Khoá một mục còn sót: tên gói (gói WindowsApps) hoặc đường dẫn. */
export const leftId = (f) => f.package || f.path;

export const apps = new Apps();

// Store dùng chung (một bản duy nhất): sửa file khi dev -> tải lại cả trang, tránh hai bản cũ / mới cùng chạy sau HMR.
if (import.meta.hot) import.meta.hot.decline();
