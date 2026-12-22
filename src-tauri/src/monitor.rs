// Luồng đo duy nhất: mỗi nhịp lấy mẫu tiến trình (1 lời gọi NtQuerySystemInformation), chỉ số hệ thống
// (CPU/RAM/đĩa/mạng), GPU (PDH), rồi phát sự kiện cho giao diện. Khi cửa sổ bị ẩn/thu nhỏ hoặc người dùng
// tạm dừng, chỉ đo thưa (5 s) để giữ lịch sử, không phát sự kiện → gần như không tốn CPU. Đang tạm dừng mà có việc cần số mới (mở một
// trang, bấm Làm mới, vừa kết thúc tiến trình…) thì đo và phát đúng một lần.
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{sync_channel, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::core::gpu::GpuSampler;
use crate::core::live::Live;
use crate::core::metrics::{Metrics, MetricsSampler};
use crate::core::procs::{ProcSampler, ProcStatic};
use crate::core::track::{self, Matcher};
use crate::state::{AppState, DeviceNames, HistPoint, PortProc, PORT_WATCH_MS};

#[derive(Serialize, Clone)]
struct TopProc {
    name: String,
    mb: u32,
    count: u32,
}

#[derive(Serialize, Clone)]
struct RamTick {
    t: i64,
    used: u64,
    total: u64,
    items: Vec<(String, u32)>,
    top: Vec<TopProc>,
    reset: bool,
}

#[derive(Serialize, Clone)]
struct MetricsEvent<'a> {
    #[serde(flatten)]
    m: &'a Metrics,
    gpus: &'a [crate::core::gpu::GpuMetrics],
    /// false = Windows không cho số tải GPU (bộ đếm hỏng / bị tắt): các số của `gpus` không có nghĩa
    gpu_counters: bool,
}

#[derive(Serialize, Clone)]
struct ProcsEvent<'a> {
    t: i64,
    reset: bool,
    added: Vec<ProcStatic>,
    removed: &'a [u32],
    /// [pid, cpu %, bộ nhớ (byte), đĩa (B/s), gpu %, luồng, handle]
    rows: Vec<(u32, f32, u64, u64, f32, u32, u32)>,
    windows: Option<&'a HashMap<u32, String>>,
}

fn round1(x: f32) -> f32 {
    (x * 10.0).round() / 10.0
}

fn gb(b: u64) -> f64 {
    b as f64 / 1_073_741_824.0
}

/// Hai lần đo cách nhau ít nhất chừng này: khoảng ngắn hơn cho CPU 0 % hoặc 100 % giả.
const MIN_GAP: u64 = 250;

/// Còn đợi bao nhiêu ms nữa thì đo (`since` = từ lần đo trước); None = không tự đo, chỉ chờ được đánh thức.
fn wait_ms(active: bool, forced: bool, interval: u64, idle: u64, since: u64) -> Option<u64> {
    let period = match (forced, active) {
        (true, _) => MIN_GAP,
        (_, true) => interval.max(MIN_GAP),
        _ if idle == 0 => return None,
        _ => idle,
    };
    Some(period.saturating_sub(since))
}

