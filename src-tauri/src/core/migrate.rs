// Chuyển dữ liệu từ tên cũ (quanlykhoidong / QuanLyKhoiDong, trước khi đổi tên thành fomeg-windows-app) sang tên mới.
// Chạy một lần lúc mở app, TRƯỚC khi tạo webview (thư mục dữ liệu WebView2 theo identifier). Lỗi -> bỏ qua, ghi log;
// không bao giờ xoá dữ liệu cũ khi chưa chép xong.
//  - %LOCALAPPDATA%\QuanLyKhoiDong        -> %LOCALAPPDATA%\fomeg-windows-app   (ai.json có khoá DPAPI, cache, lịch sử app, log)
//  - %LOCALAPPDATA%\com.quanlykhoidong.app -> %LOCALAPPDATA%\com.fomeg.windows-app (WebView2: chủ đề, ngôn ngữ, tuỳ chọn giao diện)
//  - HKCU\Software\QuanLyKhoiDong\Disabled -> HKCU\Software\fomeg-windows-app\Disabled (mục khởi động đã tắt – để bật lại được)
use std::fs;
use std::path::Path;

use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
use winreg::RegKey;

use super::util;

const OLD_DIR: &str = "QuanLyKhoiDong";
const OLD_WEBVIEW: &str = "com.quanlykhoidong.app";
pub(crate) const NEW_WEBVIEW: &str = "com.fomeg.windows-app";

/// Identifier lúc chạy = tên thư mục dữ liệu WebView2. Bản debug (`tauri dev`) có hồ sơ trình duyệt riêng: trang dev phục vụ
/// qua http://localhost, không dùng chung localStorage và bộ nhớ đệm với bản đã cài.
pub(crate) fn webview_id() -> &'static str {
    if cfg!(debug_assertions) {
        "com.fomeg.windows-app.dev"
    } else {
        NEW_WEBVIEW
    }
}
const OLD_REG: &str = r"Software\QuanLyKhoiDong";
const OLD_MCP: [&str; 2] = ["qlkd-mcp.exe", "qlkd-mcp.exe.old"];

pub fn run() {
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        let base = Path::new(&base);
        if let Some(new) = util::data_dir() {
            move_dir(&base.join(OLD_DIR), &new, true);
        }
        move_dir(&base.join(OLD_WEBVIEW), &base.join(NEW_WEBVIEW), false);
    }
    registry();
    super::env_vars::encrypt_old_history();
}

/// Đổi tên thư mục; không được (tệp đang mở, vd. MCP cũ đang chạy) thì chép từng tệp cấp 1. `data` = thư mục dữ liệu
/// của app: bỏ qua exe MCP cũ (app tự giải bản mới). Thư mục mới đã có -> không làm gì (đã chuyển rồi).
fn move_dir(old: &Path, new: &Path, data: bool) {
    if !old.is_dir() || new.exists() {
        return;
    }
    let Ok(_user) = super::user_rights::enter() else { return };
    if fs::rename(old, new).is_ok() {
        if data {
            for f in OLD_MCP {
                let _ = fs::remove_file(new.join(f));
            }
        }
        util::log_line(&format!("Đã chuyển {} -> {}", old.display(), new.display()));
        return;
    }
    if !data {
        // WebView2 khoá cả cây khi đang chạy; chép từng phần dễ hỏng hồ sơ -> để nguyên (chỉ mất tuỳ chọn giao diện)
        util::log_line(&format!("Không chuyển được {} (đang dùng)", old.display()));
        return;
    }
    let Ok(rd) = fs::read_dir(old) else { return };
    if fs::create_dir_all(new).is_err() {
        return;
    }
    for e in rd.flatten() {
        let name = e.file_name();
        if OLD_MCP.iter().any(|f| name.eq_ignore_ascii_case(f)) || !e.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let _ = fs::copy(e.path(), new.join(&name));
    }
    util::log_line(&format!("Đã chép dữ liệu từ {} (thư mục cũ còn lại, xoá được)", old.display()));
}

/// Chép các giá trị của HKCU\Software\QuanLyKhoiDong\Disabled sang khoá mới rồi mới xoá khoá cũ.
fn registry() {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(old) = hkcu.open_subkey_with_flags(format!(r"{OLD_REG}\Disabled"), KEY_READ) else { return };
    let Ok((new, _)) = hkcu.create_subkey(super::registry::BACKUP_SUB) else { return };
    let mut ok = true;
    let (values, skipped) = util::reg_values_full(&old);
    ok &= skipped == 0; // có giá trị không đọc được thì giữ lại khoá cũ
    for (name, value) in values {
        // giá trị trùng tên ở khoá mới (hiếm) -> giữ cái mới
        if new.get_raw_value(&name).is_err() && new.set_raw_value(&name, &value).is_err() {
            ok = false;
        }
    }
    drop(old);
    if ok {
        let _ = hkcu.delete_subkey_all(OLD_REG);
        util::log_line("Đã chuyển mục khởi động đã tắt sang khoá registry mới.");
    } else {
        util::log_line("Chưa chuyển hết mục khởi động đã tắt; giữ khoá registry cũ.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(p: &Path, text: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    /// Chuyển thư mục dữ liệu cũ: giữ đủ tệp, bỏ exe MCP cũ; đã có thư mục mới thì không đụng vào.
    #[test]
    fn old_data_moves_once_and_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("fomeg-migrate-{}", std::process::id()));
        let (old, new) = (dir.join("cu"), dir.join("moi"));
        let _ = fs::remove_dir_all(&dir);
        move_dir(&old, &new, true);
        assert!(!new.exists(), "không có gì để chuyển");

        write(&old.join("ai.json"), "cấu hình");
        write(&old.join("chats").join("a.chat"), "x");
        write(&old.join(OLD_MCP[0]), "exe cũ");
        move_dir(&old, &new, true);
        assert!(!old.exists() && !new.join(OLD_MCP[0]).exists());
        assert_eq!(fs::read_to_string(new.join("ai.json")).unwrap(), "cấu hình");
        assert!(new.join("chats").join("a.chat").is_file());

        write(&old.join("ai.json"), "bản khác");
        move_dir(&old, &new, true);
        assert_eq!(fs::read_to_string(new.join("ai.json")).unwrap(), "cấu hình", "thư mục mới đã có thì giữ nguyên");
        assert!(old.join("ai.json").is_file());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Có tệp đang mở nên không đổi tên được: dữ liệu của app thì chép từng tệp và để lại bản cũ, hồ sơ WebView2 thì để nguyên.
    #[test]
    fn data_in_use_is_copied_and_the_old_folder_stays() {
        let dir = std::env::temp_dir().join(format!("fomeg-migrate-khoa-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let old = dir.join("cu");
        write(&old.join("ai.json"), "cấu hình");
        write(&old.join(OLD_MCP[0]), "exe cũ");
        let held = fs::File::open(old.join(OLD_MCP[0])).unwrap();
        move_dir(&old, &dir.join("web"), false);
        assert!(!dir.join("web").exists() && old.join("ai.json").is_file());
        move_dir(&old, &dir.join("moi"), true);
        assert_eq!(fs::read_to_string(dir.join("moi").join("ai.json")).unwrap(), "cấu hình");
        assert!(old.join("ai.json").is_file() && !dir.join("moi").join(OLD_MCP[0]).exists());
        drop(held);
        fs::remove_dir_all(&dir).unwrap();
    }
}
