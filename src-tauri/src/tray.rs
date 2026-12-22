// Khay hệ thống (vùng thông báo cạnh đồng hồ) + chỉ chạy MỘT bản app mỗi phiên đăng nhập – như RustWTM.
//
// - Icon khay: bấm trái = mở cửa sổ; chuột phải = menu "Mở cửa sổ" / "Thoát". Chữ menu theo ngôn ngữ giao diện
//   (`relabel` khi đổi ngôn ngữ).
// - Nút đóng (X) của cửa sổ: khi tuỳ chọn "thu xuống khay khi đóng" bật (Cài đặt → Windows, giao diện báo qua
//   `set_close_to_tray`) VÀ icon khay đã tạo được -> chỉ ẩn cửa sổ, app chạy tiếp. Mặc định ở backend là tắt, nên nếu
//   giao diện không tải được thì nút đóng vẫn thoát app. "Thoát" ở menu khay thoát thật; còn việc đang chạy (core/jobs.rs) thì hỏi
//   trước, bấm lần nữa là thoát luôn.
// - Windows có thể không nhận icon (lúc vừa đăng nhập, Explorer chưa sẵn sàng) mà thư viện không báo lỗi: `icon_ok` hỏi lại Windows,
//   `keep_icon` thử lại trong 2 phút, vẫn không được thì hiện cửa sổ. Không có icon thì nút đóng thoát app.
// - Ẩn xuống khay hoặc thu nhỏ (`on_resized`): luồng đo chuyển sang nhịp nền (AppState::visible = false), không phát sự kiện; giao diện
//   được báo bằng `window_state` và ngừng mọi vòng lặp; WebView2 được hạ mức dùng bộ nhớ. WebView2 không tự biết những việc này:
//   thu nhỏ hay ẩn cửa sổ không đổi `document.hidden`. Ở khay thì webview cũng được ẩn (dừng vẽ, hẹn giờ và hiệu ứng); thu nhỏ thì
//   không ẩn nó, để mở lại không nháy khung trống.
// - Một bản duy nhất: mutex có tên trong phiên (`Local\…`). Mở app lần nữa (vd. từ Start khi app đang ở khay) -> bản
//   mới báo bản đang chạy hiện cửa sổ (event có tên) rồi thoát ngay. Bản debug dùng tên khác để `tauri dev` chạy được
//   cạnh bản đã cài. "Mở lại bằng quyền Admin" nhả mutex trước khi mở bản mới (`release` / `reacquire`).
//   Bản đang chạy là phiên Admin thì bản thường không mở được mutex (từ chối truy cập) = có bản khác; event của nó cho phép bản
//   thường báo hiện cửa sổ (chỉ có vậy).
// - Phiên Admin (core/elevate.rs): không có icon khay, nút đóng thoát hẳn, tiêu đề ghi rõ (`retitle`).
// - Cửa sổ chính được tạo ẨN (`visible: false` trong tauri.conf.json); mở bình thường thì `setup` hiện nó ngay. Mở cùng
//   Windows (`--autostart`, core/autostart.rs) thì cửa sổ nằm ẩn ở khay tới khi người dùng mở (giao diện chưa vẽ gì).
// - Bản `--autostart` mở sau khi app đã chạy thì thoát lặng lẽ, không bật cửa sổ của bản đang chạy lên.
use crate::core::util::lock;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

use crate::core::agent_pipe::SecurityDescriptor;
use crate::core::{apps, elevate, jobs, util};
use crate::state::AppState;
use crate::{tr, window_place};

const TRAY_ID: &str = "main";
const WINDOW: &str = "main";
const TOOLTIP: &str = "Vietnamese's Ultimate W App";
/// Chờ Windows nhận icon khay: 60 lần, mỗi lần 2 giây.
const ICON_TRIES: u32 = 60;

/// Nút đóng thu cửa sổ xuống khay (giao diện đặt lúc khởi động và khi đổi tuỳ chọn).
static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(false);
/// Đã tạo đối tượng icon khay; Windows có nhận icon hay chưa thì hỏi `icon_ok`.
static READY: AtomicBool = AtomicBool::new(false);
/// Windows tự mở app lúc đăng nhập (`--autostart`).
static AUTOSTART: AtomicBool = AtomicBool::new(false);
/// Cửa sổ chính đã hiện ít nhất một lần (main.js chỉ vẽ giao diện từ lúc đó).
static SHOWN: AtomicBool = AtomicBool::new(false);
/// Cửa sổ đang ẩn (ở khay, hoặc chưa hiện lần nào).
static HIDDEN: AtomicBool = AtomicBool::new(true);
static MINIMIZED: AtomicBool = AtomicBool::new(false);

