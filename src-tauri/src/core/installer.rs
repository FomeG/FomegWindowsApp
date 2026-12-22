// Chạy bộ cài của bản mới (update.rs đã tải và kiểm chữ ký, dữ liệu đang ở trong bộ nhớ).
//
// Bộ cài phải ghi ra đĩa mới chạy được, mà thư mục tạm thì chương trình nào của người dùng cũng sửa được. Nên từ lúc ghi xong tới lúc
// bộ cài tự mở tệp của nó, app giữ tệp mở và không cho ghi / xoá / đổi tên, đọc lại đúng từng byte rồi mới chạy: thứ Windows hỏi quyền
// chính là thứ đã kiểm chữ ký. Bộ cài chạy được rồi app mới thoát; không chạy được (người dùng chọn Không, phần mềm bảo vệ chặn) thì
// app vẫn mở và báo lỗi.
use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind, Read, Result as IoResult, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::IntoRawHandle;
use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForInputIdle, WaitForSingleObject};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use super::util;
use crate::tr;

const DIR_PREFIX: &str = "fomeg-update-";
const FILE: &str = "fomeg-windows-app-setup.exe";
/// Bộ cài NSIS của Tauri: chỉ hiện thanh tiến trình, chế độ cập nhật, xong thì mở lại app (quyền thường). Không truyền tham số dòng lệnh
/// của bản đang chạy: app phải hiện cửa sổ khi mở lại, kể cả khi bản này do Windows tự mở lúc đăng nhập.
const ARGS: [&str; 3] = ["/P", "/UPDATE", "/R"];

/// Bộ cài trên đĩa; còn giữ `_lock` thì không ai ghi, xoá hay đổi tên được nó (và mọi thư mục cha).
#[derive(Debug)]
struct Held {
    path: PathBuf,
    _lock: File,
}

/// Ghi vào thư mục MỚI `dir` rồi khoá lại.
fn hold(dir: &Path, bytes: &[u8]) -> IoResult<Held> {
    std::fs::create_dir(dir)?; // có sẵn thì lỗi: không dùng thư mục của người khác
    let path = dir.join(FILE);
    let mut w = OpenOptions::new().write(true).create_new(true).share_mode(0).open(&path)?;
    w.write_all(bytes)?;
    w.sync_all()?;
    drop(w);
    // Windows không chạy tệp đang mở để ghi -> mở lại chỉ đọc; giữa hai lần mở tệp có thể đã bị đổi nên so lại toàn bộ
    let mut lock = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0).open(&path)?;
    let mut back = Vec::with_capacity(bytes.len());
    lock.read_to_end(&mut back)?;
    if back != bytes {
        return Err(Error::new(ErrorKind::InvalidData, tr!("update.err.file_changed")));
    }
    Ok(Held { path, _lock: lock })
}

/// Chạy bộ cài; Ok = bộ cài đang chạy và đã tự mở tệp của nó, app thoát được.
pub fn run(bytes: &[u8]) -> Result<(), String> {
    let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("{DIR_PREFIX}{}-{id:x}", std::process::id()));
    let held = hold(&dir, bytes).map_err(|e| e.to_string())?;
    let process = start(&held.path)?;
    let r = wait_ready(process);
    let _ = unsafe { CloseHandle(process) };
    r
}

#[allow(clippy::disallowed_methods)]
fn start(path: &Path) -> Result<HANDLE, String> {
    // đang có quyền Admin: tạo tiến trình thẳng, không qua cách mở tệp của tài khoản
    if crate::is_elevated() {
        let child = std::process::Command::new(path).args(ARGS).spawn().map_err(|e| e.to_string())?;
        return Ok(HANDLE(child.into_raw_handle()));
    }
    let file = util::wide(&path.to_string_lossy());
    let args = util::wide(&ARGS.join(" "));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| util::win_err(&e))?;
    Ok(info.hProcess)
}

/// Chờ bộ cài nạp xong (nó đọc dữ liệu từ tệp của chính nó lúc mở). Đã thoát ngay thì coi như không chạy được.
fn wait_ready(process: HANDLE) -> Result<(), String> {
    if process.is_invalid() {
        std::thread::sleep(Duration::from_secs(3));
        return Ok(());
    }
    unsafe {
        if WaitForInputIdle(process, 10_000) != 0 {
            std::thread::sleep(Duration::from_secs(2)); // không hỏi được trạng thái (bộ cài chạy quyền cao hơn)
        }
        if WaitForSingleObject(process, 0).0 == 0 {
            let mut code = 0u32;
            let _ = GetExitCodeProcess(process, &mut code);
            return Err(tr!("update.err.closed", code = code));
        }
    }
    Ok(())
}

