//! Ứng dụng đã cài (giống Cài đặt → Ứng dụng → Ứng dụng đã cài của Windows).
//!
//! - App thường: khoá `Uninstall` của registry (máy 64-bit, máy 32-bit, người dùng), lọc như Windows: bỏ thành phần hệ
//!   thống (`SystemComponent`), bản cập nhật (`ParentKeyName`, `ReleaseType`) và mục không có lệnh gỡ. ~10–30 ms.
//! - App Store (MSIX): `PackageManager` của người dùng hiện tại, chỉ gói chính (không framework / tài nguyên).
//! - Gỡ cài đặt = chạy TRÌNH GỠ CỦA CHÍNH APP (như Windows) trong một Job Object: mọi tiến trình con (NSIS/Inno chép
//!   trình gỡ ra Temp rồi chạy lại) tự vào job, nên biết chắc khi nào gỡ xong mà không phải đoán. Trình gỡ cần quyền Admin mà
//!   app chạy quyền thường thì Windows hỏi UAC và không cho đưa vào job: theo dõi con cháu của nó qua PID cha. Xong thì đọc lại
//!   khoá registry để biết app đã thật sự bị gỡ hay người dùng bấm Huỷ. App Store: `RemovePackageAsync`.
//! - App đang chạy quyền Admin: lệnh gỡ lấy từ registry không được thừa hưởng quyền đó. Explorer mở nó bằng quyền thường
//!   (`shell::run_as_user`), cần quyền Admin thì Windows hỏi UAC – giống Cài đặt của Windows và giống lúc app chạy quyền thường.
//! - Dung lượng thật: đo thư mục cài đặt bằng `du::list_dir` (một lệnh mỗi thư mục, không mở từng tệp) trên ≤ 6 luồng,
//!   có hạn thời gian, ghi nhớ 10 phút. `EstimatedSize` trình cài tự khai thường thiếu hoặc sai.
//!
//! Không có gì ở đây tự chạy nền: chỉ khi trang Ứng dụng mở / tool của trợ lý hỏi.
use super::crash::caught;
use super::util::lock;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use crate::tr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
use winreg::RegKey;

use super::{du, util};

pub(crate) const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
/// (mã trong id, hive, cờ view, phạm vi, kiến trúc)
pub(crate) const ROOTS: [(&str, winreg::HKEY, u32, &str, &str); 3] = [
    ("m64", HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, "machine", "64-bit"),
    ("m32", HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, "machine", "32-bit"),
    ("u", HKEY_CURRENT_USER, 0, "user", ""),
];
const SIZE_TTL: Duration = Duration::from_secs(10 * 60);
const MEASURE_WORKERS: usize = 6;
/// Hạn đo một thư mục cài đặt (quá hạn -> kết quả "≥", không ghi nhớ).
const MEASURE_ITEM: Duration = Duration::from_secs(20);
/// Gỡ cài đặt lâu nhất được theo dõi (trình gỡ để mở cả buổi thì thôi không chờ).
const UNINSTALL_MAX: Duration = Duration::from_secs(2 * 60 * 60);
const SUMMARY_MAX: usize = 5800;

#[derive(Serialize, Clone, Debug, Default)]
pub struct App {
    /// `w|m64|<khoá>`, `w|m32|<khoá>`, `w|u|<khoá>` hoặc `s|<PackageFullName>`
    pub id: String,
    /// "win32" | "store"
    pub kind: &'static str,
    pub name: String,
    pub publisher: String,
    pub version: String,
    /// ngày cài, ms Unix (0 = không rõ)
    pub installed: i64,
    /// dung lượng trình cài khai báo (EstimatedSize), 0 = không có
    pub est_bytes: u64,
    pub location: String,
    /// thư mục cài suy ra từ vị trí trình gỡ / icon (app không khai báo)
    pub location_guessed: bool,
    /// thư mục khai báo không còn trên đĩa
    pub location_gone: bool,
    /// lần dùng cuối (BAM / Prefetch / UserAssist), ms Unix; 0 = không thấy
    pub last_used: i64,
    /// app có chương trình để tra lịch sử chạy; false = `last_used` 0 là KHÔNG BIẾT, không phải chưa dùng
    pub usage_known: bool,
    /// số lần người dùng mở từ Start / Explorer (UserAssist), 0 = không rõ
    pub launches: u32,
    /// tệp lấy icon (exe/ico/png), "" = không có
    pub icon: String,
    /// "machine" | "user"
    pub scope: &'static str,
    pub arch: &'static str,
    pub can_uninstall: bool,
    /// trình gỡ không còn chạy được: "gone" = chương trình gỡ đã mất, chỉ còn dòng này trong danh sách (`app_entry` bỏ được nó); "setup" = mất
    /// bản cài mà nhà phát hành lưu sẵn để gỡ: phải chạy lại bộ cài. "" = còn, hoặc không biết chắc
    pub broken: &'static str,
    pub can_modify: bool,
    pub msi: bool,
    /// gói hệ thống của Windows (không gỡ được)
    pub system: bool,
    /// khoá registry đầy đủ / tên gói đầy đủ
    pub key: String,
    /// lệnh gỡ (để xem / sao chép)
    pub command: String,
    pub url: String,
}

#[derive(Serialize)]
pub struct ListOut {
    pub apps: Vec<App>,
    pub took_ms: u64,
    pub store_error: Option<String>,
    /// đọc được BAM / Prefetch (có quyền Admin) -> "chưa thấy dùng" đáng tin
    pub usage_full: bool,
    /// lịch sử chạy của Windows bắt đầu từ lúc này (ms Unix, 0 = không rõ): "chưa thấy dùng" chỉ nói được từ đây
    pub usage_since: i64,
    /// tiền tố id của phần KHÔNG đọc được lần này ("w|m64|", "w|u|<khoá>", "s|"): app vắng mặt ở đó chưa chắc đã gỡ
    #[serde(skip)]
    pub unread: Vec<String>,
}

// ---------------- danh sách (có cache) ----------------
//
// Đọc đầy đủ tốn ~0,3–0,5 s (gói Store tra tên / logo, liệt kê exe ~230 thư mục cài). Kết quả được dùng lại khi "dấu
// thay đổi" còn nguyên: thời điểm ghi cuối của 3 khoá Uninstall + kho gói Store của người dùng (cài / gỡ app là đổi
// ngay; đọc 4 khoá < 1 ms), và chưa quá LIST_TTL (bắt cả cập nhật phiên bản tại chỗ, không đổi khoá cha).
// Lần dùng cuối tính lại từ danh sách exe đã nhớ mỗi khi usage.rs có bản đọc mới (≤ 60 s) – không đụng ổ đĩa.
// RAM: vài trăm KB.

const LIST_TTL: Duration = Duration::from_secs(120);
const STORE_REPO: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";

struct Cached {
    stamp: Vec<i64>,
    at: Instant,
    apps: Vec<App>,
    /// chương trình của từng app (cùng thứ tự `apps`)
    programs: Vec<Programs>,
    store_error: Option<String>,
    unread: Vec<String>,
    /// bản usage đã áp (địa chỉ Arc), khác -> tính lại lần dùng cuối
    usage: usize,
}

static LIST: Mutex<Option<Cached>> = Mutex::new(None);
static GEN: AtomicUsize = AtomicUsize::new(0);

fn stamp() -> Vec<i64> {
    let mut v: Vec<i64> = ROOTS.iter().map(|(_, hive, flags, ..)| open_root(*hive, *flags).map(|k| key_time(&k)).unwrap_or(0)).collect();
    v.push(RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(STORE_REPO, KEY_READ).map(|k| key_time(&k)).unwrap_or(0));
    v
}

/// Bỏ cache (vừa gỡ app / người dùng bấm Làm mới).
pub fn invalidate() {
    *lock(&LIST) = None;
}

/// Đếm lần đọc lại đầy đủ – leftovers.rs dùng để biết khi nào phải dựng lại dữ liệu phụ thuộc danh sách.
pub fn generation() -> u64 {
    GEN.load(Ordering::Relaxed) as u64
}

/// Toàn bộ danh sách (app thường + Store), dùng cache nếu chưa có gì đổi.
pub fn list() -> ListOut {
    list_with(false)
}

/// `force` = đọc lại hết (nút Làm mới).
pub fn list_with(force: bool) -> ListOut {
    let t0 = Instant::now();
    let st = stamp();
    let u = super::usage::get();
    // giữ khoá trong lúc đọc lại: lời gọi cùng lúc (trang + trợ lý) chờ rồi dùng chung kết quả, không đọc hai lần
    let mut g = lock(&LIST);
    let fresh = !force && g.as_ref().is_some_and(|c| c.stamp == st && c.at.elapsed() < LIST_TTL);
    if !fresh {
        let (mut apps, mut unread) = win32_apps();
        let store_error = store_apps(&mut apps).err();
        if store_error.is_some() {
            unread.push("s|".into());
        }
        let programs = programs(&mut apps);
        GEN.fetch_add(1, Ordering::Relaxed);
        *g = Some(Cached { stamp: st, at: Instant::now(), apps, programs, store_error, unread, usage: 0 });
    }
    let c = g.as_mut().expect("vừa gán");
    let uid = std::sync::Arc::as_ptr(&u) as usize;
    if c.usage != uid {
        apply_usage(&mut c.apps, &c.programs, &u);
        c.usage = uid;
    }
    ListOut { apps: c.apps.clone(), took_ms: t0.elapsed().as_millis() as u64, store_error: c.store_error.clone(), usage_full: u.full, usage_since: u.since, unread: c.unread.clone() }
}

/// Một app trong danh sách đã nhớ (không đọc lại), nếu có.
pub fn cached(id: &str) -> Option<App> {
    lock(&LIST).as_ref()?.apps.iter().find(|a| a.id == id).cloned()
}

/// Chương trình của một app, để tra lịch sử chạy của Windows.
#[derive(Default, Clone)]
struct Programs {
    /// tên exe trong thư mục cài (cấp 1–2), để khớp Prefetch
    names: Vec<String>,
    /// icon là chương trình của chính app, còn trên đĩa
    icon: bool,
}

/// Tìm chương trình của mỗi app và ghi thư mục cài nào không còn (chia 6 luồng).
fn programs(apps: &mut [App]) -> Vec<Programs> {
    let mut out = vec![Programs::default(); apps.len()];
    let per = apps.len().div_ceil(MEASURE_WORKERS).max(1);
    std::thread::scope(|sc| {
        for (chunk, slot) in apps.chunks_mut(per).zip(out.chunks_mut(per)) {
            sc.spawn(move || {
                let mut buf = vec![0u64; du::BUF_U64];
                for (a, s) in chunk.iter_mut().zip(slot.iter_mut()).filter(|(a, _)| a.kind == "win32") {
                    let _ = caught(|| {
                        if local_dir(&a.location) {
                            s.names = super::usage::exe_names(&a.location, &mut buf);
                        } else {
                            a.location_gone = util::on_local_drive(&a.location) && super::shell::gone(&a.location);
                        }
                        s.icon = own_program(&a.icon, &a.command) && util::on_local_drive(&a.icon) && std::path::Path::new(&a.icon).is_file();
                    });
                }
            });
        }
    });
    out
}

/// Icon là một chương trình của app, không phải bộ cài được giữ lại (Package Cache, Windows\Installer), trình gỡ, hay chương trình của trình
/// khởi chạy / trình duyệt mà lệnh gỡ gọi.
fn own_program(icon: &str, command: &str) -> bool {
    let l = icon.to_lowercase();
    if !l.ends_with(".exe") || !super::usage::telling(l.rsplit('\\').next().unwrap_or("")) || NOT_APP_DIR.iter().any(|b| l.contains(b)) {
        return false;
    }
    let dir = |p: &str| p.rsplit_once('\\').map(|x| x.0.to_lowercase());
    !launcher_call(command) || dir(&l) != dir(&command_program(command))
}

