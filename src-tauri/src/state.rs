// Trạng thái dùng chung giữa luồng đo (monitor) và các command.
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::Serialize;

use crate::core::{ai, Item};

pub const GENERIC_HOSTS: &[&str] = &[
    "cmd.exe", "powershell.exe", "pwsh.exe", "rundll32.exe", "wscript.exe", "cscript.exe", "svchost.exe",
    "conhost.exe", "explorer.exe", "msiexec.exe", "mshta.exe", "dllhost.exe", "taskhostw.exe", "sc.exe",
];
/// 15 phút gần nhất giữ đủ mọi mẫu; cũ hơn gộp mỗi ô 5 s (giữ giá trị cao nhất). sys.svelte.js gộp y như vậy.
const FINE_MS: i64 = 15 * 60_000;
const COARSE_MS: i64 = 5_000;
/// 15 phút ở nhịp nhanh nhất 500 ms.
const FINE_MAX: usize = 1_801;
/// 6 giờ / 5 s – trần cứng của phần gộp.
const COARSE_MAX: usize = 4_320;
const HISTORY_DEFAULT_MS: u64 = 3_600_000;
/// Cài đặt → Cập nhật & hiệu năng: 15 phút, 30 phút, 1 giờ (mặc định), 3 giờ, 6 giờ.
const HISTORY_CHOICES: [u64; 5] = [900_000, 1_800_000, 3_600_000, 10_800_000, 21_600_000];

/// Độ dài lịch sử hiệu năng hợp lệ (set_history_len).
pub fn history_len_ok(ms: u64) -> bool {
    HISTORY_CHOICES.contains(&ms)
}

/// Số điểm gộp tối đa khi giữ `keep_ms`: một điểm mỗi ô 5 s ngoài 15 phút gần nhất (+2 cho hai ô ở mép).
fn coarse_cap(keep_ms: i64) -> usize {
    (((keep_ms - FINE_MS).max(0) / COARSE_MS) as usize + 2).min(COARSE_MAX)
}

pub enum Matcher {
    Pid(u32),
    Path(String),
    Prefix(String),
}

pub struct Tracked {
    pub id: String,
    pub m: Matcher,
}

pub fn matcher(it: &Item) -> Option<Matcher> {
    match it.kind.as_str() {
        "Service" | "Svc" => (it.pid > 0).then_some(Matcher::Pid(it.pid)),
        "Packaged" => {
            let p = it.command.split('_').next().unwrap_or("").to_lowercase();
            (!p.is_empty()).then(|| Matcher::Prefix(format!("\\windowsapps\\{p}")))
        }
        _ => {
            if it.file_path.is_empty() {
                return None;
            }
            let fp = it.file_path.replace('/', "\\").to_lowercase();
            let leaf = fp.rsplit('\\').next().unwrap_or("");
            (!GENERIC_HOSTS.contains(&leaf)).then_some(Matcher::Path(fp))
        }
    }
}

/// Một điểm lịch sử hiệu năng (điểm gộp: giá trị cao nhất của ô 5 s, `t` = mẫu đầu tiên của ô).
pub struct HistPoint {
    pub t: i64,
    pub cpu: f32,
    /// CPU trung bình thật của các mẫu trong điểm (điểm thường = cpu)
    pub cpu_avg: f32,
    /// số mẫu đã gộp (điểm thường = 1)
    pub n: u32,
    pub mem: u64,
    pub disks: Vec<(String, f32, f64, f64)>,
    pub nets: Vec<(String, f64, f64)>,
    pub gpus: Vec<(String, f32)>,
}

impl HistPoint {
    pub fn new(t: i64, cpu: f32, mem: u64, disks: Vec<(String, f32, f64, f64)>, nets: Vec<(String, f64, f64)>, gpus: Vec<(String, f32)>) -> Self {
        Self { t, cpu, cpu_avg: cpu, n: 1, mem, disks, nets, gpus }
    }

