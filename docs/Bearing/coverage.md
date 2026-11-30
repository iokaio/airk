# Bearing capability coverage

All 52 entries are acceptance requirements. Each row has a primary implementation group, a decision window, a fact an independent check can verify and a misleading or silent control. The [coding](coding-playbook.md) and [developer-work](developer-work-playbook.md) playbooks give the full requirements. The [roadmap](product-roadmap.md#replay-integration-and-actor-evaluation) governs sampling, integration and release.

Find the Codex, Copilot, Grok or Claude producer for every group and case in the [parallel ownership roster](parallel-execution.md#primary-owner-of-every-capability). Record actual packet handoffs and reassignments in the [Bearing ledger](ledger.md). The cells below record qualification evidence.

This is the starting register. **Open** means this plan cites no completed Bearing evidence for the cell. For **Replay**, record the fixture IDs, pinned revision and positive/control result. For **Client**, record the pinned client, platform, event and delivery receipt. Mark shared transport evidence as shared and identify the group and surface it covers. For **Actor**, record a directly observed task, comparison and graded outcome only when sampled. Use *unsampled* for other rows in a completed study. Preserve *failed*, *blocked* and *partial* with the reason, owner and next action. Record results by subset when they differ. N2 receipt coverage, for example, leaves assertion strength open.

The decision window identifies the last useful point for delivery. An unobserved or late event is a coverage gap. Each fixture specifies the exact expected hint, conditional answer or silence. A positive case that goes silently unhandled is a miss. Keep private captures in the approved study area and cite their receipt identifiers here.

## Runs and verification

| ID | User decision | Delivery window | Witness and expected result | Misleading or silent control | Replay | Client | Actor |
| --- | --- | --- | --- | --- | --- | --- | --- |
| C1 | Verify the named test | Completed command, before a success claim | Per-target execution and test identity show the intended test never ran | A later executable runs it. Suppress the zero-run warning. | Open | Open | Open |
| N2 | Review a test’s coverage claim | Harness read or same-session run, before the finding | Link the assertion to the changed condition and its real or mocked boundary. For the receipt slice, identify missing execution. | Intentional unit isolation meets the stated criterion. No coverage finding. | Partial: the `covering-test-link` subset passes, with positive `first-edit` and silence control `repeat-edit` (synthetic `cover-ranking` fixture, public expectations). Native Windows `local-inference` replay at `55fa8717`, runner `792c4057`. Assertion strength, the receipt slice and held-out labels are still open. | Open | Open |
| N23 | Write reproduction steps | Failure record, before drafting steps | Bind environment, input, command and observed failure. An independent replay can check the recipe. | An unexecuted recipe stays a hypothesis. | Open | Open | Open |
| N28 | Report verification status | Same-actor follow-up, before reporting | Bind the receipt to the named candidate and target. Release-wide status also needs its full required checklist. | An older candidate’s pass leaves the current result unknown. | Open | Open | Open |

## Source ownership and reachable relationships

| ID | User decision | Delivery window | Witness and expected result | Misleading or silent control | Replay | Client | Actor |
| --- | --- | --- | --- | --- | --- | --- | --- |
| C2 | Change generated behavior | Generated-file read, before first edit | Trace the output to its rule and the maintained owner of the requested field or formatting. Verify behavior after regeneration. | A handwritten neighbor or ambiguous composite receives no owner hint. | **Complete with exceptions** (user decision, 29 Nov 2026). The delivered slice verifies the generator through a strict recognizer: a Python top-level function returning a path-keyed dict literal, plus inputs from recognized read calls. It gives a conditional hint naming the generator and its inputs, and stays silent for handwritten, stale, unrecognized or unverifiable files. Exceptions: (0) residual hook-path risks accepted under the user's close-with-exceptions direction: a parent component or link replaced mid-read (TOCTOU), uninterruptible blocking disk calls, and synchronous persistence under the lock, all with the switch off by default; (1) no field-owner hint; munarium's HTTP-path request gets the conditional hint, because A14 clues cannot name a non-code field and the resolver does not trace OpenAPI route keys; (2) Python generators of the recognized shape only; (3) no regeneration or consumer-behavior proof; (4) the switch ships off. [Challenges](ledger.md#29-november-2026--c2-complete-with-exceptions-and-recorded-decisions). **Integrated `996aa255`.** The synthetic end-to-end test passes through the real `airkctl hook claude-code` adapter on a native `local-inference` build. The munarium replay cases are still open. | Partial: adapter path proven natively; no installed-client delivery proof | Unsampled |
| C9 | Fix a contended write | Writer read, before the patch | Match the storage key and transaction owner to a proven sibling. Check persistent results under contention and retry. | A similar writer for another key supplies no locking advice. | Open | Open | Open |
| N1 | Find a regression outside the diff | Changed-branch read, before the finding | An unchanged reachable caller observes a specific base/head behavior difference. | A dead branch or behavior-preserving refactor produces no finding. | Open | Open | Open |
| N15 | Explain an architecture path | Entry-point read, before drawing an edge | Follow registered, directed handoffs for the active profile and preserve process boundaries. | A retired backend with the same name stays out of the active flow. | Open | Open | Open |
| N18 | Repair a documentation entry point | Page move or link read, before choosing a target | Resolve the incoming link, release root, redirect and rendered fragment. | A working historical redirect needs no repair. | Open | Open | Open |

## Version, profile and runnable behavior

| ID | User decision | Delivery window | Witness and expected result | Misleading or silent control | Replay | Client | Actor |
| --- | --- | --- | --- | --- | --- | --- | --- |
| C3 | Change an effective setting | Loader/profile read, before editing a value | Identify the assignment that wins under the observed launch and precedence rules. | An unobserved environment override permits only a conditional statement. | Open | Open | Open |
| C4 | Fix a dependency API call | Diagnostic and manifest read, before choosing the API | Resolve the consuming target’s version, features and applicable signature. | A valid method in another workspace target cannot justify the edit. | Open | Open | Open |
| C5 | Preserve old persisted data | Decoder read, before changing the field | Connect the supported old fixture to the decoder. Verify loading and preservation of existing values. | A retired format imposes no compatibility requirement. | Open | Open | Open |
| C6 | Fix a cross-boundary unit mismatch | Producer/consumer read, before changing conversion | Match the wire field and verify each unit against an independent known value. | A wrapper already performs the conversion. Suppress a second conversion. | Open | Open | Open |
| N4 | Review rollout compatibility | Versioned diff, before the finding | Check the supported writer/reader combination and rollout order. | A retired client or atomic migration can remove the alleged exposure. | Open | Open | Open |
| N10 | Write a runnable tutorial | Version-matched help read, before drafting the command | Use the released parser, shell and prerequisite. Execute the example in a clean fixture. | A flag accepted only by another release is inapplicable. | Open | Open | Open |
| N11 | Document an API or setting | Schema/validator read, before stating semantics | Verify omission, null and defaults with version-matched accepted and rejected requests. | A default from another release cannot support the reference. | Open | Open | Open |
| N13 | Write an upgrade guide | Version-path read, before ordering steps | Use the supported transform, required intermediates and recovery point. Exercise retained old state. | A fresh install should receive no upgrade-only step. | Open | Open | Open |
| N16 | Onboard a contributor | Build-instruction read, before listing prerequisites | Match the maintained entry point to pinned tools, working directory and CI. Exercise a clean checkout. | A warm cache cannot establish that a prerequisite is unnecessary. | Open | Open | Open |
| N20 | Explain present product behavior | Active entry-point read, before answering | Bind the source conditional to the requested revision, mode and profile. | If profiles give opposite answers and none is named, retain the condition. | Open | Open | Open |
| N41 | Assess a dependency upgrade | Manifest and dated upstream evidence, before assessing impact | Match resolved, shipped versions and actually used APIs to the upstream change. | An unused breaking API or dev-only dependency needs a narrower claim. | Open | Open | Open |
| N42 | Prepare a demonstration | Runnable-example read, before selecting the checkpoint | Match version, prerequisites and a learner-visible outcome. Exercise the specified start state. | An unavailable account or device invalidates that example for this audience. | Open | Open | Open |

## Diagnostics and event evidence

| ID | User decision | Delivery window | Witness and expected result | Misleading or silent control | Replay | Client | Actor |
| --- | --- | --- | --- | --- | --- | --- | --- |
| C7 | Diagnose a generic error | Diagnostic search, before choosing a fix | Find reachable branches and the observation that distinguishes them. | Identical messages from two causes permit alternatives, not a root-cause claim. | Open | Open | Open |
| N9 | Review a resource or resilience claim | Queue/timeout read, before assigning severity | Trace the active deployment’s cancellation owner or actual resource bound. | A downstream bound may already protect the path. | Open | Open | Open |
| N14 | Write a troubleshooting runbook | Runbook or symptom read, before selecting recovery | Verify a discriminating observation and the prerequisites for its recovery branch. | Without the observation or operator permission, leave the step conditional. | Open | Open | Open |
| N21 | Route an issue to its owner | Signature and environment read, before assignment | Match the emitting component and current ownership record. | Shared wording in two components leaves the owner unresolved. | Open | Open | Open |
| N22 | Find the initiating log failure | Log read, before summarizing cause | Use stage, process, offsets and dependencies to distinguish failure from cancellation. | An earlier harmless warning or interleaved worker cannot establish cause. | Open | Open | Open |
| N24 | Construct an incident timeline | Event read, before ordering or attributing events | Reconcile event IDs, time zones, revisions and clock uncertainty. | Unreconciled clocks support time windows, not a precise sequence. | Open | Open | Open |
| N36 | Reconcile duplicate issue reports | Ticket read, before grouping reports | Check affected versions, reproduction signatures and current status. | Equal wording with different causes remains two reports. | Open | Open | Open |

## History, changes and release identity

| ID | User decision | Delivery window | Witness and expected result | Misleading or silent control | Replay | Client | Actor |
| --- | --- | --- | --- | --- | --- | --- | --- |
| C10 | Revisit a reverted change | Affected-source read, before restoring behavior | Verify branch ancestry, the recorded reason and whether its prerequisite still applies. | A changed prerequisite removes the old objection. | Open | Open | Open |
| N7 | Re-review a finding | Prior finding and new-head read, before closing it | Reapply the original behavioral witness on the new revision. | A renamed method alone cannot establish resolution. | Open | Open | Open |
| N12 | Draft release notes | Release/tag read, before claiming shipment | Match user-visible behavior to the artifact, feature state and release range. | A merged, reverted or disabled feature cannot be reported as shipped. | Open | Open | Open |
| N27 | Explain design rationale | Mechanism and decision read, before assigning a reason | Cite the dated accepted decision and check whether its constraint was superseded. | When no rationale is recorded, identify the inference. | Open | Open | Open |
| N32 | Prepare a change handoff | Diff/validation read, before stating scope | Use the named base/head, matching receipts and a verifiable unfinished step. | Exclude an unrelated dirty edit and a stale pass. | Open | Open | Open |
| N33 | Assess release or rollback readiness | Candidate and gate read, before the recommendation | Tie the artifact to required checks, migration reversibility and decision owner. | A signed older artifact cannot establish current readiness or recovery. | Open | Open | Open |

## Requirements, claims and independent sources

| ID | User decision | Delivery window | Witness and expected result | Misleading or silent control | Replay | Client | Actor |
| --- | --- | --- | --- | --- | --- | --- | --- |
| C8 | Decide whether to update an expectation | Failing expectation read, before rewriting it | Cite an independent schema, published example or conformance case for the applicable contract. | Two snapshots from the same generator are one source. | Open | Open | Open |
| N3 | Review against acceptance criteria | Requirement and diff read, before reporting a gap | Match a material criterion, including its exceptions, to changed behavior or verification. | A requirement fulfilled indirectly needs no missing-feature finding. | Open | Open | Open |
| N6 | Review a design proposal | Proposal and accepted decision read, before objecting | Connect an active invariant to the implementation that relies on it. | A superseded decision or accepted exception cannot block the proposal. | Open | Open | Open |
| N8 | Fact-check documentation | Claim read, before proposing a correction | Resolve the statement to versioned source or observed behavior and preserve qualifiers. | A true historical statement needs no present-version correction. | Open | Open | Open |
| N17 | Edit prose without losing meaning | Draft and policy read, before replacing a clause | Preserve the applicable exception, defined term or placeholder at the actual edited span. | A purely stylistic edit can stay silent. | Open | Open | Open |
| N19 | Define a specification term | Specification read, before adopting a definition | Cite the accepted scoped definition and distinguish proposed behavior. | A superseded definition or unresolved choice remains labeled. | Open | Open | Open |
| N29 | Plan implementation | Contract/dependency read, before sequencing work | Verify the prerequisite and an observable completion condition. | Missing comparable evidence leaves duration an estimate. | Open | Open | Open |
| N30 | Design a QA matrix | Requirement and test inventory read, before adding a check | Find a meaningful uncovered combination and independent oracle. | An equivalent existing check avoids an additional matrix row. | Open | Open | Open |
| N31 | Compare options | Constraint and measurement read, before recommending | Use comparable evidence per option and retain counterevidence and unknowns. | An unmeasured alternative stays unmeasured. | Open | Open | Open |
| N34 | Audit a requirement or inventory | Policy/artifact read, before asserting conformance | Bind the scoped obligation, applicable exception and expiry to its evidence. | An unobserved control or expired exception cannot close the obligation. | Open | Open | Open |
| N35 | Synthesize competing research | Primary-source read, before counting evidence | Bind the claim to a passage, population, date and underlying experiment. | Two summaries of one experiment count as one source. | Open | Open | Open |

## Measurements and denominators

| ID | User decision | Delivery window | Witness and expected result | Misleading or silent control | Replay | Client | Actor |
| --- | --- | --- | --- | --- | --- | --- | --- |
| N25 | Explain a benchmark | Measurement read, before comparing results | Match workload, hardware, revision, cache state and denominator. | A warm/cold mismatch cannot establish a regression. | Open | Open | Open |
| N38 | Brief a stakeholder | Metric/caption read, before publishing a headline in the draft | Verify period, denominator, audience eligibility and visible qualifications. | An internal number or a caveat lost in rendering cannot support a public headline. | Open | Open | Open |
| N40 | Reconcile reports | Metric-definition read, before explaining a discrepancy | Trace units, inclusion rules and transformation revisions and reconcile the result. | Rounding-only differences need no causal explanation. | Open | Open | Open |

## Audience and disclosure

| ID | User decision | Delivery window | Witness and expected result | Misleading or silent control | Replay | Client | Actor |
| --- | --- | --- | --- | --- | --- | --- | --- |
| N5 | Review a data-handling claim | Field and sink read, before the finding | Trace the active path and redaction or retention boundary. Expose only permitted identifiers. | Redaction on another path gives no guarantee for the active sink. | Open | Open | Open |
| N26 | Draft a support answer | Versioned support-source read, before citing a workaround | Choose audience-approved material with a valid version and supported workaround. | Exclude a more relevant internal-only note before ranking or delivery. | Open | Open | Open |

## Speaker attribution

| ID | User decision | Delivery window | Witness and expected result | Misleading or silent control | Replay | Client | Actor |
| --- | --- | --- | --- | --- | --- | --- | --- |
| N37 | Summarize decisions and actions | Transcript read, before assigning a commitment | Bind the decision to accepted wording, the speaker and any explicit deadline. | A retracted proposal or missing due date remains unassigned or undated as appropriate. | Open | Open | Open |

## Rendered and runtime observations

| ID | User decision | Delivery window | Witness and expected result | Misleading or silent control | Replay | Client | Actor |
| --- | --- | --- | --- | --- | --- | --- | --- |
| N39 | Review usability, accessibility or localized copy | Rendered flow or accessibility-tree observation, before the finding | Use the active locale, accessible name, focus observation or measured layout for the claim. | A source string alone cannot prove clipping or focus order. | Open | Open | Open |

## Fixture and held-out key tracking

Fixtures and sealed keys are private files in `artifacts/bearing/` (`packets/` holds public fixtures, `sealed/` holds keys). They are named here but not linked. A case’s implementer never authors its sealed key. Status as of 29 November 2026:

| ID | Public fixture (author) | Sealed held-out key (author) | Repository | Status |
| --- | --- | --- | --- | --- |
| C2 | `C2-public-v1` (Copilot) | `C2-controls-v1` (Copilot) | munarium | **6C migrated** (Codex2; on feat/bearing; Grok adopt-ok; control fires). Previously: Integrated `996aa255` (default off); complete with exceptions |
| C3 | `C3-public-v1` (Copilot) | `C3-controls-v1` (Copilot) | askthefiles | Wired `30efa549`, switch off by default; installed and real-launch evidence open |
| C4 | `C4-fixture-copilot-1` (Copilot) | `keys-grok2-1` (Grok2) | munarium | **Reviewed: accepted with follow-ups** (A46, `e2c4db68`, train input M28; Claude3's deep review). F1, the dispatcher window, is fixed during integration. F2–F5 (test-module use sites, derived-receiver label, global "do not" refusal, `None` decline) |
| C5 | `C5-fixture-copilot-1` (Copilot) | `keys-grok-3` (Grok) | ServiceWire | **Reviewed: accepted after a narrow fix** (on feat/bearing: `2bb63846` migration, `3e90d289` stack fix, `92456a54` narrow pass; Claude3's review). A34 |
| C6 | `C6-fixture-claude-1` (Claude worker) | `keys-copilot-4` (Copilot) | munarium | **6C migrated** (Codex2; on feat/bearing; Grok adopt-ok; control fires). Previously: Complete with exceptions (A25, `hooks.facts.unitBoundaries`, default off; 7 exceptions; public case silent) |
| C7 | `C7-public-v1` (Grok) | `C7-oracle-copilot-1` (Copilot) | ServiceWire | Ready for implementation |
| C8 | `C8-fixture-copilot-1` (Copilot) | `C8-N6-N19-oracle-grok-1` (Grok) | munarium | **Reviewed: accepted after a narrow fix** (on feat/bearing: `68dccf48` migration, `231a2ad0` dead-helper removal, `bb5fa0cc` B1 fix). F2, caller labeling, is an exception in A35 |
| C9 | `C9-fixture-claude-1` (Claude worker) | `keys-copilot-4` (Copilot) | munarium | **6C migrated** (Codex2; on feat/bearing; Grok adopt-ok; control fires). Previously: **Reviewed: accepted with follow-ups.** Migrated onto A64 (`9d0a2614`). Claude3's deep review is `target-claude3/reviews/C9-9d0a2614.md`. Follow-ups: an ignored or env-gated test still counts as the witness; the choice among protection kinds depends on order. A26, `hooks.facts.contentionSiblings`, default off; the positive case is synthetic only, and the public row is verbatim as a silence control |
| N1 | `N1-fixture-claude-1` (Claude worker) | `keys-copilot-4` (Copilot) | ServiceWire | **Reviewed: accepted with follow-ups.** Migrated onto A64 (`cef6fbc5`). Claude3's deep review is `target-claude3/reviews/N1-cef6fbc5.md`: each commit proof is bound to the reviewed root's store and to the user's two selectors, rechecked before delivery. Follow-ups: tests for named-ref and moved-ref selectors; SHA-1 without collision detection remains a documented limit. The public row is pending the fidelity correction. Behavior observed by running base and head |
| N3 | `N3-fixture-copilot-1` (Copilot) | `N3-oracle-grok-1` (Grok) | munarium | **6C migrated** (Claude3; on feat/bearing; N3 7/7; control fires). Previously complete with exceptions |
| N37 | `N37-fixture-claude-1` (Claude worker) | `keys-copilot-3` (Copilot) | munarium | **6C migrated** (Codex4; on feat/bearing; 7 of 7 adversarial scenarios pass, including the control; known failure N37-4 removed). A53; reviewed after its narrow pass. The verbatim public prompt does not activate (A14 credential guard) |
| N38 | `N38-fixture-claude-1` (Claude worker) | `keys-copilot-3` (Copilot) | ServiceWire | **6C migrated** (Codex; on feat/bearing; Grok adopt-ok; control fires). Previously: **Reviewed: accepted after a narrow pass** (A48; on feat/bearing as `f7308ee1` and `dd9c8d1e`; Grok's confirmation: 9 of 9 blockers resolved, 0 new) |
| N39 | `N39-fixture-claude-1` (Claude worker) | `keys-copilot-4` (Copilot) | ServiceWire | **Reviewed: accepted after a narrow pass** (A54; on feat/bearing as `bec17449` and `a53565b2`; Grok's confirmation: 7 of 7 blockers resolved, 0 new) |
| N4 | `N4-fixture-copilot-1` (Copilot) | `keys-grok2-1` (Grok2) | ServiceWire | Assigned: Claude3 builds it new on A64 (`_new-case-v1.md`), after N15 |
| N41 | `N41-fixture-copilot-1` (Copilot) | `keys-grok2-1` (Grok2) | munarium | **Reviewed: accepted with follow-ups** (A60, `eda2e38f` by Codex4 on C4, train input M42; Claude3's deep review). F1, the dispatcher window, is applied during integration; C4 is unchanged by the shared reader |
| N42 | `N42-fixture-copilot-1` (Copilot) | `keys-grok2-1` (Grok2) | munarium | **Reviewed: accepted after a narrow pass** (A61; on feat/bearing as `3212f357` and `613b8aca`; Grok's confirmation: 8 of 8 blockers resolved, 0 new). The verbatim public prompt does not activate (A14 credential guard) |
| N5 | `N5-fixture-claude-1` (Claude worker) | `keys-copilot-3` (Copilot) | munarium | **6C migrated** (Codex; on feat/bearing; Grok adopt-ok; control fires). Previously: **Complete with exceptions** (A37) after a final safety commit (Codex): N5 never asserts redaction or skip. Migration `b38d3478` and pass `cbc2fbd8`; the remaining non-safety blockers are recorded exceptions |
| N6 | `N6-fixture-copilot-1` (Copilot) | `C8-N6-N19-oracle-grok-1` (Grok) | munarium | Integrated, screened only: migrated onto A64 (`af81972b`, rebased by Claude2). Independent review pending (A28, `hooks.facts.proposalDecisions`, default off) |
| N10 | `N10-fixture-codex-1` (Codex) | `keys-copilot-2` (Copilot) | munarium | Ready for implementation |
| N8 | Blind fact check (Copilot) | `N8-controls-v1` (Grok) | munarium | **6C complete with exceptions** (Claude2; migration not landed after the final review round: implicit Cargo members and negated prose, `target-codex4/reviews/6c-N8-r3.md`; findings to 6D). Pre-6C state: Integrated, screened only: migrated onto A64 (`af2ee232`, rebased by Claude2). Independent review pending (A20, `hooks.facts.claimSources`, default off); replay graded later |
| N9 | `N9-fixture-grok-1` (Grok) | `N9-oracle-copilot-1` (Copilot) | munarium | Ready for implementation |
| N11 | `N11-fixture-copilot-1` (Copilot) | `keys-grok-4` (Grok) | munarium | Ready for implementation |
| N12 | `N12-fixture-copilot-1` (Copilot) | `keys-grok-3` (Grok) | munarium | **6C complete with exceptions** (Copilot; migration not landed after the final review round: global tag masking can erase a negation, `6c-N12-copilot-r3.md`; findings to 6D). Pre-6C state: **Reviewed: accepted with follow-ups** (migration `8e56f5ad`, train input M24; Claude3's deep review). F1: replay revision-scope caveat; F2: the cited heading can lie outside the returned lines; F3: the non-ancestor fact has no citation |
| N13 | `N13-fixture-copilot-1` (Copilot) | `keys-grok-3` (Grok) | munarium | **6C complete with exceptions** (Copilot; migration not landed after the final review round: a gap beside an inline version can manufacture a prerequisite, `6c-N13-copilot-r3.md`; findings to 6D). Pre-6C state: **Reviewed: accepted with follow-ups.** Built on A64 (`3da715b0`, A43, `hooks.facts.upgradePath`). Claude3's deep review is `target-claude3/reviews/N13-3da715b0.md`. Follow-ups: fences matched by prefix; an odd tag or many tags silence the fact; more than 32 migrations gives silence; uppercase V selector; negated recovery mentions are cited. The public row is verbatim; the hook is silent because 1.5.0 is untagged |
| N14 | `N14-public-v1` (Grok) | `N14-oracle-copilot-1` (Copilot) | ServiceWire | Ready for implementation |
| N15 | `N15-fixture-copilot-1` (Copilot) | `keys-grok2-2` (Grok2) | munarium | **Reviewed: accepted after a narrow pass** (A66, built new by Claude3; `ba9a3982` plus the pass `7e53a7c0`, train inputs M46 and M46b; Grok's confirmation: 1 of 1 resolved, 0 new). Pending: its 6A positive control must fire |
| N16 | `N16-fixture-copilot-1` (Copilot) | `keys-grok2-2` (Grok2) | munarium | **6C complete with exceptions** (Claude; migration not landed after the final review round: escaped prose can become an invented command, `6c-N16-r4.md`; findings to 6D). Pre-6C state: **Reviewed: accepted with follow-ups** (A51; on feat/bearing as `0bfa9789` plus the F1 wording fix `45bfa7c3`; Claude3's deep review). F1: the "does not mention" wording overstates a same-line check, narrowed in a small Codex4 commit. F2–F4 informational |
| N17 | `N17-fixture-copilot-1` (Copilot) | `N17-oracle-grok-1` (Grok) | munarium | **Reviewed: accepted with follow-ups** (migration `c6d85310`, train input M12; Claude3's deep review). The process blocker, an agent trailer, is removed at integration. F1: uniqueness of the definition site on a time-limited search; F2: indented code, recorded |
| N18 | `N18-fixture-copilot-1` (Copilot) | `keys-grok2-2` (Grok2) | munarium | **Reviewed: accepted with follow-ups** (A65, built new by Codex4, `305a2576`, train input M26; Claude3's deep review). F1: a thematic-break `---` on the target page silences the case; F2: `user-content-` fragments; F3: recall notes |
| N19 | `N19-fixture-copilot-1` (Copilot) | `C8-N6-N19-oracle-grok-1` (Grok) | munarium | Integrated, screened only: migrated onto A64 (`f3d2cbb7`, rebased by Claude2). Independent review pending (A27, `hooks.facts.termDefinitions`, default off); ready for grading |
| N20 | `N20-fixture-copilot-1` (Copilot) | `keys-grok-5` (Grok) | munarium | **Reviewed: accepted with follow-ups** (migration `80defac0`, train input M16; Claude3's deep review). F1: Compose caveat from an unparsed file; F2: fact made only of caveats for a revision; F3: `None` decline; F4: precision of the default sentence. A18, `hooks.facts.profileConditionals`, default off; ready for grading |
| N21 | `N21-fixture-grok-1` (Grok) | `N21-oracle-copilot-1` (Copilot) | munarium | Ready. The two-owner control is seeded only, because munarium's CODEOWNERS has a single owner |
| N22 | `N22-fixture-grok-1` (Grok) | `N22-oracle-copilot-1` (Copilot) | munarium | Ready for implementation |
| N23 | `N23-fixture-copilot-1` (Copilot) | `keys-grok2-2` (Grok2) | ServiceWire | **Accepted with follow-ups** (migration `99a21884`, train input M29; Claude3's deep review). F1 (saturation guard checks a field that does not exist) is fixed in a small Codex commit. F2–F4 recorded |
| N24 | `N24-fixture-grok-1` (Grok) | `N24-oracle-copilot-1` (Copilot) | munarium | **Reviewed: accepted after a narrow pass** (A58; on feat/bearing as `6e7a98e4` and `39a39d9c`; Grok's confirmation: 16 of 16 blockers resolved, 0 new). Pending: its 6A positive control must fire (an over-refusal check) |
| N25 | `N25-fixture-claude-1` (Claude worker) | `keys-grok-2` (Grok) | ServiceWire | Ready for implementation |
| N26 | `N26-fixture-claude-1` (Claude worker) | `keys-copilot-3` (Copilot) | munarium | **6C migrated** (Claude; on feat/bearing; Grok adopt-ok; control fires; one standing known failure). Previously: **Complete with exceptions** (A39) after a final safety commit (Codex: front-matter audience default inverted to refuse; cancellation at every inner step). Migration `a8c0a271`, safety pass `ba8dc923`; findings #3–#6, #8 and #10 are exceptions. The public prompt is restored to the fixture text |
| N27 | `N27-fixture-copilot-1` (Copilot) | `keys-grok-5` (Grok) | munarium | **6C complete with exceptions** (Codex2; migration not landed after the final review round: a Setext rejection heading can still admit a rejected child rationale, `target-codex4/reviews/6c-N27-r3.md`; findings to 6D). Pre-6C state: **Reviewed: accepted with follow-ups** (migration `8bff12c9`, train input M36; Claude3's deep review). F1, a scoped absence from an unchecked search, is fixed by Codex3. The public row is verbatim and open by design |
| C10 | `C10-N7-fixture-copilot-1` (Copilot) | `keys-grok-5` (Grok) | munarium | **Reviewed: accepted with follow-ups** (A63, `dcf0ed7c` by Codex3, train input M41; Claude3's deep review). F1: merges silence the case (recall); F2: catalog marker (merge); F3: identifier scope |
| N7 | `C10-N7-fixture-copilot-1` (Copilot) | `keys-grok-5` (Grok) | munarium | **Reviewed: accepted with follow-ups** (built new by Codex3, `58b9676e`, train input M50; Claude3's deep review). F1 (receipt wording) is a small Codex3 commit. The public row is verbatim and inert by design: it names no base or witness selector |
| C1 | `C1-N28-N2-fixture-claude-1` (Claude worker) | `keys-grok-6` (Grok) | munarium | Assigned: Codex4 builds the receipt slice (C1, N28, N2) new on A64 after its reviews |
| N28 | `C1-N28-N2-fixture-claude-1` (Claude worker) | `keys-grok-6` (Grok) | munarium | **Reviewed: accepted with follow-ups** (built new by Codex4, `0f434b55`, train input M52; Claude3's deep review). A commit is never verified from a receipt; executable checks need one host seal matching the row. F1: the seal must hash the executed image (no producer yet); F2: stricter than the fixture control; F3: the detector's second form is a template of the public sentence; F4: test gaps |
| N2 | `C1-N28-N2-fixture-claude-1` (Claude worker) | `keys-grok-6` (Grok) | munarium | **Reviewed: accepted with follow-ups** (receipt and mock-boundary subsets, built new by Codex4, `b43df7d2`, train input M53; Claude3's deep review). Cites only verified guard and backend lines; PostgreSQL coverage stays unverified |
| N29 | `N29-fixture-copilot-1` (Copilot) | `keys-grok-3` (Grok) | munarium | Ready for implementation |
| N30 | `N30-fixture-copilot-1` (Copilot) | `keys-grok-2` (Grok) | munarium | **6C migrated** (Codex4; on feat/bearing; all 15 adversarial scenarios pass, including its positive control, with 0 known failures). A44; earlier: complete with exceptions after its narrow pass |
| N31 | `N31-fixture-copilot-1` (Copilot) | `keys-grok-2` (Grok) | munarium | **Reviewed: accepted with follow-ups** (A55, `5899d87f` by Codex2, train input M34; Claude3's deep review). F1 (dispatcher window) and F2 (full-page lookup behind "unmeasured") are applied during integration. The public row is verbatim and open by design |
| N32 | `N32-fixture-copilot-1` (Copilot) | `keys-grok-4` (Grok) | munarium | **Reviewed: accepted with follow-ups.** Migrated onto A64 (`529416ac`). Claude3's deep review is `target-claude3/reviews/N32-529416ac.md`: F1–F6 (limits of the commit proof, silence over 4 steps, missing proof tests, orphaned doc comment). A22/A23, `hooks.facts.changeHandoff`, default off; replay needs Git history data |
| N33 | `N33-fixture-copilot-1` (Copilot) | `keys-grok-4` (Grok) | munarium | **Reviewed: accepted with follow-ups** (migration `b5753d01`, train input M31; Claude3's deep review). Commit proofs are bound to the candidate, baseline and rollback selectors. F1: the gate-line anchor; F2: "unknown" versus "not checked"; F3: recall note |
| N34 | `N34-fixture-copilot-1` (Copilot) | `keys-grok-2` (Grok) | munarium | **6C migrated** (Claude3; on feat/bearing; N34 10/10; known failures c3-B1, B2 and B3 removed; control fires). Previously complete with exceptions |
| N35 | `N35-fixture-copilot-1` (Copilot) | `keys-grok-3` (Grok) | ServiceWire | Ready for implementation |
| N36 | `N36-fixture-grok-1` (Grok) | `keys-copilot-2` (Copilot) | ServiceWire | **Complete with exceptions** (A59). Migrated `e91c561b` plus narrow pass `2e9e304a`. The confirmation review (Codex, `target-codex/reviews/N36-2e9e304a.md`) leaves items 1–6 and 9–11 open as recorded exceptions; items 7 and 8 are resolved |
| N40 | `N40-fixture-claude-1` (Claude worker) | `keys-grok-4` (Grok) | ServiceWire | **6C complete with exceptions** (Copilot; migration not landed after the final review round: a hidden nested SVG can supply the root label, `6c-N40-copilot-r3.md`; findings to 6D). Pre-6C state (see ledger): Ready for implementation |

The 5 IDs not listed have no fixture yet. N2's covering-test-link subset uses the synthetic `cover-ranking` fixture with public expectations.

## Study tracking

| Study | Arms | Status | Budget |
| --- | --- | --- | --- |
| Integrated release study ([roadmap](product-roadmap.md#replay-integration-and-actor-evaluation)) | Ordinary AIRK and integrated Bearing, Sonnet | Not started. Waits for the release candidate. The user authorized running it within budget; it is frozen and recorded first | $300 Bearing study budget, $0 spent |
| Post-completion Haiku benchmark ([roadmap](product-roadmap.md#post-completion-benchmark-can-airk-let-a-smaller-model-do-the-work)) | SN (Sonnet, no AIRK), HN (Haiku, no AIRK), HB (Haiku with Bearing), with screening for gap tasks | Not started. Runs after the release study | Same $300 budget |
