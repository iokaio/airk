# `airk-ipc` contract (I1 transport)

**Owner:** the `airk-ipc` crate (split plan Phase 2, U27). **Introduced:**
group G1 as the `airk-cli` module `ipc` and extracted as a crate in group G6,
11 November 2026 ([split plan](../../docs/split/split-plan.md) §10.1–§10.2;
[dependency inventory](../../docs/split/inventory/dependencies.md) A4).

## Browser HTTP secret under Workbench decision 25

`http_access` owns `<control>/http-1/access-token.json` (`airk.http-access-token/1`).
Its closed JSON contains `schema`, `installation`, `user`, `namespace`,
`generation` and a 64-character lowercase hexadecimal `token` generated from
32 OS CSPRNG bytes. The limit is 1,024 bytes. Bind the record to the verified
endpoint installation, user and namespace. Open its parent and leaf without
following redirection and validate the actual file owner, permissions and link
count before reading. Windows requires a protected DACL with one non-inherited
allow entry for the current user. Unix requires mode `0600` in a `0700` directory.
First start publishes without clobber. Explicit rotation serializes replacements
and increments the record generation. Typed file refusals contain no secret.

The optional member `browser_sessions` counts the saved sign-outs of the
browsers. It is an unsigned integer, and only an absent member is 0. A member
that cannot be read refuses the whole file, as any other damaged member does.
So does the highest number, because no sign-out could follow it.
`end_browser_sessions` raises it under the lock that rotation takes, and
replaces the file whole with the same owner and access. A rotation keeps the
number and never lowers it. No client, log, diagnostic report or error shows
it. A writer that meets another writer waits for the lock within its limit.

`tcp_peer::verify` makes one ownership check on a held IPv4 loopback
connection. The socket under observation is the peer end. Windows compares
the token SID and repeats the owning PID lookup while holding the same live
process handle. Linux requires one matching row in each bounded read of
`/proc/net/tcp`, with the effective UID and the same nonzero inode. macOS
rechecks the same owning user, process, descriptor, endpoints, socket identity
and generation even when several descriptors name the socket. A failed
recheck cannot substitute another observation.

The gateway uses one attempt per accepted connection. Only the Admin opener
and the built-in MCP test use `verify_listener`. Connect can precede accept,
so they may wait for evidence on the held stream in 10 ms intervals within
their original deadline. A foreign account stops the wait immediately.
Cancellation stops the MCP test. Both openers require a successful check
before the first request byte on each connection.

## Extracted startup and shortcut observations

The portable client and service both verify the native package using the
existing C7 metadata, inventory and platform signature or integrity policy.
They derive control and storage from the directory of their exact extracted
images. The managed conflict probe reads only verified installation metadata
and the existing native control endpoint. Observation-only endpoint resolution
does not create a Unix socket directory or its identity receipt. A missing
socket directory or receipt means the service is unavailable.

The shared shortcut reader opens the existing private launcher and note
ownership files through protected parents. It checks the installation ID,
selected alias, canonical client path, exact expected launcher path and
current launcher digest. Setup uses the same encoding and remains the only
writer of the shortcut receipts. These observations add no record fields.
On Unix, setup and observation use the same held-handle launcher check:
an effective-user-owned regular file with one link and exact mode 0700.
Shortcut receipts and the note still use the 0600 private-metadata policy.
The note hash covers text that names the client path. `note_body` spells that
path with native separators, because the install record names executables with
`/` and setup does not. A present note file must match the receipt's text. A
missing note file is accepted, as setup accepts it.

## Purpose

The same-user local transport between `airk` and its clients:

- `endpoint`: owner-only control roots and endpoints (Windows named pipes,
  Unix sockets), peer identity checks before any message is read, bounded
  message reads and writes, and `require_owner_private` for a file this user
  wrote. On Windows, the owner must match the token user or default owner SID,
  and allowed ACL entries have their own principal checks. `require_owner_private`
  and the VS Code bootstrap's `windowsOwnerPrivate` accept Administrators-owned
  install files only when Administrators is the verifying token's default owner.
  If an elevated installer leaves an install file owned by Administrators,
  non-elevated VS Code verification reports `installation_not_owner_private`
  when its token names the individual account as its default owner. On Unix
  the file must be regular, single-link and owned by the effective user without
  group or other bits (U84). On Windows, `require_not_writable_by_others` accepts that
  token ownership or a trusted SYSTEM or Administrators owner for a location's
  parent folder. That parent check admits these two trusted owners regardless
  of the token's default owner. The `foreign_write_grant` rule rejects
  write-type entries for other accounts (U96). Platform code lives in
  `endpoint/windows.rs` and `endpoint/unix.rs`, selected by `cfg`.
