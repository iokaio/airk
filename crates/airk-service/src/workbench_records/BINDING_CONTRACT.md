# Workbench session and execution admission

The resident Workbench record owner binds live host turns and hook observations
to the existing 1D payloads. Core owns those payloads. The temporary Workbench
host owns admission of Send, vendor transport and process containment. The
service uses an authenticated binding to admit writes and to resolve a live
session for trail queries. [Core record formats](../../../airk-core/src/workbench_records/CONTRACT.md) · [Host lifecycle](../../../airkctl/src/workbench/CONTRACT.md#identity-and-send)

## Turn and session authority

The service owns a bounded live binding for each verified native turn
admitted to recording. Publish that binding at the 1C admission boundary
before releasing vendor input. The scope-owning native issuer supplies the
consumed claim and current selection proof through the authenticated owner
handoff. The service binds the registration to that issuer's live owner
generation, the matched installation and service instance, and the exact
native scope grant. The registration carries the admitted index, root set
and selection identity, and the canonical admitted working folder. The
recording index is one selected index within that grant. An ambiguous
originating index leaves recording unavailable until one is admitted.
[Private claim and scope handoff](../../../airkctl/src/workbench/CONTRACT.md#native-admission-handoff)

| Identity | Binding |
| --- | --- |
| Conversation | The stable AIRK conversation ID in the verified 1C receipt. |
| Click and turn | One human-authorized Send is keyed by the receipt's conversation and click. The confirmed click supplies the Core 1D turn ID. The framing request ID is separate. |
| Process owner | The receipt's fresh process_owner_id and the host's observed native containment for that turn. The host retains the process handle and containment and verifies membership. A PID alone is insufficient. |
| Workbench session | A fresh nonzero Core Workbench ID per admitted 1C process-owner generation. An explicit vendor resume can continue the AIRK conversation while creating a fresh recording session. A matching retried click refers to the original binding and session. |
| Vendor session and turn | Bounded opaque IDs attributed to the parent or identified child by its verified adapter or client transport. They become bound on positive evidence from that transport. A resumed route also confirms the approved vendor session from the receipt. |
| Child | A verified live child of that parent click and process owner, with its own adapter, actual process domain and vendor correlation if provided. It stays under the parent's admitted index and roots. |

A repeated registration with identical authority and frozen input observes
its existing binding. A conflicting click, process owner, scope or vendor
identity refuses before any record append. The service accepts updates only
through the verified host/issuer binding. A hook event cannot allocate
a session, attach a vendor ID, authorize a resume, or replace a turn. A host
without the authenticated recording binding refuses agent launch because it
cannot establish the per-turn AIRK tools connection. When Linux cannot attest
the recorder connection, the refusal is `recording_peer_proof_unavailable`.
Durable activity retention follows its own recording settings.

Apply the existing 1C lease and W4 scope lifetimes. Serialize admission,
revocation, and final append admission for the binding. Validate the same
owner generation, service instance and selection immediately before an
append. The registry takes the original catalog selection permit before opening
the store write and holds it through SQLite commit. This applies to every
observation, including rows without locators. When revocation wins, the store
allocates no sequence and saves no row. Locator checks inside the transaction
use the membership pinned by that permit. Close the binding on owner loss, turn settlement, scope replacement
or service restart. A late delivery cannot select a replacement turn. Allow
final observations only while the original binding and authority remain
live, including the host's verified draining phase. A lost binding leaves
an unknown outcome where the evidence is incomplete. The service retains
no live binding after restart. Existing rows remain readable by exact
session through normal current scope and retention checks. The live
binding supplies current-session and client-coverage status even for an
admitted session with no rows. This registry is transient and writes no
new session-roster or lifecycle payload.

## Observation admission and execution correlation

Host observations enter through the existing verified Workbench owner
handoff for the exact registered turn. A hook enters through the
owner-authenticated native control listener. Service dispatch matches the
hook's adapter family, opaque vendor session and optional reported child to
a live binding and requires positive origin proof. Obtain the caller
process identity from the operating system at connection admission,
including identity across PID reuse. The retained Workbench owner checks it
against the exact authorized process domain for the matching parent or
child. Validate that proof against the same owner generation and receipt.
If a platform, client or legacy pairing cannot supply the proof, leave
that hook unbound. Same-user identity, a claimed PID, a working directory,
a vendor ID or a combination of these is insufficient. Tokenless MCP,
generic session relays and Admin have no ingress for these bindings or
admitted observations. [Native endpoint and hook receipt admission](../../../airk-ipc/CONTRACT.md#agent-hook-capabilities)

Use the admitted working-folder identity and native root scope for
locator admission. Verify each locator's qualified index, root and pinned
publication independently of cwd. Check recording and silenced-folder
policy before capturing or creating trail rows. Disabled or silenced
recording accepts zero rows, including gaps. Unbound or ambiguous
callbacks stay silent and cannot append into another session. A known
gap under a verified live recording binding may be projected with the
existing typed gap. Exclude out-of-root text under both capture levels.
Session start, child start, prompt markers, compaction and session end
update live correlation when positively attributed. Existing 1D variants
record actions, results and gaps. Lifecycle notifications have no durable
payload of their own in 1D.

Within that session and turn, allocate a stable Core execution ID from
the positively identified operation on first accepted evidence. Keep the
correlation key scoped to the parent or exact child, the qualified
producer namespace and the producer's exact tool invocation ID. An
adapter may explicitly link two producers that witnessed the same
invocation. Require independent evidence of that linkage. Vendor IDs
from different adapters, path, command text, time proximity and a raw
process ID do not establish correlation. Distinguish the host starting the
vendor CLI from a tool the vendor later runs. A pre-tool callback on its
own supplies an attempt, with no launch witness.

Join launch, exit, typed command receipt and output assertion only when
they bind to the same execution. An individually attributable exit or
receipt can start a correlation entry without a launch. Unpaired launch
leaves completion unknown. An exit code, including zero, witnesses
termination. An output assertion requires the identified check and
verified saved-byte locator under the Core rules. A vendor statement
remains asserted even when captured on a verified stream. If an
observation cannot be assigned to an execution reliably, expose a
qualified gap where possible.

Use one native event ID for one identified observation through retries.
Pin it in the originating producer or the service's admitted deduplication
entry, including the distinct event kind. A matching retry goes through
the existing Store rules. Conflicting evidence for the same observation
ID refuses. An observation without a stable producer identity cannot
claim to be a retry or be joined by content similarity. Keep the
correlation and retry state bounded by the live turn and existing
receipt limits. Where capacity is exhausted, refuse further correlation
and expose the coverage gap instead of admitting an evicted identity as
new. Store owns durable sequence, saved time, capture, retention and the
framed payload digest. [Store retry and durability](../../../airk-store/src/service/workbench_records/CONTRACT.md#writes-retry-and-recovery)

## Foreground case witness (decisions 59 and 60)

The installed foreground case runner opens the private recording endpoint
with the dedicated case-witness role. It proves the installed image and
live native owner in the same service instance. The role accepts only
begin, finish and cancel for a case run. It has no generic HostObservation,
hook, record or shell ingress. The service freezes the admitted declaration,
the current W4 grant and the exact producer connection on begin, and returns
a one-use run ID and separate isolated session ID. Each command observes the
original deadline. Cancellation and owner or scope loss retire the run.
An accepted identical finish retry returns its original event and retention;
different input refuses. A reconnect never claims an unfinished run.
The same live recording selection guard used for turn activity takes the
catalog permit before SQLite and holds it through every case append and
commit, including finish retries.

The case role uses three requests on its own connection.

| Request | Fields | Accepted reply |
| --- | --- | --- |
| `begin_case_witness` | Expected instance, owner generation, live window ID and lease, and declaration with selection, owning index, build, whole-fixture locator, target format and ordered literal checks. | `case_witness_reserved` with run ID, session ID and the admitted build and fixture paths. |
| `finish_case_witness` | Exact run ID and the observed build, fixture and output SHA-256 values. | `case_witness_recorded` with the run ID, saved time and retention. |
| `cancel_case_witness` | Exact, uncompleted run ID. | `case_witness_cancelled`. |

A typed `case_witness_refused` carries the reason.
Only the native runner issues finish after verifying the executable image,
input, complete output, exit and containment. The owner derives the output
path, checks both admitted source identities again and directly computes the
output hash and assertion outcomes. Its private append is the only writer of
the new event version. All control frames use the existing closed, bounded
recording framing and require direction and ID correlation. The supported
platform must positively prove image and file identity across open, launch
and finish. [Case witness contract](../../../airk-core/src/workbench_records/CASE_WITNESS_CONTRACT.md)

## Mixed hook and service versions

Keep the existing hook command entry points and I1 hook request and
reply shapes for mixed pairs. A recording adapter always exits zero with
empty stdout and stderr after it starts. A recording service returns an
empty addition and supplies no legacy prompt detectors. Old hook input
may carry clues and additions-related metadata. Project only the
admitted structural facts and typed results in this contract. Prompt
and console streams, permission replies and vendor transcript bytes
stay outside the hook-to-trail projector.

| Hook and service | Receipt admission and outcome |
| --- | --- |
| Older capability-probing adapter to recording service | Keep the owner-checked probe and existing instance fence. Extend an ordinary event with typed receipt evidence only on the fenced route with supported receipt capability. A missing fence admits only the ordinary event. All durable projections require the same verified session, scope and exact origin proof. |
| Installed image-fenced adapter to recording service | Keep I4 installed-pair verification at the adapter and the `agent_hook_receipt` service image and instance checks at the direct I1 listener. For the existing verified Windows Claude Code receipt route, apply the existing runner, capability, budget and receipt-switch rules. A receipt-disabled valid request can contribute the ordinary event. A changed image or instance is refused. |
| Recording adapter to older, incompatible or unavailable service | Use the locally supported legacy request shape at most once. With no proven receipt capability, send an ordinary event without the receipt extension. Ignore any `add` returned by the old service. That service supplies no admitted Workbench recording. |
| Legacy renderer to legacy injecting service | Treat this as a legacy pair outside recording-only compatibility. Verify both binaries as well as the installed registration before advertising quiet recording. |

Unknown extension versions, unsupported result shapes and invalid
correlation cannot become a typed receipt. Use a bounded structural
projection only where the ordinary event itself passes admission.
A failed extended exchange never authorizes a fallback send. A legacy
receipt already qualified at I1 still needs independent proof of a
Workbench binding. A fully matching, positively bound legacy hook can
supply a 1D observation. An unqualified client or platform reports
partial or unavailable coverage through the verified host and may
supply host or stream observations within their own evidence limits.
[Legacy Core hook and receipt shapes](../../../airk-core/src/agent_assist/CONTRACT.md#decision-a4-the-neutral-hook-event-and-reply-airkagenthook1) · [Installed image fence](../../../airk-ipc/CONTRACT.md#installed-receipt-admission-1-december-2026)

## Private host-to-service handoff

This contract adds a private I1 endpoint for the
native Workbench host, W4 issuer and registered browser helper.
It leaves 1C Send and the existing hook methods under their current
contracts.

### Endpoint and frame format

Use the role `workbench-recording` under the authenticated installation's
native control root. Use the I1 length-prefixed JSON codec and a 64 KiB
payload limit per frame. Authenticate the pipe peer before reading its
first frame. The native clients verify the installed service instance and
its pipe peer. The service retains OS process handles for the host and
issuer under the existing same-user SID check. Qualify their running
installation images before admitting either role. A peer or platform that
cannot supply these proofs gets no recording connection. Generic
`ControlMethod`, metadata and session relays, Admin, MCP, and renderer
channels have no entry to the endpoint.

Every frame has exactly `schema`, `id`, and one of `request` or `reply`.
`schema` is the literal `airk.workbench.recording/1`. `id` is a fresh,
nonzero Incarnation for each request on its connection. A reply echoes
that ID. The request and reply fields each hold one named object as shown
below. Empty bodies are `{}`. Require every listed field, including fields
marked nullable. Reject unknown fields, duplicate keys and unsupported
versions. Either peer may initiate a request on the open host connection.
Match each reply to the outstanding ID and direction. A reply can satisfy
only one request. A wrong-direction, duplicate or unmatched reply cannot
advance any operation.

Unless stated otherwise, fields ending in `_id` and `owner_generation` are
nonzero Incarnations. Workbench conversation, click and session IDs also
use the existing Core `WorkbenchId` check. SHA-256 values are lowercase
64-hex strings. Windows PIDs are nonzero u32 values. Windows FILETIME
fields are unsigned 64-bit values expressed as decimal strings. These
values describe a retained process and confer no authority on their own.
`lease` uses the existing Core `WindowLease` type.

### Frames and sequence

| Direction | Request | Success reply |
| --- | --- | --- |
| Host → service, first frame for the host | `open{expected_instance,owner_generation,launcher_pid,launcher_creation_filetime}` | `opened{}` |
| Browser helper → service, first frame for the helper | `open_browser_helper{expected_instance,owner_generation}` | `opened{}` |
| Host or browser helper → service | `stage_prepared{claim}` | `prepared_staged{}` |
| W4 issuer → service, one request then close | `workbench_recording_authorize{expected_instance,window_id,lease,owner_generation,authorization}` | `authorized{}` |
| Service → open host | `turn_challenge{challenge_id,claim_id,conversation_id,click_id}` | `challenge_received{}` |
| Host → service | `register_turn{challenge_id,process_owner_id,claim,admitted}` | `turn_registered{session_id}` |
| Host → service | `read_turn{conversation_id,click_id,process_owner_id}` | `turn_registered{session_id}` |
| Host → service | `bind_participant{session_id,child_id,client,vendor_session_id,vendor_turn_id,vendor_child_id}` | `participant_bound{}` |
| Host → service | `close_turn{session_id}` | `turn_closed{}` |
| Service → open host | `check_hook_membership{membership_id,session_id,process_owner_id,child_id,hook_pid,hook_creation_filetime}` | `hook_membership{member}` |

`expected_instance` is the observed service instance Incarnation.
The exact `claim` object is
`{claim_id,conversation_id,click_id,packet_id,packet_sha256,read_scope_id,commitment}`.
`packet_sha256` remains the attachment digest from 1B.
For Transfer, `commitment` is `{transfer:{claim_transfer_sha256}}`.
`claim_transfer_sha256` is SHA-256 of the original UTF-8
`airk.workbench.admission-claim/1` JSON value from its opening `{` through
its matching `}`, inclusive. The issuer hashes the exact value it sends
over the authenticated native owner channel. The host hashes the original
value it received and retains that hash alongside the parsed claim.
Whitespace inside the value is covered. No parse-and-reserialize step
affects the digest. Carry the commitment on I1 without delivering the
frozen prompt or packet bytes on I1.

For Prepared, `commitment` is `{prepared:{prepared_sha256}}`. Compute
the Core `framed_digest` under domain `airk.workbench.recording-prepared/1`.
Use four binary fields in order: owner generation (16 bytes), host-minted
claim ID (16 bytes), packet ID (16 bytes) and packet SHA-256 (32 bytes).
The verified host stages its held claim's commitment before returning
`workbench_admission_held`. The native issuer independently confirms and
authorizes `{prepared:{conversation_id,click_id,packet_id,packet_sha256,read_scope_id}}`.
The service matches that tuple to the staged claim on the exact owner
channel. The issuer does not need the host-minted claim ID. The Transfer
authorization uses `{transfer:{claim}}` and requires a Transfer commitment.
These commitments are private to the native handoff.

`child_id` is nullable, with null selecting the parent. `client` is the
Core 1D `Client` value. Vendor session, turn and child IDs use the existing
1C vendor ID bounds. The last two are nullable, and a parent always uses
null for `vendor_child_id`. Require positive evidence from the verified
parent or child adapter, and confirm the approved vendor session on a
resume. `member` is Boolean.

1. The host sends `open` after `hello` on the verified owner channel.
   Use the existing retained launcher proof from that channel. The service admits one live connection per owner generation
   from the qualified host process. An I1 disconnect ends that connection's
   recording authority. Reconnection cannot take over its challenges or
   live turns.

2. The native scope owner sends `workbench_recording_authorize` after human
   confirmation. Transfer authorization precedes the native transfer.
   Prepared authorization follows staging and precedes Send. Verify the same live
   launcher object the host verified. The service matches the attested
   issuer to the retained launcher witness and verifies that the issuer owns
   the window and grant used
   for authorization. Add a native peer pin when the qualified launcher
   opens W1, and require the same pin for W4 changes used by this path.
   The current W1 `owner_pid` field is advisory. An unpinned W1/W4
   session remains valid for its existing reads and cannot authorize
   recording. If a frontend currently launches the host and holds W4 in
   different processes, its installed native broker must own both
   before enabling this path. The VS Code and terminal routes use that
   native broker.

   Decision 26 uses a separate private BrowserHelper role. The native
   control registration retains the same-user OS process handle, PID,
   creation FILETIME and qualified installed image for the exact project
   and helper generation. The first `open_browser_helper` frame on the
   recording pipe must name the current service instance and that
   generation, and its independently attested peer must match the retained
   live process. A lost control registration revokes the proof and closes
   the private recording connection. An absent or wrong peer receives
   `recording_peer_unverified`. The helper never acquires a W4 lease.

   After a browser Confirm rechecks and holds the exact Prepared claim,
   the service internally authorizes the original conversation, click,
   packet and read-scope digest. Resolve the retained Admin selection
   under the original catalog revision and live nonce. It must name the
   registered helper's single project and exactly one recording index with
   enabled whole-root memberships. Keep that selection alive through the
   challenge and the recorded turn. A changed selection, instance,
   catalog or helper ends its authority. Browser recording uses the
   existing five-second challenge, one-use RegisterTurn and native Job
   membership path. Browser helper registrations refuse child-policy
   capture. Private authorizations, grants and challenges stay off HTTP.
   The service gives the optional browser recording attempt two seconds
   after the hold and settles a late challenge delivery as refused.
   Recording refusal leaves otherwise valid browser Send available.

3. Resolve `window_id` and `lease` in the live Window plane. Match the exact
   grant generation and `read_scope_id`. Select the single unambiguous
   recording index and resolve its enabled source roots at the grant revision.
   Require a granted project with an empty-path subtree membership atom for
   each admitted root. Return the scope-stale refusal for a grant without
   projects or without a qualifying root. Prefix and file memberships confer
   no whole-root recording authority. The issuer reserves the
   confirmed claim ID and conversation/click pair under the same
   selection fence as 1C. The service creates one challenge and pushes
   it to the selected host connection. The issuer receives `authorized`
   only after `challenge_received`. The host services I1 independently of
   the issuer's owner-channel call. The issuer may then transfer the
   identical Transfer claim on the owner channel or send the held Prepared
   claim. A recording refusal or timeout leaves otherwise valid 1C
   admission available. The challenge is an independently generated
   random Incarnation kept on the service and host connection.
   Its deadline is the earliest of five seconds from creation, grant
   loss, owner loss, host-channel loss, or service replacement. Neither
   renewal nor replay moves the five-second deadline.

4. During Send, the host checks and consumes that exact 1C claim. After
   fixing the receipt and native process owner, and before releasing the
   first vendor input, it sends `register_turn` with the original
   commitment. The service verifies the exact attested connection,
   generation, grant, commitment and fresh process-owner ID. It takes the
   canonical route, history and cwd from the trusted native admission.
   In version 1 the verified host connection supplies those values using
   the required `admitted` object described below. The service then
   atomically spends the challenge and constructs the native
   `TurnBinding`. An authenticated register attempt by the bound host
   spends its challenge even if its payload differs or registration
   fails. A foreign connection cannot spend it. Keep spent, expired and
   revoked claim and conversation/click identities fenced for that
   service instance across owner replacement. Reject a repeated issuer
   authorization before creating a challenge. Under capacity pressure
   refuse new authorizations instead of evicting those fences into fresh
   authority. An exact `read_turn` on the
   original connection can observe the existing registration after a
   lost reply. It never creates one. After host or issuer loss a new
   host needs a new confirmed click.

5. Accept participant updates only on that connection for the exact
   live session and process owner. Child updates require an authorized
   existing child process domain under the 1C coordinator rules.
   `close_turn`, host or launcher loss, grant revocation and service
   restart retire the live binding. Enforce this liveness again
   immediately before each append. The registry liveness callback
   uses retained native state without IPC under its lock. A failed
   recording operation leaves the existing 1C turn outcome independent.
   The host reports recording unavailable after a bounded refusal or timeout.

The exact `register_turn` body also requires
`admitted:{client,working_directory,expected_vendor_session_id}`.
`client` uses Core 1D `Client`. `working_directory` is the canonical
absolute path from the receipt's validated claim binding. The expected
vendor session is null for fresh history and the exact approved vendor ID
for Resume. The trusted host supplies this projection of the claim it
consumed. Issuer confirmation and the wire commitment bind it without
retaining the claim body on I1.

### Hook membership

The hook still sends the existing I1 hook request to the ordinary control
listener. Retain the OS-attested peer before decoding it, qualify the
hook image and receipt version using the installed-pair rule, and choose
the exact live session and parent or child from positive vendor
correlation. Match both participants' live authority before issuing
`check_hook_membership`. The service generates a fresh `membership_id`
and pins it to the retained process object, original hook operation and
request bytes, session, process owner, participant and original host
connection. Allow one outstanding membership check per host. The check
expires with the original hook deadline or one second after issuance,
whichever comes first.

The service retains the hook's `WindowsPipePeer` and its owned handle until
the reply or deadline. The host opens `hook_pid` with
`PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE`. Verify `GetProcessId`,
the exact `hook_creation_filetime`, current-user SID and running state on
that handle. Check `IsProcessInJob` against the exact parent or child Job,
then close the handle. Return `member: false` on any failure. The host never
opens the service with `PROCESS_DUP_HANDLE`. The service holds no Job handle.
Membership in the shared turn tree cannot stand in for the requested Job.

Accept only the first timely reply on the bound connection for that
request. Recheck hook process and turn liveness and the same grant under
the original append admission. Append only on a positive membership
result. A late or repeated reply cannot authorize another append. A
foreign Job member or unqualified old image leaves the hook unbound and
uses the existing ordinary hook response for its route.

### Refusals and mixed versions

The private refusal reply body is `refused{code,retryable}`. In version 1,
`retryable` is always false for the same request. Close unauthenticated
pipes before decoding. A malformed authenticated frame closes the
connection. On its first authenticated frame an unsupported schema may
be refused by a version 1 peer using `recording_protocol_unsupported`
when a canonical request ID can be recovered. A missing endpoint or reply
also leaves recording unavailable. Never retry via a public or older route.
Check the requesting peer and connection before looking up the original
deadline. For the bound host a spent or unknown challenge is stale, a
challenge revoked by a changed grant returns scope stale, and an unused
challenge past its deadline is expired.

| Code | Admission condition |
| --- | --- |
| `recording_protocol_unsupported` | Unsupported version or missing private protocol. |
| `recording_peer_unverified` | Wrong native host, launcher, issuer, connection or service instance. Return this before disclosing challenge state. |
| `recording_peer_proof_unavailable` | No socket-bound or approved independently retained Linux pidfd for the required process. Refuse Workbench agent launch when the recorder cannot establish the required evidence connection. |
| `recording_scope_stale` | No live peer-pinned Window grant, changed generation or scope digest, or no unambiguous admitted index. |
| `recording_binding_mismatch` | Changed commitment, click, process owner, participant or resume identity, or an invalid native registration. |
| `recording_challenge_expired` | A deadline elapsed for the original peer and challenge. |
| `recording_challenge_stale` | Missing, spent or revoked challenge. |
| `recording_image_unsupported` | Image provenance or supported version proof is absent. |
| `recording_process_outside_job` | No positive proof for the exact requested Job. |
| `recording_capacity` | The live reservation, challenge, membership or fenced identity capacity is exhausted. |

Use these codes internally for unbound hooks. The ordinary hook reply keeps
its existing shape and remains silent under the recording adapter contract.
An older compatible hook may still contribute an ordinary observation
when the exact image, original request, live binding and Job are proven.
A legacy receipt alone grants no Workbench binding. Fenced receipt version
mismatch admits only the existing ordinary behavior where permitted.
Keep private challenges, commitments, grant proofs and process handles
out of renderer, hook, Admin and MCP frames, stdout, public trail and
logs.

Qualify mixed pairs by their installed image and
actual wire behavior before adding them to a supported route. The
[Rust-emitted proposal vectors](../../../../fixtures/split/i1/workbench_recording_proposal.json)
cover the frame shapes and expected security outcomes.

## Acceptance evidence

Exercise an isolated component installation with two concurrent owners and
a resumed vendor conversation. Check matched and mismatched vendor IDs,
wrong child, PID reuse, out-of-root paths, owner loss, scope replacement,
restart and an old service instance. Verify which event IDs and execution
IDs survive a retry, which distinct observations remain independent and
which receipts produce no rows. Reopen the 1D results through native
trail reads. Confirm absence of private bodies at default capture.

Capture stdout and stderr from the real old and new hook executables
against each available mixed service route. Include a legacy addition,
both legacy receipt admission paths, unsupported or missing capability,
image/version mismatch and a bound receipt with unsupported result.
Verify old/new pairs independently. Report unavailable pairings and
platform proof separately, using actual wire and runtime evidence before
advertising support. [Phase 0 client observations](../../../../docs/campaigns/workbench-v2/phase0/client-matrix.md)

### POSIX process witnesses

Installed-pair checks apply to Linux and macOS. The attested Window issuer
must be the live direct parent of its recording host. A Browser recording
connection must match the process and generation of its registered helper.
For hook admission, the host proves group membership for the exact live
turn or child. Stale or unverifiable observations refuse the challenge.

Linux pins the socket-bound pidfd for each Window or Browser issuer.
Subsequent requests must match the same live process. The Window host
relays the launcher pidfd it obtained through the inherited owner channel
and the service checks that it still names the host's direct parent. For
hooks, the service relays the pidfd it obtained from the installed hook's
connection. The host checks that witness against the exact retained turn
or child group. Linux uses `"1"` in the existing wire creation fields.
Windows FILETIME and macOS process start microseconds remain opaque within
the same-host connection.

Decision 62 allows the authenticated host to ask its original recording connection for the index and session of a registered click through ReadTurn. The lookup binds the connection, conversation, click and process owner. The registry retains its original live grant and the admission-time recording state, and checks the current activity policy again. A completed click is inspectable only while the original owner and grant remain live. Trail access still requires its own admitted index, project scope and disclosure. A session ID grants no access.

### Decision 63. Multi-index recording

The native window owner and the private browser helper admit the exact selected indexes and their whole enabled roots at the reviewed catalog revision. The service computes the recording owner from the registered process’s canonical working directory and the read-only state of the held turn. It resolves the admitted root identities before checking the working directory’s ancestors, nearest first. An unreadable root refuses registration because the service cannot establish ownership. Project defaults set the order of matching members, followed by the remaining selected indexes in index-ID order. The first member owns a read-only turn and a writable turn outside all indexed roots. The latter records the factual admission gap “Write folder is outside the indexed project”. The turn reader publishes this condition alongside the eligible recording address.

Each located row keeps its evidence index. Registration, write scope, activity policy, retention and the final read grant are checked independently. Native writers use the project append path only with admitted index/root pairs. A user disabling activity recording prevents new rows. CLI/console, editor and browser use this same private recorder.

### Host-observed turn activity (decision 65)

The authenticated parent host can submit a `report_host_activity` on the recording connection that registered a click. The service matches the connection and the registered conversation, click, process owner and session before converting the report to a native observation. Closing or losing the binding prevents further writes. The tool, hook, renderer and generic control transports have no such operation.

An observed process launch and its settlement share one execution identity and carry the Workbench host witness. These facts use the verified startup publication for the recording index when the registration has one. Permission prompts and resolutions use the revision-unavailable gap because they observe the live permission exchange independently of the index publication. An unpublished or unobserved recording index keeps the existing revision gap. The client stream can contribute one asserted statement for the parsed assistant output of that process. Host-generated status text, prompts, permission answers and input echoes contribute no statement. The service derives stable event identities per recording session, so an identical retry reads the original receipt. Each write rechecks recording and capture. A turn admitted with recording off produces zero rows. A change to outline before a write discards statement text inside the storage transaction.

Full-text capture can retain a bounded statement after native secret checks. The collector omits text when its capture permission has not arrived, the complete statement exceeds 8 KiB, or the service cannot establish path or secret safety. An outside-folder turn omits the text and records the existing outside-root gap. Outline always retains the observation with a null statement. Trail reads continue to apply their own live grant, capture and disclosure checks.

Decision 81 adds a distinct observed decision row for the request and for
the relay outcome. A reported failure that needs action in the vendor CLI
also contributes a decision row. The host sends each stage using the same
attested parent connection. The service correlates request and outcome
using the decision ID and derives one event identity per stage. Outline
keeps typed choices, answers and outcomes. The service withholds text
under outline. Full capture masks credentials in prompt text, labels and diagnostics, then checks for local paths. HTTP and HTTPS links can be reopened with their surrounding guidance in the saved trail.

### Turn-scoped MCP witnesses (decision 78)

The same native registration retains the window or project selection and a
startup publication vector for the private turn MCP route. The service checks
the connection and complete turn binding. It never re-resolves an open scope.
Evidence results return only after the format-4 Activity witness commits under
the retained registration and recording policy. A staged call exposes no result.
The host submits a release decision after evaluation and records a revoked
refusal if revocation crosses the delivery fence. During process drain, the
original authenticated connection can record audit-only refusals that have no
citations. A closed endpoint or service generation has no recipient for a call
and therefore produces no witness.
The retained trail uses the existing exact-session read and source disclosure.
A file- or subtree-scoped selection admits located MCP citations by membership
atom. Before an exact-session read exposes a partial index's trail metadata,
the read owner verifies a retained MCP witness with the current scope identity.
That page includes MCP witnesses for the exact scope. Ordinary execution and
client observations still require whole-index trail authority.

### Write-folder change witness (decision 88)

For a registered edit turn, the host sends `WorkspaceBaseline` with the
activity binding after `TurnRegistered` and before releasing vendor input,
and waits at most 3.5 s. The service checks the binding, then takes the
baseline on a blocking thread through the ingest owner
(`airk_kernel::change_witness`, re-exported from `airk-ingest`): a
stat-only walk of the write folder with the indexer's ignore rules,
credential and sensitive-name exclusions, hard build exclusions, the
recording index's permanent source policy (read from the catalog; an
unreadable policy means no baseline) and the service control root
excluded. Hot files, modified within 2 s of the baseline start or later,
are hashed before the reply. The reply is `WorkspaceBaselineTaken { observed }`.
A missing reply never blocks the turn.

The turn's witness slot is reserved as `Baselining` before the walk. If the
registration closes during the walk, the coverage row records
`settlement_missing`, and the finished walk installs nothing: no baseline
and no hasher. The walk's result is installed only while the slot is still
`Baselining`.

A background thread then hashes the remaining baseline files at low OS
priority, holding a 48 MiB optional-compute reservation from the service
resource owner, the same admission native scoring uses. Without the
reservation it does not run. Before each file it asks the supervisor's
`background_admission`, which reads the resource owner's current snapshot
under the service preset (`ResourceSnapshot::admits_background_work`): it
yields to memory pressure, an exhausted memory budget, saturated extraction
threads, exhausted background I/O, incomplete telemetry and an observation
older than 5 s. While refused it waits; files it never reached report
`budget`. Privacy-excluded files are never read or hashed, at baseline,
in the background or at settlement. A hash is accepted only while the file keeps
its baseline size and modification time; otherwise the before hash is
withheld as `changed_before_hashed`. Settlement stops the hasher; files it
had not reached report `budget`. The index never supplies a before hash:
it stores no modification time or scan time.

After the outer job, retained leaf and coordinator have drained, the host
queues `HostActivity::TreeDrained { confirmed: true }` after the exit fact,
with a 14 s reply allowance. The service settles: a second walk, hashing of
changed and hot files, the diff and the `/6` rows, appended under the
turn's recording grant with the host witness and no client. Closing the
registration without a settlement records coverage with
`settlement_missing`; a write folder outside the project records only the
`write_folder_outside_project` coverage row. Budgets: 20,000 files per
walk, 3 s baseline, 10 s settlement, 256 MiB hashed for the before state
and 256 MiB at settlement, line counts for UTF-8 files up to 1 MiB within
2,000,000 line hashes and a Myers edit distance of 10,000, and 500 rows.
Every exhausted budget appears in the coverage limits.