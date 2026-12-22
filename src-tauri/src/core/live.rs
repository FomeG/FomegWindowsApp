// Một lần đo tiến trình + số liệu máy cho các tool của trợ lý và MCP. Khi app đang đo, luồng monitor chia sẻ mẫu vừa đo
// (AppState::live, chỉ trong lúc có người hỏi); MCP chạy riêng, cửa sổ ẩn, tạm dừng hay chu kỳ dài thì Toolbox tự đo (Own).
use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::gpu::{GpuMetrics, GpuSampler};
use super::metrics::{Metrics, MetricsSampler};
use super::procs::{is_parent, ProcRow, ProcSampler, ProcStatic};

/// Mẫu cũ hơn thế này thì tool không dùng.
pub const FRESH: Duration = Duration::from_secs(2);
const WINDOW: Duration = Duration::from_millis(500);

pub struct Live {
    pub at: Instant,
    pub procs: HashMap<u32, (ProcStatic, ProcRow)>,
    pub titles: HashMap<u32, String>,
    pub metrics: Metrics,
    pub gpus: Vec<GpuMetrics>,
    /// false = các số tải trong `gpus` không có nghĩa (xem GpuSampler::counting)
    pub gpu_counters: bool,
    pub gpu_pids: HashMap<u32, f32>,
}

impl Live {
    /// Chép lại mẫu mà `ps` vừa lấy (`rows`).
    pub fn new(ps: &ProcSampler, rows: &[ProcRow], metrics: Metrics, gpus: Vec<GpuMetrics>, gpu_counters: bool, gpu_pids: HashMap<u32, f32>) -> Self {
        Self {
            at: Instant::now(),
            procs: rows.iter().filter_map(|r| Some((r.pid, (ps.get_static(r.pid)?.clone(), *r)))).collect(),
            titles: ps.window_titles().clone(),
            metrics,
            gpus,
            gpu_counters,
            gpu_pids,
        }
    }

    pub fn fresh(&self) -> bool {
        self.at.elapsed() <= FRESH
    }

    pub fn info(&self, pid: u32) -> Option<&ProcStatic> {
        self.procs.get(&pid).map(|p| &p.0)
    }

    pub fn row(&self, pid: u32) -> Option<&ProcRow> {
        self.procs.get(&pid).map(|p| &p.1)
    }

    pub fn gpu(&self, pid: u32) -> f32 {
        self.gpu_pids.get(&pid).copied().unwrap_or(0.0)
    }

    /// Tiến trình mẹ còn chạy. Windows dùng lại PID: số của mẹ đã sang chương trình mở sau thì không phải mẹ nữa.
    pub fn parent_of(&self, pid: u32) -> Option<&ProcStatic> {
        let child = self.info(pid)?;
        self.info(child.ppid).filter(|p| is_parent(p, child))
    }

    pub fn children_of(&self, pid: u32) -> Vec<u32> {
        let Some(parent) = self.info(pid) else { return Vec::new() };
        self.procs.values().filter(|(p, _)| is_parent(parent, p)).map(|(p, _)| p.pid).collect()
    }
}

/// Bộ lấy mẫu riêng của một Toolbox.
pub struct Own {
    procs: ProcSampler,
    metrics: MetricsSampler,
    gpu: GpuSampler,
    last: Option<Instant>,
}

impl Default for Own {
    fn default() -> Self {
        Self { procs: ProcSampler::new(), metrics: MetricsSampler::new(), gpu: GpuSampler::new(), last: None }
    }
}

impl Own {
    /// CPU %, tốc độ đĩa / mạng là chênh lệch giữa hai mẫu: chưa có mẫu nào gần đây thì lấy hai mẫu cách nhau 0,5 s.
    pub fn sample(&mut self) -> Live {
        if self.last.is_none_or(|t| t.elapsed() > FRESH * 5) {
            self.procs.sample();
            self.metrics.sample();
            self.gpu.sample();
            std::thread::sleep(WINDOW);
        }
        let s = self.procs.sample();
        let metrics = self.metrics.sample();
        let (gpus, pids) = self.gpu.sample();
        self.last = Some(Instant::now());
        Live::new(&self.procs, &s.rows, metrics, gpus, self.gpu.counting(), pids)
    }
}

#[cfg(test)]
pub(crate) fn fake(procs: Vec<(ProcStatic, ProcRow)>, at: Instant) -> Live {
    use super::metrics::{Counts, Cpu, Mem};
    Live {
        at,
        procs: procs.into_iter().map(|p| (p.0.pid, p)).collect(),
        titles: HashMap::new(),
        metrics: Metrics {
            t: 0,
            cpu: Cpu { total: 42.0, cores: vec![42.0], mhz: 3_000 },
            mem: Mem { used: 1, total: 2, avail: 1, committed: 1, commit_limit: 2, cached: 0, paged_pool: 0, nonpaged_pool: 0 },
            disks: Vec::new(),
            nets: Vec::new(),
            counts: Counts { processes: 1, threads: 1, handles: 1 },
            uptime_s: 60,
            battery: None,
        },
        gpus: Vec::new(),
        gpu_counters: true,
        gpu_pids: HashMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::procs::test_proc;

    #[test]
    fn a_reused_parent_pid_is_not_the_parent() {
        // 20 mở 30; mẹ của 20 (PID 30) đã thoát và số 30 sang tiến trình con: không được thành vòng
        let s = fake(vec![test_proc(4, 0, 500), test_proc(8, 4, 400), test_proc(20, 30, 1_000), test_proc(30, 20, 2_000), test_proc(40, 99, 1_500)], Instant::now());
        assert_eq!(s.parent_of(30).map(|p| p.pid), Some(20));
        assert!(s.parent_of(20).is_none() && s.parent_of(40).is_none() && s.parent_of(4).is_none());
        assert_eq!((s.children_of(20), s.children_of(30)), (vec![30], vec![]));
        assert_eq!(s.parent_of(8).map(|p| p.pid), Some(4), "Registry / Secure System ghi giờ sớm hơn System");
    }
}
