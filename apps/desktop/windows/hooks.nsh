; Extra steps for the SpiderRed installer (hooked into Tauri's NSIS script).
;
; Autostart is a per-user "Run" entry, offered as a checkbox on the wizard's last page next to
; "Create desktop shortcut" and "Run SpiderRed". It is unchecked for a new install, checked if
; autostart is already on, and ticking or unticking it applies immediately. Silent and passive
; installs never show the page, so they never add autostart. The uninstaller removes the entry.
;
; The backend runs as the Windows Service "SpiderRed" (ADR-020). The installer is per-machine, so
; it runs with administrator rights and can register the service:
;
;   before copying files   stop the service, so its program file can be replaced
;   after copying files    copy the old per-user database over once, then install and start
;   before removing files  remove the service (an update only stops it)
;   after removing files   delete the service's data when "Delete the application data" is ticked
;
; The service must never be able to break the installation: if a step fails, the app still works
; (it runs the backend itself), so failures are only reported.

!define SPIDERRED_RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define SPIDERRED_SERVICE_EXE "$INSTDIR\spiderred-service.exe"
!define SPIDERRED_DATA_DIR "$%ProgramData%\SpiderRed"

Var SpiderRedAutostartBox

; Defined through a macro because ${MAINBINARYNAME} is not known yet where this file is included.
!macro SPIDERRED_AUTOSTART_FUNCTIONS
  Function SpiderRedAutostartApply
    ${NSD_GetState} $SpiderRedAutostartBox $0
    ${If} $0 == ${BST_CHECKED}
      WriteRegStr HKCU "${SPIDERRED_RUN_KEY}" "SpiderRed" '"$INSTDIR\${MAINBINARYNAME}.exe" --minimized'
    ${Else}
      DeleteRegValue HKCU "${SPIDERRED_RUN_KEY}" "SpiderRed"
    ${EndIf}
  FunctionEnd

  ; Runs just before the last page is shown: adds the checkbox under the existing two.
  Function SpiderRedAutostartShow
    ${NSD_CreateCheckbox} 120u 130u 195u 10u "Start SpiderRed when I sign in to Windows"
    Pop $SpiderRedAutostartBox
    SetCtlColors $SpiderRedAutostartBox "SYSCLR:WINDOWTEXT" "SYSCLR:WINDOW"
    ReadRegStr $0 HKCU "${SPIDERRED_RUN_KEY}" "SpiderRed"
    ${If} $0 != ""
      ${NSD_Check} $SpiderRedAutostartBox
    ${EndIf}
    ${NSD_OnClick} $SpiderRedAutostartBox SpiderRedAutostartApply
  FunctionEnd
!macroend

!macro NSIS_HOOK_PREFINISHPAGE
  !insertmacro SPIDERRED_AUTOSTART_FUNCTIONS
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW SpiderRedAutostartShow
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; An update: the old service holds its program file open.
  ${If} ${FileExists} "${SPIDERRED_SERVICE_EXE}"
    DetailPrint "Stopping the SpiderRed service"
    nsExec::ExecToLog '"${SPIDERRED_SERVICE_EXE}" stop'
    Pop $0
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Earlier versions kept the device names in the user's own folder. Copy that database to the
  ; service's folder once. Only when that folder is not there yet: every user may make a folder
  ; in %ProgramData%, so one that already exists could belong to someone else. (The service
  ; checks that again each time it starts.) The folder is closed to everyone but the system and
  ; the administrators before anything is put into it. *S-1-5-18 is the system and *S-1-5-32-544
  ; the administrators, which works on every language of Windows.
  ${IfNot} ${FileExists} "${SPIDERRED_DATA_DIR}"
  ${AndIf} ${FileExists} "$LOCALAPPDATA\${BUNDLEID}\spiderred.db"
    DetailPrint "Copying your device names to the SpiderRed service"
    CreateDirectory "${SPIDERRED_DATA_DIR}"
    nsExec::ExecToLog 'icacls "${SPIDERRED_DATA_DIR}" /inheritance:r /grant:r *S-1-5-18:(OI)(CI)F *S-1-5-32-544:(OI)(CI)F'
    Pop $0
    ${If} $0 == 0
      CopyFiles /SILENT "$LOCALAPPDATA\${BUNDLEID}\spiderred.db" "${SPIDERRED_DATA_DIR}\spiderred.db"
    ${Else}
      DetailPrint "The data folder could not be closed to other users, so the device names were not copied"
    ${EndIf}
  ${EndIf}

  DetailPrint "Installing the SpiderRed service"
  nsExec::ExecToLog '"${SPIDERRED_SERVICE_EXE}" install'
  Pop $0
  ${If} $0 != 0
    DetailPrint "The SpiderRed service could not be installed (code $0)"
    MessageBox MB_OK|MB_ICONEXCLAMATION "SpiderRed could not set up its background service. The app still works, but it cannot show how much data each program uses. You can run the installer again to try once more." /SD IDOK
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; An update keeps the start-with-Windows choice: a quiet update never shows the last page,
  ; so nothing would put the entry back.
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "${SPIDERRED_RUN_KEY}" "SpiderRed"
  ${EndIf}

  ; An update only stops the service. The new installer starts it again.
  ${If} ${FileExists} "${SPIDERRED_SERVICE_EXE}"
    ${If} $UpdateMode = 1
      nsExec::ExecToLog '"${SPIDERRED_SERVICE_EXE}" stop'
    ${Else}
      DetailPrint "Removing the SpiderRed service"
      nsExec::ExecToLog '"${SPIDERRED_SERVICE_EXE}" uninstall'
    ${EndIf}
    Pop $0
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; The service's data (database, logs) goes only when the person asked for that.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    RMDir /r "${SPIDERRED_DATA_DIR}"
  ${EndIf}
!macroend
