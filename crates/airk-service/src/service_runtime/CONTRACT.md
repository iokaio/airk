# Native service control runtime

Owner: `airk-service::service_runtime`. The runtime admits same-user I1 control
connections and dispatches them to their native owning components. The I1
request/response formats remain owned by `airk-ipc` and Core; this contract
records the service lifetime obligations at the connection delivery boundary.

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
search contract. [Decision 61](../../../../docs/Workbench-v2/decisions.md)

## Agent hook control methods

Agent hook methods preserve their legacy control message shapes during the
Workbench v2 transition. The service returns an empty addition, no prompt
detectors, and receipt capability unavailable while I1 hook requests lack
an admitted Workbench session. The hook path performs no automatic reads,
scoring or legacy cache writes. The installed receipt route still checks the
original service image and producer boundaries.
[Workbench hook recording contract](../../../../docs/Workbench-v2/hooks-retirement.md)

## Setup exclusion at startup

Every foreground, detached, login and OS-manager entry converges on the same
startup gate before opening control state. For an installed or active setup
control root, normal startup holds the native installation lock through the
ready control listener. An admitted/prepared owner refuses startup regardless
of expiry. The exact fully published candidate may start under its completing
setup owner's lock only when the bound operation requested start, the live
I4 pair/root IDs and native image/signatures match. Other development control
roots retain their independent lifecycle. This adds no lifecycle record fields.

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
use the same I4 metadata and normal control transports.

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

The stop runs its stages in this order, each at its own bound
(`stop_budget.rs`):
1. With `local-inference`, the arbiter's shared shutdown cutoff of 30 s from
   the start of the stop (`ARBITER_SHUTDOWN`). The next two stages run
   inside it.
2. Ingress stops, and the connection drain waits up to 10 s
   (`CONNECTION_DRAIN`).
3. The selection revoke waits up to 5 s (`SELECTION_REVOKE`).
4. Dropping the state drops the supervisor. Its actor notices within one
   250 ms turn and asks every in-process owner to stop at once. An owner that
   has not exited by the supervisor's 10 s grace plus 20 s drain is
   quarantined; the owners are polled every 100 ms.

The worst case is therefore about 60.25 s with the arbiter, and 45.25 s
without it. `airk service stop|restart` (`airkctl::lifecycle::EXIT`) and
the setup drain (`setup_role::effects::EXIT`) wait 90 s for the process to
exit, the worst case with a 29 s margin. Both waits are the same constant
value.

**Closed gap (L2 M3, 22 November 2026, branch `loop/l2b-2`).**
- **Fault:** both waiters gave up after 60 s. A stop that stayed within every
  one of its own bounds could still be reported as `lifecycle_exit_unobserved`
  or `service_drain_timeout`.
- **Change:** the waits are raised to 90 s, and their messages name the
  bound. The service's stage bounds became named constants, which the stop
  path itself uses.
- **Why the stages were not overlapped:** the owners stop only when the
  supervisor is dropped, and that happens after the arbiter's settlement.
  Overlapping the stages needs a supervisor API, and the supervisor's own
  10 s and 20 s figures are private. Both changes belong to airk-supervisor,
  which is being edited for L3-10 (b). The owner figure is therefore recorded
  in `stop_budget.rs` as `OWNER_STOP`. The follow-up is for the supervisor to
  export it, so that the test reads the supervisor's constant instead.
- **Evidence:**
  `stop_budget::tests::the_worst_stop_exceeded_sixty_seconds_and_fits_the_stop_wait`
  steps an injected clock through the stages in source order. It asserts a
  worst case of 60,250 ms, which exceeds 60 s, and that both waits are equal
  and at least 20 s above that worst case. This models the bounds; it does
  not time a running service stop.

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

## Ordinary singleton Focus capture

After actual W4/A2 selection or Open-agent resolution and leasing, the Host
captures an existing typed PartitionAllowance only for canonical singleton
Search with no explicit combined subset controls. The actual selected-scope
digest, sole immutable index and original native attempt bind the allocation;
no public argument can supply them. Canonical singleton argument conversion and
validation occur before optional allocation. Qualified, enabled and explicitly
enrolled Focus readiness supplies its native profile limits. Missing or failed
optional readiness leaves the complete ordinary read unallocated.

