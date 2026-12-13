# Show vector-build progress on the indexing progress page

Status: defect recorded on 13 December 2026 for 1.9.1. No code has changed. The owner approves the fix before work starts.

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

## Cause

Indexing a new project runs two jobs. The first reads the files and writes the text index. The second, the **vector build**, computes vectors for the indexed content. The progress page reports both jobs through one record, `WorkProgress`, and that record was designed around the first job.

1. **The file counters belong to the first job.** `captured_files`, `extracted_files`, `prepared_changes` and `committed_changes` advance only when the file-reading job captures, reads, prepares and commits files (`Tracker::capture`, `extracted`, `prepared` and `committed` in `crates/airk-kernel/src/service_execution/progress.rs`). The vector build calls none of them. It calls only `progress_semantic_prepared`, which resets the stall timer without counting anything, so the counters read 0 throughout. `indexed_files` and `total_files` are set only from `base_*` events, which the vector build does not send, so "Indexed files" shows a dash.
2. **The vector build's own file progress is dropped.** Each `enrichment_committed` event from the vector build (`crates/airk-kernel/src/current/enrichment.rs`, near line 1427) carries `selected_artifacts` (files chosen for vectors) and `completed_artifacts` (files finished) as well as `completed_units`. `Tracker::indexed` keeps only `completed_units`. `WorkProgress` (`crates/airk-core/src/service_progress.rs`) has no field for the other two, so the page cannot show "312 of 1,040 files have vectors".
3. **The phase names do not match the work.** `Tracker::indexed` maps `scan_started` to Discovering, `enrichment_started` and `enrichment_prepared` to Embedding ("Building vectors"), `enrichment_committed` to Publishing, and every other event to Preparing ("Preparing changes"). The service never sends `enrichment_started` or `enrichment_prepared`, so a vector build spends nearly all its time labelled "Preparing changes" and only milliseconds as "Building vectors".
4. **"Publications" undercounts.** `publications` and `verified_objects` advance only through `Tracker::committed` and `Tracker::verified`. The vector build commits its batches through `enrichment_committed`, so it shows 0 publications while it is publishing vector batches.

The Admin page (`packages/admin/src/progress.tsx`, `Summary`) renders these fields as they arrive. It has no defect of its own beyond showing the file rows for a job that never fills them.

## Proposed fix

1. Carry the vector build's file progress in `WorkProgress`. For example, add optional `vector_selected_files` and `vector_completed_files` fields set from `selected_artifacts` and `completed_artifacts` in `Tracker::indexed`. This changes a wire shape that Admin, the VS Code extension and the CLI read, so it needs a recorded contract decision and a regenerated TypeScript type before the change.
2. Send `enrichment_started` when a vector build begins and `enrichment_prepared` for each prepared batch, or map the vector build's existing events to Embedding, so the page says "Building vectors" while vectors are being built.
3. Count each committed vector batch as a publication.
4. On the progress page, when the current job is a vector build:
   - show "Vectors: N of M files" with a progress bar, plus the semantic unit count;
   - hide or relabel the file-reading rows ("Committed", "Read and prepared") instead of showing 0 of 0.
5. Check the same record in the other views that show progress: the VS Code explorer status (`packages/vscode/src/explorerStatus.ts`) and `airk index status`.

## Tests

- A tracker unit test in `progress/tests.rs`: a sequence of vector-build events produces the Embedding phase, the selected and completed file counts and one publication per committed batch.
- An Admin test for the progress summary with a vector-build observation: it shows "N of M files" and no "0 of 0 captured files".
- An installed check: index a small project, and while the vector build runs, confirm that the page shows rising vector file counts and "Building vectors".

## Workaround in 1.9.0

While the current job is "Vector build", ignore the file rows. Progress is visible in the semantic unit count and in "Last advance". If no progress is made for 10 minutes, the state changes to **Stalled**. When the build finishes, the state returns to **Idle**.
