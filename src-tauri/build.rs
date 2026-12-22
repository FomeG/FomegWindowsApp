// Bản release nhúng manifest đòi quyền Admin. Bản debug (cargo tauri dev / build --debug)
// dùng asInvoker để chạy được không cần UAC; đặt FOMEG_NO_ADMIN=1 để build release không đòi Admin.
//
// Nhúng MCP: bản release luôn nhúng <workspace>/target/mcp-embed/fomeg-windows-app-mcp.exe (scripts/build-mcp.mjs chép vào đó; tự chạy
// trước `npm run tauri build`). Chưa có thì tạo tệp rỗng = không nhúng. Không khai rerun-if-changed cho tệp này: rustc tự theo dõi qua
// include_bytes!, MCP đổi thì chỉ build lại exe của app (theo dõi ở đây thì cả thư viện và mọi test phải biên dịch lại).
fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=app-dev.manifest");
    println!("cargo:rerun-if-env-changed=FOMEG_NO_ADMIN");
    // tự cập nhật: CI nhúng repo + khoá công khai (src/update.rs, option_env!)
    println!("cargo:rerun-if-env-changed=FOMEG_UPDATE_REPO");
    println!("cargo:rerun-if-env-changed=FOMEG_UPDATE_PUBKEY");
    println!("cargo:rustc-check-cfg=cfg(embed_mcp)");
    let release = std::env::var("PROFILE").as_deref() == Ok("release");
    if release {
        // workspace ở gốc repo: target/ nằm cạnh src-tauri/ (cùng cách tính với scripts/build-mcp.mjs)
        let root = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("..");
        let dir = root.join(std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into())).join("mcp-embed");
        let mcp = dir.join("fomeg-windows-app-mcp.exe");
        if !mcp.is_file() {
            std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&mcp, b"")).expect("không tạo được target/mcp-embed");
        }
        println!("cargo:rustc-cfg=embed_mcp");
        println!("cargo:rustc-env=FOMEG_MCP_EXE={}", mcp.display());
    }
    // DLL liên kết thẳng chỉ nạp từ System32, không tìm trong thư mục của exe
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    let admin = release && std::env::var_os("FOMEG_NO_ADMIN").is_none();
    let manifest = if admin { include_str!("app.manifest") } else { include_str!("app-dev.manifest") };
    let attrs = tauri_build::Attributes::new()
        .windows_attributes(tauri_build::WindowsAttributes::new().app_manifest(manifest));
    tauri_build::try_build(attrs).expect("tauri-build thất bại");
}
