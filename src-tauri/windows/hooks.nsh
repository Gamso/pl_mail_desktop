; Added to Tauri's installer script: what the uninstaller has to clean up besides Tauri's own list.

; The names below are the ones src/default_app.rs writes.
!define MAILTO_PROGID "Software\Classes\plMailDesktop.Mailto"
!define MAILTO_CLIENT "Software\Clients\Mail\plMail Desktop"
!define MAILTO_NAME "plMail Desktop"
; Where keyring keeps the app password (user.service, see src/lib.rs).
!define PASSWORD_TARGET "app-password.plmail-client"

!macro NSIS_HOOK_POSTUNINSTALL
  ; An update runs the old uninstaller too, and must keep everything.
  ${If} $UpdateMode <> 1
    DeleteRegKey HKCU "${MAILTO_PROGID}"
    DeleteRegKey HKCU "${MAILTO_CLIENT}"
    DeleteRegValue HKCU "Software\RegisteredApplications" "${MAILTO_NAME}"
  ${EndIf}

  ; "Delete the application data" includes the password in the Windows credential store.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    System::Call 'advapi32::CredDeleteW(w "${PASSWORD_TARGET}", i 1, i 0) i .r0'
  ${EndIf}
!macroend
