# Workbench trail and saved-work read contracts

Core owns the request, response and pure read decisions. The service's
Workbench records owner admits the caller, index, roots, session and
disclosure. Store reads the Workbench database, validates row keys and
digests, and supplies the bounded snapshot. Each operation has one
canonical native handler at the service record boundary. CLI, I2, I3,
Workbench and MCP pass equivalent requests, scope and disclosure to that
handler. [Persisted Core types](CONTRACT.md) · [Store](../../../airk-store/src/service/workbench_records/CONTRACT.md) · [Service admission](../../../airk-service/src/workbench_records/CONTRACT.md)

Use the existing 1A selection and exact source locator. Each call binds to
one admitted index. A locator or opaque ID confers no additional authority.
A positively bound 1C live session can exist with zero event rows. A
retained 1D sequence head proves a session allocated a sequence. Capture
and coverage remain unknown when there is no separate observation of them.
A durable roster for sessions that never produced events would need its own
reviewed format under decision 11.

## Retained trail sessions

The management roster uses the same event expiry and source-locator admission
as an exact trail query. It lists canonical Workbench session IDs for one
admitted index, in ID order, after the optional exclusive `after` ID. A session
requires at least one visible retained event. Empty live sessions and vendor
session IDs are outside this roster. The page includes the exact index, visible
sessions, optional `next_after`, and `scan_limited`. A bounded scan can return
no visible continuation. It reports that limit even when no session qualified.
A continuation names a visible session and grants no read authority. Each
page takes a current snapshot.

The verified owner CLI and editor call the Workbench records owner. The
authenticated browser uses the project-selected read `workbench_trail_sessions`.
The browser inherits the whole-root membership and original deadline checks
used by `trail_query`. The roster is outside the advertised MCP tool catalog
and loopback callers cannot use it.

## trail_query

Unknown fields, unknown tags and duplicate keys refuse. These arguments
are optional. JSON null has the same effect as omission.

| Argument | Meaning |
| --- | --- |
| session | current by default, or exact canonical Workbench session ID. Current requires an admitted owner/session binding. |
| since, until | Inclusive lower and exclusive upper Unix millisecond bounds on observed_at_ms, each within the JSON safe integer range. An interval with both bounds must have since less than until. |
| since_seq | Exclusive lower sequence bound, including zero for the beginning. Mutually exclusive with either time bound. |
| kinds | Unique nonempty list of 1D event kinds. Omit for all. |
| path | Exact {source_root_id,source_relative_path}, within the selected roots. Matches only a structured event locator. |
| capture | outline default, or full_text up to admitted disclosure. |
| limit | Whole events, default 50, range 1–100. |
| max_bytes | Complete compact result bytes, default 32,768, range 4,096–65,536. |
| cursor | Opaque native continuation of at most 4,096 bytes. |

Traverse strictly increasing durable sequence within the resolved index
and session. Apply time as a predicate independent of sequence. A
TrailCursorBinding binds the service instance, admitted scope identity,
index and exact root set, effective capture, normalized selectors and
budgets, resolved session, last examined sequence and the first-page
sequence high-water mark. Authenticate it through the native cursor
owner. A changed binding, failed authentication or examined sequence
above the fence returns cursor_expired. Later appends stay outside the
window. Each page takes a fresh now_ms and drops a row at or after its
expiry. Only retained, admitted rows feed summaries and comparisons.
Recheck removal on every page. A missing sequence alone proves no gap.

TrailQueryResult has schema airk.workbench.trail-query/1 and a result
containing a page or typed refusal. Page fields are status, nullable
index_id and session_id, recording, client_coverage, nullable
supported_capture, disclosed_capture, events, gaps, summary, comparisons, related_leads,
lead_coverage and nullable next_cursor. Arrays are present when empty.
Recording is on, off or unknown. Client coverage is supported, unsupported
or unknown. An event entry contains row, disclosed_capture and
withheld_text. The row is the 1D event projected for
disclosure, with its original capture, sequence, witness, status,
publication and retention. The envelope states the maximum allowed
capture in disclosed_capture. Each row can disclose less than that
maximum according to its accepted capture and safety evidence.

A page with eligible events returns found. Accepted events remain
readable under their original retention after recording is turned off
or the adapter changes. A page without events returns not_indexed for
an absent index, no_session for a missing session binding, recording_off
for a known session whose admission is off, unsupported_client for
a verified unavailable trail channel, or empty for other known
sessions, in that order. Empty preserves the recorder and coverage states.
Unknown capture observations are explicit. Failed admission uses the
native typed refusal and discloses no row, existence or root beyond that
authority.

