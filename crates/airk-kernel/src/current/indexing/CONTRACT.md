# Indexing failure stages

Kernel owns `IndexFailureStage` and the content-free indexing diagnostic code.
The plain indexing path identifies the current scope and read snapshot in
failure receipts. An incomplete current-scope JSON record yields
`index_current_scope_metadata_incomplete` before publication. The private
failure-detail ring retains the original cause.
## Source-policy authority for rebuilds

A collection with only a legacy index requires an explicit source-policy
binding from the owner before rebuild preparation, ordinary indexing or
initialization can discard its derived state. An empty binding is accepted
only when the retained policy checks also permit it. An applied non-empty
policy requires a matching binding and is enforced when the new index scans
the source. Missing or conflicting authority returns
`SourcePolicyReadUnavailable` before any legacy bytes are removed. Legacy
database contents are never read for authority.

## Configured roots and hinted inventory

`index_current_once` owns the complete-inventory fallback for path hints.
When the saved collection configuration differs from the committed
configuration, the owner discards the hint and scans every admitted root
before completing the configuration publication. A hint cannot establish
the inventory of a new root. The fallback regression independently checks
both a new alias and changed bytes outside the hinted paths.

## Index and file observations

Index reports carry `airk.index.report/2` and scan progress carries
`airk.index.progress/2`. The file-info receipt `airk.index.file-info/2`
keeps the content hash, publication and retained detail. Conditional reads
bind their validators to the version 2 file-info representation.

## Document extraction

Ingest reports admitted PDF paths as unsupported before choosing an adapter or
reusing an artifact. Office extraction keeps its file and parser budgets and
reports malformed files as extraction failures. The `office-facts/1` adapter
version covers worksheet table ranges, header rows and hidden columns, DOCX
row paragraph numbers, and the slide content that extraction leaves out. Every
detail level, Search Only included, keeps the `hidden_cells`, `unknown_cells` and
`unavailable_content` facts, because they qualify the indexed text. A formula that
repeats the text of a hidden header is not indexed at any level. An
index built by an earlier Office adapter extracts its Office files again. Service indexing observes
cancellation and drain through its existing owner checkpoints.

## Quota and progressive coverage

Capture admission reserves at most half of the available collection and root
quota, up to 32 GiB. With no headroom for a positive reservation, indexing
refuses before publishing a new batch. An already committed publication stays
readable when an unpublished service replacement cannot reserve capacity.

An unhinted scan starts with a 32-file publication threshold and a 64 MiB cap
on pending captured source bytes. A time-based flush can publish an earlier,
smaller batch. After a flush the file threshold doubles up to 4,096. A later
corpus capacity refusal preserves earlier committed batches, and coverage
counts every eligible file that still lacks current evidence. An explicit
refresh of a folder that was complete once publishes nothing until its end; see
the next section.

## Reconciliation records and failed refreshes

A complete scan proves which saved files its final publication accounts for.
`index_current_once` passes the evidence to the final batch: the digest of the
configured roots and source policy, the native identities of the root
directories, how the folder was watched when the job was dispatched, the job and
attempt, and the two display times. It reads the root identities before the
first directory entry and again after the last. If one differs, the scan fails
with `SourceRootChanged` (`source_root_changed`) and publishes nothing more. If
one cannot be read at either end, an explicit refresh fails with
`source_unavailable`, because it must prove which directories it checked. An
automatic scan publishes its record without `roots`, and such a record never
supports `current`. The record format is in the
[index contract](../../../../airk-store/src/index/CONTRACT.md); only
`airk_core::index_freshness::derive` turns it into an answer.

- A scan that found nothing to publish still records its check beside the
  unchanged publication. The token does not move.
- A pass over named paths never writes a record, because it did not look at the
  rest of the folder. The later publication then has no completed check, and
  the folder is `unknown` until the next full scan.
- Earlier batches of a scan never carry the record.
- `Kernel::refresh_service_sources` returns a `RefreshReceipt`, which is the
  stored record. `Kernel::refresh_receipt(refresh, publication)` reads it again
  while the index still holds the record of that job, attempt and publication.
- First indexing, automatic indexing and the local `index` and `reindex` calls
  publish their batches as they go. If they stop after a batch, they keep the
  committed batches and record incomplete discovery.

