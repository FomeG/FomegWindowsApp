; Hook của bộ cài NSIS (tauri.release.conf.json -> bundle.windows.nsis.installerHooks). Mẫu của Tauri chèn tệp này trước các !define của
; nó, nên trong Function chỉ dùng được hằng có sẵn của NSIS và $CMDLINE; trong macro NSIS_HOOK_* thì dùng được mọi thứ của mẫu.
;
; Sau khi cập nhật, mẫu tự mở lại app bằng RunAsUser (quyền thường của người đang đăng nhập): đúng với app này, không cần hook.

; Tên thư mục dữ liệu, khoá HKCU\Software, mục Run và tiền tố của exe
!define /ifndef FWA_ID "fomeg-windows-app"
!define FWA_RUN "Software\Microsoft\Windows\CurrentVersion\Run"
!define FWA_APPROVED "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"

; 1033 = tiếng Anh, 1066 = tiếng Việt (bộ cài theo ngôn ngữ hiển thị của Windows)
LangString fwaDirText 1033 "$(^Name) will be installed in the folder below.$\r$\n$\r$\nOnly folders inside Program Files can be used: other programs can't replace the app's files there."
LangString fwaDirText 1066 "$(^Name) sẽ được cài vào thư mục dưới đây.$\r$\n$\r$\nChỉ chọn được thư mục nằm trong Program Files: ở đó chương trình khác không thay được tệp của app."
LangString fwaDirRefused 1033 "The app can only be installed inside Program Files."
LangString fwaDirRefused 1066 "Chỉ cài được app vào trong Program Files."
LangString fwaNotDeleted 1033 "Could not delete everything in:"
LangString fwaNotDeleted 1066 "Chưa xoá hết được trong:"
LangString fwaKeptDisabled 1033 "These registry keys were kept because they hold startup entries you turned off in the app:$R8$\r$\n$\r$\nInstall the app again if you want to turn them back on."
LangString fwaKeptDisabled 1066 "Các khoá registry sau được giữ lại vì chứa mục khởi động bạn đã tắt bằng app:$R8$\r$\n$\r$\nMuốn bật lại chúng thì cài lại app."

Var FwaOld
Var FwaDeleteData

; ---------- Thư mục cài: chỉ nhận Program Files ----------
; App có thể tự mở lại bằng quyền Admin, nên exe phải nằm ở nơi chỉ Admin thay được (cùng luật với elevate::exe_protected).

; Push <đường dẫn>, Call FwaInProgramFiles, Pop <1 | 0>. Nhận cả chính Program Files: hộp Browse chỉ nối tên app vào sau khi bấm OK.
Function FwaInProgramFiles
  Exch $0
  Push $1
  Push $2
  Push $3
  StrCpy $3 0
  StrCpy $1 0
  scan: ; có ".." ở bất kỳ đâu thì từ chối
    StrCpy $2 $0 2 $1
    StrCmp $2 "" compare
    StrCmp $2 ".." done
    IntOp $1 $1 + 1
    Goto scan
  compare:
    StrLen $1 "$PROGRAMFILES64\"
    StrCpy $2 "$0\" $1
    StrCmp $2 "$PROGRAMFILES64\" inside
    StrLen $1 "$PROGRAMFILES32\"
    StrCpy $2 "$0\" $1
    StrCmp $2 "$PROGRAMFILES32\" inside done
  inside:
    StrCpy $3 1
  done:
    StrCpy $0 $3
    Pop $3
    Pop $2
    Pop $1
    Exch $0
FunctionEnd

; Trang chọn thư mục: khoá nút Cài đặt khi thư mục nằm ngoài Program Files
Function .onVerifyInstDir
  Push $0
  Push $INSTDIR
  Call FwaInProgramFiles
  Pop $0
  StrCmp $0 1 ok
    Pop $0
    Abort
  ok:
    Pop $0
FunctionEnd

!define MUI_DIRECTORYPAGE_TEXT_TOP "$(fwaDirText)"
!define MUI_CUSTOMFUNCTION_GUIINIT FwaGuiInit

