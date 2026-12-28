# `setup_role` contract (I4 writer; split Phase 7)

**Owner:** `airk-service` (`crates/airk-service/src/setup_role/`). **Introduced:**
split plan Phase 7 ([split plan](../../../../docs/split/split-plan.md)
§9.1–§9.6, §10.2; decisions U13–U16, U20, U30–U33, U36, U39, U40, U50, U78,
U82; [contracts](../../../../docs/split/contracts.md) §5.5–§5.7).

## Purpose

The private roles of the signed `airk` image that install, repair, upgrade
and remove an AIRK Service installation (U33: no third executable):

- `airksvc __airk_role setup --operation <absolute path> [--plan | --prepare]`
  consumes one `airk-setup-operation/1` file and runs the §5.6 transaction.
- `airksvc __airk_role service-login --install-id <32 hex>` is the entry the
  login registration starts. On Windows the login entry attempts to release
  its console before serving, including when other processes share it. The
  service continues startup when it has no console or console cleanup fails.
  Redirected streams are preserved.
- `airksvc __airk_role setup --operation <original-operation-request.json>
  --seal-inno` seals finalized Inno EXE/DAT custody after native completion and
  wrapper PATH success. This Windows-only mode requires the original successful
  closed receipt, settled active owner and exact current I4 pair/root/image
  proof. It writes Core's private `wrapper-handoff.json`, holding both actual
  EXE/DAT read handles without write/delete sharing while hashing/signature
  checks and the seal write run. On failure it preserves the original request,
  active/main receipts and files and writes `error.txt` beside the request;
  it never emits a valid new handoff or changes prior receipts to success.
- `setup --operation <original operation> --admit-removal` verifies private
  snapshots of the original canonical I4 pointer/record beside the request
  (`expected-current.json`, `expected-install-record.json`). Under the native
  install lock they must equal the exact current original I4 image. Native
  admission persists the Active removal owner and returns `status: admitted`
  before any drain/removal. The CLI then launches the verified wrapper/native
  completion with that same operation. This closes the handoff gap without a
  new SetupOperation field. Existing `--prepare` still refuses removal.

## Interface

| Mode | Runs | Writes |
|---|---|---|
| `--plan` | Read-only disclosure (U13): predecessors found, items that will be left, location problems, the existing installation | `plan.json` and `plan.txt` beside the operation file; stdout = `plan.json`. No lock, no receipt; the operation is not consumed |
| `--prepare` | Before file placement: lock, location checks, predecessor retirement, service drain, wait for installed images to exit | Receipt (open); stdout `airk-setup-result/1` with `status: awaiting_placement` |
| (none) | Every remaining step | Receipt (closed); stdout `airk-setup-result/1` with `status: complete` |

Removal kinds (`uninstall`, `purge`) take no `--prepare`.

### Windows uninstall of a schema-1 installation

Windows Inno setup recognizes an earlier `airk-install-record/1` (AIRK 1.8.213
or earlier). A live predecessor returns `predecessor_uninstall_required`. The
message names the version and program path and tells the user to uninstall
through Windows Settings or the original uninstaller, then run Setup again. The
original uninstall owns drain, login unregistration, pointer and record removal,
and registry and program cleanup.

A settled original uninstall can still own the setup slot after it removed the
pointer and the program record. Setup then frees the slot and deletes no data
(owner decision of 22 December 2026; the consented reset of earlier releases no
longer exists):

- `--plan` names the original version and program folder. The folders that a
  "Keep my indexes and settings" uninstall left behind appear as kept data of
  another version, with the statement that Setup uses new storage. It asks for no
  consent. It writes a private `settled-predecessor.txt` with the digest of the
  original installation record.
- `--retire-predecessor` takes the candidate install operation and that digest.
  Under the native installation lock it checks the settled custody again: the
  exact active record, the setup authority, the identity of every folder that
  still exists, the closed original receipt and the absence of a live pointer or
  record. It removes the bound Inno handoff from the program folder, which must
  hold nothing else, and archives `active-setup.json` under `setup-history`. It
  changes no other file.
- `--prepare` refuses with `settled_predecessor_pending` until that is done.

Changed or unproven custody refuses with `settled_predecessor_refused` or
`setup_owner_refused`, and an uninstall that has not settled keeps the slot. An
unknown schema returns `install_file_unknown_schema` and directs users to their
original uninstaller or support. The archived record still names the old folders,
so a later setup neither places new storage there nor forgets them. Folders that
hold nothing but setup receipts, as the earlier reset left them, are not named.
Reset acknowledgements in the operation are accepted and have no effect here.

The payload inventory `payload-inventory.json` (`airk-service-payload/1`,
written by `scripts/build-local-service-installer.py` for Windows and by the
split modes of `scripts/package-standalone-linux.py` and
`scripts/package-standalone-macos.py`) lists every placed
file (`/`-separated program-relative path → `sha256`, `bytes`), the two
executables, the admin asset digests, the signing identity (or `null`),
version, channel and target. Its SHA-256 is the operation's
`payload_inventory_sha256`. With `--plan`/`--prepare` it is read beside the
operation file; otherwise from the program folder.

## Platform wrappers (§9.4, §9.5)

Each wrapper verifies its payload before the first native execution, writes
one operation per step into a fresh owner-only folder (with the inventory
copy), runs `--plan` (U13 disclosure; acknowledgement prompt or flag),
`--prepare`, places the files, verifies the placed `airk` and runs the
complete mode from it with the same operation.

