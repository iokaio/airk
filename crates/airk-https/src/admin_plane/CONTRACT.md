# Admin plane module (Phase 5)

**Owner:** `airk-https`; the service injects its dispatch and authority hooks.

The service's `/admin` handler (split plan §7.1–7.3; [contracts](../../../../docs/split/contracts.md)
§2.7 (A1, A2) and §4 (I3) as amended by §4.3a, §4.11 and the adopted
[security review](../../../../docs/split/security-review-i3.md)). Every
admission, header and envelope decision is
[`admin_contract`](../../../airk-endpoint/src/admin_contract/CONTRACT.md)'s; this module supplies the
observations and carries out the admitted route.

## Local access

A browser request needs a credential and local peer admission. Every served
route checks the actual listener Host and Origin, `Sec-Fetch-Site`, the header
`X-AIRK-Request: 1` on API calls and the same-account proof of the peer. A
value of `Sec-Fetch-Site` other than `same-origin` and `none` is refused, and
an API call also refuses `none`. `/mcp` and `/api/v1/tools*` require
`ConnectionPeer::proof()` and answer 403 `peer_refused` when it is absent or
foreign. Both send `X-Frame-Options: DENY` and
`Cross-Origin-Resource-Policy: same-origin`.

`POST /admin/api/v1/launch` uses Bearer and the ordinary API checks. It keeps
the target page for 60 seconds under the SHA-256 digest of a one-use proof.
`GET /admin/enter?l=<proof>` uses that grant once, sets the cookie
`airk_local` (`HttpOnly; SameSite=Strict; Path=/admin; Max-Age=34560000`) and
answers 303 to the page. A new access secret ends the cookie and the pending
grants. A valid cookie survives a restart of the service. A page asked for
without a credential is the static 401 page, which names the command that
opens that page. A Bearer together with any cookie is refused.

**The session.** The cookie is `<issue time in ms>.<MAC>`. The MAC is an
HMAC-SHA-256 with the access secret over the issue time and the number of
sign-outs (`browser_sessions` in the access file, `airk-ipc/CONTRACT.md`). The
service checks the session at admission and at each write of an evidence
reply: the MAC in constant time, an issue time that is not in the future, and
an age below 400 days. While the service runs, each cookie has a later issue time
than every one before it. When the clock went back, `GET /admin/enter` refuses
with `admin_stream_limit` until the clock has passed the last one or the service
starts again. The last issue time is not saved. If the clock goes back over a
restart and meets the same millisecond again, two browsers of the account share
one session: either can take an opening of the other. Neither the number nor the
issue time appears in an error, a log or a report.

**Sign-out.** `POST /admin/api/v1/session/logout` takes no body. It ends every
cookie that was issued before it, in every browser of the account, and each
evidence reply that a browser is still receiving. It leaves Bearer access, MCP
and running work alone. The number is raised in memory first and then saved:

- Saved: 204 with an expired cookie.
- Not saved, for example because the disk is full: 200 with
  `{"operation": "session.logout", "result": {"saved": false}}` and an expired
  cookie. Every session of the running service has ended all the same. After a
  restart an old cookie of another browser could work again. Until the number is
  saved, nobody enters: `GET /admin/enter` first repeats the save, and answers a
  503 page that says what to do when it fails again. Otherwise a later sign-out
  could reach the number of a cookie that was given out in between.
- The highest number is never reached. A sign-out that would need it is answered
  as not saved.
- The same request without a valid cookie only repeats a save that failed.
  When nothing is left to save, it is 401 like every other request.

**Limit.** A replaced access secret is noticed directly before the first byte of
an evidence reply, also when the socket kept that byte waiting, and by the next
request. The reply is then the session refusal. A replacement that is saved
between this look and the write counts as one after the first byte. A reply that
has already started is not cut off by the replacement. A sign-out does cut it off. A reply or a
refusal that the browser does not take ends at the deadline of its request: the
connection closes, and what it held is released.

## Pages and the opening

The shell is served at `/admin`, `/admin/workbench`,
`/admin/manage/{folders,groups,diagnostics,agents}`, `/admin/help` and
`/admin/help/<topic>`. No address carries a question, folder or path. An
address of an earlier release, `/admin/spaces` and everything below it, with
or without a query, answers 303 to `/admin/` with `no-store` and carries
nothing over, because browsers may still remember a permanent redirect to one.
A sibling such as `/admin/spaces-old` is an unknown page.

