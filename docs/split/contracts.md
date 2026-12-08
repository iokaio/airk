# Split Phase 1 contract drafts (P0.6)

Status: Phase 0 draft, 11 November 2026; source review only; lands in Phase 1 steps.

No build, test, Cargo or npm command was run. This draft authorizes no code,
deletion or wire change; each section lands as its own reviewed Phase 1 step
(C1–C11, §11) with independent fixtures and no consumer change. U1–U78
([split plan](split-plan.md) §2.1) and the ledger row "P0 decisions" are final.
Inputs: the [commands](inventory/commands.md), [dependencies](inventory/dependencies.md),
[extension](inventory/extension.md) and [build](inventory/build.md) inventories,
the current contract sources and the [generation pilot](../history/campaigns/simplify/contract-generation-pilot.md).

## 0. Conventions and step map

- **[V]** verified in code at `565a7a90` (file:line cited, or cited by an
  inventory that verified it). **[I]** inferred; needs confirmation. **[P]**
  proposal of this draft, to be reviewed in its landing step.
- Rust paths are relative to `crates/airk-cli/src/` unless prefixed; `airk-cli`
  becomes `airk-service` by U34. "plan §n" is the split plan; bare §n is this file.
- "Owner pipe" = the owner-only named pipe (Windows) or peer-checked Unix
  socket of I1 [V `local_ipc*.rs`]. Only the same OS user can connect.
- Every contract section starts with an **inventory row** (split plan §4.2).
  "Fixtures-only" means D5 applies (no type generation); only I2 and I3 run the
  U47 generation pilot.
- Generated output is never its own expected value. Operation sets,
  compatibility expectations and decision cases are reviewed, checked-in
  fixtures whose expectations are written independently of the code under test
  (as `fixtures/wire/read_retry_decisions.py` does today [V]).

| Step | Contract | Section | Depends on |
|---|---|---|---|
| C1 | Pure Core types moved from kernel/service client | §1 | — |
| C2 | I1 method and response variants, typed `not_yet_served` arms | §2.2–2.3 | C1 |
| C3 | I1 request journal, receipts, window plane, events, launch code | §2.4–2.8 | C2 |
| C4 | I2 `airk` command, output, exit, version, session v2 (+U47 pilot) | §3 | C3 |
| C5 | I3 admin HTTP contract (+U47); **gated on the security review** | §4 | C3, C4 |
| C6 | I4 install pointer and record, setup operation, role admission | §5 | C4 |
| C7 | Artifact receipts and release catalog | §9 | C6 |
| C8 | Rust-emitted cases for `nativeOutcome.ts` and `readRetryDelay` gaps | §10 | C4 |
| C9 | UI view-state and adapter contract | §6 | C4, C5 |
| C10 | Signing identity file | §7 | — |
| C11 | Catalog ownership reversal | §8 | C2 |

## 1. C1 — Pure Core types moved from kernel and the service client

| Inventory | |
|---|---|
| Owner | `airk-core` (new leaf modules; previous owners re-export) |
| Consumers | Service (`usage_client`, `service_frontend`, `airk-kernel`); later `airk` and `airk-ipc` |
| Surfaces | Rust library only; serialized forms appear inside I1 responses |
| Authorization | None (vocabulary, not operations; conformance P1–P9 not applicable, as in `service_records/CONTRACT.md` [V]) |
| Version / unknown fields | Field names, order, serde tags unchanged; `deny_unknown_fields` kept where present today |
| Limits | Existing ones move unchanged (for example `usage_page::page(.., max_bytes)` [V `airk-kernel/src/usage_page.rs:94`]) |
| Cancellation / retry | Not applicable (pure) |
| Fixtures | `fixtures/wire/usage_page.json` (exact bytes of `Page`, `Record`, `Part` and `assemble` vectors); `fixtures/wire/root_resolution.json` |
| Generation | Fixtures-only (D5; outside the U47 pilot) |
| T0 | `cargo test -p airk-core --lib wire_fixture` (must select the new cases) |
| Lands in | C1, as a structural move: kernel/service keep `pub use` re-exports, so no consumer changes |

Option A is decided (P0 decisions): the query client, `Backend`, status cache
and channel pool stay in the service, and `airk` reads through I1. C1
therefore moves only what crosses I1 or what `airk` must run itself.

| Type or function | From | To | Reason | Mark |
|---|---|---|---|---|
| `usage_page::{Part, Record, Page, page, scoped_page, assemble}` | `airk-kernel/src/usage_page.rs` (332 lines; serde, sha2, core only) | `airk_core::usage_page`; kernel `pub use` | `airk` reassembles paged settings/usage reads (`usage_client.rs:38,293,315`); it cannot link the kernel (U27) | [V] source; [P] destination |
| `RootScope`, `RootResolution`, `RootObservation` result shapes | `service_frontend.rs:9-44` | `airk_core::service_resolution` | Become the M1 response; resolution behavior stays in the service | [V] location; [I] exact field set |
| Credential record parse/verify (pure part of `http_endpoint::CredentialStore::authenticate`) | `http_endpoint` | `airk_core::service_http` | Agent credential helper (plan §6.3 exception 3) runs in `airk` without the service crate; the file read stays an `airk` adapter | [I] needs a read of the store to separate pure from I/O |
| Already in Core, import path only | `NativeRead`, `SettingsView`, `ReportFormat` (re-exported by `airk_mcp::local`), `ReadAttemptBudget` | — | Class 5 | [V] |
| Not Core | `NativeReadFailure`, `fresh_incarnation()` → `airk-ipc` (Phase 2 G4); `ReadAttemptContext` stays MCP; `refusal_guidance` text → `airk` rendering; `StatusReceipt` deferred (no non-service consumer under Option A) | — | No OS behavior or runtime objects in Core | [V] per dependencies.md A2/A3 |

Golden rule for C1: the moved serializations reproduce `fixtures/wire/usage_page.json`
byte for byte, and the existing `catalog_receipt.json` and `session_frames.json`
tests still select and pass.

## 2. I1 additions — local control protocol

### 2.1 Inventory row

| Inventory | |
|---|---|
| Owner | `airk-core::service` (`ControlMethod`, `ControlResponse`, request/response records); transport `airk-ipc` after Phase 2 |
| Consumers | `airk` (one-shots and session), the admin dispatcher (in-process, same handlers), `airk` composition root |
| Surfaces | Owner pipe only. The operation table (§4.3) decides which methods the session relay and `/admin` may reach |
| Authorization | Same OS user by owner/peer check [V `require_owner_private`, `caller_identity`]; per-method rules below; checkpoint admission unchanged (`runtime_upgrade_in_progress`, `service_runtime.rs:157-185` [V]) |
| Version | `PROTOCOL_VERSION = 1` kept [P]: additions are new variants. `airksvc`/`airk` keep exact pair equality (plan §4.2): `Health.version` equals the client version and `Health.executable_sha256` equals the I4 record's `airk` digest, checked before any mutation |
| Unknown fields | `deny_unknown_fields` on every new record and enum, as today [V `service.rs:122,430,503`]. Unknown variant → request refused before dispatch |
| Limits | One request per connection, request read deadline 5 s [V `service_runtime.rs:138`]; default frame ≤ `MAX_FRAME_BYTES` 65,536 both ways [V `service.rs:14`, `local_ipc.rs:257,291`]; per-method raised budgets in §2.8 |
| Deadlines | Client deadlines 5/10/20/30 s and `registry_busy` retry ≤ 6 within 3 s [V dependencies.md A2, `service_runtime.rs:808-871`]; long reads carry `ReadAttemptBudget` |
| Cancellation | Dropping the connection cancels delivery only; accepted work keeps its admission until it finishes (plan §4.5) |
| Retry / recovery | Reads: existing read-retry rules only. Mutations: request keys and receipts (§2.4); never replayed by a transport |
| Fixtures | `fixtures/split/i1/control_methods.json` (one request and response per new variant, malformed cases), `fixtures/split/i1/not_yet_served.json`, `fixtures/split/i1/request_recovery.json`, `fixtures/split/i1/window_plane.json`, `fixtures/split/i1/admin_launch_code.json` |
| Generation | Fixtures-only (D5). I1 is not in the U47 pilot |
| Lands in | C2 (variants + refusal arms), C3 (journal, window plane, events, launch code) |

### 2.2 New `ControlMethod` / `ControlResponse` variants (C2)

Method names are those in [commands](inventory/commands.md) (b), finalized
[P]. "Wraps" cites the existing function the handler calls unchanged [V at
`caab8ec9`]. Responses whose existing function returns `serde_json::Value`
carry it as `result: Value`; its shape is pinned by the CLI goldens
(`fixtures/cli-golden/`), not by new types. Admission column: **R** read,
**M** mutation, **X** exclusive with installer-class work (the session's
current classes, `session_commands.rs:102` [V]).

