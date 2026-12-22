// Bộ công cụ CHỈ ĐỌC cho trợ lý AI (vòng lặp tool-use trong ai.rs) và cho MCP server (core/mcp.rs, binary fomeg-windows-app-mcp).
// Theo RustWTM (crates/wtm-ai/src/tools.rs): mỗi tool có tên, mô tả, JSON schema; kết quả là văn bản gọn.
//
// Giới hạn cứng: không tool nào ghi / xoá / tắt / dừng / kết thúc / khởi chạy gì. Muốn thao tác thì model viết khối đề
// xuất (`xoa`, `dong_cong`, `don_dep`, `tat_khoi_dong`, `dich_vu`, `ket_thuc`) và người dùng tự xác nhận trong app.
//
// Hiệu năng: không có vòng lấy mẫu riêng. Tiến trình / CPU / GPU lấy từ mẫu monitor vừa đo (≤ 2 s); không có thì tự đo khi một tool
// cần (hai mẫu cách 0,5 s để có tốc độ, dùng lại trong 2 s), xem core/live.rs. Danh sách khởi động / dịch vụ quét một lần và dùng
// lại 60 s. Dữ liệu chỉ app có (lịch sử hiệu năng, kết quả quét ổ đĩa, kết quả dọn dẹp) đến qua `AppData` khi chạy trong app.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::cleanup::Cleaner;
use super::crash::caught;
use super::du::{self, sz};
use super::live::{Live, Own};
use super::procs::{ProcRow, ProcStatic};
use super::util::ellipsis;
use super::{ports, scan, secrets, track, Item, ScanResult};

/// Trần độ dài một kết quả (ký tự).
pub const MAX_OUT: usize = 6000;
/// Tool trả kết quả đầy đủ, không cắt ở MAX_OUT.
const UNCAPPED: &[&str] = &["environment_variables"];
const SCAN_FRESH: Duration = Duration::from_secs(60);
/// Lần quét dọn dẹp của trang Dọn dẹp cũ hơn mức này thì tool tự quét lại (app cũng không cho dọn theo nó nữa: cleanup.rs PLAN_LIFETIME).
const CLEANUP_OLD: Duration = Duration::from_secs(30 * 60);
/// Như trên, với lần quét riêng của tool (MCP giữ một Toolbox suốt nhiều giờ).
const CLEANUP_OWN_OLD: Duration = Duration::from_secs(5 * 60);
/// Đợi các mục đang đo tối đa chừng này rồi trả lời với phần đã có.
const CLEANUP_WAIT: Duration = Duration::from_secs(10);

// giá trị của các tham số lựa chọn (cái đầu là mặc định): dùng cho cả schema lẫn lúc kiểm tra
const PROC_SORTS: [&str; 4] = ["cpu", "memory", "disk", "gpu"];
const SOURCES: [&str; 6] = ["all", "registry", "folder", "task", "service", "store"];
const START_TYPES: [&str; 7] = ["all", "auto", "delayed", "demand", "disabled", "boot", "system"];
const APP_SORTS: [&str; 4] = ["size", "name", "date", "last_used"];

/// Dữ liệu chỉ có khi chạy trong app (MCP không có).
pub trait AppData {
    /// Tóm tắt lịch sử CPU / RAM / đĩa / mạng `minutes` phút gần nhất.
    fn history(&self, minutes: u32) -> Option<String>;
    /// Tóm tắt lần quét ổ đĩa đang có (trang Ổ cứng), `focus` = thư mục cần chi tiết.
    fn disk_summary(&self, focus: Option<&str>) -> Option<String>;
    /// Chính lần quét đó.
    fn disk_scan(&self) -> Option<Arc<du::Scan>> {
        None
    }
    /// Bộ quét của trang Dọn dẹp (kết quả gần nhất, có thể đang đo tiếp).
    fn cleaner(&self) -> Option<&Cleaner> {
        None
    }
    /// Thông tin app: phiên bản, quyền Admin, chu kỳ cập nhật…
    fn app_info(&self) -> String;
    /// Mẫu monitor vừa đo. Hỏi là nhờ monitor chia sẻ tiếp trong vài phút tới, nên lần đầu có thể chưa có.
    fn live(&self) -> Option<Arc<Live>> {
        None
    }
}

/// Tên tool -> nhãn tiếng Việt cho giao diện ("Đã xem: …").
pub fn label(name: &str) -> &'static str {
    match name {
        "system_overview" => "tổng quan máy",
        "hardware" => "cấu hình phần cứng",
        "metrics_history" => "lịch sử hiệu năng",
        "list_processes" => "danh sách tiến trình",
        "process_report" => "chi tiết tiến trình",
        "process_tree" => "cây tiến trình",
        "startup_items" => "mục khởi động",
        "services" => "dịch vụ",
        "recent_changes" => "thay đổi gần đây",
        "service_details" => "chi tiết dịch vụ",
        "ports" => "cổng mạng",
        "drives" => "ổ đĩa",
        "disk_usage" => "dung lượng thư mục",
        "folder_files" => "tệp trong thư mục",
        "scan_folder" => "quét thư mục",
        "largest_files" => "tệp lớn nhất",
        "cleanup_report" => "kết quả dọn dẹp",
        "app_info" => "thông tin ứng dụng",
        "installed_apps" => "ứng dụng đã cài",
        "app_folders" => "thư mục của ứng dụng",
        "leftovers" => "phần còn sót sau khi gỡ",
        "environment_variables" => "biến môi trường",
        _ => "dữ liệu máy",
    }
}

pub struct Toolbox<'a> {
    app: Option<&'a dyn AppData>,
    live: Option<Arc<Live>>,
    own: Option<Own>,
    scan: Option<(Instant, ScanResult)>,
    cleaner: Option<Cleaner>,
    /// Gửi dòng lệnh của tiến trình, mục khởi động, dịch vụ (đã lọc bí mật): Cài đặt → Trợ lý AI. Tắt = chỉ gửi đường dẫn exe.
    pub command_lines: bool,
    /// MCP: app đang mở nhưng hết chỗ cho agent, nên đo tại chỗ. Để không nói nhầm là app chưa mở.
    pub app_busy: bool,
    /// Bật lên thì tool đang chạy thôi đo và trả lời ngay (nút Dừng của trợ lý trong app; MCP không có).
    pub stop: Arc<AtomicBool>,
}

impl<'a> Toolbox<'a> {
    pub fn new(app: Option<&'a dyn AppData>) -> Self {
        Self {
            app,
            live: None,
            own: None,
            scan: None,
            cleaner: None,
            command_lines: true,
            app_busy: false,
            stop: Arc::default(),
        }
    }

