//! Thao tác tiến trình và mở giao diện Explorer bằng Windows API.

use std::collections::{HashMap, HashSet};
use crate::core::procs::{start_ms, WEBVIEW_EXE};
use crate::core::{is_critical, proc_params, services, trust, win_close};
use crate::tr;
use std::ffi::{c_void, OsString};
use std::mem::{size_of, size_of_val};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::core::{s, w, Error, BOOL, HRESULT, PCWSTR, PWSTR};
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessInformation};
use windows::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, SetLastError, ERROR_ACCESS_DENIED, ERROR_INSUFFICIENT_BUFFER,
    ERROR_INVALID_PARAMETER, ERROR_NOT_FOUND, ERROR_SUCCESS, FILETIME, HANDLE, LUID, NTSTATUS,
    RPC_E_CHANGED_MODE, UNICODE_STRING, WAIT_OBJECT_0, WAIT_TIMEOUT, WIN32_ERROR,
};
use windows::Win32::Security::{
    AdjustTokenPrivileges, DuplicateTokenEx, EqualSid, GetTokenInformation, IsTokenRestricted,
    IsWellKnownSid, LookupPrivilegeValueW, SecurityImpersonation, TokenElevation, TokenElevationType,
    TokenIntegrityLevel, TokenIsAppContainer, TokenPrimary, TokenSessionId, TokenUIAccess,
    TokenUser, WinLocalSystemSid, WinMediumLabelSid, LUID_AND_ATTRIBUTES, PSID, SE_DEBUG_NAME,
    SE_PRIVILEGE_ENABLED, SID_AND_ATTRIBUTES, TOKEN_ACCESS_MASK, TOKEN_ADJUST_PRIVILEGES,
    TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_INFORMATION_CLASS, TOKEN_PRIVILEGES,
    TOKEN_PRIVILEGES_ATTRIBUTES, TOKEN_QUERY,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::SystemInformation::{GetSystemDirectoryW, GetWindowsDirectoryW};
use windows::Win32::System::Threading::{
    CreateProcessW, CreateProcessWithTokenW, DeleteProcThreadAttributeList, GetCurrentProcess,
    GetExitCodeProcess, GetProcessInformation, GetProcessTimes, InitializeProcThreadAttributeList, IsProcessCritical,
    OpenProcess, OpenProcessToken, ProcessProtectionLevelInfo, QueryFullProcessImageNameW,
    ResumeThread, SetPriorityClass, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject, ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS,
    CREATE_NEW_CONSOLE, CREATE_PROCESS_LOGON_FLAGS, CREATE_SUSPENDED,
    CREATE_UNICODE_ENVIRONMENT, DETACHED_PROCESS, EXTENDED_STARTUPINFO_PRESENT,
    HIGH_PRIORITY_CLASS, IDLE_PRIORITY_CLASS, LPPROC_THREAD_ATTRIBUTE_LIST, NORMAL_PRIORITY_CLASS,
    PROCESS_ACCESS_RIGHTS, PROCESS_CREATE_PROCESS, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION,
    PROCESS_NAME_WIN32, PROCESS_PROTECTION_LEVEL_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SET_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, PROCESS_VM_READ,
    PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, PROTECTION_LEVEL_NONE, REALTIME_PRIORITY_CLASS,
    STARTUPINFOEXW, STARTUPINFOW,
};
use windows::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC,
    SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetShellWindow, GetWindowThreadProcessId, SW_SHOWNORMAL,
};

/// Chờ chương trình tự đóng sau khi được yêu cầu, trước khi hỏi người dùng có kết thúc ngay không.
const CLOSE_WAIT: Duration = Duration::from_secs(5);
/// Khởi động lại: tiến trình cũ có thể đóng chậm (đang ghi tệp, đang trong trình điều khiển); bản thay thế chờ sẵn.
const RESTART_WAIT: Duration = Duration::from_secs(30);
/// Nhìn tiến trình mới trong chừng này: sai lệnh, thiếu tệp… thì nó thoát ngay.
const RESTART_WATCH_MS: u32 = 1200;
/// Hạn chung để mọi tiến trình vừa bị kết thúc trong một lần gọi thoát hẳn.
const EXIT_WAIT: Duration = Duration::from_secs(3);
const GONE: &str = "procs.err.gone";
const CRITICAL: &str = "procs.err.critical";
const PPL: &str = "procs.err.ppl";
const SERVICE: &str = "procs.err.service";
const STILL_RUNNING: &str = "procs.err.still_running";
const STILL_OPEN: &str = "procs.err.still_open";

/// Vì sao không làm được. `code` để giao diện xử lý, không phải so chữ đã dịch: `gone` (đã thoát, hoặc PID nay là
/// tiến trình khác), `own` (của chính app này), `critical` (tiến trình Windows cần để chạy), `service` (chứa dịch vụ
/// Windows), `open` (đã được yêu cầu đóng nhưng chưa đóng, chưa bị kết thúc), `running` (hết giờ chờ mà chưa thoát), "" (lỗi khác). `text` = câu hiện cho người dùng.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fail {
    pub code: &'static str,
    pub text: String,
}

impl Fail {
    fn new(key: &str) -> Self {
        let code = match key {
            GONE => "gone",
            CRITICAL => "critical",
            SERVICE => "service",
            STILL_RUNNING => "running",
            STILL_OPEN => "open",
            _ => "",
        };
        Self { code, text: tr!(key) }
    }

    fn text(code: &'static str, text: String) -> Self {
        Self { code, text }
    }

    fn own(pid: u32) -> Self {
        let text = if pid == std::process::id() { tr!("procs.err.self") } else { tr!("procs.err.own_window") };
        Self::text("own", text)
    }
}

impl From<String> for Fail {
    fn from(text: String) -> Self {
        Self { code: "", text }
    }
}

/// Tiến trình người dùng chọn: PID kèm lúc bắt đầu (Unix ms) đúng như hàng đang hiện. Windows dùng lại PID, nên thiếu
/// hoặc lệch mốc này thì coi như tiến trình đó đã thoát.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct ProcRef {
    pub pid: u32,
    #[serde(default)]
    pub start_ms: i64,
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // Đóng handle do Windows cấp cho mô-đun này.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn open_process(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> windows::core::Result<Handle> {
    // PID và quyền truy cập được truyền theo giá trị.
    unsafe { OpenProcess(access, false, pid) }.map(Handle)
}

fn open_token(process: HANDLE, access: TOKEN_ACCESS_MASK) -> windows::core::Result<Handle> {
    let mut token = HANDLE::default();
    // Windows ghi handle token vào vùng nhớ cục bộ.
    unsafe { OpenProcessToken(process, access, &mut token) }?;
    Ok(Handle(token))
}

fn is_error(error: &Error, code: WIN32_ERROR) -> bool {
    error.code() == HRESULT::from_win32(code.0)
}

fn is_gone(error: &Error) -> bool {
    is_error(error, ERROR_INVALID_PARAMETER) || is_error(error, ERROR_NOT_FOUND)
}

/// `action` = khoá yml của việc đang làm.
fn action_error(action: &str, error: &Error) -> String {
    let action = tr!(action);
    if is_error(error, ERROR_ACCESS_DENIED) {
        tr!("procs.err.access_denied", action = action)
    } else {
        tr!("procs.err.win_code", action = action, code = format!("{:08X}", error.code().0 as u32))
    }
}

fn open_error(action: &str, error: &Error) -> Fail {
    if is_gone(error) {
        Fail::new(GONE)
    } else {
        action_error(action, error).into()
    }
}

/// Bật SeDebugPrivilege cho token ứng dụng nếu Windows cấp quyền này.
pub fn enable_debug_privilege() -> bool {
    enable_privilege(SE_DEBUG_NAME)
}

/// Bật một quyền (SeDebug, SeBackup, SeRestore…) cho token ứng dụng nếu token có quyền đó.
pub fn enable_privilege(name: PCWSTR) -> bool {
    set_privilege(name, true)
}

/// Bật / tắt một quyền có trong token ứng dụng.
pub fn set_privilege(name: PCWSTR, on: bool) -> bool {
    // Handle giả của tiến trình hiện tại không cần đóng.
    let Ok(token) = open_token(
        unsafe { GetCurrentProcess() },
        TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
    ) else {
        return false;
    };
    let mut luid = LUID::default();
    // Tên quyền là hằng UTF-16 và Windows ghi LUID vào biến cục bộ.
    if unsafe { LookupPrivilegeValueW(PCWSTR::null(), name, &mut luid) }.is_err() {
        return false;
    }
    let privileges = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: luid,
            Attributes: if on { SE_PRIVILEGE_ENABLED } else { TOKEN_PRIVILEGES_ATTRIBUTES(0) },
        }],
    };
    // Windows có thể báo thành công dù token không có quyền này; đọc mã lỗi ngay.
    unsafe {
        AdjustTokenPrivileges(token.0, false, Some(&privileges), 0, None, None).is_ok()
            && GetLastError() == ERROR_SUCCESS
    }
}

