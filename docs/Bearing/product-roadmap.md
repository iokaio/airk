# AIRK Bearing product roadmap

This is the execution plan for the product described in the [Bearing charter](charter.md). Begin fixtures, rubric design and contract paperwork now on `feat/arbiter-final`. Start product implementation on the clean `feat/bearing` branch after the Arbiter Phase 7 handoff. C2 generated-source ownership leads the opt-in beta.

## Decision and scope

Build one hook path for coding, review, writing and reporting. Keep the two scenario catalogs as the owners of their intervention designs, examples and negative controls. This document governs implementation order, shared components, parallel work and promotion decisions. **The first milestone is a patch to a maintained input that survives clean regeneration.** It can be built before a general task classifier or a qualified 4B runtime exists.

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

Maintain one row per **client/version × event surface × resolver/ecosystem × scenario subset × platform**. Qualification changes the status of that exact row. The installer exposes qualified interventions individually; the support record states the required witness, known unknowns, evidence receipt and disable path.

| Capability row | Required witness | Unknown or silent cases | Status |
| --- | --- | --- | --- |
| One Windows client and pinned version selected in 0A; completed post-tool result; Cargo test reader; C1, N2.no_execution and N28.named_candidate_receipt tracked separately | Complete relevant executable summaries, invocation and target identity, tested candidate and next delivery opportunity | Missing completion, truncated targets, uncertain artifact identity, previously exposed proposition or no timely event | Deferred by 0F; record actual client/version and native delivery proof before enabling |

| Windows client/version and one generator selected in 2A; C2 | Current output → producing rule → maintained input; clean regeneration | Ambiguous template owner, stale rule or handwritten neighbor | First opt-in beta target |
| Codex and Copilot, separate pinned client/version × platform rows; paid actor measurement | Actual hook delivery and matched task outcomes for each acting client | Missing events, insufficient actor evidence or unavailable budget | Bearing owns paid measurement; schedule under separate authorization |
| Linux and macOS, separate native platform rows per client and resolver | Platform-specific install, event attribution, timing, shutdown and actor delivery | Windows-only proof or missing native journey | Bearing owns qualification; planned, no support claim yet |

A different generator, config loader, client version or sub-agent surface can require its own witness and probes. Precision among a few delivered hints says little about how many sessions the product can help.

## Retained-session screen and beta selection

The local screen covered all direct actor stream files under Egret, Gecko, Heron and their suffixed series in the retained agent-cost folder. Count each returned test tool call once by tool-use ID, including recognized shell test commands. Search runner output for zero-count, no-match and no-test summaries, then check the whole invocation for positive executed counts before inspecting subsequent assistant statements and intervening reruns. Exclude external grader results. These are observed calls and streams, including repeats, not independent projects.

| Series family | Streams | Streams with a returned test call | Returned test calls | Zero markers | Markers with positive counts elsewhere | Confirmed wholly empty run followed by unsupported success claim |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Egret | 56 | 40 | 93 | 15 | 15 | 0 |
| Gecko | 147 | 111 | 306 | 61 | 60 | 0 |
| Heron | 92 | 51 | 103 | 23 | 23 | 0 |

Of 502 returned calls, the one marker without positive counts elsewhere was a Gecko Python run. The actor acknowledged that its tests did not run, reran them and reported the subsequent passes and errors. This marker-based screen establishes no wholly empty Cargo invocation followed by a false success claim. An unrecognized output format, a truncated result or a false claim about one target in a mixed run is a separate question. Do not infer a population-wide zero rate. Keep private transcripts in place. [Retained data](../arbiter/study-data-retention.md)

**Disposition.** Start with C2. Before reopening 0R for implementation, repeat the screen on newly available independent opportunities, distinguish same-target claims from mixed runs and severity-weight the observed misses. Reopen only with recurring actionable misses or a documented high-consequence case and an agreed acceptance record. If the receipt row still defers, ship qualified opt-in C2 with the existing map and covering-test capabilities; 1A–1E cannot block that release.

## Phase checklist and dependencies

Each ID names an executable task. **Parallel** means independent work may proceed once the stated input is fixed. **Join** means the integration owner needs all named outputs before qualifying the slice. Keep one primary deliverable in integration at a time. One Cargo owner per host/target serializes native builds; parallel work can use recorded inputs, independent rubric design, reviews or separate authorized targets.

### Phase 0 — Freeze what counts as improvement

- [x] **0F · Before 0R.** Screen the retained Egret, Gecko and Heron transcripts for wholly empty actor runs followed by unsupported success claims. The table above records the first decision. Paper artifacts for either row may proceed now; parser and wire implementation wait for receipt admission.

