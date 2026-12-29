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

## Pages

`local::route` knows these pages. An address carries no question, folder,
path or ID.

| Address | Page |
| --- | --- |
| `/admin` | The page that suits the state of AIRK |
| `/admin/workbench` | Workbench |
| `/admin/manage/folders`, `groups`, `diagnostics`, `agents`, `usage` | Admin |
| `/admin/help`, `/admin/help/<topic>` | Help |

A topic is up to 96 characters of lowercase letters, digits, `.`, `_` and
`-`. Addresses are exact. A trailing slash, a query and a further segment are
unknown, except `/admin/`. An address of an earlier release, `/admin/spaces`
and everything below it, with or without a query, answers 303 to `/admin/`.

The I3 schema emits the roster to `packages/contracts-gen/i3.routes.ts` for
the browser.

## Evidence

`POST /admin/api/v1/call/evidence.read` accepts the Core `EvidenceRead`
object, and `POST /admin/api/v1/call/airk.search-expression/1` accepts Core's
parse or format request as a closed object. The versioned ID is admitted by
exact name. `POST /admin/api/v1/call/evidence.locations` accepts the Core
`LocationTree` request. Both are admin-only reads with
`admin_local_read` authorization and no request key. They need the browser
cookie. A Bearer is refused with `admin_session_invalid`. This is the only
loopback route on which a caller may name a base. The body holds no audience,
`usage_client` or `read_attempt`; one that does is
`admin_malformed_request`.

