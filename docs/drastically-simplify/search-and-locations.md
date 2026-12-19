# Search, locations and evidence for AIRK 1.10.0

[Plan and decisions](../drastically-simplify.md) · [Design gallery](README.md) · [Installer sequence](implementation-plan.md#internal-installer-sequence)

## Search selected repositories and subfolders

**Index a parent once. Choose where to look for each question. Save a useful selection as a group.** A folder is an approved indexing location. A repository is a detected boundary inside it. A project in the [profile](project-profile.md#how-airk-identifies-a-project) can occupy part of a repository or span several. All three help navigation. Reads stay within the user's authorized folders. Agent endpoints also enforce [shared MCP availability](mcp-and-skills.md#shared-mcp-availability).

Suppose a user indexes `D:\work` as **Work**. This example uses one index, separate from the three-folder Payments example.

```text
Work/
  apps/
    payments-api/             Git
      src/
      fixtures/demo/          nested Git
    payments-ui/              Git
    payments-api-old/         Git
  specs/
    Payments/                 ordinary folder with workbooks
      Drafts/
  archive/                    ordinary folder
  notes.md
```

For “Where is PAY-1047 implemented and specified?” select **payments-api** as a repository and **specs/Payments** as a folder. Exclude **Drafts**. AIRK ranks matches from the API and current workbooks together. The demo, old checkout, UI, archive and root notes stay out. Add **payments-ui** to investigate a display issue. For a review of everything under `apps`, choose that folder instead.

### Choose locations in Workbench

- Put **Where** next to the query in the browser and VS Code. Start with the current approved folder or group. Show **Entire selection** explicitly. Open a searchable tree with **All folders** and **Repositories** views. Show the full relative path and owning folder for duplicate names. Load children on demand.
- Check one or several locations. A repository row offers **This repository** or **Entire subtree**. A folder row offers **Include subtree** and **Exclude subtree**. Show partial checks on parents and a summary such as **Work · 1 repository + 1 folder · 1 exclusion**. Let users remove individual choices. Clearing the last inclusion leaves **Apply** disabled until they choose a location or explicitly select **Entire selection**.
- In VS Code, **This repository** and **This folder** can start from the active file. Offer matching components from the profile as shortcuts to review their actual paths. Markers and language hints help people choose. They never add locations silently.
- **Save as group** stores the locations and exclusions. Admin shows the same membership for review and editing. Keep the query, sort and file filters independent. **Clear filters** keeps the locations. **Copy CLI command** preserves both, with quoting for the selected shell. See the [CLI examples](cli.md#search-and-save-locations-from-the-cli).
- Changing locations starts a fresh search and clears earlier pages and selected citations. When nothing matches, show the searched locations and offer to edit them. Never retry against a broader parent automatically.

### Resolve one selection for every reader

1. **Discover from the published index.** The [current marker check](../../crates/airk-kernel/src/source_observations.rs) inspects a root and optionally its immediate children. Extend discovery along already eligible directories during indexing so deeper repositories appear too. Use bounded evidence from `.git` directories and valid marker files, including possible worktrees or submodules. Never execute Git, follow marker targets or aliases, expose private target paths or turn Git metadata into search results. Keep ordinary directories selectable even with no manifest or Git metadata.
2. **Give the two choices precise meanings.** A subtree includes eligible descendants across repository boundaries. A repository includes files whose nearest detected repository is that exact root. A nested checkout needs its own checkmark. Keep files outside repositories searchable by folder. If boundary evidence is incomplete, withhold uncertain branches from repository results and report the gap. A missing or unresolved requested repository cannot silently become a subtree.
3. **Resolve within access first.** Reuse the catalog's [root-qualified path matching](../../crates/airk-core/src/index_catalog.rs) and [reviewed selection](../product/interfaces/combined-reads.md). Intersect the allowed base with the union of included repositories and subtrees, then subtract excluded subtrees. With exclusions alone, start from the selected base. An invalid or empty resolved inclusion list never means “all.” Match whole path components so `payments-api` cannot select `payments-api-old`. Collapse overlaps by source identity and locator. Keep independent checkouts distinct.
4. **Apply the selection before retrieval.** Compute profiles, relationships, candidate limits, ranking, totals and pages within it. Intersect result filters before ranking. Preserve original document locators. A dependency outside the selection is unchecked. Do not fetch it or disclose restricted names, counts or snippets. Recheck the same limits when following a citation, copying results or exporting a review.
5. **Keep saved groups predictable.** Store stable folder identities, relative locations, selection modes and exclusions. Resolve against current authorized publications on each new search. A subtree intentionally tracks new children. A repository continues to stop at nested boundaries. If a saved location disappears, a root is replaced or a repository boundary is lost, stop and require review. Retain exclusion rules even when the excluded directory temporarily disappears. Never rebind by basename. Pin the resolved selection, group revision and publication revisions for each page sequence. Reject a changed selection or stale continuation.
6. **Keep indexing separate.** A location choice changes reads only. It cannot recover an ignored file, create an index, change watching or shrink storage. To keep material out of the index use Admin exclusions or approve narrower roots. Show unavailable coverage separately from zero matches.

For MCP and equivalent HTTP reads, intersect the authorized base with [shared MCP availability](mcp-and-skills.md#shared-mcp-availability) first. The client's default group or folder selects a starting point. Within that selection, `project_overview` can list available locations and each read can narrow them further. A different client configuration can select other enabled locations. Editing a group never enables a folder or cancels a shared exception. Recompute new searches after a group edit and reject old continuations. Only Admin and the management CLI can change groups or availability.

## Index freshness and source verification

A developer adds a new test after indexing. The four citations on screen can all still match the saved files. The test can still be missing. Keep three answers distinct in Workbench, the CLI and MCP.

- **Index freshness.** When did AIRK last account for saved file additions, edits, moves and deletions in the selected locations?
- **Search coverage.** Which requested locations and file types could AIRK actually examine? Keep exclusions, skipped formats, unavailable members, extraction limits, remaining pages and budget cutoffs visible.
- **Source verification.** Does this specific indexed span still match the saved original? Keep the verification outcome and observation time with the citation. Unsaved buffers are outside this check.

| What the user sees | When to show it | What to offer |
| --- | --- | --- |
| **Index current** | A completed reconciliation covers the selection as of the displayed check, with no known outstanding change at that point. | Show the time. An older publication alone cannot establish this status. |
| [Changes detected](browser-changes.png) | Known changes have yet to reach the active index. Only show a count when known and authorized. | Keep older results labeled and offer **Refresh**. |
| [Refreshing](refreshing.png) | An incremental job is reconciling the selected indexed folders. | Keep the last usable results, job progress and cancellation visible. |
| [Freshness unknown](unknown.png) | AIRK lacks reliable evidence since the last check, including an unwatched interval, interrupted scan or missed events. | Show last index time and **Refresh**. Do not silently start a watcher. |
| **Source verified** | A citation's supporting bytes matched the saved source during this read. | Show this alongside any index warning. Keep changed, missing, moved and unchecked distinct. |

With watching off, show a dated snapshot. If continuity since reconciliation is unknown, say so. With watching on, a loss of event coverage requires reconciliation before returning to current. Report mixed groups per indexed folder. Surface any gap affecting the requested answer instead of averaging it away. Do not expose excluded filenames or change counts.

**Refresh** runs an incremental indexing job using existing permissions. Keep the previous publication while it runs. After success rerun the same read from page one, preserving Where, the question, sort and filters. Discard old continuations and reconcile citations before copying. On failure or cancellation, show what is still available and why the saved search state is incomplete. Recheck access before delivery.

Indexing operates on whole indexed folders. A saved subset never authorizes changes to its parent. For a partial group or narrower selection, offer a separate, explicit whole-folder refresh to an authorized user. Keep the read narrowed when returning. Otherwise show how to ask the folder owner. The [CLI rules](cli.md#refresh-before-a-read) keep refresh out of read-only batches and MCP.

## Search and Map change

Use one Rust implementation behind the CLI, VS Code, service web UI and MCP. Split identifiers across case and separators while preserving exact spellings. Prefer an exact ID or symbol, then structural references, relevant fields such as headings and headers, lexical matches and explicit project aliases. Keep spelling matches visible when expanding a term. Use a stable tie-break by authorized root, path, original locator and evidence identity.

Map change starts with strong, distinct roles where available. Prefer the definition or edit site, a supported consumer, a relevant test and the governing document. Suppress duplicates. Return fewer rows when evidence is thin. Each result shows why it matched, its original location and whether it was checked. Label naming guesses and unrun tests. Never manufacture a summary or infer safety from an empty list.

### Why a result is here

Show the role, the evidence for that role, an original locator and the verification status. Use the same language in compact rows, detail, copied citations, JSON and MCP. Keep matched text distinct from evidence of a relationship. Omit confidence percentages.

| Example | Role | Basis to show |
| --- | --- | --- |
| Exporter · `src/csv.rs:89` | Edit site | **Observed assignment**. The writer puts the submission date in column two. |
| Specs · `Payments.xlsx`, `Payouts!D18` | Requirement | **Documented definition**. The workbook specifies bank posting date. |
| Exporter · `checks/test_csv_export.py:27` | Test | **Source check**. This assertion checks spelling. No test ran. |
| Importer · `tests/payout.rs:31` | Possible consumer | **Inferred from fixture**. Shared field position suggests a dependency. |
| No end-to-end result | Compatibility | **Unknown**. State what evidence is missing and which check could resolve it. |

Open the supporting locations from each result. A literal reference or explicit ID proves a reference or mention. It cannot establish compliance by itself.

### Sort, filter and continue

| Control | Proposed behavior |
| --- | --- |
| **Where** | [Choose repositories and folders](#choose-locations-in-workbench) within a folder or group. Keep this selection visible when filters are cleared. |
| **Sort by** | **Best match** is the default, with role diversity for Map change. **Code first** and **Documents first** promote those matches while retaining the rest. **By category** groups Code, Tests, Configuration, Documents and Miscellaneous. **File path** orders by root, path and location. Break category ties by relevance. |
| **Filter** | Offer **Code only**, **Hide documents**, category checkboxes, languages and include or exclude file types. Examples include excluding `.md` and `.mdx`, limiting results to `.rs` and `.ts`, or selecting only `.xlsx`. Show the active count, removable chips and **Clear all**. |
| **Results per page** | Start at **4** for Map change and **8** for Find. Remember the user's choice of 4, 8, 12 or 20. **More** appends the next page without losing selection, scroll position or earlier results. Show exact totals only when known. |
| **Preview citations** | Show exactly the selected, visible citations as copyable Markdown with scope, revisions and gaps. Identify the subset, active filters and further pages. Clear hidden selections when filters change. Keep the complete authorized native reply and retry details inspectable. Nothing is sent. |

A test has a role and a file type. Group test code once under Tests, include it in Code only and allow Tests to be excluded independently. Put unclassified items under Miscellaneous. Combine selections within a dimension with OR, across dimensions with AND, and let explicit exclusions win. Match normalized literal suffixes case-insensitively, including compound suffixes. Hiding Markdown leaves other documents searchable. Filters affect this query only. Folder exclusions change indexing and belong in Admin.

Extend [native search filters](../../crates/airk-core/src/search_filters.rs), which already handle language, evidence kind and an excluded path prefix. Apply scope and filtering **before** ranking, deduplication and pagination. Sorting four rendered rows would miss stronger results on later pages. For bounded scans disclose any incomplete ordering or coverage. Show “No matches with these filters” and a clear action when filters hide everything. Keep a visible warning if a filter hides possible contracts or tests.

The [existing Find and Related contracts](../../crates/airk-core/src/agent_assist/CONTRACT.md) limit results. A count of omitted locations cannot resume a search. Bind an opaque continuation to query, scope, revisions, sorting, filters and page settings. Recheck access on every read. Reset on control changes and offer refresh on revision changes. Never combine old and new pages silently. Test a match beyond the first page, equal scores, duplicate roles, revoked access, stale data and a budget cut through every retained transport.

## Keep Office requirements searchable

Keep source, text, Markdown and structured configuration support. Retain DOCX, PPTX and XLSX. Retire PDF indexing and OCR. Report unsupported formats and skipped files during approval and diagnostics so an omitted PDF cannot look like a clean search.

| Format | Open and search by |
| --- | --- |
| DOCX | Heading path, paragraph, table, row and cell context. Preserve original block and row ordinals without inventing page numbers. |
| PPTX | Presentation-order slide number, title and extracted text. Disclose unavailable notes, charts and image text. |
| XLSX | Workbook, sheet, row, column letter, unambiguous header, A1 cell or range, requirement ID and phrase. Show the header and requested cells with their addresses. |

[Spreadsheet extraction](../../crates/airk-ingest/src/spreadsheets.rs) and [document reads](../../crates/airk-kernel/tests/read_document.rs) already support important parts of this workflow, including exact sheet and range reads. Extend discovery so someone can find `PAY-1047` without knowing the workbook, then select **Acceptance criteria** in the matching row. Where headers repeat or a sheet has multiple tables, present the candidate ranges and use explicit coordinates until resolved. Do not infer a blank cell's value from a merge or return adjacent cells outside a requested range.

Keep formulas and cached values distinct. Never recalculate, run macros or fetch external references. Report extraction limits separately from page limits. Show a precise read-only preview when an editor cannot navigate to the native Office location, with **Open original** and **Copy location**. A missing implementation link means “no reference found in the searched scope.” It leaves actual coverage unresolved.

## Later pilots

These concepts are outside the 1.10 command surface and release criteria.

### Save a search

A [saved search](pilot-search.png) remembers the question, location selection or group reference, filters and ordering. A group only remembers locations and exclusions. Save locally on explicit request. Keep results, excerpts, grants and continuations out of this definition. Resolve access again each time. Show changed membership for review before expanding, and stop when a referenced group is missing.

Try `rk search --saved "Payment requirements"` for a frequently repeated search over Payouts, restricted to XLSX and DOCX and sorted documents first. Compare time and errors with selecting the group and filters directly before committing to a saved format.

### Review a list of changes

Start with [a supplied path list](pilot-paths.png), for example `rk map --paths changed-files.txt --in group:Payments`. Use a bounded, user-provided list of literal indexed paths, one per line. Require a folder qualifier for multiple roots. Reject escaping or unauthorized entries before reading sources. Treat deleted or unpublished files as gaps. Do not run Git, accept shell syntax, upload patches or collect edits.

Return likely consumers, test candidates, requirements and shared contracts. Collapse duplicate citations while retaining which input paths led to each result. Explain missing checks. Compare with separate reads via `airk batch`. Consider an optional `airk-review-change` guide only after the workflow helps. Defer `--changed` and `--staged` until a separate decision on Git access and staged versus saved content.
