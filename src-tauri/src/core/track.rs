//! Một mục khởi động / dịch vụ đang chạy ở (những) tiến trình nào: RAM của trang Khởi động, Dịch vụ, Tổng quan và công cụ của trợ lý.
use super::Item;

/// Chương trình của Windows chạy hộ thứ khác: cùng một exe cho nhiều việc nên không nhận ra được tiến trình của riêng một mục.
pub const GENERIC_HOSTS: &[&str] = &[
    "cmd.exe", "powershell.exe", "pwsh.exe", "rundll32.exe", "wscript.exe", "cscript.exe", "svchost.exe",
    "conhost.exe", "explorer.exe", "msiexec.exe", "mshta.exe", "dllhost.exe", "taskhostw.exe", "sc.exe",
];

#[derive(Debug, PartialEq)]
pub enum Matcher {
    /// Dịch vụ. `start` = lúc bắt đầu của tiến trình, lấy ở lần đo đầu tiên: Windows dùng lại PID, số đã sang chương trình khác thì
    /// không tính nữa.
    Pid { pid: u32, start: Option<i64> },
    /// exe (chữ thường); kể cả bản nằm trong thư mục phiên bản ngay bên dưới, xem `unversioned`
    Path(String),
    /// App Store: đoạn `\windowsapps\<tên gói>_`
    Prefix(String),
}

pub fn is_service(it: &Item) -> bool {
    matches!(it.kind.as_str(), "Service" | "Svc")
}

pub fn matcher(it: &Item) -> Option<Matcher> {
    match it.kind.as_str() {
        "Service" | "Svc" => (it.pid > 0).then_some(Matcher::Pid { pid: it.pid, start: None }),
        "Packaged" => {
            // tên gói không có `_`: giữ dấu này để "…WindowsTerminal" không khớp cả "…WindowsTerminalPreview"
            let p = it.command.split('_').next().unwrap_or("").to_lowercase();
            (!p.is_empty()).then(|| Matcher::Prefix(format!("\\windowsapps\\{p}_")))
        }
        _ => {
            let mut path = it.file_path.replace('/', "\\").to_lowercase();
            let (dir, leaf) = path.rsplit_once('\\').unwrap_or(("", &path));
            // trình mở của Squirrel: `…\Discord\Update.exe --processStart Discord.exe`
            if leaf == "update.exe" {
                if let Some(exe) = process_start(&it.command) {
                    path = format!("{dir}\\{exe}");
                }
            }
            let leaf = path.rsplit('\\').next().unwrap_or("");
            (!leaf.is_empty() && !GENERIC_HOSTS.contains(&leaf)).then_some(Matcher::Path(path))
        }
    }
}

/// Tên exe (chữ thường) sau tham số `--processStart`; chỉ nhận tên tệp trần.
fn process_start(command: &str) -> Option<String> {
    let lower = command.to_lowercase();
    let mut parts = lower.split_whitespace().skip_while(|p| p.trim_matches('"') != "--processstart").skip(1);
    let first = parts.next()?;
    // tên có dấu cách nằm trong ngoặc kép
    let name = match first.strip_prefix('"') {
        Some(_) => lower.split_once("--processstart")?.1.split('"').find(|s| s.ends_with(".exe"))?,
        None => first,
    };
    (name.ends_with(".exe") && !name.contains(['\\', '/', ':'])).then(|| name.to_owned())
}

/// Tên thư mục trông như phiên bản: có `số.số` (app-1.0.9275, Zalo-26.12.10, v4.3.12).
fn is_version_dir(name: &str) -> bool {
    let b = name.as_bytes();
    b.windows(3).any(|w| w[0].is_ascii_digit() && w[1] == b'.' && w[2].is_ascii_digit())
}

/// `…\zalo\zalo-26.12.10\zalo.exe` -> `…\zalo\zalo.exe`: nhiều app đăng ký khởi động bằng một exe mở hộ ở ngoài, còn app thật cùng tên
/// chạy trong thư mục phiên bản. None khi exe không nằm trong thư mục như vậy.
pub fn unversioned(exe: &str) -> Option<String> {
    let (dir, leaf) = exe.rsplit_once('\\')?;
    let (root, version) = dir.rsplit_once('\\')?;
    is_version_dir(version).then(|| format!("{root}\\{leaf}"))
}