; Bản trước nằm ngoài Program Files: đề nghị lại thư mục mặc định. Trừ khi cập nhật trong app: đổi chỗ thì shortcut vẫn mở bản cũ.
; Không gọi Abort ở đây (sẽ thoát bộ cài).
Function FwaGuiInit
  Push $0
  ${GetOptions} $CMDLINE "/UPDATE" $0
  IfErrors 0 done
  Push $INSTDIR
  Call FwaInProgramFiles
  Pop $0
  StrCmp $0 1 done
  StrCpy $INSTDIR "$PROGRAMFILES64\$(^Name)"
  done:
    ClearErrors
    Pop $0
FunctionEnd

!macro NSIS_HOOK_PREINSTALL
  ${If} $UpdateMode <> 1
    ReadRegStr $FwaOld SHCTX "${MANUPRODUCTKEY}" ""
    Push $INSTDIR
    Call FwaInProgramFiles
    Pop $R9
    ${If} $R9 <> 1
      ; Chỉ cài im lặng (/S) mới tới đây. Thư mục nhớ từ bản cũ thì chuyển về mặc định, thư mục do /D= chỉ định thì từ chối.
      SetOutPath $TEMP
      RMDir "$INSTDIR"
      ${If} $INSTDIR != $FwaOld
        Abort "$(fwaDirRefused)"
      ${EndIf}
      StrCpy $INSTDIR "$PROGRAMFILES64\${PRODUCTNAME}"
      SetOutPath $INSTDIR
    ${EndIf}

    ; Đổi thư mục mà không gỡ bản cũ: xoá exe cũ (không còn trong danh sách ứng dụng), chuyển shortcut và mục khởi động sang bản mới
    ${If} $FwaOld != ""
    ${AndIf} $FwaOld != $INSTDIR
    ${AndIf} ${FileExists} "$FwaOld\${MAINBINARYNAME}.exe"
      !insertmacro CheckIfAppIsRunning "$FwaOld\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
      Delete "$FwaOld\${MAINBINARYNAME}.exe"
      Delete "$FwaOld\uninstall.exe"
      RMDir "$FwaOld"
      !insertmacro IsShortcutTarget "$DESKTOP\${PRODUCTNAME}.lnk" "$FwaOld\${MAINBINARYNAME}.exe"
      Pop $R9
      ${If} $R9 = 1
        CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
        !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
      ${EndIf}
      ReadRegStr $R9 HKCU "${FWA_RUN}" "${FWA_ID}"
      ${If} $R9 == '"$FwaOld\${MAINBINARYNAME}.exe" --autostart'
        WriteRegStr HKCU "${FWA_RUN}" "${FWA_ID}" '"$INSTDIR\${MAINBINARYNAME}.exe" --autostart'
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

; Cập nhật trong app không thành (app đã đóng để bộ cài chạy): mở lại bản đang có. Qua explorer để app không nhận quyền Admin của bộ cài.
Function .onInstFailed
  ${GetOptions} $CMDLINE "/UPDATE" $R0
  IfErrors done
  ${GetOptions} $CMDLINE "/R" $R0
  IfErrors done
  IfFileExists "$INSTDIR\${FWA_ID}.exe" 0 done
  Exec '"$WINDIR\explorer.exe" "$INSTDIR\${FWA_ID}.exe"'
  done:
FunctionEnd

; ---------- Gỡ app ----------
; Chạy bằng quyền Admin của tài khoản bấm Yes ở UAC: chỉ dọn được dữ liệu của tài khoản đó.

