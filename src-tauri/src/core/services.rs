// Dịch vụ qua Service Control Manager API (thay cho Get-CimInstance + sc.exe).
use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::core::BOOL;
use windows::Win32::System::Services::*;

use super::util::{pwstr, wide, win_err};
use super::is_critical;
use crate::tr;

/// Cờ kiểu dịch vụ: bản Windows tạo riêng cho một lần đăng nhập (`cbdhsvc_ed6e0`, mất khi đăng xuất)…
const USER_COPY: u32 = 0x80;
/// …và bản gốc của nó (`cbdhsvc`): kiểu khởi động chỉ đổi lâu dài được ở đây.
const USER_TEMPLATE: u32 = 0x40;

// Mã lỗi Win32 cần phân biệt trước khi đổi ra chữ.
const ERR_INVALID_PARAMETER: u32 = 87;
const ERR_DEPENDENTS_RUNNING: u32 = 1051;
const ERR_ALREADY_RUNNING: u32 = 1056;
const ERR_CANNOT_ACCEPT_CTRL: u32 = 1061;
const ERR_NOT_ACTIVE: u32 = 1062;

/// Lỗi của một thao tác dịch vụ. `dependents`: chưa dừng được vì dịch vụ khác còn chạy nhờ nó (dừng cả nhóm thì thử lại sau).
#[derive(Debug)]
pub struct SvcErr {
    pub text: String,
    pub dependents: bool,
}

impl From<String> for SvcErr {
    fn from(text: String) -> Self {
        SvcErr { text, dependents: false }
    }
}

impl From<windows::core::Error> for SvcErr {
    fn from(e: windows::core::Error) -> Self {
        SvcErr { text: win_err(&e), dependents: code(&e) == ERR_DEPENDENTS_RUNNING }
    }
}

/// Mã lỗi Win32 của `e` (0 = lỗi loại khác).
fn code(e: &windows::core::Error) -> u32 {
    let hr = e.code().0 as u32;
    if hr >> 16 == 0x8007 { hr & 0xFFFF } else { 0 }
}

#[derive(Clone)]
pub struct SvcInfo {
    pub name: String,
    pub display: String,
    pub path: String,
    pub start_type: String,
    pub state: String,
    pub pid: u32,
    pub description: String,
    /// Tài khoản chạy dịch vụ (LocalSystem, NT AUTHORITY\LocalService…)
    pub account: String,
    /// Bản riêng của lần đăng nhập này: tên hiển thị, mô tả, kiểu khởi động ở trên là của bản gốc
    pub per_user: bool,
}

/// Tên bản gốc của một bản theo lần đăng nhập (bỏ đuôi `_xxxxx`). Chỉ dùng khi kiểu dịch vụ có cờ USER_COPY: dịch vụ thường cũng có thể
/// có tên dạng này.
pub fn template_name(name: &str) -> &str {
    name.rsplit_once('_').map(|(t, _)| t).filter(|t| !t.is_empty()).unwrap_or(name)
}

struct H(SC_HANDLE);
impl Drop for H {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

/// Bộ đệm căn lề 8 byte (các struct trả về chứa con trỏ).
struct Buf(Vec<u64>);
impl Buf {
    fn new(bytes: usize) -> Self {
        Buf(vec![0u64; bytes.div_ceil(8)])
    }
    fn bytes(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.0.as_mut_ptr() as *mut u8, self.0.len() * 8) }
    }
    fn ptr<T>(&self) -> *const T {
        self.0.as_ptr() as *const T
    }
    fn len(&self) -> usize {
        self.0.len() * 8
    }
}

fn scm(access: u32) -> Result<H, String> {
    unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), access).map(H).map_err(|e| win_err(&e)) }
}

fn open(m: &H, name: &str, access: u32) -> Result<H, String> {
    let w = wide(name);
    unsafe { OpenServiceW(m.0, PCWSTR(w.as_ptr()), access).map(H).map_err(|e| win_err(&e)) }
}

