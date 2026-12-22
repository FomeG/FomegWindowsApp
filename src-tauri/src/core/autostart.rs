// Chạy app cùng Windows (Cài đặt → Windows → "Chạy app cùng Windows"): đăng nhập là app tự mở, nằm ẩn ở khay, không hỏi UAC.
//
// Vì sao là Scheduled Task: exe bản release đòi quyền Admin (`requireAdministrator`) và Windows không bao giờ mở exe như vậy
// từ Registry Run / thư mục Startup lúc đăng nhập. Một tác vụ có `RunLevel HighestAvailable` + `InteractiveToken` thì mở được
// app với quyền Admin ngay trong phiên của người dùng mà không hỏi UAC.
//
// - Mỗi tài khoản MỘT tác vụ: `\fomeg-windows-app\Autostart-<SID>` (đổi tên tài khoản vẫn giữ SID; thư mục riêng để bộ gỡ tìm
//   được tác vụ của mọi tài khoản mà không phải quét gốc). Tạo từ XML (`task_xml`, `ITaskFolder::RegisterTask`), đọc lại bằng
//   object model như tasks.rs. Tác vụ là nguồn sự thật duy nhất (giao diện không lưu tuỳ chọn): `get` đọc lại mỗi lần.
// - Kích hoạt: đăng nhập của đúng SID đó, trễ 10 s. Lệnh `"<exe>" --autostart`, thư mục làm việc = thư mục exe, không có biến
//   môi trường. Các mặc định làm hỏng app chạy nền được đổi: không giới hạn thời gian chạy, chạy cả khi dùng pin, ưu tiên 4.
// - `AllowStartOnDemand` = false: không chương trình nào `schtasks /run` được tác vụ để mượn app chạy Admin không hỏi UAC.
// - An toàn (`reason`): chỉ tạo khi app đang chạy Admin, đúng tài khoản đang đăng nhập Windows, và exe nằm trong Program
//   Files theo đường dẫn thật (không qua junction / symlink / subst / ổ mạng – `admin_only`), vì thư mục đó chỉ Admin sửa được.
//   Bản release luôn bỏ các biến môi trường của tài khoản có thể khiến app chạy Admin nạp mã lạ (`harden_env`, đầu `run()`).
// - `--autostart-remove` (bộ gỡ NSIS gọi, hooks.nsh): xoá tác vụ `Autostart-S-*` của mọi tài khoản rồi thoát, tối đa 15 s.
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use windows::core::BSTR;
use windows::Win32::Foundation::VARIANT_BOOL;
use windows::Win32::System::TaskScheduler::{
    ITaskFolder, ITaskService, TASK_CREATE_OR_UPDATE, TASK_ENUM_HIDDEN, TASK_LOGON_INTERACTIVE_TOKEN, TASK_RUNLEVEL_HIGHEST,
    TASK_RUNLEVEL_TYPE, TASK_TRIGGER_LOGON, TASK_TRIGGER_TYPE2,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86};

use super::{folders, tasks, util, Item};
use crate::tr;

/// Tham số khi tác vụ đăng nhập mở app: cửa sổ nằm ẩn ở khay (lib.rs, tray.rs, main.js).
pub const ARG: &str = "--autostart";
/// Tham số bộ gỡ dùng: chỉ xoá tác vụ rồi thoát (lib.rs).
pub const REMOVE_ARG: &str = "--autostart-remove";
const FOLDER: &str = "fomeg-windows-app";
const PREFIX: &str = "Autostart-";
/// Tên tác vụ của app = PREFIX + SID ("S-1-5-21-…"). Chỉ tác vụ có tên này mới bị bộ gỡ xoá / được coi là của app.
const OWN_PREFIX: &str = "Autostart-S-";
const APP_EXE: &str = "fomeg-windows-app.exe";
/// Trễ sau khi đăng nhập (như Windows tự trễ app khởi động), để lúc đăng nhập nhẹ máy.
const DELAY: &str = "PT10S";
const AUTHOR: &str = "Vietnamese's Ultimate W App";
/// Bộ gỡ không bao giờ được treo vì Task Scheduler không trả lời.
const REMOVE_LIMIT: Duration = Duration::from_secs(15);

/// Trạng thái gửi lên giao diện (docs/contract-v2.md, "Autostart").
#[derive(Serialize, Clone, Debug)]
pub struct Info {
    /// off | on | disabled | changed | unknown | error
    pub state: &'static str,
    pub can_on: bool,
    pub can_off: bool,
    /// "" | dev | not_admin | other_user | insecure_path
    pub reason: &'static str,
    pub task: String,
    pub target: String,
    pub exe: String,
    /// lỗi đọc tác vụ khi `state = "error"` (bản có quyền Admin mà vẫn không đọc được, vd. tác vụ hỏng); "" khi khác
    pub error: String,
}

