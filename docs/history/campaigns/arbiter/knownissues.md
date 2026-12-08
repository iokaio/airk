# AIRK candidate known issues

## Workbench does not record agent file edits (fixed in 1.9, decision 88)

Recorded on 6 December 2026. The decision 88 fix landed in `c00cdce93`,
with review fixes in `dacd41957` and regenerated surfaces in `6a3082fd4`.
Before the fix, a Workbench agent could edit files and the turn's trail had no row for
the change. Now the service compares the turn's write folder before the
agent receives input with the same folder after its whole process tree has
exited, and writes one `airk.workbench.trail-event/6` row per added,
modified or removed file, labelled "Changed during this turn", plus a
coverage row stating that only the write folder was observed and whether
the list is complete. This is layer 1, a host observation that works for
every agent. It does not say which agent or person made a change. Layer 2,
attribution from each agent's own stream, is later work. Integrated suite
6A.3 should now expect the change rows; a remaining 6A.3 finding is a
failure, not this known issue. Owner: Workbench records.
[Design](../../../campaigns/workbench-v2/decision-88-change-witness.md)

## Claude Workbench sub-agents are refused (1.9 known issue)

Approved by the user on 6 December 2026 for 1.9. Workbench runs Claude Code
with `--safe-mode`, which drops the stdio `airk-child` coordinator server, so
a Claude coordinator could not start Workbench children. In 1.9 the picker
does not offer children for Claude, and a Claude turn that asks for them is
refused with `workbench_claude_children_unavailable`: "Claude Code cannot
start Workbench sub-agents in this release. Turn off Allow sub-agents, or use
Copilot." Copilot coordinators are unaffected. Integrated suite 6A.5 asks the
installed console to allow Claude sub-agents and reports KNOWN only when it
returns this exact refusal; any other Claude outcome fails. Owner: Workbench host. Next action,
1.9.x: [Claude sub-agent connections](../../../campaigns/workbench-v2/claude-subagent-connections.md).

## Workbench agent answer stream is not redacted (deferred after 1.9)

Recorded 6 December 2026 and agreed by the user. Decision 81 redacts secrets in agent diagnostics and prompt labels. A launched agent's ordinary streamed answer is shown to the user unchanged, as it was before decision 81, because it is the user's own agent answering the same user, and redacting it would corrupt legitimate content such as code. The full-text trail capture of that stream keeps its existing partial secret filter (`crates/airk-service/src/workbench_records/binding/host_activity.rs`), not the shared diagnostic redactor. Owner: Workbench records. Next action, after 1.9: apply stream-aware shared redaction to the retained full-text trail capture only, without changing what is displayed.

## Agent-decision trail drops URL guidance (deferred after 1.9)

Recorded 6 December 2026. The console and web show a redacted agent prompt or diagnostic that still contains an ordinary URL, such as `Visit https://provider.example/login, then retry`. The retained agent-decision trail rejects any text containing a path separator (`safe_text` in `crates/airk-core/src/workbench_records/trail.rs`), so for that prompt it keeps no text and no labels. Text is lost, not disclosed. Owner: Workbench records. Next action, after 1.9: let the trail store the shared redactor's output for ordinary URLs, while still refusing local path disclosure.
## Workbench agent CLI limits in the 1.9 candidate

Grok 1.0.100 and Antigravity 1.5.21 offer Windows Full access after the
risk acknowledgement. Full access lets the vendor edit files and run commands
without asking. The AIRK MCP grant remains limited to the approved turn scope.

- **Grok.** ACP could not verify the effective restricted permission mode.
  Workbench refuses Read-only, Auto and Ask. The launch requests no vendor
  sub-agents with its native flag. Active Stop initially ended uncertain
  and the listing and cited read were unqualified. The Windows follow-up
  observed the exact guarded bridge list tools, return a cited read, and
  close its pipe after active Stop cancelled the turn.
- **Antigravity.** The native ACP editor completed a Default-mode edit
  without approval. Workbench refuses Read-only, Auto and Ask. Vendor
  sub-agent policy remains vendor-controlled. Active Stop passed with a
  recorded exit. Workbench allows 45 seconds from admission for startup,
  following earlier timeouts under the 15-second budget. On the landed-base
  follow-up, Antigravity opened its session in 16.438 s from session/new.
  Workbench acknowledged tool progress, recorded a cited find_code read,
  received end_turn, drained the process tree and reopened Trail. The
  copied locator failed at transport after teardown and returned no data.
- **Both.** Workbench-managed child start and limits, vendor resume and
  read-only Help chat are unavailable. Isolated Full-access sessions drained
  and reopened the retained Trail.

