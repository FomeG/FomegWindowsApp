// App mở bằng quyền thường; việc cần quyền Admin thì người dùng bấm "Mở lại bằng quyền Admin": Windows hỏi UAC, bản mới mở với quyền
// Admin ở đúng trang đang xem, bản cũ thoát.
//
// Phiên Admin (`is_session`) là ngoại lệ ngắn: tiêu đề cửa sổ ghi rõ, không có icon khay nên đóng là thoát hẳn (tray.rs), và không
// bao giờ là bản tự chạy cùng Windows. Máy tắt hẳn UAC (hoặc tài khoản Administrator dựng sẵn) thì mọi chương trình đều có quyền Admin,
// không có gì để tách: app chạy như bản thường.
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use super::{folders, util};
use crate::tr;

/// Trang mở đầu tiên của bản được mở lại (`--page=services`).
const PAGE_ARG: &str = "--page=";
/// PID của bản cũ đang thoát: chờ nó xong rồi mới tạo cửa sổ (hai bản dùng chung một hồ sơ WebView2).
const AFTER_ARG: &str = "--after=";
const WAIT_LIMIT: Duration = Duration::from_secs(8);

/// App đang chạy bằng quyền Admin do người dùng đồng ý ở hộp UAC.
pub fn is_session() -> bool {
    static FULL: LazyLock<bool> = LazyLock::new(|| super::proc_actions::own_elevation_type() == Some(2)); // TokenElevationTypeFull
    *FULL
}

/// Tên trang hợp lệ: chữ thường, ngắn. Giao diện còn đối chiếu với danh sách trang của nó.
fn page_name(s: &str) -> Option<String> {
    (!s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_lowercase())).then(|| s.to_owned())
}

fn arg(prefix: &str) -> Option<String> {
    std::env::args().skip(1).find_map(|a| a.strip_prefix(prefix).map(str::to_owned))
}

/// Trang cần mở của bản được mở lại; None khi mở bình thường.
pub fn start_page() -> Option<String> {
    arg(PAGE_ARG).as_deref().and_then(page_name)
}

/// Mở bản có quyền Admin (hộp UAC). Ok(false) = người dùng chọn Không, Err = không mở được; cả hai thì bản này chạy tiếp.
#[allow(clippy::disallowed_methods)]
pub fn relaunch(page: &str) -> Result<bool, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = util::wide(&exe.to_string_lossy());
    let mut args = format!("{AFTER_ARG}{}", std::process::id());
    if let Some(p) = page_name(page) {
        args.push_str(&format!(" {PAGE_ARG}{p}"));
    }
    let args = util::wide(&args);
    let dir = util::wide(&util::system_dir().to_string_lossy());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        lpDirectory: PCWSTR(dir.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // bản mới phải thấy không còn bản nào giữ "một bản duy nhất"; mở không được thì bản này giữ lại
    crate::tray::release();
    let Err(e) = (unsafe { ShellExecuteExW(&mut info) }) else { return Ok(true) };
    crate::tray::reacquire();
    if e.code() == ERROR_CANCELLED.to_hresult() {
        return Ok(false);
    }
    Err(tr!("app.err.relaunch_admin", e = util::win_err(&e)))
}

/// Mở lại app với đúng quyền đang có (webview đã hỏng, webview_guard.rs). Bên gọi thoát app khi được Ok.
#[allow(clippy::disallowed_methods)]
pub fn reopen() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    crate::tray::release();
    let r = std::process::Command::new(exe).arg(format!("{AFTER_ARG}{}", std::process::id())).spawn();
    if r.is_err() {
        crate::tray::reacquire();
    }
    r.map(|_| ()).map_err(|e| e.to_string())
}

/// Gọi đầu `run()`: bản này được mở lại thay cho bản cũ thì chờ bản cũ và trình duyệt WebView2 của nó thoát (tối đa 8 s).
pub fn wait_for_previous() {
    let Some(pid) = arg(AFTER_ARG).and_then(|s| s.parse::<u32>().ok()).filter(|&p| p > 4 && p != std::process::id()) else { return };
    let until = Instant::now() + WAIT_LIMIT;
    // lấy danh sách con trước khi bản cũ thoát
    let mut wait: Vec<HANDLE> = Vec::new();
    let browsers = util::process_tree().into_iter().filter(|(_, parent, name)| *parent == pid && name.eq_ignore_ascii_case("msedgewebview2.exe"));
    for p in std::iter::once(pid).chain(browsers.map(|(p, ..)| p)) {
        if let Ok(h) = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, p) } {
            wait.push(h);
        }
    }
    for h in wait {
        let left = until.saturating_duration_since(Instant::now()).as_millis() as u32;
        unsafe {
            WaitForSingleObject(h, left);
            let _ = CloseHandle(h);
        }
    }
}

