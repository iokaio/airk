# Show the inspected passage where the user clicked

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

The defect was first recorded on 13 December 2026 from the owner's own test. The audit added the browser Workbench's version, the **Open file** refusals, and a check of a proposed root cause.

## What the user sees

In the VS Code Workbench, the owner searched munarium for "server" and scrolled down the results. Clicking **Inspect passage** on a result (for example "Server · docs/lab/example/lab.py") appeared to do nothing. The visible part of the page did not change, and the button gave no sign that it had been clicked.

The browser Workbench behaves the same way. **Inspect passage** fills a "Current source" card below all the results, and even there the passage text appears only after a second click on **Inspect source →**.

## How Inspect passage works

1. The button (`roleSurface.ts`, `wk-result-inspect`) calls `open` from `SearchResult` in `packages/vscode/src/editorWebview/editorShell.tsx`. That clears any context inspection and sends `{ type: 'open', id, target: 'source' }` to the extension.
2. `WorkbenchPanel.openResult(id, inspect = true)` in `packages/vscode/src/workbench/panel.ts` reads the cited source from the service through `readCitedSource`. It checks that the response binds the exact path, source root and content hash, then sets `state.sourceOpen` and sends the new state to the webview. With `inspect` set, it does not open the file in an editor.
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

The message goes to the notice area at the top of the page. The user has scrolled down, so they miss that too. The notice also rewrites the message to a generic search failure (see [action-feedback-and-errors-fix.md](action-feedback-and-errors-fix.md)). The munarium index on the laptop was only partly searched ("semantic coverage incomplete · Text verification incomplete"), so a refusal such as "The cited index did not return a complete source observation" is plausible. Which of the two happened on the laptop has not yet been confirmed; see [Evidence still needed](#evidence-still-needed).

### Is a scope mismatch the cause? Checked: no

One auditor (AGY-VS-01) gave an exact root cause for this note and for [add-to-context-fix.md](add-to-context-fix.md). The claim: in a workspace window (route state `'workspace'`), `this.state.scope.project_ids` is `[]`, because `openCombinedScope` sets it so. Meanwhile results carry `origin.project_ids` such as `['prj_…']`. The check in `readCitedSource` (`panel.ts:864-870`) would then refuse every result with "The cited origin is outside the current search scope."

The code does not support this:

1. **`openCombinedScope` is never stored.** `openCombinedScope` (`panel.ts:35`) is only the request argument sent with a workspace-route search (`panel.ts:236` for Code, `panel.ts:323` for Passages). `state.scope` is never set from it.
2. **The service fills in the projects.** For a workspace read from a human client (VS Code, Workbench, CLI or Explorer, `human_search_client` in `crates/airk-service/src/service_runtime/tools_call.rs:378-384`) with `project_ids: []` and `member_availability: 'report'`, the service replaces `project_ids` with the workspace default's resolved projects and fills `index_ids` (`crates/airk-service/src/service_runtime/open_reads.rs:376-390`).
3. **`state.scope` is the response's selection.** For a Passages search, `searchNode` stores the response's `selection` as `state.scope` (`panel.ts:406`). For a Code search, `projectSearch` does the same (`packages/vscode/src/workbench/model.ts:148-150`).
4. **Origins fit inside that selection.** A result's `origin.project_ids` are its index's memberships (`ResolvedMember::project_ids`, `crates/airk-core/src/combined_reads.rs:489-494`). `ResolvedSelection::validate` requires every member's projects to be in the selection's `project_ids` (`combined_reads.rs:429-438`). An index named directly in the workspace default has no memberships, so its results carry an empty `origin.project_ids` (`combined_reads.rs:181-183`). `searchNode` itself checks the same relation before showing results (`panel.ts:355-363`).

So, for a workspace-route result, `projects.every(id => admitted.project_ids.includes(id))` holds, and `admitted.index_ids` (the selection's member indexes, `combined_reads.rs:387-395`) includes the result's index. The proposed root cause is not confirmed.

That conclusion comes from reading the code, not from a run. No panel test covers Inspect or Add to context in a workspace route; the workspace-route tests in `packages/vscode/src/test/workbenchSearch.test.ts:612-644` cover only the search. The fix below adds that test. The likeliest remaining cause is the partly indexed folder, which needs the evidence below.

### The button gives no feedback while it works

The result buttons are disabled only while a search runs (`disabled: state.busy`, `editorShell.tsx:414`). They show no busy state while their own read runs, so a slow read also looks like a missed click.

### The browser Workbench has the same fault, plus a second click

In the graphical browser Workbench (`packages/admin/src/WorkbenchSearchScreen.tsx`):

- **The card is below the results.** **Inspect passage** calls `open(found, trigger(event))` (`WorkbenchSearchScreen.tsx:312`). `open` (`WorkbenchSearchScreen.tsx:221-244`) loads the citation into the viewer, which is drawn in the "Current source" card after the whole search card (`workbench.Source`, `WorkbenchSearchScreen.tsx:526-534`).
- **The text needs a second click.** The card's title and short excerpt change. The passage text, with its verification, appears only when `inspectSource` is true (`WorkbenchSearchScreen.tsx:533`). Only the card's own **Inspect source →** button sets it (`WorkbenchSearchScreen.tsx:529`); `open` never does.
- **Focus moves only after the second click.** Focus moves to the viewer only when `inspectSource` is true or the page is not graphical (`WorkbenchSearchScreen.tsx:129-131`), so the first click leaves focus on the result.
- **Errors go to the card too.** A failed read is written into the same card (`WorkbenchSearchScreen.tsx:233`, `WorkbenchSearchScreen.tsx:242`), below the results.
- **Progress is not on the clicked row.** While the read runs, every result button is disabled (`WorkbenchSearchScreen.tsx:310`). That is the only sign of progress, and it is not shown on the clicked row.

### Open file refuses with reasons shown out of sight

**Open file**, in the VS Code source panel, runs `openResult(id, false)`. The inspect path skips the workspace-folder check; the open path refuses:

- "The indexed source is not open in this workspace window." when the indexed folder is not in this window (`panel.ts:500-501`);
- "The saved source changed after indexing.", "The saved source is missing." or "The saved source could not be verified at the cited publication." (`panel.ts:535-540`).

These refusals come after `state.sourceOpen` has already been drawn (`panel.ts:532-533`). They reach the top notice, rewritten to the generic search failure. The button is enabled in every case, although the folder check could be made before the click.

## Proposed fix

1. **Show the inspection next to the result.** Expand the clicked result in place to show the excerpt, locator, verification, **Add to context**, **Open file** and **Technical details**, with **Close** to collapse it. Alternatively, show it in a fixed inspector beside the results. In both cases, scroll it into view and move keyboard focus to its heading. Build this once in `SearchResult` in `packages/ui/src/workbench/roleSurface.ts`, so both hosts use it.
2. **Mark the inspected row.** Set `aria-expanded` on the button and highlight the row while its inspection is open.
3. **Show progress on the button.** While the read runs, show "Inspecting…" and disable that button only, using the shared busy pattern in [action-feedback-and-errors-fix.md](action-feedback-and-errors-fix.md).
4. **Show errors next to the row.** An `openResult` failure for an inspection appears as an alert inside that result, with **Try again** and **Technical details**. Whether a copy also stays in the page notice is an owner decision in [action-feedback-and-errors-fix.md](action-feedback-and-errors-fix.md).
5. **Do the same in the browser Workbench.** In `WorkbenchSearchScreen.tsx`:
   - show the passage text on the first click, by having `open` set `inspectSource` or by removing the two-step view;
   - render it in the shared in-place inspection;
   - move focus there, and return it to the result on **Close**;
   - keep per-row busy and error state instead of disabling every result.
6. **Settle Open file before the click.** When the source panel is drawn, compute whether the file can be opened in this window. If the indexed folder is not open, disable **Open file** with the reason "This folder is not open in this VS Code window." For a changed file, open the current file and show "The file changed after indexing; the cited lines may have moved." instead of refusing. A missing file keeps the refusal, shown inside the panel.
7. **Close the test gap on scope.** Add the workspace-route panel test below, so that the scope relation checked above stays covered.

## Tests

- **Visible inspection (VS Code).** A DOM test for the webview: with 32 results, clicking **Inspect passage** on result 20 shows the inspection inside the visible area, and focus moves to it.
- **Inline error.** A DOM test where the extension returns an inspection error: the alert appears inside the clicked result.
- **Busy state.** A DOM test that the button shows its busy state until the state message arrives.
- **Workspace route.** A panel test with `readRoute()` returning `state: 'workspace'` and a response whose `selection.project_ids` holds one project, with results in that project: **Inspect passage** and **Add to context** both read the source without the "outside the current search scope" refusal. The same test with a directly selected index whose origins have no projects.
- **Browser Workbench.** A DOM test of `WorkbenchSearchScreen`: one click on **Inspect passage** shows the passage text in place and moves focus to it.
- **Open file.** A panel test: with the indexed folder outside the workspace, the source panel arrives with **Open file** disabled and the stated reason.
- **Owner approval.** A screenshot of an expanded result, in both hosts, for owner approval before implementation.

## Evidence still needed

On the laptop, click **Inspect passage**, then:
1. scroll to the very bottom of the search results and see whether a source panel with "Original file verification" appeared there;
2. scroll to the top and see whether an error message appeared there, and copy its text. Until the error text fix lands, the visible text is generic; open **Technical details** under it if present, or run **AIRK: Show Extension Output** and copy the lines from the time of the click.

That tells us whether the read succeeded and was drawn out of sight, or failed with a message drawn out of sight.

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| OPUS-052 | Opus | major | VS Code Inspect passage seems to do nothing (recorded in this note) |
| grok-known-05 | Grok | major | No busy state; source panel below all results; failure at the top |
| AGY-VS-01 | Antigravity | blocker | Claims a workspace-route scope mismatch as the root cause; checked and not confirmed |
| AGY-BW-02 | Antigravity | blocker | Browser Inspect passage fills a card below the results and hides the text behind a second button |
| fable-BWB-02 | Fable | major | Browser source card after the result list; full text only after "Inspect source →" |
| OPUS-007 | Opus | major | Browser has the same layout fault for Inspect and Add to context |
| SOL-011 | Sol | major | Browser inspect needs a second disclosure; focus moves only then |
| grok-014 | Grok | major | Open file refuses for a folder outside the window, after the panel is drawn |
| fable-VWB-23 | Fable | minor | Open file refusals shown as the generic top notice; button always enabled |
