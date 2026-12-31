# Existing service registry observations and stopped-owner recovery

Owner: `airk-store::service::registry`.

## Reviewed index setup Apply

A fresh Apply reports a definitive refusal when read-only review or reservation
proves the reason before commit and the service confirms that the original
caller and key have no saved setup receipt. The reservation transaction checks
for an exact replay before testing the name, catalog revision or storage
binding. It commits the reservation and receipt together, then native setup
prepares the storage and records completion.

Under [decision 90](../../../../../docs/campaigns/workbench-v2/decisions.md),
a new binding may claim only an available display name. Names compare by
Unicode lowercase across all non-tombstoned definitions, including those
awaiting setup completion. Draft checks the current catalog. Apply checks
again under the immediate transaction that reserves the definition, and a name
conflict takes precedence over a stale setup revision. Rename checks the same
rule in its preview and commit transaction, excluding its own index so a
case-only edit can succeed. Retired names are available again. Existing
definitions remain readable. If a prior version saved multiple owners for a
name, the first conflicting index in ID order is reported.

Catalog pages and details tied to a reviewed revision return the typed
`catalog_revision_changed` refusal when the catalog advances. Callers
discard partial pages and request a fresh review before applying that scope.

The native response `catalog_index_name_conflict` carries code
`index_name_conflict` and `index_id` for the existing owner. Admin and the CLI
keep it in their existing refusal envelopes. Other Apply refusals keep the
`ControlResponse::Failure` shape. `catalog_revision_changed` means stale
revision, `index_setup_storage_occupied` means occupied storage,
`index_setup_storage_retained` means storage that still holds the index of a
removed folder, and `index_setup_already_registered` means an existing identity or registration for
the requested binding. Draft retains its path and alias refusal codes.

Draft and Apply ask the same two questions about storage, in this order: does
it hold a retained index (`index_setup_storage_retained`), and does an index or
registration already have this binding (`index_setup_already_registered`)? The
reservation asks both again in its write transaction. A move keeps its index
and has its own check instead of the second question. So one source can have
several indexes, each with storage or a collection of its own.

When AIRK chose the storage, Add Folder may answer
`index_setup_already_registered` and `index_setup_storage_occupied` with a
different automatic location in a new read-only Draft at the same catalog
revision, up to eight Drafts in total. Admin changes both the storage folder
and the collection. The CLI first asks for its default data root. When that
root is occupied, as it is once Admin has put the storage folder of an index
inside it, the CLI asks for a folder of the collection's name inside the root,
as Admin does. After that it changes the collection, and with it the folder.
A collection that is already registered gets a number at once, in the place
that was asked for last.
Its text names a changed collection. `index_setup_storage_retained` always ends
the search, for the first location and for a later one: the person decides
whether to purge that index. An explicit storage path is reviewed once. Apply
checks only the exact reviewed location and leaves an existing receipt tied to
its original request.

A source policy names the canonical source folders of its index and stays after
its last exclusion or choice about generated files is taken back. Adding or removing a source folder of such an
index is refused with `source_folders_fixed_by_exclusion`, and nothing changes.
Regression: the end of
`native_unblock_review_recovers_terminal_pending_trim_without_requalifying_removed_selector`
and `an_index_over_a_limit_turns_the_rule_for_generated_files_on` in
`airk-catalog-control`. So no kept folder can name a source folder that has left
its index.

Installer rebuilds use the same reservation. If multiple saved registrations
share a case-insensitive collection identifier, the installer adds the roster
position to subsequent display names. Older rebuild journals can update their
generated names after confirming the request has no saved receipt. Accepted
receipts keep their original names and request identities.

After validating the request and caller, Apply reports every other error as
`catalog_index_setup_outcome_unknown` with the original caller, key and request
digest. This includes unrecognized errors before reservation, failed receipt
lookups, commit errors and failures while continuing a saved reservation.
The response includes an observed receipt only when both the saved request and
digest match. An exact replay of a ready operation returns its saved receipt.
For an unknown outcome, reconcile with `CatalogIndexSetupReceipt` using the
original identity. The index list can show whether the index is present.

### Exclusions in a setup

`IndexSetupRequest.exclusions` holds the subfolders and files that the first
index leaves out, each with its source folder. The list has one order, names
only source folders of the request and joins the request digest. An empty list
is left out of the wire form and of the digest, so a request without
exclusions keeps the identity that it had before.

The reservation computes the resulting source policy. The policy job is
admitted before any index job, and the index starts only after the policy is
applied. A failed policy job therefore keeps the folder unindexed until the job
is retried. No excluded file is read for the index at any time. The existing
rule for the source folders of an index with a policy applies from the start.

Tests: `setup_with_exclusions_admits_its_policy_before_any_index_job`,
`a_folder_starts_with_its_reviewed_exclusions` and
`stored_exclusions_have_one_order_and_name_a_known_source`.

### The setting for generated files of a new index (Decision 201)

The storage step of Setup writes `generated-files.json` `{"schema":1,"rule":1}`
beside `roots.json`, in the same recoverable step and with the same digest and
byte count. A stopped Setup that continues ends with the same file. The adoption of
older storage writes none. A new index with only this default has no source policy
and no extra job. An installer rebuild gives the new index what the old one had
(`service::collection::restore_generated_files_setting`). A clean break refuses an
index whose policy holds choices about generated files, as it does for exclusions.
A file that is there and is a link, too long, damaged or of another schema or rule
is an error that names the setting.

An index that moves keeps the rule as it was. The step that checks the move reads
the file of the old storage and the object `generated_files` of the policy, in the
same transaction, and the reservation keeps both in its optional field
`generated_files` `{default, choices}`. No client sends them. The new storage gets
that file, and the new policy that object, also if there are no exclusions. For a
move, an absent field means that neither exists, so an older index keeps only its
suggestion. All other reservations never have the field. If a choice changed
between the reservation and the end of the move, the move ends with
`stale_revision`. A damaged file ends the move with its error. Without readable old
storage there is no file to carry, and the new index only gets the suggestion.

Tests: `airk_store::generated_files::tests`,
`an_index_that_moves_keeps_its_rule_for_generated_files`,
`a_move_never_drops_a_newer_choice_about_generated_files_or_a_damaged_setting`,
`a_stopped_setup_ends_with_the_setting_for_generated_files` and, in the installer,
`a_rebuilt_index_has_the_setting_for_generated_files_of_the_old_one`.

### Folders that exclusions remember (Decision 210)

`PolicySnapshot.remembered` holds the folders of the exclusions with the reason
`trim` and the kind `subtree` (`airk_core::remembered_folders::follows`). It is
private, like `size_adjustment_open`: it is outside the policy digest,
`CatalogPolicyStatus` leaves it out, and a record without it keeps its bytes.

- **Saved with the exclusion.** The review's look (`see_new_folders`) is stored in
  the transaction that stores the policy, so there is never an exclusion without the
  identity that its review promised.
- **Setup.** The policy of a new index is stored only in the last step. Until then the
  saved setup holds the look (`setup::saved::SavedSetup`), from the transaction that
  reserves the storage. It is a private member beside the receipt, at most 24 KiB. Its
  rule IDs must be those of the followed exclusions of the request, in their order,
  and a path without a folder is an entry of its own. A setup without such exclusions,
  a finished one and one that moves an index keep the bytes of their receipt alone.
  `index_setup_reviewed` says whether an unfinished setup has the look. Without it,
  the setup must not go on.
- **Limits.** At most 4 folders for each exclusion and 128 KiB for the list. A fifth
  folder replaces one with the place `gone`, never one that may exist. If a place
  does not fit, only the place is left out.
- **Scans.** The worker looks at every path before a scan (`remembered::look`), and
  a complete scan saves where it met the folders. Both are saved only if the policy
  digest and the list are the ones that the look was made for. No file system call
  is made inside a transaction.
