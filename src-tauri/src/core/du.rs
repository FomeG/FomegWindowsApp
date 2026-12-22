// Phân tích dung lượng ổ đĩa / thư mục (kiểu TreeSize), tối ưu cho tốc độ và RAM:
//
// - Liệt kê mỗi thư mục bằng GetFileInformationByHandleEx(FileFullDirectoryInfo) với bộ đệm 64 KB:
//   một lần gọi trả về hàng trăm mục kèm kích thước, dung lượng trên đĩa, thuộc tính, thời gian
//   -> không mở từng tệp, không gọi GetFileAttributes/metadata riêng.
// - Nhiều luồng (≤ 6 – điểm nhanh nhất khi đo) lấy việc từ một ngăn xếp chung (LIFO
//   -> hàng đợi nhỏ). Mỗi thư mục chỉ khoá cây MỘT lần để ghi kết quả và cộng dồn lên các thư mục cha,
//   nên giao diện đọc được cây đang lớn dần bất cứ lúc nào (hiện ngay trong lúc quét).
// - Chỉ lưu THƯ MỤC trong RAM (nút 56 byte, xem phần "cây"); tệp của một thư mục chỉ được liệt kê khi người
//   dùng mở mục "[N tệp]" (list_files), nên quét cả ổ hàng trăm nghìn tệp vẫn nhẹ.
// - Không đi theo junction / symlink (không đếm trùng, không lặp vô hạn) – giống TreeSize. Thư mục đám mây (OneDrive, Dropbox…)
//   cũng mang thuộc tính "reparse" nhưng nội dung nằm ngay tại đó: phân biệt bằng thẻ (`is_cloud`), đếm như thư mục thường;
//   tệp chỉ có trên mạng tính bằng chỗ nó thật sự chiếm trên đĩa.
// - Đường dẫn dạng \\?\ để đọc được thư mục sâu > 260 ký tự.
// - Quét GỐC một ổ NTFS khi có quyền Admin: đọc thẳng MFT (du/mft.rs) – nhanh hơn nhiều lần, ra cùng loại cây;
//   không dùng được thì tự quay về cách liệt kê ở trên.

mod mft;

use super::crash::caught;
use super::util::lock;
use std::ffi::c_void;
use crate::tr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, sa: *const c_void, disp: u32, flags: u32, tmpl: *mut c_void) -> *mut c_void;
    fn GetFileInformationByHandleEx(h: *mut c_void, class: i32, buf: *mut c_void, size: u32) -> i32;
    fn CloseHandle(h: *mut c_void) -> i32;
    fn GetLastError() -> u32;
    fn SetThreadErrorMode(mode: u32, old: *mut u32) -> i32;
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetVolumeInformationW(root: *const u16, name: *mut u16, name_len: u32, serial: *mut u32, max_comp: *mut u32, flags: *mut u32, fs: *mut u16, fs_len: u32) -> i32;
    fn GetDiskFreeSpaceExW(root: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> i32;
}

const FILE_LIST_DIRECTORY: u32 = 0x1;
const SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;
const OPEN_EXISTING: u32 = 3;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
const FILE_FULL_DIRECTORY_INFO: i32 = 14;
const FILE_STANDARD_INFO: i32 = 1;
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const ERROR_NO_MORE_FILES: u32 = 18;
const ATTR_DIRECTORY: u32 = 0x10;
const ATTR_REPARSE: u32 = 0x400;
/// Mục chỉ có trên mạng: mở nó là Windows tải về (chỉ có nghĩa này trong kết quả liệt kê thư mục).
const ATTR_RECALL_ON_OPEN: u32 = 0x4_0000;
/// Dữ liệu của tệp chưa nằm (hết) trên máy.
const ATTR_RECALL_ON_DATA: u32 = 0x40_0000;
const SEM_FAILCRITICALERRORS: u32 = 0x1;
const NONE: u32 = u32::MAX;
pub(crate) const BUF_U64: usize = 64 * 1024 / 8;
const MAX_WORKERS: usize = 6;

/// Mã lỗi Win32 -> thông báo tiếng Việt (dùng chung util::win_err).
fn err_text(e: u32) -> String {
    super::util::win_err(&windows::core::Error::from(windows::core::HRESULT::from_win32(e)))
}

/// FILETIME (100 ns từ 1601) -> ms Unix.
fn ft_ms(ft: i64) -> i64 {
    if ft <= 0 { 0 } else { ft / 10_000 - 11_644_473_600_000 }
}

/// Đường dẫn người dùng -> dạng \\?\ (UTF-16, không có NUL cuối).
pub(crate) fn long_path(p: &str) -> Vec<u16> {
    let p = p.replace('/', "\\");
    let s = if p.starts_with(r"\\?\") {
        p
    } else if let Some(unc) = p.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{unc}")
    } else {
        format!(r"\\?\{p}")
    };
    s.encode_utf16().collect()
}

fn join_w(base: &[u16], name: &[u16]) -> Vec<u16> {
    let mut v = Vec::with_capacity(base.len() + 1 + name.len() + 1);
    v.extend_from_slice(base);
    if v.last() != Some(&(b'\\' as u16)) {
        v.push(b'\\' as u16);
    }
    v.extend_from_slice(name);
    v
}

/// Thẻ reparse của Cloud Files API (IO_REPARSE_TAG_CLOUD, CLOUD_1 … CLOUD_F): OneDrive, Dropbox, iCloud…
fn is_cloud(tag: u32) -> bool {
    tag & !0xF000 == 0x9000_001A
}

/// Tệp mà dữ liệu (gần như) chỉ có trên mạng: có cờ của Windows, hoặc là tệp đám mây chiếm ít chỗ hơn hẳn kích thước.
fn online_only(size: u64, alloc: u64, attrs: u32, tag: u32) -> bool {
    attrs & ATTR_RECALL_ON_DATA != 0 || (is_cloud(tag) && size > 4096 && alloc < size / 2)
}

/// Kích thước cộng vào cây: tệp chỉ có trên mạng tính bằng chỗ nó chiếm, nếu không tổng của ổ có thể lớn hơn cả ổ.
fn counted(size: u64, alloc: u64, attrs: u32, tag: u32) -> u64 {
    if online_only(size, alloc, attrs, tag) { size.min(alloc) } else { size }
}

/// Trong lúc còn giữ: luồng này thấy đúng thẻ và cờ của tệp đám mây (Windows che chúng với chương trình thường). Hàm có từ
/// Windows 10 1709; không có thì liệt kê như cũ.
struct Placeholders(Option<i8>);

type ModeFn = unsafe extern "system" fn(i8) -> i8;

impl Placeholders {
    const EXPOSE: i8 = 2;

    fn set() -> Option<ModeFn> {
        use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
        static F: std::sync::OnceLock<Option<ModeFn>> = std::sync::OnceLock::new();
        *F.get_or_init(|| unsafe {
            let ntdll = GetModuleHandleW(windows::core::w!("ntdll.dll")).ok()?;
            let f = GetProcAddress(ntdll, windows::core::s!("RtlSetThreadPlaceholderCompatibilityMode"))?;
            Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, ModeFn>(f))
        })
    }

    fn show() -> Self {
        // số âm = lỗi, không đổi gì
        Placeholders(Self::set().map(|f| unsafe { f(Self::EXPOSE) }).filter(|&old| old >= 0))
    }
}

impl Drop for Placeholders {
    fn drop(&mut self) {
        if let (Some(old), Some(f)) = (self.0, Self::set()) {
            unsafe { f(old) };
        }
    }
}

pub(crate) struct Entry<'a> {
    pub name: &'a [u16],
    pub size: u64,
    pub alloc: u64,
    pub attrs: u32,
    /// thẻ reparse, 0 = không có
    pub tag: u32,
    /// lần sửa cuối, ms Unix
    pub mtime: i64,
    /// lúc được tạo trên ổ này, ms Unix
    pub ctime: i64,
}

impl Entry<'_> {
    /// Lần sau cùng giữa lúc tạo và lúc sửa: tệp vừa giải nén mang ngày sửa cũ của gói nén.
    pub fn touched(&self) -> i64 {
        self.mtime.max(self.ctime)
    }
    fn counted(&self) -> u64 {
        counted(self.size, self.alloc, self.attrs, self.tag)
    }
    /// Ghi tệp này (nằm trong thư mục `dir`) vào danh sách tệp lớn nhất nếu đủ lớn.
    fn note_big(&self, dir: u32, big: &mut Big) {
        if big.wants(self.alloc) {
            big.push(BigFile { dir, name: String::from_utf16_lossy(self.name).into(), size: self.counted(), alloc: self.alloc, mtime: secs(self.mtime), links: Vec::new() });
        }
    }
    /// Cờ của nút cho thư mục này. Junction do bộ cài Windows tạo được liệt kê với thẻ 0: vẫn là liên kết.
    fn dir_flags(&self) -> u8 {
        let cloud = is_cloud(self.tag);
        if self.attrs & ATTR_REPARSE != 0 && !cloud {
            F_LINK
        } else {
            match (cloud, self.attrs & ATTR_RECALL_ON_OPEN != 0) {
                (true, true) => F_CLOUD | F_ONLINE,
                (true, false) => F_CLOUD,
                _ => 0,
            }
        }
    }
}

/// Liệt kê một thư mục (đường dẫn kết thúc bằng NUL). Err(mã lỗi Win32) nếu không mở được.
pub(crate) fn list_dir(path_nul: &[u16], buf: &mut [u64], f: impl FnMut(&Entry)) -> Result<(), u32> {
    unsafe {
        let h = CreateFileW(path_nul.as_ptr(), FILE_LIST_DIRECTORY, SHARE_ALL, std::ptr::null(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, std::ptr::null_mut());
        if h as isize == -1 {
            return Err(GetLastError());
        }
        let result = list_handle(h, buf, f);
        CloseHandle(h);
        result
    }
}

/// Liệt kê thư mục đã mở sẵn (handle đồng bộ, có quyền FILE_LIST_DIRECTORY). Không đóng handle.
///
/// # Safety
/// `h` phải là handle thư mục hợp lệ, mở ở chế độ I/O đồng bộ.
pub(crate) unsafe fn list_handle(h: *mut c_void, buf: &mut [u64], mut f: impl FnMut(&Entry)) -> Result<(), u32> {
    unsafe {
        let bytes = buf.len() * 8;
        let base = buf.as_mut_ptr() as *mut u8;
        let mut result = Ok(());
        loop {
            if GetFileInformationByHandleEx(h, FILE_FULL_DIRECTORY_INFO, base as *mut c_void, bytes as u32) == 0 {
                let e = GetLastError();
                if e != ERROR_NO_MORE_FILES {
                    result = Err(e);
                }
                break;
            }
            let mut off = 0usize;
            loop {
                let p = base.add(off);
                let rd_u32 = |o: usize| (p.add(o) as *const u32).read_unaligned();
                let rd_i64 = |o: usize| (p.add(o) as *const i64).read_unaligned();
                let next = rd_u32(0) as usize;
                let name_len = rd_u32(60) as usize / 2;
                if off + 68 + name_len * 2 > bytes {
                    break; // dữ liệu hỏng: dừng an toàn
                }
                let name = std::slice::from_raw_parts(p.add(68) as *const u16, name_len);
                let dot = name == [b'.' as u16] || name == [b'.' as u16, b'.' as u16];
                if !dot {
                    let attrs = rd_u32(56);
                    f(&Entry {
                        name,
                        size: rd_i64(40).max(0) as u64,
                        alloc: rd_i64(48).max(0) as u64,
                        attrs,
                        // ô EaSize mang thẻ reparse khi mục có thuộc tính reparse
                        tag: if attrs & ATTR_REPARSE != 0 { rd_u32(64) } else { 0 },
                        mtime: ft_ms(rd_i64(24)),
                        ctime: ft_ms(rd_i64(8)),
                    });
                }
                if next == 0 {
                    break;
                }
                off += next;
                if off >= bytes {
                    break;
                }
            }
        }
        result
    }
}

// ---------------- cây ----------------
//
// Bố cục gọn cho cây hàng trăm nghìn thư mục (đo ổ C 595k thư mục: 129 MB với Vec<Dir>+Box<str>+Vec con
// -> ~40 MB với bố cục này):
// - nút 56 byte, con nối bằng first/next (không Vec con, không cấp phát riêng mỗi nút);
// - tên nằm chung trong các khối 256 KB (không malloc mỗi tên);
// - nút cấp theo khối cố định 16k -> không bao giờ realloc/chép cả cây trong lúc giữ khoá (không khựng);
// - số liệu "tệp trực tiếp" không lưu: = tổng của nút − tổng các con (luôn đúng vì mọi lần cộng đều lan lên cha).

const CHUNK: usize = 16 * 1024;
const NAME_BITS: u32 = 18;
const NAME_CHUNK: usize = 1 << NAME_BITS;
const F_DENIED: u8 = 1;
const F_LINK: u8 = 2;
const F_REMOVED: u8 = 4;
/// các tệp TRỰC TIẾP của thư mục đã được liệt kê và cộng vào cây (thư mục con có thể còn đang quét)
const F_LISTED: u8 = 8;
/// thư mục đám mây (OneDrive…)
const F_CLOUD: u8 = 16;
/// thư mục chỉ có trên mạng: không vào, vì liệt kê nó là bắt Windows tải về
const F_ONLINE: u8 = 32;
/// thư mục không được đi vào
const F_CLOSED: u8 = F_LINK | F_ONLINE;

#[derive(Clone, Copy)]
struct Dir {
    /// tổng đệ quy
    size: u64,
    alloc: u64,
    parent: u32,
    first: u32,
    next: u32,
    files: u32,
    dirs: u32,
    /// 1 (chưa liệt kê chính nó) + số thư mục con chưa xong; 0 = số liệu đã cuối cùng
    left: u32,
    /// giây Unix
    mtime: u32,
    name_off: u32,
    name_len: u16,
    flags: u8,
}

// Tệp lớn nhất: không giữ tên mọi tệp, chỉ giữ số mục cố định nên bộ nhớ không tăng theo số tệp trên ổ. Xếp theo chỗ chiếm thật
// trên đĩa: tệp chỉ có trên mạng, tệp thưa (sparse) có thể ghi kích thước rất lớn mà gần như không chiếm chỗ.

/// Số tệp mỗi lần quét giữ lại: nhiều hơn số đưa ra giao diện (`BIG_SHOW`) để xoá bớt rồi vẫn còn đủ mà hiện.
const BIG_KEEP: usize = 500;
pub const BIG_SHOW: usize = 200;

#[derive(Clone)]
struct BigFile {
    /// nút của thư mục chứa tệp (trong lúc đọc MFT: số bản ghi của thư mục đó)
    dir: u32,
    name: Box<str>,
    size: u64,
    alloc: u64,
    /// giây Unix
    mtime: u32,
    /// (chỉ trong lúc đọc MFT) các tên khác của tệp: bản ghi thư mục cha, tên
    links: Vec<(u32, Box<str>)>,
}

/// Mọi tệp chiếm hơn `cut` byte đều có trong `v`. Nhờ vậy phần đầu danh sách luôn đúng: xoá bớt tệp thì danh sách ngắn đi, không bao
/// giờ thiếu một tệp lớn hơn những tệp đang hiện.
struct Big {
    v: Vec<BigFile>,
    cut: u64,
    keep: usize,
}

impl Default for Big {
    fn default() -> Self {
        Big::new(BIG_KEEP, 0)
    }
}

impl Big {
    fn new(keep: usize, cut: u64) -> Self {
        Big { v: Vec::new(), cut, keep }
    }
    fn wants(&self, alloc: u64) -> bool {
        alloc > self.cut
    }
    fn push(&mut self, f: BigFile) {
        if self.wants(f.alloc) {
            self.v.push(f);
            self.shrink();
        }
    }
    /// Gộp danh sách của một phần khác trong cùng lần quét.
    fn merge(&mut self, o: Big) {
        if o.v.is_empty() && o.cut <= self.cut {
            return;
        }
        self.v.extend(o.v);
        if o.cut > self.cut {
            self.cut = o.cut;
            self.v.retain(|f| f.alloc >= o.cut);
        }
        self.shrink();
    }
    /// Chỉ cắt khi đã dư gấp đôi, nên mỗi lần thêm vẫn rẻ.
    fn shrink(&mut self) {
        if self.v.len() >= self.keep * 2 {
            let (_, out, _) = self.v.select_nth_unstable_by_key(self.keep, |f| std::cmp::Reverse(f.alloc));
            self.cut = self.cut.max(out.alloc);
            self.v.truncate(self.keep);
        }
    }
}

#[derive(Default)]
struct Tree {
    big: Big,
    chunks: Vec<Vec<Dir>>,
    names: Vec<Vec<u8>>,
    len: u32,
    /// cây đọc từ MFT: mỗi tệp chỉ được tính một lần, ở thư mục của tên đầu tiên
    mft: bool,
    /// (chỉ cây đọc từ MFT) thư mục chứa tên khác của tệp đã tính ở nơi khác (hard link) -> phần không cộng vào thư mục này
    shared: std::collections::HashMap<u32, Shared>,
}

#[derive(Clone, Copy, Default)]
struct Shared {
    files: u32,
    size: u64,
    alloc: u64,
}

struct Own {
    size: u64,
    alloc: u64,
    files: u32,
    kids: u32,
}

impl Tree {
    fn get(&self, id: u32) -> &Dir {
        &self.chunks[id as usize / CHUNK][id as usize % CHUNK]
    }
    fn get_mut(&mut self, id: u32) -> &mut Dir {
        &mut self.chunks[id as usize / CHUNK][id as usize % CHUNK]
    }
    /// Nút còn nằm trong cây (chính nó và mọi tổ tiên chưa bị gỡ). Nhánh đã gỡ không còn trả số liệu cũ ra giao diện.
    fn valid(&self, id: u32) -> bool {
        id < self.len && !self.detached(id)
    }
    fn push_name(&mut self, s: &str) -> (u32, u16) {
        let b = &s.as_bytes()[..s.len().min(u16::MAX as usize)];
        if self.names.last().is_none_or(|c| c.len() + b.len() > NAME_CHUNK) {
            self.names.push(Vec::with_capacity(NAME_CHUNK.max(b.len())));
        }
        let ci = self.names.len() - 1;
        let c = &mut self.names[ci];
        let pos = c.len();
        c.extend_from_slice(b);
        (((ci as u32) << NAME_BITS) | pos as u32, b.len() as u16)
    }
    fn name(&self, id: u32) -> &str {
        let d = self.get(id);
        let ci = (d.name_off >> NAME_BITS) as usize;
        let pos = (d.name_off as usize) & (NAME_CHUNK - 1);
        std::str::from_utf8(&self.names[ci][pos..pos + d.name_len as usize]).unwrap_or("?")
    }
    fn add(&mut self, parent: u32, name: &str, mtime: u32, flags: u8) -> u32 {
        let (name_off, name_len) = self.push_name(name);
        if self.chunks.last().is_none_or(|c| c.len() == CHUNK) {
            self.chunks.push(Vec::with_capacity(CHUNK));
        }
        let id = self.len;
        self.len += 1;
        let next = if parent == NONE { NONE } else { self.get(parent).first };
        self.chunks.last_mut().unwrap().push(Dir {
            size: 0,
            alloc: 0,
            parent,
            first: NONE,
            next,
            files: 0,
            dirs: 0,
            left: u32::from(flags & F_CLOSED == 0),
            mtime,
            name_off,
            name_len,
            flags,
        });
        if parent != NONE {
            self.get_mut(parent).first = id;
        }
        id
    }
    fn kids(&self, id: u32) -> impl Iterator<Item = u32> + '_ {
        let mut cur = self.get(id).first;
        std::iter::from_fn(move || {
            (cur != NONE).then(|| {
                let c = cur;
                cur = self.get(c).next;
                c
            })
        })
    }
    fn own(&self, id: u32) -> Own {
        let d = self.get(id);
        let (mut s, mut a, mut f, mut k) = (0u64, 0u64, 0u32, 0u32);
        for c in self.kids(id) {
            let x = self.get(c);
            s += x.size;
            a += x.alloc;
            f += x.files;
            k += 1;
        }
        Own { size: d.size.saturating_sub(s), alloc: d.alloc.saturating_sub(a), files: d.files.saturating_sub(f), kids: k }
    }
    /// Có tổ tiên (hoặc chính nó) đã bị xoá khỏi cây không.
    fn detached(&self, mut id: u32) -> bool {
        while id != NONE {
            let d = self.get(id);
            if d.flags & F_REMOVED != 0 {
                return true;
            }
            id = d.parent;
        }
        false
    }
    /// Cộng (hoặc trừ, khi `sub`) vào thư mục và mọi thư mục cha.
    fn bubble(&mut self, mut id: u32, size: u64, alloc: u64, files: u32, dirs: u32, sub: bool) {
        while id != NONE {
            let d = self.get_mut(id);
            if sub {
                d.size = d.size.saturating_sub(size);
                d.alloc = d.alloc.saturating_sub(alloc);
                d.files = d.files.saturating_sub(files);
                d.dirs = d.dirs.saturating_sub(dirs);
            } else {
                d.size += size;
                d.alloc += alloc;
                d.files = d.files.saturating_add(files);
                d.dirs = d.dirs.saturating_add(dirs);
            }
            id = d.parent;
        }
    }
    /// Cộng một độ chênh CÓ DẤU vào thư mục và mọi thư mục cha.
    fn bubble_delta(&mut self, mut id: u32, size: i64, alloc: i64, files: i64, dirs: i64) {
        let cl = |v: u32, d: i64| (i64::from(v) + d).clamp(0, i64::from(u32::MAX)) as u32;
        while id != NONE {
            let d = self.get_mut(id);
            d.size = d.size.saturating_add_signed(size);
            d.alloc = d.alloc.saturating_add_signed(alloc);
            d.files = cl(d.files, files);
            d.dirs = cl(d.dirs, dirs);
            id = d.parent;
        }
    }
    /// Một phần việc của `id` xong: giảm `left`, lan lên cha khi về 0.
    fn finish(&mut self, mut id: u32) {
        while id != NONE {
            let d = self.get_mut(id);
            d.left = d.left.saturating_sub(1);
            if d.left > 0 {
                return;
            }
            id = d.parent;
        }
    }
    fn path(&self, mut id: u32) -> String {
        let mut parts = Vec::new();
        while id != NONE {
            parts.push(self.name(id));
            id = self.get(id).parent;
        }
        let mut s = String::new();
        for p in parts.iter().rev() {
            if !s.is_empty() && !s.ends_with('\\') {
                s.push('\\');
            }
            s.push_str(p);
        }
        s
    }
    fn within(&self, mut id: u32, root: u32) -> bool {
        while id != NONE && id != root {
            id = self.get(id).parent;
        }
        id == root
    }
    /// Thay các tệp lớn của nhánh `root` (chỉ tệp nằm ngay trong nó khi `direct`) bằng danh sách vừa đọc lại từ đĩa.
    fn renew_big(&mut self, root: u32, direct: bool, mut fresh: Big) {
        let (old, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.big.v).into_iter().partition(|f| if direct { f.dir == root } else { self.within(f.dir, root) });
        self.big.v = rest;
        // liệt kê thì thấy cả tên khác của những tệp đã tính ở thư mục khác: ở các thư mục đó chỉ giữ những tệp vốn đã có trong danh sách
        fresh.v.retain(|f| !self.shared.contains_key(&f.dir) || old.iter().any(|o| o.dir == f.dir && o.name == f.name));
        self.big.merge(fresh);
    }
    /// Tên của `id` và các thư mục cha khớp `comps` (tính từ cuối đường dẫn lên, không phân biệt hoa thường ASCII).
    fn ends_with(&self, mut id: u32, comps: &[&str]) -> bool {
        for c in comps {
            if id == NONE || id == 0 || !self.name(id).eq_ignore_ascii_case(c) {
                return false;
            }
            id = self.get(id).parent;
        }
        true
    }
    /// Đường dẫn -> id (gốc của cây là `root`).
    fn find(&self, root: &str, path: &str) -> Option<u32> {
        let norm = |p: &str| p.trim_matches('"').replace('/', "\\").trim_end_matches('\\').to_lowercase();
        let (root_n, path_n) = (norm(root), norm(path));
        let rest = path_n.strip_prefix(&root_n)?;
        if !rest.is_empty() && !rest.starts_with('\\') {
            return None; // "C:\Users2" không nằm trong "C:\Users"
        }
        let mut id = 0u32;
        for part in rest.split('\\').filter(|x| !x.is_empty()) {
            id = self.kids(id).find(|&c| self.get(c).flags & F_REMOVED == 0 && self.name(c).to_lowercase() == part)?;
        }
        Some(id)
    }
    fn unlink(&mut self, id: u32) {
        let parent = self.get(id).parent;
        let next = self.get(id).next;
        if parent == NONE {
            return;
        }
        if self.get(parent).first == id {
            self.get_mut(parent).first = next;
            return;
        }
        let mut cur = self.get(parent).first;
        while cur != NONE {
            let nx = self.get(cur).next;
            if nx == id {
                self.get_mut(cur).next = next;
                return;
            }
            cur = nx;
        }
    }
}

