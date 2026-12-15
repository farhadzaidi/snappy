; Snappy's setup program, built with NSIS 3 by ship's package-nsis (the release workflow's
; nsis field), which runs:
;
;   makensis /DVERSION=<version> /DARCH=<x64|arm64> /DBINDIR=<folder with the programs>
;            /DROOT=<repository> /DLICENSE_RTF=<LICENSE as RTF> /DOUTFILE=<setup.exe>
;            packaging\windows\snappy.nsi
;
; license-rtf.ps1 writes LICENSE_RTF, in the release's build step.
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
!define HOMEPAGE "https://farhadzaidi.github.io/snappy/"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Snappy"
; The class of the running daemon's hidden window.
!define DAEMON_WINDOW_CLASS "Snappy.Daemon"
; The named event that stops the running daemon for a restart, leaving hidden windows hidden.
!define RESTART_EVENT "Local\Snappy.Restart"
; EVENT_MODIFY_STATE, the right to set an event.
!define EVENT_MODIFY_STATE 0x0002
; The MSI's upgrade code, the same for every version, by which Windows Installer finds it.
!define MSI_UPGRADE_CODE "{6CED7E1A-9AB2-4F84-A6C2-C991C32746DD}"
!define ERROR_SUCCESS 0
; How long a quitting Snappy gets, as the MSI and snappy uninstall allow, looking every
; QUIT_POLL_MS for its window to go.
!define QUIT_WAIT_SECONDS 30
!define QUIT_POLL_MS 200
!define /math QUIT_WAIT_MS ${QUIT_WAIT_SECONDS} * 1000
!define /math QUIT_POLLS ${QUIT_WAIT_MS} / ${QUIT_POLL_MS}
; How long an exited Snappy's process takes to let go of its files.
!define RELEASE_PAUSE_MS 1000
; How long the daemon's hidden window gets to take a close request.
!define CLOSE_REQUEST_TIMEOUT_MS 5000
; Where the person's own environment variables are, and the one that lists the folders a
; terminal looks for commands in.
!define ENVIRONMENT_KEY "Environment"
!define PATH_VALUE "Path"
; How long each window gets to take the news that the environment changed.
!define SETTING_CHANGE_TIMEOUT_MS 5000

; 1 when the install stopped a running Snappy, which it then starts again.
Var Restart

Name "${PRODUCT}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Snappy"
; An update goes where the last install went, as /D= may have put it elsewhere.
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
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
!define MUI_WELCOMEPAGE_TEXT "Snappy installs for your account only. Click Next to continue."
!define MUI_FINISHPAGE_TITLE "Snappy is installed"
!define MUI_FINISHPAGE_TEXT "Open it from the Start menu."
!define MUI_FINISHPAGE_RUN "$INSTDIR\snappy.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open Snappy"
!define MUI_FINISHPAGE_NOREBOOTSUPPORT

!insertmacro MUI_PAGE_WELCOME
; The GPL, for information: it needn't be accepted to use Snappy, so the page has Next where
; MUI has I Agree, and no check box or choice to accept.
!define MUI_PAGE_HEADER_TEXT "License"
!define MUI_PAGE_HEADER_SUBTEXT "Snappy is free software under the GNU General Public License."
!define MUI_LICENSEPAGE_TEXT_TOP "Press Page Down to read more."
!define MUI_LICENSEPAGE_TEXT_BOTTOM "You don't have to accept this license to use Snappy. It applies when you share or change Snappy. Click Install to install it."
!define MUI_LICENSEPAGE_BUTTON "$(^InstallBtn)"
!insertmacro MUI_PAGE_LICENSE "${LICENSE_RTF}"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Quits a running Snappy the way its menu's Quit does, which brings every hidden workspace
; window back on screen, and waits for it to finish: for a Snappy that doesn't stop for a
; restart. The daemon's hidden window takes a close request as Quit; the window goes away when
; the daemon exits.
!macro QuitSnappy
    FindWindow $0 "${DAEMON_WINDOW_CLASS}"
    ${If} $0 <> 0
        DetailPrint "Quitting Snappy..."
        SendMessage $0 ${WM_CLOSE} 0 0 /TIMEOUT=${CLOSE_REQUEST_TIMEOUT_MS}
        !insertmacro WaitForSnappy
    ${EndIf}
