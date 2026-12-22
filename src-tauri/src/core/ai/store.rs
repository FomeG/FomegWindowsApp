// Cuộc trò chuyện AI đã lưu ("Giữ cuộc trò chuyện khi đóng app", Cài đặt → Trợ lý AI; tuỳ chọn `no_keep_chats` trong
// ai.json, mặc định bật).
//
// Tệp: mỗi cuộc một tệp `%LOCALAPPDATA%\fomeg-windows-app\chats\<chat_id>.chat` = `FWCHAT1\n` + khối DPAPI (người dùng
// Windows hiện tại, như API key) của JSON `{v, id, title, updated_ms, dropped, turns}`. Ghi nguyên tử (tệp tạm + rename).
// Không có tệp chỉ mục: danh sách giải mã ≤ 20 tệp một lần mỗi lần chạy rồi giữ trong bộ nhớ, chính các lần lưu / xoá
// của app cập nhật nó (app là nơi ghi duy nhất).
//
// Bản lưu KHÔNG BAO GIỜ có phần suy luận: khối thinking / redacted_thinking của Claude, và phần suy luận hay chữ ký của máy
// chủ OpenAI-compatible (`reasoning_content`, `extra_content`…). Anthropic gắn mỗi khối với đúng model và phần đầu cuộc
// trò chuyện, nên cập nhật app (đổi SYSTEM / mô tả tool), đổi ngôn ngữ hay chính việc cắt bớt ở đây sẽ làm chúng hỏng;
// bỏ HẾT thì các khối sau vẫn hợp lệ. Chỉ KEEP_FULL lượt cuối giữ kết quả tool, khối dữ liệu trang và anthropic_raw
// (sau khi khởi động lại cache prompt nguội, cả lịch sử bị tính tiền đủ ở câu hỏi kế tiếp); JSON quá MAX_CHAT_BYTES thì
// bỏ lượt cũ nhất (`dropped`), một lượt không bao giờ bị cắt. Lịch sử trong RAM của phiên đang chạy không bao giờ bị sửa.
//
// Khoá: không bao giờ lấy khoá `Chats::chats` khi đang giữ khoá của store. Mọi thao tác tệp đều có giới hạn (≤ 20 tệp,
// ≤ 8 MiB mỗi tệp, kiểm tra cỡ trước khi đọc vì bản release panic = abort). App chạy quyền Admin ghi / xoá trong thư mục
// người dùng ghi được, nên: thư mục `chats` phải là thư mục thật và được giữ (không cho đổi tên / xoá) suốt mỗi thao
// tác (`pin_dir`); tệp `.chat` được mở chính nó, không đi theo liên kết, và phải là tệp thường (`open_plain`).
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use windows::Win32::Foundation::{ERROR_INVALID_DATA, ERROR_INVALID_PARAMETER};

use super::wire::{answer_blocks, strip_exchange};
use super::{HistoryTurn, Notes, ToolStep, UserMessage};
use crate::core::user_rights;
use crate::tr;

const MAGIC: &[u8] = b"FWCHAT1\n";
/// Đổi tên / kiểu một trường của HistoryTurn, UserMessage, ToolStep = tăng số này.
const FORMAT: u32 = 1;
/// = MAX_SAVED_CHATS (ai.svelte.js)
pub(super) const MAX_CHATS: usize = 20;
/// JSON trước khi mã hoá (cố gắng; một lượt không bao giờ bị cắt).
const MAX_CHAT_BYTES: usize = 512 * 1024;
/// Tệp lớn hơn: để riêng, không đọc.
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// Số lượt cuối giữ tool + khối dữ liệu trang + anthropic_raw.
const KEEP_FULL: usize = 4;
const TITLE_CHARS: usize = 80;
/// Tệp tạm cũ hơn thế là của lần ghi bị ngắt (bản dev và bản cài dùng chung thư mục: tệp mới để yên).
const TMP_STALE: Duration = Duration::from_secs(60);
/// `.chat.bad` (tệp không đọc được, giữ để chẩn đoán) bị xoá sau chừng này.
const BAD_KEEP: Duration = Duration::from_secs(30 * 86_400);
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
// CreateFileW (qua OpenOptionsExt): mở chính liên kết thay vì đích của nó; mở thư mục cần BACKUP_SEMANTICS.
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
const FILE_SHARE_READ: u32 = 0x1;
const FILE_SHARE_WRITE: u32 = 0x2;
const FILE_LIST_DIRECTORY: u32 = 0x1;
const FILE_READ_ATTRIBUTES: u32 = 0x80;
const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
const GENERIC_READ: u32 = 0x8000_0000;
static TMP_ID: AtomicU64 = AtomicU64::new(0);

/// Một dòng của danh sách "Cuộc trò chuyện đã lưu".
#[derive(Serialize, Clone)]
pub struct ChatMeta {
    pub id: String,
    /// Câu hỏi đầu tiên, một dòng, ≤ 80 ký tự.
    pub title: String,
    pub updated_ms: u64,
    pub turns: usize,
}

#[derive(Serialize, Default)]
pub struct ChatList {
    pub chats: Vec<ChatMeta>,
    /// Số cuộc Windows hiện không giải mã được (khoá của tài khoản chưa dùng được): tệp còn nguyên, không nằm trong `chats`.
    pub locked: usize,
}

/// Cuộc trò chuyện mở lại cho giao diện: tin nhắn dựng từ lịch sử của backend (đúng những gì model nhớ).
#[derive(Serialize)]
pub struct ChatView {
    id: String,
    title: String,
    dropped: u32,
    msgs: Vec<MsgView>,
}

impl ChatView {
    pub(super) fn new(id: &str, title: String, dropped: u32, msgs: Vec<MsgView>) -> Self {
        Self {
            id: id.into(),
            title,
            dropped,
            msgs,
        }
    }
}

/// Tin nhắn đúng dạng `msgs` của ai.svelte.js.
#[derive(Serialize)]
#[serde(tag = "role", rename_all = "snake_case")]
pub(super) enum MsgView {
    User {
        text: String,
        disk: bool,
        ports: bool,
        cleanup: bool,
    },
    Assistant {
        text: String,
        stop: String,
        usage: Value,
        tools: Vec<ToolStep>,
        /// lúc trả lời xong (ms), 0 = không rõ
        at: u64,
        #[serde(skip_serializing_if = "Notes::is_empty")]
        notes: Notes,
    },
    Error {
        text: String,
    },
}

/// Dạng ghi (mượn, không chép lịch sử).
#[derive(Serialize)]
struct StoredRef<'a> {
    v: u32,
    id: &'a str,
    title: &'a str,
    updated_ms: u64,
    dropped: u32,
    turns: &'a [HistoryTurn],
}

/// Dạng đọc (phần đầu `v`, `id` đã kiểm tra bằng `Header`).
#[derive(Deserialize)]
struct StoredChat {
    title: String,
    updated_ms: u64,
    #[serde(default)]
    dropped: u32,
    turns: Vec<HistoryTurn>,
}

/// Chỉ những gì danh sách cần (không dựng lịch sử).
#[derive(Deserialize)]
struct StoredMeta {
    title: String,
    updated_ms: u64,
    turns: Vec<IgnoredAny>,
}

#[derive(Deserialize)]
struct Header {
    v: u32,
    #[serde(default)]
    id: String,
}

pub(super) struct Loaded {
    pub turns: Vec<HistoryTurn>,
    pub title: String,
    pub dropped: u32,
    pub updated_ms: u64,
    /// Bản lưu có từ lần chạy trước (lần chạy này chưa ghi nó): cuộc được mở lại sau khi app khởi động lại.
    pub resumed: bool,
}