| Wrapper | `requested_by` | Verified first | Layout (program-relative) | `PATH` |
|---|---|---|---|---|
| `installers/windows/airk-service.iss` | `inno` | pinned `airk.exe` digest | `bin\airk.exe`, `service\airk.exe`, `notices\` | user `PATH` entry, `user-path-owner.txt` |
| `installers/linux/install.sh.in` | `install-sh` | pinned roster, inventory and `airk` digests; no links, hard links or special files | `bin/airk`, `service/airk`, `notices/`; signing `{platform: linux, signed: false, integrity: record-sha256}` | `~/.local/bin/airk` link when that folder exists, `airkctl-link-owner.txt` |
| `installers/macos/Install AIRK.command.in` | `dmg` | the same digests and the `AIRK.app` Developer ID signature | `AIRK.app/Contents/MacOS/{airk,airk}`, `notices/` beside the bundle (the signed runtime seals `AIRK.app` before packaging), signing `{platform: macos, team_id}` | same as Linux, and a new Mac installation can create missing link folders in the account's home |

The link receipt `airkctl-link-owner.txt` is three lines:
`airk-airkctl-link/1`, the absolute `…/.local/bin/airk` link path, and its
target (this installation's `airk`). On macOS, the verified Setup role can also
add a marked block to the account's login profile. Linux and Windows wrappers do
not edit shell startup files.

For a fresh macOS installation, a replacement, or an update of a verified
installation older than 1.10.4, Setup may add the block. A repair or update of
1.10.4 or newer leaves an absent block absent. Setup uses the native account's
login shell and runs a bounded, noninteractive login probe in a private process
session with null input. A failed or noisy probe yields the full command. Setup
does no profile work when HOME is not the native account's home, so a private
HOME never reaches the account's own startup file.

Setup looks at the name before it offers anything. If the login shell finds
another `airk`, or `~/.local/bin/airk` runs another program, Setup says so in
every shell and mode and suggests no PATH line. Review reports the proposed
profile without an edit and says what Setup will leave. A completed run says
what it left. Reusing an installation edits nothing and reports only a definite
result, checked against the installed client. zsh uses .zprofile at the observed
ZDOTDIR or home. Bash uses its existing .bash_profile, .bash_login or .profile
in precedence order, or creates .profile if all are absent. An unsafe earlier
file never causes Setup to create a file that hides a later one.

The wrapper passes the profile observation for the applying run through its
inherited environment. Setup repeats the check before writing, including the
directory and file identities, bytes and metadata. It writes a complete sibling
with the original mode, owner and extended attributes, and exchanges it with the
startup file as described below. Setup skips unsafe, changed or unavailable files and a PATH that already
contains the directory. The exact managed block distinguishes existing files,
a separator inserted after a missing newline, and files Setup created. The
block uses the file's last line ending. The separator is always a single LF,
because a login shell would read a carriage return there as part of the person's
last setting. No
additional ownership receipt or installer result fields are used. The original
installation in the admitted publication determines migration on continuation.
An opt-out applies to the wrapper and its re-exec. When resuming with a new
shell, repeat `--no-terminal-path` if you used it earlier. The printed command
for finishing a replacement already carries the choice.

A direct native continuation observes the startup file before it changes the
installation and runs the Terminal step after placement, against the placed
client. It creates a missing link and `airkctl-link-owner.txt` first. The program
folder may be listed by others but not changed by them. The receipt stays private
to the account (0600). If the continuation settles an earlier result, standard
output holds only the JSON result and the Terminal notice goes to standard error.
The review observation is a line for the wrapper and the app. Neither shows it.

An exact finished macOS removal can take back the exact block during cleanup.
The last cleanup pass, outside the wrapper's lease, does this once. It names a
file only if the file still holds AIRK command lines that Setup cannot remove.
An unedited block is removed from the active profile and the home login
profiles. If a file created by Setup contains only that block, Setup removes the
file. A modified block is kept and named. A former custom ZDOTDIR that is no
longer discoverable needs manual cleanup. Profile work is best-effort and does
not change the installation or removal result.

### A save during the edit of a startup file

Setup never replaces a startup file. It writes its text to one sibling,
`<file>.airk-new`, created only if that name is free, and exchanges the two names
in one native step (`RENAME_SWAP`). A volume that cannot do this keeps its file
and Setup shows the manual line. A new startup file is moved to its name only if
the name is free (`RENAME_EXCL`). A file that Setup created and that holds only
its block is moved to the second name in the same way before it is deleted.

After each step Setup looks at both names, not at the reported result:

| Startup file | `<file>.airk-new` | Setup |
|---|---|---|
| Setup's text | exact original | the edit stands |
| Setup's text | anything else | exchanges back once, reports the change |
| a newer save | exact original | keeps the newer save |
| a newer save | anything else | touches neither and names both |
| missing | anything | restores nothing and names the second file |

The exact original is the same file (device and inode) with the same owner,
group, mode, size, modification time and bytes, still not writable by another
account. The change time is left out because an exchange may set it. Setup never
exchanges a third time. It deletes only its own file and the exact original, each
checked immediately before. The login check runs only after the displaced file
is proved, and never reads the second name. Setup looks at both names once more
after that check, or after the last startup file during a removal, and only then
deletes the original.

A `<file>.airk-new` that Setup finds can hold the only copy of somebody's work,
also after an interruption. Setup does not claim it, does not edit the startup
file beside it and never deletes it. A completed run, a removal, a reused
installation and a review that would otherwise offer the edit name it.

These limits remain. macOS cannot delete an open file by its descriptor, so an
editor that holds the original open and writes after the second look loses that
write. The same is true of a program that exchanges files between a look and the
deletion after it. A change of extended attributes alone is not noticed. An
editor with an older copy can later save over Setup's block.

Admin asset digests (I4 `admin_assets`) frame every embedded asset in name
order with `airk_core::identity::framed_digest`: `inventory_sha256` over
`airk/admin-asset-inventory/1` and each name, SHA-256 and content type;
`bundle_sha256` over `airk/admin-asset-bundle/1` and each name and bytes
(`admin_plane::embedded_asset_digests`). This is the interim definition until
C7's `admin-assets.json` producer lands.

## Authority (before any state is opened)

1. The operation file is a regular, unlinked, owner-private file in a folder
   without links; at most 16 KiB; canonical `airk-setup-operation/1`.
2. First admission: within its lifetime (≤ 10 minutes) by the injected clock.
   Resume: the receipt `<state>/setup/<operation_id>.json` binds the exact
   operation bytes (`operation_sha256`); the operation is decoded against the
   admission time the receipt recorded. A closed receipt refuses a replay
   (`setup_operation_consumed`); other bytes are `setup_operation_changed`.
3. Own image: its SHA-256 equals the inventory's `airk`; in the complete
   mode it runs from `<program>/<executables.airk>`; for a removal with an
   installation at the same locations, it is that record's `airk`.
4. One operation per user at a time: the owner-private lock
   `install-pointer/install.lock` beside the fixed pointer (waits up to five seconds on native lock contention)
   (`installation_in_progress`).

Single use: the operation file (and its folder's inventory and plan copies)
is deleted when the receipt closes. A failure closes the receipt with
`failure`; an interruption leaves it open for a resume.

### Private transaction custody and recovery

A current same-package Windows wrapper can
reconstruct the canonical request from its private active owner. Recovery
uses the original locations, options, inventory, admission time and phases.
Interrupted Windows placement accepts files that match the old inventory
or the resumed package and refuses changed content by name. A successful
terminal receipt can settle its owner after the published installation or
removal is reverified. A failed publication, or an expired operation with
its complete pair already published, can supply its exact inventory to a
verified upgrade, repair or uninstall. An admitted removal
keeps its original deletion consent.

The reviewed Core `setup_recovery::active::ActiveSetup` is the durable owner
beside the fixed pointer. Setup holds the native installation lock before
loading it. Another operation cannot replace an unsettled owner, including
after expiry. A matching owner supplies its original admission time even
when interruption preceded the first main receipt write. The ordinary I4
reader remains strict: only the exact admitted operation can classify prior
pair, candidate-record/prior-pointer and complete candidate-pair bytes.
Third records and pointer-before-record states refuse without restoration.

Before effects, the native adapter captures nofollow, owner-private directory
handles and native IDs for the selected and original roots. Missing roots
are created in fresh nonce staging, recorded with their parent/object IDs,
then published with a no-replace rooted rename and pinned directory flush.
Unclaimed interrupted staging is preserved; an appearing unbound directory
is never adopted. The candidate record/pointer, including timestamps, are
fixed in the active owner before publication. Every resumed candidate must
still match the exact operation and approved payload inventory.

Removing owned data requires explicit purge acknowledgement. The active
removal owner binds the original operation, original I4 pair and four native
root observations. A resumed removal stays within that original operation's
deletion scope. Purge uses the held root object on Unix and a name-pinned
exact-ID adapter on Windows. It preserves root IDs and treats descendant
symlinks as leaves.

A failed active operation retains its original request, payload inventory and
setup image custody. An exact owned retry archives the complete original
failed main receipt bytes at `state/setup/failures/<operation>-<digest>.json`
before reopening that same operation. It removes only the terminal Complete
step from the live receipt; the archived failure is immutable evidence.
Ordinary replay of a closed receipt remains refused. Success settles only
after the terminal main receipt, exact publication/removal and root continuity
checks; a terminal tag or an expired process alone does not free custody.
Before replacing a settled fixed owner, its exact canonical bytes are retained
at `<pointer parent>/setup-history/<operation_id>.json`. This uses the existing
ActiveSetup schema. Later removal verifies the current inventory digest against
that original completed placing operation when this evidence exists. An
installation predating these private records has no invented history proof;
the surviving legacy ownership boundary must be qualified separately.

Candidate build preflight runs before drain or placement. A fresh installation
derives its install ID from the operation ID and requires empty selected roots.
The state root may contain setup receipts. An admitted placing operation
resumes under its original custody and exact inventory. The inventory version
must equal the setup executable's build.

A newer Mac disk image may complete an older, admitted CLI removal. Setup
names the exact retained request and gives the command to resume it from the
current signed disk image. The native worker checks the original operation,
inventory, receipt, installation snapshots and roots, and verifies the
retained executable's owner, mode, link count and digest. Mac recovery custody
allows deny-only ACLs. The worker verifies its own Developer ID against the
original installation and resumes the saved deletion choice. Placement and
new removal still require their own pinned images. Linux continues through
the verified retained executable. Inno uses its original uninstall handoff.

### Current-format in-place replacement

After settlement, startup and replacement can recreate a missing cache or log
folder. A remade folder must be private and owned by the current user, and is
reported and used in place. Purge refuses to delete files in a changed
folder. Data and state ownership stay bound to the original folders. Restore
the folder named in the refusal to its original path before retrying. The
saved Unix inode is compared after verifying the live owner and permissions.
A change in the device number alone does not prevent setup or startup.

Native setup matches Windows Inno, Linux shell and macOS disk image requests
to installations of the same type on their own host. A verified
`airk-install-record/2` at the same five locations classifies as `upgrade`
for a newer release or `repair` for the installed release. Setup refuses an
older candidate, a change of roots, or a reset request before draining the
service. The existing installation must have a verified pair and completed
payload inventory. A replacement request without that installation cannot
create a fresh installation.

Windows Inno also requires finalized Inno custody. Its existing candidate
destinations and predecessor-only payload files must be regular private
files matching the original approved inventory. Installed Unix payload
files may be readable by other users. They must be regular, owned by the
setup user, single-linked, and writable only by the owner. Setup compares
their length and digest with the approved inventory. Requests, receipts
and private installation records still require owner-only access.

Prepare saves the original inventory under the admitted operation in the
private setup receipts before Inno can replace it. Completion verifies the
candidate, reopens the saved inventory against the predecessor's settled
receipt, and retires predecessor-only files inside the pinned program root.
Each removal checks the original length and digest on the opened file.
Missing files are allowed on resume. A changed file blocks completion and
is preserved. Files shared with the candidate stay in its payload.
Setup then checks the directories of the retired files, deepest first.
It compares their native identities with the directories used by the
candidate and removes only empty directories through the pinned program
root. Setup treats missing directories as already removed and preserves
nonempty directories. Directory opens refuse reparse points.

This section applies when the installed record names this build's state
identity. Any other identity is a [replacement source](#managed-state-generations).

#### Reuse, repair and the installer result (1.10.0)

`--plan` for a managed installation chooses exactly one action:

| Action | When |
|---|---|
| `install` | No managed installation exists |
| `reuse` | The same release is installed, settled and healthy |
| `repair` | The same release is installed and one of its checks fails |
| `upgrade` | The installed release is older and has the current state identity |
| `replace` | The installed state identity differs, so the program is replaced and storage starts fresh |

A newer installed release has no action: setup refuses with
`in_place_downgrade_refused`. Reuse has one definition, `reuse::verify_healthy`.
It needs a settled setup, the current state identity, the same version and
target, the payload inventory that the completed setup approved, finalized Inno
custody on Windows, every payload file at its listed length and digest, and
the recorded signature on both executables. A different build of the same
version is not reused. The error names the first difference, which becomes the
repair reason. The check reads only.

The choice is a review. `--plan` still consumes nothing, and a caller that wants
the files placed again can ask for repair although reuse is offered.

`--prepare` rechecks under the setup lock. When the installed record changed
since the review and the installation is now a healthy copy of this package,
another installer finished first. Setup then stops with `setup_already_current`,
publishes `reuse` with the winner's recorded locations and places nothing. This
decision is made once, under the wrapper lease and the setup lock, before the
stale-review refusal. Both waits share one budget of five seconds. It starts with
the wait of the outer wrapper, which passes its end as `--wait-until` in Unix
milliseconds to `--confirm-review`, `--retire-predecessor` and `--prepare`. After
that time these steps take the setup lock without waiting. A setup that
is not settled is never reported as `reuse`. A changed installation that is not
healthy takes the ordinary review checks and is never reused.

Each run writes `installer-result.json` (`airk-installer-result/1`) beside its
operation. This file is the machine-readable outcome for the VS Code extension
and `airk service repair`. Wrappers copy it and never compose or change it.

| `state` | Written by | Fields besides `schema` and `package_version` |
|---|---|---|
| `reviewed` | `--plan`, the `setup_already_current` stop and Windows resume discovery | `action`, `locations`, `installed`, `damage`, `blockers`, `needs_acknowledgement`, `summary` |
| `complete` | `--report-complete`, after the wrapper's last platform step | `action`, `locations`, `installed`, `summary` |
| `failed` | Any refused or interrupted plan or placement of a managed installer, and `--report-failure` when a wrapper step fails | `code`, `message` |

The private `--retire-finished-setup` step runs after result delivery. It checks the exact settled operation and writes no installer result. `--report-complete` still refuses removal.

`installed` holds `version`, `program`, `service`, `cli` and `shortcut`, or
null. `action` also has the value `resume` when Windows finds this package's
own unfinished setup. When the wrapper itself fails between the native review
and the approval, the result is `failed` with its reason, not that review. A
placing run withdraws an older result only when its exact
request owns setup, and only this user's own file in that slot. A refused or
invalid operation never removes a result. `--report-complete` first confirms the settled receipt and
the installed pair. A resumed operation publishes a new result, also when only
its outer steps were left. The result is information only. No setup, removal or
recovery decision reads it, and it grants no authority. Removals write none.
`plan-action.txt` holds the action for the wrappers.

`summary` is text for people. In a review it is the text of `plan.txt`. In a
complete result it says what this setup did with indexes and settings: kept in
place, used again, indexed again, or left beside new storage. The extension shows
it after a finished setup.
Setup writes it from the settled operation and its receipt, not from the review.
The field was added to the complete state on 22 December 2026 as an approved
contract decision. The schema name stays `airk-installer-result/1`, because
every reader of a complete result ignores fields that it does not know.

Native setup checks the current state identity, saved registry and catalog
capabilities, and retained index formats using the store's read-only
publication readers. The store checks live catalog indexes and registered
bindings. Retired, unregistered storage may contain cleanup remnants without
blocking upgrade, repair or adoption of kept data. Refusals for live storage
include its index or collection name. After the drain and verified image exit, setup uses
the native service lease to recover and checkpoint a WAL registry before
replacement or removal. An incomplete file set or an unproven checkpoint
refuses the operation with the retained files available for diagnosis.
Setup repeats the state check before allowing replacement placement.
Keep-data uninstall retains the owned database, empty WAL and bounded
shared index in the same state root. Purge retires the file set with the
admitted state root's contents. Failures name the incompatible or
unverifiable state.
Once admitted, the transaction binds the exact original pair and all five
root identities. Upgrade and repair publish the new pair under the original
install ID and keep the data, state, cache, logs, catalog, indexes, Workbench
records, settings and login registration. They do not retire earlier installs
or require reset acknowledgement.

Setup announces replacement before draining the old service. VS Code releases
its session and verifies the pair again after the notice clears. HTTP MCP
connections close with the old service. Clients open a new session against
the restarted service endpoint. If a local process still holds an installed executable, setup asks
the user to close it before retrying. The wrapper uses the original operation
for verified placement, publication, service startup and recovery.

### Standalone Linux and macOS replacement (decision 131)

Under the existing outer wrapper lease and native installation lock, the
Linux shell installer and macOS disk image retain the canonical request,
approved inventory and verified payload in an owner-private
`program/.airk-replacement-<operation-id>` folder. The temporary `.partial`
sibling carries the same request. Before checking free space, setup removes
only private stages whose exact names and canonical requests match this
installation and where no active, recorded or archived owner exists. It
preserves and reports entries it cannot verify.

Setup syncs the payload and publishes the ready directory. It then rechecks
the installed pair and the staged payload under both locks. Until it
publishes the active setup record to begin the drain, the installed program,
record, pointer, state and login registration remain unchanged. The previous
service can start normally after an interrupted staging attempt releases
the lock.

The active owner keeps the original operation even if it expires or setup
records a failure. The installer prints the exact recovery command before
stopping the service and when a later run finds an unfinished replacement.
A retained, verified executable can finish that operation under the same two
locks. A missing stage can be restored from the exact original package.
Native recovery prints the same success message as the installer.

Linux checks every candidate destination before publication. It admits an
absent file or bytes from the exact old or new inventory. For a changed
destination it preserves the file and gives the recovery action. Setup copies
each approved replacement to a file in the same opened parent, verifies the
copy and renames it into place. Exact new bytes allow a repeat after a partial
placement. Setup removes an old-only file only when its bytes still match
the approved predecessor. It reports changed and unlisted entries and leaves
empty folders.

macOS checks that the original program volume supports an atomic app exchange
before admitting or draining the operation. Setup keeps the verified candidate
app in the retained payload and makes a separate verified copy under the same
stage's private placement folder. It copies extended attributes within the
process that holds the installer lease. Free-space admission includes both
copies. The recovery command always names the retained payload.
Placement exchanges the app in the placement folder with the installed app
on the same volume. A repeat recognizes the exact candidate in the program
folder and leaves it in place. The displaced app stays in the private
placement folder until the new service is healthy. An explicit
no-start choice retains it and reports its path. A failed start keeps the
published pair and retained files, so the original request can retry startup.
The stage of a no-start setup stays until the installation is removed. See
[Finished macOS stages](#finished-macos-stages).

Setup verifies the placed inventory before publishing the record and pointer.
The original install ID and five roots stay bound. Login startup, existing
aliases and the canonical command link retain their original registration.

An authenticated later installer plan reports the retained operation before
reading a possibly mixed installed pair. An intact stage gives one exact
command for the verified staged or placed setup image and original request.
If the stage is missing or damaged, setup identifies the exact package
required. When that package is present, setup copies the original request and
approved inventory into its retained private plan work folder and prints the
exact recovery command. A damaged ready folder must be moved aside and
preserved before rebuilding it. A direct Complete holds the same private
`wrapper.lock` before taking the native lock and verifies the exact owner and
image location. An inherited original wrapper lease remains valid. Setup
adds no fields, phases or digest inputs to the operation, receipt or record.

While an unsettled owner refuses a start, the refusal keeps
`installation_in_progress` and the operation ID and adds what is unfinished and
the next step. Core's `ActiveSetup::start_refusal` owns the words and selects
them by operation kind and requester. The stage cannot show whether setup still
runs, so the next step first says to wait for it. The detached service has no terminal, so
the client reads the same words through `install_reader::start_refusal` when a
start ends early or the installed files do not verify. If Prepare or a wrapped
Complete fails after admission, setup prints the exact recovery command again.
Both Unix wrappers say that nothing was placed only if this operation does not
own the installation.

### Replacement verification and program cleanup

Upgrade, repair and reuse of kept state report each registered index whose
storage is absent. The catalog registration is retained and setup proceeds
with the other indexes. An initialized but unopened index has no publication
to verify and needs no current-object gate. Setup refuses damaged storage,
names the affected index, and provides the retirement command for an active
catalog index. The retained-publication check keeps its five-second budget.

Same-package repair can replace a missing service or CLI executable from the
verified candidate inventory. The original private install record, inventory
and location checks still apply, and surviving executables must match their
recorded bytes and signer. On Windows, repair can also run with a missing EXE
or DAT from a sealed Inno handoff. A surviving uninstaller file must match the
handoff, and a surviving EXE must pass the original signer check. Startup
still requires both original uninstaller files. Inno recreates its own files
and native setup verifies them when it seals the repaired installation.

A Setup that is killed while it places files leaves Inno's temporary files in the
program folder. Native setup removes them when it seals the next finished run, and
before an uninstall checks the program folder. `inno/temporaries.rs` holds the
proof. The name `is-XXXXXXXXXX.tmp` alone is none. The file must also be private,
lie in the folder of a file of this package and have its exact length. Its content
must be the start of that installed, verified file with only zeros after it. The
installed uninstaller counts as such a file. Everything else stays, for example an
empty file or a part of another version's package, and the uninstall names it.

The Windows repair and interrupted-upgrade regressions use a private I4
pointer and an activated catalog with a searchable index. They run native
plan, prepare, recovery projections, completion, sealing and startup
admission. The interrupted wrapper exits after replacing one executable.
The fixture models Authenticode and the CLI launch with inert images. Its
private platform scope also applies when closing the seeded predecessor setup.
Signed installer and service process qualification use integrated suite
section 10. [Installed suite](../../../../docs/development/testing/integrated-suite.md#10-in-place-upgrade)

Native program cleanup uses the original opened program object and nofollow
ancestors, retaining changed/aliased payload files. Windows opens each file
with read/delete access without write/delete sharing, checks the exact-handle
privacy/alias policy and expected payload hash, then disposes that same handle.
After releasing its own program name pins, empty-root deletion reacquires a
DELETE handle under the pinned parent and compares its original native ID
before disposition. A replacement is preserved. Unix uses original dirfds
for approved tracked names and never follows renamed roots or symlinked
ancestors. It does not claim atomic content comparison plus unlink against
arbitrary uncooperative same-user writers; current wrappers honor the native
transaction fence. A Unix purge removes verified empty program inventory
directories owned by the user and protected from group and other writes,
including the default 0755 directories. It also removes the original empty
program root. Setup retains the original
directory handle, opens the named child relative to its protected parent,
checks the live identity and device, and uses empty-directory removal on
that parent. This excludes files, links and nonempty directories. The POSIX
operation does not make an atomic identity-and-unlink claim. Unix Keep
preserves the empty program root.

A fresh Linux installer or macOS disk image can reuse the program folder
after removal. Plan and Prepare check the entire directory tree within
the 8,192-entry program walk limit. The root and every directory must
belong to the installing user and forbid group and other writes. A file,
link, special entry, unreadable tree or directory at a new file destination
blocks placement. Empty directories outside the new payload may stay.
This exception does not admit a partial payload as a fresh installation.

#### Finished macOS stages

A fresh installation refuses a program folder that holds any file. An admitted
macOS removal therefore retires the stages that earlier setups retained, both
for Keep and for a purge. The folder name alone is no proof. Each stage needs
all of the following:

- A settled history record of exactly its operation. The record names the same
  install ID, locations, setup authority and program folder as the removal. If
  the receipt still exists, it must confirm the settlement. A receipt that
  cannot be read is not absent and keeps the stage.
- The same canonical request and approved inventory, in an owner-private folder
  on the program volume.
- The complete signed payload with its exact bytes. The payload can be absent
  only if the placement folder is absent too and the receipt shows a healthy
  setup with something to report. A direct recovery leaves that form.
- An empty or absent placement folder, or one complete signed app. The app is
  from this package or from the approved package that it replaced.
- No other entry except the reports that a direct recovery wrote. Their text
  must equal what Setup writes for the settled receipt and the original stage
  path. `stays-stopped.txt` counts only if that receipt records the choice.
  An `error.txt` or a report without its receipt keeps the stage.

One entry that is unknown, changed, linked or open to other accounts keeps the
whole stage. The removal then reports it and changes nothing in it. Active,
superseded and unsettled setups keep their stages.

After the proof, setup renames the stage to its `.partial` name. It then deletes
each proved file by its digest and each folder when it is empty. The inventory
and request go last. Staging uses the `.partial` name too, so the name does not
prove an interrupted deletion. A resumed removal accepts missing payload and
app files only if they are exactly the first ones in the deletion order. Every
remaining entry still needs its proof. Linux setup retires its stage without a
service start and is unchanged.

The private Windows I4 fixture uses native program cleanup for its portable
test carrier. Its installer class grants no Inno, PATH, login or trust
integration ownership. The retained external recovery runtime includes the
full approved payload inventory and bundle, so removing tracked program files
does not erase the setup executable's dependencies or original request. The CLI
syncs the recovery directories deepest first, with the recovery root last. It
opens and checks one private directory chain at a time so descriptor use scales
with directory depth.

### Retiring finished setup files

The installer or uninstaller finishes all platform steps and gives its result to the caller before calling private `--retire-finished-setup`. Native setup checks the exact finished request under the installation lock and wrapper lease. Windows checks the wrapper's complete marker. Linux and macOS check that the native receipt is closed as Complete and has no failure. For a Unix CLI uninstall, airkctl confirms the receipt and writes and flushes its result before it calls the same mode using the verified recovery image. Cleanup writes no installer result, does not run steps from another operation and does not change the successful exit.

The sweep opens only exact recovery folder names in the account's local app data on Windows or its home folder on Linux and macOS. A link, foreign owner, file with more than one name or item outside the known layouts keeps the folder. The check covers every entry before any is deleted. Windows may find the proved request in an operation folder or in the projection folder. Other admitted requests must be settled. Two older Windows forms also qualify. A headless relay log must name the relay in that exact folder and end with the successful close lines. A resumed-install folder with only the image and the exact complete marker is eligible if no unsettled owner matches its hash. Unix uses the native receipt as proof for older folders too.

Setup keeps its proof until the other files are gone. It removes the image first when the request or relay log supplies the proof. For a requestless Windows continuation proved by its image and complete marker, Setup moves both to the sibling name ending in `.removing` before deleting the image. The next finished run verifies that pair and removes the image first. The checkpoint can subsequently be empty or retain valid pieces of the same proof. It verifies the exact marker and canonical request, checks their hashes when both remain and keeps either if it identifies an unfinished setup. An empty folder or lone marker with an ordinary recovery name stays. Other recovery readers continue to recognize only ordinary names.

A private staging file beside a Windows completion marker is included only when its name matches the private-record writer and its complete bytes name the same canonical Inno continuation as the closed native receipt. A partial file, a different request or an absent receipt leaves the staging file and folder in place.

A failed deletion keeps the proof needed to retry, and the report names the path, size and reason. Purposefully kept objects and unclear recovery folders are reported without keeping another setup folder just for the report. On Windows, Inno starts the verified cleanup copy from a new restricted folder beside the recovery folders and uses that same working folder. Inno holds the copy in use until the helper exits, then retires the copy and its folder. Later Windows sweeps can remove exact `airk-setup-cleanup-<id>` folders if the folder is private and empty or holds only the verified regular `airk-setup.exe` entry. A copy that is in use is skipped silently. If staging fails, Inno reports the retained recovery files and keeps the completed result. Windows writes the report and summary as new files in Inno's private `airk-cleanup-notice` directory, separately from the cleanup program. Native setup opens that directory without following links and rejects a directory that overlaps an installation location or lies inside recovery or cleanup staging. **Open full report** uses the lasting report when one was written.

The sweep protects the fallback inventory that an earlier Keep still needs. Only the final cleanup after **Remove everything** can delete setup records. A Unix inner shell retires just its own image folder. The outer shell retires other finished folders and the removal records, after the result is delivered. airkctl confirms the receipt and flushes the result before calling cleanup. The final pass checks known CLI removal folders, state receipts, prior inventories and setup history before deleting anything from these records. It leaves receipts that a retained Unix recovery folder may still need for these locations. A proved finished CLI removal can retire its verified program copy even if a retained receipt or an unclear record stops the rest of the cleanup. Earlier verified failure receipts and superseded receipts can go with the removed state folder. Verified history from an earlier Windows installer follows the same storage rule as current history. It uses the same storage grouping and order as the Setup review, so an older Keep superseded by adoption or purge cannot reappear when the installation ID changes. A separate Keep retains its own records and data. `active-setup.json` goes last, after all the records it supersedes. If there is doubt about those records they stay, and Setup explains why. The setup locks and unproven empty parents remain.

## Which kept data Windows Setup uses

The owner decided on 22 December 2026 that a new Windows installation uses the
data of the last "Keep my indexes and settings" uninstall again. `kept::select`
makes this choice while Setup projects the placement, so the review, the wrapper
lease recheck, `--confirm-review` and `--prepare` all make the same one. The
checks of the kept data stay in `transaction::Owner::kept_removal`.

The choice applies when no installation exists and no other setup or removal is
at work. An abandoned setup of another operation does not hide kept data.
Setup groups every settled record of the active slot and `setup-history` by its
base folders. In each group the latest settlement decides. It is a candidate
only if it is a Keep by the Inno uninstaller, so "Remove everything" and any
later installation below the same base folders end an earlier Keep. A base folder
that nobody named fits every candidate. A named one must be the base folder of
the kept data for the same role.

The newest candidate that fits decides alone. If it is of another version or its
data is gone, Setup starts with new storage and does not go on to an older one.
The older ones are named and left. The person gets one of them by naming its base
folders. Two newest candidates with the same admission time stop Setup with
`kept_data_ambiguous`, also with different base folders.

The installer page always shows four base folders. `--review-unchosen-bases`
names the roles (`data,state,cache,logs`) that nobody chose, so a review, a
confirmation and a Prepare with all four `--review-<role>-base` values make the
same choice as the first review. Without the option every given base is a chosen
one.

Setup proves the data that it is going to use. For data that it leaves alone it
proves nothing, changes nothing and names the folders.

| Kept data | New installation |
|---|---|
| Verified, all formats current | Uses the four kept folders. Folders, groups, settings, agent availability and publications stay. Nothing is indexed again. |
| Verified, but an index has an older format | Uses the four kept folders. Setup queues one explicit rebuild for each such index. Until it ends, readers get `index_old_format`, never the old index. Like every rebuild it replaces the old index files. |
| Another state contract, folder layout, registry schema or catalog contract | New storage. The kept folders are named and left as they are. No reader or converter for the old format exists. |
| Other base folders were named, or a newer Keep is used | New storage, or the newer Keep. The other kept folders are named and left as they are. |
| Both the data and the state folder are gone | New storage. The review names the missing folders. A remaining cache or logs folder is left. |
| Missing or replaced data or state folder, replaced cache or logs folder, unverifiable receipt or custody, leftover program file, damaged registry or index | Setup changes nothing. It names the reason and says how to start with other folders. |

A registry with the schema number of this build and other tables is damage, not
another version. The refusals keep their codes: `kept_data_unverified`,
`kept_data_ambiguous`, `kept_data_format_unsupported` and
`kept_program_cleanup_incomplete`. A refusal and new storage delete, move or
change no kept file.

New storage may not begin inside a folder of any other Keep that still exists, or
around one. `kept::require_apart` refuses such a choice with `location_refused`,
also when only `setup-history` still names the folder, and when only the cache or
the logs of that Keep remain.

`--confirm-review` and `--prepare` compare their own choice with the
`plan-storage.txt` of the review beside the request. Another choice, such as an
index that has an older format by now, is `setup_review_changed`.

The installation gets a new install ID and keeps the folder names of the
installation that created the storage. The ID in a managed path therefore names
the creator of the storage. An installation whose own ID differs uses kept
storage. Resume and the complete result read the choice from this, so no saved
format has a new field.

Setup queues the rebuilds after admission, when the placed files are verified,
and before the first service start. It holds the service lease and checkpoints
the registry afterwards. The request key follows from the operation ID and the
index, so a resumed Setup queues each index once. A refused or cancelled Setup
leaves the kept registry as it was. The receipt lists such an index as not queued
until the registry answers. An accepted job makes it an index that is indexed
again, and so does an index that a resumed Setup finds in the current format. If
the registry refuses the job, or a resumed Setup finds the storage of the index
unavailable, the leftover report, the complete result and the finish page say so
and tell the user to rebuild the index in AIRK Management.

The review and the complete result name the folders, the indexes that are indexed
again and the kept data that is not used. Each names at most 20 folders that Setup
leaves alone and counts the others. The overlap check covers all of them. A
complete result with new storage beside kept data tells the user to add the
folders again. The fresh receipt lists the same facts as leftovers. `plan-storage.txt` tells the wrapper which storage was chosen:
`installed`, `new`, `kept` or `kept_reindex`. The recovery field `keeps-indexes`
is `true`, `false`, `reindex` or, when a rebuild was not possible, `reindex_refused`. The
wrapper reads it again after completion, before it writes the finish page.

Two limits are known. Setup compares new folders with the folders of the last
settled uninstall in each set of base folders, not with those of older ones there.
A receipt holds 256 notes. After dozens of kept uninstalls in separate folders, the
count of folders that are not named can be too low and an index note can be missing.

### Recovery from failed or abandoned installs (decision 15 Nov 2026)

Recorded in docs/split/split-plan.md ("self-healing setup").

- **Abandoned setup takeover** (`transaction::abandoned_owner` /
  `supersede_abandoned`). Before owner admission, a placing operation that holds
  the installation lock archives an unsettled owner of another operation
  when that owner's own receipt is closed with a failure, or `now >=` its
  operation's `expires_unix_ms`. The exact owner bytes go to
  `<pointer folder>/setup-history/superseded/<operation>-<sha256>.json`. An
  owner that keeps an installation, because it was replacing one or had already
  published its own, stays active until the new package has passed its
  preflight. Admission then checks that the archived bytes are still the active
  ones and replaces `active-setup.json` in one write, so a refusal or an
  interruption before that write changes no owner. For any other owner,
  `active-setup.json` is removed. The pointer and record are untouched, so a
  published candidate becomes the existing installation. A settled owner, the
  same operation and a live owner are unchanged. An exact login-only completion
  follows the completed-installation path in decision 150. `--plan` only reports the
  takeover. The new receipt records a `superseded:` leftover.
  Decision 149 extends this archive to an abandoned removal that is still
  `Admitted`, has no recorded work and can prove the exact original pointer,
  record and all five root identities. An admitted owner with a `Locked` step
  from an older execution cannot prove that drain never began. A removal with
  any possible effects keeps its original owner and must finish with that
  request.
  The new package may reuse a storage folder only when the abandoned placement
  of a storage replacement was never published, its owner file binds that
  folder by native identity, and the folder is empty. The state folder may also
  hold what setup writes there before it publishes, each file read and verified:
  receipts (`setup/<operation>.json`, `setup/failures/`), the earlier package's
  inventory (`setup/prior-inventories/`) and this installation's
  `login/login-carry.json`. The main and archived failure receipts bind the
  operation ID and digest of the active owner or a verified superseded owner
  of the same state folder. Its native identity must be present and match the
  active placement, allowing for a reassigned Unix device number at the same
  inode. Each retained prior inventory binds its owning operation and the
  earlier package that operation recorded. Any other entry
  at any depth is left unchanged and refuses the folder, as does any other
  existing folder. The refusal is
  `fresh_location_occupied`; it names the folder and says
  to move or delete it and run setup again. Once program files are partly in
  place, only the package that started can continue, and the refusal names its
  version.
  A Linux shell or macOS disk image replacement keeps its exact admitted
  owner to protect retained staging and allow interrupted placement to resume.
  Expiry and a failed receipt still require the exact original operation,
  including after publication if the new service does not start.
- **Current-format Windows reinstall.** Plan can reuse the original private
  program root of a settled Inno removal when its remaining entries are
  empty payload directories or the sealed `airk-inno-handoff/1` for the
  original installation named by the removal. Prepare verifies the same
  receipt and root again under the setup lock. Directory names come from the
  digest-verified original payload inventory. Setup binds each observed
  directory identity before deleting any entries. The original inventory is
  retained under the private setup receipts. For older Inno uninstalls,
  setup reads the bounded private recovery folder with the exact original
  operation. A missing or changed inventory, receipt, or directory blocks
  reuse. The plan used by both installer modes leads with the location or
  custody problem. Program cleanup needs no reset acknowledgement.
  The private receipts in the state root stay available for custody and do
  not block a fresh install. Windows Setup can adopt roots from a settled
  Inno keep-data removal with the current managed state contract. Historical
  portable settlements remain readable for retained-root protection.
  Setup compares the active settlement and private
  `setup-history/<operation_id>.json` records for the four selected paths,
  ignoring path case on Windows. Only the latest matching settlement can
  authorize adoption. A later install or Delete uninstall supersedes an older
  Keep removal. A tie between distinct latest records refuses if one could
  authorize adoption. Active and archived adoption both require Core's
  retained installation proof. Setup checks the closed uninstall receipt, exact
  original I4 image, absence of its pointer and record, and the original
  private data, state, cache and logs identities. A settled native receipt cannot establish that the outer Inno
  cleanup finished. A keep-data uninstall with an owned program file left
  behind fails the outer Inno uninstall. Any remaining program file blocks adoption. An empty owned
  program directory or root may remain after a settled keep-data uninstall.
  Cleanup reports the empty tree as a leftover. On the next verified Windows
  Setup that reuses the retired Inno program location, Prepare clears the
  empty owned directories before placement and can reuse the empty root.
  When the original wrapper files remain, Prepare verifies the EXE and DAT
  against their handoff. The exact derived MSG name must hold a private,
  regular, single-linked file of at most 1 MiB with the Inno messages header.
  Prepare records the observed bytes and verifies them again at removal.
  Prepare or complete checks under the installation lock and refuses an
  answering service at the kept state location.
  Adoption requires the original data, state, cache and logs paths. Setup
  names a missing original data or state folder and asks for its restoration
  before either planning adoption or admitting a reinstall. Setup also
  checks the record's state contract and uses the store's read-only service
  registry, catalog and index format checks. Damaged data refuses before
  admission. Data of another version never stops an installation. See
  [Which kept data Windows Setup uses](#which-kept-data-windows-setup-uses).
  Setup rechecks the selected archive's
  authority and canonical bytes under the installation lock. Admission retains
  any unrelated active settled removal before atomically replacing its fixed
  record. The new install ID reuses the kept catalog and publications. Only an
  index in an older format is indexed again.

  A fresh install with separate locations verifies the current private setup
  authority and flushes the canonical settled removal under
  `setup-history/<operation_id>.json`. The settled removal stays active
  until admission atomically replaces it with the new owner. If setup
  stops after archival, the next attempt still checks for overlap against
  the active removal. The archive names the original locations. The fresh
  setup receipt lists the four kept folders as leftovers. Setup leaves their
  paths and contents
  untouched, independently of whether the original receipt and data still
  exist. A selected folder that overlaps any kept folder refuses placement.
  The original receipt and root checks still apply when adopting kept data
  or clearing a retired Inno program folder for reuse. An unsettled removal
  retains custody of its original operation.

  The receipts are owner-private custody records. A process running as the
  same user can already modify that user's AIRK data and is outside the
  threat model. The checks refuse cross-user data, foreign or unreadable
  formats, corrupt or partial receipts and accidental copies whose settled
  receipt or root identity is missing or mismatched.
- **Legacy repair/upgrade handling of unowned AIRK folders** (`plan::recognizably_airk`, `files::set_aside`). For
  a fresh admission (`--plan`/`--prepare`, no owner), a non-empty location that
  is not adopted (existing, retained or owner) and whose names show AIRK made it
  for that role is listed under `set_aside`, not `location_problems`.
  `--prepare` renames it to a sibling `<name>.previous-<UTC yyyymmdd-hhmmss>`
  before the admission snapshot and records a `set_aside:` leftover. Rename
  failure refuses with `location_refused`. Markers: state
  `index-catalog-genesis.json`, `service-*.owner.json`, or `setup`+`http-1`;
  data `airk/service-data-*.owner.json`; logs `logs-*.owner.json` or
  `job-errors-*.owner.json`; cache `service-*`/`cache-*.owner.json`; program
  `payload-inventory.json` or `install-record.json`.
- **Orphaned login entry** (`ServiceManager::replace_orphaned_split_login` and
  `ServiceManager::clean_orphaned_split_logins`, Windows Task Scheduler and
  Linux systemd user). When no owned registration exists but the OS has an
  entry with this installation's derived name, it is removed and re-registered
  only when it has exactly one command: this installation's `airk` image with
  arguments `__airk_role service-login --install-id <32 lowercase hex>`, plus
  on Windows principal and logon trigger both resolved to the installing user's
  SID (and no non-logon triggers) and on Linux the whole unit file matching
  AIRK's generated definition with no `<unit>.service.d` drop-in folder.
  Otherwise registration refuses with `login_startup_ownership_unproven` naming
  the difference. The outcome is `replaced_orphaned`. In addition, both
  `register_login` and fresh installs with `login_startup = false` scan other
  `airk-service-<32 lowercase hex>` entries and remove only those whose exact
  single command runs either this installation's `airk` image or a provably
  missing AIRK client image (`.../bin/airk.exe` on Windows, `.../bin/airk` on
  Linux) on a connected, mounted, readable drive/parent
  (`airk_installer::path_absence`, requiring `stat(mount).dev != stat(parent).dev`
  for `/mnt/<vol>`, `/media/<user>/<vol>`, `/run/media/<user>/<vol>`, and
  `/Volumes/<vol>`) with `__airk_role service-login --install-id <32 lowercase
  hex>`, on Windows with principal and logon trigger SIDs verified both in the
  scan and in a single-task recheck immediately before deletion, and on Linux
  only when the whole unit file matches AIRK's generated definition with no
  `<unit>.service.d` drop-in folder. Any modified unit, drop-in unit, or AIRK
  split-login entry whose volume is unmounted/disconnected or parent unreadable
  is left in place and named in setup leftovers; tasks belonging to another
  account or live other installations are left untouched. Unmounted volumes are
  recognized only under `/mnt`, `/media`, `/run/media`, and `/Volumes`; if an
  AIRK installation lives on an unmounted volume mounted elsewhere (for example
  an `fstab` `noauto` mount or automount outside those four prefixes), its empty
  mount folder looks missing during a fresh install and Setup may disable and
  delete its sign-in unit and replace `~/.local/bin/airk` and its `rk` launcher
  while leaving the program and data on the volume untouched.
- **Orphaned Windows uninstall registration** (`inno::registration`, Decision
  198). During a fresh Windows Inno install with no unsettled active setup and
  no settled removal owner, Setup inspects HKCU `AppKey`
  (`{1A421FBD-1C33-47AD-9770-AE490F2737CF}_is1`) read-only without requiring
  surviving setup records. If the entry is AIRK's own (`DisplayName = AIRK
  Service`, `Publisher = Ioka LLC`, zero subkeys, stock `"<P>\uninsNNN.exe"`
  and `"<P>\uninsNNN.exe" /SILENT` commands) and both `<P>` and
  `<P>\uninsNNN.exe` are provably missing on a connected, listable drive parent
  (`airk_installer::path_absence::probe_windows_path`: drive root present and
  readable, nearest existing ancestor is a readable real directory without
  reparse points, and Win32 reports `ERROR_FILE_NOT_FOUND` or
  `ERROR_PATH_NOT_FOUND`), Setup discloses replacement in one sentence on the
  review (without appending the generic absence line), omits `AppKey` from
  `unproven_preserved`, and re-verifies the live entry and paths (including
  parent listing via `FindFirst`/`FindClose` and `CreateFileW`
  `FILE_LIST_DIRECTORY` fallback for empty drive roots) in Inno under the
  wrapper lease immediately before removing the single dead PATH entry and
  matching `AIRK Admin.lnk` shortcut and deleting `AppKey`. Otherwise Setup
  refuses with `installation_drive_disconnected` (naming both reconnecting the
  drive and removing `AppKey` when the drive no longer exists),
  `installation_folder_unreadable` (naming the link, junction, or error and
  offering the same `AppKey` removal step when the path can no longer be read),
  or `uninstall_registration_unproven`. An unsettled `active-setup.json`
  (removal or install) blocks `--plan` with its existing refusal
  (`clean_break_removal_incomplete` or `installation_in_progress`) before Inno
  can delete `AppKey`.
- **Orphaned Unix CLI alias launcher** (`shortcuts::orphaned_unix_launcher_target`).
  When `~/.local/bin/<alias>` exists without a receipt on Linux or macOS, Setup
  treats it as replaceable only when it is a regular owner-private file (not a
  symlink) whose bytes match AIRK's exact generated POSIX launcher template for
  this target or for a provably missing `/bin/airk` or
  `/AIRK.app/Contents/MacOS/airk` target checked through
  `airk_installer::path_absence` (requiring an active mount point for
  `/mnt/<vol>`, `/media/<user>/<vol>`, `/run/media/<user>/<vol>`, and
  `/Volumes/<vol>`). Any modified or foreign file stays a collision, and any
  exact AIRK launcher on an unmounted/unreadable volume is left in place and
  named in leftovers or the collision refusal. As with sign-in units, Setup
  recognizes unmounted volumes only under those four prefixes; a launcher
  pointing into an unmounted volume mounted elsewhere may be replaced during a
  fresh install while leaving the volume untouched.

- **Partly deleted installations, orphaned install pointers, and unreadable indexes**
  (Decision 198, F3 Part 2a).
  - **Health and Inno custody (`reuse::verify_healthy`, `inno::require_custody_with`).**
    `verify_healthy` requires `require_start_custody` (so a missing `uninsNNN.exe`,
    `uninsNNN.dat`, or `wrapper-handoff.json` offers `repair` rather than `reuse`)
    and requires both an existing owned `data` folder and zero missing, unreadable,
    or older-format retained indexes. During `repair`, a missing `program` folder
    or missing `wrapper-handoff.json` is allowed only when a settled placement for
    that exact `InstallationImage` exists; any present modified `wrapper-handoff.json`
    or uninstaller file still refuses with `inno_custody_unverified`.
  - **Missing or partly deleted `<program>` folder (`transaction::read_placement_at_pointer`,
    `in_place::verify_installation`).** When `current.json` points to a deleted
    `<program>` or missing `install-record.json` on a connected readable parent,
    Setup reconstructs the installation from a matching settled `ActiveSetup` in
    `active-setup.json` or `setup-history/*.json` for in-place repair/upgrade.
    If `<program>` is `DefinitelyMissing`, `Prepare` recreates private `<program>`.
    If `<program>` exists with surviving files, Setup requires a verified prior
    inventory (from `<program>/payload-inventory.json` or
    `<state>/setup/prior-inventories/*.json`) whose SHA-256 equals the settled
    inventory digest; without one it refuses with `in_place_payload_unverified`,
    names `<program>`, and advises renaming it. Listed files whose bytes differ
    and unlisted files colliding with any new package path refuse with
    `in_place_payload_unverified`; other unlisted stray files stay untouched and
    are named in the review and receipt. During `--plan`, Setup records a private
    per-run program snapshot (`plan-program-review.json`: missing vs present,
    native folder identity, whether `<program>` was recreated after AIRK was
    installed, and sorted unlisted files). When `<program>` was recreated (even
    empty), `plan.txt` discloses `"The program folder <folder> was created again
    after AIRK was installed. Setup installs AIRK's files into it."` `Prepare`
    compares live `<program>` against that snapshot before archiving or writing
    anything, refusing with `setup_review_changed` on any mismatch or undisclosed
    recreation. Disconnected or unreadable paths refuse with
    `installation_drive_disconnected` or `installation_folder_unreadable`.
    On macOS, `unix_replacement::place::install` runs `place_app` even when no
    prior inventory survived; when `<program>/AIRK.app` is absent, Setup places
    the verified staged bundle with no-replace `publish_new_to` (`RENAME_EXCL`)
    so a concurrently appearing entry is never overwritten and a crash after
    placement resumes idempotently, while an existing `AIRK.app` matching neither
    package is still refused untouched (`check_swap_volume` also tolerates an
    absent `AIRK.app` while still verifying swap support on the volume).
  - **Orphaned `current.json` without setup history (Row 5, `in_place::inspect_orphaned_pointer`).**
    When `current.json` exists, `<program>` is `DefinitelyMissing`, and no settled
    `ActiveSetup` matches it, Setup probes `<base>/trim/<install_id>/state-3/{data/indexes,state/service}`
    using the chosen/default bases (or bases inferred from `operation.locations`
    when no explicit review base flags were supplied): disconnected or unreadable
    paths refuse; readable `state` (with readable or missing `data`) keeps that
    storage, preserves readable indexes byte-for-byte, and queues rebuilds for
    missing/unreadable indexes (when `<data>` is missing, the disclosure says
    saved service settings are kept and Setup will request a rebuild); `data` present with `state` missing refuses
    (`installation_state_missing`) rather than installing empty storage over
    `data`; when `program`, `data`, and `state` are all `DefinitelyMissing` in
    the checked folders, Setup installs fresh and discloses pointer replacement,
    the checked `<data>` and `<state>` folders, and that indexes in another
    folder stay untouched and can be kept by choosing those folders in Setup.
    `current.json` stays on disk until `Owner::admit` has durably saved and
    synced `active-setup.json`; the reviewed leftover pointer is stored beside
    the operation (`orphaned-pointer.json`) so a resumed run after admission
    re-verifies exact pointer bytes and `DefinitelyMissing` before deleting
    `current.json`.
  - **Missing, damaged, or unreadable settings database (`in_place::recoverable_publications`,
    `in_place::inspect_orphaned_pointer`, `in_place::kept_publications`).**
    Setup does not automatically reset a missing or damaged `service-1.4.sqlite3`
    in 1.10.3. Read-only review refusals (`--plan`, `--confirm-review`,
    `reuse::verify_healthy`, `kept::select`) stop before making changes and say
    `"Nothing was changed."` (or `"Nothing was replaced or deleted."`), while
    checks after setup has started mutating or on a resumed run (`run_locked`,
    `drain`, `kept::index_again`, `inspect_unsettled_keep_storage`) omit that
    sentence. The sentence describes the review that prints it: an earlier
    `Prepare` that was refused may already have moved the settled setup record to
    `setup-history`. Each settings-database refusal names `<state>/service-1.4.sqlite3`
    and `<state>`, preserves the underlying cause at the end (`Cause: ...`) so a
    permission error is not disguised as corruption, and gives a working
    action for its state. Setup gives separate guidance for contention.
    - In-place repair or upgrade, kept data and orphaned state checks retry native
      index and SQLite lock contention within one five-second observation, with
      25 ms between attempts. An observation that runs out of time reports
      `setup_index_busy` even on the first read. The message names the index
      when known, otherwise the settings database. Close Setup, wait until
      indexing has finished or stop AIRK with `airk service stop`, then start
      Setup again. Only checks before changes say "Nothing was changed."
      Removal review proceeds while indexes are in use.
    - In-place repair/upgrade (`in_place_state_incompatible`, both when
      `<program>` is present and when `<program>` was deleted while setup
      records remain) names closing the holding program, restoring
      `service-1.4.sqlite3` from backup, or stopping AIRK, moving
      `service-1.4.sqlite3` (and any `-wal`, `-shm`, `service-1.4.owner.json`
      and `index-catalog-genesis.json`) out of `<state>` while leaving
      `<state>/setup` in place, moving `<data>` to another folder (when
      present), and running Setup again. No uninstall is required.
    - Orphaned install pointer without setup records (`in_place_state_incompatible`)
      names closing the holding program, restoring `<state>` from backup, or
      moving `<state>` (and `<data>` when present) to another folder before
      running Setup again.
    - Kept data after uninstall (`kept_data_format_unsupported`) names choosing
      other data folders (`/DATA` and `/CACHE`) while preserving
      `is_other_version` classification for unsupported schemas/contracts.
    - Deleted `<state>` folder with saved installation records still present
      (`setup_owner_refused`) names `<state>` and asks to restore it; without a
      backup, neither repair nor uninstall works in 1.10.3.
    - Guard against stripped state (`require_state_database_when_data_bound`):
      when `service-1.4.sqlite3`, `service-1.4.owner.json`, and
      `index-catalog-genesis.json` are all absent from `<state>` while
      `<data>/service-data-1.4.owner.json` exists, `reuse::verify_healthy`,
      in-place repair/upgrade, `inspect_orphaned_pointer`, and kept-data checks
      refuse with the matching message rather than reporting no damage or
      claiming indexes were kept. A fresh installation that never opened a
      database has no `service-data-1.4.owner.json` and continues to pass.
  - **Missing `<data>`, deleted `index.sqlite3` / active slot, and unreadable/corrupt indexes (`checkpoint::inspect_recoverable_publications`,
    `kept::index_again`, `Kernel::rebuild_service_for`, `Replacement::commit_observed`).**
    In-place repair/upgrade allows a missing `<data>` folder (recreating it privately
    in `Prepare`), and fresh install over kept data (`in_place::kept_publications`)
    reuses the same recoverable inspection so one damaged or missing kept index
    rebuilds automatically while healthy siblings stay untouched (future index
    schemas and damaged service registries still refuse with
    `kept_data_format_unsupported`). When `index.sqlite3` is absent,
    `capture_publication` preserves a pending first scan and reports proven
    missing storage for an index that was built. A failed first source-index
    receipt, an existing collection folder, and the absence of a completed
    source scan and an index owner record in every slot establish that a
    publication was never indexed. A missing data or collection folder remains
    missing. Setup reports a never-indexed folder without asking for a rebuild.
    A queued or running job or a due automatic retry suppresses the notice. Only typed `CorruptIndex` errors raised directly while reading
    an index's own files (`index.sqlite3` corruption/empty file, deleted active
    `incarnations/<slot>` directory, interrupted FTS5
    rebuild marker, or empty/truncated/invalid-JSON `active.json`) classify an
    index as unreadable; valid-JSON unknown `active.json`, `SQLITE_SCHEMA`,
    service registry errors, adoption receipt errors, future index schemas, OS
    permission denials, active locks, symlinks/reparse points, disconnected
    drives, and foreign ownership continue to refuse without queueing rebuilds.
    Missing/unreadable/older indexes are named in `plan.txt` (up to `MAX_NAMED = 20`
    plus `"and N more"`), while healthy sibling indexes keep their exact bytes.
    Setup uses the same read-only saved-settings proof as explicit Rebuild for a
    missing index folder. An unproved index is named in the review, receipt and
    completion summaries with the instruction to add the folder with a new
    name. Setup completes without queuing a rebuild for it. The Windows finish
    page also names the accepted rebuilds when both outcomes occur. Each list
    shows at most 20 names and gives the number omitted.
    Before `VerifyPlacement` queues `JobKind::Rebuild` (deterministic key
    `airk/setup-kept-reindex/1`), saved receipts say only that the index is
    missing or unreadable. The receipt records queue acceptance after the job
    is accepted, and any refusal replaces the provisional notice. Setup reports
    the accepted or refused request in the Windows and Unix completion summary.
    When Setup requests a rebuild, its completion text says that saved service
    settings and any healthy indexes were kept. `RecoveryField::KeepsIndexes`
    reports `"reindex"` or `"reindex_refused"` (not `"true"`), and Windows Inno
    re-reads `keeps-indexes` from the retained `operation-request.json` after
    `CompleteSetup` for both `KeepsIndexes` and `IndexesAgain`. Native
    completion consumes the ordinary `operation.json` name.
    `Kernel::rebuild_service_for` and `Replacement::commit_observed` tolerate a
    corrupt previous slot, deleted active incarnation slot, deleted
    `index.sqlite3` (with or without `-wal`/`-shm`), or corrupt `active.json`
    when rebuilding from scratch. In 1.10.3, a worker can stop before taking
    that rebuild job if it cannot read which index copy to use or the copy is
    missing. Setup asks the user to check the job in AIRK Management and gives
    the steps to remove the folder and add it with a new name if it fails.
  - **Missing Windows `AppKey` on in-place repair/upgrade (Row 10).**
    `PlacementRegistrationAllowed` in `installers/windows/airk-service.iss` allows
    a missing `AppKey` when `PlacementKind <> 'install'` (while still refusing an
    `AppKey` pointing to a different program folder).

Regressions: `a_failed_owner_of_another_operation_is_archived_and_released_under_takeover`,
`an_expired_owner_without_a_readable_receipt_is_taken_over_only_after_expiry`,
`only_recognizable_unowned_airk_folders_are_set_aside_and_nothing_is_deleted`,
and the `service_manager` orphan-shape tests.

## Transaction (§5.6)

Removal checks open CLI sessions, sign-in ownership and the Windows program
roster before `Prepared` and the service drain. A refusal names the
affected session, entry or file and releases the pristine removal fence.
Checks after the boundary still verify the exact targets before editing
them. Inno can complete native program cleanup while an ambiguous PATH
receipt remains for the user to review.

Pure in `plan.rs`, tested against `fixtures/split/i4/interruptions.json`.

Placing kinds (`install`, `repair`, `upgrade`): `lock` → `retire_predecessors`
→ `drain` → [`--prepare` stops] → `verify_placement` → `write_record` →
`write_pointer` → `register_login`? → `retire_legacy_trust` → `start`? → `close`.

Removing kinds: `lock` → `drain` → `unregister_login` → `retire_legacy_trust` →
`remove_pointer` → `remove_record` → `purge_data`? → `close`.

Purge/reset removes contents while retaining the native directory identities
of data, state, cache and logs. State additionally retains `setup/` receipts.
Empty roots remain deliberate ownership/recovery evidence; a third directory
at the same path is never adopted as the original root.

- `lock` validates locations every run. Placing kinds (U39/U50): absolute,
  below a top-level folder, no links, no nesting between the five locations,
  no overlap with any pre-split root (both channels and layout families of
  `user_paths`, the pre-split Inno `standalone` folder) or the pointer folder;
  an existing location folder is owner-private (`owned_folder`); the nearest
  existing ancestor of one that does not exist yet is not writable by others
  (`safe_parent`; Windows `require_not_writable_by_others` accepts read-only
  grants to other accounts, U96; Unix the `owned_folder` rule); in
  `--prepare` on Windows the program folder is then created owner-only
  (`prepare_root`) before placement, as the I4 readers require it private;
  each chosen folder is absent, empty, the
  existing installation's, a verified directory-only Unix program tree for
  fresh installer placement, or (program, complete mode) holds only inventory
  files, the record, the inventory, Inno's `unins###.{exe,dat,msg}` and the
  wrappers' `user-path-owner.txt` or `airkctl-link-owner.txt`.
  Removing kinds: the operation's locations equal the installation's.
- A Linux system can put the home folders behind its own link, such as
  `/home -> var/home`. Setup, start, repair and removal open folders behind such
  a host link, and refuse every other link as before (`airk-process::directory`
  states which links these are). A placement review records the resolved
  spelling of the locations that it selects.
- `retire_predecessors` (U13/U14): every existing pre-split install root is
  planned and retired through the existing receipts-only
  `runtime_install::replace_installation` (operation identity
  `framed_digest("airk/split-setup-retirement/1", operation_id)`, candidate =
  the payload inventory digest). U13 acknowledgements are required when any
  root needs removal. A root that cannot be retired is a leftover with its
  reason; a leftover that can restart an old service is listed first. The
  pre-split Inno `standalone` folder is reported, not removed (U74 pending).
  A pre-split shared-manager receipt names the pre-U93 command
  `runtime managed-serve --install-dir <root>`; `service_manager` accepts it
  (with the interim form) for ownership and removal only, never for launch.
  Each setup operation has its own retirement identity, and the installer's
  operation folder does not outlive the installer, so an earlier operation
  cannot be resumed. A replacement journal (`.<root>.replacement-1`) left
  incomplete before its freeze (nothing frozen, no executable admitted, every
  location at its original path with its recorded identity and owner seals)
  is taken over by the next operation, which plans afresh and keeps the
  earlier identity consumed. A journal past its freeze resumes only under its
  own operation and otherwise stays `replacement_in_progress`.
  On successful close, native setup writes the complete receipt rows to the
  owner-private `leftovers.txt` beside the operation and the human notice to
  `leftovers-summary.txt`. If the text report cannot be written, the notice
  identifies that failure and points to the setup receipt. If summary
  publication fails, the native transaction stays settled and the setup role
  returns `setup_leftover_notice_unavailable` with the surviving report
  location. The notice lists possible restart risks,
  programs and registrations first, with at most five entries, then recovery
  actions and counts of preserved files by folder. It discloses the summary
  and names the full report. Preflight uses the same summary and points to
  `plan.json`. The Windows installer shows the completion summary in a
  resizable, scrollable dialog bounded to the wizard's monitor work area.
  Windows reads at most 16,385 bytes and accepts at most 8,192 UTF-16 code
  units of display text. It shows a short fallback when the summary is
  unavailable and a report or publication failure is known. The macOS and
  Linux wrappers display the native summary on the terminal. Structured setup output retains
  all receipt rows, including the original reasons and restart flags.
CLI removal retains the original request and inventory beside an out-of-program
recovery payload. A native refusal releases only the verified copy. The CLI
retries cleanup after its admission child exits. Successful native removal
prunes the copy after settlement and Windows Inno does so at final native
cleanup. Remaining files are reported by location. Later setup clears
verified copies of settled operations and can retry a refused copy when
the exact failure receipt and native refusal prove it never began.

A purge compares its cache and logs under pinned handles against the
original placement's verified bindings. A re-made cache or logs folder is
reported and left in place while removal continues.

- `drain`: for the operation's and the existing record's control roots, a
  `Health` from this user's service whose reported image SHA-256 is the
  existing record's or the payload's `airk`. Each root is asked in the control
  protocol of its owner: `contracts.i1_protocol` of the verified installed
  record for the installed service, and this build's protocol for a service
  that this operation placed. Protocols from 1 to this build's are supported.
  Any other recorded value refuses with `service_drain_unsupported` before
  Setup announces the replacement, and leaves the installed AIRK running.
  `effects/lifecycle.rs` is the only code that speaks an earlier protocol. It
  can send `Health` and `Shutdown` and nothing else, and it never opens the
  earlier registry. Every other client and route still requires this build's
  protocol. The Health response has 30 seconds and a timeout fails the drain.
  `Shutdown` is then fenced to its instance and the exit of its process (90 s,
  the service's worst stop of about 60.25 s with margin; service_runtime
  CONTRACT.md "Stop and upgrade wait"). Only a missing or refusing endpoint
  means that no service runs. The exit of the identified process settles the
  drain, whatever became of the request. Each refusal says whether the service
  was asked to stop:

  | Code | Asked to stop | What setup saw |
  |---|---|---|
  | `service_drain_unsupported` | no | the record names a protocol this setup cannot speak |
  | `service_drain_unproven` | no | the service could not be identified, or no request could be sent |
  | `service_drain_refused` | yes | it answered, but not that it is stopping |
  | `service_drain_unconfirmed` | not certain | writing the request failed, so it may not have arrived |
  | `service_drain_unconfirmed` | yes | the request was written; its answer was lost, or the exit could not be observed |
  | `service_drain_timeout` | yes | it agreed and did not exit in 90 seconds |

  First, when installed images
  exist and the step places or removes files, setup writes the I4
  replacement notice (`replacing.json` beside the pointer, ten minutes) so
  editor windows end their `airk` sessions. For removal, owner checks precede
  publication of this notice, and the installed CLI must exit before setup
  records Prepared and stops the service. A refusal withdraws this
  operation's notice even before Prepared. A pristine refusal restores the
  exact archived placement when one exists, including its original root guards.
  After the drain, setup observes
  both installed images again before it can remove files. The notice stays
  through placement and is removed when the receipt closes.
  Before placement or removal,
  every process running exactly an installed image (except this one) must
  exit by itself within 15 s (`installation_files_in_use`); nothing is
  terminated by the process wait. The refusal lists the open paths and
  process numbers and asks the user to close listed terminals or wait for
  listed AIRK service or sign-in processes before retrying. It then gives
  the VS Code guidance. One process may keep running: the installed `airk`
  that started this setup and waits for it. For a removal that `airk`
  requested it is the direct Unix parent. For a repair by the Linux or macOS
  installer it is the nearest process above setup that is not `/bin/sh` or
  `/bin/bash`, at most two shells up, because `airk service repair` starts
  the installer script. Setup reads parents and images from the kernel,
  before and after the process audit, and leaves that process out only when
  the audit also finds it running the installed image as this user. A name,
  argument or environment variable plays no part. Every other process blocks,
  also one that runs the same image, and no other kind of setup looks above
  the installer. A repair or upgrade that refuses here has already stopped
  the service. Its operation stays unfinished, and setup prints the command
  that finishes it. On macOS, after the removal is Prepared and the
  service is drained, the authorized bundle unregisters its own login job
  before setup waits for remaining image holders. Setup records the login
  step after the wait and the registry checkpoint succeed. It re-observes
  until `placed` or `login_unregistered` is durable.
  Process observation (`legacy_processes`) counts as unobserved only a
  process that could be this user's: on Windows an `OpenProcess` denial (5,
  another account) or invalid parameter (87, exited) is not a miss, nor is a
  failed image or owner query on a process whose open handle reports an exit
  code other than `STILL_ACTIVE`. If the image query fails, the primary-token
  user SID on the retained process handle can also rule out a process that
  belongs to another user. A same-user or unknown SID leaves the scan
  incomplete while the process could still be running. On Linux, `ENOENT` or
  `ESRCH` from process
  metadata, the executable link or a follow-up status or stat read indicates
  an exited process. For `EACCES` on a same-UID executable link, compare
  status credentials from that same pinned proc task. The target's real,
  effective or saved UID or GID must differ from the caller's filesystem UID
  or GID, respectively, or the target's permitted capability set must contain
  a bit absent from the caller's permitted set. A caller with
  `CAP_SYS_PTRACE` or matching credentials supplies no credential evidence.
  Unreadable or invalid target status remains unobserved. For a same-UID
  executable-link `EACCES` with valid target status but without credential
  evidence, read the pinned task's `stat` name. A name that differs from
  every expected executable basename truncated to 15 bytes is outside the
  candidate set.
  Matching names, unreadable or malformed `stat` and other lookup failures
  remain unobserved. AIRK does not rename its main thread. If an LSM or
  namespace policy denies the executable-link read, the audit can miss an
  AIRK image launched through a differently named symlink or hardlink.
  The wait observes an incomplete scan again within the same 15 s and reports
  `installation_files_in_use` for a running image or
  `process_observation_incomplete` for an incomplete scan at the deadline.
- Old editor extensions: for placing kinds, `--plan` reports and `--prepare`
  refuses (`old_extension_running`) while any process runs the native `airk`
  of a pre-split AIRK editor extension (`plan::pre_split_extension_image`:
  `…/extensions/iokaio.airk-*/…/airk[.exe]`), because that extension sets the
  pre-split runtime up again after retirement. `plan.json` carries them in
  `blockers`; the Inno data page does not advance while either
  `location_problems` or `blockers` is non-empty and warns to update or close
  VS Code first (a closed editor cannot be observed). The Unix installers stop
  at the `--prepare` refusal.
- `verify_placement`: every inventory file matches size and SHA-256; version
  equals this `airk`; the placed `airk --version` reports the same
  version; admin digests equal the embedded bundle's; the inventory names a
  signing identity (`payload_unsigned` otherwise) and both placed images pass
  the I4 readers' signature check (`airk_process::signature::verify`, the one
  implementation `airk` uses: Windows Authenticode / macOS `codesign`
  against the C10 identity, Linux digest only); a refusal keeps its code
  (`signature_unverified`, `signing_identity_mismatch`,
  `signing_platform_mismatch`).
- `write_record`: `install_id` is kept for the same program folder, otherwise
  derived from the operation (`framed_digest("airk/install-id/1",
  operation_id)`), so a resume rewrites the same record. Owner-private,
  temporary file + rename.
- `write_pointer`: last of the placement steps, only for a record the I4
  reader accepts; owner-only folder, temporary file + rename + folder sync.
- `register_login` (Windows Task Scheduler, Linux systemd user unit) through
  `ServiceManager::for_installation` (`airk-service-<install id>`, definition
  and receipt under `<state>/login/` on Windows): registered without starting.
  A pending [startup record](#sign-in-startup-across-a-replacement) is settled
  first, whichever setup wrote it, and then decides sign-in startup for this
  operation, whatever the wrapper asked for. A replacement that moved the state
  folder registers nothing else.
  macOS uses the exact placed I4 bundle's SMAppService adapter described below;
  approval requirements and refusals are reported. A failure is recorded as
  `login_failed`. Setup returns the native failure, keeps the owner at
  `pair_published` and lets the original request retry registration. If all
  other requested work finished, decision 150 recognizes the closed receipt as
  proof of the installed pair for later operations. Native setup normalizes
  and archives that proof under the installation lock before a different
  operation is admitted. Read-only review leaves the original owner intact.
- `start`: the installed `airk service start --unless-stopped --json`
  (U94, one start implementation). The Healthy receipt records the health
  document from the reply's `data`. A failed start reports the reply's error
  message, with process diagnostics as a fallback. It is an automatic start, so setup never
  clears a saved Stop. When the kept state has one, setup starts nothing and
  records `started` with the outcome `stays_stopped`. That is a success, also
  for a resumed setup: `healthy` is then not needed to close the receipt. Setup
  prints `AIRK Service stays stopped, as you chose.` on standard error, which
  the wrappers display. Before closing the receipt, Setup writes `stays-stopped.txt` beside
  the operation for the wizard. A new installation has no saved Stop and starts.
  Test: `in_place_journey::setup_keeps_a_saved_stop`. The CLI bounds post-launch readiness at 90 seconds.
  It can re-probe read-only Health within that deadline after a native frame
  read timeout while its child lives. A preflight timeout fails start before
  launch. A failure is recorded and reported when the receipt closes
  (`service_not_healthy`, non-zero exit), and the original setup request can
  resume at the unsettled stage. The Windows wizard shows the readiness check
  while finishing setup when startup was requested.
- `retire_legacy_trust` (local trust plan C, 23 November 2026; phase
  `legacy_trust_retired`), before the start for placing kinds and in place of
  the old trust removal for removing kinds: `http_endpoint::legacy_trust::retire`
  over the state root. Setup uses plain HTTP on loopback. The receipt decoder
  retains `trust_applied`, `trust_declined`, `trust_unsupported` and
  `trust_removed` for canonical HTTPS-era history. Completed predecessors
  with these phases admit upgrades through the ordinary ownership checks.
  Resume treats these phases as history and requires `legacy_trust_retired`
  to satisfy retirement. Current setup records only current phases in active
  receipts. The retirer removes only the CA an HTTPS build's
  setup installed: the certificate named by `http-1/user-trust-1.json` in
  phase `installed`, matched by DER SHA-256, from CurrentUser\Root (Windows)
  or the login keychain (macOS, `delete-certificate -t -Z`; it may ask, which
  is why this runs here in the user's session and never in the headless
  service). Linux never had trust: only files are deleted. A receipt in phase
  `prepared`/`remove_prepared`, of another user or unreadable is residue: it
  and `ca.pem` are kept and reported as a leftover. Then `ca.pem`,
  `tls-identity.json`, `retired-private-key.json`, `user-trust-1.json`,
  `user-trust-1.lock`, `issuer-rotation.json`, `issuer-rotation.lock` and
  `rotation-user-trust-preimage.json` are deleted by exact name (links and
  directories stay; a pending rotation journal is discarded;
  `issuer-rotations/` is reported, not deleted). A portable installation or no
  installation records `absent`; a failed removal records `left` with the
  reason as a leftover and keeps the CA and receipt; it never fails setup.
- Removals: owned login registration, the legacy trust retirement above and the
  pointer (only when it names this installation) and the record. On macOS
  and Linux, where `airk service uninstall` is the uninstaller, the
  `record_removed` step also deletes the placed files: each inventory file
  that still matches its size and SHA-256, then the inventory (matching the
  operation's digest), then the running `airk` last; the link named by
  `airkctl-link-owner.txt` only while it points at this `airk`, then the
  receipt. Unix preserves empty program directories as described above. A changed or
  foreign file is left and listed as a leftover (`plan::program_removal`,
  `plan::owned_link`, `plan::link_action`). The private Windows I4 fixture uses its own
  native removal with exact inventory and custody checks. An interruption after the running
  image is deleted cannot resume; its receipt stays open. Windows leaves the
  Inno-tracked files to the Inno uninstaller. A purge removes owned index data,
  state, cache and logs. The result and receipt name the state setup folder
  with its receipts and the former install pointer's parent with the retained
  ownership, history and exclusion records needed for later setup. Locations
  containing the program or pointer folder are refused. A purge requires
  explicit reset consent, registered source separation and native ownership
  of the selected index storage. External or unproved index storage and
  incomplete legacy trust retirement block the purge and preserve its state.
  Admission binds the canonical control path to the pinned state root before
  passing it to the storage census. The operation keeps the original record
  bytes for ownership and recovery checks. Windows purges through the pinned
  root and through handles opened relative to their parent. It removes any
  reparse point as a leaf and flushes the original root through its handle.

## Remaining qualification and preserved recovery limits

The U40 first-launch fallback inside `AIRK.app` remains separate from the
implemented SMAppService adapter. Actual Mac registration, OS consent and
signed-package notice placement require their platform/artifact qualification.
Moved-program cleanup retires only matching proven payload entries and retains
the old exact I4 record/root for recovery. The root-independent predecessor
roster now discovers orphan registrations, standalone/editor/PATH remnants and
saved schedulers; observation never authorizes name-based deletion. Unproven
ownership remains explicit preserved leftovers, as detailed below.

## Service locations (U89)

`service-login` adopts the record's locations before serving
(`service_locations::adopt`); `service-detached` and `record-error` adopt them
when their control root is the record's `locations.state`
(`service_locations::adopt_for_control`). The log rings of that control root
are then in `locations.logs`, and `airk service logs` reads them there
(`airkctl::logs::locate`). State is the control root; data roots are chosen
per registration by the client (`airk` defaults them to `locations.data`;
AIRK Admin to a folder named after the collection inside it);
the service derives no cache folder. `service-foreground` adopts nothing.

The record step (`WriteRecord`, every placing kind) first makes the record's
`data` and `cache` folders exist, created owner-only like the state folder
(`files::prepare_locations`). An index setup review needs the data folder;
a fresh install, and a reinstall after "delete data", have neither (1.8.32
installed without them, so every setup draft failed).

## Login startup from the service (U101)

The serving service manages its installation's login registration (M21,
`service_runtime::login`) only through this facade: `login_target(control)`
names the installation whose `locations.state` is the service's control root
(else `None`); `login_registered` reads `owned_registration_exists`;
`login_install` and `login_uninstall` hold the setup lock (`install.lock`,
so they never interleave with a setup or removal) and call the same
`effects::register_login`/`unregister_login` with the same
`ServiceManager::for_installation` identity. Both converge
(`already_registered`, `absent`). `login_uninstall` refuses
(`login_startup_in_use`) while the registration's own instance runs, because
removing it ends that instance, which is the serving service. The refusal comes
before the full check. `airk service settings --login off` then restarts the
service once and asks again.

## T0

```console
cargo test -p airk-service --lib setup_role --locked
cargo test -p airk-cli --lib role_admission --locked
cargo test -p airk-host --lib service_locations --locked
cargo test -p airk-core --lib install_record
```

Each Cargo selection must report nonzero selected tests. Record selected test
identities and outcomes; compatibility re-exports do not include dependency
unit tests. Platform-only cases require their native host.


Active owner, terminal history, retained-root proofs, failed receipts, program
record/inventory, fixed pointer and main receipt publication use shared rooted
Process operations through IPC. The owner passes its original authority/program/
state directory handles for the final writes; pathname rechecks are not used
as a replacement for those handles. Root staging creation is relative to its
held parent. On Unix rebinding writes remain within the original directory;
subsequent live-root validation refuses changed names. Windows retains ancestor
name pins. Owner-private staging files are synced before rename and parent
sync errors propagate. Arbitrary uncooperative same-user changes outside the
operation fence remain outside the cooperative installer serialization proof.


## I4 macOS login adapter

Split signed plists invoke `__airk_role service-login-current`; this derives the
installation ID only from strict current I4 and verifies the executing service
path, bytes and C10 before automatic startup. An admitted scheduled login
exits successfully when the resident holds the exact service lease or when a
saved Stop prevents automatic startup. Those exits leave the existing service
or saved stop in effect under launchd's unsuccessful-exit condition and
systemd's on-failure policy. Other startup refusals still fail. Historical explicit-ID
`service-login` syntax is unchanged. The static signed plist does not contain a
per-install random ID. `service-login-control --install-id <id> --action
status|register|unregister [--operation <absolute-original-request>]` runs only
from the exact placed I4 AIRK.app. A setup request must match the durable active
owner and original receipt/roots; ordinary service mutations acquire install.lock
and refuse any unsettled owner. Status cannot authorize mutation. The same
SMAppService Objective-C bridge validates the exact split plist dictionary for
the app's own version; its `ProcessType` is `Interactive` from 1.10.4 and
`Background` before (Decision 209). Legacy managed plists keep their original
branch. Showing the setting reads the record, the executing path and the bridge;
every change also verifies signatures, bytes and the app seal. An in-place
update across the plist change registers an enabled entry again before it
closes; it may read and register, never unregister. It does not do so when a
step failed or the requested start did not become healthy. A setup without a
start (`--no-start`, or a saved Stop) renews too. The receipt step
`login_registered`/`renewed` keeps a resumed setup from registering twice, and
`login_failed` keeps the cause of a refusal, while the report names only the
remedy. A later setup in place renews also when the receipt of the setup that
placed the present app shows that it did not finish and has no
`login_registered` step. RequiresApproval is reported
as consent-required. Setup accepts the Service Management `Submitted` observation
only for the expected channel, bundle identifier, executable identifier and role
arguments, with either the current user's running process at the exact installed
image or, for an idle job, an enabled registration read by that signed bundle.
A verified enabled registration can remain unloaded until login, and removal
can unregister it in that state. Transaction-owned login authorization reconciles
the pointer in its retained authority directory;
it never substitutes the process-global pointer for that captured owner.

During a newer signed DMG's recovery of an admitted older removal, native setup
checks the retained owner's exact installation and observes its launchd job
under the current user before invoking an older service. The archived settled
placement and matching receipt must prove the original login choice. When the
choice was off and launchd confirms absence, setup records the login step as
absent. For a compatible job, the setup worker authorizes the exact installed
bundle at Prepared before it calls the bundle-scoped OS API. NotRegistered and
NotFound are successful absence observations. A legacy Service Management
Submitted job that its installed bundle cannot prove is preserved and reported
with System Settings steps and the exact resume command. Retrying verifies the
current job and the same original removal again.


A moved-program setup drains both exact old/new image sets and unregisters the
old I4 login target before publishing the new pair. Failure to remove that
registration halts placement. After publication, cleanup uses the original
pinned prior program root and the previous settled operation's approved raw
inventory digest. Only matching listed files/inventory are deleted; changed,
foreign, aliased or unprovable files remain explicit leftovers. The old exact
I4 record and old directory root remain as recovery custody because the current
publication contract requires their continued identity. They do not authorize
startup or make the old location the current installation. No recursive old
program deletion or unverified metadata adoption occurs. Missing historical
inventory proof leaves the old payload intact and reports manual recovery.

Before removing any moved prior payload entry, the exact approved raw existing
payload inventory is retained at selected-state/setup/prior-inventories/
<current-operation-id>.json through the private rooted writer. This is the
existing payload format and original digest, not a reconstructed inventory.
Crash resume reads that copy before considering any absent old program file.


Predecessor discovery enumerates both historical and migrated runtime roots
unconditionally for stable/preview, plus every verified fixed universal-launcher
selection (including custom roots). A layout preference is not an absence proof.
Discovery returns paths only; existing native replacement plans must still prove
ownership of every data/state/log/settings/launcher/trust/registration artifact.
Malformed or missing selected launcher targets are reported, never guessed.

The [predecessor orphan roster](predecessor_roster/CONTRACT.md) also runs when no
install root survives. Native registration and saved receipt/path observations
locate candidates; names never authorize deletion. Unknown, refused and unproven
items remain explicit preserved leftovers. Bounded merging prioritizes restart
risks and records an omission marker rather than silently dropping evidence at
Core's existing limit. A predecessor step with remaining observations reports
`leftovers_preserved`, rather than claiming complete retirement.

A legacy I4 image without completed private inventory history grants cleanup
only for its exact two record-bound executable paths/digests/sizes. An editable
unbound inventory cannot add deletion targets. Support files and the unproven
inventory remain visible leftovers for original-installer recovery. Current
settled-history proof enables the full exact listed-file cleanup path.


Wrapper recovery uses exclusive `--recovery-field <closed-selector>` with the
original operation. Native Core canonical/private decoding, original admitted
key/time and live roots, actual native image/inventory/C10 authorize projection.
Fresh unadmitted valid-TTL requests are reviewable but still require Prepare's
full preflight before placement; competing unsettled owners refuse. An unadmitted placing request that matches
an archived Keep removal uses the same adoption checks before recovery
projects its fields. Selectors
include requested-by, kind, operation-id, inventory-sha256, all five locations,
login-startup, start, placement-required and completion-required (the `trust`
selector was removed with the option, local trust plan C). Each
returns one exact UTF-8 scalar (no BOM/newline/control) on stdout and atomically
writes fixed owner-private recovery-<selector>.txt beside that same request.
These derived files grant no independent authority; wrappers read only after
successful verified helper exit. Completion-required is false only for an exact
settled owner with a verified receipt and current pair/removal reconciliation.
A published login-only failure can be retried with its original request;
placing success additionally verifies the full payload inventory (every placed
file, both executables, admin digests) and actual C10. The split payload ships no
`airk-runtime.json`; its pair identity is the I4 record. Read-only
Active observation classifies interrupted metadata without archiving/retiring
an owner or weakening ordinary I4 reads. Wrappers preserve their outer cleanup.

Core Close durably retains the exact original canonical operation bytes at
operation-request.json (digest/equality checked, conflicting backup refuses)
and retains its original raw inventory outside tracked program files. Successful
core completion cannot retire those inputs before outer PATH/seal/tracked
cleanup succeeds. A resume using the backup never deletes that backup. Normal
operation.json remains consumed; no new operation/key or reconstructed inventory
is created. Recovery projection can therefore reconcile successful removal even
when the outer uninstaller already removed the program's inventory.
Removal preflights purge scope before admitting a new owner. Native setup
persists the existing `Prepared` stage before the first service drain or
session notice. A refusal before that boundary releases the exact admitted
owner when its original installation is still verified. The native diagnostic
begins with `removal_not_started` so the caller can display the reason and avoid
offering to resume that refusal. Receipts after an effect may have started
still require the exact original request. Windows wrapper recovery projection
reports the earlier operation's guidance without suggesting a resume of the
new request. When Windows Setup can verify the original uninstaller pair,
private saved request, retained image and inventory, it prints the complete
PowerShell command even if the installed service image is still present.
This also applies to a failed or expired admitted removal whose receipt
cannot prove it stopped before drain. Startup guidance directs the user to
Windows Setup for that verification. The user waits for the silent uninstaller
to finish before running Setup again. On Unix, Setup verifies the retained
CLI removal request, inventory and exact service image in the user's private
recovery directory. It gives a shell command that runs that image with the
original request, including a 1.9.0 request admitted before expiry. The command
preserves the saved deletion choice and locations. On Unix the CLI waits for
native removal, verifies its successful receipt and reports failure with a
nonzero exit. For a removal, the native role exempts only its direct Unix
parent from session drain when the saved CLI removal and same-user process
audit identify it as the installed client. Other processes running the same
image still block
removal. Windows dispatches the removal in the background and explains how
to continue if no receipt appears. External index storage blocks purge until native retirement has
finished and its guard is clear. A retained policy registration remains in
all source overlap checks. Within the admitted data root, Remove everything
retires storage with a saved owner for the same catalog namespace and removes
empty, regular writer advisories with valid collection names, including those
left by retired indexes. Unproved entries remain in place and the result lists
their paths, including directory names that cannot be verified. A resumed
purge reopens the original, pinned state directory and uses its catalog
after pointer removal. Catalog cleanup follows successful index storage
cleanup. Setup can reuse the same verified data-directory object after a
settled purge. It opens a fresh catalog and leaves the unproved files alone.

Windows Inno calls `--finish-inno-removal` before committing its tracked
cleanup. Inno 6.7.1 can release its launching uninstaller with success
during tracked cleanup. The native role verifies the settled original
operation and inventory, retains that inventory with its private receipts,
then removes exact payload files, their empty directories and the handoff.
Inno retains custody of its verified EXE/DAT pair and, if present, one `.msg`
file with the same base name. Native cleanup checks the owner, access rights,
regular file type, single link and default stream for these entries, and the
sealed length and SHA-256 of the EXE and DAT. It probes delete sharing for
the EXE and optional messages file before Inno can signal success. Inno 6.7.1 holds the DAT open
for exclusive read/write access before any uninstall script callback. On a
DAT sharing violation, native cleanup checks the direct launcher's image
against the sealed EXE bytes, finds a matching open file in that process and
compares its native identity to a no-follow, metadata-only handle for the
installed DAT. It hashes the complete DAT through a read-only view of that
same open file without advancing Inno's file position. Both digest proofs
use the existing sealed handoff format.

Inno removes its files and registration through normal tracked cleanup.
Native cleanup removes the program root when the Inno files are absent and
the root is empty. An unrelated share conflict, changed entry, nonempty
owned directory or missing custody fails cleanup before the wrapper reports
completion. The original operation, native settlement receipt and cleanup
diagnostics remain available for retry.

A finished Windows setup continuation can retire its earlier failed recovery
folder. The cleanup sweep requires the later producer's completed wrapper
marker, the byte-identical saved request and a matching closed, successful
native receipt. It records the same completion hash in an earlier private
folder with a failed or absent marker before retiring it. Existing ownership,
no-link, bounded-roster and held-file checks still apply. A folder it cannot
verify or remove stays and is reported.

Outer producer exclusion uses an actual kernel lease, not an expiry or env
boolean. Unix --wrapper-lease-script execs /bin/bash with only the original
--resume request (+--silent when --wrapper-silent); the exclusive private
wrapper.lock open-description is inherited by shell copy/mv descendants. Native
setup children verify the inherited file identity/privacy/lock and mark their
own descriptor close-on-exec, so their resident service descendants cannot
retain it. Windows wrapper-lock-handle creates/validates an exact-user protected
Global mutex, duplicates an unowned handle to the kernel-captured birth-checked
launcher. The Inno producer thread must acquire it, hold through placement and
outer finalization, then release on that same thread. Kernel abandonment follows
actual owner death, never a supplied PID or time limit. The environment FD value
is only a lookup hint and never authority. Fresh requests still need full native
Prepare admission; same-key recovery uses the exact admitted original bytes.

The Windows opaque HANDLE scalar is create-new only in a fresh per-producer
private projection directory. Inno copies the exact original request and raw
inventory bytes there, retaining their hashes; these diagnostic copies share
the original key and grant no new admission. Every scalar query uses that
producer's projection context. Prepare, Complete and final seal retain the
original operation path. Concurrent same-original producers cannot overwrite
each other's process-local numeric HANDLE rendezvous.

Inno NativeComplete seals finalized EXE and DAT custody immediately after
PairPublished and before login registration or StartRequested. This pending
writer requires the typed active owner, identical original operation and
published candidate, unchanged roots, the placed `airksvc`/`airk` digests and
sizes equal to the I4 record, the full payload inventory and actual C10 proofs
(no `airk-runtime.json` is read).
Ordinary and candidate-continuation startup both require the matching private
handoff plus actual EXE/DAT hashes and uninstaller signature. The outer
--seal-inno revalidates the same record after PATH; it does not mint a new key.
A pending handoff alone never grants removal: completed private inventory
history remains mandatory. Missing or sibling-operation custody refuses start.

Interrupted placing resumes that already recorded PointerWritten repeat the
same typed-owner seal before each remaining RegisterLogin/Start action. They
reverify full payload and actual original candidate/root proofs before invoking
the existing verified writer. A missing custody record can therefore recover
under the same operation; changed/foreign I4 and sibling operations never reach
the writer. The existing startup custody refusal remains mandatory.

## Platform placement of removal/seal helpers

All hosts remove the same verified file-entry tuples and retain the original
root identity checks. Windows uses exact-handle disposition for empty
directories. A Unix purge uses the protected-parent check described above.
After settlement, purge removes verified empty data, cache and log roots.
The result names each empty default data, cache or log parent that remains
when no record shows AIRK created it. The selected-root and staging-parent identities record which
objects setup used. They grant no authority to remove the parent.
The result locates the retained setup receipts and inventories under state.

transaction::completed_for is private Windows-only reconciliation for the
Inno final sealer, its only production caller. Its full settled-owner, root,
original operation and receipt validation is unchanged. Shared admission_time,
startup_allowed, Active observation, interrupted owner recovery and scalar
completion reconciliation remain compiled for all supported hosts. These cfg
placements do not remove live macOS or Linux recovery duties.

## CLI aliases (1.9.0)

The native setup owner manages a convenience alias while the native executable
remains airk. Unix wrappers exec the absolute installed client with exact
"$@" forwarding; Windows .cmd wrappers invoke canonical sibling airk.exe,
disable delayed expansion and preserve exit status, without CALL or another
native executable. The existing airk-airkctl-link/1 receipt, parser and cleanup
semantics remain unchanged. Portable packaging owns separate root convenience
wrappers and never participates in installed alias selection or PATH changes.

Interactive installers probe the original caller PATH and the installation
slot. If rk conflicts, the user can choose another name or no alias. Unattended
default selection uses the first available rk, rk1, ... rk9999 and refuses
exhaustion. An explicitly selected conflicting name refuses without automatic
renaming. Names contain 1..32 ASCII letters/digits/_/-, starting with a letter;
airk, airk and Windows device names are reserved case-insensitively.
Selection checks all PATH entries and the future alias directory; Windows also
checks the captured PATHEXT variants plus .exe/.com/.bat/.cmd. Current owned
slots are exempt only through the original admitted installation/receipt.

Native private setup argv accepts --cli-alias NAME, --no-cli-alias or
--auto-cli-alias, mutually exclusively. Named/Auto also require
--cli-alias-search-path with the original caller PATH (bounded to 32768 bytes,
256 entries). Selection flags are accepted only on first Prepare, the Unix
WrapperLease handoff, or AliasProbe. --probe-cli-alias with Named emits
available/owned/collision; with Auto it emits the proposed name. Native writes
the same scalar to cli-alias-probe.txt beside the private operation. This probe
does not admit an operation, reserve a name, create an intent or change the
installation. No-alias needs no probe.

Native Rust owns strict serde JSON serialization of these private alias
records. Trim's portable launcher has no managed alias selection or probe.
- cli-alias-intent.json beside the original request: airk-cli-alias-intent/1,
  original operation SHA256, selected alias or null, original PATH, its absolute
  lookup directory and Windows extension snapshot. Unix seals this create-only
  intent under the authenticated wrapper producer lease before re-exec into
  --resume; Windows seals it during first Prepare. Later prepare/complete and
  recovery reopen it and refuse selection overrides. Relative/empty PATH entries
  retain the original lookup directory. Legacy requests without an intent select
  no new alias. Final publication rechecks the saved choice and refuses a changed
  collision set rather than choosing another name. On automatic repair or upgrade,
  an existing verified custom choice or explicit no-alias choice is retained.
  A new conflict with the retained name requires review.
- cli-alias-owner.json in the program directory: airk-cli-alias-owner/1,
  install_id, alias, exact launcher_path, canonical target and launcher SHA256.
- cli-alias-note-owner.json in the program directory: airk-cli-alias-note/1,
  install_id, canonical target, selected alias or null and exact note SHA256.

Unix destinations are beneath native account-home/.local/bin. Missing .local
and bin are created through held same-user protected parents; existing safe
0755 directories remain unchanged. The regular launcher is chmod 0700 before
publication. Windows destinations are <verified client parent>/<alias>.cmd,
outside the static payload inventory. Held-file policy requires a same-user
regular single-linked file with no redirection or alternate streams. Both
backends publish staged, synced files through held-directory primitives.

Fresh creation requires an absent destination and stage; identical unowned
bytes are not adopted. The private receipt precedes publication so an admitted
repair/recovery can recognize exact receipt-bound staging bytes after a crash.
Partial/changed staging files are preserved and refused. A valid private
installation receipt authorizes same-alias repair/upgrade of a safe owned
passthrough even when its contents changed, using staged atomic replacement
under the setup lock. Stage and destination are rechecked before publication.
This upgrade authority does not apply to unowned files or unsafe metadata.

Changing the choice retires the prior exact owned alias first; no-alias never
disables the canonical client. Relocation and uninstall run dynamic alias/note
cleanup under original installation custody before install-record removal on
all platforms, independently of static-payload removal (including Windows
Inno). Removal requires exact original bytes; changed wrappers, notes, receipts
or unsafe objects remain explicit leftovers. Unix compare/unlink retains the
existing same-user serialization limitation; Windows uses exact pending-handle
disposition. Neither .local nor bin is removed.

airkctl-aliases.txt records the actual alias or none, full shortcut path and
canonical client path, without PATH contents. The note is owned by its separate
private receipt and updated/removed only from exact original bytes; unowned or
modified notes are preserved. Installers display it and conditional manual PATH
guidance. They do not infer original PATH from the resumed wrapper's restricted
tool PATH, claim bare commands work when the directory is absent from PATH,
or edit shell profiles for optional aliases. The macOS installer can add the
canonical airk directory as described under Platform wrappers. Shell
aliases/functions may still shadow executables.

### Obsolete VS Code command on Windows

On successful Inno and copy-only setup, inspect the default Code, Code - Insiders
and VSCodium user and named-profile storage locations. Retire only a regular,
single-linked `iokaio.airk/service-cli/bin/airk.cmd` whose exact UTF-8 command
bytes invoke the historical stable or preview AIRK launcher. The pinned file's
owner must match the current token user or default owner SID. The file must have
a single unnamed data stream. Preserve redirected paths, extra streams and modified files.
If the directory also contains another command, retain its PATH entry. Otherwise
remove exact matching user PATH entries while preserving their registry value kind
and all other entries. Copy-only setup adds no PATH registration. The VS Code
extension uses the same checks in its own storage.

### Windows PATH entries blocked by the OS (1 December 2026)

Windows alias selection skips a caller PATH entry for the current scan when
its metadata lookup returns `ERROR_ACCESS_DENIED` (5) or
`ERROR_UNTRUSTED_MOUNT_POINT` (448). Selection continues with the next entry.
After a refusal, setup makes no further lookup in that entry in the same
scan. It does not resolve or retry through a junction target. Missing
candidates, occupied names, other errors, and the checks of the actual
alias destination and its staging slot retain their existing outcomes.

Prepare seals skipped entry positions and reason codes in the optional
`skipped_paths` map of the private `cli-alias-intent.json`. Positions are
zero-based in the captured PATH. Completion rechecks the captured PATH
from scratch. The main setup receipt reports the skips observed in Prepare
and completion as bounded, non-restarting leftovers with the PATH entry
and a `cli_alias_path_skipped` reason. AliasProbe keeps its existing scalar
output and remains a preview. Older intents without this map decode with
an empty map.

Trim portable startup uses `.\rk.cmd open` on Windows or `./rk open` on Unix
from the extracted folder. It uses the package's own launcher and performs
no PATH scan or managed alias selection. No native setup transaction is
created. Approve each source folder separately in AIRK Management.

The signed Windows installer accepts `/SKIPPATHALIASCHECK` for a new
placing operation, including a silent upgrade. Inno writes the same I4
option and sends the original request to the signed native setup role on
its existing plan, prepare, complete, and seal route. It omits the alias
page and alias selection arguments. Native setup refuses combined alias
selection, records `cli_alias_path_check_skipped` in the original receipt,
and leaves existing alias files alone during an in-place upgrade. Current
ownership, compatibility, payload, root, and recovery checks still apply.
Resume reads the original request and refuses a new opt-out switch.

## Windows starter jobs

Setup starts the service through the installed client's usual native launch.
If the service stays in a Windows job that may end it with the starter, the
client emits a single advisory on stderr. The Windows wrapper relays that
advisory in Setup progress and on the completion page. The existing health
observation and setup receipt carry their existing data.

## Direct portable startup in Trim

Trim's package launcher uses its extracted pair and package-private storage.
The detached role verifies those inputs before starting the normal resident
and its first-start catalog. Portable runs publish no setup record, placement
transaction, managed pointer, PATH choice or OS login registration. The
portable command to launch is `rk open`; approval of a folder is a separate
native catalog operation. Use the extracted `rk doctor` and `rk service stop`
to inspect and stop that copy.

### Managed state generations

`MANAGED_I4_CONTRACT` (`airk-state/3`) names the one storage generation this
build opens. It is the only value a later generation changes. Its number also
names the storage namespace: `trim/<install id>/state-3/<role>/<leaf>` below
each reviewed base, for data, state, cache and logs.

`in_place::current_state` is the only classification of an installed record.
Plan, Prepare, verification, transaction, admission, recovery and finalization
all use it:

| Installed record | Transition | Storage |
|---|---|---|
| none | `fresh` | new roots of this generation |
| this build's state identity | `retain_trim` | the recorded roots; repair or upgrade |
| any other state identity | `predecessor_replacement` | new roots of this generation |

A replacement source needs a verified record pair, program and settled
custody. Its version does not matter, except that the candidate must be newer:
Setup refuses an older candidate, and the same version with another state
identity. Setup reads the source only as metadata. It keeps the program
location and the install ID, and leaves the earlier data, state, cache, logs
and source folders untouched. Setup never opens the earlier registry, catalog
or indexes, so it does not know which folders that installation approved.

The preview shows the four new folders. Setup refuses them when they overlap
the program or any earlier root, or when one already exists. The exception is
a folder that an unfinished setup provably created and never published, under
[Abandoned setup takeover](#recovery-from-failed-or-abandoned-installs-decision-15-nov-2026).
The user must review source folders and agent availability again. Indexing then
creates each publication.
[Decision 179](../../../../docs/campaigns/workbench-v2/decisions.md#decision-179--fresh-managed-storage-when-replacing-19x)

Setup checks AIRK's own folders only. Because it never opens the earlier
registry, it cannot see whether a folder approved there contains one of the new
folders. The rule that no approved or added source may overlap any of the five
active locations belongs to the registry and its approval route (Trim T06c), at
the moment a source is approved or added. Setup does not repeat it.

### Sign-in startup across a replacement

A replacement keeps the choice the user made for the earlier installation.
The sign-in entry is named `airk-service-<install id>`, and the install ID
survives replacement. AIRK 1.9.201 and earlier named it after the user and
state folder. This section covers the Windows task and the Linux systemd user
unit.

**Record.** In Prepare, after admission and before anything is published,
`ServiceManager::observe_login` writes `<new state>/login/login-carry.json`.
Until the owner is Prepared, a repeated Prepare looks again and replaces the
record; from then on the recorded choice stands. Prepare never replaces a file
of that name which is not such a record. If it cannot write, it refuses with
`sign_in_startup_unrecorded`. The file is owner-private JSON of at most 64 KiB,
and unknown fields are refused:

```json
{"schema":"airk-login-carry/1","install_id":"<install id>","startup":{"choice":"on",
 "entry":"<earlier name>","receipt_sha256":"<sha256 of the earlier login receipt>",
 "state":"<earlier state folder>","airk":"<earlier airk program>","switching":false}}
{"schema":"airk-login-carry/1","install_id":"<install id>","startup":{"choice":"off",
 "left":{"entry":"<name>","reason":"<text>"}}}