Core owns `is_ordinary_focus`: one call/round/fanout, no Context assessment
ordinals, at most 2048 tokens, 64 candidates and 65536 receipt-metadata bytes,
intersected with original native frame capacity and exact qualified limits.
Original Search max_bytes is text-only. Actual source/envelope packing further
bounds optional metadata before scoring. Capturing preserves the original
absolute attempt identity/expiry and shared cancellation; a narrower deadline
never refreshes its parent. Existing partitions are never replaced. N greater
than one and explicit-subset routes do not infer capacity from a local view.

Search retains the same actual native source-selection delivery guard as
Answer. Grant revocation, catalog mutation, cancellation or expiry can refuse
outer delivery; no fallback result replaces a partially written native frame.
The worker checks original attempt, canonical purpose, installed selection and
immutable index before storage/backend admission. Private Focus callbacks are
refused by metadata relays. Focus-only direct reads retain their own outer
policy guard and are not skipped as combined Context children.

The focused native controls are
`test(service_runtime::tools_call::singleton_focus::tests::)` and
`test(singleton_focus_actual_outer_write_)`, with worker admission selectors in
the Host project-protocol contract. Actual model and transport qualification
remain separate from these deterministic controls.


The ignored selected vector configuration emitter serializes actual Core Vectors, InstallModel and VectorSelection drafts, plus the inspected CPU-selected MiniLM object plan/pipeline identity, before the private fixture starts. It reads no task data, runs no neural session, grants no readiness or qualification and emits only under a fresh native private artifact root. Actual service status and configured native inference must independently match that identity.

The ignored selected synthetic fixture emitter creates fresh authored sources and validates Search, Reference, Read and Answer cases against their actual native MCP types; Resources serializes Core directly. Its separate source/index identities support included/excluded composition checks. It never reads CAL/confirmation data or grants readiness, authority, model fit or quality.


Current Arbiter device control explicitly dispatches Core's eight Device
operations and ArbiterImportDevice to the native typed status3 owner. Historical
operations retain status2 and refuse configuration4 with a typed failure. No
wildcard treats a device operation as a legacy CPU operation. Ordinary service
and CPU embedding remain available when the optional CUDA runtime is absent.

## Setup fences are typed (23 November 2026, change-log entry 67)

- `connection_failure_code` maps catalog-control `CatalogAdmissionPending`
  (a catalog fence or mutation in flight at the begin side) to the existing
  retryable `catalog_connection_busy`.
- `tools_call.rs` `setup_refusal`: a selection or open backend that could
  not be set up (`selection_backing`, `resolve_selection`, `resolve_open`)
  keeps a typed pre-query transient's own code through
  `connection_failure_code`; everything else is `scoped_read_unavailable`,
  with no error text.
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

## Browser Workbench Send admission

The browser helper relay retains the ready packet and its complete
publication binding under the project grant used for Preview. Confirm
observes every selected member again through that live grant before asking
the native host to hold admission. It uses the canonical combined file
listing with one result per index so the observation remains scoped to
admitted paths. The grant nonce stays fixed across observations because it
contributes to publication authority. The native host compares both
bindings when it holds the claim. Under decision 69, a changed or unobserved
publication returns the affected indexes and their snapshot statuses. The
person can send the reviewed packet or refresh the preview. A refreshed
preview retains included evidence and reports status against its recorded
publication. The relay checks the live scope while writing. Scope or
authority changes and mismatched packets still refuse. The handoff sends
exactly the frozen attachment. Dropping a grant dispatches each worker
revocation through the native catalog control owner.
[Native Workbench admission](../../../airkctl/src/contract/CONTRACT.md#workbench-lifecycle)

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
- Every `/mcp` and JSON API request is the built-in local agent session: the
  gateway validates only that the endpoint's catalog is ready in its
  namespace (`http_backend::validate` of the open selection) and reads
  through `open_reads::response`, as `airk tools call --index/--set`
  does over the pipe.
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
