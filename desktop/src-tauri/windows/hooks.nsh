; Alcedo Desktop: hooks for Tauri's NSIS installer (tauri.windows.conf.json,
; bundle > windows > nsis > installerHooks).
;
; Read from source, not run: written against tauri-cli v2.13.0,
; crates/tauri-bundler/src/bundle/windows/nsis/installer.nsi. There is no NSIS
; on the build machine; the owner runs the installer in a Windows VM.
;
; installer.nsi includes this file near its top (line 49), before PRODUCTNAME,
; MAINBINARYNAME, $UpdateMode and $DeleteAppDataCheckboxState exist. So this
; file holds literal defines and macros only. A macro's body is expanded where
; installer.nsi inserts it (POSTINSTALL at the end of `Section Install`,
; POSTUNINSTALL at the end of `Section Uninstall`), and by then all of those
; are defined. The two PRE hooks are not needed, so they are not defined.
;
; mailto is declared, never made the default. Everything here is written under
; HKCU (this user, no admin), never HKLM or SHCTX, in Thunderbird's layout: a
; ProgID, Capabilities with URLAssociations, and a RegisteredApplications
; value. Windows then lists Alcedo Desktop in Settings > Apps > Default apps,
; and the person picks it there. Nothing here writes the person's own choice,
; the shared mailto class, or the default value of Software\Clients\Mail.
;
; Text only in ASCII: makensis reads this file as UTF-8 (-INPUTCHARSET UTF8).

!define ALCEDO_NAME "Alcedo Desktop"
!define ALCEDO_CLIENT_KEY "Software\Clients\Mail\Alcedo Desktop"
!define ALCEDO_MAILTO_PROGID "AlcedoDesktop.Url.mailto"
!define ALCEDO_PROGID_KEY "Software\Classes\AlcedoDesktop.Url.mailto"
!define ALCEDO_REGISTERED_APPS_KEY "Software\RegisteredApplications"

; SHChangeNotify (shlobj_core.h): associations changed; SHCNF_FLUSH waits
; until the shell has taken the change.
!define ALCEDO_SHCNE_ASSOCCHANGED 0x08000000
!define ALCEDO_SHCNF_FLUSH 0x1000

; The vault key's Credential Manager entry, a generic credential (wincred.h
; CRED_TYPE_GENERIC = 1). Its target is alcedo_oauth::secrets::APPLICATION,
; "/", then windows_vault::VAULT_KEY_ITEM; a test in windows_vault.rs keeps
; this line in step with them.
!define ALCEDO_CRED_TYPE_GENERIC 1
!define ALCEDO_VAULT_KEY_TARGET "dev.alcedo.Mail/vault-key"

; The command the ProgID holds, read back at uninstall to see whether the
; registration belongs to this installation.
Var AlcedoRegisteredCommand

!macro ALCEDO_NOTIFY_ASSOCIATIONS_CHANGED
  System::Call 'shell32::SHChangeNotify(i ${ALCEDO_SHCNE_ASSOCCHANGED}, i ${ALCEDO_SHCNF_FLUSH}, p 0, p 0)'
!macroend

; Declares Alcedo Desktop as a mail client that can open mailto links.
; Written again on every install and update, so the paths follow $INSTDIR.
!macro ALCEDO_REGISTER_MAILTO
  ; The ProgID Windows starts for a mailto link once the person picked us.
  WriteRegStr HKCU "${ALCEDO_PROGID_KEY}" "" "Alcedo Desktop URL"
  WriteRegStr HKCU "${ALCEDO_PROGID_KEY}" "URL Protocol" ""
  WriteRegStr HKCU "${ALCEDO_PROGID_KEY}\DefaultIcon" "" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr HKCU "${ALCEDO_PROGID_KEY}\shell\open\command" "" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" $\"%1$\""

  ; What Default apps shows, and which ProgID it offers for mailto.
  WriteRegStr HKCU "${ALCEDO_CLIENT_KEY}\Capabilities" "ApplicationName" "${ALCEDO_NAME}"
  WriteRegStr HKCU "${ALCEDO_CLIENT_KEY}\Capabilities" "ApplicationDescription" "Mail Client"
  WriteRegStr HKCU "${ALCEDO_CLIENT_KEY}\Capabilities" "ApplicationIcon" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr HKCU "${ALCEDO_CLIENT_KEY}\Capabilities\URLAssociations" "mailto" "${ALCEDO_MAILTO_PROGID}"
  WriteRegStr HKCU "${ALCEDO_REGISTERED_APPS_KEY}" "${ALCEDO_NAME}" "${ALCEDO_CLIENT_KEY}\Capabilities"

  !insertmacro ALCEDO_NOTIFY_ASSOCIATIONS_CHANGED