    /// Mô tả tool (name, description, inputSchema) – dạng MCP; ai.rs đổi sang dạng của từng nhà cung cấp.
    pub fn tools(&self) -> Vec<Value> {
        let none = || json!({ "type": "object", "properties": {} });
        let pid = || json!({ "type": "object", "properties": { "pid": { "type": "integer" } }, "required": ["pid"] });
        vec![
            tool("system_overview", "Current CPU, memory, GPU, disk and network load, uptime, battery, and the busiest processes (by CPU and by memory, grouped by app). Start here for 'why is my PC slow'.", none()),
            tool("hardware", "Hardware and OS: CPU model and cores, RAM size and modules, GPUs, physical disks (SSD/HDD), motherboard, Windows version, boot time.", none()),
            tool("metrics_history", "CPU / memory / disk / network over the last minutes (min, average, max, peaks). Only while the app is open. The app keeps 15 min to 6 h of history (user setting, default 1 h); data older than 15 min is stored as 5-second points that keep the highest value. The answer says how much history exists.", json!({ "type": "object", "properties": { "minutes": { "type": "integer", "minimum": 1, "maximum": 360 } } })),
            tool("list_processes", "Processes sorted by cpu, memory, disk or gpu, optionally filtered by part of the name. group=true sums processes of the same app (e.g. all chrome.exe). Each line has the PID and parent PID (PIDs or image names go in a `ket_thuc` proposal).", json!({
                "type": "object",
                "properties": {
                    "sort": { "type": "string", "enum": PROC_SORTS },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100 },
                    "name": { "type": "string", "description": "Part of the image name, e.g. chrome" },
                    "group": { "type": "boolean" }
                }
            })),
            tool("process_report", "Everything known about one process: path, publisher, description, command line, user, start time, usage, parent chain, children, Windows services it hosts, ports it listens on, whether it starts with Windows. Use it to explain what a process is and whether it is safe.", pid()),
            tool("process_tree", "Ancestors and ALL descendants of one process with CPU/memory of each and the TOTAL of the whole branch (e.g. an app plus its WebView2 / browser helper processes).", pid()),
            tool("startup_items", "Things that start with Windows (Registry Run, Startup folder, Scheduled Tasks, services, Store apps): enabled or not, publisher, command, and when Windows last saw the program run (BAM / Prefetch / UserAssist) – a startup item whose program has not run for months is a good candidate to disable. `KHÔNG CÒN TỆP CHẠY` = the program file no longer exists (left over from an uninstalled program). Filter by source, state or name. Names are what a `tat_khoi_dong` proposal uses. A long list comes in pages: the last line gives the `offset` of the next one.", json!({
                "type": "object",
                "properties": {
                    "source": { "type": "string", "enum": SOURCES },
                    "enabled_only": { "type": "boolean" },
                    "name": { "type": "string" },
                    "include_microsoft": { "type": "boolean" },
                    "offset": { "type": "integer", "minimum": 0 }
                }
            })),
            tool("services", "Windows services with state, start type, account and PID, optionally filtered by part of the name, by start type, by state, or third-party only (Microsoft's own services are shown shorter; service_details has everything about one). The service name in parentheses is what a `dich_vu` proposal uses. A long list comes in pages: the last line gives the `offset` of the next one.", json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "start_type": { "type": "string", "enum": START_TYPES, "description": "delayed = automatic (delayed start), demand = manual" },
                    "running_only": { "type": "boolean" },
                    "third_party_only": { "type": "boolean" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 300 },
                    "offset": { "type": "integer", "minimum": 0 }
                }
            })),
            tool("service_details", "One service by its service name or display name: description, path, account, start type, state, PID, memory, whether the app treats it as critical.", json!({ "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"] })),
            tool("ports", "Listening TCP ports with the process holding each and who can reach it (this PC only / one network / every network). With `port`: who uses that one port, TCP and UDP. Without it only TCP is listed unless udp=true.", json!({
                "type": "object",
                "properties": { "port": { "type": "integer", "minimum": 1, "maximum": 65535 }, "udp": { "type": "boolean", "description": "Also list UDP ports" } }
            })),
            tool("drives", "Every drive with type, file system, size and free space.", none()),
            tool("disk_usage", "Largest folders and likely junk/cache folders from the Disk page's EXISTING scan (whatever drive the user scanned), optionally details of one folder. If the folder is not in that scan, call scan_folder instead of asking the user to scan.", json!({ "type": "object", "properties": { "path": { "type": "string" } } })),
            tool("scan_folder", "Measure ONE folder right now (any path on a drive of this PC, not \\\\server\\share; e.g. C:\\Users\\A\\.cache or a cache from cleanup_report): total size, file count, and the biggest subfolders as a tree `depth` levels deep with sizes, file counts and last-modified month, plus the 10 largest files in it. Read-only (names, sizes, dates; never file contents), does not follow junctions, stops after ~12 s and then reports minimum sizes. Use it to see what is inside a folder before suggesting to clean or delete it; never ask the user to scan first. Then folder_files for the files of one subfolder.", json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Full path of the folder" },
                    "depth": { "type": "integer", "minimum": 1, "maximum": 3, "description": "Subfolder levels to show (default 2)" },
                    "limit": { "type": "integer", "minimum": 3, "maximum": 30, "description": "Subfolders per level (default 12)" }
                },
                "required": ["path"]
            })),
            tool("largest_files", "The files that take the most space on disk, with full paths, from the Disk page's EXISTING scan (all subfolders), optionally only those inside `path`. If there is no scan or the folder is not in it, call scan_folder: it lists the largest files of one folder too. Lines marked as kept by Windows (pagefile.sys, hiberfil.sys…) cannot be deleted: do not propose them.", json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Only files inside this folder (full path)" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "Default 20" }
                }
            })),
            tool("folder_files", "The largest files directly inside one folder (name, size, modified date). Metadata only, never file contents.", json!({ "type": "object", "properties": { "path": { "type": "string" }, "limit": { "type": "integer", "minimum": 1, "maximum": 50 } }, "required": ["path"] })),
            tool("cleanup_report", "What the Cleanup page can clean: temp files, error reports, dumps, update caches, shader caches, Recycle Bin and app caches, with sizes, safety and ids usable in a `don_dep` proposal. Scans if there is no recent scan (up to ~13 s). Items whose size is not known yet or could not be read are named on their own lines: their size is unknown, not small.", none()),
            tool("installed_apps", "Installed programs like Windows Settings > Apps > Installed apps (desktop apps from the Uninstall registry + Store/MSIX apps): name, publisher, version, install date, LAST USED (when Windows last saw any of its programs run, plus how many times the user opened it from Start/Explorer), size, scope, install folder. \"chưa thấy dùng từ <date>\" = no run seen since then, Windows keeps no older history; \"không rõ\" = there is no program to look up, so never call such an app unused. sort=last_used lists the least recently used first (unknown ones last) – good for 'what can I uninstall'. Sizes marked \"đo\" are measured from the install folder, \"≈\" is what the installer declared (often missing data in AppData). measure=true measures install folders now (up to ~10 s). Uninstalling is done by the user on the Apps page, never by you.", json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Part of the app or publisher name" },
                    "sort": { "type": "string", "enum": APP_SORTS },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
                    "include_system": { "type": "boolean" },
                    "measure": { "type": "boolean" }
                }
            })),
            tool("recent_changes", "What THIS app changed in Windows startup lately (newest first, up to 50): startup items switched on or off and services whose start type was changed, with the state before, after and now. Use it for \"what did I turn off\", \"since when\", or when something stopped working after a change. Changes made by other programs are not listed. To put something back, tell the user to press Undo under Recent changes on the Startup or Services page, or propose it in a `dich_vu` block.", none()),
            tool("app_folders", "Folders that belong to ONE installed app (install folder + data folders in AppData, ProgramData, Program Files, profile dot-folders found by the app's name / exe / publisher), measured, with folders also used by another installed app marked shared. Use it before advising to uninstall, or to say what stays after uninstalling.", json!({ "type": "object", "properties": { "name": { "type": "string", "description": "Part of the app name as listed by installed_apps" } }, "required": ["name"] })),
            tool("leftovers", "What uninstalled apps left behind: folders of apps that were removed (the app remembers apps it saw before), data of Store apps that are no longer installed, and WindowsApps folders no longer used by this account (packages other accounts still use, packages no account uses any more, old versions, orphans – those are only reported). Measured sizes. Folders can be proposed for deletion in an `xoa` block. Takes up to ~15 s.", none()),
            tool("environment_variables", "Windows environment variables of the user and of the system, read from the registry like the Environment Variables dialog: raw value (with %VAR% unexpanded) and its expansion, REG_EXPAND_SZ, list variables (Path, PSModulePath, PATHEXT…) split into entries marked missing folder / duplicate / already in the system variable, effective PATH length. Only values that are clearly harmless (paths, numbers, a few well-known variables) are shown; every other value is hidden as •••• because it may be a secret – hidden does not mean broken, and never ask for it. Changes are proposed in a `bien_moi_truong` block, never made by you.", json!({ "type": "object", "properties": { "name": { "type": "string", "description": "Only variables whose name contains this (e.g. path)" } } })),
            tool("app_info", "This app: version, running as administrator or not, update interval, performance history length, whether it runs under another account than the one signed in to Windows (then per-user data is that account's), and whether it starts with Windows (its entry in the Run registry key).", none()),
        ]
    }

    /// Chạy một tool. Lỗi = thông báo cho model (tham số sai, không tìm thấy…).
    pub fn run(&mut self, name: &str, args: &Value) -> Result<String, String> {
        // một công cụ sập thì chỉ câu tra cứu đó lỗi, không mất cả lượt trả lời hay kết nối của agent
        caught(|| self.run_tool(name, args)).unwrap_or_else(|| Err("Công cụ này gặp lỗi bên trong app. Hãy dùng công cụ khác và báo người dùng.".into()))
    }

    fn run_tool(&mut self, name: &str, args: &Value) -> Result<String, String> {
        let out = match name {
            "system_overview" => self.overview(),
            "hardware" => Ok(hardware()),
            "metrics_history" => {
                let m = arg_u64(args, "minutes").unwrap_or(10).clamp(1, 360) as u32;
                self.app.and_then(|a| a.history(m)).ok_or_else(|| self.only_in_app("Lịch sử hiệu năng"))
            }
            "list_processes" => self.list_processes(args),
            "process_report" => self.process_report(arg_pid(args)?),
            "process_tree" => self.process_tree(arg_pid(args)?),
            "startup_items" => self.startup_items(args),
            "recent_changes" => {
                let changes = crate::core::changes::list()?;
                Ok(changes_text(&changes, self.scan()))
            }
            "services" => self.services(args),
            "service_details" => self.service_details(arg_str(args, "name").ok_or("Thiếu `name`.")?),
            "ports" => self.ports(args),
            "drives" => Ok(drives()),
            "disk_usage" => self.disk_usage(arg_str(args, "path")),
            "scan_folder" => scan_folder(
                arg_str(args, "path").ok_or("Thiếu `path`.")?,
                arg_u64(args, "depth").unwrap_or(2).clamp(1, 3) as usize,
                arg_u64(args, "limit").unwrap_or(12).clamp(3, 30) as usize,
                &self.stop,
            ),
            "largest_files" => match self.app.map(|a| a.disk_scan()) {
                Some(Some(scan)) => largest_files(&scan, arg_str(args, "path"), arg_u64(args, "limit").unwrap_or(20).clamp(1, 50) as usize),
                Some(None) => Ok("Trang Ổ cứng chưa có lần quét nào. Dùng scan_folder để quét một thư mục ngay (kể cả tệp lớn nhất trong đó), hoặc bảo người dùng quét cả ổ ở trang Ổ cứng.".into()),
                None => Ok(format!("{} Dùng scan_folder để quét một thư mục ngay.", self.only_in_app("Danh sách tệp lớn nhất của trang Ổ cứng"))),
            },
            "folder_files" => folder_files(arg_str(args, "path").ok_or("Thiếu `path`.")?, arg_u64(args, "limit").unwrap_or(20).clamp(1, 50) as usize, &self.stop),
            "cleanup_report" => self.cleanup_report(),
            "installed_apps" => Ok(crate::core::apps::ai_report(
                arg_str(args, "name"),
                arg_choice(args, "sort", &APP_SORTS)?,
                arg_u64(args, "limit").unwrap_or(40).clamp(1, 200) as usize,
                args.get("include_system").and_then(Value::as_bool).unwrap_or(false),
                args.get("measure").and_then(Value::as_bool).unwrap_or(false),
                &self.stop,
            )),
            "app_folders" => {
                let n = arg_str(args, "name").ok_or("Thiếu `name`.")?.to_lowercase();
                let list = crate::core::apps::list().apps;
                let a = list.iter().find(|a| a.name.to_lowercase() == n).or_else(|| list.iter().find(|a| a.name.to_lowercase().contains(&n))).ok_or_else(|| format!("Không có ứng dụng nào tên chứa \"{n}\"."))?;
                let r = crate::core::leftovers::related(&a.id, &self.stop)?;
                let mut s = format!("{} ({}) – {} thư mục:\n", a.name, a.publisher, r.len());
                for f in r {
                    let edited = if f.newest > 0 { format!(" · tệp mới nhất sửa {}", crate::core::usage::describe(f.newest, 0)) } else { String::new() };
                    let _ = writeln!(s, "- {} · {}{} · {} · {}{}{edited}", f.path, if f.partial { "≥" } else { "" }, sz(f.bytes), f.area, f.reason, f.shared.map(|o| format!(" · DÙNG CHUNG với {o}")).unwrap_or_default());
                }
                Ok(s)
            }
            "leftovers" => Ok(crate::core::leftovers::ai_report(&crate::core::leftovers::scan(&self.stop))),
            "environment_variables" => Ok(crate::core::env_vars::ai_report(arg_str(args, "name"))),
            "app_info" => {
                let base = self.app.map(|a| a.app_info()).unwrap_or_else(|| format!("Vietnamese's Ultimate W App {} (MCP, {}) · Admin: {}", env!("CARGO_PKG_VERSION"), if self.app_busy { "app đang mở nhưng hết chỗ cho agent" } else { "app chưa mở" }, yes(crate::is_elevated())));
                // một chỗ cho trợ lý trong app, MCP qua pipe và MCP chạy riêng (AppData::app_info còn trả lời `ping`, phải rẻ)
                let other = crate::core::elevate::other_user()
                    .map(|o| format!(" · app chạy bằng tài khoản {}, người đang đăng nhập Windows là {}: mục khởi động, biến người dùng, ứng dụng và thư mục người dùng mà app đọc được là của {}", o.running, o.signed_in, o.running))
                    .unwrap_or_default();
                Ok(format!("{base} · chạy cùng Windows: {}{other}", crate::core::autostart::summary()))
            }
            _ => Err(format!("Không có tool `{name}`.")),
        }?;
        // biến môi trường gửi ĐỦ (Path người dùng phải so với Path hệ thống; bị cắt là model đề xuất sai)
        Ok(if UNCAPPED.contains(&name) { out } else { cap(out) })
    }

    // ---------------- lấy mẫu ----------------

    /// Mẫu tiến trình + máy còn mới (≤ 2 s): cái đang giữ, của monitor, hoặc tự đo.
    fn fresh(&mut self) -> Arc<Live> {
        if let Some(live) = self.live.as_ref().filter(|l| l.fresh()) {
            return live.clone();
        }
        let live = match self.app.and_then(|a| a.live()).filter(|l| l.fresh()) {
            Some(live) => {
                self.own = None; // bộ đếm và bộ đệm của bộ lấy mẫu riêng (~10 MB) không còn cần
                live
            }
            None => Arc::new(self.own.get_or_insert_with(Own::default).sample()),
        };
        self.live = Some(live.clone());
        live
    }

    fn scan(&mut self) -> &ScanResult {
        if self.scan.as_ref().is_none_or(|(t, _)| t.elapsed() > SCAN_FRESH) {
            self.scan = Some((Instant::now(), scan::run()));
        }
        &self.scan.as_ref().expect("vừa quét").1
    }

    // ---------------- tools ----------------

    fn overview(&mut self) -> Result<String, String> {
        let live = self.fresh();
        let m = &live.metrics;
        let mut s = String::new();
        let _ = writeln!(s, "CPU {:.0}% ({} luồng logic, {} MHz) · RAM {} / {} ({:.0}%), commit {} / {} · {} tiến trình, {} luồng, {} handle · bật máy {}",
            m.cpu.total, m.cpu.cores.len(), m.cpu.mhz, sz(m.mem.used), sz(m.mem.total), pct(m.mem.used, m.mem.total), sz(m.mem.committed), sz(m.mem.commit_limit),
            m.counts.processes, m.counts.threads, m.counts.handles, dur(m.uptime_s));
        for g in &live.gpus {
            let _ = match live.gpu_counters {
                true => writeln!(s, "GPU {}: {:.0}% · VRAM {} / {}", g.name, g.util, sz(g.ded_used), sz(g.ded_total)),
                false => writeln!(s, "GPU {}: không đọc được tải (bộ đếm hiệu năng GPU của Windows hỏng hoặc bị tắt) · VRAM {}", g.name, sz(g.ded_total)),
            };
        }
        if m.disks.is_empty() {
            s.push_str("Đĩa: không đọc được (bộ đếm hiệu năng đĩa của Windows hỏng hoặc bị tắt)\n");
        }
        for d in &m.disks {
            let _ = writeln!(s, "Đĩa {} {}: bận {:.0}% · đọc {}/s · ghi {}/s", d.id, d.name, d.active, sz(d.read as u64), sz(d.write as u64));
        }
        for n in m.nets.iter().filter(|n| n.rx + n.tx > 0.0 || n.link_bps > 0) {
            let _ = writeln!(s, "Mạng {} ({}): nhận {}/s · gửi {}/s", n.name, n.kind, sz(n.rx as u64), sz(n.tx as u64));
        }
        if let Some(b) = &m.battery {
            let _ = writeln!(s, "Pin {}%{}", b.percent, if b.charging { " · đang sạc" } else if b.plugged { " · cắm sạc" } else { "" });
        }
        let groups = groups(&live);
        let mut by_cpu: Vec<&Group> = groups.values().collect();
        by_cpu.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        s.push_str("Tốn CPU nhất (theo ứng dụng):\n");
        for g in by_cpu.iter().take(8).filter(|g| g.cpu >= 0.1) {
            let _ = writeln!(s, "  {}", g.line(&live));
        }
        let mut by_mem = by_cpu;
        by_mem.sort_by_key(|g| std::cmp::Reverse(g.mem));
        s.push_str("Tốn RAM nhất (theo ứng dụng):\n");
        for g in by_mem.iter().take(8) {
            let _ = writeln!(s, "  {}", g.line(&live));
        }
        Ok(s)
    }

    fn list_processes(&mut self, args: &Value) -> Result<String, String> {
        let live = self.fresh();
        let sort = arg_choice(args, "sort", &PROC_SORTS)?;
        let limit = arg_u64(args, "limit").unwrap_or(25).clamp(1, 100) as usize;
        let needle = arg_str(args, "name").map(str::to_lowercase);
        let mut s = String::new();
        if args.get("group").and_then(Value::as_bool).unwrap_or(false) {
            let mut gs: Vec<Group> = groups(&live).into_values().filter(|g| needle.as_ref().is_none_or(|n| g.name.to_lowercase().contains(n))).collect();
            match sort {
                "memory" => gs.sort_by_key(|g| std::cmp::Reverse(g.mem)),
                "disk" => gs.sort_by_key(|g| std::cmp::Reverse(g.disk)),
                "gpu" => gs.sort_by(|a, b| b.gpu.total_cmp(&a.gpu)),
                _ => gs.sort_by(|a, b| b.cpu.total_cmp(&a.cpu)),
            }
            let _ = writeln!(s, "{} ứng dụng (gộp theo tên tệp), sắp theo {sort}:", gs.len());
            for g in gs.iter().take(limit) {
                let _ = writeln!(s, "{}", g.line(&live));
            }
            return Ok(s);
        }
        let mut ps: Vec<&(ProcStatic, ProcRow)> = live.procs.values().filter(|(p, _)| needle.as_ref().is_none_or(|n| p.name.to_lowercase().contains(n))).collect();
        match sort {
            "memory" => ps.sort_by_key(|(_, r)| std::cmp::Reverse(r.mem)),
            "disk" => ps.sort_by_key(|(_, r)| std::cmp::Reverse(r.disk)),
            "gpu" => ps.sort_by(|a, b| live.gpu(b.0.pid).total_cmp(&live.gpu(a.0.pid))),
            _ => ps.sort_by(|a, b| b.1.cpu.total_cmp(&a.1.cpu)),
        }
        let _ = writeln!(s, "{} tiến trình{}, sắp theo {sort}. Cột: tên PID (cha) · CPU · RAM · đĩa/s · GPU · loại", ps.len(), if needle.is_some() { " khớp" } else { "" });
        for (p, r) in ps.iter().take(limit) {
            let gone = if p.ppid != 0 && live.parent_of(p.pid).is_none() { " đã thoát" } else { "" };
            let _ = writeln!(s, "{} {} (cha {}{gone}) · {:.1}% · {} · {}/s · {} · {}{}", p.name, p.pid, p.ppid, r.cpu, sz(r.mem), sz(r.disk), gpu_text(&live, live.gpu(p.pid)), kind_vi(&p.kind), if p.elevated { " · Admin" } else { "" });
        }
        if ps.len() > limit {
            let _ = writeln!(s, "… và {} tiến trình nữa", ps.len() - limit);
        }
        Ok(s)
    }

    fn process_report(&mut self, pid: u32) -> Result<String, String> {
        let live = self.fresh();
        let (p, r) = live.procs.get(&pid).ok_or_else(|| format!("Không có tiến trình PID {pid}."))?;
        let mut s = String::new();
        let _ = writeln!(s, "{} (PID {pid})", p.name);
        if !p.desc.is_empty() {
            let _ = writeln!(s, "Mô tả: {}", p.desc);
        }
        let _ = writeln!(s, "Đường dẫn: {}", or_dash(&p.exe));
        if let Some((_, n)) = crate::core::usage::get().exe(&p.exe).filter(|x| x.1 > 0) {
            let _ = writeln!(s, "Người dùng đã mở chương trình này {n} lần (Start / Explorer)");
        }
        let _ = writeln!(s, "Nhà phát hành: {}", or_dash(&p.publisher));
        let _ = writeln!(s, "Loại: {} · người dùng {} · phiên {}{}", kind_vi(&p.kind), or_dash(&p.user), p.session, if p.elevated { " · chạy quyền Admin" } else { "" });
        if p.start_ms > 0 {
            let _ = writeln!(s, "Bắt đầu: {}", time_text(p.start_ms));
        }
        let _ = writeln!(s, "Đang dùng: CPU {:.1}% · RAM {} · đĩa {}/s · GPU {} · {} luồng · {} handle", r.cpu, sz(r.mem), sz(r.disk), gpu_text(&live, live.gpu(pid)), r.threads, r.handles);
        if let Some(t) = live.titles.get(&pid) {
            let _ = writeln!(s, "Cửa sổ: {t}");
        }
        if !p.cmd.is_empty() {
            let _ = writeln!(s, "Dòng lệnh: {}", if self.command_lines { secrets::redact(&p.cmd) } else { NO_COMMAND_LINES.into() });
        }
        // cha
        let (mut chain, last) = ancestors(&live, p);
        if last != 0 && chain.len() < 8 {
            chain.push(format!("PID {last} (đã thoát)"));
        }
        if !chain.is_empty() {
            let _ = writeln!(s, "Được khởi chạy bởi: {}", chain.join(" ← "));
        }
        let kids = live.children_of(pid);
        if !kids.is_empty() {
            let names: Vec<String> = kids.iter().take(10).filter_map(|k| live.info(*k).map(|x| format!("{} {}", x.name, x.pid))).collect();
            let _ = writeln!(s, "Tiến trình con ({}): {}{}", kids.len(), names.join(", "), if kids.len() > 10 { ", …" } else { "" });
        }
        let exe = p.exe.to_lowercase();
        let scan = self.scan();
        let warnings = scan_warnings(scan);
        let svcs: Vec<String> = scan.services.iter().filter(|x| x.pid == pid).map(|x| format!("{} ({})", x.name, x.key1)).collect();
        if !svcs.is_empty() {
            let _ = writeln!(s, "Chạy dịch vụ: {}", svcs.join(", "));
        }
        let starts: Vec<String> = scan.startup.iter().filter(|x| !exe.is_empty() && track::runs(x, &exe)).map(|x| format!("{} [{}{}]", x.name, x.source, if x.on { "" } else { ", đang tắt" })).collect();
        if !starts.is_empty() {
            let _ = writeln!(s, "Khởi động cùng Windows qua: {}", starts.join("; "));
        }
        if let Ok(uses) = ports::list(true) {
            let mine: Vec<String> = uses.iter().filter(|u| u.pid == pid).map(|u| format!("{} {} ({})", u.proto, u.port, reach_vi(u.reach))).collect();
            if !mine.is_empty() {
                let _ = writeln!(s, "Nghe cổng: {}", mine.join(", "));
            }
        }
        s.push_str(&warnings);
        Ok(s)
    }

    fn process_tree(&mut self, pid: u32) -> Result<String, String> {
        let live = self.fresh();
        let p = live.info(pid).ok_or_else(|| format!("Không có tiến trình PID {pid}."))?;
        let mut s = String::new();
        let (mut chain, _) = ancestors(&live, p);
        if !chain.is_empty() {
            chain.reverse();
            let _ = writeln!(s, "Tổ tiên: {}", chain.join(" → "));
        }
        let (mut cpu, mut mem, mut n) = (0f32, 0u64, 0usize);
        let mut lines = Vec::new();
        let mut stack = vec![(pid, 0usize)];
        let mut seen = HashSet::new();
        while let Some((id, depth)) = stack.pop() {
            if !seen.insert(id) || depth > 12 {
                continue;
            }
            let Some((x, r)) = live.procs.get(&id) else { continue };
            let (c, m) = (r.cpu, r.mem);
            cpu += c;
            mem += m;
            n += 1;
            if lines.len() < 80 {
                lines.push(format!("{}{} {} · {:.1}% · {}", "  ".repeat(depth), x.name, id, c, sz(m)));
            }
            let mut kids = live.children_of(id);
            kids.sort_unstable_by(|a, b| b.cmp(a));
            stack.extend(kids.into_iter().map(|k| (k, depth + 1)));
        }
        let _ = writeln!(s, "Nhánh {} {}: {n} tiến trình · TỔNG CPU {:.1}% · TỔNG RAM {}", p.name, pid, cpu, sz(mem));
        for l in &lines {
            let _ = writeln!(s, "{l}");
        }
        if n > lines.len() {
            let _ = writeln!(s, "… và {} tiến trình nữa", n - lines.len());
        }
        Ok(s)
    }

    fn startup_items(&mut self, args: &Value) -> Result<String, String> {
        let source = arg_choice(args, "source", &SOURCES)?;
        let offset = arg_u64(args, "offset").unwrap_or(0) as usize;
        let enabled_only = args.get("enabled_only").and_then(Value::as_bool).unwrap_or(false);
        let ms = args.get("include_microsoft").and_then(Value::as_bool).unwrap_or(false);
        let needle = arg_str(args, "name").map(str::to_lowercase);
        let cmd = self.command_lines;
        let scan = self.scan();
        let mut list: Vec<&Item> = scan
            .startup
            .iter()
            .filter(|x| source_matches(source, &x.kind))
            .filter(|x| !enabled_only || x.on)
            .filter(|x| ms || !x.is_ms)
            .filter(|x| needle.as_ref().is_none_or(|n| x.name.to_lowercase().contains(n) || x.command.to_lowercase().contains(n)))
            .collect();
        by_name(&mut list);
        let on = list.iter().filter(|x| x.on).count();
        let u = crate::core::usage::get();
        let head = format!(
            "{}{} mục khởi động ({on} đang bật){}. Cột: tên · bật/tắt · nguồn · nhà phát hành · {} · chạy lần cuối (Windows ghi nhận)\n",
            scan_warnings(scan),
            list.len(),
            if ms { "" } else { ", không tính mục của Microsoft" },
            if cmd { "lệnh" } else { "tệp chạy (dòng lệnh không gửi: người dùng đã tắt)" },
        );
        Ok(page(head, &list, offset, usize::MAX, |x| {
            let own = if crate::core::autostart::is_own(x) { " · mục chạy cùng Windows của chính app này (bật/tắt ở Cài đặt → Windows)" } else { "" };
            let own = if x.missing { format!(" · KHÔNG CÒN TỆP CHẠY (chắc là phần sót của chương trình đã gỡ){own}") } else { own.to_owned() };
            format!("{} · {} · {} · {} · {} · {}{own}", ellipsis(&x.name, 120), if x.on { "bật" } else { "tắt" }, x.source, maker(x), ellipsis(&if cmd { secrets::redact(&x.command) } else { x.file_path.clone() }, 400), item_run(&u, x))
        }))
    }

    fn services(&mut self, args: &Value) -> Result<String, String> {
        let needle = arg_str(args, "name").map(str::to_lowercase);
        let running = args.get("running_only").and_then(Value::as_bool).unwrap_or(false);
        let third = args.get("third_party_only").and_then(Value::as_bool).unwrap_or(false);
        let limit = arg_u64(args, "limit").unwrap_or(300).clamp(1, 300) as usize;
        let offset = arg_u64(args, "offset").unwrap_or(0) as usize;
        let start = arg_choice(args, "start_type", &START_TYPES)?;
        let scan = self.scan();
        let mut list: Vec<&Item> = scan
            .services
            .iter()
            .filter(|x| start == "all" || x.start_type == start)
            .filter(|x| !running || x.state == "running")
            .filter(|x| !third || !x.is_ms)
            .filter(|x| needle.as_ref().is_none_or(|n| x.name.to_lowercase().contains(n) || x.key1.to_lowercase().contains(n)))
            .collect();
        by_name(&mut list);
        let u = crate::core::usage::get();
        let head = format!(
            "{}{} dịch vụ. Cột: tên hiển thị (tên dịch vụ) · trạng thái · kiểu khởi động · PID nếu đang chạy; dịch vụ bên thứ ba thêm: tài khoản · nhà phát hành · chạy lần cuối (chỉ khi có exe riêng)\n",
            scan_warnings(scan),
            list.len()
        );
        Ok(page(head, &list, offset, limit, |x| {
            let mut row = format!("{} ({}) · {} · {}", ellipsis(&x.name, 120), x.key1, x.state, x.start_type);
            if x.pid != 0 {
                let _ = write!(row, " · PID {}", x.pid);
            }
            if x.critical {
                row.push_str(" · QUAN TRỌNG");
            }
            if x.missing {
                row.push_str(" · KHÔNG CÒN TỆP CHẠY");
            }
            if x.is_ms {
                row.push_str(" · Microsoft");
            } else {
                let _ = write!(row, " · {} · {} · {}", or_dash(&x.account), maker(x), item_run(&u, x));
            }
            row
        }))
    }

    fn service_details(&mut self, name: &str) -> Result<String, String> {
        let n = name.to_lowercase();
        let (x, warnings) = {
            let scan = self.scan();
            let warnings = scan_warnings(scan);
            let x = scan.services
                .iter()
                .find(|x| x.key1.to_lowercase() == n || x.name.to_lowercase() == n)
                .or_else(|| scan.services.iter().find(|x| x.name.to_lowercase().contains(&n) || x.key1.to_lowercase().contains(&n)))
                .cloned()
                .ok_or_else(|| format!("Không tìm thấy dịch vụ `{name}`. {warnings}"))?;
            (x, warnings)
        };
        let mut s = String::new();
        let _ = writeln!(s, "{} ({})", x.name, x.key1);
        if !x.description.is_empty() {
            let _ = writeln!(s, "Mô tả: {}", x.description);
        }
        let _ = writeln!(s, "Trạng thái: {} · kiểu khởi động: {} · tài khoản: {}", x.state, x.start_type, or_dash(&x.account));
        let _ = writeln!(s, "Nhà phát hành: {}{}", maker(&x), if x.is_ms { " (Microsoft)" } else { "" });
        let _ = writeln!(s, "Chạy lần cuối: {}", item_run(&crate::core::usage::get(), &x));
        if self.command_lines {
            let _ = writeln!(s, "Lệnh: {}", secrets::redact(&x.command));
        } else {
            let _ = writeln!(s, "Tệp chạy: {} (dòng lệnh {NO_COMMAND_LINES})", or_dash(&x.file_path));
        }
        if x.per_user {
            s.push_str("Bản riêng của lần đăng nhập này (Windows tạo từ một dịch vụ gốc): đổi kiểu khởi động là đổi cho mọi tài khoản, có hiệu lực từ lần đăng nhập sau.\n");
        }
        if x.critical {
            s.push_str("Ứng dụng coi đây là dịch vụ QUAN TRỌNG: không cho đặt Thủ công / Tắt / Dừng.\n");
        }
        if x.pid != 0 {
            if let Some(r) = self.fresh().row(x.pid) {
                let _ = writeln!(s, "Tiến trình PID {}: CPU {:.1}% · RAM {}{}", x.pid, r.cpu, sz(r.mem), if x.shared > 1 { format!(" (dùng chung với {} dịch vụ khác)", x.shared - 1) } else { String::new() });
            }
        }
        s.push_str(&warnings);
        Ok(s)
    }

    fn ports(&mut self, args: &Value) -> Result<String, String> {
        let only = match args.get("port") {
            None | Some(Value::Null) => None,
            Some(_) => Some(arg_u64(args, "port").and_then(|p| u16::try_from(p).ok()).filter(|p| *p > 0).ok_or("`port` phải là một số từ 1 tới 65535.")?),
        };
        // hỏi đúng một cổng thì luôn xem cả hai giao thức: "không ai dùng" mà quên UDP là câu trả lời sai
        let udp = only.is_some() || args.get("udp").and_then(Value::as_bool).unwrap_or(false);
        let mut uses = ports::list(udp)?;
        uses.retain(|u| only.is_none_or(|p| u.port == p));
        let live = self.fresh();
        for u in &mut uses {
            if let Some((p, r)) = live.procs.get(&u.pid) {
                u.name.clone_from(&p.name);
                u.exe.clone_from(&p.exe);
                u.cpu = r.cpu;
                u.mem = r.mem;
            }
        }
        if uses.is_empty() {
            return Ok(match only {
                Some(p) => format!("Không chương trình nào đang dùng cổng {p} (đã xem cả TCP đang nghe lẫn UDP)."),
                None if udp => "Không có cổng nào đang nghe.".into(),
                None => "Không có cổng TCP nào đang nghe (chưa xem UDP: gọi lại với udp=true).".into(),
            });
        }
        Ok(ports::ai_summary(&uses, udp))
    }

    /// Dữ liệu chỉ app có mà không lấy được: nói đúng lý do.
    fn only_in_app(&self, what: &str) -> String {
        if self.app_busy {
            format!("{what} nằm trong ứng dụng. Ứng dụng đang mở nhưng đã đủ số agent kết nối: thử lại sau, hoặc bảo người dùng đóng bớt phiên agent.")
        } else {
            format!("{what} chỉ có khi ứng dụng đang mở.")
        }
    }

    fn disk_usage(&mut self, path: Option<&str>) -> Result<String, String> {
        let Some(app) = self.app else {
            return Ok(format!("{} Dùng scan_folder để đo một thư mục ngay.", self.only_in_app("Kết quả quét của trang Ổ cứng")));
        };
        Ok(app.disk_summary(path).unwrap_or_else(|| match path {
            Some(p) => format!("Trang Ổ cứng chưa có lần quét nào. Dùng scan_folder để đo {p} ngay, folder_files để xem tệp lớn nằm trực tiếp trong đó."),
            None => "Trang Ổ cứng chưa có lần quét nào. Dùng drives để xem chỗ trống từng ổ và scan_folder để đo một thư mục.".into(),
        }))
    }

    fn cleanup_report(&mut self) -> Result<String, String> {
        let c = match self.app.and_then(AppData::cleaner).filter(|c| c.scan_age().is_some_and(|age| age <= CLEANUP_OLD)) {
            Some(c) => c,
            None => {
                let c = self.cleaner.get_or_insert_with(Cleaner::default);
                if c.scan_age().is_none_or(|age| age > CLEANUP_OWN_OLD) {
                    c.scan(|_, _| {})?;
                }
                c
            }
        };
        // các kho lớn nhất đo xong sau cùng: đợi chúng
        let t0 = Instant::now();
        while c.pending() > 0 && t0.elapsed() < CLEANUP_WAIT && !self.stop.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(100));
        }
        let mut s = c.ai_summary().ok_or("Không quét được.")?;
        if c.pending() > 0 {
            s.push_str("Các mục chưa đo xong vẫn đang được đo: gọi lại cleanup_report sau ít giây nếu cần số đủ.\n");
        }
        Ok(s)
    }
}