fn state_str(s: SERVICE_STATUS_CURRENT_STATE) -> &'static str {
    match s {
        SERVICE_RUNNING => "running",
        SERVICE_STOPPED => "stopped",
        SERVICE_START_PENDING => "starting",
        SERVICE_STOP_PENDING => "stopping",
        SERVICE_PAUSED => "paused",
        _ => "pending",
    }
}

fn start_str(t: SERVICE_START_TYPE, delayed: bool) -> &'static str {
    match t {
        SERVICE_AUTO_START => {
            if delayed {
                "delayed"
            } else {
                "auto"
            }
        }
        SERVICE_DEMAND_START => "demand",
        SERVICE_DISABLED => "disabled",
        SERVICE_BOOT_START => "boot",
        SERVICE_SYSTEM_START => "system",
        _ => "demand",
    }
}

/// Cấu hình của một dịch vụ đã mở.
#[derive(Default)]
struct Config {
    /// cờ kiểu dịch vụ (SERVICE_WIN32_*, USER_COPY…)
    kind: u32,
    display: String,
    path: String,
    start_type: String,
    description: String,
    account: String,
}

/// Cờ "khởi động trễ" (đọc được cả khi dịch vụ đang Thủ công / Tắt hẳn: Windows giữ nguyên cờ cho lần bật lại).
fn delayed_flag(h: &H, buf: &mut Buf) -> Option<bool> {
    let mut need = 0u32;
    unsafe {
        QueryServiceConfig2W(h.0, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, Some(buf.bytes()), &mut need).ok()?;
        Some((*buf.ptr::<SERVICE_DELAYED_AUTO_START_INFO>()).fDelayedAutostart.as_bool())
    }
}

fn query_config(h: &H, buf: &mut Buf) -> Config {
    let mut c = Config::default();
    let mut st = SERVICE_DEMAND_START;
    unsafe {
        let mut need = 0u32;
        let mut r = QueryServiceConfigW(h.0, Some(buf.ptr::<QUERY_SERVICE_CONFIGW>() as *mut _), buf.len() as u32, &mut need);
        if r.is_err() && need as usize > buf.len() {
            *buf = Buf::new(need as usize);
            r = QueryServiceConfigW(h.0, Some(buf.ptr::<QUERY_SERVICE_CONFIGW>() as *mut _), buf.len() as u32, &mut need);
        }
        if r.is_ok() {
            let q = &*buf.ptr::<QUERY_SERVICE_CONFIGW>();
            c.kind = q.dwServiceType.0;
            c.display = pwstr(q.lpDisplayName);
            c.path = pwstr(q.lpBinaryPathName);
            c.account = pwstr(q.lpServiceStartName);
            st = q.dwStartType;
        }
        let delayed = st == SERVICE_AUTO_START && delayed_flag(h, buf) == Some(true);
        c.start_type = start_str(st, delayed).to_string();
        let mut need = 0u32;
        let mut r = QueryServiceConfig2W(h.0, SERVICE_CONFIG_DESCRIPTION, Some(buf.bytes()), &mut need);
        if r.is_err() && need as usize > buf.len() {
            *buf = Buf::new(need as usize);
            r = QueryServiceConfig2W(h.0, SERVICE_CONFIG_DESCRIPTION, Some(buf.bytes()), &mut need);
        }
        if r.is_ok() {
            c.description = pwstr((*buf.ptr::<SERVICE_DESCRIPTIONW>()).lpDescription);
        }
    }
    c
}

/// Cấu hình để hiện của dịch vụ `name` (`own` = cấu hình của chính nó): bản theo lần đăng nhập lấy tên hiển thị, mô tả, kiểu khởi động
/// của bản gốc. Trả thêm: có phải bản theo lần đăng nhập không.
fn shown_config(m: &H, name: &str, mut own: Config, buf: &mut Buf) -> (Config, bool) {
    if own.kind & USER_COPY == 0 {
        return (own, false);
    }
    if let Ok(h) = open(m, template_name(name), SERVICE_QUERY_CONFIG) {
        let t = query_config(&h, buf);
        if t.kind & USER_TEMPLATE != 0 {
            own.start_type = t.start_type;
            if !t.display.is_empty() {
                own.display = t.display;
            }
            if !t.description.is_empty() {
                own.description = t.description;
            }
        }
    }
    (own, true)
}