/// Ghép con của nút `m` (cây chính `t`) với con của nút `sn` (cây phụ `st`) theo tên:
/// (cặp còn tồn tại, nút phụ mới chưa có ở cây chính, nút chính đã biến mất).
fn match_kids(t: &Tree, st: &Tree, m: u32, sn: u32) -> (Vec<(u32, u32)>, Vec<u32>, Vec<u32>) {
    let mut by_name: std::collections::HashMap<&str, u32> = t.kids(m).map(|c| (t.name(c), c)).collect();
    let (mut matched, mut fresh) = (Vec::new(), Vec::new());
    for sc in st.kids(sn) {
        match by_name.remove(st.name(sc)) {
            Some(mc) => matched.push((mc, sc)),
            None => fresh.push(sc),
        }
    }
    (matched, fresh, by_name.into_values().collect())
}

/// Nhánh `id` của `st` có thư mục không đọc được không.
fn has_denied(st: &Tree, id: u32) -> bool {
    let mut stack = vec![id];
    while let Some(c) = stack.pop() {
        if st.get(c).flags & F_DENIED != 0 {
            return true;
        }
        stack.extend(st.kids(c));
    }
    false
}

fn secs(ms: i64) -> u32 {
    (ms / 1000).clamp(0, i64::from(u32::MAX)) as u32
}

struct Job {
    id: u32,
    path: Vec<u16>,
}

struct Queue {
    jobs: Vec<Job>,
    busy: usize,
}

/// Đọc thẳng bảng tệp của ổ (cần quyền Admin, NTFS) thay cho liệt kê từng thư mục.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mft {
    /// luôn liệt kê (để so sánh trong test)
    #[cfg_attr(not(test), allow(dead_code))]
    No,
    /// khi gốc là cả một ổ
    Drive,
    /// cả khi gốc là một thư mục: thư mục lớn
    Folder,
}

/// Tốc độ liệt kê khi Windows đã nhớ sẵn các thư mục (đo trên SSD). Lần đầu chậm hơn khoảng 4 lần.
const LIST_PER_S: u64 = 170_000;

/// Thư mục chứa mọi hồ sơ người dùng (`C:\Users`) hoặc hồ sơ của tài khoản này: gần như chắc chắn là lớn.
fn is_profiles(root: &str, profile: &str) -> bool {
    let norm = |p: &str| p.trim_matches('"').replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let (root, own) = (norm(root), norm(profile));
    own.len() > 3 && (root == own || parent_path(&own).is_some_and(|all| all.len() > 3 && root == all))
}

pub struct Scan {
    pub id: u64,
    pub root: String,
    tree: Mutex<Tree>,
    queue: Mutex<Queue>,
    wake: Condvar,
    /// ngừng quét: người dùng bấm Dừng, hoặc lần quét bị đóng / thay
    cancel: AtomicBool,
    /// đã đóng hoặc bị lần quét khác thay: không đo lại gì nữa (lần quét bị dừng giữa chừng thì vẫn đo lại được)
    closed: AtomicBool,
    /// tăng mỗi khi người dùng bấm Dừng: lần đo lại đang chạy thì thôi
    stops: AtomicU64,
    done: AtomicBool,
    started: Instant,
    elapsed_ms: AtomicU64,
    files: AtomicU64,
    dirs: AtomicU64,
    bytes: AtomicU64,
    errors: AtomicU64,
    /// khi nào được đọc thẳng bảng tệp
    mft: Mft,
    /// đọc MFT: số khối phải đọc / đã đọc (0 = không đọc MFT) -> thanh tiến độ thật của trang Ổ cứng
    mft_total: AtomicU64,
    mft_done: AtomicU64,
    /// bản sao của `Tree.big.cut` cho các luồng liệt kê: bỏ qua tệp nhỏ mà không cần khoá cây
    big_cut: AtomicU64,
}

/// Phần đã đọc của lần quét bằng MFT: None khi không đọc MFT (`total` = 0) hoặc đã xong.
fn read_fraction(total: u64, read: u64, done: bool) -> Option<f32> {
    (total > 0 && !done).then(|| (read as f32 / total as f32).min(1.0))
}


#[derive(Serialize, Clone)]
pub struct Progress {
    pub scan: u64,
    pub root: String,
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub errors: u64,
    pub elapsed_ms: u64,
    pub done: bool,
    pub cancelled: bool,
    /// phần đã đọc (0..1) khi quét cả ổ bằng MFT – biết trước tổng nên có thanh tiến độ; liệt kê thư mục thì không có
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fraction: Option<f32>,
}

#[derive(Serialize)]
pub struct NodeOut {
    pub id: u32,
    pub name: String,
    pub size: u64,
    pub alloc: u64,
    pub files: u64,
    pub dirs: u32,
    pub own_files: u32,
    pub own_size: u64,
    pub own_alloc: u64,
    pub mtime: i64,
    /// số liệu đã cuối cùng (thư mục và mọi thư mục con đã quét xong)
    pub done: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub denied: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub link: bool,
    /// gốc của một thư mục đám mây (OneDrive…): các thư mục con không nhắc lại
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cloud: bool,
    /// thư mục chỉ có trên mạng, không đo
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub online: bool,
    /// tệp nằm ở đây nhưng đã tính ở thư mục khác (hard link; chỉ khi quét cả ổ), không có trong `own_*`
    #[serde(skip_serializing_if = "is_zero")]
    pub shared_files: u32,
    #[serde(skip_serializing_if = "is_zero")]
    pub shared_size: u64,
    /// số thư mục con trực tiếp
    pub kids: u32,
}

fn is_zero<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// Sự kiện `du` sau khi đo lại ở nền: các đường dẫn có thể đã đổi (danh sách tệp mà giao diện đang giữ của chúng đã cũ).
#[derive(Serialize, Clone)]
pub struct Changed {
    #[serde(flatten)]
    pub progress: Progress,
    pub changed: Vec<String>,
}

#[derive(Serialize)]
pub struct ChildrenOut {
    pub node: NodeOut,
    pub path: String,
    pub children: Vec<NodeOut>,
    /// số thư mục con không trả về (ngoài `limit`)
    pub more: u32,
}

#[derive(Serialize)]
pub struct FileOut {
    pub name: String,
    pub size: u64,
    pub alloc: u64,
    pub mtime: i64,
    /// tệp chỉ có trên mạng: kích thước đầy đủ (`size` = phần đang chiếm trên máy)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub online: Option<u64>,
}

/// Một dòng của danh sách tệp lớn nhất.
#[derive(Serialize)]
pub struct BigOut {
    pub path: String,
    pub name: String,
    /// nút của thư mục chứa tệp
    pub dir: u32,
    pub size: u64,
    pub alloc: u64,
    pub mtime: i64,
    /// tệp của Windows (pagefile.sys, hiberfil.sys…) hoặc nằm ở nơi app không xoá: giao diện không cho xoá
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
}

#[derive(Serialize)]
pub struct BiggestOut {
    pub files: Vec<BigOut>,
    /// > 0: danh sách ngắn hơn số được hỏi vì chỉ biết những tệp chiếm hơn bấy nhiêu byte; còn tệp nhỏ hơn không kể
    #[serde(skip_serializing_if = "is_zero")]
    pub over: u64,
}

#[derive(Serialize)]
pub struct FilesOut {
    pub total: u32,
    pub items: Vec<FileOut>,
}

/// Kết quả `Scan::sync_dir` (đưa số liệu một nhánh về đúng với đĩa).
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SyncResult {
    /// không còn trên đĩa (hoặc đã không còn trong cây): nhánh được gỡ, số liệu cha đã trừ
    Gone,
    /// còn trên đĩa: nhánh đã đo lại, phần chênh đã áp lên các thư mục cha
    Updated,
    /// lần quét còn đang chạy ở nhánh này: không làm gì (lần quét sẽ đọc trạng thái hiện tại)
    Busy,
    /// không đo được (quá lớn so với thời gian cho phép / không đọc được): số liệu có thể cũ
    Stale,
}

/// Đo lại một nhánh tối đa bấy lâu; quá hạn thì giữ số cũ và báo `Stale` (không bao giờ quét lại cả ổ).
pub const SYNC_BUDGET: Duration = Duration::from_secs(8);

/// Những gì app vừa xoá / dọn. MFT đọc thẳng từ đĩa nên bản đọc có thể vẫn còn các mục này: đọc xong thì xét lại chúng.
static RECENT: Mutex<Vec<(Instant, String)>> = Mutex::new(Vec::new());
const RECENT_KEEP: Duration = Duration::from_secs(300);
/// xoá trước lúc bắt đầu đọc chừng này thì NTFS có thể chưa ghi xuống đĩa
const RECENT_BEFORE: Duration = Duration::from_secs(15);

/// Ghi nhớ các mục vừa xoá. Phải gọi TRƯỚC khi đồng bộ cây: `Scan::settle` đọc danh sách này sau khi đã đặt cây mới, nên một mục
/// hoặc được xét ở đó, hoặc được đồng bộ thẳng vào cây mới.
pub fn note_deleted<'a>(paths: impl IntoIterator<Item = &'a String>) {
    let now = Instant::now();
    let mut v = lock(&RECENT);
    v.retain(|(t, _)| now.duration_since(*t) < RECENT_KEEP);
    v.extend(paths.into_iter().map(|p| (now, p.clone())));
    let extra = v.len().saturating_sub(4096);
    v.drain(..extra);
}

/// `Z:\x` -> `\\máy\thư mục\x` khi phiên này không thấy ổ Z: nhưng nó là ổ mạng đã gắn của người dùng.
fn saved_drive_path(root: &str, visible: u32, saved: &[(char, String)]) -> Option<String> {
    let b = root.as_bytes();
    if b.len() < 2 || b[1] != b':' || !b[0].is_ascii_alphabetic() {
        return None;
    }
    let letter = b[0].to_ascii_uppercase();
    if visible & (1 << (letter - b'A')) != 0 {
        return None;
    }
    let remote = &saved.iter().find(|(c, _)| *c == char::from(letter))?.1;
    Some(format!("{}{}", remote.trim_end_matches('\\'), root[2..].trim_end_matches('\\')))
}

/// Lần quét kết thúc khi giá trị này bị bỏ đi, kể cả khi luồng quét sập.
struct End<'a>(&'a Scan);

impl Drop for End<'_> {
    fn drop(&mut self) {
        self.0.elapsed_ms.store(self.0.started.elapsed().as_millis() as u64, Ordering::Relaxed);
        self.0.done.store(true, Ordering::Release);
    }
}

/// Một thư mục đang được liệt kê (đã tính trong `Queue::busy`). Bỏ đi: giao việc mới tìm được và trả lượt.
struct Turn<'a> {
    scan: &'a Scan,
    jobs: Vec<Job>,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut q = lock(&self.scan.queue);
        let more = self.jobs.len();
        q.jobs.append(&mut self.jobs);
        q.busy -= 1;
        if q.busy == 0 && q.jobs.is_empty() {
            self.scan.wake.notify_all(); // hết việc: cho mọi luồng thoát
        } else {
            // chỉ đánh thức đủ số luồng cho việc mới (tránh đánh thức cả đàn)
            for _ in 0..more.min(MAX_WORKERS) {
                self.scan.wake.notify_one();
            }
        }
    }
}

/// Test: thư mục tên này làm sập luồng đang liệt kê nó.
#[cfg(test)]
const CRASH_DIR: &str = "làm-sập-luồng-quét";

/// Bộ đệm mỗi luồng quét dùng lại cho mọi thư mục.
struct Scratch {
    buf: Vec<u64>,
    /// tên các thư mục con, nằm liền nhau (không cấp phát mỗi tên)
    names: Vec<u16>,
    /// (chỗ bắt đầu trong `names`, độ dài, thời điểm sửa, cờ)
    subs: Vec<(usize, usize, i64, u8)>,
    name: String,
}

impl Scan {
    /// Bắt đầu quét `root` ở nền; trả về ngay.
    pub fn start(id: u64, root: &str) -> Result<Arc<Scan>, String> {
        Self::start_opts(id, root, Mft::Drive)
    }

    /// Lần quét của trang Ổ cứng: thư mục lớn cũng đọc thẳng bảng tệp. `last` = lần quét đang hiện, nó có thể biết thư mục này lớn cỡ nào.
    /// (Đo lại một nhánh sau khi xoá thì không: bản đọc thẳng có thể còn những gì vừa mất.)
    pub fn start_page(id: u64, root: &str, last: Option<&Scan>) -> Result<Arc<Scan>, String> {
        let big = last.and_then(|s| s.mft_is_faster(root)).unwrap_or_else(|| is_profiles(root, &std::env::var("USERPROFILE").unwrap_or_default()));
        Self::start_opts(id, root, if big { Mft::Folder } else { Mft::Drive })
    }

    /// Đọc cả bảng tệp có nhanh hơn liệt kê `path` không, theo số tệp và thời gian của lần quét này. None = không biết.
    fn mft_is_faster(&self, path: &str) -> Option<bool> {
        if !self.is_done() || self.cancel.load(Ordering::Relaxed) {
            return None;
        }
        let t = lock(&self.tree);
        let d = t.get(t.find(&self.root, path).filter(|_| t.mft)?);
        Some((u64::from(d.files) + u64::from(d.dirs)) * 1000 / LIST_PER_S > self.elapsed_ms.load(Ordering::Relaxed))
    }

