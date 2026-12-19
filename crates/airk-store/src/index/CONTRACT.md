# Plain index store (`airk-index/1`)

Owner: Store, `crates/airk-store/src/index/`. Decided by the user on
24 November 2026: [indexing performance plan](../../../../docs/indexing/performance-plan.md),
decisions D1 to D8 and section 5. Kernel uses this engine through the current index reader and writer.

## Guarantees

- **Crash-safe, not tamper-evident (D1).** A batch is one SQLite transaction
  in WAL mode with `synchronous=FULL`: after a crash a reader sees either the
  previous publication or the whole batch, never part of it (D7). Nothing
  proves stored bytes against deliberate change. Stored payloads carry their
  SHA-256 and are checked when read; damage is an error that asks for a
  rebuild, never an empty result.
- **Snapshots.** An `IndexReader` is one read transaction. It keeps the
  publication it opened on, unaffected by later commits, until dropped.
  Readers are not refused while a batch commits.
- **One writer.** The engine does not lock. The caller holds the existing
  collection writer lock around `IndexWriter` use.
- **Format check.** A database without the `airk-index/1` application id and
  user version 2 is refused with `IncompatibleIndex`. `create` never overwrites.
  Old indexes are rebuilt, not migrated (D6, Q6).
- **Opaque records.** The file record, metadata, citations, member spans,
  and resources are the caller's bytes, returned unchanged.

- **Scoped vector query batch.** A current read can rank up to four query
  vectors from the same pipeline against one checked committed matrix and
  one authorized row mask. The queries divide the same total ranked-row
  and resolved-unit limits. The original query receives half the budget
  rounded up. Each rank and occurrence still belongs to the pinned reader.

## Files

| File | Holds |
|---|---|
| `index.sqlite3` | `meta`, `files`, `payloads`, `chunks`, `fts` (contentless FTS5), `selectors`, `handles`, `units`, `vector_rows`, `resources` |
| `vectors-<generation>.f32` | 64-byte header (magic, dimensions, pipeline digest) and little-endian `f32` rows |

`meta` holds `format`, `sequence` and, with vectors on, `vector_dimensions`,
`vector_pipeline`, `vector_generation` and `vector_rows` (committed rows). The transaction that publishes collection vector rows also records `vector_engine`. The engine must match the applied model set and its pipeline digest. A v2 publication with committed vectors and a missing or inconsistent identity is corrupt.

## Publication rules

- `apply(Batch)`: paths strictly increasing and valid. Every changed path's
  rows are removed first, then upserts inserted, so a handle or payload can
  move to an earlier path in one batch. A payload no file references is
  deleted. The sequence rises by one when files or resources change; stat
  refreshes alone do not publish.
- Lexical: chunk terms are the caller's normalized, prefixed terms. A query
  matches chunks containing every term; `ranked` orders by BM25 (lower is
  better), then indexed path, source chunk order and stable id. Unranked
  reads order by stable id. Ties are resolved before the result limit.
- Vectors: `configure_vectors` with a new pipeline starts an empty
  generation, deletes units and rows, and returns files with vectors to
  pending; `None` turns vectors off. `commit_vectors` writes new rows past the
  committed count, syncs the file, then commits units, row keys, file states
  and the new row count in one transaction. Rows past the committed count are
  ignored and overwritten. Read, append and compaction authenticate the same
  opened regular, owner-bound, unaliased generation they use. A file whose
  source hash changed or that is no
  longer pending is skipped as stale. Identical inputs share one row. The
  current collection writer can include semantic progress and carried resource
  bindings in the transaction. If any planned file is stale, that combined
  publication fails and no progress or units become visible.
- Forced vector repair binds the exact current publication, active manifest job
  and numbered physical vector generation before accepting a ready file. Each
  submitted file must have the source hash named in that manifest. The writer
  checks every reference to a canonical key before it can replace an old row.
  Any reference outside the active manifest defers that key and leaves its row
  readable. Covered keys append and sync their new bytes before atomically
  repointing the same canonical key in SQLite. Already-open readers keep the old
  row through their snapshot. The manifest update commits with the new row
  count and membership. A stale binding refuses before appending any vectors.
