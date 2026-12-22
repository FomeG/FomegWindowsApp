// Lấy một ảnh chụp tiến trình cho mỗi mẫu. Thông tin tĩnh gắn với PID và thời điểm tạo.
use std::collections::{hash_map::Entry, HashMap, HashSet};
use std::ffi::c_void;
use std::mem::{align_of, size_of, size_of_val};
use std::path::Path;
use std::ptr::null_mut;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, SetLastError, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, FILETIME, HANDLE, HWND,
    LPARAM, STATUS_BUFFER_OVERFLOW, STATUS_BUFFER_TOO_SMALL, STATUS_INFO_LENGTH_MISMATCH,
};
use windows::Win32::Security::{
    GetTokenInformation, LookupAccountSidW, TokenElevation, TokenUser, PSID, SID_NAME_USE,
    TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Threading::{
    GetActiveProcessorCount, GetProcessTimes, OpenProcess, OpenProcessToken,
    QueryFullProcessImageNameW, ALL_PROCESSOR_GROUPS, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindow, GetWindowLongPtrW, GetWindowThreadProcessId, InternalGetWindowText,
    IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW,
};

use crate::core::trust;
use crate::core::util::{from_wide_buf, wide};

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(class: u32, info: *mut c_void, len: u32, ret_len: *mut u32) -> i32;
    fn NtQueryInformationProcess(
        handle: HANDLE,
        class: u32,
        info: *mut c_void,
        len: u32,
        ret_len: *mut u32,
    ) -> i32;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmGetWindowAttribute(hwnd: HWND, attr: u32, value: *mut c_void, len: u32) -> i32;
}

const SYSTEM_PROCESS_INFORMATION: u32 = 5;
const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
const DWMWA_CLOAKED: u32 = 14;
const FILETIME_UNIX_EPOCH: i64 = 116_444_736_000_000_000;
/// Tiến trình WebView2 (vẽ cửa sổ của app này và của nhiều app khác).
pub(crate) const WEBVIEW_EXE: &str = "msedgewebview2.exe";
const MAX_PATH_CHARS: usize = 32_768;
const WINDOW_INTERVAL: u8 = 3;
const MAX_CACHED_USERS: usize = 1_024;

#[derive(Serialize, Clone)]
pub struct ProcStatic {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
    pub exe: String,
    /// trùng tên một tiến trình hệ thống của Windows nhưng exe nằm ở chỗ khác
    pub odd_place: bool,
    pub desc: String,
    pub publisher: String,
    pub cmd: String,
    pub start_ms: i64,
    pub session: u32,
    pub elevated: bool,
    pub user: String,
    pub kind: String,
    /// của chính app này (exe hoặc WebView2 đang vẽ cửa sổ của nó): không cho kết thúc
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub own: bool,
}

/// Lúc bắt đầu theo Unix ms từ FILETIME gốc; giao diện gửi lại số này để chỉ đúng tiến trình.
pub(crate) fn start_ms(created: i64) -> i64 {
    created.saturating_sub(FILETIME_UNIX_EPOCH).max(0) / 10_000
}

#[derive(Clone, Copy)]
pub struct ProcRow {
    pub pid: u32,
    pub cpu: f32,
    pub mem: u64,
    pub disk: u64,
    pub threads: u32,
    pub handles: u32,
}

pub struct Totals {
    pub processes: u32,
    pub threads: u32,
    pub handles: u32,
}

pub struct ProcSample {
    pub t_ms: i64,
    pub rows: Vec<ProcRow>,
    pub added: Vec<ProcStatic>,
    pub removed: Vec<u32>,
    pub totals: Totals,
    /// Chỉ có bản đồ khi vừa quét lại cửa sổ.
    pub windows: Option<HashMap<u32, String>>,
}

pub struct ProcSampler {
    buf: Vec<u64>,
    offsets: Vec<usize>,
    live: HashMap<u32, LiveProc>,
    last: Option<Instant>,
    logical_cpus: u32,
    details: Details,
    windows: WindowScan,
    window_exes: HashSet<String>,
    windows_in: u8,
    /// Windows có đếm đọc / ghi đĩa theo tiến trình không (Windows Server mặc định tắt: khối số đo có đó nhưng toàn số 0). Xét một lần ở
    /// lần chụp đầu, để không trộn hai loại số đo.
    disk_counted: Option<bool>,
    skip_texts: bool,
}

struct LiveProc {
    data: ProcStatic,
    exe_lower: String,
    created: i64,
    cpu_ticks: u64,
    disk_bytes: u64,
    row: ProcRow,
    seen: bool,
    is_windows: bool,
    /// đã điền desc / publisher
    described: bool,
}

// Bố cục x64 của phần đầu SYSTEM_PROCESS_INFORMATION, trước mảng luồng.
#[repr(C)]
struct RawProc {
    next: u32,
    threads: u32,
    private_ws: i64,
    _reserved1: [u8; 16],
    created: i64,
    user_time: i64,
    kernel_time: i64,
    name: RawUnicode,
    _base_priority: i32,
    pid: usize,
    ppid: usize,
    handles: u32,
    session: u32,
    _reserved2: [u8; 128],
    read_bytes: i64,
    write_bytes: i64,
    _other_bytes: i64,
}

#[repr(C)]
struct RawUnicode {
    len: u16,
    _max_len: u16,
    address: usize,
}

