; Windowsill per-user installer (Inno Setup 6). Built by tools/release.ps1:
;   ISCC.exe /DAppVer=1.0.0 /DSrcDir=..\dist\stage /DOutDir=..\dist installer\windowsill.iss
; No admin rights: installs to %LocalAppData%\Programs\Windowsill.

#ifndef AppVer
  #define AppVer "0.0.0"
#endif
#ifndef FileVer
  #define FileVer "0.0.0"
#endif
#ifndef SrcDir
  #define SrcDir "..\dist\stage"
#endif
#ifndef OutDir
  #define OutDir "..\dist"
#endif

[Setup]
AppId={{AE3DEEF8-5982-44BF-B3AA-55C0744F4A1F}
AppName=Windowsill
AppVersion={#AppVer}
AppVerName=Windowsill {#AppVer}
AppPublisher=Zehner Software
AppPublisherURL=https://git.szehner.com/claude/windowsill
AppSupportURL=https://git.szehner.com/claude/windowsill
AppUpdatesURL=https://git.szehner.com/claude/windowsill/releases
VersionInfoVersion={#FileVer}
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=
DefaultDirName={userpf}\Windowsill
DisableProgramGroupPage=yes
DisableDirPage=auto
DefaultGroupName=Windowsill
OutputDir={#OutDir}
OutputBaseFilename=windowsill-setup-x64
SetupIconFile=..\assets\windowsill.ico
UninstallDisplayIcon={app}\windowsill.exe
UninstallDisplayName=Windowsill
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
CloseApplications=force
RestartApplications=no
LicenseFile={#SrcDir}\LICENSE

[Tasks]
Name: "startup"; Description: "Start Windowsill when Windows starts"; GroupDescription: "Options:"
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Options:"; Flags: unchecked

[Files]
Source: "{#SrcDir}\windowsill.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SrcDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SrcDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SrcDir}\THIRD-PARTY.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SrcDir}\mdi-license.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Windowsill"; Filename: "{app}\windowsill.exe"; Comment: "Rooms from Home Assistant"
Name: "{userdesktop}\Windowsill"; Filename: "{app}\windowsill.exe"; Tasks: desktopicon

[Registry]
; Same value the app writes from Settings > This PC > Start with Windows.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Windowsill"; ValueData: """{app}\windowsill.exe"" --autostart"; Tasks: startup; Flags: uninsdeletevalue

; What the app registers for its Windows notifications (src/app/toast.rs) goes with it.
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\Windowsill.App"; Flags: dontcreatekey uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\CLSID\{{7C0E6F0B-53A4-4D0E-9A5E-2F6B1A7D94C3}"; Flags: dontcreatekey uninsdeletekey

[Run]
Filename: "{app}\windowsill.exe"; Description: "Start Windowsill now"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/IM windowsill.exe /F"; Flags: runhidden; RunOnceId: "StopWindowsill"

[UninstallDelete]
Type: filesandordirs; Name: "{app}\*.old"
Type: filesandordirs; Name: "{localappdata}\Windowsill\update"
Type: dirifempty; Name: "{app}"

[UninstallDelete]
; the icon the shortcuts showed (src/app/shortcuts.rs)
Type: filesandordirs; Name: "{localappdata}\Windowsill\icons"
Type: filesandordirs; Name: "{localappdata}\Windowsill\notification-pictures"

[Code]
procedure CurStepChanged(CurStep: TSetupStep);
begin
  // Unticking "start with Windows" on a re-install removes an older entry too.
  if (CurStep = ssPostInstall) and not WizardIsTaskSelected('startup') then
    RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Windowsill');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Windowsill');
    if not UninstallSilent then
      if MsgBox('Keep your Windowsill settings (the connection to Home Assistant, pinned rooms)?' + #13#10 + #13#10 +
                'Choose Yes if you might install Windowsill again.', mbConfirmation, MB_YESNO) = IDNO then
      begin
        DelTree(ExpandConstant('{userappdata}\Windowsill'), True, True, True);
        DelTree(ExpandConstant('{localappdata}\Windowsill'), True, True, True);
      end;
  end;
end;
