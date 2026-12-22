// Thao tác Windows Shell cho trang Ổ cứng:
// - menu chuột phải GỐC của Windows (IContextMenu – giống Explorer: Mở, Open with, Send to, Defender, Copy as path…)
//   kèm vài mục riêng của app ở đầu menu;
// - xoá vào Thùng rác / xoá vĩnh viễn (SHFileOperationW, có hộp tiến trình của Windows);
// - hộp chọn thư mục (IFileOpenDialog);
// - mở chương trình bằng quyền thường khi app đang chạy quyền Admin (nhờ Explorer mở giúp).
// Menu phải chạy trên luồng giao diện (STA, sở hữu cửa sổ) – commands.rs gọi qua run_on_main_thread. Hộp chọn thư mục có luồng riêng:
// trong lúc luồng giao diện chờ một hộp thoại, mọi sự kiện của app (số liệu, tiến độ quét, câu trả lời AI) đều đứng lại.

use std::cell::RefCell;
use crate::tr;
use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::core::{Interface, PCSTR, PCWSTR, PSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    DefSubclassProc, FileOpenDialog, IContextMenu, IContextMenu2, IContextMenu3, IFileOpenDialog, IShellFolder,
    IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows, SID_STopLevelBrowser, ShellWindows, CSIDL_DESKTOP,
    SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, CSIDL_DRIVES, FolderItem,
    RemoveWindowSubclass, SHBindToParent, SHFileOperationW, SHParseDisplayName, SetWindowSubclass, CMF_EXPLORE,
    CMF_EXTENDEDVERBS, CMF_NORMAL, CMINVOKECOMMANDINFOEX, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, GCS_VERBW,
    SHFILEOPSTRUCTW, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreatePopupMenu, DeleteMenu, DestroyMenu, GetCursorPos, GetMenuItemCount, GetMenuItemID, InsertMenuW,
    SetForegroundWindow, TrackPopupMenuEx, HMENU, MF_BYCOMMAND, MF_BYPOSITION, MF_SEPARATOR, MF_STRING, SHOW_WINDOW_CMD, SW_SHOWNORMAL,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR,
};

use super::util::win_err;

const SHELL_FIRST: u32 = 1;
const SHELL_LAST: u32 = 0x7FFF;
/// id các mục riêng của app (ngoài khoảng của shell)
const APP_BASE: u32 = 0x8000;
const CMIC_MASK_UNICODE: u32 = 0x4000;
const CMIC_MASK_PTINVOKE: u32 = 0x2000_0000;
const CMIC_MASK_SHIFT_DOWN: u32 = 0x1000_0000;
const FO_DELETE: u32 = 3;
const FOF_NOCONFIRMATION: u16 = 0x10;
const FOF_ALLOWUNDO: u16 = 0x40;
const FOF_WANTNUKEWARNING: u16 = 0x4000;

/// Kết quả menu: không chọn gì / mục riêng của app / lệnh shell đã chạy (kèm verb nếu có).
#[derive(serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MenuPick {
    None,
    App { id: String },
    Shell { verb: String },
}

thread_local! {
    // IContextMenu2/3 của menu đang mở: cửa sổ chủ chuyển tiếp thông điệp vẽ menu con (Send to, Open with…).
    static ACTIVE: RefCell<Option<(Option<IContextMenu3>, Option<IContextMenu2>)>> = const { RefCell::new(None) };
}

unsafe extern "system" fn subclass(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if matches!(msg, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
        let handled = ACTIVE.with(|a| {
            let a = a.borrow();
            let (cm3, cm2) = a.as_ref()?;
            unsafe {
                if let Some(cm3) = cm3 {
                    let mut r = LRESULT(0);
                    if cm3.HandleMenuMsg2(msg, wp, lp, Some(&mut r)).is_ok() {
                        return Some(r);
                    }
                } else if let Some(cm2) = cm2 {
                    if cm2.HandleMenuMsg(msg, wp, lp).is_ok() {
                        return Some(LRESULT(0));
                    }
                }
            }
            None
        });
        if let Some(r) = handled {
            return r;
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct Pidl(*mut ITEMIDLIST);
impl Drop for Pidl {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0 as *const c_void)) };
    }
}
struct Menu(HMENU);
impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

fn verb_of(cm: &IContextMenu, offset: u32) -> String {
    let mut buf = [0u16; 128];
    unsafe {
        if cm.GetCommandString(offset as usize, GCS_VERBW, None, PSTR(buf.as_mut_ptr() as *mut u8), buf.len() as u32).is_ok() {
            return super::util::from_wide_buf(&buf).to_ascii_lowercase();
        }
    }
    String::new()
}

