# Show action progress and errors next to the control, in plain words

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

This note covers a pattern rather than one screen. Several 1.9.1 defects are instances of it: [inspect-passage-fix.md](inspect-passage-fix.md), [add-to-context-fix.md](add-to-context-fix.md), [evidence-desk-actions-fix.md](evidence-desk-actions-fix.md) and the Preview and Send part of [agent-chat-readiness-fix.md](agent-chat-readiness-fix.md). Those notes keep their own fixes. This one defines the shared pattern they use.

## What the user sees

Across the Workbench and Management, in VS Code and in the browser:

- **Clicks seem to do nothing.** A button that starts a service read shows no busy state, so a slow read looks like a missed click.
- **Errors appear in the wrong place.** In the VS Code Workbench every failure appears in one notice at the top of the page, often scrolled out of view. It also blanks the search status line, even though the results are still listed.
- **Errors lose their meaning.** That notice usually reads "AIRK couldn’t finish searching this workspace. Refresh the current view.", whatever the user actually did. The specific reason the code wrote is discarded.
- **Some errors are internal.** Other surfaces show raw codes such as "session_expired" or "project_capacity_busy", or internal sentences such as "The live WindowScope authority is unavailable."
- **Copy buttons are silent.** Most say nothing on success.
- **Saving a review with recording off** says "Recording is off for review notes." with no way to turn recording on.
- **VS Code Management hides why it is unavailable.** Its pages never show the reason, and some commands report the same failure in two notifications.

## Causes

### 1. One shared error field in the VS Code Workbench

- **Every failure lands in `state.error`.** Every webview message runs through `onDidReceiveMessage`, whose catch calls `WorkbenchPanel.error` (`packages/vscode/src/workbench/panel.ts:198`). `error()` sets `state.error`, `busy: false` and `initialized: true` (`panel.ts:1184-1186`). The same happens for an invalid message, for failed result actions (`open`, `context`, `pin`, `index`), for scoring settings and for the evidence tools. `state.error` is also the search's own error field.
- **The notice is at the top.** `render` in `packages/vscode/src/workbench/webview.ts:34` draws `state.error` as the single `#notice` at the top of the page.
- **A failed action blanks the search status.** The status line is computed with `failed: !!state.error` (`packages/vscode/src/editorWebview/editorShell.tsx:397-399`), and `searchSummary` returns an empty string when `failed` is true (`packages/ui/src/workbench/search.ts:205`). A failed **Add to context** therefore blanks the status line while the results stay on screen.
- **A failed action ends a running search's busy state**, because `error()` sets `busy: false`.

Example: clicking **Local scoring settings** before any search throws "Select an active Workbench search scope to review local scoring." (`panel.ts:713-716`). That sentence lands in the top notice and blanks the search summary. The button itself is covered in [search-consistency-fix.md](search-consistency-fix.md).

### 2. The notice rewrites the message

`workbenchErrorText` (`editorShell.tsx:67-70`) looks for a leading snake_case code (`/^([a-z][a-z0-9_]+)(?:\s|$)/`) and passes only that code to `presentError`. The `render` function always supplies the action "searching this workspace" (`webview.ts:34`).

Almost every message `panel.ts` writes is an English sentence starting with a capital letter, for example "The cited origin is outside the current search scope." or "The indexed source is not open in this workspace window." Such a sentence has no code, so `presentError` (`packages/ui/src/errorCatalog.ts:74-110`) falls back to "AIRK couldn’t finish searching this workspace." with "Refresh the current view.". The specific reason, which often names the fix, is discarded. So is the action that actually failed. The composer's "Outgoing preview needs attention" card does the same through `workbenchErrorText(…, 'preparing a sendable preview')` (`editorShell.tsx:521`), and leaves the real text only under **Technical details**.

The catalog's fallback for an unknown code (`errorCatalog.ts:93-98`) names no control on the page: "Refresh the current view." or "Check the current state before continuing." `dispositionMessage` returns any code it does not list as raw text (`packages/ui/src/workbench/disposition.ts:11-21`).

Where a sentence does reach the user unchanged, it is often internal. Examples:
- "The live WindowScope authority is unavailable." (`panel.ts:238`)
- "Select a current workspace scope." (`panel.ts:305`)
- "The search returned different indexes." (`panel.ts:343`)
- "Preview and freeze the native packet before Send." (`panel.ts:1053`)

