# Current source admission and public catalog projection

Owner: Store. Live source admission excludes reserved `.airk` roots independently
of whether a permanent source policy is present. Persisted source definitions,
schema identities and digest inputs are unchanged.

Before exposing a current reader, authenticate and freeze its published primary
root and alias map. Reserved primary or alias roots refuse the whole reader,
including status/count metadata. Candidate checks use that immutable map without
SQL reentry. Ordinary published aliases retain their previous behavior.

Public typed catalog pages/details refuse historical reserved source/backing
roots and retained agent-edit backing data. Internal `item`/`optional_item`
readers remain available to native mutation and recovery. Refusal preserves the
stored rows; it does not sanitize, rewrite or fabricate an empty public result.

Regressions cover new admission, historical primary/alias publication, direct
candidates, public page/detail and the service's actual catalog listing caller.
Ordinary `.airk/data` backing assets remain supported. Windows passes do not
qualify Unix native aliases or other platform transports.

## Restrictive source policy publication

The policy owner saves the deny before applying its removal publication.
Ordinary edits may publish alongside an older read snapshot. A restrictive
source-policy publication must obtain the existing exclusive reader gate
while it holds the writer. A service operation holds the replacement lease
while it selects the active slot and takes that slot's writer. It releases
its shared selection before requesting the exclusive reader gate. A retained
snapshot returns typed reader contention and the durable deny stays pending.
Recovery and receipt replay
also exclude older readers before confirming success. Policy cleanup
reports use the same content-free maintenance outcome and private
diagnostic sink as ordinary index cleanup. Status and receipt lookups project
retained cleanup errors as `current_object_cleanup_failed` and send the
original detail to the bound private sink. Reading a capsule or registry
receipt preserves its stored bytes.

## Collection-local models in the plain index

A plain publication owns its local model objects by digest under
`objects/models`. The existing writer and exclusive reader gate cover a
model replacement from vector setup through publication and the bounded
model-object sweep. An active reader holding the prior publication
prevents this replacement. The sweep uses the committed configuration to
preserve referenced assets and omits shared models. Explicit maintenance
defers while a reader is pinned. Publication remains committed if the
post-commit sweep fails. Serializable reports use the stable code
`current_object_cleanup_failed`. The bound owner-private diagnostic log
receives the raw cause, including any managed path.

## Plain batch storage admission

Before applying a plain index batch, the writer charges its estimated growth
to the collection's logical quota grant. The estimate includes compressed
extractions, prepared file and chunk rows, publication resources, metadata,
and scan observations. The writer reuses the supplied grant or reserves the
estimate from the same managed root and collection. It also checks the
independent volume-space and plain index-size limits. Admission uses estimated
growth before SQLite writes, with page and WAL sizes measured separately.

An atomic refresh carries the estimated growth that is still absent from the
WAL inventory into admission for the next batch. The newest grant remains live
through commit or rollback. A batch that exceeds its grant returns typed quota
pressure without applying the batch. Progressive scans retain earlier commits
and a failed explicit refresh retains the previous publication and check.

## Retired runtime markers

Plain bootstrap publishes atomically. A predecessor bootstrap recipe or SQLite
sidecar is an incompatible-format state that requires reset. Service recovery
and diagnostics classify those entries by presence. They leave the entries
and any committed plain database intact.

## Plain-owner administrative observation

Native integrity admission and recovery recognize a plain selection
before choosing a database reader. They preserve the existing strict-read
boundary when the private native capability is unavailable.

## Graph update proof-cache bound (22 November 2026)

The update-local base-proof cache in `graph.rs` is bounded only by its
existing 8 MiB of authenticated record and proof payload, about 2,900 proofs
of 384-dimension records. The former 256-entry cap is removed. Dirty
afterimages still take precedence, recovery still opens a fresh cache, and
no persisted byte changes. The test in `graph/tests.rs` fails with the
256-entry cap restored. This is an evaluation indexer fix, not yet adopted
for the product.

The private evaluation search switch also reads through
`lexical::ranked::lexical_search_ranked_any`. It reads FTS5 doclists and
authenticated document rows only, writes nothing and adds no index state.
Product search never calls it (see the Kernel `current/search/CONTRACT.md`).

## Reader open and WAL-index recovery (23 November 2026)