pub fn set_close_to_tray(on: bool) {
    CLOSE_TO_TRAY.store(on, Ordering::Relaxed);
}

/// Ghi lại cách app được mở (gọi đầu `run()`).
pub fn set_launch(autostart: bool) {
    AUTOSTART.store(autostart, Ordering::Relaxed);
}

/// (mở cùng Windows, cửa sổ đã hiện lần nào chưa) – command `launch_info`.
pub fn launch_state() -> (bool, bool) {
    (AUTOSTART.load(Ordering::Relaxed), SHOWN.load(Ordering::Relaxed))
}

/// Đã tạo được icon khay (có thể còn đợi Windows nhận).
pub fn ready() -> bool {
    READY.load(Ordering::Relaxed)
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
            .tooltip(TOOLTIP)
            .menu(&menu(app)?)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, e| match e.id().as_ref() {
                "show" => show(app),
                "quit" if !hold_for_jobs(app) => app.exit(0),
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
        Ok(()) => {
            READY.store(true, Ordering::Relaxed);
            if !icon_ok(app, false) {
                keep_icon(app.clone());
            }
        }
        Err(e) => util::log_line(&format!("Không tạo được icon khay hệ thống: {e}")),
    }
}

/// Icon có thật sự nằm trong khay không: Windows chỉ cho sửa chú thích của icon nó đang giữ. `repair` = bảo thư viện gửi lại icon trước
/// (nó tự gửi lại khi thanh tác vụ vừa được tạo, nên giả đúng thông báo đó).
fn icon_ok(app: &AppHandle, repair: bool) -> bool {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{RegisterWindowMessageW, SendMessageW};
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return false };
    if repair {
        let _ = tray.with_inner_tray_icon(|t| unsafe {
            let msg = RegisterWindowMessageW(windows::core::w!("TaskbarCreated"));
            SendMessageW(HWND(t.window_handle()), msg, Some(WPARAM(0)), Some(LPARAM(0)));
        });
    }
    tray.set_tooltip(Some(TOOLTIP)).is_ok()
}

/// Windows chưa nhận icon: thử lại một lúc. Vẫn không được mà cửa sổ chưa hiện lần nào thì hiện nó, để app không chạy ngầm mà không thấy đâu.
fn keep_icon(app: AppHandle) {
    let _ = std::thread::Builder::new().name("tray-icon".into()).spawn(move || {
        for _ in 0..ICON_TRIES {
            std::thread::sleep(std::time::Duration::from_secs(2));
            if icon_ok(&app, true) {
                return;
            }
        }
        util::log_line("Windows không nhận icon khay hệ thống.");
        if !SHOWN.load(Ordering::Relaxed) {
            let a = app.clone();
            let _ = app.run_on_main_thread(move || show(&a));
        }
    });
}

/// Còn việc đang chạy mà thoát sẽ cắt ngang: hiện cửa sổ để giao diện hỏi (`quit_asked`). false = thoát được. Vừa hỏi xong mà người dùng
/// lại bấm thoát thì cho thoát: giao diện hỏng hay trình gỡ treo không giữ được app.
fn hold_for_jobs(app: &AppHandle) -> bool {
    static ASKED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let Some(what) = jobs::busy() else { return false };
    let mut asked = lock(&ASKED);
    if asked.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(30)) {
        return false;
    }
    *asked = Some(std::time::Instant::now());
    show(app);
    let _ = app.emit("quit_asked", serde_json::json!({ "jobs": what, "cut": jobs::would_cut(), "uninstall": apps::running().is_some() }));
    true
}

/// Tiêu đề cửa sổ; phiên Admin ghi rõ để phân biệt.
pub fn retitle(app: &AppHandle) {
    let mut title = String::from("Vietnamese's Ultimate W App");
    if elevate::is_session() {
        title.push_str(" – ");
        title.push_str(&tr!("app.title.admin"));
    }
    if let Some(w) = app.get_webview_window(WINDOW) {
        let _ = w.set_title(&title);
    }
}

