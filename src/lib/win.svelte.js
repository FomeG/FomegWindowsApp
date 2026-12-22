// Cửa sổ có đang khuất không: thu nhỏ, ở khay, hoặc WebView2 báo trang không hiện. Thu nhỏ hay ẩn cửa sổ KHÔNG đổi
// `document.hidden` trong WebView2, nên backend báo bằng sự kiện `window_state` (tray.rs). Mọi vòng lặp của giao diện xét `win.hidden`,
// không xét `document.hidden`.
import * as api from './api.js';

class Win {
  #page = $state(false); // document.hidden
  #app = $state(false); // backend: thu nhỏ / ở khay
  #fns = new Set();
  #started = false;

  get hidden() {
    return this.#page || this.#app;
  }

  /** Gọi một lần khi giao diện bắt đầu vẽ (sys.init). */
  init() {
    if (this.#started) return;
    this.#started = true;
    this.#page = document.hidden;
    document.addEventListener('visibilitychange', () => this.#change(() => (this.#page = document.hidden)));
    api.listen('window_state', (e) => this.#change(() => (this.#app = !!e?.hidden))).catch(() => {});
  }

  /** fn(hidden) mỗi lần cửa sổ khuất đi / hiện lại. Trả hàm gỡ. */
  onChange(fn) {
    this.#fns.add(fn);
    return () => this.#fns.delete(fn);
  }

  #change(set) {
    const was = this.hidden;
    set();
    if (this.hidden !== was) for (const fn of [...this.#fns]) fn(this.hidden);
  }
}

export const win = new Win();

if (import.meta.hot) import.meta.hot.decline();
