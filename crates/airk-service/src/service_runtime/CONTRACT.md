# Native service control runtime

Owner: `airk-service::service_runtime`. The runtime admits same-user I1 control
connections and dispatches them to their native owning components. The I1
request/response formats remain owned by `airk-ipc` and Core; this contract
records the service lifetime obligations at the connection delivery boundary.

## Native startup diagnostics

Debug runs with `AIRK_PROCESS_DIAGNOSTICS` record elapsed time from the
service-start record through catalog attachment, metadata Ready and listener
bind. Ready still follows the exact predecessor drain and the restoration
of durable fences. The native administrative read diagnostic identifies
admission or the producer boundary before the client receives its existing
rebind response. It reports fixed reason codes without request payloads.

Ordinary foreground startup returns the retired catalog admission refusal
before opening a service endpoint. The user must perform fresh setup and
rebuild every index.

## Exact set selection

W4 and A2 validate a nonempty roster of exact index IDs at the requested
namespace and catalog revision. Set-only pickers gather the readable
members from revision-bound catalog pages before submitting the grant.
A page or detail for a stale revision returns `catalog_revision_changed`
so the caller can refresh the library and reselect. The client keeps the
reviewed revision through grant admission. A group member lists its rules, each
with its review reason. A set with a rule that needs review refuses with
`group_review_required`. Until the shared read executor supports them, a set with
a repository or exclusion rule refuses with `selection_unavailable`. A paginated
scope walk retains its namespace and revision and advances its continuation. Public MCP and Open CLI reads
resolve named sets at native read admission under Decision 89.

## Reviews of an older catalog

A review or an apply names the revision of the whole catalog. When the catalog
has moved on, `catalog.preview`, `catalog.source_draft`,
`catalog.index_setup_draft` and `catalog.apply` all refuse with
`catalog_revision_changed`, and nothing changes. `catalog_preparation_rejected`
stays for a review that the current catalog refuses. A first apply of an older
revision is refused before any native work, so it never reports an unknown
outcome. A saved receipt or fence, or a close that the service still holds,
keeps its own replay and recovery. The Management pages read the item of the
review again after this code only (decision 155).

`fixtures/split/i3/stale_review_answers.json` holds the answers.
`catalog_management/stale_reviews.rs` in the `airk-cli` tests compares it with a
running service, and `managementOtherProject.dom.test.mjs` refuses with it.

## Window read lifetime

