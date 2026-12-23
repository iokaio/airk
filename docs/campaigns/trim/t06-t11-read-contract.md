# Shared read contract for Trim T06 to T09 and T11

**Status:** accepted on 20 December 2026 and recorded as Decision 185. It was written by Opus and reviewed by Sol in four rounds in the Trim Run (`P202/contract`). The last review (`r3-review.md`, SHA-256 `DCD7427D…9CB2`) accepted S0, and its exact replacement text is included here. The slice that owns a row marked pending adds the definition here before it lands.

Base `b6004f4c4acb1defbacee7ddb80391bd72982e63`. Statements about current behavior come from reading the cited lines. Paths are under `crates/` unless they start with another top-level folder.

## Consequences to keep in mind

- A requested subtree inside a repository choice cannot be written as one S0 arm. Section 2 defines the effective arm that the digest binds.
- T06c needs the token and the scope digest first, because its tree has pages. It therefore lands their code, and T07 takes it over.
- The scope digest does not include withheld paths. It binds the revisions that determine them, so a token cannot be used to confirm a guessed path.

## Summary

- **No new crate, dependency or manifest change.** Shared types live in `airk-core`.
- **S0 has landed.** It adds five closed Core modules and a test with hand-written cases. It changes no existing type, caller or generated contract.
- **Landing order:** S0 and T10, then T06a and T06s, then T06b, T06c, T07, T08, T09a, T09b and T11. Several of these can be written at the same time.
- **To record:** the rows of the change table that are marked exact, as one numbered decision. Each pending row is added when its owner freezes it. No owner question remains open.

## 1. Folders, repositories and locations

**S0:** `airk-core/src/location_selection.rs` and `repository_boundaries.rs`. Their documentation and the fixtures in `airk-core/tests/fixtures/read_contract/` are the contract.

| Type | Meaning | Used by |
|---|---|---|
| `Location` | Index ID, source root ID and root-relative path. `""` is the root | T06b, T06c, T07, T09a, T11 |
| `LocationMode`, `LocationArm`, `LocationSet` | A union of subtree and repository arms, less subtree exclusions, over stable IDs | T06c, T07, T09a, T11 |
| `LocationSelector`, `LocationInclude`, `LocationRequest` | What a caller typed. `.` is the root, and `@alias/…` is below an extra root | T06c, T07, T08 |
| `RepositoryBoundary`, `BoundaryGap`, `SourceBoundaries` | What discovery observed in one source root | T06b, T06c, T07, T09a |

A folder is an index, so its identity is `IndexId`. An ordinary directory exists when a published file lies beneath it and needs no manifest.

**Three kinds of uncertainty:**

| Evidence | Representation | Effect on a repository choice |
|---|---|---|
| Root never examined | No `SourceBoundaries` | Refuse it in that root |
| Uncertain branch | A `BoundaryGap` at its path | Stop that arm at the branch and report `repository_uncertain` |
| A bound reached somewhere unknown | `unlocalized` | Refuse it in that root |

Refuse a requested repository whose own boundary is uncertain. Subtree choices keep working, but they never recover withheld files.

**T06b requirements:**

- Probe `.git` at each eligible directory the walker reaches. Accept a plain directory holding a plain `HEAD`, or a file of at most 4,096 bytes with one valid `gitdir:` line. Check the form, then discard the target. Never follow, store, log or return it.
- Record a gap even when the protected walker rejects a directory before yielding it. Today a `.git` file under index exclusions ends the scan (`airk-ingest/src/policy_ignore.rs:257-262`, `airk-ingest/src/lib.rs:1558-1565`), and the matcher keeps its failure for later paths (`policy_ignore.rs:223-241`). Withhold that branch and report `ignore_rules_unavailable`. Continue with siblings only while their own matcher is still trustworthy. Otherwise fail the scan as now.
- Publish the roster with the final batch of a full scan, through the seams T06a leaves. A path-scoped update keeps the previous roster, and a `.git` change hint forces a full scan.
- Report the files that indexing leaves out because of their format.

**T06a owns native root identity capture and comparison.** Its single function obtains the canonical directory path, volume or device, file ID and creation time, with absence represented explicitly. T06a records and rechecks that identity for each full scan and binds it to the scan's publication. **T06c owns `RootWitness`.** It builds the digest from T06a's function at approval and live rechecks, and from T06a's publication-bound scan record when comparing the scan to the approval. T06c does not capture scan identities independently, implement a second identity function or edit scan files.

**Folder tree.** T06c owns `LocationTreeRequest` and `LocationTreeReply` in `airk-core/src/location_tree.rs`, and one protected native method that carries them.

- The request has an `EvidenceBase` (section 5), a `LocationRequest`, the parent, depth, repositories-only, limit, `limits` and continuation. The continuation is the token from section 5, with the operation name `locations`.
- Each row has a `Location`, its kind, an indexed spelling that can be pasted back, and coverage. Load children on demand. The reply contains only the effective selection.
- T06c serves only the reviewed protected one-folder tree, narrowed by repositories and subtrees. It adopts the existing guarded delivery writer in its first landing, and checks the frozen catalog, permanent source policy and publication authority through the write.
- Unsupported group and multi-folder defaults return `selection_unavailable` without a broader read. No installer is built while that refusal exists.
- T07 replaces that refusal with canonical group resolution and transfers the method to the shared executor. The tree stays its own method. No public agent route opens in this transition.

## 2. Resolving a selection

**Owner: T07**, in `airk-core/src/scoped_reads.rs` (compiled form) and `airk-kernel/src/location_resolution.rs` (resolution). The inputs are S0 types, so T06c and T07 meet only at two functions. T06c provides them:

- a ready group as a `LocationSet`;
- shared availability as denied `Location` subtrees, already projected through every registration and alias of the same directory.

Resolution order:

1. Resolve the base and any folder qualifier from identities the caller may use. `folder:` and `group:` settle a shared name.
2. Freeze the catalog, policy and publication revisions.
3. For an agent, subtract the availability denies from the base now. Everything after this step, including lookups and errors, sees only the effective base.
4. Resolve each requested inclusion inside that base. An unqualified path is allowed when exactly one eligible member and root can hold it. Otherwise require a qualifier.
5. Intersect each requested inclusion with each base inclusion, as described below. With no supplied list, use the base. A supplied list that resolves to nothing is refused.
6. Subtract saved, requested and policy exclusions from the whole union.
7. Remove a duplicate only when the two predicates are equivalent. Never merge two checkouts. Refuse a result larger than `MAX_SET_LOCATIONS`.

**Effective arm.** S0's `LocationArm` is what a caller or a group says. It cannot hold an intersection, such as the subtree `src/api` inside a repository choice. The resolved form can. `EffectiveArm` is `{at, repository}`: the files below `at` and, when `repository` is a location, only those whose nearest detected repository is exactly that directory.

| Arm | Effective form |
|---|---|
| Subtree at P | `at` = P, `repository` = null |
| Repository at R | `at` = R, `repository` = R |
| Intersection of two arms | The deeper `at`. The repository that either arm names. Empty when the two arms differ in index or source root, when neither `at` contains the other, or when they name two different repositories |

Stops are not stored in the arm. They follow from `repository` and the boundaries of the publication that is read. Stops belong to one arm: for `--path apps --repo apps/payments-api`, a nested demo is outside the repository arm and inside the subtree arm, so it is included.

**Private and public parts.** The compiled predicate, stops, policy exceptions and withheld branches never leave the service. `ReadStatus` is display data, produced by one native projection after the scope was enforced:

- `selection` shows the authorized inclusions as requested, and the exclusions that the caller typed or may see in the group. The base named in `scope` still applies to them.
- `scope` is `folder:<name>`, `group:<name>`, or `selection` when the base combines several. Nothing else decodes.
- A gap that names a folder, path or count is emitted only when that fact is itself authorized for this caller. A protected read may name an unavailable member.
- `restricted` means that `selection` describes the requested area and the answer used only the permitted part. It appears at most once and carries nothing. An agent learns no more than that.
- A reply holds at most 256 gaps. A producer with more keeps the first ones in their declared order and adds `size_budget`. When one was due, it always keeps `restricted`.
- Decoding is a structural check and grants nothing. The Rust producer validates what it constructs before delivery.

**Enforcement points.** Compile the virtual-path and source-path predicates from the same selection. Replacing the path list is not enough:

| Path | Current location | Requirement |
|---|---|---|
| Whole-scope shortcut | `airk-core/src/scoped_reads.rs:229-256` | False whenever a stop or exclusion exists |
| Path check | `airk-store/src/current/read_scope.rs:94-102`, `:143-153`, `:375-394` | Applies to every filtered read |
| Candidate list capped at 4,096 paths | `airk-kernel/src/current/search.rs:219-261` | Replace with a predicate applied while candidates are read |
| Ranking statistics | `airk-store/src/current/lexical/ranked.rs:147-191` | Count chunks and matches in the selected evidence, for owners and agents |
| Recent changes, query projection, index metadata | `airk-store/src/current/recent.rs:245-276`, `query_projection.rs:261-277`, `airk-kernel/src/scoped_reads.rs:638-665` | Same selection. A shortcut needs proof of unrestricted access at that publication |
| Relationships | Kernel related and reference reads | Check both endpoints |
| Delivery, caches and batch lines | `airk-catalog-control/src/catalog_authority.rs:154-169` | Recheck the same authority and policy revisions, also on a cached hit |

**Failures.** The CLI exits 2 for what it can decide alone and 1 for what the service decides.

| Code | When |
|---|---|
| `location_malformed` | The request does not decode. Exit 2 |
| `scope_name_unknown`, `scope_name_ambiguous` | Existing codes for the base or a folder qualifier |
| `location_folder_required` | More than one member or root could hold the path |
| `location_not_found` | Nothing is published there in the effective base, including a requested exclusion |
| `repository_not_found` | The directory exists and is not a detected repository |
| `repository_unresolved` | The boundary evidence does not settle it |
| `selection_empty` | Nothing is left after intersection and exclusions |
| `group_review_required` | A rule needs review (section 3) |

Outside the effective base, AIRK does not distinguish a hidden path from a missing one. For an agent, every service-decided row becomes the existing `scoped_read_unavailable`. A requested exclusion that matches nothing is refused, because a typing mistake would show material the caller meant to hide.

## 3. Saved groups and stored state

**Owners: T06c** for groups, in `airk-core/src/group_rules.rs` and the registry, and **T06s** for managed state and setup.

### Groups

A group keeps its `QueryProject` identity (`prj_`). Its membership scope, today a list of positive atoms (`airk-core/src/index_catalog.rs:311-329`), becomes a list of rules.

| Rule field | Content |
|---|---|
| `id` | `rule_` and 32 hex characters. Stable while the rule's position and mode are unchanged |
| `at` | A `Location` |
| `mode` | `subtree`, `repository` or `exclude`. No exact files and no groups |
| `reviewed_root` | The `RootWitness` the user reviewed |
| `review` | Absent, or the reason the rule needs review |

- Two reviewed operations, `create_group` and `set_group_rules`, carry the complete rule set and the expected scope revision. They replace `create_project`, `set_membership` and `remove_membership`, so one review can cover several folders. Rename, removal and workspace default keep their own reviewed operations.
- Validate the whole set on every edit, including an edit that only changes exclusions: stable IDs, current witnesses, at least one inclusion and a nonempty result. Limit a group to 128 rules.
- `scope_revision` is the group revision. Recording a review reason raises it.

| Finding | Inclusion | Exclusion |
|---|---|---|
| Directory missing | Review: `location_missing` | Keep the rule, and apply it again when the directory returns |
| Root replaced, or its witness cannot be checked | Review: `root_replaced` | Review: `root_replaced` |
| Repository boundary gone | Review: `boundary_lost` | Not applicable |
| Boundary uncertain | Review: `boundary_uncertain` | Not applicable |
| Folder or root removed | Review: `folder_removed` | Review: `folder_removed` |

The service writes the review reason when it publishes a full scan or changes the catalog. A read also checks and refuses, but never writes. **Only an authorized edit clears a reason.** A directory that reappears does not. Rules have no foreign key to folders or roots, so removing a folder cannot delete the evidence that a rule needs review.

A group with any rule in review answers `group_review_required` to its owner, with rule IDs and reasons in list, preview and read. For an agent, a rule in a denied member is simply part of the anonymous `restricted` gap. It does not stop an otherwise valid mixed group.

### Managed state `airk-state/3`

**Owner: T06s**, under its own brief. It lands before T06c's registry schema 14 and before T07's protocol 3. Otherwise a .202 installer would point at the schema 13 store: today it treats `airk-state/2` as the current generation, retains its locations and reports `retain_trim` (`airk-service/src/setup_role/in_place.rs:78-84`, `:132-140`, `:388-393`).

**General rule.** A verified managed record whose state identity differs from the current one is a replacement source, read only as metadata. A later build then changes one constant. Today's rule instead names `airk-state/1` and a patch below 201 (`in_place.rs:71-76`).

- Keep the program path and install ID. Use storage below `trim/<install-id>/state-3/…`. The current suffix has no generation (`airk-service/src/setup_role/plan.rs:354-360`).
- Use one classification everywhere: plan, prepare, verification, transaction, admission, recovery and finalization. The places that test it today are in `setup_role/{in_place,mod,transaction}.rs` and `airk-cli/src/role_admission.rs:400`, `:544`.
- Preview the fresh data, state, cache and log roots. Refuse any overlap with sources or the old roots. Leave the old roots and sources untouched, and say that folders and agent availability need review again.
- A repair or update within one generation keeps its roots and choices. A downgrade is still refused.

**Stopping a running predecessor.** Setup sends `Health` and `Shutdown` with the candidate's own protocol number (`airk-service/src/setup_role/effects.rs:259-305`, `:326-365`). A running .201 compares that number first and answers `Incompatible` (`airk-service/src/service_runtime.rs:659-668`), so a protocol 3 candidate could not stop it.

- Use the protocol recorded in the predecessor's verified installation record, `contracts.i1_protocol` (`airk-core/src/install_record/mod.rs:106`). Keep the exact user, image, instance and process-exit checks.
- The exchange only checks health and shuts down. It never opens or migrates the old registry. Every other route still refuses an older protocol.
- If the recorded protocol is missing or unsupported, or the drain cannot be proved, give the typed refusal and leave the predecessor installed and running.
- Phase qualification replaces a **running** .201 (schema 13, `airk-state/2`, protocol 2) with the real .202 candidate. It also covers a stopped predecessor and a repair within one generation.

**Registry, T06c.** It accepts only schema 14. Replace the `1..=13` guard (`airk-store/src/service/registry.rs:823-827`) and the promotion code. An older schema inside a current-generation root is a typed refusal with recovery guidance.

### Terminal fixtures

`fixtures/schema/airk-state-1-terminal` is compiled into live tests. T06c lists each assertion and gives it one of these outcomes:

| What the assertion proves | Outcome |
|---|---|
| A fresh registry has the reviewed layout | Replace with hand-written schema 14 expectations, not output of the production SQL |
| An old store is refused or replaced without being opened | Keep, with the captured bytes unchanged |
| An old layout is accepted or upgraded | Remove, and record the reason |

Remove `scripts/dev/derive_terminal_registry_schema.py` and the fixture entry in `scripts/container-inputs.json` only when nothing compiled or documented uses them.

## 4. Index freshness

**Owner: T06a**, in `airk-core/src/index_freshness.rs`. Blocker B2 governs, and S0 contains no freshness type. Other slices may rely on this:

- Each folder has one state: `current`, `changes_detected`, `refreshing` or `unknown`. It comes with the time of the check, the last full reconciliation, a reason, and a count only when it was measured and may be shown.
- `current` needs a completed full reconciliation bound to the exact publication read. A later check also needs unbroken native observation since then, with nothing pending. Anything unproven is `unknown`. A queued or paused job is not `refreshing`.
- A successful full scan that changed nothing still records its check. Today that record is dropped (`airk-kernel/src/current/indexing.rs:827-833`).
- T06a provides a native whole-folder refresh whose receipt proves the publication it produced.

Freshness, search coverage and source verification are separate answers. Coverage is `CoverageState` and `CoverageGap` in S0. Verification stays on each citation with the existing `SourceCheckState` (`airk-core/src/verification.rs:583-593`).

After T06a lands, T07 adds two fields to `ReadStatus`: `index_freshness`, which is the least certain state among the members, and `folders`, with T06a's report for each member. Neither may count or name anything outside the selection.

## 5. Search, pages and the native read

**Owner: T07.** S0 fixes the shared vocabulary in `result_page.rs` (`MatchMode`, `HitKind`, `ResultCategory`, `ResultFilters`, `ResultOrder`, `ResultTotal` and page sizes) and in `evidence_report.rs` (`ReadStatus`, `CoverageGap`, `EvidenceCitation`).

### One typed read method

T07 adds one request and two replies to the protected native pipe. T09a and T11 add operations to it later. `PROTOCOL_VERSION` goes from 2 to 3 in T07's landing, and version 3 stays unreleased until the phase is complete.

`ControlMethod::EvidenceRead { request: Box<EvidenceReadRequest> }`. Every type is closed. The fields are in this order:

