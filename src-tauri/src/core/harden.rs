// Chuẩn bị tiến trình của bản release trước khi tạo cửa sổ: bỏ các biến môi trường của tài khoản có thể khiến app chạy quyền Admin
// nạp mã lạ, đặt sẵn thiết lập WebView2, nạp DLL từ System32. Bản dev bỏ qua (cần các biến đó để gỡ lỗi).
use std::path::Path;

use windows::Win32::UI::Shell::FOLDERID_LocalAppData;

use super::{folders, migrate, util};

/// Biến môi trường app chạy Admin phải bỏ qua: trình duyệt / tham số WebView2, profiler .NET, hook khởi động .NET.
pub fn scrub_env_name(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    ["WEBVIEW2_", "COR_", "CORECLR_"].iter().any(|p| n.starts_with(p)) || n == "DOTNET_STARTUP_HOOKS"
}

/// Gọi đầu `run()` ở bản release, khi chưa có luồng nào. Tác vụ đăng nhập (và lần mở lại sau khi cập nhật) đưa cho app
/// chạy Admin môi trường của TÀI KHOẢN, mà `HKCU\Environment` thì tài khoản thường sửa được: `WEBVIEW2_*` chọn trình duyệt /
/// tham số của WebView2 (vd. mở cổng gỡ lỗi), `COR_*` / `CORECLR_*` / `DOTNET_STARTUP_HOOKS` nạp mã vào mmc (Dịch vụ, Task
/// Scheduler), `windir` quyết định explorer.exe nào được mở (`util::windir`). Bỏ các biến đó và ghim `windir` / `SystemRoot`
/// về thư mục Windows thật.
pub fn harden_env() {
    let names: Vec<std::ffi::OsString> =
        std::env::vars_os().map(|(k, _)| k).filter(|k| scrub_env_name(&k.to_string_lossy())).collect();
    for k in names {
        std::env::remove_var(k);
    }
    if let Some(dir) = util::system_windows_dir() {
        std::env::set_var("windir", &dir);
        std::env::set_var("SystemRoot", &dir);
    }
    for (name, value) in webview_env() {
        std::env::set_var(name, value);
    }
    load_dlls_from_system32();
    // thư mục đang đứng là nơi người dùng mở app (vd. Downloads): chương trình app mở sẽ tìm tệp ở đó
    let _ = std::env::set_current_dir(util::system_dir());
}

/// Thiết lập WebView2 mặc định cho cửa sổ của app. Loader hỏi từng biến này trước, có biến (kể cả rỗng) thì dùng luôn chứ không đọc
/// thiết lập chung của tài khoản. Cửa sổ tạo xong thì `clear_webview_env` bỏ chúng đi để chương trình app mở không thừa hưởng.
fn webview_env() -> Vec<(&'static str, std::ffi::OsString)> {
    let mut v: Vec<(&'static str, std::ffi::OsString)> = vec![
        ("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", "".into()),
        ("WEBVIEW2_RELEASE_CHANNELS", "".into()),
        ("WEBVIEW2_CHANNEL_SEARCH_KIND", "0".into()),
        ("WEBVIEW2_RELEASE_CHANNEL_PREFERENCE", "0".into()),
        ("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", "".into()),
    ];
    // cùng thư mục Tauri dùng (chủ đề, tuỳ chọn giao diện nằm trong đó); không đọc được thì bỏ qua, KHÔNG để rỗng (= cạnh exe)
    if let Some(dir) = folders::known_folder(&FOLDERID_LocalAppData).filter(|d| !d.is_empty()) {
        v.push(("WEBVIEW2_USER_DATA_FOLDER", Path::new(&dir).join(migrate::webview_id()).into_os_string()));
    }
    v
}

/// Gọi khi cửa sổ đã tạo xong (đầu `setup` của Tauri).
pub fn clear_webview_env() {
    for (name, _) in webview_env() {
        std::env::remove_var(name);
    }
}

/// DLL mở bằng tên trần: không tìm trong thư mục đang đứng, và nạp sẵn uxtheme.dll (thư viện cửa sổ / menu mở bằng tên trần) từ
/// System32. DLL mà exe liên kết thẳng thì `/DEPENDENTLOADFLAG` trong build.rs lo. Không đổi thư mục tìm mặc định của cả tiến trình: tiện
/// ích menu chuột phải của chương trình khác cần nạp DLL nằm cạnh nó.
fn load_dlls_from_system32() {
    use windows::core::w;
    use windows::Win32::System::LibraryLoader::{LoadLibraryExW, SetDllDirectoryW, LOAD_LIBRARY_SEARCH_SYSTEM32};
    unsafe {
        let _ = SetDllDirectoryW(w!(""));
        let _ = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_scrub_names() {
        for n in [
            "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
            "webview2_additional_browser_arguments",
            "COR_PROFILER",
            "COR_ENABLE_PROFILING",
            "CORECLR_PROFILER_PATH_64",
            "DOTNET_STARTUP_HOOKS",
        ] {
            assert!(scrub_env_name(n), "{n}");
        }
        for n in ["PATH", "COMPUTERNAME", "CORE_COUNT", "windir", "DOTNET_ROOT"] {
            assert!(!scrub_env_name(n), "{n}");
        }
        // thư mục dữ liệu WebView2: đúng thư mục Tauri dùng theo identifier, không bao giờ rỗng
        let conf: serde_json::Value = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], migrate::NEW_WEBVIEW);
        let env = webview_env();
        assert!(env.iter().all(|(n, _)| scrub_env_name(n)));
        let data = &env.iter().find(|(n, _)| *n == "WEBVIEW2_USER_DATA_FOLDER").unwrap().1;
        assert!(Path::new(data).is_absolute() && Path::new(data).ends_with(migrate::webview_id()));
    }
}
