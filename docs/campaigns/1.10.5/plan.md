# AIRK 1.10.5 plan

**Branch:** `fix/1.10.5-fixes`, from `main` at `448f28a10`. **Started:** 30 December 2026.

AIRK 1.10.5 is a fix release for five reports that one tester filed against AIRK 1.10.4. The [bug plan](../../roadmap/bugplan.md) assesses all twenty of that tester's reports. This plan covers the five that the owner chose.

**Authority, owner, 30 December 2026.** Research and fix reports 47, 45, 35 and 33, and make only the mitigation for 34. Do not fix 49. Test on Windows only. After review and tests, set the version to 1.10.5, commit, push, open the release pull request, follow CI through to the release, comment on the five reports and close those that are resolved.

## Status

Fable 5.2 investigated the reports, wrote the changes and ran the checks. A second agent that wrote none of the code reviewed the combined change; see [Review](#review).

| Fix | Report | Subject | State |
| --- | --- | --- | --- |
| H1 | [#47](https://github.com/iokaio/airk-feedback/issues/47) | A read after the last line gives an unclear error | Fixed. Unit and worker tests pass on Windows |
| H2 | [#45](https://github.com/iokaio/airk-feedback/issues/45) | An agent is told to check sharing when a cited file was only edited | Fixed. Unit tests and one live MCP test pass on Windows |
| H3 | [#35](https://github.com/iokaio/airk-feedback/issues/35) | `airk folder add` is refused unless a storage folder is chosen | Fixed. Unit tests pass on Windows |
| H4 | [#33](https://github.com/iokaio/airk-feedback/issues/33) | AIRK in VS Code stops answering after a long break | Fixed. Reproduced and proven with a live service and the real extension host on Windows |
| H5 | [#34](https://github.com/iokaio/airk-feedback/issues/34) | Map change misses callers that load a function with `require()` | Mitigated as the owner asked: the map is now partial and names the file. The callers are still not listed |

## H1: A read after the last line

`airk read fees.rs --lines 90:95` on a file of 4 lines said "The operation input or its limits are invalid." The `read_source` tool said that the answer did not fit `max_bytes`, which sent an agent in circles.

The worker knew the line count and dropped it. Now `line_read` in [evidence.rs](../../../crates/airk-kernel/src/agent_assist/evidence.rs) attaches the count to its refusal, the worker's refusal frame carries it, and the passage reader in [passage.rs](../../../crates/airk-service/src/service_runtime/evidence_read/passage.rs) writes one sentence for the command line and for agents: "The indexed copy of this file has only 4 lines. Choose lines from 1 to 4." Workbench and Admin replace every `invalid_arguments` by their own text, so they do not show it. The code stays `invalid_arguments`. For agents, `after_acceptance` in [agent.rs](../../../crates/airk-service/src/service_runtime/evidence_read/agent.rs) replaces only the general text, so the sentence survives.

| Promise | Enforced in | Counterexample | Preserved |
| --- | --- | --- | --- |
| A read that starts after the last line names the line count | `line_read`, then `past_last_line` | `"901:905"` on 900 lines: the count is 900, not the size advice | Other invalid arguments keep their texts; an agent still gets the size advice for an answer that does not fit |

**Decision.** `EvidenceMemberReply::Refused` gained the optional field `total_lines`. This frame passes only between the service and its worker of the same build. The field is left out when it is empty. The public schemas, the digests and the stored formats are unchanged.

**Checks.** `a_read_after_the_last_line_names_the_line_count` (service), `a_code_range_is_read_from_the_publication_and_checked_live` (worker, with the count), `member_replies_have_their_written_states` (frame).

## H2: A cited file that changed

`read_source` with a reference to a file that was edited after the search answered "Nothing that agents may read is there" and pointed to the sharing settings, which were fine.

The agent gate treated every reference that did not reopen its original passage alike. Now `reopens` in [passage.rs](../../../crates/airk-service/src/service_runtime/evidence_read/passage.rs) tells three outcomes apart. A changed file answers `reference_changed` with "The file changed after this reference was issued. Read the file by `path`, or search again." Everything else stays `scoped_read_unavailable`.

"Changed" has two sources. The worker refuses with `ReferenceChanged` when the index holds other content than the reference names. A code page reports `Mismatch` when the file on disk differs from its indexed copy. The worker compares content only after the agent's access to the path and after it found the file in the index, so the new answer says no more than a read of the same path does.

| Promise | Enforced in | Counterexample | Preserved |
| --- | --- | --- | --- |
| An agent that may read a file learns that it changed | `reopens`, then the agent gate | An edited, readable file: `reference_changed`, not the sharing advice | A withheld file, a removed file, a file missing on disk and an unknown place give the same `scoped_read_unavailable` as before, byte for byte |

**Checks.** `an_agent_is_told_that_a_cited_file_changed`, `a_withheld_file_that_changed_is_refused_like_an_absent_one` (service). Live through MCP: `owner_and_agent_reads_recover_captured_updates_and_refuse_changed_citations`, whose expectation for the agent changed from `scoped_read_unavailable` to `reference_changed`.

## H3: Default storage for `airk folder add`

With a folder added in AIRK Management, `airk folder add` without `--storage` ended with "AIRK could not find free storage for this name. Choose a different --name." for every name.

Management keeps each index in a folder of its own inside the installation's data folder. The service then reports the data folder itself as occupied (`index_setup_storage_occupied`), and the command only changed the collection name, which cannot help. Now `draft_default_collection` in [review.rs](../../../crates/airkctl/src/cli/manage/review.rs) asks for a folder of the collection's name inside the data folder, as Management does, and numbers the collection after that. It makes at most eight read-only drafts. The index of a removed folder still ends the search (`index_setup_storage_retained`), because that index is the person's to purge.

The [registry contract](../../../crates/airk-store/src/service/registry/CONTRACT.md) describes the new order. The help text of `--storage` is unchanged: the default is still inside the installation's data folder.

**Checks.** Five tests in `crates/airkctl/src/cli/manage/review/tests.rs` and `a_data_folder_that_holds_storage_folders_takes_no_index_itself` in the catalog tests.

## H4: The editor after its session ended

After 36 minutes to an hour without use, AIRK Nav showed "AIRK did not answer." while the footer said "Service running". **Try again** changed nothing. Only **Developer: Reload Window** helped.

**Cause, reproduced.** The service ends an Admin session that was idle for 30 minutes. For a native call on an ended session the Admin plane built the refusal `admin_session_invalid` with status 401. Before sending it, the service checked that the session of the reply was still valid ([service_runtime.rs](../../../crates/airk-service/src/service_runtime.rs)). That check failed for the same reason, and the service closed the connection without a reply. The session process in the editor saw a lost answer (`admin_outcome_unknown`), kept the ended session, and every later call met the same end.

**Change.** When that check fails because the session ended (`AdminPlane::native_ended`), the service answers with the failure `admin_session_invalid`. The session process reports that its session ended, the extension retires that process, and the next call opens a new session. Three changes in the extension make this quick and certain:

- A page that asks for a session retires an ended session process itself and does not wait for the window's next check of the service ([adminUiHost.ts](../../../packages/vscode/src/adminUiHost.ts)).
- A session process that has closed its Admin session refuses further calls with `admin_session_closing`. The extension now treats that as "not sent" and opens another process ([session.ts](../../../packages/vscode/src/airkctl/session.ts)).
- A read of the original file reports status 401 to the window like the other Admin calls ([serviceExtension.ts](../../../packages/vscode/src/serviceExtension.ts)).

A call that ran before its session ended still has an unknown outcome and is never sent again automatically. The [native Admin contract](../../../crates/airk-https/src/admin_plane/native/CONTRACT.md) records the answer.

**Limit.** The fix is in the service. The 1.10.5 extension with an AIRK installation of 1.10.4 or earlier still needs the reload. The release note says so.

**Checks.**

- `a_native_admin_call_on_an_ended_session_is_told_that_it_ended` in `crates/airk-cli/tests/admin_plane.rs`, against a live service. It fails without the service change ("service disconnected before control response") and passes with it.
- `the_editor_opens_another_admin_session_after_the_service_ended_one` in `crates/airk-cli/tests/browser_journey.rs`, with the compiled extension host and a live service. It failed on the unchanged code exactly as the report describes, and passes now.
- `native_admin_call_after_the_idle_limit_runs_nothing_and_its_session_has_ended`, a unit test with a set clock, for the idle limit itself.
- Three new tests of the extension in `airkctlSession.test.ts` and `adminUiHost.test.mjs`.

The two live tests end the session by opening 16 newer sessions, which is the other way a session ends. The unit test with a set clock shows that the idle limit takes the same path: both remove the session before the validity check. A window was not left idle for 30 real minutes.

## H5: Map change and `require()`

A caller that takes a function with `const { formatPrice } = require('./formatPrice')` was missing from the map, and the map said "Coverage complete".

The owner asked for the mitigation only. AIRK still does not follow the names that a script takes from `require()`. Now `SourceFacts::requires` in [change_facts.rs](../../../crates/airk-ingest/src/syntax/change_facts.rs) lists the `require("…")` calls of a script, and `code_uses` in [map.rs](../../../crates/airk-kernel/src/agent_assist/evidence/map.rs) checks whether one of them loads the target's own file. If so, the map uses the existing note for an unproven import: coverage is partial, the total is "at least", and the note names the first such file and line.

| Promise | Enforced in | Counterexample | Preserved |
| --- | --- | --- | --- |
| A map that meets a `require("./file")` of the target's file, in a file that writes the target's name, says so | `requires`, `requires_file_of` | The reported caller: partial, "at least", `cart.js` line 1 | A `require()` of another file, of a library, with a computed name, in a comment or text, or in a file with its own `require`, leaves the map exact. A caller written with `import` is still followed |
| An agent learns nothing about a file it may not read | Only files of the selection are scanned and resolved | A withheld file that requires the target: no note, exact total | An agent that may read the file gets the same note as the owner |

**Decisions.**

- The note reuses the wire shape of the renamed import (`missing` with `evidence: renamed_import` and its place). No shape changed.
- The rule `map.binding` is now version 3 and its text names `require()`. 1.10.3 raised it to 2 for the renamed import in the same way.
- The words of the note changed in every renderer, because "under another name" is wrong for a function taken by its own name: "A file imports this name, or may import it, under another name or with a require call. AIRK does not follow those uses." The words avoid the text `require(`, which the extension's page build refuses in a page as a sign of a runtime import.

**Limits.** The scan visits only files that write the target's name, and the module must be a relative path that fits exactly one admitted file. So there is no note for a file that takes the function under another name and never writes the target's name, for a path alias or a package name, for a module name that is computed while the script runs, for TypeScript's `import x = require()`, for a file that declares its own `require` (also with `createRequire`), or for a file that reaches the target only through another file. [Known issues](../../releases/known-issues.md#map-change-does-not-list-callers-that-use-require) lists them. The reviewer found four of these; none is fixed here, because the owner asked for the mitigation only.

**Checks.** `a_script_names_the_modules_that_it_loads_with_require` (syntax), and in `crates/airk-kernel/tests/renamed_imports.rs`: `a_script_that_requires_the_targets_file_makes_the_map_partial`, `a_require_of_another_module_leaves_the_map_exact`, `a_withheld_file_that_requires_the_targets_file_tells_an_agent_nothing`. With the check switched off, the first and the third fail and the other ten tests of that file pass.

## Validation on Windows

Everything ran on 30 December on Windows 11, as the owner's account, on the final tree: `main` at `448f28a10` with the changes of this release and version 1.10.5. Cargo used the target `target/` with incremental compilation off. Logs are in the private folder `artifacts/1.10.5/`.

| Check | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all --check` | Passed |
| Clippy | `cargo clippy --workspace --all-targets --no-default-features --features airk-cli/test-i4-fixture --locked --timings -- -D warnings` | Passed, 132 s |
| Rust tests | `cargo nextest run --profile ci --workspace --all-features --locked --timings --no-fail-fast`, Nextest 0.9.148 | 6,760 run, 64 skipped: 6,518 passed, 242 failed, 2,170 s. The failures are classified below |
| Report 33 in the editor | The same, with `--run-ignored all -E 'test(=the_editor_opens_another_admin_session_after_the_service_ended_one)'` | Passed, 14 s |
| Admin and shared UI | `npm test --prefix packages/admin` | 633 passed |
| Sealed Admin bundle | `npm run check --prefix packages/admin` | Up to date |
| Extension | `npm test --prefix packages/vscode` | 454 passed |
| Script tests | `python -m unittest discover -s scripts/tests -v` | 1,504 run, 30 skipped, all passed, 613 s |
| Repository | `pwsh -NoProfile -File scripts/check-repo.ps1` | Passed for 6,353 files |
| Boundaries, archive, whitespace, version | `python scripts/dev/boundary_check.py`, `python scripts/dev/d6_archive_docs.py --check`, `git diff --check`, `python scripts/release-version.py check --expected 1.10.5` | Passed |
| Service and clients | `python scripts/build-service-runtime.py --destination target/service-runtime --profile debug`, then `python scripts/check-service-clients.py --runtime-dir target/service-runtime --files 16 --preserve-pair-metadata` | Passed: build 210 s, check 216 s |

### Dependency audit

`Cargo.lock` differs only in the version of AIRK's own crates, so `python scripts/license-notices.py` and `python scripts/dependency-audit.py` did not run before the pull request. The hosted audit of the pull request then failed: an advisory published that day, [GHSA-p9q2-3w37-w9wr](https://github.com/advisories/GHSA-p9q2-3w37-w9wr), names `minimatch` 11.0.12, which the extension's packaging tool uses. The release did not bring that package in. An unresolved vulnerability blocks a release, so a second commit moves the extension's lockfile to `minimatch` 11.0.31 and the two packages that it needs. [Record](../../development/dependency-advisories.md#1105-dependency-repair)

| Check with the new lockfile | Result |
| --- | --- |
| `npm audit --package-lock-only` in `packages/vscode` | No vulnerability |
| `npm ci --ignore-scripts --no-audit --no-fund --prefix packages/vscode`, then `npm test --prefix packages/vscode` | 125 packages installed, 454 passed |
| `python -m unittest discover -s scripts/tests -p test_package_extension.py` and `-p test_dependency_audit.py` | 29 and 15 passed |

`cargo-audit` and `cargo-vet` are not installed on this workstation, so the whole audit ran only in hosted CI.

### The 242 failed tests

**240 cannot start on this workstation.** AIRK's test fixtures refuse a folder that another account may change, and one that lies inside a Git checkout. Both conditions hold here for the places that the tests accept:

- The user's Temp folder and `AppData\Local` grant rights to other accounts and to an app. The first run used Temp, and 381 tests failed (6,379 passed). As the [contribution guide](../../../CONTRIBUTING.md#required-qualification) prescribes for that case, the final run used a new owner-only folder in the user profile, `%USERPROFILE%\.airk-test-1.10.5`. It was created for this run and removed afterwards. With it, 139 more tests passed.
- The user profile is itself a Git repository (it has held a `.git` folder since 15 October), so every folder below it is inside a checkout. The other place that the live read tests accept is a sibling of the checkout, and the folders above the checkout let every signed-in account modify them. Neither was changed.

| Tests | Count | Refusal |
| --- | --- | --- |
| `airk-cli::combined_reads` | 164 | The fixture needs the native Temp folder or the checkout's sibling. In Temp: "fixture source scratch is inside a checkout" |
| `airk-kernel` (67) and `airk-cli::trust_upgrade` (1) | 68 | "source fixture parent is inside a Git checkout" |
| `airk-service`, `setup_role::in_place_journey::recovery_cleanup_*` | 8 | "fixture parent `%LOCALAPPDATA%`: parent grants foreign mutation" |

These tests fail before their bodies run, on unchanged code too. Hosted CI does not run the Rust suite, so nobody ran them for this release. What stands in for them is in [Review](#review): a reader compared their expectations with the change.

**One fails on `main` too.** `airk-cli::management_service management_service_keeps_native_reads_and_original_retry_receipt` compares the storage inventory from Admin with the one from `airk doctor`. The state folder is 12,360 bytes larger in the second, which is three pages of a SQLite write-ahead log. A separate checkout of `448f28a10` fails in the same way, with the same numbers. This release does not touch it.

**One passes alone.** `airk-kernel::read_document a_workbook_whose_facts_fill_the_limit_keeps_its_cells_and_discloses_lost_visibility` reached its time limit in both full runs and passed alone in 26 s.

### Checks that fail without the fix

- With the service change of H4 taken out, `a_native_admin_call_on_an_ended_session_is_told_that_it_ended` fails with "service disconnected before control response".
- With the check of H5 switched off, `a_script_that_requires_the_targets_file_makes_the_map_partial` and `a_withheld_file_that_requires_the_targets_file_tells_an_agent_nothing` fail, and the other ten tests of `renamed_imports` pass.
- The editor journey of H4 failed on the unchanged code with "AIRK did not answer." on every page.

## Review

Two agents that wrote none of the code read the combined change on 30 December, before the version was set. Neither built or ran anything, so their findings come from reading.

**Review of the change.** The reviewer found no wrong behaviour and no leak. Its checks by reading, with the places it names:

- H1. The line count is attached in one place, after the access check and the lookup of the file. Every consumer of the refusal frame handles the new field. The frame is not stored, not hashed and not in a public schema.
- H2. `reference_changed` has one source in the worker, after the access check and the index lookup. A withheld, removed, never indexed or unknown file still answers `scoped_read_unavailable` before any other check. A forged reference to a readable file shows only what a read by its path shows.
- H3. The search makes at most eight read-only drafts and always ends. A collection name holds only `a-z`, `0-9` and `-`, so the storage folder cannot leave the data folder. The review prints the place that is finally used.
- H4. The new answer is sent only when the delivery check failed and the session is not valid. No slot or record is created or released differently. The session process treats the answer as an unknown outcome for a call and a read, so a call that ran is never sent again. A page can retire only a session process whose session is closed and ended or unconfirmed.
- H5. Only files that the asker may read are resolved. The rule text in the code and in its contract agree.

**Corrections made after the review.**

- The documents and the rule text of H5 promised more than the code does. They now name the forms of `require()` that get no note, in [known issues](../../releases/known-issues.md#map-change-does-not-list-callers-that-use-require), the product page, the release note and the rule `map.binding/3`.
- The native Admin contract said that the connection is never closed without an answer. That holds only for a call whose session has ended. The contract now says so.
- A comment in `browser_journey.rs` stood above the wrong function, and the registry contract had lost the numbering of a registered collection. Both are corrected.
- The generated Help content, the Help manifest and the Admin bundle were stale. They are regenerated with the version.

**Review of the tests that cannot run on this workstation.** A second reader compared the five changes with the expectations of the live tests in `crates/airk-cli/tests`, most of which cannot start here (see [Validation on Windows](#validation-on-windows)). It found no expectation that the changes contradict. One expectation had to change and was already changed: the agent's read of a changed citation in `support/current_recovery.rs`.

**Accepted and left open.**

- Workbench and Admin show their own text for every `invalid_arguments`, so the line-count sentence of H1 appears on the command line and for agents only.
- A service and a worker of different builds would not agree on the refusal frame of H1. They are one build in every installation.
- With more than 16 open Admin sessions, windows whose session was displaced now open new sessions and displace each other in turn. A page asks again every two seconds at most.
- A native Admin call that arrives while the service stops still loses its connection without an answer, as before.

## Before a release

On 30 December the owner skipped the locally signed installer, the guarded installed suite and the manual checklist of [Before a release PR](../../../CONTRIBUTING.md#before-a-release-pr) for 1.10.5, as for 1.10.4, and limited the tests to Windows. WSL and the Mac were not used. Signing and packaging are left to the hosted release workflow.
