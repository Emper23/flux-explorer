!macro NSIS_HOOK_PREUNINSTALL
  IfFileExists "$INSTDIR\FluxExplorer.exe" 0 flux_restore_done
  ClearErrors
  ExecWait '"$INSTDIR\FluxExplorer.exe" --restore-folder-default' $0
  IfErrors flux_restore_failed
  StrCmp $0 0 flux_restore_done
  flux_restore_failed:
    MessageBox MB_OK|MB_ICONSTOP "Flux Explorer could not restore its Windows folder association. Open Flux Explorer and restore the Windows default before uninstalling." /SD IDOK
    Abort
  flux_restore_done:
!macroend
