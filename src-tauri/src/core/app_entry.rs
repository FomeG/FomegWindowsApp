// Bỏ một dòng khỏi danh sách ứng dụng của Windows khi trình gỡ của nó không còn (Programs and Features của Windows cũng đề nghị như vậy).
// Chỉ xoá khoá Uninstall của dòng đó, không đụng tệp nào của ứng dụng. Khoá được ghi ra một tệp .reg trong thư mục dữ liệu trước; không ghi
// được thì không xoá.
use std::fmt::Write;
use std::path::PathBuf;

use serde::Serialize;
use winreg::enums::{RegType, KEY_READ};
use winreg::RegKey;

use super::{apps, util};
use crate::tr;

/// Quyền DELETE của Windows (winreg không có hằng này).
const DELETE: u32 = 0x0001_0000;
const DIR: &str = "removed_entries";

#[derive(Serialize, Debug)]
pub struct Removed {
    pub name: String,
    /// tệp .reg để khôi phục
    pub backup: String,
}

/// `id` như trong danh sách. Đọc lại khoá và kiểm tra lại ngay lúc này: danh sách trên màn hình có thể đã cũ.
pub fn remove(id: &str) -> Result<Removed, String> {
    let (app, root_flags, key) = apps::find_entry(id).ok_or_else(|| tr!("apps.err.gone"))?;
    if app.broken != "gone" || !app.can_uninstall {
        return Err(tr!("apps.err.not_broken"));
    }
    let (hive, flags) = root_flags;
    let root = RegKey::predef(hive);
    // hỏi quyền xoá trước: app quyền thường thì báo ngay, không để lại tệp sao lưu thừa
    let parent = root.open_subkey_with_flags(apps::UNINSTALL, KEY_READ | DELETE | flags).map_err(util::reg_err)?;
    parent.open_subkey_with_flags(&key, KEY_READ | DELETE | flags).map_err(util::reg_err)?;

    let entry = parent.open_subkey_with_flags(&key, KEY_READ | flags).map_err(util::reg_err)?;
    let mut text = String::from("Windows Registry Editor Version 5.00\r\n");
    export(&entry, &app.key, 0, &mut text).map_err(|e| tr!("apps.err.entry_backup", e = e))?;
    let file = backup_file(&app.name).ok_or_else(|| tr!("apps.err.entry_backup", e = "LOCALAPPDATA"))?;
    let bytes: Vec<u8> = std::iter::once(0xFEFF).chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    util::write_atomic(&file, &bytes).map_err(|e| tr!("apps.err.entry_backup", e = e))?;

    drop(entry);
    parent.delete_subkey_all(&key).map_err(util::reg_err)?;
    apps::invalidate();
    Ok(Removed { name: app.name, backup: file.to_string_lossy().into_owned() })
}

