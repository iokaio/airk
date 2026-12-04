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

## Purpose

Combined ContextAction delivery extends private native validation with bounded
expected ScopeBinding/profile facts and an optional ORIGINAL read budget.
Nonempty facts require that budget; no fresh-ID/clock fallback exists. Metadata
relays refuse this private variant. The local receipt and later actual outer
write retain native custody: receipt validation alone cannot authorize a later
stale M3/Admin/HTTP chunk. Each actual poll repeats policy/source checks. A revoked
partial exchange closes without fallback or replay.

The private `ArbiterContextAction` callback uses the same original-attempt
deadline conversion as `ArbiterNextRead`, with a REQUIRED original budget.
Supervisor preserves its request ID, clock and absolute expiry while only
shortening remaining time; it never mints a replacement assessment attempt.
Connection, write and response waits all consume that earliest deadline, with
one send and no retry/replay. Metadata relays and generic public control refuse
this native-only method; bounded frame admission does not grant source authority.

The same-user local transport between `airk` and its clients:

- `endpoint`: owner-only control roots and endpoints (Windows named pipes,
  Unix sockets), peer identity checks before any message is read, bounded
  message reads and writes, and `require_owner_private` for a file this user
  wrote (Windows: owner and ACL; Unix: regular single-link file owned by the
  effective user without group or other bits; U84), and on Windows
  `require_not_writable_by_others` for a location's parent folder (owner the
  user, SYSTEM or Administrators; no write-type allowed entry for another
  account, by the pure `foreign_write_grant` rule; U96). Platform code lives in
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
  handles. Private objects require this user's owner and no allowed principals
  beyond this user, SYSTEM and Administrators. Protected parents use the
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
  The request is written and the response read under the method's own
  frame budgets (`ControlMethod::request_frame_budget` and
  `response_frame_budget`, contracts §2.8; 64 KiB unless the method declares
  more). `read_message_sized` returns the payload length so the service can
  hold a decoded request to its method's budget. The service's baseline-gate policy stays in
  `airk-cli` (group G2).

## Interface

`airk-cli` re-exports the crate as `ipc` and keeps the old paths
`airk_cli::local_ipc` and `airk_cli::service_ipc`, so its callers and tests
are unchanged. Items `airk-cli` calls are `pub`; everything else keeps its
narrower visibility.

## Invariants

