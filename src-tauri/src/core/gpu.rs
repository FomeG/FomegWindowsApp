// Lấy thông tin GPU từ DXGI và đo tải từng engine, VRAM qua PDH.
use crate::core::metrics::{log_counters, PDH_RETRY};
use crate::core::util::from_wide_buf;
use serde::Serialize;
use std::collections::HashMap;
use std::mem::{size_of, take};
use std::slice;
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT,
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY,
    PDH_MORE_DATA,
};

const ENGINE_NAMES: [&str; 4] = ["3D", "Copy", "Video Decode", "Video Encode"];
const ENGINE_TYPES: [&[u8]; 4] = [b"3D", b"Copy", b"VideoDecode", b"VideoEncode"];
// Cờ định dạng trong pdh.h; windows 0.62 chưa có hai hằng này.
const PDH_FMT_NOSCALE: u32 = 0x1000;
const PDH_FMT_NOCAP100: u32 = 0x8000;
const UTIL_FORMAT: PDH_FMT = PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_FMT_NOCAP100);
const BYTE_FORMAT: PDH_FMT = PDH_FMT(PDH_FMT_LARGE.0 | PDH_FMT_NOSCALE | PDH_FMT_NOCAP100);
/// Hỏi DXGI "danh sách GPU còn đúng không" thưa thế này (cài lại driver, bật / tắt card, gắn GPU ngoài).
const RECHECK: Duration = Duration::from_secs(10);
/// Chưa có GPU nào: liệt kê lại thưa thế này dù DXGI nói không có gì đổi.
const RELIST_EMPTY: Duration = Duration::from_secs(60);

#[derive(Serialize, Clone)]
pub struct Engine {
    pub name: String,
    pub util: f32,
}

#[derive(Serialize, Clone)]
pub struct GpuMetrics {
    pub id: String,
    pub name: String,
    pub util: f32,
    pub engines: Vec<Engine>,
    pub ded_used: u64,
    pub ded_total: u64,
    pub shared_used: u64,
    pub shared_total: u64,
}

#[derive(Serialize, Clone)]
pub struct GpuInfo {
    pub id: String,
    pub name: String,
    pub ded_total: u64,
    pub shared_total: u64,
}

/// Mã Windows đặt cho GPU: đổi mỗi khi thiết bị khởi động lại, kể cả lúc cài driver mà không khởi động lại máy.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Luid {
    high: u32,
    low: u32,
}

/// Nhận ra một card qua các lần liệt kê: hãng, mẫu, bản của nhà sản xuất, thứ tự trong số các card giống hệt nhau.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Card {
    vendor: u32,
    device: u32,
    subsys: u32,
    twin: u32,
}

/// Các card đã thấy từ lúc mở app; `id` của GPU = vị trí ở đây, nên card đổi LUID (hoặc rút ra rồi cắm lại) vẫn giữ id, lịch
/// sử và lựa chọn của nó, và system_info cùng các bộ lấy mẫu nói về cùng một card.
static CARDS: Mutex<Vec<Card>> = Mutex::new(Vec::new());

fn card_id(cards: &mut Vec<Card>, card: Card) -> usize {
    cards.iter().position(|known| *known == card).unwrap_or_else(|| {
        cards.push(card);
        cards.len() - 1
    })
}

struct EngineTotal {
    group: usize,
    util: f64,
}

struct Adapter {
    luid: Luid,
    info: GpuInfo,
    groups: Vec<Engine>,
    engines: HashMap<u32, EngineTotal>,
    ded_used: u64,
    shared_used: u64,
}

impl Adapter {
    fn new(luid: Luid, info: GpuInfo) -> Self {
        Self {
            luid,
            info,
            groups: ENGINE_NAMES
                .iter()
                .map(|name| Engine {
                    name: (*name).into(),
                    util: 0.0,
                })
                .collect(),
            engines: HashMap::new(),
            ded_used: 0,
            shared_used: 0,
        }
    }

    fn reset(&mut self) {
        for engine in self.engines.values_mut() {
            engine.util = 0.0;
        }
        for group in &mut self.groups {
            group.util = 0.0;
        }
        self.ded_used = 0;
        self.shared_used = 0;
    }

