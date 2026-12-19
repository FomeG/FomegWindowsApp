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
