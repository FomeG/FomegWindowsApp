// Tự cập nhật (tauri-plugin-updater, bộ cài NSIS trên GitHub Releases). Xem docs/auto-update-plan.md.
// Repo và khoá công khai chỉ được CI nhúng lúc build (FOMEG_UPDATE_REPO / FOMEG_UPDATE_PUBKEY), nên bản tự build trên máy
// (`npm run tauri build`, bản dev) không bao giờ tự cập nhật thành bản cài đặt: `enabled = false`.
// Plugin tải và kiểm chữ ký minisign của bộ cài (bản bị tráo / hỏng bị từ chối); ghi ra đĩa và chạy là việc của core/installer.rs.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime, State};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::core::{installer, jobs, util};
use crate::tr;

const REPO: Option<&str> = option_env!("FOMEG_UPDATE_REPO");
const PUBKEY: Option<&str> = option_env!("FOMEG_UPDATE_PUBKEY");
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// Đang tải mà mạng đứng: báo lỗi sau chừng này thay vì treo mãi (không giới hạn tổng thời gian tải).
const STALL_TIMEOUT: Duration = Duration::from_secs(60);
/// sự kiện tiến trình tải tối đa ~7 lần/giây
const PROGRESS_EVERY: Duration = Duration::from_millis(150);

fn config() -> Option<(&'static str, &'static str)> {
    let repo = REPO.map(str::trim).filter(|s| !s.is_empty() && s.contains('/'))?;
    let key = PUBKEY.map(str::trim).filter(|s| !s.is_empty())?;
    Some((repo, key))
}

/// Plugin luôn được đăng ký (cấu hình `plugins.updater` trong tauri.conf.json là bắt buộc); bản không có khoá thì
/// không bao giờ gọi tới nó.
pub fn plugin<R: Runtime>() -> tauri::plugin::TauriPlugin<R, tauri_plugin_updater::Config> {
    let mut b = tauri_plugin_updater::Builder::new();
    if let Some((_, key)) = config() {
        b = b.pubkey(key);
    }
    b.build()
}

/// Bản đã báo cho người dùng; `update_install` cài đúng bản này.
#[derive(Default)]
pub struct Pending(Mutex<Option<Update>>);

#[derive(Serialize)]
pub struct Info {
    enabled: bool,
    version: String,
    repo: String,
}

#[derive(Serialize)]
pub struct Available {
    version: String,
    current: String,
    notes: String,
    date_ms: i64,
}

#[derive(Serialize, Clone)]
struct Progress {
    stage: &'static str,
    got: u64,
    total: u64,
}

#[tauri::command]
pub fn update_info(app: AppHandle) -> Info {
    Info {
        enabled: config().is_some(),
        version: app.package_info().version.to_string(),
        repo: config().map(|(r, _)| r.to_owned()).unwrap_or_default(),
    }
}

/// `null` = đang là bản mới nhất. Lỗi mạng / chữ ký / định dạng -> Err (giao diện báo, không treo).
#[tauri::command]
pub async fn update_check(app: AppHandle, pending: State<'_, Pending>) -> Result<Option<Available>, String> {
    let (repo, _) = config().ok_or_else(|| tr!("update.err.disabled"))?;
    let _ = tauri::async_runtime::spawn_blocking(installer::clean).await;
    let url = format!("https://github.com/{repo}/releases/latest/download/latest.json");
    let endpoint = url.parse().map_err(|e| format!("{e}"))?;
    let updater = app
        .updater_builder()
        .endpoints(vec![endpoint])
        .and_then(|b| b.timeout(CHECK_TIMEOUT).configure_client(|c| c.connect_timeout(CHECK_TIMEOUT).read_timeout(STALL_TIMEOUT)).build())
        .map_err(|e| tr!("update.err.check", err = e))?;
    let found = updater.check().await.map_err(|e| {
        util::log_line(&format!("Kiểm tra bản mới lỗi: {e}"));
        tr!("update.err.check", err = e)
    })?;
    let out = found.as_ref().map(|u| Available {
        version: u.version.clone(),
        current: u.current_version.clone(),
        notes: u.body.clone().unwrap_or_default(),
        date_ms: u.date.map_or(0, |d| (d.unix_timestamp_nanos() / 1_000_000) as i64),
    });
    if let Ok(mut p) = pending.0.lock() {
        *p = found;
    }
    Ok(out)
}