#[derive(Default)]
struct Group {
    name: String,
    desc: String,
    count: usize,
    cpu: f32,
    mem: u64,
    disk: u64,
    gpu: f32,
    pids: Vec<u32>,
}

/// Gộp tiến trình theo tên tệp.
fn groups(live: &Live) -> HashMap<String, Group> {
    let mut out: HashMap<String, Group> = HashMap::new();
    for (p, r) in live.procs.values() {
        let g = out.entry(p.name.to_lowercase()).or_insert_with(|| Group { name: p.name.clone(), desc: p.desc.clone(), ..Default::default() });
        g.count += 1;
        g.cpu += r.cpu;
        g.mem += r.mem;
        g.disk += r.disk;
        g.gpu += live.gpu(p.pid);
        g.pids.push(p.pid);
    }
    out
}

/// Các tiến trình mẹ còn chạy, từ gần tới xa (tối đa 8), và PID mẹ của cái xa nhất.
fn ancestors(live: &Live, p: &ProcStatic) -> (Vec<String>, u32) {
    let (mut chain, mut last) = (Vec::new(), p);
    while chain.len() < 8 {
        let Some(x) = live.parent_of(last.pid) else { break };
        chain.push(format!("{} {}", x.name, x.pid));
        last = x;
    }
    (chain, last.ppid)
}

