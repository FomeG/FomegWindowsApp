; Hook của bộ cài NSIS (tauri.release.conf.json -> bundle.windows.nsis.installerHooks).
;
; Sau khi cập nhật, mẫu NSIS của Tauri mở lại app bằng RunAsUser (quyền thường của người đang đăng nhập): đúng với app này,
; không cần hook.
;
; Trước khi gỡ app (không chạy khi cập nhật – un.onInit đặt $UpdateMode từ /UPDATE): xoá mục "Chạy app cùng Windows"
; (core/autostart.rs, cùng tên giá trị) và dấu bật/tắt của Windows cho mục đó. Mục nằm trong HKCU của tài khoản chạy bộ gỡ; tài khoản
; khác từng bật thì còn một mục trỏ tới tệp không có, Windows tự bỏ qua. Chọn "Uninstall before installing" khi cài lại bằng tay cũng
; chạy bộ gỡ cũ -> tuỳ chọn bị tắt, bật lại ở Cài đặt → Windows.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "fomeg-windows-app"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "fomeg-windows-app"
  ${EndIf}
!macroend