/// Huỷ lần tải đang chạy (không có gì để huỷ thì thôi).
type Cancel = Box<dyn Fn() + Send>;
static CANCEL: Mutex<Option<Cancel>> = Mutex::new(None);

/// Dừng tải bản mới; `update_install` trả về bình thường. Đã sang bước cài thì không còn tác dụng.
#[tauri::command]
pub fn update_cancel() {
    if let Some(stop) = CANCEL.lock().ok().and_then(|mut c| c.take()) {
        stop();
    }
}

/// Tải + kiểm chữ ký + chạy bộ cài (passive, tự mở lại app) rồi thoát. Chỉ trả về khi lỗi (Err) hoặc bị huỷ lúc đang tải (Ok); bản đã
/// báo vẫn được giữ để bấm thử lại.
#[tauri::command]
pub async fn update_install(app: AppHandle, pending: State<'_, Pending>) -> Result<(), String> {
    let update = pending
        .0
        .lock()
        .ok()
        .and_then(|p| p.clone())
        .ok_or_else(|| tr!("update.err.none"))?;
    // cập nhật là thoát app: không cắt ngang việc đang chạy
    jobs::check()?;
    let fail = |e: String| {
        util::log_line(&format!("Cập nhật lỗi: {e}"));
        tr!("update.err.install", err = e)
    };
    if tauri::async_runtime::spawn_blocking(installer::open_in_other_session).await.unwrap_or(false) {
        return Err(tr!("update.err.other_account"));
    }
    util::log_line(&format!("Cập nhật lên {} …", update.version));
    let mut got: u64 = 0;
    let mut last = Instant::now() - PROGRESS_EVERY;
    let emit = app.clone();
    let task = tauri::async_runtime::spawn(async move {
        let progress = move |chunk: usize, total: Option<u64>| {
            got += chunk as u64;
            if last.elapsed() >= PROGRESS_EVERY {
                last = Instant::now();
                let _ = emit.emit("update_progress", Progress { stage: "download", got, total: total.unwrap_or(0) });
            }
        };
        update.download(progress, || {}).await
    });
    let abort = task.inner().abort_handle();
    if let Ok(mut c) = CANCEL.lock() {
        *c = Some(Box::new(move || abort.abort()));
    }
    let done = task.await;
    if let Ok(mut c) = CANCEL.lock() {
        *c = None;
    }
    let bytes = match done {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(e)) => return Err(fail(e.to_string())),
        Err(_) => {
            util::log_line("Đã huỷ tải bản mới.");
            return Ok(());
        }
    };
    jobs::check()?; // có thể đã bắt đầu một việc trong lúc tải
    let _ = app.emit("update_progress", Progress { stage: "install", got: 0, total: 0 });
    tauri::async_runtime::spawn_blocking(move || installer::run(&bytes)).await.map_err(|e| e.to_string())?.map_err(fail)?;
    // bộ cài đã chạy: thoát để nó thay tệp của app
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    /// Cấu hình updater trong tauri.conf.json: sai kiểu hoặc thiếu trường thì app lỗi ngay lúc mở, nên kiểm ở đây.
    #[test]
    fn updater_config_is_valid() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let cfg: tauri_plugin_updater::Config = serde_json::from_value(conf["plugins"]["updater"].clone()).unwrap();
        assert!(cfg.require_signed_version, "chữ ký phải ghi version (chống hạ version)");
        assert!(cfg.endpoints.is_empty() && cfg.pubkey.is_empty(), "địa chỉ và khoá do CI nhúng lúc build");
    }
}