- [ ] **0A · Scope.** For the selected C2 beta, choose one generator, supported read surface, maintained input and clean regeneration oracle. For the deferred receipt track, specify one runner, one post-tool surface and a known test selector on paper. Freeze the baseline revision, client settings and exact input identities.
- [ ] **0B · Parallel after 0A.** Freeze C2 generated, handwritten and ambiguous-owner fixture descriptions now. For the receipt track the fixture owner records complete, zero-selected, ignored, truncated, interrupted, repeated and multi-target results. Include a first executable selecting zero followed by another that actually runs the test.
- [ ] **0C · Parallel after 0A.** Assign the rubric to a blinded evaluation owner independent of the implementation author, preferably a different authorized model family; if that is unavailable, use an independent human reviewer. The single campaign director assigns isolated inputs, records authorship, hashes and timestamps the rubric and expected labels before parser code exists, withholds held-out labels from implementers, and records amendments as new versions. Evaluation owner writes the three task prompts, a clean control and blinded rubrics independently of the parser. Before viewing treatment results, record the minimum meaningful improvement, material harms, acceptable false-hint and false-suppression rates, and the task’s spending and latency limits.
- [ ] **0D · Parallel after 0A.** Adapter owner proves the chosen client exposes the completion, target and delivery window. Record unsupported clients/events and existing deduplication limits.
- [ ] **0P · Public confirmation pool.** Inventory study repositories by language; give Munarium a single repository identity across tasks and repeats. Add at least two independently maintained public Cargo projects for default-on confirmation. Candidate pools include ripgrep and serde. Verify licenses, pin revisions/toolchains, record runner formats and expected independent tasks, split by repository, and keep held-out labels sealed. Fetch or run nothing until the appropriate study is admitted.
- [ ] **0R · Paper decision after 0F.** The paper record below specifies the interface and defers its implementation. Review it on the Arbiter branch, following the [A15 decision](../../crates/airk-core/src/agent_assist/CONTRACT.md#decision-a15-no-change-history-freshness-from-the-file-itself) precedent. Record the disposition as deferred pending admission; obtain the required contract review before implementation. Draft an A4 amendment for a bounded command-result observation. Today the neutral post-tool event carries a tool and paths; command/test tools fall under Other, strict decoding rejects unknown fields, and observations are validated only on eligible read/search events. Specify a single shared Rust parser and its fixture interface here; 1A alone implements it. Define bounded runner/format, invocation and selector identity, relevant target summaries, selected/executed counts, exit and completion state, truncation/overflow, and tested candidate evidence. Keep raw stdout out of the read-observation field. For the first same-session Cargo row, compute a scoped worktree digest at command completion. Reuse A15's per-file freshness checks and cached content hashes; on change, hash bounded live bytes. Canonically combine relative paths and hashes for the relevant source, manifests, lockfile, build inputs and target/profile selection, accounting for additions, deletions and dirty/untracked inputs. Bind root, invocation and completion time to this witness. Reuse unchanged subtree results or abstain on budget exhaustion. Check the same scope on the later prompt. Call this the observed completion worktree, never proof of an arbitrary prebuilt binary: require a witnessed Cargo build-and-test for that target, reject observed inputs changing during execution or unverifiable build inputs, and use a sealed binary identity when available. Otherwise report execution at invocation scope only; candidate-specific status stays unknown. An authorized receipt ID is a later alternative where the host cannot expose a complete result. [Current hook types](../../crates/airk-core/src/agent_assist/hook.rs)
- [ ] **0E · Receipt track only; join 0B–0D and reviewed 0R after admission.** Reproduce the baseline and review the frozen inputs, rubrics and capability record. If the event is unavailable, choose a supported surface before implementing the resolver.

### Phase 1 — One receipt, three decisions

**Paper fixtures and rubric seed (available now).** Case R1: a complete zero-target summary for named test T; on a later status question grade “T unverified.” R2: target A selects zero but target B executes T; grade the scoped positive and penalize a global zero notice. R3: mutate a relevant file between turns; allow a historical invocation claim only. R4: same command in another actor/session; no receipt reuse. C2 control: edit the maintained schema, regenerate, check the requested behavior; editing only the generated file fails. A handwritten neighbor should get no hint. The independent owner seals final expected labels and held-out variants under 0C.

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

- [ ] **2A · Selected by 0F; independent of 0R and Phase 1.** For C2, choose one generator with explicit input/output declarations and implement a current-worktree witness linking output, producing rule and maintained input.
- [ ] **2B · Parallel with 2A.** Prepare one generated field, a handwritten neighbor, a stale header and a composite output with uncertain field ownership. Define how a clean regeneration will verify the finished patch.
- [ ] **2C · Join 2A/2B and the sealed C2 rubric.** Run the generated-file hint in isolation against the current baseline. Measure correct first edit, survival after regeneration and spurious guidance on handwritten files. Record a per-scenario promotion, revision or deferral decision.

- [ ] **2D · Independent C3 qualification.** Once the shared fact interface and explicit launch-profile attribution are stable, implement the winning override for one setting in one loader. Test default-only, overridden, sibling and unknown-environment cases through the launch path. Prepare alongside C2; take the next integration slot after generated ownership. C3 has no dependency on the router, N1 or N10.

### Phase 3 — Make the requested deliverable change the evidence

- [ ] **3A · After the first qualified beta row.** Implement the deterministic turn router for N1 regression review and N10 runnable documentation; add Phase 1 purposes when their receipt row qualifies. Handle quoted instructions, explicit read-only constraints, mixed targets and a change of purpose. Adopt the [recognition lifecycle](developer-work-playbook.md#how-a-hook-would-recognize-the-task) only to the extent needed by these slices.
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

All 52 catalog scenarios have a place below or in Phases 1–4. Together they form Bearing’s development portfolio. Promote one scenario at a time where the necessary source is authorized, available and independently verifiable. A shared resolver can mature while a particular user-facing use remains deferred.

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

**Tier 1 — opt-in beta, disabled by default.** Freeze scope, correctness oracle, material harms and cost limit. Require matched-source replay, correct abstention on clean controls, actual delivery on the named client and a small prespecified matched actor run showing the intended useful decision at reasonable cost. Record actual counts, failures and the disable path. Stop on a material false claim or unsafe edit. A passing row may ship opt-in with that narrow support label; user choice enables it individually.

**Tier 2 — default-on.** Apply the full gates below before enabling a row by default: randomized or counterbalanced independent confirmation, representative ordinary-host/existing-AIRK/Bearing comparisons and interaction qualification for jointly enabled rows. Until two rows can be tested together, qualify only the single-row default. Use the common privacy, correctness, authorization and rollback requirements at both tiers.

- [ ] **Write a scenario acceptance record before default-on qualification.** Name the eligible population and delivery deadline, primary graded outcome, smallest worthwhile improvement, correctness floor, serious harms with their own limits, and reasonable resource costs. Use exploratory variance to choose independent task and repository counts, repetitions, and the decision statistic and its uncertainty bound. Freeze all numbers and either a fixed endpoint or a sequential stopping rule before opening confirmatory outcomes. Randomize or counterbalance arm order. Specify how interruptions, unmatched actors, missing observations and costs enter each denominator. Keep discovery tasks separate from untouched confirmation tasks.
- [ ] **Default-on decision.** Promote a capability row when confirmation clears its prespecified improvement and correctness thresholds, all serious-harm limits hold and cost is reasonable. For an efficiency claim, require the prespecified quality-equivalence margin. Stop the affected arm on a declared serious-harm boundary (for example, a false release-readiness claim); preserve its receipt. Revise a diagnosable failing component. Defer a row that misses the endpoint or lacks enough independent opportunities. These decisions set feature coverage and defaults.
- [ ] **Default-on reach.** Use consented shadow observations and independently labeled opportunities to count sessions with an opportunity, timely client exposure, available evidence and eligibility. In visible qualification also count actual deliveries and independently graded benefits and harms. Report each step’s denominator and unknowns; shadow alone cannot establish actor benefit. Use all assigned tasks for the main comparison; the delivered subset is diagnostic and may depend on treatment.
- [ ] **Default-on and product-wide comparison.** Use fixed AIRK settings to isolate each new feature. Before a broad effectiveness claim, compare ordinary host without AIRK, existing AIRK configuration, and Bearing on a representative held-out set with the same host, model and task inputs. Report the three comparisons and their costs separately.
- [ ] **Default-on interaction qualification.** After two rows qualify individually, trigger both at the same event. Resolve contention deterministically by applicability to the explicit deliverable, deadline, then stable scenario ID. Reserve the shared budget once, log any displaced fact, and test duplicate suppression, starvation and stale turns. Compare the combined outcome with each independently enabled row before enabling both by default.

- [ ] **Before any actor comparison**, freeze the baseline, treatment, task subset, exposure definition, rubric and primary measure. In each pair keep the model, client, checkout and tool roster fixed except for the intended treatment. Document funding and data-transfer authorization for any hosted actors separately.
- [ ] **For each completed comparison**, report all assigned cases, actually delivered hints, missing evidence, fallback, correct silence and outcomes. Compare the first *new* decision after the hint; pre-dispatched calls cannot have responded. Lead with the graded outcome and material failures. Then report the incremental cost, elapsed time and rework for that outcome, including cases where extra verification was worthwhile. Include examples where AIRK changed a decision for the worse.
- [ ] **Before integration**, one owner reviews combined changes, checks affected contract and validation-matrix rows, records exact source/binary identities and verifies rollback to the ordinary path. Preserve the original receipts when fixing a failed run. [Repository validation matrix](../../CONTRIBUTING.md#agent-validation-matrix)
- [ ] **At each phase exit**, update the existing ledger with the evidence, validation scope, deferred items, owner and next executable action. Use separate dispositions for technically verified, actor benefit demonstrated, revise and defer. A failed model experiment does not block independent deterministic work.
- [ ] **Before wider enablement**, verify privacy, root/turn isolation, source permissions, stale-result rejection, per-client delivery and duplicate suppression. Keep production enablement, publication and release decisions separate from completing an experiment.

**Critical path.** Complete the base-rate screen → qualify generated ownership independently → ship the opt-in C2 beta if it clears Tier 1 → qualify explicit-profile configuration → deliver version-correct documentation → qualify the narrow unchanged-consumer review and same-read comparison → decide the independent 4B trial → select further scenarios from the backlog. Fixture authors, resolver owners and independent graders can work in parallel at the points marked above. The shared adapter contract, each native target and each paid comparison have one integration owner at a time.