/// Windows không cho số tải GPU (bộ đếm hỏng hoặc bị tắt) thì mọi số đều là 0: nói là không đo được.
fn gpu_text(live: &Live, percent: f32) -> String {
    if live.gpu_counters { format!("{percent:.0}%") } else { "không đo được".into() }
}

impl Group {
    fn line(&self, live: &Live) -> String {
        let pids: Vec<String> = self.pids.iter().take(4).map(u32::to_string).collect();
        format!(
            "{}{} ×{} · CPU {:.1}% · RAM {} · đĩa {}/s · GPU {} · PID {}{}",
            self.name,
            if self.desc.is_empty() { String::new() } else { format!(" ({})", self.desc) },
            self.count,
            self.cpu,
            sz(self.mem),
            sz(self.disk),
            gpu_text(live, self.gpu),
            pids.join(","),
            if self.pids.len() > 4 { ",…" } else { "" }
        )
    }
}

/// `annotations`: MCP coi tool không ghi gì là có thể đổi / xoá dữ liệu và nói chuyện với bên ngoài.
fn tool(name: &str, description: &str, schema: Value) -> Value {
    json!({ "name": name, "description": description, "inputSchema": schema, "annotations": { "readOnlyHint": true, "openWorldHint": false } })
}

/// Thay cho dòng lệnh khi người dùng tắt "Gửi dòng lệnh".
const NO_COMMAND_LINES: &str = "không gửi: người dùng đã tắt trong Cài đặt → Trợ lý AI";

