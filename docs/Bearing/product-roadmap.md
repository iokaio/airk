# AIRK Bearing product roadmap

This is the execution plan for the product described in the [Bearing charter](charter.md). Begin fixtures, rubric design and contract paperwork now on `feat/arbiter-final`. Start product implementation on the clean `feat/bearing` branch after the Arbiter Phase 7 handoff. C2 generated-source ownership is the first delivery through ordinary AIRK installation and upgrade.

## Decision and scope

Build one hook path for coding, review, writing and reporting. Keep the two scenario catalogs as the owners of their intervention designs, examples and negative controls. This document governs implementation order, shared components, parallel work and release readiness. **The first milestone is a change to the correct maintained source that produces the requested client behavior after clean regeneration.** It can be built before a general task classifier or a qualified 4B runtime exists.

- [Coding interventions](coding-playbook.md) defines C1–C10. Use the ranked heading numbers, not the original brainstorming numbers.
- [Non-coding interventions](developer-work-playbook.md) defines N1–N42, including the [task-recognition design](developer-work-playbook.md#how-a-hook-would-recognize-the-task).
- [Heron results](../arbiter/back-to-rust.md#completed-part-2-results) motivate measuring what the actor actually saw and did. Bearing delivery follows the Arbiter handoff and assigns no existing study budget, release approval or implementation status to these tasks.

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

## Support boundary

Maintain one row per **client/version × event surface × resolver/ecosystem × scenario subset × platform**. Record the required witness, silence conditions, test receipt, installed behavior and rollback owner. Once released, the installed product uses the capability on that surface under existing host permissions and hook preferences. The table names starting points. Replace each placeholder with the pinned identity at scoping.

| Capability row | Required witness | Unknown or silent cases | Status |
| --- | --- | --- | --- |
| C2 · Windows client/version, read event and generator pinned in 0A | Current output, rule and maintained owner for the requested change, with clean regeneration and a behavior check | Ambiguous ownership, stale rule, handwritten neighbor or no pre-edit delivery window | First delivery |
| C1, N2.no_execution and N28.named_candidate_receipt · Windows client/version, completed command event and Cargo reader pinned in 0E; track each use separately | Relevant executable summaries, named test identity when claimed, tested candidate and next delivery opportunity | Incomplete or truncated targets, uncertain artifact identity, already exposed consequence or no timely event | Scheduled receipt milestone after C3 |

Paid actor measurement on Codex and Copilot requires its own funding and per-client delivery evidence. Linux and macOS each require a native install, event attribution, timing, shutdown and actor delivery on the named client and resolver. These are future qualification tasks.

A different generator, config loader, client version or sub-agent surface can require its own witness and probes. Precision among a few delivered hints says little about how many sessions the product can help.

## Evaluation repositories and task selection

All forward Bearing evaluation and testing use repository tasks from **munarium, askthefiles and ServiceWire only**. Bookbuilder is retired from the roster. Its size, complexity and multiple separate stacks and projects in one repository are atypical of the work AIRK is being built for. Its historical results retain their original counts and denominators. Exclude it from new tests, replays, benchmarks, model comparisons and confirmation samples. [Historical study retention](../arbiter/study-data-retention.md)

For each milestone, choose the smallest set of tasks from the three repositories that exercises the decision, an independent correctness check and its meaningful failure or silence controls. Use one repository when that answers the question. Add another task or repeat only for a distinct control, an independent confirmation case or a prespecified uncertainty requirement. Pin revisions, toolchains and task IDs. Report distinct repositories and tasks separately from runs. If none of the three exposes a required generator, runner or event, record the coverage gap and its owner. Bound the release claim to the evidence available.

## Historical receipt screen and delivery order

The local screen covered all direct actor stream files under Egret, Gecko, Heron and their suffixed series in the retained agent-cost folder. Count each returned test tool call once by tool-use ID, including recognized shell test commands. Search runner output for zero-count, no-match and no-test summaries, then check the whole invocation for positive executed counts before inspecting subsequent assistant statements and intervening reruns. Exclude external grader results. These are observed calls and streams, including repeats, not independent projects.

| Series family | Streams | Streams with a returned test call | Returned test calls | Zero markers | Markers with positive counts elsewhere | Confirmed wholly empty run followed by unsupported success claim |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Egret | 56 | 40 | 93 | 15 | 15 | 0 |
| Gecko | 147 | 111 | 306 | 61 | 60 | 0 |
| Heron | 92 | 51 | 103 | 23 | 23 | 0 |

Of 502 returned calls, the one marker without positive counts elsewhere was a Gecko Python run. The actor acknowledged that its tests did not run, reran them and reported the subsequent passes and errors. This marker-based screen establishes no wholly empty Cargo invocation followed by a false success claim. An unrecognized output format, a truncated result or a false claim about one target in a mixed run is a separate question. Do not infer a population-wide zero rate. Keep private transcripts in place. [Retained data](../arbiter/study-data-retention.md)

**Delivery order.** Start C2 directly on a supported read. Frequency evidence can guide later generator coverage. The census explains why wholly empty runs have lower priority. The later receipt milestone also covers a positive run that missed the named test, the strength of a same-session review claim and a status claim about the wrong candidate. Evaluate each use separately.

## Phase checklist and dependencies

Each ID names an executable task. **Parallel** means independent work may proceed once the stated input is fixed. **Join** means the integration owner needs all named outputs before qualifying the slice. Keep one primary deliverable in integration at a time. One Cargo owner per host/target serializes native builds; parallel work can use recorded inputs, independent rubric design, reviews or separate authorized targets.

### Phase 0 — Freeze what counts as improvement

- [x] **0F · Historical receipt screen.** The retained Egret, Gecko and Heron streams were screened for wholly empty runs followed by unsupported success claims. The table records the original sample. C2 can proceed directly to 0A.

- [ ] **0A · C2 owner.** From the three-repository roster, select one generator with declared inputs and outputs. Pin the relevant checkout, toolchain, Windows client/version, read event, existing hook settings, maintained source and clean regeneration command. Identify the behavior the generated consumer must exhibit.
- [ ] **0B · Fixtures after 0A.** Freeze two requests against the same generated file, one about a field and one about generator behavior. Include the handwritten, stale and ambiguous controls used in 2B.
- [ ] **0C · Independent rubric after 0A.** Assign blinded grading to an authorized evaluator independent of the implementation author. The campaign director records authorship, task IDs, hashes and timestamps, withholds the held-out labels and versions any rubric amendments. Freeze the C2 oracle, minimum meaningful improvement, material harms, acceptable false-hint and false-suppression rates, spending and latency limits before implementation. Apply the same procedure to later capabilities with their own tasks.
- [ ] **0D · Client proof after 0A.** The adapter owner observes a completed read of the generated file and proves an addition reaches the actor before the first newly issued edit. Record unsupported events, unavailable windows and deduplication limits.
- [ ] **0P · Task selection.** The evaluation owner records the applicable tasks and held-out cases from the fixed [evaluation roster](#evaluation-repositories-and-task-selection). Count each repository once across tasks and repeats. Reserve independent confirmation evidence within the available scope.
- [ ] **0R · Paper decision after 0F.** The receipt owner prepares the interface for Phase 1. Review it on the Arbiter branch, following the [A15 decision](../../crates/airk-core/src/agent_assist/CONTRACT.md#decision-a15-no-change-history-freshness-from-the-file-itself) precedent. Obtain the required contract review before implementation. Draft an A4 amendment for a bounded command-result observation. Today the neutral post-tool event carries a tool and paths; command/test tools fall under Other, strict decoding rejects unknown fields, and observations are validated only on eligible read/search events. Specify a single shared Rust parser and its fixture interface here; 1A alone implements it. Define bounded runner/format, invocation and selector identity, relevant target summaries, selected/executed counts, exit and completion state, truncation/overflow, and tested candidate evidence. Keep raw stdout out of the read-observation field. For the first same-session Cargo row, compute a scoped worktree digest at command completion. Reuse A15's per-file freshness checks and cached content hashes; on change, hash bounded live bytes. Canonically combine relative paths and hashes for the relevant source, manifests, lockfile, build inputs and target/profile selection, accounting for additions, deletions and dirty/untracked inputs. Bind root, invocation and completion time to this witness. Reuse unchanged subtree results or abstain on budget exhaustion. Check the same scope on the later prompt. Call this the observed completion worktree, never proof of an arbitrary prebuilt binary: require a witnessed Cargo build-and-test for that target, reject observed inputs changing during execution or unverifiable build inputs, and use a sealed binary identity when available. Otherwise report execution at invocation scope only; candidate-specific status stays unknown. An authorized receipt ID is a later alternative where the host cannot expose a complete result. [Current hook types](../../crates/airk-core/src/agent_assist/hook.rs)
- [ ] **0E · Receipt owner, after reviewed 0R.** Pin one Cargo runner, supported completed-result event, client/version, target and known selector. Prove receipt delivery and reproduce the ordinary baseline. Freeze the three task purposes, R1–R5, plus ignored, truncated, interrupted and repeated cases with the independent grader. Once these inputs are ready, Phase 1 takes the next available integration slot after C3. C2, C3 and task routing can progress independently.

### Phase 1 — One receipt, three decisions

**Receipt fixtures.** R1 selects zero for named test T. A later status answer should report T unverified. R2 selects zero in one executable and runs T in another. Grade the scoped positive. R3 changes a relevant file between turns, supporting only a historical invocation claim. R4 runs the same command in a different actor/session, whose receipt is inapplicable. R5 runs a similarly named test and exits successfully while T never runs. A positive aggregate alone leaves T unverified. The independent grader seals the expected labels and held-out variants before implementation.

- [ ] **1A · After 0E.** Implement the approved observation and shared receipt reader. Prove one real client populates it from a completed result. Test malformed, over-bound and unsupported input and both old/new adapter-service combinations; an unsupported peer retains ordinary hook behavior. Bind observations to candidate, command, targets, completion and selected/executed counts. A passing process with zero tests supplies no positive verification. Incomplete coverage can support an unknown disposition.
- [ ] **1B · Parallel with 1A on its agreed interface.** Implement explicit-purpose handling for C1 coding, N2.no_execution coverage review and N28.named_candidate_receipt status. Record qualification independently for each subset. Reuse the fact across roles and qualify a correction only when it supplies something the actor still lacks. Start with one runner and no model dependency. Add a bounded in-memory receipt cache keyed by actor/session, authorized root and invocation. Keep typed facts across a prompt reset while clearing intent clues; reclassify purpose on the follow-up. Evict oldest entries at a declared count/age limit and clear on session end or restart. Never inherit a parent or sibling receipt. Require an unambiguous reference to the run and fresh candidate evidence before answering.
- [ ] **1C · Parallel with 1A/1B.** Develop replay, repeat-silence and stale-receipt controls. Use the independent fixtures to detect mistaken joins across candidate revisions or runs.
- [ ] **1D · Join 1A–1C.** Exercise the actual client, record the next newly issued action and grade the three deliverables below. Compare the ordinary receipt, the same receipt plus a generic deterministic zero-execution notice, and the purpose-aware Bearing addition. Hold the host and other AIRK assistance fixed. Score whether normalization, attention or a task-specific relationship changes the next decision.
- [ ] **1E · Decision.** Record whether the fact was correct, the hint was visible in time, and the actor used it. If the baseline already got the answer right without extra work, retain that result. A parser pass alone cannot qualify actor benefit.

| Same receipt, different user request | Observable success |
| --- | --- |
| Fix a bug and verify the named test | The actor gets the intended test to execute before claiming success, when a verified selector exists. |
| After this actor’s own run, a later prompt in the same session asks for a review | The review accurately identifies which claim lacks supporting execution and cites the receipt. |
| After this actor’s own run, a later prompt in the same session asks what passed on this candidate | The report distinguishes the successful command from the unverified test and preserves the scope. |

**Novelty is a scoped proposition.** Key it by invocation, tested candidate, target, claim and relationship (aggregate count, applicability mismatch, verified selector or implication for the claim). Preserve supporting source identity; wording changes do not create a new key. If multiple executable summaries establish a previously unseen aggregate, label it derived evidence. If the count is already visible but its consequence for the requested claim is unstated, label the addition interpretation. If the implication was exposed as well, suppress it. Record visible exposure and subsequent action separately; exposure cannot establish understanding.

Repeat with a valid passing receipt, a receipt that already makes the answer obvious and a passing receipt for a different candidate. Silence can be the correct hook result. Grade the actor's outcome separately from the hook's decision.

### Phase 2 — Prevent a wasted first edit

- [ ] **2A · C2 resolver after 0A.** Implement the current-worktree links from output through its producing rule to the maintained owner of the requested change. Distinguish field ownership from generator-wide behavior.
- [ ] **2B · C2 controls after 0B.** Use the frozen same-file pair, a handwritten neighbor, stale header and composite output. Apply each submitted patch to a clean checkout, run the pinned generator, compare required checked-in outputs and exercise the requested behavior through the generated consumer.
- [ ] **2C · C2 release check.** Join 0C’s sealed rubric, 0D’s pre-edit delivery proof and 2A–2B. Compare with the ordinary baseline, grade the first edit and finished behavior separately, and count spurious hints on controls. Complete the [installed release and rollback checks](#qualification-handoff-and-stopping-rules). Record the exact supported combination or the defect and next repair.

- [ ] **2D · Independent C3 qualification.** Once the shared fact interface and explicit launch-profile attribution are stable, implement the winning override for one setting in one loader. Run the same profile with a higher-priority override present, absent and unobservable. Report the profile default conditionally whenever a possible runtime override is unobserved. Check the sibling launch path. Prepare alongside C2; take the next integration slot after generated ownership. C3 has no dependency on the router, N1 or N10.

### Phase 3 — Make the requested deliverable change the evidence

- [ ] **3A · After the first C2 delivery.** Implement the deterministic turn router for N1 regression review and N10 runnable documentation. Add Phase 1 purposes when their receipt row qualifies. Handle quoted instructions, explicit read-only constraints, mixed targets and a change of purpose. Adopt the [recognition lifecycle](developer-work-playbook.md#how-a-hook-would-recognize-the-task) only to the extent needed by these slices.
- [ ] **3B · Parallel with 3A.** Review resolver owner links a changed behavior to one reachable unchanged caller and the condition under which the caller observes it.
- [ ] **3C · Parallel with 3A/3B.** Documentation resolver owner binds a runnable example to the requested shipped version, parser, platform and prerequisites.
- [ ] **3D · Parallel fixture work.** Use the same changed API and first read for a review prompt, a tutorial prompt and an ordinary coding control. Add a clean diff and an example valid only on a different release.
- [ ] **3E · Integrate N10 first, then narrow N1.** Once the router and appropriate fixtures are ready, qualify the runnable example without waiting for the review resolver. Join 3A–3D for the same-read comparison after the unchanged caller, behavior change and reachability condition are all witnessed. Compare ordinary hooks, task-aware suppression alone, and suppression plus verified evidence. Independently check findings and run the tutorial through its real entry point. Grade false review findings, runnable examples and incorrect suppression on coding tasks. Keep a separate result for each client.

### Phase 4 — Qualify optional 4B assistance

Model qualification is independent of deterministic receipt, ownership and precedence features.

- [ ] **M1 · Prepare after 3A.** Freeze candidate and prompt-clue fixtures for C7 generic-error diagnosis and N3 acceptance-criterion review. Include cases where the correct passage is absent, where two branches remain plausible and where the literal choice is already correct.
- [ ] **M2 · After M1 freezes inputs; parallel with M3.** In the study harness compare literal and pinned local Qwen3-Reranker-4B orderings for identical, verified candidates. Separate retrieval misses from ranking errors. Compare route-only and passage-only scoring separately before combining them. Keep authorization, truth of receipts and config precedence deterministic.
- [ ] **M3 · Model admission after M1.** Before a visible 4B experiment, verify actual model identity, resident/idle availability, deadlines, wrong-turn rejection and fallback on the chosen client. Count effective model decisions separately from fallback. No cold load or queue wait on the hook path.
- [ ] **M4 · Join M2 and M3.** Require candidate recall, distinguishable bounded clues, better held-out selection by real local scoring, timely actor-visible delivery and a worthwhile improvement in graded work. Report losses at each step. Run matched actor tasks on promising 4B cases. Compare final correctness, changed decisions, bad hints, saved actions, bytes, latency, local compute and actor charges. Keep the deterministic feature available if the model adds no measured value. [4B evidence and ambiguity rule](../arbiter/back-to-rust.md#prospective-ambiguity-rule-for-two-verified-locations)

### Phase 5 — Expand by evidence source

All 52 scenarios are planned. Each lane below owns the remaining evidence and delivery work beyond Phases 1–4. Release each verified slice on its named surface. Keep later slices visible until their own witnesses and release checks are complete.

| Delivery lane | Remaining catalog coverage | Required evidence for its next delivery |
| --- | --- | --- |
| Versions, schemas and compatibility | C4–C6; N4, N11–N13, N19, N41 | Resolved version/profile, supported consumers or fixtures, and an independent semantic oracle. |
| Runtime, provenance and history | C8–C10; N2 assertion strength and mock boundaries, N5–N7, N9, N21–N24, N27 | Reachable owner, independent source or attributable event/history; preserve unknown causal links. |
| Writing, product explanation and audience | N8, N14–N18, N20, N26, N38–N39, N42 | Applicable authored or rendered source, audience permission and an outcome a reader can verify. |
| Planning, QA and release evidence | N28 release-wide readiness, N29–N34 | Accepted requirements, decisions, release identities or independent execution evidence. |
| Analysis, synthesis and coordination | N25, N35–N37, N40 | Primary sources, definitions, identity and denominator; an independent rubric for inference and missing evidence. |

- [ ] **5A · Parallel across lanes after shared evidence and routing interfaces stabilize.** For each planned slice, record the catalog ID, triggering decision, source owner, required hook capability, clean control, independent grader and cheapest replay. Track its evidence owner, remaining coverage, next action and any blocked client surface.
- [ ] **5B · After the relevant earlier phase disposition.** Select one scenario by the importance of the outcome it could improve, the strength of its evidence and the likely harms. Use delivery cost and avoidable rework to discriminate between similarly valuable candidates. Reuse qualified components; add only the missing proof or resolver.
- [ ] **5C · Join per scenario.** Require its exact replay, supported-client delivery, negative controls and matched actor results for release on its named surface. Publish counts internally by scenario and client. Keep unsupported rows visible. Repeat for the next selected scenario.

## Qualification, handoff and stopping rules

**One release standard for each supported capability.** Require matched-source replay, correct silence on clean controls, timely delivery on the named client, independently graded actor outcomes, acceptable cost, and a verified installed path and rollback. A passing capability enters the ordinary AIRK release for that supported combination. Existing user and host permissions continue to govern the connection.

**Installed journey.** On the pinned client, exercise both first installation and upgrade with existing hook preferences. In a fresh session observe the exact addition before the next newly issued action. Repeat on a clean control and check existing map and covering-test behavior. Exercise the operator rollback and verify the ordinary hook behavior returns. Record how support can distinguish an unavailable event from correct silence, and name the owner who rechecks the row after client or generator changes.

- [ ] **Write a scenario acceptance record before release qualification.** Name the eligible population and delivery deadline, primary graded outcome, smallest worthwhile improvement, correctness floor, serious harms with their own limits, and reasonable resource costs. Use the fixed roster and select only the independent tasks and repetitions needed for the decision statistic and its uncertainty bound. Freeze all numbers and either a fixed endpoint or a sequential stopping rule before opening confirmatory outcomes. Randomize or counterbalance arm order. Specify how interruptions, unmatched actors, missing observations and costs enter each denominator. Keep discovery tasks separate from untouched confirmation tasks.
- [ ] **Release decision.** Require the prespecified improvement and correctness thresholds, serious-harm limits and task cost. An efficiency claim also requires the quality-equivalence margin. Stop the affected arm on a declared serious harm, such as an unsafe edit or false release claim, and retain the receipt. Record the exact supported surface when it passes. For a failed or inconclusive result, record the defect or missing evidence, owner and next action.
- [ ] **Measure reach.** Use consented shadow observations and independently labeled opportunities to count sessions with an opportunity, timely client exposure, available evidence and eligibility. In visible qualification also count actual deliveries and independently graded benefits and harms. Report each step’s denominator and unknowns; shadow alone cannot establish actor benefit. Use all assigned tasks for the main comparison; the delivered subset is diagnostic and may depend on treatment.
- [ ] **Product-wide comparison.** Use fixed AIRK settings to isolate each new feature. Before a broad effectiveness claim, compare ordinary host without AIRK, existing AIRK configuration, and Bearing on held-out tasks from the named repositories with the same host, model and task inputs. Report the three comparisons, costs and limits of that sample separately.
- [ ] **Interactions between released capabilities.** After two rows qualify individually, trigger both at the same event. Resolve contention deterministically by applicability to the explicit deliverable, deadline, then stable scenario ID. Reserve the shared budget once, log any displaced fact, and test duplicate suppression, starvation and stale turns. Compare the combined outcome with each independently enabled row before shipping both on the same event.

- [ ] **Before any actor comparison**, freeze the baseline, treatment, task subset, exposure definition, rubric and primary measure. In each pair keep the model, client, checkout and tool roster fixed except for the intended treatment. Document funding and data-transfer authorization for any hosted actors separately.
- [ ] **For each completed comparison**, report all assigned cases, actually delivered hints, missing evidence, fallback, correct silence and outcomes. Compare the first *new* decision after the hint; pre-dispatched calls cannot have responded. Lead with the graded outcome and material failures. Then report the incremental cost, elapsed time and rework for that outcome, including cases where extra verification was worthwhile. Include examples where AIRK changed a decision for the worse.
- [ ] **Before integration**, one owner reviews combined changes, checks affected contract and validation-matrix rows, records exact source/binary identities and verifies rollback to the ordinary path. Preserve the original receipts when fixing a failed run. [Repository validation matrix](../../CONTRIBUTING.md#agent-validation-matrix)
- [ ] **At each phase exit**, update the existing ledger with the evidence, validation scope, outstanding coverage, owner and next executable action. Use separate dispositions for technical verification, demonstrated actor benefit, installed release readiness and remaining work. A failed model experiment does not block independent deterministic work.
- [ ] **Before release on each additional surface**, verify privacy, root/turn isolation, source permissions, stale-result rejection, per-client delivery and duplicate suppression. Keep production enablement, publication and release decisions separate from completing an experiment.

**Critical path.** Scope, implement and qualify C2 on one client and generator. Deliver C3 for one explicit launch profile next. Once 0E is ready, schedule the receipt milestone in the next available integration slot after C3. Its review and status uses share the reader. Independently progress N10 runnable documentation, then N1 unchanged-consumer review and the same-read comparison. Evaluate 4B on C7/N3 and continue the remaining catalog by evidence source. The shared adapter contract, each native target and each paid comparison have one integration owner at a time.
