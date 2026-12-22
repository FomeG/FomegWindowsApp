use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fomeg_windows_app_lib::core::ai::{self, AiConfig, AiConfigUpdate, ChatStore, Chats, Stop};
use fomeg_windows_app_lib::core::util;
use serde_json::{json, Value};

const ANTHROPIC_REPLY: &str = concat!(
    "event: message_start\ndata: {\"message\":{\"usage\":{\"input_tokens\":3}}}\n\n",
    "event: content_block_start\ndata: {\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\"}}\n\n",
    "event: content_block_delta\ndata: {\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"private\"}}\n\n",
    "event: content_block_delta\ndata: {\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"signed\"}}\n\n",
    "event: content_block_stop\ndata: {\"index\":0}\n\n",
    "event: content_block_start\ndata: {\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
    "event: content_block_delta\ndata: {\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"Claude reply\"}}\n\n",
    "event: content_block_stop\ndata: {\"index\":1}\n\n",
    "event: message_delta\ndata: {\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":4}}\n\n",
    "event: message_stop\ndata: {}\n\n",
);

const OPENAI_REPLY: &str = concat!(
    ": keep-alive\r\n\r\n",
    "data:{\"choices\":[{\"delta\":{\"reasoning_content\":\"private\"}}]}\r\n\r\n",
    "data: {\"choices\":[{\"delta\":{\"reasoning\":\"more\",\"content\":\"Custom reply\"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
    "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":6}}\n\n",
    "data:[DONE]\n\n",
);

#[test]
fn anthropic_custom_and_anthropic_again_share_text_and_preserve_raw_blocks() {
    let (base, server) = mock_server(&[
        ("200 OK", "text/event-stream", ANTHROPIC_REPLY),
        ("200 OK", "text/event-stream", OPENAI_REPLY),
        ("200 OK", "text/event-stream", ANTHROPIC_REPLY),
    ]);
    let config = TempConfig::new();
    let chats = Chats::default();
    ai::set_config_at(
        &config.0,
        AiConfigUpdate {
            include_context: Some(true),
            base_url: Some(format!("{base}/")),
            api_key: Some("anthropic-test-key".into()),
            ..AiConfigUpdate::default()
        },
    )
    .unwrap();
    assert_eq!(
        send(&config.0, &chats, "first", Some("snapshot")),
        json!([
            {"chat_id":"chat", "kind":"thinking"},
            {"chat_id":"chat", "kind":"delta", "text":"Claude reply"},
            {"chat_id":"chat", "kind":"done", "stop_reason":"end_turn", "usage":{"input_tokens":3,"output_tokens":4}}
        ])
    );

    ai::set_config_at(
        &config.0,
        AiConfigUpdate {
            provider: Some("custom".into()),
            model: Some("local-model".into()),
            base_url: Some(base),
            ..AiConfigUpdate::default()
        },
    )
    .unwrap();
    assert_eq!(
        send(&config.0, &chats, "second", Some("new snapshot")),
        json!([
            {"chat_id":"chat", "kind":"thinking"},
            {"chat_id":"chat", "kind":"delta", "text":"Custom reply"},
            {"chat_id":"chat", "kind":"done", "stop_reason":"stop", "usage":{"input_tokens":5,"output_tokens":6}}
        ])
    );

    ai::set_config_at(
        &config.0,
        AiConfigUpdate {
            provider: Some("anthropic".into()),
            ..AiConfigUpdate::default()
        },
    )
    .unwrap();
    assert_eq!(send(&config.0, &chats, "third", None)[2]["kind"], "done");

    let requests = server.join().unwrap();
    let snapshot = "<system_snapshot>\nsnapshot\n</system_snapshot>";
    assert_eq!(requests[0].line, "POST /v1/messages HTTP/1.1");
    assert_eq!(requests[0].headers["x-api-key"], "anthropic-test-key");
    assert_eq!(requests[0].headers["anthropic-version"], "2026-10-21");
    assert_eq!(
        requests[0].headers["anthropic-beta"],
        "server-side-fallback-2026-07-01"
    );
    assert_eq!(
        requests[0].body["messages"][0]["content"],
        json!([
            {"type": "text", "text": snapshot}, {"type": "text", "text": "first"}
        ])
    );

    assert_eq!(requests[1].line, "POST /v1/chat/completions HTTP/1.1");
    assert!(!requests[1].headers.contains_key("authorization"));
    assert_eq!(requests[1].body["model"], "local-model");
    assert_eq!(requests[1].body["messages"][0]["role"], "system");
    assert_eq!(requests[1].body["messages"].as_array().unwrap()[1..], json!([
        {"role": "user", "content": format!("{snapshot}\n\nfirst")},
        {"role": "assistant", "content": "Claude reply"},
        {"role": "user", "content": "<system_snapshot>\nnew snapshot\n</system_snapshot>\n\nsecond"},
    ]).as_array().unwrap()[..]);
    assert_eq!(requests[1].body["stream_options"], json!({"include_usage": true}));

    let anth_history = requests[2].body["messages"].as_array().unwrap();
    assert_eq!(anth_history.len(), 5);
    assert_eq!(
        anth_history[1]["content"],
        json!([
            {"type":"thinking", "thinking":"private", "signature":"signed"},
            {"type":"text", "text":"Claude reply"}
        ])
    );
    assert_eq!(
        anth_history[3],
        json!({"role":"assistant", "content":"Custom reply"})
    );
}

