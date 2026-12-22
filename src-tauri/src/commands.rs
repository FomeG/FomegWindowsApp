// Các command Tauri. Việc nặng / có thể chờ đều chạy trong spawn_blocking để giao diện không bị treo.
use crate::core::changes::{Batch, Change};
use crate::core::crash::caught;
use crate::core::util::lock;
use std::collections::HashMap;
use crate::tr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::core::{actions, ai, apps, ask, autostart, cleanup, elevate, gpu, icons, jobs, metrics, proc_actions, registry, scan, services, start_guard, ui_prefs, util, Item, ScanResult};
use crate::core::proc_actions::ProcRef;
use crate::core::services::SvcErr;
use crate::state::{AppState, MetricsHistory, ScanSummary};

type St<'a> = State<'a, Arc<AppState>>;

/// Chạy việc nặng ngoài luồng cửa sổ. Việc đó sập thì giao diện nhận một lỗi đọc được, không chờ mãi.
pub(crate) async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|_| tr!("errors.internal"))
}

// ---------------------------------------------------------------------------
// Dọn dẹp

#[tauri::command]
pub async fn cleanup_scan(app: AppHandle, state: St<'_>) -> Result<cleanup::ScanOut, String> {
    let state = state.inner().clone();
    // mục đo xong sau khi đã trả kết quả -> sự kiện `cleanup_item`
    blocking(move || state.cleanup.scan(move |scan, item| { let _ = app.emit("cleanup_item", serde_json::json!({ "scan": scan, "item": item })); })).await?
}

/// Dọn các mục (theo mã) của lần quét `id`. UI không bao giờ gửi đường dẫn.
/// Trong lúc dọn phát `cleanup_progress` ~4 lần/giây (bỏ qua khi cửa sổ ẩn / thu nhỏ; bước cuối luôn gửi).
#[tauri::command]
pub async fn cleanup_apply(app: AppHandle, state: St<'_>, id: u64, items: Vec<String>, keep_recent: bool, parts: Option<std::collections::HashMap<String, Vec<usize>>>) -> Result<cleanup::ApplyOut, String> {
    let state = state.inner().clone();
    blocking(move || {
        let _job = jobs::start_deleting(jobs::Kind::Cleanup)?;
        let st = state.clone();
        let win = app.clone();
        let parts = parts.unwrap_or_default();
        // dọn là xoá hẳn: ghi trước khi xoá (máy tắt giữa chừng vẫn biết đang dọn gì), rồi ghi kết quả từng mục
        util::log_line(&format!("[Dọn dẹp] Bắt đầu dọn {} mục: {}", items.len(), first_few(&items, 10)));
        let out = state.cleanup.apply(id, &items, &parts, keep_recent, move |p| {
            if p.stage != "delete" || st.shown() {
                let _ = app.emit("cleanup_progress", p);
            }
        });
        match &out {
            Ok(out) => cleanup_log(out, &parts).iter().for_each(|l| util::log_line(l)),
            Err(e) => util::log_line(&format!("[Dọn dẹp] Không dọn được: {e}")),
        }
        let out = out?;
        du_sync_cleaned(&win, &state, &out);
        Ok(out)
    })
    .await?
}

/// Vài phần tử đầu, và còn bao nhiêu nữa.
fn first_few(v: &[String], n: usize) -> String {
    let more = if v.len() > n { format!("; và {} mục nữa", v.len() - n) } else { String::new() };
    format!("{}{more}", v[..v.len().min(n)].join("; "))
}

