//! Thư mục liên quan của một ứng dụng và phần còn sót sau khi gỡ.
//!
//! Không có vị trí cố định nào, nên tìm theo DẤU NHẬN DIỆN của app: tên (bỏ phiên bản), tên thư mục cài, tên exe của
//! icon, nhà phát hành. Chỉ xem cấp 1 của các nơi app hay ghi (AppData Roaming/Local/LocalLow, Programs, ProgramData,
//! Program Files, thư mục chấm trong hồ sơ người dùng) và cấp 2 trong thư mục của nhà phát hành – mỗi nơi một lệnh
//! liệt kê (`du::list_dir`), vài ms. Thư mục cũng khớp với một app KHÁC đang cài thì đánh dấu "dùng chung", không tích sẵn.
//!
//! - `related(app)`: cho popup gỡ cài đặt và ngăn chi tiết.
//! - `scan()`: phần còn sót của các app ĐÃ GỠ (app tự nhớ danh sách app thấy lần trước, `apps_seen.json`; app biến mất
//!   -> ghi vào `apps_removed.json`), dữ liệu app Store mồ côi (`AppData\Local\Packages\<family>` không còn gói), và các
//!   thư mục trong WindowsApps không còn thuộc tài khoản này (gói không còn ai dùng: gỡ qua PackageManager; gói tài khoản khác đang dùng, mồ côi /
//!   bản cũ: chỉ báo, Windows tự dọn – không xoá tay thư mục do TrustedInstaller giữ).
//!
//! Chỉ đọc. Xoá thư mục đi qua `du_delete_paths` (Thùng rác hoặc vĩnh viễn theo lựa chọn của người dùng, chặn thư mục
//! hệ thống); thư mục cài đặt khai là thư mục chung (`install_shared`) không bao giờ cho tích; gỡ gói qua `remove_packages`.
use super::util::lock;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use crate::tr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use winreg::enums::KEY_READ;
use winreg::RegKey;

use super::apps::{self, App};
use super::{du, util};

const MEASURE_WORKERS: usize = 6;
const RELATED_BUDGET: Duration = Duration::from_secs(5);
const SCAN_BUDGET: Duration = Duration::from_secs(15);
const HISTORY_MAX: usize = 300;
const DAY_MS: i64 = 86_400_000;
/// dữ liệu app Store mồ côi không đụng tới trong chừng này thì tích sẵn
const OLD_MS: i64 = 30 * DAY_MS;

/// Tên quá chung, không dùng làm dấu nhận diện.
const STOP: &[&str] = &[
    "app", "apps", "main", "launcher", "setup", "uninstall", "uninst", "unins000", "update", "updater", "install", "installer",
    "program", "programs", "client", "desktop", "bin", "icon", "logo", "productlogo", "appicon", "windows", "microsoft",
    "google", "data", "user", "users", "common", "shared", "tools", "system", "service", "helper", "runtime", "cache", "temp",
    "local", "roaming", "x64", "x86", "amd64", "win64", "win32", "software", "studio", "edition", "free", "pro", "player",
    "browser", "manager", "driver", "drivers", "package", "packages", "packagecache", "default", "settings", "config",
    "application", "applications", "current", "release", "resources", "files", "games",
];
/// Hậu tố công ty bỏ khi lấy tên nhà phát hành.
const CORP: &[&str] = &["inc", "corp", "corporation", "llc", "ltd", "limited", "co", "gmbh", "ag", "sa", "srl", "bv", "plc", "company", "international", "technologies", "technology", "software", "the"];
/// Thư mục không bao giờ đề xuất (của Windows / dùng chung / chính app này).
const NEVER: &[&str] = &[
    "microsoft", "windows", "packages", "temp", "programs", "commonfiles", "windowsapps", "modifiablewindowsapps", "fomegwindowsapp", "quanlykhoidong",
    "comfomegwindowsapp", "comquanlykhoidongapp", "packagecache", "regid199106commicrosoft", "usoshared", "usoprivate", "ssh", "intel", "nvidia",
    "nvidiacorporation", "amd", "realtek", "windowsdefender", "windowsnt", "internetexplorer", "referenceassemblies", "msbuild",
    "dotnet", "uninstallinformation", "installshieldinstallationinformation", "virtualstore", "crashdumps", "d3dscache",
    "connecteddevicesplatform", "comms", "publishers", "desktop", "documents", "downloads", "pictures", "music", "videos",
    "onedrive", "favorites", "links", "contacts", "searches", "savedgames", "appdata",
];

#[derive(Serialize, Clone, Debug, Default)]
pub struct Found {
    /// thư mục trên đĩa
    pub path: String,
    /// tên gói đầy đủ (kind = "package")
    pub package: Option<String>,
    /// "folder" | "package" (gỡ qua Windows) | "info" (chỉ báo, không thao tác được)
    pub kind: &'static str,
    /// nơi tìm thấy: "Thư mục cài đặt", "AppData\Roaming"…
    pub area: String,
    /// app sở hữu (với phần còn sót: app đã gỡ / gói)
    pub owner: String,
    pub reason: String,
    /// chắc là của app -> tích sẵn
    pub sure: bool,
    /// tên app khác đang cài cũng khớp thư mục này
    pub shared: Option<String>,
    pub bytes: u64,
    pub files: u64,
    pub newest: i64,
    /// đo chưa hết (quá hạn), số liệu là tối thiểu
    pub partial: bool,
    /// có thư mục con không đọc được: chưa biết trong đó có gì
    #[serde(skip)]
    pub hidden: bool,
    /// lúc app chủ được ghi là đã gỡ (ms Unix; 0 = không rõ / không phải app đã gỡ)
    #[serde(skip)]
    pub removed_at: i64,
    /// nhận ra chỉ nhờ trùng tên
    #[serde(skip)]
    pub by_name: bool,
}

#[derive(Serialize)]
pub struct ScanOut {
    pub items: Vec<Found>,
    pub took_ms: u64,
    /// số app đã gỡ đang được nhớ
    pub removed_known: usize,
    pub windowsapps_error: Option<String>,
    /// không đọc được đủ danh sách ứng dụng thường: có thể sót app đang dùng thư mục -> không tích sẵn mục nào
    pub incomplete: bool,
}

// ---------------- dấu nhận diện ----------------

/// chữ thường, chỉ chữ + số
pub(crate) fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

#[derive(Default, Clone, Serialize, Deserialize, Debug)]
pub struct Ident {
    /// id của mục trên trang Ứng dụng (rỗng ở lịch sử ghi bởi bản cũ)
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub publisher: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub removed_at: i64,
    /// thư mục cài chỉ là suy ra (app không khai); None = lịch sử của bản cũ, không rõ
    #[serde(default)]
    pub guessed: Option<bool>,
    /// trang web cài thành app qua trình duyệt: không có thư mục riêng, tên là tên trang web -> không tìm theo tên
    #[serde(default)]
    pub web: bool,
    /// chỉ biết thư mục (dịch vụ, mục registry không tên): là chủ của thư mục đó, không nhận gì theo tên
    #[serde(skip)]
    pub place: bool,
}

impl Ident {
    fn of(a: &App) -> Self {
        let web = a.command.to_ascii_lowercase().contains("--uninstall-app-id=");
        Ident {
            id: a.id.clone(),
            name: a.name.clone(),
            publisher: a.publisher.clone(),
            // thư mục suy ra của app web là thư mục của trình duyệt
            location: if web { String::new() } else { a.location.clone() },
            icon: a.icon.clone(),
            removed_at: 0,
            guessed: Some(a.location_guessed),
            web,
            place: false,
        }
    }

    /// App Store (lịch sử của bản cũ không có id: nhận ra qua thư mục cài).
    fn store(&self) -> bool {
        self.id.starts_with("s|") || self.location.to_lowercase().contains("\\windowsapps\\")
    }

    /// Family của app Store (chữ thường), không đổi khi app cập nhật.
    fn family(&self) -> Option<String> {
        if !self.store() {
            return None;
        }
        let full = self.id.strip_prefix("s|").or_else(|| self.location.rsplit('\\').next())?;
        family_of(&full.to_lowercase())
    }

    /// Tên không kèm phiên bản + nhà phát hành: bản mới của cùng một app (khoá registry đổi theo phiên bản) vẫn trùng.
    fn product(&self) -> Option<String> {
        let base = self.name.split('(').next().unwrap_or(&self.name);
        let name: String = words(base).into_iter().filter(|w| !w.chars().any(|c| c.is_ascii_digit())).collect();
        (!name.is_empty()).then(|| format!("{name}|{}", publisher_key(&self.publisher).unwrap_or_else(|| norm(&self.publisher))))
    }
}

struct Keys {
    keys: Vec<String>,
    publisher: Option<String>,
}

fn publisher_key(p: &str) -> Option<String> {
    let w: Vec<String> = words(p).into_iter().filter(|w| !CORP.contains(&w.as_str())).collect();
    let k = w.first().cloned()?;
    // nhà phát hành lớn (google…) vẫn dùng được: có nhiều app nên chỉ xem từng thư mục con, không lấy cả thư mục
    (k.chars().count() >= 4).then_some(k)
}

fn keys(id: &Ident) -> Keys {
    if id.web || id.place {
        return Keys { keys: Vec::new(), publisher: None };
    }
    // tên bỏ phần trong ngoặc ("(x64)", "(User)") và các từ có chữ số (phiên bản)
    let base = id.name.split('(').next().unwrap_or(&id.name);
    let all = words(base);
    let no_ver: Vec<&String> = all.iter().filter(|w| !w.chars().any(|c| c.is_ascii_digit())).collect();
    let pubw: HashSet<String> = words(&id.publisher).into_iter().collect();
    let mut k: Vec<String> = vec![
        norm(base),
        no_ver.iter().map(|s| s.as_str()).collect::<String>(),
        no_ver.iter().filter(|w| !pubw.contains(w.as_str())).map(|s| s.as_str()).collect::<String>(),
    ];
    if !id.location.is_empty() && !id.store() {
        if let Some(b) = Path::new(&id.location).file_name() {
            k.push(norm(&b.to_string_lossy()));
        }
    }
    if !id.icon.is_empty() {
        if let Some(b) = Path::new(&id.icon).file_stem() {
            k.push(norm(&b.to_string_lossy()));
        }
    }
    let mut seen = HashSet::new();
    k.retain(|x| x.chars().count() >= 4 && !STOP.contains(&x.as_str()) && !NEVER.contains(&x.as_str()) && seen.insert(x.clone()));
    Keys { keys: k, publisher: publisher_key(&id.publisher) }
}

