//! "Mở an toàn": lần trước app tắt đột ngột khi vừa mở thì lần này giao diện chưa quét gì, kiểm tra bản mới ngay và chờ người dùng bấm.
//! Không có bước này thì một lỗi làm sập app ở lần quét đầu tiên cũng chặn luôn đường nhận bản sửa lỗi.
//!
//! Dấu là tệp `starting` trong thư mục dữ liệu: có mặt trong 20 giây đầu sau khi mở và sau khi giao diện bắt đầu quét, xoá khi hết quãng đó
//! hoặc khi thoát bình thường. Còn dấu lúc mở = lần trước không sống qua quãng đó. Tắt máy hoặc bị kết thúc tác vụ đúng lúc ấy cũng để lại
//! dấu; khi đó người dùng chỉ phải bấm thêm một lần.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::util::{self, lock};
use super::user_rights;

const FILE: &str = "starting";
const SETTLE: Duration = Duration::from_secs(20);

static LAST_FAILED: AtomicBool = AtomicBool::new(false);
static CRASHED: AtomicBool = AtomicBool::new(false);
/// lúc hết quãng dễ sập; None = không có dấu nào đang đặt
static UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// Bản debug (chạy từ mã nguồn, hay bị tắt ngang) không đặt dấu.
fn marker() -> Option<PathBuf> {
    (!cfg!(debug_assertions)).then(util::data_dir).flatten().map(|d| d.join(FILE))
}

/// Đầu `run()`, khi đã chắc chắn đây là bản duy nhất.
pub fn begin() {
    let Some(p) = marker() else { return };
    if p.exists() {
        LAST_FAILED.store(true, Ordering::Relaxed);
        util::log_line("Lần trước app tắt đột ngột khi vừa mở: lần này chờ người dùng rồi mới quét.");
    }
    arm_at(p, SETTLE);
}

pub fn last_failed() -> bool {
    LAST_FAILED.load(Ordering::Relaxed)
}

/// Giao diện bắt đầu quét lần đầu: đặt dấu (lại) cho quãng này.
pub fn arm() {
    LAST_FAILED.store(false, Ordering::Relaxed);
    if let Some(p) = marker() {
        arm_at(p, SETTLE);
    }
}

fn arm_at(p: PathBuf, settle: Duration) {
    let mut until = lock(&UNTIL);
    let waiting = until.replace(Instant::now() + settle).is_some();
    if waiting {
        return; // luồng chờ đang chạy sẽ thấy hạn mới
    }
    if util::write_atomic(&p, env!("CARGO_PKG_VERSION").as_bytes()).is_err() {
        *until = None;
        return;
    }
    drop(until);
    std::thread::spawn(move || loop {
        let left = match *lock(&UNTIL) {
            Some(t) => t.saturating_duration_since(Instant::now()),
            None => return,
        };
        if !left.is_zero() {
            std::thread::sleep(left);
            continue;
        }
        clear(&p);
        return;
    });
}

/// Luồng cửa sổ vừa sập, hộp thoại báo lỗi có thể mở rất lâu: giữ dấu.
pub fn crashed() {
    CRASHED.store(true, Ordering::Relaxed);
}

/// App thoát bình thường.
pub fn settle() {
    if let Some(p) = marker() {
        clear(&p);
    }
}

fn clear(p: &Path) {
    let mut until = lock(&UNTIL);
    if until.take().is_some() && !CRASHED.load(Ordering::Relaxed) {
        let _ = user_rights::remove_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_goes_away_after_a_quiet_start_or_a_normal_exit() {
        let dir = std::env::temp_dir().join(format!("fomeg-start-{}", std::process::id()));
        let p = dir.join(FILE);
        let gone_in = |ms: u64| {
            let t0 = Instant::now();
            while p.exists() && t0.elapsed() < Duration::from_millis(ms) {
                std::thread::sleep(Duration::from_millis(10));
            }
            !p.exists()
        };
        arm_at(p.clone(), Duration::from_millis(150));
        assert!(p.exists());
        // đặt lại khi đang chờ thì dời hạn, không đẻ thêm luồng
        arm_at(p.clone(), Duration::from_millis(600));
        std::thread::sleep(Duration::from_millis(300));
        assert!(p.exists(), "hạn đã dời");
        assert!(gone_in(5000), "yên ổn thì tự hết");

        arm_at(p.clone(), Duration::from_secs(60));
        clear(&p);
        assert!(!p.exists(), "thoát bình thường");

        arm_at(p.clone(), Duration::from_millis(50));
        crashed();
        std::thread::sleep(Duration::from_millis(400));
        assert!(p.exists(), "sập thì dấu ở lại cho lần sau");
        CRASHED.store(false, Ordering::Relaxed);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
