; Makes nothing but the uninstaller program (unins000.exe) that windowsill.iss would install, so
; the update zip can carry it. tools/release.ps1 runs this on the build PC: no files, no shortcuts,
; no registry entry.
#ifndef AppVer
  #define AppVer "0.0.0"
#endif
#ifndef FileVer
  #define FileVer "0.0.0"
#endif
#ifndef OutDir
  #define OutDir "..\dist"
#endif

[Setup]
AppId=WindowsillUninstallerBuild
AppName=Windowsill
AppVersion={#AppVer}
AppPublisher=Zehner Software
VersionInfoVersion={#FileVer}
DefaultDirName={tmp}\windowsill-uninstaller
CreateUninstallRegKey=no
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
OutputDir={#OutDir}
OutputBaseFilename=uninstaller-build
SetupIconFile=..\assets\windowsill.ico
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
