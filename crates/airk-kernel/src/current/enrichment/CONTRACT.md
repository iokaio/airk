# Semantic readiness and graph specification

Readiness uses the existing `SemanticReadiness` owner and `Unavailable` state;
this correction adds no wire fields or persisted format. A saved allocated
graph with an unsupported specification or record width cannot be advertised
as Ready, including when retained semantic-work metadata claims completion.
The native observation explains that index regeneration is required. It does
not start a rebuild, infer that one is queued, or modify historical evidence.

The owning Retrieval functions calculate the expected graph specification and
record width from the authenticated model descriptor. The metadata adapter
reads only the bounded, hash-verified model manifest (at most16KiB), not weights,
a model session, graph records or live source bytes. Existing runtime-upgrade
pending handling and unallocated bootstrap handling retain their order.

Unavailable observations retain the scoped model/selection identity, selected
artifact count and search policy. Completed counts are zero and unit totals and
ready timestamps remain unknown; historical graph counts are not current
coverage. Disabled semantic configurations do not acquire a model identity.

The focused regression exercises an actual current native WordVector Ready
index as a positive control, then the pure metadata projection with an
independently retained specification1 recipe and a malformed record width.
It checks existing Unavailable fields and a disabled-model control. It does not
forge an authenticated old store or establish transport/platform qualification.

## Plain-store semantic publication (24 November 2026)

The current index drains bounded work through the collection writer. It
plans semantic units from retained extraction payloads and checks each
artifact, model and selection against the current collection snapshot.
Identical embedding keys share a vector row. New rows are synced before
publishing units, semantic progress and carried source-control bindings in
one transaction. A reader can see partial coverage between committed batches.
A yielded, paused or failed batch leaves its uncommitted work pending.
`vector_reused_inputs` counts each published input that shares a vector row.
A new row accounts for its first input, and each additional alias counts as
reuse. Inputs without vectors do not contribute to this count.

A drain that publishes and reaches a normal boundary sweeps unreferenced
collection-local model files under the existing writer and reader exclusion.
A source yield or pause defers the sweep. Reclamation failure is reported
with the committed enrichment result.

An ordinary source publication can remove entries that no longer match a
repair's approved path, source and extraction digests. It cannot add entries
or change the job, pipeline, selection or generation binding. The same
source transaction flags changed files for ordinary enrichment in the file
inventory. A drain handles those inputs without repair authority after the
approved work finishes. A completed deferred count survives source passes
and ordinary enrichment until a new approved repair or retirement of the
affected vector pipeline.

## Model and engine changes

A MiniLM publication records the active CPU engine and the descriptor digest. The service checks predecessor metadata before opening a model, cache, graph or source. A previous engine with committed vectors returns `vector_engine_reindex_required` for ordinary reads and enrichment. Work that was pending at upgrade cannot republish the index. A previous lexical-only publication can still serve lexical reads.

Management Reindex runs the existing replacement job against the registered sources and saved settings. The previous revision continues to report the refusal until the replacement switches atomically. Within the same engine, the catalog still authenticates metadata before loading a changed model.

## Pipelined semantic batches and multi-batch service turns (22 November 2026)

These are indexer speed fixes, included in the Answer evaluation images and
not yet adopted for the product. They change no stored bytes. On the
evaluation's samples the graph records, lexical documents, artifact and
source objects and embedding packs were identical with and without them.

- **Pipelining (`update.rs`).** Each bounded batch is selected first. The
  keys that the previous batch will still insert count as registered, and
  the registry and membership limits count them. The batch is then embedded
  on the compute-owner thread while a helper thread inserts the previous
  batch into the graph. The helper carries the worker's owner bindings and
  grant allowance, so its checkpoints observe cancel, stall, expiry and pause.
  Registry choices, vectors, insertion order and occurrences equal the
  sequential order's. The membership work limit can trip up to one batch
  earlier than a sequential count.
- **Multi-batch turns (`service_enrichment.rs`, `enrichment.rs`).** A service
  vectors turn publishes up to 8 bounded 32-artifact batches, each its own
  atomic publication. It starts no further batch after a 120-second soft
  deadline, in place of 1 batch and 30 seconds. A paused turn ends at a batch
  boundary (`paused_at_boundary`), releases its pause wait and returns
  admission instead of parking with its writer and model. Object reclamation
  is deferred to the next turn when the turn yields or pauses. A source hint
  still yields before model admission or after the current batch. Before
  product adoption, this needs a recorded decision that weighs the longer
  unhinted turn against issue #64.
