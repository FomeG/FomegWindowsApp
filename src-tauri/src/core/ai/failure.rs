// Lỗi của một yêu cầu tới máy chủ AI: câu báo cho người dùng, chữ máy chủ trả về (để chọn cách gửi khác), và có nên gửi lại
// đúng yêu cầu đó không.
use std::io::{self, Read};
use std::time::{Duration, Instant};

use serde_json::Value;
use ureq::http::HeaderMap;
use ureq::Timeout;

use super::Provider;
use crate::core::util;
use crate::tr;

/// Số lần gửi lại tối đa cho một vòng, và thời gian chờ khi máy chủ không nói rõ.
pub(super) const RETRIES: usize = 2;
const BACKOFF: [Duration; RETRIES] = [Duration::from_secs(1), Duration::from_secs(4)];
/// Máy chủ bắt chờ lâu hơn thế thì báo lỗi luôn, không để người dùng ngồi đợi.
const MAX_WAIT_S: f64 = 20.0;
/// Độ dài tối đa của một câu báo lỗi (kèm chi tiết từ máy chủ).
const MAX_MESSAGE: usize = 400;

#[derive(Debug)]
pub(super) enum Again {
    No,
    /// Lỗi tạm thời: thử lại theo nhịp mặc định.
    Soon,
    After(Duration),
}

#[derive(Debug)]
pub(super) struct Failure {
    pub status: Option<u16>,
    pub message: String,
    pub again: Again,
    /// Lỗi không do nội dung câu hỏi (mạng, máy chủ quá tải…): cuộc trò chuyện vẫn nhớ câu hỏi đó. Lỗi khác thì không, vì gửi
    /// lại đúng nội dung ấy ở câu sau sẽ lại bị từ chối.
    pub keep: bool,
    /// Nội dung lỗi máy chủ trả về, chữ thường.
    body: String,
    /// Loại lỗi cho log.txt. Không bao giờ có chữ của máy chủ (nó có thể chép lại câu hỏi), khoá hay câu trả lời.
    kind: String,
}

/// Máy chủ đang gọi và thời gian chờ nó im lặng.
pub(super) struct Site<'a> {
    pub provider: Provider,
    pub host: &'a str,
    pub port: u16,
    pub silence: Duration,
}

/// Lỗi kết nối xảy ra lúc nào.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum When {
    /// Máy chủ tuỳ chỉnh, vòng đầu của câu hỏi: không kết nối được thường là nó chưa chạy, thử lại vô ích.
    MaybeOff,
    Sending,
    Answering,
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        let kind = "câu trả lời hỏng hoặc máy chủ báo lỗi giữa chừng".into();
        Self { status: None, message, again: Again::No, keep: false, body: String::new(), kind }
    }
}

impl Failure {
    /// Lỗi tạm thời: gửi lại được nếu chưa hiện chữ nào.
    pub fn temporary(message: String) -> Self {
        Self { again: Again::Soon, keep: true, ..message.into() }
    }

    /// Lỗi kết nối: mỗi nguyên nhân một câu.
    pub fn transport(site: &Site<'_>, error: &ureq::Error, when: When) -> Self {
        use io::ErrorKind::{ConnectionRefused, HostUnreachable, NetworkUnreachable, TimedOut};
        use ureq::Error::{ConnectProxyFailed, ConnectionFailed, HostNotFound, InvalidProxyUrl, Io};
        let host = site.host;
        // lỗi TLS nằm trong nhiều loại lỗi khác nhau (rustls, hoặc io bọc rustls)
        let certificate = !matches!(error, ConnectProxyFailed(_)) && format!("{error:?}").to_lowercase().contains("certificate");
        // chưa kết nối được: gửi lại có ích, trừ khi máy chủ có lẽ chưa chạy
        let unreached = when != When::MaybeOff;
        // tên máy không tra được: Windows trả lỗi Winsock 11001–11004, không có ErrorKind riêng
        let no_host = |e: &io::Error| matches!(e.raw_os_error(), Some(11001..=11004));
        let (message, again) = match error {
            _ if certificate => (tr!("ai.err.certificate", host = host), false),
            HostNotFound => (tr!("ai.err.no_host", host = host), unreached),
            Io(e) if no_host(e) => (tr!("ai.err.no_host", host = host), unreached),
            ureq::Error::Timeout(Timeout::Resolve | Timeout::Connect) | ConnectionFailed => (tr!("ai.err.network", host = host), unreached),
            // đã đợi rất lâu: không bắt đợi lần nữa
            ureq::Error::Timeout(_) => {
                let secs = site.silence.as_secs();
                let wait = if secs < 120 { tr!("ai.wait.s", n = secs) } else { tr!("ai.wait.min", n = secs / 60) };
                (tr!("ai.err.silent", host = host, wait = wait), false)
            }
            ConnectProxyFailed(_) | InvalidProxyUrl => (tr!("ai.err.proxy", host = host), false),
            Io(e) if e.kind() == ConnectionRefused => (tr!("ai.err.refused_connection", host = host, port = site.port), unreached),
            Io(e) if matches!(e.kind(), HostUnreachable | NetworkUnreachable | TimedOut) => (tr!("ai.err.network", host = host), unreached),
            Io(_) if when == When::Answering => (tr!("ai.err.lost", host = host), true),
            Io(_) => (tr!("ai.err.network", host = host), true),
            _ => (tr!("ai.err.network", host = host), false),
        };
        let kind = match error {
            _ if certificate => "chứng chỉ không được tin cậy".into(),
            Io(e) => format!("{:?} (mã {})", e.kind(), e.raw_os_error().unwrap_or(0)),
            ureq::Error::Timeout(t) => format!("Timeout({t:?})"),
            HostNotFound => "HostNotFound".into(),
            ConnectionFailed => "ConnectionFailed".into(),
            ConnectProxyFailed(_) | InvalidProxyUrl => "proxy".into(),
            _ => "lỗi kết nối khác".into(),
        };
        Self { again: if again { Again::Soon } else { Again::No }, keep: true, kind, ..message.into() }
    }