!macroend

; Removes what ALCEDO_REGISTER_MAILTO wrote, but only when the ProgID still
; opens this installation's program, as Tauri does for its own deep links: a
; second copy installed elsewhere keeps its registration. If the person had
; picked us for mailto, Windows asks them again at the next mailto link.
!macro ALCEDO_UNREGISTER_MAILTO
  ReadRegStr $AlcedoRegisteredCommand HKCU "${ALCEDO_PROGID_KEY}\shell\open\command" ""
  ${If} $AlcedoRegisteredCommand == "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" $\"%1$\""
    DeleteRegValue HKCU "${ALCEDO_REGISTERED_APPS_KEY}" "${ALCEDO_NAME}"
    DeleteRegKey HKCU "${ALCEDO_CLIENT_KEY}"
    DeleteRegKey HKCU "${ALCEDO_PROGID_KEY}"
    !insertmacro ALCEDO_NOTIFY_ASSOCIATIONS_CHANGED
  ${EndIf}
!macroend

; The person's mail and settings, beyond the two folders Tauri's own
; "Delete app data" removes ($APPDATA\${BUNDLEID} and $LOCALAPPDATA\${BUNDLEID}:
; the webview's data and the opened attachment copies):
; - $LOCALAPPDATA\alcedo: the mail store, local drafts, the engine's opened
;   copies and the secrets vault with any set-aside copy (alcedo-store,
;   local_files.rs, windows_vault.rs; Windows ignores case, so the vault's
;   "Alcedo" folder is this one);
; - $APPDATA\alcedo-desktop: the settings (settings_store.rs);
; - $APPDATA\alcedo\oauth.toml: the OAuth client settings the app reads
;   (local_files.rs); the folder goes only if nothing else is in it;
; - the vault key in Credential Manager.
; Data moved elsewhere with ALCEDO_DB or ALCEDO_DESKTOP_CONFIG_DIR is not
; reached. A guard per folder: an empty variable must never turn the path
; into one at the root of the drive.
!macro ALCEDO_DELETE_USER_DATA
  SetShellVarContext current
  ${If} $LOCALAPPDATA != ""
    RMDir /r "$LOCALAPPDATA\alcedo"
  ${EndIf}
  ${If} $APPDATA != ""
    RMDir /r "$APPDATA\alcedo-desktop"
    Delete "$APPDATA\alcedo\oauth.toml"
    RMDir "$APPDATA\alcedo"
  ${EndIf}
  System::Call 'advapi32::CredDeleteW(w "${ALCEDO_VAULT_KEY_TARGET}", i ${ALCEDO_CRED_TYPE_GENERIC}, i 0)'
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro ALCEDO_REGISTER_MAILTO
!macroend

; Tauri's uninstaller sets $UpdateMode from /UPDATE and
; $DeleteAppDataCheckboxState from the "Delete app data" box (or
; /DELETEAPPDATA). The data test is the same as Tauri's own (installer.nsi,
; lines 649-650), and it runs right after Tauri's block.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    !insertmacro ALCEDO_UNREGISTER_MAILTO
  ${EndIf}
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    !insertmacro ALCEDO_DELETE_USER_DATA
  ${EndIf}
!macroend
