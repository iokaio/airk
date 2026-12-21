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
- **Format check.** The application id is AIRX, the SQLite user version is 4
  and the format marker is `airk-index/2`. Version 4 (Decision 186, T06d)
  added `files.stat_changed_ns`, `files.stat_rules` and the `refusals`
  table; an index of version 3 is incompatible, with no migration: ordinary
  indexing refuses it, and only an explicit rebuild removes it after a
  positive check that it is an owned AIRX index of version 3
  (`schema::is_previous_version`) whose stored `meta.scope` equals the
  directory owner's scope (`schema::previous_version_meta`). A different format returns
  `IncompatibleIndex` before reading publication data. `create` never
  overwrites a database. Decision 176 requires a fresh rebuild.- **Opaque records.** The file record, metadata, citations
  and resources are the caller's bytes, returned unchanged.

## Files

| File | Holds |
|---|---|
| `index.sqlite3` | `meta`, `files`, `payloads`, `chunks`, `fts` (contentless FTS5), `selectors`, `handles`, `resources`, `refusals` |

`meta` holds `format` and `sequence`. The retrieval engine is
`fts5/airk-index-2/lexical/source-context-1/detail-projection-2`.
The engine writes SQLite index objects only.
## Publication rules

- `apply(Batch)`: paths strictly increasing and valid. Every changed path's
  rows are removed first, then upserts inserted, so a handle or payload can
  move to an earlier path in one batch. A payload no file references is
  deleted. The sequence rises by one when files or resources change; file
  values (`Batch::stats`) and refusals (`Batch::refusals`) alone do not
  publish. Both are written after the batch's file rows, in its transaction,
  by sorted unique path, and only where they differ from the stored row: a
  value of `None` clears a file's values, a refusal of `Some` is stored and one
  of `None` is forgotten. The table may then hold at most 1,000,000 rows, or
  the transaction fails.
- `IndexWriter::record(expected, &Recorded)`: one immediate transaction that
  checks the sequence is still `expected`, then writes file values, refusals
  and caller meta keys without publishing, with the same rules as a batch. It
  replaced `annotate`. A failure in either leaves the stored values and
  refusals as they were.
- Lexical: chunk terms are the caller's normalized, prefixed terms. A query
  matches chunks containing every term; `ranked` orders by BM25 (lower is
  better), then indexed path, source chunk order and stable id. Unranked
  reads order by stable id. Ties are resolved before the result limit.
- Reads for a selection (`IndexReader::{each_file, walk, file_units,
  units_holding, unit}`): the files with their language, those of one lookup
  below a prefix in path order, the chunks of one file, the chunks that hold
  every query term and one chunk with its location. `walk` collects and counts
  nothing, so a caller passes over a file it may not use without spending a
  bound on it, and ends at the one that fills its own. A chunk's length
  is the number of its distinct stored terms, which FTS5 keeps per row. A query
  has at most 256 terms (`airk_core::lexical::MAX_QUERY_TERMS`). `IndexReader::interruptible` asks
  the caller every 4,096 database steps whether to stop, so one long statement
  also ends at the caller's deadline. `current/lexical/selected.rs` counts and
  bounds with these only the chunks that the caller's rule admits, and
  `CurrentRead::walk_paths` visits only the files that the reader admits.
- Names of a selection (`IndexReader::{carries, carriers}`): whether one file
  has a name, and the files that have it. `CurrentRead::visit_named` gives
  the selected ones. Up to 4,096 selected files are asked one by one, and no other
  file is looked at. A larger selection reads the files that have the name, and
  after as many of them as it has files it asks one by one too.
  `CurrentRead::named_elsewhere` looks at a few files outside the selection, for
  the one question whether a name has one place there.
### Store module dependency

The `current` owner calls the plain `index` reader and writer. In the other
direction, the index writer checks the current publication scope, lexical
commit and exact repair witness within its SQLite transaction. The checked
current types and private-integrity error are shared within Store.The boundary baseline includes `index` in the existing
Store cycle for these transaction-bound checks.

## Limits

