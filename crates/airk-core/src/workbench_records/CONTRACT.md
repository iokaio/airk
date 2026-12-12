# Workbench trail and local record formats

Core owns the native payloads and validation for Workbench v2. The [Store
database contract](../../../airk-store/src/service/workbench_records/CONTRACT.md)
owns durability and reopen. The service admits the installation and scope. Workbench decisions 6, 7 and 11
authorize the original formats. Workbench decision 37 adds the saved query
and reusable read plan classes. The transfer contract owns portable bundles
and their manifest. [Workbench decisions](../../../../docs/campaigns/workbench-v2/decisions.md)

## Common encoding and identity

Payloads are UTF-8 JSON objects. A field listed as nullable is present with
either its typed value or JSON null. Arrays are present even when empty.
Readers refuse missing fields, unknown fields and tags, duplicate object keys at any depth (duplicate_key),
unknown schema versions, and invalid identities or field combinations.
Writers emit compact JSON. The store hashes the exact accepted payload bytes
and verifies the digest before decoding. It keeps the digest beside the bytes.
Readers verify the stored bytes directly. A mutation to those bytes changes
the digest. The payload version governs compatibility independently of field
order. The digest domains for trail, record and nested conversation
payloads are **airk.workbench.trail-event/1**, **airk.workbench.record/1** and
**airk.workbench.conversation/1** respectively. Each digest uses Core's
framed_digest with one field containing all bytes of the corresponding JSON
object. A conversation embedded in a record is covered by the enclosing digest.
The store persists no separate conversation digest.

The admitted index ID is the storage scope. An event ID or record ID is a
nonzero, opaque 128-bit value written as 32 lowercase hex digits. The native
producer allocates one ID per logical write and carries it through retries.
Trail callers supply **id, index_id, session_id, turn_id, observed_at_ms,
witness, status, publication, gaps, event**. Record callers supply **id,
index_id, body**, including conversation identity and turns for that
class. Only the service stamps schema, sequence, saved_at_ms, retention
and admitted capture before encoding and computing the payload digest.
IDs stay stable across reopen. The full key includes the storage scope and
row kind (event or record). A conversation ID identifies the continuing
Workbench conversation across immutable record snapshots. A session ID
identifies a Workbench agent session, and a turn ID identifies one send.
These use the same opaque encoding. A vendor session ID, process ID, relative
path, revision and event sequence each have separate meanings. The service
binds registered host turns and attributed hook observations to those IDs.
[Native session and execution admission](../../../airk-service/src/workbench_records/BINDING_CONTRACT.md)

A record reference has **class, id, locator**. Locator is nullable and
allowed only for selected_evidence. When the service saves a disposition
with selected evidence, it binds that reference to the evidence's locator.
The locator retains index, root, publication, relative path, content hash
when known, and optional line range. The reference retains no excerpt and
opens no source by itself. A witnessed event reference has
**event_id**. Both resolve in the owning record's index scope. A source
locator has **index_id, source_root_id, publication, source_relative_path,
content_sha256, lines**. It uses Core's catalog IDs, RevisionToken and
Sha256Digest. The hash and the inclusive one-based **first, last** line pair
are nullable. Paths use canonical root-relative slash form. A locator
identifies the exact pinned publication. Verification of current saved bytes,
resolution and source admission are separate observations. Native admission
must authorize every referenced index and root. The minimum 1D path accepts
locators in the owning index, with any admitted source root in that index.

Times are nonnegative Unix milliseconds within the JSON safe integer range.
Sequences are positive integers in that range. A persisted row's retention
has **mode, expires_at_ms**. Mode **days_90** expires 7,776,000,000 ms after
**saved_at_ms**. Mode **until_removed** has null expiry and corresponds to
“Keep until I remove it.” Retention defaults to days_90 independently for
each class. References carry no copied payload and grant no retention
extension. The byte limits are 64 KiB per event and 1 MiB per record.

## Agent decision trail rows

Decision 81 adds schema `airk.workbench.trail-event/5` for an observed
`agent_decision` from the registered Workbench host. The event holds
`decision_id` and `decision`. Its stages are `prompt` with the offered
bounded choices, `resolved` with the nullable answer and the relay outcome,
and `feedback` with a typed agent failure reason. Prompt and resolution use
the same decision ID. A recorded answer establishes what the human chose.
An answered resolution establishes delivery to the CLI's input, while an
unresolved resolution leaves delivery unknown.