/// "chạy lần cuối …" của một mục khởi động / dịch vụ; chạy nhờ chương trình của Windows thì lần chạy của chương trình đó không nói được gì.
fn item_run(u: &crate::core::usage::Usage, x: &Item) -> String {
    if x.host.is_empty() { last_run(u, &x.file_path) } else { "–".into() }
}

/// "chạy lần cuối …" của một exe (svchost / exe chung thì không nói được gì).
fn last_run(u: &crate::core::usage::Usage, exe: &str) -> String {
    if exe.is_empty() || exe.to_lowercase().ends_with("svchost.exe") {
        return "–".into();
    }
    match u.exe(exe) {
        Some((t, n)) => format!("chạy lần cuối {}", crate::core::usage::describe(t, n)),
        None if u.full => "chưa thấy chạy gần đây".into(),
        None => "không rõ (cần quyền Admin)".into(),
    }
}

fn arg_str<'v>(args: &'v Value, key: &str) -> Option<&'v str> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn arg_u64(args: &Value, key: &str) -> Option<u64> {
    let v = args.get(key)?;
    v.as_u64().or_else(|| v.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64)).or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

/// Tham số chỉ nhận vài giá trị, bỏ trống = giá trị đầu. Sai thì báo các giá trị đúng, không âm thầm hiểu thành cái khác.
fn arg_choice(args: &Value, key: &str, allowed: &[&'static str]) -> Result<&'static str, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(allowed[0]),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(allowed[0]),
        Some(v) => v
            .as_str()
            .and_then(|s| allowed.iter().find(|a| a.eq_ignore_ascii_case(s.trim())))
            .copied()
            .ok_or_else(|| format!("`{key}` phải là một trong: {}.", allowed.join(", "))),
    }
}

fn arg_pid(args: &Value) -> Result<u32, String> {
    arg_u64(args, "pid").and_then(|p| u32::try_from(p).ok()).ok_or_else(|| "Thiếu `pid` (số).".into())
}

/// Cắt ở cuối một dòng cho vừa MAX_OUT, nói rõ còn bao nhiêu dòng.
fn cap(mut s: String) -> String {
    let Some((cut, _)) = s.char_indices().nth(MAX_OUT) else { return s };
    let line_end = s[..cut].rfind('\n').map_or(0, |i| i + 1);
    // một dòng dài bất thường thì đành cắt giữa dòng, không bỏ gần hết kết quả
    let at = if line_end * 2 > cut { line_end } else { cut };
    let left = s[at..].lines().count();
    s.truncate(at);
    if at != line_end {
        s.push('\n');
    }
    let _ = write!(s, "… (đã cắt bớt {left} dòng cuối, dùng bộ lọc để xem)");
    s
}

/// Một trang của danh sách dài: từ mục `offset`, tối đa `limit` mục hoặc tới khi đầy MAX_OUT, rồi nói đã hiện tới đâu.
fn page(head: String, list: &[&Item], offset: usize, limit: usize, row: impl Fn(&Item) -> String) -> String {
    let mut s = head;
    if offset > 0 && offset >= list.len() {
        let _ = writeln!(s, "Hết danh sách: không còn mục nào từ offset={offset}.");
        return s;
    }
    let mut chars = s.chars().count() + 100; // chừa chỗ cho dòng cuối
    let mut end = offset;
    for x in list.iter().skip(offset).take(limit) {
        let line = row(x);
        chars += line.chars().count() + 1;
        if chars > MAX_OUT && end > offset {
            break;
        }
        s.push_str(&line);
        s.push('\n');
        end += 1;
    }
    if end < list.len() {
        let _ = writeln!(s, "… mới hiện mục {}–{end} trên tổng {}. Xem tiếp: gọi lại với offset={end}.", offset + 1, list.len());
    }
    s
}

/// Thứ tự cố định theo tên, để `offset` đúng cả khi danh sách được quét lại giữa hai lần gọi.
fn by_name(list: &mut [&Item]) {
    list.sort_by_cached_key(|x| (x.name.to_lowercase(), x.id.clone()));
}

/// Nguồn nào không đọc được (Task Scheduler, dịch vụ…) thì nói ra: danh sách thiếu không có nghĩa là không có.
fn scan_warnings(scan: &ScanResult) -> String {
    if scan.warnings.is_empty() { String::new() } else { format!("LƯU Ý, danh sách có thể thiếu: {}\n", scan.warnings.join("; ")) }
}

fn pct(a: u64, b: u64) -> f64 {
    if b == 0 { 0.0 } else { a as f64 * 100.0 / b as f64 }
}

fn yes(b: bool) -> &'static str {
    if b { "có" } else { "không" }
}

/// Nhà phát hành của mục khởi động / dịch vụ.
fn maker(x: &Item) -> String {
    match () {
        _ if !x.host.is_empty() => format!("không rõ (chạy qua {} của Windows)", x.host),
        _ if x.network && x.publisher.is_empty() => "chưa đọc (tệp nằm trên mạng)".into(),
        _ => or_dash(&x.publisher).into(),
    }
}

fn or_dash(s: &str) -> &str {
    if s.is_empty() { "–" } else { s }
}

fn dur(secs: u64) -> String {
    let (d, h, m) = (secs / 86400, secs / 3600 % 24, secs / 60 % 60);
    if d > 0 { format!("{d} ngày {h} giờ") } else if h > 0 { format!("{h} giờ {m} phút") } else { format!("{m} phút") }
}

/// Lịch sử bật / tắt, đổi kiểu khởi động của app (`changes`, mới nhất trước), kèm trạng thái lúc này theo lần quét.
fn changes_text(changes: &[crate::core::changes::Change], scan: &ScanResult) -> String {
    const MAX: usize = 50;
    let vi = |s: &str| if s == "on" { "bật".into() } else if s == "off" { "tắt".into() } else { s.to_owned() };
    let mut rows = Vec::new();
    for c in changes {
        for s in &c.steps {
            let (what, name, now) = if s.kind == "svc" {
                let it = scan.services.iter().find(|x| scan::svc_base(x).eq_ignore_ascii_case(&s.key));
                ("dịch vụ", it.map_or_else(|| s.key.clone(), |x| format!("{} ({})", x.name, x.key1)), it.map(|x| x.start_type.clone()))
            } else {
                let it = scan.startup.iter().find(|x| x.id == s.key);
                let name = it.map_or_else(|| s.key.rsplit('|').next().unwrap_or_default().to_owned(), |x| x.name.clone());
                ("khởi động", name, it.map(|x| vi(if x.on { "on" } else { "off" })))
            };
            rows.push(format!("{} · {what} · {} · {} → {} · {}", time_text(c.at), ellipsis(&name, 120), vi(&s.before), vi(&s.after), now.unwrap_or_else(|| "không còn mục này".into())));
        }
    }
    if rows.is_empty() {
        return "App chưa bật / tắt mục khởi động hay đổi kiểu khởi động của dịch vụ nào (hoặc người dùng đã xoá lịch sử). Thay đổi làm bằng chương trình khác không có ở đây.".into();
    }
    let mut s = format!("{} thay đổi do app này làm, mới nhất trước. Thay đổi làm bằng chương trình khác không có ở đây. Cột: lúc · loại · tên · trước → sau · bây giờ\n", rows.len());
    for r in rows.iter().take(MAX) {
        s.push_str(r);
        s.push('\n');
    }
    if rows.len() > MAX {
        let _ = writeln!(s, "… còn {} thay đổi cũ hơn.", rows.len() - MAX);
    }
    s
}

