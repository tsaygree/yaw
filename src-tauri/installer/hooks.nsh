; YAW's clean-up when it is uninstalled (docs/DESIGN.md sections 4.4 and 8).
; Tauri's NSIS template inserts this macro at the end of its uninstall section, after its own deletions.
; scripts/check-installer.mjs allows only the statements used here: change both together.
;
; Not in update mode, the start-with-Windows value and the notification identity point to the removed program, so
; they go. YAW's folder goes only when the user ticks "Delete the application data": an upgrade through Tauri's
; "Uninstall before installing" runs the old uninstaller too, and the settings must survive it.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "YAW"
    DeleteRegKey HKCU "Software\Classes\AppUserModelId\${BUNDLEID}"
    ${If} $DeleteAppDataCheckboxState = 1
      SetShellVarContext current
      ; WebView2's processes can hold files for a moment after YAW has closed: try up to 10 times, 300 ms apart.
      StrCpy $R0 0
      ${Do}
        RMDir /r "$LOCALAPPDATA\Yaw"
        ${IfNot} ${FileExists} "$LOCALAPPDATA\Yaw\*.*"
          ${Break}
        ${EndIf}
        IntOp $R0 $R0 + 1
        ${If} $R0 >= 10
          ${Break}
        ${EndIf}
        Sleep 300
      ${Loop}
    ${EndIf}
  ${EndIf}
!macroend
