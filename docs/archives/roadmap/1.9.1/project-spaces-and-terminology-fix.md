# One name for a project, and no dead ends before the first one

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

## What the user sees

### One object, six names

The catalog object that groups indexes, and that the Workbench and agents search, has a different name on almost every screen:

| Name | Where |
| --- | --- |
| "Project space" | the browser picker ("Project spaces", "Choose a project space") |
| "index set" | Indexes and sources ("Index sets", "Create an index set", "Index set · <name>"); the browser Workbench "Read scope" menu ("Entire index set"); the VS Code Explorer ("not readable: no index set") |
| "project" | the Workbench rail and header ("Switch project", "Project picker"); the terminal ("No projects are available") |
| "workspace" | the Workbench breadcrumb ("Workspace / <name>"); "Switch workspace" in the browser Workbench; "Select a workspace"; "Unnamed workspace" for an unnamed set |
| "Workspace switching" | the browser page, which holds only saved folder defaults |
| "Workspaces" | the VS Code Management screen that chooses this window's folders |
| "search scope", "Read scope" | VS Code ("Search scope out of date — reselect.") and the browser Workbench |

One sentence uses two of them: "No project spaces yet. Use Indexes and sources to set up an index set."

### "Make readable" looks like a required second step

After **Add folder** the result reads "Folder added" and "<name> was added. Follow indexing in Jobs and logs.", with **Check original request**, **Check index library**, **View index details** and **Open Jobs and logs**. Nothing says the folder can now be searched, or where.

Every index's Overview tab has a section headed "Make readable". For a normal index it says "It belongs to 1 index set, so it is readable." The project picker at the top of the same page still says "No project spaces yet…" after the folder is added. The user reasonably concludes that the folder is not searchable until they find and press **Make readable**.

### The picker does not refresh

On Indexes and sources the project picker sits above the index library. Adding a folder, or creating an index set in the panel below, does not update it. It keeps showing the list it read when the page loaded, and offers **Reload projects** only after an error.

### Dead ends with no project

- **Browser picker, empty:** "No project spaces yet. Use Indexes and sources to set up an index set." The page already is Indexes and sources, and there is no button.
- **Browser project page with no readable index:** "This project is unindexed." with **Open Index Library** and **Refresh project**, but no sentence about what to do or how long it takes.
- **Terminal, `airk workbench`, no projects:**

  ```
  No projects are available. Configure a project and its indexed scope first. If the service is stopped, run airk service start.
  F10 exits.
  ```

  The service has just answered, so the start hint does not apply. The picker accepts only a project number, `next` or F10. No command or page is named.
- **Terminal, project with no default indexes:** "This project has no default read indexes. Configure its indexed scope or select an index with --index.", then exit.

### Smaller wording problems

- The browser page "Workspace switching" switches nothing; it edits saved folder defaults.
- The Workbench option "Choose a workspace folder to check for missing indexes." does not say what a workspace folder is in a browser. Choosing one clears the current results.
- **Review setup** on Add a folder is disabled with only "Check the index library before reviewing setup." That text covers one of several missing inputs.

## Causes

### Terminology

- There is no shared label source. Each string is written in place:
  - `BrowserProjects.tsx:8-15` and `:64`;
  - `indexLibrary.tsx` (about 40 "index set" strings, for example lines 1250-1261, 1396, 2332-2347, 2528-2547);
  - `WorkbenchSearchScreen.tsx:372-384`;
  - `BrowserWorkbench.tsx:400` and `BrowserProjectPage.tsx:196`, `:205`, `:211`;
  - `projectSpace.ts:51` and `:78` ("Unnamed workspace");
  - `packages/ui/src/workbench/shell.ts:5-8` and `:87`;
  - `editorShell.tsx:512-514` and `:548-556`;
  - `management/contracts.ts:17`;
  - `windowScope.ts:42`;
  - `explorerStatus.ts:190`;
  - `app.tsx:57`;
  - `chat/live/project.rs:130`.
- The architecture glossary defines **index set** as "a named selection of indexes" (`docs/architecture/airk-architecture.md:23-24`). It does not give a user-facing term.

### "Make readable" is not needed for new folders

Three auditors (COP-B03, AGY-BM-07, and AGY-BM-03 in part) say a new folder cannot be searched until **Make readable** creates a set. **That is wrong for folders added through setup.**

- The service applies setup with `complete_index_setup_with_index_set()`. That creates an index set named after the index in the same transaction (`crates/airk-catalog-control/src/catalog_index_setup_control.rs:194-201`; `crates/airk-store/src/service/registry/catalog/setup.rs:630-647`; release 1.8.34, U103; `docs/product/setup/admin-pages.md`).
- **Make readable** (`indexLibrary.tsx:1518-1855`) exists for indexes that belong to no set. In 1.9, the only production caller of the plain `complete_index_setup()` is the installer's rebuild path (`crates/airk-installer/src/runtime_install/activation/rebuild.rs:1115`). Whether indexes rebuilt there keep their earlier sets is unconfirmed.

What is true is that the UI never says the new folder is searchable:

- `ApplySetup`'s success text (`indexLibrary.tsx:936-937`) points only at Jobs and logs.
- The action row (lines 975-980) has no Workbench link.
- The "Make readable" section is always shown (lines 2346-2353), even when its only content is "…so it is readable."
- The stale picker (next cause) keeps saying no project exists.

### The picker is a sibling with its own state

`app.tsx:448-450` renders `<BrowserProjects />` above `<IndexLibrary …>` with no shared state. `BrowserProjects` (`BrowserProjects.tsx:38-53`) reads `listProjects` once on mount, and again only through its private `reload` counter, which only the error branch exposes (line 59). `IndexLibrary`'s `onChanged`/`refresh` never reaches it.

### Empty states with no action

- **Browser picker:** `BrowserProjects.tsx:64` is plain text.
- **Terminal:**
  - `project_list()` (`crates/airkctl/src/cli/workbench/chat/live/project.rs:127-135`) always appends `service_start_hint()` ("If the service is stopped, run airk service start.", `live.rs:2920-2922`), even though `select()` has just read a catalog page.
  - `select()` (lines 81-123) handles only quit, typing, arrows, Enter on a row, paging and F2 with a number or `next`.
  - `live.rs:358-362` returns an error for a project with no default indexes.
- **The `--for-folder` flag:** OPUS-043 suggests `airk open --page index-library --for-folder <folder>`, but that flag is accepted and ignored (`_for_folder` in `crates/airkctl/src/cli.rs:305-307`), so the folder would be dropped silently.

### Other

- **"Workspace switching":** the title comes from `app.tsx:57`.
- **Choose workspace folder:** `chooseWorkspace()` in `WorkbenchSearchScreen.tsx:282-290` clears results.
- **Review setup:** its disabled hint is computed only for a missing catalog revision (`indexLibrary.tsx:1169-1173`).

## Proposed fix

### 1. Choose the words once

Proposed user vocabulary, for owner approval:

| Term | Meaning | Replaces |
| --- | --- | --- |
| **folder** | a folder on disk the user adds | (unchanged) |
| **index** | AIRK's searchable copy of a folder; the Indexes and sources page | (unchanged) |
| **project** | a named group of indexes that the Workbench and agents search; created automatically for each new folder | index set, project space, workspace (for the catalog object) |
| **this window's folders** | the VS Code window scope | Workspaces, search scope, Read scope |
| **folder default** | the scope an agent uses for a folder when its call names none | Workspace switching |

Record the terms in the glossary in `docs/architecture/airk-architecture.md`, next to the technical term "index set", which stays in technical details, JSON, CLI flags and IDs.

Put the user strings in one module, `packages/ui/src/terms.ts`, used by `packages/admin`, `packages/ui` and `packages/vscode`. The terminal uses the same words in `project.rs` and `live.rs`.

### 2. Sweep the strings

Rename user-visible labels only:

- Index sets → Projects; Create an index set → Create a project.
- Entire index set → All folders in this project.
- Switch workspace, Switch project and Project picker → **Switch project**.
- Breadcrumb "Workspace / <name>" → "Project / <name>".
- "Unnamed workspace" → "Unnamed project".
- Browser "Workspace switching" → **Folder defaults**, and fix the Agents page reference to "Workspaces".
- VS Code "Workspaces" → **This window's folders**.
- "Search scope out of date — reselect." → "This window's folders changed. Choose them again."
- Explorer "not readable: no index set" → "not in a project".

Internal IDs, routes, operation names and wire fields do not change.

### 3. Say where a new folder can be searched

- In `ApplySetup`, on a `ready` receipt, read the index's memberships (the catalog `memberships` page already used by `IndexDetail`).
- Change the result text to: "<name> was added to the project "<set name>". You can search it in the Workbench once text indexing finishes; meaning-based search improves when vectors finish."
- Add **Open in Workbench** (browser: `/admin/spaces/<prj>/workbench/search`; VS Code: the same handler as step 5 of [management-workbench-navigation-fix.md](management-workbench-navigation-fix.md)) and **Follow progress**.

### 4. Show "Make readable" only when it is needed

In `IndexDetail`, render the section only when `memberCount === 0`. Head it "Not in a project", with the button **Make this folder searchable**. When the index has sets, show one line under Overview instead: "Searchable in: <project names>". Keep the receipt buttons under Technical details unless an outcome is unknown. Rename the "Access" tab to "Projects".

### 5. Refresh the picker

- Lift the project list into the Indexes and sources page.
- Pass a `projectsChanged` callback from `IndexLibrary` to `BrowserProjects`, and call it from:
  - `ApplySetup` success;
  - set create, rename and delete;
  - Make readable success;
  - window focus.
- Show **Refresh** in every picker state, not only after an error.

### 6. Replace the dead ends