/// Mỗi mục đã dọn một dòng log. `parts` = chỉ số thư mục của các mục chỉ dọn một phần.
fn cleanup_log(out: &cleanup::ApplyOut, parts: &HashMap<String, Vec<usize>>) -> Vec<String> {
    out.results
        .iter()
        .map(|r| {
            let it = out.items.iter().find(|i| i.id == r.id);
            let mut s = format!("[Dọn dẹp] {}: xoá {} tệp, {}B", it.map_or(r.id.as_str(), |i| i.name.as_str()), r.removed, du::sz(r.bytes));
            if r.skipped > 0 {
                s.push_str(&format!("; bỏ qua {}", r.skipped));
            }
            if r.kept_recent > 0 {
                s.push_str(&format!("; giữ {} tệp mới", r.kept_recent));
            }
            if let Some(e) = &r.error {
                s.push_str(&format!("; lỗi: {e}"));
            }
            let paths: Vec<String> = match (it, parts.get(&r.id)) {
                (Some(i), Some(sel)) => i.paths.iter().enumerate().filter(|(k, _)| sel.contains(k)).map(|(_, p)| p.clone()).collect(),
                (Some(i), None) => i.paths.clone(),
                _ => Vec::new(),
            };
            if !paths.is_empty() {
                s.push_str(&format!(" – {}", first_few(&paths, 3)));
            }
            s
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Ứng dụng đã cài (core/apps.rs)

#[tauri::command]
pub async fn apps_list(force: Option<bool>) -> Result<apps::ListOut, String> {
    blocking(move || {
        if force == Some(true) {
            crate::core::leftovers::invalidate();
            apps::clear_sizes();
        }
        let r = apps::list_with(force == Some(true));
        // app có lần trước mà nay mất = đã gỡ (kể cả gỡ ngoài app) -> nhớ để tìm phần còn sót
        crate::core::leftovers::note_seen(&r);
        r
    })
    .await
}

/// Thư mục cài đặt + các thư mục liên quan của app (đã đo, ≤ ~5 s).
#[tauri::command]
pub async fn apps_related(id: String) -> Result<Vec<crate::core::leftovers::Found>, String> {
    blocking(move || {
        let r = crate::core::leftovers::related(&id, &AtomicBool::new(false));
        crate::core::leftovers::remember_shown();
        r
    })
    .await?
}

/// Phần còn sót của các app đã gỡ + dữ liệu app Store mồ côi + WindowsApps (≤ ~15 s).
#[tauri::command]
pub async fn leftovers_scan() -> Result<crate::core::leftovers::ScanOut, String> {
    blocking(|| {
        let r = crate::core::leftovers::scan(&AtomicBool::new(false));
        crate::core::leftovers::remember_shown();
        r
    })
    .await
}

/// Dọn các thư mục đã chọn (popup gỡ cài đặt, tab "Còn sót lại"): đọc lại danh sách ứng dụng trước, bỏ thư mục mà một app
/// đang cài dùng (app vừa được cài lại…), rồi xoá như `du_delete_paths`.
#[tauri::command(rename_all = "snake_case")]
pub async fn leftovers_delete(app: AppHandle, state: St<'_>, items: Vec<crate::core::leftovers::Pick>, permanent: bool) -> Result<Vec<DuDeleted>, String> {
    let st = state.inner().clone();
    blocking(move || {
        let _job = jobs::start_deleting(jobs::Kind::Delete)?;
        let (mut out, mut todo) = (Vec::new(), Vec::new());
        for (p, no) in items.iter().zip(crate::core::leftovers::recheck(&items)) {
            match no {
                Some(e) => {
                    log_delete(permanent, &p.path, Some(&e));
                    out.push(DuDeleted { path: p.path.clone(), ok: false, error: Some(e), inexact: false });
                }
                None => todo.push(p.path.clone()),
            }
        }
        out.extend(delete_paths(&app, &st, todo, permanent)?);
        Ok(out)
    })
    .await?
}

/// Gỡ gói chỉ còn ở tài khoản khác (cho mọi tài khoản). Trả [{ name, ok, error }].
#[tauri::command]
pub async fn leftovers_remove_packages(names: Vec<String>) -> Result<Vec<serde_json::Value>, String> {
    blocking(move || {
        ask::confirm(|| ask::Question { title: tr!("ask.packages.title"), body: format!("{}\n\n{}", ask::lines(&names), tr!("ask.packages.note")), ok: tr!("ask.packages.ok") })?;
        let _job = jobs::start(jobs::Kind::Packages);
        Ok(crate::core::leftovers::remove_packages(&names)
            .into_iter()
            .map(|(n, r)| serde_json::json!({ "name": n, "ok": r.is_ok(), "error": r.err() }))
            .collect())
    })
    .await?
}

/// Không nhắc phần còn sót của app đã gỡ này nữa.
#[tauri::command]
pub async fn leftovers_forget(name: String) -> Result<(), String> {
    blocking(move || {
        crate::core::leftovers::forget(&name)?;
        util::log_line(&format!("[Còn sót] Không nhắc phần còn sót của {name} nữa"));
        Ok(())
    })
    .await?
}

/// Lần đo dung lượng đang chạy (gọi đo mới / rời trang = dừng lần cũ).
static APPS_MEASURE: std::sync::Mutex<Option<Arc<AtomicBool>>> = std::sync::Mutex::new(None);

fn stop_apps_measure(next: Option<Arc<AtomicBool>>) {
    let mut g = lock(&APPS_MEASURE);
    if let Some(old) = std::mem::replace(&mut *g, next) {
        old.store(true, Ordering::Relaxed);
    }
}

/// Đo thư mục cài đặt; mỗi thư mục xong -> sự kiện `app_size { gen, path, bytes, files, done }`.
#[tauri::command]
pub async fn apps_measure(app: AppHandle, gen: u64, paths: Vec<String>) -> Result<(), String> {
    let stop = Arc::new(AtomicBool::new(false));
    stop_apps_measure(Some(stop.clone()));
    blocking(move || {
        apps::measure(&paths, std::time::Duration::from_secs(180), &stop, |path, bytes, files, done| {
            let _ = app.emit("app_size", serde_json::json!({ "gen": gen, "path": path, "bytes": bytes, "files": files, "done": done }));
        })
    })
    .await
}

#[tauri::command]
pub fn apps_measure_stop() {
    stop_apps_measure(None);
}

/// Chạy trình gỡ của app (hoặc gỡ gói Store). Trả tên app khi đã bắt đầu; kết quả -> sự kiện `app_uninstall` (một hoặc hai lần, xem `UninstallOut`).
#[tauri::command]
pub async fn apps_uninstall(app: AppHandle, state: St<'_>, id: String) -> Result<String, String> {
    let st = state.inner().clone();
    blocking(move || {
        let before = apps::find(&id);
        apps::uninstall(&id, move |mut r| {
            st.wake();
            if let ("removed", Some(a)) = (r.state, before.as_ref()) {
                if r.late && crate::core::leftovers::updated(a) {
                    r.state = "expired";
                } else {
                    crate::core::leftovers::note_removed(a);
                }
            }
            let _ = app.emit("app_uninstall", &r);
        })
    })
    .await?
}

/// Thôi chờ trình gỡ đang chạy (nó vẫn chạy tiếp; sự kiện `app_uninstall` báo "detached", hoặc "removed" nếu vừa xong).
#[tauri::command]
pub fn apps_uninstall_stop() {
    apps::stop_waiting();
}

#[tauri::command]
pub async fn apps_modify(id: String) -> Result<(), String> {
    blocking(move || {
        let r = apps::modify(&id);
        let name = apps::cached(&id).map_or(id, |a| a.name);
        util::log_line(&match &r {
            Ok(()) => format!("[Ứng dụng] Mở trình sửa / đổi của {name}"),
            Err(e) => format!("[Ứng dụng] Không mở được trình sửa / đổi của {name}: {}", plain(e)),
        });
        r
    })
    .await?
}

/// Bỏ khỏi danh sách một ứng dụng mà trình gỡ không còn (`App.broken` = "gone"). Trả lại tên và tệp .reg đã sao lưu.
#[tauri::command]
pub async fn apps_remove_entry(id: String) -> Result<crate::core::app_entry::Removed, String> {
    blocking(move || {
        let name = apps::cached(&id).map_or_else(|| id.clone(), |a| a.name);
        let r = crate::core::app_entry::remove(&id);
        util::log_line(&match &r {
            Ok(x) => format!("[Ứng dụng] Bỏ khỏi danh sách: {name} ({id}), bản sao: {}", x.backup),
            Err(e) => format!("[Ứng dụng] Không bỏ được {name} khỏi danh sách: {}", plain(e)),
        });
        r
    })
    .await?
}

/// Câu lỗi để ghi log: bỏ ký tự ẩn đánh dấu "cần quyền Admin" (errors.need_admin), "người dùng đã chọn Huỷ" (ask.err.declined).
fn plain(e: &str) -> &str {
    e.trim_start_matches(['\u{2063}', '\u{2064}'])
}

/// Mở thư mục cài đặt (`folder`) hoặc khoá registry (`registry`) của app. Đọc lại theo id, không nhận đường dẫn từ UI.
#[tauri::command]
pub async fn apps_open(id: String, what: String) -> Result<(), String> {
    blocking(move || {
        let a = apps::find(&id).ok_or_else(|| tr!("apps.err.gone"))?;
        match what.as_str() {
            // explorer.exe, không ShellExecute (lệnh mở thư mục trong HKCU\Software\Classes không chạy quyền Admin)
            "folder" if a.location.is_empty() => Err(tr!("apps.err.no_folder")),
            "folder" if !std::path::Path::new(&a.location).is_dir() => Err(tr!("apps.err.folder_gone")),
            "folder" => shell::open_folder(&a.location),
            "registry" if a.kind == "win32" => {
                registry::set_regedit_last_key(&a.key);
                shell::open_regedit()
            }
            _ => Err(tr!("apps.err.unsupported")),
        }
    })
    .await?
}

// ---------------------------------------------------------------------------
// Khởi động & dịch vụ
// ---------------------------------------------------------------------------
#[tauri::command]
pub async fn scan(state: St<'_>) -> Result<ScanResult, String> {
    let st = state.inner().clone();
    blocking(move || {
        let r = scan::run();
        st.set_tracked(&r.startup, &r.services);
        *lock(&st.scan_summary) = ScanSummary::new(&r.startup, &r.services);
        r
    })
    .await
}

#[derive(Serialize)]
pub struct ToggleRes {
    id: String,
    ok: bool,
    item: Option<Item>,
    error: Option<String>,
}

#[tauri::command]
pub async fn toggle_items(state: St<'_>, items: Vec<Item>, on: bool) -> Result<Vec<ToggleRes>, String> {
    let st = state.inner().clone();
    blocking(move || {
        let log = Batch::default();
        let known: Vec<(Item, Option<Item>)> = items.into_iter().map(|sent| { let k = st.known(&sent); (sent, k) }).collect();
        // bản sao cũ của mục chung cả máy nằm ở phần registry của tài khoản, chương trình khác sửa được
        let restores = |it: &Item| on && !it.on && it.user_backup;
        let old: Vec<String> = known.iter().filter_map(|(_, k)| k.as_ref()).filter(|it| restores(it)).map(|it| format!("{}: {}", it.name, it.command)).collect();
        let refused = if old.is_empty() {
            None
        } else {
            ask::confirm(|| ask::Question { title: tr!("ask.restore.title"), body: format!("{}\n\n{}", ask::lines(&old), tr!("ask.restore.note")), ok: tr!("ask.restore.ok") }).err()
        };
        let out = known
            .into_iter()
            .map(|(sent, it)| {
                let id = sent.id;
                let what = format!("[{}] {} ({})", sent.kind, sent.name, sent.source);
                let r = match (it, &refused) {
                    (None, _) => Err(tr!("startup.err.stale")),
                    (Some(it), Some(e)) if restores(&it) => Err(e.clone()),
                    // mục này sập thì kết quả của các mục đã xong vẫn về tới giao diện
                    (Some(it), _) => caught(|| actions::toggle(it, on, &log)).unwrap_or_else(|| Err(tr!("errors.internal"))),
                };
                match r {
                    Ok(it) => {
                        st.note_item(&it);
                        ToggleRes { id, ok: true, item: Some(it), error: None }
                    }
                    Err(e) => {
                        util::log_line(&format!("{what}: không {} được: {}", if on { "bật" } else { "tắt" }, plain(&e)));
                        ToggleRes { id, ok: false, item: None, error: Some(e) }
                    }
                }
            })
            .collect();
        log.save();
        out
    })
    .await
}

#[derive(Serialize)]
pub struct SvcRes {
    name: String,
    ok: bool,
    error: Option<String>,
    service: Option<Item>,
}

/// Chạy `f` cho từng dịch vụ, tối đa 8 cái cùng lúc (chạy / dừng phải chờ dịch vụ phản hồi, có khi tới 8 giây). Dịch vụ chưa dừng
/// được vì dịch vụ khác trong nhóm còn chạy nhờ nó thì thử lại sau khi các dịch vụ kia xong, chừng nào mỗi lượt còn dừng được thêm.
fn svc_rounds<T: Send>(names: &[String], f: impl Fn(&str) -> Result<T, SvcErr> + Sync) -> Vec<Result<T, SvcErr>> {
    let mut out: Vec<Option<Result<T, SvcErr>>> = names.iter().map(|_| None).collect();
    let mut todo: Vec<usize> = (0..names.len()).collect();
    while !todo.is_empty() {
        let done = util::parallel(&todo, 8, |&i| caught(|| f(&names[i])).unwrap_or_else(|| Err(tr!("errors.internal").into())));
        let progress = done.iter().any(Result::is_ok);
        let mut again = Vec::new();
        for (i, r) in todo.into_iter().zip(done) {
            if progress && matches!(&r, Err(e) if e.dependents) {
                again.push(i);
            }
            out[i] = Some(r);
        }
        todo = again;
    }
    out.into_iter().flatten().collect()
}

/// `what`: việc đang làm, để ghi log khi không làm được.
fn svc_batch(st: &AppState, names: Vec<String>, what: &str, f: impl Fn(&str) -> Result<Option<Item>, SvcErr> + Sync) -> Vec<SvcRes> {
    let _job = jobs::start(jobs::Kind::Services);
    let done = svc_rounds(&names, f);
    names
        .into_iter()
        .zip(done)
        .map(|(name, r)| {
            let (service, error) = match r {
                Ok(it) => (it, None),
                Err(e) => {
                    util::log_line(&format!("[Dịch vụ] {name}: không {what} được: {}", plain(&e.text)));
                    (scan::refresh_service(&name).ok(), Some(e.text))
                }
            };
            if let Some(s) = &service {
                st.note_item(s);
            }
            SvcRes { name, ok: error.is_none(), error, service }
        })
        .collect()
}

#[derive(Serialize)]
pub struct SvcState {
    name: String,
    state: &'static str,
    pid: u32,
}

/// Trạng thái + PID lúc này của vài dịch vụ: trang hỏi lại những dịch vụ đang chuyển trạng thái.
#[tauri::command]
pub async fn service_states(state: St<'_>, names: Vec<String>) -> Result<Vec<SvcState>, String> {
    let st = state.inner().clone();
    blocking(move || {
        let rows = services::states(&names)?;
        for (name, _, pid) in &rows {
            st.update_service(name, *pid);
        }
        Ok(rows.into_iter().map(|(name, state, pid)| SvcState { name, state, pid }).collect())
    })
    .await?
}

#[tauri::command]
pub async fn service_set_mode(state: St<'_>, names: Vec<String>, mode: String) -> Result<Vec<SvcRes>, String> {
    let st = state.inner().clone();
    blocking(move || {
        let log = Batch::default();
        let out = svc_batch(&st, names, &format!("đặt kiểu khởi động {mode}"), |n| actions::service_mode(n, &mode, &log));
        log.save();
        out
    })
    .await
}

/// Những lần bật / tắt, đổi kiểu khởi động gần đây (mới nhất trước). Hoàn tác = giao diện gọi lại hai lệnh ở trên.
#[tauri::command]
pub async fn changes_list() -> Result<Vec<Change>, String> {
    blocking(crate::core::changes::list).await?
}

#[tauri::command]
pub async fn changes_clear() -> Result<(), String> {
    blocking(crate::core::changes::clear).await?
}

#[tauri::command]
pub async fn service_control(state: St<'_>, names: Vec<String>, action: String) -> Result<Vec<SvcRes>, String> {
    let st = state.inner().clone();
    let start = match action.as_str() {
        "start" => true,
        "stop" => false,
        _ => return Err(tr!("app.err.bad_action", action = action)),
    };
    blocking(move || svc_batch(&st, names, if start { "chạy" } else { "dừng" }, |n| actions::service_control(n, start))).await
}

#[tauri::command]
pub async fn open_location(state: St<'_>, item: Item) -> Result<(), String> {
    let st = state.inner().clone();
    blocking(move || actions::open_location(&st.known(&item).ok_or_else(|| tr!("startup.err.stale"))?)).await?
}

#[derive(Serialize)]
pub struct Settings {
    restart_apps: bool,
    /// đang có quyền Admin
    is_admin: bool,
    /// có quyền Admin vì người dùng bấm "Mở lại bằng quyền Admin" (đóng cửa sổ là thoát, không ở lại khay)
    admin_session: bool,
    /// exe nằm trong Program Files (chỉ Admin thay được); không thì giao diện nhắc trước khi mở lại bằng quyền Admin
    exe_protected: bool,
    /// WebView2 cài cho cả máy; không thì cũng nhắc
    webview_shared: bool,
    /// app chạy bằng tài khoản khác với người đang đăng nhập Windows (UAC nhập mật khẩu của Admin khác)
    other_user: Option<elevate::OtherUser>,
    log_path: String,
    /// thư mục chứa log.txt
    log_dir: String,
    /// người dùng đã chọn thư mục log riêng (không phải mặc định)
    log_dir_custom: bool,
    /// thư mục dữ liệu của app (LOCALAPPDATA, thư mục fomeg-windows-app)
    data_dir: String,
}

#[tauri::command]
pub async fn get_settings() -> Result<Settings, String> {
    blocking(read_settings).await
}

fn read_settings() -> Settings {
    let s = |p: Option<std::path::PathBuf>| p.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    Settings {
        restart_apps: registry::read_restart_apps(),
        is_admin: crate::is_elevated(),
        admin_session: elevate::is_session(),
        exe_protected: elevate::exe_protected(),
        webview_shared: elevate::webview_shared(),
        other_user: elevate::other_user(),
        log_path: s(util::log_path()),
        log_dir: s(util::log_dir()),
        log_dir_custom: util::log_dir_is_custom(),
        data_dir: s(util::data_dir()),
    }
}

/// Đổi thư mục lưu log (Cài đặt → Nhật ký); `dir` null = về mặc định `%LOCALAPPDATA%\fomeg-windows-app`.
/// Trả lại Settings mới để giao diện cập nhật đường dẫn.
#[tauri::command]
pub async fn set_log_dir(dir: Option<String>) -> Result<Settings, String> {
    blocking(move || {
        util::set_log_dir(dir.as_deref())?;
        util::log_line(&format!("Thư mục log: {}", util::log_dir().map(|p| p.display().to_string()).unwrap_or_default()));
        Ok(read_settings())
    })
    .await?
}

#[tauri::command]
pub async fn set_restart_apps(on: bool) -> Result<(), String> {
    blocking(move || {
        registry::set_restart_apps(on)?;
        util::log_line(&format!("Restart apps = {on}"));
        Ok(())
    })
    .await?
}

/// MCP server chỉ đọc cho coding agent: đường dẫn `fomeg-windows-app-mcp.exe` và có sẵn chưa.
#[derive(Serialize)]
pub struct McpInfo {
    path: String,
    exists: bool,
    /// exe nằm sẵn trong app (không phải build/copy riêng)
    embedded: bool,
    /// kênh để máy chủ MCP hỏi dữ liệu sống của app đã mở
    live: bool,
}

/// Bản release nhúng sẵn fomeg-windows-app-mcp.exe và tự giải ra %LOCALAPPDATA%\fomeg-windows-app (`embedded`); bản dev tìm cạnh exe.
// Lệnh không `async` chạy trên LUỒNG CHÍNH (luồng xử lý kéo / bấm của cửa sổ): chỉ để vậy khi lệnh chỉ đọc / ghi một
// biến. Lệnh đụng ổ đĩa, chạy tiến trình, sắp xếp hay chép dữ liệu lớn phải `async` + `blocking`.
#[tauri::command]
pub async fn mcp_info() -> Result<McpInfo, String> {
    blocking(mcp_state).await
}

fn mcp_state() -> McpInfo {
    let embedded = crate::MCP_EXE.get().is_some_and(|b| !b.is_empty());
    let path = if embedded {
        crate::core::mcp::installed_path()
    } else {
        std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("fomeg-windows-app-mcp.exe")))
    }
    .unwrap_or_default();
    let _still = crate::core::mcp::install_lock();
    McpInfo { exists: path.is_file(), embedded, live: crate::core::agent_pipe::ready(), path: path.to_string_lossy().into_owned() }
}

/// Giải lại fomeg-windows-app-mcp.exe khi nó biến mất (phần mềm diệt virus xoá). Chỉ khi người dùng bấm: tự làm mỗi lần mở trang thì
/// giằng co mãi với phần mềm đó.
#[tauri::command]
pub async fn mcp_install() -> Result<McpInfo, String> {
    blocking(|| {
        if let Some(exe) = crate::MCP_EXE.get().filter(|b| !b.is_empty()) {
            crate::core::mcp::install(exe).map_err(|e| tr!("app.err.mcp_extract", e = e))?;
        }
        Ok(mcp_state())
    })
    .await?
}

#[tauri::command]
pub async fn open_log() -> Result<(), String> {
    blocking(|| {
        let p = util::log_path().ok_or_else(|| tr!("app.err.no_log_dir"))?;
        if !p.exists() {
            util::log_line("Tạo file log.");
        }
        // Explorer mở bằng trình soạn thảo mặc định, quyền thường cả khi app chạy quyền Admin
        shell::open_folder(&p.to_string_lossy())
    })
    .await?
}

// ---------------------------------------------------------------------------
// Hiệu năng
// ---------------------------------------------------------------------------
/// Thông tin tĩnh của máy, giữ lại cả phiên. `refresh` = đọc lại (giao diện gọi khi danh sách đĩa / GPU của `metrics` đổi).
#[derive(Serialize, Clone)]
pub struct SystemInfoOut {
    #[serde(flatten)]
    base: metrics::SystemInfo,
    gpus: Vec<gpu::GpuInfo>,
}

static SYSINFO: LazyLock<std::sync::Mutex<Option<SystemInfoOut>>> = LazyLock::new(|| std::sync::Mutex::new(None));

#[tauri::command]
pub async fn system_info(refresh: Option<bool>) -> Result<SystemInfoOut, String> {
    if refresh != Some(true) {
        if let Some(v) = lock(&SYSINFO).clone() {
            return Ok(v);
        }
    }
    let v = blocking(|| SystemInfoOut { base: metrics::system_info(), gpus: gpu::adapter_info() }).await?;
    *lock(&SYSINFO) = Some(v.clone());
    Ok(v)
}

/// Lịch sử hiệu năng dạng cột; `since` (ms) = chỉ các điểm t > since (giao diện lấp khoảng trống sau khi ẩn).
#[tauri::command]
pub async fn metrics_history(state: St<'_>, since: Option<i64>) -> Result<MetricsHistory, String> {
    let state = state.inner().clone();
    blocking(move || state.history_columns(since.unwrap_or(i64::MIN))).await
}

#[tauri::command]
pub fn set_interval(state: St<'_>, ms: u64) -> Result<(), String> {
    if !matches!(ms, 0 | 500 | 1_000 | 2_000 | 5_000) {
        return Err(tr!("app.err.bad_interval"));
    }
    state.interval_ms.store(ms, Ordering::Relaxed);
    state.wake();
    Ok(())
}

/// Ngôn ngữ của thông báo backend và câu trả lời của trợ lý: "vi" (mặc định) hoặc "en".
#[tauri::command]
pub fn set_locale(app: AppHandle, locale: String) {
    crate::core::i18n::set(&locale);
    crate::tray::relabel(&app); // menu khay theo ngôn ngữ mới
}

/// Nút đóng (X) thu cửa sổ xuống khay hệ thống thay vì thoát (Cài đặt → Windows). Giao diện gọi lúc khởi động.
#[tauri::command]
pub fn set_close_to_tray(on: bool) {
    crate::tray::set_close_to_tray(on);
}

#[derive(Serialize)]
pub struct LaunchInfo {
    autostart: bool,
    hidden: bool,
    /// trang cần mở (bản vừa được mở lại bằng quyền Admin)
    page: Option<String>,
    /// cửa sổ có quyền Admin, chế độ riêng tư: đổi tuỳ chọn thì gửi `ui_prefs_save`
    private: bool,
    /// lần trước app tắt đột ngột khi vừa mở: hỏi người dùng trước khi quét gì (core/start_guard.rs)
    safe: bool,
}

/// App được mở cùng Windows (`--autostart`) / cửa sổ chưa hiện lần nào. main.js hỏi trước khi vẽ giao diện: còn ẩn thì
/// đợi sự kiện `tray { hidden: false }`. Chỉ đọc cờ và tham số dòng lệnh nên là command đồng bộ.
#[tauri::command]
pub fn launch_info() -> LaunchInfo {
    let (autostart, shown) = crate::tray::launch_state();
    LaunchInfo { autostart, hidden: !shown, page: elevate::start_page(), private: elevate::is_session(), safe: start_guard::last_failed() }
}

/// Giao diện sắp vẽ và quét lần đầu (hoặc người dùng chọn mở như bình thường sau một lần sập): đánh dấu quãng dễ sập.
#[tauri::command]
pub async fn start_begin() -> Result<(), String> {
    blocking(start_guard::arm).await
}

/// "Chạy app cùng Windows" (Cài đặt → Windows): đọc lại mục Run của tài khoản này.
#[tauri::command]
pub async fn autostart_get() -> Result<autostart::Info, String> {
    blocking(autostart::get).await?
}

/// Ghi (true) / xoá (false) mục Run; trả trạng thái đọc lại.
#[tauri::command]
pub async fn autostart_set(on: bool) -> Result<autostart::Info, String> {
    blocking(move || autostart::set(on)).await?
}

/// Chu kỳ lấy mẫu khi cửa sổ ẩn: 5 s (mặc định), 15 s, 60 s hoặc 0 = không lấy mẫu (lịch sử có khoảng trống).
#[tauri::command]
pub fn set_idle_interval(state: St<'_>, ms: u64) -> Result<(), String> {
    if !matches!(ms, 0 | 5_000 | 15_000 | 60_000) {
        return Err(tr!("app.err.bad_idle_interval"));
    }
    state.idle_ms.store(ms, Ordering::Relaxed);
    state.wake();
    Ok(())
}

/// Độ dài lịch sử hiệu năng: 15 phút, 30 phút, 1 giờ (mặc định), 3 giờ, 6 giờ. Chỉ ghi biến; monitor cắt ở lần đo tới.
#[tauri::command]
pub fn set_history_len(state: St<'_>, ms: u64) -> Result<(), String> {
    if !crate::state::history_len_ok(ms) {
        return Err(tr!("app.err.bad_history_len"));
    }
    state.history_ms.store(ms, Ordering::Relaxed);
    Ok(())
}

/// Mở lại app bằng quyền Admin (hộp thoại UAC) ở trang `page` rồi đóng bản hiện tại. Trả về false = người dùng bấm Không, app vẫn chạy.
/// `prefs` = tuỳ chọn giao diện để bản mới dùng tiếp (core/ui_prefs.rs).
#[tauri::command]
pub async fn relaunch_admin(app: AppHandle, page: String, prefs: ui_prefs::Prefs) -> Result<bool, String> {
    let opened = blocking(move || {
        jobs::check()?; // mở lại là thoát bản này
        ui_prefs::save(prefs);
        let r = elevate::relaunch(&page);
        if !matches!(r, Ok(true)) {
            ui_prefs::discard();
        }
        r
    })
    .await??;
    if opened {
        util::log_line("Mở lại bằng quyền Admin.");
        app.exit(0);
    }
    Ok(opened)
}

/// Thoát hẳn: người dùng đã chọn "Thoát luôn" ở câu hỏi `quit_asked` (tray.rs).
#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}

/// Cửa sổ có quyền Admin vừa đổi tuỳ chọn giao diện: giữ cả bộ cho lần mở sau. Bản thường tự nhớ trong localStorage nên bỏ qua.
#[tauri::command]
pub async fn ui_prefs_save(prefs: ui_prefs::Prefs) -> Result<(), String> {
    if elevate::is_session() {
        blocking(move || ui_prefs::save(prefs)).await?;
    }
    Ok(())
}

/// Cỡ chữ và giao diện (Cài đặt → Giao diện): phóng to cả trang, tính theo phần trăm. Giao diện tự nhớ và gửi lại mỗi lần mở app.
/// Cỡ cửa sổ nhỏ nhất (tauri.conf.json) đổi theo để bảng vẫn còn chỗ, nhưng không vượt quá màn hình cửa sổ đang đứng.
#[tauri::command]
pub async fn set_zoom(window: tauri::WebviewWindow, percent: u32) -> Result<(), String> {
    let zoom = f64::from(percent.clamp(50, 200)) / 100.0;
    window.set_zoom(zoom).map_err(|e| e.to_string())?;
    let min = tauri::Manager::app_handle(&window).config().app.windows.first().and_then(|w| Some((w.min_width?, w.min_height?)));
    let screen = window.current_monitor().ok().flatten().map(|m| m.work_area().size.to_logical::<f64>(m.scale_factor()));
    if let (Some((width, height)), Some(screen)) = (min, screen) {
        // 40: thanh tiêu đề (cỡ nhỏ nhất tính cho phần bên trong cửa sổ)
        let size = tauri::LogicalSize::new((width * zoom).min(screen.width), (height * zoom).min(screen.height - 40.0));
        window.set_min_size(Some(size)).map_err(|e| e.to_string())?;
        // cửa sổ đang nhỏ hơn cỡ đó: Windows chỉ áp dụng khi người dùng kéo viền, nên nới ra ngay
        let now = window.inner_size().map_err(|e| e.to_string())?.to_logical::<f64>(window.scale_factor().unwrap_or(1.0));
        if !window.is_maximized().unwrap_or(true) && !window.is_minimized().unwrap_or(true) && (now.width < size.width || now.height < size.height) {
            window.set_size(tauri::LogicalSize::new(now.width.max(size.width), now.height.max(size.height))).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn set_visible(state: St<'_>, visible: bool) {
    state.page_visible.store(visible, Ordering::Relaxed);
    state.wake();
}

// ---------------------------------------------------------------------------
// Tiến trình
// ---------------------------------------------------------------------------
#[tauri::command]
pub fn set_watch(state: St<'_>, procs: bool) {
    // Đặt cờ reset TRƯỚC khi bật theo dõi để lần phát đầu tiên chắc chắn là danh sách đầy đủ.
    if procs {
        state.reset_procs.store(true, Ordering::SeqCst);
    }
    let was = state.watch_procs.swap(procs, Ordering::SeqCst);
    if procs && !was {
        state.wake();
    }
}

#[derive(Serialize)]
pub struct KillRes {
    pid: u32,
    ok: bool,
    /// Vì sao không được (proc_actions::Fail): gone | own | critical | service | open | running | "" (lỗi khác)
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// Kết thúc cả cây: các tiến trình con còn chạy.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    left: Vec<proc_actions::Left>,
}

#[derive(Serialize)]
pub struct ProcLookup {
    /// Đích trợ lý viết (PID hoặc tên exe).
    target: String,
    pid: u32,
    name: String,
    exe: String,
    desc: String,
    mem: u64,
    /// Số tiến trình con trực tiếp.
    children: u32,
    /// Lúc tiến trình bắt đầu (ms; 0 = không rõ). Windows dùng lại PID: tiến trình mở sau khi trợ lý viết đề xuất thì
    /// không phải tiến trình trợ lý đã xem.
    started: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    blocked: Option<String>,
}

/// Số đích tối đa của một lần `proc_lookup`.
const MAX_LOOKUP: usize = 50;

/// Kiểm tra lại các tiến trình trợ lý đề xuất kết thúc (khối `ket_thuc`): đích là PID hoặc tên exe (mọi tiến trình
/// cùng tên, nhiều RAM trước). Một lần lấy mẫu riêng (~vài chục ms), không đụng vòng monitor. Chỉ đọc.
#[tauri::command]
pub async fn proc_lookup(targets: Vec<String>) -> Result<Vec<ProcLookup>, String> {
    blocking(move || {
        let mut sampler = crate::core::procs::ProcSampler::new();
        let rows: HashMap<u32, u64> = sampler.sample().rows.into_iter().map(|r| (r.pid, r.mem)).collect();
        let all = sampler.all_static();
        let missing = |target: &str, pid: u32, why: String| ProcLookup {
            target: target.to_string(),
            pid,
            name: String::new(),
            exe: String::new(),
            desc: String::new(),
            mem: 0,
            children: 0,
            started: 0,
            blocked: Some(why),
        };
        let mem = |pid: u32| rows.get(&pid).copied().unwrap_or(0);
        let mut out = Vec::new();
        for t in targets.iter().take(MAX_LOOKUP) {
            let key = t.trim().trim_start_matches("PID").trim();
            let mut found: Vec<_> = match key.parse::<u32>() {
                Ok(pid) => all.iter().filter(|p| p.pid == pid).collect(),
                Err(_) => all.iter().filter(|p| p.name.eq_ignore_ascii_case(key)).collect(),
            };
            if found.is_empty() {
                out.push(missing(t, key.parse().unwrap_or(0), tr!("procs.lookup.not_found")));
            }
            found.sort_unstable_by_key(|p| (std::cmp::Reverse(mem(p.pid)), p.pid));
            for p in found {
                let blocked = if p.own {
                    Some(if p.pid == std::process::id() { tr!("procs.lookup.self") } else { tr!("procs.lookup.own_window") })
                } else {
                    match crate::core::trust::end_block(p.pid, &p.name, &p.exe) {
                        "system" | "critical" => Some(tr!("procs.lookup.critical")),
                        "svchost" => Some(tr!("procs.lookup.svchost")),
                        _ => None,
                    }
                };
                out.push(ProcLookup {
                    target: t.clone(),
                    pid: p.pid,
                    name: p.name.clone(),
                    exe: p.exe.clone(),
                    desc: p.desc.clone(),
                    mem: mem(p.pid),
                    children: all.iter().filter(|c| crate::core::procs::is_parent(p, c)).count() as u32,
                    started: p.start_ms,
                    blocked,
                });
            }
        }
        for t in targets.iter().skip(MAX_LOOKUP) {
            out.push(missing(t, 0, tr!("procs.lookup.too_many", n = MAX_LOOKUP)));
        }
        out
    })
    .await
}

/// "tên.exe (PID n)" của các tiến trình sắp bị thao tác, để ghi log. Phải gọi TRƯỚC khi làm: kết thúc rồi thì chỉ còn số PID.
fn proc_labels(targets: &[ProcRef]) -> impl Fn(u32) -> String {
    use crate::core::procs::{lookup, Lookup};
    let found = lookup(&targets.iter().map(|t| t.pid).collect::<Vec<_>>()).unwrap_or_default();
    move |pid| match found.get(&pid) {
        Some(Lookup::Alive { data, .. }) => format!("{} (PID {pid})", data.name),
        _ => format!("PID {pid}"),
    }
}

/// Kết thúc các tiến trình được chọn; `start_ms` của từng cái lấy từ chính hàng người dùng nhìn thấy. `ask` = yêu cầu
/// cửa sổ của chúng đóng trước (chờ tới 5 giây).
#[tauri::command]
pub async fn proc_kill(state: St<'_>, targets: Vec<ProcRef>, tree: bool, ask: bool) -> Result<Vec<KillRes>, String> {
    let st = state.inner().clone();
    blocking(move || {
        let label = proc_labels(&targets);
        let tree_note = if tree { ", cả cây" } else { "" };
        let r: Vec<KillRes> = proc_actions::kill_all(&targets, tree, ask)
            .into_iter()
            .map(|proc_actions::Ended { pid, result, left }| match result {
                Ok(()) => {
                    util::log_line(&format!("[Tiến trình] Kết thúc {}{tree_note}", label(pid)));
                    KillRes { pid, ok: true, code: None, error: None, left }
                }
                Err(e) => {
                    util::log_line(&format!("[Tiến trình] Không kết thúc được {}{tree_note}: {}", label(pid), plain(&e.text)));
                    KillRes { pid, ok: false, code: Some(e.code), error: Some(e.text), left }
                }
            })
            .collect();
        st.wake();
        r
    })
    .await
}

#[derive(Serialize)]
pub struct RestartRes {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pid: Option<u32>,
    /// đã mở lại nhưng tự đóng bình thường ngay (mã 0): PID này không còn chạy
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    exited: bool,
    /// như `KillRes::code`
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[tauri::command]
pub async fn proc_restart(state: St<'_>, target: ProcRef, ask: bool) -> Result<RestartRes, String> {
    let st = state.inner().clone();
    blocking(move || {
        // thoát app lúc này thì chương trình đã đóng mà không được mở lại
        let _job = jobs::start(jobs::Kind::Restart);
        let who = proc_labels(&[target])(target.pid);
        let r = match proc_actions::restart(target, ask) {
            Ok(proc_actions::Restarted { pid, exited }) => {
                util::log_line(&format!("[Tiến trình] Khởi động lại {who} -> PID {pid}{}", if exited { " (đã tự đóng)" } else { "" }));
                RestartRes { ok: true, pid: Some(pid), exited, code: None, error: None }
            }
            Err(e) => {
                util::log_line(&format!("[Tiến trình] Không khởi động lại được {who}: {}", plain(&e.text)));
                RestartRes { ok: false, pid: None, exited: false, code: Some(e.code), error: Some(e.text) }
            }
        };
        st.wake();
        r
    })
    .await
}

#[tauri::command]
pub async fn proc_open_location(path: String) -> Result<(), String> {
    blocking(move || proc_actions::open_location(&path)).await?
}

#[tauri::command]
pub async fn proc_properties(path: String) -> Result<(), String> {
    blocking(move || proc_actions::properties(&path)).await?
}

#[derive(Serialize)]
pub struct OkRes {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[tauri::command]
pub async fn proc_set_priority(target: ProcRef, level: String) -> Result<OkRes, String> {
    blocking(move || {
        let who = proc_labels(&[target])(target.pid);
        match proc_actions::set_priority(target, &level) {
            Ok(()) => {
                util::log_line(&format!("[Tiến trình] Mức ưu tiên của {who} -> {level}"));
                OkRes { ok: true, error: None }
            }
            Err(e) => {
                util::log_line(&format!("[Tiến trình] Không đổi được mức ưu tiên của {who}: {}", plain(&e.text)));
                OkRes { ok: false, error: Some(e.text) }
            }
        }
    })
    .await
}

#[tauri::command]
pub async fn get_icons(paths: Vec<String>) -> Result<HashMap<String, Option<String>>, String> {
    blocking(move || paths.into_iter().map(|p| {
        let v = icons::icon_data_url(&p);
        (p, v)
    }).collect())
    .await
}

// ---------------------------------------------------------------------------
// Trợ lý AI
// ---------------------------------------------------------------------------
#[tauri::command(rename_all = "snake_case")]
pub async fn ai_get_config() -> Result<ai::AiConfigView, String> {
    blocking(ai::get_config).await
}

/// Che mật khẩu / khoá trong dòng lệnh trước khi giao diện đưa nó vào câu hỏi cho trợ lý (cùng quy tắc với các tool).
#[tauri::command]
pub async fn mask_secrets(text: String) -> String {
    crate::core::secrets::redact(&text)
}

#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::too_many_arguments)] // mỗi trường cài đặt là một tham số tuỳ chọn của command
pub async fn ai_set_config(
    state: St<'_>,
    provider: Option<String>,
    include_context: Option<bool>,
    tools: Option<bool>,
    command_lines: Option<bool>,
    keep_chats: Option<bool>,
    target: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    base_url: Option<String>,
    api_key: Option<String>,
    keep_key: Option<bool>,
) -> Result<ai::AiConfigView, String> {
    let purge = keep_chats == Some(false);
    let update = ai::AiConfigUpdate {
        provider,
        include_context,
        tools,
        command_lines,
        keep_chats,
        target,
        model,
        effort,
        base_url,
        api_key,
        keep_key,
    };
    let st = state.inner().clone();
    blocking(move || {
        let view = ai::set_config(update)?;
        // tắt "Giữ cuộc trò chuyện khi đóng app": xoá mọi cuộc đã lưu (cuộc đang mở vẫn chạy tiếp trong RAM)
        if purge {
            st.chats.delete_all_saved(false)?;
        }
        Ok(view)
    })
    .await?
}

#[tauri::command(rename_all = "snake_case")]
pub async fn ai_list_models(provider: String) -> Result<Vec<String>, String> {
    blocking(move || ai::list_models(&provider)).await?
}

/// `disk`: gửi kèm tóm tắt lần quét ổ cứng hiện tại (`{focus: đường dẫn | null}`), None = không gửi.
#[derive(serde::Deserialize)]
pub struct DiskAsk {
    #[serde(default)]
    focus: Option<String>,
}

/// Giữ lượt trả lời của một cuộc trò chuyện (mỗi cuộc một lượt).
fn begin_turn(st: &Arc<AppState>, chat_id: &str) -> Result<Turn, String> {
    let mut m = lock(&st.ai_cancel);
    if m.contains_key(chat_id) {
        return Err(tr!("ai.err.busy"));
    }
    let stop = ai::Stop::default();
    m.insert(chat_id.to_owned(), stop.clone());
    Ok(Turn { st: st.clone(), chat_id: chat_id.to_owned(), stop })
}

/// Lượt trả lời đang chạy của một cuộc trò chuyện, kèm nút Dừng của nó. Bỏ đi là lượt đã xong, hỏi tiếp được (kể cả khi nó sập giữa chừng).
struct Turn {
    st: Arc<AppState>,
    chat_id: String,
    stop: ai::Stop,
}

impl Drop for Turn {
    fn drop(&mut self) {
        lock(&self.st.ai_cancel).remove(&self.chat_id);
    }
}

/// Chạy một lượt trả lời. Sự kiện kết thúc chỉ phát sau khi đã nhả lượt, để giao diện gửi tiếp ngay được; `answer` sập giữa chừng thì
/// giao diện vẫn nhận một sự kiện lỗi.
fn run_turn(turn: Turn, emit: &dyn Fn(ai::AiEvent), answer: impl FnOnce(&dyn Fn(ai::AiEvent))) {
    let chat_id = turn.chat_id.clone();
    let end: std::sync::Mutex<Option<ai::AiEvent>> = std::sync::Mutex::new(None);
    let ran = caught(|| {
        answer(&|e| match e {
            ai::AiEvent::Done { .. } | ai::AiEvent::Error { .. } => *lock(&end) = Some(e),
            other => emit(other),
        })
    });
    drop(turn);
    let end = lock(&end).take();
    match (end, ran) {
        (Some(e), _) => emit(e),
        (None, None) => emit(ai::AiEvent::Error { chat_id, message: tr!("errors.internal"), save_error: None }),
        (None, Some(())) => {}
    }
}

#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::too_many_arguments)] // mỗi đối số là một trường của contract
pub async fn ai_send(
    app: AppHandle,
    state: St<'_>,
    chat_id: String,
    text: String,
    disk: Option<DiskAsk>,
    ports: Option<bool>,
    cleanup: Option<bool>,
    replaces: Option<String>,
) -> Result<(), String> {
    let st = state.inner().clone();
    // giữ lượt TRƯỚC khi đọc cấu hình: bấm Dừng ngay sau khi gửi vẫn tìm thấy lượt này
    let turn = begin_turn(&st, &chat_id)?;
    let stop = turn.stop.clone();
    // trợ lý hay hỏi số liệu đang chạy: từ mẫu kế tiếp monitor giữ sẵn, công cụ khỏi phải tự đo
    st.want_live();
    let config = blocking(|| ai::load_config()?.prepare_send()).await??;
    let send = move |e: ai::AiEvent| {
        let _ = app.emit("ai", e);
    };
    tauri::async_runtime::spawn_blocking(move || run_turn(turn, &send, |emit| {
        let context = if config.include_context() {
            // trợ lý tự tra cứu được thì không gửi tên các mục khởi động ở mỗi câu hỏi
            st.context_text(!config.tools())
        } else {
            None
        };
        // tóm tắt ổ đĩa tính trên luồng nền này (vài ms, chỉ đi các nhánh lớn)
        let disk = disk.and_then(|d| {
            let scan = lock(&st.du).clone()?;
            Some(scan.ai_summary(d.focus.as_deref()))
        });
        let mut blocks: Vec<(&str, String)> = Vec::new();
        if let Some(d) = disk {
            blocks.push(("disk_scan", d));
        }
        // danh sách cổng: đọc lại ngay (~2 ms), tên tiến trình từ lần đo gần nhất của monitor
        if ports == Some(true) {
            if let Ok(mut uses) = crate::core::ports::list(true) {
                fill_port_procs(&st, &mut uses);
                blocks.push(("ports", crate::core::ports::ai_summary(&uses, true)));
            }
        }
        // kết quả quét gần nhất của trang Dọn dẹp (không quét lại)
        if cleanup == Some(true) {
            if let Some(c) = st.cleanup.ai_summary() {
                blocks.push(("cleanup", c));
            }
        }
        // bộ tool chỉ đọc cho lượt này (lấy mẫu khi được gọi, bỏ đi khi xong lượt)
        let view = AppView(st.clone());
        let mut toolbox = crate::core::agent_tools::Toolbox::new(Some(&view));
        toolbox.stop = stop.flag();
        toolbox.command_lines = config.command_lines();
        let defs = toolbox.tools();
        let mut run = |name: &str, args: &serde_json::Value| toolbox.run(name, args);
        let kit = ai::ToolKit { defs, run: &mut run, label: crate::core::agent_tools::label };
        if let Some(question) = &replaces {
            st.chats.forget_unanswered(&chat_id, question);
        }
        st.chats.send(config, &chat_id, &text, context, &blocks, Some(kit), &stop, emit);
    }));
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn ai_cancel(state: St<'_>, chat_id: String) {
    let m = lock(&state.ai_cancel);
    if let Some(stop) = m.get(&chat_id) {
        stop.stop();
    }
}

/// Chỉ quên cuộc trò chuyện trong RAM; bản đã lưu vẫn ở danh sách "Cuộc trò chuyện đã lưu".
#[tauri::command(rename_all = "snake_case")]
pub fn ai_reset(state: St<'_>, chat_id: String) {
    ai_cancel(state.clone(), chat_id.clone());
    state.chats.reset(&chat_id);
}

// Cuộc trò chuyện đã lưu (Giữ cuộc trò chuyện khi đóng app, core/ai/store.rs): mọi lệnh đều đọc / ghi đĩa.

/// { chats: [{ id, title, updated_ms, turns }] mới nhất trước, locked: số cuộc hiện không giải mã được }; trống khi tắt.
#[tauri::command(rename_all = "snake_case")]
pub async fn ai_chats_list(state: St<'_>) -> Result<ai::ChatList, String> {
    let st = state.inner().clone();
    blocking(move || st.chats.saved_list()).await?
}

/// Mở lại một cuộc: backend nạp lịch sử để `ai_send` cùng `chat_id` trò chuyện tiếp. None = không có.
#[tauri::command(rename_all = "snake_case")]
pub async fn ai_chat_open(state: St<'_>, chat_id: String) -> Result<Option<ai::ChatView>, String> {
    let st = state.inner().clone();
    blocking(move || st.chats.open_saved(&chat_id)).await?
}

/// Lưu ngay cuộc đang mở (vừa bật tuỳ chọn). false = không có gì để lưu / đang có lượt chạy / tuỳ chọn tắt.
#[tauri::command(rename_all = "snake_case")]
pub async fn ai_chat_save(state: St<'_>, chat_id: String) -> Result<bool, String> {
    let st = state.inner().clone();
    blocking(move || st.chats.save_now(&chat_id)).await?
}

/// Xoá một cuộc đã lưu: huỷ lượt đang chạy của nó, quên trong RAM rồi xoá tệp.
#[tauri::command(rename_all = "snake_case")]
pub async fn ai_chat_delete(state: St<'_>, chat_id: String) -> Result<(), String> {
    ai_cancel(state.clone(), chat_id.clone());
    let st = state.inner().clone();
    blocking(move || st.chats.delete_saved(&chat_id)).await?
}

/// "Xoá tất cả": huỷ mọi lượt đang chạy, quên mọi cuộc trong RAM, xoá mọi cuộc đã lưu. Trả số cuộc đã xoá.
#[tauri::command(rename_all = "snake_case")]
pub async fn ai_chats_clear(state: St<'_>) -> Result<usize, String> {
    lock(&state.ai_cancel).values().for_each(ai::Stop::stop);
    let st = state.inner().clone();
    blocking(move || st.chats.delete_all_saved(true)).await?
}

// ---------------------------------------------------------------------------
// Ổ cứng (phân tích dung lượng kiểu TreeSize) – xem core/du.rs, core/shell.rs
// ---------------------------------------------------------------------------
use crate::core::{du, shell};

fn du_current(state: &AppState) -> Option<Arc<du::Scan>> {
    lock(&state.du).clone()
}

#[tauri::command]
pub async fn du_drives() -> Result<Vec<du::Drive>, String> {
    blocking(du::drives).await
}

/// Mở `root` rồi mới thay lần quét đang hiện: thư mục không mở được thì kết quả cũ còn nguyên. None = trong lúc mở (ổ mạng có thể
/// mất cả chục giây) đã có lần bắt đầu mới hơn hoặc người dùng đã đóng.
fn du_begin(st: &AppState, id: u64, root: &str) -> Result<Option<Arc<du::Scan>>, String> {
    let scan = du::Scan::start_page(id, root, du_current(st).as_deref())?;
    let old = {
        let mut g = lock(&st.du);
        if st.du_seq.load(Ordering::SeqCst) != id {
            scan.close();
            return Ok(None);
        }
        g.replace(scan.clone())
    };
    if let Some(old) = old {
        old.close();
    }
    Ok(Some(scan))
}

/// Bắt đầu quét (thay lần quét trước). Sự kiện `du` (Progress) phát ~4 lần/giây tới khi xong. null = xem `du_begin`.
#[tauri::command]
pub async fn du_start(app: AppHandle, state: St<'_>, root: String) -> Result<Option<du::Progress>, String> {
    let st = state.inner().clone();
    let id = st.du_seq.fetch_add(1, Ordering::SeqCst) + 1;
    blocking(move || {
        let Some(scan) = du_begin(&st, id, &root)? else { return Ok(None) };
        let first = scan.progress();
        let weak = Arc::downgrade(&scan);
        let _ = std::thread::Builder::new().name("du-progress".into()).spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_millis(250));
            let Some(s) = weak.upgrade() else { break };
            let p = s.progress();
            let done = p.done;
            let _ = app.emit("du", p);
            if done {
                break;
            }
        });
        Ok(Some(first))
    })
    .await?
}

#[tauri::command(rename_all = "snake_case")]
pub fn du_progress(state: St<'_>) -> Option<du::Progress> {
    du_current(&state).map(|s| s.progress())
}

/// Con của nhiều thư mục cùng lúc (các nút đang mở) – một lần gọi mỗi nhịp làm mới. null = lần quét `scan` không còn.
#[tauri::command(rename_all = "snake_case")]
pub async fn du_children(state: St<'_>, scan: u64, ids: Vec<u32>, sort: String, desc: bool, limit: usize) -> Result<Option<Vec<du::ChildrenOut>>, String> {
    let Some(s) = du_current(&state).filter(|s| s.id == scan) else { return Ok(None) };
    let limit = limit.clamp(1, 5000);
    // sắp xếp con của mọi nút đang mở + chờ khoá của cây (lần quét đang ghi): không làm trên luồng chính
    blocking(move || Some(ids.into_iter().filter_map(|id| s.children(id, &sort, desc, limit)).collect())).await
}

/// Các tệp chiếm nhiều chỗ nhất trong lần quét `scan`, lớn nhất trước. null = lần quét này không còn.
#[tauri::command(rename_all = "snake_case")]
pub async fn du_biggest(state: St<'_>, scan: u64) -> Result<Option<du::BiggestOut>, String> {
    let Some(s) = du_current(&state).filter(|s| s.id == scan) else { return Ok(None) };
    blocking(move || Some(s.biggest(du::BIG_SHOW))).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn du_files(path: String, limit: usize) -> Result<du::FilesOut, String> {
    blocking(move || du::list_files(&path, limit.clamp(1, 20000))).await?
}

/// Nút Dừng: ngừng quét (giữ phần đã có), hoặc ngừng lần đo lại đang chạy.
#[tauri::command(rename_all = "snake_case")]
pub fn du_cancel(state: St<'_>) {
    if let Some(s) = du_current(&state) {
        s.stop();
    }
}

/// Đóng kết quả quét, giải phóng bộ nhớ của cây.
#[tauri::command(rename_all = "snake_case")]
pub async fn du_close(state: St<'_>) -> Result<(), String> {
    // lần bắt đầu còn đang mở thư mục thì bỏ luôn
    state.du_seq.fetch_add(1, Ordering::SeqCst);
    let taken = lock(&state.du).take();
    // huỷ + giải phóng cây (hàng chục MB) ở luồng nền
    blocking(move || {
        if let Some(s) = taken {
            s.close();
        }
    })
    .await
}

#[derive(Serialize)]
pub struct DuDeleteOut {
    /// không bị huỷ giữa chừng
    done: bool,
    /// lỗi của Windows (xoá không hoàn tất), hoặc `du.err.cancelled` khi bị huỷ / bỏ qua mà mục còn đó; số liệu vẫn đã
    /// được cập nhật theo những gì thật sự đã mất
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// đường dẫn mà số liệu trong cây có thể chưa chính xác (nhánh quá lớn để đo lại kịp / lần quét còn đang chạy ở đó)
    inexact: Vec<String>,
}

/// Xoá các mục người dùng chọn trên trang Ổ cứng (Thùng rác hoặc vĩnh viễn, hộp tiến trình của Windows). Sau đó
/// cây quét hiện tại được cập nhật NGAY ở backend (xem `du_sync_deleted`), kể cả khi Windows báo lỗi (có thể đã xoá
/// được một phần): giao diện chỉ cần làm mới, không quét lại. Mỗi đường dẫn được ghi log.
#[tauri::command(rename_all = "snake_case")]
pub async fn du_delete(app: AppHandle, state: St<'_>, paths: Vec<String>, permanent: bool) -> Result<DuDeleteOut, String> {
    let st = state.inner().clone();
    blocking(move || {
        if let Some(p) = paths.iter().find(|p| du::delete_blocked(p)) {
            return Err(if du::odd_name(p) { tr!("du.err.odd_name") } else { tr!("du.err.protected_path", p = p) });
        }
        let _job = jobs::start_deleting(jobs::Kind::Delete)?;
        let seen = if permanent { ask_delete(&st, &paths)? } else { shell::Seen::new() };
        // kích thước thật TRƯỚC khi xoá (sau đó không còn đọc được)
        let before: Vec<(String, Option<du::EntryInfo>)> = paths.iter().filter_map(|p| du::exact_abs(p)).map(|p| { let i = du::entry_info(&p); (p, i) }).collect();
        log_delete_start(permanent, &paths);
        let res = shell::delete(&paths, permanent, &seen);
        let inexact = du_sync_deleted(du_current(&st).as_deref(), &before, du::SYNC_BUDGET);
        if !permanent {
            du_refresh(&app, &st, recycle_bins(&paths));
        }
        let error = match &res {
            Ok(true) => None,
            // bị huỷ / bỏ qua ở hộp thoại của Windows mà mục còn đó -> nói rõ lý do (trước đây giao diện báo "bị khoá")
            Ok(false) => before.iter().any(|(p, _)| !shell::gone(p)).then(|| tr!("du.err.cancelled")),
            Err(e) => Some(e.clone()),
        };
        for (p, _) in &before {
            log_delete(permanent, p, (!shell::gone(p)).then(|| error.as_deref().unwrap_or("chưa xoá hết")));
        }
        Ok(DuDeleteOut { done: matches!(res, Ok(true)), error, inexact })
    })
    .await?
}

/// Phiên Admin: Windows hỏi trước khi xoá hẳn (core/ask.rs). Dung lượng của thư mục lấy từ lần quét đang mở, không đo thêm.
/// Trả các mục đúng như lúc hỏi, để lúc xoá biết chúng chưa bị thay bằng mục khác.
fn ask_delete(st: &AppState, paths: &[String]) -> Result<shell::Seen, String> {
    if !elevate::is_session() {
        return Ok(shell::Seen::new());
    }
    let seen = shell::see(paths);
    let scan = du_current(st);
    let clouds = du::cloud_roots();
    let items: Vec<(String, Option<u64>)> = paths
        .iter()
        .map(|p| {
            let size = du::entry_info(p).and_then(|i| if i.is_dir { scan.as_ref().and_then(|s| s.dir_stats(p)).map(|d| d.0) } else { Some(i.size) });
            (p.clone(), size)
        })
        .collect();
    let notes: std::collections::BTreeSet<&str> = paths.iter().filter_map(|p| du::delete_warning(p, &clouds)).collect();
    ask::delete(&items, &notes.into_iter().map(|k| tr!(k)).collect::<Vec<_>>())?;
    Ok(seen)
}

/// Sau một lần xoá (kể cả thất bại một phần): đưa cây quét về đúng với đĩa mà chỉ đụng nhánh bị ảnh hưởng, và bỏ các
/// bộ nhớ đệm khác liên quan (kích thước ứng dụng, thư mục còn sót). Trả các đường dẫn có số liệu có thể chưa chính xác
/// (`Stale`: quá lớn so với thời gian đo lại / không đọc được; `Busy`: lần quét còn đang chạy ở nhánh đó).
fn du_sync_deleted(scan: Option<&du::Scan>, items: &[(String, Option<du::EntryInfo>)], budget: std::time::Duration) -> Vec<String> {
    let all: Vec<String> = items.iter().map(|i| i.0.clone()).collect();
    du::note_deleted(&all);
    apps::forget_sizes(&all);
    crate::core::leftovers::invalidate();
    let mut inexact = Vec::new();
    let Some(scan) = scan else { return inexact };
    // mục con (đường dẫn dài hơn) trước, rồi mới tới cha: cha được tính TUYỆT ĐỐI (gỡ cả nhánh / đo lại) nên không trừ hai lần
    // phần của con; ngược lại con xử lý sau cha sẽ trừ lần hai.
    let mut order: Vec<&(String, Option<du::EntryInfo>)> = items.iter().collect();
    order.sort_by_key(|i| std::cmp::Reverse(i.0.len()));
    for (path, info) in order {
        // không có thông tin lấy trước (lệnh của menu Windows…): loại mục lấy từ đĩa / cây
        let r = match info {
            Some(info) => scan.after_delete(path, info),
            None => scan.sync_path(path, budget),
        };
        if matches!(r, Some(du::SyncResult::Stale | du::SyncResult::Busy)) {
            inexact.push(path.clone());
        }
    }
    inexact
}

/// Ghi log từng mục đã thử xoá (Cài đặt → Nhật ký: mọi thay đổi app làm trên máy). Log không dịch.
/// Ghi TRƯỚC khi xoá: máy tắt giữa chừng thì log vẫn cho biết đang xoá gì.
fn log_delete_start(permanent: bool, paths: &[String]) {
    if !paths.is_empty() {
        util::log_line(&format!("[Xoá] Bắt đầu {} {} mục: {}", if permanent { "vĩnh viễn" } else { "vào Thùng rác" }, paths.len(), first_few(paths, 5)));
    }
}

fn log_delete(permanent: bool, path: &str, error: Option<&str>) {
    util::log_line(&format!("[Xoá] {} {path}: {}", if permanent { "vĩnh viễn" } else { "vào Thùng rác" }, error.unwrap_or("xong")));
}

#[derive(Serialize)]
pub struct DuSyncOut {
    /// đường dẫn mà số liệu trong cây có thể chưa chính xác (xem `DuDeleteOut::inexact`)
    inexact: Vec<String>,
}

/// Sau khi một thao tác NGOÀI app đã đổi đĩa (lệnh xoá / cắt / dán… của menu chuột phải Windows): đưa cây quét hiện tại về
/// đúng với đĩa cho các đường dẫn này, cùng logic với `du_delete` (mục đã mất: gỡ / đọc lại tệp của thư mục cha; thư mục còn
/// lại một phần: đo lại riêng nhánh đó). Không quét lại ổ. `budget_s`: thời gian đo lại tối đa (mặc định 8 s, lệnh "Đo lại thư mục này"
/// cho lâu hơn; `du_cancel` dừng được).
#[tauri::command(rename_all = "snake_case")]
pub async fn du_sync_paths(app: AppHandle, state: St<'_>, paths: Vec<String>, budget_s: Option<u64>) -> Result<DuSyncOut, String> {
    let st = state.inner().clone();
    blocking(move || {
        let items: Vec<(String, Option<du::EntryInfo>)> = paths.iter().take(20).filter_map(|p| du::exact_abs(p)).map(|p| (p, None)).collect();
        let budget = budget_s.map_or(du::SYNC_BUDGET, |s| std::time::Duration::from_secs(s.clamp(1, 600)));
        let inexact = du_sync_deleted(du_current(&st).as_deref(), &items, budget);
        // lệnh Xoá của menu Windows chuyển mục vào Thùng rác của ổ đó
        du_refresh(&app, &st, recycle_bins(items.iter().map(|i| &i.0).filter(|p| shell::gone(p))));
        DuSyncOut { inexact }
    })
    .await
}

/// `X:\$Recycle.Bin` của các ổ chứa những đường dẫn này: mục xoá vào Thùng rác vẫn chiếm chỗ, chỉ chuyển sang đó.
fn recycle_bins<'a>(paths: impl IntoIterator<Item = &'a String>) -> Vec<String> {
    let drives: std::collections::BTreeSet<char> = paths.into_iter().filter(|p| p.get(1..3) == Some(":\\")).filter_map(|p| p.chars().next()).map(|c| c.to_ascii_uppercase()).collect();
    drives.into_iter().map(|d| format!(r"{d}:\$Recycle.Bin")).collect()
}

/// Đo lại ở nền các đường dẫn này trong lần quét đang mở (nhánh lớn trước, tổng ≤ 20 s), rồi phát sự kiện `du` kèm `changed` để giao
/// diện đọc lại. Đường dẫn ngoài lần quét thì bỏ qua; lần quét bị đóng hoặc thay giữa chừng thì thôi.
fn du_refresh(app: &AppHandle, st: &Arc<AppState>, mut paths: Vec<String>) {
    let Some(scan) = du_current(st) else { return };
    paths.retain(|p| scan.covers(p));
    if paths.is_empty() {
        return;
    }
    let (app, st) = (app.clone(), st.clone());
    let _ = std::thread::Builder::new().name("du-refresh".into()).spawn(move || {
        let emit = |changed: &[String]| {
            if du_current(&st).is_some_and(|s| Arc::ptr_eq(&s, &scan)) {
                let _ = app.emit("du", du::Changed { progress: scan.progress(), changed: changed.to_vec() });
            }
        };
        du_remeasure(&scan, &mut paths, std::time::Duration::from_secs(20), std::time::Duration::from_millis(500), emit);
    });
}

fn du_remeasure(scan: &du::Scan, paths: &mut [String], budget: std::time::Duration, every: std::time::Duration, emit: impl Fn(&[String])) {
    paths.sort_by_cached_key(|p| std::cmp::Reverse(scan.dir_stats(p).map_or(0, |s| s.0)));
    let start = std::time::Instant::now();
    let (mut sent, mut last) = (0, start);
    for i in 0..paths.len() {
        let left = budget.saturating_sub(start.elapsed());
        if left.is_zero() {
            break;
        }
        scan.sync_path(&paths[i], left.min(du::SYNC_BUDGET));
        if last.elapsed() >= every {
            emit(&paths[sent..=i]);
            (sent, last) = (i + 1, std::time::Instant::now());
        }
    }
    emit(&paths[sent..]);
}

/// Sau khi Dọn dẹp xong: nếu đang có một lần quét ổ cứng, đo lại ở nền các thư mục vừa dọn (và Thùng rác, nếu vừa làm trống) để cây
/// Ổ cứng không giữ số cũ. Trình duyệt có hàng trăm thư mục cache nên không đợi xong mới trả lời.
fn du_sync_cleaned(app: &AppHandle, st: &Arc<AppState>, out: &cleanup::ApplyOut) {
    let mut paths: Vec<String> = out.items.iter().filter(|i| i.id != "recycle").flat_map(|i| i.paths.iter().cloned()).collect();
    du::note_deleted(&paths);
    if out.items.iter().any(|i| i.id == "recycle") {
        paths.extend(du_current(st).into_iter().flat_map(|s| recycle_bins([&s.root])));
    }
    du_refresh(app, st, paths);
}

#[derive(Serialize)]
pub struct DuLookup {
    /// đường dẫn đã chuẩn hoá (hoặc nguyên văn nếu không hợp lệ)
    path: String,
    exists: bool,
    is_dir: bool,
    /// byte; None = thư mục không nằm trong lần quét (không tự quét thêm)
    size: Option<u64>,
    files: Option<u64>,
    /// lý do không cho xoá (đường dẫn hệ thống / không hợp lệ / không tồn tại)
    #[serde(skip_serializing_if = "Option::is_none")]
    blocked: Option<String>,
    /// xoá được nhưng nên xem kỹ (thư mục cài của chương trình, thư mục cá nhân): giao diện không tích sẵn
    #[serde(skip_serializing_if = "Option::is_none")]
    warn: Option<String>,
    /// nằm trong thư mục đám mây (OneDrive…): xoá ở đây là xoá cả bản trên mạng
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    cloud: bool,
}

impl DuLookup {
    /// Không xét tiếp: không xoá được.
    fn refused(path: String, why: String) -> Self {
        DuLookup { path, exists: false, is_dir: false, size: None, files: None, blocked: Some(why), warn: None, cloud: false }
    }
}

fn block_reason(path: &str) -> Option<String> {
    if du::odd_name(path) {
        Some(tr!("du.err.odd_name"))
    } else if du::delete_blocked(path) {
        Some(tr!("du.err.protected"))
    } else {
        None
    }
}

/// Thông tin các đường dẫn sắp xoá, để người dùng xem lại trước. `exact`: đường dẫn lấy từ cây quét (trang Ổ cứng), giữ đúng từng chữ;
/// không có thì là chữ trợ lý AI viết, được bỏ khoảng trắng và ngoặc kép ở hai đầu.
#[tauri::command(rename_all = "snake_case")]
pub async fn du_lookup(state: St<'_>, paths: Vec<String>, exact: Option<bool>) -> Result<Vec<DuLookup>, String> {
    let scan = du_current(&state);
    blocking(move || {
        let clouds = du::cloud_roots();
        let read = if exact == Some(true) { du::exact_abs } else { du::normalize_abs };
        paths
            .into_iter()
            .take(200)
            .map(|raw| {
                let Some(path) = read(&raw) else { return DuLookup::refused(raw, tr!("du.err.not_absolute")) };
                // đường dẫn mạng do trợ lý đề xuất: chỉ đụng tới khi nằm trong thư mục người dùng đang quét (mở nó là Windows đăng nhập vào
                // máy đó)
                if path.starts_with(r"\\") && !scan.as_ref().is_some_and(|s| s.covers(&path)) {
                    return DuLookup::refused(path, tr!("du.err.network"));
                }
                let meta = std::fs::symlink_metadata(du::verbatim(&path)).ok();
                let exists = meta.is_some();
                let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
                let (size, files) = if is_dir {
                    scan.as_ref().and_then(|s| s.dir_stats(&path)).map_or((None, None), |(sz, f, _)| (Some(sz), Some(f)))
                } else {
                    (meta.as_ref().map(|m| m.len()), None)
                };
                let blocked = if exists { block_reason(&path) } else { Some(tr!("du.err.gone")) };
                let warn = if blocked.is_none() { du::delete_warning(&path, &clouds).map(|k| tr!(k)) } else { None };
                let cloud = du::in_cloud(&path, &clouds);
                DuLookup { path, exists, is_dir, size, files, blocked, warn, cloud }
            })
            .collect()
    })
    .await
}

#[derive(Serialize)]
pub struct DuDeleted {
    path: String,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// số liệu của mục này trong cây quét có thể chưa chính xác (xem `DuDeleteOut::inexact`)
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    inexact: bool,
}

/// Xoá nhiều mục người dùng đã chọn (vào Thùng rác hoặc vĩnh viễn), trả kết quả từng mục và bỏ các mục
/// đã xoá khỏi cây quét hiện tại.
#[tauri::command(rename_all = "snake_case")]
pub async fn du_delete_paths(app: AppHandle, state: St<'_>, paths: Vec<String>, permanent: bool) -> Result<Vec<DuDeleted>, String> {
    let st = state.inner().clone();
    blocking(move || delete_paths(&app, &st, paths, permanent)).await?
}

/// Một lần SHFileOperation cho cả nhóm; nhóm LỖI thì thử lại từng mục để biết mục nào hỏng; bị huỷ / bỏ qua (Ok(false))
/// thì không thử lại (không hỏi lại từng mục). Mỗi mục đã thử được ghi log.
fn delete_paths(app: &AppHandle, st: &Arc<AppState>, paths: Vec<String>, permanent: bool) -> Result<Vec<DuDeleted>, String> {
    let _job = jobs::start_deleting(jobs::Kind::Delete)?;
    let mut out = Vec::with_capacity(paths.len());
    // (đường dẫn, kích thước thật lấy TRƯỚC khi xoá) của các mục được phép xoá
    let mut todo: Vec<(String, Option<du::EntryInfo>)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in paths.into_iter().take(200) {
        let Some(path) = du::exact_abs(&raw) else {
            out.push(DuDeleted { path: raw, ok: false, error: Some(tr!("du.err.not_absolute")), inexact: false });
            continue;
        };
        if let Some(e) = block_reason(&path) {
            out.push(DuDeleted { path, ok: false, error: Some(e), inexact: false });
            continue;
        }
        if !seen.insert(path.to_lowercase()) {
            continue; // trùng: chỉ xoá / trừ một lần
        }
        match du::entry_info(&path) {
            Some(i) => todo.push((path, Some(i))),
            None => {
                let e = if shell::gone(&path) { tr!("du.err.gone") } else { tr!("du.err.unreadable") };
                out.push(DuDeleted { path, ok: false, error: Some(e), inexact: false });
            }
        }
    }
    let all: Vec<String> = todo.iter().map(|t| t.0.clone()).collect();
    let mut seen = shell::Seen::new();
    if permanent && !all.is_empty() {
        match ask_delete(st, &all) {
            Ok(s) => seen = s,
            Err(e) => {
                out.extend(all.into_iter().map(|path| DuDeleted { path, ok: false, error: Some(e.clone()), inexact: false }));
                return Ok(out);
            }
        }
    }
    log_delete_start(permanent, &all);
    let batch = shell::delete(&all, permanent, &seen);
    // đã bị huỷ / bỏ qua (Không / Huỷ ở hộp thoại của Windows) -> không thử lại, không hỏi lại từng mục
    let mut cancelled = matches!(batch, Ok(false));
    for (path, _) in &todo {
        let mut error = None;
        // cả nhóm LỖI -> thử lại riêng mục này để biết lỗi cụ thể (có thể xoá thêm được một phần)
        if batch.is_err() && !cancelled && !shell::gone(path) {
            match shell::delete(std::slice::from_ref(path), permanent, &seen) {
                Err(e) => error = Some(e),
                Ok(false) => cancelled = true,
                Ok(true) => {}
            }
        }
        let ok = shell::gone(path);
        let error = if ok {
            None
        } else {
            Some(error.unwrap_or_else(|| if cancelled { tr!("du.err.cancelled") } else { batch.as_ref().err().cloned().unwrap_or_else(|| tr!("du.err.not_deleted")) }))
        };
        log_delete(permanent, path, error.as_deref());
        out.push(DuDeleted { path: path.clone(), ok, error, inexact: false });
    }
    // cây quét: chỉ nhánh bị ảnh hưởng (mất hẳn -> trừ đúng số liệu; còn một phần -> đo lại riêng nhánh đó)
    let inexact = du_sync_deleted(du_current(st).as_deref(), &todo, du::SYNC_BUDGET);
    if !permanent {
        du_refresh(app, st, recycle_bins(&all));
    }
    for d in out.iter_mut().filter(|d| inexact.iter().any(|p| p.eq_ignore_ascii_case(&d.path))) {
        d.inexact = true;
    }
    Ok(out)
}

/// false = chắc chắn không còn (sau khi xoá, sau lệnh của menu Windows). Không đọc được thì coi là còn.
#[tauri::command(rename_all = "snake_case")]
pub async fn du_exists(path: String) -> Result<bool, String> {
    // hỏi ổ đĩa: đường dẫn trên ổ mạng đã ngắt có thể chờ vài giây
    blocking(move || !shell::gone(&path)).await
}

/// Mở trong Explorer: thư mục -> mở thư mục; tệp -> mở thư mục chứa và chọn tệp.
#[tauri::command(rename_all = "snake_case")]
pub async fn du_open(path: String, is_dir: bool) -> Result<(), String> {
    blocking(move || {
        // đưa đường dẫn của một tệp cho Explorer là chạy tệp đó
        if is_dir && !std::path::Path::new(&path).is_file() {
            shell::open_folder(&path)
        } else {
            proc_actions::open_location(&path)
        }
    })
    .await?
}

fn main_hwnd(window: &tauri::WebviewWindow) -> Result<isize, String> {
    window.hwnd().map(|h| h.0 as isize).map_err(|e| tr!("app.err.no_window", e = e))
}

/// Chạy `f(hwnd)` trên luồng giao diện (menu của Windows cần luồng sở hữu cửa sổ).
async fn on_ui<T: Send + 'static>(window: tauri::WebviewWindow, f: impl FnOnce(windows::Win32::Foundation::HWND) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    let hwnd = main_hwnd(&window)?;
    let (tx, rx) = std::sync::mpsc::channel();
    window
        .run_on_main_thread(move || {
            let _ = tx.send(f(windows::Win32::Foundation::HWND(hwnd as *mut std::ffi::c_void)));
        })
        .map_err(|e| e.to_string())?;
    blocking(move || rx.recv().map_err(|_| tr!("du.err.menu_cancelled"))).await??
}

/// Menu chuột phải gốc của Windows cho `path` (kèm "Quét thư mục này", "Đo lại thư mục này" nếu là thư mục). Chỉ khi app chạy quyền thường: lệnh
/// trong menu chạy bằng quyền của app, và chương trình khác thêm được lệnh của nó vào menu. Err -> giao diện mở menu riêng.
#[tauri::command(rename_all = "snake_case")]
pub async fn du_menu(window: tauri::WebviewWindow, state: St<'_>, path: String, is_dir: bool, shift: bool) -> Result<shell::MenuPick, String> {
    if crate::is_elevated() {
        return Err(tr!("du.err.menu_admin"));
    }
    // Windows sẽ hiểu tên này thành mục khác và mở menu của mục đó
    if du::odd_name(&path) {
        return Err(tr!("du.err.odd_name"));
    }
    // gốc của lần quét thì đo lại = "Quét lại"
    let inner = du_current(&state).is_some_and(|s| !s.root.eq_ignore_ascii_case(&path));
    on_ui(window, move |hwnd| {
        let mut ids: Vec<(&str, &str)> = Vec::new();
        if is_dir {
            ids.push(("scan", "du.menu.scan"));
            if inner {
                ids.push(("measure", "du.menu.measure"));
            }
            ids.push(("ask_ai", "du.menu.ask_ai"));
        }
        ids.push(("copy_path", "du.menu.copy_path"));
        let labels: Vec<String> = ids.iter().map(|&(_, k)| tr!(k)).collect();
        let items: Vec<(&str, &str)> = ids.iter().zip(&labels).map(|(&(id, _), l)| (id, l.as_str())).collect();
        shell::context_menu(hwnd, &path, &items, shift)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn du_pick_folder(window: tauri::WebviewWindow) -> Result<Option<String>, String> {
    let owner = main_hwnd(&window)?;
    blocking(move || shell::pick_folder(owner)).await?
}

/// Thư mục con của một thư mục, cho hộp chọn của app (cửa sổ quyền Admin không dùng hộp chọn của Windows).
#[tauri::command]
pub async fn fs_dirs(path: String) -> Result<du::Dirs, String> {
    blocking(move || du::subfolders(&path)).await?
}

// ---------------- Biến môi trường ----------------

/// Biến người dùng + hệ thống đã phân tích (mục Path còn tồn tại / trùng…) + lịch sử thay đổi. ~1–5 ms.
#[tauri::command]
pub async fn env_list() -> Result<crate::core::env_vars::ListOut, String> {
    blocking(crate::core::env_vars::list).await
}

/// Kiểm các mục vừa gõ trong ngăn sửa (chưa lưu): mở rộng %TÊN%, còn tồn tại không.
#[tauri::command]
pub async fn env_check(entries: Vec<String>) -> Result<Vec<crate::core::env_vars::Entry>, String> {
    blocking(move || crate::core::env_vars::check(&entries)).await
}

/// Đặt (`value`) hoặc xoá (`value: null`) biến `name` của `scope` (user|system). `base` = giá trị gốc giao diện đang giữ (null =
/// chưa có biến); trong Windows đã khác -> không ghi, trả `conflict`.
#[tauri::command]
pub async fn env_set(scope: String, name: String, value: Option<String>, base: Option<String>) -> Result<crate::core::env_vars::Outcome, String> {
    blocking(move || {
        let r = crate::core::env_vars::set(&scope, &name, value, base.as_deref());
        if let Err(e) = &r {
            util::log_line(&format!("[Biến môi trường] Không đổi được {name} ({scope}): {}", plain(e)));
        }
        r
    })
    .await?
}

/// Xoá lịch sử hoàn tác (giữ giá trị cũ của các biến đã sửa).
#[tauri::command]
pub async fn env_history_clear() -> Result<(), String> {
    blocking(crate::core::env_vars::clear_history).await?
}

/// Hoàn tác thay đổi `id` của lịch sử. `old` = giá trị sẽ được đặt lại mà trang đang hiện (null = xoá biến).
#[tauri::command]
pub async fn env_restore(id: u64, old: Option<String>) -> Result<crate::core::env_vars::Outcome, String> {
    blocking(move || {
        let r = crate::core::env_vars::restore(id, old.as_deref());
        if let Err(e) = &r {
            util::log_line(&format!("[Biến môi trường] Không hoàn tác được: {}", plain(e)));
        }
        r
    })
    .await?
}

// ---------------- Cổng (ports) ----------------

/// Cổng TCP đang nghe (và UDP nếu `udp`) kèm tiến trình giữ cổng. Trang Cổng gọi định kỳ khi đang mở.
/// Tên / CPU / RAM lấy từ lần đo gần nhất của monitor (chỉ cho các PID này), không đo lại.
#[tauri::command]
pub async fn ports_list(state: St<'_>, udp: bool) -> Result<crate::core::ports::PortsOut, String> {
    let st = state.inner().clone();
    blocking(move || {
        let t = std::time::Instant::now();
        let mut uses = crate::core::ports::list(udp)?;
        let mut pids: Vec<u32> = uses.iter().map(|u| u.pid).collect();
        pids.sort_unstable();
        pids.dedup();
        *lock(&st.port_pids) = (std::time::Instant::now(), pids);
        let pending = fill_port_procs(&st, &mut uses);
        if pending {
            st.wake(); // đo ngay để lần hỏi sau có CPU
        }
        Ok(crate::core::ports::PortsOut { uses, took_ms: t.elapsed().as_secs_f64() * 1000.0, pending })
    })
    .await?
}

/// Điền tên / CPU / RAM của tiến trình giữ cổng từ lần đo gần nhất của monitor. PID chưa có ở đó (hoặc lần đo đã cũ: PID có thể đã sang
/// chương trình khác) thì tra ngay tên và RAM. Trả true nếu còn PID chưa có CPU.
fn fill_port_procs(st: &AppState, uses: &mut [crate::core::ports::PortUse]) -> bool {
    use crate::core::procs::{lookup, Lookup, ProcStatic};
    let block = |p: &ProcStatic| if p.own { "own" } else { crate::core::trust::end_block(p.pid, &p.name, &p.exe) };
    let mut todo: Vec<u32> = Vec::new();
    {
        let pp = lock(&st.port_procs);
        let fresh = pp.0.is_some_and(|t| t.elapsed().as_millis() < crate::state::PORT_WATCH_MS);
        for u in uses.iter_mut() {
            match pp.1.get(&u.pid).filter(|_| fresh) {
                Some(p) => {
                    u.name.clone_from(&p.name);
                    u.exe.clone_from(&p.exe);
                    u.start_ms = p.start_ms;
                    u.block = if p.own { "own" } else { crate::core::trust::end_block(u.pid, &u.name, &u.exe) };
                    u.cpu = p.cpu;
                    u.mem = p.mem;
                }
                None => todo.push(u.pid),
            }
        }
    }
    if todo.is_empty() {
        return false;
    }
    todo.sort_unstable();
    todo.dedup();
    let Some(found) = lookup(&todo) else { return true };
    let mut pending = false;
    for u in uses.iter_mut() {
        match found.get(&u.pid) {
            Some(Lookup::Alive { data, mem }) => {
                (u.name, u.exe, u.start_ms) = (data.name.clone(), data.exe.clone(), data.start_ms);
                u.block = block(data);
                u.mem = *mem;
                pending = true;
            }
            Some(Lookup::Gone(heirs)) => {
                u.block = "gone";
                u.holders = heirs.iter().map(|p| crate::core::ports::Holder { pid: p.pid, name: p.name.clone(), start_ms: p.start_ms, block: block(p) }).collect();
            }
            None => {}
        }
    }
    pending
}

/// Cổng không có ai nghe thì có mở được không: "free" | "reserved" (Windows giữ chỗ) | "held" (có chương trình gắn mà không nghe).
#[tauri::command]
pub async fn port_probe(port: u16) -> Result<&'static str, String> {
    blocking(move || crate::core::ports::probe(port)).await
}

/// Mở http://localhost:<port> trong trình duyệt mặc định.
#[tauri::command]
pub async fn open_port(port: u16) -> Result<(), String> {
    blocking(move || crate::core::ports::open_local(port)).await?
}

/// Mở công cụ của Windows (services / tasks / startup_folder / storage). Chỉ nhận tên trong danh sách cho phép; mở bằng
/// đường dẫn tuyệt đối, không qua ShellExecute (shell::open_tool).
#[tauri::command]
pub async fn open_tool(name: String) -> Result<(), String> {
    if !matches!(name.as_str(), "services" | "tasks" | "startup_folder" | "storage") {
        return Err(tr!("app.err.bad_tool"));
    }
    blocking(move || shell::open_tool(&name)).await?
}

/// Dữ liệu chỉ app có, cho bộ tool của trợ lý (lịch sử hiệu năng, kết quả quét ổ đĩa / dọn dẹp).
pub(crate) struct AppView(pub(crate) Arc<AppState>);

impl crate::core::agent_tools::AppData for AppView {
    fn history(&self, minutes: u32) -> Option<String> {
        let keep = self.0.history_ms.load(Ordering::Relaxed);
        let total = self.0.total_mem.load(Ordering::Relaxed);
        let names = lock(&self.0.names);
        lock(&self.0.history).summary(chrono::Utc::now().timestamp_millis(), minutes, keep, total, &names)
    }

    fn live(&self) -> Option<Arc<crate::core::live::Live>> {
        self.0.want_live();
        lock(&self.0.live).clone()
    }

    fn disk_summary(&self, focus: Option<&str>) -> Option<String> {
        let scan = lock(&self.0.du).clone()?;
        Some(scan.ai_summary(focus))
    }

    fn disk_scan(&self) -> Option<Arc<du::Scan>> {
        lock(&self.0.du).clone()
    }

    fn cleaner(&self) -> Option<&crate::core::cleanup::Cleaner> {
        Some(&self.0.cleanup)
    }

    fn app_info(&self) -> String {
        let ms = self.0.interval_ms.load(Ordering::Relaxed);
        format!(
            "Vietnamese's Ultimate W App {} · chạy quyền Admin: {} · cập nhật giao diện: {} · giữ lịch sử hiệu năng: {} phút",
            env!("CARGO_PKG_VERSION"),
            if crate::is_elevated() { "có" } else { "không" },
            if ms == 0 { "tạm dừng".to_owned() } else { format!("mỗi {ms} ms") },
            self.0.history_ms.load(Ordering::Relaxed) / 60_000
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::Mutex;

    /// Dọn là xoá hẳn, nên log nói rõ đã dọn thư mục nào; nhóm có hàng chục thư mục cũng chỉ một dòng.
    #[test]
    fn a_cleanup_leaves_one_short_line_per_item() {
        let item = |id: &str, name: &str, paths: &[&str]| cleanup::ItemOut { id: id.into(), name: name.into(), paths: paths.iter().map(|p| p.to_string()).collect(), ..Default::default() };
        let out = cleanup::ApplyOut {
            results: vec![
                cleanup::ItemResult { id: "a".into(), removed: 12, bytes: 3 << 20, skipped: 2, kept_recent: 1, error: Some("một phần".into()), ..Default::default() },
                cleanup::ItemResult { id: "recycle".into(), removed: 4, ..Default::default() },
            ],
            items: vec![item("a", "Trình duyệt", &[r"C:\1", r"C:\2", r"C:\3", r"C:\4", r"C:\5"]), item("recycle", "Thùng rác", &[])],
            took_ms: 0.0,
        };
        let all = cleanup_log(&out, &HashMap::new());
        assert!(all[0].contains("Trình duyệt: xoá 12 tệp") && all[0].contains("bỏ qua 2; giữ 1 tệp mới; lỗi: một phần – C:\\1; C:\\2; C:\\3; và 2 mục nữa"), "{}", all[0]);
        assert!(all[1].starts_with("[Dọn dẹp] Thùng rác: xoá 4 tệp") && !all[1].contains('–'), "{}", all[1]);
        let part = cleanup_log(&out, &HashMap::from([("a".to_string(), vec![1])]));
        assert!(part[0].ends_with(r"– C:\2"), "{}", part[0]);
    }

    fn du_wait(s: &du::Scan) {
        while !s.is_done() {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// Lượt của một cuộc được giữ ngay khi gửi: gửi chồng thì báo bận, bấm Dừng trước khi đọc xong cấu hình vẫn có tác dụng.
    #[test]
    fn a_chat_has_one_turn_and_stop_works_at_once() {
        let st = Arc::new(AppState::new());
        let turn = begin_turn(&st, "a").unwrap();
        assert!(begin_turn(&st, "a").is_err());
        let other = begin_turn(&st, "b").unwrap();
        st.ai_cancel.lock().unwrap()["a"].stop();
        assert!(turn.stop.is_set() && !other.stop.is_set());
        drop(turn);
        assert!(!begin_turn(&st, "a").unwrap().stop.is_set(), "lượt mới không mang cờ cũ");
    }

    /// Lượt trả lời sập giữa chừng: giao diện nhận đúng một sự kiện lỗi, và lúc nhận được thì đã hỏi tiếp được.
    #[test]
    fn a_turn_that_crashes_ends_with_an_error_and_frees_the_chat() {
        let st = Arc::new(AppState::new());
        let seen = Mutex::new(Vec::new());
        let emit = |e: ai::AiEvent| {
            let free = begin_turn(&st, "a").is_ok();
            seen.lock().unwrap().push((serde_json::to_value(&e).unwrap()["kind"].clone(), free));
        };
        run_turn(begin_turn(&st, "a").unwrap(), &emit, |emit| {
            emit(ai::AiEvent::Thinking { chat_id: "a".into() });
            panic!("thử sập giữa lượt");
        });
        run_turn(begin_turn(&st, "a").unwrap(), &emit, |emit| emit(ai::AiEvent::Error { chat_id: "a".into(), message: "x".into(), save_error: None }));
        assert_eq!(*seen.lock().unwrap(), [("thinking".into(), false), ("error".into(), true), ("error".into(), true)]);
    }

    #[test]
    fn a_crash_in_heavy_work_becomes_a_readable_error() {
        let r: Result<(), String> = tauri::async_runtime::block_on(blocking(|| panic!("thử sập")));
        assert_eq!(r, Err(tr!("errors.internal")));
        let names = ["a", "sập", "b"].map(String::from);
        let r = svc_rounds(&names, |n| if n == "sập" { panic!("thử sập") } else { Ok(()) });
        assert_eq!(r.iter().map(Result::is_ok).collect::<Vec<_>>(), [true, false, true]);
    }

    /// Thư mục gõ sai không làm mất kết quả đang hiện; lần bắt đầu cũ xong sau thì bị bỏ, không đè lên lần mới hơn.
    #[test]
    fn a_failed_or_late_start_keeps_the_scan_on_screen() {
        let dir = std::env::temp_dir().join(format!("fomeg-du-begin-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("a")).unwrap();
        let root = dir.to_string_lossy().into_owned();
        let st = AppState::new();
        let next = || st.du_seq.fetch_add(1, Ordering::SeqCst) + 1;
        let first = du_begin(&st, next(), &root).unwrap().unwrap();
        assert!(du_begin(&st, next(), &dir.join("khong-co").to_string_lossy()).is_err());
        assert!(du_current(&st).is_some_and(|s| Arc::ptr_eq(&s, &first)) && !first.progress().cancelled);
        let (old, new) = (next(), next());
        let shown = du_begin(&st, new, &root).unwrap().unwrap();
        assert!(du_begin(&st, old, &root).unwrap().is_none());
        assert!(du_current(&st).is_some_and(|s| Arc::ptr_eq(&s, &shown)));
        assert!(first.progress().cancelled, "lần bị thay phải dừng");
        du_wait(&shown);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Dọn cache của một trình duyệt là hàng trăm thư mục: mọi thư mục đều được đo lại, và giao diện nhận đủ các đường dẫn đã đổi.
    #[test]
    fn every_cleaned_folder_is_measured_again() {
        let dir = std::env::temp_dir().join(format!("fomeg-du-clean-{}", std::process::id()));
        let subs: Vec<std::path::PathBuf> = (0..30).map(|i| dir.join(format!("Cache{i}"))).collect();
        for (i, s) in subs.iter().enumerate() {
            std::fs::create_dir_all(s).unwrap();
            std::fs::write(s.join("x.bin"), vec![0u8; 1000 + i]).unwrap();
        }
        let scan = du::Scan::start(1, &dir.to_string_lossy()).unwrap();
        du_wait(&scan);
        for s in &subs {
            std::fs::remove_file(s.join("x.bin")).unwrap();
        }
        let mut paths: Vec<String> = subs.iter().map(|s| s.to_string_lossy().into_owned()).collect();
        let seen = Mutex::new(Vec::new());
        du_remeasure(&scan, &mut paths, std::time::Duration::from_secs(20), std::time::Duration::from_millis(5), |c| seen.lock().unwrap().push(c.to_vec()));
        assert_eq!(scan.children(0, "size", true, 100).unwrap().node.size, 0);
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.concat(), paths);
        assert!(paths[0].ends_with("Cache29"), "nhánh lớn trước");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn recycled_items_move_to_the_bin_of_their_drive() {
        let p = |v: &[&str]| recycle_bins(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(p(&[r"c:\a", r"C:\b\c", r"D:\x", r"\\may\chung\y"]), [r"C:\$Recycle.Bin", r"D:\$Recycle.Bin"]);
    }

    /// Dừng cả nhóm: dịch vụ còn dịch vụ khác chạy nhờ nó được thử lại tới khi cả chuỗi dừng, không báo lỗi oan.
    #[test]
    fn a_chain_of_services_stops_in_the_right_order() {
        let uses = [("mang", "vpn"), ("vpn", "giao-dien"), ("dia", "sao-luu-ngoai-nhom")];
        let running = Mutex::new(HashSet::from(["mang", "vpn", "giao-dien", "dia", "sao-luu-ngoai-nhom"]));
        let names: Vec<String> = ["mang", "vpn", "giao-dien", "dia", "khong-co"].map(String::from).to_vec();
        let calls = Mutex::new(0);
        let r = svc_rounds(&names, |n| {
            *calls.lock().unwrap() += 1;
            let mut on = running.lock().unwrap();
            if n == "khong-co" {
                return Err("không thấy".to_string().into());
            }
            if uses.iter().any(|(a, b)| *a == n && on.contains(b)) {
                return Err(SvcErr { text: "còn dịch vụ phụ thuộc".into(), dependents: true });
            }
            on.remove(n);
            Ok(n.to_string())
        });
        assert_eq!(r.iter().map(Result::is_ok).collect::<Vec<_>>(), [true, true, true, false, false]);
        assert_eq!(*running.lock().unwrap(), HashSet::from(["dia", "sao-luu-ngoai-nhom"]));
        assert!(*calls.lock().unwrap() <= 5 + 3 + 2 + 1, "không thử mãi");
    }
}
