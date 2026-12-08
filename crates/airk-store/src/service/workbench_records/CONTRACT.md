# Workbench local record store · airk.workbench.store/2

The resident service owns the data and authorizes access. The database,
schema, row validation and transactions are owned by
airk-store::service::workbench_records. Core owns the
[versioned payloads](../../../../airk-core/src/workbench_records/CONTRACT.md).
The repository holds private Workbench data in the admitted per-user
installation's control root, under workbench-records/records.sqlite3.
It has its own version and storage lifetime. It does not read, change, or
discover an airk-state/1, predecessor Workbench, or vendor history store.

## Store identity and rows

Use bundled SQLite. The [service admission
adapter](../../../../airk-service/src/workbench_records/CONTRACT.md) binds
an authorized control root and supplies a pinned owner-private directory
handle and the native file privacy check. Store uses its descriptor-relative
filesystem primitives for exclusive staging and publication. Store validates
the opened directory's identity against the named directory before SQLite
opens the fixed path. The database and any SQLite
sidecars stay in that directory. Database opens do not take an arbitrary
caller-supplied filename. A native reader bound to the same admitted
installation uses the same repository path and rules.

The current version is **airk.workbench.store/2** in the singleton wb_format
row. The reader and writer require that version. A writer can initialize an
absent store. Bootstrap a
complete database under an owner-private staging name, close and flush it,
then publish through the pinned parent's native no-replace operation. If
another writer wins publication, open and validate that winner. A crash in
staging cannot leave an incomplete database at the authoritative name. An
existing file with an absent, unknown or malformed marker, or an
incompatible table layout, is refused. No initialization, conversion or
replacement is attempted for such a file. An unknown payload version or
digest mismatch is a read error, distinct from absence. Logical reads do not
create a store. SQLite may perform recovery of its own rollback journal in
an already admitted existing store.

The [retained version 2 fixture](../../../tests/fixtures/workbench_records/store-v2.sql)
defines the table fields, key order and constraints. Tests check it against the
current bootstrap layout. The
authoritative data consists of the version marker, per-class policy rows,
sequence heads, record rows and trail rows. The relational keys and sequence
hold scope, identity and order. A record class and trail session/sequence
must agree with the corresponding JSON fields. payload_json stores the
exact Core envelope bytes. payload_sha256 stores the raw 32-byte Core
framed digest over those bytes. There is no other hash input or
whole-database digest. A sequence head remains authoritative after expiry
or deletion of its trail rows, so the next append cannot reuse a sequence.

Secondary search, filtering and link indexes are rebuildable from these rows
and have no exclusive copy of payloads, policy, or identity. The 1D path
needs only ordinary SQLite key and uniqueness indexes. A rebuild cannot
restore expired or removed rows or create evidence for unresolved references.

## Writes, retry and recovery

Use a five-second SQLite busy timeout and immediate write transactions. Use
rollback journaling with journal_mode DELETE and synchronous EXTRA for the
local filesystem. Publish acceptance after commit. A crash before commit
exposes no partial batch and consumes no sequence. A crash after commit can
lose the reply while leaving the committed payload available to a fresh
reader. An unsuccessful write or busy database returns a failure to the
native caller. The caller may retry the same ID after an uncertain delivery.
A read sees one transaction snapshot, including all records in a disposition
write, or none of that write.

The next sequence for an index and session is assigned in the append
transaction, starting at 1. A matching trail ID returns
the original sequence, accepted capture and retention for a retry of the
same observation. The native append reply is metadata only. Match caller
fields at the narrower of the original and currently admitted captures.
When current capture is outline, a supplied trail text field is refused,
including on retry. An earlier full-text row can therefore be retried
with null text, and its existing bytes and digest are preserved. An earlier
outline row stays outline. Service-assigned sequence, save time and retention
do not participate in comparison. Record retries likewise compare retained
input at the narrower capture and return acceptance metadata. Reuse with
different retained input is an identity conflict. A retry never renews
retention or backfills an omitted attachment.