fn check_pid(pid: u32) -> Result<(), Fail> {
    match pid {
        0 | 4 => Err(Fail::new(CRITICAL)),
        pid if pid == std::process::id() => Err(Fail::own(pid)),
        _ => Ok(()),
    }
}

fn image_path(process: HANDLE) -> windows::core::Result<Vec<u16>> {
    let mut path = vec![0; 512];
    loop {
        let mut len = path.len() as u32;
        // Windows ghi tối đa len ký tự UTF-16 vào bộ đệm.
        match unsafe {
            QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &mut len,
            )
        } {
            Ok(()) => {
                path.truncate(len as usize);
                return Ok(path);
            }
            Err(error) if is_error(&error, ERROR_INSUFFICIENT_BUFFER) && path.len() < 32768 => {
                path.resize(path.len() * 2, 0);
            }
            Err(error) => return Err(error),
        }
    }
}

/// Trả về true khi đây là svchost của Windows (có thể đang chứa dịch vụ, xem `refuse_service_hosts`).
fn check_critical(process: HANDLE, pid: u32, path: &[u16]) -> Result<bool, Fail> {
    let path = String::from_utf16_lossy(path);
    let name = path.rsplit('\\').next().unwrap_or(&path);
    let block = trust::end_block(pid, name, &path);
    if matches!(block, "system" | "critical") {
        return Err(Fail::new(CRITICAL));
    }
    check_critical_state(process)?;
    Ok(block == "svchost")
}

fn check_critical_state(process: HANDLE) -> Result<(), Fail> {
    let mut critical = BOOL(0);
    // Cần xác nhận cờ hệ thống trước khi cho phép kết thúc.
    unsafe { IsProcessCritical(process, &mut critical) }
        .map_err(|e| action_error("procs.act.verify_critical", &e))?;
    if critical.as_bool() {
        return Err(Fail::new(CRITICAL));
    }
    Ok(())
}

fn is_protected(process: HANDLE) -> bool {
    let mut info = PROCESS_PROTECTION_LEVEL_INFORMATION::default();
    // Bộ đệm khớp với lớp ProcessProtectionLevelInfo.
    unsafe {
        GetProcessInformation(
            process,
            ProcessProtectionLevelInfo,
            (&mut info as *mut PROCESS_PROTECTION_LEVEL_INFORMATION).cast(),
            size_of_val(&info) as u32,
        )
        .is_ok()
            && info.ProtectionLevel != PROTECTION_LEVEL_NONE
    }
}