- Search is exact: one dot product per row (vectors are unit length),
  best first, ties to the lower row; an optional row subset filters it.
  A request for every selected row sorts the full scan once and uses the
  same score and tie-breaker as a bounded request.
- Opening a writer never removes vector files. Reconfiguration publishes the
  new setup without unlinking older generations. Only the collection
  maintenance sweep can unlink them, with the writer and exclusive reader gate.
  Disabling and re-enabling vectors allocates a generation that cannot collide
  with any file still retained for an older reader.

### Decision 73 · Physical vector retirement

The reserved resource `vector-retired-slots` holds canonical JSON with
`version: 1`, the numbered vector `generation`, and strictly increasing
zero-based physical `slots`. It is absent when the generation has no retired
slots. Vector repair updates this witness in the same transaction that
repoints the canonical keys. Verify requires the mapped rows and retired
slots to be disjoint and to cover the entire committed file extent. Bytes
past the committed extent are an informational uncommitted tail. Verify
reports their length and accepts the committed snapshot.

The post-commit sweep holds the collection writer and exclusive reader gate.
It defers compaction during an active repair so the saved generation and row
boundary remain resumable. After repair and reader release, the sweep reserves
the peak new file extent against the owning collection and root quotas. A
refused reservation leaves the published file intact and the sweep pending.
With admitted capacity it syncs a new dense file and publishes its row mapping
and witness removal together, then removes the prior generation. It can
truncate an uncommitted tail without advancing the publication. A partially copied file
without a database owner is reclaimed by a later sweep. Failure is reported
through the existing post-publication maintenance outcome.

### Store module dependency

The `current` owner calls the plain `index` reader and writer. In the other
direction, the index writer checks the current publication scope, lexical
commit and exact repair witness within its SQLite transaction. Vector repair
checks the current owner's semantic-work manifest in the same transaction that
changes the row mapping. The checked current types and private-integrity error
are shared within Store. The boundary baseline includes `index` in the existing
Store cycle for these transaction-bound checks.

## Limits

Payload 64 MiB raw; file record 256 KiB; metadata 16 MiB;
resource 64 MiB; path 8 KiB; 8,192 chunks, 65,536 selectors and the
extraction chunk bound of units per file; 4,096 dimensions; pages of at most 4,096 paths; at most 10,000 lexical hits.

## Mapping of the current index (integration contract, 24 November 2026)

How the existing Store types map onto the engine. The reader side
(`CurrentRead` and its callers) and the writer side (`CurrentUpdater`, the
scan and enrichment) are built against this section; a change to it is made
here first.

- **Location.** `index.sqlite3` and the vector files live in the collection
  directory (`FileStore::directory()`), beside the existing owner header and
  gates, which stay. A directory with `current.sqlite3` and no
  `index.sqlite3` holds an old index: it is not read and is rebuilt through
  the existing full-rebuild owner (`rebuild_obsolete_index`).