    fn start_opts(id: u64, root: &str, mft: Mft) -> Result<Arc<Scan>, String> {
        // không cắt khoảng trắng: tên thư mục có thể kết thúc bằng khoảng trắng (chữ gõ tay thì nơi nhận đã cắt)
        let mut root = root.trim_matches('"').replace('/', "\\");
        if root.len() == 2 && root.ends_with(':') {
            root.push('\\');
        }
        if root.len() > 3 && root.ends_with('\\') {
            root.pop();
        }
        if let Some(r) = saved_drive_path(&root, unsafe { GetLogicalDrives() }, &super::util::saved_network_drives()) {
            root = r;
        }
        let wroot = long_path(&root);
        let mut probe = wroot.clone();
        probe.push(0);
        let mut buf = vec![0u64; 512];
        // thử mở trước để báo lỗi rõ ràng (không tồn tại / không có quyền)
        if let Err(e) = list_dir(&probe, &mut buf, |_| {}) {
            if e != ERROR_NO_MORE_FILES {
                return Err(err_text(e));
            }
        }
        let scan = Arc::new(Self::idle(id, root, mft, vec![Job { id: 0, path: wroot }]));
        let s = scan.clone();
        std::thread::Builder::new()
            .name("du-scan".into())
            .spawn(move || s.run())
            .map_err(|e| tr!("du.err.thread", e = e))?;
        Ok(scan)
    }

    /// Lần quét chưa chạy: cây chỉ có nút gốc.
    fn idle(id: u64, root: String, mft: Mft, jobs: Vec<Job>) -> Scan {
        let mut tree = Tree::default();
        tree.add(NONE, &root, 0, 0);
        Scan {
            id,
            root,
            tree: Mutex::new(tree),
            queue: Mutex::new(Queue { jobs, busy: 0 }),
            wake: Condvar::new(),
            cancel: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            stops: AtomicU64::new(0),
            done: AtomicBool::new(false),
            started: Instant::now(),
            elapsed_ms: AtomicU64::new(0),
            files: AtomicU64::new(0),
            dirs: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            mft,
            mft_total: AtomicU64::new(0),
            mft_done: AtomicU64::new(0),
            big_cut: AtomicU64::new(0),
        }
    }

    /// Cây vừa dựng từ MFT có thể còn những mục bị xoá ngay trước hoặc trong lúc đọc: xét lại từng mục, tổng ≤ 3 s.
    fn settle(&self) {
        let end = Instant::now() + Duration::from_secs(3);
        let since = self.started.checked_sub(RECENT_BEFORE).unwrap_or(self.started);
        let mut paths: Vec<String> = lock(&RECENT).iter().filter(|(t, p)| *t >= since && self.covers(p)).map(|x| x.1.clone()).collect();
        paths.sort_unstable();
        paths.dedup();
        for p in paths {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() || self.closed.load(Ordering::Relaxed) {
                break;
            }
            self.sync_path(&p, left);
        }
    }

    fn run(self: Arc<Self>) {
        // Đo trên SSD (817k tệp / 130k thư mục): 1 luồng 18 s, 4 luồng 5,5 s, 6 luồng 4,8 s, 8+ luồng chậm lại
        // (nghẽn trong NTFS / bộ lọc Defender). Phần lớn thời gian nằm trong kernel nên không giành CPU của giao diện.
        let n = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(2, MAX_WORKERS);
        let place = match self.mft {
            Mft::No => None,
            Mft::Drive => mft::drive(&self.root),
            Mft::Folder => mft::drive(&self.root).or_else(|| mft::folder(&self.root)),
        };
        // dù phần nào bên dưới sập thì lần quét vẫn phải được báo là xong, không thì trang Ổ cứng chờ mãi
        let _end = End(&self);
        if let Some(at) = place {
            match caught(|| mft::scan(&self, &at, n)).unwrap_or_else(|| Err("đọc MFT bị sập".into())) {
                Ok(tree) => {
                    let r = *tree.get(0);
                    self.files.store(u64::from(r.files), Ordering::Relaxed);
                    self.dirs.store(u64::from(r.dirs) + 1, Ordering::Relaxed);
                    self.bytes.store(r.size, Ordering::Relaxed);
                    *lock(&self.tree) = tree;
                    self.settle();
                    return;
                }
                Err(e) => {
                    if !e.is_empty() {
                        super::util::log_line(&format!("du: không đọc được MFT của ổ {}: ({e}) -> liệt kê từng thư mục", at.letter));
                    }
                    // số đếm của lần đọc dở được tính lại từ đầu; không còn thanh tiến độ
                    self.mft_total.store(0, Ordering::Relaxed);
                    self.files.store(0, Ordering::Relaxed);
                    self.dirs.store(0, Ordering::Relaxed);
                    self.bytes.store(0, Ordering::Relaxed);
                }
            }
        }
        std::thread::scope(|sc| {
            for _ in 0..n {
                let me = &*self;
                let _ = std::thread::Builder::new().name("du-worker".into()).stack_size(256 * 1024).spawn_scoped(sc, move || me.work());
            }
        });
    }

