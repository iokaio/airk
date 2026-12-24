# Make Workbench search behave the same on both hosts and finish its loose ends

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

**Owner decision, 13 December 2026, from the simplification review ([README](README.md#owner-choices-between-this-plan-and-the-simplification-proposal-13-december-2026)):** Choice 3: "Pin to brief" lives in the opened passage; a result title opens the passage and each row keeps only "+ Add to context". #13 does not add Pin to every row. Where this overrides the plan below, the decision wins.

## What the user sees

The same query gives different results in the browser and VS Code Workbench, and several search controls stop short of doing what they promise.

| Problem | What happens |
| --- | --- |
| Search types differ | Browser: **Search type** offers Code (default), Documents and Passages. VS Code: **Search for** offers Passages (default) and Code. Both hide the selector inside the closed "Search options · scope and search tools". A document folder searched from the browser returns nothing because it searched code symbols. "Documents" looks up document facts by name, not text. |
| Header search | Enter in the header box can replace the result list with a card "Where does "<query>" come from?" under the title "Find the definition behind the code", whatever the query. The full list moves into a closed section. |
| No continuation | Results can say "Truncated · more results available", but neither host offers a way to load them. |
| Buried reasons | When every folder fails a Code or Documents search, the page says "No folders could be searched. Check the selected folders and try again." The real reason is in a coverage line below. |
| Duplicate result list (VS Code) | A closed section "Result order and pin controls" holds a second, older copy of all results. It is the only place with **Pin to brief**. |
| Project tree "Add to context" (browser) | Adds only line 1 of the file ("Added the first indexed line to context."), often a licence header. "Open cited file" shows only the first indexed line. Both messages appear in a card below all other content. |
| Saved searches and workflow guides (browser) | "Save workflow guide" is disabled because its name field is in a different closed section. Saved-search results and guide outcomes are plain text with no actions. "Run saved search" on an imported record shows nothing. |
| Missing indexes (VS Code) | Lists every unindexed top-level subfolder (`src`, `docs`, `node_modules`, `target`) and never the workspace folder itself. |
| Index this folder (VS Code) | Opens Management **Indexes and sources** with nothing selected. The folder is lost. |
| Local scoring settings (VS Code) | Refuses with "Select an active Workbench search scope to review local scoring." at the top of the page. |
| Unindexed project (browser) | The header search box accepts Enter, but nothing searches; the page still says "This project has no readable index." |
| Ctrl+K hint | Always reads "Ctrl+K", also on a Mac, where Cmd+K works too. |

## Causes

### Search types

- Browser: `useState('code')` (`WorkbenchSearchScreen.tsx:62`), options at `:427-429`, selector rendered only inside the graphical `<details>` (`:477`).
- VS Code: `useState('passages')` (`editorShell.tsx:271`), options at `:391-392`, also inside `<details>` (`:389`).
- Browser "Documents" sends `airk_document_facts` with the query as `name` (`workbenchSearch.ts:438-439`), a name lookup.

### Header search

- Browser: `observation` is computed only when the header ran the search and the result is partial or the role is Developer (`WorkbenchSearchScreen.tsx:79-80`). The header always counts as a header search (`search(command.query, props.graphical, …)`, `:168`). The title becomes "Find the definition behind the code" (`BrowserWorkbench.tsx:325`) and the list moves into "Search results and tools" (`WorkbenchSearchScreen.tsx:535`). It uses the current search type, Code by default.
- VS Code: the header always runs Passages and sets `headerSearch` (`editorShell.tsx:275-279,516`). `selection` is computed for any completed header search, partial or not (`:358-359`), so the card always replaces the list. The only way back to the list is **Search the index and add results to context** inside a closed section (`:377-378`).
- The card heading is fixed in `Selection`, `packages/ui/src/workbench/roleReview.ts:195`.

### No continuation

- Browser: `discloseLimits` adds "Truncated · more results available" when the reply has a cursor (`workbenchSearch.ts:393-398`) but does not keep the cursor.
- VS Code: `projectPassages` builds `searchLimitNote` the same way (`searchProjection.ts:68-69`); the panel keeps no cursor either.
- The Evidence desk ("Load more evidence") and the terminal (`/more`) already page. Search does not.

### Buried reasons

For Code and Documents, a failed read is caught and turned into an "unavailable" coverage row for every index (`workbenchSearch.ts:456-463`). The search does not throw, so the shared summary reports "No folders could be searched" and the reason sits in a member line. Passages searches throw and reach the request error presenter (`WorkbenchSearchScreen.tsx:203-210`). The two paths report the same failure differently.

### Duplicate result list (VS Code)

The webview still contains the pre-1.9 form bank (`packages/vscode/src/workbench/webview.ts:24`), including `#results`, and its inline script renders every result there with **Open**, **Add to context** and **Pin to brief** (`webview.ts:34`). `editorShell.tsx:424` moves `#results` into "Result order and pin controls". The visible cards come from the shared `SearchResult` (`packages/ui/src/workbench/roleSurface.ts`), which has only **Inspect passage** and **+ Add to context**. The form bank also holds a hidden legacy search form, `#coverage` and `#counts` that are updated on every message but never shown. **Open file** does appear on the Current source card after **Inspect passage** (`editorShell.tsx:456`), so fable-VWB-05's "Open only in the old list" is partly wrong; **Pin to brief** is only there. The browser's graphical cards also lack a pin button; it is on the source card (`WorkbenchSearchScreen.tsx:531`).

### Project tree "Add to context" (browser)

`addFile` builds the item with `{first:1,last:1}` and reports "Added the first indexed line to context." (`BrowserWorkbench.tsx:278-292`). `openFile` shows "First indexed line" (`:390-396`). Both write into a `source` card rendered after the main content, with no scroll, focus or busy state. VS Code's tree **Open** opens the verified original in an editor (`panel.ts:493`), so the same label means different things. The VS Code tree file citation is also lines 1–1 (`evidencePanel.ts:434-436`).

### Saved searches and workflow guides (browser)

In `WorkbenchRecipes.tsx`:
- "Save workflow guide" is `disabled={!title.trim()}` (`:295`), but the only **Record name** field is in the sibling "Saved searches and guides" section (`:306`).
- Saved-search results render title, location and text only (`:334-335`).
- Imported "Run saved search" awaits `read('airk_search', …)` and discards the result (`:390`).
- `WorkbenchGuideOutcome.tsx` lists guide findings as plain text.

The component also uses "Workflow guide" as a section title, the same name as the rail's role guide page, for an unrelated feature.

### Missing indexes and Index this folder (VS Code)

- `workspaceIndexes` (`panel.ts:458-487`) lists each non-dot top-level subfolder that no index covers, and never the workspace folder itself.
- The `index` handler calls `deps.openIndexing(root)` when supplied, otherwise `airk.management2.indexes` (`panel.ts:734-737`). `registerWorkbenchVscode` passes `focusIndex` but never `openIndexing` (`packages/vscode/src/workbench/index.ts:39-41`, called from `serviceExtension.ts:588`), so the root is always dropped. A test does supply `openIndexing` (`workbenchSearch.test.ts:920`), which is why this passed.

### Local scoring settings (VS Code)

The `scoring.settings` handler refuses unless a search scope is selected, before opening anything (`panel.ts:713-716`). The legacy "Local scoring settings" button that sends it is in the form bank (`webview.ts:24`).

### Unindexed project (browser)

`BrowserWorkbench` renders the shell's header search unconditionally (`BrowserWorkbench.tsx:401-403`), but `WorkbenchSearchScreen` only exists in the `valid` branch (`:326-389`). Enter issues a command no component receives.

### Ctrl+K

`Shell` prints `h('kbd', null, 'Ctrl+K')` (`packages/ui/src/workbench/shell.ts:89`). Both hosts accept Ctrl or Meta (`BrowserWorkbench.tsx:134`, `editorShell.tsx:293`). Whether VS Code on a Mac intercepts Cmd+K as a chord is unconfirmed.

## Proposed fix

1. **One list of search types.** Define `SEARCH_KINDS` (id, label, one-line description) and the default in `packages/ui/src/workbench/search.ts`. Use Passages as the default on both hosts; it is the only type that works on code and prose alike. Offer Passages, Code and "Document facts by name" on both, with the description under the selector. Move the selector out of the closed section, next to the search box, in the shared `SearchForm`. Add the document-facts route to the VS Code panel.
2. **One rule for the header search.** The header box runs an ordinary search of the current type and shows the normal result list. When the result is partial, show the coverage card as a summary above the list, not in place of it. Title it from the search type ("Search results for "<query>""), never "Find the definition behind the code". Implement the rule once and call it from both hosts. Bind the VS Code header input to the query so it keeps its text.
3. **Add Load more results.** Keep the native cursor in `browserWorkbenchSearch` and in `WorkbenchPanel`. Show a **Load more results** button below the list when a cursor exists, with a busy state, and append the next page. Drop the cursor on any change of query, type or scope. When the reply is cut without a cursor, say "Results were cut short; narrow the search" instead.
4. **Report a whole-search failure as a failure.** When every member of a Code or Documents read fails, return an error carrying the first member's reason, so all three types reach the same presenter, `presentError`. Keep the member rows in the collapsed details ([search-notices-collapse-fix.md](search-notices-collapse-fix.md)).
5. **Remove the duplicate VS Code list.** Add **Pin to brief** to the shared `SearchResult` (both hosts) and move the scored/ordinary order toggle beside the result count. Then delete `#results`, `#search`, `#coverage`, `#counts` and their render code from `webview.ts`, and the "Result order and pin controls" section. Confirm with a clean TypeScript compile and the extension tests that nothing else reads them.
6. **Make tree actions honest.** In the browser, **Open cited file** opens the indexed file in the same inline source view Search uses, scrolled into view and focused, with a busy state. **Add to context** either adds a bounded opening slice, labelled "Add first lines to context" (for example up to 40 lines within the 8 KB read limit), or opens the source view so the user picks lines. Recommended: the source view. VS Code keeps **Open file** for the verified original. The labels say which each host does.
7. **Fix saved searches and workflow guides.** Give "Save workflow guide" its own **Guide name** field beside the button. Render saved-search results and guide findings with the shared `SearchResult` actions (Inspect passage, + Add to context, Pin to brief), keeping each row's citation. Show the result of an imported "Run saved search". Rename the recipes section "Saved searches and guides" and its first section "Reusable read plan", so it no longer shares a name with the rail's Workflow guide.
8. **List missing folders sensibly.** When no index covers a workspace folder, list that folder once and not its children. When it is covered, list uncovered children but skip ignored folders such as `node_modules` and `target`. Use the indexer's ignore rules if the extension can read them; otherwise a short fixed list, decided in the fix.
9. **Keep the folder on Index this folder.** Pass an `openIndexing(root)` to the panel in `registerWorkbenchVscode` that opens Management **Indexes and sources** in its add view with `root` filled in, as the browser's `IndexLibrary` already accepts (`params 'root'`).
10. **Let Local scoring settings open without a scope.** Open the Management scoring page always; skip only the scope-bound refresh when no scope is selected. Move the button out of the form bank into the scoring status line.
11. **Disable header search on an unindexed project.** Pass no `search` slot, or a disabled input, when `valid` is false, with the placeholder "Index this project to search" and the existing **Open Index Library** action beside it.
12. **Show the right shortcut.** Let each host pass the key label to `Shell`: "⌘K" on macOS, "Ctrl+K" elsewhere.

## Tests

- A shared test that both hosts render the options in `SEARCH_KINDS`, with Passages selected first. Write the expected list out.
- DOM tests on both hosts: a header search with a complete result shows the normal list; with a partial result it shows the summary above the list; the title never reads "Find the definition behind the code".
- Port tests: a reply with a cursor shows **Load more results**, which appends the next page; changing the query clears it.
- A port test that a Code search with every member failing raises the first member's reason.
- A VS Code DOM test that no `#results` element exists and that a result card offers Pin to brief.
- A browser test that tree **Add to context** never adds a 1–1 item, and that tree open moves focus to the source view.
- Browser recipe tests: the guide name field enables Save; saved-search and guide rows offer Add to context; imported Run saved search shows results.
- A panel test with a real `registerWorkbenchVscode` that Index this folder passes its root to Management.
- Panel tests that `scoring.settings` opens Management without a scope, and that `workspaceIndexes` lists an uncovered workspace folder once.
- A browser test that the header search is disabled on an unindexed project.

## Owner decisions

1. The shared default search type (step 1 recommends Passages).
2. Whether tree **Add to context** adds a fixed opening slice or opens the source view for selection (step 6 recommends the source view).

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| OPUS-006 | Opus | major | Search types and header search differ between hosts |
| AGY-BW-06 | Antigravity | major | Browser defaults to Code with the selector hidden |
| fable-VWB-15 | Fable | minor | Search type lists differ: Passages/Code vs Code/Documents/Passages |
| SOL-010 | Sol | minor | "Documents" searches document facts by name |
| fable-BWB-04 | Fable | major | Browser header search swaps in a definition card on partial or Developer results |
| fable-VWB-04 | Fable | major | VS Code header search always replaces the list with "Where does … come from?" |
| SOL-034 | Sol | minor | "Find the definition behind the code" labels any query |
| SOL-007 | Sol | major | Browser promises more results with no continuation |
| SOL-027 | Sol | major | VS Code capped result list has no continuation |
| SOL-009 | Sol | major | Code and Documents bury why no folder was searched |
| OPUS-018 | Opus | minor | "Result order and pin controls" holds an older copy of the results |
| fable-VWB-05 | Fable | major | Pin to brief exists only in the hidden duplicate list (Open file is on the source card) |
| fable-VWB-22 | Fable | minor | Hidden legacy search form, coverage and counts still rendered |
| grok-025 | Grok | minor | Graphical result cards lack the pin action the plain cards have |
| AGY-VS-06 | Antigravity | major | Hidden duplicate result list is the only place with Pin to brief |
| AGY-BW-08 | Antigravity | major | Tree Add to context attaches line 1; messages drawn at page bottom |
| ASTRA-009 | Astra | major | Tree Open and Add select only the first line |
| OPUS-010 | Opus | major | Tree file actions add or show only the first indexed line |
| fable-VWB-21 | Fable | minor | Tree file citation is fixed at lines 1–1 |
| SOL-018 | Sol | minor | Same tree label opens a first-line preview in the browser, the original in VS Code |
| COP-M08 | Copilot | major | Tree open/add result drawn after all content with no focus or busy state |
| AGY-BW-07 | Antigravity | major | Save workflow guide name hidden; imported saved search discards result; rows display-only |
| ASTRA-017 | Astra | major | Save workflow guide depends on an input in another closed panel |
| SOL-020 | Sol | major | Save workflow guide needs a name from a different disclosure |
| ASTRA-018 | Astra | major | Saved-search results are unusable text rows |
| ASTRA-049 | Astra | major | Workflow guide outcome rows cannot be selected or attached |
| SOL-047 | Sol | major | Guide results have locations but no source actions |
| fable-VWB-13 | Fable | minor | Missing indexes lists every unindexed subfolder, never the workspace folder |
| ASTRA-002 | Astra | major | Index this folder loses the chosen folder |
| fable-VWB-12 | Fable | major | `openIndexing` never supplied, so Index this folder opens a generic list |
| OPUS-023 | Opus | minor | Local scoring settings button refuses without a search scope |
| SOL-017 | Sol | major | Header search stays live on an unindexed project |
| grok-012 | Grok | major | Unindexed project notice gives no way forward; search not gated |
| ASTRA-046 | Astra | cosmetic | Keyboard hint always says Ctrl+K |