    /// Gộp mẫu mới hơn cùng ô 5 s: giữ giá trị cao nhất của từng chuỗi, CPU trung bình theo số mẫu.
    fn merge(&mut self, o: HistPoint) {
        let n = self.n + o.n;
        self.cpu_avg = (self.cpu_avg * self.n as f32 + o.cpu_avg * o.n as f32) / n as f32;
        self.n = n;
        self.cpu = self.cpu.max(o.cpu);
        self.mem = self.mem.max(o.mem);
        for (id, a, r, w) in o.disks {
            match self.disks.iter_mut().find(|x| x.0 == id) {
                Some(x) => {
                    x.1 = x.1.max(a);
                    x.2 = x.2.max(r);
                    x.3 = x.3.max(w);
                }
                None => self.disks.push((id, a, r, w)),
            }
        }
        for (id, rx, tx) in o.nets {
            match self.nets.iter_mut().find(|x| x.0 == id) {
                Some(x) => {
                    x.1 = x.1.max(rx);
                    x.2 = x.2.max(tx);
                }
                None => self.nets.push((id, rx, tx)),
            }
        }
        for (id, u) in o.gpus {
            match self.gpus.iter_mut().find(|x| x.0 == id) {
                Some(x) => x.1 = x.1.max(u),
                None => self.gpus.push((id, u)),
            }
        }
    }
}

/// Lịch sử hiệu năng hai tầng: `coarse` (gộp mỗi ô 5 s, cũ hơn 15 phút) rồi `fine` (mọi mẫu, 15 phút gần nhất).
/// Sức chứa cố định: fine ≤ FINE_MAX, coarse ≤ coarse_cap(độ dài) – 6 giờ ≈ 5 950 điểm, ít hơn 1 giờ đủ mẫu trước đây (7 201).
pub struct History {
    fine: VecDeque<HistPoint>,
    coarse: VecDeque<HistPoint>,
    /// độ dài (ms) mà sức chứa của `coarse` đang khớp; 0 = chưa đặt
    keep: i64,
}

impl Default for History {
    fn default() -> Self {
        Self { fine: VecDeque::with_capacity(FINE_MAX + 1), coarse: VecDeque::new(), keep: 0 }
    }
}

