# Add a Workbench link to browser Management

Status: defect recorded on 13 December 2026 for 1.9.1. No code has changed. The owner approves the fix before work starts.

## What the user sees

On a fresh 1.9.0 install, the owner opened browser Management (`/admin/spaces/service/manage/overview`). Its sidebar has three groups:

- **Manage:** Overview, Indexes and sources, Jobs and logs, Service and recovery, Agents, Workspace switching, Record settings, Local scoring status.
- **Investigate:** Search and evidence, Review.
- **Open:** Help, Project spaces.

None of them says Workbench, and the title bar has no Workbench link either. A user who has just installed AIRK and indexed a project has no visible way to reach the Workbench from Management. That breaks the 1.9 UI rule that every screen keeps navigation and a way to the other surfaces.

## Cause

In the browser, the Workbench is not a page of the service space. Its routes exist only inside a project space: `/admin/spaces/prj_<id>/workbench/search`, `…/compose` and `…/records` (`parseBrowserPath` in `packages/admin/src/browserRoutes.ts`). Management runs in the `service` space, and `/admin/spaces/service/workbench/…` is deliberately refused. To get from Management to the Workbench, the user must first choose a project space.

The way to do that exists, but nothing names it:

- The sidebar's **Project spaces** link (`app.tsx`, the `Open` group) goes to `PICKER`, which is the **Indexes and sources** page (`/admin/spaces/service/manage/index-library`). There, below the selected index's details, `BrowserProjects` lists each project space with **Open Workbench** and **Manage** buttons. The word "Workbench" appears only on those buttons, far down the page.
- **Search and evidence** and **Review** open the same picker with the titles "Choose a project to search its folders" and "Choose a project to review changed files". Their buttons also say **Open Workbench**, but the sidebar labels do not say that they lead there.
- If no project space exists yet, the picker says "No project spaces yet. Use Indexes and sources to set up an index set." It offers no button to create one, so the path ends there.

`airk workbench --web` opens the browser Workbench directly, and **AIRK: Open Workbench** opens it in VS Code. Neither helps a user who starts in browser Management.

## Proposed fix

1. **Add a Workbench entry to the sidebar.** Put it at the top of the **Open** group, with the Workbench icon. On click:
   - with one project space, open that project's Workbench (`/admin/spaces/<project>/workbench/search`);
   - with several, open the last one this browser used, falling back to the picker;
   - with none, open the picker.
2. **Give the picker a Workbench purpose.** Title it "Choose a project to open in Workbench". When no project space exists, explain in one sentence what a project space is and offer a button that starts creating one from the user's indexes, rather than pointing at another page.
3. **Rename or merge "Project spaces".** Once the Workbench entry exists, "Project spaces" either moves under **Manage** as the place to create and edit project spaces, or is removed, so that the sidebar does not offer two vague routes to the same picker.
4. **Add Workbench to the title bar** next to "AIRK Management", so that the link to the other surface is always in the same place.
5. **Link from an index to its Workbench.** On **Indexes and sources**, the selected index's tabs get an **Open in Workbench** action for the project spaces that include it.
6. **Check the reverse path.** Confirm that every Workbench screen links back to Management, in the browser and in VS Code.

These changes affect only browser Management navigation (`packages/admin/src/app.tsx`, `BrowserProjects.tsx`, `browserRoutes.ts`) and its help text. The VS Code Management view already has **AIRK: Open Workbench**; check that its sidebar matches after the change.

## Tests

- An Admin DOM test, for zero, one and two project spaces: the sidebar shows Workbench, and clicking it reaches the picker or the right `/workbench/search` route.
- An Admin DOM test that every Management page, including Help, shows the Workbench entry.
- A test that the empty picker offers the create action and no dead-end text.
- A screenshot gallery of the changed sidebar and title bar, for owner approval before implementation, under the [owner approves every screen](../../campaigns/workbench-v2/ui-fix-inventory.md) practice.

## Evidence still needed

On the laptop, open **Project spaces** and note whether munarium appears with an **Open Workbench** button, or whether the page says "No project spaces yet". The answer shows whether the user also hit the empty-picker dead end.