/// Lần dùng cuối từ bản usage hiện tại (chỉ so chuỗi trong bộ nhớ, ~1 ms cho vài trăm app).
fn apply_usage(apps: &mut [App], programs: &[Programs], u: &super::usage::Usage) {
    for (a, p) in apps.iter_mut().zip(programs) {
        let hit = if a.kind == "store" {
            super::leftovers::family_of(&a.key).and_then(|f| u.family(&f))
        } else {
            u.in_dir(&a.location, &p.names).or_else(|| if p.icon { u.exe(&a.icon) } else { None })
        };
        // không có gì để tra thì "không thấy" không nói lên điều gì
        a.usage_known = hit.is_some() || a.kind == "store" || p.icon || p.names.iter().any(|n| super::usage::telling(n));
        (a.last_used, a.launches) = hit.unwrap_or((0, 0));
    }
}

// ---------------- app thường (registry) ----------------

fn open_root(hive: winreg::HKEY, flags: u32) -> Option<RegKey> {
    RegKey::predef(hive).open_subkey_with_flags(UNINSTALL, KEY_READ | flags).ok()
}

/// Lỗi mở khoá registry có nghĩa là khoá KHÔNG CÒN (không có tệp / đường dẫn, đang chờ xoá); lỗi khác (không đủ quyền,
/// registry bận…) chỉ là chưa đọc được.
fn key_gone(e: &std::io::Error) -> bool {
    super::util::reg_absent(e)
}

fn s(k: &RegKey, name: &str) -> String {
    k.get_value::<String, _>(name).map(|v| v.trim().trim_matches('\0').to_owned()).unwrap_or_default()
}
fn dw(k: &RegKey, name: &str) -> Option<u32> {
    k.get_value::<u32, _>(name).ok()
}

fn is_guid(s: &str) -> bool {
    s.len() == 38 && s.starts_with('{') && s.ends_with('}')
}

/// "C:\a\app.exe,0" / "\"C:\a\app.exe\"" -> C:\a\app.exe
fn icon_path(raw: &str) -> String {
    let mut p = raw.trim().to_owned();
    if let Some(i) = p.rfind(',') {
        let tail = p[i + 1..].trim();
        if !tail.is_empty() && tail.trim_start_matches('-').chars().all(|c| c.is_ascii_digit()) {
            p.truncate(i);
        }
    }
    let p = util::expand_env(p.trim().trim_matches('"'));
    let l = p.to_lowercase();
    if l.ends_with(".exe") || l.ends_with(".ico") || l.ends_with(".dll") { p } else { String::new() }
}

/// Đoạn đường dẫn cho biết thư mục KHÔNG phải thư mục riêng của một app (Windows, Temp, bộ đệm cài đặt, Common Files…).
/// So với đường dẫn chữ thường có thêm `\` ở cuối. Dùng cho thư mục suy ra (`guess_dir`) và thư mục cài đặt khai báo
/// (`leftovers::install_shared`).
pub(crate) const NOT_APP_DIR: &[&str] = &["\\windows\\", "\\temp\\", "\\package cache\\", "\\installer\\", "\\installshield installation information\\", "\\common files\\", "\\windowsapps\\"];

/// Thư mục chứa tệp, nếu là thư mục riêng của app (không phải Windows, Temp, bộ đệm cài đặt, gốc Program Files…).
fn guess_dir(file: &str) -> Option<String> {
    let dir = std::path::Path::new(file).parent()?.to_string_lossy().trim_end_matches('\\').to_owned();
    let l = format!("{}\\", dir.to_lowercase());
    if dir.len() <= 3 || NOT_APP_DIR.iter().any(|b| l.contains(b)) || !measurable(&dir) || !local_dir(&dir) {
        return None;
    }
    Some(dir)
}

/// Thư mục có thật trên ổ của máy này (đường dẫn mạng: không hỏi, coi là không).
pub(crate) fn local_dir(p: &str) -> bool {
    util::on_local_drive(p) && std::path::Path::new(p).is_dir()
}