The byte limit counts the whole compact canonical payload, including
metadata and continuation. A compulsory envelope or first eligible
row that cannot fit returns the typed result {reason: byte_limit,
required_bytes}, with required_bytes null when unknown. A stale or invalid
continuation returns {reason: cursor_expired}. Refusals contain no rows.
A row is never cut or skipped to claim a complete page. Bound examined
rows and work under the original native deadline. If another page
is needed after a bounded scan, include a continuation even when the
current page has zero rows.

### Disclosure and comparison

Any local process can call the tokenless endpoint. Settings disclose
that reach beside Activity recording. Loopback receives the structural
outline. Authenticated private scope can receive recorded full text
with affirmative producer safety evidence. Apply the narrower of
requested, admitted and recorded capture. A one-off path selector,
cursor or session identifier cannot grant access.

Reject absolute, traversal and malformed filter paths. Authorize
root-qualified locators against the index selection before release.
Omit out-of-scope rows and preserve only aggregate gaps. Command and
statement text are null in the outline. A full-text row with uncertain
path safety also projects to outline. The native projector sets
test_labels_safe only for a verified typed receipt whose parser supplies
structured test identifiers. Each label must be at most 256 bytes and
consist of nonempty ASCII letter, digit or underscore components joined
by double colons. The whole label list is withheld when this check fails,
provenance is unavailable, or the row carries an out_of_root gap. Typed
counts remain available.
Private conversation text, permission payloads, agent vendor history and
sent attachment text are outside this operation. Counts from 1D out_of_root
gaps never expose the path strings.

Gaps are {kind,count} entries. Count is nullable when unknown. Include
observed 1D gap kinds and the query observations undisclosed_text,
source_scope_omitted and scan_limited when applicable. Emit a kind once
per page. Unknown aggregate counts remain null.

summary contains edited_locations (unique exact locators in first
occurrence order) and test_receipt_event_ids. The typed receipt rows
carry their counts and safe failing names. comparisons group same-turn
asserted_event_ids and observed_event_ids, side by side in page order.
Each group has turn_id and executions. Each execution has execution_id,
nullable termination and output_check_event_ids. Join launch, exit and
check only through the same admitted index, session and execution.
A launch without a witnessed exit stays unknown. Exit 0 describes the
process result. An empty output check list leaves behavior open. An
agent claim stays asserted even when a transport observed the statement.
All comparisons describe the bounded slice and carry its gaps.

related_leads are {locator,basis} with basis related_open_not_witnessed.
They derive from canonical 1A related-code results with their exact
source publication. Filter each against witnessed reads of the exact
index, root, relative path and revision in the comparison scope.
A lead is an investigation target. Missing open witnesses do not prove
no open occurred. lead_coverage is complete, partial or unavailable
for the slice. Never rebind a captured source to the latest publication.

A foreground case witness uses the exact project case route. The generic
Activity trail and Workbench notices withhold its complete receipt. An
explicit single-record request admits the live project and both input
locations before returning case details.
[Case witness](CASE_WITNESS_CONTRACT.md)

## read_work

The request has ref {class,id} for an accepted decision, brief,
review_note, selected_evidence, change_report or activity row. A retained citation resolves
through its selected_evidence record reference. view is detail by
default or trace. limit, max_bytes and cursor have the same bounds as
trail_query. Cursor is valid
only for trace. WorkCursorBinding binds the service instance, admitted
scope identity, index and exact root set, disclosure including loopback
policy revision, immutable root record reference, normalized view and
limits, and next direct reference offset. Read the current policy for
each page and before release. A changed binding returns cursor_expired.
The trace pages at most one direct reference hop. Scope admission
precedes lookup.

ReadWorkResult has schema airk.workbench.read-work/1 and a result
containing a page or the same typed refusal as trail_query. Page fields
are status (found, expired or not_found), view, ref, disclosure
(titles_only or full_text), nullable record, references and nullable
next_cursor. A found record carries a title, nullable decision_owner,
citations, nullable locator and nullable full_text. The listed classes
have no saved title field. Generate labels from class and, for briefs,
the stored brief version. The labels are Decision, Brief v{version},
Review note, Selected evidence, Change report and Activity. Never derive a title from free text. Use the
stored decided_by as nullable decision_owner for decisions, preserving
its unverified authority. Citations carry their saved reference and
relation (reference or correction). List a correction first when present.

