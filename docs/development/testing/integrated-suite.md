# Installed AIRK qualification

Run the gate against the coordinator's candidate and predecessor in a disposable, isolated Windows installation. Record the installer, portable ZIP, CLI, sign-in helper and VSIX identities. Section 10 replaces a 1.9 predecessor. Its folders stay on disk and are not read. Create fixture indexes, sets and payout workspaces for mutations.

**AIRK 1.10, 20 December 2026.** The command suite and the keep-data suite use the public `airk.cli/1` commands and the 1.10 storage folders. They have not run against an installed 1.10 candidate. [What changed and what is open](#changes-for-airk-110). The browser and extension drivers still use the 1.9 commands until their own parts of 1.10 land.

**Execution status on 10 December 2026.** The test branch is based on merged revision `c799f42fc`. The candidate 1.8.230 installed run, four release PNGs and visual acceptance decision remain pending.

**Publication update, 13 December 2026.** The later 1.8.233 Windows suite recorded 66 passes, 22 failures or unresolved cases, 33 unreached cases and one retired selector. The 1.8.234 check covered retained data, a scored CLI search and VSIX installation. The published gallery has five approved images, including VS Code Management in addition to the original four capture surfaces. [Installed evidence](../../releases/release-1.9.0.md#validation) · [Published gallery](../../releases/release-1.9.0.md#screenshots)

<a id="11-release-gate-for-190"></a>

## Gate coverage

| Requirement | Cases and surfaces | Evidence required for a verdict |
| --- | --- | --- |
| 1. Install | 1.1–1.7, 9.1–9.4, 15.1–15.10 | Signed installer and correct portable ZIP digest, native setup receipt, installed pair and version, verified service, and a successful indexed read on both installation paths. |
| <a id="10-in-place-upgrade"></a>2. Upgrade | 10.1–10.3, 10.4 WAL and 10.5 program census | A running 1.9 predecessor before replacement. Afterwards the program folder and install ID are the same, storage is new and empty, and every earlier data and state file is still in place. The new registry and both live sidecars have the human SID, and reopening preserves WAL. Verify packaged files against the independent inventory and the uninstaller EXE and DAT against the handoff. A same-base Inno messages file must be a regular file owned by the human SID, with one link and no alternate streams. Reject unlisted files and empty directories. |
| 3. Model-free startup and reads | 1.8-modules, 1.9-runtime-self-test, 4.1, 4.3 | Bind the verified service process and matched CLI to the installed payload. Check loaded modules, published lexical evidence and original source locations. |
| 4. Admin web | 5.1–5.10, **NEW** 5.11 jobs/policy and 5.12 project shell | Observe setup, readiness, owner-specific duplicate refusal and retirement. Exercise the Service review and confirmation controls and observe automatic refresh. Inspect Jobs, Logs, Usage and the Indexes link from the project pages on a desktop viewport. |
| 5. Workbench web and console | 6.1–6.11, **NEW** 6.12 set change and refresh | Drive both interfaces through Search, evidence, citation, explicit recipe save/reopen, outgoing preview and attachment inspection. Read Records across two distinct members. Exercise set-only scope and change the catalog after review. Check the stale refusal, refresh and subsequent read against the actual members. |
| 7. VS Code | 12.1–12.8, 13.1–13.11, 13.12 operator check, **NEW** 13.13–13.18 | Inspect the installed VSIX contribution rosters. Click the activity-bar entry to open the main Workbench. Exercise Workbench, Management and Help, live appearance propagation, reviewed lifecycle on one open Management panel, two windows on one index, applied scope, display names and opening citations. |
| 8. Concurrent reads | **NEW** 4.9 | Overlap bounded search and Records reads, index setup, retirement and maintenance in the disposable service. Prove overlap from observed events. Retain each client outcome and the native raw service export for that interval. Require nonzero reads of both classes and zero qualifying read failures. |
| <a id="portable-record-transfer-automated"></a>9. Records | 6.10–6.12, 13.11 | A v3 round trip with sender and citations intact, an import-store/4 marker, and immediate retirement after a transfer and record removal in the same service instance. |
| 10. Fixes and exit records | 12.8, **NEW** 6A.9 trail guidance, 8.5–8.6 exit records and 5.13 | A benign guidance URL survives and credential canaries disappear from the retained trail. The owned PATH shim is removed and a foreign file survives byte for byte. Observe a clean stop and a separately verified-PID forced stop, then compare the exit observation across each shipping surface that displays it. |
| 11. UI fidelity | 5.1, 5.12, 6.9, 13.14 and the fidelity comparator | Capture Workbench, Management, Help, Admin and browser project pages in each applicable appearance. Pair each candidate capture with its approved design, including images2 role boards. List differences in content, placement, controls, typography and appearance for coordinator and owner review. |
| 12. Release images | Four outputs of `release-screenshots/capture.py` | Four release PNGs of fictional Admin, browser Workbench, editor Workbench and console, respectively. Each passes the visible-text privacy guard. Retain capture hashes, guard outcomes and fixture teardown evidence in the private report. |

### Verdicts and evidence

A case passes when its action runs once and its required observations arrive within the operation's original deadline. Wait for a process exit, response, scoped publication, rendered state, recorded activity or file event. Keep the step label, timeout, actual elapsed time and native refusal code. A timeout, changed identity, hidden native refusal, unconfirmed cleanup, missing receipt or zero selected required cases fails the gate. Preserve partial evidence. A product failure, a harness failure and a missing input have distinct verdicts. A signed-out or unsupported agent/mode needs its native capability or authentication evidence. A signed-in supported row must complete.

UI capture produces a **REVIEW REQUIRED** verdict until the coordinator and owner review the differences. A successful harness test, mockup reconstruction or dry plan cannot supply installed observations. Release screenshot readiness also requires the privacy verdict on the pixels' visible content and controls.

## Case inventory

**KEEP** preserves the case and its assertions. **REWRITE** preserves its intent and names the change needed for 1.9. **REMOVE** names a retired check and the reason. Each selector within a range belongs to the listed disposition unless separately identified. The [installed suite sources](../../../scripts/integrated-suite) own the executable steps.

| Selector | Disposition | Actions, probes and fixtures |
| --- | --- | --- |
| 1.1 | REWRITE | Record predecessor version, resolved PATH, service identity, routing and physical free bytes in the disposable slot. |
| 1.2–1.3 | REWRITE | Check reviewed SHA-256, size and signer. Run signed setup in the isolated slot, inspect the setup receipt, completion dialog at desktop scaling and any leftovers report. |
| 1.4–1.5, 1.7 | KEEP | Resolve CLI, compare both version forms and installed pair, service status, verified health and five locations. Inspect process tree, login registration, owner and prior image absence. |
| 1.6 | REWRITE | Check the pinned gte revision, verification, CPU route and search/context settings. Cases 1.8–1.10 add runtime proof. |
| 2.1–2.4 | REWRITE | In an unindexed directory read the complete Help and two of its topics, the folder list, the group list, the sign-in setting and the Admin address. A search there must refuse with `scope_required`. Open the authenticated page only in the private browser. |
| 3.1–3.5 | REWRITE | Preview and apply a folder against the read-only source, refuse the same folder a second time, and observe first lexical and full readiness, file counts and sizes. Find the source and Markdown files and the omitted PNG by name, and check the watch of the folder. |
| 4.1–4.5 | REWRITE | Query controls cover exact identifier, behaviour, config, Markdown and lexical miss. Check class, function and dotted definitions, references, indexed lines, a document passage, a phrase, an exact match and a query with one absent word. The text form must show every result and place of the JSON form once and nothing else. Each control needs a cited result, and the cited lines are compared with the source file. |
| 4.7–4.8 | REWRITE | Index a small folder that the run creates, with one Markdown file and one workbook. Pause and resume its indexing. Read a known cell, whose neighbours hold other values. Create a reviewed group of two folders, compare the publications of its members, then remove the group and the folder by the IDs in their receipts. Compare the complete reply to a search, a line range and a document passage between the public CLI and the signed-in browser. |
| 5.1–5.4 | KEEP | Compare Overview, Service, Storage, Logs and Recovery with CLI. Browse library and detail, cancel a setup draft, create/search/retire the owned fixture, prove duplicate-name and occupied-storage refusals, open a search citation. |
| 5.5 | REWRITE | Verify CPU model status, settings, switching and restoration through the current controls. |
| 5.6–5.7 | REWRITE | Filter two Help topics and compare Usage with the independent CLI report. |
| 5.8 | REWRITE | Exercise Stop and Restart review/confirmation and the documented Start route. Observe disconnect, status refresh, renewed sign-in and replacement instance. Record which surface performed each action. |
| 5.9–5.10 | KEEP | Refuse unauthenticated and consumed entry URLs. Compare the complete original native body for identical read requests across I1, I3 and MCP. |
| 6.1–6.4 | REWRITE | Compare console and CLI citations at 80 and 120 columns, verify browser result order and exact evidence, and reopen the saved search and note. |
| 6.6 | REWRITE | Use two distinguishable members. Compare whole-set and selected-member results, displayed scope and native selection. |
| 6.8 | KEEP | Interrupt an in-flight search on the private service. Check the retry state, original diagnostic, retained scope and result after an explicit retry. |
| 6.9 | REWRITE | Capture Search and the decision review in desktop appearances. |
| 6.10–6.11 | KEEP | Browse titles across two indexes, compare class/retention filters, page to the terminal cursor, inspect withheld fields, review and download a mixed-index note and verify narrowing. |
| 6A.1–6A.2 | REWRITE | Use a fictional payout question once per supported mode. Bind packet and process tree to the adapter, validate the answer against both rejection rules, reopen the retained AIRK tool events, provenance, refusal and continuation. |
| 6A.3 and 6A.3-edit | REWRITE | Exercise edit refusal, permission denial and an allowed edit in their supported modes. Compare before/after fixture files and the decision 88 “Changed during this turn” rows. Restore only the fixture. |
| 6A.4–6A.5 | REWRITE | Request Stop on a live turn, witness cancellation and descendant exit. Retain the managed-child roster, cap and refusal controls where supported. Record any already-approved client limitation precisely. |
| 6A.6–6A.7 | REWRITE | Reopen the actual recording at both console widths/themes and in web, including citations and permissions. Preserve the separate deterministic edit-permission and trust-startup controls. A fixture-client run never supplies a live-agent verdict. |
| 7.1–7.5 | REWRITE | Install the VSIX, open one and multiple roots, search selection, open a cited line, reopen and uninstall. Cases 12–13 supply real editor actions and receipts for these five runbook steps. |
| 8.1–8.4 | KEEP | Stop/status/start/health, restart in flight, registered login action and recent logs. Bind lifecycle transitions to the disposable process identity. |
| 9.1–9.4 | REWRITE | Exercise default keep, reinstall and adoption, two-flag purge and explicit reindex using fixture data. Prove source bytes unchanged. Use an isolated installation slot throughout. [Adoption is an open question for 1.10](#open-before-the-final-round). |
| 10.1–10.3 | REWRITE | Capture the version, health and five locations of a 1.9 predecessor, stop it and record its store files. Replace it with the candidate. Require the same install ID and program folder, new storage below that ID, and empty folder and group lists. Index a small folder in the new store and check its citation. Then compare the earlier files. |
| 11, 16 | REWRITE | Aggregate exact selected case IDs, terminal verdicts, release blockers, durations, candidate and receipt identities. Keep the visual decision with its reviewers. |
| 12.1–12.3 | REWRITE | Verify VSIX digest, payload, notices, manifests, installed contents, publisher and new contribution roster. Activate in a fresh profile with a running or stopped service, then reconnect. |
| 12.4–12.7 | KEEP | No-service manual instructions, “Not now”, missing release refusal, incompatible/damaged install evidence, upgrade over an older compatible VSIX, and uninstall leaving the verified service and PATH intact. |
| 12.8 | REWRITE | Introduce original owned shim bytes and an independent foreign-file control in the isolated profile. Assert removal/retention and final executable resolution. |
| 13.1–13.5 | REWRITE | Show ready indexes across single/multiple roots. Run three searches through the main Workbench, compare full raw reads, open the exact citation, search an editor selection, save and reopen its note. |
| 13.6–13.8 | REWRITE | Open Help without a folder, reload/reopen the same installation and recover saved material. Toggle scoring, compare order against the CLI and restore settings. |
| 13.9–13.10 | REWRITE | Observe flight through Stop/Start, preserve the diagnostic and require a fresh recovered search. Compare folder or set-only grant, actual native read and displayed scope. |
| 13.11 | KEEP | Browse class/project without an item ID and compare the complete Review notes export with the owner read across both indexes. |
| 13.12 | OPERATOR | Exercise the VS Code Import in browser handoff and verify that the exact project's Local records opens signed in. The 6.11 native lane owns the v3 round trip. [N15 steps and evidence](../../../scripts/integrated-suite/vscode-extension.md#1312-browser-import-handoff) |
| <a id="15-keep-data-uninstall-and-copy-only-setup-decision-77"></a>15.1–15.3 | REWRITE | GUI keep and silent default keep, then purge-only and acknowledgement-only refusals followed by the jointly confirmed purge. Run all three on disposable data. |
| 15.4 GUI and silent, 15.5–15.8 | REWRITE | Adopt kept data with installer GUI and silent; fresh portable, installer-to-portable, portable-to-portable and portable-to-installer. Compare the folder list, index status and complete search replies. [Adoption is an open question for 1.10](#open-before-the-final-round). |
| 15.9, 15.10 installer and portable | REWRITE | Test the occupied fixture install slot and unreadable-format refusals. Check preserved data after each. |
| 1.8–1.10, 10.4–10.5 | NEW | Run installed inference and enumerate loaded modules. Verify registry headers and owned sidecars before and after restart and compare the program files with the Inno inventory. |
| 4.9 | NEW | Overlap search and Records with index setup, retirement and maintenance. Retain per-code counts, offending service rows, client counts and service identity. |
| 5.11–5.13, 8.5–8.6, 13.17 | NEW | Observe Jobs, Logs and the project shell. Compare CLI status and logs, Admin Service and Logs, and Management Service and Jobs for the same clean or forced replacement instance. |
| 6.12 | NEW | Remove a membership after review. Require stale browser scope and console request refusals, compare refreshed Records with the surviving member and save, reopen and remove a console recipe. |
| 6A.9 | NEW | Request synthetic guidance in the native Codex file-change reason or Copilot tool title. Bind the raw request and saved decision to the denied fixture write, and check that the URL survives with the synthetic token masked. Claude exposes fixed permission labels. At least one guidance case must pass. |
| 13.13–13.16, 13.18 | NEW | Activate from the activity bar, switch both appearances with three panels open, reconnect on the same Management panel, run two windows on one index and observe unattended Restricted Mode. |
| Installed fidelity and release captures | NEW / KEEP | Pair candidate captures with checked-in designs and record dimensions, changed bounds, hashes and review status. Generate four privacy-checked release images. |

### Removed checks

| Selector or former operation | Disposition and reason |
| --- | --- |
| Old editor view IDs, focus/search commands and private view state in 7 and 13 | **REMOVE** the secondary sidebar and Explorer checks. Those hosts were retired. The scoped read, selection, context, reconnect and citation checks have successors in 12–13. |
| Native Assistance operations, Answer, Studio/Planner, templates and suggestions inbox | **REMOVE** positive coverage wherever encountered. These operations have no shipping owner. Keep Workbench live turns, recipes and role fixtures, which have independent owners. |
| 13.12 exact portable Records request in VS Code | **REMOVE**. The 10 December decision keeps exact native operations in the CLI. Browser Workbench owns portable transfer in Local records. Keep the v3 assertions through the native CLI in 6.11 and check the editor's N15 handoff separately. [Owner decision](../../campaigns/workbench-v2/ui-fix-inventory.md#owner-decisions-on-the-interface) |
| Device scoring accept-list, accelerator route captures and the device-specific candidate rerun | **REMOVE** because 1.9 ships CPU inference only. Keep the negative installed-module observation under requirement 3. |
| Record import from v1, and private import-store/1–/3 compatibility | **REMOVE** because current transfer requires v3 provenance. The typed refusal of an older private archive in 15.5 went with the `records` command in 1.10. |
| 390 × 844 phone-width release assertion | **REMOVE** from the installed gate because the owner made this viewport non-blocking. Keep desktop overflow, contrast and clipped-control checks. |
| Owner-install displacement, recovery of the owner's catalog, and edits or trust checks in munarium for 6A | **REMOVE** from execution. The authorized installation and payout workspace are disposable. Read-only retrieval controls can still use munarium. |

## Driver and fixture inventory

The table includes the normal entry points, supporting probes and fixtures. The selector table above contains the individual journeys that use them. Paths below are relative to `scripts/integrated-suite` unless they start with `ui-review/` or `release-screenshots/`, both under `scripts/`.

| Disposition | Driver, probe or fixture | Steps covered |
| --- | --- | --- |
| NEW | `installed-probe.ps1`, `private-archive.py`, `combined-load.mjs`, `console-set.py`, `previous-exit.cjs` | Observe the verified process, registry, archive marker, program census, load interval, previous exit and changed set membership. |
| NEW | `unattended-editor.cjs`, `ui-review/installed-fidelity.py` | Seed private trust policy, diagnose blocking dialogs and pair installed PNGs with design references. |
| REWRITE | `Invoke-IntegratedSuite.ps1` | Candidate and predecessor binding, signature, setup exit and receipt, CLI resolution, scheduled task action, executable tree and SID, health, storage, readiness and lifecycle. Runs native/text/JSON comparisons, records argv, CWD, elapsed time and stderr, and reports dependencies and cleanup. Bind operations to the disposable installation and reject an empty selection. |
| KEEP | `munarium-queries.json` | Five search controls, three symbol controls, source lines in the pin module, a Markdown passage and an absent binary. Run source reads against the indexed revision. Use the independent watch, smoke and unindexed scratch folders for mutations. |
| REWRITE | `compare-reads.py` | `evidence` compares one public CLI reply with the browser's `evidence.read` reply to the same request. `evidence-text` compares the text and JSON forms. `text`, `same`, `health`, `citations`, `workbench-search` and `parity` serve only the browser and extension drivers and go when those move. |
| REWRITE | `Invoke-BrowserSuite.ps1`, `browser-suite.mjs`, `browser-common.mjs` | Resolve bound CLI and version, select journeys, set deadlines, allocate profiles and case directories. Check child exit, scope/instance, HTTP and native errors, retained command evidence and shared 5.3/6.4 fixture teardown. |
| KEEP | `browser-edge.mjs`, `browser-signin.mjs` | Require an explicit `-Edge` executable for the installed browser suites. Launch private Edge in its owned job and verify exact loopback listener/PID, mint and redeem brief single-use Admin and project helper entries, suppress secrets from receipts, close contexts/job and prove process exit. |
| REWRITE | `browser-evidence.mjs` | Capture rendered text, screenshot, visible controls, overflow/contrast, console exceptions and failed requests. Accept only the exact expected typed refusals or outage requests. Retain teardown and deadline failures. Exercise desktop layouts. |
| KEEP | `browser-process-monitor.mjs`, `browser-process-tree.py` | Identify scoped service descendants by PID and creation time, sample transient launches, observe job closure, reject unexpected agent launches during preview, and exclude unrelated Orca/OS processes. |
| REWRITE | `browser-admin.mjs`, `browser-workbench.mjs`, `browser-console.py` | 5.1–6.9. Use the named desktop pages, CLI controls and private terminal described above. The cancel, duplicate, occupied-storage, search-recipe, note and service-outage fixtures retain independent cleanup. |
| REWRITE | `browser-records.mjs`, `records-cases.cjs` | 6.10–6.12 and 13.11. Seed a reviewed project over two independently indexed roots with distinct notes and mixed citations. Test one-row scans, cursor termination, missing and duplicate rows, and narrow exports. In 6.11, run the native v3 review, refusal, import, archive marker, reopen, re-export, duplicate detection, removal and same-instance fixture retirement after the browser download. |
| KEEP | `browser-gate-fixture.mjs` | Private I4 control `wb_probe` in `api/probe.rs`, single membership, real indexed citation, owning recipe picker and preview process guard. This smoke run supplies component evidence. |
| REWRITE | `edge-admin.mjs` | Section 4.8 sends three `evidence.read` requests from the selected private browser. The Playwright Admin cases own the page journeys. |
| RETIRE | Terminal ACP full-access probe | Trim closed this terminal agent-execution route. The existing protected read suites cover cited reads and scope revocation. |
| REWRITE | `Invoke-ExtensionSuite.ps1`, `extension-suite.cjs` | Digest and install-record validation, version pairing, private profile/extension directory, isolated test extension, fixture Home, bootstrap prompts and candidate VSIX install. Reject absent inputs, lost diagnostics or an empty gate selection. |
| REWRITE | `extension-inventory.py`, `extension-window.cjs`, `extension-cases.cjs` | Compare archive and installed bytes, notices and decoder identity. Exercise real command/DOM paths, checked mailbox, renderer observations, opened file and line, restart, reload, screenshots, process roster and teardown. Cover case 12.8 with both kinds of shim bytes. |
| REWRITE | `extension-driver/package.json`, `extension-driver/test.cjs` | Private driver exposes its limited command roster, activation, editor location and selection, bootstrap and mailbox actions. Replace commands for retired views with shipped product commands. Keep the empty-release response fixture outside shipping activation. |
| KEEP | `extension-fixture.cjs` | Review/create an exact fixture identity, reconcile an uncertain setup outcome without replay, wait for indexing and verify the matching set deletion and index retirement before releasing scratch. |
| REWRITE | `Invoke-KeepDataSuite.ps1`, `KeepDataSuite.Support.ps1`, `KeepDataSuite.Cases.ps1`, `keep-data-evidence.py` | Run 9 and 15 with an owned source, install/data/cache/state/log roots, future-format database and fresh controls. Preserve signature, two-flag matrix, adoption and independent file census. Remove displacement of the working installation. |
| KEEP | `package.json`, `package-lock.json` | Pinned browser and editor driver dependencies. |
| REWRITE | `README.md`, `workbench.md`, `vscode-extension.md` | Replace candidate-specific instructions with disposable fixture invocation, the binding of each host and current automated selectors. |
| REWRITE | Driver runbook | Verify the isolated slot, source revision, space reservation, pinned tools, candidate digests and subscription status. See the driver runbook for selectors and inputs. |
| KEEP | `ui-review/capture.mjs`, `web-diagnosis.mjs`, `projection.mjs`, `audit.ps1` | Capture search, catalog and Help destinations, Records chooser, scoring and browser diagnostics. Keep raw geometry, DOM, assets and unaltered originals privately. Projection and rendered-text/OCR privacy checks apply to display copies. |
| REWRITE (I4 design fixtures) | `ui-review/capture-parity.mjs`, `capture-editor-boards.mjs`, `review-board-journeys.mjs`, `editor-review-journeys.mjs`, `parity_pair.py` | Boards 01–03 cover an architectural conflict, alternatives and recommendation. 04–07 cover selection, finding a posting date, preview and reviewing a patch. 08–11 cover reopening an old run, selecting retest evidence, withholding sign-off and a witnessed receipt. 12–14 cover finding the governing passage, redlining and approving wording. These developer fixtures exercise complete storyboard states. The installed fidelity report identifies the captured component for each light-only role board in both appearances. Supply the complete I4 board batch to attach the 28 full-scene development comparisons. |
| KEEP | `ui-review/editor.mjs`, `editor-fixture/package.json` and `extension.cjs`, `check-editor-recording-release.mjs` | Isolated editor, command palette, mailbox, observed release of recording resources and captures of product views. |
| KEEP | `ui-review/console.py`, `console_theme.py`, `console_boards.py`, `console_read_boards.py`, `console_turns.py`, `console_case.py` | Win32 console cells, Start, Search, outgoing packet, pending permission/denial, sub-agent roster, Records/Trail and role boards. Exercise 80/120 columns, light/dark, source selection, reviewed attachment and receipts using the fictional Manuscript and payout projects. |
| KEEP | `ui-review/passage_revision.py`, `search_parity.py`, `console_claim_observation.py`, `terminal_restore.py` | Indexed passage and publication refresh, frozen outgoing bytes, continuation, held observation and foreground console restoration. |
| REWRITE | `ui-review/images2_inventory.py`, `ui-review/README.md` | Verify the 14 approved PNGs from their render inputs. Reuse the labeled design regions to compare current, original captures. Candidate capture pairing and a human differences report belong to V.1–V.5. |
| REWRITE | `release-screenshots/capture.py`, `capture-project-pages.mjs`, `capture-web.mjs`, `capture-vscode.cjs`, `capture-console.py`, `README.md` | Four named release PNGs. Use the indexed fictional payout source, its genuine project in Admin, verified private Edge/Code profiles and ConPTY console. Keep the sealed-bundle project-page fixture for layout controls and the real candidate for installed evidence. Stage outputs privately for review. |
| KEEP | `release-screenshots/visible-text.json`, `visible-text-cases.json`, `visibleText.cjs`, `visible_text.py` | Independently check clipped/visible page text, displayed controls and rendered console cells against the same policy. Safe examples include the designated fictional path. Unsafe examples cover local paths, UNC, credentials and unrelated catalog names. |
| REWRITE | `browser-suite.test.mjs`, `extension-suite.test.cjs`, `test_agent_turn_suite.py`, `test_agent_turn_console.py`, `Test-KeepDataSuite.ps1` | Harness controls for selector coverage, refusal matching, teardown, deadlines, parity, fixture reconciliation, process attribution, mode and edit evidence, terminal restoration and keep/purge flags. Add negative controls for new evidence wherever an empty or unrelated result could pass. |
| KEEP | `release-screenshots/capture-web.test.mjs`, `capture-vscode.test.cjs`, `visibleText.test.cjs`, `scripts/tests/test_release_screenshot_text.py` | Wait for the expected project region, reject unintended editor frames, check private editor arguments and share visible-text controls between languages. |
| REWRITE | `scripts/tests/test_compare_reads.py`, `editor-mailbox.test.cjs`, `editor-ui.test.cjs`, `editor-owned-profile.test.cjs`, `native-editor-receipts.test.cjs` | Comparator, mailbox, owned-profile, renderer, lifecycle, native failures, receipts and candidate-upgrade controls. The shared mailbox result appears below. |

### Receipt probes within the numbered cases

Each probe inherits its case's disposition. Repeated probes keep the selected query, index, member, mode or startup observation in their receipt ID.

| Group | Probe sequence |
| --- | --- |
| Install | `preinstall-cli-resolution`, `1.1-path/install/service/disk/mcp-routing`, installer signature/digest, silent or interactive setup, retained leftovers and dialog, installed CLI resolution and setup receipt, `1.4-path/version-flag/version`, `1.5-status/health/inventory`, `1.6`, `1.7-login/processes`. |
| Unindexed | `2.1-topics/cli/overview` Help, `2.2-library/projects/settings`, `2.3-url/open/signed-in`, `2.4` typed refusal. |
| Index | `3.1-catalog/create` or resume, preview and apply, `3.2` duplicate, `3.3-poll/ready/size`, `3.4-files`, `3.4-info` for each file kind, `3.5-watch`. |
| Read | Record the text and JSON forms of each control and compare them. `4.3` includes a PDF only when the corpus has one. `4.5-phrase/exact/lexical-and` are the match controls. |
| Set and parity | `4.7-names/group-names` stop the run when a fixture name exists already. `4.7-fixture/setup/smoke-poll` index the created folder, `4.7-pause/resume` and `4.7-office` use it, and `4.7-set` reviews and applies a group and reads across it. The cleanup reads the receipt of the exact request after an uncertain reply, finishes a change that still waits, and removes only the IDs in the receipts. `4.8-bookmark/i3`, then `4.8-search/lines/document` and their comparisons. |
| Lifecycle | `8.1-stop/status/start/health`, `8.2-search/restart/overlap`, `8.3-before/registration/task` and login outcome, `8.4-logs`. |
| Upgrade | `10-before-version/health/inventory/stop/store`, `10-candidate`, `10-upgrade`, `10-after-version/health/inventory/library/groups`, `10.3-setup/search/read` and its cleanup, `10-after-store`, `10.4-opened/restart/healthy/reopened`, `10.5-census`. |
| Editor fixture lifecycle | Start the private editor, wait for readiness, inspect extension activation and prompts, open and read the renderer, record selected source/line, reload/close, check process exit. The unregistered, stopped, empty-release, incompatible-record, older VSIX, temporary multi-root, covering-set, two-index Records and shim fixtures each have distinct receipts. |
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

- A new 1.10 installation always creates its own storage. Setup has no transition that opens the kept store of a removed installation. Cases 9.2, 15.4, 15.6–15.8 and 15.10 still expect adoption or a refusal of that store. The owner of the installer must decide whether 1.10 adopts kept data. Do not record a verdict for these cases before that.
- The portable package starts directly with `rk open` and writes no setup record. The portable rows still call `airk service setup --portable`.
- Removing a folder keeps its index files. When the public command that purges them has landed, the cleanup of the fixture folder in 4.7 and 10.3 must run it too.
- No case replaces one 1.10 build with a newer one and checks that its folders and publications survive. This needs a second 1.10 build.

### Commands and storage by build

A driver never guesses the commands or folders of an installation. It reads the version in the verified installation record and looks it up in [`artifact-contracts.json`](../../../scripts/artifact-contracts.json), which the PowerShell and Python drivers share.

| Installed version | Commands | Storage |
| --- | --- | --- |
| Before 1.9.201 | The commands of 1.9 | Directly below the selected folders |
| 1.9.201 | The commands of 1.9 | `trim/<install ID>` below the selected folders |
| From 1.9.202 | The public commands with `--json` | `trim/<install ID>/state-3` below the selected folders |

### Store census

[`store_census.py`](../../../scripts/integrated-suite/store_census.py) records the files of the stopped predecessor and compares them after the replacement. The registry databases, settings and other files of the state folder carry a SHA-256. Index files can be many gigabytes, so they carry their size, modification time and file identity. A removed file or a changed one fails the case. Only the receipts and the login registration that setup itself writes may change.

## Running the installed gate

Use the [driver runbook](../../../scripts/integrated-suite/README.md) for artifact inputs, isolated slot binding and selectors. Ordinary editor launches use private user and extension directories, the workspace-trust disable flag and a seeded private profile. Case 13.18 keeps trust enabled, suppresses the startup prompt and checks the Restricted Mode indicator. A blocking dialog produces `editor_modal_blocked` under a deadline. In the coordinator's 1.8.232 lane, run 13.16 with two simultaneous private VS Code windows and allow the graphical installer windows for 15.1 and 15.4-gui.

Pass the disposable seed CLI and setup receipt ID to every runner. Windows exposes a single install pointer, HKCU registration, user PATH and service task for the executing user. Stage this gate in an isolated Windows environment with the reviewed non-default seed already registered. Keep-data removes that seed with default keep, verifies the empty slot and exercises its fixture successors. The runner refuses the owner’s default location and a mismatched seed. Section 10, case 1.3 and keep-data also require the [receipt that was written when the seed was created](../../../scripts/integrated-suite/README.md#before-running). If the working install occupies the slot, leave it in place and provision the isolated environment.

Case 5.8 stops or restarts through the reviewed Admin controls. After a stop the shipped offline page directs the user to start externally, so the case uses the bound CLI and observes recovery. Management 13.15 owns item 4’s reviewed Start. Case 5.9 exercises a one-minute admission token against the real server clock and waits through expiry with a one-second margin.

Run 5.13 immediately after each of 8.5 and 8.6, against that receipt and while the replacement instance is live.

Section 1 checks the installed service and client identities and loaded modules. Section 4 checks the published lexical results.

## Harness validation and remaining qualification

The Windows execution identity and default owner matched the logged-in human. Browser tests used private Edge fixtures. The installed candidate, owner editor profile and subscription CLIs were outside this validation run.

| Check | Local result |
| --- | --- |
| Browser, editor, release captures, profile ownership and shared mailbox | Fixture unit runs exercise Playwright waits, note saving, exit receipts, private profiles and native cleanup. The immutable shared mailbox passed 20 consecutive invocations of its six tests. |
| Agent, fidelity, read parity and screenshot privacy controls | Python unit runs cover raw permission selection through saved-trail validation, mode completeness, typed refusals, the 14 role references, read envelopes and visible text. |
| Installation and CPU controls | PowerShell tests exercise explicit seed binding, all three CPU receipts, rejection of a failed model smoke check or nonfinite scorer logit, and 35 keep-data checks. |
| Installed dry run, UI review and release images | Pending at this harness checkpoint. See the publication update above for the subsequent installed checks and selected gallery. |

## Independent review corrections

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