Opening a `CurrentRead` snapshot sets `busy_timeout(0)` before reading the
plain SQLite format or sequence. Ordinary BUSY and LOCKED errors return
`CurrentReadContention` (`publication_busy`, `repeat_same_request`). The one
exception is `SQLITE_BUSY_RECOVERY` (extended code 261): another connection
is rebuilding the WAL index from the bounded WAL, which holds no
publication. The open is then repeated every 5 ms for at most 500 ms, and
after that the last error is returned as before. No snapshot exists before
the open returns, so no caller work is repeated. Ordinary BUSY, LOCKED,
`SQLITE_BUSY_SNAPSHOT`, corruption and I/O errors never wait. The wait
ignores the caller's deadline; it is bounded by its own 500 ms.
Service work under `admission::with_work_admission` keeps its own repeat
around this open. The polling policy is exercised with an injected clock in
`database/recovery_tests.rs`.

Checked path lookup checks the request before opening each page, before
examining each path, and before returning the result. The final check also
confirms the reader and its scope are still live.

## Source policy fence: not frozen versus reserved (23 November 2026)

`CurrentRead::require_source_policy_live` (change-log entry 67) keeps two
cases apart. A reader whose source roots are not frozen yet is the existing
typed `SourcePolicyReadUnavailable` (`source_policy_unavailable`), as
`attach_source_policy` already reported it. A frozen projection with a
reserved primary or alias root is still `ScopeReadRefused`
(`scoped_read_unavailable`). Before, both were the refusal. Test:
`read::scope_tests::unfrozen_sources_are_policy_unavailable_and_reserved_roots_refuse`.

## Source examinations

A full scan describes each source root it examined with two resources, written
in the same transaction as the publication they belong to:

| Key | Body |
| --- | --- |
| `repository-boundaries/<source root ID>` | Canonical JSON of `airk_core::repository_boundaries::SourceBoundaries` |
| `omitted-files/<source root ID>` | Canonical JSON of `airk_core::omitted_files::OmittedFiles` |

- **Missing resource:** the root was never examined. It is not an empty result.
- **Reached bound:** the value itself says so, with a gap or `unlocalized` for
  boundaries, and with more files than paths for omitted files.
- **Body that does not decode, or is not canonical:** an error, never an empty
  result.
- **Whole value:** checked before it is stored and again when it is read. One path
  is a repository or a gap and never both, and all paths together hold at most
  `MAX_BOUNDARY_PATH_BYTES`. Each sampled path is in its extension's named row if
  that row exists. The unnamed row holds paths without a usable extension and, when
  all 64 named rows are occupied, paths whose extensions have no named row. No path
  occurs in two rows.

`CurrentRead::source_boundaries` and `CurrentRead::omitted_files` read the
publication that the caller pinned. They return every examined root and apply
no selection, so a caller checks its own authority before it shows a path.
`source_examination.rs` owns the keys and the encoding.

- **Writer.** Only a publication that records a complete reconciliation, in
  the same transaction, writes or deletes a key of either family. The plain
  writer validates the key and the body and refuses both otherwise. A partial,
  path-scoped or failed scan therefore leaves the previous resources in place.
  Each publication is given its own bodies as values (`PlainResource`), so equal
  bodies of two roots, two folders or two attempts never depend on each other.
  `source_examination::changes` lists what a complete scan must write or delete
  so that exactly its examined roots remain, and nothing when they already do.
- **Readers.** A resource describes the sources of the reconciliation that
  wrote it. When the publication's roots or source policy differ from those of
  its stored reconciliation record, or that record cannot be read, every root
  reads as never examined, so that a path the new rules exclude is never shown.
  `PlainRead::stored_examinations` returns the raw bodies for the next scan to
  compare, damaged ones included.
- **Old journal store.** `resources::prepare` of the journal writer still
  accepts only the fixed `KEYS`. Nothing outside store tests writes through it.

Tests: `source_examinations_belong_to_the_pinned_publication`,
`a_roster_holds_its_path_bound_exactly_and_not_one_byte_more`,
`only_a_complete_check_changes_source_examinations`,
`a_stored_examination_is_not_read_for_other_sources` and
`a_complete_scan_writes_only_what_differs_and_deletes_what_is_gone`.

### Caller-bounded retained original bytes

An admitted current reader can cap the original UTF-8 source load before
opening its retained object. The bounded path uses the same authenticated
object decoder, source hash, length checks, and scope admission as the
existing original-source read. The default exposes the same maximum as
before. The bound does not grant live source access or change on-disk
representations.
