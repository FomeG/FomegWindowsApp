// Nhớ cỡ, vị trí và trạng thái phóng to của cửa sổ chính (`<data_dir>\window.json`), dùng GetWindowPlacement / SetWindowPlacement:
// cỡ bình thường được giữ riêng cả khi cửa sổ đang phóng to hay thu nhỏ.
// - Ghi 1 giây sau lần kéo / đổi cỡ cuối cùng, trên luồng riêng, chỉ khi có thay đổi: tắt máy lúc cửa sổ đang mở cũng không mất.
// - Đặt lại khi cửa sổ còn ẩn, rồi đưa vào trong vùng làm việc của màn hình đang có (rút màn hình phụ, đổi độ phân giải).
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, GetWindowRect, SetWindowPlacement, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOWMAXIMIZED, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
};

use crate::core::util;

#[derive(Serialize, Deserialize, Default, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
struct Place {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    max: bool,
}

static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Lần hiện đầu tiên phải phóng to.
static MAXIMIZE: AtomicBool = AtomicBool::new(false);
static SAVED: Mutex<Option<Place>> = Mutex::new(None);
/// Lần đổi gần nhất chưa ghi; Some = đang có luồng chờ ghi.
static CHANGED: Mutex<Option<Instant>> = Mutex::new(None);
const QUIET: Duration = Duration::from_secs(1);
/// Viền vô hình quanh cửa sổ Windows 10 / 11: cửa sổ dán sát mép màn hình có toạ độ lấn ra ngoài chừng này.
const BORDER: i32 = 16;

fn path() -> Option<PathBuf> {
    util::data_dir().map(|d| d.join("window.json"))
}

fn hwnd() -> HWND {
    HWND(WINDOW.load(Ordering::Relaxed) as *mut std::ffi::c_void)
}

/// Gọi một lần trong `setup`, khi cửa sổ chưa hiện.
pub fn restore(window: HWND) {
    WINDOW.store(window.0 as isize, Ordering::Relaxed);
    let Some(p) = path().and_then(|p| util::read_json::<Option<Place>>(&p).ok()).flatten() else { return };
    // tệp bị sửa tay: số vô lý thì mở như lần đầu
    if !(200..=30_000).contains(&p.w) || !(200..=30_000).contains(&p.h) || !(-60_000..=60_000).contains(&p.x) || !(-60_000..=60_000).contains(&p.y) {
        return;
    }
    let wp = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        showCmd: SW_HIDE.0 as u32,
        rcNormalPosition: RECT { left: p.x, top: p.y, right: p.x + p.w, bottom: p.y + p.h },
        ..Default::default()
    };
    unsafe {
        // hai lần: chuyển sang màn hình có tỉ lệ khác thì lần đầu cửa sổ còn bị phóng / thu theo tỉ lệ
        let _ = SetWindowPlacement(window, &wp);
        let _ = SetWindowPlacement(window, &wp);
        let mut r = RECT::default();
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetWindowRect(window, &mut r).is_ok() && GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            let f = fit(r, mi.rcWork);
            if f != r {
                let _ = SetWindowPos(window, None, f.left, f.top, f.right - f.left, f.bottom - f.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
    }
    MAXIMIZE.store(p.max, Ordering::Relaxed);
    if let Ok(mut s) = SAVED.lock() {
        *s = Some(p);
    }
}

/// true đúng một lần: lần trước cửa sổ đang phóng to.
pub fn take_maximize() -> bool {
    MAXIMIZE.swap(false, Ordering::Relaxed)
}

/// Thu và dời `r` cho nằm gọn trong vùng làm việc `work`.
fn fit(r: RECT, work: RECT) -> RECT {
    let w = (r.right - r.left).min(work.right - work.left + 2 * BORDER);
    let h = (r.bottom - r.top).min(work.bottom - work.top + BORDER);
    let x = r.left.min(work.right + BORDER - w).max(work.left - BORDER);
    // cạnh trên không có viền vô hình: thanh tiêu đề phải thấy được để còn kéo cửa sổ
    let y = r.top.min(work.bottom + BORDER - h).max(work.top);
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

/// Cửa sổ vừa dời hoặc đổi cỡ. Gọi rất dày khi đang kéo nên chỉ ghi lại thời điểm.
pub fn changed() {
    let Ok(mut c) = CHANGED.lock() else { return };
    if c.replace(Instant::now()).is_some() {
        return;
    }
    drop(c);
    let _ = std::thread::Builder::new().name("window-place".into()).spawn(|| {
        loop {
            std::thread::sleep(QUIET);
            let Ok(mut c) = CHANGED.lock() else { return };
            if c.is_none_or(|t| t.elapsed() >= QUIET) {
                *c = None;
                break;
            }
        }
        save();
    });
}

fn save() {
    let mut wp = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    if unsafe { GetWindowPlacement(hwnd(), &mut wp) }.is_err() {
        return;
    }
    let r = wp.rcNormalPosition;
    let max = wp.showCmd == SW_SHOWMAXIMIZED.0 as u32 || wp.flags.contains(WPF_RESTORETOMAXIMIZED);
    let now = Place { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top, max };
    let Ok(mut saved) = SAVED.lock() else { return };
    if *saved == Some(now) {
        return;
    }
    if let (Some(p), Ok(b)) = (path(), serde_json::to_vec(&now)) {
        if util::write_atomic(&p, &b).is_ok() {
            *saved = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rc(left: i32, top: i32, w: i32, h: i32) -> RECT {
        RECT { left, top, right: left + w, bottom: top + h }
    }

    #[test]
    fn fit_keeps_the_window_on_the_screen() {
        let work = rc(0, 0, 1366, 728);
        assert_eq!(fit(rc(100, 50, 1000, 600), work), rc(100, 50, 1000, 600), "nằm gọn thì giữ nguyên");
        assert_eq!(fit(rc(-7, 0, 690, 735), work), rc(-7, 0, 690, 735), "dán sát mép trái");
        assert_eq!(fit(rc(3000, 200, 1000, 600), work), rc(382, 144, 1000, 600), "màn hình phụ đã rút");
        assert_eq!(fit(rc(-900, -400, 1000, 600), work), rc(-16, 0, 1000, 600), "thanh tiêu đề luôn thấy được");
        assert_eq!(fit(rc(20, 20, 2000, 1300), work), rc(-16, 0, 1398, 744), "to hơn màn hình");
        // màn hình phụ nằm bên trái màn hình chính
        assert_eq!(fit(rc(-1900, 100, 1200, 800), rc(-1920, 0, 1920, 1040)), rc(-1900, 100, 1200, 800));
    }
}
