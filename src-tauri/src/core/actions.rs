use std::path::Path;

use super::changes::Batch;
use super::registry;
use super::scan::{refresh_service, svc_base, svc_item};
use super::services::SvcErr;
use super::util::log_line;
use crate::tr;
use super::{services, tasks, Item};

/// Bật/tắt một mục khởi động. Trả về item đã cập nhật; điều đã đổi được ghi vào `log` (lịch sử để hoàn tác).
pub fn toggle(mut it: Item, on: bool, log: &Batch) -> Result<Item, String> {
    if it.on == on {
        return Ok(it);
    }
    match it.kind.as_str() {
        "Run" | "Folder" => registry::set_approved(&it.key1, &it.key2, on)?,
        "RegMove" => {
            if on {
                registry::restore(&it)?;
                it.key3.clear();
                it.user_backup = false;
            } else {
                it.key3 = registry::stash(&it)?;
            }
            // giá trị bị dời đi thì log giữ lại lệnh (đã che bí mật) để còn dựng lại được bằng tay
            log_line(&format!("[RegMove] {}: {}", it.key2, super::secrets::redact(&it.command)));
        }
        "Task" => tasks::set_enabled(&it.key1, &it.key2, on)?,
        "Service" | "Svc" => {
            // đọc lại trước: chương trình khác có thể đã đổi nó sau lần quét (đang "Tắt hẳn" thì không kéo về Thủ công)
            let mut now = services::query_one(&it.key1)?;
            let was = now.start_type.clone();
            if is_auto(&was) != on {
                if on { services::turn_on(&it.key1)? } else { services::set_mode(&it.key1, "demand")? }
                super::svc_off::note(svc_base(&it), !on);
                log_line(&format!("[{}] {} ({}): {} -> {}", it.kind, it.name, it.source, was, if on { "BẬT" } else { "TẮT" }));
                now.start_type = if on { "auto" } else { "demand" }.into();
            }
            // đã đổi xong thì không báo lỗi chỉ vì lần đọc lại không được
            let fresh = refresh_service(&it.key1).unwrap_or_else(|_| Item { publisher: it.publisher.clone(), is_ms: it.is_ms, ..svc_item(now) });
            log.service(svc_base(&fresh), &was, &fresh.start_type);
            return Ok(Item { kind: it.kind, id: it.id, source: it.source, shared: it.shared, ..fresh });
        }
        "Packaged" => registry::set_packaged(&it.key1, on)?,
        _ => return Err(tr!("startup.err.kind_unsupported")),
    }
    it.on = on;
    log.item(&it.id, on);
    log_line(&format!("[{}] {} ({}) -> {}", it.kind, it.name, it.source, if on { "BẬT" } else { "TẮT" }));
    Ok(it)
}

fn is_auto(start_type: &str) -> bool {
    start_type == "auto" || start_type == "delayed"
}

/// None = đã đổi xong nhưng không đọc lại được dịch vụ.
pub fn service_mode(name: &str, mode: &str, log: &Batch) -> Result<Option<Item>, SvcErr> {
    let before = services::query_one(name).ok().map(svc_item);
    services::set_mode(name, mode)?;
    let was = before.as_ref().map_or("?", |b| b.start_type.as_str());
    log_line(&format!("[Dịch vụ] {name}: {was} -> {mode}"));
    let fresh = refresh_service(name).ok();
    if let Some(b) = &before {
        log.service(svc_base(b), was, fresh.as_ref().map_or(mode, |s| s.start_type.as_str()));
        // chỉ nhớ dịch vụ app chuyển từ Tự động đi; Thủ công -> Tắt hẳn vẫn giữ điều đã nhớ
        if is_auto(mode) || is_auto(was) {
            super::svc_off::note(svc_base(b), !is_auto(mode));
        }
    }
    Ok(fresh)
}

pub fn service_control(name: &str, start: bool) -> Result<Option<Item>, SvcErr> {
    services::control(name, start)?;
    log_line(&format!("[Dịch vụ] {} -> {}", name, if start { "CHẠY" } else { "DỪNG" }));
    Ok(refresh_service(name).ok())
}

/// Chọn tệp của mục trong Explorer; tệp không còn thì mở nơi mục được lưu.
pub fn open_location(it: &Item) -> Result<(), String> {
    let fp = it.file_path.replace('/', "\\");
    if !fp.is_empty() && Path::new(&fp).exists() {
        return super::proc_actions::open_location(&fp);
    }
    match it.kind.as_str() {
        "Task" => super::shell::open_tool("tasks"),
        "Service" | "Svc" => super::shell::open_tool("services"),
        "Folder" => super::shell::open_folder(&it.key3),
        kind => {
            registry::set_regedit_last_key(if kind == "Run" { &it.key3 } else { &it.key1 });
            super::shell::open_regedit()
        }
    }
}
