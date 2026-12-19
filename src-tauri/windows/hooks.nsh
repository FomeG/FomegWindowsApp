; Hook của bộ cài NSIS (tauri.release.conf.json -> bundle.windows.nsis.installerHooks).
;
; Sau khi CẬP NHẬT (app gọi bộ cài với /UPDATE /P /R) mẫu NSIS của Tauri mở lại app bằng RunAsUser, tức quyền
; người dùng thường. App này bắt buộc quyền Admin (requireAdministrator) nên cách đó không mở được: cập nhật
; xong app "tắt hẳn". Bộ cài perMachine vốn đang chạy quyền Admin -> mở app thẳng từ đây, không hỏi UAC thêm.
; Lần RunAsUser sau đó của mẫu (nếu có chạy được) gặp bản đang mở và tự thoát (tray.rs: một bản duy nhất).
!macro NSIS_HOOK_POSTINSTALL
  ${If} $UpdateMode = 1
    Exec '"$INSTDIR\${MAINBINARYNAME}.exe"'
  ${EndIf}
!macroend

; Trước khi gỡ app (không chạy khi cập nhật – un.onInit đặt $UpdateMode từ /UPDATE): xoá tác vụ "Chạy app cùng Windows"
; (Autostart-S-…) của mọi tài khoản trong thư mục \fomeg-windows-app\ của Task Scheduler. Bộ gỡ đang có quyền Admin nên exe
; requireAdministrator chạy không hỏi UAC; exe chỉ xoá tác vụ (tối đa 15 s) rồi thoát, không mở cửa sổ (core/autostart.rs).
; Chọn "Uninstall before installing" khi cài lại bằng tay cũng chạy bộ gỡ cũ -> tuỳ chọn bị tắt, bật lại ở Cài đặt → Windows.
; Hook này chạy TRƯỚC CheckIfAppIsRunning của Tauri: bấm Huỷ ở hộp "app đang chạy" (hoặc không đóng được app) thì việc gỡ
; dừng lại, app còn nguyên nhưng tác vụ đã bị xoá -> tuỳ chọn tắt với mọi tài khoản, bật lại ở Cài đặt → Windows (chấp nhận:
; sau bước kiểm tra đó không còn hook nào mà exe vẫn còn trên đĩa).
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --autostart-remove'
  ${EndIf}
!macroend