Under the 2 December 2026 user decision, the tokenless loopback endpoint
defaults to titles_only. It returns record existence, class, title,
status, decision owner, citations and locators with exact revisions.
Decision, brief and review-note text and evidence excerpts are absent.
An off-by-default setting enables full text for admitted indexes and
roots. Its control warns that local programs running as the user can
read saved records. Turning it off revokes full text immediately. A
policy revision change invalidates prior loopback cursors, including
after re-enabling the setting. Synchronize final disclosure with policy
updates. If the revision changed while assembling the first page,
reproject using the current mode before releasing any result. A stale
continuation returns cursor_expired. Authenticated owner-private CLI and
I2 sessions receive full text from verified same-human scope without the
loopback setting. Admin web discovery and ordinary record views use
titles-only projection, independently of the MCP setting. The admitted
I3 record expander can request the saved text of one exact record in Detail
mode. The native projection binds this access to its class and identity and
rejects a different record, a trace, or a continuation. No public input
selects the owner-private caller. [I3 disclosure boundary](../../../../docs/campaigns/workbench-v2/local-trust.md#browser-record-disclosure)

Full text includes the admitted class-specific body fields, save time
and retention. The root record carries its original locator or
citations in either mode. All structured locators carried by the row
must be inside the admitted roots. A row with an out-of-scope locator is
not_found. At or after expiry, return status without a record. Removed
or missing rows return not_found. Class-off controls new persistence.
No mode returns conversation prompt, reply, attachments or hashes.

Detail includes saved citations. Trace includes a bounded page of
direct reference entries in saved order. Each has reference, nullable
retained_locator and status resolved, expired, missing or unresolved.
Apply scope and retention checks to each target. A surviving, admitted
locator preserves root, relative path, content hash and exact revision
even after the excerpt expires. Referenced bodies are outside the
trace. Inaccessible targets report missing without their locator. An
eligible source that cannot be resolved stays unresolved. A byte
refusal never yields a partial body. The common response ceiling can
produce byte_limit for a large saved row even at the maximum.

## Project record list

The canonical `read_work` operation accepts a second request shape with
`view: "list"`, required `project_id`, and optional `classes`,
`retention`, `limit`, `max_bytes` and `cursor`. It has no `ref`
field. `classes` is a nonempty set of decision, brief, review_note,
selected_evidence, change_report, activity, saved_query or
reusable_read_plan. Omit it to admit all listed classes.
`retention` is `days_90` or `until_removed`. Omit it to admit both.
Use the existing read_work limits. An unsupported class, duplicate
class, unknown argument or detail/list selector combination is invalid.
An Activity record is a saved summary. Trail events continue through
trail_query.

The caller selects exactly one admitted index and a current Project
that has a membership in that index. A narrower caller selection must
already admit that Project. Match row locators against the intersection
of the Project's current membership atoms and the caller's admitted
source scope. Require a recorded locator for a partially covered
index. Unlocated rows are eligible only when the Project covers all of
the index's enabled roots. A reference with a qualified locator keeps
that locator. In a partial scope, omit metadata for a reference that
has no qualified locator and whose record is outside that Project or
unavailable. Never infer Project membership from prose, a path in an
unresolved link, or an archive ID.

A page has schema `airk.workbench.read-work-list/1` and a `result`
containing either a page or the same typed refusal as other Workbench
reads. Page fields are `project_id`, `index_id`, `disclosure`,
`records` and nullable `next_cursor`. An item has `ref`, `status:
"found"`, nullable `owner` and `record` with titles, decision owner,
citations, locators and optional full text as in an admitted detail
response. The owner is the recorded decision-maker or review-note author
when available. Never infer an owner from prose. Change
report and Activity titles are fixed class labels. Conversation payloads
and expired rows are absent in every mode. A class switch applies to
new writes. It does not hide still-retained records. List results never
follow linked bodies.

The cookieless browser list is always `titles_only` with null
`full_text`, regardless of the MCP setting. A browser detail action
must explicitly name one record and the browser's direct full-text
adapter requires whole-index coverage. CLI and VS Code receive `full_text`
through the verified owner channel. MCP uses the current decision 8
policy, with titles only by default. The list adds no advertised tool.
Use the same native result for every transport with matching input,
scope, disclosure and snapshot.

Return rows in ascending stable record ID order. On the first page
sample a Store snapshot, the highest stored ID and a strict save-time
cutoff at the sampled clock. Skip rows saved at or after that cutoff.
A fresh list can see them. Recheck expiry and scope on every page.
Use bounded keyset reads and advance the examined ID through filtered
rows. An empty page can carry a continuation when the scan budget
ends. Bind cursor authentication to service instance, catalog revision
and admission identity, exact index and Project atoms, disclosure
including the MCP policy revision, normalized filters and limits, cutoff,
upper ID and last examined ID. A mismatch refuses with `cursor_expired`.
As with other reads, return `byte_limit` with the required size when
one eligible item cannot fit on an empty page. Preserve complete items
and never skip an eligible item at a byte boundary.

### Witness references in saved records

Full-text record reads include a witness reference only when the read
owner can resolve its retained trail target under the current scope.
The target must still be retained, and its recording index and any
source locators must admit an ordinary trail read. Case witnesses and
MCP read witnesses require separate authority and are omitted from saved
record responses. Missing and unavailable targets leave no omission
entry. Record detail, trace and both lists apply the same projection
before computing byte budgets and continuations.

## Cross-index project browsing

Decision 82 exposes `read_work` with `view: "project_list"` and the same
`project_id`, `classes`, `retention`, `limit`, `max_bytes` and `cursor`
selectors as `view: "list"`. The service scans only the intersection of
the named Project's live membership and the caller's admitted indexes.
Use an admitted subset to restrict the browse. The default page is 50
rows and 32 KiB. Limits are 100 rows, 4–64 KiB and 256 candidate rows
examined per page. Expired records and conversations are outside the
browse policy.

The service checks each candidate's owning index and every indexed
locator against enabled roots and exact Project path predicates. A
partially covered owning index requires a qualifying locator in that
index. Admitted citations in other Project indexes retain their recorded
root, path, revision and content hash. Before delivery the service
checks the current catalog revision and grant again.

The `airk.workbench.read-work-list/2` result carries `project_id`,
`disclosure`, `records` and nullable `next_cursor`, or a typed refusal.
A found row adds its owning `index_id` and the record's save time,
`saved_at_ms`, to the existing found record fields. Under decision 156
the time is there at either disclosure, because the records of one class
have the same title. It is in this row only. The titles-only
`read-work-list/1` row and record detail, which MCP can read, do not
have it. An omitted row carries only `status: "omitted"` and its
`reason`. `outside_scope` reports a locator outside the live grant.
`scope_unverifiable` reports a row without a qualifying locator in a
partially covered owning index. These rows count toward the same limits
and retain their place in the order. Class and retention filters operate
on admitted rows. Changing a filter cannot test a withheld row's
identity, class, retention or contents.

Pages advance in ascending `(index_id, record_id)` order, including
across duplicate IDs in different indexes. The cursor keeps the first
page's save-time cutoff, upper key and last examined key. It encrypts the
keys and authenticates the service instance, catalog revision, scope
identity, member root and path predicates, disclosure, normalized
filters and bounds. A continuation is authorized solely by the
presenting caller's live grant. I2 owner sessions and the console also
bind their cursors to the issuing grant nonce. A different live grant
cannot continue one of those cursors even when the scope matches. I3
and standalone `airk records` can continue a page in a later request or
invocation under an equal scope and disclosure. Each page requires its
own live grant, including when the previous request's grant has ended.
Missing or revoked grants receive the transport's typed scope refusal.
Changed cursor bindings, including narrower scope or disclosure, return
`cursor_expired`. A page may contain
only omissions, or be empty and still carry a continuation. A row that
cannot fit on an empty page yields `byte_limit`.

The framed I2 owner channel, the console and `airk records list` use
owner disclosure. A console whose Corpus Status read refuses a partial
scope confirms the live window grant through the catalog. Publication
coverage stays unverified. Project I3 uses `search.call` with titles and
provenance only. A user can explicitly request details for one record
through the separately fenced I3 detail action. MCP in 1.9 keeps the
single-index `view: "list"` and `airk.workbench.read-work-list/1` under
its existing disclosure policy. MCP has no cross-index listing. The
single-index recipe picker also keeps `view: "list"`. Both views share
the canonical service owner and bounded Store enumeration.

## Native verification

The service uses one read-only Store snapshot per request and reuses 1A
for qualified locations and related leads. The Rust owner validates the
arguments and emits request and result schemas and semantic cases. Store query,
cursor authentication, live capture and the transport adapters consume the
reviewed contract. Compare complete results for identical request,
admitted scope, disclosure and snapshot. Normalize only documented
transport framing and timing. Exercise real CLI/session, Admin,
Workbench and MCP paths before qualifying parity. [MCP catalog draft](../../../airk-mcp/src/workbench_reads/CONTRACT.md) · [Plan](../../../../docs/campaigns/workbench-v2/implementation-plan.md)
