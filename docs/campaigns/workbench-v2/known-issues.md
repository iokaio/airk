# Known issues

For AIRK 1.10, use the [current known issues](../../releases/known-issues.md). This page records AIRK 1.9.0.

## Issues in AIRK 1.9.0

### An empty console window stays open after you sign in to Windows

When Windows starts AIRK at sign-in, an empty terminal window can stay open. Its title is the path of an AIRK program. Closing it stops AIRK. Starting AIRK with `airk service start` can show the same window.

**On 1.9.0.** Minimize the window and leave it open. If you closed it, run `airk service start`.

**Status.** Seen with the private 1.9.2 build on 15 December 2026, after a real sign-in. The published 1.9.0 has the same code. Corrected in the source for the next release. A real sign-in with the corrected build is still to be checked.

### Agents in AIRK Workbench need Linux 6.5 or newer

On an older Linux kernel, AIRK Workbench cannot start Claude Code, Codex or GitHub Copilot. AIRK needs a kernel feature from Linux 6.5 to prove which program it exchanges evidence with, and it does not accept a weaker proof. The preview says so before anything is sent, and your draft stays. Search, evidence and records work as usual.

Run `uname -r` to see the version. Ubuntu 24.04 has a new enough kernel, unless it runs in an older WSL. On WSL, run `wsl --update` in Windows from an administrator terminal, then `wsl --shutdown`. That stops everything that runs in WSL. Windows and macOS are not affected. [Decision 153](decisions.md).

### AIRK runs now but will not start at the next Linux login

On Ubuntu 24.04 with systemd 255, the standalone AIRK 1.9.0 installer exits with code 1 and reports `login_startup_failed`. AIRK can still be running, and `airk service status` can say the installation is complete. The login service is disabled. AIRK will not start automatically at the next login.

**On 1.9.0.** There is no verified workaround for automatic startup. Keep the recovery folder and original request named by setup. Leave the installation in place for the upgrade.

If login startup was the only failure, the corrected installer can upgrade AIRK in place. An upgrade preserves your login setting, so a disabled service stays disabled.

**After upgrading.** Run `systemctl --user list-unit-files 'airk-service-*.service'`. Read the **STATE** column. You may see `disabled` under STATE and `enabled` under PRESET on the same line. PRESET is the system default.

If STATE is `disabled`, copy the unit name from the first column. If several units are listed, use `systemctl --user cat UNIT` to find the one that starts AIRK in your installation folder. Run `systemctl --user enable UNIT`, replacing `UNIT` with that name. Repeat the first command and check that STATE now says `enabled`. AIRK will start at your next login.

### Windows uninstall stops with file in use

Signed Windows installer, uninstall from Installed apps or `unins000.exe`. The uninstall removes the AIRK service, its startup task, PATH entry and install record, then stops with `inno_program_cleanup_incomplete ... being used by another process (os error 32)`. The uninstaller files (`unins000.exe`, `unins000.dat`, `unins000.msg`), `wrapper-handoff.json`, the Start-menu shortcut and the Installed apps entry remain. Indexes and settings are kept. A later install refuses with `kept_program_cleanup_incomplete` until the leftover files are gone. Cause: Inno 6.7.1 holds `unins000.dat` open without sharing during uninstall, and the final native cleanup step (`--finish-inno-removal`, `crates/airk-service/src/setup_role/inno.rs`) opened that file to verify it. Inno reopens the DAT without sharing and holds it through `usUninstall`. Seen on 1.8.232 on 11 December 2026 and reproduced with 1.8.234 on 15 December 2026.

The 1.9.1 change for decision 148 verifies the launching Inno image and hashes the exclusive DAT through Inno's matching live handle. It still verifies the installed EXE, DAT identity, ownership, access rights, links and streams before Inno's tracked cleanup starts. An unrelated sharing conflict still preserves recovery and stops removal. The change applies to uninstallers built with the 1.9.1 wrapper and native runtime.
Decision 157 also lets later Windows Setup clear a settled 1.9.0 EXE and DAT
that match their sealed handoff, along with the matching Installed apps
entry. Setup also removes the bounded, private messages file with the name
derived from that handoff and the Inno messages header. It identifies and
preserves changed files. If the only remnant is the Installed apps entry,
setup verifies its saved program folder and missing uninstaller before
removing the entry.