- **Another source folder.** If the source folder is not the one of the entry, the
  folders at their path are remembered anew. A missing one ends the job with
  `excluded_folder_unplaced`, unless a complete scan had already not found it.
- **Changes.** The entries go with their exclusion. An index that moves takes them
  along by source folder and path.

Tests: `catalog::policy::tests::folders`, `catalog::setup::saved::tests` and
`a_move_takes_the_exclusions_along_and_waits_for_a_change_that_is_not_applied`.

### Folders that AIRK leaves out for their size (Decision 194)

An exclusion that AIRK made has the reason `size` and the object `size`
(`airk_core::size_exclusions::SizeExclusion`): the limit that the index was over,
its value, the size of the whole index against it, and what the folder held.
`extracted_bytes` is there only for the limit on extracted text. Both are part of
the policy digest. A policy without such an exclusion keeps its bytes and digest.

`PolicyChange` has two operations for them, and a third one below. Both store the policy, its removal job
and the refresh of the index in one transaction. The refresh waits for the
removal and clears the failed scan's wait time and retry count, including a
supported `source_backoff:` row. Every other change of the exclusions queues no
refresh. It ends only a supported wait (`recovery::end_source_wait`), so that the next
automatic scan is due once the change is applied. The step of the wait goes back
to 0, so that what this scan finds has its own first interval: 15 seconds for a
file in use, 10 seconds for a failure that is not about size. A retry that the
user canceled stays canceled. Without an exclusion, too, a file in use or another
failure after a size failure starts at step 1.

- `leave_out_for_size` adds one or more of these exclusions. Only the service
  makes it, from what the worker measured. A request of a client is refused, and a
  setup request may name the object `size` only for an index that moves.
- `replace_size_exclusions` `{removed, added}` takes some of them back and adds
  exclusions of the user. It cannot remove an exclusion that a user made.