Outline retains the stages and choices. Full text can also retain screened
prompt text, option labels and vendor diagnostics. The recording owner masks recognized credentials, including URL userinfo and secret query values, before retention. Ordinary HTTP and HTTPS links keep their surrounding guidance. A local path or an outside working folder withholds the text and labels.
The normal trail retention and scope rules apply.

## Trail event · airk.workbench.trail-event/1

| Field | Meaning |
| --- | --- |
| schema | airk.workbench.trail-event/1 |
| id, index_id, session_id, turn_id | Workbench identities. Turn is nullable for session-level observations. |
| sequence | Service-assigned acceptance order within (index_id, session_id), increasing across writers and restarts. |
| observed_at_ms, saved_at_ms | Time assigned by the witness and time of durable acceptance, respectively. |
| witness | **kind, client, observation_id**. Kind is workbench_host, client_hook, client_stream, typed_receipt, or agent. Client is claude_code, codex, copilot, grok, antigravity, or null for host-only observations. Observation ID is the nullable opaque producer-local correlation ID. |
| status, capture | Status is observed or asserted. Capture is outline or full_text. |
| publication | Nullable pinned RevisionToken for the scope index. A null publication requires a revision_unavailable gap. |
| gaps | Array of **kind, count**. Kind is unsupported, completion_unknown, stream_interrupted, capture_truncated, out_of_root, or revision_unavailable. Count is positive when known and null when unknown. |
| retention | Activity retention at acceptance. |
| event | A tagged object with **kind** and exactly the fields below. |

| Kind | Fields | What the row establishes |
| --- | --- | --- |
| command_launch | **execution_id**, **command_text** (nullable) | The named witness saw a launch. Without a matching exit, completion is unknown. |
| command_exit | **execution_id**, **termination** | The named witness saw a termination. Core's receipt Termination supplies exit with code, signal with number, cancellation, timeout, and unknown. An exit of zero establishes only the process status. |
| agent_statement | **statement_text** (nullable) | The agent made a statement. Status is asserted. A statement that checks passed remains an assertion even when delivered in an observed client stream. |
| output_assertion | **execution_id**, **check_id**, **output** (locator), **outcome** (passed or failed) | An identified check actually evaluated identified saved output bytes. The locator must carry content_sha256. A native observation of the result is required. |
| file_action | **action** (read, edit, or search), **source** (locator) | The witness reported an action against that locator. A client tool report carries the client witness, and source verification remains separate. |
| test_receipt | **execution_id**, **runner** (cargo, dotnet_test, or pytest), **completion**, **capture_state**, **counts**, **failing_names** | Typed console receipt projection with Core receipt Completion and CaptureState. Counts are nullable **passed, failed, ignored** nonnegative integers. An incomplete receipt carries a gap. The witness saw the receipt, and coverage is limited to its reported execution. |
| gap | No extra fields. | The witness identified a recording gap. At least one gap is required. |

Execution and check IDs use the common opaque encoding. An execution links
launch, receipt, exit and output checks in the same index and session.
For launch and exit, the host, a client hook or a client stream can witness
what that channel actually reports. Only native Workbench observation or a
typed receipt from a check can supply an observed output assertion. A console
summary by itself supplies a test receipt. A proposal or user approval
supplies neither a launch nor an output assertion. File action, test receipt
and gap rows have observed status at their named witness's boundary. For a
trail locator the index and publication match the event, and admission
checks the root. The persisted sequence represents storage order. It can
have holes after expiry or deletion and is distinct from acquisition gaps.

Outline is the default. It keeps typed actions and results, root-relative
locations, counts and gaps. At admitted outline capture, non-null
command_text or statement_text returns outline_contains_trail_text.
The service refuses the append before allocation or hashing. Outline
payloads therefore carry null in those fields. Full text is an explicit setting that
permits those fields after admission and existing secret handling. A known
out-of-root path is omitted from both captures, including free text, and
represented as a counted gap. Conversation text and vendor transcripts
remain private. The decision 81 rows carry the selected presentation choice
and relay outcome for the admitted activity scope. Missing client
coverage is recorded with a gap. In particular, Phase 0 established no
Codex turn result in that launch context, partial tool coverage from several
streams, and a Claude permission request and denial. None of those observations
proves an output assertion. [Client matrix](../../../../docs/campaigns/workbench-v2/phase0/client-matrix.md) · [Surface inventory](../../../../docs/campaigns/workbench-v2/phase0/surface-inventory.md)