The minimum disposition write takes a review note and its selected-evidence
rows with stable caller-supplied IDs. It accepts the enabled disposition and
its admitted evidence in one transaction. The service stamps its record references with
the exact retained evidence IDs and their locators, without embedding excerpts. If the evidence class is disabled, its
new rows and their links are omitted and the result identifies the
omission. If the disposition class is disabled, the disposition operation
returns recording off before touching the supplied evidence. If a retry
finds the disposition already accepted, it returns the original acceptance
and link set without attaching new evidence. It compares retained input
and never replaces an accepted note. The minimum read opens the note and its
references using the original scope and IDs. It returns retained evidence
within the same snapshot, with typed expired or missing outcomes for
individual references. Actual source revalidation and cross-transport
admission belong at the later read surface.

## Reviewed Activity removal

Only the reviewed index and session's trail rows participate. The plan
validates each stored row and exact locator, binds the authoritative sequence
head and compact ordered row digests, and refuses sessions beyond the
4,096-event review limit. Apply obtains the caller's catalog admission before
opening SQLite. It checks the reviewed snapshot and removes the rows in one
immediate transaction. Commit completes while the catalog permit is held. It keeps the sequence head, other sessions and
other record classes. Cleared evidence references may resolve to missing.
An absent database or invalid review cannot initialize or change the store.

## Policy and disclosure

