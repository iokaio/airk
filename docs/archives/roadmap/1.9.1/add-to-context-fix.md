# Make Add to context work, and show why when it cannot

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

The defect was first recorded on 13 December 2026 from the owner's own test. The audit added the browser Workbench's version and checked a proposed root cause.

## What the user sees

In the VS Code Workbench, the owner searched munarium for "server", scrolled down and clicked **+ Add to context** on a result ("states.rs · server/src/munarium-server/src/dashboard/states.rs"). Nothing visible changed:
- The button kept its label.
- The Agent conversation panel on the right still showed "0 source bytes".
- The **Context** tab gained nothing.

The browser Workbench can fail the same way, silently, for some results. When the context list is full, it says so only in a card below all the results.

## How Add to context works

1. The button sends `{ type: 'context', id }` from the webview (`SearchResult` in `packages/vscode/src/editorWebview/editorShell.tsx`).
2. `WorkbenchPanel.contextResult(id, false)` in `packages/vscode/src/workbench/panel.ts` looks up the result. If the passage is not already in the draft, it calls `readContextText`, which calls `readCitedSource`. That re-reads the exact cited lines from the service, so the agent receives verified text rather than the search snippet.
3. On success it adds an item to `composer.items`, updates `context`, and sends the new state. The right panel's byte count rises, the item appears on the **Context** tab, and the button reads "Remove from context".
4. On failure the error goes to `WorkbenchPanel.error`, which sets `state.error` and shows it in the notice area at the top of the page.

## Causes

### The read failed, and the failure was shown out of sight

The byte count stayed at 0, so step 3 did not happen and the read failed. `readCitedSource` and `readContextText` refuse in these cases:

- "The originating selection is no longer current." The workspace is not trusted, the panel changed, or a newer search replaced the result.
- "The cited origin is outside the current search scope." The result's index or project is not in the admitted scope (`panel.ts:864-870`). An auditor proposed this as the exact cause. A check of the code found that it should not happen in a workspace window; see the next section.
- "A newer search replaced this result, or its workspace scope changed."
- "The cited index did not return a complete source observation", "AIRK returned no exact source excerpt for this result", or the path or revision did not match. A partly indexed folder, such as munarium on the laptop while vectors were still being built, can produce these. This is now the likeliest case.

The error went to the notice area at the top of the page, and the user had scrolled down, so they never saw it. The notice also rewrites the message to "AIRK couldn’t finish searching this workspace. Refresh the current view." (see [action-feedback-and-errors-fix.md](action-feedback-and-errors-fix.md)). **Inspect passage** uses the same `readCitedSource` read and fails the same way out of sight ([inspect-passage-fix.md](inspect-passage-fix.md)). The two problems probably share a cause.

### Is a scope mismatch the cause? Checked: no

AGY-VS-01 claimed the exact root cause. The claim: in a workspace window, `openCombinedScope` leaves `this.state.scope.project_ids` empty, so the `readCitedSource` project check refuses every result that belongs to a project space.

The code does not support this. `openCombinedScope` is only the request argument. The service replaces the empty `project_ids` with the workspace default's projects (`crates/airk-service/src/service_runtime/open_reads.rs:376-390`), and the panel stores the response's `selection` as `state.scope`: `panel.ts:406` for Passages, `packages/vscode/src/workbench/model.ts:148-150` for Code. Each result's projects are a subset of that selection, which `ResolvedSelection::validate` enforces (`crates/airk-core/src/combined_reads.rs:429-438`).

