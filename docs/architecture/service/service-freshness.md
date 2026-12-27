# Index freshness

Index freshness says whether one indexed folder accounts for its saved files. It is reported as `freshness` in `airk.index.status/3` and with evidence reads. It is separate from two other answers:

- **Search coverage** says what a search could examine in the index.
- **[Source verification](../../archives/product/interfaces/source-verification.md)** says whether a cited span still matches its file. Every citation can verify while the folder has a new file the index does not hold.

`airk_core::index_freshness` owns the states, the reasons, the report and the one derivation. Every other component only supplies evidence.

## States

| State | Meaning | Evidence that establishes it |
|---|---|---|
| `current` | A completed full scan covers this publication as of `checked_unix_ms`, and no change is known to be outstanding. | A reconciliation record for exactly this publication, roots and source policy, and either one unbroken watch from before that scan until now, or, where native watching is not on, a caller that waited for that refresh. |
| `refreshing` | A scan of this folder is running. `job` carries its identity and progress. | A running index job with the current worker generation, not paused. A queued or paused job is job status, not `refreshing`. |
| `changes_detected` | A saved file changed after the last scan began. | A higher change count from the watcher that the record names, or a changed or missing file that this reply's own source check found. |
| `unknown` | Nothing proves either answer. `reason` says what is missing. | Anything else. |

`current` is a statement about the displayed check. It does not promise that no native notice is still on its way: the operating systems offer no barrier that could prove that instant. It never survives a known or possible gap.

`checked_unix_ms` is the completion time of the scan for `current` and the time of the report otherwise. `last_reconciled_unix_ms` is the last completed full scan, also when it no longer applies. Both are for display. No time is compared to decide a state. `changes` appears only when the number of changed files was measured. The report never names a file, including an excluded one.

| Reason | Meaning |
|---|---|
| `never_indexed` | No full scan has completed for this index. |
| `unwatched` | Watching is off. |
| `polled` | Native watching cannot vouch for the folder, because it is beyond a watch limit or because the system is macOS. Scans still run when the watcher asks for them and periodically. |
| `watch_gap` | Change notices may have been missed since the last scan. |
| `reconciliation_failed`, `reconciliation_interrupted` | A later attempt failed, or was canceled or did not cover the whole folder. |
| `reconciliation_pending` | A needed scan, or the watcher report that closes the last one, is outstanding. |
| `paused` | The folder is paused with a scan outstanding. |
| `files_in_use` | One or more files in the folder were held in use by another program at the last scan. |
| `evidence_unavailable` | The evidence could not be read, or this caller may not see it. |

`failure` says why the newest attempt failed. It appears only in the whole folder's status, never in an evidence reply, and is one of `source_unavailable`, `source_changed`, `source_limit_exceeded`, `source_file_in_use`, `ignore_control_git_reference`, `ignore_control_git_layout`, `ignore_control_git_unreadable`, `protected_source_boundary`, `storage_full`, `storage_quota_reached`, `index_old_format`, `index_damaged`, `index_busy`, `work_stalled`, `work_interrupted` and `refresh_failed`. A Git name-equivalence restriction maps to `ignore_control_git_layout`. These three Git reasons carry no path or control-file content. Any other unrecognized job failure code becomes `refresh_failed`.

`index_id` is the catalog identity of the folder's index. It is absent only where the read carries no catalog identity.

## Who may see what

`describes` says what the report is about.

- `folder`: the caller may read the whole folder. The report covers the folder, also when the read itself was narrowed to part of it.
- `selection`: the caller may read only part of the folder. The report is `current` with its date, or `unknown` with `evidence_unavailable`. No other state, reason, date, job, failure or count appears, and `health` stays `unknown`.

A limited caller can still see that one bit change. When `current` turns into `unknown`, something happened in the folder, possibly outside the part that this caller may read. This is an accepted limit. Removing it would mean telling such a caller nothing, even when the whole folder is proven current.

## Evidence

