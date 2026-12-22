//! Tuỳ chọn giao diện đi cùng app khi mở lại bằng quyền Admin rồi trở về bản thường.
//!
//! Tuỳ chọn (ngôn ngữ, chủ đề, độ rộng cột, bố cục Tổng quan…) nằm trong localStorage của WebView2. Cửa sổ có quyền Admin không dùng dữ
//! liệu trình duyệt lưu trên đĩa của tài khoản: nó mở ở chế độ riêng tư (lib.rs) nên localStorage trống. Vì vậy bản đang đóng ghi tuỳ chọn
//! ra `ui_prefs.json`; bản mở sau đọc, xoá tệp và nạp lại trước khi trang chạy. Tệp chỉ là các cặp khoá – chuỗi, giao diện tự kiểm từng giá trị
//! như khi đọc localStorage.
use std::collections::BTreeMap;
use std::path::Path;

use super::{user_rights, util};

pub type Prefs = BTreeMap<String, String>;

const FILE: &str = "ui_prefs.json";
const MAX_KEYS: usize = 300;
const MAX_VALUE: usize = 64 * 1024;
/// Lựa chọn "không hỏi lại" không theo sang cửa sổ có quyền Admin: ở đó luôn hỏi trước khi đổi máy.
const ASK_AGAIN: [&str; 1] = ["proc:noAskKill"];

fn valid(key: &str, value: &str) -> bool {
    key.len() <= 80 && key.starts_with(|c: char| c.is_ascii_lowercase()) && key.bytes().all(|b| b.is_ascii_alphanumeric() || b":_.-".contains(&b)) && value.len() <= MAX_VALUE
}

fn clean(prefs: Prefs) -> Prefs {
    prefs.into_iter().filter(|(k, v)| valid(k, v)).take(MAX_KEYS).collect()
}

/// Bản đang chạy giao tuỳ chọn cho bản mở sau.
pub fn save(prefs: Prefs) {
    if let Some(d) = util::data_dir() {
        save_at(&d, prefs);
    }
}

fn save_at(dir: &Path, prefs: Prefs) {
    let r = serde_json::to_vec(&clean(prefs)).map_err(std::io::Error::other).and_then(|b| util::write_atomic(&dir.join(FILE), &b));
    if let Err(e) = r {
        util::log_line(&format!("Không giữ được tuỳ chọn giao diện cho lần mở sau: {e}"));
    }
}

/// Mở lại không thành: bản này chạy tiếp, tệp vừa ghi không còn dùng.
pub fn discard() {
    if let Some(d) = util::data_dir() {
        let _ = user_rights::remove_file(d.join(FILE));
    }
}

/// Lúc mở app: lấy tuỳ chọn bản trước để lại (đọc một lần rồi xoá tệp). `admin` = cửa sổ này có quyền Admin.
pub fn take(admin: bool) -> Prefs {
    util::data_dir().map(|d| take_at(&d, admin)).unwrap_or_default()
}

fn take_at(dir: &Path, admin: bool) -> Prefs {
    let p = dir.join(FILE);
    let Ok(b) = std::fs::read(&p) else { return Prefs::new() };
    let _ = user_rights::remove_file(&p);
    let mut prefs = clean(serde_json::from_slice(&b).unwrap_or_default());
    if admin {
        prefs.retain(|k, _| !ASK_AGAIN.contains(&k.as_str()));
    }
    prefs
}

/// Script chạy trước mọi mã của trang: đưa tuỳ chọn vào localStorage, một lần cho mỗi cửa sổ (tải lại trang không ghi đè thay đổi mới hơn).
pub fn script(prefs: &Prefs) -> Option<String> {
    if prefs.is_empty() {
        return None;
    }
    let json = serde_json::to_string(prefs).ok()?;
    Some(format!(
        "try{{if(!sessionStorage.getItem('prefs')){{sessionStorage.setItem('prefs','1');const p={json};for(const k in p)localStorage.setItem(k,p[k])}}}}catch(e){{console.error(e)}}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(v: &[(&str, &str)]) -> Prefs {
        v.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn handed_over_once() {
        let dir = std::env::temp_dir().join(format!("fomeg-prefs-{}", std::process::id()));
        let all = map(&[("theme", "light"), ("ui:locale", "\"en\""), ("proc:noAskKill", "true"), ("cols:procs", "{\"cpu\":80}")]);
        save_at(&dir, all.clone());
        assert_eq!(take_at(&dir, false), all);
        assert!(take_at(&dir, false).is_empty(), "chỉ dùng một lần");
        save_at(&dir, all);
        let admin = take_at(&dir, true);
        assert!(!admin.contains_key("proc:noAskKill") && admin["theme"] == "light");
        std::fs::write(dir.join(FILE), b"{not json").unwrap();
        assert!(take_at(&dir, false).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_plain_keys_and_sane_sizes() {
        let long = "x".repeat(MAX_VALUE + 1);
        let c = clean(map(&[("ui:a", "1"), ("__proto__", "{}"), ("Ui", "1"), ("a b", "1"), ("a'", "1"), ("", "1"), ("big", &long)]));
        assert_eq!(c, map(&[("ui:a", "1")]));
    }

    #[test]
    fn script_is_plain_data() {
        assert_eq!(script(&Prefs::new()), None);
        let s = script(&map(&[("theme", "'\"</script>\n")])).unwrap();
        assert!(s.contains(r#"const p={"theme":"'\"</script>\n"};"#), "{s}");
    }
}
