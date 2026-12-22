//! Câu hỏi do Windows vẽ, chỉ dùng khi app đang là phiên Admin (core/elevate.rs).
//!
//! Trang giao diện là một trình duyệt chạy quyền thường, còn lệnh của nó chạy bằng quyền Admin. Vì vậy vài việc không lấy lại được hoặc
//! ghi vào phần chung của cả máy phải được đồng ý ở một hộp thoại mà trang không vẽ và không bấm hộ được: xoá vĩnh viễn, đổi biến hệ
//! thống, gỡ gói của tài khoản khác, bật lại mục của cả máy từ bản sao cũ nằm trong registry của tài khoản. Chữ trong câu hỏi do Rust ghép
//! từ dữ liệu vừa đọc lại, không lấy chữ của trang. Tắt mục khởi động, dừng dịch vụ… thì không hỏi (làm ngược lại được).
//!
//! App chạy quyền thường: không hỏi gì ở đây (trang đã hỏi, và Windows tự chặn việc cần quyền Admin).
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows::core::{s, w, BOOL, HRESULT, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Controls::{TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TASKDIALOG_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION, TDF_POSITION_RELATIVE_TO_WINDOW, TDF_SIZE_TO_CONTENT, TD_WARNING_ICON};
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow, IsWindowVisible, MessageBoxW, IDCANCEL, IDOK, MB_DEFBUTTON2, MB_ICONWARNING, MB_OKCANCEL};

use super::util::{ellipsis, wide};
use crate::tr;

/// Kể tên nhiều nhất chừng này mục, còn lại ghi "và N mục nữa".
const MAX_LINES: usize = 10;
/// Một dòng (đường dẫn, giá trị biến) dài hơn thì cắt.
const MAX_CHARS: usize = 200;

static OWNER: AtomicIsize = AtomicIsize::new(0);
static OPEN: AtomicBool = AtomicBool::new(false);

/// Cửa sổ chính: hộp thoại nằm trên nó. Gọi một lần khi cửa sổ vừa tạo.
pub fn set_owner(h: HWND) {
    OWNER.store(h.0 as isize, Ordering::Relaxed);
}

pub struct Question {
    /// câu hỏi, chữ lớn
    pub title: String,
    pub body: String,
    /// chữ trên nút đồng ý
    pub ok: String,
}

/// Các mục sắp bị đụng tới, mỗi mục một dòng.
pub fn lines(items: &[String]) -> String {
    let mut v: Vec<String> = items.iter().take(MAX_LINES).map(|s| ellipsis(s, MAX_CHARS).into_owned()).collect();
    if items.len() > MAX_LINES {
        v.push(tr!("ask.more", n = items.len() - MAX_LINES));
    }
    v.join("\n")
}

/// Dung lượng để đọc: "1,2 GB" (như format.js::fmtBytes).
fn size(b: u64) -> String {
    let (mut v, mut i) = (b as f64, 0);
    while v >= 1023.5 && i < 4 {
        v /= 1024.0;
        i += 1;
    }
    let digits = usize::from(i > 0 && v < 100.0);
    let s = format!("{v:.digits$}");
    let s = s.strip_suffix(".0").unwrap_or(&s).to_owned();
    format!("{} {}", if super::i18n::is_en() { s } else { s.replace('.', ",") }, ["B", "KB", "MB", "GB", "TB"][i])
}

/// Hỏi trước khi xoá hẳn. `items`: đường dẫn và dung lượng (nếu biết); `notes`: lời nhắc riêng của các mục này (đồng bộ đám mây…).
pub fn delete(items: &[(String, Option<u64>)], notes: &[String]) -> Result<(), String> {
    if items.is_empty() {
        return Ok(());
    }
    confirm(|| {
        let rows: Vec<String> = items.iter().map(|(p, b)| b.map_or_else(|| p.clone(), |b| format!("{} ({})", ellipsis(p, MAX_CHARS - 20), size(b)))).collect();
        let mut body = format!("{}\n\n{}", lines(&rows), tr!("ask.delete.note"));
        for n in notes {
            body.push_str(&format!("\n\n{n}"));
        }
        Question { title: if items.len() == 1 { tr!("ask.delete.one") } else { tr!("ask.delete.many", n = items.len()) }, body, ok: tr!("ask.delete.ok") }
    })
}

