// Dữ liệu trang Biến môi trường (Hệ thống → Biến môi trường), giữ khi chuyển trang.
// Backend đọc registry ~1–5 ms nên mỗi lần mở trang / sau mỗi lần ghi đều đọc lại (luôn mới, không cần cache).
import * as api from './api.js';
import { store } from './store.svelte.js';
import { toasts } from './toasts.svelte.js';
import { errText } from './format.js';
import { t, labels } from './i18n.svelte.js';

export const SCOPE_LABELS = labels({ user: 'env.scope.user', system: 'env.scope.system' });
export const varId = (scope, name) => `${scope}:${name.toLowerCase()}`;
/** Khoá so sánh mục danh sách (giống backend): bản mở rộng, không phân biệt hoa thường, bỏ "\" cuối. */
export const entryKey = (s) => (s || '').trim().replace(/[\\/]+$/, '').toLowerCase();
/** Mục có vấn đề: thư mục không còn, trùng mục trước, hay đã có trong biến hệ thống. */
export const badEntry = (e) => e.exists === false || e.dup || e.other;
/** %TÊN% trong biến kiểu REG_SZ: Windows để nguyên chữ nên mục không có tác dụng. Sửa kiểu biến, không bỏ mục. */
export const isLiteral = (e) => e.note === 'literal';
/** Các mục của biến danh sách trỏ tới cùng thư mục với `value` (so cả bản gốc lẫn bản mở rộng). */
export const sameEntries = (v, value) => {
  const k = entryKey(value);
  return (v?.entries || []).filter((e) => e.raw.toLowerCase() === value.toLowerCase() || entryKey(e.raw) === k || entryKey(e.expanded) === k);
};
/** Bỏ một mục có nhiều bản: giữ bản đầu (như nút "Bỏ mục lỗi" của trang), trừ khi thư mục không còn hoặc đã có trong
 *  biến hệ thống – lúc đó bỏ hết các bản. */
export const keepsFirst = (same) => same.length > 1 && same[0].exists !== false && !same[0].other;
/** Áp lần lượt các thao tác { op: 'set'|'add'|'remove'|'del', value } lên biến `v` (null = chưa có) -> giá trị mới, null = xoá. */
export function applyOps(v, ops) {
  let list = !v ? [] : v.list ? v.entries.map((e) => e.raw) : v.value ? [v.value] : [];
  let value = v ? v.value : null;
  for (const { op, value: x } of ops) {
    if (op === 'del') { list = []; value = null; continue; }
    if (op === 'set') { list = x.split(';'); value = x; continue; }
    if (op === 'add') list = [...list, x];
    else {
      const same = sameEntries(v, x);
      const raws = new Set([...same.map((e) => e.raw.toLowerCase()), x.toLowerCase()]);
      const hit = (r) => raws.has(r.toLowerCase()) || entryKey(r) === entryKey(x);
      // xét theo giá trị đang có trên máy: hai dòng cùng bỏ một thư mục bị trùng vẫn để lại bản đầu
      const first = keepsFirst(same) ? list.findIndex(hit) : -1;
      list = list.filter((r, i) => i === first || !hit(r));
    }
    value = list.join(';');
  }
  return value;
}

/** Tách chữ dán vào thành các mục: ngăn cách bằng ";" hoặc xuống dòng. */
export const splitEntries = (s) => (s || '').split(/[;\r\n]+/).map((x) => x.trim()).filter(Boolean);

/**
 * Áp những gì đã sửa trên một danh sách (base -> draft) lên danh sách đang có trong Windows (cur): bỏ mục đã bỏ, chèn mục đã
 * thêm cạnh đúng mục đứng trước nó, giữ thứ tự đã sắp; mục do chương trình khác thêm thì giữ nguyên chỗ.
 */
export function rebase(base, draft, cur) {
  const count = (l) => l.reduce((m, x) => m.set(entryKey(x), (m.get(entryKey(x)) || 0) + 1), new Map());
  const take = (m, k) => (m.get(k) || 0) > 0 && !!m.set(k, m.get(k) - 1);
  const inBase = count(base);
  const kept = [];
  const plan = draft.map((raw) => {
    const d = { raw, k: entryKey(raw), added: !take(inBase, entryKey(raw)) };
    if (!d.added) kept.push(d);
    return d;
  });
  // phần còn lại của inBase = các bản đã bỏ; trùng thì bỏ bản sau
  let out = cur.map((raw) => ({ raw, k: entryKey(raw) })).reverse().filter((x) => !take(inBase, x.k)).reverse();
  // xếp các mục còn giữ theo thứ tự của bản nháp, trong đúng những chỗ chúng đang đứng
  const left = count(kept.map((d) => d.raw));
  const slots = out.map((x, i) => (take(left, x.k) ? i : -1)).filter((i) => i >= 0);
  const here = count(slots.map((i) => out[i].raw));
  const order = kept.filter((d) => take(here, d.k));
  out = out.slice();
  slots.forEach((at, n) => (out[at] = order[n]));
  // mục mới: ngay sau mục đứng trước nó trong bản nháp; chương trình khác cũng vừa thêm thì thôi
  let at = -1;
  for (const d of plan) {
    const i = out.indexOf(d);
    if (i >= 0) at = i;
    else if (d.added && !out.some((x) => x.k === d.k && !kept.includes(x))) out.splice(++at, 0, d);
  }
  return out.map((x) => x.raw);
}