/// Hiện menu chuột phải gốc của Windows cho `path` tại vị trí con trỏ chuột.
/// `app_items`: (id, nhãn) thêm ở đầu menu. `shift`: hiện cả mục mở rộng (như Shift+chuột phải trong Explorer).
/// PHẢI gọi trên luồng giao diện sở hữu `hwnd`.
pub fn context_menu(hwnd: HWND, path: &str, app_items: &[(&str, &str)], shift: bool) -> Result<MenuPick, String> {
    let (cm, menu) = build_menu(hwnd, path, app_items, shift)?;
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        ACTIVE.with(|a| *a.borrow_mut() = Some((cm.cast::<IContextMenu3>().ok(), cm.cast::<IContextMenu2>().ok())));
        let sub = SetWindowSubclass(hwnd, Some(subclass), 0x514C_4B44, 0).as_bool();
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenuEx(menu.0, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, pt.x, pt.y, hwnd, None).0 as u32;
        if sub {
            let _ = RemoveWindowSubclass(hwnd, Some(subclass), 0x514C_4B44);
        }
        ACTIVE.with(|a| *a.borrow_mut() = None);

        if cmd == 0 {
            return Ok(MenuPick::None);
        }
        if cmd >= APP_BASE {
            let i = (cmd - APP_BASE) as usize;
            return Ok(app_items.get(i).map_or(MenuPick::None, |(id, _)| MenuPick::App { id: (*id).to_owned() }));
        }
        let offset = cmd - SHELL_FIRST;
        let verb = verb_of(&cm, offset);
        let info = CMINVOKECOMMANDINFOEX {
            cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE | if shift { CMIC_MASK_SHIFT_DOWN } else { 0 },
            hwnd,
            lpVerb: PCSTR(offset as usize as *const u8),
            lpVerbW: PCWSTR(offset as usize as *const u16),
            nShow: SW_SHOWNORMAL.0,
            ptInvoke: pt,
            ..Default::default()
        };
        cm.InvokeCommand(&info as *const _ as *const _).map_err(|e| win_err(&e))?;
        Ok(MenuPick::Shell { verb })
    }
}

/// Dựng menu (IContextMenu của shell + mục riêng của app), chưa hiện.
fn build_menu(hwnd: HWND, path: &str, app_items: &[(&str, &str)], shift: bool) -> Result<(IContextMenu, Menu), String> {
    unsafe {
        let wpath = wide(path);
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        SHParseDisplayName(PCWSTR(wpath.as_ptr()), None, &mut pidl, 0, None).map_err(|e| win_err(&e))?;
        let pidl = Pidl(pidl);
        let mut child: *mut ITEMIDLIST = std::ptr::null_mut();
        let folder: IShellFolder = SHBindToParent(pidl.0, Some(&mut child)).map_err(|e| win_err(&e))?;
        let items = [child as *const ITEMIDLIST];
        let cm: IContextMenu = folder.GetUIObjectOf(hwnd, &items, None).map_err(|e| win_err(&e))?;

        let menu = Menu(CreatePopupMenu().map_err(|e| win_err(&e))?);
        let mut flags = CMF_NORMAL | CMF_EXPLORE;
        if shift {
            flags |= CMF_EXTENDEDVERBS;
        }
        cm.QueryContextMenu(menu.0, 0, SHELL_FIRST, SHELL_LAST, flags).ok().map_err(|e| win_err(&e))?;

        // bỏ "Đổi tên": không có ô sửa tên tại chỗ như Explorer; thư mục hệ thống: bỏ cả "Xoá" và "Cắt"
        let blocked = super::du::delete_blocked(path);
        let n = GetMenuItemCount(Some(menu.0));
        for pos in (0..n).rev() {
            let id = GetMenuItemID(menu.0, pos);
            if !(SHELL_FIRST..=SHELL_LAST).contains(&id) {
                continue;
            }
            let verb = verb_of(&cm, id - SHELL_FIRST);
            if verb == "rename" || (blocked && matches!(verb.as_str(), "delete" | "cut")) {
                let _ = DeleteMenu(menu.0, id, MF_BYCOMMAND);
            }
        }
        // mục riêng của app ở đầu menu
        if !app_items.is_empty() {
            let _ = InsertMenuW(menu.0, 0, MF_BYPOSITION | MF_SEPARATOR, 0, PCWSTR::null());
            for (i, (_, label)) in app_items.iter().enumerate().rev() {
                let w = wide(label);
                let _ = InsertMenuW(menu.0, 0, MF_BYPOSITION | MF_STRING, (APP_BASE + i as u32) as usize, PCWSTR(w.as_ptr()));
            }
        }

        Ok((cm, menu))
    }
}

