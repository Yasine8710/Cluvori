; Cluvori installer hooks (spec 8; issue #23).

!macro NSIS_HOOK_PREFINISHPAGE
  !ifdef MUI_FINISHPAGE_TEXT
    !undef MUI_FINISHPAGE_TEXT
  !endif
  !define MUI_FINISHPAGE_TEXT "Cluvori is installed. Tap Ctrl twice from anywhere to search your files.$\r$\n$\r$\nCluvori is one feature of Teko, a desktop assistant in the works: teko-site-theta.vercel.app"
!macroend

; "Delete the application data" also removes Cluvori's own folder (index, settings, log) and the
; Gemini key from Credential Manager. Never on an update.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    RmDir /r "$LOCALAPPDATA\Cluvori"
    nsExec::Exec 'cmdkey /delete:Cluvori/GeminiKey'
  ${EndIf}
!macroend
