# Collapse long search notices above Workbench results

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: defect recorded on 13 December 2026 for 1.9.1, and extended the same day from the seven-agent UI audit to include the search-limit, withheld-scoring and missing-index blocks. No code has changed. The owner approves the fix before work starts.

## What the user sees

In the VS Code Workbench, the owner searched munarium for "server" with **Search for: Passages**. Above the first result the page showed, one paragraph each:

- "32 matches in 1 folder searched. Some folders or results could not be included."
- "Truncated · results are incomplete"
- the folder summary: "munarium · Indexed version 30 · Couldn't confirm whether the index is up to date · Partly searched (semantic coverage incomplete) · Some results omitted · Text verification incomplete"
- about 25 lines of the form "Partial source outline · server/src/munarium-server/src/dashboard/states.rs", one per source file;
- "10 of 32 passages scored." twice.

The results start about two screens down. The notices matter for an audit, but the user has to scroll past them on every search to reach the results.

## Cause

After a search, the Workbench reads an outline of each result's source file to give passages better titles (`enrichPassageOutlines`, `packages/ui/src/workbench/search.ts`, up to `MAX_OUTLINE_SOURCES` = 32 sources). For each source whose outline came back partial it adds a note, "Partial source outline · <path>". If the read failed, the note is "Source outline unavailable · <path>". Every note is shown as its own paragraph, in full, with no limit and no grouping:

- VS Code: `state.outlineNotes?.map(note => <p>…)` in `packages/vscode/src/editorWebview/editorShell.tsx`, between the folder summaries and the result list.
- Browser: `workbenchSearch.ts` appends the outline notes to `result.notices`, and `WorkbenchSearchScreen.tsx` shows each notice as a `<p>` in the coverage block.

On an index whose semantic coverage is still incomplete, as on the laptop while the vector build was running, nearly every outline is partial, so nearly every source adds a line.

The audit found three more blocks in the same place in VS Code (`editorShell.tsx:400-407`): `state.searchLimitNote` ("Truncated · results are incomplete") and `state.scoringWithheld` as separate paragraphs, and the **Missing indexes** list, moved in from the legacy form bank by `<Controls ids="missing …"/>`, between the notices and the first result. In the browser, the truncation note is one of `result.notices` and **Missing indexes** sits inside the same coverage block (`WorkbenchSearchScreen.tsx:431-447`).

"10 of 32 passages scored." appearing twice is probably a separate small defect. `editorShell.tsx` renders `searchScoringSummary(state.codeScoring)` directly and then renders `Controls`, whose IDs include `codeScoring` again. This needs confirming in the fix.

## Proposed fix

1. **Keep one summary line visible.** Show the search status (matches, folders, and whether results are partial or truncated) as one line, followed by the results.
2. **Put the details in a collapsed section.** Group the truncation note (`searchLimitNote`), the withheld-scoring note (`scoringWithheld`), the per-folder summaries, the outline notes and the scoring notes under a closed `<details>` element. Its summary should count what is inside, for example "Search details · 1 folder partly searched · 25 partial source outlines". The user expands it to see everything. No information is removed. The audit record and **Technical details** keep the full lists.
3. **Group the outline notes.** Inside the section, show one line, "Partial source outlines (25)", that expands to the file list, and the same for "Source outline unavailable". Each path stays listed once.
4. **Show each status once.** Remove the duplicate "N of M passages scored." line.
5. **Apply the same layout in the browser and in VS Code.** Both build their notes from the same shared code (`packages/ui/src/workbench/search.ts`), so the grouping belongs there, with each surface only rendering it. That keeps the two views identical, as AIRK's rule for shared reads requires.
6. **Do not hide warnings that change what the user should do.** A missing index ("Index this folder") and a failed search stay visible outside the collapsed section. Show **Missing indexes** as one line, such as "3 folders are not indexed · Show", placed after the results summary rather than between the notices and the first result. [search-consistency-fix.md](search-consistency-fix.md) covers what that list contains and where **Index this folder** goes.

## Tests

- A unit test for the grouping helper: 25 partial outlines and 2 unavailable outlines produce two groups with those counts and every path once.
- DOM tests for both Workbench surfaces: after a partial search, the details section is closed, its summary shows the counts, the first result is within the first screen at 1080 pixels high, and expanding the section shows every note.
- A test that "passages scored" appears once.
- A VS Code DOM test that the truncation and withheld-scoring notes appear inside the details section, and Missing indexes as a single line.
- A screenshot pair (collapsed and expanded) for owner approval before implementation.

## Findings covered

The defect above was recorded from the owner's report. These audit findings confirm or extend it.

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| grok-known-04 | Grok | major | Every notice is a full paragraph; "passages scored" twice; results two screens down |
| OPUS-049 | Opus | major | `searchLimitNote`, `scoringWithheld` and Missing indexes also sit above the results |
| AGY-VS-06 | Antigravity | major | Confirms the duplicate scoring notice (its duplicate result list is in [search-consistency-fix.md](search-consistency-fix.md)) |
