# Admin plane module (Phase 5)

**Owner:** `airk-https`; the service injects its dispatch and authority hooks.

The service's `/admin` handler (split plan §7.1–7.3; [contracts](../../../../docs/split/contracts.md)
§2.7 (A1, A2) and §4 (I3) as amended by §4.3a, §4.11 and the adopted
[security review](../../../../docs/split/security-review-i3.md)). Every
admission, exchange, cookie, header and envelope decision is
[`admin_contract`](../../../airk-endpoint/src/admin_contract/CONTRACT.md)'s; this module supplies the
observations and carries out the admitted route.

## Proposed local trust under decision 20

The scoped routes, transport admission, record projection and browser
helper relay are implemented for review. The predecessor routes remain
served while the browser still uses them. The scoped event stream still
needs its registered provider.

Supply the actual listener Host and Origin facts and the same-account
peer proof to the I3 decision for every served route. Apply the retained
process refusal before any Workbench helper, event, or source lookup.
A desktop opener or terminal HTTP client uses the same admission as a
browser. Serve a bookmarkable project shell after admission. Resolve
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
incarnation, project and its typed audience or operation. Cursor mapping
may be evicted within resource limits. An unknown mutation outcome still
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
cannot use the helper by supplying its IDs.

Remove browser launch, session and page-lease custody only as their
callers move to this path. Keep the private native Admin channel, its
existing I1/I2 wire, deadlines, request custody and canonical dispatch.
The browser cannot enter that private slot or use it as admission.
[I3 admission proposal](../../../airk-endpoint/src/admin_contract/CONTRACT.md#proposed-local-trust-under-decision-20)
· [Design and deletion inventory](../../../../docs/Workbench-v2/local-trust.md)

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
[Disclosure design and checks](../../../../docs/Workbench-v2/local-trust.md#browser-record-disclosure)

## Interface

Applicability review (§5.1): the reviewed table has 95 rows, of which 90 admit
Admin (46 reads, 40 mutations, 4 destructive calls); counted from
`fixtures/split/i3/admin_operations.json` on 28 November 2026, after
`agents.settings` and `agents.settings_apply` were added for the agent
assistance settings (`airk-core/src/agent_assist/CONTRACT.md` A14). The
earlier figures (85, 79, 49, 26) had not followed later rows. Every admitted method
names a native ControlMethod or one of the two approved mappings below.
Destructive rows remain catalog.apply, catalog.split_apply,
recovery.plan_execute and storage.purge with their owning confirmation rules.
The five deliberately non-Admin rows remain indexes.watch_state,
indexes.resolve, explorer.handoff, evidence.native_read_scoped and
requests.prepare (local trust plan B removed agents.connection_defaults). Search/trust capability hooks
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
  answers `not_yet_served`.
- `with_selection_authority(SelectionAuthority)`: the scoped-read
  admission gate's side of an A2 grant (selection authority spec §3.1,
  §3.3), injected by `service_runtime` when the catalog gate exists:
  `register` (`NativeCatalogAdmission::register_selection`) and `revoke`
  (`revoke_selection`, then `RevokeScope` to each affected worker on a
  blocking thread). Without it a grant holds no read authority.
- `AdminPlane::end()`: service end; every session ends and every grant's
  nonce is revoked.
  Native call admission can capture a private in-memory `SessionPermit` after
  validating actual cookie/CSRF facts and renewing idle lifetime once. Its
  pure live-bit/expiry check takes no mutex, so canonical actor/worker gates
  can recheck it without reversing the secrets-to-catalog lock order. Logout,
  expiry observation, eviction and owner drop invalidate every cloned permit;
  no permit extends the session's absolute expiry. Full session purging still
  runs through SecretsGuard so A2 revocation occurs after the secrets lock.
- `AdminPlane::launch_code(port)`: A1, served only on the owner pipe in
  `service_runtime::connection` (`admin_listener_unavailable` without a
  listener).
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

## Owned state and invariants

- Launch codes: 256 random bits (`ring::rand::SystemRandom`), unpadded
  base64url; only SHA-256 of the text is stored; TTL 60 s on the injected
  clock; ≤ 8 outstanding, oldest evicted; one atomic compare-and-remove per
  exchange attempt.
- Sessions: in memory, ≤ 16 oldest evicted, idle 30 min (renewed only by an
  admitted `call`) and absolute 12 h, bound to the service instance; cookie
  and anti-forgery token are independent 256-bit values stored as SHA-256
  and compared in constant time.
- No `Debug` on secret holders. The Admin launch and exchange use the A1
  reply, the exchange body and `Set-Cookie`. The authenticated Workbench
  bootstrap response is a separate secret channel for the one-use
  `bootstrap` and live `page_credential`. Review diagnostics redact both
  body fields and the `x-airk-workbench-page` request header.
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

- **Request identities** (`mutations`; contracts §2.4, §4.3b, U98).
  - **R17 acknowledgment before dispatch:** effectful generate-mode rows
    (except native-journaled Enqueue/ConfigureProject) first return the Rust
    `MutationPreparation` result without sending the mutation. The browser
    retains it before an explicit same-operation `{prepared: handle}` call.
    Session custody stores the immutable native method/original key and claims
    it once under the session mutex. Concurrent/repeated submits never dispatch
    again. `{recover: handle}` observes cached native evidence or calls only
    the exact policy-resume, split-recovery or retry receipt read. Missing,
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
    handler reads `RequestEpoch` and draws the caller and nonce from the OS
    random source. Before dispatch, it reserves one `secrets::Review` slot
    (at most 32 including pending/recovery custody), evicting only the oldest
    ordinary preview token when necessary. A live reservation or receipt-only
    recovery identity is never evicted. If no slot can be made available,
    `admin_review_capacity` (409/refused/nonretryable) occurs before any
    mutation is sent. Normal success converts the slot to an ordinary token;
    an ordinary no-effect refusal releases it. The handler removes the exact
    key, and the caller beside it, before serializing any result or failure.
    R18 additionally enumerates native identities through their typed record
    owners (catalog/fence/source/setup/split/lifecycle), including historical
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
  - **R04 unknown custody** (contracts §4.4.1): the approved policy-resume and
    split-recovery generated mutations retain their reserved original identity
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
    `PlanCreate`, `CatalogPolicyResume`, `Lifecycle`, `CatalogSplitRecover`). `Enqueue` and
  `ConfigureProject` are journaled as `airkctl` journals them: M5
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
- **Lifecycle (U85):** `service.stop` and `service.restart` send the keyed
  `Lifecycle` method. The answer is the complete `LifecycleAccepted`
  record (state `accepted`); the service then drains and exits, which ends
  every admin session. The service cannot start itself again: a restart is
  completed by the client that starts the service (`airkctl service start`
  or the login start-up entry), and the page needs a new launch code from
  `airkctl admin open`. No note is added to the result, which stays the
  complete native record.
