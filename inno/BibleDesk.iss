; BibleDesk 1.0.1. Interactive per-user setup or verified upgrade.
; Never compile from a historical release folder; never advertise until acceptance.
#ifndef SourceDir
  #error "Pass the independently verified new payload directory as /DSourceDir"
#endif
#ifndef ExpectedDesktopSha256
  #error "Pass the approved BibleDesk.exe SHA-256 as /DExpectedDesktopSha256"
#endif
#ifndef ExpectedPayloadManifestSha256
  #error "Pass the independently approved RELEASE-MANIFEST.json SHA-256 as /DExpectedPayloadManifestSha256"
#endif
#if LowerCase(GetSHA256OfFile(SourceDir + "\BibleDesk.exe")) != LowerCase(ExpectedDesktopSha256)
  #error "Staged desktop does not match the approved input"
#endif
#if LowerCase(GetSHA256OfFile(SourceDir + "\RELEASE-MANIFEST.json")) != LowerCase(ExpectedPayloadManifestSha256)
  #error "Staged payload manifest does not match the approved input"
#endif
#include "approved-version.iss"
#include "approved-input-pins.iss"
#define MyAppName "BibleDesk"
#define MyAppPublisher "BibleDesk"
#define MyAppExeName "BibleDesk.exe"
[Setup]
AppId={{8F4C2E71-3A5D-4B90-9E21-7C6D5A1B0F42}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
VersionInfoVersion={#MyVersionInfoVersion}
VersionInfoProductVersion={#MyVersionInfoVersion}
VersionInfoProductName={#MyAppName}
VersionInfoDescription=BibleDesk Setup
VersionInfoCompany={#MyAppPublisher}
VersionInfoTextVersion={#MyAppVersion}
VersionInfoProductTextVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\{#MyAppName}
DisableDirPage=no
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
LicenseFile={#SourceDir}\LICENSE.txt
InfoBeforeFile={#SourceDir}\UNSIGNED-NOTICE.txt
OutputDir=output
OutputBaseFilename=BibleDesk-{#MyAppVersion}-Windows-x64-Setup
Compression=none
SolidCompression=no
WizardStyle=modern
SetupIconFile={#SourceDir}\brand\icon.ico
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayName={#MyAppName} {#MyAppVersion}
UninstallDisplayIcon={app}\{#MyAppExeName}
CloseApplications=no
AllowNetworkDrive=no
AllowUNCPath=no
UsePreviousAppDir=no
UsePreviousGroup=no
UsePreviousTasks=no
RestartApplications=no
[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
[Tasks]
Name: "privateeditions"; Description: "Include ASV, Darby, Young's Literal and Berean Standard"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
[Files]
; Existing notices and edition files are never replaced. For opt-in upgrades,
; only the verified desktop and payload manifest are replaceable.
#include "approved-payload-files.iss"
[Dirs]
Name: "{code:LibraryDir}"; Flags: uninsneveruninstall
[Icons]
Name: "{group}\BibleDesk"; Filename: "{app}\BibleDesk.exe"; Parameters: """{code:LibraryDir}\reading.state"""; Check: not AllowSameAppIdUpgrade
Name: "{group}\Uninstall BibleDesk"; Filename: "{uninstallexe}"; Check: not AllowSameAppIdUpgrade
Name: "{autodesktop}\BibleDesk"; Filename: "{app}\BibleDesk.exe"; Parameters: """{code:LibraryDir}\reading.state"""; Tasks: desktopicon; Check: not AllowSameAppIdUpgrade
[Code]
const
  // Approved predecessor pair from the frozen private input-lock. Never used as new release pins.
  BaseExeSha = 'f264962bf9f29daa377e528a0e533219c7105d83d85cf7a5cde40791ee1d862c';
  BaseManifestSha = '64c8bae3551cd9cb1788f5f67f68b5da7763df45e31de9e51f9f6ff07f558872';
  Stable100ExeSha = '9c6d36f32b091399e53a330840e0dfd8cb3187d44fdf9d6b578c8ac9dd37aea9';
  Stable100ManifestSha = 'b722240b7d7cd18f669750aa85bfb0ab71994584db42b852b67235adf00e1b16';
  RC1ExeSha = '8747a6a45a2e4f23bc5df36d152180d2cf1bac9db5bb5d76b751791049ea0661';
  RC1ManifestSha = '3dc35f1757b15de34d177927c8c1632b6de7dc0aaa8c8d1f73c227b6a6ba7826';
  Beta27ExeSha = 'e73220de5319773701bbcbccf8d54b9eba5c1cc53ec2092850bdff679b95892f';
  Beta27ManifestSha = '3a2a5aae7f542e70fe48ce3420447e3c17a3149a46923f2b0edafc0b73474cec';
  Beta27Version = '1.0.0-beta.27';
  InnoKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{8F4C2E71-3A5D-4B90-9E21-7C6D5A1B0F42}_is1';
  NSISKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\BibleDesk-NSIS-8F4C2E71-3A5D-4B90-9E21-7C6D5A1B0F42';
var
  LibraryPage: TInputDirWizardPage;
  ExplicitLibrary: String;
  UpgradeMode, InteractiveUpgrade: Boolean;
  PriorExeBackupPath: String;
  PriorExeBackupSha256: String;
  PriorManifestBackupPath, PriorManifestSha256: String;
function GetFileAttributesW(lpFileName: String): Integer;
  external 'GetFileAttributesW@kernel32.dll stdcall';
function GetDriveTypeW(lpRootPathName: String): LongWord;
  external 'GetDriveTypeW@kernel32.dll stdcall';
// Capture the error from this lookup before any other external call.
function MissingPath(Path: String): Boolean;
var
  Attr, LastError: Integer;
begin
  Attr := GetFileAttributesW(Path);
  LastError := DLLGetLastError;
  Result := (Attr = -1) and ((LastError = 2) or (LastError = 3));
end;
function PlainFixedDirectory(Path: String): Boolean;
var
  P, Parent: String;
  Attr, LastError: Integer;
begin
  Result := False;
  P := RemoveBackslashUnlessRoot(Path);
  if (Length(P) <= 3) or (Copy(P, 2, 2) <> ':\') or
     (Pos(':', Copy(P, 3, Length(P))) <> 0) or (Pos('~', P) <> 0) or
     (Pos('"', P) <> 0) or (Pos('/', P) <> 0) or
     (Pos('.\', AddBackslash(P)) <> 0) or (Pos(' \', AddBackslash(P)) <> 0) then Exit;
  if CompareText(P, ExpandFileName(P)) <> 0 then Exit;
  if GetDriveTypeW(Copy(P, 1, 3)) <> 3 then Exit;
  while True do begin
    Attr := GetFileAttributesW(P);
    LastError := DLLGetLastError;
    if Attr = -1 then begin
      if (LastError <> 2) and (LastError <> 3) then Exit;
    end else begin
      if ((Attr and $400) <> 0) or ((Attr and $10) = 0) then Exit;
    end;
    if Length(P) = 3 then Break;
    Parent := ExtractFileDir(P);
    if (Length(Parent) < 3) or (CompareText(Parent, P) = 0) then Exit;
    P := Parent;
  end;
  Result := True;
end;
function AllowSameAppIdUpgrade: Boolean;
var
  I: Integer;
begin
  Result := False;
  if InteractiveUpgrade then begin Result := True; Exit; end;
  for I := 1 to ParamCount do begin
    if CompareText(ParamStr(I), '/ALLOW_SAME_APPID_UPGRADE') = 0 then begin
      Result := True;
      Exit;
    end;
  end;
end;
function HasSameAppIdInnoRegistration: Boolean;
begin
  Result := RegKeyExists(HKLM64, InnoKey) or RegKeyExists(HKLM32, InnoKey) or
    RegKeyExists(HKCU32, InnoKey) or RegKeyExists(HKCU64, InnoKey);
end;
function HasNSISRegistration: Boolean;
begin
  Result := RegKeyExists(HKCU64, NSISKey) or RegKeyExists(HKCU32, NSISKey) or
    RegKeyExists(HKLM64, NSISKey) or RegKeyExists(HKLM32, NSISKey);
end;
function HasConflictingRegistration: Boolean;
begin
  Result := HasNSISRegistration or HasSameAppIdInnoRegistration;
end;
function IsBeta27Pair(RegisteredVersion, ExeHash, ManifestHash: String): Boolean;
begin
  Result := (RegisteredVersion = Beta27Version) and
    (CompareText(ExeHash, Beta27ExeSha) = 0) and
    (CompareText(ManifestHash, Beta27ManifestSha) = 0);
end;
function RegisteredBeta27(ExePath, ManifestPath: String): Boolean;
var
  V: String;
begin
  Result := False;
  if not RegQueryStringValue(HKCU64, InnoKey, 'DisplayVersion', V) then Exit;
  if V <> Beta27Version then Exit;
  Result := IsBeta27Pair(V, GetSHA256OfFile(ExePath), GetSHA256OfFile(ManifestPath));
end;
function IsRC1Pair(V, ProgramHash, ManifestHash: String): Boolean;
begin
  Result := (V = '1.0.0-rc.1') and (CompareText(ProgramHash, RC1ExeSha) = 0) and
    (CompareText(ManifestHash, RC1ManifestSha) = 0);
end;
function RegisteredRC1(ExePath, ManifestPath: String): Boolean;
var
  V: String;
begin
  Result := False;
  if not RegQueryStringValue(HKCU64, InnoKey, 'DisplayVersion', V) then Exit;
  if V <> '1.0.0-rc.1' then Exit;
  Result := IsRC1Pair(V, GetSHA256OfFile(ExePath), GetSHA256OfFile(ManifestPath));
end;
function IsStable100Pair(V, ProgramHash, ManifestHash: String): Boolean;
begin
  Result := (V = '1.0.0') and (CompareText(ProgramHash, Stable100ExeSha) = 0) and
    (CompareText(ManifestHash, Stable100ManifestSha) = 0);
end;
function RegisteredStable100(ExePath, ManifestPath: String): Boolean;
var
  V: String;
begin
  Result := False;
  if not RegQueryStringValue(HKCU64, InnoKey, 'DisplayVersion', V) then Exit;
  if V <> '1.0.0' then Exit;
  Result := IsStable100Pair(V, GetSHA256OfFile(ExePath), GetSHA256OfFile(ManifestPath));
end;
function InitializeSetup: Boolean;
var
  Unknown: String;
begin
  Unknown := '0000000000000000000000000000000000000000000000000000000000000000';
  Result := IsBeta27Pair(Beta27Version, Beta27ExeSha, Beta27ManifestSha) and
    not IsBeta27Pair('1.0.0-beta.26', Beta27ExeSha, Beta27ManifestSha) and
    not IsBeta27Pair(Beta27Version, Unknown, Unknown) and
    not IsBeta27Pair(Beta27Version, Unknown, Beta27ManifestSha) and
    not IsBeta27Pair(Beta27Version, Beta27ExeSha, Unknown) and
    not IsBeta27Pair(Beta27Version, BaseExeSha, Beta27ManifestSha) and
    not IsBeta27Pair(Beta27Version, Beta27ExeSha, BaseManifestSha);
  Result := Result and IsRC1Pair('1.0.0-rc.1', RC1ExeSha, RC1ManifestSha) and
    not IsRC1Pair('1.0.0-rc.1', RC1ExeSha, Beta27ManifestSha) and
    not IsRC1Pair('1.0.0-rc.1', Unknown, RC1ManifestSha) and
    not IsRC1Pair('1.0.0-rc.1', RC1ExeSha, Unknown) and
    not IsRC1Pair(Beta27Version, RC1ExeSha, RC1ManifestSha);
  Result := Result and IsStable100Pair('1.0.0', Stable100ExeSha, Stable100ManifestSha) and
    not IsStable100Pair('1.0.0', Stable100ExeSha, RC1ManifestSha) and
    not IsStable100Pair('1.0.0', Unknown, Stable100ManifestSha) and
    not IsStable100Pair('1.0.0', Stable100ExeSha, Unknown) and
    not IsStable100Pair(Beta27Version, Stable100ExeSha, Stable100ManifestSha);
  if Result then Log('Upgrade guard verified beta.27, RC1 and 1.0.0 pairs and rejected unknown, mixed and wrong-version inputs.');
end;
function UpdateReadyMemo(Space, NewLine, MemoUserInfoInfo, MemoDirInfo,
  MemoTypeInfo, MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: String): String;
begin
  Result := '';
  if MemoUserInfoInfo <> '' then Result := Result + MemoUserInfoInfo + NewLine + NewLine;
  if MemoDirInfo <> '' then Result := Result + MemoDirInfo + NewLine + NewLine;
  if MemoTypeInfo <> '' then Result := Result + MemoTypeInfo + NewLine + NewLine;
  if MemoComponentsInfo <> '' then Result := Result + MemoComponentsInfo + NewLine + NewLine;
  if MemoGroupInfo <> '' then Result := Result + MemoGroupInfo + NewLine + NewLine;
  if MemoTasksInfo <> '' then Result := Result + MemoTasksInfo + NewLine + NewLine;
  Result := Result + 'Performance telemetry is off by default. Enable it in Settings for this session only. F1 lets you review and share optional details manually. Setup never turns on reporting.';
end;

procedure InitializeWizard;
var
  PrevLibrary, Location, PreviousVersion: String;
begin
  if (not WizardSilent) and (not AllowSameAppIdUpgrade) and
      RegQueryStringValue(HKCU64, InnoKey, 'InstallLocation', Location) and
      RegQueryStringValue(HKCU64, InnoKey, 'DisplayVersion', PreviousVersion) and
      ((PreviousVersion = '1.0.0') or (PreviousVersion = '1.0.0-rc.1') or (PreviousVersion = Beta27Version)) and
      PlainFixedDirectory(Location) and (not HasNSISRegistration) then begin
    InteractiveUpgrade := MsgBox('Upgrade BibleDesk in the registered folder and keep your existing library? Close BibleDesk and verify your backup before continuing. Setup will check the installed files before replacing them.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
    if InteractiveUpgrade then WizardForm.DirEdit.Text := RemoveBackslashUnlessRoot(Location);
  end;
  UpgradeMode := AllowSameAppIdUpgrade;
  LibraryPage := CreateInputDirPage(wpSelectDir, 'Choose your BibleDesk library',
    'Keep your study files separate from the program.',
    'Choose a new library for a fresh install. An upgrade must keep the registered library. Uninstall leaves it in place.', False, '');
  LibraryPage.Add('Library folder:');
  LibraryPage.Values[0] := ExpandConstant('{localappdata}\BibleDesk\Library');
  PrevLibrary := GetPreviousData('LibraryDir', '');
  if UpgradeMode and (PrevLibrary <> '') then LibraryPage.Values[0] := PrevLibrary;
  ExplicitLibrary := ExpandConstant('{param:BIBLELIBRARY|}');
  if ExplicitLibrary <> '' then LibraryPage.Values[0] := ExplicitLibrary;
end;
function LibraryDir(Param: String): String;
begin
  Result := RemoveBackslashUnlessRoot(ExpandFileName(LibraryPage.Values[0]));
end;
function SeparateFolders: Boolean;
var
  Data, App: String;
begin
  Result := False;
  if not PlainFixedDirectory(LibraryPage.Values[0]) or not PlainFixedDirectory(WizardDirValue) then Exit;
  Data := Lowercase(AddBackslash(LibraryDir('')));
  App := Lowercase(AddBackslash(ExpandFileName(WizardDirValue)));
  Result := (Pos(App, Data) <> 1) and (Pos(Data, App) <> 1);
end;
function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if CurPageID = LibraryPage.ID then begin
    if UpgradeMode then begin
      Result := SeparateFolders and DirExists(LibraryDir(''));
      if not Result then MsgBox('Upgrade requires separate local folders and an existing library folder.', mbError, MB_OK);
    end else begin
      Result := SeparateFolders and MissingPath(LibraryDir(''));
      if not Result then MsgBox('Choose separate local folders. The library folder must be new.', mbError, MB_OK);
    end;
  end;
end;
function RegisteredHere(View: Integer): Boolean;
var
  Location: String;
begin
  Result := False;
  if not RegQueryStringValue(View, InnoKey, 'InstallLocation', Location) then Exit;
  if not PlainFixedDirectory(Location) then Exit;
  Result := CompareText(RemoveBackslashUnlessRoot(Location), RemoveBackslashUnlessRoot(WizardDirValue)) = 0;
end;
function PlainFile(Path: String): Boolean;
var
  Attr: Integer;
begin
  Attr := GetFileAttributesW(Path);
  Result := (Attr <> -1) and ((Attr and $410) = 0);
end;
function MatchesFile(Path, Digest: String): Boolean;
begin
  Result := False;
  if not PlainFile(Path) or (Length(Digest) <> 64) then Exit;
  Result := CompareText(GetSHA256OfFile(Path), Digest) = 0;
end;
function SafeExtra(Name, Digest: String): Boolean;
var
  Target: String;
begin
  Target := AddBackslash(ExpandFileName(WizardDirValue)) + Name;
  Result := PlainFixedDirectory(ExtractFileDir(Target)) and
    (MissingPath(Target) or MatchesFile(Target, Digest));
end;
procedure CheckExtra(Name, Digest: String);
begin
  if not SeparateFolders or not SafeExtra(Name, Digest) then
    RaiseException('The additional file changed or its folder is unsafe. Setup stopped.');
end;
function ExtraInputsSafe: Boolean;
begin
  Result := True;
#include "approved-extra-checks.iss"
end;
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  PriorExePath, PrevLibrary, ManifestPath: String;
begin
  UpgradeMode := AllowSameAppIdUpgrade;
  PriorExeBackupPath := '';
  PriorExeBackupSha256 := '';
  PriorManifestBackupPath := '';
  PriorManifestSha256 := '';
  Result := 'A notice or optional edition is different, or its destination is unsafe. Existing files were retained.';
  if not ExtraInputsSafe then Exit;
  if UpgradeMode then begin
    Result := 'Same-AppId upgrade requires an existing BibleDesk Inno installation and no NSIS conflict.';
    if WizardSilent or not HasSameAppIdInnoRegistration or HasNSISRegistration then Exit;
    if RegKeyExists(HKLM64, InnoKey) or RegKeyExists(HKLM32, InnoKey) then Exit;
    if not RegisteredHere(HKCU64) then Exit;
    if RegKeyExists(HKCU32, InnoKey) and not RegisteredHere(HKCU32) then Exit;
    Result := 'Upgrade requires separate local program and existing library folders.';
    if not SeparateFolders or not DirExists(LibraryDir('')) then Exit;
    if ExplicitLibrary <> '' then begin
      if not PlainFixedDirectory(ExplicitLibrary) then Exit;
      if CompareText(RemoveBackslashUnlessRoot(ExpandFileName(ExplicitLibrary)), LibraryDir('')) <> 0 then Exit;
    end;
    PrevLibrary := GetPreviousData('LibraryDir', '');
    if (PrevLibrary = '') or not PlainFixedDirectory(PrevLibrary) or
       (CompareText(RemoveBackslashUnlessRoot(ExpandFileName(PrevLibrary)), LibraryDir('')) <> 0) then begin
      Result := 'Upgrade library folder must match the previously registered LibraryDir.';
      Exit;
    end;
    PriorExePath := AddBackslash(ExpandFileName(WizardDirValue)) + '{#MyAppExeName}';
    ManifestPath := AddBackslash(ExpandFileName(WizardDirValue)) + 'RELEASE-MANIFEST.json';
    if not PlainFile(PriorExePath) or not PlainFile(ManifestPath) or
       not PlainFile(AddBackslash(WizardDirValue) + 'unins000.exe') then begin
      Result := 'The registered program, payload manifest and Inno uninstaller must be ordinary files.';
      Exit;
    end;
    Result := 'Only a verified previous version or the same approved payload can be replaced.';
    if MatchesFile(PriorExePath, BaseExeSha) and MatchesFile(ManifestPath, BaseManifestSha) then begin
      PriorExeBackupSha256 := BaseExeSha;
      PriorManifestSha256 := BaseManifestSha;
    end else if RegisteredStable100(PriorExePath, ManifestPath) then begin
      PriorExeBackupSha256 := Stable100ExeSha;
      PriorManifestSha256 := Stable100ManifestSha;
      Log('Verified registered stable 1.0.0 predecessor pair.');
    end else if RegisteredRC1(PriorExePath, ManifestPath) then begin
      PriorExeBackupSha256 := RC1ExeSha;
      PriorManifestSha256 := RC1ManifestSha;
      Log('Verified registered RC1 predecessor pair.');
    end else if RegisteredBeta27(PriorExePath, ManifestPath) then begin
      PriorExeBackupSha256 := Beta27ExeSha;
      PriorManifestSha256 := Beta27ManifestSha;
      Log('Verified registered beta.27 predecessor pair.');
    end else begin
      if not MatchesFile(PriorExePath, '{#ExpectedDesktopSha256}') or
         not MatchesFile(ManifestPath, '{#ExpectedPayloadManifestSha256}') then Exit;
      PriorExeBackupSha256 := '{#ExpectedDesktopSha256}';
      PriorManifestSha256 := '{#ExpectedPayloadManifestSha256}';
    end;
    PriorExeBackupPath := AddBackslash(ExpandFileName(WizardDirValue)) +
      '{#MyAppExeName}.pre-upgrade-' + GetDateTimeString('yyyymmddhhnnss', #0, #0) + '.bak';
    PriorManifestBackupPath := PriorExeBackupPath + '.manifest';
    if not FileCopy(ManifestPath, PriorManifestBackupPath, True) or
       not FileCopy(PriorExePath, PriorExeBackupPath, True) then begin
      Result := 'Could not create new pre-upgrade backup copies. No installed files replaced.';
      Exit;
    end;
    if not MatchesFile(PriorExeBackupPath, PriorExeBackupSha256) or
       not MatchesFile(PriorExePath, PriorExeBackupSha256) or
       not MatchesFile(PriorManifestBackupPath, PriorManifestSha256) or
       not MatchesFile(ManifestPath, PriorManifestSha256) then begin
      Result := 'Pre-upgrade backup verification failed. Upgrade aborted before replacing any files.';
      Exit;
    end;
    Result := '';
    Exit;
  end;
  Result := 'Setup requires an interactive installation. Use the upgrade option for a supported previous installation.';
  if WizardSilent or HasConflictingRegistration then Exit;
  Result := 'Choose new, separate local program and library folders. Nothing will be overwritten.';
  if not SeparateFolders then Exit;
  if not MissingPath(WizardDirValue) or not MissingPath(LibraryDir('')) then Exit;
  if ExplicitLibrary <> '' then begin
    if not PlainFixedDirectory(ExplicitLibrary) then Exit;
    if CompareText(RemoveBackslashUnlessRoot(ExpandFileName(ExplicitLibrary)), LibraryDir('')) <> 0 then Exit;
  end;
  Result := 'A BibleDesk shortcut already exists or cannot be checked. Setup will not replace it.';
  if not MissingPath(ExpandConstant('{group}\BibleDesk.lnk')) or
     not MissingPath(ExpandConstant('{group}\Uninstall BibleDesk.lnk')) then Exit;
  if WizardIsTaskSelected('desktopicon') and
     not MissingPath(ExpandConstant('{autodesktop}\BibleDesk.lnk')) then Exit;
  Result := '';
end;
function RestoreFile(Backup, Target, Digest: String): Boolean;
begin
  Result := False;
  if not PlainFixedDirectory(ExpandConstant('{app}')) then Exit;
  if not MatchesFile(Backup, Digest) then Exit;
  if MatchesFile(Target, Digest) then begin Result := True; Exit; end;
  if not PlainFile(Target) and not MissingPath(Target) then Exit;
  if not FileCopy(Backup, Target, False) then Exit;
  Result := MatchesFile(Target, Digest);
end;
// A skipped entry cannot be trusted to run AfterInstall. Recheck the pair at the end.
procedure CheckTarget(Name: String);
var
  Target, Digest: String;
begin
  if not SeparateFolders then RaiseException('Program and library folders could not be revalidated.');
  Target := ExpandConstant('{app}\') + Name;
  if not UpgradeMode then begin
    if not MissingPath(Target) then RaiseException('Fresh install target already exists.');
    Exit;
  end;
  if Name = '{#MyAppExeName}' then Digest := PriorExeBackupSha256
  else Digest := PriorManifestSha256;
  if not MatchesFile(Target, Digest) then begin
    // Do not overwrite a changed manifest. Undo only the preceding desktop copy.
    if Name = 'RELEASE-MANIFEST.json' then begin
      if not RestoreFile(PriorExeBackupPath, ExpandConstant('{app}\{#MyAppExeName}'), PriorExeBackupSha256) then
        RaiseException('Manifest changed. Keep both backups for manual recovery at ' + PriorExeBackupPath);
    end;
    RaiseException('The prior program changed during setup.');
  end;
end;
procedure PayloadMismatch;
var
  ExeRestored, ManifestRestored: Boolean;
begin
  if UpgradeMode then begin
    ExeRestored := RestoreFile(PriorExeBackupPath, ExpandConstant('{app}\{#MyAppExeName}'), PriorExeBackupSha256);
    ManifestRestored := RestoreFile(PriorManifestBackupPath, ExpandConstant('{app}\RELEASE-MANIFEST.json'), PriorManifestSha256);
    if not (ExeRestored and ManifestRestored) then
      RaiseException('Verification and recovery failed. Keep both backups for manual recovery at ' + PriorExeBackupPath);
    RaiseException('Payload mismatch. Prior executable and manifest copies verified after restore. Setup halted.');
  end;
  RaiseException('Installed program or payload manifest does not match the approved build.');
end;
procedure VerifyDesktop;
begin
  if not MatchesFile(ExpandConstant('{app}\{#MyAppExeName}'), '{#ExpectedDesktopSha256}') then PayloadMismatch;
end;
procedure VerifyPayload;
begin
  VerifyDesktop;
  if not MatchesFile(ExpandConstant('{app}\RELEASE-MANIFEST.json'), '{#ExpectedPayloadManifestSha256}') then PayloadMismatch;
end;
procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then begin
    VerifyPayload;
#include "approved-extra-verify.iss"
  end;
end;
procedure RegisterPreviousData(PreviousDataKey: Integer);
begin
  SetPreviousData(PreviousDataKey, 'LibraryDir', LibraryDir(''));
end;
