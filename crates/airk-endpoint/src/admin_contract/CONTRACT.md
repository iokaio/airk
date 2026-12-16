# Admin contract module (I3)

**Owner:** `airk-endpoint`; `airk-cli` retains a public compatibility re-export.

Owner of the I3 admin HTTP contract between the service's `/admin` plane and
the browser adapter (split plan §7; [contracts](../../../../docs/split/contracts.md)
§4, amended by §4.11 and the adopted
[security review](../../../../docs/split/security-review-i3.md)). Contract step
C5: types, pure decisions and fixtures only. Its one consumer is the Phase 5
handler [`admin_plane`](../../../airk-https/src/admin_plane/CONTRACT.md).

## Service exit diagnostics

The existing owner-wide `service.health` result may carry the Core `PreviousServiceExit` in its native observation. `logs.recent` carries the resident log record unchanged. The Core type defines the instance, last retained log time, optional PID, and optional verified Windows exit status. Existing inputs and admission rules apply.

## Service management bookmarks

Decision 67 adds `/admin/spaces/service/manage/records` and `/admin/spaces/service/manage/scoring` to the shell allowlist. Both use the existing shell admission and credential rules. The Records page lists catalog projects and links to the selected project's records screen. The Local scoring page reads the existing installation status and links to the project’s Local scoring details. The corresponding project path uses `/workbench/records` or `/workbench/search`. [Decision 67](../../../../docs/campaigns/workbench-v2/decisions.md)

## Browser Workbench addresses

Decision 109 defines the rail under `/admin/spaces/<project>`, where
`<project>` is a canonical project ID.

| Rail entry | Path after the project | Destination |
| --- | --- | --- |
| Search | `/workbench/search` | Workbench view |
| Evidence | `/workbench/evidence` | Workbench view |
| Context | `/workbench/context` | Workbench view |
| Activity | `/workbench/activity` | Workbench view |
| Records | `/workbench/records` | Workbench view |
| Management | `/manage/overview` | Existing project Management link |
| Help | `/manage/help` | Existing project Help link |

Existing Search, Compose and Records addresses still open their respective
Workbench shells. Compose remains at `/workbench/compose` outside the rail.
Compose and Records alone accept an optional canonical Workbench ID in one
additional path segment. Workbench views require project space and exact
lowercase paths. Unknown views and extra segments are refused. Query strings
and fragments carry no scope identifiers or draft text.

The native roster is emitted through the I3 schema to
`packages/contracts-gen/i3.routes.ts` for the browser parser. Workbench views
keep the existing retained-peer requirement. [Decision 109](../../../../docs/campaigns/workbench-v2/decisions.md)

## Installed Workbench clients

`POST /admin/api/v1/call/workbench.client_inventory` accepts only an empty JSON
object after the standard same-account and browser credential checks. The
installation-wide read returns the complete passive `WorkbenchClientInventory`
owned by Core. It reports an adapter ID and resolved executable for each
detected Workbench client, including clients with unverified sign-in or edit
capability. The operation has no project, request key or mutation authority.

## Index status

`POST /admin/api/v1/call/indexes.status` accepts only the `IndexStatusRequest`
object `{"index_id": "idx_<32 hex>"}` after the standard same-account and
browser credential checks. Unknown fields and other shapes are refused as
malformed. The request names no namespace, catalog revision, tool, arguments
or selection; the handler derives them. The operation row is admin-only with
`admin_local_read` authorization, no request key and no mutation authority.
The reply is the native `airk_status` tool result for that one index, as
`airk index status --index` returns it. The user decided on 6 December 2026
that the Admin Indexes page shows readiness, file count and semantic status;
this request type and its row are that contract change. The serving rules are
in the [admin plane contract](../../../airk-https/src/admin_plane/CONTRACT.md).

## Service scoring status

`POST /admin/api/v1/call/workbench.scoring_status` accepts the empty
`ScoringStatusRequest` object after the loopback Host, exact Origin,
same-account peer and standard JSON admission checks. This
installation-wide management read requires the browser cookie or a valid
Bearer credential under decision 25. A successful I3 envelope retains the native
`WorkbenchScoring` result with its `WorkbenchScoringStatus` payload.
The operation row uses `admin_local_read` authorization. The response reports the built-in model, revision, file verification, scorer availability and both effective settings. Changes to either setting use the authenticated private owner channel under decisions 21 and 74. [Workbench decisions](../../../../docs/campaigns/workbench-v2/decisions.md)

**Decision 86, amended 9 December 2026.** In `airk.workbench.scoring-status/3`, the required nullable `availability` reports `verified` when the scorer has an active CPU session and `null` when idle. The route, backend, vendor, detail and fallback fields are removed. Scored Search reports `eligible_count` and optional `scored_query_tokens`. A shortened position carries `scored_passage_tokens`. Scored Screen context reports `eligible_count`, optional `truncated` items and optional `scored_query_tokens`. The resource configuration accepts only its documented concurrency, preset, thread, memory and I/O fields. [Decision 86](../../../../docs/campaigns/workbench-v2/decisions.md)

