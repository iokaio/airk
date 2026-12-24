# One source for navigation, help links and page labels

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

Many defects in the other 1.9.1 notes have one root: each surface keeps its own hand-written list of pages and its own label for each one, and the lists have drifted apart. This note covers the navigation catalogs, help links and the general rule for page and control labels. Related problems are covered elsewhere:

- Names for projects, index sets and the window's folder selection: [project-spaces-and-terminology-fix.md](project-spaces-and-terminology-fix.md). The catalog below must use the words that note chooses.
- Agent lists: [agent-discovery-fix.md](agent-discovery-fix.md).
- The browser Workbench rail: [browser-workbench-navigation-fix.md](browser-workbench-navigation-fix.md); this note supplies the shared catalog that note's fix should build on.
- Generic error wording and `project_capacity_busy`: [action-feedback-and-errors-fix.md](action-feedback-and-errors-fix.md).
- "AIRK Admin" versus "AIRK Management" in the installer and commands: [installer-first-run-fix.md](installer-first-run-fix.md) and [vscode-entry-points-fix.md](vscode-entry-points-fix.md).

## What the user sees

- The same page has different names in different places: "Jobs and logs" and "Activity"; "Search" and "Search and evidence"; "Workspace switching" and "Workspaces"; "Local scoring status" and "Local model"; "Agent settings", "Policy settings" and "Agent policy settings".
- The same rail entry goes to different places: Workbench **Workspaces** opens the window-scope screen in VS Code but the project overview in the browser. **Query records** opens record *settings* in VS Code but the record *browser* in the browser.
- Messages name pages by labels that the current host does not use, for example "Refresh Workspace switching." in VS Code (`management/impact/impact.ts:456`), where the screen is "Workspaces", and "Browser Admin" on a browser page (`BrowserImpact.tsx:250`).
- In the browser, a Help guide cannot be linked or bookmarked; "Open the setup guide" opens the Help home.

## Causes

### Navigation catalogs

These are separate hand-written lists, each a partial view of the same set of pages:

| List | Where | What it holds |
| --- | --- | --- |
| `MAIN_DESTINATIONS` | `packages/ui/src/navigation.ts:3-15` | 11 browser Management destinations, titles "Indexes", "Activity", "Service" |
| `PAGES`, `servicePages` | `packages/admin/src/app.tsx:38-58` | 12 + 3 page labels: "Indexes and sources", "Jobs and logs", "Service and recovery", "Workspace switching"; the sidebar overrides `MAIN_DESTINATIONS` titles with these (`app.tsx:387-389`) and adds "Search and evidence" |
| `MANAGE_VIEWS` | `packages/admin/src/browserRoutes.ts:6-9` | 14 routable views |
| `PAGES` (Rust) | `crates/airkctl/src/admin.rs:14-28` | 13 pages `airk open --page` accepts; no `agent-settings` |
| `ADMIN_PAGES` | `packages/vscode/src/explorerContracts.ts:362` | 11 pages VS Code may open in the browser; no `records`, `scoring` or `agent-settings` |
| `MANAGEMENT_SCREENS` | `packages/vscode/src/management/contracts.ts:13-21` | 7 VS Code Management screens; "Workspaces" |
| `COMMANDS` | `packages/vscode/src/management/index.ts:10-20` | command → screen; `open` → `indexes` |
| rail groups | `packages/vscode/src/management/webview.ts:175-193` | Manage / Settings, plus Back to Workbench and Help |
| `WORKBENCH_NAVIGATION` | `packages/ui/src/workbench/shell.ts:4-10` | 19 Workbench destinations in 5 groups |
| `projectPageDestinations`, `projectManagementPages`, `projectDestinationPath` | `packages/admin/src/browserProjectNavigation.ts:6-34` | 13 browser Workbench destinations and their routes |
| `commandScreens` | `packages/vscode/src/editorWebview/editorShell.tsx:73-76` | Workbench destination → VS Code Management screen |
| `presentLoading` destinations | `editorShell.tsx:549` | 3 destinations while loading |
| `EVIDENCE_TOOLS` | `packages/ui/src/navigation.ts:28-33` | guided evidence entries; the browser sidebar's **Review** entry uses it to pick its first route (`app.tsx:399`) |

Because nothing ties them together, each host maps the same destination by hand, and the mappings disagree:

| Destination | VS Code | Browser |
| --- | --- | --- |
| Workspaces | window-scope screen (`commandScreens`) | Project overview (`projectDestinationPath`, `browserProjectNavigation.ts:29`) |
| Query records | Record settings (`commandScreens`) | record browser (`browserProjectNavigation.ts:30`) |
| Local model | Local scoring status | Workbench search `#local-scoring` (`browserProjectNavigation.ts:23`) |
| Policy settings | Agents screen | project `agent-settings`, titled "Policy settings" |

### Help links

There is no host-aware help link builder.
- `evidenceToolsPresentation` builds `#help?guide=…` (`navigation.ts:43`). It is used only by `packages/admin/test/browserEvidenceRoutes.test.mjs`. The same pattern in `app.tsx:88` is inside the unreachable `SearchWorkspace`. AGY-UI-05 is right that these are legacy hash links; in 1.9.0 no user reaches them.
- The live problem is in the browser: Help reads its guide from `history.state` (`app.tsx:104`, `317-323`), and `main.tsx:28-38` strips every query and most hashes on load. A guide therefore cannot be linked, bookmarked or reloaded. `indexLibrary.tsx:424` links to the Help home for this reason, and `usage.tsx:233` likewise. VS Code passes callbacks (`onSetupGuide`, `open-guides`) instead.

## Proposed fix

1. **One navigation catalog.** Add `packages/ui/src/destinations.ts` (or a generated contract, if the owner wants the Rust CLI to share it) holding, for every destination: a stable id, the one user label, its group, its icon, and per-host targets (browser route, VS Code Management screen or command, CLI `--page` name, or "not available on this host" with a reason). Derive from it:
   - the browser Management sidebar and `PAGES` labels;
   - `MANAGE_VIEWS` and the Rust `PAGES` (by a generated list or a test that compares them);
   - VS Code `MANAGEMENT_SCREENS`, `COMMANDS`, the rail groups and `ADMIN_PAGES`;
   - `WORKBENCH_NAVIGATION`, `projectPageDestinations`/`projectDestinationPath` and `commandScreens`.
   Each host filters the catalog; it never renames. A destination that means different things on two hosts (Workspaces, Query records) is split into two ids with two labels.
   Do this as a mechanical refactor first (same labels, same targets), then change labels in a separate commit.
2. **Page names in messages come from the catalog.** Any text that tells the user to open a page ("Refresh Workspace switching", "Turn it on in Agent settings", "open AIRK Management and choose …") takes the label from the catalog for the current host, through a small helper (`pageName(id, host)`), instead of a literal.
3. **One help link builder.** Add `helpLink(guide?: string)` to the host adapter: the browser returns `/admin/spaces/<space>/manage/help?guide=<id>`, VS Code returns a message that opens the Help editor at that guide. Make `main.tsx` keep `?guide=` on help routes (see [browser-management-pages-fix.md](browser-management-pages-fix.md) section 6). Replace every `#help?guide=` literal and the guide-less links in `indexLibrary.tsx:424` and `usage.tsx:233`. Delete `evidenceToolsPresentation` with the dead `SearchWorkspace` code, after the clean-compile check.
4. **General wording rules** for labels in all three surfaces, recorded in `packages/ui/README.md` and applied when labels move to the catalog:
   - a control names the action it performs ("Stop the service…", not "Review restart" for a stop);
   - a link names the page it opens, using that page's catalog label;
   - a button that only shows instructions says so ("How to …");
   - one label per destination, the same in rails, breadcrumbs, page titles and Help.
5. **Guard against drift.** Add a test that every label shown in a rail or sidebar comes from the catalog, and a test that the Rust and TypeScript page lists agree.

## Tests

- A unit test that derives each host's navigation from the catalog and compares it with an independent, hand-written expected table (not generated from the catalog, per AGENTS.md).
- A test that `crates/airkctl` `PAGES` and `MANAGE_VIEWS` list the same browser pages, with a documented exclusion list.
- A DOM test on each host that page names in messages match the catalog label for that host.
- Help link tests: on a direct browser load of a guide URL the guide opens; in VS Code the message opens the Help editor at that guide.

## Owner decisions

1. Whether the navigation catalog is TypeScript only, or generated from a Rust contract so that `airk open --page` shares it.
2. The one label for each destination that has several today (Jobs and logs, Workspaces, Local scoring, Agent settings).

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| grok-020 | Grok | major | Seven hand-written destination lists with drifting labels |
| AGY-UI-05 | Antigravity | minor | Help links built as legacy hash links |