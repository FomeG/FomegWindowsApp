# Bộ công cụ cho Agent – plan & thiết kế

**Kế hoạch này đã làm xong.** Tệp giữ lại để biết vì sao bộ công cụ được làm như vậy, không cập nhật theo từng tính năng nữa. Hiện trạng: mục
"Agent tools" của [`architecture.md`](architecture.md) và [`contract-v2.md`](contract-v2.md); danh sách công cụ (tên, mô tả, tham số) là
`Toolbox::tools()` trong `src-tauri/src/core/agent_tools.rs`.

Đã chốt: MCP là chương trình riêng `fomeg-windows-app-mcp.exe` (không hỏi UAC, không cần app mở), nhúng trong exe của app rồi tự giải ra
`%LOCALAPPDATA%\fomeg-windows-app`; agent được tự quét dọn dẹp nhưng chỉ đọc kết quả quét ổ đĩa đang có; mô tả công cụ viết tiếng Anh, kết
quả tiếng Việt. Tham khảo: RustWTM `crates/wtm-ai/src/tools.rs` (Toolbox), `crates/wtm-ai/src/agent.rs` (vòng lặp tool-use),
`crates/wtm-cli/src/mcp.rs` (`wtm mcp`).

## 1. Mục tiêu

- Trợ lý AI trong app **tự tra cứu** những gì nó cần (tiến trình, cây tiến trình, khởi động, dịch vụ, cổng, ổ đĩa, dọn
  dẹp, hiệu năng, phần cứng…) thay vì bảo người dùng "gửi mình ảnh cây tiến trình". Ví dụ ở đoạn chat: hỏi "app này tốn
  bao nhiêu RAM tính cả WebView2" → agent gọi `process_tree(pid)` → tự cộng RAM cả nhánh → trả lời một con số.
- Cùng bộ tool đó mở ra ngoài như **MCP server**, để Claude Code / Claude Desktop / coding agent khác xem máy.
- **Giới hạn cứng: chỉ đọc + gợi ý.** Tool không bao giờ xoá, tắt, dừng, kết thúc hay ghi gì. Muốn thao tác thì agent viết
  khối đề xuất (`src/lib/aiActions.js`), người dùng tự xem lại và bấm trong
  popup `ActionReview` như hiện nay. MCP server không có tool thao tác (RustWTM có `--allow-control`; mình không làm).

## 2. Làm bây giờ hay đợi app đủ tính năng?

**Làm khung ngay, thêm tool dần theo tính năng.** Lý do:

- Tool chỉ là lớp mỏng đọc dữ liệu core đã có (monitor, scan, du, ports, cleanup). Phần khó và dùng chung là khung:
  định nghĩa tool, vòng lặp tool-use với 3 nhà cung cấp, giao diện "đang tra cứu…", giới hạn, MCP. Khung làm một lần.
- Đợi app xong mới làm thì phải viết rất nhiều tool một lúc, dễ lệch với code đã đổi. Làm kèm theo từng tính năng thì mỗi
  tính năng mới chỉ thêm 1–2 tool, cùng lúc với lúc viết nó (đã nhớ rõ dữ liệu).
- Các khối ngữ cảnh hiện có (`<disk_scan>`, `<ports>`, `<cleanup>`, `<system_snapshot>`) về sau thành "tool đã gọi sẵn";
  không phải bỏ đi.

Đề xuất thêm vào CLAUDE.md khi bắt đầu: *"Mỗi tính năng có dữ liệu mới phải có tool đọc tương ứng trong
`core/agent_tools.rs` (mô tả + schema + test), cùng lần với tính năng."*

## 3. Kiến trúc

```
core/agent_tools.rs   Toolbox: danh sách tool (name, description, input JSON schema) + run(name, args) -> text
        │   đọc từ AppState (mẫu monitor mới nhất, kết quả scan, du::Scan, ports, cleanup plan…) – không đo thêm
        ├── core/ai.rs        vòng lặp tool-use cho trợ lý trong app (Anthropic tool_use / OpenAI tools)
        └── bin fomeg-windows-app-mcp      MCP server (JSON-RPC 2.0 qua stdio) dùng cùng Toolbox
```