An absent class-policy row uses the enabled class default and days_90
retention. Capture defaults to outline for Activity and Conversations, and
full text for Saved query and Reusable read plan. Each supports independent
capture and retention. The native repository
expects the service caller to supply an admitted index and roots, and to
allow recording for that scope.
In the resident service the native admission adapter supplies a single
AgentSettings snapshot for capture and retention. Apply it within the
transaction to each written class. The database row supplies the class
enable flag. Read snapshots use the same effective Activity capture.
[Settings owner](../../../../airk-core/src/agent_assist/CONTRACT.md#workbench-v2-settings)

Policy reads, setting changes, write admission, deduplication and sequence
allocation are serialized with the affected write. Disabled class admission
returns recording off before evaluating or serializing submitted content.
At outline capture, the service refuses trail text and projects conversation
text fields and the attachment hash to null before writing or hashing.
A refused attempt creates no payload row, sequence allocation, retry entry,
search index entry, or text hash. Turning a class off stops new writes.
Existing records keep their accepted retention policy and remain subject
to separate review and removal. This also preserves the Phase 0 deletion
preview requirement. [Surface inventory](../../../../../docs/campaigns/workbench-v2/phase0/surface-inventory.md)

Native reads suppress expired payloads at the acceptance-time deadline.
Removal and expiry cleanup are separate from class configuration. Once a
row is physically removed and no longer present for lookup, an unresolved
reference is missing. A surviving reference retains its locator and
the evidence expires on its own schedule. Recipe removal requires a preview
of the record's exact payload digest. The removal transaction verifies that
digest, deletes the row and retains its opaque index and record ID so a delayed
save retry cannot restore the deleted recipe. A caller uses the original IDs
only while retrying within the accepted record lifetime.
Record types and reopen never confer access to a source, an unrelated scope,
or a saved vendor session. Public loopback handlers get a separate approved
projection. The private DB and conversation data have no public transport
in 1D.

## Focused evidence

The minimum integration uses an invented private installation. It writes a
disposition and its evidence, then reopens them through native service reads
in the original process and a fresh process. The focused suite also exercises
concurrent append, abrupt writer exit, retry after commit, payload and store
version refusals, and direct database inspection after a class is disabled.
A SQL fixture generated from the retained logical layout tests the current
format independently of initialization code. Run from the repository root.

```console
cargo clippy -p airk-store --no-default-features --lib --tests --locked --timings -- -D warnings
cargo nextest run --profile ci -p airk-store --no-default-features --lib --locked --timings -E 'test(service::workbench_records::) - test(service::workbench_records::tests::child_worker)'
```

The selected tests launch the child worker in isolated test installations.
The child verifies the same native repository path after process exit.
Installed journeys and transport parity have separate evidence.

## Read snapshots

One logical read pins one admitted SQLite snapshot and samples a fresh page
time. A trail scan visits at most 256 rows in sequence order between the
examined position and the first-page sequence fence. The fence uses the
stored sequence head. Store verifies each read row against the relational
keys and framed payload digest. The read owner applies scope, visibility,
expiry and response limits to the snapshot, including reference targets.

## Project dispositions

The record list snapshot scans admitted storage indexes by the existing
`(index_id, id)` primary key. It visits at most 256 rows across indexes
per page. The service owns filtering, per-row scope, disclosure, omissions
and keyset continuation. The scan uses the existing storage schema.

A project disposition uses the existing save_disposition transaction. The service supplies the owning record scope and a citation check for each selected locator. A changed or unavailable live publication supplies snapshot status under decision 69. An authority or integrity failure rolls back the save. Each evidence row retains its index and captured locator. On reopening, allow the lookup of a retained evidence row only after admitting its locator in the current project. Its freshness status is returned alongside it. An inadmissible locator returns only the opaque citation ID and typed reason.

Decision 63 retains one storage index per session and the explicit evidence index on each locator. The project append validates current root admission on both new rows and retry candidates. An individual portable conversion of an event citing another index returns `multi_index_export_unavailable`. Bulk selection counts each such row as an anonymous `outside_scope` omission and continues with eligible activity. [Portable transfer](transfer/CONTRACT.md)

A trusted process observer can prepare its draft at the capture level admitted by the write transaction (decision 65). Disabled activity bypasses preparation. Outline clears the observed statement before validation, allocation and hashing. Ordinary append callers still supply a complete draft and retain the existing outline validation.

## Catalog and records lock order

When an operation needs catalog admission and a records transaction at the same time, the service acquires the catalog permit first. The repository opens SQLite inside that permit and releases the transaction before returning. This order covers append, reviewed trail removal, direct session scans, scoped record and recipe writes, and the final policy and expiry check for a native export. Locator validators inside a record transaction use already admitted roots and pinned publications. Store retention checks, class policy, recipe tombstones and archive cleanup run against their own databases. They never acquire the catalog mutex.

## Case witness receipts

Decision 60 admits the [v2 case witness envelope](../../../../airk-core/src/workbench_records/CASE_WITNESS_CONTRACT.md)
in existing trail rows. The payload digest applies the exact row's envelope
domain. The SQLite schema, v1 trail rows and v1 Decision and SelectedEvidence
rows retain their formats. A case event accepts only the internal native
case-witness append, after the resident record owner admits all constituent
inputs and verifies the output from the one reserved run. A generic draft
or import cannot write the case variant. Link resolution uses a single
snapshot and the owning index for the Decision, evidence and exact trail ID.

The opaque output locator resolves only under the pinned private Workbench
record directory, never through an arbitrary filename. A reserved run gets
a fresh private staging file below a new directory named by its run ID.
Create both exclusively using the existing no-link and owner-private rules.
The service holds an exclusive private reservation marker on the original
connection. Cleanup checks that marker before touching staging or output.
The existing catalog admission gate serializes the bounded output census
and reservation. The producer writes the fresh stream, flushes it and publishes at the fixed
name without replacement. The service verifies that file and appends the
receipt only after output publication and the Activity admission check.
There is no visible receipt for staging contents. A crash or refusal after
publishing the output may leave unreferenced bytes. Native cleanup can
reclaim those bytes only under the original fixed root, after excluding
live reservations and checking for the committed trail reference.

Activity expires and is removed under the existing policies. Reclaim its
associated output following a successful row removal or when reconciling an
expired or absent row. A Decision reference grants neither a retention
extension nor rehydration. Cleanup uses a bounded owner-private census and
does not follow links. A missing or modified output returns an explicit
unavailable reason. Bound all staged and retained case output in one
installation to 128 MiB including live reservations. A run that cannot
reserve its 8 MiB bound returns a typed unavailable outcome before launch.
The first supported implementation requires a separate disposable I4
installation for qualification.

The qualified Decision save checks both record-class policies, then writes
the existing Decision and its linked SelectedEvidence in one transaction.
A failed class or link check rolls back the write. An identical retry keeps
the original accepted timestamps and retention. The native owner must
requalify the witness before the transaction, including on retries.
