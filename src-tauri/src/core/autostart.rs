// Chạy app cùng Windows (Cài đặt → Windows → "Chạy app cùng Windows"): đăng nhập là app tự mở bằng quyền thường, nằm ẩn ở khay.
//
// Là một giá trị trong khoá Run của tài khoản (HKCU), như mọi app bình thường: `"<exe>" --autostart`. Khoá Run là nguồn sự thật duy
// nhất (giao diện không lưu tuỳ chọn): `get` đọc lại mỗi lần. Trang Khởi động và Task Manager thấy nó như mục khác và tắt được
// (StartupApproved) -> trạng thái `disabled`; bật công tắc thì xoá dấu tắt đó.
// Bộ gỡ NSIS xoá giá trị này (hooks.nsh). Tài khoản khác từng bật thì còn lại một mục trỏ tới tệp không có, Windows tự bỏ qua.
use std::path::Path;

use serde::Serialize;

use super::{elevate, registry, util, Item};
use crate::tr;

/// Tham số khi Windows tự mở app: cửa sổ nằm ẩn ở khay (lib.rs, tray.rs, main.js).
pub const ARG: &str = "--autostart";
/// Tên giá trị trong khoá Run (hooks.nsh và format.js::isOwnStart dùng cùng tên).
const VALUE: &str = "fomeg-windows-app";
const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// Windows không chạy lệnh Run dài hơn 260 ký tự.
const MAX_COMMAND: usize = 260;

/// Trạng thái gửi lên giao diện (docs/contract-v2.md, "Autostart").
#[derive(Serialize, Clone, Debug)]
pub struct Info {
    /// off | on | disabled | changed
    pub state: &'static str,
    pub can_on: bool,
    pub can_off: bool,
    /// "" | dev | other_user | long_path
    pub reason: &'static str,
    /// lệnh đang ghi trong khoá Run ("" khi chưa có)
    pub target: String,
    pub exe: String,
}

fn command(exe: &str) -> String {
    format!("\"{exe}\" {ARG}")
}

/// off (không có giá trị) | changed (chạy exe / tham số khác) | disabled (bị tắt ở trang Khởi động / Task Manager) | on.
/// `changed` thắng `disabled`: bật lại công tắc sửa được cả hai.
fn classify(cmd: Option<&str>, approved: bool, exe: &str) -> &'static str {
    let Some(cmd) = cmd else { return "off" };
    let p = util::exe_path(cmd);
    let same = !p.is_empty() && p.to_lowercase() == exe.to_lowercase() && cmd.split_whitespace().any(|a| a == ARG);
    match (same, approved) {
        (false, _) => "changed",
        (true, false) => "disabled",
        (true, true) => "on",
    }
}

/// Mục khởi động là mục "Chạy app cùng Windows" của chính app này (giống format.js::isOwnStart).
pub fn is_own(it: &Item) -> bool {
    it.kind == "Run"
        && it.key3.eq_ignore_ascii_case(RUN)
        && it.key2.eq_ignore_ascii_case(VALUE)
        && Path::new(&it.file_path).file_name().is_some_and(|n| n.eq_ignore_ascii_case("fomeg-windows-app.exe"))
}

/// Lý do bản app này không bật được ("" = được).
fn reason(exe: &str) -> &'static str {
    if cfg!(debug_assertions) {
        "dev" // bản dev nạp giao diện từ Vite :1420: tự mở sẽ là cửa sổ trắng
    } else if elevate::shell_user_differs() {
        "other_user" // HKCU của tiến trình này là của tài khoản khác
    } else if command(exe).encode_utf16().count() > MAX_COMMAND {
        "long_path"
    } else {
        ""
    }
}

fn reason_error(r: &str) -> String {
    match r {
        "dev" => tr!("app.err.autostart_dev"),
        "other_user" => tr!("app.err.autostart_other_user"),
        _ => tr!("app.err.autostart_long_path"),
    }
}