/// Đường dẫn khai trong registry -> một cách viết duy nhất: mở %BIẾN%, bỏ ngoặc kép và `\` cuối, `/` -> `\`, giải `.` và `..`. Chỉ xử lý chuỗi,
/// không đụng ổ đĩa. Rỗng = không phải đường dẫn đầy đủ.
pub(crate) fn clean_path(raw: &str) -> String {
    let p = util::expand_env(raw.trim().trim_matches('"'));
    du::normalize_abs(p.strip_prefix(r"\\?\").unwrap_or(&p))
        .and_then(|p| std::path::absolute(p).ok())
        .and_then(|p| du::exact_abs(&p.to_string_lossy()))
        .unwrap_or_default()
}

/// Thư mục cài đặt khai trong registry -> (thư mục, suy ra?). Vài app khai chính tệp chương trình: lấy thư mục chứa nó.
pub(crate) fn clean_location(raw: &str) -> (String, bool) {
    let p = clean_path(raw);
    if p.len() <= 3 {
        return Default::default(); // "C:\" = khai báo sai, đừng đo cả ổ
    }
    let l = p.to_lowercase();
    if [".exe", ".ico", ".dll", ".msi"].iter().any(|x| l.ends_with(x)) && !local_dir(&p) {
        return guess_dir(&p).map(|d| (d, true)).unwrap_or_default();
    }
    (p, false)
}

/// Chương trình đứng đầu một dòng lệnh.
fn command_program(cmd: &str) -> String {
    clean_path(&split_command(&util::expand_env(cmd)).0)
}

/// Lệnh gỡ chỉ nhờ một chương trình khác gỡ giúp (`steam://uninstall/…`, app web của trình duyệt, game Riot): tệp được chạy không phải của app
/// này, và việc nó thoát ngay hay chạy mãi không nói lên app đã được gỡ chưa.
fn launcher_call(cmd: &str) -> bool {
    let l = cmd.to_ascii_lowercase();
    ["://", "--uninstall-app-id=", "--uninstall-product"].iter().any(|k| l.contains(k))
}

/// App không khai thư mục cài (nhiều app Electron, NSIS): lấy thư mục chứa trình gỡ, rồi thư mục chứa icon. Không suy ra gì khi lệnh gỡ gọi
/// chương trình khác, hoặc tệp đó nằm trong thư mục mà một ứng dụng khác khai (`declared`): đó là thư mục của trình khởi chạy, không phải của app này.
fn guess_location(a: &mut App, declared: &[String]) {
    if !a.location.is_empty() || a.msi || launcher_call(&a.command) {
        return;
    }
    let of_other = |d: &String| declared.iter().any(|o| super::leftovers::inside(d, o));
    if let Some(d) = [command_program(&a.command), a.icon.clone()].iter().find_map(|f| guess_dir(f).filter(|d| !of_other(d))) {
        a.location = d;
        a.location_guessed = true;
    }
}

/// Thư mục cài mà các mục trong registry khai (bỏ thư mục chung).
fn declared_locations() -> Vec<String> {
    let mut out = Vec::new();
    for (_, hive, flags, ..) in ROOTS {
        let Some(root) = open_root(hive, flags) else { continue };
        for key in util::reg_keys(&root) {
            let Ok(k) = root.open_subkey_with_flags(&key, KEY_READ) else { continue };
            let p = clean_location(&s(&k, "InstallLocation")).0;
            if !p.is_empty() && !super::leftovers::shared_spelling(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// "20240131" -> ms Unix
fn parse_date(s: &str) -> i64 {
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return 0;
    }
    let (y, m, d) = (s[..4].parse().unwrap_or(0), s[4..6].parse().unwrap_or(0), s[6..].parse().unwrap_or(0));
    chrono::NaiveDate::from_ymd_opt(y, m, d)
        .and_then(|d| d.and_hms_opt(12, 0, 0))
        .map(|t| t.and_utc().timestamp_millis())
        .unwrap_or(0)
}

fn key_time(k: &RegKey) -> i64 {
    k.query_info()
        .map(|m| {
            let ft = (u64::from(m.last_write_time.dwHighDateTime) << 32) | u64::from(m.last_write_time.dwLowDateTime);
            (ft / 10_000) as i64 - 11_644_473_600_000
        })
        .unwrap_or(0)
}

/// Lệnh gỡ như Windows chạy: MSI -> `MsiExec.exe /X{GUID}`, còn lại UninstallString.
fn uninstall_command(k: &RegKey, key: &str) -> (String, bool) {
    let raw = s(k, "UninstallString");
    let msi = dw(k, "WindowsInstaller") == Some(1) || raw.to_lowercase().contains("msiexec");
    if msi && is_guid(key) {
        return (format!("MsiExec.exe /X{key}"), true);
    }
    if msi {
        // "MsiExec.exe /I{…}" (mở trình sửa) -> /X (gỡ)
        if let Some(i) = raw.to_ascii_lowercase().find("/i{") {
            let mut c = raw.clone();
            c.replace_range(i..i + 2, "/X");
            return (c, true);
        }
    }
    (raw, msi)
}

/// `App.broken` của một mục. MSI thì không bao giờ (Windows Installer tự lo), kể cả khi lệnh gỡ ghi khác.
fn broken(k: &RegKey, command: &str, msi: bool) -> &'static str {
    if msi || !util::program_missing(command) {
        return "";
    }
    // gói dựng bằng WiX (Visual C++, .NET…): trình gỡ chính là bản cài được giữ trong Package Cache; bỏ dòng này đi thì các gói MSI bên trong
    // vẫn còn cài mà không còn chỗ nào để gỡ
    let bundle = ["BundleCachePath", "BundleProviderKey", "BundleUpgradeCode", "BundleVersion"].iter().any(|n| k.get_raw_value(n).is_ok());
    if bundle || command.to_ascii_lowercase().contains(r"\package cache\") { "setup" } else { "gone" }
}

/// Một mục của khoá Uninstall. Chưa suy ra thư mục cài cho mục không khai (`guess_location` cần biết các mục khác).
fn read_win32(code: &str, root: &RegKey, key: &str, scope: &'static str, arch: &'static str) -> Option<App> {
    let k = root.open_subkey_with_flags(key, KEY_READ).ok()?;
    let name = s(&k, "DisplayName");
    if name.is_empty() || dw(&k, "SystemComponent") == Some(1) || !s(&k, "ParentKeyName").is_empty() {
        return None;
    }
    let rt = s(&k, "ReleaseType").to_lowercase();
    if matches!(rt.as_str(), "update" | "hotfix" | "security update" | "update rollup") {
        return None;
    }
    let (command, msi) = uninstall_command(&k, key);
    if command.is_empty() {
        return None;
    }
    let no_modify = dw(&k, "NoModify") == Some(1);
    let modify = !s(&k, "ModifyPath").is_empty() || (msi && is_guid(key));
    let hive = if scope == "user" { "HKEY_CURRENT_USER" } else { "HKEY_LOCAL_MACHINE" };
    let view = if code == "m32" { r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall" } else { UNINSTALL };
    let mut installed = parse_date(&s(&k, "InstallDate"));
    if installed == 0 {
        installed = key_time(&k);
    }
    let (location, guessed) = clean_location(&s(&k, "InstallLocation"));
    let icon = icon_path(&s(&k, "DisplayIcon"));
    Some(App {
        id: format!("w|{code}|{key}"),
        kind: "win32",
        publisher: s(&k, "Publisher"),
        version: s(&k, "DisplayVersion"),
        installed,
        est_bytes: u64::from(dw(&k, "EstimatedSize").unwrap_or(0)) * 1024,
        icon,
        location,
        location_guessed: guessed,
        location_gone: false,
        last_used: 0,
        usage_known: false,
        launches: 0,
        scope,
        arch,
        can_uninstall: dw(&k, "NoRemove") != Some(1),
        broken: broken(&k, &command, msi),
        can_modify: modify && !no_modify,
        msi,
        system: false,
        key: format!(r"{hive}\{view}\{key}"),
        command,
        url: s(&k, "URLInfoAbout"),
        name,
    })
}

/// (danh sách, tiền tố id của phần không đọc được – xem `ListOut::unread`)
/// Cùng một app ghi ở cả hai view / hai lần thì chỉ giữ một dòng. Lệnh gỡ khác nhau = app khác nhau (các app web trùng tên).
fn entry_key(a: &App) -> (String, String, &'static str, String) {
    (a.name.to_lowercase(), a.version.clone(), a.scope, a.command.to_lowercase())
}

fn win32_apps() -> (Vec<App>, Vec<String>) {
    let (mut out, mut unread) = (Vec::new(), Vec::new());
    let mut seen = HashSet::new();
    for (code, hive, flags, scope, arch) in ROOTS {
        let root = match RegKey::predef(hive).open_subkey_with_flags(UNINSTALL, KEY_READ | flags) {
            Ok(k) => k,
            Err(e) => {
                if !key_gone(&e) {
                    unread.push(format!("w|{code}|"));
                }
                continue;
            }
        };
        let (keys, failed) = util::reg_keys_full(&root);
        if failed.is_some() {
            unread.push(format!("w|{code}|"));
        }
        for key in keys {
            if root.open_subkey_with_flags(&key, KEY_READ).is_err_and(|e| !key_gone(&e)) {
                unread.push(format!("w|{code}|{key}"));
                continue;
            }
            if let Some(a) = read_win32(code, &root, &key, scope, arch) {
                if seen.insert(entry_key(&a)) {
                    out.push(a);
                }
            }
        }
    }
    let declared: Vec<String> = out.iter().map(|a| a.location.clone()).filter(|l| !l.is_empty() && !super::leftovers::shared_spelling(l)).collect();
    out.iter_mut().for_each(|a| guess_location(a, &declared));
    (out, unread)
}

/// Đọc lại MỘT app theo id (lúc gỡ: không tin dữ liệu UI gửi lên).
fn find_win32(id: &str) -> Option<App> {
    let mut it = id.splitn(3, '|');
    let (Some("w"), Some(code), Some(key)) = (it.next(), it.next(), it.next()) else { return None };
    let (_, hive, flags, scope, arch) = ROOTS.into_iter().find(|r| r.0 == code)?;
    let mut a = read_win32(code, &open_root(hive, flags)?, key, scope, arch)?;
    if a.location.is_empty() {
        guess_location(&mut a, &declared_locations());
    }
    Some(a)
}

/// Như `find_win32`, kèm chỗ của khoá: ((hive, cờ view), tên khoá con ngay dưới Uninstall).
pub(super) fn find_entry(id: &str) -> Option<(App, (winreg::HKEY, u32), String)> {
    let mut it = id.splitn(3, '|');
    let (Some("w"), Some(code), Some(key)) = (it.next(), it.next(), it.next()) else { return None };
    // tên rỗng = cả khoá Uninstall, có `\` = khoá con của một mục
    if key.is_empty() || key.contains('\\') {
        return None;
    }
    let (_, hive, flags, ..) = ROOTS.into_iter().find(|r| r.0 == code)?;
    Some((find_win32(id)?, (hive, flags), key.to_owned()))
}

/// Còn khoá gỡ không. Chỉ "không tìm thấy" mới tính là đã gỡ; không đọc được thì coi là còn.
fn win32_exists(id: &str) -> bool {
    let mut it = id.splitn(3, '|');
    let (Some("w"), Some(code), Some(key)) = (it.next(), it.next(), it.next()) else { return false };
    let Some((_, hive, flags, ..)) = ROOTS.into_iter().find(|r| r.0 == code) else { return false };
    match RegKey::predef(hive).open_subkey_with_flags(UNINSTALL, KEY_READ | flags).and_then(|r| r.open_subkey_with_flags(key, KEY_READ)) {
        Ok(_) => true,
        Err(e) => !key_gone(&e),
    }
}

// ---------------- app Store (MSIX) ----------------

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(Ok(v)) = s.get(i + 1..i + 3).map(|h| u8::from_str_radix(h, 16)) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Logo khai trong manifest (vd. Assets\StoreLogo.png) thường chỉ có bản theo tỉ lệ (StoreLogo.scale-100.png).
fn logo_file(uri: &str) -> String {
    let Some(rest) = uri.strip_prefix("file:///") else { return String::new() };
    let p = percent_decode(rest).replace('/', "\\");
    if std::path::Path::new(&p).is_file() {
        return p;
    }
    let path = std::path::Path::new(&p);
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem().and_then(|s| s.to_str())) else { return String::new() };
    let stem = stem.to_lowercase();
    let mut best: Option<(usize, String)> = None;
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_lowercase();
        if !name.starts_with(&format!("{stem}.")) || !name.ends_with(".png") {
            continue;
        }
        let rank = ["scale-100", "scale-125", "scale-150", "targetsize-48", "scale-200", "targetsize-32"]
            .iter()
            .position(|k| name.contains(k))
            .unwrap_or(9);
        if best.as_ref().is_none_or(|b| rank < b.0) {
            best = Some((rank, e.path().to_string_lossy().into_owned()));
        }
    }
    best.map(|b| b.1).unwrap_or_default()
}

fn store_app(p: &windows::ApplicationModel::Package) -> Option<App> {
    use windows::ApplicationModel::PackageSignatureKind;
    if p.IsFramework().unwrap_or(true) || p.IsResourcePackage().unwrap_or(true) || p.IsStub().unwrap_or(false) {
        return None;
    }
    let name = p.DisplayName().map(|h| h.to_string()).unwrap_or_default();
    if name.trim().is_empty() || name.starts_with("ms-resource:") {
        return None;
    }
    let id = p.Id().ok()?;
    let full = id.FullName().map(|h| h.to_string()).unwrap_or_default();
    if full.is_empty() {
        return None;
    }
    let v = id.Version().unwrap_or_default();
    let system = p.SignatureKind().map(|k| k == PackageSignatureKind::System).unwrap_or(false);
    let installed = p.InstalledDate().map(|d| d.UniversalTime / 10_000 - 11_644_473_600_000).unwrap_or(0);
    let logo = p.Logo().ok().and_then(|u| u.AbsoluteUri().ok()).map(|h| logo_file(&h.to_string())).unwrap_or_default();
    Some(App {
        id: format!("s|{full}"),
        kind: "store",
        name: name.trim().to_owned(),
        publisher: p.PublisherDisplayName().map(|h| h.to_string()).unwrap_or_default(),
        version: format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision),
        installed: installed.max(0),
        est_bytes: 0,
        location: p.InstalledPath().map(|h| h.to_string()).unwrap_or_default(),
        location_guessed: false,
        location_gone: false,
        last_used: 0,
        usage_known: true,
        launches: 0,
        icon: logo,
        scope: "user",
        arch: "",
        can_uninstall: !system,
        broken: "",
        can_modify: false,
        msi: false,
        system,
        command: format!("Remove-AppxPackage {full}"),
        key: full,
        url: String::new(),
    })
}

/// Gói của tài khoản này theo tên đầy đủ; Ok(None) = không có, Err = Windows không trả lời được (dịch vụ gói lỗi).
fn store_package(full: &str) -> Result<Option<windows::ApplicationModel::Package>, String> {
    use windows::core::HSTRING;
    use windows::Management::Deployment::PackageManager;
    match PackageManager::new().and_then(|pm| pm.FindPackageByUserSecurityIdPackageFullName(&HSTRING::new(), &HSTRING::from(full))) {
        Ok(p) => Ok(Some(p)),
        // không có gói = kết quả rỗng, windows-rs trả lỗi với mã S_OK
        Err(e) if e.code().is_ok() => Ok(None),
        Err(e) => Err(util::win_err(&e)),
    }
}

fn store_apps(out: &mut Vec<App>) -> Result<(), String> {
    use windows::core::HSTRING;
    use windows::Management::Deployment::{PackageManager, PackageTypes};
    let pm = PackageManager::new().map_err(|e| util::win_err(&e))?;
    use windows::ApplicationModel::PackageSignatureKind;
    let pkgs: Vec<_> = pm
        .FindPackagesByUserSecurityIdWithPackageTypes(&HSTRING::new(), PackageTypes::Main)
        .map_err(|e| util::win_err(&e))?
        .into_iter()
        // gói hệ thống của Windows: không gỡ được, Cài đặt của Windows cũng không liệt kê
        .filter(|p| p.SignatureKind().is_ok_and(|k| k != PackageSignatureKind::System))
        .collect();
    // tên hiển thị / logo phải tra tài nguyên từng gói (~10 ms mỗi gói): chia cho vài luồng
    let per = pkgs.len().div_ceil(MEASURE_WORKERS).max(1);
    std::thread::scope(|sc| {
        let hs: Vec<_> = pkgs.chunks(per).map(|c| sc.spawn(move || c.iter().filter_map(store_app).collect::<Vec<_>>())).collect();
        let mut r = Ok(());
        for h in hs {
            match h.join() {
                Ok(v) => out.extend(v),
                Err(_) => r = Err(tr!("errors.internal")), // các phần khác vẫn hiện, giao diện báo danh sách thiếu
            }
        }
        r
    })
}

/// Đọc lại MỘT app theo id (app thường hoặc Store).
pub fn find(id: &str) -> Option<App> {
    match id.strip_prefix("s|") {
        Some(full) => store_app(&store_package(full).ok()??),
        None => find_win32(id),
    }
}

/// Tài khoản này còn một gói chính cùng họ với `full` không, bản nào cũng tính (app vừa cập nhật thì tên đầy đủ đổi).
fn store_left(full: &str) -> Result<bool, String> {
    use windows::core::HSTRING;
    use windows::Management::Deployment::{PackageManager, PackageTypes};
    let Some(family) = super::leftovers::family_of(full) else { return store_package(full).map(|p| p.is_some()) };
    let found = PackageManager::new().and_then(|pm| pm.FindPackagesByUserSecurityIdPackageFamilyNameWithPackageTypes(&HSTRING::new(), &HSTRING::from(family), PackageTypes::Main));
    found.map(|v| v.into_iter().next().is_some()).map_err(|e| util::win_err(&e))
}

// ---------------- dung lượng thật ----------------

struct Size {
    bytes: u64,
    files: u64,
    newest: i64,
    hidden: bool,
    at: Instant,
}
/// theo thư mục (viết thường)
static SIZES: LazyLock<Mutex<HashMap<String, Size>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Kết quả đo còn mới của thư mục (bytes, số tệp).
pub fn cached_size(path: &str) -> Option<(u64, u64)> {
    let m = lock(&SIZES);
    m.get(&path.to_lowercase()).filter(|v| v.at.elapsed() < SIZE_TTL).map(|v| (v.bytes, v.files))
}

/// Kết quả đo còn mới, đủ cả tệp mới nhất (dùng chung cho thư mục liên quan / phần còn sót).
pub(crate) fn cached_walk(path: &str) -> Option<Walked> {
    let m = lock(&SIZES);
    m.get(&path.to_lowercase()).filter(|v| v.at.elapsed() < SIZE_TTL).map(|v| Walked { bytes: v.bytes, files: v.files, newest: v.newest, done: true, listed: true, hidden: v.hidden })
}

/// Ghi nhớ một lần đo XONG (đo dở thì không nhớ).
pub(crate) fn remember_walk(path: &str, w: &Walked) {
    if w.done {
        lock(&SIZES).insert(path.to_lowercase(), Size { bytes: w.bytes, files: w.files, newest: w.newest, hidden: w.hidden, at: Instant::now() });
    }
}

/// Bỏ mọi số đo đã nhớ (nút Làm mới).
pub fn clear_sizes() {
    lock(&SIZES).clear();
}

/// Thư mục vừa bị xoá / đổi: bỏ số đo của nó và mọi thư mục cha / con đã nhớ.
pub fn forget_sizes(paths: &[String]) {
    let mut m = lock(&SIZES);
    for p in paths {
        let l = p.trim_end_matches('\\').to_lowercase();
        m.retain(|k, _| !(k == &l || k.starts_with(&format!("{l}\\")) || l.starts_with(&format!("{k}\\"))));
    }
}

/// Kết quả đo một thư mục.
pub(crate) struct Walked {
    pub bytes: u64,
    pub files: u64,
    /// lần sửa mới nhất của một tệp bên trong, ms Unix (0 = thư mục rỗng)
    pub newest: i64,
    /// đo hết (false = hết hạn / bị dừng, số liệu là tối thiểu)
    pub done: bool,
    /// liệt kê được chính thư mục gốc; false = chưa đo được gì (không có quyền, đường dẫn lạ), 0 byte không phải là số đo
    pub listed: bool,
    /// có thư mục con không đọc được (không có quyền): số liệu và lần sửa mới nhất chưa tính phần đó
    pub hidden: bool,
}

/// Đo một thư mục (không theo junction/symlink).
pub(crate) fn walk(root: &str, until: Instant, stop: &AtomicBool, buf: &mut [u64]) -> Walked {
    const DIR: u32 = 0x10;
    const REPARSE: u32 = 0x400;
    let (mut bytes, mut files, mut newest) = (0u64, 0u64, 0i64);
    let mut stack = vec![du::long_path(root)];
    let (mut n, mut hidden) = (0u32, false);
    while let Some(dir) = stack.pop() {
        n += 1;
        if n.is_multiple_of(64) && (Instant::now() > until || stop.load(Ordering::Relaxed)) {
            return Walked { bytes, files, newest, done: false, listed: true, hidden };
        }
        let mut z = dir.clone();
        z.push(0);
        let read = du::list_dir(&z, buf, |e| {
            if e.attrs & DIR != 0 {
                if e.attrs & REPARSE == 0 {
                    let mut c = Vec::with_capacity(dir.len() + 1 + e.name.len());
                    c.extend_from_slice(&dir);
                    c.push(b'\\' as u16);
                    c.extend_from_slice(e.name);
                    stack.push(c);
                }
            } else {
                bytes += e.size;
                newest = newest.max(e.mtime);
                files += 1;
            }
        });
        if n == 1 && read.is_err() {
            return Walked { bytes, files, newest, done: false, listed: false, hidden: true };
        }
        hidden |= read.is_err();
    }
    Walked { bytes, files, newest, done: true, listed: true, hidden }
}

/// Thư mục đo được: có thật, không phải gốc ổ / thư mục hệ thống / thư mục chung của nhiều app.
pub(crate) fn measurable(p: &str) -> bool {
    let l = p.trim_end_matches('\\').to_lowercase();
    if l.len() <= 3 || du::protected(p) {
        return false;
    }
    let pf = |k: &str| std::env::var(k).unwrap_or_default().trim_end_matches('\\').to_lowercase();
    let shared = [pf("ProgramFiles"), pf("ProgramFiles(x86)"), pf("ProgramData"), pf("LOCALAPPDATA"), pf("APPDATA"), pf("USERPROFILE"), format!("{}\\programs", pf("LOCALAPPDATA"))];
    !shared.iter().any(|s| !s.is_empty() && l == *s)
}

/// Đo các thư mục (bỏ trùng), lớn trước; `emit(path, bytes, files, done)` sau mỗi thư mục. Dừng khi `stop` hoặc hết `budget`.
pub fn measure(paths: &[String], budget: Duration, stop: &AtomicBool, emit: impl Fn(&str, u64, u64, bool) + Sync) {
    let mut seen = HashSet::new();
    let todo: Vec<&String> = paths.iter().filter(|p| !p.is_empty() && measurable(p) && util::on_local_drive(p) && seen.insert(p.to_lowercase())).collect();
    let until = Instant::now() + budget;
    let next = AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..MEASURE_WORKERS.min(todo.len()) {
            sc.spawn(|| {
                let mut buf = vec![0u64; du::BUF_U64];
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(p) = todo.get(i) else { break };
                    if stop.load(Ordering::Relaxed) || Instant::now() > until {
                        break;
                    }
                    if let Some((b, f)) = cached_size(p) {
                        emit(p, b, f, true);
                        continue;
                    }
                    let Some(w) = caught(|| walk(p, until.min(Instant::now() + MEASURE_ITEM), stop, &mut buf)) else { continue };
                    remember_walk(p, &w);
                    // không liệt kê được: không báo gì, giao diện giữ số trình cài khai
                    if w.listed && !stop.load(Ordering::Relaxed) {
                        emit(p, w.bytes, w.files, w.done);
                    }
                }
            });
        }
    });
}

