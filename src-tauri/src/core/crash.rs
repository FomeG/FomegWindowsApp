//! App sập (panic) phải để lại dấu vết: bản release không có console và `panic = "abort"`, nên không có hook này thì cửa sổ
//! chỉ biến mất. Hook ghi phiên bản, luồng, vị trí và lý do vào log.txt, rồi hiện hộp thoại chỉ chỗ tệp log.
use std::panic::PanicHookInfo;
use std::sync::atomic::{AtomicBool, Ordering};

use super::util;

/// Gọi đầu `run()`, trước khi có luồng nào. `quiet` = lúc này không nên hiện hộp thoại (app mở cùng Windows, đang ẩn ở khay).
pub fn install(quiet: fn() -> bool) {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default(info);
        // luồng khác cũng sập trong lúc hộp thoại đang mở: chỉ ghi log rồi chờ, để người dùng đọc xong hộp thoại
        static FIRST: AtomicBool = AtomicBool::new(true);
        let first = FIRST.swap(false, Ordering::SeqCst);
        let text = describe(info);
        // thẳng vào thư mục dữ liệu, không qua log_line: khoá LOG_DIR có thể đang bị chính luồng này giữ
        let log = util::data_dir().filter(|d| util::append_log(d, &format!("[SẬP] {text}")));
        // bản debug không abort: panic trong một lệnh chỉ làm lệnh đó lỗi, đã in ra console
        if !cfg!(panic = "abort") {
            return;
        }
        if !first {
            loop {
                std::thread::park();
            }
        }
        if !quiet() {
            show(&text, log.map(|d| d.join("log.txt").to_string_lossy().into_owned()));
        }
    }));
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
    #[test]
    fn a_panic_is_written_to_the_log() {
        super::install(|| true);
        let mark = format!("thử sập {}", std::process::id());
        let m = mark.clone();
        let _ = std::thread::Builder::new().name("thu-sap".into()).spawn(move || panic!("{m}")).unwrap().join();
        let log = std::fs::read_to_string(super::util::data_dir().unwrap().join("log.txt")).unwrap();
        let line = log.lines().rfind(|l| l.contains(&mark)).expect("có dòng log");
        assert!(line.contains("[SẬP] v") && line.contains("luồng thu-sap") && line.contains("crash.rs:"), "{line}");
    }
}
