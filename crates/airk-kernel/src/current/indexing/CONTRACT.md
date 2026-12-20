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
counts every eligible file that still lacks current evidence.

## Rebuilding a predecessor index

Ordinary reads and writes refuse old formats with `index_old_format`. A
Management rebuild creates a lexical index from the approved sources and
switches the service selection after verifying coverage and retained data.
A failed rebuild leaves the prior selection in place.

Saved vector settings and model assets are reported as ignored inputs. The
rebuild preserves them for explicit purge.