## Local trust under decision 20

Decision 25 adds browser HTTP credentials to the transport checks below. Project turn subscriptions observe
the helper registered to that project. Browser durable trail streaming
remains unavailable until its record provider is admitted.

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
  If `Sec-Fetch-Site` is present, require one `same-origin` value on API
  POSTs or one `same-origin` or `none` value for navigation and assets.
  Every `/admin/api/v1/*` request also requires one `X-AIRK-Request: 1`.
- Require verified same-account native peer proof for every served
  route. Require the retained process proof on scoped Workbench shells,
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
  display and click ID. Under decision 56, the ready outcome includes the
  exact post-redaction `attachment_utf8` taken from the frozen request.
  The receipt binds its UTF-8 length and SHA-256. Only the current ready
  draft exposes these bytes. Blocked outcomes and saved-record projections
  retain their existing contracts. Confirm a Send with `BrowserConfirmTurn` at the
  scoped `workbench.admission.claim` operation. Return
  `BrowserTurnConfirmation`. Claim-by-preview and Send travel in order
  on the native helper connection. The private packet stays there.
  `workbench.turn.read` and `workbench.turn.stop` take `BrowserTurnAddress`.
  `workbench.permission.decide` takes `BrowserPermissionDecision` on the
  project path and returns `BrowserPermissionOutcome` after a host
  delivery witness. The stable native refusal codes and the accepted
  same-account risk are defined by the Admin plane.
  [Browser permission answers](../../../airk-https/src/admin_plane/CONTRACT.md#browser-permission-answers-under-decision-24)
- The project-scoped `workbench.feedback` operation uses the Rust
  `BrowserFeedbackRequest` and `BrowserFeedbackResult` schemas. The service
  selects the private helper registered for the project in the route. The
  service-wide path has no feedback operation. The four closed actions are
  `form`, `prepare`, `request_review` and `status`. The last two accept only
  the original helper generation and review ID. Unknown fields and actions
  fail admission. The native semantic fixture is
  [browser_feedback_cases.json](../../../../fixtures/split/i3/browser_feedback_cases.json).
- `workbench.result.export` accepts a retained export request on the service
  or project call path. It uses the same API credential, Host, Origin and
  retained same-account peer checks as other Workbench calls. Its 8 MiB body
  allowance applies to this operation alone. The Core projector uses only
  the captured pages supplied in the request. Rendering grants no authority
  to retrieve a page or mutate a record.
  [Retained export contract](../../../airk-core/src/WORKBENCH-EXPORT.md)
- Admitted requests carry a valid `airk_local` cookie or `Authorization: Bearer`.
  Only Bearer can issue a launch proof at `POST /admin/api/v1/launch`.
  Its closed request is `{ "target": "<shell path>" }` and its closed 200
  response is `{ "proof": "<64 lowercase hex>" }`. `GET /admin/enter?l=<proof>`
  consumes the proof once and returns 303 to the stored clean path. Both
  responses use `Cache-Control: no-store` and `Referrer-Policy: no-referrer`.
  Failed browser navigation shows a 401 static page with `airk open` or the
  exact bookmark command. API failures use the I3 refusal envelope.
  Under decision 142, `POST /admin/api/v1/session/logout` accepts only
  the browser cookie with the ordinary Admin POST admission checks. It
  takes no parameters or body and returns 204 with the cookie expired.
  The retired `/admin/launch`, `/admin/api/v1/session`, bootstrap, and renewal routes return 404.
  Keep typed project,
  selection, event and mutation-recovery identities. They have exact
  native scope and resource custody. No ID authenticates a browser.

The retained Rust cases must pin both Host aliases and cross-alias
refusals, wrong ports and suffixes, missing Origin for static and API
paths, foreign/duplicate/null Origin, missing peer proof, service/project
event separation and the retired paths. Browser and non-browser HTTP
requests with the same facts must produce the same admission result.
[Design and deletion inventory](../../../../docs/campaigns/workbench-v2/local-trust.md)

### Browser record disclosure under decision 21

Apply titles-only projection to every browser list, search result and
ordinary record view. The allowlisted record summary contains existence,
class, title, status, owner, citations and locators, with their native IDs
and revisions. A found row of the project record list also has its save time,
`saved_at_ms` (decision 156). A titles-only record
view does not have it. Full text, excerpts and text-derived previews are absent.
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
[Disclosure design and checks](../../../../docs/campaigns/workbench-v2/local-trust.md#browser-record-disclosure)

## Interface

- **Wire and limits**. `airk-admin/1` envelopes, 64 KiB request bodies,
  two streams per space and sixteen per service, 256 lines or 1 MiB queued,
  and a 120-second stream duration.
- **Admission**. `local::route` selects the closed browser routes.
  `local::admit_transport` checks target form, Host, Origin and same-account
  proof. Browser calls carry no session authority. The surviving MCP
  compatibility check still refuses the old exact cookie name on that plane.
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
  `recovery_receipt` names only the policy-resume receipt pair pinned by the
  independent fixture. The handler must bind a retained
  identity to that matching read, session and service lifetime; never mutation,
  another receipt or replay. Reserve custody before effects within the existing
  32 reviews; `admin_review_capacity` is 409/`refused`, nonretryable when custody
  cannot be reserved. Handler custody and UI consumers land separately.

## Workbench I3 events

The legacy events POST body is exactly `EventStreamRequest {cursor?}`.
It keeps its current opaque cursor, resync reasons, limits and encoding.
The project event endpoint accepts a separate closed `WorkbenchEventStreamRequest
{workbench}` wrapper with its own NDJSON lines. Its subscription is either
`{scope,cursor}` with a non-null cursor or `{scope,start_at?}` for an
initial observation. Setting both fields refuses `admin_malformed_request`
before any native read. Unknown fields and mixed legacy and Workbench
shapes receive the same refusal.

The Workbench wrapper is served at
`POST /admin/api/v1/spaces/<project-id>/events`. It also requires a retained
same-account browser process proof. Old bootstrap and renewal paths are
absent from the route table. The private I2 owner protocol keeps its own
deadlines.
[Admin delivery](../../../airk-https/src/admin_plane/CONTRACT.md#workbench-events)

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
  method and original key in the service-space or private native custody lifetime. Submit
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
- Secret-bearing headers and entry URLs stay outside service logs and receipts. The entry exchange issues only a derived browser cookie.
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
`launch_exchange.json` records the historical A1 exchange. Decision 20
retired it. The active browser admission expectations are in the
Rust-owned `local_trust_cases.json`. Decision 109's route and admission
expectations are in the Rust-owned `workbench_route_cases.json`.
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

## Workspace defaults

Service-wide Admin exposes `scope.defaults` with `{ "workspace_scope_defaults": {} }`
and `scope.default` with `{ "workspace_scope_default": <WorkspaceScopeDefaultRequest> }`.
The latter replaces or clears whole-index and set selections for the supplied
absolute folders. Both use the canonical native store and return the complete
`workspace_scope_defaults` result with the ordered IDs and applied timestamp
for every entry. The request and result are Rust-owned I3 schema roots.

## Final-plan D04 manual setup projection

The existing read-only `agents.endpoint` operation retains the complete native
`AgentEndpoint` result, including Core-generated `manual` entries beside the
checked descriptor. Each entry carries client, scope, file, format and exact
mergeable text. Paths are project-relative until a folder is selected; the
browser must display the native path/text and never generate JSON or TOML.
`AgentManualEntry` and `AgentConfigRefusal` are additional shared Core roots in
the generated I3 schema. This changes no operation, admission, persisted
endpoint digest or source authority.

## Workbench writes

### Workbench agent profiles

The selected project's user-started helper owns `workbench.permission.review`, `workbench.permission.update`, `workbench.skills.list` and `workbench.skills.change`. Requests carry a closed agent ID and mutations carry the reviewed revision. A skill mutation also names one release skill and one of install, update or remove. The helper supplies the physical target and affected readers. Browser callers cannot provide file paths, stub bytes, executable arguments or arbitrary settings keys. Recovering a previous version uses the local owner command. [Native admission and mappings](../../../airkctl/src/workbench/CONTRACT.md)

A browser permission update must supply the helper's single-use `action_token` for the same agent and reviewed revision. Replaced, consumed and missing tokens refuse the action. Skill mutation results use the Rust-owned `SkillMutationResult`: either a complete inventory or `{skill_error}` holding the native code, detail, uncertainty and recovery locations. A known skill refusal keeps the helper connected.

### Project dispositions

Under decisions 57 and 58, `workbench.record.disposition` is a project-only retained-peer call. It uses the project write route's session and CSRF checks. Its closed Rust request carries the catalog selection, owning index, stable note ID, and exactly one of save, reopen or read detail. The browser cannot provide a window lease. Saved receipts carry the repository's qualified references. Reopen returns availability per citation. Only an explicit detail request returns one record's saved text (decision 21).

A scoped turn read may include decision 62's recording_address. The index_id and session_id name only the registration associated with the returned click. The browser uses the ordinary project-scoped trail_query at outline disclosure and verifies its scope, index, session and turn before presenting a witness. No recorded details are added to the turn snapshot.

## Shared agent catalog

The schema's agent_catalog value contains the Core agent rows for Windows,
Linux and macOS. Its generated i3.agent-catalog.ts is available to Admin
and the extension before the service starts. The live inventory response
contains the current platform's rows and local search evidence. The static
value has neither installed executable paths nor search folders.
[Agent inventory contract](../../../airk-core/src/workbench_owner/CONTRACT.md)