impl History {
    fn iter(&self) -> impl Iterator<Item = &HistPoint> + '_ {
        self.coarse.iter().chain(self.fine.iter())
    }

    /// Thêm một mẫu, gộp phần cũ hơn 15 phút, bỏ phần cũ hơn `keep_ms` (≥ 15 phút, đã kiểm ở set_history_len).
    pub fn push(&mut self, p: HistPoint, keep_ms: i64) {
        let now = p.t;
        let cap = coarse_cap(keep_ms);
        if keep_ms != self.keep {
            // đổi độ dài: bỏ phần thừa rồi đặt sức chứa đúng nhu cầu TRƯỚC khi thêm (giảm = nhả RAM, tăng = không nhân đôi)
            self.keep = keep_ms;
            while self.coarse.len() > cap {
                self.coarse.pop_front();
            }
            if self.coarse.capacity() > cap {
                self.coarse.shrink_to(cap);
            } else {
                self.coarse.reserve_exact(cap - self.coarse.len());
            }
        }
        // đồng hồ máy lùi: bỏ các điểm "ở tương lai" để t luôn tăng
        while self.fine.back().is_some_and(|b| b.t >= now) {
            self.fine.pop_back();
        }
        if self.fine.is_empty() {
            while self.coarse.back().is_some_and(|b| b.t >= now) {
                self.coarse.pop_back();
            }
        }
        self.fine.push_back(p);
        // FINE_MAX: các lần đánh thức có thể đo dày hơn 500 ms
        while self.fine.front().is_some_and(|f| now - f.t > FINE_MS) || self.fine.len() > FINE_MAX {
            let Some(f) = self.fine.pop_front() else { break };
            match self.coarse.back_mut() {
                Some(c) if c.t.div_euclid(COARSE_MS) == f.t.div_euclid(COARSE_MS) => c.merge(f),
                _ => {
                    while self.coarse.len() >= cap {
                        self.coarse.pop_front();
                    }
                    self.coarse.push_back(f);
                }
            }
        }
        while self.coarse.front().is_some_and(|c| now - c.t > keep_ms) {
            self.coarse.pop_front();
        }
    }

    /// Lịch sử dạng cột cho giao diện; chỉ các điểm t > since.
    pub fn columns(&self, since: i64) -> MetricsHistory {
        let mut h = MetricsHistory::default();
        for (i, p) in self.iter().filter(|p| p.t > since).enumerate() {
            h.t.push(p.t);
            h.cpu.push(p.cpu);
            h.mem.push(p.mem);
            for (id, a, r, w) in &p.disks {
                let s = h.disks.entry(id.clone()).or_insert_with(|| DiskSeries {
                    active: vec![0.0; i],
                    read: vec![0.0; i],
                    write: vec![0.0; i],
                });
                pad(&mut s.active, i, 0.0);
                pad(&mut s.read, i, 0.0);
                pad(&mut s.write, i, 0.0);
                s.active.push(*a);
                s.read.push(*r);
                s.write.push(*w);
            }
            for (id, rx, tx) in &p.nets {
                let s = h.nets.entry(id.clone()).or_insert_with(|| NetSeries { rx: vec![0.0; i], tx: vec![0.0; i] });
                pad(&mut s.rx, i, 0.0);
                pad(&mut s.tx, i, 0.0);
                s.rx.push(*rx);
                s.tx.push(*tx);
            }
            for (id, u) in &p.gpus {
                let s = h.gpus.entry(id.clone()).or_insert_with(|| vec![0.0; i]);
                pad(s, i, 0.0);
                s.push(*u);
            }
        }
        // Thiết bị biến mất giữa chừng: đệm cho đủ độ dài.
        let n = h.t.len();
        for s in h.disks.values_mut() {
            pad(&mut s.active, n, 0.0);
            pad(&mut s.read, n, 0.0);
            pad(&mut s.write, n, 0.0);
        }
        for s in h.nets.values_mut() {
            pad(&mut s.rx, n, 0.0);
            pad(&mut s.tx, n, 0.0);
        }
        for s in h.gpus.values_mut() {
            pad(s, n, 0.0);
        }
        h
    }

    /// Tóm tắt `minutes` phút gần nhất cho tool metrics_history (văn bản cho model, tiếng Việt, không dịch).
    /// CPU tb là trung bình thật (cpu_avg · n); RAM / đĩa / mạng / GPU của điểm gộp là giá trị cao nhất của ô 5 s.
    pub fn summary(&self, minutes: u32, keep_ms: u64, total_mem: u64) -> Option<String> {
        use std::fmt::Write;
        let newest = self.fine.back().or(self.coarse.back())?.t;
        let oldest = self.coarse.front().or(self.fine.front())?.t;
        let want = i64::from(minutes) * 60_000;
        let pts: Vec<&HistPoint> = self.iter().filter(|p| p.t >= newest - want).collect();
        if pts.is_empty() {
            return None;
        }
        let samples: u64 = pts.iter().map(|p| u64::from(p.n)).sum();
        let total = total_mem.max(1) as f64;
        let (mut c0, mut c2, mut cs, mut m0, mut m2, mut ms) = (f64::MAX, f64::MIN, 0.0, f64::MAX, f64::MIN, 0.0);
        for p in &pts {
            let k = f64::from(p.n);
            c0 = c0.min(f64::from(p.cpu_avg));
            c2 = c2.max(f64::from(p.cpu));
            cs += f64::from(p.cpu_avg) * k;
            let m = p.mem as f64 * 100.0 / total;
            m0 = m0.min(m);
            m2 = m2.max(m);
            ms += m * k;
        }
        let (c1, m1) = (cs / samples as f64, ms / samples as f64);
        let mut s = format!("{minutes} phút gần nhất ({samples} mẫu). CPU min/tb/max {c0:.0}/{c1:.0}/{c2:.0}% · RAM {m0:.0}/{m1:.0}/{m2:.0}%\n");
        let span = newest - oldest;
        if span + 60_000 < want {
            let _ = writeln!(
                s,
                "Chỉ có {} phút lịch sử (app đang giữ tối đa {} phút; người dùng đổi ở Cài đặt → Cập nhật & hiệu năng).",
                (span + 30_000) / 60_000,
                keep_ms / 60_000
            );
        }
        if pts.iter().any(|p| p.n > 1) {
            let _ = writeln!(s, "Phần cũ hơn 15 phút được gộp mỗi 5 giây, giữ giá trị cao nhất (CPU tb vẫn là trung bình thật).");
        }
        if let Some(peak) = pts.iter().max_by(|a, b| a.cpu.total_cmp(&b.cpu)) {
            let ago = (newest - peak.t) / 1000;
            let _ = if ago < 120 {
                writeln!(s, "Đỉnh CPU {:.0}% cách đây {ago} giây", peak.cpu)
            } else {
                writeln!(s, "Đỉnh CPU {:.0}% cách đây {} phút", peak.cpu, ago / 60)
            };
        }
        let mut disks: HashMap<&str, (f32, f64)> = HashMap::new();
        let mut nets: HashMap<&str, (f64, f64)> = HashMap::new();
        let mut gpus: HashMap<&str, f32> = HashMap::new();
        for p in &pts {
            for (id, active, r, w) in &p.disks {
                let e = disks.entry(id.as_str()).or_default();
                e.0 = e.0.max(*active);
                e.1 = e.1.max(r + w);
            }
            for (id, rx, tx) in &p.nets {
                let e = nets.entry(id.as_str()).or_default();
                e.0 = e.0.max(*rx);
                e.1 = e.1.max(*tx);
            }
            for (id, u) in &p.gpus {
                let e = gpus.entry(id.as_str()).or_default();
                *e = e.max(*u);
            }
        }
        for (id, (a, io)) in disks {
            let _ = writeln!(s, "Đĩa {id}: bận tối đa {a:.0}% · đọc+ghi tối đa {}/s", crate::core::du::sz(io as u64));
        }
        for (id, (rx, tx)) in nets.into_iter().filter(|(_, (rx, tx))| rx + tx > 0.0) {
            let _ = writeln!(s, "Mạng {id}: nhận tối đa {}/s · gửi tối đa {}/s", crate::core::du::sz(rx as u64), crate::core::du::sz(tx as u64));
        }
        for (id, u) in gpus {
            let _ = writeln!(s, "GPU {id}: tối đa {u:.0}%");
        }
        Some(s)
    }
}

