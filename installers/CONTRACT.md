# Installer wrapper contract

The native setup role owns I4 operations, ownership, placement admission, recovery and readiness. Wrappers retain the same canonical operation and verified external setup image across prepare, placement and completion. They do not infer successful installation from file placement.

## Headless and failure boundary

All public wrappers accept exact `--silent`. This means no prompts or stdin reads; there is no certificate trust to consent to (local trust plan C: loopback is plain HTTP, and the Windows `/TRUST` switch, the shell wrappers' trust prompt and the operation's `trust` option are gone; setup only retires an HTTPS build's owned CA on upgrade). A required user-consent operation refuses with an actionable nonzero result. Existing platform silent aliases remain accepted. A failed post-placement setup or PATH update returns nonzero, even when the platform installer has placed files successfully. Windows reserves exit 11 for this finalization failure.

Before native execution, wrappers create a fresh private persistent recovery directory outside installer temporary storage. The verified setup image, operation request and native diagnostic paths survive failure. An unfinished or failed run keeps its original recovery directory. After finishing its platform steps and giving the result to the caller, the wrapper asks native setup to delete proven finished copies. The wrapper never recursively deletes a discovered recovery folder. Canonical I4 JSON uses UTF-8 without BOM, compact field order and one trailing LF; ordinary Unicode remains literal. Native Core remains the schema owner.

Windows uses Inno Setup GetCustomSetupExitCode for sticky post-install failure; PrepareToInstall failures retain its native nonzero exit. See the [official event contract](https://jrsoftware.org/ishelp/topic_scriptevents.htm) and [silent flags](https://jrsoftware.org/ishelp/topic_setupcmdline.htm). Wrapper fixtures exercise compiled Inno events with inert payloads and isolated AppIds; they do not qualify native installed journeys.

After native completion and the PATH update, Windows invokes the native `--seal-inno` mode with the retained original operation request. Core's `airk-inno-handoff/1` binds the current I4 identities and both uninstaller EXE and DAT bytes; an EXE signature alone does not bind the compiled Pascal script. A seal failure is a finalization failure with exit 11. Inno 6.7.1 saves and closes its uninstall log before `ssPostInstall`; the compiled inert wrapper test compares both files at that event, `ssDone` and process exit. The native helper owns receipt validation and serialization; Pascal does not mirror its schema.

## Cleaning up after a finished run

On Windows, installation closes and verifies the Inno removal files before it writes the complete marker and publishes the result. Uninstall writes the marker when Inno reaches `usDone`. Inno creates a new restricted folder in local app data beside the recovery folders. It checks and holds the parent path, then copies the cleanup program into the new folder. Inno verifies the copy and uses that folder as the program's working folder. Inno pins the copy while the program runs, then removes the copy and the folder. If Inno stops first, the next finished Setup can remove the private staging folder after the copy is no longer in use. If Inno cannot prepare the folder or verify the copy, it keeps the recovery files and tells the user. The completed result stays successful. When Setup checks the command shortcut on Next, it shows the same waiting page as the location check and closes it before displaying a suggestion or error.

Linux and macOS publish any requested result before retiring their own recovery folder. A wrapper running under the original wrapper's lease can retire just its own verified temporary image. After reading and delivering the result, the outer shell checks the other recovery folders and retires eligible removal records. A failed handed run clears its own throwaway copy if the original is elsewhere. The macOS packaging script and the native sweep share `macos/bundle-files.txt` for the app bundle inventory. airkctl uses the same cleanup after it confirms a successful native receipt and flushes the result.

Windows shows the remaining paths in one **AIRK setup leftovers** window. The button opens a lasting report when available or the full temporary report while that window is open. Silent Windows runs log the same details. The launcher of a silent child removes its own verified relay image when the child exits. It keeps the log if the child fails. When that log is outside its recovery folder, the launcher also removes its own empty folder. Unix wrappers print them to the terminal. Setup writes a lasting `leftovers.txt` beside a retained request when deletion fails. Unfinished runs and unknown files are named and stay in their own folders. Cleanup leaves the success or failure of the installation or removal as it was. [Native cleanup rules](../crates/airk-service/src/setup_role/CONTRACT.md#retiring-finished-setup-files)

## Three packages for each target (1.10.0)

Each of the four targets ships a VSIX, a standalone installer and a portable ZIP.
Each package works offline and needs nothing from the other two. They are built in this order,
and each step reads the bytes that the step before it verified:

1. One matched, verified `airksvc` and `airk` pair.
2. The standalone installer that places that pair.
3. The target VSIX: the tested base extension plus exactly three files under
   `extension/installer/`. These are the installer from step 2, `setup.json` and
   `guide.md`. Nothing in the VSIX is executable until the extension copies the
   installer out.
4. The portable ZIP: the same pair under `runtime/`, the launcher, the root
   manual and a copy of the VSIX from step 3.

The names have one owner, `scripts/standalone-installer-contract.py`. A
release has all twelve packages or none: assembly refuses a set with a missing,
changed or unverified package. Each package manifest records its size.
`setup.json` (`airk-extension-setup/1`) names the version, commit, channel,
platform, installer file with its size, digest and signer, the pair's two
digests and the headless arguments. The extension must compare the
installer with it before every start.

`installers/guide/` is the one source of the installation and upgrade text.
`scripts/install_guide.py` writes it as `guide.md` in the VSIX, `GUIDE.txt` in
the Linux and macOS installers, the information page in Windows Setup, and
`README.txt` and `manual.html` in the ZIP. Validators refuse a VSIX or ZIP
whose text differs from that source.

On macOS, a fresh installation uses the same receipt-owned link step with or without prompts. The wrapper can create missing, private `~/.local` and `~/.local/bin` folders under the account's home. An update or repair can use a surviving link to the installed CLI. The completion text after install, update, replacement or repair uses a quoted absolute command, choosing the shorter link when verified. It describes how to use the short name in another shell and omits the PATH line when the name is occupied. The installer window can use the same `Try AIRK in Terminal` block from standard output after verifying the native result. The block supplies display text and copyable commands. The native result still determines the outcome. Removal cleans up the verified link and its receipt and leaves `~/.local` and `~/.local/bin` in place. The direct recovery command for an interrupted Unix update or repair still prints its short completion instructions.

## Review, approval and result

The extension and `airk service repair` drive the same installers as a person.
Setup owns the decision; the caller shows it and passes back what the user
approved. The Mac app runs the digest-verified script on its read-only image.
It displays the native review in full and passes the reviewed action and
placement choices back to the script. The app cannot acknowledge earlier
installation removal. A complete result must match the reviewed action, and
the window displays any differences in final locations. The window shows Setup's
complete outcome and human-readable warnings. After success, preparation-only
interruption guidance and verified internal diagnostics remain in Details. A
recovery command with absolute paths can be copied from a failed run. A healthy reuse shows a short
confirmation and keeps the native review in Details. Its Terminal guidance comes
directly from the review. [Actions and result file](../crates/airk-service/src/setup_role/CONTRACT.md#reuse-repair-and-the-installer-result-1100)

| Purpose | Windows, with `--silent` | Linux and macOS |
| --- | --- | --- |
| Review and change nothing | `/AIRKREVIEW=1` | `--review` |
| Approve one reviewed action | `/AIRKAPPROVE=<action>` | `--approve <action>` |
| Copy the native result to a file | `/AIRKRESULT=<absolute file>` | `--result <absolute file>` |

- Review and approval exclude each other. An approval that no longer matches
  what setup offers stops with `setup_action_changed` before placement.
- Without an approval, an unattended run over a healthy copy of the same
  release changes nothing and exits 0. `repair` can be approved for a healthy
  copy, and then the files are placed again.
- A damaged settings database offers the separate action `new-settings`.
  Confirm it in the wizard, answer the Terminal prompt, or use
  `/AIRKAPPROVE=new-settings` or `--approve new-settings` after reviewing it.
  Native Setup compares its private review with the folders and diagnosis at
  preparation. The Mac app always sends `--expect-settings-review-sha256` with
  the native `settings_review_sha256` from its separate review run, or `none`
  when Setup offered no reset. This binds the placement, installed record,
  saved folder names and diagnosis across the two runs. A changed offer
  requires a fresh review. Only damaged settings need the checkbox.
  Without approval an unattended run refuses to reset a damaged database.
  Missing settings follow the ordinary repair or update review. Terminal
  callers may omit the digest; they still need explicit approval for damage.
  Removing earlier installations still requires its own acknowledgement.
- The Unix wrappers' `--restore-settings` mode runs only native restoration
  under the installation lock and returns its exit status. It accepts no
  placement or result options. The Mac app uses it from Restore Folders and
  starts a new review only after it succeeds. Interactive Terminal Setup
  still checks restoration before review. Read-only and ordinary silent
  runs leave an interrupted, unadmitted operation for explicit restoration.
- The result goes to a new file. Setup refuses an occupied name, a link and, on
  Linux and macOS, a folder that belongs to another user or that others can
  change. It refuses before it starts anything.
- `complete` appears after the last required platform step, which includes the
  service start and, on Windows, the sealed uninstaller. If a later step fails,
  the result is `failed`.
- Exit 13 means that setup itself finished, but the requested result could not
  be written. The message says so. Do not run setup again for it.
- An interrupted setup that is resumed reports the action it continued:
  `install`, `upgrade` or `repair`.
- A review writes nothing that stays, except the requested result. It creates no
  default folder.
- A run that changed nothing removes its own private copies. A refused or
  interrupted run keeps them for recovery.
- In interactive setup, a healthy copy offers **Reuse** (the default) and
  **Repair**.

On Windows, Back and Install can retry the same review after Setup is refused. Setup checks that the saved request matches that review byte for byte and takes a fresh wrapper lease for the new attempt. Reviewing a different choice produces a new request. A request that already owns changes remains available for continuation.

Two installers started together use the native setup lock. The wrapper lease and
the lock share one wait of at most five seconds, on every platform and route. A
native step that starts after those five seconds takes its lock without waiting.
If the first has finished by then, the second reuses that healthy installation,
reports its recorded folders and exits 0. Otherwise it stops with
`installation_in_progress` and can be started again. An unfinished setup is
never reported as `reuse`.

`airk service repair` checks the recorded installation without changing it and
names the installer that repairs it. It places no file itself. With
`--installer` it starts that installer only after these checks:

| Platform | What identifies the installer |
| --- | --- |
| Windows | The pinned publisher, the product name `AIRK Service` and the exact installed version, all from the signed file |
| macOS | The disk image's Developer ID and notarization, then the same team and the exact version of the signed app in it |
| Linux | `--sha256` with the digest from `SHA256SUMS` on the release page. The file has no signature. Without the digest the command prints the review and stops with `installer_digest_required` |

`--sha256` is an additional check on Windows and macOS. No check uses the
network. The command copies the installer once into a new private folder,
verifies that copy, keeps it unchanged and starts it. On Linux and macOS only this
user and root may be able to change a name in the path of that folder; a sticky
folder such as `/tmp` is fine. On Linux the command checks the complete list of
archive entries before it extracts any of them. Exit 0 counts as success only
with a fresh result for this version and action. A result of another format,
version or state is not used at all. On Windows the answer is `started`, because
the installer replaces the running command. Windows also keeps the file of a
running program, so that installer cannot remove its own copy (about 500 MB). The
next `airk service repair` with `--installer` removes such copies when they are
its own and Windows permits it, which proves that they run no more.

## Portable packages

Extract the archive into a private writable folder that grants no access to
other user accounts. Windows admission refuses alternate streams, including
a download's `Zone.Identifier`. Unblock the ZIP and use `icacls` to remove
inherited access from the new destination before extracting. [Use the
portable ZIP](guide/installation.md#use-the-portable-zip)

Start Trim from that folder
with `.\rk.cmd open` on Windows or `./rk open` on Unix. The package launcher
selects its own verified native pair, the archive's private storage and the
explicit service entry. The archive records no managed registration and the
launcher makes no permanent PATH, shortcut, login or editor changes. Use the
same launcher with `doctor` to inspect the selected copy and `service stop`
to stop it before moving or retiring the folder. `skills list`, `skills show`
and `skills guide` read the catalog that the program carries. Approve source folders in the
native review after startup.

Verification uses the existing C7 metadata, outer payload inventory and
platform signature or integrity check. The package's `.airk-portable/`
directory holds private indexes, control state, cache and logs apart from
payload files. The service verifies the package independently of the launcher.
A verified running managed service produces stop guidance. Package startup
uses its own data and the I4 managed pointer supplies no portable storage.

On Unix, the sole AIRK runtime location outside the extraction is the existing
short `ak-<hash>` socket directory in `XDG_RUNTIME_DIR` or `/tmp`. It holds
the endpoint and its user-and-control-root identity receipt. The package
launcher retires that directory after `rk service stop` confirms shutdown.
All other portable runtime state stays under `.airk-portable/`.

### 1.9.x predecessor package contract

The following setup operation describes the predecessor packages. Trim
retires portable setup, repair and resume through that command. Every target
now uses a ZIP; the 1.9.x Linux package was a tar.gz.

The archive's
`runtime/` contains the canonical C7 files, including the service executable
with both embedded models. The 1.9.x manual covered the registration
transaction, replacement, removal and optional VS Code extension
installation. The portable manifest binds the archive files, including the
exact release VSIX. The I4 payload inventory binds that manifest and every
placed file. The release candidate manifest binds both receipts. The CLI
verifies the C7 images, signatures and payload inventory through native I4. The default
portable setup leaves PATH, login startup and certificate trust alone.

The C7 and I4 inventories cover the service and the model publishers’ notices.
Each package carries one copy of each model within the service executable.
On macOS the app signature covers that executable. Windows Authenticode covers
the service, client, uninstaller and installer.
The catalogs pin the embedded model inputs by length and SHA-256.

Trim portable startup has no alias probe, setup request or recovery receipt.
Run `.\rk.cmd open` on Windows or `./rk open` on Unix from the package root
and approve each source folder separately. A 1.9.x predecessor recovery can
use its retained original request only through the predecessor workflow.
Native NTFS admission refuses extra alternate streams. Wrappers do not
implicitly strip streams or unblock files.

All wrappers require both empty native location-problem and blocker lists before preparation/placement. A new installation starts the service once and does not register startup at sign-in. `--login-startup` on Linux, and on macOS with somebody present, registers it; on Windows and macOS `airk service settings --login on` does it later. A repair or an update keeps the choice of the installation it works on, whatever the wrapper asks. If the user had stopped AIRK, a repair or an update leaves it stopped, says so and succeeds. Optional native startup support is not inferred from a placed app bundle.

## Workbench installation boundary

Windows Setup returns `predecessor_uninstall_required` for a live Inno schema-1 installation in both wizard and silent modes. Uninstall the earlier AIRK through Windows Settings or its original uninstaller, then run Setup again.

After a verified schema-1 uninstall settles, Setup installs with new storage. It deletes none of the old index data, state, cache or logs. The review and the result name the folders that stay, and the user adds the source folders again. Neither the wizard nor silent setup asks for an acknowledgement; Setup accepts `/ACKNOWLEDGE-RESET=1` and it deletes nothing. The wrapper passes the reviewed record digest to `--retire-predecessor`, which archives the old uninstall record, and rechecks the uninstall registration before placement. New storage that would overlap an old folder is refused. Unknown, malformed or unsettled ownership records require the original uninstaller or support.

The original request and recovery path remain authoritative until removal settles.

Both Windows installer modes use the native plan to select upgrade, repair
or fresh install. A verified current-format Inno installation upgrades in
place when the candidate is newer. Running the same release repairs the
installation in place. Native setup refuses a downgrade, incompatible saved
state or placement at different locations. Inno checks that its uninstall
registration points to the reviewed program folder.

Upgrade and repair keep the existing program location, data, state, cache,
logs and user integration settings. Setup drains the service under the
replacement notice, verifies the placed pair, and retires matching
predecessor-only files and any resulting empty directories the new payload
does not use. It then starts the service again. Run
`/VERYSILENT` without `/ACKNOWLEDGE-RESET` for a headless upgrade that keeps the
indexes. The GUI shows the same plan on its review page. Repair places a missing native
image from the verified payload and can rebuild missing Inno uninstaller
files under a sealed handoff. Changed images or uninstaller files are refused
by filename.

Fresh setup can reuse the original program location after a settled
current-format Inno uninstall. Native setup clears a verified original
handoff and empty directories identified by the original verified inventory,
without reset consent. Foreign content or missing custody blocks reuse, and
both installer modes lead with the location or custody problem.
A settled purge removes the verified original data, cache and log folders
when empty. Linux and macOS also remove verified empty program directories
that the inventory names, that belong to the user and that forbid group and
other writes.
If the directories contain preserved files, the result names those files.
The result also names the state setup folder that retains the receipts and
program inventories used to verify the original installation and removal.
A settled uninstall still allows a new installation after the old folders
are removed. An existing replacement for an original folder blocks reuse.
An absent purge receipt can be accepted under the settled private owner when
the original state folder is absent or contains only the setup records. Before placement, Windows Setup rechecks the native plan under the wrapper
lease and retires the old Installed apps entry if its program path and both
uninstall commands point to the uninstaller named by the retained handoff, or
if the live HKCU entry is proven to be an orphaned AIRK entry (Decision 198:
`DisplayName = AIRK Service`, `Publisher = Ioka LLC`, zero subkeys, stock
`uninsNNN.exe` and `/SILENT` commands, and both the program folder and
uninstaller are provably missing on a connected, listable drive parent —
including empty openable drive roots — with no unsettled active setup,
including any saved unfinished install or removal). Immediately after that
pre-delete proof and before deleting `AppKey`, `PrepareToInstall` removes the
single dead `<orphan>\bin` entry from `HKCU\Environment\Path` (leaving
duplicate entries untouched) and retires any matching legacy `AIRK Admin.lnk`
shortcut, including when the new installation uses the same folder;
`AddOwnedUserPath` then adds the new entry by its normal route at
`ssPostInstall`. On Linux and macOS, fresh install claims an existing
`~/.local/bin/airk` symlink pointing to this installation's `airk` and
atomically replaces (after re-reading the link and staging in a fresh
`mktemp -d` directory so a failed `ln` or pre-existing sibling file is never
disturbed) a dangling `~/.local/bin/airk` symlink whose target is not itself a
symlink and is a provably missing AIRK client path on an accessible real
parent, requiring an active mount point (`stat(mount).dev != stat(parent).dev`)
for `/mnt/<vol>`, `/media/<user>/<vol>`, `/run/media/<user>/<vol>`, and
`/Volumes/<vol>`, while leaving and naming unmounted-volume or foreign links
and files. Setup recognizes unmounted volumes only under `/mnt`, `/media`,
`/run/media`, and `/Volumes`; if an earlier AIRK installation lives on an
unmounted volume mounted elsewhere, a fresh install may disable and delete its
sign-in unit and replace `~/.local/bin/airk` and its `rk` launcher while
leaving the volume's files untouched.
Native setup removes the matching EXE and DAT and reports the cleanup.
Unrecognized files and registrations still block reuse.

On a first Windows uninstall, the confirmation leads to **Keep my indexes
and settings (recommended)** and **Remove everything**. If the uninstaller
finds a verified saved removal, it names that saved choice and asks whether
to continue. Silent uninstall keeps local data by default. Pass
both `/PURGE=1` and `/ACKNOWLEDGE-RESET=1` to delete it. Either flag alone
refuses before native removal or changes to PATH or tracked program files.
The exact admitted recovery request carries its original deletion scope.
A CLI handoff completes native admission before it opens the verified EXE
and DAT for launch. The CLI keeps that pair pinned through process creation,
then releases the pins before the uninstaller starts executing. Resumes use
the same launch. A refused CLI admission reports recovery-copy cleanup after
the native child has exited. Before a fresh removal, setup checks open CLI sessions, the sign-in entry,
and the program folder for foreign entries. A Windows CLI alias, its usage
note and their ownership receipts are admitted only when their app paths,
current installation ID and exact content match. The preflight names the
unrecognized entries together without following links. After successful setup or
uninstall, Inno removes the old AIRK Admin Start menu shortcut when its
target, arguments and description match the original AIRK shortcut for
that program folder. Windows also checks its user PATH receipt before
native removal. A late PATH conflict is reported and
the receipt is preserved while program and Windows registration cleanup
continue.

Setup publishes a fresh install ID. Remove everything reports any unproved
index storage left within the old data folder. Setup can use the same verified
folder with an empty catalog. After a keep-data uninstall, Windows Setup
uses the kept data, state, cache and logs folders again. This holds for the
default folders and for the base folders of the removed installation. Native
setup makes the choice and validates the removal receipt, the formats and the
folder identities. The wrapper first sends only base folders that the user chose.
When it reviews the folders of its page, and at confirmation and Prepare, it sends
all four and names those that nobody chose in `--review-unchosen-bases`. It
then shows the kept folders on the location page and in the review.
Choose other base folders to start fresh and preserve the old folders.
Setup indexes a kept index with an older format again, which replaces the old
index files. The finish page says so only if AIRK accepted the jobs. Kept data of another
state contract, registry or catalog version stays in place, and Setup creates
new storage. The review and `installer-result.json` say which of these
applies, and silent Setup needs no extra option.
If both the original data and state folders are gone after a settled Keep
uninstall, Setup starts with new storage. Only the newest Keep that fits the
chosen base folders counts. If only one is gone, or if kept data is
damaged or cannot be verified, Setup changes nothing, names the reason and says
how to start with other folders.
[The complete rules](../crates/airk-service/src/setup_role/CONTRACT.md#which-kept-data-windows-setup-uses)
Native setup archives the settled removal under the install pointer's
`setup-history` directory, with the original paths. Setup refuses legacy portable registrations
and leaves the extracted program folder and saved data in place.
[Native setup contract](../crates/airk-service/src/setup_role/CONTRACT.md) · [Workbench install inventory](../docs/campaigns/workbench-v2/install-clean-break.md)

## Original-operation wrapper recovery

The current Windows wrapper checks its private active owner when rerun with
the same package and original folders. The native role reconstructs the
exact request before the wrapper resumes. A current uninstaller that can
access its verified service image makes the same check during removal.
The CLI keeps its verified removal runtime alongside the installation
authority and reuses the saved deletion choice. Explicit original-request
recovery remains available.

Standalone Linux and macOS wrappers accept `--resume <absolute saved request path>` with no location, acknowledgement or setup-option overrides. A legacy CLI removal may retain its request as `operation.json`. Unix CLI failure guidance names the saved request and the matching installer. When a newer signed Mac disk image finds an admitted removal from an older Mac installation, it gives a command to resume through that disk image, using the original deletion choice. Inno accepts `/AIRKOPERATION=<absolute original operation-request.json>` for installation or its original uninstaller for removal. Placement and other wrapper recovery require the exact original installer payload. Core remains the only I4 decoder. The native owner authenticates original custody, admitted time, roots, receipt and the exact saved inventory. For a newer Mac removal worker it also verifies the original executable and the newer worker's Developer ID. The native owner projects bounded UTF-8 scalar values through `--recovery-field`. Shells consume scalars as quoted data. Inno reads fixed native-written `recovery-<field>.txt` files after successful helper exit. No wrapper edits or reserializes the request, extends its TTL or grants authority from a PID.

If a newer Mac worker cannot continue an older removal because launchd reports
a legacy Service Management Submitted job, the wrapper prints the native refusal,
the steps to turn off the matching AIRK login item and the exact saved-request
command. The retry checks the same saved installation and the current job. The
current setup worker records a proven absent job for an installation that opted
out of login startup. A compatible placed bundle can perform its own
Service Management unregister under the verified removal after Prepared.

Native `placement-required` and `completion-required` are independent: unfinished placement resumes prepare/placement/completion; a durably placed and reverified candidate with unfinished native work skips replacement and resumes only completion; a successful native operation skips native replay and finishes only the owned PATH link or Windows PATH and EXE/DAT seal. An unfinished original trust request requiring consent refuses unattended recovery and directs the user to interactive recovery. Unix wrappers also resume original `airk` removal requests through `completion-required` and the same native removal owner; there is no separate OS tracked-file cleanup there.

Windows Setup and the uninstaller leave the recovery backup name available
while requesting same-package discovery. Native setup writes the exact admitted
request there when it finds a match. When there is no match, a fresh uninstaller
retains its own request before acquiring the wrapper lease and beginning removal.

Windows removal resumes the exact original uninstaller and matching DAT with
`/AIRKOPERATION=... /AIRKRECOVERYIMAGE=...`. With just `/AIRKOPERATION`, it uses
the verified installed service image. When launched without recovery
parameters and the installed service image is absent, the current uninstaller
scans direct recovery folders for its pinned image and inventory digests. It
rehashes the staged copy before executing native setup. Native recovery
verifies the original request, its private folders and inventory and the
installed image binding. It resumes the saved deletion choice. When Windows
Setup verifies the original uninstaller, request, retained image and
inventory, it offers the full PowerShell command for a prior wrapper whether
the installed image is present or absent. After pasting the command, wait for
the silent uninstaller to finish before running Setup again. A native-reconciled closed successful removal skips native replay but still performs owned PATH and Inno tracked-file/registry cleanup. Before Inno starts its tracked cleanup, it calls the retained native runtime
to remove the exact original payload, empty payload directories and handoff.
Inno 6.7.1 holds the DAT exclusively during this callback. Native cleanup
authenticates the launching uninstaller and verifies the full sealed DAT digest
through the matching open file in that process. Native cleanup also checks
delete access for the EXE and any messages file. Any native cleanup failure
aborts the outer uninstall before Inno can signal success. The original EXE
and DAT and any verified same-base `.msg` stay with Inno until its ordinary
tracked file and registration cleanup. A later setup can clear verified
settled EXE, DAT and same-base Inno messages residue. Setup verifies native
settlement again under the wrapper lease before removing the matching
Windows entry. For a registry-only remnant it requires the exact program
folder, stock uninstall commands, a missing uninstaller and no subkeys.

Partial failure retains the original request, full native recovery runtime,
uninstaller files and wrapper diagnostic. Once native removal may have started,
the error says it stopped partway. Starting the uninstaller again continues the
saved request. The error also prints the PowerShell command with its original
inputs. After successful native removal and program cleanup, the visible
leftovers notice uses the uninstall progress window. Silent removal writes the
summary to the uninstall log. Declining the
saved choice or cancelling a new choice discards the wrapper's new private
copy and leaves the original request intact. A native
`removal_not_started` refusal displays its guidance without offering a resume.

The Windows uninstaller also discards that copy when a new removal is refused
before it calls native removal, or when native removal answers
`removal_not_started`. It keeps the folder of a continued or discovered
removal, of a refusal whose saved request native setup copied into the folder,
and of every other end once native removal was called.

The uninstaller creates the folder, holds it open without delete sharing and
deletes it by the same identity. It keeps a list of what it made there: each
file and folder that it wrote, and the few fixed names that one native step may
write, when the name was free before that step. The list holds the identity of
each entry, and for a file also its SHA-256. Only a listed entry that still
matches is deleted, through an open handle, while the folder around it is held.
Windows deletes the data streams of a file or an empty folder with it, so the
deleting handle must show no stream but the unnamed one of a file. If Windows
does not answer that question, the entry stays. No name, pattern or folder
listing selects a file to delete. An unknown file or folder, a link, a changed
file, a replaced file or folder, an entry with another data stream, and an entry
that could not be recorded stay, and so does the folder.
The list exists only in memory, so an uninstaller that is ended deletes nothing.
Another program of the same user that replaces a new file between its creation
and its entry in the list is not detected.

A discarded folder has no `wrapper-outcome.txt`; the refusal is in the message
and in the uninstall log. The message names nothing in a discarded folder. If
the folder stays, one sentence after the refusal names it and tells the person
to check its contents. It never says that the folder can be deleted. The exit
code stays the same. A canceled removal shows no message, so it writes that
sentence to the uninstall log only.

The CLI admission path reports that refusal without claiming an unknown result.
The shell and disk image wrappers show the native removal diagnostic on
failure. Inno removes agent hooks only after native removal succeeds. Recovery
projection and file names alone grant no removal authority. If the first
recovery projection for a fresh uninstall refuses, the wrapper shows the
native reason without offering to resume the fresh request.


A native-owned producer lease spans preparation, file placement, native completion and outer wrapper cleanup. Unix wrappers use `--wrapper-lease-script <absolute current script>` to re-execute the verified wrapper with the exact original request, forwarding `--wrapper-silent` when needed. An inherited descriptor is accepted only through native exact-file/actual-lock proof (`wrapper-lease-held`), never an environment boolean; copying descendants retain it until their actual exit. Windows receives a native duplicated mutex handle for the protected current-user Global kernel object, not a caller PID or handwritten ACL. Inno acquires it with WaitForSingleObject(0), retains it through PATH/seal or tracked uninstaller cleanup and releases/closes it on deinitialization. Native validates the actual launching process ancestry/birth before transfer. Concurrent producers refuse rather than copying over each other; process death does not manufacture successful setup.

Unix original-operation recovery preserves the native UTF-8 scalar for all five roots byte-for-byte, including trailing LF. Shell capture appends a fixed suffix only after native success, removes exactly that suffix and assigns through an explicit five-name POSIX case; it performs no JSON parsing or eval. A native nonzero status, even after partial stdout, propagates before any root assignment. Empty transport values are preserved by capture and remain subject to the native path contract.

## Local candidate reuse of a tested runtime

The local Windows installer driver accepts either its existing explicit
`--force-build` path or `--runtime-dir` with `--admin-inventory`. The consume path
uses the canonical complete C7 runtime validator and exact current checkout,
platform/version, embedded model smoke and Rust-bound Admin closure. Missing metadata or
proof is refused; no metadata is synthesized and no Cargo/npm command runs.
The complete verified pair is copied into fresh owned signing input. Its original
images and metadata hashes are recorded in the local receipt's additive
`input_runtime` field. Original and copied inputs are revalidated after packaging.
The signed copies retain their original build profile and pass the same native
import/model/metadata sealing owner before the ordinary layout and two-pass
signed uninstaller/outer-installer path. Source, static/Admin and payload drift
continue refusing success. Local provenance never satisfies hosted publication
admission. Compiler identity and installed-product qualification retain their
separate requirements; reuse grants neither.

## Windows fixture launcher

`scripts/check-windows-installer-wrapper.py` confines its compiled installer
fixtures to disposable scenario roots. It starts setup and uninstall with
silent switches on a private desktop and attaches the suspended process to a
kill-on-close job before it can run. The job restricts USER handles, system
parameters, global atoms, desktop changes and ExitWindows. The upgrade fixture
consumes the ordinary admission file at native completion and finishes from the
retained request. The report fixtures let the verified cleanup copy write to
Inno’s private notice folder and exercise the actual leftovers window. After
uninstall, Inno has already destroyed its progress form, so the report uses the
desktop window to find a monitor.

## Windows compiler admission

Local and hosted packaging use the explicit compiler path produced by the
[data-only Inno Setup provisioner](../scripts/inno-setup/README.md). It pins the
signed 6.7.1 release asset, detached signature and exact extracted roster. The
Windows packager rechecks the Authenticode signer, the 118 application files
and the 17 detached component signatures at prepare, build and record.
The `airk-standalone-installer/1` receipt's Windows `compiler` evidence is
`airk-inno-compiler/1` for source version 1.8.213 and later. The installer
version comes from the verified native pair. The compiler evidence binds the asset,
asset signature, ISCC and roster digests and the Authenticode thumbprint. The
raw PE version resources are diagnostic strings. Historical versions retain
the earlier receipt interpretation.

## Current macOS I4 journey driver

`scripts/check-current-macos-install.py` consumes independently approved genuine
source/signed matched pairs and notarized DMGs through the existing artifact
owners. It exercises the actual current silent wrapper, native I4 discovery and
setup receipts, original-operation reconciliation, service image/user/lifecycle
observations and keep-data removal. Admission refuses occupied or unknown
account state and unexpected predecessors; it supplies no reset acknowledgement,
login consent or alternate identity. The process census matches executable
basenames after parsing PID/UID/path and scopes blockers to the effective UID,
matching native Mac `PROC_UID_ONLY`; other-user rows are preserved observations,
not cleanup authority. Kernel events and reads check the same original deadline
before and after observation. Only `ESRCH` during exit observation may be resolved
by one same-PID absence read inside that deadline; other errors remain unknown.
An interrupted or refused operation retains requests, mounts and diagnostics;
there is no automatic cleanup/replay and no receipt-only inference of process
exit. A genuine older complete input set is required for an upgrade claim.
Successful original-operation wrapper reconciliation is separately labeled and
does not establish interrupted-recovery acceptance. Mock/pure driver tests do
not qualify a Mac artifact, installed service, model or platform outcome.


## Research attribution legal closure

From source version 1.8.207, the maintained license-notices producer also stages
its pinned research attribution and verbatim publisher rights texts (including
the original TechQA CDLA-Permissive-1.0 license PDF), plus the
unchanged historical QASPER/36-paper/Requests training companions. Native C7
packaging requires their exact bytes under `notices/research/` and
`notices/models/`; a resealed outer inventory cannot authorize missing or changed
legal text. Historical version fixtures retain their original legal roster.

Windows staging copies that verified notice tree into
`notices/`, includes every file in the existing payload inventory,
and the Inno recursive notice rule places the same bytes. No raw datasets,
training examples or private fixtures enter the notice bundle. Research credits
are not public-model/training admission, endorsement or model qualification.
This is legal attribution; filesystem owners/ACLs are unchanged. Changed legal
payloads require fresh artifact packaging/qualification before delivery.


## Optional CLI shortcuts (from 1.9.0)

The canonical CLI remains airk; shortcuts are shell launchers, never a third
native executable or a renamed/hard-linked CLI image. Installed aliases are
optional native-owned files outside the static two-image payload. The installer
offers another safe alias or no alias when PATH already resolves a foreign
command; airk remains available. Native setup owns alias validation, conflict
checks, exact target/byte receipts and conservative removal, as defined by its
setup-role contract. Setup does not edit shell profiles for these shortcuts.

Portable archives contain a package-local rk.cmd (Windows) or executable rk
(macOS/Linux), forwarding arguments and exit status to the canonical relative
runtime path. Invoke these as .\rk.cmd or ./rk; they do not install an alias or
change PATH. Their exact reviewed bytes and modes belong to the outer portable
manifest, not the unchanged canonical runtime inventory. Verification rejects a
changed launcher even if outer digest inventories were resealed. Versions before
1.9.0 retain their original roster. Windows batch forwarding follows cmd.exe
quoting rules; it is not a shell-independent native executable entry point.

Windows interactive setup offers a shortcut name (default rk) or an empty choice
for no alias. The native installation probe checks PATH and destination ownership;
a collision offers the first available numbered name for review. Silent setup
skips the interactive probe and selects the alias during native Prepare.
It uses automatic rk, rk1, rk2 selection unless /CLIALIAS=name or /NOCLIALIAS=1
is supplied; /AUTOCLIALIAS=1 selects that default explicitly. These choices are
mutually exclusive. Explicit conflicting names fail without replacing foreign
commands. The native airkctl-aliases.txt note records the chosen name. Inno passes
the original PATH and choice only during initial prepare; recovery forbids option
overrides and uses the native operation-bound intent. No alias enters Inno's
tracked uninstall list: the native receipt owner creates and removes it.

The bare `/SKIPPATHALIASCHECK` parameter applies to new Windows setup
operations in both interactive and silent mode. Inno binds the explicit
choice as `options.skip_path_alias_check: true` and sends the canonical
operation to the existing signed native setup role. The switch skips alias
selection and preserves any existing shortcut in place. Named selection,
automatic selection, and `/NOCLIALIAS=1` are separate choices and conflict
with the switch. `/AIRKOPERATION` recovery reuses the original option. The
standard plan, acknowledgement, wrapper lease, native transaction, and
receipt checks still apply.

Windows installer and copy-only completion retire the exact obsolete VS Code
AIRK wrapper and its user PATH entries. Copy-only setup adds no directory.
[Shim ownership checks](../crates/airk-service/src/setup_role/CONTRACT.md#obsolete-vs-code-command-on-windows)

## Missing uninstall registration during in-place repair or upgrade (1.10.3)

On Windows, `PlacementRegistrationAllowed` in `installers/windows/airk-service.iss`
allows an in-place `repair` or `upgrade` (`PlacementKind <> 'install'`) to
proceed when HKCU `AppKey` is missing so Inno recreates the uninstall entry,
while still refusing an existing `AppKey` whose `Inno Setup: App Path` points
to a different program folder.