**The reconciliation record.** A complete scan stores one record with the index, in the transaction of its final batch. A scan that found nothing to publish stores it beside the unchanged publication. A scan whose files are unchanged but whose stored repositories or omitted files differ publishes once, with the record in that transaction. The record names the publication, the digest of the configured roots and source policy, the digest of the root directories' native identities, how the folder was watched when the job was dispatched (mode, configuration epoch and the watcher's report), the job and attempt that ran it, and two times for display. See the [index contract](../../../crates/airk-store/src/index/CONTRACT.md) and the [indexing contract](../../../crates/airk-kernel/src/current/indexing/CONTRACT.md).

**Order, not time.** The watcher's report names the watcher incarnation, the configuration epoch, the gap epoch and the number of change notices taken up. The service captures it when it dispatches the job, before the scan reads its first directory. After the job has succeeded, the service asks the watcher to close it. The watcher answers once a turn has emptied its notice queue without an overflow. The folder is `current` only while the newest report has the same incarnation, configuration epoch, gap epoch and change count, and names that job as closed. A report from another epoch, including a cached one, supports nothing.

**Compared at delivery.** An in-process project worker that relied on a saved watcher observation rechecks the observation on the shared continuity board when preparing the reply. A replaced or withdrawn observation cannot establish `current`. A worker in its own process cannot use that shared observation as freshness proof. Separately, source verification on the same reply can show a changed or missing cited file and correct that folder's freshness. See the [read contract](../../../crates/airk-service/src/service_runtime/CONTRACT.md) and [verification contract](../../../crates/airk-core/src/verification/CONTRACT.md).

**When an answer was true.** Every `current` in a reply is derived after the request arrived, or after an identical request arrived that this one joined while it ran. It describes one moment while the request ran, and it carries the date of its check. AIRK does not ask again after source verification, after the members of a combined read have joined, or before the reply is sent, so a change in that time is reported by the next read. A finished reply that is served again never repeats `current`. The short cache of the last status reply therefore keeps only a reply that states another state; a reply that says `current`, or leaves the state out because the client already knows it, is never reused.

**The publication it describes.** The answer is derived for the publication whose evidence the reply returns, also when the readiness of that publication had to be read again. As the last step before the answer is derived, the selected publication is looked up once more: the active slot, its token, and the active slot again. While its only fault is a lock or a database that is busy, the look is repeated for at most 250 ms in all, never past the deadline of the read, and not once the caller is known to have left. The answer then describes the moment before this wait. If another publication is selected, or the slot changed during the look, that is an answer and not a fault: the look is not repeated, the reply keeps its evidence and is not `current`. A report that describes the whole folder is then `refreshing` while a scan runs, and otherwise `unknown` with `reconciliation_interrupted`. A report that describes a selection says `unknown` with `evidence_unavailable`. So does every report when a lock or a database is still busy at the end. A publication that is selected later does not change a derived answer. A new read waits just as long for the lock under which it selects its slot; if that is still busy, the read is refused with `selection_busy`.

**No contradiction within a reply.** If the same reply's source verification finds that a cited file changed, is missing or changed during the check, the reply does not say `current` for that folder. It says `changes_detected` with the time of the check, or `unknown` with `evidence_unavailable` to a caller that may read only part of the folder. This holds for every step of a plan and for each index of a combined reply by itself. It is drawn from the check that the reply carries anyway and changes nothing for a later read. A combined step that is corrected this way loses its own delivery receipt, because that receipt covers the earlier text; the plan's receipt covers the corrected one.

**Notices still in the queue.** A closed mark also needs an empty queue. The watcher tells the service at the end of every turn, about four times a second, when it last found its notice queue empty. It says nothing while notices wait, in that queue or in AIRK's own Windows adapter. The adapter vouches only for what reached its completion port before the turn asked, and never for a folder on a network share or another volume that is not a local fixed disk; see [the Windows adapter](service-source-watching.md#unbroken-watching). A closed mark counts only if that was less than one second ago, for all folders together. So an old `current` can outlive a notice that AIRK has received by at most one second, also when the watcher hangs or its message is read late.

