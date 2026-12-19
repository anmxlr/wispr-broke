Unicode true
Name "Wispr Broke"
OutFile "${OUTPUT}"
Icon "${ICON}"
RequestExecutionLevel user
SetCompress off
CRCCheck force
VIProductVersion "${VERSION}.0"
VIAddVersionKey "CompanyName" "anmxlr"
VIAddVersionKey "ProductName" "Wispr Broke"
VIAddVersionKey "FileDescription" "Wispr Broke x64 Installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Wispr Broke contributors"

; Windows Installer owns setup, elevation, upgrades and uninstall for both formats.
Function .onInit
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File /oname=setup.msi "${MSI}"
  StrCpy $0 ""
  IfSilent 0 +2
    StrCpy $0 "/qn /norestart"
  ClearErrors
  ExecWait '"$SYSDIR\msiexec.exe" /i "$PLUGINSDIR\setup.msi" $0' $1
  IfErrors 0 +2
    StrCpy $1 1603
  SetErrorLevel $1
  Quit
FunctionEnd
Section
SectionEnd