/// "ldplayer9" khớp "ldplayer" (phần thừa là số / ≤ 2 ký tự); khoá ngắn (< 6) phải trùng hẳn.
fn key_match(f: &str, key: &str) -> bool {
    if f == key {
        return true;
    }
    let rest_ok = |r: &str| r.chars().all(|c| c.is_ascii_digit()) || r.chars().count() <= 2;
    (key.len() >= 6 && f.strip_prefix(key).is_some_and(rest_ok)) || (f.len() >= 6 && key.strip_prefix(f).is_some_and(rest_ok))
}

fn matches(f: &str, k: &Keys) -> bool {
    k.keys.iter().any(|key| key_match(f, key))
}

/// Tên thư mục / tên nhóm -> ứng dụng đã cài (cùng quy tắc nhận diện ở trên). Dùng cho trang Dọn dẹp: tên thật + icon
/// của nhóm cache. Nhiều app cùng khớp thì chọn app có tên khớp sát nhất (khoá dài nhất), không chắc thì không chọn.
pub(crate) struct AppMatcher<'a> {
    apps: &'a [App],
    keys: Vec<Keys>,
}

impl<'a> AppMatcher<'a> {
    pub(crate) fn new(apps: &'a [App]) -> Self {
        AppMatcher { keys: apps.iter().map(|a| keys(&Ident::of(a))).collect(), apps }
    }
    /// `names`: các tên thử theo thứ tự (vd. "Google Chrome", rồi thư mục "Chrome").
    pub(crate) fn find(&self, names: &[&str]) -> Option<&'a App> {
        for n in names {
            let f = norm(n);
            if f.chars().count() < 4 || STOP.contains(&f.as_str()) || NEVER.contains(&f.as_str()) {
                continue;
            }
            let best = self
                .keys
                .iter()
                .enumerate()
                .filter_map(|(i, k)| k.keys.iter().filter(|key| key_match(&f, key)).map(|key| key.len()).max().map(|l| (l, i)))
                .max_by_key(|&(l, i)| (l, std::cmp::Reverse(i)));
            if let Some((_, i)) = best {
                return Some(&self.apps[i]);
            }
        }
        None
    }
}

// ---------------- nơi tìm ----------------

struct Entry {
    area: &'static str,
    path: String,
    norm: String,
}

fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_default().trim_end_matches('\\').to_owned()
}

/// Tên chỉ là GỐC dùng chung khi đứng làm thư mục cài đặt (Program Files / ProgramData / Users trên mọi ổ). Chỉ dùng cho
/// `install_shared`, không lọc `entries()`.
const SHARED_ROOTS: &[&str] = &["programfiles", "programfilesx86", "programfilesarm", "programdata", "users"];

/// Thư mục cài đặt khai trong registry (hoặc suy ra) mà thực ra là thư mục CHUNG: gốc ổ, mọi thứ trong %SystemRoot%,
/// gốc AppData / Programs / Program Files / ProgramData (trên mọi ổ), hồ sơ người dùng (`Users\<tên>`, `Users\Public`),
/// Local / Roaming / LocalLow, OneDrive, đường dẫn có Windows / Temp / Installer / Package Cache / Common Files
/// (`apps::NOT_APP_DIR`), hoặc tên như Documents, Desktop, Downloads, AppData, Microsoft… (`NEVER`).
/// Xét cả cách viết đã chuẩn hoá lẫn đường dẫn thật trên đĩa (tên 8.3 như `PROGRA~1`, `.` / `..`, liên kết); không đọc
/// được đường dẫn thật thì coi là chung. Không bao giờ cho tích để dọn (nhất là khi người dùng chọn xoá vĩnh viễn).
pub(crate) fn install_shared(location: &str) -> bool {
    let Some(p) = du::normalize_abs(location) else { return true };
    if shared_spelling(&p) || !util::on_local_drive(&p) {
        return true;
    }
    match real_path(&p) {
        Some(r) => shared_spelling(&r),
        None => true,
    }
}

/// Đường dẫn tuyệt đối đã chuẩn hoá (`du::normalize_abs`) là thư mục chung, không phải thư mục riêng của một app. Chỉ so chuỗi.
pub(crate) fn shared_spelling(p: &str) -> bool {
    let sys = env("SystemRoot");
    if !apps::measurable(p) || (!sys.is_empty() && inside(p, &sys)) {
        return true;
    }
    let l = format!("{}\\", p.to_lowercase());
    if apps::NOT_APP_DIR.iter().any(|b| l.contains(b)) {
        return true;
    }
    let path = Path::new(p);
    let name_of = |q: Option<&Path>| q.and_then(Path::file_name).map(|n| norm(&n.to_string_lossy())).unwrap_or_default();
    let (name, parent) = (name_of(Some(path)), name_of(path.parent()));
    name.is_empty()
        || NEVER.contains(&name.as_str())
        || SHARED_ROOTS.contains(&name.as_str())
        || name.starts_with("onedrive")
        // hồ sơ người dùng (Users\<tên>, Users\Public) và Local / Roaming / LocalLow của mọi tài khoản
        || matches!(parent.as_str(), "users" | "appdata")
}

/// Đường dẫn thật trên đĩa (tên dài thay tên 8.3, bỏ `.` / `..`, liên kết -> đích), dạng thường (không có `\\?\`).
fn real_path(p: &str) -> Option<String> {
    let c = std::fs::canonicalize(p).ok()?;
    let s = c.to_string_lossy();
    let s = match s.strip_prefix(r"\\?\UNC\") {
        Some(unc) => format!(r"\\{unc}"),
        None => s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned(),
    };
    du::normalize_abs(&s)
}

/// Thư mục do Windows giữ (chủ sở hữu là TrustedInstaller): app chỉ báo, không xoá tay.
fn windows_owned(path: &str) -> bool {
    util::owner_sid(path).as_deref() == Some(super::trust::TRUSTED_INSTALLER)
}

/// Thư mục không được xoá (chặn chung của app, hoặc do Windows giữ) -> chỉ báo.
fn protect(v: &mut [Found]) {
    let common: Vec<String> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramData"].map(env).into_iter().filter(|d| !d.is_empty()).collect();
    for f in v.iter_mut().filter(|f| f.kind == "folder") {
        if du::delete_blocked(&f.path) || (common.iter().any(|d| inside(&f.path, d)) && windows_owned(&f.path)) {
            f.kind = "info";
            f.sure = false;
            f.reason = tr!("leftovers.reason.protected");
        }
    }
}

/// App đang cài khác (kể cả mục ẩn của registry) có thư mục cài đặt nằm trong `dir` hoặc trùng nó (vd. game trong thư
/// viện Steam): xoá `dir` sẽ xoá luôn app đó.
fn installed_inside<'a>(owners: &'a Owners, dir: &str, except: &str) -> Option<&'a str> {
    let d = du::normalize_abs(dir)?;
    // `place`: thường là thành phần của chính app này; lúc xoá mới xét (`recheck`)
    owners.ids.iter().filter(|o| o.ident.id != except && !o.ident.place && o.ident.location.len() > 3).find(|o| inside(&o.ident.location, &d)).map(|o| o.ident.name.as_str())
}

/// Nhãn nơi "hồ sơ người dùng" (khoá yml); các nhãn khác là tên thư mục, không dịch.
const PROFILE_AREA: &str = "leftovers.area.profile";

fn area_label(a: &str) -> String {
    if a == PROFILE_AREA { tr!(PROFILE_AREA) } else { a.to_owned() }
}

/// (nhãn, thư mục, chỉ thư mục chấm)
fn roots() -> Vec<(&'static str, String, bool)> {
    let (local, prof) = (env("LOCALAPPDATA"), env("USERPROFILE"));
    vec![
        ("AppData\\Roaming", env("APPDATA"), false),
        ("AppData\\Local", local.clone(), false),
        ("AppData\\LocalLow", format!("{prof}\\AppData\\LocalLow"), false),
        ("AppData\\Local\\Programs", format!("{local}\\Programs"), false),
        ("ProgramData", env("ProgramData"), false),
        ("Program Files", env("ProgramFiles"), false),
        ("Program Files (x86)", env("ProgramFiles(x86)"), false),
        (PROFILE_AREA, prof, true),
    ]
}

fn nul(p: &str) -> Vec<u16> {
    let mut w = du::long_path(p);
    w.push(0);
    w
}

fn subdirs(dir: &str, buf: &mut [u64], dots_only: bool, mut f: impl FnMut(String, String)) {
    const DIR: u32 = 0x10;
    const REPARSE: u32 = 0x400;
    let _ = du::list_dir(&nul(dir), buf, |e| {
        if e.attrs & DIR == 0 || e.attrs & REPARSE != 0 {
            return;
        }
        let name = String::from_utf16_lossy(e.name);
        if dots_only && !name.starts_with('.') {
            return;
        }
        f(format!("{dir}\\{name}"), name);
    });
}

fn entries() -> Vec<Entry> {
    let mut out = Vec::new();
    let mut buf = vec![0u64; du::BUF_U64];
    let mut seen = HashSet::new();
    for (area, dir, dots) in roots() {
        if dir.is_empty() || !seen.insert(dir.to_lowercase()) {
            continue;
        }
        subdirs(&dir, &mut buf, dots, |path, name| {
            let n = norm(&name);
            if !n.is_empty() && !NEVER.contains(&n.as_str()) {
                out.push(Entry { area, path, norm: n });
            }
        });
    }
    out
}

pub(crate) fn inside(p: &str, dir: &str) -> bool {
    let (p, d) = (p.to_lowercase(), dir.trim_end_matches('\\').to_lowercase());
    p == d || p.starts_with(&format!("{d}\\"))
}

