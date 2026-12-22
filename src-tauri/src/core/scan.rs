// Quét song song mọi nguồn, sau đó đọc nhà phát hành (có cache) song song.
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use crate::tr;

use super::crash::caught;
use super::services::{self, SvcInfo};
use super::util::{cached_ms_paths, cached_publisher, exe_path, file_missing, is_ms_publisher, on_network, program_missing, publisher, saved_network_drives};
use super::{track, trust};
use super::{folders, is_critical, registry, tasks, Item, ScanResult};

fn timed<T>(f: impl FnOnce() -> T) -> (T, u64) {
    let t = Instant::now();
    let r = f();
    (r, t.elapsed().as_millis() as u64)
}

pub fn run() -> ScanResult {
    let t0 = Instant::now();
    let mut res = ScanResult::default();

    let (reg, fold, task, svc) = std::thread::scope(|s| {
        // chữ ký của các tệp Microsoft đã gặp ở lần trước: kiểm luôn trong lúc chờ Task Scheduler
        s.spawn(|| in_parallel(&cached_ms_paths(), |p| {
            trust::ms_file(p);
        }));
        let reg = s.spawn(|| timed(|| {
            let mut v = Vec::new();
            let skipped = registry::scan(&mut v);
            (v, skipped)
        }));
        let fold = s.spawn(|| timed(|| {
            let mut v = Vec::new();
            folders::scan(&mut v);
            v
        }));
        let task = s.spawn(|| timed(|| {
            let mut v = Vec::new();
            let r = tasks::scan(&mut v);
            (v, r)
        }));
        let svc = s.spawn(|| timed(services::enumerate));
        (reg.join(), fold.join(), task.join(), svc.join())
    });

    let mut startup: Vec<Item> = Vec::with_capacity(512);
    match reg {
        Ok(((v, skipped), ms)) => {
            startup.extend(v);
            if skipped > 0 {
                res.warnings.push(tr!("startup.scan.warn_values", n = skipped));
            }
            res.timings.push(("Registry + MSIX".into(), ms));
        }
        Err(_) => res.warnings.push(tr!("startup.scan.err_registry")),
    }
    match fold {
        Ok((v, ms)) => {
            startup.extend(v);
            res.timings.push((tr!("startup.scan.t_folders"), ms));
        }
        Err(_) => res.warnings.push(tr!("startup.scan.err_folders")),
    }
    match task {
        Ok(((v, r), ms)) => {
            startup.extend(v);
            match r {
                Ok(0) => {}
                Ok(n) => res.warnings.push(tr!("startup.scan.warn_task_folders", n = n)),
                Err(e) => res.warnings.push(format!("Scheduled Task: {e}")),
            }
            res.timings.push(("Scheduled Task".into(), ms));
        }
        Err(_) => res.warnings.push(tr!("startup.scan.err_tasks")),
    }
    let svcs: Vec<SvcInfo> = match svc {
        Ok((Ok((v, missing)), ms)) => {
            res.timings.push((tr!("startup.scan.t_services"), ms));
            if missing > 0 {
                res.warnings.push(tr!("startup.scan.warn_services_missing", n = missing));
            }
            v
        }
        Ok((Err(e), _)) => {
            res.warnings.push(tr!("startup.scan.warn_services", e = e));
            Vec::new()
        }
        Err(_) => {
            res.warnings.push(tr!("startup.scan.err_services"));
            Vec::new()
        }
    };

    let mut services: Vec<Item> = svcs.into_iter().map(svc_item).collect();

    // Nhà phát hành: gom đường dẫn chưa có trong cache rồi đọc song song.
    let (_, pub_ms) = timed(|| {
        let mut todo: Vec<String> = startup
            .iter()
            .filter(|i| i.kind != "Packaged")
            .chain(services.iter())
            .map(|i| i.file_path.clone())
            .filter(|p| !p.is_empty() && cached_publisher(p).is_none())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        todo.sort();
        in_parallel(&todo, |p| {
            publisher(p);
        });
    });
    // Tệp tự khai là của Microsoft mà nằm ngoài thư mục Windows: kiểm chữ ký song song (nhớ tới khi đóng app).
    let (_, sign_ms) = timed(|| {
        let todo: Vec<String> = startup
            .iter()
            .chain(services.iter())
            .filter(|i| i.kind != "Packaged" && !trust::in_windows(&i.file_path) && is_ms_publisher(&publisher(&i.file_path)))
            .map(|i| i.file_path.clone())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        in_parallel(&todo, |p| {
            trust::ms_file(p);
        });
    });
    res.timings.push((tr!("startup.scan.t_publisher"), pub_ms + sign_ms));

    let saved = saved_network_drives();
    for it in startup.iter_mut().chain(services.iter_mut()) {
        if it.kind != "Packaged" {
            it.publisher = publisher(&it.file_path);
            it.network = on_network(&it.file_path, &saved);
            it.missing = file_gone(it);
            // Task trong \Microsoft\ đã được đánh dấu is_ms từ trước (chỉ Admin tạo được ở đó).
            it.is_ms = it.is_ms || trust::is_ms(it);
            name_host(it);
        }
    }
    for it in &mut startup {
        it.untracked = !track::is_service(it) && track::matcher(it).is_none();
    }
    super::util::save_publisher_cache();

    // Số dịch vụ dùng chung một tiến trình.
    let mut shared: HashMap<u32, u32> = HashMap::new();
    for s in services.iter().filter(|s| s.pid > 0) {
        *shared.entry(s.pid).or_insert(0) += 1;
    }
    for s in services.iter_mut() {
        s.shared = if s.pid > 0 { shared[&s.pid] } else { 0 };
    }

    // Dịch vụ cho tab Khởi động: Tự động, Thủ công của bên thứ ba, hoặc do chính app này tắt.
    let off = super::svc_off::names();
    for s in &services {
        if s.on || (s.start_type == "demand" && !s.is_ms) || off.contains(&svc_base(s).to_lowercase()) {
            let mut it = s.clone();
            it.kind = "Service".into();
            it.make_id();
            startup.push(it);
        }
    }

    for it in startup.iter_mut() {
        if it.id.is_empty() {
            it.make_id();
        }
    }
    dedupe_ids(&mut startup);

    res.startup = startup;
    res.services = services;
    res.took_ms = t0.elapsed().as_millis() as u64;
    res
}

