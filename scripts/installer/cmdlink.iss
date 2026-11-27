#define MyAppName "CmdLink"
#define MyAppVersion "2.2.4"
#define MyAppPublisher "Azima28"
#define MyAppURL "https://github.com/Azima28/cmdlink"
#define MyAppExeName "cmdlink.exe"

[Setup]
AppId={{B9D7F3C2-841E-4A93-9C4D-7F6E5D4C3B2A}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} Host {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
VersionInfoVersion={#MyAppVersion}.0
VersionInfoProductVersion={#MyAppVersion}
VersionInfoCompany={#MyAppPublisher}
VersionInfoCopyright=Copyright (C) 2026 Azima28 (MIT License)
VersionInfoProductName={#MyAppName}
VersionInfoDescription={#MyAppName} Host Installer
LicenseFile=..\..\LICENSE
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
OutputDir=..\..\dist
OutputBaseFilename=CmdLink-Setup-{#MyAppVersion}
SetupIconFile=cmdlink.ico
UninstallDisplayIcon={app}\cmdlink.ico
UninstallDisplayName={#MyAppName} Host {#MyAppVersion}
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a Desktop shortcut"; GroupDescription: "{cm:AdditionalIcons}"
Name: "boottask"; Description: "Start CmdLink automatically with Windows (Boot Service, Session 1)"; GroupDescription: "System Integration:"
Name: "firewall"; Description: "Allow CmdLink in Windows Firewall (TCP 9876, UDP 9877)"; GroupDescription: "System Integration:"
Name: "sudovda"; Description: "Install Phone Virtual Display driver (SudoVDA) for Auto-Size"; GroupDescription: "System Integration:"; Check: not IsSudoVdaPresent

[Files]
Source: "..\..\host-rust\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "cmdlink.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\cmdlink.ico"
Name: "{group}\Uninstall {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\cmdlink.ico"; Tasks: desktopicon

[Registry]
Root: HKLM; Subkey: "SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System"; ValueType: dword; ValueName: "SoftwareSASGeneration"; ValueData: "1"; Tasks: boottask; Flags: createvalueifdoesntexist

[Run]
Filename: "{app}\{#MyAppExeName}"; Parameters: "--elevated-op install-vdd --config-dir ""{commonappdata}\CmdLink"""; StatusMsg: "Installing Phone Virtual Display driver (SudoVDA)..."; Tasks: sudovda; Check: not IsSudoVdaPresent; Flags: runhidden waituntilterminated
Filename: "{app}\{#MyAppExeName}"; Description: "Open CmdLink Control Center"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\schtasks.exe"; Parameters: "/End /TN ""CmdLinkHostBoot"""; Flags: runhidden; RunOnceId: "EndBootTask"
Filename: "{sys}\schtasks.exe"; Parameters: "/Delete /TN ""CmdLinkHostBoot"" /F"; Flags: runhidden; RunOnceId: "DelBootTask"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""CmdLink Host TCP 9876"""; Flags: runhidden; RunOnceId: "DelFwTcp"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""CmdLink Discovery UDP 9877"""; Flags: runhidden; RunOnceId: "DelFwUdp"

[Code]
var
  SudoVdaChecked: Boolean;
  SudoVdaCached: Boolean;

function RunHidden(const FileName, Params: String): Integer;
var
  RC: Integer;
begin
  RC := -1;
  Exec(FileName, Params, '', SW_HIDE, ewWaitUntilTerminated, RC);
  Result := RC;
end;

procedure StopRunningCmdLink();
var
  SysDir: String;
begin
  SysDir := ExpandConstant('{sys}');
  RunHidden(SysDir + '\sc.exe', 'stop CmdLinkHost');
  RunHidden(SysDir + '\schtasks.exe', '/End /TN "CmdLinkHostBoot"');
  RunHidden(SysDir + '\taskkill.exe', '/F /IM {#MyAppExeName}');
  Sleep(800);
end;

function IsSudoVdaPresent(): Boolean;
var
  I: Integer;
  Subkeys: TArrayOfString;
  SubKey, HwId, DriverId: String;
begin
  if SudoVdaChecked then begin
    Result := SudoVdaCached;
    Exit;
  end;
  SudoVdaCached := False;
  if RegGetSubkeyNames(HKEY_LOCAL_MACHINE, 'SYSTEM\CurrentControlSet\Enum\ROOT\DISPLAY', Subkeys) then begin
    for I := 0 to GetArrayLength(Subkeys) - 1 do begin
      SubKey := 'SYSTEM\CurrentControlSet\Enum\ROOT\DISPLAY\' + Subkeys[I];
      if RegQueryMultiStringValue(HKEY_LOCAL_MACHINE, SubKey, 'HardwareID', HwId) then begin
        if Pos('root\sudomaker\sudovda', Lowercase(HwId)) > 0 then begin
          if RegQueryStringValue(HKEY_LOCAL_MACHINE, SubKey, 'Driver', DriverId) and (Trim(DriverId) <> '') then begin
            SudoVdaCached := True;
            Break;
          end;
        end;
      end;
    end;
  end;
  SudoVdaChecked := True;
  Result := SudoVdaCached;
end;

function IsSystemProfilePath(const P: String): Boolean;
var
  S: String;
begin
  S := Lowercase(P);
  StringChangeEx(S, '/', '\', True);
  while (Length(S) > 3) and (Copy(S, Length(S), 1) = '\') do
    S := Copy(S, 1, Length(S) - 1);
  if S = '' then begin
    Result := True;
    Exit;
  end;
  S := S + '\';
  Result := (Pos('\windows\system32\config\', S) > 0) or
            (Pos('\windows\syswow64\config\', S) > 0) or
            (Pos('\systemprofile\', S) > 0) or
            (Pos('\localservice\', S) > 0) or
            (Pos('\networkservice\', S) > 0);
end;

function ResolveUserHome(): String;
var
  Home: String;
begin
  Home := Trim(GetEnv('USERPROFILE'));
  while (Length(Home) > 3) and ((Copy(Home, Length(Home), 1) = '\') or (Copy(Home, Length(Home), 1) = '/')) do
    Home := Copy(Home, 1, Length(Home) - 1);
  if (Length(Home) <= 3) or IsSystemProfilePath(Home) or (not DirExists(Home)) then
    Result := ''
  else
    Result := Home;
end;

function XmlEscape(const S: String): String;
begin
  Result := S;
  StringChangeEx(Result, '&', '&amp;', True);
  StringChangeEx(Result, '<', '&lt;', True);
  StringChangeEx(Result, '>', '&gt;', True);
  StringChangeEx(Result, '"', '&quot;', True);
  StringChangeEx(Result, '''', '&apos;', True);
end;

function WinWriteBom(hFile: Integer; var lpBuffer: Word; nNumberOfBytesToWrite: Cardinal; var lpNumberOfBytesWritten: Cardinal; lpOverlapped: Cardinal): Bool;
external 'WriteFile@kernel32.dll stdcall';

function WinWriteWide(hFile: Integer; lpBuffer: String; nNumberOfBytesToWrite: Cardinal; var lpNumberOfBytesWritten: Cardinal; lpOverlapped: Cardinal): Bool;
external 'WriteFile@kernel32.dll stdcall';

function SaveUtf16LeBomFile(const FileName, Content: String): Boolean;
var
  Stream: TFileStream;
  Bom: Word;
  BytesTotal, BytesWritten: Cardinal;
begin
  Result := False;
  Bom := $FEFF;
  BytesTotal := Length(Content) * 2;
  try
    Stream := TFileStream.Create(FileName, fmCreate);
  except
    Exit;
  end;
  try
    BytesWritten := 0;
    if not WinWriteBom(Stream.Handle, Bom, 2, BytesWritten, 0) then
      Exit;
    if BytesWritten <> 2 then
      Exit;
    if BytesTotal > 0 then begin
      BytesWritten := 0;
      if not WinWriteWide(Stream.Handle, Content, BytesTotal, BytesWritten, 0) then
        Exit;
      if BytesWritten <> BytesTotal then
        Exit;
    end;
    Result := True;
  finally
    Stream.Free;
  end;
end;

procedure InstallBootTaskXml();
var
  ExePath, UserHome, ConfigDir, TaskArgs, WorkDir, Xml, XmlPath, SysDir: String;
  RC: Integer;
begin
  ExePath := ExpandConstant('{app}\{#MyAppExeName}');
  SysDir := ExpandConstant('{sys}');
  UserHome := ResolveUserHome();
  if UserHome <> '' then begin
    ConfigDir := UserHome + '\.cmdlink';
    TaskArgs := '--tray --config-dir "' + XmlEscape(ConfigDir) + '" --user-home "' + XmlEscape(UserHome) + '"';
    WorkDir := UserHome;
  end else begin
    ConfigDir := ExpandConstant('{commonappdata}\CmdLink');
    TaskArgs := '--tray --config-dir "' + XmlEscape(ConfigDir) + '"';
    WorkDir := 'C:\';
  end;

  Xml :=
    '<?xml version="1.0" encoding="UTF-16"?>' + #13#10 +
    '<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">' + #13#10 +
    '  <RegistrationInfo><Description>CmdLink Host System Boot Service</Description></RegistrationInfo>' + #13#10 +
    '  <Triggers><BootTrigger><Enabled>true</Enabled></BootTrigger><LogonTrigger><Enabled>true</Enabled></LogonTrigger></Triggers>' + #13#10 +
    '  <Principals><Principal id="Author"><UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel></Principal></Principals>' + #13#10 +
    '  <Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>' +
    '<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><AllowHardTerminate>true</AllowHardTerminate><StartWhenAvailable>true</StartWhenAvailable>' +
    '<RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable><IdleSettings><StopOnIdleEnd>false</StopOnIdleEnd><RestartOnIdle>false</RestartOnIdle></IdleSettings>' +
    '<AllowStartOnDemand>true</AllowStartOnDemand><Enabled>true</Enabled><Hidden>false</Hidden><RunOnlyIfIdle>false</RunOnlyIfIdle><WakeToRun>false</WakeToRun>' +
    '<ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>7</Priority></Settings>' + #13#10 +
    '  <Actions Context="Author"><Exec><Command>' + XmlEscape(ExePath) + '</Command><Arguments>' + TaskArgs + '</Arguments><WorkingDirectory>' + XmlEscape(WorkDir) + '</WorkingDirectory></Exec></Actions>' + #13#10 +
    '</Task>' + #13#10;

  XmlPath := ExpandConstant('{tmp}\cmdlink_boot_task.xml');
  if SaveUtf16LeBomFile(XmlPath, Xml) then begin
    RC := RunHidden(SysDir + '\schtasks.exe', '/Create /TN "CmdLinkHostBoot" /XML "' + XmlPath + '" /F');
    Log('schtasks /Create CmdLinkHostBoot exited with ' + IntToStr(RC));
    DeleteFile(XmlPath);
    if RC = 0 then begin
      RunHidden(SysDir + '\schtasks.exe', '/Run /TN "CmdLinkHostBoot"');
    end;
  end else begin
    Log('Failed to write CmdLinkHostBoot XML to ' + XmlPath);
  end;

  RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'CmdLinkHost');
end;

procedure ConfigureFirewallRules();
var
  NetshExe: String;
begin
  NetshExe := ExpandConstant('{sys}\netsh.exe');
  RunHidden(NetshExe, 'advfirewall firewall delete rule name="CmdLink Host TCP 9876"');
  RunHidden(NetshExe, 'advfirewall firewall delete rule name="CmdLink Discovery UDP 9877"');
  RunHidden(NetshExe, 'advfirewall firewall add rule name="CmdLink Host TCP 9876" dir=in action=allow protocol=TCP localport=9876 profile=any');
  RunHidden(NetshExe, 'advfirewall firewall add rule name="CmdLink Discovery UDP 9877" dir=in action=allow protocol=UDP localport=9877 profile=any');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopRunningCmdLink();
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then begin
    if WizardIsTaskSelected('firewall') then
      ConfigureFirewallRules();
    if WizardIsTaskSelected('boottask') then
      InstallBootTaskXml();
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then begin
    StopRunningCmdLink();
  end else if CurUninstallStep = usPostUninstall then begin
    RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'CmdLinkHost');
  end;
end;
