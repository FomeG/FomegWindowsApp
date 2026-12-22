// Cái gì được coi là của Windows / Microsoft. Tên tệp và CompanyName do chương trình tự khai nên không đủ:
//  - Tên tiến trình hệ thống (lsass.exe, services.exe…) chỉ tính khi exe nằm trong System32, hoặc khi không đọc được đường dẫn.
//  - Nhãn Microsoft của mục khởi động / dịch vụ: CompanyName là Microsoft VÀ tệp nằm trong phần chỉ Admin ghi được của thư mục Windows,
//    hoặc do TrustedInstaller giữ, hoặc có chữ ký số hợp lệ của Microsoft. Chương trình của Windows được gọi để chạy thứ khác
//    (rundll32 x.dll, cmd /c …, wscript x.vbs) thì không phải mục của Microsoft.
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{LazyLock, Mutex};

use windows::core::GUID;
use windows::Win32::Security::Cryptography::{CertGetNameStringW, CERT_CONTEXT, CERT_NAME_ATTR_TYPE};

use super::util::{self, lock, owner_sid, stamp, wide, windir};
use super::Item;
use super::track::GENERIC_HOSTS;

pub const TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

const SYSTEM_NAMES: &[&str] = &[
    "system", "secure system", "registry", "memory compression", "memcompression", "system idle process", "smss.exe", "csrss.exe",
    "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "lsaiso.exe", "svchost.exe", "fontdrvhost.exe", "dwm.exe",
];
const CRITICAL_EXES: &[&str] = &["smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe"];

/// Các chỗ trong thư mục Windows mà tài khoản thường tạo được tệp.
const OPEN_DIRS: &[&str] = &[
    r"temp\", r"tasks\", r"tracing\", r"debug\wia\", r"registration\crmlog\", r"system32\tasks\", r"system32\fxstmp\", r"system32\com\dmp\",
    r"system32\spool\drivers\color\", r"system32\spool\printers\", r"system32\spool\servers\", r"system32\microsoft\crypto\rsa\machinekeys\",
    r"syswow64\tasks\", r"syswow64\fxstmp\", r"syswow64\com\dmp\",
];

/// Phần còn lại của đường dẫn (chữ thường) sau thư mục Windows; None khi nằm ngoài.
fn windows_rest(path: &str) -> Option<String> {
    let p = path.replace('/', "\\").to_lowercase();
    let root = windir().to_lowercase();
    Some(p.strip_prefix(root.trim_end_matches('\\'))?.strip_prefix('\\')?.to_string())
}

/// Tệp nằm trong phần của thư mục Windows mà chỉ Admin ghi được.
pub fn in_windows(path: &str) -> bool {
    windows_rest(path).is_some_and(|r| !r.split('\\').any(|s| s == "..") && !OPEN_DIRS.iter().any(|d| r.starts_with(d)))
}

pub fn system_name(name: &str) -> bool {
    SYSTEM_NAMES.iter().any(|n| n.eq_ignore_ascii_case(name))
}

/// Tiến trình hệ thống của Windows theo tên. `exe` rỗng hay không phải đường dẫn đầy đủ (tiến trình được bảo vệ, thiếu quyền, tiến trình
/// không có tệp như Registry) thì tin tên: thà không cho kết thúc còn hơn làm sập máy.
pub fn system_process(name: &str, exe: &str) -> bool {
    if !system_name(name) {
        return false;
    }
    let b = exe.as_bytes();
    if b.len() < 3 || b[1] != b':' {
        return true;
    }
    windows_rest(exe).is_some_and(|r| matches!(r.rsplit_once('\\'), Some(("system32" | "syswow64", _))))
}

/// Vì sao không cho kết thúc tiến trình này: "" (được) | system | critical | svchost | unknown (chưa biết tên).
pub fn end_block(pid: u32, name: &str, exe: &str) -> &'static str {
    match pid {
        0 | 4 => "system",
        _ if name.is_empty() => "unknown",
        _ if !system_process(name, exe) => "",
        _ if name.eq_ignore_ascii_case("svchost.exe") => "svchost",
        _ if CRITICAL_EXES.iter().any(|n| n.eq_ignore_ascii_case(name)) => "critical",
        _ if !name.to_ascii_lowercase().ends_with(".exe") => "system",
        _ => "",
    }
}

