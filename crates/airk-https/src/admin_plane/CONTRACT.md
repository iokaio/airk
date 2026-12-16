# Admin plane module (Phase 5)

**Owner:** `airk-https`; the service injects its dispatch and authority hooks.

The service's `/admin` handler (split plan §7.1–7.3; [contracts](../../../../docs/split/contracts.md)
§2.7 (A1, A2) and §4 (I3) as amended by §4.3a, §4.11 and the adopted
[security review](../../../../docs/split/security-review-i3.md)). Every
admission, header and envelope decision is
[`admin_contract`](../../../airk-endpoint/src/admin_contract/CONTRACT.md)'s; this module supplies the
observations and carries out the admitted route.

## Local trust under decision 20

Browser HTTP requires a credential under decision 25 in addition to local peer admission. Native Admin uses its independent slot proofs.

`POST /admin/api/v1/launch` uses Bearer and the ordinary Admin API checks.
It keys a bounded in-memory grant by the SHA-256 digest of the proof and
holds the requested shell path for 60 seconds.
`GET /admin/enter?l=<proof>` consumes that grant, sets a host-only HMAC cookie
with `HttpOnly; SameSite=Strict; Path=/admin; Max-Age=34560000`, and returns
303 to the stored path. Rotation invalidates the cookie and pending grants.
The page at that path can be opened with a valid cookie across service restarts.
Missing or invalid credentials on shell navigation return a static 401 page.
Under decision 142, the admitted browser-only `POST /admin/api/v1/session/logout`
takes no query or body and returns 204 with the same cookie name, scope and
attributes and `Max-Age=0`. Refusals set no cookie. The handler changes no
server state and leaves Bearer access, MCP, other profiles and running
work intact. Repeating the request with a still-valid cookie only repeats the
expiry header.

The
registered helper supplies project-scoped turn observations. Browser durable
trail observations still need an admitted record provider.

Supply the actual listener Host and Origin facts and the same-account
peer proof to the I3 decision for every served route. Apply the retained
process refusal before any Workbench helper, event, or source lookup.
The desktop opener requests a proof over a separate verified, same-account
loopback connection. `Sec-Fetch-Site` values other than `same-origin` and
`none` are refused on both HTTP planes. Admin API POSTs also refuse `none`. `/mcp` and `/api/v1/tools*` require
`ConnectionPeer::proof()` and return `403 peer_refused` when proof is absent
or foreign. Both send `X-Frame-Options: DENY` and
`Cross-Origin-Resource-Policy: same-origin`. Serve a bookmarkable project shell after admission. Resolve
its project in the catalog on the scoped request and show unknown,
missing or unindexed state without selecting another project or
triggering work. Present roots and complete catalog metadata are
`catalogued`. The canonical scoped read supplies indexed publication and
readiness evidence.

Replace the HTTP cookie-held A2 grant with a native scope derived from
the requested project and explicit selection, checked at the current
catalog revision. Hold native read scope through delivery and retain
the current root, revision, privacy, budgets and refusal semantics.
Bind browser cursor and reviewed mutation custody to the service
incarnation, project and its typed audience or operation. The project
evidence endpoint retains the exact native grant of a bounded issued
cursor. A continuation is reauthorized against the current catalog and its
explicit selection before reusing that grant. Eviction releases the grant,
and a cursor with no retained grant receives the native refusal. An unknown mutation outcome still
goes only to observation or its matching receipt read. A public handle
does not authorize an HTTP request. Scope and custody do not follow
a tab, cookie, or elapsed login timer.

A user-started helper registers one authenticated connection and
`hello.owner_id` per project. Use the matching live registration for
reads, Send and Stop. Relay the project's draft to that helper using the
generated `WorkbenchPrepareTurn` owner frame with verified A2 scope.
The helper's `Host::preview` freezes through Core, retains the preview
and returns `TurnPrepared`. Relay the preview to the page. On click-only
confirmation, recheck A2 and send the private claim-by-preview frame
`WorkbenchAdmissionControl::Prepared` followed by Send on the retained
connection. The claim and leases stay on the native side. Two project tabs observe the same
owner. Closing a tab releases its stream. The helper owns and drains
its agent jobs on Stop, helper exit or private connection loss. Service
replacement and helper EOF invalidate that registration and its private
event cursor domain. A reconnect only observes, and another project
cannot use the helper by supplying its IDs. When the browser receives a
resync reason, it marks the transcript gap and shows the reason. An explicit
turn-status check may open a new observation stream and deduplicates retained
events by their sequence. Recovery does not reissue Send, Stop or a permission answer.

