Unicode True
Name "Neocicu"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Neocicu"
RequestExecutionLevel user

Page directory
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

!define START_MENU_DIR "$SMPROGRAMS\Neocicu"
!define START_MENU_LINK "${START_MENU_DIR}\Neocicu.lnk"
!define SHORTCUT_MARKER "$INSTDIR\.neocicu-shortcut.sha256"
!define ROOT_MARKER "$INSTDIR\.neocicu-install-root"

; Embed the ownership helper in the compiled installer/uninstaller. Never run a
; script loaded from the install directory, which may have been replaced.
!macro RunOwnershipHelper MODE FAILURE_LABEL
  InitPluginsDir
  FileOpen $9 "$PLUGINSDIR\neocicu-helper.b64" w
  IfErrors ${FAILURE_LABEL}
  !include "${HELPER_EMBED_NSH}"
  FileClose $9
  IfErrors ${FAILURE_LABEL}
  System::Call 'kernel32::SetEnvironmentVariableW(w "NEOCICU_MODE", w "${MODE}") i.r1'
  System::Call 'kernel32::SetEnvironmentVariableW(w "NEOCICU_INSTALL_DIR", w "$INSTDIR") i.r1'
  System::Call 'kernel32::SetEnvironmentVariableW(w "NEOCICU_SHORTCUT_PATH", w "${START_MENU_LINK}") i.r1'
  System::Call 'kernel32::SetEnvironmentVariableW(w "NEOCICU_SHORTCUT_MARKER", w "${SHORTCUT_MARKER}") i.r1'
  System::Call 'kernel32::SetEnvironmentVariableW(w "NEOCICU_ROOT_MARKER", w "${ROOT_MARKER}") i.r1'
  System::Call 'kernel32::SetEnvironmentVariableW(w "NEOCICU_HELPER_B64", w "$PLUGINSDIR\neocicu-helper.b64") i.r1'
  ExecWait '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$$code=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String([IO.File]::ReadAllText($$env:NEOCICU_HELPER_B64,[Text.Encoding]::Unicode).Trim())); & ([ScriptBlock]::Create($$code))"' $0
!macroend

!macro PreflightInstall
  ; Check both shared locations before creating either. GetFileAttributesW also
  ; rejects existing files/directories selected through the directory page or /D.
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR") i.r0'
  IntCmp $0 -1 check_start_menu install_destination_exists install_destination_exists
install_destination_exists:
  SetErrorLevel 2
  MessageBox MB_ICONSTOP|MB_OK "Install destination already exists. Neocicu NSIS supports fresh installs only; choose a new empty path."
  Abort

check_start_menu:
  System::Call 'kernel32::GetFileAttributesW(w "${START_MENU_DIR}") i.r0'
  IntCmp $0 -1 preflight_done start_menu_exists start_menu_exists
start_menu_exists:
  SetErrorLevel 2
  MessageBox MB_ICONSTOP|MB_OK "The Neocicu Start Menu folder already exists. It will not be modified."
  Abort

preflight_done:
!macroend

Function .onInstFailed
  SetErrorLevel 3
  MessageBox MB_ICONSTOP|MB_OK "Neocicu installation failed after writing may have started. No recursive cleanup was attempted; inspect the chosen install path."
FunctionEnd

Section "Install"
  !insertmacro PreflightInstall

  ; Exclusive directory creation closes the preflight-to-create race. Require
  ; the chosen parent to exist; do not create directories outside our scope.
  System::Call 'kernel32::CreateDirectoryW(w "$INSTDIR", p0) i.r0'
  IntCmp $0 0 install_dir_failed install_dir_created install_dir_created
install_dir_created:
  System::Call 'kernel32::CreateDirectoryW(w "${START_MENU_DIR}", p0) i.r0'
  IntCmp $0 0 start_menu_dir_failed start_menu_dir_created start_menu_dir_created
start_menu_dir_created:

  SetOverwrite off
  SetOutPath "$INSTDIR"
  IfErrors install_failed
  File "${PAYLOAD}\neocicu.exe"
  IfErrors install_failed
  File "${PAYLOAD}\neocicu-cli.exe"
  IfErrors install_failed
  File "${PAYLOAD}\neocicu-mcp.exe"
  IfErrors install_failed
  File "${PAYLOAD}\LICENSE"
  IfErrors install_failed
  File "${PAYLOAD}\README.md"
  IfErrors install_failed
  ; Helper creates the link without replacing an existing file and stores its
  ; SHA-256 identity for a later ownership check during uninstall.
  SetOutPath "$TEMP"
  IfErrors install_failed
  !insertmacro RunOwnershipHelper "Install" install_failed
  IntCmp $0 0 shortcut_created install_failed

shortcut_created:
  WriteUninstaller "$INSTDIR\uninstall.exe"
  IfErrors install_failed
  Goto install_done

install_dir_failed:
  SetErrorLevel 2
  MessageBox MB_ICONSTOP|MB_OK "Could not exclusively create the install directory. It may have been created by another process; no files were installed."
  Abort

start_menu_dir_failed:
  RMDir "$INSTDIR"
  SetErrorLevel 2
  MessageBox MB_ICONSTOP|MB_OK "Could not exclusively create the Neocicu Start Menu folder. No payload files were installed."
  Abort

install_failed:
  SetErrorLevel 3
  MessageBox MB_ICONSTOP|MB_OK "Neocicu installation was incomplete. Only exact known paths are managed; inspect the install and Start Menu folders before retrying."
  Abort

install_done:
SectionEnd

Section "Uninstall"
  ; All removals occur from handles opened without write/delete sharing after
  ; verifying the root and child paths are regular files inside that root.
  SetOutPath "$TEMP"
  !insertmacro RunOwnershipHelper "Uninstall" uninstall_failed
  IntCmp $0 0 uninstall_complete uninstall_failed uninstall_failed

uninstall_failed:
  SetErrorLevel 3
  MessageBox MB_ICONSTOP|MB_OK "Neocicu uninstall failed or was incomplete; inspect the remaining install files before retrying."
  Abort

uninstall_complete:
  ; NSIS self-copies the uninstaller to %TEMP% before running this section,
  ; so its native Delete instruction can safely remove the on-disk image.
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