/// Tệp chạy của mục không còn trên máy (`Item.missing`).
fn file_gone(it: &Item) -> bool {
    // tác vụ có thể chạy bằng tài khoản khác: `%LOCALAPPDATA%`… của tài khoản đó không phải của mình
    let l = it.command.to_ascii_lowercase();
    if it.kind == "Task" && ["%localappdata%", "%appdata%", "%userprofile%", "%homepath%", "%temp%", "%tmp%", "%username%"].iter().any(|v| l.contains(v)) {
        return false;
    }
    // lối tắt đã cho đúng đường dẫn tệp đích; các loại khác là dòng lệnh, phải chắc đường dẫn được cắt đúng chỗ
    file_missing(&it.file_path) && (it.kind == "Folder" || program_missing(&format!("\"{}\"", it.file_path)))
}

/// Chạy `f` cho từng đường dẫn trên vài luồng.
/// Một tệp làm sập `f` thì chỉ tệp đó không có thông tin.
fn in_parallel(paths: &[String], f: impl Fn(&str) + Sync) {
    if paths.is_empty() {
        return;
    }
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 8);
    let f = &f;
    std::thread::scope(|s| {
        for part in paths.chunks(paths.len().div_ceil(threads)) {
            s.spawn(move || {
                for p in part {
                    caught(|| f(p));
                }
            });
        }
    });
}

fn dedupe_ids(items: &mut [Item]) {
    let mut seen: HashSet<String> = HashSet::new();
    for it in items.iter_mut() {
        let mut n = 1;
        let base = it.id.clone();
        while !seen.insert(it.id.clone()) {
            n += 1;
            it.id = format!("{base}#{n}");
        }
    }
}

/// Tên dịch vụ dùng được qua nhiều lần đăng nhập (bản theo lần đăng nhập: tên bản gốc).
pub fn svc_base(it: &Item) -> &str {
    if it.per_user { services::template_name(&it.key1) } else { &it.key1 }
}

pub fn svc_item(s: SvcInfo) -> Item {
    let file_path = exe_path(&s.path);
    let mut it = Item {
        kind: "Svc".into(),
        on: s.start_type == "auto" || s.start_type == "delayed",
        source: tr!("startup.src.service"),
        critical: is_critical(if s.per_user { services::template_name(&s.name) } else { &s.name }),
        per_user: s.per_user,
        key1: s.name,
        name: s.display,
        command: s.path,
        file_path,
        start_type: s.start_type,
        state: s.state,
        pid: s.pid,
        description: s.description,
        account: s.account,
        ..Default::default()
    };
    it.make_id();
    it
}

/// Dựng lại item dịch vụ (cả bản tab Dịch vụ) sau khi thao tác.
pub fn refresh_service(name: &str) -> Result<Item, String> {
    let info = services::query_one(name)?;
    let mut it = svc_item(info);
    it.publisher = publisher(&it.file_path);
    it.network = on_network(&it.file_path, &saved_network_drives());
    it.missing = file_gone(&it);
    it.is_ms = trust::is_ms(&it);
    name_host(&mut it);
    Ok(it)
}

/// Mục chạy nhờ chương trình của Windows: nhà phát hành của chương trình đó không phải của mục.
fn name_host(it: &mut Item) {
    if !it.is_ms {
        it.host = trust::host(it).to_owned();
        if !it.host.is_empty() {
            it.publisher.clear();
        }
    }
}

#[cfg(test)]
mod missing_tests {
    use super::*;

    fn item(kind: &str, command: &str) -> Item {
        Item { kind: kind.into(), command: command.into(), file_path: exe_path(command), ..Default::default() }
    }

    #[test]
    fn a_missing_file_is_marked_only_when_the_path_is_certain() {
        let d = std::env::temp_dir().join("fomeg khong co").to_string_lossy().into_owned();
        let exe = format!(r"{d}\app.exe");
        assert!(file_gone(&item("Run", &format!("\"{exe}\" --an"))) && file_gone(&item("Service", &exe)));
        // không có đuôi: app chỉ đoán được đường dẫn tới dấu cách đầu tiên
        assert!(!file_gone(&item("Run", &format!(r"{d}\app --an"))));
        // tác vụ của tài khoản khác: biến không phải của mình
        assert!(file_gone(&item("Task", &exe)) && !file_gone(&item("Task", r"%LocalAppData%\fomeg khong co\app.exe")));
        // lối tắt cho sẵn đường dẫn đầy đủ, tệp loại nào cũng được
        let lnk = |kind: &str| Item { file_path: format!(r"{d}\ghi chu.txt"), ..item(kind, "") };
        assert!(file_gone(&lnk("Folder")) && !file_gone(&lnk("Run")));
    }

    #[test]
    fn machine_items_marked_missing_really_are() {
        let r = run();
        for x in r.startup.iter().chain(&r.services).filter(|x| x.missing) {
            println!("[{}] {} – {}", x.kind, x.name, x.file_path);
            assert!(!std::path::Path::new(&x.file_path).exists());
        }
        println!("{} mục khởi động, {} dịch vụ, {} ms", r.startup.len(), r.services.len(), r.took_ms);
    }
}
