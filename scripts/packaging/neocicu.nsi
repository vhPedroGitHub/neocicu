Unicode True
Name "Neocicu"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Neocicu"
RequestExecutionLevel user

Page directory
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

Section "Install"
  SetOutPath "$INSTDIR"
  File "${PAYLOAD}\neocicu.exe"
  File "${PAYLOAD}\neocicu-cli.exe"
  File "${PAYLOAD}\neocicu-mcp.exe"
  File "${PAYLOAD}\LICENSE"
  File "${PAYLOAD}\README.md"
  CreateDirectory "$SMPROGRAMS\Neocicu"
  CreateShortcut "$SMPROGRAMS\Neocicu\Neocicu.lnk" "$INSTDIR\neocicu.exe"
  WriteUninstaller "$INSTDIR\uninstall.exe"
SectionEnd

Section "Uninstall"
  Delete "$SMPROGRAMS\Neocicu\Neocicu.lnk"
  RMDir "$SMPROGRAMS\Neocicu"
  Delete "$INSTDIR\neocicu.exe"
  Delete "$INSTDIR\neocicu-cli.exe"
  Delete "$INSTDIR\neocicu-mcp.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
