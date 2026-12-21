# Combined read contracts and retry decisions

Core owns the inert request/result types and pure decisions in
`combined_reads.rs` and this directory. Native admission, transport lifetime,
catalog expansion and active caller state remain with their service/client
owners. See [combined reads](../../../../docs/product/interfaces/combined-reads.md) for the full
result, provenance, budget and delivery contract.

## Member execution time

The count and byte budgets assign their remainders in canonical index ID order.
Only members with both a positive count and a positive byte allowance share
the execution deadline. Each receives the integer quotient in milliseconds.
The first eligible members receive one additional millisecond each until the remainder
is exhausted. Other members receive zero milliseconds. A zero-time member
cannot run a query. Every launch is bounded by its allowance and the remaining
parent deadline. Verification keeps its own source, byte and time budgets.

## Member publication observations

Each member of a publication vector reports a typed `state`. A successful observation
returns `published` with its revision envelope, or `unpublished` when the current
collection has no publication. An unqueried member, expired deadline or other failed
read returns `unobserved`. A failed result can retain a revision envelope supplied by
the native read for exact reconstruction. Only a `published` observation qualifies a
current origin or continuation. Older positive envelopes remain readable. A legacy
null has unknown observation status and decodes as `unobserved`. Existing confirmed
continuations retain their v1 consistency digest. An exact retry proposal requires an unobserved member with no retained publication. A required member that reports confirmed absence refuses Workbench admission as changed. Read deadlines and other unsuccessful observations refuse as retryable unverified.

## Watch state on scoped index discovery

On the `query_scope` indexes view, `include_watch: true` adds a single
`watch_state` to each returned index. The values are `watching`, `paused`,
`not_watching` and `unavailable`. Absence or false preserves the existing
encoding and cursor identity. A cursor for the watch projection belongs only
to that projection. A present flag must be a boolean and requires the indexes
view. A decode or validation failure returns `invalid_input` with
`query_submitted: false` and no items. The native read uses the live
grant, named Project and exact catalog revision and rechecks them at delivery.
The result adds no paths or diagnostic details.

## Open selection membership

An agent-owned combined selection can contain membership-backed members and
directly selected members. Membership-backed members retain the same Project
IDs, exact revisions and read arms as I3 and W4. A read arm
(`scoped_reads::ReadArm`) is one subtree or repository location.
`GrantedArms::union` combines the arms of several grants for one index. The
saved exclusions (`exclude`) and an agent's denials (`withheld`) of every grant
then hold for the whole member, so no grant reopens what another one closes. An
exclusion covers its exact path. A denial also covers every spelling that a
file system may treat as that directory. The selection identity uses `airk/combined-selection/2`.
A direct member has an empty membership list and a whole-subtree arm for
each enabled source (`MemberSelection::whole`). A ranked origin from an agent-owned result may carry
Project attribution when the read uses memberships. Materialization checks
those Project IDs against the selected roster. A direct origin carries no
Project IDs. The selection identity includes the effective scope. Core compiles the
observed direct and membership-backed rows into one roster in Index ID order.
The same index appearing in both groups refuses. A nested subtree can retain
several contributing Project IDs even when a single ancestor represents their union.

## Workbench agent-code evidence

A combined `find_code` or `related_code` success or required-member failure
has the ordinary `airk.combined-read/1` envelope and an `agent_evidence`
field. Its schema is `airk.combined.agent-evidence/1`. Other combined
operations retain their existing encoding. Core owns this Rust shape and
the selection and provenance types it uses. I2 and I3 generate their shared
TypeScript shape from that owner.

| Field | Meaning |
| --- | --- |
| `schema` | `airk.combined.agent-evidence/1` |
| `operation` | `find_code` or `related_code` |
| `effective_budget` | The normalized `SharedBudgets` for this read. The existing `members[].allocation` reports each index's share. |
| `members` | Exactly one entry for each admitted index in the same order as the envelope's `members` and `publication_vector.members`. Each entry contains `index_id`, sorted unique `admitted_source_root_ids`, `coverage`, `reasons` and `locations`. |
| `continuation` | `{"state":"complete"}` for complete member coverage, or `{"state":"unavailable","reason":"incomplete_member_coverage"}` if a failure, cutoff or unqueried member prevented complete coverage. |

Coverage is `complete`, `partial`, `unavailable` or `unqueried`.
Complete means the operation reached its normal end within its admitted
scope. The native member outcome still distinguishes `found`,
`nothing_found` and `not_indexed`. Partial means some evidence may have
been missed or withheld. Unavailable preserves the native error and means
the member could not answer. Unqueried means it never ran. Preserve the
outer `partial` and `truncated` flags and the existing `report` and
`require` behavior. Report preserves usable siblings. Require preserves
them in a typed `member_unavailable` failure when a member is unavailable
or unqueried. A successfully evaluated member with truncated evidence is
described by its partial coverage and cutoff. Coverage does not grant a
retry. An index absent from the authorized catalog remains a selector
refusal and never gets an admitted member row. An admitted member with an
exhausted worker start budget keeps the public worker_start_exhausted code,
native restart guidance, and false values for retryable and query_submitted.
No publication is implied by the refusal.