pub struct ChatStore {
    dir: Option<PathBuf>,
    /// ai.json: đọc lại tuỳ chọn ngay dưới khoá trước mỗi lần ghi.
    config: Option<PathBuf>,
    /// Chỉ bản của app ghi log (tests/*.rs dùng thư viện thường nên log_line ghi vào %LOCALAPPDATA% thật).
    log: bool,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Danh sách đã đọc (mới nhất trước); None = chưa đọc lần nào trong lần chạy này.
    list: Option<Vec<ChatMeta>>,
    /// Cuộc đã mở lại từ đĩa: (tiêu đề gốc, số lượt đã bỏ) để các lần lưu sau giữ nguyên.
    opened: HashMap<String, (String, u32)>,
    /// Cuộc lần chạy này đã ghi: mở lại chúng (đổi qua lại giữa các cuộc) không phải "sau khi khởi động lại".
    saved: HashSet<String>,
    /// Cuộc hiện không giải mã được (`Decoded::Locked`), đã ghi log.
    locked: HashSet<String>,
}

/// io::Write chỉ đếm byte (đo cỡ JSON không cấp phát).
struct ByteCount(usize);

impl Write for ByteCount {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0 += buf.len();
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

enum Decoded<T> {
    Ok(T),
    /// Định dạng của bản app mới hơn: bỏ qua, không đụng tới tệp.
    Newer,
    /// Windows không giải mã được nhưng nội dung không sai (mã lỗi): khoá của tài khoản hiện không dùng được, vd. vừa bị
    /// đặt lại mật khẩu, hoặc tài khoản khác lưu. Có thể đọc lại được sau này nên không đụng tới tệp.
    Locked(i32),
    Bad,
}

impl ChatStore {
    /// Thư mục của người dùng. Chỉ đọc biến môi trường, không có I/O (gọi lúc tạo AppState).
    pub fn user() -> Self {
        let config = super::config_path();
        let dir = config.as_deref().and_then(Path::parent).map(|d| d.join("chats"));
        Self {
            dir,
            config,
            log: true,
            state: Mutex::default(),
        }
    }

    /// Thư mục tuỳ ý (test): không ghi log.
    pub fn at(dir: PathBuf, config: PathBuf) -> Self {
        Self {
            dir: Some(dir),
            config: Some(config),
            log: false,
            state: Mutex::default(),
        }
    }

    pub(super) fn log(&self, msg: &str) {
        if self.log {
            crate::core::util::log_line(msg);
        }
    }

    fn keep(&self) -> bool {
        self.config.as_deref().is_some_and(super::keep_chats_at)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Tiêu đề + số lượt đã bỏ của một cuộc: theo bản đã mở lại, không thì câu hỏi đầu.
    pub(super) fn meta_for(&self, id: &str, first_text: &str) -> (String, u32) {
        self.lock()
            .opened
            .get(id)
            .cloned()
            .unwrap_or_else(|| (title_of(first_text), 0))
    }

    /// Ghi bản lưu của một cuộc (gọi trên luồng nền của ai_send sau mỗi lượt hoàn tất). Ok(false) = không ghi: id lạ,
    /// không có gì để lưu, lượt đã bị huỷ / cuộc đã bị xoá (`reset`) hoặc tuỳ chọn đang tắt.
    pub(super) fn save(&self, id: &str, history: &[HistoryTurn], reset: &AtomicBool) -> Result<bool, String> {
        let Some(dir) = self.dir.as_deref() else {
            return Ok(false);
        };
        if !valid_id(id) || history.is_empty() {
            return Ok(false);
        }
        let (turns, dropped_now) = disk_copy(history);
        let Some(first) = turns.first() else {
            return Ok(false);
        };
        let (title, prior_dropped) = self.meta_for(id, &first.user.text);
        let updated_ms = super::now_ms();
        let stored = StoredRef {
            v: FORMAT,
            id,
            title: &title,
            updated_ms,
            dropped: prior_dropped.saturating_add(dropped_now),
            turns: &turns,
        };
        let mut json = serde_json::to_vec(&stored).map_err(|_| tr!("ai.err.chat_save"))?;
        let blob = super::dpapi(&mut json, true);
        json.fill(0);
        let blob = blob.map_err(|e| {
            self.log(&format!("Không mã hoá được cuộc trò chuyện AI {id}: {e}"));
            tr!("ai.err.chat_save")
        })?;
        let mut bytes = Vec::with_capacity(MAGIC.len() + blob.len());
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&blob);
        if bytes.len() as u64 > MAX_FILE_BYTES {
            // không bao giờ đọc lại được (xem load): thôi không ghi
            self.log(&format!("Cuộc trò chuyện AI {id} quá lớn, không lưu"));
            return Err(tr!("ai.err.chat_save"));
        }

        let mut state = self.lock();
        // kiểm tra lại dưới khoá: cuộc vừa bị xoá / tuỳ chọn vừa tắt thì không được ghi lại tệp
        if reset.load(Ordering::Relaxed) || !self.keep() {
            return Ok(false);
        }
        let pin = make_dir(dir).and_then(|pin| write_atomic(dir, id, &bytes).map(|()| pin));
        let _pin = pin.map_err(|e| {
            self.log(&format!("Không lưu được cuộc trò chuyện AI {id}: {e}"));
            if e.kind() == io::ErrorKind::StorageFull { tr!("ai.err.chat_save_full") } else { tr!("ai.err.chat_save") }
        })?;
        state.locked.remove(id);
        state.saved.insert(id.to_owned());
        if let Some(list) = state.list.as_mut() {
            let meta = ChatMeta {
                id: id.into(),
                title,
                updated_ms,
                turns: turns.len(),
            };
            match list.iter_mut().find(|m| m.id == id) {
                Some(m) => *m = meta,
                None => list.push(meta),
            }
            list.sort_by_key(|m| std::cmp::Reverse(m.updated_ms));
        }
        prune(dir, id, &mut state);
        Ok(true)
    }