/// Mọi app đang cài (kể cả mục ẩn của registry: thành phần hệ thống, bản cập nhật) -> dấu nhận diện, để biết thư mục
/// nào còn chủ.
fn installed_idents(list: &[App]) -> Vec<Ident> {
    let mut out: Vec<Ident> = list.iter().map(Ident::of).collect();
    for (_, hive, flags, ..) in apps::ROOTS {
        let Ok(root) = RegKey::predef(hive).open_subkey_with_flags(apps::UNINSTALL, KEY_READ | flags) else { continue };
        for key in util::reg_keys(&root) {
            let Ok(k) = root.open_subkey_with_flags(&key, KEY_READ) else { continue };
            let name: String = k.get_value("DisplayName").unwrap_or_default();
            let publisher: String = k.get_value("Publisher").unwrap_or_default();
            let location = k.get_value::<String, _>("InstallLocation").map(|s| apps::clean_location(&s).0).unwrap_or_default();
            if name.trim().is_empty() {
                // không có tên để nhận theo tên, nhưng thư mục nó khai vẫn có chủ
                if !location.is_empty() {
                    let name = Path::new(&location).file_name().map_or_else(|| key.clone(), |n| n.to_string_lossy().into_owned());
                    out.push(Ident { name, location, place: true, ..Default::default() });
                }
                continue;
            }
            // cùng tên với app trong danh sách = chính nó hoặc gói thành phần của nó; khác nhà phát hành thì là app khác
            let same = |a: &App| a.name == name && (publisher.trim().is_empty() || publisher_key(&publisher) == publisher_key(&a.publisher));
            if list.iter().any(same) {
                continue;
            }
            out.push(Ident { name, publisher, location, ..Default::default() });
        }
    }
    out.extend(service_dirs());
    out
}

/// Thư mục chứa chương trình của các dịch vụ còn đăng ký (kể cả thư viện chạy trong svchost): dịch vụ của driver, phần mềm bảo mật…
/// thường không có mục nào trong danh sách ứng dụng. Chỉ lấy dịch vụ còn tệp và chưa bị đánh dấu xoá; bỏ thư mục chung và %SystemRoot%.
fn service_dirs() -> Vec<Ident> {
    let hklm = RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE);
    let Ok(root) = hklm.open_subkey_with_flags(r"SYSTEM\CurrentControlSet\Services", KEY_READ) else { return Vec::new() };
    let mut out = Vec::new();
    for key in util::reg_keys(&root) {
        let Ok(k) = root.open_subkey_with_flags(&key, KEY_READ) else { continue };
        if k.get_value::<u32, _>("DeleteFlag").is_ok_and(|v| v != 0) {
            continue;
        }
        let dll = || k.open_subkey_with_flags("Parameters", KEY_READ).ok()?.get_value::<String, _>("ServiceDll").ok();
        let files = [k.get_value::<String, _>("ImagePath").ok().map(|c| util::exe_path(&c)), dll().map(|d| util::expand_env(&d))];
        for f in files.into_iter().flatten() {
            let Some(dir) = Path::new(&f).parent().and_then(|d| du::normalize_abs(&d.to_string_lossy())) else { continue };
            if !shared_spelling(&dir) && util::on_local_drive(&f) && Path::new(&f).is_file() {
                out.push(Ident { name: tr!("leftovers.owner.service", name = key), location: dir, place: true, ..Default::default() });
            }
        }
    }
    out
}

struct Owner {
    ident: Ident,
    keys: Keys,
    /// thư mục cài khai là thư mục chung (AppData, Program Files…): không coi mọi thứ bên trong là của app này
    wide: bool,
}

struct Owners {
    ids: Vec<Owner>,
    /// nhà phát hành -> số app đang cài của họ
    pubs: HashMap<String, usize>,
}

impl Owners {
    fn new(ids: Vec<Ident>) -> Self {
        let ids: Vec<Owner> = ids
            .into_iter()
            .map(|mut i| {
                i.location = apps::clean_path(&i.location);
                Owner { keys: keys(&i), wide: shared_spelling(&i.location), ident: i }
            })
            .collect();
        let mut pubs = HashMap::new();
        for o in &ids {
            if let Some(p) = &o.keys.publisher {
                *pubs.entry(p.clone()).or_insert(0) += 1;
            }
        }
        Owners { ids, pubs }
    }

    /// App đang cài (khác app có id `except`; None = không trừ ai) sở hữu thư mục này: thư mục nằm trong / chứa thư mục
    /// cài của nó, hoặc khớp tên. Đang xem một app thì không tính dịch vụ và mục không tên: thường là của chính app đó.
    fn owner(&self, path: &str, f: &str, except: Option<&str>) -> Option<&str> {
        let all = || self.ids.iter().filter(|o| except.is_none_or(|x| o.ident.id != x && !o.ident.place));
        all().find(|o| o.has_path(path)).or_else(|| all().find(|o| matches(f, &o.keys))).map(|o| o.ident.name.as_str())
    }
}

impl Owner {
    /// Thư mục nằm trong, trùng hoặc chứa thư mục cài của app này.
    fn has_path(&self, path: &str) -> bool {
        let l = &self.ident.location;
        l.len() > 3 && (inside(l, path) || (!self.wide && inside(path, l)))
    }
}

/// Các thư mục của một app (theo dấu nhận diện) trong `ents`, kèm thư mục của nhà phát hành (cấp 2).
/// `except`: id của app đang được xem / gỡ (trang Ứng dụng); None khi tìm phần còn sót của app ĐÃ gỡ – lúc đó mọi app đang
/// cài đều là chủ, kể cả app cùng tên được cài lại.
fn find_for(id: &Ident, except: Option<&str>, k: &Keys, ents: &[Entry], owners: &Owners, buf: &mut [u64], out: &mut Vec<Found>) {
    // cả thư mục của nhà phát hành chỉ khi không còn app nào khác của họ (app đang xem tính là một)
    let solo_pub = k.publisher.as_ref().filter(|p| owners.pubs.get(*p).copied().unwrap_or(0) <= usize::from(except.is_some()));
    let store = id.store();
    for e in ents {
        // app Store chỉ ghi dữ liệu trong hồ sơ người dùng: thư mục trùng tên ở nơi khác là của app thường
        let appdata = e.area.starts_with("AppData");
        if store && !appdata {
            continue;
        }
        if !id.location.is_empty() && inside(&e.path, &id.location) {
            continue;
        }
        if matches(&e.norm, k) {
            let shared = owners.owner(&e.path, &e.norm, except).map(str::to_owned);
            out.push(Found {
                path: e.path.clone(),
                kind: "folder",
                area: area_label(e.area),
                owner: id.name.clone(),
                reason: tr!("leftovers.reason.name_match", name = id.name),
                // chỉ tích sẵn khi TRÙNG HẲN một dấu nhận diện; gần giống ("ldplayer" / "ldplayer9") thì để người dùng quyết
                sure: shared.is_none() && appdata && k.keys.contains(&e.norm),
                shared,
                by_name: true,
                ..Default::default()
            });
        } else if k.publisher.as_deref() == Some(e.norm.as_str()) {
            // thư mục của nhà phát hành: chỉ mình app này -> cả thư mục; nhiều app -> xem từng thư mục con
            if solo_pub.is_some() && owners.owner(&e.path, &e.norm, except).is_none() {
                out.push(Found {
                    path: e.path.clone(),
                    kind: "folder",
                    area: area_label(e.area),
                    owner: id.name.clone(),
                    reason: tr!("leftovers.reason.publisher_folder", publisher = id.publisher),
                    sure: false,
                    ..Default::default()
                });
            } else {
                subdirs(&e.path, buf, false, |path, name| {
                    let n = norm(&name);
                    if matches(&n, k) && !(!id.location.is_empty() && inside(&path, &id.location)) {
                        let shared = owners.owner(&path, &n, except).map(str::to_owned);
                        out.push(Found {
                            path,
                            kind: "folder",
                            area: area_label(e.area),
                            owner: id.name.clone(),
                            reason: tr!("leftovers.reason.in_publisher_folder", publisher = id.publisher),
                            sure: shared.is_none() && appdata && k.keys.contains(&n),
                            shared,
                            by_name: true,
                            ..Default::default()
                        });
                    }
                });
            }
        }
    }
}

/// Bỏ mục nằm trong mục khác, bỏ trùng (cùng đường dẫn: giữ mục chỉ báo, rồi tới mục chắc chắn).
fn dedup(v: &mut Vec<Found>) {
    v.sort_by_key(|f| (f.path.to_lowercase(), f.kind != "info", !f.sure));
    let mut keep: Vec<Found> = Vec::with_capacity(v.len());
    for f in v.drain(..) {
        if let Some(k) = keep.last_mut().filter(|k| k.path.to_lowercase() == f.path.to_lowercase()) {
            k.removed_at = k.removed_at.max(f.removed_at);
            continue;
        }
        let parents = keep.iter_mut().filter(|k| k.kind == "folder" && inside(&f.path, &k.path));
        if f.kind == "folder" {
            if parents.count() > 0 {
                continue;
            }
        } else {
            // thư mục chứa một mục chỉ được báo: không tích sẵn
            parents.for_each(|k| k.sure = false);
        }
        keep.push(f);
    }
    *v = keep;
}

/// Đo dung lượng các thư mục (song song, có hạn), bỏ mục rỗng không đáng kể. `stop` = thôi đo (người dùng bấm Dừng trợ lý).
fn measure(v: &mut [Found], budget: Duration, stop: &AtomicBool) {
    let until = Instant::now() + budget;
    let next = AtomicUsize::new(0);
    let res: Mutex<Vec<(usize, apps::Walked)>> = Mutex::new(Vec::new());
    let paths: Vec<(usize, String)> = v.iter().enumerate().map(|(i, f)| (i, f.path.clone())).collect();
    std::thread::scope(|sc| {
        for _ in 0..MEASURE_WORKERS.min(paths.len()) {
            sc.spawn(|| {
                let mut buf = vec![0u64; du::BUF_U64];
                while let Some((i, p)) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
                    // đo rồi (≤ 10 phút, chưa bị xoá / đổi) -> dùng lại
                    let w = apps::cached_walk(p).unwrap_or_else(|| {
                        let w = apps::walk(p, until, stop, &mut buf);
                        apps::remember_walk(p, &w);
                        w
                    });
                    lock(&res).push((*i, w));
                }
            });
        }
    });
    for (i, w) in res.into_inner().unwrap_or_default() {
        let f = &mut v[i];
        f.bytes = w.bytes;
        f.files = w.files;
        f.newest = w.newest;
        f.partial = !w.done;
        f.hidden = w.hidden;
    }
}

