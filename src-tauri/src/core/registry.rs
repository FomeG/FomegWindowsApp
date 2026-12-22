use winreg::enums::{RegType, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, KEY_WRITE};
use winreg::types::FromRegValue;
use winreg::{RegKey, RegValue};

use super::util::exe_path;
use crate::tr;
use super::Item;

pub const AB: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
/// Nơi cất mục RunOnce / Policy đã tắt (tên giá trị = `<khoá gốc>|<tên>`). Mục của tài khoản nằm trong HKCU, mục của cả máy trong HKLM
/// để chỉ Admin sửa được nội dung sẽ ghi lại. Bản cũ của app cất hết trong HKCU: xem `Item::user_backup`.
pub const BACKUP_SUB: &str = r"Software\fomeg-windows-app\Disabled";
const WINLOGON: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
const PKG_BASE: &str =
    r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";

const RUN_DEFS: [(&str, &str, &str, &str); 3] = [
    ("HKCU", r"Software\Microsoft\Windows\CurrentVersion\Run", "Run", "startup.src.run_user"),
    ("HKLM", r"Software\Microsoft\Windows\CurrentVersion\Run", "Run", "startup.src.run_machine"),
    ("HKLM", r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run", "Run32", "startup.src.run_machine32"),
];

const MOVE_DEFS: [(&str, &str, &str); 4] = [
    ("HKCU", r"Software\Microsoft\Windows\CurrentVersion\RunOnce", "startup.src.runonce_user"),
    ("HKLM", r"Software\Microsoft\Windows\CurrentVersion\RunOnce", "startup.src.runonce_machine"),
    ("HKCU", r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\Run", "startup.src.policy_user"),
    ("HKLM", r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\Run", "startup.src.policy_machine"),
];

/// Khoá gốc của một mục RunOnce / Policy, chỉ nhận đúng 4 khoá trong MOVE_DEFS.
fn move_def(key: &str) -> Option<(&'static str, &'static str, &'static str)> {
    MOVE_DEFS.into_iter().find(|(h, sub, _)| key.eq_ignore_ascii_case(&format!(r"{h}\{sub}")))
}

/// Tách tên trong khoá backup thành (khoá gốc, tên giá trị). Bản đầu tiên của app ghi `HKCU:\…`.
fn split_backup(name: &str) -> Option<(String, String)> {
    let (key, value) = name.split_once('|')?;
    (!key.is_empty()).then(|| (key.replacen(r"HKCU:\", r"HKCU\", 1).replacen(r"HKLM:\", r"HKLM\", 1), value.to_string()))
}

fn root(h: &str) -> RegKey {
    RegKey::predef(if h == "HKCU" { HKEY_CURRENT_USER } else { HKEY_LOCAL_MACHINE })
}

pub fn hive(path: &str) -> Result<(RegKey, &str), String> {
    if let Some(r) = path.strip_prefix(r"HKCU\") {
        Ok((RegKey::predef(HKEY_CURRENT_USER), r))
    } else if let Some(r) = path.strip_prefix(r"HKLM\") {
        Ok((RegKey::predef(HKEY_LOCAL_MACHINE), r))
    } else {
        Err(tr!("startup.err.bad_reg_key", path = path))
    }
}

/// Các giá trị chuỗi của một khoá; `skipped` cộng thêm số giá trị không đọc được.
fn string_values(k: &RegKey, skipped: &mut usize) -> Vec<(String, String)> {
    let (values, n) = super::util::reg_values_full(k);
    *skipped += n;
    values
        .into_iter()
        .filter(|(n, _)| !n.is_empty())
        .map(|(n, v)| {
            let s = String::from_reg_value(&v).unwrap_or_default();
            (n, s)
        })
        .collect()
}

pub fn approved_on(h: &str, sub: &str, name: &str) -> bool {
    root(h)
        .open_subkey(sub)
        .and_then(|k| k.get_raw_value(name))
        .map(|v| v.bytes.first().is_none_or(|b| b & 1 == 0))
        .unwrap_or(true)
}

/// Registry Run + RunOnce/Policy + khoá backup + App Store (MSIX). Trả số giá trị không đọc được (không hiện được trên trang).
pub fn scan(out: &mut Vec<Item>) -> usize {
    let mut skipped = 0;
    for (h, sub, ab, label) in RUN_DEFS {
        let Ok(k) = root(h).open_subkey(sub) else { continue };
        let ab_sub = format!(r"{AB}\{ab}");
        for (n, cmd) in string_values(&k, &mut skipped) {
            out.push(Item {
                kind: "Run".into(),
                on: approved_on(h, &ab_sub, &n),
                source: tr!(label),
                file_path: exe_path(&cmd),
                command: cmd,
                key1: format!(r"{h}\{ab_sub}"),
                key3: format!(r"{h}\{sub}"),
                name: n.clone(),
                key2: n,
                ..Default::default()
            });
        }
    }

    for (h, sub, label) in MOVE_DEFS {
        let Ok(k) = root(h).open_subkey(sub) else { continue };
        for (n, cmd) in string_values(&k, &mut skipped) {
            out.push(Item {
                kind: "RegMove".into(),
                on: true,
                source: tr!(label),
                file_path: exe_path(&cmd),
                command: cmd,
                key1: format!(r"{h}\{sub}"),
                name: n.clone(),
                key2: n,
                ..Default::default()
            });
        }
    }

    for h in ["HKCU", "HKLM"] {
        let Ok(bk) = root(h).open_subkey(BACKUP_SUB) else { continue };
        for (bn, cmd) in string_values(&bk, &mut skipped) {
            let Some((orig, name)) = split_backup(&bn) else { continue };
            // khoá lạ vẫn hiện (cột Nguồn ghi tên khoá) nhưng không bật được: restore()
            let def = move_def(&orig);
            out.push(Item {
                kind: "RegMove".into(),
                on: false,
                source: def.map(|d| tr!(d.2)).unwrap_or_else(|| orig.clone()),
                file_path: exe_path(&cmd),
                command: cmd,
                user_backup: h == "HKCU" && def.is_some_and(|d| d.0 == "HKLM"),
                key1: orig,
                name: name.clone(),
                key2: name,
                key3: bn,
                ..Default::default()
            });
        }
    }

    scan_packaged(out);
    skipped
}

fn scan_packaged(out: &mut Vec<Item>) {
    let Ok(pk) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(PKG_BASE) else { return };
    for pkg in pk.enum_keys().filter_map(|r| r.ok()) {
        let Ok(pkk) = pk.open_subkey(&pkg) else { continue };
        for task in pkk.enum_keys().filter_map(|r| r.ok()) {
            let Ok(tk) = pkk.open_subkey(&task) else { continue };
            let Ok(st) = tk.get_value::<u32, _>("State") else { continue };
            let short = pkg.split('_').next().unwrap_or(&pkg).to_string();
            let is_ms = short.to_ascii_lowercase().starts_with("microsoft");
            let publisher = if is_ms {
                "Microsoft Corporation".to_string()
            } else {
                short.split('.').next().unwrap_or("").to_string()
            };
            out.push(Item {
                kind: "Packaged".into(),
                name: format!("{short} ({task})"),
                source: "App Store (MSIX)".into(),
                command: pkg.clone(),
                key1: format!(r"HKCU\{PKG_BASE}\{pkg}\{task}"),
                on: st == 2 || st == 4,
                publisher,
                is_ms,
                ..Default::default()
            });
        }
    }
}

/// Bật / tắt kiểu Task Manager một mục đang hiện trên trang: `key` phải là khoá StartupApproved.
pub fn set_approved(key: &str, name: &str, on: bool) -> Result<(), String> {
    if !under(hive(key)?.1, AB) {
        return Err(tr!("startup.err.bad_reg_key", path = key));
    }
    write_approved(key, name, on)
}

pub fn write_approved(key: &str, name: &str, on: bool) -> Result<(), String> {
    let (root, sub) = hive(key)?;
    let (k, _) = root.create_subkey(sub).map_err(reg_err)?;
    let mut bytes = vec![0u8; 12];
    bytes[0] = if on { 2 } else { 3 };
    // .into(): winreg 0.55 dùng Vec<u8>, 0.56+ dùng Cow<[u8]> – chạy được với cả hai
    #[allow(clippy::useless_conversion)]
    let bytes = bytes.into();
    k.set_raw_value(name, &RegValue { bytes, vtype: RegType::REG_BINARY }).map_err(reg_err)
}

/// Xoá một giá trị; không có sẵn = xong.
pub fn delete_value(key: &str, name: &str) -> Result<(), String> {
    let (root, sub) = hive(key)?;
    match root.open_subkey_with_flags(sub, KEY_SET_VALUE).and_then(|k| k.delete_value(name)) {
        Err(e) if !super::util::reg_absent(&e) => Err(reg_err(e)),
        _ => Ok(()),
    }
}

/// `sub` nằm trong khoá `parent`.
fn under(sub: &str, parent: &str) -> bool {
    sub.get(..parent.len()).is_some_and(|p| p.eq_ignore_ascii_case(parent)) && sub[parent.len()..].starts_with('\\')
}

/// Tắt mục RunOnce / Policy: cất giá trị vào khoá backup của đúng nhánh. Trả tên trong khoá backup (key3).
pub fn stash(it: &Item) -> Result<String, String> {
    let (h, sub, _) = move_def(&it.key1).ok_or_else(|| tr!("startup.err.bad_reg_key", path = it.key1.as_str()))?;
    let name = format!(r"{h}\{sub}|{}", it.key2);
    move_value((h, sub, &it.key2), (h, BACKUP_SUB, &name), &it.command)?;
    Ok(name)
}

/// Bật lại mục RunOnce / Policy: đưa giá trị về khoá gốc. Khoá gốc lấy từ chính bản sao và phải là một trong 4 khoá đã biết.
pub fn restore(it: &Item) -> Result<(), String> {
    let (orig, name) = split_backup(&it.key3).unwrap_or_else(|| (it.key1.clone(), it.key2.clone()));
    let def = move_def(&orig).filter(|_| orig.eq_ignore_ascii_case(&it.key1) && name == it.key2);
    let (h, sub, _) = def.ok_or_else(|| tr!("startup.err.unknown_key", path = orig.as_str()))?;
    let from = if h == "HKCU" || it.user_backup { "HKCU" } else { "HKLM" };
    let backup = if it.key3.is_empty() { format!(r"{h}\{sub}|{name}") } else { it.key3.clone() };
    move_value((from, BACKUP_SUB, &backup), (h, sub, &name), &it.command)
}

/// Dời một giá trị (nhánh, khoá, tên). `shown` = lệnh đang hiện trên trang: giá trị thật đã khác thì không làm gì. Chỗ đến đã có giá trị
/// cùng tên mà nội dung khác thì từ chối, không ghi đè.
fn move_value(from: (&str, &str, &str), to: (&str, &str, &str), shown: &str) -> Result<(), String> {
    let src = root(from.0).open_subkey_with_flags(from.1, KEY_READ | KEY_WRITE).map_err(reg_err)?;
    let val = src.get_raw_value(from.2).map_err(reg_err)?;
    if String::from_reg_value(&val).unwrap_or_default() != shown {
        return Err(tr!("startup.err.changed"));
    }
    let (dst, _) = root(to.0).create_subkey(to.1).map_err(reg_err)?;
    match dst.get_raw_value(to.2) {
        Ok(old) if old.vtype == val.vtype && old.bytes == val.bytes => {}
        Ok(old) => {
            let command = String::from_reg_value(&old).unwrap_or_default();
            return Err(tr!("startup.err.name_taken", key = format!(r"{}\{}", to.0, to.1), command = command));
        }
        Err(e) if super::util::reg_absent(&e) => dst.set_raw_value(to.2, &val).map_err(reg_err)?,
        Err(e) => return Err(reg_err(e)),
    }
    src.delete_value(from.2).map_err(reg_err)
}

pub fn set_packaged(key: &str, on: bool) -> Result<(), String> {
    let (root, sub) = hive(key)?;
    if !under(sub, PKG_BASE) {
        return Err(tr!("startup.err.bad_reg_key", path = key));
    }
    let k = root.open_subkey_with_flags(sub, KEY_SET_VALUE).map_err(reg_err)?;
    k.set_value("State", &(if on { 2u32 } else { 1u32 })).map_err(reg_err)
}

pub fn read_restart_apps() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(WINLOGON)
        .and_then(|k| k.get_value::<u32, _>("RestartApps"))
        .map(|v| v == 1)
        .unwrap_or(false)
}

pub fn set_restart_apps(on: bool) -> Result<(), String> {
    let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(WINLOGON).map_err(reg_err)?;
    k.set_value("RestartApps", &(if on { 1u32 } else { 0u32 })).map_err(reg_err)
}

pub fn set_regedit_last_key(key: &str) {
    let full = key.replacen(r"HKCU\", r"HKEY_CURRENT_USER\", 1).replacen(r"HKLM\", r"HKEY_LOCAL_MACHINE\", 1);
    if let Ok((k, _)) =
        RegKey::predef(HKEY_CURRENT_USER).create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Applets\Regedit")
    {
        let _ = k.set_value("LastKey", &format!(r"Computer\{full}"));
    }
}

fn reg_err(e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        tr!("errors.need_admin")
    } else {
        e.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONCE: &str = r"HKLM\Software\Microsoft\Windows\CurrentVersion\RunOnce";

    fn off(key1: &str, key3: &str) -> Item {
        Item { kind: "RegMove".into(), key1: key1.into(), key2: "x".into(), key3: key3.into(), command: "a.exe".into(), ..Default::default() }
    }

    #[test]
    fn only_known_keys_are_restored() {
        assert_eq!(move_def(&ONCE.to_lowercase()).unwrap().0, "HKLM");
        assert!(move_def(r"HKLM\Software\Microsoft\Windows\CurrentVersion\Run").is_none());
        assert!(move_def(&format!(r"{ONCE}\a")).is_none());
        assert_eq!(split_backup(r"HKCU:\A\B|n|m").unwrap(), (r"HKCU\A\B".to_string(), "n|m".to_string()));
        assert!(split_backup("|x").is_none() && split_backup("x").is_none());
        // khoá lạ, bản sao của mục khác, hoặc khoá gốc bị đổi trên đường đi: từ chối trước khi đụng registry
        let unknown = |r: Result<(), String>| r.unwrap_err() == tr!("startup.err.unknown_key", path = r"HKLM\Software\Other");
        assert!(unknown(restore(&off(r"HKLM\Software\Other", r"HKLM\Software\Other|x"))));
        assert!(unknown(restore(&off(ONCE, r"HKLM\Software\Other|x"))));
        assert!(restore(&off(ONCE, &format!("{ONCE}|other name"))).is_err());
        assert!(stash(&off(r"HKLM\Software\Other", "")).is_err());
        assert!(set_approved(r"HKCU\Software\Other", "x", true).is_err());
        assert!(set_approved(&format!(r"HKCU\{AB}Other\Run"), "x", true).is_err());
        assert!(set_packaged(r"HKCU\Software\Other", true).is_err());
    }

    #[test]
    fn moving_a_value_never_overwrites_another_one() {
        struct Clean(String);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = root("HKCU").delete_subkey_all(&self.0);
            }
        }
        let base = Clean(format!(r"Software\fomeg-windows-app-test-move-{}", std::process::id()));
        let (a, b) = (format!(r"{}\a", base.0), format!(r"{}\b", base.0));
        let ka = root("HKCU").create_subkey(&a).unwrap().0;
        let mv = |shown: &str| move_value(("HKCU", &a, "x"), ("HKCU", &b, "k|x"), shown);
        let get = |k: &str, n: &str| root("HKCU").open_subkey(k).and_then(|k| k.get_value::<String, _>(n)).ok();

        ka.set_value("x", &"one.exe").unwrap();
        assert_eq!(mv("other.exe").unwrap_err(), tr!("startup.err.changed"), "lệnh đã khác thứ đang hiện");
        mv("one.exe").unwrap();
        assert_eq!((get(&a, "x"), get(&b, "k|x").as_deref()), (None, Some("one.exe")));

        ka.set_value("x", &"two.exe").unwrap();
        assert!(mv("two.exe").unwrap_err().contains("one.exe"), "cho biết lệnh đang nằm ở chỗ đến");
        assert_eq!((get(&a, "x").as_deref(), get(&b, "k|x").as_deref()), (Some("two.exe"), Some("one.exe")), "cả hai còn nguyên");

        ka.set_value("x", &"one.exe").unwrap();
        mv("one.exe").unwrap(); // giống hệt: chỉ bỏ bản thừa
        assert_eq!((get(&a, "x"), get(&b, "k|x").as_deref()), (None, Some("one.exe")));
    }
}