    fn add_engine(&mut self, index: u32, raw_type: &[u16], util: f64) {
        if util <= 0.0 {
            return;
        }
        let engine = self.engines.entry(index).or_insert_with(|| {
            let group = ENGINE_TYPES
                .iter()
                .position(|name| eq_ascii(raw_type, name))
                .or_else(|| {
                    self.groups[ENGINE_NAMES.len()..]
                        .iter()
                        .position(|kind| kind.name.encode_utf16().eq(raw_type.iter().copied()))
                        .map(|index| index + ENGINE_NAMES.len())
                })
                .unwrap_or_else(|| {
                    let index = self.groups.len();
                    self.groups.push(Engine {
                        name: String::from_utf16_lossy(raw_type),
                        util: 0.0,
                    });
                    index
                });
            EngineTotal { group, util: 0.0 }
        });
        engine.util += util;
    }

    fn metrics(&mut self) -> GpuMetrics {
        // Mỗi nhóm hiển thị mức tải cao nhất của một engine trong nhóm.
        let mut util = 0.0_f32;
        for total in self.engines.values() {
            let value = percent(total.util);
            let group = &mut self.groups[total.group];
            group.util = group.util.max(value);
            util = util.max(value);
        }
        GpuMetrics {
            id: self.info.id.clone(),
            name: self.info.name.clone(),
            util,
            engines: self.groups.clone(),
            ded_used: self.ded_used,
            ded_total: self.info.ded_total,
            shared_used: self.shared_used,
            shared_total: self.info.shared_total,
        }
    }
}

struct PdhQuery {
    handle: PDH_HQUERY,
    engine: PDH_HCOUNTER,
    dedicated: PDH_HCOUNTER,
    shared: PDH_HCOUNTER,
}

// Các handle thuộc riêng một truy vấn PDH, có thể chuyển luồng. Mỗi lần lấy mẫu
// cần mượn độc quyền sampler; không có bản sao handle dùng song song.
unsafe impl Send for PdhQuery {}

impl PdhQuery {
    /// Mở truy vấn và lấy mốc đầu; lỗi = mã PDH.
    fn open() -> Result<Self, u32> {
        let mut handle = PDH_HQUERY::default();
        // Nguồn NULL chọn bộ đếm của máy hiện tại; PDH điền handle vào biến cục bộ.
        let status = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut handle) };
        if status != 0 {
            return Err(status);
        }
        // từ đây truy vấn được đóng khi rời hàm, kể cả lúc lỗi
        let mut query = Self { handle, engine: PDH_HCOUNTER::default(), dedicated: PDH_HCOUNTER::default(), shared: PDH_HCOUNTER::default() };
        query.engine = add_counter(handle, w!(r"\GPU Engine(*)\Utilization Percentage"))?;
        query.dedicated = add_counter(handle, w!(r"\GPU Adapter Memory(*)\Dedicated Usage")).unwrap_or_default();
        query.shared = add_counter(handle, w!(r"\GPU Adapter Memory(*)\Shared Usage")).unwrap_or_default();
        query.collect();
        Ok(query)
    }

    /// Mã PDH của lần thu (0 = được).
    fn collect(&self) -> u32 {
        // Handle còn hiệu lực và chỉ được dùng tuần tự.
        unsafe { PdhCollectQueryData(self.handle) }
    }
}

impl Drop for PdhQuery {
    fn drop(&mut self) {
        // Đóng truy vấn cũng giải phóng mọi bộ đếm của nó.
        unsafe { PdhCloseQuery(self.handle) };
    }
}

fn add_counter(handle: PDH_HQUERY, path: PCWSTR) -> Result<PDH_HCOUNTER, u32> {
    let mut counter = PDH_HCOUNTER::default();
    // Đường dẫn UTF-16 có ký tự kết thúc; vòng đời bộ đếm theo truy vấn.
    match unsafe { PdhAddEnglishCounterW(handle, path, 0, &mut counter) } {
        0 => Ok(counter),
        status => Err(status),
    }
}

type EngineInstances = HashMap<(u32, Luid, u32), f64>;

pub struct GpuSampler {
    /// giữ lại để hỏi DXGI danh sách còn đúng không (rẻ hơn liệt kê lại)
    factory: Option<IDXGIFactory1>,
    checked: Instant,
    listed: Instant,
    query: Option<PdhQuery>,
    /// lần mở `query` gần nhất; None = chưa mở lần nào (chưa có GPU)
    opened: Option<Instant>,
    /// nhịp đo gần nhất có số liệu tải GPU không
    counting: bool,
    adapters: Vec<Adapter>,
    /// LUID có trong bộ đếm nhưng không phải GPU ta hiện: card phần mềm, hoặc DXGI cũng không biết
    ignored: Vec<Luid>,
    /// LUID lạ của nhịp đo gần nhất: danh sách GPU có thể đã cũ
    unknown: Vec<Luid>,
    buffer: Vec<u64>,
    process_engines: EngineInstances,
}

