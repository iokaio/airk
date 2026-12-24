# Add a Workbench link to browser Management

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: defect recorded on 13 December 2026 for 1.9.1, and extended the same day from the seven-agent UI audit with the related Management and Workbench navigation findings. No code has changed. The owner approves the fix before work starts.

## What the user sees

On a fresh 1.9.0 install, the owner opened browser Management (`/admin/spaces/service/manage/overview`). Its sidebar has three groups:

- **Manage:** Overview, Indexes and sources, Jobs and logs, Service and recovery, Agents, Workspace switching, Record settings, Local scoring status.
- **Investigate:** Search and evidence, Review.
- **Open:** Help, Project spaces.

None of them says Workbench, and the title bar has no Workbench link either. A user who has just installed AIRK and indexed a project has no visible way to reach the Workbench from Management. That breaks the 1.9 UI rule that every screen keeps navigation and a way to the other surfaces.

The audit found more navigation dead ends around the same picker:

- **"Search and evidence" and "Review" are only project pickers.** In the browser, each opens a page whose only content is "Choose a project to search its folders" or "Choose a project to review changed files", with one **Open Workbench** link per project. With no project the page is a dead end. "Search and evidence" promises guided search and evidence tools, but its link opens the plain Workbench search, and the chosen task is lost. The VS Code Management shell, by contrast, mounts a real search workspace for the same entry.
- **The Local scoring loop.** "Local scoring status" appends "Choose a project to review scoring options". Its **Scoring options** link opens the Workbench's Local model view, which offers **Open Local scoring settings** back to the page the user came from.
- **"Open Workbench" on an index never appears in the browser.** The selected index's panel in Indexes and sources has an **Open Workbench** button in VS Code only.
- **VS Code "Open Workbench" on an index ignores the index.** In VS Code Management, **Open Workbench** on a selected index opens the Workbench with whatever scope the window already has, so the user can search different folders from the ones they were looking at.
- **"Switch workspace" lands on index management.** In the browser Workbench, **Switch workspace** (and **Project picker** on project pages) goes to Indexes and sources. The project list sits at the top of a long index-management page.
- **The two Management shells differ.** The browser has Search and evidence, Review and Workspace switching. VS Code has "Workspaces" and a **Back to Workbench** entry that the browser lacks. The VS Code side, including its missing Overview, is in [vscode-management-fix.md](vscode-management-fix.md).

## Cause

In the browser, the Workbench is not a page of the service space. Its routes exist only inside a project space: `/admin/spaces/prj_<id>/workbench/search`, `…/compose` and `…/records` (`parseBrowserPath` in `packages/admin/src/browserRoutes.ts`). Management runs in the `service` space, and `/admin/spaces/service/workbench/…` is deliberately refused. To get from Management to the Workbench, the user must first choose a project space.

The way to do that exists, but nothing names it:

- The sidebar's **Project spaces** link (`app.tsx:410`, the `Open` group) goes to `PICKER`, which is the **Indexes and sources** page (`/admin/spaces/service/manage/index-library`, `browserRoutes.ts:19`). There, `BrowserProjects` is rendered above the index library (`app.tsx:448-450`) and lists each project space with **Open Workbench** and **Manage** buttons. The word "Workbench" appears only on those buttons.
- **Search and evidence** and **Review** render the same picker with a purpose (`app.tsx:470-471`): `BrowserProjects purpose="search"` or `"review"`, titled "Choose a project to search its folders" or "Choose a project to review changed files" (`BrowserProjects.tsx:8-15`). Their buttons say **Open Workbench**, but the sidebar labels do not say that they lead there. The `search` link is the plain `/workbench/search` route (`BrowserProjects.tsx:20-25`), so a guided-tool parameter on the Management route is not carried into the Workbench. The VS Code branch of the same `view('search', …)` mounts `SearchWorkspace` instead.
- If no project space exists yet, the picker says "No project spaces yet. Use Indexes and sources to set up an index set." (`BrowserProjects.tsx:64`). It offers no button to create one, so the path ends there.
- **The scoring loop.** The scoring page renders `BrowserScoringStatus` plus `BrowserProjects purpose="scoring"` (`app.tsx:469`). The project link goes to the Workbench Local model anchor. That view links back with the hard-coded `/admin/spaces/service/manage/scoring` (`WorkbenchSearchScreen.tsx:448-452`), a full page load that also drops Workbench context.
- **Index "Open Workbench" (browser).** `IndexDetail` renders **Open Workbench** only when an `onUseScope` handler is passed (`indexLibrary.tsx:2294-2295`). Browser `app.tsx:449-450` mounts `IndexLibrary` without one.
- **Index "Open Workbench" (VS Code).** `management.tsx:281` passes `onUseScope={() => send({ type: 'open-workbench' })}`, dropping the index ID that `IndexDetail` supplies. `ManagementController` handles `open-workbench` by running `airk.workbench2.open` with no argument (`management/panel.ts:210`).
- **Switch workspace.** `BrowserWorkbench.tsx:400` (`switchProject: <a href={PICKER}>Switch workspace</a>`) and `BrowserProjectPage.tsx:196` ("Project picker") both link to `PICKER`, the index-library page.
- **Two navigation definitions.**
  - Browser groups are written in `app.tsx:379-421`.
  - VS Code screens come from `MANAGEMENT_SCREENS` in `packages/vscode/src/management/contracts.ts:13-21`, plus the rail entries **Back to Workbench** and **Help**, which are appended in `management/webview.ts:192-193`.

`airk workbench --web` opens the browser Workbench directly, and **AIRK: Open Workbench** opens it in VS Code. Neither helps a user who starts in browser Management.

## Proposed fix

1. **Add a Workbench entry to the sidebar.** Put it at the top of the **Open** group, with the Workbench icon. On click:
   - with one project space, open that project's Workbench (`/admin/spaces/<project>/workbench/search`);
   - with several, open the last one this browser used, falling back to the picker;
   - with none, open the picker.
2. **Give the picker a Workbench purpose and its own page.** Title it "Choose a project to open in Workbench". Give it a dedicated route, for example `/admin/spaces/service/manage/projects`, so **Project spaces**, **Switch workspace** and **Project picker** no longer land on index management. `PICKER` then points there. When no project space exists, explain in one sentence what a project space is, and offer a button that starts creating one from the user's indexes, rather than pointing at another page. The wording follows [project-spaces-and-terminology-fix.md](project-spaces-and-terminology-fix.md).
3. **Rename or merge "Project spaces".** Once the Workbench entry exists, "Project spaces" either moves under **Manage** as the place to create and edit project spaces, or is removed, so that the sidebar does not offer two vague routes to the same picker.
4. **Make Search and evidence and Review go somewhere.**
   - Apply the step 1 rule to both entries: with one project, open its Workbench search, or its review anchor for Review; with several, the last used; with none, the picker.
   - Carry the guided tool on the route into the Workbench, so "Search and evidence" opens the named evidence tool rather than plain search.
   - If the owner prefers fewer entries, replace both with the single Workbench entry and drop the Investigate group in the browser.
5. **Break the scoring loop.** Keep one place for scoring status. Either remove the project picker from the scoring page, or remove the back-link from the Workbench Local model view. Do not keep both.
6. **Add Workbench to the title bar** next to "AIRK Management", so that the link to the other surface is always in the same place.
7. **Link from an index to its Workbench.**
   - **Browser:** pass `onUseScope` from `app.tsx`. The handler reads the index's memberships (the `memberships` catalog page that `IndexDetail` already lists). With one containing project it navigates to that project's `/workbench/search`; with several it opens the picker filtered to them; with none it shows "Not in a project" with **Make this folder searchable**.
   - **VS Code:** carry the ID in the message (`{ type: 'open-workbench', index }`).
     - In `ManagementController`, when the window's current folders already include the index, open the Workbench.
     - Otherwise open This window's folders (Workspaces) with that index's project preselected for review. Reuse the explicit scope-selection workflow; never grant silently. Then open the Workbench.
     - If the index belongs to no project, say so in place.