    /// Đọc một cuộc đã lưu. Ok(None) = không có / tuỳ chọn tắt / tệp của bản app mới hơn.
    pub(super) fn load(&self, id: &str) -> Result<Option<Loaded>, String> {
        check_id(id)?;
        let Some(dir) = self.dir.as_deref() else {
            return Ok(None);
        };
        if !self.keep() {
            return Ok(None);
        }
        let mut state = self.lock();
        let _pin = match pin_dir(dir) {
            Ok(Some(pin)) => pin,
            Ok(None) => return Ok(None),
            Err(_) => return Err(tr!("ai.err.chat_read")),
        };
        let bytes = match read_capped(&chat_file(dir, id)) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                forget(&mut state, id);
                return Ok(None);
            }
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                self.set_aside(dir, id);
                forget(&mut state, id);
                return Err(tr!("ai.err.chat_unreadable"));
            }
            // tệp đang bị khoá (phần mềm diệt virus…): để yên, thử lại sau
            Err(_) => return Err(tr!("ai.err.chat_read")),
        };
        match decode::<StoredChat>(&bytes, id) {
            Decoded::Ok(chat) if !chat.turns.is_empty() => {
                state.opened.insert(id.into(), (chat.title.clone(), chat.dropped));
                Ok(Some(Loaded {
                    turns: chat.turns,
                    title: chat.title,
                    dropped: chat.dropped,
                    updated_ms: chat.updated_ms,
                    resumed: !state.saved.contains(id),
                }))
            }
            Decoded::Newer => Ok(None),
            Decoded::Locked(code) => {
                forget(&mut state, id);
                self.note_locked(&state.locked, id, code);
                state.locked.insert(id.into());
                Err(tr!("ai.err.chat_locked", code = format!("0x{code:08X}")))
            }
            Decoded::Ok(_) | Decoded::Bad => {
                self.set_aside(dir, id);
                forget(&mut state, id);
                Err(tr!("ai.err.chat_unreadable"))
            }
        }
    }

    /// Danh sách các cuộc đã lưu, mới nhất trước. Lần đầu mỗi lần chạy: giải mã từng tệp (≤ 20), dọn tệp tạm / tệp hỏng
    /// cũ; sau đó lấy từ bộ nhớ.
    pub(super) fn list(&self) -> Result<Vec<ChatMeta>, String> {
        let Some(dir) = self.dir.as_deref() else {
            return Ok(Vec::new());
        };
        if !self.keep() {
            return Ok(Vec::new());
        }
        let mut state = self.lock();
        if let Some(list) = &state.list {
            return Ok(list.clone());
        }
        let _pin = match pin_dir(dir) {
            Ok(Some(pin)) => pin,
            Ok(None) => {
                state.list = Some(Vec::new());
                return Ok(Vec::new());
            }
            Err(_) => return Err(tr!("ai.err.chat_read")),
        };
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                state.list = Some(Vec::new());
                return Ok(Vec::new());
            }
            Err(_) => return Err(tr!("ai.err.chat_read")),
        };
        let now = SystemTime::now();
        let mut list = Vec::new();
        let mut locked = HashSet::new();
        let mut complete = true;
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if is_our_tmp(name) {
                if older_than(&entry, now, TMP_STALE) {
                    let _ = user_rights::remove_file(entry.path());
                }
            } else if name.strip_suffix(".chat.bad").is_some_and(valid_id) {
                if older_than(&entry, now, BAD_KEEP) {
                    let _ = user_rights::remove_file(entry.path());
                }
            } else if let Some(id) = name.strip_suffix(".chat").filter(|id| valid_id(id)) {
                match read_capped(&entry.path()) {
                    Ok(bytes) => match decode::<StoredMeta>(&bytes, id) {
                        Decoded::Ok(meta) => list.push(ChatMeta {
                            id: id.into(),
                            title: meta.title,
                            updated_ms: meta.updated_ms,
                            turns: meta.turns.len(),
                        }),
                        Decoded::Newer => {}
                        Decoded::Locked(code) => {
                            self.note_locked(&state.locked, id, code);
                            locked.insert(id.to_owned());
                        }
                        Decoded::Bad => self.set_aside(dir, id),
                    },
                    Err(e) if e.kind() == io::ErrorKind::InvalidData => self.set_aside(dir, id),
                    // bị khoá tạm: lần này bỏ qua, lần sau đọc lại cả danh sách
                    Err(_) => complete = false,
                }
            }
        }
        list.sort_by_key(|m| std::cmp::Reverse(m.updated_ms));
        state.locked = locked;
        if complete {
            state.list = Some(list.clone());
        }
        Ok(list)
    }

    /// Số cuộc hiện không giải mã được ở lần đọc danh sách gần nhất (gọi sau `list`).
    pub(super) fn locked(&self) -> usize {
        if self.keep() {
            self.lock().locked.len()
        } else {
            0
        }
    }

    /// Ghi log một lần cho mỗi cuộc.
    fn note_locked(&self, known: &HashSet<String>, id: &str, code: i32) {
        if !known.contains(id) {
            self.log(&format!("Cuộc trò chuyện AI {id}: Windows chưa giải mã được (0x{code:08X}), tệp được giữ nguyên"));
        }
    }

    /// Xoá một cuộc đã lưu (+ bản `.chat.bad` của nó). Không có tệp cũng là xong.
    pub(super) fn delete(&self, id: &str) -> Result<(), String> {
        check_id(id)?;
        let Some(dir) = self.dir.as_deref() else {
            return Ok(());
        };
        let mut state = self.lock();
        forget(&mut state, id);
        let _pin = match pin_dir(dir) {
            Ok(Some(pin)) => pin,
            Ok(None) => return Ok(()),
            Err(_) => return Err(tr!("ai.err.chat_delete")),
        };
        let mut ok = true;
        for path in [chat_file(dir, id), bad_file(dir, id)] {
            match user_rights::remove_file(path) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(_) => ok = false,
            }
        }
        if ok {
            state.locked.remove(id);
            Ok(())
        } else {
            state.list = None; // tệp vẫn còn: lần sau đọc lại
            Err(tr!("ai.err.chat_delete"))
        }
    }

    /// Xoá mọi cuộc đã lưu, tệp hỏng, tệp tạm và thư mục `chats` (nếu rỗng). Trả số cuộc đã xoá.
    pub(super) fn delete_all(&self) -> Result<usize, String> {
        let Some(dir) = self.dir.as_deref() else {
            return Ok(0);
        };
        let mut state = self.lock();
        state.opened.clear();
        state.list = Some(Vec::new());
        let pin = match pin_dir(dir) {
            Ok(Some(pin)) => pin,
            Ok(None) => return Ok(0),
            Err(_) => {
                state.list = None;
                return Err(tr!("ai.err.chat_delete"));
            }
        };
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
            Err(_) => {
                state.list = None;
                return Err(tr!("ai.err.chat_delete"));
            }
        };
        let (mut count, mut failed) = (0, false);
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let chat = name.strip_suffix(".chat").is_some_and(valid_id);
            let ours = chat || name.strip_suffix(".chat.bad").is_some_and(valid_id) || is_our_tmp(name);
            if !ours || !entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            match user_rights::remove_file(entry.path()) {
                Ok(()) => count += usize::from(chat),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(_) => failed = true,
            }
        }
        drop(pin); // giữ thư mục tới đây; RemoveDirectory cần quyền xoá chính nó (gặp junction thì chỉ xoá junction)
        let _ = user_rights::as_user(|| fs::remove_dir(dir)); // chỉ xoá được khi đã rỗng
        if failed {
            state.list = None; // còn tệp: lần sau đọc lại
            Err(tr!("ai.err.chat_delete"))
        } else {
            state.locked.clear();
            Ok(count)
        }
    }

    /// Tệp không đọc được (hỏng, quá lớn): đổi tên thành `.chat.bad` để chẩn đoán, ghi log
    /// (không ghi nội dung). Bị xoá sau BAD_KEEP, bởi "Xoá tất cả" hoặc khi tắt tuỳ chọn.
    fn set_aside(&self, dir: &Path, id: &str) {
        let bad = bad_file(dir, id);
        let _ = user_rights::remove_file(&bad);
        // rename / remove_file tác động lên chính liên kết (nếu có), không phải đích của nó
        if user_rights::rename(chat_file(dir, id), &bad).is_ok() {
            // tính thời gian giữ từ lúc để riêng, không phải từ lần lưu cuối (chỉ với tệp thường, không đi theo liên kết)
            if let Ok(file) = open_plain(&bad, FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES) {
                let _ = file.set_modified(SystemTime::now());
            }
        }
        self.log(&format!("Cuộc trò chuyện AI {id} không đọc được, đã đổi tên thành .chat.bad"));
    }
}

/// `chat_id` thành tên tệp: đúng dạng `newChatId()` của giao diện (`^c[0-9a-z]{6,40}$`), chặn đường dẫn và tên dành
/// riêng của Windows.
pub(super) fn check_id(id: &str) -> Result<(), String> {
    if valid_id(id) {
        Ok(())
    } else {
        Err(tr!("ai.err.chat_id"))
    }
}

fn valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    (7..=41).contains(&b.len())
        && b[0] == b'c'
        && b[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

fn chat_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.chat"))
}

fn bad_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.chat.bad"))
}

/// `<id>.chat.<pid>.<n>.tmp` của write_atomic.
fn is_our_tmp(name: &str) -> bool {
    name.ends_with(".tmp") && name.split_once(".chat.").is_some_and(|(id, _)| valid_id(id))
}

