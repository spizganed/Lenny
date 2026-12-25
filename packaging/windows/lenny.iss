; Lenny for Windows 11 (Inno Setup 6). For all users: the camera of Windows
; only loads a DLL that its services can read.
; Compile on Windows:
;   iscc /DAppVersion=2.0.0 /DStageDir=<folder> /DOutDir=<folder> packaging\windows\lenny.iss
; Output: Lenny-<version>-windows-x64-setup.exe

#ifndef AppVersion
  #error Give the version with /DAppVersion=<version>
#endif
#ifndef StageDir
  #error Give the staged folder with /DStageDir=<folder>
#endif
#ifndef OutDir
  #define OutDir "."
#endif

; The version is in the name, because Windows keeps the old DLL open.
#define CameraDll "lenny_camera_win-" + AppVersion + ".dll"
; Where OBS looks for the plugins of all users.
#define ObsDir "{commonappdata}\obs-studio\plugins\lenny-obs\bin\64bit"

[Setup]
; Keep AppId the same across versions, so that upgrades replace in place.
AppId={{6A602E47-E8C4-4C9F-8AF8-ADEB459123C9}
AppName=Lenny
AppVersion={#AppVersion}
AppPublisher=spizganed
AppPublisherURL=https://github.com/spizganed/Lenny
AppSupportURL=https://github.com/spizganed/Lenny/issues
AppUpdatesURL=https://github.com/spizganed/Lenny/releases/latest
DefaultDirName={autopf}\Lenny
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=admin
; The camera DLL is x64: the camera service of Windows on ARM cannot load it.
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.22000
OutputDir={#OutDir}
OutputBaseFilename=Lenny-{#AppVersion}-windows-x64-setup
SetupIconFile=..\..\assets\icons\lenny.ico
UninstallDisplayIcon={app}\lenny.ico
UninstallDisplayName=Lenny
LicenseFile=..\..\LICENSE
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; Restart Manager would stop the camera service of Windows. We close Lenny ourselves.
CloseApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"

[Files]
Source: "{#StageDir}\av*.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\sw*.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\lenny_camera_win.dll"; DestDir: "{app}"; DestName: "{#CameraDll}"; Flags: ignoreversion regserver restartreplace uninsrestartdelete
Source: "{#StageDir}\lenny_obs.dll"; DestDir: "{#ObsDir}"; DestName: "lenny-obs.dll"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#StageDir}\lenny.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\assets\icons\lenny.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}\licences"; Flags: ignoreversion
Source: "{#StageDir}\ffmpeg\*"; DestDir: "{app}\licences\ffmpeg"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Lenny"; Filename: "{app}\lenny.exe"; IconFilename: "{app}\lenny.ico"

[Run]
; The phone connects to this computer: TCP to send, UDP to find it. Only from
; the local network, also when Windows calls that network public.
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=Lenny"; Flags: runhidden
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=all program=""{app}\lenny.exe"""; Flags: runhidden
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=Lenny dir=in action=allow program=""{app}\lenny.exe"" profile=any remoteip=localsubnet"; Flags: runhidden
; Never as administrator: the camera belongs to the user who is logged in.
Filename: "{app}\lenny.exe"; Description: "{cm:LaunchProgram,Lenny}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\lenny.exe"; Flags: nowait runasoriginaluser; Check: ShouldRelaunch

[UninstallRun]
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=Lenny"; Flags: runhidden; RunOnceId: "Firewall"

[Code]
procedure StopLenny;
var
  ResultCode: Integer;
begin
  { No /T: during an update the setup is a child of Lenny. }
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM lenny.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(500);
end;

{ A loaded DLL cannot be deleted, but it can be renamed. Then it goes with the next restart. }
procedure MoveAway(const Path: String);
var
  Old: String;
begin
  if not FileExists(Path) or DeleteFile(Path) then
    Exit;
  Old := Path + '.' + GetDateTimeString('yyyymmddhhnnss', #0, #0) + '.old';
  if RenameFile(Path, Old) then
    RestartReplace(Old, '');
end;

procedure MoveOldCameras;
var
  Rec: TFindRec;
begin
  if FindFirst(ExpandConstant('{app}\lenny_camera_win-*.dll'), Rec) then
  try
    repeat
      if CompareText(Rec.Name, '{#CameraDll}') <> 0 then
        MoveAway(ExpandConstant('{app}\') + Rec.Name);
    until not FindNext(Rec);
  finally
    FindClose(Rec);
  end;
end;

{ Lenny 1 had another installer and the same folder. Left there, it would show a
  second camera, and removing it later would take our firewall rule along.
  _?= makes it wait, but then it cannot delete itself. }
procedure RemoveVersion1;
var
  Path: String;
  ResultCode: Integer;
begin
  Path := ExpandConstant('{autopf}\Lenny\uninstall.exe');
  if not FileExists(Path) then
    Exit;
  Exec(Path, '/S _?=' + ExpandConstant('{autopf}\Lenny'), '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  DeleteFile(Path);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopLenny;
  RemoveVersion1;
  { The same version again, or OBS is open. }
  MoveAway(ExpandConstant('{app}\{#CameraDll}'));
  MoveAway(ExpandConstant('{#ObsDir}\lenny-obs.dll'));
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    MoveOldCameras;
end;

function ShouldRelaunch: Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;

var
  RemoveAll: Boolean;

{ The camera itself goes when the uninstaller unregisters its DLL. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    { A silent uninstall keeps them. }
    RemoveAll := not UninstallSilent and (MsgBox('Remove your Lenny data too?' + #13#10#13#10 +
      'Yes: settings, paired phones, logs and crash reports are deleted for good. Nothing of Lenny stays.' + #13#10 +
      'No: they stay here for the next time you install Lenny.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES);
    StopLenny;
    { "Start with the computer", set in the app. }
    RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Lenny');
  end;
  if CurUninstallStep = usPostUninstall then
  begin
    if RemoveAll then
    begin
      DelTree(ExpandConstant('{localappdata}\Lenny'), True, True, True);
      { Lenny 1. }
      DelTree(ExpandConstant('{userappdata}\Lenny'), True, True, True);
      { An update that was stopped. }
      DelTree(ExpandConstant('{%TEMP}\.lenny-update'), True, True, True);
    end;
    { The OBS folders, when empty. }
    RemoveDir(ExpandConstant('{#ObsDir}'));
    RemoveDir(ExpandConstant('{commonappdata}\obs-studio\plugins\lenny-obs\bin'));
    RemoveDir(ExpandConstant('{commonappdata}\obs-studio\plugins\lenny-obs'));
  end;
end;