    fn take(&self) -> Option<Job> {
        let mut q = lock(&self.queue);
        loop {
            if self.cancel.load(Ordering::Relaxed) {
                q.jobs.clear();
                self.wake.notify_all();
                return None;
            }
            if let Some(j) = q.jobs.pop() {
                q.busy += 1;
                return Some(j);
            }
            if q.busy == 0 {
                self.wake.notify_all();
                return None;
            }
            q = self.wake.wait(q).unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn work(&self) {
        unsafe {
            SetThreadErrorMode(SEM_FAILCRITICALERRORS, std::ptr::null_mut());
        }
        let _cloud = Placeholders::show();
        let mut old = Scratch { buf: vec![0u64; BUF_U64], names: Vec::new(), subs: Vec::new(), name: String::new() };
        while let Some(job) = self.take() {
            let id = job.id;
            let mut turn = Turn { scan: self, jobs: Vec::new() };
            if caught(|| self.list(job, &mut turn.jobs, &mut old)).is_none() {
                // thư mục làm sập luồng thì tính như thư mục không đọc được, phần còn lại của ổ vẫn quét tiếp
                self.errors.fetch_add(1, Ordering::Relaxed);
                let mut t = lock(&self.tree);
                if !t.detached(id) {
                    t.get_mut(id).flags |= F_DENIED | F_LISTED;
                    t.finish(id);
                }
            }
        }
    }

    /// Liệt kê một thư mục rồi ghi vào cây; mỗi thư mục con là một việc mới trong `jobs`.
    fn list(&self, job: Job, jobs: &mut Vec<Job>, old: &mut Scratch) {
        let Scratch { buf, names, subs, name } = old;
        let mut path = job.path;
        path.push(0);
        subs.clear();
        names.clear();
        let id = job.id;
        let mut big = Big::new(BIG_KEEP, self.big_cut.load(Ordering::Relaxed));
        let (mut nf, mut sz, mut al) = (0u32, 0u64, 0u64);
        let res = list_dir(&path, buf, |e| {
            if e.attrs & ATTR_DIRECTORY != 0 {
                subs.push((names.len(), e.name.len(), e.mtime, e.dir_flags()));
                names.extend_from_slice(e.name);
            } else {
                nf += 1;
                sz += e.counted();
                al += e.alloc;
                e.note_big(id, &mut big);
            }
        });
        path.pop();
        #[cfg(test)]
        assert!(!String::from_utf16_lossy(&path).ends_with(CRASH_DIR), "thử sập khi quét");
        if res.is_err() {
            self.errors.fetch_add(1, Ordering::Relaxed);
        }
        self.files.fetch_add(u64::from(nf), Ordering::Relaxed);
        self.bytes.fetch_add(sz, Ordering::Relaxed);
        self.dirs.fetch_add(1, Ordering::Relaxed);

        let mut t = lock(&self.tree);
        if t.detached(id) {
            return; // thư mục đã bị xoá khỏi cây trong lúc quét: bỏ kết quả
        }
        t.big.merge(big);
        self.big_cut.store(t.big.cut, Ordering::Relaxed);
        if res.is_err() {
            t.get_mut(id).flags |= F_DENIED;
        }
        t.bubble(id, sz, al, nf, subs.len() as u32, false);
        t.get_mut(id).flags |= F_LISTED;
        for &(start, len, mtime, flags) in subs.iter() {
            let w = &names[start..start + len];
            name.clear();
            name.extend(char::decode_utf16(w.iter().copied()).map(|r| r.unwrap_or('\u{FFFD}')));
            let cid = t.add(id, name, secs(mtime), flags);
            if flags & F_CLOSED == 0 {
                t.get_mut(id).left += 1;
                jobs.push(Job { id: cid, path: join_w(&path, w) });
            }
        }
        t.finish(id);
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        let _q = lock(&self.queue);
        self.wake.notify_all();
    }

    /// Nút Dừng: ngừng quét, hoặc ngừng lần đo lại đang chạy. Kết quả vẫn dùng tiếp được.
    pub fn stop(&self) {
        self.stops.fetch_add(1, Ordering::Relaxed);
        if !self.is_done() {
            self.cancel();
        }
    }

    /// Lần quét bị đóng hoặc bị thay: ngừng mọi việc đang làm trên cây này.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
        self.cancel();
    }

    /// Đã dừng giữa chừng: các thư mục chưa đo xong sẽ không bao giờ tự xong.
    fn stopped(&self) -> bool {
        self.is_done() && self.cancel.load(Ordering::Relaxed)
    }

    pub fn is_done(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }

    pub fn progress(&self) -> Progress {
        let done = self.is_done();
        Progress {
            scan: self.id,
            root: self.root.clone(),
            files: self.files.load(Ordering::Relaxed),
            dirs: self.dirs.load(Ordering::Relaxed),
            bytes: self.bytes.load(Ordering::Relaxed),
            errors: self.errors.load(Ordering::Relaxed),
            elapsed_ms: if done { self.elapsed_ms.load(Ordering::Relaxed) } else { self.started.elapsed().as_millis() as u64 },
            done,
            cancelled: self.cancel.load(Ordering::Relaxed),
            fraction: read_fraction(self.mft_total.load(Ordering::Relaxed), self.mft_done.load(Ordering::Relaxed), done),
        }
    }

    fn out(t: &Tree, id: u32) -> NodeOut {
        let d = t.get(id);
        let own = t.own(id);
        let shared = t.shared.get(&id).copied().unwrap_or_default();
        let cloud = |id: u32| id != NONE && t.get(id).flags & F_CLOUD != 0;
        NodeOut {
            id,
            name: t.name(id).to_owned(),
            size: d.size,
            alloc: d.alloc,
            files: u64::from(d.files),
            dirs: d.dirs,
            own_files: own.files,
            own_size: own.size,
            own_alloc: own.alloc,
            mtime: i64::from(d.mtime) * 1000,
            done: d.left == 0,
            denied: d.flags & F_DENIED != 0,
            link: d.flags & F_LINK != 0,
            cloud: cloud(id) && !cloud(d.parent),
            online: d.flags & F_ONLINE != 0,
            shared_files: shared.files,
            shared_size: shared.size,
            kids: own.kids,
        }
    }

    /// Thư mục `id` + tối đa `limit` thư mục con, sắp theo `sort` (size|alloc|files|dirs|name|mtime).
    /// Chỉ chọn top-k (select_nth) nên thư mục có hàng chục nghìn thư mục con vẫn rẻ.
    pub fn children(&self, id: u32, sort: &str, desc: bool, limit: usize) -> Option<ChildrenOut> {
        let t = lock(&self.tree);
        if !t.valid(id) {
            return None;
        }
        let total;
        let ids: Vec<u32> = if sort == "name" {
            // khoá tên viết thường tính MỘT lần mỗi con (không cấp phát trong lúc so sánh)
            let mut v: Vec<(String, u32)> = t.kids(id).map(|c| (t.name(c).to_lowercase(), c)).collect();
            total = v.len();
            v.sort_unstable_by(|a, b| if desc { b.0.cmp(&a.0) } else { a.0.cmp(&b.0) });
            v.truncate(limit.max(1));
            v.into_iter().map(|x| x.1).collect()
        } else {
            let mut v: Vec<u32> = t.kids(id).collect();
            total = v.len();
            let val = |c: u32| {
                let x = t.get(c);
                match sort {
                    "alloc" => x.alloc,
                    "files" => u64::from(x.files),
                    "dirs" => u64::from(x.dirs),
                    "mtime" => u64::from(x.mtime),
                    _ => x.size,
                }
            };
            let key = |a: &u32, b: &u32| {
                let o = val(*a).cmp(&val(*b));
                (if desc { o.reverse() } else { o }).then_with(|| a.cmp(b))
            };
            if total > limit && limit > 0 {
                v.select_nth_unstable_by(limit - 1, key);
                v.truncate(limit);
            }
            v.sort_unstable_by(key);
            v
        };
        Some(ChildrenOut {
            node: Self::out(&t, id),
            path: t.path(id),
            more: (total - ids.len()) as u32,
            children: ids.iter().map(|&c| Self::out(&t, c)).collect(),
        })
    }

    /// Tối đa `limit` tệp chiếm nhiều chỗ nhất trên đĩa trong phần đã quét, lớn nhất trước.
    pub fn biggest(&self, limit: usize) -> BiggestOut {
        let t = lock(&self.tree);
        let mut v: Vec<&BigFile> = t.big.v.iter().collect();
        v.sort_unstable_by(|a, b| b.alloc.cmp(&a.alloc).then_with(|| a.name.cmp(&b.name)).then(a.dir.cmp(&b.dir)));
        v.truncate(limit);
        let files: Vec<BigOut> = v
            .into_iter()
            .map(|f| {
                let dir = t.path(f.dir);
                let path = format!("{}\\{}", dir.trim_end_matches('\\'), f.name);
                BigOut { locked: blocked_path(&path.to_lowercase()), path, name: f.name.to_string(), dir: f.dir, size: f.size, alloc: f.alloc, mtime: i64::from(f.mtime) * 1000 }
            })
            .collect();
        BiggestOut { over: if files.len() < limit { t.big.cut } else { 0 }, files }
    }

    pub fn path_of(&self, id: u32) -> Option<String> {
        let t = lock(&self.tree);
        t.valid(id).then(|| t.path(id))
    }

    /// Chỉnh các bộ đếm của `progress()` (tệp / thư mục / byte đã quét) theo thay đổi của cây, để dòng trạng thái
    /// của trang không giữ số cũ sau khi xoá.
    fn count(&self, size: i64, files: i64, dirs: i64) {
        let bump = |a: &AtomicU64, d: i64| {
            let _ = a.try_update(Ordering::Relaxed, Ordering::Relaxed, |x| Some(x.saturating_add_signed(d)));
        };
        bump(&self.bytes, size);
        bump(&self.files, files);
        bump(&self.dirs, dirs);
    }

    /// Bỏ thư mục `id` khỏi cây (sau khi đã xoá trên đĩa), trừ số liệu khỏi các thư mục cha.
    ///
    /// Nút bị gỡ (và cả nhánh con của nó) chỉ được đánh dấu `F_REMOVED`, KHÔNG tái sử dụng chỗ: luồng quét có thể còn
    /// giữ id của nhánh đó trong hàng việc. Bộ nhớ đó (56 byte/nút + tên) được trả khi đóng / quét lại; lượng giữ
    /// lại chỉ bằng những gì người dùng đã xoá hoặc đo lại trong lần quét này.
    pub fn forget(&self, id: u32) {
        let mut t = lock(&self.tree);
        if id == 0 || id >= t.len || t.detached(id) {
            return;
        }
        let d = *t.get(id);
        t.renew_big(id, false, Big::default());
        t.unlink(id);
        t.get_mut(id).flags |= F_REMOVED;
        t.bubble(d.parent, d.size, d.alloc, d.files, d.dirs + 1, true);
        if d.left > 0 {
            // phần chưa quét của nhánh này sẽ không bao giờ báo xong -> cho cha tiến lên
            t.finish(d.parent);
        }
        drop(t);
        self.count(-(d.size as i64), -i64::from(d.files), -(i64::from(d.dirs) + 1));
    }

    /// Bớt một tệp đã xoá khỏi số liệu của thư mục `id` (tệp trực tiếp = tổng − các con, nên chỉ cần trừ tổng).
    /// `size` / `alloc` phải là số đã được tính lúc quét (xem `file_sizes`), nếu không "dung lượng trên đĩa" lệch.
    pub fn forget_file(&self, id: u32, size: u64, alloc: u64) {
        let mut t = lock(&self.tree);
        if id >= t.len || t.detached(id) {
            return;
        }
        t.bubble(id, size, alloc, 1, 0, true);
        drop(t);
        self.count(-(size as i64), -1, 0);
    }

    /// Đọc lại CHỈ các tệp trực tiếp của thư mục `id` (một lần `list_dir`, không đi vào thư mục con) và áp phần chênh
    /// của (tổng, dung lượng trên đĩa, số tệp) lên `id` và mọi thư mục cha. Dùng sau khi xoá tệp: số đọc lại đúng cả khi
    /// kích thước tệp đã đổi từ lúc quét, hoặc có tệp mới.
    ///
    /// `Busy` = thư mục này chưa được lần quét đang chạy liệt kê tệp -> không làm gì (lần quét sẽ đếm đúng trạng thái hiện tại).
    pub fn resync_files(&self, id: u32) -> SyncResult {
        let (path, cut) = {
            let t = lock(&self.tree);
            if !t.valid(id) {
                return SyncResult::Gone;
            }
            let d = t.get(id);
            if d.flags & F_LISTED == 0 {
                // lần quét đã dừng: tệp ở đây chưa từng được cộng vào cây, không có gì để trừ
                return if self.stopped() { SyncResult::Updated } else { SyncResult::Busy };
            }
            if d.flags & (F_CLOSED | F_DENIED) != 0 {
                return SyncResult::Stale;
            }
            (t.path(id), t.big.cut)
        };
        let mut p = long_path(&path);
        p.push(0);
        let _cloud = Placeholders::show();
        let mut buf = vec![0u64; BUF_U64];
        let mut big = Big::new(BIG_KEEP, cut);
        let (mut nf, mut sz, mut al) = (0u32, 0u64, 0u64);
        let res = list_dir(&p, &mut buf, |e| {
            if e.attrs & ATTR_DIRECTORY == 0 {
                nf += 1;
                sz += e.counted();
                al += e.alloc;
                e.note_big(id, &mut big);
            }
        });
        if res.is_err() {
            return SyncResult::Stale;
        }
        let mut t = lock(&self.tree);
        if !t.valid(id) {
            return SyncResult::Gone;
        }
        // liệt kê thì thấy cả những tệp đã tính ở thư mục khác
        if let Some(x) = t.shared.get(&id) {
            (nf, sz, al) = (nf.saturating_sub(x.files), sz.saturating_sub(x.size), al.saturating_sub(x.alloc));
        }
        let own = t.own(id);
        let (ds, da, df) = (sz as i64 - own.size as i64, al as i64 - own.alloc as i64, i64::from(nf) - i64::from(own.files));
        t.bubble_delta(id, ds, da, df, 0);
        t.renew_big(id, true, big);
        drop(t);
        self.count(ds, df, 0);
        SyncResult::Updated
    }

    /// Đo lại CHỈ nhánh `id` trên đĩa (không quét lại cả ổ) và đưa số liệu của nhánh đó, rồi của mọi thư mục cha, về đúng
    /// với đĩa. Dùng khi một lần xoá chỉ thành công một phần (tệp đang dùng…).
    ///
    /// Cách làm: quét thư mục đó bằng một `Scan` phụ tạm (≤ 6 luồng, cùng mã quét), đợi tối đa `budget` (tính từ đầu hàm,
    /// gồm cả lần liệt kê gốc), rồi dưới khoá cây ĐỒNG BỘ TẠI CHỖ: ghép con theo tên, cập nhật số của nút đã có, chỉ đánh
    /// dấu `F_REMOVED` các con đã biến mất và chỉ cấp nút mới cho thư mục thật sự mới. Nên sau nhiều lần xoá một phần
    /// bộ nhớ của cây không tăng (cây phụ bị bỏ ngay), và id của các nút còn lại giữ nguyên (giao diện không mất mở/đóng).
    pub fn sync_dir(&self, id: u32, budget: Duration) -> SyncResult {
        let t0 = Instant::now();
        let stops = self.stops.load(Ordering::Relaxed);
        let (path, d) = {
            let t = lock(&self.tree);
            if id >= t.len || t.detached(id) {
                return SyncResult::Gone;
            }
            (t.path(id), *t.get(id))
        };
        match std::fs::symlink_metadata(verbatim(&path)) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // đã biến mất hẳn (nút gốc của lần quét thì không gỡ được: giao diện đóng lần quét)
                if id == 0 {
                    return SyncResult::Stale;
                }
                self.forget(id);
                return SyncResult::Gone;
            }
            Err(_) => return SyncResult::Stale,
        }
        if d.flags & F_CLOSED != 0 {
            return SyncResult::Updated; // không đi vào liên kết, thư mục chỉ có trên mạng: không có gì để đo
        }
        if d.left > 0 && !self.stopped() {
            return SyncResult::Busy; // lần quét còn đang chạy ở nhánh này, nó sẽ đọc trạng thái mới nhất
        }
        let Ok(sub) = Scan::start(0, &path) else { return SyncResult::Stale };
        while !sub.is_done() {
            if t0.elapsed() > budget || self.closed.load(Ordering::Relaxed) || self.stops.load(Ordering::Relaxed) != stops {
                sub.cancel();
                return SyncResult::Stale; // quá lớn: giữ số cũ, giao diện báo "có thể cũ"
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        let st = lock(&sub.tree);
        let mut t = lock(&self.tree);
        if t.detached(id) {
            return SyncResult::Gone;
        }
        let old = *t.get(id);
        if old.left > 0 && !self.stopped() {
            return SyncResult::Busy;
        }
        // Cây phụ chỉ được thay số cũ khi đọc ĐƯỢC mọi nơi mà cây cũ đọc được: thư mục không đọc được (lỗi / thiếu quyền) mà
        // cây cũ chưa đánh dấu `denied` nghĩa là số mới thiếu -> giữ số cũ, báo Stale (không ghi đè bằng số thấp hơn).
        let mut check = vec![(id, 0u32)];
        while let Some((m, sn)) = check.pop() {
            let (matched, fresh, _) = match_kids(&t, &st, m, sn);
            if fresh.iter().any(|&c| has_denied(&st, c)) || matched.iter().any(|&(mc, sc)| st.get(sc).flags & F_DENIED != 0 && t.get(mc).flags & F_DENIED == 0) {
                return SyncResult::Stale;
            }
            check.extend(matched);
        }
        let mut fix = Vec::new();
        // thư mục có tệp lớn ở cây phụ -> nút tương ứng ở cây chính
        let mut homes: std::collections::HashMap<u32, u32> = st.big.v.iter().map(|f| (f.dir, NONE)).collect();
        let mut stack = vec![(id, 0u32)];
        while let Some((m, sn)) = stack.pop() {
            let sd = *st.get(sn);
            if let Some(h) = homes.get_mut(&sn) {
                *h = m;
            }
            if let Some(x) = t.shared.get(&m) {
                let own = st.own(sn);
                fix.push((m, Shared { files: x.files.min(own.files), size: x.size.min(own.size), alloc: x.alloc.min(own.alloc) }));
            }
            {
                let n = t.get_mut(m);
                (n.size, n.alloc, n.files, n.dirs, n.left) = (sd.size, sd.alloc, sd.files, sd.dirs, 0);
                // gốc của cây phụ không biết mình có phải thư mục đám mây không
                let keep = F_DENIED | F_LISTED | F_LINK | if m == id { 0 } else { F_CLOUD | F_ONLINE };
                n.flags = (n.flags & !keep) | (sd.flags & keep);
                if m != id {
                    n.mtime = sd.mtime;
                }
            }
            // ghép con theo tên: còn -> cập nhật tiếp; mất -> gỡ; mới -> cấp nút
            let (matched, fresh, vanished) = match_kids(&t, &st, m, sn);
            if !vanished.is_empty() {
                for &c in &vanished {
                    t.get_mut(c).flags |= F_REMOVED;
                }
                // dựng lại danh sách con chỉ gồm các con còn lại
                let mut first = NONE;
                for &(mc, _) in &matched {
                    t.get_mut(mc).next = first;
                    first = mc;
                }
                t.get_mut(m).first = first;
            }
            for sc in fresh {
                let c = *st.get(sc);
                let nid = t.add(m, st.name(sc), c.mtime, c.flags & (F_CLOSED | F_CLOUD));
                stack.push((nid, sc));
            }
            stack.extend(matched);
        }
        // tệp đã tính ở thư mục khác (hard link): cây phụ đếm mọi tên nên phải bớt lại
        for (m, x) in fix {
            t.shared.insert(m, x);
            let mut cur = m;
            loop {
                let n = t.get_mut(cur);
                (n.size, n.alloc, n.files) = (n.size.saturating_sub(x.size), n.alloc.saturating_sub(x.alloc), n.files.saturating_sub(x.files));
                if cur == id {
                    break;
                }
                cur = n.parent;
            }
        }
        if old.left > 0 {
            t.finish(old.parent); // lần quét đã dừng: nhánh này giờ mới xong
        }
        let mut big = Big::new(BIG_KEEP, st.big.cut.max(t.big.cut));
        big.v = st.big.v.iter().filter(|f| f.alloc >= big.cut).filter_map(|f| Some(BigFile { dir: *homes.get(&f.dir).filter(|&&h| h != NONE)?, ..f.clone() })).collect();
        t.renew_big(id, false, big);
        let new = *t.get(id);
        // phần chênh của cả nhánh lên các thư mục cha (số của chính `id` đã đặt tuyệt đối ở trên)
        let (ds, da) = (new.size as i64 - old.size as i64, new.alloc as i64 - old.alloc as i64);
        let (df, dd) = (i64::from(new.files) - i64::from(old.files), i64::from(new.dirs) - i64::from(old.dirs));
        t.bubble_delta(old.parent, ds, da, df, dd);
        drop(t);
        drop(st);
        self.count(ds, df, dd);
        SyncResult::Updated
    }

    /// Id thư mục có đường dẫn `path` trong cây (không phân biệt hoa thường), None nếu nằm ngoài lần quét.
    pub fn find(&self, path: &str) -> Option<u32> {
        let t = lock(&self.tree);
        t.find(&self.root, path)
    }

    /// Số liệu (tổng kích thước, số tệp) của thư mục `path` nếu nằm trong cây.
    /// `path` là thư mục gốc của lần quét này hoặc nằm trong đó.
    pub fn covers(&self, path: &str) -> bool {
        let root = self.root.trim_end_matches('\\').to_lowercase();
        path.to_lowercase().strip_prefix(&root).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
    }

    pub fn dir_stats(&self, path: &str) -> Option<(u64, u64, bool)> {
        let t = lock(&self.tree);
        let id = t.find(&self.root, path)?;
        let d = t.get(id);
        Some((d.size, u64::from(d.files), d.left == 0))
    }

    /// Tóm tắt gọn (≤ ~4000 ký tự) cho trợ lý AI: tổng quan, thư mục lớn nhất, thư mục nghi là rác/cache
    /// và (nếu có) thư mục người dùng đang hỏi. Chỉ đi các nhánh ≥ 100 MB nên cả ổ C chỉ mất vài ms.
    pub fn ai_summary(&self, focus: Option<&str>) -> String {
        use std::fmt::Write;
        let p = self.progress();
        let mut s = String::with_capacity(4096);
        let (free, total) = free_space(&self.root);
        let mut focus_files: Option<(String, u32)> = None;
        {
            let t = lock(&self.tree);
            let root = *t.get(0);
            let state = if !p.done { "đang quét, số liệu chưa đủ" } else if p.cancelled { "đã dừng giữa chừng, số liệu chưa đủ" } else { "đã quét xong" };
            let _ = write!(s, "Gốc: {} · {state}, bắt đầu {} · {}, {} tệp, {} thư mục", self.root, super::util::when(self.started), sz(root.size), num(u64::from(root.files)), num(u64::from(root.dirs)));
            if total > 0 {
                let _ = write!(s, " · ổ còn trống {}/{}", sz(free), sz(total));
            }
            if p.errors > 0 {
                let _ = write!(s, " · {} thư mục không đọc được", num(p.errors));
            }
            s.push('\n');

            // thư mục lớn nhất: mở dần nút lớn nhất (giống đi xuống cây TreeSize)
            let min = (root.size / 100).max(1);
            let mut heap: std::collections::BinaryHeap<(u64, u32)> = t.kids(0).map(|c| (t.get(c).size, c)).filter(|x| x.0 >= min).collect();
            s.push_str("Thư mục lớn nhất:\n");
            for _ in 0..15 {
                let Some((size, id)) = heap.pop() else { break };
                let d = t.get(id);
                let cloud = if d.flags & F_CLOUD != 0 { " [đồng bộ đám mây: xoá ở đây là xoá cả trên mạng]" } else { "" };
                let _ = writeln!(s, "{} {} ({} tệp){cloud}", sz(size), t.path(id), num(u64::from(d.files)));
                heap.extend(t.kids(id).map(|c| (t.get(c).size, c)).filter(|x| x.0 >= min));
            }

            // đang hỏi về một thư mục thì nhường chỗ cho phần của thư mục đó (cả khối bị cắt ở SUMMARY_MAX)
            let mut top: Vec<&BigFile> = t.big.v.iter().filter(|f| focus.is_none() && f.alloc >= min.max(JUNK_MIN)).collect();
            top.sort_unstable_by_key(|f| std::cmp::Reverse(f.alloc));
            if !top.is_empty() {
                s.push_str("Tệp lớn nhất (chiếm trên đĩa):\n");
                for f in top.iter().take(8) {
                    let path = format!("{}\\{}", t.path(f.dir).trim_end_matches('\\'), f.name);
                    let own = if blocked_path(&path.to_lowercase()) { " [Windows giữ: không xoá]" } else { "" };
                    let _ = writeln!(s, "{} {path} (sửa {}){own}", sz(f.alloc), ym(f.mtime));
                }
            }

            // nghi là rác / cache theo tên đường dẫn
            let mut junk: Vec<(u64, u32, &str)> = Vec::new();
            let mut stack = vec![0u32];
            while let Some(id) = stack.pop() {
                for c in t.kids(id) {
                    let d = t.get(c);
                    // xoá trong thư mục đám mây là xoá cả bản trên mạng: không gợi ý
                    if d.size < JUNK_MIN || d.flags & (F_CLOSED | F_CLOUD) != 0 {
                        continue;
                    }
                    match JUNK.iter().find(|(comps, _)| t.ends_with(c, comps)) {
                        Some((_, "")) => {} // vùng loại trừ: không gợi ý gì bên trong
                        Some((_, label)) => junk.push((d.size, c, label)),
                        None => stack.push(c),
                    }
                }
            }
            junk.sort_unstable_by_key(|j| std::cmp::Reverse(j.0));
            if !junk.is_empty() {
                let sum: u64 = junk.iter().map(|j| j.0).sum();
                let _ = writeln!(s, "Nghi là rác/cache (nhận diện theo tên, tổng {}):", sz(sum));
                for &(size, id, label) in junk.iter().take(15) {
                    let d = t.get(id);
                    let _ = writeln!(s, "{} {} ({} tệp, sửa {}) [{label}]", sz(size), t.path(id), num(u64::from(d.files)), ym(d.mtime));
                }
            }

            if let Some(f) = focus {
                match t.find(&self.root, f) {
                    Some(id) => {
                        let d = *t.get(id);
                        let own = t.own(id);
                        let path = t.path(id);
                        let _ = writeln!(s, "Thư mục đang hỏi: {path} · {}, {} tệp, {} thư mục, sửa {}{}", sz(d.size), num(u64::from(d.files)), num(u64::from(d.dirs)), ym(d.mtime), if d.left == 0 { "" } else { " (đang quét)" });
                        let mut kids: Vec<u32> = t.kids(id).collect();
                        let n = kids.len();
                        let key = |a: &u32, b: &u32| t.get(*b).size.cmp(&t.get(*a).size);
                        if n > 12 {
                            kids.select_nth_unstable_by(11, key);
                            kids.truncate(12);
                        }
                        kids.sort_unstable_by(key);
                        for c in kids {
                            let x = t.get(c);
                            let _ = writeln!(s, "  {} {} ({} tệp, sửa {})", sz(x.size), t.path(c), num(u64::from(x.files)), ym(x.mtime));
                        }
                        if n > 12 {
                            let _ = writeln!(s, "  … và {} thư mục nhỏ hơn", n - 12);
                        }
                        if own.files > 0 {
                            let _ = writeln!(s, "  Tệp nằm trực tiếp: {} tệp, {}", num(u64::from(own.files)), sz(own.size));
                            focus_files = Some((path, own.files));
                        }
                    }
                    None => {
                        let _ = writeln!(s, "Thư mục đang hỏi: {f} (không nằm trong lần quét này)");
                    }
                }
            }
        }
        // đọc tệp lớn nhất của thư mục đang hỏi NGOÀI khoá cây
        if let Some((path, _)) = focus_files {
            if let Ok(f) = list_files(&path, 8) {
                let base = if path.ends_with('\\') { path.clone() } else { format!("{path}\\") };
                for it in f.items.iter().filter(|x| x.size > 0) {
                    let _ = writeln!(s, "  tệp {} {base}{} (sửa {})", sz(it.size), it.name, ym(secs(it.mtime)));
                }
            }
        }
        if s.len() > SUMMARY_MAX {
            let mut cut = SUMMARY_MAX;
            while !s.is_char_boundary(cut) {
                cut -= 1;
            }
            s.truncate(cut);
            s.push_str("\n…");
        }
        s
    }

    /// Bộ nhớ đã cấp cho cây (byte) – để đo.
    pub fn mem_estimate(&self) -> usize {
        let t = lock(&self.tree);
        t.chunks.iter().map(|c| c.capacity() * std::mem::size_of::<Dir>()).sum::<usize>() + t.names.iter().map(Vec::capacity).sum::<usize>()
    }
}

// ---------------- tóm tắt cho trợ lý AI ----------------

const JUNK_MIN: u64 = 100 << 20;
const SUMMARY_MAX: usize = 4000;

/// Thư mục thường là rác / cache tải lại được: (tên từ cuối đường dẫn lên, nhãn). Quy tắc đầu tiên khớp được dùng,
/// không đi tiếp vào bên trong thư mục đã khớp. Chỉ là gợi ý cho AI – người dùng luôn tự chọn trước khi xoá.
/// Nhãn rỗng = vùng loại trừ (chương trình đã cài, gói npm toàn cục, kho thành phần Windows): xoá ở đó làm hỏng app.
const JUNK: &[(&[&str], &str)] = &[
    (&["program files"], ""),
    (&["program files (x86)"], ""),
    (&["programs", "local", "appdata"], ""),
    (&["winsxs", "windows"], ""),
    (&["system32", "windows"], ""),
    (&["node_modules", "npm", "roaming", "appdata"], ""),
    (&["resources"], ""),
    (&["temp", "local", "appdata"], "tệp tạm người dùng"),
    (&["temp", "windows"], "tệp tạm Windows"),
    (&["$recycle.bin"], "Thùng rác"),
    (&["windows.old"], "bản Windows cũ"),
    (&["download", "softwaredistribution", "windows"], "bản cập nhật Windows đã tải"),
    (&["livekernelreports", "windows"], "báo cáo lỗi kernel"),
    (&["wer", "windows", "microsoft", "programdata"], "báo cáo lỗi Windows"),
    (&["crashdumps", "local", "appdata"], "crash dump"),
    (&["npm-cache", "local", "appdata"], "cache npm"),
    (&["cache", "pip", "local", "appdata"], "cache pip"),
    (&["cache", "uv", "local", "appdata"], "cache uv"),
    (&["cache", "yarn", "local", "appdata"], "cache Yarn"),
    (&["store", "pnpm", "local", "appdata"], "kho pnpm"),
    (&["registry", ".cargo"], "cache Cargo"),
    (&["packages", ".nuget"], "cache NuGet"),
    (&["caches", ".gradle"], "cache Gradle"),
    (&["repository", ".m2"], "cache Maven"),
    (&["inetcache", "windows", "microsoft", "local", "appdata"], "cache Internet"),
    (&["d3dscache", "local", "appdata"], "cache shader"),
    (&["dxcache", "nvidia", "local", "appdata"], "cache shader NVIDIA"),
    (&["glcache", "nvidia", "local", "appdata"], "cache shader NVIDIA"),
    (&["package cache", "programdata"], ""),
    (&["node_modules"], "thư viện Node, cài lại được"),
    (&[".cache"], "cache"),
    (&["cache"], "cache ứng dụng"),
    (&["code cache"], "cache ứng dụng"),
    (&["gpucache"], "cache ứng dụng"),
    (&["cache_data"], "cache ứng dụng"),
    (&["shadercache"], "cache shader"),
];

/// Kích thước gọn cho AI: 9.1G / 850M / 12K.
pub(crate) fn sz(b: u64) -> String {
    const K: f64 = 1024.0;
    let f = b as f64;
    if f >= K * K * K * 10.0 {
        format!("{:.0}G", f / (K * K * K))
    } else if f >= K * K * K {
        format!("{:.1}G", f / (K * K * K))
    } else if f >= K * K {
        format!("{:.0}M", f / (K * K))
    } else {
        format!("{:.0}K", f / K)
    }
}

fn num(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.2}M", n as f64 / 1e6)
    } else if n >= 10_000 {
        format!("{}k", n / 1000)
    } else {
        n.to_string()
    }
}

/// Giây Unix -> "YYYY-MM" (giờ UTC, đủ để AI biết thư mục cũ hay mới).
pub(crate) fn ym(secs: u32) -> String {
    if secs == 0 {
        return "?".into();
    }
    // thuật toán civil-from-days (Howard Hinnant)
    let z = i64::from(secs / 86400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y}-{m:02}")
}

