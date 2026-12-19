; Hearth installer (Inno Setup 6).
; Build:  cargo build --release   then   ISCC installer\hearth.iss

#define AppName "Hearth"
#define AppVersion "1.3.0"
#define AppExe "hearth.exe"

[Setup]
AppId={{7B1E4C52-3A9D-4F68-8E21-5D0C9A6B3F14}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=Hearth
DefaultDirName={autopf}\{#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Windows 11 only.
MinVersion=10.0.22000
OutputDir=..\dist
OutputBaseFilename=Hearth-Setup-{#AppVersion}
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupLogging=yes
; We stop the running session ourselves (it must show the taskbar on the way out).
CloseApplications=no

[Tasks]
Name: "startgamemode"; Description: "Start in &Game Mode at login (Steam Deck UI)"; GroupDescription: "Startup:"
Name: "quietsignin"; Description: "&Quieter sign-in: no 'Welcome' text and a plain background (with auto sign-in)"; GroupDescription: "Startup:"
Name: "earlystart"; Description: "Start &before the desktop appears (smoothest sign-in; adds Hearth to Windows' Userinit list)"; GroupDescription: "Startup:"

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\hearth-home.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion isreadme
Source: "Uninstall-Hearth.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\config\config.toml"; DestDir: "{app}"; DestName: "config.default.toml"; Flags: ignoreversion
; Machine config: never overwrite the user's edits on reinstall, keep it on uninstall
; unless "remove all settings and logs" is chosen.
Source: "..\config\config.toml"; DestDir: "{commonappdata}\{#AppName}"; Flags: onlyifdoesntexist uninsneveruninstall

[Icons]
Name: "{autoprograms}\{#AppName}\Game Mode"; Filename: "{app}\{#AppExe}"; Parameters: "--gamemode"; Comment: "Switch to Steam's Deck UI"
Name: "{autoprograms}\{#AppName}\Switch to Desktop"; Filename: "{app}\{#AppExe}"; Parameters: "--desktop"; Comment: "Switch to the Windows desktop"
Name: "{autoprograms}\{#AppName}\Restore taskbar (emergency)"; Filename: "{app}\{#AppExe}"; Parameters: "--restore"; Comment: "Show the taskbar and stop Hearth"
Name: "{autoprograms}\{#AppName}\Hearth README"; Filename: "{app}\README.md"
Name: "{autoprograms}\{#AppName}\Uninstall Hearth"; Filename: "{uninstallexe}"

[Run]
; HDR calibration: create its two colour profiles in Windows' colour folder and let users rewrite them.
Filename: "{app}\hearth-home.exe"; Parameters: "--hdr-profile-setup"; Flags: runhidden waituntilterminated

[UninstallDelete]
Type: files; Name: "{sys}\spool\drivers\color\Hearth HDR A.icm"
Type: files; Name: "{sys}\spool\drivers\color\Hearth HDR B.icm"
Type: dirifempty; Name: "{commonappdata}\{#AppName}"

[Code]
var
  RemoveAllData: Boolean;
  LegacyDir: String;

const
  LegacyUninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{336915C0-698E-4C61-8FAD-CB2BF13B79A6}_is1';

// Where a ConsoleMode (the old name) install lives, or ''.
function FindLegacyDir(): String;
var
  S: String;
begin
  Result := '';
  if RegQueryStringValue(HKLM64, LegacyUninstallKey, 'InstallLocation', S) and (S <> '') then
    Result := RemoveBackslashUnlessRoot(S)
  else
    Result := ExpandConstant('{autopf}\ConsoleMode');
  if not FileExists(Result + '\consolemode.exe') then
    Result := '';
end;

function SteamInstalled(): Boolean;
var
  S: String;
begin
  Result :=
    (RegQueryStringValue(HKCU, 'Software\Valve\Steam', 'SteamExe', S) and (S <> '')) or
    (RegQueryStringValue(HKLM32, 'SOFTWARE\Valve\Steam', 'InstallPath', S) and (S <> ''));
end;

function InitializeSetup(): Boolean;
var
  Code: Integer;
begin
  Result := True;
  if not SteamInstalled() and not WizardSilent() then
  begin
    if MsgBox('Steam was not found on this PC.' + #13#10#13#10 +
              'Hearth needs Steam for Game Mode. Until Steam is installed it simply starts on the desktop.' + #13#10#13#10 +
              'Open the official Steam download page now? (Setup will continue.)',
              mbConfirmation, MB_YESNO) = IDYES then
      ShellExec('open', 'https://store.steampowered.com/about/', '', '', SW_SHOWNORMAL, ewNoWait, Code);
  end;
end;

function ExeRun(const Params: String): Integer;
var
  Code: Integer;
begin
  if Exec(ExpandConstant('{app}\{#AppExe}'), Params, '', SW_HIDE, ewWaitUntilTerminated, Code) then
    Result := Code
  else
    Result := -1;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Result := '';
  // From ConsoleMode (the old name): stop its session cleanly; it is replaced after Hearth is in place.
  LegacyDir := FindLegacyDir();
  if LegacyDir <> '' then
  begin
    Exec(LegacyDir + '\consolemode.exe', '--stop-all', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Log('Old ConsoleMode found in ' + LegacyDir + '; stop-all exit ' + IntToStr(Code));
  end;
  // Upgrade: stop running sessions cleanly so the EXE can be replaced.
  if FileExists(ExpandConstant('{app}\{#AppExe}')) then
    ExeRun('--stop-all');

  // System Restore point. Never fail the install over it.
  WizardForm.PreparingLabel.Caption := 'Creating a System Restore point...';
  if not Exec('powershell.exe',
      '-NoProfile -ExecutionPolicy Bypass -Command "try { Checkpoint-Computer -Description ''Before Hearth'' -RestorePointType MODIFY_SETTINGS -ErrorAction Stop; exit 0 } catch { exit 1 }"',
      '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
  begin
    Log('Restore point could not be created (exit ' + IntToStr(Code) + ').');
    if not WizardSilent() then
      MsgBox('A System Restore point could not be created (System Restore may be off, or a point was already made in the last 24 hours).' + #13#10#13#10 +
             'Installation will continue. Every change Hearth makes is still backed up and reverted on uninstall.',
             mbInformation, MB_OK);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Params: String;
  Code: Integer;
begin
  if CurStep = ssPostInstall then
  begin
    // Move ConsoleMode's settings and startup entries over (Userinit is swapped in one write).
    Code := ExeRun('--migrate-legacy');
    Log('migrate-legacy exit code ' + IntToStr(Code));
    if (Code = 0) and (LegacyDir <> '') then
    begin
      // Only now is the old program folder, its Start menu group and its Apps entry removed.
      DelTree(LegacyDir, True, True, True);
      DelTree(ExpandConstant('{commonprograms}\ConsoleMode'), True, True, True);
      DelTree(ExpandConstant('{userprograms}\ConsoleMode'), True, True, True);
      RegDeleteKeyIncludingSubkeys(HKLM64, LegacyUninstallKey);
      Log('Old ConsoleMode removed from ' + LegacyDir);
    end
    else if LegacyDir <> '' then
      MsgBox('Hearth is installed, but the old ConsoleMode could not be fully moved over. It was left in place (' + LegacyDir + '); details are in ' + ExpandConstant('{commonappdata}\{#AppName}\setup.log'), mbError, MB_OK);
    if WizardIsTaskSelected('startgamemode') then
      Params := '--apply-settings --start-in gamemode'
    else
      Params := '--apply-settings --start-in desktop';
    if WizardIsTaskSelected('quietsignin') then
      Params := Params + ' --quiet-signin';
    if WizardIsTaskSelected('earlystart') then
      Params := Params + ' --early-start';
    Code := ExeRun(Params);
    Log('apply-settings exit code ' + IntToStr(Code));
    if (Code <> 0) and not WizardSilent() then
      MsgBox('Some settings could not be applied. Details are in:' + #13#10 +
             ExpandConstant('{commonappdata}\{#AppName}\setup.log'), mbError, MB_OK);
  end;
end;

function NeedRestart(): Boolean;
begin
  // Hardware-accelerated GPU scheduling only takes effect after a reboot.
  Result := True;
end;

// ---------- uninstall ----------

function InitializeUninstall(): Boolean;
begin
  Result := True;
  RemoveAllData := False;
  if not UninstallSilent() then
    RemoveAllData := MsgBox('Also remove all Hearth settings and logs?' + #13#10#13#10 +
                            'Choose No to keep them, so a reinstall picks up where you left off.',
                            mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Code: Integer;
begin
  if CurUninstallStep = usUninstall then
  begin
    // 1. Stop the session in every logged-in user session (shows taskbars).
    Code := ExeRun('--stop-all');
    Log('stop-all exit code ' + IntToStr(Code));
    // 2-4. Revert machine settings, then every user's settings.
    Code := ExeRun('--revert-settings');
    Log('revert-settings exit code ' + IntToStr(Code));
    if (Code <> 0) and not UninstallSilent() then
      MsgBox('Some settings could not be reverted. Details are in:' + #13#10 +
             ExpandConstant('{commonappdata}\{#AppName}\uninstall.log'), mbError, MB_OK);
    // 5. Optional: config, backups and logs.
    if RemoveAllData then
      ExeRun('--purge');
  end;
end;

function UninstallNeedRestart(): Boolean;
begin
  // 6. Hardware-accelerated GPU scheduling only reverts after a reboot.
  Result := True;
end;