An invalid webview message gives "The Workbench request is invalid or exceeds its byte limit." (`panel.ts:198`). That sentence is then rewritten to the search fallback, and the field that caused it, such as the 4 to 32 KB attachment budget, is not marked.

The browser Workbench search has the same weakness. `workbenchSearch.ts` and `WorkbenchSearchScreen.tsx` pass errors around as `Error` strings, so `presentError` cannot use the native code, the retry flag or the retry delay.

### 3. Raw codes and generic text elsewhere

- **Project pages.** `browserResult` (`packages/admin/src/projectSpace.ts:15-20`) throws `Error(envelope.error.code)`. The project picker and project page then show the bare code, for example "session_expired" or "catalog_revision_changed", followed by "Reload projects".
- **Change review.** `BrowserImpact.tsx` shows "AIRK couldn’t finish the review. Check the selected folder and try again." (`packages/admin/src/impact/BrowserImpact.tsx:228`) and "AIRK couldn’t read this part of the selection. Check the selected folder and try again." (`BrowserImpact.tsx:313`), whatever the cause. The useful code is only in **Technical details**.
- **`project_capacity_busy`.** The catalog has a message for it (`packages/ui/src/errorMessages.ts:125-127`: "This worker is occupied, already running or waiting to restart." / "Open the active job to see when you can try again."). The [known issues](../../../campaigns/workbench-v2/known-issues.md) list says VS Code, Admin and the CLI still show the bare code, because the Core explanation reaches only MCP agents. The catalog's next step also does not mention the real remedies: wait for the other project, or choose a larger memory preset. That item was deferred to 1.9.x by the owner on 6 December 2026.

### 4. Copy buttons without feedback

- **Usage report.** `ReportExport` (`packages/admin/src/usage.tsx:722-742`) reports only a copy failure. A successful copy looks the same as an ignored click.
- **401 "Open AIRK" page.** Its **Copy** button (`crates/airk-https/src/admin_plane/access.rs:216-224`) calls `navigator.clipboard.writeText` and shows nothing on success or failure. Changing that inline script also changes the CSP hash on the same response.
- **Technical details.** **Copy JSON** (`packages/ui/src/presentation.ts:52-63`) reports success and failure. On failure it does not select the text so the user can copy it by hand.
- **A good existing pattern.** `CopyButton` in `packages/admin/src/agents.tsx:58-73` shows "Copying...", then "Copied" or an alert.

### 5. Missing busy states

Actions that start a service read but show no progress:

- **VS Code search results.** **Inspect passage** and **+ Add to context** are disabled only while a search runs (`disabled: state.busy`, `editorShell.tsx:414`). They show nothing while their own read runs.
- **Browser search results.** All result buttons are disabled while any viewer read runs (`WorkbenchSearchScreen.tsx:310`), which is the only sign of progress, and it is not on the clicked card.
- **VS Code Preview outgoing.** It has no busy state (see [agent-chat-readiness-fix.md](agent-chat-readiness-fix.md)).
- **VS Code Open file, Pin to brief and Index this folder.** They show no busy state, and their failures go to `state.error`.

### 6. Recording off is discovered only on save

Review forms are filled in first. Then **Save** gives "Recording is off for review notes." (`packages/ui/src/workbench/dispositionScreen.ts:170-172`), with no link to **Record settings** and nothing said before editing.

### 7. Management errors are swallowed or repeated

- **The readiness reason is never shown.** `ManagementController.read` (`packages/vscode/src/management/panel.ts:485-488`) sets `state.error` to "Native management requires a trusted workspace, enabled native execution and a ready AIRK Service. …" when Management cannot read. The VS Code Management webview never shows that text on an ordinary page:
  - `showPage` (`packages/vscode/src/editorWebview/management.tsx:232-295`) shows "Indexes are unavailable" or "Jobs are unavailable", with "Check the local service to read this page." and **Check again**.
  - Agents shows disabled buttons.
  - The only place `state.error` is read, `FocusedIndex` (`management.tsx:353`), shows a fixed and wrong sentence instead: "The window selection changed. Return to Workbench and select a folder again."

  No page says which of the three prerequisites failed, although `state.ready` holds each one, or offers the command that fixes it. The full readiness guidance for VS Code Management is in [vscode-management-fix.md](vscode-management-fix.md) and [setup-readiness-and-first-run.md](setup-readiness-and-first-run.md). This note covers only the error that is swallowed.
