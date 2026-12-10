; Extra steps for the SpiderRed installer (hooked into Tauri's NSIS script).
;
; Autostart is a per-user "Run" entry, offered as a checkbox on the wizard's last page next to
; "Create desktop shortcut" and "Run SpiderRed". It is unchecked for a new install, checked if
; autostart is already on, and ticking or unticking it applies immediately. Silent and passive
; installs never show the page, so they never add autostart. The uninstaller removes the entry.
;
; The backend runs as the Windows Service "SpiderRed" (ADR-020). The installer is per-machine, so
; it runs with administrator rights and can register the service. The service runs as the system,
; so the install folder is closed to everyone but the system and the administrators first
; (ADR-037), and the service keeps all its data in `data` inside that folder:
;
;   before copying files   stop the service, then close the install folder
;   after copying files    move the data of an earlier version in, then install and start
;   before removing files  remove the service (an update only stops it)
;   after removing files   delete `data` when "Delete the application data" is ticked
;
; Other than the folder being closed, the service must never be able to break the installation: if
; a step fails, the app still works (it runs the backend itself), so failures are only reported.

!define SPIDERRED_RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define SPIDERRED_SERVICE_EXE "$INSTDIR\spiderred-service.exe"
!define SPIDERRED_DATA_DIR "$INSTDIR\data"

Var SpiderRedAutostartBox
; The folder an earlier version was installed in, read before the template writes the new one.
Var SpiderRedOldInstallDir

; Defined through a macro because ${MAINBINARYNAME} is not known yet where this file is included.
!macro SPIDERRED_FUNCTIONS
  Function SpiderRedAutostartApply
    ${NSD_GetState} $SpiderRedAutostartBox $0
    ${If} $0 == ${BST_CHECKED}
      WriteRegStr HKCU "${SPIDERRED_RUN_KEY}" "SpiderRed" '"$INSTDIR\${MAINBINARYNAME}.exe" --minimized'
    ${Else}
      DeleteRegValue HKCU "${SPIDERRED_RUN_KEY}" "SpiderRed"
    ${EndIf}
  FunctionEnd

  ; Closes the install folder: the administrators own it, only the system and the administrators
  ; may change it, and users may read and run what is in it. Whatever is already inside gets the
  ; same, except `data`, which is closed more tightly by the service. The same steps are in
  ; crates/winnet/tests/files.rs, which checks what they do. *S-1-5-18 is the system,
  ; *S-1-5-32-544 the administrators and *S-1-5-32-545 the users, which works on every language of
  ; Windows. Only an empty folder or one of an earlier SpiderRed is taken: closing a folder of
  ; other programs would change who may use them.
  ;
  ; Leaves 0 in $0 when done, 1 when the folder holds other files, 2 when Windows refused.
  Function SpiderRedLockInstallDir
    Push $1
    Push $2
    Push $3
    Push $4

    ; $3 counts what is in the folder, $4 is 1 when any of it is SpiderRed's.
    StrCpy $3 0
    StrCpy $4 0
    FindFirst $1 $2 "$INSTDIR\*.*"
    SpiderRedScanLoop:
      StrCmp $2 "" SpiderRedScanEnd
      StrCmp $2 "." SpiderRedScanNext
      StrCmp $2 ".." SpiderRedScanNext
      IntOp $3 $3 + 1
      StrCmp $2 "data" SpiderRedScanOurs
      StrCmp $2 "uninstall.exe" SpiderRedScanOurs
      StrCmp $2 "spiderred-service.exe" SpiderRedScanOurs
      Goto SpiderRedScanNext
      SpiderRedScanOurs:
        StrCpy $4 1
      SpiderRedScanNext:
        FindNext $1 $2
        Goto SpiderRedScanLoop
    SpiderRedScanEnd:
    FindClose $1
    ${If} $3 > 0
    ${AndIf} $4 = 0
      StrCpy $0 1
      Goto SpiderRedLockDone
    ${EndIf}

    nsExec::ExecToLog 'icacls "$INSTDIR" /setowner *S-1-5-32-544 /T /C /L'
    Pop $0
    StrCmp $0 0 0 SpiderRedLockFailed
    ; A folder made where nothing is passed on keeps the default entries of the account that made
    ; it, and removing inheritance does not remove those. The reset drops them.
    nsExec::ExecToLog 'icacls "$INSTDIR" /reset'
    Pop $0
    StrCmp $0 0 0 SpiderRedLockFailed
    nsExec::ExecToLog 'icacls "$INSTDIR" /inheritance:r /grant:r *S-1-5-18:(OI)(CI)F *S-1-5-32-544:(OI)(CI)F *S-1-5-32-545:(OI)(CI)RX'
    Pop $0
    StrCmp $0 0 0 SpiderRedLockFailed
    FindFirst $1 $2 "$INSTDIR\*.*"
    SpiderRedResetLoop:
      StrCmp $2 "" SpiderRedResetEnd
      StrCmp $2 "." SpiderRedResetNext
      StrCmp $2 ".." SpiderRedResetNext
      StrCmp $2 "data" SpiderRedResetNext
      nsExec::ExecToLog 'icacls "$INSTDIR\$2" /reset /T /C /L'
      Pop $0
      StrCmp $0 0 SpiderRedResetNext
      FindClose $1
      Goto SpiderRedLockFailed
      SpiderRedResetNext:
        FindNext $1 $2
        Goto SpiderRedResetLoop
    SpiderRedResetEnd:
    FindClose $1
    StrCpy $0 0
    Goto SpiderRedLockDone

    SpiderRedLockFailed:
      StrCpy $0 2
    SpiderRedLockDone:
    Pop $4
    Pop $3
    Pop $2
    Pop $1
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
  !insertmacro SPIDERRED_FUNCTIONS
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW SpiderRedAutostartShow
!macroend

!macro NSIS_HOOK_PREINSTALL
  ReadRegStr $SpiderRedOldInstallDir SHCTX "${MANUPRODUCTKEY}" ""

  ; An update: the old service holds its program file open.
  ${If} ${FileExists} "${SPIDERRED_SERVICE_EXE}"
    DetailPrint "Stopping the SpiderRed service"
    nsExec::ExecToLog '"${SPIDERRED_SERVICE_EXE}" stop'
    Pop $0
  ${EndIf}
  ; The same when the new install goes into another folder than the old one.
  ${If} $SpiderRedOldInstallDir != ""
  ${AndIf} $SpiderRedOldInstallDir != $INSTDIR
  ${AndIf} ${FileExists} "$SpiderRedOldInstallDir\spiderred-service.exe"
    DetailPrint "Stopping the SpiderRed service of the old install folder"
    nsExec::ExecToLog '"$SpiderRedOldInstallDir\spiderred-service.exe" stop'
    Pop $0
  ${EndIf}

  ; Before any program file is copied: the service runs as the system.
  DetailPrint "Closing the install folder to other accounts"
  Call SpiderRedLockInstallDir
  ${If} $0 = 1
    MessageBox MB_OK|MB_ICONSTOP "SpiderRed needs a folder of its own, and the folder you chose already holds other files. Choose an empty or a new folder and run the installer again." /SD IDOK
    Abort
  ${ElseIf} $0 <> 0
    MessageBox MB_OK|MB_ICONSTOP "SpiderRed could not close its install folder to other accounts, so it was not installed. Run the installer again, or choose another folder." /SD IDOK
    Abort
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Earlier versions kept the data in %ProgramData%\SpiderRed, or in the data folder of another
  ; install folder. The service program moves it in, once, and only from a folder that the system,
  ; an administrator or this account owns. The service is not running yet, so it finds the
  ; database in place when it starts.
  DetailPrint "Moving the data of an earlier version"
  Push $1
  ReadEnvStr $1 ProgramData
  ${If} $1 != ""
    nsExec::ExecToLog '"${SPIDERRED_SERVICE_EXE}" move-data "$1\SpiderRed"'
    Pop $0
  ${EndIf}
  Pop $1
  ${If} $SpiderRedOldInstallDir != ""
  ${AndIf} $SpiderRedOldInstallDir != $INSTDIR
    nsExec::ExecToLog '"${SPIDERRED_SERVICE_EXE}" move-data "$SpiderRedOldInstallDir\data"'
    Pop $0
    ; The registry now points to the new folder, so the old program could never be uninstalled
    ; again. Remove what the installer put there; a folder that still holds anything else stays.
    Delete "$SpiderRedOldInstallDir\spiderred-service.exe"
    Delete "$SpiderRedOldInstallDir\${MAINBINARYNAME}.exe"
    Delete "$SpiderRedOldInstallDir\uninstall.exe"
    RMDir "$SpiderRedOldInstallDir"
  ${EndIf}

  ; Files made by this installer belong to the account that runs it, and whoever owns a file can
  ; change who may write to it. The service refuses to start from files that anyone but the
  ; system or an administrator owns, so everything in the folder goes to the administrators now.
  DetailPrint "Handing the install folder to the administrators"
  nsExec::ExecToLog 'icacls "$INSTDIR" /setowner *S-1-5-32-544 /T /C /L'
  Pop $0
  ${If} $0 != 0
    DetailPrint "The owner of the install folder could not be changed (code $0)"
    MessageBox MB_OK|MB_ICONEXCLAMATION "SpiderRed could not finish closing its install folder, so its background service will not start. The app still works. You can run the installer again to try once more." /SD IDOK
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
  ; The service's data goes only when the person asked for that. An update keeps it.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    RMDir /r "${SPIDERRED_DATA_DIR}"
    ; The template tried to remove the install folder before the data was gone.
    RMDir "$INSTDIR"
  ${EndIf}
!macroend