- `private_record` (split U90): owner-private bounded record files under an
  owner-only root, `read_private`/`write_private` (atomic replace or
  no-clobber), `private_file`, the regular-unlinked-file check
  `require_regular_unlinked`, and an exclusive owner-private lock file
  (`lock`). Moved from `airk-cli` `http_endpoint` by
  `scripts/dev/split_u90b_cert_trust.py` so `airk`'s offline trust
  (U75) read and wrote the HTTPS records with the service's checks; the
  error messages and on-disk bytes are unchanged. (Local trust plan C removed
  that offline trust and loopback TLS; the records serve the plain-HTTP
  endpoint and the legacy trust retirer.)
- `endpoint::require_private_directory_handle`,
  `require_private_metadata_handle` and `require_protected_parent_handle`
  check the exact already-open object, without resolving a named path.
  Unix uses effective UID and fstat mode (0700 directories, 0600 single-link
  metadata); protected parents permit root/user ownership and reject foreign
  write bits, with the existing root-owned sticky-directory exception.
  Windows queries owner/DACL through `GetSecurityInfo` on READ_CONTROL
  handles. A private object's owner must match `TokenUser` or `TokenOwner`
  from the same process token. This also applies to the immediate test fixture
  parent, which still refuses SYSTEM. The allowed ACL principals for ordinary
  private objects are the token user, SYSTEM and Administrators.
  The browser secret still requires its protected single-user DACL.
  Protected parents use the
  existing `foreign_write_grant` rule and trusted-owner set. Unknown/null ACLs,
  unsupported ACEs, wrong object types, reparse objects and aliased metadata
  refuse. These functions neither open/traverse nor pin a path, change ACLs,
  establish native identity or prove publication/durability; the caller owns
  those boundaries. They add no record format or archive writer.
- `endpoint::process_handle_user` (Windows) reads the user SID of a retained
  process handle. The caller owns peer and process-lifetime verification.
  The SID read uses that exact handle and requires no PID lookup.
- `frame`: the 4-byte big-endian length-prefixed JSON codec shared by the
  control, query and session protocols.
- `control`: one framed I1 control request per connection with bounded
  deadlines, the `registry_busy` retry window and the Health identity check.
  Health can include the Core `previous_exit` diagnostic for the current
  owner's previous service instance after startup. It carries the same
  observation as the owner-wide log entry.
  EOF before the control response carries `UnexpectedEof` so callers can
  distinguish a disconnected service from an invalid response or identity.
  The request is written and the response read under the method's own
  frame budgets (`ControlMethod::request_frame_budget` and
  `response_frame_budget`, contracts §2.8; 64 KiB unless the method declares
  more). `read_message_sized` returns the payload length so the service can
  hold a decoded request to its method's budget. The service's baseline-gate policy stays in
  `airk-cli` (group G2).

Ordinary native Health has a 30-second response budget. The start client's
read-only Health probes, including preflight, have a 60-second response
budget. When a caller supplies an earlier monotonic deadline, connect, write
and read stay within it and Health also keeps its per-response limit. A
native frame read timeout is distinct from a connect or write timeout, a
disconnection, a decode failure and an incompatible identity.

The native I1 response budget for registry observations is eight seconds,
including the six-second registry reply budget and time for dispatch and
delivery. A typed `registry_busy` response includes the minimum retry delay.
The optional control retry loop honors that delay and the original deadline.
A legacy `registry_busy` failure keeps its existing retry schedule.

The response budget for `CatalogIndexSetupMeasure` and
`CatalogPolicyMeasure` is 35 seconds, because the
service measures a folder for up to 25 seconds and waits up to 27.