const _: () = {
    use std::mem::offset_of;

    assert!(size_of::<RawProc>() == 256 && size_of::<RawUnicode>() == 16);
    assert!(offset_of!(RawProc, next) == 0 && offset_of!(RawProc, threads) == 4);
    assert!(offset_of!(RawProc, private_ws) == 8 && offset_of!(RawProc, created) == 32);
    assert!(offset_of!(RawProc, user_time) == 40 && offset_of!(RawProc, kernel_time) == 48);
    assert!(offset_of!(RawProc, name) == 56 && offset_of!(RawUnicode, address) == 8);
    assert!(offset_of!(RawProc, pid) == 80 && offset_of!(RawProc, ppid) == 88);
    assert!(offset_of!(RawProc, handles) == 96 && offset_of!(RawProc, session) == 100);
    assert!(offset_of!(RawProc, read_bytes) == 232 && offset_of!(RawProc, write_bytes) == 240);
    assert!(offset_of!(RawProc, _other_bytes) == 248);
};

impl RawUnicode {
    fn decode(&self, buf: &[u8]) -> String {
        if self.len == 0 || !self.len.is_multiple_of(2) {
            return String::new();
        }
        utf16_at(buf, self.address, self.len as usize / 2)
            .map(String::from_utf16_lossy)
            .unwrap_or_default()
    }
}

fn bytes(buf: &[u64], len: usize) -> &[u8] {
    // Bộ đệm đã khởi tạo; chỉ tạo lát cắt trong phạm vi bộ đệm.
    unsafe { std::slice::from_raw_parts(buf.as_ptr().cast(), len.min(size_of_val(buf))) }
}

fn bytes_at(buf: &[u8], address: usize, len: usize) -> Option<&[u8]> {
    let start = address.checked_sub(buf.as_ptr() as usize)?;
    buf.get(start..start.checked_add(len)?)
}

fn utf16_at(buf: &[u8], address: usize, len: usize) -> Option<&[u16]> {
    if !address.is_multiple_of(align_of::<u16>()) {
        return None;
    }
    let text = bytes_at(buf, address, len.checked_mul(2)?)?;
    // Địa chỉ đã kiểm tra căn lề và toàn bộ chuỗi nằm trong bộ đệm.
    Some(unsafe { std::slice::from_raw_parts(text.as_ptr().cast(), len) })
}

fn query_snapshot(buf: &mut Vec<u64>) -> Option<usize> {
    let capacity = u32::try_from(size_of_val(buf.as_slice())).ok()?;
    let mut used = 0;
    // Kernel ghi vào bộ đệm đã căn lề; chỉ gọi một lần trong mỗi mẫu.
    let status = unsafe {
        NtQuerySystemInformation(
            SYSTEM_PROCESS_INFORMATION,
            buf.as_mut_ptr().cast(),
            capacity,
            &mut used,
        )
    };
    if status == STATUS_INFO_LENGTH_MISMATCH.0 {
        // Giữ ảnh chụp cũ, thử lại bằng bộ đệm lớn hơn ở mẫu kế tiếp.
        let next = used.max(capacity).saturating_add(1024 * 1024);
        buf.resize(next as usize / size_of::<u64>(), 0);
    }
    (status >= 0 && used <= capacity).then_some(used as usize)
}

fn snapshot_offsets(snapshot: &[u8], offsets: &mut Vec<usize>) -> bool {
    offsets.clear();
    let mut offset = 0;
    while let Some(header) = snapshot
        .get(offset..)
        .and_then(|tail| tail.get(..size_of::<RawProc>()))
    {
        let Some((next, _)) = header.split_first_chunk::<4>() else {
            return false;
        };
        let next = u32::from_ne_bytes(*next) as usize;
        offsets.push(offset);
        if next == 0 {
            return true;
        }
        if next < size_of::<RawProc>() || next > snapshot.len() - offset {
            break;
        }
        offset += next;
    }
    false
}

/// Số byte tiến trình đã đọc + ghi trên Ổ ĐĨA. Kernel đặt khối số đo này (PROCESS_DISK_COUNTERS: đọc, ghi, rồi ba bộ đếm lượt) ngay sau
/// mảng luồng, trước tên tệp. None = Windows không trả khối này.
fn disk_counters(snapshot: &[u8], offset: usize, raw: &RawProc) -> Option<u64> {
    const THREAD: usize = 80; // SYSTEM_THREAD_INFORMATION trên x64
    const BLOCK: usize = 40;
    let start = offset.checked_add(size_of::<RawProc>())?.checked_add((raw.threads as usize).checked_mul(THREAD)?)?;
    let end = if raw.next == 0 { snapshot.len() } else { offset.checked_add(raw.next as usize)? };
    // tên tệp nằm sau khối; nằm ngay tại đó tức là Windows không trả khối này
    let name = raw.name.address.checked_sub(snapshot.as_ptr() as usize)?;
    let block = snapshot.get(start..start.checked_add(BLOCK)?)?;
    if start + BLOCK > end || name < start + BLOCK {
        return None;
    }
    let at = |i: usize| block.get(i..i + 8).and_then(|b| b.try_into().ok()).map(i64::from_ne_bytes);
    match (at(0)?, at(8)?) {
        (read, write) if read >= 0 && write >= 0 => (read as u64).checked_add(write as u64),
        _ => None,
    }
}