/// Một lượt hỏi trạng thái mọi dịch vụ, chưa đọc cấu hình: (tên, tên hiển thị, trạng thái, PID).
fn enum_status(which: ENUM_SERVICE_STATE) -> Result<Vec<(String, String, &'static str, u32)>, String> {
    let m = scm(SC_MANAGER_ENUMERATE_SERVICE | SC_MANAGER_CONNECT)?;
    let mut raw = Vec::new();
    let mut buf = Buf::new(256 * 1024);
    let mut resume = 0u32;
    loop {
        let mut need = 0u32;
        let mut count = 0u32;
        let r = unsafe {
            EnumServicesStatusExW(
                m.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                which,
                Some(buf.bytes()),
                &mut need,
                &mut count,
                Some(&mut resume),
                PCWSTR::null(),
            )
        };
        let arr = unsafe { std::slice::from_raw_parts(buf.ptr::<ENUM_SERVICE_STATUS_PROCESSW>(), count as usize) };
        for s in arr {
            let p = s.ServiceStatusProcess;
            raw.push((
                pwstr(s.lpServiceName),
                pwstr(s.lpDisplayName),
                state_str(p.dwCurrentState),
                p.dwProcessId,
            ));
        }
        match r {
            Ok(()) => break,
            Err(e) if (e.code().0 as u32) & 0xFFFF == 234 => {
                if need as usize > buf.len() {
                    buf = Buf::new(need as usize);
                }
            }
            Err(e) => return Err(win_err(&e)),
        }
    }
    Ok(raw)
}

/// Dịch vụ đang chạy trong từng tiến trình: PID -> (tên, tên hiển thị). ~2 ms.
pub fn by_pid() -> Result<HashMap<u32, Vec<(String, String)>>, String> {
    let mut out: HashMap<u32, Vec<(String, String)>> = HashMap::new();
    for (name, display, _, pid) in enum_status(SERVICE_ACTIVE)? {
        if pid != 0 {
            out.entry(pid).or_default().push((name, display));
        }
    }
    Ok(out)
}

/// Mọi dịch vụ, và số dịch vụ không đọc được nên thiếu trong danh sách.
pub fn enumerate() -> Result<(Vec<SvcInfo>, usize), String> {
    let raw = enum_status(SERVICE_STATE_ALL)?;

    // Đọc cấu hình song song: mỗi dịch vụ cần 2-3 lời gọi RPC tới SCM.
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 8);
    let chunk = raw.len().div_ceil(threads).max(1);
    let mut out: Vec<SvcInfo> = Vec::with_capacity(raw.len());
    let total = raw.len();
    std::thread::scope(|sc| {
        let hs: Vec<_> = raw
            .chunks(chunk)
            .map(|part| {
                sc.spawn(move || {
                    let mut res = Vec::with_capacity(part.len());
                    let Ok(m) = scm(SC_MANAGER_CONNECT) else { return res };
                    let mut buf = Buf::new(8 * 1024);
                    for (name, display, state, pid) in part {
                        let own = match open(&m, name, SERVICE_QUERY_CONFIG) {
                            Ok(h) => query_config(&h, &mut buf),
                            Err(_) => Config { start_type: "demand".into(), ..Default::default() },
                        };
                        let (c, per_user) = shown_config(&m, name, own, &mut buf);
                        res.push(SvcInfo {
                            name: name.clone(),
                            display: if per_user && !c.display.is_empty() { c.display } else { display.clone() },
                            path: c.path,
                            start_type: c.start_type,
                            state: state.to_string(),
                            pid: *pid,
                            description: c.description,
                            account: c.account,
                            per_user,
                        });
                    }
                    res
                })
            })
            .collect();
        for h in hs {
            out.extend(h.join().unwrap_or_default());
        }
    });
    let missing = total - out.len();
    Ok((out, missing))
}

