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
without recording admission reports unavailable recording. The admitted
1C turn continues to follow its own Send and result rules.

Apply the existing 1C lease and W4 scope lifetimes. Serialize admission,
revocation, and final append admission for the binding. Validate the same
owner generation, service instance and selection immediately before an
append. Close the binding on owner loss, turn settlement, scope replacement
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
advertising support. [Phase 0 client observations](../../../../docs/Workbench-v2/phase0/client-matrix.md)
