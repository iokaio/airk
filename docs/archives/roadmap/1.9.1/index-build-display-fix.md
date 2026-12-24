# Show vector-build progress on the indexing progress page

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: defect recorded on 13 December 2026 for 1.9.1, and extended the same day from the seven-agent UI audit (Overview and the VS Code explorer show the same record). No code has changed. The owner approves the fix before work starts.

## What the user sees

The owner installed AIRK 1.9.0 on a laptop and indexed a first project (munarium). During indexing, **Management → Indexes and sources → Progress** showed:

| Field | Shown |
| --- | --- |
| State | Indexing · Preparing changes |
| Committed | 0 of 0 captured files |
| Indexed files | — |
| Read and prepared | 0 files read · 0 changes prepared |
| Publications | 0 · 0 objects verified · 1,705 semantic units |
| Time per phase | Building vectors 56 ms · Preparing changes 2 min 47 s · Publishing 94 ms · Starting 14 ms |
| Current job | Vector build · Running · 1 attempts |
| Last advance | 422 ms ago |

The file counts stay at 0 for the whole job, so indexing looks stuck or broken. It is not: the semantic unit count rises and "Last advance" stays under a second. The page leaves the user to work that out.

The same display appears in two more places:

- **Management → Overview → Indexing activity** renders the same `ProgressPanel` for the selected index (`packages/admin/src/overview.tsx:144`), so a new user sees "0 of 0 captured files" on the first page as well.
- **The VS Code explorer** shows the record through its own formatter, `workProgressDisplay` (`packages/vscode/src/explorerStatus.ts:15-39`). It is better than the Admin page: for a job of kind `vectors` it relabels the phases ("Preparing semantic index batch", "Building semantic index") and hides the file-reading counters. It still shows "Semantic units completed (reported)", "Files committed this attempt" and "Batches published this attempt" with no denominator. The last two stay at 0 for the reasons below, and the units are reported only at batch boundaries, so a running build looks frozen until its first batch publishes.

## Cause

Indexing a new project runs two jobs. The first reads the files and writes the text index. The second, the **vector build**, computes vectors for the indexed content. The progress page reports both jobs through one record, `WorkProgress`, and that record was designed around the first job.

1. **The file counters belong to the first job.** `captured_files`, `extracted_files`, `prepared_changes` and `committed_changes` advance only when the file-reading job captures, reads, prepares and commits files (`Tracker::capture`, `extracted`, `prepared` and `committed` in `crates/airk-kernel/src/service_execution/progress.rs`). The vector build calls none of them. It calls only `progress_semantic_prepared`, which resets the stall timer without counting anything, so the counters read 0 throughout. `indexed_files` and `total_files` are set only from `base_*` events, which the vector build does not send, so "Indexed files" shows a dash.
2. **The vector build's own file progress is dropped.** Each `enrichment_committed` event from the vector build (`crates/airk-kernel/src/current/enrichment.rs`, near line 1427) carries `selected_artifacts` (files chosen for vectors) and `completed_artifacts` (files finished) as well as `completed_units`. `Tracker::indexed` keeps only `completed_units`. `WorkProgress` (`crates/airk-core/src/service_progress.rs`) has no field for the other two, so the page cannot show "312 of 1,040 files have vectors".
3. **The phase names do not match the work.** `Tracker::indexed` maps `scan_started` to Discovering, `enrichment_started` and `enrichment_prepared` to Embedding ("Building vectors"), `enrichment_committed` to Publishing, and every other event to Preparing ("Preparing changes"). The service never sends `enrichment_started` or `enrichment_prepared`, so a vector build spends nearly all its time labelled "Preparing changes" and only milliseconds as "Building vectors".
4. **"Publications" undercounts.** `publications` and `verified_objects` advance only through `Tracker::committed` and `Tracker::verified`. The vector build commits its batches through `enrichment_committed`, so it shows 0 publications while it is publishing vector batches.

The Admin page (`packages/admin/src/progress.tsx`, `Summary`) renders these fields as they arrive. It has no defect of its own beyond showing the file rows for a job that never fills them: it reads the job kind only for the job label (`progress.tsx:86-92`), never to choose which rows to show.

5. **Two formatters for one record.** Admin `Summary` and VS Code `workProgressDisplay` each decide independently how to present `WorkProgress`. The explorer already branches on the `vectors` job kind; Admin does not. A fix made in one will not reach the other. The VS Code project summary also already carries `semanticSelected` and `semanticCompleted` (`explorerStatus.ts:44-46`), which the progress display does not use.

## Proposed fix

> **Amended 13 December 2026.** Step 1 no longer changes `WorkProgress`. The counts travel beside it as live metadata and are never saved, because 1.9.0 rejects a saved record with unknown fields. See [decision 110](../../../campaigns/workbench-v2/decisions.md).

1. Carry the vector build's file progress in `WorkProgress`. For example, add optional `vector_selected_files` and `vector_completed_files` fields set from `selected_artifacts` and `completed_artifacts` in `Tracker::indexed`. This changes a wire shape that Admin, the VS Code extension and the CLI read, so it needs a recorded contract decision and a regenerated TypeScript type before the change. **Owner approved this wire change on 13 December 2026 (decision 110).**
2. Send `enrichment_started` when a vector build begins and `enrichment_prepared` for each prepared batch, or map the vector build's existing events to Embedding, so the page says "Building vectors" while vectors are being built.
3. Count each committed vector batch as a publication.
4. On the progress page, when the current job is a vector build:
   - show "Vectors: N of M files" with a progress bar, plus the semantic unit count;
   - hide or relabel the file-reading rows ("Committed", "Read and prepared") instead of showing 0 of 0.
5. Write one progress formatter in `packages/ui` (moving the job-kind logic from `workProgressDisplay`) that returns the rows, labels, phase and "N of M files" for any job kind. Use it in Admin `Summary` (index Progress tab and Overview) and the VS Code explorer, and match its wording in `airk index status`. The VS Code focused index view opened by the Workbench tree's "Check index status" uses it too ([vscode-management-fix.md](vscode-management-fix.md)).
6. Until the first batch publishes, show "Building vectors · started <time> · last activity <time>" instead of zeros, so that a live build never looks frozen.

## Tests

- A tracker unit test in `progress/tests.rs`: a sequence of vector-build events produces the Embedding phase, the selected and completed file counts and one publication per committed batch.
- An Admin test for the progress summary with a vector-build observation: it shows "N of M files" and no "0 of 0 captured files".
- An installed check: index a small project, and while the vector build runs, confirm that the page shows rising vector file counts and "Building vectors".
- A unit test of the shared formatter for each job kind, with expected rows written by hand, and DOM tests that Overview, the index Progress tab and the VS Code explorer render the same rows for the same observation.

## Workaround in 1.9.0

While the current job is "Vector build", ignore the file rows. Progress is visible in the semantic unit count and in "Last advance". If no progress is made for 10 minutes, the state changes to **Stalled**. When the build finishes, the state returns to **Idle**.

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| grok-known-01 | Grok | major | Progress shows 0 of 0 captured files and "Preparing changes" during a vector build |
| OPUS-038 | Opus | major | The same progress panel on Overview shows the same 0 of 0 display |
| AGY-BM-17 | Antigravity | minor | Browser progress and the VS Code explorer show raw counters with no denominator during a vector build |
