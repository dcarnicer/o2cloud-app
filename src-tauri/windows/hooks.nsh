; NSIS installer hooks (bundle.windows.nsis.installerHooks in tauri.conf.json).
; Kept ASCII on purpose: NSIS reads an included file without a BOM in the
; system code page.
;
; The app was called "O2 Cloud" up to 0.5.6. With another product name, Tauri's
; installer does not see that install (another uninstall key, another folder),
; so an update would leave it next to the new one, with the old Start menu
; shortcut still opening it. After installing, this hook runs the old
; uninstaller silently and in place (_?=, as the template's PageLeaveReinstall
; does), then creates the shortcuts that update mode (/UPDATE) skips.
;
; App data is not touched: %APPDATA%\es.dabi.o2cloud and
; %LOCALAPPDATA%\es.dabi.o2cloud (queue, settings, WebView2 storage) only go
; when the uninstaller's "delete app data" box is ticked, and /S shows no box.
; The session is in the Credential Manager, which no uninstaller touches.
;
; Keep it for good: a 0.5.x install may jump straight to any later version.
; With no "O2 Cloud" installed it does nothing.

; Registers: SetLnkAppUserModelId (utils.nsh) uses $0-$5, so the desktop flag
; lives in $R9; all of them are put back at the end.
!macro NSIS_HOOK_POSTINSTALL
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $R9
  ReadRegStr $1 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\O2 Cloud" "UninstallString"
  ReadRegStr $2 HKCU "Software\${MANUFACTURER}\O2 Cloud" ""
  ${If} $1 != ""
  ${AndIf} $2 != ""
  ${AndIf} $2 != $INSTDIR
    ; The old uninstaller removes its desktop shortcut: remember whether there
    ; was one, to put the new one in its place.
    StrCpy $R9 0
    ${If} ${FileExists} "$DESKTOP\O2 Cloud.lnk"
      StrCpy $R9 1
    ${EndIf}
    ClearErrors
    ExecWait '$1 /S _?=$2' $0
    ${IfThen} ${Errors} ${|} StrCpy $0 2 ${|}
    ${If} $0 = 0
      ; Run in place (_?=), the uninstaller can't delete itself or its folder.
      Delete "$2\uninstall.exe"
      RMDir "$2"
      ; Where "O2 Cloud" was installed; the uninstaller only removes it with
      ; the app data box, which /S doesn't tick.
      DeleteRegKey HKCU "Software\${MANUFACTURER}\O2 Cloud"
    ${EndIf}
    ${If} $NoShortcutMode <> 1
      ${IfNot} ${FileExists} "$SMPROGRAMS\${PRODUCTNAME}.lnk"
        CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
        !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      ${EndIf}
      ${If} $R9 = 1
      ${AndIfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
        CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
        !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
      ${EndIf}
    ${EndIf}
  ${EndIf}
  Pop $R9
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
!macroend
