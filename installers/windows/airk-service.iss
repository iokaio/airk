; SPDX-License-Identifier: Apache-2.0
; AIRK Service (split plan section 9; Phase 7). Per user, no elevation.
; The installer only places the fixed section 9.5 layout and hands every other
; step to the signed airk image's private setup role (U15, U16, U33):
;   bin\airk.exe, service\airksvc.exe, notices\, payload-inventory.json.
; Predecessor removal, login startup, the retirement of an older HTTPS
; build's certificate trust, the install record and the install pointer
; belong to setup, never to this script.
;
; Build through scripts/build-local-service-installer.py, which defines:
;   AirkVersion, AirkPayload (the staged layout), AirkOutput, AirkArtifact,
;   AirkInventorySHA (payload-inventory.json), AirkBinarySHA (service\airksvc.exe),
;   AirkCtlBinarySHA (bin\airk.exe), AirkGuide (the installation guide as text), and,
;   for a signed build,
;   AirkUninstallers (the folder of the signed uninstaller).
#ifndef AirkVersion
  #error Build through scripts/build-local-service-installer.py
#endif

[Setup]
; A new AppId: the pre-split installer's {87B12FF2-...} entry is retired by
; setup through its receipts, never upgraded in place (inventory B2).
AppId={{1A421FBD-1C33-47AD-9770-AE490F2737CF}
AppName=AIRK Service
AppVersion={#AirkVersion}
AppPublisher=Ioka LLC
AppPublisherURL=https://airk.ioka.io
; `airk service repair` reads these signed values to tell this installer from another release's.
VersionInfoVersion={#AirkVersion}
VersionInfoProductName=AIRK Service
VersionInfoProductTextVersion={#AirkVersion}
DefaultDirName={localappdata}\AIRK Service\program
DisableDirPage=no
DisableStartupPrompt=yes
UsePreviousAppDir=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#AirkOutput}
OutputBaseFilename={#AirkArtifact}
#ifdef AirkUninstallers
SignedUninstaller=yes
SignedUninstallerDir={#AirkUninstallers}
#endif
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
DisableProgramGroupPage=yes
CloseApplications=no
RestartApplications=no
ChangesEnvironment=yes
UninstallDisplayName=AIRK Service
UninstallDisplayIcon={app}\service\airksvc.exe
LicenseFile={#AirkPayload}\notices\LICENSE
InfoBeforeFile={#AirkGuide}

[Messages]
ConfirmUninstall=Uninstall %1?%n%nThe next window confirms what happens to your indexes and settings.

[Dirs]
; Native Prepare may create the private program root before Inno places files.
Name: "{app}"; Flags: uninsalwaysuninstall

[Files]
Source: "{#AirkPayload}\service\airksvc.exe"; DestDir: "{app}\service"; Flags: ignoreversion; Check: ShouldPlacePayload
Source: "{#AirkPayload}\bin\airk.exe"; DestDir: "{app}\bin"; Flags: ignoreversion; Check: ShouldPlacePayload
Source: "{#AirkPayload}\notices\*"; DestDir: "{app}\notices"; Flags: ignoreversion recursesubdirs createallsubdirs; Check: ShouldPlacePayload
#ifdef AirkBuildMetadata
Source: "{#AirkPayload}\airk-install.json"; DestDir: "{app}"; Flags: ignoreversion; Check: ShouldPlacePayload
Source: "{#AirkPayload}\airk-runtime.json"; DestDir: "{app}"; Flags: ignoreversion; Check: ShouldPlacePayload
Source: "{#AirkPayload}\airk-build.json"; DestDir: "{app}"; Flags: ignoreversion; Check: ShouldPlacePayload
#endif
Source: "{#AirkPayload}\payload-inventory.json"; DestDir: "{app}"; Flags: ignoreversion; Check: ShouldPlacePayload
; The same bytes, extracted to {tmp} for the plan and preflight that run
; before any file is placed.
Source: "{#AirkPayload}\service\airksvc.exe"; DestName: "airk-setup.exe"; Flags: dontcopy
Source: "{#AirkPayload}\payload-inventory.json"; DestName: "setup-payload-inventory.json"; Flags: dontcopy

[Icons]
Name: "{userprograms}\AIRK Management"; Filename: "{app}\bin\airk.exe"; Parameters: "open"; Comment: "Open AIRK Management in your browser"

[Run]
Filename: "{app}\bin\airk.exe"; Parameters: "open"; Description: "{code:ManagementLaunchDescription}"; Flags: postinstall nowait skipifsilent runhidden; Check: SetupSucceeded

[Code]
const
  AppKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{1A421FBD-1C33-47AD-9770-AE490F2737CF}_is1';
  OperationLifetimeMs = 600000;
  { The default root for every location: separate from the pre-split
    %LOCALAPPDATA%\AIRK root and created private (RestrictToUser). }
  DefaultRootName = 'AIRK Service';
  SetupNoticeByteLimit = 16384;
  SetupNoticeTextLimit = 8192;
  { Setup finished, but the result the caller asked for could not be written. }
  ResultUndeliveredExit = 13;
  { How long to wait for another installer; native setup uses the same time. }
  ContentionMs = 5000;
  MONITOR_DEFAULTTONEAREST = 2;

type
  TAirkFileTime = record
    Low: Cardinal;
    High: Cardinal;
  end;

  TNoticeRect = record
    Left, Top, Right, Bottom: Integer;
  end;

  TNoticeMonitorInfo = record
    Size: Cardinal;
    Monitor, Work: TNoticeRect;
    Flags: Cardinal;
  end;

procedure GetSystemTimeAsFileTime(var Time: TAirkFileTime);
  external 'GetSystemTimeAsFileTime@kernel32.dll stdcall';

function WaitForSingleObject(Handle: THandle; Milliseconds: Cardinal): Cardinal;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function ReleaseMutex(Handle: THandle): Boolean;
  external 'ReleaseMutex@kernel32.dll stdcall';
function CloseHandle(Handle: THandle): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';
function MoveFileW(Existing, Destination: String): Boolean;
  external 'MoveFileW@kernel32.dll stdcall';

function MonitorFromWindow(Window: HWND; Flags: Cardinal): THandle;
  external 'MonitorFromWindow@user32.dll stdcall';
function GetMonitorInfoW(Monitor: THandle; var Info: TNoticeMonitorInfo): Boolean;
  external 'GetMonitorInfoW@user32.dll stdcall';

var
  DataPage: TInputDirWizardPage;
  AliasPage: TInputQueryWizardPage;
  AliasOriginalPath: String;
  AliasOption: String;
  AliasMode: String;
  SkipPathAliasCheck: Boolean;
  DisclosurePage: TWizardPage;
  DisclosureMemo: TNewMemo;
  AcknowledgeBox: TNewCheckBox;
  { Shown while setup --plan runs, so a slow check does not look like a hang. }
  PlanProgressPage: TOutputMarqueeProgressWizardPage;
  NeedsAcknowledgement: Boolean;
  SettledPredecessor: String;
  PlacementKind: String;
  { What native setup offers: install, reuse, repair, upgrade or replace. }
  PlanAction: String;
  { Unattended callers: /AIRKREVIEW=1, /AIRKAPPROVE=<action>, /AIRKRESULT=<file>. }
  ReviewOnly, LeaveUnchanged: Boolean;
  ApprovedAction, ResultTarget: String;
  { Admitted: setup may have changed something, so its private folder is kept. }
  Admitted, ResultDelivered, ResultUndelivered: Boolean;
  ReviewFolder, ReviewId, ReviewOperation: String;
  ReviewCreated: Int64;
  ReviewedTransition, ReviewedPrior, ReviewedLocations, ReviewedStorage: String;
  { The review argument for the base folders that nobody chose. }
  ReviewedUnchosen: String;
  ReviewedDataBase, ReviewedStateBase, ReviewedCacheBase, ReviewedLogsBase: String;
  InitialDataBase, InitialCacheBase: String;
  SetupOperation: String;
  PrivateFolder: String;
  ProjectionOperation: String;
  ProjectionOriginalSHA: String;
  ServiceStartAdvisory: String;
  FinalizationFailed: Boolean;
  FinalizationError: String;
  FinalizationSucceeded: Boolean;
  { KeepsIndexes: the indexes and settings stay. IndexesAgain: the settings
    stay and AIRK indexes the folders of older index formats again.
    IndexRefused: AIRK did not accept every one of those new indexes. }
  KeepsIndexes, IndexesAgain, IndexRefused: Boolean;
  StartAfterSetup: Boolean;
  StartConfirmed: Boolean;
  StaysStopped: Boolean;
  CommandPathAvailable: Boolean;
  UninstallOperationSHA: String;

  RetiredUninstaller: String;
  RetiredRegistrationProgram: String;
  RetainedUninstallInventory: String;
  RecoveryOperation: String;
  RecoveryPlacement: Boolean;
  RecoveryCompletion: Boolean;
  WrapperLease: THandle;
  { End of the one wait for another setup, in Unix milliseconds. }
  WaitUntil: Int64;

{ Preserve the child exit code when translating the cross-platform spelling.
  Windows command-line quoting doubles runs of backslashes before a quote. }
function CopyFileW(Existing, Destination: String; FailIfExists: Boolean): Boolean;
  external 'CopyFileW@kernel32.dll stdcall';

procedure ExitProcess(Code: Cardinal);
  external 'ExitProcess@kernel32.dll stdcall';

function QuoteArgument(const Value: String): String;
var
  I, J, Slashes: Integer;
begin
  Result := '"';
  Slashes := 0;
  for I := 1 to Length(Value) do begin
    if Value[I] = '\' then Slashes := Slashes + 1
    else begin
      if Value[I] = '"' then begin
        for J := 1 to Slashes * 2 + 1 do Result := Result + '\';
      end else
        for J := 1 to Slashes do Result := Result + '\';
      Result := Result + Value[I];
      Slashes := 0;
    end;
  end;
  for J := 1 to Slashes * 2 do Result := Result + '\';
  Result := Result + '"';
end;

{ ---------- Time, identity and canonical JSON (contracts section 5.5) ---------- }

{ Unix milliseconds from the system FILETIME (100 ns since 1601). Every
  literal fits 32 bits; the arithmetic is Int64. }
function UnixMillis: Int64;
var
  Time: TAirkFileTime;
  Value, Offset: Int64;
begin
  GetSystemTimeAsFileTime(Time);
  Value := Time.High;
  Value := Value * 65536 * 65536 + Time.Low;
  Offset := 11644473;
  Offset := Offset * 1000000 + 600000;
  Result := Value div 10000 - Offset;
end;

function NewOperationId: String;
begin
  Result := Lowercase(Copy(GetSHA256OfString(IntToStr(UnixMillis) + '|' +
    ExpandConstant('{tmp}') + '|' + IntToStr(Random(2147483647))), 1, 32));
end;

{ serde_json-compatible UTF-8: escape controls, quotes and backslash only. }
function JsonString(Value: String): String;
var
  I, C: Integer;
begin
  Result := '"';
  I := 1;
  while I <= Length(Value) do begin
    C := Ord(Value[I]);
    case C of
      8: Result := Result + '\b';
      9: Result := Result + '\t';
      10: Result := Result + '\n';
      12: Result := Result + '\f';
      13: Result := Result + '\r';
      34: Result := Result + '\"';
      92: Result := Result + '\\';
    else
      if C < 32 then
        Result := Result + '\u00' + Copy('0123456789abcdef', C div 16 + 1, 1) +
          Copy('0123456789abcdef', C mod 16 + 1, 1)
      else if (C >= $D800) and (C <= $DBFF) then begin
        if I = Length(Value) then RaiseException('Invalid Unicode location.');
        if (Ord(Value[I + 1]) < $DC00) or (Ord(Value[I + 1]) > $DFFF) then
          RaiseException('Invalid Unicode location.');
        Result := Result + Value[I] + Value[I + 1];
        I := I + 1;
      end else if (C >= $DC00) and (C <= $DFFF) then
        RaiseException('Invalid Unicode location.')
      else Result := Result + Value[I];
    end;
    I := I + 1;
  end;
  Result := Result + '"';
end;

function JsonBool(Value: Boolean): String;
begin
  if Value then Result := 'true' else Result := 'false';
end;

{ ---------- Locations (U39) ---------- }

function DataRoot: String;
begin
  Result := RemoveBackslashUnlessRoot(DataPage.Values[0]);
end;

function CacheRoot: String;
begin
  Result := RemoveBackslashUnlessRoot(DataPage.Values[1]);
end;

function FullLocationsJson(const ProgramDir, Data, State, Cache, Logs: String): String;
begin
  Result := '{"program":' + JsonString(ProgramDir) +
    ',"data":' + JsonString(Data) +
    ',"state":' + JsonString(State) +
    ',"cache":' + JsonString(Cache) +
    ',"logs":' + JsonString(Logs) + '}';
end;

function LocationsJson(const ProgramDir, Data, Cache: String): String;
begin
  Result := FullLocationsJson(ProgramDir, Data + '\data\indexes',
    Data + '\state\service', Cache + '\cache\service', Cache + '\logs\service');
end;

// Remove the inherited entries of a folder this installer just created and
// grant only this user, SYSTEM and Administrators. Needs no elevation: the
// user owns the folder it created.
procedure RestrictToUser(const Folder: String);
var
  Code: Integer;
  Account: String;
begin
  Account := GetEnv('USERDOMAIN');
  if Account <> '' then Account := Account + '\';
  Account := Account + GetUserNameString;
  if not Exec(ExpandConstant('{sys}\icacls.exe'), '"' + Folder +
    '" /inheritance:r /grant:r "' + Account + ':(OI)(CI)F" "*S-1-5-18:(OI)(CI)F"' +
    ' "*S-1-5-32-544:(OI)(CI)F" /q', '', SW_HIDE, ewWaitUntilTerminated, Code)
    or (Code <> 0) then
    RaiseException('AIRK could not restrict ' + Folder +
      ' to this account (icacls exit ' + IntToStr(Code) + ').');
end;

// The setup temporary folder inherits the user's Temp ACL, which may grant
// other accounts access (for example a sandbox group). Setup reads its
// operation only from an owner-private file, so every operation folder and
// the setup image live below one restricted folder. Setup verifies the
// result itself and fails closed.
function SetupPrivateFolder: String;
begin
  if PrivateFolder = '' then
  begin
    PrivateFolder := ExpandConstant('{localappdata}\airk-setup-recovery-') + NewOperationId;
    if not CreateDir(PrivateFolder) then
      RaiseException('AIRK could not create its private setup folder ' + PrivateFolder);
    RestrictToUser(PrivateFolder);
  end;
  Result := PrivateFolder;
end;

{ The relay exits before Inno's normal deinitializer. Inno 6.7.1 has only
  extracted its unused 64-bit helper here. Retire that exact owned file and
  empty directories; preserve anything unexpected or still open. }
procedure ExitRelay(Code: Cardinal);
var
  I: Integer;
begin
  { A review leaves nothing behind, not even its log. }
  for I := 1 to ParamCount do
    if (CompareText(ParamStr(I), '/AIRKREVIEW=1') = 0) and (PrivateFolder <> '') then
      if not DelTree(PrivateFolder, True, True, True) then
        Log('The review files are still in use: ' + PrivateFolder);
  if FileExists(ExpandConstant('{tmp}\_isetup\_setup64.tmp')) then
    if not DeleteFile(ExpandConstant('{tmp}\_isetup\_setup64.tmp')) then
      Log('The relay helper is still in use; its temporary file was preserved.');
  RemoveDir(ExpandConstant('{tmp}\_isetup'));
  RemoveDir(ExpandConstant('{tmp}'));
  ExitProcess(Code);
end;

function InitializeSetup: Boolean;
var
  I, Code: Integer;
  Headless: Boolean;
  Arguments, Relay, HeadlessLog: String;
begin
  Result := True;
  Headless := False;
  HeadlessLog := '';
  Arguments := '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-';
  for I := 1 to ParamCount do begin
    if CompareText(Copy(ParamStr(I), 1, 5), '/LOG=') = 0 then
      HeadlessLog := Copy(ParamStr(I), 6, Length(ParamStr(I))) + '.headless.log';
    if ParamStr(I) = '--silent' then Headless := True
    else if (CompareText(Copy(ParamStr(I), 1, 5), '/SL5=') <> 0) and
      (CompareText(Copy(ParamStr(I), 1, 11), '/NOTIFYWND=') <> 0) and
      (CompareText(Copy(ParamStr(I), 1, 5), '/LOG=') <> 0) then
      Arguments := Arguments + ' ' + QuoteArgument(ParamStr(I));
  end;
  if Headless then begin
    try
    Relay := SetupPrivateFolder + '\headless-setup.exe';
    if HeadlessLog = '' then HeadlessLog := SetupPrivateFolder + '\headless.log';
    Arguments := Arguments + ' ' + QuoteArgument('/LOG=' + HeadlessLog);
    if not CopyFileW(ExpandConstant('{srcexe}'), Relay, True) then begin
      Log('Cannot retain the headless installer relay.');
      ExitRelay(12);
    end;
    if GetSHA256OfFile(Relay) <> GetSHA256OfFile(ExpandConstant('{srcexe}')) then
      ExitRelay(12);
    if not ShellExec('open', Relay, Arguments, '', SW_HIDE,
      ewWaitUntilTerminated, Code) then begin
      Log('Headless relay could not start: ' + SysErrorMessage(Code));
      ExitRelay(12);
    end;
    { The child ran from these bytes; the original installer still has them. }
    if not DeleteFile(Relay) then Log('The headless installer copy is still in use; it was preserved.');
    ExitRelay(Code);
    Result := False;
    except
      Log('Headless initialization failed: ' + GetExceptionMessage);
      ExitRelay(12);
      Result := False;
    end;
  end;
end;

function DefaultRoot: String;
begin
  Result := ExpandConstant('{localappdata}\' + DefaultRootName);
end;

function UnderDefaultRoot(const Path: String): Boolean;
begin
  Result := (CompareText(Path, DefaultRoot) = 0) or
    (CompareText(Copy(Path, 1, Length(DefaultRoot) + 1), DefaultRoot + '\') = 0);
end;

procedure SaveOperationBackup(const Operation: String);
begin
  if not FileCopy(Operation, ExtractFileDir(Operation) + '\operation-request.json', True) then
    RaiseException('AIRK could not retain its setup recovery request.');
end;

// Write one canonical airk-setup-operation/1 file below the private setup folder.
// Discovery leaves the backup name free for the original admitted request.
function WriteOperationAt(const Path, Id, Kind, Locations, InventorySha, DeleteIndexes: String;
  Created: Int64; Acknowledged, LoginStartup, Start, Retain: Boolean): String;
var
  Text, AliasPathOption: String;
begin
  AliasPathOption := '';
  if ((Kind = 'install') or (Kind = 'upgrade') or (Kind = 'repair')) and SkipPathAliasCheck then
    AliasPathOption := ',"skip_path_alias_check":true';
  Text := '{"schema":"airk-setup-operation/1","operation_id":"' + Id + '"' +
    ',"kind":"' + Kind + '"' +
    ',"created_unix_ms":' + IntToStr(Created) +
    ',"expires_unix_ms":' + IntToStr(Created + OperationLifetimeMs) +
    ',"requested_by":"inno"' +
    ',"acknowledgements":{"predecessor_removal":' + JsonBool(Acknowledged) +
    ',"index_reset":' + JsonBool(Acknowledged) + '}' +
    ',"locations":' + Locations +
    ',"payload_inventory_sha256":"' + InventorySha + '"' +
    ',"options":{"login_startup":' + JsonBool(LoginStartup) +
    ',"start":' + JsonBool(Start) +
    ',"delete_indexes":"' + DeleteIndexes + '"' + AliasPathOption + '}}' + #10;
  Result := Path;
  if not SaveStringToFile(Result, Utf8Encode(Text), False) then
    RaiseException('AIRK could not write its setup operation ' + Result);
  if Retain then SaveOperationBackup(Result);
end;

function NewOperationFolder(const Id: String): String;
begin
  Result := SetupPrivateFolder + '\airk-setup-' + Id;
  if not CreateDir(Result) then
    RaiseException('AIRK could not create its setup operation folder ' + Result);
end;

function WriteOperation(const Kind, Locations, InventorySha, DeleteIndexes: String;
  Acknowledged, LoginStartup, Start, Retain: Boolean): String;
var
  Id, Folder: String;
begin
  Id := NewOperationId;
  Folder := NewOperationFolder(Id);
  Result := WriteOperationAt(Folder + '\operation.json', Id, Kind, Locations,
    InventorySha, DeleteIndexes, UnixMillis, Acknowledged, LoginStartup, Start, Retain);
end;

{ Windows reads a path of 260 characters or more only in this form. Native
  setup writes such paths when the profile folder is long. }
function LongPath(const Path: String): String;
begin
  Result := Path;
  if (Length(Path) > 259) and (Copy(Path, 2, 2) = ':\') then Result := '\\?\' + Path;
end;

function ReadText(const Path: String): String;
var
  Value: AnsiString;
begin
  Result := '';
  if FileExists(LongPath(Path)) and LoadStringFromFile(LongPath(Path), Value) then
    Result := Utf8Decode(Value);
end;

function GetFileAttributesW(Path: String): Cardinal;
  external 'GetFileAttributesW@kernel32.dll stdcall';

function ReadScalar(const Path: String): String;
var
  Value: AnsiString;
  Attributes: Cardinal;
  Stream: TFileStream;
  Count: Integer;
begin
  Attributes := GetFileAttributesW(LongPath(Path));
  if (Attributes = $FFFFFFFF) or ((Attributes and $410) <> 0) then
    RaiseException('Missing or invalid native AIRK projection: ' + Path);
  Stream := TFileStream.Create(LongPath(Path), fmOpenRead or fmShareDenyWrite);
  try
    SetLength(Value, 16385);
    Count := Stream.Read(Value, 16385);
  finally
    Stream.Free;
  end;
  if (Count < 1) or (Count > 16384) then
    RaiseException('Invalid native AIRK projection size: ' + Path);
  if Value[Count] <> #10 then
    RaiseException('Missing native AIRK projection terminator: ' + Path);
  SetLength(Value, Count - 1);
  Result := Utf8Decode(Value);
  if (Utf8Encode(Result) <> Value) or (Pos(#0, Result) > 0) then
    RaiseException('Invalid UTF-8 in native AIRK projection: ' + Path);
end;

function PlanScalar(const Name: String): String;
begin
  Result := ReadScalar(ReviewFolder + '\plan-' + Name + '.txt');
end;

function PlanFlag(const Name: String): Boolean;
var
  Value: String;
begin
  Value := PlanScalar(Name);
  if (Value <> 'true') and (Value <> 'false') then
    RaiseException('Invalid native AIRK review flag: ' + Name);
  Result := Value = 'true';
end;

{ Run airk's private setup role and return its exit code. }
function RunSetup(const Airk, Operation, Mode: String): Integer;
var
  Parameters: String;
begin
  Parameters := '__airk_role setup --operation "' + Operation + '"';
  if Mode <> '' then Parameters := Parameters + ' ' + Mode;
  if not Exec(Airk, Parameters, ExtractFileDir(Operation), SW_HIDE,
    ewWaitUntilTerminated, Result) then
    RaiseException('AIRK setup could not start: ' + SysErrorMessage(Result));
end;

function CompleteSetup(const Airk, Operation: String): Integer;
var
  Output: TExecOutput;
  I: Integer;
  Advisory: String;
begin
  if not ExecAndCaptureOutput(Airk, '__airk_role setup --operation "' + Operation + '"',
    ExtractFileDir(Operation), SW_HIDE, ewWaitUntilTerminated, Result, Output) then
    RaiseException('AIRK setup could not start: ' + SysErrorMessage(Result));
  if Result <> 0 then Exit;
  Advisory := 'A Windows job may stop AIRK when the program that started it closes, even with Keep running on.';
  for I := 0 to GetArrayLength(Output.StdErr) - 1 do begin
    if Output.StdErr[I] = 'airk: warning: ' + Advisory then begin
      ServiceStartAdvisory := Advisory;
      Log(Advisory);
      if not WizardSilent then WizardForm.StatusLabel.Caption := Advisory;
      Exit;
    end;
  end;
end;

function RecoveryDialogText(const Text: String): String;
begin
  Result := Text;
  if (Pos('/AIRKOPERATION=', Text) > 0) and (Pos('Press Ctrl+C', Text) = 0) then
    Result := Text + #13#10 + #13#10 + 'Press Ctrl+C to copy the whole dialog.';
end;

function SetupFailure(const Operation: String): String;
begin
  Result := Trim(ReadText(ExtractFileDir(Operation) + '\error.txt'));
  if Result = '' then Result := 'AIRK setup failed without a message.';
  Result := RecoveryDialogText(Result);
end;



{ Extract the setup image and its inventory for the steps that precede
  placement. The image is copied into the private setup folder and verified
  there, so the bytes that run are the bytes checked. }
function PreflightImage(const Operation: String): String;
begin
  Result := SetupPrivateFolder + '\airk-setup.exe';
  if not FileExists(ExpandConstant('{tmp}\airk-setup.exe')) then
    ExtractTemporaryFile('airk-setup.exe');
  if not FileExists(ExpandConstant('{tmp}\setup-payload-inventory.json')) then
    ExtractTemporaryFile('setup-payload-inventory.json');
  if not FileExists(Result) then
    if not FileCopy(ExpandConstant('{tmp}\airk-setup.exe'), Result, True) then
      RaiseException('AIRK could not stage its setup image.');
  if CompareText(GetSHA256OfFile(Result), '{#AirkBinarySHA}') <> 0 then
    RaiseException('The packaged AIRK service image changed; download the installer again.');
  if not FileExists(ExtractFileDir(Operation) + '\payload-inventory.json') then
    if not FileCopy(ExpandConstant('{tmp}\setup-payload-inventory.json'),
      ExtractFileDir(Operation) + '\payload-inventory.json', True) then
    RaiseException('AIRK could not stage its payload inventory.');
  if CompareText(GetSHA256OfFile(ExtractFileDir(Operation) + '\payload-inventory.json'), '{#AirkInventorySHA}') <> 0 then
    RaiseException('The retained payload inventory changed.');
end;

// Create the default root private when a chosen location uses it and it
// does not exist yet. An existing root is left as it is; setup checks it.
procedure PrepareDefaultRoot;
begin
  if DirExists(DefaultRoot) then Exit;
  if not (UnderDefaultRoot(RemoveBackslashUnlessRoot(ExpandConstant('{app}'))) or
    UnderDefaultRoot(DataRoot) or UnderDefaultRoot(CacheRoot)) then Exit;
  if not CreateDir(DefaultRoot) then
    RaiseException('AIRK could not create ' + DefaultRoot);
  RestrictToUser(DefaultRoot);
end;

function InstallLocations: String;
begin
  Result := LocationsJson(RemoveBackslashUnlessRoot(ExpandConstant('{app}')),
    DataRoot, CacheRoot);
end;

function OriginalUninstallRegistrationPresent: Boolean;
begin
  Result := RegKeyExists(HKCU, AppKey);
end;

function DefinitelyMissing(const Path: String): Boolean;
var
  Code: Integer;
begin
  Result := False;
  if GetFileAttributesW(Path) <> $FFFFFFFF then Exit;
  Code := DLLGetLastError;
  Result := (Code = 2) or (Code = 3);
end;

procedure ReadRetiredRegistration(const Operation: String);
var
  Folder: String;
begin
  Folder := ExtractFileDir(Operation);
  RetiredUninstaller := ReadText(Folder + '\retired-uninstaller.txt');
  RetiredRegistrationProgram := ReadText(Folder + '\retired-registration-program.txt');
end;

function RetiredRegistrationMatches: Boolean;
var
  ProgramPath, Command, QuietCommand, Expected, Image, Name: String;
  Subkeys: TArrayOfString;
begin
  Result := False;
  if (RetiredRegistrationProgram = '') or
    (CompareText(RetiredRegistrationProgram, RemoveBackslashUnlessRoot(ExpandConstant('{app}'))) <> 0) then Exit;
  if not RegQueryStringValue(HKCU, AppKey, 'Inno Setup: App Path', ProgramPath) or
    (CompareText(RemoveBackslashUnlessRoot(ProgramPath), RetiredRegistrationProgram) <> 0) then Exit;
  if not RegQueryStringValue(HKCU, AppKey, 'UninstallString', Command) or
    not RegQueryStringValue(HKCU, AppKey, 'QuietUninstallString', QuietCommand) or
    not RegGetSubkeyNames(HKCU, AppKey, Subkeys) or (GetArrayLength(Subkeys) <> 0) then Exit;
  if RetiredUninstaller <> '' then begin
    Expected := '"' + RetiredUninstaller + '"';
    Result := (Command = Expected) and (QuietCommand = Expected + ' /SILENT');
    Exit;
  end;
  { Native setup proved settlement, but all tracked wrapper files are gone.
    Accept only the stock, exact commands and a missing uninstaller here. }
  if (Length(Command) < 3) or (Command[1] <> '"') or
    (Command[Length(Command)] <> '"') or (QuietCommand <> Command + ' /SILENT') then Exit;
  Image := Copy(Command, 2, Length(Command) - 2);
  Name := Lowercase(ExtractFileName(Image));
  if (Length(Name) <> 12) or (Copy(Name, 1, 5) <> 'unins') or (Copy(Name, 9, 4) <> '.exe') then Exit;
  if (Pos(Name[6], '0123456789') = 0) or (Pos(Name[7], '0123456789') = 0) or
    (Pos(Name[8], '0123456789') = 0) then Exit;
  Result := (CompareText(Image, RetiredRegistrationProgram + '\' + Name) = 0) and
    DefinitelyMissing(Image);
end;

function DeleteRetiredRegistration: Boolean;
begin
  Result := RegDeleteKeyIncludingSubkeys(HKCU, AppKey);
end;

function PlacementRegistrationAllowed: Boolean;
var
  RegisteredProgram: String;
begin
  if PlacementKind = 'install' then begin
    Result := (not OriginalUninstallRegistrationPresent) or RetiredRegistrationMatches;
    Exit;
  end;
  { A resumed setup asks before the wizard has set the app constant. }
  Result := RegQueryStringValue(HKCU, AppKey, 'Inno Setup: App Path', RegisteredProgram) and
    (CompareText(RemoveBackslashUnlessRoot(RegisteredProgram),
      RemoveBackslashUnlessRoot(WizardDirValue)) = 0);
end;

{ Whether the person chose the folder, with an option or on the page. }
function DataChosen: Boolean;
begin
  Result := (ExpandConstant('{param:DATA|}') <> '') or (CompareText(DataRoot, InitialDataBase) <> 0);
end;

function CacheChosen: Boolean;
begin
  Result := (ExpandConstant('{param:CACHE|}') <> '') or (CompareText(CacheRoot, InitialCacheBase) <> 0);
end;

{ The base folders the person chose, for the first review. Setup follows the
  data of the last uninstall that kept it for a folder that nobody chose. }
function ChosenBases: String;
begin
  Result := '';
  if DataChosen then
    Result := ' --review-data-base ' + QuoteArgument(DataRoot) +
      ' --review-state-base ' + QuoteArgument(DataRoot);
  if CacheChosen then
    Result := Result + ' --review-cache-base ' + QuoteArgument(CacheRoot) +
      ' --review-logs-base ' + QuoteArgument(CacheRoot);
end;

{ The base folders that this page shows and nobody chose. Setup compares only a
  chosen folder with the folders of kept data. }
function UnchosenBases: String;
var
  Roles: String;
begin
  if not DataChosen then Roles := 'data,state';
  if not CacheChosen then begin
    if Roles <> '' then Roles := Roles + ',';
    Roles := Roles + 'cache,logs';
  end;
  Result := '';
  if Roles <> '' then Result := ' --review-unchosen-bases ' + Roles;
end;

{ The U13 disclosure: run setup --plan and load what it found. Returns False
  when the chosen locations cannot be used. }
function LoadPlan(var Text: String): Boolean;
var
  Operation, Flags, Storage, ProgramDir, Data, State, Cache, Logs: String;
begin
  ReviewId := NewOperationId;
  ReviewCreated := UnixMillis;
  ReviewFolder := NewOperationFolder(ReviewId);
  Operation := WriteOperationAt(ReviewFolder + '\operation-preview.json', ReviewId,
    'install', InstallLocations, '{#AirkInventorySHA}', 'keep', ReviewCreated,
    False, False, False, False);
  ReviewOperation := Operation;
  if RunSetup(PreflightImage(Operation), Operation, '--recovery-field matching-inno-request') <> 0 then
    RaiseException(SetupFailure(Operation));
  RecoveryOperation := ReadText(ExtractFileDir(Operation) + '\recovery-matching-inno-request.txt');
  if RecoveryOperation <> '' then begin
    NeedsAcknowledgement := False;
    Text := 'Setup will continue the previous AIRK operation using ' + RecoveryOperation;
    Result := True;
    Exit;
  end;
  Flags := '--plan --managed-placement-review --review-program-explicit';
  { Read this before the page shows other folders. }
  ReviewedUnchosen := UnchosenBases;
  if RunSetup(PreflightImage(Operation), Operation, Flags + ChosenBases) <> 0 then
    RaiseException(SetupFailure(Operation));
  ReviewedTransition := PlanScalar('transition');
  Storage := PlanScalar('storage');
  if ReviewedTransition = 'retain_trim' then begin
    if (DataRoot <> InitialDataBase) or (CacheRoot <> InitialCacheBase) or
       (ExpandConstant('{param:DATA|}') <> '') or (ExpandConstant('{param:CACHE|}') <> '') then
      RaiseException('Use the recorded storage locations to repair or update this AIRK installation.');
  end else begin
    if (ReviewedTransition <> 'fresh') and (ReviewedTransition <> 'predecessor_replacement') then
      RaiseException('Invalid native AIRK placement transition.');
    { Kept data already names all four folders. Everything else is reviewed
      again with the folders that this page shows. }
    if (Storage <> 'kept') and (Storage <> 'kept_reindex') then begin
      Flags := Flags + ' --review-data-base ' + QuoteArgument(DataRoot) +
        ' --review-state-base ' + QuoteArgument(DataRoot) +
        ' --review-cache-base ' + QuoteArgument(CacheRoot) +
        ' --review-logs-base ' + QuoteArgument(CacheRoot) + ReviewedUnchosen;
      if RunSetup(PreflightImage(Operation), Operation, Flags) <> 0 then
        RaiseException(SetupFailure(Operation));
      ReviewedTransition := PlanScalar('transition');
      if (ReviewedTransition <> 'fresh') and (ReviewedTransition <> 'predecessor_replacement') then
        RaiseException('The installed AIRK identity changed during review. Review the installation again.');
      Storage := PlanScalar('storage');
    end;
    ReviewedDataBase := PlanScalar('base-data');
    ReviewedStateBase := PlanScalar('base-state');
    ReviewedCacheBase := PlanScalar('base-cache');
    ReviewedLogsBase := PlanScalar('base-logs');
    if (Storage = 'kept') or (Storage = 'kept_reindex') then begin
      if ReviewedTransition <> 'fresh' then
        RaiseException('Invalid native AIRK storage choice.');
      { Show the kept folders. Another choice on this page starts empty. }
      DataPage.Values[0] := ReviewedDataBase;
      DataPage.Values[1] := ReviewedCacheBase;
      InitialDataBase := DataRoot;
      InitialCacheBase := CacheRoot;
    end else if Storage <> 'new' then
      RaiseException('Invalid native AIRK storage choice.');
  end;
  if PlanScalar('operation-id') <> ReviewId then
    RaiseException('Native AIRK review did not match the operation.');
  Text := ReadText(ExtractFileDir(Operation) + '\plan.txt');
  PlanAction := PlanScalar('action');
  if (PlanAction <> 'install') and (PlanAction <> 'reuse') and (PlanAction <> 'repair') and
     (PlanAction <> 'upgrade') and (PlanAction <> 'replace') then
    RaiseException('Invalid native AIRK setup action.');
  ReadRetiredRegistration(Operation);
  SettledPredecessor := ReadText(ExtractFileDir(Operation) + '\settled-predecessor.txt');
  NeedsAcknowledgement := PlanFlag('needs-predecessor-acknowledgement');
  Result := not PlanFlag('has-location-problems') and not PlanFlag('has-blockers');
  if not Result then Exit;
  PlacementKind := PlanScalar('kind');
  if (PlacementKind <> 'install') and (PlacementKind <> 'repair') and (PlacementKind <> 'upgrade') then
    RaiseException('Invalid AIRK setup placement kind.');
  ReviewedPrior := PlanScalar('prior-record-sha256');
  ProgramDir := PlanScalar('location-program');
  Data := PlanScalar('location-data');
  State := PlanScalar('location-state');
  Cache := PlanScalar('location-cache');
  Logs := PlanScalar('location-logs');
  if CompareText(ProgramDir, RemoveBackslashUnlessRoot(ExpandConstant('{app}'))) <> 0 then
    RaiseException('Native AIRK review selected a different program folder.');
  ReviewedLocations := FullLocationsJson(ProgramDir, Data, State, Cache, Logs);
  Text := Text + #13#10 + 'Program: ' + ProgramDir + #13#10 +
    'Index data: ' + Data + #13#10 + 'Service state: ' + State + #13#10 +
    'Cache: ' + Cache + #13#10 + 'Logs: ' + Logs + #13#10;
  ReviewedStorage := Storage;
  KeepsIndexes := (ReviewedTransition = 'retain_trim') or (Storage = 'kept');
  IndexesAgain := Storage = 'kept_reindex';
  if (SettledPredecessor <> '') and (PlacementKind <> 'install') then
    RaiseException('A settled earlier uninstall requires a fresh install plan.');
  if OriginalUninstallRegistrationPresent and RetiredRegistrationMatches then
    Text := Text + #13#10 + 'Setup will remove the verified retired AIRK entry from Windows Installed apps.';
  if (SettledPredecessor = '') and not PlacementRegistrationAllowed then begin
    if PlacementKind = 'install' then
      Text := Text + #13#10 + 'Finish the original Windows uninstall and its registration cleanup before installing again.'
    else
      Text := Text + #13#10 + 'The Windows uninstall registration does not match this setup plan. Finish any original removal or recover the registered installation, then retry.';
    Result := False;
  end;
end;

{ ---------- User PATH under an ownership receipt (reused from airk.iss) ---------- }

function UserPathEntry: String;
begin
  Result := ExpandConstant('{app}\bin');
  if (Pos(';', Result) > 0) or (Pos(#13, Result) > 0) or
     (Pos(#10, Result) > 0) then
    RaiseException('The AIRK bin directory cannot be represented in the user PATH.');
end;

function PathOwnerFile: String;
begin
  Result := ExpandConstant('{app}\user-path-owner.txt');
end;

function ReadUserPath(var HadValue: Boolean): String;
begin
  Result := '';
  HadValue := RegValueExists(HKCU, 'Environment', 'Path');
  if HadValue and (not RegQueryStringValue(HKCU, 'Environment', 'Path', Result)) then
    RaiseException('The user PATH is unreadable or is not a string value. It was preserved.');
  if (Length(Result) > 32767) or (Pos(#0, Result) > 0) or
     (Pos(#13, Result) > 0) or (Pos(#10, Result) > 0) then
    RaiseException('The user PATH exceeds its supported representation. It was preserved.');
end;

function PathParts(Value: String): TArrayOfString;
var
  At, Count: Integer;
begin
  SetArrayLength(Result, 0);
  repeat
    At := Pos(';', Value);
    Count := GetArrayLength(Result);
    SetArrayLength(Result, Count + 1);
    if At = 0 then begin
      Result[Count] := Value;
      Break;
    end;
    Result[Count] := Copy(Value, 1, At - 1);
    Delete(Value, 1, At);
  until False;
end;

function ComparablePathEntry(Value: String): String;
begin
  Result := Trim(Value);
  if Length(Result) >= 2 then
    if (Result[1] = '"') and (Result[Length(Result)] = '"') then
      Result := Copy(Result, 2, Length(Result) - 2);
  StringChangeEx(Result, '/', '\', True);
  while Length(Result) > 3 do begin
    if Result[Length(Result)] <> '\' then Break;
    Delete(Result, Length(Result), 1);
  end;
end;

function HasPathEntry(const Value, Entry: String): Boolean;
var
  Parts: TArrayOfString;
  I: Integer;
begin
  Result := False;
  Parts := PathParts(Value);
  for I := 0 to GetArrayLength(Parts) - 1 do
    if CompareText(ComparablePathEntry(Parts[I]), ComparablePathEntry(Entry)) = 0 then begin
      Result := True;
      Exit;
    end;
end;

function WithPathEntry(const Before, Entry: String): String;
begin
  Result := Entry;
  if Before <> '' then Result := Result + ';' + Before;
  if Length(Result) > 32767 then
    RaiseException('Adding AIRK would exceed the user PATH limit. Existing PATH was preserved.');
end;

function ReadPathOwner(var Lines: TArrayOfString): Boolean;
var
  Size: Int64;
begin
  Result := FileExists(PathOwnerFile);
  if not Result then Exit;
  if (not FileSize64(PathOwnerFile, Size)) or (Size > 262144) or
     (not LoadStringsFromFile(PathOwnerFile, Lines)) then
    RaiseException('The AIRK user PATH ownership receipt is unreadable. Existing PATH was preserved.');
  if GetArrayLength(Lines) <> 6 then
    RaiseException('The AIRK user PATH ownership receipt is incomplete. Existing PATH was preserved.');
  if (Lines[0] <> 'airk-user-path/1') or
     ((Lines[1] <> 'pending') and (Lines[1] <> 'owned')) or
     (CompareText(Lines[2], UserPathEntry) <> 0) or ((Lines[3] <> '0') and (Lines[3] <> '1')) or
     (Lines[5] <> WithPathEntry(Lines[4], Lines[2])) then
    RaiseException('The AIRK user PATH ownership receipt changed. Existing PATH was preserved.');
end;

procedure WriteUserPath(const Expected: String; ExpectedExists: Boolean;
  const After: String; DeleteEmpty: Boolean);
var
  Current: String;
  Exists: Boolean;
begin
  Current := ReadUserPath(Exists);
  if (Current <> Expected) or (Exists <> ExpectedExists) then
    RaiseException('The user PATH changed during AIRK setup. Retry after reviewing that change.');
  if DeleteEmpty and (After = '') then begin
    if not RegDeleteValue(HKCU, 'Environment', 'Path') then
      RaiseException('The owned AIRK user PATH entry could not be removed.');
  end else begin
    if not RegWriteStringValue(HKCU, 'Environment', 'Path', After) then
      RaiseException('The AIRK user PATH update could not be saved.');
  end;
  Current := ReadUserPath(Exists);
  if (Current <> After) or (Exists <> (not (DeleteEmpty and (After = '')))) then
    RaiseException('The AIRK user PATH update could not be verified.');
end;

procedure AddOwnedUserPath;
var
  Before, Entry: String;
  HadValue: Boolean;
  Lines: TArrayOfString;
begin
  Entry := UserPathEntry;
  Before := ReadUserPath(HadValue);
  if ReadPathOwner(Lines) then begin
    if Lines[1] = 'owned' then begin
      if HasPathEntry(Before, Entry) then Exit;
    end else if HadValue and (Before = Lines[5]) then begin
      { The exact pending result proves the previous PATH write finished. }
      Lines[1] := 'owned';
      if not SaveStringsToUTF8File(PathOwnerFile, Lines, False) then
        RaiseException('AIRK could not confirm ownership of its PATH update: ' + PathOwnerFile);
      Exit;
    end else if (Before <> Lines[4]) or (HadValue <> (Lines[3] = '1')) then
      RaiseException('An earlier AIRK PATH update was interrupted. Review ' + PathOwnerFile + ' and the user PATH.');
  end else if HasPathEntry(Before, Entry) then begin
    Log('The AIRK bin directory was already on the user PATH; no ownership was claimed.');
    Exit;
  end;
  SetArrayLength(Lines, 6);
  Lines[0] := 'airk-user-path/1';
  Lines[1] := 'pending';
  Lines[2] := Entry;
  if HadValue then Lines[3] := '1' else Lines[3] := '0';
  Lines[4] := Before;
  Lines[5] := WithPathEntry(Before, Entry);
  if not SaveStringsToUTF8File(PathOwnerFile, Lines, False) then
    RaiseException('AIRK could not record its PATH update intent. Existing PATH was preserved.');
  WriteUserPath(Before, HadValue, Lines[5], False);
  Lines[1] := 'owned';
  if not SaveStringsToUTF8File(PathOwnerFile, Lines, False) then
    RaiseException('AIRK could not confirm ownership of its PATH update. Its pending receipt was preserved.');
end;

procedure CheckOwnedUserPathRemoval;
var
  Lines, Parts: TArrayOfString;
  Before: String;
  HadValue: Boolean;
  I, ExactCount: Integer;
begin
  try
    if not ReadPathOwner(Lines) then Exit;
    Before := ReadUserPath(HadValue);
    if Lines[1] = 'pending' then begin
      if (Before = Lines[4]) and (HadValue = (Lines[3] = '1')) then Exit;
      if (not HadValue) or (Before <> Lines[5]) then
        RaiseException('The interrupted AIRK PATH update cannot be verified. Restore the recorded PATH or correct its ownership receipt.');
    end;
    Parts := PathParts(Before);
    ExactCount := 0;
    for I := 0 to GetArrayLength(Parts) - 1 do
      if Parts[I] = Lines[2] then ExactCount := ExactCount + 1;
    if ExactCount > 1 then
      RaiseException('The AIRK PATH entry is duplicated. Remove the duplicate entries and retry.');
  except
    RaiseException('AIRK could not verify user PATH ownership in ' + PathOwnerFile + ': ' + GetExceptionMessage);
  end;
end;

procedure RemoveOwnedUserPath;
var
  Lines, Parts: TArrayOfString;
  Before, After, Entry: String;
  HadValue: Boolean;
  I, ExactCount, Kept: Integer;
begin
  CheckOwnedUserPathRemoval;
  if not ReadPathOwner(Lines) then Exit;
  Entry := Lines[2];
  Before := ReadUserPath(HadValue);
  if Lines[1] = 'pending' then begin
    if (Before = Lines[4]) and (HadValue = (Lines[3] = '1')) then begin
      if not DeleteFile(PathOwnerFile) then
        RaiseException('AIRK could not retire the unapplied PATH receipt.');
      Exit;
    end;
    if (not HadValue) or (Before <> Lines[5]) then
      RaiseException('The interrupted AIRK PATH update cannot be verified.');
  end;
  Parts := PathParts(Before);
  After := '';
  ExactCount := 0;
  Kept := 0;
  for I := 0 to GetArrayLength(Parts) - 1 do begin
    if Parts[I] = Entry then ExactCount := ExactCount + 1
    else begin
      if Kept > 0 then After := After + ';';
      After := After + Parts[I];
      Kept := Kept + 1;
    end;
  end;
  if ExactCount = 0 then
    Log('The exact owned AIRK PATH entry is already absent; manually edited entries were preserved.')
  else begin
    if ExactCount <> 1 then
      RaiseException('The AIRK PATH entry is duplicated and ownership is ambiguous. Existing PATH was preserved.');
    WriteUserPath(Before, HadValue, After, (Lines[3] = '0') and (Kept = 0));
  end;
  if not DeleteFile(PathOwnerFile) then
    RaiseException('The AIRK PATH update completed, but its ownership receipt could not be retired.');
end;

procedure DiscardProjection;
begin
  if ProjectionOperation <> '' then
    DelTree(ExtractFileDir(ProjectionOperation), True, True, True);
  ProjectionOperation := '';
end;

{ Each producer gets a private nonce-scoped projection context. Copy original
  bytes only; this is not a new operation and never rewrites Core JSON. }
function PrivateProjectionOperation(const Operation: String): String;
var
  Folder, Inventory: String;
begin
  if ProjectionOperation = '' then begin
    Folder := SetupPrivateFolder + '\recovery-projection';
    if not CreateDir(Folder) then RaiseException('AIRK could not create its private recovery projection.');
    RestrictToUser(Folder);
    ProjectionOperation := Folder + '\operation-request.json';
    ProjectionOriginalSHA := GetSHA256OfFile(Operation);
    if not FileCopy(Operation, ProjectionOperation, True) then
      RaiseException('The original recovery request could not be retained for this producer.');
    if GetSHA256OfFile(ProjectionOperation) <> ProjectionOriginalSHA then
      RaiseException('The original recovery request changed while retaining its exact bytes.');
    Inventory := ExtractFileDir(Operation) + '\payload-inventory.json';
    if not FileCopy(Inventory, Folder + '\payload-inventory.json', True) then
      RaiseException('The original raw recovery inventory is missing; preserve the original recovery folder.');
    if GetSHA256OfFile(Inventory) <> GetSHA256OfFile(Folder + '\payload-inventory.json') then
      RaiseException('The original raw recovery inventory changed while copying.');
  end;
  if FileExists(Operation) and (GetSHA256OfFile(Operation) <> ProjectionOriginalSHA) then
    RaiseException('The original operation changed after recovery projection.');
  Result := ProjectionOperation;
end;

{ The native owner authenticates and projects each scalar; Pascal never decodes I4. }
function RecoveryField(const Operation, Name: String): String;
var
  Projection: String;
begin
  Projection := PrivateProjectionOperation(Operation);
  if RunSetup(PreflightImage(Operation), Projection, '--recovery-field ' + Name) <> 0 then
    RaiseException(SetupFailure(Projection));
  Result := ReadText(ExtractFileDir(Projection) + '\recovery-' + Name + '.txt');
end;

procedure AcquireWrapperLease(const Image, Operation: String);
var
  ResultCode: Cardinal;
  Projection: String;
begin
  if WrapperLease <> 0 then Exit;
  Projection := PrivateProjectionOperation(Operation);
  if RunSetup(Image, Projection, '--recovery-field wrapper-lock-handle') <> 0 then
    RaiseException(SetupFailure(Projection));
  WrapperLease := StrToInt64(ReadText(ExtractFileDir(Projection) + '\recovery-wrapper-lock-handle.txt'));
  if WrapperLease = 0 then RaiseException('Native wrapper lease handle is missing.');
  { A retry in the same window reviews again, under a new request. }
  if not IsUninstaller then DiscardProjection;
  { The one wait of this run. Native steps get only what it leaves. }
  WaitUntil := UnixMillis + ContentionMs;
  ResultCode := WaitForSingleObject(WrapperLease, ContentionMs);
  if (ResultCode <> 0) and (ResultCode <> 128) then begin
    CloseHandle(WrapperLease);
    WrapperLease := 0;
    RaiseException('installation_in_progress: Another AIRK installer is still working. ' +
      'Nothing was changed. Run Setup again after it finishes.');
  end;
end;

function WaitArgument: String;
begin
  Result := ' --wait-until ' + IntToStr(WaitUntil);
end;

procedure ReleaseWrapperLease;
begin
  if WrapperLease <> 0 then begin
    ReleaseMutex(WrapperLease);
    CloseHandle(WrapperLease);
    WrapperLease := 0;
  end;
end;

{ Give the caller the native result. The target is a new file, and it gets its
  name only when it is complete. True when no result was asked for. }
function DeliverResult: Boolean;
var
  Operation, Source, Partial: String;
begin
  Result := (ResultTarget = '') or ResultDelivered;
  if Result then Exit;
  Operation := SetupOperation;
  if Operation = '' then Operation := ReviewOperation;
  Source := ExtractFileDir(Operation) + '\installer-result.json';
  if (Operation <> '') and FileExists(Source) then begin
    Partial := ResultTarget + '.' + NewOperationId + '.partial';
    if CopyFileW(Source, Partial, True) then begin
      Result := MoveFileW(Partial, ResultTarget);
      if not Result then DeleteFile(Partial);
    end;
  end;
  ResultDelivered := Result;
  if not Result then Log('AIRK could not write its setup result to ' + ResultTarget);
end;

{ Record a failure that native setup did not see. Its result replaces nothing
  the caller already has. }
procedure ReportFailure(const Message: String);
var
  Operation: String;
begin
  { A run that stopped before approval has only its review. That review is not
    the result of this run. }
  Operation := SetupOperation;
  if Operation = '' then Operation := ReviewOperation;
  if (ResultTarget = '') or (Operation = '') then Exit;
  try
    if not SaveStringToFile(ExtractFileDir(Operation) + '\failure.txt', Utf8Encode(Message), False) or
      (RunSetup(PreflightImage(Operation), Operation, '--report-failure') <> 0) then
      Log('AIRK could not record this setup failure.');
  except
    Log('AIRK could not record this setup failure: ' + GetExceptionMessage);
  end;
end;

procedure DeletePrivateFolder;
begin
  if PrivateFolder = '' then Exit;
  { The folder name is short enough, but not every file in it. }
  if Copy(PrivateFolder, 2, 2) = ':\' then DelTree('\\?\' + PrivateFolder, True, True, True)
  else DelTree(PrivateFolder, True, True, True);
end;

{ End a run that changed nothing. Setup has no successful exit before
  installation, so this removes the run's own copies and exits directly. }
procedure FinishUnchanged(const Reason: String);
var
  Code: Cardinal;
begin
  Log(Reason);
  Code := 0;
  if not DeliverResult then Code := ResultUndeliveredExit;
  ReleaseWrapperLease;
  DeletePrivateFolder;
  DelTree(ExpandConstant('{tmp}'), True, True, True);
  ExitProcess(Code);
end;

{ Another installer finished this release first. Its healthy installation is
  used, in the place it chose. }
procedure UseFinishedInstallation(const Refusal: String);
var
  Found: String;
begin
  Found := Refusal;
  if Pos('setup_already_current: ', Found) <> 1 then Exit;
  Delete(Found, 1, Length('setup_already_current: '));
  if not WizardSilent then MsgBox(Found, mbInformation, MB_OK);
  FinishUnchanged(Found);
end;

function InstalledAlreadyText: String;
begin
  Result := 'AIRK Service {#AirkVersion} is already installed in ' + ExpandConstant('{app}') +
    ' and passed its check. Nothing was changed.';
end;

{ Compare what native setup offers now with what the caller approved earlier. }
function UnattendedRefusal(Usable: Boolean): String;
begin
  Result := '';
  if RecoveryOperation <> '' then PlanAction := 'resume';
  if ReviewOnly then FinishUnchanged('AIRK setup review finished. Nothing was changed.');
  if PlanAction = 'reuse' then begin
    if Usable and (ApprovedAction <> 'repair') then FinishUnchanged(InstalledAlreadyText);
  end else if (ApprovedAction <> '') and (ApprovedAction <> PlanAction) then
    Result := 'setup_action_changed: you approved ' + ApprovedAction + ', but setup now offers ' +
      PlanAction + '. Review setup again.';
end;

procedure LoadUnattendedChoices;
begin
  ReviewOnly := ExpandConstant('{param:AIRKREVIEW|0}') = '1';
  ApprovedAction := ExpandConstant('{param:AIRKAPPROVE|}');
  ResultTarget := ExpandConstant('{param:AIRKRESULT|}');
  if (ReviewOnly or (ApprovedAction <> '')) and not WizardSilent then
    RaiseException('Use /AIRKREVIEW and /AIRKAPPROVE with --silent.');
  if ReviewOnly and (ApprovedAction <> '') then
    RaiseException('Choose /AIRKREVIEW=1 or /AIRKAPPROVE.');
  if (ApprovedAction <> '') and (ApprovedAction <> 'install') and (ApprovedAction <> 'repair') and
     (ApprovedAction <> 'upgrade') and (ApprovedAction <> 'replace') and (ApprovedAction <> 'resume') then
    RaiseException('/AIRKAPPROVE needs install, repair, upgrade, replace or resume.');
  if ResultTarget = '' then Exit;
  if (ExtractFileDrive(ResultTarget) = '') or
     ((GetFileAttributesW(ExtractFileDir(ResultTarget)) and $80000410) <> $10) then
    RaiseException('/AIRKRESULT needs an absolute path in an existing folder that is not a link.');
  if not DefinitelyMissing(ResultTarget) then
    RaiseException('/AIRKRESULT needs a new file name. That name is already in use.');
end;

function SetupRecoveryInstruction(const Operation: String): String; forward;

procedure DeinitializeSetup;
begin
  if Admitted and not FinalizationSucceeded and
     not FileExists(ExtractFileDir(SetupOperation) + '\installer-result.json') then
    ReportFailure('Setup stopped before it finished. ' + SetupRecoveryInstruction(SetupOperation));
  DeliverResult;
  ReleaseWrapperLease;
  if not Admitted then DeletePrivateFolder;
end;

procedure DeinitializeUninstall;
begin
  ReleaseWrapperLease;
end;

function ShouldPlacePayload: Boolean;
begin
  Result := (RecoveryOperation = '') or RecoveryPlacement;
end;

{ What the native receipt says about the indexes. }
procedure ReadIndexOutcome(const Value: String);
begin
  if (Value <> 'true') and (Value <> 'false') and (Value <> 'reindex') and (Value <> 'reindex_refused') then
    RaiseException('Invalid native index retention observation.');
  KeepsIndexes := Value = 'true';
  IndexesAgain := (Value = 'reindex') or (Value = 'reindex_refused');
  IndexRefused := Value = 'reindex_refused';
end;

procedure ConfigureRecovery;
var
  Kind, Data, State, Cache, Logs, Value: String;
begin
  if (not FileExists(RecoveryOperation)) or (not FileExists(ExtractFileDir(RecoveryOperation) + '\payload-inventory.json')) then
    RaiseException('Preserve the complete original private recovery folder and request.');
  if RecoveryField(RecoveryOperation, 'requested-by') <> 'inno' then
    RaiseException('The original operation belongs to a different installer.');
  Kind := RecoveryField(RecoveryOperation, 'kind');
  if (Kind <> 'install') and (Kind <> 'repair') and (Kind <> 'upgrade') then
    RaiseException('Removal must resume through the original uninstaller.');
  PlacementKind := Kind;
  Value := RecoveryField(RecoveryOperation, 'keeps-indexes');
  ReadIndexOutcome(Value);
  Value := RecoveryField(RecoveryOperation, 'start');
  if (Value <> 'true') and (Value <> 'false') then RaiseException('Invalid native startup observation.');
  StartAfterSetup := Value = 'true';
  if RecoveryField(RecoveryOperation, 'inventory-sha256') <> '{#AirkInventorySHA}' then
    RaiseException('Recovery requires the exact original installer payload.');
  WizardForm.DirEdit.Text := RecoveryField(RecoveryOperation, 'program');
  Data := RecoveryField(RecoveryOperation, 'data');
  Cache := RecoveryField(RecoveryOperation, 'cache');
  State := RecoveryField(RecoveryOperation, 'state');
  Logs := RecoveryField(RecoveryOperation, 'logs');
  ReviewedLocations := FullLocationsJson(WizardForm.DirEdit.Text, Data, State, Cache, Logs);
  DataPage.Values[0] := Data;
  DataPage.Values[1] := Cache;
  Value := RecoveryField(RecoveryOperation, 'placement-required');
  if (Value <> 'true') and (Value <> 'false') then RaiseException('Invalid native recovery observation.');
  RecoveryPlacement := Value = 'true';
  if RecoveryPlacement and (Kind <> 'install') and not PlacementRegistrationAllowed then
    RaiseException('The Windows uninstall registration does not match the original program location.');
  Value := RecoveryField(RecoveryOperation, 'completion-required');
  if (Value <> 'true') and (Value <> 'false') then RaiseException('Invalid native completion observation.');
  RecoveryCompletion := Value = 'true';
  if RecoveryPlacement and (not RecoveryCompletion) then RaiseException('Native placement and completion observations conflict.');
end;

procedure LoadRecovery;
var
  I: Integer;
  Arg: String;
begin
  RecoveryOperation := ExpandConstant('{param:AIRKOPERATION|}');
  if RecoveryOperation = '' then Exit;
  for I := 1 to ParamCount do begin
    Arg := Uppercase(ParamStr(I));
    if (Pos('/DIR=', Arg) = 1) or (Pos('/DATA=', Arg) = 1) or
       (Pos('/CACHE=', Arg) = 1) or
       (Pos('/ACKNOWLEDGE-RESET', Arg) = 1) or (Pos('/CLIALIAS', Arg) = 1) or
       (Pos('/NOCLIALIAS', Arg) = 1) or (Pos('/AUTOCLIALIAS', Arg) = 1) or
       (Pos('/AIRKREVIEW', Arg) = 1) or (Pos('/AIRKAPPROVE', Arg) = 1) or
       (Pos('/SKIPPATHALIASCHECK', Arg) = 1) then
      RaiseException('/AIRKOPERATION resumes original locations and options; overrides are forbidden.');
  end;
  ConfigureRecovery;
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := ((WizardSilent or SkipPathAliasCheck or (PlacementKind <> 'install')) and (PageID = AliasPage.ID)) or
    ((RecoveryOperation <> '') and
     ((PageID = wpSelectDir) or (PageID = DataPage.ID) or (PageID = AliasPage.ID) or (PageID = DisclosurePage.ID)));
end;

{ ---------- Wizard: data locations and the U13 disclosure ---------- }

procedure AcknowledgeClicked(Sender: TObject);
begin
  WizardForm.NextButton.Enabled := (not NeedsAcknowledgement) or AcknowledgeBox.Checked;
end;

function AliasFlags: String;
var
  Name: String;
begin
  if SkipPathAliasCheck then begin
    Result := '';
    Exit;
  end;
  if WizardSilent then begin
    if AliasMode = 'none' then Result := '--no-cli-alias'
    else if AliasMode = 'auto' then Result := '--auto-cli-alias'
    else Result := '--cli-alias ' + QuoteArgument(AliasOption);
  end else begin
    Name := Trim(AliasPage.Values[0]);
    if Name = '' then Result := '--no-cli-alias'
    else Result := '--cli-alias ' + QuoteArgument(Name);
  end;
  if Result <> '--no-cli-alias' then
    Result := Result + ' --cli-alias-search-path ' + QuoteArgument(AliasOriginalPath);
end;

function ProbeAlias(const Flags: String): String;
var
  Operation: String;
begin
  Operation := ReviewOperation;
  if Operation = '' then RaiseException('Review the installation location before choosing an AIRK shortcut.');
  if RunSetup(PreflightImage(Operation), Operation, '--probe-cli-alias ' + Flags) <> 0 then
    RaiseException(SetupFailure(Operation));
  Result := Trim(ReadText(ExtractFileDir(Operation) + '\cli-alias-probe.txt'));
end;

function SkipAliasPathRequested: Boolean;
var
  I: Integer;
  Arg: String;
begin
  Result := False;
  for I := 1 to ParamCount do begin
    Arg := Uppercase(ParamStr(I));
    if Arg = '/SKIPPATHALIASCHECK' then Result := True
    else if Pos('/SKIPPATHALIASCHECK=', Arg) = 1 then
      RaiseException('Use /SKIPPATHALIASCHECK without a value.');
  end;
end;

procedure InitializeWizard;
begin
  LoadUnattendedChoices;
  DataPage := CreateInputDirPage(wpSelectDir, 'AIRK data locations',
    'Choose the parent folders for new AIRK storage.',
    'Choose folders that only your account uses. Setup creates new storage below trim in ' +
    'each parent and shows the exact folders in the plan. An in-place update uses the ' +
    'recorded folders.' + #13#10 + #13#10 +
    'If VS Code is open, update the AIRK extension to {#AirkVersion} or later first, or close ' +
    'VS Code. With an up-to-date extension, open VS Code windows release AIRK while setup ' +
    'runs and reconnect when it finishes; an older extension keeps AIRK in use or sets up ' +
    'the old AIRK again.',
    False, '');
  DataPage.Add('Parent folder for index data and service state');
  DataPage.Add('Parent folder for cache and logs');
  DataPage.Values[0] := ExpandConstant('{param:DATA|' +
    GetPreviousData('DataRoot', DefaultRoot) + '}');
  DataPage.Values[1] := ExpandConstant('{param:CACHE|' +
    GetPreviousData('CacheRoot', DefaultRoot) + '}');
  InitialDataBase := DataRoot;
  InitialCacheBase := CacheRoot;

  SkipPathAliasCheck := SkipAliasPathRequested;
  AliasOption := ExpandConstant('{param:CLIALIAS|}');
  if SkipPathAliasCheck and ((AliasOption <> '') or
      (ExpandConstant('{param:NOCLIALIAS|0}') <> '0') or
      (ExpandConstant('{param:AUTOCLIALIAS|0}') <> '0')) then
    RaiseException('Use /SKIPPATHALIASCHECK by itself among CLI alias options.');
  if not SkipPathAliasCheck then AliasOriginalPath := GetEnv('PATH');
  if ((AliasOption <> '') and ((ExpandConstant('{param:NOCLIALIAS|0}') <> '0') or
      (ExpandConstant('{param:AUTOCLIALIAS|0}') <> '0'))) or
      ((ExpandConstant('{param:NOCLIALIAS|0}') <> '0') and
      (ExpandConstant('{param:AUTOCLIALIAS|0}') <> '0')) then
    RaiseException('Choose only /CLIALIAS=name, /NOCLIALIAS=1 or /AUTOCLIALIAS=1.');
  AliasMode := 'named';
  if ExpandConstant('{param:NOCLIALIAS|0}') <> '0' then AliasMode := 'none'
  else if AliasOption = '' then AliasMode := 'auto';
  AliasPage := CreateInputQueryPage(DataPage.ID, 'CLI shortcut',
    'Choose an optional short command for airk.',
    'Setup checks existing commands before creating the shortcut. Choose another name ' +
    'if the command is already in use, or leave this empty for no shortcut. ' +
    'The canonical airk command is always available.');
  AliasPage.Add('Shortcut name (empty means no shortcut):', False);
  if AliasMode = 'none' then AliasPage.Values[0] := ''
  else if AliasMode = 'auto' then AliasPage.Values[0] := 'rk'
  else AliasPage.Values[0] := AliasOption;

  DisclosurePage := CreateCustomPage(AliasPage.ID, 'Review the installation plan',
    'Setup has not changed anything yet. Read what it will do, then click Next.');
  DisclosureMemo := TNewMemo.Create(DisclosurePage);
  DisclosureMemo.Parent := DisclosurePage.Surface;
  DisclosureMemo.ReadOnly := True;
  DisclosureMemo.ScrollBars := ssVertical;
  DisclosureMemo.WordWrap := True;
  DisclosureMemo.SetBounds(0, 0, DisclosurePage.SurfaceWidth,
    DisclosurePage.SurfaceHeight - ScaleY(40));
  AcknowledgeBox := TNewCheckBox.Create(DisclosurePage);
  AcknowledgeBox.Parent := DisclosurePage.Surface;
  AcknowledgeBox.Caption := 'I accept the removals and the loss of index data described above.';
  AcknowledgeBox.SetBounds(0, DisclosurePage.SurfaceHeight - ScaleY(30),
    DisclosurePage.SurfaceWidth, ScaleY(24));
  AcknowledgeBox.OnClick := @AcknowledgeClicked;

  PlacementKind := 'install';
  StartAfterSetup := True;
  PlanProgressPage := CreateOutputMarqueeProgressPage('Checking AIRK data locations',
    'Setup is checking the chosen folders and looking for earlier AIRK installations.');
  LoadRecovery;
end;

procedure RegisterPreviousData(PreviousDataKey: Integer);
begin
  if (RecoveryOperation = '') and (ReviewedTransition <> 'retain_trim') then begin
    SetPreviousData(PreviousDataKey, 'DataRoot', ReviewedDataBase);
    SetPreviousData(PreviousDataKey, 'CacheRoot', ReviewedCacheBase);
  end;
end;

{ Reuse closes Setup with nothing to confirm: nothing was started. }
procedure CancelButtonClick(CurPageID: Integer; var Cancel, Confirm: Boolean);
begin
  if LeaveUnchanged then Confirm := False;
end;

function ChooseReuse: Boolean;
begin
  Result := TaskDialogMsgBox('AIRK Service {#AirkVersion} is already installed',
    'Setup checked the installation in ' + ExpandConstant('{app}') + ' and found no damage.' + #13#10#13#10 +
    'Reuse changes nothing. Your locations, settings, indexes and shortcut stay as they are. ' +
    'Repair places the program files again.',
    mbInformation, MB_YESNO, ['&Reuse', 'Re&pair'], 0) = IDYES;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  Text: String;
begin
  Result := True;
  { Silent setup reviews the same plan in PrepareToInstall. }
  if WizardSilent then Exit;
  if CurPageID = AliasPage.ID then begin
    { Silent setup selects in Prepare; the preview below is interactive. }
    if SkipPathAliasCheck or (Trim(AliasPage.Values[0]) = '') then Exit;
    try
      Text := ProbeAlias(AliasFlags);
      if Text = 'collision' then begin
        Text := ProbeAlias('--auto-cli-alias --cli-alias-search-path ' + QuoteArgument(AliasOriginalPath));
        AliasPage.Values[0] := Text;
        MsgBox('That command is already in use. Suggested available shortcut: ' + Text +
          '. Review this name, choose another, or leave it empty for no shortcut.', mbInformation, MB_OK);
        Result := False;
      end else if (Text <> 'available') and (Text <> 'owned') then
        RaiseException('Invalid native shortcut probe result.');
    except
      MsgBox(GetExceptionMessage, mbError, MB_OK);
      Result := False;
    end;
    Exit;
  end;
  if CurPageID = DataPage.ID then begin
    try
      { Exec waits while processing window messages, so the marquee keeps
        moving during setup --plan. Hide runs before any message box. }
      PlanProgressPage.SetText('This can take a minute. Setup has not stopped.', '');
      PlanProgressPage.Show;
      try
        PlanProgressPage.Animate;
        Result := LoadPlan(Text);
        if Result and (RecoveryOperation <> '') then ConfigureRecovery;
      finally
        PlanProgressPage.Hide;
      end;
      if Result and (RecoveryOperation = '') and (PlanAction = 'reuse') and ChooseReuse then begin
        LeaveUnchanged := True;
        Result := False;
        WizardForm.Close;
        Exit;
      end;
      if not Result then begin
        MsgBox(RecoveryDialogText(Text + #13#10 + #13#10 + 'Resolve the items above, then click Next.'),
          mbError, MB_OK);
        Result := False;
        Exit;
      end;
      if NeedsAcknowledgement then begin
        DisclosurePage.Caption := 'Earlier AIRK installations';
        DisclosurePage.Description := 'Review what this installation changes before anything is changed.';
      end else begin
        DisclosurePage.Caption := 'Review the installation plan';
        DisclosurePage.Description := 'Setup has not changed anything yet. Read what it will do, then click Next.';
      end;
      DisclosureMemo.Text := Text;
      AcknowledgeBox.Checked := False;
      AcknowledgeBox.Visible := NeedsAcknowledgement;
    except
      MsgBox(GetExceptionMessage, mbError, MB_OK);
      Result := False;
    end;
  end;
end;

function SetupSucceeded: Boolean;
begin
  Result := FinalizationSucceeded and not FinalizationFailed and StartConfirmed;
end;

function GuidesFirstFolder: Boolean;
begin
  Result := not KeepsIndexes and not IndexesAgain and (RecoveryOperation = '') and
    ((PlacementKind = 'install') or (ReviewedTransition = 'predecessor_replacement'));
end;

function ManagementLaunchDescription(Param: String): String;
begin
  if GuidesFirstFolder then
    Result := 'Open AIRK Management to add your first folder'
  else
    Result := 'Open AIRK Management';
end;

function InstalledAlias: String;
var
  Note, Prefix: String;
  Start, Last, I: Integer;
begin
  Result := '';
  Note := ReadText(ExpandConstant('{app}\airkctl-aliases.txt'));
  Prefix := #10 + 'Selected alias: ';
  Start := Pos(Prefix, Note);
  if Start = 0 then Exit;
  Note := Copy(Note, Start + Length(Prefix), 64);
  Last := Pos(#10, Note);
  if Last = 0 then Exit;
  Note := Trim(Copy(Note, 1, Last - 1));
  if (Note = '') or (Note = 'none') then Exit;
  for I := 1 to Length(Note) do
    if Pos(Note[I], 'abcdefghijklmnopqrstuvwxyz0123456789_-') = 0 then Exit;
  Result := Note;
end;

function FinishText(const ServiceReady, PreservedIndexes, OldFormats, Refused, FirstFolder, PathAvailable: Boolean;
  const Alias: String): String;
begin
  Result := 'AIRK Service is installed';
  if ServiceReady then Result := Result + ' and running';
  Result := Result + '.';
  if PreservedIndexes then
    Result := Result + #13#10 + 'Your indexes and settings were kept.'
  else if Refused then
    Result := Result + #13#10 + 'Your folders and settings were kept. ' +
      'AIRK could not queue a new index for every folder whose index has an older format. ' +
      'Rebuild those indexes in AIRK Management.'
  else if OldFormats then
    Result := Result + #13#10 + 'Your folders and settings were kept. ' +
      'AIRK indexes the folders whose index has an older format again.'
  else if FirstFolder and ServiceReady then
    Result := Result + #13#10#13#10 +
      'Add a folder to index in AIRK Management, then search it in the Workbench. ' +
      'For VS Code, add the AIRK extension. It reuses this installation.';
  if PathAvailable then begin
    Result := Result + #13#10#13#10 + 'Open a new terminal to use airk';
    if Alias <> '' then Result := Result + ' or ' + Alias;
    Result := Result + '.';
  end;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if CurPageID = DisclosurePage.ID then
    AcknowledgeClicked(nil);
  if CurPageID = wpFinished then begin
    if FinalizationFailed then begin
      WizardForm.FinishedHeadingLabel.Caption := 'AIRK setup needs recovery';
      WizardForm.FinishedLabel.Caption := FinalizationError;
    end else begin
      WizardForm.FinishedLabel.Caption := FinishText(StartConfirmed, KeepsIndexes,
        IndexesAgain, IndexRefused, GuidesFirstFolder, CommandPathAvailable, InstalledAlias) + #13#10;
      if StaysStopped then
        WizardForm.FinishedLabel.Caption := WizardForm.FinishedLabel.Caption + #13#10 +
          'AIRK stays stopped, as you chose. To start it, run airk service start.' + #13#10;
      if ServiceStartAdvisory <> '' then
        WizardForm.FinishedLabel.Caption := WizardForm.FinishedLabel.Caption + #13#10 + ServiceStartAdvisory;
      WizardForm.IncTopDecHeight(WizardForm.RunList, WizardForm.AdjustLabelHeight(WizardForm.FinishedLabel));
    end;
  end;
end;

{ Unattended installs take the same choices as arguments (section 9.1):
  /DIR=, /DATA=, /CACHE=, and /ACKNOWLEDGE-RESET=1 when Setup discloses
  earlier installations for removal. Setup accepts that flag at any time. The
  flag deletes no kept data. The local service is plain HTTP on
  127.0.0.1, so there is no certificate trust to ask for. }
function Acknowledged: Boolean;
begin
  if WizardSilent then
    Result := ExpandConstant('{param:ACKNOWLEDGE-RESET|0}') = '1'
  else
    Result := (not NeedsAcknowledgement) or AcknowledgeBox.Checked;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Text, AliasArguments, ReviewArguments: String;
  FreshInstall, Usable: Boolean;
begin
  Result := '';
  try
    if WizardSilent and (RecoveryOperation = '') then begin
      Usable := LoadPlan(Text);
      Result := UnattendedRefusal(Usable);
      if (Result = '') and not Usable then Result := Text;
      if Result <> '' then Exit;
      if RecoveryOperation <> '' then ConfigureRecovery;
    end;
    if RecoveryOperation <> '' then begin
      SetupOperation := RecoveryOperation;
      Admitted := True;
      AcquireWrapperLease(PreflightImage(SetupOperation), SetupOperation);
      if RecoveryPlacement then
        if RunSetup(PreflightImage(SetupOperation), SetupOperation, '--prepare' + WaitArgument) <> 0 then
          Result := SetupFailure(SetupOperation);
      Exit;
    end;
    if NeedsAcknowledgement and not Acknowledged then begin
      Result := 'predecessor_acknowledgement_required: confirm the disclosed AIRK cleanup in Setup or pass /ACKNOWLEDGE-RESET=1.';
      if WizardSilent then Result := Text + #13#10 + Result;
      Exit;
    end;
    FreshInstall := PlacementKind = 'install';
    SetupOperation := WriteOperationAt(ReviewFolder + '\operation.json', ReviewId,
      PlacementKind, ReviewedLocations, '{#AirkInventorySHA}', 'keep', ReviewCreated,
      FreshInstall and Acknowledged, False, True, True);
    ReviewArguments := ' --review-transition ' + QuoteArgument(ReviewedTransition) +
      ' --review-prior-record-sha256 ' + QuoteArgument(ReviewedPrior);
    if ReviewedTransition <> 'retain_trim' then
      ReviewArguments := ReviewArguments + ' --review-data-base ' + QuoteArgument(ReviewedDataBase) +
        ' --review-state-base ' + QuoteArgument(ReviewedStateBase) +
        ' --review-cache-base ' + QuoteArgument(ReviewedCacheBase) +
        ' --review-logs-base ' + QuoteArgument(ReviewedLogsBase) + ReviewedUnchosen;
    { Decide under the lease whether the reviewed action still applies. This
      comes before every check that would refuse another installer's work. }
    AcquireWrapperLease(PreflightImage(SetupOperation), SetupOperation);
    if RunSetup(PreflightImage(SetupOperation), SetupOperation, '--confirm-review' + WaitArgument + ReviewArguments) <> 0 then begin
      Result := SetupFailure(SetupOperation);
      UseFinishedInstallation(Result);
      Exit;
    end;
    if not (FreshInstall and (SettledPredecessor <> '')) and not PlacementRegistrationAllowed then begin
      if FreshInstall then
        RaiseException('Finish the original Windows uninstall and its registration cleanup before installing again.');
      RaiseException('The Windows uninstall registration does not match this setup plan.');
    end;
    Admitted := True;
    PrepareDefaultRoot;
    if FreshInstall and (SettledPredecessor <> '') then begin
      if not SaveStringToFile(ExtractFileDir(SetupOperation) + '\settled-predecessor.txt',
        Utf8Encode(SettledPredecessor), False) then
        RaiseException('AIRK could not save the reviewed identity of the earlier uninstall.');
      { Archive the record of the settled original uninstall. Its data stays. }
      if RunSetup(PreflightImage(SetupOperation), SetupOperation, '--retire-predecessor' + WaitArgument) <> 0 then begin
        Result := SetupFailure(SetupOperation);
        Exit;
      end;
    end;
    if (SettledPredecessor <> '') and OriginalUninstallRegistrationPresent then begin
      Result := 'Finish the original Windows uninstall and its registration cleanup before installing again.';
      Exit;
    end;
    if FreshInstall and OriginalUninstallRegistrationPresent then begin
      { Confirm the settled native proof again under the wrapper lease. }
      if RunSetup(PreflightImage(SetupOperation), ReviewOperation,
        '--plan --managed-placement-review --review-program-explicit --review-data-base ' + QuoteArgument(ReviewedDataBase) +
        ' --review-state-base ' + QuoteArgument(ReviewedStateBase) +
        ' --review-cache-base ' + QuoteArgument(ReviewedCacheBase) +
        ' --review-logs-base ' + QuoteArgument(ReviewedLogsBase) + ReviewedUnchosen) <> 0 then
        RaiseException(SetupFailure(ReviewOperation));
      if PlanFlag('has-location-problems') or PlanFlag('has-blockers') or
         (PlanScalar('storage') <> ReviewedStorage) or
         (PlanScalar('transition') <> ReviewedTransition) or
         (PlanScalar('prior-record-sha256') <> ReviewedPrior) or
         (FullLocationsJson(PlanScalar('location-program'), PlanScalar('location-data'),
           PlanScalar('location-state'), PlanScalar('location-cache'), PlanScalar('location-logs')) <> ReviewedLocations) then
        RaiseException('The AIRK installation changed. Review setup again.');
      ReadRetiredRegistration(SetupOperation);
      if not RetiredRegistrationMatches then
        RaiseException('The Windows AIRK uninstall entry does not match the verified retired uninstaller.');
      if not DeleteRetiredRegistration then
        RaiseException('Setup could not remove the verified retired AIRK entry from Windows Installed apps.');
      Log('Setup removed the verified retired AIRK entry from Windows Installed apps.');
    end;
    { Retirement and the drain run before any file is replaced (section 9.6). }
    AliasArguments := '';
    if FreshInstall then AliasArguments := AliasFlags;
    if AliasArguments <> '' then AliasArguments := ' ' + AliasArguments;
    if RunSetup(PreflightImage(SetupOperation), SetupOperation, '--prepare' + WaitArgument +
      ReviewArguments + AliasArguments) <> 0 then begin
      Result := SetupFailure(SetupOperation);
      UseFinishedInstallation(Result);
    end;
  except
    Result := GetExceptionMessage;
    ReportFailure(Result);
  end;
end;

function InstalledBinary(const Relative, Expected: String): String;
begin
  Result := ExpandConstant('{app}\' + Relative);
  if (not FileExists(Result)) or (CompareText(GetSHA256OfFile(Result), Expected) <> 0) then
    RaiseException('The installed ' + Relative + ' changed; its files were preserved.');
end;

{ Recognize the compact native hook report. The setup log records only
  whether cleanup was incomplete and the exit code. }
function HookRemovalComplete(Code: Integer; const Output: TExecOutput): Boolean;
var
  Report, Suffix: String;
begin
  Result := False;
  if (Code <> 0) or Output.Error or (GetArrayLength(Output.StdOut) <> 1) then Exit;
  Report := Trim(Output.StdOut[0]);
  { Match the compact outer report in sorted or insertion order. }
  if Pos('{"action":"remove-all","clients":[', Report) = 1 then
    Suffix := '],"schema":1}'
  else if Pos('{"schema":1,"action":"remove-all","clients":[', Report) = 1 then
    Suffix := ']}'
  else Exit;
  Result := (Copy(Report, Length(Report) - Length(Suffix) + 1, Length(Suffix)) = Suffix) and
    (Pos('"skipped":', Report) = 0);
end;

procedure RemoveAgentHooks;
var
  Code: Integer;
  Output: TExecOutput;
begin
  try
    if not ExecAndCaptureOutput(InstalledBinary('bin\airk.exe', '{#AirkCtlBinarySHA}'),
      'agents hooks remove-all --output json', '', SW_HIDE,
      ewWaitUntilTerminated, Code, Output) then begin
      Log('AIRK could not start agent hook removal.');
      Exit;
    end;
    if not HookRemovalComplete(Code, Output) then
      Log('AIRK could not remove every agent hook entry (exit ' + IntToStr(Code) + ').');
  except
    Log('AIRK could not capture the hook removal report.');
  end;
end;

function IsRecoveryFolder(const Rec: TFindRec; const Prefix: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  if (Rec.Attributes and $410) <> $10 then Exit;
  if (Length(Rec.Name) <> Length(Prefix) + 32) or
    (Copy(Rec.Name, 1, Length(Prefix)) <> Prefix) then Exit;
  for I := Length(Prefix) + 1 to Length(Rec.Name) do
    if Pos(Rec.Name[I], '0123456789abcdef') = 0 then Exit;
  Result := True;
end;

function MatchesUninstallDigest(const Path, Digest: String): Boolean;
begin
  Result := False;
  if FileExists(Path) then begin
    try
      Result := CompareText(GetSHA256OfFile(Path), Digest) = 0;
    except
      Log('AIRK could not read a candidate recovery file at ' + Path);
    end;
  end;
end;

function FindRetainedUninstallInventory(const Root: String): String;
var
  Child: TFindRec;
  Inventory: String;
  Count: Integer;
begin
  Result := '';
  Count := 0;
  if not FindFirst(Root + '\airk-setup-*', Child) then Exit;
  try
    repeat
      Count := Count + 1;
      if Count > 8192 then Exit;
      if IsRecoveryFolder(Child, 'airk-setup-') then begin
        Inventory := Root + '\' + Child.Name + '\payload-inventory.json';
        if MatchesUninstallDigest(Inventory, '{#AirkInventorySHA}') then begin
          Result := Inventory;
          Exit;
        end;
      end;
    until not FindNext(Child);
  finally
    FindClose(Child);
  end;
end;

function FindRetainedUninstallSource: String;
var
  Outer: TFindRec;
  Local, Root, Image: String;
  Count: Integer;
begin
  Result := '';
  Local := ExpandConstant('{localappdata}');
  Count := 0;
  if not FindFirst(Local + '\airk-setup-recovery-*', Outer) then Exit;
  try
    repeat
      Count := Count + 1;
      if Count > 8192 then Exit;
      if IsRecoveryFolder(Outer, 'airk-setup-recovery-') then begin
        Root := Local + '\' + Outer.Name;
        Image := Root + '\airk-setup.exe';
        if MatchesUninstallDigest(Image, '{#AirkBinarySHA}') then begin
          RetainedUninstallInventory := FindRetainedUninstallInventory(Root);
          if RetainedUninstallInventory <> '' then begin
            Result := Image;
            Exit;
          end;
        end;
      end;
    until not FindNext(Outer);
  finally
    FindClose(Outer);
  end;
end;

function UninstallSourceImage: String;
begin
  RetainedUninstallInventory := '';
  Result := ExpandConstant('{param:AIRKRECOVERYIMAGE|}');
  if ExpandConstant('{param:AIRKOPERATION|}') = '' then begin
    Result := ExpandConstant('{app}\service\airksvc.exe');
    if DefinitelyMissing(Result) then
      Result := FindRetainedUninstallSource
    else
      Result := InstalledBinary('service\airksvc.exe', '{#AirkBinarySHA}');
  end else if Result = '' then
    Result := InstalledBinary('service\airksvc.exe', '{#AirkBinarySHA}');
  if (Result = '') or not MatchesUninstallDigest(Result, '{#AirkBinarySHA}') then
    RaiseException('The exact verified retained removal image is missing or changed; preserve the original recovery folder.');
end;

{ Uninstall cannot extract setup-only resources. Retain the installed verified
  image outside the tracked program before native removal begins. }
function RetainedInstalledImage(const Operation: String): String;
var
  Source, Inventory, SourceInventory: String;
begin
  Source := UninstallSourceImage;
  Result := SetupPrivateFolder + '\airk-setup.exe';
  if not FileCopy(Source, Result, True) then
    RaiseException('AIRK could not retain its verified uninstall image.');
  if CompareText(GetSHA256OfFile(Result), '{#AirkBinarySHA}') <> 0 then
    RaiseException('The retained uninstall image changed.');
  Inventory := ExtractFileDir(Operation) + '\payload-inventory.json';
  if not FileExists(Inventory) then begin
    SourceInventory := RetainedUninstallInventory;
    if SourceInventory = '' then SourceInventory := ExpandConstant('{app}\payload-inventory.json');
    if (not FileExists(SourceInventory)) or
      (CompareText(GetSHA256OfFile(SourceInventory), '{#AirkInventorySHA}') <> 0) then
      RaiseException('The original uninstall inventory is missing or changed; preserve the original recovery folder.');
    if not FileCopy(SourceInventory, Inventory, True) then
      RaiseException('AIRK could not retain its original uninstall inventory.');
  end;
  if CompareText(GetSHA256OfFile(Inventory), '{#AirkInventorySHA}') <> 0 then
    RaiseException('The retained original uninstall inventory changed.');
end;

function ReadSetupNotice(const Path: String): String;
var
  Stream: TFileStream;
  Bytes: AnsiString;
  Count: Integer;
begin
  Result := '';
  try
    Stream := TFileStream.Create(Path, fmOpenRead or fmShareDenyWrite);
    try
      SetLength(Bytes, SetupNoticeByteLimit + 1);
      Count := Stream.Read(Bytes, SetupNoticeByteLimit + 1);
      if (Count <= 0) or (Count > SetupNoticeByteLimit) then Exit;
      SetLength(Bytes, Count);
      Result := Utf8Decode(Bytes);
      StringChangeEx(Result, #13#10, #10, True);
      StringChangeEx(Result, #10, #13#10, True);
      if Length(Result) > SetupNoticeTextLimit then Result := '';
    finally
      Stream.Free;
    end;
  except
    Result := '';
  end;
end;

procedure GetNoticeBounds(const Work: TNoticeRect; DesiredWidth, DesiredHeight: Integer;
  var Left, Top, Width, Height: Integer);
begin
  Width := DesiredWidth;
  Height := DesiredHeight;
  if Width > Work.Right - Work.Left then Width := Work.Right - Work.Left;
  if Height > Work.Bottom - Work.Top then Height := Work.Bottom - Work.Top;
  Left := Work.Left + (Work.Right - Work.Left - Width) div 2;
  Top := Work.Top + (Work.Bottom - Work.Top - Height) div 2;
end;

procedure OpenLeftoverReport(Sender: TObject);
var
  Code: Integer;
begin
  if not ShellExec('open', TNewButton(Sender).Hint, '', '', SW_SHOWNORMAL, ewNoWait, Code) then
    MsgBox('Windows could not open leftovers.txt beside the retained setup request.',
      mbInformation, MB_OK);
end;

function ShowSetupNotice(const Caption, Notice, ReportPath: String): Boolean;
var
  Info: TNoticeMonitorInfo;
  NoticeParent: HWND;
  Left, Top, Width, Height, MinWidth, MinHeight: Integer;
  Form: TSetupForm;
  Memo: TNewMemo;
  OKButton, ReportButton: TNewButton;
begin
  Result := False;
  { MONITORINFO is 40 bytes on both Windows architectures. }
  Info.Size := 40;
  if IsUninstaller then NoticeParent := UninstallProgressForm.Handle
  else NoticeParent := WizardForm.Handle;
  if not GetMonitorInfoW(MonitorFromWindow(NoticeParent, MONITOR_DEFAULTTONEAREST), Info) then Exit;

  { ISCC 6.7.1 takes the initial client size, then initializes font scaling. }
  Form := CreateCustomForm(480, 300, True, True);
  try
    Form.Caption := Caption;
    Form.BorderStyle := bsSizeable;
    Form.BorderIcons := [biSystemMenu];
    Form.Position := poDesigned;
    Form.CenterOnShow := False;
    GetNoticeBounds(Info.Work, Form.Width, Form.Height, Left, Top, Width, Height);
    MinWidth := Form.Width - Form.ClientWidth + ScaleX(300);
    MinHeight := Form.Height - Form.ClientHeight + ScaleY(140);
    if (Width < MinWidth) or (Height < MinHeight) then Exit;
    Form.Constraints.MinWidth := MinWidth;
    Form.Constraints.MinHeight := MinHeight;
    Form.Constraints.MaxWidth := Info.Work.Right - Info.Work.Left;
    Form.Constraints.MaxHeight := Info.Work.Bottom - Info.Work.Top;
    Form.SetBounds(Left, Top, Width, Height);

    Memo := TNewMemo.Create(Form);
    Memo.Parent := Form;
    Memo.SetBounds(ScaleX(12), ScaleY(12), Form.ClientWidth - ScaleX(24),
      Form.ClientHeight - ScaleY(56));
    Memo.Anchors := [akLeft, akTop, akRight, akBottom];
    Memo.ReadOnly := True;
    Memo.ScrollBars := ssVertical;
    Memo.WordWrap := True;
    Memo.Text := Copy(Notice, 1, SetupNoticeTextLimit);

    OKButton := TNewButton.Create(Form);
    OKButton.Parent := Form;
    OKButton.Caption := 'OK';
    OKButton.SetBounds(Form.ClientWidth - ScaleX(92), Form.ClientHeight - ScaleY(36),
      ScaleX(80), ScaleY(24));
    OKButton.Anchors := [akRight, akBottom];
    OKButton.Default := True;
    OKButton.Cancel := True;
    OKButton.ModalResult := mrOk;

    if Caption = 'AIRK setup leftovers' then begin
      ReportButton := TNewButton.Create(Form);
      ReportButton.Parent := Form;
      ReportButton.Caption := 'Open full report';
      ReportButton.SetBounds(ScaleX(12), OKButton.Top, ScaleX(136), ScaleY(24));
      ReportButton.Anchors := [akLeft, akBottom];
      ReportButton.Enabled := ReportPath <> '';
      ReportButton.Hint := ReportPath;
      ReportButton.OnClick := @OpenLeftoverReport;
    end;

    Form.ActiveControl := Memo;
    Form.ShowModal;
    Result := True;
  finally
    Form.Free;
  end;
end;

procedure ShowSetupLeftovers(const Operation: String);
var
  Folder, Summary, SummaryPath, ReportPath: String;
begin
  Folder := ExtractFileDir(Operation);
  SummaryPath := Folder + '\leftovers-summary.txt';
  ReportPath := Folder + '\leftovers.txt';
  if not FileExists(ReportPath) then ReportPath := '';
  Summary := ReadSetupNotice(SummaryPath);
  if Summary = '' then begin
    if (ReportPath = '') and (not FileExists(SummaryPath)) then Exit;
    Summary := 'The AIRK leftover summary is unavailable. See leftovers.txt beside the retained setup request if the report is available.';
  end;
  if Pos('AIRK could not write leftovers.txt.', Summary) = 1 then ReportPath := '';
  if not ShowSetupNotice('AIRK setup leftovers', Summary, ReportPath) then
    MsgBox('The AIRK leftover summary could not be displayed. See leftovers.txt beside the retained setup request if the report is available.',
      mbInformation, MB_OK);
end;

function SetupCompletionFailure(const Operation: String): String;
begin
  Result := Trim(ReadSetupNotice(ExtractFileDir(Operation) + '\error.txt'));
  if Result = '' then
    Result := 'Setup details are unavailable. See leftovers.txt beside the retained setup request if the report is available.';
end;

function CommandOnUserPath: Boolean;
var
  PathExists: Boolean;
begin
  Result := HasPathEntry(ReadUserPath(PathExists), UserPathEntry);
end;

procedure RetirePreviousManagementShortcut;
var
  Previous: String;
  Shell, Shortcut: Variant;
begin
  { A previous installation can leave its icon after Keep or an in-place
    update. Remove it only when its target, arguments and description
    match the old Inno shortcut for this program folder. }
  Previous := ExpandConstant('{userprograms}\AIRK Admin.lnk');
  if not FileExists(Previous) then Exit;
  try
    Shell := CreateOleObject('WScript.Shell');
    Shortcut := Shell.CreateShortcut(Previous);
    if (CompareText(Shortcut.TargetPath, ExpandConstant('{app}\bin\airk.exe')) = 0) and
      (Shortcut.Arguments = 'open') and
      (Shortcut.Description = 'Open the AIRK admin pages in your browser') then
      if not DeleteFile(Previous) then
        Log('The earlier AIRK shortcut could not be removed.');
  except
    Log('The earlier AIRK shortcut could not be reviewed.');
  end;
end;

function SetupRecoveryInstruction(const Operation: String): String;
var
  Original: String;
begin
  Original := ExtractFileDir(Operation) + '\operation-request.json';
  if not FileExists(Original) then Original := Operation;
  if FileExists(Original) then
    Result := 'Resume this exact installer with /SILENT /AIRKOPERATION="' + Original + '". Use the original locations and options.'
  else
    Result := 'Run the same Windows installer again to continue saved setup.';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then begin
    try
      InstalledBinary('bin\airk.exe', '{#AirkCtlBinarySHA}');
      { The same operation and retained image complete after placed-image checks. }
      InstalledBinary('service\airksvc.exe', '{#AirkBinarySHA}');
      if (RecoveryOperation = '') or RecoveryCompletion then begin
        if StartAfterSetup and not WizardSilent then
          WizardForm.StatusLabel.Caption := 'Finishing setup and checking whether AIRK Service is ready...';
        if CompleteSetup(PreflightImage(SetupOperation), SetupOperation) <> 0 then
          RaiseException('AIRK Service files are installed, but setup did not complete:' + #13#10 +
            SetupCompletionFailure(SetupOperation));
      end;
      { A closed native receipt can be resumed before Inno seals the operation. }
      StaysStopped := FileExists(ExtractFileDir(SetupOperation) + '\stays-stopped.txt');
      StartConfirmed := StartAfterSetup and not StaysStopped;
      { Only now is it known whether AIRK accepted every new index. }
      if IndexesAgain then ReadIndexOutcome(RecoveryField(SetupOperation, 'keeps-indexes'));
      AddOwnedUserPath;
      CommandPathAvailable := CommandOnUserPath;
      { Inno has finalized and closed both uninstaller files before ssPostInstall. }
      if RunSetup(PreflightImage(SetupOperation),
        ExtractFileDir(SetupOperation) + '\operation-request.json', '--seal-inno') <> 0 then
        RaiseException('AIRK Service is installed, but its verified removal handoff could not be retained:' + #13#10 +
          SetupFailure(SetupOperation));
      if not SaveStringToFile(SetupPrivateFolder + '\wrapper-outcome.txt',
        Utf8Encode('complete' + #10 + 'operation_sha256=' + GetSHA256OfFile(ExtractFileDir(SetupOperation) + '\operation-request.json') + #10), False) then
        RaiseException('AIRK could not retain its wrapper completion diagnostic.');
      RetirePreviousManagementShortcut;
      FinalizationSucceeded := True;
      { The last required step is done, so the result can say so. }
      if ResultTarget <> '' then
        ResultUndelivered := (RunSetup(PreflightImage(SetupOperation),
          ExtractFileDir(SetupOperation) + '\operation-request.json', '--report-complete') <> 0) or
          not DeliverResult;
      if ResultUndelivered then begin
        Log('AIRK Service setup finished, but its result could not be written to ' + ResultTarget);
        if not WizardSilent then
          MsgBox('AIRK Service setup finished, but its result could not be written to ' + ResultTarget,
            mbError, MB_OK);
      end;
      if not WizardSilent then begin
        try
          ShowSetupLeftovers(SetupOperation);
        except
          Log('AIRK could not show its setup leftovers: ' + GetExceptionMessage);
          MsgBox('The AIRK leftover summary could not be displayed. See leftovers.txt beside the retained setup request if the report is available.',
            mbInformation, MB_OK);
        end;
      end;
    except
      FinalizationFailed := True;
      FinalizationError := GetExceptionMessage + #13#10 + #13#10 +
        SetupRecoveryInstruction(SetupOperation);
      ReportFailure(FinalizationError);
      SaveStringToFile(SetupPrivateFolder + '\wrapper-outcome.txt',
        Utf8Encode('failed' + #10 + FinalizationError + #10), False);
      Log(FinalizationError);
      if not WizardSilent then begin
        try
          if not ShowSetupNotice('AIRK setup needs attention', FinalizationError, '') then
            MsgBox('AIRK setup did not finish. See the setup log for details and the retained request.',
              mbError, MB_OK);
        except
          MsgBox('AIRK setup did not finish. See the setup log for details and the retained request.',
            mbError, MB_OK);
        end;
      end;
    end;
  end;
end;

function GetCustomSetupExitCode: Integer;
begin
  if FinalizationFailed then Result := 11
  else if ResultUndelivered then Result := ResultUndeliveredExit
  else Result := 0;
end;

{ ---------- Uninstall: the setup role removes, Inno removes its files ---------- }

function InitializeUninstall: Boolean;
var
  Verified: String;
begin
  Result := False;
  try
    { This event precedes confirmation. Validate read-only; Cancel changes nothing. }
    Verified := UninstallSourceImage;
    Result := True;
  except
    Log(GetExceptionMessage);
    if not UninstallSilent then MsgBox(GetExceptionMessage, mbError, MB_OK);
  end;
end;

function InstalledLocationSnapshot(const Image, Operation: String): String;
var
  Folder, ProgramDir, RegisteredProgram: String;
begin
  ProgramDir := RemoveBackslashUnlessRoot(ExpandConstant('{app}'));
  if not RegQueryStringValue(HKCU, AppKey, 'Inno Setup: App Path', RegisteredProgram) or
     (CompareText(ProgramDir, RemoveBackslashUnlessRoot(RegisteredProgram)) <> 0) then
    RaiseException('The registered Windows program folder does not match this AIRK uninstaller.');
  Folder := ExtractFileDir(Operation);
  if RunSetup(Image, Operation, '--project-installed-locations --installed-program ' +
    QuoteArgument(ProgramDir) + ' --projection-dir ' + QuoteArgument(Folder)) <> 0 then
    RaiseException(SetupFailure(Operation));
  Result := FullLocationsJson(ReadScalar(Folder + '\installed-location-program.txt'),
    ReadScalar(Folder + '\installed-location-data.txt'),
    ReadScalar(Folder + '\installed-location-state.txt'),
    ReadScalar(Folder + '\installed-location-cache.txt'),
    ReadScalar(Folder + '\installed-location-logs.txt'));
end;

function RecoveryUninstallRequest(const Operation: String): String;
begin
  Result := Operation;
  if not FileExists(Result) and FileExists(ExtractFileDir(Operation) + '\operation-request.json') then
    Result := ExtractFileDir(Operation) + '\operation-request.json';
end;

function UninstallFlag(const Name: String): Boolean;
var
  I: Integer;
  Arg: String;
begin
  Result := False;
  for I := 1 to ParamCount do begin
    Arg := ParamStr(I);
    if (CompareText(Arg, Name) = 0) or
      (CompareText(Copy(Arg, 1, Length(Name) + 1), Name + '=') = 0) then begin
      if Result or (CompareText(Arg, Name + '=1') <> 0) then
        RaiseException('Use ' + Name + '=1 exactly once to request deletion.');
      Result := True;
    end;
  end;
end;

function ChooseUninstallData(var Purge: Boolean): Boolean;
var
  Form: TSetupForm;
  KeepChoice, PurgeChoice: TNewRadioButton;
  RemoveButton, CancelButton: TNewButton;
  Explanation: TNewStaticText;
begin
  Form := CreateCustomForm(420, 152, True, True);
  try
    Form.Caption := 'Uninstall AIRK Service';
    Form.BorderStyle := bsDialog;
    Form.BorderIcons := [biSystemMenu];
    KeepChoice := TNewRadioButton.Create(Form);
    KeepChoice.Parent := Form;
    KeepChoice.SetBounds(ScaleX(12), ScaleY(12), Form.ClientWidth - ScaleX(24), ScaleY(20));
    KeepChoice.Caption := 'Keep my indexes and settings (recommended)';
    KeepChoice.Checked := True;

    PurgeChoice := TNewRadioButton.Create(Form);
    PurgeChoice.Parent := Form;
    PurgeChoice.SetBounds(KeepChoice.Left, ScaleY(38), KeepChoice.Width, ScaleY(20));
    PurgeChoice.Caption := 'Remove everything';

    Explanation := TNewStaticText.Create(Form);
    Explanation.Parent := Form;
    Explanation.AutoSize := False;
    Explanation.WordWrap := True;
    Explanation.SetBounds(KeepChoice.Left, ScaleY(66), KeepChoice.Width, ScaleY(38));
    Explanation.Caption := 'Remove everything deletes AIRK indexes, state, cache and logs. Your source files stay in place.';

    RemoveButton := TNewButton.Create(Form);
    RemoveButton.Parent := Form;
    RemoveButton.Caption := 'Uninstall';
    RemoveButton.SetBounds(Form.ClientWidth - ScaleX(184), ScaleY(114), ScaleX(80), ScaleY(24));
    RemoveButton.Default := True;
    RemoveButton.ModalResult := mrOk;

    CancelButton := TNewButton.Create(Form);
    CancelButton.Parent := Form;
    CancelButton.Caption := 'Cancel';
    CancelButton.SetBounds(Form.ClientWidth - ScaleX(92), RemoveButton.Top, RemoveButton.Width, RemoveButton.Height);
    CancelButton.Cancel := True;
    CancelButton.ModalResult := mrCancel;

    Form.ActiveControl := KeepChoice;
    Result := Form.ShowModal = mrOk;
    Purge := Result and PurgeChoice.Checked;
  finally
    Form.Free;
  end;
end;

function ConfirmSavedUninstall(const Image, Operation: String): Boolean;
var
  Projection, Choice: String;
begin
  Projection := PrivateProjectionOperation(Operation);
  if RunSetup(Image, Projection, '--recovery-field delete-indexes') <> 0 then
    RaiseException(SetupFailure(Projection));
  Choice := ReadText(ExtractFileDir(Projection) + '\recovery-delete-indexes.txt');
  if Choice = 'keep' then Choice := 'Keep my indexes and settings'
  else if Choice = 'purge' then Choice := 'Remove everything'
  else RaiseException('Invalid saved uninstall choice.');
  Result := MsgBox('Continue the previous AIRK uninstall with its saved choice: ' +
    Choice + '?' + #13#10 + #13#10 + 'Your source files stay in place.', mbConfirmation, MB_YESNO) = IDYES;
end;

function PowerShellLiteral(const Value: String): String;
var
  I: Integer;
begin
  Result := #39;
  for I := 1 to Length(Value) do begin
    Result := Result + Value[I];
    if (Value[I] = #39) or (Value[I] = #8216) or (Value[I] = #8217) or
      (Value[I] = #8218) or (Value[I] = #8219) then
      Result := Result + Value[I];
  end;
  Result := Result + #39;
end;

function UninstallRecoveryCommand(const Uninstaller, Operation, Image: String): String;
begin
  Result := '& ' + PowerShellLiteral(Uninstaller) + ' /VERYSILENT /SUPPRESSMSGBOXES /NORESTART ' +
    PowerShellLiteral('/AIRKOPERATION=' + Operation) + ' ' +
    PowerShellLiteral('/AIRKRECOVERYIMAGE=' + Image);
end;

procedure DiscardCancelledUninstallLeaves(const Folder: String);
var
  Entry: TFindRec;
  Path: String;
begin
  if (GetFileAttributesW(Folder) and $410) <> $10 then Exit;
  if not FindFirst(Folder + '\*', Entry) then Exit;
  try
    repeat
      if (Entry.Attributes and $410) = 0 then begin
        Path := Folder + '\' + Entry.Name;
        if (GetFileAttributesW(Path) and $410) = 0 then
          DeleteFile(Path);
      end;
    until not FindNext(Entry);
  finally
    FindClose(Entry);
  end;
end;

procedure DiscardCancelledUninstallFolder;
var
  Entry: TFindRec;
  Folder: String;
begin
  if PrivateFolder = '' then Exit;
  ReleaseWrapperLease;
  if (GetFileAttributesW(PrivateFolder) and $410) <> $10 then Exit;
  if FindFirst(PrivateFolder + '\*', Entry) then begin
    try
      repeat
        if IsRecoveryFolder(Entry, 'airk-setup-') or
          ((Entry.Name = 'recovery-projection') and ((Entry.Attributes and $410) = $10)) then begin
          Folder := PrivateFolder + '\' + Entry.Name;
          DiscardCancelledUninstallLeaves(Folder);
          if (GetFileAttributesW(Folder) and $410) = $10 then RemoveDir(Folder);
        end;
      until not FindNext(Entry);
    finally
      FindClose(Entry);
    end;
  end;
  DiscardCancelledUninstallLeaves(PrivateFolder);
  if not RemoveDir(PrivateFolder) then
    Log('AIRK kept files it could not discard from its cancelled uninstall folder: ' + PrivateFolder);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Operation, Image, CompletionRequired, Projection, Backup, Deletion, Failure, Saved, Pristine, Field: String;
  Locations, ProbeFolder, ProbeId: String;
  Handoff, Purge, RemovalMayNeedResume, DiscoverRemoval, Cancelled: Boolean;
begin
  if CurUninstallStep = usUninstall then begin
    Operation := ExpandConstant('{param:AIRKOPERATION|}');
    Handoff := Operation <> '';
    Purge := False;
    Cancelled := False;
    RemovalMayNeedResume := Handoff;
    DiscoverRemoval := (not Handoff) and (RetainedUninstallInventory <> '');
    try
      if UninstallSilent then begin
        Purge := UninstallFlag('/PURGE');
        if Purge <> UninstallFlag('/ACKNOWLEDGE-RESET') then
          RaiseException('Pass both /PURGE=1 and /ACKNOWLEDGE-RESET=1 to delete AIRK indexes, state, cache and logs.');
      end;
      { A recovery handoff carries its already admitted original deletion scope. }
      if not Handoff then begin
        if Purge then Deletion := 'purge' else Deletion := 'keep';
        ProbeId := NewOperationId;
        ProbeFolder := NewOperationFolder(ProbeId);
        Operation := WriteOperationAt(ProbeFolder + '\operation-preview.json', ProbeId, 'uninstall',
          LocationsJson(RemoveBackslashUnlessRoot(ExpandConstant('{app}')), DefaultRoot, DefaultRoot),
          '{#AirkInventorySHA}', Deletion, UnixMillis, Purge, False, False, False);
      end;
      if not FileExists(Operation) then RaiseException('The original uninstall operation is missing.');
      Image := RetainedInstalledImage(Operation);
      if DiscoverRemoval then begin
        { The matched image and inventory were copied into the new private
          folder and rehashed. Native setup verifies the original kit and
          returns the exact admitted request, including its deletion choice. }
        if RunSetup(Image, Operation, '--recovery-field inno-removal-request') <> 0 then
          RaiseException(SetupFailure(Operation));
        Saved := ReadText(ExtractFileDir(Operation) + '\recovery-inno-removal-request.txt');
        if Saved = '' then RaiseException('AIRK could not locate the saved uninstall request.');
        Operation := Saved;
        Handoff := True;
        RemovalMayNeedResume := True;
      end else if not Handoff then begin
        if UninstallSilent then Field := 'matching-inno-request' else Field := 'matching-inno-removal';
        if RunSetup(Image, Operation, '--recovery-field ' + Field) <> 0 then
          RaiseException(SetupFailure(Operation));
        Saved := ReadText(ExtractFileDir(Operation) + '\recovery-' + Field + '.txt');
        if Saved <> '' then begin
          Operation := Saved;
          Handoff := True;
          RemovalMayNeedResume := True;
        end else begin
          if not UninstallSilent then begin
            if not ChooseUninstallData(Purge) then begin
              Cancelled := True;
              Abort;
            end;
          end;
          Locations := InstalledLocationSnapshot(Image, Operation);
          if Purge then Deletion := 'purge' else Deletion := 'keep';
          Operation := WriteOperationAt(ProbeFolder + '\operation.json', ProbeId, 'uninstall',
            Locations, '{#AirkInventorySHA}', Deletion, UnixMillis, Purge, False, False, True);
        end;
      end;
      UninstallOperationSHA := GetSHA256OfFile(Operation);
      AcquireWrapperLease(Image, Operation);
      if Handoff and not UninstallSilent then
        if not ConfirmSavedUninstall(Image, Operation) then begin
          Cancelled := True;
          Abort;
        end;
      CompletionRequired := 'true';
      Pristine := 'true';
      if Handoff then begin
        Projection := PrivateProjectionOperation(Operation);
        if RunSetup(Image, Projection, '--recovery-field completion-required') <> 0 then
          RaiseException(SetupFailure(Projection));
        CompletionRequired := ReadText(ExtractFileDir(Projection) + '\recovery-completion-required.txt');
        if CompletionRequired = 'true' then begin
          if RunSetup(Image, Projection, '--recovery-field removal-pristine') <> 0 then
            RaiseException(SetupFailure(Projection));
          Pristine := ReadText(ExtractFileDir(Projection) + '\recovery-removal-pristine.txt');
        end else Pristine := 'false';
      end;
      if (CompletionRequired <> 'true') and (CompletionRequired <> 'false') then
        RaiseException('Invalid native removal recovery observation.');
      if (Pristine <> 'true') and (Pristine <> 'false') then
        RaiseException('Invalid native removal preflight observation.');
      if Pristine = 'true' then CheckOwnedUserPathRemoval;
      RemovalMayNeedResume := True;
      if (CompletionRequired = 'true') and (RunSetup(Image, Operation, '') <> 0) then begin
        Failure := SetupFailure(Operation);
        if Pos('removal_not_started:', Failure) = 1 then begin
          RemovalMayNeedResume := False;
          RaiseException(Trim(Copy(Failure, Length('removal_not_started:') + 1, Length(Failure))));
        end;
        RaiseException('AIRK Service uninstall stopped partway.' + #13#10 + Failure);
      end;
      RemoveAgentHooks;
      try
        RemoveOwnedUserPath;
      except
        Failure := 'AIRK kept the user PATH after uninstall. Review ' + PathOwnerFile + ': ' + GetExceptionMessage;
        Log(Failure);
        if not UninstallSilent then MsgBox(Failure, mbInformation, MB_OK);
      end;
      Backup := ExtractFileDir(Operation) + '\operation-request.json';
      { Inno releases the launching uninstaller with exit 0 during tracked
        removal. Refuse here, while Abort can still preserve recovery. }
      if RunSetup(Image, Backup, '--finish-inno-removal') <> 0 then
        RaiseException('AIRK Service program cleanup did not complete.' + #13#10 + SetupFailure(Backup));
      RetirePreviousManagementShortcut;
      if UninstallSilent then begin
        Saved := ReadSetupNotice(ExtractFileDir(Backup) + '\leftovers-summary.txt');
        if Saved <> '' then Log(Saved);
      end else begin
        try
          ShowSetupLeftovers(Backup);
        except
          Log('AIRK could not show the uninstall report: ' + GetExceptionMessage);
        end;
      end;
      SaveStringToFile(SetupPrivateFolder + '\wrapper-outcome.txt',
        Utf8Encode('native-complete-wrapper-removal-pending' + #10 + 'operation_sha256=' + UninstallOperationSHA + #10), False);
    except
      if Cancelled then begin
        DiscardCancelledUninstallFolder;
        Abort;
      end;
      Failure := GetExceptionMessage;
      if RemovalMayNeedResume and (Image <> '') and FileExists(RecoveryUninstallRequest(Operation)) then
        Failure := Failure + #13#10 + #13#10 +
          'Preserve the original uninstaller EXE and DAT. Start the AIRK uninstaller again to continue the saved removal.' + #13#10 +
          'You can also run this command in PowerShell. Wait until it finishes before running Setup again.' + #13#10 +
          UninstallRecoveryCommand(ExpandConstant('{uninstallexe}'), RecoveryUninstallRequest(Operation), Image);
      SaveStringToFile(SetupPrivateFolder + '\wrapper-outcome.txt',
        Utf8Encode('failed' + #10 + Failure + #10), False);
      Log(Failure);
      if not UninstallSilent then MsgBox(RecoveryDialogText(Failure), mbError, MB_OK);
      { Abort stops Inno's tracked-file removal (pinned Inno 6.7.1). }
      Abort;
    end;
  end;
  if CurUninstallStep = usDone then
    if not SaveStringToFile(SetupPrivateFolder + '\wrapper-outcome.txt',
      Utf8Encode('complete' + #10 + 'operation_sha256=' + UninstallOperationSHA + #10), False) then
      Log('Uninstall finished, but its wrapper completion diagnostic could not be written.');
end;