/// Máy chủ tuỳ chỉnh không gửi số token: `usage` là null như hợp đồng, không phải {}.
#[test]
fn missing_token_counts_are_null() {
    let (base, server) = mock_server(&[(
        "200 OK",
        "text/event-stream",
        "data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
    )]);
    let config = TempConfig::new();
    ai::set_config_at(
        &config.0,
        AiConfigUpdate {
            provider: Some("custom".into()),
            model: Some("local-model".into()),
            base_url: Some(base),
            ..AiConfigUpdate::default()
        },
    )
    .unwrap();
    let events = send(&config.0, &Chats::default(), "hi", None);
    server.join().unwrap();
    assert_eq!(events[1], json!({"chat_id":"chat", "kind":"done", "stop_reason":"stop", "usage":null}));
}

const ANTHROPIC_TOOL_USE: &str = concat!(
    "event: message_start\ndata: {\"message\":{\"usage\":{\"input_tokens\":10}}}\n\n",
    "event: content_block_start\ndata: {\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
    "event: content_block_delta\ndata: {\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Checking.\"}}\n\n",
    "event: content_block_stop\ndata: {\"index\":0}\n\n",
    "event: content_block_start\ndata: {\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"tu_1\",\"name\":\"process_tree\",\"input\":{}}}\n\n",
    "event: content_block_delta\ndata: {\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"pid\\\":\"}}\n\n",
    "event: content_block_delta\ndata: {\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"42}\"}}\n\n",
    "event: content_block_stop\ndata: {\"index\":1}\n\n",
    "event: message_delta\ndata: {\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":7}}\n\n",
    "event: message_stop\ndata: {}\n\n",
);

const OPENAI_TOOL_CALL: &str = concat!(
    "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"services\",\"arguments\":\"\"}}]}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"name\\\":\\\"x\\\"}\"}}]}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
    "data:[DONE]\n\n",
);

#[test]
fn tool_loop_runs_read_only_tools_and_resends_results_on_both_wires() {
    let (base, server) = mock_server(&[
        ("200 OK", "text/event-stream", ANTHROPIC_TOOL_USE),
        ("200 OK", "text/event-stream", ANTHROPIC_REPLY),
        ("200 OK", "text/event-stream", OPENAI_TOOL_CALL),
        ("200 OK", "text/event-stream", OPENAI_REPLY),
    ]);
    let config = TempConfig::new();
    let chats = Chats::default();
    ai::set_config_at(
        &config.0,
        AiConfigUpdate {
            base_url: Some(base.clone()),
            api_key: Some("anthropic-test-key".into()),
            ..AiConfigUpdate::default()
        },
    )
    .unwrap();
    let events = send_with_tools(&config.0, &chats, "how much RAM");
    let kinds: Vec<&str> = events.as_array().unwrap().iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["delta", "tool", "tool", "delta", "thinking", "delta", "done"]);
    assert_eq!(events[1]["phase"], "start");
    assert_eq!(events[1]["name"], "process_tree");
    assert_eq!(events[1]["args"], json!({"pid": 42}));
    assert_eq!(events[2]["phase"], "done");
    assert_eq!(events[2]["ok"], true);
    assert_eq!(events[3]["text"], "\n\n");
    assert_eq!(events[6]["usage"], json!({"input_tokens": 13, "output_tokens": 11}));

    ai::set_config_at(
        &config.0,
        AiConfigUpdate {
            provider: Some("custom".into()),
            target: Some("custom".into()),
            model: Some("local-model".into()),
            base_url: Some(base),
            ..AiConfigUpdate::default()
        },
    )
    .unwrap();
    let events = send_with_tools(&config.0, &chats, "services?");
    let kinds: Vec<&str> = events.as_array().unwrap().iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["tool", "tool", "thinking", "delta", "done"]);
    assert_eq!(events[0]["args"], json!({"name": "x"}));

    let requests = server.join().unwrap();
    // Claude: mô tả tool + lời dặn tool trong system, vòng 2 gửi lại tool_use và tool_result
    assert_eq!(requests[0].body["tools"][0]["name"], "process_tree");
    assert!(requests[0].body["tools"][0]["input_schema"].is_object());
    assert!(requests[0].body["system"][0]["text"].as_str().unwrap().contains("CHỈ ĐỌC"));
    let m = requests[1].body["messages"].as_array().unwrap();
    assert_eq!(m.len(), 3);
    assert_eq!(m[1]["content"][1]["type"], "tool_use");
    assert_eq!(m[1]["content"][1]["input"], json!({"pid": 42}));
    assert_eq!(m[2]["content"][0], json!({"type":"tool_result","tool_use_id":"tu_1","content":"RESULT process_tree","is_error":false}));
    // OpenAI-compatible: lượt Claude trước chỉ còn câu hỏi + câu trả lời; vòng 2 có tool_calls + role tool
    assert_eq!(requests[2].body["tools"][0]["type"], "function");
    let m = requests[2].body["messages"].as_array().unwrap();
    assert_eq!(m.len(), 4);
    assert_eq!(m[2], json!({"role":"assistant","content":"Checking.\n\nClaude reply"}));
    let m = requests[3].body["messages"].as_array().unwrap();
    assert_eq!(m[4]["tool_calls"][0]["function"]["name"], "services");
    assert_eq!(m[5], json!({"role":"tool","tool_call_id":"call_1","content":"RESULT services"}));
}