### An explicit refresh becomes visible once

An explicit refresh of a whole folder is atomic when the folder has a stored
check, also a damaged one, or holds a complete, nonempty index. Its first batch
opens a stage (`IndexStage` in the index contract), every later batch joins it,
and the final commit makes the new publication, its coverage and its record
visible together. Until then every reader sees the previous publication with its
dated check. A failure, a cancellation or a crash before that commit leaves both
unchanged; the job outcome reports the failure, and a typed error carries the
retained publication and check (`RetainedCheck`).

Nothing after the final commit can fail the refresh. If the service stops
between that commit and the job's settlement, the next worker finds the job and
attempt in the stored record and the registry settles the job as succeeded. See
the [worker contract](../../../../airk-supervisor/src/project_worker/CONTRACT.md)
for a record that is absent, different or unreadable.

Bounds of one staged refresh:

- Memory: staging adds no copy of the publication to memory. Captured source
  bytes trigger a batch at 64 MiB, and the writer connection caches up to 64 MiB
  of pages. Neither bounds the whole scan: extracted text, the rows of the
  pending batch and the folder's file inventory come on top, as in every scan.
  The list of staged paths for the integrity audit keeps at most 32.
- Disk: the WAL holds one copy of each page the refresh changes and the
  rewrites of pages that a later batch changes again. For a refresh that changes
  everything that is about the size of the final index. SQLite cannot checkpoint
  these pages before the commit. Before each batch the disk-space check counts
  the WAL as measured and the estimated growth of that batch. It is an estimate
  made before the writes, not a measured peak or a hard limit. Afterwards SQLite
  shrinks the file towards 64 MiB when it can reset the log, which a pinned
  older reader prevents.
- Locks: the collection's writer lock, which every scan holds throughout, and
  SQLite's write lock from the first batch to the end. Readers are never
  blocked. Another SQLite writer waits, or receives a busy error.
- Pause: a paused refresh keeps its stage open. It holds both locks and its part
  of the WAL while its grant is renewed, and the worker does not reach the
  durable boundary of a service checkpoint until the job resumes or drains. A
  cancellation or a drain drops the stage.

A rebuild already replaces the whole index by switching to a new incarnation.

`FinalBatch` holds what only the last batch carries, and
`Kernel::final_resources` returns the resources that describe the whole scan.
Facts that must become visible together with a finished scan, such as
repository boundaries, belong there. They commit in the same transaction as the
record.

**Repositories and omitted files.** A complete scan stores, per source root, the
repositories it found and the files it omits by format (store `CONTRACT.md`,
"Source examinations"). The scan reads the stored bodies before it starts and
freezes the catalog's source roots together with its configuration and policy.
The owning worker reads those roots with one registry call before each job and
hands them over with `Kernel::observe_catalog_sources`. Separate fences keep
them until the job publishes: beginning an Add or Remove and changing the
permanent policy are refused while a job waits or runs; setup enables its rows in
the transaction that schedules its first job; an Add or Remove enables its rows
on the owning worker, before that worker's next job; and retirement drains the
worker before it disables the sources and cancels their work. A root has an ID only where the catalog and the source policy
agree on its exact path; a root without one stays never examined. A local
collection has no catalog identity, so it stores nothing.

The bodies are compared before the no-change shortcut. If only they differ, the
scan still publishes once, with its reconciliation record, and keeps an imported
analysis. An explicit refresh stages that publication like any other, so nothing
is visible before its commit. A root that is no longer configured, or whose ID
is no longer known, loses both resources in that publication.

Status reports `omissions` only when the saved roots (`roots.json`) equal the
published roots and a readable reconciliation record names exactly those roots
under the current source policy (`Kernel::index_omissions`). Otherwise both
status views omit the whole field, for example after a root is added or removed
and before a scan publishes it, and the stored bodies stay for the next complete
scan. Tests: `changes::tests::examinations`.

## Rebuilding a predecessor index

Ordinary reads and writes refuse old formats with `index_old_format`. A
Management rebuild creates a lexical index from the approved sources and
switches the service selection after verifying coverage and retained data.
A failed rebuild leaves the prior selection in place.

Saved vector settings and model assets are reported as ignored inputs. The
rebuild preserves them for explicit purge.