- Transport only: depends on `airk-core` alone (edge gate in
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

The connection can be idle. After the first byte of a frame, the remainder
has a five-second deadline. Request payloads are capped at 192 KiB and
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
method, so it omits the field. The listener verifies its executable hash and
Windows Claude Code receipt capability before dispatch. A different image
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
formerly in `airkctl::install`. It depends only on Core contracts and the
existing endpoint privacy check. Platform user-folder discovery and signature
policy remain injected by callers; this module starts no process and opens no
registry/catalog state. `Verified`, `Discovery`, `read` and `owned_bytes` are
shared by the CLI and native installed-service entry point.

This extraction preserves decision/function bodies, error text, signature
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
proof adapter. It accepts an exact Core I4 image, reads bounded canonical
settled Active/history and the matching successful original receipt, compares
the authority's native identity and exact candidate pair, then returns only
the original raw inventory digest. Fixed settled owner and archived history
are equivalent evidence; an unsettled owner alone grants none. This grants no
current-image/C10, mutation, process or cleanup authority. R10 requires this
proof and exact raw digest before copying full runtime inventory. Missing proof
preserves legacy artifacts and reports original/manual removal guidance.

## Optional native next-read original deadline (2026-11-14)

`ArbiterNextRead` is sent once. Its I1 exchange requires the existing typed
same-host `ReadAttemptBudget`: schema, clock and bounds validate before connect.
The adapter intersects its absolute remaining time with `remaining_ms` and the
D06 120-second optional ceiling, sampling Tokio before the native clock so
conversion cannot add time. One retained absolute Tokio deadline covers connect,
encoding, write and response; connect/write retain their five-second ceilings.
After encoding and before the first write, expired work refuses without sending.
The response may arrive after five seconds only within that original deadline;
no fresh 120-second response window or retry is created. Other control methods keep their existing deadlines. ToolsCall without an
attempt retains its legacy135-second response window; the supplied-attempt
variant follows the original allowance documented below.
Tests use the actual framed duplex exchange, observed request barriers and paused
Tokio time to prove delayed response acceptance, original-deadline refusal and
one request without replay. They do not qualify an OS endpoint or model outcome.


## Original ToolsCall allowance (A6 correction)

Core owns the optional read_attempt carrier and strict old-reader/None byte
rules in [its contract](../airk-core/src/read_attempt/CONTRACT.md). A validated
Some uses its existing same-host absolute expiry and sender ceiling for one
connect/encode/write/read exchange; validation, clock conversion and expiry
checks occur before any endpoint/backend work, then again before write and
read/model dispatch. Native/Tokio sampling is conservative. Existing shorter
connect/write caps and all frame/input limits remain unchanged. No timeout,
unknown response or old closed-reader refusal creates a retry or None fallback.
Generic queries can retain budgets above30s, up to Core's existing125s ceiling.
Answer intersects its serialized 120000-ms operation ceiling; optional next-read
and Focus/Context callbacks intersect that same approved D06 ceiling with the
original caller expiry. None remains 125s canonical/135s response behavior.
Service scope/backend resolution, frontend/MCP capacity handling, native member
reads, Kernel and scorer share the earliest decoded parent context. Existing
accepted-work ownership and cleanup/settlement guards remain in force.


## Independent Focus original deadline (2026-11-15)

ArbiterFocusApplication and ArbiterFocusRank are private native-worker callbacks;
metadata relays and browser Admin cannot invoke them. FocusRank carries Core's
original ReadAttemptBudget, actual worker/source scope, immutable publication,
exact full-hit/order/window bindings, original parent/partition allocation and
one-use local read ordinal. The once-only I1 exchange uses the same conservative
clock conversion as ContextAction: connect, encode, write and read share the
earliest captured deadline, at most 120 seconds under D06, with unchanged shorter connect/write
ceilings and128KiB request/4MiB response limits. No timeout or uncertain response
allows replay, a new attempt, a fresh allowance or an unprotected fallback.

The native service independently verifies authority and common stage budget
ledger before optional dispatch. A profile hash, typed request or receipt alone
grants no read authority, resident charge or permission to tokenize another index.


Private ArbiterImport carries Core NativeOfflineImportRequest on the owner pipe
only; its required nonnull ArbiterImport observation uses actual native Status/2.
It is forbidden to metadata relays, generic forwarding and HTTP management. The
native original directory is retained verbatim for backend nofollow/local-volume
checks. Structural decode grants neither profile qualification nor filesystem
custody. Existing 128KiB tool request and 4MiB response bounds apply. Acceptance
starts owned bounded background import; a lost response retains unknown outcome,
not rollback or automatic retry authorization. No public ManagementRequest path
field or new untrusted model manifest authority is introduced.

## Final-plan D04 endpoint presentation

`ControlResponse::AgentEndpoint` adds `manual`, the three Core-rendered
project-relative agent entries for its exact checked endpoint URL. This inert
setup projection grants no write or read scope authority and is outside the
persisted `EndpointDescriptor` and its digest. The descriptor's wire bytes,
strict decode, schema and source identity remain unchanged. Local control and
Admin preserve the complete vector; I2 flattens only the descriptor as before
and appends the same `manual` field.


## Final-plan D06 budget propagation

The shipping Arbiter operation is one shared 8192-input-token/120000-ms request.
The generic read attempt retains its 125000-ms maximum: the extra 5000 ms is
transport/response overhead and never a new native-work window. The optional
callback intersects its requested remaining time with the original same-host
absolute expiry and the 120000-ms operation ceiling. Metadata callbacks, grant
TTL, installer timers and unrelated short safety caps retain their own rules.
Historical 2048/30000 requests remain explicit controls; their old evidence is
not qualification at the larger shipping default. Core's
[runtime budget decision](../../docs/arbiter/runtime-budget-contract.md) records
the additive fixture and unchanged graph/publication requirements.


## D08 additive device-management values

ControlMethod::Arbiter retains its native Core request wrapper. StatusDevice,
InitializeDevice, ConfigureDevice and MigrateDevice are additive typed operations
and return required nonnull ControlResponse::ArbiterDevice with native Status/3.
The original Arbiter observation remains Status/2; old status/configure bytes
retain exact CPU semantics and cannot decode a GPU outcome as CPU. The existing
request/response frame caps, same-user owner admission, unknown-outcome rules
and original operation deadline/settlement obligations apply unchanged.
No serialized profile, device choice, precision or receipt grants execution.
I1 remains fixtures-only; device views are generated from the owning Core schema.

The complete current family also includes ProvisionDevice, CancelDevice,
RemoveDevice and RecoverDevice, preserving their original revision/profile/stage
payload fields. Current private ArbiterImportDevice retains the exact native
offline-directory input and returns ArbiterDevice Status/3; it is forbidden over
HTTP. Ordinary CLI/I3 operations use current device variants. Explicit CLI
--legacy (status-legacy for reads) and I3 *_legacy operations retain old CPU
requests only. After device configuration/4 is active, those old operations
require an updated client and cannot write or project a GPU result into CPU
Status/2. Versioned configuration migration creates and fsyncs an exact archived
configuration/3 before atomic replacement; no read/missing-state inspection
performs migration or model acquisition. Core/Store own the migration, actual
DeviceCatalog/source binding and assets/4 plus partial/4 custody.


## G4 scoped device diagnostics (additive read contract)

Canonical airk_diagnostics may carry scoped_device_status, schema
airk.arbiter.scoped-device-status/1. Its exact ScopeBinding and per-stage
IndexApplication distinguish this index's eligibility from complete native
DeviceStageStatus residency/selection observations. No configuration document or
global enrollment list is serialized. Typed unavailable uses revision0 and no
invented stage/model state. Observations are descriptive, never execution or
qualification capabilities. Scalar status and Search/Answer schemas are unchanged.

The native read-only ArbiterDeviceRead method carries actual worker/scope, pinned
publication and original ReadAttemptBudget; response uses the same typed name.
Service repeats actual scope gates and original monotonic budget before/after;
Kernel repeats actual scope/publication fences. Only strict current4 reads and
metadata snapshots are permitted: no migration/CAS/rebind, model/device load or
probe, downloads or native continuation. Default absent controller/original
attempt omits the optional observation. Native absent/retained/corrupt4 yields
truthful unavailable, never fake disabled/current configuration.

Combined diagnostics keeps the complete observation under each corresponding
member.result; it never fuses authorities or global enrollment state. Complete
copy/export retains precision, native fallback reasons and all variant metadata.
The additional observation is bounded256KiB inside unchanged original reply/frame
ceilings. No retries or replacement clock are introduced.


## Answer's own ceiling (final plan 12.4, step L2, 22 November 2026)

[Core's read-attempt contract](../airk-core/src/read_attempt/CONTRACT.md)
gives Answer a 605,000-ms read attempt. In this adapter: a ToolsCall's
supplied attempt is admitted with `remaining_for_tool`, so only `airk_answer`
may carry more than 125,000 ms, and the ToolsCall response window is the
tool's ceiling plus 10 s (135 s, or 615 s for Answer). The adapter's
`ArbiterContextAction` clamp is `MAX_ANSWER_ARBITER_REMAINING_MS` (600,000 ms,
`answer_arbiter_remaining`), but the /2 Context-action path itself stays at
120,000 ms: `NativeContextActionRequest` still validates `remaining_ms` in
`1..=120_000` (`native_context_action.rs`) against a /2 `Budget` of at most
120 s, and the legacy handler is unchanged. Only the v3 card and Focus paths
that L3 and L4 build reach 600,000 ms; L4's card-scoring method uses the same
helper. `ArbiterFocusRank` and `ArbiterNextRead` keep the 120,000-ms ceiling
even inside an Answer attempt.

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

The existing `workbench-recording` channel accepts `report_host_activity` from the attested host. It carries the registered conversation, original click, recording session and process-owner identities, the observation time, and one of launch, attributed client output or OS exit. The native acknowledgement reports the admitted capture level, or its absence when recording is off. Client output is bounded to 8 KiB before JSON encoding. The service verifies every observation against the live connection and registry. No HTTP, I2 or MCP submit operation exists. [Native recording contract](../airk-service/src/workbench_records/BINDING_CONTRACT.md#host-observed-turn-activity-decision-65) · [Rust-generated private protocol cases](../../fixtures/split/i1/workbench_recording_proposal.json)