A request, a pause or a change of the watch setting is recorded in the registry and reaches a worker with its next sample, normally within one second. The sample expires after five.

A scan accounts for what was saved before it began. A change that arrives during the scan may have been missed, so it counts as detected.

**The directories.** The record and the watcher's report both carry the identities of the root directories: canonical path, volume or device, file ID and creation time. The scan reads them before and after it lists files, and fails with `source_changed` if one differs. An explicit refresh also fails, with `source_unavailable`, if one cannot be read at either end. An automatic scan then publishes without this proof, and its record never supports `current`. For the watcher, a root that was replaced, or whose identity cannot be read, starts a new gap epoch, and only a later full scan can be vouched for. [`airk_process::root_identity`](../../../crates/airk-process/src/root_identity.rs) reads and compares the identity and lists what each system cannot tell apart.

**Pending work.** A notice buffered in the watcher, a notice recorded in the registry and an accepted request that no completed job covers all count as pending.

**The newest attempt.** The registry keeps the outcome of the last finished source job of each folder. It must be the job and attempt that the record names. Once the registry has rotated that job's row away, its summary has no attempt number, and this comparison uses only the job and the publication. The lookup of a refresh's receipt (`Kernel::refresh_receipt`) is different: it always uses the exact attempt. A failed or canceled attempt after the recorded scan makes the answer `unknown`, while the indexed evidence stays readable.

## A refresh as a dated check

An explicit refresh of a whole folder is an ordinary incremental index job. When it succeeds, its receipt is the stored record itself, also when nothing changed and when watching is off. `Kernel::freshness_after_refresh(receipt)` gives the answer to a caller that waited for that job. Where nothing watches the folder, or native watching cannot vouch for it, the answer is `current` with the limit as its `reason`, provided that the folder still holds exactly that record, with verified roots, and nothing is pending, failed or changed. Another job's receipt, an earlier attempt's or an older publication's does not count. Where native watching is on, the watch decides for this caller too, because a gap since the check is known to the watcher.

This exception serves only a read that names the refresh and that the service admits within 60 seconds after its last job ended. The end is the time at which the registry's event journal says that the job succeeded. A refresh of several folders counts from the last of them, so a folder that ended much earlier still has its check. A later read, or one whose clock is before that end, is not refused: it has the freshness that any other read would have. The same read may be sent again within the limit, because nothing records its use. No status read may use the exception. Its `reason`, `polled` or `unwatched`, says that watching cannot vouch for the answer, so a polled watcher that is lost meanwhile changes nothing in it: that watcher never vouched for anything.

`airk search --refresh` is that reply. The first page of the search names each folder's job, attempt and publication. The service accepts the list only for a base of whole folders, one entry for each. Before it waits for anything, it checks each entry against the job record: an index job of that folder that succeeded, with that attempt and that publication. Any other entry is `invalid_arguments`. Within the 60 seconds, the folder's worker then looks the receipt up. The proof itself is never sent. If no receipt matches, also because a newer publication is selected, the reply has the freshness that any other read would have.

A known gap also decides where native watching has since ended. The receipt counts only if the folder was already unwatched or polled, under the same watch configuration, when the job was dispatched. A folder that lost native watching during or after its refresh is `unknown` until the next one.

A passive read of an unwatched folder stays `unknown`.

An explicit refresh of a folder that already has a completed check or a complete index keeps that publication and its date selected until its own final commit. A failure or a cancellation before that commit changes neither. After the commit the refresh has succeeded, and a job receipt that was lost in between is recovered from the stored record. If that record cannot be read, the job stays open and the read is repeated within the project's work budget, then reported ([worker contract](../../../crates/airk-supervisor/src/project_worker/CONTRACT.md)). See the [indexing contract](../../../crates/airk-kernel/src/current/indexing/CONTRACT.md) for the mechanism and its bounds. First indexing and automatic indexing publish their batches as they go.

## Limits