    /// Một dòng trong log.txt để tìm nguyên nhân (không gọi khi người dùng bấm Dừng).
    pub fn log(&self, site: &Site<'_>) {
        util::log_line(&format!("[AI] {} {}:{}: {}", site.provider.name(), site.host, site.port, self.kind));
    }

    /// Máy chủ trả mã lỗi HTTP.
    pub fn http(provider: Provider, status: u16, headers: &HeaderMap, body: impl Read) -> Self {
        let provider = if provider == Provider::Anthropic { "Claude" } else { provider.name() };
        let mut raw = Vec::new();
        let _ = body.take(64 * 1024).read_to_end(&mut raw);
        let payload: Value = serde_json::from_slice(&raw).unwrap_or_default();
        let lasting = lasting_limit(&payload);
        let message = match status {
            _ if lasting => tr!("ai.err.spend_limit", provider = provider),
            401 => tr!("ai.err.bad_key"),
            403 => tr!("ai.err.forbidden"),
            404 => tr!("ai.err.not_found"),
            429 => tr!("ai.err.rate_limited"),
            500..=599 => tr!("ai.err.overloaded", provider = provider),
            _ => tr!("ai.err.http", provider = provider, status = status),
        };
        Self {
            status: Some(status),
            message: with_detail(message, error_detail(&payload)),
            again: if lasting { Again::No } else { again(status, headers) },
            keep: matches!(status, 408 | 409 | 429 | 500..=599),
            body: String::from_utf8_lossy(&raw).to_lowercase(),
            kind: format!("HTTP {status}"),
        }
    }

    /// Lỗi của máy chủ có nhắc tới `word` (chữ thường) không.
    pub fn says(&self, word: &str) -> bool {
        self.body.contains(word)
    }

    /// Chờ trước lần gửi lại thứ `tries` (0, 1…). None = không gửi lại.
    pub fn wait(&self, tries: usize) -> Option<Duration> {
        let default = *BACKOFF.get(tries)?;
        match self.again {
            Again::No => None,
            Again::Soon => Some(default),
            Again::After(wait) => Some(wait),
        }
    }
}

/// Như các SDK chính thức: `x-should-retry` quyết định trước, rồi tới mã lỗi; chờ theo `retry-after` (giây).
fn again(status: u16, headers: &HeaderMap) -> Again {
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).map(str::trim);
    let temporary = match header("x-should-retry") {
        Some("true") => true,
        Some("false") => false,
        _ => matches!(status, 408 | 409 | 429) || status >= 500,
    };
    if !temporary {
        return Again::No;
    }
    match header("retry-after").and_then(|v| v.parse::<f64>().ok()).filter(|s| *s >= 0.0) {
        Some(s) if s > MAX_WAIT_S => Again::No,
        Some(s) => Again::After(Duration::from_secs_f64(s)),
        None => Again::Soon,
    }
}

/// Hết tiền / chạm hạn mức chi tiêu: cũng là 429 nhưng thử lại không giúp gì.
fn lasting_limit(payload: &Value) -> bool {
    let error = &first(payload)["error"];
    error["details"]["error_code"] == "enforced_spend_limit_reached" || error["code"] == "insufficient_quota" || error["type"] == "insufficient_quota"
}

/// Google trả lỗi trong một mảng một phần tử.
fn first(payload: &Value) -> &Value {
    payload.as_array().and_then(|list| list.first()).unwrap_or(payload)
}

/// Lời giải thích của máy chủ, ở những chỗ các máy chủ OpenAI-compatible hay để: `error.message`, `error`, `message`,
/// `detail` (chuỗi, hoặc danh sách lỗi kiểu FastAPI).
pub(super) fn error_detail(payload: &Value) -> Option<&str> {
    let p = first(payload);
    [&p["error"]["message"], &p["error"], &p["message"], &p["detail"], &p["detail"][0]["msg"]]
        .into_iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .find(|text| !text.is_empty())
}

pub(super) fn with_detail(mut message: String, detail: Option<&str>) -> String {
    if let Some(detail) = detail {
        message.push(' ');
        message.push_str(detail);
    }
    message
}

/// Cắt câu báo lỗi quá dài (gọi SAU khi đã che khoá API, để không cắt giữa khoá).
pub(super) fn shorten(message: String) -> String {
    match message.char_indices().nth(MAX_MESSAGE) {
        Some((cut, _)) => format!("{}…", message[..cut].trim_end()),
        None => message,
    }
}

/// Chờ, kiểm tra nút Dừng mỗi 100 ms. false = đã huỷ.
pub(super) fn pause(wait: Duration, cancelled: &dyn Fn() -> bool) -> bool {
    let until = Instant::now() + wait;
    loop {
        if cancelled() {
            return false;
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return true;
        }
        std::thread::sleep(left.min(Duration::from_millis(100)));
    }
}
