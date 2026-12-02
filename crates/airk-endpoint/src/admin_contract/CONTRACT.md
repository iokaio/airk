# Admin contract module (I3)

**Owner:** `airk-endpoint`; `airk-cli` retains a public compatibility re-export.

Owner of the I3 admin HTTP contract between the service's `/admin` plane and
the browser adapter (split plan §7; [contracts](../../../../docs/split/contracts.md)
§4, amended by §4.11 and the adopted
[security review](../../../../docs/split/security-review-i3.md)). Contract step
C5: types, pure decisions and fixtures only. Its one consumer is the Phase 5
handler [`admin_plane`](../../../airk-https/src/admin_plane/CONTRACT.md).

## Proposed local trust under decision 20

The scoped calls and helper relay below are implemented for review.
The legacy interface remains active until its callers move. The scoped
event stream still needs its registered provider.

- Accept the actual loopback listener only. For a listener port other than
  80, require exactly one `Host` of `127.0.0.1:<port>` or
  `localhost:<port>` with the actual port. Port 80 also accepts the
  portless spelling. Derive the canonical HTTP Origin from the accepted
  Host name and actual port, omitting the default port. Names and ports
  use their exact canonical spelling. Refuse other names, wrong ports,
  duplicates, forwarded authority, and non-origin-form targets.
- Static shell, redirects and named assets accept GET with no Origin or
  exactly the derived Origin. Every API call and event subscription
  accepts POST with exactly that Origin and existing JSON bounds.
  Apply the same rule to non-browser HTTP clients. Refuse any present
  foreign, null, joined or repeated Origin. Refuse OPTIONS and upgrades.
  Fetch Metadata, credentials and user-agent strings grant no authority.
- Require verified same-account native peer proof for every served
  route. Require the retained process proof on Workbench shells,
  operations and subscriptions. Refuse unavailable or mismatched proof
  with `admin_peer_refused` before a launcher or provider lookup.
  Preserve `admin_host_refused` and `admin_origin_refused`.
- Route project shells to
  `/admin/spaces/<space>/{workbench,manage}/<view>`, with closed screen and
  typed optional record or conversation segments. A project space is the
  canonical catalog `QueryProjectId`. The explicit `service` space owns
  installation-wide Admin screens under `manage`. Root navigation
  redirects to its picker. Shell navigation embeds no project data and
  triggers no native operation.
- Keep `POST /admin/api/v1/call/<operation>` and
  `POST /admin/api/v1/events` as the service-space paths. Add
  `POST /admin/api/v1/spaces/<space>/call/<operation>` and
  `POST /admin/api/v1/spaces/<space>/events` for explicitly scoped work.
  The service-space event path keeps the existing management body.
  The scoped event path admits the closed Workbench wrapper in a
  catalog project. Preserve mixed cursor and start-at refusal.
  The scoped draft operation relays a generated `WorkbenchPrepareTurn`
  to the registered helper. That helper owns freeze and retains the
  preview. The page obtains the checked selection observation with
  `workbench.scope` and submits `BrowserPrepareTurn` to
  `workbench.prepare_turn`. Return `BrowserPreview` with its prepared
  display and click ID. Confirm a Send with `BrowserConfirmTurn` at the
  scoped `workbench.admission.claim` operation. Return
  `BrowserTurnConfirmation`. Claim-by-preview and Send travel in order
  on the native helper connection. The private packet stays there.
  `workbench.turn.read` and `workbench.turn.stop` take `BrowserTurnAddress`.
- Retire `/admin/launch`, exchange, logout, bootstrap and renewal
  routes. Browser cookies, CSRF and page credentials create no
  authority. Remove their browser-only DTOs and refusal/session-expiry
  shapes once the replacement vectors pass. Keep typed project,
  selection, event and mutation-recovery identities. They have exact
  native scope and resource custody. No ID authenticates a browser.

