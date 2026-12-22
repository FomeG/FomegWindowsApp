// Dịch vụ do chính app này tắt (chuyển từ Tự động sang Thủ công / Tắt hẳn): trang Khởi động tiếp tục liệt kê chúng ở dạng "đã tắt"
// sau lần quét sau, để bật lại được ngay tại đó. Dịch vụ Thủ công của Microsoft vốn không hiện ở trang này (có cả trăm mục).
//
// Tệp chỉ chứa TÊN dịch vụ và chỉ quyết định hiện thêm dòng nào: chương trình khác sửa tệp thì cũng không đổi được dịch vụ nào.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::util;

static WRITING: Mutex<()> = Mutex::new(());

fn file() -> Option<PathBuf> {
    Some(util::data_dir()?.join("services_off.json"))
}

fn read(p: &Path) -> BTreeSet<String> {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok()).map(|v| v.into_iter().map(|n| n.to_lowercase()).collect()).unwrap_or_default()
}

/// Tên (chữ thường) các dịch vụ app đã tắt.
pub fn names() -> BTreeSet<String> {
    file().map(|p| read(&p)).unwrap_or_default()
}

/// Ghi nhớ `name` vừa bị app tắt (`off`) hoặc đã bật lại. Không ghi được tệp thì thôi: chỉ mất dòng "đã tắt" sau lần quét sau.
pub fn note(name: &str, off: bool) {
    if let Some(p) = file() {
        note_at(&p, name, off);
    }
}

fn note_at(p: &Path, name: &str, off: bool) {
    let _one = util::lock(&WRITING);
    let mut v = read(p);
    let name = name.to_lowercase();
    if if off { v.insert(name) } else { v.remove(&name) } {
        if let Ok(b) = serde_json::to_vec(&v) {
            let _ = util::write_atomic(p, &b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_until_switched_on_again() {
        let p = util::data_dir().unwrap().join("svc_off_test").join("x.json");
        let _ = std::fs::remove_file(&p);
        note_at(&p, "BITS", true);
        note_at(&p, "Fax", true);
        note_at(&p, "bits", true);
        assert_eq!(read(&p).into_iter().collect::<Vec<_>>(), ["bits", "fax"]);
        note_at(&p, "Bits", false);
        note_at(&p, "chưa-có", false);
        assert_eq!(read(&p).into_iter().collect::<Vec<_>>(), ["fax"]);
        std::fs::write(&p, "hỏng").unwrap();
        assert!(read(&p).is_empty());
        note_at(&p, "Fax", true);
        assert_eq!(read(&p).len(), 1);
    }
}
