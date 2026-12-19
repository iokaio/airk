# Indexing failure stages

Kernel owns `IndexFailureStage` and the content-free indexing diagnostic code.
The plain indexing path attaches `current_scope`, `read_snapshot` and
`vector_settings` to the operations that read those inputs. JSON EOF in the
current scope yields `index_current_scope_metadata_incomplete`. JSON EOF in
the saved vector policy yields `index_vector_settings_metadata_incomplete`.
Both checks run before publication. The original cause belongs to the private
failure-detail ring. Stage context preserves typed causes used for recovery
and contention.

## Source-policy authority for rebuilds

A collection with only a legacy index requires an explicit source-policy
binding from the owner before rebuild preparation, ordinary indexing or
initialization can discard its derived state. An empty binding is accepted
only when the retained policy checks also permit it. An applied non-empty
policy requires a matching binding and is enforced when the new index scans
the source. Missing or conflicting authority returns
`SourcePolicyReadUnavailable` before any legacy bytes are removed. Legacy
database contents are never read for authority.

The Supervisor regressions use an actual plain lexical publication and a
saved vector setting. They corrupt the scope and vector metadata independently,
trace direct source indexing and both worker execution paths, and verify the
private cause and unchanged publication. The plain base pass in `3f3baa75a`
removed the earlier semantic preflight, so scope corruption now reports the
explicit scope-read stage.

## Configured roots and hinted inventory

`index_current_once` owns the complete-inventory fallback for path hints.
When the saved collection configuration differs from the committed
configuration, the owner discards the hint and scans every admitted root
before completing the configuration publication. A hint cannot establish
the inventory of a new root. The fallback regression independently checks
both a new alias and changed bytes outside the hinted paths.

## Document extraction

Ingest reports admitted PDF paths as unsupported before choosing an adapter or
reusing an artifact. Office extraction keeps its file and parser budgets and
reports malformed files as extraction failures. Service indexing observes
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

## Explicit vector-engine replacement

A vector-bearing publication from the previous engine stays selected until Management Reindex succeeds. Ordinary source indexing, reconciliation, recovery and vector setup check that publication before admitting source or inference work. The explicit rebuild copies the saved settings to a new incarnation. It computes the selected vectors, verifies source coverage and retained data, and compares the old revision before switching the active slot. Failed or canceled replacement work leaves the previous revision selected.