/// Đọc giá trị `name` của khoá `run`; None = chưa có. Không đọc được thì Err (không coi như chưa có).
fn read_at(run: &str, name: &str) -> Result<Option<String>, String> {
    let (root, sub) = registry::hive(run)?;
    match root.open_subkey(sub).and_then(|k| k.get_value::<String, _>(name)) {
        Ok(v) => Ok(Some(v)),
        Err(e) if util::reg_absent(&e) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Ghi lệnh và bỏ dấu "đã tắt", hoặc xoá cả hai.
fn write_at(run: &str, approved: &str, name: &str, cmd: Option<&str>) -> Result<(), String> {
    match cmd {
        Some(cmd) => {
            let (root, sub) = registry::hive(run)?;
            root.create_subkey(sub).and_then(|(k, _)| k.set_value(name, &cmd)).map_err(|e| e.to_string())?;
            registry::write_approved(approved, name, true)
        }
        None => {
            registry::delete_value(run, name)?;
            registry::delete_value(approved, name)
        }
    }
}

fn state_at(run: &str, approved: &str, name: &str, exe: &str) -> Result<(&'static str, String), String> {
    let cmd = read_at(run, name)?;
    let sub = approved.strip_prefix(r"HKCU\").unwrap_or(approved);
    let on = registry::approved_on("HKCU", sub, name);
    Ok((classify(cmd.as_deref(), on, exe), cmd.unwrap_or_default()))
}

fn this_exe() -> Result<String, String> {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).map_err(|e| e.to_string())
}

pub fn get() -> Result<Info, String> {
    let exe = this_exe()?;
    let (state, target) = state_at(RUN, APPROVED, VALUE, &exe).map_err(|e| tr!("app.err.autostart_read", e = e))?;
    let reason = reason(&exe);
    Ok(Info { state, can_on: reason.is_empty(), can_off: reason != "other_user", reason, target, exe })
}

/// Bật (ghi lệnh, đọc lại phải là `on`) hoặc tắt (xoá giá trị). Trả trạng thái mới.
pub fn set(on: bool) -> Result<Info, String> {
    let before = get()?;
    if on && !before.can_on || !on && !before.can_off {
        return Err(reason_error(before.reason));
    }
    let cmd = command(&before.exe);
    write_at(RUN, APPROVED, VALUE, on.then_some(cmd.as_str())).map_err(|e| tr!("app.err.autostart_write", e = e))?;
    let now = get()?;
    if now.state != if on { "on" } else { "off" } {
        return Err(tr!("app.err.autostart_verify"));
    }
    util::log_line(if on { "Chạy app cùng Windows: BẬT" } else { "Chạy app cùng Windows: TẮT" });
    Ok(now)
}

/// Một dòng cho model (tool `app_info`, không dịch). Không so exe (MCP là exe khác).
pub fn summary() -> String {
    match read_at(RUN, VALUE) {
        Ok(None) => "tắt".into(),
        Ok(Some(cmd)) => {
            let on = registry::approved_on("HKCU", APPROVED.trim_start_matches(r"HKCU\"), VALUE);
            format!("{} (mục Registry Run {VALUE} của tài khoản, chạy: {cmd})", if on { "bật" } else { "đang bị tắt ở trang Khởi động" })
        }
        Err(e) => format!("không đọc được ({e})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Program Files\Vietnamese’s Ultimate W App\fomeg-windows-app.exe";

    #[test]
    fn classify_reads_the_run_value() {
        let cmd = command(EXE);
        assert_eq!(cmd, format!("\"{EXE}\" --autostart"));
        assert_eq!(classify(None, true, EXE), "off");
        assert_eq!(classify(None, false, EXE), "off", "chỉ còn dấu tắt cũ");
        assert_eq!(classify(Some(&cmd), true, EXE), "on");
        assert_eq!(classify(Some(&cmd.to_uppercase().replace("--AUTOSTART", "--autostart")), true, EXE), "on");
        assert_eq!(classify(Some(&cmd), false, EXE), "disabled");
        for other in [format!("\"{EXE}\""), "\"D:\\cu\\fomeg-windows-app.exe\" --autostart".into(), String::new()] {
            assert_eq!(classify(Some(&other), true, EXE), "changed", "{other}");
            assert_eq!(classify(Some(&other), false, EXE), "changed", "{other}");
        }
    }

    #[test]
    fn own_item_rule_is_strict() {
        let own = Item { kind: "Run".into(), key2: VALUE.into(), key3: RUN.into(), file_path: EXE.into(), ..Default::default() };
        assert!(is_own(&own));
        for x in [
            Item { kind: "Task".into(), ..own.clone() },
            Item { key2: "OneDrive".into(), ..own.clone() },
            Item { key3: r"HKLM\Software\Microsoft\Windows\CurrentVersion\Run".into(), ..own.clone() },
            Item { file_path: r"C:\x\khac.exe".into(), ..own.clone() },
        ] {
            assert!(!is_own(&x));
        }
    }

    #[test]
    fn dev_builds_can_not_turn_it_on() {
        if cfg!(debug_assertions) {
            assert_eq!(reason(EXE), "dev");
            assert!(set(true).is_err());
        }
    }

    /// Ghi, tắt, bật lại, xoá trong khoá thử riêng (không đụng khoá Run thật).
    #[test]
    fn write_disable_enable_and_remove_in_a_test_key() {
        struct Clean(String);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).delete_subkey_all(&self.0);
            }
        }
        let base = Clean(format!(r"Software\fomeg-windows-app-test-{}", std::process::id()));
        let (run, app) = (format!(r"HKCU\{}\Run", base.0), format!(r"HKCU\{}\Approved", base.0));
        let state = || state_at(&run, &app, "x", EXE).unwrap().0;
        assert_eq!(state(), "off");
        write_at(&run, &app, "x", Some(&command(EXE))).unwrap();
        assert_eq!(state(), "on");
        registry::write_approved(&app, "x", false).unwrap();
        assert_eq!(state(), "disabled");
        write_at(&run, &app, "x", Some(&command(EXE))).unwrap();
        assert_eq!(state(), "on");
        write_at(&run, &app, "x", None).unwrap();
        assert_eq!(state(), "off");
        write_at(&run, &app, "x", None).unwrap(); // xoá lần nữa vẫn được
    }
}
