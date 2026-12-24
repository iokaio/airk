# Give VS Code Management an Overview and the same navigation as the browser

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

**Owner decision, 13 December 2026, from the simplification review ([README](README.md#owner-choices-between-this-plan-and-the-simplification-proposal-13-december-2026)):** Choice 5: VS Code Management Agents shows connections and their actions; each agent's skills, recording and policy move to a per-agent settings page opened from its row. Where this overrides the plan below, the decision wins.

VS Code Management is the webview opened by **AIRK: Open Management** and its sibling commands (`packages/vscode/src/management/`, rendered by `packages/vscode/src/editorWebview/management.tsx`). It reuses most browser Management pages, so fixes in [browser-management-pages-fix.md](browser-management-pages-fix.md) apply here too. This note covers what is specific to VS Code.

Related problems covered elsewhere:
- Not-ready pages that hide the reason (the combined `state.error` that `showPage` never renders) and the Workspaces "This window" empty state: [setup-readiness-and-first-run.md](setup-readiness-and-first-run.md).
- **Open Workbench** from an index's details dropping the index ID: [management-workbench-navigation-fix.md](management-workbench-navigation-fix.md).
- The Impact **Changed files** task having no fallback when Git is unavailable: [evidence-desk-actions-fix.md](evidence-desk-actions-fix.md).
- The client menu and sign-in commands on **Agents**: [agent-discovery-fix.md](agent-discovery-fix.md).

## What the user sees

- **AIRK: Open Management** lands on **Indexes and sources**. There is no Overview.
- The rail groups (Manage, Settings) and labels ("Workspaces") differ from browser Management (Manage, Investigate, Open; "Workspace switching"). The rail always ends with **Back to Workbench** and **Help**; **Help** opens a separate "Help" editor.
- On **Agents**, "Check installed agents and sign-in", "Review connection", "Review repairs" and "Review disconnection" are disabled with no reason.
- When a page has saved observations, it ends with "Copy or save observations": eight buttons and a checklist. "Copy selected" with nothing ticked does nothing.
- **Agent policy settings** is a collapsed section at the bottom of **Agents**, below two other collapsed sections.
- The Workbench's **Open Management Impact** button opens a command named "AIRK: Review Changes and Agent Facts", which is not a Management screen.
- In the Workbench tree, "Check index status for <folder>" opens a focused Management view that shows readiness and an indexed-file count, but no job progress.
- While the Workbench connects, its rail shows only Search, Workspaces and Workbench Help.

## Causes

### No Overview

- `COMMANDS` maps `airk.management2.open` to `indexes`, the same screen as `airk.management2.indexes` (`management/index.ts:10-20`).
- `MANAGEMENT_SCREENS` (`management/contracts.ts:13-21`) has seven screens and no Overview. The rail groups are Manage (indexes, jobs, service, agents) and Settings (workspace, records, scoring) (`management/webview.ts:175-178`). Browser Management's groups are Manage, Investigate and Open (`admin/src/app.tsx:380-384`).

COP-N01 and fable-VMG-02 say browser Management starts on Overview. That is true only for VS Code's **Open AIRK Admin** (`serviceExtension.ts:560`, default `{ page: 'overview' }`). `airk open` and the Start-menu shortcut land on **Indexes and sources**, because `bookmark()` defaults to `index-library` (`crates/airkctl/src/admin.rs:44-46`). Neither surface has a reliable first page today.

### Help panel and rail

The rail always appends **Back to Workbench** and **Help** (`management/webview.ts:192-193`), outside `MANAGEMENT_SCREENS`. **Help** sends `open-guides`; `airk.management2.help` opens `WorkbenchHelpPanel`, a separate editor (`management/index.ts:31`, `helpPanel.ts`). Browser Management has Help in its own rail and no Workbench entry ([management-workbench-navigation-fix.md](management-workbench-navigation-fix.md)).

### Agents panel

**Check installed agents and sign-in** is disabled with `!editor.ready`, and the three review buttons with `!editor.ready || editor.pending || editor.needsCheck` (`admin/src/agents.tsx`, `AgentConnections`, around lines 494 and 506). No text says which condition applies.

### "Copy or save observations"

`management/webview.ts:77-91` renders a `<details>` with eight buttons: Copy all, Save all, Copy selected, Save selected, and the same four "as Markdown". It is hidden until the page has observations (`renderExport`, `119-121`), so it appears on most pages after the first read; fable-VMG-04's "every page" is slightly too strong. The click handler returns silently when a "selected" button is used with no row ticked (`140`). The export itself is required: AGENTS.md says copies and exports must keep all fields.

### Agent policy details

`AgentPolicy` is a `<details>` titled "Agent policy settings" that mounts `AgentSettings` only after first open (`editorWebview/management.tsx:224-229`), rendered after "Skills and permissions" (also collapsed) and Activity recording (`234-245`). It is shown only when the owner session is open (`245`).

### Workbench "Open Management Impact"

The Workbench tools row has **Open Management Impact** (`editorShell.tsx:335`), which runs `airk.management2.impact` ("AIRK: Review Changes and Agent Facts"), a Quick Pick flow in `management/impact/impact.ts`, not a Management screen. The same file tells the user to "Refresh Workspace switching." (`impact.ts:456`), the browser's name for a screen VS Code calls "Workspaces".

### Tree "Check index status"

`treeNode` renders a "Check index status for <label>" button (`packages/ui/src/workbench/shell.ts:57`) that opens the focused Management view. `FocusedIndex` shows a readiness label and "N indexed files" (`editorWebview/management.tsx:354-355`). It shows no job progress, so during a vector build it says nothing about the build. It offers **Review resume** whether or not indexing is paused (`336-340`), and for any error prints the fixed sentence "The window selection changed. Return to Workbench and select a folder again." (`353`).

### Loading shell

`presentLoading` (`editorShell.tsx:546-558`) shows "Connecting to the Workbench…" with three rail entries (Search, Workspaces, Workbench Help) until the panel is ready. If the connection never completes, the page stays in this state.

## Proposed fix

1. **Add an Overview screen.** Add `overview` to `MANAGEMENT_SCREENS` and make it the target of `airk.management2.open`. It hosts the setup readiness checklist defined in [setup-readiness-and-first-run.md](setup-readiness-and-first-run.md), the same component the browser Overview uses. Keep **AIRK: Manage Indexes and Sources** on `indexes`.
2. **Use one rail definition.** Build the VS Code rail and the browser sidebar from the shared catalog in [shared-catalogs-and-wording-fix.md](shared-catalogs-and-wording-fix.md): Overview first, Workbench and Help in the same place on both, the same labels. Keep the dedicated Help editor, but give the rail entry the same label and position as in the browser.
3. **Give disabled agent buttons a reason.** Under the action row, one line naming the condition: "Trust this workspace and start AIRK Service first" (not ready), "Check installed agents first" (needs check), or "Working…" (pending).
4. **Simplify the export block.** One **Export this page** control with a format choice (JSON, Markdown) and a scope choice (all, selected). The "selected" choice is disabled with "Tick one or more observations" until a row is ticked. Keep every exported field.
5. **Agent policy settings.** Add one line at the top of **Agents**: "Policy, skills and recording settings are in the sections below." Expand **Agent policy settings** when the user arrives from a link that names it (browser read-only banner, Help).
6. **Impact naming.** Rename the Workbench button **Review changes and agent facts** to match the command. Replace "Refresh Workspace switching" with the VS Code screen name from the shared catalog.
7. **Focused index view.** Show the current job and its progress with the shared progress formatter from [index-build-display-fix.md](index-build-display-fix.md); offer **Review resume** only when indexing is paused; print the actual error instead of the fixed sentence.
8. **Loading shell.** After a timeout, replace "Connecting to the Workbench…" with the readiness reason from [setup-readiness-and-first-run.md](setup-readiness-and-first-run.md) and a **Try again** button.

## Tests

- A VS Code extension test: **AIRK: Open Management** opens `overview`; the rail lists Overview first and the same entries as the browser sidebar.
- A DOM test: disabled agent actions show the reason for each disabling condition.
- A DOM test of the export control: "selected" is disabled with no ticked row; JSON and Markdown exports contain the same observations as today.
- A DOM test of `FocusedIndex`: a running vector job shows its progress; **Review resume** appears only when paused; an error shows its own message.
- A screenshot gallery of the new Overview and rail for owner approval before implementation.

## Owner decisions

1. Whether **Help** moves into the Management rail as a screen or stays a separate editor.

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| fable-VMG-02 | Fable | minor | VS Code Management has no Overview |
| COP-N01 | Copilot | minor | Open Management lands on Indexes, unlike the browser |
| grok-007 | Grok | minor | airk.management2.open maps to indexes |
| OPUS-028 | Opus | minor | Browser and VS Code Management sidebars differ |
| fable-VMG-03 | Fable | minor | Agent connection buttons disabled without a reason |
| fable-VMG-04 | Fable | minor | Eight-button "Copy or save observations" block; Copy selected silent |
| grok-037 | Grok | minor | Help opens a separate editor, not a Management screen |
| grok-021 | Grok | minor | Rail always appends Back to Workbench and Help outside the screen catalog |
| grok-030 | Grok | minor | Workbench "Open Management Impact" is a command, not a screen |
| grok-046 | Grok | minor | Tree Check index status shows no job or vector progress |
| grok-027 | Grok | cosmetic | Agent policy settings hidden in a collapsed section |
| grok-036 | Grok | cosmetic | Loading shell shows only three destinations |