fn creation_time(process: HANDLE) -> windows::core::Result<u64> {
    let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
    // Windows ghi bốn mốc thời gian vào các biến cục bộ.
    unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) }?;
    Ok((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

fn wait_ms(deadline: Instant) -> u32 {
    deadline
        .saturating_duration_since(Instant::now())
        .as_nanos()
        .div_ceil(1_000_000) as u32
}

fn wait_exit(process: HANDLE, millis: u32) -> Result<bool, String> {
    // Handle có quyền đồng bộ và còn hiệu lực trong toàn bộ lần chờ.
    match unsafe { WaitForSingleObject(process, millis) } {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        _ => Err(action_error(
            "procs.act.wait_exit",
            &Error::from_thread(),
        )),
    }
}

/// Handle đang mở có đúng là tiến trình bắt đầu lúc `expected` (Unix ms) không. Trả về mốc FILETIME gốc.
fn check_started(process: HANDLE, expected: i64) -> Result<u64, Fail> {
    let created = creation_time(process).map_err(|err| action_error("procs.act.read_created", &err))?;
    if expected <= 0 || start_ms(created as i64) != expected {
        return Err(Fail::new(GONE));
    }
    Ok(created)
}

/// Tiến trình đã ghim bằng handle (PID không bị dùng lại) và đã qua mọi kiểm tra, trừ dịch vụ bên trong svchost.
struct Target {
    handle: Handle,
    image: Vec<u16>,
    created: u64,
    svchost: bool,
    /// Windows không cho mở với quyền kết thúc: lý do, chỉ báo sau khi các kiểm tra khác đã qua.
    denied: Option<String>,
}

impl Target {
    fn open(which: ProcRef) -> Result<Self, Fail> {
        let pid = which.pid;
        check_pid(pid)?;
        let query = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        let access = query | PROCESS_TERMINATE;
        let first = open_process(pid, access);
        let opened = match first {
            Err(ref err) if is_error(err, ERROR_ACCESS_DENIED) => {
                enable_debug_privilege();
                open_process(pid, access)
            }
            _ => first,
        };
        let (handle, denied) = match opened {
            Ok(handle) => (handle, None),
            Err(error) if is_error(&error, ERROR_ACCESS_DENIED) => {
                let handle = open_process(pid, query).map_err(|err| {
                    if open_process(pid, PROCESS_QUERY_LIMITED_INFORMATION)
                        .is_ok_and(|h| is_protected(h.0))
                    {
                        Fail::new(PPL)
                    } else {
                        open_error("procs.act.open_to_kill", &err)
                    }
                })?;
                (handle, Some(action_error("procs.act.open_to_kill", &error)))
            }
            Err(error) => return Err(open_error("procs.act.open_to_kill", &error)),
        };

        let created = check_started(handle.0, which.start_ms)?;
        if wait_exit(handle.0, 0)? {
            return Err(Fail::new(GONE));
        }
        if denied.is_some() && is_protected(handle.0) {
            return Err(Fail::new(PPL));
        }
        let image = image_path(handle.0)
            .map_err(|err| action_error("procs.act.read_name", &err))?;
        let svchost = check_critical(handle.0, pid, &image)?;
        Ok(Self { handle, image, created, svchost, denied })
    }

    /// Yêu cầu Windows kết thúc, không chờ. Đã tự thoát cũng là xong.
    fn terminate(&self) -> Result<(), Fail> {
        if let Some(denied) = &self.denied {
            return Err(denied.clone().into());
        }
        // Handle đã được kiểm tra và có quyền kết thúc.
        let Err(err) = (unsafe { TerminateProcess(self.handle.0, 1) }) else {
            return Ok(());
        };
        if wait_exit(self.handle.0, 0)? {
            return Ok(());
        }
        if is_error(&err, ERROR_ACCESS_DENIED) && is_protected(self.handle.0) {
            return Err(Fail::new(PPL));
        }
        Err(action_error("procs.act.kill", &err).into())
    }
}

/// Dịch vụ đang chạy trong từng tiến trình (`services::by_pid`).
type Hosted = Result<HashMap<u32, Vec<(String, String)>>, String>;

/// svchost đang chứa dịch vụ mà Windows cần (danh sách `CRITICAL`) thì không kết thúc; nêu tên các dịch vụ đó. Không hỏi
/// được trình quản lý dịch vụ thì từ chối mọi svchost.
fn host_block(hosted: &Hosted, pid: u32) -> Option<Fail> {
    let text = match hosted {
        Err(_) => tr!("procs.err.hosts_unknown"),
        Ok(map) => {
            let names: Vec<&str> = map
                .get(&pid)?
                .iter()
                .filter(|(name, _)| is_critical(name))
                .map(|(name, display)| if display.is_empty() { name.as_str() } else { display.as_str() })
                .collect();
            if names.is_empty() {
                return None;
            }
            let more = names.len().saturating_sub(3);
            let shown = names[..names.len() - more].join(", ");
            if more > 0 {
                tr!("procs.err.hosts_more", names = shown, n = more)
            } else {
                tr!("procs.err.hosts", names = shown)
            }
        }
    };
    Some(Fail::text("service", text))
}

const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
const STATUS_BUFFER_OVERFLOW: i32 = 0x8000_0005_u32 as i32;
const STATUS_BUFFER_TOO_SMALL: i32 = 0xC000_0023_u32 as i32;

fn nt_buffer(
    initial_bytes: usize,
    query: impl Fn(*mut c_void, u32, &mut u32) -> i32,
) -> Result<(Vec<usize>, usize), i32> {
    let mut bytes = initial_bytes;
    for _ in 0..6 {
        let mut buffer = vec![0usize; bytes.div_ceil(size_of::<usize>())];
        let len = size_of_val(buffer.as_slice());
        let mut used = 0;
        let status = query(buffer.as_mut_ptr().cast(), len as u32, &mut used);
        if status >= 0 && used as usize <= len {
            return Ok((buffer, used as usize));
        }
        if !matches!(
            status,
            STATUS_INFO_LENGTH_MISMATCH | STATUS_BUFFER_OVERFLOW | STATUS_BUFFER_TOO_SMALL
        ) {
            return Err(status);
        }
        bytes = (len * 2).max(used as usize);
        if bytes > 64 * 1024 * 1024 {
            break;
        }
    }
    Err(STATUS_BUFFER_TOO_SMALL)
}

#[repr(C)]
struct ProcessEntryPrefix {
    next: u32,
    thread_count: u32,
    private_working_set: i64,
    hard_fault_count: u32,
    thread_count_high_watermark: u32,
    cycle_time: u64,
    created: u64,
    user_time: i64,
    kernel_time: i64,
    image_name: UNICODE_STRING,
    base_priority: i32,
    pid: usize,
    ppid: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ProcessEntry {
    pid: u32,
    ppid: u32,
    created: u64,
    /// tên tệp là msedgewebview2.exe
    webview: bool,
}

/// Tên tệp của một mục có đúng là `name` (ASCII) không; vùng chữ phải nằm gọn trong bộ đệm.
fn image_is(buffer: &[usize], used: usize, text: &UNICODE_STRING, name: &str) -> bool {
    let len = usize::from(text.Length);
    let Some(start) = (text.Buffer.0 as usize).checked_sub(buffer.as_ptr() as usize) else {
        return false;
    };
    if len != name.len() * 2 || start % 2 != 0 || start > used || len > used - start {
        return false;
    }
    // Vị trí, độ dài và căn chỉnh đã được kiểm tra với phần Windows đã ghi.
    let chars = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u16>().add(start / 2), len / 2) };
    chars.iter().zip(name.bytes()).all(|(&c, n)| u8::try_from(c).is_ok_and(|c| c.eq_ignore_ascii_case(&n)))
}

fn process_snapshot() -> Result<Vec<ProcessEntry>, String> {
    let (buffer, used) = nt_buffer(512 * 1024, |ptr, len, used| {
        // Windows nhận bộ đệm được căn chỉnh và giới hạn theo len.
        unsafe { NtQuerySystemInformation(SystemProcessInformation, ptr, len, used).0 }
    })
    .map_err(|status| {
        tr!("procs.err.read_tree", status = format!("{:08X}", status as u32))
    })?;
    let invalid = || tr!("procs.err.bad_tree");
    let mut entries = Vec::new();
    let mut offset = 0;
    while offset + size_of::<ProcessEntryPrefix>() <= used {
        // Kiểm tra kích thước mục trước khi đọc; offset do Windows trả về tính theo byte.
        let entry = unsafe {
            buffer
                .as_ptr()
                .cast::<u8>()
                .add(offset)
                .cast::<ProcessEntryPrefix>()
                .read_unaligned()
        };
        entries.push(ProcessEntry {
            pid: entry.pid as u32,
            ppid: entry.ppid as u32,
            created: entry.created,
            webview: image_is(&buffer, used, &entry.image_name, WEBVIEW_EXE),
        });
        if entry.next == 0 {
            return Ok(entries);
        }
        if (entry.next as usize) < size_of::<ProcessEntryPrefix>() {
            break;
        }
        offset += entry.next as usize;
    }
    Err(invalid())
}

/// PID của app này và các tiến trình WebView2 đang vẽ cửa sổ của nó: kết thúc chúng thì cửa sổ trắng, không tự hồi.
/// Chỉ đi theo msedgewebview2.exe do app mở; trình gỡ cài đặt, Notepad… app mở ra vẫn kết thúc được.
fn own_pids(entries: &[ProcessEntry], me: u32) -> HashSet<u32> {
    let mut own = HashSet::from([me]);
    let mut queue: Vec<ProcessEntry> = entries.iter().filter(|e| e.pid == me).copied().collect();
    while let Some(parent) = queue.pop() {
        for e in entries {
            if e.webview && e.ppid == parent.pid && e.created >= parent.created && own.insert(e.pid) {
                queue.push(*e);
            }
        }
    }
    own
}

/// Tiến trình con còn chạy sau khi kết thúc cả cây, kèm lý do (`code` như `Fail`).
#[derive(Debug, Clone, Serialize)]
pub struct Left {
    pub pid: u32,
    pub code: &'static str,
    pub error: String,
}

/// Kết quả của một tiến trình được chọn.
#[derive(Debug, Clone)]
pub struct Ended {
    pub pid: u32,
    pub result: Result<(), Fail>,
    pub left: Vec<Left>,
}

struct Job {
    entry: ProcessEntry,
    /// vị trí trong kết quả: chính nó (gốc) hoặc gốc của cây chứa nó
    root: usize,
    child: bool,
    target: Target,
}

/// Số lần đọc danh sách tiến trình để tìm con của một cây (con có thể sinh thêm con trong lúc đang kết thúc).
const TREE_ROUNDS: usize = 3;

/// Kết thúc các tiến trình được chọn (kèm mọi tiến trình con nếu `tree`) trong một lượt: mở và kiểm tra tất cả trước,
/// yêu cầu kết thúc từ gốc xuống mà không chờ từng cái, rồi chờ chung một hạn. Tiến trình con thường tự thoát theo cha,
/// nên đã kiểm tra xong mà tự thoát cũng là xong.
///
/// `ask` = yêu cầu các cửa sổ của chúng đóng trước. Quá `CLOSE_WAIT` mà chương trình chưa đóng thì nó và các tiến trình phụ
/// của nó được để yên, trả về mã `open`; các chương trình khác vẫn được kết thúc.
pub fn kill_all(list: &[ProcRef], tree: bool, ask: bool) -> Vec<Ended> {
    let mut seen_pid = HashSet::new();
    let list: Vec<ProcRef> = list.iter().filter(|r| seen_pid.insert(r.pid)).copied().collect();
    let entries = match process_snapshot() {
        Ok(entries) => entries,
        // Không biết tiến trình nào của app này thì không kết thúc gì.
        Err(e) => {
            return list.iter().map(|r| Ended { pid: r.pid, result: Err(e.clone().into()), left: Vec::new() }).collect();
        }
    };
    let me = std::process::id();
    let own = own_pids(&entries, me);
    let mut out: Vec<Ended> = Vec::with_capacity(list.len());
    let mut jobs: Vec<Job> = Vec::new();
    for which in &list {
        let opened = if own.contains(&which.pid) { Err(Fail::own(which.pid)) } else { Target::open(*which) };
        let result = opened.map(|target| {
            let entry = ProcessEntry { pid: which.pid, ppid: 0, created: target.created, webview: false };
            jobs.push(Job { entry, root: out.len(), child: false, target });
        });
        out.push(Ended { pid: which.pid, result, left: Vec::new() });
    }
    // Cha trước con: tiến trình giám sát không kịp mở lại con vừa bị kết thúc.
    jobs.sort_by_key(|j| j.entry.created);
    let mut known: HashSet<(u32, u64)> = jobs.iter().map(|j| (j.entry.pid, j.entry.created)).collect();
    if ask {
        let open = close_windows(&jobs, &entries);
        jobs.retain(|job| {
            let keep = !open.contains(&job.entry.pid);
            if !keep {
                report(job, Fail::new(STILL_OPEN), &mut out);
            }
            keep
        });
    }
    end_jobs(&mut jobs, &mut out);

    if tree {
        for _ in 0..TREE_ROUNDS {
            // Đọc lại sau khi cha đã nhận lệnh: thấy cả con vừa sinh ra trong lúc đó.
            let entries = match process_snapshot() {
                Ok(entries) => entries,
                Err(e) => {
                    let failed = |j: &Job| Left { pid: j.entry.pid, code: "", error: e.clone() };
                    jobs.iter().filter(|j| !j.child).for_each(|j| out[j.root].left.push(failed(j)));
                    break;
                }
            };
            let own = own_pids(&entries, me);
            let mut found = open_children(&jobs, &entries, &own, &mut known, &mut out);
            if found.is_empty() {
                break;
            }
            end_jobs(&mut found, &mut out);
            jobs.append(&mut found);
        }
    }

    let deadline = Instant::now() + EXIT_WAIT;
    for job in &jobs {
        let fail = match wait_exit(job.target.handle.0, wait_ms(deadline)) {
            Ok(true) => continue,
            Ok(false) => Fail::new(STILL_RUNNING),
            Err(e) => e.into(),
        };
        report(job, fail, &mut out);
    }
    out
}

/// Yêu cầu các cửa sổ đóng rồi chờ. Trả về PID của các chương trình chưa đóng và các tiến trình phụ của chúng (cùng exe,
/// hoặc là con cháu) trong danh sách.
fn close_windows(jobs: &[Job], entries: &[ProcessEntry]) -> HashSet<u32> {
    // Không đủ quyền thì cũng không gửi được yêu cầu: để lỗi quyền được báo ở bước kết thúc.
    let pids = jobs.iter().filter(|j| j.target.denied.is_none()).map(|j| j.entry.pid).collect();
    let asked = win_close::ask(&pids, shell_pid());
    let deadline = Instant::now() + CLOSE_WAIT;
    let open: Vec<&Job> = jobs
        .iter()
        .filter(|j| asked.contains(&j.entry.pid) && wait_exit(j.target.handle.0, wait_ms(deadline)) != Ok(true))
        .collect();
    let running = |j: &&Job| wait_exit(j.target.handle.0, 0) != Ok(true);
    let related = |j: &&Job| {
        open.iter().any(|o| o.target.image == j.target.image || is_descendant(entries, j.entry.pid, o.entry.pid))
    };
    jobs.iter().filter(related).filter(running).map(|j| j.entry.pid).collect()
}

/// `pid` là `ancestor` hoặc con cháu của nó.
fn is_descendant(entries: &[ProcessEntry], pid: u32, ancestor: u32) -> bool {
    let find = |pid: u32| entries.iter().find(|e| e.pid == pid);
    let mut cur = find(pid);
    for _ in 0..32 {
        let Some(e) = cur else { return false };
        if e.pid == ancestor {
            return true;
        }
        // PID cha có thể đã được dùng lại: cha phải sinh trước con
        cur = find(e.ppid).filter(|parent| parent.created <= e.created);
    }
    false
}

fn report(job: &Job, fail: Fail, out: &mut [Ended]) {
    let ended = &mut out[job.root];
    if job.child {
        ended.left.push(Left { pid: job.entry.pid, code: fail.code, error: fail.text });
    } else {
        ended.result = Err(fail);
    }
}

/// Yêu cầu kết thúc theo đúng thứ tự trong danh sách. Cái nào không được thì ghi lý do và bỏ khỏi danh sách.
fn end_jobs(jobs: &mut Vec<Job>, out: &mut [Ended]) {
    // Hỏi trình quản lý dịch vụ SAU khi mọi handle đã mở, nên PID không thể đổi chủ giữa chừng.
    let hosted = jobs.iter().any(|j| j.target.svchost).then(services::by_pid);
    jobs.retain(|job| {
        let block = hosted.as_ref().filter(|_| job.target.svchost).and_then(|h| host_block(h, job.entry.pid));
        let result = block.map_or_else(|| job.target.terminate(), Err);
        result.map_err(|fail| report(job, fail, out)).is_ok()
    });
}

/// Mở mọi tiến trình con (mọi tầng) của các tiến trình đã kết thúc, từ trên xuống. Handle của cha còn giữ nên PID của nó
/// chưa bị dùng lại; con phải sinh sau cha. Không đi vào app này.
fn open_children(
    jobs: &[Job],
    entries: &[ProcessEntry],
    own: &HashSet<u32>,
    known: &mut HashSet<(u32, u64)>,
    out: &mut [Ended],
) -> Vec<Job> {
    let mut by_parent: HashMap<u32, Vec<&ProcessEntry>> = HashMap::new();
    for entry in entries {
        by_parent.entry(entry.ppid).or_default().push(entry);
    }
    let mut queue: Vec<(ProcessEntry, usize)> = jobs.iter().map(|j| (j.entry, j.root)).collect();
    let mut found = Vec::new();
    let mut index = 0;
    while let Some(&(parent, root)) = queue.get(index) {
        index += 1;
        for child in by_parent.get(&parent.pid).into_iter().flatten() {
            if child.created <= parent.created || !known.insert((child.pid, child.created)) {
                continue;
            }
            let opened = if own.contains(&child.pid) {
                Err(Fail::own(child.pid))
            } else {
                Target::open(ProcRef { pid: child.pid, start_ms: start_ms(child.created as i64) })
            };
            match opened {
                Ok(target) => {
                    queue.push((**child, root));
                    found.push(Job { entry: **child, root, child: true, target });
                }
                // Con đã thoát trước: cháu của nó vẫn cần kết thúc.
                Err(fail) if fail.code == "gone" => queue.push((**child, root)),
                Err(fail) => out[root].left.push(Left { pid: child.pid, code: fail.code, error: fail.text }),
            }
        }
    }
    found
}

fn command_line(process: HANDLE) -> Result<Vec<u16>, String> {
    let (buffer, used) = nt_buffer(1024, |ptr, len, used| {
        // Windows ghi UNICODE_STRING cùng nội dung vào cùng bộ đệm.
        unsafe {
            NtQueryInformationProcess(process, ProcessCommandLineInformation, ptr, len, used).0
        }
    })
    .map_err(|status| {
        tr!("procs.err.read_cmdline", status = format!("{:08X}", status as u32))
    })?;
    let invalid = || tr!("procs.err.bad_cmdline");
    if used < size_of::<UNICODE_STRING>() {
        return Err(invalid());
    }
    // Bộ đệm căn chỉnh theo con trỏ và có đủ chỗ cho phần đầu.
    let text = unsafe { &*buffer.as_ptr().cast::<UNICODE_STRING>() };
    let start = (text.Buffer.0 as usize)
        .checked_sub(buffer.as_ptr() as usize)
        .ok_or_else(invalid)?;
    let len = usize::from(text.Length);
    if len == 0 || len % 2 != 0 || start % 2 != 0 || start > used || len > used - start {
        return Err(invalid());
    }
    // Đọc qua bộ đệm gốc sau khi kiểm tra vị trí, độ dài và căn chỉnh.
    let command = unsafe {
        std::slice::from_raw_parts(buffer.as_ptr().cast::<u16>().add(start / 2), len / 2)
    };
    if command.contains(&0) {
        return Err(invalid());
    }
    let mut copy = command.to_vec();
    copy.push(0);
    Ok(copy)
}

fn token_number(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> windows::core::Result<u32> {
    let mut value = 0u32;
    let mut used = 0;
    // Các lớp thông tin truyền vào đây đều trả về một DWORD.
    unsafe {
        GetTokenInformation(
            token,
            class,
            Some((&mut value as *mut u32).cast()),
            4,
            &mut used,
        )
    }?;
    Ok(value)
}

struct TokenSid(Box<[usize; 16]>);

impl TokenSid {
    fn read(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> windows::core::Result<Self> {
        let mut buffer = Box::new([0usize; 16]);
        let mut used = 0;
        // TokenUser và TokenIntegrityLevel đều chứa một SID_AND_ATTRIBUTES và SID đi kèm.
        unsafe {
            GetTokenInformation(
                token,
                class,
                Some(buffer.as_mut_ptr().cast()),
                size_of_val(buffer.as_ref()) as u32,
                &mut used,
            )
        }?;
        Ok(Self(buffer))
    }

    fn get(&self) -> PSID {
        // Địa chỉ SID do Windows ghi vẫn còn hiệu lực trong Box.
        unsafe { (*self.0.as_ptr().cast::<SID_AND_ATTRIBUTES>()).Sid }
    }

    fn is(&self, kind: windows::Win32::Security::WELL_KNOWN_SID_TYPE) -> bool {
        // SID đã được Windows điền và còn hiệu lực.
        unsafe { IsWellKnownSid(self.get(), kind) }.as_bool()
    }

    fn matches(&self, other: &Self) -> bool {
        // Cả hai SID đều còn hiệu lực trong bộ đệm riêng.
        unsafe { EqualSid(self.get(), other.get()) }.is_ok()
    }
}

const SANDBOXED: &str = "procs.err.restart_sandboxed";

fn is_restricted(token: HANDLE) -> windows::core::Result<bool> {
    // FALSE cũng là kết quả bình thường. Xoá lỗi cũ để phân biệt với lỗi truy vấn token.
    unsafe { SetLastError(ERROR_SUCCESS) };
    match unsafe { IsTokenRestricted(token) } {
        Ok(()) => Ok(true),
        Err(err) if is_error(&err, ERROR_SUCCESS) => Ok(false),
        Err(err) => Err(err),
    }
}

fn equivalent_access(left: HANDLE, right: HANDLE) -> windows::core::Result<bool> {
    // IsTokenRestricted chỉ xét danh sách SID hạn chế. Token còn có thể đã mất nhóm hoặc đặc quyền.
    // NtCompareTokens so sánh quyền truy cập của cả hai token và được ntdll xuất theo tên.
    type Compare = unsafe extern "system" fn(HANDLE, HANDLE, *mut u8) -> NTSTATUS;
    unsafe {
        let module = GetModuleHandleW(w!("ntdll.dll"))?;
        let address =
            GetProcAddress(module, s!("NtCompareTokens")).ok_or_else(Error::from_thread)?;
        let compare = std::mem::transmute::<unsafe extern "system" fn() -> isize, Compare>(address);
        let mut equal = 0;
        compare(left, right, &mut equal).ok()?;
        Ok(equal != 0)
    }
}

struct Identity {
    token: Handle,
    session: u32,
    user: TokenSid,
    elevated: bool,
    integrity: TokenSid,
    sandboxed: bool,
    ui_access: u32,
}

impl Identity {
    fn read(token: Handle) -> windows::core::Result<Self> {
        Ok(Self {
            session: token_number(token.0, TokenSessionId)?,
            user: TokenSid::read(token.0, TokenUser)?,
            elevated: token_number(token.0, TokenElevation)? != 0,
            integrity: TokenSid::read(token.0, TokenIntegrityLevel)?,
            sandboxed: token_number(token.0, TokenIsAppContainer)? != 0 || is_restricted(token.0)?,
            ui_access: token_number(token.0, TokenUIAccess)?,
            token,
        })
    }

    fn verify(&self, actual: &Self) -> Result<(), String> {
        if self.sandboxed
            || actual.sandboxed
            || !self.integrity.matches(&actual.integrity)
            || self.ui_access != actual.ui_access
        {
            return Err(tr!(SANDBOXED));
        }
        if self.session != actual.session
            || self.elevated != actual.elevated
            || !self.user.matches(&actual.user)
        {
            return Err(tr!("procs.err.restart_denied"));
        }
        if !equivalent_access(self.token.0, actual.token.0)
            .map_err(|err| action_error("procs.act.read_token", &err))?
        {
            return Err(tr!(SANDBOXED));
        }
        Ok(())
    }
}

/// Kiểu quyền của tiến trình này (TOKEN_ELEVATION_TYPE): 1 = không tách quyền, 2 = Admin qua UAC, 3 = quyền thường.
pub(crate) fn own_elevation_type() -> Option<u32> {
    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.ok()?;
    let v = token_number(token, TokenElevationType).ok();
    let _ = unsafe { CloseHandle(token) };
    v
}

/// PID của Explorer đang giữ màn hình nền (cửa sổ shell); dùng cả ở elevate.rs.
pub(crate) fn shell_pid() -> Option<u32> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

fn desktop_token(
    process: HANDLE,
    identity: &Identity,
    access: TOKEN_ACCESS_MASK,
) -> Result<Handle, String> {
    let token = open_token(process, access | TOKEN_QUERY)
        .map_err(|err| action_error("procs.act.open_explorer_token", &err))?;
    let desktop =
        Identity::read(token).map_err(|err| action_error("procs.act.read_token", &err))?;
    identity.verify(&desktop)?;
    if desktop.elevated
        || !desktop.integrity.is(WinMediumLabelSid)
    {
        return Err(tr!("procs.err.no_shell_token"));
    }
    Ok(desktop.token)
}

fn shell_host(identity: &Identity) -> Result<(u32, Handle), String> {
    let path = windows_directory(GetSystemDirectoryW)?.join("sihost.exe");
    for entry in process_snapshot()? {
        let Ok(process) = open_process(entry.pid, PROCESS_QUERY_LIMITED_INFORMATION) else {
            continue;
        };
        let Ok(image) = image_path(process.0) else {
            continue;
        };
        if OsString::from_wide(&image).eq_ignore_ascii_case(path.as_os_str())
            && desktop_token(process.0, identity, TOKEN_QUERY).is_ok()
        {
            return Ok((entry.pid, process));
        }
    }
    Err(tr!("procs.err.no_shell_token"))
}

/// Mọi chuỗi UTF-16 đều kết thúc bằng NUL; `env` là khối môi trường kết thúc bằng hai NUL.
struct LaunchCommand {
    image: Vec<u16>,
    command: Vec<u16>,
    dir: Vec<u16>,
    env: Vec<u16>,
}

/// Môi trường mặc định của người dùng, đọc lại từ registry.
fn user_environment(token: HANDLE) -> Result<Vec<u16>, String> {
    let mut block = std::ptr::null_mut();
    unsafe { CreateEnvironmentBlock(&mut block, Some(token), false) }
        .map_err(|err| action_error("procs.act.prepare_restart", &err))?;
    let text = block.cast_const().cast::<u16>();
    let mut len = 0;
    // Windows luôn kết thúc khối bằng hai NUL liền nhau.
    let env = unsafe {
        while *text.add(len) != 0 || *text.add(len + 1) != 0 {
            len += 1;
        }
        std::slice::from_raw_parts(text, len + 2).to_vec()
    };
    let _ = unsafe { DestroyEnvironmentBlock(block) };
    Ok(env)
}

impl LaunchCommand {
    /// `desktop` = token của Explorer khi chính nó được khởi động lại: dùng môi trường mới đọc từ registry, như khi Windows
    /// tự mở lại Explorer. Còn lại giữ đúng thư mục làm việc và môi trường của tiến trình cũ; không đọc được hoặc thư mục
    /// không còn thì dừng ở đây, tiến trình cũ vẫn chạy.
    fn read(target: &Target, pid: u32, desktop: Option<HANDLE>) -> Result<Self, String> {
        let command = command_line(target.handle.0)?;
        let (mut dir, env) = if let Some(token) = desktop {
            let exe = PathBuf::from(OsString::from_wide(&target.image));
            let parent = exe.parent().ok_or_else(|| tr!("procs.err.no_parent"))?;
            let dir = std::os::windows::ffi::OsStrExt::encode_wide(parent.as_os_str()).collect();
            (dir, user_environment(token)?)
        } else {
            // Handle của `target` còn mở nên PID này vẫn là tiến trình đó.
            let params = open_process(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ)
                .ok()
                .and_then(|process| proc_params::read(process.0))
                .ok_or_else(|| tr!("procs.err.restart_params"))?;
            let dir = PathBuf::from(OsString::from_wide(&params.dir));
            if !dir.is_dir() {
                return Err(tr!("procs.err.restart_dir", dir = dir.display()));
            }
            (params.dir, params.env)
        };
        dir.push(0);
        let mut image = target.image.clone();
        image.push(0);
        Ok(Self { image, command, dir, env })
    }

    fn create(
        &self,
        startup: *const STARTUPINFOW,
        flags: PROCESS_CREATION_FLAGS,
    ) -> windows::core::Result<PROCESS_INFORMATION> {
        let mut command = self.command.clone();
        let mut info = PROCESS_INFORMATION::default();
        // Windows có thể sửa dòng lệnh, kể cả khi lần tạo này thất bại.
        unsafe {
            CreateProcessW(
                PCWSTR(self.image.as_ptr()),
                Some(PWSTR(command.as_mut_ptr())),
                None,
                None,
                false,
                flags | CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT,
                Some(self.env.as_ptr().cast()),
                PCWSTR(self.dir.as_ptr()),
                startup,
                &mut info,
            )
        }?;
        Ok(info)
    }

    fn with_parent(&self, pid: u32, identity: &Identity) -> Result<PROCESS_INFORMATION, String> {
        let fail = |err: Error| action_error("procs.act.prepare_restart", &err);
        let parent = open_process(
            pid,
            PROCESS_CREATE_PROCESS | PROCESS_QUERY_LIMITED_INFORMATION,
        )
        .map_err(fail)?;
        desktop_token(parent.0, identity, TOKEN_QUERY)?;
        let mut bytes = 0;
        // Lần đầu chỉ hỏi kích thước danh sách; Windows trả ERROR_INSUFFICIENT_BUFFER.
        unsafe { InitializeProcThreadAttributeList(None, 1, None, &mut bytes) }.ok();
        if bytes == 0 {
            return Err(fail(Error::from_thread()));
        }
        let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
        let attrs = LPPROC_THREAD_ATTRIBUTE_LIST(storage.as_mut_ptr().cast());
        unsafe { InitializeProcThreadAttributeList(Some(attrs), 1, None, &mut bytes) }
            .map_err(fail)?;
        // Giữ cả handle cha và bộ nhớ danh sách đến khi CreateProcessW trả về.
        let result = unsafe {
            UpdateProcThreadAttribute(
                attrs,
                0,
                PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize,
                Some((&raw const parent.0).cast()),
                size_of::<HANDLE>(),
                None,
                None,
            )
        }
        .and_then(|()| {
            let startup = STARTUPINFOEXW {
                StartupInfo: STARTUPINFOW {
                    cb: size_of::<STARTUPINFOEXW>() as u32,
                    ..Default::default()
                },
                lpAttributeList: attrs,
            };
            // Explorer không có console để kế thừa. Chương trình console cần console mới để khởi tạo.
            self.create((&raw const startup).cast(), EXTENDED_STARTUPINFO_PRESENT | CREATE_NEW_CONSOLE)
        });
        unsafe { DeleteProcThreadAttributeList(attrs) };
        result.map_err(fail)
    }

    fn with_token(
        &self,
        shell: u32,
        identity: &Identity,
        startup: &STARTUPINFOW,
    ) -> Result<PROCESS_INFORMATION, String> {
        // Giới hạn riêng của CreateProcessWithTokenW; đường tạo qua tiến trình cha nhận dòng lệnh dài hơn.
        if self.command.len() > 1025 {
            return Err(tr!("procs.err.cmdline_too_long"));
        }
        let shell = open_process(shell, PROCESS_QUERY_LIMITED_INFORMATION)
            .map_err(|err| action_error("procs.act.open_explorer", &err))?;
        let token = desktop_token(shell.0, identity, TOKEN_DUPLICATE)?;
        let mut primary = HANDLE::default();
        unsafe {
            DuplicateTokenEx(
                token.0,
                TOKEN_ASSIGN_PRIMARY | TOKEN_DUPLICATE | TOKEN_QUERY,
                None,
                SecurityImpersonation,
                TokenPrimary,
                &mut primary,
            )
        }
        .map_err(|err| action_error("procs.act.dup_explorer_token", &err))?;
        let primary = Handle(primary);
        let mut command = self.command.clone();
        let mut info = PROCESS_INFORMATION::default();
        unsafe {
            CreateProcessWithTokenW(
                primary.0,
                CREATE_PROCESS_LOGON_FLAGS(0),
                PCWSTR(self.image.as_ptr()),
                Some(PWSTR(command.as_mut_ptr())),
                CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT,
                Some(self.env.as_ptr().cast()),
                PCWSTR(self.dir.as_ptr()),
                startup,
                &mut info,
            )
        }
        .map_err(|err| action_error("procs.act.prepare_restart", &err))?;
        Ok(info)
    }
}

// Tiến trình dự phòng chưa chạy mã ứng dụng. Nếu bỏ qua hoặc gặp lỗi, huỷ và đóng cả hai handle.
struct Replacement {
    info: PROCESS_INFORMATION,
    suspended: bool,
}

impl Drop for Replacement {
    fn drop(&mut self) {
        unsafe {
            if self.suspended {
                let _ = TerminateProcess(self.info.hProcess, 1);
            }
            let _ = CloseHandle(self.info.hThread);
            let _ = CloseHandle(self.info.hProcess);
        }
    }
}

impl Replacement {
    fn resume(mut self) -> Result<u32, String> {
        self.start()?;
        Ok(self.info.dwProcessId)
    }

    /// Cho chạy rồi nhìn một lúc ngắn: thoát ngay với mã khác 0 là chương trình không chạy lại được.
    fn resume_and_watch(mut self) -> Result<Restarted, Fail> {
        self.start()?;
        let pid = self.info.dwProcessId;
        if !wait_exit(self.info.hProcess, RESTART_WATCH_MS)? {
            return Ok(Restarted { pid, exited: false });
        }
        let mut code = 0;
        unsafe { GetExitCodeProcess(self.info.hProcess, &mut code) }
            .map_err(|err| action_error("procs.act.wait_exit", &err))?;
        if code == 0 {
            return Ok(Restarted { pid, exited: true });
        }
        // mã lỗi của Windows (0xC0000135…) quen viết dạng hex
        let code = if code > 0xFFFF { format!("0x{code:08X}") } else { code.to_string() };
        Err(tr!("procs.err.restart_died", code = code).into())
    }

    fn start(&mut self) -> Result<(), String> {
        if unsafe { ResumeThread(self.info.hThread) } == u32::MAX {
            return Err(action_error(
                "procs.act.resume_restart",
                &Error::from_thread(),
            ));
        }
        self.suspended = false;
        Ok(())
    }

    fn resume_unless_shell_recovers(
        self,
        old_pid: u32,
        identity: &Identity,
    ) -> Result<u32, String> {
        let deadline = Instant::now() + EXIT_WAIT;
        loop {
            if let Some(pid) = shell_pid().filter(|&pid| pid != old_pid) {
                // Explorer mới có thể chưa sẵn sàng hoặc đã thoát. Chỉ bỏ bản dự phòng khi đã xác minh.
                if open_process(pid, PROCESS_QUERY_LIMITED_INFORMATION).is_ok_and(|shell| {
                    desktop_token(shell.0, identity, TOKEN_QUERY).is_ok()
                        && shell_pid() == Some(pid)
                }) {
                    return Ok(pid);
                }
            }
            if Instant::now() >= deadline {
                return self.resume();
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Tiến trình mới sau khi khởi động lại. `exited` = nó đã tự đóng bình thường ngay (mã 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Restarted {
    pub pid: u32,
    pub exited: bool,
}

/// Khởi động lại với dòng lệnh, thư mục làm việc, môi trường, người dùng, phiên và mức nâng quyền của tiến trình cũ.
/// `ask` = yêu cầu cửa sổ của nó đóng trước; chưa đóng thì trả về mã `open`, chưa kết thúc gì.
pub fn restart(which: ProcRef, ask: bool) -> Result<Restarted, Fail> {
    let pid = which.pid;
    check_pid(pid)?;
    if own_pids(&process_snapshot()?, std::process::id()).contains(&pid) {
        return Err(Fail::own(pid));
    }
    let mut session = 0;
    if unsafe { ProcessIdToSessionId(pid, &mut session) }.is_ok() && session == 0 {
        return Err(Fail::new(SERVICE));
    }
    let target = Target::open(which)?;
    // svchost chỉ chạy được khi trình quản lý dịch vụ mở nó.
    if target.svchost {
        return Err(Fail::new(SERVICE));
    }
    let token_error = |err: Error| action_error("procs.act.read_token", &err);
    let shell = shell_pid();
    let is_shell = shell == Some(pid);
    let access = if is_shell { TOKEN_QUERY | TOKEN_DUPLICATE } else { TOKEN_QUERY };
    let target_token = open_token(target.handle.0, access).map_err(token_error)?;
    let identity = Identity::read(target_token).map_err(token_error)?;
    if identity.session == 0 || identity.user.is(WinLocalSystemSid) {
        return Err(Fail::new(SERVICE));
    }
    if identity.sandboxed {
        return Err(Fail::new(SANDBOXED));
    }
    let current = open_token(unsafe { GetCurrentProcess() }, TOKEN_QUERY).map_err(token_error)?;
    let current = Identity::read(current).map_err(token_error)?;
    if current.session != identity.session {
        return Err(Fail::new("procs.err.other_session"));
    }
    // Chỉ desktop mức Medium mới có thể cung cấp đường khởi chạy thay thế.
    let plain_allowed = match identity.verify(&current) {
        Ok(()) => true,
        Err(err) if identity.elevated || !identity.integrity.is(WinMediumLabelSid) => return Err(err.into()),
        Err(_) => false,
    };
    if identity.elevated && is_shell {
        return Err(Fail::new("procs.err.restart_denied"));
    }

    let command = LaunchCommand::read(&target, pid, is_shell.then_some(identity.token.0))?;
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let plain = || {
        command
            .create(&startup, PROCESS_CREATION_FLAGS(0))
            .map_err(|err| action_error("procs.act.prepare_restart", &err))
    };
    let info = if identity.elevated {
        plain()?
    } else {
        let desktop = shell
            .ok_or_else(|| tr!("procs.err.no_shell_token"))
            .and_then(|shell| {
                let preferred = if is_shell {
                    // Ghim PID sihost bằng handle đã kiểm tra trong suốt lúc mở quyền tạo con.
                    shell_host(&identity)
                        .and_then(|(pid, _host)| command.with_parent(pid, &identity))
                } else {
                    command.with_parent(shell, &identity)
                };
                preferred.or_else(|parent_error| {
                    command
                        .with_token(shell, &identity, &startup)
                        .map_err(|token_error| {
                            tr!(
                                "procs.err.desktop_launch",
                                parent = parent_error,
                                token = token_error
                            )
                        })
                })
            });
        match desktop {
            Err(_) if plain_allowed => plain()?,
            result => result?,
        }
    };
    let replacement = Replacement {
        info,
        suspended: true,
    };
    if is_shell {
        desktop_token(replacement.info.hProcess, &identity, TOKEN_QUERY)?;
    } else {
        let child_token =
            open_token(replacement.info.hProcess, TOKEN_QUERY).map_err(token_error)?;
        identity.verify(&Identity::read(child_token).map_err(token_error)?)?;
    }
    if ask
        && win_close::ask(&HashSet::from([pid]), shell).contains(&pid)
        && !wait_exit(target.handle.0, wait_ms(Instant::now() + CLOSE_WAIT))?
    {
        return Err(Fail::new(STILL_OPEN));
    }
    target.terminate()?;
    if !wait_exit(target.handle.0, wait_ms(Instant::now() + RESTART_WAIT))? {
        return Err(Fail::text("running", tr!("procs.err.restart_slow")));
    }
    if is_shell {
        return Ok(Restarted { pid: replacement.resume_unless_shell_recovers(pid, &identity)?, exited: false });
    }
    replacement.resume_and_watch()
}

pub fn set_priority(which: ProcRef, level: &str) -> Result<(), Fail> {
    let priority = match level {
        "idle" => IDLE_PRIORITY_CLASS,
        "below" => BELOW_NORMAL_PRIORITY_CLASS,
        "normal" => NORMAL_PRIORITY_CLASS,
        "above" => ABOVE_NORMAL_PRIORITY_CLASS,
        "high" => HIGH_PRIORITY_CLASS,
        "realtime" => REALTIME_PRIORITY_CLASS,
        _ => return Err(Fail::new("procs.err.bad_priority")),
    };
    let process = open_process(which.pid, PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION)
        .map_err(|err| open_error("procs.act.open_priority", &err))?;
    check_started(process.0, which.start_ms)?;
    // Handle có quyền đổi thông tin tiến trình và mức ưu tiên là hằng Win32.
    unsafe { SetPriorityClass(process.0, priority) }
        .map_err(|err| action_error("procs.act.set_priority", &err).into())
}

fn windows_directory(get: unsafe fn(Option<&mut [u16]>) -> u32) -> Result<PathBuf, String> {
    let mut path = vec![0u16; 260];
    loop {
        // Hàm Win32 nhận độ dài của vùng nhớ và trả kích thước cần nếu thiếu chỗ.
        let len = unsafe { get(Some(&mut path)) } as usize;
        if len == 0 {
            return Err(action_error(
                "procs.act.windows_dir",
                &Error::from_thread(),
            ));
        }
        if len < path.len() {
            return Ok(PathBuf::from(OsString::from_wide(&path[..len])));
        }
        path.resize(len + 1, 0);
    }
}

/// `action` = khoá yml của việc đang làm.
fn io_error(action: &str, err: &std::io::Error) -> String {
    let action = tr!(action);
    if err.kind() == std::io::ErrorKind::PermissionDenied {
        tr!("procs.err.access_denied", action = action)
    } else {
        tr!("procs.err.sys_code", action = action, code = err.raw_os_error().unwrap_or(-1))
    }
}

fn checked_path(path: &str) -> Result<&Path, String> {
    if path.is_empty() || path.contains(['\0', '"']) {
        return Err(tr!("procs.err.bad_path"));
    }
    let path = Path::new(path);
    path.metadata()
        .map_err(|err| io_error("procs.act.access_path", &err))?;
    Ok(path)
}

pub fn open_location(path: &str) -> Result<(), String> {
    checked_path(path)?;
    let explorer = windows_directory(GetWindowsDirectoryW)?.join("explorer.exe");
    Command::new(explorer)
        .raw_arg(format!("/select,\"{path}\""))
        .creation_flags(DETACHED_PROCESS.0)
        .spawn()
        .map_err(|err| io_error("procs.act.open_location", &err))?;
    Ok(())
}

pub fn properties(path: &str) -> Result<(), String> {
    checked_path(path)?;
    let file: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    // Shell có thể dùng COM; giữ nguyên apartment nếu luồng đã khởi tạo kiểu khác.
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if com.is_err() && com != RPC_E_CHANGED_MODE {
        return Err(action_error(
            "procs.act.init_com",
            &Error::from_hresult(com),
        ));
    }

    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("properties"),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // Chuỗi UTF-16 và cấu trúc còn hiệu lực trong lúc gửi yêu cầu tới Shell.
    let result = unsafe { ShellExecuteExW(&mut info) };
    if com.is_ok() {
        // Cân bằng cả S_OK và S_FALSE trên đúng luồng khởi tạo.
        unsafe { CoUninitialize() };
    }
    result.map_err(|err| action_error("procs.act.properties", &err))
}

#[cfg(test)]
mod restart_tests {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use std::process::Stdio;
    use windows::Win32::System::Threading::CREATE_NO_WINDOW;

    #[test]
    fn machine_restart_accepts_the_original_exiting_on_its_own() {
        // Giữ stdin mở để cmd chờ đến khi đã lấy được handle và thời điểm tạo.
        let cmd = windows_directory(GetSystemDirectoryW).unwrap().join("cmd.exe");
        let mut child = Command::new(cmd)
            .args(["/d", "/q"])
            .creation_flags(CREATE_NO_WINDOW.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let target = Target::open(started(&child)).unwrap();

        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
        target.terminate().unwrap();
        assert_eq!(Target::open(ProcRef { pid, start_ms: start_ms(target.created as i64) }).err().unwrap().code, "gone");
    }

    fn started(child: &std::process::Child) -> ProcRef {
        let created = creation_time(HANDLE(child.as_raw_handle())).unwrap();
        ProcRef { pid: child.id(), start_ms: start_ms(created as i64) }
    }

    fn entry(pid: u32, ppid: u32, created: u64, webview: bool) -> ProcessEntry {
        ProcessEntry { pid, ppid, created, webview }
    }

    #[test]
    fn own_window_covers_only_webview_processes_of_this_app() {
        let entries = [
            entry(10, 1, 100, false),  // app này
            entry(11, 10, 110, true),  // trình duyệt WebView2 của app
            entry(12, 11, 120, true),  // renderer
            entry(13, 11, 120, true),  // GPU
            entry(14, 10, 130, false), // Notepad app mở ra
            entry(15, 14, 140, true),  // WebView2 của chương trình khác do app mở ra
            entry(20, 1, 90, true),    // WebView2 của app khác
            entry(21, 10, 50, true),   // PID cha bị dùng lại: sinh trước app này
        ];
        let mut own: Vec<u32> = own_pids(&entries, 10).into_iter().collect();
        own.sort_unstable();
        assert_eq!(own, [10, 11, 12, 13]);
        assert_eq!(own_pids(&entries, 99), HashSet::from([99]));
    }

    #[test]
    fn descendants_follow_parents_created_earlier() {
        let entries = [entry(1, 0, 10, false), entry(2, 1, 20, false), entry(3, 2, 30, false), entry(4, 3, 5, false)];
        assert!(is_descendant(&entries, 3, 1) && is_descendant(&entries, 1, 1));
        assert!(!is_descendant(&entries, 1, 3) && !is_descendant(&entries, 4, 1) && !is_descendant(&entries, 9, 1));
    }

    #[test]
    fn hosts_of_services_windows_needs_are_refused() {
        let svc = |name: &str, display: &str| (name.to_string(), display.to_string());
        let hosted: Hosted = Ok(HashMap::from([
            (5, vec![svc("RpcSs", "Remote Procedure Call (RPC)"), svc("abc", "Abc")]),
            (6, vec![svc("abc", "Abc")]),
        ]));
        let refused = host_block(&hosted, 5).unwrap();
        assert_eq!(refused.code, "service");
        assert!(refused.text.contains("Remote Procedure Call (RPC)") && !refused.text.contains("Abc"), "{}", refused.text);
        assert_eq!(host_block(&hosted, 6), None);
        assert_eq!(host_block(&hosted, 7), None);
        assert_eq!(host_block(&Err("lỗi".into()), 7).unwrap().code, "service");
    }

    #[test]
    fn kill_refuses_this_app_and_unknown_start_times() {
        let me = std::process::id();
        let out = kill_all(&[ProcRef { pid: me, start_ms: 1 }, ProcRef { pid: 4, start_ms: 1 }, ProcRef { pid: me, start_ms: 1 }], true, true);
        let codes: Vec<_> = out.iter().map(|e| (e.pid, e.result.as_ref().unwrap_err().code)).collect();
        assert_eq!(codes, [(me, "own"), (4, "critical")]);
    }

    /// cmd mở ping rồi chờ: cây hai tiến trình của riêng bài kiểm tra.
    fn spawn_tree() -> std::process::Child {
        let cmd = windows_directory(GetSystemDirectoryW).unwrap().join("cmd.exe");
        Command::new(cmd)
            .args(["/d", "/c", "ping -n 60 127.0.0.1 >nul & exit"])
            .creation_flags(CREATE_NO_WINDOW.0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    }

    fn ping_of(parent: u32) -> ProcRef {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let found = process_snapshot().unwrap().into_iter().find(|p| {
                p.ppid == parent
                    && open_process(p.pid, PROCESS_QUERY_LIMITED_INFORMATION)
                        .and_then(|h| image_path(h.0))
                        .is_ok_and(|path| String::from_utf16_lossy(&path).to_ascii_lowercase().ends_with("ping.exe"))
            });
            if let Some(p) = found {
                return ProcRef { pid: p.pid, start_ms: start_ms(p.created as i64) };
            }
            assert!(Instant::now() < end, "ping chưa chạy");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn machine_kill_ends_the_exact_processes_in_one_pass() {
        // cả cây: gốc trước, con được tìm và kết thúc cùng lượt
        let mut child = spawn_tree();
        let root = started(&child);
        let ping = ping_of(root.pid);
        // lệch mốc bắt đầu: không đụng tới
        let wrong = kill_all(&[ProcRef { start_ms: root.start_ms + 1, ..root }, ProcRef { start_ms: 0, ..ping }], true, false);
        assert!(wrong.iter().all(|e| e.result.as_ref().is_err_and(|f| f.code == "gone")), "{wrong:?}");
        assert!(child.try_wait().unwrap().is_none());
        // không có cửa sổ thì yêu cầu đóng cũng như kết thúc ngay
        let done = kill_all(&[root], true, true);
        assert!(done.len() == 1 && done[0].result.is_ok() && done[0].left.is_empty(), "{done:?}");
        assert!(child.try_wait().unwrap().is_some());
        assert_eq!(Target::open(ping).err().unwrap().code, "gone");

        // chọn cả cha lẫn con như một nhóm: cái tự thoát theo cha vẫn là xong
        let mut child = spawn_tree();
        let root = started(&child);
        let ping = ping_of(root.pid);
        let done = kill_all(&[ping, root], false, false);
        assert!(done.iter().map(|e| e.pid).eq([ping.pid, root.pid]) && done.iter().all(|e| e.result.is_ok()), "{done:?}");
        assert!(child.wait().is_ok());
    }

    #[test]
    fn machine_service_hosts_are_found_without_ending_anything() {
        let hosted = services::by_pid();
        let rpc = hosted.as_ref().unwrap().iter().find(|(_, s)| s.iter().any(|(n, _)| n.eq_ignore_ascii_case("RpcSs"))).unwrap();
        assert_eq!(host_block(&hosted, *rpc.0).unwrap().code, "service");
        // tên đọc từ bộ đệm hệ thống khớp với bộ lấy mẫu của trang Tiến trình
        let mut sampler = crate::core::procs::ProcSampler::new();
        sampler.sample();
        let named: HashSet<u32> =
            sampler.all_static().into_iter().filter(|p| p.name.eq_ignore_ascii_case(WEBVIEW_EXE)).map(|p| p.pid).collect();
        let seen: HashSet<u32> = process_snapshot().unwrap().iter().filter(|p| p.webview).map(|p| p.pid).collect();
        assert!(named.symmetric_difference(&seen).count() <= 2, "{named:?} {seen:?}");
    }

    #[test]
    fn machine_rejects_restricted_tokens_and_different_integrity_levels() {
        use windows::Win32::Security::{
            CreateRestrictedToken, CreateWellKnownSid, SetTokenInformation, WinLowLabelSid,
            CREATE_RESTRICTED_TOKEN_FLAGS, DISABLE_MAX_PRIVILEGE, TOKEN_ADJUST_DEFAULT,
            TOKEN_MANDATORY_LABEL,
        };
        let token = open_token(
            unsafe { GetCurrentProcess() },
            TOKEN_QUERY | TOKEN_DUPLICATE,
        )
        .unwrap();
        let original = Identity::read(token).unwrap();
        let sid = SID_AND_ATTRIBUTES {
            Sid: original.user.get(),
            ..Default::default()
        };
        let mut handle = HANDLE::default();
        unsafe {
            CreateRestrictedToken(
                original.token.0,
                CREATE_RESTRICTED_TOKEN_FLAGS(0),
                None,
                None,
                Some(&[sid]),
                &mut handle,
            )
        }
        .unwrap();
        let restricted = Identity::read(Handle(handle)).unwrap();
        assert!(restricted.sandboxed);
        assert!(restricted.verify(&restricted).is_err());

        // Token chỉ bị xoá đặc quyền có thể không có SID hạn chế.
        unsafe {
            CreateRestrictedToken(
                original.token.0,
                DISABLE_MAX_PRIVILEGE,
                None,
                None,
                None,
                &mut handle,
            )
        }
        .unwrap();
        let filtered = Identity::read(Handle(handle)).unwrap();
        assert!(filtered.verify(&original).is_err());

        // Hạ mức toàn vẹn trên bản sao riêng, không sửa token của tiến trình đang chạy.
        unsafe {
            DuplicateTokenEx(
                original.token.0,
                TOKEN_ADJUST_DEFAULT | TOKEN_QUERY,
                None,
                SecurityImpersonation,
                TokenPrimary,
                &mut handle,
            )
        }
        .unwrap();
        let copy = Handle(handle);
        #[repr(C)]
        struct LabelBuffer {
            label: TOKEN_MANDATORY_LABEL,
            sid: [u32; 17],
        }
        let mut buf = LabelBuffer {
            label: TOKEN_MANDATORY_LABEL::default(),
            sid: [0; 17],
        };
        let low = PSID(buf.sid.as_mut_ptr().cast());
        let mut bytes = size_of_val(&buf.sid) as u32;
        unsafe { CreateWellKnownSid(WinLowLabelSid, None, Some(low), &mut bytes) }.unwrap();
        buf.label.Label = SID_AND_ATTRIBUTES {
            Sid: low,
            Attributes: 0x20, /* SE_GROUP_INTEGRITY */
        };
        unsafe {
            SetTokenInformation(
                copy.0,
                TokenIntegrityLevel,
                (&raw const buf).cast(),
                size_of_val(&buf) as u32,
            )
        }
        .unwrap();
        let lowered = Identity::read(copy).unwrap();
        assert!(!lowered.integrity.matches(&original.integrity));
        assert!(lowered.verify(&original).is_err());
    }

    #[test]
    #[ignore = "Cần phiên Windows có Explorer và Shell Infrastructure Host"]
    fn restarts_disposable_process_with_desktop_identity_and_long_command() {
        let shell = shell_pid().unwrap();
        let explorer = open_process(shell, PROCESS_QUERY_LIMITED_INFORMATION).unwrap();
        let token = open_token(explorer.0, TOKEN_QUERY).unwrap();
        let identity = Identity::read(token).unwrap();
        let dir = windows_directory(GetSystemDirectoryW).unwrap();
        let image = dir.join("ping.exe");
        let cmd = format!(
            "\"{}\" -n 5 -w 100 127.0.0.1{}",
            image.display(),
            " ".repeat(1400)
        );
        // thư mục và môi trường riêng: bản khởi động lại phải có đúng cả hai
        let work = std::env::temp_dir().canonicalize().unwrap();
        let work = work.to_string_lossy().trim_start_matches(r"\\?\").to_string();
        let mut env: Vec<u16> = "FOMEG_THU=còn nguyên\0".encode_utf16().collect();
        env.extend(std::env::vars().filter(|(k, _)| !k.starts_with('=')).flat_map(|(k, v)| format!("{k}={v}\0").encode_utf16().collect::<Vec<_>>()));
        env.push(0);
        let command = LaunchCommand {
            image: image.as_os_str().encode_wide().chain(Some(0)).collect(),
            command: cmd.encode_utf16().chain(Some(0)).collect(),
            dir: work.encode_utf16().chain(Some(0)).collect(),
            env,
        };
        // Thử cả tiến trình cha dự phòng của Explorer; chỉ tạo và huỷ tiến trình thử.
        let (host, _pinned) = shell_host(&identity).unwrap();
        let standby = Replacement {
            info: command.with_parent(host, &identity).unwrap(),
            suspended: true,
        };
        let pinned = open_process(standby.info.dwProcessId, PROCESS_SYNCHRONIZE).unwrap();
        desktop_token(standby.info.hProcess, &identity, TOKEN_QUERY).unwrap();
        assert_eq!(
            standby.resume_unless_shell_recovers(0, &identity).unwrap(),
            shell
        );
        assert!(wait_exit(pinned.0, 3000).unwrap());

        // Giả lập shell mới không xác minh được; bản dự phòng phải chạy đến lúc tự thoát.
        let backup = Replacement {
            info: command.with_parent(host, &identity).unwrap(),
            suspended: true,
        };
        let backup_pid = backup.info.dwProcessId;
        let pinned = open_process(
            backup_pid,
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
        )
        .unwrap();
        let mut wrong_session =
            Identity::read(open_token(explorer.0, TOKEN_QUERY).unwrap()).unwrap();
        wrong_session.session = 0;
        assert_eq!(
            backup
                .resume_unless_shell_recovers(0, &wrong_session)
                .unwrap(),
            backup_pid
        );
        assert!(wait_exit(pinned.0, 10_000).unwrap());
        let mut code = u32::MAX;
        unsafe { GetExitCodeProcess(pinned.0, &mut code) }.unwrap();
        assert_eq!(code, 0);

        let original = Replacement {
            info: command.with_parent(shell, &identity).unwrap(),
            suspended: true,
        };
        let created = creation_time(original.info.hProcess).unwrap();
        let old = original.info.dwProcessId;
        // Sai thời điểm tạo phải giữ nguyên tiến trình. Sau đó thử lại với đúng định danh.
        let which = ProcRef { pid: old, start_ms: start_ms(created as i64) };
        assert_eq!(restart(ProcRef { start_ms: which.start_ms + 1, ..which }, false).unwrap_err().code, "gone");
        assert!(!wait_exit(original.info.hProcess, 0).unwrap());
        let Restarted { pid: new, exited } = restart(which, false).unwrap();
        assert!(!exited);
        assert!(wait_exit(original.info.hProcess, 0).unwrap());
        assert_ne!(new, old);
        let child =
            open_process(new, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_VM_READ).unwrap();
        let params = proc_params::read(child.0).unwrap();
        assert_eq!(String::from_utf16_lossy(&params.dir).trim_end_matches('\\'), work.trim_end_matches('\\'));
        assert!(String::from_utf16_lossy(&params.env).split('\0').any(|v| v == "FOMEG_THU=còn nguyên"));
        desktop_token(child.0, &identity, TOKEN_QUERY).unwrap();
        assert!(process_snapshot()
            .unwrap()
            .iter()
            .any(|p| p.pid == new && p.ppid == shell));
        assert_eq!(command_line(child.0).unwrap(), command.command);
        assert!(wait_exit(child.0, 10_000).unwrap());
    }
}
