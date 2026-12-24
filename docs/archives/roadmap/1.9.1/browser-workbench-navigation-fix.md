# Keep the browser Workbench's state when the user navigates

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

**Owner decision, 13 December 2026, from the simplification review ([README](README.md#owner-choices-between-this-plan-and-the-simplification-proposal-13-december-2026)):** Choice 2: The Workbench rail has 7 entries: Search, Evidence, Context, Activity, Records, one Management link and Help. #16 gives addresses and kept state to those 7 only. Where this overrides the plan below, the decision wins.

## What the user sees

Moving around the browser Workbench loses work and lands on the wrong page.

- **Seven rail entries reload the page.** **Agents**, **Assignments**, **Service**, **Jobs and logs**, **Policy settings**, **Help** and **Workspaces** load a new page. Every item the user added to context, the search results and the open source are gone, with no warning. The other rail entries keep them.
- **Back and copied links lose the selected screen.** Workflow guide, Search, Evidence desk, Briefs, Conflicts, Run activity, Change reports and Local model share the `/workbench/search` address. Moving between them adds no history entry, so Back skips them. A middle-clicked or copied rail link opens plain Search.
- **The rail changes between pages.** On the Workbench page the rail has all nineteen entries. On a project's Agents, Logs, Help or Overview page, and while loading, it drops Workflow guide, Evidence desk, Briefs, Conflicts, Run activity and Change reports. Some entries open the same place under different names: Agents and Assignments both open "Agent sessions"; Query records and Local records both open the records view. The VS Code loading screen shows only Search, Workspaces and Help.
- **A second navigation row hides in Search options.** Inside "Search options · scope and search tools" is a row of buttons: Search, Evidence, Context, Brief, Run activity, Records. Its "Context" is a separate list that does not match the agent panel's Context tab; its "Records" opens record import and export, not the records page.
- **Bookmarks work only in the browser that made them.** A record link opened in another browser or a private window says "This bookmark has no record address in this browser. Open Saved records to find it." A Compose link (`/workbench/compose/<id>`) opens an empty conversation, not the saved one.
- **Saved sessions cannot be opened.** The project's Agent sessions page lists session names as plain text.
- **"Jobs and logs" from the project tree forgets the folder.** The Logs page opens with "Choose a folder", and shows logs rather than the index's running jobs.
- **"Open Local scoring settings" leaves the Workbench**, with the same loss as the reloading rail entries.
- **The Search options folder chooser is unclear.** "Choose a workspace folder to check for missing indexes." with **Choose workspace folder** and **Index library** does not say what a workspace folder is in a browser. Choosing one clears the current results.
- **"Copy complete export" on the records page copies one page.** After **Next page**, the export holds only the page on screen.
- **The Evidence desk's "Impact and agent facts" toggle drops its state.** Switching to it and back loses the evidence query, results and continuation.

## Causes

### Reloading rail entries

`BrowserWorkbench.go` calls `window.location.assign(path)` for `['Service','Jobs and logs','Agents','Policy settings','Workbench Help','Workspaces','Assignments']` (`BrowserWorkbench.tsx:146-147`). The context list lives in `BrowserProjectPage` state (`BrowserProjectPage.tsx:39`), so a reload clears it. Six of the seven paths are in the same project space (`browserProjectNavigation.ts:24-29`), and `BrowserProjectPage.navigate` already moves to those pages with `pushState` and no reload (`BrowserProjectPage.tsx:103-119`). Only **Service** is in the `service` space. The scoring link is a plain `href` to `/admin/spaces/service/manage/scoring` (`WorkbenchSearchScreen.tsx:448-452`).

### Back and shared addresses

`projectDestinationPath` maps every destination without its own route to `view: 'search'` (`browserProjectNavigation.ts:32`). `go()` pushes history only when the path changes (`BrowserWorkbench.tsx:145-150`), and keeps the chosen destination in `selected` state (`:62,153`). The `popstate` handler restores the route from the pathname only (`BrowserProjectPage.tsx:94-101`), so `selected` is not restored. The shell renders links with these shared `href`s and lets modified clicks follow them (`packages/ui/src/workbench/shell.ts:73-78`). Evidence desk has only a hash bookmark, `WORKBENCH_REVIEW_ANCHOR`.

### Rail parity

`WORKBENCH_NAVIGATION` (`shell.ts:4-10`) lists nineteen destinations. The live `BrowserWorkbench` shell passes no `destinations`, so all show. `BrowserProjectPage`'s own shell, used for project manage pages, loading and not-found, passes `projectPageDestinations` (`BrowserProjectPage.tsx:192`), a hand-written list of thirteen (`browserProjectNavigation.ts:6-9`). VS Code's loading shell passes three (`editorShell.tsx:548`). Grok (grok-006) describes this correctly; COP-M03's "browser rail omits them" is true only on those pages. Destination lists are also kept by hand in `MAIN_DESTINATIONS`, `MANAGEMENT_SCREENS`, `commandScreens` and `projectManagementPages` (grok-020), so names drift.

### Second activity row

`activityNav` (`WorkbenchSearchScreen.tsx:354-359`) is rendered inside the graphical Search options (`:477`). Its Context view lists `kept.Context` (`:509-513`), a local array updated only by this screen (`:237,253,316`), while the agent panel lists `props.chatItems`. Selecting "Records" mounts `WorkbenchRecordTransfer` (`:503`) and `BrowserWorkbench` labels the page "Local records" (`BrowserWorkbench.tsx:356-357`) though the route is still Search.

### Bookmarks

- Records: the link carries only the record ID. `ProjectRecords` resolves it against this browser's recent-record list in `localStorage` (`ProjectRecords.tsx:24,220-221`), and shows the "no record address in this browser" line when there is no single match (`:259`).
- Compose: the route ID becomes the new conversation's ID (`BrowserComposer.tsx:146`); history and the turn address start empty, so nothing saved is loaded (SOL-015).

### Saved sessions

`AgentTrailSessions` renders rows as buttons only when `onSelect` is passed (`AgentTrailSessions.tsx:108-110`). The project Agents page mounts it without one (`BrowserProjectPage.tsx:229`).

### Tree Jobs and logs

The tree's manage action calls `go('Jobs and logs')` without the branch's index (`BrowserWorkbench.tsx:311`). The project Logs page takes only the project (`BrowserProjectPage.tsx:228`) and starts with an empty folder selection.

### Folder chooser

The Search options text and buttons are at `WorkbenchSearchScreen.tsx:383-390`. `chooseWorkspace` clears `result` and `viewer` (`:282-290`).

### Records export

`RecordBrowse` keeps one page and replaces it on **Next page** (`ProjectRecords.tsx:154-155,201`), then passes that page to `WorkbenchExportControls`, which labels it "Copy complete export" / "Save complete export" (`WorkbenchExportControls.tsx:99-100`).

### Impact toggle

The Evidence activity renders either `BrowserImpact` or `WorkbenchEvidenceScreen` (`WorkbenchSearchScreen.tsx:486-490`). Toggling unmounts the other, and each holds its own query, results and continuation.

## Proposed fix

1. **Stop reloading for same-space pages.** In `BrowserWorkbench.go`, route Agents, Assignments, Jobs and logs, Policy settings, Help and Workspaces through `props.changeRoute` and `pushState`, as `BrowserProjectPage.navigate` does. Keep a full load only for **Service** and the scoring page, which belong to the `service` space; open those in a new tab, marked with an external-link icon. If a full load is unavoidable, warn first while the draft or context is non-empty.
2. **Give each Workbench destination its own address.** Add a route per destination that has its own screen (for example `/workbench/evidence`, `/workbench/briefs`, `/workbench/conflicts`, `/workbench/activity`, `/workbench/guide`), or a fragment on `/workbench/search` (`#evidence`, `#briefs`, …). Fragments need no service change; new routes do (see Owner decisions). Push history on every destination change, and restore `selected` from the address on `popstate`. Keep scope identifiers and draft contents out of addresses.
3. **Generate every rail from one list.** Keep `WORKBENCH_NAVIGATION` as the single list and let each host pass a capability filter that returns, for each entry, enabled, disabled with a reason, or leaving the Workbench. Use it for the browser Workbench page, the project manage pages, the loading shell on both hosts and VS Code. Remove duplicate entries until they have their own screens: Assignments (same as Agents) and Query records (same as Local records) in the browser. Name entries after the page they open. [design-sample-content-fix.md](design-sample-content-fix.md) covers what Run activity and Change reports open.
4. **Remove the second activity row.** Do not render `activityNav` in the graphical Workbench. Bind any remaining Context view to `props.chatItems`, and reach record import and export from the records page. The standalone project Search page (`/manage/search`) keeps its own row until it is reviewed separately.
5. **Make bookmarks portable.** Records: when the local list has no match, look the ID up through the project's record list on the service, and offer a chooser if it is ambiguous. Compose: show "This conversation was not saved in this browser" with a link to the project's recorded turns, until the owner decides whether compose IDs should reopen saved conversations.
6. **Open saved sessions.** Pass `onSelect` on the project Agents page so each session opens the same activity reader Run activity uses, with index and session selected.
7. **Carry the index into Jobs and logs.** Pass the tree branch's index ID through `go` and the logs route, check it against current membership, and preselect it. If the index has a running job, open its job view first.
8. **Rename the folder chooser and keep results.** Label the action "Find unindexed folders", with one sentence: "Choose a folder on this computer; AIRK lists the subfolders no index covers." Show the chosen folder as a removable chip. Do not clear the current results when a folder is chosen.
9. **Label exports by what they hold.** Pass page metadata to `WorkbenchExportControls`; for a single page say "Copy this page (N records)", and offer "Load all pages, then export" when a cursor remains.
10. **Keep both Evidence panes mounted.** Hide the inactive pane instead of unmounting it, so each keeps its query, results and continuation until the scope changes.

## Tests

- A browser DOM test: add an item to context, click each rail entry in turn; the context count never drops. Only Service and the scoring link open a new tab.
- A routing test for each destination: the address is distinct, Back restores the previous destination and heading, and a modified click opens the same destination.
- A shared test that every host's rail is computed from `WORKBENCH_NAVIGATION` with a filter, and that the project manage pages show the same entries as the Workbench page. Write the expected per-host lists out in the test.
- A DOM test that graphical Search options contain no activity row.
- A records test with empty `localStorage`: a bookmarked record opens through the service lookup.
- A project Agents page test: clicking a session opens its activity.
- A tree test: Jobs and logs opens with the tree's index selected.
- A test that choosing an unindexed-folder root keeps the results.
- A records export test after **Next page**: the label names the page scope.
- An Evidence test: toggle Impact and back; the earlier results remain.
- A screenshot gallery of the changed rail and Search options, for owner approval before implementation.

## Owner decisions

1. **Decided by the owner, 13 December 2026 (decision 109):** new Workbench routes, one per rail entry, not fragments. Whether new Workbench routes are added, or fragments are used (step 2). The service admits only the `search`, `compose` and `records` Workbench views (`crates/airk-endpoint/src/admin_contract/local.rs:120-122`), so new routes are a native route change needing a contract decision; fragments on `/workbench/search` are not.
2. Whether a Compose link should reopen a saved conversation (step 5).
3. Which duplicate rail entries are removed (step 3).

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| OPUS-009 | Opus | major | Seven rail entries reload the page and lose context |
| fable-BWB-06 | Fable | major | Rail entries that load a new page drop context, draft and results |
| ASTRA-021 | Astra | major | Back and copied rail links lose the selected activity |
| SOL-035 | Sol | major | Distinct rail links share addresses and lose intent in another tab |
| COP-M03 | Copilot | major | Browser rail omits shared destinations (on manage and loading pages) |
| grok-006 | Grok | major | `projectPageDestinations` is a subset of `WORKBENCH_NAVIGATION` |
| fable-VWB-10 | Fable | major | Nineteen rail entries: duplicates, misnamed targets, entries that leave the Workbench |
| grok-020 | Grok | major | Destination lists are written by hand in several places |
| grok-036 | Grok | cosmetic | VS Code loading shell shows only three destinations |
| AGY-BW-09 | Antigravity | major | Search options Context is a separate local list |
| fable-BWB-07 | Fable | minor | Second "Workbench activities" row duplicates the rail |
| OPUS-015 | Opus | minor | Hidden second activity row with its own Context |
| ASTRA-007 | Astra | major | Record bookmarks resolve only from this browser's history |
| AGY-BW-11 | Antigravity | minor | Record bookmark depends on `localStorage` |
| SOL-015 | Sol | major | Compose ID does not reopen a saved conversation |
| ASTRA-008 | Astra | major | Saved sessions are names with no open action |
| ASTRA-010 | Astra | major | Tree Jobs and logs loses the index and the jobs view |
| SOL-008 | Sol | minor | Tree log action discards the selected root |
| OPUS-048 | Opus | minor | Open Local scoring settings leaves the Workbench |
| fable-BWB-10 | Fable | minor | Read scope and workspace folder chooser unclear; choosing clears results |
| OPUS-014 | Opus | minor | "Choose workspace folder" purpose unclear |
| ASTRA-019 | Astra | major | "Copy complete export" exports only the shown page |
| SOL-016 | Sol | minor | Impact toggle drops Evidence desk state |