| # | Method { request fields } | Response { fields } | Wraps | Adm. | Idempotency |
|---|---|---|---|---|---|
| M1 [3c.1: binding and registration; 3c.4c: catalog session, served; amended] | `ResolveProject { target: Binding{project} \| Registration{root, data_root, collection} \| Catalog{request: ScopedConnectRequest} }` (absolute paths; `airk` supplies `data_root`, by default the install record's `locations.data`, U39) | `Resolved { registration }` | `service_frontend::saved` :444 (read-only registry lookup; `planned_registration` for a registration); `service_frontend::resolve_scoped` :287 for a catalog session (the `CatalogDetail` read and its readiness checks; the index's backing project, as the CLI resolved it before `tools shell`; a session that does not resolve answers `RegistrationRefused { message }` with the CLI's error chain, since the reason is the user's next step); the service never starts or elects another. `RootScope{root}` and the `observation`/`planned` fields land with their first caller, `runtime source-scope`'s consumer (Phase 6; no `airk` command, commands.md); `init` needs only M4 (3c.4) | R | Read |
| M2 [landed: `airk_core::service`, fixture `fixtures/split/i1/control_methods.json`] | `ToolsCatalog { detail: List{schemas: bool} \| Help{tool}, combined?: CombinedConnectRequest }` (3a.2d: a combined session's catalog, served after the session resolves) | `ToolsCatalog { document: String }`: the exact pretty JSON text `tools list --json` / `tools help --json` printed, carried as text so a client keeps the help document's field order (list documents are key-sorted values); an unknown tool → `unknown_tool` | `tools::inspect_catalog` `tools.rs:225`; `airk_mcp::unified::tools` | R | Read |
| M3 [contract landed 3a.2a: `airk_core::service`, group `tools_call` in `fixtures/split/i1/control_methods.json`] | `ToolsCall { tool, arguments: Map, selection: Unselected \| Project{binding} \| Catalog{request: ScopedConnectRequest} \| Combined{request: CombinedConnectRequest, project_ids?, index_ids?, member_availability?} (3a.2d; the service adds the narrowing defaults to the arguments and refuses a conflicting argument): Terse \| Full, usage_client }`. Without a catalog session the help tool is answered in process before any resolution, as `main.rs:1536` does (`Unselected` serves only it; another tool fails `project binding required`). `Window{..}` with W4 (3f), `Admin` (a unit selection, `"admin"`; the calling admin session's A2 grant, resolved only by the admin plane; on the pipe `admin_scope_not_granted`; amended Phase 5b). No `read_budget`: the service runs the CLI's own call path, whose per-exchange `ReadAttemptBudget` and selection-admission retry stay inside `project_client` unchanged | `ToolResult { result: Value }` (the complete unified envelope the CLI printed) or `ToolCallFailed { message }` (the CLI's `operation_failed` message, full error chain ≤ 4,096 characters) | `tools::run_remote_selected` :391 with `public_project_backend` :435, `RemoteSession::call` (response-mode insertion, `remote::call_observed`); `Catalog` via `service_frontend::resolve_scoped` :287; status cache `project_client.rs:756` | R | Read; read-retry rules unchanged |
| N1 [contract landed 3c.5c-1; amended] | `UsageDocument { project, catalog?: ScopedConnectRequest, read: Settings{view} \| ValidateSettingsFile{view, path} \| Report{days, format} \| ReportFile{days, format, price_scenario_path} \| Policy }`: one complete document instead of per-page scoped reads, so the CLI's pager and reassembly (`usage_client::collect_selected`) run once, in the service, unchanged, and `airk` mirrors nothing; paths absolute | `UsageDocument { document }` (the value `airk` printed; a CSV or Markdown report is a string) or `UsageReadFailed { message, native? }` (error chain ≤ 4,096 characters; `native` is a failed native read's complete result, which `airk` printed on stdout before its error line) | `usage_client::{settings_selected, validate_settings_file_selected, render_selected, render_file_selected}` and the `UsagePolicy` read (`main.rs:1799`) | R | Read |
| M4a [served 3c.4b; amended] | `PlanRegistration { root, data_root, collection, storage: Planned \| Existing }` (absolute paths; `airk` supplies `data_root` as for M1, U39; `Planned` for `init`/`service prepare-registration`, `Existing` for `service register`, as the CLI chose) | `RegistrationPlan { registration }`, or `RegistrationRefused { message }` (full error chain ≤ 4,096 characters, as the CLI's `operation_failed` line) | `service_registration::prepare` :7 (`planned_registration`); `service_projects::registration` | R | Read |
| M4b [served 3c.4b; amended] | `PrepareStorage { project: ProjectBinding }` (the binding the CLI's `--project` named; the registry supplies the reservation) | `StoragePrepared { registration }` or `RegistrationRefused { message }`; no `created` flag (the canonical function does not observe it) | `service_registration::prepare_storage` :13 | M, X | Idempotent: a repeat finds the storage and answers the same registration |
| M5 [served 3c.3b] | `ClientRequestPrepare { caller, key: RequestKey, request: ControlMethod (Enqueue \| ConfigureProject only) }` | `ClientRequestPrepared { nonce, project, kind, duplicate: bool }` | `request_journal::prepare_keyed` over `persist_locked` (journal owner `request_journal.rs`; epoch acquisition and key generation move to the client, §2.4) | M | Keyed (§2.4) |
| M6 [served 3c.3b] | `ClientRequestList {}` | `ClientRequests { pending: [Pending{nonce, project, kind}], capacity }` | `request_journal::list` | R | Read |
| M7 [served 3c.3b] | `ClientRequestSubmit { nonce }` | existing `Job { job }` or `Failure { code }` | `request_journal::saved` + `check_receipt` (crossed-receipt check kept) | M | Keyed by the saved key |
| M8 [served 3c.3b] | `ClientRequestForget { nonce }` | `ClientRequestForgotten { nonce, existed }` | `request_journal::forget_existed` | M | Absent → `existed:false` |
| M9 [served 3c.5b; amended] | `PrepareConfiguration { project, draft: ConfigurationDraft }`: the typed `configure --file` draft, now owned by `airk_core::service_configuration` (moved from `airk-cli`'s `Draft` by `scripts/dev/split_3c5a_configuration_draft.py`, same JSON), so `airk` builds the `usage` drafts without a mirror; paths are absolute | `ConfigurationPrepared { request: ConfigurationRequest }` or `ConfigurationRefused { message }` (the CLI's error chain, ≤ 4,096 characters) | `service_configuration::prepare` :175 | R | No effect |
| M10 [served 3c.5d; amended] | `ModelCatalog {}` (the command takes no CPU argument; the kernel inspects the host) | `ModelCatalog { document: Value }` (≈4.5 KiB; the default frame), or `UsageReadFailed { message }` with the error chain | `airk_retrieval::model_catalog::inspect_catalog` :260; `bundled_assets::manifest` :72 | R | Read |
| M11 [served 3d; amended] | `ExplorerOffline { operation: DraftSearch \| DraftStrategy \| DraftPlan \| SuggestView \| ValidateDraft \| ListTemplates \| GetTemplate \| ProposalStatus, arguments: Map, document?: Value, project?: ProjectBinding }` (`document` is the draft `proposal-status` read; `project` the `--service-project` a draft falls back to; the service supplies the clock) | `ExplorerOffline { result }` or `ExplorerOfflineFailed { message }` (error chain ≤ 4,096 characters); `airk` writes the result to the new `--output-file` (U79) as `airk` wrote `--output` | `airk_mcp::explorer_offline::{draft :187, validate_draft :234, list_templates :256, get_template :298, proposal_status :329}` | R | Pure |
| M12 | `ExplorerHandoff { handoff_id }` | `ExplorerHandoff { handoff: Value }` | Today `unified_mcp::call_explorer` :1049 (window pipe); after C3 reads the W8 store (P0 decision: handoffs flow through the window session) | R | Read |
| M13 [amended U88: not added] | — (recent pages use the existing `Logs { limit }`) | `Logs { page }` | `service_logs::recent` :496 for recent; `--all`/`--raw` stay local reads in `airk` through `airk_core::service_logs` (U86), never over IPC | R | Read |
| M14 [amended 3b.2: the CLI's own inputs] | `RecordClientError { operation, input }` (`input` is the `{code, detail}` JSON text, ≤ 16 KiB; request budget 128 KiB for escaping) | `ClientErrorRecorded` | `service_logs::record_client_error` `raw.rs:122`, unchanged; while the service is down `airk` runs the private role `record-error`, which appends through the same writer (U75). No nonce/dedup: the canonical function has none | M | Append |
| M15a [served 3e.2; added] | `AgentEndpoint {}` (`agents endpoint`) | `AgentEndpoint { endpoint }` or `AgentRefused { message }` | `http_commands::endpoint` :139 (the service's own `Health` and `HttpEndpoint`, then `check_endpoint` against the installation binding), split as `endpoint_at(control)` | R | Read |
| M15 [served 3e.2; amended] | `AgentConnectionInfo { connection_id }` (`agents info`) | `AgentConnectionInfo { connection }` (no token) or `AgentRefused { message }` | `http_commands::existing_connection` :156, split as `existing_connection_at(control, id)` | R | Read |
| M16 [served 3e.4; amended] | `AgentConnectionOwnership { connection_id }` (`agents list`; the predecessor-cleanup purpose stays with the setup role) | `AgentConnectionOwnership { result: Value }` (the CLI's reply without `active`) or `AgentRefused { message }` | `http_commands::lookup_connection` :250, split as `lookup_connection_at(control, id)` without the selected-runtime and staged-selection checks | R | Read |
| M17 [amended 3e.5: not added] | — (`service trust inspect\|install\|remove` run locally) | — | `http_commands::trust`: all three actions read only `<control>/http-1` and the OS trust store, so `airk` runs them offline (U75, §3.9) with the same receipt engine and OS adapter, moved to `airk_process::cert_trust` and `airk_ipc::private_record` by `scripts/dev/split_u90b_cert_trust.py` (U90). Differences from `airk runtime http-trust`: the namespace is the endpoint descriptor's own (not the registry incarnation), install no longer requires live `Health`, and the active-issuer guard checks the owner-only control root and the saved rotation phase instead of the install layout and the full rotation record | — | — |
| M18 [contract 3e.5: `Status` only; amended] | `HttpIssuerRotation { action: Status }` (`service issuer-rotation status`) | `HttpIssuerRotation { result: Value }` or `HttpIssuerRotationRefused { message }` | `http_endpoint::rotation::output` (moved from `http_rotation.rs` by `scripts/dev/split_u90b_cert_trust.py`), the `--action status` document. Not served: `Prepare` (install lock, managed policy, pending activation, settled lifecycle and selected-runtime checks need the install record, Phase 7) and `Commit` (the service would stop and restart itself; needs the U85 restart path); `TrustNew`, `Abort` and `Finalize` change OS trust and stay local to the CLI (U75) but need `TlsIdentity` and the rotation record, which `airk` cannot link yet | R | Read |
| M19 [split-native, U85; lands 3b.1e] | `Lifecycle { action: Stop \| Restart, caller: Incarnation, key: RequestKey }`; the key comes from `RequestEpoch` as every keyed mutation's does | `LifecycleAccepted { record: LifecycleRecord, service_instance, process_id }` | The existing lifecycle ledger (`airk-store` `begin_lifecycle`/`advance_lifecycle`, unchanged format) with `LifecycleRequest { caller, key, action, expected_instance: this instance, runtime: this executable's digest, manager: false }`; the drain path advances Draining → Complete (Stop) or → Starting (Restart); the next admitted start completes a pending record, including one left by a crashed predecessor. `airk` waits for `process_id` to exit, then Restart runs `service start`. OS-manager ownership and forced stop: Phase 7 | M, X | Keyed by `(caller, key)`; a replay returns the same record |
| M20 [served 3e-m20; amended, U80] | `AbandonLifecycle { id: Sha256Digest }` | `LifecycleAbandoned { record }` | `lifecycle::abandon` :86's rule on the control-root ledger (`airk-store` `lifecycle_by_id`, `advance_lifecycle`, unchanged format); a record this instance is draining is refused `lifecycle_request_in_progress`, an unknown id `lifecycle_request_unknown` | M | Already terminal → same record [V :91-96] |
| M21 | (U101) `LoginStartup { action: Status \| Install \| Uninstall }` | `LoginStartup { login: LoginStartupStatus }` (Windows; elsewhere `supported: false`) | `commands.rs:288-328`, `install_login_startup` :872, `stop_login` `runtime_install.rs:2634`, `ServiceManager::plan/status/start` | R / M, X | Install/uninstall converge [I] |
| M22 | (U100) `StorageInventory {}` | `StorageInventory { inventory }`: the install record's five locations in order, sizes, reviewed purge rule each (`airk_core::storage_admin`) | `inventory::inventory` :110 | R | Read |
| M24 | `FolderBrowse { path?, show_hidden?, after? }` | `FolderListing { listing }` (`airk_core::folder_browse`): the folders in `path` (never files; links and junctions listed, never entered, and a path through one, or with `.`/`..`, is refused), or without a path the starting list (drives, home, the installation's data location); at most 200 entries and 48 KiB per page, continued after the last name; marks for installation locations and index roots; failure codes `folder_not_found`, `folder_not_a_folder`, `folder_link_not_followed`, `folder_not_readable`, `folder_path_not_absolute`, `folder_request_invalid`. Admin row `files.browse`, `airk folders` | `service_runtime/folders.rs` | R | Read |
| — | Setup review refusals (`CatalogIndexSetupDraft`, 1.8.33) | A review that refused its folders answers `Failure { code }` with `index_setup_path_missing`, `index_setup_paths_overlap`, `index_setup_storage_occupied`, `index_setup_path_redirected`, `index_setup_path_not_a_folder` or `index_setup_alias_unavailable` (`catalog_index_setup_control::setup_refusal`) instead of the generic `invalid_registry_request` | `catalog_index_setup_control.rs` | R | Read |
| — | Setup creates the index set (`CatalogIndexSetupApply`, 1.8.34, U103) | Completing a setup also creates one index set named after the index, with a whole-source `subtree` membership for every source root, in the same registry transaction. The set ID is `QueryProjectId::from_identity(operation_id)`, so an exact retry finds it. `IndexSetupReceipt` and every persisted format are unchanged (rows in existing tables). An index that predates this has no set: `catalog.preview`/`catalog.apply` with `create_project` and `set_membership` make it readable (Admin "Make readable") | `airk-store` `catalog/setup.rs` | R | Mutation |
| — | Installed first start (1.8.32/1.8.33) | An admitted start (`serve_admitted`) on a control root without a catalog runs fresh Genesis before the lifecycle and stop checks; an interrupted Genesis completes on the next admitted start. A root already used without a catalog fails the start with `catalog_genesis_refused`; a Genesis that could not run now fails it with `catalog_genesis_failed` | `service_runtime/first_start.rs` | — | — |
| M23 | (U100) `StoragePurgePlan { kind }` → `StoragePurgePlan { plan, plan_digest }`; `StoragePurge { kind, plan_digest }` → `StoragePurged { receipt }` | Cache contents or closed logs only; the purge applies exactly the current plan the digest names; planned files that stay are listed | `inventory::purge` :267 | M, X | Apply only with the preview digest |
| V1 [served 3e.9] | `AgentConnectionVerify { connection_id }` | `AgentConnectionVerified { result: {schema, connection_id, url, verified, http_status?, protocol_version?, server?, detail?} }` or `AgentRefused { message }` | `http_commands::verify_connection_at`: one MCP `initialize` over HTTPS pinned to the installation's public issuer with the stored credential, then `DELETE` of that session; the token never leaves the service (replaces the extension's HTTPS `verifyMcp`) | R | Read |

The window plane (W1–W8) and the launch code (A1) are C3 (§2.5–2.7).
Existing methods reused unchanged: `Health`, `Shutdown`, `Register`,
`ReserveProject`, `Projects`, `Pause`, `ConfigureWatch`, `Enqueue`,
`ConfigureProject`, `Job`, `Inspection`, `RequestEpoch`, `RequestReceipt`,
`NativeRead`, `CatalogDetail` and the rest of the catalog family, `Events`,
`HttpEndpoint`, `HttpEnroll`, `HttpRevoke`, `Logs` [V `service.rs:123-427`, 78 variants].

### 2.3 How C2 lands variants before handlers

1. One reviewed commit adds every variant of §2.2 and §2.5–2.7 (and its
   responses) to `airk-core::service`; `control_methods.json` pins one request
   and one response byte string per variant plus malformed cases (unknown
   field or variant, uppercase identity, oversize frame).
2. The service dispatch `match request.method` (`service_runtime.rs:198` [V])
   gets one **explicit arm per new variant** returning
   `Failure { code: "not_yet_served" }`. No wildcard arm, so the compiler still
   reports a missing handler and each later handler replaces exactly one arm.
3. The exhaustive console relay filter (`console_client.rs:39-109` [V]) refuses
   every new variant explicitly (`console_method_not_reviewed` [P]).
4. `not_yet_served.json` lists every unserved variant; a test sends each to an
   in-process service. A handler step moves its row to its own fixture.
5. I2 maps `not_yet_served` to exit 5; `airk version` omits the capability
   until the handler lands (§3.5).

### 2.4 Request journal, acceptance and receipt recovery (C3)

**Today [V].** The CLI gets `(namespace, epoch)` from `RequestEpoch`
(`client_requests.rs:20-73`), mints `caller` and `nonce`, and persists
`Saved { schema: 1, control, namespace, request }` as
`<control>/client-requests/<nonce>.json` (lock file, ≤ 64 entries of ≤ 64 KiB,
`persist_noclobber` + directory sync, `:213-257`); submit re-reads the exact
bytes (`:328-352`). The registry makes keys idempotent: the same
`(namespace, epoch, nonce, caller)` returns the accepted job, other arguments
under it are `KeyConflict`, a stale namespace/epoch is `KeyExpired`
(`airk-store/src/service/registry/jobs.rs:636-729`); `RequestReceipt` returns
`{ job, expired, removed_project }` (`service.rs:302,750`).

**Contract [P].** The journal file format, path, lock, limits and validation
stay byte-for-byte (it already lives in the service's control directory, so
no `airk-state/1` format changes); only the writer moves into the service
behind M5–M8.

1. The client (`airk`, the session, or the admin handler on the browser's
   behalf) obtains `(namespace, epoch)` with `RequestEpoch` and generates
   `caller` and `nonce` with `airk_ipc::fresh_incarnation()`. The browser never
   holds a key: the admin handler generates it server-side (§4.1, "no durable
   requests in the browser").
2. **Acceptance** = M5 has durably journaled the exact request. The service
   records acceptance before any effect; M5 itself has no effect on indexes.
3. **Submission** = M7 by nonce; the registry key rules above apply.
4. **Receipt lookup** = `RequestReceipt { caller, key }` (existing) and M6.

| Case | What the client observes | Outcome | Required client action |
|---|---|---|---|
| Disconnect before acceptance (M5 not durable) | M5 reply missing; M6 lacks the nonce | Nothing accepted; no effect | While alive, resend the **same** M5. `key_expired` then allows a new epoch and key, because nothing was accepted |
| Disconnect after durable acceptance (M5 reply lost) | Resent M5 answers `duplicate:true`, same nonce | Journaled, not submitted | Submit with M7 |
| Disconnect after M7 sent, before reply | `RequestReceipt` → `job: Some` / `None, expired:false` | Accepted / not yet accepted | `None`: resend M7 with the same nonce (key-idempotent). Never mint a new key |
| After completion | `RequestReceipt` → terminal `JobRecord` | Completed | Display; optionally M8 |
| Client death | Journal entry survives in the service | Prepared or accepted | Any surface (CLI, session, admin) lists (M6) and retries/forgets by nonce |
| Service restart | Journal and `service_requests` are durable; registry namespace persists; service instance changes | As before the restart | Reconnect, receipt lookup; a reconnect never replays M5 with a new key |
| Duplicate key, same arguments | M5 `duplicate:true`; `Enqueue` returns the same job [V] | Same request | None |
| Same key, different arguments | M5 `client_request_key_conflict`; `Enqueue`/`ConfigureProject` `KeyConflict` [V wire spelling, `service_management.rs:500` formats `JobError` with `Debug`] | Refused; the original is unchanged | Fail closed; show the original by receipt |
| Receipt pruned / epoch rotated | `RequestReceipt.expired:true`; submit `KeyExpired` [V spelling as above] | **Unknown** | Report unknown; never replay |
| Journal full (64) | M5 `client_request_journal_full` | Refused | Inspect and forget (`airk service requests …`) |

Rules fixed by `request_recovery.json` [P]:

- **M5 order.** The identical saved request under the nonce → `duplicate:true`;
  the nonce with other bytes → `client_request_key_conflict`; then a namespace
  or epoch that is not current → `client_request_key_expired`; then capacity →
  `client_request_journal_full`. M5's `caller` and `key` must equal those of
  its inner request, else `client_request_key_mismatch`. The registry's own
  rule is the same shape: an accepted key is found before the epoch check
  (`jobs.rs:638-660`), so an accepted key survives a later rotation.
- **New keys.** A client mints a new key for the same intent only right after
  a definitive M5 refusal that proves nothing was journaled
  (`client_request_key_expired`, `client_request_journal_full`). Every other
  loss (missing reply, death, restart, `registry_response_unknown_retry_with_key`,
  `service_instance_changed`) keeps the key.
- **Recovery by nonce.** `RequestReceipt` needs `caller` and `key`, which only
  the minting client holds; M6 entries stay `{nonce, project, kind}`. Another
  surface (after client death) recovers by resending M7 for the nonce: the
  exact saved key returns the accepted job, accepts a never-submitted one under
  a current epoch, or answers `KeyExpired`.
- **`KeyExpired` on a journaled entry is unknown**, not "never accepted": the
  unchanged journal format records no submission, and a pruned receipt also
  answers `KeyExpired`.
- **Restart.** Requests carry `expected_instance`; a stale one is refused with
  `service_instance_changed` before dispatch [V `service_runtime.rs:143-196`].
  The client re-reads `Health` and recovers by receipt or M6/M7.

UI states (I2, I3, extension): `submitted` (sent, no answer), `accepted`
(journaled or receipt with pending/running job), `completed` (terminal
outcome), `refused` (typed code, nothing changed), `unknown` (deadline after
send or expired receipt). Fixture `fixtures/split/i1/request_recovery.json`
holds each row as a scripted transcript (requests, injected disconnect point,
expected responses and final state) driven against an in-process service with
an injected clock.

### 2.5 Window plane: session identity, scope grant, Assistance, handoffs (C3)

[contract landed 3f.1: `airk_core::service` W1–W8 and M12 variants, `WindowLease` (redacting `Debug`), `WindowScopeSelection`, `AssistanceWindow`, `AssistanceDraft`, `ToolSelection::Window`; every pipe frame of `window_plane.json` is checked by `wire_fixture_tests::window_plane_pipe_frames_are_exact_i1_frames`.]

A window identity is owned by the service, not claimed by the extension. The
lease is a secret held only in `airk session` memory; it never appears in a
session frame, on stdout or in logs [P].

| # | Method { request } | Response { fields } | Rules |
|---|---|---|---|
| W1 | `WindowOpen { label (≤128 B), owner_pid }` | `WindowOpened { window_id, lease, ttl_ms, service_instance }` | ≤ 64 windows per service; TTL 30 s, renewed every 10 s (injected clock) |
| W2 | `WindowRenew { window_id, lease }` | `WindowRenewed { ttl_ms }` | Known window, wrong lease → `window_lease_invalid`; unknown id (closed, expired or from another instance) → `window_unknown` [P] |
| W3 | `WindowClose { window_id, lease }` | `WindowClosed` | Drops queue, handoffs and scope grant |
| W4 | `WindowScopeGrant { window_id, lease, selection: { namespace, expected_catalog_revision, index_ids, project_ids } }` [P, replaces `Catalog{ScopedConnectRequest} \| Combined{..}`] | `WindowScopeGranted { scope_identity, catalog_revision, expires_at_ms }` | U77: selects existing indexes only; never creates or changes indexes, index sets or agent grants; carries no catalog `GrantId` (Q6 closed by the ledger row "P0.6": an in-memory grant bound to the lease). Unknown index or stale revision → `scoped_read_unavailable` [V code]. A new grant replaces the old one. Revoked by close, lease expiry or restart, never re-granted automatically. Reads use M3 `selection: Window{..}`; without a grant → `window_scope_not_granted` [P]; no bearer leaves the service |
| W4b | `WindowScopeRelease { window_id, lease }` [P] | `WindowScopeReleased` | Idempotent; session frame `scope_release` |
| W5 | `AssistanceWindows {}` | `AssistanceWindows { windows: [{window_id, label, accepting, queued}] }` | Readable by owner pipe and by `/mcp` Explorer tools (with a valid bearer before U110; `/mcp` takes none since) [P] |
| W6 | `AssistanceSubmit { window_id, kind, draft: Value, submitter: ClientFamily }` | `AssistanceQueued { draft_id, queued }` | Per window ≤ 16 drafts and ≤ 1 MiB; draft ≤ 256 KiB; full → `assistance_queue_full` (never drops silently) |
| W7 | `AssistanceDrain { window_id, lease, ack_through: Option<u64>, limit ≤ 8 }` | `AssistanceDrained { drafts: [{sequence, draft_id, kind, draft}], next }` | Only the owning lease drains; ack removes |
| W8 | `HandoffPublish { window_id, lease, handoff: Value, ttl_ms ≤ 600000 }` | `HandoffPublished { handoff_id, expires_at_ms }` | ≤ 32 per window, ≤ 64 KiB each; read by M12 |

A Window holder sends W2 every ten seconds on a timer that can run during an
outstanding call. When M3 admits a read under a live W4 grant, that request
holds the Window through delivery. Each hold ends at completion, cancellation
or its original request deadline, whichever comes first. The 30-second idle
period starts again when the last hold ends. A late worker reply cannot
extend it. Close, release, replacement, service restart, scope revocation
and source-policy fences can still refuse delivery during a hold.
[Decision 89](../campaigns/workbench-v2/combined-read-rework.md)

All W state is in memory, scoped to `service_instance`; a restart loses it,
`window_unknown` tells agents to list windows again, and sessions re-open and
emit `resync` (§3.7). `window_plane.json` covers open, renew, expiry under a
manual clock, foreign lease, queue full, drain/ack, cross-window drain,
restart and grant revocation.

Rules fixed by `window_plane.json` [P]:

- Lease: 256 random bits as 64 lowercase hex. It appears only on pipe frames
  between the owning session and the service. The session `control` relay
  refuses W1–W4b, W7 and W8 by method (`session_command_refused`) before the
  pipe; W5 is relayed. `owner_pid` is diagnostic only; liveness is renewal.
- A window is valid while `now < last renewal + ttl_ms`; expiry acts as W3.
  Over 64 windows → `window_capacity`; label over 128 bytes → `window_label_invalid`.
- Assistance: sizes are compact JSON bytes; a draft over 256 KiB →
  `assistance_draft_oversize`; count or byte bound → `assistance_queue_full`.
  `accepting` = open and not full. Sequences start at 1 per window and are
  never reused. W7 is non-destructive: it returns the oldest unacknowledged
  drafts (≤ `limit`, else `assistance_drain_limit_invalid`) and `next` = the
  first sequence not returned, or null. `ack_through` removes and is
  idempotent; beyond the highest assigned sequence → `assistance_ack_ahead`.
  At most `limit` drafts are unacknowledged in delivery, so acknowledgement is
  the back-pressure. The session suppresses repeats by `sequence`; after an
  overflow `resync` it re-drains from the last acknowledgement, so no draft is lost.
- Handoffs: `ttl_ms` 1..=600000 (else `handoff_ttl_invalid`), over 64 KiB →
  `handoff_oversize`, over 32 → `handoff_capacity`. M12 reads do not consume;
  at `expires_at_ms`, after close or restart → `handoff_unknown`. The editor
  publishes with a session frame `handoff_publish { handoff, ttl_ms }` →
  `handoff { handoff_id, expires_at_ms }`; it and `scope_release` →
  `scope_released` are §3.7 rows to add with the I2 window step.

**W4 served (amendment, selection authority step S1b,
`docs/split/selection-authority-spec.md`; U99).** The service answers W4 and
reads under it. The catalog check runs with the windows lock released; the
window and its grant generation are re-checked before the grant is stored
(window closed meanwhile → `window_unknown`; a concurrent grant or release
won → `scoped_read_unavailable`). Each stored grant draws a fresh in-memory
nonce registered live with the scoped-read admission gate; close, release,
replace, lease expiry (swept on every window-plane method and on every M3
`selection: Window`) and service end revoke it after the lock is released.
M3 `selection: Window{window_id, lease}` sweeps, resolves the grant, refuses a
selection without a project (`scoped_read_unavailable`), runs the full
catalog check again with the lock released (U99 Q3) and requires the stored
scope identity and catalog revision exactly (any catalog change →
`scoped_read_unavailable`; the grant is never refreshed by the service). The
read connects in process (no `ControlMethod` carries the selection
authority), runs the same handlers as a catalog-grant read and answers the
same `ToolResult`; only `scope_observation` names the selection instead of a
reviewed grant. A successful read renews the window (U99 Q5). Refusals are
`ControlResponse::Failure` with the existing codes; failure bodies echo only
the selection and its scope identity, never the nonce, the lease or the
service instance. A selection of more than one index reads through the
combined fan-out (spec §3.6) that `selection: Combined` uses: one in-process
selection connection per selected index (each admitted at exactly the
grant's revision), the same budgets, member reports, continuations and
retry data, and a final delivery receipt issued in process under the gate's
issue ticket with the nonce still live. Its selection observation carries
`selection` instead of `grant_id`/`grant_revision`, its query-scope pages
carry `"mode": "selected_scope"` and `"grant": null`, and its combined
authority identity uses the domain `airk/combined-selection-authority/1`.
An index of the selection without a non-empty membership of a selected
project refuses the whole read (`scoped_read_unavailable`).

### 2.6 Event subscription basis (C3)

No new I1 method: sessions and the admin stream poll the existing `Events`
(`EventPage { retained_prefix_lost, next, tail }`, errors
`event_cursor_expired`/`event_scope_changed` [V `service_events.rs`]) and
`Health`; buffering and resynchronization are I2 (§3.7) and I3 (§4.8) rules.

### 2.7 Admin launch code (C3)

| # | Method | Response | Rules [P] |
|---|---|---|---|
| A1 | `AdminLaunchCode {}` | `AdminLaunchCode { code, port, expires_in_ms }` | Owner pipe only; never relayed by the session, never over HTTP. 256-bit random code (base64url); the service stores only its SHA-256; TTL 60 s (injected clock); ≤ 8 outstanding, oldest evicted; consumed atomically by §4.5; `Debug` redacts it; never logged |

Rules fixed by `admin_launch_code.json` [P]: the code is base64url without
padding (43 characters); the stored digest is SHA-256 of those 43 ASCII bytes,
so a non-canonical spelling of the same bits is a different, unknown code.
Valid while `now < issued + 60000`. Unknown, expired, used, evicted, padded,
short or empty codes all get `admin_launch_code_invalid`. A1 takes no fields
(an unknown field is refused before dispatch). Neither the code nor its digest
appears in logs, `Debug` output or errors; the code appears only in the A1
reply, in the one-shot `airk admin url|open` URL fragment and in the §4.5
exchange body.

**A2 (amendment, Phase 5b; §4.6, U77).** `AdminScopeGrant { selection:
WindowScopeSelection }` → `AdminScopeGranted { scope_identity,
catalog_revision, expires_at_ms }` [contract landed: `airk_core::service`,
group `admin_scope_grant` in `fixtures/split/i1/control_methods.json`; M3
case `admin_selection`]. The W4 selection without a lease: served only by
the service's admin plane, which checks it with the catalog check W4 shares
(`service_runtime::scope_grant`: existing, non-retired indexes; the current
catalog revision exactly, an older one is stale; with projects selected,
every index a member of one; refusal `scoped_read_unavailable`) and binds the
grant in memory to the calling session and service instance. `expires_at_ms`
is the session's current expiry; logout, expiry, eviction and restart drop
the grant, and a failed check leaves the previous one. The pipe has no admin
session: `AdminScopeGrant` → `admin_session_required`; the metadata relay
refuses it (`console_method_not_reviewed`) and `airk session`'s `control`
relay refuses it by method. Reads under a W4 grant are served (§2.5
amendment, step S1b). Each stored A2 grant now carries an in-memory
selection authority (step S2a): a fresh nonce registered live with the
scoped-read admission gate inside the admin plane's lock, revoked after that
lock is released on replacement, logout, expiry, eviction, a store whose
session ended, and service end. Reads under an A2 grant are served (step
S2b): the admin plane's injected `SelectionReader` runs the same
`selection_read` path W4 uses, in process, with the session's selection ref.

### 2.8 Per-method byte budgets [P]

| Method | Request | Response | Reason |
|---|---|---|---|
| default | 64 KiB | 64 KiB | `MAX_FRAME_BYTES` [V] |
| M3 `ToolsCall` [amended 3a.2a] | 128 KiB (arguments ≤ 64 KiB as the CLI bounded them, plus selection and re-encoding room) | 4 MiB | The control frame reader refuses budgets above 4 MiB [V `airk-ipc` `endpoint.rs`], the public tool envelope is bounded to 1 MiB (`PUBLIC_TOOL_ENVELOPE_BYTES` [V `remote.rs:25`]) and the HTTPS canonical response limit is configurable to at most 4 MiB [V `remote/http.rs:61`]; the earlier 16 MiB (`MAX_CODEC_BYTES`) belongs to the session codec, not this transport. A larger result fails the frame write and is never truncated |
| N1 | 64 KiB | 4 MiB (`MAX_USAGE_DOCUMENT_RESPONSE_BYTES`, 3c.5c-1b): the `airk-ipc` frame ceiling | The CLI reassembled ≤ 8 MiB of records; a document above 4 MiB encoded is refused (`invalid native frame length`). Recorded gap; raising the ceiling is a user decision |
| M2 | 64 KiB | 1 MiB | Catalog with schemas |
| M11 | 1 MiB + 64 KiB | 1 MiB | `proposal-status` reads ≤ 1 MiB today [V commands.md E] |
| M13 | — | — | Not added (U88): recent pages use `Logs`, full and raw exports stay local |
| W6 | 320 KiB | 64 KiB | Draft ≤ 256 KiB |
| W7 | 64 KiB | 4 MiB (the frame ceiling; 3f.1) | At most eight 256 KiB drafts per drain |
| W8, M12 | 128 KiB / 64 KiB (W8 request), 64 KiB / 128 KiB (M12 response) (3f.1) | A 64 KiB handoff and its fields |

### 2.9 Open agent access (U105/U106) [served: service, CLI, HTTPS MCP]

The 6 December 2026 index-set decision supersedes U106(a). A set contributes
scoped memberships through native Open admission. A directly named index
reads whole and takes precedence for that index in mixed selections.
[Current Open read contract](../../crates/airk-service/src/service_runtime/CONTRACT.md#open-reads-through-index-sets).

> **Superseded in part by U110 (§2.11).** HTTPS MCP no longer authenticates
> agents or reads a connection's stored defaults or agent choice: every MCP
> session is the built-in local agent session, and `list_indexes` is renamed
> `list_scopes`. The open-read path, name resolution, descriptions, combined
> open basis and refusal codes below remain the read path; the ledger
> `Record.open`, `AgentConnectionDefaults` and `ToolsCatalog.connection_id`
> rows stay compiled but are unused by agents.

Spec: `docs/split/open-agent-access.md` step 1. D8 is recorded by U105 and
U106: these are wire, persisted-record, catalog-field and provenance
additions; every existing encoding is byte-unchanged when the new parts are
absent. Every consumer refuses the new values until its step lands.

| Addition | Owner | Shape | Until served |
|---|---|---|---|
| `HttpSelection::Open` | `airk_core::service_http` | `{"kind":"open","selection":{"namespace":…}}` (`OpenHttpSelection`); `same_authority` compares namespaces; `authority_digest` covers the namespace only (golden `open-namespace` in `httpAuthorityDigest.json`, mirrored by `serviceHttp.ts`) | Served: HTTPS validation accepts it (ready catalog in its namespace, no grant, no registration), so `HttpEnroll` and connection info serve it; gateway capture admits any current revision of its namespace (minimum `INITIAL`); requests read through `http_backend::open_factory` (below). The step-1 constant `OPEN_NOT_SERVED` is removed |
| Ledger `Record.open` | `airk_core::service_http_credentials` | `OpenConnectionState {defaults_revision ≥ 1, default_index_ids ≤ 32, default_index_set_ids ≤ 32, agent_choice: off\|on}`, `default` + `skip_serializing_if`, last field; present exactly when the selection is `Open`; a predecessor refuses it (`deny_unknown_fields`) | Step 5: `HttpEnroll` of an `Open` selection writes `OpenConnectionState::initial()`; `CredentialStore::set_open_defaults` compare-and-swaps it (generation unchanged); `AuthenticatedCredential.open` and `HttpConnectionInfo.open` (`default` + `skip_serializing_if`, present exactly for `Open`) carry it. Format proof: `fixtures/split/agents/credentials_ledger_v1.json` |
| `ToolSelection::Open` | `airk_core::service` | `{"open":{"index_ids":[…],"index_set_ids":[…],"connection_id"?}}`; ids or exact names, ≤ 32 each, non-empty, ≤ 256 bytes, no control characters, ≤ 24 KiB (`ToolSelection::validate`) | Step 5: served by `service_runtime::open_reads` (below) |
| `SelectionOwnerKind::Agent` | `airk_core::scoped_reads` | `"agent"`; `ScopeObservation::validate` admits empty memberships only for it | Step 3: minted only by the service agent plane (`service_runtime::agent_plane`), not yet called (step 5) |
| `OpenReadAuthority` | `airk_kernel::scoped_reads` | `{schema, backing, index_id, selection (owner agent), sources (≥ 1), source_revision, policy_epoch, policy_digest}`, domain `airk/scoped-read-authority/open/1`, one Subtree `""` atom per source; `Kernel::with_open_reads` | Step 3: built by `catalog_authority::build_open_read_authority`, admitted by `NativeCatalogAdmission::reserve_open_scope`, installed by the worker (`Scopes::install_open`, selection ledger) and opened by `LocalTools::open_session_with_client`. Source attribution names the index and source with no project |
| Descriptions | `airk_core::index_catalog` | `IndexDefinition.description`, `QueryProject.description`: `default` + `skip_serializing_if`, ≤ 1 KiB, not blank, no control characters except `
` | Served (step 2): loaded from `catalog_descriptions` only when that table exists |
| `CatalogOperation::SetIndexDescription` / `SetProjectDescription` | `airk_core::catalog_management` | `{operation, id, expected_definition_revision, description: string\|null}`; no typed confirmation, no worker drain, no authority fence | Served (step 2): fenced by `expected_definition_revision` (bumps it; tombstoned index refused); the first `Some` installs the layer, `null` clears and never installs it |
| `ControlMethod::AgentConnectionDefaults` → `ControlResponse::AgentConnectionDefaults` | `airk_core::service` | `{connection_id, expected_defaults_revision, index_ids?, index_set_ids?, agent_choice?}` (typed ids; `null` refused) → `{connection_id, open: OpenConnectionState}`; group `agent_connection_defaults` in `control_methods.json`; metadata relay `console_method_not_reviewed` | Step 5: served; I3 row `agents.connection_defaults` (surfaces pipe, airk, session) so the Explorer session relays it |
| `ControlMethod::ToolsCatalog.connection_id` | `airk_core::service` | optional `connection_id` (`default` + `skip_serializing_if`, `null` refused; cases in `control_methods.json`): the open connection's catalog, `airk_mcp::open::catalog(agent_choice)`; never with `combined` (`invalid_tool_catalog_selection`) | Step 5: served |
| Refusal codes | `airk_core::service_http::open_refusal` | `agent_scope_choice_disabled`, `agent_default_scope_unset`, `scope_name_ambiguous`, `scope_name_unknown`; step 5 adds `agent_scope_too_large` (> 32 indexes after expansion), `agent_connection_not_open`, `agent_defaults_conflict`, `list_cursor_expired` | Step 5: used by M3 and `AgentConnectionDefaults`; the service also answers `agent_selection_capacity` (agent lease budget full) and `scoped_read_unavailable` (empty or unavailable scope) |

Description layer (step 2): `service_catalog_descriptions_v1.sql` adds
`catalog_descriptions(kind, id, description)` (`kind` `index`/`project`,
≤ 1 KiB, ≤ 2048 rows), a project-delete cascade trigger and the
`catalog_write_*` barriers. It sits over any authority-1 layout (base or
adopted, policy 0-3) with no marker change: `physical_catalog_layout` removes
its exact compiled objects before matching the base layout, so retained
`airk-state/1` fixtures are recognized unchanged and an untouched installation
keeps its identity. Authority 0 refuses it. A predecessor refuses the layer as
an unsupported physical shape (fail closed). Reviewed fixture:
`fixtures/split/agents/registry-policy3-descriptions.{objects,meta}.json`
(retained policy3 objects plus the layer DDL, rendered by Python `sqlite3`
with the `s3_capture_schema.py` renderer).

Open admission (step 3, single index): `OpenConnectRequest {selection_ref
(owner agent), namespace, index_id}` reaches the supervisor only in process
(`CatalogControlHandle::issue_open`, `Management::connect_open`). The builder
requires the exact current revision, an activated authority-1 catalog, a live
complete index and a ready policy; disabled sources are not read, a foreign
source refuses. Agent nonces have their own gate budget,
`MAX_AGENT_SELECTIONS` = 32 (W4/A2 keep 160), and agent installations are
counted apart in the gate (32 live / 32 revoked per worker) and the worker
ledger (64). The agent plane leases one nonce per (connection, resolved scope
identity `airk/open-agent-scope/1`, catalog revision), at most 4 per
connection (least recently used dropped), and drops leases on 300 s idle,
connection revoke or defaults change, and revision move; its callers and
`tools_call::open_single_backend` land in step 5.

Combined open basis (step 4, several indexes): `QuerySelection::validate_open`
(no Project, 1-32 named indexes) and `resolve_open` build a
`ResolvedSelection` whose agent `selection` admits an empty `project_ids` and
members with no memberships, each scope one Subtree `""` atom per enabled
source; `ResolvedSelection::validate` keeps every existing rule for catalog,
window and admin sources. `combined_frontend::OpenScope` (with `resolve_open`)
is a third `Session`: snapshot domain `airk/combined-open-authority/1`, so its
continuations never resume under a catalog or selection snapshot; requested
scope `{open_scope:{namespace, catalog_revision, index_ids}, scope_identity}`;
discovery mode `open_scope`; a call cannot add Projects or narrow the indexes.
Fan-out, budgets, merge, verification and in-process delivery (shared
`deliver_in_process`, gate receipt under the live agent nonce) are the
selection path's. `tools_call::open_combined_backend` is wired in step 5.
Query-scope `indexes`/`sources` views require a `project_id` and so refuse
for an open scope; `projects` is empty.

Names (open reads, `agents default`, CLI and MCP alike;
`agent_scope::index_by_name`/`set_by_name`): an `idx_`/`prj_` id, else the
exact name, else a unique case-insensitive (lowercased) name; several matches
at the deciding level refuse `scope_name_ambiguous`, none
`scope_name_unknown`. An index and a set may share a name: `index_ids` looks
it up among indexes and `index_set_ids` among sets.

Choice off (U109): never outside the assigned set. `agent_scope::requested`
returns `Narrowed` for a choice-off call that names anything (an empty
assigned set refuses `agent_default_scope_unset`); `resolve` reads the named
indexes (sets expanded) only when they are a non-empty subset of the
assigned set (default indexes plus default sets' live members); otherwise
the call is a tool error `agent_scope_choice_disabled` whose message names
the outside indexes (`outside_assigned_set`, `outside_message`), the same
envelope through the CLI and MCP. `airk_mcp::open::catalog(Off)` offers the
selectors with the narrowing description; `list_indexes` is still absent.

Service and CLI (step 5): M3 `ToolSelection::Open` is
`service_runtime::open_reads::response`. `help` answers in process. The
connection's open state is reread from the durable ledger on every call;
`airk_core::agent_scope` decides the scope over a catalog listing read at
one revision: with a connection and choice off a call naming anything is
refused, naming nothing reads the stored default (unset refuses); with
choice on or for the local owner (no `connection_id`, which must name a
scope) the named ids or exact names are read; sets expand to their live
members read whole, the union is deduplicated and bounded to 32. The scope
is leased through the agent plane (key: the connection, or the local owner's
caller identity) and read through `open_single_backend` (one index) or
`open_combined_backend` (several), then released. `list_indexes` (local
owner, or a connection with choice on) is `agent_scope::list_page`: every
live index `{id, name, description, description_generated, paths (enabled
source roots), readiness (import_pending|no_enabled_source|ready, catalog
view only)}` then every set `{id, name, description, description_generated,
index_ids}`, at most `MAX_PAGE_BYTES` per page (at least one entry),
continued by `next_cursor` (`lix1.<revision>.<offset>`, refused
`list_cursor_expired` at another revision). A generated description is
`<name>: indexes <paths>` or `<name>: index set of <member names>`, bounded
to 1 KiB. `AgentConnectionDefaults` checks named ids against the current
catalog (live index, present set), compare-and-swaps through the credential
store and, when the revision moved, drops that connection's agent leases;
`HttpRevoke` drops them too, a 30 s sweep drops idle leases and service end
closes the plane. `airk`: `tools call --index/--set [--connection]`
(`list_indexes` always takes this path), `tools list|help --connection`,
`agents connect --open`, `agents default`, `library describe`; the session
value options include `--index`, `--set` and `--connection`.

HTTPS MCP (step 6): the service injects `http_backend::OpenHooks` into the
gateway's validation (the pattern of the admin plane's selection reader):
`reader` is `open_reads::response` (the M3 path, with the connection id; the
MCP session inserts its response mode as for every read) and `choice` reads the
connection's agent choice from the live credential store. U106(f): an open
connection's `ConnectionFence` ticket follows the gate's current issue of its
namespace (re-captured on every check, capture and write), and its cached
service and credential delivery cell are kept across a revision move, so a
catalog change does not close it; a pending catalog fence, revocation and
service end still deny it. Grant-bound connections still pin their captured
ticket. The open backend
keeps no state from connect time: `catalog()` is
`airk_mcp::open::catalog(current choice)` on every `tools/list`, and each call
removes `index_ids`/`index_set_ids` from the arguments (arrays of strings,
else `INVALID_SCHEMA` before the service) and passes them as names. A service
refusal becomes a tool error with the same stable code the CLI reports.
Defaults and choice changes never change the credential generation, so the
gateway's cached service and its MCP sessions continue and the change
applies to the next request. Help is answered by the service against the
caller's open catalog. `list_indexes` is declared once among the canonical
read names (`remote::canonical_read_name`, which also gates the local JSON
API); the backend's catalog decides whether a session offers it. The
service does not emit `notifications/tools/list_changed`: its MCP sessions
hold no per-session notification handle, so an agent whose client caches
`tools/list` sees a choice change after it lists tools again or reconnects;
calls are decided by the service on every request either way.

A combined read failure answered only as `combined_read_unavailable` now
writes its full error chain to the owner-private raw log
(`service_logs::record_service_error`, kind `service_error`); the reply is
unchanged. Open members qualify their evidence against their own whole-index
scope with no Project: `QualifiedOrigin`/`RankedOrigin` carry empty
`project_ids` exactly for an agent-owned selection
(`QualifiedOrigin::validate_for`; `materialize_ranked_origin` admits it only
when the result's selection owner is `agent`).

Fixtures: `fixtures/split/agents/open_access.json` (selections, agent
observations, the open fingerprint, description cases),
`fixtures/split/agents/credentials_ledger_v1.json`, the
`agent_connection_defaults` group above.
Reviewed fixture change: `selection_authority.json` case
`selection_unknown_owner` used `"agent"` as its unknown owner; U106(d) makes
`agent` a known owner, so the case now uses `"robot"` (still refused at decode).

### 2.10 Per-index result counts, member timing and names (U107, U108) [served]

| Addition | Owner | Shape | State |
|---|---|---|---|
| `SharedBudgets.limit_per_index` | `airk_core::combined_reads` | optional `1..=100`, `default` + `skip_serializing_if` (last field), `null` refused; absent encoding is the pre-U107 one (`fixtures/wire/combined_budgets.json`, hand-written expectations including the allocation cases) | `allocate` gives each member exactly it (refusing a total above `limit`); `per_index_cap` computes the overall cap (default members × per-index, at most 100) |
| `limit_per_index` read argument | `airk_mcp::combined::limit_per_index_schema` | integer 1-100 on every combined (native and public catalog) and open read tool that takes `limit`, and on Workbench combined operations with `limit` (`--limit-per-index`); help/`tools help` show it from the schema; `airk tools call` passes it in `--args` (no flag) | The combined owner applies it and removes it before each member's native call; a one-index selection or open read applies it as `limit` |
| Refusal code | `airk_core::combined_reads::LIMIT_PER_INDEX_TOO_LARGE` | `combined_limit_per_index_too_large` | A tool error (`LimitPerIndexTooLarge`) |
| `ComposedMember.elapsed_ms` | `airk_kernel::combined_reads` | optional milliseconds, `default` + `skip_serializing_if`: present for read members, absent for unqueried and resumed-exhausted ones; documented timing (no identity input; normalized by the parity harness, whose clock fields already include `elapsed_ms`) | Measured per member read (`MemberInput.elapsed_ms`) |
| `ComposedMember.index_name`, `RankedReference.index_name` | `airk_kernel::combined_reads` | optional catalog display name, `default` + `skip_serializing_if`, from `CompositionRequest.index_names` (empty map: absent; the frontend fills it from the snapshot's index definitions for catalog, selection and open reads); never on `RankedOrigin`/`QualifiedOrigin`; no identity input; compared by parity harnesses | Served |

The continuation identity hashes the read arguments, so a present
`limit_per_index` binds the cursor and an absent one leaves every existing
cursor byte-identical.

Concurrent member reads (U107): `combined_frontend::member_runner` runs the
member reads of one combined read with at most the read's query concurrency
in flight (capacity 1 is the former serial loop) and yields them in
canonical member order. Each member checks the read's deadline when it
starts (a later start is an unqueried member, as before) and reads under
min(the read's remaining deadline, its allocation), measured from the read's
one start; the verification window opens at the first member that verifies.
An expired continuation in canonical order ends the read before later
members start. The composed result shape is unchanged.

### 2.11 No MCP credential and per-call scope (U110) [served: service, CLI, HTTPS MCP]

Decision: split-plan §2.1 U110 (15 November 2026). New file and wire
additions only; existing encodings are unchanged when the new parts are
absent.

| Addition | Owner | Shape | State |
|---|---|---|---|
| No `/mcp` credential | `airk-https` gateway | Any `Authorization` header is removed unread; Host, `Origin` and admin-cookie (`cookie_on_bearer_plane`) refusals are unchanged. Every request is the local agent session: reserved connection id `00000000000000000000000000000000` (never issued), an open selection of the endpoint's namespace with no stored default | Served. `credential_required`, `credential_refused` and `authentication_busy` are no longer emitted on the bearer plane. Credential issuance, revoke and the ledger stay compiled but unused until a separate removal step |
| `ToolSelection::Open.workspace` | `airk_core::service` | optional absolute path (`default` + `skip_serializing_if`, `null` refused, `agent_workspace::validate_path`) | Served by `service_runtime::open_reads`; `airk tools call --workspace` |
| Scope resolution | `service_runtime::open_reads` | named `index_ids`/`index_set_ids` (ids or names, union, ≤ 32 each); else the workspace default of the most specific stored folder containing `workspace` (Windows: case-insensitive, `/` and `\` equal); else refused `scope_required` (`service_http::SCOPE_REQUIRED`), whose message names `list_scopes` and `workspace` | Served |
| Result scope | read results | `structuredContent.read_scope` (and a JSON text copy; not on a receipt-bound multi-index body, which names its scope in `selection.scope_identity`) = `{source: "named"\|"workspace_default", workspace_folder?, index_ids}` | Served |
| `list_scopes` | `airk_mcp::open::list_scopes_tool` | renamed from `list_indexes`; optional `workspace` argument; first page adds `workspace_defaults` (every stored default) and, with `workspace`, `workspace_default` (the match or `null`) | Served |
| Workspace defaults file | `airk_core::agent_workspace` | `agent-workspace-defaults.json` in the service's private HTTP directory: `{schema: 1, namespace, entries: [{folder, index_ids, index_set_ids, applied_unix_ms}]}`, ≤ 256 entries, ≤ 4 MiB | New file; no existing format changes |
| `ControlMethod::WorkspaceScopeDefault` / `WorkspaceScopeDefaults` → `ControlResponse::WorkspaceScopeDefaults` | `airk_core::service` | `{folders, index_ids, index_set_ids}` (no ids clears) / `{}` → `{entries}` | Served; `airk scope default --workspace <folder>… [--index id]… [--set id]…` and `airk scope defaults` print `{"schema":1,"entries":[…]}`. The Explorer sets the default of every folder of its window from its applied search scope |
| MCP roots | HTTPS MCP session | When a read names no selectors and no `workspace` and the client declared `roots`, the session sends `roots/list` (once per session after initialization, refreshed on `notifications/roots/list_changed`, bounded 2 s wait) and uses the first `file:` root as `workspace`; no roots leaves the call unchanged | Served. Roots are deprecated by SEP-2577 in newer MCP protocol versions; explicit `workspace` is the primary path |
| Agent configuration | `airkctl::agents::config` | `agents connect` writes only the URL and `X-AIRK-Response-Mode: terse`; entries are recognized by URL. `agents list` classifies an entry still carrying `Authorization`, `headersHelper`, `http_headers_helper` or `bearer_token_env_var` as `https_unknown_connection` with a repair detail; `agents repair` strips those fields and the unused VS Code credential input. `--connection-id`/`--selection-file` on connect are refused; `--open` is accepted and ignored | Served |


**Open Workbench authority (Arbiter final plan, Steps 2–3).** The native
Workbench runner receives an explicit authority basis from its admitted
session owner: Project selection for catalog/window/Admin sessions, open named
whole indexes for the agent session. Client input, an empty Project array or a
plan cannot select this basis. The existing Project API/catalog remain
unchanged. Open plans validate with Core's open-selection rules, freeze their
outer index set and scope identity across prepare/execute, and refuse Project
selectors, per-step index narrowing/widening and member-availability changes.
Their operation catalog describes named indexes without Project-only schema
requirements; a catalog grants no read authority. An origin-bound open
follow-up requires that origin's index to be the already named singleton outer
scope, otherwise it reports the missing originating-index scope and starts no
narrowed read. Complete results, source bounds, original budgets, final delivery
receipts and no-replay behavior retain their existing owners. No wire fields,
existing digest inputs or persisted encodings change.

## 3. I2 — `airk` command contract

### 3.1 Inventory row

| Inventory | |
|---|---|
| Owner | `crates/airkctl`, module `src/contract/` (arguments, output, exit classes, version, session messages, capability catalog). C4 creates the crate with this module and a binary that serves only `--version` and `version` and answers every other command with exit 5 [P] |
| Consumers | Extension `src/airkctl/` facade (generated types), scripts, users, CI harnesses |
| Surfaces | Process arguments, stdout/stderr, exit status; `airk session` frames on stdin/stdout |
| Authorization | Runs as the invoking user; reaches the service only over I1 plus the §3.10 exceptions; the session refuses token-returning and pipe-only commands (§3.8) |
| Version | `i2_contract` integer, starting at 1; session `protocol` 2 (v1 stays with `airk service session` until it retires) |
| Unknown fields | Version document: consumers ignore unknown fields (forward compatibility of the handshake). Session frames, error lines and every other I2 record: `deny_unknown_fields` |
| Limits | Session: request frame 192 KiB, stdin 64 KiB, 64 args × 32 KiB, response 16 MiB, stderr tail 64 KiB, 8 in flight [V `session_protocol.rs:21-39`]; invoke deadline ≤ 120 s [P] (the 600 s installer exception ends, plan §6.5); event buffer 256 events / 1 MiB, separate from reply budgets [P] |
| Cancellation | Session `cancel {target}`; owner loss cancels read-only work and exits; accepted mutations continue under service ownership |
| Retry / recovery | Reads: native read-retry rules (C8 cases). Mutations: §2.4 receipts; the session never replays |
| Fixtures | `fixtures/split/i2/version.json`, `compatibility_matrix.json`, `exit_codes.json`, `error_lines.json`, `offline_operations.json`, `session_sequences.json`; `fixtures/wire/airkctl_session_frames.json`; `fixtures/cli-golden/` cases for every surviving command |
| Generation | U47 pilot: `schemars` JSON Schema → TypeScript, checked-in output, drift check (§3.11) |
| Lands in | C4 |

### 3.2 Argument conventions [P]

- Surviving commands keep their current names, arguments and output (plan §6.2);
  renames are those in commands.md (`runtime http-*` → `agents …`,
  `runtime …` → `service …`). New: `version`, `admin open|url`,
  `service start|stop|restart|status`, `agents launch|verify`, `service rpc`
  kept (P0 decisions).
- Global `--output <json|text>`. With `json`, stdout carries exactly one JSON
  document or the command's existing JSON stream. **Conflict:** ten
  commands already use `--output <FILE>` (nine `explorer` commands,
  `service logs` [V `docs/cli-reference.md:763-1180,6564`]); see Q1.
- Installation is found only through the I4 pointer. `--runtime-dir` and
  `--service-install-dir` stay as explicit user-supplied flags (P0 decision);
  the extension never passes them.
- Commands needing a running service start it automatically (§3.10 exception 2)
  unless a saved explicit Stop exists; then they exit 3 with guidance.

### 3.3 Output envelope [P]

Goldens require today's bytes, so I2 does not wrap native results:

| Stream | Content |
|---|---|
| stdout | The complete native result exactly as today (for a failed native read too, as `report_failure` prints it [V `main.rs:1263`]). With `--output json` on a text-default command: the structured value the text was rendered from. Never reduced |
| stderr, last line, `--output json` | `{"airkctl_error":1,"class":…,"code":…,"retryable":…,"retry_after_ms"?:…,"message":…,"native"?:{complete native failure or response}}`, message ≤ 4,096 chars; extends today's `AIRK_ERROR_FORMAT=json` line (`{"airk_error":1,"code","retryable","message"}` [V `main.rs:1256`]) under a new key |
| exit status | §3.4 |
| session `invoked` | `{ exit_code, class, stdout, stderr, error? }` — the same three channels in one frame |

### 3.4 Exit codes [P]

| Code | Class | Meaning | Mutation possible? |
|---|---|---|---|
| 0 | `success` | Completed | Yes, as requested |
| 1 | `refused` | The service answered a typed refusal (`Failure{code}`), or a native read failed with its complete result on stdout (today's 1 [V `main.rs:1247`]) | No |
| 2 | `usage` | Argument error (clap's existing 2) | No |
| 3 | `service_missing` | Not installed, not running and not startable, or saved explicit Stop | No |
| 4 | `incompatible_pair` | `airksvc`/`airk` version, protocol or record digest mismatch, or an incomplete installation | No (checked before any mutation) |
| 5 | `unsupported_capability` | `not_yet_served`, or an I2 contract/capability the caller requires is absent | No |
| 6 | `outcome_unknown` | Deadline or disconnect after a mutation was sent; recover by receipt | Maybe |
| 7 | `installation_unverified` | Pointer/record ownership, link or integrity check failed | No |
| 8 | `internal` | Bug or I/O failure inside `airk` | Unknown → treated as 6 by callers that mutate |

`fixtures/split/i2/exit_codes.json` maps native responses and failure points
to codes; C8's `native_outcomes.json` cases also drive it.

### 3.5 `airk version --output json` [P]

Local only: reads the I4 pointer and record, never starts or contacts the
service, so it works when the service is down.

```json
{"schema": "airkctl-version/1", "product": "AIRK Service", "version": "1.9.0", "channel": "stable",
 "i2_contract": 1, "i2_contracts_supported": [1], "i1_protocol": 1,
 "capabilities": ["session/2", "events/1", "journal/1", "tools/1", "explorer/1", "window-scope/1",
   "assistance/1", "handoff/1", "agents/1", "agents-launch/1", "agents-verify/1", "admin-launch/1",
   "offline-recovery/1"],
 "executable_sha256": "<64 hex>",
 "installation": {"state": "complete", "airk_version": "1.9.0", "pair": "exact", "install_id": "<32 hex>"}}
```

`airk --version` prints `airk <version>` (build receipt check
[V build.md A.1]). Capabilities are the reviewed list of served operations of
this exact pair; an unserved handler's capability is absent.

### 3.6 Compatibility matrix (`fixtures/split/i2/compatibility_matrix.json`)

The extension decides from contract version and capabilities, never from
product version ordering (plan §4.2). Every row is a reviewed expectation.

| # | Extension supports / requires | `airk` reports | Pair | Expected |
|---|---|---|---|---|
| 1 | I2 {1}; requires `session/2`, `tools/1` | 1.9.1, I2 1, superset of caps | exact | Compatible (product versions differ) |
| 2 | I2 {1} | I2 2 only | exact | Incompatible: unsupported contract version; both versions shown; no session started |
| 3 | I2 {1, 2} | I2 1 | exact | Compatible on 1 |
| 4 | Requires `window-scope/1` | caps lack it | exact | Incompatible: missing required capability |
| 5 | Optional `assistance/1` | caps lack it | exact | Compatible; Assistance disabled with reason |
| 6 | — | unknown capability strings | exact | Ignored |
| 7 | — | I2 1; record names `airk` 1.9.0, `airk` 1.9.1 | mismatch | Every service command exits 4 before any I1 mutation; the test asserts the fake service received no mutating method and no journal entry |
| 8 | — | `Health.executable_sha256` ≠ record | mismatch | Exit 4 before mutation |
| 9 | — | malformed or oversized version document | — | `installation_unverified` state; do not execute further |

### 3.7 Session v2 framing and events [P]

Framing stays: 4-byte big-endian length, then JSON, one codec
(`service_ipc` → `airk-ipc` [V `service_ipc.rs:30-71`]). Replies keep the v1
shape `{id, outcome}`; events are `{event: {...}}` (disjoint keys).

| Request | Reply | Notes |
|---|---|---|
| `hello { protocol: 2, client: {name, version}, i2_contracts: [..] }` | `hello { protocol, version, i2_contract, capabilities, executable_sha256, service_instance?, window_id? }` | First request; anything else first → `session_protocol_mismatch` [V v1 rule] |
| `invoke { argv, stdin?, deadline_ms }` | `invoked { exit_code, class, stdout, stderr, error? }` | Allowlist per §3.8 |
| `control { method }` | `control { response }` | Metadata relay; no `runtime_dir` (pointer); `Connect`/`ConnectScoped` refused `console_brokerage_forbidden` [V `console_client.rs:41`] |
| `cancel { target }` | `cancelled` | v1 semantics [V `session.rs:13-22`] |
| `subscribe { topics: [status, jobs, assistance], cursor? }` / `unsubscribe` | `subscribed { cursor }` | Cursor `{service_instance, window_id, native: EventCursor}`; another instance/window → `event_cursor_scope_mismatch` |
| `scope_select { selection: {namespace, expected_catalog_revision, index_ids, project_ids} }` | `scope { scope_identity, catalog_revision, expires_at_ms }` | W4 (U77); no catalog grant id |
| `scope_release {}` | `scope_released` | W4b; idempotent |
| `assistance_ack { through }` | `acknowledged` | W7 |
| `handoff_publish { handoff, ttl_ms }` | `handoff { handoff_id, expires_at_ms }` | W8 |
| Any window-plane frame refused by the service | `refused { code, retryable }` | For example `window_scope_not_granted`, `scoped_read_unavailable`, `assistance_ack_ahead`, `handoff_oversize`; nothing changed |

Event kinds: `status`, `job`, `assistance_draft`, `resync{reason: overflow | native_gap | service_restarted}`, `closing`. Overflow drops the buffer
and emits one `resync`, never a gap disguised as history. A service restart
(new `Health.instance`) re-opens the window (new `window_id`), drops the
Assistance queue and scope grant, fails in-flight reads with
`service_restarted` (retryable), and leaves accepted mutations to receipts.
Deadline and owner-loss tests use the injected `Timing`/clock seam
[V `session.rs:51-66`] and observed events, no sleeps.

Window-scope reads (amendment, selection authority S1b; U99 Q4). While a W4
grant is held, an `invoke` whose read names no explicit selection calls M3
with `selection: Window{..}` fenced to the session's instance; the lease
reaches the in-process command only through the `cli::Io` window seam, never
an argument or output. When that read is refused `scoped_read_unavailable`
and the catalog (read with `CatalogDetail` of the first selected index) is
at another revision in the same namespace, the session re-selects once: the
same indexes and projects at the current revision (W4). If that is granted it
retries the read once and returns the retry's outcome unchanged, refused or
not; otherwise it returns the first outcome. It never re-selects twice for
one read.

### 3.8 Session admission and the token rule

- The session never returns bearer tokens, connection grants, launch codes or
  window leases. `agents credential`, `admin url` and `service uninstall` are
  refused with `session_command_refused` [P]; they are one-shots only.
- `Connect`/`ConnectScoped`, upgrade checkpoints, `HttpEnroll` and A1 are
  refused on the `control` relay.
- (1.8.34, U103) The `control` relay forwards exactly the methods whose row
  in the operation table (§4.3) lists the `session` surface; every other
  method is refused with `session_command_refused` before it reaches the
  service. `airk` reads the checked-in table (its `NativeReadScoped` row
  is the `NativeRead` variant); W5 `AssistanceWindows` stays relayed under
  the window plane's own contract, and the other window-plane frames keep
  their own frames and are never relayed.
- Fixture `airkctl_session_frames.json` asserts these refusals and that no
  frame in any sequence contains a 64-hex token field.

### 3.9 Offline recovery operations (U75)

Run by `airk` while the service is down. None opens indexes, registries or
stores; each first verifies the pointer and record (§5).

| Operation | Command [P] | Owner-private inputs | Effect | Today [V] |
|---|---|---|---|---|
| Record an error | `service record-error` | Raw job-error ring under the logs location | Bounded append (M14 when running) | `service_logs/raw.rs:122` |
| Abandon a stuck lifecycle record | `service abandon-lifecycle` | Lifecycle record — **in the registry today**, see Q2 | Mark abandoned | `lifecycle.rs:86` opens `ServiceRegistry` |
| Reset login startup | `service reset-startup` | `startup-<sha>.json` crash-circuit file | Delete | `commands.rs:783` |
| Recover from an expired issuer | `service issuer-rotation recover` | `http-1/` identity, rotation lock; refuses if the service answers `Health` | Quiescent rotation | `http_rotation.rs:87` [V 3e.5: it does read the registry (`saved_endpoint` opens `ServiceRegistry::open_saved` for the namespace), takes the install lock and `quiescent(install)` exclusion, and stages bundles with `TlsIdentity`; not served yet] |
| Read login status | `service login status` | OS login manager, login receipt | Read | `service_manager.rs:459` |
| Add/remove AIRK certificate trust [3e.5] | `service trust inspect\|install\|remove` | Endpoint descriptor, public issuer certificate, trust ownership receipt and its lock, issuer-rotation lock and record | OS trust store with its consent dialog | `airk_process::cert_trust` (moved from `http_endpoint/trust.rs`, U90) |

The crate that owns these OS adapters under U27's edge limit is Q3.

### 3.10 Uses that are not pipe requests (plan §6.3, five exceptions)

| # | Exception | Inputs | Contract rule [P] |
|---|---|---|---|
| 1 | Read the install pointer and record | §5 files | Owner, link and size checks before parsing |
| 2 | Start `airk` detached | Record's `airk` path and digest | Verified image; owner-private start request (§5.6); explicit vs automatic mode decided by the service, so `airk` never reads the registry's Stop flag |
| 3 | Credential helper reads the token file | Owner-private token file | Never starts the service or enrolls; `agents launch` reuses this path to place the credential in the client's environment (P0 decision). Unused by agents since U110 (§2.11); kept until the credential machinery is removed |
| 4 | Read logs while the service is down | Log location from the record | Bounded reads |
| 5 | Delegate `service uninstall` | Setup operation file (§5.5) | One-shot only; hand off, then exit |

### 3.11 Generation pilot (U47) and drift check [P]

- `schemars` derives on `src/contract/` types with hand-written format
  annotations for identities and digests (rules in `try_from` newtypes are
  invisible to generators [V pilot]).
- `cargo test -p airkctl --lib contract_schema` compares the rendered schema
  with `packages/vscode/src/generated/i2.schema.json` and, on mismatch, writes
  the observation to a temporary file and fails (never rewrites);
  `python scripts/dev/contract_types.py i2 --check|--write` renders `i2.ts`.
- Pilot scope: version document, error line, exit classes, session v2 frames;
  widened only if no false types appear (u64, `Option` presence, pilot W2/W4).
  Semantic rules stay hand-written and fixture-tested.

### 3.12 Exact agent-entry removal input (R01)

The additive `airk agents remove --entry <JSON>` input landed before its
handler and extension consumer. Each repeatable argument is one complete
native `agents list` `entries` row (`Entry`, owned by
`crates/airkctl/src/agents/config/classify.rs`), not a finding or a reduced
path/key object. The existing camel-case report representation is unchanged:
`agent`, `scope`, `file`, `containerPath`, `serverKey`, `transport` and explicit
`status` (including null), with the existing optional `command`, `url`,
`connectionId`, `root` and `collection`. Strict input decoding rejects unknown
fields, missing required fields, unknown enum values and noncanonical IDs.
Custom server/container keys remain exact strings: a proven helper or launcher
can establish ownership without an `airk` key prefix. The same Rust type emits
the I2 schema and generated TypeScript; consumers add no handwritten mirror.

The selected-removal handler and extension consumer enforce these rules:

- `--entry` conflicts with `--connection-id`. Every supplied row must identify
  exactly one current recognized row in the files enumerated by the command's
  project/user scope. Duplicate, absent, changed and out-of-scope targets are
  refused without widening selection; an empty or failed selector never falls
  back to removal of all entries. Existing explicit removal forms remain.
- Revalidate the complete observed row against live source inside the existing
  config-edit boundary before deletion. Match all observed fields, including
  transport, status and optional identities/locations. This is observed
  identity/classification equality, not arbitrary declaration-byte equality.
  Preserve unselected source bytes and retain the existing VS Code credential
  input cleanup rule: remove an owned input only when no surviving entry uses it.
- Existing session limits remain: 64 invocation arguments, 32 KiB per argument
  and 192 KiB per request frame. Validate raw selector size before decoding in
  one-shot and session commands. Refuse an oversized row, rather than omitting
  fields or splitting into broader deletion requests. No source parser limit
  or result representation changes in this step.
- Preserve the existing `schema: 1`, `actions` and `blockers` removal result.
  Every selected target's error remains visible; partial action errors are not
  an overall success message or a reason to try unrestricted removal.
- Advertise `agents-entry-remove/1` in version/session capabilities only once
  the actual handler is served. Extension consumers require that capability
  from the verified CLI and refuse selected removal on older clients, with
  a clear reason and no unrestricted fallback. Product-version comparison is
  not a capability check.

The contract-only step added the native schema and independent decoding cases
in `fixtures/split/agents/entry_remove_cases.json`; the following handler step
serves `--entry` and advertises its capability. It preserves I1/MCP, persisted
state and existing list/removal output shapes. Actual subprocess/session and
configuration-edit regressions cover selected removal and source revalidation.
Composed Reconnect preserves the pre-confirmation removal rows, rejects changed
targets, and reports partial errors or unavailable evidence without success.

### 3.13 Approved D8 decision: retaining displaced agent configuration

**Option A approved by the user, 13 November 2026; not implemented.** The P1
late-publication observation selected five tests: the absent-target no-clobber
and no-op observer controls passed; in-place user edits and editor replacements
were overwritten, and a user deletion was recreated, each reported `Ok(true)`.
The existing check-before-staging is not content compare-and-swap. This section
defines the approved private state/workflow boundary. Land the Rust-owned
receipt and independent recovery fixtures before writer consumers; the privacy,
exclusion and native recovery proof gates below remain prerequisites. Approval
does not qualify an OS/filesystem or change the current I2 schema.

The user selected “Retain displaced files with private recovery receipts
(proposed option A)” in response to the concrete A/B decision. This satisfies
[AGENTS.md](../../AGENTS.md)'s requirement to ask before changing a persisted
format without a recorded contract decision. The contract adds separately
identified state beside agent files; it neither adopts nor rewrites an existing
installation format. Preserve the explicit refusal/manual workflow on paths
where the required privacy, exclusion or native guarantees cannot be proved.

#### Approved option A: retain the displaced object and report conflicts

The owner remains `airkctl::agents::config::io`; the service, extension and MCP
never write these files. A later implementation must land the owning Rust
receipt and independent recovery fixtures before its writer. Automatic
replacement of an existing configuration is permitted only with the following
retention protocol. Absent-target creation keeps no-clobber publication.

| Decision | Proposed value |
| --- | --- |
| Location | `<target parent>/.airk/agent-edits/v1/<transaction-id>/`, on the same filesystem/volume as the target, under the existing reserved `.airk` path component. Own only the new `agent-edits/v1` subtree: never adopt, replace or change an existing `.airk` owner, state, permissions or unrelated contents. One transaction owns `receipt.json`, `prepared` and the actual displaced object, named `before` (Windows) or occupying `prepared` after Unix exchange. A subtree ownership marker binds the user, root identity and schema; never adopt an existing unmarked or inconsistent subtree. An unsafe or incompatible existing `.airk` root causes refusal. |
| Privacy and identity | Verify/open the parent and retention directories without following redirects; Unix root/transaction directories are 0700 and metadata is 0600; Windows uses an owner-private native boundary. Refuse when that boundary cannot be established. Record directory and file identities using native stable identifiers, not path equality alone. Retained contents, paths and hashes are private and never telemetry. |
| Receipt identity | New schema `airk.agent-config-edit/1`, random 128-bit transaction ID, owner SID/UID, root and parent directory identities, exact target basename, operation (`connect`, `repair`, `remove`), observed original identity/length/SHA-256, prepared identity/length/SHA-256, primitive, state and sequence. Post-operation observations add retained/target identities, lengths, bounded content observations and native error code. Relative artifact names are fixed; no receipt-supplied arbitrary restore/delete path. A receipt is evidence to revalidate, not authorization to mutate the target. |
| Bounds before effects | Per target-parent retention root: at most 16 undiscarded transactions, 64 MiB of observed retained/staged content and a 64 KiB receipt bound. Reserve 2 MiB plus 128 KiB metadata headroom and check available disk before staging/publication; account for pending reservations under one local admission lock. Each original/prepared input retains the existing 1 MiB limit. Refuse excess admission before touching the target; do not evict old transactions. |
| Lifetime | No expiry, age-based deletion, startup sweep or automatic cleanup, including successful replacements. Existing open writers can still modify the displaced object. The user explicitly discards a named transaction directory through their OS file manager/terminal after reviewing its location and risk; v1 adds no native discard command or automatic restore. Ordinary uninstall/reset does not imply permission to remove these archives. |
| Unsupported hosts/volumes | Refuse existing-file modification with an actionable manual-edit message when private retention, same-filesystem placement, required native semantics or durability cannot be established. No fallback to overwrite rename, copy/delete, cross-volume move or a lock that other editors do not honor. Initially qualify local filesystems only; do not infer network/FUSE/filesystem-extension support from the OS name. |

**Exclusion proof is required before writing source-derived bytes or metadata.**
The live ingestion walker deliberately uses `hidden(false)` in
`crates/airk-ingest/src/source_scope.rs`; a dot-prefixed archive name is not
an exclusion. `airk_ingest::excluded` in `crates/airk-ingest/src/lib.rs`
already reserves the `.airk` component. That observation motivates the location
above; it does not prove every ingestion/read route applies the exclusion.
Directory mode 0700 or an owner-private DACL also does not keep a same-user
indexer out.

Before creating a receipt, staged configuration or before-image, prove that
the actual subtree is excluded from ordinary discovery, bounded/direct-file
indexing, explicitly selected roots and auxiliary extraction/indexing paths.
The proof must also cover public read/discovery/API scope: retained contents,
original locations, basenames, hashes, receipt metadata and derived evidence
must not become source inventory, source counts, symbols, chunks, search hits,
continuations or directly addressable indexed reads. Only the authorized
native edit result/manual recovery guidance may disclose the private
transaction location; these archives never become an MCP evidence source.

Independently prove the subtree is excluded from ordinary Git staging and
packaging/publishing eligibility at that target location before retaining any
content. A kernel hard exclusion does not establish Git ignore or package
rules. Do not edit user ignore files automatically, weaken ignore rules, rely
on a developer remembering not to stage the directory, or silently change the
target location. If any required exclusion cannot be proved, or root/private
ownership is unsafe, refuse automatic existing-file editing and offer the
manual workflow. Exact mechanisms and per-path regressions remain prerequisites
for implementation; no new kernel behavior or complete exclusion qualification
is claimed by this proposal.

The 2 MiB reservation follows the existing 1 MiB input and prepared-output
bounds, rather than raising a parser limit. These are **admission bounds**:
a previously open writer can enlarge the displaced object after retention,
including beyond 1 MiB or the root budget. Preserve that whole object, stop
new admission when the observed budget is exceeded, and disclose the excess;
never truncate it, reject its writes or delete it to enforce a quota. This
proposal cannot promise a hard disk cap against uncooperative external writers,
nor a global cap across arbitrarily many target-parent directories. Approval
must explicitly accept these limits and the manual-discard burden.

The root marker and receipt are new versioned private formats, with exact
encoding/identity fixtures required before consumers. Their proposed fields
are not another handwritten I2 mirror. Unknown versions, missing artifacts,
identity mismatches and incomplete receipts cause refusal and preserve all
objects; they never trigger an inferred restore, replay or deletion.

#### Native publication and recovery obligations

The Windows candidate is `ReplaceFileW` with a transaction-owned backup path
on the same volume. Its documented failures distinguish 1175/1176, which can
leave original names, from 1177, which can leave the displaced file under the
backup name while the replacement remains separate. The implementation must
observe those identities after failure and retain both files; an error is not
proof that nothing changed. `REPLACEFILE_WRITE_THROUGH` is documented as
unsupported, so durable receipt/directory ordering needs separate proof.
Do not ignore ACL/attribute merge errors. [Microsoft ReplaceFileW reference](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-replacefilew).

The Linux candidate is `renameat2(RENAME_EXCHANGE)` through opened directories;
it exchanges existing names and therefore retains the displaced object at the
staged name. Missing target, unsupported flags/filesystem and cross-mount
operations refuse. Open descriptors survive a rename: retaining the displaced
object does not make its future contents immutable. [Linux man-pages rename reference](https://man7.org/linux/man-pages/man2/rename.2.html).

The macOS candidate is `renamex_np`/`renameatx_np` with `RENAME_SWAP`, only on a
qualified volume supporting swap rename. Apple exposes a per-volume support
key and documents flagged swaps as unsupported for the cited FSKit handler;
do not substitute ordinary rename when a swap is unavailable. These are API
and capability references, not AIRK tests of macOS behavior. [Apple swap support](https://developer.apple.com/documentation/foundation/urlresourcekey/volumesupportsswaprenamingkey),
[Apple FSKit rename limitations](https://developer.apple.com/documentation/fskit/fsvolume/handler/renameitem(_:indirectory:named:to:indirectory:overitem:context:replyhandler:)).

Before publication, stage/sync the proposed bytes and write/sync a `prepared`
receipt. Persist `publication_started` before invoking the native primitive.
Then inspect the current target, staged path and retained object; update/sync
one of the following states without removing any artifact:

- `published_retained`: observed publication matches the prepared object and
  the retained before-image matches the reviewed original at that observation.
  This records an observation, not permanent immutability or future ownership.
- `conflict_retained`: the actual displaced identity/bytes differ from those
  reviewed, including a replacement or later write. Keep the actual displaced
  object, report its private location and stop; the proposed bytes may already
  be at the target. Never claim that nothing was written.
- `outcome_unknown`: publication, durable recording or identity reconciliation
  cannot be established. Keep all objects and the native error; no retry or
  automatic rollback. A crash at `publication_started` enters reconciliation
  of the existing artifacts, never replay of the original edit.
- `refused_retained`: observations prove publication did not occur. Preserve
  the transaction for explicit user discard; leave the current target alone.

A late deletion must not be recreated: exchange/replace requires the existing
target. An oversized, continuously changing or unreadable displaced object is
retained intact with incomplete-observation/conflict status; bounded readers
must not manufacture a complete hash. Later inspection revalidates live
identity/content instead of treating an earlier hash as an immutable archive.
No state authorizes moving a before-image over a newer target. Recovery is
human-directed review, not blind rollback, automatic merging or automatic
discard. Exact error/durability handling remains an implementation proof gate.

Existing I2 `ErrorLine`, exit classes and `schema: 1` action/result shapes can
remain unchanged: use the existing refusal/error fields for a known conflict
and outcome-unknown class where an operation result permits it, with bounded
transaction/path guidance in the existing message. Partial action errors remain
visible. Do not add fields, claim overall success, leak content or mint a new
capability until the protocol and each caller's unknown-outcome handling pass.
If existing result shapes cannot represent the distinction faithfully, stop
for a separate I2 contract step instead of silently collapsing it.

#### Alternative and required acceptance evidence

**Option B:** refuse automatic edits of existing agent files; preserve list/read
and safe absent-file creation, and require the user to apply the proposed edit
manually. This avoids retained source copies but changes Connect/Repair/Remove
and Reconnect behavior and therefore needs an explicit product/workflow choice.
Adding another last-byte check or advisory lock alone closes neither option.

The present late-write regressions require concurrent bytes/deletion to remain
at the canonical path. Option A deliberately allows an already-published
proposal there while preserving the actual displaced source separately and
reporting conflict. Its expectations may change only in a distinct behavior
step implementing this approved archive contract, retaining the original failed
receipt and adding independent target/archive/outcome expectations; never
relabel their current failures as passes. Deletion remains canonical absence.

Before calling option A implemented, qualify actual target/archive identities,
in-place writes, editor replacements, deletion, absent-target creation,
retained open-writer changes, repeated/concurrent edits, privacy and metadata,
all indexing/read-scope and Git/package exclusions before retention, capacity
refusal, unsupported volumes, every native failure phase, interruption
between durable states, receipt failure after publication and explicit manual
discard. Windows/Linux/macOS results are separate. Whether the native
primitives, durability and privacy guarantees satisfy every failure case is
**unproven**; a failed proof blocks that platform/volume rather than weakening
preservation. No platform campaign or protocol implementation accompanies this
proposal.

## 4. I3 — Admin HTTP contract

**This section is the written input to the independent security review
(U38, amended by U55). No admin code is written before that review; a high or
critical finding stops for the user.**

### 4.1 Inventory row

| Inventory | |
|---|---|
| Owner | Service admin module beside `http_gateway*` in `airk-cli` (sessions, anti-forgery, embedded assets, admin dispatch, operation table); shared result types keep their native owners |
| Consumers | `packages/admin` browser adapter (generated I3 types), `packages/ui` through that adapter |
| Surfaces | `https://127.0.0.1:<port>/admin/` and `/admin/api/v1/` on the existing listener; served even without a catalog gate (P0 decision; Genesis on first start) |
| Authorization | Launch code → session cookie → anti-forgery token, plus Host/Origin/Fetch-Metadata rules (§4.5–4.7); per-operation rule in the table |
| Version | Path version `v1`; envelope `schema` field; breaking change → `v2` |
| Unknown fields | Request bodies `deny_unknown_fields`; responses carry complete native results |
| Limits | Request body ≤ 64 KiB (search ≤ 64 KiB); response ≤ 32 MiB (`OUTPUT_BYTES` [V `http_gateway.rs:67`]); existing connection caps 128/handshakes 32 [V :64-65]; streams §4.8 |
| Cancellation | Client abort cancels delivery only; accepted work continues and is recovered by receipt |
| Retry / recovery | Mutations use the service journal with a server-generated key (§2.4); the page shows submitted/accepted/completed/refused/unknown |
| Fixtures | `fixtures/split/i3/admin_operations.json`, `admission_cases.json` (+ independent generator `admission_cases.py`), `envelopes.json`, `headers.json`, `launch_exchange.json` |
| Generation | U47 pilot: `cargo test -p airk-cli --lib admin_contract_schema` → `packages/contracts-gen/i3.schema.json`; `python scripts/dev/contract_types.py i3 --check\|--write` → `i3.ts` |
| Lands in | C5 (specification and fixtures); handlers in Phase 5 |

### 4.2 Routes [P]

| Route | Method | Session | Purpose |
|---|---|---|---|
| `/admin` | GET | no | 308 to `/admin/` |
| `/admin/` | GET | no | Static shell; without a session it shows only "Open with `airk admin open`" and makes no data call |
| `/admin/launch` | GET | no | Static entry page for the code exchange (§4.5) |
| `/admin/assets/<name>` | GET | no | Embedded files looked up by exact name in the sealed inventory; no filesystem path, so no traversal |
| `/admin/api/v1/session` | POST | no (code) | Exchange code → cookie + anti-forgery token |
| `/admin/api/v1/session/logout` | POST | yes | End session |
| `/admin/api/v1/call/<operation>` | POST | yes | Every read and mutation in the operation table |
| `/admin/api/v1/events` | POST | yes | Bounded streamed NDJSON (fetch stream, so the anti-forgery header can be sent) |

Any other path under `/admin` → 404. Path rules: ASCII only; refuse `..`,
`%2e`, `%2f`, `%5c`, backslash, `//`, trailing dot segments, query on API
routes.

### 4.3 Operation table schema

One checked-in Rust table in the admin module, compared with the reviewed
`fixtures/split/i3/admin_operations.json` [P]:

| Column | Meaning |
|---|---|
| `operation` | Stable id, for example `service.stop`, `search.call`, `storage.purge` |
| `method` | The `ControlMethod` variant or canonical read handler it calls (one handler; no browser copy) |
| `plane` | `management` \| `evidence` (evidence never queues behind the metadata actor, plan §4.5) |
| `surfaces` | Subset of `pipe`, `airk`, `session`, `admin` |
| `authorization` | `owner_pipe` \| `window_lease` \| `admin_session_csrf` |
| `effect` | `read` \| `mutation` \| `destructive` (destructive = native draft → preview → apply-with-digest + typed confirmation) |
| `idempotency` | `read` \| `request_key` \| `operation_digest` \| `natural` |
| `conformance` | Applicable simplification-plan §4.6 properties P1–P9 |
| `never_over_http` | true → must not appear under `/admin` |

Tests: every `ControlMethod` variant appears exactly once (exhaustive match,
not a registry walk); every `admin` row has a handler and a conformance entry;
no `never_over_http` row has a route.

#### 4.3a Amendments (Phase 5b, admin mutations and search)

- **Rows whose `method` names no `ControlMethod`** are served through one
  reviewed mapping in the admin module (`admin_plane::operations::MAPPINGS`,
  tested against a hand-written copy): `HttpConnectionInfo` →
  `AgentConnectionInfo` (M15); `HttpConnectionOwnership` →
  `AgentConnectionOwnership` (M16); `LogsExport` → `Logs`;
  `HttpTrust.Inspect` → the read-only trust inspection `airk runtime
  http-trust --action inspect` ran, through the same callers, in the service
  (body exactly `{"http_trust":{"action":"inspect"}}`; failure 409
  `operation_failed` with `native: {message}`); `StorageInventory`,
  `StoragePurge` and `LoginStartup.*` → `not_yet_served` (Phase 7: no service
  handler; login startup is offline in `airk`, U75). Every other admin
  row's `method` is a `ControlMethod` variant (checked by the same test).
- **Keys.** For `Enqueue`, `ConfigureProject`, `Retry`, `PlanCreate`,
  `CatalogPolicyResume` and `Lifecycle` the admin handler reads
  `RequestEpoch` and generates `caller` and `nonce`; a body naming `caller`
  or `key` is 400 `admin_malformed_request`. `Enqueue` and
  `ConfigureProject` go through M5 → M7 → M8 as `airk` sends them; the
  other keyed methods carry their key directly. A lost reply is resent once
  with the same key or nonce; a second loss is 503
  `service_request_outcome_unknown` (`retryable: false`).
- **`request` in the success envelope** is present on every successful
  mutation: the key's nonce for keyed methods, the named journal nonce for
  `requests.submit`/`requests.forget`, and otherwise a server-generated nonce
  that names the admin request only (no journal entry). `state` is
  `accepted` for a job without an outcome or `LifecycleAccepted`, else
  `completed`; a refusal carries no `request`.
- **Lifecycle (U85).** `service.stop`/`service.restart` answer the complete
  `LifecycleAccepted` record; the service then exits, ending every admin
  session. A restart is completed by the client that starts the service; the
  result carries no added note.
- **Destructive rows** answered `not_yet_served` until U98 (§4.3b) defined
  the typed confirmation.
- **Search** (`search.call`) accepts only the `unselected` (help) and `admin`
  selections from the browser; any other is 400.

#### 4.3c Amendment (U103, 13 November 2026): the Explorer's status, usage and job actions

- `session` is added to `catalog.policy_status`, `catalog.split_status`,
  `usage.document`, `logs.recent`, `indexes.watch`, `indexes.pause`,
  `jobs.enqueue`, `jobs.retry` and `jobs.cancel`, and a read row
  `indexes.watch_state` (`Watch`; pipe, airk, session) is added. The
  admin pages read watch state through `indexes.progress`.
- The session column is enforced by the `airk` session relay (§3.8).
- Status: a read that the catalog refuses for lack of read authority answers
  `index_error.code = "index_read_unavailable"` with `index_state:"unknown"`
  and the index's current `work` observation (one `Progress` read), instead of
  `index_worker_unavailable`.

#### 4.3b Amendment (U98, 12 November 2026): request identities and typed confirmation

Two optional columns, both in the reviewed fixture:

| Column | Meaning |
|---|---|
| `request_key` | `{mode, caller?, key}`. Paths are dotted field names inside the method's own object, 1–4 lowercase segments. |
| `confirmation` | Present exactly on `destructive` rows: `catalog_target`, `split_original_index`, `plan_id` or `storage_target`. |

- **`generate`** (keyed mutations and the draft/preview reads:
  `catalog.preview`, `catalog.index_setup_draft`, `catalog.split_draft`,
  `catalog.grant_draft`, `catalog.source_draft`, `catalog.split_recover`).
  - A body that names a field at a rule path is 400
    `admin_malformed_request`.
  - The service reads `RequestEpoch`, fills a fresh caller (where the row
    names one) and key, and keeps them in the admin session under a new
    review token. A session holds at most `MAX_REVIEWS_PER_SESSION` (32)
    tokens; the oldest goes first.
  - In the native result, every object whose `key` equals the generated key
    loses that `key` and the `caller` beside it. The service keeps that
    caller under the same token. These request identities are the only
    fields removed: they are transport identities in the sense of the parity
    rule.
  - The success envelope carries `review: <token>`.
- **`review`** (`catalog.apply`, `catalog.index_setup_apply`,
  `catalog.split_apply` and the receipts).
  - The body is a `ReviewedCall` `{method, review, confirm_text?}`. The method
    omits the rule paths.
  - The service fills the identity the token holds. An unknown token, or one
    belonging to another session, is 400 `admin_review_unknown`: run the
    review again.
  - Tokens are not consumed. A repeated apply carries the same key, and the
    native key idempotency answers it; receipts stay readable for the
    session's life. Logout, expiry and restart drop them.
- **Typed confirmation.**
  - A destructive row needs `confirm_text` of at most 256 bytes, except a
    `catalog.apply` whose operation creates, renames or adds.
  - The service reads the target's current display name and compares it
    exactly; a mismatch is 400 `admin_confirmation_mismatch` and nothing is
    sent. Targets:
    - `catalog_target`: the index or index set (`CatalogDetail` at the
      request's expected revision) or the grant id;
    - `split_original_index`: the original index's name;
    - `plan_id`: the first 12 hexadecimal characters of the plan id;
    - `storage_target`: the location path as the inventory lists it.
  - The native digest check still decides whether the reviewed draft is
    current.
  - `airk` takes the same text as `--confirm <name>` and applies the same
    comparison before it sends.
- **New rows:**
  - `catalog.source_draft`, `catalog.source_observation`,
    `catalog.pending_source`, `catalog.source_resolve`;
  - `catalog.grant_draft`;
  - `catalog.split_source_state`, `catalog.split_receipt`,
    `catalog.split_recover`, `catalog.split_recovery_receipt`;
  - `catalog.policy_resume_receipt`;
  - `usage.document`.

### 4.4 Envelopes [P]

- Success: `{"schema":"airk-admin/1","ok":true,"operation":…,"result":<complete native result>,"request"?:{nonce,state},"review"?:<token>}` (`review` per §4.3b).
- Failure: `{"schema":"airk-admin/1","ok":false,"error":{"code","class","retryable","retry_after_ms"?,"native"?:<complete native response>},"review"?:<receipt-only recovery handle>}` (`review` only under §4.4.1).
- HTTP status: 200 ok; 409 native refusal; 400 malformed; 401 no or expired
  session; 403 host/origin/fetch-site/anti-forgery; 404 unknown route or
  operation; 413 too large; 503 draining or `not_yet_served`; 500 internal.
  The body is always the envelope (no HTML error pages).

R04 conformance target (handler repair pending): native catalog/source-change
unknown outcomes are nonretryable `unavailable` failures (503), not completed
mutations; source-change busy is a refusal (409). Keep complete native evidence
except session-owned caller/key fields. Reviewed Make readable/setup applies
retain their existing receipt token. Independent typed cases and accepted/
completed controls are in `fixtures/split/i3/native_outcomes.json`.

#### 4.4.1 Approved R04 receipt-only recovery handle

**Narrow D8 exception approved by the user, 13 November 2026.** This
authorizes the optional I3 failure handle and capacity code below, with their
receipt-only custody and existing capacity/lifetime. It changes no I1/MCP,
digest input, persisted format, installer identity or other wire contract.
The contract step lands before adapter/UI consumers; contract availability
alone does not mean that the running handler has implemented recovery custody.

Source review found a further required recovery boundary: `catalog.policy_resume`
and `catalog.split_recover` generate their mutation identity before dispatch,
while `catalog.policy_resume_receipt` and `catalog.split_recovery_receipt` require
a session review token. A native unknown result or double-lost reply currently
returns without that token. Redacting and discarding the identity prevents the
supported receipt lookup. A generated-read preview returning an unexpected
unknown response is defensive coverage, not evidence of this mutation route.

Approved boundary:

- Add optional top-level `review` to `FailureEnvelope`, a canonical opaque
  32-hex handle. Keep `ok:false`, 503/`unavailable`, `retryable:false`, complete
  redacted native evidence when observed, and no completed `request` progress.
  A lost reply invents no native answer. Existing failure fixtures stay valid
  when the field is absent; the current browser parser already retains extra
  envelope fields, but older UI does not gain receipt controls automatically.
- Initially cover the two generated mutation/receipt pairs above. Pin their
  applicability independently. Bind an unknown-result handle to its original
  caller/key, session/service lifetime and the matching receipt operation only;
  it cannot authorize apply, recovery mutation, a different receipt or replay.
  Existing reviewed calls continue using their original token.
- Reserve recovery custody before the mutation is sent, within the existing
  review/session capacity and lifetime. Refuse before effects if custody cannot
  be reserved; do not enlarge limits. Use a typed `admin_review_capacity`
  refusal (409/`refused`, nonretryable) for this pre-dispatch condition. On normal success preserve the
  existing success-token behavior; ordinary no-effect refusals and failed
  generate/read drafts receive no recovery handle. Release unused reservations.
- Preserve current keyed resend rules and exact identities. Receipt lookup is
  read-only; the handle never creates a new key, replays a mutation, persists a
  browser secret or survives the existing session/service lifetime. Session
  end/expiry invalidates it; this is not a new durable recovery-state contract.
- Land the Rust-owned I3 definition, code/applicability fixtures and generated
  schema/TypeScript before adapter/UI consumers. Validate actual native handler
  outcomes, both lost replies, capacity-before-effect refusal, redaction,
  cross-operation/session rejection, expiry, and old/new envelope parsing.
  UI reports unknown and offers the matching receipt read; it never advances
  setup/Make readable or offers replay based on this handle.

The owning Rust I3 definition validates the optional field, unknown-outcome
class/retry semantics and capacity code. The independent applicability and
code cases are `fixtures/split/i3/recovery_reviews.json`; envelope/schema cases
extend the existing I3 pilot. Unsupported mutations receive no recovery handle.
Native classification, pre-dispatch reservation and receipt-only custody are
implemented in the following handler step, with actual Admin handler regression
coverage. Receipt-only handles remain pinned for the existing session lifetime,
including after a known receipt; earlier reclamation is a follow-up. UI receipt
consumers preserve the original intent and use matching receipt reads. Existing installer/VSIX receipts retain their
original source identities; this source checkpoint rebuilds neither artifact.

The browser consumer retains pending admission and unresolved original intent
in a surviving in-memory owner for the exact live session. Switching pages,
closing index details or selecting another index must not discard custody or
allow the same unresolved generated action to mint a new key. Remounting its
workflow recovers the original method, receipt handle and complete observed
result. Receipt reads use that original method even after form edits; only a
matching native receipt can acknowledge the uncertainty. A late reply updates
that owner without advancing an unmounted workflow's next mutation. Session
replacement isolates custody. This navigation guarantee adds no durable state
and does not establish recovery after document reload or browser reply loss.

Browser transport observations do not establish that a mutation had no effect.
Both API and session-exchange body readers settle read failures using the
existing local transport result and retain the observed HTTP status. An
observed 401 ends only the session that sent the request, before body decoding;
a late response cannot clear a replacement session. Reviewed mutations retain
their original review for receipt lookup. Generated mutations whose response
is lost remain unresolved without inventing a recovery handle or another key;
status/Activity guidance does not claim receipt-based acknowledgment. Bootstrap
has a final visible error path instead of leaving the loading view indefinitely.

### 4.5 Launch-code exchange [P, for review]

1. `airk admin open|url` calls A1 over the owner pipe and builds
   `https://127.0.0.1:<port>/admin/launch#c=<code>`. The code is in the
   **fragment**, so it never enters a request line, `Referer` or server log.
   Alternative for the review: `?code=` with an immediate 303 (simpler, but the
   code reaches the request line and history until replaced).
   Since U97 the fragment may continue `&route=<encoded page route>`, a page
   id and optional prefill query (`index-library?root=<folder>`,
   `?index=<idx_…>`, `?set=<prj_…>`), built by `airk admin open|url --page
   … [--for-folder …|--show-index …|--show-set …]`. A route only selects a
   page and prefills fields; it never starts an action.
2. The entry page (static; no session; `script-src 'self'`) reads
   `location.hash`, calls `history.replaceState` to drop the code (keeping
   only a validated page route, `/admin/#<route>`), and POSTs
   `{"code":…}` to `/admin/api/v1/session` with `credentials: same-origin`.
3. The server requires exact Host, exact `Origin`, `Sec-Fetch-Site: same-origin`,
   `Content-Type: application/json`, body ≤ 1 KiB. It removes the code's hash
   with one atomic compare-and-remove. Unknown, expired and already used codes
   get the same 401 `admin_launch_code_invalid` (no oracle).
4. Success: create a session, `Set-Cookie`, reply `{csrf, idle_expires_in_ms,
   absolute_expires_in_ms, service_instance}`; the page navigates to `/admin/`.
5. Replay → 401. A restart invalidates all codes and sessions (memory only).
6. First navigation without a session loads only static files; every API call
   returns 401. The entry page being allowed never allows a management call.
7. The extension's **Open AIRK Admin** runs `airk admin url` as a one-shot
   and opens it with the editor's adapter; the code passes through extension
   memory once (single use, 60 s). The review decides whether that is
   acceptable or `airk admin open` must open the browser itself.

### 4.6 Session, anti-forgery and admin read grant [P]

- Cookie `__Host-airk_admin=<256-bit random>; Secure; HttpOnly; SameSite=Strict; Path=/`,
  no `Domain`, no `Max-Age`. Idle expiry 30 min, absolute 12 h, ≤ 16 sessions
  (oldest evicted), bound to the service instance, in memory.
- Anti-forgery token: returned in the session-exchange body, kept in page
  memory, sent as `X-AIRK-CSRF` on every API POST, compared in constant time
  with the session's value.
- Planes stay separate: any `Authorization` header on `/admin` → 401
  `admin_bearer_refused`; an admin cookie on `/mcp` or `/api/v1` →
  `cookie_on_bearer_plane`; their existing `Origin` refusal and bearer rules
  stay byte-for-byte [V `http_gateway.rs:358-394`]. Since U110 the bearer
  plane takes no credential and strips `Authorization` (§2.11).
- Admin read grant: the browser's index selection becomes a W4-style grant
  bound to the session id and instance; never sent to the browser; revoked at
  logout, expiry or restart. Q6 applies. Landed as A2 (§2.7 amendment):
  the grant is checked and stored, and reads under it are served through the
  in-memory selection admission (S2).
- Review item: cookies are not port-scoped, so any other HTTPS server on
  `127.0.0.1` the browser visits receives this cookie. The review decides
  whether the anti-forgery token requirement on every API call is sufficient.

### 4.7 Host, Origin and Fetch-Metadata rules [P]

| Request class | Host | `Origin` | `Sec-Fetch-Site` | Cookie | CSRF | Header missing |
|---|---|---|---|---|---|---|
| Static GET (`/admin/`, `/admin/launch`, assets) | exact `127.0.0.1:<port>` | absent or exact | `none` (top-level navigation launched by the OS opener) or `same-origin`; `same-site`/`cross-site` → 403 | not required | no | `Sec-Fetch-Site` missing → allowed (static, no data) |
| Session exchange POST | exact | required, exact | `same-origin` | — | — (code is the proof) | 403 |
| API and events POST | exact | required, exact | `same-origin` | required | required | 403 (fail closed) |

No CORS headers are ever sent; preflights get 403. `Sec-Fetch-Mode`/`Dest`
are recorded in fixtures but not required (`navigate`/`document` for pages,
`cors`/`empty` for API) [P].

### 4.8 Response headers and the event stream [P]

| Header | Value |
|---|---|
| `Content-Security-Policy` | `default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'` |
| `X-Content-Type-Options` | `nosniff` |
| `Referrer-Policy` | `no-referrer` |
| `Cache-Control` | `no-store` on API, launch page and shell; assets immutable by digest name |
| `Cross-Origin-Opener-Policy` / `Cross-Origin-Resource-Policy` | `same-origin` / `same-origin` |
| `Permissions-Policy` | All features disabled |

Indexed evidence is rendered as text data, never as HTML (U25 review list).
Events: ≤ 2 streams per session, ≤ 16 total; buffer 256 events / 1 MiB; the
server closes each stream after 120 s (existing `STREAM_SECONDS` [V
`http_gateway.rs:69`]); reconnect with the last cursor; `resync` semantics as
§3.7, cursor scoped to the service instance and session.

### 4.9 Never over HTTP

Bearer tokens and credential files; TLS and issuer private keys;
`ConnectionGrant` (`Connect`, `ConnectScoped`); upgrade checkpoints
(`PrepareUpgradeCheckpoint`, `ObserveUpgradeCheckpoint`, `UpgradeRecoveryProbe`,
`ReleaseUpgradeAdmission`); `HttpEnroll` (credential-creating; `airk agents
connect` only, the Agents page shows the command); A1; W1–W3, W7–W8 leases;
uninstall and the setup role; certificate trust install/remove (OS dialog);
`service rpc` raw relay.

### 4.10 Items the security review must close

Launch-code placement (fragment vs query) and extension pass-through (§4.5.7);
history/referrer exposure; atomic consumption, expiry and replay; first
navigation; logout and invalidation; forged and missing headers; cross-plane
credentials; port-agnostic cookies (§4.6); path normalization and asset
lookup; untrusted document rendering; multi-user machines (other local users
can reach the loopback port); remote-workspace port forwarding (plan §8.3).
Test unauthenticated navigation separately from authenticated API calls and
add a real-browser check (U56 pinned-issuer client).

### 4.11 Security review disposition (U38/U55, 11 November 2026)

The independent review [security-review-i3.md](security-review-i3.md) found
0 critical, 2 high, 5 medium, 9 low and 6 informational items, with the verdict
"No high or critical finding remains if the recommended changes are applied."
None of the fixes changes a U decision, so under U55 they are adopted and C5
proceeds:

- **Normative amendments to §4:** the review's "Recommended specification
  text" for H1 (same-user peer admission on the exchange and on every
  `/admin/api` request, launch delivery through an owner-only redirect file
  instead of process arguments, fail closed where neither is qualified), H2
  (no opening, forwarding or `asExternalUri` of an admin URL from a remote
  extension host; `airk admin open` refuses without a local graphical
  session), M1 (one document for launch and shell; the token stays in page
  memory and no endpoint returns it), M2 (independent token, a fresh cookie per
  exchange, exactly one cookie of the name, one uniform 401, hashed storage
  never logged), M3 (Trusted Types, no HTML sinks, sanitizing Markdown with a
  scheme allowlist, attachment-only exports, visible bidi and control
  characters, hostile-document fixture), M4 (split issuers carry critical name
  constraints for 127.0.0.1, qualified per browser before trust is offered;
  issuer key stored apart from the leaf key) and M5 (pages never ask for a code
  or URL; `admin url` warns; preferred-port and issuer-fingerprint check before
  opening; documented per-user Linux NSS trust). Where that text and earlier
  §4 text differ, the review text governs.
- **Low and informational items** are C5 implementation checklist entries,
  each with a regression test.
- The real-browser check of §4.10 remains required at Phase 5.

## 5. I4 — Install pointer, install record, setup operation, role admission

### 5.1 Inventory row

| Inventory | |
|---|---|
| Owner | Setup/install contract in `airk-cli` (setup role); pure record types in `airk_core::install_record` [P] |
| Consumers | Setup role (writer), `airk` (reader, §3.10.1), the extension discovery (reader, plan §8.2), later installers (U50) |
| Surfaces | Files only |
| Authorization | Owner = current user; not writable by others (Windows: owner user or Administrators, ACEs limited to the user, SYSTEM, Administrators, as `require_owner_private` [V `local_ipc_windows.rs:282-330`]; Unix: uid match, mode without group/other write); regular single-link file, no reparse point or symlink in any component (`safe_file` [V `install_files/CONTRACT.md`]). Chosen locations (U39, U96): an existing location folder passes the same owner-private rule; on Windows the existing parent of a location that does not exist yet need only be not writable by others (`airk_ipc::endpoint::require_not_writable_by_others`: owner the user, SYSTEM or Administrators; no write-type allowed entry for another account; read-only grants accepted) |
| Version | `schema` string per file; unknown major → refuse (exit 7) |
| Unknown fields | `deny_unknown_fields` (readers fail closed) |
| Limits | Pointer ≤ 4 KiB; record ≤ 64 KiB; setup operation ≤ 16 KiB |
| Cancellation / recovery | §5.6 transaction; resume from the operation receipt |
| Fixtures | `fixtures/split/i4/pointer/{valid,invalid-*}.json`, `record/{valid,invalid-*}.json`, `setup_operation.json`, `transaction_states.json`, `interruptions.json`, `role_admission.json`; exact bytes (persisted format) |
| Generation | Fixtures-only (D5). The extension validates with a hand-written reader tested against these fixtures |
| Lands in | C6 |

### 5.2 Pointer path (fixed per user; ignores inherited overrides)

| Platform | Path [P, from dependencies.md B2] | Base resolution |
|---|---|---|
| Windows | `%LOCALAPPDATA%\AIRK\install-pointer\current.json` | Native: Known Folder `LocalAppData` (not the environment) [V approach `user_paths.rs:109-176`] |
| macOS | `~/Library/Application Support/AIRK/install-pointer/current.json` | passwd home, not `HOME` [V `native_home_ignores_inherited_workspace_home_overrides`, `user_paths.rs:649`] |
| Linux | `~/.config/airk/install-pointer/current.json` | passwd home; ignores `XDG_CONFIG_HOME` |

Extension resolution [P]: `os.userInfo().homedir` (passwd on Unix, the token
profile on Windows), never `os.homedir()`/`HOME`/`LOCALAPPDATA`; Windows Known
Folder redirection is Q5.

### 5.3 Schemas [P]

Pointer, written last (after the record), atomically (temporary file +
rename + directory sync):

```json
{"schema":"airk-install-pointer/1","install_id":"<32 hex>","program":"<absolute program folder>",
 "record":"install-record.json","record_sha256":"<64 hex>","version":"1.9.0","written_unix_ms":0}
```

Record, in the program folder (macOS: `…/AIRK/program/install-record.json`
beside `AIRK.app`, U78):

| Field | Content |
|---|---|
| `schema` | `airk-install-record/1` |
| `install_id`, `version`, `channel`, `target` | Identity of this installation |
| `contracts` | `{ "i1_protocol": 1, "i2_contract": 1, "i3_admin": 1, "i4_record": 1, "state": "airk-state/1" }` |
| `executables` | `{ "airkctl": {path, sha256, bytes}, "airk": {path, sha256, bytes} }`, paths relative to the program folder (plan §9.5 layout) |
| `admin_assets` | `{ inventory_sha256, bundle_sha256 }` (C7) |
| `locations` | Absolute `program`, `data`, `state`, `cache`, `logs` (U39) |
| `signing` | Windows `{publisher, identity_eku}`; macOS `{team_id}`; Linux `{signed:false, integrity:"record-sha256"}` (values from C10) |
| `installed_by` | `{ operation_id, installer: inno \| dmg \| app-first-launch \| install-sh, installed_unix_ms }` |

The record is written only after the complete pair and asset inventory pass
signature or integrity checks and both images report the same version
(plan §9.6.3). Readiness of login startup, trust and the service is recorded in the
setup receipt, not in I4, so one action's success cannot hide another's failure.

### 5.4 Reader checks (`airk` and extension, same fixtures)

1. Pointer and its folder: owner, not writable by others, no link/reparse,
   size bound, schema. 2. Record: same checks, `record_sha256` matches the
   pointer, `install_id` matches. 3. Executables: path inside `program`, no
   link, digest matches; Windows Authenticode and macOS `codesign --verify
   --strict` against C10 (Linux: digest only, documented weaker). 4. Any
   mismatch → `installation_unverified` (exit 7) or, while an operation
   receipt is open, `installation_incomplete` (exit 4).

### 5.5 Setup operation file [P]

`airk-setup-operation/1`, owner-only, in a fresh owner-only directory; consumed
once by the setup role:
`{schema, operation_id, kind: install|repair|upgrade|uninstall|purge,
created_unix_ms, expires_unix_ms (≤ 10 min), requested_by, acknowledgements:
{predecessor_removal, index_reset}, locations, payload_inventory_sha256,
options: {login_startup, trust: ask|skip, start, delete_indexes: ask|keep|purge}}`.
Unattended installs set acknowledgements by explicit flags (plan §9.1.1).

### 5.6 Transaction states and interruption fixtures (plan §9.6)

Setup receipt `state/service/setup/<operation_id>.json` records each phase
separately [P]:

| # | Phase | Durable boundary | Interruption fixture expectation |
|---|---|---|---|
| 1 | `locked` | Installation operation lock held | Concurrent installer or `airk service start` → `installation_in_progress` |
| 2 | `predecessors_retired` | Retirement receipt with leftovers | Resume continues retirement; never resets the new installation |
| 3 | `service_drained` | Exact-image exit evidence for `airk` and open `airk` sessions | Resume re-observes; image-name match never authorizes termination |
| 4 | `placed` | Pair + assets verified in place | Old pointer now mismatches files → readers report incomplete (fail closed) |
| 5 | `record_written` | Record durable | Resume writes the pointer |
| 6 | `pointer_written` | Pointer durable | Installation discoverable |
| 7 | `login_registered` / `login_failed` | Login receipt | Reported separately |
| 8 | `trust_applied` / `trust_declined` / `trust_unsupported` | Trust receipt | Reported separately |
| 9 | `started` → `healthy` | `Health` with exact pair | Readiness failure reported, not hidden |
| 10 | `complete` | Receipt closed | — |

**Replacement notice (1.8.30).** Before phase 3 stops an installed service
it will replace or remove, setup writes `airk-install-replacing/1`
(`replacing.json` beside the pointer: `{schema, operation_id, program,
created_unix_ms, expires_unix_ms (≤ 10 min)}`, canonical, owner-only; fixtures
`replacement_notices` in `fixtures/split/i4/i4_cases.json`). It stays through
placement and is removed when the receipt closes (complete or failed); an
expired notice is not in force. While one is in force the extension ends its
`airk session`, runs no `airk` and shows "AIRK Service is being
updated"; after it is gone the extension verifies the installation again and
reconnects. This is how phase 3 drains editor sessions, so an upgrade does
not need the editor closed. An extension older than 1.8.30 does not read the
notice and still holds `airk` (`installation_files_in_use`).

Upgrades replace files in place (fixed layout); changing the program folder
writes the new copy, switches the pointer, then removes the receipt-owned old
folder. Fixtures also cover same-build repair, compatible upgrade, rejected
mismatch, running windows and locked files.

### 5.7 Role admission (plan §5.1) [P]

Private roles are a pre-Clap selector `__airk_role <name>`; a bare selector
without its authority exits non-zero with `role_admission_refused` and starts
nothing.

| Role | Started by | Authority checked before any state is opened |
|---|---|---|
| `service-login` | Task Scheduler task / SMAppService agent / systemd unit | `--install-id` equals the pointer's; own image path and digest equal the record's `airk`; the login receipt names this registration. No dependency on an installer parent |
| `service-detached` | `airk` with no arguments, or `airk service start` | `--start-request <nonce>`: owner-private file in `state/service/start/`, ≤ 30 s old, consumed atomically; `mode: explicit` clears a saved Stop, `automatic` honors it (exits `service_explicitly_stopped`) |
| `service-foreground` [served, Phase 4] | Development, tests and an external supervisor (was `airk serve`) | `--runtime-dir <absolute>` `[--idle-exit-seconds 1..3600]`: the service's own admission as `serve` had it (owner-only control root for the current user, single-instance lease); reads no installation |
| `observe-runtime-build` | Standalone package verification | No arguments. The running service image returns the same path-free build observation used by health. It opens only its own image and payload evidence. |
| `pdf-child` (today `__airk_pdf_worker`, admission-free [V `airk-ingest/src/pdf_worker.rs:26`]) | The service | stdin/stdout are pipes, not a console; first frame `{schema:"airk-pdf-child/1", parent_instance, nonce}` within 5 s; opens no file |
| `setup` | Installer wrapper or `airk service uninstall` | `--operation <path>` passes §5.5 checks; own signature or pinned digest verified; single use |
| Others kept as private roles (P0 decision) | Workers, guardian, foreground/container entries, build verification | Each gets a row in `role_admission.json` with its authority |

## 6. C9 — UI view-state and adapter contract

Current guided-browser continuation (2026-11-15): indexed Changes uses the
shared native cursor owner (`registerCursor` / `continueNativePage` in
`explorerFacts.ts`), retaining the exact original arguments, opaque composite
cursor and complete publication vector. It never substitutes a member cursor.
A hidden/replaced view or changed scope prevents further reads; changed
publications refuse continuation. Every received page remains intact in full
run copies/exports, including a page refused by the continuation comparison.
Focused component callback controls: `node --test
packages/admin/test/guidedChanges.test.mjs`; these use synthetic packets and do
not establish native transport parity.

| Inventory | |
|---|---|
| Owner | `packages/ui` (shared view state, events, display components); editor-only types stay in `packages/vscode` |
| Consumers | Extension webview shell (postMessage adapter + I2 host facade); admin shell (I3 adapter + event stream) |
| Surfaces | TypeScript types and a message catalog; no transport |
| Authorization | None in UI; adapters call native operations whose authorization is native |
| Version / unknown fields | `MESSAGE_VERSION` (export #10 [V]) per message catalog; unknown message types refused by `parseWebviewMessage`-style parsers in each adapter |
| Limits | Message size bounds stay in the adapters (existing host checks) |
| Cancellation / retry | No-replay classification (`explorerRequestPolicy`, #72) stays in the extension adapter; UI never retries |
| Fixtures | `fixtures/split/ui/view_messages.json` (message catalog split: UI / editor / admin), `fixtures/split/ui/capabilities.json` |
| Generation | None: TypeScript owns UI-only state (plan §4.2). Native result shapes inside view state are not redefined; WIRE items come from I2/I3 generation or are checked against Rust fixtures |
| Lands in | C9 |

**Moves to `packages/ui` (30 UI exports of `explorerContracts.ts` [V
extension.md §6]):** `MESSAGE_VERSION`, `ABOUT_LINKS`, `ConnectionState`,
`IndexState`, `SemanticState`, `EvidenceClass`, `LiveCheck`, `StatusSummary`,
`ExplorerViewState` (minus MGMT and ED members), `HitView`,
`SearchResultView`, `SearchForm`, `SearchSessionView`, `PassageView`,
`ProvenanceView`, `FactItemView`, `FactListView`, `appendFactPage`,
`InspectView`, `CitationStatus`, `CitationResult`, `CitationCheckView`,
`ChangeItemView`, `ChangesView`, `FactRow`, `HelpTopic`, `HelpCatalog`
(`extensionVersion` → `contentVersion`, C11), `EngineHelpView`,
`ParsedCitation`, `parseCitations`.

**WIRE (9), not hand-copied:** `AgentEntryStatus`, `AgentConfigFinding`,
`AgentConfigHealthView`, `AgentReconnectResult` (I2 `agents list/repair`,
generated); `AssistanceWindowStatus`, `ExplorerHandoff` (I2 W5/M12 payloads);
`FreshnessState`, `SearchMode` (native values, checked against Rust fixtures);
`ASSISTANCE_TOOLS` (airk-mcp catalog, C11). ED (16) stay; MGMT (21) leave with
management or retire with Assistance.

**Capability hooks [P].** `interface ViewHost { request(type, payload):
Promise<Reply>; subscribe(listener): Unsubscribe; capabilities: Capabilities }`.
`Capabilities` flags, absent in the browser: `openSource`, `revealInWorkspace`,
`workspaceFiles`, `planner`, `gitReview`, `suggestionsInbox`, `handoffShare`,
`agentConfigHealth`, `workspaceTrust`, `extensionReload`. Both shells provide
`copyToClipboard`, `openExternal` (through their adapters), `scopeSelect`
(window via I2 W4; admin via its session grant). UI hides a control whose
capability is absent; it never branches on the shell name.

**Workbench answer source locator (A7, 2026-11-14).** Current structured rendering and source navigation consume the Core-owned
`ContextResponseV2` (`airk.arbiter.context/2`) and request `/2`; no previous-version
decoder is retained for compatibility. Native local coverage/termination and all
assessment-history entries are displayed with current/historical/basis-omitted
applicability, exact source-unit references, whole-card role/relevance hypotheses,
action/gap/reason and complete provenance. Reserved input tokens and nullable observed input tokens are displayed separately;
null is unknown actual use, never zero. Measured zero phase times remain distinct
from unobserved timings. Unavailable events keep an actual native advice reply
when present, including its complete provenance and work; a null reply never
invents reservation/observation counts or a learned judgment.
Native task-policy identity is displayed separately from profile policy; neither
is substituted for the other. Configuration-change history is labeled historical,
not basis-omitted or current. The generic additional-read gap stays explicitly
unclassified, not a fabricated Definition/Constraint need or terminal sufficiency.
Unavailable/unknown work stays explicit;
no local assessment becomes a claim about another authorized partition. Full raw
copies/exports retain all current fields and native records.

Actual WindowScope and explicit Open Answer calls retain the full
`airk.combined-read/1` wrapper and every member's unmodified Core `/2` packet.
Structured display visits every member, including failed/exhausted/unqueried
outcomes, and shows each local assessment/history/work/task policy separately.
The outer publication vector and whole-selection accounting remain available;
no first-member projection or flattened identity replaces the original result.
Full copies and exports retain that complete outer object. Source locators use
an optional original member position as well as record/hit. A combined locator
requires the exact unique member index, full JSON-semantic equality of every
record scope with the packet assessment scope (all fields retained; object key
order ignored), and the outer publication-vector head before existing per-source validation; missing,
foreign or ambiguous member associations cannot grant an editor effect.

The local webview action
`openAnswerCitation { turn, record, hit, member? }` carries only a retained turn ID,
exact native record digest and bounded zero-based native hit index. The host
resolves it against the immutable complete answer, using the existing native
saved-source reference pointer, source ID, origin index, Project attribution,
source-root ID, relative path, publication, content hash and original location.
The initial source-jump applicability is explicit for Search, Context and
ReadEvidence's native hit arrays. Definitions/fact discovery, nested References
evidence and document-section/outline records remain intact but have no source
jump until their own native locator shapes are supported. Projection never
imposes default record or hit counts: the native frame/history and owning native
budget remain the bounds, and every qualified retained locator is represented.
Missing or ambiguous native associations stay visible as original evidence but
do not produce an Open action. A saved/forked turn has no restored read authority.
Before opening, the host requires the same live window/turn/client and consent,
asks canonical `file_info` for that exact index/publication/hash, and rechecks the
source-root/relative-path identity. Projectless selectors are accepted only for
an actual retained explicit Open selection (`project_ids: []`, captured index),
never by fabricating a Project. The existing guarded source opener rechecks the
host callback after asynchronous path resolution and before editor effects;
non-source line bases, unsaved buffers and native source-check warnings retain
their existing handling. Renderer paths, hashes or roots are never accepted as
navigation inputs. Native DTOs and full raw/copy/export results are unchanged.

**Message catalog split** (`WEBVIEW_MESSAGES`, 101 types [V]): evidence and
read actions (`search.*`, `evidence.*`, `code.*`, `docs.facts`, `list.more`,
`help.*`, `nav.go`, `ready`, `status.refresh`, `project.select`,
`details.copy`) → UI events; `manage.*`, `usage.*` and 36 `indexing.*` → admin;
`indexing.scope.read/apply` stay (window scope); editor-only types stay in the
extension (extension.md §6 [V]).

**Boundary checks:** `packages/ui` imports no `vscode`, `node:*`, `fetch`,
`EventSource`, IPC or adapter module (resolved bundle inputs, plan §4.4).

## 7. C10 — Signing identity file

| Inventory | |
|---|---|
| Owner | `scripts/signing-identity.json`, loaded by one owner (`sign-native.py`); others import the loader |
| Consumers | `sign-native.py`, `ci-macos-sign.py`, `package-standalone-*.py`, `check-macos-direct-runtime.py`, `github-release.py`, installers (as defines), extension build (plan §8.2) |
| Surfaces | Repository file; public identifiers only (no secrets, user names or absolute paths) |
| Authorization | Repository review |
| Version / unknown fields | `schema: airk-signing-identity/1`; loader refuses unknown fields |
| Fixtures | Unit test: the loaded `AZURE_SIGNING` equals a reviewed literal with today's five keys (independent expectation); contract test that workflow action inputs equal the file |
| Generation | None (data file, read by each consumer) |
| Lands in | C10 |

Schema (values in [build](inventory/build.md) B.2; exclusion names copied from
the verified probe, not from the draft):

| Key | Fields |
|---|---|
| `windows` | `publisher`, `identity_eku`, `artifact_signing: {endpoint, account, certificate_profile, file_digest, timestamp_url, timestamp_digest, credential, excluded_credentials[]}`, `local_client: {package, version, nupkg_sha256, dlib, dlib_sha256, dlib_publisher}` |
| `macos` | `team_id`, `identity`, `certificate_sha256`, `local: {keychain, notary_profile, unlock_item}` (home-relative `~/` paths only) |

Hosted receipts keep `AZURE_SIGNING` byte-identical; local receipts use the
`…-local/1` schemas (C7).

## 8. C11 — Catalog ownership reversal

| Inventory | |
|---|---|
| Owner | `airk-mcp`: `unified_explorer.json`, `explorer_templates.json`, help topics; `airk` command tree for the `airk_help command=` catalog |
| Consumers | Service (serves M2/M11, `/mcp`), extension build (generated copy), admin Help page |
| Surfaces | Checked-in JSON data embedded with `include_str!` (data, not Rust source) |
| Version | Each file carries `content_version` (integer, bumped on content change) instead of the extension version |
| Fixtures | The data files themselves are reviewed; drift tests compare generated copies |
| Generation / drift | See below; catalogs are data, not I2/I3 types, so outside the U47 pilot |
| Lands in | C11a (owner side) and C11b (first consumer switch, outside Phase 1's "consumers untouched" rule; lands with Phase 3/6 consumers) |

Today [V]: `build-explorer.cjs` reads `crates/airk-mcp/src/help/topics.rs`
(:30, :41) and, with `--write-mcp-catalog`, writes `unified_explorer.json` and
`explorer_templates.json` (:110-117) including `extension_version`; the CLI
help in MCP comes from the running parser (`install_cli_help`, `main.rs:1341`).

| Item | After the split [P] | Drift check |
|---|---|---|
| `unified_explorer.json`, `explorer_templates.json` | Hand-maintained source in `airk-mcp`; `content_version` replaces `extension_version` (served by `explorer_offline.rs:47` [V], so the explorer goldens change in a recorded, reviewed step) | `packages/vscode/src/generated/explorer_catalog.json` copied by `node scripts/sync-catalogs.cjs --check` |
| Help topics | `airk-mcp` emits `help/topics.json` from `topics.rs` | `cargo test -p airk-mcp --lib help_topics_json` (writes observation on mismatch); extension consumes the JSON, not `topics.rs` |
| `airk_help command=…` catalog | Generated data `airk-mcp/src/help/cli_commands.json`, produced from the current `airk` parser in C11a and from the `airk` tree from Phase 3; `airk-mcp` embeds it, so `airk` needs no parser | `cargo test -p airkctl --lib help_catalog` (Phase 3+; before that `-p airk-cli`) |
| `build-explorer.cjs` | Stops reading `topics.rs` and stops writing native catalogs (C11b) | Native Rust compilation consumes sealed Admin assets. The Node frontend build consumes the exact pure C9 and Admin bridges `packages/vscode/src/uiPilotContract.ts` and `packages/vscode/src/adminUiContract.ts`, plus generated type input `packages/vscode/src/generated/i2.ts`; all are explicit runtime-source/container inputs. No VS Code host/client classes cross into Admin. |

## 9. C7 — Artifact receipts and release catalog

| Inventory | |
|---|---|
| Owner | `scripts/split_receipts.py` (C7: pure validators for every split receipt schema; existing pre-split decoders stay unchanged and refuse the new schemas). Consumers in Phases 5 and 7 (`build-service-runtime.py`, packagers, `ci-candidates.py`, `github-release.py`) call it |
| Consumers | `package-native.py`, `ci-runtime.py`, `sign-native.py`, `package-standalone-*.py`, `package-extension.py`, release workflows, `verify-published-release.py`, the I4 record writer |
| Version | Every changed receipt bumps its schema; pre-split decoders stay unchanged and version-gated; no pre-split receipt qualifies a split payload |
| Fixtures | `fixtures/split/receipts/{pair_metadata_3.json, build_receipt_2.json, admin_assets_1.json, native_candidate_3.json, ci_runtime_2.json, vsix_universal.json, release_catalog.json, *-local.json}`; Python tests with independent expectations |
| Generation | Fixtures-only |
| Lands in | C7 (contract and fixtures), consumers in Phases 5 and 7 |

| Receipt | Today [V build.md] | Split [P] |
|---|---|---|
| Pair metadata `airk-runtime.json` | schema 2, `airk_sha256` | schema 3: `airk_sha256`, `airkctl_sha256`, `version`, `i1_protocol`, `i2_contract`, `admin_inventory_sha256`; exact key set |
| Build receipt `airk-build.json` | schema 1, ≤ 16 KiB | schema 2: adds `admin_assets {bundle_sha256, inventory_sha256, node, npm, locks}` and an `airk` import report; bound rechecked |
| Admin inventory `admin-assets.json` | none | `airk-admin-assets/1`: `files[{name, sha256, bytes, content_type}]`, `bundle_sha256`, toolchain; produced by one `scripts/build-admin-assets.py` |
| Native candidate | `airk-native-candidate/2` (`vsix_target`) | `/3`: both image hashes, admin inventory, no `vsix_target` |
| CI runtime seal | `airk-ci-runtime/1` | `/2`: binds both executables and the admin digest; `restore` re-verifies against `source_identity()` including frontend inputs |
| VSIX | per-target | universal (U29): `{target:"universal", i2_contracts:[1], required_capabilities, ui_inventory_sha256}`; no native entry |
| Release catalog | 8 artifacts, 12 inputs, 16 assets | 4 native targets + 1 universal VSIX + installers; recounted from the reviewed fixture, not from code |
| Local signing | — | `airk-native-signing-local/1`, `airk-service-pair-signing-local/1`, `airk-standalone-installer-local/1`; no paths [V build.md B] |

The build receipt's exact `profile` enum is `debug`, `release`, or
`release-local`. The local profile is the existing Cargo profile used by the
force-build installer wrapper; it is recorded literally, never relabeled as a
published `release` build. This additive C7 decision is authorized by the
13 November end-to-end plan instruction. The independent
`build_receipt_2.json` fixture retains refusal of unknown profile values.

The runtime source seal includes the compiled signing policy and conservatively
resolves literal and `CARGO_MANIFEST_DIR` data includes from Rust source into
the byte inventory, including test fixtures. Missing, redirected or escaped
inputs refuse. This is an input-closure correction authorized by the plan's
R25 repair; it changes validation source identities, not product-state or
index digests. Generated `OUT_DIR` MiniLM assets remain owned by the host build
script and verified model catalog/provisioner; generated Admin tables remain
owned by the HTTPS build script and checked Admin inventory. Static ORT keeps
its independent verified archive/tool/link-closure identity. New constructed
embed forms need an explicit owner/audit case rather than an assumed literal
resolution. The resolver is not a Rust macro expansion engine.

### 9.1 Advanced-split release authority (contract before consumers)

The user's 13 November instruction authorizes completing the whole plan on
`feat/advanced-split`, with no PRs. Release from that branch uses an exact
frozen qualified commit; it does not merge into `main`, open a preparation PR,
or authorize arbitrary branch publication. Existing `main` behavior and its
producer bytes remain unchanged. Owner: `scripts/release-authority.py` with
independent cases in `fixtures/split/receipts/release_authority.json`.

- Manual nomination requires repository `iokaio/airk`, event
  `workflow_dispatch`, the exact reviewed workflow path/ref, and a full
  lowercase source SHA. The campaign requires `AIRK_QUALIFIED_SHA` to equal
  `GITHUB_SHA` on exactly `refs/heads/feat/advanced-split`; a nominated SHA is
  not evidence that qualification passed.
- Read the actual GitHub API run and workflow before admitting producers:
  exact source SHA/branch, repository and head repository, workflow ID/path,
  successful completed run and positive run/attempt identities. Campaign CI
  must be an explicit manual producer. It must pass all four Native targets,
  all four Contracts hosts, container, extension, quick, plan and Required
  checks exactly once. No promoted PR subset substitutes for that catalog.
  Authenticate the complete native/universal artifact catalog, digests,
  attempts, source bindings and signing assembly using their existing gates.
- Retain the final platform/model/product qualification receipts under their
  exact source and artifact identities before enabling publication. Signing
  trust, publisher identities, notices, source/private exclusions, final
  downloaded-byte verification and default-off publication remain required.

| Producer | Main / existing bytes | Campaign variant |
| --- | --- | --- |
| CI | `airk-ci-producer/1` or existing promoted `/2`, unchanged | `airk-ci-producer/3`: all `/1` identity/artifact fields plus `source_branch: "feat/advanced-split"` and `qualified_commit` exactly equal to `commit`; `event: "workflow_dispatch"`; no promotion field/subset |
| Signed release | `airk-signed-release-producer/1`, unchanged | `airk-signed-release-producer/2`: existing identity, exact signed assembly/attempt/artifact fields plus `event: "workflow_dispatch"`, `source_branch: "feat/advanced-split"` and `qualified_commit` equal to `commit` |

Old-schema records cannot acquire campaign fields. New-schema fields are
untrusted assertions until actual run/workflow/job/artifact provenance is
rechecked. Later readback from `main` or local tools uses the explicit
campaign record variant to authenticate its actual origin rather than
pretending it was a `main` producer. A consumed version requires the next
unused patch to be applied locally, synchronized and qualified once on this
branch; the campaign release path cannot call `prepare-pr`. Existing main
version preparation remains a separate preserved path.

**External environment changes are deferred until final qualification.** The
five existing environments (`github-pages`, `github-releases`, `macos-signing`,
`native-signing`, `vscode-marketplace`) currently allow only `main`. Prepare an
`airk.release-environment-change/1` receipt tied to repository, campaign branch
and qualified commit. It retains the exact pre-change policy projection
(`id`, `name`, `type`), deployment-branch mode, every protection/reviewer rule,
and a canonical SHA-256 of that snapshot. Planned additions are only the exact
campaign branch; never remove `main`, relax reviewers, change signing identity,
convert branch-policy mode, or add wildcards. An already existing campaign
policy is not owned by this operation and cannot later be removed by it.

At execution, retain each actual successful API-created policy ID and response
with the request/receipt. On restoration, re-read current policy/protection
state, verify each created ID's exact environment/name/type and preservation
of prior policies and rules, then delete only those created IDs. Partial
execution restores only successful creations; changed custody or protection
state refuses automated restoration and retains diagnostics. Do not blindly
restore an old environment snapshot. The pure contract tests neither mutate
settings nor establish publisher membership, signing or release qualification.


Campaign CI authentication additionally requires exactly one successful actual GitHub job step
named `Two additional full native qualification passes` in each of the four Native jobs.
Missing, skipped, failed or duplicate steps refuse publication. GitHub's run REST document
omits dispatch inputs; successful job counts or a caller's `qualification` string therefore
cannot replace this observation. The frozen workflow runs that step only in full qualification
and passes the same input to native workspace checks and the container qualification build.

Campaign publication reuses a prior successful, non-publishing signed assembly nominated by
`signed_run_id`. A fresh campaign run may rehearse with `publish:false`; `publish:true`
requires this retained-artifact route. The later publisher authenticates its own active manual
run through the GitHub run/workflow API, the prior signed-producer `/2` and immutable artifact
digest through the existing signed-assembly API checks, and the original complete CI producer.
Its source SHA, package version/channel, producer and tree must agree. It preserves the original
bundle, `release.json`, signing/assembly run identity and every asset byte; it does not rebuild,
re-sign or retag the qualified payload. Main's existing fresh publication path is unchanged.
The nominated bundle's installed/artifact qualification remains an explicit prerequisite to
this final dispatch; a mutable local receipt is not substituted for live producer provenance.

### 9.2 Portable publication and official installer selection (approved contract)

These are Python publication contracts; they do not add a native wire or install-record format.
`publication-contract.py` owns the pure validators. The original `airk-release-catalog/1`
validator and retained fixtures keep their exact original semantics, including the future-version
fixture. Production versions from 1.8.35 use `airk-release-catalog/2`: the same fields,
five CI producer artifacts and four native targets, with four additional same-run inputs named
`airk-portable-<target>-<commit>-<release-run-id>`. Its published inventory adds exactly
`airk-<version>-<target>-portable.zip` and
`airk-<version>-<target>-portable.manifest.json` for each target, in stable and preview channels.
The original C7 native ZIP remains a separate developer artifact with its original roster.

For those versions `release.json` uses `airk-github-release/2`, retaining the existing
`tag`, `package_version`, `commit`, `tree`, `channel`, `run_id`, `attempt`, `assets` and
`producer` fields and adding `installers`. When the existing installer policy requires them,
`installers` has exactly the four native target keys; otherwise it is an empty object.
Each row has exactly `artifact`, `manifest` and `headless`. Artifact/manifest values are the
standalone contract owner's exact basenames, bound to the same release's `assets` digest map.
URLs derive only from the official repository, verified tag and basename. No row supplies
an arbitrary download URL. `headless` is exactly:

```json
{"arguments":["--silent"],"stdin":"closed","prompts":false,"certificate_trust":"skip","requires_reset_acknowledgement":true,"success_requires":"native_setup_and_readiness"}
```

The extension offers automatic installation only from this verified `/2` record, following
its user's explicit choice and supported host/signature policy. The record does not authorize
execution, trust, reset, uninstall or ambient startup. The complete released bytes remain
bound by GitHub asset digests, `assets`, platform signature checks and the live producer
qualification chain. Historic `/1` records remain readable through their existing versioned
paths; they do not acquire the new headless capability by inference.


## 10. C8 — Rust-emitted cases for `nativeOutcome.ts` and `readRetryDelay`

| Inventory | |
|---|---|
| Owner | Native emitters and decision rules (Rust); fixtures in `fixtures/wire/` with independent Python expectation generators |
| Consumers | `packages/vscode/src/readRetry.ts`, `nativeOutcome.ts` (semantic rules stay hand-written, §10.3 of the plan); I2 exit-class mapper (§3.4) |
| Fixtures | `fixtures/wire/read_retry_envelopes.json` + `read_retry_envelopes.py`; `fixtures/wire/native_outcomes.json` + `native_outcomes.py` |
| Generation | None (semantic rules; U47 excludes them) |
| T0 | `python fixtures/wire/read_retry_envelopes.py --check`; `cargo test -p airk-cli --test native_read_retry`; `node --test packages/vscode/out/test/wireFixtures.test.js` |
| Lands in | C8 |

**Read-retry gaps** (combined path already covered by 32 cases [V]):

| Branch of `readRetryDelay` [V `readRetry.ts:119-166`] | Cases to add |
|---|---|
| `scoped_status_prepare_timeout` / `scoped_connection_unavailable` with `requested_scope` | Each of the 9 accepted `native_control_response` codes; a 10th code refused; `native_control_response` present on the timeout code refused; scope clock backwards refused, forward accepted; changed grant refused; `retry_after_ms` 0, 1, 1000, 1001, `25.0` |
| Top-level `status: "retry"` (`publication_busy`, `selection_busy`) | Valid; wrong `action`; `retryable:false`; other code; delay bounds; integral-float literal |
| Top-level `direct_query_admission` / `direct_query_setup` | `fresh_brokerage_required` true only for setup; `reason` ≠ `busy`; `query_submitted:true`; delay bounds; integral-float literal |

The envelopes are produced by the Rust code that emits them (for example
`airk_mcp::remote::scoped_setup_failure` and the direct-query refusals [I:
locate each emitter]); the Rust test checks the emitter output equals the
fixture bytes and the native decision (`crates/airk-cli/tests/native_read_retry.rs`
[V extension.md §8]) equals the expectation; the TypeScript test runs
`readRetryDelay` over the same cases.

**Native outcomes** (`nativeOutcome.ts`, 45 lines, no fixture today [V]):
cases are native replies with an expected class — `accepted` (`Job`,
`CatalogApplied`), `refused` (`Failure{code}`), `unknown`
(`CatalogOutcomeUnknown`, `SourceChangeResolutionOutcomeUnknown`,
`registry_response_unknown_retry_with_key`, transport loss after send),
`unvalidated` (well-formed JSON failing the consumer validator). Rules under
test: the complete reply is retained; `outcomeUnknown` is true for
`unknown`/`unvalidated`; no class authorizes another write. A pure Core
classifier [P] emits the classes; the I2 exit mapper (1 vs 6) uses the same
fixture.

## 11. Ordered landing list

One commit each, `git commit -s`, consumers untouched unless stated; each
commit carries its fixtures, its T0 selection with a non-zero selected count,
and contract docs (`CONTRACT.md` where a module gains one).

1. **C10** signing identity file + loader + literal test (no consumer reads it yet).
2. **C1** Core moves (`usage_page`, resolution shapes, credential record parse) with re-exports; `usage_page.json`, `root_resolution.json`.
3. **C2** I1 variants M1–M23, N1, V1 (and W1–W8, A1 types) with explicit `not_yet_served` arms and relay refusal arms; `control_methods.json`, `not_yet_served.json`.
4. **C3a** Journal ownership contract (M5–M8 semantics, recovery matrix) as fixtures and transcripts; `request_recovery.json`.
5. **C3b** Window plane, Assistance queue, handoffs, admin launch code contracts; `window_plane.json`, `admin_launch_code.json`.
6. **C8** Read-retry envelope and native-outcome cases with Python generators; Rust and TypeScript tests over existing code.
7. **C4a** `crates/airkctl` with `src/contract/` (version, exit classes, error line, session v2 types), `--version`/`version` only; U27 edge gate entries; `version.json`, `exit_codes.json`, `error_lines.json`, `compatibility_matrix.json`, `airkctl_session_frames.json`, `session_sequences.json`, `offline_operations.json`.
8. **C4b** U47 I2 pilot: schemars derives, `contract_schema` test, `scripts/dev/contract_types.py`, checked-in `i2.schema.json`/`i2.ts`; pilot result recorded.
9. **C6** I4 record/pointer/setup-operation types and fixtures, transaction states, role admission table.
10. **C7** Receipt and catalog schemas with fixtures (`build-service-runtime.py` decoder additions only, version-gated).
11. **C11a** Catalog content versions, `topics.json`, `cli_commands.json` and their drift tests (C11b consumer switch lands later).
12. **C5** I3 specification, operation-table fixture, admission/header/envelope cases, I3 generation — **after** the U38/U55 review of §4 has no open high or critical finding.
13. **C9** `packages/ui` view-state and capability contract with the message split fixture (requires C4 and C5 types).

## 12. Open questions

Only genuine gaps found by this review; none reopens a U decision.

| # | Question | Proposal |
|---|---|---|
| Q1 | plan §6.2 says every command accepts `--output json` and surviving commands keep their arguments, but ten commands already use `--output <FILE>` (nine `explorer` commands, `service logs`) [V `docs/cli-reference.md`]. Overloading one flag with a format or a path is ambiguous for a file named `json`. | Global `--output json\|text`; rename the file flag to `--output-file` on those ten commands, with a compatibility-inventory row and reviewed golden updates. Needs the user's choice because it changes kept argument names. |
| Q2 | U75 makes abandoning a stuck lifecycle record an offline `airk` operation that never opens registries, but lifecycle records and the explicit-Stop flag live in the service registry today (`lifecycle.rs:60-100` opens `ServiceRegistry`) [V]. | Keep lifecycle intent for split installs in an owner-private `state/service/lifecycle/` record written by `airk` and the service (a new file in new state folders, not a change to `airk-state/1` registry rows), and let the service role decide explicit vs automatic start (§5.7). Confirm before C6, since it adds a persisted file. |
| Q3 | Offline OS operations (trust store, login manager status, quiescent issuer rotation) must run in `airk`, whose AIRK edges are only Core, `airk-process` and `airk-ipc` (U27); that code lives in `airk-cli` today. | Move these thin OS adapters into `airk-process` (as the P0 decision already does for process-start primitives) with reviewed boundary entries; alternative: `airk` starts a private `airk` maintenance role, which would add a process kind to plan §4.3. |
| Q4 | Admin-page **Restart** (plan §7.3): the P0 decision makes restart "`airk` observes exit, then starts", but a browser has no `airk`. | The service records a restart intent and exits with a distinguished status that the login manager restarts; when no login registration exists, the page offers Stop plus the start guidance. Needs a login-manager behavior check per platform. | **Closed (C5):** the operation table admits `service.restart` on the admin surface; its Phase 5 handler restarts through the OS login manager when login startup is registered and otherwise refuses with the start guidance.
| Q5 | Windows: the pointer lives under the `LocalAppData` Known Folder, which can be redirected; Node has no Known Folder API, and the extension must not trust `LOCALAPPDATA`. | Extension derives `<token profile>\AppData\Local` from `os.userInfo().homedir`; if the Known Folder is redirected (detected with a reviewed read-only `reg.exe query` of `User Shell Folders`), it reads the redirected path, still applying all owner checks. |
| Q6 | U77 window grants and the admin session grant must not create agent grants, but authority-contract-1 workers require a catalog `GrantId` in `ScopedReadRef` [V `service.rs:840-848`]. | An ephemeral, in-memory broker grant kind bound to the window lease or admin session; if it needs a persisted catalog row, that is an `airk-state/1` change needing a schema-identity proof or user approval before C3b. |


### 9.3 Optional model publication closure (approved advanced split)

Production 1.9.0 adds `airk-release-catalog/3` and `airk-github-release/3`.
Original `/1` and `/2` fixtures and decoder semantics remain unchanged. The new
`optional_models` value equals the actual native-emitted
`airk.arbiter.publication/1` projection: exact final `tag`,
`compiled_catalog_sha256`, four qualified manifest IDs in `profiles`, and
`assets` mapping each exact part basename to `bytes` and `sha256`. Retrieval
owns complete qualified compiled-profile/download closure and the emission;
publication code never parses a handwritten Core Profile mirror or treats a
hypothetical case/downloaded catalog as native authority.

Each original optional part is positive and at most 1 GiB. The published asset
map adds exactly those native-pinned part names/digests. `/3` release catalogs
add exactly one same-run input per part named
`airk-arbiter-part-<basename>-<commit>-<release_run_id>`. Every artifact holds
one original regular part file, verified before and after staging. Native
provisioning additionally verifies ordered parts and the complete logical
asset's hash before publication; part verification does not replace that duty.

`airk-signed-release-producer/3` preserves the small assembly's existing
`artifact_name` and `artifact:{id,digest}` fields and adds `optional_models`
and `parts:{<basename>:{id,digest,artifact_name}}`. Other campaign `/2` source,
workflow/run/attempt and origin fields remain required. Part IDs are distinct
from each other and the assembly. Actual GitHub API provenance and each
successful same-run part-upload job/interval bind these original bytes. The
existing 2 GiB assembly ZIP boundary remains; models travel as separately
bounded artifacts. Final publication reuses the qualified original assembly
and original part artifacts without rebuilding or resigning them.


### U95 comparison retirement: current service/CLI behavior survives

User steering, 14 November: previous-version compatibility is not required;
when an index upgrade is impossible, replacement is acceptable. This does not
relax current authority, budgets, recovery or result completeness.

| Retired comparison | Preserved historical evidence | Surviving current proof |
|---|---|---|
| `airkctl_combined_reads_print_what_airk_printed` replay of pre-split CLI outputs, including U107/U108 legacy-only field stripping | `fixtures/split/parity/airkctl_combined_reads_print_what_airk_printed.json`, SHA-256 `8a0f5dc94fb99c425c50aca104b4640e05be71b7b6f1bae88aa8662928dc7d2b`, remains untouched history. No recapture/remask. | `airkctl_combined_reads_match_current_native_handlers` retains all twelve command/input/scope cases and the three refusal expectations, comparing actual current CLI outputs with complete current canonical service responses. The actual service full catalog equals the native owner; raw CLI text/JSON retain every definition including `answer`, before observation normalization. |

An independent literal thirty-name roster requires `answer` exactly once.
`current_catalog_rejects_changed_or_unknown_definitions` rejects altered Answer
schema/description/annotations, changed retained-tool schema, missing/duplicate
or unknown names and added text. No tool or schema field is projected away for
historical compatibility. Read comparisons retain the existing authenticated
logical-reconstruction and documented observation-time treatment; they do not
use U95's blanket hexadecimal renaming. The fixture remains a dated record,
not current expected behavior. Other historical test/fixture retirements require
their own surviving-owner disposition; this row changes only the named test.


**Current CLI observation normalization (strict follow-up).** The current-only
comparison does not call the historical recursive `stable` or U95 comparison.
The default is exact equality, including unknown nested fields and stable
content/model/publication/revision identities. Only the first MCP text duplicate
is decoded, and it must equal the complete structured native body; other text,
including JSON-looking source excerpts, stays literal.

| Owned context | Explicit observation treatment |
|---|---|
| Actual native primitive `/request_id`, including exact `/members/N/result` roots of `airk.combined-read/1` | Validate the observed Incarnation and register only `/request_id` with the strict normalizer. Never search descendants. |
| Typed Core PublicationVector or `airk.saved-source-verification/1` receipt | Validate the typed object and ordered unsigned `/observed_from_unix_ms`–`/observed_to_unix_ms` interval. Normalize exactly those two roots; retain unknown fields or refuse an unsupported typed shape. |
| Typed FreshnessObservation at exact member `/freshness` | Normalize only its unsigned `/observed_unix_ms`. State, watermarks, source job, last-success/index times and all other fields stay exact. |
| `airk.combined-read/1` member header | Normalize only unsigned `/members/N/elapsed_ms`. Allocation semantic deadlines/counts/bytes remain exact; the raw body's existing aggregate 30,000ms ceiling is a bound, not permission to erase deadlines. |
| Exact Status case's native cache observer | Only the complete observed-time/cache-age/cached trio is eligible: unsigned observation/age, boolean flag, age below the owner's five-second lifetime. Normalize these exact member-result roots; no `future.cached` or nested timing is eligible. |
| Existing typed member saved-source verification limits | The existing admitted-member/source/byte/deadline validation precedes normalization of the two documented remaining verification timing allowances. Configured budgets and every other receipt field remain visible. |
| Authenticated combined encoding | Verify the complete raw delivery digest and native codec before materialization. Restore delivery metadata that the logical codec detaches, retaining unknown wrapper fields; only its validated digest of the independently dated raw body receives an observation-derivative marker. Known dictionaries expand losslessly; unknown codecs refuse. Scope, service, namespace and catalog revision stay exact. |

Negative controls change nested `future.request_id`, `future.cached`,
`future.elapsed_ms`, stable digests/publication/revision and unknown interval
children. Crossed/non-numeric intervals refuse. A field name alone never
registers transport observation authority.


### Windows pinned CMake compiler-process policy (2026-11-14)

Windows pinned Ninja and static ORT configure commands require
`-DCMAKE_POLICY_DEFAULT_CMP0141=NEW`,
`-DCMAKE_MSVC_DEBUG_INFORMATION_FORMAT=`,
`-DCMAKE_POLICY_DEFAULT_CMP0137=NEW`, and
`-DCMAKE_TRY_COMPILE_CONFIGURATION=Release`. These Release-only builds explicitly
disable MSVC debug information in main objects and whole-project `try_compile`,
including Ninja's enabled IPO check. Compiler probes use the production Release
configuration so their linker does not request Debug PDB generation. An inert
`/pdb` output filename alone is not a request to generate a PDB.
The earlier Embedded setting emitted `/Z7` into every Release component: its
natural complete build exceeded the unchanged two-GiB aggregate bound and does
not qualify. Its artifacts and failed aggregate observation remain unchanged.
The empty setting requires a fresh configure/build/aggregate chain; configure
smokes alone do not qualify complete ORT production artifacts. IPO/LTO and
compiler/SDK/runtime selection remain enabled and pinned. Actual argv, cache,
bootstrap and static build receipts bind these choices; no receipt schema
changes. Non-Windows argv is unchanged. The five-second owned-member cleanup
bound, forced-cleanup refusal and two-GiB aggregate bound stay strict. Historical
failed attempts remain failed evidence; corrected builds use fresh destinations.


**Evidence tools hub (P6, 2026-11-14).** `search/tools` is an inert, addressable
editor route under Search. Existing Code, Documents, Inspector, Checker, Indexed
Changes, Review and Strategies/Planner routes and their command/deep-link owners
survive unchanged. The hub opens those guided owners, never substitutes a generic
tool runner, and does not acquire or broaden read authority. A shared display
catalog exposes the same workflow names in the browser; browser-unavailable
guided/editor operations are labeled with their limitation and an existing Help
next step, rather than simulated as implemented.

The existing editor webview UI state gains only `lastEvidenceRoute`, validated
against the finite existing guided routes. It is a navigation preference, not an
index, source, credential, result, request, grant or native persisted-state field.
An in-memory return observation keeps the current panel's scroll/focus, and one
last guided screen may remain mounted only while that same owner visits the hub.
The hidden screen receives its frozen last props, so hub visits do not trigger
background reads on new source observations. A project/selection-owner change
unmounts it; returning uses current host state and the unchanged native fences.
No native `airk-state/1`, I1/I2/I3 shape or indexed bytes change. Browser Search
uses the secret-free `#search?view=tools` view route; its original query form and
session scope remain distinct from the editor window and survive hub toggling.
These routes and local retention do not qualify browser workflow migration,
installed host parity or retirement of the older evidence drawer.


### Guided Search presentation (P5/P6 UX04)

`packages/admin/src/SearchScreen.tsx` survives the former `pages.tsx::Search`
through its existing export. Browser and embedded shared presentation use the
existing I3 catalog-page, scope-grant and canonical tool-call operations; no
wire type or new authority is introduced. Named index sets and their nonempty
memberships come from complete bounded catalog pages at one exact native
namespace/revision. Incomplete, repeated, mismatched or foreign pages refuse
selection. Names never become identifiers or grants. Publication/search readiness
is explicitly unobserved until native reads report it. No sources are chosen
implicitly. Choosing a set uses its current native membership; optional selected
indexes only narrow it. Source scope is distinct from editor/agent authority.

Pending, changed, failed, expired or replaced session/scope intent blocks local
reads. Existing scope-grant calls settle in session order across page remounts;
retired requests cannot mutate a replacement UI or license a new read. A returned
read is associated with the selected scope only when its owning canonical
`scope_observation.selection.scope_identity` and/or combined
`publication_vector.authority` agrees exactly with the actual grant identity.
Missing/conflicting evidence clears the local applied state, suppresses derived
hit cards and retains the complete actual reply with an unverified-scope notice.
It never causes an automatic retry/regrant. Error and readiness-unknown replies
remain evidence, not proof that the requested scope was used.

The ordinary form sends explicit query/mode/path/limit through canonical Search.
Question mode uses the existing typed `/2` request and Workbench budget owner.
The advanced view retains the generated complete tool/input schemas and sends
arbitrary supported JSON objects without injected query/limit fields; guided
fields have explicitly described precedence while all other parameters survive.
Per-index limits, verification/status/budget inputs and opaque native cursor
bytes remain intact. Cursor continuation is offered only for a generated tool
schema supporting that input and uses the captured original request/scope.
Complete native results/errors, unknown fields, source locations, warnings and
truncation survive full JSON/Markdown copies/exports. Evidence is inert text.
The generated manifest is reference data, never live readiness or authority.

After returned-scope validation, browser WebCrypto materializes native metadata
through the same pure codec used by the Node host. Original raw results remain
immutable for copies/exports; derived cards use only validated logical bodies.
The async proof rechecks current session/scope before and after each await and
before publication. Proof custody is bound to the exact raw object and a full
raw-graph snapshot, including inline and unknown fields. Sync reuse retains the
original scope guard; another caller cannot rebind a stale or changed object.
Repeated validation reuses that bounded original proof without callback chains. Unsupported metadata retains the raw response with an
explicit notice, without guessed references or citations.

Question results reuse the shared complete Answer presentation and navigation
owners, including every combined member, assessments, advice, roles, gaps,
work and original evidence. Citation DOM identities include original member
position, so equal record hashes in different members remain distinct. Native
member/publication/full-scope checks precede projection. Browser evidence
buttons focus the complete retained record; they do not imply editor-open
privileges. Failed/unqueried members and unsupported future packets remain
visible with their complete original data rather than fabricated assessments.

Scoped request-owner and synthetic-I3 Chromium tests establish presentation
behavior only. The actual Search component consumes all three Rust-emitted
combined Answer cases and a Rust-emitted context packet, preserving unknown
fields and disambiguating equal record hashes by original member position.
The direct-packet case adds an explicitly synthetic I3 scope observation; it
does not establish native grant or transport qualification. Actual A2/native
transport, packaged browser/editor, viewport and source-verification
qualification remain separate.

The existing Explorer catalog generation adds `search/tools` to the accepted
inert suggestion-navigation route enum. `--write-mcp-catalog` derives that one
catalog extension from the existing validators; tool names, request fields,
result shapes, native authority and digest formats are unchanged. All retained
guided route literals remain independently checked. Shared browser Search reuses
the existing pure Workbench UI budget owner; its exact module and Search screen
are allowlisted for that named bundled presentation, not host/session code.


Static ORT compilation accepts `--parallel 2` (the unchanged default) or the
explicit `--parallel 8` choice for hosts with measured CPU/RAM headroom. Pinned
Ninja bootstrap remains at two workers. The existing build receipt records the
exact worker count in its canonical argv; verification accepts only these two
counts and compares the entire command, including targets/order, with no extra
flags. This throughput choice does not change artifact-size, lifetime, cleanup,
retry or qualification bounds and does not rehabilitate earlier failed runs.


The single lossless native-metadata validator lives in
`packages/ui/src/nativeMetadataCodec.ts`. Node injects standard SHA-256 while
the browser suspends digest requests to native WebCrypto and reruns the same
validator; no unverified intermediate graph is published. The Node API remains
synchronous through generated runtime/declarations and thin existing facades.
Native digest framing, canonical byte domains, strict unknown-codec refusals
and all existing structural caps are unchanged. Source data is compared for
proof custody without imposing metadata namespace or integer restrictions.
The extension packager validates the captured runtime bytes against this exact
source producer before staging; its two named host modules add no second
browser validator. Complete original native replies remain copy/export authority.

Ranked-origin display decoding preserves native Open attribution as an empty
`project_ids` array through publication-reference restoration, combined rows and
file-specific follow-up selectors. Empty attribution creates no Project and
grants no read or editor authority. Existing exact index/source-root/path,
publication, bounded unique Project IDs and original receipt checks remain;
the host still requires an actual retained explicit Open selection before a
projectless source read or editor effect. Workbench plan admission retains its
separate nonempty Project requirement. Regression controls live in
`packages/vscode/src/test/nativeOpenOrigins.test.ts`.


Windows owned-process receipts additionally retain bounded diagnostic PID/image
observations (at most 128 identities and 1,024 image characters each), queried
only on the same held handle after exact job-membership proof. Image lookup
failure is diagnostic data. Names never exclude a member or alter waiting,
cleanup, the original five-second bound or qualification. This additive
observer does not turn earlier forced cleanup into natural settlement.

Browser Strategies and Planner reuse the existing closed Strategy model, all
25 versioned core templates, validation, prompt compiler, snapshot and Plan
algorithms. Their pure owners remain single source modules; shared UI facades
expose them without importing the Node transport, workspace filesystem or
editor host. The existing Node runner injects SHA-256 into the same bounded
runner that browser WebCrypto consumes. The digest recipe and persisted
Strategy/Studio/Plan shapes are unchanged. Exact pure-module allowlists include
the extracted draft and Planner helpers; the import boundary remains enforced.

Browser runs capture one explicitly applied originating index through the same
Search/A2 owner. The actual pinned backing binding is required; no scope or
project identity is invented. Each read checks the original session, scope and
draft revision before and after waiting. Single-member combined results are
projected only after exact member/publication-head checks, while complete
original native outer replies remain in the run's copy/download evidence.
Combined publication-vector authority and A2 scope identity retain their
different native digest domains. No browser projection grants read authority.

The runner conserves its existing call, fanout, concurrency, evidence and source
budgets. Browser elapsed time uses a monotonic clock; a child wait never exceeds
the original remaining deadline. Timeout or a changed owner cannot trigger a
replay, later read or publication into a successor draft. Native work may still
finish after the UI stops waiting. Saved-source receipts remain native data;
unsaved editor-buffer checks are unavailable in the browser and runs disclose
that limit rather than claiming a full match.

Drafts and complete run observations live only in memory under the exact
management-session object, survive navigation/remount in that session, and are
cleared when it ends or is replaced. Hidden/unmounted views release pending
confirmations and invalidate callbacks. Replacement uses the original draft
revision, and Planner retains validation, dependency/cycle checks, derived
blocked/stale states and explicit completion confirmation. Downloads and
clipboard operations never execute an agent. Browser Plan downloads do not
establish a workspace save or a verified `.airk/plans` handoff; the editor's
existing save/overwrite/path owner continues to provide that capability.
Focused browser/DOM controls establish these callbacks on synthetic replies;
they do not qualify native transports, embedded assets or packaged clients.


### Browser guided evidence workflows (current implementation)

Search → Evidence tools addresses the same thirteen retained route names in both
hosts. Browser routes share the existing management Search catalog and applied
A2 scope owner, not an editor-window selection or agent default. Switching tools
keeps their form state and full receipts in that captured session. The visible
scope is selected by names; scope/session replacement revokes any captured
follow-up reader before dispatch or delivery. These are implemented browser
workflows; runtime, installed-host and cross-platform qualification are separate.

Code Symbols, textual References, indexed Outline, Document Facts, Inspector,
citation Checker and indexed Changes use dedicated forms and canonical native
operations. Existing FactHandles/factList, citation parsing, native saved-source
observations and publication-bound continuation remain their single owners.
Advanced supported native arguments survive; original indexed path/name and
opaque token bytes are not trimmed or normalized. Native open kind labels remain
available. File inventory uses the native `list_files.prefix` spelling. Browser
source actions copy the exact returned location or inspect it through the same
scope; they never imply privileged editor file opening or unsaved-buffer access.
Checker requires one originating index, uses the existing fifty-citation parser
and twenty-five distinct-path checking bound, and explicitly identifies every
unchecked or omitted citation. Missing receipts never become a source-match claim.

Review Changes, Impact and Tests share `explorerReviewCore.ts` with the original
editor Git adapter. The browser supplies explicit relative paths or supported
unified-diff headers. It does not observe Git, staging or live source files;
quoted/escaped or unsafe paths refuse rather than being guessed, and hunk text
cannot create path metadata. The same declaration/reference/test inventory
sampling, ninety-second report deadline, bounded publication restart, fifty-file
pages, saved-source budget and candidate limits are preserved. Snapshot SHA-256
uses the same JSON bytes with an injected standard hash provider; browser hashing
uses WebCrypto. Old editor Git behavior remains covered by its unchanged tests.
Manual provenance is explicit in every browser report; candidates are neither
executed tests nor complete semantic impact. Native scope refusals cannot become
a successful candidate fallback. Outstanding native work after a wait expires
stays unknown and is never replayed.

Library, Studio and Planner consume the existing versioned templates, validators,
prompt compiler and bounded strategy runner with injected transport and hashing.
Browser imports/downloads do not claim that a plan was saved under `.airk/plans`;
workspace save, confirmed saved-path handoff, Git and editor buffers retain their
existing editor owners. Actual native backing metadata is required where the
existing strategy/plan identity needs it; a selected index ID or grant digest is
not substituted for that metadata.

Complete JSON and Markdown exports retain every original request/native reply,
publication, unknown field, failed member and omission alongside any derived
view. Inspection and continuation retain their original receipts. Historical
scope/input/publication reports cannot drive current source actions. Clipboard
or download failure is visible while complete retained evidence remains
available. No generic raw tool form is counted as a guided workflow migration,
and no native wire shape, digest domain or `airk-state/1` format changes here.


Guided workflow captures also retain presentation custody: the actual outer
`PageVisible` context and exact subroute generation must still match before and
after every native call. Hiding a page, switching tools, unmounting, or leaving
and returning invalidates the old follow-up reader without revoking the native
session or inventing cancellation of a dispatched call. A held read may finish
under its original native owner; it cannot start the next Checker/Review/Strategy
read or publish a result into a replacement view. Forms, drafts and complete
historical receipts remain available. The same guard applies to all thirteen
browser guided routes, including retained hidden subviews.


Browser diff input supports separate unquoted `diff --git` sections with coherent
file headers and counted unified hunks. Binary, standalone, combined, mode-only,
quoted, duplicate-destination or incomplete/mismatched sections refuse the whole
patch before native reads; the UI directs the user to supply every old/new path
explicitly instead. No nonempty subset is labeled a complete parsed change list.
Guided exports additionally retain an immutable snapshot of original form fields,
complete Checker prose and additional arguments. Editing a form after a read or
inspecting a result cannot rewrite those original inputs; each follow-up retains
its own complete actual native arguments and reply.


Manual browser Review inputs omit unobserved staging and working-tree fields;
`false` is not substituted for unknown Git state. The editor adapter still emits
its actually observed booleans unchanged. This optional presentation field is
not a native wire or persisted-index format change.
