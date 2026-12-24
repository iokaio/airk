# Known risks after 1.9: test failures that predate the UI redesign

**Update, 11 December 2026:** at `73854c47a`, after the hosted CI fixes, all ten pre-existing failures below pass in the full Windows Nextest run (6,198 of 6,199 passed). These results cover Windows. Use the relevant local WSL and Mac Neo suites for Linux and macOS confirmation.

On 11 December 2026, the owner decided that these failures ship as known risks in 1.9 and are addressed after the release. None was caused by the 1.9 UI redesign. Each one fails the same way at `5aba71367`, the integration base before any UI branch merged.

Evidence: the full local Windows validation of the integrated candidate (`60cfe5db3`), and a rerun of each failing test by name at `5aba71367` and from a short (39-character) checkout of `a1ac311d0`. The receipts are kept outside the repository with the validation run. The classification is summarised in `docs/campaigns/workbench-v2/ui-fix-inventory.md` under "Full local validation".

The release rehearsal ran real-model indexing and retrieval on four hosted pairs. The dated failures and passes below identify the suites that actually ran. [Release evidence](../releases/release-1.9.0.md#publication-2026-12-13)

## Pre-existing failures

| Area | Tests | Observed failure | Likely owner | Risk to users |
| --- | --- | --- | --- | --- |
| Workbench record store | `airk-service` `workbench_records::binding::tests::workbench_binding_scopes_receipts_and_stable_execution_identity`, `workbench_child_receipt_keeps_gaps_under_its_own_turn_and_closes_independently`, and the `workspace_changes::tests` cases `workspace_witness_hasher_waits_for_resource_admission_and_reports_the_budget`, `workspace_witness_labels_a_concurrent_edit_as_changed_during_the_turn`, `workspace_witness_outside_the_project_records_only_coverage` and `workspace_witness_without_a_source_policy_takes_no_baseline` | SQLite error 14 (cannot open) while opening the Workbench record database during bootstrap (`airk-store` `service/workbench_records/database.rs:162`). The failure persists from a short checkout path, so path length is not the cause. | Workbench record-store bootstrap | If this reproduces in a real installation, Workbench could fail to record turns or read records. The installed suite and the manual checklist (items 11 and 59) exercise recording on a real install. |
| Workspace witness coverage | `workspace_witness_closed_during_the_baseline_records_a_missing_settlement`, `workspace_witness_without_drain_records_a_missing_settlement` | Panics at the expected coverage lookup (`workspace_changes/tests.rs:115`). The cause is not yet identified. | Workspace witness fixtures and recording | Change reports for a turn could miss a "missing settlement" note when a witness closes early. |
| Recorder binding | `airk-service` `service_runtime::recording::evidence::tests::retained_refusals_preserve_independently_hashed_scope_escape_and_invalid_arguments` | `RecordingBindingMismatch` at the evidence append (`recording/evidence.rs:855`). | Service recording | Refused tool calls could fail to be recorded with their retained evidence. |
| Storage relocation on Windows | `airk-store` `relocation::tests::plain_relocation_refuses_mixed_storage_with_a_root_only_in_the_retired_head` | Windows OS error 3 (path not found) while persisting the current-storage bootstrap, before the expected mixed-storage refusal (`current/journal.rs:63`, `durability.rs:6`). | Store bootstrap and relocation | Moving AIRK's storage on Windows could fail early instead of with the intended plain refusal. |
| Agent skill roster | `airkctl` `agents::skills::tests::profile_skills_roster_and_shared_readers_match_independent_release_expectations` | At the base, the roster expects `workbench-help` where the release has `help` (`skills/tests.rs:207`). **Resolved before release:** the 1.9 Help contract fix restored the installed skill identifier, and this test passes on the integrated candidate (`f37bc8914`). | Agent skill contract | None after the fix. |

## Timing-sensitive tests to watch

These two passed at the base but failed once in the candidate run. No UI change touches the code they exercise, and the owner has ruled that combined reads have no performance requirement (decision 95). They need deterministic deadlines rather than retries or wider limits.

| Test | Observed failure |
| --- | --- |
| `airk-cli` `combined_reads` `surface_closure::admin_status_observes_a_live_index_without_a_first_publication` | It received `unknown` with `service_starting` after the observation deadline, where it expected `unavailable`. |
| `airk-cli` `combined_reads` `surface_closure::mcp_set_only_reads_its_exact_members` | A member reported a deadline after 1,005 ms on a 966 ms allocation. |

## Environment-dependent tests

These passed once the test environment was provisioned correctly: Python with pywin32 for the console parity tests, and a shorter private fixture path for the Workbench host tests. They are not product risks. They need the provisioning documented, or checked by the tests themselves, so that a local run explains what is missing.

## Plan after 1.9

- **Functional fixture waits and local timing checks.** Convert remaining
  startup, indexing and readiness waits to observe the documented event or
  status under the shared `AIRK_TEST_TIME_SCALE` budget. Move timing assertions
  to a local-only timing group and retain their product deadlines and
  thresholds. [Decision 102](../campaigns/workbench-v2/decisions.md)

Diagnose each pre-existing failure to its root cause on the affected local Windows, WSL or Mac Neo configuration, fix it with a regression test, and remove its row from this file in the same commit. No test is quarantined or loosened to hide these failures. If a test has to be quarantined, it needs an owner, a reason and an expiry, as `AGENTS.md` requires.

## Hosted CI state

Hosted CI had not passed since 3 November 2026 (1.8.7). On 11 December, run `48817691968` on `6e4fc9567` reached the full test steps for the first time in weeks. Results: Linux, 131 failed and 1 timed out of 5,875, mostly fixture registry deadlines; Windows, 47 agent-configuration tests refused a temp parent that other accounts can write to; macOS, 4 failures; the container, one service rpc failure. The pre-release fixes were tracked on `fix/ci-linux` and `fix/ci-final2`.

## Follow-ups from the 1.9 CI fixes

- **Scorer waiting behind heavy indexing.** Indexing can no longer starve the scorer of memory, and the reverse is fixed for the scorer-first order. But heavy indexing that already fills the ordinary budget can still make a later scorer reservation wait (`airk-kernel` `service_resources.rs`, around lines 504–540). That would show as slower scored searches while a large index builds. Add an indexing-first test, and decide on a fair policy. (Copilot review of `20bc478d2`, non-blocker B.)
- **Resident limit after reconfiguration.** `reconfigure()` derives the resident limit from the raised background limit, where `new()` uses the ordinary limit. This predates 1.9. (Non-blocker A.)
- **Linux PDF launch limits.** Add direct unit tests for `launch_limits` and `limit_parser_address_space`. (Non-blocker C.)
- **Windows hosted CI does not run the I4-fixture tests.** On Windows, the tests that start an owned service need the private I4 installed pair, a debug `test-i4-fixture` build with companion clients, and hosted CI does not build it. That covers the `combined_reads` and `pdf_worker` binaries, two `legacy_native` tests and one `native_read_retry` test. They are covered by macOS and Linux CI and by the local Windows full suite. To close this, build the debug `airk.exe` and `i4_console.exe` companions in the Windows job, supply the fixture environment (`AIRK_ISOLATED_FIXTURE_CLIENT`, `AIRK_TEST_I4_AIRKCTL`, `AIRK_TEST_I4_CONSOLE`, a Python with pywin32 and the gte payload), and place the scratch where the `combined_reads` fixture rule accepts it. The hosted account is the elevated built-in Administrator, so the fixture's owner checks need a first hosted run. ([CI guide](../development/ci-and-builds.md#build-matrix), decided with the coordinator on 11 December 2026.)

- Kept-data location matching (`same_retained_locations`, `crates/airk-service/src/setup_role/history.rs`) folds case with `to_lowercase` instead of the canonical comparison in `plan::related`, and has no Windows-specific case-variant test. Copilot follow-up on `f054f79e1`, 12 December 2026; not blocking.
- Windows process audit (`fec6e1a64`): the unit tests cover only the `windows_image_query_incomplete` predicate, not the handle and token glue in `crates/airk-installer/src/legacy_processes.rs`, so hosted CI is the only proof that an elevated Administrator can read SYSTEM process tokens. Add a seam test for a failed token query on an unreadable image. Copilot follow-up, 12 December 2026.
- Setup elevated as a different account than the install owner audits against the elevating account's SID. This predates 1.9; add a CONTRACT note. Copilot follow-up on `fec6e1a64`.
- Hosted Windows CI run 48983094425: `scripts/build-service-runtime.py:364` `os.rename(staging, destination)` failed with WinError 5 (access denied) right after writing the release runtime, probably a transient scanner lock on new files. It passed on the previous run. PR feedback omits the release runtime. The four-target release rehearsal still builds it: add a bounded, logged retry for this one directory rename on Windows if it recurs.
- Enforce configured storage quotas in the plain index writer: reserve and check the logical quota in `plain_writer.rs` `check_space`, as capture does, add a regression test, and run the storage lifecycle regression locally on the affected writer. A hosted quota job needs a new decision. Known issue, owner decision 12 December 2026.
## Linux file cache and memory admission

During the 1.9 Linux release qualification in a container limited to 2 CPUs and 7 GB, more than 5 GB of reclaimable file cache built up. Admin readiness then timed out and the scorer failed to start, until the container's memory accounting was reset. After the reset, the same tests passed 5 of 5. The owner shipped 1.9 with this as a known risk (see [known issues](../campaigns/workbench-v2/known-issues.md)) and judges it a very rare occurrence. It is **not planned for a fix unless users report it**. If it is ever needed:

- **Confirmed by Copilot's review:** `service_resource_observations.rs` `constrained_available()` (around lines 172–212) takes `max - memory.current` for each cgroup level. `memory.current` (v2) and `memory.usage_in_bytes` (v1) include the file cache, so heavy file reading under a container memory limit pushes available memory below the low mark (`service_resources.rs` around lines 576–585). That closes resident and work admission and blocks the optional scorer. A host without a cgroup limit is unaffected.
- **Proposed fix:** compute the working set as kubelet does: `memory.current` minus `inactive_file` from `memory.stat` (v1: `total_inactive_file`), saturating. Keep the existing honest None when `memory.stat` is unreadable.
- If it does, measure available memory the way the kernel does: cgroup `memory.stat` inactive file and `MemAvailable`.
- Add a Linux test that fills the file cache and still admits the scorer and a second worker.

## Installed suite on 1.8.233 (12 December 2026)

The guarded Windows installed suite on signed 1.8.233 recorded 66 passes, 22 failures, 33 cases not reached and one retired selector (13.12). On 1.8.231 it was 43 passes, 41 failures and 38 not reached. Report: `temp/airk-installed-1.8.233/report.md` in the QA worktree; ledger commit `6922afdef` on `qa/installed-1.8.233`.

Changed results. Under the owner's overnight rule for minor failures, these ship in 1.9 as known risks, and none involves data loss or install safety:

| Case | 1.8.231 | 1.8.233 | Classification |
| --- | --- | --- | --- |
| 3.2 | Pass | Fail | Test expectation. A default-path duplicate setup returns the typed refusal `index_name_conflict`, while the case expects `index_setup_already_registered`, which the exact registered path still returns. |
| 4.9 | Pass | Fail | Existing known issue: intermittent `scoped_read_unavailable` under load. |
| 6.10 | Not reached | Fail | Existing known issue: retirement under heavy load returns `catalog_apply_outcome_unknown`, and its receipt later shows the change applied. |
| 6.12 | Not reached | Fail | Same `scoped_read_unavailable` known issue, HTTP 409 on a resumed selector. |
| 6.4, 6.11 | Not reached | Fail | Browser harness timeouts: `selectOption` and a download event. Fixture cleanup was verified. |
| 12.4 | Not reached | Fail | The VS Code test host exited before the driver handshake. |
| 9.1 | Fail | Not reached | Blocked by the Windows uninstall error 32 known issue. |

The remaining failures also failed on 1.8.231: 4.7, 5.7, 5.8, 5.12, 6.5, 6.8, 7.4, 12.8, 13.3, 13.5 and 13.7. The VS Code dialog refusals (13.5 and 13.7) and the Codex inventory (5.7) are harness limits of the private test profile. Owner: Workbench coordinator. Plan: triage each one after 1.9 with the contention method in `CONTRIBUTING.md`.

## Follow-ups from the cross-platform sweep (12 December 2026)

The sweep of the CI failure classes is recorded in the [Workbench ledger](../campaigns/workbench-v2/ledger.md#12-december-2026--cross-platform-sweep-of-the-ci-failure-classes). These items were found there and do not block 1.9. Owner for all of them: Workbench coordinator.

| Item | Evidence | Plan |
| --- | --- | --- |
| The interim Mac login path is only partly ported to the split pair. | The bundle check and the Service Management bridge flag in `crates/airk-installer/src/runtime_macos_login.rs` now accept the split service image. Job scope verification for a registered split job and the complete `runtime login` journey through `scripts/check-macos-direct-runtime.py` were not run. The 1.9 installer uses the separate split login owner in `service_manager.rs`. | Run the journey on a Mac and port what it finds, or retire the interim path for split pairs. |
| Whole-listing manager output on Windows and Linux was not swept. | On macOS, `launchctl print gui/<uid>` returned 107,581 bytes on the Mac Neo, above the 64 KiB cap in `crates/airk-process/src/bounded_command.rs`. The three launchd callers now query one label each. Callers of `schtasks`, `systemctl` or `busctl` that read a whole listing under the same cap were not checked. | Sweep those callers and narrow any query that can overflow. |
| Rust tests outside the nine component crates still pass unresolved temporary folders to native readers. | On the Mac Neo, with the default `/var/folders` `TMPDIR`, `cargo nextest run --workspace --lib` with `local-inference` ran 4,789 tests: 4,741 passed and 48 failed. The failures are in `airk-store` (`service::workbench_records` 28, `service::registry::live_wal` 4, `current::plain_tests` 1), `airk-ipc` (`private_record::rooted_tests` 3), `airk-kernel` (`control_snapshot`, `shared_models`, `scoped_reads`, `source_watch`), `airk-installer` (`uninstall_retires_a_staged_split_install_manifest`), `airkctl` (`workbench::claude`) and three `tokenization` tests. The two error texts seen are `unable to open database file: /var/folders/…` and `NotADirectory`. Hosted canary CI runs none of these; the local Mac qualification before a release PR does. | Give these crates a resolved temporary helper as `airk_host::test_support::tempdir` gives the nine, then rerun on a Mac. |
| The full client qualification covers `related_code` only by its default refusal. | `check-service-clients.py --files 16 --model` runs with default settings and requires the typed `tool_disabled` refusal on MCP and the JSON API. It does not turn the tool on. `airk settings tool related on --expected-revision absent` applied in a private WSL fixture; one earlier attempt on Windows, during a Cargo build, returned `service_transport` with a frame read deadline and was not repeated. The Rust `combined_reads` tests cover the enabled tool. | Add an enabled pass to the script once the settings command is confirmed steady on Windows. |
| `read_work` is advertised to agents with argument variants at the schema root. | Its `inputSchema` has a root `anyOf` (since `1be1f9a34`, 2 December), which `crates/airk-cli/tests/tools.rs` checks. The older harness rule required plain object roots for every assistant-facing tool, because some assistant APIs refuse root combinators. The harness now allows this one tool. | Confirm that each supported agent accepts the schema, or flatten it. |
| Some local harnesses still issue a lifecycle operation without first waiting for accepted work. | The canary scripts and the shared Python fixture now wait (`wait_native_work_settled`). Not changed: the Rust reviewed fixture's teardown Stop (`crates/airk-cli/tests/common/reviewed.rs`). A slow host can get `native_checkpoint_pending` there. | Give it the same wait and run it. |
| Three qualification-only harnesses no longer match 1.9. | In WSL against a 1.9 release pair: `check-retrieval-quality.py` fails because the service refuses its fictional two-dimension model; `check-usage-inputs.py` looks for `current.sqlite3`, which the plain store replaced; `check-storage-lifecycle.py` stops at the known quota defect. They run only when a CI dispatch sets `qualification`. | Rework each before the next qualification dispatch. |
| Product documents that still show retired commands. | `README.md` lines 436 to 470, `docs/product/interfaces/cli-developer-guide.md`, `docs/product/indexing/document-indexing.md`, `local-models.md`, `source-roots.md` and `ingestion-limits.md`, and `docs/architecture/current-index-runtime.md` show `--root … --collection … index`, `tools list --json`, `airk status` or `collections …`. The service help guide `crates/airk-cli/src/help_guide.txt:42` also names `tools list [--json]`. The 1.9 [operations guide](../operations.md) is current. | Rewrite each example against `docs/cli-reference.md`. |
| Most test waits are not scaled yet. | `airk_host::test_support::scaled_wait` has three callers. [Decision 102](../campaigns/workbench-v2/decisions.md) already schedules the remaining fixture waits for after 1.9. | Convert them as that decision says. |
| Agent connect refuses a Linux home behind a link, and no real linked-home host was tested. | 1.9.203 refused a fresh installation when a folder above the home was a root-owned link. Setup, start, repair and uninstall now follow such a [host link](../../crates/airk-process/src/directory/CONTRACT.md). A WSL fixture home spelled through `/var/run -> /run` passed installation, indexing, search, repair and removal. `airk mcp connect claude --preview` still refuses it. No host with a linked `/home` and no login startup under such a home was tested. | Decide whether agent connect and the skill writers follow host links, and test one such host. |

## Known indexing limitation in Trim

AIRK cannot scan a source folder that is itself a Git worktree or submodule
when the folder has an index exclusion.

## Remove the second-copy warning for skills

Owner decision, 24 December 2026, on 1.10.1: remove this warning. "It's scary and serves no purpose."

When a client can read two folders that hold the same AIRK skills, **Agent setup → AIRK skills** shows a
yellow warning with one sentence per skill, such as "Navigate is also in
C:\Users\NAME\.agents\skills\airk-navigate. Copilot CLI does not say which copy it uses." Installing all 11
skills for both Codex and Copilot CLI gives 11 such sentences. Matching copies are harmless, and the warning
names nothing to do.

- **Page:** remove the warning built by `otherCopies` in `packages/admin/src/manage/skills.ts`, with its
  callers and tests.
- **Terminal:** `other_copies` in `crates/airkctl/src/cli/manage/skills.rs` prints the same facts as
  `Second copy` lines. Remove them too, so that both views agree.
- **Testing guide:** remove the sentences about this warning from case 4 of the agent part in
  [the guide](../testing/guide.md#4-install-the-skills).
