# AIRK 1.9.1 findings tracker

This tracker closes the audit findings one by one. Each finding of the [1.9.1 inventory](README.md) has one row under the [work package](impl-plan.md#work-package-sources) that fixes it. A finding that several packages handle has a row under each, and closes only when all its rows are closed. The coordinator is the only writer.

**Status values**

| Status | Meaning |
| --- | --- |
| Open | Not yet proven fixed. This is the starting value. |
| Closed | The original problem was tried again on the integrated source and no longer happens. Proof names the test and the [control record](impl-plan.md#proof-for-every-changed-control), or the capture for a wording-only finding. |
| Not valid | Checked and found wrong, with the evidence. |
| Removed | The control or feature no longer exists, by a recorded owner choice. Proof names the choice and the check that it is gone. |
| Deferred | The owner deferred it. Proof names the ledger entry. |

A landed commit alone does not close a row. The release PR waits until no row is Open.

**Coverage.** 379 audit findings in 404 rows, plus 1 finding the owner reported later (`OWNER-01`).

## WP-01 · Setup readiness and first run

Remedy: [setup-readiness-and-first-run.md](setup-readiness-and-first-run.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| OPUS-047 | blocker | No surface computes or shows overall readiness; each screen finds a missing prerequisite only when the user acts | Open | `9bf875171`, `86c697599` | VS Code side bar, status bar and Management are done; browser Overview follows in SCR-08, the Workbench notices in SCR-02 and SCR-03 |
| grok-047 | blocker | No shared setup checklist; walkthrough, Overview, status bar and installer each mention a subset | Open | `9bf875171`, `86c697599` | VS Code side bar, status bar and Management are done; browser Overview follows in SCR-08, the Workbench notices in SCR-02 and SCR-03 |
| AGY-VS-03 | blocker | VS Code Management computes the reason it cannot connect and never renders it | Closed | `86c697599` | `packages/vscode/scripts/management-dom.test.mjs`, "Management checklist and notices share live readiness and keep recovery visible" |
| grok-011 | blocker | Unscoped MCP reads return `scope_required` until a folder default is saved; nothing prompts for it | Closed | `963843aa7` | `packages/vscode/src/test/serviceDialogs.test.ts`, "Connect can save only the reviewed folder and unchanged window scope"; `packages/vscode/scripts/management-dom.test.mjs`, "Management mounts shared pages using scoped fixture responses and named controls" |
| fable-VMG-01 | major | Management pages show "…are unavailable" without naming trust, native execution or service | Closed | `86c697599` | `packages/vscode/scripts/management-dom.test.mjs`, "Management checklist and notices share live readiness and keep recovery visible" |
| fable-VWB-11 | major | VS Code Workbench opens in every state and names no missing prerequisite | Open | | |
| fable-BMG-06 | major | Browser Overview has no next step, project, agent or Workbench information | Closed | `f88540043` | `crates/airkctl/src/admin.rs`, `packages/admin/test/overview.dom.test.mjs`, "admin_bookmarks_name_the_service_or_explicit_project" and "empty index list follows a successful observation" |
| OPUS-037 | major | Overview says nothing about project spaces, agents, scoring or vectors and has no Workbench link | Closed | `86c697599`, `f88540043` | `crates/airkctl/src/admin.rs`, `packages/admin/test/overview.dom.test.mjs`, "admin_bookmarks_name_the_service_or_explicit_project" and "empty index list follows a successful observation" |
| grok-031 | major | Overview should be the first-run hub with Add a folder or Open Workbench | Closed | `86c697599`, `f88540043` | `crates/airkctl/src/admin.rs`, `packages/admin/test/overview.dom.test.mjs`, "admin_bookmarks_name_the_service_or_explicit_project" and "empty index list follows a successful observation" |
| fable-VSX-06 | major | Copilot sees no AIRK server until a hidden per-window choice is made; reinstall clears it | Closed | `963843aa7` | `packages/vscode/src/test/serviceDialogs.test.ts`, "Copilot status uses the provider gates and discards a delayed endpoint after installation changes"; `packages/vscode/scripts/management-dom.test.mjs`, "Management mounts shared pages using scoped fixture responses and named controls" |
| grok-041 | major | No in-UI explanation when Copilot cannot see AIRK | Closed | `963843aa7` | `packages/vscode/scripts/management-dom.test.mjs`, "Management mounts shared pages using scoped fixture responses and named controls" |
| ASTRA-038 | major | The Copilot quick pick can succeed while the provider still returns nothing | Closed | `963843aa7` | `packages/vscode/src/test/serviceDialogs.test.ts`, "Copilot status uses the provider gates and discards a delayed endpoint after installation changes" |
| SOL-024 | major | Per-window Copilot opt-in stays invisible when another gate blocks it | Closed | `963843aa7` | `packages/vscode/src/test/serviceDialogs.test.ts`, "Copilot status uses the provider gates and discards a delayed endpoint after installation changes"; `packages/vscode/scripts/management-dom.test.mjs`, "Management mounts shared pages using scoped fixture responses and named controls" |
| grok-013 | minor | VS Code Management empty state says "Check the local service" instead of the real gate | Closed | `86c697599` | `packages/vscode/scripts/management-dom.test.mjs`, "Management checklist and notices share live readiness and keep recovery visible" |
| AGY-IN-06 | minor | The automatic installer refuses one prerequisite at a time with no combined checklist | Closed | `79d4d79bd` | `packages/vscode/src/test/setupSidebar.test.ts`, "automatic setup shows every blocked prerequisite and its action before discovery" |
| fable-VMG-06 | minor | Workspaces empty state has no link to add a folder | Closed | `86c697599` | `packages/vscode/scripts/management-dom.test.mjs`, "Management checklist and notices share live readiness and keep recovery visible" and "Management mounts shared pages using scoped fixture responses and named controls" |

## WP-02 · Action feedback and errors

Remedy: [action-feedback-and-errors-fix.md](action-feedback-and-errors-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| grok-029 | blocker | `WorkbenchPanel.error` puts every action failure in the shared `state.error` at the top | Open | | |
| OPUS-016 | major | Every webview exception goes to `state.error` and blanks the search status | Open | | |
| fable-SHR-03 | minor | `searchSummary` returns an empty string whenever any action failed | Open | | |
| fable-VWB-02 | blocker | `workbenchErrorText` turns every uncoded failure into the generic search sentence | Open | | |
| ASTRA-036 | major | Actionable host instructions discarded; wrong action named | Open | | |
| SOL-036 | major | Error mapper receives shortened strings; retry and wait advice lost | Open | | |
| OPUS-017 | major | Internal sentences reach the user unchanged | Open | | |
| fable-VWB-19 | minor | Invalid input produces a generic error with no field marked | Open | | |
| fable-SHR-02 | minor | Catalog fallback names no real next step; disposition codes shown raw | Open | | |
| OPUS-031 | minor | Project picker and page show raw error codes | Closed | `47db7ec66` | `packages/admin/test/workbenchProject.dom.test.mjs`, "a project list that cannot be read says so beside the menu, and only that read is repeated" |
| COP-M11 | major | Impact failures collapse to "Check the selected folder" | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, "the second view of Activity reads agent facts from the chosen index, and Run activity lists a session" |
| COP-M12 | major | `project_capacity_busy` shown as a bare code | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, "the second view of Activity reads agent facts from the chosen index, and Run activity lists a session" |
| grok-010 | major | Capacity message reaches MCP only; catalog next step incomplete | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, "the second view of Activity reads agent facts from the chosen index, and Run activity lists a session" |
| ASTRA-048 | minor | Usage report copy gives no success feedback | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, `packages/admin/test/overview.dom.test.mjs`, "Usage requires a fresh export after the index and range change during a delayed reply" and "Details start closed and preserve the whole public response" |
| COP-N06 | minor | 401 page Copy gives no feedback | Closed | `4fc4b8ff1` | `packages/admin/test/lockedBookmark.dom.test.mjs`, "the native bookmark switches appearance and reports both copy outcomes" |
| AGY-UI-06 | minor | Technical details copy failure offers no manual fallback | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, `packages/admin/test/overview.dom.test.mjs`, "Usage requires a fresh export after the index and range change during a delayed reply" and "Details start closed and preserve the whole public response" |
| fable-VWB-26 | minor | Save with recording off gives no link to Record settings | Open | | |
| AGY-VS-03 | blocker | VS Code Management never renders the readiness `state.error` | Closed | `86c697599` | `packages/vscode/scripts/management-dom.test.mjs`, "Management checklist and notices share live readiness and keep recovery visible" |
| fable-VSX-09 | minor | `requireReady` and `safe()` notify the same failure twice | Closed | `79d4d79bd` | `packages/vscode/src/test/setupSidebar.test.ts`, "a fresh check that finds the service stopped produces one actionable notification" |

## WP-03 · Installer first run

Remedy: [installer-first-run-fix.md](installer-first-run-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| COP-B01 | blocker | Windows setup ends at "installed" with no first useful action | Open | `1babc4b06` | Landed; installed proof pending |
| AGY-IN-01 | blocker | None of the three installers gives first-run guidance; Linux line lacks a full stop | Open | `1babc4b06` | Landed; installed proof pending |
| grok-002 | blocker | Only an "AIRK Admin" Start-menu shortcut; no Workbench, extension or next-step guidance | Open | `1babc4b06` | Landed; installed proof pending |
| ASTRA-045 | major | Each platform's install handoff differs and none leads to a first index | Open | `1babc4b06` | Landed; installed proof pending |
| SOL-044 | major | Windows finish logic handles only the recovery label; no first-run launch | Open | `1babc4b06` | Landed; installed proof pending |
| fable-INS-01 | major | No `[Run]` section; finish text changed only on failure; one shortcut, no Workbench | Open | `1babc4b06` | Landed; installed proof pending |
| OPUS-046 | major | One "AIRK Admin" shortcut, no finish-page next steps, no launch after install | Open | `1babc4b06` | Landed; installed proof pending |
| grok-023 | major | Wizard pages reviewed; finish needs next steps; uninstall file-in-use is a known issue | Open | `1babc4b06` | Next steps landed; installed proof pending; file-in-use stays a known issue (decision 128) |
| AGY-IN-02 | major | "Earlier AIRK installations" page shown on a fresh install | Open | `1babc4b06` | Landed; installed proof pending |
| AGY-IN-03 | major | `~/.local/bin` link made only if the folder exists, yet PATH advice always names it | Open | `1babc4b06` | Landed; installed proof pending |
| AGY-IN-04 | major | The new-terminal PATH caveat is only in the README, not on the finish page | Open | `1babc4b06` | Landed; installed proof pending |
| ASTRA-015 | major | Package READMEs say indexes are removed, then that reinstall keeps them | Open | `1babc4b06` | README sentences corrected; upgrade in place and its text follow in the Linux and macOS upgrade |
| grok-035 | major | Unix installers print no next steps; macOS consent message does not name the settings pane | Open | `1babc4b06` | Text landed; the macOS settings pane name and consent step need a Mac |
| SOL-045 | minor | Unix finish commands vary and give generic `~/.local/bin` advice even when no link was made | Open | `1babc4b06` | Landed; installed proof pending |
| AGY-IN-05 | minor | Uninstaller hook list is hand-written (its claim that other agents' hooks are left behind is wrong) | Open | `d60b79618`, `1babc4b06` | Installer now calls `agents hooks remove-all`; installed proof pending |
| fable-INS-02 | minor | "AIRK Admin" in the shortcut, a VS Code command, the walkthrough and CLI errors | Open | `1babc4b06` | Shortcut, installers, Help and release text landed; VS Code command and CLI errors stay with their screens |
| AGY-IN-07 | cosmetic | Mojibake dash on line 1 of both `README.txt.in` templates | Open | `1babc4b06` | Landed; installed proof pending |

## WP-04 · VS Code entry points

Remedy: [vscode-entry-points-fix.md](vscode-entry-points-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| COP-B02 | blocker | Walkthrough steps complete on command invocation even when prerequisites are unmet | Closed | `9bf875171` | `packages/vscode/src/test/workbenchEntry.test.ts`, "the walkthrough completes on setup facts and Search Selection is editor-context only"; `packages/vscode/src/test/setupSidebar.test.ts`, "published text without a current scope offers Choose folders and retains facts after a refused read" |
| grok-001 | blocker | "Create an index" links the Workbench and completes when it opens | Closed | `9bf875171` | `packages/vscode/src/test/workbenchEntry.test.ts`, "the walkthrough completes on setup facts and Search Selection is editor-context only" |
| AGY-VS-02 | blocker | Activity Bar opens a blank Workbench in any state; recovery never runs and the side bar closes | Closed | `9bf875171` | `packages/vscode/src/test/setupSidebar.test.ts`, "the AIRK sidebar shows setup and routes without opening or closing its editor" |
| AGY-VS-08 | major | Walkthrough says AIRK Admin, completes on commands, step 2 links the wrong page | Closed | `9bf875171` | `packages/vscode/src/test/workbenchEntry.test.ts`, "the walkthrough completes on setup facts and Search Selection is editor-context only" |
| ASTRA-001 | major | Walkthrough completion marks visits as accomplishments; cancelled connect counts | Closed | `9bf875171` | `packages/vscode/src/test/workbenchEntry.test.ts`, "the walkthrough completes on setup facts and Search Selection is editor-context only"; `packages/vscode/src/test/setupSidebar.test.ts`, "sidebar and status share the first text index, file counts and scoped progress route" |
| SOL-023 | major | Opening Workbench can mark indexing and searching done | Closed | `9bf875171` | `packages/vscode/src/test/workbenchEntry.test.ts`, "the walkthrough completes on setup facts and Search Selection is editor-context only"; `packages/vscode/src/test/setupSidebar.test.ts`, "published text without a current scope offers Choose folders and retains facts after a refused read" |
| fable-VSX-05 | major | Walkthrough wording, shared completion event and missing steps | Open | `9bf875171` | The index and agent steps complete on facts; the search step waits for SCR-02 |
| OPUS-024 | major | Walkthrough steps tick on commands and skip trust, scope, sign-in and permissions | Open | | |
| grok-022 | major | Connect step names three clients and never mentions the scope default | Open | | |
| fable-VSX-01 | major | Status bar item always opens Workbench, whatever its text says | Closed | `79d4d79bd` | `packages/vscode/src/test/serviceDialogs.test.ts`, "status bar command and tooltip match every base service state" |
| ASTRA-039 | major | Status click opens a Workbench that cannot work; launcher closes the side bar | Closed | `79d4d79bd` | `packages/vscode/src/test/serviceDialogs.test.ts`, "status bar command and tooltip match every base service state" |
| grok-019 | major | Status bar click should run the action that matches the state | Closed | `79d4d79bd` | `packages/vscode/src/test/serviceDialogs.test.ts`, "status bar command and tooltip match every base service state" |
| fable-VSX-04 | major | Activity Bar view is empty, behaves like a button and hides recovery messages | Closed | `9bf875171` | `packages/vscode/src/test/setupSidebar.test.ts`, "the AIRK sidebar shows setup and routes without opening or closing its editor" and "a fresh check that finds the service stopped produces one actionable notification" |
| fable-VSX-02 | major | Untrusted or native-off windows get no notification; commands grey out unexplained | Closed | `79d4d79bd` | `packages/vscode/src/test/setupSidebar.test.ts`, "a gated window gives one notification for each observed prerequisite" and "palette commands explain workspace trust or disabled native execution without starting discovery" |
| grok-032 | major | Gated commands disappear from the palette instead of showing a reason | Closed | `79d4d79bd` | `packages/vscode/src/test/workbenchEntry.test.ts`, "the untrusted Command Palette has all 28 reviewed AIRK commands"; `setupSidebar.test.ts`, "palette commands explain workspace trust or disabled native execution without starting discovery" |
| fable-VSX-03 | major | "Not now" silences the install offer in every window forever | Closed | `79d4d79bd` | `packages/vscode/src/test/serviceDialogs.test.ts`, "Not now suppresses the install offer only in the current window" |
| ASTRA-040 | major | "Review setup attempt" shows an empty success panel | Closed | `79d4d79bd` | `packages/vscode/src/test/serviceDialogs.test.ts`, "Review Setup Attempt with no pending marker explains how to show setup" and "a recorded setup failure offers direct plain review in Service and recovery" |
| OPUS-025 | minor | Status bar always opens Workbench and never reports index or agent readiness | Closed | `9bf875171` | `packages/vscode/src/test/setupSidebar.test.ts`, "sidebar and status share the first text index, file counts and scoped progress route" |
| OPUS-026 | minor | Gated state shows no notification and hides commands | Closed | `79d4d79bd` | `packages/vscode/src/test/workbenchEntry.test.ts`, "the untrusted Command Palette has all 28 reviewed AIRK commands"; `setupSidebar.test.ts`, "palette commands explain workspace trust or disabled native execution without starting discovery" |
| OPUS-030 | minor | Only the Activity Bar path has recovery; Open Workbench has none | Open | | |
| COP-N02 | minor | Activity Bar is an empty one-shot launcher | Closed | `9bf875171` | `packages/vscode/src/test/setupSidebar.test.ts`, "the AIRK sidebar shows setup and routes without opening or closing its editor" |
| COP-N03 | minor | Status bar click always opens Workbench | Closed | `79d4d79bd` | `packages/vscode/src/test/serviceDialogs.test.ts`, "status bar command and tooltip match every base service state" |
| COP-N04 | minor | Search selection with an empty selection opens a blank Workbench | Open | | |
| SOL-022 | minor | Clicking AIRK opens an editor and closes the side bar | Closed | `9bf875171` | `packages/vscode/src/test/setupSidebar.test.ts`, "the AIRK sidebar shows setup and routes without opening or closing its editor" |
| grok-008 | minor | Launcher tree is empty and closes the side bar without explanation | Closed | `9bf875171` | `packages/vscode/src/test/setupSidebar.test.ts`, "the AIRK sidebar shows setup and routes without opening or closing its editor" |
| grok-048 | minor | Search selection in an unindexed folder opens an empty search instead of Add a folder | Open | | |
| AGY-VS-13 | minor | Double "AIRK:" prefixes and unclear browser-versus-editor Management commands | Closed | `963843aa7` | `packages/vscode/src/test/management.test.ts`, "package contributes the Workbench launcher and commands for the Management and Help editor panels" |
| AGY-VS-14 | minor | Startup error always says "could not be found" (its untrusted-workspace case is unlikely, see Causes) | Closed | `79d4d79bd` | `packages/vscode/src/test/setupSidebar.test.ts`, "an unexpected startup check failure explains the actual cause and offers Check again and Show Output" |
| fable-VSX-07 | minor | Mixed category/title prefixes; hidden runRecordRequest only opens Record settings | Open | `79d4d79bd` | Names landed; the hidden records command is removed after SCR-02 |
| fable-VSX-08 | minor | Search selection has no context-menu entry or keybinding | Open | `79d4d79bd` | Editor menu entry and search prompt landed; the result page waits for SCR-02 |
| fable-VSX-09 | minor | `requireReady()` and `safe()` show two notifications for one failure | Closed | `79d4d79bd` | `packages/vscode/src/test/setupSidebar.test.ts`, "a fresh check that finds the service stopped produces one actionable notification" |
| fable-VSX-10 | minor | Connect quick pick has a hand-written client list and no next step after success | Closed | `963843aa7` | `packages/admin/test/agentCatalogConsumers.test.mjs`, "the generated inventory, connection, recording and sign-in menus have the reviewed agent capabilities"; `packages/vscode/src/test/serviceDialogs.test.ts`, "Connect can save only the reviewed folder and unchanged window scope" |
| fable-VSX-11 | minor | Pending setup flag survives reload but the failure kind does not | Closed | `79d4d79bd` | `packages/vscode/src/test/serviceDialogs.test.ts`, "a failed setup attempt retains exact exit evidence across reload" |
| OPUS-027 | cosmetic | "AIRK: AIRK:" title; Admin versus Management; three agent-command phrasings | Closed | `963843aa7` | `packages/vscode/src/test/management.test.ts`, "package contributes the Workbench launcher and commands for the Management and Help editor panels" |
| OPUS-029 | cosmetic | Launcher view is empty; its welcome link is never seen | Open | `79d4d79bd` | The view has content; the old welcome link is removed after SCR-02 |
| grok-026 | cosmetic | Hidden runRecordRequest still contributed; Open AIRK Admin needs a browser note | Open | | |
| fable-VSX-12 | cosmetic | Appearance and native execution filed under "AIRK: Command Line" | Open | `79d4d79bd` | Settings groups landed; the proving test is still to be named |
| grok-044 | cosmetic | Response-mode setting needs a reload hint near the Agents page | Open | | |
| fable-VSX-13 | cosmetic | Install modal detail is one dense paragraph | Closed | `79d4d79bd` | `packages/vscode/src/test/setupSidebar.test.ts`, "the automatic installer review uses the approved three-line decision" |

## WP-05 · Projects and terminology

Remedy: [project-spaces-and-terminology-fix.md](project-spaces-and-terminology-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| COP-B03 | blocker | Folder added is reported but looks unsearchable until Make readable (the Make readable part is wrong; setup creates the set) | Closed | `55b767a9a` | `packages/admin/test/projects.dom.test.mjs`, "adding a folder shows its project without a reload and leads to the Workbench" |
| ASTRA-020 | blocker | A newly created project does not appear in the picker | Closed | `7d791281a`, `55b767a9a` | `packages/admin/test/projects.dom.test.mjs`, "adding a folder shows its project without a reload and leads to the Workbench"; terminal part in `7d791281a` |
| ASTRA-013 | blocker | Empty terminal picker has no route to creating a project | Closed | `7d791281a`, `55b767a9a`, `718b11174` | `physical_f4_requests_setup_but_f4_with_text_does_not` and `empty_catalog_explains_the_same_recovery_command` in `airkctl` |
| SOL-038 | blocker | Terminal "No projects" suggests starting an already running service | Closed | `7d791281a`, `55b767a9a`, `718b11174` | `empty_catalog_explains_the_same_recovery_command` in `airkctl` |
| AGY-BM-07 | major | Index sets versus project spaces; claims Make readable is required (wrong for new folders) | Closed | `55b767a9a` | `packages/admin/test/projects.dom.test.mjs`, "adding a folder shows its project without a reload and leads to the Workbench" |
| OPUS-033 | major | Folder-added result says nothing about searching it and has no Workbench link | Closed | `55b767a9a` | `packages/admin/test/projects.dom.test.mjs`, "adding a folder shows its project without a reload and leads to the Workbench" |
| OPUS-032 | major | Project space, index set, project and workspace all name one object | Open | `7d791281a`, `55b767a9a` | Projects and indexes landed; old names remain on screens listed in `oldNames.dom.test.mjs` and `old-names.test.mjs` |
| COP-M14 | major | Several names for one project and scope journey | Open | `7d791281a`, `55b767a9a` | Projects and indexes landed; old names remain on screens listed in `oldNames.dom.test.mjs` and `old-names.test.mjs` |
| grok-038 | major | Three different empty-state names for the same setup chain | Open | `7d791281a`, `55b767a9a` | Projects and indexes landed; old names remain on screens listed in `oldNames.dom.test.mjs` and `old-names.test.mjs` |
| AGY-CLI-04 | major | Empty terminal catalog shows an irrelevant start hint and no setup command | Closed | `7d791281a`, `55b767a9a`, `718b11174` | `empty_catalog_explains_the_same_recovery_command` in `airkctl`; `open_prints_a_clean_bookmark_when_the_desktop_is_unavailable` in `airk-cli` |
| COP-M02 | major | Terminal has no setup action for an empty project or index scope | Closed | `7d791281a`, `55b767a9a`, `718b11174` | `physical_f4_requests_setup_but_f4_with_text_does_not`, `unix_terminal_keys_decode_fragmented_input_and_suppress_paste_actions` and `a_folder_prefill_keeps_a_windows_drive_path` |
| fable-TRM-01 | major | Terminal empty project list names no command | Closed | `7d791281a`, `55b767a9a`, `718b11174` | `empty_catalog_explains_the_same_recovery_command` in `airkctl` |
| OPUS-043 | major | Terminal "No projects" and "no default read indexes" messages name no command or page | Closed | `7d791281a`, `55b767a9a`, `718b11174` | `empty_catalog_explains_the_same_recovery_command` in `airkctl`; `opening_reports_the_clean_bookmark_and_keeps_other_refusals`. The "no default read indexes" text was read in the source |
| fable-BMG-07 | minor | Add folder result leads nowhere; browser index detail has no Open Workbench | Closed | `55b767a9a` | `packages/admin/test/projects.dom.test.mjs`, "adding a folder shows its project without a reload and leads to the Workbench" |
| fable-BMG-13 | minor | "Make readable" section and catalog jargon on every index | Closed | `55b767a9a` | `packages/admin/test/projects.dom.test.mjs`, "an index in a project names the project and offers no second way to make it readable" |
| fable-BMG-08 | minor | Same object named project space, index set, project, workspace, search scope | Open | `55b767a9a` | Projects and indexes landed; old names remain on screens listed in `oldNames.dom.test.mjs` and `old-names.test.mjs` |

## WP-06 · Navigation between Management and Workbench

Remedy: [management-workbench-navigation-fix.md](management-workbench-navigation-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| AGY-BM-03 | blocker | No Workbench link in browser Management; index detail Open Workbench suppressed; Add folder result leads nowhere | Closed | `55b767a9a` | `packages/admin/test/projects.dom.test.mjs`, "adding a folder shows its project without a reload and leads to the Workbench" and "Open Workbench in the menu opens the last project, the only project, or the Projects page" |
| grok-known-03 | blocker | Open group has only Help and Project spaces; Search and Review open the same picker; empty picker dead-ends | Closed | `55b767a9a` | `packages/admin/test/projects.dom.test.mjs`, "Open Workbench in the menu opens the last project, the only project, or the Projects page" and "without a project, the Projects page gives the step that creates one" |
| grok-003 | major | Browser "Search and evidence" and "Review" render only the project picker | Closed | `55b767a9a`, `47db7ec66`, `82f503032`, `3da3356ee` | `packages/admin/test/workbenchDelayed.dom.test.mjs`, "old Search and Review addresses preserve their named tool after the person opens a project" |
| fable-BMG-02 | major | Search and evidence, Review and the scoring page are project pickers; scoring links in a loop | Closed | `55b767a9a`, `47db7ec66`, `82f503032`, `3da3356ee` | `packages/admin/test/workbenchDelayed.dom.test.mjs`, "old Search and Review addresses preserve their named tool after the person opens a project" |
| ASTRA-003 | major | VS Code "Open Workbench" on an index discards the index and opens the current scope | Open | | |
| COP-M01 | major | VS Code index "Open Workbench" opens a generic Workbench | Open | | |
| OPUS-053 | major | Workbench "Switch workspace" and "Project picker" land on Indexes and sources | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| OPUS-034 | minor | Browser index detail never shows "Open Workbench" because `onUseScope` is not passed | Closed | `55b767a9a` | `packages/admin/test/projects.dom.test.mjs`, "an index in a project names the project and offers no second way to make it readable" and captures of the index page |
| SOL-048 | minor | Search and evidence loses its guided task when routed through the picker | Closed | `55b767a9a`, `47db7ec66`, `82f503032`, `3da3356ee` | `packages/admin/test/workbenchDelayed.dom.test.mjs`, "old Search and Review addresses preserve their named tool after the person opens a project" |

## WP-07 · Agent conversation readiness

Remedy: [agent-chat-readiness-fix.md](agent-chat-readiness-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| OPUS-001 | blocker | Browser agent menu disabled; helper requirement shown only after the hidden button, command unnamed | Closed | `47db7ec66` | `packages/admin/test/workbenchConversation.dom.test.mjs`, "when the browser helper is missing, the exact command and Check again appear without losing the draft" and "delayed capabilities, three menus, Refresh agents keeping the choice, evidence bytes line and removed old controls" |
| OPUS-002 | major | Neither host loads installed agents when the Workbench opens | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| fable-BWB-01 | blocker | Browser agent dropdown disabled until hidden "Choose or refresh clients"; command not named | Closed | `47db7ec66` | `packages/admin/test/workbenchConversation.dom.test.mjs`, "when the browser helper is missing, the exact command and Check again appear without losing the draft" and "delayed capabilities, three menus, Refresh agents keeping the choice, evidence bytes line and removed old controls" |
| fable-VWB-01 | blocker | VS Code agent dropdown holds only "Choose an agent" | Open | | |
| AGY-BW-01 | blocker | Browser `helper` never checked on mount; refresh button inside collapsed details | Closed | `47db7ec66` | `packages/admin/test/workbenchConversation.dom.test.mjs`, "when the browser helper is missing, the exact command and Check again appear without losing the draft" and "delayed capabilities, three menus, Refresh agents keeping the choice, evidence bytes line and removed old controls" |
| AGY-VS-04 | blocker | VS Code never calls `composer.clients` on open; Preview enabled but fails | Open | | |
| ASTRA-005 | blocker | Browser first-use picker unusable until a hidden capability check | Closed | `47db7ec66` | `packages/admin/test/workbenchConversation.dom.test.mjs`, "when the browser helper is missing, the exact command and Check again appear without losing the draft" and "delayed capabilities, three menus, Refresh agents keeping the choice, evidence bytes line and removed old controls" |
| SOL-013 | blocker | Fresh browser chat has no primary action to set up an agent | Closed | `47db7ec66` | `packages/admin/test/workbenchConversation.dom.test.mjs`, "when the browser helper is missing, the exact command and Check again appear without losing the draft" and "delayed capabilities, three menus, Refresh agents keeping the choice, evidence bytes line and removed old controls" |
| COP-B04 | blocker | Browser chat asks for a terminal helper without the exact command | Closed | `47db7ec66` | `packages/admin/test/workbenchConversation.dom.test.mjs`, "when the browser helper is missing, the exact command and Check again appear without losing the draft" and "delayed capabilities, three menus, Refresh agents keeping the choice, evidence bytes line and removed old controls" |
| grok-017 | major | Helper-missing text says "local AIRK command line", not `airk workbench --web` | Closed | `47db7ec66` | `packages/admin/test/workbenchConversation.dom.test.mjs`, "when the browser helper is missing, the exact command and Check again appear without losing the draft" and "delayed capabilities, three menus, Refresh agents keeping the choice, evidence bytes line and removed old controls" |
| COP-M05 | major | Agent profiles and Feedback offer actions before helper availability is known | Open | `963843aa7` | Agent profiles landed; Feedback waits for lane A |
| OPUS-045 | major | `airk workbench --web` prints nothing about keeping the terminal open or the working folder | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| fable-VWB-14 | major | VS Code hides sign-in status and lets unavailable agents be selected | Open | | |
| SOL-014 | major | Browser unavailable agent shows only its name; refresh switches agent silently | Closed | `47db7ec66` | `packages/admin/test/workbenchConversation.dom.test.mjs`, "not signed in keeps the chosen agent, shows its login command with Copy command, and recovers on Refresh agents" |
| fable-VWB-03 | major | VS Code Preview needs folder, agents and a prior search, none stated | Open | | |
| OPUS-003 | major | VS Code Preview refuses until a search has run, with internal wording | Open | | |
| OPUS-012 | major | Browser Preview and Send disabled with no reason | Closed | `47db7ec66` | `packages/ui/test/composeDraft.test.mjs`, "composerReadiness returns the first unmet condition, its way out and button state" |
| fable-BWB-09 | minor | Browser Preview/Send give no reason; button names differ between hosts | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| SOL-026 | major | VS Code Preview has no busy state and can be superseded by repeated clicks | Open | | |
| grok-039 | cosmetic | Composer's disable-with-reason messages are the pattern to reuse | Open | | |
| ASTRA-024 | major | VS Code agent working folder fixed to the first local folder | Open | | |
| SOL-025 | major | VS Code offers no working-folder choice; browser does | Open | | |
| ASTRA-004 | major | Propose Options and Use in draft replace the message and invalidate the preview | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| SOL-046 | major | Propose Options means different things in the two hosts | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| fable-VWB-18 | minor | Propose Options disabled without reason in VS Code, always enabled in browser | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| OPUS-022 | minor | Propose Options and Use in draft disabled without reason; Stop hidden | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| ASTRA-006 | major | Byte count ignores the context toggle and Help chat | Closed | `47db7ec66` | `packages/admin/test/workbenchReview.dom.test.mjs`, "the conversation gives the size to send only for the preview it came from" |
| fable-VWB-16 | minor | "Send screen context" actually controls all selected evidence | Open | | |
| AGY-BW-10 | major | Browser Allow sub-agents permanently disabled, tooltip only | Closed | `47db7ec66` | `packages/admin/test/workbenchReview.dom.test.mjs`, "Preview opens the review in place of the results, and Send sends exactly that message" |
| AGY-VS-12 | major | VS Code Allow sub-agents permanently disabled, tooltip only | Open | | |
| ASTRA-052 | minor | Allow sub-agents disabled in both hosts; console supports it | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| fable-VWB-17 | minor | Allow sub-agents checkbox has no handler, only a tooltip | Open | | |
| grok-005 | minor | Always-disabled Allow sub-agents; console `/subagents` works | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| OPUS-011 | minor | Allow sub-agents disabled; VS Code hard-codes `allow_subagents: false` | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| SOL-032 | minor | Allow sub-agents looks configurable but is not | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| fable-VWB-25 | minor | Same editing level called "Auto" and "Edit automatically" | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| OPUS-013 | minor | Editing level names differ; billing shown differently | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| fable-BWB-08 | minor | Browser always prints "Billing: Unknown" | Open | `47db7ec66` | The browser still shows "Billing: Unknown", because the service reports no more |
| fable-VWB-24 | minor | `agentDisplayName` shows Antigravity as "agy" | Closed | `47db7ec66` | `packages/admin/test/workbenchConversation.dom.test.mjs`, "no agent installed names supported agents without Gemini CLI and keeps the draft after Refresh agents" |
| grok-016 | minor | `agentDisplayName` omits agy and gemini | Closed | `47db7ec66` | `packages/admin/test/workbenchConversation.dom.test.mjs`, "no agent installed names supported agents without Gemini CLI and keeps the draft after Refresh agents" |
| SOL-015 | major | Compose bookmark id does not reopen the saved transcript | Closed | `47db7ec66` | `packages/admin/test/workbenchProject.dom.test.mjs`, "an address of an earlier conversation says that it was not saved here, and starts a new one" |
| AGY-CLI-05 | major | Terminal Workbench hard-codes the Claude adapter | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| SOL-040 | major | Terminal defaults to Claude and swallows the permission failure | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| OPUS-021 | cosmetic | VS Code Tool activity shows the raw phase string | Open | | |
| OPUS-050 | cosmetic | Attachment budget control only in VS Code; browser sends null | Closed | `47db7ec66` | `packages/admin/test/workbenchReview.dom.test.mjs`, "Preview opens the review in place of the results, and Send sends exactly that message" |
| grok-050 | cosmetic | Browser composer has no link to agent profiles | Open | | |

## WP-08 · Agent catalog and discovery

Remedy: [agent-discovery-fix.md](agent-discovery-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| OWNER-01 | blocker | VS Code "Check installed agents and sign-in" is always refused, and the page shows nothing | Closed | `963843aa7` | `packages/vscode/src/test/managementOwnerRoutes.test.ts`, "Agents reports a delayed check before the native refusal and allows the same check again" |
| grok-known-02 | blocker | Browser Connection and Sign-in always "Not checked"; fixed folders; no Gemini; four lists (recorded in this note) | Closed | `963843aa7` | `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Admin Agents shows every installed CLI in native roster order" |
| OPUS-054 | major | Inventory and Connection columns (recorded in this note) | Closed | `963843aa7` | `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Admin Agents shows every installed CLI in native roster order" |
| grok-049 | major | Browser button and table promise sign-in checks they cannot make | Closed | `963843aa7` | `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Admin Agents shows every installed CLI in native roster order" |
| fable-SHR-01 | major | At least twelve hand-written agent lists, not four | Closed | `963843aa7` | `packages/admin/test/agentCatalogConsumers.test.mjs`, "the generated inventory, connection, recording and sign-in menus have the reviewed agent capabilities" and "production source adds no hand-written agent lists outside the catalog owners" |
| AGY-UI-02 | major | Five divergent hand-written agent lists | Closed | `963843aa7` | `packages/admin/test/agentCatalogConsumers.test.mjs`, "the generated inventory, connection, recording and sign-in menus have the reviewed agent capabilities" and "production source adds no hand-written agent lists outside the catalog owners" |
| OPUS-039 | minor | Activity recording has its own agent menu; browser omits connect actions without saying why | Closed | `963843aa7` | `packages/admin/test/agentCatalogConsumers.test.mjs`, "the generated inventory, connection, recording and sign-in menus have the reviewed agent capabilities" |
| AGY-VS-07 | major | `airk agents connect` and its VS Code wrapper support only three clients | Closed | `963843aa7` | `packages/admin/test/agentCatalogConsumers.test.mjs`, "the generated inventory, connection, recording and sign-in menus have the reviewed agent capabilities" |
| fable-VSX-10 | minor | Connect quick pick is hand-written; success message gives no next step | Closed | `963843aa7` | `packages/admin/test/agentCatalogConsumers.test.mjs`, "the generated inventory, connection, recording and sign-in menus have the reviewed agent capabilities"; `packages/vscode/src/test/serviceDialogs.test.ts`, "Connect can save only the reviewed folder and unchanged window scope" |
| AGY-IN-05 | minor | Uninstaller hard-codes three hook clients (complete today, but a duplicate list) | Open | `d60b79618`, `1babc4b06` | Installer now calls `agents hooks remove-all`; installed proof pending |
| grok-011 | blocker | Connected MCP agents get `scope_required` until a default scope is saved | Closed | `963843aa7` | `packages/vscode/src/test/serviceDialogs.test.ts`, "Connect can save only the reviewed folder and unchanged window scope"; `packages/vscode/scripts/management-dom.test.mjs`, "Management mounts shared pages using scoped fixture responses and named controls" |
| ASTRA-038 | major | Copilot MCP choice can yield no definitions with no explanation | Closed | `963843aa7` | `packages/vscode/src/test/serviceDialogs.test.ts`, "Copilot status uses the provider gates and discards a delayed endpoint after installation changes" |
| SOL-024 | major | Per-window Copilot opt-in invisible; provider gates silent | Closed | `963843aa7` | `packages/vscode/src/test/serviceDialogs.test.ts`, "Copilot status uses the provider gates and discards a delayed endpoint after installation changes"; `packages/vscode/scripts/management-dom.test.mjs`, "Management mounts shared pages using scoped fixture responses and named controls" |
| fable-VSX-06 | major | Registration setting defaults on, but a hidden per-window choice is also needed | Closed | `963843aa7` | `packages/vscode/src/test/serviceDialogs.test.ts`, "Copilot status uses the provider gates and discards a delayed endpoint after installation changes"; `packages/vscode/scripts/management-dom.test.mjs`, "Management mounts shared pages using scoped fixture responses and named controls" |
| grok-041 | major | No in-UI explanation when Copilot cannot see AIRK | Closed | `963843aa7` | `packages/vscode/scripts/management-dom.test.mjs`, "Management mounts shared pages using scoped fixture responses and named controls" |
| fable-BMG-01 | major | Browser agent, settings, record and usage pages send the user to VS Code with no command | Closed | `963843aa7` | `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Agent details wait for the endpoint and copy the selected agent entry" |
| grok-004 | major | Browser Connect card and Agent settings point only to VS Code | Closed | `963843aa7` | `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Agent details wait for the endpoint and copy the selected agent entry" |
| AGY-BM-08 | major | Endpoint URL hidden; snippets behind a second disclosure; "Workspaces" name mismatch | Closed | `963843aa7` | `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Agent details wait for the endpoint and copy the selected agent entry" |
| fable-BMG-10 | minor | Local agent connection card shows no address and no next step | Closed | `963843aa7` | `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Agent details wait for the endpoint and copy the selected agent entry" |
| OPUS-040 | minor | Browser Agent settings read-only; only a collapsed VS Code instruction says why | Closed | `963843aa7` | `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Agent details wait for the endpoint and copy the selected agent entry" |
| AGY-BM-04 | major | Service-level Agent profiles menu does nothing; error text generic | Closed | `963843aa7` | `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Agent profiles offers a command until the selected project helper answers" |
| fable-BMG-03 | major | Inert Agent menu and "Find a project helper"; "helper" never explained | Closed | `963843aa7` | `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Agent profiles offers a command until the selected project helper answers" |
| SOL-004 | major | "Find a project helper" is a project chooser; helper launch never explained | Closed | `963843aa7` | `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Agent profiles offers a command until the selected project helper answers" |
| ASTRA-012 | minor | "Find a project helper" lists projects without checking any helper | Closed | `963843aa7` | `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Agent profiles offers a command until the selected project helper answers" |
| COP-M05 | major | Agent profiles offer actions before helper availability (fix shared with agent-chat-readiness-fix.md) | Closed | `963843aa7` | `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Agent profiles offers a command until the selected project helper answers" |

## WP-08a · Gemini CLI as a Workbench agent (removed from 1.9.1)

Decision 135 removed the package. Its three findings stay here until SCR-06 proves the agent names and the missing-agent reason.

Remedy: [gemini-workbench-agent.md](gemini-workbench-agent.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| grok-known-02 | blocker | Check installed agents omits Gemini (`ADAPTERS` has no `gemini`) | Closed | `963843aa7` | `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Admin Agents shows every installed CLI in native roster order" |
| fable-VWB-24 | minor | Workbench shows unknown agent ids raw | Closed | `47db7ec66` | `packages/admin/test/workbenchConversation.dom.test.mjs`, "no agent installed names supported agents without Gemini CLI and keeps the draft after Refresh agents" |
| grok-016 | minor | `agentDisplayName` knows four ids | Closed | `47db7ec66` | `packages/admin/test/workbenchConversation.dom.test.mjs`, "no agent installed names supported agents without Gemini CLI and keeps the draft after Refresh agents" |

## WP-09 · Storyboard content and real review entry points

Remedy: [design-sample-content-fix.md](design-sample-content-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| AGY-BW-04 | blocker | Browser role buttons search storyboard phrases; review launchers carry demo labels | Closed | `47db7ec66` | `packages/admin/test/workbenchResults.dom.test.mjs`, "Search starts with one box and asks for passages, and the page stays usable while it waits" |
| AGY-UI-01 | blocker | Shared review modules embed storyboard copy (its call to remove `manuscript_docx` is wrong; see Causes) | Open | | |
| AGY-VS-05 | blocker | VS Code Change reports and Run activity open fixed 'patch' and 'hold' forms; empty project gives bare text | Open | | |
| ASTRA-050 | major | Role starters search for the sample project in every workspace | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| fable-VWB-07 | major | Role guides and Role menu put fixture queries into the user's project | Open | | |
| fable-VWB-08 | major | Review flows have fixture titles, closed forms and raw-ID case inputs | Open | | |
| OPUS-004 | major | Role guides fill sample queries; VS Code Role menu overwrites the typed query | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| OPUS-005 | major | Scenario launchers name the design mock's story | Open | `47db7ec66`, `82f503032`, `3da3356ee` | The browser bundle has no story launchers; VS Code follows in the VS Code half of SCR-05 |
| OPUS-019 | major | Run activity and Change reports open different screens per host | Open | `47db7ec66`, `82f503032`, `3da3356ee` | Browser Run activity and Change reports open Activity and Records; VS Code follows in the VS Code half of SCR-05 |
| fable-BWB-05 | major | Same rail entry opens different screens in browser and VS Code | Open | `47db7ec66`, `82f503032`, `3da3356ee` | Browser Run activity and Change reports open Activity and Records; VS Code follows in the VS Code half of SCR-05 |
| ASTRA-022 | major | Browser Change reports opens the activity trail | Closed | `47db7ec66`, `82f503032`, `3da3356ee` | `packages/admin/test/browserProjectShell.dom.test.mjs`, `packages/admin/test/workbenchSearch.dom.test.mjs`, "the second view of Activity reads agent facts from the chosen index, and Run activity lists a session" and "records open from clean storage, keep newer details, and Activity keeps the opened run beside its sessions" |
| AGY-VS-09 | major | Query records opens Record settings; Assignments and Policy settings duplicate Agents | Open | | |
| ASTRA-023 | major | VS Code Query records opens record settings, browser opens records | Open | | |
| AGY-UI-03 | major | Case review requires typed run ID, decision ID and two SHA-256 values | Open | `46a0fab25`, `82f503032`, `3da3356ee` | The browser case review lists witnessed runs from the chosen folder; VS Code follows in the VS Code half of SCR-05 |
| ASTRA-032 | major | Witnessed-case flow needs an opaque run ID before any work | Open | `46a0fab25`, `82f503032`, `3da3356ee` | The browser case review lists witnessed runs from the chosen folder; VS Code follows in the VS Code half of SCR-05 |
| AGY-UI-04 | major | Editorial and run review start collapsed with a disabled main button | Open | `46a0fab25`, `82f503032`, `3da3356ee` | Browser Records opens the review forms; VS Code follows in the VS Code half of SCR-05 |
| ASTRA-033 | major | Required review inputs and their reasons are hidden in Edit review | Open | `46a0fab25`, `82f503032`, `3da3356ee` | Browser Records opens the review forms; VS Code follows in the VS Code half of SCR-05 |
| grok-042 | minor | Role-gated launchers and Compare remedies; case producer limits unexplained | Open | `82f503032`, `3da3356ee` | The browser bundle has no story launchers; VS Code follows in the VS Code half of SCR-05 |
| SOL-033 | minor | Generic review introduced as "Review exporter patch" | Open | `47db7ec66`, `82f503032`, `3da3356ee` | The browser bundle has no story launchers; VS Code follows in the VS Code half of SCR-05 |
| ASTRA-034 | minor | "Use … search" fills the box in the browser but runs a search in VS Code | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |

## WP-10 · Inspect a passage where it was selected

Remedy: [inspect-passage-fix.md](inspect-passage-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| OPUS-052 | major | VS Code Inspect passage seems to do nothing (recorded in this note) | Open | | |
| grok-known-05 | major | No busy state; source panel below all results; failure at the top | Open | | |
| AGY-VS-01 | blocker | Claims a workspace-route scope mismatch as the root cause; checked and not confirmed | Open | | |
| AGY-BW-02 | blocker | Browser Inspect passage fills a card below the results and hides the text behind a second button | Closed | `47db7ec66` | `packages/admin/test/workbenchResults.dom.test.mjs`, "a passage opens under its row, and one that fails says so there and can be tried again" |
| fable-BWB-02 | major | Browser source card after the result list; full text only after "Inspect source →" | Closed | `47db7ec66` | `packages/admin/test/workbenchResults.dom.test.mjs`, "a passage opens under its row, and one that fails says so there and can be tried again" |
| OPUS-007 | major | Browser has the same layout fault for Inspect and Add to context | Closed | `47db7ec66` | `packages/admin/test/workbenchResults.dom.test.mjs`, "a passage opens under its row, and one that fails says so there and can be tried again" |
| SOL-011 | major | Browser inspect needs a second disclosure; focus moves only then | Closed | `47db7ec66` | `packages/admin/test/workbenchResults.dom.test.mjs`, "a passage opens under its row, and one that fails says so there and can be tried again" |
| grok-014 | major | Open file refuses for a folder outside the window, after the panel is drawn | Open | | |
| fable-VWB-23 | minor | Open file refusals shown as the generic top notice; button always enabled | Open | | |

## WP-11 · Add a passage to context with a visible outcome

Remedy: [add-to-context-fix.md](add-to-context-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| OPUS-051 | blocker | VS Code Add to context fails silently (recorded in this note) | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| grok-known-07 | blocker | No busy state; failure at the top also marks the search failed | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| AGY-VS-01 | blocker | Claims a workspace-route scope mismatch as the root cause; checked and not confirmed | Open | | |
| OPUS-007 | major | Browser Add to context failure goes to the off-screen "Current source" card | Closed | `47db7ec66` | `packages/admin/test/workbenchResults.dom.test.mjs`, "adding a passage changes its row and the Context count, and a refusal stays on its row" |
| AGY-BW-03 | blocker | Browser Add to context does nothing when the fetched content is truncated | Closed | `47db7ec66` | `packages/admin/test/workbenchResults.dom.test.mjs`, "adding a passage changes its row and the Context count, and a refusal stays on its row" |
| fable-BWB-03 | major | Browser failure and 128-item message shown below the results; all buttons disabled | Closed | `47db7ec66` | `packages/admin/test/workbenchResults.dom.test.mjs`, "adding a passage changes its row and the Context count, and a refusal stays on its row" |
| SOL-012 | major | Browser read can succeed with no origin and add nothing, with no reason | Closed | `47db7ec66` | `packages/admin/test/workbenchResults.dom.test.mjs`, "adding a passage changes its row and the Context count, and a refusal stays on its row" |

## WP-12 · Evidence desk actions

Remedy: [evidence-desk-actions-fix.md](evidence-desk-actions-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| AGY-BW-05 | blocker | Browser Evidence desk reuses the same display-only cards | Open | | |
| OPUS-008 | major | Browser Evidence desk has no Inspect, Open, Add to context or Check citation | Open | | |
| grok-known-06 | major | Evidence cards display-only; Passage to check filled from Search; readiness repeated | Open | | |
| ASTRA-047 | major | Disabled-tool message points browser users to read-only Agent settings | Open | | |
| COP-M11 | major | Browser Impact failures collapse to "Check the selected folder" | Open | | |
| COP-M10 | major | Browser changed-file review needs pasted paths or a diff | Open | | |
| SOL-030 | major | VS Code Git review has no pasted-input fallback (unconfirmed installed) | Open | | |
| fable-VWB-20 | minor | Evidence form disabled with no reason; file paths typed by hand | Open | | |
| COP-N05 | minor | Single-folder file reads refuse only on submit | Open | | |
| grok-030 | minor | "Open Management Impact" label differs from the Impact command and button | Open | | |

## WP-13 · One search behavior across hosts

Remedy: [search-consistency-fix.md](search-consistency-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| OPUS-006 | major | Search types and header search differ between hosts | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| AGY-BW-06 | major | Browser defaults to Code with the selector hidden | Open | | |
| fable-VWB-15 | minor | Search type lists differ: Passages/Code vs Code/Documents/Passages | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| SOL-010 | minor | "Documents" searches document facts by name | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| fable-BWB-04 | major | Browser header search swaps in a definition card on partial or Developer results | Closed | `47db7ec66` | `packages/admin/test/workbenchShell.dom.test.mjs`, "Ctrl+K returns to Search from other project pages and focuses the one search box" |
| fable-VWB-04 | major | VS Code header search always replaces the list with "Where does … come from?" | Open | | |
| SOL-034 | minor | "Find the definition behind the code" labels any query | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| SOL-007 | major | Browser promises more results with no continuation | Closed | `47db7ec66` | `packages/admin/test/workbenchResults.dom.test.mjs`, "the page says when there is more, when results were cut short and when nothing matched" |
| SOL-027 | major | VS Code capped result list has no continuation | Open | | |
| SOL-009 | major | Code and Documents bury why no folder was searched | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| OPUS-018 | minor | "Result order and pin controls" holds an older copy of the results | Open | | |
| fable-VWB-05 | major | Pin to brief exists only in the hidden duplicate list (Open file is on the source card) | Open | | |
| fable-VWB-22 | minor | Hidden legacy search form, coverage and counts still rendered | Open | | |
| grok-025 | minor | Graphical result cards lack the pin action the plain cards have | Closed | `47db7ec66` | `packages/admin/test/workbenchResults.dom.test.mjs`, "a passage opens under its row, and one that fails says so there and can be tried again" |
| AGY-VS-06 | major | Hidden duplicate result list is the only place with Pin to brief | Open | | |
| AGY-BW-08 | major | Tree Add to context attaches line 1; messages drawn at page bottom | Closed | `47db7ec66` | `packages/admin/test/workbenchProject.dom.test.mjs`, "Browse files lists the files of an index, opens one in view, and adds the lines that the person chooses" |
| ASTRA-009 | major | Tree Open and Add select only the first line | Closed | `47db7ec66` | `packages/admin/test/workbenchProject.dom.test.mjs`, "Browse files lists the files of an index, opens one in view, and adds the lines that the person chooses" |
| OPUS-010 | major | Tree file actions add or show only the first indexed line | Closed | `47db7ec66` | `packages/admin/test/workbenchProject.dom.test.mjs`, "Browse files lists the files of an index, opens one in view, and adds the lines that the person chooses" |
| fable-VWB-21 | minor | Tree file citation is fixed at lines 1–1 | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| SOL-018 | minor | Same tree label opens a first-line preview in the browser, the original in VS Code | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| COP-M08 | major | Tree open/add result drawn after all content with no focus or busy state | Closed | `47db7ec66` | `packages/admin/test/workbenchProject.dom.test.mjs`, "Browse files lists the files of an index, opens one in view, and adds the lines that the person chooses" |
| AGY-BW-07 | major | Save workflow guide name hidden; imported saved search discards result; rows display-only | Closed | `82f503032`, `3da3356ee` | `packages/admin/test/workbenchSearch.dom.test.mjs`, "browser recipes reject out-of-scope replies and drop a pending result when the index changes" |
| ASTRA-017 | major | Save workflow guide depends on an input in another closed panel | Closed | `82f503032`, `3da3356ee` | `packages/admin/test/workbenchSearch.dom.test.mjs`, "browser recipes reject out-of-scope replies and drop a pending result when the index changes" |
| SOL-020 | major | Save workflow guide needs a name from a different disclosure | Closed | `82f503032`, `3da3356ee` | `packages/admin/test/workbenchSearch.dom.test.mjs`, "browser recipes reject out-of-scope replies and drop a pending result when the index changes" |
| ASTRA-018 | major | Saved-search results are unusable text rows | Closed | `82f503032`, `3da3356ee` | `packages/admin/test/workbenchSearch.dom.test.mjs`, "browser recipes reject out-of-scope replies and drop a pending result when the index changes" |
| ASTRA-049 | major | Workflow guide outcome rows cannot be selected or attached | Closed | `82f503032`, `3da3356ee` | `packages/admin/test/workbenchSearch.dom.test.mjs`, "browser recipes reject out-of-scope replies and drop a pending result when the index changes" |
| SOL-047 | major | Guide results have locations but no source actions | Closed | `82f503032`, `3da3356ee` | `packages/admin/test/workbenchSearch.dom.test.mjs`, "browser recipes reject out-of-scope replies and drop a pending result when the index changes" |
| fable-VWB-13 | minor | Missing indexes lists every unindexed subfolder, never the workspace folder | Open | | |
| ASTRA-002 | major | Index this folder loses the chosen folder | Closed | `47db7ec66` | `packages/admin/test/workbenchProject.dom.test.mjs`, "Find unindexed folders names each one, and indexing it keeps the question, the results, the message and the evidence" |
| fable-VWB-12 | major | `openIndexing` never supplied, so Index this folder opens a generic list | Open | | |
| OPUS-023 | minor | Local scoring settings button refuses without a search scope | Open | | |
| SOL-017 | major | Header search stays live on an unindexed project | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| grok-012 | major | Unindexed project notice gives no way forward; search not gated | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| ASTRA-046 | cosmetic | Keyboard hint always says Ctrl+K | Open | | |

## WP-14 · Search status and collapsed details

Remedy: [search-notices-collapse-fix.md](search-notices-collapse-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| grok-known-04 | major | Every notice is a full paragraph; "passages scored" twice; results two screens down | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| OPUS-049 | major | `searchLimitNote`, `scoringWithheld` and Missing indexes also sit above the results | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| AGY-VS-06 | major | Confirms the duplicate scoring notice (its duplicate result list is in [search-consistency-fix.md](search-consistency-fix.md)) | Open | | |

## WP-15 · Context, pins and source comparisons

Remedy: [context-briefs-conflicts-fix.md](context-briefs-conflicts-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| AGY-VS-10 | major | VS Code Conflicts "+ Add to context" only switches tabs | Open | | |
| COP-M09 | major | Conflicts add: browser re-adds, VS Code switches tabs | Open | | |
| fable-VWB-09 | major | Conflicts and review-source add buttons add nothing | Open | | |
| SOL-031 | major | Review add is a tab switch or a silent refusal | Open | | |
| OPUS-020 | minor | Claim source add should read "Show in context" | Open | | |
| ASTRA-026 | minor | Add acts on an item already in context | Open | | |
| ASTRA-037 | minor | Review source cards ask to attach material already attached | Open | | |
| AGY-VS-11 | major | Pinned brief items resolve only against the latest search | Open | | |
| ASTRA-025 | major | Opening pinned evidence depends on the latest results | Open | | |
| fable-VWB-06 | major | Pinned items fail after a new search and open the file, not the excerpt | Open | | |
| SOL-029 | major | Concurrent adds can overwrite the latest intent | Open | | |
| ASTRA-027 | major | Removing an item does not free the 128-item limit | Open | `7d791281a` | Terminal part landed; the rest stays with its other screens |
| SOL-019 | major | Removed excerpts permanently exhaust the draft | Open | `7d791281a` | Terminal part landed; the rest stays with its other screens |
| SOL-028 | minor | VS Code labels screen evidence as "added from search" | Open | | |
| fable-VWB-27 | minor | Claim statements are never sent or saved | Open | | |
| AGY-BW-12 | minor | Edit excerpt has no Cancel | Open | | |
| ASTRA-035 | major | Scope change discards the draft without notice | Open | | |
| SOL-041 | major | Terminal reports a successful add as a readiness failure | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| SOL-042 | minor | Terminal text trim refuses repeated text; numeric form undocumented | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |

## WP-16 · Browser Workbench routes and retained state

Remedy: [browser-workbench-navigation-fix.md](browser-workbench-navigation-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| OPUS-009 | major | Seven rail entries reload the page and lose context | Closed | `47db7ec66` | `packages/admin/test/workbenchShell.dom.test.mjs`, "the Workbench shell keeps the seven destinations, state and Back without reloading" |
| fable-BWB-06 | major | Rail entries that load a new page drop context, draft and results | Closed | `47db7ec66` | `packages/admin/test/workbenchShell.dom.test.mjs`, "the Workbench shell keeps the seven destinations, state and Back without reloading" |
| ASTRA-021 | major | Back and copied rail links lose the selected activity | Closed | `47db7ec66` | `packages/admin/test/workbenchShell.dom.test.mjs`, "the Workbench shell keeps the seven destinations, state and Back without reloading" |
| SOL-035 | major | Distinct rail links share addresses and lose intent in another tab | Closed | `47db7ec66` | `packages/admin/test/workbenchShell.dom.test.mjs`, "the Workbench shell keeps the seven destinations, state and Back without reloading" |
| COP-M03 | major | Browser rail omits shared destinations (on manage and loading pages) | Closed | `47db7ec66` | `packages/admin/test/workbenchShell.dom.test.mjs`, "the Workbench shell keeps the seven destinations, state and Back without reloading" |
| grok-006 | major | `projectPageDestinations` is a subset of `WORKBENCH_NAVIGATION` | Closed | `47db7ec66` | `packages/admin/test/workbenchShell.dom.test.mjs`, "the Workbench shell keeps the seven destinations, state and Back without reloading" |
| fable-VWB-10 | major | Nineteen rail entries: duplicates, misnamed targets, entries that leave the Workbench | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| grok-020 | major | Destination lists are written by hand in several places | Open | `55b767a9a`, `963843aa7` | Browser and VS Code Management landed; the terminal follows |
| grok-036 | cosmetic | VS Code loading shell shows only three destinations | Closed | `963843aa7` | `packages/vscode/src/test/appearance.dom.test.mjs`, "Workbench offers a retry when the host does not answer its initial read" |
| AGY-BW-09 | major | Search options Context is a separate local list | Closed | `47db7ec66` | `packages/admin/test/workbenchShell.dom.test.mjs`, "the Workbench shell keeps the seven destinations, state and Back without reloading" |
| fable-BWB-07 | minor | Second "Workbench activities" row duplicates the rail | Closed | `47db7ec66` | `packages/admin/test/workbenchShell.dom.test.mjs`, "the Workbench shell keeps the seven destinations, state and Back without reloading" |
| OPUS-015 | minor | Hidden second activity row with its own Context | Closed | `47db7ec66` | `packages/admin/test/workbenchShell.dom.test.mjs`, "the Workbench shell keeps the seven destinations, state and Back without reloading" |
| ASTRA-007 | major | Record bookmarks resolve only from this browser's history | Closed | `82f503032`, `3da3356ee` | `packages/admin/test/workbenchSearch.dom.test.mjs`, "records open from clean storage, keep newer details, and Activity keeps the opened run beside its sessions" |
| AGY-BW-11 | minor | Record bookmark depends on `localStorage` | Closed | `82f503032`, `3da3356ee` | `packages/admin/test/workbenchSearch.dom.test.mjs`, "records open from clean storage, keep newer details, and Activity keeps the opened run beside its sessions" |
| SOL-015 | major | Compose ID does not reopen a saved conversation | Closed | `47db7ec66` | `packages/admin/test/workbenchProject.dom.test.mjs`, "an address of an earlier conversation says that it was not saved here, and starts a new one" |
| ASTRA-008 | major | Saved sessions are names with no open action | Closed | `82f503032`, `3da3356ee` | `packages/admin/test/workbenchDelayed.dom.test.mjs`, `packages/admin/test/browserProjectShell.dom.test.mjs`, "Activity discards an old session read after a newer selection and retains its roster on failed activity" and "the second view of Activity reads agent facts from the chosen index, and Run activity lists a session" |
| ASTRA-010 | major | Tree Jobs and logs loses the index and the jobs view | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| SOL-008 | minor | Tree log action discards the selected root | Open | `47db7ec66` | Browser done; VS Code follows in SCR-03 |
| OPUS-048 | minor | Open Local scoring settings leaves the Workbench | Closed | `47db7ec66` | `packages/admin/test/workbenchResults.dom.test.mjs`, "passages appear while outlines are pending, scored order toggles, busy index does not auto-retry, and a superseded search is dropped" |
| fable-BWB-10 | minor | Read scope and workspace folder chooser unclear; choosing clears results | Closed | `47db7ec66` | `packages/admin/test/workbenchProject.dom.test.mjs`, "Find unindexed folders names each one, and indexing it keeps the question, the results, the message and the evidence" |
| OPUS-014 | minor | "Choose workspace folder" purpose unclear | Closed | `47db7ec66` | `packages/admin/test/workbenchProject.dom.test.mjs`, "Find unindexed folders names each one, and indexing it keeps the question, the results, the message and the evidence" |
| ASTRA-019 | major | "Copy complete export" exports only the shown page | Closed | `82f503032`, `3da3356ee` | `packages/admin/test/workbenchSearch.dom.test.mjs`, `packages/admin/test/workbenchDelayed.dom.test.mjs`, "records open from clean storage, keep newer details, and Activity keeps the opened run beside its sessions" and "a late Records list stays off Activity, and a failed continuation preserves shown rows and Details" |
| SOL-016 | minor | Impact toggle drops Evidence desk state | Open | | |

## WP-17 · Browser Management pages

Remedy: [browser-management-pages-fix.md](browser-management-pages-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| AGY-BM-01 | blocker | Local scoring checkboxes disabled; browser has no change handler | Closed | `f88540043` | `packages/admin/test/slowReplies.dom.test.mjs`, `packages/admin/test/workbenchSearch.dom.test.mjs`, "Local scoring: a slow catalog read leaves the scoring check usable" and "Record settings: a slow read reports progress and leaves the rail usable" and "Admin Records and Local scoring admit only service reads, and no link on Local scoring leads back to it" |
| AGY-BM-02 | blocker | Verification plan can be prepared but never run | Closed | `3d6e4570b` | `packages/admin/test/slowReplies.dom.test.mjs`, "Verification: waits for the plan items and runs only after the exact prefix" and the five other Verification cases |
| grok-043 | major | Scoring can be changed in VS Code and console, not the browser | Closed | `f88540043` | `packages/admin/test/slowReplies.dom.test.mjs`, `packages/admin/test/workbenchSearch.dom.test.mjs`, "Local scoring: a slow catalog read leaves the scoring check usable" and "Record settings: a slow read reports progress and leaves the rail usable" and "Admin Records and Local scoring admit only service reads, and no link on Local scoring leads back to it" |
| COP-M04 | major | Action-shaped links reach disabled controls and "use VS Code" text | Closed | `3d6e4570b`, `f88540043` | `packages/admin/test/slowReplies.dom.test.mjs`, `packages/admin/test/workbenchSearch.dom.test.mjs`, "Local scoring: a slow catalog read leaves the scoring check usable" and "Record settings: a slow read reports progress and leaves the rail usable" and "Admin Records and Local scoring admit only service reads, and no link on Local scoring leads back to it" |
| AGY-BM-09 | major | Read-only settings hide guidance in collapsed sections; usage Help link has no guide | Closed | `f88540043` | `packages/admin/test/slowReplies.dom.test.mjs`, `packages/admin/test/workbenchSearch.dom.test.mjs`, "Local scoring: a slow catalog read leaves the scoring check usable" and "Record settings: a slow read reports progress and leaves the rail usable" and "Admin Records and Local scoring admit only service reads, and no link on Local scoring leads back to it" |
| AGY-BM-06 | major | "Review restart" only stops the service and breaks the tab | Closed | `f88540043` | `packages/admin/test/serviceManagement.dom.test.mjs`, `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Service and recovery keeps the original Stop with its full navigation" and "browser Stop shows its pending button and reads canonical health after a typed refusal" |
| COP-M15 | major | Stop/restart recovery needs terminal commands with no copy control | Closed | `f88540043` | `packages/admin/test/serviceManagement.dom.test.mjs`, `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Service and recovery keeps the original Stop with its full navigation" and "browser Stop shows its pending button and reads canonical health after a typed refusal" |
| AGY-BM-05 | major | Check folder logs disabled; points to an unrelated picker | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, "service logs resolves the selected index to a project under the same catalog revision" and "project logs keeps the index and job in a reloaded bookmark with delayed lookup and read" |
| ASTRA-029 | major | Following a job into a project loses the folder and job | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, "service logs resolves the selected index to a project under the same catalog revision" and "project logs keeps the index and job in a reloaded bookmark with delayed lookup and read" |
| SOL-001 | major | View index logs detours through the generic picker | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, "service logs resolves the selected index to a project under the same catalog revision" and "project logs keeps the index and job in a reloaded bookmark with delayed lookup and read" |
| ASTRA-011 | major | Load more indexes replaces the first page | Closed | `55b767a9a`, `47db7ec66`, `f88540043` | `packages/admin/test/overview.dom.test.mjs`, "Load more keeps the selected folder while page two is held, then appends it" |
| OPUS-037 | major | Overview has no next-step guidance or Workbench link | Closed | `86c697599`, `f88540043` | `crates/airkctl/src/admin.rs`, `packages/admin/test/overview.dom.test.mjs`, "admin_bookmarks_name_the_service_or_explicit_project" and "empty index list follows a successful observation" |
| fable-BMG-06 | major | Overview does not show what a new user must do next | Closed | `f88540043` | `crates/airkctl/src/admin.rs`, `packages/admin/test/overview.dom.test.mjs`, "admin_bookmarks_name_the_service_or_explicit_project" and "empty index list follows a successful observation" |
| grok-031 | major | Overview should be the first-run hub; progress mislabels vector builds | Closed | `86c697599`, `f88540043` | `crates/airkctl/src/admin.rs`, `packages/admin/test/overview.dom.test.mjs`, "admin_bookmarks_name_the_service_or_explicit_project" and "empty index list follows a successful observation" |
| AGY-BM-10 | major | Add source folder has no Browse; exclusions need Check source policy first | Closed | `55b767a9a`, `47db7ec66` | `packages/admin/test/projects.dom.test.mjs`, "a source folder is chosen with Browse, and what is excluded is listed without another step" |
| COP-M07 | major | Later source operations use free-text paths | Closed | `55b767a9a`, `47db7ec66` | `packages/admin/test/projects.dom.test.mjs`, "a source folder is chosen with Browse, and what is excluded is listed without another step" |
| COP-M06 | major | Source pagination says "add it with airk" with no command | Closed | `55b767a9a`, `47db7ec66` | `packages/admin/test/projects.dom.test.mjs`, "an index whose folders take two pages is added to a project with all of them" and "Make this folder searchable reads every page of folders" |
| ASTRA-016 | major | "Open Workspace switching" opens Overview | Closed | `f88540043` | `packages/admin/test/overview.dom.test.mjs`, "the Usage guide loads directly and stays selected through refresh" |
| SOL-021 | major | Same: workspace Help destination resolves to Overview | Closed | `f88540043` | `packages/admin/test/overview.dom.test.mjs`, "the Usage guide loads directly and stays selected through refresh" |
| AGY-BM-12 | major | Feedback project handoff drops the report intent | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, `packages/admin/test/workbenchSearch.dom.test.mjs`, "the report bookmark names its project and ignores a failed form read after leaving Help" and "Admin Help opens a project feedback form and only Submit queues the reviewed native bytes" |
| ASTRA-051 | major | Choosing a feedback project loses the report form | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, `packages/admin/test/workbenchSearch.dom.test.mjs`, "the report bookmark names its project and ignores a failed form read after leaving Help" and "Admin Help opens a project feedback form and only Submit queues the reviewed native bytes" |
| grok-009 | major | Continue with this project goes to project Help, not feedback | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, `packages/admin/test/workbenchSearch.dom.test.mjs`, "the report bookmark names its project and ignores a failed form read after leaving Help" and "Admin Help opens a project feedback form and only Submit queues the reviewed native bytes" |
| fable-BMG-04 | major | Session gate has no button and no way to start the service | Closed | `4fc4b8ff1`, `f88540043` | `packages/admin/test/sessionGate.dom.test.mjs`, "the Management shell keeps the four session-end notices and their recovery links" |
| COP-M13 | major | Browser has no sign-out | Closed | `f88540043` | `crates/airk-https/src/admin_plane/access/tests.rs`, `packages/admin/test/projects.dom.test.mjs`, "browser_logout_expires_only_the_admitted_cookie" and "browser sign-out stays open after lost or refused replies and ends only after confirmation" |
| AGY-BM-11 | major | Impact results display-only; disabled-tool text points to read-only settings | Open | `f88540043` | Impact row actions follow in SCR-04 (ledger "SCR-08 rulings") |
| COP-M11 | major | Impact failures all say "Check the selected folder" | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, "the second view of Activity reads agent facts from the chosen index, and Run activity lists a session" |
| ASTRA-030 | minor | Read-only scoring sends browser users to VS Code; terminal has /scoring | Closed | `f88540043` | `packages/admin/test/slowReplies.dom.test.mjs`, `packages/admin/test/workbenchSearch.dom.test.mjs`, "Local scoring: a slow catalog read leaves the scoring check usable" and "Record settings: a slow read reports progress and leaves the rail usable" and "Admin Records and Local scoring admit only service reads, and no link on Local scoring leads back to it" |
| SOL-037 | minor | Scoring checkboxes look like settings but are status only | Closed | `f88540043` | `packages/admin/test/slowReplies.dom.test.mjs`, `packages/admin/test/workbenchSearch.dom.test.mjs`, "Local scoring: a slow catalog read leaves the scoring check usable" and "Record settings: a slow read reports progress and leaves the rail usable" and "Admin Records and Local scoring admit only service reads, and no link on Local scoring leads back to it" |
| fable-VMG-05 | minor | Scoring checkboxes always disabled in both hosts | Closed | `f88540043` | `packages/admin/test/slowReplies.dom.test.mjs`, `packages/admin/test/workbenchSearch.dom.test.mjs`, "Local scoring: a slow catalog read leaves the scoring check usable" and "Record settings: a slow read reports progress and leaves the rail usable" and "Admin Records and Local scoring admit only service reads, and no link on Local scoring leads back to it" |
| SOL-005 | minor | Browser restart stops the service and asks for terminal steps | Closed | `f88540043` | `packages/admin/test/serviceManagement.dom.test.mjs`, `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "browser Service and recovery keeps the original Stop with its full navigation" and "browser Stop shows its pending button and reads canonical health after a typed refusal" |
| SOL-002 | minor | Older log entries have no recovery action | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, "project logs keeps the index and job in a reloaded bookmark with delayed lookup and read" |
| grok-040 | minor | Jobs and logs tab/route mapping; vector counts wrong from Jobs | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, "service logs resolves the selected index to a project under the same catalog revision" and "project logs keeps the index and job in a reloaded bookmark with delayed lookup and read" |
| AGY-BM-13 | minor | Pause/Resume and Watch/Stop watching all shown at once | Closed | `55b767a9a`, `47db7ec66` | `packages/admin/test/indexStatus.dom.test.mjs`, "index settings show each reported state and read it again after a change" |
| OPUS-035 | minor | Review setup disabled with a hint for one case only | Closed | `55b767a9a`, `47db7ec66` | `packages/admin/test/projects.dom.test.mjs`, "Review setup names each thing that is still missing" |
| AGY-BM-15 | minor | ?index and ?set lost from the browser URL | Closed | `55b767a9a`, `47db7ec66` | `packages/admin/test/projects.dom.test.mjs`, "a link names one project or one index, opens it and leaves the address" |
| grok-028 | minor | Empty catalog is the real create path the picker should lead to | Closed | `f88540043` | `crates/airkctl/src/admin.rs`, `packages/admin/test/overview.dom.test.mjs`, "admin_bookmarks_name_the_service_or_explicit_project" and "empty index list follows a successful observation" |
| AGY-BM-16 | minor | Help maps workspace to Overview and management to Indexes | Closed | `f88540043` | `packages/admin/test/overview.dom.test.mjs`, "the Usage guide loads directly and stays selected through refresh" |
| COP-N07 | minor | Help trust/report actions reveal instructions instead of opening a page | Closed | `f88540043` | `packages/admin/test/overview.dom.test.mjs`, "the Usage guide loads directly and stays selected through refresh" |
| ASTRA-031 | minor | "Getting started" marked current on unrelated guides | Closed | `f88540043` | `packages/admin/test/overview.dom.test.mjs`, "the Usage guide loads directly and stays selected through refresh" |
| SOL-003 | minor | Direct-load guide links lose the guide | Closed | `f88540043` | `packages/admin/test/overview.dom.test.mjs`, "the Usage guide loads directly and stays selected through refresh" |
| AGY-BM-14 | minor | Gate text for non-browser hosts (unreachable branch) and no sign-out | Closed | `f88540043` | `crates/airk-https/src/admin_plane/access/tests.rs`, `packages/admin/test/projects.dom.test.mjs`, "browser_logout_expires_only_the_admitted_cookie" and "browser sign-out stays open after lost or refused replies and ends only after confirmation" |
| grok-018 | minor | Gate and 401 page do not mention the Start-menu shortcut | Closed | `4fc4b8ff1`, `f88540043` | `packages/admin/test/sessionGate.dom.test.mjs`, "the Management shell keeps the four session-end notices and their recovery links" |
| fable-BMG-05 | minor | "Workspace switching" holds only saved folder defaults | Closed | `55b767a9a`, `47db7ec66` | `packages/admin/test/browserProjectShell.dom.test.mjs`, "Folder defaults keeps its saved link and opens in Settings" |
| ASTRA-028 | minor | Invalid folder paths silently disable Review folder default | Closed | `55b767a9a`, `47db7ec66` | `packages/admin/test/workspaceDefaults.dom.test.mjs`, "Browser Admin reopens stored defaults in order and submits only whole-index and set selections" |
| fable-BMG-11 | minor | Project pages show only the coverage card and an installation-wide link | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, `packages/admin/test/workbenchShell.dom.test.mjs`, "project Overview keeps navigation while reading the last observed indexing completion" and "the project Management page lists every installation Management page in a new tab" |
| OPUS-041 | minor | Coverage card on every project page; rail entries share pages | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, `packages/admin/test/workbenchShell.dom.test.mjs`, "project Overview keeps navigation while reading the last observed indexing completion" and "the project Management page lists every installation Management page in a new tab" |
| SOL-006 | minor | Moved-folder notice lost without a stored baseline | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, `packages/admin/test/workbenchShell.dom.test.mjs`, "project Overview keeps navigation while reading the last observed indexing completion" and "the project Management page lists every installation Management page in a new tab" |
| grok-045 | minor | Records and Scoring pages append a second untitled project picker | Closed | `f88540043` | `packages/admin/test/browserProjectShell.dom.test.mjs`, `packages/admin/test/workbenchShell.dom.test.mjs`, "project Overview keeps navigation while reading the last observed indexing completion" and "the project Management page lists every installation Management page in a new tab" |
| fable-BMG-09 | minor | Non-browser Admin shell code runs only in tests | Closed | `f88540043`, `04aac0ba3` | `packages/admin/test/serviceSetup.dom.test.mjs`, "browser Management shows distinct accessible rail icons and reads Service resources without starting a model"; the code is deleted and `App` requires `browserView` |
| OPUS-036 | cosmetic | Browser setup-guide link opens Help home | Closed | `f88540043` | `packages/admin/test/projects.dom.test.mjs`, "the empty index list opens the installed setup guide at a reloadable Management bookmark" |
| fable-BMG-12 | cosmetic | Help destination links open the wrong pages | Closed | `f88540043` | `packages/admin/test/overview.dom.test.mjs`, "the Usage guide loads directly and stays selected through refresh" |
| OPUS-042 | cosmetic | Dead non-browser App branches and SearchScreen | Closed | `f88540043`, `04aac0ba3` | `packages/admin/test/serviceSetup.dom.test.mjs`, "browser Management shows distinct accessible rail icons and reads Service resources without starting a model"; the code is deleted and `App` requires `browserView` |
| grok-034 | cosmetic | Storage purge is not linked from disk-related problems | Closed | `f88540043` | `packages/admin/test/browserManagementRecovery.dom.test.mjs`, "a delayed native disk or quota failure in Jobs and logs leads to Storage cleanup" |

## WP-18 · Vector-build progress presentation

Remedy: [index-build-display-fix.md](index-build-display-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| grok-known-01 | major | Progress shows 0 of 0 captured files and "Preparing changes" during a vector build | Closed | `7d791281a`, `f88540043` | `packages/admin/test/overview.dom.test.mjs`, `packages/vscode/src/test/appearance.dom.test.mjs`, "a held vector progress read gives way to counts and keeps semantic units in Details" and "Focused index keeps navigation while checking and shows live vector progress, pause and refusal" |
| OPUS-038 | major | The same progress panel on Overview shows the same 0 of 0 display | Closed | `f88540043` | `packages/admin/test/overview.dom.test.mjs`, `packages/vscode/src/test/appearance.dom.test.mjs`, "a held vector progress read gives way to counts and keeps semantic units in Details" and "Focused index keeps navigation while checking and shows live vector progress, pause and refusal" |
| AGY-BM-17 | minor | Browser progress and the VS Code explorer show raw counters with no denominator during a vector build | Closed | `f88540043` | `packages/admin/test/overview.dom.test.mjs`, `packages/vscode/src/test/appearance.dom.test.mjs`, "a held vector progress read gives way to counts and keeps semantic units in Details" and "Focused index keeps navigation while checking and shows live vector progress, pause and refusal" |

## WP-19 · Terminal input and recovery

Remedy: [terminal-workbench-fix.md](terminal-workbench-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| AGY-CLI-01 | blocker | Enter previews typed slash commands; only F2 runs them | Open | `7d791281a` | Terminal fix landed; paste by hand in Windows Terminal and conhost remains |
| AGY-CLI-02 | blocker | Ctrl+C stops instead of exiting; meaning flips when disconnected | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| AGY-CLI-03 | blocker | --web swallows every error and prints nothing on success | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| ASTRA-041 | major | Unrelated --web failures all suggest choosing a project | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| SOL-043 | major | Browser or helper failure reported as one sentence | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| grok-024 | major | --web should open the only project or the picker | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| AGY-CLI-06 | major | Header tab strip is decorative | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| AGY-CLI-07 | major | No paste event or cursor editing on Windows; one-line input display | Open | `7d791281a` | Terminal fix landed; paste by hand in Windows Terminal and conhost remains |
| OPUS-044 | minor | Input model: F2 runs, Enter previews, F10 exits | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| grok-033 | minor | Command help is easy to miss; no getting-started text | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| fable-TRM-03 | minor | --web refusal does not list projects or IDs | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| AGY-CLI-08 | minor | airk open prints nothing and lands on index-library; PAGES lacks agent-settings | Open | | |
| ASTRA-042 | minor | Desktop launch failure has no fallback | Open | `7d791281a` | Terminal part landed; the rest stays with its other screens |
| ASTRA-014 | minor | Invalid picker entries disappear without feedback | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| SOL-039 | minor | Invalid project input clears without guidance | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| ASTRA-043 | minor | Only the draft tail is shown; overflow silently dropped | Open | `7d791281a` | Terminal fix landed; paste by hand in Windows Terminal and conhost remains |
| ASTRA-044 | minor | Palette hides most draft options | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| fable-TRM-02 | minor | Console and graphical feature sets differ with no parity table | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| AGY-CLI-09 | minor | Public send subcommand always refuses | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |
| grok-015 | minor | send refusal does not say how to get a live owner | Open | `7d791281a` | Terminal fix landed; closing check on the candidate remains |

## WP-20 · VS Code Management

Remedy: [vscode-management-fix.md](vscode-management-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| fable-VMG-02 | minor | VS Code Management has no Overview | Closed | `963843aa7` | `packages/vscode/src/test/appearance.dom.test.mjs`, "Management Overview waits for health and keeps the separate Help action usable" |
| COP-N01 | minor | Open Management lands on Indexes, unlike the browser | Closed | `963843aa7` | `packages/vscode/src/test/management.test.ts`, "package contributes the Workbench launcher and commands for the Management and Help editor panels" |
| grok-007 | minor | airk.management2.open maps to indexes | Closed | `963843aa7` | `packages/vscode/src/test/management.test.ts`, "package contributes the Workbench launcher and commands for the Management and Help editor panels" |
| OPUS-028 | minor | Browser and VS Code Management sidebars differ | Closed | `963843aa7` | `packages/vscode/src/test/management.test.ts`, "management destinations expose their reviewed operation groups"; `packages/vscode/scripts/management-dom.test.mjs`, "Management mounts shared pages using scoped fixture responses and named controls" |
| fable-VMG-03 | minor | Agent connection buttons disabled without a reason | Closed | `963843aa7` | `packages/vscode/scripts/management-dom.test.mjs`, "Management mounts shared pages using scoped fixture responses and named controls" |
| fable-VMG-04 | minor | Eight-button "Copy or save observations" block; Copy selected silent | Closed | `963843aa7` | `packages/vscode/src/test/appearance.dom.test.mjs`, "Management export menu preserves all eight exact complete and selected actions" |
| grok-037 | minor | Help opens a separate editor, not a Management screen | Closed | `963843aa7` | `packages/vscode/src/test/appearance.dom.test.mjs`, "Management Overview waits for health and keeps the separate Help action usable" |
| grok-021 | minor | Rail always appends Back to Workbench and Help outside the screen catalog | Closed | `963843aa7` | `packages/vscode/src/test/management.test.ts`, "management destinations expose their reviewed operation groups" |
| grok-030 | minor | Workbench "Open Management Impact" is a command, not a screen | Open | | |
| grok-046 | minor | Tree Check index status shows no job or vector progress | Closed | `963843aa7` | `packages/vscode/src/test/appearance.dom.test.mjs`, "Focused index keeps navigation while checking and shows live vector progress, pause and refusal" |
| grok-027 | cosmetic | Agent policy settings hidden in a collapsed section | Closed | `963843aa7` | `packages/vscode/scripts/management-dom.test.mjs`, "Management mounts shared pages using scoped fixture responses and named controls" |
| grok-036 | cosmetic | Loading shell shows only three destinations | Closed | `963843aa7` | `packages/vscode/src/test/appearance.dom.test.mjs`, "Workbench offers a retry when the host does not answer its initial read" |

## WP-21 · Navigation, terminology and Help catalog

Remedy: [shared-catalogs-and-wording-fix.md](shared-catalogs-and-wording-fix.md).

| Finding | Severity | Problem | Status | Commit | Proof |
| --- | --- | --- | --- | --- | --- |
| grok-020 | major | Seven hand-written destination lists with drifting labels | Open | `55b767a9a`, `963843aa7` | Browser and VS Code Management landed; the terminal follows |
| AGY-UI-05 | minor | Help links built as legacy hash links | Open | | |
