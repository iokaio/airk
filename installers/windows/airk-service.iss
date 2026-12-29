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

  TRelayTokenUser = record
    SID: THandle;
    Attributes, Padding: Cardinal;
    Buffer: array[0..95] of Byte;
  end;

  TRelayFileInfo = record
    Attributes, CreationLow, CreationHigh, AccessLow, AccessHigh,
      WriteLow, WriteHigh, VolumeSerial, SizeHigh, SizeLow, Links,
      IndexHigh, IndexLow: Cardinal;
  end;

  { One entry that this uninstaller made. Hash is empty for a folder. }
  TOwnEntry = record
    Path, Hash: String;
    Info: TRelayFileInfo;
  end;

  { The first FILE_STREAM_INFO of a file or folder, 616 bytes. }
  TStreamInfo = record
    Next, NameLength, SizeLow, SizeHigh, AllocatedLow, AllocatedHigh: Cardinal;
    Name: array[0..295] of Word;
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
function SetCleanupEnvironment(Name, Value: String): Boolean;
  external 'SetEnvironmentVariableW@kernel32.dll stdcall';

function GetDesktopWindow: HWND;
  external 'GetDesktopWindow@user32.dll stdcall';
function MonitorFromWindow(Window: HWND; Flags: Cardinal): THandle;
  external 'MonitorFromWindow@user32.dll stdcall';
function GetMonitorInfoW(Monitor: THandle; var Info: TNoticeMonitorInfo): Boolean;
  external 'GetMonitorInfoW@user32.dll stdcall';
function PostWizardMessage(Window: HWND; Message: Cardinal; WParam, LParam: LongInt): Boolean;
  external 'PostMessageW@user32.dll stdcall';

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
  NeedsAcknowledgement, NeedsSettingsConfirmation: Boolean;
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
  { The uninstaller made this folder and holds it open. No other program can
    move or replace it, so a refused removal deletes only its own folder. }
  PrivateFolderMade: Boolean;
  PrivateFolderHold: THandle;
  { What it wrote there, in the order of creation. }
  OwnEntries: array of TOwnEntry;
  ProjectionOperation: String;
  ProjectionOriginalSHA: String;
  ServiceStartAdvisory, MissingIndexAdvice: String;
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
  UninstallCleanupOperation: String;

  RetiredUninstaller: String;
  RetiredRegistrationProgram: String;
  RetainedUninstallInventory: String;
  RecoveryOperation: String;
  ContinueSetupText: String;
  ExpiredReviewNeedsApproval, ContinuationLookupPending, ReviewRequiresPages: Boolean;
  RefreshSettingsPlan, ReturnToSettingsLocations: Boolean;
  SettingsLocationsError: String;
  ReadyMemoHeight: Integer;
  RecoveryPlacement: Boolean;
  RecoveryCompletion: Boolean;
  WrapperLease: THandle;
  { End of the one wait for another setup, in Unix milliseconds. }
  WaitUntil: Int64;

{ Preserve the child exit code when translating the cross-platform spelling.
  Windows command-line quoting doubles runs of backslashes before a quote. }
function CopyFileW(Existing, Destination: String; FailIfExists: Boolean): Boolean;
  external 'CopyFileW@kernel32.dll stdcall';
function GetDriveTypeW(RootPathName: String): Cardinal;
  external 'GetDriveTypeW@kernel32.dll stdcall';
function CreateFileW(FileName: String; DesiredAccess, ShareMode, SecurityAttributes,
  CreationDisposition, FlagsAndAttributes: Cardinal; TemplateFile: THandle): THandle;
  external 'CreateFileW@kernel32.dll stdcall';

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
    PrivateFolderMade := True;
    if IsUninstaller then begin
      { List access counts for sharing, and delete sharing is left out. }
      PrivateFolderHold := CreateFileW(PrivateFolder, $00020081, 3, 0, 3, $02200000, 0);
      if PrivateFolderHold = $FFFFFFFF then PrivateFolderHold := 0;
    end;
    RestrictToUser(PrivateFolder);
  end;
  Result := PrivateFolder;
end;

{ The relay exits before Inno's normal deinitializer. Inno 6.7.1 has only
  extracted its unused 64-bit helper here. Retire that exact owned file and
  empty directories; preserve anything unexpected or still open. }
procedure ExitRelay(Code: Cardinal);
begin
  if FileExists(ExpandConstant('{tmp}\_isetup\_setup64.tmp')) then
    if not DeleteFile(ExpandConstant('{tmp}\_isetup\_setup64.tmp')) then
      Log('The relay helper is still in use; its temporary file was preserved.');
  RemoveDir(ExpandConstant('{tmp}\_isetup'));
  RemoveDir(ExpandConstant('{tmp}'));
  ExitProcess(Code);
end;


function RelayCurrentProcess: THandle;
  external 'GetCurrentProcess@kernel32.dll stdcall';
function RelayOpenToken(Process: THandle; Access: Cardinal; var Token: THandle): Boolean;
  external 'OpenProcessToken@advapi32.dll stdcall';
function RelayTokenUser(Token: THandle; InfoClass: Cardinal; var Info: TRelayTokenUser;
  Bytes: Cardinal; var Written: Cardinal): Boolean;
  external 'GetTokenInformation@advapi32.dll stdcall';
function RelayFileOwner(Handle: THandle; ObjectType, SecurityInfo: Cardinal;
  var Owner: THandle; Group, Dacl, Sacl: THandle; var Descriptor: THandle): Cardinal;
  external 'GetSecurityInfo@advapi32.dll stdcall';
function RelayEqualSid(First, Second: THandle): Boolean;
  external 'EqualSid@advapi32.dll stdcall';
function RelayFree(Handle: THandle): THandle;
  external 'LocalFree@kernel32.dll stdcall';
function RelayFileInfo(Handle: THandle; var Info: TRelayFileInfo): Boolean;
  external 'GetFileInformationByHandle@kernel32.dll stdcall';
function RelaySetDisposition(Handle: THandle; InfoClass: Cardinal; var DeleteFile: Byte;
  Bytes: Cardinal): Boolean;
  external 'SetFileInformationByHandle@kernel32.dll stdcall';

function OwnedByRelayUser(Handle: THandle): Boolean;
var
  Token, Owner, Descriptor: THandle;
  User, DefaultOwner: TRelayTokenUser;
  Written: Cardinal;
begin
  Result := False;
  if not RelayOpenToken(RelayCurrentProcess, $0008, Token) then Exit;
  try
    { TOKEN_USER and TOKEN_OWNER both start with a SID pointer. }
    if not RelayTokenUser(Token, 1, User, 100, Written) or
      not RelayTokenUser(Token, 4, DefaultOwner, 100, Written) then Exit;
    Descriptor := 0;
    if RelayFileOwner(Handle, 1, 1, Owner, 0, 0, 0, Descriptor) <> 0 then Exit;
    try
      if Owner <> 0 then
        Result := RelayEqualSid(Owner, User.SID) or RelayEqualSid(Owner, DefaultOwner.SID);
    finally
      if Descriptor <> 0 then RelayFree(Descriptor);
    end;
  finally
    CloseHandle(Token);
  end;
end;

function OpenOwnedRelayWithSharing(const Path: String; Directory, DeleteAccess: Boolean;
  Sharing: Cardinal): THandle;
var
  Handle: THandle;
  Access, Attributes: Cardinal;
  Info: TRelayFileInfo;
  Valid: Boolean;
begin
  Result := 0;
  { Inspect the exact file without following a reparse point. Holding the
    parent without delete sharing blocks rename during this operation. }
  Access := $00020080;
  if DeleteAccess then Access := Access or $00010000;
  if (Sharing and 2) = 0 then Access := Access or $1;
  Handle := CreateFileW(RemoveBackslashUnlessRoot(Path), Access, Sharing, 0, 3, $02200000, 0);
  if Handle = $FFFFFFFF then Exit;
  Valid := False;
  if RelayFileInfo(Handle, Info) then begin
    Attributes := Info.Attributes and $410;
    if Directory then Valid := Attributes = $10
    else Valid := (Attributes = 0) and (Info.Links = 1);
  end;
  if Valid and OwnedByRelayUser(Handle) then Result := Handle
  else CloseHandle(Handle);
end;

function OpenOwnedRelay(const Path: String; Directory, DeleteAccess: Boolean): THandle;
begin
  Result := OpenOwnedRelayWithSharing(Path, Directory, DeleteAccess, 3);
end;

function RemoveOwnedRelayFile(Handle: THandle): Boolean;
var
  Disposition: Byte;
begin
  Disposition := 1;
  Result := RelaySetDisposition(Handle, 4, Disposition, 1);
end;

function RelayIdentity(const Path: String; Directory: Boolean; var Info: TRelayFileInfo): Boolean;
var
  Handle: THandle;
begin
  Result := False;
  Handle := OpenOwnedRelay(Path, Directory, False);
  if Handle = 0 then Exit;
  try
    Result := RelayFileInfo(Handle, Info);
  finally
    CloseHandle(Handle);
  end;
end;

function SameRelayObject(Handle: THandle; const Expected: TRelayFileInfo): Boolean;
var
  Actual: TRelayFileInfo;
begin
  Result := False;
  if Handle = 0 then Exit;
  if RelayFileInfo(Handle, Actual) then
    Result := (Actual.VolumeSerial = Expected.VolumeSerial) and
      (Actual.IndexHigh = Expected.IndexHigh) and (Actual.IndexLow = Expected.IndexLow);
end;

{ Windows reads a path of 260 characters or more only in this form. Native
  setup writes such paths when the profile folder is long. }