/// Xoá các đường dẫn: vào Thùng rác (`permanent = false`) hoặc vĩnh viễn. Có hộp tiến trình của Windows;
/// app đã hỏi xác nhận trước nên không hỏi lại. Gọi trên luồng nền.
/// Ok(true) = xong hết; Ok(false) = có mục bị huỷ / bỏ qua (Không / Bỏ qua / Huỷ trong hộp thoại của Windows, vd.
/// "quá lớn cho Thùng rác, xoá vĩnh viễn?", hoặc Windows tự bỏ qua khi có FOF_NOCONFIRMATION); Err = lỗi đã dịch.
/// `seen`: các mục lúc người dùng được hỏi (rỗng = không hỏi riêng); mục nào đã bị thay bằng mục khác thì không xoá.
pub fn delete(paths: &[String], permanent: bool, seen: &Seen) -> Result<bool, String> {
    if !crate::is_elevated() {
        return delete_now(paths, permanent);
    }
    // quyền Admin xoá được cả ngoài phạm vi của tài khoản: giữ chặt thư mục chứa từng mục cho tới khi xoá xong
    let held = hold_all(paths, seen)?;
    let real: Vec<String> = held.iter().map(|h| h.path.clone()).collect();
    delete_now(&real, permanent)
}

/// Một mục sắp xoá: đường dẫn thật, và thư mục chứa nó đang được mở mà không chia sẻ quyền xoá. Trong lúc đó không ai đổi tên hay thay được
/// thư mục ấy (và các thư mục chứa nó), nên đường dẫn vẫn chỉ đúng chỗ người dùng đã xác nhận.
struct Held {
    path: String,
    _parent: std::fs::File,
}

/// Số nhận dạng của từng mục trên đĩa, theo đường dẫn (chữ thường). Đổi nội dung thì giữ nguyên, mục khác thế chỗ thì khác.
pub type Seen = std::collections::HashMap<String, (u64, [u8; 16])>;

/// Ghi lại các mục ngay trước khi hỏi người dùng. Ổ không có số nhận dạng (FAT, ổ ảo) thì bỏ qua mục đó.
pub fn see(paths: &[String]) -> Seen {
    paths.iter().map(|p| full(p)).filter_map(|p| Some((p.to_lowercase(), identity(&p)?))).collect()
}

fn identity(path: &str) -> Option<(u64, [u8; 16])> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        FileIdInfo, GetFileInformationByHandleEx, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO, FILE_READ_ATTRIBUTES,
    };
    let f = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(path)
        .ok()?;
    let mut i = FILE_ID_INFO::default();
    unsafe { GetFileInformationByHandleEx(HANDLE(f.as_raw_handle()), FileIdInfo, (&raw mut i).cast(), std::mem::size_of::<FILE_ID_INFO>() as u32) }.ok()?;
    Some((i.VolumeSerialNumber, i.FileId.Identifier))
}

