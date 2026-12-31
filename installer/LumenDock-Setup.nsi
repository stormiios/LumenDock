Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"

!define VERSION "1.0.0"
!define APPKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\LumenDock.Taskbar"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define RUNVALUE "LumenDock.Portable"
!ifndef PAYLOAD
  !define PAYLOAD "..\payload"
!endif
!ifndef OUTDIR
  !define OUTDIR "..\output"
!endif

Name "LumenDock"
!ifdef TEST_ONLY
  OutFile "${OUTDIR}\LumenDock-Setup.TEST.exe"
  InstallDir "${TEST_DIR}"
  SilentInstall silent
  SilentUnInstall silent
!else
  OutFile "${OUTDIR}\LumenDock-Setup.exe"
  InstallDir "$LOCALAPPDATA\Programs\LumenDock"
!endif
RequestExecutionLevel user
SetCompressor /SOLID lzma
CRCCheck force
ShowInstDetails show
ShowUnInstDetails show
BrandingText "LumenDock 1.0.0"
VIProductVersion "1.0.0.0"
VIAddVersionKey "ProductName" "LumenDock"
VIAddVersionKey "FileDescription" "LumenDock taskbar installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "LumenDock contributors"

!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\lumen.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch LumenDock now"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!define MUI_WELCOMEPAGE_TEXT "Install LumenDock for this Windows user. This taskbar-only release does not replace Explorer or native controls. No administrator privileges are required. Startup and desktop shortcuts are optional. The executable is unsigned; verify the release SHA-256 before proceeding."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Checked state is held in $R9: 0 idle, 1 matching installed controller/owner,
; 2 unsafe/indeterminate. PID path is checked by read-only process API.
!macro SafetyFunctions PREFIX
Function ${PREFIX}CheckPidPath
  System::Call 'kernel32::OpenProcess(i 0x1000,i 0,i r1)p.r3'
  ${If} $3 == 0
    StrCpy $R9 2
    Return
  ${EndIf}
  StrCpy $5 ${NSIS_MAX_STRLEN}
  System::Call 'kernel32::QueryFullProcessImageNameW(p r3,i 0,w .r4,*i r5)i.r6'
  System::Call 'kernel32::CloseHandle(p r3)'
  ${If} $6 == 0
    StrCpy $R9 2
  ${ElseIf} $4 != "$INSTDIR\lumen.exe"
    StrCpy $R9 2
  ${Else}
    StrCpy $R9 1
  ${EndIf}
FunctionEnd
Function ${PREFIX}CheckActive
  StrCpy $R9 0
  System::Call 'user32::FindWindowW(w "Lumen.Native.Controller.01", w "Lumen.Native.Controller.01")p.r0'
  ${If} $0 != 0
    System::Call 'user32::GetWindowThreadProcessId(p r0,*i .r1)i.r2'
    ${If} $2 == 0
      StrCpy $R9 2
      Return
    ${EndIf}
    Call ${PREFIX}CheckPidPath
    ${If} $R9 == 2
      Return
    ${EndIf}
  ${EndIf}
  System::Call 'user32::FindWindowW(w "Lumen.Dock.01",w "Lumen Dock")p.r0'
  ${If} $0 != 0
    System::Call 'user32::GetWindowThreadProcessId(p r0,*i .r1)i.r2'
    ${If} $2 == 0
      StrCpy $R9 2
      Return
    ${EndIf}
    Call ${PREFIX}CheckPidPath
    ${If} $R9 == 2
      Return
    ${EndIf}
  ${EndIf}
  ; Verify all primary and secondary taskbar owner tags without modifying them.
  StrCpy $R0 "Shell_TrayWnd"
  StrCpy $R1 0
