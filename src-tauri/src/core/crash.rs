//! Khi mã của app gặp lỗi không lường trước (panic). Luồng phụ sập thì chỉ việc của nó hỏng: ghi log, báo lỗi, app chạy tiếp
//! (`caught`, `keep_alive`). Luồng cửa sổ sập thì không cứu được: ghi log.txt rồi hiện hộp thoại chỉ chỗ tệp log (bản release không có
//! console, không có hộp thoại thì cửa sổ chỉ biến mất) và kết thúc.
//! Chỗ nào có luồng khác đang chờ kết quả hay một bộ đếm thì phải dùng `caught` / giá trị có `Drop`: luồng sập không được để ai chờ mãi.
use std::cell::{Cell, RefCell};
use std::panic::PanicHookInfo;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use super::util;

thread_local! {
    /// đang ở trong bao nhiêu lớp `caught`
    static GUARDS: Cell<u32> = const { Cell::new(0) };
    /// lần sập trước của luồng này
    static LAST: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Ghi log tối đa chừng này lần sập mỗi lần mở app: một lỗi lặp lại ở từng thư mục không được làm đầy ổ.
const MAX_LOGGED: u32 = 100;

/// Chạy `f`; nó sập thì dừng ở đây (hook đã ghi log), không lan ra ngoài. None = đã sập.
pub fn caught<T>(f: impl FnOnce() -> T) -> Option<T> {
    struct Depth;
    impl Drop for Depth {
        fn drop(&mut self) {
            GUARDS.set(GUARDS.get() - 1);
        }
    }
    GUARDS.set(GUARDS.get() + 1);
    let _depth = Depth;
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok()
}

/// Chạy một vòng lặp phải sống cùng app. Nó sập thì gọi `rest` để nghỉ rồi chạy lại từ đầu; sập liên tiếp thì nghỉ lâu dần, tới 1 phút.
pub fn keep_alive<T>(mut run: impl FnMut() -> T, mut rest: impl FnMut(Duration)) -> T {
    const LONGEST: Duration = Duration::from_secs(60);
    let mut pause = Duration::from_secs(1);
    loop {
        let t0 = Instant::now();
        if let Some(done) = caught(&mut run) {
            return done;
        }
        if t0.elapsed() > LONGEST {
            pause = Duration::from_secs(1); // đã chạy ổn một lúc
        }
        rest(pause);
        pause = (pause * 2).min(LONGEST);
    }
}

/// Gọi đầu `run()` ở luồng cửa sổ, trước khi có luồng nào. `quiet` = lúc này không nên hiện hộp thoại (app mở cùng Windows, đang ẩn ở khay).
pub fn install(quiet: fn() -> bool) {
    let window: ThreadId = std::thread::current().id();
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default(info);
        let mut text = describe(info);
        // thẳng vào thư mục dữ liệu, không qua log_line: khoá LOG_DIR có thể đang bị chính luồng này giữ
        static LOGGED: AtomicU32 = AtomicU32::new(0);
        let n = LOGGED.fetch_add(1, Ordering::Relaxed);
        let more = if n + 1 == MAX_LOGGED { " (các lần sau không ghi nữa)" } else { "" };
        let log = util::data_dir().filter(|d| n < MAX_LOGGED && util::append_log(d, &format!("[SẬP] {text}{more}")));
        let last = LAST.replace(text.clone());
        let what = info.payload_as_str().unwrap_or("");
        if !fatal(std::thread::current().id() == window, GUARDS.get() > 0, what) {
            return;
        }
        // luồng khác cũng sập trong lúc hộp thoại đang mở: chờ, để người dùng đọc xong hộp thoại
        static FIRST: AtomicBool = AtomicBool::new(true);
        if !FIRST.swap(false, Ordering::SeqCst) {
            loop {
                std::thread::park();
            }
        }
        if unstoppable(what) && !last.is_empty() {
            text = last; // lần sập đầu mới là nguyên nhân
        }
        if !cfg!(test) {
            super::start_guard::crashed();
            if !quiet() {
                show(&text, log.map(|d| d.join("log.txt").to_string_lossy().into_owned()));
            }
            std::process::abort();
        }
    }));
}

/// Rust không cho panic đi qua hàm do Windows gọi, hay sập tiếp trong lúc đang dọn dẹp lần trước: tiến trình kết thúc dù có `caught`.
fn unstoppable(what: &str) -> bool {
    what.contains("cannot unwind") || what.contains("in a destructor during cleanup")
}

/// Lần sập này có kết thúc app không.
fn fatal(window: bool, guarded: bool, what: &str) -> bool {
    unstoppable(what) || (window && !guarded)
}

fn describe(info: &PanicHookInfo) -> String {
    let what = info.payload_as_str().unwrap_or("?");
    let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
    let thread = std::thread::current();
    format!("v{} luồng {} tại {at}: {}", env!("CARGO_PKG_VERSION"), thread.name().unwrap_or("?"), util::ellipsis(what, 600))
}

/// Cả hai ngôn ngữ: sập ngay lúc mở thì giao diện chưa kịp báo đang dùng ngôn ngữ nào.
fn show(text: &str, log: Option<String>) {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MB_TOPMOST};
    let mut m = String::new();
    for l in ["vi", "en"] {
        m.push_str(&rust_i18n::t!("app.crash.body", locale = l));
        if let Some(p) = &log {
            m.push(' ');
            m.push_str(&rust_i18n::t!("app.crash.log", locale = l, path = p));
        }
        m.push_str("\n\n");
    }
    m.push_str(text);
    let m = util::wide(&m);
    unsafe { MessageBoxW(None, PCWSTR(m.as_ptr()), w!("Vietnamese's Ultimate W App"), MB_OK | MB_ICONERROR | MB_SETFOREGROUND | MB_TOPMOST) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_is_written_to_the_log() {
        install(|| true);
        let mark = format!("thử sập {}", std::process::id());
        let m = mark.clone();
        let _ = std::thread::Builder::new().name("thu-sap".into()).spawn(move || panic!("{m}")).unwrap().join();
        let log = std::fs::read_to_string(util::data_dir().unwrap().join("log.txt")).unwrap();
        let line = log.lines().rfind(|l| l.contains(&mark)).expect("có dòng log");
        assert!(line.contains("[SẬP] v") && line.contains("luồng thu-sap") && line.contains("crash.rs:"), "{line}");
    }

    #[test]
    fn only_an_uncaught_panic_of_the_window_ends_the_app() {
        assert!(fatal(true, false, "index out of bounds"));
        assert!(!fatal(true, true, "index out of bounds"));
        assert!(!fatal(false, false, "index out of bounds"));
        assert!(fatal(false, true, "panic in a function that cannot unwind"));
    }

    #[test]
    fn a_caught_panic_stops_there() {
        assert_eq!(caught(|| 7), Some(7));
        assert_eq!(caught(|| if GUARDS.get() == 1 { panic!("thử") } else { 0 }), None);
        assert_eq!(GUARDS.get(), 0, "ra khỏi lớp chặn");
    }

    #[test]
    fn a_loop_that_crashes_starts_again_after_longer_and_longer_rests() {
        let (mut runs, mut rests) = (0, Vec::new());
        let r = keep_alive(
            || {
                runs += 1;
                assert!(runs > 8, "thử sập lần {runs}");
                runs
            },
            |d| rests.push(d.as_secs()),
        );
        assert_eq!((r, rests), (9, vec![1, 2, 4, 8, 16, 32, 60, 60]));
    }
}
