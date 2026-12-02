; Extra steps for the SpiderRed installer (hooked into Tauri's NSIS script).
; Autostart is a per-user "Run" entry. It is only added when the user says yes,
; and it is removed again by the uninstaller.

!define SPIDERRED_RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"

!macro NSIS_HOOK_POSTINSTALL
  ; Silent installs never ask questions and never add autostart.
  IfSilent spiderred_skip_autostart
  MessageBox MB_YESNO|MB_ICONQUESTION "Start SpiderRed automatically when you sign in to Windows?$\r$\n$\r$\nIt will run quietly in the system tray. You can turn this off later in Windows Settings, under Apps > Startup." IDNO spiderred_skip_autostart
  WriteRegStr HKCU "${SPIDERRED_RUN_KEY}" "SpiderRed" '"$INSTDIR\${MAINBINARYNAME}.exe" --minimized'
  spiderred_skip_autostart:
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegValue HKCU "${SPIDERRED_RUN_KEY}" "SpiderRed"
!macroend