### 3.1 Toolbox (`core/agent_tools.rs`)
- Mỗi tool: `name` (snake_case, tiếng Anh như RustWTM để model hiểu tốt), `description` (tiếng Anh, nói rõ dùng khi nào),
  `inputSchema`, kết quả là **văn bản gọn** (mỗi dòng một mục, đơn vị ngắn như `du::sz`), trần 6 000 ký tự, cắt ở cuối dòng và nói
  còn bao nhiêu (danh sách dài: `offset` của trang kế). Tham số sai thì báo lỗi kèm giá trị đúng, không tự hiểu thành cái khác.
- Chỉ đọc dữ liệu đã có trong `AppState`. Tool nào cần số liệu "đang chạy" (CPU %) mà monitor đang tạm dừng/ẩn thì lấy một
  mẫu mới như RustWTM (`FRESH` 2 s, `WINDOW` 0,5 s) – không mở vòng lấy mẫu riêng.
- Bảo mật dữ liệu: lọc bí mật trong dòng lệnh (port `redact.rs` của RustWTM: `--password=`, token `sk-…`, `user:pass@`),
  công tắc "Gửi dòng lệnh" (`no_command_lines` trong `ai.json`, MCP cũng đọc). Không đọc NỘI DUNG tệp, chỉ siêu dữ liệu (tên, cỡ, ngày).

### 3.2 Vòng lặp tool-use trong app (`core/ai.rs`)
- Anthropic: gửi `tools`, nhận `tool_use` → chạy Toolbox → gửi `tool_result` (gộp mọi kết quả của một lượt), lặp.
  OpenAI/custom: `tools` + `tool_calls` → `role: tool`. Nhà cung cấp không hỗ trợ tool → chạy như hiện nay (khối ngữ cảnh).
- Giới hạn như RustWTM: ≤ 8 vòng (`TOOL_ROUNDS`), trần độ dài lịch sử gửi lại, hạn giờ; vòng cuối không cho gọi tool, bắt trả lời.
  Huỷ (nút Dừng) dừng cả vòng lặp. Lịch sử tool giữ trong `Chats` (append-only, replay đúng nhà cung cấp).
- Sự kiện mới cho UI: `ai` `{ kind: 'tool', name, args, summary }` → khung chat hiện dòng nhỏ có thể mở xem
  ("Đã xem: cây tiến trình PID 12860 · 14 tiến trình"). Không làm chậm luồng trả lời.
- Cài đặt AI: "Cho trợ lý tự tra cứu máy" (bật mặc định), "Gửi dòng lệnh" (bật, có lọc bí mật).

### 3.3 MCP server
- Vấn đề: exe release yêu cầu Admin (manifest) → coding agent khởi chạy sẽ bật UAC mỗi lần. Đề xuất **binary riêng
  `fomeg-windows-app-mcp.exe`** (cùng crate, `[[bin]]`, manifest `asInvoker`, console): tự lấy mẫu tại chỗ, không cần app đang mở.
  Dữ liệu cần Admin (Windows\Temp, tiến trình hệ thống…) ghi rõ "cần Admin".
- Giai đoạn sau (tuỳ chọn): nếu app đang mở thì `fomeg-windows-app-mcp` hỏi app qua named pipe để lấy mẫu monitor, lịch sử hiệu năng, kết
  quả quét ổ đĩa / dọn dẹp đang có. Pipe chỉ cho người dùng hiện tại, chỉ đọc.
- Hỗ trợ: `initialize`, `ping`, `tools/list`, `tools/call`, `prompts/list|get` (vd. "Vì sao máy chậm?"). Không nghe mạng.
  Tin nhắn đọc trên luồng riêng nên `ping` được trả lời cả khi một tool đang chạy.
- Cấu hình mẫu cho Claude Code: `claude mcp add fomeg-windows-app -- "C:\...\fomeg-windows-app-mcp.exe"`.

## 4. Hiệu năng & an toàn (bắt buộc)

- Tool không bật vòng lấy mẫu nào; dùng lại mẫu monitor. Tool nặng (quét dọn dẹp) có hạn giờ và trả kết quả dở dang.
- Kết quả có trần ký tự; vòng lặp có trần số vòng / thời gian / độ dài lịch sử (tránh tốn token).
- Không tool nào ghi/xoá/khởi chạy gì. Mọi thao tác đi qua popup xác nhận của người dùng. MCP không có chế độ thao tác.
- Không đọc nội dung tệp, không gửi khoá AI / tệp cấu hình; lọc bí mật trong dòng lệnh; không nghe cổng mạng.
