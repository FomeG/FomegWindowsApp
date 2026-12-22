// Biến môi trường của Windows (Hệ thống → Biến môi trường), như hộp thoại "Environment Variables" của Windows:
//
// - Đọc thẳng registry (~1 ms): người dùng = HKCU\Environment, hệ thống = HKLM\…\Session Manager\Environment.
//   Giữ nguyên kiểu REG_SZ / REG_EXPAND_SZ và giá trị CHƯA mở rộng (%USERPROFILE%\…); bản mở rộng chỉ để hiển thị.
// - Biến dạng danh sách (Path, PSModulePath, PATHEXT…) được tách từng mục: mục là đường dẫn thì kiểm tra còn tồn tại
//   không (GetFileAttributesW, một lần gọi; đường dẫn mạng, ổ mạng không đụng tới để không treo; ổ chưa kết nối KHÔNG tính là đã
//   xoá), trùng trong cùng biến, hay đã có ở biến cùng tên của hệ thống (Path hiệu lực = hệ thống rồi người dùng, nên mục đó ở người dùng là thừa).
// - Ghi: kiểm tra tên / độ dài, không cho xoá biến Windows cần (Path, ComSpec, windir…) và không cho để trống Path;
//   giá trị cũ vào lịch sử (`env_history.dat`, mã hoá DPAPI, 100 lần gần nhất) TRƯỚC khi ghi registry, để hoàn tác; rồi báo Windows
//   (WM_SETTINGCHANGE "Environment") để Explorer và các chương trình mở SAU đó thấy giá trị mới (chương trình đang chạy thì không).
// - Chỉ ghi khi giá trị trong registry vẫn là giá trị người dùng đang nhìn thấy (`base`): trình cài đặt có thể vừa thêm mục
//   vào Path. Đã khác -> không ghi, trả về giá trị hiện tại (Outcome::conflict) để giao diện gộp hoặc hỏi lại.
// - Không đọc được (khác với "không có") -> dừng, không ghi.
// - Giao diện che biến có tên hoặc nội dung giống bí mật (core/secrets.rs). Với trợ lý AI (`ai_report`) thì ngược lại: chỉ gửi giá
//   trị chắc chắn vô hại (đường dẫn, số, vài biến quen), còn lại che.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use winreg::enums::{RegType, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE};
use winreg::{RegKey, RegValue};

use super::secrets;
use super::util::{self, lock, reg_absent, reg_err};
use crate::tr;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetFileAttributesW(name: *const u16) -> u32;
    fn GetLastError() -> u32;
    fn SetThreadErrorMode(mode: u32, old: *mut u32) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn SendMessageTimeoutW(hwnd: isize, msg: u32, wparam: usize, lparam: isize, flags: u32, timeout: u32, result: *mut usize) -> isize;
}

const USER_KEY: &str = "Environment";
const SYSTEM_KEY: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
/// giới hạn của Windows cho một biến (ký tự UTF-16, không tính NUL)
pub const MAX_VALUE: usize = 32_766;
const MAX_NAME: usize = 255;
const HISTORY_MAX: usize = 100;

