use std::collections::HashMap;
use std::ffi::c_void;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use super::user_rights;
use crate::tr;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, LocalFree, ERROR_INVALID_DRIVE, ERROR_NOT_READY, GENERIC_WRITE, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW};
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
use windows::Win32::Security::{GetTokenInformation, IsValidSid, TokenUser, PSID, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, QueryDosDeviceW, VerQueryValueW, DELETE, FILE_FLAG_DELETE_ON_CLOSE};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock, ExpandEnvironmentStringsW};
use windows::Win32::System::SystemInformation::{GetSystemDirectoryW, GetSystemWindowsDirectoryW};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide_buf(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

/// Mọi tiến trình đang chạy: (PID, PID cha, tên exe). PID cha còn đó cả khi tiến trình cha đã thoát.
pub fn process_tree() -> Vec<(u32, u32, String)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            out.push((e.th32ProcessID, e.th32ParentProcessID, from_wide_buf(&e.szExeFile)));
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// Giờ hệ thống dạng FILETIME (cùng đồng hồ với giờ tạo tiến trình).
pub fn file_time_now() -> u64 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}

pub fn pwstr(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { p.to_string().unwrap_or_default() }
}

pub fn expand_env(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let w = wide(s);
    unsafe {
        let n = ExpandEnvironmentStringsW(PCWSTR(w.as_ptr()), None);
        if n == 0 {
            return s.to_string();
        }
        let mut buf = vec![0u16; n as usize + 1];
        ExpandEnvironmentStringsW(PCWSTR(w.as_ptr()), Some(&mut buf));
        from_wide_buf(&buf)
    }
}

/// Thư mục Windows thật theo API (GetSystemWindowsDirectoryW); None khi API lỗi.
pub fn system_windows_dir() -> Option<String> {
    let mut buf = [0u16; 260];
    let n = unsafe { GetSystemWindowsDirectoryW(Some(&mut buf)) } as usize;
    (n > 0 && n < buf.len()).then(|| String::from_utf16_lossy(&buf[..n]))
}

/// Thư mục Windows (nhớ sẵn). Đọc từ API, KHÔNG từ biến `windir`: tài khoản thường sửa được biến đó (HKCU\Environment)
/// mà app chạy quyền Admin dùng thư mục này để mở explorer.exe.
pub fn windir() -> String {
    static DIR: LazyLock<String> = LazyLock::new(|| system_windows_dir().unwrap_or_else(|| r"C:\Windows".into()));
    DIR.clone()
}

/// System32 thật (GetSystemDirectoryW, nhớ sẵn): mở mmc.exe / *.msc bằng đường dẫn tuyệt đối.
pub fn system_dir() -> PathBuf {
    static DIR: LazyLock<PathBuf> = LazyLock::new(|| {
        let mut buf = [0u16; 260];
        let n = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
        if n > 0 && n < buf.len() {
            PathBuf::from(String::from_utf16_lossy(&buf[..n]))
        } else {
            Path::new(&windir()).join("System32")
        }
    });
    DIR.clone()
}

/// Tên các khoá con; dừng ở lỗi đầu tiên. Thay cho winreg::enum_keys: khoá bị xoá trong lúc đọc thì hàm đó trả lỗi mãi, không bao giờ hết.
pub fn reg_keys(k: &winreg::RegKey) -> Vec<String> {
    reg_keys_full(k).0
}

/// Như trên, kèm lỗi làm danh sách dừng giữa chừng.
#[allow(clippy::disallowed_methods)]
pub fn reg_keys_full(k: &winreg::RegKey) -> (Vec<String>, Option<std::io::Error>) {
    let mut out = Vec::new();
    for name in k.enum_keys() {
        match name {
            Ok(n) => out.push(n),
            Err(e) => return (out, Some(e)),
        }
    }
    (out, None)
}

/// Mọi giá trị của một khoá registry. Thay cho winreg::enum_values: hàm đó dùng bộ đệm tên cố định 2.048 ký tự rồi
/// báo Windows kích thước lớn hơn khi tên dài hơn (tên giá trị được phép tới 16.383 ký tự) -> ghi tràn stack.
pub fn reg_values(k: &winreg::RegKey) -> Vec<(String, winreg::RegValue<'static>)> {
    reg_values_full(k).0
}

