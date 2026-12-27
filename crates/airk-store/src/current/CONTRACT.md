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

Before an explicit rebuild, the collection owner can restore an empty
selection if the old slot is missing or the selection manifest is provably
damaged. A missing manifest is damage when retained slots exist without an
initial-slot receipt. The Store rechecks that diagnosis under the replacement
and manifest locks. It copies the settings from the slot named by the
inspection only if their digest matches. If those files cannot prove the
settings, registry-reconstructed settings must match the same digest.
If neither source matches, the Store leaves the old selection and slots in
place. The initial-slot receipt names the new slot only after the verified
settings have been written durably. The same job can finish that handoff or
redo an unlisted incomplete copy when it contains only prefixes of those
settings. The empty selection preserves the retirement list. Previously
listed slots remain eligible for retirement. After a successful rebuild, an
unlisted slot can be recorded only after its database proves ownership and
a complete inventory recognizes every entry. This admission reserves places
for later rebuilds.

Retirement of a listed slot checks the exact directory and its ownership
before removing files. A matching owner header can prove a copy whose
database is missing, damaged, or an older AIRX schema. A newer or foreign
schema still requires separate proof. Cleanup inventories after opening the
database so SQLite sidecars are included, and retains its proof until the
other files, directories and grants are gone. The retirement receipt stays through
the final directory removal. Background maintenance skips blocked slots and
uses the remaining deletion allowance for the current index. Rebuild capacity
can release a place occupied by permanently unmanaged contents and preserve
those files. Reviewed cleanup reports the exact blocked slot and keeps its
receipt so the same cleanup can resume.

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

A full scan describes each source root it examined with up to five resources,
written in the same transaction as the publication they belong to:

| Key | Body |
| --- | --- |
| `repository-boundaries/<source root ID>` | Canonical JSON of `airk_core::repository_boundaries::SourceBoundaries` |
| `omitted-files/<source root ID>` | Canonical JSON of `airk_core::omitted_files::OmittedFiles` |
| `in-use-files/<source root ID>` | Canonical JSON of `airk_core::in_use_files::InUseFiles` (written only when at least one file in that root was held in use) |
| `skipped-links/<source root ID>` | Canonical JSON of `airk_core::skipped_links::SkippedLinks` (written only when at least one symbolic link or Windows junction in that root was skipped; each listed entry may carry an optional private `indexed_target` root-relative path when proven in memory to point to an indexed file or folder with indexed files inside the same root, omitted in every case of doubt and never sent in any reply, error, or log) |
| `generated-files/<source root ID>` | Canonical JSON of `airk_core::generated_files::JudgedFiles`: what the scan left out of that root as generated files, or only suggests (written only when there is something to report) |

- **Missing resource:** for `repository-boundaries/` and `omitted-files/`, a
  missing resource means the root was never examined and is not an empty result.
  For `in-use-files/`, `skipped-links/` and `generated-files/`, absence means
  zero items (the resource is deleted when none remain); readers also ignore any `in-use-files/`
  resource when `Reconciliation.in_use_files == 0`.
- **Reached bound:** the value itself says so, with a gap or `unlocalized` for
  boundaries, and with more files than paths for omitted files.
  For `generated-files/`, the totals are always complete, and `total_folders`
  is higher than the number of `folders` if not all of them fit into 1,024
  folders and 256 KiB of paths.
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
  Two readers of a single root differ. `in_use_files_in` and `skipped_links_in`
  still return the older list, and `examinations_are_older` says that it is one.
  An evidence reply then checks each entry against the present exclusions and
  reports the gap without a number until the next complete scan. Of the links
  in such a list, only one that is known to point to a file (kind `file`, which
  only Windows records) counts as covered, if that file is still admitted.
  Whether a folder still has indexed files is not known then. A list whose
  record cannot be read stays unused there too.
- **Generated files only report.** `left_out_by` is the digest of the setting
  that the scan left the files out with. It is absent for a suggestion, whose
  files are in the index. `CurrentRead::generated_files` returns an older result
  as well, and its reader compares that digest and `examinations_are_older`
  before it shows a number. No scan reads the resource, except to compare its
  bytes before it writes. An index of an earlier version has none until its next
  complete scan, and that is no error.
  `PlainRead::stored_examinations` returns the raw bodies for the next scan to
  compare, damaged ones included.
- **Old journal store.** `resources::prepare` of the journal writer still
  accepts only the fixed `KEYS`. Nothing outside store tests writes through it.

Tests: `source_examinations_belong_to_the_pinned_publication`,
`a_roster_holds_its_path_bound_exactly_and_not_one_byte_more`,
`only_a_complete_check_changes_source_examinations`,
`a_stored_examination_is_not_read_for_other_sources`,
`the_result_for_generated_files_is_written_kept_and_removed_with_its_scan` and
`a_complete_scan_writes_only_what_differs_and_deletes_what_is_gone`.

### Caller-bounded retained original bytes

An admitted current reader can cap the original UTF-8 source load before
opening its retained object. The bounded path uses the same authenticated
object decoder, source hash, length checks, and scope admission as the
existing original-source read. The default exposes the same maximum as
before. The bound does not grant live source access or change on-disk
representations.

### Per-file `older_extractor` mark (`ArtifactRef.older_extractor`)

When a folder's scan starts on content produced by an older extractor version
and keeps a previously indexed file because another program held it in use,
that file's stored `ArtifactRef` sets `older_extractor: true` while the folder
itself marks `produced` for the current extractor. The field is omitted on
serialization whenever `false`, so ordinary files (and all indexes across
1.10.0–1.10.3, which share `EXTRACTOR_VERSION = "native-facts/11"`) keep
byte-identical `files.record` rows. A file carrying `older_extractor: true`
is never left unopened, is never reused for its own path or for copies under
other paths, and is freshly extracted (clearing the mark) on the first pass
that can read it even if its bytes are unchanged.