The retired Workbench scoring method is an unknown variant at I1 request
decoding. It is refused before dispatch. [Decision 177](../../docs/campaigns/workbench-v2/decisions.md#decision-177--remove-gte-scoring-local-inference-and-vector-search-in-trim)

## Personal skills

The session and approval are rechecked under the account lock before any
records are prepared or files staged. A refusal during this check means that
the operation made no writes. The session is checked again after staging and
at the visible write boundaries. After writes may have begun, an apply error
carries a distinct internal outcome. The browser checks current inventory to
recover that outcome.

`personal_skills` is the only code that writes the skills of this release into
a client's personal folder. It installs, updates and removes. The request and
result types are in `airk_core::personal_skills`, and the skill files come from
`airk_core::skill_catalog`. `airk skills` calls it in the user's own process.
The service calls it for a signed-in Admin session. Neither the native control
methods nor MCP, the HTTP API, `airk batch` or `airk mcp call` reach it.
Installing or updating AIRK, connecting a client and removing AIRK never call
it.

**Guarantee.** The operation never deletes, overwrites or hides something that a
person wrote, whatever stops it or runs beside it. It never says that a change
happened when it did not, or the reverse. It protects against accidents,
interruption and a second AIRK or client. It does not defeat a hostile program
that runs as the same account.

**Folders.** `Profile` holds the account's profile folder, as the operating
system names it, and the values of `CLAUDE_CONFIG_DIR`, `COPILOT_HOME` and
`CODEX_HOME`. It is the only owner of the client folders. A request names a
client and says whether to use `~/.agents/skills`; it cannot carry a path.
`HOME` and `USERPROFILE` do not decide.

`locate` is the only way from such a path to a directory, for the chosen folder
and for the other folders that a client reads. The path must be absolute, on a
local drive, without `..` and without a name that Windows reserves or shortens.
No component may have the form of a staging name, `.airk-skills-` and 32
hexadecimal digits, as submitted or as the file system spells it. So no variable
can lead an operation into a staging folder.
`locate` opens it from the top down and refuses a link, a junction or another
redirection before it looks at anything behind it. That includes the profile
folder: AIRK does not manage skills in a profile that stands behind a link. The
result has the spelling that the file system itself uses, so two spellings of
one folder have the same records. AIRK does not look into another folder of the
client that `locate` refuses or that another account can change. The answer
names it in `not_checked` and has no row from it.

Below the folder AIRK does not enter another mounted file system. On Unix it
compares device numbers. A mounted skill is `linked`, and a mounted folder in a
skill counts as a changed file. A bind mount on the same device and one mounted
file are not seen. Only an administrator makes them, and the system refuses to
remove them.

**Access.** `require_unshared_handle` must accept the folder, or its nearest
existing ancestor, and every ancestor up to the profile folder. For a folder
outside the profile it covers the folder and the directory that holds it. It
must also accept each skill folder and file that AIRK reads. The owner is this
account or the system, and no other account may write. On Linux a group may
write only if it is the account's own primary group, has the account's name,
has no other member, and the object has no POSIX access ACL: Ubuntu and Debian
create folders like that. The members are the listed ones and each account in
the system's account list that has the group as its primary group. Accounts of a
network directory that the system does not list are not seen. macOS also refuses
an ACL that grants write access. An unsafe folder refuses every operation with
`skill_folder_unsafe` and its name. An unsafe skill is `unsupported` with
`writable_by_others`.

**States.** Each skill is `missing`, `current`, `older`, `modified`,
`conflicting` or `unsupported`. A copy is *managed* when a receipt names this
exact folder object and every file still has the recorded size and digest. Only
a managed copy can be updated or removed. The receipt is judged first: a copy
that someone edited is `modified` even if it now equals the release, and a copy
of a later release is `newer_release` even if its files are the same. Equal
bytes without a receipt are `current` and not managed, and AIRK does not adopt
them. A restored backup is a new object. Unix can give a new folder the inode
number of a deleted one, so there a restored folder with exactly the recorded
files can still count as managed. Whatever AIRK moves or deletes has the recorded
bytes. Links, files with a second hard link, data streams on a file or a folder,
extra files and empty extra folders all count as changes. Extended attributes on
Unix and macOS do not, because the system sets them itself.

**Approval.** `preview` writes and stores nothing. Its identity is `skl_`, 16
hexadecimal digits of the expiry time and a digest over the whole review as the
user sees it, the account, the state folder, the request, the nearest existing
directory object, the object and bytes of every selected skill, its receipt, the
package files and the staging folders that are left behind. It lasts one hour.
`apply` computes all of it before it takes the lock, under the lock, and once
more after the preparation, with the expiry, before the first visible change. A
removal also needs the client's name. If nothing is left to change, `apply`
succeeds without a write, also with an old identity: that answers a repeat after
a lost reply. The identity is not a
credential. The caller of `apply` decides who may write, and `apply` asks it
again directly before the creation of each missing folder on the way to the
personal folder and before the first rename of each skill. Each repeat of such a
rename asks again. After the first rename the skill is finished, and the rest is
`pending`. If the session ends before the first rename, the refusal names an
empty folder that AIRK had already created.

**One writer.** An account has one lock for all skill folders, across all
installations, because the lock belongs to the profile folder as an object. On
Windows it is the mutex `Global\airk-personal-skills-<object>`, which only this
account can open. On Unix it is an advisory lock on the opened profile folder.
Neither creates a file. A second writer waits two seconds and then gets
`skill_folder_busy`. A reader only asks whether the lock is held, and the
inventory says so in `running`.

**Sequence.** One run does all of it while it holds the lock.

1. Take the lock and compare the review.
2. Write the exact path of a new staging folder `.airk-skills-<random>` to
   `_left.json`, and then create the folder. It stands beside the personal
   folder, or in the nearest existing ancestor if the directory for it is
   missing. Nothing is visible to a client. If the name is taken, AIRK takes the
   path out of the list again, because the folder there is not its own. After any
   other fault the path stays.
3. Write every new package there as `<skill>.new` and read it back.
4. Compare the whole review again.
5. For each skill: compare it with the approved state, write the receipt, create
   the personal folder if it is missing, move the old copy to `<skill>.old`,
   compare what was moved, compare the new copy, move it to its name, and
   compare the object and all files that are there now. Each move is one rename
   that never replaces an entry. The operation does not exchange two folders in
   one step, so the name is absent for a moment during an update.
6. The first failure stops the operation, and the rest is `pending`. If the
   moved object is not the approved copy, or the new copy did not get its name,
   AIRK moves back the object that it just moved aside, if the name is free. An
   object whose identity cannot be read, for example a link, stays in the staging
   folder. If something else than the new copy stands at the name after the move,
   AIRK leaves it, and the old copy stays in the staging folder.
7. Correct the receipts, clear the staging folder and take its path out of
   `_left.json` after the folder is gone.

An outcome needs two things: AIRK's own completed move, and its result on the
disk after the last step. A folder that somebody else removed is `failed` with
`skill_changed`, not `removed`. A rename that succeeded and whose directory could
not be flushed is a change. The result reports it with `skill_not_durable`, and
the operation stops. `checks.files` is not `verified` beside such an error or
beside an entry in `left_behind`. A folder that AIRK created for the skills
stays, also when it is empty.

**What may be deleted.** There is no recursive deletion. AIRK deletes one file
or empty folder at a time, below a held directory, and only what this run made or
moved itself, after it compared the whole copy again:

- a new copy that was not used, if it is the same object with the same files. It
  stays when the old copy of the skill has to stay.
- an old copy, if this run moved it there, it is the approved object with the
  approved files, and its replacement or removal is done, is on the disk and has
  no error. For a replacement AIRK compares the published folder object and all
  bytes in it with the receipt directly before. A file there that a program
  replaced by one with the same bytes counts as the same.

Everything else stays in the staging folder, and the folder stays on the list.

Windows compares identity, streams and bytes of a file on the handle that
deletes, with other writers excluded, before the deletion is pending. It checks
the identity and the streams of a folder on the handle that deletes it. Two gaps
of one instant are accepted, both inside AIRK's own private staging folder. On
Windows, a data stream that a program adds between that check and the deletion
is lost with its file or folder. Unix has no such handle: AIRK reads the file and
its identity again directly before it unlinks the name below the held directory,
and a program that exchanges the file in between loses the new file. For an
empty folder AIRK compares the identity, then lists the entries, and then removes
the name. The system refuses a folder with entries, so a program that exchanges
the folder in between can lose only another empty folder.

**After a stop** nothing continues the operation. No later run and no reader
moves, changes or deletes anything in a staging folder of an earlier run. What
stands there is AIRK's own unchanged copies, except for something that a program
put at a checked name in the instant before a move, or into the staging folder.
So `left_behind` names the folder in every inventory, review and result until
nothing stands there. The clients of this operation show it with this text: "It
can hold copies of skills that AIRK moved there. Look into it before you delete
it."

The state of a skill comes from the disk alone. A skill that was moved aside is
`missing`, and `install` offers it again. `update` offers it as well while its
receipt still names the copy that was being replaced. That entry leaves the
receipt when an update or install ends with a copy at the name. A repeated
`remove` offers the skills that are still there.

**Records.** They are in the private state folder below
`personal-skills/<SHA-256 of the folder's path>/`. The path keeps the case that
the file system reports.

| File | Schema | Contents |
|---|---|---|
| `<skill>.json` | `airk.skill-receipt/1` | Folder path, name, and the installed copy: release, directory object, and path, size and SHA-256 of each file. During an update also the copy that it replaces |
| `_left.json` | `airk.skill-leftovers/1` | Folder path and the paths of the staging folders that may still stand |

A receipt that cannot be read or does not fit its folder and name proves
nothing, so its copy stays, and a comparison does not show a name that only such
a receipt has. Each path in `_left.json` must have a staging name directly below
a directory that leads to this personal folder. Otherwise the list is damaged:
every operation on the folder is refused with `skill_receipt_unreadable`, and
none of its paths is opened. The list does not say which of these directories it
was. Nothing acts on its paths, so an edited list can at worst name another
staging folder of AIRK. No record holds skill text. The older
`agent-skill-receipts-v1` records are not read
([Decision 180](../../docs/campaigns/workbench-v2/decisions.md#decision-180--no-backward-compatibility-remove-unused-code-even-if-indexes-must-be-rebuilt)).

**Tests.** `Profile::of_account` fails in a build with `test` or the feature
`test-support`. Such a build takes a private profile folder as an argument, and
it panics if a client folder would be outside it. When an isolated I4 fixture
root is selected, `Profile::of_account` gives `<root>/profile` instead, so a
private service and its console see the same folder. It reads no variable then.

## Interface

`airk-cli` re-exports the crate as `ipc` and keeps the old paths
`airk_cli::local_ipc` and `airk_cli::service_ipc`, so its callers and tests
are unchanged. Items `airk-cli` calls are `pub`; everything else keeps its
narrower visibility.

## Invariants

- Transport only, except for `personal_skills`, which `airk` and the service
  share: depends on `airk-core` and `airk-process` alone (edge gate in
  `scripts/dev/boundary-exceptions.json`); no registry, store, kernel or MCP
  dependency. The endpoint helpers take paths, not service leases (group G1b).
- Two legacy pieces remain until their only callers retire with the process
  roles (step H10): Windows named-job security (`endpoint/windows/job.rs`, used
  by the paired embedding pool) and the `q-`/`e-` predecessor child-endpoint
  cleanup in `endpoint.rs`. Delete them with those callers.
- Authentication (owner and peer checks) happens before deserializing a
  message.
- `cargo test -p airk-ipc` builds and runs without the service stack.

## Shared I4 filesystem reader

`install_reader::read_metadata` returns only the canonical Core
`InstallationImage` after the same bounded owner-private metadata checks. It
does not construct `Verified`, check executable hashes/signatures, authorize
startup or adopt nonempty roots. Explicit signed repair can inspect damaged
installed images without weakening ordinary `read`, which still performs both
actual image checks and C10. Native admission rechecks exact metadata/root
custody before any effect; candidate execution requires its independent full
payload and signature proof.

`install_reader` owns the bounded pointer/record/executable filesystem reader
formerly in `airkctl::install`. It depends only on Core contracts, the
existing endpoint privacy check and the no-follow folder handles in
`airk_process::directory`. Platform user-folder discovery and signature
policy remain injected by callers; this module starts no process and opens no
registry/catalog state. Only `Recorded::health` contacts the service. `Verified`, `Discovery`, `read` and `owned_bytes` are
shared by the CLI and native installed-service entry point. `read_owned` makes the
same checks as `owned_bytes` and opens the file once. Its refusal has the same
text and also keeps the system's error when the file is there and could not be read.

`read_recorded` returns a `Recorded` installation for a command that only asks
the running service. It makes every pointer and record check that `read` makes,
and confirms that both executables are regular files of the recorded size. It
reads neither file's content and checks no signature.

Both readers resolve the parent of the program folder once, so a link above the
program folder is accepted: a home or profile folder can be a symbolic link or a
junction. From there they open the program folder, each folder inside it and the
executable one at a time, without following a link. They refuse a symbolic link
or a Windows reparse point at any of these, and a second name for the file. The
size comes from that open file. `read` hashes the same file. The returned paths
keep the recorded spelling.

The readers of the setup records (`active_owner`,
`active_owner_for_setup_review`, `matching_keep`, `start_refusal`,
`setup_inventory` and `completed_inventory`) open the record folders with
`OpenedDirectory::open`. It accepts a link above such a folder only when it is a
Linux host link, which only the system administrator can make or change
(`airk-process::directory`). A home folder behind `/home -> var/home` reads as
its direct spelling does.

`read` keeps both executables open until the signature callback has returned.
The callback receives their paths and opens them again. On Windows the files are
open with read sharing only. While they are open, another program can read them
but cannot write, rename, delete or replace them. A link above the program folder
can still be changed to another folder, and the callback then follows it. On Unix
an open file does not stop a replacement at its path.

`Recorded` and `Verified` are separate types, and no conversion leads from
`Recorded` to `Verified`. The other direction exists, because the full check
implies the recorded one. `Recorded` keeps its control folder private to this
crate. The only request it can send is `Health`. `bind` compares the answer's
version and executable digest with the record and returns a `BoundService`, or
nothing. The `BoundService` names the control folder and the service instance,
so the caller can fence every later request. A caller that starts, stops or
changes the service needs `Verified`. A caller that just started the service
compares the answer through `bind` too. `control_for_fixture` and the conversion
from `Discovery` exist only for tests.

The service reports its own digest, so `bind` is a consistency check beside the
endpoint's user check. It is not proof against another program running as the
same user. An ordinary read no longer notices that a file on disk was changed to
other content of the same size while the service runs. The next start, doctor,
status or setup still refuses it.

The `install_reader` extraction preserves decision/function bodies, error text, signature
callback ordering, canonical I4 decoder use and complete result fields. The
existing `airkctl::install::tests` identities/assertions remain unchanged and
exercise this owner through reexports. No recovery exception is added to the
ordinary I4 reader, no stored format changes, and no test fixture is rewritten.

```console
cargo nextest run --profile ci -p airkctl --no-default-features --lib --locked --timings -E 'test(install::tests::)'
```

The filtered run must report nonzero selected tests. This structural step
precedes the manual-start resolver correction and retains its limitations;
platform ownership and artifact execution require their native checks.

## T0

```console
cargo test -p airk-ipc
```


Cleanup of a retained CLI removal copy carries pending relative paths.
It opens only the current bounded ancestor chain, so a wide notice tree
does not exhaust the user's open-file limit.

Rooted `private_record::{read_private_at,write_private_at}` use the caller's
OpenedDirectory. Policy is checked on the exact held directory and opened file;
creation is exclusive and owner-private. Bytes are bounded, synced, then
published within the original parent object and the directory is synced.
Windows retains ancestor name pins; Unix uses original dirfds. The API does
not itself authorize replacement of an existing logical record. Setup's
ActiveSetup fence owns that decision. `endpoint::create_root_at` initializes
an owner-private child through the same rooted foundation.

The external `endpoint::create_private_file_at` adapter initializes one exclusive
owner-private file through the pinned Process parent (Unix mode0600, Windows
explicit protected current-user DACL). R10 streams verified payload copies
through this handle; metadata writers retain their final strict policy check.


`install_reader::completed_inventory` is a read-only completed-private-setup
proof adapter. It recognizes the Core login-only placement completion from
decision 150. No other partial owner provides an inventory proof. It accepts an exact Core I4 image, reads bounded canonical
settled Active/history and the matching successful original receipt, compares
the authority's native identity and exact candidate pair, then returns only
the original raw inventory digest. Fixed settled owner and archived history
are equivalent evidence; an unsettled owner alone grants none. This grants no
current-image/C10, mutation, process or cleanup authority. R10 requires this
proof and exact raw digest before copying full runtime inventory. Missing proof
preserves legacy artifacts and reports original/manual removal guidance.

For Keep adoption, `install_reader::matching_keep` orders matching active
and archived settlements by admission time. It compares the data, state,
cache and logs paths case-insensitively on Windows. It returns a Keep removal
only when it is the latest matching settlement and refuses a tie that could
affect adoption. The reader checks the archive filename and installation
authority. The setup role uses the pinned history directory and rechecks the
record bytes at admission. It verifies removal completion and live roots
before adopting them.

Setup and the CLI uninstaller use the same retired portable-registration
refusal. An old registered portable record or unfinished portable removal
does not authorize any effects. The refusal identifies the exact authority
file to place in a private backup. The disposable Windows debug I4 fixture
retains its independent ownership and image admission checks.

## Original owner index status allowance

The owner-only `IndexStatus` request carries the project binding and the
required Core `ReadAttemptBudget`. A validated budget uses its same-host
absolute expiry and sender ceiling across the connect/encode/write/read
exchange. Validate before endpoint or backend work, then again before write
and dispatch. Convert native and Tokio clock samples conservatively. The
existing shorter caps and request/reply frame bounds apply. An unknown
response, a timeout or a closed-reader refusal never creates a fallback
request. Service, frontend and private worker status use the original
parent context and existing accepted-work settlement guards.

## Missing exclusions

The authenticated owner pipe accepts `CatalogMissingExclusions` with an
index ID, catalog namespace and expected revision. Its response gives the
policy digest checked and, when there is a confirmed miss, the optional
report. The usual response frame bound applies. This is a separate lookup
from `IndexStatus` and `CatalogPolicyStatus`. The first owner membership
page for a single group can carry the optional report within its existing
page and frame bounds. See the [service contract](../airk-service/src/service_runtime/CONTRACT.md#missing-exclusions).

Three optional fields of Decision 210 are absent when there is nothing to say, so
their absence keeps the earlier bytes: `renamed` in `CatalogMissingExclusions`,
`folder_tracking` beside `draft` in `CatalogSourceMutationDraft`, and
`untracked_folders` beside `draft` in `CatalogSourceMutationDraft` and
`CatalogIndexSetupDraft`. `folder_tracking` is `tracked`, `not_there` or
`no_creation_time`, only for the exclusion of one folder. `untracked_folders` names
the excluded folders whose look gave `no_creation_time`, in the order of the draft.
A mutation has it only when it excludes more than one folder, and then as catalog
locations. A setup has it for any number, as source path and path, because its
index has no source folder IDs yet. It has at most as many entries as the draft has
exclusions (128 and 64). None of them is part of the draft, the preview or a
digest. The reply types refuse
unknown fields, so a client of an earlier version cannot read a reply that has one
of them. Service and clients of one installation always have the same version.

## Final-plan D04 endpoint presentation

`ControlResponse::AgentEndpoint` adds `manual`, the three Core-rendered
project-relative agent entries for its exact checked endpoint URL. This inert
setup projection grants no write or read scope authority and is outside the
persisted `EndpointDescriptor` and its digest. The descriptor's wire bytes,
strict decode, schema and source identity remain unchanged. Local control and
Admin preserve the complete vector; I2 flattens only the descriptor as before
and appends the same `manual` field.


### Workbench settings mutation

AgentSettingsApplyOwner is accepted on the direct authenticated I1
owner listener. It uses the existing SettingsApply body and returns the
AgentSettings document or a typed refusal. The CLI and VS Code submit
the revision they just read. The Admin broker and generic console or
session relays cannot invoke this method. The general AgentSettingsApply
method refuses explicit changes to the Workbench catalog keys.

[Settings owner](../airk-core/src/agent_assist/CONTRACT.md#workbench-v2-settings)
