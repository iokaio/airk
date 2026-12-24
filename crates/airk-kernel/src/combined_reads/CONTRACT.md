# Combined native body and delivery sizing

Kernel owns composition and inert serializer sizing. Core owns the native
types, stage bindings and their canonical packet extractor. These helpers
grant no source access, model work, retry, allocation or current eligibility.

## Agent code reads

`find_code`, `related_code` and `read_document` run only on the service's one
`EvidenceRead` executor. The combined frontend and a worker asked directly both
refuse them with `scoped_read_unavailable`.
[Executor](../../../airk-service/src/service_runtime/CONTRACT.md) ·
[Map contract](../../../airk-core/src/change_map/CONTRACT.md)

Waiting for a member publication uses the original request deadline. Once the
kernel acquires the selected publication reader, the member's execution cutoff
is the earlier of the parent deadline and readiness time plus its allocated
execution share. [Decision 89](../../../../docs/campaigns/workbench-v2/combined-read-rework.md)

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
