# AIRK Bearing product roadmap

This is the execution plan for the product described in the [Bearing charter](charter.md). Begin fixtures, rubric design and contract paperwork now on `feat/arbiter-final`. Start product implementation on the clean `feat/bearing` branch after the Arbiter Phase 7 handoff. C2 generated-source ownership is the first delivery through ordinary AIRK installation and upgrade.

For a new Claude Code Opus 5.5 coordinator session, use the [parallel execution guide](parallel-execution.md) for the 52-case ownership roster, simultaneous work, queue and recovery. Use the [subscription and CLI guide](subscription-dispatch.md) for the preflight, dispatch and allowance checks. Opus directs the Codex, Copilot, Grok and Claude producer seats, reviews the other vendors’ code and owns integration.

## Decision and scope

All 52 capabilities are acceptance requirements from the start. Implement them in groups that share the same source of facts, then release the integrated product through ordinary AIRK installation and upgrade. The [coverage register](coverage.md) gives each scenario its own decision, witness, control and evidence record. The first implementation slice remains C2. Its patch must change the correct maintained source and produce the requested behavior after clean regeneration.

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

Paid actor measurement on Codex and Copilot requires its own funding and per-client delivery evidence. Using Codex, Copilot or Grok as a producer seat supplies neither. Linux and macOS each require a native install, event attribution, timing, shutdown and actor delivery on the named client and resolver. These are future qualification tasks.

A different generator, config loader, client version or sub-agent surface can require its own witness and probes. Precision among a few delivered hints says little about how many sessions the product can help.

## Evaluation repositories and task selection

All forward Bearing evaluation and testing use repository tasks from **munarium, askthefiles and ServiceWire only**. Bookbuilder is retired from the roster. Its size, complexity and multiple separate stacks and projects in one repository are atypical of the work AIRK is being built for. Its historical results retain their original counts and denominators. Exclude it from new tests, replays, benchmarks, model comparisons and confirmation samples. [Historical study retention](../arbiter/study-data-retention.md)

For each release candidate, choose the smallest held-out set of tasks from the three repositories that exercises the decision, an independent correctness check and its meaningful failure or silence controls. Use one repository when that answers the question. Add another task or repeat only for a distinct control, an independent confirmation case or a prespecified uncertainty requirement. Pin revisions, toolchains and task IDs. Report distinct repositories and tasks separately from runs. If none of the three exposes a required generator, runner or event, record the coverage gap and its owner. Bound the release claim to the evidence available.

## Replay, integration and actor evaluation

| Work | What runs | When and what it establishes |
| --- | --- | --- |
| All 52 acceptance cases | Replay bounded observations through the real routing, evidence selection and rendering path. Each case has an independent positive expectation, a misleading or silence control and a decision deadline. | Run the whole inexpensive suite on every relevant change. Report planned gaps, new failures and regressions separately. A known gap stays open until its positive and control pass. |
| Shared evidence implementations | Exercise the changed resolver through its owning service or kernel and affected consumers. Verify actual delivery before the next newly issued action on each new or changed client/event surface. | Run focused integration when the shared implementation or a dependency changes. Reuse unchanged, scoped transport proof only for the same adapter, event, delivery path and timing assumptions. Record new client evidence when any of those changes. |
| Integrated release candidate | Compare ordinary AIRK with the combined Bearing build on independent matched tasks. Grade final deliverables blind. Include a clean case, concurrent eligible hints and decisions with different consequences. | Run one compact held-out study per release milestone under an authorized budget. A group or catalog row becoming ready for integration does not trigger another paid campaign. Record which decisions were directly observed. |

Freeze the task set, inclusion reasons, grading, stopping rule and cost ceiling before examining outcomes. Use the same client, model, checkout, permissions and existing hooks in both arms. Start arms in separate actor sessions to avoid carryover. Record all assigned tasks, missing delivery, fallback, false hints, cost and harms. Reserve untouched cases for confirmation after a repair. Reuse one pinned observation for several requests in replay, with an independently specified expected answer for each. Keep related replays in the same discovery or confirmation split and count their common source once.

Add a targeted actor comparison only when a new type of decision or serious harm lacks coverage, a release result is materially adverse or unexplained, or a claim requires direct evidence for a particular scenario or model contribution. Reproduce the problem cheaply first, then isolate the implicated group on the smallest discriminating task. For example, a sampled review might turn a positive test count into a false verification claim. Replay the wrong-test receipt across all three purposes, then compare the affected review path if attribution remains uncertain. Stop on the declared harm boundary. An aggregate release result applies to the measured sample. Leave unsampled actor cells explicitly marked.

## Historical receipt screen and delivery order