/// Dọn bộ cài của những lần cập nhật trước (lúc đó còn đang chạy nên không xoá được). Chỉ xoá đúng tệp app đã ghi.
pub fn clean() {
    clean_in(&std::env::temp_dir());
}

fn clean_in(temp: &Path) {
    let Ok(list) = std::fs::read_dir(temp) else { return };
    for e in list.flatten() {
        // thư mục thật, không phải liên kết
        if e.file_name().to_string_lossy().starts_with(DIR_PREFIX) && e.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = std::fs::remove_file(e.path().join(FILE));
            let _ = std::fs::remove_dir(e.path());
        }
    }
}

fn session(pid: u32) -> windows::core::Result<u32> {
    let mut s = 0u32;
    unsafe { ProcessIdToSessionId(pid, &mut s) }.map(|_| s)
}

/// App còn đang mở ở phiên đăng nhập khác (tài khoản khác trên máy): bộ cài không đóng được bản đó nên sẽ hỏng giữa chừng.
pub fn open_in_other_session() -> bool {
    let Ok(me) = session(std::process::id()) else { return false };
    let Some(exe) = std::env::current_exe().ok().and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned())) else { return false };
    util::process_tree().iter().any(|(pid, _, name)| name.eq_ignore_ascii_case(&exe) && elsewhere(session(*pid), me))
}

/// Mỗi phiên chỉ có một bản app, nên tiến trình của app mà Windows không cho hỏi là của tài khoản khác. Lỗi khác: nó vừa thoát.
fn elsewhere(asked: windows::core::Result<u32>, me: u32) -> bool {
    match asked {
        Ok(s) => s != me,
        Err(e) => e.code() == windows::Win32::Foundation::ERROR_ACCESS_DENIED.to_hresult(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fomeg-installer-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn held_file_can_not_be_changed_until_released() {
        let root = temp("hold");
        let dir = root.join("moi");
        let held = hold(&dir, b"noi dung da kiem").unwrap();
        assert_eq!(std::fs::read(&held.path).unwrap(), b"noi dung da kiem", "vẫn đọc / chạy được");
        assert!(std::fs::write(&held.path, b"khac").is_err());
        assert!(std::fs::remove_file(&held.path).is_err());
        assert!(std::fs::rename(&held.path, root.join("x.exe")).is_err());
        assert!(std::fs::rename(&dir, root.join("cu")).is_err(), "thư mục cha cũng không đổi tên được");
        let path = held.path.clone();
        drop(held);
        std::fs::remove_file(path).unwrap();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn installer_that_closes_at_once_is_an_error() {
        let cmd = std::process::Command::new(util::system_dir().join("cmd.exe")).args(["/c", "exit 37"]).spawn().unwrap();
        let h = HANDLE(cmd.into_raw_handle());
        let e = wait_ready(h).unwrap_err();
        let _ = unsafe { CloseHandle(h) };
        assert!(e.contains("37"), "{e}");
    }

    #[test]
    fn a_copy_windows_hides_belongs_to_another_account() {
        use windows::core::Error;
        use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER};
        assert!(elsewhere(Ok(2), 1) && !elsewhere(Ok(1), 1));
        assert!(elsewhere(Err(Error::from_hresult(ERROR_ACCESS_DENIED.to_hresult())), 1));
        assert!(!elsewhere(Err(Error::from_hresult(ERROR_INVALID_PARAMETER.to_hresult())), 1));
        assert!(session(std::process::id()).is_ok());
    }

    #[test]
    fn hold_needs_a_new_folder() {
        let root = temp("moi");
        assert_eq!(hold(&root, b"x").unwrap_err().kind(), ErrorKind::AlreadyExists);
        assert!(!root.join(FILE).exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn clean_removes_only_our_file() {
        let root = temp("don");
        let ours = root.join(format!("{DIR_PREFIX}1-a"));
        let mixed = root.join(format!("{DIR_PREFIX}2-b"));
        let other = root.join("khac");
        for d in [&ours, &mixed, &other] {
            std::fs::create_dir(d).unwrap();
            std::fs::write(d.join(FILE), b"x").unwrap();
        }
        std::fs::write(mixed.join("cua-nguoi-dung.txt"), b"x").unwrap();
        clean_in(&root);
        assert!(!ours.exists());
        assert!(mixed.join("cua-nguoi-dung.txt").exists() && !mixed.join(FILE).exists());
        assert!(other.join(FILE).exists());
        let _ = std::fs::remove_dir_all(root);
    }
}
