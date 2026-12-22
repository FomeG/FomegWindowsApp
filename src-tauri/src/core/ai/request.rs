// Gửi một yêu cầu và đọc câu trả lời trên luồng riêng, để nút Dừng có tác dụng ngay: lượt hỏi chỉ việc thôi chờ.
// Đóng kết nối là chưa đủ: trên Windows nó không đánh thức luồng đang chờ đọc (luồng đó chỉ tỉnh khi máy chủ cũng đóng, hoặc
// sau 120 giây), còn lúc tra tên máy và mở kết nối thì chưa có gì để đóng.

use std::io::{self, Cursor, Read};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

use ureq::http::HeaderMap;
use ureq::typestate::WithBody;

/// Chờ luồng gửi, xem nút Dừng 10 lần mỗi giây. `Timeout` = đã bấm Dừng, `Disconnected` = luồng đó đã xong.
fn wait_for<T>(from: &Receiver<T>, cancelled: &dyn Fn() -> bool) -> Result<T, RecvTimeoutError> {
    loop {
        match from.recv_timeout(Duration::from_millis(100)) {
            Err(RecvTimeoutError::Timeout) if !cancelled() => {}
            done => return done,
        }
    }
}

/// Câu trả lời của máy chủ; đọc tiếp nội dung bằng `Read` (báo lỗi khi người dùng bấm Dừng).
pub(super) struct Answer<'a> {
    pub status: u16,
    pub headers: HeaderMap,
    parts: Receiver<io::Result<Vec<u8>>>,
    part: Cursor<Vec<u8>>,
    cancelled: &'a dyn Fn() -> bool,
}

/// `None`: người dùng bấm Dừng trước khi máy chủ trả lời. Luồng gửi tự kết thúc sau đó.
pub(super) fn send<'a>(
    request: ureq::RequestBuilder<WithBody>,
    body: Arc<Vec<u8>>,
    cancelled: &'a dyn Fn() -> bool,
) -> Result<Option<Answer<'a>>, ureq::Error> {
    let (head_to, head) = sync_channel(1);
    let (part_to, parts) = sync_channel(16);
    std::thread::Builder::new().name("ai-request".into()).spawn(move || {
        let mut response = match request.send(body.as_slice()) {
            Ok(response) => response,
            Err(e) => {
                let _ = head_to.send(Err(e));
                return;
            }
        };
        drop(body);
        if head_to.send(Ok((response.status().as_u16(), response.headers().clone()))).is_err() {
            return;
        }
        let mut reader = response.body_mut().as_reader();
        let mut buf = vec![0; 16 << 10];
        loop {
            let part = match reader.read(&mut buf) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                read => read.map(|n| buf[..n].to_vec()),
            };
            let last = part.as_ref().map_or(true, Vec::is_empty);
            if part_to.send(part).is_err() || last {
                return;
            }
        }
    })?;
    match wait_for(&head, cancelled) {
        Ok(head) => {
            let (status, headers) = head?;
            Ok(Some(Answer { status, headers, parts, part: Cursor::default(), cancelled }))
        }
        Err(RecvTimeoutError::Timeout) => Ok(None),
        Err(RecvTimeoutError::Disconnected) => Err(ureq::Error::ConnectionFailed),
    }
}

impl Read for Answer<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.part.position() >= self.part.get_ref().len() as u64 {
            self.part = match wait_for(&self.parts, self.cancelled) {
                Ok(part) => Cursor::new(part?),
                Err(RecvTimeoutError::Timeout) => return Err(io::ErrorKind::ConnectionAborted.into()),
                Err(RecvTimeoutError::Disconnected) => return Ok(0),
            };
        }
        self.part.read(out)
    }
}
