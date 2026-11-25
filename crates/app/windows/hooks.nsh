; Installer hooks for JournalKO. The installer script includes this file and inserts each macro
; at its named place.

; Asks a copy that runs from the install folder to close itself, so it ends the way it does when
; quit from the tray, and waits a short while for it to leave. The installer's own running-app
; check comes right after and still closes a copy that did not leave.
;
; A program file cannot be opened for writing while it runs, so a file that opens means nothing
; runs from it, and nothing is launched: an older build that does not know `--quit` would start
; and stay running. A file that does not open is not proof that a copy runs, though: a virus
; scanner or the shell reading the file's icon can hold it for a moment. So the launch happens
; only when the running copy's single-instance window also exists (the plugin names its class
; `<identifier>-sic` and its title `<identifier>-siw`). That copy receives the launch and the
; launch ends: one that knows `--quit` closes; an older one only shows its window and is left to
; the check that follows.
;
; Whatever holds the file, with or without a launch, the hook then waits until the file opens
; for writing again: at most 5 seconds, in steps of 250 ms, then the installer goes on either
; way. The wait covers the copy that is closing, the launch itself (it holds the same file while
; it runs) and a short hold by a scanner or the shell, which is over before the running-app
; check that follows would try to close whoever holds the file.
!macro JOURNALKO_ASK_TO_QUIT
  Push $0
  Push $1
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ClearErrors
    FileOpen $0 "$INSTDIR\${MAINBINARYNAME}.exe" a
    ${If} ${Errors}
      System::Call 'user32::FindWindowW(w "${BUNDLEID}-sic", w "${BUNDLEID}-siw") p .r1'
      ${If} $1 P<> 0
        Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --quit'
      ${EndIf}
      StrCpy $1 0
      ${Do}
        Sleep 250
        IntOp $1 $1 + 1
        ClearErrors
        FileOpen $0 "$INSTDIR\${MAINBINARYNAME}.exe" a
        ${IfNot} ${Errors}
          FileClose $0
          ${Break}
        ${EndIf}
      ${LoopWhile} $1 < 20
    ${Else}
      FileClose $0
    ${EndIf}
  ${EndIf}
  Pop $1
  Pop $0
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro JOURNALKO_ASK_TO_QUIT
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro JOURNALKO_ASK_TO_QUIT
!macroend

; A real uninstall, not the one an update runs, removes the start-with-Windows values the app
; writes (the current name and the older one) and the record of the user turning it off in
; Task Manager. Only when app data is to be deleted does it also remove the app's data folder:
; that one folder, by its full name. App data is deleted when the user ticked the box on the
; confirm page or, since a silent uninstall never shows that page, when the uninstaller was
; started with /DELETEAPPDATA.
;
; The folder is removed by the system's own directory removal, which removes a link inside the
; folder (a junction or a symbolic link) as a link, without following it: whatever the link
; points to outside the folder stays. NSIS's own recursive delete would follow such a link and
; delete what it points to. The command runs without a console window and with /d, so no
; AutoRun command set up for the command prompt runs with it or holds up the uninstall. Its exit
; code is not used: the folder may already be gone.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "JournalKO"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Journal for 2XKO"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "JournalKO"
    Push $0
    Push $1
    StrCpy $1 0
    ${If} $DeleteAppDataCheckboxState = 1
      StrCpy $1 1
    ${EndIf}
    ClearErrors
    ${GetOptions} $CMDLINE "/DELETEAPPDATA" $0
    ${IfNot} ${Errors}
      StrCpy $1 1
    ${EndIf}
    ${If} $1 = 1
      SetShellVarContext current
      ${If} $LOCALAPPDATA != ""
        nsExec::Exec '"$SYSDIR\cmd.exe" /d /c rd /s /q "$LOCALAPPDATA\JournalKO"'
        Pop $0
      ${EndIf}
    ${EndIf}
    Pop $1
    Pop $0
  ${EndIf}
!macroend