// ---------------------------------------------------------------------------
// Exe có nằm ở nơi chỉ Admin sửa được không

/// `path` nằm hẳn BÊN TRONG `root` (so từng thành phần, không phân biệt hoa thường): `C:\Program Files Evil\x.exe` không
/// thuộc `C:\Program Files`, chính `root` cũng không. Có `.` / `..` thì không nhận.
fn inside(path: &Path, root: &Path) -> bool {
    let parts = |p: &Path| -> Option<Vec<String>> {
        p.components()
            .map(|c| match c {
                Component::ParentDir | Component::CurDir => None,
                c => Some(c.as_os_str().to_string_lossy().to_lowercase()),
            })
            .collect()
    };
    if !root.is_absolute() || !root.components().any(|c| matches!(c, Component::Normal(_))) {
        return false;
    }
    match (parts(path), parts(root)) {
        (Some(p), Some(r)) => p.len() > r.len() && p[..r.len()] == r[..],
        _ => false,
    }
}

/// Program Files thật (known folder, không đọc biến môi trường mà tài khoản sửa được): 64-bit và (x86).
fn program_files() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    let found = [&FOLDERID_ProgramFiles, &FOLDERID_ProgramFilesX86].map(|id| folders::known_folder(id).filter(|s| !s.is_empty()));
    for p in found.into_iter().flatten().map(PathBuf::from) {
        if !v.contains(&p) {
            v.push(p);
        }
    }
    v
}