Payload 64 MiB raw; file record 256 KiB; metadata 16 MiB;
resource 64 MiB, path 8 KiB, 8,192 chunks, 65,536 selectors,
pages of at most 4,096 paths; at most 10,000 lexical hits; file identity 64
bytes; 1,000,000 refusals, each with a cause of 32 bytes and a reason of 1 KiB.
`FileStat::stored_bytes` and `Refusal::stored_bytes` give what one row of file
values or one refusal adds, so a caller can charge them to its size checks.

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
    service or the caller supplied none. `PlainWriter::publish_final`
    commits the record in the final batch's transaction.
    `PlainWriter::record_reconciliation` replaces it through
    `IndexWriter::record` after a scan that changed nothing: the sequence,
    the token and every continuation stay as they are, and an open reader
    keeps the value of its snapshot. An ordinary batch leaves the key alone, so
    a later publication does not match the token it names. A missing key means
    that no full scan has completed. Like the other keys, it goes when the
    index is rebuilt. A reader checks the stored type and length before it
    loads the value, and refuses a record that is larger, of another version
    or not canonical.
  - `file_checks`: canonical JSON of `current::file_checks::FileChecks`,
    version 1, at most 512 bytes: `inputs`, the digest of every input of an
    entry other than the file's bytes (`airk_ingest::file_checks::inputs_digest`);
    `full_read_unix_ms`, when the last scan that opened every eligible file
    started; and `due_unix_ms`, when an automatic check first found the daily
    full read due. The last two are absent when unknown. Only a complete scan
    of a service collection writes it, in the same transaction as the file
    values and refusals it took (`PlainStage::publish`,
    `PlainWriter::publish_final` or `record_reconciliation`). A reader refuses
    a record that is larger, of another version or not canonical; the kernel
    then reads every file. `checked_unix_ms` is the start of the last complete
    check, which the kernel compares with the start it saw in this process.
  - `producer`: the extractor version that produced every stored file, at
    most 256 bytes. A scan that started from that extractor's files writes it
    with every batch; any other writes it only with the final batch of a
    complete scan. While it differs from the running extractor, the kernel
    reuses no stored entry.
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
  - `stat_size`, `stat_modified_ns`, `stat_changed_ns`, `stat_file_id`,
    `stat_rules`: the file values that a file check kept (Decision 186) and
    the SHA-256 of the ignore controls that applied to the file, all present
    or all absent. Times are nanoseconds since the Unix epoch; `stat_file_id` is 1 to
    64 bytes, 24 today: the volume or device number (8 bytes) and the file
    ID or inode (16 bytes), big-endian. A row is inserted without values;
    `Batch::stats` sets or clears them. `IndexReader::file_stats` lists the
    complete ones.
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
- **refusals.** One row per file without an entry that indexing opened and
  refused for its format: `path`, `cause` (`format` today, at most 32 bytes),
  `reason` (at most 1 KiB), the same four values and `stat_rules`, all
  required. Only a complete scan writes it, row by row. A budget refusal, a
  content or parser failure, a refusal by name, size or path length, and a
  read error are never stored. `IndexReader::refusals`
  reads at most 1,000,000 rows and refuses a larger or invalid table.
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
three are checked before and after insertion. The writer asks the caller's
checkpoint before commit, then publishes only the restored posting and the
next Store sequence. Existing readers keep their snapshots. The proof does not
bound SQLite sync latency or exercise service diagnosis, admission, Current
publication authority, or request replay.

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
and after insertion. The repair opens its own zero-wait SQLite writer for this operation. It has no time limit of its own.
The caller's checkpoint is asked at transaction boundaries and before commit,
and its error is returned unchanged. Full synchronous durability still applies. A successful
transaction advances the Store sequence and writes the Current lexical commit
calculated for that sequence. Earlier readers retain their snapshots. Foreground time guarantees
require separate qualification because SQLite sync latency is not bounded here.

## Validation

The caller enforces free space and index size limits. Index tests cover
transaction rollback, snapshot isolation, payload reclamation, format
refusal and caller metadata. Kernel exercises the writer end to end in
`airk-kernel/tests/plain_writer.rs`.