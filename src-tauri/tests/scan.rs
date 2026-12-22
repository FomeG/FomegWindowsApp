// Quét thật trên máy này (chỉ đọc): cargo test --test scan -- --nocapture
use fomeg_windows_app_lib::core::{scan, util};

#[test]
fn scan_runs_fast() {
    util::use_test_data_dir();
    for round in 1..=2 {
        let r = scan::run();
        println!("--- lần {round}: {} ms, {} mục khởi động, {} dịch vụ", r.took_ms, r.startup.len(), r.services.len());
        for (k, ms) in &r.timings {
            println!("    {k}: {ms} ms");
        }
        for w in &r.warnings {
            println!("    CẢNH BÁO: {w}");
        }
        let mut kinds = std::collections::BTreeMap::new();
        for it in &r.startup {
            *kinds.entry(it.kind.clone()).or_insert(0) += 1;
        }
        println!("    theo loại: {kinds:?}");
        assert!(!r.services.is_empty());
        let ids: std::collections::HashSet<_> = r.startup.iter().map(|i| &i.id).collect();
        assert_eq!(ids.len(), r.startup.len(), "id phải duy nhất");
    }
    let r = scan::run();
    for it in r.startup.iter().chain(&r.services).filter(|i| !i.is_ms && util::is_ms_publisher(&i.publisher)) {
        println!("  tự khai Microsoft nhưng không tính: [{}] {} | {} | {}", it.kind, it.name, it.file_path, util::ellipsis(&it.command, 120));
    }
    for it in r.startup.iter().filter(|i| !i.is_ms).take(12) {
        println!("  [{}] {} | {} | on={} | {} | {}", it.kind, it.name, it.publisher, it.on, it.file_path, it.source);
    }
}