- **meta keys** (besides the engine's own), written through `Batch::meta` in
  the batch's transaction and read with `IndexReader::meta`; a batch may not
  write an engine key. Integers in the digests below are 8-byte big-endian:
  - `scope`: canonical JSON of `CurrentScope` (root, collection, incarnation).
  - `collection_state`: canonical JSON of `CollectionState`, rewritten by the
    writer in the same transaction whenever configuration or counts change.
    It must round-trip byte-exact (Kernel hashes the configuration).
  - `lexical_commit`: 32 bytes, the `framed_digest(b"airk-index/lexical/1",
    [incarnation, sequence])` of the publication that last changed lexical
    rows. Readers report it as `CurrentHead::lexical_commit` and as every
    lexical candidate's `manifest_digest`.
- **Head.** A reader synthesizes `CurrentHead { version: 2, scope, sequence,
  artifact_root: framed_digest(b"airk-index/root/1", [incarnation,
  sequence]), lexical_sequence: sequence, lexical_commit, graph_head }`, where
  `graph_head` is `GraphHead::empty` over a graph scope equal to the index
  scope (graph instance = incarnation, specification = the model pipeline
  digest or `current-lexical-only/1`, record bytes as today), with
  `live_nodes` set to the committed vector rows still referenced by units.
  `CurrentHead::validate` is relaxed so this passes; the token digest becomes
  `framed_digest(b"current-index-head/3", [incarnation, sequence, format])`.
- **files.**
  - `record`: the exact bytes of today's `CapturedInput` (compact `Artifact`
    with `retained` set and `postings_version`).
  - `metadata`: `serde_json` bytes of the `InventoryFile`.
  - `payload`: `retained.object` (the payload digest).
  - `source_hash`: `content_hash`.
  - `language`: `artifact.language`.
- **payloads.** The JSON `ExtractionPayload` bytes that today form the
  "artifacts" object, keyed by the same digest. No source copy is stored.
  The source bytes of a file whose `extraction_method` is `utf8` are the
  payload's `text`. For other files the source is not retained (Q5):
  `read_retained_source` is unavailable, and `verify_retained_source`
  checks only that the stored record's hash matches `files.source_hash`.
- **chunks.** One row per chunk of the artifact rebuilt with
  `airk_core::binding::bind_payload`, in order. `stable_id` is
  `lexical::stable_id(path, ordinal)`. `citation` is the `serde_json` bytes
  of the `Citation` that lexical search returns today. `terms` is today's
  encoding: `airk_core::lexical::terms(format!("{path} {}", chunk.text))`
  mapped through `lexical::token` and joined with spaces. A lexical query
  maps its terms through the same `token`.
- **selectors.** Exactly the posting selectors of `postings::selectors`
  except `Files` and `Language` (which come from `files`): fact name, fact
  kind, edge source and edge target, with the terminal-call rule for
  `postings_version == 1`. `terminal_call_postings_complete` is true.
  The terminal-call rule (`airk_core::code::terminal_call_name`) ignores one
  trailing balanced generic argument list since 26 November 2026 (user
  decision): `services.AddScoped<IFoo, Foo>` and `iter.collect::<Vec<_>>`
  select `AddScoped` and `collect`. Other targets keep their names. The rule
  is applied when a file's rows are written and when a query matches loaded
  facts, so files written before the change keep their earlier selectors and
  are not found by such a name until re-extracted; `airk index --full` (or
  the adapter `detail-3` re-extraction) rewrites every file's rows. No column,
  record or format changed.
- **handles.** `Artifact`: the 16 bytes of `InventoryFile.state.artifact_id`.
  `Unit`: the canonical JSON of each continuity key in
  `InventoryFile.continuity`.
- **resources.** The same keys as today's resource map (`semantic-work`,
  `semantic-policy`, `scan-work`, `analysis`, `legacy-adoption`,
  `source-controls/1`, and so on), body = the bytes today's resource object
  holds. `embedding-cache` is not written. A source measurement for usage
  is the resource `source-measurement/<path>`; when that key exceeds the
  engine's 256-byte key bound it is `source-measurement/#<digest>` with the
  digest `framed_digest(b"airk-index/source-measurement/1", [path])`
  (`plain_writer::source_measurement_key`).
- **changes.** None. The index keeps no change history (format 2).
- **Private projections and integrity.** `private_query_eligible` is false; every
  projection is `None`; lexical seals, Merkle proofs, grants, the journal and
  object reclamation have no counterpart. Verify completes for the selected
  revision after auditing retained inputs and checking SQLite integrity,
  contentless FTS5 integrity, the file and index row relationships, and the
  configured vector file header and committed extent. Retired projections
  still report missing coverage. The flat vector format has no data checksum.
  A fresh native worker observes a checked plain publication in strict mode.
  It uses ordinary Verify and creates no private owner session. Existing
  private owner receipts retain their original custody and recovery checks.