/// (trống, tổng) của ổ chứa `path`; (0, 0) nếu không đọc được.
pub(crate) fn free_space(path: &str) -> (u64, u64) {
    let mut w: Vec<u16> = path.encode_utf16().collect();
    if w.last() != Some(&(b'\\' as u16)) {
        w.push(b'\\' as u16);
    }
    w.push(0);
    let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
    if unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut avail, &mut total, &mut free) } != 0 {
        (free, total)
    } else {
        (0, 0)
    }
}

/// Đường dẫn do người dùng gõ, trợ lý AI viết hoặc đọc từ registry: bỏ khoảng trắng và ngoặc kép ở hai đầu rồi như `exact_abs`.
pub fn normalize_abs(p: &str) -> Option<String> {
    exact_abs(p.trim().trim_matches('"').trim())
}

/// Đường dẫn tuyệt đối đã chuẩn hoá (\ thay /, bỏ \ cuối), None nếu không phải đường dẫn tuyệt đối (không bao giờ xoá theo đường
/// dẫn tương đối – sẽ tính từ thư mục hiện hành của app). Giữ nguyên khoảng trắng: `D:\a ` và `D:\a` là hai thư mục khác nhau.
pub fn exact_abs(p: &str) -> Option<String> {
    let mut s = p.replace('/', "\\");
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    let b = s.as_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
    let unc = s.starts_with(r"\\") && s.len() > 2;
    (drive || unc).then_some(s)
}