impl GpuSampler {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let now = Instant::now();
        let mut this = Self {
            factory: None,
            checked: now,
            listed: now,
            query: None,
            opened: None,
            counting: false,
            adapters: Vec::new(),
            ignored: Vec::new(),
            unknown: Vec::new(),
            buffer: Vec::new(),
            process_engines: HashMap::new(),
        };
        this.list();
        this.open();
        this
    }

    pub fn info(&self) -> Vec<GpuInfo> {
        self.adapters
            .iter()
            .map(|adapter| adapter.info.clone())
            .collect()
    }

    /// Nhịp đo gần nhất đọc được tải GPU. false = các số 0 % vừa trả về chỉ là "không biết" (bộ đếm của Windows hỏng / bị tắt).
    pub fn counting(&self) -> bool {
        self.counting || self.adapters.is_empty()
    }

    /// Liệt kê lại GPU. Card còn nguyên LUID giữ các engine đã biết.
    fn list(&mut self) {
        self.listed = Instant::now();
        self.factory = new_factory();
        let Some(factory) = &self.factory else { return }; // giữ danh sách cũ, lần hỏi sau thử lại
        let (found, software) = enumerate_adapters(factory);
        let mut old = take(&mut self.adapters);
        self.adapters = found
            .into_iter()
            .map(|(luid, info)| match old.iter().position(|a| a.luid == luid && a.info.id == info.id) {
                Some(at) => Adapter { info, ..old.swap_remove(at) },
                None => Adapter::new(luid, info),
            })
            .collect();
        for luid in software.into_iter().chain(take(&mut self.unknown)) {
            if !self.ignored.contains(&luid) {
                self.ignored.push(luid);
            }
        }
    }

    fn open(&mut self) {
        if self.adapters.is_empty() {
            return;
        }
        self.opened = Some(Instant::now());
        self.query = None; // đóng cái cũ trước
        match PdhQuery::open() {
            Ok(query) => self.query = Some(query),
            Err(status) => log_gpu(status),
        }
    }

    /// Danh sách GPU / bộ đếm có thể đã cũ thì lấy lại. true = vừa mở lại bộ đếm, nhịp này chưa có gì để tính.
    fn refresh(&mut self) -> bool {
        if self.checked.elapsed() >= RECHECK {
            self.checked = Instant::now();
            let current = self.factory.as_ref().is_some_and(|f| unsafe { f.IsCurrent() }.as_bool());
            if !current || !self.unknown.is_empty() || (self.adapters.is_empty() && self.listed.elapsed() >= RELIST_EMPTY) {
                self.list();
            }
        }
        if !self.adapters.is_empty() && self.query.is_none() && self.opened.is_none_or(|t| t.elapsed() >= PDH_RETRY) {
            self.open();
            return true;
        }
        false
    }

    /// Trả về chỉ số GPU theo thứ tự ID và mức tải engine cao nhất theo PID.
    pub fn sample(&mut self) -> (Vec<GpuMetrics>, HashMap<u32, f32>) {
        let mut processes = HashMap::new();
        let opened = self.refresh();
        self.counting = false;
        self.unknown.clear();
        self.process_engines.clear();
        for adapter in &mut self.adapters {
            adapter.reset();
        }
        if let Some(query) = self.query.as_ref().filter(|_| !opened) {
            let status = query.collect();
            if status == 0 {
                let engines = counter_array(&mut self.buffer, query.engine, UTIL_FORMAT);
                // cửa sổ nào cũng có dòng của nó ở đây: không có dòng nào = Windows không đếm
                self.counting = !engines.items.is_empty();
                collect_engines(
                    engines,
                    &mut self.adapters,
                    &mut self.process_engines,
                    &mut self.unknown,
                );
                self.unknown.retain(|luid| !self.ignored.contains(luid));
                collect_memory(
                    counter_array(&mut self.buffer, query.dedicated, BYTE_FORMAT),
                    &mut self.adapters,
                    |adapter| &mut adapter.ded_used,
                );
                collect_memory(
                    counter_array(&mut self.buffer, query.shared, BYTE_FORMAT),
                    &mut self.adapters,
                    |adapter| &mut adapter.shared_used,
                );
                for (&(pid, _, _), &util) in &self.process_engines {
                    let process = processes.entry(pid).or_insert(0.0_f32);
                    *process = process.max(percent(util));
                }
            } else {
                self.query = None; // mở lại sau PDH_RETRY
            }
            if !self.counting {
                log_gpu(status);
            }
        }
        (
            self.adapters.iter_mut().map(Adapter::metrics).collect(),
            processes,
        )
    }
}

