; Wallpaper AI - Inno Setup installer script
; Build with: "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" installer\WallpaperAI.iss
; Expects staged files in ..\dist\WallpaperAI (created by scripts\build.ps1).

#define MyAppName "Wallpaper AI"
#define MyAppVersion "2.12.0"
#define MyAppPublisher "Wallpaper AI"
#define MyAppExeName "WallpaperAI.exe"
#define MyServiceName "WallpaperAIService"
#define MyServiceDisplay "Wallpaper AI Background Service"

[Setup]
AppId={{8E9C3B2A-5D1F-4B8E-9A42-7C0E5F1D6B77}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\WallpaperAI
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
DisableDirPage=no
DisableWelcomePage=no
DisableStartupPrompt=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
OutputDir=..\dist
OutputBaseFilename=WallpaperAI-Setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\assets\wallpaperai.ico
SetupLogging=yes
UninstallDisplayName={#MyAppName}
UninstallDisplayIcon={app}\{#MyAppExeName}
VersionInfoVersion=2.12.0.0
VersionInfoDescription=Wallpaper AI Setup
VersionInfoProductName=Wallpaper AI
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional icons:"; Flags: unchecked

[Files]
; Rust binaries
Source: "..\dist\WallpaperAI\WallpaperAI.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\WallpaperAI\WallpaperAIService.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\WallpaperAI\WallpaperAIUserAgent.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\WallpaperAI\WallpaperAIInferenceWorker.exe"; DestDir: "{app}"; Flags: ignoreversion
; Command-line client (optional tooling).
Source: "..\dist\WallpaperAI\tools\wai-cli.exe"; DestDir: "{app}\tools"; Flags: ignoreversion skipifsourcedoesntexist
; Inference engines (stable-diffusion.cpp builds). CPU always; CUDA/Vulkan only if built.
Source: "..\dist\WallpaperAI\engines\cpu\*"; DestDir: "{app}\engines\cpu"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\dist\WallpaperAI\engines\cuda\*"; DestDir: "{app}\engines\cuda"; Flags: ignoreversion recursesubdirs createallsubdirs skipifsourcedoesntexist
Source: "..\dist\WallpaperAI\engines\vulkan\*"; DestDir: "{app}\engines\vulkan"; Flags: ignoreversion recursesubdirs createallsubdirs skipifsourcedoesntexist
; Documentation
Source: "..\dist\WallpaperAI\README.md"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "..\dist\WallpaperAI\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
; Microsoft Edge WebView2 Evergreen bootstrapper (staged by scripts\build.ps1).
; Only run when the runtime is missing; the runtime itself is never uninstalled.
Source: "..\dist\WallpaperAI\redist\MicrosoftEdgeWebView2Setup.exe"; DestDir: "{app}\redist"; Flags: ignoreversion skipifsourcedoesntexist

[Dirs]
; Shared application data (settings, history DB, schedules, models, LoRAs, logs, temp).
Name: "{commonappdata}\WallpaperAI"; Flags: uninsneveruninstall
Name: "{commonappdata}\WallpaperAI\models"; Flags: uninsneveruninstall
Name: "{commonappdata}\WallpaperAI\loras"; Flags: uninsneveruninstall
Name: "{commonappdata}\WallpaperAI\logs"; Flags: uninsneveruninstall
Name: "{commonappdata}\WallpaperAI\tmp"; Flags: uninsneveruninstall
; Default generated-image folder (C:\Users\<user>\Pictures\Wallpaper AI).
Name: "{%USERPROFILE}\Pictures\Wallpaper AI"; Flags: uninsneveruninstall

[Icons]
; The Start Menu shortcut carries System.AppUserModel.ID; Windows requires
; such a shortcut for native toast notifications from an unpackaged desktop app.
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; AppUserModelID: "WallpaperAI.Desktop"
Name: "{group}\Uninstall {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Registry]
; Windows Event Log source for the backend. EventLogMessages.dll is the .NET
; Framework generic message table: each event's message is its inserted string,
; so the service can log arbitrary tracing lines with ReportEventW. The key is
; removed on uninstall.
Root: HKLM; Subkey: "SYSTEM\CurrentControlSet\Services\EventLog\Application\{#MyServiceName}"; ValueType: expandsz; ValueName: "EventMessageFile"; ValueData: "%SystemRoot%\Microsoft.NET\Framework64\v4.0.30319\EventLogMessages.dll"; Flags: uninsdeletekey
Root: HKLM; Subkey: "SYSTEM\CurrentControlSet\Services\EventLog\Application\{#MyServiceName}"; ValueType: dword; ValueName: "TypesSupported"; ValueData: "7"
; Desktop clients start at every interactive logon for every user (including
; accounts created after installation): the tray agent and the hidden GUI.
Root: HKLM; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "WallpaperAIUserAgent"; ValueData: """{app}\WallpaperAIUserAgent.exe"""; Flags: uninsdeletevalue
Root: HKLM; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "WallpaperAI"; ValueData: """{app}\WallpaperAI.exe"" --autostart"; Flags: uninsdeletevalue
; Native Windows toast notifications: application identity and the protocol
; activation handler used by the toast body and its Cancel action. The agent
; also self-registers per-user copies in HKCU at startup / --register-toast.
Root: HKLM; Subkey: "Software\Classes\AppUserModelId\WallpaperAI.Desktop"; ValueType: string; ValueName: "DisplayName"; ValueData: "Wallpaper AI"; Flags: uninsdeletekey
Root: HKLM; Subkey: "Software\Classes\AppUserModelId\WallpaperAI.Desktop"; ValueType: string; ValueName: "IconUri"; ValueData: "{app}\WallpaperAI.exe"
Root: HKLM; Subkey: "Software\Classes\AppUserModelId\WallpaperAI.Desktop"; ValueType: dword; ValueName: "ShowInSettings"; ValueData: "1"
Root: HKLM; Subkey: "Software\Classes\wallpaperai"; ValueType: string; ValueName: ""; ValueData: "URL:Wallpaper AI"; Flags: uninsdeletekey
Root: HKLM; Subkey: "Software\Classes\wallpaperai"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKLM; Subkey: "Software\Classes\wallpaperai\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\WallpaperAIUserAgent.exe"" --toast-action ""%1"""

[Run]
; Create/stamp the per-user notification identity for the installing user and
; make sure the Start Menu shortcut carries the AppUserModelID.
Filename: "{app}\WallpaperAIUserAgent.exe"; Parameters: "--register-toast ""{group}\{#MyAppName}.lnk"""; Flags: runhidden waituntilterminated
Filename: "{app}\{#MyAppExeName}"; Description: "Launch Wallpaper AI"; Flags: nowait postinstall skipifsilent
; In-app updates run Setup with /SILENT and /WAIUPDATE=1: the wizard is skipped
; (the progress window stays visible) and the app is started again afterwards.
Filename: "{app}\{#MyAppExeName}"; Flags: nowait runasoriginaluser skipifnotsilent; Check: IsUpdateInstall

[Code]
const
  // Well-known client GUID of the Microsoft Edge WebView2 Runtime.
  WebView2ClientGuid = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';

function RunSc(const Params: String): Integer;
var
  ResultCode: Integer;
begin
  Exec(ExpandConstant('{sys}\sc.exe'), Params, '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Result := ResultCode;
end;

procedure RunQuiet(const FileName, Params: String);
var
  ResultCode: Integer;
begin
  Exec(FileName, Params, '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

procedure InstallService;
var
  I: Integer;
  Rc: Integer;
  BinPath: String;
begin
  // Remove a stale registration from an earlier install so binPath is refreshed.
  // A service with an active worker can take a moment to stop; retry delete
  // until it is removed (0) or was not installed (1060), then retry create
  // while a deleted service is still marked for deletion (1073).
  RunSc('stop {#MyServiceName}');
  for I := 1 to 30 do
  begin
    Rc := RunSc('delete {#MyServiceName}');
    if (Rc = 0) or (Rc = 1060) then
      Break;
    Sleep(500);
  end;
  Sleep(300);

  BinPath := AddQuotes(ExpandConstant('{app}\WallpaperAIService.exe'));
  Rc := 1073;
  for I := 1 to 20 do
  begin
    Rc := RunSc('create {#MyServiceName} binPath= ' + BinPath +
                ' start= delayed-auto DisplayName= ' + AddQuotes('{#MyServiceDisplay}') +
                ' obj= LocalSystem');
    if Rc = 0 then
      Break;
    Sleep(500);
  end;
  if Rc <> 0 then
  begin
    MsgBox('The background service could not be registered (sc.exe exit code ' + IntToStr(Rc) + ').' + #13#10 +
           'You can register it later by running scripts\install-service.ps1 as administrator.', mbError, MB_OK);
    Exit;
  end;
  RunSc('description {#MyServiceName} "Local AI wallpaper generation background service: job queue, scheduler, inference worker."');
  // Automatic recovery: restart after 5s, 15s and 60s. Reset counters after a day.
  RunSc('failure {#MyServiceName} reset= 86400 actions= restart/5000/restart/15000/restart/60000');
  RunSc('failureflag {#MyServiceName} 1');
  RunSc('start {#MyServiceName}');
end;

procedure RemoveService;
var
  I: Integer;
  Rc: Integer;
begin
  RunSc('stop {#MyServiceName}');
  // Deleting a service that is still stopping can fail; retry for a while.
  // Exit code 1060 means the service is not installed (nothing to delete).
  for I := 1 to 30 do
  begin
    Rc := RunSc('delete {#MyServiceName}');
    if (Rc = 0) or (Rc = 1060) then
      Break;
    Sleep(500);
  end;
  // Stop the per-user agent (and any GUI still running from Program Files).
  RunQuiet(ExpandConstant('{sys}\taskkill.exe'), '/F /IM WallpaperAIUserAgent.exe');
  RunQuiet(ExpandConstant('{sys}\taskkill.exe'), '/F /IM WallpaperAI.exe');
end;

procedure SetPermissions;
begin
  // Shared application data directory: members of the local Users group may
  // modify it so the service (LocalSystem) and per-user tools can both read
  // and write settings, models, LoRAs, schedules and logs.
  // SID *S-1-5-32-545 is BUILTIN\Users (locale independent). Generated images
  // stay in each user's own Pictures folder and keep that profile's ACL.
  RunQuiet(ExpandConstant('{sys}\icacls.exe'),
           '"' + ExpandConstant('{commonappdata}\WallpaperAI') + '" /grant *S-1-5-32-545:(OI)(CI)M /T /C');
end;

// True when the WebView2 Runtime is registered under the given root/view.
function WebView2InstalledAt(RootKey: Integer; const ClientsSubKey: String): Boolean;
var
  Pv: String;
begin
  Result := False;
  if RegQueryStringValue(RootKey, ClientsSubKey + '\' + WebView2ClientGuid, 'pv', Pv) then
    Result := (Pv <> '') and (Pv <> '0.0.0.0');
end;

// The runtime can be installed per-machine (64-bit or 32-bit registry view) or
// per-user. Windows 11 ships it preinstalled; on Windows 10 it is often already
// present through Microsoft Edge or other apps.
function IsWebView2Installed: Boolean;
begin
  Result :=
    WebView2InstalledAt(HKCU, 'Software\Microsoft\EdgeUpdate\Clients') or
    WebView2InstalledAt(HKLM32, 'Software\Microsoft\EdgeUpdate\Clients') or
    WebView2InstalledAt(HKLM64, 'Software\Microsoft\EdgeUpdate\Clients');
end;

// Makes sure the WebView2 Runtime is available, running the bundled Evergreen
// bootstrapper (silent, machine-wide because Setup is elevated) when it is not.
function EnsureWebView2: Boolean;
var
  Installer: String;
  ResultCode: Integer;
begin
  Result := IsWebView2Installed;
  if Result then
    Exit;
  Installer := ExpandConstant('{app}\redist\MicrosoftEdgeWebView2Setup.exe');
  if not FileExists(Installer) then
  begin
    Log('WebView2 Runtime is missing and no bundled bootstrapper was found at ' + Installer);
    Exit;
  end;
  Log('WebView2 Runtime is missing; running ' + Installer);
  if Exec(Installer, '/silent /install', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
    Log('WebView2 bootstrapper finished with exit code ' + IntToStr(ResultCode) + '.')
  else
    Log('WebView2 bootstrapper could not be started (error code ' + IntToStr(ResultCode) + ').');
  Result := IsWebView2Installed;
end;

function IsUpdateInstall: Boolean;
begin
  Result := ExpandConstant('{param:WAIUPDATE|0}') = '1';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssInstall then
  begin
    // The tray agent and the GUI usually have no visible window, so Restart
    // Manager does not close them. Stop the service and hidden clients before
    // files are copied so upgrades do not hit locked executables.
    if RunSc('query {#MyServiceName}') = 0 then
    begin
      RunSc('stop {#MyServiceName}');
      Sleep(1500);
    end;
    RunQuiet(ExpandConstant('{sys}\taskkill.exe'), '/F /IM WallpaperAIUserAgent.exe');
    RunQuiet(ExpandConstant('{sys}\taskkill.exe'), '/F /IM WallpaperAI.exe');
  end;
  if CurStep = ssPostInstall then
  begin
    // WallpaperAI.exe is a Tauri 2 application and needs the Microsoft Edge
    // WebView2 Runtime. Install it via the staged Evergreen bootstrapper if it
    // is missing; never uninstall it (other applications may rely on it).
    if not EnsureWebView2 then
    begin
      MsgBox('Wallpaper AI needs the Microsoft Edge WebView2 Runtime to open its window.' + #13#10 +
             'Setup could not install it automatically: the bundled bootstrapper is missing or there is no Internet access.' + #13#10 +
             'Install the Evergreen WebView2 Runtime from Microsoft and run WallpaperAI-Setup.exe again.',
             mbCriticalError, MB_OK);
      Abort;
    end;
    SetPermissions;
    InstallService;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    RemoveService;
end;