const listOf = (value) => (value || '').split(';').map((x) => x.trim()).filter(Boolean);
let rowSeq = 0;

class EnvStore {
  vars = $state.raw([]);
  history = $state.raw([]);
  /** phần không đọc được: { user, system, history } (chữ lỗi hoặc null) */
  errors = $state.raw({});
  /** Bản nháp chưa lưu theo id biến: { base: giá trị gốc lúc bắt đầu sửa, rows: [{ id, raw }] | null, text, outside } – chỉ trong
   *  bộ nhớ (biến có thể chứa khoá). outside: giá trị trong Windows đổi trong lúc đang sửa (Set mục mới, hoặc true). */
  drafts = $state.raw(new Map());
  /** biểu mẫu "Thêm biến" */
  form = $state({ name: '', scope: 'user', value: '' });
  /** id mục đang gõ dở trong ngăn chi tiết (đừng tải lại danh sách lúc này) */
  editing = $state('');
  /** ô "Thêm mục" đang gõ dở và biến của nó: đóng ngăn hay chuyển trang không mất */
  addText = $state('');
  addFor = '';
  canSystem = $state(true);
  loaded = $state(false);
  loading = $state(false);
  error = $state('');
  tookMs = $state(0);
  /** đang ghi (khoá các nút Lưu / Xoá) */
  saving = $state(false);
  /** mở ngăn chi tiết ở chế độ thêm biến mới */
  adding = $state(false);
  /** id biến cần chọn sau khi tải lại (vừa thêm / mở từ nơi khác) */
  reveal = $state(null);

  async load() {
    this.loading = true;
    try {
      const r = await api.envList();
      this.vars = (r?.vars || []).map((v) => ({ ...v, id: varId(v.scope, v.name) }));
      this.history = (r?.history || []).slice().reverse();
      this.errors = r?.errors || {};
      this.#rebaseDrafts();
      this.canSystem = !!r?.can_system;
      this.tookMs = r?.took_ms || 0;
      this.error = '';
      this.loaded = true;
    } catch (e) {
      this.error = errText(e);
    } finally {
      this.loading = false;
    }
  }

