Unicode True
Name "Neocicu"
OutFile "${OUTPUT}"
InstallDir "$PROGRAMFILES64\Neocicu (NSIS)"
RequestExecutionLevel admin

Page directory
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\NeocicuNSIS"

Function .onInit
  SetRegView 64
  SetShellVarContext all
  ReadRegStr $0 HKLM "${UNINSTALL_KEY}" "InstallLocation"
  StrCmp $0 "" +2
  StrCpy $INSTDIR $0
FunctionEnd

Section
  SetOutPath "$INSTDIR"
  File "payload/neocicu.exe"
  File "payload/neocicu-cli.exe"
  File "payload/neocicu-mcp.exe"
  File "payload/LICENSE"
  File "payload/README.md"
  CreateShortcut "$SMPROGRAMS\Neocicu (NSIS).lnk" "$INSTDIR\neocicu.exe"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayName" "Neocicu (NSIS)"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "Publisher" "Neocicu"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "UninstallString" '$\"$INSTDIR\uninstall.exe$\"'
  WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetRegView 64
  SetShellVarContext all
  Delete "$SMPROGRAMS\Neocicu (NSIS).lnk"
  Delete "$INSTDIR\neocicu.exe"
  Delete "$INSTDIR\neocicu-cli.exe"
  Delete "$INSTDIR\neocicu-mcp.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKLM "${UNINSTALL_KEY}"
SectionEnd
