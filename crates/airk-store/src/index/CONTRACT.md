# Plain index store (`airk-index/2`)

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
- **Format check.** The application id is AIRX, the SQLite user version is 3
  and the format marker is `airk-index/2`. A different format returns
  `IncompatibleIndex` before reading publication data. `create` never
  overwrites a database. Decision 176 requires a fresh rebuild.- **Opaque records.** The file record, metadata, citations
  and resources are the caller's bytes, returned unchanged.

## Files

| File | Holds |
|---|---|
| `index.sqlite3` | `meta`, `files`, `payloads`, `chunks`, `fts` (contentless FTS5), `selectors`, `handles`, `resources` |

`meta` holds `format` and `sequence`. The retrieval engine is
`fts5/airk-index-2/lexical/source-context-1/detail-projection-2`.
The engine writes SQLite index objects only.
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
### Store module dependency

The `current` owner calls the plain `index` reader and writer. In the other
direction, the index writer checks the current publication scope, lexical
commit and exact repair witness within its SQLite transaction. The checked
current types and private-integrity error are shared within Store.The boundary baseline includes `index` in the existing
Store cycle for these transaction-bound checks.

## Limits

Payload 64 MiB raw; file record 256 KiB; metadata 16 MiB;
resource 64 MiB, path 8 KiB, 8,192 chunks, 65,536 selectors,
pages of at most 4,096 paths; at most 10,000 lexical hits.

## Mapping of the current index (integration contract, 24 November 2026)

How the existing Store types map onto the engine. The reader side
(`CurrentRead` and its callers) and the writer side (`CurrentUpdater`, the
scan) are built against this section; a change to it is made
here first.

- **Location.** `index.sqlite3` lives in the collection
  directory (`FileStore::directory()`), beside the existing owner header and
  gates, which stay. A directory with `current.sqlite3` and no
  `index.sqlite3` holds an old index: it is not read and is rebuilt through
  the existing full-rebuild owner (`rebuild_obsolete_index`).
- **meta keys** (besides the engine's own), written through `Batch::meta` in
  the batch's transaction and read with `IndexReader::meta`; a batch may not
  write an engine key. Integers in the digests below are 8-byte big-endian:
  - `scope`: canonical JSON of `CurrentScope` (root, collection, incarnation).
  - `collection_state`: canonical JSON with version `airk.index.collection/3`.
    It contains applied extraction, root, retention and source-policy
    configuration plus index counts. The writer updates it atomically with
    the changed evidence. The lexical format stores no model selections or
    vector counts and must round-trip byte-exact.
  - `lexical_commit`: 32 bytes, the `framed_digest(b"airk-index/lexical/1",
    [incarnation, sequence])` of the publication that last changed lexical
    rows. Readers report it as `CurrentHead::lexical_commit` and as every
    lexical candidate's `manifest_digest`.
  - `reconciliation`: canonical JSON of `index_freshness::Reconciliation`,
    version 1, at most 1 KiB: the publication token, the digest of the
    configured roots and source policy (`sources`), the digest of the scanned
    root directories' native identities (`roots`), how the folder was watched
    when the job was dispatched (`watch`: mode, configuration epoch and the
    watcher's report, if it had one), the job and attempt that ran it
    (`refresh`), and when the scan started and completed. Only a complete scan of every root
    writes it. `roots`, `watch` and `refresh` are absent where the system, the
    service or the caller supplied none. `PlainWriter::publish_reconciled`
    commits the record in the final batch's transaction.
    `PlainWriter::record_reconciliation` replaces it through
    `IndexWriter::annotate` after a scan that changed nothing: the sequence,
    the token and every continuation stay as they are, and an open reader
    keeps the value of its snapshot. An ordinary batch leaves the key alone, so
    a later publication does not match the token it names. A missing key means
    that no full scan has completed. Like the other keys, it goes when the
    index is rebuilt. A reader checks the stored type and length before it
    loads the value, and refuses a record that is larger, of another version
    or not canonical.
- **Stage.** `IndexStage` assembles one publication from several batches in one
  open write transaction. Readers on other connections keep the previous
  publication; `IndexStage::reader` includes the staged rows. `commit` makes all
  of them visible with one sequence step. Dropping the stage or a crash leaves
  the previous publication as it was. Uncommitted pages spill to the WAL file,
  which holds at most one copy of each changed page plus the batches' own
  rewrites of spilled pages. SQLite cannot checkpoint those pages before the
  commit. `journal_size_limit` asks SQLite to keep no more than 64 MiB of the
  file once it can reset the log. That is a target, not a limit: a reader that
  still holds an older snapshot prevents the reset, and the file then keeps its
  size.
- **Head.** A reader synthesizes `CurrentHead { version: 2, scope, sequence,
  artifact_root: framed_digest(b"airk-index/root/1", [incarnation,
  sequence]), lexical_sequence: sequence, lexical_commit, graph_head }`, where
  `graph_head` is `GraphHead::empty` over a graph scope equal to the index
  scope, with the incarnation as its graph instance and the constant
  `current-lexical-only/1` specification. The graph contains zero nodes.
  The token digest becomes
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
- **resources.** The writer keeps scan, retained evidence, analysis and source
  control resources in SQLite. A source measurement for usageA source measurement for usage
  is the resource `source-measurement/<path>`; when that key exceeds the
  engine's 256-byte key bound it is `source-measurement/#<digest>` with the
  digest `framed_digest(b"airk-index/source-measurement/1", [path])`
  (`plain_writer::source_measurement_key`).
- **changes.** None. The index keeps no change history (format 2).
- **Private projections and integrity.** `private_query_eligible` is false; every
  projection is `None`; lexical seals, Merkle proofs, grants, the journal and
  object reclamation have no counterpart. Verify completes for the selected
  revision after auditing retained inputs and checking SQLite integrity,
  contentless FTS5 integrity and the file and index row relationships.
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
and after insertion. The repair opens its own zero-wait SQLite writer for this operation. SQLite progress checks use the
repair deadline. Cancellation is rechecked at transaction boundaries and
before commit. Full synchronous durability still applies. A successful
transaction advances the Store sequence and writes the Current lexical commit
calculated for that sequence. Earlier readers retain their snapshots. Foreground time guarantees
require separate qualification because SQLite sync latency is not bounded here.

## Validation

The caller enforces free space and index size limits. Index tests cover
transaction rollback, snapshot isolation, payload reclamation, format
refusal and caller metadata. Kernel exercises the writer end to end in
`airk-kernel/tests/plain_writer.rs`.