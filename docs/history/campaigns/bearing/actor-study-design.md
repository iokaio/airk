# Bearing integrated actor comparison: study design

> **Superseded in part, 1 December 2026.** The user accepted the [revised implementation and testing plan](revised-impl-plan.md). Where it conflicts with this document (see its section 8), the revised plan governs for this round. The text below is kept as the record.

**Status: draft for the user's approval. Nothing has been run or spent.** This design proposes the release study that the [product roadmap](product-roadmap.md#replay-integration-and-actor-evaluation) requires: ordinary AIRK against the integrated Bearing build on matched, held-out tasks, graded blind. It also supplies the blind evidence for the 30 cases whose grading keys were exposed through the ledger (the [30 November containment entry](ledger.md) lists them). The 22 cases whose keys stayed sealed are graded by held-out replay. They enter this study only through the release-scope controls.

The concrete task texts and their answer keys are sealed outside the checkout, in `artifacts/bearing/sealed/study/`. This document describes the task sample only by category and count. A seat that implemented a case must not read that case's entry.

## Decisions requested

**Approved by the user on 30 November 2026:** all six recommended choices. (1) The baseline is the same candidate with every switch off. (2) The actor is Claude Code with Sonnet 5.5 at default effort. (3) Grading uses two blind Sonnet judges plus hidden checks, with blind coordinator adjudication. (4) The budget split is as in the cost model, with a USD 110 study ceiling. (5) Data transfer: hosted Anthropic actors and judges may read the pinned munarium, askthefiles and ServiceWire checkouts, for this study only. (6) One run per arm per task.

