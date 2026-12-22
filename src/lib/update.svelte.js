// Tự cập nhật (backend: src-tauri/src/update.rs, kế hoạch: docs/auto-update-plan.md).
// Kiểm tra 10 s sau khi mở app, rồi mỗi 6 giờ – chỉ khi cửa sổ đang hiện (khuất thì kiểm tra bù lúc hiện lại) và người dùng bật
// "Tự kiểm tra".
// Bản tự build (không có repo / khoá do CI nhúng) -> info.enabled = false, không kiểm tra gì.
import * as api from './api.js';
import { prefs, loadPref, savePref } from './prefs.svelte.js';
import { toasts } from './toasts.svelte.js';
import { errText } from './format.js';
import { t, i18n } from './i18n.svelte.js';
import { APP_VERSION } from './version.js';
import { loadChangelog } from './changelog.js';
import { win } from './win.svelte.js';

const FIRST_MS = 10_000;
const EVERY_MS = 6 * 3600_000;
/** "Để sau" có tác dụng bao lâu (app nằm ở khay nhiều tuần nên "tới lần mở sau" là quá lâu). */
const LATER_MS = 24 * 3600_000;

class Updater {
  /** { enabled, version, repo } */
  info = $state(null);
  /** bản mới đang báo: { version, current, notes, date_ms } | null */
  avail = $state(null);
  checking = $state(false);
  error = $state('');
  lastCheck = $state(0);
  /** idle | download | install */
  phase = $state('idle');
  got = $state(0);
  total = $state(0);
  /** "Để sau": ẩn popup của bản đó tới lần mở app sau, nhiều nhất một ngày */
  hidden = $state(false);
  #later = { version: '', at: 0 };
  /** phiên bản đã bấm "Bỏ qua bản này" (nhớ trong `update:skip`); là $state để popup mở lại được bằng open() */
  skipped = $state(loadPref('update:skip', ''));
  /** người dùng tự mở popup -> focus nút Cập nhật; popup tự hiện thì không (đang gõ mà bấm Space là cập nhật ngay) */
  byUser = false;
  /** có bản mới, chờ lúc người dùng ngừng gõ rồi mới tự hiện popup */
  waiting = $state(false);
  #quiet = false; // màn hình "mở an toàn" tự báo bản mới: popup không che lời giải thích
  #lastKey = 0;
  #timer = 0;
  #missed = false; // tới giờ kiểm tra mà cửa sổ đang khuất
  #started = false;

  /** popup "Có bản cập nhật mới" (UpdateDialog) có hiện không */
  get show() {
    return !!this.avail && !this.waiting && (this.phase !== 'idle' || (!this.hidden && this.avail.version !== this.skipped));
  }