/// Tác vụ đọc lại từ Task Scheduler.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub enabled: bool,
    /// Path của hành động chạy chương trình đầu tiên (thô, có thể có ngoặc kép / biến môi trường)
    pub path: String,
    pub args: String,
    /// RunLevel = Highest
    pub highest: bool,
    /// có trình kích hoạt "khi đăng nhập" đang bật
    pub logon: bool,
}

impl Found {
    pub fn target(&self) -> String {
        format!("{} {}", self.path, self.args).trim().to_owned()
    }
}

// ---------------------------------------------------------------------------
// Phần thuần (có test)

pub fn task_name(sid: &str) -> String {
    format!("{PREFIX}{sid}")
}

pub fn task_path(sid: &str) -> String {
    format!(r"\{FOLDER}\{}", task_name(sid))
}

fn own_name(name: &str) -> bool {
    name.get(..OWN_PREFIX.len()).is_some_and(|p| p.eq_ignore_ascii_case(OWN_PREFIX))
}

/// Mục khởi động là tác vụ "Chạy app cùng Windows" của chính app này. Đủ cả 4 điều kiện (giống `ownTask` ở ItemInspector):
/// tác vụ trong `\fomeg-windows-app\`, tên `Autostart-S-…`, chạy fomeg-windows-app.exe – tác vụ lạ đặt vào thư mục này
/// không được gắn nhãn là của app.
pub fn is_own_task(it: &Item) -> bool {
    it.kind == "Task"
        && it.key1.eq_ignore_ascii_case(&format!(r"\{FOLDER}\"))
        && own_name(&it.key2)
        && Path::new(&it.file_path).file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(APP_EXE))
}

/// Tên mục khởi động gửi cho model: tác vụ của app (`is_own_task`) thành `Autostart-<SID>` – không gửi SID của người dùng.
/// Đề xuất `tat_khoi_dong` dùng đúng tên này; reviewKinds.js (`findStartup`) đổi nó lại thành tác vụ thật.
pub fn model_name(it: &Item) -> String {
    if is_own_task(it) {
        MODEL_NAME.to_owned()
    } else {
        it.name.clone()
    }
}

/// Tên tác vụ của app trong mọi văn bản gửi cho model.
pub const MODEL_NAME: &str = "Autostart-<SID>";

/// Giá trị chỉ nằm trong phần chữ của phần tử XML.
fn xml_text(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// XML của tác vụ (schema 1.2, không có dòng khai báo `<?xml … encoding?>`: chuỗi BSTR UTF-16 không được khai báo mã khác).
pub fn task_xml(exe: &str, sid: &str, desc: &str) -> String {
    let dir = Path::new(exe).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let work = if dir.is_empty() { String::new() } else { format!("<WorkingDirectory>{}</WorkingDirectory>", xml_text(&dir)) };
    let (exe, sid, desc) = (xml_text(exe), xml_text(sid), xml_text(desc));
    format!(
        concat!(
            r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">"#,
            "<RegistrationInfo><Author>{author}</Author><Description>{desc}</Description></RegistrationInfo>",
            "<Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{sid}</UserId><Delay>{delay}</Delay></LogonTrigger></Triggers>",
            r#"<Principals><Principal id="Author"><UserId>{sid}</UserId><LogonType>InteractiveToken</LogonType>"#,
            "<RunLevel>HighestAvailable</RunLevel></Principal></Principals>",
            "<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>",
            "<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>",
            "<AllowHardTerminate>true</AllowHardTerminate><StartWhenAvailable>false</StartWhenAvailable>",
            "<RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>",
            "<IdleSettings><StopOnIdleEnd>false</StopOnIdleEnd><RestartOnIdle>false</RestartOnIdle></IdleSettings>",
            "<AllowStartOnDemand>false</AllowStartOnDemand><Enabled>true</Enabled><Hidden>false</Hidden>",
            "<RunOnlyIfIdle>false</RunOnlyIfIdle><WakeToRun>false</WakeToRun><ExecutionTimeLimit>PT0S</ExecutionTimeLimit>",
            "<Priority>4</Priority></Settings>",
            r#"<Actions Context="Author"><Exec><Command>"{exe}"</Command><Arguments>{arg}</Arguments>{work}</Exec></Actions>"#,
            "</Task>"
        ),
        author = AUTHOR,
        desc = desc,
        sid = sid,
        delay = DELAY,
        exe = exe,
        arg = ARG,
        work = work,
    )
}

/// Lệnh của tác vụ chạy đúng exe này (bỏ ngoặc kép, mở biến môi trường; so không phân biệt hoa thường, kể cả chữ có dấu).
pub fn same_exe(task_cmd: &str, exe: &str) -> bool {
    let p = util::exe_path(task_cmd);
    !p.is_empty() && p.to_lowercase() == exe.trim_matches('"').to_lowercase()
}

/// off (không có tác vụ) | changed (chạy exe / tham số khác, mất quyền cao nhất hoặc trình kích hoạt đăng nhập) |
/// disabled (đang bị tắt) | on. `changed` thắng `disabled`: bật lại công tắc sửa được cả hai.
pub fn classify(f: Option<&Found>, exe: &str) -> &'static str {
    let Some(f) = f else { return "off" };
    let ok = same_exe(&f.path, exe) && f.args.split_whitespace().any(|a| a == ARG) && f.highest && f.logon;
    if !ok {
        "changed"
    } else if !f.enabled {
        "disabled"
    } else {
        "on"
    }
}

/// Biến môi trường app chạy Admin phải bỏ qua: trình duyệt / tham số WebView2, profiler .NET, hook khởi động .NET.
pub fn scrub_env_name(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    ["WEBVIEW2_", "COR_", "CORECLR_"].iter().any(|p| n.starts_with(p)) || n == "DOTNET_STARTUP_HOOKS"
}

/// `path` nằm hẳn BÊN TRONG `root` (so từng thành phần, không phân biệt hoa thường): `C:\Program Files Evil\x.exe` không
/// thuộc `C:\Program Files`, chính `root` cũng không. Có `.` / `..` thì không nhận.
pub fn inside(path: &Path, root: &Path) -> bool {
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

// ---------------------------------------------------------------------------
// Môi trường của app chạy Admin

/// Gọi đầu `run()` ở bản release, khi chưa có luồng nào. Tác vụ đăng nhập (và lần mở lại sau khi cập nhật) đưa cho app
/// chạy Admin môi trường của TÀI KHOẢN, mà `HKCU\Environment` thì tài khoản thường sửa được: `WEBVIEW2_*` chọn trình duyệt /
/// tham số của WebView2 (vd. mở cổng gỡ lỗi), `COR_*` / `CORECLR_*` / `DOTNET_STARTUP_HOOKS` nạp mã vào mmc (Dịch vụ, Task
/// Scheduler), `windir` quyết định explorer.exe nào được mở (`util::windir`). Bỏ các biến đó và ghim `windir` / `SystemRoot`
/// về thư mục Windows thật.
pub fn harden_env() {
    let names: Vec<std::ffi::OsString> =
        std::env::vars_os().map(|(k, _)| k).filter(|k| scrub_env_name(&k.to_string_lossy())).collect();
    for k in names {
        std::env::remove_var(k);
    }
    if let Some(dir) = util::system_windows_dir() {
        std::env::set_var("windir", &dir);
        std::env::set_var("SystemRoot", &dir);
    }
    for (name, value) in webview_env() {
        std::env::set_var(name, value);
    }
    load_dlls_from_system32();
}

/// Thiết lập WebView2 mặc định cho cửa sổ của app. Loader hỏi từng biến này trước, có biến (kể cả rỗng) thì dùng luôn chứ không đọc
/// thiết lập chung của tài khoản. Cửa sổ tạo xong thì `clear_webview_env` bỏ chúng đi để chương trình app mở không thừa hưởng.
fn webview_env() -> Vec<(&'static str, std::ffi::OsString)> {
    let mut v: Vec<(&'static str, std::ffi::OsString)> = vec![
        ("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", "".into()),
        ("WEBVIEW2_RELEASE_CHANNELS", "".into()),
        ("WEBVIEW2_CHANNEL_SEARCH_KIND", "0".into()),
        ("WEBVIEW2_RELEASE_CHANNEL_PREFERENCE", "0".into()),
        ("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", "".into()),
    ];
    // cùng thư mục Tauri dùng (chủ đề, tuỳ chọn giao diện nằm trong đó); không đọc được thì bỏ qua, KHÔNG để rỗng (= cạnh exe)
    if let Some(dir) = folders::known_folder(&FOLDERID_LocalAppData).filter(|d| !d.is_empty()) {
        v.push(("WEBVIEW2_USER_DATA_FOLDER", Path::new(&dir).join(super::migrate::NEW_WEBVIEW).into_os_string()));
    }
    v
}

/// Gọi khi cửa sổ đã tạo xong (đầu `setup` của Tauri).
pub fn clear_webview_env() {
    for (name, _) in webview_env() {
        std::env::remove_var(name);
    }
}

/// DLL mở bằng tên trần: không tìm trong thư mục đang đứng, và nạp sẵn uxtheme.dll (thư viện cửa sổ / menu mở bằng tên trần) từ
/// System32. DLL mà exe liên kết thẳng thì `/DEPENDENTLOADFLAG` trong build.rs lo. Không đổi thư mục tìm mặc định của cả tiến trình: tiện
/// ích menu chuột phải của chương trình khác cần nạp DLL nằm cạnh nó.
fn load_dlls_from_system32() {
    use windows::core::w;
    use windows::Win32::System::LibraryLoader::{LoadLibraryExW, SetDllDirectoryW, LOAD_LIBRARY_SEARCH_SYSTEM32};
    unsafe {
        let _ = SetDllDirectoryW(w!(""));
        let _ = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
}

// ---------------------------------------------------------------------------
// Có được bật không

fn this_exe() -> Result<String, String> {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).map_err(|e| e.to_string())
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

/// Exe chỉ Admin thay được, nên mở nó bằng quyền Admin không hỏi UAC là an toàn: đường dẫn tuyệt đối, cục bộ, là đường dẫn
/// thật (junction / symlink / subst / ổ mạng ánh xạ làm đường dẫn thật khác đi) và nằm trong Program Files.
pub fn admin_only(exe: &Path) -> bool {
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

/// App đang chạy bằng tài khoản khác với chủ của Explorer (UAC nhập mật khẩu của một Admin khác). Không đọc được thì coi
/// như cùng tài khoản (shell khác Explorer / chưa có Explorer).
fn shell_user_differs() -> bool {
    let Some(pid) = super::proc_actions::shell_pid() else { return false };
    match (util::process_user_sid(pid), util::current_user_sid()) {
        (Some(shell), Ok(me)) => !shell.eq_ignore_ascii_case(&me),
        _ => false,
    }
}

/// Lý do bản app này KHÔNG được tạo tác vụ ("" = được), theo thứ tự kiểm tra.
pub fn reason() -> &'static str {
    if cfg!(debug_assertions) {
        "dev" // bản dev nạp giao diện từ Vite :1420: tác vụ sẽ mở cửa sổ trắng
    } else if !crate::is_elevated() {
        "not_admin"
    } else if shell_user_differs() {
        "other_user"
    } else if !std::env::current_exe().is_ok_and(|p| admin_only(&p)) {
        "insecure_path"
    } else {
        ""
    }
}

fn reason_error(r: &str, exe: &str) -> String {
    match r {
        "dev" => tr!("app.err.autostart_dev"),
        "not_admin" => tr!("errors.need_admin"),
        "other_user" => tr!("app.err.autostart_other_user"),
        _ => tr!("app.err.autostart_insecure", path = exe),
    }
}

// ---------------------------------------------------------------------------
// Task Scheduler (COM MTA trên luồng gọi, như tasks.rs)

fn not_found(e: &windows::core::Error) -> bool {
    matches!(e.code().0 as u32, 0x8007_0002 | 0x8007_0003)
}

fn root_folder(svc: &ITaskService) -> Result<ITaskFolder, String> {
    unsafe { svc.GetFolder(&BSTR::from("\\")) }.map_err(|e| util::win_err(&e))
}

/// Thư mục tác vụ `\<folder>`; None khi chưa có.
fn open_folder(svc: &ITaskService, folder: &str) -> Result<Option<ITaskFolder>, String> {
    match unsafe { svc.GetFolder(&BSTR::from(format!(r"\{folder}"))) } {
        Ok(f) => Ok(Some(f)),
        Err(e) if not_found(&e) => Ok(None),
        Err(e) => Err(util::win_err(&e)),
    }
}

/// Mở hoặc tạo thư mục tác vụ (SDDL rỗng = kế thừa quyền của thư mục gốc).
fn create_folder(svc: &ITaskService, folder: &str) -> Result<ITaskFolder, String> {
    if let Some(f) = open_folder(svc, folder)? {
        return Ok(f);
    }
    match unsafe { root_folder(svc)?.CreateFolder(&BSTR::from(folder), &VARIANT::default()) } {
        Ok(f) => Ok(f),
        // vừa có nơi khác tạo cùng lúc
        Err(e) if e.code().0 as u32 == 0x8007_00B7 => open_folder(svc, folder)?.ok_or_else(|| util::win_err(&e)),
        Err(e) => Err(util::win_err(&e)),
    }
}

/// Xoá thư mục của app khi nó không còn tác vụ / thư mục con nào. Lỗi bỏ qua (thư mục rỗng còn lại vô hại).
fn drop_folder_if_empty(svc: &ITaskService, f: ITaskFolder, folder: &str) {
    let empty = unsafe {
        f.GetTasks(TASK_ENUM_HIDDEN.0).and_then(|t| t.Count()).is_ok_and(|n| n == 0)
            && f.GetFolders(0).and_then(|s| s.Count()).is_ok_and(|n| n == 0)
    };
    drop(f);
    if empty {
        if let Ok(root) = root_folder(svc) {
            let _ = unsafe { root.DeleteFolder(&BSTR::from(folder), 0) };
        }
    }
}

/// Đọc tác vụ `\<folder>\<name>`; Ok(None) khi không có.
fn read_in(folder: &str, name: &str) -> Result<Option<Found>, String> {
    let svc = tasks::connect()?;
    let root = root_folder(&svc)?;
    unsafe {
        let t = match root.GetTask(&BSTR::from(format!(r"\{folder}\{name}"))) {
            Ok(t) => t,
            Err(e) if not_found(&e) => return Ok(None),
            Err(e) => return Err(util::win_err(&e)),
        };
        let enabled = t.Enabled().map_err(|e| util::win_err(&e))?.as_bool();
        let def = t.Definition().map_err(|e| util::win_err(&e))?;
        let (path, args) = tasks::exec_actions(&def).into_iter().next().unwrap_or_default();
        let mut level = TASK_RUNLEVEL_TYPE(0);
        let highest = def.Principal().and_then(|p| p.RunLevel(&mut level)).is_ok() && level == TASK_RUNLEVEL_HIGHEST;
        let mut logon = false;
        if let Ok(trs) = def.Triggers() {
            let mut n = 0i32;
            let _ = trs.Count(&mut n);
            for j in 1..=n {
                let Ok(trig) = trs.get_Item(j) else { continue };
                let mut ty = TASK_TRIGGER_TYPE2(0);
                let mut on = VARIANT_BOOL::default();
                if trig.Type(&mut ty).is_ok() && ty == TASK_TRIGGER_LOGON && trig.Enabled(&mut on).is_ok() && on.as_bool() {
                    logon = true;
                    break;
                }
            }
        }
        Ok(Some(Found { enabled, path, args, highest, logon }))
    }
}

/// Tạo / ghi đè tác vụ từ XML (TASK_CREATE_OR_UPDATE: bật lại công tắc cũng sửa tác vụ bị tắt / bị sửa).
fn register_in(folder: &str, name: &str, xml: &str) -> Result<(), String> {
    let svc = tasks::connect()?;
    let f = create_folder(&svc, folder)?;
    let empty = VARIANT::default();
    unsafe { f.RegisterTask(&BSTR::from(name), &BSTR::from(xml), TASK_CREATE_OR_UPDATE.0, &empty, &empty, TASK_LOGON_INTERACTIVE_TOKEN, &empty) }
        .map(|_| ())
        .map_err(|e| util::win_err(&e))
}

/// Xoá tác vụ (không có = xong) rồi xoá thư mục nếu đã rỗng.
fn delete_in(folder: &str, name: &str) -> Result<(), String> {
    let svc = tasks::connect()?;
    let Some(f) = open_folder(&svc, folder)? else { return Ok(()) };
    match unsafe { f.DeleteTask(&BSTR::from(name), 0) } {
        Ok(()) => {}
        Err(e) if not_found(&e) => {}
        Err(e) => return Err(util::win_err(&e)),
    }
    drop_folder_if_empty(&svc, f, folder);
    Ok(())
}

// ---------------------------------------------------------------------------
// API cho commands.rs / agent_tools.rs / lib.rs

/// Trạng thái thật (đọc lại tác vụ) + có được bật / tắt không. Bản không có quyền Admin không đọc được thì `unknown`;
/// bản có quyền Admin mà vẫn lỗi (tác vụ hỏng / bị sửa tay, dịch vụ Task Scheduler không trả lời) thì `error` kèm lỗi, để
/// công tắc vẫn tạo lại (bật) hoặc xoá được tác vụ thay vì bị khoá.
pub fn get() -> Result<Info, String> {
    let sid = util::current_user_sid()?;
    let exe = this_exe().unwrap_or_default();
    let elevated = crate::is_elevated();
    let (state, found, error) = match read_in(FOLDER, &task_name(&sid)) {
        Ok(f) => (classify(f.as_ref(), &exe), f, String::new()),
        Err(e) if elevated => {
            util::log_line(&format!("Chạy app cùng Windows: không đọc được tác vụ: {e}"));
            ("error", None, tr!("app.err.autostart_read", e = e))
        }
        Err(_) => ("unknown", None, String::new()),
    };
    let reason = reason();
    Ok(Info {
        state,
        can_on: reason.is_empty(),
        can_off: elevated,
        reason,
        task: task_path(&sid),
        target: found.map(|f| f.target()).unwrap_or_default(),
        exe,
        error,
    })
}

/// Bật (tạo / sửa tác vụ, đọc lại phải là `on`) hoặc tắt (xoá tác vụ). Trả trạng thái mới.
pub fn set(on: bool) -> Result<Info, String> {
    let sid = util::current_user_sid()?;
    let name = task_name(&sid);
    if on {
        let exe = this_exe()?;
        let r = reason();
        if !r.is_empty() {
            return Err(reason_error(r, &exe));
        }
        let xml = task_xml(&exe, &sid, &tr!("app.autostart.task_desc"));
        if let Err(first) = register_in(FOLDER, &name, &xml) {
            // Tác vụ hỏng (chính nó cũng đọc không được, vd. bị sửa tay -> SCHED_E_INVALID_TASK_HASH) có thể không ghi đè
            // được bằng CREATE_OR_UPDATE: xoá rồi tạo lại MỘT lần. Tác vụ còn đọc được / chưa có thì giữ nguyên, báo lỗi.
            if read_in(FOLDER, &name).is_ok() {
                return Err(tr!("app.err.autostart_create", e = first));
            }
            delete_in(FOLDER, &name)
                .map_err(|_| first)
                .and_then(|_| register_in(FOLDER, &name, &xml))
                .map_err(|e| tr!("app.err.autostart_create", e = e))?;
        }
        let info = get()?;
        if info.state != "on" {
            return Err(tr!("app.err.autostart_verify"));
        }
        util::log_line(&format!("Chạy app cùng Windows: BẬT ({})", info.task));
        Ok(info)
    } else {
        if !crate::is_elevated() {
            return Err(tr!("errors.need_admin"));
        }
        delete_in(FOLDER, &name).map_err(|e| tr!("app.err.autostart_remove", e = e))?;
        util::log_line(&format!("Chạy app cùng Windows: TẮT ({})", task_path(&sid)));
        get()
    }
}

/// Xoá tác vụ `Autostart-S-*` của MỌI tài khoản (chỉ các tác vụ đó) rồi thư mục nếu đã rỗng. Trả số tác vụ đã xoá.
fn remove_all() -> Result<usize, String> {
    let svc = tasks::connect()?;
    let Some(f) = open_folder(&svc, FOLDER)? else { return Ok(0) };
    // lấy đủ tên trước khi xoá (xoá trong lúc duyệt làm lệch chỉ số)
    let mut names = Vec::new();
    unsafe {
        if let Ok(list) = f.GetTasks(TASK_ENUM_HIDDEN.0) {
            let n = list.Count().unwrap_or(0);
            for i in 1..=n {
                if let Ok(name) = list.get_Item(&tasks::vi4(i)).and_then(|t| t.Name()) {
                    let name = name.to_string();
                    if own_name(&name) {
                        names.push(name);
                    }
                }
            }
        }
    }
    let mut done = 0;
    let mut err = None;
    for n in &names {
        match unsafe { f.DeleteTask(&BSTR::from(n.as_str()), 0) } {
            Ok(()) => done += 1,
            Err(e) if not_found(&e) => {}
            Err(e) => err = Some(util::win_err(&e)),
        }
    }
    drop_folder_if_empty(&svc, f, FOLDER);
    match err {
        Some(e) => Err(e),
        None => Ok(done),
    }
}

/// `fomeg-windows-app.exe --autostart-remove` (bộ gỡ NSIS): xoá các tác vụ, tối đa 15 s. Hết giờ thì vẫn trả về – `run()`
/// kết thúc tiến trình dù luồng kia còn chờ, để bộ gỡ không bao giờ bị treo.
pub fn uninstall_cleanup() {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new().name("autostart-remove".into()).spawn(move || {
        let _ = tx.send(remove_all());
    });
    match rx.recv_timeout(REMOVE_LIMIT) {
        Ok(Ok(n)) => util::log_line(&format!("Gỡ app: đã xoá {n} tác vụ chạy cùng Windows.")),
        Ok(Err(e)) => util::log_line(&format!("Gỡ app: không xoá được tác vụ chạy cùng Windows: {e}")),
        Err(_) => util::log_line("Gỡ app: xoá tác vụ chạy cùng Windows quá 15 s, bỏ qua."),
    }
}

/// Một dòng cho model (tool `app_info`, không dịch): không bao giờ có SID, không so exe (MCP là exe khác).
pub fn summary() -> String {
    let Ok(sid) = util::current_user_sid() else { return "không đọc được".into() };
    match read_in(FOLDER, &task_name(&sid)) {
        Ok(None) => "tắt".into(),
        Ok(Some(f)) => format!(
            r"có tác vụ \{FOLDER}\{MODEL_NAME} ({}; chạy: {})",
            if f.enabled { "đang bật" } else { "đang bị tắt" },
            f.target()
        ),
        Err(e) if crate::is_elevated() => format!("không đọc được tác vụ ({e})"),
        Err(_) => "không đọc được (cần quyền Admin)".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Program Files\Vietnamese’s Ultimate W App\fomeg-windows-app.exe";
    const SID: &str = "S-1-5-21-1-2-3-1001";

    #[test]
    fn task_xml_has_what_a_tray_app_needs() {
        let x = task_xml(EXE, SID, "d");
        assert!(x.starts_with(r#"<Task version="1.2""#), "không có dòng khai báo XML");
        for part in [
            "<RunLevel>HighestAvailable</RunLevel>",
            "<LogonType>InteractiveToken</LogonType>",
            "<Delay>PT10S</Delay>",
            "<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>",
            "<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>",
            "<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>",
            "<AllowStartOnDemand>false</AllowStartOnDemand>",
            "<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>",
            "<Priority>4</Priority>",
            "<Arguments>--autostart</Arguments>",
            "<Description>d</Description>",
        ] {
            assert!(x.contains(part), "thiếu {part}");
        }
        assert!(x.contains(&format!("<Command>\"{EXE}\"</Command>")));
        assert!(x.contains(r"<WorkingDirectory>C:\Program Files\Vietnamese’s Ultimate W App</WorkingDirectory>"));
        assert_eq!(x.matches(&format!("<UserId>{SID}</UserId>")).count(), 2);
        assert!(!x.contains('%'), "hành động không được có biến môi trường");
    }

    #[test]
    fn task_xml_escapes_markup() {
        let x = task_xml(r"C:\A&B <x>\app.exe", SID, "a<b");
        assert!(x.contains(r"C:\A&amp;B &lt;x&gt;\app.exe"));
        assert!(x.contains("<Description>a&lt;b</Description>"));
        assert!(!x.contains("<x>"));
    }

    #[test]
    fn classify_reads_the_task_state() {
        let good = Found {
            enabled: true,
            path: format!("\"{}\"", EXE.to_uppercase()),
            args: "--autostart".into(),
            highest: true,
            logon: true,
        };
        assert_eq!(classify(None, EXE), "off");
        assert_eq!(classify(Some(&good), EXE), "on");
        assert_eq!(classify(Some(&Found { enabled: false, ..good.clone() }), EXE), "disabled");
        for bad in [
            Found { path: r"C:\Other\fomeg-windows-app.exe".into(), ..good.clone() },
            Found { args: String::new(), ..good.clone() },
            Found { args: "--autostart-remove".into(), ..good.clone() },
            Found { highest: false, ..good.clone() },
            Found { logon: false, ..good.clone() },
            Found { enabled: false, path: r"C:\Other\x.exe".into(), ..good.clone() },
        ] {
            assert_eq!(classify(Some(&bad), EXE), "changed", "{bad:?}");
        }
        assert_eq!(good.target(), format!("\"{}\" --autostart", EXE.to_uppercase()));
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
        assert!(same_exe(r"%ProgramFiles%\X\fomeg-windows-app.exe", &format!(r"{pf}\X\fomeg-windows-app.exe")));
        assert!(!same_exe("", EXE));
    }

    #[test]
    fn own_task_rule_is_strict() {
        let own = Item {
            kind: "Task".into(),
            key1: r"\FOMEG-WINDOWS-APP\".into(),
            key2: "Autostart-S-1-5-21-9".into(),
            file_path: r"C:\Program Files\X\fomeg-windows-app.exe".into(),
            ..Default::default()
        };
        assert!(is_own_task(&own));
        assert!(!is_own_task(&Item { kind: "Run".into(), ..own.clone() }));
        assert!(!is_own_task(&Item { key1: r"\Other\".into(), ..own.clone() }));
        assert!(!is_own_task(&Item { key2: "Updater".into(), ..own.clone() }));
        assert!(!is_own_task(&Item { file_path: r"C:\Program Files\X\evil.exe".into(), ..own.clone() }));
        assert_eq!(task_path("S-1-5-21-9"), r"\fomeg-windows-app\Autostart-S-1-5-21-9");
    }

    #[test]
    fn model_names_hide_the_sid_of_the_own_task_only() {
        let own = Item {
            kind: "Task".into(),
            name: "Autostart-S-1-5-21-1-2-3-1001".into(),
            key1: r"\fomeg-windows-app\".into(),
            key2: "Autostart-S-1-5-21-1-2-3-1001".into(),
            file_path: r"C:\Program Files\X\fomeg-windows-app.exe".into(),
            ..Default::default()
        };
        assert_eq!(model_name(&own), "Autostart-<SID>");
        // cùng tên nhưng không phải tác vụ của app (thư mục khác / exe khác): giữ tên thật để đề xuất tắt vẫn khớp
        let foreign = Item { key1: r"\Other\".into(), ..own.clone() };
        assert_eq!(model_name(&foreign), "Autostart-S-1-5-21-1-2-3-1001");
        let other_exe = Item { file_path: r"C:\Tools\x.exe".into(), ..own.clone() };
        assert_eq!(model_name(&other_exe), "Autostart-S-1-5-21-1-2-3-1001");
        let plain = Item { kind: "Run".into(), name: "OneDrive".into(), ..Default::default() };
        assert_eq!(model_name(&plain), "OneDrive");
    }

    #[test]
    fn env_scrub_names() {
        for n in [
            "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
            "webview2_additional_browser_arguments",
            "COR_PROFILER",
            "COR_ENABLE_PROFILING",
            "CORECLR_PROFILER_PATH_64",
            "DOTNET_STARTUP_HOOKS",
        ] {
            assert!(scrub_env_name(n), "{n}");
        }
        for n in ["PATH", "COMPUTERNAME", "CORE_COUNT", "windir", "DOTNET_ROOT"] {
            assert!(!scrub_env_name(n), "{n}");
        }
        // thư mục dữ liệu WebView2: đúng thư mục Tauri dùng theo identifier, không bao giờ rỗng
        let conf: serde_json::Value = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], super::super::migrate::NEW_WEBVIEW);
        let env = webview_env();
        assert!(env.iter().all(|(n, _)| scrub_env_name(n)));
        let data = &env.iter().find(|(n, _)| *n == "WEBVIEW2_USER_DATA_FOLDER").unwrap().1;
        assert!(Path::new(data).is_absolute() && Path::new(data).ends_with(super::super::migrate::NEW_WEBVIEW));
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
            assert!(inside(&r.join("App").join(APP_EXE), r));
        }
    }

    #[test]
    fn admin_only_refuses_user_and_odd_paths() {
        let tmp = std::env::temp_dir().join(format!("fomeg-autostart-{}.exe", std::process::id()));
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

    #[test]
    fn reason_is_refused_without_admin() {
        let r = reason();
        if cfg!(debug_assertions) {
            assert_eq!(r, "dev");
        } else if !crate::is_elevated() {
            assert_eq!(r, "not_admin");
        } else {
            // exe của test không nằm trong Program Files
            assert!(r == "insecure_path" || r == "other_user", "{r}");
        }
    }

    /// Chạy tay trong shell Admin: `cargo test --release --lib autostart -- --ignored --nocapture`. Tạo tác vụ ĐÃ TẮT (không bao
    /// giờ chạy) chạy cmd.exe trong thư mục thử `\fomeg-windows-app-test\`, đọc lại rồi xoá cả thư mục (cả khi test hỏng).
    #[test]
    #[ignore]
    fn register_read_delete_in_a_test_folder() {
        const TEST_FOLDER: &str = "fomeg-windows-app-test";
        struct Cleanup;
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = delete_in(TEST_FOLDER, "t");
            }
        }
        let cmd = util::system_dir().join("cmd.exe").to_string_lossy().into_owned();
        let sid = util::current_user_sid().unwrap();
        let on = "<AllowStartOnDemand>false</AllowStartOnDemand><Enabled>true</Enabled>";
        let xml = task_xml(&cmd, &sid, "test");
        assert!(xml.contains(on));
        let xml = xml.replace(on, "<AllowStartOnDemand>false</AllowStartOnDemand><Enabled>false</Enabled>");
        let _guard = Cleanup;
        register_in(TEST_FOLDER, "t", &xml).unwrap();
        let f = read_in(TEST_FOLDER, "t").unwrap().expect("đọc lại được tác vụ");
        println!("{f:?}");
        assert!(f.highest && f.logon && f.args == ARG);
        assert_eq!(classify(Some(&f), &cmd), "disabled");
        delete_in(TEST_FOLDER, "t").unwrap();
        assert_eq!(read_in(TEST_FOLDER, "t").unwrap(), None);
    }
}
