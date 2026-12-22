// Không mở cửa sổ console ở bản release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// Bản release nhúng sẵn fomeg-windows-app-mcp.exe (MCP server chỉ đọc, build trước bằng `npm run build:mcp`), app tự giải ra
// %LOCALAPPDATA%\fomeg-windows-app khi mở: chỉ cần phát hành một exe. Xem build.rs.
#[cfg(embed_mcp)]
static MCP_EXE: &[u8] = include_bytes!(env!("FOMEG_MCP_EXE"));
#[cfg(not(embed_mcp))]
static MCP_EXE: &[u8] = &[];

// Bản đóng gói (tauri build) mà tệp nhúng còn rỗng thì dừng ngay lúc biên dịch, không phát hành app thiếu MCP.
#[cfg(all(embed_mcp, not(dev)))]
const _: () = assert!(!MCP_EXE.is_empty(), "chưa có fomeg-windows-app-mcp.exe để nhúng: chạy npm run build:mcp");

fn main() {
    fomeg_windows_app_lib::run(MCP_EXE)
}