/// Gói Store của Microsoft: đuôi của tên họ gói là mã băm của nhà phát hành, không tự chọn được.
pub fn ms_package(family: &str) -> bool {
    matches!(family.rsplit_once('_'), Some((_, "8wekyb3d8bbwe" | "cw5n1h2txyewy")))
}

/// Phần tham số của một dòng lệnh khởi động (sau tên exe).
fn args_of<'a>(command: &'a str, exe: &str) -> &'a str {
    let leaf = exe.rsplit(['\\', '/']).next().unwrap_or(exe).to_ascii_lowercase();
    let lower = command.to_ascii_lowercase();
    // lệnh có thể viết thiếu ".exe": `rundll32 x.dll,Y`
    let stem = leaf.strip_suffix(".exe").unwrap_or(&leaf);
    let hit = [leaf.as_str(), stem].into_iter().filter(|n| !n.is_empty()).find_map(|n| lower.find(n).map(|i| i + n.len()));
    hit.map_or(command, |i| &command[i..]).trim_start_matches('"').trim()
}

/// Chương trình của Windows đang được dùng để chạy thứ khác.
fn runs_other(it: &Item) -> bool {
    let leaf = it.file_path.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase();
    let host = GENERIC_HOSTS.contains(&leaf.as_str());
    let host = match it.kind.as_str() {
        // dịch vụ: chỉ Admin tạo được, và các host này là cách chạy bình thường của dịch vụ Windows
        "Svc" | "Service" => host && !matches!(leaf.as_str(), "svchost.exe" | "msiexec.exe" | "dllhost.exe"),
        _ => host || windows_rest(&it.file_path).is_some(),
    };
    host && !args_of(&it.command, &it.file_path).is_empty()
}

/// Chương trình của Windows đang chạy hộ mục này (tên tệp), rỗng khi mục có tệp riêng.
pub fn host(it: &Item) -> &str {
    let leaf = it.file_path.rsplit(['\\', '/']).next().unwrap_or("");
    if GENERIC_HOSTS.iter().any(|h| h.eq_ignore_ascii_case(leaf)) && runs_other(it) { leaf } else { "" }
}

/// Mục khởi động / dịch vụ này là của Microsoft. Cần `publisher` đã đọc; có thể kiểm chữ ký tệp (nhớ kết quả).
pub fn is_ms(it: &Item) -> bool {
    util::is_ms_publisher(&it.publisher) && !runs_other(it) && ms_file(&it.file_path)
}

/// Tệp tự khai là của Microsoft có đúng của Microsoft không.
pub fn ms_file(path: &str) -> bool {
    type Seen = HashMap<String, ((u64, u64), bool)>;
    // chỉ nhớ trong RAM: tệp cache trên đĩa thì chương trình khác sửa được
    static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(Default::default);
    if in_windows(path) {
        return true;
    }
    let Some(at) = stamp(path) else { return false };
    let key = path.to_lowercase();
    let seen = lock(&SEEN).get(&key).copied();
    if let Some((_, ok)) = seen.filter(|(s, _)| *s == at) {
        return ok;
    }
    let ok = package_of(&key).is_some_and(|p| ms_package(&p)) || owner_sid(path).as_deref() == Some(TRUSTED_INSTALLER) || ms_signed(path);
    lock(&SEEN).insert(key, (at, ok));
    ok
}

