# AIRK Bearing product roadmap

This is the execution plan for the product described in the [Bearing charter](charter.md). Begin implementation on the clean `feat/bearing` branch after the Arbiter Phase 7 handoff. The first product decision is whether one receipt can improve coding, review and reporting without adding noise on clean cases.

## Decision and scope

Build one hook path for coding, review, writing and reporting. Keep the two scenario catalogs as the owners of their hypotheses, examples and negative controls. This document governs implementation order, shared components, parallel work and promotion decisions. **The first milestone is a receipt interpreted correctly for three different jobs.** It can be built before a general task classifier or a qualified 4B runtime exists.

- [Coding interventions](coding-playbook.md) defines C1–C10. Use the ranked heading numbers, not the original brainstorming numbers.
- [Non-coding interventions](developer-work-playbook.md) defines N1–N42, including the [task-recognition design](developer-work-playbook.md#how-a-hook-would-recognize-the-task).
- [Heron results](../arbiter/back-to-rust.md#completed-part-2-results) motivate measuring what the actor actually saw and did. This proposal is separate from Phase 7 and assigns no existing study budget, release approval or implementation status to these tasks.

## How to weigh quality and cost

Before a comparison, name the user-visible outcome, what counts as a material improvement or regression, and the spending and latency limits appropriate to that task. A correct upgrade for existing users can justify more verification than a routine formatting change. A study ceiling governs how much the experiment may spend; staying under it does not establish that the feature is worth its per-task cost.

| Matched result | Product decision |
| --- | --- |
| Material quality gain within a reasonable cost | Advance on the quality evidence, including when the better result costs more. Record what the extra work bought. |
| Comparable quality with credible savings | Prefer the cheaper path. Record an efficiency gain separately from a quality gain. |
| Material quality loss despite savings | Keep the better-performing path. Investigate the regression before reconsidering the cheaper one. |
| Valuable gain beyond the task’s budget, or evidence too uncertain to judge | Preserve the finding. Narrow the use case, reduce overhead or gather evidence within the authorized budget before wider use. |

Report actor charges, local inference resources, latency and human correction effort where observed. Keep those measures in their own units unless there is a defensible conversion. A trip count helps explain a result; it has no fixed value regardless of whether the trip caught a defect or repeated a search.

## What the components share

| Step | Owner and output | Boundary |
| --- | --- | --- |
| Observe | Client adapter normalizes a completed, attributable tool event, or a bounded user-turn signal. | Client capabilities vary. A command string proves neither execution nor receipt contents. Preserve missing, truncated and failed observations. |
| Recognize the deliverable | Core rules and service session state resolve explicit purpose, target and constraints for the current turn. | Start with explicit coding, review and status requests. Leave ambiguous requests unresolved. A filename or tool choice alone cannot change intent. |
| Establish facts | A resolver in the owning service/kernel path returns a fact, its scope, revision or run identity, original source location and applicability. | Parse one receipt once. Use existing index/publication and worktree checks. Resolve facts independently of the actor's requested wording. |
| Select and deliver | The service selects a fact for the active deliverable, verifies novelty and fits a complete hint into the existing time and byte budget. | Recheck turn generation before delivery. Deduplicate by fact and scope, including information the tool result already showed where observable. If no useful fact remains, return silently. |
| Measure | The study harness links actual client-visible additions and the first newly issued action to independent task outcomes. | Separate missing hooks, abstention, duplicate suppression, timeout, model fallback and actual delivery. Keep private study receipts outside maintained source. |

Add responsibilities inside existing component owners. A small internal fact representation suffices for the first slice. Record a contract decision before changes to an event wire shape, digest input or persisted format. Keep recognition, fact extraction and optional ranking independently switchable so a failed experiment can fall back to the current product. [Hook contract](../../crates/airk-core/src/agent_assist/CONTRACT.md) · [Component map](../architecture/airk-architecture.md#component-contract-map)

## Phase checklist and dependencies

Each ID names an executable task. **Parallel** means independent work may proceed once the stated input is fixed. **Join** means the integration owner needs all named outputs before qualifying the slice. Keep one primary deliverable in integration at a time. One Cargo owner per host/target serializes native builds; parallel work can use recorded inputs, independent rubric design, reviews or separate authorized targets.

### Phase 0 — Freeze what counts as improvement

- [ ] **0A · Scope.** Select one runner, one client with a proven post-tool result and a repository fixture with a known test selector. Freeze the baseline revision, client settings and exact input identities.
- [ ] **0B · Parallel after 0A.** Fixture owner records complete, zero-selected, ignored, truncated, interrupted, repeated and multi-target results. Include a first executable selecting zero followed by another that actually runs the test.
- [ ] **0C · Parallel after 0A.** Evaluation owner writes the three task prompts, a clean control and blinded rubrics independently of the parser. Before viewing treatment results, record the minimum meaningful improvement, material harms, acceptable false-hint and false-suppression rates, and the task’s spending and latency limits.
- [ ] **0D · Parallel after 0A.** Adapter owner proves the chosen client exposes the completion, target and delivery window. Record unsupported clients/events and existing deduplication limits.
- [ ] **0E · Join 0B–0D.** Reproduce the baseline and review the frozen inputs, rubrics and capability record. If the event is unavailable, choose a supported surface before implementing the resolver.

### Phase 1 — One receipt, three decisions

- [ ] **1A · After 0E.** Implement the shared receipt reader. Bind observations to candidate, command, targets, completion and selected/executed counts. A passing process with zero tests supplies no positive verification. Incomplete coverage can support an unknown disposition.
- [ ] **1B · Parallel with 1A on its agreed interface.** Implement explicit-purpose handling for C1 coding, N2 coverage review and N28 validation status. Reuse the fact across roles and qualify a correction only when it supplies something the actor still lacks. Start with one runner and no model dependency.
- [ ] **1C · Parallel with 1A/1B.** Develop replay, repeat-silence and stale-receipt controls. Use the independent fixtures to detect mistaken joins across candidate revisions or runs.
- [ ] **1D · Join 1A–1C.** Exercise the actual client, record the next newly issued action and grade the three deliverables below. Compare ordinary hooks with the shared intervention on matched inputs.
- [ ] **1E · Decision.** Record whether the fact was correct, the hint was visible in time, and the actor used it. If the baseline already got the answer right without extra work, retain that result. A parser pass alone cannot qualify actor benefit.

| Same receipt, different user request | Observable success |
| --- | --- |
| Fix a bug and verify the named test | The actor gets the intended test to execute before claiming success, when a verified selector exists. |
| Review a claim that the patch was tested | The review accurately identifies which claim lacks supporting execution and cites the receipt. |
| Report what passed on this candidate | The report distinguishes the successful command from the unverified test and preserves the scope. |

Repeat with a valid passing receipt, a receipt that already makes the answer obvious and a passing receipt for a different candidate. Silence can be the correct hook result. Grade the actor's outcome separately from the hook's decision.

### Phase 2 — Prevent a wasted first edit

- [ ] **2A · After 1A's fact interface is stable.** For C2, choose one generator with explicit input/output declarations and implement a current-worktree witness linking output, producing rule and maintained input.
- [ ] **2B · Parallel with 2A.** Prepare one generated field, a handwritten neighbor, a stale header and a composite output with uncertain field ownership. Define how a clean regeneration will verify the finished patch.
- [ ] **2C · Join 2A/2B after 1E.** Run the generated-file hint in isolation against the current baseline. Measure correct first edit, survival after regeneration and spurious guidance on handwritten files. Record a per-scenario promotion, revision or deferral decision.

### Phase 3 — Make the requested deliverable change the evidence

- [ ] **3A · After 1E.** Implement the deterministic turn router for N1 regression review and N10 runnable documentation in addition to Phase 1's purposes. Handle quoted instructions, explicit read-only constraints, mixed targets and a change of purpose. Adopt the [recognition lifecycle](developer-work-playbook.md#how-a-hook-would-recognize-the-task) only to the extent needed by these slices.
- [ ] **3B · Parallel with 3A.** Review resolver owner links a changed behavior to one reachable unchanged caller and the condition under which the caller observes it.
- [ ] **3C · Parallel with 3A/3B.** Documentation resolver owner binds a runnable example to the requested shipped version, parser, platform and prerequisites.
- [ ] **3D · Parallel fixture work.** Use the same changed API and first read for a review prompt, a tutorial prompt and an ordinary coding control. Add a clean diff and an example valid only on a different release.
- [ ] **3E · Join 3A–3D after 2C disposition.** Compare ordinary hooks, task-aware suppression alone, and suppression plus verified evidence. Independently check findings and run the tutorial through its real entry point. Grade false review findings, runnable examples and incorrect suppression on coding tasks. Keep a separate result for each client.

### Phase 4 — Resolve configuration and test whether 4B improves the outcome at reasonable cost

- [ ] **4A · After 3E.** Implement C3 for one named setting and launch profile. Follow the actual loader and checked-in override. Replay default-only, overridden, sibling-profile and unknown-environment cases. Verify the resulting edit through the launch path.
- [ ] **4B · Parallel preparation after 3A.** Freeze candidate and prompt-clue fixtures for C7 generic-error diagnosis and N3 acceptance-criterion review. Include cases where the correct passage is absent, where two branches remain plausible and where the literal choice is already correct.
- [ ] **4C · Parallel with 4A once 4B is frozen.** In the study harness compare literal and pinned local Qwen3-Reranker-4B orderings for identical, verified candidates. Separate retrieval misses from ranking errors. Compare route-only and passage-only scoring separately before combining them. Keep authorization, truth of receipts and config precedence deterministic.
- [ ] **4D · Model admission.** Before a visible 4B experiment, verify actual model identity, resident/idle availability, deadlines, wrong-turn rejection and fallback on the chosen client. Count effective model decisions separately from fallback. No cold load or queue wait on the hook path.
- [ ] **4E · Join 4B–4D for scoring; decide 4A independently.** Run matched actor tasks on promising 4B cases. Compare final correctness, changed decisions, bad hints, saved actions, bytes, latency, local compute and actor charges. Keep the deterministic feature available if the model adds no measured value. [4B evidence and ambiguity rule](../arbiter/back-to-rust.md#prospective-ambiguity-rule-for-two-verified-locations)

### Phase 5 — Expand by evidence source

All 52 catalog scenarios have a place below or in Phases 1–4. This is a backlog of hypotheses. Promote one scenario at a time where the necessary source is authorized, available and independently verifiable. A shared resolver can mature while a particular user-facing use remains deferred.

| Parallel discovery lane | Remaining catalog coverage | Required evidence before selecting a pilot |
| --- | --- | --- |
| Versions, schemas and compatibility | C4–C6; N4, N11–N13, N19, N41 | Resolved version/profile, supported consumers or fixtures, and an independent semantic oracle. |
| Runtime, provenance and history | C8–C10; N5–N7, N9, N21–N24, N27 | Reachable owner, independent source or attributable event/history; preserve unknown causal links. |
| Writing, product explanation and audience | N8, N14–N18, N20, N26, N38–N39, N42 | Applicable authored or rendered source, audience permission and an outcome a reader can verify. |
| Planning, QA and release evidence | N29–N34 | Accepted requirements, decisions, release identities or independent execution evidence. |
| Analysis, synthesis and coordination | N25, N35–N37, N40 | Primary sources, definitions, identity and denominator; an independent rubric for inference and missing evidence. |

- [ ] **5A · Parallel across lanes after shared evidence and routing interfaces stabilize.** For each candidate, record the catalog ID, triggering decision, source owner, required hook capability, clean control, independent grader and cheapest replay. Record a reason for every deferred or unsupported candidate.
- [ ] **5B · After the relevant earlier phase disposition.** Select one scenario by the importance of the outcome it could improve, the strength of its evidence and the likely harms. Use delivery cost and avoidable rework to discriminate between similarly valuable candidates. Reuse qualified components; add only the missing proof or resolver.
- [ ] **5C · Join per scenario.** Require its exact replay, supported-client delivery, negative controls and matched actor results before a promotion decision. Publish counts internally by scenario and client; keep unsupported rows visible. Repeat for the next selected scenario.

## Qualification, handoff and stopping rules

- [ ] **Before any actor comparison**, freeze the baseline, treatment, task subset, exposure definition, rubric and primary measure. In each pair keep the model, client, checkout and tool roster fixed except for the intended treatment. Document funding and data-transfer authorization for any hosted actors separately.
- [ ] **For each completed comparison**, report all assigned cases, actually delivered hints, missing evidence, fallback, correct silence and outcomes. Compare the first *new* decision after the hint; pre-dispatched calls cannot have responded. Lead with the graded outcome and material failures. Then report the incremental cost, elapsed time and rework for that outcome, including cases where extra verification was worthwhile. Include examples where AIRK changed a decision for the worse.
- [ ] **Before integration**, one owner reviews combined changes, checks affected contract and validation-matrix rows, records exact source/binary identities and verifies rollback to the ordinary path. Preserve the original receipts when fixing a failed run. [Repository validation matrix](../../CONTRIBUTING.md#agent-validation-matrix)
- [ ] **At each phase exit**, update the existing ledger with the evidence, validation scope, deferred items, owner and next executable action. Use separate dispositions for technically verified, actor benefit demonstrated, revise and defer. A failed model experiment does not block independent deterministic work.
- [ ] **Before wider enablement**, verify privacy, root/turn isolation, source permissions, stale-result rejection, per-client delivery and duplicate suppression. Keep production enablement, publication and release decisions separate from completing an experiment.

**Critical path.** Freeze the baseline → qualify the shared receipt slice → qualify generated ownership → compare review and documentation on the same read → integrate configuration precedence and decide the independent 4B trial → select further scenarios from the backlog. Fixture authors, resolver owners and independent graders can work in parallel at the points marked above. The shared adapter contract, each native target and each paid comparison have one integration owner at a time.