/// Như trên, kèm số giá trị phải bỏ qua (quá lớn, kiểu lạ, tên không phải Unicode hợp lệ, lỗi đọc giữa chừng).
pub fn reg_values_full(k: &winreg::RegKey) -> (Vec<(String, winreg::RegValue<'static>)>, usize) {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS};
    use windows::Win32::System::Registry::{RegEnumValueW, HKEY};
    const MAX_DATA: usize = 16 << 20;
    let (mut out, mut name, mut data) = (Vec::new(), vec![0u16; 16_384], vec![0u8; 4096]);
    let (mut i, mut skipped) = (0, 0);
    loop {
        let (mut nl, mut dl, mut ty) = (name.len() as u32, data.len() as u32, 0u32);
        let r = unsafe { RegEnumValueW(HKEY(k.raw_handle() as _), i, Some(PWSTR(name.as_mut_ptr())), &mut nl, None, Some(&mut ty), Some(data.as_mut_ptr()), Some(&mut dl)) };
        if r == ERROR_MORE_DATA && data.len() < MAX_DATA {
            let want = (dl as usize).max(data.len() * 2).min(MAX_DATA);
            data.resize(want, 0);
            continue;
        }
        if r == ERROR_MORE_DATA {
            i += 1; // giá trị quá lớn: bỏ qua, không dừng cả khoá
            skipped += 1;
            continue;
        }
        if r.is_err() {
            return (out, skipped + usize::from(r != ERROR_NO_MORE_ITEMS));
        }
        // tên dùng lại để tắt / bật mục nên không được đổi ký tự: tên hỏng thì bỏ qua
        match (reg_type(ty), String::from_utf16(&name[..(nl as usize).min(name.len())])) {
            (Some(vtype), Ok(n)) => out.push((n, winreg::RegValue { bytes: data[..(dl as usize).min(data.len())].to_vec().into(), vtype })),
            _ => skipped += 1,
        }
        i += 1;
    }
}

fn reg_type(t: u32) -> Option<winreg::enums::RegType> {
    use winreg::enums::RegType::*;
    [REG_NONE, REG_SZ, REG_EXPAND_SZ, REG_BINARY, REG_DWORD, REG_DWORD_BIG_ENDIAN, REG_LINK, REG_MULTI_SZ, REG_RESOURCE_LIST, REG_FULL_RESOURCE_DESCRIPTOR, REG_RESOURCE_REQUIREMENTS_LIST, REG_QWORD].into_iter().nth(t as usize)
}

/// Các vị trí ngay sau một đuôi tệp chạy được, theo thứ tự. Đuôi nằm giữa một tên (Booking.com\…, an.company\…) không tính.
fn exe_ends(c: &str) -> Vec<usize> {
    let lower = c.to_ascii_lowercase();
    let mut ends: Vec<usize> = [".exe", ".cmd", ".bat", ".com", ".lnk", ".vbs", ".ps1", ".dll"]
        .iter()
        .flat_map(|ext| lower.match_indices(ext).map(|(i, m)| i + m.len()))
        .filter(|&end| c[end..].chars().next().is_none_or(|n| !n.is_alphanumeric() && !matches!(n, '\\' | '.' | '_' | '-')))
        .collect();
    ends.sort_unstable();
    ends
}

/// Tách đường dẫn file thực thi từ một dòng lệnh (giống Get-ExePath trong bản cũ).
pub fn exe_path(cmd: &str) -> String {
    let mut c = expand_env(cmd.trim());
    if c.is_empty() {
        return c;
    }
    if let Some(rest) = c.strip_prefix(r"\??\") {
        c = rest.to_string();
    }
    if c.get(..12).is_some_and(|p| p.eq_ignore_ascii_case(r"\SystemRoot\")) {
        c = format!(r"{}\{}", windir(), &c[12..]);
    }
    if let Some(rest) = c.strip_prefix('"') {
        if let Some(e) = rest.find('"') {
            if e > 0 {
                return rest[..e].to_string();
            }
        }
    }
    let p = match exe_ends(&c).as_slice() {
        [] => c.split(' ').next().unwrap_or("").to_string(),
        [end] => c[..*end].to_string(),
        // nhiều chỗ cắt được (vd. thư mục tên "old.bat files"): lấy chỗ đầu tiên có tệp thật; không hỏi ổ mạng
        ends => {
            let end = if on_local_drive(&c) { ends.iter().find(|e| Path::new(&c[..**e]).is_file()) } else { None };
            c[..*end.unwrap_or(&ends[0])].to_string()
        }
    };
    if !p.is_empty() && !Path::new(&p).is_absolute() {
        let w = windir();
        for cand in [PathBuf::from(&w).join("System32").join(&p), PathBuf::from(&w).join(&p)] {
            if cand.is_file() {
                return cand.to_string_lossy().into_owned();
            }
        }
    }
    p
}

// Cache nhà phát hành: trong RAM + lưu ra đĩa (%LOCALAPPDATA%\fomeg-windows-app\pubcache.json),
// mỗi mục kèm thời gian sửa + kích thước file để tự làm mới khi file đổi.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct PubEntry {
    m: u64,
    s: u64,
    c: String,
}

#[derive(Default)]
struct PubCache {
    map: HashMap<String, PubEntry>,
    dirty: bool,
}

static PUB_CACHE: LazyLock<Mutex<PubCache>> = LazyLock::new(|| {
    let map = data_dir()
        .and_then(|d| std::fs::read(d.join("pubcache.json")).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    Mutex::new(PubCache { map, dirty: false })
});

/// Lúc sửa + kích thước của tệp. None cả khi tệp nằm trên mạng: không hỏi, máy chủ đang tắt thì mỗi lần hỏi chờ khoảng 20 giây.
pub(super) fn stamp(path: &str) -> Option<(u64, u64)> {
    if !on_local_drive(path) {
        return None;
    }
    let md = std::fs::metadata(path).ok()?;
    let m = md.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some((m, md.len()))
}

pub fn cached_publisher(path: &str) -> Option<String> {
    let (m, s) = stamp(path)?;
    let c = lock(&PUB_CACHE);
    let e = c.map.get(&path.to_lowercase())?;
    (e.m == m && e.s == s).then(|| e.c.clone())
}

/// Các tệp trong cache tự khai là của Microsoft.
pub fn cached_ms_paths() -> Vec<String> {
    lock(&PUB_CACHE).map.iter().filter(|(_, e)| is_ms_publisher(&e.c)).map(|(p, _)| p.clone()).collect()
}

/// Đọc CompanyName từ version resource của file (có cache). Trống khi tệp nằm trên mạng (`Item.network` cho biết vì sao).
pub fn publisher(path: &str) -> String {
    if !on_local_drive(path) {
        return String::new();
    }
    if let Some(v) = cached_publisher(path) {
        return v;
    }
    let v = company_name(path);
    if let Some((m, s)) = stamp(path) {
        let mut c = lock(&PUB_CACHE);
        c.map.insert(path.to_lowercase(), PubEntry { m, s, c: v.clone() });
        c.dirty = true;
    }
    v
}

pub fn save_publisher_cache() {
    let mut c = lock(&PUB_CACHE);
    if !c.dirty {
        return;
    }
    if let (Some(d), Ok(json)) = (data_dir(), serde_json::to_vec(&c.map)) {
        c.dirty = write_atomic(&d.join("pubcache.json"), &json).is_err();
    }
}

fn company_name(path: &str) -> String {
    let w = wide(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(w.as_ptr()), None);
        if size == 0 {
            return String::new();
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(PCWSTR(w.as_ptr()), None, size, buf.as_mut_ptr() as *mut c_void).is_err() {
            return String::new();
        }
        let block = buf.as_ptr() as *const c_void;
        let mut langs: Vec<(u16, u16)> = Vec::new();
        let mut p: *mut c_void = std::ptr::null_mut();
        let mut len: u32 = 0;
        let tq = wide(r"\VarFileInfo\Translation");
        if VerQueryValueW(block, PCWSTR(tq.as_ptr()), &mut p, &mut len).as_bool() && !p.is_null() && len >= 4 {
            let pairs = std::slice::from_raw_parts(p as *const u16, (len / 2) as usize);
            for ch in pairs.as_chunks::<2>().0 {
                langs.push((ch[0], ch[1]));
            }
        }
        langs.extend([(0x0409, 0x04B0), (0x0409, 0x04E4), (0x0000, 0x04B0)]);
        for (l, cp) in langs {
            let q = wide(&format!(r"\StringFileInfo\{l:04x}{cp:04x}\CompanyName"));
            let mut p: *mut c_void = std::ptr::null_mut();
            let mut len: u32 = 0;
            if VerQueryValueW(block, PCWSTR(q.as_ptr()), &mut p, &mut len).as_bool() && !p.is_null() && len > 0 {
                let s = std::slice::from_raw_parts(p as *const u16, len as usize);
                let v = from_wide_buf(s).trim().to_string();
                if !v.is_empty() {
                    return v;
                }
            }
        }
        String::new()
    }
}

/// CompanyName tự khai là của Microsoft. Muốn biết có đúng không thì dùng `trust::is_ms`.
pub fn is_ms_publisher(p: &str) -> bool {
    p.to_ascii_lowercase().contains("microsoft")
}

static TEST_DATA_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Chỉ cho tests/*.rs (link thư viện thường, không có cfg(test)): dữ liệu của app nằm trong thư mục tạm. Không dùng biến môi
/// trường vì bản release chạy quyền Admin cũng sẽ nghe theo.
#[doc(hidden)]
pub fn use_test_data_dir() {
    let _ = TEST_DATA_DIR.set(test_data_dir());
}

fn test_data_dir() -> PathBuf {
    std::env::temp_dir().join("fomeg-windows-app-test")
}

pub fn data_dir() -> Option<PathBuf> {
    // test không bao giờ đụng dữ liệu thật của người dùng
    if cfg!(test) {
        return Some(test_data_dir());
    }
    if let Some(d) = TEST_DATA_DIR.get() {
        return Some(d.clone());
    }
    std::env::var("LOCALAPPDATA").ok().filter(|d| !d.is_empty()).map(|d| Path::new(&d).join("fomeg-windows-app"))
}

/// Windows trả lời rõ là KHÔNG CÓ tệp / thư mục này (mã 2, 3). Trước khi xoá, ghi đè hay báo "xong", mọi lỗi khác (không đủ
/// quyền, bị khoá, ổ mạng không phản hồi) nghĩa là "không biết" -> dừng lại. Không dùng ErrorKind::NotFound: nó gộp cả ổ đĩa
/// không hợp lệ và máy mạng không tới được.
pub fn absent(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(2 | 3))
}

/// Đường dẫn đầy đủ tới một tệp trên ổ của chính máy này mà Windows trả lời rõ là không còn. Ổ mạng, ổ chưa cắm, không đủ quyền xem = không biết -> false.
pub fn file_missing(p: &str) -> bool {
    on_local_drive(p) && std::fs::metadata(p).is_err_and(|e| absent(&e))
}

/// Chương trình đứng đầu một dòng lệnh không còn trên máy (theo `file_missing`). Chỉ kết luận khi biết chắc chỗ kết thúc của đường dẫn: trong ngoặc kép,
/// hoặc sau một đuôi tệp chạy được; có nhiều chỗ cắt được thì mọi chỗ đều phải không còn. Không có đuôi thì Windows tự thêm ".exe" -> không kết luận.
pub fn program_missing(cmd: &str) -> bool {
    let c = expand_env(cmd.trim());
    let quoted = c.strip_prefix('"').map(|r| r.split('"').next().unwrap_or_default());
    let paths: Vec<&str> = match quoted {
        Some(q) => exe_ends(q).last().filter(|e| **e == q.len()).map(|_| q).into_iter().collect(),
        None => exe_ends(&c).into_iter().map(|e| &c[..e]).collect(),
    };
    !paths.is_empty() && paths.iter().all(|p| file_missing(p))
}

/// Như absent, cho registry (1018 = khoá đang bị xoá).
pub fn reg_absent(e: &std::io::Error) -> bool {
    absent(e) || e.raw_os_error() == Some(1018)
}

/// Đọc tệp JSON của app. Chưa có -> giá trị mặc định; nội dung hỏng -> đổi tên thành .bad (không mất dữ liệu) rồi coi như chưa
/// có; không đọc được -> Err, nơi gọi KHÔNG được ghi đè tệp.
pub fn read_json<T: serde::de::DeserializeOwned + Default>(p: &Path) -> std::io::Result<T> {
    let b = match std::fs::read(p) {
        Ok(b) => b,
        Err(e) if absent(&e) => return Ok(T::default()),
        Err(e) => return Err(e),
    };
    match serde_json::from_slice(&b) {
        Ok(v) => Ok(v),
        Err(e) => {
            log_line(&format!("Tệp hỏng, giữ lại bản .bad: {} ({e})", p.display()));
            user_rights::rename(p, p.with_extension("json.bad"))?;
            Ok(T::default())
        }
    }
}

/// Mã hoá / giải mã bằng DPAPI của tài khoản đang chạy (tài khoản hoặc máy khác không mở được).
pub fn dpapi(bytes: &mut [u8], protect: bool) -> windows::core::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len())?,
        pbData: bytes.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // Windows chỉ đọc vùng input và cấp phát vùng output bằng LocalAlloc.
    let result = unsafe {
        if protect {
            CryptProtectData(
                &input,
                PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    let mut data = Vec::new();
    if !output.pbData.is_null() {
        // Vùng nhớ do DPAPI cấp phát vẫn hợp lệ cho đến khi gọi LocalFree.
        unsafe {
            if result.is_ok() {
                let output_bytes =
                    std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
                data.extend_from_slice(output_bytes);
                output_bytes.fill(0);
            }
            let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        }
    }
    result.map(|()| data)
}

/// Ghi trọn tệp: tệp tạm (tên có PID vì app và chương trình MCP cùng ghi thư mục này) -> đẩy xuống đĩa -> đổi tên. Lỗi giữa
/// chừng thì tệp cũ còn nguyên.
pub fn write_atomic(p: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let _user = user_rights::enter()?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension(format!("{}.tmp", std::process::id()));
    let r = std::fs::File::create(&tmp).and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all())).and_then(|()| std::fs::rename(&tmp, p));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// Thư mục log người dùng chọn (Cài đặt → Nhật ký), lưu một dòng trong `<data_dir>\log_dir.txt`.
/// Đọc một lần rồi giữ trong bộ nhớ; `set_log_dir` cập nhật cả hai. None = mặc định (data_dir).
static LOG_DIR: std::sync::Mutex<Option<Option<PathBuf>>> = std::sync::Mutex::new(None);

fn custom_log_dir() -> Option<PathBuf> {
    let known = lock(&LOG_DIR).clone();
    if let Some(v) = known {
        return v;
    }
    let v = data_dir()
        .and_then(|d| std::fs::read_to_string(d.join("log_dir.txt")).ok())
        .map(|s| PathBuf::from(s.trim()))
        .and_then(|p| resolve_log_dir(&p).ok());
    *lock(&LOG_DIR) = Some(v.clone());
    v
}

/// App chạy bằng quyền Admin: không ghi log vào thư mục hệ thống / Program Files / gốc ổ, kể cả khi tệp cấu hình bị sửa tay.
fn log_dir_allowed(p: &Path) -> bool {
    let s = p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    if !p.is_absolute() || s.starts_with(r"\\") || super::du::protected(&s) {
        return false;
    }
    let env = |k: &str| std::env::var(k).unwrap_or_default().trim_end_matches('\\').to_lowercase();
    !["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .iter()
        .map(|k| env(k))
        .any(|root| !root.is_empty() && (s == root || s.starts_with(&format!("{root}\\"))))
}

fn log_dir_io_error(e: std::io::Error) -> String {
    tr!("app.err.log_dir_unwritable", err = e.to_string())
}

fn missing_log_path(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::NotFound
        || e.raw_os_error().is_some_and(|code| {
            code as u32 == ERROR_INVALID_DRIVE.0 || code as u32 == ERROR_NOT_READY.0
        })
}

fn checked_log_dir(resolved: &Path) -> Result<PathBuf, String> {
    let resolved = resolved.to_str().ok_or_else(|| tr!("app.err.log_dir_protected"))?;
    let p = Path::new(resolved.strip_prefix(r"\\?\").unwrap_or(resolved));
    if !log_dir_allowed(p) {
        return Err(tr!("app.err.log_dir_protected"));
    }
    Ok(p.to_owned())
}

fn resolve_log_dir(p: &Path) -> Result<PathBuf, String> {
    if !log_dir_allowed(p) {
        return Err(tr!("app.err.log_dir_protected"));
    }
    let path = std::path::absolute(p).map_err(log_dir_io_error)?;
    for ancestor in path.ancestors() {
        match std::fs::canonicalize(ancestor) {
            Ok(mut resolved) => {
                let tail = path.strip_prefix(ancestor).expect("đường dẫn phải chứa thư mục cha");
                if !tail.as_os_str().is_empty() {
                    resolved.push(tail);
                }
                return checked_log_dir(&resolved);
            }
            Err(e) if missing_log_path(&e) => {
                // Junction hoặc symlink còn tồn tại dù đích biến mất thì không thể xác minh.
                if !std::fs::symlink_metadata(ancestor).is_err_and(|e| missing_log_path(&e)) {
                    return Err(log_dir_io_error(e));
                }
            }
            Err(e) => return Err(log_dir_io_error(e)),
        }
    }
    // Ổ đĩa có thể chưa được gắn; giữ đường dẫn nếu nó vẫn hợp lệ.
    checked_log_dir(&path)
}

/// Thư mục chứa log.txt: thư mục người dùng chọn, không thì data_dir.
pub fn log_dir() -> Option<PathBuf> {
    custom_log_dir().or_else(data_dir)
}

pub fn log_dir_is_custom() -> bool {
    custom_log_dir().is_some()
}

/// Đổi thư mục log (None = về mặc định). Chuyển log.txt cũ sang chỗ mới nếu chỗ mới chưa có.
pub fn set_log_dir(dir: Option<&str>) -> Result<(), String> {
    let old = log_path();
    // cả hàm bằng quyền thường, kể cả lần ghi thử: thư mục chỉ Admin ghi được thì báo ngay ở đây (log_line cũng ghi bằng quyền thường)
    let _user = user_rights::enter().map_err(log_dir_io_error)?;
    let new_dir = match dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) => {
            let requested = Path::new(d);
            let before = resolve_log_dir(requested)?;
            std::fs::create_dir_all(&before).map_err(log_dir_io_error)?;
            let after = std::fs::canonicalize(requested).map_err(log_dir_io_error)?;
            let p = checked_log_dir(&after)?;
            if p != before {
                return Err(tr!("app.err.log_dir_protected"));
            }
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let probe = p.join(format!(".fomeg-write-test-{}-{stamp}", std::process::id()));
            // Xoá đúng tệp vừa tạo khi đóng handle, không xoá theo tên đường dẫn.
            std::fs::OpenOptions::new()
                .access_mode(GENERIC_WRITE.0 | DELETE.0)
                .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
                .create_new(true)
                .open(probe)
                .map_err(|e| tr!("app.err.log_dir_unwritable", err = e.to_string()))?;
            Some(p)
        }
        None => None,
    };
    let cfg = data_dir().ok_or_else(|| tr!("app.err.no_log_dir"))?;
    std::fs::create_dir_all(&cfg).map_err(|e| e.to_string())?;
    match &new_dir {
        Some(p) => std::fs::write(cfg.join("log_dir.txt"), p.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?,
        None => match std::fs::remove_file(cfg.join("log_dir.txt")) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(tr!("app.err.log_dir_reset", err = e.to_string())),
        },
    }
    *lock(&LOG_DIR) = Some(new_dir);
    if let (Some(o), Some(n)) = (old, log_path()) {
        if o != n && o.is_file() && !n.exists() && std::fs::copy(&o, &n).is_ok() {
            let _ = std::fs::remove_file(&o);
        }
    }
    Ok(())
}

pub fn log_path() -> Option<PathBuf> {
    log_dir().map(|d| d.join("log.txt"))
}

pub fn log_line(msg: &str) {
    // thư mục người dùng chọn không ghi được (ổ rời đã rút…) -> ghi ở thư mục mặc định để không mất dòng nào
    let _ = log_dir().is_some_and(|d| append_log(&d, msg)) || data_dir().is_some_and(|d| append_log(&d, msg));
}

pub(super) fn append_log(dir: &Path, msg: &str) -> bool {
    use std::io::Write;
    let Ok(_user) = user_rights::enter() else { return false };
    let _ = std::fs::create_dir_all(dir);
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("log.txt"))
        .and_then(|mut f| writeln!(f, "{}  {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), msg))
        .is_ok()
}

/// Khoảng thời gian cho câu gửi trợ lý (không dịch).
pub fn ago(s: u64) -> String {
    match s {
        0..120 => format!("{s} giây"),
        120..7_200 => format!("{} phút", s / 60),
        _ => format!("{} giờ", s / 3_600),
    }
}

/// "lúc 14:05 23/12, 20 phút trước" cho câu gửi trợ lý (không dịch).
pub fn when(t: std::time::Instant) -> String {
    let age = t.elapsed();
    let at = chrono::Local::now() - chrono::Duration::from_std(age).unwrap_or_default();
    format!("lúc {}, {} trước", at.format("%H:%M %d/%m"), ago(age.as_secs()))
}

/// Cắt chữ dài để hiển thị / gửi cho model (tên giá trị registry có thể dài tới 16.383 ký tự).
pub fn ellipsis(s: &str, max: usize) -> std::borrow::Cow<'_, str> {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]).into(),
        None => s.into(),
    }
}

/// SID dạng chuỗi ("S-1-5-21-…"); None khi SID không hợp lệ.
fn sid_string(sid: PSID) -> Option<String> {
    if sid.0.is_null() || !unsafe { IsValidSid(sid) }.as_bool() {
        return None;
    }
    let mut text = PWSTR::null();
    unsafe { ConvertSidToStringSidW(sid, &mut text) }.ok()?;
    // Windows cấp chuỗi bằng LocalAlloc
    let s = unsafe { text.to_string() }.ok();
    let _ = unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
    s
}

/// SID chủ sở hữu của một tệp / thư mục; None khi không đọc được.
pub fn owner_sid(path: &str) -> Option<String> {
    use windows::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows::Win32::Security::{OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
    let w: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let (mut sid, mut sd) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
    let e = unsafe { GetNamedSecurityInfoW(PCWSTR(w.as_ptr()), SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION, Some(&mut sid), None, None, None, &mut sd) };
    if e.is_err() {
        return None;
    }
    // `sid` trỏ vào bên trong `sd`: đổi ra chữ trước khi trả bộ nhớ
    let s = sid_string(sid);
    let _ = unsafe { LocalFree(Some(HLOCAL(sd.0))) };
    s
}

/// SID của tài khoản trong một token đã mở với TOKEN_QUERY (người gọi đóng token).
fn token_user_sid(token: HANDLE) -> Result<String, String> {
    // bộ đệm căn chỉnh đủ cho TOKEN_USER + SID
    let mut buf = [0usize; 64];
    let mut used = 0;
    unsafe { GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr().cast()), size_of_val(&buf) as u32, &mut used) }.map_err(|e| win_err(&e))?;
    let sid = unsafe { (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    sid_string(sid).ok_or_else(|| tr!("common.unknown_error"))
}

/// SID dạng chuỗi của tài khoản đang chạy tiến trình này.
pub fn current_user_sid() -> Result<String, String> {
    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.map_err(|e| win_err(&e))?;
    let r = token_user_sid(token);
    let _ = unsafe { CloseHandle(token) };
    r
}

/// SID dạng chuỗi của tài khoản chạy tiến trình `pid`; None khi không mở được tiến trình / token.
pub fn process_user_sid(pid: u32) -> Option<String> {
    let p = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut token = HANDLE::default();
    let opened = unsafe { OpenProcessToken(p, TOKEN_QUERY, &mut token) };
    let _ = unsafe { CloseHandle(p) };
    opened.ok()?;
    let s = token_user_sid(token).ok();
    let _ = unsafe { CloseHandle(token) };
    s
}

/// Khối môi trường Windows dựng cho phiên mới của tài khoản `token` (đọc lại từ registry, kết thúc bằng hai NUL).
pub fn environment_block(token: HANDLE) -> windows::core::Result<Vec<u16>> {
    let mut block = std::ptr::null_mut();
    unsafe { CreateEnvironmentBlock(&mut block, Some(token), false) }?;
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

/// Biến môi trường một chương trình mở LÚC NÀY sẽ có: (TÊN viết hoa, giá trị). Không lấy môi trường của chính app: nó dừng ở lúc mở app,
/// biến đã xoá vẫn còn trong đó.
pub fn session_env() -> Option<HashMap<String, String>> {
    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | windows::Win32::Security::TOKEN_DUPLICATE, &mut token) }.ok()?;
    let block = environment_block(token);
    let _ = unsafe { CloseHandle(token) };
    Some(
        block
            .ok()?
            .split(|&c| c == 0)
            .filter_map(|s| {
                let s = String::from_utf16_lossy(s);
                // bỏ các mục ẩn "=C:=C:\…"
                let i = s.find('=').filter(|&i| i > 0)?;
                Some((s[..i].to_uppercase(), s[i + 1..].to_owned()))
            })
            .collect(),
    )
}

/// Ổ mạng đã gắn và được nhớ cho lần đăng nhập sau (`HKCU\Network\<chữ>`): (chữ ổ, \\máy\thư mục). Cửa sổ quyền Admin có danh sách ổ
/// riêng nên không thấy các chữ này. Chỉ đọc registry, không chạm mạng.
pub fn saved_network_drives() -> Vec<(char, String)> {
    let Ok(k) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey_with_flags("Network", winreg::enums::KEY_READ) else { return Vec::new() };
    let mut v: Vec<(char, String)> = reg_keys(&k)
        .into_iter()
        .filter(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_alphabetic())
        .filter_map(|n| Some((n.chars().next()?.to_ascii_uppercase(), k.open_subkey_with_flags(&n, winreg::enums::KEY_READ).ok()?.get_value::<String, _>("RemotePath").ok()?)))
        .filter(|(_, r)| r.starts_with(r"\\"))
        .collect();
    v.sort_unstable();
    v
}

/// Chữ cái ổ đĩa trỏ tới đâu, chỉ hỏi bảng tên thiết bị trên máy (không chạm mạng: hỏi loại ổ của một ổ mạng mất kết nối có thể treo
/// hàng chục giây). None = lúc này không có ổ mang chữ cái đó.
pub fn drive_is_network(letter: char) -> Option<bool> {
    let name = wide(&format!("{letter}:"));
    let mut buf = [0u16; 512];
    if unsafe { QueryDosDeviceW(PCWSTR(name.as_ptr()), Some(&mut buf)) } == 0 {
        return None;
    }
    let t = from_wide_buf(&buf).to_ascii_lowercase();
    // subst trỏ vào thư mục mạng: "\??\UNC\máy\…"
    Some(["lanmanredirector", r"\device\mup", "webdavredirector", "rdpdr", r"\??\unc\"].iter().any(|k| t.contains(k)))
}

/// Chữ ổ của một đường dẫn đầy đủ (`C:\…`, `\\?\C:\…`).
fn drive_of(p: &str) -> Option<char> {
    let p = p.strip_prefix(r"\\?\").unwrap_or(p);
    p.chars().next().filter(|c| c.is_ascii_alphabetic() && p.get(1..3) == Some(r":\"))
}

/// Đường dẫn nằm trên ổ của chính máy này (không phải `\\máy\…`, ổ mạng, chữ cái không có ổ). Hỏi TRƯỚC mọi lệnh đọc đĩa với đường dẫn
/// do nơi khác khai: một ổ mạng mất kết nối treo hàng chục giây.
pub fn on_local_drive(p: &str) -> bool {
    drive_of(p).is_some_and(|c| drive_is_network(c) == Some(false))
}

/// Đường dẫn nằm trên mạng: `\\máy\…`, chữ của một ổ mạng, hoặc ổ mạng đã nhớ mà phiên này không thấy (`saved_network_drives`).
pub fn on_network(p: &str, saved: &[(char, String)]) -> bool {
    match drive_of(p) {
        Some(c) => drive_is_network(c).unwrap_or_else(|| saved.iter().any(|(s, _)| s.eq_ignore_ascii_case(&c))),
        None => match p.strip_prefix(r"\\?\") {
            Some(rest) => rest.get(..4).is_some_and(|u| u.eq_ignore_ascii_case(r"UNC\")),
            None => p.starts_with(r"\\") && !p.starts_with(r"\\."),
        },
    }
}

/// Tên tài khoản của một SID dạng chuỗi; không tra được thì trả chính SID.
pub fn sid_account(sid: &str) -> String {
    let w = wide(sid);
    let mut p = PSID::default();
    if unsafe { ConvertStringSidToSidW(PCWSTR(w.as_ptr()), &mut p) }.is_err() {
        return sid.to_owned();
    }
    let name = super::procs::account_name(p);
    let _ = unsafe { LocalFree(Some(HLOCAL(p.0))) };
    if name.is_empty() { sid.to_owned() } else { name }
}

/// Câu báo khi Windows từ chối truy cập: app chưa có quyền Admin thì mời mở lại, đã có rồi thì mục đó được bảo vệ.
pub fn access_denied() -> String {
    if crate::is_elevated() { tr!("errors.protected") } else { tr!("errors.need_admin") }
}

/// Lỗi ghi registry đổi ra chữ.
pub fn reg_err(e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::PermissionDenied { access_denied() } else { e.to_string() }
}

/// Khoá, kể cả khi một luồng đã sập trong lúc giữ khoá này (poison): việc còn lại của app vẫn chạy tiếp với dữ liệu đang có.
pub fn lock<T: ?Sized>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Chạy `f` cho từng phần tử trên tối đa `max` luồng, trả kết quả theo đúng thứ tự. Luồng gọi cũng làm: Windows không cấp thêm được
/// luồng thì việc vẫn xong, chỉ chậm hơn.
pub fn parallel<T: Sync, R: Send>(items: &[T], max: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    // một phần tử làm `f` sập: phần còn lại không bị kéo theo, nhưng người gọi phải biết vì kết quả thiếu một dòng -> sập ở cuối
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out = std::sync::Mutex::new(Vec::with_capacity(items.len()));
    let work = || loop {
        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let Some(x) = items.get(i) else { break };
        let r = f(x);
        lock(&out).push((i, r));
    };
    std::thread::scope(|s| {
        for _ in 1..max.min(items.len()) {
            if std::thread::Builder::new().spawn_scoped(s, work).is_err() {
                break;
            }
        }
        work();
    });
    let mut v = out.into_inner().unwrap_or_default();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

/// Thông báo lỗi Windows dễ hiểu bằng tiếng Việt cho các mã hay gặp.
pub fn win_err(e: &windows::core::Error) -> String {
    let code = (e.code().0 as u32) & 0xFFFF;
    let facility_win32 = (e.code().0 as u32) >> 16 == 0x8007;
    if facility_win32 {
        match code {
            5 => return access_denied(),
            1223 => return tr!("errors.declined"),
            1051 => return tr!("services.err.has_dependents"),
            1052 => return tr!("services.err.not_accepted"),
            1053 => return tr!("services.err.no_response"),
            1056 => return tr!("services.err.already_running"),
            1058 => return tr!("services.err.disabled"),
            1060 => return tr!("services.err.not_found"),
            1062 => return tr!("services.err.not_running"),
            1068 => return tr!("services.err.dependency_failed"),
            _ => {}
        }
    }
    let m = e.message();
    if m.trim().is_empty() {
        tr!("errors.code", code = format!("{:08X}", e.code().0 as u32))
    } else {
        m.trim().to_string()
    }
}

#[cfg(test)]
mod missing_tests {
    use super::*;

    #[test]
    fn a_program_is_missing_only_when_windows_says_so() {
        let dir = std::env::temp_dir().join(format!("fomeg missing {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let here = dir.join("co.exe");
        std::fs::write(&here, "x").unwrap();
        let (d, here) = (dir.to_string_lossy().into_owned(), here.to_string_lossy().into_owned());
        let gone = |cmd: String| program_missing(&cmd);

        assert!(!file_missing(&here) && file_missing(&format!(r"{d}\mat.exe")) && file_missing(&format!(r"{d}\khong-co\mat.exe")));
        assert!(gone(format!(r#""{d}\mat.exe" /S"#)) && gone(format!(r"{d}\mat.exe /S")) && gone(format!(r"{d}\mat.exe")));
        assert!(!gone(format!(r#""{here}" /S"#)) && !gone(format!("{here} /S")));
        // cắt được ở hai chỗ, một chỗ có tệp thật
        assert!(!gone(format!(r"{here} --mo {d}\mat.exe")));
        // không biết đường dẫn dừng ở đâu, hoặc Windows còn thêm đuôi
        assert!(!gone(format!(r"{d}\mat /S")) && !gone(format!(r#""{d}\co" /S"#)));
        // tên trần, tìm trong PATH; đường dẫn tương đối; biến không có thật
        for c in ["powershell.exe -File x.ps1", "MsiExec.exe /X{0}", r"..\mat.exe", r"%khong_co_bien_nay%\mat.exe", "", "\"\""] {
            assert!(!gone(c.to_owned()), "{c}");
        }
        // máy khác, ổ không có
        let free = ('D'..='Z').rev().find(|&l| drive_is_network(l).is_none()).unwrap();
        assert!(!gone(format!(r"{free}:\Game\mat.exe")) && !gone(r"\\may-khong-co\chung\mat.exe".to_owned()));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_keeps_the_order_and_the_limit() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (now, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let items: Vec<usize> = (0..40).collect();
        let out = parallel(&items, 4, |&i| {
            most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(2));
            now.fetch_sub(1, Ordering::SeqCst);
            i * 2
        });
        assert_eq!(out, items.iter().map(|i| i * 2).collect::<Vec<_>>());
        assert!((1..=4).contains(&most.into_inner()));
        assert!(parallel(&[] as &[u8], 4, |_| 0).is_empty());
        assert_eq!(parallel(&[7], 0, |x| x + 1), [8]);
    }

    #[test]
    fn log_dir_refuses_system_folders() {
        let win = std::env::var("SystemRoot").unwrap_or_else(|_| "C:/Windows".into());
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:/Program Files".into());
        for bad in ["C:/", "C:", "relative/logs", "//server/share/logs"] {
            assert!(!log_dir_allowed(Path::new(&bad.replace('/', "\\"))), "{bad}");
        }
        assert!(!log_dir_allowed(&Path::new(&win).join("System32")));
        assert!(!log_dir_allowed(&Path::new(&pf).join("Some App")));
        assert!(log_dir_allowed(&std::env::temp_dir().join("fomeg-logs")));
    }

    #[test]
    fn exe_path_parsing() {
        assert_eq!(exe_path(r#""C:\Program Files\A b\x.exe" --min"#), r"C:\Program Files\A b\x.exe");
        assert_eq!(exe_path(r"C:\Tools\app.exe -silent"), r"C:\Tools\app.exe");
        assert!(exe_path(r"%windir%\system32\svchost.exe -k netsvcs").to_lowercase().ends_with(r"\system32\svchost.exe"));
        assert!(exe_path(r"\SystemRoot\System32\smss.exe").to_lowercase().ends_with(r"\system32\smss.exe"));
        assert!(exe_path("rundll32.exe foo.dll,Bar").to_lowercase().ends_with(r"\system32\rundll32.exe"));
        // chữ có dấu ở mọi vị trí, kể cả ngay chỗ so với "\SystemRoot\"
        for dir in [r"C:\Users\Trần", r"C:\Users\Lê", r"C:\Users\Đức\Ứng dụng", r"D:\Phần mềm", r"D:\Tài liệu", r"D:\Ứng dụng", r"D:\İstanbul"] {
            let exe = format!(r"{dir}\UniKey\UniKeyNT.exe");
            assert_eq!(exe_path(&exe), exe);
            assert_eq!(exe_path(&format!("{exe} -silent")), exe);
            assert_eq!(exe_path(&format!("\"{exe}\" -silent")), exe);
        }
        for i in 0..24 {
            exe_path(&format!("{}ệ.exe", "a".repeat(i)));
            exe_path(&format!("\"{}ệ", "a".repeat(i)));
        }
        // đuôi tệp nằm giữa tên thư mục
        assert_eq!(exe_path(r"C:\Program Files\Booking.com\agent.exe /q"), r"C:\Program Files\Booking.com\agent.exe");
        assert_eq!(exe_path(r"C:\Users\an.company\my.exe-tools\x.bat"), r"C:\Users\an.company\my.exe-tools\x.bat");
        assert_eq!(exe_path(r"C:\Tools\app.exe C:\Tools\other.exe"), r"C:\Tools\app.exe", "không tệp nào có thật -> chỗ đầu");
    }

    /// Tệp trên mạng không bao giờ được hỏi (tên máy không có thật ở đây mà bị hỏi là mất hàng chục giây).
    #[test]
    fn files_on_the_network_are_never_touched() {
        let t = std::time::Instant::now();
        let sys = std::env::var("SystemDrive").unwrap();
        let free = ('D'..='Z').rev().find(|&l| drive_is_network(l).is_none()).unwrap();
        let saved = [(free, r"\\may-khong-co-that\chung".to_owned())];
        let (cmd, far) = (format!(r"{sys}\Windows\System32\cmd.exe"), r"\\may-khong-co-that\chung\app.exe");
        for p in [far.to_owned(), r"\\?\UNC\may-khong-co-that\chung\app.exe".into(), format!(r"{free}:\app.exe")] {
            assert!(on_network(&p, &saved) && !on_local_drive(&p), "{p}");
            assert_eq!((stamp(&p), publisher(&p), super::super::icons::icon_data_url(&p)), (None, String::new(), None), "{p}");
            assert!(!super::super::trust::ms_file(&p));
        }
        for p in [cmd.clone(), format!(r"\\?\{cmd}")] {
            assert!(on_local_drive(&p) && !on_network(&p, &saved) && stamp(&p).is_some() && !publisher(&p).is_empty(), "{p}");
        }
        for p in ["", "app.exe", r"\\.\pipe\x", r"\\?\Volume{0}\x", &format!(r"{free}:\app.exe")] {
            assert!(!on_network(p, &[]) && !on_local_drive(p), "{p}");
        }
        assert_eq!(exe_path(&format!(r"{far} \\may-khong-co-that\chung\b.exe")), far);
        assert!(t.elapsed().as_secs() < 3, "{:?}", t.elapsed());
    }

    /// Tên giá trị registry dài tới giới hạn của Windows (16.383 ký tự) đọc được đủ, đúng thứ tự, đúng dữ liệu.
    #[test]
    fn unreadable_is_not_absent() {
        let dir = std::env::temp_dir().join(format!("fomeg-json-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("h.json");
        assert_eq!(read_json::<Vec<u32>>(&p).unwrap(), Vec::<u32>::new(), "chưa có tệp");
        write_atomic(&p, b"[1,2]").unwrap();
        write_atomic(&p, b"[1,2,3]").unwrap();
        assert_eq!(read_json::<Vec<u32>>(&p).unwrap(), [1, 2, 3]);
        std::fs::write(&p, b"[1,2").unwrap();
        assert!(read_json::<Vec<u32>>(&p).unwrap().is_empty());
        assert_eq!(std::fs::read(dir.join("h.json.bad")).unwrap(), b"[1,2", "bản hỏng được giữ lại");
        // có đó mà không đọc / ghi được (ở đây: là thư mục) -> báo lỗi, không coi là trống, không để lại tệp tạm
        std::fs::create_dir(&p).unwrap();
        assert!(read_json::<Vec<u32>>(&p).is_err());
        assert!(write_atomic(&p, b"[]").is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn long_registry_names_are_read_whole() {
        // hive riêng trong tệp tạm: không đụng registry của máy
        let dir = std::env::temp_dir().join(format!("fomeg-reg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let k = winreg::RegKey::load_app_key(dir.join("test.dat"), false).unwrap();
        let names: Vec<String> = [1, 2_046, 2_047, 2_048, 2_049, 5_000, 16_383].map(|n| "x".repeat(n)).into();
        for n in &names {
            k.set_value(n, &format!("giá trị {}", n.len())).unwrap();
        }
        k.set_value("to", &"y".repeat(40_000)).unwrap();
        let (got, skipped) = reg_values_full(&k);
        assert_eq!((got.len(), skipped), (names.len() + 1, 0));
        for n in &names {
            let v = &got.iter().find(|(g, _)| g == n).unwrap().1;
            assert_eq!(<String as winreg::types::FromRegValue>::from_reg_value(v).unwrap(), format!("giá trị {}", n.len()));
        }
        assert_eq!(got.iter().find(|(n, _)| n == "to").unwrap().1.bytes.len(), 80_002);
        drop(k);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ellipsis_keeps_short_text() {
        assert_eq!(ellipsis("Tiếng Việt", 10), "Tiếng Việt");
        assert_eq!(ellipsis("Tiếng Việt", 5), "Tiếng…");
    }

    #[test]
    fn user_sid_of_this_process() {
        let me = current_user_sid().unwrap();
        assert!(me.starts_with("S-1-5-"), "{me}");
        assert_eq!(process_user_sid(std::process::id()).as_deref(), Some(me.as_str()));
        assert_eq!(process_user_sid(0), None, "PID 0 (System Idle) không mở được");
    }

    #[test]
    fn windows_folders_come_from_the_api() {
        let win = PathBuf::from(windir());
        assert!(win.is_absolute() && win.join("explorer.exe").is_file(), "{win:?}");
        let sys = system_dir();
        let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
        assert!(lower(&sys).starts_with(lower(&win)) && sys.join("mmc.exe").is_file(), "{sys:?}");
        assert_eq!(system_windows_dir().as_deref(), Some(windir().as_str()));
    }
}

