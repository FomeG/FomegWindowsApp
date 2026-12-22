// "Mở lại bằng quyền Admin" (core/elevate.rs): app mở bằng quyền thường, việc cần quyền Admin thì người dùng mở lại ở đúng trang đang xem.
// Nút ở thanh trạng thái, câu nhắc ở dòng đếm của trang (AdminHint.svelte), thông báo lỗi thiếu quyền và Cài đặt → Windows đều gọi `relaunch`.
import { store } from './store.svelte.js';
import { prefs } from './prefs.svelte.js';
import { snapshot } from './storage.js';
import { toasts } from './toasts.svelte.js';
import { errText, needsAdmin } from './format.js';
import { t } from './i18n.svelte.js';
import * as api from './api.js';

class Admin {
  busy = $state(false);

  /** App đang chạy bằng quyền thường (đã đọc xong cài đặt). */
  get needed() {
    return store.settingsLoaded && !store.settings.is_admin;
  }

  /** Lỗi này hết khi mở lại bằng quyền Admin. */
  helps(text) {
    return this.needed && needsAdmin(text);
  }

  async #ask() {
    // app nằm ngoài Program Files, hoặc WebView2 chỉ cài cho tài khoản này: lần nào cũng nhắc, vì chương trình khác có thể đã thay tệp
    const { exe_protected, webview_shared } = store.settings;
    const risks = [!exe_protected && t('shell.admin.ask_folder'), !webview_shared && t('shell.admin.ask_webview')].filter(Boolean);
    if (!risks.length && !prefs.askAdmin) return true;
    const opts = { title: t('shell.admin.ask_title'), message: t('shell.admin.ask'), okLabel: t('shell.admin.relaunch') };
    if (risks.length) return store.confirm({ ...opts, message: [opts.message, ...risks].join('\n\n') });
    const r = await store.confirm({ ...opts, checkLabel: t('shell.admin.no_ask') });
    if (r.ok && r.checked) prefs.set('askAdmin', false);
    return r.ok;
  }

  async relaunch() {
    if (this.busy) return;
    this.busy = true;
    try {
      // thành công thì app thoát luôn; người dùng chọn Không ở câu hỏi của Windows thì thôi, không phải lỗi
      if (await this.#ask()) await api.relaunchAdmin(store.page, snapshot());
    } catch (e) {
      toasts.error(t('shell.admin.failed'), [errText(e)]);
    } finally {
      this.busy = false;
    }
  }
}

export const admin = new Admin();

// Store dùng chung (một bản duy nhất): sửa file khi dev -> tải lại cả trang, tránh hai bản cũ / mới cùng chạy sau HMR.
if (import.meta.hot) import.meta.hot.decline();
