# Make every browser Management page finish its job

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

Browser Management is the page set under `/admin/spaces/service/manage/…`, opened by `airk open` and the Start-menu **AIRK Admin** shortcut. The Workbench link that is missing from its sidebar is covered in [management-workbench-navigation-fix.md](management-workbench-navigation-fix.md), and the vector-build progress display in [index-build-display-fix.md](index-build-display-fix.md). This note covers the other pages, one by one.

## What the user sees

| Page | What happens |
| --- | --- |
| **Local scoring status** | Two checkboxes, "Sort passage search results" and "Select screen context", are greyed out. "How to change this setting" says to open VS Code. A browser-only user cannot change scoring. **Record settings** and **Agent settings** behave the same way. |
| **Service and recovery** | **Review verification plan** prepares a plan and lists its checks, but nothing on the page runs it. **Review restart** only stops the service; the browser tab then loses its connection and the user must run two commands in a terminal. |
| **Jobs and logs** | From a job or the **Requests** tab, **View index logs** opens **Logs** with the folder selected, but **Check folder logs** is disabled. The page offers "Open a project space", which opens the generic picker and loses both the folder and the job. |
| **Overview** | **Load more indexes** replaces the first page of indexes instead of adding to it. The page shows service state and an index table, and says nothing about what to do next. |
| **Indexes and sources** | Later source changes need a typed path (no **Browse**). **Pause** and **Resume**, **Watch** and **Stop watching** are always all offered. **Review setup** is disabled with no reason. A selected index is lost on reload. (A new folder looking unsearchable after **Add folder** is covered in [project-spaces-and-terminology-fix.md](project-spaces-and-terminology-fix.md).) |
| **Help** | "Open Workspace switching" opens Overview. Choosing a project for **Report a problem** lands on that project's Help home without the report form. "Getting started" is always marked current. |
| **Session gate** | "Run `airk open` in a terminal to open a new session." No button, no copy control, no mention of the Start-menu shortcut. The browser has no sign-out. |
| **Impact (Evidence desk / Run activity)** | Result tables are display-only, and every read failure says "Check the selected folder and try again." |
| **Workspace switching** | The page is titled "Workspace switching" but holds only "Saved folder defaults". |
| **Project pages** (`/admin/spaces/prj_…/manage/…`) | Most views show only the project coverage card and "Open the installation-wide … page". |

## Causes

### 1. Local scoring status, Record settings and Agent settings are read-only in the browser

- `app.tsx:469` mounts `<BrowserScoringStatus allowDownload={false} />`. `BrowserScoringStatus` (`localScoring.tsx:131-154`) renders `LocalScoring` without a `change` handler, so there is no **Review setting** button. The checkboxes are rendered with `disabled` unconditionally (`localScoring.tsx:92`), in VS Code as well; they are status displays that look like switches.
- The only guidance is a collapsed `<details>` "How to change this setting" that names VS Code (`localScoring.tsx:116-119`). The CLI already changes these settings: `airk scoring on|off [--screen-context]` and `airk scoring status` (`ScoringCommand`, `workbench.rs:538-552`), and `/scoring` in the console (`live.rs:121`). The page names neither.
- **Record settings** (`recordSettings.tsx:146-147`) and **Agent settings** (`settings.tsx:355-362`, mounted with `readOnly={browser}` at `app.tsx:456`) use the same pattern. **Usage** says "Manage recording from a local terminal in the index's source folder." with no command, and its Help link has no guide (`usage.tsx:232-233`).
- The Workbench's "Open Local scoring settings" link (`WorkbenchSearchScreen.tsx`) leads to this read-only page.

The agent-specific read-only pages (connect card, Agent settings, Agent profiles) are covered in [agent-discovery-fix.md](agent-discovery-fix.md); this note applies the same read-only banner rule to Local scoring, Record settings and Usage. AGY-BM-09 says "Agent policy settings" does not exist in VS Code. It does: it is the collapsed section `AgentPolicy` on the VS Code **Agents** screen (`editorWebview/management.tsx:224-229`). The instruction is accurate but hard to follow.

### 2. Service and recovery