/// Đổi ngôn ngữ giao diện: dựng lại menu khay và tiêu đề theo ngôn ngữ mới.
pub fn relabel(app: &AppHandle) {
    retitle(app);
    if let (Some(tray), Ok(m)) = (app.tray_by_id(TRAY_ID), menu(app)) {
        let _ = tray.set_menu(Some(m));
    }
}

/// Cửa sổ vừa ẩn / hiện / thu nhỏ / mở lại: báo luồng đo, giao diện (`window_state`) và WebView2. Không đổi thì không làm gì.
fn sync(app: &AppHandle) {
    let visible = !HIDDEN.load(Ordering::Relaxed) && !MINIMIZED.load(Ordering::Relaxed);
    if let Some(st) = app.try_state::<Arc<AppState>>() {
        if st.visible.swap(visible, Ordering::Relaxed) == visible {
            return;
        }
        if visible {
            st.page_visible.store(true, Ordering::Relaxed); // trang báo lại ngay nếu không đúng
        }
        st.wake(); // đo ngay, không để số cũ tới nhịp nền kế tiếp
    }
    low_memory(app, !visible);
    let _ = app.emit("window_state", serde_json::json!({ "hidden": !visible }));
}

/// Hạ mức dùng bộ nhớ của WebView2 khi không ai nhìn (nó dọn rác và trả bớt RAM), trả lại khi cửa sổ hiện.
fn low_memory(app: &AppHandle, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL};
    use windows::core::Interface;
    let Some(w) = app.get_webview_window(WINDOW) else { return };
    let level = if low { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
    // WebView2 quá cũ không có giao diện này: bỏ qua
    let _ = w.with_webview(move |v| unsafe {
        let _ = v.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_19>()).and_then(|c| c.SetMemoryUsageTargetLevel(level));
    });
}

/// Báo giao diện việc vào / ra khay: gợi ý một lần sau lần đầu thu xuống khay (sys.svelte.js); mở cùng Windows thì main.js đợi
/// lần hiện đầu tiên (`hidden: false`) mới vẽ.
fn emit_tray(app: &AppHandle, hidden: bool) {
    let _ = app.emit("tray", serde_json::json!({ "hidden": hidden }));
}

/// Cửa sổ chính đổi cỡ. Windows gửi sự kiện này cả khi thu nhỏ / mở lại, và rất dày khi đang kéo cạnh cửa sổ.
pub fn on_resized(window: &tauri::Window) {
    let min = window.is_minimized().unwrap_or(false);
    if MINIMIZED.swap(min, Ordering::Relaxed) != min {
        sync(window.app_handle());
    }
    on_moved();
}

/// Cửa sổ chính dời chỗ (hoặc đổi cỡ): nhớ lại cho lần mở sau.
pub fn on_moved() {
    if SHOWN.load(Ordering::Relaxed) {
        window_place::changed();
    }
}

/// Cửa sổ đang nằm ở khay, hoặc chưa hiện lần nào.
pub fn in_tray() -> bool {
    HIDDEN.load(Ordering::Relaxed)
}

/// Mở cùng Windows: cửa sổ nằm ở khay từ đầu.
pub fn stay_hidden(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(WINDOW) {
        let _ = AsRef::<tauri::Webview>::as_ref(&w).hide();
    }
    low_memory(app, true);
}

/// Hiện cửa sổ chính và đưa lên trước (từ icon khay, menu, hoặc khi app được mở lần nữa). Gọi trên luồng cửa sổ.
pub fn show(app: &AppHandle) {
    if crate::webview_guard::reopen_if_dead(app) {
        return;
    }
    let first = !SHOWN.swap(true, Ordering::Relaxed);
    if let Some(w) = app.get_webview_window(WINDOW) {
        // webview trước, cửa sổ sau: không hiện ra một khung trống
        let _ = AsRef::<tauri::Webview>::as_ref(&w).show();
        let _ = w.unminimize();
        if first && window_place::take_maximize() {
            let _ = w.maximize();
        }
        let _ = w.show();
        let _ = w.set_focus();
    }
    HIDDEN.store(false, Ordering::Relaxed);
    sync(app);
    emit_tray(app, false);
}

/// Gọi khi cửa sổ chính nhận yêu cầu đóng. true = huỷ việc đóng (đã thu xuống khay, hoặc đang hỏi vì còn việc chạy); false = app thoát.
pub fn keep_open(app: &AppHandle) -> bool {
    hide_to_tray(app) || hold_for_jobs(app)
}

