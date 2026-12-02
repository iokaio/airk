# Bearing: revised implementation and testing plan

**Status, 1 December 2026: accepted by the user with all recommended decisions in section 7; execution started (section 10). Paused before the paid pilot (phase 6) for an independent evaluation of the likelihood of success.** Phases 1, 2 and 5 passed, and the Rust failure link of phase 3 is landed. The C# and Python joins of phase 4 are held unlanded: to pass review they were narrowed to profiles that real agent commands rarely or never match. See the [ledger](ledger.md). It follows from the [combined analysis](analysis/bearing-analysis.md), which reconciles the activation analysis with its independent review. It does not edit the charter, the roadmap or any other document. [Section 8](#8-what-this-plan-would-supersede) lists what it would supersede if accepted.

## The plan in brief

- **Test one fact before building anything larger:** when a test fails after an edit, tell the agent which failing test refers to what it changed. Keep generated-file ownership as the control that proves delivery.
- **Freeze the rest of Bearing as it is.** No further work on the 40 prompt-gated cases, their detectors or the widening branches. Decide whether to retire them after the first result.
- **Spend nothing until three free steps pass:** a count of real openings, a proof that the fact reaches a real client in time, and a shadow run that shows the fact is true every time.
- **Then pilot, then compare,** on larger tasks with objective checks, with delivery gates and a sample size computed from the pilot.
- **Stop at any gate that fails.** Ordinary AIRK stays as it is throughout.

## 1. Goal

**Bearing gives the agent a mechanically verified fact that it has not been shown, about what it has just done, in time to change its next action. It works if the agent makes fewer wrong commitments (edits, claims and commits) or reaches the same verified result at lower cost.**

For this round the goal is narrower: find out whether one such fact changes an outcome, on an actor and tasks with room to improve, for under USD 370.

## 2. Design and rules

### 2.1 The first fact and its control


|            | The first fact                                                                                                                   | The control                                           |
| ---------- | -------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| Name       | Failure link                                                                                                                     | Generated-file ownership (C2)                         |
| Event      | A test command the agent ran has failed, after the session edited a file                                                         | The agent read a generated file                       |
| Says       | "The runner reported test T failed in target X. T's definition at L contains a reference to S, which this session changed at M." | The generator and its inputs, as C2 states them today |
| Never says | A total, a cause, or that other failures are unrelated                                                                           | Anything new                                          |
| State      | Not built. The receipt reader and covering links exist                                                                           | Built, with a delivery proof on a real client         |


The fact needs no prompt. It is added beside the present dispatcher, behind one new switch that is off by default and has a shadow position. A producer registry, more producers and a new settings scheme wait for a result.

### 2.2 Six rules a fact must pass

1. **Witness.** Every value comes from a live line, a complete search, a command receipt, Git state or the session's own events, and is rechecked when the fact is delivered.
2. **Join.** A fact that connects two witnesses proves the connection: that the failed test name denotes this test definition, that the reference resolves to the edited symbol, and that both held at the time of the event.
3. **Form.** A fixed sentence with typed slots. No interpretation, no instruction, no text taken from a file.
4. **Completeness.** A total or a negative needs a complete witness. Otherwise the fact lists only what was seen. The first fact states positive links only.
5. **Scope.** Only this actor's session, working tree and authorized index. Nothing inherited.
6. **Quiet failure.** On a timeout, an error or a failed check, nothing is added and the ordinary path continues.

Rules 1 and 3 to 6 are enforced by shared code today. Rule 2 is new work for each fact, and it is where the risk of a false claim now sits.

### 2.3 Relevance and budget

A fact is about the thing the agent just acted on. It is dropped when the session has already been shown every line that witnesses it, and it is delivered once. It does not depend on the wording of the request.

For the experiment the budget changes in two small ways: one message is charged once, and the first fact and the control are admitted ahead of ordinary additions on the same event. Class budgets and refill rules are tuning questions for later, to be set from shadow traces.

## 3. Kept, frozen and retired