  /** Biến đang có bản nháp mà giá trị trong Windows vừa đổi: giữ phần người dùng đã sửa, áp lên giá trị mới. */
  #rebaseDrafts() {
    if (!this.drafts.size) return;
    const next = new Map();
    for (const [id, d] of this.drafts) {
      const v = this.vars.find((x) => x.id === id);
      if (!v) {
        if (this.errors[id.split(':')[0]]) next.set(id, d); // không đọc được, chưa phải là mất
        else toasts.warn(t('env.toast.draft_gone', { name: d.name }));
      } else if (v.value === d.base) next.set(id, d);
      else if (d.rows && v.list) {
        const known = new Set([...listOf(d.base), ...d.rows.map((r) => r.raw)].map(entryKey));
        const old = d.rows.slice();
        const rows = rebase(listOf(d.base), d.rows.map((r) => r.raw), v.entries.map((e) => e.raw)).map((raw) => {
          const i = old.findIndex((r) => r.raw === raw);
          return i < 0 ? { id: `n${++rowSeq}`, raw } : old.splice(i, 1)[0];
        });
        if (rows.map((r) => r.raw).join(';') === v.entries.map((e) => e.raw).join(';')) continue;
        const outside = new Set([...(d.outside || []), ...rows.map((r) => entryKey(r.raw)).filter((k) => !known.has(k))]);
        next.set(id, { ...d, base: v.value, rows, outside });
      } else if (d.text != null && d.text !== v.value) next.set(id, { ...d, base: v.value, outside: true });
    }
    this.drafts = next;
  }

  /** Các mục đang hiện của một biến danh sách: bản nháp nếu có, không thì giá trị trong Windows. */
  rowsOf(v) {
    return this.drafts.get(v.id)?.rows ?? v.entries.map((e, i) => ({ id: `e${i}`, raw: e.raw }));
  }
  textOf(v) {
    return this.drafts.get(v.id)?.text ?? v.value;
  }
  newRow(raw) {
    return { id: `n${++rowSeq}`, raw };
  }
  /** Sửa bản nháp ({ rows } hoặc { text }); trở lại đúng giá trị gốc thì bỏ bản nháp. */
  edit(v, patch) {
    const next = new Map(this.drafts);
    const d = { name: v.name, base: v.value, rows: null, text: null, outside: null, ...next.get(v.id), ...patch };
    const same = d.rows ? d.rows.map((r) => r.raw).join(';') === v.entries.map((e) => e.raw).join(';') : d.text === v.value;
    if (same) next.delete(v.id);
    else next.set(v.id, d);
    this.drafts = next;
  }
  discard(id) {
    if (!this.drafts.has(id)) return;
    const next = new Map(this.drafts);
    next.delete(id);
    this.drafts = next;
  }

  ensure() {
    return this.loaded || this.loading ? Promise.resolve() : this.load();
  }

  find(scope, name) {
    const id = varId(scope, name);
    return this.vars.find((v) => v.id === id) || null;
  }

  get issueCount() {
    return this.vars.reduce((n, v) => n + v.issues, 0);
  }

  /**
   * Ghi (value = chuỗi) hoặc xoá (value = null) một biến rồi tải lại. Chỉ ghi khi giá trị trong Windows vẫn là giá trị đang
   * hiện; đã khác -> không ghi, tải lại (bản nháp được giữ và áp lên giá trị mới) và báo để người dùng xem lại.
   * quiet: không báo toast (popup đề xuất AI tự báo một lần). Trả Change | null; lỗi -> ném lại.
   */
  async set(scope, name, value, { quiet = false } = {}) {
    this.saving = true;
    const id = varId(scope, name);
    try {
      const { change: c, conflict } = await api.envSet(scope, name, value, this.find(scope, name)?.value ?? null);
      if (conflict) throw t('env.err.changed');
      this.discard(id);
      if (!quiet) {
        if (!c) toasts.success(t('env.toast.same'), []);
        else toasts.success(value == null ? t('env.toast.deleted', { name }) : t('env.toast.saved', { name }), [t('env.toast.restart_hint')]);
      }
      return c;
    } catch (e) {
      if (!quiet) toasts.error(t('env.toast.failed', { name }), [errText(e)]);
      throw e;
    } finally {
      this.saving = false;
      await this.load();
    }
  }

  /** Chữ cho hộp hỏi: hoàn tác sẽ đổi những gì. Danh sách thì ghi đủ các mục thêm lại / bỏ đi, không cắt bớt. */
  #undoText(v, now, value) {
    const [from, to] = [listOf(now), listOf(value)];
    if (v?.list && now != null && value != null) {
      const minus = (a, b) => { const k = new Set(b.map(entryKey)); return a.filter((x) => !k.has(entryKey(x))); };
      const [added, removed] = [minus(to, from), minus(from, to)];
      const part = (key, l) => (l.length ? [`${t(key)}\n${l.join('\n')}`] : []);
      return [...part('env.undo.adds', added), ...part('env.undo.removes', removed)].join('\n\n') || t('env.undo.reorder');
    }
    const show = (x) => (x == null ? t('env.undo.none') : !v || v.secret ? '••••••••' : x);
    return t('env.undo.replace', { now: show(now), old: show(value) });
  }

  /** Hoàn tác một thay đổi của lịch sử. Biến hệ thống: luôn cho xem rồi hỏi. Biến đã đổi tiếp sau đó -> cũng hỏi: danh sách thì chỉ
   *  gỡ đúng thay đổi này (giữ các mục thêm sau), biến thường thì thay giá trị hiện tại. */
  async restore(c) {
    this.saving = true;
    try {
      const v = this.find(c.scope, c.name);
      const old = c.old?.value ?? null;
      // cửa sổ Admin: Windows tự hỏi trước khi ghi biến hệ thống
      if (c.scope === 'system' && !store.settings.admin_session && (v?.value ?? null) === (c.new?.value ?? null)) {
        const yes = await store.confirm({ title: t('env.undo.system', { name: c.name }), message: this.#undoText(v, v?.value ?? null, old), okLabel: t('env.ov.undo') });
        if (!yes) return;
      }
      const r = await api.envRestore(c.id, old);
      if (r.conflict) {
        const cur = r.conflict.current;
        const merge = c.old && c.new && cur && v?.list;
        const value = merge ? rebase(listOf(c.new.value), listOf(c.old.value), listOf(cur.value)).join(';') : old;
        const yes = await store.confirm({
          title: t('env.undo.title', { name: c.name }),
          message: [merge ? t('env.undo.merge') : '', this.#undoText(v, cur?.value ?? null, value)].filter(Boolean).join('\n\n'),
          okLabel: t('env.ov.undo'),
          danger: !merge,
        });
        if (!yes) return;
        const again = await api.envSet(c.scope, c.name, value, cur?.value ?? null);
        if (again.conflict) throw t('env.err.changed');
      }
      toasts.success(t('env.toast.restored', { name: c.name }), [t('env.toast.restart_hint')]);
    } catch (e) {
      toasts.error(t('env.toast.restore_failed', { name: c.name }), [errText(e)]);
    } finally {
      this.saving = false;
      await this.load();
    }
  }

  async clearHistory() {
    if (!(await store.confirm({ title: t('env.hist.clear'), message: t('env.hist.clear_ask'), okLabel: t('env.hist.clear'), danger: true }))) return;
    try {
      await api.envHistoryClear();
      toasts.success(t('env.hist.cleared'), []);
    } catch (e) {
      toasts.error(t('env.hist.clear_failed'), [errText(e)]);
    }
    await this.load();
  }
}

export const env = new EnvStore();

if (import.meta.hot) import.meta.hot.decline();