fn log_gpu(status: u32) {
    static LOGGED: Once = Once::new();
    log_counters(&LOGGED, "GPU", status);
}

/// Liệt kê thông tin GPU từ DXGI mà không khởi tạo truy vấn PDH.
pub fn adapter_info() -> Vec<GpuInfo> {
    new_factory()
        .map(|factory| enumerate_adapters(&factory).0)
        .unwrap_or_default()
        .into_iter()
        .map(|(_, info)| info)
        .collect()
}

fn new_factory() -> Option<IDXGIFactory1> {
    // DXGI trả về giao diện sở hữu, được giải phóng khi không còn ai giữ.
    unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }.ok()
}

/// (GPU theo thứ tự id, LUID của các card phần mềm bị bỏ qua).
fn enumerate_adapters(factory: &IDXGIFactory1) -> (Vec<(Luid, GpuInfo)>, Vec<Luid>) {
    let mut adapters: Vec<(usize, Luid, GpuInfo)> = Vec::new();
    let mut software = Vec::new();
    let mut seen: Vec<Card> = Vec::new();
    let mut cards = CARDS.lock().unwrap_or_else(|e| e.into_inner());
    for index in 0..u32::MAX {
        // Chỉ số vượt danh sách khiến DXGI trả lỗi và kết thúc liệt kê.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        // Giao diện adapter vẫn còn hiệu lực trong lần đọc mô tả.
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        let luid = Luid {
            high: desc.AdapterLuid.HighPart as u32,
            low: desc.AdapterLuid.LowPart,
        };
        let name = from_wide_buf(&desc.Description);
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0
            || name.eq_ignore_ascii_case("Microsoft Basic Render Driver")
        {
            software.push(luid);
            continue;
        }
        let mut card = Card { vendor: desc.VendorId, device: desc.DeviceId, subsys: desc.SubSysId, twin: 0 };
        while seen.contains(&card) {
            card.twin += 1;
        }
        seen.push(card);
        let id = card_id(&mut cards, card);
        let info = GpuInfo {
            id: id.to_string(),
            name,
            ded_total: desc.DedicatedVideoMemory as u64,
            shared_total: desc.SharedSystemMemory as u64,
        };
        adapters.push((id, luid, info));
    }
    // DXGI xếp card đang nối màn hình chính lên đầu, cắm màn hình là đổi: xếp theo id để danh sách đứng yên
    adapters.sort_by_key(|a| a.0);
    (adapters.into_iter().map(|(_, luid, info)| (luid, info)).collect(), software)
}

#[derive(Default)]
struct CounterArray<'a> {
    items: &'a [PDH_FMT_COUNTERVALUE_ITEM_W],
    names: &'a [u16],
}

impl CounterArray<'_> {
    fn name(&self, item: &PDH_FMT_COUNTERVALUE_ITEM_W) -> Option<&[u16]> {
        let offset = item
            .szName
            .0
            .addr()
            .checked_sub(self.names.as_ptr().addr())?;
        if !offset.is_multiple_of(size_of::<u16>()) {
            return None;
        }
        let name = self.names.get(offset / size_of::<u16>()..)?;
        Some(&name[..name.iter().position(|&ch| ch == 0)?])
    }
}

