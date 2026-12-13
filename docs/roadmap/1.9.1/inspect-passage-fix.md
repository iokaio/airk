# Show the inspected passage where the user clicked

Status: defect recorded on 13 December 2026 for 1.9.1. No code has changed. The owner approves the fix before work starts.

## What the user sees

In the VS Code Workbench, the owner searched munarium for "server" and scrolled down the results. Clicking **Inspect passage** on a result (for example "Server · docs/lab/example/lab.py") appeared to do nothing. The visible part of the page did not change, and the button gave no sign that it had been clicked.

## How Inspect passage works

1. The button (`roleSurface.ts`, `wk-result-inspect`) calls `open` from `SearchResult` in `packages/vscode/src/editorWebview/editorShell.tsx`. That clears any context inspection and sends `{ type: 'open', id, target: 'source' }` to the extension.
2. `WorkbenchPanel.openResult(id, inspect = true)` in `packages/vscode/src/workbench/panel.ts` reads the cited source from the service. It checks that the response binds the exact path, source root and content hash, then sets `state.sourceOpen` and sends the new state to the webview. With `inspect` set, it does not open the file in an editor.
3. The webview renders `state.sourceOpen` as the source panel: title, locator, excerpt, original-file verification, **Technical details**, **Add to context** and **Open file**. In `editorShell.tsx` that panel is the `current` element, and the page places it after the whole search section: `content: <>{task}…{current}</>`.
4. If any step fails, `onDidReceiveMessage` catches the error and `WorkbenchPanel.error` sets `state.error`. The webview shows it in the shell's notice area at the top of the page.

## Causes

### The result appears where the user cannot see it

A successful inspection draws the source panel below the entire search section. That section holds:
- the search notices (see [search-notices-collapse-fix.md](search-notices-collapse-fix.md));
- up to 32 results;
- the outline headings;
- two **Technical details** blocks;
- the "Result order and pin controls" section.

A user who clicked a result partway down the list sees nothing change. Nothing scrolls the panel into view, moves focus to it, or marks the clicked row as the one being inspected. Without that, the click looks broken.

### A failure also appears where the user cannot see it

`openResult` refuses with a message in several cases:
- the result is no longer current;
- the path is not canonical or escapes its source root;
- the service did not return a complete observation;
- the response did not bind the exact cited source and hash.

The message goes to the notice area at the top of the page. The user has scrolled down, so they miss that too. The munarium index on the laptop was only partly searched ("semantic coverage incomplete · Text verification incomplete"), so a refusal such as "The cited index did not return a complete source observation" is plausible. Which of the two happened on the laptop has not yet been confirmed; see [Evidence still needed](#evidence-still-needed).

### The button gives no feedback while it works

The button is not disabled and shows no busy state while the read runs, so a slow read also looks like a missed click.

## Proposed fix

1. **Show the inspection next to the result.** Expand the clicked result in place to show the excerpt, locator, verification, **Add to context**, **Open file** and **Technical details**, with **Close** to collapse it. Alternatively, show it in a fixed inspector beside the results. In both cases, scroll it into view and move keyboard focus to its heading.
2. **Mark the inspected row.** Set `aria-expanded` on the button and highlight the row while its inspection is open.
3. **Show progress on the button.** While the read runs, show "Inspecting…" and disable the button.
4. **Show errors next to the row.** An `openResult` failure for an inspection appears as an alert inside that result, with **Try again** and **Technical details**. A copy also stays in the notice area.
5. **Do the same in the browser Workbench.** Check that `WorkbenchSearchScreen.tsx` uses the same pattern and does not leave its viewer below the result list.

## Tests

- A DOM test for the VS Code webview: with 32 results, clicking **Inspect passage** on result 20 shows the inspection inside the visible area, and focus moves to it.
- A DOM test where the extension returns an inspection error: the alert appears inside the clicked result.
- A DOM test that the button shows its busy state until the state message arrives.
- A screenshot of an expanded result for owner approval before implementation.

## Evidence still needed

On the laptop, click **Inspect passage**, then:
1. scroll to the very bottom of the search results and see whether a source panel with "Original file verification" appeared there;
2. scroll to the top and see whether an error message appeared there, and copy its text.

That tells us whether the read succeeded and was drawn out of sight, or failed with a message drawn out of sight.
