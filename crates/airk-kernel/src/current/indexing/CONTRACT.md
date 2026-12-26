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
reusing an artifact. For every other file that is opened, the protected scan
reader (`source_read::read_scan_source`) first reads at most 4,096 bytes
(`SCAN_PREFIX_BYTES`) for adapter selection using one no-follow handle, and
completes full before/after metadata, value, and reopen identity checks before
returning. Only the bytes actually read count toward `read_bytes`.

- If the selected adapter is an Office format (`docx`, `xlsx`, `pptx`), the
  reader verifies the remaining `read_bytes` budget covers the file's full size
  and reads the whole package. Office extraction keeps its file and parser
  budgets and reports malformed packages as extraction failures.
- If the selected adapter is not an Office format and the file exceeds the
  32 MiB text extraction limit (`documents::MAX_EXTRACTED`), the reader stops
  after the 4,096-byte prefix and refuses the file by length without reading
  further.
- If the selected adapter is not an Office format and the file is at most
  32 MiB, the reader checks UTF-8 validity and absence of NUL bytes in
  64 KiB steps (`SCAN_STEP_BYTES`), carrying incomplete trailing multi-byte
  UTF-8 sequences across step boundaries, and stops at the first NUL byte,
  invalid UTF-8 sequence, or incomplete sequence at EOF. Early stops return no
  partial bytes or content hash, report `"binary or non-UTF-8; extractor
  unavailable"` (`extraction_failed`), count the file as omitted, and record a
  `RefusalCause::Format` refusal when no selection ambiguity warning applies.

A failed text or composite analysis retains eligible UTF-8 under the existing lexical limits, with `partial-text-only` status and no structural facts. The index report's bounded selection diagnostics describe the fallback. Overview does not read structure from lexical-only files. The `office-facts/1` adapter
version covers worksheet table ranges, header rows and hidden columns, DOCX
row paragraph numbers, and the slide content that extraction leaves out. Every
detail level, Search Only included, keeps the `hidden_cells`, `unknown_cells` and
`unavailable_content` facts, because they qualify the indexed text. A formula that
repeats the text of a hidden header is not indexed at any level. An
index built by an earlier Office adapter extracts its Office files again. Service indexing observes
cancellation and drain through its existing owner checkpoints.

## Quota and progressive coverage

Capture admission reserves at most half of the available collection and root
quota, up to 32 GiB. A publication reserves separately and the plain writer
charges the prepared batch's estimated growth to that grant before writing.
A batch without sufficient quota returns typed storage pressure. An already
committed publication stays readable when the replacement cannot reserve or
charge enough capacity.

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

**Generated files** (Decision 201). `Kernel::source_rules` adds the default of the
index to the source policy, and every scan, count and status takes the two
together. A default that is there and cannot be read fails all of them with a
message that names the setting. It never counts as "only suggested".

- The stored configuration holds the digest of the setting, or nothing while the
  rule is only suggested, so an older index keeps its configuration. When only this
  digest differs, the next check reads every file, but unchanged files keep their
  stored output.
- A complete scan stores its result per source root with the lists above. A scan
  that ends early leaves the old one. No scan reads it.
- One new file can decide about a whole folder. So while the rule is on, a scan of
  named paths looks at the whole index.
- `Status.generated_files` and the same field of the status summary come from
  `GeneratedFilesStatus::of`: rule, state, the kept places (at most 64), complete
  totals and at most 16 places with at most 4,096 bytes of paths, with `truncated`
  if there are more. If the setting, the exclusions or the source folders
  changed since the scan, or the stored result cannot be read, it has
  `pending: true` and no number. An evidence read fails on such a damaged result,
  as for files in use.

Tests: `changes::tests::generated_files`.

## Automatic checks open only files that look changed (Decision 186)