A launch with the target `/admin/workbench` may carry an `opening`: a base,
locations and a search. `enter` then answers 303 to
`/admin/workbench#open=<32 hex>`. The page takes the opening once with `POST
/admin/api/v1/session/opening`, within 60 seconds and with the session that
`enter` began. An unknown, used or expired name gives `null`. So does a name of
another session, which stays there for its own. The opening grants nothing: each read that follows is
admitted on its own.

## Evidence

`evidence.read` and `evidence.locations` carry `EvidenceRead` and
`LocationTree` to the page. This is the only loopback route on which a caller
may name a base. It needs the browser session. A Bearer, a request from another
origin, `/mcp` and `/api/v1` are refused.

- The service reads as the owner. The audience is an argument of the injected
  reader. No member of the body sets or widens it, and a body that names
  `usage_client` or `read_attempt` is 400 `admin_malformed_request`.
- `refresh` is the list form of the evidence contract, and the service checks
  each entry against its job. The old single form, an unknown member and a
  duplicate member are 400.
- One `ReadAttemptContext` covers the request, with one deadline from its
  arrival through the last write. The guard of `retain_delivery()` stays with
  the reply until its last byte. The session is checked before the first byte
  and at each write.
- If the session ends or the reader loses the folder before the first byte,
  the reply is the complete refusal `scoped_read_unavailable`. After the first
  byte the reply is cut off, and the page treats that as lost access. A new
  publication changes nothing: the reply names the one it was read from.
- A native refusal keeps its code, `retryable` and `retry_after_ms`, and the
  complete native error is in `error.native`. Closing the request cancels the
  read.

## Writes that no page can make

Policy writes of the owner stay outside HTTP dispatch, also through reviewed
preparations, submissions, setting changes and recovery wrappers. Native
execution requires the authenticated owner channel at the policy effect.

## Interface

The reviewed operation table is `fixtures/split/i3/admin_operations.json`,
which `admission_cases.py` generates. It has 77 rows. Admin admits 74 of them:
45 reads, 26 mutations and three destructive calls. The three others are
`indexes.resolve`, `evidence.native_read_scoped` and `requests.prepare`. Four
of the 74, `search.call`, `search.select_scope`, `usage.document` and
`logs.project_recent`, are served only to the private native owner session and
answer a browser `admin_operation_unknown`. T13 removes them with their last
caller. Agent settings use `agents.settings` and `agents.settings_apply`
(`airk-core/src/agent_assist/CONTRACT.md` A14). Every admitted method names a
native ControlMethod or one of the approved mappings below. Destructive rows
are `catalog.apply`, `recovery.plan_execute` and `storage.purge`, with their
own confirmation rules. The resident service supplies the injected hooks. A
hook that is absent answers an honest unavailable result. Tests with an
injected handler do not qualify an operation through a live listener.

- `AdminPlane::new(dispatch, instance)` / `with_sources(…, clock, random)`:
  one per service instance, held by `service_runtime::State`. `Dispatch` is
  injected by `service_runtime` (its own control endpoint through
  `request_for_instance`), so this module never names `service_runtime`
  and adds no module cycle.
- `with_scope_check(ScopeCheck)`: the A2 catalog check, injected by
  `service_runtime` (`service_runtime::scope_grant::check`, the same check
  W4 uses, run on a blocking thread). Without it `search.select_scope`
  answers `not_yet_served`. A2 takes the exact, nonempty index roster.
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

`logs.project_recent` takes the Rust-owned ScopedLogs body. Only the
authenticated native slot can use it, with its current A2 reference. It retains
the original grant and issue on the request context before the ring read. The
owner-pipe writer rechecks the original live selection at each write, including
buffered and final chunks. An intervening revocation or catalog change stops
delivery.
A native Retry refusal keeps its full native object and populates the existing
error envelope's retryability and positive retry delay. Transport loss keeps
its own unknown retry state. Row 57 approval is recorded in the native service
runtime contract.

## Owned state and invariants

- Browser review, preparation and recovery custody is bound to the service
  incarnation. It is no browser authentication session.