8. **One navigation definition.** Render the browser sidebar from the same shared destination list as the VS Code rail ([vscode-management-fix.md](vscode-management-fix.md)):
   - Overview first, carrying the setup checklist from [setup-readiness-and-first-run.md](setup-readiness-and-first-run.md);
   - Workbench always present (**Back to Workbench** in VS Code, the step 1 entry in the browser);
   - Help last.
9. **Check the reverse path.** Confirm that every Workbench screen links back to Management, in the browser and in VS Code.

These changes affect:

- browser Management navigation: `packages/admin/src/app.tsx`, `BrowserProjects.tsx`, `browserRoutes.ts`, `indexLibrary.tsx` and `WorkbenchSearchScreen.tsx`;
- VS Code Management's index link: `packages/vscode/src/editorWebview/management.tsx` and `management/panel.ts`;
- the shared destination list, and the help text.

## Tests

- An Admin DOM test, for zero, one and two project spaces: the sidebar shows Workbench, and clicking it reaches the picker or the right `/workbench/search` route.
- An Admin DOM test that every Management page, including Help, shows the Workbench entry.
- A test that the empty picker offers the create action and no dead-end text.
- An Admin DOM test, for one project: **Search and evidence** and **Review** navigate straight to the Workbench search and review routes, and a guided tool on the route survives.
- An Admin DOM test: the browser index detail shows **Open Workbench** and navigates to the containing project's Workbench; an index in no project shows the "Not in a project" action.
- A VS Code panel test: **Open Workbench** on an index outside the window's current folders opens the scope review with that index's project selected, and does not open a Workbench on the old scope.
- A route test: **Switch workspace** and **Project picker** go to the dedicated picker route, not `index-library`.
- A navigation test: both Management shells render the destinations from the shared list, with Overview first and a Workbench entry.
- A screenshot gallery of the changed sidebar, picker page and title bar, for owner approval before implementation, under the [owner approves every screen](../../../campaigns/workbench-v2/ui-fix-inventory.md) practice.

## Owner decisions

1. **Investigate group.** Keep **Search and evidence** and **Review** as direct Workbench entries (step 4), or replace both with the single Workbench entry?
2. **Picker route.** Approve a new `manage/projects` route. It adds a page name to the browser route list (`browserRoutes.ts`, and `admin_contract/local.rs` if `airk open --page projects` should work).

## Evidence still needed

On the laptop, open **Project spaces** and note whether munarium appears with an **Open Workbench** button, or whether the page says "No project spaces yet". The answer shows whether the user also hit the empty-picker dead end. Setup creates a project for each new folder, but the picker does not refresh after Add folder ([project-spaces-and-terminology-fix.md](project-spaces-and-terminology-fix.md)). Note whether a page reload changes the answer.

**Recorded 13 December 2026 (owner).** The page said that there were no project spaces, so the owner did reach the empty-picker dead end. Whether a reload changes it has not been reported.

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| AGY-BM-03 | Antigravity | blocker | No Workbench link in browser Management; index detail Open Workbench suppressed; Add folder result leads nowhere |
| grok-known-03 | Grok | blocker | Open group has only Help and Project spaces; Search and Review open the same picker; empty picker dead-ends |
| grok-003 | Grok | major | Browser "Search and evidence" and "Review" render only the project picker |
| fable-BMG-02 | Fable | major | Search and evidence, Review and the scoring page are project pickers; scoring links in a loop |
| ASTRA-003 | Astra | major | VS Code "Open Workbench" on an index discards the index and opens the current scope |
| COP-M01 | Copilot | major | VS Code index "Open Workbench" opens a generic Workbench |
| OPUS-053 | Opus | major | Workbench "Switch workspace" and "Project picker" land on Indexes and sources |
| OPUS-034 | Opus | minor | Browser index detail never shows "Open Workbench" because `onUseScope` is not passed |
| SOL-048 | Sol | minor | Search and evidence loses its guided task when routed through the picker |