The retained Rust cases must pin both Host aliases and cross-alias
refusals, wrong ports and suffixes, missing Origin for static and API
paths, foreign/duplicate/null Origin, missing peer proof, service/project
event separation and the retired paths. Browser and non-browser HTTP
requests with the same facts must produce the same admission result.
[Design and deletion inventory](../../../../docs/Workbench-v2/local-trust.md)

### Browser record disclosure under decision 21

Apply titles-only projection to every browser list, search result and
ordinary record view. The allowlisted record summary contains existence,
class, title, status, owner, citations and locators, with their native IDs
and revisions. Full text, excerpts and text-derived previews are absent.
Derive the caller at ingress. HTTP A2 reads use the Admin web caller,
and the wire accepts no caller or disclosure override. The MCP setting
cannot change the browser summary projection.

The sole saved-text exception is
`POST /admin/api/v1/spaces/<project>/call/workbench.record.details`. Its
closed JSON body is `{index_id,ref:{class,id}}` using the native index ID and
`WorkReadRef`. Apply the scoped Workbench POST rules above, including one
matching Host and exact Origin, same-account proof and a retained
process observation. Recheck the named project, its current member index,
admitted roots and record visibility and retention. Use the canonical
`ReadWorkResult` Detail response with no followed record bodies and null
continuation under the existing native byte bound. Refuse arrays, cursors,
trace, unknown fields and caller-supplied disclosure before native read.
An unavailable or out-of-scope record yields no text. Return details
with `no-store`.

