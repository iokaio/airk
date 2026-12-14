# Installed AIRK 1.9 qualification

Run the gate against the coordinator's candidate and predecessor in a disposable, isolated Windows installation. Record the installer, portable ZIP, CLI, sign-in helper and VSIX identities. Preserve the searchable predecessor index through upgrade. Create fixture indexes, sets and payout workspaces for mutations.

**Execution status on 10 December 2026.** The test branch is based on merged revision `c799f42fc`. The candidate 1.8.230 installed run, four release PNGs and visual acceptance decision remain pending.

**Publication update, 13 December 2026.** The later 1.8.233 Windows suite recorded 66 passes, 22 failures or unresolved cases, 33 unreached cases and one retired selector. The 1.8.234 check covered retained data, a scored CLI search and VSIX installation. The published gallery has five approved images, including VS Code Management in addition to the original four capture surfaces. [Installed evidence](../../releases/release-1.9.0.md#validation) · [Published gallery](../../releases/release-1.9.0.md#screenshots)

<a id="11-release-gate-for-190"></a>

## Gate coverage

| Requirement | Cases and surfaces | Evidence required for a verdict |
| --- | --- | --- |
| 1. Install | 1.1–1.7, 9.1–9.4, 15.1–15.10 | Signed installer and correct portable ZIP digest, native setup receipt, installed pair and version, verified service, and a successful indexed read on both installation paths. |
| <a id="10-in-place-upgrade"></a>2. Upgrade | 10.1–10.3, **NEW** 10.4 WAL and 10.5 program census | A pre-WAL registry and searchable index before upgrade. The service converts the registry once. The database and both live sidecars have the human SID. Reopening preserves WAL, install identity, catalog, publication and ordered results. Verify packaged files against the independent inventory and the uninstaller EXE and DAT against the handoff. A same-base Inno messages file must be a regular file owned by the human SID, with one link and no alternate streams. Reject unlisted files and empty directories. |
| 3. CPU inference | 1.6, 4.6, **NEW** 1.8–1.10 | Capture loaded modules from the verified service process. Check the installed service’s smoke receipt for `candle-cpu`, 384-dimensional repeatable MiniLM output and a finite gte logit. Run the 30-pair gte panel. Check that the first logit is within 0.02 of the frozen FP32 reference and that all ten three-passage groups match the reference order. |
| 4. Admin web | 5.1–5.10, **NEW** 5.11 jobs/policy and 5.12 project shell | Observe setup, readiness, owner-specific duplicate refusal and retirement. Exercise the Service review and confirmation controls and observe automatic refresh. Inspect Jobs, Logs, Records, policy settings and the Indexes link from the project pages on a desktop viewport. |
| 5. Workbench web and console | 6.1–6.11, **NEW** 6.12 set change and refresh | Drive both interfaces through Search, evidence, citation, explicit recipe save/reopen, outgoing preview and attachment inspection. Read Records across two distinct members. Exercise set-only scope and change the catalog after review. Check the stale refusal, refresh and subsequent read against the actual members. |
| 6. Live agent turns | 6A.1–6A.7, 6A.9 | Select every locally signed-in Claude Code, Codex, Copilot, Grok and Antigravity adapter. Qualify Read-only, Ask before editing, Automatic and Full access wherever supported. One subscription payout turn per supported agent/mode. Reuse its recording for cited answers, AIRK tool events, Stop/settlement, reopen and the mode-specific workspace and permission evidence. |
| 7. VS Code | 12.1–12.8, 13.1–13.11, 13.12 operator check, **NEW** 13.13–13.18 | Inspect the installed VSIX contribution rosters. Click the activity-bar entry to open the main Workbench. Exercise Workbench, Management and Help, live appearance propagation, reviewed lifecycle on one open Management panel, two windows on one index, applied scope, display names and opening citations. |
| 8. Concurrent reads | **NEW** 4.9 | Overlap bounded search and Records reads, index setup, retirement and maintenance in the disposable service. Prove overlap from observed events. Retain each client outcome and the native raw service export for that interval. Require nonzero reads of both classes and zero qualifying read failures. |
| <a id="portable-record-transfer-automated"></a>9. Records | 6.10–6.12, 13.11, 15.5 | A v3 round trip with sender and citations intact, an import-store/4 marker, typed rejection of older private archives, and immediate retirement after a transfer and record removal in the same service instance. |
| 10. Fixes and exit records | 12.8, **NEW** 6A.9 trail guidance, 8.5–8.6 exit records, 5.13 and 13.17 | A benign guidance URL survives and credential canaries disappear from the retained trail. The owned PATH shim is removed and a foreign file survives byte for byte. Observe a clean stop and a separately verified-PID forced stop, then compare the exit observation across each shipping surface that displays it. |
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
| 2.1–2.4 | KEEP | In an unindexed directory read Help and two guides, library, projects, settings, Admin bookmark and a scoped read refusal. Open the authenticated page only in the private browser. |
| 3.1–3.5 | KEEP | Draft/apply index setup against the read-only source, reject a duplicate, observe first lexical and full semantic readiness, progress, file counts and sizes. Inspect source, Markdown and omitted PNG, then pause/resume the separate watched scratch copy. |
| 4.1–4.5 | KEEP | Query controls cover exact identifier, behaviour, config, Markdown and lexical miss. Check class/function/dotted symbol, references, relations, indexed lines, document, outline, imports, facts and code facts. Compare text and JSON. Check lexical, vector and hybrid route disclosures. |
| 4.6–4.8 | KEEP | Compare before/after CPU scoring order with original positions. Create a second index and reviewed set, compare member publications, then compare full CLI/I3/MCP results and retire the fixture set. |
| 5.1–5.4 | KEEP | Compare Overview, Service, Storage, Logs and Recovery with CLI. Browse library and detail, cancel a setup draft, create/search/retire the owned fixture, prove duplicate-name and occupied-storage refusals, open a search citation. |
| 5.5 | REWRITE | Verify CPU model status, settings, switching and restoration through the current controls. |
| 5.6–5.7 | KEEP | Filter two Help topics. Open Records, Usage and Agents and compare the relevant visible data to independent CLI reads. |
| 5.8 | REWRITE | Exercise Stop and Restart review/confirmation and the documented Start route. Observe disconnect, status refresh, renewed sign-in and replacement instance. Record which surface performed each action. |
| 5.9–5.10 | KEEP | Refuse unauthenticated and consumed entry URLs. Compare the complete original native body for identical read requests across I1, I3 and MCP. |
| 6.1–6.5 | REWRITE | Run the console at 80 and 120 columns in light and dark. Check search, citation, note and saved search reopening, all four role previews, selected attachment bytes and no child before Send. Compare the console attachment bytes with the reviewed evidence. |
| 6.6 | REWRITE | Use two distinguishable members. Compare whole-set and selected-member results, displayed scope and native selection. |
| 6.7–6.8 | KEEP | Probe all client statuses without starting an agent. Interrupt an in-flight search on the private service and check the retry state, original diagnostic and recovered result. |
| 6.9 | REWRITE | Capture Search, Records and Compose in desktop appearances. |
| 6.10–6.11 | KEEP | Browse titles across two indexes, compare class/retention filters, page to the terminal cursor, inspect withheld fields, review and download a mixed-index note and verify narrowing. |
| 6A.1–6A.2 | REWRITE | Use a fictional payout question once per supported mode. Bind packet and process tree to the adapter, validate the answer against both rejection rules, reopen the retained AIRK tool events, provenance, refusal and continuation. |
| 6A.3 and 6A.3-edit | REWRITE | Exercise edit refusal, permission denial and an allowed edit in their supported modes. Compare before/after fixture files and the decision 88 “Changed during this turn” rows. Restore only the fixture. |
| 6A.4–6A.5 | REWRITE | Request Stop on a live turn, witness cancellation and descendant exit. Retain the managed-child roster, cap and refusal controls where supported. Record any already-approved client limitation precisely. |
| 6A.6–6A.7 | REWRITE | Reopen the actual recording at both console widths/themes and in web, including citations and permissions. Preserve the separate deterministic edit-permission and trust-startup controls. A fixture-client run never supplies a live-agent verdict. |
| 7.1–7.5 | REWRITE | Install the VSIX, open one and multiple roots, search selection, open a cited line, reopen and uninstall. Cases 12–13 supply real editor actions and receipts for these five runbook steps. |
| 8.1–8.4 | KEEP | Stop/status/start/health, restart in flight, registered login action and recent logs. Bind lifecycle transitions to the disposable process identity. |
| 9.1–9.4 | REWRITE | Exercise default keep, reinstall/adopt, two-flag purge and explicit reindex using fixture data. Prove source bytes unchanged. Use an isolated installation slot throughout. |
| 10.1–10.3 | REWRITE | Capture health, location set, full catalog, revision, file count and cited lexical results. Upgrade the previous candidate in place with no reset. Compare the saved library and ordered results independently. |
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
| 15.4 GUI and silent, 15.5–15.8 | REWRITE | Adopt kept data with installer GUI and silent; fresh portable, installer-to-portable, portable-to-portable and portable-to-installer. Compare catalog revision, files, generation, vectors and search. |
| 15.9, 15.10 installer and portable | REWRITE | Test the occupied fixture install slot and unreadable-format refusals. Check preserved data after each. |
| 1.8–1.10, 10.4–10.5 | NEW | Run installed inference and enumerate loaded modules. Verify registry headers and owned sidecars before and after restart and compare the program files with the Inno inventory. |
| 4.9 | NEW | Overlap search and Records with index setup, retirement and maintenance. Retain per-code counts, offending service rows, client counts and service identity. |
| 5.11–5.13, 8.5–8.6, 13.17 | NEW | Observe Jobs, Logs, policy settings and the project shell. Compare CLI status and logs, Admin Service and Logs, and Management Service and Jobs for the same clean or forced replacement instance. |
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
| Positive v1 record import or adoption and private import-store/1–/3 compatibility | **REMOVE** because current transfer requires v3 provenance. Exercise typed rejection and preservation of the older private archive as a negative fixture. |
| 390 × 844 phone-width release assertion | **REMOVE** from the installed gate because the owner made this viewport non-blocking. Keep desktop overflow, contrast and clipped-control checks. |
| Owner-install displacement, recovery of the owner's catalog, and edits or trust checks in munarium for 6A | **REMOVE** from execution. The authorized installation and payout workspace are disposable. Read-only retrieval controls can still use munarium. |

## Driver and fixture inventory

The table includes the normal entry points, supporting probes and fixtures. The selector table above contains the individual journeys that use them. Paths below are relative to `scripts/integrated-suite` unless they start with `ui-review/` or `release-screenshots/`, both under `scripts/`.

| Disposition | Driver, probe or fixture | Steps covered |
| --- | --- | --- |
| NEW | `installed-probe.ps1`, `private-archive.py`, `combined-load.mjs`, `console-set.py`, `previous-exit.cjs` | Observe the verified process, journal, archive marker, program census, load interval, previous exit and changed set membership. |
| NEW | `unattended-editor.cjs`, `ui-review/installed-fidelity.py` | Seed private trust policy, diagnose blocking dialogs and pair installed PNGs with design references. |
| REWRITE | `Invoke-IntegratedSuite.ps1` | Candidate and predecessor binding, signature, setup exit and receipt, CLI resolution, scheduled task action, executable tree and SID, health, storage, readiness and lifecycle. Runs native/text/JSON comparisons, records argv, CWD, elapsed time and stderr, and reports dependencies and cleanup. Bind operations to the disposable installation and reject an empty selection. |
| KEEP | `munarium-queries.json` | Five search controls, three symbol controls, source lines in the pin module, a Markdown passage and an absent binary. Run source reads against the indexed revision. Use the independent watch, smoke and unindexed scratch folders for mutations. |
| REWRITE | `compare-reads.py` | Retain `text`, `same`, `upgrade-library`, `health`, `citations`, `workbench-search` and `parity` probes. Check current policy versions and per-view documented differences when comparing full replies. |
| REWRITE | `Invoke-BrowserSuite.ps1`, `browser-suite.mjs`, `browser-common.mjs` | Resolve bound CLI and version, select journeys, set deadlines, allocate profiles and case directories. Check child exit, scope/instance, HTTP and native errors, retained command evidence and shared 5.3/6.4 fixture teardown. |
| KEEP | `browser-edge.mjs`, `browser-signin.mjs` | Require an explicit `-Edge` executable for the installed browser suites. Launch private Edge in its owned job and verify exact loopback listener/PID, mint and redeem brief single-use Admin and project helper entries, suppress secrets from receipts, close contexts/job and prove process exit. |
| REWRITE | `browser-evidence.mjs` | Capture rendered text, screenshot, visible controls, overflow/contrast, console exceptions and failed requests. Accept only the exact expected typed refusals or outage requests. Retain teardown and deadline failures. Exercise desktop layouts. |
| KEEP | `browser-process-monitor.mjs`, `browser-process-tree.py` | Identify scoped service descendants by PID and creation time, sample transient launches, observe job closure, reject unexpected agent launches during preview, and exclude unrelated Orca/OS processes. |
| REWRITE | `browser-admin.mjs`, `browser-workbench.mjs`, `browser-console.py` | 5.1–6.9. Use the named desktop pages, CLI controls and private terminal described above. The cancel, duplicate, occupied-storage, search-recipe, note and service-outage fixtures retain independent cleanup. |
| REWRITE | `browser-records.mjs`, `records-cases.cjs` | 6.10–6.12 and 13.11. Seed a reviewed project over two independently indexed roots with distinct notes and mixed citations. Test one-row scans, cursor termination, missing and duplicate rows, and narrow exports. In 6.11, run the native v3 review, refusal, import, archive marker, reopen, re-export, duplicate detection, removal and same-instance fixture retirement after the browser download. |
| KEEP | `browser-gate-fixture.mjs` | Private I4 control `wb_probe` in `api/probe.rs`, single membership, real indexed citation, owning recipe picker and preview process guard. This smoke run supplies component evidence. |
| REWRITE | `edge-admin.mjs` | Section 4.8 reads the installed I3 response from the selected private browser. The Playwright Admin cases own the page journeys. |
| REWRITE | `Invoke-AgentTurnSuite.ps1`, `agent_turn_suite.py` | Bind the CLI and service to the candidate. Discover adapter, auth, capability and permission state. Seed `payout_export.py`, `payout-spec.md` and `test_payout_export.py` in the owned workspace. Capture request, admission, usage, recording and before/after file hashes. Exercise supported modes, restore the fixture, retire its set/index and verify clean settlement. |
| REWRITE | `agent_turn_console.py`, `qualify_full_access.py` | Foreground console input, packet preview and confirmation, Stop, permission prompt, child limit, active process/bridge and teardown observations, saved trail pages at both widths and themes. The ACP probe checks guarded tool availability, cited reads and revocation. |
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
| Unindexed | `2.1` root/CLI/overview Help, `2.2-library/projects/settings`, `2.3-url/open/signed-in`, `2.4` typed refusal. |
| Index | `3.1-catalog/create` or resume, draft and apply, `3.2` duplicate, `3.3-progress/poll/ready/size`, `3.4-files/map/map-evidence/info` for each file kind, `3.5-scratch/watch/pause/resume`. |
| Read | Record text, JSON and field parity for each control. `4.2` saves related settings, checks disabled/enabled data and restores. `4.3` includes Office/PDF only when the corpus has a representative file. `4.5` includes the lexical AND control. `4.6` saves settings, enables, observes load, records both query orders and restores. |
| Set and parity | `4.7` resolves the catalog/name conflict, creates or resumes the smoke index, reviews/applies a set and reads across it, then finds/deletes the set, reads memberships and verifies cleanup. `4.8` binds bookmark, inventory, I3, health, CLI and an actual MCP request/comparison. |
| Lifecycle | `8.1-stop/status/start/health`, `8.2-search/restart/overlap`, `8.3-before/registration/task` and login outcome, `8.4-logs`. |
| Upgrade | `10-before-version/health/inventory/library/index/search`, `10-candidate`, `10-after-version/health/inventory/library`, bounded `10-after-index-startup`, `10-after-index/search`, `10-same-library/search`. |
| Editor fixture lifecycle | Start the private editor, wait for readiness, inspect extension activation and prompts, open and read the renderer, record selected source/line, reload/close, check process exit. The unregistered, stopped, empty-release, incompatible-record, older VSIX, temporary multi-root, covering-set, two-index Records and shim fixtures each have distinct receipts. |
| Agent fixture lifecycle | Record capabilities and saved levels, create payout index/set, inspect preview and attachment, confirm, observe direct process and descendants, capture events and usage, respond to applicable permission, Stop, reopen, render retained pages, verify workspace and permission state, remove set and retire index. Deterministic client permission and folder-trust startup fixtures are recorded separately. |
| Keep-data | Capture empty or indexed baseline, validate all five locations and integration, run selected uninstall flags, capture retained or removed roots, compare source hashes and kept database controls, admit the successor, wait for native readiness and compare evidence. The isolated empty-slot fixture is also the entry point for 12.4. |

## Running the installed gate

Use the [driver runbook](../../../scripts/integrated-suite/README.md) for artifact inputs, isolated slot binding and selectors. Ordinary editor launches use private user and extension directories, the workspace-trust disable flag and a seeded private profile. Case 13.18 keeps trust enabled, suppresses the startup prompt and checks the Restricted Mode indicator. A blocking dialog produces `editor_modal_blocked` under a deadline. In the coordinator's 1.8.232 lane, run 13.16 with two simultaneous private VS Code windows and allow the graphical installer windows for 15.1 and 15.4-gui.

Pass the disposable seed CLI and setup receipt ID to every runner. Windows exposes a single install pointer, HKCU registration, user PATH and service task for the executing user. Stage this gate in an isolated Windows environment with the reviewed non-default seed already registered. Keep-data removes that seed with default keep, verifies the empty slot and exercises its fixture successors. The runner refuses the owner’s default location and a mismatched seed. If the working install occupies the slot, leave it in place and provision the isolated environment.

Case 5.8 stops or restarts through the reviewed Admin controls. After a stop the shipped offline page directs the user to start externally, so the case uses the bound CLI and observes recovery. Management 13.15 owns item 4’s reviewed Start. Case 5.9 exercises a one-minute admission token against the real server clock and waits through expiry with a one-second margin.

Run 5.13 and 13.17 immediately after each of 8.5 and 8.6. The final exit gate requires all four passes with matching install, revision, digest and replacement instances. Preserve its JSON output with the component receipts.

```powershell
node scripts/integrated-suite/previous-exit.cjs $cleanBrowser $cleanEditor $forcedBrowser $forcedEditor
```

Section 1 checks modules, the gte scorer and MiniLM. Case 1.10 runs `airksvc --verify-model-smoke` and checks the Candle CPU engine and version, model identities, repeatable 384-dimensional embedding and finite scorer logit.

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
| Antigravity 9 and Grok N2 | The clean live Service surface must contain no exit warning. Logs and Jobs filter historical rows by instance. The combined exit summary rejects a missing 13.17 or 5.13 pass for either replacement. |
| Antigravity 10 and Grok N8 | Browser waits and polling report the named step, timeout and elapsed time. Keep-data polling reports the same fields. The unused token in the expiry case waits for the server’s real time-to-live. |
| Antigravity 11 | Stop uses the native F8 shortcut as soon as the answer and mode-specific evidence are ready. Early settlement is recorded and cannot satisfy 6A.4. Full-access and Automatic check the rendered payout change row and its saved event. |
| Antigravity 12 and 13 | The release editor preserves the primary failure during modal diagnosis. Default editor runs omit 12.4, and a selected skipped case fails. Keep-data supplies the verified empty-slot transition. |
| Antigravity 14 and Grok N1 | Runbooks describe the shipped composer, installed Admin Records screenshot, offline CLI recovery and Management’s reviewed Start. The standalone Edge probe now performs only its current I3 parity operation. |
| Antigravity 15 | The extension verifier checks an independent list of 91 sealed paths plus its required images, notices and license assets against the actual VSIX. |
| Grok N4, N5 and N7 | The scoring model and revision are pinned in an acceptance fixture. Shim retirement protects a second foreign file throughout. A selected 4.8 without its private Admin debug port writes a typed failure. |
| Both mailbox reviews | Publication gives each sequence its own immutable file. Twenty consecutive runs of all six mailbox tests passed, including a held Windows reader, colliding publishers and concurrent new sequences. |

The worker used local repository tools because no AIRK MCP binding was available.

The Windows unit run passed 87 Node tests, 33 integrated Python tests, 14 read-comparison tests, one screenshot text-policy test, 35 keep-data checks and the binding controls. The repository and whitespace checks passed. Installed execution, paid adapters, candidate PNGs and owner visual approval were pending at this unit-test checkpoint. To run the build’s optional editor checks against the verified seed, use `scripts/build-windows.ps1 -RunEditorTests -Airk $seedCli -DisposableInstallId $seedInstallId`.