#[test]
fn saved_chat_reopens_and_the_model_gets_the_same_history() {
    let (base, server) = mock_server(&[
        ("200 OK", "text/event-stream", ANTHROPIC_TOOL_USE),
        ("200 OK", "text/event-stream", ANTHROPIC_REPLY),
        ("200 OK", "text/event-stream", ANTHROPIC_REPLY),
        ("200 OK", "text/event-stream", OPENAI_REPLY),
    ]);
    let config = TempConfig::new();
    let dir = config.0.parent().unwrap().join("chats");
    ai::set_config_at(
        &config.0,
        AiConfigUpdate {
            base_url: Some(base.clone()),
            api_key: Some("anthropic-test-key".into()),
            ..AiConfigUpdate::default()
        },
    )
    .unwrap();

    // Lần chạy 1: một lượt có tool, được lưu ra đĩa khi xong.
    let chats = Chats::with_store(ChatStore::at(dir.clone(), config.0.clone()));
    let events = send_in(&config.0, &chats, "ctest0001", "how much RAM", true);
    assert_eq!(events.as_array().unwrap().last().unwrap()["kind"], "done");
    assert!(dir.join("ctest0001.chat").exists());
    drop(chats);

    // Lần chạy 2 (khởi động lại): mở lại từ đĩa, giao diện thấy đúng các tin nhắn và bước tra cứu.
    let chats = Chats::with_store(ChatStore::at(dir, config.0.clone()));
    let view = serde_json::to_value(chats.open_saved("ctest0001").unwrap().unwrap()).unwrap();
    assert_eq!(
        view["msgs"][0],
        json!({"role": "user", "text": "how much RAM", "disk": false, "ports": false, "cleanup": false})
    );
    assert_eq!(view["msgs"][1]["text"], "Checking.\n\nClaude reply");
    assert_eq!(view["msgs"][1]["tools"][0]["name"], "process_tree");
    assert_eq!(view["msgs"][1]["tools"][0]["done"], true);
    assert_eq!(view["msgs"][1]["tools"][0]["ok"], true);
    send_in(&config.0, &chats, "ctest0001", "second", true);
    let list = chats.saved_list().unwrap().chats;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].turns, 2);
    assert_eq!(list[0].title, "how much RAM");

    // Đổi nhà cung cấp sau khi mở lại: lịch sử vẫn đủ, lời nhắc chỉ ở lượt đầu sau khi mở lại.
    ai::set_config_at(
        &config.0,
        AiConfigUpdate {
            provider: Some("custom".into()),
            target: Some("custom".into()),
            model: Some("local-model".into()),
            base_url: Some(base),
            ..AiConfigUpdate::default()
        },
    )
    .unwrap();
    send_in(&config.0, &chats, "ctest0001", "third", false);

    let requests = server.join().unwrap();
    // Claude nhận lại đúng lịch sử của lần chạy trước (tool_use + tool_result), không còn khối thinking nào.
    let m = requests[2].body["messages"].as_array().unwrap();
    assert_eq!(m.len(), 5);
    assert_eq!(m[0], requests[0].body["messages"][0]);
    assert_eq!(m[1], requests[1].body["messages"][1]);
    assert_eq!(m[1]["content"][1]["type"], "tool_use");
    assert_eq!(m[2], requests[1].body["messages"][2]);
    assert_eq!(m[3], json!({"role": "assistant", "content": [{"type": "text", "text": "Claude reply"}]}));
    assert_eq!(m[4]["role"], "user");
    assert!(m[4]["content"][0]["text"].as_str().unwrap().starts_with("<resumed_chat>\n"));
    assert_eq!(m[4]["content"][1], json!({"type": "text", "text": "second"}));
    let wire = serde_json::to_string(&requests[2].body["messages"]).unwrap();
    assert!(!wire.contains("\"thinking\"") && !wire.contains("redacted_thinking") && !wire.contains("signed"));

    let m = requests[3].body["messages"].as_array().unwrap();
    assert_eq!(m.len(), 6);
    assert_eq!(m[0]["role"], "system");
    assert_eq!(m[1], json!({"role": "user", "content": "how much RAM"}));
    assert_eq!(m[2], json!({"role": "assistant", "content": "Checking.\n\nClaude reply"}));
    let resumed = m[3]["content"].as_str().unwrap();
    assert!(resumed.starts_with("<resumed_chat>\n") && resumed.ends_with("\n\nsecond"), "{resumed}");
    assert_eq!(m[4], json!({"role": "assistant", "content": "Claude reply"}));
    assert_eq!(m[5], json!({"role": "user", "content": "third"}));
}