#[derive(Serialize, Default)]
pub struct DiskSeries {
    pub active: Vec<f32>,
    pub read: Vec<f64>,
    pub write: Vec<f64>,
}

#[derive(Serialize, Default)]
pub struct NetSeries {
    pub rx: Vec<f64>,
    pub tx: Vec<f64>,
}

#[derive(Serialize, Default)]
pub struct MetricsHistory {
    pub t: Vec<i64>,
    pub cpu: Vec<f32>,
    pub mem: Vec<u64>,
    pub disks: HashMap<String, DiskSeries>,
    pub nets: HashMap<String, NetSeries>,
    pub gpus: HashMap<String, Vec<f32>>,
}

pub struct AppState {
    pub tracked: Mutex<Vec<Tracked>>,
    /// Gửi lại toàn bộ RAM theo mục ở lần đo tới.
    pub reset_ram: AtomicBool,
    /// Gửi lại toàn bộ danh sách tiến trình ở lần đo tới.
    pub reset_procs: AtomicBool,
    /// Thời điểm tạo (FILETIME) của từng PID trong mẫu gần nhất.
    pub proc_creation_times: Mutex<HashMap<u32, u64>>,
    pub watch_procs: AtomicBool,
    /// cửa sổ đang mở trên màn hình (không ở khay, không thu nhỏ); chỉ tray.rs ghi
    pub visible: AtomicBool,
    /// trang tự báo có đang được hiện không (`set_visible`, theo `document.hidden`)
    pub page_visible: AtomicBool,
    /// 0 = tạm dừng cập nhật giao diện.
    pub interval_ms: AtomicU64,
    /// Chu kỳ lấy mẫu khi cửa sổ ẩn / thu nhỏ / tạm dừng (giữ lịch sử hiệu năng); 0 = không lấy mẫu.
    pub idle_ms: AtomicU64,
    pub history: Mutex<History>,
    /// Độ dài lịch sử hiệu năng (ms), set_history_len; mặc định 1 giờ. Monitor cắt theo nó ở mỗi lần đo.
    pub history_ms: AtomicU64,
    pub total_mem: AtomicU64,
    /// Ảnh chụp ngắn tình trạng máy cho trợ lý AI.
    pub context: Mutex<String>,
    pub scan_summary: Mutex<String>,
    pub wake: Mutex<Option<SyncSender<()>>>,
    pub chats: ai::Chats,
    pub ai_cancel: Mutex<HashMap<String, Arc<AtomicBool>>>,
    pub cleanup: crate::core::cleanup::Cleaner,
    /// lần quét dung lượng ổ đĩa hiện tại (trang Ổ cứng); None = đã đóng / chưa quét
    pub du: Mutex<Option<Arc<crate::core::du::Scan>>>,
    pub du_seq: AtomicU64,
    /// Trang Cổng: PID đang giữ cổng (và lúc hỏi gần nhất). Monitor chỉ chép thông tin của các PID này,
    /// và chỉ khi trang vừa hỏi trong PORT_WATCH_MS – đóng trang là hết tốn.
    pub port_pids: Mutex<(Instant, Vec<u32>)>,
    pub port_procs: Mutex<HashMap<u32, PortProc>>,
}

