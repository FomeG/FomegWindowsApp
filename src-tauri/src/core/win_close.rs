//! Yêu cầu chương trình tự đóng (WM_CLOSE, như bấm nút X) trước khi kết thúc, để nó kịp hỏi lưu tệp.
use std::collections::HashSet;

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowLongPtrW, GetWindowTextLengthW, IsHungAppWindow, PostMessageW, GWL_STYLE,
    WM_CLOSE, WS_DISABLED,
};

use super::procs::{is_cloaked, main_window_pid};

/// Cửa sổ không phải của riêng tiến trình đứng tên nó: console (đóng là đóng mọi chương trình trong đó) và khung của
/// ứng dụng Store (một ApplicationFrameHost giữ khung của mọi ứng dụng).
const SHARED: [&str; 3] = ["ConsoleWindowClass", "PseudoConsoleWindow", "ApplicationFrameWindow"];

struct Scan<'a> {
    pids: &'a HashSet<u32>,
    windows: Vec<(HWND, u32)>,
    /// tiến trình đang treo hoặc có cửa sổ dùng chung: kết thúc ngay như trước
    skip: HashSet<u32>,
}

/// Gửi yêu cầu đóng tới các cửa sổ chính của `pids` (trừ `shell` = Explorer giữ màn hình nền: đóng cửa sổ của nó là mở
/// hộp thoại tắt máy). Trả về các tiến trình có cửa sổ để chờ. Cửa sổ đang bị hộp thoại của chính nó chặn thì không gửi,
/// nhưng vẫn tính là phải chờ.
pub fn ask(pids: &HashSet<u32>, shell: Option<u32>) -> HashSet<u32> {
    let mut scan = Scan { pids, windows: Vec::new(), skip: shell.into_iter().collect() };
    // EnumWindows gọi đồng bộ nên con trỏ tới `scan` còn hiệu lực trong callback.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut scan as isize)) };
    let mut asked = HashSet::new();
    for (hwnd, pid) in scan.windows {
        if scan.skip.contains(&pid) {
            continue;
        }
        asked.insert(pid);
        if unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } & WS_DISABLED.0 as isize == 0 {
            let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
    }
    asked
}

unsafe extern "system" fn collect(hwnd: HWND, state: LPARAM) -> BOOL {
    // Tham số trỏ tới Scan do lời gọi EnumWindows đang mượn độc quyền.
    let scan = unsafe { &mut *(state.0 as *mut Scan) };
    let Some(pid) = main_window_pid(hwnd).filter(|pid| scan.pids.contains(pid)) else {
        return BOOL(1);
    };
    // Độ dài chú thích đọc từ bộ nhớ của Windows, không hỏi luồng của chương trình.
    if unsafe { GetWindowTextLengthW(hwnd) } == 0 || is_cloaked(hwnd) {
        return BOOL(1);
    }
    let mut name = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut name) }.max(0) as usize;
    let class = String::from_utf16_lossy(&name[..len.min(name.len())]);
    if SHARED.contains(&class.as_str()) || unsafe { IsHungAppWindow(hwnd) }.as_bool() {
        scan.skip.insert(pid);
    } else {
        scan.windows.push((hwnd, pid));
    }
    BOOL(1)
}