| Field | Type | Rule |
|---|---|---|
| `base` | `EvidenceBase` | `{"kind":"named","name":…}` for one folder or group, by ID, name, `folder:<name>` or `group:<name>`. `{"kind":"workspace","path":…}` for an absolute path: its stored default, then the only folder that covers it. Both compare spellings. A Windows path is the same with and without the `\\?\` prefix, and letter case does not count. A stored default that is no longer valid is refused, never replaced. This is the closed caller selector that the tree and evidence requests share. It accepts only these two kinds |
| `locations` | `LocationRequest` | S0. Absent means the whole base |
| `operation` | `EvidenceOperation` | `{"op":…,"input":{…}}`, tagged beside its input. The input contains only operation selectors and decoded, normalized settings |
| `limits` | `{time_ms, max_bytes}` | Each optional. The service fills an absent value from the operation's default and refuses one above its ceiling |
| `continuation` | Optional text | Section "Continuation". This is its only place: no input contains one. An adapter for an older tool shape extracts its cursor once into this field |
| `context` | Optional `ReadContext` | Section "Read context" |
| `refresh` | List of finished refresh jobs, one for each whole folder of the base; empty by default | The service checks each entry against its job record: an index job of that folder that succeeded, with that attempt and publication. Anything else is `invalid_arguments`. Only on the first page of a `search`. Refused with `read`, any location, `continuation` or `context`. The check dates only a read that the service admits within 60 seconds after the last of the jobs ended; a later read, or an end in the future, gets the ordinary freshness |
| `usage_client` | `ClientFamily` | As on `ToolsCall` |
| `read_attempt` | `ReadAttemptBudget` | Required. It is the absolute monotonic deadline of this one call |

| `op` | Input | Landing |
|---|---|---|
| `search`, `read` | `SearchRequest`, and the document or code request with T10's selectors | T07 |
| `overview` | `ProfileRequest` | T09a |
| `map`, `verify` | `ChangeMapRequest`, `VerifyRequest` | T11 |

Each input type holds everything that changes the answer: query, match mode, kind, focus, filters, order and page limit, and where they apply the component, active path, brief, target or written change. Its owner records it when its slice freezes. An operation that is not built yet does not decode.

**Replies**

| Variant | Fields, in order |
|---|---|
| `ControlResponse::EvidenceRead { reply }` | `status` (`ReadStatus`), `result` (`{"op":…,"output":{…}}`, the same operation), `continuation` (optional), `context` (`ReadContext`) |
| `ControlResponse::EvidenceReadFailed { error }` | `code`, `message`, `retryable`, `retry_after_ms` (optional), `details` (optional), `context` (optional) |

`details` is one of `{"kind":"candidates","names":[…]}`, with at most 32 authorized names, `{"kind":"rules","rules":[{"id","review"}]}`, and `{"kind":"changed","what":…}` from "Read context". Codes are those of sections 2 and 5 and the existing service codes, such as `registry_busy`, `catalog_admission_pending` and `scoped_read_unavailable`, unchanged. Malformed input that gets past decoding is `location_malformed` or `invalid_arguments`. The service never turns an invalid value into a default.

**What an error may carry.** Attach a `ReadContext` and detailed error metadata only while the caller remains authorized to see them at delivery. If access is lost after resolution, emit only `scoped_read_unavailable`, with no context, publication or member metadata, details or partial evidence. If a guarded write already started, stop under the existing writer semantics.

**Transport**

| Boundary | Rule |
|---|---|
| Request and response frame | 128 KiB and 4 MiB, the constants that `ToolsCall` uses (`airk-core/src/service.rs:925-952`) |
| Response budget | The operation's native allowance and 10 seconds. The allowance is 5 seconds for `read` and 120 seconds plus 5 for the others, as today |
| Native deadline | From `read_attempt`, in `native_deadline` (`airk-ipc/src/control.rs:197-220`) |
| Checkpoint admission | Required, like every method not on the exempt list (`service_runtime/native_admin.rs:16-35`) |
| Registry observation class | Not a registry observation. Add it beside `ToolsCall` in `airk-service/src/service_management.rs:1241` |
| Console metadata relay | Refused with `console_method_not_reviewed`, beside `ToolsCall` (`airk-core/src/service.rs:601`) |
| Session relay | `relay_rule` passes `EvidenceRead` and `LocationTree` as reads of the owner, and no other new method. The frame holds the native request without `usage_client` and `read_attempt`. A frame of either method that supplies one of them is `session_invalid_request` and reaches nothing. The session adds the attempt to both, from its own clock, the frame's request ID and the operation's native allowance, counted from the receipt of the frame. It adds `usage_client: vscode` only to `EvidenceRead`. No member names an audience or a grant. Closing the request or the session cancels the native read. When the service is replaced, every read without an answer ends at once with the retryable `service_restarted`, and its native read is canceled. Only the reply of the same operation is passed on; any other is `unexpected_response`. A reply that was cut off arrives as a failure |
| Loopback HTTP | `POST /admin/api/v1/call/evidence.read` and `/admin/api/v1/call/evidence.locations`, only with an admitted browser session. A Bearer is refused there. `/mcp` and `/api/v1` have no route for either method, so evidence stays refused there until T15 |

T07 writes independent wire examples by hand for each base, each operation, both replies and each refusal in this table.

### One executor for every adapter

**Admission.** Two adapters may name a base: a direct CLI connection on the protected pipe, and the two Admin routes `evidence.read` and `evidence.locations` for an admitted browser session of the same account. Both read as the owner. The Admin adapter sets that audience as a Rust argument; no member of the request sets or widens it, and the session is checked again before the first byte and at each write. Every other adapter enters the same executor in process with the authority it already holds: the window grant, the Admin grant, the project binding, the worker's member authority or the agent audience. That authority is a Rust argument and never a request field. The request can only narrow it.

**Execution.** The executor resolves access, selection and publications before discovery. It applies one compiled predicate and one ranking, and produces one `ReadStatus`. It accepts no scope that an adapter compiled.

**Delivery.** T07 builds the guarded delivery context for `EvidenceRead` exactly as for `ToolsCall`. Typed replies, replies in an old tool shape, cached replies and errors all use that writer. A reply is bound to access and not to a publication staying the newest one. Each member answers from one committed publication, and the reply names it. A publication that follows does not change or refuse the answer. No read takes a lock that keeps a scan, an automatic check or another read waiting. Before the first byte the service compares the agent availability of every folder in the base with that of admission. Before the first byte and at each write it checks the kept catalog issue, the live selection, the reader's policy authority, the deadline and cancellation. Lost access before the first byte leaves only the fixed refusal. After it, the transmission stops.

**Retirement.** `ToolsCall` and `ToolSelection::Open` keep their shape for live callers (`airk-core/src/service.rs:350-364`, `:789-801`). A surviving tool adapter only translates and has no execution of its own.

| Landing | Converts or removes |
|---|---|
| T07 | Every continuing Find and Read adapter, in one landing: open, window, Admin, project, worker and per-member (`airk-frontend/src/combined_frontend/agent.rs:200`). It deletes the execution each one had |
| T08 | The public CLI's evidence use of `ToolsCall`, as its live callers move to `airk.cli/1` |
| T09a, second landing | The session map and its remaining callers |
| T11 | The Related adapters, which move to the Map reader. It deletes the old execution |
| T12 | Each private evidence adapter of Workbench, with its last consumer |
| T13 | Each private evidence adapter of the editor, with its last consumer |
| T15 | The public MCP and HTTP evidence adapters, aliases and dispatch arms, with the last consumer |

Help and other live operations stay. A path that cannot meet this boundary at T07 is refused at once, not kept as a fallback.

### Canonical encoding

A digest is `framed_digest(domain, fields)` (`airk-core/src/identity.rs:156`). A JSON field is the compact UTF-8 `serde_json` encoding of the decoded, closed Core type:

- Keys keep the declared order shown here.
- Service defaults are filled in first, so an omitted default and the same explicit value encode equally.
- In the types that this section defines, an absent value is written as `null` and an empty list as `[]`. S0 types use their own recorded encoding, which omits them.
- Lists marked "sorted" are sorted by their Rust order. Other lists keep the caller's order.

T06c lands this code, in `airk-core/src/read_scope.rs` (`EvidenceBase`, `ResolvedBase`, `EffectiveArm`, `EffectiveScope`, `MemberPublication`, scope digest) and `read_continuation.rs` (both token digests and the token), because its tree uses it first. T07 owns both files afterwards. `EvidenceBase` and `ResolvedBase` are declared and encoded separately.

### Scope digest

Domain `airk/read-scope/1`, one field: the JSON of `EffectiveScope`.

| Key | Value |
|---|---|
| `audience` | `"owner"` or `"agent"` |
| `base` | `ResolvedBase`, the closed identity that the service derives. It is never accepted as the caller selector. `{"kind":"folder","index_id"}`, `{"kind":"group","group_id","revision"}` or `{"kind":"selection","folders":[IDs, sorted],"groups":[{"group_id","revision"}, sorted]}` |
| `availability_revision` | The service-wide availability fence (section 6) for an agent, `null` for the owner |
| `members`, sorted by `index_id` | `{"index_id","source_revision","policy_epoch","policy_digest","include":[EffectiveArm, sorted],"exclude":[Location, sorted]}`. `exclude` holds the requested exclusions. `policy_digest` is `null` without a policy |

- The group revision stands for saved rules and exclusions, and the availability fence stands for agent denials. Withheld branches are not encoded. The state digest adds the publications, which settle repository stops and withheld branches.
- It excludes the grant nonce, service instance, window, session and catalog revision (`airk-core/src/scope_records.rs:80-89`). An unrelated catalog edit, a new connection or a restart leaves it unchanged.
- A rename changes nothing here. The request names the base, so repeating a page with the old name fails as an unknown name.

**Existing authority digests.** They keep their own purpose, and T07 owns their changes:

| Domain today | Disposition |
|---|---|
| `airk/scoped-read-authority/selection/1` and `…/open/1` (`airk-kernel/src/scoped_reads.rs:240`, `:351`) | Become `/2`. The scope digest replaces `atoms`, and the grant fields stay |
| `airk/combined-selection/1` (`airk-core/src/combined_reads.rs:467`) | Becomes `/2`, with effective arms in place of `ScopeAtom` |
| `airk/scoped-cursor/admin-selection/1` (`airk-kernel/src/scoped_reads.rs:227`) | Removed. The page token replaces it |
| `airk/scoped-cursor/1` (`airk-kernel/src/scoped_reads.rs:1157`) | Ends with the last tool that still pages by it |
| `airk/combined-selection-authority/1` (`airk-frontend/src/combined_frontend/snapshot.rs:167`) and `airk/session-scope-grant/1` (`service_runtime/scope_grant.rs:117`) | Domain and fields unchanged |

### Read context

`ReadContext` is `{"scope": <scope digest>, "publications": [MemberPublication, sorted by index_id]}`. `MemberPublication` is `{"index_id","revision"}`, and `revision` is `null` for a member that could not be read. These are the bindings that a page token carries. The service stores no snapshot.

1. The first reply, or the first error after resolution, returns the context if the caller may still see it at delivery.
2. Each later request may send it back unchanged, with the same base and locations. A search names every folder of its selection, a document read only the folder that it reads. A caller that keeps one context over several requests adds each folder that a later reply names for the first time. It never replaces an entry.
3. The service resolves access first. Lost access is `scoped_read_unavailable` and nothing else. It then recomputes the scope digest and the publication of each folder that the operation uses, and compares them with what the context names, once the members have answered and before any member's refusal is chosen. A document read ignores the entries of other folders. When its path does not resolve, the folder is the one that the request names, or the only one that can hold the path. Without such a folder the missing path is reported and no change. A folder that the context does not name is no difference.
4. A difference ends the request with `read_context_changed`, and `details` is `{"kind":"changed","what":"scope"}` or `"publication"`. The service never continues on a newer publication.

The context grants nothing. It names only members that the caller may know: a member denied to an agent is not listed. A page token in the same request is checked separately.

### Search and results

`airk.agent.find/2` replaces version 1. The operation input has the query, `MatchMode`, optional `HitKind`, `ResultFilters`, `ResultOrder`, limit and detail. Each result has its file `Location`, revision, source hash, category, hit kind, match text, enclosing definition and verification. It has an `EvidenceCitation` only when the native locator is exact, so a hit on a whole file has none and cannot get a reference. This also removes `DocumentLocation::Page`, as Decision 182 assigns. An empty result is a success. It says when filters hid every match, and it warns when filters hide possible contracts or tests.

`ResultFilters` replaces `SearchFilters` in its other live uses too: references, diagnostics and the kernel Workbench.

**Saved recipes.** These are two separate questions:

| Question | Answer |
|---|---|
| Stored bytes | Unchanged. `SavedQueryInputs` (`airk-core/src/workbench_records/recipe.rs:72-95`) keeps its fields, format and digest. T06 to T11 neither migrate nor rewrite a recipe |
| Running one | T07 translates language and evidence kind for that run (`unknown` becomes `misc`). A recipe that holds `exclude_path_prefix` is refused with `recipe_filter_unsupported`, because a whole-component exclusion means something else |

### Order

Apply selection, filters, deduplication, ranking and order, then take the page. `Category` uses the declared order of `ResultCategory`. `Path` compares root, then path by component, then location. All ties continue by relevance, index ID, root ID, path, original locator and evidence ID. A row with no locator sorts before one with a locator in the same file. Map diversity is applied once to the whole bounded sequence, before pages are cut.

### Continuation

The token is `p_` and 74 lower-case hex characters, 37 bytes:

| Bytes | Content |
|---|---|
| 0 | Version, `01` |
| 1 to 16 | First 16 bytes of the request digest |
| 17 to 32 | First 16 bytes of the state digest |
| 33 to 36 | Position: how many results the earlier pages held, as a big-endian `u32` |

**Request digest**, domain `airk/read-request/1`, four fields in this order:

1. JSON of `base`, as supplied.
2. JSON of `locations`, as supplied.
3. JSON of `operation`, tag and complete input. The input never contains a continuation. It includes the page limit and detail, so every value that shapes the sequence is bound.
4. JSON of `limits`, after the service filled in both values.

**State digest**, domain `airk/read-state/1`, three fields in this order:

1. The 32 raw bytes of the scope digest.
2. JSON of the publications, as in `ReadContext`.
3. JSON of the sorted version names of the evidence, ranking and rules the operation used, such as `airk.rank-fusion.rrf-equal/1`.

`read_attempt`, `refresh`, `context`, `usage_client` and the token itself are not inputs. A refresh affects only the first page, and reaches the sequence through the publication it produced.

**Worked example.** A script that shares no code with AIRK computed it. One folder, read by its owner, narrowed to `src` without `src/generated`, with 32 results already delivered. `idx_1…`, `src_3…` and the revision are the identities in the S0 fixtures:

| Input | Bytes |
|---|---|
| `EffectiveScope` | `{"audience":"owner","base":{"kind":"folder","index_id":"idx_1…"},"availability_revision":null,"members":[{"index_id":"idx_1…","source_revision":3,"policy_epoch":0,"policy_digest":null,"include":[{"at":{"index_id":"idx_1…","source_root_id":"src_3…","path":"src"},"repository":null}],"exclude":[{"index_id":"idx_1…","source_root_id":"src_3…","path":"src/generated"}]}]}` |
| Scope digest | `c531304a3bc55591d462b1de2c22de44b5ef0f1d7b585ef0479fc83b3e89590f` |
| Publications | `[{"index_id":"idx_1…","revision":"airk-r1:4…:7:5…"}]` |
| Versions | `["airk.location-tree/1"]` |
| State digest | `5d4ebf693c9ea4201c23d6d92a8430593af89eadcf4dcd4bc4fd8c6cba7ffd63` |
| Base | `{"kind":"named","name":"folder:Exporter"}` |
| Locations | `{"include":[{"mode":"subtree","at":{"path":"src"}}],"exclude":[{"path":"src/generated"}]}` |
| Operation | `{"op":"locations","input":{"parent":null,"depth":1,"repositories_only":false,"limit":32}}` |
| Limits | `{"time_ms":120000,"max_bytes":262144}` |
| Request digest | `19230b6ebd4009689bde98aa46e2c7bcecafb47e1d2609c30b26ceed0d96edfe` |
| Token | `p_0119230b6ebd4009689bde98aa46e2c7bc5d4ebf693c9ea4201c23d6d92a84305900000020` |

The tree uses the same four request fields, so its request also has `limits`. The operation line only shows the encoding. T06c fixes the tree's real input and version name, and checks in vectors for both codecs.

**Second-page vector.** The same script parsed the outer JSON of a resumed request and recomputed the digest from its four fields. The state is unchanged, and the second page delivered 32 more results:

| Step | Value |
|---|---|
| Outer request, page 1 | `{"base":…,"locations":…,"operation":…,"limits":…}` with the four values above and no continuation |
| Its request digest | `19230b6ebd4009689bde98aa46e2c7bcecafb47e1d2609c30b26ceed0d96edfe` |
| Outer request, page 2 | The same four values, and `"continuation":"p_0119230b6ebd4009689bde98aa46e2c7bc5d4ebf693c9ea4201c23d6d92a84305900000020"` beside them |
| Its request digest | `19230b6ebd4009689bde98aa46e2c7bcecafb47e1d2609c30b26ceed0d96edfe`, the same |
| Token that page 2 returns | `p_0119230b6ebd4009689bde98aa46e2c7bc5d4ebf693c9ea4201c23d6d92a84305900000040` |
| Wrong digest, with the page 1 token as a last key `continuation` inside the operation input | `40fc3da272b795c863d154e2dedade8d833ff4e94e7b140ad44df002646889e4`. An encoder that produces this is at fault |

**Using a token**

- Check in this order: access, version, request digest, state digest, position. The position must be above zero and within the sequence and the depth limit. Recheck access at delivery.
- The position grants nothing. A changed position can only reach results that the same request may already read.
- The operation is part of the request digest, so a search token cannot be used for a tree, a profile or a document excerpt. Document excerpts keep T10's `airk-doc2` token.
- A new connection, an unrelated catalog edit or a service restart does not expire a page, because the scope digest excludes them.

| Situation | Answer |
|---|---|
| Damaged, unknown version or position out of range | `continuation_invalid` |
| The request changed | `continuation_mismatch` |
| A publication, group or policy changed | `stale_continuation`, with a hint to start again |
| Access is gone | The ordinary scope refusal |
| End of results | No token and an `exact` total |
| More results than the depth limit of 512 | `depth_limit`, an `at_least` total and no token past the limit |
| Time, size or an unavailable member prevented a stable order | Partial coverage, a total that is not `exact`, and no token |

The depth of 512 is provisional. T07 measures it and reports it as a service limit. All members must finish the work needed for a stable prefix before a token is issued.

### One citation for every slice

`EvidenceCitation` holds the file's `Location`, revision, source hash, original locator and, for a worksheet row, exact cells. T07 search results, T09a claims and T11 relationships all use it. T10's document read accepts its locators.

S0 decodes every original locator through one strict decoder, `evidence_report::StrictLocator`, for both `EvidenceCitation` and `Subject`. It accepts the existing tags and exact fields, including the spans of a mapped region, and refuses an unknown field at any level. Other document callers keep their decoder, which ignores unknown fields.

One Core function, `evidence_report::original_locator`, then checks the values:

| Locator | Rule |
|---|---|
| Lines | Counted from one, and start does not exceed end |
| Block, slide, table row | Every ordinal counts from one |
| Worksheet row | A sheet name of 1 to 256 bytes, and a row from 1 to 1,048,576 |
| Mapped region | The existing `RegionLocation::validate_shape` |
| Cells | Only with a worksheet row. `CellRange::parse` must accept them, which checks column, row and order. They lie entirely in the cited row. Canonical spelling only: upper case, and one cell is not written as a range |

A range over several rows is one document read with a sheet and a range, not one citation. The function checks form. Whether the span exists is checked where it is produced (T07, T09a, T11) and again when a reference is opened (T11). T10 owns `agent_assist/document.rs`, so S0 only calls the parser.

**References.** T11 owns issuing `ref_…`, `read --ref` and `verify`. A reference identifies one `EvidenceCitation` and grants nothing. Check access before looking it up and again before delivery. Report matched, moved, changed, missing or unchecked. A stale reference keeps its original locator for a caller who may see it. T07 needs no reference field: T11 adds it in its own landing, within the same unreleased version.

## 6. Shared MCP availability

**Owner: T06c**, in `airk-core/src/agent_availability.rs` and the registry. This is separate from `SourcePolicy`, which keeps files out of the index.

| Subject | Contract |
|---|---|
| Default | No row means off. Adding a folder writes no row |
| Stored | On or off, the reviewed root witnesses, and excluded directories as stable positions with rule IDs. One revision covers each folder's record and is its edit fence |
| Service-wide fence | `availability_revision`, persistent, observed in the same snapshot as the policy projection. It changes whenever an availability rule or a registered root relationship can change the effective policy, including an omitted off or unreviewed overlapping registration. T06c and T07 read the same native snapshot value. Recheck it and the proof of containment before delivery |
| Change | `set_agent_availability` replaces the whole record under the reviewed preview and apply protocol. It needs the authority fence (`airk-core/src/catalog_management.rs:245-255`). Turning off keeps the exclusions |
| Preview | Effective visibility, affected client defaults and subfolders, uncertain roots or boundaries, and conflicting or unknown edits |
| Review | A replaced root, or an exclusion whose directory is gone, withholds the folder from agents until it is reviewed |
| Overlap | Denial follows the physical directory. An exclusion, an off folder or an unreviewed folder is also withheld through any enabled ancestor, second registration or alias. If containment cannot be proved, refuse the read |

**In .202:** store, preview, list and change the policy. T07 applies it for the agent audience before any lookup, total or ranking, and puts the service-wide fence in the scope digest. Tests use an internal agent-audience entry. Loopback keeps refusing everything except Help (`airk-service/src/service_runtime/open_reads.rs:53-59`). **In T15:** open the routes, register the public tools and enable `mcp call` evidence. Until then `mcp call` exits 5 for evidence.

## 7. The CLI contract

**Owner: T08**, in `airkctl/src/contract/reply.rs` and `batch.rs`. The CLI keeps depending only on Core, IPC and process crates, and formats what the native reply says.

**`airk.cli/1`** has `schema`, `ok`, `command`, and `data` or `error`. A batch line adds `id`. A failure may carry both `error` and the authorized partial `data`.

- `data` is the complete native reply, serialized once. The fields of `status` and of `output` sit at its top level, with `continuation` beside them, which gives the design's `scope`, `coverage` and `index_freshness`. No output may reuse a `ReadStatus` field name. The read context is transport data and is not printed.
- `error` has `code`, `retryable` and `message`, plus `hint`, `retry_after_ms`, `job_id` and `request_id` when they apply. There is no `class`: the exit code and the stable error code are enough.
- Exit classes 0 to 8 stay as they are (`airkctl/src/contract/mod.rs:108-174`).
- With `--json`, stdout holds exactly one document. `--json` with `--markdown` exits 2.

**Refresh.** Only `search` and `map` accept `--refresh`. Refuse it with a continuation, in a batch or MCP, or with any location narrowing, partial group or exclusion. Validate the whole request and the authority for every folder before submitting any job. Read the folder tree once before submitting the first job, and keep it as the earlier snapshot; the default of the working directory uses the tree that resolved it. Pass the finished jobs to the read. The service checks their records and looks up T06a's receipt for each of them. The check dates the read for 60 seconds after the last job ended. A failed job exits 1 with its ID and reports the earlier snapshot separately: its folders, publications and coverage from before the first job. It comes from the folder tree and states no freshness. It is left out when the tree could not be read.

**Strict.** Each operation states what it needs. Search, map and overview need complete coverage, current freshness and verified citations. An exact `read` or `verify` needs its own source to match. A further page is not a failure. An unmet check exits 1 with `strict_unmet` and keeps the permitted data.

**Selection for Markdown.** `--select 1,4` uses one-based positions on the current page. Refuse an invalid position. The output states the scope, revisions, gaps and that it is a subset.

**Batch**

| Rule | Value |
|---|---|
| Input | Up to 64 requests, 64 KiB per line and 1 MiB in total |
| Output | 8 MiB, with room reserved for one closing line per unfinished ID |
| Time | One deadline for the whole batch, 120 seconds by default, which `--timeout` can only reduce |
| Before any read | Check every line: JSON, unique ID of 1 to 64 bytes, one of the five commands, and typed arguments with no unknown field. Any failure exits 2 |
| Scope | Given once on the command line. A line cannot set scope, locations, refresh or a nested batch. `read` may name its document path |
| Snapshot | Stateless. The first reply, or the first error after resolution, returns a `ReadContext` only while the caller may still see it at delivery. On loss of access, the native reply is only `scoped_read_unavailable`, with no context or evidence. The CLI stops on that refusal and does not repin. While the batch continues, the CLI sends the original context with every later line and the service checks it before the read and at delivery. T07 owns the native part, T08 this one. |
| Stop | On `read_context_changed`, lost access or a limit, write `batch_stopped` with that reason for each unfinished ID. The batch does not repin. Lines already written stay valid for the context they used |
| Exit | 0 only when every line succeeded, otherwise 1 |

These bounds are service limits that Help reports. T08 can lower them after measurement.

**Retired commands.** A removed name exits 2 before any service contact, with `command_removed` and the current command as a hint. It runs nothing.

| Live caller of a retired form | Disposition |
|---|---|
| VS Code: `packages/vscode/src/airkctl/{index,session,tools,version}.ts`, and, below the same `src` folder, `airkctl/agents/managementHost`, `airkctl/features/windowScope`, `management/native`, `agentFacts` and `workbench/export` | T08 moves each surviving call to `airk.cli/1` in the same landing |
| `scripts/check-service-clients.py`, `check-container.py`, `check-storage-lifecycle.py`, `check-current-macos-install.py`, `build-local-vsix.py`, `github-release.py` and the integrated suite | T08, in the same landing |
| `installers/windows/airk-service.iss:1495`, `agents hooks remove-all` | Keep as a private installer interface. Document it in `airkctl/src/contract/CONTRACT.md` |
| The private session protocol, setup and recovery commands | Already separate. Unchanged |
| Study scripts under `scripts/arbiter-answer-eval` and `scripts/bearing-study` | T08 records whether each still runs. Remove or convert with evidence |

T08 declares every option of the five reads, including the document selectors from Decision 182, in one landing. Until T09b and T11 add their backends, `overview`, `map` and `verify` exit 5. That state never ships, because the phase lands as a whole.

**Management.** Each new verb maps to an existing reviewed operation or to one in sections 3 and 6. T08 owns that mapping table, Help and completion.

## 8. Profiles and relationships

**S0:** `airk-core/src/project_profile.rs` holds `Subject`, `Statement`, `Relation`, `ClaimBasis`, `RuleRef`, `ClaimGap`, `Claim`, `ProfileFocus` and `RelationshipFocus`. T09a, T09b, T11 and the T08 parser use them.

- Every basis except `unknown` cites a source. `unknown` gives a gap.
- A target outside the selection is `outside_selection`, with no name.
- Basis says how well a claim is supported. It is separate from extraction (`EvidenceBasis`, `airk-core/src/code.rs:9-13`), freshness and verification.
- Declared and resolved versions are different properties. A conditional edge keeps its written condition.

**T09a** owns `ProfileRequest` and `ProfileReply` (`airk.profile/1`) in the same file, the rules and the kernel profile.

- The request has at most one of component or active path, a focus, brief or detail, and a limit. An ambiguous component returns authorized candidates with their original locators.
- The reply has `ReadStatus`, claims, per-section omissions as `ResultTotal`, and the next focused read. Its continuation is the one of the outer request and reply. Verification results stay outside the claims, so equal inputs give equal claims.
- Publish a support table for each rule: accepted input, bounded work, direction, conditions and when it abstains. A new rule version invalidates derived claims and pages.
- Build on demand. Add no stored profile and no deployment inference.

**Briefing.** At most 4,096 bytes of compact `data`, including citations and gaps and excluding the envelope. Reserve scope, revisions, coverage, freshness, omissions, continuation and the next read first. Then add up to five components with one citation each, then checks, requirements and guidance, then remaining gaps. If the reserved part does not fit, page the members and give a total or a lower bound. If one member does not fit, refuse with `brief_scope_too_large`. Never drop a member silently.

**T09b** owns the CLI overview, the active path and the briefing text. It drops no field of the native reply.

**T11** owns `airk-core/src/change_map.rs`: a request with a target or a written change and an optional `RelationshipFocus`, and `airk.agent.related/2` results. Each result has a role (edit site, requirement, test, possible consumer or compatibility), its `ClaimBasis`, supporting citations at both ends and explicit missing evidence. A source check means that an assertion was read. No test ran.

## Ownership

Each file has one writer per landing. A later landing may edit a file only after the earlier owner has landed. T06b and T06c share no file.

| Slice | Owns |
|---|---|
| **S0** | `airk-core/src/{location_selection,repository_boundaries,result_page,evidence_report,project_profile}.rs`, five module lines in `airk-core/src/lib.rs`, `airk-core/tests/read_contract_vectors.rs` and `tests/fixtures/read_contract/`. Afterwards T07 owns the first, third and fourth module, T06b the second and T09a the fifth |
| **T06a** | Paths in its own brief, which include the watcher, worker and supervisor. Lands first on `airk-kernel/src/current/{indexing,progress,update,runtime}.rs` and `airk-store/src/current/resources.rs` |
| **T06s** | `airk-installer/src/runtime_install/state_contract.rs`, `airk-service/src/setup_role/`, `airk-cli/src/role_admission.rs`, their tests, contracts and `fixtures/split/i4` cases. Lands before T06c and T07 |
| **T06b** | Discovery in `airk-ingest/src/{repository_discovery,lib,policy_ignore}.rs`; the roster's publication in `airk-kernel/src/current/indexing.rs` and its resource registration in `airk-store/src/current/resources.rs`, through the seams that T06a's receipt names; the report of files that indexing omits by format |
| **T06c** | `airk-core/src/{group_rules,agent_availability,location_tree,read_scope,read_continuation,index_catalog,catalog_management,source_observations,native_reads}.rs` (T07 takes over `read_scope.rs` and `read_continuation.rs`); the tree's native method in `airk-core/src/service.rs`, its dispatch and its delivery guard, before T07; `airk-store/src/service_catalog_schema.sql`, `service/registry.rs`, `registry/{catalog,runtime_contract,data_relocation,project_removal}.rs` and `registry/catalog/`; `airk-catalog-control/src/{catalog_admission,catalog_coordinator}.rs`; the Admin and VS Code catalog clients; I3 outputs for its operations; removal of the retired `ModelSetup` and `Vectors` job kinds, with the files that it forces |
| **T06d** | Changed-file checks in `airk-ingest`, `airk-store`, `airk-kernel` and `airk-process`, before T07. Outside those crates, one call and its test in `airk-supervisor/src/project_worker.rs` and `project_worker/recovery_tests.rs`. In the registry, `registry/recovery.rs` and one statement in `registry/jobs.rs` |
| **T07** | `airk-core/src/{scoped_reads,combined_reads,agent_scope,search_filters,references,service,read_attempt}.rs` and a new `evidence_read.rs` for the envelope, `agent_assist/tools.rs`; `airk-kernel/src/{location_resolution,scoped_reads,diagnostics,workbench,references}.rs`, `current/search.rs`, `agent_assist/find.rs`, `combined_reads/`; `airk-store/src/current/{read_scope,lexical,recent,query_projection}.rs` and `lexical/`; `airk-catalog-control/src/catalog_authority.rs`; `airk-service/src/service_runtime.rs`, `service_management.rs` and `service_runtime/{open_reads,tools_call,scope_grant,read_delivery,source_delivery,policy_writer}.rs`; `airk-ipc/src/control.rs`; the evidence calls in `airk-https/src/admin_plane/` and `airk-supervisor/src/project_worker/admin.rs`; `airk-frontend/src/combined_frontend/`; `airk-mcp/src/{lib,combined,search_repair}.rs`; I3 and Workbench outputs after T06c |
| **T08** | `airkctl/src/contract/`, the public `airkctl/src/cli/` and `evidence.rs` with its port script and test; I2 outputs, `docs/cli-reference.md`, `fixtures/cli-golden/`, `airk-mcp/src/help/` and the Help manifest after T10; the callers in section 7 |
| **T09a** | `airk-kernel/src/project_profile/`, missing signals in `airk-ingest/src/{build_facts,project_build,project_schemas}.rs`, and the retirement of the session map |
| **T09b** | `airkctl/src/cli/reads/overview.rs` |
| **T11** | `airk-core/src/{change_map,evidence_reference}.rs`, `airk-kernel/src/agent_assist/related.rs` and its Core types, `airkctl/src/cli/reads/{map,verify}.rs` and batch output for them |

**Callers each landing must convert**

| Landing | Change | Callers found at this base |
|---|---|---|
| T06c | `Membership` scope and the replaced catalog operations. A transitional `plain_atoms()` refuses a whole group that has a repository or exclude rule, never just its member | Core `combined_reads.rs`, `combined_reads/recommendations.rs`; `airk-catalog-control/src/catalog_authority.rs`; frontend `combined_frontend/snapshot.rs`; service `scope_grant.rs`, `workbench_reads.rs`, `recording.rs`, `recording/{cases,evidence}.rs`, `record_transfer/{disposition,project,recipe}.rs`; `airk-store/src/service/workbench_records/transfer/export/scoped.rs`; `airkctl/src/cli/library.rs`, `cli/workbench/chat/live/scope.rs`; `airk-host/src/catalog_test_fixture.rs`; the HTTP, MCP and integration fixtures; scripts that submit `set_membership` |
| T07 | Search filters, `find/2`, `Page`, `EvidenceRead`, the two digest versions and protocol 3. Also removes `plain_atoms()` | The `SearchFilters` users in Core `references.rs`, kernel `current/runtime.rs`, `diagnostics.rs`, `scoped_reads.rs`, `workbench.rs`, and `airkctl/src/evidence.rs`; the `Page` variant in Core `lib.rs:309`, its matches in Core `changes.rs` and `discovery/minimal.rs`, ingest `chunking.rs`, `semantic_projection.rs` and `continuity/documents.rs`, and kernel `agent_assist/document.rs`, and the literal in `airk-kernel/tests/integration/publication_migration.rs:37`; S0's `original_locator`; find readers in kernel `combined_reads/agent.rs`, service `recording/evidence.rs`, `airkctl/src/hook/indexed_result.rs`, `packages/vscode/src/agentFacts.ts`, `scripts/{check-container,check-service-clients}.py` and the integrated suite; exhaustive matches on `ControlMethod` in IPC, HTTPS, service and `airkctl` |
| T09a, second landing | Session map removal, after T08 | Core `tool_names.rs`, `usage.rs` and `workbench_packet/`; kernel `scoped_reads.rs` and `combined_reads.rs:456`, `:564`, with `airk-kernel/tests/session_map.rs`; frontend `combined_frontend/execution.rs`; `airk-mcp/src/{lib,combined,local,tool_catalog,unified}.rs`; `airkctl/src/workbench.rs` and `cli/workbench/chat/{live,live/views,live/terminal,live/index_setup}.rs`; `packages/vscode/src/{agentFacts,explorerEvidenceCore,management/impact/impact}.ts`; `fixtures/split/catalog/public_tool_names.json` and the service-client scripts |
| T11 | `related/2` | Kernel `combined_reads/agent.rs`, service `recording/evidence.rs`, `airkctl/src/hook/indexed_result.rs`, `packages/vscode/src/agentFacts.ts`, `scripts/check-service-clients.py` and their tests |

These lists are a starting point. Each writer repeats the search at its own base, because the all-target gate only finds Rust callers. T07 repeats the `Page` search after T10 has landed.

**Adding an operation after T07.** T09a and then T11 each edit the same shared files, one after the other: the operation and reply enums in `airk-core/src/evidence_read.rs`, its budgets, the native dispatch, the wire examples and the generated outputs those types reach. `EvidenceRead` is one `ControlMethod` variant, so a new operation adds no arm to the exhaustive `ControlMethod` matches in `service.rs`, IPC, HTTPS or `airkctl`. Each shape change regenerates its outputs in the same landing.

### Order

| Step | Lands | Needs | Can be written earlier |
|---|---|---|---|
| 1 | S0 and T10 | Nothing. Whichever lands second rebases `airk-core/src/lib.rs` | |
| 2 | T06a and T06s, in either order | Already running. Their briefs name no common file | |
| 3 | T06b | S0, T06a | Discovery |
| 4 | T06c | S0, T06a, T06s, T06b. The tree reads T06b's roster | All except that read, which stays behind one small function |
| 5 | T07 | S0, T06a, T06s, T06b, T06c, T10 | Resolver, filters, order and ranking |
| 6 | T08, and T09a's native profile | T07. T08 also needs T10's Help | Parser, envelope, batch and profile rules |
| 7 | T09a's session map removal | T08 | |
| 8 | T09b | T08 and T09a's native profile | Text layout |
| 9 | T11 | T08, T09a and T10 | Relationship rules |

No installer is built until step 9 has landed.

T06a, T06s and T06c are already being written. T06b follows, then T07 with T08's parser, then T08 with T09a, then T09b with T11. Generated files change hands in landing order: I3 from T06c to T07, and I2 and Help from T10 to T08. Regenerate them, and never merge them by hand.

## Wire, digest and persisted changes

Every row follows from the approved design, Decisions 176 to 183 or the rulings on both reviews. T10's own changes are already in Decision 182.

- **Exact** rows are fully defined in this document or in S0. Record them now.
- **Pending** rows name a change that is approved but not yet defined. Do not record one as a settled format. Its owner writes the keys, fields, identity, the transaction that writes it, how it starts or refuses, and its effect on older bytes. "Freezes with" is the receipt that does so, before the slice lands.

| # | Change | Kind | Owner | State |
|---|---|---|---|---|
| 1 | Shared vocabulary in the five S0 modules. Nothing sends it yet | Wire types | S0 | Exact: S0 and its fixtures |
| 2 | `EvidenceBase`, `ResolvedBase`, `EffectiveArm`, `EffectiveScope` and the digest `airk/read-scope/1` | Digest | T06c, then T07 | Exact: sections 2 and 5; landed with T06c, definition in "T06c definitions", row 2 |
| 3 | Token `p_` version 1, with `airk/read-request/1` and `airk/read-state/1` | Wire, digest | T06c, then T07 | Exact: section 5; landed with T06c, definition in "T06c definitions", row 3, as T07 changed it |
| 4 | `EvidenceRead`, its replies, errors, budgets and `ReadContext`, and protocol version 3 | Wire | T07 | Exact: section 5. Landed with T07. The input and output of each operation are in the row of its slice. T08: `EvidenceReadRequest.refresh` is a list, empty by default and then omitted, of `{"index_id","job_id","attempt","publication"}`: one entry for each whole folder of the base, in ascending `index_id` order. It is refused with `invalid_arguments` together with `read`, `continuation`, `context`, a narrowed base, a wrong order or a missing folder, and when an entry is not a succeeded index job of that folder with that attempt and publication. |
| 5 | Saved recipes: stored bytes unchanged. `exclude_path_prefix` is refused when a recipe runs | Persisted, none. Wire, refusal | T07 | Exact: section 5; landed with T07 |
| 6 | `airk.index.status/3`. `freshness` (`FolderFreshness`) describes one folder and is also sent with evidence replies, for the publication whose evidence they return: `index_id`, `describes` (`folder` or `selection`), `state` (`unknown`, `changes_detected`, `refreshing`, `current`), `reason`, `checked_unix_ms`, `last_reconciled_unix_ms`, `changes`, `job`, `failure`. Absent members are omitted. A `selection` is `current` with its date or `unknown` with `evidence_unavailable`, nothing else. Every `current` is derived after the request, or an identical one that it joined, arrived; a finished reply that is served again never repeats it. If the reply's own source check finds a changed or missing file, that folder is not `current` in it. Rules: `docs/architecture/service/service-freshness.md` | Wire | T06a | Exact: landed with T06a r3; T07 adds the rule for a replaced publication, see "T07 definitions", row 6 |
| 7 | Full-scan witness `Reconciliation`, version 1: meta key `reconciliation` in `index.sqlite3`, canonical JSON, at most 1,024 bytes, written in the transaction of the final batch, or beside the unchanged publication. Members: `version`, `publication`, `sources`, `roots`, `watch` (`mode`, `configuration_epoch`, `mark`), `refresh` (`job_id`, `attempt`), `started_unix_ms`, `completed_unix_ms`. `roots` digests each root's native identity, the same before and after the scan. An explicit refresh fails without it; an automatic scan may lack it and then never supports `current`. Registry schema 13 is unchanged | Persisted, index | T06a | Exact: landed with T06a r3 |
| 8 | Refresh receipt `RefreshReceipt {"proof": <row 7>}`, read by exact job, attempt and publication with `Kernel::refresh_receipt`. `Kernel::freshness_after_refresh` answers a read that names that refresh and that the service admits within 60 seconds after the last of the named jobs ended, by the end times of the registry; for an unwatched or polled folder this may be `current` with that reason. A later read, or an end in the future, is not refused and gets the ordinary freshness. Nothing records a use. No status read may use it. The proof never leaves the service. On the wire a caller names the finished jobs (row 4), and the worker looks up the receipt. Without a matching receipt for the selected publication, freshness is derived as for any other read. A read that names a finished job starts when the worker has the service's sample from after that job. It waits for at most 3 seconds and half of its time, before admission, and holds nothing. | Native, then wire with T08 | T06a, T08 | Exact: landed with T06a r3, wire form landed with T08 |
| 9 | `airk-state/3`. Storage below `trim/<install-id>/state-3/<role>/<leaf>` for data, state, cache and logs; the program folder and install ID are kept. A newer package replaces any verified managed record whose state identity differs; an equal identity keeps its recorded folders. The drain uses the recorded `i1_protocol`, 1 up to the build's own, and sends only `Health` and `Shutdown`. The sign-in entry is named `airk-service-<install-id>`. The startup choice is recorded during Prepare in `<new state>/login/login-carry.json`, schema `airk-login-carry/1`. Its outcome is saved in the setup receipt, phase `login_registered`, as `carried_over` or `not_registered`; the record is then cleared. A file in its place that is not this installation's valid record is never cleared; it is reported with its path. Fields and rules: `crates/airk-service/src/setup_role/CONTRACT.md` | Persisted, setup | T06s | Exact: landed with T06s r3 |
| 10 | Repository roster per source root, published with a full scan. One index resource per root, `repository-boundaries/<source root ID>`, holding canonical JSON of S0's `SourceBoundaries`. A missing resource means the root was never examined, and `{"repositories":[]}` that nothing was found. Both lists ascend by path, and no path repeats or is in both. Bounds per root: 4,096 repositories, 256 gaps and 1,048,576 bytes of paths over both lists. A body that breaks a rule or is not canonical is an error when stored and when read. Only a publication that records a complete reconciliation in the same transaction writes or deletes it. A root the scan did not examine, or whose ID neither the catalog nor the policy gives at its exact path, loses it in that publication. While the publication's roots or source policy differ from those of its reconciliation record, or the record cannot be read, every root reads as never examined | Persisted, index | T06b | Exact: landed with T06b part 1; writer landed with T06b part 2 |
| 11 | `RootWitness`, `airk/source-root-witness/1`, derived from T06a's native root identity function and publication-bound scan record. | Digest, persisted | T06c | Exact: landed with T06c, definition in "T06c definitions", row 11 |
| 12 | Registry schema 14, accepted alone. Group rules with a reviewed root and a review reason replace positive scope atoms | Persisted, catalog | T06c | Exact: landed with T06c, definition in "T06c definitions", row 12 |
| 13 | Agent availability: switch, reviewed roots, exclusions, per-folder revision and the service-wide fence. No row means off | Persisted, catalog | T06c | Exact: landed with T06c, definition in "T06c definitions", row 13 |
| 14 | Operations `create_group`, `set_group_rules` and `set_agent_availability`. Removed: `create_project`, `set_membership` and `remove_membership` | Wire | T06c | Exact: landed with T06c, definition in "T06c definitions", row 14 |
| 15 | `LocationTreeRequest`, `LocationTreeReply`, their method for a folder, a group or a workspace | Wire | T06c | Exact: landed with T06c, definition in "T06c definitions", row 15, as T07 changed it |
| 16 | `search` and `read` inputs and outputs, `airk.agent.find/2`, `ResultFilters` in place of `SearchFilters`, and removal of `DocumentLocation::Page` | Wire | T07 | Exact: landed with T07, definition in "T07 definitions", row 16 |
| 17 | `ReadStatus` gains `index_freshness` and `folders` | Wire | T07 | Exact: landed with T07, definition in "T07 definitions", row 17 |
| 18 | `airk/scoped-read-authority/selection/2`, `…/open/2` and `airk/combined-selection/2`. `airk/scoped-cursor/admin-selection/1` removed | Digest, in memory | T07 | Exact: landed with T07, definition in "T07 definitions", row 18 |
| 19 | Ranking statistics from the selected evidence. Order can change, and no shape does | Behavior | T07 | Nothing to freeze. The rules are in "T07 definitions", row 16 |
| 20 | `airk.cli/1`, batch lines with `id`, and the optional error fields in section 7 | Wire | T08 | Landed with T08. Exact: `airkctl/src/contract/CONTRACT.md`, "Public reads and batches" and "Management commands". Owner of the bytes: `contract/reply.rs`, with `contract::reply::tests` as the hand-written cases. |
| 21 | Retired public commands and `--output json`. Private installer, setup, recovery and session interfaces stay | Wire | T08 | Landed with T08. Exact: `RETIRED_COMMANDS` and `RETIRED_OPTIONS` in `airkctl/src/contract/retired.rs`. A removed name or a removed form of a command exits 2 with `command_removed`, before parsing, before Help and before any service contact, also with `--help` or `-h` before, between or after its words. An option that every command had, such as `--root`, exits 2 with `usage` in the same place. The private interfaces are the table "Private interfaces" in `CONTRACT.md`. |
| 22 | `overview` and `airk.profile/1` | Wire | T09a | Exact: landed with T09a, definition in "T09a definitions", row 22 |
| 23 | `airk.agent.map/1` and `airk_session_map` removed | Wire | T09a | Exact: landed with T09a's second landing, definition in "T09a definitions", row 23 |
| 24 | `map` and `airk.agent.related/2` with roles and basis | Wire | T11 | Exact: landed with T11, definition in "T11 definitions", row 24 |
| 25 | `verify` and `ref_…` citation references, and the outline of a file | Wire. Nothing is stored | T11 | Exact: landed with T11, definition in "T11 definitions", row 25 |
| 26 | Report of files that indexing omits by format. One index resource per root, `omitted-files/<source root ID>`, holding canonical JSON of `airk_core::omitted_files::OmittedFiles`: `{"formats":[{"extension":"pdf","files":3,"paths":["policies/travel.pdf"]}]}`. `extension` is lowercase with no dot, and `""` names the unnamed row. `files` is complete; `paths` is a sample relative to the root, left out when empty. Both lists ascend with no repeats. Each sampled path is in its extension's named row if that row exists. The unnamed row holds paths without a usable extension and, when all 64 named rows are occupied, paths whose extensions have no named row. No path occurs in two rows. Bounds per root: 64 extensions and the unnamed row, 64 paths in each, and 262,144 bytes of paths. Missing, empty and invalid bodies are treated as in row 10, and it is written with the roster | Persisted, index | T06b | Exact: landed with T06b part 1 |
| 27 | Job kinds `ModelSetup` and `Vectors` removed | Persisted, catalog. Wire | T06c | Exact: landed with T06c, definition in "T06c definitions", row 27 |
| 28 | Omitted files in index status and the setup draft. `airk.index.status/3` keeps its version and gains the optional `omissions` (`airk_core::index_omissions::IndexOmissions`), also in the diagnostics `Status`: `files` and `formats` are always present, including `0` and `[]`; `withheld_folders` is omitted when empty, `unexamined_roots` when zero and `truncated` when false; a format's `paths` is a sample of at most 3, omitted when empty, and its `files` exceeds the sample length whenever paths were cut. At most 8 formats, most files first, then by extension, and at most 8 withheld folders, spelled as the index spells paths, all within 2,048 bytes. Absent until a complete scan has examined a root, and absent unless the saved roots equal the published roots and a readable reconciliation record names exactly those roots under the current source policy. Only a caller who may read the whole folder receives it. `ControlResponse::CatalogIndexSetupDraft` gains the optional `likely_omitted` (`LikelyOmissions`): `state` `complete`, `partial` or `unavailable`, with `files`, at most 8 `formats` by extension and `truncated`; counts only, never a path; outside `review_digest` and `request_digest`; a folder whose draft path no longer resolves to itself, or whose identity changes during the walk, counts nothing | Wire | T06b | Exact: landed with T06b part 2 |
| 29 | File values for automatic checks (Decision 186). The plain index is SQLite user version 5 after T03c drops the old usage source-measurement resource and legacy usage_sources table, still with the marker `airk-index/2`: `files` gains `stat_changed_ns` and `stat_rules`, the `refusals` table is new, and the meta key `file_checks` holds canonical JSON of `current::file_checks::FileChecks`, version 1, at most 512 bytes. Ordinary indexing refuses versions 3 and 4 and directs the owner to rebuild. Only an explicit rebuild replaces an owned index whose stored scope matches the directory owner. Source files stay in place. The registry stays at schema 14; a check that waits after a service start is a `service_job_recovery` row with the reason `startup_check` and a `Delay` condition. Rows 7 and 26 keep their shapes | Persisted, index and catalog | T06d, T03c | Exact: landed with T06d r3 and updated by T03c. `airk-store/src/index/CONTRACT.md` and `airk-store/src/service/registry/CONTRACT.md` define every field |
| 30 | Registry schema 15, accepted alone. `service_lifecycle_state` gains `keep_running INTEGER NOT NULL DEFAULT 1`, 1 or 0. The control method `KeepRunning` reads it and changes it from the value that the user saw. Where the rows above say schema 14, read 15 | Persisted, catalog. Wire | T16c | Exact: landed with T16c. `airk-store/src/service/registry/CONTRACT.md` and `docs/split/contracts.md` (M25) define it |
| 31 | Owner control method StartupSettings: status, preview one setting, or apply that setting with the review identity. Browser and service owner use the same native compare-and-save. It preserves a saved Stop. The response carries the I3 StartupStatus. Review custody includes the service instance, the old setting, the proposed change, saved Stop, expiry and sign-in identity when applicable. | I1 wire, owner pipe | T16d, airk-core and airk-service | VS Code Management has no signed-in browser session |
| 32 | JSON-only --setup views on mcp status/config/connect/disconnect use personal files. Status returns the I3 AgentSetupStatus. Config returns ClientConfig. Connect and disconnect require preview or apply and return the sanitized ClientReview or ClientResult. The owner repeats the review identity and the CLI rechecks the entire file. | CLI | T16d, airkctl with airk-ipc | VS Code Management has no signed-in browser session |
| 33 | JSON-only --setup on service settings reads StartupStatus, or accepts --preview or --apply for exactly one of login and keep-running. It forwards the StartupSettings owner request and preserves the native remedy text. | CLI | T16d, airkctl with airk-service | VS Code Management has no signed-in browser session |
| 34 | Protected same-user control method `IndexStatus { project, read_attempt }` serves one registered folder as its owner. It keeps the original read deadline, the full `airk.index.status/3` document, readiness, retry and refusal semantics shared with Admin. The method carries no tool name or arguments and is refused on the console relay. | Wire, local IPC only | T15 part B | `airk-core::service::ControlMethod::IndexStatus`, served by the service runtime and its private worker status implementation. Retires the last production `ToolsCall` caller under Decision 180. |

Rows 7, 10 and 29 need an index rebuild, which Decision 176 already requires. Row 23 removes a tool that T15 replaces with `project_overview`.

## T06c definitions (rows 2, 3, 11 to 15 and 27)

Copied verbatim from T06c's r3 receipt, which froze these rows when T06c landed. Rows 2 and 3 pass to T07 afterwards.

### Row 2: `EvidenceBase`, `ResolvedBase`, `EffectiveArm`, `EffectiveScope` and `airk/read-scope/1`

Code: `airk-core/src/read_scope.rs`. T06c lands it; T07 owns it afterwards.

- **`EvidenceBase`** (what a caller sends), tagged by `kind`, unknown fields refused: `{"kind":"named","name"}`, where `name` is a folder or group ID, a name, `folder:<name>` or `group:<name>` and the bare name passes the label rules; or `{"kind":"workspace","path"}`, an absolute path (a drive path, `/…` or `\\…`) of at most 32,768 bytes without NUL. A workspace resolves to its stored default, else to the only folder that covers it.
- **`ResolvedBase`** (what the service derives; never accepted from a caller), tagged by `kind`: `{"kind":"folder","index_id"}`, `{"kind":"group","group_id","revision"}` or `{"kind":"selection","folders":[IDs],"groups":[{"group_id","revision"}]}`.
- **`EffectiveArm`** `{"at": Location, "repository": Location|null}`: the files below `at` and, when `repository` is present, only those whose nearest detected repository is exactly that directory. A subtree arm at P is `{at: P, repository: null}`; a repository arm at R is `{at: R, repository: R}`. The intersection of two arms is the deeper `at` with the repository either names; it is empty when the arms differ in folder or root, neither `at` contains the other, or they name two different repositories. Stops follow from `repository` and the publication read, not from the arm.
- **`EffectiveMember`** `{"index_id","source_revision","policy_epoch","policy_digest"|null,"include":[EffectiveArm],"exclude":[Location]}`. `exclude` holds the requested exclusions only; the group revision and the availability fence bind saved and shared exclusions.
- **`EffectiveScope`** `{"audience":"owner"|"agent","base":ResolvedBase,"availability_revision":u64|null,"members":[EffectiveMember]}`.
- **Digest:** `airk/read-scope/1`, framed (`AIRK-DIGEST-1\0`, a u64 big-endian length before the domain and before the field), one field: the compact `serde_json` of the canonical `EffectiveScope`, keys in the declared order above, `null` for an absent value and `[]` for an empty list. `digest` refuses a scope that is not already canonical.
- **Canonical form and base invariants (S3).** `canonical` sorts and checks, and refuses otherwise:
  - `availability_revision` is present exactly when `audience` is `agent`.
  - In a `selection` base, `folders` and `groups` are sorted without repeats, and no group ID appears twice even with two revisions.
  - `members` are sorted by `index_id`, at least one, each folder once.
  - A `folder` base has exactly one member, and it is that folder.
  - In each member, `include` and `exclude` are sorted without repeats; `include` is not empty; every `at`, `repository` and exclusion names the member's own folder; a `repository` contains its arm's `at`.
- **What it excludes:** the grant nonce, service instance, window, session and catalog revision. A new connection, an unrelated catalog edit or a restart leaves it unchanged. A rename changes nothing in it; the request names the base, so repeating a page under an old name fails as an unknown name.
- **Vectors:** the worked example in `t06-t11-read-contract.md` section 5 (scope digest `c531304a…9590f`) and the multi-member vector are checked in `airk-core/tests/read_scope_vectors.rs` (`the_worked_example_and_its_second_page_match_the_contract`, `several_members_are_digested_in_one_fixed_order`, `a_scope_with_the_wrong_audience_member_or_repeat_has_no_digest`, `arms_intersect_only_inside_one_folder_and_root`, `a_resolved_base_is_not_a_caller_selector`). Their literals are unchanged since r0.

### Row 3: token `p_` version 1, `airk/read-request/1` and `airk/read-state/1`

T07 changed steps 3 and 4 of the order and added the rule for typed locations.

Code: `airk-core/src/read_continuation.rs`. T06c lands it; T07 owns it afterwards.

- **Token:** `p_` and 74 lower-case hexadecimal characters, 37 bytes: byte 0 the version `01`; bytes 1 to 16 the first 16 bytes of the request digest; bytes 17 to 32 the first 16 bytes of the state digest; bytes 33 to 36 the position (how many results the earlier pages held) as a big-endian `u32`, at least 1.
- **Request digest** `airk/read-request/1`, four fields in order: JSON of `base` as supplied; JSON of `locations` as supplied; JSON of the operation, tag and complete input, never containing a continuation; JSON of `limits` `{"time_ms","max_bytes"}` after the service filled in both. The tree's operation is `{"op":"locations","input":{"parent","depth","repositories_only","limit"}}`.
- **State digest** `airk/read-state/1`, three fields in order: the 32 raw bytes of the scope digest; JSON of the publications `[{"index_id","revision"|null}]`, sorted by `index_id` without repeats; JSON of the sorted, distinct version names used. The tree uses `["airk.location-tree/1"]`.
- `read_attempt`, `refresh`, `context`, `usage_client` and the token itself are not inputs.
- **Refusals** (`ContinuationRefused`): `continuation_invalid` (damaged, unknown version, position out of range), `continuation_mismatch` (the request changed), `stale_continuation` (a publication, group or policy changed, "Start again without the page token").
- **Order for a resumed request.** Access first: lost access is the ordinary scope refusal and nothing else. Then version, request digest, state digest, position. In the tree:
  1. The request digest is computed before anything about the base is resolved.
  2. If the base, its alias, a requested location or the parent cannot be resolved, or the folder has no current publication, a request that carries a token answers with the token's own refusal (`read_continuation::unresolved`): `continuation_invalid` for a damaged token or unknown version, then `continuation_mismatch` for another request, otherwise `stale_continuation`. Without a token these cases keep their own refusals (`scope_name_unknown`, `location_not_found`, `selection_empty`, …).
  3. `read_continuation::position` checks the version and the request digest and returns the position the token claims. That position only says where to start work. With every publication known, `read_continuation::resume` checks version, request, state and then position, before any refusal that the current rows decide. A changed publication is therefore `stale_continuation` even when the position is out of range. The position is at least 1 and below the number of rows of a settled read.
  4. If any folder of a resumed read did not finish or could not be read, the page has no rows and no token. Nothing then shows where the earlier page ended, not even in the folders that did finish.
- **The state digest** names the publication of every folder that proved a typed location, also when that folder returns no row.
- **Issuing.** A token is issued only when the read is settled (complete and not cut by the directory bound), at least one row was delivered on this page, and more rows follow. A page that could not fit a row issues none, so a page never repeats its own position. End of results: no token and an `exact` total.
- **Vectors:** the worked example and the second-page vector of `t06-t11-read-contract.md` section 5 (request digest `19230b6e…6edfe`, state digest `5d4ebf69…7ffd63`, tokens ending `…00000020` and `…00000040`, and the wrong digest `40fc3da2…889e4`), checked in `read_scope_vectors.rs` (`the_worked_example_and_its_second_page_match_the_contract`, `a_token_is_checked_by_version_then_request_then_state_then_position`, `a_token_is_judged_before_the_rows_of_the_current_publication`, `a_lost_publication_answers_a_resumed_request_with_its_token`) and `location_tree_base.rs` (`a_removed_alias_makes_a_resumed_request_stale_first`). Literals unchanged since r0.

### Row 11: `RootWitness`

`RootWitness` is the SHA-256 digest `airk/source-root-witness/1` with one field: T06a's `RootIdentity::canonical_bytes`. The frame is `AIRK-DIGEST-1\0`, then an unsigned 64-bit big-endian length before the domain and before the field. The field holds, in this order:

| Part | Form |
| --- | --- |
| canonical path | u64 big-endian byte length, then UTF-8 |
| volume | u64 big-endian |
| file | u128 big-endian |
| creation time | byte `1` and an i64 big-endian in Unix nanoseconds, or byte `0` alone when the system does not support it |

It is stored and sent as 64 lower-case hexadecimal characters. Hand-computed vectors are in `airk-core/tests/group_and_availability_rules.rs`. A root whose identity cannot be read has no witness. Saving then refuses, and a stored rule or record is `root_replaced`.

| Platform | Supplied | Known limit |
| --- | --- | --- |
| Windows, NTFS and ReFS | 128-bit file ID, creation time | A directory recreated under its name within seconds can get the earlier creation time. Its file ID still differs |
| Windows, other file systems | 64-bit file index, creation time | The FAT index can change without a replacement. The owner is asked again |
| macOS, APFS | inode, which is not reused, and creation time | none known. Other macOS file systems are not characterized |
| Linux with a creation time | device, inode, creation time | Device numbers of btrfs, overlay, NFS and device-mapper mounts can change after a restart. The owner is asked again |
| Linux without a creation time | device, inode, time unsupported | **A replacement that gets the same inode cannot be told apart** |

The path in the witness is the canonical path that the operating system returns, compared exactly. A **case-only change** means a change in that path: on a case-insensitive volume, renaming a directory so that only its case differs changes the path and asks the owner again, while another spelling of the same unchanged directory gives the same witness (`root_witness::tests::a_case_only_rename_gives_another_witness`).

### Row 12: registry schema 14, group rules and fresh setup

`service_catalog_schema.sql` is the only registry definition. `user_version` is 14. The check reads the header before any table: in service startup, saved reads, `retained_namespace`, the stopped-service lifecycle, setup (`begin` and its `registry()` opens) and setup's owned recovery.

**Refusal:** `service_registry_schema_unsupported`, `RegistrySchemaUnsupported { found }`, with the text "this library uses registry schema N, and this AIRK reads only schema 14. It was left unchanged. Uninstall AIRK and choose Remove everything, then install it again and add your folders". Setup asks for missing folders back, so deleting them by hand is not a recovery.

**Older bytes:** left unchanged in every mode of opening, including a journal, a WAL, a log and a shared index beside the database. No migration, upgrade journal or backup exists.

| Table | Columns | Key |
| --- | --- | --- |
| `query_projects` | `id`, `name`, `definition_revision`, `scope_revision`, `defaults_revision` | `id` |
| `group_rules` | `project_id`, `id`, `index_id`, `source_id`, `mode` (`subtree`, `repository`, `exclude`), `path` (at most 4,096 bytes), `witness`, `review` | `(project_id, id)`. Cascades with the group. No foreign key to folder or root |
| `service_background` | `project`, `revision`, `source_pending` | `project` |
| `service_installed_locations` | `role` (`program`, `data`, `state`, `cache`, `logs`), `path` | `role` |
| `index_catalog_meta` | as before, with `origin_digest` in place of `backup_digest` | `id` = 1 |

- Trigger `group_rules_folder_capacity` refuses a 33rd folder in a group.
- **Rule ID:** `rule_` and 32 hexadecimal characters, the first 16 bytes of `airk/group-rule/1` over five fields as text: group ID, folder ID, source root ID, path, mode.
- **Review reason** (`review`, null when settled): `location_missing`, `root_replaced`, `boundary_lost`, `boundary_uncertain`, `folder_removed`.

| Now | Subtree or repository | Exclusion |
| --- | --- | --- |
| Directory missing | `location_missing` | kept, no reason |
| Root is another directory or cannot be identified | `root_replaced` | `root_replaced` |
| Boundary gone | `boundary_lost` | not applicable |
| Boundary uncertain, or root never examined | `boundary_uncertain` | not applicable |
| Folder or root removed | `folder_removed` | `folder_removed` |

**Who writes it:**

- The immediate transaction of `catalog_apply` writes the complete rule set and observes every rule again. Only this clears a reason.
- `ServiceRegistry::record_location_reviews` writes reasons after a full scan was published. Its first pass takes no write lock. It skips a folder while a reviewed catalog change is pending.
- The transactions that change a folder's sources or remove it write reasons for that folder.
- **When the roster counts as examined:** the folder's `reconciliation` record (row 7) names the publication being read, and its `roots` equals the digest over exactly the roots registered now. A missing publication, record or `roots`, or any difference, is unproven: an edit refuses the repository and a read refuses the group, both as `boundary_uncertain`, and no reason is stored. A record or roster that does not decode is an error.
- Every stored reason advances `scope_revision` and the catalog revision. A read computes the same reasons and refuses. It writes nothing.

**Fresh setup.** `index_catalog_meta.origin_digest` (Rust `CatalogState.origin_digest`, SQLite column `origin_digest`) holds the fingerprint of the registry rows that setup admitted, the receipt's `data_digest`. `initialize` writes `index_catalog_meta` as `(1, revision 2, activated 0, accepted_new_writes 0, authority_contract 1, policy_contract 0, upgrade_id = operation, schema_digest, origin_digest)` in one IMMEDIATE transaction under the exact owner fence. `index-catalog-genesis.json` is schema **4**: no `backups` field; stages `admitted`, `initialized`, `qualified`, `activating`, `settled`. A receipt of another schema, including schema 3 with `backups`, is refused before it is decoded ("foreign catalog genesis intent"), and first start reports `catalog_genesis_refused` with the reinstall guidance. **Owned recovery** accepts a rollback journal only at stage `admitted` or `activating`, under the exact fence, after the version check; SQLite rolls back, then integrity, namespace and the admitted row fingerprint must match. Any other journal refuses and is left as found.

**Carried over unchanged:** T06a's key form `scan:<project>` in `service_recovery_budget`. The table has no constraint on `scope`.

**Bounds:** 1 to 128 rules, at least one inclusion, at most 24 KiB of drafts, at most 32 folders.

### Row 13: agent availability

| Table | Columns | Key |
| --- | --- | --- |
| `agent_availability` | `index_id`, `enabled`, `revision`, `review` (only while enabled) | `index_id`, restricts deletion of the folder |
| `agent_availability_roots` | `index_id`, `source_id`, `witness` | `(index_id, source_id)`. Present only while enabled. At most 17 per folder |
| `agent_availability_exclusions` | `index_id`, `id`, `source_id`, `path`, `witness` (64 lower-case hex, or null) | `(index_id, id)`. Kept while off. At most 128 per folder |
| `agent_availability_retired` | `index_id`, `source_id`, `path` (1 to 4,096 bytes), `holder` (a folder ID), `baseline` (a publication, or null) | `(index_id, source_id, path, holder)`. Cascades with the record. At most 1,024 rows per folder |
| `agent_availability_fence` | `id` = 1, `revision` | one row |

- No row means off. Retiring a folder deletes its row, so a folder added again starts off.
- `review`: `root_replaced`, `roots_changed` or `exclusion_missing`.
- Exclusion ID: as a rule ID, with the domain `airk/agent-exclusion/1` and the folder ID as first field. The mode field is `exclude`.
- **Exclusions.** `path` is the spelling the system returns for the directory when it was saved; `witness` is its `RootWitness`. An enabled record has a witness for every exclusion. Turning a folder off never fails for a missing exclusion, which is then stored without a witness; turning it on refuses it. Two spellings of one directory refuse. Both refuse as `agent_availability_refused`. A stored exclusion whose current spelling or witness differs withholds the folder as `exclusion_missing`.
- **Earlier spellings.** When the owner saves an exclusion again in the system's new spelling (the old spelling now resolves to it), in a save that turns the folder on, keeps it on, turns it off or keeps it off, the old spelling is kept in `agent_availability_retired`, once for each `holder`: the folder and every folder whose roots overlap its root or cannot be proved apart from it. The projection treats it as an exclusion of the folder for every registration. After a publication of a holder, `record_location_reviews` observes that publication: the first one observed becomes `baseline`; a later, different one with no file below the spelling where that holder would carry it (its primary root spelling and every alias, `@alias/…`) releases the holder. A publication that cannot be read, or a holder that cannot be placed against the folder, keeps it. The row goes when its last holder releases it. Dropping the exclusion in a save that turns the folder on drops its earlier spellings; a save that leaves the folder off keeps every one, because it may keep an exclusion whose directory is missing and cannot tell it from a dropped one.
- **Fence.** It advances in the same transaction, by trigger, on every write to `agent_availability`, `…_roots` and `…_exclusions`, on insert or delete in `…_retired` (a recorded `baseline` changes nothing that is read), on insert, delete or an `enabled` update of `index_sources`, and when `active_registration`, `tombstone` or `source_import_state` of a folder changes. It also moves for a folder that no result names.
- **`AvailabilitySnapshot`** carries the fence and the effective limit from one read snapshot: for each folder its roots and a sorted list of denials `{at, cause, folder}` without repeats, `cause` `excluded`, `folder_withheld` or `containment_unproven`.
- **Matching.** A denial withholds every path of its folder and root whose leading components may name its directories (`AvailabilitySnapshot::permits`); an outer folder's exclusion is projected into an inner root by the same comparison. Two components are possibly one name when they match ignoring ASCII case; when both contain a character outside ASCII; or when one is ASCII and the other becomes it, ignoring ASCII case, through the ASCII texts of its characters in `airk-core/src/agent_availability/ascii_names.rs` (generated by `scripts/dev/availability_names.py` from Unicode 15.1.0: canonical decomposition, full case folding, full and simple case mapping, and the code points HFS+ ignores as empty text). A character outside the table's assigned ranges makes any two names possibly one. So a folder that is off or unreviewed, an exclusion and an earlier spelling are denied in whatever spelling a publication carries, also after a case-only rename above an off child or a replaced child root spelled in another case. **Accepted limit:** on a file system that matches names exactly, excluding `build` also withholds `Build` and `BUILD` from agents, and a name with a character outside ASCII withholds every name with such a character at its position. Owner reads and group rules compare names exactly.
- **Containment.** Every proved overlap, every uncertain pair, and every root that may show one directory at more than one position (a mount below it, or no known place). An uncertain pair withholds the enabled root (`containment_unproven`) when the other folder withholds something, even when an overlap of that pair was proved. Such a root withholds itself as soon as it withholds any branch (an exclusion, an earlier spelling, or a folder inside it that is off or unreviewed), also as the only registration. A pair is uncertain when a root has no known identity; when a missing root cannot be placed through an existing directory above it; when two names differ only in case, or outside ASCII, on a file system not known to match names exactly; and on Linux and macOS when a mount lies below either root or a volume changes between a root and one it holds.
  - Windows and macOS: ancestors by native identity.
  - Linux: the objects (device, inode) from a root up to `/` decide which root holds the other. Two roots are apart only when both mounts show the top of their file system, or when the file system matches names exactly and their positions in it differ. The mount chosen is the top of the stack at the root's place by mount and parent IDs; its device must be the directory's, no other mount in the stack may share it, and no later mount above may hide it, else the root has no known place. Only ext2, ext3, btrfs and tmpfs without `casefold` match names exactly. A mount below a root is found by name, folding case elsewhere.
  - macOS: a mount lies below a root when the root is one of the objects above the mount point; a mount point whose objects cannot be read counts as below.
- Bounds: 128 exclusions, 24 KiB.
- **Older bytes:** none. The tables are new in schema 14.

### Row 14: operations

All three run through the existing reviewed `catalog_preview` and `catalog_apply`. None needs a typed confirmation.

```json
{"operation":"create_group","id":"prj_…","name":"Work","rules":[{"at":{"index_id":"idx_…","source_root_id":"src_…","path":""},"mode":"subtree"}]}
{"operation":"set_group_rules","id":"prj_…","expected_scope_revision":1,"rules":[…]}
{"operation":"set_agent_availability","id":"idx_…","expected_revision":null,"enabled":true,"exclusions":[{"index_id":"idx_…","source_root_id":"src_…","path":"private"}]}
```

- Both updates replace the complete set. `expected_revision` is required; `null` states that the folder has no record.
- A caller never sends an ID, a witness or a reason.
- A preview shows the witnesses, so the owner reviews the same root that Apply checks again. It may have up to 160 KiB.
- A preview of availability carries `availability_impact`: `visible_before`, `visible_after`, `denied` (the folder's denials after the change), `folders` (other folders whose limit changes), `defaults` (saved window choices that start in the folder or one of those), `truncated` (omitted when false), and `effect`. The three lists are cut to 64 rows each and `denied` to 16 KiB; `truncated` says so.
- Each denied subtree in a preview is matched as row 13 says. **Accepted limit:** it also withholds from agents every other spelling that may name its directory: on a file system that matches names exactly, excluding `build` also withholds `Build`, and a name with a character outside ASCII also withholds every other such name at its position. A preview lists the denial once, in its saved spelling.
- **`effect`** is the framed SHA-256 digest `airk/availability-effect/1` over one field, the compact JSON `{"folders":[{"index_id":…,"before":E,"after":E},…],"defaults":[…]}`. `folders` is the folder itself and every folder whose denials differ, in identifier order. `E` is `null` for a folder that the snapshot does not hold, else `{"roots":[source root IDs, sorted],"denials":[{"at":{"index_id","source_root_id","path"},"cause","folder"}, sorted, no repeats]}`: every denial, withheld and unproven roots included. `defaults` is the context IDs, sorted. It is computed before the lists are cut and sent as 64 lower-case hexadecimal characters.
- **Apply**, fenced or not, runs the operation once in its immediate transaction and compares the resulting preview identity (record, witnesses observed, impact with `effect`) with the preview the owner confirmed. A difference refuses with `FencePrepareRejected::StaleReview` ("catalog review stale") and rolls back: rules, fence revision and receipt stay unchanged. Replay and atomic rollback are unchanged. Tests: `a_root_replaced_after_the_preview_makes_the_apply_stale`, `a_change_inside_the_apply_that_the_summary_hides_makes_it_stale`, `groups::tests::a_root_replaced_after_the_preview_makes_the_group_edit_stale`.
- Refusals: `group_rules_refused`, `agent_availability_refused`, and the existing `catalog_revision_changed` and stale review codes. The failing rule is named in lists and previews, not in the code.
- Reads refuse a group with `group_review_required`, or with `selection_unavailable` when it has a repository or exclusion rule and the reader takes only plain subtrees (`plain_atoms`).
- `catalog_page` gets the kind `availability`. Item `membership` is `{project_id, index_id, revision, rules}`, where a rule is `{id, at, mode, reviewed_root, review?}` and `revision` is the group's `scope_revision`. A group item gains `group: {rules, repositories, exclusions, review?}`.
- Removed: `create_project`, `set_membership`, `remove_membership`, and with them empty groups and exact-file atoms.
- `airk library set-create` requires `--index` and sends one `create_group`. The help text and CLI reference say so.

### Row 15: `LocationTree`

As T07 changed it: groups and workspaces of several folders, one page over all of them, and delivery without a hold on the publication.

`ControlMethod::LocationTree`, protected pipe only. No I3 row and no agent tool reaches it. The editor session relays it as the owner; section 5.

- **Request:** `base` (row 2's `EvidenceBase`), `locations` (default: everything), `input {parent?, depth, repositories_only, limit}`, `limits {time_ms?, max_bytes?}`, `continuation?`, `read_attempt`. Unknown fields are refused.
- **Defaults and ceilings:** 100 of 500 rows, 1 of 16 levels, 120,000 of 120,000 ms, 256 KiB of 1 MiB (at least 16 KiB). At most 262,144 directories are counted. A value out of range refuses with `invalid_arguments`.
- **Base:** One folder, a group, or a workspace whose stored default names several. The rows show each folder in turn, in member order. With a `parent`, only the folder that holds it is read.
- **Reply:** `status` (S0's `ReadStatus`), `rows [{at, path, kind, level, children, coverage}]`, `total`, `continuation?`. `kind` is `root`, `directory` or `repository`. `coverage` is `complete` or `repository_uncertain`. `path` can be pasted back: `.`, `src/a`, `@alias` or `@alias/src/a`.
- **Rows** come from the published files of one publication of each folder. No source directory is opened. Repository facts come from the stored roster (row 10); a root without one was never examined, its rows carry `repository_uncertain` and a repository location in it refuses with `repository_unresolved`. Names are compared exactly; row 13's matching applies to agents only.
- **Digests:** row 3, with operation `{"op":"locations","input":…}` and version `airk.location-tree/1`. The scope is the owner's (`availability_revision` null).
- **Coverage:** from the same parent-narrowed view as the rows. A gap is clipped to the view, dropped inside an exclusion, dropped below a nested repository at which a repository arm stops, and a root without a trusted roster is reported at the view itself. A gap whose directory the folder's permanent read policy does not accept is not named; one anonymous `restricted` gap stands for all of them. At most 253 named gaps, then `size_budget`. A folder that could not be read is a `member_unavailable` gap (row 16, with `cause` for an owner). The total is then `at_least` and no token is issued.
- **Bytes:** the whole serialized reply stays within `max_bytes`. Rows are admitted only while they fit with the envelope, a token and the gaps. When named gaps leave no room for a row they give way to `size_budget` and the rows are tried again. When still no row fits, the reply has a `size_budget` gap, no rows and no token. When the envelope alone does not fit, the read refuses with `invalid_arguments`.
- **Totals and tokens:** a read that stops early (time or the directory bound) reports `at_least`, adds `time_budget` or `size_budget`, shows no rows after a token and issues no token. A token is issued only when a row advanced the position and more rows follow (row 3).
- **Time:** `time_ms` narrows the deadline once at the start. Listing, opening and releasing the folder sessions, preparing the page and every write run under it. A step that outlives it ends the read, and a reply whose writes outlive it ends there. No write reads storage. The worker stops counting at 90 % of the time, at most two seconds before the deadline.
- **Custody of access:** an owner read. Its custody is an Admin selection with the owner's policy authority, held by the delivery guard until the last byte, including for a resumed page. The worker reads under an agent lease that the catalog gate records as backed by that custody (`register_owner_read`). The owner's kept issue is checked with `check_owner_issue`, which compares an owner basis that every catalog change except an agent-availability edit advances. So once the worker's session is open, an availability edit alone interrupts neither the worker read nor delivery, while a change of the folder's sources, of its permanent policy, or any other catalog change, or a lost owner selection, revokes both. Opening the worker's session checks the exact catalog revision, so an availability edit before or during the worker's connection can still refuse the read; that transition is a phase-pair case, not a claim.
- **Delivery:** The page describes the publication that each folder's worker read, and its token binds them. A later publication does not change or refuse the page. No read takes the collection's manifest or writer lock for its delivery. Each write checks the read deadline and, under the catalog gate, the owner's issue and selection. A loss before the first byte leaves only `scoped_read_unavailable`. A loss after writing began ends the reply after the bytes already accepted.
- **Refusals:** `invalid_arguments`, `scope_required`, `scope_name_unknown`, `scope_name_ambiguous`, `group_review_required`, `location_folder_required`, `agent_scope_too_large`, `selection_empty`, `location_not_found`, `repository_not_found`, `repository_unresolved`, `continuation_invalid`, `continuation_mismatch`, `stale_continuation`, `worker_start_exhausted` when no folder answered and a worker used up its starts, and `scoped_read_unavailable` when access or the kept issue is lost. The method returns bare codes, so a refusal's `details` are not delivered here. A refusal describes the published tree that was examined and stands when a newer publication follows. When no published folder holds a named place and a folder that was asked for it has no publication, the refusal is `scoped_read_unavailable`. When none is named, such folders are gaps and the read succeeds. A worker that finds its storage busy answers `retry` with `publication_busy` or `selection_busy` and its own delay. A scan or a held writer lock never causes that. `selection_unavailable` no longer answers this method.
- **Tests:** `source_delivery::tests::lost_access_ends_the_reply_at_the_write_that_was_waiting`, `the_configured_deadline_ends_the_reply_through_the_real_writer`, `a_folder_tree_answer_becomes_the_fixed_refusal_when_access_is_lost`, `catalog_admission::tests::an_owner_read_survives_an_availability_edit_and_nothing_else`, `location_tree/assembly/tests.rs`; live `reads_answer_from_the_publication_while_a_writer_holds_the_index`, `started_replies_arrive_whole_while_a_scan_publishes`, `a_folder_trees_refusal_describes_the_tree_that_it_examined`, `a_group_tree_pages_through_its_folders_and_applies_its_rules`.
- **Shared bounds.** One tree read counts at most 262,144 directories and names at most 253 places over all its folders together. Folders are read in member order, and each gets what the ones before it left.
- **Bytes.** The named gaps of one folder use at most a quarter of `max_bytes`. When no row fits beside them they give way to one `size_budget` gap, and the rows are tried again.
- **A page that cannot move forward.** If not one row fits, the reply has a `size_budget` gap, no rows and no token, and its total is `at_least`.
- **Coverage.** An unfinished or unread folder makes the total `at_least`, and the read issues no token. So does a folder whose typed locations nobody could prove. A resumed page then shows no rows. A folder that answers without a publication after it proved the selection from one has changed, so the token is stale, before its position is judged.
- **The directory bound.** The first directory over it ends the walk. What is published after it adds no row and changes none.
- **Parent.** `parent` limits which rows are shown. Every other typed location must still be proved in its own folder, and a missing one still refuses. The publications used for that belong to the token's state.

### Row 27: `ModelSetup` and `Vectors` removed

Removed: both job kinds; their two columns in `service_background` (`setup_pending`, `semantic_pending`); the source-yield frame of the project protocol and the source-yield field and refusal; the vector branches of the scheduler and of the source-priority rules; the CLI request kinds `vectors` and `model_setup`. Approving a folder queues its source pass only. Older bytes sit in an older registry schema, which is refused (row 12).

Forced files: `airk-core/src/{service,service_maintenance,service_records}.rs`, `airk-host/src/{project_protocol,request_journal}.rs`, `airk-supervisor` job dispatch, `airkctl` request and status text, `airk-ingest/src/lib.rs`, `packages/vscode/src/model.ts`, `packages/ui/src/additionalErrorMessages.ts`, the Admin activity page and bundle, VS Code setup fixtures, Help text and the service documents.

| Removed test | What carries its surviving behavior |
| --- | --- |
| `registry/background.rs` `exact_project_intent_observation_keeps_paused_and_delayed_phases_visible` | `exact_project_intent_observation_keeps_paused_and_delayed_work_visible` |
| `…` `reviewed_registration_persists_setup_and_source_fallback_without_duplicate_work` | `an_approved_folder_queues_one_source_pass_and_no_other_job` |
| `…` `stale_pages_pause_and_other_accepted_work_preserve_newer_intents` | `stale_pages_pause_and_other_accepted_work_preserve_the_saved_intent` |
| `…` `late_cancellation_keeps_committed_source_success_but_stops_its_continuation` | `late_cancellation_keeps_committed_source_success_and_later_source_work` |
| `…` `source_yield_is_running_vector_scoped_and_preserves_manual_queue_order` | `two_accepted_jobs_keep_their_queue_order` (the queue order; the yield is gone) |
| `…` `due_source_wins_stale_vector_preview_without_losing_saved_intent`, `ineligible_source_does_not_suppress_vectors_and_deadlines_are_exact`, `source_priority_preserves_setup_source_continuations_and_accepted_replay`, `due_source_priority_is_independent_of_source_page_and_survives_restart`, `accepted_source_preempts_pending_vector_without_reordering_other_jobs`, `due_watch_admits_source_ahead_of_saved_pending_vector_across_restart`, `saved_source_continuation_preempts_pending_vector_with_watching_disabled`, `canceled_source_does_not_block_exact_vector_claim` | They ordered source work against vector work, which no longer exists. When a watched folder is due: `a_watched_folder_is_due_only_while_its_state_and_budget_allow_it` |
| `registry/recovery.rs` `waiting_model_setup_allows_watched_text_updates_without_bypassing_pause` | `waiting_preparation_allows_watched_text_updates_without_bypassing_pause` |
| `registry/recovery.rs` `semantic_setup_cancellation_is_epoch_and_project_scoped` | None: it protected `ModelSetup` only |
| `registry/catalog/policy/tests.rs` `pending_policy_retains_source_and_vector_jobs_without_selecting_or_charging_attempts` | `pending_policy_retains_other_jobs_without_selecting_or_charging_attempts` |
| `airk-host/src/project_protocol.rs` `source_yield_control_requires_an_explicit_compatible_private_frame` | None: the frame is gone |

## T07 definitions (rows 6 and 16 to 19)

From T07's receipt, which froze these rows when T07 landed. The changes of T07 to rows 3 and 15 are in "T06c definitions" and those to rows 4 and 5 in section 5.

### Row 6: a replaced publication

If another publication was selected before the answer was derived, the reply keeps the evidence of the one it read, and its report is never `current`. A report that describes the whole folder is then `refreshing` while a scan runs, and otherwise `unknown` with `reconciliation_interrupted`. A report that describes a selection is `unknown` with `evidence_unavailable`, as always. If the selected publication cannot be looked up without waiting, the report is `unknown` with `evidence_unavailable`. A publication selected later does not change the answer.

### Row 16: `search` and `read`

Code: `airk-core/src/evidence_read.rs`. Every type is closed. In the inputs an absent value is written as `null` and defaults are filled in before the digest. The request envelope is section 5's.

**Operations**

| | `search` | `read` |
|---|---|---|
| Versions bound by the state digest | `airk.agent.find/2`, `airk.rank-fusion.rrf-equal/1`, `airk.rank.selected-evidence/1` | `airk.agent.document/2` |
| `time_ms`, 1 up to the default, which is the ceiling | 120,000 | 5,000 |
| Native allowance, before 10 s of delivery | 125 s | 5 s |
| `max_bytes` | 262,144 by default, 16,384 to 1,048,576 | the same |
| `continuation` | the `p_` page token | T10's `airk-doc2` token, for a document only |

**`SearchInput`**, keys in order:

| Key | Type | Rule |
|---|---|---|
| `query` | text | 1 to 512 bytes, not blank, no control character |
| `match` | `terms`, `phrase`, `exact` | default `terms` |
| `kind` | `definition`, `reference`, `file`, `text` or `null` | default `null` |
| `filters` | `ResultFilters` | S0's form, which omits empty lists: `categories`, `exclude_categories`, `languages`, `extensions`, `exclude_extensions` |
| `order` | `best`, `code_first`, `documents_first`, `category`, `path` | default `best` |
| `limit` | integer | 1 to 32, default 8 |
| `detail` | boolean | default `false`. Adds `syntax_kind` and `signature` to a definition |

**`ReadInput`**, keys in order: `folder`, `path`, `lines` (`{"start","end"}`), then T10's `section`, `slide`, `block`, `table`, `row`, `sheet`, `range`, `header`, `phrase`, and `detail`. `path` is not `.`. `lines` counts from one, includes both ends, spans at most 2,000 lines, and is refused together with a document selector or a continuation. A code read without `lines` returns lines 1 to 200.

**`SearchOutput`**: `results`, `total` (`{"kind":"exact","count"}`, `{"kind":"at_least","count"}` or `{"kind":"unknown"}`), and `filtered` when filters hid matches: `{"hid_every_match","hidden"}`. `hidden` lists `tests` and `documents` when matches of those categories were hidden, and is omitted when empty.

**`SearchResult`**: `at`, `path`, `revision`, `content_hash`, `category` (`code`, `tests`, `configuration`, `documents`, `misc`), `hit`, then, each omitted when absent, `text` (the matched line or name, at most 240 bytes), `definition` (`name`, `start_line`, `end_line`, and with `detail` also `syntax_kind` and `signature`), `verification` and `citation`. A whole-file hit has no citation.

**Closed types.** Every type of the request and the reply refuses an unknown field, at any depth. That includes the document inside an evidence reply. The old `airk.agent.document/2` reply decoded on its own still ignores unknown fields, as T10 left it.

**`refresh`** is accepted only on the first page of a `search` of a whole base. With `read`, any included or excluded location, `continuation` or `context`, it is `invalid_arguments`.

**`ReadOutput`**, tagged by `kind`:

- `code`: `at`, `path`, `language`, `lines` (delivered), `total_lines`, `truncated`, `text`, `verification`, `citation`. The lines of a code file, or of a document that is stored and cited by lines (Markdown, CSV, TSV, XML, HTML and SVG) when `lines` is present. Without `lines` such a document answers with `document`. `lines` together with a continuation or a place inside the document is `invalid_arguments`, and so is `lines` for a Word, Excel or PowerPoint file. `text` holds complete lines joined by `\n`, without a line ending after the last one and without `\r`. A line that indexing cut into several passages is one line. The reply has one citation, so it ends early where the next line has another original locator. `truncated` is true when `lines.end` is below the last line that was asked for and that the file has. Ask again from `lines.end + 1`. If the byte limit has no room for one line, the read is refused with `invalid_arguments`.
- `document`: T10's `DocumentReply`, keys in order: `schema` (`airk.agent.document/2`), `path`, `revision`, `outcome` (`found`, `nothing_found`, `ambiguous`, `incomplete`), `locations`, `truncated`, `limit_reached`, `indexed_detail_limited`, `candidates`, `hidden_cells_omitted`, `unavailable`. Its `continuation` is moved to the envelope and never appears here. Each entry of `locations` has `text`, `start_line`, `end_line`, `location`, `heading_path`, `cell`, `header`, `formula`, `blocks`, `hidden`. `limit_reached`, `cell`, `header`, `formula` and `blocks` are omitted when absent, `candidates`, `unavailable` and `heading_path` when empty, and `hidden_cells_omitted` and `hidden` when false.

**A document page that was cut.** `truncated` is true and `limit_reached` is `size` or `time`. The token continues at the first character that was not delivered. Pages neither overlap nor skip. If the page cannot deliver anything new for lack of bytes, the read is refused with `invalid_arguments` and issues no token. The token binds the request digest, the scope digest, the publication and T10's own selectors. It does not bind a grant, so an unchanged request continues after a reconnect. A changed folder spelling, selector, limit or `detail` refuses it.

**The publication of a document page.** A document page answers from the publication that the member read, and `revision` names it, also when another publication is selected during the read. For a member that describes the whole folder the freshness of a replaced publication follows row 6. A page token of another publication is still `stale`. If the saved file no longer matches, the page is refused as before.

**What a search matches.** Four kinds of result, collected in this order: definitions, file names, references, text. Without `kind` all four take part. References need a query that is one name.

- A selection, the permanent policy and the result filters decide which files count before anything is matched, counted or ranked. What an agent may not read changes no result, total, score, bound or gap. It may change how long the search takes.
- `terms` finds passages that hold every term. Its text result cites the line of the passage that holds the most distinct terms, the first one on a tie; where lines are not the original locator, that line gives only the excerpt. `phrase` and `exact` must be found on one line. An `exact` reference keeps the qualifier the caller wrote.
- One file and original locator gives one row, of the first kind that found it.
- More than 256 distinct terms are `invalid_arguments`. The text alone decides that, before any location is resolved or proved.

**Typed locations.** Each folder reads a path with its own aliases. An alias takes a spelling from an ordinary directory of the same name in another folder only when its own publication holds that place inside what the caller may read. Where the alias's place is withheld or absent, the ordinary directory is the answer. A proof answers for the source root it names: files of an extra root never prove `.` of the primary one.

**A file with an unsupported format.** An owner gets `unsupported_format` for such a name. An agent gets it only when it reads the whole folder, nothing in any root of that folder is withheld from it by a denial or by the permanent policy, and the last complete scan lists that exact file as left out. The first two conditions are decided before the list is opened, because the list is a sample that withheld files share. In every other case the agent gets the ordinary location refusal without any context, the same as for an absent or withheld path. An indexed document without text also gets the ordinary refusal.

**Order.** Two stages.

1. **The requested order.** `best` puts every row in one class. `code_first` puts `code` and `tests` before the rest. `documents_first` puts `documents` before the rest. `category` follows the declared order of the categories. `path` compares source root, then path component by component, then locator, with a row without a locator first.
2. **Relevance inside that order.** In one folder: definitions by role (source before tests and documents), path and line; file names by path; references by path and line; text by score, then path and position. Across folders the rows merge by `1/(61 + rank)`. Equal rows continue by index, root, path by component, locator and cited cells.

Text score, the ranking version `airk.rank.selected-evidence/1`: BM25 with k1 1.2 and b 0.75. The number of passages, the passages that hold each term and the average length come only from the selected, filtered evidence of the folder. The length of a passage is the number of its distinct stored terms, and each term counts once. The score orders the text rows and nothing else.

**Work bounds per folder.** A bound counts only selected and filtered evidence.

| Work | Bound |
|---|---|
| Files with a matching definition | the agent setting `find.definitionFiles`: default 64, 1 to 1,024 |
| Files that carry the name, examined for a definition | 32,768. One without a definition is not held |
| File-name results | 1,024 |
| Passages that hold every term, examined for the actual match | 32,768 for references and 32,768 for text |
| Distinct results of each of the definition, reference and text kinds | 4,096. A repeated locator uses up none, and a file with too many definitions keeps the first ones |
| Extracted files held by one search | 128 MiB, reserved before each file is loaded |
| Reply of one folder to the service | 1 MiB of payload, which is its output and its gaps. A search is cut at a whole row. The private frame around it has 64 KiB more for freshness and the envelope |
| Live checks for one page | 64 files, 64 MiB in all, 4 MiB a file. A file past them is reported as not checked and stays in the page |

The time limit is separate from these bounds. It is checked while passages are collected, while definitions are looked for and while rows are built. If time runs out before all sort keys have been built, the folder returns no rows and reports `time_budget`. If time runs out while the ordered rows are being built, the folder returns the rows it has already built and reports `time_budget`.

Work that ends at a bound gives `size_budget`, and at the time limit `time_budget`. The total is then `at_least`, and the page has no token. A page after a token that ends this way shows no rows. The deepest position is 512, then `depth_limit`.

**`filtered`** is reported only for an actual match that the result filters hid. Finding one has its own bound: 1,024 candidates for each of the definition, reference and text kinds, and 16 MiB of files for the three together. A file name that the filters hide is noticed during the walk over the names, without a bound on candidates. A hidden match beyond the bound is not reported and changes nothing else. `hid_every_match` is true only when the search finished and found nothing else.

**`unsupported_format`** is `{"reason":"unsupported_format","index_id","files"?}`, for `search` only.

- `files` is present only when the last complete scan proves the number for the selection that was read. It is never zero and never `null`. When none is proved, there is no gap.
- `files` is absent when such files may be in the selection and their number is not known.
- A root that no complete scan examined gives no gap. Its freshness is `unknown`.
- For an agent, a selected root in which something is withheld, by a denial or by the permanent policy, always gives the gap without `files`. That is decided before any list of left-out files is opened, so the gap says nothing about files the agent may not read, and a damaged list cannot change it. An owner gets the proved number.
- Who reads is the audience that the service resolved. It does not follow from the worker's lease and cannot be named in a request.

**`member_unavailable`** is `{"reason":"member_unavailable","index_id","cause"?}`.

- `cause` is a closed enum with the one value `not_indexed`: the folder has never been indexed. It is omitted when absent and never `null`.
- Only an owner receives it. An agent gets the gap without it.
- It describes the moment the folder answered. A first publication before delivery does not invalidate the reply.
- A folder whose worker failed, or used up its starts, has the gap without a cause.

Wire examples: `airk-core/tests/fixtures/read_contract/evidence.json`, the three accepted and four refused cases that this landing adds. When no folder could be read, the reply still has `"selection":{"include":[]}` or the arms that were asked for, never `"selection":{}`.

**Fitting the final reply.** The final reply gives up named gaps before it gives up a row. All named gaps are tried first, then the longest run of them that fits beside one `size_budget` gap, and a row is dropped only when no named gap is left. `restricted` and the last `member_unavailable` always stay. When rows are cut from a settled order, the page ends early with a token. Otherwise the total becomes `at_least`.

**Refusals.** Those in the table have `retryable: false` and no `retry_after_ms`, except `read_attempt_expired`.

| Code | `details` | An agent receives |
|---|---|---|
| `location_malformed`, `invalid_arguments`, `recipe_filter_unsupported` | none | the same code |
| `continuation_invalid`, `continuation_mismatch`, `stale_continuation` | none | the same code |
| `read_context_changed` | `{"kind":"changed","what":…}`, with `scope` or `publication` | the same code, no `details` |
| `read_attempt_expired` (`retryable: true`) | none, and never a `context` | the same code |
| `scope_name_ambiguous`, `location_folder_required` | `{"kind":"candidates","names":[…]}`, at most 32 | `scoped_read_unavailable` |
| `group_review_required` | `{"kind":"rules","rules":[{"id","review"}]}` | `scoped_read_unavailable` |
| `scope_required`, `scope_name_unknown`, `location_not_found`, `repository_not_found`, `repository_unresolved`, `selection_empty`, `agent_scope_too_large` | none | `scoped_read_unavailable` |
| `scoped_read_unavailable` | none, no `context` | the same code |
| `worker_start_exhausted` | none, no `context`, with the guidance "Review the project worker startup log, then use Restart project to retry." The old tool shape adds `query_submitted: false` | the same code and guidance |

- `read_attempt_expired`: the call's `read_attempt` deadline passed before the read could start or deliver. A `read_attempt` that cannot be decoded or is out of range is `invalid_arguments`.
- T10's document codes pass through under their own names: `unsupported_format`, `use_file_tools`, `source_missing`, `source_unverified`, `originating_index_required`, `stale` and `index_unavailable`. The last two are retryable. Its `scope_refused` and `not_indexed` become `location_not_found`, and `invalid_input` becomes `invalid_arguments`.
- Service codes keep their retry fields. A worker that finds its storage busy before it reads any evidence gives `publication_busy` or `selection_busy`, retryable, with its own delay (25 ms). A scan, an automatic check or another read never gives `publication_busy`: that is only the real replacement of an index slot or an exclusive gate.
- `worker_start_exhausted` is the refusal when no folder answers, or when nothing else is known about the place that the request names. When another folder holds the place, the refusal is `location_folder_required` with both names for an owner, and the fixed refusal for an agent. For a resumed read it comes first, because a silent folder decides nothing about its token. Beside a folder that answers a search it is a `member_unavailable` gap.
- `unsupported_format` reaches an agent only as "A file with an unsupported format" says. Otherwise the agent gets `scoped_read_unavailable` without `context` or `details`.
- A folder without a publication: a search succeeds with the gap and no rows. A read of a document in it is the retryable `index_unavailable` for an owner and `scoped_read_unavailable` for an agent. A typed location that such a folder was asked for refuses with `scoped_read_unavailable`, because its first publication may bring the place.
- `location_not_found` describes the published tree that was examined, which the refusal's `context` names.
- **Order for a resumed search.** The request digest is computed before the base resolves. If the selection no longer resolves, or a typed location is no longer held, the version and the request of the token are judged first (`continuation_invalid`, `continuation_mismatch`). Otherwise an owner gets `stale_continuation`, or `read_context_changed` when the request carried a context. If access or the selection itself is lost, an agent gets the scope refusal.

**Examples.** A first page, its reply and a refusal, whitespace added. `IDX`, `SRC`, `REV`, `HASH` and `SCOPE` stand for the identities in `complete_protocol_3_frames_keep_their_written_bytes`, which holds the exact bytes:

```json
{"protocol":3,"method":{"evidence_read":{"request":{
  "base":{"kind":"named","name":"group:Payouts"},"locations":{},
  "operation":{"op":"search","input":{"query":"payout","match":"terms","kind":null,"filters":{},"order":"best","limit":1,"detail":false}},
  "limits":{"time_ms":null,"max_bytes":null},"usage_client":"cli",
  "read_attempt":{"schema":1,"request_id":"0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a","clock":"windows_performance_counter","expires_monotonic_ns":9000000000,"remaining_ns":5000000000}}}}}