`index_current_once` gives the scan stored file values only for an automatic
check: a service collection, no explicit refresh, no full or path-scoped
request, an unchanged configuration (roots, source policy, extractor version,
extraction policy, detail and retained profile), a readable `file_checks`
record, a continuous clock, an index whose stored output this extractor
produced (`producer`) and no daily full read due. The scan then leaves a
file unopened when its four values (size, modified time, change time, native
identity) are reliable and equal to the stored ones, and the ignore controls
of its directory are unchanged; the rule, the margin and the controls are in
the [source admission contract](../../../../airk-ingest/src/source_scope/CONTRACT.md#files-a-check-leaves-unopened-decision-186).
Every other scan of a service collection reads every eligible file and still
takes the values of each file it opens. A local collection takes none.

These read every eligible file: a refresh someone asked for, a rebuild, the
first index, a check after a configuration change, a check without a readable
record, the first check after the service started, a check after the clock
stepped, a check of an index another extractor produced, and one automatic
check a day.

- **Clock.** Stored values were kept against the wall clock. A check trusts
  them only if this process recorded the anchor (wall and monotonic clock, by
  store directory), the record's `checked_unix_ms` names that same anchor,
  and the wall clock has since run as far as the monotonic clock within 1 s
  either way (`continuous`). The anchor is the start of the last complete
  check that opened every file (`anchor`); a check that left any file
  unopened keeps the stored anchor, so a chain of such checks is measured
  from one start that read everything. After a restart, or a clock that
  stepped either way or has an unknown history, the check reads every file.
  The kernel's continuity check ends at the check's start, one reading of
  both clocks from the values the scan uses, and the scan measures its own
  from that same reading (`FileChecks::start`), so the two leave no gap.
  A clock set back during a check that left a file unopened fails the scan
  with `ClockStepped`: it publishes nothing past the batches already
  committed, writes no record and no reconciliation, and the index cannot
  read `current` from it. A clock set back during a check that opened every
  file keeps no values and no refusals and records no full read.
- **Startup delay.** After the service starts, a folder whose index has a
  `file_checks` record waits before its first automatic check for its own
  delay, below 2 minutes (`Schedule::startup_ms`,
  `framed_digest(b"airk/startup-check/1", [collection])` modulo 2 minutes),
  measured on the monotonic clock of the process. That check then reads
  every file. While it waits, `index_current_once` returns
  `StartupWait { ready_unix_ms }` before taking any lease, and the kernel
  scheduler and service enrichment treat it as the temporary capacity wait.
  The project worker leaves the job pending for that time
  (`ServiceRegistry::defer_startup_check`, a `startup_check` recovery row),
  charges no attempt or failure budget, records no failure, and freshness
  reads as pending. A refresh someone asked for, a full or path-scoped scan
  and a first index never wait. The one-hour recovery spread of a missed
  daily read is unchanged.
- **Daily full read.** Each folder has its own time of day (`Schedule::of`,
  `framed_digest(b"airk/full-read-time/1", [collection])` modulo one day), so
  folders do not read together. The full read is due when the last one
  (`full_read_unix_ms`) is older than the latest scheduled time. A check within
  15 minutes after that time reads every file. A check that finds the time
  missed by more, after the computer slept or the service stopped, stores when
  it noticed (`due_unix_ms`) and the first check at least the folder's recovery
  delay later (below one hour, from `airk/full-read-recovery/1`) reads every
  file. After that one read the next is at the next scheduled time. Each check
  decides from the stored record alone, so missed days never queue more than
  one read. A record without a full read, or a clock earlier than the last
  one, makes the read due at once.
- **Stored output of another extractor.** The index stores the extractor
  version that produced its files (`producer`). When it differs from the
  running extractor, the scan reuses no stored entry, by path or by prior
  content, takes no stored file values, and opens and extracts every file,
  automatic checks included. Only a scan that started from
  its own extractor's output writes the producer with each batch; any other
  writes it only with the final batch of a complete scan, so an interrupted
  progressive scan leaves the old producer and the next scan still reuses
  nothing. `native-facts/11` advances this identity for byte-order mark
  corrections in XML and related text extraction, including lexical retention
  after failed structured analysis. The next complete scan
  re-extracts earlier output from approved sources using the existing state
  format.
- **What a scan stores.** A complete scan stores, in the transaction of its
  final batch or of its unchanged record: the `file_checks` record, the values
  it kept for every file it opened (none where it kept none), and the refusals
  that differ from the stored ones. A refusal left standing stays; a refusal
  not seen again is forgotten. Unopened files keep their row and values. A
  path-scoped scan stores the values of the files it opened only under the
  stored inputs, and clears them otherwise; it writes no record and no
  refusals. Every write is charged to the index size and free-space checks.
  The worst-case growth of what a scan writes about files
  (`ObservedFiles::growth`) is charged to the store quota before the write,
  on both the final publication and the unchanged record; a refusal leaves
  the previous token, reconciliation and refusals as they were. A record that
  cannot be read counts as absent.
- **Held files with a stored format refusal.** Every service scan passes the
  stored refusals under the current `inputs` separately (`held_refusals`), so
  full reads (explicit refresh, first check after restart, daily full read)
  still open every readable file while recognizing files that another program
  holds open (`SourceFileInUse`). A held file without an indexed entry keeps
  its stored `Format` refusal and stays left out only if its size and modified
  time still equal the stored values, or if its extension is in
  `KNOWN_BINARY_EXTENSIONS` (for example `.sqlite`). Otherwise it is reported
  as in use and its stored refusal is dropped.
- **A rebuild with files in use** is refused with `source_file_in_use` if one of
  them has readable content in the present index (`PlainRead::holds_content`), or
  if that index cannot tell, for example because it is locked. Only the held
  files are read for this. An index whose scope or state is damaged, one with an
  interrupted rebuild, one of another format, and a file whose stored record or
  content is damaged have nothing to keep. The index is then replaced, and the
  file is reported as not indexed yet. Test:
  `a_damaged_index_rebuilds_while_one_of_its_files_is_in_use`.
- **Freshness.** The reconciliation record of a check that left files unopened
  says what it says after any complete scan: the check accounts for what was
  saved before it began. An unopened file proves that, because its stored
  values were taken at least three seconds after its last change, so any
  later save gives it a newer time, or a new identity if it was replaced.

Tests: `airk-ingest` `file_checks/tests.rs` (the scan with injected values and
clocks), the kernel's `current/file_checks/tests.rs` (the schedule over days,
continuity, the anchor, the startup delay and the stored record),
`current/indexing/file_check_tests.rs` (whole checks through
`index_current_once` with injected file values and clocks: a clock set back
after a skip, the anchor, another producer on the automatic path including an
interrupted scan, the quota charge on both paths, and the startup delay of two
folders), `index_detail.rs` (`stored_output_of_another_extractor_is_not_reused`),
`airk-store` `service/registry/recovery.rs`
(`status_reports_no_failure_while_a_check_waits_for_the_service_start`) and
`airk-supervisor` `project_worker/recovery_tests.rs`
(`a_startup_wait_leaves_the_job_pending_until_its_time`).

