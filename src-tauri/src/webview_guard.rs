//! Tiến trình WebView2 của cửa sổ chính chết giữa chừng (hết bộ nhớ, lỗi, bị kết thúc từ ngoài). Phần Rust vẫn chạy nhưng cửa sổ chỉ còn
//! trang lỗi hoặc trắng: tiến trình vẽ chết thì tải lại trang; cả trình duyệt chết thì webview không dùng lại được, phải mở lại app.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2_13, COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
};
use windows::core::Interface;
use webview2_com::ProcessFailedEventHandler;

use crate::core::{elevate, jobs, util::{lock, log_line}};

/// Tải lại mà chết tiếp trong khoảng này thì thôi, để người dùng thấy trang lỗi (có nút tải lại) thay vì lặp mãi.
const RELOAD_GAP: Duration = Duration::from_secs(10);
/// App chạy chưa đủ lâu mà trình duyệt đã chết: mở lại có thể thành vòng lặp.
const MIN_UPTIME: Duration = Duration::from_secs(60);

static LAST_RELOAD: Mutex<Option<Instant>> = Mutex::new(None);
/// Trình duyệt chết khi cửa sổ đang ở khay: đợi tới lúc người dùng mở cửa sổ mới mở lại app.
static DEAD: AtomicBool = AtomicBool::new(false);

/// Được làm lần này không (`gap` kể từ lần trước); được thì ghi lại giờ.
fn allow(last: &mut Option<Instant>, now: Instant, gap: Duration) -> bool {
    let ok = last.is_none_or(|t| now.saturating_duration_since(t) >= gap);
    if ok {
        *last = Some(now);
    }
    ok
}

/// Gọi một lần, khi cửa sổ chính đã tạo xong.
pub fn watch(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return };
    let (a, started) = (app.clone(), Instant::now());
    let _ = w.with_webview(move |v| unsafe {
        let Ok(core) = v.controller().CoreWebView2() else { return };
        if elevate::is_session() && !in_private(&core) {
            log_line("[WebView2] Cửa sổ quyền Admin không chạy được ở chế độ riêng tư (WebView2 trên máy quá cũ?)");
        }
        let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            if let Some(args) = args {
                args.ProcessFailedKind(&mut kind)?;
                on_failed(&a, kind, started);
            }
            Ok(())
        }));
        let mut token = 0i64;
        let _ = core.add_ProcessFailed(&handler, &mut token);
    });
}

unsafe fn in_private(core: &ICoreWebView2) -> bool {
    let mut on = windows::core::BOOL::default();
    let read = core.cast::<ICoreWebView2_13>().and_then(|c| c.Profile()).and_then(|p| p.IsInPrivateModeEnabled(&mut on));
    read.is_ok() && on.as_bool()
}

fn on_failed(app: &AppHandle, kind: COREWEBVIEW2_PROCESS_FAILED_KIND, started: Instant) {
    if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
        let again = allow(&mut lock(&LAST_RELOAD), Instant::now(), RELOAD_GAP);
        log_line(if again { "[WebView2] Tiến trình vẽ giao diện đã thoát, tải lại trang" } else { "[WebView2] Tiến trình vẽ giao diện lại thoát, không tải lại nữa" });
        if again {
            // không gọi ngược vào WebView2 ngay trong sự kiện của nó
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                let _ = app.get_webview_window("main").map(|w| w.reload());
            });
        }
    } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
        if started.elapsed() < MIN_UPTIME {
            log_line("[WebView2] Trình duyệt của app đã thoát ngay sau khi mở, không tự mở lại");
            return;
        }
        log_line("[WebView2] Trình duyệt của app đã thoát, cần mở lại app");
        DEAD.store(true, Ordering::Relaxed);
        if !crate::tray::in_tray() {
            reopen_if_dead(app);
        }
    }
    // các tiến trình phụ (GPU, mạng…) WebView2 tự dựng lại
}

/// Cửa sổ sắp hiện mà webview đã chết: mở lại app. true = đang mở lại, đừng hiện cửa sổ này.
pub fn reopen_if_dead(app: &AppHandle) -> bool {
    if !DEAD.swap(false, Ordering::Relaxed) {
        return false;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        // việc đang xoá / dọn / gỡ dở làm cho xong đã
        while jobs::would_cut() {
            std::thread::sleep(Duration::from_millis(500));
        }
        match elevate::reopen() {
            Ok(()) => app.exit(0),
            Err(e) => {
                log_line(&format!("[WebView2] Không mở lại được app: {e}"));
                DEAD.store(true, Ordering::Relaxed); // lần mở cửa sổ sau thử lại
            }
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_keeps_dying_is_not_reloaded_forever() {
        let t = Instant::now();
        let mut last = None;
        assert!(allow(&mut last, t, RELOAD_GAP));
        assert!(!allow(&mut last, t + Duration::from_secs(3), RELOAD_GAP));
        assert!(allow(&mut last, t + Duration::from_secs(11), RELOAD_GAP));
        assert!(!allow(&mut last, t + Duration::from_secs(12), RELOAD_GAP));
    }
}