- **Verification plan.** `VerificationPlan` (`verificationPlan.tsx:12-60`) calls `recovery.plan_create`, then `VerificationReads` (`service.tsx:156-212`) reads `recovery.plan` and `recovery.plan_items` and shows "The verification plan is available. Check the planned items before taking action." There is no action to take. The admin plane serves `recovery.plan_execute` with a typed confirmation (the first 12 hex characters of the plan ID; `admin_plane/confirm.rs:71`, `admin_plane/CONTRACT.md:455-469`), but nothing in `packages/` calls it, and no `airk` subcommand does either. The page is a dead end rather than a failure.
- **Restart.** The button says **Review restart** (`service.tsx:433-436`); the confirmation is titled "Stop AIRK Service for restart" and sends `service.restart`, which stops the service. Afterwards the session gate says "The service accepted stop for restart" and "After it exits, run `airk service start` in a terminal, then reopen AIRK Management." (`app.tsx:147`, `service.tsx:462-464`). The page that served the browser is gone, so nothing on it can start the service again, and the commands have no copy control.

### 3. Jobs and logs

- In `Logs` (`logs.tsx:72-113`), `browserOwner` is true for a browser service session, and `canRead` is false whenever a folder is selected, so **Check folder logs** is disabled. `logs.project_recent` is project-scoped and the service session cannot read it. The page shows "Open a project space to check logs for <folder>", whose link goes to `PICKER`, which opens the generic picker with no folder or job. The project logs page (`BrowserProjectPage.tsx:228`) then starts with "Choose a folder" and no job filter.
- `limit: 32` is fixed (`logs.tsx:107`). "Older entries are outside this view." and "No loaded entries match this job" have no way to load more (`logs.tsx:121`, `133`), unlike **Events**, which has an older-events control.
- Copying a usage report gives feedback only on failure (`usage.tsx:719-742`).

### 4. Overview

- `Overview` (`overview.tsx:78-83`) keeps only `lastPage`; each **Load more indexes** read replaces it, so earlier rows disappear and the **Indexing activity** selector falls back to the first index of the new page (`overview.tsx:96`).
- The page shows **Local service**, **Indexes** and **Indexing activity**. It has no next step for a new user, no project-space state, no agent state and no Workbench link. Its **Indexing activity** uses the same `ProgressPanel` as the index detail, so the vector-build display defect appears here too ([index-build-display-fix.md](index-build-display-fix.md)).
- `airk open` and the Start-menu shortcut land on **Indexes and sources**, not Overview: `bookmark()` defaults to `index-library` (`crates/airkctl/src/admin.rs:44-46`). Only VS Code's **Open AIRK Admin** opens Overview (`serviceExtension.ts:560`).

### 5. Indexes and sources

- **A new folder only looks unsearchable.** Index setup creates an index set for the new index in the same transaction (`complete_index_setup_with_index_set`, `crates/airk-catalog-control/src/catalog_index_setup_control.rs:194-201`; `crates/airk-store/src/service/registry/catalog/setup.rs:630-647`), so no extra step is needed. It looks otherwise because the project picker on this page does not refresh after setup, the add-folder result ("<name> was added. Follow indexing in Jobs and logs.", `indexLibrary.tsx:936-937`) says nothing about searching, and every index shows a **Make readable** section. Those three problems, and the names "index set" and "project space", are covered in [project-spaces-and-terminology-fix.md](project-spaces-and-terminology-fix.md). This note does not repeat them.
- **Source changes have no Browse.** `SourceChange` renders **Folder path** as a free-text field for "Add a source folder" (`indexLibrary.tsx:1910`, `1939-1944`), although initial setup uses `FolderPicker`. "Remove an exclusion" stays empty until the user finds **Check source policy** ("Check source policy for exclusions", `indexLibrary.tsx:1950`).
- **Source pagination.** When an index has more source roots than one page, the page says "The index has more sources than one page; add it with airk." (`indexLibrary.tsx:1342`) and "…add it to an index set with airk." (`1595`), with no command and no **Load more**.
- **Pause and Resume.** `CatalogProjectSettings` renders all five actions (Pause indexing, Resume indexing, Watch for source changes, Stop watching for source changes, Update the index) as buttons regardless of the current state (`CatalogProjectSettings.tsx:294`, `341-343`).
- **Review setup** is disabled unless revision, name, folder, collection name and extra folders are all valid (`indexLibrary.tsx:1063-1068`). The only hint covers the revision ("Check the index library before reviewing setup.", `1170`).
- **Open the setup guide** in the browser links to the Help home without a guide (`indexLibrary.tsx:424`); the VS Code branch passes `?guide=workbench-manage-indexes`.
- **Deep links.** `navigateCatalogItem` (`app.tsx:311-316`) puts `?index=` or `?set=` only in the hash-route fallback; in the browser, `destination()` returns the bare path, so reload, Back or a copied URL loses the selected index.
- The empty catalog ("Add your first folder" with **Add a folder**, `indexLibrary.tsx:2494`, `416-421`) is the real create path. It is correct; the empty picker should lead to it.

