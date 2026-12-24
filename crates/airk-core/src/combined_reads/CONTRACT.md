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