/// Ok = được làm: người dùng bấm nút đồng ý, hoặc app không ở phiên Admin nên không phải hỏi. Chờ tới khi có câu trả lời: gọi trên
/// luồng nền. `q` chỉ được dựng khi thật sự hỏi.
pub fn confirm(q: impl FnOnce() -> Question) -> Result<(), String> {
    if cfg!(test) || !super::elevate::is_session() {
        return Ok(());
    }
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            OPEN.store(false, Ordering::Release);
        }
    }
    if OPEN.swap(true, Ordering::Acquire) {
        return Err(tr!("ask.err.busy"));
    }
    let _done = Done;
    let owner = OWNER.load(Ordering::Relaxed);
    // hỏi Windows, không tin cờ do trang báo: không ai nhìn thấy cửa sổ thì không có gì để đồng ý
    let h = HWND(owner as *mut _);
    if !unsafe { IsWindow(Some(h)).as_bool() && IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() } {
        return Err(tr!("ask.err.hidden"));
    }
    let q = q();
    // luồng riêng: hộp thoại tự bơm thông điệp, luồng cửa sổ vẫn nhận số liệu trong lúc chờ
    let yes = std::thread::Builder::new().name("ask".into()).spawn(move || show(owner, &q)).ok().and_then(|t| t.join().ok()).unwrap_or(false);
    if yes { Ok(()) } else { Err(tr!("ask.err.declined")) }
}

type TaskDialogIndirect = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut BOOL) -> HRESULT;

fn show(owner: isize, q: &Question) -> bool {
    let h = HWND(owner as *mut _);
    let (caption, title, body) = (wide("Vietnamese’s Ultimate W App"), wide(&q.title), wide(&q.body));
    // nút Huỷ tự đặt chữ: nút có sẵn viết theo ngôn ngữ của Windows, không theo ngôn ngữ của app
    let (ok, cancel) = (wide(&q.ok), wide(&tr!("ask.cancel")));
    // Nạp lúc chạy: hàm này chỉ có trong Common Controls v6 mà manifest của exe khai báo; tệp test không có manifest đó, liên kết sẵn thì
    // không mở được.
    let f = unsafe { LoadLibraryW(w!("comctl32.dll")).ok().and_then(|m| GetProcAddress(m, s!("TaskDialogIndirect"))) };
    if let Some(f) = f {
        let f: TaskDialogIndirect = unsafe { std::mem::transmute(f) };
        let buttons = [(IDOK, &ok), (IDCANCEL, &cancel)].map(|(id, s)| TASKDIALOG_BUTTON { nButtonID: id.0, pszButtonText: PCWSTR(s.as_ptr()) });
        let c = TASKDIALOGCONFIG {
            cbSize: std::mem::size_of::<TASKDIALOGCONFIG>() as u32,
            hwndParent: h,
            hInstance: HINSTANCE::default(),
            dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW | TDF_SIZE_TO_CONTENT,
            pszWindowTitle: PCWSTR(caption.as_ptr()),
            Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: TD_WARNING_ICON },
            pszMainInstruction: PCWSTR(title.as_ptr()),
            pszContent: PCWSTR(body.as_ptr()),
            cButtons: buttons.len() as u32,
            pButtons: buttons.as_ptr(),
            nDefaultButton: IDCANCEL.0,
            ..Default::default()
        };
        let mut hit = 0;
        if unsafe { f(&c, &mut hit, std::ptr::null_mut(), std::ptr::null_mut()) }.is_ok() {
            return hit == IDOK.0;
        }
    }
    let text = wide(&format!("{}\n\n{}", q.title, q.body));
    unsafe { MessageBoxW(Some(h), PCWSTR(text.as_ptr()), PCWSTR(caption.as_ptr()), MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONWARNING) == IDOK }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_list_is_cut_and_says_how_many_are_left() {
        let v: Vec<String> = (1..=13).map(|i| format!(r"C:\a\{i}")).collect();
        let s = lines(&v);
        assert_eq!(s.lines().count(), MAX_LINES + 1);
        assert!(s.ends_with(&tr!("ask.more", n = 3)), "{s}");
        assert_eq!(lines(&v[..2]), "C:\\a\\1\nC:\\a\\2");
        assert!(lines(&["x".repeat(900)]).chars().count() <= MAX_CHARS + 1);
    }

    #[test]
    fn sizes_read_like_the_page() {
        assert_eq!([0, 900, 1536, 5 << 30, 130 << 20].map(size), ["0 B", "900 B", "1,5 KB", "5 GB", "130 MB"]);
        crate::core::i18n::set("en");
        assert_eq!(size(1536), "1.5 KB");
    }
}