- **The same failure is reported twice.** `requireReady` (`packages/vscode/src/serviceExtension.ts:550-558`) shows a notification and then throws a plain `Error`. The `safe` wrapper (`serviceExtension.ts:591-608`) catches it, shows a second notification with a generic catalog message, and rethrows. Whether VS Code then reports the failed command a third time was not run and is unconfirmed.

## Proposed fix

### The shared pattern

Every control that starts a service read or a change follows the same four rules, in VS Code, the browser and, where it applies, the terminal:

1. **Per-control busy state.** While its request runs, the control shows a verb in progress, for example "Inspecting…", "Adding…", "Preparing preview…" or "Copying…", and is disabled. Other controls stay usable unless they depend on the same request.
2. **Inline error with retry.** A failure appears as an alert inside the control's own card or row, with **Try again** where retrying makes sense. Keyboard focus moves to the alert. The page-level notice is used only for failures that belong to the page, such as a failed search.
3. **Catalog message and next step.** The visible text is the error catalog's message and next step for the native code. Where a host wrote its own explanation, that explanation is used, and the generic fallback is never substituted for it. Where a remedy is a control or command, the alert offers it as a button or a copyable command.
4. **Technical details.** The exact native code, the message and the request identity stay available under **Technical details**, with **Copy JSON**.

### Implementation

1. **A shared action-state type.** Add `packages/ui/src/workbench/actionFeedback.ts`:
   - `ActionState` is `{ status: 'idle' | 'busy' | 'done' | 'failed'; diagnostic?: { code?: string; message?: string; retryable?: boolean; retry_after_ms?: number }; at?: string }`.
   - An `ActionStatus` render function in `roleSurface` draws the busy label, the inline alert, **Try again** and **Technical details**.
   - Both hosts use it for result actions, Evidence desk actions, Preview and Send, the review saves and the copy buttons.

2. **VS Code Workbench state.**
   - Add `actions: Record<string, ActionState>` to `SearchState`, keyed by message type and id, for example `context:<result id>`.
   - In `onDidReceiveMessage`, route a failure by its message type. Search messages set `state.error`; every other message sets its own `actions` entry. Do not touch `busy` or `initialized`.
   - Set the entry to `busy` before the read starts and send the state, so the webview can draw progress.
   - Pass `failed` to `searchSummary` only for a failed search. When it is set, `searchSummary` returns "Search failed. <reason>" instead of an empty string.

3. **Keep messages, use codes.**
   - **Error shape.** Host refusals in `panel.ts` throw a coded error, `{ code, message }`, with codes added to `packages/ui/src/additionalErrorMessages.ts`. Plain English stays only as the `message`, which the catalog may use as specific wording.
   - **`presentError`.** It accepts the optional `message` and a `retryLabel` in `ErrorContext`. It prefers a known code's catalog copy, then the given `message`, and only then the generic sentence.
   - **`workbenchErrorText`.** It takes the action from the failing message type, not the fixed "searching this workspace".
   - **Internal sentences.** Rewrite the ones listed under cause 2 in plain words with a next step, for example: "Choose which folders this window searches." with **Choose folders**.
   - **Unlisted disposition codes.** `dispositionMessage`'s default case goes through `presentError`.
   - **Validation before sending.** The webview validates inputs against the same limits before `send()`, for example "Enter 4 to 32" under the budget field.

4. **No raw codes.**
   - `browserResult` throws an error that carries the envelope's diagnostic, and `BrowserProjects` and `BrowserProjectPage` render it through `presentError`.
   - `BrowserImpact` renders the failed step's diagnostic through `presentError` beside the control that failed.
   - Extend the `project_capacity_busy` catalog entry to say "Another project is using the available workers. Try again when it is idle, or choose a larger memory preset." The full Core message on the window-plane, Admin and CLI refusal frames remains the deferred 1.9.x item, unless the owner pulls it into 1.9.1 (owner decision below).

5. **Copy feedback everywhere.** Reuse `CopyButton`'s behaviour in `ReportExport` and in the 401 page's script, updating that response's CSP hash with it. On clipboard failure, `TechnicalDetails` selects the `<pre>` text and says "Press Ctrl+C to copy the selected text."