### 6. Help

- `browserHelpDestinations` (`browserServiceHelp.tsx:19-27`) maps `workspace` to `overview` and `management` to `index-library`. The guide button "Open Workspace switching" therefore opens Overview, and "Open Management" opens Indexes and sources. Workspace switching in the browser is `agents` plus `WORKSPACE_SWITCHING_ANCHOR` (`browserRoutes.ts:18`).
- `trust` is only an instruction ("In the VS Code Command Palette, run Workspaces: Manage Workspace Trust."). In the browser this is correct: trust is a VS Code concept. The button should still say what it is.
- "Getting started" has `aria-current` whenever any guide is open, and always opens the first starting task (`serviceHelp.tsx:263`).
- **Guide deep links do not survive a page load.** `main.tsx:28-38` keeps only a few whitelisted hashes and removes every query string with `replaceState`. Browser Help reads its guide from `window.history.state.help` (`app.tsx:104`, `317-323`), not the URL. A guide can be opened in the same tab but not bookmarked, reloaded or linked (OPUS-036 above, SOL-003).
- **Report a problem.** In service Help, **Report a problem** shows a picker titled "Choose a project for feedback" (`app.tsx:474-479`). Its **Continue with this project** link goes to `/admin/spaces/<prj>/manage/help` (`BrowserProjects.tsx:30-31`), where `report` starts `false` (`BrowserProjectPage.tsx:47`), so the user lands on that project's Help home and must find **Report a problem** again.

### 7. Session gate and sign-out

- The gate messages (`app.tsx:131-148`) give a command and no button. `none`, `expired` and `logged_out` all say "Run `airk open` in a terminal to open a new session." "Cannot reach AIRK Service" does not say how to start it. Every sidebar entry except Overview and Help is disabled with no reason (`app.tsx:397`, `413`).
- The 401 page served to a bookmark without a session (`crates/airk-https/src/admin_plane/access.rs:214-231`) shows "Run this command or choose Open in browser in VS Code." and a **Copy** button whose script gives no feedback and no fallback if the clipboard call fails.
- The browser has no sign-out. **Close connection** is rendered only when `!browser` (`app.tsx:377`); `logout()` exists in `session.ts`.
- AGY-BM-14 says the `none` and `logged_out` messages are wrong for non-browser hosts. Those branches never run in production: `main.tsx` always mounts `App` with `browserView`, and VS Code Management is a different webview. The finding reduces to the dead-code cleanup in section 11.

### 8. Impact results (Evidence desk and Run activity)

`BrowserImpact` renders changed files and fact sections as `CompactTable`s with text cells only (`impact/BrowserImpact.tsx:289-330`). There is a whole-result **Add current result to context** button (`334-337`), but no per-row Inspect, Open or Add. Failures collapse to "AIRK couldn't finish the review. Check the selected folder and try again." and "AIRK couldn't read this part of the selection. Check the selected folder and try again." (`227-228`, `313`); the code is visible only in Technical details. A disabled tool says "Turn it on in Agent settings", which is read-only in the browser (section 1). The page also says "Browser Admin cannot observe Git staging or unsaved editor buffers." (`250`), a name used nowhere else.

### 9. Workspace switching

The browser page titled "Workspace switching" (`app.tsx:57`, `455`) renders `WorkspaceDefaults` without a live window, so it shows only "Saved folder defaults": "These defaults apply when AIRK opens this folder without a specified search selection." Nothing on it switches anything. Agents text says "Use Workspaces", a name browser Management does not use. **Folder path** accepts any text; `absoluteRoot` silently keeps **Review folder default** disabled with no message (`workspaceDefaults.tsx:224`, `254`, `266-271`).