fn counter_array(
    buffer: &mut Vec<u64>,
    counter: PDH_HCOUNTER,
    format: PDH_FMT,
) -> CounterArray<'_> {
    if counter.is_invalid() {
        return CounterArray::default();
    }
    const ITEM_SIZE: usize = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    for _ in 0..3 {
        let capacity = buffer.len() * size_of::<u64>();
        let mut bytes = capacity as u32;
        let mut count = 0;
        let ptr = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        // Vec<u64> có đủ căn chỉnh; khi chưa có vùng nhớ, PDH chỉ trả kích thước cần.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                format,
                &mut bytes,
                &mut count,
                (capacity != 0).then_some(ptr),
            )
        };
        if status == 0 {
            let rows = count as usize;
            let Some(item_bytes) = rows.checked_mul(ITEM_SIZE) else {
                break;
            };
            let used = bytes as usize;
            if capacity == 0 || used > capacity || item_bytes > used {
                break;
            }
            // PDH đã điền mảng item rồi các tên UTF-16 trong cùng vùng nhớ.
            // Cả hai lát cắt chỉ đọc và không sống lâu hơn vùng nhớ.
            return unsafe {
                CounterArray {
                    items: slice::from_raw_parts(ptr, rows),
                    names: slice::from_raw_parts(
                        ptr.add(rows).cast::<u16>(),
                        (used - item_bytes) / size_of::<u16>(),
                    ),
                }
            };
        }
        if status != PDH_MORE_DATA {
            break;
        }
        if capacity != 0 {
            // Khi bộ đệm chật, kích thước chỉ đáng tin sau lần hỏi với bytes = 0.
            bytes = 0;
            // Không truyền vùng nhớ, chỉ lấy kích thước cần cho dữ liệu hiện tại.
            if unsafe {
                PdhGetFormattedCounterArrayW(counter, format, &mut bytes, &mut count, None)
            } != PDH_MORE_DATA
            {
                break;
            }
        }
        let required = bytes as usize;
        if required <= capacity {
            break;
        }
        let words = (required + required / 4)
            .min(u32::MAX as usize - 7)
            .div_ceil(size_of::<u64>());
        if buffer.try_reserve(words - buffer.len()).is_err() {
            break;
        }
        buffer.resize(words, 0);
    }
    CounterArray::default()
}

fn valid(item: &PDH_FMT_COUNTERVALUE_ITEM_W) -> bool {
    matches!(
        item.FmtValue.CStatus,
        PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
    )
}

fn collect_engines(
    array: CounterArray<'_>,
    adapters: &mut [Adapter],
    process_engines: &mut EngineInstances,
    unknown: &mut Vec<Luid>,
) {
    for item in array.items.iter().filter(|item| valid(item)) {
        let Some((pid, luid, index, kind)) = array.name(item).and_then(parse_engine) else {
            continue;
        };
        let Some(adapter) = adapters.iter_mut().find(|adapter| adapter.luid == luid) else {
            if !unknown.contains(&luid) {
                unknown.push(luid);
            }
            continue;
        };
        // Mảng này được đọc với UTIL_FORMAT nên union chứa doubleValue.
        let util = unsafe { item.FmtValue.Anonymous.doubleValue };
        if util.is_finite() && util >= 0.0 {
            adapter.add_engine(index, kind, util);
            *process_engines.entry((pid, luid, index)).or_default() += util;
        }
    }
}

fn collect_memory(
    array: CounterArray<'_>,
    adapters: &mut [Adapter],
    field: impl Fn(&mut Adapter) -> &mut u64,
) {
    for item in array.items.iter().filter(|item| valid(item)) {
        let Some(luid) = array.name(item).and_then(parse_memory) else {
            continue;
        };
        if let Some(adapter) = adapters.iter_mut().find(|adapter| adapter.luid == luid) {
            // Mảng này được đọc với BYTE_FORMAT nên union chứa largeValue.
            let bytes = unsafe { item.FmtValue.Anonymous.largeValue }.max(0) as u64;
            let used = field(adapter);
            *used = used.saturating_add(bytes);
        }
    }
}

fn percent(util: f64) -> f32 {
    util.clamp(0.0, 100.0) as f32
}

fn eq_ascii(wide: &[u16], ascii: &[u8]) -> bool {
    wide.len() == ascii.len() && wide.iter().zip(ascii).all(|(&w, &a)| w == u16::from(a))
}

fn number(wide: &[u16], radix: u32) -> Option<u32> {
    if wide.is_empty() {
        return None;
    }
    wide.iter().try_fold(0_u32, |number, &ch| {
        let digit = char::from_u32(u32::from(ch))?.to_digit(radix)?;
        number.checked_mul(radix)?.checked_add(digit)
    })
}

fn hex(wide: &[u16]) -> Option<u32> {
    match wide {
        [48, 120 | 88, digits @ ..] => number(digits, 16),
        _ => None,
    }
}

fn parse_adapter<'a>(tokens: &mut impl Iterator<Item = &'a [u16]>) -> Option<Luid> {
    if !eq_ascii(tokens.next()?, b"luid") {
        return None;
    }
    let high = hex(tokens.next()?)?;
    let low = hex(tokens.next()?)?;
    if !eq_ascii(tokens.next()?, b"phys") {
        return None;
    }
    number(tokens.next()?, 10)?;
    Some(Luid { high, low })
}

