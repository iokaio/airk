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

`tcp_peer` observes either end of the held loopback connection. An opener uses
it to verify the listener account before sending a credential. Windows holds a
process handle while repeating the socket lookup. Linux repeats the UID and
inode observation from `/proc/net/tcp`. macOS repeats the libproc process, file
descriptor and socket observation. Ambiguous or unavailable evidence fails closed.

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
- `Listener::accept_attested` (Windows) captures the connected pipe's
  client PID before decoding any frame. It opens a non-inheritable process
  handle with query and wait rights, verifies the SID on that handle,
  checks creation time against the admission observation and rechecks
  the pipe's client PID. `WindowsPipePeer` retains the handle and supplies
  process identity, liveness and the OS-reported image path for an
  admission owner. The path observation alone grants no image or job
  membership authority. The ordinary `accept` method keeps its existing
  same-user contract.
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

The retired Workbench scoring method is an unknown variant at I1 request
decoding. It is refused before dispatch. [Decision 177](../../docs/campaigns/workbench-v2/decisions.md#decision-177--remove-gte-scoring-local-inference-and-vector-search-in-trim)

## Personal skills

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
it panics if a client folder would be outside it.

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

## Retained browser Workbench helper

The Windows helper opens the owner-authenticated control listener and sends
`workbench_register_helper` with the optional catalog project, the working
directory and its nonzero owner ID. An expected service incarnation is
required. The matching service replies `workbench_helper_registered` with
the resolved project and current browser port, then the same connection
carries the shared Workbench owner frames. Match Hello against the registered
generation before exposing it to the browser. Metadata relays and native
Admin dispatch refuse registration.

The service allows up to 20 seconds for a context-enabled Prepare reply so
the helper can score and assemble the context. The connection can be idle.
After the first byte of a frame, the remainder has a five-second deadline. Request payloads are capped at 192 KiB and
replies at 2 MiB. Invalid or truncated frames, a wrong reply ID and EOF end
the connection. Each mutating relay writes under the exact selection guard
at the native write and flush boundary. No failed exchange retries a Send.
[Workbench host contract](../airkctl/src/workbench/CONTRACT.md)

## Agent hook capabilities

`AgentHookCapabilities {}` is an owner-checked I1 read. The reply has
`status: "agent_hook_capabilities"`, the serving `instance` and the
boolean `command_result/1`. It uses the ordinary 64 KiB control frame
limits. The read does not change Health, hook replies, hook state or
the service's last-client-activity clock.

The `1.8.211` adapter used this capability read with a 50 ms deadline and
sent an ordinary event whenever the read failed. A delayed reply could thus
lose a parsed receipt. Keep this read and the instance-fenced `AgentHook`
handling for legacy adapters. Unfenced `AgentHook` events are ordinary events.

### Installed receipt admission, 1 December 2026

An installed Windows adapter that has verified the I4 pair and matched its
running executable, version and selected control root to that installation
uses one I1 request for a hook with a typed command receipt. The method is
`agent_hook_receipt` with `service_sha256` from the verified pair and the
original `event`, including `command_result`. Cargo, `dotnet test` and pytest
use this same admission path. The adapter makes this decision
locally, without a capability read or a shorter deadline. The request uses the
ordinary hook deadline and frame budgets. If local compatibility is unavailable,
the adapter sends one ordinary `agent_hook` without the extension. A failed
extended exchange never authorizes a second send.

Only the direct owner-authenticated control listener admits
`agent_hook_receipt`. It binds the request to the instance accepting that
connection and checks any supplied `expected_instance` with the existing
fence. The installed adapter has no prior instance observation for this
method, so it omits the field. The listener checks the executable hash and
the Claude Code receipt shape before dispatch on Windows, Linux and macOS.
A different image
returns `agent_hook_service_image_changed` before hook admission. When the
global receipt switch is off, it admits the original hook as an ordinary event
on the same request. The canonical hook handler owns event validation, scope,
profile settings, receipt admission and delivery. The reply is the existing
`agent_hook` reply. Neither metadata relay nor native Admin accepts this method.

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
shared by the CLI and native installed-service entry point.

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
authority. The setup
role uses the pinned history directory and rechecks the record bytes at
admission. The portable CLI uses the result to set the request's startup
option. The setup role verifies removal completion and live roots before
adopting them.

## Original ToolsCall allowance (A6 correction)

Core owns the optional read_attempt carrier and strict old-reader/None byte
rules in [its contract](../airk-core/src/read_attempt/CONTRACT.md). A validated
Some uses its existing same-host absolute expiry and sender ceiling for one
connect/encode/write/read exchange; validation, clock conversion and expiry
checks occur before any endpoint/backend work, then again before write and
read dispatch. Native/Tokio sampling is conservative. Existing shorter
connect/write caps and all frame/input limits remain unchanged. No timeout,
unknown response or old closed-reader refusal creates a retry or None fallback.
Ordinary reads allow up to 125 seconds, including 5 seconds for delivery.
An exact document read has 5 seconds total. Without a supplied deadline,
the adapter adds 10 seconds to the tool's response allowance. The service,
frontend and member reads share the original parent context. Existing
accepted-work ownership and cleanup/settlement guards remain in force.


## Final-plan D04 endpoint presentation

`ControlResponse::AgentEndpoint` adds `manual`, the three Core-rendered
project-relative agent entries for its exact checked endpoint URL. This inert
setup projection grants no write or read scope authority and is outside the
persisted `EndpointDescriptor` and its digest. The descriptor's wire bytes,
strict decode, schema and source identity remain unchanged. Local control and
Admin preserve the complete vector; I2 flattens only the descriptor as before
and appends the same `manual` field.


### Workbench loopback disclosure

The authenticated same-user owner pipe accepts workbench_record_disclosure
with an optional full_text boolean. Omission reads the current setting.
A boolean applies it. The workbench_record_disclosure response includes
full_text and the local-program warning. Console, Admin dispatch,
generic ToolsCall and editor Invoke cannot reach this operation.
[Service policy contract](../airk-service/src/workbench_records/READ_POLICY_CONTRACT.md)

### Workbench settings mutation

AgentSettingsApplyOwner is accepted on the direct authenticated I1
owner listener. It uses the existing SettingsApply body and returns the
AgentSettings document or a typed refusal. The CLI and VS Code submit
the revision they just read. The Admin broker and generic console or
session relays cannot invoke this method. The general AgentSettingsApply
method refuses explicit changes to the Workbench catalog keys.
The direct owner listener also accepts `WorkbenchPermissionApply` with the agent, closed change and reviewed settings revision. Its response is the current global settings document. The generic settings operations preserve these agent preferences and acknowledgement, including when restoring defaults. Only the typed owner change can update them. A local browser helper validates its last review before invoking this owner operation. Every editable preview and launch uses a fresh settings read.

[Settings owner](../airk-core/src/agent_assist/CONTRACT.md#workbench-v2-settings)

For the native recording registration, the optional
`admitted.capture_child_policy` requests one owner-verified global
settings snapshot on the parent service binding. `TurnRegistered` may
carry `child_policy` with the settings revision, initial count, limit
and caution acceptance. Existing registrations omit both fields.
Readback of the same live admission retains the captured policy.

`BindChildParticipant` names an existing parent session, the child ID,
its process owner, its adapter and its separate vendor session. The
recording service associates evidence with the child only after the
retained host confirms exact leaf-job membership. `CloseChild` closes
that participant's admission and keeps its binding reserved for the
parent lifetime. Parent closure revokes all child recording authority.

### Workbench native peer observations

Linux and macOS use owner-private Unix sockets. Linux reads SO_PEERCRED
and retains the socket-bound process through SO_PEERPIDFD. Without that
option, accepted connections cannot prove process identity. Inherited
Workbench owner stdio can retain a pidfd for its direct parent if
getppid identifies the socket credential before pidfd_open and still
identifies that parent immediately afterward. Later Linux liveness,
group and image checks rely on the retained pidfd. No procfs start-time
comparison grants acceptance. Without a pidfd the owner is refused
with a typed peer-proof error. macOS combines LOCAL_PEERCRED,
getpeereid and LOCAL_PEERPID with live process birth and membership
observations. Recording and the children route add issuer or live-group
checks. Ordinary native I1 operations use the same-user connection path.

The private Linux recording stream can relay one close-on-exec pidfd with
the first byte of a bounded frame. The Open request carries the host's
retained direct-parent witness. The membership request carries the
service's socket-attested hook witness. The sender must already be the
verified installed process for its role. The receiver checks the fd type,
its kernel-reported PID and liveness before using it. The Linux creation
fields carry the reserved string value `"1"` and the recording JSON frame shape is
unchanged. Windows and macOS retain their existing native creation values.
An absent Linux witness in a request that needs one yields
`recording_peer_proof_unavailable`. An unexpected frame-start descriptor
or multiple descriptors at a frame start are rejected. The recording client compares the health and recording
peers while both process witnesses are live.

On the project helper route the permission review issues an instance-local, single-use action token bound to the agent and global settings revision. The helper consumes it before the I1 write. Direct native commands use explicit owner consent and the reviewed settings revision. The owner advances a protected generation even for unchanged-value writes. Child launches perform a fresh owner read before process creation. The I2 skill mutation outcome retains the complete Rust `SkillFailure` in `skill_error`, including recovery locations following uncertain publication.

### Workbench host activity (decision 65)

The existing `workbench-recording` channel accepts `report_host_activity` from the attested host. It carries the registered conversation, original click, recording session and process-owner identities, the observation time, and one of launch, attributed client output, a decision 81 observation or OS exit. The native acknowledgement reports the admitted capture level, or its absence when recording is off. Client output is bounded to 8 KiB before JSON encoding. The service verifies every observation against the live connection and registry. No HTTP, I2 or MCP submit operation exists. [Native recording contract](../airk-service/src/workbench_records/BINDING_CONTRACT.md#host-observed-turn-activity-decision-65) · [Rust-generated private protocol cases](../../fixtures/split/i1/workbench_recording_proposal.json)


### Workbench turn evidence

Decision 78 adds TurnEvidence on the verified host recording stream. The host
names the complete registered turn binding. Prepare captures the startup
publication vector, List returns the native public evidence roster, and Call
stages an attempt, including invalid and unknown requests. Finish applies
the host's current release fence, commits the typed outcome and returns the
result on the same stream. Only the authenticated host can submit an audit-only
revocation. Refused results contain no citations. Dropping the recording connection closes
its registrations. Vendor MCP bridges never obtain the recording stream or
window lease.