### 10. Project pages (`/admin/spaces/prj_…/manage/…`)

- `BrowserProjectPage` renders the project coverage card on every non-Help view (`BrowserProjectPage.tsx:216`). For any manage view other than overview, search, agents, agent-settings, help and logs it shows only that card and "Open the installation-wide <view> page" (`231-233`). Project **overview** itself is only the card. The rail entry **Workspaces** opens it (`browserProjectNavigation.ts:12`, `29`); **Agents** and **Assignments** open the same page (`26`).
- **Service** leaves the project space for `/admin/spaces/service/manage/service` with no way back except browser Back.
- The moved-folder notice ("A project folder moved. Its current location is shown below.") depends on a previous digest in `localStorage`; on first visit, or when storage throws, it never appears (`BrowserProjectPage.tsx:71-78`).
- The service Management **Record settings** and **Local scoring status** pages append a second project picker, "Choose a project to review its records" / "…scoring options" (`app.tsx:468-469`), with link texts "View records" and "Scoring options".
- Project reads throw `Error(reply.envelope.error.code)` (`projectSpace.ts:17`), so the picker and project page show raw codes such as `session_expired` next to **Reload projects** (`BrowserProjects.tsx:50-59`, `BrowserProjectPage.tsx:81`, `213`).

### 11. Dead non-browser shell code in `app.tsx`

`main.tsx` always renders `App` with `browserView` (`main.tsx:25`, `43`, `56`, `72`). The `!browser` branches are reached only by tests: `SearchWorkspace` and its Query / Evidence tools hub (`app.tsx:71-90`, `471`), the Investigate entries Code, Documents and Evidence (`382`), "Local service" and **Close connection** (`375-377`), the hash router (`93-101`, `332`), and the VS Code Help destinations (`480-484`). `SearchScreen.tsx` is reached only through `SearchWorkspace`. These still shape labels and tests (`packages/ui/test/help.dom.test.mjs`, `pageTitles.dom.test.mjs`, `navigation.test.mjs`).

### 12. Storage purge

The two-step purge (`service.tsx:33-131`: **Review purge plan**, then type the path) is a good pattern. Nothing links to it from places where disk space matters.

## Proposed fix

Rules that apply to every page:

- A disabled control states why, next to it.
- A page that cannot change something in the browser says so at the top and gives the exact command with **Copy**.
- Errors appear next to the control that caused them and pass through `presentError`; raw codes appear only in Technical details.
- Navigation that leaves a page carries its selection in the URL so that reload, Back and copied links keep it.
- Shared pieces (progress formatter, read-only banner) live in `packages/ui` and are used by browser and VS Code Management. The setup checklist belongs to [setup-readiness-and-first-run.md](setup-readiness-and-first-run.md); error presentation to [action-feedback-and-errors-fix.md](action-feedback-and-errors-fix.md).

### 1. Local scoring status, Record settings and Agent settings are read-only in the browser

1. Give `BrowserScoringStatus` a `change` handler that calls the same `workbench.scoring` setting operation VS Code uses, with the existing review-and-confirm panel (`localScoring.tsx:100-112`). If the admin plane must stay read-only for this setting, record that as an owner decision and go to step 3 instead.
2. Replace the disabled checkboxes with a state label ("On" / "Off") plus the **Review setting** button, in both hosts. A control that cannot be operated must not look like one.
3. Where a browser page stays read-only, show the reason visibly at the top of the panel, not in a collapsed `<details>`: "Read-only in the browser. Change it in VS Code (AIRK Management → Local scoring status) or run `airk scoring on --screen-context`", with a **Copy command** button. Apply the same banner to Record settings and Agent settings, naming the real command for each. If no CLI command exists for a setting, say so rather than implying one.
4. Give the Usage Help link the usage guide (`?guide=…`, see section 6 on why the query is currently dropped).

### 2. Service and recovery