/// Bỏ tích sẵn những thư mục chưa đủ căn cứ, sau khi đo. `unread_store`: không đọc được danh sách app Store nên trùng tên chưa nói lên
/// điều gì (thư mục có thể là của app Store đang cài).
fn untick(v: &mut [Found], theirs: Option<&str>, unread_store: bool) {
    for f in v.iter_mut().filter(|f| f.kind == "folder") {
        if f.hidden {
            f.sure = false;
            f.reason = tr!("leftovers.reason.hidden", reason = f.reason);
        }
        // hồ sơ của tài khoản cấp quyền quản trị, không phải của người đang dùng máy
        if theirs.is_some_and(|p| inside(&f.path, p)) || (unread_store && f.by_name) {
            f.sure = false;
        }
    }
}

/// Hồ sơ của tài khoản đang chạy app khi đó không phải tài khoản đang đăng nhập Windows.
fn foreign_profile() -> Option<String> {
    super::elevate::shell_user_differs().then(|| env("USERPROFILE")).filter(|p| !p.is_empty())
}

/// Không đọc được danh sách app Store.
fn store_unread(unread: &[String]) -> bool {
    unread.iter().any(|u| u.starts_with("s|"))
}

// ---------------- dữ liệu dùng chung (cache) ----------------
//
// Chủ sở hữu (mọi app đang cài + mục ẩn của registry) và danh sách thư mục cấp 1 của các nơi tìm: dựng một lần, dùng lại
// cho mọi app được xem trong 30 s. Danh sách app đọc lại (cài / gỡ, apps::generation đổi) hoặc vừa xoá thư mục
// (`invalidate`) -> dựng lại. Xem chi tiết từng app sau lần đầu chỉ còn so chuỗi trong bộ nhớ.

const CTX_TTL: Duration = Duration::from_secs(30);

struct Ctx {
    owners: Owners,
    ents: Vec<Entry>,
    gen: u64,
    at: Instant,
}

static CTX: Mutex<Option<Arc<Ctx>>> = Mutex::new(None);

/// Bỏ dữ liệu dùng chung (vừa xoá / gỡ gì đó).
pub fn invalidate() {
    *lock(&CTX) = None;
}

fn ctx(list: &[App]) -> Arc<Ctx> {
    let gen = apps::generation();
    let mut g = lock(&CTX);
    if let Some(c) = g.as_ref().filter(|c| c.gen == gen && c.at.elapsed() < CTX_TTL) {
        return c.clone();
    }
    let c = Arc::new(Ctx { owners: Owners::new(installed_idents(list)), ents: entries(), gen, at: Instant::now() });
    *g = Some(c.clone());
    c
}

// ---------------- thư mục liên quan của một app ----------------

/// Thư mục cài đặt + các thư mục liên quan của app `id`, đã đo. Thư mục cài đặt luôn đứng đầu.
pub fn related(id: &str, stop: &AtomicBool) -> Result<Vec<Found>, String> {
    let apps::ListOut { apps: list, unread, .. } = apps::list();
    let app = list.iter().find(|a| a.id == id).cloned().or_else(|| apps::find(id)).ok_or_else(|| tr!("apps.err.gone"))?;
    let cx = ctx(&list);
    let owners = &cx.owners;
    let mut out = Vec::new();
    let store = app.kind == "store";
    let ident = Ident::of(&app);
    if !ident.location.is_empty() && apps::local_dir(&app.location) {
        // thư mục cài đặt khai là thư mục chung (AppData, Programs, Documents…): chỉ báo, không bao giờ cho tích
        let shared_root = !store && install_shared(&app.location);
        // app khác cài bên trong (hoặc cùng thư mục): cũng chỉ báo, không bao giờ cho tích
        let holds = if store || shared_root { None } else { installed_inside(owners, &app.location, &app.id) };
        let blocked = store || shared_root || holds.is_some();
        // app khác cũng nhận thư mục này (tên khớp / nằm trong thư mục cài của nó): cho tích nhưng không tích sẵn
        let shared = if blocked {
            holds.map(str::to_owned)
        } else {
            let base = Path::new(&app.location).file_name().map(|n| norm(&n.to_string_lossy())).unwrap_or_default();
            owners.owner(&app.location, &base, Some(&app.id)).map(str::to_owned)
        };
        out.push(Found {
            path: app.location.clone(),
            kind: if blocked { "info" } else { "folder" },
            area: tr!("leftovers.area.install"),
            owner: app.name.clone(),
            reason: if store {
                tr!("leftovers.reason.store_install")
            } else if shared_root {
                tr!("leftovers.reason.install_shared")
            } else if let Some(other) = holds {
                tr!("leftovers.reason.install_holds", name = other)
            } else if app.location_guessed {
                tr!("leftovers.reason.install_guessed")
            } else {
                tr!("leftovers.reason.install")
            },
            // `!shared_root` đã gồm `apps::measurable`
            sure: !blocked && shared.is_none() && !app.location_guessed,
            shared,
            ..Default::default()
        });
    }
    if store {
        if let Some(fam) = family_of(&app.key) {
            let p = format!("{}\\Packages\\{fam}", env("LOCALAPPDATA"));
            if Path::new(&p).is_dir() {
                out.push(Found { path: p, kind: "info", area: tr!("leftovers.area.store_data"), owner: app.name.clone(), reason: tr!("leftovers.reason.store_data"), ..Default::default() });
            }
        }
    }
    let k = keys(&ident);
    let mut buf = vec![0u64; du::BUF_U64];
    find_for(&ident, Some(&app.id), &k, &cx.ents, owners, &mut buf, &mut out);
    protect(&mut out);
    if !complete(&unread) {
        out.iter_mut().for_each(|f| f.sure = false);
    }
    let first = out.first().map(|f| f.path.clone());
    dedup(&mut out);
    // giữ thư mục cài đặt ở đầu
    if let Some(p) = first {
        if let Some(i) = out.iter().position(|f| f.path == p) {
            let f = out.remove(i);
            out.insert(0, f);
        }
    }
    measure(&mut out, RELATED_BUDGET, stop);
    untick(&mut out, foreign_profile().as_deref(), store_unread(&unread));
    Ok(out)
}

/// Name_Version_Arch_Resource_PublisherId -> Name_PublisherId
pub(crate) fn family_of(full: &str) -> Option<String> {
    let p: Vec<&str> = full.split('_').collect();
    (p.len() == 5).then(|| format!("{}_{}", p[0], p[4]))
}

// ---------------- lịch sử app đã gỡ ----------------

fn seen_path() -> Option<std::path::PathBuf> {
    util::data_dir().map(|d| d.join("apps_seen.json"))
}
fn removed_path() -> Option<std::path::PathBuf> {
    util::data_dir().map(|d| d.join("apps_removed.json"))
}
/// Err = tệp có đó mà không đọc được: đừng ghi đè lên nó.
fn load<T: serde::de::DeserializeOwned + Default>(p: Option<std::path::PathBuf>) -> std::io::Result<T> {
    p.map_or_else(|| Ok(T::default()), |p| util::read_json(&p))
}
fn save<T: Serialize>(p: Option<std::path::PathBuf>, v: &T) -> std::io::Result<()> {
    let Some(p) = p else { return Ok(()) };
    util::write_atomic(&p, &serde_json::to_vec(v)?)
}
fn log_history(r: std::io::Result<()>) {
    if let Err(e) = r {
        util::log_line(&format!("Không cập nhật được lịch sử ứng dụng đã gỡ: {e}"));
    }
}

static HISTORY: Mutex<()> = Mutex::new(());

type Seen = HashMap<String, Ident>;

/// Danh sách ứng dụng thường đã đọc đủ chưa (`apps::ListOut::unread`). Lỗi riêng phần Store không tính: máy đã tắt dịch
/// vụ Store lỗi mãi, mà app Store giữ dữ liệu ở `Packages`, được xét riêng.
fn complete(unread: &[String]) -> bool {
    !unread.iter().any(|u| u.starts_with("w|"))
}

/// Gọi sau mỗi lần đọc danh sách: app có lần trước mà nay không còn -> ghi là đã gỡ.
pub fn note_seen(list: &apps::ListOut) {
    let _g = lock(&HISTORY);
    let now: Vec<Ident> = list.apps.iter().map(Ident::of).collect();
    log_history((|| {
        let (seen, removed) = update_history(load(seen_path())?, load(removed_path())?, now, &list.unread, chrono::Utc::now().timestamp_millis());
        // "đã gỡ" trước: ghi dở thì lần sau vẫn tính lại được từ "đã thấy" cũ
        if let Some(h) = removed {
            save(removed_path(), &h)?;
        }
        save(seen_path(), &seen)
    })());
}

/// (đã thấy, đã gỡ) lần trước + danh sách lần này -> (đã thấy, đã gỡ nếu có thay đổi). App vắng mặt chỉ tính là đã gỡ
/// khi phần registry / kho Store chứa nó đọc được (`unread`), không phải bản mới của cùng một app, và không phải app web.
fn update_history(old: Seen, mut removed: Vec<Ident>, now: Vec<Ident>, unread: &[String], t: i64) -> (Seen, Option<Vec<Ident>>) {
    let names: HashSet<String> = now.iter().map(|i| i.name.clone()).collect();
    let fams: HashSet<String> = now.iter().filter_map(Ident::family).collect();
    let products: HashSet<String> = now.iter().filter_map(Ident::product).collect();
    let mut seen: Seen = now.into_iter().map(|i| (i.id.clone(), i)).collect();
    let here = |seen: &Seen, i: &Ident| seen.contains_key(&i.id) || names.contains(&i.name) || i.family().is_some_and(|f| fams.contains(&f));
    let (before, mut gone) = (removed.len(), Vec::new());
    for (id, mut i) in old {
        // bản cũ của app này chỉ ghi id ở khoá
        i.id = id;
        if here(&seen, &i) {
            continue;
        }
        if unread.iter().any(|u| i.id.starts_with(u.as_str())) {
            seen.insert(i.id.clone(), i); // chưa biết: để lần sau xét
        } else if !i.web && i.product().is_none_or(|p| !products.contains(&p)) {
            gone.push(i);
        }
    }
    // app đã được cài lại thì không còn là "đã gỡ"
    removed.retain(|i| !here(&seen, i));
    let changed = removed.len() != before || !gone.is_empty();
    add_removed(&mut removed, gone, t);
    (seen, changed.then_some(removed))
}