pub const PORT_WATCH_MS: u128 = 6000;

/// Tên + số liệu sống của một tiến trình giữ cổng (lấy từ lần đo của monitor).
#[derive(Clone, Default)]
pub struct PortProc {
    pub name: String,
    pub exe: String,
    pub cpu: f32,
    pub mem: u64,
}

impl AppState {
    pub fn new() -> Self {
        AppState {
            tracked: Mutex::new(Vec::new()),
            reset_ram: AtomicBool::new(true),
            reset_procs: AtomicBool::new(true),
            proc_creation_times: Mutex::new(HashMap::new()),
            watch_procs: AtomicBool::new(false),
            visible: AtomicBool::new(true),
            page_visible: AtomicBool::new(true),
            interval_ms: AtomicU64::new(1000),
            idle_ms: AtomicU64::new(5000),
            history: Mutex::new(History::default()),
            history_ms: AtomicU64::new(HISTORY_DEFAULT_MS),
            total_mem: AtomicU64::new(0),
            context: Mutex::new(String::new()),
            scan_summary: Mutex::new(String::new()),
            wake: Mutex::new(None),
            // giữ cuộc trò chuyện khi đóng app (chỉ đọc biến môi trường ở đây, không I/O lúc mở app)
            chats: ai::Chats::with_store(ai::ChatStore::user()),
            ai_cancel: Mutex::new(HashMap::new()),
            cleanup: Default::default(),
            du: Mutex::new(None),
            du_seq: AtomicU64::new(0),
            port_pids: Mutex::new((Instant::now(), Vec::new())),
            port_procs: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_tracked(&self, a: &[Item], b: &[Item]) {
        let v: Vec<Tracked> = a
            .iter()
            .chain(b.iter())
            .filter_map(|it| matcher(it).map(|m| Tracked { id: it.id.clone(), m }))
            .collect();
        if let Ok(mut t) = self.tracked.lock() {
            *t = v;
        }
        self.reset_ram.store(true, Ordering::SeqCst);
        self.wake();
    }

    /// Dịch vụ đổi PID sau khi chạy/dừng: cập nhật cả bản tab Khởi động lẫn tab Dịch vụ.
    pub fn update_service(&self, name: &str, pid: u32) {
        let n = name.to_lowercase();
        let ids = [format!("Service:{n}|"), format!("Svc:{n}|")];
        if let Ok(mut t) = self.tracked.lock() {
            t.retain(|x| !ids.contains(&x.id));
            if pid > 0 {
                for id in ids {
                    t.push(Tracked { id, m: Matcher::Pid(pid) });
                }
            }
        }
        if pid == 0 {
            // Dịch vụ đã dừng: gửi lại toàn bộ để giao diện xoá số RAM cũ.
            self.reset_ram.store(true, Ordering::SeqCst);
        }
        self.wake();
    }

    /// Có người đang nhìn giao diện không: cửa sổ đang mở và trang không bị WebView2 coi là khuất.
    pub fn shown(&self) -> bool {
        self.visible.load(Ordering::Relaxed) && self.page_visible.load(Ordering::Relaxed)
    }

    pub fn wake(&self) {
        if let Ok(w) = self.wake.lock() {
            if let Some(tx) = w.as_ref() {
                let _ = tx.try_send(());
            }
        }
    }

    /// Lịch sử dạng cột (metrics_history); `since` = chỉ các điểm t > since.
    pub fn history_columns(&self, since: i64) -> MetricsHistory {
        self.history.lock().map(|h| h.columns(since)).unwrap_or_default()
    }
}

fn pad<T: Copy>(v: &mut Vec<T>, len: usize, val: T) {
    while v.len() < len {
        v.push(val);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3_600_000;

    /// Một mẫu ở giây `t_s`: đĩa "0" bận = cpu, mạng "9", GPU "0" = cpu.
    fn pt(t_s: i64, cpu: f32) -> HistPoint {
        HistPoint::new(t_s * 1000, cpu, 1 << 30, vec![("0".into(), cpu, 1.0, 2.0)], vec![("9".into(), 3.0, 4.0)], vec![("0".into(), cpu)])
    }

    fn times(h: &History) -> Vec<i64> {
        h.iter().map(|p| p.t).collect()
    }

    #[test]
    fn keeps_every_sample_for_15_minutes_then_one_point_per_5_s() {
        let mut h = History::default();
        for s in 0..1200 {
            h.push(pt(s, 10.0), H);
        }
        assert_eq!(h.fine.len(), 901);
        assert_eq!(h.fine.front().unwrap().t, 299_000);
        assert_eq!(h.coarse.len(), 60);
        let slots: Vec<i64> = h.coarse.iter().map(|p| p.t.div_euclid(COARSE_MS)).collect();
        assert!(slots.windows(2).all(|w| w[0] < w[1]), "{slots:?}");
        let last = h.coarse.back().unwrap();
        assert_eq!((last.t, last.n), (295_000, 4));
        assert!(h.coarse.iter().take(59).all(|p| p.n == 5));
    }

    #[test]
    fn coarse_points_keep_the_peak_and_the_true_cpu_mean() {
        let mut h = History::default();
        for (s, cpu) in [10.0, 10.0, 100.0, 10.0, 10.0].into_iter().enumerate() {
            h.push(pt(s as i64, cpu), H);
        }
        for s in 5..1000 {
            h.push(pt(s, 1.0), H);
        }
        let c = h.coarse.front().unwrap();
        assert_eq!((c.t, c.n), (0, 5));
        assert_eq!(c.cpu, 100.0);
        assert_eq!(c.cpu_avg, 28.0);
        assert_eq!(c.disks[0].1, 100.0);
        assert_eq!(c.gpus[0].1, 100.0);
    }

    #[test]
    fn merge_adds_devices_that_appear_inside_a_slot() {
        let mut h = History::default();
        h.push(pt(0, 5.0), H);
        let mut p = pt(1, 5.0);
        p.disks.push(("1".into(), 50.0, 7.0, 8.0));
        h.push(p, H);
        for s in 2..1000 {
            h.push(pt(s, 5.0), H);
        }
        let ids: Vec<&str> = h.coarse.front().unwrap().disks.iter().map(|d| d.0.as_str()).collect();
        assert_eq!(ids, ["0", "1"]);
    }

    #[test]
    fn trims_to_the_chosen_length_and_bounds_points_and_capacity() {
        const SIX: i64 = 21_600_000;
        let mut h = History::default();
        let pushes = 7 * 3600 * 2; // 7 giờ ở 500 ms
        for i in 0..pushes {
            h.push(HistPoint::new(i * 500, 1.0, 1, Vec::new(), Vec::new(), Vec::new()), SIX);
            if i >= pushes - 3600 * 2 {
                assert!(h.coarse.capacity() <= coarse_cap(SIX), "cap {} at {i}", h.coarse.capacity());
            }
        }
        assert!(h.fine.len() + h.coarse.len() <= FINE_MAX + coarse_cap(SIX));
        let t = times(&h);
        assert!(t[0] >= t[t.len() - 1] - SIX);
        assert!(t.windows(2).all(|w| w[0] < w[1]));

        let mut next = pushes;
        h.push(HistPoint::new(next * 500, 1.0, 1, Vec::new(), Vec::new(), Vec::new()), FINE_MS);
        next += 1;
        assert!(h.coarse.is_empty());
        assert!(h.coarse.capacity() <= 2);

        for _ in 0..3600 * 2 {
            h.push(HistPoint::new(next * 500, 1.0, 1, Vec::new(), Vec::new(), Vec::new()), H);
            next += 1;
        }
        assert!(h.coarse.capacity() <= coarse_cap(H));
        assert!(!h.coarse.is_empty());
    }

    #[test]
    fn clock_going_back_keeps_times_increasing() {
        let mut h = History::default();
        for s in 0..=100 {
            h.push(pt(s, 1.0), H);
        }
        h.push(pt(50, 2.0), H);
        let t = times(&h);
        assert!(t.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(*t.last().unwrap(), 50_000);
        assert_eq!(t.len(), 51);
    }

    #[test]
    fn columns_since_and_device_padding() {
        let mut h = History::default();
        for s in 0..5 {
            let mut p = pt(s, 1.0);
            if s >= 2 {
                p.disks.push(("1".into(), 9.0, 1.0, 1.0));
            }
            h.push(p, H);
        }
        let all = h.columns(i64::MIN);
        assert_eq!(all.t.len(), 5);
        let d1 = &all.disks["1"];
        assert_eq!(d1.active, [0.0, 0.0, 9.0, 9.0, 9.0]);
        for c in [&all.disks["0"].read, &d1.read, &d1.write, &all.nets["9"].rx, &all.nets["9"].tx] {
            assert_eq!(c.len(), 5);
        }
        assert_eq!((all.cpu.len(), all.mem.len(), all.gpus["0"].len()), (5, 5, 5));

        let later = h.columns(2_000);
        assert_eq!(later.t, [3_000, 4_000]);
        assert_eq!(later.disks["1"].active, [9.0, 9.0]);
        assert_eq!((later.cpu.len(), later.nets["9"].rx.len()), (2, 2));
        assert!(h.columns(4_000).t.is_empty());
    }

    #[test]
    fn summary_reports_span_true_average_and_peak() {
        let mut h = History::default();
        for s in 0..1200 {
            h.push(pt(s, if s == 479 { 90.0 } else { 10.0 }), H);
        }
        let s = h.summary(60, 3_600_000, 2 << 30).unwrap();
        assert!(s.contains("(1200 mẫu)"), "{s}");
        assert!(s.contains("Chỉ có 20 phút"), "{s}");
        assert!(s.contains("CPU min/tb/max 10/10/90%"), "{s}");
        assert!(s.contains("RAM 50/50/50%"), "{s}");
        assert!(s.contains("Đỉnh CPU 90% cách đây 12 phút"), "{s}");
        assert!(s.contains("5 giây"), "{s}");
        let short = h.summary(5, 3_600_000, 2 << 30).unwrap();
        assert!(!short.contains("Chỉ có"), "{short}");
        assert!(!short.contains("5 giây"), "{short}");
        assert!(History::default().summary(10, 3_600_000, 1).is_none());
    }

    #[test]
    fn history_len_choices() {
        for ms in [900_000, 1_800_000, 3_600_000, 10_800_000, 21_600_000] {
            assert!(history_len_ok(ms), "{ms}");
        }
        for ms in [0, 1000, 7_200_000, 86_400_000] {
            assert!(!history_len_ok(ms), "{ms}");
        }
        assert!(history_len_ok(HISTORY_DEFAULT_MS));
    }
}