/// Bộ đếm đọc / ghi chung, dùng khi không có số đo đĩa: nó tính cả mạng, pipe, dữ liệu có sẵn trong bộ nhớ đệm và bỏ sót phân trang.
fn io_bytes(raw: &RawProc) -> u64 {
    (raw.read_bytes.max(0) as u64).saturating_add(raw.write_bytes.max(0) as u64)
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // Handle do OpenProcess hoặc OpenProcessToken trả về khi thành công.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

impl Handle {
    fn process(pid: u32, expected_time: i64) -> Option<Self> {
        // Chỉ xin quyền đọc thông tin giới hạn.
        let process =
            Self(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
        let mut created = FILETIME::default();
        let mut exited = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        // Kiểm tra PID chưa bị tái sử dụng giữa lúc chụp và mở handle.
        unsafe { GetProcessTimes(process.0, &mut created, &mut exited, &mut kernel, &mut user) }
            .ok()?;
        let actual_time =
            (i64::from(created.dwHighDateTime) << 32) | i64::from(created.dwLowDateTime);
        (actual_time == expected_time).then_some(process)
    }

    fn token(&self) -> Option<Self> {
        let mut token = HANDLE::default();
        // Token chỉ cần quyền truy vấn.
        unsafe { OpenProcessToken(self.0, TOKEN_QUERY, &mut token) }.ok()?;
        Some(Self(token))
    }
}

struct Details {
    exe_buf: Vec<u16>,
    cmd_buf: Vec<u64>,
    token_buf: [u64; 16],
    paths: HashMap<String, FileDetails>,
    /// lượt đọc hiện tại: mỗi exe chỉ hỏi tệp có đổi không một lần cho cả lượt
    pass: u64,
    users: HashMap<Vec<u8>, String>,
}

struct FileDetails {
    desc: String,
    publisher: String,
    /// (lúc sửa, độ lớn) của tệp lúc đọc
    stamp: Option<(u64, u64)>,
    pass: u64,
}

impl FileDetails {
    fn read(path: &str, stamp: Option<(u64, u64)>, pass: u64) -> Self {
        let (mut desc, publisher) = version_details(path);
        if desc.is_empty() {
            desc = Path::new(path)
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
        }
        Self { desc, publisher, stamp, pass }
    }
}

/// Số exe đã tắt vẫn nhớ mô tả: chương trình mở ra tắt vào liên tục (git.exe, node.exe…) không bị đọc lại mỗi lần.
const KEEP_TEXTS: usize = 256;

impl Details {
    fn new() -> Self {
        Self {
            exe_buf: vec![0; 1024],
            cmd_buf: vec![0; 4096 / size_of::<u64>()],
            token_buf: [0; 16],
            paths: HashMap::new(),
            pass: 0,
            users: HashMap::new(),
        }
    }

    /// Điền mô tả và nhà phát hành (đọc từ tệp exe, nhớ tới khi tệp đổi).
    fn describe(&mut self, data: &mut ProcStatic, exe_lower: &str) {
        if data.exe.is_empty() {
            return;
        }
        if self.paths.get(exe_lower).is_none_or(|f| f.pass != self.pass) {
            let stamp = super::util::stamp(&data.exe);
            match self.paths.get_mut(exe_lower) {
                Some(f) if f.stamp == stamp => f.pass = self.pass,
                _ => {
                    self.paths.insert(exe_lower.to_owned(), FileDetails::read(&data.exe, stamp, self.pass));
                }
            }
        }
        let file = &self.paths[exe_lower];
        data.desc.clone_from(&file.desc);
        data.publisher.clone_from(&file.publisher);
    }

    fn exe(&mut self, process: &Handle) -> String {
        loop {
            let mut len = self.exe_buf.len() as u32;
            // Win32 ghi tối đa len ký tự vào bộ đệm.
            let result = unsafe {
                QueryFullProcessImageNameW(
                    process.0,
                    PROCESS_NAME_WIN32,
                    PWSTR(self.exe_buf.as_mut_ptr()),
                    &mut len,
                )
            };
            match result {
                Ok(()) => {
                    return self
                        .exe_buf
                        .get(..len as usize)
                        .map(String::from_utf16_lossy)
                        .unwrap_or_default()
                }
                Err(e)
                    if e.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult()
                        && self.exe_buf.len() < MAX_PATH_CHARS =>
                {
                    self.exe_buf.resize(self.exe_buf.len() * 2, 0);
                }
                Err(_) => return String::new(),
            }
        }
    }

    fn command_line(&mut self, process: &Handle) -> String {
        loop {
            let capacity = size_of_val(self.cmd_buf.as_slice());
            let mut used = 0;
            // Lớp 60 trả về UNICODE_STRING và nội dung chuỗi trong cùng bộ đệm.
            let status = unsafe {
                NtQueryInformationProcess(
                    process.0,
                    PROCESS_COMMAND_LINE_INFORMATION,
                    self.cmd_buf.as_mut_ptr().cast(),
                    capacity as u32,
                    &mut used,
                )
            };
            let used = used as usize;
            if status >= 0 && used >= size_of::<RawUnicode>() && used <= capacity {
                // Đầu bộ đệm đã căn lề và đủ chỗ cho UNICODE_STRING.
                let text = unsafe { &*self.cmd_buf.as_ptr().cast::<RawUnicode>() };
                return text.decode(bytes(&self.cmd_buf, used));
            }
            if ![
                STATUS_INFO_LENGTH_MISMATCH.0,
                STATUS_BUFFER_TOO_SMALL.0,
                STATUS_BUFFER_OVERFLOW.0,
            ]
            .contains(&status)
                || used <= capacity
                || used > size_of::<RawUnicode>() + 2 * MAX_PATH_CHARS
            {
                return String::new();
            }
            self.cmd_buf.resize(used.div_ceil(size_of::<u64>()), 0);
        }
    }

    fn user(&mut self, token: &Handle) -> String {
        let mut used = 0;
        let capacity = size_of_val(&self.token_buf);
        // Bộ đệm đủ chỗ cho TOKEN_USER và SID có tối đa 15 subauthority.
        let result = unsafe {
            GetTokenInformation(
                token.0,
                TokenUser,
                Some(self.token_buf.as_mut_ptr().cast()),
                capacity as u32,
                &mut used,
            )
        };
        if result.is_err() || (used as usize) < size_of::<TOKEN_USER>() || used as usize > capacity
        {
            return String::new();
        }
        // TOKEN_USER nằm ở đầu bộ đệm và đã được Win32 khởi tạo.
        let sid = unsafe { (*self.token_buf.as_ptr().cast::<TOKEN_USER>()).User.Sid };
        let buf = bytes(&self.token_buf, used as usize);
        let Some(header) = bytes_at(buf, sid.0 as usize, 8) else {
            return String::new();
        };
        let Some(key) = bytes_at(buf, sid.0 as usize, 8 + usize::from(header[1]) * 4) else {
            return String::new();
        };
        if let Some(user) = self.users.get(key) {
            return user.clone();
        }
        let user = account_name(sid);
        if self.users.len() >= MAX_CACHED_USERS {
            self.users.clear();
        }
        self.users.insert(key.to_vec(), user.clone());
        user
    }

    fn read(&mut self, raw: &RawProc, snapshot: &[u8]) -> ProcStatic {
        let mut data = ProcStatic {
            pid: raw.pid as u32,
            ppid: raw.ppid as u32,
            name: raw.name.decode(snapshot),
            exe: String::new(),
            odd_place: false,
            desc: String::new(),
            publisher: String::new(),
            cmd: String::new(),
            start_ms: start_ms(raw.created),
            session: raw.session,
            elevated: false,
            user: String::new(),
            kind: String::new(),
            own: false,
        };
        if let Some(process) = Handle::process(data.pid, raw.created) {
            data.exe = self.exe(&process);
            data.cmd = self.command_line(&process);
            if let Some(token) = process.token() {
                data.elevated = elevated(&token);
                data.user = self.user(&token);
            }
        }
        data
    }
}

/// Một PID tra ngay, không đợi luồng đo.
pub enum Lookup {
    Alive { data: Box<ProcStatic>, mem: u64 },
    /// đã thoát; các tiến trình con còn chạy của nó
    Gone(Vec<ProcStatic>),
}

/// Tra vài PID trong một ảnh chụp mới (chỉ mở đúng các tiến trình được hỏi). None = không đọc được danh sách.
pub fn lookup(pids: &[u32]) -> Option<HashMap<u32, Lookup>> {
    let mut buf = vec![0u64; 2 * 1024 * 1024 / size_of::<u64>()];
    let mut offsets = Vec::with_capacity(512);
    // bộ đệm thiếu thì query_snapshot tự nới cho lần sau
    let used = (0..3).find_map(|_| query_snapshot(&mut buf))?;
    let snapshot = bytes(&buf, used);
    if !snapshot_offsets(snapshot, &mut offsets) {
        return None;
    }
    // Các vị trí đã được kiểm tra đủ 256 byte và cấu trúc chỉ chứa số nguyên.
    let all: HashMap<u32, RawProc> = offsets
        .iter()
        .map(|&o| unsafe { snapshot.as_ptr().add(o).cast::<RawProc>().read_unaligned() })
        .filter(|r| r.pid != 0 && r.threads > 0)
        .map(|r| (r.pid as u32, r))
        .collect();
    let mut details = Details::new();
    let mut read = |raw: &RawProc| {
        let mut data = details.read(raw, snapshot);
        data.own = chain_is_own(data.pid, |pid| {
            all.get(&pid).map(|r| (r.ppid as u32, r.created, r.name.decode(snapshot).eq_ignore_ascii_case(WEBVIEW_EXE)))
        });
        data
    };
    let out = pids.iter().map(|&pid| {
        let found = match all.get(&pid) {
            Some(raw) => Lookup::Alive { data: Box::new(read(raw)), mem: raw.private_ws.max(0) as u64 },
            None => Lookup::Gone(all.values().filter(|r| r.ppid == pid as usize).map(&mut read).collect()),
        };
        (pid, found)
    });
    Some(out.collect())
}

/// App này hoặc một tiến trình WebView2 do nó mở (lần ngược theo mẹ; cùng luật với `proc_actions::own_pids`).
/// `info(pid)` = (PID mẹ, lúc mở, có phải msedgewebview2.exe).
fn chain_is_own(pid: u32, info: impl Fn(u32) -> Option<(u32, i64, bool)>) -> bool {
    let me = std::process::id();
    let mut cur = pid;
    for _ in 0..8 {
        if cur == me {
            return true;
        }
        let Some((ppid, created, true)) = info(cur) else { return false };
        if info(ppid).is_none_or(|(_, parent, _)| parent > created) {
            return false;
        }
        cur = ppid;
    }
    false
}

pub(super) fn account_name(sid: PSID) -> String {
    let mut name = [0u16; 256];
    let mut domain = [0u16; 256];
    let mut name_len = name.len() as u32;
    let mut domain_len = domain.len() as u32;
    let mut use_type = SID_NAME_USE::default();
    // SID nằm trong bộ đệm token đã kiểm tra; Win32 nhận kích thước cả hai mảng.
    let result = unsafe {
        LookupAccountSidW(
            PCWSTR::null(),
            sid,
            Some(PWSTR(name.as_mut_ptr())),
            &mut name_len,
            Some(PWSTR(domain.as_mut_ptr())),
            &mut domain_len,
            &mut use_type,
        )
    };
    if result.is_ok() {
        from_wide_buf(&name)
    } else {
        String::new()
    }
}

fn elevated(token: &Handle) -> bool {
    let mut value = TOKEN_ELEVATION::default();
    let mut used = 0;
    // Win32 ghi trạng thái nâng quyền vào cấu trúc có kích thước cố định.
    let result = unsafe {
        GetTokenInformation(
            token.0,
            TokenElevation,
            Some((&mut value as *mut TOKEN_ELEVATION).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut used,
        )
    };
    result.is_ok() && value.TokenIsElevated != 0
}

fn version_details(path: &str) -> (String, String) {
    let path = wide(path);
    // Tên đường dẫn có ký tự kết thúc, chỉ hỏi kích thước tài nguyên.
    let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(path.as_ptr()), None) };
    if size == 0 {
        return Default::default();
    }
    let mut buf = vec![0u64; (size as usize).div_ceil(size_of::<u64>())];
    // Win32 ghi tài nguyên vào bộ đệm đã căn lề.
    if unsafe { GetFileVersionInfoW(PCWSTR(path.as_ptr()), None, size, buf.as_mut_ptr().cast()) }
        .is_err()
    {
        return Default::default();
    }
    let block = bytes(&buf, size as usize);
    (
        version_text(block, "FileDescription"),
        version_text(block, "CompanyName"),
    )
}

fn version_text(block: &[u8], field: &str) -> String {
    let translations = version_value(block, r"\VarFileInfo\Translation")
        .and_then(|(address, len)| utf16_at(block, address, len / 2))
        .unwrap_or_default();
    let pairs = translations
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[lang, cp]| (lang, cp));
    for (lang, cp) in pairs.chain([(0x0409, 0x04b0), (0x0409, 0x04e4), (0x0000, 0x04b0)]) {
        let query = format!(r"\StringFileInfo\{lang:04x}{cp:04x}\{field}");
        if let Some(text) =
            version_value(block, &query).and_then(|(address, len)| utf16_at(block, address, len))
        {
            let text = from_wide_buf(text);
            if !text.trim().is_empty() {
                return text.trim().to_owned();
            }
        }
    }
    String::new()
}

