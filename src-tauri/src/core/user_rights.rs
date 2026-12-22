//! Ghi tệp bằng quyền thường khi app đang chạy quyền Admin.
//!
//! Thư mục dữ liệu của app (`%LOCALAPPDATA%\fomeg-windows-app`) và thư mục log người dùng chọn là nơi mọi chương trình của tài khoản
//! sửa được, kể cả thay thư mục bằng một liên kết trỏ tới chỗ khác. Kiểm tra đường dẫn trước khi ghi luôn còn kẽ hở, nên ở đây đổi
//! quyền thay vì đổi đường dẫn: trong lúc ghi, luồng đang chạy dùng bản token đã bỏ quyền Admin của chính tài khoản này, và
//! Windows từ chối mọi chỗ mà tài khoản không tự ghi được. App chạy quyền thường: không đổi gì.
//!
//! Không lấy được token thì `enter` báo lỗi và nơi gọi bỏ lần ghi đó, KHÔNG ghi thay bằng quyền Admin.
//! Chỉ có tác dụng trên luồng gọi (luồng con không thừa hưởng) và không dùng cho DPAPI, COM hay việc quét máy.
use std::cell::Cell;
use std::io;
use std::marker::PhantomData;
use std::path::Path;
use std::sync::OnceLock;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{
    CreateRestrictedToken, CreateWellKnownSid, DuplicateTokenEx, GetTokenInformation, RevertToSelf, SecurityImpersonation, SetTokenInformation, TokenImpersonation, TokenIntegrityLevel, TokenOwner,
    TokenUser, WinMediumLabelSid, DISABLE_MAX_PRIVILEGE, LUA_TOKEN, PSID, SECURITY_MAX_SID_SIZE, SID_AND_ATTRIBUTES, TOKEN_ADJUST_DEFAULT, TOKEN_DUPLICATE, TOKEN_IMPERSONATE, TOKEN_MANDATORY_LABEL,
    TOKEN_OWNER, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::System::SystemServices::SE_GROUP_INTEGRITY;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken, SetThreadToken};

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}

/// Luồng đang dùng quyền thường; trả lại quyền của app khi bị huỷ.
#[must_use]
pub struct UserRights {
    active: bool,
    _same_thread: PhantomData<*const ()>,
}

impl Drop for UserRights {
    fn drop(&mut self) {
        if self.active {
            // không trả lại được thì luồng này không còn dùng được cho việc gì khác (tài liệu của Windows khuyên thoát hẳn)
            if unsafe { RevertToSelf() }.is_err() {
                std::process::abort();
            }
            ACTIVE.set(false);
        }
    }
}

/// Từ đây tới khi giá trị trả về bị huỷ, luồng này chỉ có quyền thường. Gọi lồng nhau được.
pub fn enter() -> io::Result<UserRights> {
    if !crate::is_elevated() {
        return Ok(UserRights { active: false, _same_thread: PhantomData });
    }
    enter_with(token()?)
}

/// Làm một việc với tệp bằng quyền thường.
pub fn as_user<T>(f: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    let _user = enter()?;
    f()
}

/// Các thao tác tệp hay dùng của `std::fs`, bằng quyền thường.
pub fn remove_file(p: impl AsRef<Path>) -> io::Result<()> {
    as_user(|| std::fs::remove_file(p))
}

pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    as_user(|| std::fs::rename(from, to))
}

fn enter_with(token: HANDLE) -> io::Result<UserRights> {
    let active = !ACTIVE.get();
    if active {
        unsafe { SetThreadToken(None, Some(token)) }?;
        ACTIVE.set(true);
    }
    Ok(UserRights { active, _same_thread: PhantomData })
}

/// Token dùng chung cho cả phiên (không đóng).
fn token() -> io::Result<HANDLE> {
    static TOKEN: OnceLock<Option<usize>> = OnceLock::new();
    let t = TOKEN.get_or_init(|| filtered_token().ok().map(|h| h.0 as usize));
    t.map(|h| HANDLE(h as *mut _)).ok_or_else(|| io::Error::other("no user token"))
}

struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Bản token của app như khi chưa qua UAC: nhóm Administrators chỉ còn để từ chối, bỏ các đặc quyền, mức toàn vẹn trung bình, chủ sở
/// hữu tệp mới là chính tài khoản. Lấy từ token của app (không phải của Explorer) nên đúng tài khoản cả khi UAC dùng tài khoản khác.
fn filtered_token() -> windows::core::Result<HANDLE> {
    unsafe {
        let mut own = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT, &mut own)?;
        let own = Owned(own);
        let mut low = HANDLE::default();
        CreateRestrictedToken(own.0, LUA_TOKEN | DISABLE_MAX_PRIVILEGE, None, None, None, &mut low)?;
        let low = Owned(low);

        let mut sid = [0u8; SECURITY_MAX_SID_SIZE as usize];
        let mut len = sid.len() as u32;
        let medium = PSID(sid.as_mut_ptr().cast());
        CreateWellKnownSid(WinMediumLabelSid, None, Some(medium), &mut len)?;
        let label = TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: medium, Attributes: SE_GROUP_INTEGRITY as u32 } };
        SetTokenInformation(low.0, TokenIntegrityLevel, (&raw const label).cast(), size_of_val(&label) as u32 + len)?;

        // usize: vùng nhớ canh đúng cho TOKEN_USER; SID nằm ngay sau cấu trúc
        let mut user = [0usize; 32];
        GetTokenInformation(low.0, TokenUser, Some(user.as_mut_ptr().cast()), size_of_val(&user) as u32, &mut len)?;
        let owner = TOKEN_OWNER { Owner: (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid };
        SetTokenInformation(low.0, TokenOwner, (&raw const owner).cast(), size_of_val(&owner) as u32)?;

        let mut out = HANDLE::default();
        DuplicateTokenEx(low.0, TOKEN_IMPERSONATE | TOKEN_QUERY, None, SecurityImpersonation, TokenImpersonation, &mut out)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Security::{CheckTokenMembership, WinBuiltinAdministratorsSid};

    fn is_admin_now() -> bool {
        let mut sid = [0u8; SECURITY_MAX_SID_SIZE as usize];
        let mut len = sid.len() as u32;
        let admins = PSID(sid.as_mut_ptr().cast());
        let mut yes = windows::core::BOOL(0);
        unsafe {
            CreateWellKnownSid(WinBuiltinAdministratorsSid, None, Some(admins), &mut len).unwrap();
            CheckTokenMembership(None, admins, &mut yes).unwrap();
        }
        yes.as_bool()
    }

    /// Chạy được cả ở quyền thường (token lọc từ chính nó); trên CI (quyền Admin) còn chứng tỏ thư mục Windows bị từ chối.
    #[test]
    fn writes_as_the_user_and_gives_the_rights_back() {
        let dir = std::env::temp_dir().join(format!("fomeg-rights-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        let before = is_admin_now();
        let protected = super::super::util::system_dir().join(format!("fomeg-rights-{}.tmp", std::process::id()));
        {
            let token = Owned(filtered_token().unwrap());
            let _user = enter_with(token.0).unwrap();
            {
                let _again = enter_with(token.0).unwrap();
            }
            assert!(ACTIVE.get(), "lồng nhau: vẫn còn quyền thường sau khi việc bên trong xong");
            assert!(!is_admin_now());
            std::fs::write(&file, b"x").unwrap();
            std::fs::rename(&file, dir.join("b.txt")).unwrap();
            let denied = std::fs::OpenOptions::new().write(true).create_new(true).open(&protected);
            assert_eq!(denied.err().map(|e| e.kind()), Some(io::ErrorKind::PermissionDenied));
        }
        assert!(!ACTIVE.get());
        assert_eq!(is_admin_now(), before);
        let owner = super::super::util::owner_sid(&dir.join("b.txt").to_string_lossy());
        assert_eq!(owner, super::super::util::current_user_sid().ok(), "chủ sở hữu là tài khoản, không phải Administrators");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn helpers_pass_results_through() {
        let p = std::env::temp_dir().join(format!("fomeg-rights-{}-c.txt", std::process::id()));
        assert_eq!(remove_file(&p).unwrap_err().kind(), io::ErrorKind::NotFound);
        std::fs::write(&p, b"x").unwrap();
        let q = p.with_extension("d");
        rename(&p, &q).unwrap();
        remove_file(&q).unwrap();
        assert!(!q.exists());
    }
}
