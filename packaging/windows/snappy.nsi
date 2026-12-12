; Snappy's setup program, built with NSIS 3 by ship's package-nsis (the release workflow's
; nsis field), which runs:
;
;   makensis /DVERSION=<version> /DARCH=<x64|arm64> /DBINDIR=<folder with the programs>
;            /DROOT=<repository> /DOUTFILE=<setup.exe> packaging\windows\snappy.nsi
;
; A per-user install, with no administrator rights, into %LOCALAPPDATA%\Programs\Snappy,
; where the README's manual install and the MSI put Snappy too.

Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "WinMessages.nsh"

!define PRODUCT "Snappy"
!define PUBLISHER "Syed F Zaidi"
!define HOMEPAGE "https://github.com/farhadzaidi/snappy"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Snappy"
; The class of the running daemon's hidden window.
!define DAEMON_WINDOW_CLASS "Snappy.Daemon"
; The named event that stops the running daemon for a restart, leaving hidden windows hidden.
!define RESTART_EVENT "Local\Snappy.Restart"
; EVENT_MODIFY_STATE, the right to set an event.
!define EVENT_MODIFY_STATE 0x0002

; 1 when the install stopped a running Snappy, which it then starts again.
Var Restart

Name "${PRODUCT}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Snappy"
BrandingText "${PRODUCT} ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${PRODUCT} setup"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "LegalCopyright" "${PUBLISHER}"

!define MUI_ICON "${ROOT}\assets\icon\snappy.ico"
!define MUI_UNICON "${ROOT}\assets\icon\snappy.ico"
; The pictures packaging/branding/generate.py draws.
!define MUI_WELCOMEFINISHPAGE_BITMAP "${ROOT}\packaging\windows\setup-welcome.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "${ROOT}\packaging\windows\setup-header.bmp"
!define MUI_WELCOMEPAGE_TITLE "Install Snappy"
!define MUI_WELCOMEPAGE_TEXT "Snappy installs for your account only. Click Install to start."
!define MUI_FINISHPAGE_TITLE "Snappy is installed"
!define MUI_FINISHPAGE_TEXT "Open it from the Start menu."
!define MUI_FINISHPAGE_RUN "$INSTDIR\snappy.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open Snappy"
!define MUI_FINISHPAGE_NOREBOOTSUPPORT

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Quits a running Snappy the way its menu's Quit does, which brings every hidden workspace
; window back on screen, and waits up to 30 seconds for it to finish: for a Snappy that
; doesn't stop for a restart. The daemon's hidden window takes a close request as Quit; the
; window goes away when the daemon exits.
!macro QuitSnappy
    FindWindow $0 "${DAEMON_WINDOW_CLASS}"
    ${If} $0 <> 0
        DetailPrint "Quitting Snappy..."
        SendMessage $0 ${WM_CLOSE} 0 0 /TIMEOUT=5000
        !insertmacro WaitForSnappy
    ${EndIf}
!macroend

; Waits up to 30 seconds for the daemon's hidden window to go away, as it does when the daemon
; exits, then a moment more for the process to let go of its files.
!macro WaitForSnappy
    StrCpy $1 0
    ${Do}
        Sleep 200
        FindWindow $0 "${DAEMON_WINDOW_CLASS}"
        ${If} $0 = 0
            ${ExitDo}
        ${EndIf}
        IntOp $1 $1 + 1
    ${LoopUntil} $1 >= 150
    Sleep 1000
!macroend

; Stops a running Snappy for a restart before its files are replaced, the way the macOS
; installer package does, so windows hidden in other workspaces stay hidden. Sets $Restart
; when it did, so the install starts Snappy again afterwards.
!macro StopSnappyForRestart
    StrCpy $Restart 0
    FindWindow $0 "${DAEMON_WINDOW_CLASS}"
    ${If} $0 <> 0
        System::Call 'kernel32::OpenEventW(i ${EVENT_MODIFY_STATE}, i 0, w "${RESTART_EVENT}") p .r2'
        ${If} $2 != 0
            DetailPrint "Stopping Snappy for the update..."
            System::Call 'kernel32::SetEvent(p r2)'
            System::Call 'kernel32::CloseHandle(p r2)'
            !insertmacro WaitForSnappy
            StrCpy $Restart 1
        ${Else}
            !insertmacro QuitSnappy
        ${EndIf}
    ${EndIf}
!macroend

Section "Snappy"
    !insertmacro StopSnappyForRestart

    SetOutPath "$INSTDIR"
    File "${BINDIR}\snappy.exe"
    File "${BINDIR}\snappy-app.exe"
    WriteUninstaller "$INSTDIR\uninstall.exe"

    CreateShortcut "$SMPROGRAMS\Snappy.lnk" "$INSTDIR\snappy.exe"

    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${PRODUCT}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "${HOMEPAGE}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\snappy.exe"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    ; Settings > Apps runs Snappy's own uninstall, which quits Snappy, so hidden windows come
    ; back, removes what it added and its files, keeping the settings, and then runs
    ; uninstall.exe /S once it has exited. Run from Settings > Apps, it opens a console window
    ; to ask in; the quiet one doesn't ask.
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\snappy.exe" uninstall'
    WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\snappy.exe" uninstall --yes'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1

    ${If} $Restart = 1
        DetailPrint "Starting Snappy again..."
        Exec '"$INSTDIR\snappy.exe" --background'
    ${EndIf}
SectionEnd

; Removes the program and its Settings > Apps entry, and nothing of Snappy's: snappy uninstall
; runs this once it has done that. Run on its own, it quits a Snappy still running first, so
; hidden windows come back and its files can go.
Section "Uninstall"
    !insertmacro QuitSnappy

    Delete "$SMPROGRAMS\Snappy.lnk"
    Delete /REBOOTOK "$INSTDIR\snappy.exe"
    Delete /REBOOTOK "$INSTDIR\snappy-app.exe"
    Delete "$INSTDIR\uninstall.exe"
    RMDir /REBOOTOK "$INSTDIR"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