  /** now: kiểm tra ngay thay vì chờ 10 giây (mở an toàn sau một lần sập). */
  async init({ now = false } = {}) {
    if (this.#started) return;
    this.#started = true;
    this.#quiet = now;
    this.#whatsNew();
    try {
      this.info = await api.updateInfo();
    } catch {
      this.info = { enabled: false, version: '', repo: '' };
    }
    if (!this.info.enabled) return;
    api.listen('update_progress', (p) => {
      this.phase = p.stage;
      if (p.stage === 'download') {
        this.got = p.got;
        this.total = p.total;
      }
    }).catch(() => {});
    addEventListener('keydown', () => (this.#lastKey = Date.now()), { capture: true, passive: true });
    win.onChange((hidden) => {
      if (!hidden && this.#missed) this.#schedule(FIRST_MS);
    });
    this.#schedule(now ? 0 : FIRST_MS);
  }

  /** Rời màn hình "mở an toàn": từ đây popup tự hiện như thường. */
  unquiet() {
    if (!this.#quiet) return;
    this.#quiet = false;
    this.#whenIdle();
  }

  /** Tự hiện popup khi đã 3 giây không gõ phím và không có hộp thoại nào khác đang mở. */
  #whenIdle() {
    if (!this.waiting || this.#quiet) return;
    if (Date.now() - this.#lastKey < 3000 || document.querySelector('.modal')) setTimeout(() => this.#whenIdle(), 1000);
    else this.waiting = false;
  }

  /** Lần mở đầu tiên sau khi lên version mới: toast "Đã cập nhật lên vX" + 3 dòng đầu của CHANGELOG(.vi).md (đầy đủ ở Cài đặt → Có gì mới).
   *  Lần cài đầu tiên (chưa nhớ version nào) thì chỉ ghi nhớ, không báo. */
  #whatsNew() {
    const last = loadPref('app:lastVersion', '');
    if (last === APP_VERSION) return;
    savePref('app:lastVersion', APP_VERSION);
    if (!last) return;
    loadChangelog(i18n.locale).then((list) => {
      const items = list.find((c) => c.version === APP_VERSION)?.bullets ?? [];
      const details = items.slice(0, 3);
      if (items.length > 3) details.push(t('update.done.more', { n: items.length - 3 }));
      details.push(t('update.done.hint'));
      toasts.push({ kind: 'success', title: t('update.done.title', { v: APP_VERSION }), details, timeout: 15000 });
    });
  }

  #schedule(ms) {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => this.#tick(), ms);
  }

  #tick() {
    // cửa sổ khuất: không gọi mạng, kiểm tra bù khi hiện lại. Đã tắt tự kiểm tra: thử lại ở chu kỳ sau
    this.#missed = win.hidden;
    if (!win.hidden && prefs.updateAuto) this.check().catch(() => {});
    this.#schedule(EVERY_MS);
  }

  /** manual = bấm "Kiểm tra ngay": báo cả bản đã "Bỏ qua", báo lỗi / "đã là bản mới nhất" bằng toast. */
  async check({ manual = false } = {}) {
    if (!this.info?.enabled || this.checking || this.phase !== 'idle') return;
    this.checking = true;
    this.error = '';
    try {
      const a = await api.updateCheck();
      if (manual) {
        this.byUser = true;
        this.waiting = false;
      } else if (a && !this.show && !this.waiting) {
        this.byUser = false;
        this.waiting = true;
        // hết hạn "Để sau", hoặc đã có bản mới hơn bản được để sau
        if (a.version !== this.#later.version || Date.now() - this.#later.at >= LATER_MS) this.hidden = false;
        this.#whenIdle();
      }
      this.avail = a;
      this.lastCheck = Date.now();
      if (manual) {
        if (a) {
          this.hidden = false;
          if (a.version === this.skipped) this.#setSkip('');
        } else {
          toasts.success(t('update.toast.latest', { v: this.info.version }));
        }
      }
    } catch (e) {
      this.error = errText(e);
      if (manual) toasts.error(t('update.toast.check_failed'), [this.error]);
    } finally {
      this.checking = false;
    }
  }

  #setSkip(v) {
    this.skipped = v;
    savePref('update:skip', v);
  }

  later() {
    this.#later = { version: this.avail?.version ?? '', at: Date.now() };
    this.hidden = true;
  }

  /** Chỉ bỏ qua đúng bản này: bản sau vẫn báo. */
  skip() {
    if (this.avail) this.#setSkip(this.avail.version);
  }

  /** Mở popup của bản mới (nút "Cập nhật" ở Có gì mới / Cài đặt → Thông tin); kể cả bản đã "Bỏ qua" / "Để sau". */
  open() {
    if (!this.avail) return;
    if (this.avail.version === this.skipped) this.#setSkip('');
    this.byUser = true;
    this.waiting = false;
    this.hidden = false;
  }

  /** Dừng tải (chỉ khi đang tải); popup về lại các nút như trước. */
  cancel() {
    if (this.phase === 'download') api.updateCancel().catch(() => {});
  }

  async install() {
    if (!this.avail || this.phase !== 'idle') return;
    this.phase = 'download';
    this.got = 0;
    this.total = 0;
    try {
      // thành công: bộ cài chạy, app tự đóng rồi được mở lại; trả về lúc còn đang tải = đã huỷ
      await api.updateInstall();
      if (this.phase === 'download') this.phase = 'idle';
    } catch (e) {
      this.phase = 'idle';
      toasts.error(t('update.toast.install_failed'), [errText(e)]);
    }
  }
}

export const updater = new Updater();

// Store dùng chung (một bản duy nhất): sửa file khi dev -> tải lại cả trang.
if (import.meta.hot) import.meta.hot.decline();
