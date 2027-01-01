; Begone's sign-in task goes with Begone, but not when an update is replacing it.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    ReadEnvStr $0 USERNAME
    nsExec::Exec 'schtasks /Delete /F /TN "Begone at sign-in ($0)"'
    Pop $0
  ${EndIf}
!macroend