/// Đường dẫn đầy đủ, tên dài, không `\\?\` và `\` cuối.
fn full(p: &str) -> String {
    let n = super::du::exact_abs(p).unwrap_or_else(|| p.to_owned());
    super::du::long_name(n.strip_prefix(r"\\?\").unwrap_or(&n).trim_end_matches('\\'))
}

fn hold_all(paths: &[String], seen: &Seen) -> Result<Vec<Held>, String> {
    let paths: Vec<String> = paths.iter().map(|p| full(p)).collect();
    let lower: Vec<String> = paths.iter().map(|p| p.to_lowercase()).collect();
    paths
        .iter()
        .zip(&lower)
        // mục nằm trong một mục khác cũng được chọn: mất theo nó, và giữ thư mục chứa nó thì mục kia không xoá được
        .filter(|(_, l)| !lower.iter().any(|o| l.strip_prefix(o.as_str()).is_some_and(|r| r.starts_with('\\'))))
        .map(|(p, l)| {
            let h = hold(p).ok_or_else(|| if gone(p) { tr!("shell.err.not_found") } else { tr!("shell.err.admin_link", p = p) })?;
            if seen.get(l).is_some_and(|id| identity(&h.path).as_ref() != Some(id)) {
                return Err(tr!("shell.err.replaced", p = p));
            }
            Ok(h)
        })
        .collect()
}

/// None = đường dẫn đi qua một liên kết (junction, symlink, ổ ánh xạ), không biết được đường dẫn thật, hoặc là thư mục được bảo vệ.
fn hold(path: &str) -> Option<Held> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        GetFinalPathNameByHandleW, FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, GETFINALPATHNAMEBYHANDLE_FLAGS,
    };
    let p = Path::new(path);
    let parent = std::fs::OpenOptions::new()
        .access_mode((FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES).0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(p.parent()?)
        .ok()?;
    let mut buf = vec![0u16; 32_768];
    let n = unsafe { GetFinalPathNameByHandleW(HANDLE(parent.as_raw_handle()), &mut buf, GETFINALPATHNAMEBYHANDLE_FLAGS(0)) } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    let real = String::from_utf16_lossy(&buf[..n]);
    let real = real.strip_prefix(r"\\?\").unwrap_or(&real).trim_end_matches('\\');
    let real = format!("{real}\\{}", p.file_name()?.to_string_lossy());
    (real.to_lowercase() == path.to_lowercase() && !super::du::delete_blocked(&real)).then_some(Held { path: real, _parent: parent })
}

fn delete_now(paths: &[String], permanent: bool) -> Result<bool, String> {
    if paths.is_empty() {
        return Ok(true);
    }
    // danh sách kết thúc bằng hai NUL
    let mut from: Vec<u16> = Vec::new();
    for p in paths {
        from.extend(p.encode_utf16());
        from.push(0);
    }
    from.push(0);
    // không FOF_SILENT: thư mục lớn vẫn có hộp tiến trình của Windows
    let mut flags = FOF_NOCONFIRMATION;
    if !permanent {
        flags |= FOF_ALLOWUNDO | FOF_WANTNUKEWARNING;
    }
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: flags,
        ..Default::default()
    };
    let r = unsafe { SHFileOperationW(&mut op) };
    op_result(r, op.fAnyOperationsAborted.as_bool())
}

/// Mã trả về của SHFileOperationW -> kết quả của `delete`.
fn op_result(code: i32, aborted: bool) -> Result<bool, String> {
    match code {
        0 => Ok(!aborted),
        // DE_OPCANCELLED / ERROR_CANCELLED: bị huỷ (người dùng bấm Không / Huỷ, hoặc Windows tự huỷ) – không phải lỗi, không thử lại
        0x75 | 0x4C7 => Ok(false),
        0x78 | 5 => Err(tr!("shell.err.delete_denied")),
        0x20 => Err(tr!("shell.err.in_use")),
        2 | 3 | 0x7C => Err(tr!("shell.err.not_found")),
        // DE_PATHTOODEEP, DE_FILENAMETOOLONG, DE_ERROR_MAX
        0x79 | 0x81 | 0xB7 => Err(tr!("shell.err.too_long")),
        _ => Err(tr!("shell.err.delete_code", code = format!("{code:#x}"))),
    }
}

/// Hộp chọn thư mục của Windows, trên một luồng STA riêng; cửa sổ `owner` bị khoá tới khi hộp đóng, như mọi hộp thoại. Hàm này chờ tới lúc
/// đó. None = người dùng huỷ, hoặc đang có một hộp khác mở.
pub fn pick_folder(owner: isize) -> Result<Option<String>, String> {
    static OPEN: AtomicBool = AtomicBool::new(false);
    if OPEN.swap(true, Ordering::SeqCst) {
        return Ok(None);
    }
    let picked = std::thread::Builder::new()
        .name("chon-thu-muc".into())
        .spawn(move || {
            let _com = super::icons::Com::initialize();
            folder_dialog(HWND(owner as *mut c_void))
        })
        .map_err(|e| e.to_string())
        .and_then(|t| t.join().map_err(|_| tr!("du.err.menu_cancelled")));
    OPEN.store(false, Ordering::SeqCst);
    picked?
}

fn folder_dialog(hwnd: HWND) -> Result<Option<String>, String> {
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).map_err(|e| win_err(&e))?;
        let opts = dlg.GetOptions().map_err(|e| win_err(&e))?;
        dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).map_err(|e| win_err(&e))?;
        let title = wide(&tr!("shell.pick_folder_title"));
        let _ = dlg.SetTitle(PCWSTR(title.as_ptr()));
        if dlg.Show(Some(hwnd)).is_err() {
            return Ok(None); // huỷ
        }
        let item = dlg.GetResult().map_err(|e| win_err(&e))?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).map_err(|e| win_err(&e))?;
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const c_void));
        Ok(Some(s))
    }
}

/// Đường dẫn còn tồn tại không (sau một lệnh shell như Xoá / Cắt). Không đọc được cũng trả false: trước khi báo "đã xoá"
/// phải dùng gone().
pub fn exists(path: &str) -> bool {
    std::path::Path::new(path).symlink_metadata().is_ok()
}

/// CHẮC CHẮN không còn: Windows trả lời "không có" và ổ đĩa vẫn đọc được (rút ổ giữa chừng không phải là đã xoá).
pub fn gone(path: &str) -> bool {
    // hỏi đúng tên này: "D:\a " mà hỏi theo cách thường thì Windows trả lời cho "D:\a"
    let p = super::du::verbatim(path);
    match p.symlink_metadata() {
        Err(e) if e.raw_os_error() == Some(2) => true,
        Err(e) if e.raw_os_error() == Some(3) => p.ancestors().last().is_some_and(|root| root.metadata().is_ok()),
        _ => false,
    }
}

const DETACHED_PROCESS: u32 = 0x0000_0008;

/// Mở thư mục (hoặc tệp, bằng chương trình mặc định của nó) trong Explorer: `<thư mục Windows>\explorer.exe <thư mục>` giao cho Explorer đang chạy (quyền thường).
/// KHÔNG dùng ShellExecute: app chạy quyền Admin thì Windows tra lệnh "open" của thư mục trong HKCR gộp cả
/// `HKCU\Software\Classes` (tài khoản thường sửa được) và chạy lệnh đó với quyền Admin.
pub fn open_folder(path: &str) -> Result<(), String> {
    explorer(path)
}