fn version_value(block: &[u8], query: &str) -> Option<(usize, usize)> {
    let query = wide(query);
    let mut value = null_mut();
    let mut len = 0;
    // Win32 trả con trỏ vào tài nguyên; bên gọi kiểm tra phạm vi trước khi đọc.
    let ok = unsafe {
        VerQueryValueW(
            block.as_ptr().cast(),
            PCWSTR(query.as_ptr()),
            &mut value,
            &mut len,
        )
    };
    (ok.as_bool() && len != 0).then_some((value as usize, len as usize))
}

fn is_windows(data: &ProcStatic) -> bool {
    data.pid == 4 || (data.exe.is_empty() && data.session == 0) || trust::in_windows(&data.exe) || trust::system_process(&data.name, &data.exe)
}

struct WindowScan {
    titles: HashMap<u32, String>,
    pending: HashMap<u32, String>,
    text: Vec<u16>,
}

impl WindowScan {
    fn refresh(
        &mut self,
        live: &HashMap<u32, LiveProc>,
    ) -> windows::core::Result<HashMap<u32, String>> {
        self.pending.clear();

        // Xóa mã lỗi cũ: desktop không có cửa sổ có thể trả FALSE mà không đặt lỗi.
        unsafe { SetLastError(ERROR_SUCCESS) };
        // EnumWindows gọi đồng bộ, nên con trỏ tới trạng thái còn hiệu lực trong callback.
        let result =
            unsafe { EnumWindows(Some(window_callback), LPARAM(self as *mut Self as isize)) };
        if let Err(err) = result {
            if err.code().0 != 0 {
                return Err(err);
            }
        }
        self.pending.retain(|pid, _| live.contains_key(pid));
        std::mem::swap(&mut self.titles, &mut self.pending);
        Ok(self.titles.clone())
    }