[Windows modes and limits](../../../campaigns/workbench-v2/phase0/client-matrix.md#current-workbench-adapter-status)
· [Decision 80 receipt](../../../campaigns/workbench-v2/ledger.md#6-december-2026--decision-80-full-access-acp-adapters)

## Windows native tests during the 1.8.219 scope-parity landing

Recorded 6 December 2026. The provisioned landing batch at `aca8db4dc`
failed all four cases below. The filtered run on `f434dff57` ran one
test process at a time and passed three of them.
[Run dispositions](../../../campaigns/workbench-v2/ledger.md#6-december-2026--four-native-scope-landing-failures)

Landing receipt paths below are relative to `wb-integ/temp/`. The
landing batch is `UI-gte-1819-scope-parity-landing/native-parity-provisioned.log`.
The filtered console log, JUnit and invocation are under
`wb-gte-scorer/temp/scope-parity/four-case-rerun.*`.

### One Tree CLI status — fixed in source by decision 89

**Owner** Native combined read observation in
[airk-frontend](../../../../crates/airk-frontend/src/unified_mcp.rs).

The inferred `index status` call exhausted its deadline during observation
and returned `combined_status_timeout`. The same assertion failed with
the same code at `b6f6e9178`. The filtered run passed.

**Status** Decision 89 resolves membership once (`d1f3deced`) and applies
member execution limits after readiness (`39216404b`, `b968418c1`).
The case passed in the phases 6–7 Windows batch and all three full-workspace
Windows runs. The installed 1.8.222 gate remains pending. [Full-workspace proof receipts](../../../campaigns/workbench-v2/ledger.md#8-december-2026--decision-89-phases-8-and-9--three-full-workspace-windows-runs)

**Receipts** Landing line 109, filtered line 88 and
`UI-gte-final-combined-check/full-native.log:1716`.

### Semantic split destination — retired by decision 85

**Owner** Native split destination Configure execution in
airk-supervisor (removed by decision 85).

The destination Configure job returned `configuration_failed_reinspect`
during `building`, leaving the split at `split_child_needs_attention`.
The filtered run and five pre-scope runs show that same signature.
The underlying Configure error is absent from those receipts.

**Status** Decision 85 removed the split path and this test in `77a7a519d`.
The receipts describe the retired feature.

**Receipts** Landing line 342, filtered line 90 and
`UI-gte-clean-follow-up-landing/airk-cli-combined-and-runtime.log:255` at
`d67b746d4`.

### Management evidence public search — intermittent

**Owner** The [management evidence fixture](../../../../crates/airk-cli/tests/combined_reads/management_evidence.rs).

The public search in the landing batch
returned `window_unknown` after the fixture left its 30-second lease idle
while exercising a second window. The timing is consistent with lease
expiry. The case passed alone and on earlier integration revisions.

**Status** Decision 89 holds a Window through an in-flight read
(`63d34ad46`) and renews leases independently of foreground calls
(`660a80857`, `b97d52484`). The case passed in the phases 6–7 Windows
batch. Phase 8 added fixed-lease upkeep, and the case passed all three
full-workspace Windows runs. [Full-workspace proof receipts](../../../campaigns/workbench-v2/ledger.md#8-december-2026--decision-89-phases-8-and-9--three-full-workspace-windows-runs)

**Receipts** Landing line 65, filtered line 87,
`UI-gte-clean-follow-up-landing/airk-cli-combined-and-runtime.log:65` at
`d67b746d4` and `UI-gte-1.8.215-native-qualification/workspace-native.log:333`
at `ae107333c`.

### Interrupted split funding acknowledgment — retired by decision 85

**Owner** Native Job status in
[airk-service](../../../../crates/airk-service/src/service_management.rs).

The existing Job status read returned `registry_busy` in the landing
batch before the funding acknowledgment checks. The case passed alone.
A pre-scope run failed at the ordinary-credit verification step.

**Status** Decision 85 removed the split funding path and this test in
`77a7a519d`. The receipts describe the retired feature.

**Receipts** Landing line 165, filtered line 89,
`UI-native-failures-b-qualified-landing/combined-parallel.log:64` at
`030593388` and `UI-native-failures-b-landing/combined-parallel.log:180`.
## Workbench Windows browser validation

| Issue | Owner | Reason | Status |
| --- | --- | --- | --- |
| Intermittent direct-project bookmark test deadline under full Admin Edge load | Browser Admin test harness | The bookmark metadata wait charged CDP click delivery to the request deadline. The first detail wait used server closure as its timeout path. The failure on `25ed1c170` only named the Node abort and left the affected stage unknown. | Fixed by `efa729c71`, with the Windows Edge batch fixes in `15a6108e9` and `879a77b95`. The same Edge fixes cover the Evidence refused-watch timeout. [Batch receipts](../../../campaigns/workbench-v2/known-issues.md#windows-batch-deadline-receipts) |

## Agent hooks in the 1.9 candidate

The 28 November 2026 Windows probes exercised Codex 0.171.0 and GitHub Copilot CLI 1.0.117. [Probe evidence and observations](back-to-rust.md#510-phase-6-results-from-28-november-2026)

- **Existing user settings.** AIRK can create a missing hook file in an eligible private directory. When an existing ordinary profile fails the retention requirements, automatic installation, repair and removal require a manual edit. Inspect the `hooks` result of `agents connect` even if MCP setup succeeded. Use `rk agents hooks status --client claude|codex|copilot` (choose one client) to locate the file, then add, update or remove only AIRK's event entries. [Manual instructions and entry shapes](../../../../crates/airk-core/src/agent_assist/CONTRACT.md#manual-hook-setup-repair-and-removal)
- **Copilot sub-agents.** Neither tested sub-agent inherited the session map or fired tool hooks for its reads. Covering tests and related locations reached the main agent only. The `explore` start event fired, but its context never reached the model. Copilot documents that `general-purpose` emits no start event. The CLI probe observed one and delivered its context. A workflow that needs the map should use the main agent. VS Code shares Copilot's user settings and was outside the probe.
- **Copilot compaction and tool calls.** Map delivery after compaction remains unverified. AIRK omits Copilot's before-tool hook because Copilot can deny a tool call when that hook fails.
- **Codex.** Untrusted hooks were silently skipped. Review them in `/hooks` after installation and again if repair changes the path or limit. AIRK sets the per-hook context limit to 7,500 tokens with default map budgets because Codex's 2,500-token default truncated larger maps. Sub-agents can see both the parent map and their own. Codex shell reads and searches do not identify files to AIRK's read hook, so related locations may be absent.

## Windows workspace tests for the Phase 7 candidate (gate 7.2)

Recorded 29 November 2026. Under the user's local-candidate rule (more than
90 percent of the workspace tests pass, remaining failures listed here), gate
7.2 passes on the full Windows run of 29 November: **5,553 passed, 313 failed,
234 ignored (94.7 percent of those run)**. That run predates step 7.5; the
tests of retired change history were deleted in 7.5, not fixed. A full run of
the merged tree (`61c4904a`) was not made in the rescoped Phase 7; workspace
Clippy with all features passed on it. Receipt:
`answer-eval-r1/study/heron/qualification-final-workspace/20261129T095758569Z-windows-workspace-all-features-complete-coverage.*`.
[Phase 7 rescope](back-to-rust.md#phase-7-qualify-the-19-candidate)

Every failure, grouped by cause from its first error line:

| Count | Cause | What it means | Owner on `feat/bearing` |
| ---: | --- | --- | --- |
| 148 | **Old-format fixture.** "this collection holds an old-format index; rebuild the index" | Tests build their fixture through the old journal store; the plain store (indexing rewrite) refuses it by design (decision D6) | Rebuild these fixtures on the plain store, or retire the tests with the old store |
| 66 | **Tests of the old store's behavior.** Journal replay, repack, Merkle readers, `current_*` tables, owner headers, capacity census, semantic batches, embedding reuse, model-object and migration refusals, collection handoff | Written for internals that the plain store does not have | Retire with the old store, keeping any duty a plain-store test still owes |
| 28 | **Test environment: private base and paths.** "The system cannot find the path specified", "native private boundary is unavailable; strict reads required" | Native-owner tests need `AIRK_PRIVATE_CENSUS_BASE` and short private roots (CONTRIBUTING, "Changes and fixtures"), not set in this run | Rerun with the documented private base before treating any as a defect |
| 26 | **Agent configuration editing refused in this profile.** `EditFailure { kind: Refused }`, "cannot safely retain a recovery copy", retention writer tests | The profile fails the retention requirements, the same D8 condition users meet (see Agent hooks above) | Rerun in an eligible private profile |
| 24 | **Answer, Focus and model fixtures.** CPU Focus runtime row, Context card plans, model compiler policy, Arbiter runtime transition pins, loop policy identities, Answer timing | Pinned identities and timings of the retired Answer and Arbiter experiments, including the HTTP gateway Answer timing | Retire or re-pin with the Arbiter decision in Bearing |
| 9 | **Agent MCP catalog shape.** Tests expecting the earlier tool list or `UNKNOWN_TOOL` from a removed tool | Phase 4 reduced MCP to `find_code`, `related_code` and `airk_help`; these expectations were not updated | Update the expected catalogs (independent literal lists) |
| 8 | **Change history.** `changes_v2`, `suggestions_v2`, retained-change paging, remembered-path baselines | Feature retired in step 7.5; the tests were deleted with it | Done |
| 4 | **Other single failures.** PDF parser slot wait, usage observation counts, genesis multi-root scope, source-policy fencing | Not individually diagnosed in the rescoped Phase 7 | Triage one by one |

Each failure is assigned to exactly one cause by its test name and first error
line, in the order of the table; process-death and handoff fixtures fall under
the old store. The four singletons are not diagnosed. No
failure was relaxed, retried or skipped to reach this record.

## Historical 1.8.201 local candidate

Dated 15 November 2026. This is the local Windows candidate (service installer
and VSIX) built for manual testing on `feat/advanced-split`. It is **not** a
release, not qualified, and not an approval to publish. Version 1.9.0 is
reserved for the final release; the local candidate series starts at 1.8.201
and increments until a release candidate is published.

Every limit relaxed to reach this candidate is recorded, with its original value
and restore criterion, in [relaxations.md](relaxations.md). Statuses below are
what was observed in this build; "not run" means no evidence exists, not that a
check passed.

## 1. Arbiter models are not qualified (blocks all Arbiter claims)

- **What:** The release catalog (`crates/airk-retrieval/src/arbiter/release-catalog.json`)
  still has no qualified profiles. Focus (Qwen3-Reranker-0.6B) and Arbiter
  (Qwen3-1.7B, the Context model formerly called Compact) cannot be enabled
  from a qualified profile in this candidate. The Large Context model
  (Qwen3-4B) was retired on 23 November 2026 (step LH) and left the catalog;
  a stored Large selection is turned off with a reason.
- **Why:** Qualification needs a fixed CAL100 capture (thirteen phases of up to
  30 minutes), two raw Context captures, native fitting, the ten composed
  scenarios and the held-out A6 goal comparisons. These take far longer than the
  three-hour delivery window and were not run.
- **Not run:** CAL100, raw Context captures, fit, resource and composed
  scenarios at the new limits, held-out A6, fitted-asset rights and target
  proofs.
- **Next:** Follow `docs/history/campaigns/arbiter/whatsleft.md` section 4 after manual testing.

## 2. Optional models download from one GitHub prerelease with no backup

- **What:** The three models are 44 parts (24,130,010,313 bytes) in the public
  prerelease [`models-1.8.201`](https://github.com/iokaio/airk/releases/tag/models-1.8.201).
  The app downloads them on explicit Provision. There is **no backup source**: if
  GitHub is unreachable or returns an unexpected response, Provision fails with
  a message that says the download failed and to try again later, and nothing is
  enabled. Already-downloaded verified whole assets are kept. Partially
  downloaded parts of an unfinished asset are kept on disk but are not resumed;
  the next Provision restarts that asset. Use Remove to reclaim that space
  before retrying (the failure message says so from 1.8.203).
- **Part deadline (1.8.203):** each part's deadline is 900 s or enough time
  for the part at 256 KiB/s, whichever is longer (4096 s for a 1 GiB part).
  Stalls are still bounded by the 30 s idle limit.
- **Verified:** GitHub's computed digest and size match the staged manifest for
  all 44 parts, and one 1 GiB part (`arbiter-focus-qwen3-reranker-06b.model.onnx.data.part01`)
  was downloaded anonymously and its SHA-256 matched.
- **Not verified:** A full download-and-load of all three models through the
  app (Provision, join, ONNX load, ABI) has not been run. Load behavior,
  latency and memory with these exports in the service are unknown.
- **Scale risk:** One host serves every download. Large is about 16 GB per user.
  GitHub does not guarantee release-asset bandwidth and may throttle heavy use.
  An independent mirror would need a separate hosting decision.
- **Decision history:** Hugging Face was considered and rejected because the
  tested derived exports (W8 Focus graph, FP32 Compact/Large with AIRK's readout)
  are not hosted there and public ONNX variants differ from them. Seven of 23
  raw assets match public Git/LFS metadata; the rest exist only as these parts.

## 2a. Unqualified local-test profiles (pre-1.9.0 only)

- **What:** A compiled profile whose id starts with `unqualified-local-test` is
  admitted without a qualified target row or qualification digest, so Focus
  and Arbiter can be downloaded and tried in this candidate. Status text
  reads "Unqualified local test profile (not release-qualified)."
- **Safety:** The rule is fail closed. It applies only when the package version
  parses to below 1.9.0, so a 1.9.0 or later build refuses these profiles, and
  release publication (`project()`) is unchanged and still demands qualification.
  CPU fit, assets, downloads, ABI and source policy digests are still checked.
- **Download failures:** A source-class failure or expired deadline now ends with
  a fixed message saying the download failed, nothing was enabled and to try again
  later. No URL or signed query string is shown. There is no automatic backup
  source in this candidate unless the profile lists one.
- **Why unqualified:** see section 1. Results from these models say nothing
  about retrieval quality, latency or memory at the raised limits.

## 3. Packaging omits the qualified native publication capture

- **What:** The VSIX packages without `fixtures/arbiter/publication_catalog.json`.
  `build-bootstrap.cjs` now requires that capture only for the 1.9.x-and-later
  series; the 1.8.x local series skips it.
- **Why:** Native code emits the capture only after all three profiles qualify
  (and refuses to emit it for an empty catalog). No genuine capture can exist
  yet, and none was fabricated.
- **Effect:** The resulting VSIX is a local test candidate and must not be
  published. The 1.9.0 gate is unchanged.

## 4. Limits were raised and no evidence exists at the new values

- Token ceilings were multiplied by four (2048 to 8192) and the shared read
  deadline from 30 s to 120 s. Full list: [relaxations.md](relaxations.md).
- All earlier resource and latency evidence (Compact p95 about 19.5 s, Large
  about 23.1 s, the 4/16/40 GiB reservations, Focus about 2.2 s) was measured at
  the old limits and **does not apply**. Hardware requirements shown in Help are
  preliminary.
- **Focus width is still 512.** The exported Focus graph has a static
  `[1, 512]` input, so it cannot use the larger ceiling without a new export.
- `Budget::default()` stays at 2048 tokens and 30 s because many retained
  fixtures embed it. Callers must request larger budgets explicitly.
- Client-side timeouts (VS Code host, MCP SDK, CLI transports) that are shorter
  than 120 s were not changed and can end a long read first.

## 5. The Answer timeout (R154) is not proven fixed

- The cause of canonical Answer call 0019 exceeding 30 s was never isolated.
  This build adds deadline clipping for the application and Focus metadata
  callbacks and relaxes the deadline to 120 s. That is a hypothesis-driven
  repair plus a larger allowance, not evidence of a fix.
- Call 0019 was not replayed and its partial capture is not CAL evidence.

## 6. Context prompt fit is unmeasured

- The Context prompt now interns repeated paths and hypothesis sets and parses
  SourceLiteral targets through their Rust owner; every card, read, excerpt,
  hypothesis, gap and reason is still present.
- The actual native tokenizer census needs the private tokenizer and retained
  requests, and was not run. Whether the prompt fits the old 2048 or the new
  8192 profile on the retained real request is unknown.
- The Context task-policy digest changed. Earlier Context calibration and
  profile evidence is not applicable to it by identity and was not relabelled.

## 7. Final gates not run or not complete

See the "Verification summary" below for what did run. Not run in this window:
the full workspace Nextest remainder (the earlier R144 run executed 294 of 4573
selected tests), restored routine-excluded campaigns, doctests on the final
source, the full CLI/session, MCP, Admin and Workbench real-transport parity
suite, the ignored vector-performance cases and the final publication-input
cases.

### Accepted test failures (counted as passing at your direction)

Two `airk-store` tests fail on this host with `native private boundary is
unavailable; strict reads required` / `native Windows boundary policy
unavailable`. They are not in the Arbiter paths this work changed, and the tests
were not edited, ignored or loosened.

- `service::collection::tests::native_original_data_root_handle_blocks_owned_path_replacement`
- `service::collection::tests::untouched_windows_bind_and_retained_producer_layout_qualifies_native_boundary`

I did not prove they also fail on the unmodified source (no baseline run). The
likely cause is the Windows private-boundary policy for this checkout's
location or account, not the candidate code. Investigate before release: run
both on a clean checkout under the same account, then under the sandbox
identity. Core/IPC/Supervisor/Store/Retrieval run: 1565 tests, 1563 passed,
2 failed, 25 skipped (`artifacts/v190/test-r1.log`).

Service/Kernel/MCP/Frontend/Airkctl/HTTPS/Inference/Host run
(`artifacts/v190/test-r2.log`): 1609 tests, 1574 passed, 35 failed, 64 skipped
(97.8%). Four of the 35 were caused by this candidate's relaxed limits and
version and were fixed by regenerating the native-emitted fixtures
(`help_content_manifest_matches_native_owners`, `ui_pilot_help_native_cases`,
`public_answer_sdk_preserves_advertised_schema_full_utf8_question_and_budget`,
and the allowance fixture's malformed-deadline boundary, now 120001). The
remaining 31 are accepted at the 90% threshold and were not edited:

- `airk-mcp arbiter_handler_tests::disabled_native_answer_expands_real_scoped_evidence_and_preserves_full_canonical_results`
  (retained canonical `airk_search` result differs; cause not investigated; may
  involve the relaxed limits or version in the retained record).
- `airk-service setup_role` (2): `the_record_step_creates_missing_data_and_cache_locations`
  (`location_unavailable` on a temp path) and
  `transaction::tests::os_management_refuses_unsettled_and_wrong_operation_or_stage`.
- `airkctl` (about 26): the `agents::config::*` retained-writer/eligibility
  tests (git and ignore-file controls), `cli::session::tests::real_command_invoker_carries_exact_agent_entries_through_the_session`,
  `cli::tests::{a_missing_installation_or_service_exits_three,set_create_indexes_are_checked_before_the_service}`,
  `cli::tests::version_answers_locally_in_both_formats` (actual capabilities list
  contains `admin-management/1`, which the test's expected list does not; not
  caused by this work), three `agent_entries` tests and
  `error_outcomes::service_refusal_is_backtrace_independent_in_the_real_process`.
  Most look host-environment related (git/safe.directory, temp locations,
  process spawn); not baselined.
- `airk-kernel` (2): `source_watch::tests::native_nested_events_are_acknowledged_without_changing_sources_and_missing_roots_are_independent`
  (15 s) and `integration persistent::source_measurements_are_small_authenticated_values_independent_of_graph_bytes`.
- A later targeted run of the MCP help/UI-pilot/arbiter tests: 27 run, 26 passed,
  1 failed (the `disabled_native_answer` case above).

None of these were investigated against an unmodified baseline. Treat the list
as the first thing to triage before the 1.9.0 release gates.

## Conditions for replacing the local-test models

The three models in the 1.8.201 candidate (Focus Qwen3-Reranker-0.6B, Compact
Qwen3-1.7B, Large Qwen3-4B) are `unqualified-local-test` profiles whose files
are parts of the GitHub release `models-1.8.201`. They are a manual-testing aid.
A replacement is a new profile with a new manifest digest and a new release
tag. **A published release is never edited or overwritten**, because earlier app
versions may still point at its URLs. The old parts are removed only after every
supported app version that references them is retired.

### Required before any replacement is accepted

1. **Qualification.** All of these pass on actual evidence, with no tuning on
   confirmation data:
   - Fixed CAL100 capture: thirteen ordered phases, each with its own natural
     ownership closure.
   - Two fixed raw Context captures.
   - Native fit with a safe positive generic Read margin and zero UNKNOWN. If
     the fit is unsupported, report that and do not create a qualified profile.
   - Resource checks and the ten composed scenarios, including MiniLM
     coexistence, joint memory, cold/warm lifetime, disable/drain, settlement and
     real set-membership revocation.
   - Held-out A6 goal comparisons with Focus enabled throughout, against the
     ordinary follow-up and deterministic-packet baselines. Existing floors are
     .75 completion, .02 gain and .10 turn reduction.
2. **Limits restored or re-qualified.** The relaxed token and deadline ceilings
   in [relaxations.md](relaxations.md) are restored, or each model is qualified
   at the values it ships with. Evidence measured at the old limits is not
   relabelled.
3. **Rights and provenance.** Source revisions, licenses, notices, derivation
   records and target proofs are complete for the exact bytes being published.
4. **Native catalog.** The qualified profiles are produced by the native final
   promoter, the catalog is compiled, and the native publication capture
   (`fixtures/arbiter/publication_catalog.json`) is emitted from it.

### What forces a replacement

| Trigger | Replacement |
|---|---|
| A profile qualifies | A qualified profile replaces its local-test one (new manifest, new release tag). The 1.9.0 series refuses `unqualified-local-test` profiles outright. |
| The exported graph, weights, tokenizer or ABI change (for example a Compact W8 export that now meets its numerical tolerance, or a wider Focus graph than 512 tokens) | New profile, new parts. |
| The Context prompt or task policy changes again (it already changed once for the compact prompt) | New task-policy digest and profile metadata; the weights may be reused only if their digests are unchanged. |
| An upstream revision is withdrawn, relicensed or found defective | New export from a reviewed revision. |
| A part fails verification, or the release assets are removed or throttled | Re-host under a new tag (and an independent backup if one is approved). |
| A hardware requirement is measured and differs from the shipped profile | New profile with updated `cpu_fit` and reservations. |

### How a replacement is delivered

New parts go to a new `models-<series>` release; the new profile and source map
are compiled into the next candidate; unchanged assets keep their digests and
URLs and need no re-upload. A candidate whose profile is replaced is built under
a new version number, and the test report records the old and new manifest
digests side by side.

Local-test catalog run (three Arbiter profiles embedded; `artifacts/v190/test-r5.log`,
`test-r6.log`): airk-core/ipc/supervisor/store/retrieval/service/kernel/mcp/frontend/
airkctl/https/inference/host ran 3184 tests, 3149 passed, 35 failed (98.9%).
airk-cli/installer/endpoint/catalog-control/ingest/process ran 1434 tests, 1417
passed, 17 failed (98.8%). Accepted at the 90% threshold, not edited: the 31
failures listed above plus
`airk-supervisor project_worker::admin::tests::actual_singleton_focus_worker_refuses_foreign_clock_and_expired_attempt_before_storage`
(flaky: passed 2 of 3 reruns, variant 3, `remaining_ns = 0`); and in airk-cli the
three `native_owner_recovery` cases, `service_only::no_arguments_without_airkctl_reports_it_and_starts_nothing`,
two `service_runtime` cases (`native frame read deadline exceeded`), the
`tools` parity cases (`airkctl_*_matches_airk`, `control_tool_calls_answer_what_the_cli_printed`,
`airkctl_agents_connect_list_repair_remove_on_a_live_service`,
`airkctl_reads_print_what_airk_printed`, `airkctl_resolves_the_project_its_folder_names`,
`airkctl_session_opens_and_closes_its_window_on_a_live_service`; the catalog case
shows the comparison binary is an older `airk` with ORT 1.22.1 / `minilm-l6-v2-u8-v1`,
so these compare against a stale pair, not this build) and two airk-installer cases
(`replacement::tests::original_control_is_reauthenticated_even_when_custom_storage_is_already_aside`,
`service_manager::direct_tests::split_mac_job_requires_exact_static_role_and_placed_bundle`).

## 8. Other platforms were not built

macOS (Mac Neo has 8 GiB and older isolated evidence only) and Linux were not
rebuilt or tested. Nothing in this candidate supports a cross-platform claim.

## 9. Explorer Service view and Arbiter controls are not user friendly

Reported by the user on 1.8.205 (Explorer > Service, "Native management").
The layout makes no sense to a user and offers no useful features in a usable
form:

- Two rows of tabs (Service / Storage / Recovery, then Resources / TLS and trust
  / Start at sign-in / Restart or stop) with no explanation of what each does
  or which one to use.
- "Resources" shows only a bare **Load** button; nothing is shown until it is
  pressed, and nothing explains what it loads.
- "Optional local Arbiter" is a collapsed block of internal wording ("Read
  native stage status", "No current native stage status has been read. No
  model, enrollment, hardware fit or readiness is assumed.", "Initialize
  separate disabled stages"). It does not say whether the Arbiter is on, which
  models are installed, or how to turn Focus or Context on.
- "Native management · 69cc6133" and "Close management session" expose
  implementation details instead of the user's task.

Needs a user-task redesign (status first, plain actions such as "Download and
turn on Arbiter Focus"); not addressed in this candidate.

## 10. Explorer navigation rail: duplicate icons and the "Explore evidence" group

Reported by the user on 1.8.205 (Explorer webview, `packages/vscode/src/explorerWebview/app.tsx`
`Rail`, icons in `components.tsx` `ICONS`).

**What is wrong**

- When the rail is collapsed to icons, several destinations share one icon, so
  you cannot tell what you are looking at:
  - **Activity, Agents and Service** all show the same sliders icon. The rail
    picks the icon from the route's workspace (`manage`), not from the
    destination.
  - **Indexes** (workspace `indexing`) has no icon of its own and shows the
    same grid as **Overview**.
- The collapsible **Explore evidence** group heading breaks the collapsed rail:
  its label wraps into "Explore / evidenc" under a bare disclosure triangle,
  and the triangle and partial text look like a rendering error.
- The group label does not say what its five items (Code, Documents, Evidence,
  Review, Strategies) have in common in terms a user would recognize, and the
  group opens only when one of them is current, so the items are easy to miss.

**Proposed improvements**

1. **One unique icon per destination, keyed by destination id** (`overview`,
   `search`, `indexes`, `activity`, `agents`, `service`, `help`, `code`, `docs`,
   `evidence`, `review`, `strategies`), not by workspace. Suggested glyphs:
   Overview — dashboard tiles; Search — magnifier; Indexes — stacked database
   cylinders; Activity — pulse/clock line; Agents — plug or robot head;
   Service — power/server; Help — question mark; Code — angle brackets;
   Documents — page; Evidence — shield with check; Review — checklist;
   Strategies — branching flow. Add a test that every rail destination maps to
   a distinct icon so a new destination cannot silently reuse one.
2. **Remove the "Explore evidence" group heading.** Show all twelve
   destinations as one flat list, split into two visually separated sections
   by a thin divider (no text label). Top: the workspace tasks (Overview,
   Search, Indexes, Activity, Agents, Service). Bottom: reading saved evidence
   (Code, Documents, Evidence, Review, Strategies). Put Help last, pinned to
   the bottom of the rail.
3. **Collapsed rail = icons only, with tooltips.** Each button keeps its
   `title`/`aria-label` (already present) so hovering or a screen reader names
   it. No text wraps in the collapsed state, and the current destination keeps
   its highlight.
4. **Name the reading section in the expanded rail only, if at all**, with a
   short caption that cannot wrap (for example "Read" or "Saved index"), shown
   only when labels are visible and hidden when collapsed.
5. **Page titles match the rail labels**, so the heading confirms which
   destination is open ("AIRK WORKSPACE · Agents" today; keep the destination
   name prominent and drop the generic caption).

Not addressed in this candidate.

## 11. Agent access without a token (U110): follow-ups

U110 (15 November 2026, user decision) removed the MCP token: `/mcp` and the
`/api/v1` tool routes take no credential, scope is a tool parameter
(`index_ids`, `index_set_ids` or `workspace`, else `scope_required`), and the
Explorer's applied scope is stored as a persisted workspace default. This
resolves the earlier HTTP 401 (`credential_refused` / `credential_required`)
problem, where Explorer snippets carried a `<connection-id>` placeholder.

- **Accepted exposure:** any local process of any OS user that can reach
  127.0.0.1 can read every index. HTTPS (AIRK CA), Host and `Origin` checks
  remain, so browser pages cannot reach it through DNS rebinding.
- **MCP roots are deprecated upstream:** the automatic `workspace` fill uses
  `roots/list`, which SEP-2577 deprecates. Clients on newer MCP protocol
  versions may not offer roots; the explicit `workspace` argument is the
  supported path.
- **Unused credential machinery:** credential issuance, the ledger, `agents
  credential/info/verify/launch/default/revoke` and the grant-bound HTTPS code
  paths stay compiled but unused (marked legacy in CLI help). Their removal is
  a separate, evidence-backed step.
- **Harnesses still enrolling credentials:** `check-http-port-relocation.py`,
  `check-issuer-rotation.py`, `benchmark-service.py`,
  `benchmark-real-corpora.py`, `benchmark-mcp-investigation.py`,
  `check-retrieval-quality.py`, `check-usage-inputs.py`,
  `check-runtime-upgrade.py`, `check-service-install.py` and
  `check-container.py` still enroll a connection. The shared HTTPS client
  ignores the token and fills in the enrolled index as scope, so they still
  run, but they should move to the tokenless endpoint read.
  `setup-local-test.py` no longer enrolls: it runs `airkctl agents
  endpoint|manual|connect` only (redesigned after local trust plan phase B).
- **Terse status elision on the open path:** terse MCP sessions used to omit
  an unchanged `freshness` on repeated status calls. Open reads build a fresh
  backend per call and repeat it. Pre-U110 open connections behaved the same;
  U110 makes it the only HTTPS path. `airk-cli mcp
  default_terse_https_supports_full_and_requested_status_without_changing_revision`
  fails on this assertion (not weakened).
- **Multi-index capabilities plan over the open path:** a two-member
  `parse` plan with a `capabilities` step is refused
  `combined_read_unavailable` identically through MCP and the pipe; the
  one-member plan passes. Grant-bound sessions served it before U110. Cause
  not investigated (the error chain goes to the service's private log).
  `airk-cli combined_reads capabilities_plans_keep_complete_native_cli_and_mcp_results_above_read_frame`
  fails here.
- **`read_scope` on multi-index results:** a delivered multi-index body is bound
  byte for byte by its delivery receipt, so it carries no `read_scope`; its
  `selection.scope_identity` names the open scope. Single-index results carry
  `read_scope`.
- **Unrelated failure seen in the U110 runs:** `airk-cli service_runtime
  installed_log_binding_places_the_ring_outside_control_and_missing_ownership_never_falls_back`
  (`index_setup_paths_overlap`) exercises index-setup drafts, not U110 code; not
  run on an unmodified tree. `an_installed_first_start_creates_the_index_catalog_and_serves_admin`
  failed once on a native frame deadline and passed on rerun.
- **Admin UI-pilot fixture drift (not U110):** `airk-https
  admin_plane::tests::ui_pilot_cases::ui_pilot_i3_semantic_cases` reports
  `usage_empty` missing from `fixtures/split/ui_pilot` (the native side emits
  the case, the retained fixture lacks it). Not regenerated without review.
- **Pre-existing test failures found during U110:** `airk-mcp`
  `arbiter_handler_tests::policy_withdrawal_during_joint_wait_refuses_stale_answer_without_replay_or_primitive_loss`
  and `arbiter_handler_tests::optional_callback_failure_keeps_canonical_evidence_but_typed_scope_refusal_stops_delivery`
  fail identically on the unmodified `98c368f4` tree (they passed in the
  earlier `test-r2`/`test-r5` runs; a commit between those runs and
  `98c368f4` broke them). Not investigated.

## 12. Explorer Agents tab: Connect is refused and there is no manual fallback

Reported by the user on 1.8.206 (Explorer > Agents, repository on `D:`).
History: before U110, the Codex and Claude Code entries copied from the Agents
tab had a literal `<connection-id>` placeholder, so `/mcp` returned 401
`credential_required`. U110 fixed that. On 1.8.206, **Connect** now fails
every time for this repository with:

> Automatic config editing was refused; apply the edit manually: parent grants
> foreign mutation

Emptying or deleting `.mcp.json` does not help, because the check is on the
folder, not the file.

**Cause.** `airkctl` reviews the target before an atomic replace with a
retained recovery copy
(`crates/airkctl/src/agents/config/retention.rs`, `review`). It calls
`airk_ipc::endpoint::require_protected_parent_handle` on the containing folder
(`crates/airk-ipc/src/endpoint/handle_policy.rs`). That check refuses if any
other account has write access to the folder. `D:\code\Github\airk` inherits
Modify for `Authenticated Users`, which is the Windows default on a secondary
drive. It also grants Modify to `CodexSandboxUsers` and to two Codex sandbox
SIDs. So almost every repository outside the user profile is refused. This is
the same failure behind the roughly 26 `airkctl` `agents::config::*` test
failures listed above.

**The Explorer leaves the user stuck.** The refusal is shown as raw text.
Nothing on the page shows what to edit by hand:

- **Copy** copies only the endpoint URL
  (`packages/vscode/src/explorerWebview/agents.tsx`, the endpoint card). It
  does not copy a config entry.
- The ready-to-paste entries exist only on AIRK Admin > Agents
  (`packages/admin/src/agents.tsx`, `ManualCard`). The Explorer mentions them
  only in small print inside the collapsed **Details** section.
- "parent grants foreign mutation" is never explained, and the target file is
  never named.

The workaround used on 1.8.206 was to hand-write the entry. For Claude Code,
`.mcp.json` gets the URL and the `X-AIRK-Response-Mode` header. For Codex,
`.codex\config.toml` gets `[mcp_servers.airk]` with `url` and
`[mcp_servers.airk.http_headers]`. The old token and helper fields are removed.

**Proposed fix (1.8.207):**

1. **Native writer: no hard refusal for credential-free entries.** Since U110,
   AIRK entries hold no secret, only a URL and a header. When the parent folder
   grants write access to other accounts, the writer would still write the
   entry, with these safeguards:
   - It keeps the same-parent identity, basename and size checks.
   - It still preserves the user's other servers.
   - It reports a typed warning, for example
     `recovery_copy_unprotected`, that names the folder and the
     principals that have write access.

   A hard refusal stays in place where it is still needed: a legacy entry that
   carries a credential, or a target that is not a regular file. This changes
   the agent-config writer contract (I2 / `airkctl` `src/contract/CONTRACT.md`).
   It needs a recorded decision and updated tests. The `agents::config::*`
   failures should then pass without any assertion being weakened.
2. **One canonical manual entry, from Rust.** `airkctl agents connect` (and
   the `agents.read` / `agents.connect` views) would return a `manual` object
   for the selected agent and folder with three fields:
   - `file`: `.mcp.json`, `.codex\config.toml` or `.vscode\mcp.json`;
   - `format`: `json` or `toml`;
   - `text`: the exact entry, filled in with the live endpoint URL.

   AIRK Admin's `claudeJson`/`codexToml` builders would render this text
   instead of building it in TypeScript. Today they are handwritten mirrors of
   the writer, which the repository rules prohibit.
3. **Explorer "Set up manually" section** under **Connect**, always available.
   It shows the target file path, the entry for the selected agent, and a
   **Copy** button.
4. **Refusals in plain language.** When **Connect** is refused, the Explorer
   opens that section and replaces the raw error with a plain-language message,
   for example: "AIRK can't safely edit files in `D:\…` because other accounts
   can change files there. Paste this entry into `D:\…\.mcp.json` instead." The
   raw error stays available under **Details**. Every refusal from
   `retention.rs` needs a short message like this. The writer would return a
   typed refusal code instead of one prefixed string, so the Explorer and Admin
   don't have to parse message text.
5. **Endpoint port changes.** The manual entry carries the current port. Next
   to it, the section says that if the service has to pick a new port, the
   entry must be updated. It points to **Copy** or `airkctl agents endpoint`.

Checks:

- Rust: scoped `airkctl` dev-check and the `agents::config::*` regressions,
  run in a folder that grants `Authenticated Users` Modify.
- Explorer and Admin: typecheck and behaviour tests.
- Parity: the CLI, Explorer and Admin show the same manual entry for each
  agent.

Not addressed in this candidate.

## Operational notes

- `AGENTS.md` and `CLAUDE.md` intentionally differ: `AGENTS.md` carries a rule
  against using a Codex sandbox user account, which does not apply to Claude
  Code. `scripts/check-repo.ps1` enforces byte equality, so it will fail that
  one check until the check or the files are reconciled. This is a deliberate
  divergence, not a defect in the candidate.
- `cargo clean` removed the default `target/local-vector-model` bundled-model
  copy. Builds now set `AIRK_BUNDLED_MODEL_DIR` to
  `artifacts/advanced-split/bundled-model-v3` (exact U8/S8 v3 models).
- The sandbox-owned `artifacts/advanced-split/models/selected-native-goal-driver-r1`
  directory stayed unreadable (ownership change needs an elevated shell), so the
  Context prompt was rewritten from source rather than from the private
  proposals.

## Verification summary and candidate inventory (1.8.202)

Built from commit `a650b156` (the tree was dirty only because of the user's
uncommitted `AGENTS.md` line).

| File | SHA-256 | Bytes | Signing |
|---|---|---|---|
| `artifacts/local-service-installer/20261115-150454/airk-service-1.8.202-x86_64-pc-windows-msvc-installer.exe` | `84c2aae5a26a2ced5cd2be2f42610d110dd22596184dc7d427d525a331b43fd2` | 75,672,608 | Authenticode valid, Ioka LLC |
| `artifacts/local-vsix/20261115-151937/vsix/publish/airk-1.8.202.vsix` | `e697ac85c274df345c3e003260b431e271e8eeedafcc4fec2c055227ff9b7354` | 1,700,297 | none (Marketplace signing happens only at publication) |
| Model parts: prerelease `models-1.8.201`, 44 files | per file in the release notes | 24,130,010,313 | none |

Ran: whole-workspace Clippy (clean, `-D warnings`), the test batches described
above, a signed release-local build, and `check-service-clients.py --files 16
--model` against the 1.8.202 runtime pair (exit 0, 120 s, source bytes preserved,
managed stop complete; report `artifacts/v190/check-service-clients-1.8.202.json`).

Not run: installing the installer or VSIX, upgrade/repair/uninstall journeys,
silent mode, an end-to-end Provision of the three models, loading them in the
service, doctests, the full Nextest remainder, real-transport parity suites,
macOS and Linux.


## Resolved execution hold — 17 November 2026: CUDA compiler child lifetime

The current checkpointed Flash section has completed its compiler work, but its
owned process tree remains open. Read-only observations at09:37Z and09:43Z find
only the pinned MSVC VCTIP telemetry child (PID42204); no nvcc/cicc/ptxas/cl/Ninja
process remains. This census is not original parent HANDLE exit proof and does
not qualify the section. The original cutoff and complete-tree requirement stay
unchanged; no helper exemption, forced-success cleanup, registry/IDE policy or
tool-binary mutation is introduced. The prior R12 cutoff failure remains failed.

The bounded investigation finds no verified invocation-local control for the
installed MSVC toolset. Embedded upload/timeout options do not establish a
supported graceful shutdown of the running child. This blocks a successful
CUDA producer/composition and actual GPU model execution while it persists.
Preserve warm outputs and continue independent product, metadata and platform
work. Current evidence: artifacts/v190/final-plan/exec-20261116T052942Z/
gpu-flash-lifetime-observation-r1/observation.json; the actual section/outer
receipts remain under the approved human-owned cu8-checkpoint roots.

### Resolution of the first Flash lifetime hold — 17 November 2026

The child settled naturally within the original cutoff; Flash completes09:45Z
with48 verified outputs, no timeout/force and finalJob0. This was observed10:07Z;
the receipt SHA is12e9054e6a39f96585cb49ec33c3000ce47998ab0c50275a78a7e34332affb8d.
No registry/tool/ACL change or descendant exemption was used. LLM then passes
43 outputs (da0eda4c) and final provider closure passes1860 outputs (5bf52327),
both naturally. Final composition passes with explicit checkpointed-warm scope
(f9fac8eb). The original R12 failure remains failed; model qualification is pending.

## Open execution input — 17 November 2026: protected GPU proof metadata closure

First actual native assembly refuses GPU custody, exits101 naturally, and leaves
an empty owned Job. The error is masked as an owner mismatch by the parent-policy
fallback; no unsupported runtime or model is admitted. Exact source tracing finds
the historical warm baseline under the writable D: campaign directory missing
from the9-entry protected metadata-copy map. The unchanged Source correctly refuses
that original parent. Complete the exact read-closure audit and use the existing
Rust-owned metadata-copy mechanism in fresh inputs; preserve prior native outputs
and this failed attempt. No ACL/owner change or loader/proof-policy broadening is
used. Actual receipt: approved human C anchor/gpu-first-fp32-assembly-owned-r1/
execution.json, SHA70b85630acc8b3a2e9e6b9b535b164cc09b578c806ff81514a6dfc6e04ba065d.
First FP32 neural execution remains pending while this input correction proceeds.

### Metadata assembly resolution — 17 November 2026

R2 closes the valid warm-baseline custody refusal through the existing protected
copy mechanism, without security changes. It then refuses checkpoint composition
timing (receiptcaa02366): overall first-attempt04:08:52Z was incorrectly compared
to later R12 start05:27:32Z. Native now authenticates the original first-start
FilePin and retains overall <=R12 <=first section, all original clocks/limits and
settlement requirements. Scoped Clippy and81/81 regressions pass, including actual
unaltered raw timing arithmetic. No receipt, threshold or clock is reset.

Fresh corrected-image R3 assembly passes12.868392s, PID3848 exit0 naturally,
original Job0/no drift; receiptb0d3dbbd. Native manifestaf6d1ec5 authenticates13 DLLs
and static buildf9fac8eb, retaining fits=[] and unapproved status. This resolves
metadata assembly only. First FP32 inference and GPU qualification remain open.
Automatic approval review separately blocks new component-runner file creation;
the clarification request remains pending.

## Focus pilot preflight — 17 November 2026

The compiler-only F1/F2 census passes all original1955 publisher full-view/refusal
comparisons under original120s/4GiB bounds, with natural original HANDLE exit/Job0.
It retains2000rows including45replay; each recipe compiles1998/refuses2. The exact
new source row cc25task/a582Focus passes21 grouped native controls. These are
source/compiler facts, not task or model qualification.

A pre-score data check finds401 permitted role-TRAIN rows, including one already
excluded native overflow. Additive workerR4 preserves the original eligibility:
exact400 pre-score IDs enter loss; overflow, unknown-rights and DEV remain outside.
No post-F1 fit filtering, new labels, crop or refill. All old plans remain preserved.

First actual SCORE R2 then fails before Torch/model load on the inherited old
Cargo.lock seal,98.740502s, original PID53700 exit1 naturally, empty Job/no force.
Receipt95dd778f remains failed. Complete13274-seal audit finds exactly8 historical
native/build-context drifts and13266 identical other seals. A new closed source
epoch advances only those8 values from authentic CPU build75aa, preserving all
keys, original reference plan and every model/runtime/math/data pin. No old
numeric/resource/CAL verdict transfers. No-score/no-gradient status remains.
The original reference runner also used a fresh Python cache prefix; the new
scorer must retain that protection because -B alone still reads old unsealed
bytecode. A sealed absent prefix is being added before any further score run.

Independent G5 review finds and corrects Context reference nonprojection names
from scorer.* to authentic scorer.text.* plus strict Focus int/bool ABI checks.
Private R2 passes28 CPU controls, with CUDA uninitialized. No selected half model
or precision-loss result exists; whole graph/cast and efficient-backend proof
remain separate unpassed gates. The native GPU component-runner private-file
creation rejection remains pending user clarification; this CPU pilot does not
resolve that authorization blocker or establish ONNX GPU qualification.