fn older_than(entry: &fs::DirEntry, now: SystemTime, age: Duration) -> bool {
    entry
        .metadata()
        .and_then(|m| m.modified())
        .is_ok_and(|t| now.duration_since(t).is_ok_and(|d| d > age))
}

/// Giữ thư mục `chats` suốt một thao tác (giữ handle trả về tới lúc xong). Mở chính nó (không đi theo junction /
/// symlink) và chỉ nhận thư mục thật; handle không chia sẻ quyền xoá nên trong lúc đó không ai đổi tên / xoá được thư
/// mục để thay bằng một liên kết (kiểm tra một lần rồi dùng đường dẫn thì có kẽ hở giữa hai bước).
/// Ok(None) = chưa có thư mục; Err = không phải thư mục thật hoặc lỗi mở.
fn pin_dir(dir: &Path) -> io::Result<Option<File>> {
    let opened = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir);
    let pin = match opened {
        Ok(pin) => pin,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let meta = pin.metadata()?;
    if meta.is_dir() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
        Ok(Some(pin))
    } else {
        Err(io::Error::other("not a real folder"))
    }
}

/// Tạo (nếu chưa có) rồi giữ thư mục `chats` như `pin_dir`.
fn make_dir(dir: &Path) -> io::Result<File> {
    user_rights::as_user(|| fs::create_dir_all(dir))?;
    pin_dir(dir)?.ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// Mở một tệp của `chats` mà không đi theo liên kết: chỉ nhận tệp thường (symlink / junction / reparse point khác =
/// InvalidData, không bao giờ đọc hay ghi vào đích của nó, kể cả pipe / thiết bị).
fn open_plain(path: &Path, access: u32) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(access)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = file.metadata()?;
    if meta.is_file() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
        Ok(file)
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

fn forget(state: &mut State, id: &str) {
    if let Some(list) = state.list.as_mut() {
        list.retain(|m| m.id != id);
    }
    state.opened.remove(id);
}

/// Tệp tạm (create_new) + sync + rename, như AiConfig::save: tệp cũ còn nguyên nếu ghi hỏng giữa chừng.
/// Gọi khi đang giữ thư mục (`make_dir`).
fn write_atomic(dir: &Path, id: &str, bytes: &[u8]) -> io::Result<()> {
    let _user = user_rights::enter()?;
    let n = TMP_ID.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!("{id}.chat.{}.{n}.tmp", std::process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| user_rights::rename(&tmp, chat_file(dir, id)));
    if result.is_err() {
        let _ = user_rights::remove_file(&tmp);
    }
    result
}

/// Giữ tối đa MAX_CHATS cuộc, bỏ cuộc cũ nhất (không bao giờ bỏ `keep_id` vừa lưu). Đã có danh sách thì theo
/// `updated_ms`; chưa có thì theo giờ sửa tệp (một lần read_dir, không giải mã).
fn prune(dir: &Path, keep_id: &str, state: &mut State) {
    let victims: Vec<String> = match state.list.as_ref() {
        Some(list) => list
            .iter()
            .filter(|m| m.id != keep_id)
            .skip(MAX_CHATS - 1)
            .map(|m| m.id.clone())
            .collect(),
        None => {
            let Ok(entries) = fs::read_dir(dir) else { return };
            let mut files: Vec<(SystemTime, String)> = entries
                .flatten()
                .filter_map(|entry| {
                    let name = entry.file_name();
                    let id = name.to_str()?.strip_suffix(".chat").filter(|id| valid_id(id))?.to_owned();
                    let modified = entry.metadata().and_then(|m| m.modified()).ok()?;
                    Some((modified, id))
                })
                .filter(|(_, id)| id != keep_id)
                .collect();
            files.sort_by_key(|f| std::cmp::Reverse(f.0));
            files.into_iter().skip(MAX_CHATS - 1).map(|(_, id)| id).collect()
        }
    };
    for id in victims {
        let _ = user_rights::remove_file(chat_file(dir, &id));
        let _ = user_rights::remove_file(bad_file(dir, &id));
        forget(state, &id);
    }
}

/// Đọc cả tệp, nhưng kiểm tra cỡ TRƯỚC (tệp quá lớn = InvalidData: để riêng, không bao giờ đọc vào bộ nhớ). Liên kết /
/// không phải tệp thường cũng là InvalidData (`open_plain`).
fn read_capped(path: &Path) -> io::Result<Vec<u8>> {
    let file = open_plain(path, GENERIC_READ)?;
    let len = file.metadata()?.len();
    if len > MAX_FILE_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

/// Giải mã + đọc JSON; bản rõ được xoá trắng sau khi đọc. `id` trong tệp phải trùng tên tệp.
fn decode<T: DeserializeOwned>(bytes: &[u8], id: &str) -> Decoded<T> {
    let Some(blob) = bytes.strip_prefix(MAGIC) else {
        return Decoded::Bad;
    };
    // chỉ "dữ liệu không hợp lệ" và "tham số sai" (khối bị cắt còn vài chục byte) mới là tệp hỏng; mọi mã khác
    // (vd. 0x8009000B: không có khoá) thì tệp vẫn còn nguyên
    let bad = |e: &windows::core::Error| [ERROR_INVALID_DATA, ERROR_INVALID_PARAMETER].iter().any(|c| e.code() == c.to_hresult());
    let mut plain = match crate::core::util::dpapi(&mut blob.to_vec(), false) {
        Ok(plain) => plain,
        Err(e) if bad(&e) => return Decoded::Bad,
        Err(e) => return Decoded::Locked(e.code().0),
    };
    let result = match serde_json::from_slice::<Header>(&plain) {
        Ok(h) if h.v > FORMAT => Decoded::Newer,
        Ok(h) if h.v == FORMAT && h.id == id => serde_json::from_slice::<T>(&plain).map_or(Decoded::Bad, Decoded::Ok),
        _ => Decoded::Bad,
    };
    plain.fill(0);
    result
}

/// Câu hỏi đầu thành tiêu đề: một dòng, ≤ TITLE_CHARS ký tự (+ "…" khi bị cắt).
fn title_of(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(TITLE_CHARS) {
        Some((cut, _)) => format!("{}…", flat[..cut].trim_end()),
        None => flat,
    }
}

fn json_len<T: Serialize>(value: &T) -> usize {
    let mut count = ByteCount(0);
    let _ = serde_json::to_writer(&mut count, value);
    count.0
}


/// Bỏ phần nặng của một lượt: chỉ còn câu hỏi + câu trả lời đầy đủ (mọi vòng).
fn lighten(turn: &mut HistoryTurn) {
    turn.exchange = None;
    turn.user.snapshot = None;
    turn.anthropic_raw = None;
}

/// Bản lưu ra đĩa của lịch sử (không đụng tới bản trong RAM). Chỉ chép phần nặng của KEEP_FULL lượt cuối:
/// - mọi lượt giữ câu hỏi, câu trả lời, các bước tra cứu, nhãn khối, usage, stop_reason;
/// - KEEP_FULL lượt cuối giữ thêm khối dữ liệu trang (`snapshot`), tin nhắn tool (bỏ thinking) và anthropic_raw (bỏ
///   thinking, chỉ khi còn tin nhắn tool: raw chỉ là vòng CUỐI, còn `assistant` có chữ của mọi vòng);
/// - lượt không còn gì để gửi lại (câu trả lời rỗng, không raw) bị bỏ, không tính vào `dropped`;
/// - JSON quá MAX_CHAT_BYTES: bỏ phần nặng của lượt cũ nhất (trừ lượt cuối) trước, rồi bỏ cả lượt cũ nhất.
///
/// Trả (các lượt, số lượt cũ nhất đã bỏ).
fn disk_copy(history: &[HistoryTurn]) -> (Vec<HistoryTurn>, u32) {
    let history: Vec<&HistoryTurn> = history.iter().filter(|turn| !turn.unfinished()).collect();
    let keep_from = history.len().saturating_sub(KEEP_FULL);
    let mut turns: Vec<HistoryTurn> = Vec::with_capacity(history.len());
    for (i, turn) in history.into_iter().enumerate() {
        let full = i >= keep_from;
        let exchange = turn
            .exchange
            .as_ref()
            .filter(|_| full)
            .map(|(provider, messages)| (*provider, strip_exchange(messages)));
        let anthropic_raw = if exchange.is_some() {
            turn.anthropic_raw.as_deref().and_then(|raw| answer_blocks(raw, false))
        } else {
            None
        };
        if turn.assistant.trim().is_empty() && anthropic_raw.is_none() {
            continue;
        }
        turns.push(HistoryTurn {
            user: UserMessage {
                text: turn.user.text.clone(),
                snapshot: turn.user.snapshot.clone().filter(|_| full),
                blocks: turn.user.blocks.clone(),
            },
            assistant: turn.assistant.clone(),
            anthropic_raw,
            exchange,
            server: turn.server.clone(),
            reasoning: serde_json::Map::new(),
            frame: None,
            stop_reason: turn.stop_reason.clone(),
            refusal: turn.refusal.clone(),
            notes: turn.notes.clone(),
            usage: turn.usage.clone(),
            steps: turn.steps.clone(),
            at_ms: turn.at_ms,
        });
    }

    let mut sizes: Vec<usize> = turns.iter().map(json_len).collect();
    let total = |sizes: &[usize]| sizes.iter().sum::<usize>() + sizes.len();
    let mut dropped = 0u32;
    while total(&sizes) > MAX_CHAT_BYTES {
        let last = turns.len().saturating_sub(1);
        if let Some(i) = turns[..last]
            .iter()
            .position(|t| t.exchange.is_some() || t.user.snapshot.is_some())
        {
            lighten(&mut turns[i]);
            if turns[i].assistant.is_empty() {
                turns.remove(i);
                sizes.remove(i);
            } else {
                sizes[i] = json_len(&turns[i]);
            }
        } else if turns.len() > 1 {
            turns.remove(0);
            sizes.remove(0);
            dropped += 1;
        } else {
            if let Some(turn) = turns.last_mut().filter(|t| !t.assistant.is_empty()) {
                lighten(turn);
            }
            break;
        }
    }
    (turns, dropped)
}

/// Tin nhắn cho giao diện từ lịch sử: câu hỏi (+ nhãn "kèm …"), câu trả lời với các bước tra cứu, usage, và dòng lỗi (từ chối
/// trả lời, mất kết nối…) như lúc đang chạy.
pub(super) fn messages(turns: &[HistoryTurn]) -> Vec<MsgView> {
    let mut out = Vec::with_capacity(turns.len() * 2);
    for turn in turns {
        let has = |tag: &str| turn.user.blocks.iter().any(|b| b == tag);
        out.push(MsgView::User {
            text: turn.user.text.clone(),
            disk: has("disk_scan"),
            ports: has("ports"),
            cleanup: has("cleanup"),
        });
        // câu trả lời trống vẫn có tin nhắn (giao diện nói rõ), trừ lượt lỗi: chỉ có dòng lỗi
        let error = turn.error_text();
        if !turn.assistant.is_empty() || !turn.steps.is_empty() || error.is_none() {
            out.push(MsgView::Assistant {
                text: turn.assistant.clone(),
                stop: turn.stop_reason.clone(),
                usage: turn.usage.clone(),
                tools: turn.steps.clone(),
                at: turn.at_ms,
                notes: turn.notes.clone(),
            });
        }
        if let Some(text) = error {
            out.push(MsgView::Error { text });
        }
    }
    out
}

/// Thư mục tạm cho test (tự xoá); không bao giờ là thư mục thật của người dùng.
#[cfg(test)]
pub(super) struct TestDir(pub PathBuf);

#[cfg(test)]
impl TestDir {
    pub fn create() -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("fomeg-ai-chats-{}-{nanos}-{seq}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// Store trong thư mục này: `chats\` + `ai.json` (chưa có tệp = tuỳ chọn bật).
    pub fn store(&self) -> ChatStore {
        ChatStore::at(self.0.join("chats"), self.0.join("ai.json"))
    }
}

#[cfg(test)]
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{set_config_at, AiConfigUpdate, Provider};
    use super::*;
    use serde_json::json;

    fn thinking() -> Value {
        json!({"type": "thinking", "thinking": "bí mật", "signature": "chữ-ký"})
    }

    fn redacted() -> Value {
        json!({"type": "redacted_thinking", "data": "mã-hoá"})
    }

    /// Một lượt Claude có tool: raw [thinking, redacted, text], exchange [assistant [thinking, text, tool_use],
    /// user [tool_result 'x' * n]], snapshot, khối disk_scan, một bước tra cứu.
    fn turn(text: &str, tool_chars: usize) -> HistoryTurn {
        let answer = format!("Trả lời: {text}");
        HistoryTurn {
            user: UserMessage {
                text: text.into(),
                snapshot: Some("<system_snapshot>\nS\n</system_snapshot>\n<disk_scan>\nD\n</disk_scan>".into()),
                blocks: vec!["disk_scan".into()],
            },
            assistant: answer.clone(),
            anthropic_raw: Some(vec![thinking(), redacted(), json!({"type": "text", "text": answer})]),
            exchange: Some((
                Provider::Anthropic,
                vec![
                    json!({"role": "assistant", "content": [thinking(), {"type": "text", "text": "Đang xem."}, {"type": "tool_use", "id": "tu_1", "name": "process_tree", "input": {}}]}),
                    json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "tu_1", "content": "x".repeat(tool_chars), "is_error": false}]}),
                ],
            )),
            server: "https://api.anthropic.com/v1".into(),
            reasoning: serde_json::Map::new(),
            frame: None,
            stop_reason: "end_turn".into(),
            refusal: String::new(),
            notes: Notes::default(),
            usage: json!({"input_tokens": 10, "output_tokens": 5}),
            steps: vec![ToolStep {
                id: "tu_1".into(),
                name: "process_tree".into(),
                label: "cây tiến trình".into(),
                args: json!({"pid": 42}),
                done: true,
                ok: true,
                chars: tool_chars,
            }],
            at_ms: 0,
        }
    }

    fn has_thinking(value: &impl Serialize) -> bool {
        let s = serde_json::to_string(value).unwrap();
        s.contains(r#""type":"thinking""#) || s.contains(r#""type":"redacted_thinking""#) || s.contains("chữ-ký")
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .map(|e| e.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    #[test]
    fn chat_ids_are_strict_file_names() {
        let longest = format!("c{}", "a".repeat(40));
        let too_long = format!("c{}", "a".repeat(41));
        for ok in ["cmj3k2x1abcd", "c0000001", "cabcdef", longest.as_str()] {
            assert!(check_id(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "c",
            "cab",
            "con",
            "..\\x",
            "c../../x",
            "C123456",
            "c12345678.chat",
            "c12345 6",
            "cabcdé12",
            too_long.as_str(),
        ] {
            assert_eq!(check_id(bad).err().as_deref(), Some("Mã cuộc trò chuyện không hợp lệ."), "{bad}");
        }
    }

    #[test]
    fn disk_copy_removes_every_thinking_block_and_trims_old_turns() {
        let history: Vec<HistoryTurn> = (0..10).map(|i| turn(&format!("câu {i}"), 100)).collect();
        let before = serde_json::to_string(&history).unwrap();
        let (copy, dropped) = disk_copy(&history);
        assert_eq!(dropped, 0);
        assert_eq!(copy.len(), 10);
        assert!(!has_thinking(&copy));
        for (i, (c, h)) in copy.iter().zip(&history).enumerate() {
            if i < 6 {
                assert!(c.exchange.is_none() && c.user.snapshot.is_none() && c.anthropic_raw.is_none(), "lượt {i}");
            } else {
                let (provider, messages) = c.exchange.as_ref().unwrap();
                assert!(*provider == Provider::Anthropic);
                assert_eq!(messages[0]["content"].as_array().unwrap().len(), 2);
                assert_eq!(messages[1], h.exchange.as_ref().unwrap().1[1]);
                assert_eq!(c.user.snapshot, h.user.snapshot);
                assert_eq!(c.anthropic_raw, Some(vec![json!({"type": "text", "text": h.assistant})]));
            }
            assert_eq!(c.user.text, h.user.text);
            assert_eq!(c.user.blocks, h.user.blocks);
            assert_eq!(c.assistant, h.assistant);
            assert_eq!(c.stop_reason, h.stop_reason);
            assert_eq!(c.usage, h.usage);
            assert_eq!(serde_json::to_value(&c.steps).unwrap(), serde_json::to_value(&h.steps).unwrap());
        }
        // bản trong RAM không bị đụng tới
        assert_eq!(serde_json::to_string(&history).unwrap(), before);
    }

    /// Phần suy luận và chữ ký của máy chủ OpenAI-compatible không bao giờ xuống đĩa; phần chuẩn của lời gọi tool thì còn.
    #[test]
    fn disk_copy_removes_reasoning_of_compatible_servers() {
        let mut t = turn("câu", 10);
        t.anthropic_raw = None;
        t.server = "https://may-chu.example/v1".into();
        t.reasoning.insert("reasoning_content".into(), json!("BÍ-MẬT-1"));
        t.exchange = Some((
            Provider::Custom,
            vec![
                json!({"role": "assistant", "content": null, "reasoning_content": "BÍ-MẬT-2", "reasoning": "BÍ-MẬT-3", "reasoning_details": [{"text": "BÍ-MẬT-4"}],
                    "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "services", "arguments": "{}"}, "extra_content": {"google": {"thought_signature": "BÍ-MẬT-5"}}}]}),
                json!({"role": "tool", "tool_call_id": "c1", "content": "kết quả"}),
            ],
        ));
        let (copy, _) = disk_copy(std::slice::from_ref(&t));
        let saved = serde_json::to_string(&copy).unwrap();
        assert!(!saved.contains("BÍ-MẬT"), "{saved}");
        let (_, messages) = copy[0].exchange.as_ref().unwrap();
        assert_eq!(
            messages[0],
            json!({"role": "assistant", "content": null, "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "services", "arguments": "{}"}}]})
        );
        assert_eq!(messages[1]["content"], "kết quả");
        assert_eq!(copy[0].server, t.server);
        // kể cả khi ghi thẳng một lượt trong RAM
        assert!(!serde_json::to_string(&t).unwrap().contains("BÍ-MẬT-1"));
    }

    #[test]
    fn disk_copy_drops_empty_answers() {
        let mut only_thinking = turn("chỉ suy nghĩ", 10);
        only_thinking.assistant.clear();
        only_thinking.anthropic_raw = Some(vec![thinking()]);
        let mut fallback_only = turn("dự phòng", 10);
        fallback_only.assistant = "x".into();
        fallback_only.anthropic_raw = Some(vec![json!({"type": "fallback", "model": "claude-sonnet-5-5"})]);
        let (copy, dropped) = disk_copy(&[turn("đầu", 10), only_thinking, fallback_only]);
        assert_eq!(dropped, 0);
        assert_eq!(copy.len(), 2);
        assert_eq!(copy[1].user.text, "dự phòng");
        assert!(copy[1].anthropic_raw.is_none());
        assert!(copy[1].exchange.is_some());
    }

    #[test]
    fn oversized_chat_trims_exchanges_first_then_oldest_turns() {
        let history: Vec<HistoryTurn> = (0..8).map(|i| turn(&format!("tool {i}"), 300_000)).collect();
        let (copy, dropped) = disk_copy(&history);
        assert_eq!(dropped, 0);
        assert_eq!(copy.len(), 8);
        assert!(serde_json::to_vec(&copy).unwrap().len() <= MAX_CHAT_BYTES);
        assert!(copy[7].exchange.is_some());
        assert!(copy[..7].iter().all(|t| t.exchange.is_none()));

        let history: Vec<HistoryTurn> = (0..6)
            .map(|i| {
                let mut t = turn(&format!("dài {i}"), 0);
                t.assistant = "y".repeat(200_000);
                t
            })
            .collect();
        let (copy, dropped) = disk_copy(&history);
        assert!(dropped > 0);
        assert_eq!(copy.len() + dropped as usize, 6);
        assert_eq!(copy.last().unwrap().user.text, "dài 5");
        assert!(serde_json::to_vec(&copy).unwrap().len() <= MAX_CHAT_BYTES);
    }

    #[test]
    fn save_then_load_round_trips_encrypted() {
        let tmp = TestDir::create();
        let store = tmp.store();
        let mut first = turn("CÂU-HỎI-BÍ-MẬT đầu tiên", 50);
        first.exchange.as_mut().unwrap().1[1]["content"][0]["content"] = json!("KẾT-QUẢ-TOOL-BÍ-MẬT");
        let history = vec![first, turn("câu thứ hai", 20)];
        assert_eq!(store.save("cabcdef12", &history, &AtomicBool::new(false)), Ok(true));

        let dir = tmp.0.join("chats");
        assert_eq!(names(&dir), ["cabcdef12.chat"]);
        let bytes = fs::read(dir.join("cabcdef12.chat")).unwrap();
        assert!(bytes.starts_with(MAGIC));
        let text = String::from_utf8_lossy(&bytes);
        for secret in ["CÂU-HỎI-BÍ-MẬT", "Trả lời", "KẾT-QUẢ-TOOL-BÍ-MẬT", "process_tree"] {
            assert!(!text.contains(secret), "{secret}");
        }

        // như sau khi khởi động lại: store mới, cùng thư mục
        let store = tmp.store();
        let loaded = store.load("cabcdef12").unwrap().unwrap();
        assert!(loaded.updated_ms > 0);
        assert_eq!(loaded.dropped, 0);
        assert_eq!(loaded.turns.len(), 2);
        assert!(!has_thinking(&loaded.turns));
        for (l, h) in loaded.turns.iter().zip(&history) {
            assert_eq!(l.user.text, h.user.text);
            assert_eq!(l.user.blocks, h.user.blocks);
            assert_eq!(l.assistant, h.assistant);
            assert_eq!(l.usage, h.usage);
            assert_eq!(l.stop_reason, h.stop_reason);
            assert_eq!(serde_json::to_value(&l.steps).unwrap(), serde_json::to_value(&h.steps).unwrap());
        }
        assert_eq!(loaded.turns[0].exchange.as_ref().unwrap().1[1]["content"][0]["content"], "KẾT-QUẢ-TOOL-BÍ-MẬT");

        let list = store.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "cabcdef12");
        assert_eq!(list[0].title, "CÂU-HỎI-BÍ-MẬT đầu tiên");
        assert_eq!(list[0].turns, 2);
        assert_eq!(list[0].updated_ms, loaded.updated_ms);
        assert_eq!(names(&dir), ["cabcdef12.chat"]); // không còn tệp tạm
    }

    #[test]
    fn title_is_first_question_trimmed_and_survives_reopen() {
        let long = format!("{}\n\n  {}", "dòng một ".repeat(12), "dòng hai ".repeat(12));
        let title = title_of(&long);
        assert!(!title.contains('\n') && !title.contains("  "));
        assert!(title.chars().count() <= TITLE_CHARS + 1);
        assert!(title.ends_with('…'));
        assert_eq!(title_of("  ngắn\tthôi  "), "ngắn thôi");

        let tmp = TestDir::create();
        assert_eq!(tmp.store().save("ctitle01", &[turn(&long, 1)], &AtomicBool::new(false)), Ok(true));
        let store = tmp.store();
        store.load("ctitle01").unwrap().unwrap();
        // lịch sử sau khi mở lại bắt đầu bằng câu khác (vd. lượt đầu đã bị bỏ): tiêu đề vẫn là câu hỏi gốc
        assert_eq!(store.save("ctitle01", &[turn("câu khác", 1), turn("tiếp", 1)], &AtomicBool::new(false)), Ok(true));
        assert_eq!(tmp.store().list().unwrap()[0].title, title);
        assert_eq!(store.meta_for("ctitle01", "câu khác").0, title);
    }

    #[test]
    fn option_off_never_writes_and_delete_all_removes_everything() {
        let tmp = TestDir::create();
        let store = tmp.store();
        let config = tmp.0.join("ai.json");
        let set = |keep: bool| {
            set_config_at(&config, AiConfigUpdate { keep_chats: Some(keep), ..AiConfigUpdate::default() }).unwrap();
        };
        set(false);
        assert_eq!(store.save("coff0001", &[turn("q", 1)], &AtomicBool::new(false)), Ok(false));
        assert!(!tmp.0.join("chats").exists());
        assert!(store.list().unwrap().is_empty());

        set(true);
        for id in ["con00001", "con00002", "con00003"] {
            assert_eq!(store.save(id, &[turn(id, 1)], &AtomicBool::new(false)), Ok(true));
        }
        let dir = tmp.0.join("chats");
        fs::write(dir.join("cbroken1.chat.bad"), b"x").unwrap();
        fs::write(dir.join("con00001.chat.1.0.tmp"), b"x").unwrap();
        assert_eq!(store.list().unwrap().len(), 3);
        assert_eq!(store.delete_all(), Ok(3));
        assert!(!dir.exists());
        assert!(store.list().unwrap().is_empty());
        assert_eq!(store.delete_all(), Ok(0));
    }

    #[test]
    fn corrupt_config_counts_as_off() {
        let tmp = TestDir::create();
        let config = tmp.0.join("ai.json");
        assert!(super::super::keep_chats_at(&config));
        fs::write(&config, b"{not json").unwrap();
        assert!(!super::super::keep_chats_at(&config));
        assert_eq!(tmp.store().save("ccorrupt1", &[turn("q", 1)], &AtomicBool::new(false)), Ok(false));
        fs::write(&config, br#"{"no_keep_chats": false}"#).unwrap();
        assert!(super::super::keep_chats_at(&config));
    }

    #[test]
    fn reset_turn_is_not_saved() {
        let tmp = TestDir::create();
        assert_eq!(tmp.store().save("creset01", &[turn("q", 1)], &AtomicBool::new(true)), Ok(false));
        assert!(!tmp.0.join("chats").exists());
        // id không hợp lệ: không bao giờ thành tên tệp
        assert_eq!(tmp.store().save("../x", &[turn("q", 1)], &AtomicBool::new(false)), Ok(false));
        assert!(!tmp.0.join("chats").exists());
    }

    #[test]
    fn damaged_and_oversized_files_are_set_aside() {
        let tmp = TestDir::create();
        let store = tmp.store();
        let dir = tmp.0.join("chats");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("cgarbage1.chat"), b"FWCHAT1\ngarbage").unwrap();
        fs::write(dir.join("cplain001.chat"), br#"{"v":1,"id":"cplain001","title":"t","updated_ms":1,"turns":[]}"#).unwrap();
        // tệp thưa 9 MiB: không bao giờ được đọc vào bộ nhớ
        File::create(dir.join("cbig00001.chat")).unwrap().set_len(9 * 1024 * 1024).unwrap();
        assert!(store.list().unwrap().is_empty());
        assert_eq!(
            names(&dir),
            ["cbig00001.chat.bad", "cgarbage1.chat.bad", "cplain001.chat.bad"]
        );
        assert!(store.load("cgarbage1").unwrap().is_none());

        fs::write(dir.join("cgarbage2.chat"), b"FWCHAT1\nhong").unwrap();
        assert_eq!(
            store.load("cgarbage2").err().as_deref(),
            Some(tr!("ai.err.chat_unreadable").as_str())
        );
        assert!(dir.join("cgarbage2.chat.bad").exists() && !dir.join("cgarbage2.chat").exists());
        // tệp mã hoá đúng nhưng id bên trong khác tên tệp
        assert_eq!(store.save("cinside1", &[turn("q", 1)], &AtomicBool::new(false)), Ok(true));
        fs::rename(dir.join("cinside1.chat"), dir.join("coutside.chat")).unwrap();
        assert!(store.load("coutside").is_err());
    }

    /// Khoá giải mã của Windows không dùng được (đặt lại mật khẩu, tài khoản khác lưu) không phải là tệp hỏng.
    #[test]
    fn files_whose_key_is_missing_are_kept() {
        let tmp = TestDir::create();
        let dir = tmp.0.join("chats");
        for id in ["clocked01", "copen0001"] {
            assert_eq!(tmp.store().save(id, &[turn(id, 1)], &AtomicBool::new(false)), Ok(true));
        }
        // đầu khối DPAPI: phiên bản (4 byte), GUID của provider (16), phiên bản khoá chính (4), GUID của khoá chính (16)
        let file = dir.join("clocked01.chat");
        let good = fs::read(&file).unwrap();
        let mut other_key = good.clone();
        for b in &mut other_key[MAGIC.len() + 24..MAGIC.len() + 40] {
            *b ^= 0x5A;
        }
        fs::write(&file, &other_key).unwrap();
        let store = tmp.store();
        for _ in 0..2 {
            assert_eq!(store.list().unwrap().len(), 1);
            assert_eq!(store.locked(), 1);
        }
        let error = store.load("clocked01").err().unwrap();
        assert!(error.contains("0x8009"), "{error}");
        assert_eq!(fs::read(&file).unwrap(), other_key);
        assert_eq!(names(&dir), ["clocked01.chat", "copen0001.chat"]);
        // khoá dùng lại được: lần chạy sau đọc như thường
        fs::write(&file, &good).unwrap();
        let next = tmp.store();
        assert_eq!((next.list().unwrap().len(), next.locked()), (2, 0));
        // nội dung bị sửa thì đúng là tệp hỏng
        let mut damaged = good;
        *damaged.last_mut().unwrap() ^= 1;
        fs::write(&file, &damaged).unwrap();
        fs::write(dir.join("cempty001.chat"), MAGIC).unwrap();
        let last = tmp.store();
        assert_eq!((last.list().unwrap().len(), last.locked()), (1, 0));
        assert_eq!(names(&dir), ["cempty001.chat.bad", "clocked01.chat.bad", "copen0001.chat"]);
    }

    #[test]
    fn stale_tmp_and_old_bad_files_are_cleaned() {
        let tmp = TestDir::create();
        let dir = tmp.0.join("chats");
        fs::create_dir_all(&dir).unwrap();
        let aged = |name: &str, age: Duration| {
            let file = File::create(dir.join(name)).unwrap();
            file.set_modified(SystemTime::now() - age).unwrap();
        };
        aged("cstale01.chat.1.0.tmp", Duration::from_secs(120));
        aged("cfresh01.chat.1.1.tmp", Duration::ZERO);
        aged("cold0001.chat.bad", Duration::from_secs(31 * 86_400));
        aged("cnew0001.chat.bad", Duration::from_secs(86_400));
        aged("notes.tmp", Duration::from_secs(120)); // không phải tệp của app: để yên
        aged("cold0002.chat", Duration::from_secs(40 * 86_400)); // hỏng, lưu từ lâu
        assert!(tmp.store().list().unwrap().is_empty());
        let kept = ["cfresh01.chat.1.1.tmp", "cnew0001.chat.bad", "cold0002.chat.bad", "notes.tmp"];
        assert_eq!(names(&dir), kept);
        // thời gian giữ `.chat.bad` tính từ lúc để riêng: lần chạy sau chưa xoá
        assert!(tmp.store().list().unwrap().is_empty());
        assert_eq!(names(&dir), kept);
    }

    #[test]
    fn prune_keeps_the_newest_twenty() {
        let tmp = TestDir::create();
        let store = tmp.store();
        let ids: Vec<String> = (1..=22).map(|i| format!("c{i:07}")).collect();
        for id in &ids {
            assert_eq!(store.save(id, &[turn(id, 1)], &AtomicBool::new(false)), Ok(true));
            // giờ sửa tệp của Windows có thể chỉ chính xác tới ~16 ms
            std::thread::sleep(Duration::from_millis(25));
        }
        let dir = tmp.0.join("chats");
        let files = names(&dir);
        assert_eq!(files.len(), MAX_CHATS);
        assert!(!files.contains(&"c0000001.chat".to_owned()) && !files.contains(&"c0000002.chat".to_owned()));
        let list = store.list().unwrap();
        assert_eq!(list.len(), MAX_CHATS);
        assert_eq!(list[0].id, "c0000022");
        assert_eq!(list[MAX_CHATS - 1].id, "c0000003");

        // đã có danh sách: cắt theo updated_ms
        assert_eq!(store.save("c0000023", &[turn("q", 1)], &AtomicBool::new(false)), Ok(true));
        let list = store.list().unwrap();
        assert_eq!(list.len(), MAX_CHATS);
        assert_eq!(list[0].id, "c0000023");
        assert!(!dir.join("c0000003.chat").exists());
    }

    #[test]
    fn reopening_a_chat_saved_by_this_run_is_not_a_resume() {
        let tmp = TestDir::create();
        let store = tmp.store();
        assert_eq!(store.save("crun0001", &[turn("q", 1)], &AtomicBool::new(false)), Ok(true));
        // đổi qua lại giữa các cuộc trong cùng lần chạy: không phải "mở lại sau khi khởi động lại"
        assert!(!store.load("crun0001").unwrap().unwrap().resumed);
        // lần chạy sau (store mới, cùng thư mục): đúng là mở lại
        let next = tmp.store();
        assert!(next.load("crun0001").unwrap().unwrap().resumed);
        assert_eq!(next.save("crun0001", &[turn("q", 1), turn("q2", 1)], &AtomicBool::new(false)), Ok(true));
        assert!(!next.load("crun0001").unwrap().unwrap().resumed);
    }

    /// `mklink /J` (không cần quyền đặc biệt). false = không tạo được (bỏ qua phần kiểm tra đó).
    fn junction(link: &Path, target: &Path) -> bool {
        std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .is_ok_and(|o| o.status.success())
    }

    #[test]
    fn links_are_never_followed() {
        let tmp = TestDir::create();
        let outside = tmp.0.join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("precious.txt"), b"keep me").unwrap();
        let chats = tmp.0.join("chats");
        if !junction(&chats, &outside) {
            eprintln!("không tạo được junction (mklink /J) – bỏ qua");
            return;
        }
        // thư mục `chats` là junction trỏ ra ngoài: mọi thao tác từ chối, đích còn nguyên
        let store = tmp.store();
        assert!(store.list().is_err());
        assert!(store.load("cabcdef01").is_err());
        assert_eq!(store.save("cabcdef01", &[turn("q", 1)], &AtomicBool::new(false)), Err(tr!("ai.err.chat_save")));
        assert!(store.delete("cabcdef01").is_err());
        assert!(store.delete_all().is_err());
        assert_eq!(names(&outside), ["precious.txt"]);
        fs::remove_dir(&chats).unwrap(); // chỉ xoá junction

        // `<id>.chat` là liên kết: danh sách bỏ qua, mở thì lỗi; không đọc, đổi tên hay xoá gì ở đích
        fs::create_dir_all(&chats).unwrap();
        assert!(junction(&chats.join("clink0001.chat"), &outside));
        assert!(store.list().unwrap().is_empty());
        assert!(store.load("clink0001").is_err());
        assert_eq!(names(&outside), ["precious.txt"]);
        assert_eq!(fs::read(outside.join("precious.txt")).unwrap(), b"keep me");
    }

    #[test]
    fn folder_is_held_during_each_operation() {
        let tmp = TestDir::create();
        let chats = tmp.0.join("chats");
        assert!(pin_dir(&chats).unwrap().is_none());
        let pin = make_dir(&chats).unwrap();
        // đang giữ: không ai đổi tên / xoá được thư mục (để thay bằng liên kết)…
        assert!(fs::rename(&chats, tmp.0.join("moved")).is_err());
        assert!(fs::remove_dir(&chats).is_err());
        // …nhưng tệp bên trong vẫn ghi / đổi tên / xoá như thường
        write_atomic(&chats, "cpinned1", b"x").unwrap();
        fs::rename(chat_file(&chats, "cpinned1"), bad_file(&chats, "cpinned1")).unwrap();
        fs::remove_file(bad_file(&chats, "cpinned1")).unwrap();
        drop(pin);
        fs::rename(&chats, tmp.0.join("moved")).unwrap();
        // một tệp ở chỗ thư mục: không phải thư mục thật
        fs::write(&chats, b"x").unwrap();
        assert!(pin_dir(&chats).is_err());
    }

    #[test]
    fn view_rebuilds_ui_messages() {
        let mut first = turn("hỏi", 5);
        first.user.blocks = vec!["disk_scan".into(), "cleanup".into(), "resumed_chat".into()];
        let mut refused = turn("bị từ chối", 0);
        refused.stop_reason = "refusal".into();
        refused.refusal = "Vì lý do an toàn.".into();
        let mut empty = turn("trống", 0);
        empty.assistant.clear();
        empty.steps.clear();
        let msgs = serde_json::to_value(messages(&[first, refused, empty])).unwrap();
        assert_eq!(msgs[0], json!({"role": "user", "text": "hỏi", "disk": true, "ports": false, "cleanup": true}));
        assert_eq!(msgs[1]["role"], "assistant");
        assert_eq!(msgs[1]["text"], "Trả lời: hỏi");
        assert_eq!(msgs[1]["stop"], "end_turn");
        assert_eq!(msgs[1]["usage"], json!({"input_tokens": 10, "output_tokens": 5}));
        assert_eq!(
            msgs[1]["tools"],
            json!([{"id": "tu_1", "name": "process_tree", "label": "cây tiến trình", "args": {"pid": 42}, "done": true, "ok": true, "chars": 5}])
        );
        assert_eq!(msgs[3]["role"], "assistant");
        assert_eq!(msgs[4], json!({"role": "error", "text": "Claude từ chối trả lời yêu cầu này. Vì lý do an toàn."}));
        assert_eq!(msgs[5]["role"], "user");
        assert_eq!((&msgs[6]["role"], &msgs[6]["text"]), (&json!("assistant"), &json!(""))); // giao diện: "không có câu trả lời"
        assert_eq!(msgs.as_array().unwrap().len(), 7);
    }
}
