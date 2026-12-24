# Show setup readiness on every surface and guide the first run

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

**Owner decision, 13 December 2026, from the simplification review ([README](README.md#owner-choices-between-this-plan-and-the-simplification-proposal-13-december-2026)):** Choice 8: Terminal Actions entries that cannot act yet stay listed with a reason (item #1's rule). S-165 is rejected; S-164's grouping still applies. Where this overrides the plan below, the decision wins.

## What the user sees

AIRK has no single record of what is set up. Each screen finds a missing prerequisite only when the user acts, and usually reports it somewhere else, in other words, or not at all:

- **VS Code Management** opens on every page whatever the state. When the workspace is untrusted, native execution is off or the service is not ready, Indexes and Jobs show "Indexes are unavailable" or "Jobs are unavailable" with "Check the local service to read this page." and a **Check again** button. The real reason is computed and then never shown.
- **VS Code Workbench** opens in every state. Its header says "Select a workspace" with a **Switch project** button. The first search then fails with "Choose a search scope for the active workspace." or a generic notice. Nothing names the missing step.
- **Browser Management Overview** shows the service panel, an index table ("No registered indexes" with **Open Indexes and sources**), "Add an index to follow its activity." and a worker check. It says nothing about project spaces, agents, sign-in, vectors or the Workbench, and gives no next step.
- **The terminal Workbench** prints "No projects are available. Configure a project and its indexed scope first." and F10 ([project-spaces-and-terminology-fix.md](project-spaces-and-terminology-fix.md)).
- **The VS Code walkthrough** ticks steps when a command is run, not when the step is done ([vscode-entry-points-fix.md](vscode-entry-points-fix.md)).
- **Agents connected with "Connect Coding Agent…"** get `scope_required` on every unscoped read until the user saves a folder default with `airk scope default`. Only `packages/vscode/README.md:111` says so.
- **Copilot Chat** sees no AIRK server by default. The provider stays empty until the user runs **VS Code / Copilot MCP Controls** and picks "Make AIRK available to Copilot". Nothing in the UI says so.
- **"Index this folder"** in the VS Code Workbench opens Management on the Indexes list with nothing filled in ([search-consistency-fix.md](search-consistency-fix.md)).

## Causes

### No shared readiness record

Every fact needed for a checklist is already read somewhere, but each screen reads its own subset:

| Screen | What it checks | File |
| --- | --- | --- |
| VS Code status bar and notifications | service state only (`AirkctlState`) | `serviceExtension.ts:185-208`, `airkctl/status/guidance.ts:29-50` |
| VS Code Management | trust, native execution, service | `management/panel.ts:477-488` |
| VS Code Workbench | window scope and indexes, at search time | `workbench/panel.ts:208-233` |
| Activity Bar launcher | service state, only if `open()` throws | `workbench/index.ts:144-209` |
| Automatic installer | trust, native execution, platform, one at a time | `airkctl/bootstrap/controller.ts`, `serviceExtension.ts:103-110` |
| Browser Overview | service health and the index list | `packages/admin/src/overview.tsx:115-180` |
| Browser project picker | project list | `packages/admin/src/BrowserProjects.tsx:38-66` |
| Terminal picker | project list | `crates/airkctl/src/cli/workbench/chat/live/project.rs:127-160` |

### VS Code Management computes the reason and drops it

`ManagementController.read()` (`management/panel.ts:485-487`) sets `state.error` to "Native management requires a trusted workspace, enabled native execution and a ready AIRK Service. …" and also sends `state.ready` with the three separate facts. `showPage()` in `editorWebview/management.tsx:232-295` never renders either. Indexes and Jobs fall through to the generic `EmptyState` at lines 289-293. The only `state.error` render is in the focused-index view (line 353), and it shows a fixed sentence about the window selection, not the error.

### VS Code Workbench never reports the state it opens in

`WorkbenchSearchPanel.open()` (`workbench/panel.ts:121-128`) creates the webview and sends state without reading service or scope readiness. It throws only when the panel is disposed. So `launcherRecovery()` (`workbench/index.ts:144-181`), which already has a good sentence and button for each state, is in practice never reached (see [vscode-entry-points-fix.md](vscode-entry-points-fix.md)). The scope message appears only after a search, at `panel.ts:229-231`.

### Browser Overview has no setup role

`Overview` (`overview.tsx:115-180`) renders three panels from `indexes.list` and `indexes.progress`. It does not read projects, agents, scoring or scope defaults.

### Agent scope default is a hidden step

`airk agents connect` writes the endpoint URL only (walkthrough text, `package.json:179`; `connectAgent` in `serviceExtension.ts:494-517`). A static search of `crates/airkctl/src/agents/` found no scope-default write. Unscoped reads then return `scope_required` (`crates/airk-core/src/service_http.rs:237`). `README.md:53` and `packages/vscode/README.md:111` document the rule. No screen offers to save a default after connecting.

### Copilot registration has four silent gates

`provideDefinitions()` (`serviceExtension.ts:520-535`) returns an empty list unless all of these hold: the workspace is trusted; `airk.mcp.registrationEnabled` is on (default true); the workspace state key `airk.vscodeMcp.provide` equals the current install ID; and the service is ready. The third is set only by `manageVscodeMcp()` (lines 536-548), so a default install never offers AIRK to Copilot. A reinstall changes the install ID and silently turns the choice off. The quick pick does not check or report the other gates afterwards.

### The installer bootstrap stops at the first missing prerequisite

The admission at `serviceExtension.ts:104-110` reports trust, native execution and platform, and `InstallerBootstrap` refuses on the first one that fails. The user fixes one, retries, and meets the next.

## Proposed fix

### 1. One readiness model

Define one checklist with these rows. Each row has a state: **done**, **in progress**, **needed**, **cannot check here** or **not needed**. Each row also has one sentence and one action. Steps marked optional never block search.

| # | Row text | Done when | How AIRK detects it | Action when needed |
| --- | --- | --- | --- | --- |
| R1 | AIRK Service is installed | a verified, compatible install exists | VS Code: `AirkctlState.kind` is not `not_installed`, `unverified` or `incompatible` (`airkctl/states.ts`). Terminal: the install pointer. Browser: implied, since the page loaded. | **Install AIRK Service** (VS Code), or the installation instructions |
| R2 | AIRK Service is running | the service answers | `service.health`; VS Code kinds `stopped` and `refused`; browser gate `service-unreachable` (`app.tsx`) | **Start service**, or `airk service start` with a copy button |
| R3 | This workspace is trusted (VS Code only) | `vscode.workspace.isTrusted` | host | **Manage Workspace Trust** |
| R4 | Native execution is on (VS Code only) | `airk.runtime.nativeExecution` | `nativeExecutionAllowed()` (`serviceExtension.ts:35-37`) | **Enable Native Execution** |
| R5 | A folder is indexed | at least one live index | `catalog.page` kind `indexes`, or `indexes.list` | **Add a folder**: Indexes and sources › Add a folder. In VS Code, prefilled with the open workspace folder. |
| R6 | Text search is ready | the index has a published text view | `indexes.status` readiness (`indexStatus.ts`) | progress line, "Reading files 312 of 1,040"; **View progress** |
| R7 | Meaning-based search is ready (optional) | vectors built | `indexes.status` semantic readiness; `indexes.progress` | progress line only; search is never blocked on it |
| R8 | The folder belongs to a project that Workbench and agents can search | a project (index set) contains the index | `catalog.page` kind `projects` and `memberships`. VS Code also needs the window scope: `windowScope.readRoute()` states `scope`, `workspace`, `cleared`, `not_readable`, `failed` (`windowScope.ts:743-802`). | Since 1.8.34 setup creates the set, so this is normally done. Otherwise **Make this folder searchable** (the existing Make readable operation). In VS Code, **Choose folders for this window**. |
| R9 | An agent is installed and signed in (optional for search) | at least one agent found and signed in | `workbench.client_inventory`; sign-in from the client capability `status_label` | per agent: "Not found", or "Sign in: run `claude auth login`" with a copy button |
| R10 | Your agent can reach AIRK (optional) | agent connected, and a scope default saved | `airk agents list` entries (`agents.tsx`); `scope.defaults` for the folder. For Copilot: the effective result of the four gates in `provideDefinitions()`. | **Connect <agent>** then **Save this folder as the default scope**; for Copilot, **Make AIRK available to Copilot in this window** |
| R11 | Browser chat helper is running (browser only, for agent chat) | a helper session exists | `workbench.capabilities` refusal `workbench_helper_unavailable` (`composerApi.ts`) | the exact `airk workbench --web --project <id>` command with a copy button |
| R12 | Local scoring model is verified (optional) | verified | `workbench.scoring_status` | status line only; search runs in ordinary order without it |

**Where the rows come from.**

- **The 1.9.1 version.** Compose the rows in one shared module, `packages/ui/src/setupReadiness.ts`, from reads that already exist: `service.health`, `indexes.list`, `indexes.status`, `catalog.page` (projects), `workbench.client_inventory`, `workbench.capabilities`, `workbench.scoring_status` and `scope.defaults`. The VS Code host adds R3, R4, the window scope and the Copilot gates. The terminal adds the rows it can read over native control.
- **Later: a service read.** A single service operation, for example `setup.readiness`, returning the rows is the better owner. It is a new operation and wire shape, so it needs a recorded contract decision and a generated TypeScript type before it is built (see Owner decisions).

**One shared presentation.** `packages/ui/src/setupChecklist.ts` renders the rows, the same words and the same order, for every host. Each host supplies its own action handlers. The browser cannot install or trust, so it shows those rows as "cannot check here" with the terminal command. Row text and action labels are written once, in that module.

### 2. Gating rules

A control that needs an unmet row stays visible and is disabled, with one line beneath it: the row's sentence and its action as a link. It is never hidden, and its error is never shown only at the top of the page.

| Control | Needs | Disabled text and link |
| --- | --- | --- |
| VS Code status bar item | R1–R4 | text shows the first unmet row; click runs its action ([vscode-entry-points-fix.md](vscode-entry-points-fix.md)) |
| VS Code Management pages (except Service and recovery, Help) | R1–R4 | banner with the first unmet row and its button, in place of "…are unavailable" |
| Workbench search box, project tree, Evidence desk | R2, R5, R6, R8 (and window scope in VS Code) | "Add a folder first", "Text indexing is still running: 312 of 1,040 files", "Choose folders for this window" |
| Inspect passage, Add to context, Open file | the above, plus a current result | error inside the result card ([add-to-context-fix.md](add-to-context-fix.md), [inspect-passage-fix.md](inspect-passage-fix.md)) |
| Workbench search results while vectors build | R7 | never blocked; one line: "Meaning-based search improves when vector building finishes." ([search-notices-collapse-fix.md](search-notices-collapse-fix.md)) |
| Agent menu, Preview, Send | R9, R11 in the browser | first unmet item under the buttons; the browser shows the helper command |
| Browser "Open Workbench" and the new sidebar Workbench entry | R5, R8 | "Add a folder first" with **Add a folder** |
| Connect Coding Agent… and the Agents page Connect buttons | R1–R4, a local folder | the row sentence; after success, offer **Save this folder as the default scope** |
| Local scoring settings | R12 | status line only; never blocks search |

### 3. A guided first run, the same on every surface

**What the checklist looks like.** Show it as a "Set up AIRK" panel with rows R1–R10 (R11 and R12 only where they apply). Each row shows its state and one button. When R1–R8 are done and an agent is ready, it collapses to one line, "AIRK is set up", with **Show setup**.

**Where it appears.**

| Surface | Placement |
| --- | --- |
| Browser Management | top of **Overview** (`overview.tsx`). `airk open` with no page, and the installer's finish action, land on Overview while any of R5–R8 is unmet ([installer-first-run-fix.md](installer-first-run-fix.md)). |
| VS Code Management | a new **Overview** screen with the same panel. **AIRK: Open Management** opens it ([management-workbench-navigation-fix.md](management-workbench-navigation-fix.md)). |
| VS Code side bar | the AIRK Activity Bar view lists the rows instead of auto-opening an editor ([vscode-entry-points-fix.md](vscode-entry-points-fix.md)) |
| VS Code walkthrough | steps reuse the rows and complete on context keys set from the readiness result, replacing the command-based completion events ([vscode-entry-points-fix.md](vscode-entry-points-fix.md)) |
| Workbench, browser and VS Code | while R5 or R8 is unmet, the empty Search state shows the panel in place of the search form; after that, a one-line banner names any later unmet row |
| Terminal | the empty project picker and `airk workbench` print the unmet rows as text, each with its command ([project-spaces-and-terminology-fix.md](project-spaces-and-terminology-fix.md)) |

**Implementation order.**

1. `packages/ui/src/setupReadiness.ts` (row model and composition) and `setupChecklist.ts` (rendering), with unit tests.
2. **Browser Overview.** Render the panel at the top of `overview.tsx` with the reads above. Add an **Open Workbench** button when a project exists, using the rule in [management-workbench-navigation-fix.md](management-workbench-navigation-fix.md).
3. **VS Code Management.** Render a banner from `state.ready` in `showPage()` for every screen except Service and recovery and Help. Reuse the sentences and commands from `launcherRecovery()` (move them into the shared module so they exist once). Replace the `EmptyState` text at `management.tsx:291-293` with the named reason. Add the Overview screen.
4. **VS Code Workbench.** Add a `readiness` field to `SearchState`, filled in `WorkbenchSearchPanel.send()` from the airkctl state, trust, the window scope route and the index count. Render it in the Shell notice slot. Disable the search box and composer with the row sentence until R1–R5 and the scope are met.
5. **Installer bootstrap.** Make the admission return every unmet prerequisite at once, and show them as the checklist rows instead of stopping at the first (`airkctl/bootstrap/controller.ts`).
6. **Scope default.** After a successful **Connect Coding Agent…**, when no default covers the folder, offer **Save this folder as the default scope**. It opens Workspaces (VS Code) or Workspace switching (browser) with the folder filled in. When a Workbench or Management read returns `scope_required`, show the same button.
7. **Copilot.** In Management › Agents, show "GitHub Copilot in this window: On / Off" with a switch that calls `manageVscodeMcp`, and list any other unmet gate: untrusted workspace, `airk.mcp.registrationEnabled` off, or the service not ready. After the quick pick, re-read the effective result and say what Copilot can now see. Reword the `airk.mcp.registrationEnabled` description so that it names the per-window choice.
8. **"Index this folder".** The checklist's **Add a folder** action for VS Code reuses the fix in [search-consistency-fix.md](search-consistency-fix.md): pass `openIndexing` from `registerWorkbenchVscode()`, so Management opens on Add a folder with the root filled in (IndexLibrary already accepts a `root` parameter, `indexLibrary.tsx:2429`), and offer the workspace folder itself before its subfolders.
9. **Workspaces empty state.** On the VS Code Workspaces screen, "No indexes are available yet" (`workspaceDefaults.tsx:102`) gets an **Add a folder** button.

## Tests

- Unit tests for `setupReadiness.ts`: given fixture read results for a fresh install, a stopped service, an untrusted window, one index still building, one index without a set, and a fully ready install, each row has the expected state and action. Expected values are written by hand, not generated from the module.
- A VS Code Management DOM test for each of: untrusted workspace, native execution off, service not installed, service stopped. Each page shows the banner with the matching button; Service and recovery and Help still load.
- A VS Code Workbench panel test: opening in each of those states renders the readiness notice and disables the search box with the row sentence.
- An Admin DOM test of Overview for zero indexes, one index building, one ready index and project, and one ready project with no agent. The checklist rows and buttons match.
- An extension test: after **Connect Coding Agent…** succeeds with no scope default, the follow-up offer appears; choosing it opens Workspaces with the folder filled in.
- An extension test of the Copilot row for each of the four gates.
- A screenshot gallery of the checklist on each surface, for owner approval before implementation.

## Owner decisions

1. **Service read or client composition.** Approve composing the checklist in `packages/ui` for 1.9.1, with a recorded contract decision for a `setup.readiness` operation later. Or approve the operation now, which adds a wire shape to the 1.9.1 patch.
2. **Optional rows.** Confirm that search is never blocked on vectors (R7), agents (R9, R10) or scoring (R12).
3. **Scope default after connect.** Should connecting an agent save a folder default automatically when none exists, or only offer to? The proposal offers.
4. **Copilot default.** Should AIRK be offered to Copilot by default in a trusted window, with the per-window choice as an opt-out? That changes the U110 opt-in decision, so the proposal keeps the opt-in and only makes it visible.

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| OPUS-047 | Opus | blocker | No surface computes or shows overall readiness; each screen finds a missing prerequisite only when the user acts |
| grok-047 | Grok | blocker | No shared setup checklist; walkthrough, Overview, status bar and installer each mention a subset |
| AGY-VS-03 | Antigravity | blocker | VS Code Management computes the reason it cannot connect and never renders it |
| grok-011 | Grok | blocker | Unscoped MCP reads return `scope_required` until a folder default is saved; nothing prompts for it |
| fable-VMG-01 | Fable | major | Management pages show "…are unavailable" without naming trust, native execution or service |
| fable-VWB-11 | Fable | major | VS Code Workbench opens in every state and names no missing prerequisite |
| fable-BMG-06 | Fable | major | Browser Overview has no next step, project, agent or Workbench information |
| OPUS-037 | Opus | major | Overview says nothing about project spaces, agents, scoring or vectors and has no Workbench link |
| grok-031 | Grok | major | Overview should be the first-run hub with Add a folder or Open Workbench |
| fable-VSX-06 | Fable | major | Copilot sees no AIRK server until a hidden per-window choice is made; reinstall clears it |
| grok-041 | Grok | major | No in-UI explanation when Copilot cannot see AIRK |
| ASTRA-038 | Astra | major | The Copilot quick pick can succeed while the provider still returns nothing |
| SOL-024 | Sol | major | Per-window Copilot opt-in stays invisible when another gate blocks it |
| grok-013 | Grok | minor | VS Code Management empty state says "Check the local service" instead of the real gate |
| AGY-IN-06 | Antigravity | minor | The automatic installer refuses one prerequisite at a time with no combined checklist |
| fable-VMG-06 | Fable | minor | Workspaces empty state has no link to add a folder |
