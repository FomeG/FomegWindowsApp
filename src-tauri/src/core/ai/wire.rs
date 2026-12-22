// Dựng danh sách tin nhắn gửi cho model từ lịch sử cuộc trò chuyện.
//
// Nguyên tắc: máy chủ chỉ nhận lại thứ chính nó đã tạo ra (cùng nhà cung cấp VÀ cùng địa chỉ API). Khối thinking của Claude,
// phần suy luận và trường riêng trong lời gọi tool của máy chủ OpenAI-compatible (DeepSeek, Gemini… bắt buộc gửi lại, thiếu
// là HTTP 400) đi kèm lượt đó; máy chủ khác chỉ thấy câu hỏi + câu trả lời.
use std::borrow::Cow;
use std::collections::HashMap;

use serde_json::{json, Map, Value};

use super::{HistoryTurn, Provider, UserMessage};

/// Các trường máy chủ OpenAI-compatible dùng cho phần suy luận: gửi lại đúng tên đã nhận.
pub(super) const REASONING: [&str; 3] = ["reasoning_content", "reasoning", "reasoning_details"];
/// Tin nhắn trợ lý rỗng gửi cho máy chủ OpenAI-compatible (vài khuôn mẫu chat bắt buộc hỏi / đáp xen kẽ).
const NO_ANSWER: &str = "(không có câu trả lời)";

/// Khung của một yêu cầu: có tool hay không và ngôn ngữ của lời dặn. Claude gắn mỗi khối thinking với lời dặn, danh sách
/// tool và các tin nhắn đứng trước nó, nên đổi khung giữa cuộc trò chuyện là các khối cũ bị từ chối (HTTP 400).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Frame {
    pub tools: bool,
    pub en: bool,
}

/// Cách gửi lại phần suy luận cho máy chủ OpenAI-compatible (chỉ khi yêu cầu có tool).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Echo {
    /// Đúng những gì đã nhận.
    Own,
    /// Tin nhắn trợ lý nào thiếu `reasoning_content` thì thêm chuỗi rỗng (cuộc mở lại từ đĩa, lượt của nhà cung cấp khác).
    Fill,
    /// Máy chủ gửi phần suy luận nhưng không nhận lại nó.
    Drop,
}

pub(super) struct Wire<'a> {
    pub provider: Provider,
    /// Địa chỉ API đang dùng.
    pub server: &'a str,
    pub system: &'a str,
    pub frame: Frame,
    /// Claude: false = bỏ mọi khối thinking cũ (máy chủ vừa từ chối chúng).
    pub thinking: bool,
    pub echo: Echo,
    /// Các lượt trước thành một khối chữ trong câu hỏi (máy chủ không nhận lại lời gọi tool cũ dưới dạng tin nhắn).
    pub folded: bool,
}