1. Add **Run verification** to `VerificationReads` once a plan has items: a review panel listing the checks, then the existing typed-confirmation pattern (the user types the 12-character plan prefix), calling `recovery.plan_execute`. Show progress by re-reading `recovery.plan_items`. If executing from the browser is not wanted, say so on the page and give the command that does it; if no command exists, the plan button should not be offered either.
2. Rename **Review restart** to **Stop the service…** until a real self-restart exists, and say before confirmation: "This page will disconnect. Start the service again with `airk service start` (or Start AIRK Service in VS Code), then run `airk open`." Show both commands with **Copy** buttons in the confirmation and in the gate.
3. Owner decision: whether `service.restart` should restart in place (a detached relaunch by the service) so that the browser can reconnect on its own. If yes, the gate waits for the new instance and offers **Reconnect**.

### 3. Jobs and logs

1. Resolve the project spaces that contain the selected folder (the catalog already lists set membership) and replace the picker link with **Open logs in <project>**, linking to `/admin/spaces/<prj>/manage/logs` with the folder and job carried in the URL. When no project contains the folder (possible only for older or retired indexes, since setup creates one), say so and link to the index's details.
2. Better, if the contract allows: let a service session read one folder's logs. That changes admin-plane authorization and needs a recorded contract decision.
3. Add **Load older entries** to Logs using the same cursor pattern as Events, or say how many entries are shown and that older ones are in the exported log.
4. The missing "Copied" acknowledgement on Usage (ASTRA-048) is covered in [action-feedback-and-errors-fix.md](action-feedback-and-errors-fix.md).

### 4. Overview

1. Accumulate pages: append each read's rows, keyed by binding, and keep the selection. Reset only on **Check indexes again**.
2. Put the setup readiness checklist from [setup-readiness-and-first-run.md](setup-readiness-and-first-run.md) at the top of Overview. That note owns the checklist and its gating rules; this page only hosts it and keeps its own panels below.
3. Make Overview the default landing page for `airk open` (owner decision, since it changes where the Start-menu shortcut lands).

### 5. Indexes and sources

1. The add-folder result, the **Make readable** section and the picker refresh are fixed in [project-spaces-and-terminology-fix.md](project-spaces-and-terminology-fix.md). No change to setup itself: it already creates the index set.
2. Reuse `FolderPicker` in `SourceChange` for "Add a source folder", and load the source policy automatically when "Remove an exclusion" is chosen.
3. Replace "add it with airk" with **Load more sources** if the source read returns a cursor (check `indexLibrary.tsx:1272-1349`), or name the exact command if the UI cannot page.
4. Read the observed `paused` and `watch` state and offer only the applicable action ("Pause indexing" when running, "Resume indexing" when paused), with the current state shown as a badge.
5. Under a disabled **Review setup**, list each missing input ("Choose a folder to index", "Enter a name").
6. Make **Open the setup guide** open the guide (see section 6 for the route fix).
7. Put the selected `index` or `set` into the browser URL as a query that `main.tsx` keeps, and restore it on load.

### 6. Help

1. Map `workspace` to `browserPath({space:'service', area:'manage', view:'agents'}) + WORKSPACE_SWITCHING_ANCHOR` (or the new Folder defaults route, section 9) and `management` to `overview`.
2. Label the trust action "How to trust a workspace in VS Code" so the user knows it is an instruction.
3. Set `aria-current` on Getting started only when the open guide is one of `HELP_STARTING_TASKS`; make the button open the three-task start page.
4. Let `main.tsx` keep `?guide=` on help routes and read it into the Help route; keep `history.state` only for same-tab navigation. Then `indexLibrary.tsx:424` and `usage.tsx:233` can link to their guides.
5. Link **Continue with this project** to `/admin/spaces/<prj>/manage/help?report=1` (or `#report`, whichever `main.tsx` admits) and initialise `report` from it. `BrowserFeedback` needs a live Workbench helper; that dependency is covered with the composer helper findings in the browser Workbench note, and the form should say so before the user writes the report.

### 7. Session gate and sign-out

1. Gate text: "Open AIRK Management from the Start menu (AIRK Admin), from VS Code (AIRK: Open AIRK Admin), or run `airk open`." with **Copy command**. For "Cannot reach AIRK Service", add "Start it with `airk service start` or Start AIRK Service in VS Code" and **Copy command**.
2. Disabled sidebar entries get a tooltip and visible line: "Open a session to use this page."
3. On the 401 page, name the Start-menu shortcut. Its silent **Copy** button (COP-N06) is fixed in [action-feedback-and-errors-fix.md](action-feedback-and-errors-fix.md); any script change there must regenerate the page's CSP hash.
4. Add **Sign out** to the browser title bar, calling `logout()` and showing the `logged_out` gate.

