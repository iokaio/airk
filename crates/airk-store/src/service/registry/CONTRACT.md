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
revision, `index_setup_storage_occupied` means occupied storage, and
`index_setup_already_registered` means an existing identity or registration for
the requested binding. Draft retains its path and alias refusal codes.

A source policy names the canonical source folders of its index and stays after
its last exclusion is removed. Adding or removing a source folder of such an
index is refused with `source_folders_fixed_by_exclusion`, and nothing changes.
Regression: the end of
`native_unblock_review_recovers_terminal_pending_trim_without_requalifying_removed_selector`
in `airk-catalog-control`.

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

## Worker recovery accounting

A recovery failure updates one project budget for the current engine and
reads the resulting count inside the same transaction. The increment
becomes observable only after commit. A failed transaction leaves the
previous durable count available for reconciliation.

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

The logical checkpoint reads one committed SQLite snapshot. A portable backup
pins its source through the SQLite Backup API and finishes as one DELETE-mode
file. Stopped WAL recovery authenticates both retained byte images and checks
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
and catalog revision and requires the named Project to cover every enabled root
with a whole-root subtree atom. A project with a narrower scope, an inactive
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
A saved open scopes validation only. Multi-statement readers use
`with_saved_before` so the scope extends through status stamps and project
lookup, HTTP catalog readiness and pending fences, and grant catalog details.
The checkpoint capture retains its five-second scope through transaction
commit. In-place setup uses the same bounded, pinned publication readers to
check the activated catalog and retained index formats. The check reads
metadata without capturing history, provisioning storage, or opening source
files. A registered binding or a backing with a live catalog index must pass
the publication check. A refusal names the index, or the collection for a
registration without a catalog index. An inactive binding with no live index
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

The service does not schedule semantic setup. New registries omit the
retired `service_provider_drains` table. Existing drain rows and
`provider-completions/` files remain outside service admission and recovery.
A checkpoint may retain the legacy table's schema commitment with no row
observation. Installer replacement owns termination of predecessor images.

## Bounded lexical check in automatic Verify

The existing automatic Verify lane can check up to two authorized files per
turn with a 250 ms cooperative probe window. The live worker remembers up to
32 changed paths from ordinary indexing publications and checks them before
rotating older paths in the same collection. The worker holds the cursor
in memory. It checks each candidate against a single selected publication
and resets the roster when the selected incarnation changes.

The probe can restore one completely absent FTS row from authenticated
retained UTF-8 extraction. It checks the selected directory, live project
epoch, audit cohort, source-policy fence, saved settings, scope, committed
publication and old lexical commit. The transaction checks independent
positive and no-match controls. The owner reopens ordinary lexical retrieval
on the new publication to confirm the expected citation. The running
automatic cohort can then update its existing retained intent to that exact
successor, so the repair publication does not by itself re-arm the same
audit. A foreign intent stays owned by its existing publisher.

An in-memory Search nomination can advance the existing same-head intent
when that intent is active and eligible. The worker uses its real project
lease at its existing idle wait boundary. The intent keeps its bounded
payload. Stop, pause, blocked and in-flight states keep their existing
meaning. Before a repair, Verify reselects and independently proves the
same artifact, source, row identity and scope under the current authority.

Ordinary physical Verify retains its recovery and cancellation path. The
probe does not clear sticky damage or change an approved maintenance plan.
Its work window uses cooperative checks around acquisition and SQLite
operations. Full synchronous commit has no foreground time guarantee.
There is no new control shape, durable ticket or persisted schema.

## Reviewed-grant removal upgrade (change-log entry 68 part 3)

The user decided on 23 November 2026 to remove reviewed catalog grants
entirely. The build that wrote them was never deployed beyond its author's
machine, so their application records are deleted on upgrade rather than kept
readable. The terminal catalog layout has no grant tables
(`index_access_grants`, `index_access_memberships`, `index_access_scopes`),
no `legacy_index_projects`, no `index_context_imports` and no
standalone-adoption tables (`index_adopted_authorities`,
`index_adopted_configuration_claims`); fresh registries never create them.
It is identified physically, as the description layer was: the authority and
policy markers are unchanged, and every predecessor layout (authority 0 or 1,
policy 1 to 4, with or without descriptions, and the recognized adopted
layout) is recognized from its frozen DDL (`service_catalog_schema_v12.sql`
and the authority and adopted SQL) and refused by ordinary readers with the
typed `CatalogUpgradeRequired`.

