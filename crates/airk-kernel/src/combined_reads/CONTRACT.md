# Combined native body and delivery sizing

Kernel owns composition and inert serializer sizing. Core owns the native
types, stage bindings and their canonical packet extractor. These helpers
grant no source access, model work, retry, allocation or current eligibility.

## Workbench combined agent-code reads

Waiting for a member publication uses the original request deadline. Once the
kernel acquires the selected publication reader, the member's execution cutoff
is the earlier of the parent deadline and readiness time plus its allocated
execution share. [Decision 89](../../../../docs/campaigns/workbench-v2/combined-read-rework.md)

Since T07, `find_code` and `read_document` run only on the service's one
`EvidenceRead` executor. The combined frontend and a worker asked directly
both refuse them with `scoped_read_unavailable`. The combined frontend admits
`related_code`, until T11 replaces it, through its
closed native argument shape and the existing combined selector. A name
or described change can query all selected members. A path or
path-and-line target for `related_code`, including one selected from a
previous read, requires a single qualified origin whenever more than one
selected member or root can own it. The source owner checks current
authority, revision and containment before use. Physical folder admission
chooses the deepest eligible containing root on a separator boundary.
Equally specific distinct owners require explicit selection.

Kernel composes real member replies with the source projections from
their exact published revisions. The agent lookup preserves the indexed
range before confirming or relocating a location. A top-level native
`revision` string is checked against the authenticated member
`RevisionEnvelope` and that member's root map. The compositor refuses
stale, inconsistent or unauthorized origin data. It cannot synthesize a
publication from a path, revision spelling or another member's status.
File aliases resolve through the published root map. Qualified evidence is
read-only and supplies no write or retry authority.

The frontend starts one parent deadline at admission. It partitions count,
bytes, time and source-check limits in canonical index-ID order using the
existing combined allocations. The default total location limit is 10. For a
combined call the total
`limit`, `limit_per_index` and `max_bytes` use the existing combined
controls. The normalized budget, per-index allocation, native profile
ceiling and remaining parent deadline all bound member work. The default
parent ceiling is 15 s. An explicit Related
deadline may extend its parent ceiling to 30 s within the caller's
remaining time. Source checking uses the member's admitted source, byte
and time shares as well as the existing per-file bound. The parent uses
the native verification defaults of eight sources, 16 MiB and 2,000 ms.
A member with no runnable allocation stays visible as unqueried.

The private parity fixture can freeze the agent-code budget clock for its
isolated service. The frontend still computes the operation and member
allowances, and the worker uses the narrowed allowance in the existing member
request on the same frozen clock. The caller's wall-clock deadline still
bounds transport and native admission. A Windows debug foreground service
with `test-i4-fixture` and `test-support` can activate the clock only after
the full I4 fixture admission succeeds and the launch opts in. Admission
publishes the process-local clock for both the frontend and kernel. Other
processes keep the wall clock even if they inherit the opt-in. The wire
shape is unchanged.

Primary evidence consumes the location count. Supporting references,
complete canonical member bodies and their typed origin projection consume
the encoded byte allocation. Measure the complete combined body, including
its provenance and delivery metadata, under the existing reply frame.
Strip secret and out-of-scope details from native errors before sizing.
This redaction preserves the error and its typed disposition. A verified
native cutoff may yield partial evidence. If the retained
native bodies and required metadata cannot fit, return the typed
`combined_reply_budget` refusal. Never satisfy a budget by omitting an
admitted member, suppressing a native error or discarding an already
confirmed origin. A truncated or incomplete read reports its continuation
disposition and offers no cursor.

The Rust case emitter fixes the expected field values before dispatch or
composition code is added. The implementation and generated consumers must
consume the same expectations. The runtime acceptance probes exercise
indexed roots and complete native member bodies. These checks supplement
real I2, I3 and MCP comparisons.
[Core contract](../../../airk-core/src/combined_reads/CONTRACT.md#workbench-agent-code-evidence) ·
[Semantic cases](../../../../fixtures/wire/workbench_scope_evidence_cases.json)

Check the retained cases with
`cargo nextest run --profile ci -p airk-kernel --no-default-features --test workbench_scope_evidence_cases --locked --timings -E 'test(emit_workbench_scope_evidence_semantic_cases)'`.
Set `AIRK_WRITE_WORKBENCH_SCOPE_EVIDENCE_CASES=1` for an intentional
regeneration.

## Context and Focus sizing

Baseline Context admission retains its existing one-Context-slot sentinel per
selected member. Default Context omits its stage field, preserving the old
sizing bytes. Separate conservative two-stage sizing reserves both Context and
Focus for every member, including the maximum 64 binding roster. Neither
sentinel is an observed scope or executable grant.

Optional Focus must not reduce a fitting disabled-stage body by unconditionally
charging that maximum roster. Once the actual child observes eligible Focus,
its original allocation must fit the complete source/receipt plus the exact
Focus binding row and a conservative comma. Kernel checks that cost before NN
and reserves it again in final combined-child packing. If it cannot fit, Focus
is not dispatched; actual charged receipts cannot be dropped to obtain a fit.
Standalone packets have no combined roster charge.

The frontend collects both stages through Core's typed packet extractor.
Actual Focus outer metadata remains excluded from the byte pool reclaimed for
another child. Body plus Focus metadata beyond the original allocation is a
nonreplayable delivery failure, not permission to enlarge native Resources or
reinterpret NN work. Existing Work and Resources byte meanings are unchanged.
Unknown Focus work holds the partition like unknown Context work.

Cheap checks: `combined_reads::tests::context::`,
`arbiter::joint::focus_pack_tests::`, frontend
`combined_frontend::answer::tests::`. These include exact byte boundaries,
disabled-stage preservation, worst-stage roster sizing and retained unknown
custody; they do not establish live transport or model qualification.

## Combined source verification

The 10 December 2026 owner decision sets no performance requirement for
combined reads. Each eligible member verifies its own evidence under the
original request deadline. A member beginning later uses the time remaining
on that same deadline. There is no separate verification clock or division
of that time between members. The existing source, byte and receipt shares
still bound verification work. The member allocation states the original
operation ceiling, and the member receipt reports actual remaining time.

A canonical hard error ends the read in member order. Scope, exact
publication and stale-revision checks still fence verification and
delivery. When the deadline has expired before submission, an eligible
projection reports the typed `verification_deadline_exhausted` observation.
Report retains unverified evidence and its reason. Require reports failure
when the evidence does not satisfy verification. Each member's source
outcomes and reasons remain literal across transports.

## Decision 89 · Member publications

An admitted combined member pins its selected service incarnation. Its first indexed read attaches the source policy and installed scope to one `CurrentRead`. Evidence lookup, rendering and source projection share that transaction. A later publication can commit while the member finishes. Each use checks reader liveness, including the source policy and scope revocation fences. A refused acquisition retains no transaction. The last accepted handler releases the request reader and the service object when it settles.

Find and Related apply this rule to their origin check, evidence and source projection. Read Document follows it too: it answers from the publication that the member holds, and verifies the saved file again before delivery. A resumed combined cursor checks the publications of exhausted members as well as the members it will query. Each member's token identifies its own publication.
