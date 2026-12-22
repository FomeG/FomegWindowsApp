// Những lần app bật / tắt mục khởi động và đổi kiểu khởi động của dịch vụ: "Thay đổi gần đây" + Hoàn tác ở trang Khởi động và Dịch vụ.
//
// Tệp nằm trong thư mục dữ liệu, chương trình khác của người dùng sửa được, nên chỉ giữ MÃ mục và trạng thái trước / sau, không giữ
// đường dẫn registry để ghi hay lệnh để chạy. Backend cũng không có lệnh "hoàn tác": giao diện tìm mục đó trong danh sách vừa quét
// rồi gọi đúng lệnh bật / tắt thường, nên mọi lần kiểm tra và câu hỏi vẫn như khi bấm tay (dịch vụ quan trọng vẫn bị từ chối).
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::{user_rights, util};
use crate::tr;

const FILE: &str = "changes.json";
/// Giữ chừng này lần gần nhất, và tổng cộng chừng này bước (một lần đổi hàng loạt có thể gồm vài trăm mục).
const MAX: usize = 100;
const MAX_STEPS: usize = 2000;
const MODES: [&str; 4] = ["auto", "delayed", "demand", "disabled"];

static WRITING: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Step {
    /// item = mục khởi động (`key` = `Item.id`, trạng thái on | off); svc = dịch vụ (`key` = tên, bản theo lần đăng nhập thì tên bản
    /// gốc; trạng thái = kiểu khởi động auto | delayed | demand | disabled)
    pub kind: String,
    pub key: String,
    pub before: String,
    pub after: String,
}

impl Step {
    /// Chỉ những mã app tự ghi; dòng lạ trong tệp thì bỏ qua.
    fn valid(&self) -> bool {
        let known: &[&str] = match self.kind.as_str() {
            "item" => &["on", "off"],
            "svc" => &MODES,
            _ => return false,
        };
        let state = |s: &str| known.contains(&s);
        !self.key.is_empty() && self.key.len() <= 2048 && self.before != self.after && state(&self.before) && state(&self.after)
    }
}

/// Một lần bấm (hoặc một lần xác nhận đề xuất của trợ lý), có thể gồm nhiều mục.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Change {
    pub id: u64,
    /// lúc đổi, ms từ 1970
    pub at: i64,
    pub steps: Vec<Step>,
}

/// Các bước của một lệnh đang chạy (nhiều luồng cùng thêm được); xong lệnh thì `save`.
#[derive(Default)]
pub struct Batch(Mutex<Vec<Step>>);

impl Batch {
    pub fn item(&self, id: &str, on: bool) {
        let s = |v: bool| if v { "on" } else { "off" };
        self.push("item", id, s(!on), s(on));
    }

    pub fn service(&self, name: &str, before: &str, after: &str) {
        self.push("svc", name, before, after);
    }

    fn push(&self, kind: &str, key: &str, before: &str, after: &str) {
        let step = Step { kind: kind.into(), key: key.into(), before: before.into(), after: after.into() };
        if step.valid() {
            util::lock(&self.0).push(step);
        }
    }

    /// Không ghi được thì chỉ mất dòng trong lịch sử: việc đã làm xong rồi, không báo lỗi.
    pub fn save(self) {
        let steps = self.0.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
        if steps.is_empty() {
            return;
        }
        if let Err(e) = file().and_then(|p| add_at(&p, steps, chrono::Local::now().timestamp_millis())) {
            util::log_line(&format!("Không ghi được lịch sử thay đổi: {e}"));
        }
    }
}

fn file() -> Result<PathBuf, String> {
    util::data_dir().map(|d| d.join(FILE)).ok_or_else(|| "LOCALAPPDATA".into())
}

fn read(p: &Path) -> std::io::Result<Vec<Change>> {
    let mut v: Vec<Change> = util::read_json(p)?;
    for c in &mut v {
        c.steps.retain(Step::valid);
    }
    v.retain(|c| !c.steps.is_empty());
    Ok(v)
}