fn add_removed(h: &mut Vec<Ident>, gone: Vec<Ident>, t: i64) {
    for mut i in gone {
        // đã ghi lúc gỡ qua app: giữ đúng ngày đó
        let known = h.iter().find(|x| !i.id.is_empty() && x.id == i.id).map(|x| x.removed_at);
        h.retain(|x| x.name != i.name);
        i.removed_at = known.filter(|&k| k > 0).unwrap_or(t);
        h.push(i);
    }
    let n = h.len();
    if n > HISTORY_MAX {
        h.drain(..n - HISTORY_MAX);
    }
}

/// App vừa mất khỏi danh sách nhưng một bản khác của nó đang cài: vừa được cập nhật (bản mới dùng khoá registry khác), không phải gỡ.
pub fn updated(app: &App) -> bool {
    let i = Ident::of(app);
    !i.web && apps::list_with(true).apps.iter().map(Ident::of).any(|x| same_product(&i, &x))
}

fn same_product(a: &Ident, b: &Ident) -> bool {
    a.name == b.name || a.product().is_some_and(|p| b.product() == Some(p)) || a.family().is_some_and(|f| b.family() == Some(f))
}

/// App vừa được gỡ qua trang Ứng dụng.
pub fn note_removed(app: &App) {
    let i = Ident::of(app);
    if i.web {
        return;
    }
    let _g = lock(&HISTORY);
    log_history((|| {
        let mut h: Vec<Ident> = load(removed_path())?;
        let id = i.id.clone();
        // gỡ lần này là lần mới nhất
        h.retain(|x| x.id != id);
        add_removed(&mut h, vec![i], chrono::Utc::now().timestamp_millis());
        save(removed_path(), &h)?;
        // không còn là "đã thấy": lần đọc danh sách tới không ghi nó thành vừa gỡ thêm lần nữa
        let mut seen: Seen = load(seen_path())?;
        if seen.remove(&id).is_some() {
            save(seen_path(), &seen)?;
        }
        Ok(())
    })());
}

/// Quên một app đã gỡ (người dùng bấm "Bỏ qua").
pub fn forget(name: &str) -> Result<(), String> {
    let _g = lock(&HISTORY);
    let mut h: Vec<Ident> = load(removed_path()).map_err(|e| e.to_string())?;
    h.retain(|x| x.name != name);
    save(removed_path(), &h).map_err(|e| e.to_string())
}

// ---------------- phần còn sót ----------------

/// Gói Store của người dùng hiện tại: (tên đầy đủ, family) – mọi loại gói.
fn my_packages() -> Result<(HashSet<String>, HashSet<String>), String> {
    use windows::core::HSTRING;
    use windows::Management::Deployment::{PackageManager, PackageTypes};
    let pm = PackageManager::new().map_err(|e| util::win_err(&e))?;
    let (mut full, mut fam) = (HashSet::new(), HashSet::new());
    for p in pm.FindPackagesByUserSecurityIdWithPackageTypes(&HSTRING::new(), PackageTypes(0x3f)).map_err(|e| util::win_err(&e))? {
        if let Ok(id) = p.Id() {
            if let Ok(f) = id.FullName() {
                full.insert(f.to_string().to_lowercase());
            }
            if let Ok(f) = id.FamilyName() {
                fam.insert(f.to_string().to_lowercase());
            }
        }
    }
    Ok((full, fam))
}

/// Gói của mọi người dùng (cần quyền Admin) và family của gói "cài sẵn cho tài khoản mới".
fn all_packages() -> Result<(HashSet<String>, HashSet<String>), String> {
    use windows::Management::Deployment::{PackageManager, PackageTypes};
    let pm = PackageManager::new().map_err(|e| util::win_err(&e))?;
    let mut full = HashSet::new();
    for p in pm.FindPackagesWithPackageTypes(PackageTypes(0x3f)).map_err(|e| util::win_err(&e))? {
        if let Ok(f) = p.Id().and_then(|i| i.FullName()) {
            full.insert(f.to_string().to_lowercase());
        }
    }
    let mut prov = HashSet::new();
    if let Ok(v) = pm.FindProvisionedPackages() {
        for p in v {
            if let Ok(f) = p.Id().and_then(|i| i.FamilyName()) {
                prov.insert(f.to_string().to_lowercase());
            }
        }
    }
    Ok((full, prov))
}

/// Tài khoản còn dùng một gói (cần quyền Admin): đang cài cho họ và hồ sơ của họ còn trên máy. Gói chỉ nằm sẵn (staged)
/// thuộc về SYSTEM nên không tính.
fn package_users(full: &str) -> Result<Vec<String>, String> {
    use windows::core::HSTRING;
    use windows::Management::Deployment::{PackageInstallState, PackageManager};
    let read = || {
        let mut sids = Vec::new();
        for u in PackageManager::new()?.FindUsers(&HSTRING::from(full))? {
            if !matches!(u.InstallState()?, PackageInstallState::NotInstalled | PackageInstallState::Staged) {
                sids.push(u.UserSecurityId()?.to_string());
            }
        }
        Ok(sids)
    };
    let sids: Vec<String> = read().map_err(|e: windows::core::Error| util::win_err(&e))?;
    Ok(sids.iter().filter(|s| has_profile(s)).map(|s| util::sid_account(s)).collect())
}

/// Tài khoản người dùng (không phải SYSTEM / dịch vụ) còn hồ sơ trên máy. Không đọc được danh sách hồ sơ thì coi như còn.
fn has_profile(sid: &str) -> bool {
    if !sid.starts_with("S-1-5-21-") && !sid.starts_with("S-1-12-1-") {
        return false;
    }
    let list = RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE).open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList", KEY_READ);
    list.map_or(true, |k| !matches!(k.open_subkey_with_flags(sid, KEY_READ), Err(e) if e.kind() == std::io::ErrorKind::NotFound))
}

/// Loại dòng và lý do của một gói còn trên máy mà tài khoản này không cài. Chỉ gói không còn ai dùng mới gỡ được.
fn package_row(users: Result<Vec<String>, String>) -> (&'static str, String) {
    match users {
        Ok(u) if u.is_empty() => ("package", tr!("leftovers.reason.wa_no_user")),
        Ok(u) => ("info", tr!("leftovers.reason.wa_used_by", users = u.join(", "))),
        Err(e) => ("info", tr!("leftovers.reason.wa_unknown_users", e = e)),
    }
}

/// Thư mục cài đặt cũ của một app đã gỡ, nếu còn và không app đang cài nào ở trong đó. Thư mục chung (Documents,
/// AppData, Programs…) không bao giờ liệt kê.
fn old_install(id: &Ident, owners: &Owners) -> Option<Found> {
    let p = du::normalize_abs(&id.location)?;
    if !apps::local_dir(&p) || install_shared(&p) || owners.ids.iter().any(|o| o.has_path(&p)) {
        return None;
    }
    let base = Path::new(&p).file_name().map(|n| norm(&n.to_string_lossy())).unwrap_or_default();
    let shared = owners.owner(&p, &base, None).map(str::to_owned);
    Some(Found {
        kind: "folder",
        area: tr!("leftovers.area.old_install"),
        owner: id.name.clone(),
        reason: tr!("leftovers.reason.old_install"),
        // thư mục suy ra (hoặc không rõ): để người dùng quyết
        sure: shared.is_none() && id.guessed == Some(false),
        shared,
        path: p,
        ..Default::default()
    })
}

pub fn scan(stop: &AtomicBool) -> ScanOut {
    let t0 = Instant::now();
    let read = apps::list();
    note_seen(&read);
    let (list, incomplete, no_store) = (read.apps, !complete(&read.unread), store_unread(&read.unread));
    let cx = ctx(&list);
    let (owners, ents) = (&cx.owners, &cx.ents);
    let mut removed: Vec<Ident> = load(removed_path()).unwrap_or_default();
    // bản cũ ghi thư mục đúng như registry viết
    for i in &mut removed {
        let (location, from_file) = apps::clean_location(&i.location);
        i.location = location;
        i.guessed = if from_file { Some(true) } else { i.guessed };
    }
    let mut out = Vec::new();
    let mut buf = vec![0u64; du::BUF_U64];

    // 1. thư mục của app đã gỡ (không còn app nào đang cài nhận)
    // không đọc được danh sách app Store: app Store trong lịch sử có thể đang cài lại
    for id in removed.iter().filter(|i| !i.web && !(no_store && i.store())) {
        let k = keys(id);
        let mut found = Vec::new();
        find_for(id, None, &k, ents, owners, &mut buf, &mut found);
        found.retain(|f| f.shared.is_none()); // app đang cài khác cũng dùng: không tính là sót
        found.extend(old_install(id, owners));
        for mut f in found {
            f.removed_at = id.removed_at;
            f.reason = tr!("leftovers.reason.removed_on", reason = f.reason, date = date(id.removed_at));
            out.push(f);
        }
    }

    // 2. dữ liệu app Store mồ côi
    let mut wa_error = None;
    match my_packages() {
        Ok((mine_full, mine_fam)) => {
            let pk = format!("{}\\Packages", env("LOCALAPPDATA"));
            subdirs(&pk, &mut buf, false, |path, name| {
                let l = name.to_lowercase();
                // family: Name_PublisherId (13 ký tự) – bỏ thư mục khác
                if l.rsplit_once('_').is_some_and(|(_, p)| p.len() == 13) && !mine_fam.contains(&l) {
                    let owner = name.split('_').next().unwrap_or(&name).to_owned();
                    out.push(Found { path, kind: "folder", area: tr!("leftovers.area.store_data"), owner, reason: tr!("leftovers.reason.orphan_store_data"), sure: false, ..Default::default() });
                }
            });
            // 3. WindowsApps
            match all_packages() {
                Ok((all, prov)) => {
                    let wa = format!("{}\\WindowsApps", env("ProgramFiles"));
                    subdirs(&wa, &mut buf, false, |path, name| {
                        let l = name.to_lowercase();
                        if matches!(l.as_str(), "deleted" | "deletedalluserpackages") {
                            out.push(Found { path, kind: "info", area: "WindowsApps".into(), owner: "Windows".into(), reason: tr!("leftovers.reason.wa_deleted"), ..Default::default() });
                            return;
                        }
                        let Some(fam) = family_of(&l) else { return };
                        if mine_full.contains(&l) {
                            return;
                        }
                        let owner = name.split('_').next().unwrap_or(&name).to_owned();
                        let (kind, reason) = if all.contains(&l) {
                            package_row(package_users(&name))
                        } else if prov.contains(&fam) {
                            ("info", tr!("leftovers.reason.wa_provisioned"))
                        } else if mine_fam.contains(&fam) {
                            ("info", tr!("leftovers.reason.wa_old_version"))
                        } else {
                            ("info", tr!("leftovers.reason.wa_orphan"))
                        };
                        let package = (kind == "package").then(|| name.clone());
                        out.push(Found { path, package, kind, area: "WindowsApps".into(), owner, reason, ..Default::default() });
                    });
                }
                Err(e) => wa_error = Some(e),
            }
        }
        Err(e) => wa_error = Some(e),
    }

    protect(&mut out);
    dedup(&mut out);
    measure(&mut out, SCAN_BUDGET.saturating_sub(t0.elapsed()).max(Duration::from_secs(3)), stop);
    let now = chrono::Utc::now().timestamp_millis();
    // dữ liệu app Store mồ côi = thư mục trong %LOCALAPPDATA%\Packages (so theo đường dẫn, không theo nhãn đã dịch)
    let store_dir = format!("{}\\Packages\\", env("LOCALAPPDATA")).to_lowercase();
    for f in &mut out {
        if f.kind != "folder" {
            continue;
        }
        if f.path.to_lowercase().starts_with(&store_dir) {
            f.sure = f.newest > 0 && now - f.newest > OLD_MS;
        }
        // vẫn có tệp được ghi sau khi app chủ đã gỡ: còn chương trình khác dùng (bản portable, app cùng tên…)
        if f.removed_at > 0 && f.newest > f.removed_at + DAY_MS {
            f.sure = false;
            f.reason = tr!("leftovers.reason.changed_after", reason = f.reason, date = date(f.newest));
        }
        // đo chưa hết thì chưa biết tệp mới nhất; danh sách app thiếu thì chưa biết hết chủ
        if f.partial || incomplete {
            f.sure = false;
        }
    }
    untick(&mut out, foreign_profile().as_deref(), no_store);
    // bỏ mục rỗng (trừ gói / thông tin)
    out.retain(|f| f.kind != "folder" || f.bytes > 0 || f.files > 0);
    out.sort_by_key(|f| std::cmp::Reverse(f.bytes));
    ScanOut { items: out, took_ms: t0.elapsed().as_millis() as u64, removed_known: removed.len(), windowsapps_error: wa_error, incomplete }
}

