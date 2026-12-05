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