function LongPath(const Path: String): String;
begin
  Result := Path;
  if (Length(Path) > 259) and (Copy(Path, 2, 2) = ':\') then Result := '\\?\' + Path;
end;

function GetStreamInfo(Handle: THandle; InfoClass: Integer; var Info: TStreamInfo;
  Size: Cardinal): Boolean;
  external 'GetFileInformationByHandleEx@kernel32.dll stdcall';

{ Whether an open file has only its unnamed data stream, and an open folder none
  at all. Windows deletes every stream with its entry, and this uninstaller
  writes no other one. When Windows gives no answer, the result is False. }
function HasNoOtherStream(Handle: THandle; Directory: Boolean): Boolean;
var
  Info: TStreamInfo;
begin
  { 7 is FileStreamInfo. More streams than fit are an error too. }
  if GetStreamInfo(Handle, 7, Info, 616) then
    Result := not Directory and (Info.Next = 0) and (Info.Name[0] = 58) and (Info.Name[1] = 58)
  else
    Result := Directory and (DLLGetLastError = 38);
end;

function OwnEntryIndex(const Path: String): Integer;
begin
  for Result := GetArrayLength(OwnEntries) - 1 downto 0 do
    if OwnEntries[Result].Path = Path then Exit;
  Result := -1;
end;

{ Whether this path still names the entry that was recorded for it. }
function IsOwnEntry(const Path: String): Boolean;
var
  I: Integer;
  Handle: THandle;
begin
  Result := False;
  I := OwnEntryIndex(Path);
  if I < 0 then Exit;
  Handle := OpenOwnedRelay(LongPath(Path), OwnEntries[I].Hash = '', False);
  if Handle = 0 then Exit;
  Result := SameRelayObject(Handle, OwnEntries[I].Info);
  CloseHandle(Handle);
end;

{ Remember an entry of the private folder that this uninstaller just made, by
  its identity and content. Setup never records any. An entry that cannot be
  recorded is treated as unknown, so it stays. }
procedure RecordOwnEntry(const Path: String; Directory: Boolean);
var
  Handle: THandle;
  Entry: TOwnEntry;
  I: Integer;
  Known: Boolean;
begin
  if PrivateFolderHold = 0 then Exit;
  Entry.Path := Path;
  Entry.Hash := '';
  { Nobody can write to the file while it is open here. }
  if Directory then Handle := OpenOwnedRelay(LongPath(Path), True, False)
  else Handle := OpenOwnedRelayWithSharing(LongPath(Path), False, False, 1);
  if Handle = 0 then Exit;
  try
    Known := RelayFileInfo(Handle, Entry.Info);
    if Known and not Directory then
      try
        Entry.Hash := GetSHA256OfFile(LongPath(Path));
      except
        Known := False;
      end;
  finally
    CloseHandle(Handle);
  end;
  if not Known then Exit;
  I := OwnEntryIndex(Path);
  if I < 0 then begin
    I := GetArrayLength(OwnEntries);
    SetArrayLength(OwnEntries, I + 1);
  end;
  OwnEntries[I] := Entry;
end;

{ Delete one recorded file. It is found by its identity, not by its name. From
  the check until the deletion no other program can open it to write. }
procedure DiscardOwnFile(const Entry: TOwnEntry);
var
  Checked, Deleted: THandle;
  Same: Boolean;
begin
  Checked := OpenOwnedRelayWithSharing(LongPath(Entry.Path), False, False, 5);
  if Checked = 0 then Exit;
  Deleted := 0;
  try
    Same := False;
    if SameRelayObject(Checked, Entry.Info) then
      try
        Same := GetSHA256OfFile(LongPath(Entry.Path)) = Entry.Hash;
      except
        Log('AIRK could not read ' + Entry.Path + ' and kept it.');
      end;
    if Same then Deleted := OpenOwnedRelayWithSharing(LongPath(Entry.Path), False, True, 1);
    if SameRelayObject(Deleted, Entry.Info) and HasNoOtherStream(Deleted, False) then
      RemoveOwnedRelayFile(Deleted);
  finally
    if Deleted <> 0 then CloseHandle(Deleted);
    CloseHandle(Checked);
  end;
end;

procedure DiscardOwnEntry(const Entry: TOwnEntry);
var
  I: Integer;
  Handle: THandle;
  Parent: String;
begin
  if Entry.Hash = '' then begin
    { Windows refuses to delete a folder that still has entries. }
    Handle := OpenOwnedRelay(LongPath(Entry.Path), True, True);
    if SameRelayObject(Handle, Entry.Info) and HasNoOtherStream(Handle, True) then
      RemoveOwnedRelayFile(Handle);
    if Handle <> 0 then CloseHandle(Handle);
    Exit;
  end;
  Parent := ExtractFileDir(Entry.Path);
  if Parent = PrivateFolder then begin
    DiscardOwnFile(Entry);
    Exit;
  end;
  { The file's own folder cannot be moved or replaced meanwhile. List access
    counts for sharing, and delete sharing is left out. }
  I := OwnEntryIndex(Parent);
  if I < 0 then Exit;
  Handle := CreateFileW(LongPath(Parent), $00020081, 3, 0, 3, $02200000, 0);
  if Handle = $FFFFFFFF then Exit;
  if SameRelayObject(Handle, OwnEntries[I].Info) then DiscardOwnFile(Entry);
  CloseHandle(Handle);
end;

procedure RetireHeadlessRelay(const Relay, HeadlessLog: String; Succeeded: Boolean;
  const ExpectedRoot, ExpectedImage: TRelayFileInfo);
var
  Entry: TFindRec;
  Root, Image, LogFile: THandle;
  Known, HasLog, ExternalLog: Boolean;
  PrivateLog: String;
begin
  PrivateLog := AddBackslash(PrivateFolder) + 'headless.log';
  ExternalLog := CompareText(ExpandFileName(HeadlessLog), PrivateLog) <> 0;
  Root := OpenOwnedRelay(PrivateFolder, True, Succeeded or ExternalLog);
  if not SameRelayObject(Root, ExpectedRoot) then begin
    if Root <> 0 then CloseHandle(Root);
    Log('Setup could not verify the recovery folder ' + PrivateFolder + ' and kept it.');
    Exit;
  end;
  Image := 0;
  LogFile := 0;
  try
    if Succeeded then begin
      Known := True;
      HasLog := False;
      if not FindFirst(AddBackslash(PrivateFolder) + '*', Entry) then Exit;
      try
        repeat
          if Entry.Name = 'headless.log' then HasLog := True
          else if (Entry.Name <> '.') and (Entry.Name <> '..') and (Entry.Name <> 'headless-setup.exe') then begin
            Log('Setup did not recognize ' + AddBackslash(PrivateFolder) + Entry.Name + ' and kept the folder.');
            Known := False;
          end;
        until not FindNext(Entry);
      finally
        FindClose(Entry);
      end;
      if not Known then Exit;
      if HasLog then begin
        LogFile := OpenOwnedRelay(PrivateLog, False, True);
        if LogFile = 0 then begin
          Log('Setup could not verify ' + PrivateLog + ' and kept the folder.');
          Exit;
        end;
      end;
    end;
    Image := OpenOwnedRelay(Relay, False, True);
    if not SameRelayObject(Image, ExpectedImage) then begin
      Log('Setup could not verify the saved program ' + Relay + ' and kept it.');
      Exit;
    end;
    if not RemoveOwnedRelayFile(Image) then begin
      if Succeeded and (CompareText(HeadlessLog, PrivateLog) <> 0) then
        if not CopyFileW(HeadlessLog, PrivateLog, True) then
          Log('Setup could not keep the headless completion log in ' + PrivateFolder);
      Log('Setup could not delete ' + Relay + '. If another program is using it, close that program.');
      Exit;
    end;
    CloseHandle(Image);
    Image := 0;
    if not Succeeded then begin
      { Disposition removes only an empty directory. A private log or any
        unexpected entry prevents this unlink. }
      if ExternalLog and not RemoveOwnedRelayFile(Root) then
        Log('Setup kept the remaining folder ' + PrivateFolder);
      Exit;
    end;
    if LogFile <> 0 then begin
      if not RemoveOwnedRelayFile(LogFile) then begin
        Log('Setup could not delete ' + PrivateLog + '.');
        Exit;
      end;
      CloseHandle(LogFile);
      LogFile := 0;
    end;
    if not RemoveOwnedRelayFile(Root) then Log('Setup kept the remaining folder ' + PrivateFolder);
  finally
    if Image <> 0 then CloseHandle(Image);
    if LogFile <> 0 then CloseHandle(LogFile);
    CloseHandle(Root);
  end;
end;
function InitializeSetup: Boolean;
var
  I, Code: Integer;
  Headless: Boolean;
  Arguments, Relay, HeadlessLog: String;
  RelayRoot, RelayImage: TRelayFileInfo;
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
    if not RelayIdentity(PrivateFolder, True, RelayRoot) or
       not RelayIdentity(Relay, False, RelayImage) or
       (GetSHA256OfFile(Relay) <> GetSHA256OfFile(ExpandConstant('{srcexe}'))) then
      ExitRelay(12);
    if not ShellExec('open', Relay, Arguments, '', SW_HIDE,
      ewWaitUntilTerminated, Code) then begin
      Log('Headless relay could not start: ' + SysErrorMessage(Code));
      RetireHeadlessRelay(Relay, HeadlessLog, False, RelayRoot, RelayImage);
      ExitRelay(12);
    end;
    { The child has exited, so this relay can remove its own staged image. }
    RetireHeadlessRelay(Relay, HeadlessLog, Code = 0, RelayRoot, RelayImage);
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
  RecordOwnEntry(ExtractFileDir(Operation) + '\operation-request.json', False);
end;

// Write one canonical airk-setup-operation/1 file below the private setup folder.
// Discovery leaves the backup name free for the original admitted request.
function WriteOperationAt(const Path, Id, Kind, Locations, InventorySha, DeleteIndexes: String;
  Created: Int64; Acknowledged, LoginStartup, Start, Retain: Boolean): String;
var
  Text, AliasPathOption, Backup, Expected: String;
  Taken, Written: Boolean;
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
  if Retain then begin
    Backup := ExtractFileDir(Result) + '\operation-request.json';
    if FileExists(Backup) then begin
      { Back can return to Install with the same approved review. Reuse its
        exact request and preserve it even if native setup already owns it. }
      Expected := GetSHA256OfString(Utf8Encode(Text));
      if CompareText(GetSHA256OfFile(Backup), Expected) <> 0 then
        RaiseException('AIRK could not retain its setup recovery request.');
      if FileExists(Result) then begin
        if CompareText(GetSHA256OfFile(Result), Expected) <> 0 then
          RaiseException('AIRK could not retain its setup recovery request.');
      end else if not FileCopy(Backup, Result, True) then
        RaiseException('AIRK could not write its setup operation ' + Result);
      Exit;
    end;
  end;
  { The uninstaller writes each request once, so it replaces no other file. }
  Taken := IsUninstaller and FileExists(Result);
  Written := not Taken and SaveStringToFile(Result, Utf8Encode(Text), False);
  if not Taken then RecordOwnEntry(Result, False);
  if not Written then RaiseException('AIRK could not write its setup operation ' + Result);
  if Retain then SaveOperationBackup(Result);
end;

function NewOperationFolder(const Id: String): String;
begin
  Result := SetupPrivateFolder + '\airk-setup-' + Id;
  if not CreateDir(Result) then
    RaiseException('AIRK could not create its setup operation folder ' + Result);
  RecordOwnEntry(Result, True);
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

procedure AddNativeOutput(var Outputs: TArrayOfString; const Path: String);
begin
  { A name that another file already has is left out, so that file is never
    taken for one that native setup wrote. }
  if (GetFileAttributesW(LongPath(Path)) <> $FFFFFFFF) and not IsOwnEntry(Path) then Exit;
  SetArrayLength(Outputs, GetArrayLength(Outputs) + 1);
  Outputs[GetArrayLength(Outputs) - 1] := Path;
end;

{ The files that one native step of an uninstall may write into a folder that
  this uninstaller made. Any other file there is unknown and stays. }
function NativeOutputs(const Operation, Mode: String): TArrayOfString;
var
  Folder, Field: String;
begin
  SetArrayLength(Result, 0);
  if PrivateFolderHold = 0 then Exit;
  Folder := ExtractFileDir(Operation);
  if not IsOwnEntry(Folder) then Exit;
  Folder := Folder + '\';
  AddNativeOutput(Result, Folder + 'error.txt');
  if Pos('--recovery-field ', Mode) = 1 then begin
    Field := Copy(Mode, Length('--recovery-field ') + 1, Length(Mode));
    AddNativeOutput(Result, Folder + 'recovery-' + Field + '.txt');
    { This step copies the request of a saved removal here. }
    if Pos('matching-inno-', Field) = 1 then
      AddNativeOutput(Result, Folder + 'operation-request.json');
  end;
  if Pos('--project-installed-locations ', Mode) = 1 then begin
    AddNativeOutput(Result, Folder + 'installed-location-program.txt');
    AddNativeOutput(Result, Folder + 'installed-location-data.txt');
    AddNativeOutput(Result, Folder + 'installed-location-state.txt');
    AddNativeOutput(Result, Folder + 'installed-location-cache.txt');
    AddNativeOutput(Result, Folder + 'installed-location-logs.txt');
  end;
end;

{ Run airk's private setup role and return its exit code. }
function RunSetup(const Airk, Operation, Mode: String): Integer;
var
  Parameters: String;
  Outputs: TArrayOfString;
  I: Integer;
begin
  Parameters := '__airk_role setup --operation "' + Operation + '"';
  if Mode <> '' then Parameters := Parameters + ' ' + Mode;
  Outputs := NativeOutputs(Operation, Mode);
  if not Exec(Airk, Parameters, ExtractFileDir(Operation), SW_HIDE,
    ewWaitUntilTerminated, Result) then
    RaiseException('AIRK setup could not start: ' + SysErrorMessage(Result));
  for I := 0 to GetArrayLength(Outputs) - 1 do RecordOwnEntry(Outputs[I], False);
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

function DriveConnected(const Path: String): Boolean;
var
  Drive: String;
  Kind, Attributes: Cardinal;
begin
  Result := False;
  if (Length(Path) < 3) or (Pos(Lowercase(Copy(Path, 1, 1)), 'abcdefghijklmnopqrstuvwxyz') = 0) or
     (Path[2] <> ':') or (Path[3] <> '\') then Exit;
  Drive := Copy(Path, 1, 3);
  Kind := GetDriveTypeW(Drive);
  if (Kind = 0) or (Kind = 1) then Exit;
  Attributes := GetFileAttributesW(Drive);
  Result := (Attributes <> $FFFFFFFF) and ((Attributes and $10) <> 0);
end;

function DirectoryReadable(const Dir: String): Boolean;
var
  Entry: TFindRec;
  Handle: THandle;
begin
  Result := False;
  if FindFirst(AddBackslash(Dir) + '*', Entry) then begin
    FindClose(Entry);
    Result := True;
    Exit;
  end;
  { Empty drive roots (such as E:\) have no . or .. entries, so FindFirst
    returns False even when the root can be opened for listing. Open with
    FILE_LIST_DIRECTORY to distinguish an empty readable root from an
    ACL-denied or disconnected directory. }
  Handle := CreateFileW(AddBackslash(Dir), $00000001, $00000007, 0, 3, $02000000, 0);
  if Handle <> $FFFFFFFF then begin
    CloseHandle(Handle);
    Result := True;
  end;
end;

function PathDefinitelyMissingOnConnectedDrive(const Path: String): Boolean;
var
  Current, Parent: String;
  Attributes: Cardinal;
begin
  Result := False;
  if not DriveConnected(Path) then Exit;
  if not DefinitelyMissing(Path) then Exit;
  Current := RemoveBackslashUnlessRoot(Path);
  while Length(Current) > 3 do begin
    Parent := RemoveBackslashUnlessRoot(ExtractFileDir(Current));
    if (Parent = '') or (CompareText(Parent, Current) = 0) then Exit;
    Attributes := GetFileAttributesW(Parent);
    if Attributes <> $FFFFFFFF then begin
      { Nearest existing ancestor must be a real, listable directory, not a reparse point. }
      Result := ((Attributes and $10) <> 0) and ((Attributes and $400) = 0) and
        DirectoryReadable(Parent);
      Exit;
    end;
    if not DefinitelyMissing(Parent) then Exit;
    Current := Parent;
  end;
end;

function StockInnoUninstallerPath(const ProgramPath, Command, QuietCommand: String; var Image: String): Boolean;
var
  Name: String;
begin
  Result := False;
  Image := '';
  if (Length(Command) < 3) or (Command[1] <> '"') or
    (Command[Length(Command)] <> '"') or (QuietCommand <> Command + ' /SILENT') then Exit;
  Image := Copy(Command, 2, Length(Command) - 2);
  Name := Lowercase(ExtractFileName(Image));
  if (Length(Name) <> 12) or (Copy(Name, 1, 5) <> 'unins') or (Copy(Name, 9, 4) <> '.exe') then Exit;
  if (Pos(Name[6], '0123456789') = 0) or (Pos(Name[7], '0123456789') = 0) or
    (Pos(Name[8], '0123456789') = 0) then Exit;
  Result := CompareText(Image, ProgramPath + '\' + Name) = 0;
end;

function OrphanedRegistrationMatches(var OrphanProgram: String): Boolean;
var
  DisplayName, Publisher, ProgramPath, Command, QuietCommand, Image: String;
  Subkeys: TArrayOfString;
begin
  Result := False;
  OrphanProgram := '';
  if not RegQueryStringValue(HKCU, AppKey, 'DisplayName', DisplayName) or
    (DisplayName <> 'AIRK Service') then Exit;
  if not RegQueryStringValue(HKCU, AppKey, 'Publisher', Publisher) or
    (Publisher <> 'Ioka LLC') then Exit;
  if not RegQueryStringValue(HKCU, AppKey, 'Inno Setup: App Path', ProgramPath) then Exit;
  ProgramPath := RemoveBackslashUnlessRoot(ProgramPath);
  if (Length(ProgramPath) < 4) or (ProgramPath[2] <> ':') or (ProgramPath[3] <> '\') then Exit;
  if not RegQueryStringValue(HKCU, AppKey, 'UninstallString', Command) or
    not RegQueryStringValue(HKCU, AppKey, 'QuietUninstallString', QuietCommand) or
    not RegGetSubkeyNames(HKCU, AppKey, Subkeys) or (GetArrayLength(Subkeys) <> 0) then Exit;
  if not StockInnoUninstallerPath(ProgramPath, Command, QuietCommand, Image) then Exit;
  if not PathDefinitelyMissingOnConnectedDrive(ProgramPath) then Exit;
  if not PathDefinitelyMissingOnConnectedDrive(Image) then Exit;
  OrphanProgram := ProgramPath;
  Result := True;
end;

function RegisteredUninstallerPresent: Boolean;
var
  ProgramPath, Command, QuietCommand, Image: String;
begin
  Result := False;
  if not RegQueryStringValue(HKCU, AppKey, 'Inno Setup: App Path', ProgramPath) then Exit;
  ProgramPath := RemoveBackslashUnlessRoot(ProgramPath);
  if not RegQueryStringValue(HKCU, AppKey, 'UninstallString', Command) or
     not RegQueryStringValue(HKCU, AppKey, 'QuietUninstallString', QuietCommand) then Exit;
  if StockInnoUninstallerPath(ProgramPath, Command, QuietCommand, Image) then
    Result := FileExists(Image);
end;

function DeleteRetiredRegistration: Boolean;
begin
  Result := RegDeleteKeyIncludingSubkeys(HKCU, AppKey);
end;

function PlacementRegistrationAllowed: Boolean;
var
  RegisteredProgram, OrphanProgram: String;
begin
  if PlacementKind = 'install' then begin
    Result := (not OriginalUninstallRegistrationPresent) or RetiredRegistrationMatches or
      OrphanedRegistrationMatches(OrphanProgram);
    Exit;
  end;
  { An in-place repair or upgrade may recreate a missing uninstall entry,
    while still refusing an entry that belongs to another program folder. }
  if not OriginalUninstallRegistrationPresent then begin
    Result := True;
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
  Operation, Flags, Storage, ProgramDir, Data, State, Cache, Logs, PlanOrphanProgram: String;
begin
  ReviewId := NewOperationId;
  ReviewCreated := UnixMillis;
  ReviewFolder := NewOperationFolder(ReviewId);
  Operation := WriteOperationAt(ReviewFolder + '\operation-preview.json', ReviewId,
    'install', InstallLocations, '{#AirkInventorySHA}', 'keep', ReviewCreated,
    False, False, False, False);
  ReviewOperation := Operation;
  if not WizardSilent then
    if RunSetup(PreflightImage(Operation), Operation, '--restore-settings-folders') <> 0 then
      RaiseException(SetupFailure(Operation));
  if RunSetup(PreflightImage(Operation), Operation, '--recovery-field matching-inno-request') <> 0 then
    RaiseException(SetupFailure(Operation));
  RecoveryOperation := ReadText(ExtractFileDir(Operation) + '\recovery-matching-inno-request.txt');
  if RecoveryOperation <> '' then begin
    NeedsAcknowledgement := False;
    NeedsSettingsConfirmation := False;
    Text := 'AIRK had already begun this setup. It continues with the folders you chose the first time.';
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
     (PlanAction <> 'upgrade') and (PlanAction <> 'replace') and (PlanAction <> 'new-settings') then
    RaiseException('Invalid native AIRK setup action.');
  ReadRetiredRegistration(Operation);
  SettledPredecessor := ReadText(ExtractFileDir(Operation) + '\settled-predecessor.txt');
  NeedsAcknowledgement := PlanFlag('needs-predecessor-acknowledgement');
  NeedsSettingsConfirmation := PlanAction = 'new-settings';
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
  PlanOrphanProgram := '';
  if OriginalUninstallRegistrationPresent and RetiredRegistrationMatches then
    Text := Text + #13#10 + 'Setup will remove the verified retired AIRK entry from Windows Installed apps.'
  else if OriginalUninstallRegistrationPresent and OrphanedRegistrationMatches(PlanOrphanProgram) then
    Log('Verified leftover Windows Installed apps entry for deleted AIRK folder ' + PlanOrphanProgram);
  if (SettledPredecessor = '') and not PlacementRegistrationAllowed then begin
    if PlacementKind = 'install' then begin
      if RegisteredUninstallerPresent then
        Text := Text + #13#10 + 'Finish the original Windows uninstall and its registration cleanup before installing again.'
      else
        Text := Text + #13#10 + 'The AIRK installation or Windows uninstall entry changed during review. Review setup again.';
    end else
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

function RemoveSinglePathEntry(const Value, TargetEntry: String; var Cleaned: String): Boolean;
var
  Parts: TArrayOfString;
  I, MatchCount, Kept: Integer;
begin
  Result := False;
  Cleaned := Value;
  Parts := PathParts(Value);
  MatchCount := 0;
  Kept := 0;
  Cleaned := '';
  for I := 0 to GetArrayLength(Parts) - 1 do begin
    if CompareText(ComparablePathEntry(Parts[I]), ComparablePathEntry(TargetEntry)) = 0 then
      MatchCount := MatchCount + 1
    else begin
      if Kept > 0 then Cleaned := Cleaned + ';';
      Cleaned := Cleaned + Parts[I];
      Kept := Kept + 1;
    end;
  end;
  if MatchCount = 1 then
    Result := True
  else
    Cleaned := Value;
end;

procedure RemoveOrphanUserPath(const OrphanProgram: String);
var
  OldEntry, Before, Cleaned: String;
  HadValue: Boolean;
begin
  OldEntry := OrphanProgram + '\bin';
  if (not PathDefinitelyMissingOnConnectedDrive(OrphanProgram)) or
     (not PathDefinitelyMissingOnConnectedDrive(OldEntry)) then
    RaiseException('The deleted AIRK folder ' + OrphanProgram + ' changed during setup. Review the folder and run Setup again.');
  Before := ReadUserPath(HadValue);
  if not HadValue then Exit;
  if RemoveSinglePathEntry(Before, OldEntry, Cleaned) then begin
    WriteUserPath(Before, HadValue, Cleaned, False);
    Log('Removed leftover user PATH entry for deleted AIRK folder ' + OldEntry);
  end else if HasPathEntry(Before, OldEntry) then
    Log('Leftover user PATH entry ' + OldEntry + ' appeared more than once and was left unchanged.');
end;

function MatchesManagementShortcut(const TargetPath, ExpectedTarget, Arguments, Description: String): Boolean;
begin
  Result := (CompareText(TargetPath, ExpectedTarget) = 0) and
    (Arguments = 'open') and
    (Description = 'Open the AIRK admin pages in your browser');
end;

procedure RetireOrphanManagementShortcut(const OrphanProgram: String);
var
  Previous, OrphanTarget: String;
  Shell, Shortcut: Variant;
begin
  OrphanTarget := OrphanProgram + '\bin\airk.exe';
  if (not PathDefinitelyMissingOnConnectedDrive(OrphanProgram)) or
     (not PathDefinitelyMissingOnConnectedDrive(OrphanTarget)) then
    RaiseException('The deleted AIRK folder ' + OrphanProgram + ' changed during setup. Review the folder and run Setup again.');
  Previous := ExpandConstant('{userprograms}\AIRK Admin.lnk');
  if not FileExists(Previous) then Exit;
  try
    Shell := CreateOleObject('WScript.Shell');
    Shortcut := Shell.CreateShortcut(Previous);
    if MatchesManagementShortcut(Shortcut.TargetPath, OrphanTarget,
      Shortcut.Arguments, Shortcut.Description) then
      if not DeleteFile(Previous) then
        Log('The earlier AIRK shortcut could not be removed.');
  except
    Log('The earlier AIRK shortcut could not be reviewed.');
  end;
end;

procedure RetireOrphanRegistration(var OrphanProgram: String);
var
  ConfirmedProgram: String;
begin
  if not OrphanedRegistrationMatches(OrphanProgram) then
    RaiseException('The Windows AIRK uninstall entry does not match the verified retired uninstaller.');
  RemoveOrphanUserPath(OrphanProgram);
  RetireOrphanManagementShortcut(OrphanProgram);
  ConfirmedProgram := '';
  if (not OrphanedRegistrationMatches(ConfirmedProgram)) or
     (CompareText(ConfirmedProgram, OrphanProgram) <> 0) then
    RaiseException('The deleted AIRK folder ' + OrphanProgram + ' changed during setup. Review the folder and run Setup again.');
  if not DeleteRetiredRegistration then
    RaiseException('Setup could not remove the verified retired AIRK entry from Windows Installed apps.');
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
    RecordOwnEntry(Folder, True);
    RestrictToUser(Folder);
    ProjectionOperation := Folder + '\operation-request.json';
    ProjectionOriginalSHA := GetSHA256OfFile(Operation);
    if not FileCopy(Operation, ProjectionOperation, True) then
      RaiseException('The original recovery request could not be retained for this producer.');
    RecordOwnEntry(ProjectionOperation, False);
    if GetSHA256OfFile(ProjectionOperation) <> ProjectionOriginalSHA then
      RaiseException('The original recovery request changed while retaining its exact bytes.');
    Inventory := ExtractFileDir(Operation) + '\payload-inventory.json';
    if not FileCopy(Inventory, Folder + '\payload-inventory.json', True) then
      RaiseException('The original raw recovery inventory is missing; preserve the original recovery folder.');
    RecordOwnEntry(Folder + '\payload-inventory.json', False);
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

function ExistingOperationRequest(const Operation: String): String;
begin
  Result := Operation;
  if (Operation <> '') and not FileExists(Result) and FileExists(ExtractFileDir(Operation) + '\operation-request.json') then
    Result := ExtractFileDir(Operation) + '\operation-request.json';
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
  Operation := ExistingOperationRequest(Operation);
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
  if (ApprovedAction = 'new-settings') and (PlanAction <> 'new-settings') then begin
    Result := 'setup_action_changed: you approved starting with new settings, but Setup no longer offers it. Review Setup again.';
    Exit;
  end;
  if NeedsSettingsConfirmation and (ApprovedAction <> 'new-settings') then begin
    Result := 'state_database_damaged: The AIRK settings database is damaged. Open Setup and approve starting with new settings. Nothing was changed.';
    Exit;
  end;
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
     (ApprovedAction <> 'upgrade') and (ApprovedAction <> 'replace') and (ApprovedAction <> 'resume') and (ApprovedAction <> 'new-settings') then
    RaiseException('/AIRKAPPROVE needs install, repair, upgrade, replace, resume or new-settings.');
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
  ContinueSetupText := 'AIRK had already begun this setup. It continues with the folders you chose the first time.' + #13#10#13#10 +
    'Program: ' + WizardForm.DirEdit.Text + #13#10 + 'Index data: ' + Data + #13#10 +
    'Service state: ' + State + #13#10 + 'Cache: ' + Cache + #13#10 + 'Logs: ' + Logs;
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
    (ReturnToSettingsLocations and ((PageID = AliasPage.ID) or (PageID = DisclosurePage.ID))) or
    ((RecoveryOperation <> '') and
     ((PageID = wpSelectDir) or (PageID = DataPage.ID) or (PageID = AliasPage.ID) or (PageID = DisclosurePage.ID)));
end;

{ ---------- Wizard: data locations and the U13 disclosure ---------- }

procedure AcknowledgeClicked(Sender: TObject);
begin
  WizardForm.NextButton.Enabled := (not (NeedsAcknowledgement or NeedsSettingsConfirmation)) or AcknowledgeBox.Checked;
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
  ReadyMemoHeight := WizardForm.ReadyMemo.Height;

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

procedure SetDisclosure(const Text: String);
begin
  AcknowledgeBox.Caption := 'I accept the removals and the loss of index data described above.';
  if NeedsSettingsConfirmation then begin
    DisclosurePage.Caption := 'AIRK settings need your approval';
    DisclosurePage.Description := 'Read what Setup will do before you continue.';
    AcknowledgeBox.Caption := 'I agree to start with new AIRK settings.';
  end else if NeedsAcknowledgement then begin
    DisclosurePage.Caption := 'Earlier AIRK installations';
    DisclosurePage.Description := 'Review what this installation changes before anything is changed.';
  end else begin
    DisclosurePage.Caption := 'Review the installation plan';
    DisclosurePage.Description := 'Setup has not changed anything yet. Read what it will do, then click Next.';
  end;
  DisclosureMemo.Text := Text;
  AcknowledgeBox.Checked := False;
  AcknowledgeBox.Visible := NeedsAcknowledgement or NeedsSettingsConfirmation;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  Text: String;
  Collision: Boolean;
begin
  Result := True;
  { Silent setup reviews the same plan in PrepareToInstall. }
  if WizardSilent then Exit;
  if CurPageID = AliasPage.ID then begin
    { Silent setup selects in Prepare; the preview below is interactive. }
    if SkipPathAliasCheck or (Trim(AliasPage.Values[0]) = '') then Exit;
    try
      PlanProgressPage.Caption := 'Checking the AIRK command shortcut';
      PlanProgressPage.Description := 'Setup is checking whether the chosen shortcut name is available.';
      PlanProgressPage.SetText('This can take a minute. Setup has not stopped.', '');
      PlanProgressPage.Show;
      try
        PlanProgressPage.Animate;
        Text := ProbeAlias(AliasFlags);
        Collision := Text = 'collision';
        if Collision then
          Text := ProbeAlias('--auto-cli-alias --cli-alias-search-path ' + QuoteArgument(AliasOriginalPath));
      finally
        PlanProgressPage.Hide;
      end;
      if Collision then begin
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
      PlanProgressPage.Caption := 'Checking AIRK data locations';
      PlanProgressPage.Description := 'Setup is checking the chosen folders and looking for earlier AIRK installations.';
      PlanProgressPage.SetText('This can take a minute. Setup has not stopped.', '');
      PlanProgressPage.Show;
      try
        PlanProgressPage.Animate;
        Result := LoadPlan(Text);
        if Result and (RecoveryOperation <> '') then begin
          ConfigureRecovery;
          Text := ContinueSetupText;
        end;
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
      SetDisclosure(Text);
      ExpiredReviewNeedsApproval := False;
      ContinuationLookupPending := False;
      ReviewRequiresPages := False;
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
  if MissingIndexAdvice <> '' then
    Result := Result + #13#10 + 'Your saved service settings and any healthy indexes were kept.' + #13#10 +
      MissingIndexAdvice
  else if PreservedIndexes then
    Result := Result + #13#10 + 'Your indexes and saved service settings were kept.'
  else if OldFormats or Refused then begin
    Result := Result + #13#10 + 'Your saved service settings and any healthy indexes were kept. ';
    if Refused then
      Result := Result + 'AIRK could not queue a rebuild for every index. Try Rebuild index in AIRK Management. '
    else
      Result := Result + 'AIRK queued these indexes for rebuilding. Check their status in AIRK Management. ';
    Result := Result + 'If the rebuild fails, open the Storage page for the folder in AIRK Management and choose Review removal, then Remove folder. Use Add folder with a new name and check its exclusions and other settings.';
  end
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

procedure ShowRefreshedSettingsPlan;
var
  Text: String;
  Usable: Boolean;
begin
  RefreshSettingsPlan := False;
  WizardForm.NextButton.Enabled := False;
  WizardForm.BackButton.Enabled := False;
  WizardForm.PageNameLabel.Caption := 'Review the updated AIRK plan';
  WizardForm.PageDescriptionLabel.Caption := 'Read the new plan before clicking Install.';
  WizardForm.ReadyMemo.Text := 'Setup is checking your settings and folders again.';
  try
    Usable := LoadPlan(Text);
    if RecoveryOperation <> '' then begin
      RecoveryOperation := '';
      Usable := False;
      Text := 'Another AIRK setup is unfinished. Review the data locations before continuing.';
    end;
  except
    Usable := False;
    Text := GetExceptionMessage;
  end;
  WizardForm.BackButton.Enabled := True;
  if not Usable then begin
    ReviewRequiresPages := True;
    ReturnToSettingsLocations := True;
    SettingsLocationsError := Text;
    WizardForm.ReadyMemo.Text := Text;
    PostWizardMessage(WizardForm.BackButton.Handle, $00F5, 0, 0);
    Exit;
  end;
  if (PlanAction = 'reuse') and ChooseReuse then begin
    LeaveUnchanged := True;
    WizardForm.Close;
    Exit;
  end;
  ReviewRequiresPages := False;
  SetDisclosure(Text);
  WizardForm.ReadyMemo.Text := Text;
  if AcknowledgeBox.Visible then begin
    AcknowledgeBox.Parent := WizardForm.ReadyMemo.Parent;
    WizardForm.ReadyMemo.Height := ReadyMemoHeight - ScaleY(32);
    AcknowledgeBox.SetBounds(WizardForm.ReadyMemo.Left,
      WizardForm.ReadyMemo.Top + WizardForm.ReadyMemo.Height + ScaleY(6),
      WizardForm.ReadyMemo.Width, ScaleY(24));
  end;
  AcknowledgeClicked(nil);
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID <> wpReady) and (AcknowledgeBox.Parent <> DisclosurePage.Surface) then begin
    AcknowledgeBox.Parent := DisclosurePage.Surface;
    AcknowledgeBox.SetBounds(0, DisclosurePage.SurfaceHeight - ScaleY(30),
      DisclosurePage.SurfaceWidth, ScaleY(24));
    WizardForm.ReadyMemo.Height := ReadyMemoHeight;
  end;
  if (CurPageID = DataPage.ID) and ReturnToSettingsLocations then begin
    ReturnToSettingsLocations := False;
    MsgBox(RecoveryDialogText(SettingsLocationsError), mbError, MB_OK);
  end;
  if (CurPageID = wpReady) and RefreshSettingsPlan then
    ShowRefreshedSettingsPlan;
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

function PrepareToInstallAttempt: String;
var
  Text, AliasArguments, ReviewArguments, OrphanProgram, SettingsArguments: String;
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
    SettingsArguments := '';
    if NeedsSettingsConfirmation then begin
      if WizardSilent then Usable := ApprovedAction = 'new-settings'
      else Usable := AcknowledgeBox.Checked;
      if not Usable then begin
        Result := 'state_database_damaged: Review and approve starting with new AIRK settings before continuing.';
        Exit;
      end;
      SettingsArguments := ' --confirm-damaged-state-reset';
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
    if RunSetup(PreflightImage(SetupOperation), SetupOperation, '--confirm-review' + WaitArgument + ReviewArguments + SettingsArguments) <> 0 then begin
      Result := SetupFailure(SetupOperation);
      UseFinishedInstallation(Result);
      Exit;
    end;
    if FreshInstall and (SettledPredecessor = '') and OriginalUninstallRegistrationPresent then begin
      { Confirm the settled native proof again under the wrapper lease before
        admitting or changing registration, so a drive disconnect or folder
        change since review surfaces the fresh native refusal. }
      if RunSetup(PreflightImage(SetupOperation), ReviewOperation,
        '--plan --managed-placement-review --review-program-explicit --review-data-base ' + QuoteArgument(ReviewedDataBase) +
        ' --review-state-base ' + QuoteArgument(ReviewedStateBase) +
        ' --review-cache-base ' + QuoteArgument(ReviewedCacheBase) +
        ' --review-logs-base ' + QuoteArgument(ReviewedLogsBase) + ReviewedUnchosen) <> 0 then
        RaiseException(SetupFailure(ReviewOperation));
      if PlanFlag('has-location-problems') or PlanFlag('has-blockers') then begin
        Text := Trim(ReadText(ExtractFileDir(ReviewOperation) + '\plan.txt'));
        if Text = '' then Text := 'The AIRK installation changed. Review setup again.';
        RaiseException(Text);
      end;
      if (PlanScalar('storage') <> ReviewedStorage) or
         (PlanScalar('transition') <> ReviewedTransition) or
         (PlanScalar('prior-record-sha256') <> ReviewedPrior) or
         (FullLocationsJson(PlanScalar('location-program'), PlanScalar('location-data'),
           PlanScalar('location-state'), PlanScalar('location-cache'), PlanScalar('location-logs')) <> ReviewedLocations) then
        RaiseException('The AIRK installation changed. Review setup again.');
      if not PlacementRegistrationAllowed then begin
        if RegisteredUninstallerPresent then
          RaiseException('Finish the original Windows uninstall and its registration cleanup before installing again.');
        RaiseException('The AIRK installation or Windows uninstall entry changed. Review setup again.');
      end;
    end else if not (FreshInstall and (SettledPredecessor <> '')) and not PlacementRegistrationAllowed then begin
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
      if RegisteredUninstallerPresent then
        Result := 'Finish the original Windows uninstall and its registration cleanup before installing again.'
      else
        Result := 'The AIRK installation or Windows uninstall entry changed. Review setup again.';
      Exit;
    end;
    if FreshInstall and OriginalUninstallRegistrationPresent then begin
      ReadRetiredRegistration(SetupOperation);
      OrphanProgram := '';
      if RetiredRegistrationMatches then begin
        if not DeleteRetiredRegistration then
          RaiseException('Setup could not remove the verified retired AIRK entry from Windows Installed apps.');
        Log('Setup removed the verified retired AIRK entry from Windows Installed apps.');
      end else begin
        RetireOrphanRegistration(OrphanProgram);
        Log('Setup removed the leftover Windows Installed apps entry for deleted AIRK folder ' + OrphanProgram);
      end;
    end;
    { Retirement and the drain run before any file is replaced (section 9.6). }
    AliasArguments := '';
    if FreshInstall then AliasArguments := AliasFlags;
    if AliasArguments <> '' then AliasArguments := ' ' + AliasArguments;
    if RunSetup(PreflightImage(SetupOperation), SetupOperation, '--prepare' + WaitArgument +
      ReviewArguments + AliasArguments + SettingsArguments) <> 0 then begin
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

{ ReadError is the system's reason when the file is there and cannot be read. }
function ReadUninstallDigest(const Path, Digest: String; var ReadError: String): Boolean;
begin
  Result := False;
  ReadError := '';
  if FileExists(Path) then begin
    try
      Result := CompareText(GetSHA256OfFile(Path), Digest) = 0;
    except
      if FileExists(Path) then ReadError := GetExceptionMessage;
      Log('AIRK could not read a candidate recovery file at ' + Path);
    end;
  end;
end;

function MatchesUninstallDigest(const Path, Digest: String): Boolean;
var
  ReadError: String;
begin
  Result := ReadUninstallDigest(Path, Digest, ReadError);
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

{ A file that cannot be read may be intact, so nothing is repaired or moved yet. }
function RemovalNeedsFile(const Path, ReadError: String): String;
begin
  if ReadError <> '' then
    Result := 'AIRK was not removed and nothing was changed. AIRK could not read this program file: ' + Path +
      ' (' + ReadError + '). Close any program using the file and check that you can read it. Then try removing AIRK again.'
  else
    Result := 'AIRK was not removed and nothing was changed. This program file is missing or changed: ' + Path +
      '. Repair AIRK first, then uninstall it again. To repair it, run the AIRK {#AirkVersion} installer and choose Repair. ' +
      'If the file is still there, move it to another folder before the repair.';
end;

function UninstallSourceImage: String;
var
  Installed, ReadError: String;
begin
  RetainedUninstallInventory := '';
  Result := ExpandConstant('{param:AIRKRECOVERYIMAGE|}');
  if ExpandConstant('{param:AIRKOPERATION|}') = '' then begin
    Installed := ExpandConstant('{app}\service\airksvc.exe');
    Result := Installed;
    if DefinitelyMissing(Result) then
      Result := FindRetainedUninstallSource;
    if not ReadUninstallDigest(Result, '{#AirkBinarySHA}', ReadError) then begin
      { A retained copy says nothing about the installed program file. }
      if Result <> Installed then ReadError := '';
      RaiseException(RemovalNeedsFile(Installed, ReadError));
    end;
  end else if Result = '' then
    Result := InstalledBinary('service\airksvc.exe', '{#AirkBinarySHA}');
  if (Result = '') or not MatchesUninstallDigest(Result, '{#AirkBinarySHA}') then
    RaiseException('The exact verified retained removal image is missing or changed; preserve the original recovery folder.');
end;

{ Uninstall cannot extract setup-only resources. Retain the installed verified
  image outside the tracked program before native removal begins. }
function RetainedInstalledImage(const Operation: String): String;
var
  Source, Inventory, SourceInventory, ReadError: String;
begin
  Source := UninstallSourceImage;
  Result := SetupPrivateFolder + '\airk-setup.exe';
  if not FileCopy(Source, Result, True) then
    RaiseException('AIRK could not retain its verified uninstall image.');
  RecordOwnEntry(Result, False);
  if CompareText(GetSHA256OfFile(Result), '{#AirkBinarySHA}') <> 0 then
    RaiseException('The retained uninstall image changed.');
  Inventory := ExtractFileDir(Operation) + '\payload-inventory.json';
  if not FileExists(Inventory) then begin
    SourceInventory := RetainedUninstallInventory;
    if SourceInventory = '' then SourceInventory := ExpandConstant('{app}\payload-inventory.json');
    if not ReadUninstallDigest(SourceInventory, '{#AirkInventorySHA}', ReadError) then begin
      if (RetainedUninstallInventory = '') and (ExpandConstant('{param:AIRKOPERATION|}') = '') then
        RaiseException(RemovalNeedsFile(SourceInventory, ReadError));
      if ReadError <> '' then RaiseException(ReadError);
      RaiseException('The original uninstall inventory is missing or changed; preserve the original recovery folder.');
    end;
    if not FileCopy(SourceInventory, Inventory, True) then
      RaiseException('AIRK could not retain its original uninstall inventory.');
    RecordOwnEntry(Inventory, False);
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

{ The native summary starts with the complete missing-index instruction when applicable. }
function ReadMissingIndexAdvice(const Operation: String): String;
var
  Summary, Line: String;
  BreakAt, I: Integer;
begin
  Result := '';
  Summary := ReadSetupNotice(ExtractFileDir(Operation) + '\leftovers-summary.txt');
  if Pos('AIRK cannot rebuild the index', Summary) <> 1 then Exit;
  { The missing index line can be followed by queued rebuilds and a first-index notice. }
  for I := 1 to 3 do begin
    BreakAt := Pos(#13#10, Summary);
    if BreakAt = 0 then Line := Summary
    else Line := Copy(Summary, 1, BreakAt - 1);
    if I > 1 then begin
      if (Pos('AIRK queued these indexes for rebuilding.', Line) <> 1) and
         (Pos('AIRK has not indexed this folder yet:', Line) <> 1) and
         (Pos('AIRK has not indexed these folders yet:', Line) <> 1) then Exit;
      Result := Result + #13#10;
    end;
    Result := Result + Line;
    if BreakAt = 0 then Exit;
    Summary := Copy(Summary, BreakAt + 2, Length(Summary));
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
  OKButton, ReportButton, CancelButton: TNewButton;
  Reviewing: Boolean;
begin
  Result := False;
  Reviewing := Caption = 'Review the new AIRK setup plan';
  { MONITORINFO is 40 bytes on both Windows architectures. }
  Info.Size := 40;
  { Inno has destroyed the uninstall progress form before usDone. }
  if IsUninstaller then NoticeParent := GetDesktopWindow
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
    if Reviewing then Memo.Text := Notice else
      Memo.Text := Copy(Notice, 1, SetupNoticeTextLimit);

    OKButton := TNewButton.Create(Form);
    OKButton.Parent := Form;
    OKButton.Caption := 'OK';
    OKButton.SetBounds(Form.ClientWidth - ScaleX(92), Form.ClientHeight - ScaleY(36),
      ScaleX(80), ScaleY(24));
    OKButton.Anchors := [akRight, akBottom];
    OKButton.Default := True;
    OKButton.Cancel := not Reviewing;
    OKButton.ModalResult := mrOk;
    if Reviewing then begin
      OKButton.Caption := 'Install';
      OKButton.Default := False;
      CancelButton := TNewButton.Create(Form);
      CancelButton.Parent := Form;
      CancelButton.Caption := 'Cancel';
      CancelButton.SetBounds(OKButton.Left - ScaleX(88), OKButton.Top, ScaleX(80), ScaleY(24));
      CancelButton.Anchors := [akRight, akBottom];
      CancelButton.Cancel := True;
      CancelButton.ModalResult := mrCancel;
    end;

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
    if Reviewing then Result := Form.ShowModal = mrOk
    else begin
      Form.ShowModal;
      Result := True;
    end;
  finally
    Form.Free;
  end;
end;

function RetryPreparedSetup(const Refusal: String): String;
var
  Text, Original, OriginalHash: String;
  Continuing: Boolean;
begin
  Result := Refusal;
  Continuing := Pos('setup_review_refused: resume the original admitted operation', Refusal) = 1;
  Original := SetupOperation;
  OriginalHash := GetSHA256OfFile(Original);
  ExpiredReviewNeedsApproval := not Continuing;
  ContinuationLookupPending := Continuing;
  if not LoadPlan(Text) then begin
    Result := Text;
    Exit;
  end;
  if RecoveryOperation <> '' then begin
    if GetSHA256OfFile(RecoveryOperation) <> OriginalHash then begin
      DiscardProjection;
      RecoveryOperation := '';
      ReviewRequiresPages := True;
      Result := 'Another AIRK setup is unfinished. Go back to the data locations page and click Next to review it.';
      Exit;
    end;
    ConfigureRecovery;
    Text := ContinueSetupText;
    Log(ContinueSetupText);
    MsgBox(ContinueSetupText, mbInformation, MB_OK);
  end else if Continuing then begin
    ReviewRequiresPages := True;
    Result := 'AIRK could not confirm the original setup. Go back to the data locations page and click Next to review it.';
    Exit;
  end else if NeedsAcknowledgement or NeedsSettingsConfirmation then begin
    ReviewRequiresPages := True;
    Result := 'The previous review expired. Go back to the data locations page and click Next to review the new plan.';
    Exit;
  end else begin
    if (PlanAction = 'reuse') and ChooseReuse then begin
      SetupOperation := '';
      FinishUnchanged(InstalledAlreadyText);
    end;
    if not ShowSetupNotice('Review the new AIRK setup plan',
      'The previous review expired. Setup checked the chosen folders again. Read the new plan before you click Install.' + #13#10#13#10 +
      Text, '') then begin
      Result := 'The new setup plan was not approved. Go back to the data locations page and click Next to review it.';
      Exit;
    end;
  end;
  DisclosureMemo.Text := Text;
  ExpiredReviewNeedsApproval := False;
  ContinuationLookupPending := False;
  Result := PrepareToInstallAttempt;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  if ReviewRequiresPages then begin
    Result := 'Go back to the data locations page and click Next to review Setup before installing.';
    Exit;
  end;
  if ContinuationLookupPending then
    Result := 'setup_review_refused: resume the original admitted operation'
  else if ExpiredReviewNeedsApproval then Result := 'setup_operation_refused: setup_operation_expired'
  else Result := PrepareToInstallAttempt;
  if Result = '' then Exit;
  ReleaseWrapperLease;
  DiscardProjection;
  if WizardSilent then Exit;
  if (Pos('setup_review_refused: resume the original admitted operation', Result) = 1) or
     (Pos('setup_operation_refused: setup_operation_expired', Result) = 1) then begin
    try
      Result := RetryPreparedSetup(Result);
    except
      Result := GetExceptionMessage;
    end;
    if Result = '' then Exit;
    ReleaseWrapperLease;
    DiscardProjection;
  end;
  if (Pos('setup_review_changed: settings_offer_changed:', Result) = 1) or
     (Pos('setup_action_changed: settings_offer_changed:', Result) = 1) then begin
    RefreshSettingsPlan := True;
    Result := 'The AIRK settings changed after review. Click Back to see the new plan.';
  end;
end;

procedure ShowLeftoversNotice(const Summary, ReportPath: String);
begin
  if Summary = '' then Exit;
  if not ShowSetupNotice('AIRK setup leftovers', Summary, ReportPath) then
    MsgBox('The AIRK leftover summary could not be displayed. See leftovers.txt beside the retained setup request if the report is available.',
      mbInformation, MB_OK);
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
  ShowLeftoversNotice(Summary, ReportPath);
end;

type
  TCleanupHandles = array of THandle;
  TCleanupAclSize = record
    Count, BytesInUse, BytesFree: Cardinal;
  end;
  TCleanupAce = record
    Kind, Flags: Byte;
    Size: Word;
    Mask: Cardinal;
  end;

function CleanupSecurityInfo(Handle: THandle; ObjectType, SecurityInfo: Cardinal;
  var Owner: THandle; Group: THandle; var Dacl: THandle; Sacl: THandle; var Descriptor: THandle): Cardinal;
  external 'GetSecurityInfo@advapi32.dll stdcall';
function CleanupAclSize(Dacl: THandle; var Size: TCleanupAclSize; Bytes, InfoClass: Cardinal): Boolean;
  external 'GetAclInformation@advapi32.dll stdcall';
function CleanupGetAce(Dacl: THandle; Index: Cardinal; var Ace: THandle): Boolean;
  external 'GetAce@advapi32.dll stdcall';
procedure CleanupReadAce(var Value: TCleanupAce; Ace: THandle; Bytes: Cardinal);
  external 'RtlMoveMemory@kernel32.dll stdcall';
function CleanupWellKnownSid(Sid: THandle; Kind: Cardinal): Boolean;
  external 'IsWellKnownSid@advapi32.dll stdcall';
function CleanupParseSid(Sid: String; var Value: THandle): Boolean;
  external 'ConvertStringSidToSidW@advapi32.dll stdcall';

function CleanupTrustedSid(Sid, User, TrustedInstaller: THandle): Boolean;
begin
  Result := RelayEqualSid(Sid, User) or CleanupWellKnownSid(Sid, 22) or
    CleanupWellKnownSid(Sid, 26);
  if not Result and (TrustedInstaller <> 0) then
    Result := RelayEqualSid(Sid, TrustedInstaller);
end;

function CleanupProtectedAcl(Dacl, Owner, User, TrustedInstaller: THandle;
  DirectParent, VolumeRoot: Boolean): Boolean;
var
  Ace: THandle;
  Acl: TCleanupAclSize;
  Entry: TCleanupAce;
  Mutation, I: Cardinal;
begin
  Result := False;
  if (Owner = 0) or (Dacl = 0) then Exit;
  if not CleanupTrustedSid(Owner, User, TrustedInstaller) then Exit;
  if not CleanupAclSize(Dacl, Acl, 12, 2) then Exit;
  { The immediate parent cannot grant foreign additions or inherit them into
    the stage. Other ancestors cannot grant replacement of existing names.
    A volume root itself cannot be removed, so only rights affecting control
    of the volume root or deletion of its children matter at that level. }
  if DirectParent then Mutation := $500D0156
  else if VolumeRoot then Mutation := $500C0040
  else Mutation := $500D0150;
  I := 0;
  while I < Acl.Count do begin
    if not CleanupGetAce(Dacl, I, Ace) or (Ace = 0) then Exit;
    CleanupReadAce(Entry, Ace, 8);
    if Entry.Kind <> 1 then begin
      if (Entry.Kind <> 0) or (Entry.Size < 16) then Exit;
      if (DirectParent or ((Entry.Flags and $08) = 0)) and ((Entry.Mask and Mutation) <> 0) then
        { Owner Rights applies to the owner checked above. }
        if not CleanupTrustedSid(Ace + 8, User, TrustedInstaller) and
          not CleanupWellKnownSid(Ace + 8, 71) then Exit;
    end;
    I := I + 1;
  end;
  Result := True;
end;

function CleanupProtectedParent(Handle: THandle; DirectParent, VolumeRoot: Boolean): Boolean;
var
  Token, Owner, Dacl, Descriptor, TrustedInstaller: THandle;
  User: TRelayTokenUser;
  Written: Cardinal;
begin
  Result := False;
  if not RelayOpenToken(RelayCurrentProcess, $0008, Token) then Exit;
  try
    if not RelayTokenUser(Token, 1, User, 100, Written) then Exit;
    if CleanupSecurityInfo(Handle, 1, 5, Owner, 0, Dacl, 0, Descriptor) <> 0 then Exit;
    TrustedInstaller := 0;
    try
      { Windows services can own an ancestor such as the system drive root. }
      if not DirectParent then
        if not CleanupParseSid('S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464',
          TrustedInstaller) then Exit;
      Result := CleanupProtectedAcl(Dacl, Owner, User.SID, TrustedInstaller, DirectParent, VolumeRoot);
    finally
      if TrustedInstaller <> 0 then RelayFree(TrustedInstaller);
      RelayFree(Descriptor);
    end;
  finally
    CloseHandle(Token);
  end;
end;

procedure PinCleanupParents(const Parent: String; var Handles: TCleanupHandles);
var
  Paths: array of String;
  Folder, Next: String;
  Handle: THandle;
  Info: TRelayFileInfo;
  I: Integer;
begin
  if (Copy(Parent, 2, 2) <> ':\') or (GetDriveTypeW(Copy(Parent, 1, 3)) <> 3) then
    RaiseException('Setup could not verify the cleanup program folder.');
  Folder := RemoveBackslashUnlessRoot(Parent);
  repeat
    I := GetArrayLength(Paths);
    SetArrayLength(Paths, I + 1);
    Paths[I] := Folder;
    if Length(Folder) = 3 then Break;
    Next := ExtractFileDir(Folder);
    if (Length(Next) < 3) or (Next = Folder) then
      RaiseException('Setup could not verify the cleanup program folder.');
    Folder := Next;
  until False;

  for I := GetArrayLength(Paths) - 1 downto 0 do begin
    { No reparse points and no delete sharing for any name in the path. }
    Handle := CreateFileW(Paths[I], $00020080, 3, 0, 3, $02200000, 0);
    if Handle = $FFFFFFFF then
      RaiseException('Setup could not open the cleanup program parent ' + Paths[I] + '.');
    SetArrayLength(Handles, GetArrayLength(Handles) + 1);
    Handles[GetArrayLength(Handles) - 1] := Handle;
    if not RelayFileInfo(Handle, Info) or ((Info.Attributes and $410) <> $10) or
      not CleanupProtectedParent(Handle, I = 0, Length(Paths[I]) = 3) then
      RaiseException('Setup could not verify the cleanup program parent ' + Paths[I] + '.');
  end;
end;

function RetireFinishedSetup(const Operation: String; var ReportOperation, Diagnostic: String): String;
var
  Helper, Source, Folder, SavedRequest, Text, Arguments, RelaySource, PreviousRelay: String;
  Parent, Candidate, Stage: String;
  ParentHandles: TCleanupHandles;
  StageHandle, HelperHandle: THandle;
  Output: TExecOutput;
  I, Code: Integer;
begin
  Result := '';
  ReportOperation := Operation;
  Diagnostic := '';
  Stage := '';
  Helper := '';
  StageHandle := 0;
  HelperHandle := 0;
  try
    try
      { Temp can grant other accounts permission to replace a child directory.
        Stage beside the recovery folders, outside the directory being retired. }
      Parent := ExpandConstant('{localappdata}');
      PinCleanupParents(Parent, ParentHandles);
      Candidate := AddBackslash(Parent) + 'airk-setup-cleanup-' + NewOperationId;
      if not CreateDir(Candidate) then
        RaiseException('Setup could not create its private cleanup program folder.');
      Stage := Candidate;
      RestrictToUser(Stage);
      StageHandle := OpenOwnedRelay(Stage, True, False);
      if (StageHandle = 0) or not CleanupProtectedParent(StageHandle, True, False) then
        RaiseException('Setup could not verify the cleanup program folder.');
      Helper := AddBackslash(Stage) + 'airk-setup.exe';
      Source := SetupPrivateFolder + '\airk-setup.exe';
      if not CopyFileW(Source, Helper, True) then
        RaiseException('Setup could not stage the verified cleanup program.');
      HelperHandle := OpenOwnedRelayWithSharing(Helper, False, False, 1);
      if HelperHandle = 0 then
        RaiseException('Setup could not hold the verified cleanup program.');
      SavedRequest := Operation;
      if CompareText(ExtractFileDir(ExtractFileDir(SavedRequest)), SetupPrivateFolder) <> 0 then
        SavedRequest := PrivateProjectionOperation(Operation);
      ReportOperation := SavedRequest;
      Folder := ExpandConstant('{tmp}\airk-cleanup-notice');
      Arguments := '__airk_role setup --operation ' + QuoteArgument(SavedRequest) + ' --retire-finished-setup';
      try
        if not CreateDir(Folder) then RaiseException('Setup could not create its temporary cleanup report folder.');
        RestrictToUser(Folder);
        Arguments := Arguments + ' --projection-dir ' + QuoteArgument(Folder);
      except
        Log(GetExceptionMessage);
        Folder := '';
      end;
      if CompareText(GetSHA256OfFile(Helper), '{#AirkBinarySHA}') <> 0 then
        RaiseException('The temporary cleanup program did not match this installer.');
      { The result is already delivered and all platform steps are done. The
        cleanup process takes this same lease before it inspects the operation. }
      ReleaseWrapperLease;
      RelaySource := '';
      if not IsUninstaller then RelaySource := ExpandConstant('{srcexe}');
      if CompareText(ExtractFileName(RelaySource), 'headless-setup.exe') <> 0 then RelaySource := '';
      PreviousRelay := GetEnv('AIRK_SETUP_RUNNING_RELAY');
      SetCleanupEnvironment('AIRK_SETUP_RUNNING_RELAY', RelaySource);
      try
        if not ExecAndCaptureOutput(Helper, Arguments, Stage, SW_HIDE,
          ewWaitUntilTerminated, Code, Output) then
          RaiseException('Setup could not start the cleanup program.');
      finally
        SetCleanupEnvironment('AIRK_SETUP_RUNNING_RELAY', PreviousRelay);
      end;
      Text := '';
      for I := 0 to GetArrayLength(Output.StdErr) - 1 do begin
        Log(Output.StdErr[I]);
        if Length(Text) < SetupNoticeTextLimit then Text := Text + Output.StdErr[I] + #13#10;
      end;
      if Code <> 0 then RaiseException('The cleanup program stopped before finishing.');
      if (Folder <> '') and FileExists(Folder + '\leftovers-summary.txt') then Result := Folder
      else Diagnostic := Text;
    except
      Text := 'Setup finished and kept the recovery files in ' + SetupPrivateFolder + '. ' + GetExceptionMessage;
      Log(Text);
      Diagnostic := Text;
    end;
  finally
    if HelperHandle <> 0 then CloseHandle(HelperHandle);
    if (Helper <> '') and FileExists(Helper) then DeleteFile(Helper);
    if StageHandle <> 0 then CloseHandle(StageHandle);
    if (Stage <> '') and not RemoveDir(Stage) then begin
      Text := 'Setup could not remove its temporary cleanup files in ' + Stage + '.';
      Log(Text);
      if Diagnostic <> '' then Diagnostic := Diagnostic + #13#10;
      Diagnostic := Diagnostic + Text;
    end;
    for I := GetArrayLength(ParentHandles) - 1 downto 0 do
      CloseHandle(ParentHandles[I]);
  end;
end;

procedure ShowCompletedSetupLeftovers(const Operation, NoticeFolder, Diagnostic: String);
var
  Summary, ReportPath: String;
begin
  if NoticeFolder = '' then begin
    if Diagnostic = '' then ShowSetupLeftovers(Operation)
    else begin
      Summary := ReadSetupNotice(ExtractFileDir(Operation) + '\leftovers-summary.txt');
      ReportPath := ExtractFileDir(Operation) + '\leftovers.txt';
      if not FileExists(ReportPath) then ReportPath := '';
      if Summary <> '' then Summary := #13#10 + #13#10 + Summary;
      ShowLeftoversNotice(Diagnostic + Summary, ReportPath);
    end;
    Exit;
  end;
  Summary := ReadSetupNotice(NoticeFolder + '\leftovers-summary.txt');
  ReportPath := ExtractFileDir(Operation) + '\leftovers.txt';
  if not FileExists(ReportPath) or (Pos('Full details: ' + ReportPath, Summary) = 0) then
    ReportPath := NoticeFolder + '\leftovers.txt';
  if not FileExists(ReportPath) then ReportPath := '';
  if Diagnostic <> '' then Summary := Diagnostic + #13#10 + #13#10 + Summary;
  ShowLeftoversNotice(Summary, ReportPath);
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
var
  Backup, NoticeFolder, ReportOperation, CleanupDiagnostic: String;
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
      { Native completion consumes operation.json and retains the original bytes
        under operation-request.json. A resume uses this same retained request. }
      Backup := ExtractFileDir(SetupOperation) + '\operation-request.json';
      StaysStopped := FileExists(ExtractFileDir(Backup) + '\stays-stopped.txt');
      StartConfirmed := StartAfterSetup and not StaysStopped;
      { Only now is it known whether AIRK accepted every new index. }
      if KeepsIndexes or IndexesAgain then ReadIndexOutcome(RecoveryField(Backup, 'keeps-indexes'));
      MissingIndexAdvice := ReadMissingIndexAdvice(Backup);
      AddOwnedUserPath;
      CommandPathAvailable := CommandOnUserPath;
      { Inno has finalized and closed both uninstaller files before ssPostInstall. }
      if RunSetup(PreflightImage(Backup), Backup, '--seal-inno') <> 0 then
        RaiseException('AIRK Service is installed, but its verified removal handoff could not be retained:' + #13#10 +
          SetupFailure(Backup));
      RetirePreviousManagementShortcut;
      if not SaveStringToFile(SetupPrivateFolder + '\wrapper-outcome.txt',
        Utf8Encode('complete' + #10 + 'operation_sha256=' + GetSHA256OfFile(Backup) + #10), False) then
        RaiseException('AIRK could not retain its wrapper completion diagnostic.');
      FinalizationSucceeded := True;
      { The last required step is done, so the result can say so. }
      if ResultTarget <> '' then
        ResultUndelivered := (RunSetup(PreflightImage(Backup), Backup, '--report-complete') <> 0) or
          not DeliverResult;
      if ResultUndelivered then begin
        Log('AIRK Service setup finished, but its result could not be written to ' + ResultTarget);
        if not WizardSilent then
          MsgBox('AIRK Service setup finished, but its result could not be written to ' + ResultTarget,
            mbError, MB_OK);
      end;
      NoticeFolder := '';
      ReportOperation := Backup;
      CleanupDiagnostic := '';
      if not ResultUndelivered then NoticeFolder := RetireFinishedSetup(Backup, ReportOperation, CleanupDiagnostic);
      if not WizardSilent then begin
        try
          ShowCompletedSetupLeftovers(ReportOperation, NoticeFolder, CleanupDiagnostic);
        except
          Log('AIRK could not show its setup leftovers: ' + GetExceptionMessage);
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
    Explanation.Caption := 'Remove everything deletes this installation''s indexes, state, cache and logs. Your source files and earlier folders kept by Setup stay in place.';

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

procedure ReleasePrivateFolderHold;
begin
  if PrivateFolderHold <> 0 then CloseHandle(PrivateFolderHold);
  PrivateFolderHold := 0;
end;

{ Delete what this run wrote in the folder that it made, and then the folder if
  nothing is left in it. The held folder cannot be replaced while its files go.
  The empty folder is then opened again and deleted only when it is the same
  one. The result names a folder that is still there. Nothing proves that the
  rest of it is expendable, so the text never says that it is. }
function DiscardCancelledUninstallFolder: String;
var
  I: Integer;
  Made: TRelayFileInfo;
  Folder: THandle;
  Proven, Deleted: Boolean;
begin
  Result := '';
  if PrivateFolder = '' then Exit;
  ReleaseWrapperLease;
  Proven := False;
  Deleted := False;
  if PrivateFolderHold <> 0 then
    if RelayFileInfo(PrivateFolderHold, Made) then Proven := (Made.Attributes and $410) = $10;
  if Proven then begin
    for I := GetArrayLength(OwnEntries) - 1 downto 0 do DiscardOwnEntry(OwnEntries[I]);
    ReleasePrivateFolderHold;
    Folder := OpenOwnedRelay(PrivateFolder, True, True);
    if SameRelayObject(Folder, Made) and HasNoOtherStream(Folder, True) then
      Deleted := RemoveOwnedRelayFile(Folder);
    if Folder <> 0 then CloseHandle(Folder);
  end;
  SetArrayLength(OwnEntries, 0);
  if Deleted or not DirExists(PrivateFolder) then Exit;
  if Proven then begin
    Folder := OpenOwnedRelay(PrivateFolder, True, False);
    Proven := SameRelayObject(Folder, Made);
    if Folder <> 0 then CloseHandle(Folder);
  end;
  if Proven then
    Result := 'AIRK could not identify or delete everything in its temporary folder ' + PrivateFolder +
      ', so it kept the folder. Check what is in it before you delete it.'
  else
    Result := 'AIRK could not confirm that the folder ' + PrivateFolder +
      ' is its own temporary folder, so it did not delete it. Do not delete it unless you know what is in it.';
end;

{ A new removal was refused before native setup admitted it, so nothing can be
  continued. Return the refusal without a path into the folder that is gone. }
function DiscardRefusedUninstall(const Failure: String): String;
var
  Left: String;
begin
  Result := Failure;
  if not PrivateFolderMade then Exit;
  if Pos(Lowercase(ExtractFileName(PrivateFolder)), Lowercase(Failure)) > 0 then
    Result := 'AIRK was not removed and nothing was changed. AIRK could not prepare the removal.';
  Left := DiscardCancelledUninstallFolder;
  if Left <> '' then Result := Result + ' ' + Left;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Operation, Image, CompletionRequired, Projection, Backup, Deletion, Failure, Saved, Pristine, Field: String;
  CleanupDiagnostic: String;
  Locations, ProbeFolder, ProbeId: String;
  Handoff, Purge, RemovalMayNeedResume, DiscoverRemoval, Cancelled, NativeCalled: Boolean;
begin
  if CurUninstallStep = usUninstall then begin
    Operation := ExpandConstant('{param:AIRKOPERATION|}');
    Handoff := Operation <> '';
    Purge := False;
    Cancelled := False;
    NativeCalled := False;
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
        if RunSetup(Image, Operation, '--recovery-field ' + Field) <> 0 then begin
          { Native setup copied the request of a saved removal into this folder.
            Its message tells the person to continue with that copy. }
          if FileExists(ProbeFolder + '\operation-request.json') then Handoff := True;
          RaiseException(SetupFailure(Operation));
        end;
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
      { From here on native setup may own the saved request, unless it says
        that the removal did not start. }
      NativeCalled := True;
      if (CompletionRequired = 'true') and (RunSetup(Image, Operation, '') <> 0) then begin
        Failure := SetupFailure(Operation);
        if Pos('removal_not_started:', Failure) = 1 then begin
          RemovalMayNeedResume := False;
          NativeCalled := False;
          RaiseException(Trim(Copy(Failure, Length('removal_not_started:') + 1, Length(Failure))));
        end;
        RaiseException('AIRK Service uninstall stopped partway.' + #13#10 + Failure);
      end;
      ReleasePrivateFolderHold;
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
      UninstallCleanupOperation := Backup;
      SaveStringToFile(SetupPrivateFolder + '\wrapper-outcome.txt',
        Utf8Encode('native-complete-wrapper-removal-pending' + #10 + 'operation_sha256=' + UninstallOperationSHA + #10), False);
    except
      if Cancelled then begin
        Failure := DiscardCancelledUninstallFolder;
        if Failure <> '' then Log(Failure);
        Abort;
      end;
      Failure := GetExceptionMessage;
      if not (Handoff or DiscoverRemoval or NativeCalled) then begin
        Log(Failure);
        Failure := DiscardRefusedUninstall(Failure);
        if not UninstallSilent then MsgBox(RecoveryDialogText(Failure), mbError, MB_OK)
        else Log(Failure);
        Abort;
      end;
      if RemovalMayNeedResume and (Image <> '') and FileExists(ExistingOperationRequest(Operation)) then
        Failure := Failure + #13#10 + #13#10 +
          'Preserve the original uninstaller EXE and DAT. Start the AIRK uninstaller again to continue the saved removal.' + #13#10 +
          'You can also run this command in PowerShell. Wait until it finishes before running Setup again.' + #13#10 +
          UninstallRecoveryCommand(ExpandConstant('{uninstallexe}'), ExistingOperationRequest(Operation), Image);
      SaveStringToFile(SetupPrivateFolder + '\wrapper-outcome.txt',
        Utf8Encode('failed' + #10 + Failure + #10), False);
      Log(Failure);
      if not UninstallSilent then MsgBox(RecoveryDialogText(Failure), mbError, MB_OK);
      { Abort stops Inno's tracked-file removal (pinned Inno 6.7.1). }
      Abort;
    end;
  end;
  if CurUninstallStep = usDone then begin
    if not SaveStringToFile(SetupPrivateFolder + '\wrapper-outcome.txt',
      Utf8Encode('complete' + #10 + 'operation_sha256=' + UninstallOperationSHA + #10), False) then
      Log('Uninstall finished, but its wrapper completion diagnostic could not be written.')
    else begin
      Saved := RetireFinishedSetup(UninstallCleanupOperation, Backup, CleanupDiagnostic);
      if not UninstallSilent then
        try
          ShowCompletedSetupLeftovers(Backup, Saved, CleanupDiagnostic);
        except
          Log('AIRK could not show the uninstall report: ' + GetExceptionMessage);
        end;
    end;
  end;
end;