// ---------------- xem lại ngay trước khi xoá ----------------

/// Một dòng người dùng đã chọn dọn, như trên màn hình.
#[derive(Deserialize, Clone, Debug)]
pub struct Pick {
    pub path: String,
    /// app của dòng này (`Found::owner`)
    #[serde(default)]
    pub owner: String,
    /// app khác cũng dùng mà dòng đó đã ghi rõ (`Found::shared`)
    #[serde(default)]
    pub shared: Option<String>,
}

/// Phần danh sách ứng dụng không đọc được ở lần tìm gần nhất người dùng đã xem.
static SHOWN_UNREAD: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Gọi sau khi đưa kết quả tìm lên màn hình (`related` / `scan`).
pub fn remember_shown() {
    *lock(&SHOWN_UNREAD) = apps::list().unread;
}

/// Danh sách trên màn hình có thể đã cũ (cài lại app trong lúc popup mở, trình gỡ chạy lâu): đọc lại danh sách ứng dụng
/// và trả lý do không được xoá của từng dòng (None = xoá được).
pub fn recheck(picks: &[Pick]) -> Vec<Option<String>> {
    let read = apps::list_with(true);
    let shown = lock(&SHOWN_UNREAD).clone();
    if read.unread.iter().any(|u| !shown.contains(u)) {
        return picks.iter().map(|_| Some(tr!("leftovers.err.list_incomplete"))).collect();
    }
    let owners = Owners::new(installed_idents(&read.apps));
    let store_dir = format!("{}\\Packages\\", env("LOCALAPPDATA")).to_lowercase();
    let mut mine = None;
    picks
        .iter()
        .map(|p| {
            // dữ liệu app Store: theo gói đang cài
            if let Some(rest) = p.path.to_lowercase().strip_prefix(&store_dir) {
                let fam = rest.split('\\').next().unwrap_or(rest);
                return match mine.get_or_insert_with(my_packages) {
                    Ok((_, fams)) => fams.contains(fam).then(|| tr!("leftovers.err.now_used", name = fam)),
                    Err(_) => Some(tr!("leftovers.err.list_incomplete")),
                };
            }
            used_now(p, &owners).map(|name| tr!("leftovers.err.now_used", name = name))
        })
        .collect()
}

/// App đang cài dùng thư mục này mà dòng người dùng xem không ghi.
fn used_now<'a>(p: &Pick, owners: &'a Owners) -> Option<&'a str> {
    let path = du::normalize_abs(&p.path)?;
    let f = Path::new(&path).file_name().map(|n| norm(&n.to_string_lossy())).unwrap_or_default();
    owners
        .ids
        .iter()
        // mục ẩn còn lại của chính app vừa gỡ
        .filter(|o| !(o.ident.id.is_empty() && o.ident.name == p.owner))
        .filter(|o| p.shared.as_deref() != Some(o.ident.name.as_str()))
        // dòng đã ghi "dùng chung" thì trùng TÊN với app nữa cũng không có gì mới; app cài ở trong thì luôn chặn
        .find(|o| o.has_path(&path) || (p.shared.is_none() && matches(&f, &o.keys)))
        .map(|o| o.ident.name.as_str())
}

fn date(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map(|t| t.format("%d/%m/%Y").to_string()).unwrap_or_else(|| "?".into())
}

/// Gỡ gói không còn tài khoản nào dùng (cho mọi tài khoản). Xem lại ngay trước khi gỡ: không nhận gói đang cài cho tài khoản
/// này hay tài khoản khác, và gói không xem được ai đang dùng.
pub fn remove_packages(names: &[String]) -> Vec<(String, Result<(), String>)> {
    use windows::core::HSTRING;
    use windows::Management::Deployment::{PackageManager, RemovalOptions};
    // không đọc được gói của tài khoản này thì không biết gói nào đang dùng: không gỡ gì
    let (mine, all) = match my_packages().and_then(|m| all_packages().map(|a| (m.0, a.0))) {
        Ok(v) => v,
        Err(e) => return names.iter().take(100).map(|n| (n.clone(), Err(e.clone()))).collect(),
    };
    names
        .iter()
        .take(100)
        .map(|n| {
            let l = n.to_lowercase();
            let r = if mine.contains(&l) {
                Err(tr!("leftovers.err.package_mine"))
            } else if !all.contains(&l) {
                Err(tr!("leftovers.err.package_gone"))
            } else if let ("info", why) = package_row(package_users(n)) {
                Err(why)
            } else {
                PackageManager::new()
                    .and_then(|pm| pm.RemovePackageWithOptionsAsync(&HSTRING::from(n.as_str()), RemovalOptions::RemoveForAllUsers))
                    .and_then(|op| op.join())
                    .map_err(|e| util::win_err(&e))
                    .and_then(|r| {
                        let code = r.ExtendedErrorCode().map(|h| h.0).unwrap_or(0);
                        if code < 0 { Err(r.ErrorText().map(|h| h.to_string()).unwrap_or_else(|_| tr!("errors.code", code = format!("{code:08X}")))) } else { Ok(()) }
                    })
            };
            util::log_line(&format!("[Còn sót] Gỡ gói {n} cho mọi tài khoản: {r:?}"));
            (n.clone(), r)
        })
        .collect()
}