fn time_text(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|t| t.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string())
        .unwrap_or_else(|| "?".into())
}

fn kind_vi(kind: &str) -> &'static str {
    match kind {
        "windows" => "tiến trình Windows",
        "app" => "ứng dụng có cửa sổ",
        _ => "tiến trình nền",
    }
}

fn reach_vi(r: &str) -> &'static str {
    match r {
        "all" => "mọi mạng",
        "network" => "một mạng",
        _ => "chỉ máy này",
    }
}

fn source_matches(source: &str, kind: &str) -> bool {
    match source {
        "registry" => matches!(kind, "Run" | "RegMove"),
        "folder" => kind == "Folder",
        "task" => kind == "Task",
        "service" => kind == "Service",
        "store" => kind == "Packaged",
        _ => true,
    }
}

fn hardware() -> String {
    let i = super::metrics::system_info();
    let mut s = String::new();
    let _ = writeln!(s, "Máy: {} · {}", i.hostname, i.os);
    if !i.smbios.system.is_empty() {
        let _ = writeln!(s, "Model: {}", i.smbios.system);
    }
    if !i.smbios.bios.is_empty() {
        let _ = writeln!(s, "BIOS: {}", i.smbios.bios);
    }
    if i.os_installed_ms > 0 {
        let _ = writeln!(s, "Cài Windows: {}", time_text(i.os_installed_ms));
    }
    let _ = writeln!(s, "CPU: {} · {} nhân / {} luồng · {} MHz", i.cpu_name, i.cores, i.logical, i.base_mhz);
    let _ = writeln!(s, "RAM: {}{}", sz(i.mem_total), if i.smbios.mem_slots > 0 { format!(" · {} / {} khe dùng", i.smbios.mem_modules.len(), i.smbios.mem_slots) } else { String::new() });
    for m in &i.smbios.mem_modules {
        let _ = writeln!(s, "  {} {} {} {} {} MT/s {}", m.slot, sz(m.size), m.kind, m.form, m.speed, m.maker);
    }
    if !i.smbios.board.is_empty() {
        let _ = writeln!(s, "Bo mạch: {}", i.smbios.board);
    }
    for g in super::gpu::adapter_info() {
        let _ = writeln!(s, "GPU: {} · VRAM {}", g.name, sz(g.ded_total));
    }
    for d in &i.disks {
        let kind = match d.ssd {
            Some(true) => "SSD",
            Some(false) => "HDD",
            None => "không rõ SSD hay HDD",
        };
        let _ = writeln!(s, "Ổ vật lý {}: {} · {} · {kind}", d.id, if d.model.is_empty() { &d.name } else { &d.model }, sz(d.size));
    }
    if i.boot_ms > 0 {
        let _ = writeln!(s, "Khởi động lúc: {}", time_text(i.boot_ms));
    }
    s
}

fn drives() -> String {
    let mut s = String::new();
    for d in du::drives() {
        if d.ready {
            let _ = writeln!(s, "{} {} ({}, {}): trống {} / {} ({:.0}% đã dùng)", d.letter, d.label, d.kind, d.fs, sz(d.free), sz(d.total), 100.0 - pct(d.free, d.total));
        } else {
            let _ = writeln!(s, "{} ({}): chưa sẵn sàng", d.letter, d.kind);
        }
    }
    s
}

/// Đường dẫn do model chọn: chỉ nhận ổ đĩa của máy này (kể cả ổ mạng người dùng đã gắn). Đường dẫn \\máy\… thì không: mở nó là
/// Windows đăng nhập vào máy đó bằng tài khoản của người dùng.
fn local_dir(path: &str) -> Result<String, String> {
    let dir = du::normalize_abs(path).ok_or("Cần đường dẫn đầy đủ, vd. C:\\Users\\A\\Downloads.")?;
    if dir.starts_with(r"\\") {
        return Err("Công cụ này không mở đường dẫn mạng (\\\\máy\\…). Hãy bảo người dùng tự chọn thư mục đó ở trang Ổ cứng.".into());
    }
    Ok(dir)
}

/// Ổ mạng đã gắn mà máy kia đang tắt: lần đọc đầu treo hàng chục giây. Thử trên luồng riêng và đợi tối đa `limit`; luồng bị treo
/// không dừng được nên mỗi lúc chỉ có một.
fn answers(dir: &str, limit: Duration, stop: &AtomicBool, read: impl FnOnce(&str) + Send + 'static) -> Result<(), String> {
    static WAITING: AtomicBool = AtomicBool::new(false);
    let silent = || format!("{dir}: ổ mạng này không trả lời, có thể máy chủ đang tắt. Đừng thử lại ngay, hãy báo người dùng.");
    if WAITING.swap(true, Ordering::SeqCst) {
        return Err(silent());
    }
    let (done, wait) = std::sync::mpsc::channel();
    let path = dir.to_owned();
    std::thread::spawn(move || {
        caught(|| read(&path));
        WAITING.store(false, Ordering::SeqCst);
        let _ = done.send(());
    });
    let t0 = Instant::now();
    while t0.elapsed() < limit && !stop.load(Ordering::SeqCst) {
        if wait.recv_timeout(Duration::from_millis(50)).is_ok() {
            return Ok(());
        }
    }
    Err(silent())
}

/// Như `local_dir`, và ổ mạng phải trả lời trong 5 giây.
fn ready_dir(path: &str, stop: &AtomicBool) -> Result<String, String> {
    let dir = local_dir(path)?;
    if !super::util::on_local_drive(&dir) {
        answers(&dir, Duration::from_secs(5), stop, |dir| drop(std::fs::read_dir(dir).map(|mut entries| entries.next().is_some())))?;
    }
    Ok(dir)
}

fn folder_files(path: &str, limit: usize, stop: &AtomicBool) -> Result<String, String> {
    let dir = ready_dir(path, stop)?;
    let f = du::list_files(&dir, limit)?;
    let mut s = format!("{dir}: {} tệp nằm trực tiếp, lớn nhất:\n", f.total);
    for it in &f.items {
        let _ = writeln!(s, "{} · {} · sửa {}", it.name, sz(it.size), time_text(it.mtime));
    }
    Ok(s)
}

/// Thời gian tối đa cho `scan_folder`; quá hạn thì trả số liệu đã đếm được (ghi rõ là tối thiểu).
const SCAN_BUDGET: Duration = Duration::from_secs(12);

/// Mỗi tệp một dòng: chiếm trên đĩa · kích thước (khi khác hẳn) · sửa · đường dẫn.
fn big_lines(files: &[du::BigOut]) -> String {
    let mut s = String::new();
    for f in files {
        // nén, thưa, hoặc chỉ có một phần trên máy
        let size = if f.size.abs_diff(f.alloc) > f.size / 10 { format!(" · kích thước {}", sz(f.size)) } else { String::new() };
        let _ = writeln!(s, "{}{size} · {} · {}{}", sz(f.alloc), time_text(f.mtime), f.path, if f.locked { " [Windows giữ, app không xoá]" } else { "" });
    }
    s
}

/// Tệp chiếm nhiều chỗ nhất trong lần quét `scan` của trang Ổ cứng. Không tự quét: tool này chạy hộ agent qua pipe, mà app có thể đang
/// có quyền Admin (xem `agent_pipe::LOCAL_ONLY`).
fn largest_files(scan: &du::Scan, path: Option<&str>, limit: usize) -> Result<String, String> {
    let dir = path.map(|p| du::normalize_abs(p).ok_or("Cần đường dẫn đầy đủ, vd. C:\\Users\\A\\Downloads.")).transpose()?;
    if let Some(d) = dir.as_deref().filter(|d| !scan.covers(d)) {
        return Ok(format!("{d} không nằm trong lần quét hiện có ({}). Dùng scan_folder để quét thư mục đó ngay.", scan.root));
    }
    let du::BiggestOut { mut files, over } = scan.biggest(usize::MAX);
    if let Some(d) = &dir {
        let inside = format!("{}\\", d.trim_end_matches('\\').to_lowercase());
        files.retain(|f| f.path.to_lowercase().starts_with(&inside));
    }
    let note = if files.len() < limit && over > 0 {
        format!("Lần quét chỉ nhớ những tệp chiếm hơn {}, tệp nhỏ hơn không kể ở đây: scan_folder từng thư mục con cho biết thêm.\n", sz(over))
    } else {
        String::new()
    };
    files.truncate(limit);
    let p = scan.progress();
    let state = if !p.done { ", đang quét nên có thể còn thiếu" } else if p.cancelled { ", đã dừng giữa chừng nên có thể còn thiếu" } else { "" };
    let place = dir.map(|d| format!(" trong {d}")).unwrap_or_default();
    Ok(format!("Tệp chiếm nhiều chỗ nhất{place} (lần quét {} ở trang Ổ cứng{state}):\n{}{note}", scan.root, if files.is_empty() { "không có tệp nào\n".into() } else { big_lines(&files) }))
}