/// Tên mà Windows Shell và các hàm tệp thông thường hiểu thành mục KHÁC: phần đường dẫn kết thúc bằng dấu chấm hoặc khoảng trắng (bị
/// cắt đi), tên thiết bị (CON, NUL, COM1…), hoặc tên có ký tự không đọc được (đã bị thay bằng U+FFFD). Mục như vậy có trên ổ dùng
/// chung với WSL, Git, NAS, máy Mac. App xem được nhưng không xoá, vì sẽ xoá nhầm mục nằm cạnh.
pub fn odd_name(path: &str) -> bool {
    let p = path.strip_prefix(r"\\?\").or_else(|| path.strip_prefix(r"\\.\")).unwrap_or(path);
    p.split(['\\', '/']).filter(|c| !c.is_empty()).any(|c| {
        let stem = c.split('.').next().unwrap_or(c).trim_end();
        let dev = |n: &str| stem.eq_ignore_ascii_case(n);
        let port = |n: &str| stem.len() == 4 && stem.get(..3).is_some_and(|s| s.eq_ignore_ascii_case(n)) && stem.as_bytes()[3].is_ascii_digit();
        c.ends_with(['.', ' ']) || c.contains('\u{FFFD}') || dev("con") || dev("prn") || dev("aux") || dev("nul") || port("com") || port("lpt")
    })
}

/// Đường dẫn dạng \\?\: hỏi đúng tên đã cho, kể cả tên dài hoặc kết thúc bằng dấu chấm / khoảng trắng.
pub(crate) fn verbatim(path: &str) -> std::path::PathBuf {
    use std::os::windows::ffi::OsStringExt;
    std::ffi::OsString::from_wide(&long_path(path)).into()
}

/// Thư mục gốc mà OneDrive, Dropbox, iCloud… đang đồng bộ trên máy này (chữ thường, không \ cuối). Đọc lại mỗi lần: có thể vừa đăng nhập.
pub fn cloud_roots() -> Vec<String> {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
    let mut v: Vec<String> = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"].iter().filter_map(|k| std::env::var(k).ok()).collect();
    let all = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager", KEY_READ);
    if let Ok(all) = all {
        for name in super::util::reg_keys(&all) {
            // mỗi giá trị: SID của tài khoản -> thư mục
            let Ok(k) = all.open_subkey_with_flags(format!(r"{name}\UserSyncRoots"), KEY_READ) else { continue };
            v.extend(super::util::reg_values(&k).iter().filter_map(|(_, x)| winreg::types::FromRegValue::from_reg_value(x).ok()));
        }
    }
    let mut v: Vec<String> = v.iter().filter_map(|p| normalize_abs(p)).map(|p| p.to_lowercase()).filter(|p| p.len() > 3).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Nằm trong một thư mục đám mây (hoặc chính là nó).
pub fn in_cloud(path: &str, roots: &[String]) -> bool {
    let l = path.to_lowercase();
    roots.iter().any(|r| l.strip_prefix(r.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\')))
}

/// Kích thước của một mục lấy TRƯỚC khi xoá, để trừ đúng khỏi cây quét.
#[derive(Clone, Copy, Debug)]
pub struct EntryInfo {
    pub is_dir: bool,
    /// EndOfFile (cùng nghĩa với cột "Kích thước" của cây)
    pub size: u64,
    /// AllocationSize (cùng nghĩa với "Dung lượng trên đĩa"; làm tròn theo cụm, tệp nén / thưa thì khác `size`)
    pub alloc: u64,
    /// số tên của tệp (hard link)
    pub links: u32,
}

/// Thông tin mục `path` (không đi theo liên kết). None nếu không có.
pub fn entry_info(path: &str) -> Option<EntryInfo> {
    let mut w = long_path(path);
    w.push(0);
    unsafe {
        // quyền 0: chỉ đọc thuộc tính, không tranh chấp với tiến trình đang mở tệp; OPEN_REPARSE_POINT: không vào liên kết
        let h = CreateFileW(w.as_ptr(), 0, SHARE_ALL, std::ptr::null(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, std::ptr::null_mut());
        if h as isize != -1 {
            let mut buf = [0u64; 3]; // FILE_STANDARD_INFO: AllocationSize, EndOfFile, Links(4) DeletePending(1) Directory(1)
            let ok = GetFileInformationByHandleEx(h, FILE_STANDARD_INFO, buf.as_mut_ptr() as *mut c_void, 24) != 0;
            CloseHandle(h);
            if ok {
                let is_dir = (buf[2] >> 40) & 0xff != 0;
                return Some(EntryInfo { is_dir, size: (buf[1] as i64).max(0) as u64, alloc: (buf[0] as i64).max(0) as u64, links: buf[2] as u32 });
            }
        }
    }
    let m = std::fs::symlink_metadata(verbatim(path)).ok()?;
    Some(EntryInfo { is_dir: m.is_dir(), size: m.len(), alloc: m.len(), links: 1 })
}

/// Thư mục chứa `p` ("C:\a.txt" -> "C:\", "C:\a\b" -> "C:\a").
pub fn parent_path(p: &str) -> Option<String> {
    p.rfind('\\').map(|i| if i == 2 { p[..3].to_owned() } else { p[..i].to_owned() })
}

impl Scan {
    /// Cập nhật cây sau khi đã THỬ xoá `path` (`before` lấy trước khi xoá). Chỉ đụng các nút bị ảnh hưởng:
    /// - thư mục đã mất: `forget` (trừ tổng đang ghi trong cây khỏi mọi thư mục cha);
    /// - thư mục còn lại một phần (tệp đang dùng…): `sync_dir` đo lại riêng nhánh đó, cập nhật tại chỗ;
    /// - tệp đã mất: `resync_files` đọc lại tệp trực tiếp của thư mục cha (một lần liệt kê);
    /// - tệp chưa xoá được: không đổi.
    ///
    /// None = đường dẫn nằm ngoài lần quét này, hoặc không có gì để cập nhật (tệp còn nguyên, gốc lần quét).
    /// `Stale` / `Busy` = số liệu có thể chưa chính xác (xem `SyncResult`).
    pub fn after_delete(&self, path: &str, before: &EntryInfo) -> Option<SyncResult> {
        // tệp còn tên khác: xoá một tên không giải phóng gì, và cây đọc từ MFT chỉ tính tệp đó một lần
        if !before.is_dir && before.links > 1 && lock(&self.tree).mft {
            if super::shell::gone(path) {
                let mut t = lock(&self.tree);
                let dir = parent_path(path).and_then(|p| t.find(&self.root, &p));
                let name = path.rsplit('\\').next().unwrap_or_default();
                t.big.v.retain(|f| Some(f.dir) != dir || !f.name.eq_ignore_ascii_case(name));
            }
            return None;
        }
        self.sync_path_as(path, before.is_dir, SYNC_BUDGET)
    }

    /// Như `after_delete` nhưng khi không có `EntryInfo` lấy trước (vd. sau lệnh xoá / cắt của menu Windows, hoặc sau khi
    /// dọn dẹp): loại mục lấy từ đĩa, nếu đã mất thì từ cây (có nút thư mục = là thư mục). `budget` giới hạn lần đo lại nhánh.
    pub fn sync_path(&self, path: &str, budget: Duration) -> Option<SyncResult> {
        // hỏi cây trước: đường dẫn ngoài lần quét thì không chạm ổ đĩa (ổ mạng đã mất có thể treo hàng chục giây)
        let known = self.find(path).is_some();
        if !known && parent_path(path).and_then(|p| self.find(&p)).is_none() {
            return None;
        }
        let is_dir = entry_info(path).map_or(known, |i| i.is_dir);
        self.sync_path_as(path, is_dir, budget)
    }

    fn sync_path_as(&self, path: &str, is_dir: bool, budget: Duration) -> Option<SyncResult> {
        let exists = || std::fs::symlink_metadata(verbatim(path)).is_ok();
        if is_dir {
            let id = self.find(path)?;
            if id == 0 {
                return None; // gốc lần quét: người dùng quét lại / đóng
            }
            return Some(if exists() { self.sync_dir(id, budget) } else { self.forget(id); SyncResult::Gone });
        }
        // tệp: đọc lại tệp trực tiếp của thư mục cha (không trừ theo kích thước lúc này: tệp có thể đã đổi cỡ từ lúc quét);
        // cha chưa được lần quét đang chạy liệt kê -> `Busy` (lần quét sẽ đếm đúng, nhưng báo "có thể chưa chính xác")
        let dir = self.find(&parent_path(path)?)?;
        if exists() {
            return None;
        }
        Some(self.resync_files(dir))
    }
}

/// Tệp nằm trực tiếp trong `dir` (lớn nhất trước, tối đa `limit`).
pub fn list_files(dir: &str, limit: usize) -> Result<FilesOut, String> {
    let mut p = long_path(dir);
    p.push(0);
    let _cloud = Placeholders::show();
    let mut buf = vec![0u64; BUF_U64];
    let mut items = Vec::new();
    list_dir(&p, &mut buf, |e| {
        if e.attrs & ATTR_DIRECTORY == 0 {
            let online = online_only(e.size, e.alloc, e.attrs, e.tag).then_some(e.size);
            items.push(FileOut { name: String::from_utf16_lossy(e.name), size: e.counted(), alloc: e.alloc, mtime: e.mtime, online });
        }
    })
    .map_err(err_text)?;
    let total = items.len() as u32;
    let key = |a: &FileOut, b: &FileOut| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name));
    if items.len() > limit && limit > 0 {
        items.select_nth_unstable_by(limit - 1, key);
        items.truncate(limit);
    }
    items.sort_unstable_by(key);
    Ok(FilesOut { total, items })
}

// ---------------- ổ đĩa ----------------

#[derive(Serialize)]
pub struct Drive {
    /// "C:\"
    pub root: String,
    pub letter: String,
    pub label: String,
    pub fs: String,
    /// fixed | removable | network | cdrom | ram
    pub kind: &'static str,
    pub total: u64,
    pub free: u64,
    /// ổ có sẵn (có đĩa trong ổ, đọc được)
    pub ready: bool,
    /// ổ mạng đã gắn: \\máy\thư mục
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
}

/// Một thư mục và tên các thư mục con của nó, cho hộp chọn thư mục của app.
#[derive(Serialize)]
pub struct Dirs {
    pub path: String,
    /// null = gốc ổ (hoặc gốc chia sẻ mạng)
    pub parent: Option<String>,
    pub dirs: Vec<String>,
}

/// Bỏ thư mục ẩn, của hệ thống và liên kết (chọn đúng thư mục thật thì hơn).
pub fn subfolders(path: &str) -> Result<Dirs, String> {
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    const DIR: u32 = 0x10;
    const REPARSE: u32 = 0x400;
    let p = normalize_abs(path).ok_or_else(|| tr!("du.err.not_absolute"))?;
    // người dùng gõ được cả "D:\Phim\..": bỏ . và ..
    let p = std::path::absolute(&p).ok().and_then(|q| normalize_abs(&q.to_string_lossy())).unwrap_or(p);
    let (mut z, mut buf, mut dirs) = (long_path(&p), vec![0u64; BUF_U64], Vec::new());
    z.push(0);
    list_dir(&z, &mut buf, |e| {
        if e.attrs & (DIR | HIDDEN | SYSTEM | REPARSE) == DIR {
            dirs.push(String::from_utf16_lossy(e.name));
        }
    })
    .map_err(|_| tr!("du.err.open_folder", p = p))?;
    let parent = std::path::Path::new(&p).parent().map(|d| d.to_string_lossy().into_owned());
    Ok(Dirs { path: p, parent, dirs })
}

/// Danh sách ổ. Mỗi ổ được hỏi trên một luồng riêng với hạn 1,5 s: ổ mạng mất kết nối / ổ quang
/// đang quay có thể treo hàng chục giây, nhưng không bao giờ làm chậm danh sách.
pub fn drives() -> Vec<Drive> {
    use std::sync::mpsc;
    use std::time::Duration;
    let mask = unsafe { GetLogicalDrives() };
    let (tx, rx) = mpsc::channel();
    let saved = super::util::saved_network_drives();
    let remote_of = |c: char| saved.iter().find(|x| x.0 == c).map(|x| x.1.clone());
    let mut pending: Vec<Drive> = Vec::new();
    let mut got_network = Vec::new();
    for i in 0..26u32 {
        let letter = char::from(b'A' + i as u8);
        // ổ mạng của người dùng mà phiên này không thấy (cửa sổ quyền Admin): vẫn liệt kê, quét qua \\máy\thư mục
        let hidden = mask & (1 << i) == 0;
        if hidden && remote_of(letter).is_none() {
            continue;
        }
        let root = format!("{letter}:\\");
        pending.push(Drive { root: root.clone(), letter: format!("{letter}:"), label: String::new(), fs: String::new(), kind: "fixed", total: 0, free: 0, ready: false, remote: remote_of(letter) });
        // ổ mạng: nhận ra qua bảng tên thiết bị cục bộ (không chạm mạng) rồi bỏ qua, vì chỉ cần
        // hỏi loại ổ của một ổ mạng mất kết nối cũng có thể treo hàng chục giây.
        if hidden || super::util::drive_is_network(letter) == Some(true) {
            pending.last_mut().unwrap().kind = "network";
            got_network.push(i);
            continue;
        }
        let tx = tx.clone();
        let _ = std::thread::Builder::new().name("du-drive".into()).stack_size(64 * 1024).spawn(move || {
            let _ = tx.send((i, query_drive(&root)));
        });
    }
    drop(tx);
    let deadline = Instant::now() + Duration::from_millis(1500);
    let mut got = std::collections::HashMap::new();
    let asked = pending.len() - got_network.len();
    while got.len() < asked {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok((i, d)) => { got.insert(i, d); }
            Err(_) => break,
        }
    }
    pending
        .into_iter()
        .filter_map(|d| {
            let i = u32::from(d.letter.as_bytes()[0] - b'A');
            match got.remove(&i) {
                Some(Some(q)) => Some(q),
                Some(None) => None, // không phải ổ đĩa (loại không rõ)
                None => Some(Drive { kind: "network", ..d }), // quá hạn: hiện là chưa sẵn sàng
            }
        })
        .collect()
}

fn query_drive(root: &str) -> Option<Drive> {
    unsafe {
        SetThreadErrorMode(SEM_FAILCRITICALERRORS, std::ptr::null_mut());
        let w: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        let kind = match GetDriveTypeW(w.as_ptr()) {
            2 => "removable",
            3 => "fixed",
            4 => "network",
            5 => "cdrom",
            6 => "ram",
            _ => return None,
        };
        let letter = root.trim_end_matches('\\').to_owned();
        let mut d = Drive { root: root.to_owned(), letter, label: String::new(), fs: String::new(), kind, total: 0, free: 0, ready: false, remote: None };
        let mut name = [0u16; 261];
        let mut fs = [0u16; 32];
        if GetVolumeInformationW(w.as_ptr(), name.as_mut_ptr(), name.len() as u32, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), fs.as_mut_ptr(), fs.len() as u32) != 0 {
            d.label = super::util::from_wide_buf(&name);
            d.fs = super::util::from_wide_buf(&fs);
            let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
            if GetDiskFreeSpaceExW(w.as_ptr(), &mut avail, &mut total, &mut free) != 0 {
                d.total = total;
                d.free = free;
                d.ready = true;
            }
        }
        Some(d)
    }
}

/// Gốc ổ, thư mục hệ thống, hồ sơ người dùng… – chỉ so chuỗi, dùng cho nơi chứa log, thư mục cài và Dọn dẹp.
/// Lệnh xoá dùng `delete_blocked` (rộng hơn, xét cả tên thật trên đĩa).
pub fn protected(path: &str) -> bool {
    // Windows bỏ dấu chấm và khoảng trắng ở cuối mỗi phần: "C:\Windows " là C:\Windows
    let p = path.split('\\').map(|c| c.trim_end_matches(['.', ' '])).collect::<Vec<_>>().join("\\").trim_end_matches('\\').to_lowercase();
    if p.len() <= 2 {
        return true; // "c:" = gốc ổ
    }
    let env = |k: &str| std::env::var(k).unwrap_or_default().trim_end_matches('\\').to_lowercase();
    let sys = env("SystemRoot");
    let drive = sys.get(..2).unwrap_or("c:").to_owned();
    let mut list = vec![
        sys.clone(),
        env("ProgramFiles"),
        env("ProgramFiles(x86)"),
        env("ProgramData"),
        env("USERPROFILE"),
        format!("{drive}\\users"),
        format!("{drive}\\program files"),
        format!("{drive}\\program files (x86)"),
        format!("{drive}\\programdata"),
        format!("{drive}\\windows"),
        format!("{drive}\\system volume information"),
        format!("{drive}\\recovery"),
        format!("{drive}\\boot"),
    ];
    list.extend(["OneDrive", "OneDriveConsumer", "OneDriveCommercial"].map(env));
    list.retain(|s| !s.is_empty());
    list.contains(&p) || (!sys.is_empty() && p.starts_with(&(sys + "\\system32")))
}

/// Thư mục trong %SystemRoot% mà người dùng được dọn (chính nó và mọi thứ bên trong).
const WINDOWS_CLEANABLE: &[&str] = &[
    "temp",
    r"softwaredistribution\download",
    r"serviceprofiles\networkservice\appdata\local\microsoft\windows\deliveryoptimization\cache",
    "minidump",
    "livekernelreports",
    "logs",
    "memory.dmp",
];
/// Phần của một bản Windows khác, trong `X:\Windows` của ổ đó (máy cài hai Windows, ổ cũ gắn thêm). Chỉ các tên này: người dùng cũng
/// hay tự đặt tên thư mục là "Windows".
const OTHER_WINDOWS: &[&str] = &["system32", "syswow64", "winsxs", "servicing", "systemapps", "systemresources", "microsoft.net", "assembly", "installer"];
/// Thư mục của Windows trong mọi hồ sơ: không xoá chính nó, vẫn xoá được thứ bên trong.
const PROFILE_ROOTS: &[&str] = &[
    "appdata",
    r"appdata\local",
    r"appdata\locallow",
    r"appdata\roaming",
    r"appdata\local\microsoft",
    r"appdata\roaming\microsoft",
    r"appdata\local\packages",
    r"appdata\local\programs",
];
const PERSONAL: &[&str] = &["documents", "desktop", "downloads", "pictures", "music", "videos"];
const DRIVE_FILES: &[&str] = &["pagefile.sys", "hiberfil.sys", "swapfile.sys", "bootmgr", "bootnxt", "boot", "efi", "recovery", "system volume information", "$recycle.bin", "$winreagent", "config.msi"];

/// Cổng chung cho MỌI lệnh xoá (trang Ổ cứng, đề xuất của AI, phần còn sót, menu chuột phải). Xét cả cách viết đã chuẩn hoá
/// (/, ., .., dấu chấm cuối, \\?\) lẫn tên thật trên đĩa (tên 8.3, liên kết ở thư mục cha). Không xét được thì chặn.
/// Có hỏi ổ đĩa: gọi trên luồng nền.
pub fn delete_blocked(path: &str) -> bool {
    if path.contains('\0') {
        return true; // Windows cắt tên ở ký tự này
    }
    let Some(n) = exact_abs(path) else { return true };
    if odd_name(&n) {
        return true; // lệnh xoá của Windows sẽ hiểu thành mục khác
    }
    let p = n.strip_prefix(r"\\?\").or_else(|| n.strip_prefix(r"\\.\")).unwrap_or(&n);
    if p.contains(['*', '?']) {
        return true; // SHFileOperation hiểu là mẫu tên: xoá nhiều hơn một mục
    }
    let unc = p.strip_prefix(r"UNC\").or_else(|| p.strip_prefix(r"\\"));
    if let Some(rest) = unc {
        // gốc chia sẻ, hoặc chia sẻ quản trị (\\máy\C$) có thể trỏ về chính ổ hệ thống
        let mut parts = rest.split('\\').filter(|s| !s.is_empty());
        let share = parts.nth(1).unwrap_or("$");
        return share.ends_with('$') || parts.next().is_none();
    }
    let Ok(abs) = std::path::absolute(p) else { return true };
    let abs = abs.to_string_lossy().into_owned();
    if blocked_spelling(&abs) {
        return true;
    }
    match real_name(&abs) {
        Some(r) => blocked_spelling(&r),
        // có trên ổ hệ thống mà không đọc được tên thật (không đủ quyền) -> chặn; ổ khác có thể là ổ ảo không hỗ trợ
        None => {
            let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
            abs.get(..2).is_some_and(|d| d.eq_ignore_ascii_case(&sys)) && std::fs::symlink_metadata(&abs).is_ok()
        }
    }
}

/// Xoá được nhưng nên xem kỹ: khoá yml của lời nhắc (popup đề xuất của AI không tích sẵn các mục này). Chỉ so chuỗi.
/// `cloud` = `cloud_roots()`.
pub fn delete_warning(path: &str, cloud: &[String]) -> Option<&'static str> {
    let l = normalize_abs(path)?.to_lowercase();
    if in_cloud(&l, cloud) {
        return Some("du.warn.cloud");
    }
    let parts: Vec<&str> = l.get(3..)?.split('\\').collect();
    match parts.as_slice() {
        ["program files" | "program files (x86)" | "programdata", _] | ["users", _, "appdata", "local", "programs", _] => Some("du.warn.program"),
        ["users", _, d, ..] if PERSONAL.contains(d) || d.starts_with("onedrive") => Some("du.warn.personal"),
        _ => None,
    }
}

/// Tên dài của từng thành phần (`NGUYEN~1` -> `Nguyen Van A`); không đổi liên kết. Không đọc được thì trả nguyên văn.
pub(super) fn long_name(p: &str) -> String {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetLongPathNameW;
    let w: Vec<u16> = p.encode_utf16().chain([0]).collect();
    let mut buf = vec![0u16; 32_768];
    let n = unsafe { GetLongPathNameW(PCWSTR(w.as_ptr()), Some(&mut buf)) } as usize;
    if n > 0 && n < buf.len() { String::from_utf16_lossy(&buf[..n]) } else { p.to_owned() }
}

/// Tên thật của một mục: thư mục cha theo đường dẫn thật (liên kết -> đích, 8.3 -> tên dài) + tên dài của chính nó
/// (không đi theo liên kết nếu mục đó là liên kết: xoá liên kết là hợp lệ).
fn real_name(p: &str) -> Option<String> {
    let long = long_name(p);
    let path = std::path::Path::new(&long);
    let parent = std::fs::canonicalize(path.parent()?).ok()?;
    let parent = parent.to_string_lossy();
    let parent = parent.strip_prefix(r"\\?\").unwrap_or(&parent).trim_end_matches('\\').to_owned();
    Some(format!("{parent}\\{}", path.file_name()?.to_string_lossy()))
}

fn blocked_spelling(p: &str) -> bool {
    let l = p.trim_end_matches('\\').to_lowercase();
    blocked_path(&l) || cloud_roots().contains(&l)
}

/// Hồ sơ của các tài khoản nằm ngoài `X:\Users` (vd. đã dời sang ổ khác), chữ thường. Đọc một lần.
fn moved_profiles() -> &'static [String] {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
    static DIRS: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| {
        let mut v = vec![std::env::var("USERPROFILE").unwrap_or_default()];
        if let Ok(k) = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList", KEY_READ) {
            let people = super::util::reg_keys(&k).into_iter().filter(|s| s.starts_with("S-1-5-21-") || s.starts_with("S-1-12-1-"));
            v.extend(people.filter_map(|s| k.open_subkey_with_flags(s, KEY_READ).ok()?.get_value::<String, _>("ProfileImagePath").ok()).map(|p| super::util::expand_env(&p)));
        }
        let mut v: Vec<String> = v.iter().filter_map(|p| normalize_abs(p)).map(|p| p.trim_end_matches('\\').to_lowercase()).filter(|p| p.len() > 3).collect();
        v.retain(|p| p.get(3..).and_then(|r| r.strip_prefix(r"users\")).is_none_or(|r| r.contains('\\')));
        v.sort_unstable();
        v.dedup();
        v
    });
    &DIRS
}

/// Phần chỉ so chuỗi của `blocked_spelling` (chữ thường, không `\` cuối): đủ rẻ để đánh dấu từng dòng của một danh sách.
fn blocked_path(l: &str) -> bool {
    blocked_with(l, moved_profiles())
}

/// Thư mục trong một hồ sơ tài khoản (phần sau tên tài khoản) mà app không xoá.
fn profile_dir(sub: &[&str]) -> bool {
    match sub {
        [one] if PERSONAL.contains(one) || one.starts_with("onedrive") => true,
        [cloud, one] if cloud.starts_with("onedrive") && PERSONAL.contains(one) => true,
        _ => PROFILE_ROOTS.contains(&sub.join("\\").as_str()),
    }
}

fn blocked_with(l: &str, moved: &[String]) -> bool {
    if l.len() <= 2 {
        return true; // gốc ổ
    }
    let env = |k: &str| std::env::var(k).unwrap_or_default().trim_end_matches('\\').to_lowercase();
    let within = |dir: &str| l == dir || l.strip_prefix(dir).is_some_and(|r| r.starts_with('\\'));
    let sys = env("SystemRoot");
    if !sys.is_empty() && within(&sys) {
        return !WINDOWS_CLEANABLE.iter().any(|c| within(&format!("{sys}\\{c}")));
    }
    for p in moved {
        if let Some(sub) = l.strip_prefix(p.as_str()).and_then(|r| r.strip_prefix('\\')) {
            return profile_dir(&sub.split('\\').collect::<Vec<_>>());
        }
        if p == l || p.strip_prefix(l).is_some_and(|r| r.starts_with('\\')) {
            return true; // chính hồ sơ, hoặc thư mục chứa nó
        }
    }
    let Some(rest) = l.get(3..) else { return true };
    let parts: Vec<&str> = rest.split('\\').collect();
    match parts.as_slice() {
        [one] => DRIVE_FILES.contains(one) || matches!(*one, "users" | "windows" | "program files" | "program files (x86)" | "programdata"),
        ["users", _] => true,
        ["users", _, sub @ ..] => profile_dir(sub),
        ["windows", one, ..] => OTHER_WINDOWS.contains(one),
        ["program files" | "program files (x86)", "windowsapps" | "common files" | "modifiablewindowsapps", ..] => parts.len() == 2 || parts[1] == "windowsapps",
        ["programdata", "microsoft" | "package cache", ..] => parts.len() == 2 || parts[1] == "package cache",
        ["system volume information" | "recovery" | "boot" | "efi", ..] => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_list_for_the_picker() {
        let dir = tmp("pick");
        std::fs::create_dir_all(dir.join("Ảnh")).unwrap();
        std::fs::write(dir.join("x.txt"), b"").unwrap();
        let r = subfolders(&format!("{}\\.\\", dir.display())).unwrap();
        assert_eq!((r.path.as_str(), r.dirs.as_slice()), (dir.to_str().unwrap(), &["Ảnh".to_owned()][..]));
        assert_eq!(r.parent.as_deref(), dir.parent().and_then(|p| p.to_str()));
        assert!(subfolders("abc").is_err() && subfolders(dir.join("khong-co").to_str().unwrap()).is_err());
        assert!(subfolders(&std::env::var("SystemRoot").unwrap()[..3]).unwrap().parent.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn delete_guard() {
        let sys = std::env::var("SystemRoot").unwrap();
        let prof = std::env::var("USERPROFILE").unwrap();
        let sd = &sys[..2];
        for p in [
            sys.clone(), format!("{sys}."), format!("{sys}\\."), format!(r"\\?\{sys}"), format!(r"\\.\{sys}"), sys.replace('\\', "/"), format!("{sd}\\.\\Windows"),
            format!("{sys}\\System32"), format!("{sys}\\SysWOW64"), format!("{sys}\\Installer"), format!("{sys}\\Installer\\abc.msi"), format!("{sys}\\WinSxS"), format!("{sys}\\Fonts"),
            format!("{sys}\\Temp\\..\\System32"), r"\\localhost\C$\Windows".into(), r"\\server\share".into(),
            format!("{sd}\\"), format!("{sd}\\Users"), prof.clone(), format!("{sd}\\Users\\Public"), format!("{sd}\\Users\\Default"), format!("{sd}\\Users\\Other"),
            format!("{prof}\\AppData"), format!("{prof}\\AppData\\Local"), format!("{prof}\\AppData\\Roaming"), format!("{prof}\\Documents"), format!("{prof}\\Desktop\\"),
            format!("{sd}\\Program Files"), format!("{sd}\\PROGRA~1"), format!("{sd}\\PROGRA~2"), format!("{sd}\\Program Files\\Common Files"), format!("{sd}\\Program Files\\WindowsApps\\Any_1.0_x64__8wekyb3d8bbwe"),
            format!("{sd}\\ProgramData"), format!("{sd}\\ProgramData\\Microsoft"), format!("{sd}\\ProgramData\\Package Cache\\x"), format!("{sd}\\pagefile.sys"), format!("{sd}\\bootmgr"), "relative".into(), String::new(),
            format!("{prof}\\OneDrive - Contoso"), format!("{prof}\\OneDrive\\Documents"), format!("{sd}\\Recovery\\WindowsRE"), format!("{prof}\\Downloads\\*"), r"D:\Windows".into(),
            r"D:\Windows\System32".into(), r"D:\Windows\WinSxS\x".into(), "D:\\Games\0x".into(),
        ] {
            assert!(delete_blocked(&p), "phải chặn: {p}");
        }
        for p in [
            format!("{prof}\\Documents\\old"), format!("{prof}\\Downloads\\x.iso"), format!("{prof}\\AppData\\Local\\Temp"), format!("{prof}\\AppData\\Roaming\\discord"), format!("{prof}\\.cache"),
            format!("{sys}\\Temp"), format!("{sys}\\Temp\\x.tmp"), format!("{sys}\\SoftwareDistribution\\Download"), format!("{sys}\\Minidump"), format!("{sys}\\LiveKernelReports"),
            format!("{sys}\\ServiceProfiles\\NetworkService\\AppData\\Local\\Microsoft\\Windows\\DeliveryOptimization\\Cache"), format!("{sd}\\Windows.old"), format!("{prof}\\OneDrive\\Documents\\x"),
            format!("{sd}\\Program Files\\7-Zip"), format!("{sd}\\ProgramData\\SomeApp"), r"D:\Windows.old.bak".into(), r"D:\Phần mềm\cũ".into(), r"D:\Games".into(), r"D:\Windows\ISO".into(), r"\\server\share\old".into(),
        ] {
            assert!(!delete_blocked(&p), "không được chặn: {p}");
        }
        // liên kết ở giữa đường dẫn trỏ vào Windows: xét theo tên thật; xoá chính liên kết thì được
        let dir = tmp("guard");
        let link = dir.join("link");
        if std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&sys).output().is_ok_and(|o| o.status.success()) {
            assert!(delete_blocked(&link.join("System32").to_string_lossy()) && delete_blocked(&link.join("Fonts").to_string_lossy()));
            assert!(!delete_blocked(&link.to_string_lossy()));
            std::fs::remove_dir(&link).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_moved_profile_is_guarded_like_one_in_users() {
        let moved = [r"d:\home\lan".to_string()];
        for p in [r"d:\home\lan", r"d:\home", r"d:\home\lan\documents", r"d:\home\lan\appdata\local", r"d:\home\lan\onedrive - x"] {
            assert!(blocked_with(p, &moved) && !blocked_with(p, &[]), "{p}");
        }
        for p in [r"d:\home\lan\documents\cũ", r"d:\home\lan\appdata\local\temp", r"d:\home\minh", r"d:\homes", r"d:\home\lan2"] {
            assert!(!blocked_with(p, &moved), "{p}");
        }
        assert!(moved_profiles().iter().all(|p| !p.contains(r":\users\") || p.matches('\\').count() > 2));
    }

    #[test]
    fn delete_warnings() {
        let cloud = [r"c:\users\a\dropbox".to_string()];
        assert_eq!(delete_warning(r"C:\Program Files\7-Zip", &cloud), Some("du.warn.program"));
        assert_eq!(delete_warning(r"C:\Users\A\AppData\Local\Programs\Code", &cloud), Some("du.warn.program"));
        assert_eq!(delete_warning(r"C:\Users\A\Documents\cũ\x", &cloud), Some("du.warn.personal"));
        assert_eq!(delete_warning(r"C:\Users\A\Dropbox\ảnh", &cloud), Some("du.warn.cloud"));
        assert_eq!(delete_warning(r"C:\Users\A\Dropbox2\ảnh", &cloud), None);
        for p in [r"C:\Program Files\7-Zip\Lang", r"C:\Users\A\AppData\Local\Temp", r"D:\Games\cũ", r"C:\Users\A\.cache"] {
            assert_eq!(delete_warning(p, &cloud), None, "{p}");
        }
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("fomeg-du-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn wait(s: &Scan) {
        let t = Instant::now();
        while !s.is_done() {
            assert!(t.elapsed().as_secs() < 600, "quét quá lâu");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn sums_sizes_and_forgets() {
        let root = tmp("sum");
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::create_dir_all(root.join("c")).unwrap();
        std::fs::write(root.join("top.bin"), vec![0u8; 1000]).unwrap();
        std::fs::write(root.join("a/x.bin"), vec![0u8; 3000]).unwrap();
        std::fs::write(root.join("a/b/y.bin"), vec![0u8; 5000]).unwrap();
        std::fs::write(root.join("c/z.bin"), vec![0u8; 200]).unwrap();
        let s = Scan::start(1, root.to_str().unwrap()).unwrap();
        wait(&s);
        let r = s.children(0, "size", true, 100).unwrap();
        assert!(r.node.done);
        assert_eq!((r.node.size, r.node.files, r.node.dirs, r.node.own_files), (9200, 4, 3, 1));
        assert_eq!(r.children.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        assert_eq!(r.children[0].size, 8000);
        let a = r.children[0].id;
        let p = s.progress();
        assert_eq!((p.files, p.dirs, p.bytes, p.done), (4, 4, 9200, true));
        // top-k
        let k = s.children(0, "size", true, 1).unwrap();
        assert_eq!((k.children.len(), k.more), (1, 1));
        // xoá nhánh "a" khỏi cây
        s.forget(a);
        let r = s.children(0, "size", true, 100).unwrap();
        assert_eq!((r.node.size, r.node.files, r.node.dirs), (1200, 2, 1));
        s.forget_file(0, 1000, 0);
        assert_eq!(s.children(0, "size", true, 100).unwrap().node.size, 200);
        // tệp trực tiếp
        let f = list_files(root.join("a").to_str().unwrap(), 10).unwrap();
        assert_eq!((f.total, f.items[0].name.as_str(), f.items[0].size), (1, "x.bin", 3000));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Một thư mục làm sập luồng quét: chỉ nó không có số liệu, phần còn lại vẫn quét hết và lần quét vẫn báo xong.
    #[test]
    fn a_folder_that_crashes_a_worker_does_not_hang_the_scan() {
        let root = tmp("sap");
        for i in 0..12 {
            std::fs::create_dir_all(root.join(format!("{i}/con"))).unwrap();
            std::fs::write(root.join(format!("{i}/con/x.bin")), vec![0u8; 100]).unwrap();
            std::fs::create_dir_all(root.join(format!("{i}/{CRASH_DIR}"))).unwrap();
        }
        let s = Scan::start(1, root.to_str().unwrap()).unwrap();
        let t = Instant::now();
        while !s.is_done() {
            assert!(t.elapsed().as_secs() < 20, "lần quét bị treo");
            std::thread::sleep(Duration::from_millis(5));
        }
        let r = s.children(0, "size", true, 100).unwrap();
        assert!(r.node.done && r.children.iter().all(|c| c.done), "không thư mục nào còn ở trạng thái đang đo");
        assert_eq!((r.node.size, r.node.files, s.progress().errors), (1200, 12, 12));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Mọi thư mục của cây: (đường dẫn, size, alloc, tệp, thư mục con), sắp theo đường dẫn.
    fn snapshot(s: &Scan) -> Vec<(String, u64, u64, u64, u32)> {
        fn walk(s: &Scan, id: u32, out: &mut Vec<(String, u64, u64, u64, u32)>) {
            let r = s.children(id, "name", false, 10_000).unwrap();
            out.push((r.path, r.node.size, r.node.alloc, r.node.files, r.node.dirs));
            for c in r.children {
                walk(s, c.id, out);
            }
        }
        let mut v = Vec::new();
        walk(s, 0, &mut v);
        // danh sách tệp lớn nhất cũng phải đúng như quét lại từ đầu
        v.extend(s.biggest(100).files.into_iter().map(|f| (format!("tệp {}", f.path), f.size, f.alloc, 0, 0)));
        v.sort();
        v
    }

    fn big(dir: u32, name: &str, alloc: u64) -> BigFile {
        BigFile { dir, name: name.into(), size: alloc, alloc, mtime: 0, links: Vec::new() }
    }

    /// Giữ số mục cố định mà vẫn đúng: thiếu tệp nào thì tệp đó không lớn hơn tệp nào đang có, kể cả khi nhiều tệp bằng nhau.
    #[test]
    fn the_largest_files_stay_right_with_a_fixed_size() {
        let names = |b: &Big| {
            let mut v: Vec<_> = b.v.iter().map(|f| f.alloc).collect();
            v.sort_unstable_by_key(|a| std::cmp::Reverse(*a));
            v
        };
        let mut seed = 7u64;
        let all: Vec<u64> = (0..1000).map(|_| { seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1); seed >> 54 }).collect();
        let mut sorted = all.clone();
        sorted.sort_unstable_by_key(|a| std::cmp::Reverse(*a));
        // chia cho ba luồng rồi gộp
        let mut total = Big::new(20, 0);
        for part in all.chunks(400) {
            let mut b = Big::new(20, 0);
            part.iter().for_each(|&a| b.push(big(0, "x", a)));
            assert!(b.v.len() < 40);
            total.merge(b);
        }
        assert!(total.v.len() >= 20 && total.v.len() < 40);
        assert_eq!(names(&total), sorted[..total.v.len()]);
        let mut same = Big::new(20, 0);
        (0..500).for_each(|_| same.push(big(0, "x", 9)));
        assert!(same.v.len() >= 20 && !same.wants(9) && same.wants(10));
        // tệp 0 byte trên đĩa (chỉ có trên mạng, nằm gọn trong bản ghi) không bao giờ vào
        let mut none = Big::default();
        none.push(big(0, "x", 0));
        assert!(none.v.is_empty());
    }

    #[test]
    fn largest_files_rank_by_space_on_disk_and_lock_what_windows_owns() {
        let s = Scan::idle(1, r"C:\".into(), Mft::No, Vec::new());
        {
            let mut t = lock(&s.tree);
            let games = t.add(0, "Games", 0, 0);
            let win = t.add(0, "Windows", 0, 0);
            t.big.v = vec![big(games, "a.pak", 50), big(0, "pagefile.sys", 70), big(win, "x.dll", 60), big(games, "b.pak", 80)];
            t.big.v[0].size = 9000; // tệp thưa: ghi lớn mà chiếm ít
        }
        let v = s.biggest(3);
        assert_eq!(v.over, 0);
        let got: Vec<_> = v.files.iter().map(|f| (f.path.as_str(), f.locked)).collect();
        assert_eq!(got, [(r"C:\Games\b.pak", false), (r"C:\pagefile.sys", true), (r"C:\Windows\x.dll", true)]);
        // tệp nhiều tên mà một tên bị xoá: thư mục có tệp dùng chung thì lần đọc lại không thêm tên lạ
        let mut t = lock(&s.tree);
        let games = t.find(r"C:\", r"C:\Games").unwrap();
        t.shared.insert(games, Shared::default());
        let again = |names: &[&str]| Big { v: names.iter().map(|n| big(games, n, 90)).collect(), ..Big::default() };
        t.renew_big(games, true, again(&["b.pak", "same-file-other-name.pak"]));
        assert_eq!(t.big.v.iter().filter(|f| f.dir == games).map(|f| &*f.name).collect::<Vec<_>>(), ["b.pak"]);
        t.shared.clear();
        t.renew_big(games, true, again(&["b.pak", "new.pak"]));
        assert_eq!(t.big.v.iter().filter(|f| f.dir == games).count(), 2);
        drop(t);
        s.forget(games);
        lock(&s.tree).big.cut = 40;
        let v = s.biggest(9);
        assert_eq!((v.files.len(), v.over), (2, 40), "thiếu thì nói chỉ biết tệp lớn hơn bao nhiêu");
    }

    fn fresh(root: &std::path::Path) -> Arc<Scan> {
        let s = Scan::start(2, root.to_str().unwrap()).unwrap();
        wait(&s);
        s
    }

    #[test]
    fn delete_updates_only_the_affected_nodes_like_a_rescan() {
        let root = tmp("after-delete");
        let rp = root.to_str().unwrap().to_owned();
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::create_dir_all(root.join("c/d")).unwrap();
        std::fs::write(root.join("top.bin"), vec![0u8; 1000]).unwrap();
        std::fs::write(root.join("a/x.bin"), vec![0u8; 3000]).unwrap();
        std::fs::write(root.join("a/x2.bin"), vec![0u8; 50]).unwrap();
        std::fs::write(root.join("a/b/y.bin"), vec![0u8; 5000]).unwrap();
        std::fs::write(root.join("a/b/keep.bin"), vec![0u8; 700]).unwrap();
        std::fs::write(root.join("c/z.bin"), vec![0u8; 200]).unwrap();
        std::fs::write(root.join("c/d/w.bin"), vec![0u8; 4100]).unwrap();
        let s = Scan::start(1, &rp).unwrap();
        wait(&s);
        assert_eq!(snapshot(&s), snapshot(&fresh(&root)));
        assert_eq!(parent_path(r"C:\a.txt").as_deref(), Some(r"C:\"));
        assert_eq!(parent_path(r"C:\a\b").as_deref(), Some(r"C:\a"));

        // 1) tệp: kích thước đã đổi từ lúc quét (x.bin 3000 -> 9000, x2.bin 50 -> 80) rồi xoá x.bin: số liệu phải khớp
        // đĩa (đọc lại tệp của thư mục cha), không phải "trừ 9000 khỏi số cũ 3000"
        let f = format!(r"{rp}\a\x.bin");
        let info = entry_info(&f).unwrap();
        assert!(!info.is_dir && info.size == 3000 && info.alloc >= 3000, "{info:?}");
        std::fs::write(&f, vec![0u8; 9000]).unwrap();
        std::fs::write(root.join("a/x2.bin"), vec![0u8; 80]).unwrap();
        std::fs::remove_file(&f).unwrap();
        assert_eq!(s.after_delete(&f, &info), Some(SyncResult::Updated));
        assert_eq!(snapshot(&s), snapshot(&fresh(&root)));
        // tệp chưa xoá được thì không đổi
        let top = format!(r"{rp}\top.bin");
        assert_eq!(s.after_delete(&top, &entry_info(&top).unwrap()), None);

        // 2) thư mục xoá một phần (y.bin đi, keep.bin còn; thêm nhánh mới trong lúc đó): chỉ đo lại "a"
        let a = format!(r"{rp}\a");
        let a_info = entry_info(&a).unwrap();
        assert!(a_info.is_dir);
        let old_b = s.find(&format!(r"{rp}\a\b")).unwrap();
        std::fs::remove_file(root.join("a/b/y.bin")).unwrap();
        std::fs::create_dir_all(root.join("a/n/m")).unwrap();
        std::fs::write(root.join("a/n/m/q.bin"), vec![0u8; 123]).unwrap();
        assert_eq!(s.after_delete(&a, &a_info), Some(SyncResult::Updated));
        assert_eq!(snapshot(&s), snapshot(&fresh(&root)));
        // "b" vẫn còn trên đĩa nên GIỮ nguyên id (đồng bộ tại chỗ); chỉ "n" và "n\m" là nút mới
        assert!(s.children(old_b, "size", true, 10).is_some(), "nút còn lại giữ id");
        let a_id = s.find(&a).unwrap();
        let r = s.children(a_id, "size", true, 10).unwrap();
        assert!(r.node.done && r.children.len() == 2);
        // xoá một phần lặp lại nhiều lần (không có thư mục mới): số nút của cây không tăng
        let len = lock(&s.tree).len;
        for i in 0..5 {
            std::fs::write(root.join(format!("a/b/tmp{i}.bin")), vec![0u8; 10]).unwrap();
            std::fs::remove_file(root.join(format!("a/b/tmp{i}.bin"))).unwrap();
            assert_eq!(s.after_delete(&a, &a_info), Some(SyncResult::Updated));
            assert_eq!(lock(&s.tree).len, len, "lần {i}: cây không được cấp thêm nút");
        }
        assert_eq!(snapshot(&s), snapshot(&fresh(&root)));
        // thư mục con biến mất khỏi đĩa: gỡ khỏi danh sách con, không cấp nút mới
        std::fs::remove_dir_all(root.join("a/n")).unwrap();
        assert_eq!(s.after_delete(&a, &a_info), Some(SyncResult::Updated));
        assert_eq!(lock(&s.tree).len, len);
        assert_eq!(s.children(a_id, "size", true, 10).unwrap().children.len(), 1);
        assert_eq!(snapshot(&s), snapshot(&fresh(&root)));
        // tạo lại "n": đúng hai nút mới (n, m)
        std::fs::create_dir_all(root.join("a/n/m")).unwrap();
        std::fs::write(root.join("a/n/m/q.bin"), vec![0u8; 123]).unwrap();
        assert_eq!(s.after_delete(&a, &a_info), Some(SyncResult::Updated));
        assert_eq!(lock(&s.tree).len, len + 2);
        assert_eq!(snapshot(&s), snapshot(&fresh(&root)));

        // 3) thư mục xoá hẳn
        let c = format!(r"{rp}\c");
        let c_info = entry_info(&c).unwrap();
        std::fs::remove_dir_all(root.join("c")).unwrap();
        assert_eq!(s.after_delete(&c, &c_info), Some(SyncResult::Gone));
        assert_eq!(snapshot(&s), snapshot(&fresh(&root)));
        // bộ đếm của dòng trạng thái khớp một lần quét mới
        let (p, q) = (s.progress(), fresh(&root).progress());
        assert_eq!((p.files, p.dirs, p.bytes), (q.files, q.dirs, q.bytes));
        // đo lại rồi xoá "n" (đã ghép từ cây phụ) vẫn đúng
        let n = format!(r"{rp}\a\n");
        std::fs::remove_dir_all(root.join("a/n")).unwrap();
        // loại mục không biết trước (menu Windows / dọn dẹp): đã mất mà cây có nút thư mục -> gỡ nhánh đó
        assert_eq!(s.sync_path(&n, SYNC_BUDGET), Some(SyncResult::Gone));
        assert_eq!(snapshot(&s), snapshot(&fresh(&root)));
        // thư mục cha chưa được lần quét liệt kê tệp: xoá tệp không đụng gì vào cây (lần quét sẽ đếm đúng)
        let idle = Scan::idle(3, rp.clone(), Mft::No, Vec::new());
        assert_eq!(idle.resync_files(0), SyncResult::Busy);
        let top = format!(r"{rp}\top.bin");
        let top_info = entry_info(&top).unwrap();
        std::fs::remove_file(&top).unwrap();
        assert_eq!(idle.after_delete(&top, &top_info), Some(SyncResult::Busy));
        assert_eq!(lock(&idle.tree).get(0).size, 0);
        // đường dẫn ngoài lần quét: không làm gì
        let outside = format!(r"{}\khong-co\x", std::env::temp_dir().display());
        for is_dir in [true, false] {
            assert_eq!(s.after_delete(&outside, &EntryInfo { is_dir, size: 0, alloc: 0, links: 1 }), None);
        }
        assert_eq!(s.sync_path(&outside, SYNC_BUDGET), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Dừng giữa chừng: thư mục chưa đo vẫn đo lại được, và khi đo xong thì cha của nó cũng xong.
    #[test]
    fn a_stopped_scan_can_measure_the_folders_it_missed() {
        let root = tmp("stopped");
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("top.bin"), vec![0u8; 100]).unwrap();
        std::fs::write(root.join("a/x.bin"), vec![0u8; 3000]).unwrap();
        std::fs::write(root.join("a/b/y.bin"), vec![0u8; 500]).unwrap();
        // gốc đã liệt kê, "a" còn nằm trong hàng đợi lúc bấm Dừng
        let s = Scan::idle(1, root.to_str().unwrap().to_owned(), Mft::No, Vec::new());
        let alloc = entry_info(root.join("top.bin").to_str().unwrap()).unwrap().alloc;
        let a = {
            let mut t = lock(&s.tree);
            t.bubble(0, 100, alloc, 1, 1, false);
            t.big.push(BigFile { size: 100, ..big(0, "top.bin", alloc) });
            t.get_mut(0).flags |= F_LISTED;
            let a = t.add(0, "a", 0, 0);
            t.get_mut(0).left += 1;
            t.finish(0);
            a
        };
        assert_eq!(s.sync_dir(a, SYNC_BUDGET), SyncResult::Busy, "còn đang quét");
        s.stop();
        s.done.store(true, Ordering::Release);
        assert!(!s.children(0, "size", true, 10).unwrap().node.done);
        assert_eq!(s.sync_dir(a, SYNC_BUDGET), SyncResult::Updated);
        assert_eq!(snapshot(&s), snapshot(&fresh(&root)));
        assert!(s.children(0, "size", true, 10).unwrap().node.done);
        s.close();
        assert_eq!(s.sync_dir(a, SYNC_BUDGET), SyncResult::Stale, "đã đóng thì thôi đo");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Cây đọc từ MFT tính tệp có nhiều tên (hard link) một lần. Đo lại một nhánh bằng cách liệt kê không được cộng nó lần nữa.
    #[test]
    fn measuring_again_does_not_count_hard_links_twice() {
        let root = tmp("hard-links");
        for d in ["A", "B/sub"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        std::fs::write(root.join("A/x.bin"), vec![0u8; 50_000]).unwrap();
        std::fs::hard_link(root.join("A/x.bin"), root.join("B/x.bin")).unwrap();
        std::fs::write(root.join("B/own.bin"), vec![0u8; 9000]).unwrap();
        std::fs::write(root.join("B/sub/k.bin"), vec![0u8; 7000]).unwrap();
        let s = fresh(&root);
        let path = |p: &str| root.join(p).to_string_lossy().replace('/', "\\");
        let info = |p: &str| entry_info(&path(p)).unwrap();
        let (b, link) = (s.find(&path("B")).unwrap(), info("B/x.bin"));
        assert_eq!((link.links, info("B/own.bin").links), (2, 1));
        // số liệu như khi đọc từ MFT: x.bin tính ở A
        {
            let mut t = lock(&s.tree);
            t.mft = true;
            t.shared.insert(b, Shared { files: 1, size: link.size, alloc: link.alloc });
            t.bubble_delta(b, -(link.size as i64), -(link.alloc as i64), -1, 0);
        }
        let sizes = || {
            let r = s.children(0, "name", false, 10).unwrap();
            (r.node.size, r.node.files, r.children[1].size, r.children[1].own_files, r.children[1].shared_files)
        };
        assert_eq!(sizes(), (66_000, 3, 16_000, 1, 1));
        assert_eq!(s.sync_dir(b, SYNC_BUDGET), SyncResult::Updated);
        assert_eq!(sizes(), (66_000, 3, 16_000, 1, 1), "đo lại không làm số liệu nhảy");
        let own = info("B/own.bin");
        std::fs::remove_file(root.join("B/own.bin")).unwrap();
        assert_eq!(s.after_delete(&path("B/own.bin"), &own), Some(SyncResult::Updated));
        assert_eq!(sizes(), (57_000, 2, 7000, 0, 1));
        // xoá một trong hai tên: không giải phóng gì
        std::fs::remove_file(root.join("B/x.bin")).unwrap();
        assert_eq!(s.after_delete(&path("B/x.bin"), &link), None);
        assert_eq!(sizes().0, 57_000);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn big_folders_are_known_from_the_last_scan_or_the_profile() {
        let mine = r"C:\Users\Lan";
        for p in [r"C:\Users", r"c:\users\", r"C:\Users\Lan", "C:/Users/lan/"] {
            assert!(is_profiles(p, mine), "{p}");
        }
        for p in [r"C:\", r"C:\Users\Lan\Documents", r"C:\Users\Public", r"D:\Users", ""] {
            assert!(!is_profiles(p, mine), "{p}");
        }
        assert!(!is_profiles(r"C:\", r"C:\Lan") && !is_profiles("", ""));
        let root = tmp("big");
        std::fs::create_dir_all(root.join("A/b")).unwrap();
        let s = fresh(&root);
        let path = |p: &str| root.join(p).to_string_lossy().into_owned();
        assert_eq!(s.mft_is_faster(&path("A")), None, "cây liệt kê: không biết đọc bảng tệp mất bao lâu");
        {
            let mut t = lock(&s.tree);
            t.mft = true;
            let id = t.find(&s.root, &path("A")).unwrap();
            t.get_mut(id).files = 900_000;
        }
        s.elapsed_ms.store(4000, Ordering::Relaxed);
        assert_eq!((s.mft_is_faster(&path("A")), s.mft_is_faster(&path("A/b")), s.mft_is_faster(r"Q:\x")), (Some(true), Some(false), None));
        s.elapsed_ms.store(9000, Ordering::Relaxed);
        assert_eq!(s.mft_is_faster(&path("A")), Some(false));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Đọc bảng tệp từ một thư mục phải cho cùng kết quả với liệt kê, kể cả tệp có tên đầu tiên nằm ngoài và khi đi qua junction.
    #[test]
    fn machine_a_folder_read_from_the_mft_matches_the_listing() {
        if !crate::is_elevated() {
            return eprintln!("bỏ qua: cần quyền Admin");
        }
        // Temp có thể là tên ngắn 8.3
        let base = tmp("mft-folder");
        let root = base.join("gốc");
        std::fs::create_dir_all(root.join("A/sâu/hơn")).unwrap();
        std::fs::create_dir_all(root.join("B")).unwrap();
        for (p, n) in [("ngoai.bin", 30_000), ("gốc/tep.bin", 9000), ("gốc/A/x.bin", 50_000), ("gốc/A/sâu/hơn/y.bin", 70_000)] {
            std::fs::write(base.join(p), vec![1u8; n]).unwrap();
        }
        std::fs::hard_link(base.join("ngoai.bin"), root.join("B/ten-khac.bin")).unwrap();
        // đủ lớn để vào danh sách tệp lớn nhất dù đọc bảng tệp của cả ổ: một ở trong, một có tên đầu tiên ở ngoài
        for (p, n) in [("gốc/A/lon.vhdx", 96 << 20), ("ngoai-lon.bin", 80 << 20)] {
            std::fs::File::create(base.join(p)).unwrap().set_len(n).unwrap();
        }
        std::fs::hard_link(base.join("ngoai-lon.bin"), root.join("B/ten-khac-lon.bin")).unwrap();
        let link = base.join("lối tắt");
        let made = std::process::Command::new("cmd").args(["/d", "/c", "mklink", "/j"]).arg(&link).arg(&root).output().unwrap();
        assert!(made.status.success(), "{made:?}");
        let vol = std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\{}", &base.to_str().unwrap()[..2])).and_then(|v| v.sync_all());
        let run = |p: &std::path::Path| {
            let s = Scan::start_opts(5, p.to_str().unwrap(), Mft::Folder).unwrap();
            wait(&s);
            s
        };
        let (fast, linked) = (run(&root), run(&link));
        let listed = fresh(&root);
        assert!(lock(&fast.tree).mft && lock(&linked.tree).mft, "phải đọc được MFT khi có quyền Admin (ghi đệm: {vol:?})");
        eprintln!("{} ms, liệt kê {} ms", fast.progress().elapsed_ms, listed.progress().elapsed_ms);
        // danh sách tệp lớn chỉ biết từ ngưỡng của cả ổ trở lên
        let over = fast.biggest(usize::MAX).over;
        assert!(over < 80 << 20, "{over}");
        let known = |s: &Scan| snapshot(s).into_iter().filter(|x| !x.0.starts_with("tệp ") || x.2 > over).collect::<Vec<_>>();
        assert_eq!(known(&fast), known(&listed));
        let top: Vec<_> = fast.biggest(2).files.into_iter().map(|f| f.name).collect();
        assert_eq!(top, ["lon.vhdx", "ten-khac-lon.bin"]);
        let total = 159_000 + (176 << 20);
        assert_eq!((fast.progress().files, fast.progress().bytes), (6, total));
        assert_eq!((linked.progress().files, linked.progress().bytes), (6, total));
        std::fs::remove_dir(&link).unwrap();
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// Bản đọc MFT có thể còn thư mục vừa bị xoá: cây mới phải bỏ nó trước khi báo xong.
    #[test]
    fn a_tree_from_the_mft_drops_what_was_just_deleted() {
        let root = tmp("settle");
        std::fs::create_dir_all(root.join("gone")).unwrap();
        std::fs::create_dir_all(root.join("kept")).unwrap();
        std::fs::write(root.join("gone/x.bin"), vec![0u8; 3000]).unwrap();
        let s = fresh(&root);
        std::fs::remove_dir_all(root.join("gone")).unwrap();
        note_deleted(&[root.join("gone").to_string_lossy().into_owned(), r"C:\noi-khac".to_owned()]);
        assert_eq!(s.children(0, "name", false, 10).unwrap().children.len(), 2);
        s.settle();
        assert_eq!(snapshot(&s), snapshot(&fresh(&root)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// `a ` và `a` là hai thư mục khác nhau; các hàm tệp thông thường của Windows coi là một.
    #[test]
    fn names_ending_in_a_space_are_not_taken_for_their_neighbour() {
        let root = tmp("odd");
        let path = |n: &str| format!(r"{}\{n}", root.display());
        for (name, size) in [("a", 10), ("a ", 2000), ("b.", 300)] {
            std::fs::create_dir(verbatim(&path(name))).unwrap();
            std::fs::write(verbatim(&format!(r"{}\x.bin", path(name))), vec![0u8; size]).unwrap();
        }
        let s = fresh(&root);
        let got: Vec<(String, u64)> = s.children(0, "size", true, 10).unwrap().children.into_iter().map(|c| (c.name, c.size)).collect();
        assert_eq!(got, [("a ".into(), 2000), ("b.".into(), 300), ("a".into(), 10)]);
        assert_ne!(s.find(&path("a")), s.find(&path("a ")));
        assert_eq!(fresh(std::path::Path::new(&path("a "))).progress().bytes, 2000, "quét đúng thư mục có khoảng trắng");
        assert!(delete_blocked(&path("a ")) && delete_blocked(&path("b.")) && !delete_blocked(&path("a")));
        let gone = super::super::shell::gone;
        assert!(!gone(&path("b.")) && gone(&path("b")), "không trả lời thay cho mục khác");
        std::fs::remove_dir_all(verbatim(&path("a "))).unwrap();
        assert!(gone(&path("a ")) && !gone(&path("a")));
        assert_eq!(s.sync_path(&path("a "), SYNC_BUDGET), Some(SyncResult::Gone));
        assert_eq!(snapshot(&s), snapshot(&fresh(&root)));
        for p in [r"C:\x\con", r"C:\x\NUL.txt", r"C:\com3", r"C:\x.\y", r"C:\x\..\y", "C:\\a\u{FFFD}b", r"\\?\C:\Windows "] {
            assert!(odd_name(p), "{p}");
        }
        for p in [r"C:\", r"C:\console", r"C:\x\comic", r"C:\.git\a b", r"\\?\C:\a", r"\\may\chung", r"C:\compile\lpt10"] {
            assert!(!odd_name(p), "{p}");
        }
        assert!(protected(&format!("{} ", std::env::var("SystemRoot").unwrap())));
        std::fs::remove_dir_all(verbatim(root.to_str().unwrap())).unwrap();
    }

    #[test]
    fn mapped_drives_hidden_from_an_admin_window_open_by_their_share() {
        let saved = [('Z', r"\\nas\chung\".to_string())];
        let c_only = 1 << 2;
        assert_eq!(saved_drive_path(r"Z:\", c_only, &saved).as_deref(), Some(r"\\nas\chung"));
        assert_eq!(saved_drive_path(r"z:\phim\cũ", c_only, &saved).as_deref(), Some(r"\\nas\chung\phim\cũ"));
        assert_eq!(saved_drive_path(r"Z:\", c_only | 1 << 25, &saved), None, "phiên này thấy ổ đó");
        assert_eq!(saved_drive_path(r"Y:\", c_only, &saved), None);
        assert_eq!(saved_drive_path(r"\\nas\x", c_only, &saved), None);
    }

    /// Thư mục đám mây thật: đăng ký một thư mục tạm với Cloud Files API (cùng cách OneDrive làm), tạo tệp chỉ có trên mạng, rồi gỡ.
    /// Có quyền Admin (máy CI) thì đọc cả ổ bằng MFT nữa.
    #[test]
    fn machine_cloud_folder_is_measured() {
        #[repr(C)]
        struct Registration {
            size: u32,
            name: *const u16,
            version: *const u16,
            identity: *const c_void,
            identity_len: u32,
            file_identity: *const c_void,
            file_identity_len: u32,
            provider: [u32; 4],
        }
        #[repr(C)]
        struct Policies {
            size: u32,
            hydration: [u16; 2],
            population: [u16; 2],
            in_sync: u32,
            hard_link: u32,
            placeholder: u32,
        }
        #[repr(C)]
        struct Placeholder {
            name: *const u16,
            times: [i64; 4],
            attrs: u32,
            _pad: u32,
            size: i64,
            identity: *const c_void,
            identity_len: u32,
            flags: u32,
            result: i32,
            usn: i64,
        }
        #[link(name = "cldapi")]
        unsafe extern "system" {
            fn CfRegisterSyncRoot(path: *const u16, reg: *const Registration, policies: *const Policies, flags: u32) -> i32;
            fn CfUnregisterSyncRoot(path: *const u16) -> i32;
            fn CfCreatePlaceholders(dir: *const u16, list: *mut Placeholder, n: u32, flags: u32, done: *mut u32) -> i32;
        }
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        // đường dẫn thật: %TEMP% có thể là tên ngắn 8.3 (máy CI), cây đọc từ MFT chỉ có tên dài
        let real = std::fs::canonicalize(tmp("cloud")).unwrap();
        let base = std::path::PathBuf::from(real.to_str().unwrap().trim_start_matches(r"\\?\"));
        let root = base.join("Đám mây");
        std::fs::create_dir_all(root.join("Ảnh")).unwrap();
        std::fs::write(root.join("Ảnh/có sẵn.bin"), vec![1u8; 20_000]).unwrap();
        std::fs::create_dir_all(base.join("thường")).unwrap();
        std::fs::write(base.join("thường/x.bin"), vec![1u8; 30_000]).unwrap();
        std::fs::hard_link(base.join("thường/x.bin"), base.join("tên khác.bin")).unwrap();
        let (wroot, name, id) = (wide(root.to_str().unwrap()), wide("fomeg-test"), *b"fomeg");
        let reg = Registration {
            size: std::mem::size_of::<Registration>() as u32,
            name: name.as_ptr(),
            version: name.as_ptr(),
            identity: std::ptr::null(),
            identity_len: 0,
            file_identity: std::ptr::null(),
            file_identity_len: 0,
            provider: [0x666f_6d65, 1, 2, 3],
        };
        // hydrate đủ khi mở; thư mục luôn có đủ mục con (như OneDrive)
        let policies = Policies { size: std::mem::size_of::<Policies>() as u32, hydration: [2, 0], population: [3, 0], in_sync: 0, hard_link: 0, placeholder: 0 };
        let r = unsafe { CfRegisterSyncRoot(wroot.as_ptr(), &reg, &policies, 0) };
        if r < 0 {
            eprintln!("bỏ qua: máy này không tạo được thư mục đám mây ({r:#x})");
            std::fs::remove_dir_all(&base).unwrap();
            return;
        }
        let file = wide("chỉ trên mạng.bin");
        let mut ph = Placeholder {
            name: file.as_ptr(),
            times: [133_500_000_000_000_000; 4],
            attrs: 0x80,
            _pad: 0,
            size: 5 << 20,
            identity: id.as_ptr().cast(),
            identity_len: id.len() as u32,
            flags: 2,
            result: 0,
            usn: 0,
        };
        let mut done = 0;
        let made = unsafe { CfCreatePlaceholders(wroot.as_ptr(), &mut ph, 1, 0, &mut done) };
        let run = || {
            let s = fresh(&base);
            let node = |p: &str| {
                let id = s.find(&base.join(p).to_string_lossy()).unwrap();
                s.children(id, "name", false, 10).unwrap().node
            };
            let (cloud, pics) = (node("Đám mây"), node("Đám mây/Ảnh"));
            eprintln!("liệt kê: {} B trong {} tệp, đám mây: {}, liên kết: {}", cloud.size, cloud.files, cloud.cloud, cloud.link);
            assert!(!cloud.link && cloud.cloud && !cloud.online && !pics.cloud);
            assert_eq!((cloud.files, pics.size), (2, 20_000));
            assert!(cloud.size < 1 << 20, "tệp chỉ có trên mạng không chiếm 5 MB: {}", cloud.size);
            let files = list_files(root.to_str().unwrap(), 10).unwrap();
            assert_eq!((files.total, files.items[0].online), (1, Some(5 << 20)));
            // đo lại nhánh: thư mục vẫn là thư mục đám mây, số liệu giữ nguyên
            let id = s.find(root.to_str().unwrap()).unwrap();
            assert_eq!(s.sync_dir(id, SYNC_BUDGET), SyncResult::Updated);
            assert_eq!((node("Đám mây").size, node("Đám mây").cloud), (cloud.size, true));
            if crate::is_elevated() {
                let drive = &base.to_str().unwrap()[..3];
                let vol = std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\{}", &drive[..2])).and_then(|v| v.sync_all());
                let s = Scan::start(4, drive).unwrap();
                wait(&s);
                assert!(lock(&s.tree).mft, "phải đọc được MFT khi có quyền Admin (ghi đệm: {vol:?})");
                let node = |p: &std::path::Path| s.find(p.to_str().unwrap()).map(|id| s.children(id, "name", false, 10).unwrap().node);
                let mft = node(&root).expect("thư mục đám mây có trong cây của cả ổ");
                eprintln!("cả ổ: {} B trong {} tệp, đám mây: {}, {} ms", mft.size, mft.files, mft.cloud, s.progress().elapsed_ms);
                assert!(!mft.link && mft.cloud && mft.files == 2 && mft.size < 1 << 20);
                // hai tên ở hai thư mục: tính một lần, thư mục kia ghi là dùng chung
                let (a, b) = (node(&base).unwrap(), node(&base.join("thường")).unwrap());
                assert_eq!((a.own_files + b.own_files, a.shared_files + b.shared_files, a.shared_size + b.shared_size), (1, 1, 30_000));
            }
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
        unsafe { CfUnregisterSyncRoot(wroot.as_ptr()) };
        std::fs::remove_dir_all(&base).unwrap();
        assert!(made >= 0 && ph.result >= 0, "tạo tệp đám mây: {made:#x} {:#x}", ph.result);
        r.unwrap();
    }

    #[test]
    fn ai_summary_finds_paths_and_stays_short() {
        let root = tmp("ai");
        std::fs::create_dir_all(root.join("Proj/node_modules/x")).unwrap();
        std::fs::create_dir_all(root.join("Proj/src")).unwrap();
        std::fs::write(root.join("Proj/big.iso"), vec![0u8; 7000]).unwrap();
        std::fs::write(root.join("Proj/src/a.rs"), vec![0u8; 100]).unwrap();
        let s = Scan::start(9, root.to_str().unwrap()).unwrap();
        wait(&s);
        let proj = format!("{}\\Proj", root.to_str().unwrap());
        // không phân biệt hoa thường, / hay \ cuối
        let id = s.find(&proj.to_uppercase().replace('\\', "/")).unwrap();
        assert_eq!(s.path_of(id).unwrap(), proj);
        assert!(s.find(&format!("{proj}2")).is_none());
        assert!(s.covers(&proj.to_uppercase()) && s.covers(&s.root) && !s.covers(&format!("{}2", s.root.trim_end_matches('\\'))));
        assert_eq!(s.dir_stats(&proj).unwrap().0, 7100);
        let text = s.ai_summary(Some(&proj));
        assert!(text.contains("đã quét xong") && text.contains("Thư mục đang hỏi") && text.contains("big.iso"), "{text}");
        assert!(text.len() <= SUMMARY_MAX + 4);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn helpers_for_ai() {
        assert_eq!(ym(1_700_000_000), "2023-11");
        assert_eq!(sz((9u64 << 30) + (200 << 20)), "9.2G");
        assert_eq!(num(2_770_000), "2.77M");
        assert_eq!(normalize_abs(r#" "C:/Users/a/Temp/" "#).as_deref(), Some(r"C:\Users\a\Temp"));
        assert_eq!(normalize_abs("C:\\").as_deref(), Some("C:\\"));
        assert!(normalize_abs("Temp").is_none() && normalize_abs("..\\x").is_none() && normalize_abs("C:x").is_none());
        // quy tắc rác khớp từ cuối đường dẫn lên
        let mut t = Tree::default();
        t.add(NONE, "C:\\", 0, 0);
        let u = t.add(0, "Users", 0, 0);
        let a = t.add(u, "A", 0, 0);
        let ad = t.add(a, "AppData", 0, 0);
        let l = t.add(ad, "Local", 0, 0);
        let tp = t.add(l, "Temp", 0, 0);
        assert!(t.ends_with(tp, &["temp", "local", "appdata"]));
        assert!(!t.ends_with(l, &["temp", "local", "appdata"]));
        assert_eq!(t.find("C:\\", r"c:\users\a\appdata\local\temp"), Some(tp));
        // gói npm toàn cục không phải rác (xoá là mất các CLI đã cài)
        let ro = t.add(ad, "Roaming", 0, 0);
        let npm = t.add(ro, "npm", 0, 0);
        let nm = t.add(npm, "node_modules", 0, 0);
        let proj = t.add(a, "proj", 0, 0);
        let pnm = t.add(proj, "node_modules", 0, 0);
        let label = |id: u32| JUNK.iter().find(|(c, _)| t.ends_with(id, c)).map(|x| x.1);
        assert_eq!(label(tp), Some("tệp tạm người dùng"));
        assert_eq!(label(nm), Some(""));
        assert_eq!(label(pnm), Some("thư viện Node, cài lại được"));
    }

    #[test]
    fn progress_fraction_only_while_reading_the_mft() {
        assert_eq!(read_fraction(0, 0, false), None, "liệt kê thư mục: không có thanh tiến độ");
        assert_eq!(read_fraction(8, 2, false), Some(0.25));
        assert_eq!(read_fraction(8, 9, false), Some(1.0));
        assert_eq!(read_fraction(8, 8, true), None, "xong: giao diện hiện kết quả");
        // quét thư mục thường (không phải gốc ổ) không bao giờ có phần trăm
        let dir = tmp("fraction");
        let s = Scan::start(9, &dir.to_string_lossy()).unwrap();
        wait(&s);
        assert!(s.progress().fraction.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn node_stays_small() {
        // mỗi byte ở đây nhân với ~600k thư mục trên một ổ C bình thường
        assert_eq!(std::mem::size_of::<Dir>(), 56);
    }

    #[test]
    fn missing_root_is_an_error_and_protected_paths() {
        // thư mục tạm không tồn tại (không dùng ổ mạng: có thể treo tới hết thời gian chờ của mạng)
        let dir = tmp("missing");
        let missing = Scan::start(2, dir.join("khong-ton-tai").to_str().unwrap()).is_err();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(missing);
        let sys = std::env::var("SystemRoot").unwrap();
        assert!(protected(&sys));
        assert!(protected(r"C:\"));
        assert!(protected(&format!("{sys}\\System32\\drivers")));
        assert!(!protected(r"C:\Users\someone\Downloads\x"));
        assert!(!drives().is_empty());
    }

    /// Đo thật trên ổ hệ thống: `cargo test --release --lib du::tests::scan_system_drive -- --ignored --nocapture`
    #[test]
    #[ignore = "đo thời gian trên ổ thật"]
    fn scan_system_drive() {
        let root = std::env::var("FOMEG_DU_ROOT").or_else(|_| std::env::var("SystemDrive")).unwrap_or("C:".into());
        let s = Scan::start(3, &root).unwrap();
        let mut last = 0;
        while !s.is_done() {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let p = s.progress();
            eprintln!("  {} s: {} thư mục, {} tệp (+{}/s)", p.elapsed_ms / 1000, p.dirs, p.files, p.files - last);
            last = p.files;
        }
        let p = s.progress();
        eprintln!(
            "{root}: {} tệp, {} thư mục, {:.1} GB, {} lỗi, {} ms, cây ≈ {:.1} MB",
            p.files,
            p.dirs,
            p.bytes as f64 / 1e9,
            p.errors,
            p.elapsed_ms,
            s.mem_estimate() as f64 / 1048576.0
        );
        fn dump(s: &Scan, id: u32, depth: usize, max: usize) {
            let r = s.children(id, "size", true, 6).unwrap();
            for c in &r.children {
                if c.size < (1 << 30) { continue; }
                eprintln!("{}{:>8.1} GB {:>8} tệp  {}{}", "    ".repeat(depth), c.size as f64 / 1073741824.0, c.files, c.name, if c.link { " [link]" } else { "" });
                if depth < max { dump(s, c.id, depth + 1, max); }
            }
        }
        dump(&s, 0, 0, std::env::var("FOMEG_DU_DEPTH").ok().and_then(|v| v.parse().ok()).unwrap_or(0));
    }
}

#[cfg(test)]
mod timing {
    #[test]
    #[ignore = "đo"]
    fn time_drives() {
        let t = std::time::Instant::now();
        let d = super::drives();
        eprintln!("drives(): {:?} -> {:?}", t.elapsed(), d.iter().map(|x| (&x.root, x.kind, &x.label, x.ready)).collect::<Vec<_>>());
    }
}


#[cfg(test)]
mod ai_measure {
    /// `cargo test --release --lib du::ai_measure -- --ignored --nocapture`: tóm tắt thật của ổ hệ thống.
    #[test]
    #[ignore = "đo trên ổ thật"]
    fn summary_of_system_drive() {
        let root = std::env::var("SystemDrive").unwrap_or("C:".into());
        let s = super::Scan::start(1, &root).unwrap();
        while !s.is_done() {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        let focus = std::env::var("USERPROFILE").unwrap();
        let t = std::time::Instant::now();
        let text = s.ai_summary(Some(&format!(r"{focus}\AppData\Local")));
        eprintln!("{text}\n--- {} ký tự, {:?}", text.chars().count(), t.elapsed());
    }
}