**Workaround.** Close AIRK. Delete the remaining files in `%LOCALAPPDATA%\AIRK Service`, the AIRK Admin Start-menu shortcut and the registry key `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{1A421FBD-1C33-47AD-9770-AE490F2737CF}_is1` (otherwise setup exits 7), then install again. Indexes and settings are kept.

**Status.** This remains a known issue in 1.9.0 and earlier affected installers. Decision 148 brings the change into 1.9.1. Review and a real removal of a signed build are required before treating 1.9.1 as qualified.

### A refused purge blocked later removal

In 1.9.1 rehearsal, **Remove everything** refused an index stored in a separately chosen folder. The refusal left the removal as setup owner. Later operations were refused, and retrying the original request repeated the same purge refusal. An admitted owner also fenced ordinary service startup.

Decision 149 checks purge scope before admission, releases a refusal when the original installation has not changed, and can archive a failed or expired admitted removal when native evidence proves it never began. A removal that may have changed anything still requires the original request. Use **Indexes and sources** or `airk library retire` to retire the named index, let AIRK finish removing it, then start a new removal.

Run the same setup command or current uninstaller again to continue the
matching saved operation. CLI removal retains its recovery program beside
the private installation authority. It resumes the original deletion choice,
including after the installed pointer is gone. The current Windows
uninstaller can find the saved removal when the service image is absent.
For an unfinished 1.9.0 Windows removal, open Windows Setup for the complete
PowerShell command. Setup verifies the original uninstaller, retained
request, image and inventory whether the installed service image is present
or absent. After pasting the command, wait for the silent uninstaller to
finish, then run Setup again. A partial replacement with an older package can
still require that exact package until its published files can be verified.

### Setup and removal after ordinary use in 1.9.0

A Windows uninstaller can refuse AIRK's own CLI shortcut and its receipts.
The old **AIRK Admin** Start menu shortcut can also remain after a Keep
uninstall and a new installation. The revised Windows wrapper verifies the
CLI shortcut and removes the old Start shortcut when it still matches this
installation. A settled Keep uninstall allows fresh setup when both the
data and state folders are gone. If one remains, Setup points to the
original folder it needs.

**Remove everything** can refuse after index retirement or when CLI and
Management indexes use different storage layouts in the same data folder.
The revised removal deletes verified storage and empty AIRK writer
advisories. It finishes and lists unproved entries by path. See
[decision 159](decisions.md).

On macOS 26.5.1, the native login job may appear as a Service Management
submission. The 1.9.0 setup and removal checks only recognized a job that
listed its executable and plist paths. The revised checks also recognize
a submitted job with independent proof from the installed app. They can
unregister a verified enabled registration that has no loaded job.

If a 1.9.0 Linux or macOS CLI uninstall is interrupted, open the newer
Setup. When it verifies the original private request, inventory and
service image, it prints a command to continue with the saved deletion
choice. Close any open AIRK sessions before running it. Run Setup again
after the removal finishes successfully.

**Status.** Seen in installed 1.9.6 rehearsal and applicable to the affected
1.9.0 paths. The source fixes need signed-package validation. A real Mac
login still needs to verify the resident process and its restart behavior.

The published 1.9.0 Linux installer can refuse with `install_file_malformed`
after a newer purge removes folders that its retained-setup check still
expects to find. Installing an older version after a newer one is unsupported.

### Storage quotas for new plain indexes

Indexes written by the current plain index writer, all platforms. An index can grow past the configured root or collection quota. In a WSL release check, a collection with a 1,282,387-byte limit published a 9,388,032-byte index. Disk-full protection and the hard maximum index size still apply.

**Workaround.** Watch index sizes in Management, and keep enough free disk space.

**Open.** Cause: `crates/airk-store/src/current/plain_writer.rs` `check_space` (lines 731–748) checks only volume growth and `MAX_INDEX_BYTES`, while capture reserves quota at `crates/airk-kernel/src/current/indexing.rs:612`. Owner decision, 12 December 2026: ships in 1.9 as a known issue, fix after release. The hosted release canary covers model indexing and retrieval. The quota regression belongs with the writer fix.

### Linux file cache and memory

AIRK service on Linux, especially in containers. After a lot of file reading, Linux keeps recently read files in a reclaimable file cache. The service may count that cache as memory in use, so in a long-running Linux container it could report "Waiting for memory" for a new project or fail to start the search scorer although memory is free. It was seen only in a constrained test container (2 CPUs, 7 GB, more than 5 GB of file cache).

