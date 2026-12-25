; The app edits PATH itself: NSIS cuts strings at 1024 characters, which would
; destroy a longer one.
!macro NSIS_HOOK_POSTINSTALL
  ExecWait '"$INSTDIR\nexusvoice.exe" path add'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\nexusvoice.exe" path remove'
  ${EndIf}
!macroend