- **Browser empty picker:** "No projects yet. A project is created when you add a folder." with **Add a folder**, which switches the Indexes and sources view to `create`. With the navigation fix, the picker also moves to its own page ([management-workbench-navigation-fix.md](management-workbench-navigation-fix.md)).
- **Browser project with no readable index** (`BrowserProjectPage.tsx:137-160`): "This project has no searchable folder yet. Add a folder, then wait for text indexing to finish." with **Add a folder** and **Refresh project**. The search box stays disabled with that sentence ([setup-readiness-and-first-run.md](setup-readiness-and-first-run.md)). The finding is credited in [search-consistency-fix.md](search-consistency-fix.md); the wording is set here.
- **Terminal empty picker.** When the catalog read succeeded, print the readiness rows that apply:

  ```
  AIRK Service is running, but no folder has been added yet.
  Add one in the browser:  airk open --page index-library
  Or from this terminal:   airk library setup --root "<current directory>" --apply
  Then type refresh and press F2 to check again. F10 exits.
  ```

  - Show the service-start hint only when the read failed.
  - Accept `refresh` in the picker (beside `next`) to re-read the catalog. F5 is Preview elsewhere in the console (`terminal/keys.rs:209`), so it is not reused here.
  - Optionally bind a key that runs `airk open --page index-library` (see Owner decisions).
- **Terminal project with no default indexes:** name the project and give `airk open --project <id> --page index-library`, instead of only `--index`.
- **`--for-folder`:** either implement it (prefill Add a folder with the path, using the existing `root` route parameter) or remove it from the help. Do not print it in guidance until it works.

### 7. Related fixes in other notes

The "Workspace switching" page title and the **Review setup** hint are in [browser-management-pages-fix.md](browser-management-pages-fix.md). The "Choose a workspace folder" option is in [browser-workbench-navigation-fix.md](browser-workbench-navigation-fix.md). The unindexed-project notice is in [search-consistency-fix.md](search-consistency-fix.md). They should use the words chosen in step 1.

## Tests

- A terminology lint test: a list of banned user-visible strings ("index set", "project space", "Workspace switching", "Unnamed workspace", "Switch workspace") checked against rendered text in Admin and editor DOM tests and in terminal snapshot tests. JSON, technical details and IDs are excluded.
- An Admin DOM test: on an empty Indexes and sources page, add a folder (mocked receipt and membership); the picker shows the new project without a reload, and the result offers **Open in Workbench**.
- An Admin DOM test: an index with one set shows "Searchable in: <name>" and no Make readable button; an index with none shows **Make this folder searchable**.
- An Admin DOM test: the empty picker shows **Add a folder**, and clicking it opens the Add a folder view.
- A terminal snapshot test of `project_list()` with an empty catalog: no service-start hint, both setup commands shown. An input test that `refresh` plus F2 re-reads the catalog.
- A service test confirming that setup apply leaves the new index in exactly one set (already covered by `crates/airk-store/src/service/registry/catalog/setup/tests.rs:974`; reference it, do not duplicate). Separately, check whether the installer's rebuild path keeps sets, and record the answer.

## Owner decisions

1. **The user term. Decided by the owner, 13 December 2026: "project".** Every user-facing surface says "project" for this object; "project space", "index set", "workspace" (for this object) and "search scope" go. Internal identifiers do not change. Earlier options were "project" or "project space". Fable and Opus recommend "project"; Copilot recommends "project space". The word "workspace" should stay with VS Code's meaning.
2. **Terminal setup key. Decided by the owner, 13 December 2026 (coordinator's recommendation):** the empty terminal picker offers a key that opens browser Management on **Add a folder**, prefilled with the current folder, and also prints the equivalent commands for users without a browser.
3. **`--for-folder`. Decided with item 2:** implement it in 1.9.1, so `airk open --page index-library --for-folder <folder>` prefills Add a folder through the existing `root` route parameter. The terminal setup key uses it.

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| COP-B03 | Copilot | blocker | Folder added is reported but looks unsearchable until Make readable (the Make readable part is wrong; setup creates the set) |
| ASTRA-020 | Astra | blocker | A newly created project does not appear in the picker |
| ASTRA-013 | Astra | blocker | Empty terminal picker has no route to creating a project |
| SOL-038 | Sol | blocker | Terminal "No projects" suggests starting an already running service |
| AGY-BM-07 | Antigravity | major | Index sets versus project spaces; claims Make readable is required (wrong for new folders) |
| OPUS-033 | Opus | major | Folder-added result says nothing about searching it and has no Workbench link |
| OPUS-032 | Opus | major | Project space, index set, project and workspace all name one object |
| COP-M14 | Copilot | major | Several names for one project and scope journey |
| grok-038 | Grok | major | Three different empty-state names for the same setup chain |
| AGY-CLI-04 | Antigravity | major | Empty terminal catalog shows an irrelevant start hint and no setup command |
| COP-M02 | Copilot | major | Terminal has no setup action for an empty project or index scope |
| fable-TRM-01 | Fable | major | Terminal empty project list names no command |
| OPUS-043 | Opus | major | Terminal "No projects" and "no default read indexes" messages name no command or page |
| fable-BMG-07 | Fable | minor | Add folder result leads nowhere; browser index detail has no Open Workbench |
| fable-BMG-13 | Fable | minor | "Make readable" section and catalog jargon on every index |
| fable-BMG-08 | Fable | minor | Same object named project space, index set, project, workspace, search scope |
