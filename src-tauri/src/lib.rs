// Vietnamese's Ultimate W App (quản lý khởi động, dịch vụ, tiến trình, hiệu năng Windows) – backend Tauri.
// Mọi việc nặng chạy trong spawn_blocking / luồng riêng để giao diện không bao giờ bị treo.
// bài test gọi thẳng cmd, registry… cho gọn
#![cfg_attr(test, allow(clippy::disallowed_methods))]
pub mod core;

// Chuỗi đa ngôn ngữ của backend (locales/*.yml, vi mặc định). Dùng qua macro `tr!` (core/i18n.rs).
rust_i18n::i18n!("locales", fallback = "vi");
mod commands;
mod monitor;
mod state;
mod tray;
mod update;
mod webview_guard;
mod window_place;

use std::sync::atomic::Ordering;
use std::sync::Arc;

use tauri::Manager;

/// Lệnh chạy ngay trên luồng cửa sổ mà sập thì chỉ lệnh đó báo lỗi, app không đóng.
fn guarded(run: impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static) -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    move |invoke| {
        let back = invoke.resolver.clone();
        crate::core::crash::caught(|| run(invoke)).unwrap_or_else(|| {
            back.reject(tr!("errors.internal"));
            true
        })
    }
}

pub(crate) fn is_elevated() -> bool {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut tok = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).is_err() {
            return false;
        }
        let mut el = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            tok,
            TokenElevation,
            Some(&mut el as *mut _ as *mut std::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(tok);
        ok && el.TokenIsElevated != 0
    }
}

/// fomeg-windows-app-mcp.exe nhúng trong exe của app (rỗng ở bản dev / khi chưa build MCP). Xem main.rs.
pub(crate) static MCP_EXE: std::sync::OnceLock<&'static [u8]> = std::sync::OnceLock::new();