!macroend

; Waits up to QUIT_WAIT_SECONDS for the daemon's hidden window to go away, as it does when the
; daemon exits, then a moment more for the process to let go of its files.
!macro WaitForSnappy
    StrCpy $1 0
    ${Do}
        Sleep ${QUIT_POLL_MS}
        FindWindow $0 "${DAEMON_WINDOW_CLASS}"
        ${If} $0 = 0
            ${ExitDo}
        ${EndIf}
        IntOp $1 $1 + 1
    ${LoopUntil} $1 >= ${QUIT_POLLS}
    Sleep ${RELEASE_PAUSE_MS}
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

; The MSI installs into the same folder and lists Snappy under Settings > Apps too, and removing
; either would delete the other's program, so this refuses while the MSI is installed.
Function .onInit
    System::Call 'msi::MsiEnumRelatedProductsW(w "${MSI_UPGRADE_CODE}", i 0, i 0, w .r0) i .r1'
    ${If} $1 = ${ERROR_SUCCESS}
        MessageBox MB_OK|MB_ICONSTOP "Snappy is already installed with its .msi package. Uninstall it in Settings > Apps > Installed apps first, then run this again." /SD IDOK
        Abort
    ${EndIf}
FunctionEnd

; Starts Snappy again, without opening its window, when StopSnappyForRestart stopped it.
!macro StartSnappyAgain
    ${If} $Restart = 1
        StrCpy $Restart 0
        DetailPrint "Starting Snappy again..."
        Exec '"$INSTDIR\snappy.exe" --background'
    ${EndIf}
!macroend

; Path's folders apart from Snappy's: $R0 is Path, and this sets $R1 to it without $INSTDIR,
; every other entry kept as it is, and $R5 to 1 when it held $INSTDIR. LogicLib's == ignores
; case, as Windows does in Path.
!macro PathWithoutSnappy un
    Function ${un}PathWithoutSnappy
        StrCpy $R1 ""
        StrCpy $R2 ""
        StrCpy $R4 0
        StrCpy $R5 0
        ${Do}
            StrCpy $R3 $R0 1 $R4
            ${If} $R3 == ";"
            ${OrIf} $R3 == ""
                ${If} $R2 == $INSTDIR
                ${OrIf} $R2 == "$INSTDIR\"
                    StrCpy $R5 1
                ${Else}
                    StrCpy $R1 "$R1;$R2"
                ${EndIf}
                StrCpy $R2 ""
                ${If} $R3 == ""
                    ${ExitDo}
                ${EndIf}
            ${Else}
                StrCpy $R2 "$R2$R3"
            ${EndIf}
            IntOp $R4 $R4 + 1
        ${Loop}
        ; Each kept entry went in after a ";".
        StrCpy $R1 $R1 "" 1
    FunctionEnd
!macroend
!insertmacro PathWithoutSnappy ""
!insertmacro PathWithoutSnappy "un."

; Reads the person's Path into $R0. Sets $R6 to 1 when it's there but longer than NSIS can
; hold, which it then mustn't change, since writing back what it read would cut it short.
!macro ReadPath un
    Function ${un}ReadPath
        StrCpy $R6 0
        ClearErrors
        ReadRegStr $R0 HKCU "${ENVIRONMENT_KEY}" "${PATH_VALUE}"
        ${IfNot} ${Errors}
            Return
        ${EndIf}
        ; Not there, or too long to read: only a value that's there shows up by name.
        StrCpy $R0 ""
        StrCpy $R4 0
        ${Do}
            EnumRegValue $R3 HKCU "${ENVIRONMENT_KEY}" $R4
            ${If} $R3 == ""
                ${ExitDo}
            ${ElseIf} $R3 == "${PATH_VALUE}"
                StrCpy $R6 1
                ${ExitDo}
            ${EndIf}
            IntOp $R4 $R4 + 1
        ${Loop}
    FunctionEnd
!macroend
!insertmacro ReadPath ""
!insertmacro ReadPath "un."