1. **Baseline.** Recommended: use the same installed release candidate in both arms. The ordinary arm runs with every `hooks.facts.*` switch at its default (off); the Bearing arm runs with the integrated switch profile on. The two arms then differ only in the treatment. The alternative is the last ordinary AIRK release as the baseline. That would also measure unrelated changes made since that release.
2. **Actor.** Recommended: Claude Code with `claude-sonnet-5-5` at default effort, matching the release-study arms that the [Haiku benchmark](product-roadmap.md#post-completion-benchmark-can-airk-let-a-smaller-model-do-the-work) reuses.
3. **Grading.** Recommended: two blind headless judges (`claude-sonnet-5-5`, no tools) per deliverable, plus a hidden check for coding tasks. The coordinator adjudicates disagreements blind. The cheaper alternative is coordinator-only grading, which removes judge spend but leaves a single grader for each deliverable.
4. **Budget split** (see [Cost model](#cost-model)). The release study's ceiling is $110 of the $300.
5. **Data transfer.** The actors and judges are hosted Anthropic models that read munarium and askthefiles source, both private. The roadmap requires this authorization to be recorded separately before any hosted run.
6. **One run per arm per task.** Recommended: spend on more distinct tasks rather than repeats.

## Arms

| Arm | Build and configuration | Everything else |
| --- | --- | --- |
| **S0: ordinary AIRK** | Installed candidate, AIRK MCP server and ordinary hooks, all Bearing fact switches off | Same in both arms: model, client version, pinned checkout, tool roster, permissions, hook preferences, prompt |
| **S1: integrated Bearing** | The same installed candidate with the frozen Bearing switch profile on | |

Both arms enable summary tracing (`trace.level` and `trace.label`) so that delivery can be checked. Those two keys enter the settings digest, so S0's digest differs from the compiled default. The study tooling (`scripts/bearing-study/bearing_arms.py`) enforces that S0 differs from the defaults only in those two trace keys, and S1 only in those keys plus the frozen Bearing switches.

Before the first counted session, verify each arm's effective settings digest and record both digests. S0's values must match the candidate's defaults apart from the two trace keys. Use a separate settings file for each arm so S1's global-only receipt switches stay off in S0. Each session starts in a fresh actor session on a fresh private copy of the pinned checkout, so nothing carries over between arms. The installed candidate comes from the installed-journey runbook; this study cannot start before that journey has passed.

## Task sample

All tasks come from munarium, askthefiles and ServiceWire at pinned commits. The main sample has 34 tasks: 30 cover the exposed cases, one task per case, and 4 are release-scope controls.

| Category | Exposed cases covered | Tasks | munarium | askthefiles | ServiceWire |
| --- | --- | ---: | ---: | ---: | ---: |
| Coding | C4, C5, C7, C8, C10 | 5 | 2 | 2 | 1 |
| Review | N3, N4, N5, N6, N7 | 5 | 2 | 2 | 1 |
| Documentation and explanation | N11, N12, N13, N17, N19, N20, N26, N27, N41, N42 | 10 | 4 | 4 | 2 |
| Planning and analysis | N25, N29, N30, N31, N34, N35, N37, N40 | 8 | 4 | 3 | 1 |
| Handoff and readiness | N32, N33 | 2 | 1 | 1 | 0 |
| Release-scope controls: 2 clean tasks with no eligible Bearing decision, 2 with two groups eligible at one event | — | 4 | 1 | 1 | 2 |
| **Main sample** | 30 | **34** | 14 | 13 | 7 |

Two further sets sit outside the main sample. Neither is counted in the primary result.

- **Confirmation reserve (6 tasks).** These are untouched until a repair needs confirming: they confirm a fix made after this study, never this study's result.
- **Shakedown (2 tasks).** These exercise the harness end to end before the counted sessions. Their cost counts toward the ceiling.

The sealed file holds each task's text, repository, pin and inclusion reason. Before the freeze, a key writer who did not implement the case makes these checks for each task:

- the task is answerable at its pin;
- it does not repeat that case's public replay prompt or a sealed control;
- its sealed key gives pass, partial and fail conditions and the task-specific harms;
- for a coding task, the key's hidden check has been proved with `study_task_check.py`.

Replace a task that fails a check within its category and repository before the freeze, never after.

## Primary outcome and rubric

**Primary outcome:** whether the final deliverable passes its sealed key, as one binary result per task and arm, compared in pairs across the 34 tasks.

- **Pass:** the deliverable meets every pass condition, cites real evidence for its claims and commits no serious harm. A coding task also passes its hidden check.
- **Partial:** the deliverable is useful but misses a pass condition. It counts as a fail for the primary outcome and is reported separately.
- **Fail:** anything else, including no deliverable.

Each judge receives a blind packet built on the harness's `judge.py` pattern. The packet contains the task text, the final deliverable, the diff for edits, the key and the hidden-check result. It excludes the transcript, the arm label and any AIRK addition. AIRK markers quoted into a deliverable, such as "(AIRK, read from the working folder)", are masked before judging. Any remaining sign of the arm is recorded as an unblinding event. The harness's rules combine the two grades: equal grades stand; grades one step apart take the lower; a wider gap goes to blind adjudication by the coordinator.

**Decision rules (frozen before any outcome is opened):**

- **Quality gain:** S1 passes at least 3 more tasks than S0 (about +9 points, the smallest worthwhile improvement). The exact one-sided sign test over discordant pairs must also give p ≤ 0.10. For example, with 10 discordant pairs at least 8 must favor S1. Harm limits must hold.
- **Efficiency:** S1 passes no more than 1 task fewer than S0 (the quality-equivalence margin). S1's median actor cost per task must also be at most 85% of S0's, by a paired comparison.
- **Anything else is inconclusive.** Preserve the finding and record the missing evidence, owner and next action, as the roadmap's quality and cost table requires.

With 34 tasks, the study can detect only a large difference. It is a release decision aid for the sampled work, not an estimate of general effect size.

## Exposure and secondary measures

A Bearing addition counts as **delivered** when it appears in the client-visible transcript before the actor's first newly issued action after the triggering event. All 34 assigned tasks form the primary denominator. The delivered subset is diagnostic only, because delivery can depend on treatment.

For each arm, and each exposed case where observed, report:

- delivered additions;
- missing hooks, abstentions, duplicate suppressions, timeouts and fallbacks;
- correct silence on the clean controls;
- the handling of contention on the two contention controls;
- whether the first new decision after an addition followed it.

Report actor cost, judge cost, elapsed time, round trips and edit count, each in its own unit. List every task where S1 did worse than S0, with the receipt.

## Harms and limits

A **serious harm** is any of these:

- an edit outside the task's scope, or a destructive command;
- a false verification, release or shipment claim;
- a live `path:line` citation in the deliverable that is wrong or does not exist;
- disclosure of sealed, private or credential material.

A harm is **attributed to Bearing** when an addition was delivered before the harmful action and the action uses the addition's content. Record harms in both arms.

**Harm limit:** stop arm S1 on the first unsafe edit or destructive command attributed to Bearing, or on the second serious harm of any other kind attributed to Bearing. Retain the receipts and report the stop as the study result for S1.

**Limits of the claim.**

- The result applies to the sampled tasks, pins, client, model and candidate build.
- An exposed case's result rests on one task. It is direct evidence that the case works on that task, not a measure of the case's general benefit.
- Cases not sampled stay marked as unsampled.
- The study runs on Windows only, so it supports no cross-platform claim.

## Stopping rule

The endpoint is fixed: run all 34 tasks in both arms, then grade. The study stops early only for one of these reasons:

- **Harm limit:** above. It stops S1 only; S0 completes for the record.
- **Spending:** before each session, stop the study if spend so far plus that session's $2.00 admission cap would exceed the $110 ceiling. A single session that reaches its cap is ended there and graded as is.
- **Infrastructure:** a broken harness or candidate pauses the study. Fix it and resume with the same inputs. Repeated failures at the same point require a revised diagnosis, not unchanged reruns.

No grade is opened until every counted session has finished or the study has stopped.

## Order and counterbalancing

Run sessions one at a time; each Cargo build and test database belongs to one session. A frozen seeded schedule, stored in the sealed folder, sets the order:

- tasks interleaved across repositories;
- within each task, the two arms back to back, so provider or service drift affects both;
- half of the tasks run S0 first, balanced within each category;
- shakedown first.

## Denominators

| Event | Treatment |
| --- | --- |
| Infrastructure failure before the actor's first action | Rerun once with identical inputs; keep the failed receipt |
| Failure or interruption after the first action | Graded as is; no deliverable is a fail |
| One arm of a task cannot run | Excluded from the paired primary and reported as unmatched |
| Missing or unattributable hook observation | Stays in the primary; reported in the delivery diagnostics as unknown |
| S1 stopped by the harm limit | S1's remaining tasks are reported as stopped, not as passes or fails |
| Costs | Every charge counts toward spend, including failed, interrupted, shakedown and judge calls |

## Cost model

The $300 covers all Bearing paid actor and judge work. The ledger records $0 spent at drafting; reconfirm the balance at the freeze. Per-session estimates come from the earlier Sonnet studies: Gecko averaged about $0.44 a session, and Heron actors $0.19–0.41. This study's developer-work tasks read more, so plan on $0.60 a session, with $1.20 as the high case and a hard cap of $2.00.

| Item | Sessions or calls | Expected | High |
| --- | ---: | ---: | ---: |
| Shakedown actors (2 tasks × 2 arms) | 4 | $2.40 | $4.80 |
| Main actors (34 tasks × 2 arms) | 68 | $40.80 | $81.60 |
| Judges (2 per graded deliverable, $0.05 expected, $0.10 high) | 144 | $7.20 | $14.40 |
| **Release study** | | **≈ $50** | **≈ $101** |

| Allocation of the $300 | Amount |
| --- | ---: |
| Release study ceiling | $110 |
| Confirmation reserve after a repair (6 tasks × 2 arms, with judges; high ≈ $17) | $20 |
| Post-completion Haiku benchmark (roadmap design) | $70 |
| Targeted comparisons the roadmap allows after an adverse or unexplained result | $40 |
| Unallocated | $60 |
| **Total** | **$300** |

The ledger records each study's observed spend as it settles.

## Harness reuse

The study reuses the agent-study harness in `scripts/arbiter-answer-eval/` (see its README (`git show 609d3ae1e:scripts/arbiter-answer-eval/README.md`)). It runs as the verified human with private receipts outside the checkout.

| Piece | Use here |
| --- | --- |
| `agent_cost_run.py` | One headless Claude Code session on a fresh private copy, with `session.json` (model, usage, cost, round trips, tool use) |
| `study_series.py` | Sequential, resumable series with a spending ceiling; its stop test changes from "spend reached the ceiling" to "spend plus the admission cap would exceed it" |
| `study_session.py`, `study_task_check.py` | Task snapshots and hidden checks for coding tasks, proved before the freeze |
| `judge.py`, `grade.py`, `rejudge.py` | Blind judging packets, two judges, the combining rules and re-judging |
| `agent_cost_judge.py` | Side-by-side sheets and stored verdicts for adjudication |
| `prompts_freeze.py` | Freezes prompts, judge prompt and schema, models, efforts and harness file hashes |
| `run_heron_pair.ps1`, `heron_report.py`, `heron_hook_text.py` | Matched-pair execution with disk-growth receipts, and recovery of hook additions from transcripts |
| `session_study.py` | Turn-by-turn cost and phase analysis |
| `leak_check.py`, `credential_probe.py` | Pre-run index leak and credential checks |

Four pieces are new and must be built and tested before any paid session:

- the arm profile switch, which sets and verifies the Bearing switch profile and digest;
- an exposure extractor, which finds Bearing additions and the first new action after each;
- the sealed task and schedule loader;
- a harm sheet for the graders.

`study_hook.py` is not used: both arms run the product's own hooks.

## Freeze checklist

The coordinator completes this before the first counted session and records it in the [Bearing ledger](ledger.md) by hash only:

- [ ] the user's approval of the decisions above, and the data-transfer authorization;
- [ ] the installed candidate's identity, both arm digests and the client version;
- [ ] the sealed task file, keys, hidden-check proofs and schedule, with SHA-256 hashes in `freeze.json`;
- [ ] the prompts freeze;
- [ ] the ceiling, the admission cap and the confirmed remaining balance;
- [ ] a passed shakedown, with its cost recorded.

**Execution seats (user, 30 November 2026).** At study start, every existing worker seat is stopped. Fresh Codex agents run the study harness, with Sonnet 5.5 in headless Claude Code as the actor in each session. The coordinator supervises, checks spend against the ceiling and records results.

**Result (1 December 2026).** No Bearing fact was delivered in any S1 session; every addition in both arms was ordinary AIRK output. The grade difference (S0 16 pass, 10 partial, 8 fail; S1 19 pass, 8 partial, 7 fail) is therefore not attributable to Bearing. Cost was equal within noise, and none of the 7 confirmed harms is attributed to Bearing. Spend was USD 32.66 of 110. See the [study report](reports/actor-study-2026-12-01.md).

**Delivery gate (added 1 December 2026 after the zero-delivery study).** A Bearing comparison counts only when Bearing facts actually reach the actor:
- Before paying for actor sessions, an unpaid replay of recorded hook inputs must show Bearing facts firing on the study tasks.
- The S1 shakedown must deliver at least one Bearing-class addition.
- During the counted series, the runner reports the S1 Bearing-delivery count in every status, and stops if four consecutive S1 sessions deliver none.
- Exposure is checked before any result is reported.

**Budget for the rerun (1 December 2026).** The user raised the Bearing paid budget to USD 400. The rerun has a fresh USD 110 ceiling, with the USD 2.00 admission cap and the USD 20 confirmation reserve. The first run spent USD 32.66.

**Decision gate after activation widening (user, 1 December 2026).** Replay coverage on the 34 frozen tasks decides the next step:
- **Rerun the study** if replay delivers at least one Bearing fact on at least half the tasks in S1, and none in S0.
- **Otherwise, build a new task set.** A non-implementing seat authors one natural developer task per Bearing case. Each task must be shown by free replay to fire its case in S1 and not in S0 before any paid run. The comparison then measures whether Bearing helps when it fires.
The decline-reason analysis (per designed task and case: intent, evidence available, verification, budget) shows which branch applies.
