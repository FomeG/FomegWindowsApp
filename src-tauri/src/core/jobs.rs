//! Việc đang chạy mà thoát app sẽ cắt ngang (xoá tệp, dọn dẹp, gỡ gói, đổi dịch vụ, chờ trình gỡ). "Thoát", nút đóng, "Cập nhật ngay" và
//! "Mở lại bằng quyền Admin" hỏi ở đây trước khi kết thúc app.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use super::apps;
use crate::tr;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Delete,
    Cleanup,
    Packages,
    Services,
    Restart,
}

static ACTIVE: Mutex<Vec<(u64, Kind)>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);

/// Giữ giá trị này trong lúc làm việc; bỏ đi là việc đã xong.
pub struct Job(u64);

pub fn start(kind: Kind) -> Job {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).push((id, kind));
    Job(id)
}

impl Drop for Job {
    fn drop(&mut self) {
        ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).retain(|j| j.0 != self.0);
    }
}

/// Tên (đã dịch) các việc đang chạy, mỗi loại một lần; None = không có việc nào.
pub fn busy() -> Option<String> {
    let mut kinds: Vec<Kind> = Vec::new();
    for (_, k) in ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        if !kinds.contains(k) {
            kinds.push(*k);
        }
    }
    let mut names: Vec<String> = kinds
        .into_iter()
        .map(|k| match k {
            Kind::Delete => tr!("app.job.delete"),
            Kind::Cleanup => tr!("app.job.cleanup"),
            Kind::Packages => tr!("app.job.packages"),
            Kind::Services => tr!("app.job.services"),
            Kind::Restart => tr!("app.job.restart"),
        })
        .collect();
    if let Some(name) = apps::running_name() {
        names.push(tr!("app.job.uninstall", name = name));
    }
    (!names.is_empty()).then(|| names.join(", "))
}

/// Có việc sẽ dừng giữa chừng nếu thoát (trình gỡ thì vẫn chạy tiếp một mình).
pub fn would_cut() -> bool {
    !ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
}

/// Err (đã dịch) khi còn việc đang chạy: chưa cập nhật / mở lại app được.
pub fn check() -> Result<(), String> {
    busy().map_or(Ok(()), |what| Err(tr!("app.err.busy", jobs = what)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_counts_until_it_is_dropped() {
        assert_eq!(busy(), None);
        let a = start(Kind::Delete);
        let b = start(Kind::Delete);
        let c = start(Kind::Cleanup);
        assert_eq!(busy().unwrap(), format!("{}, {}", tr!("app.job.delete"), tr!("app.job.cleanup")));
        drop((a, c));
        assert!(check().unwrap_err().contains(&tr!("app.job.delete")));
        // luồng chết giữa chừng cũng không để lại việc ma
        let _ = std::thread::spawn(move || {
            let _b = b;
            panic!("thử");
        })
        .join();
        assert_eq!(busy(), None);
    }
}