    fn title(&mut self, hwnd: HWND) -> String {
        loop {
            // Đọc chú thích trực tiếp, tránh gửi WM_GETTEXT tới luồng giao diện.
            let len = unsafe { InternalGetWindowText(hwnd, &mut self.text) };
            if len <= 0 {
                return String::new();
            }
            if len as usize + 1 < self.text.len() || self.text.len() == MAX_PATH_CHARS {
                return self
                    .text
                    .get(..len as usize)
                    .map(String::from_utf16_lossy)
                    .unwrap_or_default();
            }
            self.text.resize(self.text.len() * 2, 0);
        }
    }
}

/// PID của một cửa sổ chính: đang hiện, không có cửa sổ chủ, không phải cửa sổ công cụ.
pub(super) fn main_window_pid(hwnd: HWND) -> Option<u32> {
    // HWND do EnumWindows cung cấp, có thể biến mất giữa các lần đọc.
    let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
    // GetWindow trả Err khi HWND chủ sở hữu rỗng.
    if !visible || unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok() {
        return None;
    }
    // Đọc cờ kiểu cửa sổ, loại cửa sổ công cụ.
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
    if style & WS_EX_TOOLWINDOW.0 as isize != 0 {
        return None;
    }
    let mut pid = 0;
    // Windows ghi PID vào biến cục bộ.
    (unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) } != 0 && pid != 0).then_some(pid)
}

/// DWM đang giấu cửa sổ này (ứng dụng Store tạm ngừng, desktop ảo khác…). Cửa sổ đã biến mất cũng tính là bị giấu.
pub(super) fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    // DWM ghi cờ vào một DWORD.
    let result = unsafe {
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32)
    };
    result < 0 || cloaked != 0
}