## Rebuilding a predecessor index

Ordinary reads and writes refuse old formats with `index_old_format`. A
Management rebuild creates a lexical index from the approved sources and
switches the service selection after verifying coverage and retained data.
A failed rebuild leaves the prior selection in place.

Saved vector settings and model assets are reported as ignored inputs. The
rebuild preserves them for explicit purge.

A plain index of the previous schema version (version 3, before Decision 186)
is no index this build reads. Ordinary indexing refuses it and leaves it as it
is. Only the rebuild path removes it (`discard_previous_plain_index`), together
with its WAL, shared-memory and journal files, and then indexes the folder
again. It first proves the database is this collection's: an AIRX plain index
of version 3 with the `airk-index/2` marker, in a directory whose owner header
names this root and collection, and whose own stored `meta.scope`, read as
bytes of at most 256 KiB and decoded canonically, equals the owner's scope,
incarnation included. A scope that is missing, unreadable or another's fails
the rebuild and keeps every file. A database of any other version or
application ID, or one that cannot be identified, is never removed by
ordinary indexing or by a rebuild. The legacy-store rebuild is unchanged.
Tests: `current_fts.rs`
`a_plain_index_of_the_previous_schema_is_rebuilt_only_on_request`,
`a_previous_version_index_of_another_scope_is_kept` and
`an_unknown_index_database_is_never_removed`.