```

```json
{"status":"evidence_read","reply":{
  "status":{"scope":"group:Payouts","members":[{"index_id":"IDX","name":"Payments","revision":"REV"}],
    "selection":{"include":[{"mode":"subtree","at":{"index_id":"IDX","source_root_id":"SRC","path":"src"}}]},
    "coverage":"complete","index_freshness":"current",
    "folders":[{"index_id":"IDX","describes":"selection","state":"current","checked_unix_ms":1766000000000}]},
  "result":{"op":"search","output":{"results":[{"at":{"index_id":"IDX","source_root_id":"SRC","path":"src/payout.rs"},
    "path":"src/payout.rs","revision":"REV","content_hash":"HASH","category":"code","hit":"definition","text":"pub fn settle_payout()",
    "definition":{"name":"settle_payout","start_line":12,"end_line":30},"verification":"matched",
    "citation":{"at":{"index_id":"IDX","source_root_id":"SRC","path":"src/payout.rs"},"revision":"REV","content_hash":"HASH","location":{"Lines":{"start":12,"end":12}}}}],
    "total":{"kind":"exact","count":9}}},
  "continuation":"p_016fff052e510db7ad86b86c9eb3c4f854fb5fe5edbb941d219667febd0db26c0800000001",
  "context":{"scope":"SCOPE","publications":[{"index_id":"IDX","revision":"REV"}]}}}