scanbar:
  System::Call 'user32::FindWindowExW(p 0,p rR1,w rR0,p 0)p.rR1'
  ${If} $R1 == 0
    ${If} $R0 == "Shell_TrayWnd"
      StrCpy $R0 "Shell_SecondaryTrayWnd"
      Goto scanbar
    ${EndIf}
    Goto done
  ${EndIf}
  System::Call 'user32::GetPropW(p rR1,w "Lumen.Native.Owner.01")p.r1'
  ${If} $1 != 0
    Call ${PREFIX}CheckPidPath
    ${If} $R9 == 2
      Return
    ${EndIf}
  ${Else}
    System::Call 'user32::GetPropW(p rR1,w "Lumen.Native.OriginalExStyle.01")p.r2'
    System::Call 'user32::GetPropW(p rR1,w "Lumen.Native.FullRect.04")p.r3'
    ${If} $2 != 0
    ${OrIf} $3 != 0
      StrCpy $R9 2
      Return
    ${EndIf}
  ${EndIf}
  Goto scanbar
done:
  ; A recovery journal may belong to another portable instance: never remove it.
  IfFileExists "$LOCALAPPDATA\LumenDock\autohide-session.json" 0 +2
    StrCpy $R9 2
FunctionEnd

Function ${PREFIX}RestoreAndWait
  Call ${PREFIX}CheckActive
  ${If} $R9 == 2
    Goto fail
  ${EndIf}
  ; Always request recovery from the exact previously installed binary. No taskkill.
  ClearErrors
  ExecWait '"$INSTDIR\lumen.exe" --restore' $0
  IfErrors fail
  ${If} $0 != 0
    Goto fail
  ${EndIf}
  StrCpy $R2 60
waitrestore:
  Call ${PREFIX}CheckActive
  ${If} $R9 == 0
    ; Write-open only (no writing) must succeed before any replacement/removal,
    ; so a mapped or inaccessible executable cannot be overwritten.
    System::Call 'kernel32::CreateFileW(w "$INSTDIR\lumen.exe",i 0x40000000,i 0,p 0,i 3,i 0,p 0)p.r0'
    ${If} $0 != -1
      System::Call 'kernel32::CloseHandle(p r0)'
      Return
    ${EndIf}
  ${EndIf}
  IntOp $R2 $R2 - 1
  ${If} $R2 <= 0
    Goto fail
  ${EndIf}
  Sleep 250
  Goto waitrestore
fail:
  SetErrorLevel 1
  MessageBox MB_OK|MB_ICONSTOP "LumenDock could not confirm that the previous installed copy has exited and released its taskbar state. Restore and exit LumenDock manually (Ctrl+Alt+Shift+Q), close any other copy, and retry. No files have been replaced or removed." /SD IDOK
  Abort
FunctionEnd
!macroend

!ifndef TEST_ONLY
  !insertmacro SafetyFunctions ""
  !insertmacro SafetyFunctions "un."
!endif

Function .onInit
  SetShellVarContext current
  !ifdef TEST_ONLY
    StrCpy $INSTDIR "${TEST_DIR}"
  !else
    ${IfNot} ${RunningX64}
      MessageBox MB_OK|MB_ICONSTOP "LumenDock requires Windows 11 x64." /SD IDOK
      Abort
    ${EndIf}
    SetRegView 64
    ; Fixed conventional per-user path, not command-line supplied /D.
    StrCpy $INSTDIR "$LOCALAPPDATA\Programs\LumenDock"
  !endif
FunctionEnd

Section "LumenDock (required)" SEC_MAIN
  SectionIn RO
  !ifndef TEST_ONLY
    ; A file without our uninstall registration is foreign/unmanaged; never execute or overwrite it.
    ReadRegStr $0 HKCU "${APPKEY}" "InstallLocation"
    IfFileExists "$INSTDIR\lumen.exe" existing fresh
existing:
    ${If} $0 != $INSTDIR
      MessageBox MB_OK|MB_ICONSTOP "An unmanaged file already exists in the installation folder. Keep that copy safe and move it manually before installing." /SD IDOK
      SetErrorLevel 1
      Abort
    ${EndIf}
    Call RestoreAndWait
    Goto install
fresh:
    ${If} $0 != ""
      MessageBox MB_OK|MB_ICONSTOP "A prior install is registered but its executable is missing. Restore the previous copy before retrying." /SD IDOK
      SetErrorLevel 1
      Abort
    ${EndIf}
    Call CheckActive
    ${If} $R9 != 0
      MessageBox MB_OK|MB_ICONSTOP "Another LumenDock copy or unconfirmed taskbar state is active. Restore and exit it before installing." /SD IDOK
      SetErrorLevel 1
      Abort
    ${EndIf}
