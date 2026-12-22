// Store trang Ổ cứng (phân tích dung lượng kiểu TreeSize).
//
// Cây đầy đủ nằm ở backend (core/du.rs). Frontend chỉ giữ các nút đã hiện (con của thư mục đang mở):
// - nodes: id -> NodeOut mới nhất; kids: id -> { ids, more }; paths: id -> đường dẫn đầy đủ
// - mỗi sự kiện `du` (~4 lần/giây khi quét) gọi du_children MỘT lần cho mọi thư mục đang mở -> cây lớn dần
//   trên màn hình trong lúc quét. Không chồng yêu cầu: đang chờ thì chỉ đánh dấu "cần làm mới".
// - rời trang hoặc cửa sổ khuất thì sự kiện chỉ cập nhật `progress`, cây lấy lại MỘT lần khi được xem lại (`show`).
// Map thường + `version` ($state) giống procs.svelte.js để không biến cả cây thành reactive.
import * as api from './api.js';
import { toasts } from './toasts.svelte.js';
import { errText } from './format.js';
import { loadPref, savePref } from './prefs.svelte.js';
import { t } from './i18n.svelte.js';
import { win } from './win.svelte.js';

const LIMIT = 500; // tối đa thư mục con mỗi nút gửi về (backend chọn top-k)
const MEASURE_S = 300; // "Đo lại thư mục này": người dùng tự yêu cầu và dừng được, nên đo lâu hơn lần đo lại tự động
const same = (a, b) => (a || '').replace(/\\+$/, '').toLowerCase() === (b || '').replace(/\\+$/, '').toLowerCase();

class Du {
  version = $state(0);
  progress = $state(null); // Progress mới nhất
  drives = $state([]);
  drivesLoading = $state(false);
  starting = $state(''); // thư mục đang mở để quét ('' = không). Ổ mạng không trả lời có thể mất vài chục giây
  measuring = $state.raw(null); // { id, path } đang đo lại theo yêu cầu
  sort = $state(loadPref('du:sort', { key: 'size', desc: true }));

  scan = $state(0); // id lần quét hiện tại
  root = $state(''); // đường dẫn gốc
  nodes = new Map();
  kids = new Map();
  paths = new Map();
  expanded = new Set();
  files = new Map(); // dirId -> { total, items, loading, error }
  filesOpen = new Set();
  view = $state('tree'); // 'tree' = cây thư mục, 'big' = tệp lớn nhất
  big = $state.raw(null); // { files, over? } – tệp lớn nhất; over = chỉ biết tệp chiếm hơn bấy nhiêu byte; null = chưa lấy

  #req = 0; // lần bắt đầu / đóng mới nhất: câu trả lời của lần cũ hơn thì bỏ
  #reopen = new Set(); // đường dẫn (chữ thường) cần mở lại sau khi quét lại đúng gốc đó
  #stopped = false; // người dùng đã bấm Dừng trong lúc đo lại
  #unlisten = null;
  #busy = false;
  #dirty = false;
  #listening = null;
  #shown = false; // trang Ổ cứng đang mở
  #stale = false; // cây đã đổi trong lúc không ai xem
  #unwatch = null;

  get scanning() {
    return !!this.progress && !this.progress.done;
  }

  /** Trang Ổ cứng mở ra / đóng lại. */
  show(on) {
    this.#shown = on;
    this.#unwatch ??= win.onChange(() => this.#catchUp());
    this.#catchUp();
  }

  #catchUp() {
    if (this.#stale && this.#shown && !win.hidden) this.refresh();
  }

  async init() {
    if (!this.#listening) {
      this.#listening = api.listen('du', (p) => this.#onProgress(p)).then((u) => (this.#unlisten = u));
    }
    await this.#listening;
    this.loadDrives(true); // luôn lấy lại (~1 ms): ổ có thể đã đổi từ lần mở trước (xoá / dọn ở trang khác)
    // quay lại trang sau khi đã quét: lấy lại trạng thái từ backend
    if (!this.scan) {
      try {
        const p = await api.duProgress();
        if (p) this.#adopt(p);
      } catch {}
    }
  }

