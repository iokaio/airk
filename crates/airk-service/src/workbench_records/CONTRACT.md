# Workbench repository admission

The resident service owns the private Workbench data and supplies the
admitted installation control root and index scope. [Store's database
contract](../../../airk-store/src/service/workbench_records/CONTRACT.md)
owns the versioned SQLite database, its schema and transaction rules.
[Core](../../../airk-core/src/workbench_records/CONTRACT.md) owns the
encoded payloads and digest inputs.

The service binds an existing protected control directory with the native
directory pin and calls the Store repository API. The admission adapter
opens the fixed Workbench child without following links, creates an
owner-private child only for writes and passes a pinned directory handle to
Store. It checks the database and journal with the native owner-private
regular-file policy. Native application code supplies the selected index and
admitted roots before using the repository. The service's boundary tests
exercise real private directory admission and the Store API together.

## Read admission

Decision 82 authorizes the [project record browse wire contract](../../../airk-core/src/workbench_records/READ_CONTRACT.md#cross-index-project-browsing).
The canonical `read_work` list scans one Store snapshot and applies the
intersection of the live Project membership and the caller's grant per
candidate. Each retained record is read from its owning index. For a
multi-index turn, decision 63 assigns that owner using the turn's write folder
or the recorded read-only fallback. A Records list reads saved metadata and
recorded locators, so an admitted member can contribute retained records
while its search publication is pending. The service fences delivery against
the live selection. A
withheld row contributes an anonymous typed omission. The continuation
encrypts potentially withheld storage keys. The caller's live grant
authorizes each page. I2 and console cursors additionally authenticate
the issuing grant nonce. I3 and standalone CLI cursors can span
requests or invocations with the same scope and disclosure. The I3
HTTP route registers a fresh grant per request and keeps it through
delivery. Evidence and record cursors carry position and consistency
bindings only. I2, the CLI and the console use owner disclosure. Project I3 list responses carry titles and
provenance, and the existing single-record detail action admits text.
MCP 1.9 retains single-index list /1 under the loopback disclosure
policy. Cross-index listing is available through the private owner and
project browser routes.

The service runs trail_query and read_work in one Store snapshot against an
admitted catalog index and enabled roots. The native scope and deadline stay
with the request. Public loopback supplies structural trail capture and the
current saved-work disclosure. Verified owner-pipe, window and native Admin calls
supply owner authority. A Project-scoped trail read requires whole-root
access to every enabled root of the selected index. Receipts and other
unlocated observations have no reliable attribution to an individual
root. Saved-work detail still admits whole roots from a narrower grant.
The service checks the live selection before reading and before handing off
the result. Full-text list and detail projections resolve witness links by
owning index in the same record snapshot. Only ordinary retained trail
targets with direct trail admission and admitted locators can remain.
Private case and MCP witnesses, expired targets, missing targets and
unavailable locators leave no omission entry or reference count. Titles-only
reads need no witness lookup. List and detail bounds apply to the resulting
projection. The canonical envelopes are used in both MCP copies
and the native response. [Core read contract](../../../airk-core/src/workbench_records/READ_CONTRACT.md)

Single-index and trail cursors use a fresh HMAC-SHA-256 key per service
instance. Their MAC covers the operation domain, the typed current
context and the exact position. Project list /2 cursors use
authenticated encryption. Each read verifies the current scope,
disclosure and selectors before accepting the position. The Store
rechecks expiry when it opens each page.

A related lead uses canonical 1A evidence at a recorded edit publication.
The service attempts one edit target with an unambiguous admitted root and
up to eight candidate locations under the original deadline. When it cannot
establish exact provenance, the response discloses partial or unavailable
coverage. An observed open of the same location removes that lead.

The verified owner can inspect and change the saved-work loopback setting
with airk records settings disclosure. Omit flags to read. Pass
--full-text true or --full-text false to change it. Every response includes the
local-program warning. [Persisted setting](READ_POLICY_CONTRACT.md)

The Workbench lifecycle host supplies the live owner, exact index and
session, current W4 scope identity and verified issuance of the incoming
notice cursor. It reads a canonical outline page with the exact session,
since_seq from that cursor and a limit of 32. The internal Core I2 projector
takes the admitted TrailPage, owner ID, W4 identity and verified-range
boolean. The host retains issuance, rechecks scope and owner before delivery,
and carries the projected body in the existing frame. Current agent-host
session registration is needed to distinguish live empty or unsupported
sessions without a sequence head. Historical reads use exact session IDs.
Browser Records and editor Record settings expose an outline for an exact
session and retain the original request, response, and continuation. The
CLI uses the same owner through `tools call trail_query` with a named index.

## Recording qualified console results

The installed Windows receipt route applies the hook event flag and
silenced-folder rule independently of the retired injection settings.
It resolves the submitted working directory once and uses the same
canonical path to check policy and match the live turn. An unresolvable
directory opts out. A denial on either the submitted or canonical path
wins. The route checks current policy before asking for host membership
and again after membership is witnessed, within the original deadline.
The Activity policy applies in the append transaction. Only an exact
verified image, live peer and uniquely bound
Workbench participant can create a console receipt. Failed test labels
are retained only when the parser provides a list of safe structured
identifiers. Counts cover a single reconciled suite when its totals are
available. Command, console and vendor text are omitted.

## Workbench records and transfer on the owner pipe

The verified I1 owner submits `WorkbenchRecordsOwner` with one closed
`request` action. The browser and MCP cannot call this method. The CLI
submits it: `airk records owner --json` reads the request JSON on stdin.
VS Code has no command for it; its **Manage Record Settings** and **Read
and Export Workbench Records** commands use their own routes. File operands
are explicit absolute local paths. Export publishes a new private file
and refuses an existing destination.

| Action | Fields besides `action` |
| --- | --- |
| `export` | `source`, `classes`, `output` |
| `preview_import` | `input`, `classes` |
| `apply_import` | `input`, `review` from preview |
| `reopen_import` | Portable `key`, optional legacy `mapping` |
| `project_transfer` | `scope` and `request`, defined below |
| `remove_import` | Portable `key` |
| `trail_sessions` | Native `scope`, bounded roster `query` |
| `preview_trail_removal` | Native `scope`, exact `session_id` |
| `apply_trail_removal` | Same native `scope` and `session_id`, original `review` |
| `recipe` | One native scope and one typed save, removal preview or exact-snapshot removal for a recipe record. |
| `save_report` | Native `scope`, `id`, `input` with only the report body |
| `reopen_report` | Native `scope`, `id` |

The browser's recipe route requires a retained same-user peer, one current
Project/index selection, and membership covering every enabled root in that
index. It shares native record writes and exact-snapshot removal. The route
exports a selected recipe at its reviewed snapshot or explicitly selected
recipe classes. The class export uses the owner export's manifest,
capture counts, and omission receipts. Uploads
take portable bytes within the existing browser request limit. Import review
uses the same manifest and duplicate validators as owner transfer and binds
the token to the local installation, Project and index. Browser callers have
no file-path control. A mixed bundle can be reviewed for its selected
recipe classes. Browser recipes have a 60 KiB bundle limit within the
Admin request bounds. The native owner validates the exact retained /2 archive layout and admits
its /3 marker after a multi-index import commits. An older build refuses a
/3 archive. The browser recipe paths keep their selected recipe classes.

A native scope names `index_id` and lists enabled root IDs in `roots`.
An empty list selects the index's enabled roots. An export source names
`kind: native`, `scope` and a logical `workspace`, or `kind: archive`
and one `origin_scope`. A destination mapping names a native `scope`
and pairs each incoming `root_scope` with a `source_root_id` in `roots`.
Mapping only checks indexed metadata in the admitted catalog and keeps
its result separate from sender provenance.

The preview token binds selection and manifest to this service instance.
It expires after 30 minutes or eviction from the 64 most recent previews.
Reopen a preview after a restart. Retry an accepted apply with the same
review token or a new preview. Current expiry and capture are reapplied.

Activity removal previews identify one index, one exact Workbench session and
the exact retained event count and digest. The service review binds the
canonical root selection, catalog namespace and revision, and expires with
the normal instance-local review window. An append, prior removal, changed
scope, missing review or changed catalog refuses an apply. The Store checks
the exact snapshot in an immediate transaction and keeps the sequence head.
New appends retain normal Activity recording policy. The browser directs
removal to the verified CLI or editor owner.

Decision 82 uses the owner request `project_transfer`. Its `scope` names
the catalog `project`, the existing Workbench `selection`, and optionally
its live `window` identity and lease. CLI and the editor's owner command
accept the same input. The console binds the supplied selection to its
current window. The request's `operation` selects the following fields.

| Operation | Fields |
| --- | --- |
| `preview_export` | `class` |
| `export` | `classes`, `output`, optional `record` or `archive_origin` |
| `preview_import` | `input`, `classes`, optional `mappings` |
| `apply_import` | `input`, `review`, optional `mappings` |
| `reopen_import` | Portable `key`, optional `mappings` |

An individual `record` takes the reviewed `index_id`, `kind`, `class`,
`id` and `snapshot`. A root mapping names the portable `origin_scope`
and `root_scope` and the local `index_id` and `source_root_id`. The
service binds the import review to the current project grant. It
returns a scoped resolution for each retained citation. The unscoped
owner import returns `destination_project_required` for a v3 file. The
legacy single-index mapping also refuses to resolve a multi-index item.

The browser accepts a live Admin index or project selection. It accepts
`workbench_records_preview` with `class` and `scope_identity` and
returns titles-first summaries. When a citation is withheld, the preview
snapshot is the framed digest of the compact omission object under
`airk.workbench.transfer-omission-preview/3`. The native digest of the
hidden body stays within the repository. The user's per-record download action
calls `workbench_record_export` with the same scope and the reviewed
record fields. The service returns the compact bundle containing the
record or its typed citation omissions. Linked targets keep their own
detail requests. Conversation remains reserved to the owner. Browser
bulk export and upload retain their recipe-only scope.
[Recorded transfer contract](../../../../docs/campaigns/workbench-v2/record-transfer-v3-proposal.md)

## Project disposition admission (decisions 57 and 58)

The project browser route and the private record owner call the same service operation. The editor and console attach the current native window identity and lease. The service matches the request selection to that grant. A project browser request or private project request without a window obtains a scoped observation for the requested project. All paths check the owning index, current catalog revision, selected roots and project path predicates.

The service checks each citation's index, root and path against the live project grant. Decision 69 saves the supplied locator, recorded publication and selected excerpt in one transaction. The current publication supplies a freshness observation. An out-of-scope citation or a mismatch within an identified publication refuses the whole save. The receipt includes the recording and retention outcome.

Reopen checks each reference against the current project. Admitted citations report `current`, `changed` or `could_not_verify` with the recorded locator. Withheld or expired entries retain an opaque record ID and a typed reason. The summary omits saved text. Reading details takes one explicitly selected record ID and returns the saved excerpt when retained. Decision 82 uses the same scope predicates for portable export. When an admitted note cites an out-of-scope source, the bundle carries a typed omission and withholds the note body.

### Decision 69 refusal inventory

| Check | Classification and required outcome |
| --- | --- |
| Current publication unavailable or different, or source missing from the current publication | Freshness. Save the selected evidence as recorded. Report changed or could not verify on reopen and retain the saved text in the admitted detail. |
| Saved row missing, expired or recording disabled | Retention or policy. Keep the typed outcome. |
| Changed selection or grant, outside-scope index, root or locator, or decision 21 disclosure failure | Authority or privacy. Refuse an inadmissible write and withhold the inadmissible citation on reopen. |
| Transfer digest, reviewed removal or cursor bound to an earlier observation | Integrity. Preserve the existing refusal. |

## Catalog and records lock order

The catalog permit precedes SQLite wherever their lifetimes overlap. The private recorder holds the exact live selection through append and commit. The direct owner takes the issue permit around the full session scan. Its row visitor performs no further catalog check. For reviewed trail removal, the repository asks for admission before opening the database. The service holds that permit through rechecking the plan, deleting the reviewed rows and committing. The same order applies to a saved change report and to the policy and expiry check before publishing a native export.

The unified read path checks cancellation and its deadline while scanning. It closes the snapshot before final scope admission for delivery. ReadTurn checks the owner and selection before and after its policy read. Import archive cleanup and retention processing acquire no catalog permit inside SQLite. Recipe and disposition operations acquire their permit before entering the repository. The service releases the import archive transaction before retiring its review tokens.

## Project case acceptance (decisions 59 and 60)

The resident Workbench record owner implements one project-case operation
inside the decisions 57–58 disposition route. The browser uses the existing
project path, retained peer, origin and CSRF fences. The route admits the
current WindowScope to the same project and owning index. The native owner
route, console, CLI and editor supply their live window identity and lease
through the existing owner adapter. None of those routes can finish a run.
The browser cannot submit a native lease or return raw document bytes.
[Witness qualification](../../../airk-core/src/workbench_records/CASE_WITNESS_CONTRACT.md#qualification-acceptance-and-reopen)

The Rust contract extends the closed project request with these actions.
The surrounding selection, owning index and stable Decision ID have the
same meaning as the existing disposition request.

| Action | Additional fields and outcome |
| --- | --- |
| `qualify_case` | Exact `run_id` and `case` with reviewed project, build, fixture, format and ordered `expect` and `literal_sha256` checks. Returns qualified metadata or one typed refusal. |
| `accept_case` | Same `run_id` and `case`, plus `author` and `text`. Requalifies and returns the Decision save receipt or one typed refusal. |
| `reopen_case` | No additional fields. Returns saved Decision metadata and current qualification status, or a typed unavailable record outcome. |
| `read_case_detail` | Exactly one `record_id` identifying this Decision or its linked evidence. Returns the one Decision's saved text or the single linked case receipt respectively. |
| `read_case_run` | Exact `run_id` chosen by the person. Returns that one admitted native case receipt and current qualification. No list prefetches it. |

A qualified save uses the existing single-index `RecordBody::Decision`
with the reviewer's text and stated identity, unverified authority and no
correction. Render `decided_by` as **Recorded by**. The owner assigns the scope string `case:<case-id>` and
creates one SelectedEvidence record with the fixture locator,
location-only capture and exactly one witness reference to the run event ID.
The Decision's sole record reference is that evidence record plus the exact
fixture locator. The native owner derives the evidence record ID from the
first 16 bytes of `framed_digest` in domain
`airk.workbench.case-evidence/1` with the owning index ID, Decision ID and
run ID as UTF-8 fields. An all-zero result refuses. Store commits both rows
together under their existing format and capture policies, or records neither.
Both classes must admit the write. An uncertain retry keeps the original
IDs and retention and rechecks current witness and scope before answering.
An existing Decision with a different case or evidence link is an identity
conflict.

Reopen resolves that exact same-index reference chain, checks its structure
and derived identity, and repeats the qualification using the receipt's
frozen declaration. Resolving the receipt cannot itself approve it anew.
An absent, expired, changed or out-of-scope evidence link leaves the Decision
metadata reviewable with the typed reason and no substituted receipt.
Native probes cannot upgrade sender evidence from a portable archive. A
portable Decision may carry its original prose and locators where existing
rules permit. A portable bundle carries no qualified local case witness.
A skipped case-witness item is reported in the export result. The portable
v2 bytes and import trust rules remain in force.

Under decision 21, browser summary returns existence, status, kind, owner
and admitted locators, with only the native qualification code. The user
opens one Decision or linked receipt at a time to see its detail. CLI and
editor may read the same complete single-record result on the private owner
channel. CLI provides human text and JSON. Editor types and semantic cases
come from the same Rust schema as browser and console. Equal scope, case,
run and disclosure requests return identical structured results, including
the exact build, fixture, format, output, assertion outcomes and unavailable
reasons.
