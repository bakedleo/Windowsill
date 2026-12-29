; Windowsill per-user installer (Inno Setup 6). Built by tools/release.ps1:
;   ISCC.exe /DAppVer=1.0.0 /DSrcDir=..\dist\stage /DOutDir=..\dist installer\windowsill.iss
; No admin rights: installs to %LocalAppData%\Programs\Windowsill.
;
; With /DUninstallerOnly it makes uninstaller.exe, which an in-app update brings along (src/app/shortcuts.rs). That one
; copies nothing. It is run over the installed copy, so that Windows' uninstaller learns what this version has to
; remove: it keeps a list of its own (unins000.dat), which only a setup program can add to.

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
AppPublisherURL=https://github.com/bakedleo/Windowsill
AppSupportURL=https://github.com/bakedleo/Windowsill/issues
AppUpdatesURL=https://github.com/bakedleo/Windowsill/releases
VersionInfoVersion={#FileVer}
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=
DefaultDirName={userpf}\Windowsill
DisableProgramGroupPage=yes
DisableDirPage=auto
DefaultGroupName=Windowsill
OutputDir={#OutDir}
#ifdef UninstallerOnly
OutputBaseFilename=uninstaller
CloseApplications=no
#else
OutputBaseFilename=windowsill-setup-x64
CloseApplications=force
; (the installed one also has the licences of the libraries, too long for this page)
LicenseFile=..\LICENSE
#endif
SetupIconFile=..\assets\windowsill.ico
UninstallDisplayIcon={app}\Windowsill.exe
UninstallDisplayName=Windowsill
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern dynamic
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
RestartApplications=no

[Messages]
; (names and short labels in Title Case, as in the app)
LicenseAccepted=I &Accept the Agreement
LicenseNotAccepted=I &Do Not Accept the Agreement
ReadyMemoDir=Destination Location:
ReadyMemoTasks=Additional Tasks:
CloseApplications=&Automatically Close the Applications
DontCloseApplications=&Do Not Close the Applications
YesRadio=&Yes, Restart the Computer Now
NoRadio=&No, I Will Restart the Computer Later

[Tasks]
Name: "startup"; Description: "Start with Windows"; GroupDescription: "Options:"
Name: "desktopicon"; Description: "Create a Desktop Shortcut"; GroupDescription: "Options:"; Flags: unchecked
; src/service: needs an administrator, so Windows asks. Declined, the app is there without it.
Name: "service"; Description: "Windowsill Background Service (keeps this PC in Home Assistant while nobody is signed in; Windows asks for your approval)"; GroupDescription: "Options:"

#ifndef UninstallerOnly
[Files]
Source: "{#SrcDir}\WindowsillService.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SrcDir}\WindowsillService.exe.minisig"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SrcDir}\Windowsill.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SrcDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SrcDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[InstallDelete]
; (up to 1.0.2: now in LICENSE)
Type: files; Name: "{app}\THIRD-PARTY.md"
Type: files; Name: "{app}\mdi-license.txt"

[Icons]
Name: "{userprograms}\Windowsill"; Filename: "{app}\Windowsill.exe"; Comment: "Rooms from Home Assistant"
Name: "{userdesktop}\Windowsill"; Filename: "{app}\Windowsill.exe"; Tasks: desktopicon

[Registry]
; Same value the app writes from Settings > This PC > Start with Windows.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Windowsill"; ValueData: """{app}\Windowsill.exe"" --autostart"; Tasks: startup; Flags: uninsdeletevalue

#endif

[Registry]
; What the app registers for its Windows notifications (src/app/toast.rs) goes with it.
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\Windowsill.App"; Flags: dontcreatekey uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\CLSID\{{7C0E6F0B-53A4-4D0E-9A5E-2F6B1A7D94C3}"; Flags: dontcreatekey uninsdeletekey

#ifndef UninstallerOnly
[Run]
Filename: "{app}\Windowsill.exe"; Description: "Start Windowsill Now"; Flags: nowait postinstall skipifsilent
#endif

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/IM Windowsill.exe /F"; Flags: runhidden; RunOnceId: "StopWindowsill"

[UninstallDelete]
Type: filesandordirs; Name: "{app}\*.old"
Type: files; Name: "{app}\THIRD-PARTY.md"
Type: files; Name: "{app}\mdi-license.txt"
; (an update may have brought these, and then they are in no list of the installer's)
Type: files; Name: "{app}\WindowsillService.exe"
Type: files; Name: "{app}\WindowsillService.exe.minisig"
Type: files; Name: "{app}\uninstaller.bin"
Type: filesandordirs; Name: "{localappdata}\Windowsill\update"
Type: dirifempty; Name: "{app}"

[UninstallDelete]
; the icon the shortcuts showed (src/app/shortcuts.rs)
Type: filesandordirs; Name: "{localappdata}\Windowsill\icons"
Type: filesandordirs; Name: "{localappdata}\Windowsill\notification-pictures"

[Code]
#ifndef UninstallerOnly
procedure TurnOnService;
var
  Code: Integer;
begin
  // (this user was asked: the app does not have to tell of it)
  ForceDirectories(ExpandConstant('{localappdata}\Windowsill'));
  SaveStringToFile(ExpandConstant('{localappdata}\Windowsill\service-told'), '', False);
  if not WizardIsTaskSelected('service') then
    exit;
  if not Exec(ExpandConstant('{app}\WindowsillService.exe'), 'turn-on --window ' + IntToStr(WizardForm.Handle), '', SW_SHOWNORMAL, ewWaitUntilTerminated, Code) then
    Code := 1;
  // (1223: declined)
  if (Code <> 0) and (Code <> 1223) then
    MsgBox('The Windowsill Background Service could not be installed. Windowsill works without it. You can try again in its Settings, under This PC.', mbInformation, MB_OK);
end;

#endif
procedure TurnOffService;
var
  Code: Integer;
  Exe: String;
begin
  // (where it says it is: one that was not updated has the name of its version)
  if not RegQueryStringValue(HKLM64, 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\WindowsillService', 'DisplayIcon', Exe) or not FileExists(Exe) then
    exit;
  // (it leaves the one of another account alone. Started in its own folder, as is usual, it could not remove that)
  if not Exec(Exe, 'turn-off', ExpandConstant('{sys}'), SW_SHOWNORMAL, ewWaitUntilTerminated, Code) then
    Code := 1;
  if Code <> 0 then
    MsgBox('The Windowsill Background Service is still there. You can remove it in Windows'' settings, under Installed apps.', mbInformation, MB_OK);
end;

#ifndef UninstallerOnly
procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and not WizardSilent then
    TurnOnService;
  // Unticking "start with Windows" on a re-install removes an older entry too.
  if (CurStep = ssPostInstall) and not WizardIsTaskSelected('startup') then
    RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Windowsill');
end;

#endif
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usUninstall) and not UninstallSilent then
    TurnOffService;
  if CurUninstallStep = usPostUninstall then
  begin
    RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Windowsill');
    if not UninstallSilent then
      if MsgBox('Keep your Windowsill settings (the connection to Home Assistant, your popup)?' + #13#10 + #13#10 +
                'Choose Yes if you might install Windowsill again.', mbConfirmation, MB_YESNO) = IDNO then
      begin
        DelTree(ExpandConstant('{userappdata}\Windowsill'), True, True, True);
        DelTree(ExpandConstant('{localappdata}\Windowsill'), True, True, True);
      end;
  end;
end;