  /** Đọc lại ổ đĩa (rẻ, ~1 ms). `silent`: không báo lỗi bằng toast (gọi nền sau khi xoá / mở trang). */
  async loadDrives(silent = false) {
    this.drivesLoading = true;
    try {
      this.drives = (await api.duDrives()) || [];
    } catch (e) {
      if (!silent) toasts.error(t('disk.toast.drives_failed'), [errText(e)]);
    } finally {
      this.drivesLoading = false;
    }
  }

  /** Ổ chứa thư mục gốc đang quét (để hiện dung lượng trống bên cạnh số liệu của cây). */
  get rootDrive() {
    const r = (this.root || '').toLowerCase();
    return this.drives.find((d) => d.ready && d.kind !== 'network' && r.startsWith(d.root.toLowerCase())) || null;
  }

  /** Gốc là cả một ổ NTFS: có quyền Admin thì đọc thẳng bảng tệp, nhanh hơn nhiều so với đi từng thư mục. */
  get slowScan() {
    return /^[a-z]:\\?$/i.test(this.root || '') && /^ntfs$/i.test(this.rootDrive?.fs || '');
  }

  #reset() {
    this.nodes.clear();
    this.kids.clear();
    this.paths.clear();
    this.expanded.clear();
    this.files.clear();
    this.filesOpen.clear();
    this.big = null;
  }

  /** Đổi giữa cây thư mục và danh sách tệp lớn nhất. Danh sách chỉ được lấy khi đang xem nó. */
  setView(view) {
    this.view = view;
    if (view === 'big') this.refresh();
  }

  #adopt(p, reopen = []) {
    this.#reset();
    this.#reopen = new Set(reopen);
    this.scan = p.scan;
    this.root = p.root;
    this.progress = p;
    this.paths.set(0, p.root);
    this.expanded.add(0);
    this.refresh();
  }

  /** Backend mở được `root` rồi mới thay kết quả đang hiện; không mở được thì kết quả cũ còn nguyên. */
  async start(root) {
    if (!root) return;
    const req = ++this.#req;
    this.starting = root;
    try {
      const p = await api.duStart(root);
      if (!p || req !== this.#req) return;
      const open = same(p.root, this.root) ? [...this.expanded].filter((id) => id !== 0).map((id) => (this.paths.get(id) || '').toLowerCase()) : [];
      this.#adopt(p, open);
    } catch (e) {
      if (req !== this.#req) return;
      toasts.error(t('disk.toast.scan_failed', { root }), [errText(e)]);
      await this.#follow(); // một lần bắt đầu trước đó có thể vừa thay kết quả mà câu trả lời đã bị bỏ qua
    } finally {
      if (req === this.#req) this.starting = '';
    }
  }

  /** Hiện đúng lần quét mà backend đang giữ. false = không còn lần nào. */
  async #follow() {
    const p = await api.duProgress().catch(() => null);
    if (p && p.scan !== this.scan) this.#adopt(p);
    return !!p;
  }

  #clear() {
    this.#reset();
    this.#reopen.clear();
    this.scan = 0;
    this.root = '';
    this.progress = null;
    this.version++;
  }

  /** Dừng quét, hoặc dừng lần đo lại đang chạy. */
  async cancel() {
    this.#stopped = true;
    try { await api.duCancel(); } catch {}
  }

  async close() {
    this.#req++;
    this.starting = '';
    try { await api.duClose(); } catch {}
    this.#clear();
    this.loadDrives();
  }

  /** Đo lại riêng thư mục `id`, giữ nguyên phần còn lại của cây. Trả các đường dẫn chưa đo xong, hoặc null nếu không đo được lúc này. */
  async measure(id) {
    const path = this.paths.get(id);
    if (!path || this.measuring || this.scanning) return null;
    const scan = this.scan;
    this.measuring = { id, path };
    this.#stopped = false;
    try {
      const r = await api.duSyncPaths([path], MEASURE_S);
      const gone = !(await api.duExists(path));
      if (scan === this.scan) await this.#dirChanged(id, gone);
      return this.#stopped ? [] : r?.inexact || [];
    } finally {
      this.measuring = null;
    }
  }

  #onProgress(p) {
    if (!p || p.scan !== this.scan) return;
    const wasDone = !!this.progress?.done;
    const { changed, ...progress } = p;
    this.progress = progress;
    if (changed) this.#dropFilesAt(changed); // backend vừa đo lại các thư mục này (dọn dẹp, chuyển vào Thùng rác…)
    if (changed || (p.done && !wasDone)) this.loadDrives(true); // số ổ trống hiện cạnh số liệu của cây phải mới
    this.#stale = true;
    this.#catchUp();
  }

  /** Lấy lại con của mọi thư mục đang mở (một lần gọi). */
  async refresh(only) {
    if (!this.scan) return;
    if (this.#busy) { this.#dirty = true; return; }
    this.#busy = true;
    if (!only) this.#stale = false;
    const scan = this.scan;
    try {
      const ids = only ? [only] : [...this.expanded];
      const res = await api.duChildren(scan, ids, this.sort.key, this.sort.desc, LIMIT);
      if (scan !== this.scan) return;
      if (!res) {
        // lần quét này không còn ở backend. Đang có lần bắt đầu khác thì câu trả lời của nó sẽ thay cây; không thì phải nói rõ,
        // nếu không trên màn hình là một cây chết.
        if (!this.starting && !(await this.#follow()) && scan === this.scan && !this.starting) {
          this.#clear();
          toasts.warn(t('disk.toast.scan_gone'), []);
        }
        return;
      }
      // nút đã bị gỡ khỏi cây (xoá / đo lại một phần): backend không trả nữa -> bỏ trạng thái cục bộ của nó
      const got = new Set(res.map((r) => r.node.id));
      for (const id of ids) if (id !== 0 && !got.has(id)) this.#drop(id);
      for (const r of res) {
        this.nodes.set(r.node.id, r.node);
        this.paths.set(r.node.id, r.path);
        this.kids.set(r.node.id, { ids: r.children.map((c) => c.id), more: r.more });
        const base = r.path.endsWith('\\') ? r.path : r.path + '\\';
        for (const c of r.children) {
          this.nodes.set(c.id, c);
          this.paths.set(c.id, base + c.name);
          if (this.#reopen.size && this.#reopen.delete((base + c.name).toLowerCase())) {
            this.expanded.add(c.id);
            this.#dirty = true; // lấy tiếp con của nó
          }
        }
      }
      if (this.progress?.done && !this.#dirty) this.#reopen.clear();
      this.version++;
      if (this.view === 'big') {
        const big = await api.duBiggest(scan);
        if (big && scan === this.scan) this.big = big;
      }
    } catch (e) {
      if (scan === this.scan) toasts.error(t('disk.toast.read_failed'), [errText(e)]);
    } finally {
      this.#busy = false;
      if (this.#dirty) { this.#dirty = false; this.refresh(); }
    }
  }

  toggle(id) {
    if (this.expanded.has(id)) this.expanded.delete(id);
    else { this.expanded.add(id); this.refresh(id); }
    this.version++;
  }
  expand(id) {
    if (!this.expanded.has(id)) this.toggle(id);
  }

  setSort(key) {
    this.sort = this.sort.key === key ? { key, desc: !this.sort.desc } : { key, desc: key !== 'name' };
    savePref('du:sort', this.sort);
    this.refresh();
  }

  async toggleFiles(dirId) {
    if (this.filesOpen.has(dirId)) {
      this.filesOpen.delete(dirId);
      this.version++;
      return;
    }
    this.filesOpen.add(dirId);
    const path = this.paths.get(dirId);
    const cur = this.files.get(dirId);
    const n = this.nodes.get(dirId);
    if (!cur || cur.error || (n?.own_files ?? 0) + (n?.shared_files ?? 0) !== cur.total) {
      this.files.set(dirId, { total: 0, items: [], loading: true });
      this.version++;
      try {
        const r = await api.duFiles(path, 2000);
        this.files.set(dirId, { total: r.total, items: r.items, loading: false });
      } catch (e) {
        this.files.set(dirId, { total: 0, items: [], loading: false, error: errText(e) });
      }
    }
    this.version++;
  }

  /** Số liệu ngoài cây sau một thay đổi trên đĩa: ổ trống (du_drives, ~1 ms) và bộ đếm "N tệp · M thư mục · X" của lần quét. */
  async #numbers() {
    this.loadDrives(true);
    const scan = this.scan;
    try {
      const p = await api.duProgress();
      if (p && p.scan === scan && scan === this.scan) this.progress = p;
    } catch {}
  }

  /** Bỏ trạng thái cục bộ của nút `id` và mọi nhánh dưới nó (đã bị gỡ khỏi cây). */
  #drop(id) {
    const stack = [id];
    while (stack.length) {
      const c = stack.pop();
      for (const g of this.kids.get(c)?.ids || []) stack.push(g);
      this.nodes.delete(c);
      this.paths.delete(c);
      this.kids.delete(c);
      this.expanded.delete(c);
      this.filesOpen.delete(c);
      this.files.delete(c);
    }
  }

  /** Danh sách tệp đã đọc của `id` và các thư mục dưới nó có thể cũ (nhánh vừa được đo lại): đọc lại khi mở. */
  #dropFiles(id) {
    const stack = [id];
    while (stack.length) {
      const c = stack.pop();
      for (const g of this.kids.get(c)?.ids || []) stack.push(g);
      this.filesOpen.delete(c);
      this.files.delete(c);
    }
  }

  async #dirChanged(id, gone) {
    if (gone) this.#drop(id);
    else this.#dropFiles(id); // còn một phần: id các nút còn lại giữ nguyên, nút đã mất sẽ bị bỏ ở lần làm mới
    this.version++;
    await this.refresh();
    this.#numbers();
  }
  async #fileGone(dirId, file) {
    const f = this.files.get(dirId);
    if (f) {
      // so theo tên: `file` có thể đến từ danh sách tệp lớn nhất, không phải chính mục trong danh sách của thư mục
      const left = f.items.filter((x) => x.name !== file.name);
      if (left.length < f.items.length) f.total = Math.max(0, f.total - 1);
      f.items = left;
    }
    this.version++;
    await this.refresh();
    this.#numbers();
  }

  /** Thay đổi trên đĩa do nơi khác gây ra (trợ lý AI xoá, dọn dẹp…): làm mới cây đang mở (nếu có) và ổ trống, không quét lại. */
  async changed(paths = []) {
    if (paths.length) this.#dropFilesAt(paths);
    if (this.scan) await this.refresh();
    this.#numbers();
  }

  /** Bỏ danh sách tệp đã đọc của các thư mục bị ảnh hưởng bởi `paths` (chính nó, bên dưới nó, hoặc thư mục chứa nó). */
  #dropFilesAt(paths) {
    const norm = (p) => String(p).replace(/[\\/]+$/, '').toLowerCase();
    const del = paths.map(norm);
    const parentOf = (p) => p.slice(0, Math.max(0, p.lastIndexOf('\\')));
    for (const id of [...this.files.keys()]) {
      const p = norm(this.paths.get(id) || '');
      if (del.some((d) => p === d || p.startsWith(d + '\\') || p === parentOf(d))) {
        this.files.delete(id);
        this.filesOpen.delete(id);
      }
    }
    this.version++;
  }

  /**
   * Sau khi backend đã xoá (`du_delete` tự cập nhật cây): chỉ làm mới các nút bị ảnh hưởng, không quét lại.
   * `gone` = đường dẫn đã mất; còn lại (xoá một phần) thì backend đã đo lại riêng nhánh đó, đồng bộ tại chỗ (id các nút còn lại giữ nguyên).
   */
  deletedDir(id, gone) {
    return this.#dirChanged(id, gone);
  }
  deletedFile(dirId, file) {
    return this.#fileGone(dirId, file);
  }

  /** Danh sách tệp của thư mục `dirId` có thể đã đổi (thao tác ngoài app): bỏ bản đã đọc, đọc lại khi mở. */
  async dirContentsChanged(dirId) {
    this.files.delete(dirId);
    this.filesOpen.delete(dirId);
    this.version++;
    await this.refresh();
    this.#numbers();
  }
}

export const du = new Du();
if (import.meta.env.DEV && typeof window !== 'undefined') window.__fomegDu = du;

// Store dùng chung (một bản duy nhất): sửa file khi dev -> tải lại cả trang, tránh hai bản cũ / mới cùng chạy sau HMR.
if (import.meta.hot) import.meta.hot.decline();
