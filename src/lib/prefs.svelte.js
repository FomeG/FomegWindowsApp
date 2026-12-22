// Tuỳ chọn giao diện được nhớ trong localStorage (theme, sidebar thu gọn, AI panel, khoảng biểu đồ…).
import { setItem, firstRun } from './storage.js';

function load(key, def) {
  try {
    const v = localStorage.getItem(key);
    return v == null ? def : JSON.parse(v);
  } catch {
    return def;
  }
}
function save(key, v) {
  setItem(key, JSON.stringify(v));
}

function startupKindsPref() {
  const v = load('ui:startupKinds', null);
  if (Array.isArray(v)) return v.filter((k) => typeof k === 'string');
  return load('ui:startupAll', false) ? [] : ['Run', 'Folder'];
}

/** Theme đã lưu (chữ thường, không phải JSON như các khoá khác); lần mở đầu tiên thì theo chế độ Sáng / Tối của Windows rồi nhớ luôn.
 *  Đặt lên trang ngay lúc nạp module: trước khi vẽ nên không nháy màu, và `prefs.theme` luôn đúng với trang. */
function savedTheme() {
  let theme = 'dark';
  try {
    if (localStorage.getItem('theme') === 'light') theme = 'light';
    else if (firstRun) {
      if (matchMedia('(prefers-color-scheme: light)').matches) theme = 'light';
      setItem('theme', theme);
    }
  } catch {}
  if (typeof document !== 'undefined') document.documentElement.dataset.theme = theme;
  return theme;
}

/** Cỡ chữ và giao diện (%), cả trang phóng to cùng nhau; gửi cho backend lúc mở app và khi đổi (api.setZoom). */
export const ZOOMS = [90, 100, 110, 125, 150];
const savedZoom = () => { const z = load('ui:zoom', 100); return ZOOMS.includes(z) ? z : 100; };

class Prefs {
  theme = $state(savedTheme());
  zoom = $state(savedZoom());
  collapsed = $state(load('ui:collapsed', false));
  aiOpen = $state(load('ui:aiOpen', false));
  aiWidth = $state(load('ui:aiWidth', 380));
  perfSel = $state(load('ui:perfSel', 'cpu'));
  perfRange = $state(load('ui:perfRange', 1)); // phút
  perfCores = $state(load('ui:perfCores', false)); // true = từng CPU logic
  interval = $state(load('ui:interval', 1000));
  idleMs = $state(load('ui:idleMs', 5000)); // lấy mẫu khi cửa sổ ẩn; 0 = không
  historyMs = $state(load('ui:historyMs', 3_600_000)); // độ dài lịch sử hiệu năng (ms), xem sys.setHistory / historyLen
  staleDays = $state(load('ui:staleDays', 90)); // ngưỡng "Lâu không dùng" (trang Ứng dụng)
  appsMeasure = $state(load('ui:appsMeasure', true)); // tự đo dung lượng thật khi mở trang Ứng dụng
  // thư mục liên quan sau khi gỡ + tab Còn sót lại: 'recycle' | 'permanent' (giá trị lạ = 'recycle'; mỗi lần dọn vẫn đổi được trong popup)
  leftoverMode = $state(load('ui:leftoverMode', 'recycle') === 'permanent' ? 'permanent' : 'recycle');
  // Nguồn hiện khi mở trang Khởi động ([] = mọi nguồn). Khoá cũ `ui:startupAll` (true = mọi nguồn) vẫn được đọc.
  startupKinds = $state(startupKindsPref());
  trayOnClose = $state(load('ui:trayOnClose', true)); // nút đóng thu cửa sổ xuống khay hệ thống (backend: tray.rs)
  askAdmin = $state(load('ui:askAdmin', true)); // hỏi trước khi "Mở lại bằng quyền Admin" (admin.svelte.js)
  updateAuto = $state(load('ui:updateAuto', true)); // tự kiểm tra bản mới (update.svelte.js)

  set(key, v) {
    this[key] = v;
    save('ui:' + key, v);
  }
  toggleTheme() {
    this.theme = this.theme === 'dark' ? 'light' : 'dark';
    document.documentElement.dataset.theme = this.theme;
    setItem('theme', this.theme);
  }
}

export const prefs = new Prefs();
export { load as loadPref, save as savePref };

// Store dùng chung (một bản duy nhất): sửa file khi dev -> tải lại cả trang, tránh hai bản cũ / mới cùng chạy sau HMR.
if (import.meta.hot) import.meta.hot.decline();