/// Biến dạng danh sách dù giá trị chỉ có một mục.
const LIST_NAMES: &[&str] = &["PATH", "PSMODULEPATH", "PATHEXT", "CLASSPATH", "PYTHONPATH", "INCLUDE", "LIB", "LIBPATH", "NODE_PATH"];
/// Windows và nhiều chương trình cần: không cho xoá (vẫn sửa được).
const PROTECTED: &[&str] = &[
    "PATH", "PATHEXT", "COMSPEC", "WINDIR", "SYSTEMROOT", "OS", "PSMODULEPATH", "TEMP", "TMP", "USERNAME", "DRIVERDATA",
    "NUMBER_OF_PROCESSORS", "PROCESSOR_ARCHITECTURE", "PROCESSOR_IDENTIFIER", "PROCESSOR_LEVEL", "PROCESSOR_REVISION",
];
/// Biến quen có giá trị vô hại dù không phải đường dẫn hay số: trợ lý AI được xem.
const PLAIN: &[&str] = &["OS", "PATHEXT", "LANG", "LANGUAGE", "TZ", "TERM", "PROMPT", "NODE_ENV", "NUMBER_OF_PROCESSORS", "POWERSHELL_DISTRIBUTION_CHANNEL", "GOMEMLIMIT", "PYTHONIOENCODING"];
/// %TÊN% do Windows đặt cho mỗi phiên (không nằm trong registry của biến môi trường), mở rộng ra cũng vô hại.
const SESSION: &[&str] = &[
    "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "USERPROFILE", "USERNAME", "USERDOMAIN", "COMPUTERNAME", "HOMEDRIVE", "HOMEPATH", "PUBLIC", "ALLUSERSPROFILE", "APPDATA", "LOCALAPPDATA",
    "PROGRAMDATA", "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMW6432", "COMMONPROGRAMFILES", "COMMONPROGRAMFILES(X86)", "COMMONPROGRAMW6432",
];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Val {
    pub value: String,
    /// REG_EXPAND_SZ: %BIẾN% được mở rộng khi dùng
    pub expand: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct Entry {
    pub raw: String,
    pub expanded: String,
    /// None = không kiểm tra được, xem `note`; không có `note` = không phải đường dẫn (vd. ".EXE" của PATHEXT)
    pub exists: Option<bool>,
    /// net = ổ mạng / đường dẫn mạng · drive = ổ chưa kết nối hoặc chưa sẵn sàng · literal = có %TÊN% nhưng biến kiểu REG_SZ nên Windows
    /// để nguyên chữ đó
    pub note: Option<&'static str>,
    /// trùng một mục đứng trước trong cùng biến
    pub dup: bool,
    /// đã có trong biến cùng tên của hệ thống (chỉ đánh dấu ở biến người dùng)
    pub other: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct Var {
    pub name: String,
    pub scope: &'static str,
    pub value: String,
    pub expand: bool,
    pub expanded: String,
    pub list: bool,
    pub entries: Vec<Entry>,
    pub secret: bool,
    pub protected: bool,
    /// số mục có vấn đề (không tồn tại + trùng + thừa + %TÊN% không được thay)
    pub issues: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Change {
    pub id: u64,
    /// ms Unix
    pub at: i64,
    pub scope: String,
    pub name: String,
    pub old: Option<Val>,
    pub new: Option<Val>,
    /// lần này là hoàn tác của thay đổi `undo_of`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_of: Option<u64>,
}

/// Kết quả đặt / xoá / hoàn tác. Cả hai None = giá trị vốn đã như vậy.
#[derive(Serialize, Default, Debug)]
pub struct Outcome {
    pub change: Option<Change>,
    /// chưa ghi gì: giá trị trong Windows đã khác với giá trị giao diện đang giữ
    pub conflict: Option<Conflict>,
}
#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// giá trị đang có (None = biến không còn)
    pub current: Option<Val>,
}

/// Phần không đọc được (đã dịch); None = đọc được.
#[derive(Serialize, Default)]
pub struct ReadErrors {
    pub user: Option<String>,
    pub system: Option<String>,
    pub history: Option<String>,
}

#[derive(Serialize)]
pub struct ListOut {
    pub errors: ReadErrors,
    pub vars: Vec<Var>,
    /// ghi được biến hệ thống (đang chạy Admin)
    pub can_system: bool,
    pub took_ms: u64,
    pub history: Vec<Change>,
}

fn hive(scope: &str) -> Result<(RegKey, &'static str), String> {
    match scope {
        "user" => Ok((RegKey::predef(HKEY_CURRENT_USER), USER_KEY)),
        "system" => Ok((RegKey::predef(HKEY_LOCAL_MACHINE), SYSTEM_KEY)),
        _ => Err(tr!("env.err.scope")),
    }
}

fn decode(v: &RegValue) -> Option<Val> {
    let expand = match v.vtype {
        RegType::REG_SZ => false,
        RegType::REG_EXPAND_SZ => true,
        _ => return None,
    };
    let b: &[u8] = &v.bytes;
    let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    Some(Val { value: String::from_utf16_lossy(&units[..end]), expand })
}

/// Khoá chứa biến của một phạm vi. None = chưa có (tài khoản chưa có biến nào); khoá hệ thống thì luôn phải có.
fn open(scope: &str) -> Result<Option<RegKey>, String> {
    let (root, sub) = hive(scope)?;
    match root.open_subkey_with_flags(sub, KEY_READ) {
        Ok(k) => Ok(Some(k)),
        Err(e) if scope == "user" && reg_absent(&e) => Ok(None),
        Err(e) => Err(tr!("env.err.unreadable", error = e.to_string())),
    }
}

/// Các biến của một phạm vi theo thứ tự registry.
fn read_scope(scope: &str) -> Result<Vec<(String, Val)>, String> {
    let Some(k) = open(scope)? else { return Ok(Vec::new()) };
    Ok(super::util::reg_values(&k).into_iter().filter(|(n, _)| !n.is_empty()).filter_map(|(n, v)| decode(&v).map(|x| (n, x))).collect())
}

/// Ok(None) chỉ khi chắc chắn không có biến này.
fn read_one(scope: &str, name: &str) -> Result<Option<Val>, String> {
    let Some(k) = open(scope)? else { return Ok(None) };
    match k.get_raw_value(name) {
        Ok(v) => decode(&v).map(Some).ok_or_else(|| tr!("env.err.other_type", name = name)),
        Err(e) if reg_absent(&e) => Ok(None),
        Err(e) => Err(tr!("env.err.unreadable", error = e.to_string())),
    }
}

/// %TÊN% -> giá trị trong `map` (tên viết hoa); không có thì giữ nguyên như Windows. Kết quả vượt quá độ dài một biến có thể
/// có thì cũng giữ nguyên phần đó: vài biến lồng nhau không phình thành hàng GB.
const MAX_EXPANDED: usize = 64 * 1024;

fn expand(s: &str, map: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(a) = rest.find('%') {
        out.push_str(&rest[..a]);
        let after = &rest[a + 1..];
        match after.find('%') {
            Some(b) if b > 0 => {
                let name = &after[..b];
                match map.get(&name.to_uppercase()).filter(|v| out.len() + v.len() <= MAX_EXPANDED) {
                    Some(v) => out.push_str(v),
                    None => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[b + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Bảng để mở rộng: môi trường Windows dựng cho phiên mới, rồi biến hệ thống, rồi biến người dùng.
fn expand_map(user: &[(String, Val)], system: &[(String, Val)]) -> HashMap<String, String> {
    let mut map = util::session_env()
        .unwrap_or_else(|| std::env::vars_os().map(|(k, v)| (k.to_string_lossy().to_uppercase(), v.to_string_lossy().into_owned())).collect());
    for (n, v) in system.iter().chain(user) {
        let e = if v.expand { expand(&v.value, &map) } else { v.value.clone() };
        map.insert(n.to_uppercase(), e);
    }
    map
}

fn looks_path(s: &str) -> bool {
    let b = s.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')) || s.starts_with(r"\\") || (b.len() == 2 && b[1] == b':')
}

fn is_list(name: &str, value: &str) -> bool {
    let up = name.to_uppercase();
    LIST_NAMES.contains(&up.as_str()) || (value.contains(';') && value.split(';').filter(|x| !x.trim().is_empty()).all(|x| looks_path(x.trim()) || x.trim().starts_with('%')))
}

fn is_secret(name: &str, value: &str) -> bool {
    secrets::secret_name(name) || secrets::secret_value(value)
}

/// Một mục / giá trị chắc chắn vô hại: đường dẫn, số hoặc phiên bản, bật / tắt.
fn plain_text(s: &str) -> bool {
    let s = s.trim();
    let path = looks_path(s) || (s.starts_with('%') && s.len() > 2 && s[1..].find('%').is_some_and(|i| i > 0 && (s[i + 2..].is_empty() || s[i + 2..].starts_with(['\\', '/']))));
    let number = !s.is_empty() && s.len() <= 20 && s.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '_' | ','));
    path || number || s.is_empty() || ["true", "false", "yes", "no", "on", "off"].contains(&s.to_lowercase().as_str())
}

/// Trợ lý AI được xem giá trị của biến này.
fn shareable(v: &Var) -> bool {
    let up = v.name.to_uppercase();
    !v.secret && (v.list || PLAIN.contains(&up.as_str()) || up.starts_with("PROCESSOR_") || up.starts_with("LC_") || plain_text(&v.value))
}

pub fn is_protected(name: &str) -> bool {
    PROTECTED.contains(&name.to_uppercase().as_str())
}

/// Khoá so sánh mục danh sách: bản mở rộng, không phân biệt hoa thường, bỏ "\" cuối.
fn entry_key(expanded: &str) -> String {
    expanded.trim().trim_end_matches(['\\', '/']).to_lowercase()
}

/// Ổ mạng tài khoản này đặt kết nối lại mỗi lần đăng nhập. App mở bằng quyền Admin không thấy chữ cái của chúng.
fn saved_network_letters() -> HashSet<char> {
    util::saved_network_drives().into_iter().map(|(c, _)| c).collect()
}

/// Kiểm một mục: (còn tồn tại, vì sao không kiểm được). Chỉ nói "không còn" khi Windows trả lời đúng là không thấy.
fn exists(path: &str, saved: &HashSet<char>) -> (Option<bool>, Option<&'static str>) {
    if !looks_path(path) {
        return (None, None);
    }
    let letter = path.chars().next().unwrap_or_default().to_ascii_uppercase();
    match (path.starts_with(r"\\"), util::drive_is_network(letter)) {
        (true, _) | (_, Some(true)) => return (None, Some("net")),
        (_, None) => return (None, Some(if saved.contains(&letter) { "net" } else { "drive" })),
        _ => {}
    }
    let w: Vec<u16> = path.encode_utf16().chain([0]).collect();
    if unsafe { GetFileAttributesW(w.as_ptr()) } != u32::MAX {
        return (Some(true), None);
    }
    match unsafe { GetLastError() } {
        // không thấy tệp / thư mục cha, tên không hợp lệ
        2 | 3 | 123 | 161 => (Some(false), None),
        // có đó nhưng không cho xem / đang bị giữ
        5 | 32 => (Some(true), None),
        _ => (None, Some("drive")),
    }
}

/// `expands`: biến kiểu REG_EXPAND_SZ, Windows thay %TÊN% khi dùng.
fn entries(value: &str, expands: bool, map: &HashMap<String, String>, other: Option<&HashSet<String>>, saved: &HashSet<char>) -> Vec<Entry> {
    let mut seen = HashSet::new();
    value
        .split(';')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|raw| {
            let mut expanded = expand(raw, map);
            let literal = !expands && expanded != raw;
            if literal {
                expanded = raw.to_string();
            }
            let (exists, note) = if literal { (None, Some("literal")) } else { exists(&expanded, saved) };
            let key = entry_key(&expanded);
            Entry { exists, note, dup: !seen.insert(key.clone()), other: other.is_some_and(|o| o.contains(&key)), raw: raw.to_string(), expanded }
        })
        .collect()
}

/// Kiểm các mục người dùng vừa gõ, chưa lưu (khi lưu, giá trị có %TÊN% luôn thành REG_EXPAND_SZ).
pub fn check(raws: &[String]) -> Vec<Entry> {
    let map = expand_map(&read_scope("user").unwrap_or_default(), &read_scope("system").unwrap_or_default());
    let saved = saved_network_letters();
    raws.iter().flat_map(|r| entries(r, true, &map, None, &saved)).collect()
}

fn build(scope: &'static str, name: String, v: Val, map: &HashMap<String, String>, sys_lists: &HashMap<String, HashSet<String>>, saved: &HashSet<char>) -> Var {
    let expanded = if v.expand { expand(&v.value, map) } else { v.value.clone() };
    let list = is_list(&name, &v.value);
    let up = name.to_uppercase();
    // PATHEXT: mục không phải đường dẫn; trùng với hệ thống chỉ tính cho biến danh sách đường dẫn
    let other = if scope == "user" { sys_lists.get(&up) } else { None };
    let entries = if list { entries(&v.value, v.expand, map, other, saved) } else { Vec::new() };
    let issues = entries.iter().filter(|e| e.exists == Some(false) || e.dup || e.other || e.note == Some("literal")).count() as u32;
    Var { secret: is_secret(&name, &v.value), protected: is_protected(&name), scope, value: v.value, expand: v.expand, expanded, list, entries, issues, name }
}

/// Mọi biến người dùng + hệ thống, đã phân tích.
pub fn list() -> ListOut {
    let t0 = Instant::now();
    unsafe {
        SetThreadErrorMode(1, std::ptr::null_mut()); // ổ rời chưa có đĩa: không hiện hộp thoại lỗi
    }
    let mut errors = ReadErrors::default();
    let user = read_scope("user").unwrap_or_else(|e| { errors.user = Some(e); Vec::new() });
    let system = read_scope("system").unwrap_or_else(|e| { errors.system = Some(e); Vec::new() });
    let history = history().unwrap_or_else(|e| { errors.history = Some(e); Vec::new() });
    let map = expand_map(&user, &system);
    let sys_lists: HashMap<String, HashSet<String>> = system
        .iter()
        .filter(|(n, v)| is_list(n, &v.value))
        .map(|(n, v)| {
            let e = if v.expand { expand(&v.value, &map) } else { v.value.clone() };
            (n.to_uppercase(), e.split(';').filter(|x| !x.trim().is_empty()).map(entry_key).collect())
        })
        .collect();
    let saved = saved_network_letters();
    let mut vars: Vec<Var> = user.into_iter().map(|(n, v)| build("user", n, v, &map, &sys_lists, &saved)).collect();
    vars.extend(system.into_iter().map(|(n, v)| build("system", n, v, &map, &sys_lists, &saved)));
    ListOut { vars, can_system: crate::is_elevated(), took_ms: t0.elapsed().as_millis() as u64, history, errors }
}

// ---------------- ghi ----------------

/// Lịch sử giữ cả giá trị cũ của biến bí mật nên được mã hoá DPAPI. `.json` = bản cũ của app, ghi chữ thường.
const HISTORY: &str = "env_history.dat";
const OLD_HISTORY: &str = "env_history.json";

fn history_dir() -> Result<PathBuf, String> {
    util::data_dir().ok_or_else(|| tr!("env.err.history", error = "LOCALAPPDATA"))
}

fn history() -> Result<Vec<Change>, String> {
    read_history(&history_dir()?).map_err(|e| tr!("env.err.history", error = e.to_string()))
}

fn save_history(h: &[Change]) -> Result<(), String> {
    write_history(&history_dir()?, h).map_err(|e| tr!("env.err.history", error = e))
}

fn read_history(dir: &Path) -> std::io::Result<Vec<Change>> {
    let p = dir.join(HISTORY);
    let mut b = match std::fs::read(&p) {
        Ok(b) => b,
        Err(e) if util::absent(&e) => return util::read_json(&dir.join(OLD_HISTORY)),
        Err(e) => return Err(e),
    };
    if let Some(h) = util::dpapi(&mut b, false).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
        return Ok(h);
    }
    // hỏng, hoặc của tài khoản khác: không giải mã được nữa. Giữ lại bản .bad và bắt đầu lịch sử mới, đừng chặn việc sửa biến.
    util::log_line(&format!("Không giải mã được lịch sử biến môi trường, giữ lại bản .bad: {}", p.display()));
    super::user_rights::rename(&p, dir.join("env_history.dat.bad"))?;
    Ok(Vec::new())
}

fn write_history(dir: &Path, h: &[Change]) -> Result<(), String> {
    let mut plain = serde_json::to_vec(h).map_err(|e| e.to_string())?;
    let blob = util::dpapi(&mut plain, true);
    plain.fill(0);
    util::write_atomic(&dir.join(HISTORY), &blob.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    remove_all(dir, &[OLD_HISTORY]).map_err(|e| e.to_string())
}

fn remove_all(dir: &Path, names: &[&str]) -> std::io::Result<()> {
    for n in names {
        match super::user_rights::remove_file(dir.join(n)) {
            Err(e) if !util::absent(&e) => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// Lúc mở app: mã hoá lịch sử do bản cũ ghi. Không được thì thôi, lần ghi sau làm lại.
pub fn encrypt_old_history() {
    let _g = lock(&WRITE_LOCK);
    let Ok(dir) = history_dir() else { return };
    if dir.join(OLD_HISTORY).is_file() {
        if let Err(e) = read_history(&dir).map_err(|e| e.to_string()).and_then(|h| write_history(&dir, &h)) {
            util::log_line(&format!("Chưa mã hoá được lịch sử biến môi trường: {e}"));
        }
    }
}

/// Xoá lịch sử (và mọi giá trị cũ trong đó). Các thay đổi trước đây không hoàn tác được nữa.
pub fn clear_history() -> Result<(), String> {
    let _g = lock(&WRITE_LOCK);
    remove_all(&history_dir()?, &[HISTORY, OLD_HISTORY, "env_history.dat.bad", "env_history.json.bad"]).map_err(|e| tr!("env.err.history", error = e.to_string()))?;
    util::log_line("[Biến môi trường] đã xoá lịch sử hoàn tác");
    Ok(())
}

static WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Báo mọi cửa sổ (Explorer…) rằng biến môi trường đã đổi. Chạy nền: cửa sổ treo có thể làm chậm tới vài giây.
fn broadcast() {
    let _ = std::thread::Builder::new().name("env-broadcast".into()).spawn(|| {
        let w: Vec<u16> = "Environment".encode_utf16().chain([0]).collect();
        let mut r = 0usize;
        // HWND_BROADCAST, WM_SETTINGCHANGE, SMTO_ABORTIFHUNG, 3 s mỗi cửa sổ
        unsafe {
            SendMessageTimeoutW(0xFFFF, 0x001A, 0, w.as_ptr() as isize, 0x0002, 3000, &mut r);
        }
    });
}

fn validate(name: &str, new: Option<&Val>) -> Result<(), String> {
    if name.is_empty() || name.chars().count() > MAX_NAME || name.contains('=') || name.contains('\0') || name.trim() != name {
        return Err(tr!("env.err.name"));
    }
    match new {
        None if is_protected(name) => Err(tr!("env.err.protected", name = name)),
        Some(v) if v.value.contains('\0') || v.value.encode_utf16().count() > MAX_VALUE => Err(tr!("env.err.too_long", max = MAX_VALUE)),
        Some(v) if name.eq_ignore_ascii_case("PATH") && v.value.trim().trim_matches(';').is_empty() => Err(tr!("env.err.empty_path")),
        _ => Ok(()),
    }
}

/// Path hệ thống không được mất System32 (cmd, ping, powershell… không chạy được nữa). Path đang hỏng sẵn vẫn sửa được.
fn keeps_system32(scope: &str, name: &str, old: Option<&Val>, new: Option<&Val>) -> bool {
    if scope != "system" || !name.eq_ignore_ascii_case("PATH") {
        return true;
    }
    let map: HashMap<String, String> = std::env::vars_os().map(|(k, v)| (k.to_string_lossy().to_uppercase(), v.to_string_lossy().into_owned())).collect();
    let sys = entry_key(&expand(r"%SystemRoot%\System32", &map));
    let has = |v: Option<&Val>| v.is_some_and(|v| v.value.split(';').any(|e| entry_key(&expand(e, &map)) == sys));
    !has(old) || has(new)
}

fn write(scope: &str, name: &str, new: Option<&Val>) -> Result<(), String> {
    let (root, sub) = hive(scope)?;
    let (k, _) = root.create_subkey_with_flags(sub, KEY_SET_VALUE).map_err(reg_err)?;
    match new {
        Some(v) => {
            let bytes: Vec<u8> = v.value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            k.set_raw_value(name, &RegValue { bytes: bytes.into(), vtype: if v.expand { RegType::REG_EXPAND_SZ } else { RegType::REG_SZ } }).map_err(reg_err)
        }
        None => match k.delete_value(name) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(reg_err(e)),
            _ => Ok(()),
        },
    }
}

/// Giữ WRITE_LOCK từ lúc đọc giá trị cũ tới lúc ghi xong. `base` = giá trị giao diện đang giữ (None = chưa có biến);
/// `make` nhận giá trị đang có, trả giá trị mới.
fn apply(scope: &str, name: &str, base: Option<&str>, undo_of: Option<u64>, make: impl FnOnce(Option<&Val>) -> Option<Val>) -> Result<Outcome, String> {
    let _g = lock(&WRITE_LOCK);
    let old = read_one(scope, name)?;
    if old.is_none() && scope == "system" && name.eq_ignore_ascii_case("PATH") {
        // Windows luôn có Path hệ thống: "không thấy" nghĩa là đọc hỏng, ghi lúc này sẽ thay cả Path
        return Err(tr!("env.err.unreadable", error = "Path"));
    }
    let new = make(old.as_ref());
    validate(name, new.as_ref())?;
    if old == new {
        return Ok(Outcome::default());
    }
    if old.as_ref().map(|o| o.value.as_str()) != base {
        return Ok(Outcome { change: None, conflict: Some(Conflict { current: old }) });
    }
    if !keeps_system32(scope, name, old.as_ref(), new.as_ref()) {
        return Err(tr!("env.err.system32"));
    }
    if scope == "system" {
        super::ask::confirm(|| system_question(name, old.as_ref(), new.as_ref()))?;
        // câu hỏi có thể mở rất lâu: chương trình khác vừa đổi biến này thì không ghi đè
        let now = read_one(scope, name)?;
        if now != old {
            return Ok(Outcome { change: None, conflict: Some(Conflict { current: now }) });
        }
    }
    // bước hoàn tác phải nằm trên đĩa trước khi giá trị cũ mất khỏi registry
    let before = history()?;
    let c = Change { id: before.iter().map(|c| c.id).max().unwrap_or(0) + 1, at: chrono::Utc::now().timestamp_millis(), scope: scope.into(), name: name.into(), old, new, undo_of };
    let mut h = before.clone();
    h.push(c.clone());
    let extra = h.len().saturating_sub(HISTORY_MAX);
    h.drain(..extra);
    save_history(&h)?;
    if let Err(e) = write(scope, name, c.new.as_ref()) {
        let _ = save_history(&before);
        return Err(e);
    }
    // chỉ ghi tên, không bao giờ ghi giá trị (có thể là khoá / mật khẩu)
    let what = if undo_of.is_some() { "hoàn tác" } else if c.new.is_none() { "xoá" } else if c.old.is_none() { "tạo" } else { "sửa" };
    super::util::log_line(&format!("[Biến môi trường] {what} {name} ({scope})"));
    broadcast();
    Ok(Outcome { change: Some(c), conflict: None })
}

/// Câu hỏi trước khi đổi một biến hệ thống (core/ask.rs): biến danh sách thì kể đúng các mục thêm / bỏ, biến thường thì giá trị cũ và mới.
fn system_question(name: &str, old: Option<&Val>, new: Option<&Val>) -> super::ask::Question {
    use super::ask::{lines, Question};
    let show = |v: &Val| if is_secret(name, &v.value) { tr!("ask.env.secret") } else { lines(std::slice::from_ref(&v.value)) };
    let part = |label: String, text: String| format!("{label}\n{text}");
    let (title, what, ok) = match (old, new) {
        (None, Some(n)) => (tr!("ask.env.new", name = name), part(tr!("ask.env.value"), show(n)), tr!("ask.env.ok_new")),
        (Some(o), None) => (tr!("ask.env.delete", name = name), part(tr!("ask.env.value"), show(o)), tr!("ask.env.ok_delete")),
        (Some(o), Some(n)) => {
            let what = if o.value == n.value {
                tr!("ask.env.kind")
            } else if is_list(name, &o.value) || is_list(name, &n.value) {
                let split = |v: &Val| -> Vec<String> { v.value.split(';').map(str::trim).filter(|x| !x.is_empty()).map(str::to_owned).collect() };
                let minus = |a: &[String], b: &[String]| -> Vec<String> {
                    let keys: HashSet<String> = b.iter().map(|x| entry_key(x)).collect();
                    a.iter().filter(|x| !keys.contains(&entry_key(x))).cloned().collect()
                };
                let (a, b) = (split(o), split(n));
                let parts: Vec<String> = [(tr!("ask.env.added"), minus(&b, &a)), (tr!("ask.env.removed"), minus(&a, &b))]
                    .into_iter()
                    .filter(|(_, l)| !l.is_empty())
                    .map(|(label, l)| part(label, lines(&l)))
                    .collect();
                if parts.is_empty() { tr!("ask.env.order") } else { parts.join("\n\n") }
            } else {
                format!("{}\n\n{}", part(tr!("ask.env.old"), show(o)), part(tr!("ask.env.set"), show(n)))
            };
            (tr!("ask.env.change", name = name), what, tr!("ask.env.ok_change"))
        }
        (None, None) => (String::new(), String::new(), String::new()),
    };
    Question { title, body: format!("{what}\n\n{}", tr!("ask.env.note")), ok }
}

/// Đặt (Some) hoặc xoá (None) một biến. Kiểu REG_EXPAND_SZ khi giá trị có %…% hoặc biến cũ đã là kiểu đó.
pub fn set(scope: &str, name: &str, value: Option<String>, base: Option<&str>) -> Result<Outcome, String> {
    let name = name.trim();
    // xuống dòng ở hai đầu là do dán; ở giữa thì giữ (khoá PEM nhiều dòng là hợp lệ). Không làm ở validate(): hoàn tác phải
    // đặt lại được đúng giá trị cũ.
    let value = value.map(|v| v.trim_matches(['\r', '\n']).to_owned());
    if is_protected(name) && !name.eq_ignore_ascii_case("PATH") && value.as_ref().is_some_and(|v| v.trim().is_empty()) {
        return Err(tr!("env.err.empty_protected", name = name));
    }
    apply(scope, name, base, None, |old| value.map(|v| Val { expand: v.contains('%') || old.is_some_and(|o| o.expand), value: v }))
}

/// Hoàn tác thay đổi `id`: đặt lại giá trị trước đó (cũng được ghi vào lịch sử nên hoàn tác tiếp được). Biến đã đổi tiếp sau
/// thay đổi này -> conflict, không ghi. `old` = giá trị trang đang hiện cho thay đổi đó (None = chưa có biến): lịch sử là tệp của tài
/// khoản, chương trình khác sửa được, nên chỉ ghi đúng thứ người dùng đã thấy.
pub fn restore(id: u64, old: Option<&str>) -> Result<Outcome, String> {
    let c = history()?.into_iter().find(|c| c.id == id && c.old.as_ref().map(|v| v.value.as_str()) == old).ok_or_else(|| tr!("env.err.no_change"))?;
    let base = c.new.map(|v| v.value);
    apply(&c.scope, &c.name, base.as_deref(), Some(id), |_| c.old)
}

// ---------------- cho trợ lý AI ----------------

#[cfg(test)]
fn short(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max).collect::<String>()) }
}

/// Báo cáo chỉ đọc cho tool `environment_variables`: chỉ hiện giá trị chắc chắn vô hại, còn lại che.
pub fn ai_report(filter: Option<&str>) -> String {
    report(&list(), filter)
}

fn report(l: &ListOut, filter: Option<&str>) -> String {
    let f = filter.map(str::to_lowercase);
    let open: HashSet<String> = l.vars.iter().filter(|v| shareable(v)).map(|v| v.name.to_uppercase()).collect();
    let closed: HashSet<String> = l.vars.iter().filter(|v| !shareable(v)).map(|v| v.name.to_uppercase()).collect();
    // chỉ in bản mở rộng khi mọi %BIẾN% bên trong đều là biến được xem
    let expandable = |raw: &str| {
        raw.split('%').skip(1).step_by(2).all(|n| {
            let up = n.to_uppercase();
            !closed.contains(&up) && (open.contains(&up) || SESSION.contains(&up.as_str()))
        })
    };
    let mut s = String::from("Biến môi trường (registry). Chương trình đang chạy chỉ thấy giá trị mới sau khi mở lại. \
[trùng] = trùng mục phía trên, [có ở system] = mục Path người dùng đã có trong Path hệ thống (thừa). \
[ổ chưa kết nối] / [mạng, chưa kiểm tra] = không biết thư mục còn hay không, KHÔNG phải đã xoá: đừng đề xuất bỏ. \
[%…% không được thay] = biến kiểu REG_SZ nên Windows để nguyên chữ %TÊN%, mục này không có tác dụng: trang Biến môi trường có nút sửa kiểu. \
•••• = app che vì có thể là bí mật, KHÔNG có nghĩa là giá trị hỏng: đừng đề xuất xoá hay sửa chỉ vì nó bị che.\n");
    for (scope, e) in [("user", &l.errors.user), ("system", &l.errors.system)] {
        if e.is_some() {
            let _ = writeln!(s, "KHÔNG ĐỌC ĐƯỢC biến {scope}: phần dưới thiếu, đừng kết luận là biến không tồn tại.");
        }
    }
    let path: usize = l.vars.iter().filter(|v| v.name.eq_ignore_ascii_case("PATH")).map(|v| v.expanded.chars().count() + 1).sum();
    let _ = writeln!(s, "PATH hiệu lực (hệ thống rồi người dùng): ≈ {path} ký tự (giới hạn {MAX_VALUE}).");
    if !l.can_system {
        s.push_str("Ứng dụng KHÔNG chạy Admin: chỉ sửa được biến người dùng.\n");
    }
    for scope in ["user", "system"] {
        let vars: Vec<&Var> = l.vars.iter().filter(|v| v.scope == scope && f.as_ref().is_none_or(|f| v.name.to_lowercase().contains(f))).collect();
        let _ = writeln!(s, "\n## {} ({} biến)", if scope == "user" { "Người dùng – user" } else { "Hệ thống – system" }, vars.len());
        for v in vars {
            let kind = if v.expand { " [REG_EXPAND_SZ]" } else { "" };
            let lock = if v.protected { " [không xoá được]" } else { "" };
            if !shareable(v) {
                let _ = writeln!(s, "- {} = •••• (đã che, {} ký tự){kind}{lock}", v.name, v.value.chars().count());
            } else if v.list {
                let bad = v.entries.iter().filter(|e| e.exists == Some(false)).count();
                let dup = v.entries.iter().filter(|e| e.dup || e.other).count();
                let _ = writeln!(s, "- {}{kind}{lock}: {} mục, {} ký tự{}{}", v.name, v.entries.len(), v.value.chars().count(), if bad > 0 { format!(", {bad} KHÔNG TỒN TẠI") } else { String::new() }, if dup > 0 { format!(", {dup} trùng") } else { String::new() });
                for e in &v.entries {
                    let mark = match (e.exists, e.dup, e.other) {
                        (_, true, _) => " [trùng]",
                        (_, _, true) => " [có ở system]",
                        (Some(false), _, _) => " [KHÔNG TỒN TẠI]",
                        _ => match e.note {
                            Some("net") => " [mạng, chưa kiểm tra]",
                            Some("drive") => " [ổ chưa kết nối]",
                            Some("literal") => " [%…% không được thay]",
                            _ => "",
                        },
                    };
                    let exp = if e.expanded != e.raw && expandable(&e.raw) { format!(" → {}", e.expanded) } else { String::new() };
                    // mục không phải đường dẫn (trừ PATHEXT): không biết là gì thì che
                    let raw = if plain_text(&e.raw) || v.name.eq_ignore_ascii_case("PATHEXT") { e.raw.as_str() } else { "•••• (đã che)" };
                    let _ = writeln!(s, "    · {raw}{exp}{mark}");
                }
            } else {
                let exp = if v.expanded != v.value && expandable(&v.value) { format!(" → {}", v.expanded) } else { String::new() };
                let _ = writeln!(s, "- {} = {}{exp}{kind}{lock}", v.name, v.value);
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_like_windows_and_keeps_unknown() {
        let map: HashMap<String, String> = [("USERPROFILE".to_string(), r"C:\Users\A".to_string())].into();
        assert_eq!(expand(r"%UserProfile%\bin;%NOPE%;50%", &map), r"C:\Users\A\bin;%NOPE%;50%");
        assert_eq!(expand("%%x", &map), "%%x");
    }

    #[test]
    fn history_is_encrypted_and_old_files_are_replaced() {
        let dir = std::env::temp_dir().join(format!("fomeg-env-history-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let val = |s: &str| Some(Val { value: s.into(), expand: false });
        let h = vec![Change { id: 7, at: 1, scope: "user".into(), name: "MY_TOKEN".into(), old: val("giá trị cũ hunter2"), new: None, undo_of: None }];
        // tệp chữ thường của bản cũ: đọc được, và biến mất ở lần ghi đầu tiên
        std::fs::write(dir.join(OLD_HISTORY), serde_json::to_vec(&h).unwrap()).unwrap();
        let read = read_history(&dir).unwrap();
        assert_eq!(read[0].old, h[0].old);
        write_history(&dir, &read).unwrap();
        assert!(!dir.join(OLD_HISTORY).exists());
        let raw = std::fs::read(dir.join(HISTORY)).unwrap();
        assert!(!raw.windows(7).any(|w| w == b"hunter2") && !raw.windows(8).any(|w| w == b"MY_TOKEN"));
        assert_eq!(read_history(&dir).unwrap()[0].id, 7);
        // hỏng: giữ bản .bad, bắt đầu lại, không báo lỗi
        std::fs::write(dir.join(HISTORY), b"hong").unwrap();
        assert!(read_history(&dir).unwrap().is_empty());
        assert!(dir.join("env_history.dat.bad").exists() && !dir.join(HISTORY).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_system_change_is_asked_with_what_really_changes() {
        let v = |s: &str| Val { value: s.into(), expand: false };
        let q = |n: &str, a: Option<&str>, b: Option<&str>| system_question(n, a.map(v).as_ref(), b.map(v).as_ref());
        let path = q("Path", Some(r"C:\Windows;C:\old;C:\keep"), Some(r"c:\windows\;C:\keep;D:\new"));
        assert!(path.body.contains("Thêm vào:\nD:\\new") && path.body.contains("Bỏ đi:\nC:\\old") && !path.body.contains("keep"), "{}", path.body);
        assert!(q("Path", Some(r"C:\a;C:\b"), Some(r"C:\b;C:\a")).body.starts_with(&tr!("ask.env.order")));
        let plain = q("LANG", Some("vi"), Some("en"));
        assert!(plain.title.contains("LANG") && plain.body.contains("cũ:\nvi") && plain.body.contains("mới:\nen"), "{}", plain.body);
        let secret = q("DB_PASSWORD", Some("hunter2"), Some("hunter3"));
        assert!(!secret.body.contains("hunter"), "{}", secret.body);
        assert_eq!((q("X", None, Some("1")).ok, q("X", Some("1"), None).ok), (tr!("ask.env.ok_new"), tr!("ask.env.ok_delete")));
    }

    #[test]
    fn splits_lists_and_marks_problems() {
        let map: HashMap<String, String> = [("SYSTEMROOT".to_string(), std::env::var("SystemRoot").unwrap())].into();
        let other: HashSet<String> = [entry_key(&std::env::var("SystemRoot").unwrap())].into();
        let none = HashSet::new();
        let e = entries(r"%SystemRoot%;C:\definitely\missing\dir;;c:\definitely\missing\dir\;.EXE", true, &map, Some(&other), &none);
        assert_eq!(e.len(), 4, "mục trống bị bỏ");
        assert_eq!((e[0].exists, e[0].other), (Some(true), true));
        assert_eq!((e[1].exists, e[1].dup), (Some(false), false));
        assert!(e[2].dup, "trùng khi khác hoa thường và có \\ cuối");
        assert_eq!((e[3].exists, e[3].note), (None, None), "PATHEXT không phải đường dẫn");
        // biến REG_SZ: Windows không thay %TÊN%, nên không được ghi "còn tồn tại"
        let e = entries(r"%SystemRoot%\System32;100%;%KHONG_CO%\x", false, &map, None, &none);
        assert_eq!((e[0].exists, e[0].note, e[0].expanded.as_str()), (None, Some("literal"), r"%SystemRoot%\System32"));
        assert_eq!((e[1].note, e[2].note), (None, None));
        // ổ không có trên máy, ổ mạng: không biết còn hay không, không phải "đã xoá"
        let free = ('D'..='Z').rev().find(|&l| util::drive_is_network(l).is_none()).unwrap();
        let v = format!(r"{free}:\tools\bin;\\may-khong-co\chia-se\bin");
        let e = entries(&v, true, &map, None, &none);
        assert_eq!((e[0].exists, e[0].note, e[1].exists, e[1].note), (None, Some("drive"), None, Some("net")));
        assert_eq!(entries(&v, true, &map, None, &HashSet::from([free]))[0].note, Some("net"), "ổ mạng đã lưu mà app quyền Admin không thấy");
        let var = build("user", "Path".into(), Val { value: format!(r"{v};%SystemRoot%"), expand: false }, &map, &HashMap::new(), &none);
        assert_eq!(var.issues, 1, "chỉ mục %…% không được thay");
        assert!(is_list("Path", r"C:\a"));
        assert!(is_list("MY_DIRS", r"C:\a;D:\b"));
        assert!(!is_list("PROMPT", "$P$G"));
        assert!(is_secret("OPENAI_API_KEY", "") && is_secret("X", "http://u:p@h") && !is_secret("JAVA_HOME", r"C:\jdk"));
    }

    #[test]
    fn report_shows_only_harmless_values() {
        let vars = [
            ("DATABASE_URL", "postgres://u:hunter2@db/x"), ("MONGODB_URI", "mongodb.net/hunter2"), ("DB_PASS", "hunter2"), ("MY_API_KEY", "hunter2"), ("NOTE", "hunter2"),
            ("USES_KEY_FILE", r"%MY_API_KEY%\a"), ("WRAP", r"%NOTE%\a"), ("MY_DIRS", r"C:\a;%NOTE%\b"), ("PYTHONPATH", r"C:\lib;hunter2"),
            ("JAVA_HOME", r"C:\jdk"), ("GOROOT", r"%SystemRoot%\go"), ("JOBS", "8"), ("PATHEXT", ".COM;.EXE"), ("OS", "Windows_NT"),
        ];
        let map: HashMap<String, String> = vars.iter().map(|(n, v)| (n.to_string(), v.to_string())).chain([("SYSTEMROOT".into(), r"C:\Windows".into())]).collect();
        let vars = vars.map(|(n, v)| build("user", n.into(), Val { value: v.into(), expand: true }, &map, &HashMap::new(), &HashSet::new())).into();
        let s = report(&ListOut { errors: ReadErrors::default(), vars, can_system: true, took_ms: 0, history: Vec::new() }, None);
        assert!(!s.contains("hunter2"), "{s}");
        for shown in [r"JAVA_HOME = C:\jdk", r"GOROOT = %SystemRoot%\go → C:\Windows\go", "JOBS = 8", "· .EXE", "OS = Windows_NT", r"WRAP = %NOTE%\a", "NOTE = ••••"] {
            assert!(s.contains(shown), "{shown}\n{s}");
        }
    }

    #[test]
    fn expansion_has_a_limit() {
        let mut map = HashMap::from([("A".to_string(), "x".repeat(1000))]);
        for _ in 0..8 {
            let v = expand(&"%A%".repeat(100), &map);
            assert!(v.len() <= MAX_EXPANDED + 300, "{}", v.len());
            map.insert("A".into(), v);
        }
    }

    #[test]
    fn refuses_bad_writes() {
        assert!(validate("", None).is_err());
        assert!(validate("A=B", Some(&Val { value: "x".into(), expand: false })).is_err());
        assert!(validate("Path", None).is_err(), "không xoá Path");
        assert!(validate("path", Some(&Val { value: " ; ".into(), expand: false })).is_err(), "không để trống Path");
        assert!(validate("X", Some(&Val { value: "a".repeat(MAX_VALUE + 1), expand: false })).is_err());
        assert!(validate("MY_VAR", None).is_ok());
        let v = |s: &str| Val { value: s.into(), expand: true };
        let (full, short) = (v(r"C:\Git\cmd;%SystemRoot%\system32\"), v(r"C:\Git\cmd"));
        assert!(!keeps_system32("system", "Path", Some(&full), Some(&short)), "Path hệ thống mất System32");
        assert!(keeps_system32("system", "Path", Some(&full), Some(&v(&format!(r"{}\System32", std::env::var("SystemRoot").unwrap())))));
        assert!(keeps_system32("system", "Path", Some(&short), Some(&v("C:\\x"))), "vốn đã thiếu thì vẫn sửa được");
        assert!(keeps_system32("user", "Path", Some(&full), Some(&short)));
        assert!(hive("other").is_err());
    }

    /// Bảng mở rộng lấy từ registry, không từ môi trường của app (dừng ở lúc mở app).
    #[test]
    fn expansion_uses_a_fresh_session() {
        let key = format!("FOMEG_ONLY_HERE_{}", std::process::id());
        unsafe { std::env::set_var(&key, "x") };
        let map = expand_map(&[], &[]);
        unsafe { std::env::remove_var(&key) };
        assert!(!map.contains_key(&key));
        assert!(["SYSTEMROOT", "USERPROFILE", "PATH"].iter().all(|k| map.contains_key(*k)), "{:?}", map.keys());
        let e = check(&[r"%SystemRoot%\System32".into(), r"C:\khong\co\dau".into(), ".EXE".into()]);
        assert_eq!(e.iter().map(|e| e.exists).collect::<Vec<_>>(), [Some(true), Some(false), None]);
    }

    #[test]
    fn required_variables_stay_filled() {
        // bị từ chối trước khi đụng registry
        for (n, v) in [("ComSpec", ""), ("pathext", " \r\n"), ("TEMP", "\n")] {
            assert!(set("user", n, Some(v.into()), None).is_err(), "{n}");
        }
        assert!(set("other", "X", Some("1".into()), None).is_err());
    }

    /// Ghi thật vào HKCU\Environment một biến tạm, đọc lại, hoàn tác, rồi xoá – không đụng biến khác.
    #[test]
    fn machine_writes_user_variable_and_undoes() {
        /// Test hỏng giữa chừng cũng không để lại biến trong máy.
        struct Clean(String);
        impl Drop for Clean {
            fn drop(&mut self) {
                let now = read_one("user", &self.0).ok().flatten().map(|v| v.value);
                let _ = set("user", &self.0, None, now.as_deref());
            }
        }
        let clean = Clean(format!("FOMEG_TEST_{}", std::process::id()));
        let name = clean.0.clone();
        const X: &str = r"%USERPROFILE%\x";
        let read = || read_one("user", &name).unwrap();
        let c = set("user", &name, Some(format!("\r\n{X}\n")), None).unwrap().change.unwrap();
        assert!(c.old.is_none());
        let v = read().unwrap();
        assert!(v.expand && v.value == X, "có %…% -> REG_EXPAND_SZ, bỏ xuống dòng ở hai đầu");
        let same = set("user", &name, Some(X.into()), None).unwrap();
        assert!(same.change.is_none() && same.conflict.is_none(), "không đổi gì -> không ghi");
        let c2 = set("user", &name, Some("plain".into()), Some(X)).unwrap().change.unwrap();
        // chương trình khác đổi biến trong lúc trang đang mở: không ghi đè, trả giá trị hiện tại
        write("user", &name, Some(&Val { value: "ngoài".into(), expand: false })).unwrap();
        for out in [set("user", &name, Some("của mình".into()), Some("plain")), set("user", &name, None, Some("plain")), restore(c2.id, Some(X))] {
            let out = out.unwrap();
            assert!(out.change.is_none());
            assert_eq!(out.conflict.unwrap().current.unwrap().value, "ngoài");
        }
        assert_eq!(read().unwrap().value, "ngoài");
        write("user", &name, Some(&Val { value: "plain".into(), expand: false })).unwrap();
        assert!(restore(c2.id, Some("thứ khác")).is_err(), "lịch sử không còn khớp với thứ đang hiện");
        assert_eq!(restore(c2.id, Some(X)).unwrap().change.unwrap().undo_of, Some(c2.id));
        assert_eq!(read().unwrap().value, X);
        set("user", &name, None, Some(X)).unwrap();
        assert!(read().is_none());
        let l = list();
        assert!(l.vars.iter().any(|v| v.scope == "user" && v.name.eq_ignore_ascii_case("PATH")) || l.vars.iter().any(|v| v.scope == "system"));
        println!("{} biến, {} ms\n{}", l.vars.len(), l.took_ms, short(&ai_report(Some("path")), 1500));
    }
}