// ---------------- gỡ cài đặt ----------------

/// App đang chờ trình gỡ, mỗi lúc một app: (id, tên; rỗng khi chưa đọc được).
static RUNNING: Mutex<Option<(String, String)>> = Mutex::new(None);
/// Lượt gỡ mới nhất của mỗi app: gỡ lại app đó thì lượt cũ thôi theo dõi.
static TURNS: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(Default::default);
/// Trình gỡ hết chạy mà khoá registry vẫn còn: chờ thêm (nhiều trình gỡ xoá khoá ở bước cuối).
const KEY_GRACE: Duration = Duration::from_secs(5);
/// Lệnh gỡ nhờ Steam, trình duyệt…: người dùng còn phải bấm trong cửa sổ của nó, chỉ giữ lượt gỡ chừng này.
const LAUNCHER_HOLD: Duration = Duration::from_secs(3);
/// Khoá registry đã mất mà tiến trình chính (không giống trình gỡ) vẫn mở mãi: thôi chờ nó.
const LINGER: Duration = Duration::from_secs(60);
/// Theo dõi trong nền tối đa chừng này sau khi thôi giữ lượt gỡ.
const WATCH_MAX: Duration = Duration::from_secs(30 * 60);
/// Khoá vừa mất: chờ chừng này rồi xem lại (bản cập nhật xoá khoá rồi ghi lại).
const SETTLE: Duration = Duration::from_secs(3);
/// Windows gỡ một gói Store lâu nhất chừng này thì thôi giữ lượt gỡ.
const STORE_MAX: Duration = Duration::from_secs(5 * 60);

#[derive(Serialize, Clone, Debug, Default)]
pub struct UninstallOut {
    pub id: String,
    pub name: String,
    /// - "removed": không còn trong danh sách ứng dụng (gỡ xong thật)
    /// - "kept": trình gỡ đã đóng mà app vẫn còn (bị huỷ, hoặc lỗi trong `error`)
    /// - "waiting": còn chờ người dùng bấm trong chương trình `via` (Steam, trình duyệt…), hoặc chờ Windows gỡ nốt (`via` rỗng)
    /// - "detached": người dùng thôi chờ (hoặc quá hạn), trình gỡ có thể vẫn chạy
    /// - "expired": theo dõi đủ 30 phút mà app vẫn còn
    ///
    /// Sau "kept" / "waiting" / "detached" app vẫn theo dõi trong nền và gửi đúng một lần nữa: "removed" hoặc "expired".
    pub state: &'static str,
    pub via: String,
    /// kết quả tới sau một trong ba trạng thái ở trên: đừng tự xoá gì, hỏi lại người dùng
    pub late: bool,
    /// Windows Installer cần khởi động lại máy để gỡ nốt
    pub restart: bool,
    pub error: Option<String>,
    pub took_ms: u64,
}

/// App đang được gỡ (id), nếu có.
pub fn running() -> Option<String> {
    lock(&RUNNING).as_ref().map(|r| r.0.clone())
}

/// Tên ứng dụng đang chờ trình gỡ (chưa đọc được tên thì là mã của nó).
pub fn running_name() -> Option<String> {
    lock(&RUNNING).as_ref().map(|(id, name)| if name.is_empty() { id.clone() } else { name.clone() })
}

fn set_running(v: Option<(String, String)>) {
    *lock(&RUNNING) = v;
}

/// Việc gỡ đã bắt đầu.
enum Removal {
    /// tên gói đầy đủ
    Store(String),
    Desktop { tracked: Tracked, app: Box<App>, launcher: bool, via: String },
}

/// Bắt đầu gỡ `id`. Trả lỗi ngay nếu không chạy được trình gỡ. `done` được gọi trên luồng riêng: một lần khi gỡ xong, hai lần khi còn phải theo dõi tiếp
/// (xem `UninstallOut::state`).
pub fn uninstall(id: &str, done: impl Fn(UninstallOut) + Send + 'static) -> Result<String, String> {
    {
        let mut g = lock(&RUNNING);
        if let Some((cur, _)) = g.as_ref() {
            return Err(if cur == id { tr!("apps.err.uninstalling_this") } else { tr!("apps.err.uninstalling_other") });
        }
        *g = Some((id.to_owned(), String::new()));
        STOP_WAIT.store(false, Ordering::Relaxed);
    }
    let t0 = Instant::now();
    // sập ở đây cũng phải trả lượt gỡ
    let started = caught(|| start_removal(id)).unwrap_or_else(|| Err(tr!("errors.internal"))).and_then(|(name, job)| {
        set_running(Some((id.to_owned(), name.clone())));
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let turn = NEXT.fetch_add(1, Ordering::Relaxed) as u64;
        lock(&TURNS).insert(id.to_owned(), turn);
        let mut out = UninstallOut { id: id.to_owned(), name: name.clone(), ..Default::default() };
        let run = move || {
            // sập trong lúc theo dõi: trình gỡ vẫn đang chạy, nói là không rõ kết quả rồi trả lượt gỡ
            if caught(|| follow(job, t0, &mut out)).is_none() {
                out.state = "detached";
            }
            out.took_ms = t0.elapsed().as_millis() as u64;
            clear_sizes();
            invalidate();
            set_running(None);
            util::log_line(&format!("[Ứng dụng] Gỡ {}: {}{}", out.name, out.state, out.error.as_deref().map(|e| format!(" ({e})")).unwrap_or_default()));
            let _ = caught(|| done(out.clone()));
            if out.state == "removed" {
                return;
            }
            let gone = caught(|| watch(&out.id, turn)).unwrap_or(false);
            if !is_turn(&out.id, turn) {
                return; // người dùng đã gỡ lại app này
            }
            if gone {
                clear_sizes();
                invalidate();
                util::log_line(&format!("[Ứng dụng] {} đã được gỡ sau {} giây", out.name, t0.elapsed().as_secs()));
            }
            done(UninstallOut { state: if gone { "removed" } else { "expired" }, late: true, error: None, took_ms: t0.elapsed().as_millis() as u64, ..out });
        };
        // Windows không cấp được luồng: báo lỗi, không để app thoát và không giữ mãi trạng thái "đang gỡ"
        std::thread::Builder::new().spawn(run).map_err(|e| e.to_string())?;
        Ok(name)
    });
    if let Err(e) = &started {
        set_running(None);
        util::log_line(&format!("[Ứng dụng] Không gỡ được {id}: {e}"));
    }
    started
}