**Workaround.** Restart the service or container. Give the container more memory.

**Accepted.** Owner decision, 11 December 2026: shipped in 1.9 as an accepted, rare risk. It is not planned for a fix unless users report it. The [Linux memory follow-up](../../roadmap/ui-known-issues.md#linux-file-cache-and-memory-admission) records the proposed fix.

### Intel Mac qualification

macOS on Intel processors. The install lifecycle (install, upgrade, rollback, uninstall) is validated locally on Windows, Linux (WSL) and Apple silicon (Mac Neo), and the release canary runs the real-model indexing check on hosted Intel macOS. The Intel install lifecycle passed on hosted Intel runners on 12 December 2026 but is not rerun for each release, and no physical Intel Mac is in the qualification set.

**Workaround.** Report install problems on Intel Macs.

**Accepted.** Owner decision, 13 December 2026 (decision 106). Add an Intel Mac to local qualification or a release-time install check if Intel install problems are reported.

### macOS login startup

macOS login startup. The interim and installer Mac login paths are covered by unit and focused tests on Mac Neo, but the complete login install, status and removal sequence has not been run end to end on a Mac.

**Workaround.** Start AIRK manually with `airk service start` if login startup does not work.

**Open.** Follow-up after 1.9: run the full login sequence on Mac Neo.

### Portable paths on macOS

macOS portable `airk service setup` with an explicit location. Setup refuses paths that traverse a symbolic link, including the macOS system links `/tmp`, `/var` and `/etc`.

**Workaround.** Open `README.txt` or `manual.html` at the root of the macOS portable ZIP. Use the default data, state, cache and log locations or give physical paths such as `/private/tmp/...`.

**Documented in the macOS portable package.** The 1.9 package includes the instructions for Apple silicon and Intel. [Setup instructions source](../../../scripts/package-portable.py).

## Other open issues and dated candidate findings

| Issue | Affected surface | User-visible effect | Workaround | Owner or next step | Status |
| --- | --- | --- | --- | --- | --- |
| Agent workspace scope requires a saved selection | MCP and local agent reads | The CLI can infer a single covering index from its folder. An MCP read that has only a workspace path returns `scope_required` until a default is saved. | Set `airk scope default` for the folder or pass an explicit index or set to the tool. | Folder inference for MCP requires a separate scope decision because it would let agents read without a user-configured scope. | Open |
| Setup leftovers notice in 1.8.216 | Signed Windows installer | After a successful installation, a long list of saved extension receipts can push the OK button off-screen. The dialog also describes those receipts as though they can run. | Try Enter to dismiss the notice. | Setup now groups retained files by folder. The scrollable dialog links to the complete report. | Fixed in the next build |
| macOS signing in the 1.8.216 candidate | 1.8.216 macOS DMG and portable ZIP | These candidate packages carry an ad hoc app seal. Gatekeeper blocks them until the user allows them. | Use the published signed and notarized installer when available. | The 1.9.0 release workflow signs and notarizes the macOS installers for both architectures. | Historical |
| Scoring on a physical Intel Mac remains unqualified | macOS on Intel processors | The embedded scorer has no physical Intel Mac qualification receipt. | Review the recorded platform qualifications before deployment. | Run the frozen scorer and packaging checks on a physical Intel Mac. | Open |
| Finding QA runs from earlier sessions | Workbench console, 1.9 QA-run picker | A witnessed run from an earlier session appears only if the open case, a saved decision or the current session already refers to it. | Choose an available run by name, or reopen a saved decision that refers to the run. | Workbench coordinator. Define a service contract for listing witnessed runs within the selected scope. | Owner-approved deferral until after 1.9, 10 December 2026 |
| Supported case witnesses (decision 60) | Workbench web, VS Code and console/CLI | Version 1 covers only a direct native executable that reads the fixture on stdin and writes Manuscript DOCX on stdout. Unsupported process or file custody returns `custody_unavailable` before launch. | Run an eligible executable when available and keep other cases open in Workbench. | Define and qualify producers for other build types, formats and platforms. | Open |
| Python test counts in Workbench recording | Workbench web, Workbench VS Code and Workbench console/CLI | Native typed test receipts support Cargo, dotnet and pytest. Python `unittest` has no qualified runner, and a successful pytest console report does not establish its pass count. These runs can be reviewed as indexed logs. | Retain the actual command, exit status, test results and tested revision in a scoped indexed log. A client-reported log identifies its reporting client. | Qualify the runner and successful count evidence before extending the native receipt contract. | Open |
| Retirement under heavy concurrent load | Registry and combined reads | Registry calls can return `registry_response_unknown_retry_with_key`, and combined reads can return `combined_read_unavailable` during retirement. | Retry keyed requests with the original idempotency key. For combined reads, follow the client's retry flow and the native replay-safety fields. | Qualify concurrent retirement under load. Index split was removed (decision 85). | Open |
| Intermittent scoped connection failure during project search | Editor and other clients of the scoped project read | One index can report unavailable before its query starts. In the QA capture, Contracts contributed no hit. The other two indexes returned five hits and the Workbench showed partial coverage. | Check Coverage by index. A fresh search can recover when the scoped connection is available. | Service runtime owner. Correlate the next occurrence with the connection error class and OS error code in the service log, then reproduce the failing admission or worker connection. | Open |
| Rare Windows browser-test startup exit | Windows Edge browser-test harness only | After the Edge reliability fix `0f8fa8bb1`, a 20-round qualification of the serialized Edge suites passed eight complete rounds. In round nine, the Node worker for the Admin `workspaceDefaults` suite exited with `0xC0000409` before its first test result. Its disposable profile contained `DevToolsActivePort`, but no browser connection was recorded. The failure therefore happened during browser startup, before any page session or product assertion. No Node fatal report or matching Windows event was produced. Product behaviour is not involved. In the shared UI test file `generatedHelp.dom.test.mjs`, the Node 24.15.0 worker exited with `0xC0000409` while opening the CDP WebSocket, before its first test result. Profile teardown can also fail occasionally with `EBUSY` or `EPERM` while the closing Edge holds profile paths, as in `Default/Shared Dictionary` after `evidenceTools` and the `pageTitles` teardown. The later ownership audit found zero owned processes or profiles. A 5 December rebased repeat also recorded 0xC0000409 in workbenchSearch.dom.test.mjs while opening the CDP socket, before the worker reported a test result. The aborted-pass audit found all 11 recorded jobs empty and zero surviving profiles or markers. | Do not rerun suites until green. | Workbench coordinator. The investigation was stopped on 4 December 2026, with a one-hour limit set by the user, after the agent runtime twice halted the diagnosis. If it recurs, capture the harness log around the `DevToolsActivePort`-to-CDP connection step and the Node and Edge versions, and open a harness fix. Extend the harness's bounded handle wait to the whole profile tree for teardown. | Open |
| Intermittent deadlines in full Windows test batches | Admin Edge and Combined Reads, 1.9 qualification | Direct-project bookmarks, Evidence watch and the one-, two-, four- and thirty-two-member count-budget test could reach their deadlines in full batches. | — | The bookmark test starts its request wait after the browser acknowledges the action (`efa729c71`). The Edge harness avoids the OneAuth startup stalls (`15a6108e9`) and owns its fixture page (`879a77b95`). The count-budget case shares time only among runnable members (`39216404b`, `b968418c1`). [Test receipts](#windows-batch-deadline-receipts) | Fixed in source |
| Load-sensitive Combined Reads cases at three test threads | `airk-cli::combined_reads` in full Windows Nextest batches, 1.9 qualification | Earlier batches intermittently reported connection aborts, connection-not-ready replies and unknown management or registry outcomes. | — | Fixture HTTP connections are replaced before idle close (`3a96ae555`). Registry fixtures settle replies (`db95a4874`, `db0cbb537`, `a9507c2f8`), and committed management observations can proceed during storage maintenance (`cd1a30fc3`). All 106 combined-read cases passed in each of the three unchanged full-workspace Windows runs, with zero retries. The installed 1.8.222 gate and closure of the historical timing exceptions remain pending. [Full-workspace proof receipts](ledger.md#8-december-2026--decision-89-phases-8-and-9--three-full-workspace-windows-runs) | Fixed in source. Installed gate pending |
| Workspace defaults reload deadline in the Windows Admin test | Edge test `workspaceDefaults.dom.test.mjs` | The first complete rebased pass verified the save, reload and clear assertions. During the second pass, the DOM observation expired on the reload after the save acknowledgment. The receipt lacks the reload's frame and loader completion events. | The first pass supplies complete fixture evidence. Keep the second-pass failure in the release record. | Admin test harness owner. Bind observations to the new document's loader and capture the request and render sequence at the existing deadline. | Proposed test-timing exception |
| Interruption between model vector setup and publication | Plain-index model replacement | Vector setup commits before the configuration publication. Process exit or quota refusal between the transactions can leave the previous model configuration with an empty or replacement vector generation. | No installer workaround is established. | Store and Kernel owners. Close the recovery window between `CurrentUpdater::apply_plain` in `crates/airk-kernel/src/current/update.rs` and `IndexWriter::configure_vectors` in `crates/airk-store/src/index/writer.rs`. Add crash and quota regressions around the publication boundary after the installer. | Open |
| Linux installer process observation through aliases | Linux installer and service removal | If an LSM or namespace policy denies the executable-link read, the audit can miss an installed AIRK image launched through a differently named symlink or hardlink. | Stop AIRK before setup or removal and use the installed executable path to start it. | Installer owner | Open |
| Resident-project cap message only reaches MCP agents | VS Code, Admin and the CLI | When the resident-project cap is reached, MCP agent reads explain the cap and the next step. VS Code, Admin and the CLI show the bare `project_capacity_busy` code. | See Help, Recover from an error: Project capacity busy. Try again when the other project is idle, or choose a larger memory preset. | Native service, Admin and extension owners. Carry the Core message through the window-plane refusal frame, the Admin plane and the CLI control path. | Deferred to 1.9.x (user decision, 6 December 2026) |

## Windows batch deadline receipts

The entries below are the original failure and isolation receipts. The fixed Edge harness passed the cases in two full Admin batches. The phases 6–7 Windows batch passed the count-budget case among all 104 combined reads. [Admin Edge fixes](ledger.md#7-december-2026--windows-edge-admin-dom-deadlines) · [Combined Reads batch](ledger.md#8-december-2026--decision-89--combined-gate-for-phases-6-and-7)

- Direct-project bookmarks passed alone on `cbf22fceb` and `d6450c695`. [Retained bookmark comparison](ledger.md#focused-direct-project-bookmark-comparison)
- Evidence watch passed alone on `f8ed0a236` in 2.368 s and on `1a4430456` in 5.683 s. The full-batch run on `1a4430456` timed out waiting for the refused-watch indicator. The paired logs are retained under `record-transfer/temp/record-transfer-build/evidence-compare`. The SHA-256 for `base.log` is `c5fcc2fe3a782bd4690b1a0065448e57269f9670265b7cb6558bdca2120b6697`. The SHA-256 for `candidate.log` is `299ca940f1b273f916312146f5c1d94a85fb8859b663de966466bbf4c52c7fb4`.
- Combined Reads: `one_two_four_and_thirty_two_member_scopes_share_one_count_budget` hit `member_deadline_exhausted` in the 32-member case during the full run on `1a4430456`. It passed in isolation on `f8ed0a236` in 36.124 s and on `1a4430456` in 38.897 s. The landing log is `wb-integ/temp/UI-gte-1820-record-transfer/d82-transfer-native.log` (SHA-256 `58ed8c981ace7d332efea9792f6764c62791df8db81dba8fd871876f00c6cce5`). The comparison audit is `record-transfer/temp/record-transfer-build/count-budget-compare/audit.log` (SHA-256 `421e9153c85994f1982cec86d14624dfbf80cfef7f53a03aec3499ae425b4b01`).

## Windows native validation

| Test | Cause | Release rationale | Owner and next step | Decision |
| --- | --- | --- | --- | --- |
| `airk-cli::combined_reads` · `workbench_role_fixture_searches_preserve_complete_cli_i2_and_native_results` | The final Windows run's QA-role fixture compared two reads of the same selection. One read reported `verification_deadline_exhausted` and `not_submitted` for the QA index. The other verified both saved QA files. The exact parity assertion failed because one response carried a verification observation and the other carried a receipt. | Saved-source verification in report mode can exhaust its deadline. The first reply explicitly marks verification as unperformed and retains the indexed passages. Decision 69 allows these passages with their verification status disclosed. The parity assertion stays active. | Combined Reads and Workbench wire owners. Add a controlled verification clock to the parity fixture and qualify both a completed observation and a deadline refusal through the supported transports. Use the retained `qa` comparison receipt to start the investigation. | Accepted test-timing exception |
| `airk-cli::service_runtime` · `initialized_completed_reviewed_activation_replay_preserves_stopped_service_and_all_state` | Activation, health and Projects completed. The installed-state baseline check used the RequestEpoch deadline before submission. The run stopped before the explicit Stop and replay assertions. | The request expired before submission, preserving the installed-state check and leaving the requested replay unverified. The test's detached private service was identified and stopped separately. Follow-up `33dd2bc2a` verifies instance-bound Stop and process exit even when a real private registry writer consumes the request deadline. | Installer and Native service owners. Capture the installed-state check by phase, qualify replay under concurrent fixture activity, and verify instance-bound fixture cleanup on every exit. | Open, accepted for the current candidate |
| `airk-cli::extraction_policy_v2` · `invalid_bounded_policy_files_and_foreign_bindings_preserve_configuration` | The configuration CLI reported `configuration inspection receipt unavailable` during the invalid-file and foreign-binding sequence. The inspection's job poll omitted the unexpected reply variant from the diagnostic. | The command stopped before preparing or submitting a configuration change. The full invalid-input case and its independent preservation assertions passed in focused qualification. | CLI configuration and Native service owners. Capture the inspection nonce, exact job status and associated registry and worker receipts. Follow-up `540f6e00e` preserves the native refusal class and reply. | Open, accepted for the current candidate |
| `airk-cli::tools` · `airkctl_configuration_matches_airk` | The old CLI completed the usage-mode change. The current CLI reported `configuration inspection receipt unavailable` before preparing that change. | The current CLI stopped before mutation. Focused qualification compared the successful mutation and the subsequent saved-request lifecycle through both clients. | CLI configuration and Native service owners. Investigate the shared inspection receipt path, retaining the exact status variant and nonce for both failing routes. Follow-up `540f6e00e` gives the caller the canonical native refusal. | Open, accepted for the current candidate |
| `airkctl` · configuration inspection polling | `81452a456` returns `registry_busy` when an accepted `Job` status read misses the management actor's three-second reply deadline. `configure` exits on the first busy reply, even when its 90-second inspection deadline has time remaining. The paused-clock regression proves the response classification. The actor's queue wait and execution time under real load remain unmeasured. | The busy reply ends the command before configuration preparation or submission. | next candidate. Measure the time spent waiting in the management queue and executing the `Job` read under concurrent load. On `registry_busy`, continue polling the same accepted job ID within the original 90-second deadline and verify recovery with a controlled busy reply. | Open |
| `airk-cli::service_runtime` · `failed_project_start_circuit_requires_explicit_restart_and_preserves_unknown_data` | The earlier index job was accepted, then its status read returned something other than `Job`. The test reported `job lost` and stopped before its restart and data assertions. | The failed step was a status read. It did not submit a restart or recovery mutation. The independent instance-bound restart witness passed. | Native service and Store Registry owners. Follow-up `652ca8018` records the accepted job ID and any public refusal. Compare the next exact reply with registry state and the start decision, then qualify restart and retention under load. | Open, accepted for the current candidate |
| `airk-cli::combined_reads` · `management_evidence_reads_the_same_owned_i4_publication` | In the superseded Windows run, the private fixture received a response other than `Job` while polling an accepted indexing job. The previous diagnostic omitted the response type. The read parity assertions were unreached. The instrumented follow-up passed the full publication witness. | The poll made no additional mutation. The accepted indexing job's outcome was unobserved, so the interrupted run supplies no publication parity result. | Native service and Store Registry owners. Capture the accepted job's next exact public response using the instrumented witness, then correlate the registry and worker status for the same job. | Open after superseded run |
| `airk-cli::combined_reads` · `one_tree_cli_keeps_reads_and_controls_inside_the_catalog_scope` | After an expected denial for whole-corpus status, the next scoped lexical search received `combined_status_timeout` at the observation stage. The reply required fresh brokerage and reported query submission as unknown. The focused follow-up completed the scope assertions. | The client returned a typed refusal with no evidence or control mutation. The original successful search and later cross-scope assertions were unreached. | The shared plan resolves membership once (`d1f3deced`) and grants member execution time after readiness (`39216404b`, `b968418c1`). The case passed in the phases 6–7 Windows batch and all three full-workspace Windows runs. | Fixed in source. Installed gate pending |
| `airk-cli::combined_reads` · `management_workspace_defaults_cross_browser_cookie_native_i2_and_cli` | The two reads reached the same workspace-default selection and used identical native budgets. Under concurrent test load, different members reached their deadlines and the full replies diverged in coverage. | The exclusive-thread Nextest override in `d5a1ee5bb` passed the full-reply comparison and is accepted for the 1.8.215 candidate only. | The fixture now uses the I4-only member clock through browser, native, CLI and MCP calls, with the exclusive-thread override removed (`39216404b`). The case passed in the three-thread phases 6–7 batch on `40af85ba3`. | Fixed in source |
| `airk-cli::combined_reads` · `agent_code_combined_native_routes_preserve_origins_and_unpublished_members` | In the Windows targeted run on `d67b746d4`, the legacy I2 tool call reported `deadline` for two selected members. The Workbench I2 alias reported `member_unavailable` for one of those members and returned the other without a refusal. The first difference was `/agent_evidence/members/1/reasons/0`. | Both replies used the same combined-read schema and reached the ordinary-read parity assertion. The tested routes, fixture setup and ordinary-read comparison path match the preceding candidate. | Combined Reads and I2 owners. Compare observation phases and member budgets on the two routes. The reply fingerprints and typed reasons are in `temp/UI-gte-clean-follow-up-landing/agent-code-parity-first-failure.json`. | Open observation |
| `airk-cli::combined_reads` · `agent_code_combined_native_routes_preserve_origins_and_unpublished_members` | Copilot review of `b233a5733` found that the complete route comparisons in `crates/airk-cli/tests/combined_reads.rs:1093`, `:1107`, `:1132` and `:1142` use one route as the expected result for another. Independent assertions beginning at `crates/airk-cli/tests/combined_reads.rs:1182` cover selected fields. | A shared regression in another field can pass the parity checks. This coverage gap predates the fixture clock. | next candidate. Preserve the route comparisons and add independently authored complete expected bodies for the published-only and unpublished-member selections. | Deferred |
| Frozen agent-code fixture clock publisher | The recheck of `a40fa7057` found that `enable_for_admitted_i4` at `crates/airk-kernel/src/agent_assist.rs:43` is public to test-support callers and relies on its caller for admission proof. | The publisher is available only in Windows debug `test-support` builds. Its sole caller at `crates/airk-service/src/service_runtime.rs:1501` runs after full I4 fixture admission succeeds at line 1499. Release builds use the wall clock. | next candidate. Require the publisher to accept an admission token that only the full I4 admit path can construct. | Deferred |
| `airk-cli::cli_commands` · `same_build_cli_replacement_removes_saved_indexes_and_reactivation_starts_empty` | In the full Windows 1.8.215 run on `ae107333c`, the explicit same-build Apply failed while planning replacement with Windows error 2. The retained command stderr names the install root. The missing path and the filesystem operation remain unidentified. | The fixture verified Stop and retained its disposable predecessor. The full run did not reach reactivation. The 53.637-second isolated case passed removal, empty reactivation and source preservation. | Installer replacement owner. Capture the failing path and operation from plan construction on the next occurrence. | Open intermittent failure |
| `airk-cli::combined_reads` · `permanent_trim::deleted_source_recovery::post_p14_default_project_union_preserves_healthy_member_after_source_ancestor_loss` | In the full Windows 1.8.215 run, W2 renewal of the pre-retirement window returned `window_unknown` before the old scoped read could return `scoped_read_unavailable`. The fixture holds the old window across retirement and physical cleanup. Its 30-second lease can expire during that wait. The retained reply does not identify why the window was absent. | The isolated fixture passed in 50.784 seconds with its original deadline and assertions. The full run did not reach the remaining old-scope and healthy-member checks. | Phase 8 added independent renewal for the fixed fixture lease and checks for durable retirement. The case passed in all three full-workspace Windows runs. The original receipt does not establish why this fixture lost its Window. | Source fix verified in Windows load runs. Installed gate pending |
| `airk-cli::tools` · `airkctl_resolves_the_project_its_folder_names` | Both Windows runs stopped before CLI reads with `reviewed Index work did not settle`. The index had published and progress reported `idle=false`. | The fixture timed out after 96.059 s on base `2bd9bdebd` and 95.889 s on `a91611db7` with the same fixture settings. | next candidate | Open fixture timeout |