unsafe extern "system" fn window_callback(hwnd: HWND, state: LPARAM) -> BOOL {
    let Some(pid) = main_window_pid(hwnd) else {
        return BOOL(1);
    };
    // Tham số trỏ tới WindowScan do lời gọi EnumWindows đang mượn độc quyền.
    let scan = unsafe { &mut *(state.0 as *mut WindowScan) };
    if scan.pending.contains_key(&pid) {
        return BOOL(1);
    }
    let title = scan.title(hwnd);
    if title.is_empty() {
        return BOOL(1);
    }
    if !is_cloaked(hwnd) {
        scan.pending.insert(pid, title);
    }
    BOOL(1)
}

impl ProcSampler {
    #[allow(
        clippy::new_without_default,
        reason = "Giao diện công khai dùng hàm tạo new."
    )]
    pub fn new() -> Self {
        // Đếm CPU trên mọi nhóm xử lý để tính tỷ lệ trên toàn máy.
        let logical_cpus = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }.max(1);
        Self {
            buf: vec![0; 4 * 1024 * 1024 / size_of::<u64>()],
            offsets: Vec::with_capacity(512),
            live: HashMap::with_capacity(512),
            last: None,
            logical_cpus,
            details: Details::new(),
            windows: WindowScan {
                titles: HashMap::new(),
                pending: HashMap::new(),
                text: vec![0; 512],
            },
            window_exes: HashSet::new(),
            windows_in: 0,
            disk_counted: None,
            skip_texts: false,
        }
    }

    /// `skip` = tiến trình mới không đọc mô tả / nhà phát hành (mở từng tệp exe, ~30–80 ms cho cả máy) cho tới `describe`.
    pub fn skip_texts(&mut self, skip: bool) {
        self.skip_texts = skip;
    }

    /// Đọc bù mô tả cho các tiến trình đã bị bỏ qua. Gọi trước khi dùng `desc` / `publisher`.
    pub fn describe(&mut self) {
        self.details.pass += 1;
        for p in self.live.values_mut().filter(|p| !p.described) {
            self.details.describe(&mut p.data, &p.exe_lower);
            p.described = true;
        }
    }

    pub fn sample(&mut self) -> ProcSample {
        self.details.pass += 1;
        let used = query_snapshot(&mut self.buf);
        let now = Instant::now();
        let t_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_millis() as i64);
        let snapshot = bytes(&self.buf, used.unwrap_or_default());
        if !snapshot_offsets(snapshot, &mut self.offsets) {
            // Giữ dữ liệu trước đó khi kernel chưa trả được một ảnh chụp đầy đủ.
            let rows = self
                .live
                .values()
                .map(|p| ProcRow {
                    cpu: 0.0,
                    disk: 0,
                    ..p.row
                })
                .collect();
            return make_sample(t_ms, rows, Vec::new(), Vec::new(), None);
        }

        let elapsed = self
            .last
            .replace(now)
            .map_or(0.0, |last| now.duration_since(last).as_secs_f64());
        let cpu_factor = 100.0 / (elapsed * 10_000_000.0 * f64::from(self.logical_cpus));
        let mut rows = Vec::with_capacity(self.offsets.len().saturating_sub(1));
        let mut added = Vec::new();
        let mut removed = Vec::new();
        let mut window_membership_changed = false;
        let disk_counted = *self.disk_counted.get_or_insert_with(|| {
            self.offsets.iter().any(|&offset| {
                let raw = unsafe { snapshot.as_ptr().add(offset).cast::<RawProc>().read_unaligned() };
                disk_counters(snapshot, offset, &raw).is_some_and(|n| n > 0)
            })
        });
        for &offset in &self.offsets {
            // Các vị trí đã được kiểm tra đủ 256 byte và cấu trúc chỉ chứa số nguyên.
            let raw = unsafe {
                snapshot
                    .as_ptr()
                    .add(offset)
                    .cast::<RawProc>()
                    .read_unaligned()
            };
            if raw.pid == 0 {
                continue;
            }
            let pid = raw.pid as u32;
            let cpu_ticks = raw.user_time.max(0) as u64 + raw.kernel_time.max(0) as u64;
            let disk_bytes = disk_counted.then(|| disk_counters(snapshot, offset, &raw)).flatten().unwrap_or_else(|| io_bytes(&raw));
            let mut row = ProcRow {
                pid,
                cpu: 0.0,
                mem: raw.private_ws.max(0) as u64,
                disk: 0,
                threads: raw.threads,
                handles: raw.handles,
            };
            let entry = match self.live.entry(pid) {
                Entry::Occupied(entry) if entry.get().created == raw.created => {
                    let old = entry.into_mut();
                    if elapsed > 0.0 {
                        row.cpu = (cpu_ticks.saturating_sub(old.cpu_ticks) as f64 * cpu_factor)
                            .clamp(0.0, 100.0) as f32;
                        row.disk = (disk_bytes.saturating_sub(old.disk_bytes) as f64 / elapsed) as u64;
                    }
                    old
                }
                entry => {
                    if matches!(&entry, Entry::Occupied(_)) {
                        removed.push(pid);
                        window_membership_changed |= self.windows.titles.remove(&pid).is_some();
                    }
                    let mut data = self.details.read(&raw, snapshot);
                    let exe_lower = data.exe.to_lowercase();
                    if !self.skip_texts {
                        self.details.describe(&mut data, &exe_lower);
                    }
                    let is_windows = is_windows(&data);
                    data.odd_place = !is_windows && trust::system_name(&data.name);
                    added.push(pid);
                    entry
                        .insert_entry(LiveProc {
                            data,
                            exe_lower,
                            created: raw.created,
                            cpu_ticks,
                            disk_bytes,
                            row,
                            seen: true,
                            is_windows,
                            described: !self.skip_texts,
                        })
                        .into_mut()
                }
            };
            entry.cpu_ticks = cpu_ticks;
            entry.disk_bytes = disk_bytes;
            entry.row = row;
            entry.seen = true;
            rows.push(row);
        }
        self.live.retain(|&pid, proc| {
            if std::mem::take(&mut proc.seen) {
                return true;
            }
            removed.push(pid);
            window_membership_changed |= self.windows.titles.remove(&pid).is_some();
            false
        });
        if self.details.paths.len() > self.live.len() + KEEP_TEXTS {
            let live_paths: HashSet<&str> =
                self.live.values().map(|p| p.exe_lower.as_str()).collect();
            self.details
                .paths
                .retain(|path, _| live_paths.contains(path.as_str()));
        }

        let windows = if self.windows_in == 0 {
            self.windows.refresh(&self.live).ok()
        } else {
            None
        };
        self.windows_in = (self.windows_in + 1) % WINDOW_INTERVAL;
        window_membership_changed |= windows.is_some();
        if window_membership_changed {
            self.window_exes.clear();
            for pid in self.windows.titles.keys() {
                let Some(proc) = self.live.get(pid) else {
                    continue;
                };
                if !proc.exe_lower.is_empty() && !self.window_exes.contains(&proc.exe_lower) {
                    self.window_exes.insert(proc.exe_lower.clone());
                }
            }
            for proc in self.live.values_mut() {
                proc.update_kind(&self.windows.titles, &self.window_exes);
            }
        }
        let added = added
            .into_iter()
            .filter_map(|pid| {
                let own = self.is_own(pid);
                let proc = self.live.get_mut(&pid)?;
                proc.data.own = own;
                if !window_membership_changed {
                    proc.update_kind(&self.windows.titles, &self.window_exes);
                }
                Some(proc.data.clone())
            })
            .collect();
        make_sample(t_ms, rows, added, removed, windows)
    }

    /// Tiêu đề cửa sổ hiện tại theo PID.
    pub fn window_titles(&self) -> &HashMap<u32, String> {
        &self.windows.titles
    }

    pub fn all_static(&self) -> Vec<ProcStatic> {
        self.live.values().map(|p| p.data.clone()).collect()
    }

    pub fn get_static(&self, pid: u32) -> Option<&ProcStatic> {
        self.live.get(&pid).map(|p| &p.data)
    }

    fn is_own(&self, pid: u32) -> bool {
        chain_is_own(pid, |pid| {
            self.live.get(&pid).map(|p| (p.data.ppid, p.created, p.data.name.eq_ignore_ascii_case(WEBVIEW_EXE)))
        })
    }

    pub fn exe_of(&self, pid: u32) -> Option<&str> {
        self.live
            .get(&pid)
            .map(|p| p.exe_lower.as_str())
            .filter(|exe| !exe.is_empty())
    }

}