; Xoá cả thư mục bằng `rd`: gặp liên kết thư mục thì chỉ xoá liên kết, còn `RMDir /r` của NSIS đi theo vào trong. Đường dẫn truyền qua
; biến môi trường để cmd không diễn giải ký tự nào trong đó. Thử lại vài giây vì WebView2 thoát chậm hơn app.
!macro FWA_RMTREE DIR
  StrCpy $R9 "${DIR}"
  System::Call 'kernel32::SetEnvironmentVariable(t "FWA_DIR", t R9)'
  ${For} $R8 1 10
    ${IfNot} ${FileExists} "$R9"
      ${ExitFor}
    ${EndIf}
    nsExec::Exec '"$SYSDIR\cmd.exe" /d /v:on /c rd /s /q "!FWA_DIR!"'
    Pop $R7
    ${If} ${FileExists} "$R9"
      Sleep 400
    ${EndIf}
  ${Next}
  ${If} ${FileExists} "$R9"
    DetailPrint "$(fwaNotDeleted) $R9"
  ${EndIf}
!macroend

; Xoá khoá registry của app; còn mục khởi động đang tắt (core/registry.rs) thì giữ và thêm vào danh sách $R8 để báo
!macro FWA_DROP_KEY ROOT
  EnumRegValue $R9 ${ROOT} "Software\${FWA_ID}\Disabled" 0
  ${If} $R9 == ""
    DeleteRegKey ${ROOT} "Software\${FWA_ID}"
  ${Else}
    StrCpy $R8 "$R8$\r$\n${ROOT}\Software\${FWA_ID}\Disabled"
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Mẫu xoá dữ liệu bằng RMDir /r: tắt phần đó, NSIS_HOOK_POSTUNINSTALL làm thay
  StrCpy $FwaDeleteData $DeleteAppDataCheckboxState
  StrCpy $DeleteAppDataCheckboxState 0
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    ${If} $FwaDeleteData = 1
      ; các khoá mà mẫu xoá khi ô "Xoá dữ liệu" được tích
      DeleteRegKey SHCTX "${MANUPRODUCTKEY}"
      DeleteRegKey /ifempty SHCTX "${MANUKEY}"
      DeleteRegValue HKCU "${MANUPRODUCTKEY}" "Installer Language"
      DeleteRegKey /ifempty HKCU "${MANUPRODUCTKEY}"
      DeleteRegKey /ifempty HKCU "${MANUKEY}"

      SetShellVarContext current
      !insertmacro FWA_RMTREE "$APPDATA\${BUNDLEID}"
      !insertmacro FWA_RMTREE "$LOCALAPPDATA\${BUNDLEID}"
      !insertmacro FWA_RMTREE "$LOCALAPPDATA\${FWA_ID}"
      StrCpy $R8 ""
      !insertmacro FWA_DROP_KEY HKCU
      !insertmacro FWA_DROP_KEY HKLM
      ${If} $R8 != ""
        MessageBox MB_OK|MB_ICONINFORMATION "$(fwaKeptDisabled)" /SD IDOK
      ${EndIf}
    ${EndIf}

    ; Bộ cài mới chạy bộ gỡ cũ ngay tại chỗ ("Uninstall before installing": $EXEDIR = $INSTDIR) thì giữ hai thứ này cho bản sắp cài;
    ; gỡ thật thì bộ gỡ chạy từ bản sao trong TEMP.
    ${If} $EXEDIR != $INSTDIR
    ${OrIf} $FwaDeleteData = 1
      ; mục "Chạy app cùng Windows" (core/autostart.rs) và dấu bật / tắt của Windows cho mục đó
      DeleteRegValue HKCU "${FWA_RUN}" "${FWA_ID}"
      DeleteRegValue HKCU "${FWA_APPROVED}" "${FWA_ID}"
      ; chương trình MCP app ghi ra (core/mcp.rs); trợ lý AI đang chạy nó thì xoá khi khởi động lại máy
      SetShellVarContext current
      Delete /REBOOTOK "$LOCALAPPDATA\${FWA_ID}\${FWA_ID}-mcp.exe"
      Delete /REBOOTOK "$LOCALAPPDATA\${FWA_ID}\${FWA_ID}-mcp.old"
      Delete /REBOOTOK "$LOCALAPPDATA\${FWA_ID}\${FWA_ID}-mcp.new"
      RMDir "$LOCALAPPDATA\${FWA_ID}"
    ${EndIf}
  ${EndIf}
!macroend