/// Cấu hình tạm: nhà cung cấp `provider`, máy chủ thử `base`.
fn config_for(provider: &str, base: &str) -> TempConfig {
    let config = TempConfig::new();
    ai::set_config_at(
        &config.0,
        AiConfigUpdate {
            provider: Some(provider.into()),
            target: Some(provider.into()),
            model: (provider == "custom").then(|| "local-model".into()),
            base_url: Some(base.into()),
            api_key: (provider == "anthropic").then(|| "anthropic-test-key".into()),
            ..AiConfigUpdate::default()
        },
    )
    .unwrap();
    config
}

fn kinds(events: &Value) -> Vec<&str> {
    events.as_array().unwrap().iter().map(|e| e["kind"].as_str().unwrap()).collect()
}

/// DeepSeek: gọi tool kèm phần suy luận, và bắt buộc nhận lại nó.
const REASONED_CALL: &str = concat!(
    "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"look\"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"services\",\"arguments\":\"{}\"},\"extra_content\":{\"sig\":\"s1\"}}]}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
    "data: [DONE]\n\n",
);
const REASONED_ANSWER: &str = concat!(
    "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"done\"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"content\":\"Answer\"},\"finish_reason\":\"stop\"}]}\n\n",
    "data: [DONE]\n\n",
);
const NEEDS_REASONING: &str = r#"{"error":{"message":"The reasoning_content in the thinking mode must be passed back to the API."}}"#;

#[test]
fn a_server_that_needs_its_reasoning_back_gets_it() {
    let (base, server) = mock_server(&[
        ("200 OK", "text/event-stream", REASONED_CALL),
        ("200 OK", "text/event-stream", REASONED_ANSWER),
        ("200 OK", "text/event-stream", REASONED_ANSWER),
        // mở lại từ đĩa: bản lưu không có phần suy luận, máy chủ từ chối một lần
        ("400 Bad Request", "application/json", NEEDS_REASONING),
        ("200 OK", "text/event-stream", REASONED_ANSWER),
    ]);
    let config = config_for("custom", &base);
    let dir = config.0.parent().unwrap().join("chats");
    let chats = Chats::with_store(ChatStore::at(dir.clone(), config.0.clone()));
    let events = send_in(&config.0, &chats, "creason01", "one", true);
    assert_eq!(kinds(&events), ["thinking", "tool", "tool", "thinking", "delta", "done"]);
    assert!(events[5].get("notes").is_none());
    send_in(&config.0, &chats, "creason01", "two", true);
    drop(chats);

    let chats = Chats::with_store(ChatStore::at(dir, config.0.clone()));
    chats.open_saved("creason01").unwrap().unwrap();
    let events = send_in(&config.0, &chats, "creason01", "three", true);
    assert_eq!(kinds(&events), ["thinking", "delta", "done"]);
    assert!(events[2].get("notes").is_none());

    let requests = server.join().unwrap();
    let call = &requests[1].body["messages"][2];
    assert_eq!(call["reasoning_content"], "look");
    assert_eq!(call["tool_calls"][0]["extra_content"], json!({"sig": "s1"}));
    let m = requests[2].body["messages"].as_array().unwrap();
    assert_eq!(m[2]["reasoning_content"], "look");
    assert_eq!(m[4], json!({"role": "assistant", "content": "Answer", "reasoning_content": "done"}));
    let saved = serde_json::to_string(&requests[3].body["messages"]).unwrap();
    assert!(!saved.contains("reasoning_content") && !saved.contains("extra_content"), "{saved}");
    let m = requests[4].body["messages"].as_array().unwrap();
    assert!(requests[4].body["tools"].is_array());
    assert_eq!(m.iter().filter(|m| m["role"] == "assistant").count(), 3);
    assert!(m.iter().filter(|m| m["role"] == "assistant").all(|m| m["reasoning_content"] == ""));
}

