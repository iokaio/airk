# Workbench workstation transfer

Decision 82 authorizes `airk.workbench.transfer/3` for multi-index items
and scoped citation omissions. The coordinator approved the [recorded
transfer contract](../../../../../docs/campaigns/workbench-v2/record-transfer-v3-proposal.md)
in `04ca3377d` on 6 December 2026. That contract defines v3 bytes,
digests, limits, selection and compatibility. The legacy format below
uses the literal `airk.workbench.transfer/1` and is still readable.

A person exports selected Workbench v2 classes and reviews the bundle
before importing it on another workstation. Core owns portable encoding
and validation. The resident service owns selection, disclosure and
admission. Store owns imported records and retry.
[Phase 4 transfer](../../../../../docs/campaigns/workbench-v2/implementation-plan.md#phase-4--complete-the-release-scope-and-retire-the-old-ui) · [Workbench decisions](../../../../../docs/campaigns/workbench-v2/decisions.md)

## Selection and capture

Choose one or more classes from the Workbench record catalog and an
admitted source selection. Activity includes its records and trail events.
A followed reference carries its retained metadata. Include a target's
body only when that target is independently selected, retained and
admitted. Export reports omitted items and unresolved references.
Read one admitted snapshot and recheck scope and retention before release.
Publish a complete validated bundle at the user's output destination.
The bundle holds portable items and carries no source files, index
database, expansion cache or lease. [Local record formats](../CONTRACT.md)

The exporter and importer each apply their current Conversation and
Activity capture settings independently. The export side applies its
policy to native records and re-exports from the archive. The import side
applies its policy to every new acceptance and retry. Class recording-off
controls new recording and import. An authorized read can still find a
retained row after its class switch changes.

| Item | Outline policy | Full-text policy |
| --- | --- | --- |
| Conversation with stored capture `outline` | Accept the existing outline snapshot. Every turn's prompt and reply are null. If a sent packet is present, its attachment and attachment hash are null. | Preserve the same outline snapshot. |
| Conversation with stored capture `full_text` | Export omits it with `capture_excluded`. Import reports `capture_refused`. | An admitted export or import can carry the exact stored snapshot. |
| Trail event with stored capture `outline` | Preserve the structural event and null command or statement text. | Preserve the same outline event. |
| Trail event with stored capture `full_text` | Export omits it with `capture_excluded`. Import reports `capture_refused`. | An admitted export or import can carry the exact stored event. |
| Activity record | Its structural body and portable witness references are eligible under either policy. Each referenced event has its own capture gate. | Its structural body and portable witness references are eligible under either policy. |

Match full-text eligibility against the stored capture tag. Even a
full-text snapshot whose private fields happen to be null needs the
full-text policy. Validate that an outline item carries the required
null text and hash fields. Reject a malformed outline item before
considering per-item policy. Transfer never projects full text into a
second item with the same identity and never writes bytes or metadata
for a capture-refused item. The original portable bytes produce the same
item digest on retry and re-export. The preview shows each relevant
capture mode, the count of full-text and outline items and the count
omitted or refused by policy. It uses item summaries for that disclosure.

There is no per-transfer policy override. The verified owner can change
the applicable recording setting on the private I1 route used by CLI and
VS Code. A browser request cannot change it. Owner-channel authorization
to handle a body still requires its current class capture setting.
[AgentSettings owner](../../agent_assist/CONTRACT.md#workbench-v2-settings)

In an admitted browser workspace, the class preview shows titles,
status, owners, citations and locators. A per-record download requires an
explicit detail request for the exact item, scope and retained snapshot.
The class preview and linked lookups fetch no detail. Recheck detail
permission, scope, expiry and capture before release.

Under decision 37, the browser records owner also accepts an explicit
`export_classes` request for Saved Query and Reusable Read Plan. It requires
a same-user peer and a live Project selection covering the whole selected
index. The class request authorizes every eligible recipe in those chosen
classes. It uses the native export's capture, expiry and delivery checks
and returns the manifest, capture counts and omissions under the browser
bundle and response limits. The per-record detail rule applies to other
browser record downloads. CLI and VS Code use the private owner channel.
MCP provides no transfer operation.
[Decision 21](../../../../../docs/campaigns/workbench-v2/decisions.md)

## Bundle and manifest

A bundle is one uncompressed UTF-8 JSON object. Write compact JSON in
the field order below, with literal UTF-8 for non-ASCII characters and
the standard JSON escapes where applicable. Encode safe integers as
decimal. Use the Core field order for nested 1D structures. The reader
verifies the exact encoding. One trailing LF is optional.

| Object | Exact ordered fields |
| --- | --- |
| Bundle | `schema` (literal `airk.workbench.transfer/1`), `manifest`, `manifest_sha256`, `items` |
| Manifest | `exported_at_ms`, `classes`, `origins`, `entries` |
| Origin | `origin_scope`, `workspace`, `index`, `roots` |
| Root | `root_scope`, `name` |
| Entry | `origin_scope`, `kind`, `class`, `id`, `bytes`, `sha256` |
| Item | `origin_scope`, `kind`, `id`, `source_schema`, `payload` |

### Portable identity

For native records, derive `origin_scope` with Core's framed digest
domain `airk.workbench.transfer-origin/1`. Its first field is the
16 raw bytes of the admitted catalog namespace. Its second is the
16 raw bytes of the native IndexId's Incarnation. Derive `root_scope`
with domain `airk.workbench.transfer-root/1`, the 32 raw bytes of
`origin_scope`, and the 16 raw bytes of the native SourceRootId's
Incarnation. Serialize both digests as 64 lowercase hex characters.
Re-export of an imported item uses its original scope bytes. Opaque
origin digests correlate items and confer no authority at the destination.
[Core digest framing](../../identity.rs)

The complete key is `(origin_scope, kind, id)`. Kind is `record` or
`trail_event`. IDs are the original nonzero Workbench IDs. Two indexes
can use the same ID. A record reference inherits the enclosing item's
origin scope and resolves with kind `record`. A witness reference
inherits that scope with kind `trail_event`. A reference's retained
locator uses that same origin's root table. Neither local catalog lookup
nor a search under other origin scopes can substitute a link target.

Workspace, index and root names are logical labels for display and mapping.
They appear only in the manifest. A rename can change its digest. Item
bytes and identity stay the same. Names are case-sensitive, 1–128 UTF-8
bytes, without leading or trailing whitespace, slash, backslash, colon
or control characters. Refuse single-dot and double-dot names. Do not
use labels as filesystem paths.

Classes are unique class codes in ascending byte order. Origins are
unique, sorted by `origin_scope`, with unique root scopes sorted by
`root_scope` per origin. Duplicate labels remain distinct keys and require an explicit
destination mapping when ambiguous. Include exactly the origins and roots used by the items,
including retained reference locators. Entries and items have equal
length, paired by position in ascending byte order of the complete key.
Reject duplicate complete keys. An entry's class is the record payload's
class or `activity` for a trail event. Require selection of that class in
the manifest and exact matching entry and item keys. An empty export has
empty origin, entry and item arrays.

### Byte integrity

The entry's `bytes` counts the compact item object in UTF-8. Its `sha256`
is the raw SHA-256 of those bytes in lowercase hex. The
`manifest_sha256` uses Core's framed digest with domain
`airk.workbench.transfer/1` and one field containing the exact compact
manifest object bytes. The manifest covers display labels, complete keys,
sizes and item digests. Verification establishes byte integrity only.

## Portable payloads and witness trust

| Kind | Source schema | Payload |
| --- | --- | --- |
| `record` | `airk.workbench.record/1` | Ordered `saved_at_ms, retention, body`. Use the existing class discriminator and fields, with the nested conversation version where present. |
| `trail_event` | `airk.workbench.trail-event/1` or `/6` | Ordered `session_id, turn_id, sequence, observed_at_ms, saved_at_ms, witness, status, capture, publication, gaps, retention, event`. Keep sender order and sequence as historical evidence. |

Replace every structured 1D locator, including a nested record reference
or an output assertion, with the portable object below. Preserve other
nested fields, nullability and semantic validation. Keep sender
classifications, witness kind and status, observed values and gaps.
Every locator belongs to the enclosing origin scope.

| Locator field | Value |
| --- | --- |
| `root_scope` | The original portable root scope in the enclosing origin |
| `publication` | Exact original revision token, as historical provenance |
| `source_relative_path` | Canonical slash-separated path relative to the root |
| `content_sha256` | Original source-byte SHA-256 when present, otherwise null |
| `lines` | Original inclusive one-based line pair, or null |

Validate canonical relative paths. Refuse absolute or drive-relative paths,
alternate separators, empty segments, dot and parent segments. Only
structured locators reach source resolution. Prose is inert saved text.

Every imported witness is `imported_unverified` in the receiver's
verification projection. The bundle carries no verification flag. A
sender's `observed` output assertion and reported outcome can be shown
with that provenance label. Matching a source hash or accepted manifest
cannot verify that the sender's comparison ran. A receiver needs a
separate local admitted observation to support a verified claim.
[Report evidence and verification](../change_report/CONTRACT.md#six-questions)

Preserve source `saved_at_ms`, retention mode and expiry. Validate them
with 1D retention rules and require saved time at or before manifest
export time. Preview and apply evaluate expiry and admissibility on each
call. The transfer never renews a deadline. Preview shows the retained
lifetime. [Local records and trail payloads](../CONTRACT.md)

## Mandatory import validation

Read at most 32 MiB including the optional LF, 512 items and entries,
512 origins, 2,048 roots across origins and JSON depth 32. Per compact
item the ceiling is 1,048,576 bytes for a record or 65,536 for a trail
event. Stop at the first exceeded bound. Validate the complete bundle
before writes, even if only some classes are selected. Refuse duplicate
object keys at any depth, unknown fields, versions and tags, missing
fields, invalid identities and locators, invalid payloads or manifest
digests, unknown root scopes and duplicate full keys.

| Refusal | Meaning |
| --- | --- |
| `bundle_limit` | A file, item, count or depth exceeds its bound. |
| `bundle_unrecognized` | No Workbench transfer envelope, including a predecessor database. |
| `unsupported_bundle_version` | The transfer envelope version is unsupported. |
| `unsupported_payload_version` | An item or nested payload version is unsupported. |
| `bundle_malformed` | A known envelope violates strict encoding or a locator or payload rule. |
| `manifest_mismatch` | A covered field, origin or root mapping, item count, byte count or digest differs. |
| `duplicate_identity` | A complete portable key repeats. |
| `preview_changed` | Apply no longer names the reviewed manifest, selected classes or installation. |

Accept an explicit valid `airk.workbench.transfer/1` or `airk.workbench.transfer/3` bundle.
Setup and discovery never search for bundles. Transfer makes no index or
source changes. [Import storage and replay](../../../../airk-store/src/service/workbench_records/transfer/CONTRACT.md)

## Recipe classes

The selected classes and entry class tags also accept `saved_query` and
`reusable_read_plan` under decision 37. Their payloads use the original
record envelope and digest, with the recipe fields defined by the record
contract. Recipe entries have no locators, references, evidence, or local
publication identity. Full-text imports follow the destination class's
capture policy. Outline entries preserve titles and contain no replayable
inputs. The existing manifest checks, expiry, identity, and duplicate
precedence apply to both classes.

## Retained cases

The bundle pins two native origins with the same evidence ID, a report
linked to a sender's output assertion, and both capture levels. The cases
pin the digest inputs, a rename, two-item interruption and retry, scoped
removal, policy precedence and per-record browser selection. Emit
equivalent Rust results during implementation.
[Bundle](../../../tests/fixtures/workbench_records/transfer-v1.json) · [Expected cases](../../../tests/fixtures/workbench_records/transfer-cases-v1.json)


## Multi-index records and trail (decision 82)

A bulk selection and an explicit per-item download use the same live
project admission. A v3 item retains its owning origin. Its locators
carry the origin and root of the cited source, saved publication,
relative path, content hash and line range. When any cited path is
outside scope, the manifest carries the admitted locators and an
ordinal and `outside_scope` reason for each withheld citation. The
entire item body stays with the sender. A legacy reader signals
`unsupported_bundle_version` before applying a v3 bundle.

Decision 88 change and coverage rows (`airk.workbench.trail-event/6`) are
portable inside `airk.workbench.transfer/3`, which had no released reader.
The row's `source_root_id` becomes `root_scope` in the owning origin, and
every other field keeps its native order and value. A `/6` row is never
foreign evidence, so it never uses the multi-index encoding. Import maps the
scope back to a surrogate root and runs the native `/6` validator. Existing
v1 and v3 bundle bytes and digests are unchanged.

Local case and MCP read witness rows are excluded before selection.
They contribute no omission, receipt field or count to either native
export path, and consume none of the bundle limits. Scoped native
record conversion keeps only typed witness references that identify
portable trail events in the owning index. A private or missing target
leaves no reference in the reviewed snapshot, portable record, item
facts or receipt. The item byte length and digest cover the projected
record. The legacy native exporter preserves its existing `/1` record
encoding and references. An archive re-export preserves sender bytes.
[Recorded contract](../../../../../docs/campaigns/workbench-v2/record-transfer-v3-proposal.md)
