# Imported Workbench records

The coordinator approved the [Decision 82 recorded transfer contract](../../../../../../docs/campaigns/workbench-v2/record-transfer-v3-proposal.md)
in `04ca3377d` on 6 December 2026. `airk.workbench.import-store/3`
retains the exact /2 table layout and accepts both encodings. The first
committed multi-index item upgrades the marker atomically with the item
and its origin and root labels. An older build refuses the resulting
archive. The upgrade preserves the exact bytes, digests, lifetimes and
removal markers of previous imports.

The resident service admits explicit transfer requests. Store owns the
archive, transactions, duplicate check and reopen. The archive is a
component of the private Workbench repository at
`workbench-records/imports.sqlite3` under the admitted installation
control root. Core owns portable item bytes and digest.
[Bundle contract](../../../../../airk-core/src/workbench_records/transfer/CONTRACT.md) · [Native repository admission](../CONTRACT.md)

## Storage identity

Open through the admitted pinned Workbench directory and private-file
checks. Validate the singleton marker and exact layout before reading an
item or writing. Version 2 admits the two recipe classes in item rows.
Readers and writers refuse absent, unknown or malformed markers and
incompatible layouts without converting or clearing the archive. An eligible
apply can bootstrap an absent archive through the owner's exclusive staging
and durable publication rules. Preview and
reopen preserve absence.

| Stored rows | Exact fields |
| --- | --- |
| `wb_import_format` | `singleton, version` |
| `wb_import_origin` | `origin_scope, workspace, index_name` |
| `wb_import_root` | `origin_scope, root_scope, root_name` |
| `wb_import_item` | `origin_scope, kind, id, class, expires_at_ms, payload_json, payload_sha256` |
| `wb_import_removed` | `origin_scope, kind, id` |

The item and removal keys are `(origin_scope, kind, id)`. The origin
key is `origin_scope`. A root key is `(origin_scope, root_scope)`.
Store the exact compact portable item object without trailing LF,
its raw 32-byte manifest item digest and original expiry. On read,
verify the digest and agreement of identity, class and expiry with the
decoded item. Validate label forms and require each referenced root to exist under
its citation origin. For a legacy locator, use the owning origin. Enforce foreign keys. Search indexes can
be rebuilt from these rows. [Retained version 2 SQL layout](../../../../tests/fixtures/workbench_records/import-store-v2.sql)

Store display labels for the first accepted use of each origin or root.
Later exports can use renamed labels. They do not replace labels of an
existing archive origin or turn the same item into a conflict. Review
shows the incoming names and the retained names for a known origin.
Re-export uses the retained labels and the original portable bytes.
Add origin and root label rows only for an accepted item's references
inside the same write transaction. On removal or expiry, remove unused
labels when their last retained item is gone. Removal markers keep the
opaque key without label, digest or payload.

Imported keys and labels identify admitted archive items. They create
no catalog entries or grants. An identically numbered local row and
imported row can coexist. Archive links inherit the owning origin unless an explicit citation
locator carries another origin. Resolve that reference within the
locator's archived origin and verify the target's locator and class.

## Native export

