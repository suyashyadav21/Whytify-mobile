; Whytify installer (Inno Setup 6). Per-user install, no administrator rights needed.
;
; Build locally (after `cargo build --release` and staging the files):
;   ISCC.exe /DAppVersion=0.3.0 /DStageDir=C:\path\to\stage\Whytify /DOutDir=C:\path\to\dist installer\whytify.iss
; StageDir must contain whytify.exe, README.md, LICENSE, NOTICE.md, THIRD_PARTY_NOTICES.md, and licenses\.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef StageDir
  #define StageDir "..\target\release"
#endif
#ifndef OutDir
  #define OutDir "..\dist"
#endif

#define AppName "Whytify"
#define AppExe "whytify.exe"
#define AppPublisher "Suyash Yadav"
#define AppURL "https://github.com/suyashyadav21/Whytify"
#define WebView2Link "https://go.microsoft.com/fwlink/p/?LinkId=2124703"

[Setup]
; Unique id of this application. Never change it between releases (it links upgrades to uninstall).
AppId={{25C171D0-D84F-4F14-8E6F-3B0A94AC21AD}
AppName={#AppName}
AppVersion={#AppVersion}
VersionInfoVersion={#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}/issues
AppUpdatesURL={#AppURL}/releases
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutDir}
OutputBaseFilename=Whytify-{#AppVersion}-windows-x64-setup
SetupIconFile=..\assets\branding\whytify.ico
UninstallDisplayIcon={app}\{#AppExe}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
LicenseFile=..\LICENSE
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "turkish"; MessagesFile: "compiler:Languages\Turkish.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#StageDir}\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\NOTICE.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
; whytify:// links: starts the app with the link.
Root: HKA; Subkey: "Software\Classes\whytify"; ValueType: string; ValueName: ""; ValueData: "URL:Whytify"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\whytify"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\whytify\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"",0"
Root: HKA; Subkey: "Software\Classes\whytify\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Only what the app or WebView2 may create next to the executable: never "{app}" itself recursively, because
; the user may have picked an existing folder holding other files. User data lives in %APPDATA%\Whytify and is
; handled (with a question) in the [Code] section below.
Type: filesandordirs; Name: "{app}\whytify.exe.WebView2"
Type: files; Name: "{app}\*.log"
Type: dirifempty; Name: "{app}"

[Code]
const
  WebView2ClientKey = 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
  WebView2ClientKeyWow = 'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';

function WebView2Version(): String;
var
  v: String;
begin
  v := '';
  if not RegQueryStringValue(HKLM, WebView2ClientKeyWow, 'pv', v) then
    if not RegQueryStringValue(HKCU, WebView2ClientKey, 'pv', v) then
      if not RegQueryStringValue(HKLM, WebView2ClientKey, 'pv', v) then
        v := '';
  Result := v;
end;

function IsWebView2Installed(): Boolean;
var
  v: String;
begin
  v := WebView2Version();
  Result := (v <> '') and (v <> '0.0.0.0');
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  ErrorCode: Integer;
begin
  if (CurStep = ssPostInstall) and (not IsWebView2Installed()) then
  begin
    if MsgBox('Whytify needs the Microsoft Edge WebView2 Runtime, which was not found on this PC.' + #13#10 +
              'It is included with current versions of Windows 10 and 11, but yours seems to lack it.' + #13#10#13#10 +
              'Open the Microsoft download page for the small installer now?',
              mbConfirmation, MB_YESNO) = IDYES then
      ShellExec('open', '{#WebView2Link}', '', '', SW_SHOWNORMAL, ewNoWait, ErrorCode);
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: String;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    DataDir := ExpandConstant('{userappdata}\Whytify');
    if DirExists(DataDir) then
    begin
      { Default answer is "No": keep the user's library and settings. Unattended uninstalls always keep them. }
      if (not UninstallSilent) and
         (MsgBox('Do you also want to delete your Whytify data (library, playlists, settings, cache)?' + #13#10 +
                 DataDir + #13#10#13#10 +
                 'Choose No to keep it, for example to reinstall later.',
                 mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
        DelTree(DataDir, True, True, True);
    end;
  end;
end;