/// Tham số cho explorer.exe, luôn trong ngoặc kép: Explorer tự tách dòng lệnh ở dấu phẩy, mà Rust chỉ thêm ngoặc khi có khoảng trắng.
/// Gốc ổ (`C:\`) để trần: `\` đứng trước ngoặc kép dễ bị hiểu là ký tự thoát.
fn explorer_arg(arg: &str) -> Option<String> {
    let root = arg.len() == 3 && arg.ends_with(r":\");
    (!arg.is_empty() && !arg.contains(['"', '\0'])).then(|| if root { arg.to_owned() } else { format!("\"{}\"", arg.trim_end_matches('\\')) })
}

#[allow(clippy::disallowed_methods)]
fn explorer(arg: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let exe = std::path::Path::new(&super::util::windir()).join("explorer.exe");
    let quoted = explorer_arg(arg).ok_or_else(|| tr!("shell.err.open", target = arg, e = tr!("shell.err.not_found")))?;
    std::process::Command::new(exe)
        .raw_arg(quoted)
        .creation_flags(DETACHED_PROCESS)
        .spawn()
        .map(|_| ())
        .map_err(|e| tr!("shell.err.open", target = arg, e = e))
}

/// Công cụ quản trị của Windows (`open_tool`, trang Dịch vụ, lối tắt ở Tổng quan). Mở bằng đường dẫn tuyệt đối trong
/// System32, không qua ShellExecute (lệnh mở `.msc` của tài khoản trong `HKCU\Software\Classes\mscfile` không được dùng).
pub fn open_tool(name: &str) -> Result<(), String> {
    match name {
        "services" => open_msc("services.msc"),
        "tasks" => open_msc("taskschd.msc"),
        "startup_folder" => {
            let dir = super::folders::known_folder(&windows::Win32::UI::Shell::FOLDERID_Startup)
                .filter(|d| !d.is_empty())
                .ok_or_else(|| tr!("shell.err.open", target = "shell:startup", e = tr!("shell.err.not_found")))?;
            open_folder(&dir)
        }
        "storage" => open_settings("ms-settings:storagesense"),
        _ => Err(tr!("app.err.bad_tool")),
    }
}

/// Một trang trong app Cài đặt của Windows. App quyền Admin thì nhờ Explorer của người dùng mở, để không gì chạy với quyền Admin.
fn open_settings(page: &str) -> Result<(), String> {
    if !crate::is_elevated() {
        return explorer(page);
    }
    let exe = Path::new(&super::util::windir()).join("explorer.exe");
    run_as_user(&exe.to_string_lossy(), &format!("\"{page}\"")).map_err(|e| tr!("shell.err.open", target = page, e = super::util::win_err(&e)))
}

/// `<System32>\mmc.exe "<System32>\<file>"`.
fn open_msc(file: &str) -> Result<(), String> {
    let sys = super::util::system_dir();
    start_tool(&sys.join("mmc.exe"), &format!("\"{}\"", sys.join(file).display()), file)
}

/// Registry Editor ở khoá đã chọn trước bằng `registry::set_regedit_last_key` (/m: cửa sổ mới dù đang mở một cái khác).
pub fn open_regedit() -> Result<(), String> {
    start_tool(&Path::new(&super::util::windir()).join("regedit.exe"), "/m", "regedit.exe")
}

/// Chạy một công cụ của Windows (đường dẫn đầy đủ), thư mục làm việc = System32: không nạp gì từ thư mục hiện tại của app.
/// App quyền Admin: mở thẳng, công cụ có luôn quyền đó. App quyền thường: mmc và regedit đòi quyền cao nhất của tài khoản, mở thẳng
/// thì Windows từ chối (lỗi 740), nên nhờ ShellExecute để Windows hỏi UAC; người dùng chọn Không thì thôi, không phải lỗi.
#[allow(clippy::disallowed_methods)]
fn start_tool(exe: &Path, args: &str, name: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use windows::Win32::Foundation::ERROR_CANCELLED;
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
    let sys = super::util::system_dir();
    if crate::is_elevated() {
        return std::process::Command::new(exe)
            .raw_arg(args)
            .current_dir(&sys)
            .creation_flags(DETACHED_PROCESS)
            .spawn()
            .map(|_| ())
            .map_err(|e| tr!("shell.err.open", target = name, e = e));
    }
    let _com = super::icons::Com::initialize();
    let (exe, args, dir) = (wide(&exe.to_string_lossy()), wide(args), wide(&sys.to_string_lossy()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        lpDirectory: PCWSTR(dir.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    match unsafe { ShellExecuteExW(&mut info) } {
        Err(e) if e.code() != ERROR_CANCELLED.to_hresult() => Err(tr!("shell.err.open", target = name, e = win_err(&e))),
        _ => Ok(()),
    }
}

/// Mở URL http/https trong trình duyệt mặc định, qua explorer.exe để trình duyệt chạy với quyền thường (app chạy quyền
/// Admin mà ShellExecute trực tiếp thì trình duyệt cũng chạy quyền Admin). Chỉ nhận URL: thư mục dùng `open_folder`,
/// công cụ Windows dùng `open_tool` – không còn gì của app mở qua ShellExecute "open".
pub fn open_url(url: &str) -> Result<(), String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(tr!("shell.err.open", target = url, e = "URL"));
    }
    explorer(url)
}

/// Chạy chương trình bằng quyền thường của người đang dùng máy dù app đang chạy quyền Admin: nhờ Explorer giữ màn hình nền mở
/// giúp. Chương trình nào cần quyền Admin thì Windows hỏi UAC, như khi bấm đúp trong Explorer. Chỉ báo là Explorer đã nhận lời,
/// không trả tiến trình. Không có Explorer thì lỗi; người gọi KHÔNG được tự chạy thay bằng quyền Admin.
pub fn run_as_user(exe: &str, args: &str) -> windows::core::Result<()> {
    run_from_desktop(exe, args, SW_SHOWNORMAL)
}

fn run_from_desktop(exe: &str, args: &str, show: SHOW_WINDOW_CMD) -> windows::core::Result<()> {
    use windows::core::BSTR;
    use windows::Win32::System::Variant::VARIANT;
    let _com = com()?;
    let (explorer, none) = (desktop_shell()?, VARIANT::default());
    unsafe { explorer.ShellExecute(&BSTR::from(exe), &VARIANT::from(args), &none, &none, &VARIANT::from(show.0)) }
}

/// Hộp Thuộc tính của một mục, do Explorer mở bằng quyền thường của người đang dùng máy.
pub fn properties_from_desktop(path: &str) -> windows::core::Result<()> {
    use windows::Win32::System::Variant::VARIANT;
    let _com = com()?;
    unsafe { desktop_item(&desktop_shell()?, path)?.InvokeVerb(&VARIANT::from("properties")) }
}

/// Mục `path` nhìn từ trong tiến trình Explorer.
unsafe fn desktop_item(explorer: &IShellDispatch2, path: &str) -> windows::core::Result<FolderItem> {
    use windows::core::{Error, BSTR};
    use windows::Win32::Foundation::E_INVALIDARG;
    use windows::Win32::System::Variant::VARIANT;
    let p = Path::new(path);
    let (dir, name) = match (p.parent(), p.file_name()) {
        (Some(d), Some(n)) => (VARIANT::from(d.to_string_lossy().as_ref()), n.to_string_lossy().into_owned()),
        _ => (VARIANT::from(CSIDL_DRIVES as i32), path.to_owned()), // gốc ổ: một mục của "PC này"
    };
    let folder = explorer.NameSpace(&dir)?;
    if folder.as_raw().is_null() {
        return Err(Error::from_hresult(E_INVALIDARG));
    }
    folder.ParseName(&BSTR::from(name))
}

fn com() -> windows::core::Result<super::icons::Com> {
    super::icons::Com::initialize().ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))
}