fn status(h: &H) -> Option<SERVICE_STATUS_PROCESS> {
    let mut buf = Buf::new(std::mem::size_of::<SERVICE_STATUS_PROCESS>() + 8);
    let mut need = 0u32;
    unsafe {
        QueryServiceStatusEx(h.0, SC_STATUS_PROCESS_INFO, Some(buf.bytes()), &mut need).ok()?;
        Some(*buf.ptr::<SERVICE_STATUS_PROCESS>())
    }
}

/// Trạng thái mới nhất của một dịch vụ.
pub fn query_one(name: &str) -> Result<SvcInfo, String> {
    let m = scm(SC_MANAGER_CONNECT)?;
    let h = open(&m, name, SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS)?;
    let mut buf = Buf::new(8 * 1024);
    let own = query_config(&h, &mut buf);
    let (c, per_user) = shown_config(&m, name, own, &mut buf);
    let (state, pid) = status(&h).map(|s| (state_str(s.dwCurrentState).to_string(), s.dwProcessId)).unwrap_or_default();
    Ok(SvcInfo {
        name: name.to_string(),
        display: if c.display.is_empty() { name.to_string() } else { c.display },
        path: c.path,
        start_type: c.start_type,
        state,
        pid,
        description: c.description,
        account: c.account,
        per_user,
    })
}

/// (trạng thái, PID) lúc này của từng dịch vụ, không đọc cấu hình; dịch vụ không đọc được thì không có trong kết quả.
pub fn states(names: &[String]) -> Result<Vec<(String, &'static str, u32)>, String> {
    let m = scm(SC_MANAGER_CONNECT)?;
    Ok(names
        .iter()
        .filter_map(|n| {
            let s = status(&open(&m, n, SERVICE_QUERY_STATUS).ok()?)?;
            Some((n.clone(), state_str(s.dwCurrentState), s.dwProcessId))
        })
        .collect())
}

fn set_start(h: &H, st: SERVICE_START_TYPE) -> windows::core::Result<()> {
    unsafe {
        ChangeServiceConfigW(
            h.0,
            ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
            st,
            SERVICE_ERROR(SERVICE_NO_CHANGE),
            PCWSTR::null(),
            PCWSTR::null(),
            None,
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
        )
    }
}

fn set_delayed(h: &H, on: bool) -> windows::core::Result<()> {
    let info = SERVICE_DELAYED_AUTO_START_INFO { fDelayedAutostart: BOOL::from(on) };
    unsafe { ChangeServiceConfig2W(h.0, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, Some(&info as *const _ as *const core::ffi::c_void)) }
}

/// mode: auto | delayed | demand | disabled
pub fn set_mode(name: &str, mode: &str) -> Result<(), String> {
    match mode {
        "auto" => change(name, SERVICE_AUTO_START, Some(false)),
        "delayed" => change(name, SERVICE_AUTO_START, Some(true)),
        "demand" => change(name, SERVICE_DEMAND_START, None),
        "disabled" => change(name, SERVICE_DISABLED, None),
        _ => Err(tr!("services.err.bad_mode", mode = mode)),
    }
}

/// Bật lại một dịch vụ: Tự động, giữ nguyên cờ trễ nên dịch vụ trước đó "Tự động (trễ)" trở lại đúng như cũ.
pub fn turn_on(name: &str) -> Result<(), String> {
    change(name, SERVICE_AUTO_START, None)
}

/// Driver cũng nằm trong danh sách của Service Control Manager; tắt nhầm một driver có thể làm Windows không mở được. Hai trang của app
/// không liệt kê chúng nên cũng không đổi, không chạy / dừng chúng. 0 = chưa đọc được kiểu.
fn is_driver(kind: u32) -> bool {
    kind != 0 && kind & SERVICE_WIN32.0 == 0
}

enum Act {
    Mode(SERVICE_START_TYPE),
    Start,
    Stop,
}