fn add_at(p: &Path, steps: Vec<Step>, now: i64) -> Result<(), String> {
    let _one = util::lock(&WRITING);
    let mut v = read(p).map_err(|e| e.to_string())?;
    let id = v.iter().map(|c| c.id + 1).max().unwrap_or(0).max(now.max(0) as u64);
    v.push(Change { id, at: now, steps });
    let mut steps = 0;
    let keep = v.iter().rev().take(MAX).take_while(|c| {
        steps += c.steps.len();
        steps <= MAX_STEPS || steps == c.steps.len()
    });
    let keep = keep.count();
    v.drain(..v.len() - keep);
    let b = serde_json::to_vec(&v).map_err(|e| e.to_string())?;
    util::write_atomic(p, &b).map_err(|e| e.to_string())
}

/// Mới nhất trước.
pub fn list() -> Result<Vec<Change>, String> {
    let mut v = file().and_then(|p| read(&p).map_err(|e| e.to_string())).map_err(|e| tr!("startup.err.history", error = e))?;
    v.reverse();
    Ok(v)
}

pub fn clear() -> Result<(), String> {
    let _one = util::lock(&WRITING);
    let gone = |p: PathBuf| match user_rights::remove_file(p) {
        Err(e) if !util::absent(&e) => Err(e.to_string()),
        _ => Ok(()),
    };
    file().and_then(|p| gone(p.with_extension("json.bad")).and(gone(p))).map_err(|e| tr!("startup.err.history", error = e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let p = util::data_dir().unwrap().join("changes_test").join(name);
        let _ = std::fs::remove_file(&p);
        p
    }
    fn step(kind: &str, key: &str, before: &str, after: &str) -> Step {
        Step { kind: kind.into(), key: key.into(), before: before.into(), after: after.into() }
    }

    #[test]
    fn a_batch_keeps_only_real_changes() {
        let b = Batch::default();
        b.item("Run:hkcu|x", false);
        b.service("BITS", "delayed", "demand");
        b.service("BITS", "auto", "auto"); // không đổi gì
        b.service("Drv", "boot", "auto"); // không đặt lại được
        b.service("", "auto", "demand");
        let steps = b.0.into_inner().unwrap();
        assert_eq!(steps, [step("item", "Run:hkcu|x", "on", "off"), step("svc", "BITS", "delayed", "demand")]);
    }

    #[test]
    fn history_is_capped_and_ids_never_repeat() {
        let p = temp("cap.json");
        for i in 0..MAX as i64 + 5 {
            // đồng hồ bị chỉnh lùi giữa chừng
            add_at(&p, vec![step("item", &format!("Run:k|{i}"), "on", "off")], if i == 50 { 1 } else { 1000 + i / 3 }).unwrap();
        }
        let v = read(&p).unwrap();
        assert_eq!(v.len(), MAX);
        assert!(v.windows(2).all(|w| w[0].id < w[1].id));
        assert_eq!(v.last().unwrap().steps[0].key, format!("Run:k|{}", MAX + 4));

        let many = |n: usize| (0..n).map(|i| step("svc", &format!("s{i}"), "auto", "demand")).collect::<Vec<_>>();
        add_at(&p, many(MAX_STEPS - 10), 5000).unwrap();
        assert_eq!(read(&p).unwrap().len(), 11, "bỏ bớt lần cũ để tệp không phình");
        add_at(&p, many(MAX_STEPS + 1), 6000).unwrap();
        assert_eq!(read(&p).unwrap().len(), 1, "lần mới nhất thì luôn giữ");
    }

    #[test]
    fn strange_lines_in_the_file_are_dropped() {
        let p = temp("strange.json");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, r#"[{"id":1,"at":1,"steps":[{"kind":"svc","key":"A","before":"auto","after":"boot"},{"kind":"cmd","key":"x","before":"on","after":"off"}]},
            {"id":2,"at":2,"steps":[{"kind":"item","key":"Run:a|b","before":"on","after":"off"},{"kind":"item","key":"Run:a|c","before":"on","after":"on"}]}]"#).unwrap();
        let v = read(&p).unwrap();
        assert_eq!((v.len(), v[0].id, v[0].steps.len()), (1, 2, 1));
        std::fs::write(&p, "hỏng").unwrap();
        assert!(read(&p).unwrap().is_empty());
        add_at(&p, vec![step("item", "Run:a|b", "off", "on")], 3).unwrap();
        assert_eq!(read(&p).unwrap().len(), 1);
    }
}