- On macOS native watching never supports `current`. All folders share one event stream, every added or removed directory restarts it, and `notify` does not report a failed start. Notices still prompt scans. Such a folder is `polled` and relies on a completed check that the caller waited for.
- On Windows the system can discard a full notice buffer. The buffer can be lost as a whole, so no delivered notice announces the loss. AIRK's own directory adapter reports a lost buffer and a failed watch as a rescan event, which ends the gap epoch. The `notify` crate's Windows backend reports neither and is not used there.
- After the watcher has failed for the last time, or once no further Windows adapter can be created, native watching stays on as a setting and vouches for nothing: each folder is `unknown` with `watch_gap`, and the five-minute scans only renew its date. The registry records the stop with its date.
- A folder on a network share, a mapped drive or another volume that is not a local fixed disk is never `current` through its watch; its freshness rests on the dated scans. The volume is the one that holds the folder, also when it is mounted in a folder of another drive. While one such folder is watched, no folder is `current` through its watch, because the adapter answers for all of them together. See [when a watcher fails](service-source-watching.md#when-a-watcher-fails).
- On a local fixed volume, the order in which Windows queues a read that already holds changes rests on Microsoft's documentation of the file-system runtime. The Windows phase checks measure it on NTFS and ReFS.
- A change to an ignored file inside a watched directory can briefly show `changes_detected`. The following scan clears it.
- Right after a refresh, `changes_detected` can appear when the watcher takes up the notice for an edit that was saved just before the refresh. The following automatic scan settles it.
- The periodic full scan briefly shows `unknown` with `reconciliation_pending`, then `refreshing`.
- A file system that has no file IDs cannot pass an explicit refresh, because its root directories cannot be identified.
- With watching off, a file saved during a scan after its directory was read cannot be told apart from one saved later.
- A repair of the search tables without a scan ends a folder's `current` state until the next full scan.
- A change inside a `.git` directory, such as a new `HEAD`, produces no notice. The folder can stay `current` while a stored repository label is out of date, until the next periodic full scan. A created, removed or renamed `.git` entry, or a changed `.git` file, is a change like any other.
- An automatic check opens only files whose size, modified time, change time, file identity or ignore controls changed. A program that edits a file and restores all four values is noticed only by the folder's daily full read or a refresh someone asks for. Network, removable, FUSE, FAT and WSL-mounted file systems have no values AIRK trusts, so every check reads every file there.
- After the service starts, each folder waits for its own delay, below two minutes, before its first automatic check; the folder reads as pending, not failed, while it waits. A refresh someone asks for does not wait. That first check, and a check after the clock stepped, read every file, because AIRK cannot show that the clock ran on since the values were stored. A clock set back during a check that left files unopened fails that check: it records no reconciliation, and the next check reads every file.
- A folder that is a Git worktree or contains a submodule, or whose ignore files AIRK's protected walk cannot use (a file over 64 KiB, or not UTF-8), is walked a second time the ordinary way and every file is read at every check.
- A refused file is skipped without opening only when it was refused for its format. Files over a budget, and files a parser could not read, are opened and reported again by every check.

## Source availability and retained reads

A worker can open already-owned retained evidence when a saved source root is missing, permission denied, redirected or replaced by a non-directory. The source identity stays bound to its original registered path; it never follows a redirect to capture another tree. New registrations still require available canonical roots. Unavailable roots never initialize an unbound collection. Absolute spelling, collection ownership and independent data-root checks precede retained reads.

Native status reports a content-free `source_availability.reason`: `missing`, `permission_denied`, `redirected`, `not_directory` or `io_unavailable`. Unknown configuration failures remain separate. Availability checks open the root directory without enumerating its contents, because canonicalization/stat can succeed even when directory access is denied. Additional registered roots receive the same availability check before capture. A failed source admission rejects new scans/rebuilds with `source_unavailable`, preserving the indexed token and retained evidence instead of publishing deletions. Availability is independent of readiness, indexed revision identity and live-source freshness.

## Notification scope

**AIRK 1.4 development notification record.** The former status receipt and job-summary details below describe that release.

From 1.5.5, native directory planning uses indexing's ignore policy, so an unreadable fully ignored output directory does not by itself make the watched source scope unavailable. Included-directory failures, ignore-rule errors and exhausted traversal budgets remain explicit. This changes notification scope, not semantic coverage or the meaning of a published revision; see [source watching](service-source-watching.md).

Each project retains one source-outcome summary, at most 2 KiB of outcome payload, within the registry's existing 32 MiB ceiling. Terminal transitions update it in the same transaction as the job receipt, including pending cancellation and interrupted-start settlement. Job-receipt rotation cannot erase the latest source failure. On open, existing retained terminal jobs seed missing summaries using bounded aggregation over the registry's maximum 1,024 jobs. A job ID is separate from the exact index revision token.

A newly activated project worker tries to seed its freshness cache before
admitting reads. It reads the in-memory watcher report and queries its existing
registry connection without waiting for SQLite locks. It skips the initial
sample whenever source work is waiting.
The worker admits reads while it waits for a regular poll to supply that evidence.

The supervisor sends later content-free samples through the existing private
work-status control, normally once per second. Both samplers read the watcher's
report before the registry, so a notice that moves from one to the other is
counted at least once. The worker accepts a sample only for its exact
project/worker/fencing identity and registered source/data/collection binding.
Its kernel clones share one cache. Retrieval calls read that cache without
registry or local-queue I/O. Samples are bounded to 4 KiB.

Five seconds after the last valid sample, the cache no longer vouches for watching or for a running job. Recorded changes and the last attempt remain facts. Expiry uses a monotonic clock and never releases work capacity, ownership or evidence leases. The interval is a cache policy, not a real-time scheduling guarantee.

Terse clients receive first/changed/requested observations through their own [status receipts](../../product/interfaces/mcp-response-modes.md). Publication readiness and source availability remain separate: retained evidence stays readable when a source root disappears, while the rejected source attempt reports its actual failure. No query text, source content or embedding payload enters service brokerage for this metadata.

The [completion checklist](../../history/service-implementation-checklist.md) retains console rendering, source permission/redirect diagnostics, remaining lifecycle work and installed-platform qualification.

October 23, 2026 development evidence: the full store library passed 216 Windows tests and 215 Linux tests, followed by three focused source-summary review tests on each platform. Two cache/scope tests passed on Windows and Linux. Both platforms passed nine real stdio tests and fourteen native service process regressions; Linux also passed twenty MCP tests and seventy-eight CLI adapters. The real missing-root fixture verifies forwarding, independent clients, renewed status receipts and the exact failed source-attempt ID. Windows all-feature/all-target workspace Clippy and Linux CLI all-target Clippy passed; formatting, repository and whitespace checks passed. The main Linux image is `7872e94246e2c7215aa951e0438662af5702c3ba8b04ccfe4312de31d353c8d2`; the focused final review image is `c88460f9eb469323edc07b2afc40c7f6891402b3cf427b28e6fdaf79ec4edede`. Installed macOS/editor acceptance remains open; no VSIX was built.

### Historical source-availability checks

**AIRK 1.4 development evidence.**

Development checks cover actual non-root Unix permission denial at the source and an ancestor, a redirected root with a separate untouched source tree, a directory replaced by a file, and refusal to create an unbound collection. The Windows native fixture denies directory listing on its own temporary source, starts a worker afterward, queries prior evidence and checks the durable failed-job code and original bytes. Platform results and remaining console/installed-platform gates are recorded in the completion checklist.

Availability evidence, October 23, 2026: Windows passed two kernel availability regressions, four service-publication tests and the inspection regression. All fourteen prior native service scenarios passed, followed by the new real-ACL denied-root process regression with its query connection released before shutdown. Non-root Linux passed all four availability regressions, four publication tests, inspection and fourteen native service scenarios. Windows all-feature workspace Clippy and Linux CLI Clippy pass; MCP and repository/Python checks remain part of the recorded development matrix. The Unix denial fixtures restore permissions on both success and failure; the Windows fixture removes only its own explicit denial on its temporary source. No actual macOS runtime result is claimed.