/// Cho trợ lý AI: phần còn sót (đã quét).
pub fn ai_report(scan: &ScanOut) -> String {
    use std::fmt::Write;
    let mut s = format!("{} mục còn sót sau khi gỡ (đã nhớ {} app đã gỡ). Thư mục xoá được bằng khối `xoa`; gói WindowsApps người dùng gỡ trên trang Ứng dụng.\n", scan.items.len(), scan.removed_known);
    for f in &scan.items {
        let line = format!(
            "- [{}] {} · {} · {}{} · {} · {}{}\n",
            match f.kind { "package" => "gói", "info" => "chỉ báo", _ => "thư mục" },
            f.path,
            f.owner,
            if f.partial { "≥" } else { "" },
            du::sz(f.bytes),
            f.area,
            f.reason,
            if f.newest > 0 { format!(" · sửa lần cuối {}", date(f.newest)) } else { String::new() },
        );
        if s.len() + line.len() > 5800 {
            s.push_str("…\n");
            break;
        }
        let _ = write!(s, "{line}");
    }
    if scan.incomplete {
        s.push_str("(Không đọc được đủ danh sách ứng dụng đang cài: có thể có thư mục vẫn đang được dùng, không đề xuất xoá.)\n");
    }
    if let Some(e) = &scan.windowsapps_error {
        let _ = writeln!(s, "(Không xem được WindowsApps: {e})");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_in_use_are_report_only() {
        assert_eq!(package_row(Ok(vec![])).0, "package");
        let (kind, why) = package_row(Ok(vec!["Lan".into(), "Minh".into()]));
        assert!(kind == "info" && why.contains("Lan, Minh"), "{why}");
        assert_eq!(package_row(Err("x".into())).0, "info", "không xem được thì không cho gỡ");
        assert!(has_profile(&util::current_user_sid().unwrap()) || util::current_user_sid().unwrap() == "S-1-5-18");
        assert!(!has_profile("S-1-5-18") && !has_profile("S-1-5-21-1-2-3-4"), "SYSTEM, tài khoản đã xoá");
    }

    #[test]
    fn keys_and_matching() {
        let id = Ident { id: "ld".into(), name: "LDPlayer 14".into(), publisher: "XUANZHI INTERNATIONAL CO., LIMITED".into(), location: r"C:\LDPlayer\LDPlayer9".into(), icon: r"C:\LDPlayer\LDPlayer9\dnplayer.exe".into(), ..Default::default() };
        let k = keys(&id);
        assert!(matches("ldplayer9", &k) && matches("ldplayer", &k) && matches("dnplayer", &k));
        assert!(!matches("ldmultiplayer", &k) && !matches("player", &k));
        assert_eq!(k.publisher.as_deref(), Some("xuanzhi"));
        let vs = keys(&Ident { name: "Microsoft Visual Studio Code (User)".into(), publisher: "Microsoft Corporation".into(), icon: r"C:\x\Code.exe".into(), ..Default::default() });
        assert!(matches("code", &vs) && matches("visualstudiocode", &vs));
        assert!(!matches("visualstudio", &vs) && !matches("microsoft", &vs));
        assert_eq!(family_of("Microsoft.WindowsCalculator_11.2411.1.0_x64__8wekyb3d8bbwe").as_deref(), Some("Microsoft.WindowsCalculator_8wekyb3d8bbwe"));
    }

    /// Thư mục cài đặt khai là thư mục chung không bao giờ được tích (so chuỗi, đọc biến môi trường; chỉ tạo / xoá trong
    /// thư mục tạm).
    #[test]
    fn install_shared_blocks_common_folders() {
        let (la, prof, sys) = (env("LOCALAPPDATA"), env("USERPROFILE"), env("SystemRoot"));
        for p in [
            la.clone(),
            format!(r"{la}\Programs"),
            env("APPDATA"),
            format!(r"{prof}\AppData"),
            format!(r"{prof}\AppData\LocalLow"),
            format!(r"{prof}\Documents"),
            format!(r"{prof}\Desktop\"),
            format!(r"{prof}\OneDrive - Contoso"),
            // cách viết khác của cùng thư mục: `/`, `.` cuối, `..`
            la.replace('\\', "/"),
            format!(r"{la}\."),
            format!(r"{la}\Discord\.."),
            format!(r"{sys}\SysWOW64"),
            format!(r"{sys}\Installer"),
            r"C:\Program Files".into(),
            r"C:\Program Files\.".into(),
            // tên 8.3: có thì là Program Files, không có thì không đọc được đường dẫn thật -> vẫn là chung
            r"C:\PROGRA~1".into(),
            r"D:\Program Files".into(),
            r"D:\Program Files (x86)".into(),
            r"E:\Users\Public".into(),
            r"E:\Users\Someone".into(),
            r"E:\Users\Someone\AppData\Roaming".into(),
            r"E:\Windows\SysWOW64".into(),
            r"C:\ProgramData\Package Cache\{0A1B2C3D}".into(),
            r"D:\".into(),
            "D:".into(),
            r"relative\dir".into(),
            String::new(),
        ] {
            assert!(install_shared(&p), "phải là thư mục chung: {p}");
        }
        // thư mục riêng của một app (chỉ so chuỗi; đường dẫn thật xét riêng ở dưới)
        for p in [r"C:\Program Files\7-Zip".to_owned(), format!(r"{la}\Programs\Microsoft VS Code"), format!(r"{la}\Discord"), r"D:\Games\Steam".into()] {
            assert!(!shared_spelling(&p), "không phải thư mục chung: {p}");
        }
        // đường dẫn thật (chỉ trong thư mục tạm): `.` / `..` / `/` được giải; không có trên đĩa -> None (= coi là chung)
        let base = std::env::temp_dir().join(format!("fomeg-leftovers-{}", std::process::id()));
        let dir = base.join("Some App");
        std::fs::create_dir_all(&dir).unwrap();
        let d = dir.to_string_lossy().into_owned();
        let real = real_path(&d);
        assert!(real.as_deref().is_some_and(|r| r.ends_with(r"\Some App") && !r.starts_with(r"\\?\")), "{real:?}");
        assert_eq!(real_path(&format!(r"{d}\..\Some App\.")), real);
        assert_eq!(real_path(&d.replace('\\', "/")), real);
        assert_eq!(real_path(&format!(r"{d}\missing")), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Thư mục cài đặt chứa (hoặc trùng) thư mục cài của app khác thì không cho tích.
    #[test]
    fn install_folder_holding_another_app() {
        let id = |name: &str, location: &str| Ident { id: name.into(), name: name.into(), location: location.into(), ..Default::default() };
        let owners = Owners::new(vec![id("Steam", r"D:\Steam"), id("Game", "D:/Steam/steamapps/common/Game"), id("Twin", r"E:\Tools\Twin\")]);
        assert_eq!(installed_inside(&owners, r"D:\Steam", "Steam"), Some("Game"));
        assert_eq!(installed_inside(&owners, r"D:\Steam\steamapps\common\Game", "Game"), None);
        assert_eq!(installed_inside(&owners, r"E:\Tools\Twin", "Other"), Some("Twin"));
        assert_eq!(installed_inside(&owners, r"D:\Steamy", "Other"), None);
    }

    /// Chạy thật trên máy này (chỉ đọc): thư mục liên quan của vài app + phần còn sót.
    #[test]
    #[ignore]
    fn real_related_and_scan() {
        let list = apps::list().apps;
        for a in list.iter().filter(|a| a.kind == "win32").take(6) {
            let t = Instant::now();
            let r = related(&a.id, &AtomicBool::new(false)).unwrap();
            println!("== {} ({} ms)", a.name, t.elapsed().as_millis());
            for f in r {
                println!("   {} | {} | {} | sure={} shared={:?}", f.area, f.path, du::sz(f.bytes), f.sure, f.shared);
            }
        }
        let t = Instant::now();
        let s = scan(&AtomicBool::new(false));
        println!("== còn sót: {} mục, {} ms, lỗi WA: {:?}", s.items.len(), t.elapsed().as_millis(), s.windowsapps_error);
        for f in s.items.iter().take(15) {
            println!("   [{}] {} | {} | {} | {}", f.kind, f.area, f.path, du::sz(f.bytes), f.reason);
        }
    }
}

#[cfg(test)]
mod timing {
    use super::*;

    /// Lần đầu (đọc đầy đủ) so với lần sau (dùng cache) – chạy tay: cargo test --release --lib cache_timing -- --ignored --nocapture
    #[test]
    #[ignore]
    fn cache_timing() {
        let t = Instant::now();
        let n = apps::list().apps.len();
        println!("list lần 1: {n} app, {} ms", t.elapsed().as_millis());
        let t = Instant::now();
        let _ = apps::list();
        println!("list lần 2 (cache): {} µs", t.elapsed().as_micros());
        let ids: Vec<String> = apps::list().apps.iter().filter(|a| a.kind == "win32").take(5).map(|a| a.id.clone()).collect();
        for (i, id) in ids.iter().enumerate() {
            let t = Instant::now();
            let r = related(id, &AtomicBool::new(false)).unwrap();
            println!("related #{i}: {} mục, {} ms", r.len(), t.elapsed().as_millis());
        }
        let t = Instant::now();
        let _ = related(&ids[0], &AtomicBool::new(false)).unwrap();
        println!("related #0 lần 2 (đo đã nhớ): {} ms", t.elapsed().as_millis());
    }
}

#[cfg(test)]
mod rules {
    use super::*;

    const R: &str = r"C:\Users\A\AppData\Roaming";

    fn app(id: &str, name: &str, publisher: &str, location: &str) -> Ident {
        Ident { id: id.into(), name: name.into(), publisher: publisher.into(), location: location.into(), guessed: Some(false), ..Default::default() }
    }

    /// (đường dẫn, tích sẵn, app khác cũng dùng)
    fn find(id: &Ident, except: Option<&str>, installed: &[Ident], folders: &[(&'static str, &str)]) -> Vec<(String, bool, Option<String>)> {
        let ents: Vec<Entry> = folders.iter().map(|(area, p)| Entry { area, path: p.to_string(), norm: norm(p.rsplit('\\').next().unwrap()) }).collect();
        let (mut out, mut buf) = (Vec::new(), vec![0u64; du::BUF_U64]);
        find_for(id, except, &keys(id), &ents, &Owners::new(installed.to_vec()), &mut buf, &mut out);
        out.into_iter().map(|f| (f.path, f.sure, f.shared)).collect()
    }

    #[test]
    fn installed_apps_keep_their_folders() {
        let dir = format!(r"{R}\discord");
        let e = [("AppData\\Roaming", dir.as_str())];
        let a = app("w|u|Discord", "Discord", "Discord Inc.", r"C:\Users\A\AppData\Local\Discord");
        // đã gỡ thật, không còn ai
        assert_eq!(find(&a, None, &[], &e), [(dir.clone(), true, None)]);
        // cài lại: app trong lịch sử trùng tên với app đang cài -> app đang cài là chủ
        assert_eq!(find(&a, None, std::slice::from_ref(&a), &e), [(dir.clone(), false, Some("Discord".into()))]);
        // chính app đang gỡ thì không tính là chủ khác…
        assert_eq!(find(&a, Some(&a.id), std::slice::from_ref(&a), &e), [(dir.clone(), true, None)]);
        // …nhưng app khác cùng tên thì có
        let b = app("w|m64|Discord", "Discord", "Someone Else", r"D:\Other\Discord");
        assert_eq!(find(&a, Some(&a.id), &[a.clone(), b], &e), [(dir, false, Some("Discord".into()))]);
    }

    #[test]
    fn only_exact_names_in_appdata_are_ticked() {
        let a = app("w|m64|LD", "LDPlayer 9", "XUANZHI", r"C:\LDPlayer\LDPlayer9");
        let (exact, near, program) = (format!(r"{R}\LDPlayer9"), format!(r"{R}\LDPlayer12"), r"C:\Program Files\LDPlayer9".to_owned());
        let r = find(&a, None, &[], &[("AppData\\Roaming", &exact), ("AppData\\Roaming", &near), ("Program Files", &program)]);
        assert_eq!(r, [(exact, true, None), (near, false, None), (program, false, None)]);
    }

    #[test]
    fn store_and_web_apps() {
        let s = app("s|Spotify.Spotify_1.2.3.0_x64__zpdnekdrzrea0", "Spotify", "Spotify AB", r"C:\Program Files\WindowsApps\Spotify.Spotify_1.2.3.0_x64__zpdnekdrzrea0");
        let (mine, other) = (format!(r"{R}\Spotify"), r"C:\Program Files\Spotify".to_owned());
        assert_eq!(find(&s, None, &[], &[("AppData\\Roaming", &mine), ("Program Files", &other)]), [(mine.clone(), true, None)]);
        // lịch sử của bản cũ: không có id, nhận ra qua thư mục cài
        let old = Ident { id: String::new(), ..s.clone() };
        assert!(old.store() && old.family() == s.family() && s.family().as_deref() == Some("spotify.spotify_zpdnekdrzrea0"));
        // trang web cài qua trình duyệt: không tìm theo tên, không nhận thư mục của ai
        let web = Ident::of(&App { id: "w|u|x".into(), name: "Spotify".into(), location: r"C:\Program Files\Google\Chrome\Application".into(), command: r#""C:\x\chrome.exe" --profile-directory=Default --uninstall-app-id=abc"#.into(), ..Default::default() });
        assert!(web.web && web.location.is_empty());
        assert!(find(&web, None, &[], &[("AppData\\Roaming", &mine)]).is_empty());
        assert_eq!(find(&s, None, &[web], &[("AppData\\Roaming", &mine)]), [(mine, true, None)]);
    }

    #[test]
    fn publisher_folder_needs_no_other_app() {
        let a = app("w|m64|A", "First Tool", "Contoso Ltd", r"C:\Program Files\First");
        let b = app("w|m64|B", "Second Tool", "Contoso Ltd", r"C:\Program Files\Second");
        let dir = format!(r"{R}\Contoso");
        let e = [("AppData\\Roaming", dir.as_str())];
        assert_eq!(find(&a, None, &[], &e), [(dir.clone(), false, None)]);
        assert_eq!(find(&a, Some(&a.id), std::slice::from_ref(&a), &e), [(dir.clone(), false, None)]);
        // còn app khác của họ: không lấy cả thư mục (chỉ xem từng thư mục con)
        assert!(find(&a, None, std::slice::from_ref(&b), &e).is_empty());
        assert!(find(&a, Some(&a.id), &[a.clone(), b], &e).is_empty());
    }

    #[test]
    fn services_and_unnamed_entries_own_only_their_folder() {
        let svc = Ident { name: "dịch vụ Foo".into(), location: r"D:\Tools\Foo\bin".into(), place: true, ..Default::default() };
        let a = app("w|m64|A", "Foo", "", r"D:\Tools\Foo");
        let o = Owners::new(vec![svc.clone()]);
        // không nhận gì theo tên
        assert_eq!(o.owner(&format!(r"{R}\bin"), "bin", None), None);
        assert_eq!(o.owner(r"D:\Tools\Foo", "foo", None), Some("dịch vụ Foo"));
        // đang xem app: dịch vụ của chính nó không biến thư mục cài thành "dùng chung"; lúc xoá thì dịch vụ còn đó sẽ chặn
        assert_eq!(o.owner(r"D:\Tools\Foo", "foo", Some(&a.id)), None);
        assert_eq!(installed_inside(&o, r"D:\Tools\Foo", &a.id), None);
        let pick = Pick { path: r"D:\Tools\Foo".into(), owner: "Foo".into(), shared: None };
        assert_eq!(used_now(&pick, &o), Some("dịch vụ Foo"));
        for i in service_dirs() {
            assert!(i.place && !shared_spelling(&i.location) && Path::new(&i.location).is_dir(), "{}", i.location);
        }
    }

    #[test]
    fn rows_without_enough_proof_are_not_ticked() {
        let row = |path: &str, by_name, hidden| Found { path: path.into(), kind: "folder", sure: true, reason: "x".into(), by_name, hidden, ..Default::default() };
        let ticked = |theirs: Option<&str>, no_store| {
            let mut v = vec![row(r"C:\Users\Boss\AppData\Roaming\Foo", true, false), row(r"D:\Foo", false, false), row(r"D:\Bar", false, true)];
            untick(&mut v, theirs, no_store);
            assert!(v[2].reason.len() > 1, "nói rõ có phần không đọc được");
            v.iter().map(|f| f.sure).collect::<Vec<_>>()
        };
        assert_eq!(ticked(None, false), [true, true, false]);
        assert_eq!(ticked(Some(r"C:\Users\Boss"), false), [false, true, false]);
        assert_eq!(ticked(None, true), [false, true, false]);
    }

    #[test]
    fn removal_date_is_kept() {
        let mut h = Vec::new();
        let a = app("w|m64|A", "Tool A", "Contoso", "");
        add_removed(&mut h, vec![a.clone()], 100);
        add_removed(&mut h, vec![a.clone()], 900);
        assert_eq!(h.iter().map(|i| i.removed_at).collect::<Vec<_>>(), [100], "lần đọc danh sách sau đó không đổi ngày gỡ");
        add_removed(&mut h, vec![Ident { id: "w|m64|B".into(), ..a }], 900);
        assert_eq!(h.iter().map(|i| i.removed_at).collect::<Vec<_>>(), [900], "bản khác cùng tên");
    }

    #[test]
    fn history_of_removed_apps() {
        let seen = |v: &[&Ident]| v.iter().map(|i| (i.id.clone(), (*i).clone())).collect::<Seen>();
        let names = |h: &Option<Vec<Ident>>| h.iter().flatten().map(|i| i.name.clone()).collect::<Vec<_>>();
        let a = app("w|m64|A", "Tool A", "Contoso", "");
        let py = app("w|u|{1}", "Python 3.11.2 (64-bit)", "Python Software Foundation", "");
        let py2 = app("w|u|{2}", "Python 3.12.1 (64-bit)", "Python Software Foundation", "");
        let st = app("s|Foo.Bar_1.0.0.0_x64__8wekyb3d8bbwe", "Bar", "Foo", "");
        let st2 = app("s|Foo.Bar_2.0.0.0_x64__8wekyb3d8bbwe", "Bar (new)", "Foo", "");
        let web = Ident { web: true, ..app("w|u|web", "Some Site", "", "") };

        // cập nhật (khoá đổi theo phiên bản, đổi tên app Store), app web biến mất: không phải gỡ
        let (now, h) = update_history(seen(&[&a, &py, &st, &web]), vec![], vec![a.clone(), py2.clone(), st2.clone()], &[], 5);
        assert!(h.is_none() && now.len() == 3);
        // gỡ thật
        let (now, h) = update_history(now, vec![], vec![a.clone(), st2.clone()], &[], 7);
        assert_eq!(names(&h), [py2.name.as_str()]);
        assert_eq!(h.as_ref().unwrap()[0].removed_at, 7);
        assert_eq!(now.len(), 2);
        // không đọc được kho Store: app Store vẫn được nhớ, chưa tính là gỡ
        let (now, none) = update_history(now, vec![], vec![a.clone()], &["s|".into()], 8);
        assert!(none.is_none() && now.contains_key(&st2.id));
        // không đọc được một khoá Uninstall
        let (now, none) = update_history(now, vec![], vec![st2.clone()], &["w|m64|".into()], 9);
        assert!(none.is_none() && now.contains_key(&a.id));
        // đọc lại được mà vẫn không có -> gỡ; app đã cài lại (tên hoặc family) rời lịch sử
        let (_, h) = update_history(now, vec![py.clone(), st.clone()], vec![py.clone(), st2], &[], 10);
        assert_eq!(names(&h), [a.name]);
        // tệp đã nhớ của bản cũ: id chỉ nằm ở khoá
        let (_, h) = update_history(HashMap::from([(py.id.clone(), Ident { id: String::new(), ..py.clone() })]), vec![], vec![], &[], 11);
        assert_eq!(h.unwrap()[0].id, py.id);
    }

    #[test]
    fn recheck_before_deleting() {
        let pick = |path: &str, owner: &str, shared: Option<&str>| Pick { path: path.into(), owner: owner.into(), shared: shared.map(str::to_owned) };
        let dir = format!(r"{R}\discord");
        let a = app("w|u|Discord", "Discord", "Discord Inc.", r"D:\Discord");
        let none = Owners::new(vec![]);
        assert_eq!(used_now(&pick(&dir, "Discord", None), &none), None);
        // vừa cài lại
        let live = Owners::new(vec![a.clone()]);
        assert_eq!(used_now(&pick(&dir, "Discord", None), &live), Some("Discord"));
        assert_eq!(used_now(&pick(r"D:\Discord", "Discord", None), &live), Some("Discord"));
        // mục ẩn còn lại của chính app vừa gỡ
        let hidden = Owners::new(vec![Ident { id: String::new(), ..a.clone() }]);
        assert_eq!(used_now(&pick(&dir, "Discord", None), &hidden), None);
        // dòng đã ghi rõ dùng chung với app này; app khác cài bên trong thì vẫn chặn
        let other = app("w|m64|P", "Discord PTB", "Discord Inc.", r"D:\Discord\ptb");
        assert_eq!(used_now(&pick(&dir, "X", Some("Discord")), &live), None);
        assert_eq!(used_now(&pick(r"D:\Discord", "X", Some("Discord")), &Owners::new(vec![a, other])), Some("Discord PTB"));
    }

    #[test]
    fn dedup_keeps_report_only_rows() {
        let row = |path: &str, kind: &'static str, sure: bool| Found { path: path.into(), kind, sure, ..Default::default() };
        let mut v = vec![row(r"C:\a\B", "folder", true), row(r"C:\A\b", "info", false), row(r"C:\x", "folder", true), row(r"C:\x\in", "info", false), row(r"C:\y", "folder", false), row(r"C:\Y", "folder", true), row(r"C:\y\sub", "folder", true)];
        dedup(&mut v);
        let r: Vec<_> = v.iter().map(|f| (f.path.as_str(), f.kind, f.sure)).collect();
        assert_eq!(r, [(r"C:\A\b", "info", false), (r"C:\x", "folder", false), (r"C:\x\in", "info", false), (r"C:\Y", "folder", true)]);
    }

    /// Thư mục cài khai là thư mục chung không biến cả thư mục đó thành của app.
    #[test]
    fn wide_install_folder_owns_nothing_inside() {
        let la = env("LOCALAPPDATA");
        let o = Owners::new(vec![app("w|u|W", "Wide", "", &la), app("w|u|N", "Narrow", "", &format!(r"{la}\Narrow"))]);
        assert_eq!(o.owner(&format!(r"{la}\Foo"), "foo", None), None);
        assert_eq!(o.owner(&format!(r"{la}\Narrow\data"), "data", None), Some("Narrow"));
    }

    #[test]
    fn windows_owner_is_recognised() {
        assert!(windows_owned(&format!(r"{}\System32", env("SystemRoot"))));
        assert!(!windows_owned(&std::env::temp_dir().to_string_lossy()));
    }
}