- **Destructive rows** (`confirm`; U98): `catalog.apply`,
  `catalog.split_apply` and `recovery.plan_execute` are served after the typed
  confirmation; `storage.purge` (U100) after typing the location's path as
  the inventory lists it.
  - The handler reads the target's current display name through `Dispatch`
    and compares `confirm_text` (≤ 256 bytes) exactly. A mismatch, a missing
    text, or a target the read no longer finds is 400
    `admin_confirmation_mismatch`, and nothing is sent.
  - Targets:
    - `catalog.apply`:
      - `delete_project`, `remove_membership`: the index set's name;
      - `retire_index`, `change_index_policy`, `begin_index_source_change`:
        the index name;
      - `delete_context`: the id;
      - every other catalog operation needs no text.
    - `catalog.split_apply`: the original index's name.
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
## Workbench events (draft for WB-1E)

The browser Workbench is served by the service. Its event adapter extends
`POST /admin/api/v1/events` and uses the existing bounded NDJSON body. The
legacy `{cursor?}` request keeps its existing management stream. Advertise
Workbench support only when the negotiated operation and owner capabilities
are available. A closed
`{"workbench":{"scope": ...,"cursor"?: ...,"start_at"?: ...}}` subscribes
to one native `turn {conversation_id,click_id}` or
`trail {index_id,session_id}` scope. The subscription uses either a
non-null cursor or optional `start_at`. The closed decoder refuses a
request containing both fields before any native read. A consumer can
hold a turn and a trail subscription within the existing Admin budget.
[Native event owner](../../../airk-core/src/service_events/CONTRACT.md) ·
[Workbench decision 13](../../../../docs/Workbench-v2/decisions.md)