fn backup_file(name: &str) -> Option<PathBuf> {
    let safe: String = name.chars().map(|c| if c.is_control() || r#"\/:*?"<>|."#.contains(c) { '_' } else { c }).take(60).collect();
    let now = chrono::Local::now().format("%Y%m%d-%H%M%S%3f");
    Some(util::data_dir()?.join(DIR).join(format!("{now} {}.reg", safe.trim())))
}

/// Ghi khoá `path` (tên đầy đủ, `HKEY_…\…`) và mọi khoá con theo định dạng .reg. Có thứ không đọc được thì báo lỗi, không ghi bản thiếu.
fn export(k: &RegKey, path: &str, depth: usize, out: &mut String) -> Result<(), String> {
    if depth > 16 {
        return Err("quá nhiều khoá con".into());
    }
    let (values, skipped) = util::reg_values_full(k);
    if skipped > 0 {
        return Err(format!("{skipped} giá trị không đọc được"));
    }
    let _ = write!(out, "\r\n[{path}]\r\n");
    for (name, v) in values {
        let name = if name.is_empty() { "@".to_owned() } else { format!("\"{}\"", escape(&name)) };
        let _ = write!(out, "{name}={}\r\n", value_text(v.vtype, &v.bytes));
    }
    let (subs, failed) = util::reg_keys_full(k);
    if let Some(e) = failed {
        return Err(e.to_string());
    }
    for sub in subs {
        let child = k.open_subkey_with_flags(&sub, KEY_READ).map_err(|e| e.to_string())?;
        export(&child, &format!(r"{path}\{sub}"), depth + 1, out)?;
    }
    Ok(())
}

fn escape(s: &str) -> String {
    s.replace('\\', r"\\").replace('"', "\\\"")
}

fn value_text(ty: RegType, bytes: &[u8]) -> String {
    if ty == RegType::REG_DWORD && bytes.len() == 4 {
        return format!("dword:{:08x}", u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
    }
    let (pairs, odd) = bytes.as_chunks::<2>();
    if ty == RegType::REG_SZ && odd.is_empty() {
        let units: Vec<u16> = pairs.iter().map(|b| u16::from_le_bytes(*b)).collect();
        // chuỗi thường: một số 0 ở cuối, không xuống dòng. Khác đi thì ghi nguyên các byte
        if let Some((0, body)) = units.split_last() {
            if let Some(s) = String::from_utf16(body).ok().filter(|s| !s.contains(['\0', '\r', '\n'])) {
                return format!("\"{}\"", escape(&s));
            }
        }
    }
    let hex = bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(",");
    if ty == RegType::REG_BINARY { format!("hex:{hex}") } else { format!("hex({:x}):{hex}", ty as u32) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_written_like_regedit() {
        let sz = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        assert_eq!(value_text(RegType::REG_SZ, &sz("C:\\a \"b\"\0")), r#""C:\\a \"b\"""#);
        assert_eq!(value_text(RegType::REG_SZ, &sz("\0")), "\"\"");
        assert_eq!(value_text(RegType::REG_SZ, &sz("a")), "hex(1):61,00", "thiếu số 0 ở cuối: giữ nguyên byte");
        assert_eq!(value_text(RegType::REG_SZ, &sz("a\nb\0")), "hex(1):61,00,0a,00,62,00,00,00");
        assert_eq!(value_text(RegType::REG_DWORD, &[1, 0, 0, 0xa0]), "dword:a0000001");
        assert_eq!(value_text(RegType::REG_BINARY, &[1, 255]), "hex:01,ff");
        assert_eq!(value_text(RegType::REG_BINARY, &[]), "hex:");
        assert_eq!(value_text(RegType::REG_EXPAND_SZ, &sz("%a%\0")), "hex(2):25,00,61,00,25,00,00,00");
        assert_eq!(value_text(RegType::REG_QWORD, &[1, 0, 0, 0, 0, 0, 0, 0]), "hex(b):01,00,00,00,00,00,00,00");
    }

    #[test]
    fn backup_names_are_valid_files() {
        let p = backup_file("Trò chơi: \"A/B\" v1.0 <beta>?").unwrap();
        let n = p.file_name().unwrap().to_string_lossy().into_owned();
        assert!(n.ends_with(" Trò chơi_ _A_B_ v1_0 _beta__.reg"), "{n}");
    }

    /// Khoá thử của chính bài test trong HKCU: bỏ khỏi danh sách, rồi nhập lại tệp .reg thì khoá trở lại y nguyên.
    #[test]
    fn machine_remove_and_restore_an_entry() {
        if crate::is_elevated() {
            return;
        }
        let hkcu = RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        let name = format!("fomeg-entry-test-{}", std::process::id());
        let path = format!(r"{}\{name}", apps::UNINSTALL);
        struct Clean(String);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = RegKey::predef(winreg::enums::HKEY_CURRENT_USER).delete_subkey_all(&self.0);
            }
        }
        let _clean = Clean(path.clone());
        let id = format!("w|u|{name}");
        let gone = std::env::temp_dir().join("fomeg khong co").join("uninstall.exe");
        let make = |cmd: &str| {
            let (k, _) = hkcu.create_subkey(&path).unwrap();
            k.set_value("DisplayName", &"Ứng dụng \"thử\"").unwrap();
            k.set_value("UninstallString", &cmd).unwrap();
            k.set_value("EstimatedSize", &123u32).unwrap();
            k.create_subkey(r"con\cháu").unwrap().0.set_value("", &r"C:\x\").unwrap();
        };
        // trình gỡ còn đó, hoặc không biết chắc: không xoá
        for cmd in [format!(r#""{}\cmd.exe" /c exit"#, util::system_dir().display()), r"Z:\khong-biet\uninstall".into()] {
            make(&cmd);
            assert!(remove(&id).is_err(), "{cmd}");
        }
        assert!(remove("w|u|").is_err() && remove(&format!(r"w|u|{name}\con")).is_err());

        make(&format!("\"{}\" /S", gone.display()));
        let before = { let k = hkcu.open_subkey(&path).unwrap(); let mut s = String::new(); export(&k, "K", 0, &mut s).unwrap(); s };
        assert_eq!(before.matches("\r\n[K").count(), 3);
        let r = remove(&id).unwrap();
        assert!(hkcu.open_subkey(&path).is_err_and(|e| util::reg_absent(&e)));
        assert!(remove(&id).is_err(), "đã bỏ rồi");
        let ok = std::process::Command::new(util::system_dir().join("reg.exe")).args(["import", &r.backup]).output().unwrap();
        assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stderr));
        let after = { let k = hkcu.open_subkey(&path).unwrap(); let mut s = String::new(); export(&k, "K", 0, &mut s).unwrap(); s };
        assert_eq!(before, after);
        let _ = std::fs::remove_file(&r.backup);
    }
}