fn parse_engine(name: &[u16]) -> Option<(u32, Luid, u32, &[u16])> {
    // splitn giữ nguyên phần tên loại engine, kể cả dấu gạch dưới.
    let mut tokens = name.splitn(11, |&ch| ch == u16::from(b'_'));
    if !eq_ascii(tokens.next()?, b"pid") {
        return None;
    }
    let pid = number(tokens.next()?, 10)?;
    let luid = parse_adapter(&mut tokens)?;
    if !eq_ascii(tokens.next()?, b"eng") {
        return None;
    }
    let index = number(tokens.next()?, 10)?;
    if !eq_ascii(tokens.next()?, b"engtype") {
        return None;
    }
    let kind = tokens.next()?;
    (!kind.is_empty()).then_some((pid, luid, index, kind))
}

fn parse_memory(name: &[u16]) -> Option<Luid> {
    let mut tokens = name.split(|&ch| ch == u16::from(b'_'));
    let luid = parse_adapter(&mut tokens)?;
    tokens.next().is_none().then_some(luid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_keeps_its_id_when_it_comes_back() {
        let card = |device, twin| Card { vendor: 0x10DE, device, subsys: 1, twin };
        let mut cards = Vec::new();
        let ids = |list: &[Card], cards: &mut Vec<Card>| list.iter().map(|c| card_id(cards, *c)).collect::<Vec<_>>();
        assert_eq!(ids(&[card(1, 0), card(2, 0)], &mut cards), [0, 1]);
        // cài lại driver: cùng card, thứ tự khác
        assert_eq!(ids(&[card(2, 0), card(1, 0)], &mut cards), [1, 0]);
        // card 1 bị tắt, card mới được gắn: không lấy số của card 1
        assert_eq!(ids(&[card(2, 0), card(3, 0)], &mut cards), [1, 2]);
        assert_eq!(ids(&[card(1, 0), card(2, 0)], &mut cards), [0, 1]);
        // hai card giống hệt nhau vẫn có hai số
        assert_eq!(ids(&[card(4, 0), card(4, 1)], &mut cards), [3, 4]);
    }

    #[test]
    fn machine_gpu_list_is_read_again_and_keeps_ids() {
        let mut gpu = GpuSampler::new();
        let before: Vec<(String, String)> = gpu.info().into_iter().map(|i| (i.id, i.name)).collect();
        std::thread::sleep(Duration::from_millis(300));
        gpu.sample();
        println!("GPU {before:?} | có bộ đếm: {} | LUID lạ: {} | bỏ qua: {}", gpu.counting(), gpu.unknown.len(), gpu.ignored.len());
        let start = Instant::now();
        for _ in 0..1_000 {
            let _ = unsafe { gpu.factory.as_ref().unwrap().IsCurrent() };
        }
        println!("IsCurrent x1000: {:?}", start.elapsed());
        // như sau khi cài lại driver: mọi LUID đã biết đều sai
        for adapter in &mut gpu.adapters {
            adapter.luid.high ^= 0x5555;
        }
        gpu.sample();
        assert!(before.is_empty() || !gpu.unknown.is_empty() || !gpu.counting());
        gpu.checked = Instant::now() - RECHECK;
        let start = Instant::now();
        let (now, _) = gpu.sample();
        println!("liệt kê lại trong nhịp đo: {:?}", start.elapsed());
        assert_eq!(now.into_iter().map(|g| (g.id, g.name)).collect::<Vec<_>>(), before);
        assert!(gpu.unknown.is_empty());
    }

    #[test]
    fn machine_adapter_info_matches_sampler() {
        let start = Instant::now();
        let info = adapter_info();
        println!("Liệt kê {} GPU qua DXGI: {:?}", info.len(), start.elapsed());

        let start = Instant::now();
        let sampler = GpuSampler::new();
        println!("Khởi tạo bộ lấy mẫu GPU: {:?}", start.elapsed());

        let sampled_info = sampler.info();
        assert_eq!(info.len(), sampled_info.len());
        for (adapter, sampled) in info.iter().zip(&sampled_info) {
            assert_eq!(adapter.id, sampled.id);
            assert_eq!(adapter.name, sampled.name);
            assert_eq!(adapter.ded_total, sampled.ded_total);
            assert_eq!(adapter.shared_total, sampled.shared_total);
        }
    }
}