A read admitted under W4 holds its original Window through response delivery.
The service tracks concurrent requests separately on the Window clock. Each
hold ends at completion, cancellation or the original deadline. The last
completion starts the next 30-second idle interval. A worker that settles
late cannot extend it. The owner checks the original lease and grant generation
at delivery. Close, release, regrant, restart and source-policy fences can
refuse the original evidence while the Window is held. Client W2 renewal runs
independently of outstanding calls. [Window contract](../../../../docs/split/contracts.md#25-window-plane-session-identity-and-scope-grants-c3)

## Open Help reads

Loopback Help with no explicit index, index-set or workspace selector reads
the release catalog without resolving connection defaults. Explicit Help scopes
use the same catalog resolution and revision-bound admission as CLI open reads.
The reply remains release guidance after admission.

## Scoped watch discovery

The scoped index discovery owner handles opt-in watch reads for a single index
as well as a multi-index selection. On the indexes view, an absent or false
flag keeps the original single-index route. A malformed flag or a flag on
another view reaches the same closed decoder on each transport and returns
`invalid_input` before query submission.

## Project node search

The existing search request carries optional `exact_path` and `source_root_id`
selectors through the CLI, editor I2, browser I3 and native dispatch. The
five public MCP tools continue to refuse passage search with `UNKNOWN_TOOL`.
A node identifies one originating index in the current selection. A present
selector must be a nonblank string. Malformed selectors return `invalid_input`
before query submission, including on a multi-index selection. The service
retains its admission and delivery fences for the selection. The kernel
binds both selectors to the same authorized publication. A foreign selector
returns `scoped_read_unavailable`. Coverage and truncation keep the ordinary
search contract. [Decision 61](../../../../docs/campaigns/workbench-v2/decisions.md)

## Agent hook control methods

Agent hook methods preserve their legacy control message shapes during the
Workbench v2 transition. The service returns an empty addition, no prompt
detectors, and receipt capability unavailable while I1 hook requests lack
an admitted Workbench session. The hook path performs no automatic reads,
scoring or legacy cache writes. The installed receipt route still checks the
original service image and producer boundaries.
[Workbench hook recording contract](../../../../docs/campaigns/workbench-v2/hooks-retirement.md)

## Setup exclusion at startup

Every foreground, detached, login and OS-manager entry converges on the same
startup gate before opening control state. For an installed or active setup
control root, normal startup holds the native installation lock through the
ready control listener. An admitted/prepared owner refuses startup regardless
of expiry. The exact fully published candidate may start under its completing
setup owner's lock only when the bound operation requested start, the live
I4 pair/root IDs and native image/signatures match. Other development control
roots retain their independent lifecycle. This adds no lifecycle record fields.

## Extracted service startup

The package launcher selects the exact CLI and service beneath its archive
root. The detached portable role verifies the same C7 metadata, payload
inventory, images, and platform signature or integrity policy before it
consumes a single-use start request in the package's private control directory.
It checks the verified managed endpoint for another running AIRK and reports
where to stop it. The probe reads installation metadata and requests Health.
The extracted resident uses its own control, data, cache and logs and enters
the native catalog Genesis and lifecycle path. The package control directory's
normal single-instance lease serializes competing starts of that copy.

## Windows I4 process tests

An explicit `--fixture-i4-root` argument on a Windows debug
`test-i4-fixture` build selects a fresh owner-private fixture before the
normal setup gate runs. Admission canonicalizes the candidate and native I4
roots and refuses overlap before reading the fixture records. It refuses
redirected fixture roots and checks the control directory and executable
paths against the disposable layout before publishing the process-wide root.
The I4 resolver uses that root, and native LocalAppData discovery fails
closed after selection. The service pins the validated canonical pointer and
record for its lifetime. Startup, recording and subsequent storage reads
use the same I4 metadata and normal control transports. With `test-support`,
the foreground role can activate the frozen agent-code clock for this
process after full fixture admission, if the launch opts in.
`AIRK_TEST_FROZEN_AGENT_CODE_CLOCK=1` alone leaves the wall clock in use.

The recording reader verifies the two fixture image hashes and recognizes
the admitted synthetic signer only in this mode. The test selector, path
selection and synthetic signer are compiled out of release builds and
builds without the feature. Production discovery uses the fixed native
pointer and the Windows signature verifier.
For standalone runtime fixtures, detached startup and stopped error recording
require a verified private runtime root in the child environment before
reading installation metadata. The same runtime guard checks the disposable
`state/control` layout and selects its private pointer. Missing or invalid
binding refuses either role. The client scopes child environment changes
to the launch. These checks compile only for Windows debug builds with
`test-i4-fixture`.

[Fixture usage](../../../airk-cli/tests/common/README.md)

## Resident exit diagnostics

After admission, the service holds the single-instance lease while it records the start, runs, and writes its terminal outcome. The startup and terminal rows use the existing owner-wide diagnostic ring's synchronous, flushed append. A normal drain, including a matching Stop, Restart, or upgrade Shutdown, ends with `service_stopped` after cleanup and lifecycle settlement. Failed initialization, listener, HTTP, signal, or drain operations write `service_failed` with the service instance, PID, time, stable code, and bounded path-free message. The returned error retains the original cause if logging also fails. Refused launches before runtime admission do not claim a resident instance.

After the control and executable identity checks, a launch holding the instance lease reads the preceding instance's latest retained summary row. This runs before recording registry ownership, catalog Genesis or lifecycle admission. If the preceding instance has no retained terminal record, the launch appends `previous_instance_ended_without_record`. When admission succeeds, Health carries that same diagnostic as `Health.observation.previous_exit` for the lifetime of the new instance. A refused launch can leave the recovery row without creating its own `service_started` row. A later launch reuses that recovery row. The diagnostic carries the preceding instance and last retained log time. The PID is optional because older logs omitted it. On Windows the exit status is available only while the exited process object is still available and its creation time matches. Recovery and startup marker errors are reported independently, so a startup marker failure preserves a recovery already visible in the ring. Project-scoped reads omit the owner-wide diagnostic and process identity.

## Accepted stop and restart

- A matching `Lifecycle` request is durably accepted through the existing
  `ServiceRegistry` lifecycle ledger before the instance remembers its original
  receipt. A replay keeps that receipt and never creates another request.
- Only a `Draining` record naming this instance requests its drain. A stale
  record replay, incompatible request or refused lifecycle does not request
  shutdown. The existing matching `Shutdown` control request also drains.
- The final delivery boundary signals the service's shutdown notification
  before polling its response writer. Failed, cancelled or blocked delivery
  cannot withdraw an accepted shutdown. Response errors remain observable as
  connection failures; no success response is manufactured.
- When the accept loop observes notification, it stops admitting connections. Existing
  handlers still get their response attempt under their own finite deadlines;
  the existing bounded connection drain waits for them before ending scopes
  and workers. The notification does not abort its own reply immediately.
- Once owners have drained, the same original lifecycle receipt advances:
  Stop to `Complete`, Restart to `Starting`. The admitted next start completes
  a pending predecessor through the existing lifecycle rules. Delivery loss
  does not require a second lifecycle request or a manufactured restart.
- Lifecycle ledger bytes, request keys, phase identities and locks are
  unchanged. No lock is held across response delivery.

## Stop and upgrade wait

The native drain has these stages
(`stop_budget.rs`):

1. Stop ingress and give open connections up to 10 s to drain.
2. Wait up to 5 s for the selection owner to revoke ended grants.
3. Drop the supervisor. Its actor notices within 250 ms and asks in-process
   owners to stop together. It polls them every 100 ms, with a 10 s grace
   and a 20 s drain before quarantine.

The drain model takes about 45.25 s at these limits. Service stop, restart
and setup drain each wait 90 s for process exit. The stop budget test
checks the modeled native drain and both waiters.

## Project diagnostics and retry delay

The coordinator approved the additive row 57 contract on 3 December 2026
(Orca question msg_6fe2f278f5ff, approval msg_385fb35aee89). The owner pipe
accepts ScopedLogs with an explicit registered service project binding and a
limit from 1 to 32. The Admin bridge calls the same native reader with the
slot's in-memory scope reference on I2 or the project route's request-scoped
reference on HTTP. The service authenticates the selection against the
current catalog and requires a selected index whose backing binding matches
the requested project. It retains the original issue and nonce before reading
the ring. The HTTP and owner-pipe writers require that same issue and nonce
to remain live at delivery, including after a page is buffered.

Filter retained records by exact project binding before counting the response
limit. The bounded scan excludes unbound records, other projects and aggregate
ring counters. The result reports its binding, complete matching records and
whether the inspected tail was limited. No credentials or private grant
identities enter the operation body or the result.

A registry lock that prevents the read produces the additive Retry response.
The lock refusal carries the existing first registry-busy backoff of 100 ms.
Existing Failure responses and their callers keep their contract. The read
performs no mutation and a retry uses the original read inputs. The Rust-emitted
[Admin cases](../../../../fixtures/split/i3/scoped_logs.json) exercise the
full page and refusal envelopes, bad bounds and project identifiers, and
zero-delay rejection.

## Registry observations and maintenance

Management observations such as catalog list, detail, setup draft and Job
status return their observed result or a typed `registry_busy` refusal with
100 ms retry guidance when admission, SQLite contention or reply delivery
prevents an answer. A retry keeps the original read inputs. A receipt read
can still report uncertainty about the earlier operation it observes.
Accepted mutations with unavailable replies keep their original key and
three-second reply budget.

Decision 89 gives the maintenance worker exclusive turns with the original
writable registry and catalog coordinator. Plan advancement, catalog
continuation, missing-source recovery and clean-break cleanup return the
owner between turns. The actor offers the oldest queued request a turn
before giving maintenance the owner again. The 32-entry mailbox keeps its
separate completion slot. A metadata maintenance turn caps SQLite lock
waits at 100 ms and retains unsettled work for a later turn. Recovery and
checkpoint freezes fence admission. The service holds the ownership lease
and pending-work charge until accepted work settles, including at shutdown.

Catalog startup authenticates the initialized registry and records the new
instance before starting the supervisors. The registry actor inherits that
open connection after catalog Attach. The native listener waits for Attach
and the actor's saved-fence restoration before accepting requests. Startup
SQLite waits share the existing 30-second readiness deadline. An early
startup failure retains its underlying stage and error. Policy completion
bookkeeping starts on the first maintenance cycle.

A registry observation has six seconds from admission. Independent saved
observations get up to 500 ms at dispatch. An owner-backed review can use
up to two seconds for its SQLite wait and native validation. Both reserve
250 ms for response delivery. A request dispatched after four seconds can
use the full saved-observation allowance. Independent registry observations
check the original namespace and service instance in a fresh committed
snapshot. Its revision checks and payload use the same view. A later
overlapping commit and a lagging live catalog gate cannot send metadata
reads back to the mutable owner. The live grant and delivery paths still
check the gate at their own security boundaries. The diagnostic log ring
can also be read while maintenance holds the registry.

A catalog receipt read can report its durable proof immediately. An applied
receipt proves the metadata commit. The live gate can still retain its
reservation while the owner is busy. The owner’s scheduled catalog turn
resumes the exact saved fence, reopens the gate when it reconciles the
terminal proof, and finishes worker and policy cleanup. This
settlement keeps the existing live admission checks and needs no second
receipt request or replay. A missing receipt for a retained intent still
goes through serialized reconciliation to prove its outcome. Requests
requiring that owner keep their original
place and budget. Source mutation drafts and catalog previews use the
writable owner to validate the change inside a rolled-back transaction.
A refused native source mutation draft records the bounded cause chain in
the owner-private raw log. Generic failures in the preceding catalog detail,
catalog page and request epoch reads record their failing operation there.
Private busy diagnostics record queue time and dispatch budget.

## Catalog source resolution

A fresh Store observation for the exact source-change begin operation can
settle a resolver error when it contains the validated completion receipt.
`CatalogSourceChangeResolved` carries the complete observation. If that
receipt is absent and resolution fails, the response remains
`SourceChangeResolutionOutcomeUnknown` and carries any saved observation.

## Likely omissions in a setup draft

A successful `catalog.index_setup_draft` reply gains `likely_omitted` after the
catalog has produced the draft, in `setup_preview::attach`. Only a caller who may
create the draft receives it. It counts the files of the draft's own folders that
indexing will probably leave out, judged from their names with the scan's own
admission rules, so that nothing the folders' rules exclude is walked, counted or
named. It holds counts per extension, no path, most files first and then by
extension. `review_digest` does not cover it.

Each folder is walked only under the canonical path that the draft reviewed
(`repository_discovery::preview_exact`). A path that now resolves elsewhere,
under the spelling rule of registered roots, is refused, and so is a folder
whose native identity differs after the walk from before it. A refused folder
contributes nothing: the count is `partial` if another folder contributed and
`unavailable` if none did.

The walk never fails or delays the draft beyond its limits: an entry-loop budget
of 2.5 seconds for all folders together, counted from the start of the first,
100,000 entries per folder, and a wait of at most 3 seconds for the reply, which
bounds the walk, folder resolution included. At most two walks run at once; a
third draft reports `unavailable` at once. A walk that nobody waits for any
longer stops at its next entry. A limit gives `partial`, and a walk that cannot
run gives `unavailable`.
The value is optional and additive. Every other reply is unchanged. Tests:
`service_runtime::setup_preview::tests` and `airk_kernel::setup_preview::tests`.

## Focused checks

```console
cargo nextest run --profile ci -p airk-service --no-default-features --lib --locked --timings -E 'test(service_runtime::response_delivery_tests::) | test(service_runtime::lifecycle::tests::)'
```

The response-delivery tests use the actual acceptance and settlement ledger
with an injected failing writer and notification observation. They establish
the delivery boundary without starting or stopping an installed service.
Installed process/transport qualification remains a separate required boundary.
Each filtered run must select nonzero tests and report its selected count.


## Explicit narrowing on one-index read routes

W4/A2 selection and Open reads retain their ordinary singleton native handler
when no Project/index subset controls are supplied. Presence of existing
`project_ids`, `index_ids` or `member_availability` instead chooses the existing
combined frontend even if the original admitted selection currently resolves
one index. Malformed/empty values reach that owner's validator rather than
being dropped or silently treated as absent. `limit_per_index` alone retains
the existing singleton conversion.

The original W4/A2 grant, Open lease, exact catalog revision, source subset,
read-attempt deadline/cancellation and delivery fences remain the authority.
The combined owner may only narrow its original member roster and validates
all selectors before evidence work. A frozen one-index Catalog request uses
an exact existing CombinedConnectRequest projection with its same context key,
namespace/revision, grant/revision, Project IDs and exactly its original index.
No-selector Catalog reads stay singleton. A legacy Project binding does not
acquire reviewed combined authority and continues to refuse subset selectors.
No request, receipt, digest or persisted shape changes.

Regression selectors:
- service_runtime::tools_call::tests::explicit_subset_controls_use_native_combined_owner_even_for_one_index
- one_index_window_catalog_and_open_explicit_source_selectors_use_original_authorized_combined_owner

The latter owns two real Project aliases for the same source/index, performs
current canonical publication/hash source checks, and covers exact file-info
narrowing and foreign Project/index refusal under W4, Catalog and Open. Open
retains its actual empty Project attribution. Native qualification still needs
the matched-pair real Workbench rerun after this source is built.

## Upgrade checkpoints

The service writes immutable schema-2 checkpoint packets and returns
schema-2 observations. A Ready observation follows the existing source,
metadata and worker seals, with zero unfinished work and a verified state
and packet digest. Current packets omit the retired provider witness. The
packet reader still verifies a schema-1 provider witness against the
original execution and sealed worker roster. Installer recovery binds
either valid packet to the original predecessor and approved candidate
images before consuming it.

## Native Search delivery

Search uses the canonical indexed results under the original granted scope.
The native source-delivery guard checks the selection and its catalog issue
at each write. Revocation, cancellation or expiry can stop delivery, including
a partially written frame. Grant and worker authorization remain in force
through the actual handoff.

Passage Search and Find Code deliver the canonical native ordering and
complete evidence envelope. Both retain their read-attempt cancellation,
deadline and source custody through delivery. The execution receipt carries
version 2, the requested mode and the lexical served mode. Removed mode
arguments receive a typed refusal before a worker query is submitted.

Index status uses `airk.index.status/3`, whose `freshness` is the
[per-folder answer](../../../../docs/architecture/service/service-freshness.md),
and inspection uses
`airk.index.inspection/2`. Progress replies use `airk.service.progress/2`.
The worker's live vector-count projection and the embedding control methods
have retired. Ordinary resource observations use `airk.service.resources/3`.

## Setup fences are typed (23 November 2026, change-log entry 67)

- `connection_failure_code` maps catalog-control `CatalogAdmissionPending`
  (a catalog fence or mutation in flight at the begin side) to the existing
  retryable `catalog_connection_busy`.
- `tools_call.rs` `setup_refusal`: a selection or open backend that could
  not be set up (`selection_backing`, `resolve_selection`, `resolve_open`)
  keeps a typed pre-query transient's own code through
  `connection_failure_code`; everything else is `scoped_read_unavailable`,
  with no error text. An open-read catalog listing, backing lookup, combined
  catalog snapshot or window recheck that is busy before query submission
  keeps the existing `registry_busy` retry. Neither the service nor the CLI
  repeats the query automatically. A caller can repeat the same read within
  its own deadline. The open MCP reply includes the delay and
  `query_submitted: false`. Wrong or expired scope and post-query failures
  do not gain retry authority from this setup rule.
- Catalog admission, begin side only (`begin_issue`,
  `capture_current_issue`, `require_worker_start`): another namespace still
  refuses; another revision is `CatalogRevisionChanged`, a clock behind the
  selection is `CatalogClockPending`, and a fence in flight is
  `CatalogAdmissionPending`. `check_issue`, `with_issue`,
  `with_scope_issue` and delivery keep refusing while a fence is in flight
  or after revocation.

Tests: `connection_setup_contract_tests::begin_side_catalog_admission_pending_is_the_busy_code`,
`tools_call::tests::selection_setup_keeps_typed_transients_and_refuses_the_rest`,
catalog-control `catalog_admission::tests::begin_side_transients_are_typed_and_delivery_still_refuses`
and `worker_start_during_a_census_fence_is_admission_pending`.

## Browser Workbench turn retirement

The admitted browser Prepare, Confirm, Read, Stop and turn permission
decision requests return `workbench_agent_turns_retired` before helper
lookup, publication inspection, or recording. The loopback service
installs no project Workbench event source. A well-formed, admitted
project event request receives the existing `not_yet_served` response.
The service keeps generic management events and the existing I3
admission, decoding and response envelopes.

Project scope, recipe and disposition dispatch independently of the
helper. Capabilities, profiles and feedback still use the project-pinned
helper registration. Scope drop still revokes the selection through the
native catalog control owner. The private recording listener retains its
Windows case witness and native peer/owner checks. Its browser-helper
peer custody can still be established, with no browser turn claim issuer.
Shutdown continues to close the helper registry and drain the ordinary
service paths.

## Corpus status and diagnostics (Workbench decision 38)

For Status and Diagnostics, the admitted project and index selection must
cover every enabled source root in full. Use the narrowed selection to
check catalog coverage before member admission or fan-out. A partial
selection returns one native `scoped_read_unavailable` refusal with
`query_submitted: false` on I1, CLI, I2 and I3. A supported selection can
report `member_deadline_exhausted` if member work exceeds its actual deadline.

## The local agent session only (23 November 2026, local trust plan B, change-log entry 68)

- Startup never opens or creates the credential ledger
  (`http-1/credentials.json`). Workbench decision 25 adds the separate
  `http-1/access-token.json` record before the browser listener is published.
  The HTTP Admin adapter reopens that private file for admission so explicit
  rotation revokes cookies and grants during the next request. MCP uses same-account
  native TCP peer proof and retains its tokenless agent session.
  On upgrade, before the folder is prepared, it deletes a retired ledger and
  its `credential-<id>.token` files, exact names inside `http-1` only, never
  following links, and the folder itself if it is then empty
  (`airk_endpoint::http_endpoint::retired_credentials::remove`, entry 68
  part 4; tests `retired_credentials::tests`).
- The `/mcp` and JSON API requests use the built-in local agent session.
  The gateway validates catalog readiness in the endpoint namespace and
  dispatches through the service's loopback hook. See
  [Trim agent evidence admission](#trim-agent-evidence-admission) for the
  available operations. Native `airk tools call --index/--set` uses the
  authenticated owner pipe.
- Removed control methods: `HttpEnroll`, `HttpRevoke`,
  `AgentConnectionInfo`, `AgentConnectionOwnership`,
  `AgentConnectionVerify`, `AgentConnectionDefaults`. M2 `ToolsCatalog` and
  M3 `ToolSelection::Open` no longer take `connection_id`; open reads name
  their scope or a workspace whose stored default applies. Agent choice
  (U105/U109) is gone; every open read uses the U110 local catalog.
- Kept: per-call scope (`index_ids`, `index_set_ids`, `workspace`),
  Agent-plane leases keyed by the native caller, `lease_generation`, catalog
  fences, window and Admin selections, loopback and the Host and `Origin`
  checks.

## Trim agent evidence admission

During T02 the MCP and local JSON HTTP tool routes refuse index discovery,
evidence, records and scoped Help with `scoped_read_unavailable` before
resolving a selection or leasing an index. Unscoped release Help remains
available. Native agent hook event, receipt, capabilities and prompt-context
frames refuse with
the same code before observation or recording. The native human CLI and
protected Admin and editor reads retain their own admission. Exposing agent
evidence requires the reviewed shared availability policy, including stable
folder identity, exceptions, policy revision and delivery rechecks.

## Open reads through index sets

An Open selector for an index set uses its reviewed group rules at the
admitted revision. CLI and MCP share this resolution through the same native
membership reader used by I3 and W4. An explicitly named index reads its
enabled sources whole and takes precedence for that index in a mixed
selection. A set can still contribute other scoped members.

The delivery observation identifies the Open lease and retains each real
membership revision and source root. An Open lease with scoped members binds
the contributing project IDs and directly named index IDs along with the
resolved index IDs and catalog revision. Set-bound and direct reads of the
same index therefore have separate lease identities and continuations.

## Folder tree (`LocationTree`)

`ControlMethod::LocationTree` is an owner read on the protected pipe. It has no
I3 row, so the browser, the editor session and agents cannot call it. The request
holds a base, the locations inside it, the tree input, limits, an optional page
token and the deadline of the call. Defaults are 100 rows, one level, 120 s and
256 KiB; the ceilings are 500 rows, 16 levels, 120 s and 1 MiB. A value above its
ceiling refuses with `invalid_arguments`.

- The base is one folder. A name that only a group has, or a workspace whose
  stored default names more than one folder or a group, refuses with
  `selection_unavailable`. T07 replaces that refusal.
- The rows come from the published files of one pinned publication. No source
  directory is opened. Deleted, excluded and never indexed directories do not
  appear.
- Repository facts come from the stored source boundaries. A source root without
  an entry was never examined: it has no repository rows, each of its rows has
  `repository_uncertain`, and a repository location in it refuses with
  `repository_unresolved`.
- A count that stops early, at the time limit or at 262,144 directories, reports
  `at_least` and issues no page token.
- Coverage comes from the same parent-narrowed authorized view as the rows. A
  gap is clipped to that view, dropped inside an exclusion, and a root without a
  trusted roster is reported at the view itself, so no path outside the view is
  disclosed. A gap below a nested repository that an arm stops at is outside
  that arm and is dropped. A gap whose directory the folder's permanent read
  policy does not accept is not named; the reply carries one anonymous
  `restricted` gap instead, so the coverage still says that something is
  incomplete.
- The whole serialized reply stays within `max_bytes`. Rows are admitted only
  while they fit with the envelope, its token and its coverage. When named gaps
  leave no room for a row, they give way to a `size_budget` gap and the rows are
  tried again. When still no row fits, the reply carries a `size_budget` gap and
  no page token, so a page never repeats its own position; when even the
  envelope cannot fit, the read refuses with the limits refusal. A token is
  issued only when at least one row advanced the position.
- A resumed request is checked against its token before anything about the
  base is resolved. A removed alias, an unknown location, or a folder without a
  current publication answers a resumed request with the token's own refusal:
  `continuation_invalid`, then `continuation_mismatch`, otherwise
  `stale_continuation`. Without a token those cases keep their own refusals.
- The time limit narrows the deadline once, at the start of the read. The same
  narrowed deadline bounds listing, opening and releasing the folder session,
  preparing the page, taking custody of its publication, and every write; a
  step that outlives it ends the read. No step of a write reads storage.
- The read is the owner's: its custody is an Admin selection with the owner's
  policy authority, held by the delivery guard until the last byte is written,
  including for a resumed page. The worker reads under an agent lease that the
  catalog gate records as backed by that custody (`register_owner_read`). An
  edit of agent availability alone neither revokes that lease nor ends the
  owner's kept issue (`check_owner_issue` compares an owner basis that only
  other catalog changes advance), so once the worker's session is open it
  interrupts neither the worker read nor delivery. Opening that session still
  checks the exact catalog revision, so an availability edit before or during
  the worker's connection can refuse the read; that transition is a phase-pair
  case. Any other catalog change, a change of the folder's sources or of its
  permanent policy, or a lost owner selection, revokes both: before the first
  byte it refuses with `scoped_read_unavailable`, and after writing has begun
  it ends the reply.
- Publication custody. After the worker's page and before the first byte the
  read takes custody of the publication of the folder's index
  (`airk_store::service::collection::Collection::hold_publication`): the
  collection's manifest lock, shared, then its writer lock, so no writer can
  publish and no replacement can switch the slot until the delivery guard is
  dropped after the last byte. Readers are not excluded. Both locks are tried,
  not waited for, outside the catalog gate; the gate is taken only while the
  custody is held. A writer or a replacement that holds the index answers
  `retry` with `publication_busy` (250 ms), to repeat the same request; any
  other failure refuses with `scoped_read_unavailable`. A held publication
  other than the page's refuses before any byte of the page is transmitted.
  Each write checks the read deadline and, under the gate, the owner's issue
  and selection. Tests:
  `catalog_admission::tests::an_owner_read_survives_an_availability_edit_and_nothing_else`,
  `collection::tests::a_held_publication_excludes_writers_and_replacement_but_not_readers`,
  `source_delivery::tests::custody_covers_every_write_and_a_loss_ends_the_reply_at_its_boundary`
  and `source_delivery::tests::the_configured_deadline_ends_the_reply_through_the_real_writer`.
  The full journey through a running service, a real worker and the protected
  pipe is a phase-pair case, listed in the T06c r3 receipt.

## Plain-HTTP loopback (23 November 2026, local trust plan C, change-log entry 71)

- The HTTP owner (`service_runtime/http.rs`) binds the retained loopback
  socket and publishes the endpoint descriptor with no TLS identity: no CA,
  leaf, renewal or `ca_sha256`/`certificate_sha256`. `refresh` republishes only
  a changed state. The admin trust inspection and M18 `HttpIssuerRotation` are
  removed, and startup no longer refuses a pending issuer rotation.
- Upgrade: `http_endpoint::load_saved` reads an HTTPS build's endpoint record
  as `SavedEndpoint::Legacy`; the owner keeps its port, uses the next
  generation and chains `predecessor_digest` to the legacy record's digest
  (`publish_descriptor` accepts that predecessor). The old CA and TLS files
  are not touched here: setup's `retire_legacy_trust` step owns them, in the
  user's session.

### Authenticated window renewal diagnostics

Decision 70 permits a terminal to report a closed connection class on W2. The window plane validates the existing window and lease first. The service writer records `ConnectionFailed` with only the enum's wire name. The three classes have independent service-wide rate limits of one report per window TTL. The advisory field has no effect on opening, renewal, grants, authorization or deadlines. The ordinary renewal omits it. The generated schema and wire examples live in [the I1 fixture](../../../../fixtures/split/i1/window_connection.json). Regenerate with the `window_renew_contract` Rust test and `AIRK_WINDOW_RENEW_VECTOR_OUTPUT` pointing to that fixture.

## Registry journal and startup

[Decision 91](../../../../docs/campaigns/workbench-v2/decisions.md) puts the
live service registry in WAL mode on a fixed local volume. The native lease
owner settles an existing WAL before lifecycle and catalog admission.
Startup reads the saved explicit Stop through the read-only registry after
recovery and any lifecycle admission. A new or DELETE-mode registry switches
after any first-start Genesis and before
catalog supervision or worker admission. Startup surfaces typed filesystem
refusals and records the error chain in owner-private diagnostics. Read
deadlines and request retry rules continue to apply to recovery contention.