Browser UI invokes this operation once when the user explicitly opens
that record's checkbox-style expander. Admission authenticates the
connection. The contract does not infer a human click from the header
or body. The HTTP allowlist excludes every policy mutation, including
decision 8 disclosure and child-limit or caution settings, on both
service and project paths and through generic or reviewed wrappers.
Only the separately authenticated native owner channel may update them.
[Disclosure design and checks](../../../../docs/Workbench-v2/local-trust.md#browser-record-disclosure)

## Interface

- **Constants**: envelope schema `airk-admin/1`, cookie `airk_admin` (`HttpOnly; SameSite=Strict; Path=/`; local trust plan C dropped the `__Host-` prefix and `Secure` for plain-HTTP loopback, since Safari keeps no `Secure` cookie on `http://127.0.0.1`; cookies are not port-scoped, so another local HTTP service on 127.0.0.1 could read or overwrite it, which `HttpOnly` and the server-side session binding limit), origin and launch URL `http://127.0.0.1:<port>`,
  header `x-airk-csrf`, 256-bit secrets as 43-character canonical base64url,
  code TTL 60 s, session idle 30 min / absolute 12 h / ≤ 16, bodies ≤ 1 KiB
  (exchange) and ≤ 64 KiB, responses ≤ 32 MiB, streams ≤ 2 per session and
  ≤ 16 total, 256 events / 1 MiB buffer, 120 s per stream.
- **Routes** (`route`): an allowlist on raw target bytes. Every target starting
  with `/admin` is the admin plane; only `[A-Za-z0-9/._-]` can match; exact
  routes plus `/admin/assets/<name>` and `/admin/api/v1/call/<operation>`.
  Anything else under the plane is 404; a target that is not origin-form is
  never admin-routed.
- **Admission** (`admit(&RequestFacts, Option<&SessionFacts>) -> Admission`):
  plane, Host (403), route (404), `Upgrade` (400), `OPTIONS` (403) and method
  (405), then `Origin`, Fetch Metadata and same-user peer proof (403), bearer
  (401 `admin_bearer_refused`), session and token (one uniform 401
  `admin_session_invalid`), content type (400) and declared size (413).
  Static GETs need no session or peer proof; `/admin/launch` alone also accepts
  `Sec-Fetch-Site: cross-site` (H1 redirect file). The exchange ignores
  presented cookies (M2). Only `call` renews the idle timer (L4).
- **Peer proof** (`peer_proof`): pure decision over the Windows SID, Linux
  `/proc/net/tcp` uid or macOS own-socket observation; missing → unavailable.
- **Launch exchange** (`decode_exchange`, `exchange`, `launch_url`): fragment
  delivery; every code failure is the same 401 `admin_launch_code_invalid`.
- **Cookies** (`admin_cookies`, `session_cookie`, `CLEAR_SESSION_COOKIE`,
  `bearer_plane_cookie`): exact-name counting; the bearer plane refuses only
  that name (403 `cookie_on_bearer_plane`, after its existing checks).
- **Headers** (`response_headers`): CSP with Trusted Types and
  `form-action 'none'`, `nosniff`, `no-referrer`, `X-Frame-Options: DENY`,
  COOP/CORP, Permissions-Policy, `no-store` except digest-named assets; no
  CORS header. Bare 400/431 from hyper are the only non-envelope bodies (L5).
- **Envelopes** (`Envelope`, `SuccessEnvelope`, `FailureEnvelope`,
  `StreamLine`, `AdminCode`, `ErrorClass`): status by class; native refusals
  keep their code with class `refused`. The reviewed unknown-outcome codes
  validate only as nonretryable `unavailable` failures (503).
- **Operation table** (`OperationRow`, `RequestKeyRule`, `KeyMode`,
  `Confirmation`, `NeverOverHttp`, `validate_table`): row schema and table
  rules; the reviewed table is the fixture. Since U98 (contracts §4.3b) a row
  may name where its request identity lives (`generate` or `review`), and
  every destructive row names its confirmation target.
  - Table rules: paths are 1–4 lowercase segments; `generate` is not allowed
    on an `operation_digest` row; `review` is allowed only on `read` and
    `operation_digest` rows; `confirmation` is present exactly on destructive
    rows.
- **Reviewed calls** (`ReviewedCall`, U98): the body of a review-mode or
  destructive call, `{method, review?, confirm_text?}`. The success envelope's
  optional `review` names the session-held identity; codes
  `admin_review_unknown` and `admin_confirmation_mismatch` (400). Limits:
  `MAX_CONFIRM_TEXT_BYTES` 256, `MAX_REVIEWS_PER_SESSION` 32.
- **Receipt-only recovery** (R04, contracts §4.4.1; narrow user-approved D8
  exception, 13 November 2026): `FailureEnvelope.review` is optional, canonical
  32-hex and allowed only on an unknown, nonretryable `unavailable` failure.
  It is not successful completion and introduces no failure `request` field.
  `recovery_receipt` names only the policy-resume and split-recovery receipt
  pairs pinned by the independent fixture. The handler must bind a retained
  identity to that matching read, session and service lifetime; never mutation,
  another receipt or replay. Reserve custody before effects within the existing
  32 reviews; `admin_review_capacity` is 409/`refused`, nonretryable when custody
  cannot be reserved. Handler custody and UI consumers land separately.

## Workbench I3 additions (draft for WB-1E)

The legacy events POST body is exactly `EventStreamRequest {cursor?}`.
It keeps its current opaque cursor, resync reasons, limits and encoding.
The same endpoint accepts a separate closed `WorkbenchEventStreamRequest
{workbench}` wrapper with its own NDJSON lines. Its subscription is either
`{scope,cursor}` with a non-null cursor or `{scope,start_at?}` for an
initial observation. Setting both fields refuses `admin_malformed_request`
before any native read. Unknown fields and mixed legacy and Workbench
shapes receive the same refusal.

The page bootstrap is `POST /admin/api/v1/workbench/bootstrap`. The
versioned page renewal is `POST /admin/api/v1/workbench/renew`. Both
require existing Admin session, same-human peer, origin and anti-forgery
admission. Renewal also requires the separate `x-airk-workbench-page`
credential. Keep this header and the `bootstrap` and `page_credential`
body fields in the redaction lists. The bootstrap response is an
authenticated secret channel. Credentials never enter URLs, browser
history or Referer.
[Admin transport and I2 projection](../../../airk-https/src/admin_plane/CONTRACT.md#workbench-events-draft-for-wb-1e)

## Invariants

- **Legacy management events (§5.1):** the legacy POST body is
  `EventStreamRequest {cursor?}`. Its opaque cursor is retained in the current
  session and service, with at most the existing 256 event positions retained
  per session. Unknown/evicted cursor positions resynchronize; they never
  invent history. Poll the existing canonical `Events` with no project filter,
  page limit 32 (the owning native maximum), following `next` before `tail`.
  Poll every 1,000 ms, matching the existing I2 observer interval. Preserve full
  content-free native ServiceEvent values. Overflow, native gap, changed native
  namespace, session expiry and session end have distinct StreamResync values;
  emit Closing at termination. Existing 2/session, 16/service, 256-event/1-MiB
  queue and 120-second stream limits remain unchanged. Delivery does not extend
  session idle lifetime. Stream cancellation releases its reservation.
  The separate Workbench wrapper refuses mixed `cursor` and `start_at`
  with `admin_malformed_request` before native dispatch.
- **Admin request rates:** exchange admits at most the existing 8-code
  capacity per existing 60-second
  launch-code lifetime, counting attempts before body/secret work. Other Admin
  work uses a separate 16-active-request budget derived from session capacity.
  The public evidence plane has no new rate or admission policy.

- **R17 preparation, before effects:** a non-journaled keyed mutation's
  ordinary body prepares and validates its immutable native method and returns
  `MutationPreparation` in the success result; it sends no mutation. The client
  retains that acknowledgment before submitting `PreparedMutationCall` to the
  same operation. The opaque handle is bound to the exact operation, native
  method and original key in the current cookie/service lifetime. Submit
  atomically claims it once; concurrent/repeated submits never redispatch.
  `RecoverMutationCall` at that same operation observes the cached known answer
  or calls only the matching native receipt read with the original identity.
  A missing receipt is not permission to replay. Lifecycle has no canonical
  receipt and remains honestly unknown after a lost response. Preparation and
  uncertain custody share the existing 32-review budget, cannot be evicted,
  and end on logout, expiry, eviction or service restart. Foreign, expired,
  changed-operation and body-rebinding handles refuse before native dispatch.
  This applies only to effectful generate-mode rows. Journaled
  Enqueue/ConfigureProject keep their native journal flow; reviewed rows,
  natural mutations and preview/read rows keep their existing admission.
  Known native reply caching is limited to 65,536 actual encoded bytes per
  slot (at most 32 MiB across 32 slots × 16 sessions). Larger ordinary replies
  are delivered in full; custody retains the original immutable method/key
  without the reply body. Subsequent submission without a cached reply returns
  nonretryable `admin_prepared_reply_unavailable`; recovery still uses only the
  actual matching receipt, or reports that same honest unavailability.
  Explicit same-operation `AcknowledgedMutationCall {acknowledged}` is sent
  only after retaining the full known final outcome. Ready/Submitted/Unknown
  custody cannot be acknowledged. Known refusal releases its slot; known
  success becomes evictable receipt-only custody with its original mapping
  valid until actual eviction. Review release/eviction removes the paired
  preparation/cache. At most 32 content-free acknowledgment tombstones retain
  operation/token binding for safe lost-ack reply retries. Server knowledge
  alone never releases custody; an acknowledgment never replays a mutation.

- Leaf module: only serde, serde_json and schemars. It must not import any
  other module of this crate.
- Secrets (code, cookie, token) never appear in `Debug`; `RequestFacts` has no
  `Debug`. Redaction lists cover `authorization`, `cookie`, `x-airk-csrf` and
  the exchange fields `code` and `csrf` (L9).
- Decisions take injected observations and an injected clock; no I/O.
- Contract values change only with a reviewed fixture change. Fixture
  expectations are written by hand in the generator, never computed by it.
- R04's independently authored `fixtures/split/i3/native_outcomes.json` pins
  unknown native outcomes as nonretryable `unavailable` failures, busy as a
  refusal, and accepted/completed controls. Native bodies retain all evidence
  except the existing session-owned caller/key redaction. The HTTPS adapter
  repair consumes these cases separately. The user-approved failure-handle
  exception in contracts §4.4.1 changes no persisted state or other wire plane.
- Absent recovery handles keep existing failure bytes. Recovery reservations
  share the existing review budget and lifetime; this contract does not
  authorize evicting an outstanding recovery identity to send another mutation.

## Fixtures

`fixtures/split/i3/{admission_cases,launch_exchange,headers,envelopes,admin_operations}.json`,
generated by `python fixtures/split/i3/admission_cases.py [--check]`.
The I3 schema includes Core's `AgentEvidence` type. An A2-scoped
`search.call` returns the canonical combined agent-code result as its
ordinary tool result, including its member failures and location pointers.
[Combined agent evidence](../../../airk-core/src/combined_reads/CONTRACT.md#workbench-agent-code-evidence)

`packages/contracts-gen/i3.schema.json` is pinned by
`admin_contract_schema_matches_the_checked_in_copy` (rewritten only with
`AIRK_WRITE_CONTRACT_SCHEMA=1`); `python scripts/dev/contract_types.py i3
--check|--write` renders `i3.ts` beside it.
`fixtures/split/i3/recovery_reviews.json` independently pins initial receipt
applicability, capacity and unknown-code semantics; it is not derived from the
implementation under test.
`fixtures/split/i3/mutation_preparation.json` independently pins the R17
preparation/submit/recovery wire and refusal semantics.

## T0

```console
python fixtures/split/i3/admission_cases.py --check
cargo test -p airk-endpoint --lib admin_contract --locked
python scripts/dev/contract_types.py i3 --check
```

Each Cargo selection must report nonzero selected tests. Record selected test
identities and outcomes; compatibility re-exports do not include dependency
unit tests. Platform-only cases require their native host.

## Optional Arbiter management (2026-11-14)

The additive management rows are arbiter.status/initialize/configure/provision/cancel/remove/recover. Their canonical body is `{ "arbiter": { "request": <Rust ManagementRequest> } }`, matched exhaustively on request.operation. Status is read-only; other rows are naturally revision-fenced mutations. Remove affects only optional private model assets, never indexed sources. Owner pipe or authenticated Admin session plus CSRF applies. Dispatch rechecks the pure admission callback at the configuration CAS or before accepting a background native job; the accepted job subsequently owns its ServiceLease/configuration/cancellation authority. ArbiterApplication and ArbiterNextRead remain native owner-pipe internals and never receive HTTP routes. No browser field creates worker scope or model qualification.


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

## Final-plan D04 manual setup projection

The existing read-only `agents.endpoint` operation retains the complete native
`AgentEndpoint` result, including Core-generated `manual` entries beside the
checked descriptor. Each entry carries client, scope, file, format and exact
mergeable text. Paths are project-relative until a folder is selected; the
browser must display the native path/text and never generate JSON or TOML.
`AgentManualEntry` and `AgentConfigRefusal` are additional shared Core roots in
the generated I3 schema. This changes no operation, admission, persisted
endpoint digest or source authority.


## D08 additive current device management

The current typed rows arbiter.status, arbiter.initialize, arbiter.configure,
arbiter.migrate, arbiter.provision, arbiter.cancel, arbiter.remove and arbiter.recover match only their exact
ManagementRequest operation inside the original Arbiter wrapper. StatusDevice is
read-only; other rows retain owner-pipe or authenticated Admin+CSRF mutation
authority, natural revision/digest fencing and original nonreplayable outcomes.
They carry complete native configuration/4 and Status/3; all precision, selected
execution, availability, reason and candidate-refusal facts survive unchanged.
Old rows keep their original CPU configuration/3 and Status/2 semantics.
The generated Core Arbiter document owns these DTOs; I3 does not invent a second
status shape. Native evidence, source and offline-import operations remain
forbidden over HTTP. No device status field is an execution capability.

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