The full trace is in [inspect-passage-fix.md](inspect-passage-fix.md#is-a-scope-mismatch-the-cause-checked-no). It was checked by reading the code; no existing test runs Add to context in a workspace route, and the fix adds one.

### An action error rewrites the search status

`WorkbenchPanel.error` stores the message in `state.error`, the same field the search uses. The search status line is computed with `failed: !!state.error`, and `searchSummary` returns an empty string when `failed` is true (`packages/ui/src/workbench/search.ts:205`). A failed Add to context therefore blanks the search summary, though the results are still on screen. Errors from a result action need their own place in the state.

### The button gives no feedback while it works

The re-read takes a round trip to the service, but the button shows no busy state. It is disabled only while a search runs (`disabled: state.busy`, `editorShell.tsx:414`). A slow read looks like a missed click.

### The browser Workbench adds nothing, silently, for some results

In the graphical browser Workbench, **+ Add to context** calls `open(found, trigger(event), true)` (`packages/admin/src/WorkbenchSearchScreen.tsx:313-318`). That reads the source through `browserWorkbenchSearch.open` (`packages/admin/src/workbenchSearch.ts:489-505`) and adds the item only when the reply has both content and an origin (`WorkbenchSearchScreen.tsx:234`):

- **Silent cases.** `open` returns no origin when the content is truncated, or when `contextOrigin` cannot qualify the origin (`workbenchSearch.ts:498`). It sets `error` only when the content is missing (`workbenchSearch.ts:499`). With content but no origin, nothing is added and nothing is said: the viewer shows the text as "ready", and the button keeps its label.
- **Failures are out of sight.** A failed read is written into the "Current source" card below all the results (`WorkbenchSearchScreen.tsx:233`, `WorkbenchSearchScreen.tsx:242`).
- **The limit message is too.** "Agent chat context holds up to 128 items." appears in the same card (`WorkbenchSearchScreen.tsx:238`, drawn at `WorkbenchSearchScreen.tsx:532`).
- **Progress is not on the clicked card.** While the read runs, every result button is disabled (`WorkbenchSearchScreen.tsx:310`). That is the only sign of progress, and it is not on the clicked card.
- **Success is shown correctly.** On success the card's button changes to "✓ In context" (`collected`, `WorkbenchSearchScreen.tsx:300`; `roleSurface.ts:69-70`).

### Related context-list defects

Two neighbouring defects are written up in [context-briefs-conflicts-fix.md](context-briefs-conflicts-fix.md):
- removed items still count toward the 128-item limit;
- two quick clicks (Add, then Pin) on the same result can undo each other.

The per-result state proposed below is where that note's pending-request fix plugs in.

## Proposed fix

1. **Find and fix the actual refusal.** Reproduce on the laptop's munarium index with a **Search for: Passages** search, and record which error `contextResult` throws.
   - If it is a partial index, fall back to the search snippet, clearly labelled "Unverified excerpt · the source could not be re-read", rather than refusing.
   - If it is, unexpectedly, the scope check, carry the admitted scope on the result itself instead of reading `this.state.scope` again.
2. **Show the result on the card.**
   - While the read runs, the button reads "Adding…" and is disabled.
   - On success it reads "✓ In context · Remove", and the right panel's byte count changes.
   - On failure an alert appears inside that result with the message, **Try again** and **Technical details**.
3. **Keep action errors apart from search errors.** Store result-action failures per result, not in `state.error`, so they never change the search status. [action-feedback-and-errors-fix.md](action-feedback-and-errors-fix.md) defines the shared state and its rendering.
4. **Share the fix with Inspect passage.** Both actions use `readCitedSource`. The busy state and in-place error should be implemented once in `SearchResult` (`packages/ui/src/workbench/roleSurface.ts`) and used by both, in both hosts. The same applies to the Evidence desk actions proposed in [evidence-desk-actions-fix.md](evidence-desk-actions-fix.md).
5. **Give the browser explicit outcomes.** `browserWorkbenchSearch.open` returns a separate attach outcome, `{ attached } | { refused: reason }`, as well as the read result. A truncated excerpt is either attached with a "Truncated to N bytes" badge or refused with "This passage is too long to attach. Narrow the line range in the source viewer." A missing origin gives "AIRK could not confirm where this passage came from, so it cannot be attached." The outcome and the 128-item message appear on the clicked card, not in "Current source".

## Tests

- **Passages search.** A panel test: **Add to context** on a result adds one context item and the byte count rises. Use the same scope as the search, with no extra admission.
- **Workspace route.** The same test with `readRoute()` returning `state: 'workspace'` and a response `selection` that holds the result's project (shared with [inspect-passage-fix.md](inspect-passage-fix.md)).
- **Refused read.** A panel test where the source read is refused: the result shows the alert, and `state.error` and the search summary are unchanged.
- **Button states.** A DOM test of the busy, added and failed button states.
- **Browser outcomes.** A DOM test of `WorkbenchSearchScreen`: a reply with truncated content shows the truncation outcome on the card, and a reply without an origin shows the provenance refusal. Neither is silent.
- **Installed check.** On a partly indexed folder, Add to context either adds a verified excerpt or adds the labelled unverified excerpt. It never silently does nothing.

## Evidence still needed

On the laptop, click **+ Add to context** on a result, then scroll to the top of the Workbench and copy any error message shown there. Also run the AIRK command **Show Extension Output** from the Command Palette and copy the lines from the time of the click.

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| OPUS-051 | Opus | blocker | VS Code Add to context fails silently (recorded in this note) |
| grok-known-07 | Grok | blocker | No busy state; failure at the top also marks the search failed |
| AGY-VS-01 | Antigravity | blocker | Claims a workspace-route scope mismatch as the root cause; checked and not confirmed |
| OPUS-007 | Opus | major | Browser Add to context failure goes to the off-screen "Current source" card |
| AGY-BW-03 | Antigravity | blocker | Browser Add to context does nothing when the fetched content is truncated |
| fable-BWB-03 | Fable | major | Browser failure and 128-item message shown below the results; all buttons disabled |
| SOL-012 | Sol | major | Browser read can succeed with no origin and add nothing, with no reason |
