# Decision 82 proposal · multi-index record transfer

The 10 December 2026 decision supersedes the private archive marker in decision 82. The release also retires v1 portable bundles. The [portable transfer contract](https://github.com/iokaio/airk/blob/a100a4efbe39455f8963de665699ecf48e27ddf6/crates/airk-core/src/workbench_records/transfer/CONTRACT.md) requires v3 bundles, and the [archive contract](https://github.com/iokaio/airk/blob/a100a4efbe39455f8963de665699ecf48e27ddf6/crates/airk-store/src/service/workbench_records/transfer/CONTRACT.md) requires a fresh v4 marker.

**Status** — Approved on 6 December 2026 as the recorded Decision 82
transfer contract. The coordinator approved the proposal in `04ca3377d`.
The campaign calls the
existing format portable v2, but its actual schema is
`airk.workbench.transfer/1`. Use the literal `airk.workbench.transfer/3`
for portable v3. The legacy parser binds every locator to the owning
index and admits a fixed field set. A new schema gives that parser an
explicit version refusal and preserves every existing bundle and digest.
Decision 82 is recorded in `60e0608c4`. Decisions 57, 58 and 63 explain
record ownership and per-citation scope. Decision 69 preserves saved evidence
when a publication changes. [Decisions](decisions.md) · [Core transfer contract](https://github.com/iokaio/airk/blob/a100a4efbe39455f8963de665699ecf48e27ddf6/crates/airk-core/src/workbench_records/transfer/CONTRACT.md)

## Portable bytes

V3 uses the existing uncompressed, compact UTF-8 JSON rules, including
exact field order, strict keys, safe decimal integers and one optional
trailing LF. The following field lists are ordered. Fields described as
unchanged use the legacy transfer contract's exact shape and validation.

| Object | Ordered fields |
| --- | --- |
| Bundle | `schema` (literal `airk.workbench.transfer/3`), `manifest`, `manifest_sha256`, `items` |
| Manifest | `exported_at_ms`, `classes`, `origins`, `entries`, `omissions` |
| Origin, root and entry | Unchanged |
| Legacy item | `origin_scope`, `kind`, `id`, `source_schema`, `payload` |
| Multi-index item | `origin_scope`, `kind`, `id`, `source_schema`, `encoding` (literal `multi_index`), `payload` |
| Multi-index locator | `origin_scope`, `root_scope`, `publication`, `source_relative_path`, `content_sha256`, `lines` |
| Omitted item | `origin_scope`, `kind`, `class`, `id`, `citations` |
| Admitted citation on an omitted item | `ordinal`, `locator` (multi-index locator) |
| Withheld citation | `ordinal`, `reason` (literal `outside_scope`) |

The item's `origin_scope` is its owning index. Each multi-index locator's
`origin_scope` identifies the evidence index and `root_scope` identifies
its root under that origin. The locator carries its recorded revision
token in `publication`, the canonical root-relative path, nullable
content hash and nullable line range. These fields describe the saved
snapshot. Preserve saved text, excerpts and provenance in complete items
as the native payload supplies them. A reference carries its locator and
retained record ID, with `(locator.origin_scope, record, id)` as its link
key. Other record links and witness IDs inherit the item's owning origin.
A target's body must be independently selected and admitted before it can
enter the bundle. A link with inconsistent class or locator provenance
cannot resolve to that target.

Multi-index payloads are project disposition review notes with at least
one foreign-index citation, and trail events with a foreign-index
`event.source` or `event.output` locator. Use the existing payload order,
native `source_schema` and project validators. Replace each structured
locator in those items with a multi-index locator, including locators in
the owning index. Preserve an event's top-level `publication` and validate
it against its evidence locator under the native trail rules. A local
case witness remains excluded. Imported witnesses remain
`imported_unverified`. Legacy-compatible items keep their exact legacy
item bytes even inside a v3 bundle.

The canonical arrays are the existing sorted classes, sorted origins
and root tables, and entries paired with items in complete key order.
Include only origins and roots used by owning keys or admitted locators.
A cited origin can appear without any item it owns. Sort omitted items
by the same key. Every omitted key is unique across entries and
omissions. An omitted item belongs to a selected class. A trail event is
`activity`. An omission represents a disposition or a trail event and
contains at least one withheld citation. Within the item, citation
ordinals start at zero in saved reference order, or zero for the sole
trail locator. All ordinals are present and consecutive. An omitted entry
reveals only the authorized owning key and class, admitted locators and
the ordinal and reason for each withheld citation. It carries no body,
reference IDs, timestamps, native snapshot digest or metadata for a
withheld citation. A disposition's free text or a trail outcome can repeat
details from a withheld source, so a partially scoped item carries its
admitted locator metadata in the omission entry while the entire body
stays on the sender. The receiver reports these omissions without
creating archive items or removal markers for them.

The full bundle limit stays 32 MiB including LF. Use the existing 512
origin, 2,048 total root and depth-32 limits. The combined complete and
omitted item count is at most 512. An omitted item is subject to the same
compact-byte limit as a complete item of its kind. The per-disposition
limit is 64 citations, matching the project save route. A trail event has
at most one locator.
The reader validates the complete bundle before writes, with the
existing typed size, version, encoding, integrity and identity refusals.
Refuse undeclared locators, unreferenced origin/root rows, repeated keys
and inconsistent field combinations.

## Digest inputs and compatibility

Derive the portable identity exactly as today. The domain
`airk.workbench.transfer-origin/1` takes the raw 16-byte catalog namespace
and 16-byte index incarnation. The domain `airk.workbench.transfer-root/1`
takes the raw 32-byte origin digest and 16-byte root incarnation. Framing
is SHA-256 over `AIRK-DIGEST-1\0` followed by the domain and each field,
each prefixed by its 8-byte unsigned big-endian length. Native IDs,
record digests and trail digests keep their existing domains and inputs.
For each complete entry, `bytes` and `sha256` cover the exact compact
UTF-8 item object, with raw SHA-256 for the digest. `manifest_sha256`
uses the bundle's literal schema as the framing domain and the compact
manifest object as its one field. V3 therefore covers the omission
entries and their admitted locators through the manifest digest. Labels
belong to the manifest and a rename changes only its digest. A digest
checks integrity and conveys no authority.

A bundle that requires only legacy encoding and has no v3 omissions can
still be emitted as `airk.workbench.transfer/1`. V3 accepts legacy item
objects and runs the legacy validator for those items. The new reader
continues to accept `/1` files using their original parser, canonical bytes
and digest domain. The legacy reader refuses an otherwise valid `/3`
envelope with `unsupported_bundle_version` before applying anything.
`/2` remains unsupported. [Digest framing](../../../crates/airk-core/src/identity.rs) · [Retained legacy cases](https://github.com/iokaio/airk/blob/a100a4efbe39455f8963de665699ecf48e27ddf6/crates/airk-core/tests/fixtures/workbench_records/transfer-cases-v1.json)

## Export admission

The owning index and record must pass existing admission, disclosure,
capture and retention rules. For each citation, check its explicit
index, root and canonical relative path against the export's live
project or index scope, including project path predicates, before
constructing the portable locator. A historical publication can
be exported under a current grant even when that revision has changed
or can no longer be fetched. Export never fetches fresh source bytes.
A denied owner yields only the existing anonymous receipt omission where
that operation permits one. A denied locator yields only the typed
citation omission described above. The file, preview, errors and receipts
must reveal no denied index or root identity, label, revision, path, hash,
line range, excerpt or linked-target metadata.

Local case and MCP read witnesses stay on the machine. Both native
export paths skip their rows before checking citation scope or applying
item and omission limits. The rows produce no omission, count or
receipt metadata, including for completed MCP reads and reads spanning
several indexes.

For a scoped export, retain a native record's typed witness reference
only when its owning index still holds a portable trail event at that
ID. Drop references to private or missing events before computing the
record's preview snapshot or producing item facts, bytes and digest.
The receipt derives unbundled references from this same portable form.
Apply this rule even when the scoped bundle needs only the `/1` envelope.
The legacy native `/1` export retains its existing record references and
their bytes. Archive re-export carries the original sender bytes.
[Legacy reference limitation](known-issues.md)

Individual export binds an explicit record selection to the reviewed
snapshot. Bulk export uses the same canonical rules on every selected
item, including trail rows under Activity. Recheck scope, eligibility
and retention before releasing bytes, including file publication. A
changed grant invalidates the frozen export. Admin preserves decision
21's explicit per-record detail action and decision 37's recipe-only
browser class download and recipe-only upload. Owner-authorized CLI,
console and editor routes
share the same transfer owner. Re-export of a v3 archive item also
requires an explicit live export scope. An archived citation must match
an admitted original portable index and root identity to leave that
scope. Destination mappings enable local resolution only and never
authorize re-export of a sender's withheld or unadmitted evidence.
[Browser disclosure and capture](https://github.com/iokaio/airk/blob/a100a4efbe39455f8963de665699ecf48e27ddf6/crates/airk-core/src/workbench_records/transfer/CONTRACT.md#selection-and-capture)

## Import, resolution and replay

Preview a v3 import against the selected destination project and the
caller’s live admitted scope. Bind review to the manifest digest,
selected classes, installation, project and admitted index/root scope.
Apply revalidates that binding and live authorization before committing.
A changed review scope yields `preview_changed`. Re-evaluate capture and
expiry using the existing transaction rules. A v2 import can still use
the existing owner request.

Import stores complete items and their exact sender bytes in the private
archive, with original retention. It creates no index, registration,
project membership, source root, grant or native record. Sender bytes
are archived user input. Destination resolution is an independent,
read-only projection under the current grant. On preview, apply and
reopen, identify each citation's resolution separately. Only the
owner-private archive detail can return archived bodies under the
existing disclosure policy. A project grant alone cannot fetch private
archive bodies. A missing mapping cannot trigger a local search.

Resolve each admitted locator by the exact matching portable origin and
root in the destination project's admitted scope, or by an explicit
owner-selected mapping from the source `(origin_scope, root_scope)` to
one admitted destination index and root. Each source origin maps to at
most one destination index. Require a unique index/root correspondence
and use the canonical indexed read under the scoped root and its path
predicates. Labels are
display metadata and cannot choose a destination. Report `exact_revision`
for matching publication and source hash, or `matching_bytes` with the
different destination revision for a matching hash. Keep the saved
publication and hash in both cases. A project containing only some cited
indexes still imports the complete item. Resolve eligible citations and
keep the others as unresolved. Use `index_unavailable_in_scope` when no
admitted index is available, covering both missing and inaccessible
indexes without disclosing which case applies. Use `root_missing`,
`ambiguous_mapping`, `file_missing`, `missing_hash`, `hash_mismatch` and
`indexed_read_unavailable` for the corresponding scoped failures. A
sender's `outside_scope` omission can never be mapped at the destination.
Reopen rechecks access before source lookup and delivery.

The archive key stays `(origin_scope, kind, id)`. Identical verified item
bytes under a live eligible key return `already_imported`. Different
bytes for the same key cause `identity_conflict` and roll back the whole
apply. Repeated keys within one bundle fail validation. Identical IDs
under different origins remain independent. A rename in the manifest,
a change in mapping and an unresolved citation becoming resolvable never
rewrite item bytes. Legacy items in either envelope compare byte-for-byte
against the same archive key. Existing class-selection, scoped removal,
expiry and capture outcomes keep their precedence. A withheld item in a
partial export never blocks a later complete import of the same key.

Advance the private archive marker to `airk.workbench.import-store/3` when
the first multi-index item commits. The existing table and column layout
can hold the exact version-discriminated item bytes. Validate the exact
retained `/2` layout before adopting it. Change the marker and write all
eligible items, origin labels and root labels in the same transaction, or
publish an equivalent new archive through existing private staging.
Preserve every previous item byte, digest, expiry and removal marker.
Insert the labels for all origins and roots used by accepted items.
Reopen and cleanup account for uses from citations as well as owning
keys. An older build refuses an archive marked `/3` without conversion
or clearing. [Archive and replay contract](https://github.com/iokaio/airk/blob/a100a4efbe39455f8963de665699ecf48e27ddf6/crates/airk-store/src/service/workbench_records/transfer/CONTRACT.md)

## Evidence for approval and implementation

Retain literal v3 and current v2 bundles with independently computed
origin, root, item and manifest digests. Keep the historical `/1` fixture
and the archive `/2` layout fixture. Cover a disposition and a trail row
owned by one index and citing another, including colliding native IDs or
paths, distinct source revisions, and an admitted citation that is stale.
Exercise individual and bulk selection through the existing callers.
Check a narrowed source scope for omissions and denied bytes across
the preview, file and receipt. Exercise a partial destination, scope
change before delivery or apply, conflicting bytes and concurrent or
lost-reply retry. Verify legacy decode, v3 refusal in the old decoder,
and archive marker rollback on a failed apply. The automated Admin and
Workbench transfer case belongs in the integrated suite.
[Integrated suite](../../development/testing/integrated-suite.md)
