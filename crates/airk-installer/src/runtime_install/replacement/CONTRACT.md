# Replacement removal and interrupted predecessor transactions

Owner: `airk-installer::runtime_install::replacement`.

An explicit install starts with fresh state, including a reinstall of the
identical build. Default placement uses the current layout. Setup inspects the
prior layout only to plan and resume removal of authenticated AIRK locations.
It applies the exact predecessor identity shown in the plan under the
replacement lock. Original source files stay in place. Reconnect operations
on the selected runtime leave it running with its existing state.

Decision recorded 15 November 2026 before dependent implementation. Existing
replacement admission, expected-predecessor, source/read-only preservation,
receipt and directory/image identity rules remain unchanged. Exact-handle
predecessor termination remains the existing owner, including unresponsive
predecessors; this change adds no new graceful-shutdown authority path.

After verified process termination and executable image exclusion, the initial
unfrozen path and pending-operation resume settle the existing WAL or rollback journal
through Store's `recover_existing_after_stop`. Before that call the installer
acquires the actual native ServiceLease for the exact admitted control root and
uses the original expected namespace. Store alone performs SQLite rollback;
`open_saved` remains read-only. The lease stays held through complete read-only
roster recapture and is released before directory moves. The recaptured roster
must equal the admitted source/data/control/namespace roster before freezing or
removing any location. Recovery/lease/namespace refusal leaves all source and
owned location names untouched and retains the pending operation for diagnosis.
Only interrupted private derived registry bytes may be rolled back. No source
file is written; no new schema, wire shape or receipt/digest format is added.

When a predecessor stops while publishing quota metadata, Store inventories
bounded scratch and unmatched empty reservation leases for retirement under
the same file identity and exclusive-lock checks. Bounded malformed
legacy reservations are reported on standard error and retired as opaque
owned files. Scratch and malformed reservations contribute no credit or
staging authority. See the [Store quota publication contract](../../../../airk-store/src/store_fs/CONTRACT.md#quota-reservation-publication).

Focused regressions use a real SQLite-produced spilled uncommitted transaction
image, preserve the native readonly refusal, and exercise initial and resume
recovery plus live-owner refusal before any rename/purge callback.

Before any original SQLite recovery, Store recovers bounded private copies of
both exact DB/journal byte images and runs the same existing-schema and actual
SQL namespace validation there. A foreign database beneath an otherwise matching
owner refuses with original DB/journal bytes unchanged. Actual file IDs and
bounded bytes are rechecked against retained handles/path objects before the
original recovery under the still-held ServiceLease. Preview scratch is owned
by the private native control root and is never persisted as registry authority.

## Registry files during replacement

[Decision 91](../../../../../docs/campaigns/workbench-v2/decisions.md) makes
the 1.9 registry a WAL file set. After excluding the preceding owner, Store
validates the recovered state and checkpoints the committed WAL. Freeze and
resume verify the stopped file set before moving tracked locations. The
checkpointed database is sealed by digest. The empty WAL and owned, bounded
shared index stay with that database when keeping data. When removing a
directory, cleanup retires these leaves within that exact directory. Portable
registry backups use the SQLite Backup API and contain one DELETE-mode file.