The retired page credentials and leases remain historical. Keep the private native Admin channel, its
existing I1/I2 wire, deadlines, request custody and canonical dispatch.
A browser UsageDocument enters the same service handler directly under the
original HTTP read context. Its result retains the standard native Admin
projection. The I2 bridge carries its original request deadline into the
I1 open, call and every continuation read. A paged document keeps that
single deadline across the outer exchange and continuation requests.
The browser cannot enter that private slot or use it as admission.
[I3 admission proposal](../../../airk-endpoint/src/admin_contract/CONTRACT.md#local-trust-under-decision-20)
· [Design and deletion inventory](../../../../docs/campaigns/workbench-v2/local-trust.md)

### Browser feedback review

`POST /admin/api/v1/spaces/<project>/call/workbench.feedback` uses the existing
browser admission and retained project helper. A form read returns report kinds
and labels from the native form. Prepare takes the helper generation, report
kind, title, ordered field values and a diagnostics opt-in. It returns the
native public notice, destination, exact filtered title and body, findings and
review ID. The browser shows those fields before enabling Submit. A finding
requires another preview after editing.

Submit sends `request_review` with the generation and ID. Only the helper can
accept the separate foreground console confirmation. Status reads return
pending or the detached native outcome. A confirmed missing or signed-out
GitHub CLI can return handoff links derived from the pinned native tracker.
The browser offers those links and copying as separate user actions. No HTTP
action accepts confirmation, executable paths, credential data or repositories.

## Browser permission answers under decision 24

The user accepts that a same-account program, including the agent, can
submit a browser permission answer. Apply the normal project-scoped I3
POST admission with the exact Host and Origin, same-account socket peer
and retained process proof. These checks establish local admission.

`POST /admin/api/v1/spaces/<project>/call/workbench.permission.decide`
takes a closed object with `owner_generation`, `conversation_id`,
`click_id`, `permission_id` and `choice_id`. Use the live helper
registered for the URL's project and require its generation and an
admitted conversation and click to match. Relay a single generated
`DecidePermission` owner request on that retained connection. The host
owns the pending permission, the offered options, expiry and the
one-answer transition shared with the VS Code and terminal owners.

Return `permission_relayed` with the matching permission ID after the
host confirms delivery through the adapter writer. A missing, replaced
or foreign helper or turn, or an expired, stopped, already answered or
unknown permission, returns `workbench_permission_stale` without
disclosing the offer. A current permission with an unoffered option
returns `workbench_permission_choice_refused`. If delivery cannot be
confirmed, report `workbench_permission_relay_unavailable` and observe
the original turn. A disconnect, reconnect, stream replay or lost
response cannot synthesize or retry an answer. The browser sends the
request only from an explicit option activation and never auto-approves.
[Host permission contract](../../../airkctl/src/workbench/CONTRACT.md#turn-and-approval)

### Workbench passage display

The browser displays an admitted passage search response and its coverage when the native result is ready. It reads optional source outlines separately against the same publication. If an outline is unavailable, the browser keeps the passage and reports the outline status. A view, scope, or session change discards a pending outline response. [Decision 69](../../../../docs/campaigns/workbench-v2/decisions.md)

### Browser record disclosure and owner policy under decision 21

Tag selected reads explicitly when their transport admits them. Set the
Admin web caller in the HTTP adapter, carry it in `SelectedRead`, and
pass it into `tools_call::selection_read` from
`service_runtime::admin_selection_reader`. Propagate the caller to
both single-index and combined reads. Remove the reported implicit
`Caller::Owner` selection. Mark verified native I1/I2 owner calls at
their own ingress, including private native Admin. Neither a shared A2
scope nor a client-family label confers owner-private disclosure.
Browser lists, A2 search results, record streams and ordinary record views
release only the allowed title and locator metadata.

Route `workbench.record.details` through the same admitted, exact project
and member-index scope as other Workbench reads. Its closed I3 body names
one saved record by class and ID. Use the canonical record reader and
a native projection scoped to that one Detail operation under the Admin
web caller. Recheck current scope and retention at delivery. Return
only that record's permitted saved text and excerpts, with no trace,
sibling body, or continuation. Keep the existing byte ceiling and
typed unavailable outcomes. Detail requests are created by the explicit
record expander. Loads and reconnects only read titles.

Exclude all policy writes from HTTP dispatch, including via reviewed
preparations, submissions, generic setting changes or recovery wrappers.
Native execution independently requires the authenticated owner channel
at the policy effect boundary. This covers the decision 8 MCP disclosure
setting, child limit and caution acceptance. Preserve the private
CLI/I2 full-text projection and MCP's existing decision 8 projection.
[Disclosure design and checks](../../../../docs/campaigns/workbench-v2/local-trust.md#browser-record-disclosure)

### Admin Records and Local scoring

The service bookmarks `manage/records` and `manage/scoring` serve the ordinary authenticated shell under the same loopback, peer and origin admission as the other Manage pages. Opening Records reads only service health and the project catalog. Local scoring adds the existing scoring-status read. Project links open the selected records view or the built-in scoring details in Workbench Search. [Decision 67](../../../../docs/campaigns/workbench-v2/decisions.md)

### Browser scoring status

The authenticated service-management `workbench.scoring_status` call forwards
only the fixed native Status request after I3 admission. Its successful
result preserves the full `airk.workbench.scoring-status/3` observation, including the model and revision, file verification, both enabled flags, target and ordinary retrieval. Scoring runs on CPU on every platform. The body accepts an empty JSON object.

## Interface

The reviewed operation table has 76 rows. Admin admits 73 of them, including
44 reads, 26 mutations and three destructive calls, as counted from
`fixtures/split/i3/admin_operations.json` on 13 December 2026. Agent
settings use `agents.settings` and `agents.settings_apply`
(`airk-core/src/agent_assist/CONTRACT.md` A14). Every admitted method
names a native ControlMethod or one of the approved mappings below.
Destructive rows remain catalog.apply,
recovery.plan_execute and storage.purge with their owning confirmation rules.
The three pipe or CLI operations outside Admin are indexes.resolve,
evidence.native_read_scoped and requests.prepare. The read
indexes.watch_state joined Admin on 13 December 2026
([contracts §4.3d](../../../../docs/split/contracts.md#43d-amendment-decision-124-13-december-2026-watch-state-in-admin)),
with the same admission as indexes.progress. Search/trust capability hooks
retain honest unavailable behavior when their native owner is absent; the
resident service supplies those hooks. This static applicability review and
injected-handler tests do not qualify every operation through a live listener
or establish read transport parity.

The Usage/Help pilot's [Rust-emitted semantic cases](../../../../fixtures/split/ui_pilot/README.md)
retain full I3 handler envelopes alongside I2 output. Read success retains the
complete native response in `result`; native Usage failure retains it in
`error.native`. Authentication remains native-held. Forbidden request fields and
browser project selection for Help are refused as whole packets before dispatch.
Injected-dispatch handler evidence does not establish live-listener qualification.

- `AdminPlane::new(dispatch, instance)` / `with_sources(…, clock, random)`:
  one per service instance, held by `service_runtime::State`. `Dispatch` is
  injected by `service_runtime` (its own control endpoint through
  `request_for_instance`), so this module never names `service_runtime`
  and adds no module cycle.
- `with_scope_check(ScopeCheck)`: the A2 catalog check, injected by
  `service_runtime` (`service_runtime::scope_grant::check`, the same check
  W4 uses, run on a blocking thread). Without it `search.select_scope`
  answers `not_yet_served`. A2 takes the exact, nonempty index roster.
  Browser Search expands a set-only choice from the readable memberships in
  its revision-bound catalog pages and submits that roster. A stale page
  returns `catalog_revision_changed` and asks the user to reload sources.
- `with_selection_authority(SelectionAuthority)`: the scoped-read
  admission gate's side of an A2 grant (selection authority spec §3.1,
  §3.3), injected by `service_runtime` when the catalog gate exists:
  `register` (`NativeCatalogAdmission::register_selection`) and `revoke`
  (`revoke_selection`, then `RevokeScope` to each affected worker on a
  blocking thread). Without it a grant holds no read authority.
- `AdminPlane::end()`: service end; every session ends and every grant's
  nonce is revoked.
  Native call admission can capture a private in-memory `SessionPermit` after
  validating the native slot and proof and renewing idle lifetime once. Its
  pure live-bit/expiry check takes no mutex, so canonical actor/worker gates
  can recheck it without reversing the secrets-to-catalog lock order. Logout,
  expiry observation, eviction and owner drop invalidate every cloned permit;
  no permit extends the session's absolute expiry. Full session purging still
  runs through SecretsGuard so A2 revocation occurs after the secrets lock.
- `AdminPlane::handle(request, peer, port, draining)`: called by
  `http_gateway::Gateway::handle_on_connection` for every origin-form target
  `admin_contract::route` places in the admin plane, before the bearer
  dispatch. `/mcp` and `/api/v1` keep their admission; they only add
  `cookie_on_bearer_plane` after their Host and `Origin` checks.
- `ConnectionPeer`: the TCP 4-tuple and its cached same-user proof, attached
  to each request by the gateway's accept loop. Observers (H1): Windows
  `GetExtendedTcpTable` owning PID + token SID; Linux `/proc/net/tcp` uid;
  macOS the client socket (local = peer, foreign = listener) found among the
  TCP sockets of the service's effective uid (`proc_listpids(PROC_UID_ONLY)`,
  `proc_pidinfo(PROC_PIDLISTFDS)`, `proc_pidfdinfo(PROC_PIDFDSOCKETINFO)`,
  bounded scan). On macOS a missing match is `Unavailable`, never
  `OtherUser`; either way the API answers `admin_peer_refused`.
- `refusal(code)`: an envelope refusal for the gateway.

## Owner-wide exit diagnostics

The authenticated `service.health` operation returns the native Health observation with its optional `previous_exit` diagnostic unchanged. `logs.recent` and Jobs and logs use the same native diagnostic ring as the CLI. The previous-exit entry is owner-wide and cannot be returned from a project-scoped log request.

## Project diagnostics

`logs.project_recent` takes the Rust-owned ScopedLogs body. The Admin plane
on I2 uses the authenticated slot's current A2 reference. The browser uses the
project-space route, which resolves the binding against that project's live
index memberships. Both paths retain the original grant and issue on the
transport's request context before the ring read. HTTP holds its temporary
selection through the socket flush. The HTTP and native owner-pipe writers
recheck the original live selection at each write, including buffered and
final native chunks. An intervening revocation or catalog change stops
delivery. The installation-wide browser route cannot grant this read.

A native Retry refusal keeps its full native object and populates the existing
error envelope's retryability and positive retry delay. Transport loss keeps
its own unknown retry state. Row 57 approval is recorded in the native service
runtime contract.

## Owned state and invariants

- Browser review, preparation and recovery custody is bound to the service
  space and service incarnation. Project subscriptions have separate bounded
  cursor tables. Neither is a browser authentication session.
- Private native Admin slots retain the independent proofs, 30-minute idle
  and 12-hour absolute bounds, eviction and service-replacement revocation.
  Only the native owner transport supplies those proofs.
- The operation table is `fixtures/split/i3/admin_operations.json`, read with
  `include_str!` and validated once by `validate_table`; a row is served only
  when its surfaces list `admin`, the body names the row's `method` (or the
  method its mapping names, below), and no never-over-HTTP item names it.
  Calls go through the injected `Dispatch` to this service's own control
  endpoint, never a second handler.
- **Mapping of table methods that name no `ControlMethod`**
  (`operations::MAPPINGS`, reviewed by
  `rows_without_a_control_method_follow_the_reviewed_mapping`; contracts
  §4.3a):

  | Row | Table `method` | Served by |
  |---|---|---|
  | `logs.export` | `LogsExport` | `Logs` |
  | `workbench.client_inventory` | `WorkbenchClientInventory` | the local roster handler (`Served::ClientInventory`); the generic call path refuses it as malformed |
  | `indexes.status` | `IndexStatus` | the plane's own handler (`Served::Local`) |

  A `Served::Local` row has its own route and a Rust-owned typed request. Its
  body is never a `ControlMethod`, so the generic call path, including the
  private native owner transport, answers 400 `admin_malformed_request`.

- **Workspace defaults** (`scope.defaults` and `scope.default`) are service-wide
  management. The owner pipe and authenticated local Admin use the same native
  read and write as `airk scope defaults` and `airk scope default`. The result
  includes every folder, ordered whole-index and set IDs, and the applied time.
  An empty selection clears the specified folders. Project and W4 subtree
  restrictions belong to their temporary selection. The browser refreshes the
  stored document after reopening or checking an unknown outcome.
- **Request identities** (`mutations`; contracts §2.4, §4.3b, U98).
  - **R17 acknowledgment before dispatch:** effectful generate-mode rows
    (except native-journaled Enqueue/ConfigureProject) first return the Rust
    `MutationPreparation` result without sending the mutation. The browser
    retains it before an explicit same-operation `{prepared: handle}` call.
    Session custody stores the immutable native method/original key and claims
    it once under the session mutex. Concurrent/repeated submits never dispatch
    again. `{recover: handle}` observes cached native evidence or calls only
    the exact policy-resume or retry receipt read. Missing,
    expired, mismatched or still-unknown receipts remain nonretryable unknown
    outcomes with all native evidence preserved. Lifecycle, plan creation and
    journal preparation have no canonical receipt here and remain honestly
    unknown after a lost reply; status is never substituted for a receipt.
    Prepared handles are distinct from ordinary review authority, share one
    pinned slot in the existing 32-slot session budget, and end with the cookie
    or service. Known replies cache at most 65,536 encoded bytes per slot
    (32 MiB globally across 16 sessions); larger original replies are delivered
    in full, then `admin_prepared_reply_unavailable` discloses absent cached
    bytes without replay or truncation. Read previews, reviewed calls and
    natural mutations retain their existing protocol.
    Only an explicit same-operation `{acknowledged: handle}` after the client
    retains the full known final outcome releases pinned custody. Known
    refusal removes its slot; known success becomes evictable receipt-only
    custody, with the original mapping valid until actual eviction. Ready,
    Submitted and Unknown cannot be acknowledged. Every eviction/release
    removes the paired preparation/cache, keeping both maps within 32 slots;
    32 content-free acknowledgment tombstones bound safe lost-ack retries.
  - The browser never sends a request identity. Each row's reviewed
    `request_key` rule says where the caller and key live. A body that names
    a rule path is 400 `admin_malformed_request` before anything is sent.
  - **`generate`** rows: keyed mutations and the draft/preview reads. The
    handler reads `RequestEpoch` and draws a fresh nonce from the OS random
    source and a fresh caller.
    Before dispatch, it reserves one `secrets::Review` slot
    (at most 32 including pending/recovery custody), evicting only the oldest
    ordinary preview token when necessary. A live reservation or receipt-only
    recovery identity is never evicted. If no slot can be made available,
    `admin_review_capacity` (409/refused/nonretryable) occurs before any
    mutation is sent. Normal success converts the slot to an ordinary token;
    an ordinary no-effect refusal releases it. The handler removes the exact
    key, and the caller beside it, before serializing any result or failure.
    R18 additionally enumerates native identities through their typed record
    owners (catalog/fence/source/setup/lifecycle), including historical
    and other-operation keys. Exact known identities and their `request_key`
    aliases leave opaque result data; unrelated public/unknown data remains
    complete. Only a caller beside the current expected key can become review
    custody. Unexpected private transport or Admin bridge responses refuse
    `admin_internal` before public serialization.
    A selection-key-only draft retains the native reply's caller, rather than
    its unused generated caller draw.
  - **`review`** rows: apply and receipt rows. The body is a `ReviewedCall`
    `{method, review, confirm_text?}`. The handler fills the identity the
    token holds. A missing, unknown or other-session token is 400
    `admin_review_unknown`.
  - Tokens are not consumed: a repeated apply carries the same key and the
    native key idempotency answers it. An R04 receipt-only token is different:
    it restores its identity only into the approved matching receipt read,
    never another receipt or a mutation. Pending tokens are not restorable.
  - **R04 unknown custody** (contracts §4.4.1): the approved policy-resume
    generated mutation retains their reserved original identity
    on a native unknown result or double-lost native reply. The failure is
    503/unavailable/nonretryable with an optional `review` receipt-only handle;
    no successful progress is claimed. A lost reply invents no native body.
    Existing reviewed setup/Make-readable applies retain their original token.
    Other generated rows gain no recovery-handle applicability from this work.
    Request/session/service lifetime and the existing budget remain unchanged.
  - **Interruption:** an RAII reservation guard releases canceled generate/read
    work. Once mutation dispatch starts, cancellation cannot establish no
    effects, so uncertain custody stays pinned until a known response settles
    it or the session ends. No lock is held across native work. Recovery of a
    failure envelope itself lost by the browser is not established by this
    session-only contract.
  - Receipt-only handles stay receipt-only and pinned through the existing
    session lifetime, including after a receipt establishes a known outcome.
    That receipt may resolve the UI's uncertainty; it never grants mutation
    authority. Thirty-two pinned identities refuse further generated issuance
    before effects. Reclaiming settled recovery slots earlier is a follow-up;
    this correction neither increases capacity nor silently discards custody.
  - **Keyed mutation methods** (`Enqueue`, `ConfigureProject`, `Retry`,
    `PlanCreate`, `CatalogPolicyResume`, `Lifecycle`). `Enqueue` and
  `ConfigureProject` are journaled as `airk` journals them: M5
  `ClientRequestPrepare`, M7 `ClientRequestSubmit` by nonce, M8
  `ClientRequestForget` once a job is the answer (a refusal keeps the
  journal entry for `requests.submit`/`requests.forget`). The other keyed
  methods are key-idempotent in their own ledgers and are sent with their
  key. A lost reply is resent once with the same key or nonce, never a new
  one; a second loss answers 503 `service_request_outcome_unknown`
  (`retryable: false`; a journaled request stays in `requests.list`).
  Natural and digest-idempotent mutations are sent once.
- **`request` in the success envelope:** every successful mutation carries
  `request: {nonce, state}`. For keyed methods the nonce is the request
  key's nonce (M5's nonce when journaled); for `requests.submit` and
  `requests.forget` it is the named journal nonce; for the other natural and
  digest-idempotent mutations it is a server-generated nonce that names this
  admin request only (no journal entry, no key, not retryable by nonce).
  `state` is `accepted` for a job without an outcome or a
  `LifecycleAccepted`, otherwise `completed` for existing native successes.
  Refused/unknown outcomes carry no `request`. `mutations::outcome` exhaustively
  matches the typed `ControlResponse` before serialization; JSON status suffixes
  do not classify outcomes. Native catalog/source-resolution unknown variants
  and the reviewed unknown `Failure` codes are unavailable; source-change busy
  and typed refusals retain refusal semantics. Full native evidence is kept
  except the original session-owned caller/key fields, including restored
  apply/receipt identities and nested setup observations.
- **Index status (`indexes.status`; user decision of 6 December 2026, 1.9
  gate case 5.2).** The Admin Indexes page shows each index's readiness, file
  count and semantic status. `POST /admin/api/v1/call/indexes.status` takes
  the `IndexStatusRequest` `{"index_id": "idx_…"}` and nothing else.
  - The handler reads the current catalog, builds the selection
    `{namespace, expected_catalog_revision, index_ids: [index_id],
    project_ids: []}` and runs the `airk_status` tool with no arguments in
    full response mode through the injected `SelectionReader`. The service
    uses the same whole-index read as `airk index status --index <id>`.
    Membership in any set is optional and does not narrow or expand this
    selection. The plane adds, removes or renames no native result field.
  - The answer is the native `tool_result` envelope with the complete
    `airk_status` body in `structuredContent`. A "service starting" status
    (decision 84) arrives as that same success, with unknown readiness and
    null counts. A refusal keeps its native code. Admin Indexes and Search
    show the operator message when an exhausted worker circuit refuses a
    read, including the native project restart instruction.
  - The selection passes the shared W4/A2 catalog check. It is registered
    under a fresh nonce for this request only and revoked when the response
    body is dropped, as for a project `search.call`. It never reads,
    replaces or outlives a session's `search.select_scope` grant, and no
    evidence cursor is retained. The service holds a separate, request-local
    lease for the whole-index read at the Admin grant's exact revision. The
    Admin grant still guards the response delivery.
  - A catalog without a revision, a retired or unknown index and a changed
    catalog answer `scoped_read_unavailable`. A busy registry answers the
    retryable `registry_busy`. A body with any other field, a malformed id
    or a `ControlMethod` is 400 `admin_malformed_request`, before any read.
  - The row is admin-only, `admin_local_read`, read, with no request key.
    The browser page reads one index at a time, so a page of 32 indexes
    holds one of the 16 admin request slots. A current live catalog row
    supplies each status target. An index opened outside the loaded page
    can use its current catalog detail. Setup and retirement reload the
    catalog before queuing status again. Tombstones remain visible in the
    catalog and detail views without issuing a status request.
- The service Agents page reads `workbench.client_inventory` through the
  authenticated local management plane. The shared Workbench executable
  resolver supplies the roster, including installed adapters unavailable
  for turns. The read observes executable filesystem metadata only.
- **Lifecycle (U85):** `service.stop` and `service.restart` send the keyed
  `Lifecycle` method. The answer is the complete `LifecycleAccepted`
  record (state `accepted`); the service then drains and exits, which ends
  every admin session. A browser that loses the reply reports the original
  outcome as unknown and retains its original result. Health can confirm
  that the original incarnation still answers at the same address. A
  different incarnation or a health authentication refusal ends the page
  session and prompts the user to sign in with a fresh `airk open` launch.
  An external start (`airk service start` or login start-up) supplies the
  replacement service. The original outcome and preparation remain bound
  to the original incarnation. The native result keeps its complete record.
- **Destructive rows** (`confirm`; U98): `catalog.apply` and
  `recovery.plan_execute` are served after the typed
  confirmation; `storage.purge` (U100) after typing the location's path as
  the inventory lists it.
  - The handler reads the target's current display name through `Dispatch`
    and compares `confirm_text` (≤ 256 bytes) exactly. A mismatch, a missing
    text, or a target the read no longer finds is 400
    `admin_confirmation_mismatch`, and nothing is sent. When the read
    refuses the reviewed revision, the call answers with that refusal,
    `catalog_revision_changed`, because the typed name may be right.
  - Targets:
    - `catalog.apply`:
      - `delete_project`, `remove_membership`: the index set's name;
      - `retire_index`, `change_index_policy`, `begin_index_source_change`:
        the index name;
      - `delete_context`: the id;
      - every other catalog operation needs no text.
    - `recovery.plan_execute`: the first 12 hex characters of the plan id.
  - The request is then sent once, and the native digest decides whether the
    reviewed draft is current.
- **Admin read grant (A2; §4.6, U77):** `search.select_scope` sends
  `{"admin_scope_grant":{"selection":{namespace, expected_catalog_revision,
  index_ids, project_ids}}}`. The selection is checked by the shared W4/A2
  catalog check (existing indexes only, the current catalog revision, every
  index a member of a selected project; refusal `scoped_read_unavailable`),
  then stored in the calling session (`secrets::Grant`) with the service
  instance; a failed check leaves the previous grant. The answer is
  `AdminScopeGranted { scope_identity, catalog_revision, expires_at_ms }`
  (the session's current expiry). Logout, expiry, eviction and restart drop
  it; a grant of another instance is never stored or used; the grant never
  reaches the browser or the pipe.
- **A2 read authority (selection authority §3.1, §3.3, §3.7, N4):** with a
  selection authority, each stored grant draws a fresh nonce (the first 16
  bytes of one OS random draw) and carries a `SelectionScopeRef { owner:
  Admin, grant_nonce, service_instance, scope_identity, catalog_revision }`
  (`secrets::Grant::selection_ref`). The nonce is registered live with the
  gate nested inside the plane's lock (owner, then gate); a refused
  registration answers 409 `scoped_read_unavailable` and stores nothing.
  Every path that drops a grant (replacement, logout, idle or absolute
  expiry found by any session operation, eviction of the oldest session, a
  store whose session ended meanwhile, service end) records its nonce in
  `secrets::Sessions`; the plane's lock guard (`SecretsGuard`) takes those
  nonces and revokes them after the lock is released, so no drop path can
  skip its revocation. The nonce never reaches the browser, the pipe or a
  log (`SelectionScopeRef`'s `Debug` redacts it).
- **Search (`search.call`)** runs only with `selection: "unselected"` (the
  help tool, through `Dispatch`) or `"admin"`. Any other selection is 400.
  Under `"admin"`: no grant → 409 `admin_scope_not_granted`; the grant is
  rechecked against the current catalog (changed → 409
  `scoped_read_unavailable`); a current grant's read runs through the
  injected `SelectionReader` (selection authority S2): the W4 selection read
  path in process, one index or the combined facade, with the session's
  `SelectionScopeRef`, whose nonce never reaches the answer (N3). On the
  pipe, `ToolSelection::Admin` is `admin_scope_not_granted` and
  `AdminScopeGrant` is `admin_session_required`.
- Embedded assets: `crates/airk-cli/admin-assets/` files listed in its
  `manifest.json`, sealed by `build.rs` (missing or stale bytes fail the
  build); lookup by exact name only. `/admin/` and `/admin/launch` serve the
  one shell document `index.html` (M1).
- Lock order: the plane's one `Mutex` is never held across an `.await`.

## Management event delivery

- `/admin/api/v1/events` accepts the Rust `EventStreamRequest`, serves bounded
  NDJSON through the existing canonical `Events` read, and preserves complete
  native ServiceEvent data. Its opaque reconnect cursors stay session/service
  scoped. Native pages are 32 events, polled every 1,000 ms, draining `next`
  before advancing to `tail`. Existing limits are 2 streams per session,
  16 globally, 256 queued lines / 1 MiB, and 120 seconds. Stream reservations
  remain globally counted until body end/drop, including expired sessions;
  canceling a body aborts its read observer. Overflow, native gaps, namespace
  replacement, session expiry and logout/end are explicit resync reasons,
  followed by Closing. A retained-prefix gap moves to the native live tail
  after resync, without presenting incomplete retained history as complete.
  A stream does not renew session idle lifetime. Admin requests have a separate
  16-active-call admission budget (`admin_stream_limit` at capacity); session
  exchange permits 8 attempts per 60-second code lifetime before body/secret
  work (`admin_exchange_rate_limited`). These budgets never alter public-read
  plane admission.
## Workbench events

`POST /admin/api/v1/spaces/<project-id>/events` accepts the closed
Workbench wrapper after the local checks and retained process proof.
Subscriptions resolve the helper registered to that project. The surviving
turn provider relays only the native `Read` for an admitted turn address.
A replacement helper cannot reuse cursors bound to the old generation.
EOF or service shutdown discards queued private output before reporting
`owner_ended` or `service_restarted`. A reconnect remains a read.

Reuse the management stream's fixed line, byte, duration and service caps.
The per-space budget is two streams. A cursor identifies a complete
enqueued line in the matching project, scope and generation. Rejected
lines receive no usable cursor. No observation renews a lease or starts
work. I2 retains the owner-native turn and durable trail projections.
Browser durable trail streaming needs its own admitted record provider.

## T0

```console
cargo test -p airk-https --lib admin_plane --locked
cargo test -p airk-cli --test admin_plane --locked
```

Each Cargo selection must report nonzero selected tests. Record selected test
identities and outcomes; compatibility re-exports do not include dependency
unit tests. Platform-only cases require their native host.

## Original canonical selected-read allowance

Internal SelectedRead preserves a supplied M3 ReadAttemptBudget through Admin
selection authority into the same canonical service/MCP handlers. A native
AdminCall also supplies its already-admitted original deadline and cancellation
context; intersect with the M3 parent, never refresh either allowance. Cancel,
close, expiry and session end cancel that same retained context, while producer
capacity stays charged until the real producer settles. The internal Rust
carrier adds no browser request field or HTTP timeout. Ordinary HTTP reads
without an earlier parent retain their existing canonical default.

The Admin Search form offers Text, Hybrid and Semantic retrieval. A selected
read uses the same native Search operation and keeps the entire request and
reply. The original cancellation and scope authorities remain attached
through the socket write or final owner-pipe chunk.

## Connection rows removed (23 November 2026, local trust plan B, change-log entry 68)

The rows `agents.connection` (M15), `agents.ownership` (M16),
`agents.verify` (V1), `agents.revoke` (`HttpRevoke`) and
`agents.connection_defaults` (U105) were removed with the credential, and the
`credential_enrollment` never-over-HTTP item with `HttpEnroll`. The I3 table
is regenerated by `fixtures/split/i3/admission_cases.py`; the two remaining
mappings are `logs.export` and `https.trust_status`. `agents.endpoint` is
unchanged. The Admin shell's builders for the removed rows are gone and the
sealed bundle is rebuilt. The row counts in the summary above are those of the
earlier review and were not recounted here.

## Trust rows removed (23 November 2026, local trust plan C, change-log entry 71)

Loopback is plain HTTP. The rows `https.trust_status` (`HttpTrust.Inspect`,
with `with_trust_inspect`, `TrustInspect` and `Served::TrustInspect`) and
`https.rotation_status` (`HttpIssuerRotation.Status`) are removed, with the
`certificate_trust_changes` and `private_keys` never-over-HTTP items and the
`HttpIssuerRotationRefused` outcome. The one remaining mapping is
`logs.export`. The I3 table is regenerated by
`fixtures/split/i3/admission_cases.py`. The Admin origin is
`http://127.0.0.1:<port>` and the session cookie is `airk_admin`
(`HttpOnly; SameSite=Strict; Path=/`, no `__Host-`, no `Secure`); see
`admin_contract/CONTRACT.md`. The Admin shell's trust card and the CA steps of
the agent snippets are gone and the sealed bundle is rebuilt.

## Installed agent inventory

Only an explicit admitted workbench.client_inventory call initiates discovery.
The searched field is for the local Admin response. Leave it out of rendered,
copied or downloaded diagnostics and all logs. Program discovery has no
connection or sign-in side effects. The native catalog describes launch,
MCP configuration and hook capabilities and their distinct availability.
[Agent catalog and discovery](../../../airk-core/src/workbench_owner/CONTRACT.md)
