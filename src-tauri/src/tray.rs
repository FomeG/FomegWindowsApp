// Khay hệ thống (vùng thông báo cạnh đồng hồ) + chỉ chạy MỘT bản app mỗi phiên đăng nhập – như RustWTM.
//
// - Icon khay: bấm trái = mở cửa sổ; chuột phải = menu "Mở cửa sổ" / "Thoát". Chữ menu theo ngôn ngữ giao diện
//   (`relabel` khi đổi ngôn ngữ).
// - Nút đóng (X) của cửa sổ: khi tuỳ chọn "thu xuống khay khi đóng" bật (Cài đặt → Windows, giao diện báo qua
//   `set_close_to_tray`) VÀ icon khay đã tạo được -> chỉ ẩn cửa sổ, app chạy tiếp. Mặc định ở backend là tắt, nên nếu
//   giao diện không tải được thì nút đóng vẫn thoát app. "Thoát" ở menu khay luôn thoát thật.
// - Ẩn xuống khay = như thu nhỏ: luồng đo chuyển sang nhịp nền (AppState::visible = false), không phát sự kiện.
// - Một bản duy nhất: mutex có tên trong phiên (`Local\…`). Mở app lần nữa (vd. từ Start khi app đang ở khay) -> bản
//   mới báo bản đang chạy hiện cửa sổ (event có tên) rồi thoát ngay. Bản debug dùng tên khác để `tauri dev` chạy được
//   cạnh bản đã cài. "Mở lại bằng quyền Admin" nhả mutex trước khi mở bản mới (`release` / `reacquire`).
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE};

use crate::core::util;
use crate::state::AppState;
use crate::tr;

const TRAY_ID: &str = "main";
const WINDOW: &str = "main";

/// Nút đóng thu cửa sổ xuống khay (giao diện đặt lúc khởi động và khi đổi tuỳ chọn).
static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(false);
/// Icon khay đã tạo được (không có icon thì không bao giờ ẩn cửa sổ: sẽ không còn cách mở lại).
static READY: AtomicBool = AtomicBool::new(false);

pub fn set_close_to_tray(on: bool) {
    CLOSE_TO_TRAY.store(on, Ordering::Relaxed);
}

fn menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let show = MenuItem::with_id(app, "show", tr!("app.tray.show"), true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", tr!("app.tray.quit"), true, None::<&str>)?;
    Menu::with_items(app, &[&show, &PredefinedMenuItem::separator(app)?, &quit])
}

/// Tạo icon khay. Lỗi (hiếm: Explorer chưa chạy…) chỉ ghi log; khi đó nút đóng thoát app như thường.
pub fn setup(app: &AppHandle) {
    let build = || -> tauri::Result<()> {
        let mut b = TrayIconBuilder::with_id(TRAY_ID)
            .tooltip("Vietnamese's Ultimate W App")
            .menu(&menu(app)?)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, e| match e.id().as_ref() {
                "show" => show(app),
                "quit" => app.exit(0),
                _ => {}
            })
            .on_tray_icon_event(|tray, e| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                    show(tray.app_handle());
                }
            });
        if let Some(icon) = app.default_window_icon() {
            b = b.icon(icon.clone());
        }
        b.build(app)?;
        Ok(())
    };
    match build() {
        Ok(()) => READY.store(true, Ordering::Relaxed),
        Err(e) => util::log_line(&format!("Không tạo được icon khay hệ thống: {e}")),
    }
}

/// Đổi ngôn ngữ giao diện: dựng lại menu khay theo ngôn ngữ mới.
pub fn relabel(app: &AppHandle) {
    if let (Some(tray), Ok(m)) = (app.tray_by_id(TRAY_ID), menu(app)) {
        let _ = tray.set_menu(Some(m));
    }
}

fn set_visible(app: &AppHandle, visible: bool) {
    if let Some(st) = app.try_state::<Arc<AppState>>() {
        st.visible.store(visible, Ordering::Relaxed);
        st.wake();
    }
    // giao diện: hiện gợi ý một lần sau lần đầu thu xuống khay (xem sys.svelte.js)
    let _ = app.emit("tray", serde_json::json!({ "hidden": !visible }));
}