/// Tên thư mục gói của tệp trong `Program Files\WindowsApps` (chỉ Windows ghi được vào đó).
fn package_of(lower: &str) -> Option<String> {
    let win = windir().to_lowercase();
    let root = format!(r"{}program files\windowsapps\", win.get(..3)?);
    Some(lower.strip_prefix(&root)?.split('\\').next()?.to_string())
}

#[repr(C)]
struct FileInfo {
    size: u32,
    path: *const u16,
    file: *mut c_void,
    subject: *const GUID,
}
#[repr(C)]
struct TrustData {
    size: u32,
    policy: *mut c_void,
    sip: *mut c_void,
    ui: u32,
    revocation: u32,
    choice: u32,
    file: *const FileInfo,
    action: u32,
    state: *mut c_void,
    url: *mut u16,
    flags: u32,
    context: u32,
    settings: *mut c_void,
}
/// CRYPT_PROVIDER_CERT: chỉ cần hai trường đầu.
#[repr(C)]
struct ProviderCert {
    size: u32,
    cert: *const CERT_CONTEXT,
}
#[link(name = "wintrust")]
unsafe extern "system" {
    fn WinVerifyTrust(hwnd: *mut c_void, action: *const GUID, data: *mut TrustData) -> i32;
    fn WTHelperProvDataFromStateData(state: *mut c_void) -> *mut c_void;
    fn WTHelperGetProvSignerFromChain(data: *mut c_void, signer: u32, counter: i32, counter_index: u32) -> *mut c_void;
    fn WTHelperGetProvCertFromChain(signer: *mut c_void, index: u32) -> *const ProviderCert;
}

/// Chữ ký nhúng trong tệp hợp lệ và chứng thư cấp cho "Microsoft Corporation". Không ra mạng (không hỏi thu hồi), không hiện hộp thoại.
fn ms_signed(path: &str) -> bool {
    const VERIFY_V2: GUID = GUID::from_u128(0x00aac56b_cd44_11d0_8cc2_00c04fc295ee);
    const ORGANIZATION: &[u8] = b"2.5.4.10\0";
    let w = wide(path);
    let file = FileInfo { size: size_of::<FileInfo>() as u32, path: w.as_ptr(), file: std::ptr::null_mut(), subject: std::ptr::null() };
    let mut data = TrustData {
        size: size_of::<TrustData>() as u32,
        policy: std::ptr::null_mut(),
        sip: std::ptr::null_mut(),
        ui: 2,         // WTD_UI_NONE
        revocation: 0, // WTD_REVOKE_NONE
        choice: 1,     // WTD_CHOICE_FILE
        file: &file,
        action: 1, // WTD_STATEACTION_VERIFY
        state: std::ptr::null_mut(),
        url: std::ptr::null_mut(),
        flags: 0x1010, // WTD_REVOCATION_CHECK_NONE | WTD_CACHE_ONLY_URL_RETRIEVAL
        context: 0,
        settings: std::ptr::null_mut(),
    };
    let nowhere = usize::MAX as *mut c_void; // INVALID_HANDLE_VALUE: không có giao diện
    // Vùng trạng thái do Windows cấp, còn hợp lệ tới lần gọi WTD_STATEACTION_CLOSE ở dưới.
    unsafe {
        let ok = WinVerifyTrust(nowhere, &VERIFY_V2, &mut data) == 0 && {
            let prov = WTHelperProvDataFromStateData(data.state);
            let signer = if prov.is_null() { prov } else { WTHelperGetProvSignerFromChain(prov, 0, 0, 0) };
            let cert = if signer.is_null() { std::ptr::null() } else { WTHelperGetProvCertFromChain(signer, 0) };
            !cert.is_null() && !(*cert).cert.is_null() && {
                let mut name = [0u16; 128];
                CertGetNameStringW((*cert).cert, CERT_NAME_ATTR_TYPE, 0, Some(ORGANIZATION.as_ptr().cast()), Some(&mut name));
                util::from_wide_buf(&name) == "Microsoft Corporation"
            }
        };
        data.action = 2; // WTD_STATEACTION_CLOSE
        WinVerifyTrust(nowhere, &VERIFY_V2, &mut data);
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: &str, command: &str, file: &str) -> Item {
        Item { kind: kind.into(), command: command.into(), file_path: file.into(), publisher: "Microsoft Corporation".into(), ..Default::default() }
    }

    #[test]
    fn system_names_count_only_in_system32() {
        let w = windir();
        assert!(system_process("lsass.exe", &format!(r"{w}\System32\lsass.exe")));
        assert!(system_process("SVCHOST.EXE", &format!(r"{}\SysWOW64\svchost.exe", w.to_uppercase())));
        assert!(system_process("lsass.exe", "") && system_process("Registry", "Registry"), "không biết đường dẫn thì tin tên");
        for exe in [r"C:\Users\A\lsass.exe".to_string(), format!(r"{w}\Temp\lsass.exe"), format!(r"{w}\System32\x\lsass.exe"), format!(r"{w}X\System32\lsass.exe")] {
            assert!(!system_process("lsass.exe", &exe), "{exe}");
            assert_eq!(end_block(9, "lsass.exe", &exe), "");
        }
        assert_eq!(end_block(4, "", ""), "system");
        assert_eq!(end_block(9, "", ""), "unknown");
        assert_eq!(end_block(9, "svchost.exe", ""), "svchost");
        assert_eq!(end_block(9, "csrss.exe", ""), "critical");
        assert_eq!(end_block(9, "Memory Compression", ""), "system");
        assert_eq!(end_block(9, "node.exe", ""), "");
    }

    #[test]
    fn windows_folder_without_the_writable_parts() {
        let w = windir();
        assert!(in_windows(&format!(r"{w}\explorer.exe")) && in_windows(&format!("{w}/System32/ctfmon.exe")));
        assert!(!in_windows(&format!(r"{w}\Temp\a.exe")) && !in_windows(&format!(r"{w}\System32\spool\drivers\color\a.exe")));
        assert!(!in_windows(&format!(r"{w}\System32\..\..\a.exe")) && !in_windows(&format!(r"{w}Old\a.exe")) && !in_windows(""));
    }

    #[test]
    fn microsoft_needs_more_than_a_company_name() {
        let w = windir();
        let sys = |f: &str| format!(r"{w}\System32\{f}");
        assert!(is_ms(&item("Run", &sys("SecurityHealthSystray.exe"), &sys("SecurityHealthSystray.exe"))));
        assert!(is_ms(&item("Run", &format!("\"{}\"", sys("ctfmon.exe")), &sys("ctfmon.exe"))));
        for cmd in [r"rundll32.exe C:\x\other.dll,Run".to_string(), format!(r"{} C:\x\other.dll,Run", sys("rundll32.exe")), r"rundll32 C:\x\other.dll,Run".into()] {
            assert!(!is_ms(&item("Run", &cmd, &sys("rundll32.exe"))), "{cmd}");
        }
        assert!(!is_ms(&item("Task", &format!("{} /c x.exe", sys("forfiles.exe")), &sys("forfiles.exe"))));
        assert!(!is_ms(&item("Run", r#""C:\Program Files\PowerShell\7\pwsh.exe" -File a.ps1"#, r"C:\Program Files\PowerShell\7\pwsh.exe")));
        // dịch vụ của Windows chạy trong svchost
        assert!(is_ms(&item("Svc", &format!("{} -k netsvcs", sys("svchost.exe")), &sys("svchost.exe"))));
        assert!(!is_ms(&item("Svc", &format!("{} /c x.exe", sys("cmd.exe")), &sys("cmd.exe"))));
        // chạy hộ: nói rõ chương trình nào; chính nó, hay dịch vụ trong svchost, thì không phải chạy hộ
        assert_eq!(host(&item("Run", r"rundll32 C:\x\other.dll,Run", &sys("rundll32.exe"))), "rundll32.exe");
        assert_eq!(host(&item("Run", "powershell -File a.ps1", "powershell.exe")), "powershell.exe");
        for it in [item("Run", &sys("cmd.exe"), &sys("cmd.exe")), item("Run", &format!("{} /tray", sys("ctfmon.exe")), &sys("ctfmon.exe")), item("Svc", &format!("{} -k netsvcs", sys("svchost.exe")), &sys("svchost.exe"))] {
            assert_eq!(host(&it), "", "{}", it.command);
        }
        // tự khai Microsoft, không chữ ký, nằm ngoài thư mục Windows: exe của chính bản test này
        let me = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        assert!(!is_ms(&item("Run", &me, &me)));
    }

    #[test]
    fn packages_are_known_by_publisher_hash() {
        assert!(ms_package("MSTeams_8wekyb3d8bbwe") && ms_package("Microsoft.LockApp_10.0.1.0_neutral__cw5n1h2txyewy"));
        assert!(!ms_package("Microsoft.Fake_abcdefghjkmnp") && !ms_package("Microsoft"));
        let drive = windir().to_lowercase()[..3].to_string();
        assert_eq!(package_of(&format!(r"{drive}program files\windowsapps\a_1_x64__b\c.exe")).as_deref(), Some("a_1_x64__b"));
    }

    /// Đọc tệp thật trên máy: exe Microsoft có chữ ký nhúng, và tệp không ký.
    #[test]
    fn machine_microsoft_signature() {
        let pf = std::env::var("ProgramFiles(x86)").unwrap();
        let edge = format!(r"{pf}\Microsoft\Edge\Application\msedge.exe");
        let t = std::time::Instant::now();
        assert!(ms_signed(&edge));
        println!("kiểm chữ ký msedge.exe: {:?}", t.elapsed());
        assert!(!ms_signed(&std::env::current_exe().unwrap().to_string_lossy()));
        assert!(!ms_signed(r"C:\khong\co.exe"));
    }
}
