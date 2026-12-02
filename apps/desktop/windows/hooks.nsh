; Extra steps for the SpiderRed installer (hooked into Tauri's NSIS script).
;
; Autostart is a per-user "Run" entry, offered as a checkbox on the wizard's last page next to
; "Create desktop shortcut" and "Run SpiderRed". It is unchecked for a new install, checked if
; autostart is already on, and ticking or unticking it applies immediately. Silent and passive
; installs never show the page, so they never add autostart. The uninstaller removes the entry.

!define SPIDERRED_RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"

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

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegValue HKCU "${SPIDERRED_RUN_KEY}" "SpiderRed"
!macroend