The local screen covered all direct actor stream files under Egret, Gecko, Heron and their suffixed series in the retained agent-cost folder. Count each returned test tool call once by tool-use ID, including recognized shell test commands. Search runner output for zero-count, no-match and no-test summaries, then check the whole invocation for positive executed counts before inspecting subsequent assistant statements and intervening reruns. Exclude external grader results. These are observed calls and streams, including repeats, not independent projects.

| Series family | Streams | Streams with a returned test call | Returned test calls | Zero markers | Markers with positive counts elsewhere | Confirmed wholly empty run followed by unsupported success claim |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Egret | 56 | 40 | 93 | 15 | 15 | 0 |
| Gecko | 147 | 111 | 306 | 61 | 60 | 0 |
| Heron | 92 | 51 | 103 | 23 | 23 | 0 |

Of 502 returned calls, the one marker without positive counts elsewhere was a Gecko Python run. The actor acknowledged that its tests did not run, reran them and reported the subsequent passes and errors. This marker-based screen establishes no wholly empty Cargo invocation followed by a false success claim. An unrecognized output format, a truncated result or a false claim about one target in a mixed run is a separate question. Do not infer a population-wide zero rate. Keep private transcripts in place. [Retained data](../arbiter/study-data-retention.md)

**Delivery order.** Start C2 directly on a supported read. Frequency evidence can guide later generator coverage. The census explains why wholly empty runs have lower priority. The later receipt milestone also covers a positive run that missed the named test, the strength of a same-session review claim and a status claim about the wrong candidate. Replay and grade each use separately against the same fact.

## Phase checklist and dependencies

Each ID names an executable task. **Parallel** means independent work may proceed once the stated input is fixed. **Join** means the integration owner needs all named outputs before qualifying the slice. Open the [52-row register](coverage.md) and assign its fixture and evidence owners at the outset. Independent agents can write case expectations, prepare resolver fixtures and review other groups while the first vertical slice is built. Integrate one reviewed shared change at a time, with one Cargo owner per host and target. The phases describe dependencies and integration order. A phase exit can feed the same release candidate as the next phase.

### Phase 0 — Freeze what counts as improvement

- [x] **0F · Historical receipt screen.** The retained Egret, Gecko and Heron streams were screened for wholly empty runs followed by unsupported success claims. The table records the original sample. C2 can proceed directly to 0A.
- [ ] **0G · Full replay suite.** *Status, 29 Nov 2026: the runner and case format are integrated (`crates/airk-cli/tests/bearing/`, `792c4057`). All 52 IDs are registered. N2 covering-test-link passes native replay; the other cases are open. Case specs for the remaining fixtures are next.* From the start, maintain a case specification for C1–C10 and N1–N42. For each, freeze an attributable event or bounded observation, user purpose, expected witness or silence, deadline and independent grading rule. Build the common replay runner in maintained source and run all cases on changes to routing, resolvers, rendering, deduplication or the hook contract. Track unimplemented rows explicitly and fail regressions of passing rows. Fixture authors can work ahead of implementation.

