// Nơi giao diện ghi tuỳ chọn: localStorage. Cửa sổ có quyền Admin chạy ở chế độ riêng tư (localStorage mất khi đóng), nên ở đó
// mỗi lần đổi còn gửi cả bộ cho backend giữ tới lần mở sau (core/ui_prefs.rs). Đọc thì dùng thẳng localStorage.
// Không import api.js (i18n.svelte.js dùng tệp này): main.js gắn hàm gửi.
/** Lần mở app đầu tiên trên máy này: chưa có tuỳ chọn nào được lưu. Tính lúc nạp module, trước khi có ai ghi gì. Khi đó ngôn ngữ
 *  và theme theo Windows; máy đã dùng app từ trước thì giữ nguyên như đang có. */
export const firstRun = (() => {
  try { return localStorage.length === 0; } catch { return false; }
})();

let send = null;
let busy = false;
let again = false;

/** Mọi tuỳ chọn đang có: { khoá: chuỗi }. */
export function snapshot() {
  const all = {};
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i);
      all[k] = localStorage.getItem(k);
    }
  } catch {}
  return all;
}

export function setItem(key, text) {
  try { localStorage.setItem(key, text); } catch {}
  if (send) push();
}

/** Từ giờ gửi cả bộ qua `fn(snapshot)` sau mỗi thay đổi. */
export function mirrorTo(fn) {
  send = fn;
}

// lần lượt từng lần gửi: hai thay đổi sát nhau thì bản mới hơn luôn là bản được giữ
async function push() {
  if (busy) { again = true; return; }
  busy = true;
  try {
    do {
      again = false;
      await send(snapshot());
    } while (again);
  } catch (e) {
    console.error(e);
  } finally {
    busy = false;
  }
}