```

```json
{"status":"evidence_read_failed","error":{"code":"location_folder_required",
  "message":"more than one folder could hold this path. Name the folder","retryable":false,
  "details":{"kind":"candidates","names":["folder:idx_01010101010101010101010101010101","folder:idx_02020202020202020202020202020202"]}}}
```

Request digest `6fff052e510db7ad86b86c9eb3c4f8541c733c90c68899806e9c368123d81d5d`, state digest `fb5fe5edbb941d219667febd0db26c082195e4bc289c452dce22308cfff3457f`. `scripts/dev/read_vectors.py`, which shares no code with AIRK, derives both and the token.

**The old tool shape.** `find_code` answers the same reply object with `"schema":"airk.agent.find/2"` added. `read_document` answers T10's `airk.agent.document/2`. Page token and read context travel as the arguments `continuation` and `context`. `project_ids` and `index_ids` only narrow the held grant, `max_bytes` becomes the request's limit, and `member_availability: "report"` is accepted. Refused with `invalid_arguments`: `member_availability: "require"`, `origin_publication`, `limit_per_index`, `project`, `index_set_ids`, `workspace`, `configured_scope`, and a group or folder outside the grant. `response_mode`, `reply_detail` and `include_status` are accepted only with a value that the full reply already satisfies, and any other value is `invalid_arguments`. The outer mode of the call counts as `response_mode` when the argument is absent. The recording channel, a combined session and a worker asked directly refuse both tools.

**`ResultFilters` for references, diagnostics and recipes.** `evidence_kind` maps `code` to `code` and `tests`, `document` to `documents`, `configuration` to `configuration`, and `unknown` to `misc`. Category comes from the saved path and language. `exclude_path_prefix` is refused with `recipe_filter_unsupported`: MCP accepts the argument without advertising it so that it can refuse it by name, and `airk` no longer has the option.

**`DocumentLocation::Page`** no longer exists and does not decode.

### Row 17: `ReadStatus`

`ReadStatus` gains two members after `coverage_gaps`, in this order. The whole order is `scope`, `members`, `selection`, `coverage`, `coverage_gaps`, `index_freshness`, `folders`.

- `index_freshness`: the least certain state among `folders`. With any `member_unavailable` gap it is always `unknown`, whatever the other folders report. No other gap changes it.
- `folders`: exactly one `FolderFreshness` (row 6) for each member in `members`, in the same order. A folder that could not be read is in neither list and has a `member_unavailable` gap. When no folder could be read, `folders` is empty and omitted.

An evidence reply always has `index_freshness`. The folder tree has neither member. Decoding refuses anything else.

`describes` is decided for each member. It is `folder` for a member that a search reads whole and that no permanent policy restricts, also when that member is one of a group or of a mixed selection. Every other member has `selection`, and so does a direct read of one file. A `selection` record is either `current` with its date and no `reason`, or `unknown` with `evidence_unavailable` and no date. It never has `changes`, `job` or `failure`. If the reply's own source check finds a changed or missing file, the folder is not `current`.

**Gaps that do not fit.** A reply has at most 256 gaps. Gaps that name a folder, place or count may use at most a quarter of one folder's payload. `size_budget` stands for the ones left out. `restricted`, `time_budget`, `size_budget` and `depth_limit` are never left out, and neither is the first `member_unavailable`, because the `unknown` summary rests on it. The final reply gives up named gaps before it gives up a row.

### Row 18: authority digests

Each is `framed_digest(domain, [compact serde_json of the struct])`, in memory only, keys in this order. `withheld` is omitted when empty, so an authority without denials keeps its bytes.

| Domain or struct | Keys |
|---|---|
| `airk/scoped-read-authority/selection/2` | `schema` (2), `backing`, `index_id`, `project_ids`, `selection` (`SelectionScopeRef`), `arms` (`[[project_id, ReadArm]]`), `exclude`, `withheld`?, `availability_revision` (or `null`), `scope`, `sources`, `membership_revisions`, `source_revision`, `policy_epoch`, `policy_digest` (or `null`) |
| `airk/scoped-read-authority/open/2` | `schema` (2), `backing`, `index_id`, `selection` (`SelectionScopeRef`), `member` (`MemberSelection`), `scope`, `sources`, `source_revision`, `policy_epoch`, `policy_digest` (or `null`) |
| `airk/combined-selection/2` | `project_ids`, `members` (`[{index_id, memberships: [GrantedArms], scope: MemberSelection}]`), `selection` (`ScopeSelectionObservation`), `member_availability` |
| `SelectionScopeRef` | `owner`, `grant_nonce`, `service_instance`, `scope_identity`, `catalog_revision` |
| `ScopeSelectionObservation` | `owner`, `scope_identity`, `catalog_revision` |
| `ReadArm` | `include`: `EffectiveArm` (`at`, `repository` or `null`) |
| `MemberSelection` | `index_id`, `arms`, `exclude`, `withheld`? |
| `GrantedArms` | `project_id`, `index_id`, `revision`, `arms`, `exclude`, `withheld`?, `source_revision`, `policy_epoch`, `policy_digest` (or `null`) |

- `scope` in the two authorities is row 2's scope digest.
- `exclude` holds the saved exclusions of every read group and closes its exact path for the whole folder. `withheld` holds an agent's denials and closes every spelling of the directory. Only an agent's authority may have it, together with `availability_revision`. `withheld` never reaches a reply. It shows only as the one `restricted` gap. The saved exclusions may be shown to an owner, in the `selection` of the status, and never to an agent.
- **A page token does not bind these digests.** The two private fingerprints, `airk/scoped-read-authority/selection/2` and `airk/scoped-read-authority/open/2`, hold the grant nonce, which changes with every connection. `airk/combined-selection/2` does not hold it: its `selection` is a `ScopeSelectionObservation`. A token binds the request digest and the scope digest (rows 2 and 3), and both stay the same after a reconnect.
- `airk/scoped-cursor/admin-selection/1` stays removed, as written before.

Vectors, all derived by `python -I scripts/dev/read_vectors.py`, which shares no code with AIRK:

| Case | Digest |
|---|---|
| `fixtures/split/i1/selection_authority.json` | `bd2c36defd97690a113924132a25aaf74fa1f78671f0b32bf01bab6c07df26bb` |
| The same for an agent, fence 41, `private` withheld | `3f553a341a877302b6a34ce3bcc0968c812095947f2858faa19917a087d210fc` |
| `fixtures/split/agents/open_access.json` | `18d29dad2037a418c82c12bdfe796e5af6f69a661bce29686559e9c07b836fb2` |
| The same with `private` withheld | `6b8e041cc4c491153ef666832bce54d215e9a49ef231d5a8ae9812165672f58c` |
| Combined, a window, one group with `api` less `api/old` | `26724524aefe016bfedea8d7034dba610e31e79bd04677d911eb897865904a88` |
| Combined, an agent, `api/private` also withheld | `b3b47cf5a088d7a72179684027c1b930864a631c42946dd8b551c3df7407e053` |

Row 2 gains these vectors: an agent's scope over two folders and two groups, and the same scope with one fact changed.

| Scope | Digest |
|---|---|
| As in `several_members_are_digested_in_one_fixed_order` | `141c1d709cc3216e3537d66c7af0a5c241d6567700498d7e9e47ff844e501cfa` |
| Source revision 4 | `9010b797867f97c0d0b32ce2b079f3932881369650fafdd1031870b3ac88b942` |
| Policy epoch 3 | `33ba46e7342a89c8eea50bc133192c6a0d0209a10ffe05066929759917037371` |
| Another policy digest | `0404c793b8850b2ef3c219220eda2130c1866bee90105a258ccbc668359f5a6b` |
| Group revision 5 | `d28c98b71269a3b256d4cf8f6d0a431f03cf60ac65e43bb620946c869fb1deb7` |
| Availability fence 20 | `fc1dcd7cc18d43217025071943122f9952336972f663b2125672c3d4d39a950e` |

### Row 19: ranking

Nothing to freeze. The ranking version is `airk.rank.selected-evidence/1`, and row 16 holds its rules.

## T09a definitions (rows 22 and 23)

### Row 22: `overview` and `airk.profile/1`


**Input** (`ProfileRequest`, closed): `component` (non-empty string) or `active_path` (`LocationSelector`), never both; `focus` (one `ProfileFocus`); `brief` (default `false`); `limit` 1 to 32 (default 8), claims for each section on a page. `brief` and `limit` are always encoded, so the request digest is canonical. `time_ms` has the default and ceiling 120,000, and `max_bytes` is as for `search`. A `refresh` with an overview is `invalid_arguments`.

**Output** (`ProfileReply`, closed): `schema`, always `airk.profile/1`; `member_total`; `subject`; `candidates` (only without claims); `claims`; `sections`; `verification`; `next`.

- `member_total` (`ResultTotal`) is how many members the authorized inventory has across all pages. The outer `ReadStatus.members` lists only the members whose records this page holds.
- Each claim has `section` (`ProfileFocus`): the section that the rule making the claim assigns. It is one of those in `sections`. A reader groups claims by it and never derives it from the statement.
- The property `requirement_location` has the value `uninspected`: an Office file to look into, on a `file` subject without a citation. The section `components` can hold a solution, named by its file name, with `contains` claims for its projects.
- `sections` has one entry for each covered section, unique and in declared order, with `shown` and a total. The total is `exact` only when every member read the whole section, no folder is missing and the state of the read is decided. Otherwise it is `at_least`, and `unknown` when no rule covers the section (`interfaces` and `deployment`). An `unsupported_format` gap makes Requirements `at_least`, also when the gap is of a member that the `active_path` does not concern.
- `component` is answered with its claims only when one component has the name and the same rule says that every component was looked at. Otherwise the reply has the candidates, or none. The Components total is `at_least` while a folder is missing or a listing was cut.
- `candidates` are at most 32. A member whose payload holds no more gives fewer, with `size_budget` beside them. A briefing can show fewer because of its own bytes; then only `shown` and the total say so. The Components total counts all of them.
- `verification` is the live check of each cited file. It is outside the claims.
- `next` is `{"op":"overview","input":…}`, the read that shows more.

**Status, gaps and delivery.** Freshness, gaps, custody, the order of refusals and delivery are those of a search (rows 6, 16 and 17), with `unsupported_format`, `worker_start_exhausted` and `cause`. Any page with a `member_unavailable` gap has the freshness `unknown`. A detail page gives up named gaps before a claim. The first `member_unavailable` stays when all other named gaps are cut, in a detail page and in a briefing, because the freshness rests on it. What fits is measured under the longest freshness and source checks, and the reply carries the real ones.

**Working location.** `active_path` is a file or a directory of exactly one member, inside the selection. Every member is read all the same. While the member that could hold it cannot answer, the refusal is `scoped_read_unavailable` or `worker_start_exhausted`. A place that is missing, or that several folders have, is `location_not_found` or `location_folder_required`. When the caller sent the `context` of an earlier read, its scope and the publications that it names are compared first, also of a folder that cannot hold the place. A difference is `read_context_changed`. A row of `locations` that no longer resolves is a changed scope, whatever the working location does. Without such a change, a page token of this request gets `stale_continuation`, because an earlier page held the place. The common checks of a token come first, and a silent folder leaves the state undecided. An agent gets the agent form of each of these.

**Briefing.** `brief` keeps the compact flat `data` of `airk.cli/1` within 4,096 bytes: the status fields, the output fields including each claim's section, and the continuation at one level. A page has the records and gaps of its own members, the gaps of folders that are no member, and the gaps that name no folder. The named gaps get at most a quarter of the budget, and that part is reserved before claims are added. Members that do not fit move to the next page. When one member alone does not fit, also with no named gap but the first `member_unavailable`, the read refuses with `brief_scope_too_large`, which names no member.

**Pages.** The position counts claims of a focused section, or members of a briefing. The state digest binds the sorted names from `rule_versions()`: `airk.profile/1` and `airk.profile.<rule>/<version>` for every rule. When the caller sent its context, a changed scope or a changed publication that the context names is `read_context_changed`. Any other changed state of a token is `stale_continuation`, also a changed rule version under an unchanged context. Lost access is the fixed refusal of the scope. A page resumed over a cut section shows no claim and issues no token. A position past the end of a complete section is `continuation_invalid`.

While a folder is silent, nobody can compare the state of a resumed page, unless its token was issued in that same state. A detail page then has its status and `at_least` totals, and no claim, candidate or token, whatever its position is. A briefing starts at the first silent folder and shows its gap and the totals.

**Order.** Section, then owning component (fixtures last, more source files first), then member order, then the member's own order: owner, cited file, line and encoding.

**Digests**, derived by `scripts/dev/read_vectors.py` without the Rust code: request `9c403eccb5330b3a5fb8d5a8f462736b5c98ef826832dac3caedf1a5a4195153`; state `25daf331786cf696f10676962015aaa768e0ab57599ab21664178ddce1b89ff1`; token at position 1 `p_019c403eccb5330b3a5fb8d5a8f462736b25daf331786cf696f10676962015aaa700000001`.

### Row 23: `airk.agent.map/1` and `airk_session_map` removed

`overview` with `brief` says what a folder or a group holds at the start of a session. The map has no other successor, and no caller needed a part of it that the overview lacks.

Removed, without a compatibility layer (Decision 180):

- the native operation and tool `airk_session_map`, with the operator name `session_map` in the CLI and HTTPS tool catalogs, and its reply `airk.agent.map/1`
- the value `session_map` of `ScreenOperation` (saved screen evidence, I2 and I3) and of `UsageOperation`
- the 24 settings `tools.map.enabled`, `hooks.facts.map`, `hooks.facts.subagentMap`, `hooks.repeat.mapAfterCompact`, `hooks.repeat.mapOnResume`, `map.budget.{under500,under5000,under50000,over,scale}`, `map.parts.{repository,testCommands,testFolders,components,entryPoints}`, `map.components`, `map.projectReads`, `map.center.{enabled,minFiles}`, `map.subagent.exploreWords`, `map.clientCap.{claude,codex,copilot}` and `map.cache`

`map.entryNames` stays with its key, default and limits, because the overview reads it. A settings file that names a removed key loads. Such a key is ignored, and it is reported as `unknown_key` in the global part and in each section that is being resolved; an inactive profile reports its keys when it is resolved. A change that names a removed key is refused with `settings_unknown_key`. The registry goes from 181 settings to 157. The digest still hashes the serialized resolved values with the same exclusions, so the digest of every profile changes and its rule does not.

**Saved data.** Two stored shapes lose a value and keep their labels, `airk.workbench.attachment/1` and usage schema 1. T03c's second stage deletes both shapes and their readers before the release, so a new version would name a format that never ships (Decision 180). Until then:

- a saved attachment whose `screen_context.operation` is `session_map` is refused as undecodable
- a usage database whose lifetime total for a folder counts `session_map` can neither report nor record usage for that folder, because both decode the whole total. Nothing converts it. Deleting the usage data ends the state, and reads do not depend on it

## T11 definitions (rows 24 and 25)

From T11's receipt, which froze these rows when T11 landed. The changes to row 16 are under row 25.

### Row 24: `map` and `airk.agent.related/2`

Code: `airk-core/src/change_map.rs`. The rules, their bounds and the closed lists of assertion forms are in `airk-core/src/change_map/CONTRACT.md`, which repeats the rule records of `change_map.rs`. The code of the rules is `airk-kernel/src/change_map/rules.rs`. Every type is closed. An absent value is written as `null` and an empty list as `[]`.

**Input** (`ChangeMapRequest`), keys in order:

| Key | Type | Rule |
|---|---|---|
| `subject` | `{"kind":"target","target"}` or `{"kind":"change","change"}` | A target is 1 to 4,096 bytes: a symbol, an indexed path, `path:line`, a phrase or a requirement ID. A change is 1 to 1,024 bytes |
| `focus` | `RelationshipFocus` or `null` | default `null`, the diverse map |
| `filters` | `ResultFilters` | as in row 16 |
| `order` | as in row 16 | default `best` |
| `limit` | integer | 1 to 32, default 4 |

`time_ms` has the default and ceiling 120,000, and `max_bytes` is as for `search`. `refresh` is accepted as for `search`. The state digest binds `airk.map.evidence/1` and `airk.<rule id>/<version>` of every rule that ran, sorted, for example `airk.map.target/1`.

**Output** (`ChangeMapReply`), keys in order: `schema`, always `airk.agent.related/2`; `targets`, at most 4 definitions; `relationships`; `total`; `missing`, at most 8; `filtered` (`hidden`, `roles`); `rules`; `verification`.

**Relationship**, keys in order: `role`, `support`, `basis`, `subject`, `relation`, `target`, `condition`, `rule`, `citations`, `ref`, `target_citations`, `target_ref`, `missing`.

| Key | Values and rule |
|---|---|
| `role` | `edit_site`, `requirement`, `test`, `possible_consumer`, `compatibility` |
| `support` and its one `basis` | observed: `definition`, `assignment`, `call`, `read`, `import`, `reference`, `source_check`. documented: `documented_definition`. inferred: `candidate`, `shared_field`. unknown: `missing` |
| `target` | `resolved` with its subject, `unresolved` with the written name and at most 4 candidates, or `outside_selection`, which names nothing. Only a resolved target has citations |
| `condition` | The complete written condition, or `null`. A condition that cannot be shown in full withholds the row, and the map reports that |
| `citations`, `target_citations` | At most 4 at one end: the use or the definition, then its guards. For a workbook link the comment that names the cell |
| `ref`, `target_ref` | The reference of the first citation of the end, else `null`. Decoding refuses any other value |

**What the map says**

- A claim needs positive, cited evidence inside the selection. What the code cannot prove is a candidate, a mention or a cut.
- `total` is `exact` only when every lookup of every selected folder was complete. A cut or a folder without an answer gives `at_least`, and a map that maps nothing gives `unknown`. `missing` then says why. `--strict` fails the last two.
- While a selected folder gives no evidence, no definition is unique, no definition is reported as missing or outside, and a trace states nothing.
- What an agent may not read and what the selection leaves out is left out before a name is matched, counted or charged to a bound. The lookup of a name in the index leaves it out too. It changes no row, total or gap, and it uses no bound. Only for a selection of more than 4,096 files does the lookup pass over entries of other files, at most as many as the selection has files. The list of the indexed files itself is read once.
- Output filters are something else. They act on the finished rows: a row that a filter hides is counted in `filtered`, with its role, and not in `total`.
- A target end is `outside_selection` only when the full written name matches exactly one place there, over all selected folders, and a complete lookup shows that. Otherwise the target is `unresolved`. The map does not say where the other place is.
- A selected place that cannot be proved, and a folder that did not answer in time, make the map incomplete before anything is called unique, exact or continued. The answers that were finished stay, and so does the definition of a plain name that one of them gave.
- A folder that answers one map from two publications ends the read. The refusal is `stale_continuation` or `read_context_changed` where the caller sent a token or a context, otherwise `scoped_read_unavailable`.
- `verification` is `{at, check}` for each file that the page cites, once, in location order. `search` returns the same list, and its rows no longer have `verification`.
- A suggested check in `missing` is a proposal, and AIRK did not run it. What AIRK did check is in `verification`: each cited file as it is now.

**Pages.** At most 128 relationships are kept after ordering. One result per role comes first under `best` without a focus. A map whose order is not settled issues no token. After a refresh, a new publication ends old pages with `stale_continuation`.

**Work bounds.** 16 rounds of lookups. In a round a folder gets its questions in calls. The encoded questions of one call take at most 32 KiB. The frame of the call has its own, larger limit, because it also holds the selection and the access. One fifth of the time, at most 10 seconds, is kept for the file checks and the reply. When the lookups use up the rest, the map returns what is finished as `at_least`. When no folder answered at all, the read ends with `read_attempt_expired`.

**Tool shape.** `airk_related_code` answers `{"schema":"airk.agent.related/2","status","result","continuation","context"}`. It takes `target` or `change` and the arguments of `find_code` that also apply here. `purpose: "trace"` is the focus `trace`, `deadline_ms` becomes `time_ms`, and `detail` changes nothing. `review_changes` and Admin's impact read the same operation.

**Removed, without a compatibility layer (Decision 180):** `airk.agent.related/1` and `airk.combined.agent-evidence/1` with their request, reply, cursor and error types; the related leads of trails and of the saved evidence read; and 28 agent settings: `find.{conciseBytes,defaultLimit,firstUses,maxLimit,testedDefinitions,textFallback,textHits,timeLimitMs,useChunks,vectorFallback}`, `related.{callees,callers,candidatesPerName,conciseBytes,locations,maxDeadlineMs,seeds,tests,timeLimitMs,traceDown,traceUp}`, `tools.{detailBytes,liveCheck,liveSampleEvery}` and `tools.roleWeights.{configuration,document,source,test}`. The registry goes from 65 settings to 37. A settings file that names one loads, as for the settings that T03c removed. Pairs of a minimum and a maximum no longer exist, because the last ones are gone. The digest rule does not change.

**Digests**, derived by `scripts/dev/read_vectors.py`: request `a849c1dc9879c75aafc067266afb87fdbc30e4e88e5cb2fbb0544e4569524a14`; state `c032ede60881ee0ca3eedd9558a55b7d3dcbe0cb330b4a3c75a6d4a0f2de26b5`; token `p_01a849c1dc9879c75aafc067266afb87fdc032ede60881ee0ca3eedd9558a55b7d00000004`.

### Row 25: `ref_…`, `verify`, `read --ref` and the outline

Code: `airk-core/src/evidence_reference.rs` and `airk-core/src/evidence_read.rs`.

**The token.** `ref_` and base64url without padding of these bytes:

| Bytes | Content |
|---|---|
| 1 | Version, `01` |
| 16, 16 | Index ID, source root ID |
| 32 | SHA-256 of the whole indexed file |
| text | Path, relative to its root |
| 1 and numbers | Locator: `00` lines (start, end), `01` block, `02` slide, `03` table row (table, row), `04` worksheet row (row, then the sheet as text), `05` mapped region (its JSON as text) |
| 1 or 1 and text | Cells: `00`, or `01` and the range |
| 8 | The first 8 bytes of `framed_digest("airk/evidence-reference/1", <all bytes before>)` |

A number has 7 bits in each byte, the lowest first. A text is its byte length and its UTF-8. One citation has one spelling, and any other spelling is refused. At most 8,192 characters; a citation that needs more has no reference.

- The service stores nothing about a reference. It works after a restart and after a new index run, and it is the same for the same file in a later publication.
- It is no signature, and it grants nothing. The check value finds copying damage. Length, characters, version, check value and form are judged in this order before any folder is asked. Each failure is `reference_invalid`, exit 2, also for an agent. The command line runs the same parser before it looks for a service, and a batch before its first request runs.
- It says nothing about the past: anybody can build one for a place that never existed.
- `ref` stands beside its citation in a search result, a code read, both ends of a relationship and an outline entry. **Document reads and overview claims have no `ref` in 1.10.0.**

**`verify`.** Input `{"ref"}`. Output, keys in order: `ref`, `outcome`, `cause`, `cited` (`at`, `path`), `content_hash`, `location`, `cells`, `moved_to`, `copies`; the optional ones are omitted when absent. `time_ms` and `max_bytes` have their usual rules, and there is no page.

`verify` looks at the file as it is now. **It compares the whole file**, so a change outside the cited lines is `changed` too. The answer always keeps the original place and locator.

| Outcome | When |
|---|---|
| `matched` | The file is at its place with the cited content |
| `changed` | It is there with other content, also when a copy with the old content lies elsewhere |
| `moved` | It is proved gone, and a complete lookup finds that exactly one of the files that the index lists with this content still has it. `moved_to` names it |
| `missing` | It is proved gone, and a complete lookup finds that none of the files that the index lists with this content still has it, or that several do. An owner then gets their number as `copies` |
| `unchecked` | Nothing proves one of the others. `cause` is `not_indexed`, `unreadable` or `search_incomplete` |

**What the lookup covers.** It covers the files that the index holds with the cited content, and each of them is checked live. `verify` does not read every indexed file. So a file that got this content after the last index run is not found. When the freshness of the reply is not `current`, the text forms say that files changed since the last index run were not searched. A listed file that was changed or removed is no copy, and its folder is no longer `current` in this reply.

`unreadable` covers a file or folder that cannot be read, a link on the way, an unfinished walk, and a source root that has no complete scan record or is another directory now. `search_incomplete` covers a lookup that was cut and a folder without an answer. When the worker of the cited folder does not answer, the outcome is `unreadable`. When no worker can start at all, the read ends with the common refusal for that.

**A place that the index does not hold.** AIRK reads no byte of a file there.

| Who asks | Answer |
|---|---|
| An agent whose access covers the whole folder | `unchecked`, `not_indexed`, without a look at the disk. An invented path, a removed file, a new file and an ignored file get the same answer, so nobody can probe for `.env` |
| An agent in any other folder | `scoped_read_unavailable` |
| An owner, and something stands there | `unchecked`, `not_indexed` |
| An owner, and nothing stands there | The lookup for the content decides: `moved` or `missing` after a complete lookup, else `unchecked` with `search_incomplete`. After a complete lookup an invented reference is `missing`, which is true |

While the index still holds a file that is gone, everybody who may read it gets `moved` or `missing` after a complete lookup, else `unchecked` with `search_incomplete`.

**Changes to row 16: `ReadInput`.** Keys in order: `folder`, `path`, `ref`, `outline`, `lines`, then as before. Exactly one of `path` and `ref` is present.

- `ref` takes no `folder`, passage selector or `outline`. The cited passage is delivered while the index holds the cited content at the cited place. The original end line stays the end of the request, also for `truncated`.
- `outline` takes no passage selector and no `detail`. Its output is `{"kind":"outline"}` with `at`, `path`, `language`, `revision`, `content_hash`, `entries`, `total` and `verification`. An entry has `level`, `kind`, `name`, `citation` and `ref`. A code file gives its definitions, nested by their spans, and a document its headings, slides, tables and sheets. A page has up to 100 entries and common `p_` tokens, whose state binds `airk.evidence.outline/1`. At most 8,192 entries. A file without any gives an exact total of zero.
- A code read has `ref` after its citation, and a search result after its citation.

| Code | When | An agent receives |
|---|---|---|
| `reference_invalid` | The text is no reference | the same code |
| `reference_changed` | The index holds other content at the cited place. The guidance names `airk verify` | the same code |
| `reference_not_found` | The selection has no such place | `scoped_read_unavailable` |

Access is checked before anything is looked up and again at delivery, for `read` and `verify` alike.

**Digests** of an outline page, derived by `scripts/dev/read_vectors.py`: request `7395b4c531eb733896f32ff6075ac36e93745b2bff2623ff9d5c01f02ec6bba4`; state `3646e0b69942e4d78910362ee70ff9ad8eb4daf20970f3cd395a893c35516e5b`; token `p_017395b4c531eb733896f32ff6075ac36e3646e0b69942e4d78910362ee70ff9ad00000080`. The same script derives the 12 references that the Rust tests compare.

## S0 as written

S0 adds only closed types that at least two later slices use:

| Module | Types | Slices |
|---|---|---|
| `location_selection.rs` | `Location`, `LocationMode`, `LocationArm`, `LocationSet`, `LocationSelector`, `LocationInclude`, `LocationRequest` | T06b, T06c, T07, T08, T09a, T11 |
| `repository_boundaries.rs` | `RepositoryEvidence`, `RepositoryBoundary`, `BoundaryGapReason`, `BoundaryGap`, `BoundaryLimit`, `SourceBoundaries` | T06b, T06c, T07, T09a |
| `result_page.rs` | `MatchMode`, `HitKind`, `ResultCategory`, `ResultFilters`, `ResultOrder`, `ResultTotal`, page sizes | T07, T08, T09a, T11 |
| `evidence_report.rs` | `CoverageState`, `CoverageGap`, `SelectedMember`, `ReadStatus`, `EvidenceCitation` | T07, T08, T09a, T11 |
| `project_profile.rs` | `ProfileFocus`, `RelationshipFocus`, `SubjectKind`, `Subject`, `ClaimBasis`, `RuleRef`, `Property`, `Relation`, `RelationTarget`, `Statement`, `ClaimGap`, `Claim` | T08, T09a, T09b, T11 |

- The modules have no public function. Validation runs when a value is decoded, so an invalid value cannot enter from a transport. Code that builds a value in Rust must follow the documented rules itself, because decoding does not check it.
- An absent inclusion list means the base. A supplied empty or null list is refused.
- `coverage` must agree with its gaps. Gaps are distinct and at most 256, so `restricted` appears at most once. A `restricted` gap with any other field is refused.
- `scope` must be `folder:<name>`, `group:<name>` or `selection`. A bare name, another kind or a long prefix is refused.
- `StrictLocator` and `original_locator` are the only new items that another module uses for decoding. Both are private to the crate.
- The fixtures are hand-written and separate from the I2, I3 and other compatibility goldens. S0 registers nothing with a schema generator.
- Left out on purpose: freshness, the root witness, policy, stored group rules, the read envelope, the effective scope, the token, references and the CLI envelope. Each belongs to the slice that records its contract. The envelope has one parallel writer, T08, so it needs no shared step.

## Points for later slices

None of these blocks S0, T06b or T06c.

1. T07 measures the depth of 512 and the cost of selected-evidence ranking on a large folder.
2. `MAX_SET_LOCATIONS` is 1,024. It covers 32 folders with 17 roots each. T07 refuses a larger result instead of trimming it.
3. T06a documents the native identity fields and platform limits in its receipt. T06c carries those same limits into `RootWitness` and the approval comparison. Where creation time is missing, document the possibility of file ID reuse.
4. T12 decides whether saved recipes remain in Workbench.
