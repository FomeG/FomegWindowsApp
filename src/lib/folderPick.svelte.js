// Chọn một thư mục. Bình thường là hộp chọn của Windows. Cửa sổ có quyền Admin thì dùng danh sách của app (FolderPicker.svelte): hộp của Windows
// nạp tiện ích Explorer của các chương trình khác vào app.
import * as api from './api.js';
import { store } from './store.svelte.js';

class FolderPick {
  /** hộp chọn của app đang mở: { resolve } | null (App.svelte vẽ FolderPicker) */
  req = $state.raw(null);

  /** Trả đường dẫn, null = người dùng thôi. */
  async pick() {
    if (!store.settings.admin_session) return api.duPickFolder();
    if (this.req) return null;
    return new Promise((resolve) => (this.req = { resolve }));
  }

  done(path = null) {
    this.req?.resolve(path);
    this.req = null;
  }
}

export const folderPick = new FolderPick();

// Store dùng chung (một bản duy nhất): sửa file khi dev -> tải lại cả trang, tránh hai bản cũ / mới cùng chạy sau HMR.
if (import.meta.hot) import.meta.hot.decline();