## Case witness · airk.workbench.trail-event/2

The [case witness contract](CASE_WITNESS_CONTRACT.md) defines the versioned
event under decision 60 and the evidence for acceptance under decision 59. Its version, digest and
admission are separate from the original v1 observations.

## Workspace change rows · airk.workbench.trail-event/6

Decision 88 adds two observations, both witnessed by the Workbench host
(`workbench_host`, null client, `observation_id` equal to the event ID,
status `observed`, a turn ID). They record what changed in the turn's write
folder between the baseline and the settlement. They never attribute a
change to the agent: an edit by the person or another program during the
turn produces the same row. Rows carry no file content, in either capture.

| Kind | Fields | What the row establishes |
| --- | --- | --- |
| workspace_change | **source_root_id**, **path**, **change** (added, modified or removed), **sensitive**, **before_sha256** (nullable), **before_unavailable** (nullable: changed_before_hashed, budget or unreadable), **after_sha256** (nullable), **lines** (nullable **added, removed**) | The file at this source-root-relative path, in the indexer's exact walk spelling, changed during the turn. A rename is a removal plus an addition. |
| workspace_change_coverage | **source_root_id** and **write_folder** (both null when the write folder is outside the project), **observed** (`write_folder_only`), **complete**, **limits**, **window** (nullable **baseline_started_ms, settled_ms**), **counts** | What the witness observed, and every reason the change list may be incomplete. |

Validation: an added row has no before hash and no reason; a removed row has
no after hash; a modified row has an after hash different from its before
hash. A before hash and its reason are exclusive, and a known before hash is
required for line counts on modified and removed rows. A sensitive row keeps
only the path and change kind. Coverage `complete` is true exactly when
`limits` is empty; limits are sorted and unique (time, files, bytes, rows,
unreadable, drain_unconfirmed, baseline_unavailable, settlement_missing,
write_folder_outside_project). Listed rows never exceed 500 or the counted
changes. Every surface renders the fixed label "Changed during this turn"
and the coverage sentence "Only the write folder was observed.", adding
"Partial: some changes may be missing." and the reasons when incomplete
(`WorkspaceChange::summary` and `WorkspaceCoverage::summary`).

Grant disclosure applies the locator path test to the row's root and path.
The trail `path` filter matches a change row's root and path. Formats `/1`
to `/5` keep their bytes. `/6` is portable (see the transfer contract). The
retained vector is `tests/fixtures/workbench_records/trail-event-v6.jsonl`.

## Record envelope · airk.workbench.record/1

The fields are **schema, id, index_id, saved_at_ms, retention, body**. Schema
is **airk.workbench.record/1**. The immutable body is an object with **class**
and the fields below. An edit or correction can issue a new record referring
to the earlier record. Record IDs address accepted snapshots, including
individual immutable conversation snapshots under a stable conversation ID.

| Class | Remaining body fields |
| --- | --- |
| conversation | **conversation**, the versioned object below. |
| brief | **version** (positive integer), **purpose**, **recipient**, **text**, **references** (record references). |
| decision | **text**, **decided_by**, **authority** (unverified in 1D), **scope**, **corrects** (nullable decision reference), **references** (record references). Scope is the person's stated extent of the decision. |
| selected_evidence | **source** (locator), **excerpt** (nullable), **excerpt_state** (location_only, source_excerpt, or edited_excerpt), **witnesses** (trail references). A source excerpt requires a content hash and captured lines. An edited excerpt retains provenance and carries edited_excerpt. Only location_only has a null excerpt. |
| change_report | **requested, decided_by, rationale, changes, evidence, remaining**. Each is an array of statements with **text, basis, references**. Basis is observed_result, stated_rationale, inferred_risk, or open_question. An observed result needs a reference to its evidence. |
| review_note | **text**, **author**, **disposition** (nullable), **references** (record references). Disposition is request_owner_approval, offer_patch, hold_sign_off, or accept_wording. Dissent and annotation can be recorded as text. |
| activity | **session_id**, **through_sequence**, **state** (reviewed, reverted, observed, passed, or unknown), **witnesses** (trail references). The activity class also governs retention and admission of trail events. |
| saved_query | **recipe** contains **title**, **capture**, and **inputs**. Full text keeps the exact query and supplied mode, language, evidence category, include and exclude path prefixes, result limit, byte budget, and full-chunk setting. Omitted arguments keep the native defaults. |
| reusable_read_plan | **recipe** contains **title**, **capture**, and **inputs**. Full text keeps the relative path prefix, ordered read steps and bindings, budgets, and output selection. A fresh native Parse preparation supplies the admitted scope, publication and digest. |