A third operation, `choose_generated_files` `{choices}`, stores what the user chose
about generated files (Decision 201,
[source policy](../../../../airk-core/src/source_policy/CONTRACT.md#generated-files-decision-201))
with the same refresh. `leave_out_for_size` can turn that rule on in the same step,
with one marker for both. A review names every source folder as changed where the
rule is turned on or off, and otherwise the changed places with the exclusions that
are taken back. Tests: `a_choice_about_generated_files_names_what_it_can_change`
and `an_index_over_a_limit_turns_the_rule_for_generated_files_on`.

An exclusion that a user makes at the path of an automatic one, or above it,
takes its place in one step. An index keeps at most 128 exclusions. One change
must fit the 16,384 bytes of a configuration job, which is enough for about 47
automatic exclusions with short paths. More are refused as a whole. The fence and
receipt of these two operations may have 56 KiB (`fence_bound`). Every reader of
all receipts takes its bound from that one number (`receipt_body` and
`is_whole_receipt`) and refuses a longer row.

`PolicySnapshot.size_adjustment_open` says that AIRK left folders out and that no
scan of the whole index has completed since. While it is set, a further
`leave_out_for_size` is refused, so one failed scan leads to one change. A
completed scan with exactly the present policy digest clears it, and so does a
change by a user. It is private to the service, is not part of the policy digest
and is absent when it is false. A failed, canceled or path-scoped scan does not
clear it.

At service startup, an unreadable source wait gets a fresh first-step
failure observation. The service reports the damaged row through its existing
startup diagnostics. Repair records the new deadline in one transaction. The
discarded bytes supply no part of the deadline or step. A paused folder, disabled
watch or canceled retry retains its eligibility rules.

If the service stops between the commit of a scan and the receipt of its job,
recovery settles the job and clears the marker in the same transaction, under the
same rule. The digest of the exclusions that the scan used comes from
`PlainRead::finished_scan`. The proof of a finished scan holds a digest over the
source folders and the exclusions. Recovery takes the exclusions from the stored
collection configuration only if they give exactly that digest, so a change after
the scan cannot stand in for them. A rebuild borrows the proof only of its own
publication. A proof that does not tell the exclusions, and a rebuild receipt
without a proof, settle the job and clear nothing. The marker then stays until
the next complete scan or a change by a user. It goes along when the index moves to
other storage. The transaction that switches the storage reads it.

For a rebuild, the finished scan that names the switched publication and the
same source job and attempt also settles the saved source revision. When that
scan recorded held files, its completion time gives the first in-use retry its
15-second delay. This update happens once with the job outcome, including when
the folder was already caught up and no new change arrived. A receipt without
that matching scan still settles the rebuild and leaves the source wait alone.

Tests: `catalog::policy::tests::size` (the wait:
`an_exclusion_by_the_user_ends_the_wait_after_a_failure_for_size`),
`airk_core::source_policy::tests`,
`airk_catalog_control`
`catalog_source_change_control::size_adjustment::tests`, and
`a_move_takes_the_exclusions_along_and_waits_for_a_change_that_is_not_applied`.

### No group with a new folder

A completed setup leaves one folder and no group. Every reader accepts the
folder itself, and AIRK creates no group that nobody asked for. A person can
give a group the name of a folder. The plain name is then ambiguous, and
`folder:` or `group:` settles it. Test: `setup_leaves_the_folder_and_no_group`.

### Moving an index to other storage

A move is a reviewed setup with `IndexSetupRequest.moves`:
`{index_id, from, definition_revision, source_revision}`. `from` is the binding
of the present registration. The member joins the request digest. It is left out
of the wire form and of the digest of an ordinary setup. The service builds the
request from the index as it is: its name, sources, exclusions and watching. The
caller chooses only the new storage folder.

- **Review.** A move of an index to its present storage is refused with
  `index_move_same_storage`. An unfinished setup, an exclusion change
  that is not applied yet, or files of the last move that AIRK has not deleted
  refuse it with `index_move_busy`, so an index leaves one storage at a time.
  More than 64 exclusions are refused with `index_setup_too_many_exclusions`.
  Exclusions that AIRK made for size keep that reason and their sizes. The storage
  refusals of an ordinary setup apply.
- **Completion.** One transaction gives the index its new registration and a new
  source revision, admits the exclusions as a policy job before any index job,
  schedules the first build, keeps a pause, and ends the old registration. The
  index keeps its ID, its place in groups, its availability and its source IDs.
  Settings that belonged to the old registration only (scan limits, detail,
  extraction, usage and quota) return to their defaults. The request epoch ends.
- **Reads until the build.** The index has no publication at its new storage. A
  read is refused with `scoped_read_unavailable` while the policy job runs, as for
  every policy that is not applied, and then finds an unpublished member.
- **Old storage.** The row of the old registration holds the guard
  `framed_digest("airk/moved-index/1", index_id)`. Its files are deleted only
  after a job has read every source and published the result at the new storage:
  a succeeded `index`, `reconcile` or `rebuild` job that names its revision. A
  publication, the progress of a scan and a job of another kind prove nothing.
  The transaction that settles this job decides it, for this one registration,
  and the row then holds `framed_digest("airk/left-index/1", index_id)` until
  the deletion is complete. Later pruning of the job takes nothing away from the
  decision. An index that is removed when the job settles decides nothing.
- **Deletion.** Each turn lists the files with their identities before it takes
  anything, and removes a file only through the held folder and only when it
  still has that identity. A file that takes a name after the list ends the turn
  and leaves the storage pending. No identity is kept between turns: in storage
  that the owner record gives to this registration, a plain file under a name of
  AIRK's index is AIRK's, and the next turn deletes it. A file under any other
  name stops the deletion. The storage ends on a later turn that finds nothing
  left of it. When one turn first finds files and then none, it decides nothing.
- **Removal before the build.** Removing the folder deletes neither storage. Both
  stay retained, the purge lists both with their paths and sizes, and only the
  purge deletes them.
- **What goes with the files.** The record of the exclusions and the owner file,
  unlike with a removed folder, which keeps the record. A file that AIRK does not
  know stops the deletion. The usage counts belong to the folder and stay
  ([`agent_usage/CONTRACT.md`](../agent_usage/CONTRACT.md)).
  A move writes no row in `service_removed_projects`.
- **Old drive.** If the old data folder does not exist, for example because the
  drive is not connected, the deletion waits for it. A volume that is mounted in
  an ordinary folder looks like an empty folder while it is offline. The deletion
  then ends, and the files of the old index stay on that volume. Nothing else is
  deleted. This is a stated limit.
- **Schema.** `index_definition_identity` now protects the ID, root, namespace and
  collection. The trigger `index_definition_storage` lets the storage and its
  binding change only together and only with a higher source revision. That the
  new storage is the reviewed one is checked in Rust: the transaction of the move
  compares the root, storage and collection of the registration with the request.
  The schema number stays 14, because no release had schema 14.

Tests: `a_complete_build_decides_about_the_old_storage_before_its_receipt_can_go`,
`a_replaced_file_in_a_held_slot_survives_the_removal_and_leaves_it_pending`,
`a_moved_index_keeps_what_the_owner_decided_and_leaves_its_files_until_it_is_built`,
`a_folder_removed_before_its_moved_index_is_built_keeps_both_storages_until_the_purge`,
`a_move_takes_the_exclusions_along_and_waits_for_a_change_that_is_not_applied`,
`the_storage_of_an_index_changes_only_with_its_registration_and_a_new_source_revision`
and `an_index_moves_to_other_storage_after_a_review_and_only_once`.

## Explicit Rebuild of a damaged selection

A native project owner may prepare an empty selection for a registered folder
when its queue contains an explicit Rebuild, including a reviewed Repair plan
whose sole selected folder and requested operation are Rebuild. It must prove
selection damage and match the saved inspection's settings checksum. The worker
then claims the normal queue order. A pending change to this folder prevents
repair. A finished exclusion must match the catalog and the collection's saved
policy and application. Detailed refusals are outcomes of the exact rebuild job.
Contention on the manifest advisory and physical disk exhaustion during
selection repair use the existing uncharged start retry.

The single-folder Rebuild plan can capture a preview from damaged selection
metadata and the saved inspection. This preview opens no index and supplies no
disk-space estimate. The preview digest covers the damage witness and saved
settings evidence, including catalog roots and policy. Only execution can
prepare the selection. An approved action checks the witness again. Its
successful action refreshes the folder's cached inspection while preserving
the reviewed preview. On its first attempt, an eligible rebuild that proves
selection damage while the worker is running returns to the same queue and
lets that worker exit without charging a failed start. The claimed attempt
stays counted. The next worker repairs under the ordinary startup gate.

A resumed action may recognize its own prepared slot by its exact incarnation
and settings. If the source is unavailable before that exact job can scan it, the
worker returns its attempt and records the existing source wait. The same job
resumes from the saved wait after the source returns. A cancelled job or removed
folder cannot resume.

An explicit Rebuild clears that folder's failed-worker-start budget. For a
single-folder Rebuild plan the budget is cleared when the request is accepted
so the plan's inspection can obtain a worker. This does not start an index
during preview.

If the stored index directory is missing, the ordinary initialization path
is retained for an index with a proved empty settings set and no additional
source or exclusion. The same proof is required after a stop before initial
selection. If AIRK cannot prove what initialization would preserve, the
rebuild reports the missing storage and leaves it uninitialized. Setup uses the
same read-only settings proof before offering or queuing that rebuild. A missing
owner or manifest lock also counts as missing storage when only empty bootstrap
bookkeeping remains. Retained copies, unknown files and foreign ownership keep
the normal refusal.

## Removed folders and their stored index

A reviewed `RetireIndex` ends the registration and leaves the index files in
place. The registration row holds the cleanup guard
`framed_digest("airk/removed-index-retained/1")`. Source files are never
touched. The catalog detail of the folder then reports `retained`.

A reviewed `PurgeIndex` with the folder's typed name exchanges that guard for
the ordinary cleanup guard, and the removal owner deletes the index files. The
service deletes the folder's usage counts before it answers
([`agent_usage/CONTRACT.md`](../agent_usage/CONTRACT.md)). If a retired usage recorder left files in the collection,
purge removes the owned files through the same held directory inventory.
A linked or hard-linked usage.lock refuses the turn before any deletion.
The recorder is gone, so purge neither writes the lock nor takes it.
One turn opens the directories before it reads what is in them,
checks that their paths still name them, and deletes through these handles. A
directory that takes the place of one of them keeps its files, and the guard stays. The
detail reports `purging` until the removal receipt exists. The preview counts
the stored files without opening one and says when the count is a lower bound.
Refusals are `index_not_removed`, `index_purge_pending` and
`index_already_purged`.

The automatic removal of a folder whose source is confirmed missing
(`ConfirmedMissingSource`) does not change: its index files are deleted without
a purge. Storage with a retained or half-deleted index accepts no new folder,
and the setup refuses with `index_setup_storage_retained`. The same storage is
free again after the purge.

Tests: `a_removed_folder_keeps_its_index_until_a_reviewed_purge`,
`a_folder_that_is_gone_from_the_disk_is_cleaned_up_without_a_purge` and
`retained_storage_refuses_a_new_folder_until_it_is_purged`.

## Worker recovery accounting

A recovery failure updates one project budget for the current engine and
reads the resulting count inside the same transaction. The increment
becomes observable only after commit. A failed transaction leaves the
previous durable count available for reconciliation.

A folder's first automatic check after the service starts is not a failure.
`defer_startup_check` (Decision 186) returns a running Index or Reconcile job
of the current epoch to pending, without an outcome, gives back the attempt
its claim charged, and adds a `startup_check` recovery row with a `Delay`
condition that is ready at the folder's time. It charges no failure budget and
writes no job failure. `check_recovery` releases the row once the time has
passed, the next claim of the job deletes it, and `recovery_observations`
leaves it out, so status reads the folder as pending. It uses the existing
tables. Test: `recovery.rs`
`status_reports_no_failure_while_a_check_waits_for_the_service_start`.

## Live registry journal

[Decision 91](../../../../../docs/campaigns/workbench-v2/decisions.md) selects WAL
for 1.9. The service that holds the native control lease prepares owned,
regular sidecars on a fixed local volume and converts the authenticated
registry once before starting other writers. A ready WAL registry has its
database, WAL and shared index in the same private directory. Every normal
open preserves the mode. Older AIRK cannot read this file set.

Saved opens require the existing owned WAL and shared index. On Windows, the
file owner SID must match the user or default owner SID from the same process
token. Saved opens can pin committed pages while another connection holds the
write lock or commits.
They do not create sidecars, change journal mode or checkpoint on close.
Windows file sharing failures report the underlying OS code privately and
return registry_wal_sharing_violation with guidance to release the file.
Recovery and transition may still need locks.

A WAL writer uses FULL synchronization and attempts a passive checkpoint at
256 frames. The database remains bounded to 8,192 pages of 4 KiB. Spilling is
disabled, and write admission leaves room for one full database of dirty pages
within the 64 MiB WAL cap. A maintenance turn attempts a no-wait truncating
checkpoint under pressure. A reader may hold its snapshot until its ordinary
deadline. On write pressure the SQLite commit rolls back before publishing a
receipt. The shared index is bounded to 1 MiB.

The logical checkpoint reads one committed SQLite snapshot. AIRK makes no
backup or portable copy of a registry. Stopped WAL recovery authenticates both retained byte images and checks
current-epoch frames without relying on the saved shared index. It validates
the complete recovered schema, ownership, integrity and foreign keys on a
private copy before SQLite may checkpoint the originals. A partial physical
last frame can be an interrupted write. A complete damaged frame preserves
the originals and refuses recovery. The SQLite WAL inspector used for legacy
predecessor adoption still requires complete frames.

Settled managed genesis checks the committed catalog identity under the
native lease using the same private WAL preview. The admission read leaves
the original database, WAL and shared index intact. It creates and removes a
private `.registry-wal-preview-*` directory in the control root. The service
still owns startup recovery and checkpointing. Stopped DELETE-mode genesis
and fenced activation still refuse unexplained overlays.

A cleanly stopped, retained WAL is intentionally accepted for the settled
genesis check in the managed startup, saved STOP policy, lifecycle and
detachment paths in [airk-installer managed/catalog.rs](../../../../airk-installer/src/runtime_install/managed/catalog.rs)
and the installation and control readiness checks in [airk-host install_layout](../../../../airk-host/src/install_layout/mod.rs).
These callers still verify the exact native settlement and enforce their
separate policy and control binding checks.

Project purge deletes at most 64 long-table rows per metadata turn after
physical cleanup. The durable cleanup guard remains held across pages. The
final turn publishes one removal revision and clears the guard. The private
owner ring records slow and failed writer acquisitions, lock holds and commits
in microseconds with the static writer site.

## Saved registry reads and stopped-owner recovery

For decision 66, `catalog_index_watch_states` observes only the index IDs admitted
to the current discovery page. In one saved transaction it checks the namespace
and catalog revision and requires the named group to take every enabled root of
the folder whole: a reviewed `subtree` rule with an empty path for each, and no
exclusion in that folder. A group with a narrower scope, an inactive
registration, a missing watch row or an unobserved configuration yields
`unavailable`. For an observed configuration, `projects.paused` takes precedence
over watch enablement. An enabled watch whose backend is `disabled` also yields
`unavailable`: native watching has stopped until the service restarts. Only
`record_native_watch_stopped` writes that combination, with the reason
`backend_unavailable` in place of any earlier one and the time of the stop as
the observation time; the last completed check is left alone. The undated reset
at a watcher start, `reset_native_watch_observations`, writes
`periodic_fallback` instead. An ordinary refusal to register a directory is no
stop. The read loads only the state flags and that one condition.

Decision recorded 15 November 2026 before dependent replacement behavior.
`open_saved` remains read-only: no initialization, migration, recovery, receipt
pruning, or service ownership acquisition. A hot SQLite rollback journal may
therefore refuse inspection with `SQLITE_READONLY_ROLLBACK`.

`recover_existing_after_stop(&ServiceLease, expected_namespace)` is a separate
narrow mutation boundary. The caller proves the predecessor process/image
exclusion first and retains the actual exclusive native ServiceLease for the
exact control root. The completed native owner and expected namespace must
match before SQLite opens anything for writing. Existing database/journal
objects must be bounded, regular and unaliased. The existing SQLite owner opens
without CREATE, performs only SQLite's interrupted-transaction rollback, and
validates the existing schema/namespace. It returns no registry/write handle;
it never initializes, migrates, prunes receipts, mutates lifecycle state, or
opens source/index content. An absent journal validates through `open_saved`
without changing database bytes. Missing/foreign inputs refuse.

Saved reads install one busy handler (`scope::busy`) that decides at every busy
callback from the read's absolute deadline and an optional cancellation flag,
held per thread by `scope::busy_scope`; a nested scope keeps the earlier
deadline and the outer flag. The callback rechecks both after its bounded
backoff before allowing another attempt. A read with a deadline therefore
waits for a writer until that deadline. Each later statement uses the same
absolute deadline, and a read without one keeps the two-second per-wait cap.
At project worker activation, one optional source-freshness observation uses
the same read transaction and a busy-handler deadline of now. A contended
statement returns immediately. The temporary wait policy ends with that sample
and leaves the connection's ordinary policy in force for later work.

A saved open scopes validation only. Multi-statement readers use
`with_saved_before` so the scope extends through status stamps and project
lookup, HTTP catalog readiness and pending fences, and grant catalog details.
The checkpoint capture retains its five-second scope through transaction
commit. In-place setup uses the same bounded, pinned publication readers to
check the activated catalog and retained index formats. The check reads
metadata without capturing history, provisioning storage, or opening source
files. A registered binding or a backing with a live catalog index must pass
the publication check. Setup's recoverable observation reports a never-indexed
folder separately when storage is absent, its first source index job failed,
and it has no completed source pass or current index gates. The observation
omits that notice while ordinary initial indexing is pending. This Setup
observation does not change checkpoint receipt states or worker admission. A refusal names the index, or the collection for a
registration without a catalog index. A lock refusal carries the name and the
native contention cause so Setup can retry inside the original deadline.
An inactive binding with no live index
has no publication to inspect, even during cleanup. The checkpoint records
its retained registry metadata and unavailable publication without touching
its storage. HTTP and request-context status and grant waiters signal the same
flag on cancellation, deadline expiry or drop.
Before, every statement got a fixed two-second wait even with time left, and a
loaded machine could fail a client request with SQLite code 5 before it was
sent. `ServiceRegistry::saved_namespace_before` returns the namespace the open
authenticated, without another query. The installer's baseline check before an
ordinary control request opens the registry once, rereads the small state
marker after that wait and requires identical bytes, and runs on the blocking
pool under the request's single absolute deadline
(`airk_ipc::control::request_deadline`), which the request itself also uses; a
dropped or expired request sets the flag. These saved reads preserve the wire
shape, digest inputs, persisted format and current journal mode. Service
startup follows the live journal policy above. Regressions:
`scope::tests::{a_saved_open_waits_for_a_writer_until_its_deadline,
a_saved_open_stops_waiting_at_its_deadline, a_cancelled_saved_open_stops_waiting,
busy_decisions_follow_the_absolute_deadline}`, the held-writer tests in
`scope::deadline_tests`, the paused-clock HTTP worker test,
`state_contract::managed_tests::a_marker_changed_during_the_registry_wait_is_not_reported`
and `control_client::off_worker_tests`.

The caller must recapture and compare its complete read-only ownership/source
roster after recovery before removal. Recovery is not authorization to remove
unreviewed locations or to reuse an unproved pending operation. No wire shape,
digest input or persisted format changes. The owning regressions are in
`stopped_recovery_tests.rs`; installer replacement regressions additionally
exercise the process-excluded recovery ordering and refusal before moves.

Before any original SQLite recovery, Store recovers bounded private copies of
both exact DB/journal byte images and runs the same existing-schema and actual
SQL namespace validation there. A foreign database beneath an otherwise matching
owner refuses with original DB/journal bytes unchanged. Actual file IDs and
bounded bytes are rechecked against retained handles/path objects before the
original recovery under the still-held ServiceLease. Preview scratch is owned
by the private native control root and is never persisted as registry authority.

Installer replacement owns termination of predecessor images.

## Bounded lexical check in automatic Verify

The existing automatic Verify lane can check up to two authorized files per
turn. It may look for a missing row for 250 ms. When this time ends before a
row is found, the physical check of the same turn records the missing row as
damage. That is true, and the lane never promised to look at every file first.
A row that was found is repaired whatever the time is. From there only the
job's own checkpoint can stop the turn. The kernel's checkpoint also reads the
saved cancellation, because the registry has it before the worker hears of it.
A stop before the commit changes nothing. A stop directly after the commit
keeps the new publication and its intent and reports no repair. In both cases
no damage is recorded, and the error carries the audit's drain proof as from
the physical check.

The live worker remembers up to 32 changed paths from ordinary indexing
publications and checks them before rotating older paths in the same
collection. The worker holds the cursor in memory. It checks each candidate against a single selected publication
and resets the roster when the selected incarnation changes.

The probe can restore one completely absent FTS row from authenticated
retained UTF-8 extraction. It checks the selected directory, live project
epoch, audit cohort, source-policy fence, saved settings, scope, committed
publication and old lexical commit. The transaction checks independent
positive and no-match controls. The running automatic cohort then updates its
existing retained intent to that exact successor, so the repair publication
does not by itself re-arm the same audit. After that the owner reopens ordinary
lexical retrieval on the new publication to confirm the expected citation.
From before the repair until this is confirmed the owner holds the replacement
lock and the collection writer, so no replacement and no other writer can
publish. New requests still select and read. A foreign intent stays owned by its existing publisher.

An in-memory Search nomination can advance the existing same-head intent
when that intent is active and eligible. The worker uses its real project
lease at its existing idle wait boundary. The intent keeps its bounded
payload. Stop, pause, blocked and in-flight states keep their existing
meaning. Before a repair, Verify reselects and independently proves the
same artifact, source, row identity and scope under the current authority.

Ordinary physical Verify retains its recovery and cancellation path. The
probe does not clear sticky damage or change an approved maintenance plan.
Its checks are cooperative, around acquisition and SQLite operations. Full
synchronous commit has no foreground time guarantee.
There is no new control shape, durable ticket or persisted schema.

## Registry schema 15

`service_catalog_schema.sql` is the only definition of the registry. Schema 15
is accepted alone. `catalog::require_schema` is the first check of every open,
before any table is read. Another `user_version` refuses with
`RegistrySchemaUnsupported` and the code `service_registry_schema_unsupported`.
Its text names the stored schema and says how to recover: uninstall AIRK with
Remove everything, install it again and add the folders. Deleting the folders by
hand is not enough, because Setup then asks for their restoration. The file is
left unchanged. There
is no migration, upgrade journal, schema backup or earlier layout (Decisions 180
and 185). The authority and policy markers stay `0` or `1`. A runtime whose
declared contracts do not cover a stored marker still refuses with
`RuntimeContractUnsupported`.

Schema 15 adds the column `keep_running` (1 or 0, default 1) to the one row of
`service_lifecycle_state`. It says whether the service stays when nothing needs
it. `ServiceRegistry::set_keep_running` changes it only from the value that the
user saw, and refuses with `settings_changed` otherwise. It stands beside the
saved Stop and is independent of it: no start reads it, and no change of it
touches the saved Stop. Test:
`lifecycle::tests::keep_running_is_on_until_changed_and_is_independent_of_a_saved_stop`.

## Fresh setup

Fresh setup (`catalog::genesis`, change log T06c r1) admits an empty schema-15
registry under the service lease and every helper and worker lease, saves its
receipt at stage `Admitted` and sets the owner fence. `initialize` then writes
`index_catalog_meta` in one IMMEDIATE transaction under that fence: authority
contract 1, policy contract 0, revision 2, inactive, and `origin_digest` equal to
the fingerprint of the admitted rows (the receipt's `data_digest`). The stage
becomes `Initialized`. Native qualification (`Qualified`), activation
(`Activating`) and settlement (`Settled`) follow as before. Setup takes no
backup and migrates or promotes nothing; the stages `BackedUp`, `Migrating`,
`Migrated`, `Promoting` and `Promoted` are gone.

The registry version is read from the file header before any other check of the
registry files and before any writable open, in setup and its owned recovery,
service startup, saved reads and the stopped-service lifecycle. Another schema
refuses with `service_registry_schema_unsupported` and every registry file,
including a journal, log or shared index beside it, keeps its bytes. Tests:
`catalog::tests::an_older_registry_with_its_sidecars_is_refused_everywhere_and_left_unchanged`
and, in airk-service,
`first_start::tests::startup_refuses_an_older_registry_and_leaves_its_files_unchanged`.

Genesis has three typed refusals (`GenesisRefused`) that no later start can
settle: the registry has rows or a history, the saved intent has another form or
directory, and the intent is that of another operation or installer. First start
reports exactly these as `catalog_genesis_refused`. It reports another schema
unchanged and every other failure as `catalog_genesis_failed`. Test, in
airk-service:
`first_start::tests::a_registry_with_old_jobs_and_no_history_is_refused_without_writing`.

A registry without the row of its saved stop policy is damaged. Every opening for
writing refuses it before its action runs, that of the stopped-service lifecycle
too, and never writes the row again. A change of the policy that reaches no row
is an error, so a Stop that could not be saved leaves no receipt. Tests:
`lifecycle::tests::missing_lifecycle_table_or_policy_row_is_not_recreated`,
`lifecycle::tests::a_policy_change_that_reaches_no_row_is_an_error` and
`lifecycle::existing_tests::a_stop_on_a_registry_without_its_stop_policy_leaves_no_receipt`.

Owned recovery accepts a rollback journal only while the stage is `Admitted` or
`Activating`, the two transactions of setup, under the exact fence and after the
version check. SQLite rolls the journal back; integrity, the namespace and the
admitted row fingerprint must then match. Any other journal refuses and is left
as found.

`service_background` holds one row per registration with the columns `revision`
and `source_pending`. The `ModelSetup` and `Vectors` job kinds are gone, so
approving a folder queues its source job only.

## Group rules

A group (`query_projects`) owns an ordered set of rules in `group_rules`, keyed
by `(project_id, id)`. A rule names a folder, a source root, a root-relative
path, a mode (`subtree`, `repository` or `exclude`), the `RootWitness` the owner
reviewed and, when the owner must look again, one reason in `review`. A rule has
no foreign key to its folder or root, so a removed folder stays visible in the
group as `folder_removed`.

- `create_group` writes the group and its first rules, and `set_group_rules`
  replaces the whole set at `expected_scope_revision`. Both observe every root
  and path inside the writing transaction. Only these two clear a reason.
- A group has 1 to 128 rules, at least one inclusion and at most 32 folders. The
  trigger `group_rules_folder_capacity` enforces the last bound for every writer.
- The rule ID is the first 16 bytes of the framed digest `airk/group-rule/1` over
  group, folder, root, path and mode, so it stays the same when the owner saves
  the same place again.
- `scope_revision` covers the whole set. A default folder that the group no
  longer includes is removed in the same transaction.

| Now | Subtree or repository | Exclusion |
| --- | --- | --- |
| The directory is missing | `location_missing` | kept, no reason |
| The root is another directory, or cannot be identified | `root_replaced` | `root_replaced` |
| A repository boundary is gone | `boundary_lost` | not applicable |
| The boundary is uncertain, or the root was never examined | `boundary_uncertain` | not applicable |
| The folder or the root was removed | `folder_removed` | `folder_removed` |

A repository is trusted only when the folder's stored scan record names the
publication being read and its `roots` digest equals the digest over exactly the
registered roots now. A missing record, a missing digest or any difference counts
as never examined: an edit refuses the repository, a read refuses the group, and
no reason is stored, because the next full scan settles it.

`record_location_reviews` stores reasons after a full scan is published, and a
source change or a removal stores them in its own transaction. Storing a reason
advances `scope_revision` and the catalog revision. A read computes the same
table against the live directories and refuses with `group_review_required`. It
writes nothing. A rule with a reason is never skipped, because dropping an
exclusion would widen the group and dropping an inclusion would hide a gap.

A folder that is gone gets no full scan, so a stored reason alone would leave its
groups readable. A read that takes its groups from catalog pages, which carry only
stored reasons, therefore looks at the places of the rules that it uses.
`catalog::look_at` is that look at one root. It takes nothing from the registry,
so no transaction and no lock waits for a drive. It asks whether its reader still
waits before its first call and before each later one, and stops when not. The
service decides what is looked at, when, and for how long
(`crates/airk-service/src/service_runtime/CONTRACT.md`).
Tests: `root_witness::tests::a_look_says_what_is_there_now_and_ends_with_its_reader`
and, in the `airk-cli` tests, `combined_reads::deleted_source_recovery`.

The owner lookup for missing exclusions can use the root witness and spelling
from the required group lookup. The registry reads these with the same
catalog revision as the membership page and releases the transaction before
the optional disk check. The full rule set determines whether an exclusion
exists, including rules beyond the first page. For a folder, the lookup
reads the saved source policy and uses the last recorded scan's root digest
for the current index incarnation. A later partial scan keeps that proof.
These observations write no registry or index data.

A repository rule reads the roster of its folder's publication. When that
folder's own lock is held, the failure is `SelectionContention`, and
`is_read_contention` counts it like a busy registry: the caller may read again.

## Agent availability

`agent_availability` has one row for each folder the owner has decided about. A
folder without a row is off. `set_agent_availability` replaces the row, its
reviewed roots (`agent_availability_roots`) and its exclusions
(`agent_availability_exclusions`) at `expected_revision`, which is `null` when no
row exists. Exclusions stay stored while the folder is off. Retiring the folder
deletes the row, so a folder that is added again starts off.

An enabled folder is withheld when its roots differ from the reviewed ones
(`roots_changed`), a root is another directory (`root_replaced`) or an excluded
directory is missing (`exclusion_missing`). A folder whose sources are changing
is withheld too.

Saving resolves each exclusion through the operating system and stores the
spelling the system returns, with the `RootWitness` of that directory, in
`agent_availability_exclusions.witness`. Two spellings of one directory are one
exclusion and refuse. Turning a folder on refuses an exclusion that is not a
directory the scanner can reach (`AvailabilityRefused::Missing`). Turning it off,
or saving it while it is off, asks nothing about any directory and never waits
for a drive: each exclusion is stored as it was given, with the witness that the
record already has for that spelling, or else without one. When
the current spelling or witness of a stored exclusion differs, as after a
case-only rename, the folder is withheld as `exclusion_missing` until the owner
reviews it. On a case-sensitive volume the spelling stays exact. Denial paths
and folder IDs stay in protected metadata.

When the owner saves such an exclusion again in the system's new spelling,
whether the folder is on or off, the earlier spelling keeps denying, because a
publication can still carry it.
`agent_availability_retired` holds it once for each registration that may
publish it (`holder`): the folder itself and every folder whose roots overlap
its root, or cannot be proved apart from it. The projection treats it as an
exclusion of the folder, for every registration. After a publication of a
holder, `record_location_reviews` observes it: the first publication observed
becomes the holder's `baseline`, and a later one with no file below the
spelling, where that holder would carry it, releases the holder. A publication
that cannot be read, or a holder that cannot be placed against the folder,
keeps it. The spelling stops denying when its last holder releases it.
Dropping the exclusion in a save that turns the folder on drops its earlier
spellings. A save that leaves the folder off keeps them all, and adds the
spelling of each exclusion that it drops, because without the directory it cannot
tell a dropped exclusion from one in another spelling
(`availability::keep_dropped`). While the folder is off it alone holds them and
no publication releases them: the folder is withheld as a whole meanwhile. The
next save that turns it on decides. Tests:
`availability::tests::an_exclusion_dropped_while_the_folder_is_off_ends_when_it_is_turned_on`,
`availability::tests::an_earlier_spelling_denies_until_each_registration_republishes_without_it`
and `availability::tests::an_off_and_on_edit_after_a_case_change_keeps_the_earlier_spelling`.

A denial covers every name that may name its directory (core
`AvailabilitySnapshot::permits`, and the projection of an outer exclusion into
an inner root): path components are compared as possibly one name when they
match ignoring ASCII case, when both have a character outside ASCII, or when
one is ASCII and the other can become it through canonical decomposition, full
case folding or a simple or full case mapping (the generated table
`airk-core/src/agent_availability/ascii_names.rs`, from
`scripts/dev/availability_names.py`, with its Unicode version). A character the
table cannot classify makes any two names possibly one. So a folder that is off
or unreviewed, or an exclusion, is denied in the spelling that a publication
carries even when the system now spells its directory otherwise, as after a
case-only rename above an off child or a replaced child root in another case.
The accepted cost: on a file system that matches names exactly, excluding
`build` also withholds `Build` from agents, and a name with a character outside
ASCII withholds every other such name at its position. Owner reads and group
rules compare names exactly. Tests:
`airk-core/tests/group_and_availability_rules.rs`
`a_denial_covers_every_spelling_that_may_name_its_directory`,
`read_scope_vectors.rs` `the_over_denial_of_other_spellings_is_for_agents_only`
and `availability::tests::an_off_child_stays_withheld_in_its_old_and_new_spelling`.

The effective limit covers every live folder at once. A folder that is off,
unreviewed or excluded stays withheld when an enabled folder contains it, in
either registration order. `catalog/containment.rs` compares directory objects,
not names. It reports every overlap it proves and, separately, any uncertainty
about a pair, even when an overlap of that pair was also proved. When a pair is
uncertain and the other folder withholds something, the folder is withheld
(`containment_unproven`). A pair is uncertain when either root has no known
identity (a link that leads nowhere, an unreadable directory), when a missing
root cannot be placed through an existing directory above it, when two names
differ only in case (or outside ASCII) on a file system that is not known to
match names exactly, and, on Linux and macOS, when a mount lies below either
root or a volume changes between a root and one it holds. Only Linux ext2,
ext3, btrfs and tmpfs without `casefold` are known to match names exactly;
ext4, f2fs and xfs can fold case without the mount table saying so, and drvfs
and 9p are never exact. On Linux the directory objects (device and inode) from
a root up to `/` decide which root holds the other, whatever names them. Two
roots are apart only when both mounts show the top of their file system, so
the objects are all of the directories above them, or when the file system
matches names exactly and their positions in it differ. The mount chosen for a
root is the top of the stack at its place, by mount and parent IDs. Its device
must be the device of the directory, no other mount in that stack may share
the device, and a mount hidden by a later one above it is never chosen;
otherwise the root has no known place. A mount below a root is found by name,
folding case unless the file system matches names exactly. On macOS it is found
through the directory objects above each mount point, and a mount point whose
objects cannot be read counts as below. Tests:
`containment::tests::a_mount_below_a_root_is_found_through_its_objects`, and on
Linux `positions_that_differ_only_by_name_are_proved_by_their_objects`,
`mounts_of_one_device_stacked_at_one_place_are_uncertain` and
`a_mount_named_through_another_spelling_of_the_root_is_below_it`.

A root with a mount below it, or without a known place, may show one directory
at more than one position below it. Such a root withholds itself
(`containment_unproven`) as soon as it withholds any branch: an exclusion, an
earlier spelling, or a folder inside it that is off or unreviewed, whoever
withholds that branch. This holds for a single registration too. Test:
`availability::tests::a_root_that_may_show_a_branch_twice_withholds_itself_when_it_excludes_one`.
The cases that need real mounts are listed for the phase pair in the T06c r3
receipt. The consequence for an owner is that a child folder must be on before
its content can be read through an enabled parent.

An apply of a group or availability edit, fenced or not, runs the operation
once in its IMMEDIATE transaction and compares the resulting preview identity,
which covers the record, the witnesses it observed and the impact, with the
preview the owner confirmed. The impact shows lists cut to their bounds, so it
also carries `effect`: the framed digest `airk/availability-effect/1` over the
complete effective limit, before and after, of the folder and of every folder
whose limit changes, and the saved window choices that start in any of them
(core `AvailabilitySnapshot::effect`). Any difference refuses as a stale review
(`FencePrepareRejected::StaleReview`, "catalog review stale") and rolls back,
so the rules, the fence revision and the receipt stay unchanged. Replay of a
completed request and atomic rollback are unchanged. A test-only hook
(`operations::IN_APPLY`) runs once inside the apply transaction, before it reads
anything. The review and the apply of
an availability edit that turns a folder off compute the impact from the saved
rows alone: which paths lie below each other, and which folders are on. Tests:
`availability::tests::a_root_replaced_after_the_preview_makes_the_apply_stale`,
`availability::tests::a_change_before_the_apply_that_the_summary_hides_makes_it_stale`,
`availability::tests::turning_a_folder_off_never_asks_about_a_directory`
and `groups::tests::a_root_replaced_after_the_preview_makes_the_group_edit_stale`.

A registry call that depends on registered directories takes its answers from a
`Look` (`catalog/look.rs`, `ServiceRegistry::with_look`). The look is made before
the call, with no transaction open. In its transaction the call reads the current
rows and asks the look about the directories that they name. What the look does
not hold ends the call with `LookMissing` and nothing written; that is a transient
(`source_scope_retryable`), and `look::looking` looks once more and repeats the
call. So a look can never answer for rows that it was not made for. It proves the
directories as they were after the call was asked for. What changes on the disk
between the look and the commit is found by the next read, which looks again. An
apply whose look no longer fits the rows is a stale review. Without a look, as in
the maintenance of the service, a call asks the file system on its own thread. The
edits of a group and the changes of sources still do.

A prepared change that lets agents read a folder and that is still pending when
the service starts is taken back (`catalog_withdraw_fence`): nothing of it was
applied, no grant of the earlier process is left, and the new one has not looked.
Its receipt is gone and the owner reviews it again. A pending change that withholds a folder
is finished as before. Tests:
`look::tests::an_attempt_is_repeated_until_its_look_holds_everything`,
`look::tests::an_answer_for_several_questions_gives_each_of_them_its_own`,
`availability::tests::a_look_answers_only_for_the_rows_that_the_call_reads`,
`availability::tests::what_moves_after_the_look_of_an_apply_is_found_by_the_next_read`,
and in `airk-catalog-control`
`catalog_coordinator::tests::availability_looks::a_service_that_starts_takes_back_only_a_change_that_lets_agents_read`,
`a_pending_change_is_finished_with_the_look_of_its_admission` and
`a_connection_is_proven_against_the_look_before_it`.

`agent_availability_fence` has one row and one revision for the whole service.
Triggers advance it on every write to the availability tables (a recorded
baseline of an earlier spelling changes nothing that is read and is exempt), when a
source root is added, enabled, disabled or removed, and when a folder's active
registration, tombstone or source import state changes. A reader takes the
revision and the limit from one snapshot and compares the revision again before
each delivery. A change to a withheld registration therefore also ends a read
that began before it.

## Reviewed root

`RootWitness` is the framed digest `airk/source-root-witness/1` over the
canonical bytes of `airk_process::root_identity::RootIdentity`: the resolved
path, the volume, the native directory ID and the creation time. If a parent
directory is replaced while the identity is read, the result does not match the
next reading, so the owner is asked again. Nothing is accepted by mistake.

| Platform | What the identity supplies | Known limit |
| --- | --- | --- |
| Windows, NTFS and ReFS | 128-bit file ID and creation time | NTFS can give a directory that is recreated under the same name within seconds its earlier creation time. The file ID still differs |
| Windows, other file systems | 64-bit file index and creation time | On FAT the index can change without a replacement, which asks the owner again |
| macOS, APFS | inode, which is not reused, and creation time | none known |
| Linux with a creation time | device, inode and creation time | The device number of btrfs, overlay, NFS and device-mapper mounts can change after a restart, which asks the owner again |
| Linux without a creation time | device and inode, with the time marked unsupported | A replacement that receives the same inode cannot be told apart |

The path in the witness is the canonical path that the operating system
returns. A case-only change means a change in that path: on a case-insensitive
volume, renaming a directory so that only its case differs changes the path and
asks the owner again, while another spelling of the same unchanged directory
does not. The macOS line covers APFS only; other macOS file systems are not
characterized.

## Installed locations

The service owner records the five active locations of its verified installation
(program, data, state, cache and logs) in `service_installed_locations` under its
lease. `source_isolation::validate_mode` compares every proposed source, the
primary and each added one, with all five in both directions. It runs when a
change is reviewed and again when it is committed and refuses with
`index_setup_paths_overlap`. Each pair is compared by saved path and by one
native observation shared with `catalog/containment.rs`: links, junctions and
other spellings resolve, a location that does not exist yet is placed through
its nearest existing directory, and any relation that cannot be proved refuses,
as for a network or FUSE source on a local installation. Index storage
itself normally lies in the data location and is not part of this comparison. A
development registry has no such rows.

## Bounded operation records and dead files (change-log entry 68 part 4)

The user's record cleanups of 23 November 2026 (local trust plan, decision 3)
bound the catalog's operation records. This build was never deployed beyond
its author's machine, so no backward compatibility is owed for them. No table
schema changes; only rows and dead files are deleted.

- **Receipt pruning** (`catalog::record_pruning`). `index_operation_receipts`
  admits at most 1,024 rows and previously evicted none, so the catalog refused
  every change after about 1,024 changes. The request-epoch pass
  (`request_epoch`, and the supervisor's `maintain_job_receipts`) now runs a
  catalog pass inside the job-receipt pass's immediate transaction. From 896
  rows it keeps every receipt the checkpoint's terminal classifier
  (`checkpoint::receipts::terminal`) calls unfinished, every terminal receipt a
  live reader needs, and the newest 256 other terminal receipts of the
  `catalog_management`, `catalog_management_fenced`,
  `catalog_source_completion` and `catalog_index_setup` kinds. Protected
  readers: retirement evidence (a `RetireIndex` fence while its definition is
  retained), source-change recovery (a begin until its completion is
  applied) and the current source policy's fence. When a receipt is deleted the request epoch
  rotates, as for job receipts, so its key expires explicitly
  (`catalog request key expired`) and is never replayed. 256 is far beyond any
  retry window (a retry comes from its own caller within seconds) and leaves
  room under the cap for the bounded protected owners. Readers checked:
  retirement evidence, source-change discovery and recovery, the checkpoint
  capture and the source policy parent read. Test:
  `operations::tests::more_than_1024_catalog_mutations_succeed_and_unfinished_receipts_survive`.
- **Retired definitions** (`retirement_evidence::delete_retired_definitions`).
  A tombstoned `index_definitions` row is deleted once its retirement cleanup
  is acknowledged: its complete `RetireIndex` fence is applied, no fence is
  pending, its registration is gone or kept unregistered with its cleanup guard
  cleared, and `service_removed_projects` holds its exact cleanup identity. A
  folder whose index is retained keeps its row until the purge is complete. A
  definition still named by a context default, a source policy or an enabled
  source stays. A group rule does not keep it: the rule stays as
  `folder_removed` after the definition is gone. Its sources, aliases,
  description and the retained registration go with it; a registration that
  anything else still refers to keeps both (the foreign-key refusal rolls that
  one back). The removal history stays. Afterwards its retirement evidence
  answers none, and its fence is ordinary prunable history. For uninstall
  storage checks, `project_removal_complete` recognizes an inactive
  registration with a cleared cleanup guard and an exact removal receipt.
  Readers still use the retained registration for source overlap checks. Test:
  `source_change::tests::retirement_evidence::acknowledged_retirement_cleanup_deletes_the_tombstone_and_frees_its_fence`.
- **`index-catalog-genesis.json`** uses schema 4. Its row fingerprint covers
  every catalog table of registry schema 15. An earlier receipt, including one
  that recorded a backup, refuses and is left unchanged; first start reports it
  as `catalog_genesis_refused`.

## Stable committed registry observations

Management observations compose read-only operations in one deferred
snapshot under the original deadline. The read pins its committed view
after admission, so commits that completed before the request are visible.
Component reads share that snapshot, including nested page and receipt
reads. An overlapping WAL commit does not invalidate the in-flight view.
The next observation opens its own view and sees the later commit.
Saved connections are query-only and never acquire writer admission.
A composed snapshot requires an idle connection. It rolls back on success,
error or panic, leaving any transaction already owned by the caller alone.

Opening a current, initialized registry validates the compiled recovery,
removal and audit tables without rewriting the schema version. The watch outcome backfill checks for a missing or stale saved
outcome before acquiring the writer. It reselects the latest terminal
source job inside the write and preserves a newer saved outcome.
Idle maintenance checks look for obsolete plan work before acquiring a
write reservation and recheck membership when settling it.

Integrity observation reads and compares the retained index witness before
reserving the registry writer. An identical intent skips the write. A changed
intent is saved only while the exact lease, prior intent and blocked witness
still match. SQLite protects that commit atomically. The service bounds
SQLite busy waits for each management or maintenance turn
and inherits the earlier deadline through nested saved opens. Outside a
bounded turn, the registry uses the two-second per-wait cap.

### Automatic integrity check yield and suspension for folder changes

Under [decision 194](../../../../../docs/campaigns/workbench-v2/decisions.md),
automatic integrity checks (`service_background_audit.manual = 0`) yield to
reviewed folder changes (`ChangeIndexPolicy`, `BeginIndexSourceChange`, and
`catalog_resume_policy_job`) while keeping registry schema 15 unchanged:

- **Optional intent metadata.** The private `Intent` JSON gains two optional
  fields (`suspend_until_ms` and `yield_job`, omitted when `None`). Retained
  schema 15 intents without those fields deserialize cleanly and round-trip to
  identical bytes.
- **Bounded suspension.** A successful folder-change review or draft suspends
  starting new automatic checks for `REVIEW_AUDIT_SUSPEND_MS` (120 s); a
  pre-apply yield suspends for `APPLY_SUSPEND_MS` (15 s). Live suspension also
  blocks selection and exact claim (`claim_job` and `claim_job_id`) of any
  automatic check that is already waiting (`manual = 0`), while manual checks
  (`manual = 1`) remain eligible. Suspension works for folders with an existing
  intent, with `intent IS NULL` (when not user-stopped), and with no audit row
  yet, without touching user-stopped cohorts (`next_ms == i64::MAX`). Re-arming
  (`arm_existing_lexical_audit`), head advances (`retain_lexical_repair_head`),
  and intent rewrites (`observe_retained_audit_index`, `finished_query`)
  preserve active suspension and yield state. A fresh worker joining a live
  running service preserves live suspension; `recover_committed_jobs` clears an
  in-flight suspension only when a running automatic check was actually
  interrupted by worker loss, and service startup (`record_service_instance`)
  clears stale suspensions across healthy projects while isolating and
  diagnosing any damaged/undecodable schedule row without rewriting its bytes
  or blocking startup or healthy `due_automatic_audits` selection.
- **Waiting and running automatic checks.** Before yielding a running automatic
  check, `CatalogApply` checks saved replays and refuses stale
  `expected_catalog_revision` with `catalog_revision_changed` without canceling
  the running check. Waiting automatic checks are canceled inside the
  folder-change commit transaction while leaving the audit cohort enabled and
  due. Running automatic checks are asked to yield for that exact job
  (`yield_job` + `service_job_cancellation`), woken immediately in the
  supervisor, and interrupted inside SQLite's `verify_snapshot` via
  `progress_handler` with `AuditDrainProof` (never `PrivateIntegrityFailure`).
  Every stop-wait registry poll and suspension cleanup is bounded by the
  remaining wait budget; on timeout, `SourceChangeBusy` uses the last observed
  job without reopening the registry, while a check observed as settled still
  allows the change to proceed (the fence and apply transactions recheck).
  Promoting that exact job revokes its yield cancellation and blocks the change;
  if the job finishes or fails on its own during the wait, the change proceeds
  and the schedule stays due.
- **Exclusion job cancellation (Decision 197).** User and agent cancellation
  requests (`ControlMethod::Cancel` and `ControlMethod::CancelPending`, via
  `request_user_cancellation` and `cancel_user_pending`) atomically inspect job
  state inside one `Immediate` transaction and refuse waiting or running
  `ApplySourcePolicy` jobs with `exclusion_job_not_cancelable` without modifying
  job state or `service_job_cancellation`. Already-ended exclusion jobs and all
  other `Configure` jobs keep their present behavior. Service stop, worker loss
  (`recover_committed_jobs` resets interrupted exclusions to `pending` up to 3
  attempts, then `failed` with `configuration_outcome_unknown_reinspect`),
  watchdog drain, and folder removal (`RetireIndex`) remain unaffected.
  A retained reader that blocks the native publication gate defers the same
  exclusion job using its existing three-attempt budget. The accepted deny and
  operation identity stay in force while the worker waits for another attempt.
- **Settings diagnosis (Decision 205).** Setup may inspect an existing private
  control directory without creating ownership files or opening the source
  database for write. Match all existing service and worker locks and the
  SQLite main-file lock before classifying damaged bytes. A missing main file
  with an owned write-ahead log is damage, and other surviving settings files
  are reported with a missing result. The WAL is read on a bounded private
  copy so the original shared-memory read marks stay intact. Setup
  canonicalizes the scratch directory before SQLite opens the copy. SQLite
  still refuses linked paths. A stopped
  database that passes the usual registry checks without either WAL sidecar
  is healthy. A missing WAL with its old shared index still present, or a
  stable WAL whose bytes fail the native damage checks, is reported as
  damaged after the existing locks are verified. Ambiguous I/O, ownership
  and unsupported journal formats are refusals. The diagnosis grants no
  permission to move or recreate a folder.
- **Blocking work.** User-started checks (`manual = 1`), indexing, rebuilds,
  configuration changes, and other accepted work still refuse folder changes
  with `SourceChangeBusy`, carrying bounded optional `jobs` (up to 16),
  `jobs_truncated`, and `automatic_check_stop_timed_out`.
- **Tests.** `schema_15_intent_without_optional_fields_round_trips_byte_identically`,
  `suspension_blocks_audit_start_with_intent_null_intent_or_missing_row_and_expires_after_review`,
  `rearm_new_head_and_intent_rewrites_preserve_active_suspension_and_yield`,
  `yield_is_tied_to_exact_job_for_promote_finish_and_fail`,
  `process_stop_between_yield_and_apply_recovers_reopened_store_and_keeps_check_due`,
  `automatic_verify_interrupts_inside_sqlite_integrity_step_with_drain_proof_and_no_damage`,
  `live_suspension_blocks_waiting_automatic_check_claim_and_survives_worker_join`,
  `damaged_audit_row_does_not_block_service_start_or_healthy_due_audits`,
  `waiting_automatic_check_yields_in_policy_apply_and_resume_while_manual_check_blocks`,
  `waiting_automatic_check_yields_in_source_change_while_manual_verify_blocks`,
  `service_restart_continues_interrupted_exclusion_until_retry_limit_and_retire_succeeds`,
  `source_and_policy_preview_succeed_while_collection_writer_lock_is_held`,
  `folder_change_preempt_waits_for_running_automatic_check_and_reports_timeout_when_stuck`,
  `stale_folder_change_refuses_before_canceling_running_automatic_check`,
  `stop_wait_bounds_registry_reads_uses_last_seen_job_and_settled_allows_apply`, and
  `cancel_and_cancel_pending_refuse_exclusion_job_until_ended`.