/// Quét MỘT thư mục ngay lúc được gọi (dùng lại bộ quét của trang Ổ cứng: ≤ 6 luồng, một lần gọi mỗi thư mục, không đi
/// theo junction/symlink, không mở tệp), trả cây thư mục con lớn nhất `depth` tầng. Chỉ đọc tên / cỡ / ngày sửa.
/// Cây quét bị bỏ ngay sau khi trả lời (không giữ RAM).
fn scan_folder(path: &str, depth: usize, limit: usize, stop: &AtomicBool) -> Result<String, String> {
    let dir = ready_dir(path, stop)?;
    let t0 = Instant::now();
    let scan = du::Scan::start(0, &dir)?;
    while !scan.is_done() && t0.elapsed() < SCAN_BUDGET && !stop.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(40));
    }
    let done = scan.is_done();
    if !done {
        scan.cancel();
    }
    let root = scan.children(0, "size", true, limit).ok_or("Không đọc được kết quả quét.")?;
    let p = scan.progress();
    let mut s = format!(
        "{}: {}{} · {} tệp · {} thư mục · quét {:.1} s{}\n",
        root.path,
        if done { "" } else { "≥ " },
        sz(root.node.size),
        fmt_n(root.node.files),
        fmt_n(u64::from(root.node.dirs)),
        t0.elapsed().as_secs_f64(),
        if done { String::new() } else { format!(" · CHƯA XONG sau {} s, số liệu là tối thiểu – quét thư mục con lớn nhất để xem tiếp", SCAN_BUDGET.as_secs()) },
    );
    if p.errors > 0 {
        let _ = writeln!(s, "{} thư mục không có quyền đọc (bỏ qua)", fmt_n(p.errors));
    }
    s.push_str("Cột: thư mục · dung lượng · số tệp · sửa gần nhất. Thụt lề = thư mục con.\n");
    fn walk(scan: &du::Scan, out: &du::ChildrenOut, level: usize, depth: usize, limit: usize, s: &mut String) {
        let pad = "  ".repeat(level);
        if out.node.own_files > 0 && level > 0 {
            let _ = writeln!(s, "{pad}(tệp nằm trực tiếp) · {} · {} tệp", sz(out.node.own_size), fmt_n(u64::from(out.node.own_files)));
        }
        for c in &out.children {
            let flags = [
                (c.denied, " · không có quyền"),
                (c.link, " · liên kết (không theo)"),
                (c.cloud, " · đồng bộ đám mây (xoá ở đây là xoá cả bản trên mạng)"),
                (c.online, " · chỉ có trên mạng, không đo"),
            ];
            let flags: String = flags.iter().filter(|f| f.0).map(|f| f.1).collect();
            let _ = writeln!(s, "{pad}{} · {} · {} tệp · {}{flags}", c.name, sz(c.size), fmt_n(c.files), du::ym((c.mtime / 1000).clamp(0, i64::from(u32::MAX)) as u32));
            if level + 1 < depth && c.kids > 0 && c.size > 0 {
                if let Some(sub) = scan.children(c.id, "size", true, limit.min(8)) {
                    walk(scan, &sub, level + 1, depth, limit, s);
                }
            }
        }
        if out.more > 0 {
            let _ = writeln!(s, "{pad}… và {} thư mục nhỏ hơn", fmt_n(u64::from(out.more)));
        }
    }
    if root.node.own_files > 0 {
        let _ = writeln!(s, "(tệp nằm trực tiếp) · {} · {} tệp", sz(root.node.own_size), fmt_n(u64::from(root.node.own_files)));
    }
    walk(&scan, &root, 0, depth, limit, &mut s);
    let big = scan.biggest(10).files;
    if !big.is_empty() {
        let _ = write!(s, "Tệp chiếm nhiều chỗ nhất trong mọi thư mục con:\n{}", big_lines(&big));
    }
    Ok(s)
}