Skip local case and MCP read witness rows before scope, retention,
capture or item limits. Neither native export path reports an omission
or adds to any receipt count for these rows. Resolve each typed witness
reference from a scoped native record against its owning index in the
same repository snapshot. Keep references to portable events only.
Compute the review snapshot and portable item from the projected record.
The receipt reads reference IDs from the resulting item facts. The
legacy native exporter preserves its existing `/1` record references.
[Portable selection rules](../../../../../airk-core/src/workbench_records/transfer/CONTRACT.md#multi-index-records-and-trail-decision-82)

## Review and apply

Preview accepts only the user's explicit input and class selection.
Validate the entire bundle. Show selected classes, scope labels, the
retained lifetime, locator coverage, current Conversation and Activity
capture and counts by planned outcome. Show these fields without
opening an item's refused body. Duplicate and locator checks disclose
information within the admitted archive and local source scope.
Bind review to the manifest digest, selected classes and destination
installation. For v3, bind the admitted destination project and current
scope as well. Report a sender-side omission without creating archive
rows for it. Require a new preview if any changes.
[Capture and detail policy](../../../../../airk-core/src/workbench_records/transfer/CONTRACT.md#selection-and-capture)

Apply revalidates all bytes and admission. Sample expiry and both
class enable and capture policies at apply. Recompute the outcomes
through the current policy when a setting changes after preview.
Commit one bounded immediate transaction for all eligible selected
items, including their metadata. Keep the archive admission through
commit. Use the repository's rollback journal, synchronous policy
and busy timeout.

After whole-bundle validation and authorization, apply the first
matching row of this table in order. Preview uses the same order with
its current snapshot. A per-item refusal supplies no payload.

| Precedence | Outcome | Condition and effect |
| --- | --- | --- |
| 1 | `class_not_selected` | The reviewed class selection leaves the item out. |
| 2 | `removed` | A removal marker exists for this complete key. Omit it regardless of the incoming bytes or later policy. |
| 3 | `expired` | The incoming preserved lifetime ended. Omit it. |
| 4 | `recording_off` | The receiving class is disabled. Omit it. |
| 5 | `capture_refused` | The receiving capture is outline and the item is a full-text conversation, trail event, saved query or reusable read plan. Omit it. |
| 6 | `already_imported` | The existing row has this complete key and identical verified item bytes. Reuse it and its lifetime. |
| 7 | `identity_conflict` | The existing row has this key and different item bytes. Refuse the apply as a whole. |
| 8 | `imported` | Insert the canonical portable bytes and required metadata. |

Publish committed outcomes after SQLite commit. A failure after a
tentative insert rolls back the entire batch. A crash after commit can
lose the reply. At retry, unchanged live and eligible accepted items
return already_imported. Exact retry at or after expiry returns expired.
Exact retry after the receiving class is disabled returns recording_off
for an unexpired, unremoved item. Exact retry after a capture change to
outline returns capture_refused for an enabled, unexpired full-text item.
These results leave prior accepted bytes and expiry in place. Restore an
eligible policy and an exact live item deduplicates again. Renamed labels
alone affect the manifest digest and do not affect item comparison. Two
scopes can import the same kind and ID. Simultaneous applies compare
against committed rows under the same transaction rules.

Excluded, expired, removed and policy-refused offers create no payload,
origin, root or digest rows. Local removal deletes the item and inserts
its scoped marker in one transaction. An exact or changed-byte retry
cannot restore that key or suppress another origin. Explicit whole
archive removal also removes the markers. Expiry cleanup can delete
an expired row. The original expiry still prevents acceptance on an
exact retry. A surviving linked item keeps its own lifetime.

## Reopening retained evidence

Authorize the archive, item and current disclosure before reading.
Recheck digest and expiry. Present the accepted origin labels and exact
captured provenance. Reopen a retained excerpt even when the destination
has no source index. Preserve edited excerpts as edited. Follow links
only within the same archived origin with per-target disclosure and
retention checks. Missing records and unresolved native locations have
separate outcomes.

Resolve a locator against an explicitly admitted destination catalog
selection using its logical labels. A user can designate a corresponding
destination through the native scope owner. Require a unique admitted
root, a canonical indexed read of the relative path and confirmation
of the stored content hash. Report `exact_revision` for matching
publication and bytes, or `matching_bytes` for matching bytes at a
different publication. Retain both revisions. A hash mismatch, missing
hash, ambiguous mapping or absent index, root or file leaves the locator
unresolved. Out-of-scope destinations reveal no candidate path.
Resolution reads no arbitrary filesystem path and writes no source.

Derive `witness_verification: imported_unverified` from archive custody
on every reopened witness and report link. Preserve the sender's
`witness`, `status` and reported outcome, alongside that verification.
Bundle or source-byte checks do not raise witness trust. A local admitted
witness uses `local_admitted`. Require a separate local admitted check
to establish the comparison locally. [Report evidence](../../../../../airk-core/src/workbench_records/change_report/CONTRACT.md#six-questions)

Browser lists and previews use titles-first projection. Show full details
only after a user request for that admitted item. CLI and VS Code use the
owner-private route for full authorized data.
[Disclosure](../../../../../airk-core/src/workbench_records/transfer/CONTRACT.md#selection-and-capture)

## Acceptance evidence

Use the literal fixtures in disposable Workbench v2 installations.
Exercise the same ID in two origins, repeated export across a rename,
scoped removal with changed bytes, both capture settings independently,
expiry and settings changes between preview and apply, and a two-item
transaction interrupted after the first tentative insert. Check lost
reply after commit and reopen in a fresh process. Verify an imported
digest-valid assertion remains unverified and reopen its excerpt
without a source index. Refuse a predecessor database, unknown version,
tampered item and escaped locator. Compare CLI and VS Code owner
results. Exercise a browser download approved for one record and
inspect the traffic for absent linked and prefetched bodies.
[Expected cases](../../../../../airk-core/tests/fixtures/workbench_records/transfer-cases-v1.json)
