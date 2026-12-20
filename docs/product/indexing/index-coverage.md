# Workspace indexing coverage

P9 coverage refresh uses the same permanent source predicate as indexing, before
source capture or hashing. Its private cache also binds the policy digest, so a
pre-trim cache cannot return excluded paths or counts. Unknown naming equivalence
and excluded ignore controls refuse explicitly. Permanently pruned paths are not
a complete inventory of blocked files; ordinary cached/status reads do not scan
them to estimate counts. Managed rebuild validation retains these restrictions.
See [permanent exclusions](source-policy.md) and the
[qualification ledger](../../research/implementation-v190.md).

**1.8.8 P4 development:** [Saved-source verification](../interfaces/source-verification.md) defaults to Report for evidence reads, with bounded native checks and explicit Off/Require choices. CLI, MCP, Workbench and Inspector/Checker retain dated outcomes and uncertainty. Phase acceptance and performance qualification remain in the [ledger](../../research/implementation-v190.md).

AIRK measures how much of a folder's eligible saved content matches its indexed revision. Review the selected index in **AIRK: Manage Indexes and Sources**. Coverage measures freshness and eligibility.

## Definition and eligibility

The percentage is `floor(current indexed eligible files × 100 / eligible files)`. Only a completed inventory with all eligible files current can display 100%. Zero eligible files displays **No eligible files**. Missing or invalidated observations display **Coverage pending rescan**; an incomplete or failed inventory remains **Coverage unknown**. A measured folder with eligible content and no index displays **Not indexed**.

Native ingestion shares the indexer's discovery, containment, ignore, source-size and extraction rules. Arbitrary UTF-8 files qualify without an extension allowlist. DOCX, PPTX and XLSX use their native extractors. SVG follows the structured UTF-8 adapter. PDF paths count as unsupported. Unsupported binary files, ignored/generated/secret files, symlinks, paths over 4096 bytes and files over the collection's configured file limit (automatically up to 256 MiB, bounded by the source budget) are excluded. The selected data directory is excluded even when it is inside the workspace. Coverage caches bind the [collection limits](ingestion-limits.md); changing them invalidates cached eligibility.

The report separates current, stale, missing, extraction-failed, unreadable, capacity-blocked and pending-removal counts. Failed extraction stays in the eligible denominator. An unreadable candidate makes eligibility incomplete and suppresses the percentage. Deleted, newly ignored or newly unsupported indexed sources count as pending removals, outside the denominator. Capacity-blocked is a subset of stale/missing files when indexing would exceed an aggregate limit; it is not another category to add to the denominator.

Automatic collection limits allow 100,000 successfully extracted files and up to 4 GiB of eligible source, sized from detected machine memory, with twice that for extracted chunk text. Saved policies remain authoritative; see [ingestion limits](ingestion-limits.md). Hitting an aggregate limit preserves the previously published index. Unsupported binaries do not consume those eligible-corpus limits, but do consume the index pass's independent raw-read budget (four times the automatic source allowance) and 1,000,000 visited-entry budget. A PDF is skipped without being opened, so it consumes none of the read budget. Directories also consume the entry budget; exhausting either budget fails the entire pass. A full index can still have pending removals; the tooltip reports them separately.

## Bounded work and persistence

The current service-backed CLI uses `airk index status` for saved status and `airk inspect` to queue an explicit bounded inspection. Inspection starts work and is separate from retrieval. The underlying coverage API reads a cached measurement without traversal; an explicit refresh runs the inventory, including before the first index. The collection's `coverage.json` cache includes its root, collection, generation, extractor/policy versions, monotonic inventory revision and measurement time. A cache with a different binding/version or a corrupt payload is unknown. A later index generation invalidates the cached percentage until refresh.

Refresh defaults to at most 50,000 visited non-ignored entries, including directories/errors, and 256 MiB of source reads, with a 15-second deadline checked between entries. Known oversized files are excluded before reading. Individual extraction has separate source/document limits; an in-progress parser is not forcibly interrupted at the deadline. Reaching any inventory limit produces a partial report. File contents are hashed each refresh; metadata is never proof of freshness. Extraction eligibility and extracted-byte counts are reused only for an identical digest and extractor version.