fn fmt_n(n: u64) -> String {
    let d = n.to_string();
    let mut out = String::new();
    for (i, ch) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_tools_refuse_network_paths() {
        for p in [r"\\server\share", "//server/share", r"\\?\C:\Windows", r"\\?\UNC\server\share", r"\\.\C:\"] {
            assert!(folder_files(p, 5, &AtomicBool::new(false)).is_err_and(|e| e.contains("mạng")), "{p}");
            assert!(scan_folder(p, 1, 5, &AtomicBool::new(false)).is_err_and(|e| e.contains("mạng")), "{p}");
        }
        assert_eq!(local_dir("C:/Users/").unwrap(), r"C:\Users");
    }

    #[test]
    fn every_tool_has_a_schema_and_label() {
        let t = Toolbox::new(None);
        for d in t.tools() {
            let name = d["name"].as_str().unwrap();
            assert!(d["inputSchema"]["type"] == "object", "{name}");
            assert_ne!(label(name), "dữ liệu máy", "{name}");
        }
    }

    /// Mẫu của monitor còn mới thì dùng luôn (không đo, không ngủ 0,5 s); cũ thì tự đo.
    #[test]
    fn a_fresh_sample_from_the_app_is_reused() {
        struct App(std::sync::Mutex<Arc<Live>>);
        impl AppData for App {
            fn history(&self, _: u32) -> Option<String> {
                None
            }
            fn disk_summary(&self, _: Option<&str>) -> Option<String> {
                None
            }
            fn app_info(&self) -> String {
                String::new()
            }
            fn live(&self) -> Option<Arc<Live>> {
                Some(self.0.lock().unwrap().clone())
            }
        }
        use crate::core::{live::fake, procs::test_proc};
        let procs = || vec![test_proc(999_996, 0, 10), test_proc(1_000_000, 999_996, 20)];
        let app = App(std::sync::Mutex::new(Arc::new(fake(procs(), Instant::now()))));
        let mut t = Toolbox::new(Some(&app));
        let s = t.run("system_overview", &json!({})).unwrap();
        assert!(s.starts_with("CPU 42%"), "{s}");
        assert!(t.run("process_tree", &json!({ "pid": 999_996 })).unwrap().contains("p1000000.exe"));
        assert!(t.run("list_processes", &json!({ "sort": "memory" })).unwrap().contains("p1000000.exe 1000000 (cha 999996)"));
        assert!(t.own.is_none(), "không tạo bộ lấy mẫu riêng");
        // monitor ngừng đo (cửa sổ ẩn): mẫu 5 giây trước không được dùng
        let Some(old) = Instant::now().checked_sub(Duration::from_secs(5)) else { return };
        *app.0.lock().unwrap() = Arc::new(fake(procs(), old));
        t.live = None;
        assert!(t.run("process_report", &json!({ "pid": 1_000_000 })).is_err());
        assert!(t.own.is_some());
    }

    #[test]
    fn recent_changes_name_the_item_and_its_state_now() {
        use crate::core::changes::{Change, Step};
        let step = |kind: &str, key: &str, before: &str, after: &str| Step { kind: kind.into(), key: key.into(), before: before.into(), after: after.into() };
        let scan = ScanResult {
            startup: vec![Item { id: "Run:hkcu\\run|discord".into(), kind: "Run".into(), name: "Discord".into(), on: false, ..Item::default() }],
            services: vec![Item { kind: "Svc".into(), key1: "cbdhsvc_1a2b".into(), name: "Clipboard".into(), per_user: true, start_type: "auto".into(), ..Item::default() }],
            ..ScanResult::default()
        };
        assert!(changes_text(&[], &scan).starts_with("App chưa"));
        let s = changes_text(
            &[Change { id: 2, at: 0, steps: vec![step("item", "Run:hkcu\\run|discord", "on", "off"), step("svc", "cbdhsvc", "delayed", "demand")] }, Change { id: 1, at: 0, steps: vec![step("item", "Run:hkcu\\run|gone", "off", "on")] }],
            &scan,
        );
        assert!(s.starts_with("3 thay đổi"), "{s}");
        assert!(s.contains("khởi động · Discord · bật → tắt · tắt"), "{s}");
        assert!(s.contains("dịch vụ · Clipboard (cbdhsvc_1a2b) · delayed → demand · auto"), "{s}");
        assert!(s.contains("khởi động · gone · tắt → bật · không còn mục này"), "{s}");
    }

    /// AppData giả: ghi lại số phút tool metrics_history hỏi.
    struct Rec(std::cell::Cell<u32>);
    impl AppData for Rec {
        fn history(&self, minutes: u32) -> Option<String> {
            self.0.set(minutes);
            Some("ok".into())
        }
        fn disk_summary(&self, _: Option<&str>) -> Option<String> {
            None
        }
        fn app_info(&self) -> String {
            String::new()
        }
    }

    #[test]
    fn metrics_history_accepts_up_to_six_hours() {
        let rec = Rec(std::cell::Cell::new(0));
        let mut t = Toolbox::new(Some(&rec));
        for (args, want) in [(json!({ "minutes": 500 }), 360), (json!({ "minutes": 360 }), 360), (json!({ "minutes": 0 }), 1), (json!({}), 10)] {
            assert_eq!(t.run("metrics_history", &args).unwrap(), "ok");
            assert_eq!(rec.0.get(), want, "{args}");
        }
        let schema = t.tools().into_iter().find(|d| d["name"] == "metrics_history").unwrap();
        assert_eq!(schema["inputSchema"]["properties"]["minutes"]["maximum"], 360);
        assert!(Toolbox::new(None).run("metrics_history", &json!({ "minutes": 5 })).is_err());
    }

    /// Một công cụ sập chỉ làm hỏng câu tra cứu đó: cùng bộ công cụ vẫn trả lời câu sau.
    #[test]
    fn a_tool_that_crashes_answers_with_an_error() {
        struct Broken;
        impl AppData for Broken {
            fn history(&self, _: u32) -> Option<String> {
                panic!("thử sập trong công cụ")
            }
            fn disk_summary(&self, _: Option<&str>) -> Option<String> {
                None
            }
            fn app_info(&self) -> String {
                "app giả".into()
            }
        }
        let mut t = Toolbox::new(Some(&Broken));
        assert!(t.run("metrics_history", &json!({})).is_err_and(|e| e.contains("lỗi bên trong")));
        assert!(t.run("app_info", &json!({})).is_ok());
    }

    /// Giá trị sai không được âm thầm hiểu thành cái khác (cổng 65616 từng thành cổng 80).
    #[test]
    fn wrong_arguments_are_refused_with_the_right_values() {
        let mut t = Toolbox::new(None);
        for port in [json!(0), json!(65_616), json!("http"), json!(-1)] {
            assert!(t.run("ports", &json!({ "port": port })).is_err_and(|e| e.contains("1 tới 65535")), "{port}");
        }
        assert!(t.run("list_processes", &json!({ "sort": "ram" })).is_err_and(|e| e.contains("cpu, memory, disk, gpu")));
        assert!(t.run("startup_items", &json!({ "source": "winlogon" })).is_err_and(|e| e.contains("registry")));
        assert!(t.run("services", &json!({ "start_type": "manual" })).is_err_and(|e| e.contains("demand")));
        assert!(t.run("installed_apps", &json!({ "sort": 1 })).is_err_and(|e| e.contains("last_used")));
        let any = json!({ "a": " CPU ", "b": "", "c": null });
        assert!(["a", "b", "c", "d"].iter().all(|k| arg_choice(&any, k, &PROC_SORTS) == Ok("cpu")));
    }

    #[test]
    fn long_lists_come_in_pages_and_long_text_ends_at_a_line() {
        let items: Vec<Item> = (0..300).map(|i| Item { id: i.to_string(), name: format!("Dịch vụ {i:03}"), ..Default::default() }).collect();
        let mut list: Vec<&Item> = items.iter().rev().collect();
        by_name(&mut list);
        let row = |x: &Item| format!("{} · {}", x.name, "ộ".repeat(60));
        let (mut offset, mut seen, mut pages) = (0, Vec::new(), 0);
        while offset < list.len() {
            let out = page("Đầu\n".into(), &list, offset, usize::MAX, row);
            assert!(out.chars().count() <= MAX_OUT, "{}", out.chars().count());
            assert_eq!(cap(out.clone()), out, "không bị cắt thêm");
            seen.extend(out.lines().filter(|l| l.starts_with("Dịch vụ")).map(|l| l[.."Dịch vụ 000".len()].to_owned()));
            offset = out.rsplit_once("offset=").map_or(list.len(), |(_, n)| n.trim_end_matches(['.', '\n']).parse().unwrap());
            pages += 1;
        }
        assert!(pages > 2);
        assert_eq!(seen, items.iter().map(|x| x.name.clone()).collect::<Vec<_>>());
        assert!(page(String::new(), &list, 0, 5, row).contains("mục 1–5 trên tổng 300"));
        assert!(page(String::new(), &list, 300, 5, row).contains("Hết danh sách"));

        let long = "một dòng tiếng Việt\n".repeat(1000);
        let out = cap(long);
        assert!(out.lines().rev().skip(1).all(|l| l == "một dòng tiếng Việt") && out.contains("đã cắt bớt 700 dòng cuối"), "{}", &out[out.len() - 80..]);
        assert!(cap(format!("đầu\n{}", "x".repeat(MAX_OUT * 2))).chars().count() > MAX_OUT);
    }

    /// Hỏi một cổng: thấy cả chương trình chỉ gắn UDP. Không hỏi UDP thì nói rõ là chưa xem.
    #[test]
    fn machine_a_udp_port_is_found_without_asking_for_udp() {
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = sock.local_addr().unwrap().port();
        let mut t = Toolbox::new(None);
        let out = t.run("ports", &json!({ "port": port })).unwrap();
        assert!(out.contains(&format!("{port} udp")) && out.contains(&std::process::id().to_string()), "{out}");
        assert!(t.run("ports", &json!({})).unwrap().contains("chưa xem"));
    }

    /// Tắt "Gửi dòng lệnh": chỉ còn đường dẫn exe, và nói rõ vì sao.
    #[test]
    fn command_lines_are_left_out_when_the_user_says_so() {
        let mut t = Toolbox::new(None);
        t.command_lines = false;
        t.scan = Some((Instant::now(), ScanResult {
            startup: vec![Item { name: "Zalo".into(), kind: "Run".into(), command: r#""C:\Z\Zalo.exe" --profile rieng"#.into(), file_path: r"C:\Z\Zalo.exe".into(), on: true, ..Default::default() }],
            services: vec![Item { name: "Adb".into(), key1: "adb".into(), kind: "Svc".into(), command: r"C:\Z\adb.exe --cong rieng".into(), file_path: r"C:\Z\adb.exe".into(), ..Default::default() }],
            warnings: vec!["không đọc được Task Scheduler".into()],
            ..Default::default()
        }));
        for (name, args, path) in [("startup_items", json!({}), r"C:\Z\Zalo.exe"), ("service_details", json!({ "name": "adb" }), r"C:\Z\adb.exe")] {
            let out = t.run(name, &args).unwrap();
            assert!(out.contains(path) && !out.contains("rieng") && out.contains("người dùng đã tắt"), "{out}");
            assert!(out.contains("danh sách có thể thiếu: không đọc được Task Scheduler"), "{out}");
        }
        assert!(t.run("service_details", &json!({ "name": "khong-co" })).unwrap_err().contains("Task Scheduler"));
        t.command_lines = true;
        assert!(t.run("startup_items", &json!({})).unwrap().contains("--profile rieng"));
    }

    /// Ổ mạng không trả lời: báo lại sau thời hạn, và không mở thêm luồng treo thứ hai. Bấm Dừng thì thôi đợi ngay.
    #[test]
    fn a_silent_network_drive_does_not_hold_the_assistant() {
        let stop = AtomicBool::new(false);
        let (go, held) = std::sync::mpsc::channel::<()>();
        let t0 = Instant::now();
        assert!(answers("Q:\\", Duration::from_millis(200), &stop, move |_| held.recv().unwrap_or_default()).unwrap_err().contains("không trả lời"));
        assert!(answers("Q:\\", Duration::from_secs(60), &stop, |_| panic!("đang có luồng treo")).is_err());
        go.send(()).unwrap();
        while answers("Q:\\", Duration::from_secs(5), &stop, |_| {}).is_err() {
            assert!(t0.elapsed() < Duration::from_secs(5));
        }
        stop.store(true, Ordering::SeqCst);
        assert!(answers("Q:\\", Duration::from_secs(60), &stop, |_| std::thread::sleep(Duration::from_millis(300))).is_err());
        assert!(t0.elapsed() < Duration::from_secs(5));
    }

    #[test]
    /// Quét thử ~/.cache của máy này như trợ lý (in cây thư mục).
    #[ignore] // chạy tay: cargo test --release --lib scan_folder_user_cache -- --ignored --nocapture
    fn scan_folder_user_cache() {
        let home = std::env::var("USERPROFILE").unwrap();
        let out = Toolbox::new(None).run("scan_folder", &json!({ "path": format!("{home}/.cache"), "depth": 2 })).unwrap();
        println!("{out}");
    }

    /// Tệp lớn nhất lấy từ lần quét đang có; thư mục ngoài lần quét thì chỉ đường sang scan_folder chứ không tự đọc đĩa.
    #[test]
    fn largest_files_come_from_the_open_scan_only() {
        struct App(Option<Arc<du::Scan>>);
        impl AppData for App {
            fn history(&self, _: u32) -> Option<String> {
                None
            }
            fn disk_summary(&self, _: Option<&str>) -> Option<String> {
                None
            }
            fn disk_scan(&self) -> Option<Arc<du::Scan>> {
                self.0.clone()
            }
            fn app_info(&self) -> String {
                String::new()
            }
        }
        let dir = std::env::temp_dir().join(format!("fomeg-big-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        for (name, kb) in [("top.bin", 40), ("a/x.bin", 90), ("a/b/y.bin", 20)] {
            std::fs::write(dir.join(name), vec![1u8; kb << 10]).unwrap();
        }
        let root = std::fs::canonicalize(&dir).unwrap().to_string_lossy().trim_start_matches(r"\\?\").to_owned();
        let scan = du::Scan::start(1, &root).unwrap();
        while !scan.is_done() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let app = App(Some(scan));
        let mut t = Toolbox::new(Some(&app));
        let mut ask = |args: Value| t.run("largest_files", &args).unwrap();
        let names = |s: &str| s.lines().filter_map(|l| l.rsplit_once('\\')).map(|x| x.1.to_owned()).filter(|n| n.ends_with(".bin")).collect::<Vec<_>>();
        assert_eq!(names(&ask(json!({}))), ["x.bin", "top.bin", "y.bin"]);
        assert_eq!(names(&ask(json!({ "limit": 1 }))), ["x.bin"]);
        let inside = ask(json!({ "path": format!("{}/A", root.replace('\\', "/")) }));
        assert_eq!(names(&inside), ["x.bin", "y.bin"], "{inside}");
        assert!(!inside.contains("chỉ nhớ"), "{inside}");
        let outside = ask(json!({ "path": format!("{root}2") }));
        assert!(outside.contains("không nằm trong lần quét") && names(&outside).is_empty(), "{outside}");
        assert!(Toolbox::new(Some(&App(None))).run("largest_files", &json!({})).unwrap().contains("chưa có lần quét"));
        // quét ngay một thư mục cũng kể tệp lớn nhất trong mọi thư mục con
        assert_eq!(names(&Toolbox::new(None).run("scan_folder", &json!({ "path": root })).unwrap()), ["x.bin", "top.bin", "y.bin"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Dừng trong lúc quét một thư mục lớn (đọc tên tệp của ổ hệ thống): tool trả lời ngay, không đợi hết 12 giây.
    #[test]
    fn machine_stop_ends_a_folder_scan() {
        let mut t = Toolbox::new(None);
        let stop = t.stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            stop.store(true, Ordering::SeqCst);
        });
        let t0 = Instant::now();
        let windows = std::env::var("SystemRoot").unwrap();
        assert!(t.run("scan_folder", &json!({ "path": windows, "depth": 1 })).is_ok());
        assert!(t0.elapsed() < Duration::from_secs(2), "{:?}", t0.elapsed());
    }

    /// Chạy thật mọi tool trên máy này (chỉ đọc) và in kết quả.
    #[test]
    fn machine_real_tools_run() {
        let mut t = Toolbox::new(None);
        let me = std::process::id();
        for (name, args) in [
            ("system_overview", json!({})),
            ("hardware", json!({})),
            ("list_processes", json!({ "sort": "memory", "limit": 5 })),
            ("list_processes", json!({ "group": true, "limit": 5 })),
            ("process_report", json!({ "pid": me })),
            ("process_tree", json!({ "pid": me })),
            ("startup_items", json!({ "enabled_only": true })),
            ("services", json!({ "running_only": true, "limit": 5 })),
            ("recent_changes", json!({})),
            ("service_details", json!({ "name": "eventlog" })),
            ("ports", json!({})),
            ("drives", json!({})),
            ("disk_usage", json!({})),
            ("scan_folder", json!({ "path": env!("CARGO_MANIFEST_DIR"), "depth": 2 })),
            ("folder_files", json!({ "path": env!("CARGO_MANIFEST_DIR") })),
            ("largest_files", json!({ "limit": 5 })),
            ("cleanup_report", json!({})),
            ("installed_apps", json!({ "limit": 5 })),
            ("app_folders", json!({ "name": "a" })),
            ("leftovers", json!({})),
            ("environment_variables", json!({})),
            ("app_info", json!({})),
        ] {
            let t0 = Instant::now();
            let out = t.run(name, &args).unwrap_or_else(|e| panic!("{name}: {e}"));
            println!("== {name} ({} ms, {} ký tự)\n{}", t0.elapsed().as_millis(), out.chars().count(), out.lines().take(6).collect::<Vec<_>>().join("\n"));
            assert!(out.chars().count() <= MAX_OUT + 80 || UNCAPPED.contains(&name));
        }
        assert!(t.run("nope", &json!({})).is_err());
        assert!(t.run("process_report", &json!({})).is_err());
    }
}