fn desktop_shell() -> windows::core::Result<IShellDispatch2> {
    use windows::Win32::System::Com::{IDispatch, IServiceProvider, CLSCTX_LOCAL_SERVER};
    use windows::Win32::System::Variant::VARIANT;
    unsafe {
        let shells: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let (desktop, none) = (VARIANT::from(CSIDL_DESKTOP as i32), VARIANT::default());
        let mut hwnd = 0;
        let window = shells.FindWindowSW(&desktop, &none, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
        let browser: IShellBrowser = window.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
        let background: IDispatch = browser.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;

        if let Some(pid) = super::proc_actions::shell_pid() {
            let _ = AllowSetForegroundWindow(pid); // cửa sổ mới được lên trên cửa sổ của app
        }
        // đối tượng này nằm trong tiến trình Explorer, nên những gì nó mở có quyền của Explorer
        background.cast::<IShellFolderViewDual>()?.Application()?.cast()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::WindowsAndMessaging::GetMenuStringW;

    #[test]
    fn explorer_gets_one_quoted_argument() {
        assert_eq!(explorer_arg(r"D:\Ảnh, video").unwrap(), r#""D:\Ảnh, video""#);
        assert_eq!(explorer_arg(r"D:\Games\").unwrap(), r#""D:\Games""#);
        assert_eq!(explorer_arg(r"C:\").unwrap(), r"C:\");
        assert_eq!(explorer_arg("https://a.b/c,d?x=1&y=2").unwrap(), r#""https://a.b/c,d?x=1&y=2""#);
        assert!(explorer_arg(r#"C:\a" /b"#).is_none() && explorer_arg("").is_none());
    }

    #[test]
    fn machine_native_menu_has_explorer_items_and_app_items() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let dir = std::env::temp_dir().join(format!("fomeg-shell-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (cm, menu) = build_menu(HWND::default(), dir.to_str().unwrap(), &[("scan", "Quét thư mục này")], false).unwrap();
        let mut labels = Vec::new();
        let mut verbs = Vec::new();
        unsafe {
            for pos in 0..GetMenuItemCount(Some(menu.0)) {
                let mut buf = [0u16; 256];
                let n = GetMenuStringW(menu.0, pos as u32, Some(&mut buf), MF_BYPOSITION);
                labels.push(String::from_utf16_lossy(&buf[..n.max(0) as usize]));
                let id = GetMenuItemID(menu.0, pos);
                if (SHELL_FIRST..=SHELL_LAST).contains(&id) {
                    verbs.push(verb_of(&cm, id - SHELL_FIRST));
                }
            }
        }
        eprintln!("menu: {labels:?}
verbs: {verbs:?}");
        assert_eq!(labels[0], "Quét thư mục này");
        assert!(verbs.iter().any(|v| v == "delete"), "thiếu Xoá: {verbs:?}");
        assert!(verbs.iter().any(|v| v == "properties"), "thiếu Thuộc tính: {verbs:?}");
        assert!(!verbs.iter().any(|v| v == "rename"), "Đổi tên phải bị bỏ");
        drop(menu);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Mở qua Explorer thật (cửa sổ ẩn): chương trình chạy đúng tham số và là con của Explorer, không phải của app.
    #[test]
    fn machine_run_from_desktop_uses_explorer() {
        use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
        if super::super::proc_actions::shell_pid().is_none() {
            eprintln!("máy không có Explorer giữ màn hình nền – bỏ qua");
            return;
        }
        let out = std::env::temp_dir().join(format!("fomeg-desktop-{}.txt", std::process::id()));
        let cmd = super::super::util::system_dir().join("cmd.exe");
        let since = super::super::util::file_time_now();
        let args = format!("/d /c echo \"a b\"> \"{}\" & ping -n 3 127.0.0.1 >nul", out.display());
        run_from_desktop(cmd.to_str().unwrap(), &args, SW_HIDE).unwrap();
        let started = super::super::apps::find_started("CMD.EXE", since, &|| false);
        assert!(started.is_some(), "tìm thấy tiến trình vừa mở");
        unsafe { windows::Win32::Foundation::CloseHandle(started.unwrap()) }.unwrap();
        let text = (0..40).find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            std::fs::read_to_string(&out).ok().filter(|t| t.ends_with('\n'))
        });
        assert_eq!(text.as_deref().map(str::trim), Some("\"a b\""), "đúng tham số");
        let _ = std::fs::remove_file(&out);
    }

    /// Explorer thấy đúng mục được hỏi (không mở hộp Thuộc tính).
    #[test]
    fn machine_desktop_item_is_the_one_asked_for() {
        let _com = com().unwrap();
        let shell = desktop_shell().unwrap();
        let win = super::super::util::windir();
        for p in [format!(r"{win}\explorer.exe"), win.clone(), format!("{}\\", &win[..2])] {
            let item = unsafe { desktop_item(&shell, &p) }.unwrap();
            assert_eq!(unsafe { item.Path() }.unwrap().to_string().to_lowercase(), p.to_lowercase());
        }
        assert!(unsafe { desktop_item(&shell, &format!(r"{win}\khong-co.exe")) }.is_err());
    }

    /// rundll32 không tham số: thoát ngay, không cửa sổ, không cần quyền Admin.
    #[test]
    fn machine_start_tool_runs_and_reports_missing_ones() {
        let sys = super::super::util::system_dir();
        start_tool(&sys.join("rundll32.exe"), "", "rundll32").unwrap();
        assert!(start_tool(&sys.join("fomeg-khong-co.exe"), "", "x").is_err());
    }

    #[test]
    fn open_helpers_refuse_what_they_do_not_handle() {
        // không chạy gì: chỉ các nhánh bị từ chối trước khi mở chương trình
        assert!(open_url(r"C:\Windows").is_err(), "đường dẫn không phải URL");
        assert!(open_url("shell:startup").is_err());
        assert!(open_url("file:///C:/Windows").is_err());
        assert!(open_tool("cmd").is_err(), "công cụ ngoài danh sách");
        assert!(open_tool("").is_err());
    }

    #[test]
    fn gone_needs_a_clear_answer() {
        let dir = std::env::temp_dir();
        assert!(!gone(&dir.to_string_lossy()));
        assert!(gone(&dir.join("fomeg-khong-co").to_string_lossy()));
        assert!(gone(&dir.join("fomeg-khong-co").join("a").to_string_lossy()), "thư mục cha cũng không có");
        // ổ không có trên máy (vd. USB vừa rút): không phải là "đã xoá"
        if let Some(d) = ('D'..='Y').rev().find(|d| std::path::Path::new(&format!("{d}:\\")).metadata().is_err_and(|e| e.raw_os_error() == Some(3))) {
            assert!(!gone(&format!("{d}:\\a\\b")), "{d}:");
        }
    }

    #[test]
    fn permanent_delete_removes_folder() {
        let dir = std::env::temp_dir().join(format!("fomeg-shell-del-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        std::fs::write(dir.join("a/b/x.txt"), b"x").unwrap();
        let p = dir.to_str().unwrap().to_owned();
        assert!(exists(&p));
        assert!(delete(std::slice::from_ref(&p), true, &Seen::new()).unwrap());
        assert!(!exists(&p));
        assert!(delete(std::slice::from_ref(&p), true, &Seen::new()).is_err(), "xoá đường dẫn không tồn tại phải báo lỗi");
    }

    /// Phần chỉ chạy ở phiên quyền Admin (`hold_all`), gọi thẳng nên kiểm được ở quyền thường.
    #[test]
    fn admin_delete_uses_the_real_path_and_holds_the_parent() {
        let base = std::env::temp_dir().join(format!("fomeg-shell-hold-{}", std::process::id()));
        let (real, link) = (base.join("that"), base.join("lien-ket"));
        std::fs::create_dir_all(real.join("a").join("b")).unwrap();
        std::fs::write(real.join("a").join("b").join("x.txt"), b"x").unwrap();
        let s = |p: &Path| super::super::du::long_name(p.to_str().unwrap());
        let (a, b) = (s(&real.join("a")), s(&real.join("a").join("b")));

        let hold_all = |v: &[String]| super::hold_all(v, &Seen::new());
        // mục khác thế chỗ sau khi đã hỏi: không xoá
        let seen = see(&[a.replace('\\', "/").to_uppercase()]);
        assert_eq!(seen.len(), 1);
        std::fs::write(real.join("a").join("moi.txt"), b"x").unwrap();
        assert!(super::hold_all(std::slice::from_ref(&a), &seen).is_ok(), "thêm tệp bên trong thì vẫn là thư mục đó");
        std::fs::rename(&a, base.join("cat")).unwrap();
        std::fs::create_dir(&a).unwrap();
        assert_eq!(super::hold_all(std::slice::from_ref(&a), &seen).err(), Some(tr!("shell.err.replaced", p = a)));
        std::fs::remove_dir(&a).unwrap();
        std::fs::rename(base.join("cat"), &a).unwrap();

        let held = hold_all(&[b.clone(), a.clone()]).unwrap();
        assert_eq!(held.iter().map(|h| h.path.as_str()).collect::<Vec<_>>(), [a.as_str()], "mục con nằm trong mục cha đã chọn");
        assert!(std::fs::rename(&real, base.join("khac")).is_err(), "đang giữ: không đổi tên được");
        assert!(delete_now(std::slice::from_ref(&held[0].path), true).unwrap(), "giữ thư mục chứa nó mà vẫn xoá được");
        assert!(!exists(&a));
        drop(held);

        std::fs::create_dir_all(real.join("a")).unwrap();
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&real).output().is_ok_and(|o| o.status.success());
        if made {
            assert!(hold_all(&[link.join("a").to_str().unwrap().to_owned()]).is_err(), "đi qua liên kết");
            let l = s(&link);
            assert_eq!(hold_all(std::slice::from_ref(&l)).unwrap()[0].path, l, "xoá chính liên kết thì được");
        }
        assert!(hold_all(&[super::super::util::windir()]).is_err(), "thư mục hệ thống");
        let slashes = s(&real.join("a")).replace('\\', "/");
        assert_eq!(hold_all(&[slashes]).unwrap()[0].path, s(&real.join("a")), "cách viết khác của cùng đường dẫn");
        assert_eq!(hold_all(&[s(&base.join("khong-co").join("x"))]).err(), Some(tr!("shell.err.not_found")));
        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn op_result_maps_cancel_to_aborted() {
        assert_eq!(op_result(0, false), Ok(true));
        assert_eq!(op_result(0, true), Ok(false));
        assert_eq!(op_result(0x75, false), Ok(false));
        assert_eq!(op_result(0x4C7, true), Ok(false));
        assert!(op_result(5, false).is_err());
        assert!(op_result(0x7C, false).is_err());
        assert!(op_result(0x402, false).is_err());
        assert!(!crate::tr!("du.err.cancelled").contains("du.err"), "thiếu khoá du.err.cancelled trong locales/du.yml");
    }

    /// Xoá vĩnh viễn một thư mục có junction bên trong: chỉ gỡ junction, KHÔNG đi theo nó xoá thư mục đích.
    #[test]
    fn permanent_delete_removes_junction_not_its_target() {
        let base = std::env::temp_dir().join(format!("fomeg-shell-junc-{}", std::process::id()));
        let (victim, outside) = (base.join("victim"), base.join("outside"));
        std::fs::create_dir_all(victim.join("sub")).unwrap();
        std::fs::write(victim.join("sub").join("a.txt"), b"a").unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("precious.txt"), b"keep").unwrap();
        let linked = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(victim.join("link"))
            .arg(&outside)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !linked {
            eprintln!("không tạo được junction (mklink /J) – chỉ kiểm tra xoá vĩnh viễn thường");
        }
        let victim_str = victim.to_str().unwrap().to_owned();
        assert!(delete(std::slice::from_ref(&victim_str), true, &Seen::new()).unwrap());
        assert!(!exists(&victim_str));
        assert!(outside.join("precious.txt").exists(), "không đi theo junction");
        let _ = std::fs::remove_dir_all(&base);
    }
}