A recipe record stores portable inputs only. The full-text default allows
rerunning a saved recipe. Outline capture retains the title and sets the
inputs to null. Supplied inputs must fit 24 KiB. Portable plan steps refuse
catalog selections, cached response data, publication tokens, continuations,
and literal provider IDs tied to a publication. The native read planner
validates execution under the current admitted scope.

Record prose is private. It carries the stated authority and scope as entered.
A reference to expired, removed, or unresolved evidence remains explicit on
reopen. If a class is off, another class does not automatically copy its
payload or resurrect it through a retry.

## Conversation · airk.workbench.conversation/1

The fields are **schema, conversation_id, supersedes, title, state, capture,
turns**. Capture is outline or full_text, stamped from the conversation
class policy.
Schema is **airk.workbench.conversation/1**. Supersedes is a nullable
conversation-class record reference. State is open or closed. Turns have
**turn_id, session_id, prompt, reply, sent_packet**. Prompt and reply are
nullable. Sent_packet is nullable, otherwise it has **destination, attachment,
attachment_sha256**. At outline capture, prompt, reply, attachment and
attachment_sha256 are all null. Full text requires an explicit conversation
policy setting. At full text capture, the prompt is curated user text, a
reply may be absent, and a sent packet retains the exact redacted attachment
UTF-8 and its raw SHA-256. Conversation capture and activity capture are
independent settings. Reopening local saved history neither resumes a vendor
session nor sends a prompt.

## Retained fixtures and semantic cases

The [fixture directory](../../tests/fixtures/workbench_records/) contains
invented samples for each version. The trail fixture has four events that
distinguish launch, successful exit, agent assertion and an evaluated output
check. The record fixture pins the minimum hold-sign-off disposition and its
selected evidence. The conversation fixture pins its nested version and null text at outline
capture, and the exact UTF-8 attachment digest at full text capture. The
retained semantic fixture states the interpretation and refusal outcomes.
Rust decodes each literal vector through the native owner and asserts the
fixture expectations before emitting the cases.
These shapes are private native inputs to the existing generation pilot
when a transport consumes them.

## Project dispositions

A saved ReviewNote with one of the four dispositions can refer to evidence from multiple indexes through the project-admitted operation in decisions 57 and 58. The note retains its owning index. Each SelectedEvidence record belongs to the index in its SourceLocator. The project-only record decoder validates each referenced locator against its explicit index. The ordinary WorkRecord decoder and SourceLocator validator still require the owning index. Both paths retain the original record schema and payload digest inputs.

### Decision 63. Evidence index in a recorded turn

A trail event’s index owns its session. For a project-admitted observation with a source or output locator, the locator identifies the evidence index and publication. The single-index validator still requires matching indexes. The project validator accepts the locator’s separately admitted index. The JSON fields, native bytes and retained v1 fixture use the same encoding.

For an observed writable folder outside the project, the registry writes one ordinary host-witnessed gap with the existing `out_of_root` reason and the existing no-publication gap. Its stable event key uses the existing event-identity derivation with the session, the domain `write-folder-outside-indexed-project`, and empty producer input. The trail reader checks that specific gap and its retention before returning the outside-folder notice. The row carries no folder path.


## Workbench MCP read witnesses

Decision 78 adds local Workbench MCP read witnesses. An MCP row has the
existing turn and recording identities. Its structured body carries the tool
name, argument and result digests, scope identity, catalog revision, publication
vector and scoped citations.

Format airk.workbench.trail-event/4 adds an explicit completed or refused
outcome. A refused event carries a typed reason and an empty citation list.
For a recognisable JSON call the argument digest commits to the original
argument token bytes, before scope inputs are injected. If the frame cannot be
parsed, the digest instead commits to the original bounded frame in its own
domain. The result digest commits to either the completed native result or the
typed refusal. The same invocation can have an additional revoked outcome if
Stop occurs after native computation but before the host releases the result.
Raw arguments and result bodies stay outside the durable witness.

Activity capture and retention govern all MCP witnesses. Formats 1, 2 and 3
retain their bytes and digest semantics. Both MCP formats are local trail
payloads outside the existing portable transfer format.