install:
  !endif
  SetOutPath "$INSTDIR"
  SetOverwrite on
  ClearErrors
  File "${PAYLOAD}\lumen.exe"
  File "${PAYLOAD}\README.txt"
  File "${PAYLOAD}\NSIS-COPYING.txt"
  SetOutPath "$INSTDIR\LICENSES"
  File /r "${PAYLOAD}\LICENSES\*.*"
  IfErrors 0 +3
    SetErrorLevel 1
    Abort
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  !ifndef TEST_ONLY
    CreateShortCut "$SMPROGRAMS\LumenDock.lnk" "$INSTDIR\lumen.exe"
    WriteRegStr HKCU "${APPKEY}" "DisplayName" "LumenDock"
    WriteRegStr HKCU "${APPKEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${APPKEY}" "Publisher" "LumenDock"
    WriteRegStr HKCU "${APPKEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${APPKEY}" "DisplayIcon" "$INSTDIR\lumen.exe"
    WriteRegStr HKCU "${APPKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${APPKEY}" "NoModify" 1
    WriteRegDWORD HKCU "${APPKEY}" "NoRepair" 1
  !endif
SectionEnd
Section /o "Desktop shortcut" SEC_DESKTOP
  !ifndef TEST_ONLY
    CreateShortCut "$DESKTOP\LumenDock.lnk" "$INSTDIR\lumen.exe"
    WriteRegDWORD HKCU "${APPKEY}" "DesktopShortcut" 1
  !endif
SectionEnd
Section /o "Run at sign-in (optional)" SEC_START
  !ifndef TEST_ONLY
    ; The app's own documented startup switch only sets its own HKCU Run
    ; value and refuses to overwrite an alternate executable's existing entry.
    ClearErrors
    ExecWait '"$INSTDIR\lumen.exe" --startup' $0
    ${If} ${Errors}
    ${OrIf} $0 != 0
      MessageBox MB_OK|MB_ICONEXCLAMATION "Installed successfully, but optional startup was not enabled. You can enable it from LumenDock settings." /SD IDOK
    ${EndIf}
  !endif
SectionEnd
!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_MAIN} "Core taskbar-only LumenDock and license notices; Start menu shortcut."
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_DESKTOP} "Optional shortcut on your desktop."
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_START} "Optional sign-in startup, disabled by default on fresh installs."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function un.onInit
  SetShellVarContext current
  !ifndef TEST_ONLY
    SetRegView 64
    StrCpy $INSTDIR "$LOCALAPPDATA\Programs\LumenDock"
  !else
    StrCpy $INSTDIR "${TEST_DIR}"
  !endif
FunctionEnd
Section "Uninstall"
  !ifndef TEST_ONLY
    ReadRegStr $0 HKCU "${APPKEY}" "InstallLocation"
    ${If} $0 != $INSTDIR
      SetErrorLevel 1
      Abort
    ${EndIf}
    IfFileExists "$INSTDIR\lumen.exe" 0 failmissing
    Call un.RestoreAndWait
    Goto uninstall
failmissing:
    SetErrorLevel 1
    MessageBox MB_OK|MB_ICONSTOP "The installed executable is missing; restoration cannot be confirmed. Recover the previous copy first." /SD IDOK
    Abort
uninstall:
  !endif
  Delete "$INSTDIR\lumen.exe"
  Delete "$INSTDIR\README.txt"
  Delete "$INSTDIR\NSIS-COPYING.txt"
  ; LICENSES contains official shipped notice files only; user data lives elsewhere.
  !include "license-uninstall.nsh"
  Delete "$INSTDIR\Uninstall.exe"
  !ifndef TEST_ONLY
    Delete "$SMPROGRAMS\LumenDock.lnk"
    ReadRegDWORD $0 HKCU "${APPKEY}" "DesktopShortcut"
    ${If} $0 == 1
      Delete "$DESKTOP\LumenDock.lnk"
    ${EndIf}
    DeleteRegKey HKCU "${APPKEY}"
  !endif
  RMDir "$INSTDIR"
SectionEnd