pub fn spawn(app: AppHandle, st: Arc<AppState>) {
    let (tx, rx) = sync_channel::<()>(1);
    if let Ok(mut w) = st.wake.lock() {
        *w = Some(tx);
    }
    std::thread::Builder::new()
        .name("monitor".into())
        .spawn(move || {
            let mut ps = ProcSampler::new();
            let mut ms = MetricsSampler::new();
            let mut gs = GpuSampler::new();
            let mut last_ram: HashMap<String, u32> = HashMap::new();
            let mut tick: u64 = 0;
            let is_active = |st: &AppState| {
                st.interval_ms.load(Ordering::Relaxed) > 0 && st.shown()
            };
            let mut last_start: Option<Instant> = None;
            loop {
                // Chờ tới hạn. Được đánh thức (quét xong, mở trang, thao tác tiến trình / dịch vụ…) mà giao diện đang hiện thì đo sớm và
                // phát kết quả, kể cả khi đang tạm dừng; khi ẩn, nó chỉ khiến tính lại hạn chờ.
                let mut forced = false;
                if let Some(ls) = last_start {
                    loop {
                        let since = ls.elapsed().as_millis() as u64;
                        let left = wait_ms(is_active(&st), forced, st.interval_ms.load(Ordering::Relaxed), st.idle_ms.load(Ordering::Relaxed), since);
                        if left == Some(0) {
                            break;
                        }
                        // không tự đo (ẩn + "không lấy mẫu khi ẩn"): việc cần đo sẽ đánh thức; 15 s chỉ là lưới an toàn
                        let left = Duration::from_millis(left.unwrap_or(15_000));
                        match rx.recv_timeout(left) {
                            Ok(()) => forced |= st.shown(),
                            Err(RecvTimeoutError::Timeout) => {}
                            Err(RecvTimeoutError::Disconnected) => std::thread::sleep(left.min(Duration::from_secs(1))),
                        }
                    }
                    // Đang tạm dừng: lần đo trước có thể đã lâu, CPU / đĩa sẽ là trung bình của cả khoảng đó. Lấy mốc mới rồi mới đo.
                    if forced && !is_active(&st) && ls.elapsed() > Duration::from_secs(3) {
                        ps.sample();
                        ms.sample();
                        gs.sample();
                        st.reset_procs.store(true, Ordering::SeqCst); // tiến trình mới / đã thoát của lần này không được gửi
                        std::thread::sleep(Duration::from_millis(MIN_GAP));
                    }
                }
                let show = |st: &AppState| is_active(st) || (forced && st.shown());
                let first = last_start.is_none();
                let started = Instant::now();
                last_start = Some(started);

                // mô tả / nhà phát hành của tiến trình chỉ trang Tiến trình và trợ lý cần
                let watching = st.watch_procs.load(Ordering::Relaxed);
                let live_wanted = st.live_until.lock().is_ok_and(|mut u| {
                    *u = u.filter(|t| *t > started);
                    u.is_some()
                });
                ps.skip_texts(!watching && !live_wanted);
                let s = ps.sample();
                let m = ms.sample();
                let (gpus, gpu_pid) = gs.sample();
                let gpu_counters = gs.counting();
                let total = m.mem.total;
                st.total_mem.store(total, Ordering::Relaxed);

                if live_wanted {
                    ps.describe();
                }
                if let Ok(mut live) = st.live.lock() {
                    *live = live_wanted.then(|| Arc::new(Live::new(&ps, &s.rows, m.clone(), gpus.clone(), gpu_counters, gpu_pid.clone())));
                }

                // --- RAM theo mục khởi động / dịch vụ ---------------------------------
                let mut by_pid: HashMap<u32, u64> = HashMap::with_capacity(s.rows.len());
                let mut by_path: HashMap<&str, u64> = HashMap::new();
                // app chạy trong thư mục phiên bản, tính cho exe cùng tên ở thư mục ngoài (track::unversioned)
                let mut by_launcher: HashMap<String, u64> = HashMap::new();
                let mut groups: HashMap<String, (String, u64, u32, f32)> = HashMap::new();
                for r in &s.rows {
                    by_pid.insert(r.pid, r.mem);
                    if let Some(exe) = ps.exe_of(r.pid) {
                        if !exe.is_empty() {
                            *by_path.entry(exe).or_insert(0) += r.mem;
                            if let Some(launcher) = track::unversioned(exe) {
                                *by_launcher.entry(launcher).or_insert(0) += r.mem;
                            }
                        }
                    }
                    let name = ps.get_static(r.pid).map(|x| x.name.as_str()).unwrap_or("?");
                    let g = groups.entry(name.to_lowercase()).or_insert_with(|| (name.to_string(), 0, 0, 0.0));
                    g.1 += r.mem;
                    g.2 += 1;
                    g.3 += r.cpu;
                }
                // --- Trang Cổng: chỉ các PID đang giữ cổng, chỉ khi trang vừa hỏi -----
                let want: Option<Vec<u32>> = st
                    .port_pids
                    .lock()
                    .ok()
                    .filter(|g| !g.1.is_empty() && g.0.elapsed().as_millis() < PORT_WATCH_MS)
                    .map(|g| g.1.clone());
                if let Some(pids) = want {
                    let mut out: HashMap<u32, PortProc> = HashMap::with_capacity(pids.len());
                    for r in s.rows.iter().filter(|r| pids.binary_search(&r.pid).is_ok()) {
                        let (name, exe, start_ms, own) =
                            ps.get_static(r.pid).map(|x| (x.name.clone(), x.exe.clone(), x.start_ms, x.own)).unwrap_or_default();
                        out.insert(r.pid, PortProc { name, exe, start_ms, own, cpu: round1(r.cpu), mem: r.mem });
                    }
                    if let Ok(mut pp) = st.port_procs.lock() {
                        *pp = (Some(started), out);
                    }
                }
                let mut top: Vec<(String, u64, u32, f32)> = groups.into_values().collect();
                top.sort_unstable_by_key(|g| std::cmp::Reverse(g.1));

                let reset = st.reset_ram.swap(false, Ordering::SeqCst);
                if reset {
                    last_ram.clear();
                }
                let mut items = Vec::new();
                if let Ok(mut tr) = st.tracked.lock() {
                    for x in tr.iter_mut() {
                        let b = match &mut x.m {
                            Matcher::Pid { pid, start } => match (ps.get_static(*pid).map(|p| p.start_ms), by_pid.get(pid)) {
                                // PID đã sang chương trình khác thì không phải dịch vụ này nữa
                                (Some(now), Some(mem)) if *start.get_or_insert(now) == now => *mem,
                                _ => 0,
                            },
                            Matcher::Path(p) => {
                                by_path.get(p.as_str()).copied().unwrap_or(0) + by_launcher.get(p.as_str()).copied().unwrap_or(0)
                            }
                            Matcher::Prefix(pre) => {
                                by_path.iter().filter(|(k, _)| k.contains(pre.as_str())).map(|(_, v)| *v).sum()
                            }
                        };
                        let mb = ((b as f64) / 1_048_576.0).round() as u32;
                        let prev = last_ram.insert(x.id.clone(), mb);
                        if (reset && mb > 0) || (!reset && prev != Some(mb)) {
                            items.push((x.id.clone(), mb));
                        }
                    }
                }

                // --- Lịch sử (state.rs::History: 15 phút đủ mẫu, cũ hơn gộp mỗi 5 s, cắt theo history_ms) ---
                let point = HistPoint::new(
                    m.t,
                    round1(m.cpu.total),
                    m.mem.used,
                    m.disks.iter().map(|d| (d.id.clone(), round1(d.active), d.read, d.write)).collect(),
                    m.nets.iter().map(|n| (n.id.clone(), n.rx, n.tx)).collect(),
                    gpus.iter().filter(|_| gpu_counters).map(|g| (g.id.clone(), round1(g.util))).collect(),
                );
                if let Ok(mut names) = st.names.lock() {
                    m.disks.iter().for_each(|d| DeviceNames::note(&mut names.disks, &d.id, &d.name));
                    m.nets.iter().for_each(|n| DeviceNames::note(&mut names.nets, &n.id, &n.name));
                    gpus.iter().for_each(|g| DeviceNames::note(&mut names.gpus, &g.id, &g.name));
                }
                let keep = st.history_ms.load(Ordering::Relaxed) as i64;
                // lần đo đầu chưa có mốc trước nên CPU luôn là 0: không ghi vào lịch sử
                if !first {
                    if let Ok(mut h) = st.history.lock() {
                        h.push(point, keep);
                    }
                }

                // --- Ngữ cảnh cho trợ lý AI (mỗi ~5 nhịp) ----------------------------
                if tick.is_multiple_of(5) {
                    let mut c = String::with_capacity(1500);
                    c.push_str(&format!(
                        "CPU: {:.0}% ({} luồng logic, {} MHz). RAM: {:.1}/{:.1} GB ({:.0}%), commit {:.1}/{:.1} GB.\n",
                        m.cpu.total,
                        m.cpu.cores.len(),
                        m.cpu.mhz,
                        gb(m.mem.used),
                        gb(total),
                        if total > 0 { m.mem.used as f64 / total as f64 * 100.0 } else { 0.0 },
                        gb(m.mem.committed),
                        gb(m.mem.commit_limit)
                    ));
                    for g in &gpus {
                        c.push_str(&match gpu_counters {
                            true => format!("GPU {} ({}): {:.0}%.\n", g.id, g.name, g.util),
                            false => format!("GPU {} ({}): Windows không cho số tải.\n", g.id, g.name),
                        });
                    }
                    for d in &m.disks {
                        c.push_str(&format!(
                            "{}: bận {:.0}%, đọc {:.1} MB/s, ghi {:.1} MB/s.\n",
                            d.name,
                            d.active,
                            d.read / 1_048_576.0,
                            d.write / 1_048_576.0
                        ));
                    }
                    c.push_str(&format!(
                        "Tiến trình: {}, luồng: {}, handle: {}. Thời gian bật máy: {} phút.\n",
                        m.counts.processes,
                        m.counts.threads,
                        m.counts.handles,
                        m.uptime_s / 60
                    ));
                    c.push_str("Top tiến trình theo RAM (tên ×số tiến trình: RAM, CPU):\n");
                    for (name, b, n, cpu) in top.iter().take(10) {
                        c.push_str(&format!("- {name} ×{n}: {} MB, {:.1}% CPU\n", b / 1_048_576, cpu));
                    }
                    let mut by_cpu: Vec<&(String, u64, u32, f32)> = top.iter().filter(|g| g.3 >= 1.0).collect();
                    by_cpu.sort_by(|a, b| b.3.total_cmp(&a.3));
                    if !by_cpu.is_empty() {
                        c.push_str("Top tiến trình theo CPU:\n");
                        for (name, _, n, cpu) in by_cpu.into_iter().take(5) {
                            c.push_str(&format!("- {name} ×{n}: {:.1}% CPU\n", cpu));
                        }
                    }
                    if let Ok(sum) = st.scan_summary.lock() {
                        c.push_str(&sum.text());
                    }
                    if let Ok(mut ctx) = st.context.lock() {
                        *ctx = Some((started, c));
                    }
                }

                // --- Phát sự kiện (kiểm tra lại trạng thái hiện tại sau khi đo xong) ---
                if show(&st) {
                    let top_view: Vec<TopProc> = top
                        .iter()
                        .take(10)
                        .map(|(name, b, n, _)| TopProc { name: name.clone(), mb: (b / 1_048_576) as u32, count: *n })
                        .collect();
                    let _ = app.emit("ram", RamTick { t: m.t, used: m.mem.used, total, items, top: top_view, reset });
                    let _ = app.emit("metrics", MetricsEvent { m: &m, gpus: &gpus, gpu_counters });

                    if st.watch_procs.load(Ordering::Relaxed) {
                        ps.describe();
                        let reset_p = st.reset_procs.swap(false, Ordering::SeqCst);
                        let added = if reset_p { ps.all_static() } else { s.added.clone() };
                        let rows = s
                            .rows
                            .iter()
                            .map(|r| {
                                let g = gpu_pid.get(&r.pid).copied().unwrap_or(0.0);
                                (r.pid, round1(r.cpu), r.mem, r.disk, round1(g), r.threads, r.handles)
                            })
                            .collect();
                        let win = if reset_p { Some(ps.window_titles()) } else { s.windows.as_ref() };
                        let removed: &[u32] = if reset_p { &[] } else { &s.removed };
                        let _ = app.emit("procs", ProcsEvent { t: m.t, reset: reset_p, added, removed, rows, windows: win });
                    }
                } else {
                    // Khi giao diện mở lại phải gửi lại toàn bộ (đã bỏ lỡ added/removed).
                    st.reset_procs.store(true, Ordering::SeqCst);
                    st.reset_ram.store(true, Ordering::SeqCst);
                }

                tick += 1;
            }
        })
        .expect("không tạo được luồng đo");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_the_period_and_never_samples_twice_in_a_row() {
        // đang hiện: theo chu kỳ, trần dưới 250 ms
        assert_eq!(wait_ms(true, false, 1_000, 5_000, 400), Some(600));
        assert_eq!(wait_ms(true, false, 100, 5_000, 0), Some(MIN_GAP));
        // được đánh thức ngay sau một lần đo: vẫn đợi đủ khoảng tối thiểu
        assert_eq!(wait_ms(true, true, 1_000, 5_000, 3), Some(MIN_GAP - 3));
        assert_eq!(wait_ms(true, true, 1_000, 5_000, 900), Some(0));
        // tạm dừng (interval 0): đo thưa, hoặc chỉ khi được đánh thức
        assert_eq!(wait_ms(false, false, 0, 5_000, 1_000), Some(4_000));
        assert_eq!(wait_ms(false, false, 0, 0, 60_000), None);
        assert_eq!(wait_ms(false, true, 0, 0, 60_000), Some(0));
    }
}