## Private missing-row repair proof

A Store unit test can restore one completely absent FTS row in a detached
index. It refuses Current collection metadata, where the Current writer
owns the scope and lexical commit. The fixture uses one bounded raw UTF-8
source payload as its sole chunk. Current collections store extraction JSON
under a separate digest. The writer checks the committed sequence,
source digest against the actual retained bytes, path, chunk ordinal, stable
identity and citation. The supplied posting must equal the canonical terms
recomputed from the retained source.

A scoped writer connection uses a zero SQLite busy timeout and the normal
FULL synchronous mode. The immediate transaction acquires the write lock
without waiting. Exact-path unranked MATCH uses the shared reader query for
the omitted posting, a neighboring positive and a no-match control. All
three are checked before and after insertion. The writer checks cancellation
and the deadline before commit, then publishes only the restored posting and
the next Store sequence. Existing readers keep their snapshots. The proof
does not bound SQLite sync latency or exercise service diagnosis, admission,
Current publication authority, or request replay.

## Restricted Current lexical repair

The Current owner can restore one completely absent FTS row through a
crate-private transaction. A permit captured under the checked collection
writer binds the native directory, Current token, scope, applied collection
state, old lexical commit and saved-settings digest. Capture uses a zero-wait
read transaction. It limits the scope and state to 256 KiB each and requires
an exact 32-byte lexical commit. The writer rechecks saved settings under the
same native lock. The repair transaction checks committed sequence and exact
scope, state and old lexical commit before binding any candidate chunk.

The Current witness binds the retained extraction JSON digest separately from
the original source hash. The transaction limits payload and compact record
reads to 32 KiB, checks retained JSON bytes against their digest, and uses the
Current reader's extraction binding and the ordinary writer's chunk mapping.
It admits UTF-8 source only and hashes the retained original source bytes.
The chunk ordinal, stable identity, citation and canonical terms must agree
with the proposal.

The same three lexical witnesses run against the ordinary Store query before
and after insertion. The repair opens its own zero-wait SQLite writer without
the normal writer's vector retirement step. SQLite progress checks use the
repair deadline. Cancellation is rechecked at transaction boundaries and
before commit. Full synchronous durability still applies. A successful
transaction advances the Store sequence and writes the Current lexical commit
calculated for that sequence. Earlier readers retain their snapshots and the
existing vector generation remains readable. Foreground time guarantees
require separate qualification because SQLite sync latency is not bounded here.

## Not yet

Compaction of dead vector rows; the free-space and size-cap check (D8) is
the caller's. Tests: `index::tests`, including rollback of a failed batch,
snapshot isolation, payload reclamation, stale vector planning, leftover
rows, format refusal and caller meta. The current types' writer is
`current::plain_writer`; its end-to-end tests are
`airk-kernel/tests/plain_writer.rs`.

## Decision, 29 November 2026: no change history (format 2)

With the user's approval of
[back-to-rust.md step 7.5](../../../../docs/history/campaigns/arbiter/back-to-rust.md#retiring-retained-change-history-75):

- The `changes` table, `IndexReader::changes_since`, the writer's change log
  and the 4,096-sequence change limit are removed. `USER_VERSION` becomes 2.
  A database with `user_version` 1 is `IncompatibleIndex` and is rebuilt
  through `rebuild_obsolete_index` (decision D6). Installations through 1.9.0
  start with an empty catalog, so no user index carries over.
- `files.changed_sequence` stays. It records the publication that last
  changed a row, which is current state, not history.
- `source_hash`, `stat_size`, `stat_modified_ns` and `stat_file_id` are the
  inputs of the kernel's freshness check (agent decision A15). A stat refresh
  still does not publish.
