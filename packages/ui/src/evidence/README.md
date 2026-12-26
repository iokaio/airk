# The shared Workbench

This folder holds the Workbench that the browser and VS Code both show: the tabs **Overview**, **Find** and **Map change**, the preview beside them, and the "Where to search" view. A host mounts it with `mountWorkbench` from `mount.ts`. It passes its own `h` and `render`, because this folder has no dependencies.

The service does all ranking, filtering, counting and checking. The views show its totals, gaps and freshness as it gives them. They never correct or complete them.

| File | What it holds |
| --- | --- |
| `boundary.ts` | What the views accept: a relative path, the shape of a reply, and a preview that answers for its own file |
| `host.ts` | `EvidenceHost`, the only way out: reads, scopes, groups, refresh, clipboard, Help and navigation. Also `Opening`, the question that the CLI or the editor passes in |
| `wire.ts` | The request and reply types of `evidence.read` and `evidence.locations` |
| `expression.ts` | The Find expression operation and translation of Core's UTF-8 spans for DOM selections |
| `expressionSuggestions.ts` | Find's combobox and its edits of the expression draft using Core's vocabulary |
| `queryBuilder.ts`, `queryBuilderView.ts` | The expression fields the dialog can edit, and its native format preview |
| `controller.ts`, `state.ts` | What the user asked, what came back, and the order of events between the two |
| `selection.ts` | Locations: whole folders, "this repository", subtrees and exclusions |
| `words.ts`, `locator.ts`, `rows.ts` | Native values as words: freshness, reasons, positions, problems |
| `markdown.ts`, `command.ts` | The text of citations and briefings, and the equivalent CLI command |
| `frame.ts`, `overviewView.ts`, `resultsView.ts`, `previewView.ts`, `whereView.ts`, `view.ts`, `icons.ts` | The views |
| `mount.ts` | Drawing, the width at which one column starts (720 px), and focus |
| `evidence.css` | Every style, under `.ev`, in light, dark and high contrast |

## Rules that a change must keep

- A late reply never replaces a newer one. One signal covers a whole question: its pages, the return to a kept view and the preview that follows. A newer question ends all of it. Each tab has its own preview.
- Lost access has one transition, whichever call noticed it: a refusal, a success that was cut off, or a 401 that nobody can read. It removes the rows, panes, dialogs, names, tokens, folder list and previews of every tab. The user's own question stays.
- A hidden page keeps its rows in memory, under a cover. Until one fresh read is admitted nobody can see, read out or reach any of it, and an open dialog is closed. After that the same page is there again, and nothing is replayed. An index that changed meanwhile is read again, and the page says so. The answer about the results says nothing about "Where to search", which can start from another folder: its lists are read again under the cover, and then its draft, open branches and position are as before.
- A page that leaves drops its evidence. Back, Forward, Help and a new page load start from the kept view: the question, the choices, up to 20 pages and the checked rows. The page says what it could not bring back.
- A preview sends the context of its list back unchanged. The service compares only the folder that holds the file. A reply for another folder, file or revision is not shown.
- A branch of the location tree is compared only with the revisions of the folders that it names.
- An exclusion that cannot be placed is shown and blocks **Apply** and **Save** until the user settles it. It is never dropped.
- The arrow keys of a closed list choose each mode that they pass. "Entire selection" ends only where the user stops at a mode that includes a place.
- Exact zero, an unknown total, a lower bound, a cut read and an old list have five different texts.
- A list never mixes two revisions. When the index changes or a page expires, the rows stay, marked, until the user loads the current ones.
- The view that is kept for a return holds the question, the choices, the revisions and row numbers. It holds no path, hash, position, target name, excerpt or page token of a reply. Row numbers count only at the same revision. Sign-out clears every kept view.
- The text that is previewed is the text that is copied. Copying needs no new read, and it stops when access is lost.
- The state line says nothing about the present while the service is away. It gives the time of the last check. The results stay. "Away" from the host holds until the host takes it back or a request that began later succeeds. A reply that ends access clears the page before anything else is drawn.
- A finished refresh reads again only an answer that used the refreshed folder. A refresh whose answer was lost is unknown, not failed.
- The copied command asks for the request that was sent. Before the first one there is no command. When a shell cannot carry it exactly, the page says so and offers no command.
- Citations and Map change rows show the file path (not only the bare file name) in visible text and screen-reader labels, so files that share a name stay distinct.
- Two relationships are the same row only when everything about them is the same, with their guard, rule and citations.
- An end of a relationship without a check says so in the row. A map request cannot name a folder, so the page asks which location is meant when several folders hold the target, and when the answer is for another folder than the one where the user started. That answer is not shown. A lookup that a limit ended is called incomplete, never ambiguous.
- The overview keeps the service's order. It never picks a stronger claim and never joins a second page to the briefing.
- A view that the service does not serve yet says so.
- Indexed text is data. Nothing here writes HTML.
- Identifiers, operation names and error codes stay out of the views. The full revision is shown only in Details and in the copied citations.

## Hosts and checks

A host calls `suspend` when its page is hidden or goes away, `resume` when it is back, and `endSession` at sign-out or when another session begins. `suspend` returns after the cover is on the page. A host that knows that the service stopped or came back calls `serviceAway`. The views also notice it from their own calls.

The browser host is `packages/admin/src/evidenceHost.ts`, and its page is `WorkbenchPage.tsx`. The tests are `packages/ui/test/evidence*.test.mjs`, `packages/admin/test/evidenceHost.test.mjs` and `packages/admin/test/workbench*.dom.test.mjs`. `scripts/ui-review/workbench-captures.mjs` draws every designed view from fixture replies.