- Private native Admin slots retain the independent proofs, 30-minute idle
  and 12-hour absolute bounds, eviction and service-replacement revocation.
  Only the native owner transport supplies those proofs.
- The operation table is `fixtures/split/i3/admin_operations.json`, read with
  `include_str!` and validated once by `validate_table`; a row is served only
  when its surfaces list `admin`, the body names the row's `method` (or the
  method its mapping names, below), and no never-over-HTTP item names it.
  Calls go through the injected `Dispatch` to this service's own control
  endpoint, never a second handler. The operation table uses
  `airk.split-fixture.i3-operations/2` after removing `models.catalog`.
  The dispatcher refuses the retired operation as unknown.
- **Mapping of table methods that name no `ControlMethod`**
  (`operations::MAPPINGS`, reviewed by
  `rows_without_a_control_method_follow_the_reviewed_mapping`; contracts
  §4.3a):

  | Row | Table `method` | Served by |
  |---|---|---|
  | `logs.export` | `LogsExport` | `Logs` |
  | `workbench.client_inventory` | `WorkbenchClientInventory` | the local roster handler (`Served::ClientInventory`); the generic call path refuses it as malformed |
  | `indexes.status` | `IndexStatus` | the plane's own handler (`Served::Local`), for the page and the private native session |
  | `evidence.read` | `EvidenceRead` | the plane's own handler (`Served::Local`), for the page only |
  | `evidence.locations` | `LocationTree` | the plane's own handler (`Served::Local`), for the page only |

  A `Served::Local` row has its own route and a Rust-owned typed request. Its
  body is never a `ControlMethod`, so the generic call path answers 400
  `admin_malformed_request`.

- **Workspace defaults** (`scope.defaults` and `scope.default`) are service-wide
  management. The owner pipe and authenticated local Admin use the same native
  read and write as `airk scope defaults` and `airk scope default`. The result
  includes every folder, ordered whole-index and set IDs, and the applied time.
  An empty selection clears the specified folders. Project and W4 subtree
  restrictions belong to their temporary selection.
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
    Existing reviewed setup applies retain their original token.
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
- **Index status (`indexes.status`).** Admin shows the state and file count of
  each folder. `POST /admin/api/v1/call/indexes.status` takes
  the `IndexStatusRequest` `{"index_id": "idx_…"}` and nothing else.
  - The handler reads the current catalog, builds the selection
    `{namespace, expected_catalog_revision, index_ids: [index_id],
    project_ids: []}` and runs the `airk_status` tool with no arguments in
    full response mode through the injected `SelectionReader`. The service
    resolves the whole folder for its owner. Sharing with agents and the
    groups of the folder neither narrow nor widen this read. The plane adds,
    removes or renames no native result field.
  - The answer is the native `tool_result` envelope with the complete
    `airk_status` body in `structuredContent`. A "service starting" status
    (decision 84) arrives as that same success, with unknown readiness and
    null counts. A refusal keeps its native code.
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
    The page reads four folders at a time, each with its status, progress
    and watch state, so it holds at most 12 of the 16 admin request slots.
    A removed folder is listed without a status request.
- `workbench.client_inventory` is read through the
  authenticated local management plane. The shared Workbench executable
  resolver supplies the roster, including installed adapters unavailable
  for turns. The read observes executable filesystem metadata only.
- **Lifecycle (U85):** `service.stop` and `service.restart` send the keyed
  `Lifecycle` method. The answer is the complete `LifecycleAccepted`
  record (state `accepted`); the service then drains and exits, which ends
  every admin session. A browser that loses the reply reports the original
  outcome as unknown and retains its original result. Health can confirm
  that the original incarnation still answers at the same address. A
  different incarnation starts a new page session under the same sign-in, and
  the page reads everything again. A refused sign-in ends the page session.
  `airk open`, `airk service start` or the start at sign-in supplies the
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
      - `delete_project`: the group's name;
      - `retire_index`, `purge_index`, `change_index_policy`,
        `begin_index_source_change`: the folder's name;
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
- **Search (`search.call`)**, for the native session only, runs only with `selection: "unselected"` (the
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

The original cancellation and scope authorities of a selected read remain
attached through the final owner-pipe chunk.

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
