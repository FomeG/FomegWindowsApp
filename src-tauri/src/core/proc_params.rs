//! Thư mục làm việc và biến môi trường của một tiến trình đang chạy, đọc từ khối tham số khởi động trong bộ nhớ của nó.
//! "Khởi động lại" cần cả hai: chương trình mở bằng đường dẫn tương đối (`node server.js`) hỏng ngay nếu thiếu.
//! Biến môi trường có thể chứa mật khẩu và khoá: chỉ chuyển cho tiến trình thay thế, không ghi log, không gửi cho giao
//! diện hay trợ lý AI.
use std::ffi::c_void;
use std::mem::size_of_val;

use windows::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation, ProcessWow64Information, PROCESSINFOCLASS};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Threading::PROCESS_BASIC_INFORMATION;

/// Khối môi trường lớn hơn mức này coi như đọc sai chỗ.
const MAX_ENV: u64 = 4 << 20;

pub struct StartParams {
    /// Thư mục làm việc, không có NUL ở cuối.
    pub dir: Vec<u16>,
    /// Khối `TÊN=giá trị\0…\0\0` như CreateProcessW cần.
    pub env: Vec<u16>,
}

/// Vị trí các trường trong PEB và RTL_USER_PROCESS_PARAMETERS.
struct Layout {
    pointer: usize,
    params: u64,
    dir: u64,
    env: u64,
    env_size: u64,
}
const X64: Layout = Layout { pointer: 8, params: 0x20, dir: 0x38, env: 0x80, env_size: 0x3F0 };
const WOW64: Layout = Layout { pointer: 4, params: 0x10, dir: 0x24, env: 0x48, env_size: 0x290 };

/// None = không đọc được hoặc dữ liệu không hợp lệ. `process` cần quyền QUERY_LIMITED_INFORMATION và VM_READ.
pub fn read(process: HANDLE) -> Option<StartParams> {
    // Tiến trình 32-bit có PEB riêng; 0 = tiến trình 64-bit.
    let mut peb32 = 0usize;
    query(process, ProcessWow64Information, &mut peb32)?;
    let (layout, peb) = if peb32 != 0 {
        (WOW64, peb32 as u64)
    } else {
        let mut basic = PROCESS_BASIC_INFORMATION::default();
        query(process, ProcessBasicInformation, &mut basic)?;
        (X64, basic.PebBaseAddress as u64)
    };
    let params = number(process, peb.checked_add(layout.params)?, layout.pointer)?;
    let at = |offset: u64| params.checked_add(offset);

    // UNICODE_STRING: độ dài (byte), sức chứa, rồi con trỏ căn theo cỡ con trỏ.
    let len = number(process, at(layout.dir)?, 2)?;
    let text = number(process, at(layout.dir + layout.pointer as u64)?, layout.pointer)?;
    let dir = chars(process, text, len)?;
    if dir.is_empty() || dir.contains(&0) {
        return None;
    }

    let size = number(process, at(layout.env_size)?, layout.pointer)?;
    if size > MAX_ENV {
        return None;
    }
    let mut env = chars(process, number(process, at(layout.env)?, layout.pointer)?, size)?;
    let end = env.windows(2).position(|pair| pair == [0, 0])?;
    env.truncate(end + 2);
    Some(StartParams { dir, env })
}

fn query<T>(process: HANDLE, class: PROCESSINFOCLASS, out: &mut T) -> Option<()> {
    let bytes = size_of_val(out) as u32;
    // Bộ đệm là chính biến nhận, đúng cỡ của lớp thông tin.
    unsafe { NtQueryInformationProcess(process, class, std::ptr::from_mut(out).cast(), bytes, &mut 0) }.is_ok().then_some(())
}

fn bytes(process: HANDLE, address: u64, len: usize) -> Option<Vec<u8>> {
    if address == 0 {
        return None;
    }
    let mut out = vec![0u8; len];
    let mut got = 0;
    // Windows kiểm tra địa chỉ nguồn và chỉ ghi tối đa len byte vào bộ đệm.
    unsafe { ReadProcessMemory(process, address as usize as *const c_void, out.as_mut_ptr().cast(), len, Some(&mut got)) }.ok()?;
    (got == len).then_some(out)
}

/// Số nguyên không dấu `size` byte (≤ 8).
fn number(process: HANDLE, address: u64, size: usize) -> Option<u64> {
    let raw = bytes(process, address, size)?;
    let mut value = [0u8; 8];
    value.get_mut(..size)?.copy_from_slice(&raw);
    Some(u64::from_le_bytes(value))
}

fn chars(process: HANDLE, address: u64, len: u64) -> Option<Vec<u16>> {
    if len == 0 || !len.is_multiple_of(2) {
        return None;
    }
    let raw = bytes(process, address, usize::try_from(len).ok()?)?;
    Some(raw.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    #[test]
    fn machine_reads_folder_and_environment_of_64_and_32_bit_programs() {
        let windows = std::env::var("SystemRoot").unwrap();
        let dir = std::env::temp_dir().canonicalize().unwrap().join("fomeg thư mục");
        std::fs::create_dir_all(&dir).unwrap();
        // bỏ tiền tố \\?\ của canonicalize: cmd không nhận
        let dir = dir.to_string_lossy().trim_start_matches(r"\\?\").to_string();
        for sys in ["System32", "SysWOW64"] {
            let cmd = format!(r"{windows}\{sys}\cmd.exe");
            if !std::path::Path::new(&cmd).exists() {
                continue;
            }
            // stdin còn mở nên cmd đứng chờ
            let mut child = Command::new(cmd)
                .args(["/d", "/q"])
                .current_dir(&dir)
                .env("FOMEG_THU", "giá trị có dấu = và dài")
                .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let handle = HANDLE(child.as_raw_handle());
            // tiến trình 32-bit cần chút thời gian để có PEB riêng
            let read = (0..100).find_map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(20));
                read(handle)
            });
            drop(child.stdin.take());
            child.wait().unwrap();
            let params = read.expect(sys);
            assert_eq!(String::from_utf16_lossy(&params.dir).trim_end_matches('\\'), dir, "{sys}");
            assert_eq!(params.env[params.env.len() - 2..], [0, 0]);
            let env = String::from_utf16_lossy(&params.env);
            assert!(env.split('\0').any(|v| v == "FOMEG_THU=giá trị có dấu = và dài"), "{sys}");
        }
        assert!(read(HANDLE::default()).is_none());
    }
}