/// Mẹ phải mở trước con. PID 4 (System) là ngoại lệ: Registry và Secure System ghi giờ bắt đầu sớm hơn nó. procview.js dùng cùng luật.
pub fn is_parent(parent: &ProcStatic, child: &ProcStatic) -> bool {
    child.ppid == parent.pid && child.pid != parent.pid && (parent.pid == 4 || parent.start_ms <= child.start_ms)
}

impl LiveProc {
    fn update_kind(&mut self, titles: &HashMap<u32, String>, window_exes: &HashSet<String>) {
        let kind = if self.is_windows {
            "windows"
        } else if titles.contains_key(&self.data.pid) || window_exes.contains(&self.exe_lower) {
            "app"
        } else {
            "background"
        };
        if self.data.kind != kind {
            self.data.kind.clear();
            self.data.kind.push_str(kind);
        }
    }
}

fn make_sample(
    t_ms: i64,
    rows: Vec<ProcRow>,
    added: Vec<ProcStatic>,
    removed: Vec<u32>,
    windows: Option<HashMap<u32, String>>,
) -> ProcSample {
    let (threads, handles) = rows.iter().fold((0u32, 0u32), |(threads, handles), row| {
        (
            threads.saturating_add(row.threads),
            handles.saturating_add(row.handles),
        )
    });
    let totals = Totals {
        processes: rows.len() as u32,
        threads,
        handles,
    };
    ProcSample {
        t_ms,
        rows,
        added,
        removed,
        totals,
        windows,
    }
}

