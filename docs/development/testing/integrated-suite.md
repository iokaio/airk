# Installed AIRK qualification

Run the gate against the coordinator's candidate and predecessor in a disposable, isolated Windows installation. Record the installer, portable ZIP, CLI, sign-in helper and VSIX identities. Section 10 replaces a 1.9 predecessor. Its folders stay on disk and are not read. Create fixture indexes, sets and payout workspaces for mutations.

**AIRK 1.10.** The command suite and the keep-data suite use the current public CLI and managed storage. The private uninstall command in 9.1 keeps its separate output contract. Full installed qualification is pending. [What changed and what is open](#changes-for-airk-110).

**AIRK 1.8.230, 10 December 2026.** The test branch is based on merged revision `c799f42fc`. The candidate 1.8.230 installed run, four release PNGs and visual acceptance decision remain pending.

**AIRK 1.9.0 publication, 13 December 2026.** The later 1.8.233 Windows suite recorded 66 passes, 22 failures or unresolved cases, 33 unreached cases and one retired selector. The 1.8.234 check covered retained data, a scored CLI search and VSIX installation. The published gallery has five approved images, including VS Code Management in addition to the original four capture surfaces. [Installed evidence](../../releases/release-1.9.0.md#validation) · [Published gallery](../../releases/release-1.9.0.md#screenshots)

<a id="11-release-gate-for-190"></a>

## Gate coverage

| Requirement | Cases and surfaces | Evidence required for a verdict |
| --- | --- | --- |
| 1. Install | 1.1–1.7, 9.1–9.4, 15.1–15.3 and the portable package-driver cases | Verify the signed installer, native setup receipt, installed pair and version, and an installed indexed read. Verify the reviewed portable ZIP and its independent launch, storage and cited reads through the portable driver. |
| <a id="10-in-place-upgrade"></a>2. Upgrade | 10.1–10.3, 10.4 WAL and 10.5 program census | A running 1.9 predecessor before replacement. Afterwards the program folder and install ID are the same, storage is new and empty, and the earlier data, state, cache and log roots and their files remain in place. The new registry and both live sidecars have the human SID, and reopening preserves WAL. Verify packaged files against the independent inventory and the uninstaller EXE and DAT against the handoff. A same-base Inno messages file must be a regular file owned by the human SID, with one link and no alternate streams. Reject unlisted files and empty directories. |
| 3. Model-free startup and reads | 1.8-modules, 1.9-runtime-self-test, 4.1, 4.3 | Bind the verified service process and matched CLI to the installed payload. Check loaded modules, published lexical evidence and original source locations. |
| 4. Browser | 5 | `browser-journey.mjs` on a private service: Admin, Workbench, Help, sharing with AI agents, removal of a folder and a stopped service. [The browser journey](../../../scripts/ui-review/README.md#the-browser-journey) |
| 7. VS Code | `setup`, `update`, `views`, `investigation`, `service`, `review`, `removal`, `map-change`, `upgrade` | The installed VSIX matches its reviewed list. In a real window the extension offers setup once and does nothing after **Not now**, shows the folder list, the Workbench in the Secondary Side Bar and the Admin tab, answers what the CLI answers, opens a cited original at its lines, opens Map change from a selection, follows a service that stops and restarts, and takes over open views after an update. A declined setup review changes nothing, and AIRK works on when the extension is removed. |
| <a id="portable-record-transfer-automated"></a>9. Records | 6.10–6.12 | A v3 round trip with sender and citations intact, an import-store/4 marker, and immediate retirement after a transfer and record removal in the same service instance. |
| 10. Fixes and exit records | 8.5–8.6 | Observe a clean stop and a separately verified-PID forced stop in the health reply of the next service process. |
| 11. UI fidelity | `admin-captures.mjs`, `workbench-captures.mjs` and `editor-captures.mjs` | Compare the captures of each designed view with its study in [docs/drastically-simplify](../../drastically-simplify/README.md). |
| 12. Release images | `release-screenshots/capture.py` | Three approved images with fictional files: `airk-admin-web.png`, `airk-workbench-web.png` and `airk-workbench-vscode.png`. Each image passes the visible-text privacy guard. |

### Verdicts and evidence

A case passes when its action runs once and its required observations arrive within the operation's original deadline. Wait for a process exit, response, scoped publication, rendered state, recorded activity or file event. Keep the step label, timeout, actual elapsed time and native refusal code. A timeout, changed identity, hidden native refusal, unconfirmed cleanup, missing receipt or zero selected required cases fails the gate. Preserve partial evidence. A product failure, a harness failure and a missing input have distinct verdicts. A signed-out or unsupported agent/mode needs its native capability or authentication evidence. A signed-in supported row must complete.

UI capture produces a **REVIEW REQUIRED** verdict until the coordinator and owner review the differences. A successful harness test, mockup reconstruction or dry plan cannot supply installed observations. Release screenshot readiness also requires the privacy verdict on the pixels' visible content and controls.

## Case inventory

**KEEP** preserves the case and its assertions. **REWRITE** preserves its intent and names the change needed for 1.9. **REMOVE** names a retired check and the reason. Each selector within a range belongs to the listed disposition unless separately identified. The [installed suite sources](../../../scripts/integrated-suite) own the executable steps.

| Selector | Disposition | Actions, probes and fixtures |
| --- | --- | --- |
| 1.1 | REWRITE | Record predecessor version, resolved PATH, service identity, routing and physical free bytes in the disposable slot. |
| 1.2–1.3 | REWRITE | Check reviewed SHA-256, size and signer. Run signed setup in the isolated slot, inspect the setup receipt, completion dialog at desktop scaling and any leftovers report. |
| 1.4–1.5, 1.7 | KEEP | Resolve CLI, compare both version forms and installed pair, service status, verified health and five locations. Inspect process tree, login registration, owner and prior image absence. Case 1.7 requires sign-in startup off and no AIRK sign-in task, because a [new installation does not register it](../../../installers/CONTRACT.md). Setup keeps an earlier choice, and AIRK before 1.9.202 registered startup. For a seed whose creation receipt names such a version, 1.7 therefore requires startup on and exactly one task, also after a replacement. Pass that receipt with `-SeedReceipt` when you verify an installation without running Setup. Case 8.3 tests turning startup on. |
| 1.6 | REWRITE | Check the pinned gte revision, verification, CPU route and search/context settings. Cases 1.8–1.10 add runtime proof. |
| 2.1–2.4 | REWRITE | In an unindexed directory read the complete Help and two of its topics, the folder list, the group list, the sign-in setting and the Admin address. A search there must refuse with `scope_required`. Open the authenticated page only in the private browser. |
| 3.1–3.5 | REWRITE | Preview and apply a folder against the read-only source, refuse the same folder a second time, and observe first lexical and full readiness, file counts and sizes. From AIRK 1.10.4, the second preview must already be refused with `index_name_conflict` and the ID of the existing folder. There is then no request, so `3.2-apply` is not applicable. An earlier version must return a preview, and its apply must be refused with `index_setup_already_registered`. In both cases the ID, the binding and the catalog revision must stay the same. Find the source and Markdown files and the omitted PNG by name. Then add a small folder that the run creates, check that it is watched, and remove it. |
| 4.1–4.5 | REWRITE | Query controls cover exact identifier, behaviour, config, Markdown and lexical miss. Check class, function and dotted definitions, references, indexed lines, a document passage, a phrase, an exact match and a query with one absent word. The text form must show every result and place of the JSON form once and nothing else. A `terms` search needs every word in one passage, so the full behaviour question, the lexical miss and the query with one absent word return no result. A few words from the pin module, which no other tracked file of the fixture has, must cite it. Every other control needs a cited result. For the identifier, short behaviour, config and Markdown searches the cited lines are compared with the source file. A search of Munarium reports partial coverage with one `unsupported_format` gap of exactly the number of files in `munarium-queries.json`. That number, 247, was counted with `git ls-files` in the clean fixture at Munarium revision `e84cb7774099812378bc056d132d2782fa1b9e81`. The file lists it by extension. Use a fixture at that revision, or count again for another one. Never take the number from an AIRK reply. A search without Munarium reports complete coverage. |
| 4.7–4.8 | REWRITE | Index a small folder that the run creates, with one Markdown file and one workbook. Pause and resume its indexing. Read a known cell, whose neighbours hold other values. Create a reviewed group of two folders, compare the publications of its members, then remove the group and the folder by the IDs in their receipts, delete the folder's stored index with `airk index purge` and wait until the catalog says that nothing of it is stored. Compare the reply to a search, a line range and a document passage between the public CLI and the signed-in browser. Two reads sample freshness at different times, the browser first. Each folder's `checked_unix_ms` may differ. A folder's `state`, `reason`, `last_reconciled_unix_ms`, `changes`, `job` and `failure`, and the top-level `index_freshness`, may differ only when the CLI names a reconciliation of that folder that finished after the browser's read, and each reply's `index_freshness` must still add up to its own folders. All other values, field presence, folder identities, coverage, publications, results, citations and continuation still match. Require a continuation for the one-result search and the size-limited document passage, and no continuation for the line range. |
| 4.9 | RUN | With catalog writers idle, correct a lowercase qualifier and compare the expression with typed fields. Check a cited line and page two through the installed CLI and signed-in browser. The receipt omits expression and correction text. |
| 5 | REWRITE | Run the browser journey. It adds the folders of a fictional payout investigation in Admin and compares Find, Map change and Overview with the same reads of the CLI. |
| 7.1–7.5 | REWRITE | Install the VSIX, open a folder, ask a question, open a cited line, reopen and update. The ten [VS Code cases](../../../scripts/integrated-suite/vscode-extension.md) supply the real editor actions and receipts for these runbook steps. |
| 8.1–8.4 | KEEP | Stop/status/start/health, restart in flight, registered login action and recent logs. Bind lifecycle transitions to the disposable process identity. |
| 9.1–9.4 | REWRITE | Check that the private uninstall command refuses missing consent, default keep leaves data intact, and a reinstall into separate roots starts empty and explicitly rebuilds. Check the two-flag purge and rebuild separately. Compare fixture source bytes throughout. |
| 10.1–10.3 | REWRITE | Capture the version, health and five locations of a 1.9 predecessor, stop it and record its store files. Replace it with the candidate. Require the same install ID and program folder, new storage below that ID, and empty folder and group lists. Index a small folder in the new store and check its citation. Then compare the earlier files. |
| 11, 16 | REWRITE | Aggregate exact selected case IDs, terminal verdicts, release blockers, durations, candidate and receipt identities. Keep the visual decision with its reviewers. |
| `setup`, `update` | NEW | These VS Code cases need no AIRK. `setup` runs on a computer without AIRK: one offer, **Not now**, no second offer after a restart and an empty installation folder. `update` puts the next version beside the running one: the open Workbench and Admin go on with it, and Admin keeps one tab. |
| `views`, `investigation` | NEW | On the installed service, compare the folder list, the chosen folder, Admin, search results in order, the preview, the copied command, the citations and Map change with the CLI. |
| `map-change` | NEW | Select a symbol and press the keys, then change the buffer without saving and use the Command Palette. Map change names the symbol, the line and the unsaved changes, and shows the map of the CLI. |
| `upgrade` | NEW | Replace the extension of an earlier release by the candidate and reload the window. |
| <a id="15-keep-data-uninstall-and-copy-only-setup-decision-77"></a>15.1–15.3 | REWRITE | GUI keep and silent default keep, then purge-only and acknowledgement-only refusals followed by the jointly confirmed purge. Run all three on disposable data. |
| 15.4-gui, 15.4-silent, 15.10-inno | KEEP | Decision 193 requires a new install ID with the same folders, index, settings and cited results for readable kept data. The GUI finish page and silent result confirm reuse. Before the removal the reuse cases save keep running off, and it must still be off after reuse. The service then ends after three idle minutes, so the cases start it before they read or stop it. Case 9.2 removes a running service that nobody stopped: after reuse, before the case reads or starts anything else, `service status` must report a running, healthy service and Setup's receipt must record that start. It compares no data bytes across removal, because the running service holds those files open. Both 15.4 cases stop the service first, compare the stopped data bytes, and require Setup's receipt to record `stays_stopped` before they start it. The sign-in choice stays at its default, so these cases do not show that Setup keeps it. An unreadable registry schema requires four fresh storage folders, unchanged old data and state, and a result that names the old folders and asks the person to add them again. Neither outcome may issue an index request. |
| 15.5–15.9, 15.10-portable | REMOVE | Registered portable setup, uninstall and kept-store adoption retired. The package driver verifies extracted copies through `rk open`, private storage, browser approval and cited reads, coexistence and `rk service stop`. |
| 1.8–1.10, 10.4–10.5 | NEW | Run installed inference and enumerate loaded modules. Verify registry headers and owned sidecars before and after restart and compare the program files with the Inno inventory. |
| Installed fidelity and release captures | NEW / KEEP | Pair candidate captures with checked-in designs and record dimensions, changed bounds, hashes and review status. Generate the three privacy-checked release images: Admin in the browser, Workbench in the browser, and Workbench in VS Code. |

### Removed checks

| Selector or former operation | Disposition and reason |
| --- | --- |
| Old editor view IDs, focus/search commands, private view state and the numbered cases 12.1–12.8 and 13.1–13.20 | **REMOVE**. AIRK 1.10 has three views in VS Code: the folder list, the Workbench and Admin. The nine VS Code cases replace the numbered ones. Records, projects, recordings, agent connections and the terminal command of the extension have no page there. |
| Native Assistance operations, Answer, Studio/Planner, templates and suggestions inbox | **REMOVE** positive coverage wherever encountered. These operations have no shipping owner. Keep Workbench live turns, recipes and role fixtures, which have independent owners. |
| Device scoring accept-list, accelerator route captures and the device-specific candidate rerun | **REMOVE** because 1.9 ships CPU inference only. Keep the negative installed-module observation under requirement 3. |
| Record import from v1, and private import-store/1–/3 compatibility | **REMOVE** because current transfer requires v3 provenance. The typed refusal of an older private archive in 15.5 went with the `records` command in 1.10. |
| 390 × 844 phone-width release assertion | **REMOVE** from the installed gate because the owner made this viewport non-blocking. Keep desktop overflow, contrast and clipped-control checks. |
| Cases 5.5–5.13, 6.1–6.12 and 6A with their earlier drivers | **REMOVE**. AIRK 1.10 Admin includes [Usage](../../product/usage/usage-reporting.md), which shows calls and failures by agent, tool and folder for seven or thirty UTC days. The earlier Records, console and agent-turn cases do not test the current page. |
| Owner-install displacement, recovery of the owner's catalog, and edits or trust checks in munarium for 6A | **REMOVE** from execution. The authorized installation and payout workspace are disposable. Read-only retrieval controls can still use munarium. |

## Driver and fixture inventory

The table includes the normal entry points, supporting probes and fixtures. The selector table above contains the individual journeys that use them. Paths below are relative to `scripts/integrated-suite` unless they start with `ui-review/` or `release-screenshots/`, both under `scripts/`.

| Disposition | Driver, probe or fixture | Steps covered |
| --- | --- | --- |
| NEW | `installed-probe.ps1`, `private-archive.py` | Observe the verified process, archive marker and program census. |
| REWRITE | `Invoke-IntegratedSuite.ps1` | Candidate and predecessor binding, signature, setup exit and receipt, CLI resolution, scheduled task action, executable tree and SID, health, storage, readiness and lifecycle. Runs native/text/JSON comparisons, records argv, CWD, elapsed time and stderr, and reports dependencies and cleanup. Bind operations to the disposable installation and reject an empty selection. |
| KEEP | `munarium-queries.json` | Six search controls, three symbol controls, source lines in the pin module, a Markdown passage, an absent binary and the number of Munarium files in unsupported formats. Run source reads against the indexed revision. Use the independent watch, smoke and unindexed scratch folders for mutations. |
| REWRITE | `compare-reads.py` | `evidence` compares one public CLI reply with the browser's `evidence.read` reply to the same request. `evidence-text` compares the text and JSON forms. `text` serves only the extension driver and goes when that moves. |
| NEW | `ui-review/browser-journey.mjs`, `admin-steps.mjs`, `workbench-steps.mjs` | The one browser driver, and the steps that it shares with the fixture tests and captures. |
| REWRITE | `chromium-admin.mjs` | Section 4.8 sends three `evidence.read` requests from the selected private Playwright Chromium profile. Set AIRK_BROWSER to its absolute executable and pass its signed-in CDP port. The browser journey owns the pages. |
| RETIRE | Terminal ACP full-access probe | Trim closed this terminal agent-execution route. The existing protected read suites cover cited reads and scope revocation. |
| REWRITE | `Invoke-ExtensionSuite.ps1`, `extension-suite.mjs` | The VSIX digest, the binding to the disposable installation, private profiles and extension folders, the nine cases and one receipt for each. An empty selection fails. |
| REWRITE | `extension-inventory.py`, `editor-window.mjs`, `editor-holder.cjs` | Compare archive and installed bytes and notices. Start a private VS Code window, find the pages of AIRK in it, press keys, run commands, answer notifications, take pictures and close it. |
| NEW | `ui-review/editor-steps.mjs`, `ui-review/editor-journey.mjs` | What a person does in the pages, compared with the CLI. The journey runs the steps on the compiled pages in Chromium against a private service. The extension suite runs the same steps in a VS Code window. |
| REWRITE | `Invoke-KeepDataSuite.ps1`, `KeepDataSuite.Support.ps1`, `KeepDataSuite.Cases.ps1`, `keep-data-evidence.py` | Run 9 and 15 with an owned source, install/data/cache/state/log roots, future-format database and fresh controls. Preserve signature, the two-flag matrix and independent file census. Kept Inno adoption remains an explicit investigation. Remove displacement of the working installation. |
| KEEP | `package.json`, `package-lock.json` | The pinned Playwright of `scripts/user-scenarios/browser_session.mjs`. |
| REWRITE | `README.md`, `vscode-extension.md` | Replace candidate-specific instructions with disposable fixture invocation, the binding of each host and current automated selectors. |
| REWRITE | Driver runbook | Verify the isolated slot, source revision, space reservation, pinned tools, candidate digests and subscription status. See the driver runbook for selectors and inputs. |
| REWRITE | `release-screenshots/capture.py`, `capture-web.mjs`, `capture-vscode.mjs`, `README.md` | Three named release PNGs of Admin and Workbench in the browser and Workbench in VS Code, with a fictional folder in a disposable installation. |
| KEEP | `release-screenshots/visible-text.json`, `visible-text-cases.json`, `visibleText.cjs` | Check the visible page text and displayed controls of every picture against one policy. Safe examples include the folder of the run. Unsafe examples cover local paths, UNC and unrelated catalog names. |
| REWRITE | `extension-suite.test.mjs`, `Test-KeepDataSuite.ps1` | Harness controls for selector coverage, refusal matching, teardown, deadlines, parity, fixture reconciliation, process attribution and keep/purge flags. Add negative controls for new evidence wherever an empty or unrelated result could pass. |
| KEEP | `release-screenshots/capture-web.test.mjs`, `capture-vscode.test.mjs`, `visibleText.test.cjs`, `scripts/tests/test_release_screenshots.py` | Refuse a page that shows private text and a picture of a window with a notification or an Extension Development Host. Check that a run removes its folder and index. |
| REWRITE | `scripts/tests/test_compare_reads.py` | Comparator controls. |

### Receipt probes within the numbered cases

Each probe inherits its case's disposition. Repeated probes keep the selected query, index, member, mode or startup observation in their receipt ID.

| Group | Probe sequence |
| --- | --- |
| Install | `preinstall-cli-resolution`, `1.1-path/install/service/disk/mcp-routing`, installer signature/digest, silent or interactive setup, retained leftovers and dialog, installed CLI resolution and setup receipt, `1.4-path/version-flag/version`, `1.5-status/health/inventory`, `1.6`, `1.7-login/processes`. |
| Unindexed | `2.1-topics/cli/overview` Help, `2.2-library/projects/settings`, `2.3-url/open/signed-in`, `2.4` typed refusal. |
| Index | `3.1-catalog/create` or resume, preview and apply, `3.2-preview/unchanged` for the duplicate, with `3.2-apply` before AIRK 1.10.4, `3.3-poll/ready/size`, `3.4-files`, `3.4-info` for each file kind, `3.5-watch`. |
| Read | Record the text and JSON forms of each control and compare them. `4.3` includes a PDF only when the corpus has one. `4.5-phrase/exact/lexical-and` are the match controls. |
| Set and parity | `4.7-names/group-names` stop the run when a fixture name exists already. `4.7-fixture/setup/smoke-poll` index the created folder, `4.7-pause/resume` and `4.7-office` use it, and `4.7-set` reviews and applies a group and reads across it. The cleanup reads the receipt of the exact request after an uncertain reply, finishes a change that still waits, and removes only the IDs in the receipts. `4.8-bookmark/i3`, then `4.8-search/lines/document` and their comparisons. Run 4.9 with the same signed-in private browser for expression correction, typed-field parity, cited line and continuation. |
| Lifecycle | `8.1-stop/status/start/health`, `8.2-search/restart/overlap`, `8.3-before/saved/on/registration/task/off` and login outcome, `8.4-logs`. |
| Upgrade | `10-before-version/health/inventory/stop/store`, `10-candidate`, `10-upgrade`, `10-after-version/health/inventory/library/groups`, `10.3-setup/search/read` and its cleanup, `10-after-store`, `10.4-opened/restart/healthy/reopened`, `10.5-census`. |
| Editor fixture lifecycle | Start the private editor, wait for readiness, inspect extension activation and prompts, open and read the renderer, close, check process exit. Each case has its own private profile, folder and receipt. |
| Agent fixture lifecycle | Record capabilities and saved levels, create payout index/set, inspect preview and attachment, confirm, observe direct process and descendants, capture events and usage, respond to applicable permission, Stop, reopen, render retained pages, verify workspace and permission state, remove set and retire index. Deterministic client permission and folder-trust startup fixtures are recorded separately. |
| Keep-data | Capture empty or indexed baseline, validate all five locations and integration, run selected uninstall flags, capture retained or removed roots, compare source hashes and kept database controls, admit the successor, wait for native readiness and compare evidence. |

## Changes for AIRK 1.10

AIRK 1.10 replaced the public commands and their replies, and starts new storage when it replaces 1.9. These checks of the command suite ended or moved.

| Former check | Reason, and where the requirement is now |
| --- | --- |
| Library, index and search carried over from the predecessor (section 10) | A replacement never opens the earlier store. [Decision 179](../../campaigns/workbench-v2/decisions.md#decision-179--fresh-managed-storage-when-replacing-19x). Section 10 checks that the new store is empty and the old files are untouched. |
| Wait for startup reconciliation after the upgrade, and the `rollback` journal probe | Both observed the converted predecessor store. |
| Separate progress command (3.3) | `airk index status` reports progress in the same reply. |
| Outline, relations, imports, facts and code facts (4.2–4.4) | The public CLI has no such command. `airk read --outline` refuses until its own part of 1.10 lands. |
| Repository map (3.4) | The command is retired. |
| Parse details of a file (3.4) | The public file search returns the file and its content hash. The native file record keeps the parse details. |
| Search modes and their routes (4.5) | The public CLI has no mode option. The match controls replace the lexical mode. |
| Set created by folder setup, and its cleanup (4.7) | Folder setup no longer creates a group. |
| Agent reads compared with the CLI (4.8) | An agent sees only what its rules allow, so its reply is not comparable with an owner's. The agent comparison returns with the 1.10 agent tools. |
| Older private archive refusal (15.5) and the saved scoring switch (9 and 15) | The `records` and `scoring` commands are retired. The keep-data suite now requires the saved watch choice of its folder to survive. |

### Open before the final round

- With a signed version from 1.9.204, cases 9.2 and 15.4 verify reuse under Decision 193. No installed case shows that reuse keeps a chosen sign-in startup. Case 15.10-inno verifies separate fresh storage and checks the old data and state bytes independently.
- The package driver's same-format upgrade case uses separately authenticated predecessor and candidate artifacts and requires sign-in startup on before upgrade. A usable 1.9.202 Windows seed and live retention verdict remain pending.

### Commands and storage by build

A driver never guesses the commands or folders of an installation. It reads the version in the verified installation record and looks it up in [`artifact-contracts.json`](../../../scripts/artifact-contracts.json), which the PowerShell and Python drivers share.

| Installed version | Commands | Storage |
| --- | --- | --- |
| Before 1.9.201 | The commands of 1.9 | Directly below the selected folders |
| 1.9.201 | The commands of 1.9 | `trim/<install ID>` below the selected folders |
| From 1.9.202 | The public commands with `--json` | `trim/<install ID>/state-3` below the selected folders |

### Store census

[`store_census.py`](../../../scripts/integrated-suite/store_census.py) records the four storage roots of the stopped predecessor and compares their files after replacement. State, cache and log files carry a SHA-256. Cache and log folders may be empty. Index files can be many gigabytes, so they carry their size, modification time and file identity. A removed file or a changed one fails the case. Only the receipts and the login registration that setup itself writes may change.

## Running the installed gate

Use the [driver runbook](../../../scripts/integrated-suite/README.md) for artifact inputs, isolated slot binding and selectors. Ordinary editor launches use private user and extension directories, the workspace-trust disable flag and a seeded private profile. Every VS Code case keeps its own profile, and a notification that the case does not expect fails it. Allow the graphical installer window for 15.1 and 15.4-gui. For 15.4-gui wait on Finish until the runner records the visible confirmation, then close Setup.

Pass the disposable seed CLI and setup receipt ID to every runner. Windows exposes a single install pointer, HKCU registration, user PATH and service task for the executing user. Stage this gate in an isolated Windows environment with the reviewed non-default seed already registered. Keep-data removes that seed with default keep, verifies the empty slot and exercises its fixture successors. The runner refuses the owner’s default location and a mismatched seed. Section 10, case 1.3 and keep-data also require the [receipt that was written when the seed was created](../../../scripts/integrated-suite/README.md#before-running). If the working install occupies the slot, leave it in place and provision the isolated environment.

Section 1 checks the installed service and client identities and loaded modules. Section 4 checks the published lexical results.

## Harness validation and remaining qualification

**AIRK 1.8.230–1.9.0 qualification record.**

The Windows execution identity and default owner matched the logged-in human. Browser tests used private Edge fixtures. The installed candidate, owner editor profile and subscription CLIs were outside this validation run.

| Check | Local result |
| --- | --- |
| Browser, editor, release captures, profile ownership and shared mailbox | Fixture unit runs exercise Playwright waits, note saving, exit receipts, private profiles and native cleanup. The immutable shared mailbox passed 20 consecutive invocations of its six tests. |
| Agent, fidelity, read parity and screenshot privacy controls | Python unit runs cover raw permission selection through saved-trail validation, mode completeness, typed refusals, the 14 role references, read envelopes and visible text. |
| Installation and CPU controls | PowerShell tests exercise explicit seed binding, all three CPU receipts, rejection of a failed model smoke check or nonfinite scorer logit, and 35 keep-data checks. |
| Installed dry run, UI review and release images | Pending at this harness checkpoint. See the publication update above for the subsequent installed checks and selected gallery. |

## Independent review corrections

**AIRK 1.8.230–1.9.0 qualification record.**

| Review item | Change and verification |
| --- | --- |
| Antigravity 1 and Grok B3 | Section 1 binds the service PID and requires a passing receipt for each CPU case. Tests cover a missing PID, missing or skipped cases, a failed smoke command and a nonfinite gte logit. |
| Antigravity 2 | Cases 13.5 and 13.7 use the settled Workbench search. A unit test selects its hit, confirms the saved evidence and exercises the rejected-search path. |
| Antigravity 3 | Case 6A.9 sends a synthetic URL through a real native permission title or reason. The unit control selects an offered denial by its fixture target before following its decision ID through the saved prompt and resolution. |
| Antigravity 4 and Grok N3 | Generic adapter outages fail. Native signed-out and unsupported states remain explicit. Claude 6A.5 requires the exact child refusal before admission. Mode coverage rejects missing, skipped or unqualified rows. The default includes 6A.3-edit. |
| Antigravity 5 and Grok N6 | Each installed entry point binds the seed before mutation. The keep-data runner retires only that seed and its own fixture installations. Binding tests cross CLI paths, install IDs, the protected default program and an independently located state directory. |
| Antigravity 6 | Case 6.6 checks the selected option text, request selection, returned member IDs and nonempty hits in a two-index fixture. |
| Antigravity 7 | Fidelity pairs cover the five Admin pages, project shell, Workbench search, Records and Compose, the three editor views and the captured component for all 14 images2 boards. The owner report names the light-only reference. Optional I4 full-scene pairs carry separate provenance. |
| Antigravity 8 | Case 13.10 resolves the project names from the catalog, compares the visible scope label, rejects raw IDs and binds the display to the returned index selection. |
| Antigravity 9 and Grok N2 | The clean live Service surface must contain no exit warning. Logs and Jobs filter historical rows by instance. |
| Antigravity 10 and Grok N8 | Browser waits and polling report the named step, timeout and elapsed time. Keep-data polling reports the same fields. The unused token in the expiry case waits for the server’s real time-to-live. |
| Antigravity 11 | Stop uses the native F8 shortcut as soon as the answer and mode-specific evidence are ready. Early settlement is recorded and cannot satisfy 6A.4. Full-access and Automatic check the rendered payout change row and its saved event. |
| Antigravity 12 and 13 | The release editor preserves the primary failure during modal diagnosis. Default editor runs omit 12.4, and a selected skipped case fails. |
| Antigravity 14 and Grok N1 | Runbooks describe the shipped composer, installed Admin Records screenshot, offline CLI recovery and Management’s reviewed Start. The standalone Edge probe now performs only its current I3 parity operation. |
| Antigravity 15 | The extension verifier checks an independent list of 91 sealed paths plus its required images, notices and license assets against the actual VSIX. |
| Grok N4, N5 and N7 | The scoring model and revision are pinned in an acceptance fixture. Shim retirement protects a second foreign file throughout. A selected 4.8 without its private Admin debug port writes a typed failure. |
| Both mailbox reviews | Publication gives each sequence its own immutable file. Twenty consecutive runs of all six mailbox tests passed, including a held Windows reader, colliding publishers and concurrent new sequences. |

The worker used local repository tools because no AIRK MCP binding was available.

The Windows unit run passed 87 Node tests, 33 integrated Python tests, 14 read-comparison tests, one screenshot text-policy test, 35 keep-data checks and the binding controls. The repository and whitespace checks passed. Installed execution, paid adapters, candidate PNGs and owner visual approval were pending at this unit-test checkpoint. To run the build’s optional editor checks against the verified seed, use `scripts/build-windows.ps1 -RunEditorTests -Airk $seedCli -DisposableInstallId $seedInstallId`.