```

`left` is absent when there was no entry to report.

**On or off.** Startup is on only when the earlier login receipt names one of
this installation's two names and its exact command, the OS holds that
definition unchanged, and it is enabled. A task that is absent, disabled,
edited or without a receipt counts as off. Setup does not touch such an entry
and reports it as a leftover if it exists. On Linux a proven unit with any
`UnitFileState` other than `enabled` counts as off. Setup only reads the
earlier state folder.

An earlier installation may itself hold an unfinished record. Its choice then
moves on unchanged, so a second replacement does not lose it. If that record
cannot be read, the new one is `off` with the reason under `left`. Only a
missing file means that nothing is recorded.

**Settling.** Whoever finishes the installation settles the record after the
new pair is published: the same operation, a resume, a later package that took
over, `airk service settings --login on` or `off`, or removal.
`ServiceManager::settle_login` proves both entries again just before the first
change:

| Found | Result |
|---|---|
| Record `on`, earlier entry still proven, new name free | `switching` is written as `true`; the earlier entry is removed, the new one is registered and verified |
| Record `on`, earlier entry now absent | off; nothing is changed |
| Record `on`, earlier entry disabled or no longer proven | off; nothing is changed and the entry is reported |
| New name held by anything setup cannot prove | both entries, their files and their receipts stay as they are, and the occupant is reported |
| Record `off` | off; nothing is changed |
| The file does not read as this installation's record | off; the file and every entry stay as they are, and the file is reported |

The outcome is saved in the operation's receipt before the record is cleared:
phase `login_registered` with outcome `carried_over`, or `not_registered` and
the reason. The phase is then satisfied, so a resume neither registers startup
nor looks for an orphaned entry. A `carried_over` record is cleared at once; any
other stays until the operation closes, so a package that takes over before
then settles it the same way. A failure keeps the record, closes with
`login_startup_failed` and says to run the installer again. A later request
through `airk service settings --login` is the user's own and works as usual.

**Clearing.** `forget_login_choice` removes the file only if it reads, at that
moment, as a valid record of this installation. Any other file in its place
stays byte for byte and changes no entry:

- Complete and a resume save `not_registered` if they have no outcome yet. The
  receipt lists the file with its path under `leftovers`, and setup finishes.
- Uninstall lists the file the same way and continues with this installation's
  own proven entry. Without the record it does not know the earlier entry, so
  the leftover says to check the sign-in settings. A purge the user asked for
  still removes the whole state folder except `setup`.
- `airk service settings --login on` and `off` refuse with
  `login_startup_failed`, name the file, and ask the user to move it to another
  folder and run the command again.

With `switching` set, an absent or disabled earlier entry is setup's own work.
Under the new name the proof is the receipt `<new state>/login/login-owner.json`,
which the switch writes before it creates the unit or task. With a valid
receipt, settling accepts the finished registration, or takes back the exact
definition that is not enabled and continues. Without one, or when the receipt,
the definition or the entry differs, the name is occupied. An interruption
therefore leaves at most one AIRK entry. Uninstall and `airk service
settings --login off` follow the same proof, settle the record as off and remove a proven
earlier entry.

Before an uninstall stops the service, `preflight_uninstall` checks the sign-in
entry. With `switching` recorded, it also accepts a valid new receipt whose
definition, unit or task does not exist yet, if the earlier entry is absent or
still proven. The uninstall then takes the receipt back. An edited receipt or
definition, or an entry without proof, still refuses with
`login_startup_removal_failed`, and nothing is changed.

Two cases cannot be told apart from setup's own unfinished work, and the next
run then finishes the move. Setup stops after writing `switching` and before its
first change, and the user turns the earlier entry off. Or setup stops after
registering the new entry and before saving the outcome, and the user deletes it
or, on Linux, disables it.

**macOS.** The registration belongs to the signed application, not to a state
folder. Setup writes no record and changes nothing. It reports sign-in startup
as not verified and names the system setting to check. Whether a registration
survives the bundle swap is a platform qualification case.

## Retired portable registration

The extracted ZIP starts with rk and does not register with Setup. Historical
I4 portable records and journals keep their canonical formats and exact-path
checks. Ordinary Setup refuses a portable placement request or any placement
or removal against a recognized registered portable copy. It also refuses to
resume an unfinished portable registration or removal. Managed startup
and recovery refusals precede installation lock creation, including removal
queries for the wrapper lease. A malformed journal refuses before Setup gives
any guidance about a legacy pointer. Setup leaves
the extracted folder, record and saved data in place.

The diagnostic names the exact private authority file. Close any old installer
or uninstaller, then move the named active-setup.json or current.json to a
private backup outside the installation metadata directory and retry. If both
files remain, the journal is reported first and the pointer is reported on the
next retry. The preserved install record stays in the extracted folder. Setup
does not archive or delete the protected files on the user's behalf. A settled
removal remains readable as history. The archive client can still continue an
originally authorized managed removal.

## Disposable runtime replacement tests

In Windows debug builds with `test-i4-fixture`, the replacement test selects
an owner-private fixture before service startup reads an install pointer. The
admitted control path must be the fixture's exact `state/control` directory.
Pointer lookup uses the fixture's `install-pointer/current.json`, and a fixture
record can name only its own program directory. The test checks the foreground
process's recorded pointer class and retains stderr from detached starts.

### Foreground I4 fixture

The Windows debug foreground I4 harness writes a disposable Portable record
with an exact fixture layout and signing marker. After foreground admission
verifies the service image and pins the fixture pointer and record, startup
exempts that current record from portable retirement at the admitted control
root. Startup still checks active journal custody and takes the installation
lock. The runtime-only selector and signed portable Setup selector have
separate admission paths.

### Starting with new settings (Decision 205)

Managed in-place repair and update can start fresh when an existing settings
database is missing or conclusively damaged. Setup only moves data that has an
AIRK data owner record or contains entries in the collections folder. It names
each earlier folder in the review and receipt. A read-only review uses action
`new-settings` for damage and projects the original repair or upgrade kind. The
wrapper passes the typed approval or a dedicated interactive confirmation. A
missing database keeps the ordinary repair or upgrade approval. The native
lease and Prepare rebuild the settings review and compare it to the same
owner-private review receipt, including the old and new names and identities.
Every settings reset offer supplies `settings_review_sha256`, including
a repair or update with a missing database. A review with no reset projects
`none` in its scalar. This binds
the native diagnosis and saved folder identities to the exact installed
record, five placement folders and repair or update action. The wrapper
refuses a mismatched approval before Prepare. Within the applying run the
native review receipt remains the authority under the lease. It is compared
in both directions, so a newly missing or newly healthy database requires a
fresh review. In the Windows wizard, Back brings up the new plan on the final
Ready page.
On Unix, the explicit restore-only wrapper mode invokes
`--restore-settings-folders` under the installation lock. It never runs a
plan or places files. After admission, only the original admitted operation
continues the change.
Unreadable, locked, foreign and unsupported state refuse replacement.

The native setup role owns `settings-reset.json` (format
`airk-settings-reset/1`) in the same authority directory that holds the active
setup. It records the verified installation, original operation hash, prior
inventory digest and the native identities of the original directories,
their parents and the prepared empty directories. Setup archives the earlier settled owner and checks the record's size limit
before staging the empty replacement folders. It writes and syncs the
record under the setup lock before the first rename. Settlement opens each
selected and earlier path again and checks its identity. The Unix path
observation shares matching ancestor handles between that pair of
snapshots so repeated paths fit the normal Mac descriptor limit.
Each backup is a no-replace sibling. No backup is copied or merged. Cleanup removes only an
empty directory with the recorded identity. If staging stopped before the
record was written, the same operation may reuse its exact private empty
staging names. Unknown, foreign or damaged records are named and retained.

| Last durable position | Interactive rerun | Remove | Silent rerun |
| --- | --- | --- | --- |
| Empty private folders staged before publication | Reuse the matching empty names when retrying the same operation | Ordinary removal applies because the original folders are intact | Reuse the matching empty names when retrying the same operation |
| Record written, one or both originals moved, or empty replacement roots placed before admission | Restore both old names using only the recorded identities, then show a fresh review | Restore both names after authenticating the installed removal image, then apply the removal request | Stops and names the pending setup |
| Exact operation admitted | Continue that operation through ordinary Setup recovery | Stops while Setup owns placement | Continue that exact operation, without granting a new settings approval |
| Successful completion, including a stop before archive or clearing | A read-only review leaves the record alone. Before applying, verify the settled owner and its receipt, then finish archiving under the setup lock | Finish the same archive under the lock before removal, then name the preserved folders and keep them | Applying the change finishes the same archive first |

A settings-offer mismatch uses the `settings_offer_changed` detail under
`setup_review_changed` or `setup_action_changed`. The Windows wizard refreshes
the offer when Back returns to Ready. The next Install uses the newly reviewed
request or stays disabled if review cannot continue. Ordinary action refusals
keep the existing same-window retry.

Setup examines the pending transaction at startup. Ordinary launch must wait
for a consistent installation. The candidate can start only through the
existing active setup startup gate. If either an operation or its rollback
fails, Setup returns the operation's failure and any rollback failure
together. The archived records name the saved folders in removal reports.
Recovery keeps the pending record if writing the archive fails. When the disk
is full, Setup asks for more space before applying another change. When Setup
reads archived history for the removal report, an unusable history directory
or entry only omits the saved-folder hint. Removal leaves the saved folders
alone. A pending reset still requires its verified recovery and archive.
**Remove everything** applies to the current installation. Its approval
does not cover the saved folders, which the report names and leaves for
the user.

### Signed portable journey

The Windows debug `test-i4-fixture` selector binds a disposable, owner-private
root and a marker tied to its native directory identity. The CLI and each
setup, removal or start child check the fixture independently before choosing
the pointer. The child obtains the actual launching client image through a
retained native process handle. The approved Windows signature policy applies
to the launcher, service and program client. Removal uses a byte-identical
signed client copy outside the program directory so the original images can
exit and be removed while the launcher remains available for admission.

The scoped transaction uses the production operation, inventory, signature,
receipt, lock and recovery adapters. Only the fixed fixture roots and
portable installer class are admitted. PATH probing, login startup, real
registry or installer registration work, and predecessor retirement are
outside the fixture boundary. Normal targets and release builds have no
fixture selector. [Windows fixture design](../../../../docs/campaigns/workbench-v2/portable-i4-fixture-proposal.md)
