# Make Add to context work, and show why when it cannot

Status: defect recorded on 13 December 2026 for 1.9.1. No code has changed. The owner approves the fix before work starts.

## What the user sees

In the VS Code Workbench, the owner searched munarium for "server", scrolled down and clicked **+ Add to context** on a result ("states.rs · server/src/munarium-server/src/dashboard/states.rs"). Nothing visible changed:
- The button kept its label.
- The Agent conversation panel on the right still showed "0 source bytes".
- The **Context** tab gained nothing.

## How Add to context works

1. The button sends `{ type: 'context', id }` from the webview (`SearchResult` in `packages/vscode/src/editorWebview/editorShell.tsx`).
2. `WorkbenchPanel.contextResult(id, false)` in `packages/vscode/src/workbench/panel.ts` looks up the result. If the passage is not already in the draft, it calls `readContextText`, which calls `readCitedSource`. That re-reads the exact cited lines from the service, so the agent receives verified text rather than the search snippet.
3. On success it adds an item to `composer.items`, updates `context`, and sends the new state. The right panel's byte count rises, the item appears on the **Context** tab, and the button reads "Remove from context".
4. On failure the error goes to `WorkbenchPanel.error`, which sets `state.error` and shows it in the notice area at the top of the page.

## Causes

### The read failed, and the failure was shown out of sight

The byte count stayed at 0, so step 3 did not happen and the read failed. `readCitedSource` and `readContextText` refuse in these cases:

- "The originating selection is no longer current." The workspace is not trusted, the panel changed, or a newer search replaced the result.
- "The cited origin is outside the current search scope." The result's index or project is not in the scope admitted for this window. This is the most likely case here. The search used **Search for: Passages**, which runs through `searchNode`, so its admitted scope may differ from the one `readCitedSource` checks (`this.state.scope` in a workspace window, `combinedScopeArguments()` otherwise).
- "A newer search replaced this result, or its workspace scope changed."
- "The cited index did not return a complete source observation", "AIRK returned no exact source excerpt for this result", or the path or revision did not match. A partly indexed folder, such as munarium on the laptop while vectors were still being built, can produce these.

The error went to the notice area at the top of the page, and the user had scrolled down, so they never saw it. **Inspect passage** uses the same `readCitedSource` read and fails the same way out of sight ([inspect-passage-fix.md](inspect-passage-fix.md)). The two problems probably share a cause.

### An action error rewrites the search status

`WorkbenchPanel.error` stores the message in `state.error`, the same field the search uses. The search status line is computed with `failed: !!state.error`, so a failed Add to context can also make the search summary report a failed search, though the results are still on screen. Errors from a result action need their own place in the state.

### The button gives no feedback while it works

The re-read takes a round trip to the service, but the button shows no busy state. A slow read looks like a missed click.

## Proposed fix

1. **Find and fix the actual refusal.** Reproduce on the laptop's munarium index with a **Search for: Passages** search, and record which error `contextResult` throws. If it is the scope check, make `readCitedSource` use the same admitted scope that produced the result, carried on the result itself, instead of recomputing it. If it is a partial index, fall back to the search snippet, clearly labelled "Unverified excerpt · the source could not be re-read", rather than refusing.
2. **Show the result on the card.**
   - While the read runs, the button reads "Adding…" and is disabled.
   - On success it reads "✓ In context · Remove", and the right panel's byte count changes.
   - On failure an alert appears inside that result with the message, **Try again** and **Technical details**.
3. **Keep action errors apart from search errors.** Store result-action failures per result, not in `state.error`, so they never change the search status.
4. **Share the fix with Inspect passage.** Both actions use `readCitedSource`. The scope fix, busy state and in-place error should be implemented once and used by both. The same applies to the Evidence desk actions proposed in [evidence-desk-actions-fix.md](evidence-desk-actions-fix.md).

## Tests

- A panel test with a Passages search: **Add to context** on a result adds one context item and the byte count rises. Use the same scope as the search, with no extra admission.
- A panel test where the source read is refused: the result shows the alert, and `state.error` and the search summary are unchanged.
- A DOM test of the busy, added and failed button states.
- An installed check on a partly indexed folder: Add to context either adds a verified excerpt or adds the labelled unverified excerpt. It never silently does nothing.

## Evidence still needed

On the laptop, click **+ Add to context** on a result, then scroll to the top of the Workbench and copy any error message shown there. Also run the AIRK command **Show Extension Output** from the Command Palette and copy the lines from the time of the click.
