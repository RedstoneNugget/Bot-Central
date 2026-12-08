; Inno Setup script for Bot Central. Built by the GitHub release workflow.
#define AppName "Bot Central"
#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif

[Setup]
AppId={{7C3E5B1A-4D2F-4E8B-9A61-B07C3E5B1A4D}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=redstone_nugget
DefaultDirName={localappdata}\Programs\Bot Central
DefaultGroupName={#AppName}
; per-user install: the app stores its settings next to the exe, so it must be writable
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=Bot-Central-Setup
SetupIconFile=..\assets\icons\app.ico
UninstallDisplayIcon={app}\bot-central.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
DisableProgramGroupPage=yes

[Files]
Source: "..\target\release\bot-central.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD-PARTY.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\bot-central.exe"
Name: "{group}\{#AppName} (no window)"; Filename: "{app}\bot-central.exe"; Parameters: "--headless"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{userdesktop}\{#AppName}"; Filename: "{app}\bot-central.exe"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"

[Run]
Filename: "{app}\bot-central.exe"; Description: "Start {#AppName}"; Flags: nowait postinstall skipifsilent

[Code]
// On uninstall, ask whether the saved sign-ins, bots and servers should be removed too.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    if MsgBox('Also delete your saved sign-ins, bots and servers?', mbConfirmation, MB_YESNO) = IDYES then
    begin
      DeleteFile(ExpandConstant('{app}\accounts.json'));
      DeleteFile(ExpandConstant('{app}\bots.json'));
      DeleteFile(ExpandConstant('{app}\servers.json'));
      RemoveDir(ExpandConstant('{app}'));
    end;
  end;
end;