6. **Recording off before editing.** When a review form opens, read the record policy. If recording is off, show "Recording is off for review notes. Saving is unavailable until it is turned on." with a link to **Record settings** above the form, and disable **Save** with that reason.

7. **VS Code Management readiness.**
   - In `showPage`, draw a banner from `state.ready` that names the failed prerequisite. The actions are **Manage Workspace Trust** (`airk.manageWorkspaceTrust`), **Enable Native Execution**, **Install AIRK Service** or **Start AIRK Service**, using the same wording as the Workbench launcher's recovery.
   - Replace the fixed sentence in `FocusedIndex` with the real `state.error`.
   - Pass the same reason to the "Indexes are unavailable" and "Jobs are unavailable" empty states.
   - In `requireReady`, throw with `alreadyNotified: true`, so `safe()` does not notify a second time.

## Tests

- **Panel test, action failure.** A failed `context` message sets `actions['context:<id>']` and leaves `state.error`, `busy`, `initialized` and the search summary unchanged.
- **Panel test, search failure.** A failed search still sets `state.error`, and the summary reads "Search failed. <reason>".
- **Message preservation.** A unit test for `workbenchErrorText` or `presentError` with an uncoded sentence, for example "The indexed source is not open in this workspace window.": the sentence is shown, not the generic fallback. The expected text is written out in the test.
- **No free-text refusals.** A test that every `throw` reaching the webview from `panel.ts` carries a code that has a catalog entry.
- **DOM test, busy states.** For each result action and for Preview, the busy, done and failed states are drawn on the clicked control.
- **DOM tests, copy.** `ReportExport` and the 401 page's Copy show "Copied" on success and a fallback on failure.
- **Admin test, no raw codes.** `BrowserProjects` with a `session_expired` failure shows the catalog message, not the code.
- **Management DOM test.** For each of the three readiness gaps, `showPage` shows the banner with the matching command.
- **Notification test.** A command run while the service is stopped shows one notification.
- **Owner approval.** A screenshot gallery of the inline busy, error and retry states, for owner approval before implementation.

## Owner decisions

1. **The `project_capacity_busy` message.** It was deferred to 1.9.x on 6 December 2026. Pull the full Core message into 1.9.1, or ship only the improved catalog text now?
2. **Error placement.** Should a copy of an inline action error also stay in the page notice (as [inspect-passage-fix.md](inspect-passage-fix.md) proposes), or appear only inline? This plan proposes inline only, to keep the notice for page-level failures.

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| grok-029 | Grok | blocker | `WorkbenchPanel.error` puts every action failure in the shared `state.error` at the top |
| OPUS-016 | Opus | major | Every webview exception goes to `state.error` and blanks the search status |
| fable-SHR-03 | Fable | minor | `searchSummary` returns an empty string whenever any action failed |
| fable-VWB-02 | Fable | blocker | `workbenchErrorText` turns every uncoded failure into the generic search sentence |
| ASTRA-036 | Astra | major | Actionable host instructions discarded; wrong action named |
| SOL-036 | Sol | major | Error mapper receives shortened strings; retry and wait advice lost |
| OPUS-017 | Opus | major | Internal sentences reach the user unchanged |
| fable-VWB-19 | Fable | minor | Invalid input produces a generic error with no field marked |
| fable-SHR-02 | Fable | minor | Catalog fallback names no real next step; disposition codes shown raw |
| OPUS-031 | Opus | minor | Project picker and page show raw error codes |
| COP-M11 | Copilot | major | Impact failures collapse to "Check the selected folder" |
| COP-M12 | Copilot | major | `project_capacity_busy` shown as a bare code |
| grok-010 | Grok | major | Capacity message reaches MCP only; catalog next step incomplete |
| ASTRA-048 | Astra | minor | Usage report copy gives no success feedback |
| COP-N06 | Copilot | minor | 401 page Copy gives no feedback |
| AGY-UI-06 | Antigravity | minor | Technical details copy failure offers no manual fallback |
| fable-VWB-26 | Fable | minor | Save with recording off gives no link to Record settings |
| AGY-VS-03 | Antigravity | blocker | VS Code Management never renders the readiness `state.error` |
| fable-VSX-09 | Fable | minor | `requireReady` and `safe()` notify the same failure twice |