### 8. Impact results (Evidence desk and Run activity)

1. Give each row with a path and line the same actions as Evidence desk result cards, implemented once with the shared actions in [evidence-desk-actions-fix.md](evidence-desk-actions-fix.md).
2. Pass the error through `presentError` with its code, so the visible message names the cause and its next step; keep Technical details for the raw reply. Use the shared error presentation from [action-feedback-and-errors-fix.md](action-feedback-and-errors-fix.md), which also lists COP-M11.
3. For `tool_disabled`, say where it can actually be turned on (VS Code Agent policy settings or the CLI), until section 1 lands.
4. Replace "Browser Admin" with "The browser".

### 9. Workspace switching

1. Rename the browser page "Folder defaults", with one sentence explaining what a default is.
2. Under **Folder path**, show "Enter a full folder path, for example C:\src\project" when the text is not absolute; under the disabled review button, list what is missing.

### 10. Project pages (`/admin/spaces/prj_…/manage/…`)

1. Make only the routes that have content routable. Show the coverage card on Project overview, and give overview real content (members, coverage, last indexing, Open Workbench).
2. Links that leave the project carry `?from=<prj>`, and the target page shows "Back to <project>".
3. Drop the moved-folder notice when there is no baseline, or compute the comparison on the service (owner decision).
4. Retitle the second pickers: "Open a project's records in Workbench" and "Open a project's Workbench scoring options".
5. The raw error codes from `projectSpace.ts:17` (OPUS-031) are fixed in [action-feedback-and-errors-fix.md](action-feedback-and-errors-fix.md).

### 11. Dead non-browser shell code in `app.tsx`

Following the AGENTS.md deletion rule: confirm with a clean compile and lint that nothing else imports these paths, migrate the tests that use them to the browser shell, then delete the branches in one mechanical commit, separate from behaviour changes. `PageId` is re-exported by `packages/ui/src/management.ts:3`; keep the type.

### 12. Storage purge

Link **Clean up the cache** from Overview when free space is low and from storage-related error messages. No change to the confirmation.

## Tests

- Admin DOM tests, one per page section above:
  - Local scoring in the browser: **Review setting** appears and sends the change (or, under the read-only decision, the banner with the command is visible without expanding anything). No checkbox is rendered disabled.
  - Verification: with a plan that has items, **Run verification** requires the typed prefix and sends `recovery.plan_execute`.
  - Restart: the button label and confirmation text name the stop and the commands; the gate has **Copy command**.
  - Logs: selecting a folder in a service session shows **Open logs in <project>** with the right href.
  - Overview: two **Load more indexes** reads show both pages' rows, and the selected index stays selected.
  - Indexes and sources: Pause/Resume shows one action per state; **Add a source folder** offers Browse; `?index=` survives a reload.
  - Help: `workspace` and `management` destinations resolve to the named pages; a direct load of a Help URL with `?guide=` opens that guide; **Continue with this project** opens the report form.
  - Session gate: each gate kind shows a copyable command; **Sign out** ends the session.
  - Impact: a failed read with a known code shows its catalog message, not "Check the selected folder".
- A Rust test for the 401 page that its CSP hash matches the script.
- A screenshot gallery of every changed page for owner approval before implementation.

## Owner decisions

