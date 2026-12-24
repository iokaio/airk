# Make the VS Code entry points lead somewhere useful

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

**Owner decision, 13 December 2026, from the simplification review ([README](README.md#owner-choices-between-this-plan-and-the-simplification-proposal-13-december-2026)):** Choice 6: The AIRK side bar always shows a small panel (setup state, Open Workbench, Open Management, recent projects) and never auto-opens the Workbench or closes itself. Choice 7: VS Code recovery commands stay listed in the Command Palette; running one that does not apply explains why. S-134 is rejected. Where this overrides the plan below, the decision wins.

## What the user sees

The ways into AIRK from VS Code are the walkthrough, the status bar item, the Activity Bar icon, notifications and the Command Palette. Each one can claim success, open a page that cannot work, or say nothing.

| Entry point | What happens |
| --- | --- |
| **Get Started with AIRK** walkthrough | Four steps. "Install AIRK Service" is ticked when **Check AIRK Service setup** is clicked, even if the service is still missing. "Create an index" says "Open Indexes in the Workbench to manage sources and watching." Its link opens the Workbench search page, and opening it ticks both "Create an index" and "Search from VS Code". "Connect a coding agent" is ticked when the quick pick opens, even if it is cancelled. The description says "create an index in AIRK Admin". Nothing covers workspace trust, waiting for indexing, choosing folders or agent sign-in. |
| Status bar item | Shows "$(cloud-download) AIRK Service not installed", "$(debug-stop) AIRK Service stopped", "$(shield) AIRK", "$(error) AIRK Service unverified" and so on. A click always opens the Workbench, which then cannot search. |
| Activity Bar icon | Opens the Workbench editor and closes the side bar. The view itself is empty; its "Open Workbench" link only flashes. In a not-ready state the user lands in a Workbench that cannot work, with no setup steps. |
| Untrusted workspace or native execution off | No notification. The status bar shows a shield. Commands such as **Connect Coding Agent…** and **Search selection in Workbench** disappear from the palette with no explanation. |
| "AIRK Service is not installed. Choose how to install it." | Choosing **Not now** silences this notification in every window, permanently. Nothing says how to resume except the status bar text. |
| Commands run while AIRK is not ready | Two notifications for one failure: the state message, then "…complete the service action…". |
| Startup | Any unexpected error during the first service check shows "AIRK Service could not be found. Review the installation or check again.", whatever the cause. |
| "Review setup attempt" | Opens a success-styled panel that says "The setup outcome is unavailable in this window." with the next step "Check the current installation in Service and recovery…". Service and recovery cannot load without a service. |
| **AIRK: Search selection in Workbench** | Palette only, with no editor context-menu entry. With nothing selected it opens the Workbench with no query and no message. |
| Command Palette titles | "AIRK: AIRK: Read and Export Workbench Records"; "AIRK: Open AIRK Admin" (browser) beside "AIRK: Open Management" (editor), with no hint of the difference. **AIRK: Open Management** opens Indexes and sources, the same page as **AIRK: Manage Indexes and Sources** (covered in [vscode-management-fix.md](vscode-management-fix.md)). Agent commands use three phrasings: "Connect Coding Agent…", "Reconnect Coding Agents…" and "AIRK: Connect and Repair Agents". |
| Settings | `airk.appearance` and `airk.runtime.nativeExecution` sit under the heading "AIRK: Command Line". |
| Automatic install modal | "Install AIRK Service <version> for <target>?" with one dense paragraph covering the host, download size, provenance, five default folders, "Certificate trust is skipped." and "Any predecessor reset requiring acknowledgement refuses this automatic attempt." |

## Causes

All paths are under `packages/vscode/`.

### Walkthrough

`package.json:134-190`:

- Every step completes on `onCommand:` events: `airk.checkAgain`, `airk.workbench2.open` (twice) and `airk.setupAgent`.
- Step 2 links `command:airk.workbench2.open`.
- The description at line 138 says "AIRK Admin". Step 4 names three clients.

### Status bar

`SplitExtension` sets `this.status.command = 'airk.workbench2.open'` once, in its constructor (`src/serviceExtension.ts:148`). `stateChanged()` (lines 185-208) updates only the text and tooltip. `guidance()` (`src/airkctl/status/guidance.ts:29-50`) already returns the right action list for each state.

### Activity Bar launcher

`registerWorkbenchLauncher()` (`src/workbench/index.ts:184-209`):

- It creates a tree view whose provider always returns no children.
- When the view becomes visible it calls `open()`, then `workbench.action.closeSidebar`.
- On failure it shows `launcherRecovery()` (lines 144-181), which has a good sentence and action for every state. But `WorkbenchSearchPanel.open()` (`src/workbench/panel.ts:121-128`) throws only when the panel is disposed, so in practice recovery never runs.
- **AIRK: Open Workbench** (`index.ts:43-50`) has no recovery at all.

### Notifications

- `guidance()` returns severity `'none'` for `gated` (`guidance.ts:35-38`). `stateChanged()` returns early on `'none'` (`serviceExtension.ts:197`).
- The palette `when` clauses (`package.json:197-254`) hide gated commands rather than disabling them.
- **Not now** calls `installService('defer')`, which writes `airk.installation.deferred` to `globalState` (`serviceExtension.ts:231`). `stateChanged()` then returns silently for `not_installed` (line 201). The flag is cleared only when the user later chooses automatic install (line 233).
- `requireReady()` (lines 550-558) notifies and then throws a plain `Error`. The `safe()` wrapper (lines 591-608) catches it, notifies again with a catalog message, and rethrows. `safe()` already skips errors marked `alreadyNotified` (line 594), but `requireReady()` never sets that mark. Whether VS Code then shows a third "command failed" message is unconfirmed.

### Startup toast

`activate()` (`serviceExtension.ts:643-646`) catches any rejection of `extension.start()` and shows the fixed "could not be found" text. Untrusted, gated and stopped are states, not exceptions, so they reach `stateChanged()`, not this catch. AGY-VS-14's statement that this toast appears for an untrusted workspace is therefore unlikely. The defect is that every unexpected error gets the same wrong sentence, and only the code goes to the output channel.

### Review setup attempt

- `INSTALL_PENDING_KEY` persists in `globalState`, but the failure kind lives only in the in-memory `setupFailure` (`serviceExtension.ts:82`, set at line 159).
- After a reload, `stateChanged()` offers **Review setup attempt** (line 200).
- `reviewSetupAttempt()` (lines 173-183) then has no failure kind. It renders `phase: 'success'` with "The setup outcome is unavailable in this window." and a Service and recovery next step.

### Search selection

- `searchSelection` (`src/workbench/index.ts:51-60`) warns only for an over-long selection. An empty selection calls `panel.open(undefined)`.
- `package.json` has no `editor/context` menu entry and no keybinding for `airk.workbench2.searchSelection`.

### Command titles and the Management default

- Fourteen commands put "AIRK: " in the title with no category. Thirteen use `category: "AIRK"`, and one of those, `airk.workbench2.exportRecords`, also has the prefix (`package.json:328-332`).
- `airk.workbench2.runRecordRequest` is hidden from the palette (`when: false`, line 218). Its handler only opens Record settings (`index.ts:61`, `index.ts:132`). It stays registered because `src/test/workbenchSearch.test.ts:514` lists it.
- `COMMANDS` in `src/management/index.ts:10-12` maps both `airk.management2.open` and `airk.management2.indexes` to `indexes`. (Browser Management's own default page is Overview, `app.tsx:245`, but `airk open` and the Start-menu shortcut open Indexes and sources, `crates/airkctl/src/admin.rs:42-45`.)

### Settings and install modal

- The first configuration block is titled "AIRK: Command Line" (`package.json:387-421`) and holds `airk.mcp.responseMode`, `airk.runtime.nativeExecution` and `airk.appearance`.
- The modal detail is one template string (`serviceExtension.ts:118-119`).

## Proposed fix

1. **Walkthrough.** Rewrite `contributes.walkthroughs` to follow the checklist rows in [setup-readiness-and-first-run.md](setup-readiness-and-first-run.md), each completing on a context key instead of a command:

   | Step | Link | Completes on |
   | --- | --- | --- |
   | Install and start AIRK Service | **Install AIRK Service** / **Start AIRK Service** | `onContext:airk.serviceState == ready` (already set at `serviceExtension.ts:190`) |
   | Trust this workspace | **Manage Workspace Trust** | `onContext:isWorkspaceTrusted && config.airk.runtime.nativeExecution` |
   | Add a folder | **AIRK: Manage Indexes and Sources** (`airk.management2.indexes`), opening Add a folder | `onContext:airk.setup.indexed` |
   | Search it | **AIRK: Open Workbench** | `onContext:airk.setup.searched` (set after the first successful search) |
   | Connect an agent | **Connect Coding Agent…** | `onContext:airk.setup.agentConnected` (set from the Agents connection read) |

   The extension sets the `airk.setup.*` keys from the readiness result. The description says "AIRK Management". The agent step names the agents AIRK can connect and links to Management › Agents for the others.

2. **Status bar.** In `stateChanged()`, set `this.status.command` from the state:

   | State | Command |
   | --- | --- |
   | `ready` | `airk.workbench2.open` |
   | `not_installed` | `airk.downloadService` |
   | `stopped` | `airk.serviceStart` |
   | `gated` | `guidance(state).actions[0]` (trust or native execution) |
   | `unverified`, `incompatible`, `refused` | `airk.management2.service` |
   | `checking`, `updating` | none |

   End the tooltip with the click action, for example "Click to install AIRK Service." When the service is ready but setup is incomplete (no index, no project), show "$(search) AIRK: set up" and open the AIRK side-bar view.

3. **Activity Bar view.** Replace the empty tree with a `TreeDataProvider` that lists the setup rows (state icon, text, action on click), then **Open Workbench**, **Open Management** and **Help**.
   - Stop auto-opening the editor and closing the side bar when setup is incomplete.
   - When setup is complete, keep the one-click behaviour: open the Workbench, but leave the side bar open (see Owner decisions).
   - Move `launcherRecovery()`'s sentences into the shared readiness module so the view, the Workbench and the status bar use one wording.

4. **Open Workbench in every state.** Give `airk.workbench2.open` the same readiness handling as the launcher: the Workbench opens and shows the readiness notice from [setup-readiness-and-first-run.md](setup-readiness-and-first-run.md) step 4, instead of relying on an exception that never happens.

5. **Untrusted and gated windows.**
   - Give `gated` severity `'info'` in `guidance()`. The existing once-per-state notify then shows "AIRK is paused until you trust this workspace." with **Manage Workspace Trust**, or the native-execution equivalent.
   - Set the status text to "$(shield) AIRK: trust needed" or "$(shield) AIRK: native execution off".
   - Change the palette `when` clauses for gated commands to `enablement` only, so they stay listed but greyed.
   - Add an always-visible command, **AIRK: Show Setup**, that opens the side-bar view.

6. **Not now.** Store the deferral in `workspaceState`, or clear it at activation, so it lasts for one window session. While deferred, the status bar still reads "AIRK Service not installed" and clicks through to install (step 2). The Activity Bar view shows the install row.

7. **One notification per failure.** In `requireReady()`, throw an error with `alreadyNotified: true`. `safe()` then skips its own notification. Check whether VS Code adds a "command failed" message; if it does, have `safe()` resolve instead of rethrowing for already-notified errors. Before changing that, confirm that no internal caller depends on the rejection.

8. **Startup toast.** In the `start()` catch, present the actual error with `presentError(errorOf(error), { action: 'check AIRK Service' })` and the actions **Check again** and **Show Output**. Never say "could not be found" unless the state is `not_installed`.

9. **Review setup attempt.**
   - Persist the `SetupFailure` kind next to `INSTALL_PENDING_KEY`.
   - Render the panel as an unknown or failed outcome, not as success, with its message.
   - Offer **Check again**, **Install manually** and **Clear this attempt**. **Clear this attempt** clears the pending flag only after discovery confirms no installer is still running.
   - Drop the Service and recovery next step when there is no service.

10. **Search selection.**
    - With an empty selection, show an input box ("Search AIRK for…") prefilled with the word under the cursor.
    - Add an `editor/context` entry, "Search Selection in AIRK Workbench", with `when: editorHasSelection` and the same enablement.
    - When the file's folder is not indexed, show the readiness notice with **Add this folder** (prefilled root), not an empty result.
    - A default keybinding is an owner decision.

11. **Command titles.** Give every contributed command `category: "AIRK"` and a title without the prefix:
    - `airk.openAdmin` becomes **Open Management in Browser**;
    - `airk.management2.open` becomes **Open Management**;
    - the three agent commands become **Connect Coding Agent…**, **Repair Agent Connections…** and **Open Agents**.

    Remove the `runRecordRequest` contribution and registration, and record the reason in the test change, since its handler duplicates **Manage Record Settings**. `airk.management2.open` moves to the new Management Overview screen in [vscode-management-fix.md](vscode-management-fix.md), so it no longer duplicates **Manage Indexes and Sources**.

12. **Settings groups.** Retitle "AIRK: Command Line" to "AIRK" (appearance and native execution). Move `airk.mcp.responseMode` into "AIRK: Agent connections" beside `airk.mcp.registrationEnabled`. Setting keys and scopes are unchanged.

13. **Install modal.** Shorten the detail to three lines:
    - "Installs AIRK Service <version> for this account on <host> (<size> MiB, verified official release)."
    - "Folders: <program folder>. Choose manual installation to pick other folders."
    - "Starts at sign-in." (or "Starts once; macOS login startup is skipped.")

    Move the full folder list and the predecessor sentence to the output channel and the instructions page.

14. **Connect Coding Agent… quick pick.** Build its list from the agent catalog proposed in [agent-discovery-fix.md](agent-discovery-fix.md). After success, say "Restart <agent> to pick up the change." and offer **Save this folder as the default scope** when none exists ([setup-readiness-and-first-run.md](setup-readiness-and-first-run.md) step 6).

## Tests

- A `package.json` test: no walkthrough step uses an `onCommand:` completion event, and the index step links `airk.management2.indexes`.
- An extension test per state (`not_installed`, `stopped`, `gated` × 2, `unverified`, `ready`): the status bar command and tooltip match the table in step 2.
- An extension test: in a gated window exactly one notification appears with the trust or native-execution action, and a second state change to the same state shows none.
- An extension test: **Not now**, then reload the window; the install offer appears again. In the same window no second notification appears.
- An extension test: a command run while the service is stopped produces exactly one notification.
- An extension test: with the pending flag and a persisted failure kind, **Review setup attempt** shows the failure message and the three actions, not a success panel.
- A launcher test: with the service not installed, the view lists the setup rows and the side bar stays open.
- An extension test: an empty selection opens the input box; a non-empty one searches.
- A `package.json` test: every command has `category: "AIRK"` and no title starts with "AIRK:".

## Owner decisions

1. **Activity Bar behaviour once set up.** (a) Keep auto-opening the Workbench and closing the side bar, as now. (b) Auto-open but leave the side bar open. (c) Never auto-open; the view's first row is **Open Workbench**. Recommended: (b).
2. **Keybinding for Search selection.** Choose one or none. VS Code's defaults are crowded; the proposal adds the context-menu entry only.
3. **Deferral scope.** Should **Not now** last for one window session, as proposed, or for one day?

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| COP-B02 | Copilot | blocker | Walkthrough steps complete on command invocation even when prerequisites are unmet |
| grok-001 | Grok | blocker | "Create an index" links the Workbench and completes when it opens |
| AGY-VS-02 | Antigravity | blocker | Activity Bar opens a blank Workbench in any state; recovery never runs and the side bar closes |
| AGY-VS-08 | Antigravity | major | Walkthrough says AIRK Admin, completes on commands, step 2 links the wrong page |
| ASTRA-001 | Astra | major | Walkthrough completion marks visits as accomplishments; cancelled connect counts |
| SOL-023 | Sol | major | Opening Workbench can mark indexing and searching done |
| fable-VSX-05 | Fable | major | Walkthrough wording, shared completion event and missing steps |
| OPUS-024 | Opus | major | Walkthrough steps tick on commands and skip trust, scope, sign-in and permissions |
| grok-022 | Grok | major | Connect step names three clients and never mentions the scope default |
| fable-VSX-01 | Fable | major | Status bar item always opens Workbench, whatever its text says |
| ASTRA-039 | Astra | major | Status click opens a Workbench that cannot work; launcher closes the side bar |
| grok-019 | Grok | major | Status bar click should run the action that matches the state |
| fable-VSX-04 | Fable | major | Activity Bar view is empty, behaves like a button and hides recovery messages |
| fable-VSX-02 | Fable | major | Untrusted or native-off windows get no notification; commands grey out unexplained |
| grok-032 | Grok | major | Gated commands disappear from the palette instead of showing a reason |
| fable-VSX-03 | Fable | major | "Not now" silences the install offer in every window forever |
| ASTRA-040 | Astra | major | "Review setup attempt" shows an empty success panel |
| OPUS-025 | Opus | minor | Status bar always opens Workbench and never reports index or agent readiness |
| OPUS-026 | Opus | minor | Gated state shows no notification and hides commands |
| OPUS-030 | Opus | minor | Only the Activity Bar path has recovery; Open Workbench has none |
| COP-N02 | Copilot | minor | Activity Bar is an empty one-shot launcher |
| COP-N03 | Copilot | minor | Status bar click always opens Workbench |
| COP-N04 | Copilot | minor | Search selection with an empty selection opens a blank Workbench |
| SOL-022 | Sol | minor | Clicking AIRK opens an editor and closes the side bar |
| grok-008 | Grok | minor | Launcher tree is empty and closes the side bar without explanation |
| grok-048 | Grok | minor | Search selection in an unindexed folder opens an empty search instead of Add a folder |
| AGY-VS-13 | Antigravity | minor | Double "AIRK:" prefixes and unclear browser-versus-editor Management commands |
| AGY-VS-14 | Antigravity | minor | Startup error always says "could not be found" (its untrusted-workspace case is unlikely, see Causes) |
| fable-VSX-07 | Fable | minor | Mixed category/title prefixes; hidden runRecordRequest only opens Record settings |
| fable-VSX-08 | Fable | minor | Search selection has no context-menu entry or keybinding |
| fable-VSX-09 | Fable | minor | `requireReady()` and `safe()` show two notifications for one failure |
| fable-VSX-10 | Fable | minor | Connect quick pick has a hand-written client list and no next step after success |
| fable-VSX-11 | Fable | minor | Pending setup flag survives reload but the failure kind does not |
| OPUS-027 | Opus | cosmetic | "AIRK: AIRK:" title; Admin versus Management; three agent-command phrasings |
| OPUS-029 | Opus | cosmetic | Launcher view is empty; its welcome link is never seen |
| grok-026 | Grok | cosmetic | Hidden runRecordRequest still contributed; Open AIRK Admin needs a browser note |
| fable-VSX-12 | Fable | cosmetic | Appearance and native execution filed under "AIRK: Command Line" |
| grok-044 | Grok | cosmetic | Response-mode setting needs a reload hint near the Agents page |
| fable-VSX-13 | Fable | cosmetic | Install modal detail is one dense paragraph |