/// Dịch vụ Windows cần để chạy (`CRITICAL`): không hạ kiểu khởi động, không dừng. Hỏi trước khi mở dịch vụ.
fn guard(name: &str, act: Act) -> Result<(), String> {
    match act {
        Act::Mode(st) if st != SERVICE_AUTO_START && is_critical(name) => Err(tr!("services.err.critical_change")),
        Act::Stop if is_critical(name) => Err(tr!("services.err.critical_stop")),
        _ => Ok(()),
    }
}

/// Đổi kiểu khởi động; `delayed` = cờ trễ mong muốn (None = không đụng). Bản theo lần đăng nhập: đổi ở bản gốc, có hiệu lực với mọi
/// tài khoản từ lần đăng nhập sau (đổi ở bản đang chạy thì Windows từ chối, hoặc mất khi đăng xuất).
fn change(name: &str, st: SERVICE_START_TYPE, delayed: Option<bool>) -> Result<(), String> {
    guard(name, Act::Mode(st))?;
    let m = scm(SC_MANAGER_CONNECT)?;
    let mut buf = Buf::new(8 * 1024);
    let kind = query_config(&open(&m, name, SERVICE_QUERY_CONFIG)?, &mut buf).kind;
    if is_driver(kind) {
        return Err(tr!("services.err.driver"));
    }
    let copy = kind & USER_COPY != 0;
    let target = if copy { template_name(name) } else { name };
    guard(target, Act::Mode(st))?;
    let h = open(&m, target, SERVICE_CHANGE_CONFIG | SERVICE_QUERY_CONFIG)?;
    if copy && query_config(&h, &mut buf).kind & USER_TEMPLATE == 0 {
        return Err(tr!("services.err.not_found"));
    }
    // Cờ trễ trước, kiểu khởi động sau: dịch vụ thuộc một nhóm khởi động không được đặt trễ, biết ngay khi chưa đổi gì.
    let was = delayed_flag(&h, &mut buf);
    let flip = delayed.filter(|d| was != Some(*d));
    if let Some(d) = flip {
        if let Err(e) = set_delayed(&h, d) {
            if d && code(&e) == ERR_INVALID_PARAMETER {
                return Err(tr!("services.err.load_group"));
            }
            if d || was == Some(true) {
                return Err(win_err(&e));
            }
        }
    }
    if let Err(e) = set_start(&h, st) {
        if let (Some(_), Some(w)) = (flip, was) {
            let _ = set_delayed(&h, w);
        }
        return Err(win_err(&e));
    }
    if st == SERVICE_DISABLED {
        // tắt hẳn thì dừng luôn bản đang chạy (không dừng được cũng không sao: lần sau Windows không chạy nó nữa)
        if let Ok(h) = open(&m, name, SERVICE_STOP | SERVICE_QUERY_STATUS) {
            let mut s = SERVICE_STATUS::default();
            if unsafe { ControlService(h.0, SERVICE_CONTROL_STOP, &mut s) }.is_ok() {
                wait_stopped(&h, Duration::from_secs(2));
            }
        }
    }
    Ok(())
}