/// `exe` (đường dẫn đủ, chữ thường) có phải chương trình của mục này không (dịch vụ thì so PID, không hỏi ở đây).
pub fn runs(it: &Item, exe: &str) -> bool {
    match matcher(it) {
        Some(Matcher::Path(p)) => p == exe || unversioned(exe).is_some_and(|x| x == p),
        Some(Matcher::Prefix(p)) => exe.contains(&p),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(file: &str, command: &str) -> Item {
        Item { kind: "Run".into(), file_path: file.into(), command: command.into(), ..Default::default() }
    }

    #[test]
    fn a_launcher_matches_the_app_in_its_version_folder() {
        let zalo = run(r"C:\Users\An\AppData\Local\Programs\Zalo\Zalo.exe", "");
        assert!(runs(&zalo, r"c:\users\an\appdata\local\programs\zalo\zalo.exe"));
        assert!(runs(&zalo, r"c:\users\an\appdata\local\programs\zalo\zalo-26.12.10\zalo.exe"));
        // tên khác, sâu hơn, hoặc thư mục không phải phiên bản: chương trình khác
        assert!(!runs(&zalo, r"c:\users\an\appdata\local\programs\zalo\zalo-26.12.10\helper.exe"));
        assert!(!runs(&zalo, r"c:\users\an\appdata\local\programs\zalo\zalo-26.12.10\bin\zalo.exe"));
        assert!(!runs(&zalo, r"c:\users\an\appdata\local\programs\zalo\plugins\zalo.exe"));
        assert_eq!(unversioned(r"c:\x\app-1.0.9275\x.exe").as_deref(), Some(r"c:\x\x.exe"));
        assert_eq!(unversioned(r"c:\x\v4\x.exe"), None);
        assert_eq!(unversioned("x.exe"), None);
    }

    #[test]
    fn squirrel_update_exe_stands_for_the_app_it_starts() {
        let dir = r"C:\Users\An\AppData\Local\Discord";
        let path = |command: &str| matcher(&run(&format!(r"{dir}\Update.exe"), command));
        let want = |leaf: &str| Some(Matcher::Path(format!(r"{}\{leaf}", dir.to_lowercase())));
        assert_eq!(path(&format!(r#""{dir}\Update.exe" --processStart Discord.exe"#)), want("discord.exe"));
        assert_eq!(path(&format!(r#"{dir}\Update.exe --processStart "Ten App.exe" --process-start-args "--minimized""#)), want("ten app.exe"));
        // tham số khác tên, hoặc thứ không phải tên tệp trần: giữ nguyên Update.exe
        assert_eq!(path(&format!(r#""{dir}\Update.exe" --processStartAndWait Discord.exe"#)), want("update.exe"));
        assert_eq!(path(&format!(r#""{dir}\Update.exe" --processStart ..\x.exe"#)), want("update.exe"));
        assert_eq!(path(&format!(r#""{dir}\Update.exe" --processStart"#)), want("update.exe"));
    }

    #[test]
    fn hosts_and_store_packages() {
        assert_eq!(matcher(&run(r"C:\Windows\System32\cmd.exe", "cmd /c x")), None);
        assert_eq!(matcher(&run("", "")), None);
        let store = Item { kind: "Packaged".into(), command: "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".into(), ..Default::default() };
        assert!(runs(&store, r"c:\program files\windowsapps\microsoft.windowsterminal_1.21_x64__8wekyb3d8bbwe\windowsterminal.exe"));
        assert!(!runs(&store, r"c:\program files\windowsapps\microsoft.windowsterminalpreview_1.22_x64__8wekyb3d8bbwe\windowsterminal.exe"));
        let svc = Item { kind: "Svc".into(), pid: 40, ..Default::default() };
        assert_eq!(matcher(&svc), Some(Matcher::Pid { pid: 40, start: None }));
    }
}
