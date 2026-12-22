import { mount } from 'svelte';
import './app.css';
import './v3.css';
import App from './App.svelte';
import { i18n, t } from './lib/i18n.svelte.js';
import { store } from './lib/store.svelte.js';
import { toasts } from './lib/toasts.svelte.js';
import { prefs } from './lib/prefs.svelte.js'; // đặt theme đã lưu lên trang ngay khi nạp
import { mirrorTo } from './lib/storage.js';
import { historyLen, HISTORY_DEFAULT } from './lib/sys.svelte.js';
import * as api from './lib/api.js';


// Font icon của Windows (Segoe Fluent Icons / MDL2). Không có (trình duyệt ngoài Windows) -> ẩn glyph.
try {
  const g = document.createElement('canvas').getContext('2d');
  const w = (f) => { g.font = '32px ' + f; return g.measureText('').width; };
  if (w('"Segoe Fluent Icons", "Segoe MDL2 Assets", monospace') === w('monospace')) document.documentElement.classList.add('no-icon-font');
} catch {}

// Chặn menu chuột phải mặc định của WebView2 (Tải lại, In, Kiểm tra phần tử…) và phím mở công cụ nhà phát triển.
// Menu chuột phải của app (ContextMenu) vẫn chạy vì handler của từng thành phần vẫn nhận sự kiện.
// Bản release: ô nhập vẫn có menu Cắt / Sao chép / Dán (không có mục Kiểm tra vì bản release không kèm DevTools).
// Bản dev: giữ Alt khi chuột phải / bấm F12 để vẫn gỡ lỗi được.
const DEV = import.meta.env.DEV;
/** Trang toàn chữ, không có ô tìm riêng: thanh tìm của trình duyệt (Ctrl+F) có ích. */
const TEXT_PAGES = ['settings', 'changes'];
const editable = (el) => !!el?.closest?.('input, textarea, [contenteditable="true"]');
window.addEventListener(
  'contextmenu',
  (e) => {
    if (DEV && e.altKey) return;
    if (!DEV && editable(e.target)) return;
    e.preventDefault();
  },
  true
);
window.addEventListener(
  'keydown',
  (e) => {
    if (DEV && e.altKey) return;
    const k = e.key.toLowerCase();
    const ctrl = e.ctrlKey || e.metaKey;
    const devtools = e.key === 'F12' || (ctrl && e.shiftKey && ['i', 'j', 'c', 'k'].includes(k)) || (ctrl && (k === 'u' || k === 'p' || k === 's'));
    if (devtools) {
      e.preventDefault();
      e.stopPropagation();
    } else if ((e.key === 'F3' || (ctrl && (k === 'f' || k === 'g'))) && !TEXT_PAGES.includes(store.page)) {
      // thanh tìm của trình duyệt chỉ thấy các hàng đang vẽ (bảng ảo hoá) nên hay báo sai là không có. Chỉ chặn thanh đó: SearchBox vẫn
      // nhận Ctrl+F.
      e.preventDefault();
    }
  },
  true
);

// Lỗi JS không ai bắt -> báo bằng thông báo (không bao giờ "bấm mà không thấy gì"); tối đa một lần mỗi 3 s.
let lastErr = 0;
async function reportError(err) {
  const msg = String(err?.message || err?.reason?.message || err?.reason || err || '').trim();
  if (!msg || /ResizeObserver loop/i.test(msg) || Date.now() - lastErr < 3000) return;
  lastErr = Date.now();
  console.error(err);
  try {
    toasts.error(t('shell.ui_error'), [msg.slice(0, 300)]);
  } catch {}
}
window.addEventListener('error', (e) => reportError(e.error || e.message));
window.addEventListener('unhandledrejection', (e) => reportError(e.reason));

// Nạp ngôn ngữ đã chọn (tiếng Anh tải động) trước khi vẽ để không nháy chữ tiếng Việt.
i18n.onChange = (locale) => api.setLocale(locale).catch(() => {});
await i18n.init();

// Mở cùng Windows (--autostart, core/autostart.rs): cửa sổ nằm ẩn ở khay. Chưa vẽ giao diện, chưa quét gì cho tới lần đầu
// cửa sổ hiện (bấm icon khay / menu khay / mở app lần nữa -> sự kiện 'tray' { hidden: false }). Trong lúc chờ chỉ báo backend
// các tuỳ chọn có tác dụng khi ẩn: nhịp lấy mẫu khi ẩn, độ dài lịch sử hiệu năng và nút đóng thu xuống khay (ngôn ngữ menu
// khay đã gửi trong i18n.init). sys.init gửi lại khi giao diện đã vẽ (vô hại).
let startPage = ''; // app vừa được mở lại bằng quyền Admin: mở đúng trang đang xem
let safe = false; // lần trước app tắt đột ngột khi vừa mở: hỏi trước khi quét gì (SafeStart.svelte)
async function waitUntilShown() {
  try {
    let shown;
    const visible = new Promise((r) => (shown = r));
    const off = await api.listen('tray', (e) => { if (!e?.hidden) shown(); }); // đăng ký TRƯỚC khi hỏi: không lỡ sự kiện
    const l = await api.launchInfo();
    startPage = l?.page || '';
    safe = !!l?.safe;
    if (l?.private) mirrorTo(api.uiPrefsSave);
    if (l?.hidden) {
      if (prefs.idleMs !== 5000) api.setIdleInterval(prefs.idleMs).catch(() => {});
      if (historyLen() !== HISTORY_DEFAULT) api.setHistoryLen(historyLen()).catch(() => {}); // backend mặc định 1 giờ
      api.setCloseToTray(prefs.trayOnClose).catch(() => {});
      await visible;
    }
    off();
  } catch {} // lỗi bất kỳ: vẽ ngay như cũ
}
await waitUntilShown();
if (prefs.zoom !== 100) await api.setZoom(prefs.zoom).catch(() => {}); // trước khi vẽ: không thấy trang đổi cỡ
const app = mount(App, { target: document.getElementById('app'), props: { startPage, safe } });
export default app;