fn wait_stopped(h: &H, max: Duration) {
    let t0 = Instant::now();
    while t0.elapsed() < max && status(h).is_some_and(|s| s.dwCurrentState != SERVICE_STOPPED) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Chạy / dừng rồi chờ trạng thái ổn định (tối đa ~8 giây) – gọi trong luồng nền. Hết giờ mà vẫn đang chuyển trạng thái cũng là Ok:
/// trạng thái đọc lại sau đó nói rõ (starting / stopping).
pub fn control(name: &str, start: bool) -> Result<(), SvcErr> {
    guard(name, if start { Act::Start } else { Act::Stop })?;
    let m = scm(SC_MANAGER_CONNECT)?;
    if open(&m, name, SERVICE_QUERY_CONFIG).is_ok_and(|h| is_driver(query_config(&h, &mut Buf::new(8 * 1024)).kind)) {
        return Err(tr!("services.err.driver").into());
    }
    let h = open(&m, name, if start { SERVICE_START } else { SERVICE_STOP } | SERVICE_QUERY_STATUS)?;
    let state = || status(&h).map(|s| s.dwCurrentState);
    // lệnh chạy bị từ chối vì dịch vụ chưa dừng hẳn (đang dừng, tạm dừng…): dừng xong thì chạy lại một lần
    let mut again = false;
    if start {
        match unsafe { StartServiceW(h.0, None) } {
            Err(e) if code(&e) == ERR_ALREADY_RUNNING => again = true,
            r => r?,
        }
        if again && state() == Some(SERVICE_PAUSED) {
            let p = open(&m, name, SERVICE_PAUSE_CONTINUE)?;
            let mut s = SERVICE_STATUS::default();
            unsafe { ControlService(p.0, SERVICE_CONTROL_CONTINUE, &mut s) }?;
        }
    } else {
        let mut s = SERVICE_STATUS::default();
        match unsafe { ControlService(h.0, SERVICE_CONTROL_STOP, &mut s) } {
            Err(e) if code(&e) == ERR_NOT_ACTIVE => return Ok(()),
            Err(e) if code(&e) == ERR_CANNOT_ACCEPT_CTRL && state() == Some(SERVICE_STOP_PENDING) => {}
            r => r?,
        }
    }
    let target = if start { SERVICE_RUNNING } else { SERVICE_STOPPED };
    let t0 = Instant::now();
    let mut sent = t0;
    while t0.elapsed() < Duration::from_secs(8) {
        match state() {
            None => return Err(tr!("services.err.status_unknown").into()),
            Some(s) if s == target => return Ok(()),
            Some(SERVICE_STOPPED) if again => {
                again = false;
                sent = Instant::now();
                unsafe { StartServiceW(h.0, None) }?;
            }
            Some(SERVICE_STOPPED) if start && sent.elapsed() > Duration::from_millis(500) => {
                return Err(tr!("services.err.stopped_after_start").into());
            }
            _ => std::thread::sleep(Duration::from_millis(120)),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_user_names_lose_only_the_last_part() {
        assert_eq!(template_name("cbdhsvc_ed6e0"), "cbdhsvc");
        assert_eq!(template_name("My_Svc_1a2b3"), "My_Svc");
        assert_eq!(template_name("Spooler"), "Spooler");
        assert_eq!(template_name("_x"), "_x");
    }

    /// Dịch vụ quan trọng: chỉ được đặt Tự động và chạy, viết hoa thường thế nào cũng vậy. Dịch vụ khác thì tuỳ người dùng.
    #[test]
    fn critical_services_are_only_raised_or_started() {
        for name in crate::core::CRITICAL {
            for name in [name.to_string(), name.to_uppercase(), name.to_lowercase()] {
                assert!(guard(&name, Act::Mode(SERVICE_DEMAND_START)).is_err() && guard(&name, Act::Mode(SERVICE_DISABLED)).is_err() && guard(&name, Act::Stop).is_err(), "{name}");
                assert!(guard(&name, Act::Mode(SERVICE_AUTO_START)).is_ok() && guard(&name, Act::Start).is_ok(), "{name}");
            }
        }
        for name in ["Spooler", "RpcSsX", ""] {
            assert!(guard(name, Act::Mode(SERVICE_DISABLED)).is_ok() && guard(name, Act::Stop).is_ok(), "{name}");
        }
    }

    #[test]
    fn drivers_are_not_services() {
        assert!(is_driver(SERVICE_KERNEL_DRIVER.0) && is_driver(SERVICE_FILE_SYSTEM_DRIVER.0));
        assert!(![0, SERVICE_WIN32_OWN_PROCESS.0, SERVICE_WIN32_SHARE_PROCESS.0, 0x50, 0xE0, 0x110].into_iter().any(is_driver));
    }

    #[test]
    fn dependents_error_is_told_apart() {
        let e = |c: u32| windows::core::Error::from_hresult(windows::core::HRESULT((0x8007_0000 | c) as i32));
        assert!(SvcErr::from(e(ERR_DEPENDENTS_RUNNING)).dependents);
        assert!(!SvcErr::from(e(5)).dependents);
        assert_eq!(code(&windows::core::Error::from_hresult(windows::core::HRESULT(0x8000_4005u32 as i32))), 0);
    }

    /// Chỉ đọc: dịch vụ theo từng tài khoản hiện tên và kiểu khởi động của bản gốc; dịch vụ thường có tên `…_xxxxx` thì không bị nhầm.
    #[test]
    fn machine_per_user_services_show_their_template() {
        let (all, missing) = enumerate().unwrap();
        assert_eq!(missing, 0);
        for s in &all {
            // vài dịch vụ không cho tài khoản thường đọc
            let Ok(one) = query_one(&s.name) else { continue };
            assert_eq!((one.per_user, &one.start_type, &one.display), (s.per_user, &s.start_type, &s.display), "{}", s.name);
        }
        let users: Vec<_> = all.iter().filter(|s| s.per_user).collect();
        println!("{} / {} theo tài khoản: {:?}", users.len(), all.len(), users.iter().take(4).map(|s| (&s.name, &s.display, &s.start_type)).collect::<Vec<_>>());
        let sfx = |n: &str| n.rsplit_once('_').map(|(_, x)| format!("_{x}")).unwrap_or_default();
        assert!(users.iter().all(|s| !s.display.ends_with(&sfx(&s.name))), "tên hiển thị còn đuôi của lần đăng nhập");
        let names = vec!["EventLog".to_string(), "khong-co-dich-vu-nay".into()];
        let st = states(&names).unwrap();
        assert_eq!(st.len(), 1);
        assert_eq!((st[0].1, st[0].2 > 0), ("running", true));
    }

    /// Đổi thật trên một dịch vụ tạm do chính bài này tạo rồi xoá. Tạo dịch vụ cần quyền Admin nên chỉ chạy trên máy CI.
    #[test]
    fn machine_modes_on_a_temporary_service() {
        if std::env::var_os("CI").is_none() || !crate::is_elevated() {
            return;
        }
        struct Temp(H);
        impl Drop for Temp {
            fn drop(&mut self) {
                unsafe {
                    let _ = DeleteService(self.0 .0);
                }
            }
        }
        let make = |name: &str, group: Option<&str>| {
            let m = scm(SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE).unwrap();
            let (n, p) = (wide(name), wide(r"C:\Windows\System32\fomeg-khong-co.exe"));
            let g = group.map(wide);
            let g = g.as_ref().map_or(PCWSTR::null(), |g| PCWSTR(g.as_ptr()));
            let (n, p) = (PCWSTR(n.as_ptr()), PCWSTR(p.as_ptr()));
            let no = PCWSTR::null();
            Temp(H(unsafe { CreateServiceW(m.0, n, n, SERVICE_ALL_ACCESS, SERVICE_WIN32_OWN_PROCESS, SERVICE_DEMAND_START, SERVICE_ERROR_NORMAL, p, g, None, no, no, no) }.unwrap()))
        };
        let mode = |n: &str| query_one(n).unwrap().start_type;
        let a = format!("fomeg-test-{}", std::process::id());
        let _a = make(&a, None);
        assert_eq!(mode(&a), "demand");
        set_mode(&a, "delayed").unwrap();
        assert_eq!(mode(&a), "delayed");
        set_mode(&a, "demand").unwrap();
        turn_on(&a).unwrap();
        assert_eq!(mode(&a), "delayed", "bật lại giữ nguyên kiểu trễ");
        set_mode(&a, "auto").unwrap();
        assert_eq!(mode(&a), "auto");
        set_mode(&a, "disabled").unwrap();
        turn_on(&a).unwrap();
        assert_eq!(mode(&a), "auto");
        control(&a, false).unwrap(); // chưa chạy: dừng coi như xong

        // thuộc một nhóm khởi động: không đặt trễ được và phải còn nguyên kiểu cũ
        let b = format!("{a}-nhom");
        let _b = make(&b, Some("NetworkProvider"));
        assert_eq!(set_mode(&b, "delayed").unwrap_err(), tr!("services.err.load_group"));
        assert_eq!(mode(&b), "demand");
    }
}