fn hide_to_tray(app: &AppHandle) -> bool {
    if !CLOSE_TO_TRAY.load(Ordering::Relaxed) || !READY.load(Ordering::Relaxed) || !(icon_ok(app, false) || icon_ok(app, true)) {
        return false;
    }
    let Some(w) = app.get_webview_window(WINDOW) else { return false };
    if w.hide().is_err() {
        return false;
    }
    let _ = AsRef::<tauri::Webview>::as_ref(&w).hide();
    HIDDEN.store(true, Ordering::Relaxed);
    sync(app);
    emit_tray(app, true);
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
        let h = match CreateMutexW(None, false, PCWSTR(mutex_name().as_ptr())) {
            Ok(h) => h,
            // mutex có sẵn và là của phiên Admin
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => return Some(true),
            Err(_) => return None,
        };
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
                // bản này là chương trình người dùng vừa mở (đang được quyền lên trước): nhường quyền đó cho bản đang chạy,
                // để cửa sổ của nó lên trước thật thay vì chỉ nháy trên thanh tác vụ
                let _ = AllowSetForegroundWindow(ASFW_ANY);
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
/// Không báo được thì vẫn chạy tiếp, để người dùng không bị "bấm mà không thấy gì".
/// `autostart` (Windows tự mở lúc đăng nhập): đã có bản chạy thì thoát luôn, KHÔNG bật cửa sổ của nó lên.
pub fn acquire(autostart: bool) -> bool {
    if take_mutex() == Some(true) && (autostart || (signal_other() && other_running())) {
        return false;
    }
    if let Some(h) = show_event() {
        SHOW_EVENT.store(h.0 as isize, Ordering::Relaxed);
    }
    true
}

/// Có thật một tiến trình khác của app ở phiên này. Tên mutex và event thì chương trình nào cũng tạo được: chỉ tin chúng thì app thoát mà
/// không có cửa sổ nào hiện ra.
fn other_running() -> bool {
    use crate::core::util;
    use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    let me = std::process::id();
    let exe = std::env::current_exe().ok().and_then(|p| Some(p.file_name()?.to_string_lossy().to_lowercase())).unwrap_or_default();
    let session = |pid: u32| {
        let mut s = 0u32;
        unsafe { ProcessIdToSessionId(pid, &mut s) }.is_ok().then_some(s)
    };
    let mine = session(me);
    let found = util::process_tree().iter().any(|(pid, _, name)| *pid != me && is_app(&name.to_lowercase(), &exe) && session(*pid).is_none_or(|s| Some(s) == mine));
    if !found {
        util::log_line("Có chương trình khác giữ tên của app nhưng không có bản app nào đang chạy: vẫn mở");
    }
    found
}

/// Tên tiến trình (chữ thường) là app này: trùng tên exe đang chạy, hoặc bản đổi tên như "fomeg-windows-app (1).exe". Không tính máy chủ MCP.
fn is_app(name: &str, exe: &str) -> bool {
    name == exe || (name.starts_with("fomeg-windows-app") && !name.starts_with("fomeg-windows-app-mcp"))
}

/// Event "hiện cửa sổ". Người dùng của phiên này được báo tín hiệu (0x2 = EVENT_MODIFY_STATE) dù app đang là phiên Admin: tín hiệu
/// chỉ đưa cửa sổ lên trước.
fn show_event() -> Option<HANDLE> {
    let name = event_name();
    let sd = SecurityDescriptor::new("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)(A;;0x2;;;IU)S:(ML;;NW;;;ME)").ok()?;
    let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0 .0, bInheritHandle: false.into() };
    unsafe { CreateEventW(Some(&sa), false, false, PCWSTR(name.as_ptr())) }.ok()
}

/// Luồng chờ tín hiệu "hiện cửa sổ" từ bản được mở sau (chỉ ngủ trong WaitForSingleObject, không tốn CPU).
pub fn listen(app: AppHandle) {
    let h = SHOW_EVENT.load(Ordering::Relaxed);
    if h == 0 {
        return;
    }
    let _ = std::thread::Builder::new().name("instance-show".into()).stack_size(64 * 1024).spawn(move || {
        while unsafe { WaitForSingleObject(HANDLE(h as *mut std::ffi::c_void), INFINITE) } == WAIT_OBJECT_0 {
            // luôn trên luồng cửa sổ: trạng thái ẩn / hiện chỉ một luồng đổi
            let a = app.clone();
            let _ = app.run_on_main_thread(move || show(&a));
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