pub fn run(mcp_exe: &'static [u8]) {
    // Bản release có thể được mở lại bằng quyền Admin (core/elevate.rs): bỏ các biến môi trường của tài khoản có thể khiến app nạp mã
    // lạ, ghim windir / SystemRoot. Phải là việc đầu tiên, khi chưa có luồng nào.
    if !cfg!(debug_assertions) {
        crate::core::harden::harden_env();
    }
    // mở cùng Windows và chưa hiện cửa sổ lần nào: sập thì chỉ ghi log
    crate::core::crash::install(|| tray::launch_state() == (true, false));
    let _ = MCP_EXE.set(mcp_exe);
    // Windows tự mở app lúc đăng nhập (core/autostart.rs): cửa sổ nằm ẩn ở khay tới khi người dùng mở.
    let autostart = std::env::args_os().skip(1).any(|a| a == crate::core::autostart::ARG);
    // mở lại bằng quyền Admin: chờ bản cũ thoát hẳn
    crate::core::elevate::wait_for_previous();
    // một bản mỗi phiên: app đang chạy (có thể đang ở khay) thì báo nó hiện cửa sổ rồi thoát; bản mở cùng Windows thì chỉ thoát
    if !tray::acquire(autostart) {
        return;
    }
    tray::set_launch(autostart);
    // dữ liệu của tên cũ (QuanLyKhoiDong) -> tên mới; phải trước khi tạo webview
    crate::core::migrate::run();
    // lần trước tắt đột ngột khi vừa mở thì lần này giao diện chưa quét gì
    crate::core::start_guard::begin();
    // cửa sổ có quyền Admin không dùng hồ sơ trình duyệt lưu trên đĩa của tài khoản; tuỳ chọn giao diện đi qua core/ui_prefs.rs
    let private = crate::core::elevate::is_session();
    let mut context: tauri::Context<tauri::Wry> = tauri::generate_context!();
    context.config_mut().identifier = crate::core::migrate::webview_id().to_string();
    if private {
        for w in &mut context.config_mut().app.windows {
            w.incognito = true;
        }
    }
    let prefs = crate::core::ui_prefs::script(&crate::core::ui_prefs::take(private));
    // Quyền SeDebugPrivilege giúp đọc thông tin và kết thúc tiến trình của người dùng khác (khi chạy Admin).
    crate::core::proc_actions::enable_debug_privilege();
    let st = Arc::new(state::AppState::new());
    // cửa sổ được tạo ẩn; `setup` hiện nó hoặc để nằm ở khay
    st.visible.store(false, Ordering::Relaxed);
    tauri::Builder::default()
        .plugin(update::plugin())
        .plugin(tauri::plugin::Builder::<tauri::Wry>::new("ui-prefs").js_init_script(prefs.unwrap_or_default()).build())
        .manage(st.clone())
        .manage(update::Pending::default())
        // nút đóng: thu xuống khay khi tuỳ chọn bật (tray.rs), không thì thoát như thường
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                tauri::WindowEvent::CloseRequested { api, .. } if tray::keep_open(window.app_handle()) => api.prevent_close(),
                // Windows gửi cả khi thu nhỏ và khi mở lại từ thanh tác vụ
                tauri::WindowEvent::Resized(_) => tray::on_resized(window),
                tauri::WindowEvent::Moved(_) => tray::on_moved(),
                _ => {}
            }
        })
        .setup(move |app| {
            // cửa sổ (tauri.conf.json) đã tạo xong trước khi vào đây: chương trình app mở không thừa hưởng thiết lập WebView2 của app
            if !cfg!(debug_assertions) {
                crate::core::harden::clear_webview_env();
            }
            monitor::spawn(app.handle().clone(), st.clone());
            // phiên Admin không ở lại khay: đóng cửa sổ là thoát hẳn
            if !crate::core::elevate::is_session() {
                tray::setup(app.handle());
            }
            tray::listen(app.handle().clone());
            webview_guard::watch(app.handle());
            // Agent bên ngoài (fomeg-windows-app-mcp) hỏi dữ liệu sống của app qua named pipe – chỉ đọc. Kèm giải MCP nhúng ra đĩa.
            crate::core::agent_pipe::spawn(crate::core::agent_pipe::pipe_name(), Arc::new(commands::AppView(st.clone())));
            if !mcp_exe.is_empty() {
                std::thread::spawn(move || {
                    if let Err(e) = crate::core::mcp::install(mcp_exe) {
                        crate::core::util::log_line(&format!("[MCP] Không giải được fomeg-windows-app-mcp.exe: {e}"));
                    }
                });
            }
            tray::retitle(app.handle());
            if let Some(h) = app.get_webview_window("main").and_then(|w| w.hwnd().ok()) {
                window_place::restore(h);
                crate::core::ask::set_owner(h);
            }
            // Cửa sổ được tạo ẩn (tauri.conf.json `visible: false`). Mở bình thường: hiện ngay. Mở cùng Windows: nằm ở khay,
            // trừ khi không tạo được icon khay (không thì app chạy mà không có cách nào mở ra); icon chưa hiện thì tray.rs thử lại.
            if !autostart || !tray::ready() {
                tray::show(app.handle());
            } else {
                tray::stay_hidden(app.handle());
            }
            Ok(())
        })
        .invoke_handler(guarded(tauri::generate_handler![
            update::update_info,
            update::update_check,
            update::update_install,
            update::update_cancel,
            commands::scan,
            commands::toggle_items,
            commands::service_set_mode,
            commands::changes_list,
            commands::changes_clear,
            commands::service_control,
            commands::service_states,
            commands::open_location,
            commands::get_settings,
            commands::set_log_dir,
            commands::set_restart_apps,
            commands::open_log,
            commands::mcp_info,
            commands::mcp_install,
            commands::system_info,
            commands::metrics_history,
            commands::set_interval,
            commands::set_idle_interval,
            commands::set_history_len,
            commands::set_locale,
            commands::set_close_to_tray,
            commands::quit_app,
            commands::launch_info,
            commands::start_begin,
            commands::autostart_get,
            commands::autostart_set,
            commands::relaunch_admin,
            commands::ui_prefs_save,
            commands::set_zoom,
            commands::set_visible,
            commands::set_watch,
            commands::proc_kill,
            commands::proc_lookup,
            commands::proc_restart,
            commands::proc_open_location,
            commands::proc_properties,
            commands::proc_set_priority,
            commands::get_icons,
            commands::ports_list,
            commands::port_probe,
            commands::open_port,
            commands::open_tool,
            commands::ai_get_config,
            commands::ai_set_config,
            commands::mask_secrets,
            commands::ai_list_models,
            commands::ai_send,
            commands::ai_cancel,
            commands::ai_reset,
            commands::ai_chats_list,
            commands::ai_chat_open,
            commands::ai_chat_save,
            commands::ai_chat_delete,
            commands::ai_chats_clear,
            commands::apps_list,
            commands::apps_measure,
            commands::apps_measure_stop,
            commands::apps_uninstall,
            commands::apps_modify,
            commands::apps_remove_entry,
            commands::apps_uninstall_stop,
            commands::apps_open,
            commands::apps_related,
            commands::leftovers_scan,
            commands::leftovers_delete,
            commands::leftovers_remove_packages,
            commands::leftovers_forget,
            commands::cleanup_scan,
            commands::cleanup_apply,
            commands::du_drives,
            commands::du_start,
            commands::du_progress,
            commands::du_children,
            commands::du_biggest,
            commands::du_files,
            commands::du_cancel,
            commands::du_close,
            commands::du_sync_paths,
            commands::du_delete,
            commands::du_delete_paths,
            commands::du_lookup,
            commands::du_exists,
            commands::du_open,
            commands::du_menu,
            commands::du_pick_folder,
            commands::fs_dirs,
            commands::env_list,
            commands::env_check,
            commands::env_set,
            commands::env_history_clear,
            commands::env_restore
        ]))
        .build(context)
        .expect("lỗi khi chạy ứng dụng")
        .run(|_, e| {
            if matches!(e, tauri::RunEvent::Exit) {
                crate::core::start_guard::settle();
            }
        });
}