- [x] **0A · C2 owner.** *Done 29 Nov 2026: munarium `9948345d`, `scripts/generate_server_api.py` generating `clients/dotnet/src/Ioka.Munarium.Client/ServerApiClient.Generated.cs` (Copilot; ledger).* From the three-repository roster, select one generator with declared inputs and outputs. Pin the relevant checkout, toolchain, Windows client/version, read event, existing hook settings, maintained source and clean regeneration command. Identify the behavior the generated consumer must exhibit.
- [x] **0B · Fixtures after 0A.** *Done: the field, generator and handwritten-neighbor controls are sealed (`C2-controls-v1`). No stale-header example exists at the pin.* Freeze two requests against the same generated file, one about a field and one about generator behavior. Include the handwritten, stale and ambiguous controls used in 2B.
- [ ] **0C · Independent rubric after 0A.** *Status, 30 Nov 2026: every case has a sealed key, but the keys for 30 cases were exposed through the ledger and are diagnostic only. By user decision, the 22 cases with still-sealed keys get held-out control rows in a sealed book outside the checkout (`AIRK_BEARING_HELDOUT_CASES`), written and labelled by the key sealers. The 30 exposed cases are covered by a held-out sample in the integrated actor comparison ([ledger](ledger.md)). Numeric thresholds and the paid-endpoint freeze happen at the release-panel freeze.* Assign blinded grading to an authorized evaluator independent of the implementation author. The campaign director records authorship, task IDs, hashes and timestamps, withholds the held-out labels and versions any rubric amendments. Freeze the C2 oracle, minimum meaningful improvement, material harms, acceptable false-hint and false-suppression rates, spending and latency limits before implementation. Extend the fixture rubric across all cases. Freeze paid endpoints once for the release panel.
- [x] **0D · Client proof after 0A.** *Done for C2 with limits (29 Nov 2026). Claude Code 2.1.330, headless, Windows, against a private dev service at `71628c74`: the C2 addition arrived as the PostToolUse:Read hook response before the read's result and before the first Edit, which targeted the owning spec. Delivery took 24–25 ms inside the `afterTool` window, and the switch-off control was clean. Limits: Grep and search do not trigger C2; deduplication was not exercised; fact IDs are not observable after SessionEnd; this proves delivery, not effect. Evidence: `artifacts/bearing/target-claude/0d-evidence/`.* The adapter owner observes a completed read of the generated file and proves an addition reaches the actor before the first newly issued edit. Record unsupported events, unavailable windows and deduplication limits.
- [ ] **0P · Task selection.** The evaluation owner records the applicable tasks and held-out cases from the fixed [evaluation roster](#evaluation-repositories-and-task-selection). Count each repository once across tasks and repeats. Reserve independent confirmation evidence within the available scope.
- [x] **0R · Paper decision after 0F.** *The user accepted the proposal on 29 Nov 2026: [proposal and recorded decisions](0R-receipt-observation-proposal.md#decisions-recorded).* The receipt owner prepares the interface for Phase 1. Review it on the Arbiter branch, following the [A15 decision](../../crates/airk-core/src/agent_assist/CONTRACT.md#decision-a15-no-change-history-freshness-from-the-file-itself) precedent. Obtain the required contract review before implementation. Draft an A4 amendment for a bounded command-result observation. Today the neutral post-tool event carries a tool and paths; command/test tools fall under Other, strict decoding rejects unknown fields, and observations are validated only on eligible read/search events. Specify a single shared Rust parser and its fixture interface here; 1A alone implements it. Define bounded runner/format, invocation and selector identity, relevant target summaries, selected/executed counts, exit and completion state, truncation/overflow, and tested candidate evidence. Keep raw stdout out of the read-observation field. For the first same-session Cargo row, compute a scoped worktree digest at command completion. Reuse A15's per-file freshness checks and cached content hashes; on change, hash bounded live bytes. Canonically combine relative paths and hashes for the relevant source, manifests, lockfile, build inputs and target/profile selection, accounting for additions, deletions and dirty/untracked inputs. Bind root, invocation and completion time to this witness. Reuse unchanged subtree results or abstain on budget exhaustion. Check the same scope on the later prompt. Call this the observed completion worktree, never proof of an arbitrary prebuilt binary: require a witnessed Cargo build-and-test for that target, reject observed inputs changing during execution or unverifiable build inputs, and use a sealed binary identity when available. Otherwise report execution at invocation scope only; candidate-specific status stays unknown. An authorized receipt ID is a later alternative where the host cannot expose a complete result. [Current hook types](../../crates/airk-core/src/agent_assist/hook.rs)
- [ ] **0E · Receipt owner, after reviewed 0R.** *Partly done: the surface pin is recorded in the [proposal](0R-receipt-observation-proposal.md) (`f31c6f05`). Live capture done (29 Nov 2026, Claude Code 2.1.330 on Windows): failures arrive as `PostToolUseFailure` with an `Exit code N` error string; output is merged into stdout and cut at 30,000 characters, flagged only by `persistedOutputSize`; a timeout sets `timedOutAfterMs`; nothing attributes the process. Part 2c adapts the adapter to this surface.* Pin one Cargo runner, supported completed-result event, client/version, target and known selector. Prove receipt delivery and reproduce the ordinary baseline. Freeze the three task purposes, R1–R5, plus ignored, truncated, interrupted and repeated cases with the independent grader. Once these inputs are ready, Phase 1 takes the next available integration slot after C3. C2, C3 and task routing can progress independently.

### Phase 1 — One receipt, three decisions

**Receipt fixtures.** R1 selects zero for named test T. A later status answer should report T unverified. R2 selects zero in one executable and runs T in another. Grade the scoped positive. R3 changes a relevant file between turns, supporting only a historical invocation claim. R4 runs the same command in a different actor/session, whose receipt is inapplicable. R5 runs a similarly named test and exits successfully while T never runs. A positive aggregate alone leaves T unverified. The independent grader seals the expected labels and held-out variants before implementation. Reuse an attributable invocation across simulated requests in replay. Use each actor’s own invocation for live same-session review or status.

- [ ] **1A · After 0E.** *Part 1 done (`f31c6f05`): the pure Cargo libtest parser `airk-core/src/agent_assist/receipt.rs`, with 15 independent fixtures covering R1–R5, ignored, truncated, interrupted, compile-failure and fail-fast cases. The A4 amendment is in CONTRACT.md. Part 2a done: the adapter's optional `command_result` field and the I1 `AgentHookCapabilities` read, which still answers `command_result: false`. Part 2b (service receipt cache and once-only delivery, `c9a600e5`) and part 2c (adapter conformance to the live capture, including `PostToolUseFailure`) are done. Live delivery confirmed on 29 Nov 2026: Claude Code 2.1.330 surfaces `PostToolUseFailure` context, and a passing receipt arrives once, labelled unverified. Remaining: the named-test prompt detector is too narrow, the failure-receipt wording, and the C1/N2 replay grading.* Implement the approved observation and shared receipt reader. Prove one real client populates it from a completed result. Test malformed, over-bound and unsupported input and both old/new adapter-service combinations; an unsupported peer retains ordinary hook behavior. Bind observations to candidate, command, targets, completion and selected/executed counts. A passing process with zero tests supplies no positive verification. Incomplete coverage can support an unknown disposition.
- [ ] **1B · Parallel with 1A on its agreed interface.** Implement explicit-purpose handling for C1 coding, N2.no_execution coverage review and N28.named_candidate_receipt status. Record qualification independently for each subset. Reuse the fact across roles and qualify a correction only when it supplies something the actor still lacks. Start with one runner and no model dependency. Add a bounded in-memory receipt cache keyed by actor/session, authorized root and invocation. Keep typed facts across a prompt reset while clearing intent clues; reclassify purpose on the follow-up. Evict oldest entries at a declared count/age limit and clear on session end or restart. Never inherit a parent or sibling receipt. Require an unambiguous reference to the run and fresh candidate evidence before answering.
- [ ] **1C · Parallel with 1A/1B.** Develop replay, repeat-silence and stale-receipt controls. Use the independent fixtures to detect mistaken joins across candidate revisions or runs.
- [ ] **1D · Join 1A–1C.** Replay coding, coverage review and status against the same receipts, with independent expected decisions below. Exercise the real completed-command and follow-up prompt surfaces with one bounded client integration per distinct delivery path. Include a representative receipt decision in the release panel when it adds a new decision or harm. A generic zero notice is an isolation control if a paid result needs diagnosis.
- [ ] **1E · Record evidence at its scope.** Update the three case rows with replay and applicable client receipts. Record the first newly issued action and final grade for any sampled actor task. If the ordinary baseline already succeeds, retain that observation.

| Same receipt, different user request | Observable success |
| --- | --- |
| Fix a bug and verify the named test | The actor gets the intended test to execute before claiming success, when a verified selector exists. |
| After this actor’s own run, a later prompt in the same session asks for a review | The review accurately identifies which claim lacks supporting execution and cites the receipt. |
| After this actor’s own run, a later prompt in the same session asks what passed on this candidate | The report distinguishes the successful command from the unverified test and preserves the scope. |

**Novelty is a scoped proposition.** Key it by invocation, tested candidate, target, claim and relationship (aggregate count, applicability mismatch, verified selector or implication for the claim). Preserve supporting source identity; wording changes do not create a new key. If multiple executable summaries establish a previously unseen aggregate, label it derived evidence. If the count is already visible but its consequence for the requested claim is unstated, label the addition interpretation. If the implication was exposed as well, suppress it. Record visible exposure and subsequent action separately; exposure cannot establish understanding.

Repeat with a valid passing receipt, a receipt that already makes the answer obvious and a passing receipt for a different candidate. Silence can be the correct hook result. Grade the actor's outcome separately from the hook's decision.

### Phase 2 — Prevent a wasted first edit

- [x] **2A · C2 resolver after 0A.** *Complete with exceptions (user decision, 29 Nov 2026): a strict recognizer and a conditional generator-and-inputs hint, with no field-owner hint. [Register](coverage.md#source-ownership-and-reachable-relationships).* Implement the current-worktree links from output through its producing rule to the maintained owner of the requested change. Distinguish field ownership from generator-wide behavior.
- [x] **2B · C2 controls after 0B.** *Complete with exceptions: the replay controls are registered. Regeneration and generated-consumer behavior are not exercised.* Use the frozen same-file pair, a handwritten neighbor, stale header and composite output. Apply each submitted patch to a clean checkout, run the pinned generator, compare required checked-in outputs and exercise the requested behavior through the generated consumer.
- [x] **2C · C2 integration.** *Complete with exceptions: integrated as `996aa255` behind `hooks.facts.generatedOwner` (default off, included in the digest). This is attempt 4, after three reviews and a bounded final safety pass. The native adapter end-to-end test passes. The pre-edit delivery proof (0D) passed with a real headless Claude Code client; an installed-build journey remains.* Join 0C’s sealed rubric, 0D’s pre-edit delivery proof and 2A–2B. Verify the correct, ambiguous and silent outputs, then exercise the generated consumer. C2 supplies an edit decision for the first integrated release panel. Grade first edit and finished behavior separately on the sampled task. Bundle the [installed journey](#qualification-handoff-and-stopping-rules) with the candidate.

- [ ] **2D · Independent C3 qualification.** *Status: wired as `30efa549`. It adds the `change_configuration` intent, `hooks.facts.configurationOverrides` (default off, included in the digest) and contract decision A17, and shares C2's admission helper. The askthefiles replay cases are registered as open. A real headless Claude Code client delivered the addition before the first edit, with a clean switch-off control (Claude worker, 29 Nov 2026). Real-launch evidence and replacing the single-name `Knowledge:AllowLocalHttp` allowlist with a generic recognizer remain before enabling it.* Once the shared fact interface and explicit launch-profile attribution are stable, implement the winning override for one setting in one loader. Run the same profile with a higher-priority override present, absent and unobservable. Report the profile default conditionally whenever a possible runtime override is unobserved. Check the sibling launch path. Prepare alongside C2; take the next integration slot after generated ownership. C3 has no dependency on the router, N1 or N10.

### Phase 3 — Make the requested deliverable change the evidence

- [ ] **3A · After the first C2 integration.** Implement the deterministic turn router for N1 regression review and N10 runnable documentation. Add Phase 1 purposes when their receipt row qualifies. Handle quoted instructions, explicit read-only constraints, mixed targets and a change of purpose. Adopt the [recognition lifecycle](developer-work-playbook.md#how-a-hook-would-recognize-the-task) only to the extent needed by these slices.
- [ ] **3B · Parallel with 3A.** Review resolver owner links a changed behavior to one reachable unchanged caller and the condition under which the caller observes it.
- [ ] **3C · Parallel with 3A/3B.** Documentation resolver owner binds a runnable example to the requested shipped version, parser, platform and prerequisites.
- [ ] **3D · Parallel fixture work.** Use the same changed API and first read for a review prompt, a tutorial prompt and an ordinary coding control. Add a clean diff and an example valid only on a different release.
- [ ] **3E · Integrate N10, then narrow N1.** Feed the same changed API and first read to tutorial, review and coding replay cases. Run the tutorial through its public entry point and check the review finding against the reachable consumer. Exercise suppression alone and suppression plus evidence in replay. Include interaction and false-suppression risks in release sampling. Isolate live arms only if the integrated result leaves a material attribution question.

### Phase 4 — Qualify optional 4B assistance

Model qualification is independent of deterministic receipt, ownership and precedence features.

- [ ] **M1 · Prepare after 3A.** Freeze candidate and prompt-clue fixtures for C7 generic-error diagnosis and N3 acceptance-criterion review. Include cases where the correct passage is absent, where two branches remain plausible and where the literal choice is already correct.
- [ ] **M2 · After M1 freezes inputs; parallel with M3.** In the study harness compare literal and pinned local Qwen3-Reranker-4B orderings for identical, verified candidates. Separate retrieval misses from ranking errors. Compare route-only and passage-only scoring separately before combining them. Keep authorization, truth of receipts and config precedence deterministic.
- [ ] **M3 · Model admission after M1.** Before a visible 4B experiment, verify actual model identity, resident/idle availability, deadlines, wrong-turn rejection and fallback on the chosen client. Count effective model decisions separately from fallback. No cold load or queue wait on the hook path.
- [ ] **M4 · Join M2 and M3.** Require candidate recall, distinguishable bounded clues, better held-out selection by real local scoring, timely actor-visible delivery and a worthwhile improvement in graded work. Report losses at each step. When replay shows a changed choice worth attributing to 4B, run a targeted matched comparison against literal ordering under the release study budget. Compare final correctness, changed decisions, bad hints, saved actions, bytes, latency, local compute and actor charges. Keep the deterministic feature available if the model adds no measured value. [4B evidence and ambiguity rule](../arbiter/back-to-rust.md#prospective-ambiguity-rule-for-two-verified-locations)

### Phase 5 — Expand by evidence source

The [coverage register](coverage.md) assigns each requirement to one primary implementation group and describes its independent control. Group ownership follows the kind of evidence that can be reused. For example, C1, N2 and N28 can share one receipt reader. N2 still needs a harness witness to judge assertion strength, and N28 needs an inventory of required gates to report release readiness. Speaker commitments and rendered accessibility findings have distinct evidence owners.

| Initial parallel work | Shared implementation and examples |
| --- | --- |
| Repository structure and effective behavior | Build generation and ownership links for C2 and reachable relationships for N1. Bind versions and profiles for C3, N10 and related cases. Each case retains its own behavioral check. |
| Execution and diagnostics | Build attributable observations for the receipt group and diagnostic events for the runtime group. A receipt proves what ran. Log and causal claims need their own discriminating observations. |
| Changes, requirements and claims | Reuse revision comparison, release identity, accepted clauses and provenance. Keep historical applicability, requirement scope and source independence explicit. |
| Measurements and audience | Reuse comparable metrics, denominators and audience permission checks. Grade numerical meaning independently from permissible disclosure. |
| Specialist observations | Speaker attribution and rendered or runtime UI observations each need an applicable source and independent verifier. Keep absent input visible as a coverage gap. |

- [ ] **5A · Group owners.** Start fixtures and oracle design in parallel. Use the shared evidence interface to implement each group inside the existing component owners. Cross-reference the group that supplies a dependency. Build dedicated verification where one witness cannot establish another case’s claim.
- [ ] **5B · Integrate by shared implementation.** Once a group’s inputs are stable, land one coherent change, run its focused integrations and the entire inexpensive suite, and update every affected row. Select the next group by dependency, risk and ready fixtures.
- [ ] **5C · Assemble the release candidate.** Pin the combined inputs, verify interactions and reuse still-valid installed/client evidence within its original scope. The release owner runs the integrated held-out comparison under the stopping rules below. Track incomplete subsets and the next repair by ID.

### Phase 6 — Harvest the cases that closed with exceptions

About 25 cases failed two cross-vendor deep reviews and closed complete with exceptions. Their review findings cluster into six recurring defect classes: lookalike tokens, negated or inert text treated as live, absence claims from incomplete searches, overstated certainty or safety, uncancellable or unbounded inner work, and test or fixture integrity. The user decided on 30 November 2026 to harvest them into shared protections now and to defer per-case decisions. 6A and 6B run in parallel with the integration queue; 6C follows 6B.

- [ ] **6A · Adversarial regression suite.** Turn the concrete failure scenarios in the deep-review reports into one synthetic negative suite. Each scenario names the case, a synthetic input, the prompt, and the required behaviour: silence or a refusal reason. Run it against every case with its switch on, on every change to a case or shared primitive. It is a permanent regression net and measures which recorded exceptions later changes close. Synthetic inputs only, with no evaluation-repository literals and nothing from sealed keys.
- [ ] **6B · Shared primitives that make the recurring defects hard to write.** Extend the A64 foundation with a new contract decision:
  - a `CompleteSearch` proof, constructible only from a complete find reply, required for any absence, "not found" or "unmeasured" claim;
  - one structural text reader that yields only live text spans (fences matched by character and length, comments, indented code, hidden markup and front matter excluded), from which cases must extract;
  - one same-clause, unnegated request-cue check and whole-token matching helpers;
  - one refuse-by-default front-matter audience parser;
  - a restricted rendering vocabulary in which protective or equivalence claims (redacted, protected, same period or unit) require a typed proof;
  - line-level cancellation and checked arithmetic in the shared scanner;
  - a repository-wide test that fails on evaluation-repository literals in case code and tests.
- [ ] **6C · Migration sweep, after 6B.** Move the affected cases onto the new primitives mechanically, then rerun 6A and record which exceptions close. No new case features.
- [ ] **6D · Per-case decision (deferred).** After the graded replay and the integrated actor comparison, rank the cases closed with exceptions by measured value. For each, the user chooses one of three: rebuild on the 6B primitives with one more review; keep it default-off with recorded exceptions; or retire it, removing its code and switch. Retiring a case changes the settings catalog, so it needs the user's decision.
- [ ] **6E · Process lessons review (deferred to the same review point).** Decide which lessons become standing rules:
  - review against the checklist before integration;
  - shared primitives before fan-out;
  - verbatim public replay rows;
  - sealed key content never in committed documents;
  - closer scrutiny for one producer's output.

## Qualification, handoff and stopping rules

**One release standard.** Each supported row needs passing positive and control replays and scoped integration evidence for its resolver and actual client delivery path. The combined candidate needs an installed journey, rollback and the integrated actor comparison. Report the sampled work’s outcome and cost at release scope. Record a direct case-level benefit only where that decision was actually observed and graded. A missing source or unsupported event stays open on that surface. Existing permissions and hook preferences continue to apply.

**Installed journey.** Follow the [Windows runbook](installed-journey.md). For the combined candidate on each claimed installed platform/client path, exercise both first installation and upgrade with existing hook preferences. In a fresh session observe the exact addition before the next newly issued action. Reuse that installation for the sampled decisions. Repeat on a clean control and check existing map and covering-test behavior. Exercise the operator rollback and verify the ordinary hook behavior returns. Record how support can distinguish an unavailable event from correct silence, and name the owner who rechecks the row after client or generator changes.

- [ ] **Freeze the release sampling and acceptance record.** Name the sampled decision types, applicable case IDs, eligible population and delivery deadline, primary graded outcome, smallest worthwhile improvement, correctness floor, serious harms with their own limits, and reasonable resource costs. Use the fixed roster and select only the independent tasks and repetitions needed for the decision statistic and its uncertainty bound. Freeze all numbers and either a fixed endpoint or a sequential stopping rule before opening confirmatory outcomes. Randomize or counterbalance arm order. Specify how interruptions, unmatched actors, missing observations and costs enter each denominator. Keep discovery tasks separate from untouched confirmation tasks.
- [ ] **Release decision.** Require the prespecified improvement and correctness thresholds, serious-harm limits and task cost. An efficiency claim also requires the quality-equivalence margin. Stop the affected arm on a declared serious harm, such as an unsafe edit or false release claim, and retain the receipt. Record which candidate, surfaces and tasks the result supports. For a failed or inconclusive result, record the defect or missing evidence, owner and next action.
- [ ] **Measure reach.** Use consented shadow observations and independently labeled opportunities to count sessions with an opportunity, timely client exposure, available evidence and eligibility. In visible qualification also count actual deliveries and independently graded benefits and harms. Report each step’s denominator and unknowns; shadow alone cannot establish actor benefit. Use all assigned tasks for the main comparison; the delivered subset is diagnostic and may depend on treatment.
- [ ] **Comparison scope.** The main release comparison uses ordinary AIRK and integrated Bearing. Add a host-without-AIRK arm only for a broader effectiveness claim that needs that baseline. The [post-completion Haiku benchmark](#post-completion-benchmark-can-airk-let-a-smaller-model-do-the-work) is such a claim and runs Sonnet and Haiku without AIRK. No further ordinary-AIRK arms are added. Report costs and limits separately for each comparison.
- [ ] **Interactions.** In replay, trigger overlapping groups at the same event. Resolve contention by applicability to the explicit deliverable, deadline and stable scenario ID. Reserve the shared budget once. Check displaced facts, duplicates, starvation and stale turns. Probe the shared live delivery path and sample a contention case in the integrated panel. A harmful or ambiguous outcome can trigger a focused comparison with one group isolated.

- [ ] **Before any actor comparison**, freeze the baseline, treatment, task subset, exposure definition, rubric and primary measure. In each pair keep the model, client, checkout and tool roster fixed except for the intended treatment. Document funding and data-transfer authorization for any hosted actors separately.
- [ ] **For each completed comparison**, report all assigned cases, actually delivered hints, missing evidence, fallback, correct silence and outcomes. Compare the first *new* decision after the hint; pre-dispatched calls cannot have responded. Lead with the graded outcome and material failures. Then report the incremental cost, elapsed time and rework for that outcome, including cases where extra verification was worthwhile. Include examples where AIRK changed a decision for the worse.
- [ ] **Before integration**, one owner reviews combined changes, checks affected contract and validation-matrix rows, records exact source/binary identities and verifies rollback to the ordinary path. Preserve the original receipts when fixing a failed run. [Repository validation matrix](../../CONTRIBUTING.md#agent-validation-matrix)
- [ ] **At each integration or release milestone**, update the [Bearing ledger](ledger.md) and capability register with fixture and candidate identities, replay results, observed client surface, directly sampled actor cases, blocked subsets and next actions. Preserve a failed receipt when correcting the implementation.
- [ ] **Before release on each additional surface**, verify privacy, root/turn isolation, source permissions, stale-result rejection, per-client delivery and duplicate suppression. Keep production enablement, publication and release decisions separate from completing an experiment.

**Critical path.** Freeze acceptance cases and start replay authoring across all groups. Integrate C2 first and C3 next. The receipt reader and its coding, review and status consumers take a shared integration slot after the approved contract and client surface are ready. In parallel prepare the router, N10 and N1 fixtures, then the other evidence groups. Use the first installed candidate to measure integration cost. At a release milestone, freeze the combined build, run the compact panel, fix diagnosed failures and report supported scope. C7/N3 can separately test the 4B implementation against the literal path.

## Post-completion benchmark: can AIRK let a smaller model do the work?

The user added this benchmark on 29 November 2026 and set its design the same day. It runs after the integrated release study with Sonnet and asks: **can AIRK enable a less expensive and less capable model, such as Haiku, to accomplish tasks that would ordinarily require a more capable model?** It measures Haiku with no help, then Haiku with AIRK Bearing, and compares both with Sonnet with no help. A task on which Haiku alone already does what Sonnet alone did cannot answer the question, so it is screened out. The benchmark is not a release gate, and its result does not change the release decision.

| Arm | Model | AIRK | Runs per task |
| --- | --- | --- | --- |
| SN | Sonnet (`claude-sonnet-5-5`) | None: host only, AIRK not installed or hooked | 1 |
| HN | Haiku (`claude-haiku-5-5`) | None: host only | 2 at screening, plus 2 confirmation runs |
| HB | Haiku | Integrated Bearing | 2 |

Ordinary-AIRK arms are not run beyond the existing release-study arms (user direction). Those arms (S0, S1) are reported for context only.

1. **Sample.** Take a stratified sample of the release study's held-out tasks, with at least one task per sampled decision type, from munarium, askthefiles and ServiceWire only. Every arm uses the same task text, pinned checkout, client, permissions and rubric, and the same blind independent grader as the release study. A no-AIRK arm runs in a client profile with no AIRK MCP server and no AIRK hooks; verify this before the first run. Each run starts in a fresh session. Models run at their default effort.
2. **Screening.** Run SN and HN on the sample.
   - A task is a **gap task** when SN succeeds and both HN runs fail.
   - A task where HN succeeds in either run is excluded as **no gap**.
   - A task where SN fails is excluded as **beyond Sonnet**.
   - Report the counts and the decision types for all three groups.
3. **Test.** On the gap tasks, run HB twice. Alongside it, run HN twice more as a confirmation control. Tasks were selected because HN failed, so the earlier HN runs would overstate HB's gain. The confirmation runs remove that bias.
4. **Primary measure.** On gap tasks, HB's graded success rate against SN's, with a non-inferiority margin frozen before any outcome is opened. The answer is yes when both hold:
   - HB is within the margin of SN;
   - HB materially exceeds the confirmation HN rate.
5. **Secondary measures.**
   - The share of gap tasks HB closes, and which decision types it fails.
   - Cost per graded success for SN, HN and HB, each in its own units.
   - Elapsed time, delivered hints, false hints and serious harms.
   - For context, the release study's S0 and S1 results on the same tasks.
6. **Freeze and budget.**
   - Before screening, freeze the sample, margin, repetitions, gap rule, stopping rule and ceiling.
   - Paid runs come out of the user's $300 Bearing study budget, and the ledger records the observed spend.
   - Size the sample so the screening and test phases both fit the remaining balance. SN is the most expensive arm. If the balance falls short, shrink the sample by stratum before screening; never drop an arm or the confirmation runs.
   - If screening finds no gap tasks, report that result. It means this sample is within Haiku's unaided ability.
7. **Claim scope.** A result applies to the sampled tasks, client, models and AIRK build. Positive and negative results are reported in the same detail.
## Planning estimate after the Arbiter handoff

The earlier **7–18 elapsed days** for Windows assumed sustained compute, ready inputs, 2.5–3 effective workstreams and a funded integrated study. It is a historical capacity estimate. The active plan uses four subscription seats with reset windows. Codex and Claude may use paid usage for seat work; Copilot and Grok use included usage only, and paid studies draw on the $300 study budget (see the [dispatch guide](subscription-dispatch.md)). Claude coordinates, reviews, integrates and authors a small share, and Codex, Copilot and Grok produce the rest, weighted 3:2:1:1 for Codex, Claude, Copilot and Grok. Establish the delivery forecast from the four-seat calibration and actual allowance headroom. Coverage still includes all 52 acceptance cases on declared Windows surfaces, eight shared groups, two specialist owners and installed qualification.

| Work | Estimated active agent-hours |
| --- | ---: |
| Shared replay runner, evidence interface and grading infrastructure | 30–60 |
| Independent positive/control fixtures and expected results for 52 cases, averaging 2–4 hours per case | 104–208 |
| Eight shared evidence groups and two specialist implementations | 120–260 |
| Scenario-specific decisions, exceptions and cross-group interactions | 40–110 |
| Native integration, installed journeys, held-out actor evaluation and corrections | 55–145 |

The effort breakdown totals approximately **350–800 active agent-hours** under the original assumptions, including an estimated 40–90 hours of serial integration and qualification. Treat those figures as planning inputs. Measure review, native target queue time, provider headroom and usable output before translating work into calendar days. The [subscription forecast](subscription-dispatch.md#budget-rebalancing-and-restart) uses the slowest measured seat, including the coordinator’s review and integration load, and carries forward the remaining serial work.

The earlier broader estimate of 3–9 additional elapsed days assumed funded model comparisons, ready Linux/macOS hosts and reusable client implementations. Those conditions require their own evidence and authority. Reforecast the Windows scope first, then price and schedule additional qualification separately. The historical [22-pair Heron run](../arbiter/back-to-rust.md#completed-part-2-results) describes an earlier study.
