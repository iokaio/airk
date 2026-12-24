# AIRK 1.9.0 UI simplification proposal

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

AIRK 1.9.0 puts too much in front of someone who wants to choose a project, search it, inspect one result and send it to an agent. This proposal covers 69 UI layouts, rates the 68 that ship for busyness and makes 181 recommendations, S-001 to S-181, to keep, merge, move, conditionally show or remove controls. It is a static review of the 1.9.0 source: nothing was run. A Codex Astra agent wrote the first draft; Claude Fable 5.2 then checked it against the code and the [1.9.1 remediation plan](README.md), corrected eleven facts and changed about thirty recommendations ([Review notes](#review-notes)). The owner decides what 1.9.1 does.

## Executive summary

**Impact scores and the 1.9.1 plan.** Every recommendation is scored for user impact in [User impact scores](#user-impact-scores): 12 High, 29 Medium, 74 Low and 11 None or negative, plus 55 Keep. Its interactions with the 1.9.1 remediation plan, including 13 conflicts the owner must decide, are in [Effect on the 1.9.1 plan](#effect-on-the-191-plan). Before-and-after mockups of the ten screens these changes affect most are in [simplification-mockups](simplification-mockups/README.md).

### The five busiest screens

| Rank | Screen | Why | Recommendations |
| --- | --- | --- | --- |
| 1 | Browser Workbench · Search ([W1](#w1), [W2](#w2), [W3](#w3)) | A 19-entry rail, two query fields, a conversation column that is always open, three buttons per result, and a second six-button navigation row inside "Search options". | S-067–S-078 |
| 2 | VS Code Workbench · Search ([E1](#e1)) | The same shell, plus a second, older list of every result behind "Result order and pin controls" with three more buttons per hit. A search from the header replaces the result list with a card. | S-112–S-115 |
| 3 | Browser Workbench · Saved records ([W10](#w10), [S3](#s3)) | Six tasks stacked on one page: six menus, four inputs and five buttons before any record. | S-096–S-098, S-145–S-147 |
| 4 | VS Code Management · Agents ([E4](#e4)) | Two menus, five buttons and six disclosures, each opening another workflow. A user who wants to connect one agent meets the tools for maintaining the installation. | S-122–S-124 |
| 5 | Browser Workbench · Agent conversation ([W11](#w11)–[W14](#w14)) | Three tabs, two checkboxes (one permanently disabled) and six buttons. The write folder, the permission and the write warning are each stated twice. | S-099–S-109 |

### The ten highest-value changes

| # | Change | What the user keeps | Recommendations | In the 1.9.1 plan already? |
| --- | --- | --- | --- | --- |
| 1 | One query field and one result list in Search | The query, the scope, the original source location, the passage opened in place, add and pin | S-071–S-073, S-112, S-113 | Partly: #13 removes both duplicate lists and keeps two query fields |
| 2 | Remove the six-button row in "Search options" | Every place it reached, through the rail | S-076 | Yes: #16 |
| 3 | Cut the rail from 19 entries to 7 | "Search", "Evidence", "Context", "Activity", "Records", then "Management" and "Help"; old addresses still work | S-065, S-067 | No. #16 keeps the entries and gives each an address |
| 4 | One Project selector | The project name, its covered folders, and the agent's working folder shown separately when it differs | S-064, S-068, S-114, S-139 | Partly: #5 chooses the word |
| 5 | Make "Saved records" a list | Type, title, filters and paging; decisions, run history and transfer as explicit actions | S-096, S-097, S-145 | No |
| 6 | Keep Chat open (collapsible) and simplify the composer | The draft, a visible Chat control, Preview and explicit Send, the write warning | S-070, S-099, S-101, S-106 | Partly: #7 makes the composer say why it is disabled |
| 7 | Remove sample content and role launchers from Search | Every review, opened from "New review" or from its evidence | S-078, S-088, S-117, S-150 | Partly: #9 removes the sample text and keeps the launchers |
| 8 | Replace the export banks with one "Export…" | The same bytes, formats and row selection, with an honest subset label | S-120, S-142 | Partly: #20 for VS Code Management |
| 9 | One status line and one Details per result | Partial, stale and failed states stay visible; everything else is one click away | S-075, S-143 | Partly: #14 for Search |
| 10 | Make Agents answer "can I use this agent here?" | Installed, connected, signed in, and the one next action; settings on the agent's own page | S-049, S-122, S-124 | Partly: #8 and #20 |

Items 2, 7 and the removals in step [P-1](#plan) are small and safe. Item 3 is the largest single change and should be decided before 1.9.1 #16 builds addresses for rail entries it would remove.

### Decisions needed from the owner

Twelve decisions shape the work; the [full table](#decisions) gives each recommendation and its trade-off. The ones that block the most:

- **D-10 and the rail.** Seven rail entries, with the Evidence desk kept (S-067).
- **D-04.** Reviews open from Records and from their evidence, not from launchers on Search. 1.9.1 #9 recommends the opposite.
- **D-03.** Decided by the owner on 13 December 2026: Chat stays open by default beside Search, and the user can collapse it.
- **D-02.** "Project" as the one word, which 1.9.1 #5 also asks.
- **D-09, D-08, D-11.** Three places where this proposal removes something a 1.9.1 item would repair or keep: the canned-prompt buttons, the terminal's tab strip, and the side bar that opens the Workbench by itself.

## How to read this document

**Layouts and identifiers.** Layouts are numbered M1–M27 (browser Management), W1–W15 (browser Workbench), E1–E10 (VS Code), S1–S7 (shared UI, no hyphen) and T1–T10 (terminal). Recommendations are numbered S-001 to S-181 in document order and each sits in a table with the same six columns. Cross-cutting changes are X-01 to X-08, features to cut or defer F-01 to F-09, plan steps P-1 to P-9 and owner decisions D-01 to D-12.

| Section | Layouts | Recommendations |
| --- | --- | --- |
| [Browser Management](#browser-management) | M1–M27 | S-001–S-066 (66) |
| [Browser Workbench](#browser-workbench) | W1–W15 | S-067–S-111 (45) |
| [VS Code](#vs-code) | E1–E10 | S-112–S-138 (27) |
| [Shared UI](#shared-ui) | S1–S7 | S-139–S-157 (19) |
| [Terminal Workbench](#terminal-workbench) | T1–T10 | S-158–S-181 (24) |

**Recommendation types.** Keep: leave it. Merge: combine with another control that does the same job. Move: to another screen, or behind "Advanced" or Details. Show only when relevant: appear when the control can act. Remove: delete it; the row says what is given up. After review there are 54 Keep, 51 Merge, 32 Move, 29 Show only when relevant and 15 Remove (181). The first draft had 50, 56, 34, 29 and 17 (186).

**Evidence and its limits.** The review is of commit `d947f801c` on `main`, the 1.9.0 source. Runtime behaviour, pixel layout and usage are unconfirmed. "Today (verified)" means the reviewer read the code and the inventory matches. "Labels spot-checked, counts unconfirmed" means the quoted labels exist in the source and the control counts are the first draft's. Some 260 quoted labels were checked this way.

**Rules every recommendation obeys.** They come from [AGENTS.md](../../../../AGENTS.md#L34) and are why "Details" appears so often.

- A read keeps its provenance, original location and revision, readiness, per-index coverage, limits, continuation, and error and retry details in every view, copy and export. These may move behind one Details disclosure. They are never deleted.
- Truncation and subsets are disclosed. A partial, stale or failed result says so outside Details.
- A send is previewed and then explicitly confirmed. An intended working folder is never presented as an enforced write boundary.
- Wire shapes and saved formats do not change without a recorded contract decision.
- Destructive and uncertain operations keep their review, their exact target and their recovery.

**1.9.1 references.** "1.9.1 #16" means item 16 in the remediation plan's fix order:

| # | Document | # | Document | # | Document |
| --- | --- | --- | --- | --- | --- |
| 1 | [setup readiness and first run](setup-readiness-and-first-run.md) | 8 | [agent discovery](agent-discovery-fix.md) | 15 | [context, briefs, conflicts](context-briefs-conflicts-fix.md) |
| 2 | [action feedback and errors](action-feedback-and-errors-fix.md) | 9 | [design sample content](design-sample-content-fix.md) | 16 | [browser Workbench navigation](browser-workbench-navigation-fix.md) |
| 3 | [installer first run](installer-first-run-fix.md) | 10 | [inspect passage](inspect-passage-fix.md) | 17 | [browser Management pages](browser-management-pages-fix.md) |
| 4 | [VS Code entry points](vscode-entry-points-fix.md) | 11 | [add to context](add-to-context-fix.md) | 18 | [index build display](index-build-display-fix.md) |
| 5 | [project spaces and terminology](project-spaces-and-terminology-fix.md) | 12 | [Evidence desk actions](evidence-desk-actions-fix.md) | 19 | [terminal Workbench](terminal-workbench-fix.md) |
| 6 | [Management–Workbench navigation](management-workbench-navigation-fix.md) | 13 | [search consistency](search-consistency-fix.md) | 20 | [VS Code Management](vscode-management-fix.md) |
| 7 | [agent chat readiness](agent-chat-readiness-fix.md) | 14 | [search notices](search-notices-collapse-fix.md) | 21 | [shared catalogs and wording](shared-catalogs-and-wording-fix.md) |

**Busyness ratings.** Low: one task and one clear next action. Moderate: one task with a few understandable choices. High: repeated navigation, actions or status compete with the task. Very high: several workflows share the first view, the controls multiply with the results, or prerequisites are scattered across nested forms. The top five also weigh how often a screen is seen.

**Sections.** [Browser Management](#browser-management) · [Browser Workbench](#browser-workbench) · [VS Code](#vs-code) · [Shared UI](#shared-ui) · [Terminal Workbench](#terminal-workbench) · [Command catalogue](#commands) · [Cross-cutting simplifications](#cross-cutting) · [Features to cut or defer](#deferrals) · [Prioritized plan](#plan) · [Owner decisions](#decisions) · [Review notes](#review-notes)

<a id="browser-management"></a>

## Browser Management

[M1](#m1) shell and session gate · [M2](#m2) Overview · [M3](#m3) Indexes · [M4](#m4) Add a folder · [M5](#m5) index Overview · [M6](#m6) index Sources · [M7](#m7) index Access · [M8](#m8) index Settings · [M9](#m9) index Progress · [M10](#m10) index Maintenance · [M11](#m11) Index sets · [M12](#m12) Folder picker · [M13](#m13) Jobs · [M14](#m14) Events · [M15](#m15) Requests · [M16](#m16) Logs · [M17](#m17) Usage · [M18](#m18) Service · [M19](#m19) Storage · [M20](#m20) Verification · [M21](#m21) Agents · [M22](#m22) Agent settings · [M23](#m23) Workspace switching · [M24](#m24) Record settings · [M25](#m25) Local scoring status · [M26](#m26) Help · [M27](#m27) Project pages

<a id="m1"></a>

### M1 · Management shell and session gate

**Purpose.** Choose a Management page or recover access. **Busyness: high.** Installation settings, project entry and investigation share one sidebar, and two entries only open a project picker.

**Today (verified).** A signed-in browser shows 12 sidebar entries in three groups. "Manage": "Overview", "Indexes and sources", "Jobs and logs", "Service and recovery", "Agents", "Workspace switching", "Record settings", "Local scoring status". "Investigate": "Search and evidence", "Review". "Open": "Help" and the link "Project spaces". The title bar carries the "Dark" switch. Every page prints the breadcrumb "Management / [page]" directly above a heading with the same page name. Signed out, "Project spaces" disappears and every entry except "Overview" and "Help" is disabled; the gate shows one instruction, "Check again" for two of the gate states, and "Read offline Help".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-001 | M1 | "Overview", "Indexes and sources", "Jobs and logs", "Service and recovery", "Agents", "Help" | **Keep.** These are the six operator destinations. | Stable entry points. 1.9.1 #21 moves them into one shared catalog and #6 adds a Workbench entry. | [app.tsx:381](../../../../packages/admin/src/app.tsx#L381) |
| S-002 | M1 | "Search and evidence", "Review", "Project spaces" | **Merge.** One "Open Workbench" entry. Show the project picker only when there is more than one project. A review bookmark still lands in review. | Three routes to the same picker become one. 1.9.1 #6 asks the owner this question (its decision 1); this is the "single Workbench entry" answer. | [app.tsx:382](../../../../packages/admin/src/app.tsx#L382) · [app.tsx:410](../../../../packages/admin/src/app.tsx#L410) · [app.tsx:470](../../../../packages/admin/src/app.tsx#L470) |
| S-003 | M1 | "Workspace switching", "Record settings", "Local scoring status" | **Move.** Put them behind one "Settings" entry, as the VS Code Management rail already groups them. | Three fewer permanent entries; one more click for three rarely used pages. 1.9.1 #17 renames "Workspace switching" to "Folder defaults". | [app.tsx:411](../../../../packages/admin/src/app.tsx#L411) · [webview.ts:177](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/management/webview.ts#L177) |
| S-004 | M1 | Breadcrumb "Management / [page]" above the page heading | **Remove.** Drop the breadcrumb. Keep the heading and the highlighted sidebar entry. | No loss: the page name still shows twice. | [app.tsx:436](../../../../packages/admin/src/app.tsx#L436) |
| S-005 | M1 | Session gate actions | **Show only when relevant.** Show the recovery action that fits the gate state, and "Read offline Help". Say which session ended. | The user sees one applicable action. 1.9.1 #17 adds the missing gate buttons and a reason on disabled entries. | [app.tsx:131](../../../../packages/admin/src/app.tsx#L131) · [app.tsx:156](../../../../packages/admin/src/app.tsx#L156) |

**Proposed first view.** "Management" and "Open Workbench" → six destinations and "Settings" → page heading.

<a id="m2"></a>

### M2 · Overview

**Purpose.** Tell whether the service and indexes are ready and what needs attention. **Busyness: high.** Three panels each have their own refresh or navigation, and a worker diagnostic competes with the indexing summary.

**Today (labels spot-checked, counts unconfirmed).** Five buttons: "Check again", "Service and recovery", "Check indexes again", "Indexes and sources", "Jobs and logs". An empty list adds "Open Indexes and sources". Up to three summaries (service, index list, indexing activity) and up to two "Technical details". With indexes: an "Index" menu, a progress refresh, per-index status and a "Check index workers" disclosure holding one checkbox per index, "Select all shown" and "Check workers". A paged list adds "Load more indexes".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-006 | M2 | "Check again" and "Check indexes again" | **Merge.** One "Refresh" with a time per read. A failed read keeps its own error and retry on the page, with technical detail in Details. | One refresh instead of two; a failure is never visible only inside Details. | overview.tsx:40 · overview.tsx:115 |
| S-007 | M2 | Next action and build progress | **Keep.** One next action for an empty or rebuilding index, and real build progress including vector builds. | A new user can tell whether to wait or act. 1.9.1 #1 places the setup checklist here and #18 corrects the vector-build text. | [progress.tsx:316](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/progress.tsx#L316) |
| S-008 | M2 | "Check index workers" with "Select all shown" and "Check workers" | **Move.** To "Service and recovery". Per-folder results, the full observation and retry move with it. | A diagnostic leaves the landing page; one more click for an operator. | overview.tsx:147 |

**Proposed first view.** Service state → indexes ready, building or needing attention → next action.

<a id="m3"></a>

### M3 · Indexes and sources · Indexes

**Purpose.** Find a folder and see whether it can be searched. **Busyness: high.** Project cards sit above the index list, and each healthy row has two controls that open the same detail.

**Today (labels spot-checked, counts unconfirmed).** Three tabs: "Indexes", "Add a folder", "Index sets". Above them, two links per project ("Open Workbench", "Manage"). The list has "Filter loaded indexes", a reload, a count and, per index, the name plus "Open details" (or "View rebuild options" or "Check again") and a source-path disclosure. An empty list offers "Add a folder" and "Open the setup guide". Opening a row adds "Close index details", "Reload details" and six tabs ([M5](#m5)–[M10](#m10)).

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-009 | M3 | Project cards with "Open Workbench" and "Manage" | **Move.** To the project picker behind "Open Workbench" (S-002). Still open the Workbench on the chosen project or index. | The index list starts the page. 1.9.1 #6 links each index to its Workbench. | [app.tsx:448](../../../../packages/admin/src/app.tsx#L448) · [BrowserProjects.tsx:57](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserProjects.tsx#L57) |
| S-010 | M3 | Index name and "Open details" | **Merge.** The name opens the details. "Check again" and "View rebuild options" stay separate because they resolve a problem. | One control per healthy row instead of two. | [indexLibrary.tsx:338](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L338) |
| S-011 | M3 | Folder, readiness, file count, filter, "Load more", empty-state "Add a folder" | **Keep.** Put exact paths and revision in Details and mark a partial list beside the count. | The facts needed to pick an index stay on the row. | [indexLibrary.tsx:402](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L402) · [indexLibrary.tsx:2481](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L2481) |

**Proposed first view.** "Indexes and sources" and "Add a folder" → filter → name, folder, status, files.

<a id="m4"></a>

### M4 · Add a folder and review setup

**Purpose.** Make one folder searchable. **Busyness: high.** A storage path and a local-model check ask a beginner for infrastructure decisions before indexing.

**Today (labels spot-checked, counts unconfirmed).** Three inputs ("Folder to index", "Name", "Index storage folder"), "Browse…" twice, "Add another source folder", "Review setup", one watch checkbox and a "Check local models" disclosure that offers "Read model catalog". Review shows the proposed paths with "Add folder" and "Cancel" or "Back to folder setup". Completion can add "Check original request", "Check index library", "View index details" and "Open Jobs and logs".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-012 | M4 | "Folder to index", "Browse…", "Name", watch choice, "Review setup" | **Keep.** The review of real paths separates choosing a folder from starting work. | 1.9.1 #17 lists the missing inputs under a disabled "Review setup". | [indexLibrary.tsx:1105](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L1105) |
| S-013 | M4 | "Index storage folder", its "Browse…", "Add another source folder" | **Move.** Behind "Advanced". The review still shows a non-default storage path. | A first-time user sees two fields; one more click for a multi-folder index. | [indexLibrary.tsx:1155](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L1155) |
| S-014 | M4 | "Check local models" and "Read model catalog" | **Move.** To "Local scoring status". Show a model prerequisite here only if it blocks this folder. | Removes a model question from folder setup. | [indexLibrary.tsx:1176](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L1176) |
| S-015 | M4 | "Check index library", "View index details", "Open Jobs and logs", "Check original request" | **Merge.** One "View indexing progress" and a return to the list. Show "Check original request" only when the outcome is uncertain. | One next step after adding a folder; recovery stays available when needed. | [indexLibrary.tsx:946](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L946) |

**Proposed first view.** Choose folder → name and watch choice → "Advanced" → "Review setup".

<a id="m5"></a>

### M5 · Selected index · Overview

**Purpose.** See one index's status and open it for use. **Busyness: high.** The library list stays above the detail, both have reload and status controls, and "Make readable" sits beside ordinary status.

**Today (labels spot-checked, counts unconfirmed).** Six inner tabs ("Overview", "Sources", "Access", "Settings", "Progress", "Maintenance") below the three library tabs; "Close index details", "Reload details", an optional "Open Workbench", "Check status", readiness, file and semantic facts, and "Technical details". A required rebuild adds "Review rebuild". "Make readable" reviews creating an index set or adding membership.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-016 | M5 | Library list plus detail, each with its own reload | **Merge.** One index page with "Back to indexes" and one refresh. With S-022, S-026 and S-028 the six tabs become three: "Overview", "Sources", "Settings". | One page, three tabs. | [indexLibrary.tsx:2293](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L2293) · [indexLibrary.tsx:2297](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L2297) |
| S-017 | M5 | "Make readable" | **Show only when relevant.** Only when membership or project access actually prevents searching. Keep its reviewed change and recoverable outcome. | Removes a step that looks required. Same as 1.9.1 #5. | [indexLibrary.tsx:1547](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L1547) |
| S-018 | M5 | "Open Workbench", status, "Review rebuild" | **Keep.** Details holds revision, readiness reason and source evidence. | The way from an index to using it. 1.9.1 #6 fixes "Open Workbench" dropping the index. | [CatalogProjectSettings.tsx:239](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/CatalogProjectSettings.tsx#L239) |

**Proposed first view.** Index name and readiness → "Open Workbench" or the repair → sources and settings → Details.

<a id="m6"></a>

### M6 · Selected index · Sources

**Purpose.** Inspect or change the folders and exclusions an index covers. **Busyness: high.** The source list, a pending change and the policy are separate tasks with separate reads.

**Today (labels spot-checked, counts unconfirmed).** A source list with reload, count and "Load more"; a mode menu ("Add a source folder", "Remove a source folder", "Exclude a path", "Remove an exclusion"); by default two inputs ("Folder name in this index", "Folder path") and "Review source change". The pending source change and the source policy have their own checks. Review adds "Apply source change".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-019 | M6 | Source list, full paths, scoped exclusions, before-and-after review | **Keep.** Removing a source changes future coverage, so the review stays. | The user sees exactly what the index covers. | [indexLibrary.tsx:2320](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L2320) · [indexLibrary.tsx:1956](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L1956) |
| S-020 | M6 | Change form and pending-change recovery | **Show only when relevant.** Show the form after "Edit sources" and the recovery only while a change is pending. | The list comes first. 1.9.1 #17 adds a folder browser and "Load more sources" here. | [indexLibrary.tsx:1897](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L1897) · [indexLibrary.tsx:2188](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L2188) |
| S-021 | M6 | Source policy and source list | **Merge.** One "Sources" section with exclusions as rows. A failed read says which read failed. | One list instead of two panels. | [indexLibrary.tsx:2384](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L2384) |

**Proposed first view.** "Sources" → included folders and exclusions → "Edit sources" → Details.

<a id="m7"></a>

### M7 · Selected index · Access

**Purpose.** See which projects include this index. **Busyness: moderate.** "Access" suggests permission editing; the page only lists index sets.

**Today (labels spot-checked, counts unconfirmed).** One list, "Index sets containing it", with reload, count, "Load more", "Technical details" and "Export catalog". The empty text is "It is not a member of any index set."

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-022 | M7 | "Access" tab | **Merge.** A "Projects using this index" section on the index Overview. The full list, its continuation and any partial-read warning stay available. | One fewer tab, and no label that promises permission editing. | [indexLibrary.tsx:2331](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L2331) |

**Proposed first view.** Index → "Projects using this index" → project names or "Add to project".

<a id="m8"></a>

### M8 · Selected index · Settings

**Purpose.** Change how one folder is indexed. **Busyness: high.** Opposite actions occupy separate buttons, and a read-only settings browser sits beside the changes.

**Today (labels spot-checked, counts unconfirmed).** Two menus ("Setting to check", "New setting"), a "New name" input, "Check settings", "Review change", "Review rename", and five action buttons: "Pause indexing…", "Resume indexing…", "Watch for source changes…", "Stop watching for source changes…", "Update the index…".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-023 | M8 | "Pause indexing…" / "Resume indexing…" and "Watch for source changes…" / "Stop watching for source changes…" | **Show only when relevant.** Show the one action of each pair that applies to the observed state. When the state is unknown, show "Check settings". | Two buttons instead of four, and no action that cannot apply. Same as 1.9.1 #17. | [CatalogProjectSettings.tsx:293](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/CatalogProjectSettings.tsx#L293) |
| S-024 | M8 | "Setting to check" and raw setting reads | **Move.** To Details, with every setting, its provenance and failure and retry detail. | The page shows changes; the browser of raw values is one click away. | [CatalogProjectSettings.tsx:134](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/CatalogProjectSettings.tsx#L134) |
| S-025 | M8 | Rename, semantic-indexing review, "Update the index…" | **Keep.** A setting change and a queued job finish differently, so each keeps its own review. | No loss. | [CatalogProjectSettings.tsx:307](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/CatalogProjectSettings.tsx#L307) |

**Proposed first view.** Index settings → monitoring, semantic indexing, name → "Review change".

<a id="m9"></a>

### M9 · Selected index · Progress

**Purpose.** Follow an index build until it is published. **Busyness: moderate.** A whole tab repeats the progress panel already on Overview.

**Today (labels spot-checked, counts unconfirmed).** One progress refresh and one status region with phase, counts and job or timing facts, under the same six tabs.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-026 | M9 | "Progress" tab | **Merge.** A progress line in the index header that links to the job for history. | One fewer tab. 1.9.1 #18 fixes the vector-build wording; apply it to the surviving line. | [indexLibrary.tsx:2354](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L2354) |
| S-027 | M9 | Counts with units, stage, freshness, error and retry | **Keep.** Details holds the full observation. | Progress stays honest when it is one line. | [progress.tsx:98](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/progress.tsx#L98) |

**Proposed first view.** Index name → "Building vectors" with files done → job history.

<a id="m10"></a>

### M10 · Selected index · Maintenance

**Purpose.** Retire an index deliberately. **Busyness: low.** A rare, destructive task has a permanent tab beside daily work.

**Today (labels spot-checked, counts unconfirmed).** A "Maintenance" tab with a retire section and "Review retirement", which leads to a reviewed "Retire index".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-028 | M10 | "Review retirement" | **Move.** Under "Advanced" in the index Settings. Keep the separate review, the exact target and the outcome. | One fewer tab; one more step for a rare action. | [indexLibrary.tsx:2075](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L2075) · [indexLibrary.tsx:2396](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L2396) |

**Proposed first view.** Index settings → "Advanced" → "Retire this index" → reviewed impact.

<a id="m11"></a>

### M11 · Index sets and set details

**Purpose.** Group indexes into a project and manage its members. **Busyness: high.** Creating, opening, adding a member, renaming and deleting share one page, and an "index set" is also the project that opens in the Workbench.

**Today (labels spot-checked, counts unconfirmed).** The "Index sets" tab has a reload, "Filter loaded index sets", one "Open" per row, an "Index set name" input and "Review new index set". Opening a set adds "Close index set details", "Reload details", the member list with "Open index" and "Remove from this set" per member, an "Index to add" menu, "Read its sources", "Review adding this index", a new-name input, "Review rename" and "Review deletion".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-029 | M11 | Index-set list and "Review new index set" | **Merge.** With the project picker, under one user-facing name. | One place to create or choose a project. 1.9.1 #5 owns the name (owner decision: "project" or "project space"). | [indexLibrary.tsx:1250](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L1250) · [indexLibrary.tsx:2527](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L2527) |
| S-030 | M11 | "Review rename", "Review deletion" | **Move.** To the project's settings. Keep the targeted review and original-request recovery. | Membership is the page's main task; rare changes are one click away. | [indexLibrary.tsx:1471](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L1471) |
| S-031 | M11 | "Remove from this set", "Index to add", "Read its sources", "Review adding this index" | **Keep.** Membership decides what a project can read. | No loss. | [indexLibrary.tsx:1413](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/indexLibrary.tsx#L1413) |

**Proposed first view.** Projects → selected project → member indexes and "Add index" → project settings.

<a id="m12"></a>

### M12 · Folder picker

**Purpose.** Choose an exact local path for indexing, storage or a saved default. **Busyness: moderate.** Start places, breadcrumbs, a parent button and an editable path all move through the same tree.

**Today (labels spot-checked, counts unconfirmed).** A path input with "Go", "Cancel", "Use this folder", a selected-folder line, one button per start place, breadcrumb and child folder, "↑ Parent" and "Show hidden folders". A continuation adds "Show more"; storage setup adds "New folder inside this one".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-032 | M12 | The whole picker, including "↑ Parent" | **Keep.** Warn at the list when it is partial. The first draft merged "↑ Parent" into the breadcrumb; that saves one button and removes a control every file dialog has. | No change, no loss. | [folderPicker.tsx:281](../../../../packages/admin/src/folderPicker.tsx#L281) · [folderPicker.tsx:321](../../../../packages/admin/src/folderPicker.tsx#L321) |

**Proposed first view.** Path and "Go" → folder list → selected path, "Cancel", "Use this folder".

<a id="m13"></a>

### M13 · Jobs and logs · Jobs

**Purpose.** Find a job and understand its progress or failure. **Busyness: high.** A history list shares its first view with controls that change future indexing.

**Today (labels spot-checked, counts unconfirmed).** Five tabs: "Jobs", "Events", "Requests", "Logs", "Usage". "Check again", "Reload indexes", an "Index" menu, one clickable job per row and a "Pause or resume an index" panel with a confirmation input. A selected job adds "View job logs", a refresh, its detail and "Load more folders".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-033 | M13 | "Pause or resume an index" panel | **Move.** To the index's Settings, where S-023 shows the action that applies. Keep the explicit target and confirmation. | The job list no longer shares the page with a control that changes indexing. | [activity.tsx:401](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/activity.tsx#L401) |
| S-034 | M13 | Recent jobs, time, status, "View job logs", original-job recovery | **Keep.** Details holds the operation, progress, missing names and full result. | No loss. | [activity.tsx:479](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/activity.tsx#L479) · [activity.tsx:364](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/activity.tsx#L364) |
| S-035 | M13 | The five tabs | **Keep.** The first draft folded "Events" and "Logs" under a new "Diagnostics" entry and "Usage" under "Reports". That adds two new names and a click to the two pages an operator opens when something is wrong. | Tabs cost one row. No loss. | [jobsAndLogs.tsx:7](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/jobsAndLogs.tsx#L7) |

**Proposed first view.** Jobs → active and recent jobs → selected job's progress, errors and logs.

<a id="m14"></a>

### M14 · Jobs and logs · Events

**Purpose.** Read the sequence of service events for an index. **Busyness: moderate.** The controls are relevant once events exist.

**Today (labels spot-checked, counts unconfirmed).** An "Index" menu and a refresh. After a read: a filter, "Load more", one "View job" per linked job and a line giving the shown and retained range.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-036 | M14 | "Events" tab, filter, "Load more", "View job" | **Keep.** As a tab (S-035). Keep rotation and omission visible beside the range; exact event data in Details. | No loss. | [activity.tsx:314](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/activity.tsx#L314) · [activity.tsx:522](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/activity.tsx#L522) |

**Proposed first view.** Events → index and filter → newest events with their range.

<a id="m15"></a>

### M15 · Jobs and logs · Requests

**Purpose.** Resolve a submitted change whose outcome is uncertain. **Busyness: moderate.** Needed during recovery, rarely otherwise.

**Today (labels spot-checked, counts unconfirmed).** A refresh, one line explaining unfinished requests, "View index logs" and job links per row, and "Previous requests" / "Next requests" when paged.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-037 | M15 | "Requests" tab | **Keep.** As a tab, with the number of unfinished requests in its label. The first draft showed it only from an unresolved operation; a user must be able to check for one before repeating a change. | The check stays one click away; the count says when it matters. | [activity.tsx:382](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/activity.tsx#L382) · [activity.tsx:562](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/activity.tsx#L562) |

**Proposed first view.** Unfinished requests → original operation and current outcome → "Check again".

<a id="m16"></a>

### M16 · Jobs and logs · Logs, including project logs

**Purpose.** Read recent service or folder logs. **Busyness: moderate.** The form is small; the problem is that the folder is lost between pages.

**Today (labels spot-checked, counts unconfirmed).** A "Folder" menu and "Check recent service logs" or "Check folder logs". A deep link adds "Clear job filter" or the link "Open a project space". A read adds counts, older entries, malformed-record notices and a table.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-038 | M16 | Folder and job filters, counts, timestamps, failure text | **Keep.** Keep truncation visible and the raw result in Details. | No loss. 1.9.1 #17 adds "Load older entries". | [logs.tsx:94](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/logs.tsx#L94) |
| S-039 | M16 | Service Logs page and project Logs page | **Merge.** One Logs destination that carries the selected folder. | The folder survives navigation. This needs 1.9.1 #17's decision 5: letting a service session read one folder's logs changes admin authorization. Without it, use #17's "Open logs in [project]" link. | [logs.tsx:113](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/logs.tsx#L113) · [BrowserProjectPage.tsx:228](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserProjectPage.tsx#L228) |

**Proposed first view.** Logs for a folder or the service → job filter → recent entries and their range.

<a id="m17"></a>

### M17 · Jobs and logs · Usage

**Purpose.** See measured activity for one index and export a report. **Busyness: high.** Five parent tabs lead to three more, and export shares a disclosure with unrelated index settings.

**Today (labels spot-checked, counts unconfirmed).** Three inner tabs ("Summary", "Breakdown", "Recording"), index and date-range menus and "Show usage". With an index chosen, an "Exports and index settings" disclosure holds a "Report format" menu, "Prepare export", an "Index settings" menu and "Read settings"; a ready export adds copy and download.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-040 | M17 | "Index settings" menu and "Read settings" | **Move.** To the index's Settings. "Usage" itself stays a tab (S-035). | The usage page holds only usage. | [usage.tsx:831](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/usage.tsx#L831) |
| S-041 | M17 | Measurements, estimates and recording policy, labelled separately | **Keep.** Report time, coverage and full reads stay in Details. | An estimate is never read as a measurement. | [usage.tsx:664](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/usage.tsx#L664) · [usage.tsx:809](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/usage.tsx#L809) |
| S-042 | M17 | "Prepare export" with copy and download | **Merge.** Into the common "Export…" (S-142), keeping the report's own formats. | One export pattern. Which formats Usage offers is unconfirmed. | [usage.tsx:781](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/usage.tsx#L781) |

**Proposed first view.** Usage → index, date range, "Show usage" → measured activity → Details and "Export…".

<a id="m18"></a>

### M18 · Service and recovery · Service

**Purpose.** Check service health and recover a stopped or unreachable service. **Busyness: high.** Resource reads, sign-in startup and two stop actions compete with the health question.

**Today (labels spot-checked, counts unconfirmed).** Three tabs: "Service", "Storage", "Verification". A healthy browser shows "Check again", "Review restart", "Review stop", "Review recovery options" and "Refresh resources", a "Start AIRK when I sign in" disclosure and a status line. Stop and restart ask for a typed phrase. "Review recovery options" only opens the "Verification" tab (verified).

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-043 | M18 | "Review restart", "Review stop" and other recovery actions | **Show only when relevant.** Show the action that fits the health state beside it. Keep the typed confirmation, and distinguish an accepted stop from an observed restart. | One applicable action. 1.9.1 #17 renames "Review restart" to "Stop the service…" until a real restart exists. | [service.tsx:424](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/service.tsx#L424) · [service.tsx:436](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/service.tsx#L436) |
| S-044 | M18 | "Resources" panel and "Refresh resources" | **Move.** Into a collapsed section below the status. "Start AIRK when I sign in" is already collapsed and stays. | Health is the first thing on the page. | [service.tsx:467](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/service.tsx#L467) |
| S-045 | M18 | "Review recovery options" and the "Verification" tab | **Merge.** Keep the tab. Show the button only when a health check fails. | One permanent route instead of two with different names. | [service.tsx:438](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/service.tsx#L438) |

**Proposed first view.** Service status and last check → the applicable recovery action → resources (collapsed).

<a id="m19"></a>

### M19 · Service and recovery · Storage

**Purpose.** Review disk use and decide whether to clean up named files. **Busyness: moderate.** Two buttons have the same text, "Review purge plan", and different consequences.

**Today (verified).** "Check storage" and two panels, "Clean up the cache" and "Clean up closed logs", each with a "Review purge plan" button. A ready plan adds a file table, a typed path confirmation and one destructive action. A truncated plan says "Other files are outside this review".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-046 | M19 | The two "Review purge plan" buttons, file table, typed confirmation | **Keep.** Keep two separate plans and name the buttons for their target: "Review cache cleanup", "Review closed-log cleanup". The first draft merged them into one "Choose cleanup target" control, which adds a mode to a destructive action to save one button. | The target is named on the button the user presses. 1.9.1 #17 calls this two-step purge a good pattern. | [service.tsx:58](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/service.tsx#L58) · [service.tsx:130](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/service.tsx#L130) |

**Proposed first view.** Storage used → cache, closed logs → named review → exact files and confirmation.

<a id="m20"></a>

### M20 · Service and recovery · Verification

**Purpose.** See what AIRK can verify for an index and act on the result. **Busyness: moderate.** The first action prepares a plan; two more reads are needed to understand it.

**Today (labels spot-checked, counts unconfirmed).** A "Folder" menu and "Review verification plan", then "Prepare plan" and "Cancel". A selected plan adds "Check plan" and "View planned checks". The shipped page only displays planned checks; it does not run them (1.9.1 #17).

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-047 | M20 | "Check plan" and "View planned checks" | **Merge.** One plan view. Each read reports its own failure. | One click to understand a plan. | [service.tsx:185](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/service.tsx#L185) |
| S-048 | M20 | Plan review, target, impact, outcome, original request, continuation | **Keep.** Never present a planned check as executed. | 1.9.1 #17 adds "Run verification"; until then the page must say checks are only planned. | [verificationPlan.tsx:41](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/verificationPlan.tsx#L41) |

**Proposed first view.** Folder → "Review verification plan" → planned checks and impact → outcome.

<a id="m21"></a>

### M21 · Agents · Connections and manual setup

**Purpose.** See which agent is connected and what to do about one that is not. **Busyness: high.** An agent inventory, endpoint health and manual configuration share the page.

**Today (labels spot-checked, counts unconfirmed).** Two tabs ("Agents", "Agent settings"), "Check installed agents", "Refresh", the disclosures "Technical details" and "Manual setup", an endpoint status and a "Connection" and "Sign-in" value per agent. "Manual setup" opens four tabs ("Claude Code", "Codex", "VS Code / Copilot", "Other MCP clients") with "Copy URL" and "Copy configuration".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-049 | M21 | One row per agent: installed, connected, signed in | **Keep.** Keep an honest "unknown" and one next action per row. | Answers "can I use this agent here?". 1.9.1 #8 lets the browser show connection and sign-in. | [agents.tsx:481](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/agents.tsx#L481) |
| S-050 | M21 | "Check installed agents" and "Refresh" | **Merge.** One check with a time per read; a failed read stays visible. | One button instead of two. | [agents.tsx:152](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/agents.tsx#L152) · [agents.tsx:638](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/agents.tsx#L638) |
| S-051 | M21 | "Manual setup" with four tabs | **Show only when relevant.** Offer manual setup for the selected agent, or when automatic connection is unavailable. Keep "Other MCP clients". | No tab row for agents the user did not pick. | [agents.tsx:579](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/agents.tsx#L579) · [agents.tsx:271](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/agents.tsx#L271) |

**Proposed first view.** Agent, installed, connected, signed in → next action → "Manual setup".

<a id="m22"></a>

### M22 · Agent settings and project profiles

**Purpose.** Inspect or change one agent's permissions, skills and policy. **Busyness: high.** The installation view asks the user to find a "project helper" while showing an agent menu that cannot act there.

**Today (labels spot-checked, counts unconfirmed).** An "Agent" menu, "Find a project helper", "Refresh policy", the link "Open a project space", a "How to change agent settings" disclosure and an optional "Section" menu. Finding helpers adds a "Project space" menu and "Manage profiles in this project". A project view adds "Check skills and permissions", "Saved permission level", "Review permission", "Review default permission", the risk acknowledgement and skill actions.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-052 | M22 | "Find a project helper" and the "Project space" menu | **Merge.** Into the one Project selector (S-139). Bind agent actions to the selected agent and folder. | One way to say which project. | [AgentProfiles.tsx:178](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/AgentProfiles.tsx#L178) |
| S-053 | M22 | Release versions, file paths, skill maintenance, grouped policy values | **Move.** Behind "Advanced". Details keeps the requested and effective level, source, revision and failures. | The page shows the effective access first. | settings.tsx:359 |
| S-054 | M22 | Full access acknowledgement and revocation | **Keep.** Next to the effective permission, with the read-only fallback stated. | The risk decision stays explicit. 1.9.1 #17 decision 1 settles whether the browser may change these. | [AgentProfiles.tsx:126](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/AgentProfiles.tsx#L126) |

**Proposed first view.** Project and agent → effective access and its source → "Change permission" → skills and policy.

<a id="m23"></a>

### M23 · Workspace switching · Saved folder defaults

**Purpose.** Choose what AIRK searches the next time it opens a folder. **Busyness: high.** The name implies an immediate switch; the browser form only saves future defaults.

**Today (labels spot-checked, counts unconfirmed).** A "Folder path" input, "Check again", "Browse for folder…", "Review folder default", "Review removal", one edit button per saved default, one checkbox per folder or set and a members disclosure per set. Review adds "Apply folder default".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-055 | M23 | "Workspace switching" page | **Move.** Under Management "Settings" (S-003) as "Folder defaults", saying that it changes future sessions. The current project is chosen with the Project selector. The first draft named two homes; this one matches 1.9.1 #17. | The name stops promising a switch. | [app.tsx:455](../../../../packages/admin/src/app.tsx#L455) · [workspaceDefaults.tsx:230](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/workspaceDefaults.tsx#L230) |
| S-056 | M23 | "Review removal" | **Show only when relevant.** Only when a saved default is selected. | One fewer button on entry. | [workspaceDefaults.tsx:263](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/workspaceDefaults.tsx#L263) |

**Proposed first view.** "Folder defaults" → choose folder → selected indexes → "Review folder default".

<a id="m24"></a>

### M24 · Record settings

**Purpose.** Choose which activity is stored and for how long. **Busyness: moderate.** Read-only menus look editable and are followed by project links for browsing records.

**Today (labels spot-checked, counts unconfirmed).** "Check again", a "Record class" menu with nine classes, disabled "Capture" and "Retention" menus, a "How to change these settings" disclosure and one "View records" link per project.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-057 | M24 | Per-project "View records" links | **Merge.** Into the Workbench "Records" destination. The policy stays here. | A settings page without a second project picker. | [app.tsx:468](../../../../packages/admin/src/app.tsx#L468) |
| S-058 | M24 | "Capture" and "Retention" menus, "Review changes" | **Show only when relevant.** Editable controls only where the host can save. Elsewhere show the values as text and name the host that can change them. | No control that cannot be operated. 1.9.1 #17 decision 1 settles whether the browser may edit. | [recordSettings.tsx:146](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/recordSettings.tsx#L146) · [recordSettings.tsx:310](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/recordSettings.tsx#L310) |

**Proposed first view.** Record policy → class, capture, retention → "Review changes" or the host that can.

<a id="m25"></a>

### M25 · Local scoring status

**Purpose.** Check whether local ranking and excerpt selection are available. **Busyness: moderate.** The browser shows two disabled switches and one link per project for an installation-wide setting.

**Today (labels spot-checked, counts unconfirmed).** "Check again", two disabled checkboxes ("Sort passage search results", "Select screen context"), a "How to change this setting" disclosure, an outcome status and one "Scoring options" link per project.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-059 | M25 | "Local scoring status" page and per-project "Scoring options" links | **Move.** Under Management "Settings" (S-003). In Search, say that scoring changed the order only when it did. Full status, error and fallback stay in Details. | One home for the scorer. 1.9.1 #6 removes the loop between this page and the Workbench. | [app.tsx:469](../../../../packages/admin/src/app.tsx#L469) · `localScoring.tsx:80` |
| S-060 | M25 | The two disabled checkboxes | **Show only when relevant.** A working switch where the host can change it; elsewhere "On" or "Off" as text and one hand-off line. | Same as 1.9.1 #17. | `localScoring.tsx:14` · `localScoring.tsx:116` |

**Proposed first view.** Local scoring availability → passage ranking state, context selection state.

<a id="m26"></a>

### M26 · Help home, search and article

**Purpose.** Find an answer and return to the task. **Busyness: high** (the first draft said very high). A second sidebar repeats the search box, the breadcrumb and the first three topics.

**Today (verified).** The Help rail has "Help home", "Getting started", "Search guides", three topic buttons and, where the host supplies them, "Workbench" and "Management". The body has a "Help" breadcrumb button, a search box with "Search", three starting tasks ("Create your first index", "Find a passage", "Connect an agent"), "Browse by topic", "Common problems", an "All guides" disclosure, "Report a problem" and a version line. An article adds a back button, "Related topics", "In this guide" and "Read next section" when truncated.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-061 | M26 | Help rail: "Help home", "Getting started", "Search guides", three topic buttons | **Remove.** The body already has each of them. Keep the rail's "Workbench" and "Management" links in the header: they are the way back. | Six duplicate buttons go. 1.9.1 #17's fix to the "Getting started" highlight is then unnecessary. | [serviceHelp.tsx:260](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/serviceHelp.tsx#L260) · [serviceHelp.tsx:270](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/serviceHelp.tsx#L270) |
| S-062 | M26 | Starting tasks, "Browse by topic", "Common problems", "All guides" | **Keep.** The first draft merged them into one list. "I have a problem" and "I want to learn" are different entries, and without the rail the page is a search box and three short lists. | No loss. | [serviceHelp.tsx:342](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/serviceHelp.tsx#L342) |
| S-063 | M26 | Installed or release edition, version, "Read next section", retry, "Report a problem" | **Keep.** | Help stays usable offline and honest about a truncated guide. | [serviceHelp.tsx:309](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/serviceHelp.tsx#L309) · [serviceHelp.tsx:353](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/serviceHelp.tsx#L353) |

**Proposed first view.** Search Help → three starting tasks → topics and common problems.

<a id="m27"></a>

### M27 · Project picker, project overview and project Management pages

**Purpose.** Enter the right project and see which folders it contains. **Busyness: high.** A project page carries its own 13-entry rail that links to installation pages, and some pages hold little beyond a link to the installation-wide page.

**Today (rail verified; other counts unconfirmed).** The embedded picker shows two links per project, or one for Search, Review, Records, Scoring and Feedback. The project shell has 13 destinations: "Search", "Assignments", "Query records", "Indexes", "Agents", "Service", "Jobs and logs", "Conversation", "Local records", "Workspaces", "Local model", "Policy settings", "Help". The overview has "Open Index Library", "Refresh project", one "Show folder path" per root and up to four scope warnings.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-064 | M27 | Picker links and project switching | **Merge.** Into the one Project selector (S-139). Keep the intended destination when a choice is needed. | One control names and changes the project. | [BrowserProjects.tsx:57](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserProjects.tsx#L57) |
| S-065 | M27 | "Service", "Agents", "Jobs and logs", "Policy settings", "Local model" in the project rail | **Move.** To Management, linked once. Link to the scoped page itself, not to a forwarding page. | The project rail matches the Workbench rail (S-067). 1.9.1 #16 builds every rail from one list and #17 gives project pages real content. | [browserProjectNavigation.ts:6](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/browserProjectNavigation.ts#L6) · [BrowserProjectPage.tsx:190](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserProjectPage.tsx#L190) |
| S-066 | M27 | Coverage, missing or moved roots, partial membership, exact paths, "Refresh project" | **Keep.** Show an incomplete scope beside the project name; the rest in Details. | The user knows what a search can reach. | [BrowserProjectPage.tsx:139](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserProjectPage.tsx#L139) |

**Proposed first view.** Project selector → covered folders, marked partial if so → "Open Workbench" and membership.

<a id="browser-workbench"></a>

## Browser Workbench

[W1](#w1) rail, tree and header · [W2](#w2) Search · [W3](#w3) Search options · [W4](#w4) Evidence desk · [W5](#w5) Briefs and context lists · [W6](#w6) Conflicts · [W7](#w7) saved searches and guides · [W8](#w8) Run activity and Change reports · [W9](#w9) Assignments · [W10](#w10) Saved records · [W11](#w11) Agent conversation · [W12](#w12) Context editor · [W13](#w13) Tool activity · [W14](#w14) Outgoing preview · [W15](#w15) Feedback

<a id="w1"></a>

### W1 · Workbench rail, project tree and header

**Purpose.** Stay oriented in one project and choose a task or a source. **Busyness: very high.** Nineteen permanent destinations sit above the project tree, the header and the page each have a search field, and the conversation takes a second column before it is needed.

**Today (verified).** The rail has 19 entries in five groups. "Workspace": "Workflow guide", "Search", "Evidence desk", "Briefs", "Conflicts". "Supervision": "Run activity", "Change reports", "Assignments", "Query records". "Manage": "Indexes", "Agents", "Service", "Jobs and logs". "Settings": "Conversation", "Local records", "Workspaces", "Local model", "Policy settings". "Help": "Help". Below it, the "Active project" label, the project tree and a "Project actions" disclosure. The header repeats the project in a breadcrumb ("Workspace / [project] / [page]"), and holds the "Global project search" field, the page title and the link "Switch workspace". Seven entries reload the page and drop the draft and context: "Service", "Jobs and logs", "Agents", "Policy settings", "Help", "Workspaces", "Assignments". An expanded index adds "Search", "Manage" and "Jobs"; a file adds "Open cited file", "Add to context" and "Search".

Where each of the 19 entries goes:

| Today | Proposed home |
| --- | --- |
| "Search" | Search |
| "Evidence desk" | Evidence (S-079) |
| "Briefs", "Conversation" | Context and the Chat pane (S-070, S-083) |
| "Run activity", "Change reports" | Activity (S-091, S-092) |
| "Query records", "Local records" | Records (S-096) |
| "Indexes", "Agents", "Service", "Jobs and logs", "Local model", "Policy settings" | Management |
| "Workspaces" | Project selector (S-139) |
| "Help" | Help |
| "Workflow guide", "Conflicts", "Assignments" | No rail entry (S-078, S-085, S-094) |

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-067 | W1 | The 19-entry rail | **Merge.** Seven entries: "Search", "Evidence", "Context", "Activity", "Records", then "Management" and "Help". Old addresses and bookmarks map to the new home. Opening Management must not discard the draft. | The rail names the five things a user does. The first draft proposed four working entries and left the Evidence desk's reads without a home. 1.9.1 #16 gives each existing destination its own address and stops six reloads; decide the rail first, or #16 builds addresses for entries this removes. | [shell.ts:4](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/shell.ts#L4) · [BrowserWorkbench.tsx:146](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserWorkbench.tsx#L146) |
| S-068 | W1 | Always-open project tree; "Switch workspace"; "Active project" label | **Merge.** The Project selector (S-139) names and changes the project. The tree opens from "Browse files". | The rail is short enough to read; the tree is one click away. | [shell.ts:84](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/shell.ts#L84) · [BrowserWorkbench.tsx:400](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserWorkbench.tsx#L400) |
| S-069 | W1 | Per-index "Manage" and "Jobs"; per-file "Open cited file", "Add to context", "Search" | **Move.** Index actions into one menu on the index; file actions appear on the selected file. Keep each node's status, and keep missing, partial and intended-versus-enforced access visible. | Fewer buttons per expanded node. 1.9.1 #13 makes the file actions honest and #16 carries the index into "Jobs and logs". | [projectTree.ts:26](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/projectTree.ts#L26) · [BrowserWorkbench.tsx:308](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserWorkbench.tsx#L308) |
| S-070 | W1 | Conversation column | **Keep, collapsible.** Owner decision D-03 (13 December 2026): the conversation stays open by default beside Search, because sending cited evidence to an agent is half of AIRK's value. Add a collapse control that is remembered per user. When collapsed, a visible "Chat" control shows a pending draft or permission request, and opens automatically when a turn needs attention. Keep the draft. | Chat stays visible as a core task; users who want full-width search can collapse it. The first draft closed it by default; the owner rejected that. [BrowserWorkbench.tsx:404](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserWorkbench.tsx#L404) · [shell.ts:92](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/shell.ts#L92) |

**Proposed first view.** Project selector, "Search", "Evidence", "Context", "Activity", "Records" → query → results, "Browse files", "Chat".

<a id="w2"></a>

### W2 · Search, result list and passage inspector

**Purpose.** Find a passage, confirm where it came from and add it as evidence. **Busyness: very high.** Two query fields, a card of disabled source actions, a result list that can be replaced by a second presentation, and the conversation all compete with a first search.

**Today (verified).** The page has a "Search the index" field, "Search", a closed "Search options · scope and search tools" disclosure and one status line. A "Current source" card shows "Inspect source →", "+ Add to context" and "Pin to brief", disabled until a source exists. Each result has three buttons: its title and "Inspect passage", which do the same thing, and "+ Add to context" (or "✓ In context"). When a search is run from the header field and the result is partial or the Developer role is selected, the list is replaced by a card ("Search again", at most one hit, set-up actions per member, coverage), and the full Search card moves into a closed "Search results and tools" disclosure. That second copy is the same component as the first; it holds nothing extra. Neither graphical host can load more results after "Truncated · more results available" (1.9.1 #13).

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-071 | W2 | "Global project search" (header) and "Search the index" (page) | **Merge.** One query field. Ctrl+K focuses it. It keeps the tree filter and the search type. | One place to type. 1.9.1 #13 keeps both fields and gives them one behaviour; this goes one step further. | [BrowserWorkbench.tsx:401](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserWorkbench.tsx#L401) · [WorkbenchSearchScreen.tsx:459](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchSearchScreen.tsx#L459) |
| S-072 | W2 | Result title and "Inspect passage" | **Merge.** The title opens the passage in place, with its busy state and error on that row. "+ Add to context" stays on the row. Pin from the opened passage and from Context. | Two actions per result instead of three. 1.9.1 #10 shows the passage where it was clicked. #13 instead adds "Pin to brief" to every row. | [roleSurface.ts:64](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/roleSurface.ts#L64) · [roleSurface.ts:67](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/roleSurface.ts#L67) |
| S-073 | W2 | Header-search card and "Search results and tools" | **Remove.** A header search shows the normal list, with a coverage summary above it when the result is partial. | One result list. Nothing is lost: the second copy is the same card. Same as 1.9.1 #13. | [WorkbenchSearchScreen.tsx:79](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchSearchScreen.tsx#L79) · [WorkbenchSearchScreen.tsx:535](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchSearchScreen.tsx#L535) |
| S-074 | W2 | "Current source" card: "Inspect source →", "+ Add to context", "Pin to brief" | **Show only when relevant.** Show the card after a source is selected. | Three disabled buttons leave the first view. | [WorkbenchSearchScreen.tsx:526](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchSearchScreen.tsx#L526) |
| S-075 | W2 | Search status, coverage lines, notices, scoring notes | **Keep.** One status line that states partial, stale or omitted results. A failed search and a missing index stay visible with their fix. Per-folder lines, locator and revision, readiness, scores and the raw result go in Details (S-143). | Results start near the top and nothing is deleted. Same as 1.9.1 #14, which calls the section "Search details". | [WorkbenchSearchScreen.tsx:431](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchSearchScreen.tsx#L431) · [WorkbenchSearchScreen.tsx:481](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchSearchScreen.tsx#L481) |

**Proposed first view.** Project and scope → query and "Search" → match count, marked partial if so → result with locator, open and add.

<a id="w3"></a>

### W3 · Search options and role guide

**Purpose.** Change what or where the next search reads. **Busyness: high.** One disclosure mixes search settings, a second navigation row and demonstration prompts.

**Today (verified).** "Search options · scope and search tools" is closed on entry. Open, it holds a "Search type" menu ("Code", "Documents", "Passages"; Code is the default), a "Read scope" menu, "Choose workspace folder" (or "Change workspace folder") and "Index library", a "Role guide" disclosure with four "Use [role] search" buttons, the saved-search and guide forms ([W7](#w7)), and a row of six buttons: "Search", "Evidence", "Context", "Brief", "Run activity", "Records". In that row "Context" opens a "Selected context" list that is separate from the conversation's Context tab, and "Records" opens record transfer, which the Records page also has. After a role is chosen, launchers appear under the search: "Review exporter patch →" (Developer); "Reopen earlier worksheet", "Review retest activity", "Review a witnessed case →" (QA); "Review guide wording →" (Writer).

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-076 | W3 | Six-button row: "Search", "Evidence", "Context", "Brief", "Run activity", "Records" | **Remove.** The rail reaches the same places. Bind the one Context list to the conversation's items (S-083). | A hidden second navigation goes, with a context list that disagrees with the real one. Same as 1.9.1 #16. | [WorkbenchSearchScreen.tsx:354](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchSearchScreen.tsx#L354) · [WorkbenchSearchScreen.tsx:477](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchSearchScreen.tsx#L477) |
| S-077 | W3 | "Search type" and "Read scope" | **Keep.** Show both beside the query, not inside the closed disclosure. Keep the missing-index check and its per-folder fix in the options. | The user sees what will be searched. 1.9.1 #13 does the same for search type and makes Passages the default; #16 renames the folder chooser "Find unindexed folders". | [WorkbenchSearchScreen.tsx:419](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchSearchScreen.tsx#L419) · [WorkbenchSearchScreen.tsx:372](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchSearchScreen.tsx#L372) |
| S-078 | W3 | "Role guide", "Workflow guide" rail entry, role-dependent launchers | **Move.** Role guidance becomes a Help topic. Reviews open from "New review" in Records and from the evidence they need (S-148, S-151, S-154). | Search has no role mode. The loss is one-click sample prompts. 1.9.1 #9 keeps role guides in the Workbench as neutral tips and keeps the launchers visible with disabled reasons; owner decision D-04. | [WorkbenchSearchScreen.tsx:361](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchSearchScreen.tsx#L361) · [BrowserWorkbench.tsx:359](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserWorkbench.tsx#L359) |

**Proposed first view.** Query → type and scope → the missing-index fix when one applies.

<a id="w4"></a>

### W4 · Evidence desk and citation checker

**Purpose.** Read a specific indexed source, or check a citation before using it. **Busyness: high.** A passage search that duplicates Search sits beside an unrelated citation form and a switch to impact tools.

**Today (labels spot-checked, counts unconfirmed).** Three menus ("Folder", "Evidence task", "Passage to check"), three inputs (search query, "Search within folder", report text) and three buttons ("Impact and agent facts", "Find passages", "Check citations"). The six tasks are "Find passages", "Find a symbol", "Find references", "Show file outline", "Read indexed lines" and "Check original file". Results add coverage, a retry, "Load more evidence" and "Export evidence".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-079 | W4 | "Find a symbol", "Find references", "Show file outline", "Read indexed lines", "Check original file", "Check citations" | **Keep.** The Evidence desk stays one rail destination. The first draft moved these reads into a per-result menu and gave the citation checker no home; that is new design, and 1.9.1 #12 is repairing this form. | Structured reads and the citation check stay reachable without a selected result. Contextual shortcuts can follow later. | [WorkbenchEvidenceScreen.tsx:138](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchEvidenceScreen.tsx#L138) · [evidenceReads.ts:27](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/workbench/evidenceReads.ts#L27) |
| S-080 | W4 | "Find passages" task | **Merge.** Into Search, which already searches passages and can be limited to a folder from the tree. | One passage search. 1.9.1 #12 fills "Passage to check" from desk results; with this merge it is filled from Search results only. | [WorkbenchSearchScreen.tsx:474](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchSearchScreen.tsx#L474) |
| S-081 | W4 | Evidence task form and citation form shown together | **Show only when relevant.** One form at a time. Preselect the source when the desk is opened from a result. | The user fills in one task. | [evidenceDesk.ts:158](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/evidenceDesk.ts#L158) |
| S-082 | W4 | "Impact and agent facts" | **Move.** To "Review changes" under Activity (S-093). | The desk holds evidence reads only. 1.9.1 #16 keeps both panes alive across this toggle; that is unnecessary once the toggle is gone. | [WorkbenchSearchScreen.tsx:487](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchSearchScreen.tsx#L487) |

**Proposed first view.** Evidence task → its inputs → result with provenance → "Add to context".

<a id="w5"></a>

### W5 · Briefs and selected context lists

**Purpose.** See the sources chosen for a task and reopen or unpin one. **Busyness: moderate.** Three lists under two names show overlapping items.

**Today (verified).** The "Briefs" rail entry shows "Pinned evidence": the pinned items of the conversation's context, each as a result card or with "Unpin from brief"; empty, it offers "Search the project". The six-button row's "Context" shows "Selected context", a list kept only by the Search screen. The conversation's Context tab shows the items that will actually be sent ([W12](#w12)).

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-083 | W5 | "Briefs" page, "Selected context" list, Context tab | **Merge.** One Context list of the items that will be sent, with a "Pinned" filter. The buttons read "Pin" and "Unpin". Unpin and reopen work after a new search. | One list, one name. 1.9.1 #15 makes pinned items open after a new search and #16 binds the list to the conversation's items; both repairs land in this one list. | [WorkbenchSearchScreen.tsx:343](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchSearchScreen.tsx#L343) · [WorkbenchSearchScreen.tsx:509](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchSearchScreen.tsx#L509) |
| S-084 | W5 | Saved "Briefs" record class | **Keep.** A pin on the current draft and a saved brief need different labels. | The record class exists in Record settings. Whether a graphical host can save a brief is unconfirmed; owner decision D-06. | [recordSettings.tsx:22](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/recordSettings.tsx#L22) |

**Proposed first view.** Context → "All" or "Pinned" → source, locator, pin state → open.

<a id="w6"></a>

### W6 · Conflicts and claim comparison

**Purpose.** Compare what several cited sources support. **Busyness: high.** Three fixed claim roles and a launcher appear before any source is chosen, and an empty card and an inspector both ask for sources.

**Today (verified).** Three claim cards ("Documentation", "Implementation", "QA reproduction"). With no claim: "Search the project", "Choose cited source" and "Compare remedies →". With a claim: "Inspect source →", "+ Add to context", "Pin to brief" or "Unpin from brief". The inspector adds "Claim role" and "Cited source" menus, a "Claim statement" input and "Close inspection". Claim statements are discarded: they are not sent, saved or passed on (1.9.1 #15). "Compare remedies →" opens the architecture decision form ([S4](#s4)), the only route from this page to a saved record.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-085 | W6 | "Conflicts" rail entry and its empty claim cards | **Show only when relevant.** A "Compare sources" action in Context, opened with the selected items. Role and statement stay editable. | No empty comparison page. Cost: comparison is found from evidence, not from the rail. | [BrowserWorkbench.tsx:365](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserWorkbench.tsx#L365) · [roleReview.ts:139](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/roleReview.ts#L139) |
| S-086 | W6 | "Compare remedies →" | **Show only when relevant.** Show it when two claims have sources, under a neutral name such as 1.9.1 #9's "Compare two options and record a decision", and carry the claims into the decision draft as #15 proposes. The first draft removed it and proposed a new "Save comparison"; that removes the only route to a saved decision and needs a new record. | A comparison can end in a saved decision using the existing record. | [BrowserWorkbench.tsx:384](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserWorkbench.tsx#L384) |
| S-087 | W6 | Claim statement, cited source and role, side by side | **Keep.** Exact revision and source state in Details. Either pass statements into the decision (S-086) or label them as scratch that is not saved. | The comparison stays readable, and the user knows what is kept. | [roleReview.ts:11](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/roleReview.ts#L11) · [BrowserWorkbench.tsx:379](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserWorkbench.tsx#L379) |

**Proposed first view.** "Compare sources" → two claims with locators → add a source, record a decision.

<a id="w7"></a>

### W7 · Workflow guide, saved searches and guides

**Purpose.** Run or save a repeatable search for the chosen project. **Busyness: high.** "Guide" means sample role prompts, a runnable read plan and Help, and the save-name field sits under a sibling disclosure.

**Today (sample queries and mounts verified; other counts unconfirmed).** The four role guides fill the query with "Manuscript DOCX", "settlement date", "Cut scene" and "omit scenes marked Cut". The saved-search and guide forms are mounted twice in the browser: inside Search options and on the Records page under "Saved searches and workflow guides". They hold a "Folder for saved searches and guides" menu, a "Workflow guide" disclosure ("Preview workflow guide", then "Run reviewed plan" and "Save workflow guide") and a "Saved searches and guides" disclosure ("Use current search text", "Save search", "List saved recipes").

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-088 | W7 | Sample queries "Manuscript DOCX", "settlement date", "Cut scene", "omit scenes marked Cut" | **Remove.** | An unrelated project no longer looks pre-filled. The loss is a demonstration query. Same as 1.9.1 #9. | [search.ts:6](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/search.ts#L6) |
| S-089 | W7 | Saved-search and guide forms in Search options and on Records | **Merge.** Keep the Records copy only, as "Saved searches and guides". Name, scope and Save in one form; Run beside the selected item. | One place to manage them. 1.9.1 #13 adds the missing name field and renames the sections. | [WorkbenchSearchScreen.tsx:360](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchSearchScreen.tsx#L360) · [ProjectRecords.tsx:253](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/ProjectRecords.tsx#L253) |
| S-090 | W7 | Plan budgets, step results, import review, omitted citations, continuation | **Keep.** Exact inputs and the complete export in Details. | A run stays reviewable. | [WorkbenchRecipes.tsx:275](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchRecipes.tsx#L275) |

**Proposed first view.** Records → "Saved searches and guides" → select or create → review scope and run.

<a id="w8"></a>

### W8 · Run activity, Change reports and impact analysis

**Purpose.** Choose a run or a changed file and see what AIRK observed. **Busyness: high.** Two rail entries open the same seven-task form in the browser, while VS Code sends the same two names to fixed review forms.

**Today (verified).** "Run activity" and "Change reports" both open one reader with a "Task" menu ("Changed files", "Impact candidates", "Test candidates", "Related code", "Session map", "Covering tests", "Run activity"), an "Index" menu, "Load activity" and "Check saved sessions". The Records page has its own "Find recorded sessions". In VS Code, "Run activity" opens the hold-decision form and "Change reports" the patch-review form ([E2](#e2)).

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-091 | W8 | "Run activity", "Change reports", "Find recorded sessions" | **Merge.** One Activity view that lists recorded runs, with time, recording gaps and continuation. Records links to the same run. | One answer to "what happened?". 1.9.1 #9 recommends the same meaning for "Run activity". | [BrowserWorkbench.tsx:48](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserWorkbench.tsx#L48) · [ProjectRunActivity.tsx:104](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/ProjectRunActivity.tsx#L104) |
| S-092 | W8 | "Change reports" | **Show only when relevant.** A filter over saved change reviews, plus a "Review changes" action. Never an empty decision form. | The name opens what it says. 1.9.1 #9 recommends the same; owner decision D-05. | [editorShell.tsx:322](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/editorShell.tsx#L322) |
| S-093 | W8 | The other six tasks in the "Task" menu | **Move.** To a "Review changes" view opened from Activity. The run list comes first. Label test candidates as candidates, not as tests that ran. | Activity opens on runs, not on a tool menu. Cost: one more click to impact tools. | [BrowserImpact.tsx:23](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/impact/BrowserImpact.tsx#L23) |

**Proposed first view.** Activity → recorded runs → one run's timeline with observed changes → "Review changes".

<a id="w9"></a>

### W9 · Assignments

**Purpose.** None of its own: the entry leads to agent pages. **Busyness: high**, for a label that promises task assignment and delivers none.

**Today (verified).** In the browser "Assignments" opens the same page as "Agents": "Saved activity sessions" with a "Folder" menu and "Check saved sessions"; the session rows are plain text. In VS Code it opens Management Agents. No control creates, assigns or completes an assignment.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-094 | W9 | "Assignments" rail entry | **Remove.** Keep the old address as a link to Activity. | A misleading shortcut goes; nothing it reached is lost. 1.9.1 #9 and #16 both list it as a duplicate. | [browserProjectNavigation.ts:26](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/browserProjectNavigation.ts#L26) · [editorShell.tsx:74](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/editorShell.tsx#L74) |
| S-095 | W9 | "Saved activity sessions" list | **Keep.** Reach it from Activity. Agent connection settings stay in Management. | 1.9.1 #16 makes each session open its activity. | [AgentTrailSessions.tsx:94](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/AgentTrailSessions.tsx#L94) |

**Proposed first view.** Activity → filter by folder or session → recorded events.

<a id="w10"></a>

### W10 · Saved records, query records and record transfer

**Purpose.** Find and reopen a saved record. **Busyness: very high.** Six tasks are mounted together before the user has chosen a record.

**Today (composition verified; counts unconfirmed).** "Query records" and "Local records" open the same page, "Saved records". Without a bookmark it stacks: a run lookup ("Find recorded sessions"), the decision form ("Disposition", "Reviewer", "Review note", a save button, "Find saved decisions"), record transfer ("Review portable downloads"), a "Saved searches and workflow guides" disclosure, "Browse project records" ("Filter titles on this page", record class, retention, "Next page", "Reload first page"), and "Recently opened" with "Filter recently opened records". Below them sits the launcher "Reopen a QA Decision →". That is six menus, four inputs and five buttons before any record.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-096 | W10 | "Query records", "Local records", "Browse project records", "Recently opened" | **Merge.** One Records list with type and retention filters and a "Recent" filter. Label a page-only filter and browser-local history as what they are. | The page opens on records. 1.9.1 #16 removes the duplicate rail entry, makes bookmarks portable and labels a one-page export honestly. | [ProjectRecords.tsx:243](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/ProjectRecords.tsx#L243) · [ProjectRecords.tsx:173](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/ProjectRecords.tsx#L173) |
| S-097 | W10 | Run lookup, decision form, record transfer | **Move.** Run lookup to Activity; the decision form to a "New decision" action (S-145); export to the selected record; import to one page-level "Import records…". Keep paging, omissions and exact exports. | Three forms leave the landing view. Cost: one click to each. | [ProjectRecords.tsx:245](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/ProjectRecords.tsx#L245) · [WorkbenchRecordTransfer.tsx:95](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchRecordTransfer.tsx#L95) |
| S-098 | W10 | "Reopen a QA Decision →" | **Remove.** Once a saved case decision opens from its record row. Until then it is the only browser route to one. | No fixed launcher on a general list. 1.9.1 #9 adds "Find saved decisions" to case review, which this depends on, and would otherwise keep a renamed launcher. | [BrowserWorkbench.tsx:387](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserWorkbench.tsx#L387) |

**Proposed first view.** Records → title, type, filters → rows with source and date → open record.

<a id="w11"></a>

### W11 · Agent conversation and send controls

**Purpose.** Choose an agent and send a message with reviewed evidence and permissions. **Busyness: very high.** The pane states the write folder, the permission and the write warning twice each, shows a checkbox that can never be used and puts a canned prompt beside "Send".

**Today (verified).** Three tabs ("Conversation", "Context", "Tool activity"), an agent menu, a message field, two checkboxes ("Send screen context" and a permanently disabled "Allow sub-agents") and six buttons: "Curate messages", "Edit", "+ Attach source", "Propose Options", "Preview outgoing turn", "Send". A "Client, folder and instructions" disclosure holds "Choose or refresh clients", "Working folder", "Include base instruction" and "Activity skill". The write folder appears in the boundary block ("Intended write folder" or "Writes to") and again beside the message ("Intended folder" or "Edits go to"). The permission appears in the boundary block and again as "Effective permission · …". "This client can write elsewhere." can appear twice. "Propose Options" appends "Compare the available options and cite the evidence for each." to the message. VS Code shows the same disabled "Allow sub-agents" checkbox.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-099 | W11 | "Propose Options" (both hosts) and "Use in draft" (VS Code) | **Remove.** | The send row holds "Preview outgoing turn" and "Send". The loss is a canned sentence the user can type. 1.9.1 #7 would instead repair "Propose Options" in both hosts and asks the owner about "Use in draft"; owner decision D-09. | [BrowserComposer.tsx:583](https://github.com/iokaio/airk/blob/a0944e8dc3aaf59d7a97da45ce7a86ac5356daa6/packages/admin/src/BrowserComposer.tsx#L583) |
| S-100 | W11 | "Allow sub-agents" | **Show only when relevant.** Show the checkbox only on a host that can set it. Elsewhere show 1.9.1 #7's one line pointing to the terminal's `/subagents on`. The preview still states the admission. | No control that cannot be used. Same as 1.9.1 #7, whose decision 1 asks whether the graphical hosts should support it. | [BrowserComposer.tsx:574](https://github.com/iokaio/airk/blob/a0944e8dc3aaf59d7a97da45ce7a86ac5356daa6/packages/admin/src/BrowserComposer.tsx#L574) · [editorShell.tsx:500](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/editorShell.tsx#L500) |
| S-101 | W11 | Repeated agent, folder, permission and warning lines | **Merge.** One summary: agent, working folder, effective permission, and "This client can write elsewhere." once, when true. Never present an intended folder as an enforced boundary. | The user reads the destination once. The warning and the risk acknowledgement stay. | [roleSurface.ts:28](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/roleSurface.ts#L28) · [BrowserComposer.tsx:573](https://github.com/iokaio/airk/blob/a0944e8dc3aaf59d7a97da45ce7a86ac5356daa6/packages/admin/src/BrowserComposer.tsx#L573) |
| S-102 | W11 | "Preview outgoing turn", then "Send" | **Keep.** Say why either is disabled. Before an agent is chosen, show how to set one up. | The reviewed send is the product's safeguard. 1.9.1 #7 adds the reasons and loads agents on open. | [BrowserComposer.tsx:584](https://github.com/iokaio/airk/blob/a0944e8dc3aaf59d7a97da45ce7a86ac5356daa6/packages/admin/src/BrowserComposer.tsx#L584) |

**Proposed first view.** Agent, destination and actual edit boundary → message → context count → "Preview outgoing turn" → "Send".

<a id="w12"></a>

### W12 · Context and history editor

**Purpose.** Decide which passages and earlier messages go into the next turn. **Busyness: high.** Two "Edit" controls, a disclosure and a second inclusion checkbox all lead to the same items.

**Today (labels spot-checked, counts unconfirmed).** The Context tab adds an "Edit" link, an "Edit context" disclosure, one summary per item and a count and size line. The editor has an "Include context" switch and, per item, "Remove item", "Pin item" or "Unpin item", "Trim excerpt", "Edit excerpt", "Restore original excerpt" and "Restore item". "Curate messages" adds one checkbox per earlier message.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-103 | W12 | "Edit" button, "Edit" link, "Edit context", "Send screen context" and "Include context" | **Merge.** The Context list is the editor, with one include switch for the turn. | One route to the items. 1.9.1 #7 renames the checkbox "Attach selected evidence (N items)". | [BrowserComposer.tsx:503](https://github.com/iokaio/airk/blob/a0944e8dc3aaf59d7a97da45ce7a86ac5356daa6/packages/admin/src/BrowserComposer.tsx#L503) · [ComposerContext.tsx:88](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/ComposerContext.tsx#L88) |
| S-104 | W12 | Trim, edit, pin, remove, restore, original text, provenance, budget and omissions | **Keep.** Distinguish a screen capture from an indexed source. Raw origin and revision in Details. | The user controls exactly what is sent. 1.9.1 #15 fixes the item cap and adds Cancel to "Edit excerpt". | [ComposerContext.tsx:35](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/ComposerContext.tsx#L35) |
| S-105 | W12 | "Curate messages" and restore actions | **Show only when relevant.** "Curate messages" when earlier messages exist; a restore action when something can be undone. | No control with nothing to act on. | [BrowserComposer.tsx:490](https://github.com/iokaio/airk/blob/a0944e8dc3aaf59d7a97da45ce7a86ac5356daa6/packages/admin/src/BrowserComposer.tsx#L490) · [BrowserComposer.tsx:590](https://github.com/iokaio/airk/blob/a0944e8dc3aaf59d7a97da45ce7a86ac5356daa6/packages/admin/src/BrowserComposer.tsx#L590) |

**Proposed first view.** Context with count and budget → cited excerpts with pin and remove → edit the selected excerpt.

<a id="w13"></a>

### W13 · Tool activity and live permissions

**Purpose.** See what the agent did and answer a permission request. **Busyness: moderate.** The same timeline appears under two tabs, and an idle tab takes space before any run.

**Today (verified in part).** The "Tool activity" tab says "No agent has run for this view." before a turn. During a turn the timeline is rendered under both "Conversation" and "Tool activity", with "Check turn status" and "Stop". A permission request already appears above every tab, with one button per offered answer.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-106 | W13 | "Tool activity" tab | **Show only when relevant.** Show it, with an event count, once a turn starts. Keep permission requests above every tab and "Stop" visible during a turn. | Two tabs until there is activity. | [BrowserComposer.tsx:510](https://github.com/iokaio/airk/blob/a0944e8dc3aaf59d7a97da45ce7a86ac5356daa6/packages/admin/src/BrowserComposer.tsx#L510) · [BrowserComposer.tsx:477](https://github.com/iokaio/airk/blob/a0944e8dc3aaf59d7a97da45ce7a86ac5356daa6/packages/admin/src/BrowserComposer.tsx#L477) |
| S-107 | W13 | Timeline under "Conversation" and under "Tool activity" | **Merge.** One timeline. Conversation shows the latest state and links to it. Witness, gaps, revision, capture limits, error and retry stay in Details. | The same events are not listed twice. | [BrowserComposer.tsx:475](https://github.com/iokaio/airk/blob/a0944e8dc3aaf59d7a97da45ce7a86ac5356daa6/packages/admin/src/BrowserComposer.tsx#L475) · [TurnActivity.tsx:36](https://github.com/iokaio/airk/blob/a0944e8dc3aaf59d7a97da45ce7a86ac5356daa6/packages/admin/src/TurnActivity.tsx#L36) |

**Proposed first view.** Current turn, running or needing permission → latest event → activity and "Stop".

<a id="w14"></a>

### W14 · Outgoing preview and excluded evidence

**Purpose.** Check the exact message, recipient and omissions before sending. **Busyness: moderate.** A necessary review with two entry points.

**Today (labels spot-checked, counts unconfirmed).** After preparation an "Outgoing preview" disclosure reads "Ready to send" or "Blocked". Ready, it offers "Inspect packet in workspace", which opens a second, full presentation of the message, destination, folder, included evidence, size and budget, with "Excluded from this message", "Edit selection" and "Restore removed item".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-108 | W14 | "Outgoing preview" disclosure and "Inspect packet in workspace" | **Merge.** One review view with a clear return to the draft. | One preview to read. | [BrowserComposer.tsx:531](https://github.com/iokaio/airk/blob/a0944e8dc3aaf59d7a97da45ce7a86ac5356daa6/packages/admin/src/BrowserComposer.tsx#L531) · [BrowserWorkbench.tsx:330](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserWorkbench.tsx#L330) |
| S-109 | W14 | Destination, billing or "unknown", message, working folder, effective permission, attachment, omitted and changed sources, "Send" | **Keep.** All visible at the moment of decision. Receipt and digest in Details; the complete export stays. | The send decision is informed. | [roleReview.ts:168](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/roleReview.ts#L168) · [BrowserWorkbench.tsx:338](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserWorkbench.tsx#L338) |

**Proposed first view.** Review outgoing message → recipient and access → included and omitted evidence → edit or "Send".

<a id="w15"></a>

### W15 · Feedback and issue reporting

**Purpose.** Review a public issue, then submit it or take the draft elsewhere. **Busyness: moderate.** Each step has a distinct public consequence.

**Today (labels spot-checked, counts unconfirmed).** The browser reaches the form from Help's "Report a problem" through a project picker. It starts with "Open feedback form", then a "Report type" menu, an "Issue title" input, one field per section, a diagnostics switch and "Preview issue". Review adds "Request issue confirmation"; without GitHub sign-in it offers "Open on GitHub", "Copy issue text" and "Open blank tracker form". VS Code also lists "Feedback and issue reporting" under "Project actions" and as a command, and adds "Submit public issue".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-110 | W15 | VS Code "Feedback and issue reporting" under "Project actions" | **Move.** Make Help's "Report a problem" the one entry in both hosts, and link to it from failure messages. Keep the draft across the trip. | One place to report. 1.9.1 #17 fixes the browser's hand-off into the form. | [editorShell.tsx:335](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/editorShell.tsx#L335) · [app.tsx:478](../../../../packages/admin/src/app.tsx#L478) |
| S-111 | W15 | Opt-in diagnostics, exact public preview, redaction, separate confirmation, uncertain-post recovery, local copy | **Keep.** Removing a step here could publish text by accident. | No loss. | [BrowserFeedback.tsx:104](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserFeedback.tsx#L104) · [BrowserFeedback.tsx:128](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/BrowserFeedback.tsx#L128) |

**Proposed first view.** Help → "Report a problem" → preview the exact public text → confirm or copy the draft.

<a id="vs-code"></a>

## VS Code

[E1](#e1) Workbench editor and Search · [E2](#e2) activities, conversation and preview · [E3](#e3) Management rail, focused index and export bank · [E4](#e4) Management Agents · [E5](#e5) other Management pages · [E6](#e6) Help and walkthrough · [E7](#e7) status bar and Activity Bar · [E8](#e8) Command Palette · [E9](#e9) Settings · [E10](#e10) pickers and result panels

<a id="e1"></a>

### E1 · Workbench editor, rail and Search

**Purpose.** Search the VS Code scope and inspect a result without leaving the editor. **Busyness: very high.** The full rail and conversation are joined by two search fields and two renderings of every result.

**Today (verified).** The same 19-entry rail as [W1](#w1), a "Switch project" button, a header search field, a "Project actions" disclosure ("Help", "Feedback and issue reporting", "Refresh project tree", "Open Management Impact") and the tree. The page adds a "Search the index" field, "Search", a status line and two disclosures. "Search options · scope and search tools" holds "Search for" ("Passages", "Code"; Passages is the default) and "Role". "Result order and pin controls" holds a second, older list of every result with "Open", an add-or-remove context button and "Pin to brief"; it is the only place with "Pin to brief". Each result in the main list has the same three buttons as the browser. Every completed header search replaces the result list with a "Where does … come from?" card; the way back is a button inside a closed disclosure (1.9.1 #13). While connecting, the rail shows only "Search", "Workspaces" and "Help".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-112 | E1 | "Result order and pin controls" | **Remove.** First move pin to the opened passage (S-072) and the scored-or-ordinary order switch to the main list. Keep location, score, the complete result and its export. | Ten results stop producing thirty hidden buttons. Same as 1.9.1 #13. | [editorShell.tsx:424](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/editorShell.tsx#L424) · [webview.ts:34](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/workbench/webview.ts#L34) |
| S-113 | E1 | Header search and "Search the index" | **Merge.** One query field (S-071). Keep "Search selection in Workbench", tree-scoped search, the error and the receipt. A header search shows the normal list. | One place to type and one list. 1.9.1 #13 fixes the replaced list and keeps both fields. | [editorShell.tsx:515](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/editorShell.tsx#L515) · [editorShell.tsx:387](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/editorShell.tsx#L387) |
| S-114 | E1 | "Switch project" button and "Workspaces" rail entry | **Merge.** Into the Project selector (S-139). Keep the window-scope review when the scope changes. | One control for the project, named the same in both hosts. | [editorShell.tsx:514](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/editorShell.tsx#L514) |
| S-115 | E1 | "Project actions": "Help", "Feedback and issue reporting", "Refresh project tree", "Open Management Impact" | **Merge.** "Help" is already in the rail; feedback moves to Help (S-110); impact opens from Activity (S-093); the refresh sits on the tree. The disclosure then holds nothing. The first draft kept it. | One fewer disclosure, and each button is where a user would look for it. 1.9.1 #20 renames "Open Management Impact" to match its command. | [editorShell.tsx:335](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/editorShell.tsx#L335) |

**Proposed first view.** Project selector → query, or the editor selection → results → passage with add and "Open file".

<a id="e2"></a>

### E2 · Workbench editor activities, conversation and preview

**Purpose.** Use selected evidence in an editor turn, or reopen its record. **Busyness: high.** The pane matches the browser's but several rail names open something else.

**Today (verified).** The conversation has the same three tabs, agent menu, message field, two checkboxes and base buttons as [W11](#w11), plus "More turn actions" ("Use in draft", "Stop"). "Workflow guide" shows four "Use [role] search" buttons that run a passage search at once; the Architect one then jumps to Conflicts. After a role is chosen the same launchers as [W3](#w3) appear. Rail aliases: "Run activity" opens the hold-decision form, "Change reports" the patch-review form, "Local records" the decisions review, "Query records" Management "Record settings", and "Assignments" and "Policy settings" both open Management Agents.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-116 | E2 | Project and agent chosen separately in search, review and send | **Merge.** Choose each once. Keep the folder, permission level, billing and Help-chat limits tied to the reviewed turn. | No second selection to keep in step. 1.9.1 #7 adds a "Working folder" menu to VS Code. | [editorShell.tsx:504](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/editorShell.tsx#L504) · [editorShell.tsx:490](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/editorShell.tsx#L490) |
| S-117 | E2 | "Use [role] search" buttons, role launchers, rail aliases that open fixed forms | **Remove.** Rail entries open real runs and records (S-091, S-096); reviews open from "New review" and from their evidence (S-078). | The rail opens what it names, and no search runs by itself. 1.9.1 #9 fixes the aliases the same way but keeps renamed launchers visible with disabled reasons; owner decision D-04. | [editorShell.tsx:321](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/editorShell.tsx#L321) · [editorShell.tsx:362](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/editorShell.tsx#L362) · [editorShell.tsx:382](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/editorShell.tsx#L382) |
| S-118 | E2 | "More turn actions", history curation, custom instruction fields, permission choices | **Show only when relevant.** Show each when it can be used. "Stop" is always visible during a turn, outside "More turn actions". | Fewer idle controls; "Stop" is never hidden. 1.9.1 #7 also moves "Stop" out. | [webview.ts:25](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/workbench/webview.ts#L25) · [editorShell.tsx:482](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/editorShell.tsx#L482) |

**Proposed first view.** Search or Context → Chat → recipient and access → "Preview outgoing turn" → "Send".

<a id="e3"></a>

### E3 · Management editor rail, focused index and export bank

**Purpose.** Manage the installation or one folder and return to the Workbench. **Busyness: high.** Two return controls can show at once, and every page with observations ends in eight export buttons and a checklist.

**Today (verified).** The rail has nine entries: "Indexes and sources", "Jobs and logs", "Service and recovery", "Agents" (group "Manage"); "Workspaces", "Record settings", "Local scoring status" (group "Settings"); "Back to Workbench", "Help". A focused index reduces it to four. The landing page is "Indexes and sources"; there is no Overview. Once a page has observations, a "Copy or save observations" disclosure holds "Copy all", "Save all", "Copy selected", "Save selected", the same four "as Markdown", and one checkbox per observation. A focused index adds "Return to Workbench", "Check index", "Review resume" and "Review index update".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-119 | E3 | "Back to Workbench" (rail) and "Return to Workbench" (focused index) | **Merge.** One "Back to Workbench" that keeps the focused index and the last selected job. | One way back. | [webview.ts:192](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/management/webview.ts#L192) · [management.tsx:329](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/management.tsx#L329) |
| S-120 | E3 | Eight buttons under "Copy or save observations" | **Merge.** One "Export…" (S-142): format, all or selected, copy or save. Keep exact JSON and Markdown, per-observation times and the file name. | Eight verbs become one. Same as 1.9.1 #20, which names it "Export this page"; agree one label (D-12). | [webview.ts:77](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/management/webview.ts#L77) |
| S-121 | E3 | Focused index view with reviewed resume and update | **Keep.** Adopt 1.9.1 #20's Overview as the landing page and keep the commands that open individual pages. | A tree click still lands on the right index. | [webview.ts:174](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/management/webview.ts#L174) · [contracts.ts:14](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/management/contracts.ts#L14) |

**Proposed first view.** Management → Overview, Indexes, Jobs, Agents, Service, Settings → "Back to Workbench".

<a id="e4"></a>

### E4 · Management editor · Agents, profiles, recording and policy

**Purpose.** Connect an agent for a folder and fix a connection problem. **Busyness: very high.** One page holds sign-in, endpoint health, connecting and disconnecting, skills and permissions, recording and policy.

**Today (labels spot-checked, counts unconfirmed).** Two menus ("Client", "Workspace folder") and five buttons ("Check installed agents and sign-in", "Review connection", "Review repairs", "Review disconnection", "Refresh"); the disclosures "Technical details", "Manual setup", "Skills and permissions", "Activity recording", "Browse saved run activity" and "Agent policy settings". Each opens another workflow: recording adds "Check recording hooks" and "Check paused folders"; saved activity adds "Check saved sessions" and "Read activity"; policy adds "New profile name", "Use profile", "Restore All Defaults" and per-setting editors.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-122 | E4 | "Check installed agents and sign-in", "Review connection", "Review repairs", "Review disconnection", "Refresh" | **Merge.** Per agent, offer the one action that applies and say why another is blocked. Disconnecting keeps its own confirmation. | The page answers "can I use this agent here?". 1.9.1 #20 adds the reasons and #8 fixes discovery. | [agents.tsx:479](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/agents.tsx#L479) |
| S-123 | E4 | "Browse saved run activity" | **Move.** To Activity (S-091), with the saved-session removal review. | History is found with history. | [recordSettings.tsx:242](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/recordSettings.tsx#L242) |
| S-124 | E4 | "Skills and permissions", "Activity recording", "Agent policy settings" | **Move.** To a settings page for the selected agent. The first draft sent recording to Record settings; hooks change one agent's configuration, so they stay with that agent, linked from Record settings. | The connection page is short; everything about one agent is in one place. 1.9.1 #20 instead keeps the sections here and adds a pointer line. | [management.tsx:224](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/management.tsx#L224) · settings.tsx:243 |

**Proposed first view.** Agents → agent, connection, sign-in → "Connect" or "Repair" → agent settings.

<a id="e5"></a>

### E5 · Management editor · Indexes, Jobs, Service, Workspaces, Records and Scoring

**Purpose.** Change the installation or the window, with the right scope and a review. **Busyness: high.** The editor reuses the browser pages and adds controls to the writable ones.

**Today (labels spot-checked, counts unconfirmed).** Indexes, Jobs and Service match [M3](#m3)–[M20](#m20), with "Open Workbench" on a selected index. "Workspaces" adds "This window" with "Review selection" and "Apply to this window" beside the saved folder defaults of [M23](#m23). "Record settings" adds editable policy menus, "Review changes", "Review access" ("Allow full text" or "Restrict full text"), "Saved searches and workflow guides" and "Browse saved run activity". Scoring shows two read-only indicator checkboxes, each beside a "Review setting" button.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-125 | E5 | "This window" and "Saved folder defaults" | **Keep.** Name both effects at review time: one applies now, the other changes future sessions. | The user knows which scope a change touches. | [workspaceDefaults.tsx:99](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/workspaceDefaults.tsx#L99) |
| S-126 | E5 | "Browse saved run activity" and "Saved searches and workflow guides" inside Record settings | **Move.** To Activity and Records. Capture, retention and access reviews stay together. | A settings page holds settings. | [management.tsx:69](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/management.tsx#L69) |
| S-127 | E5 | Indicator checkbox plus "Review setting", twice | **Merge.** One row per setting: its state as text and one action, confirmed before it changes. | No checkbox that cannot be clicked. Same as 1.9.1 #17. | `localScoring.tsx:86` · [management.tsx:42](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/editorWebview/management.tsx#L42) |

**Proposed first view.** Choose scope → settings or status → review the exact change → changed, queued or unknown.

<a id="e6"></a>

### E6 · Help editor, feedback and first-run walkthrough

**Purpose.** Get a trustworthy next step, including when the service is unavailable. **Busyness: high.** The Help editor repeats [M26](#m26), and the walkthrough treats opening the Workbench as proof of two different steps.

**Today (walkthrough verified).** The Help editor renders the [M26](#m26) page with host-aware destinations. The walkthrough "Get Started with AIRK" has four steps: "Install AIRK Service", "Create an index", "Search from VS Code", "Connect a coding agent". "Create an index" and "Search from VS Code" both complete when the "Open Workbench" command runs.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-128 | E6 | Help editor navigation | **Merge.** Apply the [M26](#m26) changes (S-061). Keep deep-linked articles and the offline guides. | One Help layout in both hosts. | [helpPanel.ts:54](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/management/helpPanel.ts#L54) |
| S-129 | E6 | Walkthrough steps and how they complete | **Keep.** Keep the steps; complete each on real state, not on a command. | A step is ticked when it is true. 1.9.1 #4 rewrites the walkthrough as five steps on context keys, adding "Trust this workspace"; adopt that. | [package.json:134](../../../../packages/vscode/package.json#L134) · [package.json:161](../../../../packages/vscode/package.json#L161) |
| S-130 | E6 | When the walkthrough is offered | **Show only when relevant.** Prominent while setup is incomplete; reachable from Help afterwards. | Experienced users are not prompted again. | [package.json:136](../../../../packages/vscode/package.json#L136) |

**Proposed first view.** Getting started → the next incomplete step and its action → Search Help.

<a id="e7"></a>

### E7 · Status bar and Activity Bar launcher

**Purpose.** Open AIRK or fix a setup problem from the editor frame. **Busyness: moderate.** Few controls, but a status that names a fault still opens the Workbench, and the side bar opens and then closes itself.

**Today (verified).** One status bar item whose click always runs "Open Workbench", whatever its text ("AIRK Service stopped", "AIRK Service not installed", "AIRK"). One Activity Bar icon with a view, "AIRK Workbench", that has no entries: showing it opens the Workbench editor and then closes the side bar. The empty view also defines one "Open Workbench" link.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-131 | E7 | Status bar click | **Merge.** The click runs the fix its text names; when healthy it opens the Workbench. | The status item does what it says. Same as 1.9.1 #4. | [serviceExtension.ts:148](../../../../packages/vscode/src/serviceExtension.ts#L148) |
| S-132 | E7 | Auto-open of the Workbench and auto-close of the side bar | **Remove.** The view lists the setup steps and "Open Workbench", as 1.9.1 #4 plans, and stays open. | The side bar behaves like any other view. Cost: one click to open the Workbench. 1.9.1 #4 recommends keeping the auto-open once setup is complete; owner decision D-11. | [index.ts:202](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/workbench/index.ts#L202) · [package.json:436](../../../../packages/vscode/package.json#L436) |

**Proposed first view.** AIRK, ready or action needed → "Open Workbench" or the named setup step.

<a id="e8"></a>

### E8 · Command Palette

**Purpose.** Reach a task by typing a verb. **Busyness: moderate** (the first draft said high). The palette shows only matching commands, so 26 visible titles are not 26 buttons.

**Today (verified).** 27 contributed commands: 19 always listed, 7 listed on a condition, 1 hidden ("Run Workbench Record Request"). Always listed: "Open AIRK Admin", "AIRK Service Installation Instructions", "Check for AIRK Service Again", "Enable Native Execution", "Manage Workspace Trust", "Show Extension Output", "Read and Export Workbench Records", "Open Workbench", "Feedback and Issue Reporting", "Open Management", "Review Changes and Agent Facts", "Manage Indexes and Sources", "Manage Jobs and Logs", "Manage Service and Recovery", "Switch Workspace Scope", "Connect and Repair Agents", "Manage Record Settings", "Local Scoring Status", "Open Help". Conditional: "Start AIRK Service", "Install AIRK Service", "Connect / Reconnect Service", "Connect Coding Agent…", "Reconnect Coding Agents…", "VS Code / Copilot MCP Controls", "Search selection in Workbench". One title shows the prefix twice ("AIRK: AIRK: Read and Export Workbench Records"). The extension contributes no key bindings.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-133 | E8 | All listed commands, including the per-page ones | **Keep.** Keep the command identifiers. Fix the titles and drop the hidden duplicate as 1.9.1 #4 plans. The first draft moved the per-page commands behind a second picker; a palette entry costs nothing until typed, and "AIRK jobs" would stop working. | Keyboard users keep direct access to every page. | [package.json:191](../../../../packages/vscode/package.json#L191) · [serviceExtension.ts:626](../../../../packages/vscode/src/serviceExtension.ts#L626) |
| S-134 | E8 | "Enable Native Execution", "Manage Workspace Trust", "AIRK Service Installation Instructions", "Check for AIRK Service Again" | **Show only when relevant.** List a recovery command when its condition holds. An untrusted window still lists its safe fix. | Fewer irrelevant matches. 1.9.1 #4 moves the other way for gated commands, listing them greyed out so users can see they exist; settle one rule. | [package.json:265](../../../../packages/vscode/package.json#L265) |

**Proposed first view.** AIRK → "Open Workbench", "Open Management", "Open Help" and any recovery command that applies.

<a id="e9"></a>

### E9 · VS Code Settings

**Purpose.** Set a machine-level execution or agent preference. **Busyness: low.** Four settings; the "Command Line" group also holds appearance.

**Today (verified).** Two groups. "AIRK: Command Line" holds `airk.mcp.responseMode`, `airk.runtime.nativeExecution` and `airk.appearance`. "AIRK: Agent connections" holds `airk.mcp.registrationEnabled`. The title-bar "Dark" switch already writes `airk.appearance`.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-135 | E9 | The four settings and their scopes | **Keep.** | Removing native execution or registration would remove real control. | [package.json:411](../../../../packages/vscode/package.json#L411) |
| S-136 | E9 | Setting groups | **Move.** `airk.mcp.responseMode` joins "AIRK: Agent connections"; retitle "AIRK: Command Line" to "AIRK". The first draft proposed three groups for four settings and a merge of the appearance preference that already exists. | Each setting sits under a title that describes it. Same as 1.9.1 #4. | [package.json:411](../../../../packages/vscode/package.json#L411) · [appearance.ts:5](../../../../packages/vscode/src/appearance.ts#L5) |

**Proposed first view.** AIRK settings → appearance and native execution → agent connections.

<a id="e10"></a>

### E10 · Impact, saved-search and record-export pickers and result panels

**Purpose.** Run one read or export and inspect its bounded result. **Busyness: high.** The pickers are focused, but each result panel carries its own large rail and several entries first ask the user to name a tool.

**Today (labels spot-checked, counts unconfirmed).** One host picker at a time. Impact offers eight choices; the saved-search picker seven; record export one multi-select of record classes. A result opens in its own panel with a nine-entry Management or eleven-entry Workbench navigation and a back action.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-137 | E10 | Impact, saved-search and record-export pickers | **Move.** Offer each action on the selected source, run or record, with its scope filled in. Keep the commands for work that starts with no selection. | The user does not have to name a tool first. | [impact.ts:23](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/management/impact/impact.ts#L23) · [workbenchRecipes.ts:96](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/workbenchRecipes.ts#L96) |
| S-138 | E10 | Result panel's own navigation | **Merge.** "Back to [origin]" and the common shell. Keep the exact input and result, source identity, incomplete rows, continuation, retry and raw export in Details. | One navigation, not a third. | [resultPanel.ts:10](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/management/impact/resultPanel.ts#L10) · [resultPanel.ts:79](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/management/impact/resultPanel.ts#L79) |

**Proposed first view.** Selected item → action → result and its limits → back to the source.

<a id="shared-ui"></a>

## Shared UI

[S1](#s1) shell, appearance and status · [S2](#s2) Details, export and row selection · [S3](#s3) saved decisions · [S4](#s4) recommendation and wording review · [S5](#s5) patch review, worksheet and hold · [S6](#s6) witnessed case · [S7](#s7) unshipped legacy hub and pilot pane

<a id="s1"></a>

### S1 · Shared shell, appearance, cards, lists and status

**Purpose.** Show the current project, task and next action in both graphical hosts. **Busyness: high.** One reusable shell supplies most of the repetition.

**Today (verified).** The shell prints the project three times: under "Active project" in the rail, in the breadcrumb "Workspace / [project] / [page]", and beside a switch control ("Switch workspace" in the browser, "Switch project" in VS Code). It also supplies the rail of [W1](#w1), the header search, the page title and the "Dark" switch in the title bar. The conversation card adds three tabs. Tables, lists and empty states add no buttons of their own.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-139 | S1 | "Active project" label, breadcrumb project, "Switch workspace" / "Switch project" | **Merge.** One named Project selector that shows the project and its covered folders and changes it. Changing project keeps the draft or asks what to do with it. | The project is named once, in the same place in both hosts. 1.9.1 #5 owns the word (owner decision D-02). | [shell.ts:84](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/shell.ts#L84) · [shell.ts:87](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/shell.ts#L87) · [shell.ts:90](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/shell.ts#L90) |
| S-140 | S1 | Headings, keyboard navigation, alert and loading states, high contrast, accessible names | **Keep.** | They explain state or make the page usable. | [presentation.ts:77](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/presentation.ts#L77) |
| S-141 | S1 | "Dark" switch in the title bar | **Keep.** The first draft moved it into settings. The owner decided on 10 December 2026 that one Light/Dark switch appears on every surface. | No change. | [appearance.ts:16](../../../../packages/ui/src/appearance.ts#L16) · [ui-fix-inventory.md:33](../../../campaigns/workbench-v2/ui-fix-inventory.md#L33) |

**Proposed first view.** Project selector and task → the task and its result → actions on the selection.

<a id="s2"></a>

### S2 · Details, export and row selection

**Purpose.** Inspect or share the exact result of a read. **Busyness: high.** Each host arranges the same choices differently, and one of them asks the user to decode eight verbs.

**Today (verified).** "Technical details" is a disclosure with "Copy JSON", an optional "Download JSON" and the raw value. The Workbench uses an "Export [kind]" disclosure with a "Format" menu ("JSON", "Markdown"), "Select rows" and "Copy complete export" / "Save complete export"; choosing rows adds a filter, row checkboxes and "Use complete result", and the buttons then say "selected". Catalog pages add "Copy Markdown" and "Export Markdown". VS Code Management has the eight-button bank of [E3](#e3). On the Records page "Copy complete export" copies only the page on screen (1.9.1 #16).

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-142 | S2 | Export banks in the three places | **Merge.** One "Export…": format; complete result or selected rows; copy or save. State how many rows and pages it holds and what was withheld. | One export to learn. The bytes are unchanged, and a subset is never called complete. 1.9.1 #16 and #20 make the same repairs separately. | [WorkbenchExportControls.tsx:80](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchExportControls.tsx#L80) · [WorkbenchExportControls.tsx:99](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchExportControls.tsx#L99) |
| S-143 | S2 | "Technical details" and the notices printed above results | **Move.** One "Details" disclosure per result: readable provenance, original location and revision, readiness, per-folder coverage, limits and omissions, continuation and error detail first; the raw JSON with copy and download below. The count, the scope, any partial, stale or omitted warning, and a failure with its retry stay outside it. | Results come first and nothing is deleted. 1.9.1 #14 calls its section "Search details" and #2 keeps "technical details"; agree one label (D-12). | [presentation.ts:51](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/presentation.ts#L51) |
| S-144 | S2 | Row selection; complete observed result versus whole collection | **Keep.** | Users need portable evidence and an honest subset label. | [WorkbenchExportControls.tsx:85](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/WorkbenchExportControls.tsx#L85) · [CatalogObservation.tsx:34](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/CatalogObservation.tsx#L34) |

**Proposed first view.** Result with its scope and any partial flag → Details and "Export…" → scope and format → copy or save.

<a id="s3"></a>

### S3 · Saved decisions and disposition form

**Purpose.** Record a decision with a reviewer, a note and citations, or reopen one. **Busyness: high.** Creating a decision and browsing earlier ones share a form on the Records landing page.

**Today (labels spot-checked, counts unconfirmed).** Two menus ("Folder", "Disposition"), two inputs ("Reviewer", "Review note"), one save button named for the disposition ("Save recommendation", "Offer patch", "Save hold decision", "Accept wording") and "Find saved decisions". A result adds a "Saved decision" menu, "Open saved decision", "Show more decisions", "Show note text" and "Show citation details".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-145 | S3 | Decision form on the Records landing page | **Move.** To a "New decision" action on a selected source or on Records filtered to decisions. Keep reviewer, note, destination index and the source checks before saving. | Records opens on records. | [dispositionScreen.ts:207](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/dispositionScreen.ts#L207) |
| S-146 | S3 | "Find saved decisions" and the "Saved decision" menu | **Merge.** Into the Records list (S-096). Keep "Show more decisions" and the note and citation reads, with omissions and retry. | One way to find a saved decision. | [dispositionScreen.ts:234](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/dispositionScreen.ts#L234) |
| S-147 | S3 | Save button named for the disposition | **Keep.** A recommendation, a patch offer, a hold and a wording acceptance have different consequences. | The button says what will be recorded. | [disposition.ts:4](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/disposition.ts#L4) |

**Proposed first view.** Decisions → a saved decision or "New decision" → note and cited sources → save.

<a id="s4"></a>

### S4 · Architecture recommendation and wording review

**Purpose.** Compare two options or two wordings and save a decision tied to passages. **Busyness: high.** The first view is a staged presentation, its inputs are hidden behind "Edit review", and it can look complete before a source is chosen.

**Today (labels spot-checked, counts unconfirmed).** Five buttons: "Edit review", "Prepare decision record" or "Review proposed wording" (then "Save recommendation" or "Accept wording"), a source button, "+ Add to context", "Pin to brief". "Edit review" opens 10 or 11 inputs, menus for the governing source and destination index, and "Done editing". The form titles come from the design storyboard: "Decide the export contract", "Revise the compatibility guide".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-148 | S4 | How the two forms are opened | **Show only when relevant.** Open them from "New review" in Records, from a comparison (S-086) or from a saved record. Both record types and their reopen paths stay. | Searchers do not meet review forms. Cost: reviews are found from Records, not from Search. 1.9.1 #9 keeps launchers on Search; owner decision D-04. | [editorialReview.ts:27](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/editorialReview.ts#L27) |
| S-149 | S4 | "Edit review" link and separate draft and decision steps | **Merge.** One editable form with an explicit final save and the standard source inspector. Keep author, destination, citations and the pending-owner state. | The inputs are visible. 1.9.1 #9 opens the form when empty and lists what is missing beside the disabled button. | [editorialScreen.ts:89](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/editorialScreen.ts#L89) · [editorialScreen.ts:114](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/editorialScreen.ts#L114) |
| S-150 | S4 | Storyboard titles and instructions | **Remove.** Use neutral names and the user's own subject and sources. | No story from another project. Same as 1.9.1 #9, whose wording the owner approves. | [editorialScreen.ts:124](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/editorialScreen.ts#L124) |

**Proposed first view.** New recommendation or wording review → two options and a source → author and explicit save.

<a id="s5"></a>

### S5 · Patch review, QA worksheet and hold decision

**Purpose.** Compare a change with indexed evidence and record what can be signed off. **Busyness: high.** Three legitimate tasks each have a role-specific launcher, their own source actions and a report card.

**Today (labels spot-checked, counts unconfirmed).** Five buttons: "Edit review", a primary action ("Save review note", "Inspect exported output" or "Save hold decision"), a source button ("Open governing passage" or "Open earlier worksheet"), "+ Add to context", "Pin to brief". A patch adds "Inspect candidate". "Edit review" opens four or eight inputs and two source menus.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-151 | S5 | How the three forms are opened | **Show only when relevant.** Open the matching review from a selected change, worksheet or recorded run, or from "New review". Keep the evidence scope and the reason a sign-off is on hold visible. | A review starts from its evidence. 1.9.1 #9 as for S-148. | [runReview.ts:7](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/runReview.ts#L7) |
| S-152 | S5 | Per-form source inspection, "+ Add to context", "Pin to brief" | **Merge.** Use the standard inspector. Keep the tested revision, source and log, observations, note and follow-up in Details. | One inspector to learn. 1.9.1 #15 renames the context button for what it does ("Show in context", "Restore to context"). | [runEvidenceScreen.ts:115](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/runEvidenceScreen.ts#L115) |
| S-153 | S5 | "Save review note", "Inspect exported output", "Save hold decision" | **Keep.** Inspecting indexed output and recording a review have different outcomes. | A worksheet check is not mistaken for a witnessed run. | [runEvidenceScreen.ts:105](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/runEvidenceScreen.ts#L105) |

**Proposed first view.** The selected change or worksheet → checked revision, outcome and gap → inspect evidence or save.

<a id="s6"></a>

### S6 · Witnessed QA case, qualification and saved acceptance

**Purpose.** Check a witnessed run against independent expectations before recording acceptance. **Busyness: very high.** The first action is usually disabled, and its prerequisites are typed identifiers spread over several places.

**Today (labels spot-checked, counts unconfirmed).** Five buttons: "Accept this case", "Review details", "Open receipt", "+ Add to context", "Pin to brief". "Review details" adds a record-index menu and typed "Witnessed run ID" and "Saved Decision ID" fields. A witness adds a fixture menu, two expected SHA-256 values, expected-present and expected-absent text, an author, a coverage note and "Check this case". The card is labelled "Typed receipt · Manuscript DOCX". `manuscript_docx` is the only format the case witness contract defines.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-154 | S6 | Case entry by typed "Witnessed run ID" and "Saved Decision ID" | **Move.** Start from a list of witnessed runs or from the record. Keep typed identifiers under "Advanced" for recovery. | The user picks a run. Same direction as 1.9.1 #9, which adds "Find witnessed runs". | [caseScreen.ts:286](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/caseScreen.ts#L286) |
| S-155 | S6 | Two expected hashes, inclusion and exclusion checks, author, coverage note, "Accept this case" | **Keep.** The reviewer supplies the expected values. Never copy observed values into the expected fields. | Acceptance means an independent check. | [caseScreen.ts:266](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/caseScreen.ts#L266) |
| S-156 | S6 | Label "Manuscript DOCX" and format value `manuscript_docx` | **Keep.** Keep the format value; show it as "Word document (DOCX)". The first draft removed "Manuscript DOCX" as sample text. The value is part of the saved case decision, and changing it needs a contract decision. | The label stops sounding like a sample project and saved decisions still open. Same as 1.9.1 #9. | [caseScreen.ts:236](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/caseScreen.ts#L236) · [caseReview.ts:31](https://github.com/iokaio/airk/blob/v1.9.0/packages/ui/src/workbench/caseReview.ts#L31) |

**Proposed first view.** Witnessed run by name → expected build and fixture, compared → coverage note → "Accept this case".

<a id="s7"></a>

### S7 · Unshipped legacy hub and pilot pane

**Purpose.** None for users. **Busyness: not rated.** No shipped host shows this.

**Today (verified).** The source holds an older Search page with "Query" and "Evidence tools" buttons, and a "Shared view preview" pane. The browser entry point always passes the browser view, so the older page is reached only by tests, and no file imports the pane. The first draft counted this as a layout and marked its reachability unconfirmed.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-157 | S7 | Older "Query" / "Evidence tools" page; "Shared view preview" pane | **Remove.** Delete the dead code as 1.9.1 #17 plans: confirm with a clean compile that nothing imports it, move the tests that use it, and delete it in one mechanical change. | No user-visible change. The labels stop shaping tests and searches of the source. | [app.tsx:71](../../../../packages/admin/src/app.tsx#L71) · [main.tsx:43](../../../../packages/admin/src/main.tsx#L43) · [pilotPane.tsx:36](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/src/pilotPane.tsx#L36) |

<a id="terminal-workbench"></a>

## Terminal Workbench

[T1](#t1) project picker · [T2](#t2) frame, prompt and keys · [T3](#t3) Actions palette · [T4](#t4) search and source inspection · [T5](#t5) draft, evidence, preview and send · [T6](#t6) clients, permissions and live activity · [T7](#t7) records and transfer · [T8](#t8) decision, worksheet and case · [T9](#t9) Help, Help chat and feedback · [T10](#t10) launch and command help · [command catalogue](#commands)

<a id="t1"></a>

### T1 · Project picker and initial screen

**Purpose.** Open one project and know which indexed folders the terminal can read. **Busyness: moderate.** Identifiers and two ways to open a project compete with the names; the coverage shown at entry is useful.

**Today (labels spot-checked, counts unconfirmed).** One selectable row per project, up to six shown, a text entry, Up and Down, Enter to open, F2 to submit a typed number and F10 to exit. With a project already bound, the start screen shows the project, the agent and index coverage with "F5 Preview draft", "F1 Actions" and "F10 Exit".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-158 | T1 | Project selection, paging, membership, coverage at entry | **Keep.** A short coverage warning on entry; per-index readiness, errors and retry in Details. | The user knows what the session can read. 1.9.1 #19 adds feedback for an invalid entry and lets Enter open a typed number. | [project.rs:83](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live/project.rs#L83) · [project.rs:100](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live/project.rs#L100) |
| S-159 | T1 | Raw project identifiers on each row | **Move.** To Details, unless two projects share a name. Row numbers stay: they are how a row is picked. | Rows read as names. Operators can still get the identifier. | [project.rs:129](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live/project.rs#L129) |

**Proposed first view.** Choose project → name and coverage → Enter to open.

<a id="t2"></a>

### T2 · Console frame, prompt and keyboard navigation

**Purpose.** Know where typing goes and which key does the next thing. **Busyness: high.** Five tab-like words, a project line, several panels and a function-key bar share a small terminal, and Enter means different things by focus.

**Today (footer verified; other counts unconfirmed).** A header strip, "[Search]   Chat   Sub-agents   Records   Help", that looks like tabs but responds to no key; a project line; the composer; a main panel with optional side panels; and the footer "F1 Actions  F2 Run  F5 Preview  F6 Send  F8 Stop  F10 Exit  PgUp/PgDn". Enter previews typed text as a draft; slash commands run on F2.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-160 | T2 | Header strip "[Search]   Chat   Sub-agents   Records   Help" | **Merge.** One plain label, "[Project] / [view]". F1 and typed commands move between views. | No control that looks clickable and is not. 1.9.1 #19 recommends making the strip navigable with Tab instead; owner decision D-08. | [layout.rs:243](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live/terminal/layout.rs#L243) |
| S-161 | T2 | Footer of six function keys | **Show only when relevant.** Show the keys that fit the current focus, plus "F1 Actions" and exit. Show "F8 Stop" only when something can be stopped. Keep paging and the plain rendering. | A shorter footer that is always true. 1.9.1 #19 proposes one fixed four-item footer; either works if it is short. | [layout.rs:83](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live/terminal/layout.rs#L83) |
| S-162 | T2 | Preview, then explicit Send confirmation; paste protection | **Keep.** Show what Enter and F2 will do wherever input is accepted. | A pasted line never sends. 1.9.1 #19 lets Enter run a typed slash command and keeps the protection for pasted text. | [live.rs:736](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live.rs#L736) · [live.rs:744](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live.rs#L744) |

**Proposed first view.** "[Project] / Search" → current result → focused input → what Enter does, "F1 Actions", "F10 Exit".

<a id="t3"></a>

### T3 · Actions palette and slash commands

**Purpose.** Find and stage the next terminal action without remembering its spelling. **Busyness: very high.** The unfiltered palette mixes beginner reads, record plumbing and expert review commands in one flat list.

**Today (verified).** F1 opens "Workbench tasks": a filter and 59 rows before filtering, 53 from the command list and 6 mapped from the draft commands, across 40 verbs. The mapping turns the three `/context` definitions into three identical rows, "/context list  Show selected context". Each row stages only its leading words, the text before its first argument, so several different rows stage the same text; for example the three `/mode` rows stage "/mode", "/mode" and "/mode acknowledge". The footer is "Up/Down Select   Enter Place in composer   Esc Back   F10 Exit". The full syntax is in the [catalogue](#commands).

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-163 | T3 | The two extra "/context list" rows | **Remove.** | No command is lost. | [live.rs:143](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live.rs#L143) · [draft.rs:14](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/draft.rs#L14) |
| S-164 | T3 | Flat list of 59 rows | **Merge.** Four task groups: Search, Draft and send, Records, Help. One row per distinct staged command. An "All commands" entry and the filter reach every advertised verb. | A beginner sees about a dozen tasks. 1.9.1 #19 wants every draft option listed in the palette; list them under "All commands". | [views.rs:1210](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live/views.rs#L1210) · [live.rs:137](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live.rs#L137) |
| S-165 | T3 | Permission answers, sub-agent controls, index set-up, witnessed-case actions | **Show only when relevant.** List each when its prerequisite exists. Typing the command still works and explains what is missing. | The list reflects what can be done now. | [live.rs:101](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live.rs#L101) |

**Proposed first view.** "F1 Actions" → filter or choose a group → task → staged with its required arguments.

<a id="t4"></a>

### T4 · Search, result selection and source inspection

**Purpose.** Search indexed material, open a passage and decide whether to attach it. **Busyness: moderate.** The result list works; the commands for the next step are harder to find than the search.

**Today (labels spot-checked, counts unconfirmed).** `/search <query>`, an "Indexed passages" list, a "Search scope" panel and a footer with Up and Down, "Enter Open", "F2 Run", "F3 Full result", "F1 Actions". `/more` continues, `/excerpt` opens a row, `/index-setup` addresses an unpublished member, `/evidence add` attaches, `/export` saves the complete last result. `/find`, `/read-document`, `/impact`, `/related`, `/map` and `/tests` are specialist reads.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-166 | T4 | Result list, selected source, complete native output, `/export` | **Keep.** Keep original locations, revisions, member coverage, limits, continuation and retry. Describe test candidates as candidates. | The terminal already has the one list the graphical hosts need. | [views.rs:1242](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live/views.rs#L1242) |
| S-167 | T4 | `/more`, `/evidence add`, `/index-setup` | **Show only when relevant.** Offer each on the result when it applies. Specialist reads stay under F1 and as typed commands. | The next step is shown where the result is. | [live.rs:82](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live.rs#L82) |

**Proposed first view.** Query → passage list, marked partial if so → open passage → attach, Details.

<a id="t5"></a>

### T5 · Draft, evidence, history, preview and send confirmation

**Purpose.** Review the exact prompt and what the agent will receive before sending. **Busyness: high.** "Evidence" and "context" name overlapping things, but the original and edited text, billing uncertainty and size limits all matter to a real send.

**Today (labels spot-checked, counts unconfirmed).** A composer, an evidence list with an include status, a "Draft and destination" side panel and a footer. The preview shows the prompt, destination and write boundary, agent, permission, billing, history, sub-agent admission, optional skill, the evidence list, size and budget, and omissions. `/context` and `/evidence` edit attachments, `/history` curates earlier messages, `/draft` and `/skill` edit the draft. F5 previews; F6 opens the send confirmation.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-168 | T5 | `/evidence` and `/context` vocabulary | **Merge.** One word for attached material, the same word the graphical hosts use. Keep both commands as aliases. The first draft proposed "Attachments", a third word; 1.9.1 #7 renames the graphical control to "evidence". | One name across three hosts. Owner decision D-12. | [views.rs:1305](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live/views.rs#L1305) |
| S-169 | T5 | Prompt, agent and destination, effective write permission, admission, billing uncertainty, warnings, omissions, explicit send | **Keep.** Exact payload, history, original provenance and failure detail stay available. | The send decision is informed. | [views.rs:1407](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live/views.rs#L1407) · [live.rs:804](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live.rs#L804) |
| S-170 | T5 | `/skill` administration and the JSON forms of `/context add`, `/history add`, `/skill set` | **Move.** Under "All commands" (S-164). | Everyday draft tasks come first; the exact verbs still work. | [draft.rs:14](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/draft.rs#L14) |

**Proposed first view.** Draft → agent, folder, permission → preview of prompt, attachments and omissions → confirm send.

<a id="t6"></a>

### T6 · Client selection, permissions, sub-agents and live activity

**Purpose.** See what the active agent may do and answer a request or stop a run. **Busyness: high.** Installed capabilities, draft admission, a pending request and a live sub-agent have different lifetimes; shown together, idle controls look usable.

**Today (labels spot-checked, counts unconfirmed).** A clients view with one row per agent; a permissions view with one option per offered answer; a sub-agents view with the parent, "Allow sub-agents: On" or "Off" and one row per observed child; an activity view. `/client`, `/mode`, `/permission`, `/subagents on|off`, `/stop [child-id]`, `/turn-activity` and `/trail` act on them.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-171 | T6 | Permission answers, stop targets, sub-agent admission | **Show only when relevant.** Answers when a request is pending; stop targets while something runs; admission only for an agent that supports it. An unavailable capability keeps its reason in Details. | Nothing idle looks actionable. | [views.rs:1120](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live/views.rs#L1120) · [views.rs:1162](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live/views.rs#L1162) |
| S-172 | T6 | `/activity`, `/turn-activity`, `/trail` | **Merge.** One "Activity" task with live and recorded views. Keep the three commands, the source and time of each event, recording gaps and continuation. | One name for "what happened", matching the graphical Activity (S-091). | [live.rs:111](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live.rs#L111) |
| S-173 | T6 | Full access acknowledgement; exact target for Stop | **Keep.** Keep availability, sign-in and a pending choice distinguishable. | The risky steps stay explicit. | [live.rs:116](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live.rs#L116) |

**Proposed first view.** Agent and effective permission → the urgent request or active run → Details, stop a named target.

<a id="t7"></a>

### T7 · Records and transfer

**Purpose.** Find a saved item, read it, or move a portable copy. **Busyness: high.** A numbered menu of record classes and separate export and import syntax appear before any record is chosen.

**Today (labels spot-checked, counts unconfirmed).** `/records` lists a page, `/record <number>` opens one, `/records more` continues. `/transfer` shows one numbered choice per record class and two usage examples, then a review of the export or import with its omissions.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-174 | T7 | `/records`, `/record <number>`, reopening a decision | **Merge.** One "Records" task: a list and a type choice. Keep every record class, unavailable and omitted items, and paging. Recorded activity stays under Activity (S-172); the first draft placed it in both. | One starting point for saved items. | [live.rs:106](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live.rs#L106) |
| S-175 | T7 | `/transfer` | **Show only when relevant.** Offer it on the selected type or record, then choose export or import and preview. Keep destination, format, omitted references and the reviewed confirmation. | Transfer starts from a record. Cost: one more step for bulk transfers. | [transfer.rs:461](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live/transfer.rs#L461) |

**Proposed first view.** Records → type and item → read details → export or import.

<a id="t8"></a>

### T8 · Decision, worksheet and witnessed case panels

**Purpose.** Review evidence for one decision and save only what the evidence supports. **Busyness: high.** Three verbs expose an expert workflow through many syntax variants, for a much smaller audience than search.

**Today (labels spot-checked, counts unconfirmed).** `/worksheet` takes two sources and two expected strings. `/review` starts, edits, saves and reopens a decision. `/case` opens a witnessed run from a numbered list, checks it, accepts it and reopens it. Acceptance has its own confirmation with "F2 Confirm acceptance".

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-176 | T8 | `/worksheet`, `/review`, `/case` | **Move.** To a "Review" group under "All commands", and offer each on a record that qualifies. The verbs, saved decisions and receipts are unchanged. | Eleven rows leave the default list. | [live.rs:122](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live.rs#L122) · [live.rs:128](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live.rs#L128) |
| S-177 | T8 | Explicit save and accept; independent expectations; qualification failures | **Keep.** A worksheet that passes is a check of output, not proof of the program. | A decision records only what was checked. | [cases.rs:350](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live/cases.rs#L350) · [decisions.rs:245](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live/decisions.rs#L245) |

**Proposed first view.** Record or evidence → the review that applies → checks and gaps → confirm the outcome.

<a id="t9"></a>

### T9 · Help, read-only Help chat and feedback

**Purpose.** Find release guidance or report a problem without sharing project content by accident. **Busyness: low.** Plain-language Help works without a turn.

**Today (labels spot-checked, counts unconfirmed).** `/help [question]` returns numbered guides; `/help <number>` opens one; `/help next` continues. `/help-chat <question>` previews a separate read-only turn. `/feedback` opens a public-issue review.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-178 | T9 | `/help` with paging; review before a model send; confirmation before a public issue | **Keep.** | Offline Help comes first, and nothing is sent unreviewed. | [help.rs:143](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live/help.rs#L143) · [help.rs:195](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live/help.rs#L195) |
| S-179 | T9 | `/help-chat`, `/feedback` | **Show only when relevant.** Offer Help chat after a Help search or article, and feedback as a secondary action. | The offline guide gets the first line; both routes stay. | [live.rs:118](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live.rs#L118) |

**Proposed first view.** Help question → guide title and section → next, ask in Help chat, feedback.

<a id="t10"></a>

### T10 · Console launch, browser hand-off and command help

**Purpose.** Start the terminal or browser Workbench and learn which operations need a live session. **Busyness: moderate.** The standalone `send` looks like the reviewed send and always refuses.

**Today (verified).** `airk workbench` opens the picker and console; `--console` selects it; `--web` opens the browser. Help lists four subcommands: `clients`, `agent`, `preview`, `send`. `airk workbench send --preview-file …` always returns the owner-unavailable refusal: a local preview grants no send authority.

| ID | Screen | Control or feature | Recommendation | User value or loss | Files |
| --- | --- | --- | --- | --- | --- |
| S-180 | T10 | `airk workbench send` in help | **Remove.** Hide it from help, keep the refusal, and have the refusal say how to send from the live console. | Nobody loses a working route. Same as 1.9.1 #19. | [workbench.rs:77](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/cli/workbench.rs#L77) |
| S-181 | T10 | `clients`, `preview`, the `agent` operations, launch scope, browser hand-off | **Keep.** Report the real failure or the real destination, and how long the helper lives. | 1.9.1 #19 adds specific `--web` errors and a success line. | [workbench.rs:116](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench.rs#L116) · [workbench.rs:702](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench.rs#L702) |

**Proposed first view.** `airk workbench [project]` → terminal or `--web` → live session → `/preview`, `/send`.

<a id="commands"></a>

### Terminal command catalogue

These are the commands the 1.9.0 console advertises, checked against the source. A numbered argument selects an entry from the page on screen. The palette shows the first 36 verbs as 53 rows and the last four as six rows ([T3](#t3)). [live.rs:80](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live.rs#L80) · [draft.rs:14](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/draft.rs#L14)

| Verb | Syntax in the console | Purpose | Layout |
| --- | --- | --- | --- |
| /search | `/search <query>` | Search indexed passages | [T4](#t4) |
| /more | `/more` | Continue the most recent Search page | [T4](#t4) |
| /index-setup | `/index-setup <number>` | Open index management for an unpublished Search member | [T4](#t4) |
| /excerpt | `/excerpt <number>` | Inspect a returned indexed passage | [T4](#t4) |
| /find | `/find <query>` | Find code definitions or uses | [T4](#t4) |
| /read-document | `/read-document <file>` | Read a document by path or Search passage number | [T4](#t4) |
| /impact | `/impact <paths>` | Review changed paths or paste a unified diff | [T4](#t4) |
| /related | `/related <symbol or file>` | Read related code or enter change followed by a description | [T4](#t4) |
| /map | `/map [focus]` | Read all relationships, components or testing | [T4](#t4) |
| /tests | `/tests <file>` | Find candidate tests for an indexed file | [T4](#t4) |
| /evidence | `/evidence`<br>`/evidence add <screen or number>`<br>`/evidence pin\|remove\|restore <number>`<br>`/evidence trim <number> \| <text>`<br>`/evidence original <number>` | Inspect the draft evidence. Attach the current read or a Search passage. Change an attachment in the draft. Keep selected text from an attachment. Restore the original excerpt | [T5](#t5) |
| /export | `/export <file>` | Save the complete last result to a new JSON file | [T4](#t4) |
| /preview | `/preview` | Review the exact outgoing packet | [T5](#t5) |
| /retry | `/retry` | Prepare a fresh preview after agent feedback | [T5](#t5) |
| /send | `/send` | Request a fresh Send confirmation | [T5](#t5) |
| /permission | `/permission`<br>`/permission <number>` | Inspect pending requests and offered choices. Answer the reviewed permission request | [T6](#t6) |
| /subagents | `/subagents`<br>`/subagents on\|off` | Show current children and their status. Set child admission on a draft | [T6](#t6) |
| /stop | `/stop [child-id]` | Stop an active turn or child | [T6](#t6) |
| /records | `/records`<br>`/records more` | Browse saved records. Open the next page of records | [T7](#t7) |
| /record | `/record <number>` | Open a record from the displayed page | [T7](#t7) |
| /transfer | `/transfer` | Review an export or import of saved records | [T7](#t7) |
| /turn-activity | `/turn-activity [more]` | Read the current turn's recorded outline and agent reply | [T6](#t6) |
| /trail | `/trail [current\|more]` | Reopen recorded activity or load its next page | [T6](#t6) |
| /clients | `/clients` | List installed client capabilities | [T6](#t6) |
| /skills | `/skills [agent [install\|update\|remove\|restore skill revision]]` | Manage personal AIRK skills | [T6](#t6) |
| /client | `/client <adapter>` | Select a client for subsequent previews | [T6](#t6) |
| /mode | `/mode [full\|auto\|ask\|inherit\|read-only]`<br>`/mode save\|clear\|revoke`<br>`/mode acknowledge` | Inspect or change the draft permission. Save the selected level, clear it, or revoke Full access acknowledgement. Acknowledge the warning you reviewed | [T6](#t6) |
| /help | `/help [question]` | Search the release guides in plain words | [T9](#t9) |
| /help-chat | `/help-chat <question>` | Preview a read-only Help chat turn | [T9](#t9) |
| /feedback | `/feedback` | Review a public issue before posting | [T9](#t9) |
| /scoring | `/scoring [on\|off\|screen on\|screen off]` | Inspect or change local scoring | [M25](#m25) |
| /worksheet | `/worksheet <present source> <absent source> \| <present> \| <absent>` | Check indexed output excerpts | [T8](#t8) |
| /review | `/review new <approval\|patch\|hold\|wording> [evidence number]`<br>`/review subject\|first\|second\|basis\|author <text>`<br>`/review save\|confirm`<br>`/review reopen <number>`<br>`/review note\|citation [number]` | Start a local role decision. Edit a review field. Review and confirm a scoped save. Reopen a decision from the Records page. Read a single reopened detail | [T8](#t8) |
| /case | `/case open [number]`<br>`/case check <present> \| <absent>`<br>`/case accept <author> \| <note>`<br>`/case reopen <number>`<br>`/case note\|receipt` | Browse or open a witnessed QA run. Check the build and fixture from the selected run. Accept this case after qualification. Reopen a case decision from the Records page. Read one detail of the reopened decision | [T8](#t8) |
| /activity | `/activity` | Show live output and outcomes | [T6](#t6) |
| /exit | `/exit` | Close this console owner | [T2](#t2) |
| /draft | `/draft <prompt> \| show` | Edit or inspect the local prompt | [T5](#t5) |
| /context | `/context on\|off\|list\|budget <bytes>\|add <evidence JSON>`<br>`/context pin\|unpin\|remove\|restore\|original <id>`<br>`/context trim <id> <start-byte> <end-byte> \| edit <id> <text>` | Review inclusion, budget, origin and edits to one item | [T5](#t5) |
| /history | `/history list\|add <entry JSON>\|keep <number>\|exclude <number>\|undo <number>` | Choose which earlier exchanges go into the next preview | [T5](#t5) |
| /skill | `/skill list\|show\|select <name>\|base on\|off\|set <skill JSON>\|clear` | Choose outgoing instructions. `/skills` manages personal skills | [T5](#t5) |

<a id="cross-cutting"></a>

## Cross-cutting simplifications

Eight changes account for most of the recommendations. Each row names the recommendations it bundles and the 1.9.1 items that touch the same code.

| ID | Change | What it means | Recommendations | 1.9.1 items |
| --- | --- | --- | --- | --- |
| X-01 | One rail and one Project selector | Seven rail entries: "Search", "Evidence", "Context", "Activity", "Records", "Management", "Help". One selector names the project and its covered folders and changes it; the tree opens from "Browse files". A project change keeps the draft or asks. Old addresses, bookmarks, the editor selection command and focused-index routes still land in the right place. | S-002, S-052, S-064, S-065, S-067, S-068, S-114, S-139 | #5, #6, #16, #20, #21 |
| X-02 | One query, one result list, one inspector | A result has a title that opens the passage in place, a location and "+ Add to context". Pin, citation check, "Open file", result order and export belong to the opened passage or the list. The header field and Ctrl+K are the same field. | S-071–S-074, S-080, S-112, S-113 | #10, #11, #13 |
| X-03 | One status line and one Details per result | Beside the result: the count, the scope, any partial, stale or omitted warning, a failure with its retry, and any limit that changes how to read the result. In Details: provenance, original location, indexed revision, readiness, per-folder coverage, truncation, budget, order, continuation, original errors, then the raw result. A failure is never visible only inside Details. | S-006, S-075, S-143 | #2, #14 |
| X-04 | One "Export…" with an explicit scope | Format; complete result or selected rows; copy or save. It states how many rows and pages it holds and what was withheld. A complete page of a paged collection is still a subset. | S-042, S-120, S-142 | #16, #20 |
| X-05 | One recipient summary and one reviewed send | The agent is chosen once per draft. One summary gives the working folder, the real edit boundary, the effective permission and the write warning. Preview, then explicit Send, with the destination, omissions, size, history and risk acknowledgement in view. Permission requests and "Stop" are visible during a turn. | S-101–S-103, S-106–S-108, S-116, S-169 | #7 |
| X-06 | Activity, Records and Settings each hold one kind of thing | Activity lists observed runs and their gaps. Records lists saved items by type, title and scope. Settings govern capture and retention. Each task links to the one canonical read. | S-057, S-091, S-092, S-094, S-096, S-097, S-123, S-126, S-172, S-174 | #9, #16 |
| X-07 | A control appears when it can act, and says why when it cannot | The next required action shows a reason when blocked. Optional expert actions appear when they apply. Where a host cannot do something, it names the host that can. Unknown, unobserved, unavailable, stale and failed stay distinct states. | S-017, S-023, S-043, S-058, S-060, S-100, S-118, S-161, S-165, S-171 | #1, #2, #17 |
| X-08 | No sample content and no role mode | Role tips move to Help. A review opens from a change, a cited passage, a saved record or "New review". Source comparison, the decision author, independent expected values and reopening all stay. | S-078, S-086, S-088, S-117, S-148, S-150, S-151, S-156 | #9 |

<a id="deferrals"></a>

## Features to cut or defer in 1.9.1

| ID | Feature | Recommendation and reason | What must survive | Recommendations |
| --- | --- | --- | --- | --- |
| F-01 | "Assignments" as a product area | **Cut now.** Both hosts send the entry to agent pages. Nothing creates, assigns or completes an assignment. | Saved sessions, old addresses, agent connection management. | S-094 |
| F-02 | Role guides, sample queries and role-gated launchers | **Cut from Search.** "Review exporter patch →", "Reopen earlier worksheet" and a search for "Manuscript DOCX" make an unrelated project look pre-filled. With launchers no longer tied to a role, the role selector changes only a card title. | The reviews themselves, their records and reopening. Role guidance as a Help topic. | S-078, S-088, S-117 |
| F-03 | "Briefs" and "Conflicts" as rail destinations | **Retire the entries.** Pins become a filter in Context; comparison becomes an action on selected evidence. | Current pins and their origin, unpin and restore, saved brief records, the route from a comparison to a saved decision. | S-083, S-085, S-086 |
| F-04 | "Propose Options", "Use in draft", and "Allow sub-agents" in the graphical hosts | **Cut the two canned-prompt buttons. Defer a working sub-agent setting** in the browser and VS Code and hide the dead checkbox until then. | Any prompt the user types; the terminal's `/subagents on`; the admission state in the preview; "Stop" for running sub-agents. | S-099, S-100 |
| F-05 | Duplicate result lists; unshipped legacy hub and pilot pane | **Cut.** Move pin and result order into the one list first. Delete the dead code with the evidence the deletion rule requires. | The full result and its export. | S-073, S-112, S-157 |
| F-06 | Installation pages in the Workbench rail, and a separate route for local scoring | **Move to Management.** Say in Search when scoring changed the order. | Scorer status, both switches, fallback, ordinary and scored order. | S-059, S-065, S-067 |
| F-07 | Standalone `send` in help; duplicate palette rows | **Cut.** | The refusal, local preview, the live console's reviewed send. | S-163, S-180 |
| F-08 | Per-result menus for evidence reads and impact tools | **Defer.** The first draft moved the Evidence desk's reads and the impact tools onto each result or file. That is new design. In 1.9.1 keep the Evidence desk and one "Review changes" view. | Every structured read and the citation check, reachable without a selection. | S-079, S-093 |
| F-09 | New record kinds: assignment tracking, a saved comparison, durable multi-user claims | **Defer until the owner names a workflow and a consumer.** Each adds persisted fields and needs a recorded contract decision. None is needed for the changes above. | Existing records open under their existing identity. | None |

<a id="plan"></a>

## Prioritized plan

Benefit and effort are estimates for sequencing, not measurements. "Rides with" names the 1.9.1 items that change the same files, so the two can land together.

| Step | Change | Benefit / effort | Recommendations | Rides with | Done when |
| --- | --- | --- | --- | --- | --- |
| P-1 | Remove what nobody will miss: the six-button row, the Management breadcrumb, sample queries, the canned-prompt buttons, the dead checkbox, the "Assignments" entry, the Help rail duplicates, duplicate palette rows, `send` in help. | High / small | S-004, S-061, S-076, S-088, S-094, S-099, S-100, S-163, S-180 | #7, #9, #16, #19 | Every destination those controls reached is still reachable. The project, page and draft survive navigation. Opening Help leaves the query untouched. |
| P-2 | One Search: one field, one list, the passage opened in place, one status line and Details. | Very high / medium | S-071–S-075, S-077, S-112, S-113, S-143 | #10, #11, #13, #14 | Header, editor-selection and tree-scoped searches share type and scope. From the one list a result can be opened, added, pinned, continued and exported. A partial search says so with Details closed. |
| P-3 | One "Export…" and one Details on every page. | High / small to medium | S-006, S-042, S-120, S-142 | #2, #16, #20 | Select a subset, copy JSON, save Markdown; the bytes match today's, omitted rows and paging included. A failure and its retry are visible with Details closed. |
| P-4 | Records is a list, Activity is a run list, and reviews open from an explicit action. | High / medium | S-091–S-093, S-096–S-098, S-123, S-126, S-145–S-148, S-151, S-154, S-174, S-175 | #9, #16 | Open a bookmark, continue a partial list, reopen a citation and a receipt, preview a transfer, return to the same list. A new review never opens an unrelated case. |
| P-5 | Seven-entry rail, one Project selector, "Browse files" and Chat open by default (collapsible). | Very high / medium to large | S-064–S-070, S-083, S-085, S-114, S-139 | #5, #6, #16, #21 | With two projects: click, bookmark, Back, the editor selection command and a focused-index link all keep the right scope, and the draft survives or the user is asked. |
| P-6 | Agents answers "can I use this agent here?"; the composer has one recipient summary, Preview and Send. | High / medium | S-049–S-051, S-101, S-103, S-106–S-108, S-116, S-122–S-124 | #7, #8, #20 | An unavailable agent shows its fix. A preview keeps its exact destination, real write boundary, evidence, omissions and admission. |
| P-7 | Management: three index tabs, a "Settings" entry, a health-first Service page. | Medium / small to medium | S-003, S-016, S-022, S-023, S-026, S-028, S-033, S-040, S-043–S-045, S-055, S-059, S-127 | #17, #18 | Manage an index, fix a missing folder and recover the service without passing a control that cannot act. Every destructive action keeps its review. |
| P-8 | Terminal: a view label, a footer that fits the focus, a grouped palette. | Medium / small to medium | S-160–S-162, S-164, S-165, S-168, S-172, S-176 | #19 | A pasted slash command never runs. Typed commands, preview, explicit send, paging, stop and exit each have a visible route in a narrow and an ordinary terminal. |
| P-9 | Only after an owner decision: new record kinds (F-09), per-result read menus (F-08), a sub-agent setting in the graphical hosts (F-04). | Conditional / large | None | #7 | Ownership, scope, reopening, export and compatibility are agreed and the contract decision is recorded before any code. |

<a id="decisions"></a>

## User impact scores

Added by the coordinator on 13 December 2026. Every recommendation is scored with the rubric below, so the owner can weigh user benefit against loss and effort. The scores are judgements, but they are made consistently: similar changes get similar scores. The "1.9.1 plan" column names the [1.9.1 plan](README.md) items each recommendation affects. The next section explains those effects.

Each recommendation is scored on five dimensions. The first three are user benefit, the fourth is user cost, and the fifth is implementation cost. Effort is shown separately and is not part of the impact score.

### R: Reach. How many users meet this, and how often?
- 3: every user, every session. A primary screen or control: Workbench Search, the agent conversation, the Management Overview or sidebar, the title bar.
- 2: most users, regularly or during first run. Agents, Indexes and sources, Evidence desk, the installer finish, the walkthrough.
- 1: some users, occasionally. Settings pages, Jobs and logs, Records, Help, Service and recovery.
- 0: rare or advanced use only. Diagnostics, technical details, recovery plans, terminal-only commands few people use.

### C: Clarity gain. How much easier does the screen become to understand?
- 3: removes a major source of confusion. Duplicate navigation, a control that does nothing or misleads, design-sample content, contradictory lists.
- 2: noticeably fewer competing controls, or clearly better wording or grouping.
- 1: a minor tidy.
- 0: no change to clarity (for example Keep).

### T: Task success. Does the user finish the primary task more often or faster?
- 3: removes a dead end or a blocker on a core task: getting from install to first search, to first agent turn, to using a result.
- 2: makes a common task noticeably faster or more reliable.
- 1: a small improvement.
- 0: none.

### L: Loss risk. What do users lose? (counted against the score)
- 0: nothing of value is lost.
- 1: a small inconvenience for a few users, such as one more click or a disclosure to open.
- 2: a real capability becomes harder to find or reach for some users.
- 3: removes a capability some users rely on, or risks an AIRK rule: provenance, readiness, coverage, continuation or error details must stay reachable, and truncation must be disclosed.

### E: Effort. Implementation cost (shown separately)
- 1: wording or layout only, in one host.
- 2: behavior change in one host, or layout across hosts.
- 3: behavior change across hosts or in shared code.
- 4: needs a service, contract or wire-shape change, which requires a recorded contract decision.

### Impact score

**Impact = R × (C + T) − 2 × L**

The range is −6 to 18. Reach multiplies the user gain because a large gain on a rarely seen screen matters less than a moderate gain on Search. Loss is weighted double because removing something users rely on is costly and hard to undo.

| Band | Score |
| --- | --- |
| High | 10 or more |
| Medium | 5 to 9 |
| Low | 1 to 4 |
| None or negative | 0 or less: reconsider before implementing |

Keep recommendations change nothing, so their impact is 0 by definition. They are listed separately, with the loss that keeping avoids.

### Summary

Of the 126 changes, excluding Keep: **12 High**, **29 Medium**, **74 Low** and **11 None or negative**. All 55 Keep rows score 0 by definition. S-070 moved from the changes to Keep after the owner decided D-03. The changes scoring 0 or less add little for users and should be reconsidered; most move a rarely used control one click further away.

### Scores for each change, highest impact first

| ID | Screen | Change | Type | R | C | T | L | E | Impact | Band | 1.9.1 plan | Why |
| --- | --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | --- | --- | --- |
| S-131 | E7 | Status bar click runs the fix its text names | Merge | 3 | 3 | 3 | 0 | 2 | 18 | High | 4 supports | A status naming a fault no longer opens the Workbench; a first-run dead end goes. |
| S-073 | W2 | Remove header-search card and duplicate result list | Remove | 3 | 3 | 2 | 0 | 3 | 15 | High | 13 supports | Ends a replaced result list with a hidden way back; nothing is lost. |
| S-113 | E1 | One query field in VS Code; header search shows normal list | Merge | 3 | 3 | 2 | 0 | 2 | 15 | High | 13 changes | Ends every header search replacing results behind a closed disclosure. |
| S-002 | M1 | Replace Search and evidence, Review, Project spaces with Open Workbench | Merge | 3 | 3 | 2 | 1 | 2 | 13 | High | 6 replaces | Three sidebar routes to one bare picker become one; review bookmark kept, guided-tool deep link lost. |
| S-067 | W1 | Cut the Workbench rail from 19 entries to 7 | Merge | 3 | 3 | 2 | 1 | 3 | 13 | High | 16 **conflicts**, 9 changes, 21 changes | The rail names five tasks; old addresses map over; some destinations gain a click. |
| S-071 | W2 | One query field in browser Workbench; Ctrl+K focuses it | Merge | 3 | 3 | 1 | 0 | 3 | 12 | High | 13 changes | One place to type instead of two fields that behave differently. |
| S-112 | E1 | Remove VS Code Result order and pin controls list | Remove | 3 | 3 | 1 | 0 | 2 | 12 | High | 13 supports | A hidden duplicate list with thirty buttons goes; pin and order move first. |
| S-116 | E2 | Choose project and agent once per draft in VS Code | Merge | 3 | 2 | 2 | 0 | 3 | 12 | High | 7 changes | No second selection to keep in step before sending. |
| S-139 | S1 | One Project selector replacing three project mentions | Merge | 3 | 3 | 1 | 0 | 3 | 12 | High | 5 supports, 15 supports | The project is named once, in the same place in both hosts. |
| S-029 | M11 | Merge index-set list with project picker under one name | Merge | 2 | 3 | 2 | 0 | 2 | 10 | High | 5 supports, 6 changes | Ends index set versus project confusion; one place to create or choose a project. |
| S-064 | M27 | Merge picker links and project switching into Project selector | Merge | 2 | 3 | 2 | 0 | 3 | 10 | High | 5 supports, 6 changes | One control names and changes the project instead of several pickers. |
| S-083 | W5 | Merge Briefs, Selected context and Context tab into one list | Merge | 3 | 3 | 1 | 1 | 3 | 10 | High | 15 changes, 16 supports | Three overlapping lists under two names become one; pins become a filter. |
| S-094 | W9 | Remove Assignments rail entry; old address links to Activity | Remove | 3 | 3 | 0 | 0 | 2 | 9 | Medium | 16 supports, 9 supports | A misleading rail entry that only reached agent pages goes. |
| S-100 | W11 | Hide disabled Allow sub-agents; show terminal pointer line | Show only when relevant | 3 | 3 | 0 | 0 | 2 | 9 | Medium | 7 supports | No permanently disabled control in the composer. |
| S-101 | W11 | One recipient summary: agent, folder, permission, warning once | Merge | 3 | 2 | 1 | 0 | 3 | 9 | Medium | 7 changes | The destination is read once; the warning and boundary honesty are kept. |
| S-103 | W12 | Context list is the editor with one include switch | Merge | 3 | 2 | 1 | 0 | 3 | 9 | Medium | 7 changes | One route to context items instead of four. |
| S-108 | W14 | Merge Outgoing preview and Inspect packet into one review | Merge | 3 | 2 | 1 | 0 | 2 | 9 | Medium | — | One preview to read before sending. |
| S-114 | E1 | Merge Switch project and Workspaces entry into Project selector | Merge | 3 | 2 | 1 | 0 | 2 | 9 | Medium | 5 changes | One control for the project, named the same in both hosts. |
| S-143 | S2 | One Details disclosure per result; warnings stay outside | Move | 3 | 2 | 1 | 0 | 3 | 9 | Medium | 14 supports, 2 changes | Results come first, nothing is deleted, failures stay visible. |
| S-052 | M22 | Fold Find a project helper into the Project selector | Merge | 2 | 2 | 2 | 0 | 2 | 8 | Medium | 8 changes | Removes an inert helper search; agent actions bind to the chosen project. |
| S-076 | W3 | Remove the six-button navigation row in Search options | Remove | 2 | 3 | 1 | 0 | 1 | 8 | Medium | 16 supports | A hidden second navigation and a disagreeing context list go. |
| S-088 | W7 | Remove sample queries from role guides | Remove | 2 | 3 | 1 | 0 | 3 | 8 | Medium | 9 supports | Unrelated pre-filled searches go; only a demonstration query is lost. |
| S-122 | E4 | Per-agent single applicable action replacing five buttons | Merge | 2 | 2 | 2 | 0 | 3 | 8 | Medium | 20 supports, 8 supports | Connecting one agent becomes one clear action on the way to a first turn. |
| S-068 | W1 | Project selector replaces tree, Switch workspace and Active project | Merge | 3 | 2 | 1 | 1 | 3 | 7 | Medium | 5 changes | Shorter rail and one project control; the tree is one click away. |
| S-072 | W2 | Result title opens passage; pin from the opened passage | Merge | 3 | 2 | 1 | 1 | 3 | 7 | Medium | 10 supports, 13 **conflicts** | Two row actions instead of three; pinning costs one extra click. |
| S-015 | M4 | One View indexing progress next step after adding a folder | Merge | 2 | 2 | 2 | 1 | 1 | 6 | Medium | 5 changes | One clear next step on the first-run path; uncertain-outcome recovery shown only when needed. |
| S-017 | M5 | Show Make readable only when membership blocks searching | Show only when relevant | 2 | 2 | 1 | 0 | 1 | 6 | Medium | 5 supports | Removes a step that looks required; the reviewed operation stays when needed. |
| S-021 | M6 | Merge source policy and source list into one Sources | Merge | 2 | 2 | 1 | 0 | 2 | 6 | Medium | 17 changes | One list instead of two panels with separate reads; failed reads still named. |
| S-023 | M8 | Show only the applicable pause/resume and watch action | Show only when relevant | 2 | 2 | 1 | 0 | 2 | 6 | Medium | 17 supports | Two buttons instead of four, none that cannot apply. |
| S-065 | M27 | Move installation pages out of project rail to Management | Move | 2 | 3 | 1 | 1 | 2 | 6 | Medium | 16 changes, 17 changes, 21 changes | The project rail stops forwarding to installation pages; those stay one link away. |
| S-074 | W2 | Show Current source card only after a source is selected | Show only when relevant | 3 | 2 | 0 | 0 | 1 | 6 | Medium | — | Three disabled buttons leave the first view. |
| S-078 | W3 | Move role guides to Help; reviews open from New review | Move | 2 | 3 | 1 | 1 | 3 | 6 | Medium | 9 **conflicts** | Search loses its role mode and sample launchers; one-click sample prompts are lost. |
| S-081 | W4 | Evidence desk shows one task form at a time | Show only when relevant | 2 | 2 | 1 | 0 | 2 | 6 | Medium | 12 supports | The user fills one form; the source is preselected from a result. |
| S-107 | W13 | One turn timeline instead of two copies | Merge | 3 | 2 | 0 | 0 | 2 | 6 | Medium | — | The same events are no longer listed under two tabs. |
| S-117 | E2 | Remove role search buttons, launchers and fixed-form rail aliases | Remove | 2 | 3 | 1 | 1 | 3 | 6 | Medium | 9 **conflicts** | The rail opens what it names and no search runs itself; launchers leave Search. |
| S-118 | E2 | Show More turn actions when usable; Stop always visible | Show only when relevant | 3 | 1 | 1 | 0 | 2 | 6 | Medium | 7 supports | Fewer idle controls, and Stop is never hidden during a turn. |
| S-119 | E3 | One Back to Workbench keeping focused index and job | Merge | 3 | 1 | 1 | 0 | 2 | 6 | Medium | 6 supports | One way back that keeps context. |
| S-120 | E3 | Replace eight VS Code export buttons with one Export | Merge | 2 | 2 | 1 | 0 | 2 | 6 | Medium | 20 supports | Eight verbs become one control with the same bytes. |
| S-142 | S2 | One Export across Workbench, catalog and Management | Merge | 2 | 2 | 1 | 0 | 3 | 6 | Medium | 16 supports, 20 supports | One export to learn; a subset is never called complete. |
| S-096 | W10 | One Records list with type, retention and Recent filters | Merge | 1 | 3 | 2 | 0 | 2 | 5 | Medium | 16 supports | The Records page opens on records instead of six stacked tasks. |
| S-154 | S6 | Start case review from a witnessed-run list; IDs under Advanced | Move | 1 | 2 | 3 | 0 | 3 | 5 | Medium | 9 supports | Removes the dead end of typing run and decision identifiers. |
| S-003 | M1 | Group three settings pages under one Settings sidebar entry | Move | 3 | 2 | 0 | 1 | 2 | 4 | Low | 21 changes, 17 supports | Three fewer permanent sidebar entries; one more click to rarely used settings pages. |
| S-005 | M1 | Show only the recovery action that fits the session gate | Show only when relevant | 1 | 2 | 2 | 0 | 1 | 4 | Low | 17 supports | The gate is met occasionally; one applicable action speeds recovering access. |
| S-008 | M2 | Move index worker check to Service and recovery | Move | 3 | 2 | 0 | 1 | 1 | 4 | Low | — | A diagnostic leaves the landing page; operators need one more click. |
| S-009 | M3 | Move project cards from Indexes page to project picker | Move | 2 | 2 | 1 | 1 | 2 | 4 | Low | 6 changes, 5 changes | Index list starts the page; opening a project's Workbench from Indexes takes one more step. |
| S-010 | M3 | Index name opens details; drop separate Open details | Merge | 2 | 1 | 1 | 0 | 1 | 4 | Low | — | One control per healthy row; repair buttons stay separate. |
| S-013 | M4 | Put storage folder and extra source folders behind Advanced | Move | 2 | 2 | 1 | 1 | 1 | 4 | Low | — | First-time users see two fields; multi-folder setup needs one more click. |
| S-014 | M4 | Move local model check out of Add a folder | Move | 2 | 2 | 1 | 1 | 2 | 4 | Low | 1 supports | Removes a model question from first setup; the model check is one place further away. |
| S-016 | M5 | One index page with three tabs and one refresh | Merge | 2 | 2 | 1 | 1 | 2 | 4 | Low | 17 changes | Six tabs and two reloads become three tabs and one; some content one level deeper. |
| S-022 | M7 | Fold Access tab into a Projects-using-this-index section | Merge | 2 | 2 | 0 | 0 | 1 | 4 | Low | 5 replaces | Removes a tab whose label promises permission editing; the full list is kept. |
| S-026 | M9 | Replace Progress tab with a header progress line | Merge | 2 | 2 | 1 | 1 | 2 | 4 | Low | 18 changes | One fewer tab; build history is one click away via the job. |
| S-039 | M16 | One Logs destination that carries the selected folder | Merge | 1 | 2 | 2 | 0 | 4 | 4 | Low | 17 changes | The folder survives navigation; needs an admin authorization contract decision. |
| S-058 | M24 | Editable record policy only where the host can save | Show only when relevant | 1 | 3 | 1 | 0 | 2 | 4 | Low | 17 supports | Removes menus that look editable but cannot be operated. |
| S-060 | M25 | Working scoring switch or text state, never disabled checkboxes | Show only when relevant | 1 | 3 | 1 | 0 | 2 | 4 | Low | 17 supports | No control that cannot be used. |
| S-080 | W4 | Fold Evidence desk Find passages into Search | Merge | 2 | 2 | 1 | 1 | 2 | 4 | Low | 12 changes | One passage search; folder-limited desk search moves to tree-scoped Search. |
| S-091 | W8 | One Activity run list replacing two entries and session lookup | Merge | 1 | 3 | 1 | 0 | 3 | 4 | Low | 9 supports, 16 changes | Two names opening one form, or fixed forms in VS Code, become one run list. |
| S-092 | W8 | Change reports becomes saved-reviews filter plus Review changes | Show only when relevant | 1 | 3 | 1 | 0 | 3 | 4 | Low | 9 supports | The entry opens what it names, never an empty decision form. |
| S-099 | W11 | Remove Propose Options and Use in draft buttons | Remove | 3 | 2 | 0 | 1 | 2 | 4 | Low | 7 **conflicts** | The send row holds Preview and Send; the canned sentence must be typed. |
| S-124 | E4 | Move skills, recording and policy to a per-agent settings page | Move | 2 | 2 | 1 | 1 | 2 | 4 | Low | 20 **conflicts**, 8 changes | A short connection page; policy is one page away. |
| S-132 | E7 | Stop auto-opening the Workbench and closing the side bar | Remove | 2 | 2 | 1 | 1 | 2 | 4 | Low | 4 **conflicts** | The side bar behaves normally; opening the Workbench takes one click. |
| S-149 | S4 | One editable review form with an explicit final save | Merge | 1 | 2 | 2 | 0 | 3 | 4 | Low | 9 changes | Inputs are visible; the form no longer looks complete before a source is chosen. |
| S-180 | T10 | Hide the always-refusing workbench send from help | Remove | 1 | 3 | 1 | 0 | 1 | 4 | Low | 19 supports | A command that looks like send and always refuses leaves help. |
| S-004 | M1 | Drop the Management breadcrumb above page headings | Remove | 3 | 1 | 0 | 0 | 1 | 3 | Low | — | Minor tidy on every page; heading and highlighted entry still name the page. |
| S-006 | M2 | One Refresh for Overview; failures keep their own retry | Merge | 3 | 1 | 0 | 0 | 2 | 3 | Low | 17 changes, 2 supports | Two refresh buttons become one on the landing page; failures stay visible on the page. |
| S-043 | M18 | Show only the recovery action fitting service health | Show only when relevant | 1 | 2 | 1 | 0 | 2 | 3 | Low | 17 changes | One applicable action with typed confirmation kept. |
| S-055 | M23 | Rename Workspace switching to Folder defaults under Settings | Move | 1 | 2 | 1 | 0 | 1 | 3 | Low | 17 supports, 5 supports | The name stops promising an immediate switch. |
| S-061 | M26 | Remove Help rail duplicates; keep Workbench and Management links | Remove | 1 | 3 | 0 | 0 | 1 | 3 | Low | 17 replaces | Six duplicate navigation buttons leave Help. |
| S-086 | W6 | Show renamed Compare remedies when two claims have sources | Show only when relevant | 1 | 2 | 1 | 0 | 3 | 3 | Low | 9 supports, 15 supports | Keeps the only route to a saved decision, shown when usable. |
| S-105 | W12 | Show Curate messages and restore only when usable | Show only when relevant | 3 | 1 | 0 | 0 | 2 | 3 | Low | — | A minor tidy of idle composer controls. |
| S-106 | W13 | Show Tool activity tab only once a turn starts | Show only when relevant | 3 | 1 | 0 | 0 | 1 | 3 | Low | — | Two tabs until there is activity; a minor tidy. |
| S-127 | E5 | One row per scoring setting: state text and one action | Merge | 1 | 3 | 0 | 0 | 2 | 3 | Low | 17 supports | No checkbox that cannot be clicked. |
| S-137 | E10 | Offer impact, saved-search and export on the selected item | Move | 1 | 2 | 1 | 0 | 3 | 3 | Low | — | The user need not name a tool first; commands are kept. |
| S-146 | S3 | Merge Find saved decisions into the Records list | Merge | 1 | 2 | 1 | 0 | 3 | 3 | Low | 9 changes | One way to find a saved decision. |
| S-150 | S4 | Remove storyboard titles and instructions from review forms | Remove | 1 | 3 | 0 | 0 | 1 | 3 | Low | 9 supports | No story from another project on review forms. |
| S-160 | T2 | Replace decorative terminal tab strip with a plain view label | Merge | 1 | 3 | 0 | 0 | 1 | 3 | Low | 19 **conflicts** | No strip that looks clickable but responds to no key. |
| S-161 | T2 | Terminal footer shows the keys that fit the focus | Show only when relevant | 1 | 2 | 1 | 0 | 2 | 3 | Low | 19 changes | A shorter footer that is always true. |
| S-020 | M6 | Show source change form only after Edit sources | Show only when relevant | 2 | 2 | 0 | 1 | 1 | 2 | Low | 17 supports | The list comes first; editing sources needs one more click. |
| S-024 | M8 | Move raw setting reads into Details | Move | 2 | 2 | 0 | 1 | 1 | 2 | Low | — | Settings tab shows changes; the raw value browser is one click away. |
| S-040 | M17 | Move index settings read out of Usage | Move | 1 | 2 | 0 | 0 | 1 | 2 | Low | — | Usage holds only usage; settings live with the index. |
| S-045 | M18 | Show Review recovery options only on failed health | Merge | 1 | 2 | 0 | 0 | 1 | 2 | Low | — | One permanent route to Verification instead of two names. |
| S-047 | M20 | Merge Check plan and View planned checks | Merge | 1 | 1 | 1 | 0 | 2 | 2 | Low | 17 changes | One click to understand a verification plan. |
| S-050 | M21 | Merge Check installed agents and Refresh | Merge | 2 | 1 | 0 | 0 | 2 | 2 | Low | 8 changes | One check button instead of two; failed reads stay visible. |
| S-051 | M21 | Show manual setup for selected or unconnectable agent only | Show only when relevant | 2 | 2 | 0 | 1 | 2 | 2 | Low | 8 changes | No tab row for unchosen agents; other clients one step further away. |
| S-053 | M22 | Move versions, paths, skill maintenance behind Advanced | Move | 2 | 2 | 0 | 1 | 1 | 2 | Low | — | Effective access shows first; maintenance details one click away. |
| S-057 | M24 | Move per-project View records links to Workbench Records | Merge | 1 | 2 | 0 | 0 | 1 | 2 | Low | 17 replaces | The settings page loses a second project picker. |
| S-059 | M25 | Move scoring status under Settings; drop per-project links | Move | 1 | 2 | 0 | 0 | 2 | 2 | Low | 6 supports, 17 replaces | One home for the scorer; Search mentions scoring only when it changed the order. |
| S-069 | W1 | Tree node actions into one index menu and selected file | Move | 2 | 2 | 0 | 1 | 3 | 2 | Low | 13 changes, 16 supports | Fewer buttons per expanded node; actions one interaction deeper. |
| S-082 | W4 | Move Impact and agent facts from Evidence desk to Activity | Move | 2 | 2 | 0 | 1 | 2 | 2 | Low | 16 replaces, 12 changes | The desk holds evidence reads only; impact tools are one step away. |
| S-098 | W10 | Remove Reopen a QA Decision once record rows open it | Remove | 1 | 2 | 0 | 0 | 2 | 2 | Low | 9 **conflicts** | No fixed launcher on a general list; conditional, so no route is lost. |
| S-123 | E4 | Move Browse saved run activity from Agents to Activity | Move | 2 | 1 | 0 | 0 | 2 | 2 | Low | — | History is found with history; a minor tidy of Agents. |
| S-126 | E5 | Move run activity and saved searches out of Record settings | Move | 1 | 2 | 0 | 0 | 1 | 2 | Low | — | A settings page holds settings. |
| S-128 | E6 | Apply the Help rail cleanup to the VS Code Help editor | Merge | 1 | 2 | 0 | 0 | 1 | 2 | Low | 17 replaces | One Help layout in both hosts. |
| S-130 | E6 | Offer walkthrough prominently only while setup is incomplete | Show only when relevant | 2 | 1 | 0 | 0 | 1 | 2 | Low | 4 supports | Experienced users are not prompted again. |
| S-138 | E10 | Result panels use the common shell with Back to origin | Merge | 1 | 2 | 0 | 0 | 2 | 2 | Low | — | One navigation instead of a third. |
| S-152 | S5 | Review forms use the standard source inspector | Merge | 1 | 2 | 0 | 0 | 3 | 2 | Low | 15 changes | One inspector to learn. |
| S-167 | T4 | Offer /more, /evidence add and /index-setup on the result | Show only when relevant | 1 | 1 | 1 | 0 | 2 | 2 | Low | — | The next step is shown where the result is. |
| S-168 | T5 | One word for attached material across three hosts | Merge | 1 | 2 | 0 | 0 | 3 | 2 | Low | 7 changes | One name instead of evidence versus context. |
| S-171 | T6 | Show permission answers, stop targets and admission when relevant | Show only when relevant | 1 | 2 | 0 | 0 | 2 | 2 | Low | — | Nothing idle looks actionable. |
| S-172 | T6 | Merge /activity, /turn-activity and /trail into one Activity task | Merge | 1 | 2 | 0 | 0 | 2 | 2 | Low | — | One name for what happened; the commands are kept. |
| S-176 | T8 | Move /worksheet, /review and /case under a Review group | Move | 1 | 2 | 0 | 0 | 1 | 2 | Low | — | Eleven expert rows leave the default list; the verbs are unchanged. |
| S-033 | M13 | Move pause/resume panel from Jobs to index Settings | Move | 1 | 2 | 1 | 1 | 2 | 1 | Low | 17 supports | The job list stops sharing a page with an indexing control; one more step for operators. |
| S-042 | M17 | Fold Usage report export into the common Export | Merge | 1 | 1 | 0 | 0 | 3 | 1 | Low | — | One export pattern; a small tidy on a rarely used page. |
| S-044 | M18 | Collapse the Resources panel below service status | Move | 1 | 1 | 0 | 0 | 1 | 1 | Low | — | Health shows first; a minor tidy. |
| S-056 | M23 | Show Review removal only with a selected default | Show only when relevant | 1 | 1 | 0 | 0 | 1 | 1 | Low | — | One fewer idle button on entry. |
| S-089 | W7 | Keep only the Records copy of saved-search and guide forms | Merge | 1 | 2 | 1 | 1 | 2 | 1 | Low | 13 changes | One place to manage them; saving from Search options goes. |
| S-110 | W15 | Make Help's Report a problem the one feedback entry | Move | 1 | 1 | 0 | 0 | 1 | 1 | Low | 17 supports | One place to report; the palette command remains. |
| S-115 | E1 | Empty VS Code Project actions into their real homes | Merge | 3 | 1 | 0 | 1 | 1 | 1 | Low | 20 changes | One fewer disclosure; reaching impact through Activity costs a click. |
| S-136 | E9 | Move responseMode to Agent connections; retitle group AIRK | Move | 1 | 1 | 0 | 0 | 1 | 1 | Low | 4 supports | Each setting sits under an accurate title. |
| S-151 | S5 | Open patch, worksheet and hold reviews from their evidence | Show only when relevant | 1 | 2 | 1 | 1 | 3 | 1 | Low | 9 **conflicts** | A review starts from its evidence; launchers leave Search. |
| S-159 | T1 | Move raw project identifiers to Details in the terminal picker | Move | 1 | 1 | 0 | 0 | 1 | 1 | Low | — | Rows read as names; identifiers stay reachable. |
| S-163 | T3 | Remove the two duplicate /context list palette rows | Remove | 1 | 1 | 0 | 0 | 1 | 1 | Low | — | A minor tidy; no command is lost. |
| S-164 | T3 | Group terminal palette into four tasks plus All commands | Merge | 1 | 2 | 1 | 1 | 2 | 1 | Low | 19 changes | Beginners see about a dozen tasks; advanced rows sit one level deeper. |
| S-170 | T5 | Move /skill administration and JSON forms under All commands | Move | 1 | 1 | 0 | 0 | 1 | 1 | Low | — | Everyday draft tasks come first; the verbs still work. |
| S-174 | T7 | One Records task for /records and /record | Merge | 1 | 1 | 0 | 0 | 2 | 1 | Low | — | One starting point for saved items. |
| S-179 | T9 | Offer /help-chat after a Help search; /feedback secondary | Show only when relevant | 1 | 1 | 0 | 0 | 1 | 1 | Low | — | The offline guide gets the first line; both routes stay. |
| S-028 | M10 | Move index retirement under Advanced in Settings | Move | 2 | 1 | 0 | 1 | 1 | 0 | None | — | One fewer tab, but a rare destructive action gains a step. |
| S-030 | M11 | Move project rename and deletion to project settings | Move | 2 | 1 | 0 | 1 | 1 | 0 | None | — | Minor tidy; rare changes one click further away. |
| S-085 | W6 | Replace Conflicts rail page with Compare sources in Context | Show only when relevant | 1 | 2 | 0 | 1 | 2 | 0 | None | — | No empty comparison page; comparison is found from evidence, not the rail. |
| S-093 | W8 | Move impact task menu to Review changes under Activity | Move | 1 | 2 | 0 | 1 | 2 | 0 | None | — | Activity opens on runs; impact tools are one more click away. |
| S-097 | W10 | Move run lookup, decision form, transfer off Records landing | Move | 1 | 2 | 0 | 1 | 2 | 0 | None | — | Three forms leave the landing view; each is one click away. |
| S-134 | E8 | List recovery commands only when their condition holds | Show only when relevant | 2 | 1 | 0 | 1 | 1 | 0 | None | 4 **conflicts** | Fewer irrelevant matches, but users cannot see that a gated command exists. |
| S-145 | S3 | Move the decision form to a New decision action | Move | 1 | 2 | 0 | 1 | 2 | 0 | None | — | Records opens on records; creating a decision is one click away. |
| S-148 | S4 | Open review forms from New review, a comparison or a record | Show only when relevant | 1 | 2 | 0 | 1 | 3 | 0 | None | 9 **conflicts** | Searchers stop meeting review forms; reviews are no longer advertised on Search. |
| S-157 | S7 | Delete the unshipped legacy hub and pilot pane code | Remove | 0 | 0 | 0 | 0 | 2 | 0 | None | 17 supports, 21 supports | No user-visible change; dead code stops shaping tests and searches. |
| S-165 | T3 | List gated palette rows only when the prerequisite exists | Show only when relevant | 1 | 2 | 0 | 1 | 2 | 0 | None | 1 **conflicts** | The palette reflects what can be done, but gated actions become undiscoverable. |
| S-175 | T7 | Offer /transfer from a selected type or record | Show only when relevant | 1 | 1 | 0 | 1 | 2 | -1 | None | — | Transfer starts from a record; bulk transfer gains a step. |

### Keep recommendations

These keep a control the draft or the audit would have changed. The "Why" column says what keeping it avoids losing.

| ID | Screen | Kept | R | L avoided | 1.9.1 plan | Why |
| --- | --- | --- | ---: | ---: | --- | --- |
| S-001 | M1 | Keep the six operator destinations in the Management sidebar | 3 | 0 | 21 supports, 6 supports | Keeping avoids losing stable entry points to the six operator pages every user relies on. |
| S-007 | M2 | Keep next action and real build progress on Overview | 3 | 0 | 1 supports, 18 supports | Keeping avoids losing the wait-or-act signal a new user needs. |
| S-011 | M3 | Keep folder, readiness, file count, filter and Load more | 2 | 0 | — | Keeping avoids losing the facts needed to pick an index and the partial-list marker. |
| S-012 | M4 | Keep folder, name, watch choice and Review setup | 2 | 0 | 17 supports | Keeping avoids losing the reviewed separation of choosing a folder from starting work. |
| S-018 | M5 | Keep Open Workbench, status and Review rebuild on index | 2 | 0 | 6 supports | Keeping avoids losing the route from an index to using it. |
| S-019 | M6 | Keep source list, paths, exclusions and before-after review | 2 | 0 | — | Keeping avoids losing exact coverage and the review before a coverage change. |
| S-025 | M8 | Keep separate reviews for rename, semantic indexing, update | 2 | 0 | — | Keeping avoids conflating a setting change with a queued job. |
| S-027 | M9 | Keep counts, stage, freshness, error and retry | 2 | 0 | 18 supports | Keeping avoids dishonest one-line progress. |
| S-031 | M11 | Keep membership add, remove and source checks | 2 | 0 | — | Keeping avoids losing control over what a project can read. |
| S-032 | M12 | Keep the whole folder picker including Parent | 2 | 0 | — | Keeping avoids removing a control every file dialog has. |
| S-034 | M13 | Keep recent jobs, status, job logs and recovery | 1 | 0 | — | Keeping avoids losing job progress and failure detail. |
| S-035 | M13 | Keep the five Jobs and logs tabs | 1 | 0 | — | Keeping avoids new names and an extra click on troubleshooting pages. |
| S-036 | M14 | Keep Events tab, filter, Load more and View job | 1 | 0 | — | Keeping avoids losing event ranges, rotation and omission notices. |
| S-037 | M15 | Keep Requests tab with unfinished count in its label | 1 | 0 | — | Keeping avoids losing the check before repeating an uncertain change. |
| S-038 | M16 | Keep log filters, counts, timestamps and failure text | 1 | 0 | 17 supports | Keeping avoids hiding truncation and raw log results. |
| S-041 | M17 | Keep measurements, estimates and recording policy separate | 1 | 0 | — | Keeping avoids reading an estimate as a measurement. |
| S-046 | M19 | Keep two cleanup plans, buttons named for their target | 1 | 0 | 17 supports | Keeping avoids a mode switch on a destructive action. |
| S-048 | M20 | Keep plan review, target, impact and outcome | 1 | 0 | 17 supports | Keeping avoids presenting planned checks as executed. |
| S-049 | M21 | Keep per-agent installed, connected, signed-in row | 2 | 0 | 8 supports | Keeping avoids losing the answer to whether an agent can be used here. |
| S-054 | M22 | Keep Full access acknowledgement beside effective permission | 2 | 0 | 17 supports | Keeping avoids hiding the explicit risk decision. |
| S-062 | M26 | Keep starting tasks, topics, common problems and all guides | 1 | 0 | — | Keeping avoids merging learn and problem entries into one list. |
| S-063 | M26 | Keep edition, version, Read next section, Report a problem | 1 | 0 | — | Keeping avoids losing offline use and truncation honesty. |
| S-066 | M27 | Keep coverage, missing roots and partial membership on project | 2 | 0 | 17 supports | Keeping avoids hiding what a search can reach. |
| S-070 | W1 | Conversation column open by default, collapsible (D-03) | 3 | 3 | — | Hiding Chat would hide half of AIRK's value from new users; collapsing stays possible. |
| S-075 | W2 | Keep one status line, the rest in Details | 3 | 0 | 14 supports, 2 supports | Keeping avoids hiding partial, stale or failed results. |
| S-077 | W3 | Keep search type and scope, shown beside the query | 3 | 0 | 13 supports, 16 supports | Keeping avoids hiding what will be searched. |
| S-079 | W4 | Keep Evidence desk structured reads and citation check | 2 | 0 | 12 supports | Keeping avoids losing reads that need no selected result. |
| S-084 | W5 | Keep saved Briefs record class, labelled apart from pins | 1 | 0 | — | Keeping avoids losing saved brief records. |
| S-087 | W6 | Keep claim statement, source and role side by side | 1 | 0 | 15 supports | Keeping avoids losing the readable comparison. |
| S-090 | W7 | Keep plan budgets, step results, omissions and continuation | 1 | 0 | — | Keeping avoids unreviewable guide runs. |
| S-095 | W9 | Keep saved activity sessions, reached from Activity | 1 | 0 | 16 supports | Keeping avoids losing saved sessions. |
| S-102 | W11 | Keep Preview outgoing turn then Send, with reasons | 3 | 0 | 7 supports | Keeping avoids losing the reviewed send safeguard. |
| S-104 | W12 | Keep trim, edit, pin, remove, restore, provenance and budget | 3 | 0 | 15 supports | Keeping avoids losing exact control of what is sent. |
| S-109 | W14 | Keep destination, billing, folder, permission and omissions at Send | 3 | 0 | — | Keeping avoids an uninformed send decision. |
| S-111 | W15 | Keep opt-in diagnostics, preview, redaction, confirmation and recovery | 1 | 0 | — | Keeping avoids accidental public posts. |
| S-121 | E3 | Keep focused index view; adopt Overview landing | 3 | 0 | 20 supports | Keeping avoids tree clicks landing on the wrong index. |
| S-125 | E5 | Keep This window and Saved folder defaults, effects named | 1 | 0 | — | Keeping avoids confusing immediate and future scope changes. |
| S-129 | E6 | Keep walkthrough steps, completed on real state | 2 | 0 | 4 supports | Keeping avoids losing the guided first run. |
| S-133 | E8 | Keep all palette commands; fix titles, drop hidden duplicate | 2 | 0 | 4 supports | Keeping avoids losing direct keyboard access to every page. |
| S-135 | E9 | Keep the four VS Code settings and their scopes | 1 | 0 | — | Keeping avoids removing real execution and registration control. |
| S-140 | S1 | Keep headings, keyboard, alerts, contrast and accessible names | 3 | 0 | — | Keeping avoids losing state explanation and accessibility. |
| S-141 | S1 | Keep the Dark switch in the title bar | 3 | 0 | — | Keeping honours the owner's one-switch decision of 10 December. |
| S-144 | S2 | Keep row selection and the complete-versus-subset label | 2 | 0 | — | Keeping avoids losing portable evidence and honest subsets. |
| S-147 | S3 | Keep the save button named for the disposition | 1 | 0 | — | Keeping avoids hiding what will be recorded. |
| S-153 | S5 | Keep separate review note, output inspection and hold buttons | 1 | 0 | — | Keeping avoids mistaking a worksheet check for a witnessed run. |
| S-155 | S6 | Keep independent expected hashes, checks, author and accept | 1 | 0 | — | Keeping avoids acceptance without an independent check. |
| S-156 | S6 | Keep manuscript_docx value; label it Word document (DOCX) | 1 | 0 | 9 supports | Keeping avoids breaking saved case decisions and the witness contract. |
| S-158 | T1 | Keep terminal project selection, paging and coverage | 1 | 0 | 19 supports | Keeping avoids losing what the session can read. |
| S-162 | T2 | Keep preview, explicit send and paste protection | 1 | 0 | 19 supports | Keeping avoids a pasted line sending. |
| S-166 | T4 | Keep result list, selected source, full output and export | 1 | 0 | — | Keeping avoids losing locations, coverage and continuation. |
| S-169 | T5 | Keep the full send preview in the terminal | 1 | 0 | — | Keeping avoids an uninformed send. |
| S-173 | T6 | Keep Full access acknowledgement and exact Stop target | 1 | 0 | — | Keeping avoids implicit risky steps. |
| S-177 | T8 | Keep explicit save, independent expectations and qualification failures | 1 | 0 | — | Keeping avoids decisions that record unchecked claims. |
| S-178 | T9 | Keep /help paging and reviews before sends | 1 | 0 | — | Keeping avoids unreviewed sends and keeps offline Help first. |
| S-181 | T10 | Keep clients, preview, agent operations and browser hand-off | 1 | 0 | 19 supports | Keeping avoids losing working command-line routes. |

## Effect on the 1.9.1 plan

Added by the coordinator on 13 December 2026. For each [1.9.1 plan](README.md) item, this lists the simplification recommendations that interact with it:

- **replaces:** the recommendation removes what the item planned to fix, so that part of the fix is no longer needed.
- **changes:** the fix still applies, but in a different or smaller form.
- **conflicts:** the two point in opposite directions, and the owner must choose.
- **supports:** they reinforce each other.

Items with no entries are independent of the simplification and proceed as planned.

| # | 1.9.1 item | Replaces | Changes | Conflicts | Supports |
| ---: | --- | --- | --- | --- | --- |
| 1 | [setup-readiness-and-first-run.md](setup-readiness-and-first-run.md) | — | — | S-165 | S-007, S-014 |
| 2 | [action-feedback-and-errors-fix.md](action-feedback-and-errors-fix.md) | — | S-143 | — | S-006, S-075 |
| 3 | [installer-first-run-fix.md](installer-first-run-fix.md) | — | — | — | — |
| 4 | [vscode-entry-points-fix.md](vscode-entry-points-fix.md) | — | — | S-132, S-134 | S-129, S-130, S-131, S-133, S-136 |
| 5 | [project-spaces-and-terminology-fix.md](project-spaces-and-terminology-fix.md) | S-022 | S-009, S-015, S-068, S-114 | — | S-017, S-029, S-055, S-064, S-139 |
| 6 | [management-workbench-navigation-fix.md](management-workbench-navigation-fix.md) | S-002 | S-009, S-029, S-064 | — | S-001, S-018, S-059, S-119 |
| 7 | [agent-chat-readiness-fix.md](agent-chat-readiness-fix.md) | — | S-101, S-103, S-116, S-168 | S-099 | S-100, S-102, S-118 |
| 8 | [agent-discovery-fix.md](agent-discovery-fix.md) | — | S-050, S-051, S-052, S-124 | — | S-049, S-122 |
| 9 | [design-sample-content-fix.md](design-sample-content-fix.md) | — | S-067, S-146, S-149 | S-078, S-098, S-117, S-148, S-151 | S-086, S-088, S-091, S-092, S-094, S-150, S-154, S-156 |
| 10 | [inspect-passage-fix.md](inspect-passage-fix.md) | — | — | — | S-072 |
| 11 | [add-to-context-fix.md](add-to-context-fix.md) | — | — | — | — |
| 12 | [evidence-desk-actions-fix.md](evidence-desk-actions-fix.md) | — | S-080, S-082 | — | S-079, S-081 |
| 13 | [search-consistency-fix.md](search-consistency-fix.md) | — | S-069, S-071, S-089, S-113 | S-072 | S-073, S-077, S-112 |
| 14 | [search-notices-collapse-fix.md](search-notices-collapse-fix.md) | — | — | — | S-075, S-143 |
| 15 | [context-briefs-conflicts-fix.md](context-briefs-conflicts-fix.md) | — | S-083, S-152 | — | S-086, S-087, S-104, S-139 |
| 16 | [browser-workbench-navigation-fix.md](browser-workbench-navigation-fix.md) | S-082 | S-065, S-091 | S-067 | S-069, S-076, S-077, S-083, S-094, S-095, S-096, S-142 |
| 17 | [browser-management-pages-fix.md](browser-management-pages-fix.md) | S-057, S-059, S-061, S-128 | S-006, S-016, S-021, S-039, S-043, S-047, S-065 | — | S-003, S-005, S-012, S-020, S-023, S-033, S-038, S-046, S-048, S-054, S-055, S-058, S-060, S-066, S-110, S-127, S-157 |
| 18 | [index-build-display-fix.md](index-build-display-fix.md) | — | S-026 | — | S-007, S-027 |
| 19 | [terminal-workbench-fix.md](terminal-workbench-fix.md) | — | S-161, S-164 | S-160 | S-158, S-162, S-180, S-181 |
| 20 | [vscode-management-fix.md](vscode-management-fix.md) | — | S-115 | S-124 | S-120, S-121, S-122, S-142 |
| 21 | [shared-catalogs-and-wording-fix.md](shared-catalogs-and-wording-fix.md) | — | S-003, S-065, S-067 | — | S-001, S-157 |

### Conflicts the owner decided

| ID | 1.9.1 item | Conflict |
| --- | --- | --- |
| S-067 | 16 | #16 keeps the entries and gives each an address; decide the rail first. **Decided: simplification (choice 2).** |
| S-072 | 13 | #13 adds Pin to brief to every result row. **Decided: simplification (choice 3).** |
| S-078 | 9 | #9 keeps neutral role guides and launchers on Search with disabled reasons; D-04. **Decided: simplification (choice 1).** |
| S-098 | 9 | #9 keeps a renamed launcher; D-04. This depends on #9's Find saved decisions. **Decided: simplification (choice 1).** |
| S-099 | 7 | #7 step 8 repairs Propose Options and asks about Use in draft; D-09. **Decided: simplification (choice 4).** |
| S-117 | 9 | #9 keeps renamed launchers visible with disabled reasons; D-04. **Decided: simplification (choice 1).** |
| S-124 | 20 | #20 keeps the sections on Agents with a pointer line. **Decided: simplification (choice 5).** |
| S-132 | 4 | #4 decision 1 recommends keeping auto-open once set up; D-11. **Decided: simplification (choice 6).** |
| S-134 | 4 | #4 lists gated commands greyed out instead of hiding them. **Decided: keep the 1.9.1 plan (choice 7).** |
| S-148 | 9 | #9 keeps launchers on Search; D-04. **Decided: simplification (choice 1).** |
| S-151 | 9 | #9 keeps launchers on Search; D-04. **Decided: simplification (choice 1).** |
| S-160 | 19 | #19 recommends making the strip navigable; D-08. **Decided: simplification (choice 9).** |
| S-165 | 1 | #1 keeps gated controls visible and disabled with a reason, never hidden. **Decided: keep the 1.9.1 plan (choice 8).** |

### Owner choices on the conflicts (13 December 2026)

The owner decided all 13 conflicts, as nine choices, on 13 December 2026. Seven follow the simplification and two keep the 1.9.1 plan's rule that a control waiting on setup stays visible with a reason. Earlier, D-03 kept the agent conversation open by default (S-070).

| # | Decision | Recommendations | 1.9.1 item | Chosen | Result |
| ---: | --- | --- | ---: | --- | --- |
| 1 | D-04 | S-078, S-098, S-117, S-148, S-151 | 9 | Simplification | Role guides and review launchers leave Search. Role guides become Help articles; reviews start from "New review", a comparison or a saved record. #9 drops its neutral-launcher work. |
| 2 | — | S-067 | 16 | Simplification | The Workbench rail has 7 entries: Search, Evidence, Context, Activity, Records, one Management link and Help. #16 gives addresses and kept state to those 7 only. |
| 3 | — | S-072 | 13 | Simplification | "Pin to brief" lives in the opened passage; a result title opens the passage and each row keeps only "+ Add to context". #13 does not add Pin to every row. |
| 4 | D-09 | S-099 | 7 | Simplification | "Propose Options" and "Use in draft" are removed. The send row holds Preview and Send. #7 drops their repair. |
| 5 | — | S-124 | 20 | Simplification | VS Code Management Agents shows connections and their actions; each agent's skills, recording and policy move to a per-agent settings page opened from its row. |
| 6 | D-11 | S-132 | 4 | Simplification | The AIRK side bar always shows a small panel (setup state, Open Workbench, Open Management, recent projects) and never auto-opens the Workbench or closes itself. |
| 7 | — | S-134 | 4 | 1.9.1 plan | VS Code recovery commands stay listed in the Command Palette; running one that does not apply explains why. S-134 is rejected. |
| 8 | — | S-165 | 1 | 1.9.1 plan | Terminal Actions entries that cannot act yet stay listed with a reason (item #1's rule). S-165 is rejected; S-164's grouping still applies. |
| 9 | D-08 | S-160 | 19 | Simplification | The terminal header strip becomes a plain "[project] / [view]" label; F1 and typed commands switch views. #19 does not make it navigable. |

### Where the simplification removes planned work

| ID | 1.9.1 item | Effect |
| --- | --- | --- |
| S-002 | 6 | Answers #6 decision 1 with the single entry; step 4's repair of both Investigate entries becomes unnecessary. |
| S-022 | 5 | #5 renames the Access tab to Projects; removing the tab makes the rename unnecessary. |
| S-057 | 17 | #17 retitles this second picker; removing it makes the retitle unnecessary. |
| S-059 | 17 | #17 retitles the scoring second picker; removing it makes that unnecessary. |
| S-061 | 17 | #17 section 6's Getting started highlight fix becomes unnecessary. |
| S-082 | 16 | #16 step 10 keeps both panes mounted; unnecessary once the toggle is gone. |
| S-128 | 17 | The shared Help's Getting started highlight fix becomes unnecessary, as for S-061. |

### Where the simplification changes planned work

| ID | 1.9.1 item | Effect |
| --- | --- | --- |
| S-003 | 21 | Catalog needs a Settings group in the browser sidebar, matching the VS Code rail. |
| S-006 | 17 | #17 resets accumulated index pages only on Check indexes again; that reset moves to the single Refresh. |
| S-009 | 6 | Cards land on #6's dedicated picker page. |
| S-009 | 5 | #5 lifts the project list into Indexes and sources for refresh; the refresh wiring moves to the picker. |
| S-015 | 5 | #5 step 3 adds Open in Workbench and Follow progress here; combine them with the single next step. |
| S-016 | 17 | #17's selected-index URL state applies to the single index page. |
| S-021 | 17 | #17 loads the policy when Remove an exclusion is chosen; the merged list always loads it. |
| S-026 | 18 | Apply #18's vector-build wording to the surviving header line, not a Progress tab. |
| S-029 | 6 | #6's dedicated picker page becomes the project list that also creates sets. |
| S-039 | 17 | Depends on #17 decision 5; without it, use #17's Open logs in project link. |
| S-043 | 17 | #17 renames Review restart to Stop the service; show it only when health calls for it. |
| S-047 | 17 | Build #17's Run verification into the single plan view. |
| S-050 | 8 | #8 relabels the check or adds a status read; either becomes the single check. |
| S-051 | 8 | #8 surfaces snippets directly under each Manual setup tab; show them for the selected agent. |
| S-052 | 8 | #8 step 12 replaces the inert menu with a project list; the selector does that job. |
| S-064 | 6 | #6's picker page becomes the Project selector. |
| S-065 | 16 | #16's single list marks these as leaving the Workbench rather than rail entries. |
| S-065 | 17 | #17 section 10's real content is needed only for project pages that stay. |
| S-065 | 21 | The catalog drops these from the project rail. |
| S-067 | 9 | #9's Run activity and Change reports mapping folds into one Activity entry. |
| S-067 | 21 | The catalog holds seven Workbench destinations. |
| S-068 | 5 | #5's Switch project label becomes the selector. |
| S-069 | 13 | #13 step 6's honest file actions move to the selected file. |
| S-071 | 13 | #13 keeps two fields with one rule; its header-search rule becomes unnecessary, steps 11-12 apply to one field. |
| S-080 | 12 | #12's Passage to check is filled from Search results only; fewer desk passage rows to wire. |
| S-082 | 12 | #12 step 10's Impact button naming applies in Activity instead. |
| S-083 | 15 | #15's brief reopen fix lands in the one Context list. |
| S-089 | 13 | #13 step 7's name field and renames apply to the single Records copy. |
| S-091 | 16 | #16's per-destination addresses collapse into one Activity address. |
| S-101 | 7 | #7's Working folder menu and Evidence row rename go in the single summary. |
| S-103 | 7 | #7's Attach selected evidence label applies to the one include switch. |
| S-113 | 13 | #13 keeps two fields with one rule; one field makes its header rule unnecessary. |
| S-114 | 5 | #5's Switch project and This window's folders labels become one selector. |
| S-115 | 20 | #20 renames Open Management Impact; the button moves to Activity instead. |
| S-116 | 7 | #7's new VS Code Working folder menu is chosen once, in the summary. |
| S-124 | 8 | #8 and #12 direction text naming Agents then Agent policy settings must name the new page. |
| S-143 | 2 | #2 keeps the Technical details label; agree one label. |
| S-146 | 9 | #9 step 5 adds Find saved decisions to case review; it becomes the Records list. |
| S-149 | 9 | #9 step 6 opens forms when empty; this makes them always editable. |
| S-152 | 15 | #15 step 1's context-button helper applies to the standard inspector. |
| S-161 | 19 | #19 proposes one fixed footer; either is acceptable if short; D-08. |
| S-164 | 19 | #19 lists every draft option; put them under All commands. |
| S-168 | 7 | #7 renames the graphical control to evidence; D-12 picks the word. |

## Owner decisions

Each row gives this proposal's recommendation. Where a 1.9.1 item asks the same question, one answer should settle both.

| ID | Question | Recommendation and trade-off | Also asked in | Affects |
| --- | --- | --- | --- | --- |
| D-01 | What does a new installation open on, and what does a returning user open on? | Management Overview with the first fix for an installation without a searchable project; Search for a returning user. Explicit links still win. | #17 (whether `airk open` lands on Overview), #20 | S-007, S-121 |
| D-02 | Which word names the thing the selector chooses? | "Project". Keep "working folder" for where the agent writes and "window scope" for what VS Code reads. | #5 decision 1 | S-029, S-055, S-139 |
| D-03 | Is Chat open by default? | **Decided by the owner, 13 December 2026: yes.** Chat stays open beside Search and is collapsible; the collapse is remembered per user. When collapsed, a visible Chat control shows a pending draft or permission request. | None | S-070 |
| D-04 | Where are reviews found, and do role guides stay in the Workbench? | **Decided by the owner, 13 December 2026: simplification.** Role guides move to Help; reviews start from New review, a comparison or a saved record. "New review" in Records plus an action wherever a review's inputs exist; role guidance in Help. Cost: reviews are not advertised on Search. | #9 decision 4 recommends launchers always shown on Search with disabled reasons, and keeps neutral role guides | S-078, S-117, S-148, S-151 |
| D-05 | What does "Change reports" open? | Saved change reviews, with a "Review changes" action. "Run activity" lists recorded runs. | #9 decisions 2 and 3 | S-091, S-092, S-094 |
| D-06 | Is a brief a saved record, a set of draft pins, or both? | Pins in Context; "Saved brief" for the record. Whether 1.9.0 can save one from a graphical host is unconfirmed. | None | S-083, S-084 |
| D-07 | Which settings may the browser change in 1.9.1, and do graphical hosts get a sub-agent setting? | Follow 1.9.1: until a host can change a setting, show its value as text and name the host that can. Defer the graphical sub-agent setting. | #17 decision 1, #7 decision 1 | S-058, S-060, S-100 |
| D-08 | Does the terminal's header strip become navigation? | **Decided by the owner, 13 December 2026: plain "[project] / [view]" label.** No: a plain view label and a footer that fits the focus. Less to build and to learn; views are still reached with F1 and commands. | #19 decision 2 recommends a navigable strip and a fixed footer | S-160, S-161 |
| D-09 | Remove or repair "Propose Options" and "Use in draft"? | **Decided by the owner, 13 December 2026: remove both buttons.** Remove both. They insert one sentence the user can type. | #7 decision 3 and its repair of "Propose Options" | S-099 |
| D-10 | Does the Evidence desk stay a rail entry? | Yes in 1.9.1, which gives five working entries. The alternative is four entries and per-result read menus (F-08), which is new design. | #12 repairs the desk | S-067, S-079 |
| D-11 | Does showing the AIRK side bar still open the Workbench by itself? | **Decided by the owner, 13 December 2026: always show the side-bar panel; no auto-open.** No, once the view lists setup steps and "Open Workbench". Cost: one click each time. | #4 decision 1 recommends keeping the auto-open and leaving the side bar open | S-132 |
| D-12 | Which words name attached material, the details disclosure and the export action? | One each, in every host: for example "Context", "Details", "Export…". Today the three hosts and the 1.9.1 items use several. | #2, #7, #14, #20, #21 | S-120, S-142, S-143, S-168 |

<a id="review-notes"></a>

## Review notes

A Codex Astra agent wrote the first draft from a static review of 69 layouts. Claude Fable 5.2 then checked it against the same source and against the 1.9.1 plan. This section records what changed, so a reader of the first draft can find the differences.

### Factual corrections

1. **`manuscript_docx` is a contract value, not sample text.** The first draft removed "Manuscript DOCX" from case review. It is the only format in the case witness contract and is written into saved case decisions. Only the label changes (S-156).
2. **The legacy hub and pilot pane are not shipped.** The first draft counted them as a layout and called their reachability unconfirmed. The browser entry point always renders the browser view, and nothing imports the pilot pane (S-157).
3. **The browser's second result list is narrower than described.** It appears only after a header search whose result is partial or with the Developer role selected, and it is the same Search card, not a different renderer. In VS Code every completed header search replaces the list (S-073, S-113).
4. **Graphical Search has no continuation to preserve.** The first draft asked to move the second list's "continuation" into the first. Neither host can load more results; 1.9.1 #13 adds that.
5. **"Allow sub-agents" is disabled in VS Code as well as the browser** (S-100).
6. **Permission requests already appear above every conversation tab.** Nothing needs to move (S-106).
7. **Record transfer and the saved-search forms are already on the Records page,** and the browser's feedback entry is already under Help. Removing the six-button row loses only a context list that disagrees with the real one (S-076, S-089, S-110).
8. **The extension contributes no key bindings,** so there are none to preserve ([E8](#e8)).
9. **The title-bar "Dark" switch already writes `airk.appearance`,** so there is nothing to merge (S-136).
10. **Import cannot be an action on a selected record.** It stays a page-level action (S-097).
11. **Line references.** "Result order and pin controls" is at `editorShell.tsx:424` (the draft cited 512), "Compare remedies →" at `BrowserWorkbench.tsx:384` (365), "Reopen a QA Decision →" at 387 (386) and the disabled checkbox at `BrowserComposer.tsx:574` (573).

Beyond these, some 260 quoted labels were checked and found in the source. Control counts on layouts marked "counts unconfirmed" are the first draft's and were not re-counted.

### Recommendations changed

The most consequential are S-141, S-156 and S-086, where the first draft conflicted with an owner decision, a saved-record format or the only route to a saved decision, and S-067 with S-079, which change the proposed rail.

| ID | First draft | Now | Why |
| --- | --- | --- | --- |
| S-006 | Errors and retries "in Details" | Errors and retries stay on the page | A failure must not be visible only inside Details. |
| S-022 | Merge plus a general Keep | One Merge | The Keep named no control. |
| S-032 | Merge "↑ Parent" into the breadcrumb | Keep | Saves one button; removes a control every file dialog has. |
| S-035–S-037, S-040 | "Events" and "Logs" under a new "Diagnostics", "Requests" shown only on demand, "Usage" under "Reports" | Keep the five tabs; move only "Read settings" | New names and an extra click on the pages used when something is wrong; a user must be able to check for an unfinished request. |
| S-044 | Move resources and "Start AIRK when I sign in" behind "Advanced" | Move resources only | The sign-in section is already collapsed. |
| S-046 | Merge the two purge starters into one chooser | Keep two, renamed | A destructive action should name its target on the button. |
| S-055 | Two different homes ("Settings" in M1, "Project settings" in M23) | Management "Settings" as "Folder defaults" | A folder default is keyed by folder, not project; matches 1.9.1 #17. |
| S-062 | Merge starting tasks, topics and problems into one list | Keep | Different purposes; the duplication was the rail. |
| S-067, S-079 | Four working rail entries; Evidence desk reads moved to a per-result menu | Five working entries; the Evidence desk stays | The draft left the reads and the citation checker without a home, and 1.9.1 #12 repairs the desk. |
| S-075 | Part of another row | Its own Keep | The status line and what stays outside Details needed one clear statement. |
| S-082 | Not covered | Move "Impact and agent facts" out of the Evidence desk | The draft named the switch as clutter and made no recommendation. |
| S-086 | Remove "Compare remedies →" | Show only when relevant, renamed | It is the only route from a comparison to a saved decision; 1.9.1 #15 feeds claims into it. |
| S-093 | Impact tools moved onto files and symbols | One "Review changes" view | Same reason: no entry without a selection. |
| S-097 | Import moved to the selected record | Import stays page-level | Correction 10. |
| S-098 | Remove "Reopen a QA Decision →" | Remove once a case decision opens from its record row | Until then it is the only browser route. |
| S-099 | Remove "Propose Options" | Also remove VS Code's "Use in draft" | Same canned-prompt pattern; 1.9.1 #7 already asks about it. |
| S-115 | Kept the VS Code "Project actions" disclosure | Merge its four buttons into their real homes | Two duplicate other entries; the other two move with related recommendations. |
| S-124 | Recording hooks to Record settings | Recording hooks with the agent's settings | Hooks change one agent's configuration. |
| S-133 | Move per-page commands behind a second picker | Keep | A palette entry costs nothing until typed. |
| S-136 | Three setting groups; merge the appearance preference | Two groups, as 1.9.1 #4 | Four settings; correction 9. |
| S-141 | Move "Dark" into settings | Keep | The owner decided on 10 December 2026 that one Light/Dark switch appears on every surface. |
| S-156 | Remove "Manuscript DOCX" | Keep the value, change the label | Correction 1. |
| S-157 | Remove, Merge and Move for a legacy hub | One Remove: delete dead code | Correction 2. |
| S-159 | Move identifiers and typed numbers to Details | Move identifiers only | Row numbers are how a row is picked. |
| S-168 | Rename to "Attachments" | Use the graphical hosts' word | A third word works against one vocabulary. |
| S-174 | Recorded activity under Records and under Activity | Under Activity only | The two rows contradicted each other. |

Two ratings changed: Help home from very high to high ([M26](#m26)) and the Command Palette from high to moderate ([E8](#e8)). The legacy hub is not rated ([S7](#s7)).

### Where this proposal and the 1.9.1 plan differ

Each difference is stated in the recommendation. This index is for finding them; it is not an impact analysis.

| Recommendation | 1.9.1 item | Difference |
| --- | --- | --- |
| S-078, S-117, S-148, S-151 | #9 | #9 keeps neutral role guides and shows renamed launchers on Search with disabled reasons. |
| S-099 | #7 | #7 repairs "Propose Options". |
| S-071, S-113 | #13 | #13 keeps two query fields with one behaviour. |
| S-072 | #13 | #13 adds "Pin to brief" to every result row. |
| S-067 | #16 | #16 gives addresses to destinations this removes from the rail. |
| S-080, S-082 | #12, #16 | Parts of #12 and #16 become unnecessary. |
| S-061 | #17 | A #17 fix to the Help rail becomes unnecessary. |
| S-039 | #17 | Depends on #17's authorization decision. |
| S-124 | #20 | #20 keeps policy sections on the Agents page. |
| S-132 | #4 | #4 recommends keeping the auto-open. |
| S-134 | #4 | #4 lists gated commands greyed out instead of hiding them. |
| S-160, S-161 | #19 | #19 recommends a navigable strip and a fixed footer. |
| S-164 | #19 | #19 adds every draft option to the palette. |
