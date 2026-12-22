// "Thay đổi gần đây" của trang Khởi động và Dịch vụ: những lần app bật / tắt mục, đổi kiểu khởi động (backend: core/changes.rs).
// Hoàn tác không có lệnh riêng: tìm mục đó trong danh sách vừa quét lại, còn đúng trạng thái lần đổi ấy để lại thì gọi store.toggle /
// store.setMode như khi bấm tay (cùng câu hỏi, cùng chỗ từ chối dịch vụ quan trọng).
import * as api from './api.js';
import { store } from './store.svelte.js';
import { toasts, summarize } from './toasts.svelte.js';
import { START_LABELS, errText } from './format.js';
import { t } from './i18n.svelte.js';

/** Tên dùng qua nhiều lần đăng nhập: bản theo lần đăng nhập (`name_1a2b3`) thì bỏ đuôi, như services.rs::template_name. */
const baseName = (s) => (s.per_user ? s.key1.replace(/(?<=.)_[^_]*$/, '') : s.key1).toLowerCase();
const stateOf = (it) => (it.kind === 'Svc' ? it.start_type : it.on ? 'on' : 'off');

class Changes {
  /** mới nhất trước */
  list = $state.raw([]);
  error = $state('');
  busy = $state(false);
  #services = $derived(new Map(store.services.map((s) => [baseName(s), s])));

  async load() {
    try {
      this.list = (await api.changesList()) || [];
      this.error = '';
    } catch (e) {
      this.error = errText(e);
    }
  }

  /** Mục trong danh sách hiện tại ứng với một bước (undefined = không còn). */
  find(s) {
    return s.kind === 'svc' ? this.#services.get(s.key.toLowerCase()) : store.startupById.get(s.key);
  }
  name(s) {
    return this.find(s)?.name || (s.kind === 'svc' ? s.key : s.key.split('|').pop());
  }
  label(state) {
    return state === 'on' ? t('startup.hist.is_on') : state === 'off' ? t('startup.hist.is_off') : START_LABELS[state] || state;
  }

  /** Những lần đổi có liên quan tới trang đang xem. */
  forPage(page) {
    if (page === 'services') return this.list.filter((c) => c.steps.some((s) => s.kind === 'svc'));
    const listed = new Set(store.startup.filter((it) => it.kind === 'Service').map(baseName));
    return this.list.filter((c) => c.steps.some((s) => s.kind === 'item' || listed.has(s.key.toLowerCase())));
  }

  text(c) {
    const [s] = c.steps;
    const n = c.steps.length;
    const item = c.steps.find((x) => x.kind === 'item');
    if (n === 1) return s.kind === 'svc' ? `${this.name(s)}: ${this.label(s.before)} → ${this.label(s.after)}` : t(s.after === 'on' ? 'startup.hist.on' : 'startup.hist.off', { name: this.name(s) });
    if (item) return t(item.after === 'on' ? 'startup.hist.on_n' : 'startup.hist.off_n', { count: n, n });
    const same = c.steps.every((x) => x.after === s.after);
    return t('startup.hist.services', { count: n, n }) + (same ? ` → ${this.label(s.after)}` : '');
  }

  /** Các bước còn hoàn tác được: mục còn đó và vẫn ở trạng thái mà lần đổi ấy để lại. */
  left(c) {
    return c.steps.filter((s) => { const it = this.find(s); return it && stateOf(it) === s.after; });
  }

  async undo(c) {
    if (this.busy) return;
    this.busy = true;
    try {
      await store.scan({ quiet: true }); // chương trình khác có thể đã đổi sau lần đọc trước
      const rows = this.left(c).map((s) => ({ s, it: this.find(s) }));
      if (!rows.length) return void toasts.warn(t('startup.hist.gone'), []);
      if (rows.length === 1) {
        const { s, it } = rows[0];
        await (s.kind === 'svc' ? store.setMode([it], s.before) : store.toggle([it], s.before === 'on'));
        return;
      }
      const items = rows.map(({ s, it }) => ({ label: it.name, side: this.label(s.before) }));
      if (!(await store.confirm({ title: t('startup.hist.undo'), message: t('startup.hist.ask', { count: rows.length, n: rows.length }), items, okLabel: t('startup.hist.undo') }))) return;
      const groups = new Map(); // cùng loại, cùng đích thì đổi trong một lệnh
      for (const { s, it } of rows) {
        const k = `${s.kind}:${s.before}`;
        groups.set(k, [...(groups.get(k) || []), it]);
      }
      let ok = 0;
      const errors = [];
      for (const [k, list] of groups) {
        const [kind, to] = k.split(':');
        const res = kind === 'svc' ? await store.setMode(list, to, { confirmed: true, quiet: true }) : await store.toggle(list, to === 'on', { quiet: true });
        for (const it of list) {
          const e = res.get(kind === 'svc' ? it.key1 : it.id);
          if (e === '') ok++;
          else if (e) errors.push(`${it.name}: ${e}`);
        }
      }
      const other = c.steps.length - rows.length;
      summarize(t('startup.hist.undo'), t('startup.unit.items'), ok, errors, other ? [t('startup.hist.skipped', { count: other, n: other })] : []);
    } finally {
      this.busy = false;
    }
  }

  async clear() {
    if (!(await store.confirm({ title: t('startup.hist.clear'), message: t('startup.hist.clear_ask'), okLabel: t('startup.hist.clear'), danger: true }))) return;
    try {
      await api.changesClear();
      toasts.success(t('startup.hist.cleared'), []);
    } catch (e) {
      toasts.error(t('startup.hist.clear_failed'), [errText(e)]);
    }
    await this.load();
  }
}

export const changes = new Changes();

if (import.meta.hot) import.meta.hot.decline();