fn start_removal(id: &str) -> Result<(String, Removal), String> {
    if let Some(full) = id.strip_prefix("s|") {
        // danh sách app Store là của tài khoản đang chạy app, không phải của người đang ngồi trước máy
        if super::elevate::shell_user_differs() {
            return Err(tr!("apps.err.other_user"));
        }
        return Ok((list_store_name(full), Removal::Store(full.to_owned())));
    }
    let app = find_win32(id).ok_or_else(|| tr!("apps.err.gone_maybe_removed"))?;
    if !app.can_uninstall {
        return Err(tr!("apps.err.cannot_uninstall"));
    }
    let launcher = launcher_call(&app.command);
    let via = launcher_name(&app, launcher);
    let tracked = launch(&app.command, app.scope)?;
    util::log_line(&format!("[Ứng dụng] Gỡ {}: {}", app.name, app.command));
    Ok((app.name.clone(), Removal::Desktop { tracked, app: Box::new(app), launcher, via }))
}

/// Chương trình khác mà lệnh gỡ của app nhờ tới: tên ứng dụng có thư mục cài chứa nó, không có thì tên tệp (khi chắc là lệnh nhờ). Rỗng = trình gỡ của
/// chính app.
fn launcher_name(app: &App, sure: bool) -> String {
    let p = command_program(&app.command);
    let list = lock(&LIST);
    let all = list.iter().flat_map(|c| &c.apps);
    let owner = all
        .filter(|a| a.id != app.id && !a.location.is_empty() && (sure || !a.location_guessed) && !super::leftovers::shared_spelling(&a.location))
        .filter(|a| super::leftovers::inside(&p, &a.location))
        .max_by_key(|a| a.location.len());
    match owner {
        // trình gỡ nằm trong thư mục của chính app thì không phải nhờ ai
        Some(o) if sure || app.location.is_empty() || !super::leftovers::inside(&p, &app.location) => o.name.clone(),
        _ if sure => std::path::Path::new(&p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        _ => String::new(),
    }
}

/// Giữ lượt gỡ cho tới khi biết kết quả; ghi vào `out`.
fn follow(job: Removal, t0: Instant, out: &mut UninstallOut) {
    match job {
        Removal::Store(full) => {
            (out.state, out.error) = store_end(remove_package(&full), || store_left(&full));
        }
        Removal::Desktop { mut tracked, app, launcher, via } => {
            out.state = follow_desktop(&mut tracked, &app, launcher, t0 + UNINSTALL_MAX);
            if out.state == "kept" && !via.is_empty() {
                out.state = "waiting"; // chương trình khác đã nhận lời, chưa gỡ xong
            }
            if out.state == "waiting" {
                out.via = via;
            }
            if app.msi && matches!(out.state, "removed" | "kept") {
                let (why, restart) = tracked.exit_code().map(msi_end).unwrap_or_default();
                out.restart = restart;
                out.error = why.filter(|_| out.state == "kept");
            }
        }
    }
}

/// Theo dõi khoá registry VÀ trình gỡ: xong khi khoá đã mất và không còn tiến trình gỡ nào.
fn follow_desktop(tracked: &mut Tracked, app: &App, launcher: bool, until: Instant) -> &'static str {
    let there = || win32_exists(&app.id);
    let stop = || STOP_WAIT.load(Ordering::Relaxed) || Instant::now() > until;
    if launcher {
        // tiến trình vừa mở chuyển lời cho chương trình đang chạy rồi thoát, hoặc chính là chương trình đó và chạy mãi: không nói lên điều gì
        let hold = Instant::now() + LAUNCHER_HOLD;
        while there() {
            if stop() || Instant::now() > hold {
                return "waiting";
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        return "removed";
    }
    tracked.find(&stop);
    let (mut quiet, mut gone) = (None, None);
    loop {
        let alive = tracked.alive(&app.location);
        if there() {
            gone = None;
        } else if !alive || gone.get_or_insert_with(Instant::now).elapsed() > LINGER && !tracked.uninstalling(&app.location) {
            return "removed";
        }
        if stop() {
            return if there() { "detached" } else { "removed" };
        }
        if alive {
            quiet = None;
        } else if quiet.get_or_insert_with(Instant::now).elapsed() > KEY_GRACE {
            return "kept";
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Kết quả gỡ một gói Store: (trạng thái, lỗi). `r`: Ok(true) = Windows báo xong, Ok(false) = thôi chờ. `left`: tài khoản này còn gói nào cùng họ không
/// (app vừa cập nhật thì tên đầy đủ đổi mà app vẫn còn). Không hỏi được thì không bao giờ coi là đã gỡ.
fn store_end(r: Result<bool, String>, left: impl Fn() -> Result<bool, String>) -> (&'static str, Option<String>) {
    if r == Ok(false) {
        return (if STOP_WAIT.load(Ordering::Relaxed) { "detached" } else { "waiting" }, None);
    }
    match (left(), r) {
        (Ok(false), _) => ("removed", None),
        (_, Err(e)) => ("kept", Some(e)),
        (Ok(true), Ok(_)) => ("kept", Some(tr!("apps.err.store_still"))),
        (Err(_), Ok(_)) => ("waiting", None),
    }
}

/// Mã thoát của Windows Installer -> (lý do chưa gỡ được, cần khởi động lại máy).
fn msi_end(code: u32) -> (Option<String>, bool) {
    let why = match code {
        0 => None,
        3010 | 1641 => return (None, true),
        1602 => Some(tr!("apps.err.msi_cancelled")),
        1603 => Some(tr!("apps.err.msi_failed")),
        1605 => Some(tr!("apps.err.msi_unknown")),
        1612 => Some(tr!("apps.err.msi_no_source")),
        1618 => Some(tr!("apps.err.msi_busy")),
        c => Some(tr!("apps.err.msi_code", code = c)),
    };
    (why, false)
}

fn is_turn(id: &str, turn: u64) -> bool {
    lock(&TURNS).get(id) == Some(&turn)
}

/// App còn trong danh sách của Windows; không hỏi được thì coi là còn.
fn still_there(id: &str) -> bool {
    match id.strip_prefix("s|") {
        Some(full) => store_left(full).unwrap_or(true),
        None => win32_exists(id),
    }
}

/// Chờ trong nền tới khi app biến mất thật (true); hết hạn hoặc có lượt gỡ mới thì false. Không hỏi vòng: Windows báo khi khoá chứa nó đổi.
fn watch(id: &str, turn: u64) -> bool {
    let until = Instant::now() + WATCH_MAX;
    let change = KeyChange::of(id);
    loop {
        // đăng ký trước rồi mới xem, để không lỡ thay đổi xảy ra ở giữa
        let armed = change.arm();
        if !is_turn(id, turn) {
            return false;
        }
        if !still_there(id) {
            std::thread::sleep(SETTLE);
            if !still_there(id) {
                return is_turn(id, turn);
            }
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        change.wait(armed, left);
    }
}

/// Báo khi một khoá con được thêm / xoá dưới khoá chứa app.
struct KeyChange {
    key: Option<RegKey>,
    event: windows::Win32::Foundation::HANDLE,
}

impl KeyChange {
    fn of(id: &str) -> Self {
        use windows::Win32::System::Threading::CreateEventW;
        let key = if id.starts_with("s|") {
            RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(STORE_REPO, KEY_READ).ok()
        } else {
            let code = id.split('|').nth(1).unwrap_or_default();
            ROOTS.into_iter().find(|r| r.0 == code).and_then(|(_, hive, flags, ..)| open_root(hive, flags))
        };
        KeyChange { key, event: unsafe { CreateEventW(None, false, false, None) }.unwrap_or_default() }
    }

    fn arm(&self) -> bool {
        use windows::Win32::System::Registry::{RegNotifyChangeKeyValue, HKEY, REG_NOTIFY_CHANGE_NAME};
        let Some(k) = self.key.as_ref().filter(|_| !self.event.is_invalid()) else { return false };
        unsafe { RegNotifyChangeKeyValue(HKEY(k.raw_handle() as _), false, REG_NOTIFY_CHANGE_NAME, Some(self.event), true) }.is_ok()
    }

    fn wait(&self, armed: bool, left: Duration) {
        if armed {
            unsafe { windows::Win32::System::Threading::WaitForSingleObject(self.event, left.as_millis() as u32) };
        } else {
            std::thread::sleep(left.min(Duration::from_secs(5)));
        }
    }
}

impl Drop for KeyChange {
    fn drop(&mut self) {
        if !self.event.is_invalid() {
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.event) };
        }
    }
}

fn list_store_name(full: &str) -> String {
    store_package(full)
        .ok()
        .flatten()
        .and_then(|p| p.DisplayName().ok())
        .map(|h| h.to_string())
        .unwrap_or_else(|| full.split('_').next().unwrap_or(full).to_owned())
}

/// Nhờ Windows gỡ gói. Ok(true) = Windows báo xong; Ok(false) = thôi chờ (người dùng bấm, hoặc quá lâu), Windows vẫn đang gỡ.
fn remove_package(full: &str) -> Result<bool, String> {
    use windows::core::HSTRING;
    use windows::Management::Deployment::PackageManager;
    let pm = PackageManager::new().map_err(|e| util::win_err(&e))?;
    let op = pm.RemovePackageAsync(&HSTRING::from(full)).map_err(|e| util::win_err(&e))?;
    let until = Instant::now() + STORE_MAX;
    // AsyncStatus::Started = 0
    while op.Status().map_err(|e| util::win_err(&e))?.0 == 0 {
        if STOP_WAIT.load(Ordering::Relaxed) || Instant::now() > until {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let r = op.GetResults().map_err(|e| util::win_err(&e))?;
    let code = r.ExtendedErrorCode().map(|h| h.0).unwrap_or(0);
    if code < 0 {
        let text = r.ErrorText().map(|h| h.to_string()).unwrap_or_default();
        return Err(if text.trim().is_empty() { tr!("apps.err.win_code", code = format!("{code:08X}")) } else { text.trim().to_owned() });
    }
    Ok(true)
}

/// Mở trình sửa (ModifyPath / MsiExec /I) – không theo dõi.
pub fn modify(id: &str) -> Result<(), String> {
    let app = find_win32(id).ok_or_else(|| tr!("apps.err.gone"))?;
    if !app.can_modify {
        return Err(tr!("apps.err.no_modify"));
    }
    let k = id.splitn(3, '|').nth(2).unwrap_or_default();
    let cmd = match app.msi && is_guid(k) {
        true => format!("MsiExec.exe /I{k}"),
        false => {
            let mut it = id.splitn(3, '|');
            let code = it.nth(1).unwrap_or_default();
            let (_, hive, flags, ..) = ROOTS.into_iter().find(|r| r.0 == code).ok_or_else(|| tr!("apps.err.bad_id"))?;
            let key = open_root(hive, flags).and_then(|r| r.open_subkey_with_flags(k, KEY_READ).ok()).ok_or_else(|| tr!("apps.err.read_key"))?;
            s(&key, "ModifyPath")
        }
    };
    launch(&cmd, app.scope).map(drop)
}

/// "Thôi chờ" trình gỡ hiện tại (người dùng bấm): nhả lượt gỡ, app vẫn theo dõi trong nền (`watch`).
static STOP_WAIT: AtomicBool = AtomicBool::new(false);

pub fn stop_waiting() {
    STOP_WAIT.store(true, Ordering::Relaxed);
}

/// PID các tiến trình đang trong job (tối đa 128).
fn job_pids(job: windows::Win32::Foundation::HANDLE) -> Vec<u32> {
    use windows::Win32::System::JobObjects::{JobObjectBasicProcessIdList, QueryInformationJobObject};
    // JOBOBJECT_BASIC_PROCESS_ID_LIST: 2 × u32 rồi mảng ULONG_PTR
    let mut buf = vec![0usize; 1 + 128];
    let ok = unsafe { QueryInformationJobObject(Some(job), JobObjectBasicProcessIdList, buf.as_mut_ptr() as *mut _, (buf.len() * std::mem::size_of::<usize>()) as u32, None) }.is_ok();
    if !ok {
        return Vec::new();
    }
    let n = (buf[0] >> 32) as usize; // NumberOfProcessIdsInList (nửa sau của 8 byte đầu)
    buf.iter().skip(1).take(n.min(128)).map(|&p| p as u32).collect()
}

/// Tiến trình còn là trình gỡ: chạy từ Temp / thư mục của app, hoặc tên kiểu unins*, uninst*, Au_*, msiexec.
fn uninstaller_like(pid: u32, location: &str) -> bool {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    let path = unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return true };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return true; // không biết -> coi như còn đang gỡ
        }
        String::from_utf16_lossy(&buf[..len as usize]).to_lowercase()
    };
    let name = path.rsplit('\\').next().unwrap_or("");
    let temp = std::env::var("TEMP").unwrap_or_default().to_lowercase();
    let loc = location.trim_end_matches('\\').to_lowercase();
    (!temp.is_empty() && path.starts_with(&temp))
        || (!loc.is_empty() && path.starts_with(&format!("{loc}\\")))
        || name.contains("unin")
        || name.starts_with("au_")
        || name == "msiexec.exe"
}

/// Thêm vào `family` mọi con cháu của các PID trong đó.
fn grow_family(family: &mut HashSet<u32>, tree: &[(u32, u32, String)]) {
    loop {
        let before = family.len();
        for (pid, parent, _) in tree {
            if *pid != *parent && family.contains(parent) {
                family.insert(*pid);
            }
        }
        if family.len() == before {
            return;
        }
    }
}

/// Tiến trình trình gỡ (và job chứa mọi tiến trình con của nó; None khi nó không do app trực tiếp mở).
struct Tracked {
    process: windows::Win32::Foundation::HANDLE,
    job: Option<windows::Win32::Foundation::HANDLE>,
    /// Explorer mở giúp: (tên exe, giờ nhờ mở). Chưa biết tiến trình nào, `find` tự tìm.
    asked: Option<(String, u64)>,
    /// PID của nó và mọi con cháu đã thấy (chỉ dùng khi không có job)
    family: HashSet<u32>,
}

/// Explorer không báo gì về chương trình nó mở: hết từng này thời gian mà không thấy tiến trình và cũng không có hộp UAC đang hỏi
/// thì coi như không có gì để chờ (người dùng chọn Không, hoặc nó chỉ chuyển lời cho chương trình đang chạy rồi thoát).
const START_WAIT: Duration = Duration::from_secs(8);

/// Tiến trình tên `name` do Explorer vừa mở (từ `since`). `stop` = thôi tìm.
pub(super) fn find_started(name: &str, since: u64, stop: &dyn Fn() -> bool) -> Option<windows::Win32::Foundation::HANDLE> {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE};
    let mut quiet = Instant::now();
    while !stop() && quiet.elapsed() < START_WAIT {
        let explorer = super::proc_actions::shell_pid();
        for (pid, parent, exe) in util::process_tree() {
            if exe.eq_ignore_ascii_case("consent.exe") {
                quiet = Instant::now(); // Windows đang hỏi UAC
            }
            // Windows ghi Explorer là tiến trình cha cả khi chương trình được mở qua UAC
            if Some(parent) != explorer || !exe.eq_ignore_ascii_case(name) {
                continue;
            }
            unsafe {
                let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid) else { continue };
                let (mut made, mut a, mut b, mut c) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
                let ok = GetProcessTimes(h, &mut made, &mut a, &mut b, &mut c).is_ok();
                if ok && ((made.dwHighDateTime as u64) << 32 | made.dwLowDateTime as u64) >= since {
                    return Some(h);
                }
                let _ = CloseHandle(h);
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    None
}

impl Tracked {
    /// Explorer mở giúp: tìm tiến trình đó trước.
    fn find(&mut self, stop: &dyn Fn() -> bool) {
        if let Some((name, since)) = self.asked.take() {
            self.process = find_started(&name, since, stop).unwrap_or_default();
        }
    }

    fn main_done(&self) -> bool {
        unsafe { windows::Win32::System::Threading::WaitForSingleObject(self.process, 0) }.0 == 0
    }

    /// Trình gỡ còn chạy: tiến trình chính chưa thoát, hoặc còn tiến trình con là trình gỡ (NSIS / Inno chép mình ra Temp rồi chạy lại). Chương trình KHÔNG
    /// phải trình gỡ (trình duyệt mở trang khảo sát, app vừa được mở lại…) thì không tính.
    fn alive(&mut self, location: &str) -> bool {
        !self.process.is_invalid() && (!self.main_done() || self.uninstalling(location))
    }

    /// Còn tiến trình nào (kể cả tiến trình chính) trông như trình gỡ không.
    fn uninstalling(&mut self, location: &str) -> bool {
        let pids = match self.job {
            Some(job) => job_pids(job),
            None => {
                let main = unsafe { windows::Win32::System::Threading::GetProcessId(self.process) };
                self.family.insert(main);
                let tree = util::process_tree();
                grow_family(&mut self.family, &tree);
                let done = self.main_done();
                tree.iter().map(|t| t.0).filter(|p| self.family.contains(p) && !(done && *p == main)).collect()
            }
        };
        pids.into_iter().any(|p| uninstaller_like(p, location))
    }

    /// Mã thoát của tiến trình chính, khi nó đã thoát.
    fn exit_code(&self) -> Option<u32> {
        let mut code = 0;
        (!self.process.is_invalid() && self.main_done() && unsafe { windows::Win32::System::Threading::GetExitCodeProcess(self.process, &mut code) }.is_ok()).then_some(code)
    }
}

impl Drop for Tracked {
    fn drop(&mut self) {
        use windows::Win32::Foundation::CloseHandle;
        unsafe {
            if !self.process.is_invalid() {
                let _ = CloseHandle(self.process);
            }
            if let Some(j) = self.job {
                let _ = CloseHandle(j);
            }
        }
    }
}

// SAFETY: HANDLE chỉ là số; dùng trên một luồng tại một thời điểm.
unsafe impl Send for Tracked {}

/// "\"C:\a b\x.exe\" /S" -> ("C:\a b\x.exe", "/S"). Không có ngoặc kép: cắt ở ".exe" đầu tiên mà phần trước nó là tệp có thật (thư mục có
/// thể tên là "old.exe files"), không có tệp nào thì ở ".exe" đầu tiên.
fn split_command(cmd: &str) -> (String, String) {
    let c = cmd.trim();
    if let Some(rest) = c.strip_prefix('"') {
        if let Some(e) = rest.find('"') {
            return (rest[..e].to_owned(), rest[e + 1..].trim().to_owned());
        }
    }
    let ends: Vec<usize> = c.to_ascii_lowercase().match_indices(".exe").map(|(i, m)| i + m.len()).collect();
    if let Some(&first) = ends.first() {
        let real = |e: &&usize| std::path::Path::new(&c[..**e]).is_file();
        let end = if ends.len() > 1 && util::on_local_drive(c) { ends.iter().find(real).copied().unwrap_or(first) } else { first };
        return (c[..end].to_owned(), c[end..].trim().to_owned());
    }
    match c.split_once(' ') {
        Some((a, b)) => (a.to_owned(), b.trim().to_owned()),
        None => (c.to_owned(), String::new()),
    }
}

/// Lệnh gọi chương trình của Windows bằng tên trần (`MsiExec.exe /X{…}`, `rundll32 …`): thay bằng đường dẫn đầy đủ trong System32, vì với tên
/// trần Windows tìm trong thư mục của app và thư mục đang đứng trước.
fn with_system_path(cmd: &str) -> String {
    let c = cmd.trim();
    let (exe, rest) = match c.strip_prefix('"').and_then(|r| r.split_once('"')) {
        Some(p) => p,
        None => c.split_at(c.find(char::is_whitespace).unwrap_or(c.len())),
    };
    if exe.is_empty() || exe.contains(['\\', '/', ':']) {
        return cmd.to_owned();
    }
    let name = if exe.to_ascii_lowercase().ends_with(".exe") { exe.to_owned() } else { format!("{exe}.exe") };
    let full = util::system_dir().join(name);
    if full.is_file() {
        format!("\"{}\"{rest}", full.display())
    } else {
        cmd.to_owned()
    }
}

/// Chạy một dòng lệnh như Windows (CreateProcess), trong một job để theo dõi cả tiến trình con.
/// App chạy quyền thường mà trình gỡ cần quyền Admin -> hỏi UAC (ShellExecute "runas"), theo dõi qua PID cha.
/// App chạy quyền Admin -> `launch_as_user`.
#[allow(clippy::disallowed_methods)]
fn launch(cmd: &str, scope: &str) -> Result<Tracked, String> {
    use windows::core::{Error, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, ERROR_ELEVATION_REQUIRED};
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_BREAKAWAY_OK,
    };
    use windows::Win32::System::Threading::{CreateProcessW, ResumeThread, TerminateProcess, CREATE_SUSPENDED, PROCESS_INFORMATION, STARTUPINFOW};
    let cmd = with_system_path(&util::expand_env(cmd.trim()));
    if cmd.is_empty() {
        return Err(tr!("apps.err.no_uninstall_cmd"));
    }
    if crate::is_elevated() {
        // mục cài riêng cho một tài khoản: Explorer của tài khoản khác không gỡ được nó
        if scope == "user" && super::elevate::shell_user_differs() {
            return Err(tr!("apps.err.other_user"));
        }
        return launch_as_user(&cmd);
    }
    // chỉ rõ tệp cần chạy: đường dẫn có khoảng trắng mà thiếu ngoặc kép thì Windows thử "C:\Program.exe" trước
    let (exe, args) = split_command(&cmd);
    let path = std::path::Path::new(&exe);
    let known = path.is_absolute() && exe.to_ascii_lowercase().ends_with(".exe") && path.is_file();
    let program = known.then(|| util::wide(&exe));
    let mut line = util::wide(&if known { format!("\"{exe}\" {args}") } else { cmd.clone() });
    let dir = util::wide(&util::system_dir().to_string_lossy());
    let si = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut pi = PROCESS_INFORMATION::default();
    let program = program.as_ref().map_or(PCWSTR::null(), |p| PCWSTR(p.as_ptr()));
    let created = unsafe { CreateProcessW(program, Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_SUSPENDED, None, PCWSTR(dir.as_ptr()), &si, &mut pi) };
    if let Err(e) = created {
        if e.code() == ERROR_ELEVATION_REQUIRED.to_hresult() {
            return launch_elevated(&cmd);
        }
        return Err(tr!("apps.err.run_uninstaller", e = util::win_err(&e)));
    }
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).ok();
        let mut in_job = false;
        if let Some(j) = job {
            // cho phép tiến trình con tự xin ra khỏi job (một số trình cài cần), còn lại tự vào job
            let mut lim = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            lim.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_BREAKAWAY_OK;
            let _ = SetInformationJobObject(j, JobObjectExtendedLimitInformation, &lim as *const _ as *const _, std::mem::size_of_val(&lim) as u32);
            in_job = AssignProcessToJobObject(j, pi.hProcess).is_ok();
        }
        if ResumeThread(pi.hThread) == u32::MAX {
            let e = Error::from_thread();
            let _ = TerminateProcess(pi.hProcess, 1);
            let _ = CloseHandle(pi.hThread);
            let _ = CloseHandle(pi.hProcess);
            if let Some(j) = job {
                let _ = CloseHandle(j);
            }
            return Err(tr!("apps.err.resume_installer", e = util::win_err(&e)));
        }
        let _ = CloseHandle(pi.hThread);
        let job = match (job, in_job) {
            (Some(j), true) => Some(j),
            (Some(j), false) => {
                let _ = CloseHandle(j);
                None
            }
            _ => None,
        };
        Ok(Tracked { process: pi.hProcess, job, asked: None, family: Default::default() })
    }
}

/// Lệnh trong registry, kể cả mục của cả máy, thường trỏ tới tệp mà chương trình khác sửa được: không chạy bằng quyền Admin của app.
/// Không mở được bằng quyền thường thì báo lỗi, không bao giờ chạy thay bằng quyền Admin.
fn launch_as_user(cmd: &str) -> Result<Tracked, String> {
    let (exe, args) = split_command(cmd);
    let path = std::path::Path::new(&exe);
    if path.is_absolute() && !path.is_file() {
        return Err(tr!("apps.err.run_uninstaller", e = tr!("shell.err.not_found"))); // Explorer chỉ hiện hộp lỗi riêng của nó
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let since = util::file_time_now();
    super::shell::run_as_user(&exe, &args).map_err(|e| tr!("apps.err.no_desktop", e = util::win_err(&e)))?;
    Ok(Tracked { process: Default::default(), job: None, asked: Some((name, since)), family: Default::default() })
}

#[allow(clippy::disallowed_methods)]
fn launch_elevated(cmd: &str) -> Result<Tracked, String> {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let (exe, args) = split_command(cmd);
    let (exe, args) = (util::wide(&exe), util::wide(&args));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| tr!("apps.err.run_uninstaller", e = util::win_err(&e)))?;
    Ok(Tracked { process: info.hProcess, job: None, asked: None, family: Default::default() })
}

// ---------------- cho trợ lý AI ----------------

fn short_date(ms: i64) -> String {
    if ms <= 0 {
        return "?".into();
    }
    chrono::DateTime::from_timestamp_millis(ms).map(|t| t.format("%d/%m/%Y").to_string()).unwrap_or_else(|| "?".into())
}

/// Danh sách cho model: lọc theo tên, sắp theo dung lượng / tên / ngày cài. Đo thư mục cài đặt khi `measure`.
/// `measure_now` = đo thư mục cài đặt trước (tối đa 10 s, tới khi `stop`).
pub fn ai_report(name: Option<&str>, sort: &str, limit: usize, include_system: bool, measure_now: bool, stop: &AtomicBool) -> String {
    let all = list();
    let needle = name.map(|n| n.to_lowercase());
    let mut apps: Vec<&App> = all
        .apps
        .iter()
        .filter(|a| include_system || !a.system)
        .filter(|a| needle.as_ref().is_none_or(|n| a.name.to_lowercase().contains(n) || a.publisher.to_lowercase().contains(n)))
        .collect();
    if measure_now {
        let paths: Vec<String> = apps.iter().map(|a| a.location.clone()).collect();
        measure(&paths, Duration::from_secs(10), stop, |_, _, _, _| {});
    }
    let size = |a: &App| cached_size(&a.location).map(|v| v.0).unwrap_or(a.est_bytes);
    match sort {
        "name" => apps.sort_by_key(|a| a.name.to_lowercase()),
        "date" => apps.sort_by_key(|a| std::cmp::Reverse(a.installed)),
        // lâu không dùng trước; không biết có dùng hay không thì xuống cuối
        "last_used" => apps.sort_by_key(|a| (a.last_used == 0 && a.launches == 0 && !(all.usage_full && a.usage_known), a.last_used)),
        _ => apps.sort_by_key(|a| std::cmp::Reverse(size(a))),
    }
    let total = apps.len();
    let full = all.usage_full;
    let mut s = format!(
        "{} ứng dụng{} ({} app thường, {} app Store). Dung lượng: \"đo\" = đo thư mục cài đặt thật, \"≈\" = trình cài tự khai (thường thiếu dữ liệu trong AppData). \"Dùng lần cuối\" = lần Windows thấy một chương trình của app chạy (BAM/Prefetch, cần Admin{}) + số lần mở từ Start/Explorer; chương trình chạy nền tự động cũng tính.\n",
        total,
        needle.as_ref().map(|n| format!(" khớp \"{n}\"")).unwrap_or_default(),
        apps.iter().filter(|a| a.kind == "win32").count(),
        apps.iter().filter(|a| a.kind == "store").count(),
        if full { "" } else { " – đang thiếu" },
    );
    for a in apps.iter().take(limit) {
        let sz = match cached_size(&a.location) {
            _ if a.location_gone => "thư mục cài không còn".into(),
            Some((b, f)) => format!("{} đo ({} tệp)", du::sz(b), f),
            None if a.est_bytes > 0 => format!("≈{}", du::sz(a.est_bytes)),
            None => "?".into(),
        };
        let used = if a.last_used > 0 || a.launches > 0 {
            format!("dùng lần cuối {}", super::usage::describe(a.last_used, a.launches))
        } else if full && a.usage_known {
            if all.usage_since > 0 { format!("chưa thấy dùng từ {}", short_date(all.usage_since)) } else { "chưa thấy dùng gần đây".to_owned() }
        } else {
            "lần dùng: không rõ".to_owned()
        };
        let line = format!(
            "- {} · {} · v{} · cài {} · {} · {} · {}{}{} · {}\n",
            a.name,
            if a.publisher.is_empty() { "?" } else { &a.publisher },
            if a.version.is_empty() { "?" } else { &a.version },
            short_date(a.installed),
            used,
            sz,
            if a.kind == "store" { "Store" } else if a.scope == "user" { "người dùng" } else { "cả máy" },
            if a.arch.is_empty() { String::new() } else { format!(" {}", a.arch) },
            match a.broken {
                _ if a.system => " · hệ thống, không gỡ được",
                _ if !a.can_uninstall => " · không cho gỡ",
                "gone" => " · TRÌNH GỠ KHÔNG CÒN (người dùng bỏ dòng này khỏi danh sách được ở trang Ứng dụng)",
                "setup" => " · mất bản cài lưu sẵn nên chưa gỡ được (phải chạy lại bộ cài của nhà phát hành)",
                _ => "",
            },
            if a.location.is_empty() { "(không khai thư mục)" } else { &a.location },
        );
        if s.len() + line.len() > SUMMARY_MAX {
            let _ = writeln!(s, "… và {} ứng dụng khác (lọc theo `name` để xem).", total - apps.iter().position(|x| std::ptr::eq(*x, *a)).unwrap_or(0));
            break;
        }
        s.push_str(&line);
    }
    if let Some(e) = &all.store_error {
        let _ = writeln!(s, "(Không đọc được app Store: {e})");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Một app ghi hai lần (hai nhánh registry, chữ hoa thường khác nhau) là một dòng; khác lệnh gỡ, bản hay phạm vi thì là app khác.
    #[test]
    fn the_same_app_written_twice_is_one_row() {
        let app = |name: &str, version: &str, scope: &'static str, command: &str| App { name: name.into(), version: version.into(), scope, command: command.into(), ..Default::default() };
        let a = app("Zalo", "1.0", "user", r"C:\Zalo\Uninstall.exe /S");
        assert_eq!(entry_key(&a), entry_key(&App { id: "w|m32|Zalo".into(), arch: "x86", ..app("ZALO", "1.0", "user", r"c:\zalo\uninstall.exe /s") }));
        // app web của trình duyệt: trùng tên, mỗi app một mã
        for b in [app("Zalo", "1.0", "user", "chrome.exe --uninstall-app-id=b"), app("Zalo", "1.1", "user", &a.command), app("Zalo", "1.0", "machine", &a.command)] {
            assert_ne!(entry_key(&a), entry_key(&b));
        }
    }

    #[test]
    fn family_follows_children_of_a_finished_parent() {
        let tree: Vec<(u32, u32, String)> = [(0, 0), (4, 0), (30, 20), (20, 10), (40, 30), (50, 4)].map(|(a, b)| (a, b, String::new())).into();
        let mut f = HashSet::from([10]); // 10 đã thoát, không còn trong danh sách
        grow_family(&mut f, &tree);
        assert_eq!(f, HashSet::from([10, 20, 30, 40]));
    }

    #[test]
    fn parses_registry_bits() {
        assert_eq!(icon_path(r#""C:\A b\x.exe",0"#), r"C:\A b\x.exe");
        assert_eq!(icon_path(r"C:\A\x.ico"), r"C:\A\x.ico");
        assert_eq!(icon_path(r"C:\A\x.exe,-101"), r"C:\A\x.exe");
        assert_eq!(icon_path("none"), "");
        assert!(parse_date("20240131") > 0);
        assert_eq!(parse_date("2024-1-31"), 0);
        assert_eq!(split_command(r#""C:\a b\u.exe" /S"#), (r"C:\a b\u.exe".to_owned(), "/S".to_owned()));
        // chương trình của Windows gọi bằng tên trần: thành đường dẫn đầy đủ; đường dẫn sẵn có và tên lạ giữ nguyên
        let sys = util::system_dir().display().to_string();
        assert_eq!(with_system_path("MsiExec.exe /X{A-1}"), format!("\"{sys}\\MsiExec.exe\" /X{{A-1}}"));
        assert_eq!(with_system_path("msiexec /I{A-1}"), format!("\"{sys}\\msiexec.exe\" /I{{A-1}}"));
        assert_eq!(with_system_path("\"rundll32.exe\" a.dll,X"), format!("\"{sys}\\rundll32.exe\" a.dll,X"));
        for keep in [r#""C:\a b\u.exe" /S"#, r"C:\a b\u.exe /S", r"C:\Windows\SysWOW64\msiexec.exe /X{A}", "khong-co-that.exe /S", ""] {
            assert_eq!(with_system_path(keep), keep);
        }
        assert_eq!(split_command(r"C:\a b\u.exe /S"), (r"C:\a b\u.exe".to_owned(), "/S".to_owned()));
        assert_eq!(percent_decode("C:/Program%20Files/x"), "C:/Program Files/x");
        // İ dài thêm một byte khi viết thường: vị trí tìm được phải đúng trên chuỗi gốc
        assert_eq!(split_command(r"C:\İİ\u.exe"), (r"C:\İİ\u.exe".to_owned(), String::new()));
        assert_eq!(split_command(r"C:\İİ\u.exe /S"), (r"C:\İİ\u.exe".to_owned(), "/S".to_owned()));
        let dir = std::env::temp_dir().join(format!("fomeg-split-{}.exe cu", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("u.exe");
        std::fs::write(&exe, b"").unwrap();
        let exe = exe.to_string_lossy().into_owned();
        assert_eq!(split_command(&format!("{exe} /S")), (exe, "/S".to_owned()), "thư mục có .exe trong tên");
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(percent_decode("C:/%ệ/%C4%90/%"), "C:/%ệ/Đ/%");
    }

    #[test]
    fn install_folders_get_one_spelling() {
        assert_eq!(clean_path(r#""D:/Riot Games/League\""#), r"D:\Riot Games\League");
        assert_eq!(clean_path(r"C:\Users\A\AppData\Roaming\..\Local\OP.GG\"), r"C:\Users\A\AppData\Local\OP.GG");
        assert_eq!(clean_path(r"\\?\C:\Tools\.\X"), r"C:\Tools\X");
        assert_eq!(clean_path(r"%SystemRoot%\Fonts").to_lowercase(), format!(r"{}\fonts", util::windir().to_lowercase()));
        assert_eq!(clean_path(r"\\may-chu\app"), r"\\may-chu\app");
        for bad in ["", "   ", "Steam", r"..\x", "C:"] {
            assert_eq!(clean_path(bad), "", "{bad}");
        }
        assert_eq!(clean_location(r"C:\"), (String::new(), false));
        // khai chính tệp chương trình -> thư mục chứa nó, coi là suy ra
        let dir = std::env::current_dir().unwrap().join("src");
        let dir = dir.to_str().unwrap();
        assert_eq!(clean_location(&format!(r"{dir}\App.exe")), (dir.to_owned(), true));
        assert_eq!(clean_location(&dir.replace('\\', "/")), (dir.to_owned(), false));
        assert_eq!(clean_location(r"C:\Windows\explorer.exe"), (String::new(), false));
    }

    #[test]
    fn launcher_folders_are_not_guessed() {
        let dir = std::env::current_dir().unwrap().join("src");
        let dir = dir.to_str().unwrap();
        let guess = |command: String, icon: &str, declared: &[String]| {
            let mut a = App { command, icon: icon.into(), ..Default::default() };
            guess_location(&mut a, declared);
            (a.location, a.location_guessed)
        };
        let none = (String::new(), false);
        assert_eq!(guess(format!(r#""{dir}\uninstall.exe" /S"#), "", &[]), (dir.to_owned(), true));
        for args in ["steam://uninstall/730", "--profile-directory=Default --uninstall-app-id=abc", "--uninstall-product=lol --uninstall-patchline=live"] {
            assert_eq!(guess(format!(r#""{dir}\steam.exe" {args}"#), &format!(r"{dir}\x.exe"), &[]), none, "{args}");
        }
        // chương trình nằm trong thư mục một ứng dụng khác khai
        assert_eq!(guess(format!(r"{dir}\remover.exe -game x"), "", &[dir.to_uppercase()]), none);
        let icon = format!(r"{dir}\core\app.exe");
        assert_eq!(guess(r"C:\Windows\x.exe".into(), &icon, &[]), (format!(r"{dir}\core"), true));
    }

    #[test]
    fn unknown_use_is_not_unused() {
        let cmd = r#""C:\Steam\steam.exe" steam://uninstall/1"#;
        assert!(own_program(r"C:\Tool\tool.exe", "x"));
        for (icon, command) in [(r"C:\Tool\tool.ico", "x"), (r"C:\Tool\unins000.exe", "x"), (r"C:\ProgramData\Package Cache\{1}\Python.exe", "x"), (r"C:\Windows\Installer\{1}\pwsh.exe", "x"), (r"C:\Steam\steam.exe", cmd)] {
            assert!(!own_program(icon, command), "{icon}");
        }
        assert!(own_program(r"C:\Games\game.exe", cmd));
        let app = |kind: &'static str, location: &str| App { kind, location: location.into(), key: "A.B_1.0_x64__8wekyb3d8bbwe".into(), ..Default::default() };
        let mut v = [app("win32", ""), app("win32", r"C:\A"), app("win32", r"C:\B"), app("store", "")];
        let names = |n: &str| Programs { names: vec![n.into()], icon: false };
        apply_usage(&mut v, &[Programs::default(), names("uninstall.exe"), names("Tool.exe"), Programs::default()], &Default::default());
        assert_eq!(v.map(|a| a.usage_known), [false, false, true, true]);
    }

    #[test]
    fn a_folder_that_cannot_be_listed_has_no_size() {
        let mut buf = vec![0u64; du::BUF_U64];
        let w = walk(r"C:\fomeg-khong-co-that", Instant::now() + Duration::from_secs(5), &AtomicBool::new(false), &mut buf);
        assert!(!w.listed && !w.done);
        measure(&[r"C:\fomeg-khong-co-that".into()], Duration::from_secs(5), &AtomicBool::new(false), |p, _, _, _| panic!("không được báo số đo: {p}"));
        let w = walk(&std::env::current_dir().unwrap().join("src").to_string_lossy(), Instant::now() + Duration::from_secs(5), &AtomicBool::new(false), &mut buf);
        assert!(w.listed && w.done && w.bytes > 0);
    }

    #[test]
    fn removal_results() {
        let e = |s: &str| Err::<bool, String>(s.into());
        assert_eq!(store_end(Ok(true), || Ok(false)), ("removed", None));
        // gói tự biến mất dù lệnh gỡ báo lỗi
        assert_eq!(store_end(e("x"), || Ok(false)), ("removed", None));
        assert_eq!(store_end(e("x"), || Ok(true)), ("kept", Some("x".into())));
        // không hỏi lại được: không bao giờ coi là đã gỡ
        assert_eq!(store_end(e("x"), || e("y")), ("kept", Some("x".into())));
        assert_eq!(store_end(Ok(true), || e("y")), ("waiting", None));
        // bản khác của cùng app vẫn còn
        assert_eq!(store_end(Ok(true), || Ok(true)).0, "kept");
        assert_eq!(store_end(Ok(false), || panic!("Windows còn đang gỡ")), ("waiting", None));
        assert_eq!((msi_end(0), msi_end(3010), msi_end(1641)), ((None, false), (None, true), (None, true)));
        assert!(msi_end(1618).0.unwrap().contains("1618") && msi_end(1234).0.unwrap().contains("1234") && !msi_end(1602).1);
        assert!(!still_there("w|u|fomeg-khong-co-that") && still_there("w|u|") == win32_exists("w|u|"));
        assert!(!still_there("s|Fomeg.KhongCo_1.0.0.0_x64__8wekyb3d8bbwe") || store_left("Fomeg.KhongCo_1.0.0.0_x64__8wekyb3d8bbwe").is_err());
    }

    /// Chạy "trình gỡ" thật (cmd.exe) cho các mục do chính test ghi vào HKCU: gỡ xong ngay, bị huỷ, và nhờ chương trình khác gỡ.
    #[test]
    fn machine_uninstall_follows_the_registry_key() {
        if crate::is_elevated() {
            eprintln!("bỏ qua: app quyền Admin mở trình gỡ qua Explorer của màn hình nền");
            return;
        }
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let key = |n: &str| format!("fomeg-test-{}-{n}", std::process::id());
        let sys = util::system_dir().display().to_string();
        let make = |n: &str, args: &str| {
            let (k, _) = hkcu.create_subkey(format!(r"{UNINSTALL}\{}", key(n))).unwrap();
            k.set_value("DisplayName", &format!("Fomeg test {n}")).unwrap();
            k.set_value("UninstallString", &format!(r#""{sys}\cmd.exe" /c {args}"#)).unwrap();
            format!("w|u|{}", key(n))
        };
        struct Clean(Vec<String>);
        impl Drop for Clean {
            fn drop(&mut self) {
                self.0.iter().for_each(|k| drop(RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(format!(r"{UNINSTALL}\{k}"))));
            }
        }
        let _clean = Clean(["steam", "cancel", "ok"].map(key).to_vec());
        let (tx, rx) = std::sync::mpsc::channel();
        let run = |id: &str| {
            let tx = tx.clone();
            uninstall(id, move |r| tx.send((r.id, r.state, r.via, r.late, r.error)).unwrap())
        };
        let next = || rx.recv_timeout(Duration::from_secs(20)).expect("phải có kết quả");

        let steam = make("steam", "exit steam://uninstall/1");
        assert_eq!(run(&steam).unwrap(), "Fomeg test steam");
        assert!(run(&steam).is_err(), "mỗi lúc một trình gỡ");
        assert_eq!(next(), (steam.clone(), "waiting", "cmd".into(), false, None));
        assert!(running().is_none(), "đã nhả lượt gỡ");

        let cancel = make("cancel", "exit 0");
        run(&cancel).unwrap();
        assert_eq!(next(), (cancel.clone(), "kept", String::new(), false, None));

        // xong muộn: cả hai vẫn đang được theo dõi
        for n in ["steam", "cancel"] {
            hkcu.delete_subkey_all(format!(r"{UNINSTALL}\{}", key(n))).unwrap();
        }
        let mut late = [next(), next()];
        late.sort_by(|a, b| b.0.cmp(&a.0));
        assert_eq!(late.map(|r| (r.0, r.1, r.3)), [(steam, "removed", true), (cancel, "removed", true)]);

        let ok = make("ok", &format!(r"reg delete HKCU\{UNINSTALL}\{} /f", key("ok")));
        run(&ok).unwrap();
        assert_eq!(next(), (ok, "removed", String::new(), false, None));
    }

    /// Danh sách thật trên máy này (chỉ đọc) + đo vài thư mục.
    #[test]
    fn machine_real_list() {
        let r = list();
        println!("{} app, {} ms, lỗi Store: {:?}", r.apps.len(), r.took_ms, r.store_error);
        assert!(!r.apps.is_empty());
        let n = |f: fn(&App) -> bool| r.apps.iter().filter(|a| f(a)).count();
        println!("thư mục: {} khai, {} suy ra, {} không có, {} không còn; không rõ lần dùng: {}", n(|a| !a.location.is_empty() && !a.location_guessed), n(|a| a.location_guessed), n(|a| a.location.is_empty()), n(|a| a.location_gone), n(|a| !a.usage_known));
        for a in r.apps.iter().filter(|a| !a.broken.is_empty()) {
            println!("  trình gỡ mất [{}] {} | msi {} | {}", a.broken, a.name, a.msi, a.command);
        }
        for a in r.apps.iter().filter(|a| a.location_gone || a.location_guessed || launcher_call(&a.command)) {
            println!("  {} | {} | suy ra {} | không còn {} | {}", a.name, a.location, a.location_guessed, a.location_gone, a.command);
        }
        assert!(r.apps.iter().all(|a| a.location.is_empty() || a.location == clean_path(&a.location)));
        if let Some(a) = r.apps.iter().find(|a| a.kind == "store") {
            assert_eq!(store_left(&a.key), Ok(true), "{}", a.key);
            // bản khác của cùng app: tên đầy đủ khác, vẫn là còn cài
            let other = a.key.replacen(&format!("_{}_", a.version), "_0.0.0.1_", 1);
            assert_eq!(store_left(&other), Ok(true), "{other}");
        }
        for a in r.apps.iter().take(8) {
            println!("{} | {} | {} | {} | {} | icon={}", a.name, a.kind, a.version, a.location, a.command, a.icon);
        }
        let paths: Vec<String> = r.apps.iter().map(|a| a.location.clone()).take(10).collect();
        let t0 = Instant::now();
        let n = AtomicUsize::new(0);
        measure(&paths, Duration::from_secs(20), &AtomicBool::new(false), |_, _, _, _| {
            n.fetch_add(1, Ordering::Relaxed);
        });
        println!("đo {} thư mục: {} ms", n.load(Ordering::Relaxed), t0.elapsed().as_millis());
        let rep = ai_report(None, "size", 10, false, false, &AtomicBool::new(false));
        assert!(rep.len() <= SUMMARY_MAX + 200);
    }
}