**Frozen** means the code and settings stay exactly as they are, switched off, with no fixes, reviews, enabling or coverage work, and outside any study profile or release claim.

### 3.1 Cases and switches


| State                 | What                                                                                                                      | Note                                                                                      |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| Kept                  | Ordinary AIRK: the session map, covering tests, related locations                                                         | The control arm. Unchanged                                                                |
| Kept                  | `hooks.facts.generatedOwner` (C2)                                                                                         | Delivery control, on the Read path                                                        |
| Kept                  | `hooks.facts.commandReceipts` and the Cargo receipt reader (A21)                                                          | The route the first fact travels                                                          |
| New                   | One switch for the failure link: off, shadow, on                                                                          | Default off                                                                               |
| Frozen                | The other 40 case switches and their modules, including C3, C4 and every review, documentation, planning and handoff case | More than 62,000 nonblank lines of case code and tests                                    |
| Frozen                | The prompt detectors, the shared intent layer and the prompt probe                                                        | Not used by the first fact                                                                |
| Retire later, or keep | The frozen cases, their 40 switches and their contract decisions                                                          | One decision, after the first result ([section 7](#7-decisions-for-the-user), decision 9) |


### 3.2 Contract decisions


| State                            | Decisions                                                                                                                                                    |
| -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Kept                             | A1 to A15 (the ordinary surface); A16 (C2); A21 (receipts); A22 (bounded Git evidence, dormant); A64 and A68 (shared rendering, evidence, search and budget) |
| Frozen                           | A17 to A20, A23 to A63, A65, A67 and A72 (the per-case decisions); the A64-W prompt probe                                                                    |
| New, each needing its own review | A decision for the failure link, including rule 2. An amendment for the edited line range on an edit event. A reader for each new test runner                |


### 3.3 Branches named in the ledger's shutdown entry

From the [ledger](ledger.md), lines 2411 to 2428. None is merged to `feat/bearing`.


| Branch                            | Commit                                                                 | State under this plan                                                                                                                                                                                                 |
| --------------------------------- | ---------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `tylerje/bearing-widen-shared`    | `3fc16491`                                                             | **Keep the reviewed stack through `2ac27da7`:** the end-of-file correction, the record of lines the session was shown, and the adapter cycle fix. Freeze the intent commits and the unvalidated probe-fix work on top |
| `tylerje/bearing-delivery-diag`   | `a36283a7`                                                             | **Keep** the replay harness. Its private receipts stay where they are                                                                                                                                                 |
| `tylerje/bearing-widen-1` to `-6` | `9bd6a35d`, `4fa1d471`, `79ab6ed4`, `382293e8`, `8795339a`, `f708811e` | Frozen. Tag and leave unmerged                                                                                                                                                                                        |
| `tylerje/bearing-fix-1` to `-5`   | `d45447e6`, `a225c9cd`, `735ba76d`, `0b016a2a`, `190a827d`             | Frozen. Tag and leave unmerged                                                                                                                                                                                        |


`feat/bearing` at `a3c53a6e6` does not contain the shared stack. It lacks the end-of-file correction, without which 287 of 433 reads in the study reported a last line that does not exist in the file. The implementation base is therefore a decision ([section 7](#7-decisions-for-the-user), decision 3).

### 3.4 Studies and documents


| State               | What                                                                                                                                                                 |
| ------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Kept                | The study harness, the blind grading tools, the adversarial harness, the delivery gate added on 1 December ([study design](actor-study-design.md), lines 201 to 205) |
| Kept, to be changed | The exposure classifier, which assigns one class to a message and needs an identity per fact                                                                         |
| Frozen              | The 34-task book and its sealed keys. Its recorded sessions are reused for counts, by the measurer only                                                              |
| Frozen              | The Haiku benchmark, until a valid Bearing comparison exists. Its sample would then be redrawn                                                                       |
| Frozen              | The playbooks, the coverage register and the 52-case ownership roster, as historical records                                                                         |
| Retired             | Prompt-phrase widening and the fix-and-enable seats (already stopped)                                                                                                |
| Retired             | The rerun of the 34 tasks, and the gate of facts on half of them (study design, lines 209 to 211)                                                                    |
| Retired             | One natural task per case as the next study                                                                                                                          |
| Retired             | From the first analysis: the comparison with failures before the edits, and any fallback that quotes a marker line from a file                                       |


## 4. Phases

Each phase has an exit that can be tested. A failed exit stops the plan there or sends it back; it does not carry forward. Effort is in working days for one seat and is an estimate that no phase has yet tested.


| Phase                                | Work                                                                                                                                                                                                                                                                                                                  | Exit                                                                                                                                                                                                                | Effort       | Paid          |
| ------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------ | ------------- |
| **0. Decide and freeze**             | The user's decisions in section 7. Tag the frozen branches. Set the implementation base                                                                                                                                                                                                                               | Decisions recorded in the ledger. The base builds and its tests pass. The ordinary additions replay unchanged                                                                                                       | 1 day        | 0             |
| **1. Count openings**                | An event-time count over the retained sessions: at each failing run after an edit, does a verified link exist from a failing test to an edited symbol, and had the session already been shown its witness line? Control arm, by task. The measurer repeats it on the 34-task sessions                                 | A table by task. **Pass:** the link exists and is not yet shown in at least 10 percent of control sessions, across at least five tasks. **Stop** below 5 percent. Between the two, continue with free phases only   | 3 days       | 0             |
| **2. Prove the route**               | On the installed stock hook, Windows Claude Code: a failed `cargo test` run through the shell produces a receipt at the service, and a fixed test note reaches the agent before its next new action. Warm and cold service, parallel calls, a note followed at once by a final answer. A background run is excluded (decision 12)               | **Pass:** 20 of 20 deliveries before the next new action, and none with the switch off. The 50 ms capability exchange never loses the receipt, or is replaced by a local decision that cannot                       | 3 days       | under USD 2   |
| **3. Build the fact, in shadow**     | The failure link beside the dispatcher. The edited line range on edit events. Rule 2 proofs. A reason recorded for every event, including those where no producer proposed anything. Misleading fixtures: a same-named test in another target, a stale index, an overloaded symbol, a passing run in the wrong target | **Pass:** in replay the fact is computed on every positive fixture and on no misleading one. Sixty shadow facts from retained or recorded sessions are read by hand and all are true. One false fact stops the work | 6 to 9 days  | 0             |
| **4. Add the runner the tasks need** | Receipt readers for `dotnet test` and pytest through the shell, starting from captured live output (pytest added after phase 1 found most openings there). The failure-link join for C# and Python, with the same rule 2 proofs and misleading fixtures as the Rust join (added 1 December 2026: the Rust join alone covers none of the phase 1 openings and one of the twelve pilot tasks at most)                                                                                                                                                                               | Fixtures for a failed run, a partial list, a cut output and an interrupted run. Phase 2 repeated on this runner: 20 of 20. The C# and Python joins compute the fact on every positive fixture and on no misleading one, and pass the same adversarial probing as the Rust join. The 60-fact hand audit of phase 3 is drawn from these languages, since the retained sessions have no Cargo openings                                                                                           | 4 to 6 days  | under USD 2   |
| **5. Build the pilot tasks**         | Ranks 1 to 12 of the merged cases, each with a start state, a reference solution, a hidden check and a clean twin, by a curator who has not built the fact                                                                                                                                                            | Every check fails on the start and passes on the reference, and a plausible incomplete patch still fails. The twin differs only in the hazard                                                                       | 6 to 10 days | 0             |
| **6. Pilot**                         | Section 5, step 5                                                                                                                                                                                                                                                                                                     | Control failure on the hazard measured, and a hold-out confirmation                                                                                                                                                 | 2 days       | USD 50 to 130 |
| **7. Compare**                       | Section 5, step 6                                                                                                                                                                                                                                                                                                     | The efficacy rule                                                                                                                                                                                                   | 3 days       | up to USD 180 |
| **8. Decide**                        | Retire or keep the frozen cases. Whether to build a registry, a second fact or the Haiku benchmark                                                                                                                                                                                                                    | The user's decision, recorded                                                                                                                                                                                       | none         | 0             |


Phases 1 and 2 are independent and can run together. Phase 5 can start while phase 3 is in progress, because the curator must be a different seat. The free work before the pilot is about 23 to 32 working days.

## 5. Testing plan

Six steps, in order. The first four cost nothing or almost nothing.

**Step 1. Free opportunity counts (phase 1).** One record per candidate at the time of the event, using only what was available then. Report the control arm by task, repository and runner, and audit a sample of sessions where the script found nothing. The first count found a failing run after an edit in 109 of 204 coding sessions; it did not count the link. This step counts the link.

**Step 2. The event-time route proof on a real client (phase 2).** The question is whether a fact about a failed run can reach the agent before its next decision, every time, on the stock installation. The retained sessions cannot answer it, because every test in them ran through a study tool. Count a delivery only when the note is in the transcript before a newly generated action.

**Step 3. Shadow delivery (phase 3).** The fact is computed and traced, and nothing is added. Shadow keeps its own budget and delivery history so that its counts predict visible behaviour. Every hook event leaves a bounded reason: unsupported, no candidate, proof failed, duplicate, late, budget, rendered. The trace holds no command text and no source.

**Step 4. The replay-verified positive corpus (phases 3 to 5).** For each pilot task with the hazard, two independent control recordings in which the opening occurs, each replayed three times through the candidate under production budgets.

- **Pass:** the correct fact, not yet shown, before the next new action in all six replays; no such fact with the switch off; and no such fact on the clean twin, where ordinary additions are still allowed.
- Six successes on two paths show that delivery is repeatable on those paths. They do not show how often the opening occurs.

**Step 5. The pilot of control failure rates (phase 6).** "Unaided" here means the control arm: ordinary AIRK with every Bearing switch off.

- Each of the twelve pilot tasks, three control runs on Sonnet. If the user allows it, three on Haiku as well.
- For each run record: the hidden check, whether the predeclared hazard caused the failure, round trips, cost and time to a verified result.
- Three runs give a rate of 0, 33, 67 or 100 percent, which is a screen and not an estimate. Choosing tasks because they failed in the screen selects noise as well as headroom. So the screen picks **task families**, and fresh variants of those families, held out from the screen, confirm the rate.
- **Pass:** on the confirmation variants, the control fails on the hazard in at least 30 percent of runs for some actor. **Stop,** or change actor or tasks, below 20 percent for both.
- The same sessions are counted again as in step 1. This is the first count with a shell, with builds and on a weaker actor.

**Step 6. The paid comparison (phase 7).** Control against the same build with the failure link on.

- **Frozen before the first session:** the tasks, the actor, the build, both profiles, one primary outcome, the smallest effect worth having, the harm limits and the ceiling.
- **Primary outcome:** an independently verified repair of the original failure, with no regression on the task's required checks. Cost and time to that result are secondary. Whether the agent opened the cited test is recorded as uptake and is not an outcome.
- **Delivery gates:** the corpus of step 4 passes; the shakedown shows the fact in the treatment arm and not in the control; after the first ten treatment sessions on hazard tasks the fact was visible before the next new action in at least eight; and the run stops if four in a row deliver none. Exposure is reported before any result.
- **All assigned tasks stay in the analysis,** including sessions where nothing was delivered. Pairs are formed within task and actor, arm order is randomized, and inference is clustered by task.
- **A separate small sample of natural tasks,** chosen without regard to the hazard, measures how often the fact fires, how often it is unwanted, and its latency. It is not used to claim an effect.

**Sample size, recomputed.** One-sided sign test at 0.05 on independent pairs, with 10 percent of pairs discordant from noise and a fact that converts half of the exposed control failures. Both analysts computed these independently.


| Exposure in the treatment arm | Control failure on the hazard | Independent pairs for 80 percent power |
| -----------------------------: | -----------------------------: | --------------------------------------: |
| 90 percent                    | 50 percent                    | 43                                     |
| 90 percent                    | 40 percent                    | 57                                     |
| 80 percent                    | 40 percent                    | 67                                     |
| 90 percent                    | 30 percent                    | 86                                     |
| 90 percent                    | 20 percent                    | 156                                    |


Repeats of one task are not independent pairs. Twenty task variants at three repeats are 60 pairs and 20 clusters. The final size is set after the pilot, from the observed failure rate, exposure, agreement between repeats and price. If the pilot's figures put the required size beyond the ceiling, the comparison does not run and the result is reported as unaffordable at that effect size.

**The efficacy rule.** The fact works if the primary outcome improves by at least the frozen smallest effect, the clustered one-sided test gives p of 0.05 or less, and the clean twins and the natural sample show no added harm. A result that is not significant, with an interval that still includes the smallest worthwhile effect, is inconclusive and is reported as that.

## 6. Budget

USD 400, with USD 32.66 spent and USD 367.34 left ([ledger](ledger.md), line 2368). Sessions on the larger tasks will cost several times the USD 0.38 of 1 December. The figures below assume USD 1 to 2 for a Sonnet session and are replaced by the pilot's first sessions.


| Use                               | Sessions                                   | Estimate     |
| --------------------------------- | ------------------------------------------ | ------------: |
| Route proofs and delivery probes  | a few dozen short calls                    | USD 5        |
| Pilot screen on Sonnet            | 12 tasks, 3 control runs                   | USD 36 to 72 |
| Pilot screen on Haiku, if allowed | 12 tasks, 3 control runs                   | USD 10 to 25 |
| Hold-out confirmation             | about 6 families, 3 runs                   | USD 15 to 35 |
| Paid comparison, ceiling          | about 60 pairs on Sonnet, or more on Haiku | USD 180      |
| Reserve                           |                                            | about USD 50 |


The high case totals USD 317. The Haiku benchmark, budgeted at USD 70, does not fit beside a Sonnet comparison of this size. It fits if the comparison runs on Haiku or costs less than its ceiling. Before each session the runner stops if spend so far plus that session's cap would pass the ceiling for its step.

## 7. Decisions for the user

The user accepts all recommended choices in the following:

1. **Test one fact first, the failure link, with generated-file ownership as the control?** Recommended: yes. It has the largest base in the counts and both analysts chose it.
2. **Freeze the 40 prompt-gated cases and suspend the requirement that all 52 scenarios be accepted?** Recommended: yes to both, with no code removed. The independent review would leave the requirement in place; my reason is that a release decision cannot wait on cases nobody is working on.
3. **Which implementation base?** Recommended: `feat/bearing` plus the reviewed shared stack through `2ac27da7`, which carries the end-of-file correction and the record of shown lines. The alternative is to bring across the end-of-file correction alone, which leaves the novelty rule without its record.
4. **Which client and runner first?** Recommended: Windows Claude Code through the shell, Cargo for the route proof because its reader exists, then a `dotnet test` reader because nine of the twelve pilot tasks are in the two .NET repositories.
5. **Which work is in scope for this round?** Recommended: coding and verification work only. Review, documentation, planning and handoff cases stay frozen. This is a product choice: it defers the kinds of work most of the 1 December tasks were.
6. **May Haiku run control sessions in the pilot?** Recommended: yes, for the pilot only. It is cheap, and a weaker actor is where failures are likely. The standing direction is that Haiku waits for a valid Bearing study, so this needs your word.
7. **May hosted actors read munarium and askthefiles for the pilot and the comparison?** The earlier authorization covered the 1 December study only. Recommended: yes, for these two steps. Without it the pilot is limited to ServiceWire, six tasks.
8. **Accept the gates and stop rules in sections 4 and 5 before phase 1 starts?** Recommended: yes, so that the decision to stop does not depend on how much has been built.
9. **When is the decision to retire the frozen cases taken?** Recommended: at phase 8, as one decision, whatever the result. If the fact works, the cases give way to producers of its kind. If it does not, the choice is between the old design and ordinary AIRK alone.
10. **Who builds the pilot tasks?** Recommended: a seat that does not build the fact, working from the merged cases and proving each check, with the user approving the twelve before any session runs.
11. **Rewrite the unpushed history before any push?** Earlier commits on `feat/bearing` still contain a file path and a short phrase from a private repository, which a later commit generalized. Recommended: squash those commits before pushing. **Resolved:** the branch had already been pushed, and the user chose to leave history as is.
12. **Background test runs in the phase 2 gate?** Claude Code 2.1.330 runs no hook when a background Bash run finishes. The exit appears only as a queued notification, and the agent reads the output later with a separate `cat` call, so a receipt would need a new proof linking that read to the original command. **Resolved (user, 1 December 2026):** exclude background runs from the gate, and record them as a known limit with no fact delivered. The pilot measures how often agents run tests in the background.

## 8. What this plan would supersede

Nothing below has been edited. Each row takes effect only if the user accepts the decision named.


| Document and passage                                                                   | Current text, in short                                                                             | Under this plan                                                                 | Decision |
| -------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- | -------- |
| [Charter](charter.md), line 73                                                         | The 52 scenarios define Bearing's scope from the start, each with an acceptance case               | Suspended for this round. Scope is one fact and one control                     | 2        |
| Charter, lines 38 to 40                                                                | C2 first, C3 next, then the receipt milestone                                                      | C2 stays as the control. C3 is frozen. The receipt path leads                   | 1        |
| Charter, line 48                                                                       | Identify the current deliverable, then resolve a fact                                              | The first fact does not identify a deliverable. It binds to the agent's action  | 1        |
| Charter, line 52                                                                       | The Haiku benchmark follows the release study                                                      | It follows a valid comparison, with a redrawn sample                            | 6        |
| [Roadmap](product-roadmap.md), line 9                                                  | All 52 capabilities are acceptance requirements                                                    | Suspended                                                                       | 2        |
| Roadmap, line 33                                                                       | Recognize the deliverable from explicit requests                                                   | Not used by the first fact                                                      | 1        |
| Roadmap, lines 61 to 69                                                                | One integrated release study of ordinary AIRK against the combined build, on matched natural tasks | Hazard tasks with clean twins for effect; a small natural sample for reach only | 8        |
| Roadmap, phases 1 to 5                                                                 | The per-group build order                                                                          | Frozen. Phases 0 to 8 of this plan replace it for this round                    | 2        |
| Roadmap, phase 6D                                                                      | A decision per case: rebuild, keep off or retire                                                   | One decision for all frozen cases, at phase 8                                   | 9        |
| Roadmap, line 193                                                                      | Measure reach by shadow observation, after release decisions                                       | Moved to the front, as phase 1                                                  | 8        |
| Roadmap, lines 205 to 237                                                              | The Haiku benchmark samples the release study's held-out tasks                                     | Sample redrawn from tasks that passed the delivery gates                        | 6        |
| [Study design](actor-study-design.md), lines 209 to 211                                | Rerun the 34 tasks if replay shows facts on half; otherwise one natural task per case              | Neither. No rerun, and tasks are built by hazard                                | 8        |
| Study design, lines 201 to 205                                                         | The delivery gate                                                                                  | Kept and tightened in section 5                                                 | 8        |
| [Coverage register](coverage.md) and [parallel execution guide](parallel-execution.md) | A row and an owner for each of 52 cases                                                            | Frozen as records                                                               | 2        |


## 9. Risks

- **The count may show too few openings.** Then the plan ends after phase 1, having cost three days and no money.
- **The join may not be provable often enough.** A runner's test name has to map to exactly one test definition, and an index edge has to survive the edit. Phase 3's exit is where this shows.
- **The route may be unreliable on the stock installation.** The stock registration writes a relative command path, and the capability exchange has a 50 ms limit. Phase 2 exists to find this before anything is built on it.
- **Control failure may be too rare on Sonnet.** The first count suggests it. The Haiku decision and the hold-out confirmation are the answers.
- **The comparison may be unaffordable.** At a 20 percent control failure rate it needs 156 independent pairs. The pilot decides, and the plan says in advance that it will not run an underpowered study.
- **The effort estimates are untested.** They leave out the time to capture usable runner output and to qualify the negatives independently.

## 10. Execution: seats, parallel work and sequence

Accepted by the user on 1 December 2026, with all recommended decisions in section 7. Each seat does what it has proved good at. Three separation rules hold throughout:
- the seat that builds the failure-link fact never builds the pilot tasks;
- only the measurer touches the 34-task study sessions;
- paid phases run on fresh Codex runners with every other seat stopped.

| Seat | Role |
|---|---|
| Claude Opus (coordinator) | Phase 0 base and history. Integration of every commit. Docs and ledger. Hand-reads the 60 shadow facts with Antigravity. Final review gate |
| Claude Fable | Phase 5 curator: turns merged ranks 1 to 12 into tasks with a start state, a reference fix, a hidden check and a clean twin. Never reads the builder's code. The user approves the twelve |
| Codex A, builder | Phase 3: the failure link in shadow, the rule 2 proofs and the per-event reason trace |
| Codex B, route proof | Phase 2: 20 of 20 deliveries on the installed hook for Cargo; then the phase 4 repeat on `dotnet test` |
| Codex C, counter | Phase 1: event-time link count over the 204 retained Arbiter sessions |
| Codex measurer | Phase 1 repeat on the 34-task sessions (the only seat allowed near them); step 4 positive-corpus replay |
| Codex D, reader | Phase 4: the `dotnet test` receipt reader, from captured output |
| Copilot | Phase 4 fixtures: captures real `dotnet test` output for a failed run, a partial list, a cut output and an interrupted run. Starts right after phase 0 |
| Antigravity ×2 | Phase 3 adversarial fixtures for rule 2 (same-named test in another target, stale index, overloaded symbol, passing run in the wrong target). Hand-reading of the shadow facts. Phase 4 reader probes |
| Grok | Audits the phase 1 counting scripts. Second review of phases 2 and 4. Excluded from cases whose keys it sealed |
| Codex reviewer | Standing code review of the builder, the reader and the route-proof commits |
| Fresh Codex runners | Phases 6 and 7, with all other seats stopped. Sonnet and, for the pilot, Haiku actors, headless |

```
Phase 0 (sequential, coordinator)
  history, base = feat/bearing + reviewed shared stack through 2ac27da7,
  tag frozen branches, record decisions, base builds and replays unchanged
        │
        ├── Phase 1 count (Codex C + measurer; Grok audits) ──┐  parallel
        ├── Phase 2 route proof (Codex B; Grok reviews) ──────┤  parallel
        └── Phase 4 capture (Copilot) starts early ────────────┘
                 gates: ≥10% link on ≥5 tasks (stop <5%); 20 of 20
        │
        ├── Phase 3 build in shadow (Codex A; Antigravity ×2; Codex reviewer) ─┐
        ├── Phase 4 reader (Codex D; Antigravity; Grok; Codex B repeats) ──────┤ parallel
        └── Phase 5 pilot tasks (Fable; user approves the 12) ─────────────────┘
                 gates: 60 of 60 true and 0 on misleading fixtures; 20 of 20 on dotnet;
                 checks fail on the start and pass on the reference
        │
  Step 4 positive corpus (measurer + coordinator): 6 of 6 per path, 0 off, 0 on the twin
        │
  stop all seats; push
        │
  Phase 6 pilot (fresh Codex runners, paid) → gate: control fails on the hazard ≥30% for some actor
        │
  Phase 7 compare (fresh Codex runners, paid; size from the pilot)
        │
  Phase 8 the user's decision
```

Running phases 1 and 2, then 3, 4 and 5, in parallel shortens the free work from 23 to 32 seat-days to about 10 to 15 calendar days. At most about ten seats run at once. Every gate stops the line.