/// Đường dẫn thật của exe (bỏ tiền tố `\\?\`); None khi không đọc được hoặc là đường dẫn mạng.
fn canonical(exe: &Path) -> Option<String> {
    let c = std::fs::canonicalize(exe).ok()?;
    let s = c.to_str()?;
    let s = s.strip_prefix(r"\\?\").unwrap_or(s);
    (!s.starts_with(r"UNC\") && !s.starts_with(r"\\")).then(|| s.to_owned())
}

/// Exe chỉ Admin thay được: đường dẫn tuyệt đối, cục bộ, là đường dẫn thật (junction / symlink / subst / ổ mạng ánh xạ làm đường
/// dẫn thật khác đi) và nằm trong Program Files.
fn admin_only(exe: &Path) -> bool {
    let s = exe.to_string_lossy();
    // đường dẫn mạng / tương đối: từ chối trước mọi lời gọi hệ thống (không chạm mạng)
    if s.starts_with(r"\\") || s.starts_with("//") || !exe.is_absolute() || !exe.is_file() {
        return false;
    }
    let Some(real) = canonical(exe) else { return false };
    if real.to_lowercase() != s.to_lowercase() {
        return false;
    }
    let real = Path::new(&real);
    program_files().iter().any(|root| inside(real, root))
}

/// Exe của app nằm trong Program Files. Nếu không, chương trình khác có thể đã thay tệp trước khi người dùng cho nó quyền Admin:
/// giao diện nhắc điều đó trước khi mở lại. Bản dev luôn coi như được (người phát triển tự build).
pub fn exe_protected() -> bool {
    static OK: LazyLock<bool> = LazyLock::new(|| cfg!(debug_assertions) || std::env::current_exe().is_ok_and(|p| admin_only(&p)));
    *OK
}

/// WebView2 cài cho cả máy (Windows 11 và Edge luôn có): tệp của nó chỉ Admin thay được. Chỉ có bản cài riêng cho tài khoản thì chương
/// trình khác có thể đã thay tệp, mà cửa sổ quyền Admin lại nạp chúng: giao diện nhắc trước khi mở lại.
pub fn webview_shared() -> bool {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY};
    const KEY: &str = r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    let k = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(KEY, KEY_READ | KEY_WOW64_32KEY);
    k.and_then(|k| k.get_value::<String, _>("pv")).is_ok_and(|v| installed_version(&v))
}

/// `pv` là số phiên bản thật (gỡ rồi thì để trống hoặc 0.0.0.0).
fn installed_version(v: &str) -> bool {
    v.split('.').any(|p| p.trim().parse::<u32>().is_ok_and(|n| n > 0))
}

/// App đang chạy bằng tài khoản khác với chủ của Explorer (UAC nhập mật khẩu của một Admin khác). Không đọc được thì coi
/// như cùng tài khoản (shell khác Explorer / chưa có Explorer).
pub fn shell_user_differs() -> bool {
    differing_sids().is_some()
}

/// (SID của app, SID của chủ Explorer) khi hai tài khoản khác nhau.
fn differing_sids() -> Option<(String, String)> {
    let shell = util::process_user_sid(super::proc_actions::shell_pid()?)?;
    let me = util::current_user_sid().ok()?;
    (!shell.eq_ignore_ascii_case(&me)).then_some((me, shell))
}

/// Hai tài khoản khi app chạy bằng tài khoản khác với người đang đăng nhập: giao diện báo dữ liệu đang hiện là của ai.
#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct OtherUser {
    /// tài khoản app đang chạy: mục khởi động, biến người dùng, ứng dụng, thư mục dọn dẹp là của tài khoản này
    pub running: String,
    /// tài khoản đang đăng nhập Windows
    pub signed_in: String,
}

/// Tra tên tài khoản có thể hỏi máy chủ miền: gọi trên luồng nền.
pub fn other_user() -> Option<OtherUser> {
    differing_sids().map(|(me, shell)| OtherUser { running: util::sid_account(&me), signed_in: util::sid_account(&shell) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Program Files\Vietnamese’s Ultimate W App\fomeg-windows-app.exe";

    #[test]
    fn account_names_come_from_the_sid() {
        assert_eq!(util::sid_account("không phải SID"), "không phải SID");
        assert_eq!(util::sid_account("S-1-5-21-1-2-3-4"), "S-1-5-21-1-2-3-4", "tài khoản đã xoá: còn mỗi SID");
        let me = util::current_user_sid().unwrap();
        assert_ne!(util::sid_account(&me), me);
    }

    #[test]
    fn removed_webview_is_not_installed() {
        assert!(installed_version("131.0.2903.112") && !installed_version("0.0.0.0") && !installed_version(""));
    }

    #[test]
    fn page_names_are_short_lowercase_words() {
        assert_eq!(page_name("services").as_deref(), Some("services"));
        for bad in ["", "Services", "a b", "../x", "abcdefghijklmnopqrstuvwxyz", "x\" --y"] {
            assert_eq!(page_name(bad), None, "{bad}");
        }
    }

    #[test]
    fn inside_compares_whole_path_components() {
        let pf = Path::new(r"C:\Program Files");
        assert!(inside(Path::new(EXE), pf));
        assert!(inside(Path::new(r"c:\PROGRAM FILES\app\a.exe"), Path::new(r"C:\Program Files\")));
        assert!(inside(Path::new(r"C:\Program Files (x86)\App\a.exe"), Path::new(r"C:\Program Files (x86)")));
        assert!(!inside(Path::new(r"C:\Program Files Evil\x.exe"), pf));
        assert!(!inside(Path::new(r"C:\Program Files (x86)\App\a.exe"), pf));
        assert!(!inside(Path::new(r"C:\Program Files"), pf), "chính thư mục gốc không tính");
        assert!(!inside(Path::new(r"D:\Program Files\x.exe"), pf));
        assert!(!inside(Path::new(r"C:\Program Files\..\Users\x.exe"), pf));
        assert!(!inside(Path::new(r"\\server\share\Program Files\x.exe"), pf));
        assert!(!inside(Path::new(r"C:\Users\x.exe"), Path::new(r"C:\")), "gốc ổ không phải Program Files");
        assert!(!inside(Path::new(r"x\a.exe"), Path::new("x")), "gốc tương đối");
    }

    #[test]
    fn program_files_is_the_known_folder() {
        let roots = program_files();
        assert!(!roots.is_empty());
        for r in &roots {
            assert!(r.is_absolute(), "{r:?}");
            assert!(inside(&r.join("App").join("fomeg-windows-app.exe"), r));
        }
    }

    #[test]
    fn admin_only_refuses_user_and_odd_paths() {
        let tmp = std::env::temp_dir().join(format!("fomeg-elevate-{}.exe", std::process::id()));
        std::fs::write(&tmp, b"x").unwrap();
        let user_file = admin_only(&tmp);
        let _ = std::fs::remove_file(&tmp);
        assert!(!user_file, "tệp trong thư mục Temp của người dùng");
        assert!(!admin_only(&tmp), "tệp không còn");
        assert!(!admin_only(Path::new(r"\\server\share\x.exe")));
        assert!(!admin_only(Path::new("//server/share/x.exe")));
        assert!(!admin_only(Path::new("x.exe")));
        // exe của test nằm trong target\ – không phải Program Files
        assert!(!admin_only(&std::env::current_exe().unwrap()));
    }
}