impl Wire<'_> {
    /// Lịch sử + câu hỏi + các vòng tra cứu của câu hỏi này (`exchange`).
    pub fn messages(&self, history: &[HistoryTurn], user: &UserMessage, exchange: &[Value]) -> Vec<Value> {
        let claude = self.provider == Provider::Anthropic;
        let mut out = Vec::with_capacity(history.len() * 2 + exchange.len() + 2);
        if !claude {
            out.push(json!({"role": "system", "content": self.system}));
        }
        if self.folded {
            out.push(user.clone().with_block("earlier_conversation", &self.folded_text(history)).to_wire(self.provider));
        } else {
            let stale = self.stale(history);
            for (i, turn) in history.iter().enumerate().filter(|(_, turn)| !turn.refused()) {
                self.push_turn(&mut out, turn, i >= stale);
            }
            out.push(user.to_wire(self.provider));
        }
        out.extend(exchange.iter().cloned());
        if !claude && self.frame.tools {
            echo_reasoning(&mut out, self.echo);
        }
        out
    }

    /// Số lượt đầu phải gửi không kèm khối thinking: tới hết lượt cuối cùng được tạo ở khung khác. Chỉ được bỏ từ đầu trở đi,
    /// không bao giờ bỏ riêng một lượt ở giữa.
    fn stale(&self, history: &[HistoryTurn]) -> usize {
        if !self.thinking {
            return history.len();
        }
        history
            .iter()
            .rposition(|turn| turn.anthropic_raw.is_some() && turn.frame != Some(self.frame))
            .map_or(0, |i| i + 1)
    }

    fn push_turn(&self, out: &mut Vec<Value>, turn: &HistoryTurn, thinking: bool) {
        let claude = self.provider == Provider::Anthropic;
        let exchange = self.exchange_of(turn);
        if self.frame.tools {
            out.push(turn.user.to_wire(self.provider));
            if claude && !thinking {
                out.extend(strip_exchange(exchange));
            } else {
                out.extend(exchange.iter().cloned());
            }
        } else {
            // yêu cầu không có tool thì không gửi tin nhắn tool: kết quả tra cứu thành chữ trong câu hỏi
            let user = turn.user.clone().with_block("tool_results", &lookups_text(exchange));
            out.push(user.to_wire(self.provider));
        }
        let raw = turn.anthropic_raw.as_deref().filter(|_| claude && self.made_here(turn));
        let mut answer = Map::new();
        answer.insert("role".into(), json!("assistant"));
        if let Some(blocks) = raw.and_then(|raw| answer_blocks(raw, thinking)) {
            answer.insert("content".into(), Value::Array(blocks));
        } else if let Some(text) = answer_text(turn) {
            answer.insert("content".into(), json!(text));
        } else if claude {
            // Claude từ chối tin nhắn rỗng, và nhận hai tin nhắn người dùng liền nhau
            return;
        } else {
            answer.insert("content".into(), json!(NO_ANSWER));
        }
        if !claude && self.frame.tools && self.made_here(turn) {
            answer.extend(turn.reasoning.clone());
        }
        out.push(Value::Object(answer));
    }

    /// Lượt do đúng máy chủ này trả lời (bản lưu cũ không ghi địa chỉ, và không chứa phần riêng của máy chủ nào).
    fn made_here(&self, turn: &HistoryTurn) -> bool {
        turn.server.is_empty() || turn.server == self.server
    }

    fn exchange_of<'t>(&self, turn: &'t HistoryTurn) -> &'t [Value] {
        match &turn.exchange {
            Some((from, messages)) if *from == self.provider && self.made_here(turn) => messages,
            _ => &[],
        }
    }

    /// Có lượt cũ nào kèm tin nhắn tool gửi lại cho máy chủ này không.
    pub fn has_old_lookups(&self, history: &[HistoryTurn]) -> bool {
        history.iter().any(|turn| !turn.refused() && !self.exchange_of(turn).is_empty())
    }

    fn folded_text(&self, history: &[HistoryTurn]) -> String {
        let mut out = String::new();
        for turn in history.iter().filter(|turn| !turn.refused()) {
            if let Some(snapshot) = &turn.user.snapshot {
                out.push_str(snapshot);
                out.push('\n');
            }
            let answer = answer_text(turn);
            let answer = answer.as_deref().map_or(NO_ANSWER, str::trim);
            let lookups = lookups_text(self.exchange_of(turn));
            out.push_str(&format!("NGƯỜI DÙNG: {}\n{lookups}TRỢ LÝ: {answer}\n\n", turn.user.text));
        }
        out
    }
}

/// Chữ của câu trả lời; lượt dở dang có lời nhắc cho model là nó dừng ở đâu. `None` = không có gì.
fn answer_text(turn: &HistoryTurn) -> Option<Cow<'_, str>> {
    let text = turn.assistant.trim();
    let note = match (turn.stop_reason.as_str(), text.is_empty()) {
        (HistoryTurn::CANCELLED, true) => "(người dùng đã bấm Dừng trước khi có câu trả lời)",
        (HistoryTurn::CANCELLED, false) => "(người dùng đã bấm Dừng, câu trả lời dừng ở đây)",
        (HistoryTurn::FAILED, true) => "(chưa trả lời được vì lỗi kết nối tới máy chủ AI)",
        (HistoryTurn::FAILED, false) => "(mất kết nối tới máy chủ AI, câu trả lời dừng ở đây)",
        (_, true) => return None,
        (_, false) => return Some(Cow::Borrowed(&turn.assistant)),
    };
    Some(Cow::Owned(if text.is_empty() { note.into() } else { format!("{text}\n\n{note}") }))
}

fn echo_reasoning(messages: &mut [Value], echo: Echo) {
    let fill = echo == Echo::Fill || (echo == Echo::Own && messages.iter().any(|m| m["reasoning_content"].is_string()));
    for message in messages.iter_mut().filter(|m| m["role"] == "assistant") {
        let Some(fields) = message.as_object_mut() else { continue };
        if echo == Echo::Drop {
            fields.retain(|name, _| !REASONING.contains(&name.as_str()));
        } else if fill {
            fields.entry("reasoning_content").or_insert_with(|| json!(""));
        }
    }
}

/// Còn tin nhắn trợ lý nào thiếu `reasoning_content`.
pub(super) fn lacks_reasoning(messages: &[Value]) -> bool {
    messages.iter().any(|m| m["role"] == "assistant" && m["reasoning_content"].is_null())
}

pub(super) fn carries_reasoning(messages: &[Value]) -> bool {
    messages.iter().any(|m| REASONING.iter().any(|name| !m[*name].is_null()))
}

pub(super) fn is_thinking(block: &Value) -> bool {
    matches!(block["type"].as_str(), Some("thinking" | "redacted_thinking"))
}