/// Tiến trình giả cho test: (pid, ppid, lúc bắt đầu).
#[cfg(test)]
pub(crate) fn test_proc(pid: u32, ppid: u32, start_ms: i64) -> (ProcStatic, ProcRow) {
    let data = ProcStatic {
        pid, ppid, name: format!("p{pid}.exe"), exe: String::new(), odd_place: false, desc: String::new(), publisher: String::new(), cmd: String::new(),
        start_ms, session: 0, elevated: false, user: String::new(), kind: "background".into(), own: false,
    };
    (data, ProcRow { pid, cpu: 0.0, mem: 0, disk: 0, threads: 0, handles: 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Một mục SYSTEM_PROCESS_INFORMATION tự dựng: 2 luồng, khối số đo đĩa (nếu có), tên tệp, rồi `tail` byte đệm.
    fn entry(block: Option<(i64, i64)>, last: bool) -> Vec<u64> {
        let threads = 2;
        let after = size_of::<RawProc>() / 8 + threads * 10;
        let mut b = vec![0u64; after];
        b[0] = (threads as u64) << 32;
        (b[29], b[30]) = (7_000, 900); // bộ đếm đọc / ghi chung
        if let Some((r, w)) = block {
            b.extend([r as u64, w as u64, 1, 1, 0, 0]);
        }
        let name = b.len();
        b.extend([0x0061_0061_0061_0061; 4]); // "aaaa…"
        if !last {
            b[0] |= b.len() as u64 * 8;
            b.extend([0; 64]);
        }
        // địa chỉ của tên: sau khi mảng không còn dời chỗ nữa
        b[8] = b.as_ptr() as u64 + name as u64 * 8;
        b
    }

    fn disk_of(b: &[u64]) -> Option<u64> {
        let snapshot = bytes(b, size_of_val(b));
        let raw = unsafe { snapshot.as_ptr().cast::<RawProc>().read_unaligned() };
        assert_eq!(io_bytes(&raw), 7_900);
        disk_counters(snapshot, 0, &raw)
    }

    #[test]
    fn disk_figure_comes_from_the_disk_counters() {
        for last in [false, true] {
            assert_eq!(disk_of(&entry(Some((300, 20)), last)), Some(320));
            // không có khối số đo: không đọc nhầm tên tệp thành số
            assert_eq!(disk_of(&entry(None, last)), None);
            assert_eq!(disk_of(&entry(Some((-1, 20)), last)), None);
        }
        // số luồng vô lý: không đọc ra ngoài bộ đệm
        let mut b = entry(Some((300, 20)), true);
        b[0] = u64::from(u32::MAX) << 32;
        assert_eq!(disk_of(&b), None);
    }

    /// Bỏ qua mô tả lúc đo, đọc bù sau: ra đúng như đọc ngay.
    #[test]
    fn machine_texts_can_be_filled_in_later() {
        let me = std::process::id();
        let explorer = |s: &ProcSampler| s.live.values().find(|p| p.data.name.eq_ignore_ascii_case("explorer.exe")).map(|p| (p.data.desc.clone(), p.data.publisher.clone()));
        let mut now = ProcSampler::new();
        now.sample();
        let mut later = ProcSampler::new();
        later.skip_texts(true);
        let t = Instant::now();
        later.sample();
        let quick = t.elapsed();
        assert!(later.live.values().all(|p| p.data.desc.is_empty() && !p.described));
        assert!(later.live[&me].data.exe.len() > 3);
        let t = Instant::now();
        later.describe();
        println!("mẫu đầu không có mô tả: {quick:?}, đọc bù {} exe: {:?}", later.details.paths.len(), t.elapsed());
        assert_eq!(explorer(&later), explorer(&now));
        assert_eq!(later.live[&me].data.desc, now.live[&me].data.desc);
        assert!(later.live.values().all(|p| p.described));
        let t = Instant::now();
        later.describe();
        assert!(t.elapsed().as_millis() < 5);
    }

    /// Trên máy thật: ghi thẳng xuống đĩa được tính, đọc lại tệp đang nằm trong bộ nhớ đệm thì không.
    #[test]
    fn machine_disk_column_counts_the_disk_only() {
        use std::io::Write;
        use std::os::windows::fs::OpenOptionsExt;
        const MB: usize = 1 << 20;
        let path = std::env::temp_dir().join(format!("fomeg-disk-{}.tmp", std::process::id()));
        let mut s = ProcSampler::new();
        let me = std::process::id();
        let mut disk = || {
            s.sample();
            s.live[&me].disk_bytes as usize
        };
        let before = disk();
        // FILE_FLAG_WRITE_THROUGH
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).custom_flags(0x8000_0000).open(&path).unwrap();
        f.write_all(&vec![7u8; 16 * MB]).unwrap();
        drop(f);
        let written = disk();
        let read = std::fs::read(&path).unwrap().len();
        let after = disk();
        let counted = s.disk_counted == Some(true);
        let _ = std::fs::remove_file(&path);
        assert_eq!(read, 16 * MB);
        assert!(written - before >= 16 * MB, "ghi {} byte", written - before);
        // Windows Server (máy CI) mặc định không đếm riêng ổ đĩa: app dùng bộ đếm chung, có tính cả lần đọc lại
        assert!(!counted || after - written < 4 * MB, "đọc từ bộ nhớ đệm mà tính {} byte", after - written);
    }

    /// Lấy mẫu thật như luồng monitor: đọc được RAM của tiến trình SYSTEM và đường dẫn exe của chính test.
    #[test]
    fn machine_sampler_reads_system_and_own_process() {
        let mut s = ProcSampler::new();
        s.sample();
        let sample = s.sample();
        let mem = |pid: u32| sample.rows.iter().find(|r| r.pid == pid).map_or(0, |r| r.mem);
        let svchost: u64 = s.all_static().iter().filter(|p| p.name.eq_ignore_ascii_case("svchost.exe")).map(|p| mem(p.pid)).sum();
        assert!(svchost > 0, "phải đọc được RAM của svchost (tiến trình SYSTEM)");
        let me = std::process::id();
        assert!(mem(me) > 0);
        let exe = std::env::current_exe().unwrap();
        assert_eq!(s.exe_of(me).map(str::to_lowercase), Some(exe.to_string_lossy().to_lowercase()));
        assert!(super::super::metrics::MetricsSampler::new().sample().mem.total > 0);
    }
}