1. Whether the browser may change Local scoring, Record settings and Agent settings, or stays read-only with commands.
2. Whether `service.restart` should relaunch the service in place.
3. Whether **Add folder** creates a project space by default.
4. Whether `airk open` lands on Overview.
5. Whether a service session may read one folder's logs (an admin-plane authorization change).

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| AGY-BM-01 | Antigravity | blocker | Local scoring checkboxes disabled; browser has no change handler |
| AGY-BM-02 | Antigravity | blocker | Verification plan can be prepared but never run |
| grok-043 | Grok | major | Scoring can be changed in VS Code and console, not the browser |
| COP-M04 | Copilot | major | Action-shaped links reach disabled controls and "use VS Code" text |
| AGY-BM-09 | Antigravity | major | Read-only settings hide guidance in collapsed sections; usage Help link has no guide |
| AGY-BM-06 | Antigravity | major | "Review restart" only stops the service and breaks the tab |
| COP-M15 | Copilot | major | Stop/restart recovery needs terminal commands with no copy control |
| AGY-BM-05 | Antigravity | major | Check folder logs disabled; points to an unrelated picker |
| ASTRA-029 | Astra | major | Following a job into a project loses the folder and job |
| SOL-001 | Sol | major | View index logs detours through the generic picker |
| ASTRA-011 | Astra | major | Load more indexes replaces the first page |
| OPUS-037 | Opus | major | Overview has no next-step guidance or Workbench link |
| fable-BMG-06 | Fable | major | Overview does not show what a new user must do next |
| grok-031 | Grok | major | Overview should be the first-run hub; progress mislabels vector builds |
| AGY-BM-10 | Antigravity | major | Add source folder has no Browse; exclusions need Check source policy first |
| COP-M07 | Copilot | major | Later source operations use free-text paths |
| COP-M06 | Copilot | major | Source pagination says "add it with airk" with no command |
| ASTRA-016 | Astra | major | "Open Workspace switching" opens Overview |
| SOL-021 | Sol | major | Same: workspace Help destination resolves to Overview |
| AGY-BM-12 | Antigravity | major | Feedback project handoff drops the report intent |
| ASTRA-051 | Astra | major | Choosing a feedback project loses the report form |
| grok-009 | Grok | major | Continue with this project goes to project Help, not feedback |
| fable-BMG-04 | Fable | major | Session gate has no button and no way to start the service |
| COP-M13 | Copilot | major | Browser has no sign-out |
| AGY-BM-11 | Antigravity | major | Impact results display-only; disabled-tool text points to read-only settings |
| COP-M11 | Copilot | major | Impact failures all say "Check the selected folder" |
| ASTRA-030 | Astra | minor | Read-only scoring sends browser users to VS Code; terminal has /scoring |
| SOL-037 | Sol | minor | Scoring checkboxes look like settings but are status only |
| fable-VMG-05 | Fable | minor | Scoring checkboxes always disabled in both hosts |
| SOL-005 | Sol | minor | Browser restart stops the service and asks for terminal steps |
| SOL-002 | Sol | minor | Older log entries have no recovery action |
| grok-040 | Grok | minor | Jobs and logs tab/route mapping; vector counts wrong from Jobs |
| AGY-BM-13 | Antigravity | minor | Pause/Resume and Watch/Stop watching all shown at once |
| OPUS-035 | Opus | minor | Review setup disabled with a hint for one case only |
| AGY-BM-15 | Antigravity | minor | ?index and ?set lost from the browser URL |
| grok-028 | Grok | minor | Empty catalog is the real create path the picker should lead to |
| AGY-BM-16 | Antigravity | minor | Help maps workspace to Overview and management to Indexes |
| COP-N07 | Copilot | minor | Help trust/report actions reveal instructions instead of opening a page |
| ASTRA-031 | Astra | minor | "Getting started" marked current on unrelated guides |
| SOL-003 | Sol | minor | Direct-load guide links lose the guide |
| AGY-BM-14 | Antigravity | minor | Gate text for non-browser hosts (unreachable branch) and no sign-out |
| grok-018 | Grok | minor | Gate and 401 page do not mention the Start-menu shortcut |
| fable-BMG-05 | Fable | minor | "Workspace switching" holds only saved folder defaults |
| ASTRA-028 | Astra | minor | Invalid folder paths silently disable Review folder default |
| fable-BMG-11 | Fable | minor | Project pages show only the coverage card and an installation-wide link |
| OPUS-041 | Opus | minor | Coverage card on every project page; rail entries share pages |
| SOL-006 | Sol | minor | Moved-folder notice lost without a stored baseline |
| grok-045 | Grok | minor | Records and Scoring pages append a second untitled project picker |
| fable-BMG-09 | Fable | minor | Non-browser Admin shell code runs only in tests |
| OPUS-036 | Opus | cosmetic | Browser setup-guide link opens Help home |
| fable-BMG-12 | Fable | cosmetic | Help destination links open the wrong pages |
| OPUS-042 | Opus | cosmetic | Dead non-browser App branches and SearchScreen |
| grok-034 | Grok | cosmetic | Storage purge is not linked from disk-related problems |