`ServiceRegistry::open` (read-write) runs `catalog::grant_removal::upgrade`
after the incarnation check and before any stored record is decoded, in one
immediate transaction: it deletes the saved records only a grant-bearing build
decodes (`RECORD_REMOVALS`: fenced `create_grant`/`revoke_grant` receipts,
completed authority fences whose proof names a grant-scoped ref, and reference
refresh jobs with their cascaded rows), drops `REMOVED_TABLES` children first,
and requires the result to equal the terminal layout of the same policy level.
An unfinished fence that still waits on a grant-scoped ref refuses with
`CatalogUpgradeBlocked` and changes nothing. A second open finds the terminal
layout and does nothing. Read-only opens never upgrade. Another removal is one
more entry in either list plus its regression in `grant_removal/tests.rs`. The
schema-identity check is extended to the terminal layout, never relaxed;
`fixtures/schema/airk-state-1-terminal/` (derived by
`scripts/dev/derive_terminal_registry_schema.py`) retains the terminal
schemas.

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
  `runtime_contract::required_capabilities` (the pruned rows lower no
  recorded schema; `user_version` keeps it), retirement evidence,
  source-change discovery and recovery, the checkpoint capture, the source
  policy parent read; `adopted_authority.rs` was
  removed in part 3. Test:
  `operations::tests::more_than_1024_catalog_mutations_succeed_and_unfinished_receipts_survive`.
- **Retired definitions** (`retirement_evidence::delete_retired_definitions`).
  A tombstoned `index_definitions` row is deleted once its retirement cleanup
  is acknowledged: its complete `RetireIndex` fence is applied, no fence is
  pending, its registration is gone or kept unregistered with its cleanup guard
  cleared, and `service_removed_projects` holds its exact cleanup identity. A
  definition still named by a membership, a context default, a source policy
  or an enabled source stays. Its sources, aliases,
  description and the retained registration go with it; a registration that
  anything else still refers to keeps both (the foreign-key refusal rolls that
  one back). The removal history stays. Afterwards its retirement evidence
  answers none, and its fence is ordinary prunable history. For uninstall
  storage checks, `project_removal_complete` recognizes an inactive
  registration with a cleared cleanup guard and an exact removal receipt.
  Readers still use the retained registration for source overlap checks. Test:
  `source_change::tests::retirement_evidence::acknowledged_retirement_cleanup_deletes_the_tombstone_and_frees_its_fence`.
- **`index-catalog-upgrade.json`** is preserved without reading its contents.
  An unfenced receipt grants no authority. A predecessor receipt under an
  owner fence refuses startup and directs the user to fresh setup and rebuilding
  every index.
- **`index-catalog-genesis.json`** uses schema 2 with row fingerprint
  `airk/catalog-legacy-rows/2`. Genesis emptiness and fingerprinting skip
  the retired `service_provider_drains` table. Earlier receipts and schema-11
  backups remain unchanged. An unfinished schema-1 operation refuses with the
  same fresh-setup and rebuild instruction. A settled schema-1 receipt retains
  read-only validation of its completed native identity.

## Split-written catalogs (decision 85)

Index split was removed on 6 December 2026. Only an accepted split wrote
policy contracts 2 to 4 and the `index_split_*` tables. `refuse_retired_policy_marker`
reads the marker as a bare integer before any schema, shape, migration or record
processing; `validate_existing`, `validate_catalog_layout` and `state` call it
first, so every open path (saved reader, writable open, upgrade step and the
service's catalog bootstrap) returns the typed `catalog::SplitCatalogRetired`
with code `index_catalog_split_retired` for any contract of 2 or higher and
touches no file. Catalog opens have no other typed newer-format refusal, so
contracts above 4 get the same error. A split table under marker 0 or 1 is
refused the same way before shape matching. The installer's
`RequiredCapabilities::require_supported` classifies the marker first: 2 to 4
return `SplitCatalogRetired`, and above 4 return its existing
`RuntimeContractUnsupported`. Tests:
`catalog::tests::ordinary_opens_refuse_pending_or_unknown_catalogs_without_mutating_them`
(contracts 2, 4, 5 and `i64::MAX`, a foreign table that would fail shape
matching, and contracts 0 and 1 still opening) and
`catalog::tests::split_written_policy_two_catalog_is_refused_typed_and_left_unchanged`.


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
removal and audit tables without rewriting the schema version. The
reviewed-grant upgrade acquires an immediate transaction only when a
predecessor layout is present and confirms that layout inside the
transaction. The watch outcome backfill checks for a missing or stale saved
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
