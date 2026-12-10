# VS Code interface retirement for 1.9

The AIRK Activity Bar entry, status item and walkthrough open the same Workbench editor. Management (v2) and Workbench Help have separate panels. The extension contributes one Activity Bar container, `airk`, containing one launcher tree view, `airk.workbenchLauncher`. VS Code creates the three editor panels at runtime with IDs `airk.workbench2`, `airk.management.v2` and `airk.management.help`. The source manifest contributes zero secondary-sidebar containers or views.

## Feature disposition

The 25 rows follow the reachable commands, routes and session flows inventoried at `618cb98e1`. Source and test names below are relative to `packages/vscode/src` unless qualified. The original [preserve inventory](retirement.md) and [baseline ledger](ledger.md#9-december-2026--vs-code-retirement-inventory-at-618cb98e1) record the original entry points. A cited test identifies the surviving owner’s coverage. Execution counts follow the table.

| Old location and feature | Current owner | Disposition and evidence |
| --- | --- | --- |
| Activity Bar dashboard and secondary Workbench focus | `workbench/index.ts`, `workbench/panel.ts` | MOVE. The launcher handles first visibility, command reuse and retry. See `test/workbenchEntry.test.ts` and isolated case 13.1. |
| Status bar and walkthrough | `serviceExtension.ts`, extension manifest | ALREADY-COVERED. Both invoke the main panel. See `test/workbenchEntry.test.ts`. |
| Quick search, secondary Search and editor selection | `workbench/index.ts`, `workbench/panel.ts` | MOVE the palette, context-menu and driver callers. Native search, limits, publication and selection have coverage in `test/workbenchSearch.test.ts`. |
| Tools, symbols, references, outline, files, imports, facts, relationships, context, diagnostics and scope | `workbench/evidenceReads.ts`, `workbench/evidencePanel.ts` | ALREADY-COVERED by the Evidence form test and the native `combined_reads/management_evidence.rs` family. |
| Citation checker, inspector, saved-source verification, dirty files and document coordinates | `workbench/evidencePanel.ts`, `workbench/panel.ts`, `workbench/export.ts` | ALREADY-COVERED by cited-open and verification tests in `test/workbenchSearch.test.ts`. The installed driver asserts the exact clicked file and line. |
| Forms, defined-at and related-symbol follow-ups, continuation and rerun | `workbench/evidencePanel.ts`, `workbench/evidenceReads.ts` | MOVE. Follow-ups retain the originating member, selection and native publication and use one-time handles. See the Evidence follow-up and partial-input cases in `test/workbenchSearch.test.ts`. |
| Autosave of incomplete secondary forms | Workbench Evidence form | NO-HOME. The owner dropped persisted partial-form autosave on 9 December. In-panel drafts, explicit native Run and Save remain. |
| Search recipes, named inputs, import, export, rerun and removal | Management Records, `workbenchRecipes.ts` | ALREADY-COVERED by `test/workbenchRecipeScope.test.ts`. The native owner stores reviewed inputs. |
| Strategy library, preparation and reusable workflows | Management Records, `workbenchRecipes.ts` | MOVE. Nine native prepare choices include the six formerly exclusive to old Forms. The nine-choice host case in `test/workbenchRecipeScope.test.ts` checks the complete requests and replies. |
| Studio, Planner, Markdown draft files and preview-only templates | Workbench brief composer, `workbench/panel.ts` | NO-HOME for the Studio files, Planner and preview templates. Approved in design §9.2. Runnable plans and reviewed recipes are covered above. |
| External Assistance snapshots, suggestions inbox, proposal status, TTL and handoffs | Main Workbench composer for local context suggestions | NO-HOME for the external editor IPC and inbox, retired by design §9.2. Composer context has coverage in `test/workbenchSearch.test.ts`. Astra D owns the native endpoint and CLI removal. |
| Review, staged and unstaged changes, impact, tests and test patterns | `management/impact/impact.ts`, `reviewGitChanges.ts` | ALREADY-COVERED by `test/impactManagement.test.ts` and the native `combined_reads/management_impact.rs` custom-pattern case. |
| Agent facts, related code, covering tests, trace and session map | Management Impact, `management/impact/impact.ts` | MOVE retained read export on fact and session results. `test/impactManagement.test.ts` checks authority, scope, late replies, attachments and whole session-map export. |
| Copy or save complete or selected search, review, plan and record exports | `workbench/export.ts`, Management Impact and Recipes | MOVE remaining callers to the retained native projector. See `test/workbenchSearch.test.ts`, `test/workbenchRecipeScope.test.ts` and `test/impactManagement.test.ts`. |
| Window scope, project and index choice, set and workspace defaults | `airkctl/features/windowScope.ts`, Workbench and Management Workspace | ALREADY-COVERED by `test/windowScope.test.ts`, `test/windowScopeCleanBreak.test.ts` and the narrowed Management case. |
| Index library, projects, sources, setup, descriptions, progress and watch | Management Indexes and Workspace, `management/catalog.ts` | MOVE setup links. See `test/indexingCatalog.test.ts`, `test/management.test.ts` and the Management recovery route. |
| Jobs, activity, logs and usage periods and documents | Management Jobs, `management/native.ts` and `management/serviceWebview.ts` | MOVE copy and save. `test/usageDocument.test.ts` checks native JSON fields and unchanged CSV/Markdown text. |
| Storage, service, repair, recovery and trust | `management/native.ts`, `airkctl/status/guidance.ts`, `serviceExtension.ts` | MOVE recovery notices to Management Service. See `test/airkctlDiscovery.test.ts` and `test/managementReceiptHistory.test.ts`. |
| Agent setup, repairs, reconnect, MCP opt-in and recording policy | Management Agents and Records, `airkctl/features/windowAgents.ts` | ALREADY-COVERED by `test/windowAgents.test.ts` and `test/management.test.ts`. |
| Explorer Help and routed Help buttons | `management/helpPanel.ts`, `editorWebview/releaseHelp.tsx` | MOVE to standalone Workbench Help. Source Help routes, compact navigation and compiled-panel test consumers now target the release implementation. Isolated case 13.6 compares the complete returned native Help page. |
| Embedded browser Admin and external Admin launch | Native Management, standalone browser Admin, `airkctl/features/adminOpener.ts` | MOVE editor Management and Help entry points. Browser navigation and `test/adminOpener.test.ts` cover the surviving routes. |
| New, recent, reopen, clear, remove and stop private sessions | Workbench conversations and native record policy, Workbench Records and Management Records | MOVE retained capture, browse and removal flows to native owners. Record routing tests in `test/workbenchSearch.test.ts` and the isolated record cases cover the public route. |
| Notebook-only clone, rename and save-again | Management recipe reruns and native conversations/records | NO-HOME. The owner dropped those notebook operations on 9 December. Retained recipes can rerun after review and retained records can be browsed and removed. |
| Answer workflow and its citations | Workbench search citations | NO-HOME for Answer under decision 12 and design §9.2. Exact cited source navigation survives in `test/workbenchSearch.test.ts` and the isolated driver. |
| Main shell, Help renderer and search projection previously inside the secondary bundle directory | `editorWebview/`, `workbench/`, `management/` | MOVE release assets to their owners. Source bundle boundaries and package payload checks cover the replacement. |

## Checks and remaining integration gates

Signed implementation commits before the final probe and ledger commit are `49df676e3`, `e723b2dec` and `30d126ff0`. The final commit ID is in the worker handoff. The [test removal register](editor-retirement-tests.md) initially recorded 494 removed or renamed titles in 70 files, including parameterized title patterns. These are source inventory counts.

The pre-split `check-native-editor.cjs` depended on an unbuilt installed-editor test entry point. Its live Activity Bar, scope, source navigation and folder-free Help checks belong to the isolated editor driver. The pre-split `check-vsix-upgrade-editor.cjs` required signed native content in both VSIX archives. The final installed gate authenticates the separate native installer and universal VSIX. The owner ruled out 1.8.7 upgrade compatibility. The historical runners, their private helpers and the affected test reasons are listed in the register.

Both extension TypeScript projects passed no-emit compilation with unused locals checked. The final focused runs passed 55 evidence, review, strategy and origin tests, 49 UI contract, CDP and install-driver unit cases, the new Help parity case and the Help landing test. A two-case run also exercised the folder-free Workbench Help command and Activity Bar launcher against the current shell assets built in memory. Two isolated Chromium Help DOM cases passed at 390px using the native manifest projected in memory. The browser job drained and removed its private profile. Earlier focused checks passed six initial migration and recipe cases, thirteen cutover cases, two scoped Evidence tests, three configuration migration cases, one Usage case, two browser navigation cases, one screenshot guard, two integrated-driver cases, one update case, six Python packaging cases, two Python installer cases using a fake editor, and one scope-harness inventory case. Some batches exercised the same code.

The Help source projection passed all 364 mappings with four separately recorded pending items. 129 archive links in 22 dated pages resolve to tracked paths at the supplied base commit. The audit required no further link pins for the retired tooling. The official check-repo run stops at the product MCP guide's removed test links. Astra D's signed commit `dd53a2afb` removes all fourteen affected links in that guide. The official shipping Help guard and VSIX package command stop because the shared manifest still contains the pre-cutover Help projection. This branch produced no VSIX. The source contribution list above awaits verification against the packaged archive. The development-only delivery spike under `workbenchSpike/` is a fixture for the separate delivery probe. The extension has no registration or package entry for it.

The coordinator owns the combined generation of the UI Help manifest and sealed Admin assets. The Workbench Help bundle and packaged Help JSON consume that manifest during the extension build. The frozen generated extension/contracts directories, UI manifest and Admin asset tree have no branch diff. Run the official Help, Admin freshness, repo, archive and installed gates on the integrated candidate. Full extension, UI, Admin, browser and Cargo suites, including the Rust `editor_ui` and `tools` binaries, were deferred under the owner's focused-test instruction.

Decision 91 is untouched. Both `git diff --exit-code 618cb98e1 -- crates/airk-store` and the targeted WAL, private-storage, stopped-recovery, backup and data-relocation diff returned zero. The verified Windows account and owner were `TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`. No installed AIRK, user VS Code or munarium run was made.

## Files shared with other branches

The observed intersection with `chore/cpu-only-nonrust` is listed below.

- `crates/airk-mcp/src/help/content.json`
- `crates/airk-mcp/src/help/docs.md`
- `docs/campaigns/workbench-v2/ledger.md`
- `docs/campaigns/workbench-v2/phase0/build-baseline.md`
- `docs/campaigns/workbench-v2/scorer-switch-assessment.md`
- `docs/campaigns/workbench-v2/ui-review-inventory.md`
- `docs/history/airk-feature-review.md`
- `docs/history/optimizations.md`
- `docs/history/superseded/documentation-index-2026-12-06.md`
- `docs/history/superseded/ui-review-unification-plan.md`
- `docs/split/codex-plan.md`
- `packages/vscode/README.md`
- `packages/vscode/src/explorerHelp/manage-service.md`
- `packages/vscode/src/test/explorerManagement.test.ts`
- `packages/vscode/src/test/management.test.ts`
- `scripts/build-service-runtime.py`
- `scripts/check-agent-install.cjs`
- `scripts/check-explorer-hot-update.cjs`
- `scripts/check-native-editor.cjs`
- `scripts/check-vsix-upgrade-editor.cjs`
- `scripts/render-workbench.cjs`

The observed intersection with `chore/remove-assistance` is listed below.

- `crates/airk-mcp/src/help/content.json`
- `crates/airk-mcp/src/help/docs.md`
- `docs/history/optimizations.md`
- `packages/ui/test/navigation.test.mjs`