### Page bootstrap and admission

The explicit Workbench opener in the authenticated top-level Admin document
posts `{"kind":"prepare"}` to `/admin/api/v1/workbench/bootstrap`.
After the existing Host, origin, Fetch Metadata, same-user peer, Admin
cookie and CSRF checks, the trusted launcher hook establishes a pending
binding to the original 1C launcher and one host owner generation.
Workbench bootstrap, renewal and event requests require a retained
same-user browser process proof. A failed native process lookup or a
platform without an equivalent proof returns `admin_peer_refused`
before the launcher or page source is consulted.
Return `{kind:"prepared",bootstrap,expires_in_ms}` in a no-store JSON
response. The initiating document immediately posts
`{kind:"bind",bootstrap}` to the same endpoint, repeating the native
launch and Admin binding checks. Consume the matching ticket atomically.
A successful response contains `{kind:"bound",page_credential,owner_id,lease_ms}`.
The proof and the separate page credential each use 256 random bits.
Retain only their digests. Expire preparation within 30 seconds. Hold at
most two pending or live page bindings per Admin session and sixteen
across the service. At capacity, refuse before reserving a launcher.
Bootstrap may bind the temporary host. Agent admission remains the
separate explicit 1C Send.

Keep both secrets in that document's memory and out of URLs, fragments,
browser history, storage, cookies, Referer, host frames, diagnostics and
unredacted logs.
The same-origin exchange uses Fetch and preserves the existing CSP.
A sibling tab sharing the cookie and process cannot redeem the original
ticket or claim the bound owner. Navigation and reload have no inherited
credential. Valid Workbench requests present the bound secret in
`x-airk-workbench-page` in addition to the current Admin proof. Check the
same-human peer per existing platform policy. Invalid, expired and foreign
page authority receive the existing uniform `admin_session_invalid`
refusal before cursor or owner lookup.

The browser renews only its bound page owner generation with
`POST /admin/api/v1/workbench/renew` and the exact body
`{"schema":"airk.workbench.page-renew/1"}`. Present the live page
credential in `x-airk-workbench-page` and repeat current Admin cookie,
CSRF, origin, Fetch Metadata and peer admission. Recheck the original
Admin session and service instance, exact live page generation and host
liveness before extending that lease. The server derives the target from
credential custody. The request carries no owner selector. On success the
Admin result is `{schema:"airk.workbench.page-renew/1",owner_id,lease_ms}`
with `lease_ms:30000` from this accepted renewal. An I2 `renew_owner`
frame, W1 lease body, unknown field or version is
`admin_malformed_request`. A W1 lease supplied in place of the live page
credential is `admin_session_invalid`. Expired leases cannot be revived.
Renewal extends neither the Admin idle lifetime nor another page's lease.

Event reads and replay do not renew the 30-second page lease or Admin
idle time. Logout, expiry, owner loss and service replacement invalidate
credentials independently of subscriber progress. Observing 1C host
death revokes that page's lease and frees its capacity at the next
page-capacity check. The macOS socket observer still requires native qualification before claiming a supported
browser journey.

### Delivery and recovery

The opaque 32-lowercase-hex cursor names one completed line's checkpoint
or event position. Retain at most the existing 256 cursor positions per
Admin session across its streams. Bind each to the service instance,
session, page-owner generation, exact scope, current native grant and
native position. Check all bindings before use. Unknown, foreign,
wrong-scope and evicted cursors have the same `cursor_unavailable`
outcome. An invalid page remains an authentication failure even with
a valid old cursor.

| Line | Contract |
| --- | --- |
| `event {cursor,event}` | One complete native Workbench event. The event is `{kind:"owner",event}` with the validated 1C frame and original cursor, or `{kind:"trail",notice}` with the content-free 1D notice. |
| `checkpoint {cursor,snapshot}` | A current native position. A turn snapshot is `{kind:"turn",turn}` with the complete 1C turn. A trail snapshot is `{kind:"trail",through_sequence}` from the admitted 1D read. |
| `resync {reason}` | Discloses overflow, unavailable/foreign cursor, native gap, lost scope or owner, ended or expired session, or service replacement. It carries no cursor and names no foreign scope. |
| `closing {}` | Last line when the connection can still deliver it. Normal 120-second rollover closes without a resync. Socket loss can appear as plain EOF. |