`reasons` is an ordered array without duplicates. Its order and vocabulary
are `count_limit`, `byte_limit`, `deadline`, `source_check_limit`,
`source_unconfirmed`, `root_unavailable`, `member_unavailable`,
`shared_budget_exhausted`, `member_not_queried`. Complete coverage has no
reasons. Unavailable members have no locations and retain the permitted details
of their native error. Unqueried members have no locations and a null
native body. If a publication is separately observed for an unqueried
member, retain it as an observation without implying that a read ran.
An admission roster lists eligible roots. It does not assert that every
root was reached or sampled. Use `root_unavailable` when the source owner
observes that state. Preserve source-specific detail with the native member
outcome. Selector refusals and member errors preserve the typed code and
any permitted, validated source-relative details. They disclose no secrets,
absolute source paths or paths outside the admitted scope. Member errors may
carry a `detail` with `source_root_id` and `source_relative_path` when that
locator is canonical and belongs to the selected member scope. Public
messages come from the typed code. Free-form diagnostics and unrecognized
fields are omitted before composition and delivery sizing.

Each `locations` entry contains:

- `result_pointer` into the delivered combined JSON for the retained native
  location, plus `origin` using the existing `RankedOrigin`. That origin
  binds `index_id`, `source_root_id`, Project attribution and the canonical
  slash-separated `source_relative_path` to the matching
  `publication_ref.member`. Materialization resolves that reference to the
  exact `RevisionEnvelope` from the same index's publication vector entry.
  A null, mismatched or out-of-scope publication cannot authorize a location.
- `indexed_range` on every entry. Ranges are inclusive and 1-based.
  Use the first indexed line for a file-only reference. `live_range` is
  required for current and moved locations. Unchecked and indexed-only
  locations omit it.
- `source_state` with `current`, `moved`, `unchecked` or `indexed_only`.
  A current line location has equal indexed and live ranges. A moved
  location carries both ranges, including the original indexed range when
  the working position differs. Unchecked and indexed-only entries carry no
  live range. Indexed-only marks a retained indexed target or supporting
  reference with no independent live observation. Unchecked reflects the
  native setting's sampled or disabled live check.

The allowed pointer shapes are the primary `find_code.results` and
`related_code.locations` arrays, a resolved `related_code.target`,
`find_code` definition `first_uses` and `tests`, and
`related_code.tests`. Commands, changed-file diagnostics and local retry
receipts stay in the complete native body. Only primary evidence enters
the existing `ranking`. Find lists each primary hit followed by its first
uses and test files in native order. Related lists the resolved target,
the primary locations in native order, then test files. Retain each
member's relationship and trace order. A fact describes that member's
analyzed scope. Two roots with the same relative path retain distinct origins
even if their bytes match.

No 1A agent read has an input cursor or a resumable output cursor.
`total`, `more` and tool limit reasons signal coverage and never imply a
safe position for resuming. The continuation disposition carries that
fact without creating replay authority.

### Conversation scope

A Workbench conversation has a frozen read selector and the authority
observation it was admitted under. Native read admission resolves and
validates that selector against the current authority before each
execution. A changed or missing authority blocks the read with a typed
refusal. It cannot replace the captured scope. The editor's active
document and selection are observations. Changing them cannot rebind an
existing conversation or select a different index for an already qualified
location.

The intended write folder is a separate explicit conversation binding.
Client permission enforcement has its own observation and never follows
from read admission or a folder label. A user-confirmed rebind creates a
new binding and starts a fresh client session. If the intended folder
becomes unavailable, sending stays blocked until the user selects a
replacement. This decision defines in-memory admission and delivery.
Persisted conversation data follows its own reviewed contract.

## Retry binding

`proposed_retry` and `validated_retry` validate the canonical metadata of one
failed required member: no successful sibling, publication, delivered ranking,
truncation, uncertain submission or mismatching inner framing permits replay.
This standalone validation does not establish the caller's current authority.

Callers considering replay also use the matching pure binding decision:

- `validated_retry_for_selection` takes the captured `WindowScopeSelection`,
  public `ScopeSelectionObservation` and original arguments. Owner,
  scope identity and catalog revision are exact; the public source revision
  must match the captured selection revision. Nonces and service identities
  stay private. A coherent stale outer/inner response cannot replace the
  captured source.
- The catalog-session binders (`validated_retry_for_catalog`,
  `validated_retry_for_combined_catalog`) were removed with reviewed catalog
  grants (change-log entry 68 part 3). A body or observation that still names
  `grant_id`, `grant_revision` or a `grant` observation never decodes, so it
  never authorizes replay.

Original arguments must request required members and obey the same selector
relationships as native execution. Explicit indexes are exact. Explicit
projects without indexes may resolve a subset of known permitted indexes;
observed projects may be pruned to a nonempty subset of requested projects.
Invalid, duplicated or widened original selectors refuse. Selection epochs
are never relaxed by this binding decision.

Automatic retry is conservatively unsupported for index-only selections with
no project/set identity. Such selectors may still be valid native read inputs; the
retry decision retains their original full refusal and does not label them
malformed, invent a project or infer an absent catalog expansion.

A failed binding has no fallback to standalone validation. Passing a decision
does not refresh authority, extend the original deadline, add retry credit or
permit mutation replay. Clients retain one original immutable request and
recheck their live session/selection before repeating it.

## T0

`cargo nextest run --profile ci -p airk-core --lib --locked --timings -E
'test(combined_reads::read_retry::tests::)'`

The independent shared cases are in
`fixtures/wire/read_retry_decisions.json` (standalone `cases` and caller
`binding_cases`). Python materializes reviewed expected values; Rust and
TypeScript validate them independently. Existing catalog result bytes,
persisted formats and digest inputs are unchanged.