`POST /admin/api/v1/launch` may carry an `opening` for the target
`/admin/workbench`: a base, locations and a search. The page takes it once with
`POST /admin/api/v1/session/opening` and its 32-hex name. The body limit of
64 KiB applies. An opening is no permission. The rules for the session and
delivery are in the
[admin plane contract](../../../airk-https/src/admin_plane/CONTRACT.md#evidence).

## Personal skills

`POST /admin/api/v1/call/<operation>` serves four operations. Their bodies and
results are the Core types of `airk_core::personal_skills`.

| Operation | Body | Result |
| --- | --- | --- |
| `skills.list` | `SkillFolder` | `SkillInventory` |
| `skills.preview` | `SkillOperation` | `SkillReview` |
| `skills.apply` | `SkillApply` | `SkillResult` |
| `skills.compare` | `SkillCompare` | `SkillComparison` |

They are admin-only and need the browser cookie. A Bearer is refused with
`admin_session_invalid`. The three reads have `admin_local_read` authorization
and no request key. `skills.apply` is a mutation whose identity is the
`request_id` of the review. The rules for the session and the reply are in the
[admin plane contract](../../../airk-https/src/admin_plane/CONTRACT.md#personal-skills).

### Agent setup

| Operation | Request | Result |
|---|---|---|
| `agents.status` | Empty object | `AgentSetupStatus` |
| `agents.config` | `AgentSetupConfig` | `ClientConfig` |
| `agents.test` | `AgentSetupTest` | `ConnectionReport` |
| `agents.preview` | `AgentSetupPreview` | `ClientReview` |
| `agents.apply` | `AgentSetupApply` | `ClientResult` |
| `service.startup` | `StartupRead` | `StartupStatus`, with a review only when a change was requested |
| `service.startup_set` | `StartupSave` | `StartupStatus` |

The browser supplies a client and a stable default identity. The service
chooses the file and the verified address. The reviewed request is repeated
with `request_id` for a save. Startup saves change one setting at a time.
The [Admin plane](../../../airk-https/src/admin_plane/CONTRACT.md#agent-setup)
owns admission and failure handling.

## Counts of agent calls

`POST /admin/api/v1/call/usage.read` accepts only the empty object
(`AgentUsageRequest`). The result is `AgentUsage` of `airk_core::agent_usage`.
The row is admin-only with `admin_local_read` authorization and no request key.
On the listener it needs the browser cookie, and a Bearer is refused with
`admin_session_invalid`. The rules are in the
[admin plane contract](../../../airk-https/src/admin_plane/CONTRACT.md#counts-of-agent-calls).

## Index status

`POST /admin/api/v1/call/indexes.status` accepts only the `IndexStatusRequest`
object `{"index_id": "idx_<32 hex>"}` after the standard same-account and
browser credential checks. Unknown fields and other shapes are refused as
malformed. The request names no namespace, catalog revision, tool, arguments
or selection; the handler derives them. The operation row is admin-only with
`admin_local_read` authorization, no request key and no mutation authority.
The reply is the native `airk_status` tool result for that one index, as
`airk index status` returns it for the owner. The serving rules are in the
[admin plane contract](../../../airk-https/src/admin_plane/CONTRACT.md).

## Missing exclusions

`catalog.missing_exclusions` is an authenticated local Admin read. Its
`CatalogMissingExclusions` request names the index ID, catalog namespace
and expected catalog revision. The Folders and Exclusions views check up to
two folders at a time after the page appears. The first membership page
filtered to a group can carry its own report. The Groups view asks for up to
two group reports at a time. The comparison and bounds are in the
[service contract](../../../airk-service/src/service_runtime/CONTRACT.md#missing-exclusions).

The folder reply may also have `renamed` (`RenamedExclusions`), and the reply of
`catalog.source_draft` may have `folder_tracking` (`FolderTracking`) beside the
draft (Decision 210). `catalog.source_draft` and `catalog.index_setup_draft` may
have `untracked_folders` beside the draft: the excluded folders that AIRK cannot
follow, as `Location` and as `UntrackedSetupFolder`. Admin shows the warning with
each of them before Apply and asks for nothing more. The types are generated. The
group reply never has any of these fields. The fields and their limits are in the
[owner pipe contract](../../../airk-ipc/CONTRACT.md#missing-exclusions).

## Local trust

- Accept the actual loopback listener only. For a listener port other than
  80, require exactly one `Host` of `127.0.0.1:<port>` or
  `localhost:<port>` with the actual port. Port 80 also accepts the
  portless spelling. Derive the canonical HTTP Origin from the accepted
  Host name and actual port, omitting the default port. Names and ports
  use their exact canonical spelling. Refuse other names, wrong ports,
  duplicates, forwarded authority, and non-origin-form targets.
- Static shell, redirects and named assets accept GET with no Origin or
  exactly the derived Origin. API calls accept POST with exactly that Origin
  and the existing JSON bounds.
  Apply the same rule to non-browser HTTP clients. Refuse any present
  foreign, null, joined or repeated Origin. Refuse OPTIONS and upgrades.
  If `Sec-Fetch-Site` is present, require one `same-origin` value on API
  POSTs or one `same-origin` or `none` value for navigation and assets.
  Every `/admin/api/v1/*` request also requires one `X-AIRK-Request: 1`.
- Require verified same-account native peer proof for every served
  route. Refuse unavailable or mismatched proof
  with `admin_peer_refused` before a launcher or provider lookup.
  Preserve `admin_host_refused` and `admin_origin_refused`.
- API operations use `POST /admin/api/v1/call/<operation>`. An operation
  without the Admin surface answers `admin_operation_unknown`. The former
  `/admin/api/v1/events` route answers 404.
- Admitted requests carry a valid `airk_local` cookie or `Authorization: Bearer`.
  Only Bearer can issue a launch proof at `POST /admin/api/v1/launch`.
  Its closed request is `{ "target": "<page>", "opening"?: {...} }` and its closed 200
  response is `{ "proof": "<64 lowercase hex>" }`. `GET /admin/enter?l=<proof>`
  consumes the proof once and returns 303 to the stored clean path. Both
  responses use `Cache-Control: no-store` and `Referrer-Policy: no-referrer`.
  Failed browser navigation shows a 401 static page with `airk open` or the
  command that opens the page asked for. API failures use the I3 refusal envelope.
  `POST /admin/api/v1/session/logout` accepts only the browser cookie with
  the ordinary Admin POST admission checks. It takes no parameters or body
  and ends the cookies of every browser of the account. It returns 204, or
  200 with `{"saved": false}` when the service could not save the sign-out,
  each time with the cookie expired. Without a valid cookie it only repeats
  a save that failed.
  The retired `/admin/launch`, `/admin/api/v1/session`, bootstrap, and renewal routes return 404.
  Selection, event and mutation-recovery identities are typed and have exact
  native scope and custody. No ID authenticates a browser.

The retained Rust cases must pin both Host aliases and cross-alias
refusals, wrong ports and suffixes, missing Origin for static and API
paths, foreign/duplicate/null Origin, missing peer proof and the retired
paths. Browser and non-browser HTTP
requests with the same facts must produce the same admission result.
[Design and deletion inventory](../../../../docs/campaigns/workbench-v2/local-trust.md)

The HTTP allowlist excludes every policy mutation of the owner, also through
generic or reviewed wrappers. Only the separately authenticated native owner
channel may update them.

## Interface

- **Wire and limits**. `airk-admin/1` envelopes, 64 KiB request bodies,
  32 MiB response bodies and 16 active Admin requests.
- **Admission**. `local::route` selects the closed browser routes.
  `local::admit_transport` checks target form, Host, Origin and same-account
  proof. The caller checks the credential. A request with a Bearer and any
  cookie is refused.
- **Headers** (`response_headers`): CSP with Trusted Types and
  `form-action 'none'`, `nosniff`, `no-referrer`, `X-Frame-Options: DENY`,
  COOP/CORP, Permissions-Policy, `no-store` except digest-named assets; no
  CORS header. Bare 400/431 from hyper are the only non-envelope bodies (L5).
- **Envelopes** (`Envelope`, `SuccessEnvelope`, `FailureEnvelope`,
  `AdminCode`, `ErrorClass`): status by class. Native refusals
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
  A lost reviewed catalog or setup reply can be looked up using the original
  review at the corresponding receipt operation.

## Invariants

- **Admin request rates:** exchange admits at most the existing 8-code
  capacity per existing 60-second
  launch-code lifetime, counting attempts before body/secret work. Other Admin
  work uses a separate 16-active-request budget derived from session capacity.
  The public evidence plane has no new rate or admission policy.

- **R17 preparation, before effects:** a non-journaled keyed mutation's
  ordinary body prepares and validates its immutable native method and returns
  `MutationPreparation` contains only `preparation` in the result. The client
  retains that acknowledgment before submitting `PreparedMutationCall` to the
  same operation. The opaque handle is bound to the exact operation, native
  method and original key in the service-space or private native custody lifetime. Submit
  atomically claims it once; concurrent/repeated submits never redispatch.
  `RecoverMutationCall` at the same operation returns the cached answer
  or reports that the answer is unavailable. Preparation and
  uncertain custody share the existing 32-review budget, cannot be evicted,
  and end on logout, expiry, eviction or service restart. Foreign, expired,
  changed-operation and body-rebinding handles refuse before native dispatch.
  This applies only to effectful generate-mode rows. Journaled
  Enqueue keeps its native journal flow. Reviewed rows,
  natural mutations and preview/read rows keep their existing admission.
  Known native reply caching is limited to 65,536 actual encoded bytes per
  slot (at most 32 MiB across 32 slots × 16 sessions). Larger ordinary replies
  are delivered in full; custody retains the original immutable method/key
  without the reply body. Subsequent submission without a cached reply returns
  nonretryable `admin_prepared_reply_unavailable`.
  Explicit same-operation `AcknowledgedMutationCall {acknowledged}` is sent
  only after retaining the full known final outcome. Ready/Submitted/Unknown
  custody cannot be acknowledged. Known refusal releases its slot; known
  success leaves an evictable prepared-reply cache slot. The handle can
  recover that reply until eviction. Review release/eviction removes the paired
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
Rust-owned `local_trust_cases.json`. `browser_access_cases.json` pins the
pages, the opening and the evidence requests.
`packages/contracts-gen/i3.schema.json` is pinned by
`admin_contract_schema_matches_the_checked_in_copy` (rewritten only with
`AIRK_WRITE_CONTRACT_SCHEMA=1`); `python scripts/dev/contract_types.py i3
--check|--write` renders `i3.ts` beside it.
`fixtures/split/i3/envelopes.json` independently pins unknown-outcome codes
and envelope validation.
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
mergeable text. Paths are project-relative until a folder is selected. The
operation remains in the Admin table without a page client.
`AgentManualEntry` and `AgentConfigRefusal` are additional shared Core roots in
the generated I3 schema. This changes no operation, admission, persisted
endpoint digest or source authority.

## Shared agent catalog

The schema's `agent_catalog` value contains the Core agent rows for Windows,
Linux and macOS. The generated `i3.agent-catalog.ts` describes platform
capabilities and aliases and exports `CLIENT_FAMILIES` from the native
`ClientFamily` definition for the shared Usage page. The extension's packaged
`generated/skillName.js` also carries `SKILL_CLIENTS`, generated from the native
`SkillClient` definition for Agent Setup request validation. Both projections
are covered by the I3 TypeScript generator's drift check.
[Agent inventory contract](../../../airk-core/src/workbench_owner/CONTRACT.md)