Without a cursor, `start_at` defaults to `retained`. Replay the bounded
native retained suffix only when its requested coverage is known. If the
prefix or an unread range is unavailable, emit `native_gap` then close.
An explicit `start_at:"current"` obtains a checkpoint at the current
authorized native snapshot, then follows its live tail. Keep the preceding
gap visible when displaying the new snapshot. A valid cursor replays
strictly after its native position. Retain only the last fully parsed and
applied cursor in the client. Repeated delivery after a lost read can be
deduplicated by the original owner cursor or by scoped durable trail sequence.

Use the same 32-row native pages, 1,000 ms poll interval, 2 streams per
session and 16 globally, 256 lines or 1 MiB per subscriber queue, and
120-second subscription limit. Bound encoded bytes including the newline.
The subscriber never blocks a producer. On overflow keep the already
queued authorized prefix, then emit `overflow` and close. Register no
cursor for a line that cannot enter the queue. Revocation takes precedence
over overflow. On scope, session, page or service loss, discard queued
private lines before any further body emission and end with the relevant
resync and closing if the connection can deliver them. Release reservation
on body end or drop. Plain EOF proves neither source settlement nor delivery
of a final line.

Turn phase, terminal outcome, uncertainty and Stop settlement come from
the native host. A terminal turn event can precede process drain and does not
close the subscription. An interrupted stream resumes only observation of
the original scope while its authority is live. After replacement, fresh
authorization can read eligible durable trail evidence, and the old owner's
unconfirmed outcome remains unknown unless reconciled by a retained witness.
Opening, retrying, reconnecting and consuming a stream or checkpoint never
start a CLI, send or resend a click, relay a permission or resume vendor work.
Only named owner commands under the 1C contract have those effects.
Replayed permission requests are historical observations until the original
host confirms they remain pending. The original owner validates scope,
option and liveness again on a separate permission response.

### I2 projection and implementation dependencies