/// Hiện cửa sổ chính và đưa lên trước (từ icon khay, menu, hoặc khi app được mở lần nữa).
pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(WINDOW) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
    set_visible(app, true);
}

/// Gọi khi cửa sổ chính nhận yêu cầu đóng. true = đã thu xuống khay (hãy huỷ việc đóng); false = để app thoát.
pub fn hide_on_close(app: &AppHandle) -> bool {
    if !CLOSE_TO_TRAY.load(Ordering::Relaxed) || !READY.load(Ordering::Relaxed) {
        return false;
    }
    let Some(w) = app.get_webview_window(WINDOW) else { return false };
    if w.hide().is_err() {
        return false;
    }
    set_visible(app, false);
    true
}

// ---------------- một bản duy nhất ----------------

const NAME: &str = if cfg!(debug_assertions) { "fomeg-windows-app-dev" } else { "fomeg-windows-app" };
static MUTEX: AtomicIsize = AtomicIsize::new(0);
static SHOW_EVENT: AtomicIsize = AtomicIsize::new(0);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn mutex_name() -> Vec<u16> {
    wide(&format!(r"Local\{NAME}-instance"))
}
fn event_name() -> Vec<u16> {
    wide(&format!(r"Local\{NAME}-show"))
}

/// Tạo mutex; Some(đã có bản khác giữ) hoặc None khi không tạo được (coi như không có bản khác).
fn take_mutex() -> Option<bool> {
    unsafe {
        let h = CreateMutexW(None, false, PCWSTR(mutex_name().as_ptr())).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(h);
            return Some(true);
        }
        MUTEX.store(h.0 as isize, Ordering::Relaxed);
        Some(false)
    }
}

/// Báo bản đang chạy hiện cửa sổ. Thử lại một lúc: bản kia có thể vừa khởi động, chưa kịp tạo event.
fn signal_other() -> bool {
    let name = event_name();
    for _ in 0..20 {
        unsafe {
            if let Ok(h) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(name.as_ptr())) {
                let ok = SetEvent(h).is_ok();
                let _ = CloseHandle(h);
                return ok;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    false
}

/// Gọi đầu `run()`. false = đã có bản khác đang chạy và nó đã được báo hiện cửa sổ -> bản này thoát ngay.
/// Không báo được (vd. bản kia chạy quyền cao hơn) thì vẫn chạy tiếp, để người dùng không bị "bấm mà không thấy gì".
pub fn acquire() -> bool {
    if take_mutex() == Some(true) && signal_other() {
        return false;
    }
    unsafe {
        if let Ok(h) = CreateEventW(None, false, false, PCWSTR(event_name().as_ptr())) {
            SHOW_EVENT.store(h.0 as isize, Ordering::Relaxed);
        }
    }
    true
}

/// Luồng chờ tín hiệu "hiện cửa sổ" từ bản được mở sau (chỉ ngủ trong WaitForSingleObject, không tốn CPU).
pub fn listen(app: AppHandle) {
    let h = SHOW_EVENT.load(Ordering::Relaxed);
    if h == 0 {
        return;
    }
    let _ = std::thread::Builder::new().name("instance-show".into()).stack_size(64 * 1024).spawn(move || {
        while unsafe { WaitForSingleObject(HANDLE(h as *mut std::ffi::c_void), INFINITE) } == WAIT_OBJECT_0 {
            show(&app);
        }
    });
}

/// Nhả mutex trước khi mở một bản thay thế ("Mở lại bằng quyền Admin"), để bản mới không tưởng app vẫn đang chạy.
pub fn release() {
    let h = MUTEX.swap(0, Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let _ = CloseHandle(HANDLE(h as *mut std::ffi::c_void));
        }
    }
}

/// Bản thay thế không mở được (người dùng từ chối UAC…): bản này chạy tiếp, giữ lại mutex.
pub fn reacquire() {
    if MUTEX.load(Ordering::Relaxed) == 0 {
        let _ = take_mutex();
    }
}