The report describes observations collected during a scan. It cannot promise that no file changes after its hash was read. Concurrent publication invalidates the comparison. Editor filesystem events arriving during a scan invalidate its result and queue another bounded scan. Source files remain read-only, and cache publication is serialized and replaced atomically under the collection writer lock.

## Reading coverage

Source scans report committed file counts. Semantic enrichment reports the percentage of selected files with published vectors. These measurements describe active work. Saved-file coverage requires a completed inventory against the current publication. After a new publication, coverage remains pending until the next inventory.

Run `airk inspect` for a bounded inspection of the selected project. Use `airk index` to request indexing and `airk index status` to check its progress. Manual indexing works while automatic indexing is paused.

Scans run serially at startup, every five minutes and on explicit refresh. Edits invalidate the previous observation without starting an additional inventory; index completion or failure does not add a refresh. **Coverage pending rescan** and its tooltip explain this cadence. Storage/folder changes discard observations and queued waits for the previous binding. Automatic reconciliation is attempted once per published generation and exact binding until a healthy observation clears the memo; repeated inventories after a persistent failure do not repeatedly queue/log that same pass. New source events and explicit retries still request work. Indexing failure and storage-budget states remain visible. Coverage updates never fire MCP server-definition change events.

Within one extension host, coverage, indexing and pruning share a writer queue for each data directory and collection. A manual index waits for an active coverage write. Native locks still arbitrate other editor/CLI processes; contention fails explicitly, retains pending indexing work and permits a later retry. Awaited commands report failures to their callers as well as showing a notification. Read-only requests and separate collections do not share this local queue.

The [native scheduler](../../architecture/native-scheduler.md) persists batches and serializes indexing per collection across hosts. Different project collections sharing a data root can index concurrently within the native execution slots and CPU/memory budgets. Editor notifications are coalesced in the editor before the batch reaches native scheduling; startup inventory reconciles notifications lost when the editor was closed.

## What an index leaves out

Each complete scan also records, for every folder of the index, the repositories it found and the files that indexing leaves out because of their format. The index status and the diagnostics report them under `omissions`, for a caller who may read the whole folder: the number of such files, the largest formats with a few example paths, the folders left out because their own ignore rules could not be read, and the folders that no complete scan has checked yet. A cut list says so with `truncated`. A file that the folder's own rules exclude is never counted or named. After the folders or their exclusions change, also once a change is saved and before any scan has published it, nothing is reported until the next complete scan. The Index page in Management shows the same facts under **Left out of this index**.

Before a folder is added, the review in Management shows **Files likely left out**. These counts are judged from file names with the same rules, before any file is read, so a file that turns out to hold text is still indexed. The review waits at most three seconds for them and says when it could not look through everything. A folder that no longer leads to the reviewed location is left out of the counts.

## Delivery and checks

Native tests exercise shared ignore rules, arbitrary UTF-8, SVG, unsupported PDFs, DOCX/PPTX/XLSX extraction failures, per-file exclusion, aggregate capacity, new/changed/deleted files, corrupt/root-mismatched caches, empty and bounded incomplete inventories, failed publication and generation invalidation. Extension tests exercise 999/1000 rounding, unsaved-buffer explanations, 100-event batching, edits during scans, closed/reopened storage bindings, repeated manual clicks, shared writer exclusion and explicit failure/retry behavior.

Clean-editor, remote-host and cross-platform acceptance remains part of release qualification. Coverage is separate from [usage/estimated savings](../usage/usage-reporting.md): a full index does not establish retrieval relevance or token savings.

[Evidence guidance](../interfaces/evidence-guidance.md) uses only observations already returned
by a read. It never refreshes this inventory to explain an empty query. Missing
results do not identify an ignored or excluded source.