The VS Code UI uses `airkctl` only. The amended I2 owner contract
specifies `trail_read`, its scoped cursor and gap, and exactly which
fields remain when comparing I2 and I3. Deliver the same native notice,
owner event and turn snapshot through both surfaces. Retain their native
identities and state. A foreign cursor, old owner or ended session
cannot act as a fallback.
[I2 projection and parity](../../../airkctl/src/contract/CONTRACT.md#scoped-trail-read-and-i3-parity)

The transport takes a verified browser launcher through
`AdminPlane::with_workbench_launcher`. The launcher proves the original
native launcher identity from the accepted connection and supplies the
read-only source for that exact owner generation. The native owner must
observe the supplied monotonic `WorkbenchPageLease` through renewal and
revocation. The page source independently rechecks peer, host liveness,
selection and 1D privacy. These synchronous checks cannot block or call
back into Admin.

The resident service requires a production launcher before it admits
these routes. The committed 1C owner must attach that launcher, adopt the
shared turn types and expose the bounded read. The 1D owner supplies an
authorized read with a retained boundary and privacy-change signal.
Neither Workbench audience enters the management event log or MCP.
Qualify production browser/I2 parity after those provider integrations.
[1C lifecycle](../../../airkctl/src/workbench/CONTRACT.md) ·
[I2 contract](../../../airkctl/src/contract/CONTRACT.md) ·
[1D owner](../../../airk-store/src/service/workbench_records/CONTRACT.md) ·
[Semantic cases](../../../../fixtures/split/i3/workbench_event_cases.json)

### Superseded helper-initiated launch proposal

Decision 20 supersedes this launch-code proposal. The section is retained
with its review vectors until the replacement and its deletion evidence
are reviewed. It adds no live route, capability or wire shape.

1. The user runs `airkctl workbench open` (`airk workbench open` after the
   rename). That temporary process is the browser helper and 1C host. It
   opens the private native connection to the resident service. Both ends
   verify the live same-user peer. The service observes the exact retained
   connection and the helper's process identity. The helper allocates its
   owner ID on that connection. That ID is the page owner generation and
   the exact host `hello.owner_id` used by the admission claim.
2. The service reserves a slot and returns a fresh 256-bit single-use
   launch credential over that connection. Only its digest is stored.
   Bind the launch to the service instance, retained connection, native
   process identity and owner generation. Each owner generation can
   receive one reservation and one launch. Its monotonic deadline is 30
   seconds from issuance. Exchange and Bind share that deadline. A
   pending launch counts toward the 16-owner service limit. Apply the
   existing two-owner limit when attaching to an Admin session. Release
   pending capacity on cancellation, EOF, expiry or an authenticated
   launch that cannot attach. A mismatched request leaves the intended
   helper and its reservation alone.
3. The helper opens the Workbench document at a fixed service URL. The
   proposed launch exchange is a same-origin Fetch POST from that
   top-level document to `/admin/api/v1/workbench/launch`. Its closed JSON
   body is `{"schema":"airk.workbench.browser-launch/1","launch":"…"}`.
   Use the existing A1 Host, Origin, Fetch Metadata, same-user peer,
   rate and body bounds. After validating and consuming the launch
   against the matching live helper, mint an Admin session if the
   document lacks a live Admin cookie. When reusing a live session,
   issue a separate CSRF proof bound to this page reservation. Bound
   these proofs by the page cap and keep existing session proofs, A2
   grants and sibling page credentials valid. The page proof cannot
   authorize a generic Admin mutation. Return the no-store JSON
   result `{kind:"prepared",bootstrap,expires_in_ms,csrf}`. A matching
   live record can issue one response. Repeated, foreign, expired or
   replaced launches receive `admin_launch_code_invalid` without
   identifying the helper.
4. The same document immediately submits the existing
   `{kind:"bind",bootstrap}` to the bootstrap endpoint using the Admin
   session and its issued CSRF proof. Bind consumes the bootstrap and
   returns the page credential and the already-started helper's
   `owner_id`. It rechecks the original bound browser process, the exact
   native connection, the original owner generation and the launch
   deadline. The live 30-second page lease starts at Bind. A page cannot
   create a helper with `{kind:"prepare"}`. A regular Admin page without
   a paired helper can use search and records. Agent chat shows the
   `airkctl workbench open` command.

The A1 pattern here is private native issuance followed by an authenticated
browser exchange. The current `airkctl admin open` uses a redirect document
and a launch-code fragment. That delivery mechanism cannot carry a Workbench
launch credential. The Workbench navigation URL contains only the fixed
`/admin/workbench` route and the verified service origin. Launch,
bootstrap and page credentials, the owner selector, claim and packet
are excluded from all URL components. If delivery is unavailable, the
helper cancels its pending launch and the site keeps agent chat unavailable.

A platform delivery adapter must deliver the launch credential to the
specific top-level document before exchange. It must prove that a sibling
tab sharing the browser process or Admin state cannot obtain the credential.
Opening the fixed URL by itself cannot establish that authority. Selecting
and qualifying the delivery adapter is an open security review item. Keep
agent chat unavailable on each platform or browser until that work passes. Do not use
navigation form submission with a persisted POST body, browser storage,
a shared cookie or an origin-policy exception as the credential channel.
The launch, bootstrap and page credential remain excluded from history,
Referer, diagnostic capture and logs. They are redacted in their approved
body or header channels. Existing Admin opener isolation and CSP apply.

The helper owns every agent process and its OS job or process group. The
service relays requests and observations on the retained private connection
and has no process-start, job-ownership or kill authority for the helper or
agent tree. The helper may accept a Send only after Bind and a valid page
lease. It observes the service connection and page lease independently
of event reads. EOF, logout, service or owner replacement, or observed
browser process loss revokes authority and starts teardown. A tab that
vanishes without an observed close stops renewing and reaches the same
teardown at the 30-second lease deadline. The helper discards pending
claims, stops and drains its contained tree, and exits. A lost receipt
leaves the outcome unknown. Reopening, reconnecting and replacement issue
no automatic Send, launch transfer or permission response.

The proposed confirmation remains
`POST /admin/api/v1/call/workbench.admission.claim` with only
`conversation_id` and `click_id`. After current Admin and page checks, the
native owner fences the staged preview against the live A2 grant and sends
the private claim followed by Send to the same helper. Return the existing
uniform `admin_session_invalid` for another page's click. A changed scope
or elapsed private claim reports `workbench_packet_binding_mismatch` in
status. An already-spent click reads its retained status or reports
`unknown`. Confirmations carry no claim, packet, locator, W1 lease or W4
lease values. [Native handoff and lifecycle](../../../airkctl/src/workbench/CONTRACT.md)
· [Proposal vectors](../../../../fixtures/split/i3/workbench_browser_launch_proposal.json)

## T0

```console
cargo test -p airk-https --lib admin_plane --locked
cargo test -p airk-cli --test admin_plane --locked
```

Each Cargo selection must report nonzero selected tests. Record selected test
identities and outcomes; compatibility re-exports do not include dependency
unit tests. Platform-only cases require their native host.

## Optional Arbiter management (2026-11-14)

The additive management rows are arbiter.status/initialize/configure/provision/cancel/remove/recover. Their canonical body is `{ "arbiter": { "request": <Rust ManagementRequest> } }`, matched exhaustively on request.operation. Status is read-only; other rows are naturally revision-fenced mutations. Remove affects only optional private model assets, never indexed sources. Owner pipe or authenticated Admin session plus CSRF applies. Dispatch rechecks the pure admission callback at the configuration CAS or before accepting a background native job; the accepted job subsequently owns its ServiceLease/configuration/cancellation authority. ArbiterApplication and ArbiterNextRead remain native owner-pipe internals and never receive HTTP routes. No browser field creates worker scope or model qualification.

## Original canonical selected-read allowance

Internal SelectedRead preserves a supplied M3 ReadAttemptBudget through Admin
selection authority into the same canonical service/MCP handlers. A native
AdminCall also supplies its already-admitted original deadline and cancellation
context; intersect with the M3 parent, never refresh either allowance. Cancel,
close, expiry and session end cancel that same retained context, while producer
capacity stays charged until the real producer settles. The internal Rust
carrier adds no browser request field or HTTP timeout. Ordinary HTTP reads
without an earlier parent retain their existing canonical default.

Validated Answer ceilings are anchored through the MCP owning admission helper
before A2 scope observation. The resulting earlier deadline passes through
SelectedRead. Native Admin keeps its original Entry cancellation token while
intersecting that deadline, so admission never detaches accepted work from its
original cancellation/settlement owner. Malformed Answer arguments retain the
canonical handler's existing error envelope rather than a new Admin projection.

Final Answer policy delivery uses the shared native ReadAttemptContext guard,
registered from the Core-owned complete scalar/mixed binding extractor before
rendering. The gateway installs the service's policy factory at admission and
holds original custody through socket flush. The actual socket write poll is
inside Store policy ownership outside existing credential/read-cell/NativeGate
locks; preprobes and producer guard drops cannot substitute for that atomic cut.
An Admin request view shares the original parent/factory with A2 selected reads;
its native counterpart keeps the same context after the final chunk is built
until the owner-pipe writer has completed that chunk.


## Independent Focus and Context stages (2026-11-15)

The Rust-owned configuration/3 and Status/2 expose independently enabled Focus
and Context. Configure, Cancel and Recover bind an explicit stage. Provision and
Remove derive the stage from the exact profile or original native cleanup
receipt; no client stage substitutes for that identity. Initialization is an
explicit management mutation fenced by the retained legacy configuration digest.
It creates only new disabled v3 state while preserving old consent and assets.
It is never an implicit status/read action or automatic migration.

The `arbiter.initialize` row has the same owner-pipe or authenticated Admin+CSRF
authority as other optional model management; its typed request is Core
ManagementRequest::Initialize. Native ArbiterApplication, ArbiterNextRead,
ArbiterContextAction, ArbiterFocusApplication and ArbiterFocusRank are forbidden
over HTTP. No stage control grants native source scope, model qualification or
permission to download assets on an ordinary read. Existing outcome custody,
unknown/nonreplayable effects and dispatch/liveness rechecks remain mandatory.


## D08 additive device management dispatch

Exact device operation rows are generated by the maintained I3 operation-table
source and matched against Core ManagementRequest, including ConfigureDevice's
complete native configuration with independent precision preference. The gateway
returns complete ArbiterDevice Status/3 and classifies its actual native outcome
without projecting it into legacy CPU Status/2. Existing status/configure rows
retain CPU-only semantics. Existing Admin authentication, CSRF, dispatch liveness,
mutation revision/digest checks and unknown/nonreplayable outcome custody remain
mandatory. Device fields create neither source/compute authority nor new native
work budgets, retries or settlement evidence.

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