/// Máy chủ nhận tool nhưng từ chối kết quả gửi lại: câu trả lời vẫn dựa trên những gì đã tra cứu, và người dùng được báo.
#[test]
fn rejected_lookup_results_are_sent_as_text() {
    let (base, server) = mock_server(&[
        ("200 OK", "text/event-stream", OPENAI_TOOL_CALL),
        ("400 Bad Request", "application/json", r#"[{"error":{"message":"Function call is missing a thought_signature"}}]"#),
        ("200 OK", "text/event-stream", OPENAI_REPLY),
        // câu sau: OpenRouter không có máy chủ nào nhận tool
        ("404 Not Found", "application/json", r#"{"error":{"message":"No endpoints found that support tool use"}}"#),
        ("200 OK", "text/event-stream", OPENAI_REPLY),
        ("400 Bad Request", "application/json", r#"{"detail":[{"msg":"bad model"}]}"#),
        ("400 Bad Request", "application/json", r#"{"detail":[{"msg":"bad model"}]}"#),
        ("400 Bad Request", "application/json", r#"{"detail":[{"msg":"bad model"}]}"#),
    ]);
    let config = config_for("custom", &base);
    let chats = Chats::default();
    let events = send_with_tools(&config.0, &chats, "one");
    assert_eq!(kinds(&events), ["tool", "tool", "thinking", "delta", "done"]);
    assert_eq!(events[4]["notes"], json!(["no_lookups"]));
    let events = send_with_tools(&config.0, &chats, "two");
    assert_eq!(events.as_array().unwrap().last().unwrap()["notes"], json!(["no_lookups"]));
    let events = send_with_tools(&config.0, &chats, "three");
    assert_eq!(events, json!([{"chat_id": "chat", "kind": "error", "message": "Custom trả về lỗi HTTP 400. bad model"}]));

    let requests = server.join().unwrap();
    let last = &requests[2].body;
    assert!(last.get("tools").is_none());
    let m = last["messages"].as_array().unwrap();
    assert_eq!(m.len(), 2);
    assert_eq!(m[1]["content"], "<tool_results>\n[services {\"name\":\"x\"}]\nRESULT services\n\n\n</tool_results>\n\none");
    // câu sau vẫn có kết quả đó, dưới dạng chữ
    let m = requests[3].body["messages"].as_array().unwrap();
    assert_eq!(m.len(), 4);
    assert!(m[1]["content"].as_str().unwrap().contains("RESULT services"));
    assert!(requests[3].body["tools"].is_array() && requests[4].body.get("tools").is_none());
    // lỗi không rõ nguyên nhân: bỏ `stream_options` trước, rồi mới bỏ tool
    let sent = |i: usize| (requests[i].body.get("tools").is_some(), requests[i].body.get("stream_options").is_some());
    assert_eq!([sent(5), sent(6), sent(7)], [(true, true), (true, false), (false, false)]);
}

/// Máy chủ tuỳ chỉnh từ chối `stream_options`: gửi lại ngay không kèm nó, các câu sau cũng không; số token thấp bất thường
/// thì người dùng được báo.
#[test]
fn a_custom_server_may_refuse_the_token_count_or_cut_the_question() {
    const CUT: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"Short\"},\"finish_reason\":\"stop\"}]}\n\ndata: {\"choices\":[],\"usage\":{\"prompt_tokens\":4096,\"completion_tokens\":2}}\n\ndata: [DONE]\n\n";
    let (base, server) = mock_server(&[
        ("422 Unprocessable Entity", "application/json", r#"{"detail":[{"msg":"extra fields not permitted: stream_options"}]}"#),
        ("200 OK", "text/event-stream", OPENAI_REPLY),
        ("200 OK", "text/event-stream", CUT),
    ]);
    let config = config_for("custom", &base);
    let chats = Chats::default();
    let events = send_with_tools(&config.0, &chats, "one");
    assert_eq!(kinds(&events), ["thinking", "delta", "done"]);
    assert!(events[2].get("notes").is_none());
    let events = send_with_tools(&config.0, &chats, "two");
    assert_eq!(events[1]["notes"], json!(["short_context"]));

    let requests = server.join().unwrap();
    assert!(requests.iter().all(|r| r.body["tools"].is_array()));
    assert_eq!([0, 1, 2].map(|i| requests[i].body.get("stream_options").is_some()), [true, false, false]);
}

/// Nhớ đệm cuộc trò chuyện của Claude: có ở mọi yêu cầu; máy chủ trung gian không biết trường đó thì gửi lại không kèm nó.
#[test]
fn claude_requests_are_cached_unless_the_server_refuses() {
    let (base, server) = mock_server(&[
        ("200 OK", "text/event-stream", ANTHROPIC_REPLY),
        ("400 Bad Request", "application/json", r#"{"error":{"type":"invalid_request_error","message":"cache_control: Extra inputs are not permitted"}}"#),
        ("200 OK", "text/event-stream", ANTHROPIC_REPLY),
        ("200 OK", "text/event-stream", ANTHROPIC_REPLY),
    ]);
    let config = config_for("anthropic", &base);
    let chats = Chats::default();
    for text in ["one", "two", "three"] {
        assert_eq!(kinds(&send(&config.0, &chats, text, None)), ["thinking", "delta", "done"]);
    }
    let requests = server.join().unwrap();
    let cached: Vec<bool> = requests.iter().map(|r| r.body["cache_control"] == json!({"type": "ephemeral"})).collect();
    assert_eq!(cached, [true, true, false, false]);
}

/// Các vòng tra cứu của một câu hỏi dùng chung một kết nối (mở kết nối mới mỗi vòng tốn thêm bắt tay TCP + TLS).
#[test]
fn look_up_rounds_share_one_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let config = config_for("custom", &format!("http://{}/v1", listener.local_addr().unwrap()));
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        for body in [OPENAI_TOOL_CALL, OPENAI_REPLY] {
            read_request(&mut stream);
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let prepared = AiConfig::load(&config.0).unwrap().prepare_send().unwrap();
    let mut run = |_: &str, _: &Value| {
        thread::sleep(Duration::from_millis(100));
        Ok("RESULT".to_owned())
    };
    let defs = vec![json!({"name": "services", "description": "services", "inputSchema": {"type": "object", "properties": {}}})];
    let kit = ai::ToolKit { defs, run: &mut run, label: |_| "dữ liệu" };
    let last = RefCell::new(Value::Null);
    Chats::default().send(prepared, "chat", "one", None, &[], Some(kit), &Stop::default(), &|e| *last.borrow_mut() = serde_json::to_value(e).unwrap());
    assert_eq!(last.into_inner()["kind"], "done");
    server.join().unwrap();
}

/// Mất kết nối giữa câu trả lời: báo lỗi, câu sau vẫn thấy phần đã trả lời; "Thử lại" thì hỏi như chưa có lượt đó.
#[test]
fn an_answer_cut_by_the_network_can_be_continued_or_retried() {
    const CUT: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"First half\"}}]}\n\n";
    let (base, server) = mock_server(&[
        ("200 OK", "text/event-stream", CUT),
        ("200 OK", "text/event-stream", CUT),
        ("200 OK", "text/event-stream", OPENAI_REPLY),
    ]);
    let config = config_for("custom", &base);
    let chats = Chats::default();
    assert_eq!(kinds(&send(&config.0, &chats, "one", Some("snapshot"))), ["delta", "error"]);
    assert_eq!(kinds(&send(&config.0, &chats, "two", None)), ["delta", "error"]);
    chats.forget_unanswered("chat", "two");
    assert_eq!(kinds(&send(&config.0, &chats, "two", None)), ["thinking", "delta", "done"]);

    let requests = server.join().unwrap();
    let messages = |i: usize| requests[i].body["messages"].as_array().unwrap()[1..].to_vec();
    assert_eq!(messages(1), messages(2));
    let m = messages(2);
    assert_eq!((m.len(), &m[0]["content"], &m[2]["content"]), (3, &json!("one"), &json!("two")));
    assert!(m[1]["content"].as_str().unwrap().starts_with("First half\n\n("));
}

/// Vòng cuối không cho gọi tool mà model vẫn chỉ gọi tool: hỏi thêm một lần không đưa tool, thay vì kết thúc không có chữ nào.
#[test]
fn a_model_that_only_calls_tools_is_asked_once_more_without_them() {
    const CALL: MockReply = ("200 OK", "text/event-stream", OPENAI_TOOL_CALL);
    let (base, server) = mock_server(&[CALL, CALL, CALL, CALL, CALL, CALL, CALL, CALL, ("200 OK", "text/event-stream", OPENAI_REPLY)]);
    let config = config_for("custom", &base);
    let events = send_with_tools(&config.0, &Chats::default(), "one");
    let done = events.as_array().unwrap().last().unwrap();
    assert_eq!((&done["kind"], done.get("notes")), (&json!("done"), None));
    assert_eq!(kinds(&events).iter().filter(|k| **k == "tool").count(), 14);
    let requests = server.join().unwrap();
    assert_eq!(requests[7].body["tool_choice"], "none");
    assert!(requests[8].body.get("tools").is_none());
    assert_eq!(requests[8].body["messages"][1]["content"].as_str().unwrap().matches("RESULT services").count(), 7);
}

/// HTTPS dùng kho chứng chỉ của Windows: thiếu tính năng `platform-verifier` của ureq là app tắt ngay ở yêu cầu đầu tiên.
#[test]
fn https_does_not_crash_the_app() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let config = config_for("custom", &format!("https://{}/v1", listener.local_addr().unwrap()));
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut hello = [0; 5];
        stream.read_exact(&mut hello).unwrap();
        hello
    });
    let error = AiConfig::load(&config.0).unwrap().list_models("custom").unwrap_err();
    assert!(error.contains("127.0.0.1"), "{error}");
    assert_eq!(server.join().unwrap()[0], 0x16, "bắt tay TLS");
}

/// Dừng khi máy chủ nhận câu hỏi rồi im lặng: lượt kết thúc ngay, câu sau gửi được, log.txt không có gì về câu hỏi.
#[test]
fn stop_ends_a_question_the_server_never_answers() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let config = config_for("custom", &base);
    let chats = Chats::default();
    for text in ["one", "two"] {
        let stop = Stop::default();
        let (events, waited) = thread::scope(|s| {
            let turn = s.spawn(|| {
                let events = send_until(&config.0, &chats, text, &stop);
                (events, Instant::now())
            });
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            read_request(&mut stream);
            let asked = Instant::now();
            stop.stop();
            let (events, ended) = turn.join().unwrap();
            (events, ended - asked)
        });
        assert_eq!(events, json!([{"chat_id": "chat", "kind": "done", "stop_reason": "cancelled", "usage": null}]));
        assert!(waited < Duration::from_secs(1), "{waited:?}");
    }
}

const REFUSED: &str = concat!(
    "event: message_start\ndata: {\"message\":{\"usage\":{\"input_tokens\":3}}}\n\n",
    "event: message_delta\ndata: {\"delta\":{\"stop_reason\":\"refusal\",\"stop_details\":{\"type\":\"refusal\",\"explanation\":\"Because.\"}},\"usage\":{\"output_tokens\":0}}\n\n",
    "event: message_stop\ndata: {}\n\n",
);

#[test]
fn a_refused_question_does_not_reach_the_model_again() {
    let (base, server) = mock_server(&[
        ("200 OK", "text/event-stream", REFUSED),
        ("200 OK", "text/event-stream", ANTHROPIC_REPLY),
        // Claude không nhận khối thinking cũ: gửi lại một lần không kèm chúng, câu sau nữa cũng không
        ("400 Bad Request", "application/json", r#"{"error":{"type":"invalid_request_error","message":"messages.1.content.0: Invalid `signature` in `thinking` block."}}"#),
        ("200 OK", "text/event-stream", ANTHROPIC_REPLY),
        ("200 OK", "text/event-stream", ANTHROPIC_REPLY),
    ]);
    let config = config_for("anthropic", &base);
    let chats = Chats::default();
    let events = send(&config.0, &chats, "refused question", None);
    assert_eq!(events, json!([{"chat_id": "chat", "kind": "error", "message": "Claude từ chối trả lời yêu cầu này. Because."}]));
    for text in ["one", "two", "three"] {
        assert_eq!(kinds(&send(&config.0, &chats, text, None)), ["thinking", "delta", "done"]);
    }

    let requests = server.join().unwrap();
    assert_eq!(requests[1].body["messages"], json!([{"role": "user", "content": [{"type": "text", "text": "one"}]}]));
    assert_eq!(requests[2].body["messages"][1]["content"][0]["type"], "thinking");
    assert_eq!(requests[3].body["messages"][1]["content"], json!([{"type": "text", "text": "Claude reply"}]));
    let m = requests[4].body["messages"].as_array().unwrap();
    assert_eq!(m[1]["content"], json!([{"type": "text", "text": "Claude reply"}]));
    assert_eq!(m[3]["content"][0]["type"], "thinking"); // lượt mới hơn thì vẫn giữ
}

#[test]
fn temporary_errors_are_retried_and_lasting_ones_are_not() {
    let (base, server) = mock_server(&[
        ("529 Overloaded\r\nRetry-After: 0", "application/json", r#"{"error":{"type":"overloaded_error","message":"Overloaded"}}"#),
        ("200 OK\r\nX-Note: overloaded in the stream", "text/event-stream", "event: error\ndata: {\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n"),
        ("200 OK", "text/event-stream", ANTHROPIC_REPLY),
        // hết hạn mức chi tiêu, máy chủ bảo đừng thử lại, chờ quá lâu: báo ngay
        ("429 Too Many Requests\r\nRetry-After: 0", "application/json", r#"{"error":{"type":"rate_limit_error","message":"Limit.","details":{"error_code":"enforced_spend_limit_reached"}}}"#),
        ("500 Internal Server Error\r\nX-Should-Retry: false", "application/json", "{}"),
        ("429 Too Many Requests\r\nRetry-After: 300", "application/json", "{}"),
    ]);
    let config = config_for("anthropic", &base);
    let chats = Chats::default();
    assert_eq!(kinds(&send(&config.0, &chats, "one", None)), ["retry", "retry", "thinking", "delta", "done"]);
    for expected in [
        "Tài khoản Claude đã hết tiền hoặc chạm hạn mức chi tiêu. Hãy kiểm tra phần thanh toán trên trang của nhà cung cấp. Limit.",
        "Máy chủ Claude đang quá tải/lỗi, thử lại sau.",
        "Bị giới hạn tốc độ, thử lại sau ít phút.",
    ] {
        assert_eq!(send(&config.0, &chats, "two", None), json!([{"chat_id": "chat", "kind": "error", "message": expected}]));
    }
    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 6);
    assert_eq!(requests[0].body, requests[2].body);

    // máy chủ tuỳ chỉnh chưa chạy: báo ngay, không bắt đợi
    let config = config_for("custom", &base);
    let started = Instant::now();
    assert_eq!(kinds(&send(&config.0, &chats, "three", None)), ["error"]);
    assert!(started.elapsed() < Duration::from_secs(4), "{:?}", started.elapsed());
}

fn send_with_tools(config: &Path, chats: &Chats, text: &str) -> Value {
    send_in(config, chats, "chat", text, true)
}

fn send_in(config: &Path, chats: &Chats, chat_id: &str, text: &str, tools: bool) -> Value {
    let events = RefCell::new(Vec::new());
    let prepared = AiConfig::load(config).unwrap().prepare_send().unwrap();
    let mut run = |name: &str, _: &Value| Ok(format!("RESULT {name}"));
    let defs = vec![
        json!({"name": "process_tree", "description": "tree", "inputSchema": {"type": "object", "properties": {"pid": {"type": "integer"}}}}),
        json!({"name": "services", "description": "services", "inputSchema": {"type": "object", "properties": {}}}),
    ];
    let kit = if tools {
        Some(ai::ToolKit { defs, run: &mut run, label: |_| "dữ liệu" })
    } else {
        None
    };
    chats.send(prepared, chat_id, text, None, &[], kit, &Stop::default(), &|event| {
        events.borrow_mut().push(serde_json::to_value(event).unwrap());
    });
    Value::Array(events.into_inner())
}

#[test]
fn listing_uses_saved_provider_credentials_and_maps_http_errors() {
    let (base, server) = mock_server(&[
        (
            "200 OK",
            "application/json",
            r#"{"models":["z",{"id":"a"},{"name":"z"},{"model":"b"}]}"#,
        ),
        (
            "401 Unauthorized",
            "application/json",
            r#"{"error":{"message":"Rejected custom-test-key"}}"#,
        ),
        (
            "200 OK",
            "application/json",
            r#"{"data":[{"id":"claude-z"},{"id":"claude-a"}]}"#,
        ),
    ]);
    let config = TempConfig::new();
    for (provider, key) in [
        ("anthropic", "anthropic-test-key"),
        ("custom", "custom-test-key"),
    ] {
        ai::set_config_at(
            &config.0,
            AiConfigUpdate {
                target: Some(provider.into()),
                base_url: Some(base.clone()),
                api_key: Some(key.into()),
                ..AiConfigUpdate::default()
            },
        )
        .unwrap();
    }

    let config = AiConfig::load(&config.0).unwrap();
    assert_eq!(config.list_models("custom").unwrap(), ["a", "b", "z"]);
    assert_eq!(
        config.list_models("custom").unwrap_err(),
        "API key không hợp lệ. Rejected [đã ẩn]"
    );
    assert_eq!(
        config.list_models("anthropic").unwrap(),
        ["claude-a", "claude-z"]
    );

    let requests = server.join().unwrap();
    let lines: Vec<&str> = requests.iter().map(|r| r.line.as_str()).collect();
    assert_eq!(lines, ["GET /v1/models HTTP/1.1", "GET /v1/models HTTP/1.1", "GET /v1/models?limit=1000 HTTP/1.1"]);
    assert_eq!(
        requests[0].headers["authorization"],
        "Bearer custom-test-key"
    );
    assert_eq!(requests[2].headers["x-api-key"], "anthropic-test-key");
    assert_eq!(requests[2].headers["anthropic-version"], "2026-10-21");
    assert!(!requests[2].headers.contains_key("anthropic-beta"));
}

fn send(config: &Path, chats: &Chats, text: &str, context: Option<&str>) -> Value {
    send_full(config, chats, text, context, &Stop::default())
}

fn send_until(config: &Path, chats: &Chats, text: &str, stop: &Stop) -> Value {
    send_full(config, chats, text, None, stop)
}

fn send_full(config: &Path, chats: &Chats, text: &str, context: Option<&str>, stop: &Stop) -> Value {
    let events = RefCell::new(Vec::new());
    let prepared = AiConfig::load(config).unwrap().prepare_send().unwrap();
    chats.send(
        prepared,
        "chat",
        text,
        context.map(str::to_owned),
        &[],
        None,
        stop,
        &|event| {
            events
                .borrow_mut()
                .push(serde_json::to_value(event).unwrap());
        },
    );
    Value::Array(events.into_inner())
}

struct TempConfig(PathBuf);

// Bộ đếm để hai test chạy song song không trùng thư mục (đồng hồ Windows có độ phân giải thấp).
static TEMP_SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

impl TempConfig {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        util::use_test_data_dir(); // các lỗi máy chủ được ghi vào log.txt
        let seq = TEMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("fomeg-ai-http-{}-{stamp}-{seq}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir.join("ai.json"))
    }
}

impl Drop for TempConfig {
    fn drop(&mut self) {
        // thư mục tạm riêng của test (có thể có thêm `chats\`)
        let _ = fs::remove_dir_all(self.0.parent().unwrap());
    }
}

struct CapturedRequest {
    line: String,
    headers: BTreeMap<String, String>,
    body: Value,
}

type MockReply = (&'static str, &'static str, &'static str);

fn mock_server(replies: &'static [MockReply]) -> (String, JoinHandle<Vec<CapturedRequest>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let worker = thread::spawn(move || {
        replies.iter().map(|(status, mime, body)| {
            let mut stream = accept(&listener);
            let request = read_request(&mut stream);
            write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            request
        }).collect()
    });
    (url, worker)
}

fn accept(listener: &TcpListener) -> TcpStream {
    let timeout = Duration::from_secs(5);
    let deadline = Instant::now() + timeout;
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(timeout)).unwrap();
                stream.set_write_timeout(Some(timeout)).unwrap();
                return stream;
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(err) => panic!("Máy chủ thử nghiệm không nhận được yêu cầu: {err}"),
        }
    }
}

fn read_request(stream: &mut TcpStream) -> CapturedRequest {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let mut headers = BTreeMap::new();
    loop {
        let mut header = String::new();
        assert_ne!(reader.read_line(&mut header).unwrap(), 0);
        if header == "\r\n" {
            break;
        }
        let (key, value) = header.split_once(':').unwrap();
        headers.insert(key.to_ascii_lowercase(), value.trim().to_owned());
    }
    let size = headers
        .get("content-length")
        .map_or(0, |length| length.parse().unwrap());
    assert!(size <= 64 * 1024);
    let mut body = vec![0; size];
    reader.read_exact(&mut body).unwrap();
    let body = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap()
    };
    CapturedRequest {
        line: line.trim_end().to_owned(),
        headers,
        body,
    }
}