; Puts the install folder on the person's Path, once, so a new terminal runs snappy. Windows
; reads Path again in programs started after the broadcast.
Function AddToPath
    Call ReadPath
    ${If} $R6 = 1
        DetailPrint "Your Path is too long to add Snappy to. To use snappy in a terminal, add $INSTDIR to it."
        Return
    ${EndIf}
    Call PathWithoutSnappy
    ${If} $R5 = 1
        Return
    ${EndIf}
    ; With the ";" between them and the string's end, it has to fit NSIS's strings.
    StrLen $R3 $R0
    StrLen $R4 $INSTDIR
    IntOp $R3 $R3 + $R4
    IntOp $R3 $R3 + 2
    ${If} $R3 > ${NSIS_MAX_STRLEN}
        DetailPrint "Your Path is too long to add Snappy to. To use snappy in a terminal, add $INSTDIR to it."
        Return
    ${EndIf}
    StrCpy $R3 $R0 1 -1
    ${If} $R0 == ""
        StrCpy $R0 $INSTDIR
    ${ElseIf} $R3 == ";"
        StrCpy $R0 "$R0$INSTDIR"
    ${Else}
        StrCpy $R0 "$R0;$INSTDIR"
    ${EndIf}
    WriteRegExpandStr HKCU "${ENVIRONMENT_KEY}" "${PATH_VALUE}" $R0
    SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:${ENVIRONMENT_KEY}" /TIMEOUT=${SETTING_CHANGE_TIMEOUT_MS}
FunctionEnd

; Takes the install folder off the person's Path, leaving every other entry as it is.
Function un.RemoveFromPath
    Call un.ReadPath
    ${If} $R6 = 1
        DetailPrint "Your Path is too long to change here. Remove $INSTDIR from it."
        Return
    ${EndIf}
    Call un.PathWithoutSnappy
    ${If} $R5 = 0
        Return
    ${EndIf}
    ${If} $R1 == ""
        DeleteRegValue HKCU "${ENVIRONMENT_KEY}" "${PATH_VALUE}"
    ${Else}
        WriteRegExpandStr HKCU "${ENVIRONMENT_KEY}" "${PATH_VALUE}" $R1
    ${EndIf}
    SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:${ENVIRONMENT_KEY}" /TIMEOUT=${SETTING_CHANGE_TIMEOUT_MS}
FunctionEnd

Section "Snappy"
    !insertmacro StopSnappyForRestart

    SetOutPath "$INSTDIR"
    File "${BINDIR}\snappy.exe"
    File "${BINDIR}\snappy-app.exe"
    File "${ROOT}\LICENSE"
    File "${ROOT}\NOTICE"
    File "${ROOT}\THIRD-PARTY-NOTICES.md"
    WriteUninstaller "$INSTDIR\uninstall.exe"

    CreateShortcut "$SMPROGRAMS\Snappy.lnk" "$INSTDIR\snappy.exe"
    Call AddToPath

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

    !insertmacro StartSnappyAgain
SectionEnd

; An install that stopped part way, as when a file couldn't be replaced and the person chose
; Abort, mustn't leave a Snappy it stopped for a restart stopped, with windows still hidden.
Function .onInstFailed
    !insertmacro StartSnappyAgain
FunctionEnd

; Removes the program, its folder on the Path, and its Settings > Apps entry, and nothing of
; Snappy's: snappy uninstall runs this once it has done that. Run on its own, it quits a Snappy
; still running first, so hidden windows come back and its files can go.
Section "Uninstall"
    !insertmacro QuitSnappy

    Delete "$SMPROGRAMS\Snappy.lnk"
    Call un.RemoveFromPath
    Delete /REBOOTOK "$INSTDIR\snappy.exe"
    Delete /REBOOTOK "$INSTDIR\snappy-app.exe"
    Delete "$INSTDIR\LICENSE"
    Delete "$INSTDIR\NOTICE"
    Delete "$INSTDIR\THIRD-PARTY-NOTICES.md"
    Delete "$INSTDIR\uninstall.exe"
    ; A folder that's this process's current folder can't be deleted.
    SetOutPath "$TEMP"
    RMDir /REBOOTOK "$INSTDIR"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