/// Có khối thinking nào trong các tin nhắn gửi cho Claude.
pub(super) fn carries_thinking(messages: &[Value]) -> bool {
    messages.iter().filter_map(|m| m["content"].as_array()).flatten().any(is_thinking)
}

pub(super) fn is_fallback(block: &Value) -> bool {
    block["type"] == "fallback"
}

/// Khối chữ trống: Claude từ chối (HTTP 400), và bỏ nó không ảnh hưởng các khối thinking còn lại.
fn is_blank_text(block: &Value) -> bool {
    block["type"] == "text" && block["text"].as_str().is_none_or(|text| text.trim().is_empty())
}

/// Bản gửi đi của các tin nhắn Claude (lịch sử giữ nguyên): bỏ khối chữ trống; phần trước khối `fallback` cuối cùng là của
/// model đã từ chối, nên bỏ thinking và lời gọi tool ở đó.
pub(super) fn outgoing_messages(messages: &[Value]) -> Vec<Value> {
    let mut outgoing = messages.to_vec();
    for message in outgoing.iter_mut().filter(|m| m["role"] == "assistant") {
        let Some(blocks) = message.get_mut("content").and_then(Value::as_array_mut) else {
            continue;
        };
        let live = after_fallback(blocks);
        let mut index = 0;
        blocks.retain(|block| {
            let declined = index < live && (is_thinking(block) || block["type"] == "tool_use");
            index += 1;
            !declined && !is_blank_text(block)
        });
    }
    outgoing
}

/// Vị trí ngay sau khối `fallback` cuối cùng (0 = không có).
pub(super) fn after_fallback(blocks: &[Value]) -> usize {
    blocks.iter().rposition(is_fallback).map_or(0, |i| i + 1)
}

/// Tin nhắn tool của một lượt không còn gì về suy luận: khối thinking của Claude, và mọi trường riêng của máy chủ
/// OpenAI-compatible (chỉ giữ các trường chuẩn).
pub(super) fn strip_exchange(messages: &[Value]) -> Vec<Value> {
    let mut out = messages.to_vec();
    for message in out.iter_mut().filter(|m| m["role"] == "assistant") {
        let Some(fields) = message.as_object_mut() else { continue };
        fields.retain(|name, _| matches!(name.as_str(), "role" | "content" | "tool_calls"));
        if let Some(blocks) = fields.get_mut("content").and_then(Value::as_array_mut) {
            blocks.retain(|b| !is_thinking(b));
        }
        for call in fields.get_mut("tool_calls").and_then(Value::as_array_mut).into_iter().flatten() {
            if let Some(call) = call.as_object_mut() {
                call.retain(|name, _| matches!(name.as_str(), "id" | "type" | "function"));
            }
        }
    }
    out
}

/// Các khối của câu trả lời CUỐI gửi lại được, dùng chung cho lịch sử đang chạy và bản lưu. None = không còn chữ nào (khi đó
/// gửi chuỗi `assistant`). Lời gọi tool ở vòng cuối không bao giờ được chạy nên không có kết quả đi kèm: bỏ.
pub(super) fn answer_blocks(raw: &[Value], thinking: bool) -> Option<Vec<Value>> {
    let kept: Vec<Value> = raw
        .iter()
        .filter(|b| b["type"] != "tool_use" && !is_blank_text(b) && (thinking || !is_thinking(b)))
        .cloned()
        .collect();
    kept.iter().any(|b| b["type"] == "text").then_some(kept)
}

/// Kết quả các lần tra cứu dưới dạng chữ (`[tool đối số]` + kết quả), từ tin nhắn tool của cả hai định dạng.
pub(super) fn lookups_text(exchange: &[Value]) -> String {
    let mut asked: HashMap<&str, String> = HashMap::new();
    let mut out = String::new();
    let mut add = |call: Option<&String>, result: &Value| {
        let call = call.map_or("", String::as_str);
        out.push_str(&format!("[{call}]\n{}\n\n", result.as_str().unwrap_or_default().trim_end()));
    };
    for message in exchange {
        for call in message["tool_calls"].as_array().into_iter().flatten() {
            let (name, args) = (&call["function"]["name"], &call["function"]["arguments"]);
            asked.insert(
                call["id"].as_str().unwrap_or_default(),
                format!("{} {}", name.as_str().unwrap_or_default(), args.as_str().unwrap_or_default()),
            );
        }
        if message["role"] == "tool" {
            add(asked.get(message["tool_call_id"].as_str().unwrap_or_default()), &message["content"]);
        }
        for block in message["content"].as_array().into_iter().flatten() {
            if block["type"] == "tool_use" {
                asked.insert(
                    block["id"].as_str().unwrap_or_default(),
                    format!("{} {}", block["name"].as_str().unwrap_or_default(), block["input"]),
                );
            } else if block["type"] == "tool_result" {
                add(asked.get(block["tool_use_id"].as_str().unwrap_or_default()), &block["content"]);
            }
        }
    }
    out
}
