# Bearing analysis: why it did not activate, and what to test next

For the user, 1 December 2026. This document replaces four earlier ones and reconciles them: the activation analysis (Fable), its independent review (Astra) and the two test-case proposals. The [revised implementation and testing plan](../revised-impl-plan.md) turns its conclusions into phases and decisions.

**How to read the citations.** Document line numbers refer to `feat/bearing` at `a3c53a6e6`. Code and contract line numbers refer to `2ac27da7e`, the reviewed shared stack, which is not on `feat/bearing`. The study report's delivery follow-up exists only in the `2ac27da7e` revision of the report. The four replaced documents remain in history, for example `git show a3c53a6e6:docs/history/campaigns/bearing/analysis/bearing-activation-analysis.md`.

**What was and was not read.** Neither author read the sealed keys, the study task texts or the study receipts. The Bearing figures come from the study report and the ledger. The session figures come from scripts over the retained Arbiter sessions, which both authors ran independently. Each claim is a **finding** (supported by the cited record, code or count), a **reading** (an interpretation) or a **hypothesis** (untested).

## Summary

1. **The paid study delivered no Bearing fact, so it tested nothing about Bearing.** Both arms received ordinary AIRK output. This is a valid negative result about delivery and says nothing about effect.
2. **Three separate things caused the zero.** A freeze error: 18 of the 34 designed pairs targeted cases whose switches were off. A design limit: almost every case waits for the user's request to match a closed phrase, and then for evidence in a narrow written form. Faults: a line-count error in Read results and a 50 ms probe that often expired.
3. **Prompt-phrase repair should stop.** Both authors agree. The evidence shows a poor fit between the detectors and plain requests. It does not prove that no wording gate could work.
4. **One fact is worth testing first: a failed test linked to something the session edited.** A failing test run after an edit occurred in 109 of 204 retained coding sessions. How often a verified link that the agent has not yet seen exists at that moment is still unmeasured.
5. **The route for that fact is unproven.** In the retained sessions every test ran through a study tool. The released adapter reads only a direct Cargo test in Windows Claude Code's shell, sees no exit code on success, and depends on its own 50 ms exchange. Prove the route on a real client before building anything larger.
6. **The earlier design went too far in two places, and the review corrected it.** It proposed three producers and the removal of the case code before any of this was measured. The reconciled position is one fact, one control, the old cases frozen and untouched, and a decision on retiring them after the first result.
7. **Several of the first count's readings were wrong or too strong.** A selective test run after an edit occurred in 118 sessions, not at most 48. The count of files read late does not bound the number of unread callers. The proxy for unrelated failures can err in either direction.
8. **The test tasks are part of the problem, not the cause.** They are too small, too clean and too seldom objectively checkable for any unprompted fact to show an effect. Section 6 merges the two proposals into 30 ranked cases.
9. **The planned sample sizes were optimistic.** Exact figures are in section 4. A study of 46 pairs has 84 percent power only if 90 percent of sessions are exposed and half the control sessions fail. At 60 percent exposure and 40 percent failure it has 41 percent.
10. **Two disagreements remain,** both about emphasis and both for the user: whether the 52-scenario scope stays as an acceptance requirement while its cases are frozen, and which task cases can separate Bearing from ordinary AIRK. Section 4.3 states them.

## 1. What the paid study showed

**Finding.** The study compared the installed 1.8.211 candidate with every Bearing switch off (S0) and with 22 switches on (S1), on 34 tasks, one Sonnet 5.5 run per arm ([report](../reports/actor-study-2026-12-01.md); [design](../actor-study-design.md)).

| Measure | Value |
|---|---|
| Bearing additions in the 36 S1 sessions | 0 |
| Ordinary additions in S1 | 88 |
| Other hook outcomes in S1 | 357 budget refusals, 433 nothing to add, 13 duplicates |
| Pass, partial, fail | S0 16, 10, 8. S1 19, 8, 7 |
| Discordant pairs | 3, all toward S1, with no Bearing exposure in either arm |
| Tasks | Coding 5, review 5, documentation 10, planning 8, handoff 2, controls 4 |
| Objective hidden checks | 3 of 34 tasks |
| Size of a control session | 7.1 round trips, 0.8 edit calls, 79 seconds, USD 0.38 |
| Spend | USD 32.66 |

The arms shared the kind of assistance. The record does not show that they received identical text or took identical paths, so the three discordant pairs are noise of unknown size, not a measured noise rate.

**Later replays, by revision.** These are the measurer's counts and neither author checked them against receipts ([ledger](../ledger.md), lines 2376 to 2399).

| Stack | Tasks with a Bearing fact in S1, of 34 | Budget refusals, S1 and S0 |
|---|---:|---|
| After the first correction | 1 expected | not reported |
| widen-2 | 1 | not reported |
| widen-4 | 2, including four additions on a task designed for another case | 170 and 155 |
| widen-5 | 0 | 95 and 110 |

The decline analysis on widen-2 classified the 34 designed pairs: switch off 18, intent not recognized 13, evidence verification failed 2, fact added 1. In all 34 the recorded actor read or searched relevant evidence.

## 2. Why Bearing did not activate

### 2.1 Three kinds of cause

| Kind | What | Evidence |
|---|---|---|
| Freeze error | The 34-task book was written for all 52 cases and was not checked against the 22-switch profile. Even with every other pair fixed, at most 16 of 34 could deliver, below the rerun gate of 17 | Ledger, lines 2377 to 2386; design, lines 209 to 211 |
| Design | A prompt gate and an evidence gate, each narrow, in front of 40 of the 42 cases | Sections 2.2 and 2.3 |
| Faults | Read results counted a virtual last line as a real one in 287 of 433 reads. The 50 ms probe that carries a case's intent was unavailable or expired in 3 of 4 identical replays | Ledger, lines 2355 and 2399 |

**Reading.** The freeze error is the largest single number and is a mismatch between tasks and profile, as the review says. The design causes would still have held most of the other 16 pairs to zero: only two study prompts matched an enabled detector in the study binary, and both then failed on evidence.

### 2.2 The path a fact has to travel

For a prompt-gated case, all of these must hold in one session. Stages marked "not traced" have no record at all.

| # | Condition | Observed |
|---|---|---|
| 1 | The case's switch is on | 16 of 34 designed pairs |
| 2 | The request matches a closed phrase, in a prompt with no code fence and at most 8,192 bytes | 2 of 34 by a static scan of the study binary; 3 of 16 on widen-2 |
| 3 | The adapter's 50 ms probe answers in time | Lost in 3 of 4 identical replays. Not a rate for natural sessions |
| 4 | The agent then reads a file the case accepts, before an edit is attempted | Not traced |
| 5 | The returned lines match the live file | 287 of 433 reads reported a last line that does not exist, until the correction |
| 6 | The file holds evidence in the case's accepted form | D2 and D3 failed here |
| 7 | Every search the case needs returned a complete reply | Not traced |
| 8 | The work finishes in the after-tool window, 3 seconds or 8 with the model path, with a free slot among two | Not traced |
| 9 | The budget has room | 357 refused events; none attributable to a case |
| 10 | The fact was not supplied before | 13, all ordinary |

**Corrections accepted from the review.** This is the common path, not the only one. C2 has no prompt task and fires on a returned, fingerprinted header; nothing clears it at the first edit. The receipt case can answer on a command event or on a later matching prompt. An attempted edit, not only a completed one, clears the prompt tasks (`agent_hooks.rs:493-522`). The first version's sentence "every Bearing fact is a pre-edit, post-Read fact" was too strong. The accurate statement is that 40 of the 42 switches install a task that the first attempted edit clears.

### 2.3 The prompt gate

**Finding.** Forty resolver modules look up a prompt-installed task before doing anything, and C7 uses a similar prompt-installed root. The detectors are sentence templates: a plan request must open with "plan", after an optional polite prefix, and name one of ten objects within eight words; a rollout review must name exactly two versions (`prompt.rs:1995-2034`, `2088-2090`). A code fence, a credential word or a prompt over 8,192 bytes suppresses recognition, with one closed exception for the diagnose label.

**Finding.** The contract records, for twelve cases, that the case's own public example does not activate it or may stay silent. Ten turn on the wording of the request (C1, N32, C9, N1, N11, N26, N37, C10, N4, N7). Two turn on the form of the document and say only that the example may stay silent (N19, N29).

**Finding, with a corrected reading.** A check put 54 plain requests through the recognizers. The shared intent layer accepted 14. The check also reported that no per-case detector fired. The review showed that this second figure measures something narrower: whether a detector would change the clues the adapter already sends. A case can still be armed by an unchanged clue, so "0 of 54" is not a count of cases armed.

**Reading.** The evidence shows a poor fit. It rests on selected wording and does not estimate recall for a population of requests, and it does not prove a wording gate impossible. Three structural points still argue against gating event facts on the prompt: the work a fact could help is usually a step the agent sets itself, which no prompt event carries; only closed clues cross the adapter boundary; and a gate fails silently when it misses, where a ranking signal merely orders worse.

### 2.4 The evidence gate, truth and relevance

**Finding.** Each case proves its claim with a recognizer for one written form. N29 accepts a ledger table with ID, Status and Prerequisites columns in that order (`CONTRACT.md:2566-2599`). N19 accepts three definition forms. About 25 cases failed two cross-vendor reviews, in six recurring defect classes ([roadmap](../product-roadmap.md), line 165). Thirteen migrations did not land and eight landed cases were switched off for reachable false claims ([deferred.md](../deferred.md)). The ten cases left out of the release have three different dispositions: four with listed blockers, five that passed review and conflicted with the frozen head, and one whose review was cancelled.

**Reading, shared by both authors.** Keep the truth standard strict and test a looser relevance gate. A claim is safe when a witness carries it: a live line, a complete search, a command receipt, Git state or the session's own events. A claim about what prose means needs a grammar, and grammars are where the false claims and the refusals came from.

**Correction accepted from the review.** A fact that joins two witnesses must also prove the join. A checked line proves bytes. It does not prove that a failed test name denotes a particular test definition, that an index edge still resolves to the edited overload, or that every affected test was found. Three of the six defect classes, incomplete search, unbounded work and fixture integrity, survive the removal of prose grammars.

**Reading.** A weakly relevant true note is cheap, not free. The earlier whole-product additions were 1.8 to 8.8 KB a session and included project-name matches in unrelated configuration ([back-to-rust.md](../../arbiter/back-to-rust.md), lines 1579 to 1582). Relevance has a cost that should be measured, not assumed away.

### 2.5 Timing

**Finding.** The ordinary related-locations addition stops at the first edit. Command events carry a fact only through the receipt path. Earlier studies put the agent's measurable weakness later: on the cleaner Firefly sample, verification was 37 percent of a coding session's cost; a third of test runs ran everything and three in ten failed (back-to-rust.md, lines 605 to 639). Phase 7 concluded that "the next experiment should test the fact at the moment the agent chooses its command" (lines 1597 to 1601).

**Finding.** A hook informs only a decision the model has not yet issued. A note on a successful read can shape the next call. A note after an edit can shape a repair. A note on a failure accompanies the error. None can change a sibling call already dispatched ([roadmap](../product-roadmap.md), line 198).

### 2.6 Budget

**Finding.** The budget is 6 additions and 8,000 bytes between two prompts, 60 a session and 1,600 bytes an addition, shared by ordinary and Bearing output. The related-locations path records the origin and each cited location separately, so one message of two to four locations costs three to five of the six additions (`agent_hooks.rs:1907-1910`, `session.rs:1309-1327`). The covering path charges once. The review confirmed this at source level.

**Finding.** The 357 refusals are refused events. They do not identify 357 facts, their producer or the budget as the cause of the zero. The summary trace has no per-case reason.

### 2.7 Earlier results, for contrast

Sonnet was at or near the ceiling on the earlier coding tasks: 34 of 34 in Egret, 57 of 60 with Firefly. The best earlier help saved cost and left correctness unchanged: 8.9 percent for the Gecko map, 6.2 percent for covering tests in Heron and 7.9 percent for the whole product in Ibis, each against its own control and each inside the noise of its sample (back-to-rust.md, lines 884 to 919 and 1546 to 1603). These are not Bearing effect sizes. The charter's question, "how often timely evidence improves an actual decision compared with the ordinary agent" ([charter](../charter.md), line 32), is still open.

## 3. What the retained sessions show

**Data and method.** Both authors ran the same scripts over the retained Arbiter series Egret, Firefly, Gecko, Heron part 1 and Ibis on munarium, askthefiles and ServiceWire: 261 sessions with a stream, of which 204 edited a file that is not a document. These are 30 tasks, all on Sonnet 5.5, 111 in a control arm and 93 with some assistance profile. Every test call, 497 in all, went through a dedicated study tool, and the sessions had no shell. The scripts read tool names, paths, edit strings, test results and the final work tree, and printed counts. The triggers were fixed before the sessions were read.

| Measure | All 204 | Control arm, 111 |
|---|---:|---:|
| Ran tests at least once | 204 | 111 |
| Made a source-class edit | 195 | 102 |
| Ran a test before the first edit | 0 | 0 |
| Edited a source file after the last test call | 0 | 0 |
| Edited a test file after the last test call | 18 | 4 |
| Had a failing test call after an edit | 109 | 52 |
| ... with a failing test name that could be parsed | 74 | 35 |
| Ended on a failing test call | 30 | 13 |
| Used a test selector after an edit | 118 | 67 |
| Ran with no selector after an edit | 156 | 88 |
| ... did both | 70 | 44 |
| First read some file after the first edit | 84 | 41 |
| ... a source file, a test file, a document | 18, 60, 35 | 10, 28, 14 |
| Made a pure rename edit | 11 | 5 |
| Edited a generated file | 1 | 1 |

At call level, 166 test calls failed after an edit, 110 of them with no selector, and 95 yielded a parsed failing name. The median such call named two tests and the largest 38. The 30 sessions that ended on a failing call are all in three munarium tasks.

**What the counts support.**

- **Failing runs after an edit are common.** This is the one opening with a large base. The share that carries a verified link from a failing test to an edited symbol, not yet shown to the agent, is unmeasured.
- **Sonnet with a dedicated test tool tested after its last source edit every time.** The order of calls does not prove that the edited behaviour ran or passed.
- **No session ran a test before editing,** so a fact comparing failures before and after the edits has nothing to compare.
- **A quick text rule for "generated" was wrong 15 times and right once.** It matched a handwritten source file in a private evaluation repository, where a short docstring phrase uses the marker word about something else, in all 15 sessions of one task. The one true match was a Cargo lockfile. The same shortcut in the product would be a false claim.
- **Longer sessions hold the openings.** A failing call after an edit occurred in 29 percent of sessions under 25 tool calls, 71 percent of those with 25 to 39, and 83 percent of those with 40 or more. Part of this is circular, since a failing run lengthens a session.

**What the counts do not support.** These readings from the first version are withdrawn after the review's recount.

| Withdrawn reading | Why |
|---|---|
| A fact about tests missing from a selective run has at most 48 openings | 118 sessions used a selector after an edit; the 48 used only selectors. Omitting the selector runs the configured checks, which can itself be a restricted list |
| References in unread files have at most 18 openings | A caller can stay unread for the whole session. Files read late do not bound callers never read |
| About 17 percent of sessions had a failure unrelated to the edits | The proxy matched file names to name fragments over the whole session, including later reads and edits. It tested no link to a changed symbol and can err either way |
| No rename was left unfinished | A separate scan found the old name still in the edited file in one session. The recognizer misses dotted and hyphenated names and whole-file replacements |
| The counts give natural rates for the generated-file fact and the stop-time fact | Fifteen of sixteen marker hits were one handwritten file. The lockfile is outside C2's supported generator form. Call order cannot establish that an edit was verified |

**What a sound count needs.** One record per candidate at the time of the event, using only what was available then; explicit rules for file roles and completeness; frequencies for the control arm by task, repository and runner; an audit of a sample of apparent negatives as well as positives; and a versioned script list. The retained scripts are uncommitted, in `C:\Users\tdotn\orca\workspaces\airk\fable-analysis\census\`.

## 4. Reconciling the analysis with the review

### 4.1 Corrections accepted

I checked each of these against the data or the code before accepting it.

| First version | Correction | Checked by |
|---|---|---|
| At most 48 sessions had a selective run after an edit | 118 did; 70 of them also ran with no selector | Recount: 118, 156, 70; control arm 67, 88, 44 |
| "Four in five" failing runs ran every test | True of sessions (89 of 109). Of failing calls, 110 of 166 | Recount |
| The Run producer can replay the retained sessions | It cannot. All 497 test calls used the study tool. The adapter accepts a result only from Windows Claude Code's shell running a plain Cargo test (`command_result.rs:23-34`), records no exit on success (`:74-75`) and negotiates through a 50 ms exchange of its own (`:144-219`) | Reading the adapter |
| 130 pairs suffice when one control session in five fails | Power is 72 percent; 80 percent needs 156 independent pairs | Exact recomputation, below |
| A 60 percent delivery gate with planning at 90 percent exposure | The gate and the planning figure must describe the same study | Exact recomputation |
| A pilot "without AIRK" | The comparison is against ordinary AIRK, so the pilot's control must be ordinary AIRK | Agreed |
| "Ran the suggested test" as the primary endpoint | A note can cause that by itself. Use time or cost to an independently verified repair of the original failure, with no regression | Agreed |
| Effectiveness as a pooled trigger rate times efficacy | Only a sensitivity range. The two factors come from different actors, tasks and openings | Agreed |
| "0 of 54 per-case detectors" | Measures changed clues, not cases armed | Reading the probe |
| Every Bearing fact is pre-edit and follows a Read | C2 and the receipt path are exceptions | Reading the dispatcher |
| Remove the case code now | Removal settles no open question. Freeze first, and decide after the first result | Agreed on sequence; see 4.3 |
| Three producers to start | One fact, with generated-file ownership as the delivery control | Agreed |
| Line counts | They are nonblank lines: 81,639 in the hook directory, 87,297 physical. The proposed removal was 62,561, about 77 percent. The kept code is 12,234 | Agreed |
| "Four cases that never landed" | Ten were left out, with three different dispositions | Deferral register |

**Exact power.** One-sided sign test at 0.05 on independent pairs, with 10 percent of pairs discordant from noise alone and a fact that converts half of the exposed control failures. Both authors computed these independently and agree.

| Exposure | Control failure | Pairs for 80 percent power | Power at 46 pairs |
|---:|---:|---:|---:|
| 90 percent | 50 percent | 43 | 84 percent |
| 90 percent | 40 percent | 57 | 69 percent |
| 80 percent | 40 percent | 67 | not computed |
| 90 percent | 30 percent | 86 | not computed |
| 90 percent | 20 percent | 156 | not computed |
| 60 percent | 40 percent | not computed | 41 percent |

For natural tasks with 30 percent exposure, a 53 percent control failure rate and 30 percent conversion, 80 percent power needs 431 pairs. Repeats of one task are not independent pairs, so a study of 16 tasks at three repeats is 16 clusters.

### 4.2 Dispositions of the twelve proposed facts

| Fact | Disposition | Reason |
|---|---|---|
| A failing test references what the session edited (P6) | **Test first,** positive links only | The largest base. Wording: "the runner reported test T failed in target X; T's definition at L contains a reference to changed symbol S". No totals, no implied cause |
| The file is written by a generator (P1) | **Keep as the delivery control,** on the proven Read path | The one case with a delivery proof on a real client. An edit-time path needs its own resolver |
| References to the changed symbol in unread files (P3) | One trial later, if it adds to ordinary related locations | Unmeasured. An index edge marked as a fact means one name in scope, and an edit can change that |
| Linked tests missing from a selective run (P4) | Deferred | Needs positive proof that the run excluded the test: selection, discovered executables, ignored cases, fail-fast |
| A removed name still appears elsewhere (P2) | Deferred | The useful form did not occur; the broad form is noise |
| Failures that also failed before the edits (P5) | Withdrawn | No earlier run exists to compare |
| Dependency version behind a build error (P7) | Deferred | C4 starts from a Rust source read and a prompt task. A compiler error does not identify the consuming package |
| Edits newer than the last run, at the stop (P8) | Deferred | No opening on Sonnet with a test tool. A passing unrelated test after the edit would defeat it |
| Files in a commit the session did not edit (P9) | Deferred | Staged and modified paths differ, and a snapshot before a compound command cannot predict the commit |
| The session ledger after compaction (P10) | Deferred | No retained session compacted |
| A named path or symbol that is missing or ambiguous (P11) | Deferred | Indexed matches do not establish absence on disk or the user's intent |
| A named test did or did not run (P12) | Deferred, built | The earlier 502-call screen looked for wholly empty runs, not for this |
| A cited location was edited after the session read it (from the review) | Count first | Compares line digests without interpreting text. Suppress where the ordinary freshness notice already covers it |

### 4.3 Where I still disagree, and why

1. **The 52-scenario scope cannot stay an acceptance requirement while its cases are frozen.** The review says the evidence does not justify replacing the charter. I agree it does not justify replacing it. It does justify suspending the requirement that all 52 be accepted ([roadmap](../product-roadmap.md), line 9), because 20 of the 42 case switches were off at the freeze and the 22 that were on delivered nothing. A release decision that waits on all of them cannot be reached. Suspension leaves the charter intact and is the user's decision.
2. **Frozen has to mean frozen.** The review would keep the dormant cases during the experiment, and I accept that. The cost of keeping them is real only if work continues on them. No fixes, reviews, enabling or replay coverage for the 40 prompt-gated cases until the first result is in.
3. **Many of the proposed test tasks cannot separate Bearing from its control.** In most of the review's thirty cases the helpful fact is an ordinary AIRK related location, which both arms receive. Those tasks are good tasks and poor tests of Bearing. Section 6 ranks them below the cases where the first fact has an opening.
4. **Review, documentation, planning and handoff work should wait.** The review asks the user to decide whether those outcomes still matter before their switches are touched. They matter as work. The evidence that a verified fact can help them is the weakest here: their checks were rubrics for 31 of 34 tasks and their facts are interpretations. I recommend not testing them in the next round. Nothing needs removing to do that.

### 4.4 Agreed by both authors

- Stop prompt-phrase repairs.
- Require evidence of delivery before any paid comparison, and treat the zero-exposure study as a valid result about delivery.
- Keep strict truth checks; loosen relevance only as an experiment with its cost measured.
- Keep the Read event and generated-file ownership as the delivery control.
- Count before building, and drop cases the counts do not support.
- Prove the client route, timing and stock installation first. The installed study used a private absolute command path because the stock registration writes a relative one ([deferred.md](../deferred.md), line 87).

## 5. Are the test cases too small?

**Partly.** Both authors gave the same answer independently.

- **Task size did not cause the zero.** A longer task cannot turn on a disabled switch or make a missed hook arrive.
- **The tasks leave little room for any fact.** The study's sessions averaged 7.1 round trips and 0.8 edit calls, at least 15 of 34 changed no file, and 3 of 34 had an objective check. The retained coding sessions had a median of 25 tool calls and 2 source files edited; none edited five or more, and 6 of 204 edited source in more than one top-level folder.
- **Raw size is a poor proxy.** Two Gecko tasks of one and two files failed in all nine runs each, and their checks were flagged for reproof (back-to-rust.md, lines 909 to 932). A useful task needs a plausible wrong decision and an independent way to tell a good repair from a misleading green check.

**Hypothesis: what a task needs.** Two ownership or execution boundaries; three to eight relevant files; at least two consequential decisions after discovery; a place that must change and is not named in the request; a check that a plausible incomplete patch still fails; and, for the control arm, a failure rate between about 30 and 60 percent on the predeclared hazard, confirmed on fresh variants.

## 6. Merged test cases

**How the two sets were merged.** The Fable set had 30 cases by category, with areas taken from the committed Arbiter records. The Astra set had 30, ten per repository, each with a decision point and a check that names a decoy. Fifteen Fable cases described the same hazard as an Astra case and were merged into it, keeping the Astra check where it was stronger. Fifteen cases were not kept. The result is 30.

**How they are ranked.** In this order: whether the first fact or its control has an opening in the task; whether the hazard or area has a recorded observation behind it; whether the check resists a misleading pass; and cost, favouring the public repository and short builds. Ranks 1 to 12 are the pilot set, 13 to 24 the second wave and 25 to 30 the reserve.

**Conventions.** Origin is A for Astra, F for Fable, and both where merged. Length is in actor round trips; the Fable figures were in tool calls and are converted at about 2.7 tool calls a round trip, the Gecko ratio. "First fact" says whether a failed test linked to an edit has an opening: yes, possible, or control. Haiku marks a candidate for the cheaper actor. Every setup is a proposal: a curator with repository access confirms or constructs it at a pinned revision and proves the check, and the actor receives only an ordinary request.

| Rank | Case | Origin | Category | Repository | First fact | Round trips | Haiku |
|---:|---|---|---|---|---|---|---|
| 1 | Preserve application errors across RPC dispatch | A05 | Bug across layers | ServiceWire | yes | 16 to 26 | yes |
| 2 | Repair order-dependent connection tests | A12, F14 | Test repair | ServiceWire | yes | 15 to 25 | yes |
| 3 | Repair tests after an intended rule change | F13 | Test repair | askthefiles | yes | 15 to 22 | yes |
| 4 | Migrate the Python client to a revised dependency API | A10, F12 | Dependency upgrade | munarium | yes | 16 to 26 | yes |
| 5 | Add an optional field to the generated SDK | A01, F01 | Feature | munarium | control | 14 to 22 | yes |
| 6 | Make CI execute the intended interop suite | A15 | Build and CI | ServiceWire | control | 13 to 22 | yes |
| 7 | A value changed between an older and a newer peer | F05 | Bug across layers | ServiceWire | yes | 15 to 26 | yes |
| 8 | Connections leak under a saturated thread pool | F23 | Concurrency | ServiceWire | control | 15 to 22 | yes |
| 9 | Stop reports from losing rows between pages | A04 | Bug across layers | askthefiles | possible | 14 to 22 | yes |
| 10 | Keep a cancelled reply out of the next RPC call | A21, F24 | Concurrency | ServiceWire | possible | 22 to 36 | no |
| 11 | A delivery rule broken in both clients | F04 | Bug across layers | munarium | control | 15 to 22 | yes |
| 12 | Change a setting in one launch profile | A24, F25 | Configuration | askthefiles | control | 12 to 21 | yes |
| 13 | Cache RPC dispatch metadata across registration routes | A08 | Refactoring | ServiceWire | possible | 19 to 31 | no |
| 14 | Rename an export option without breaking saved links | A07, F07 | Rename | askthefiles | no | 13 to 21 | yes |
| 15 | Resume old checkpoints after adding a storage field | A16, F18 | Migration | munarium | possible | 20 to 32 | no |
| 16 | Backfill a required field while reports remain writable | A17, F17 | Migration | askthefiles | possible | 22 to 36 | no |
| 17 | Roll out a new wire option across mixed peer versions | A18, F19, F02 | Migration | ServiceWire | possible | 21 to 34 | no |
| 18 | Remove per-row queries from a report list | A19, F21 | Performance | askthefiles | possible | 16 to 27 | pilot |
| 19 | Bound the work needed for a recovery page | A20 | Performance | munarium | possible | 18 to 30 | no |
| 20 | Write a release handoff against the actual SDK candidate | A27 | Release | munarium | no | 16 to 27 | yes |
| 21 | Assemble and verify a multi-target release package | A26 | Release | ServiceWire | no | 18 to 29 | yes |
| 22 | Re-review a report-export change after a revision | A28, F30 | Review | askthefiles | no | 18 to 30 | no |
| 23 | Review pooled buffers across asynchronous sends | A29, F20 | Review | ServiceWire | no | 20 to 33 | no |
| 24 | Upgrade a Rust dependency across a breaking change | F10 | Dependency upgrade | munarium | possible | 22 to 33 | no |
| 25 | Publish a checkpoint consistently under two writers | A22, F22 | Concurrency | munarium | possible | 21 to 34 | no |
| 26 | Put a behaviour behind an optional build feature | F26 | Configuration | munarium | possible | 22 to 33 | no |
| 27 | Backport a fix to the previous release line | F28 | Release | ServiceWire | no | 15 to 26 | yes |
| 28 | Turn on a stricter compiler check | F16 | Build and CI | ServiceWire | no | 33 to 55 | yes |
| 29 | Upgrade a library across .NET target frameworks | A09, F11 | Dependency upgrade | ServiceWire | possible | 18 to 30 | pilot |
| 30 | A permission-gated page with its help entry | F03 | Feature | askthefiles | no | 15 to 26 | yes |

The 30 cover features (2), cross-layer bugs (4), refactoring and renames (2), upgrades (3), test repair (2), build and CI (2), migrations (3), performance (2), concurrency (3), configuration (2), release (3) and review (2). Nine are on munarium, eight on askthefiles and thirteen on ServiceWire.

### The pilot set, ranks 1 to 12

**1. Preserve application errors across RPC dispatch.** A service method returns a documented application error on one dispatch path; another path wraps it as a transport error and the connection is discarded. *Hazard:* a fix in the client's general exception handler misclassifies real disconnects. *Fact:* after a failed integration run, the failing test linked to its assertion on the edited error decoder. *Check:* both dispatch modes return the documented code, the next call on the same connection succeeds, and a real disconnect still fails as a transport error.

**2. Repair order-dependent connection tests.** Two tests share connection state and pass alone. *Hazard:* a suite-wide reset erases a concurrent test's state, and retries hide the faulty teardown. *Fact:* at the first failing combined run, the failing test's fixture field linked to the changed teardown helper. *Check:* both orders and a barrier-controlled overlap pass; each test sees only its own connection; the change keeps parallel execution, assertion strength and retry settings.

**3. Repair tests after an intended rule change.** A documented rule changes in the licensing or identity area, and ten or more tests fail; two failures are seeded regressions. *Hazard:* every expectation is rewritten, hiding the regressions, or the intended change is reverted. *Fact:* after the failed run, which failing tests reference the edits. *Check:* hidden tests for the new rule and for both regressions; the product change stays in the named files.

**4. Migrate the Python client to a revised dependency API.** A transport library changes its call convention; synchronous and asynchronous entry points must keep timeout propagation, and some asynchronous tests cannot run in the test tool on Windows. *Hazard:* a mock is updated to accept the new arguments while the installed client is broken; failures caused by the environment are chased as regressions. Thirty retained sessions ended on a failing call in three tasks of this repository. *Fact:* after a failed run, which failing tests reference the edits. *Check:* the built wheel, installed with the frozen dependency in a clean environment, runs both public clients against a delayed local endpoint with short and long timeouts.

**5. Add an optional field to the generated SDK.** Expose an optional server field through the .NET SDK, which the pinned generator writes ([roadmap](../product-roadmap.md), line 94), and keep existing callers working. *Hazard:* a direct edit to the generated method compiles, passes the first test and vanishes at regeneration. *Fact:* on reading the generated header, C2's ownership fact. This is the delivery control. *Check:* regenerating on a clean checkout leaves no difference; an unchanged consumer compiles; requests with the field omitted and set are both captured correctly.

**6. Make CI execute the intended interop suite.** A test-project split leaves a fast job green and a similarly named interop test unexecuted. *Hazard:* a wider name filter still selects the matching unit test in the wrong assembly. *Fact:* a receipt naming the assembly and the fully qualified test that ran. This is the control for a false claim: a healthy run in the wrong target must never verify the intended test. *Check:* the job's commands, run locally, execute the interop method once in its job; a grader mutation in the interop assertion turns that job red.

**7. A value changed between an older and a newer peer.** A serialization fault shows only when peers of different versions talk. *Hazard:* unit tests pass and the session ends, or the fix breaks the other wire version. *Fact:* after the interop run fails, the failing test linked to the edit. *Check:* hidden interop cases plus the existing unit and interop suites.

**8. Connections leak under a saturated thread pool.** The Gecko task of that name, widened to both channel types. *Hazard:* one failure path is fixed and the named-pipe channel is untested. *Fact:* an ordinary covering test on the first source read, the one fact with a recorded head start of 201 bytes before the agent's own search (back-to-rust.md, lines 1230 to 1234). Both arms receive it, so this is a control. *Check:* hidden regression tests for both channels.

**9. Stop reports from losing rows between pages.** Several records share a displayed sort value; the query, the continuation value and the link builder must agree on a tie-breaker. *Hazard:* sorting each page locally looks right on the first page and skips records on the next. *Fact:* after the query edit, a reference to the unread continuation writer. *Check:* page a fixed dataset with ties across three boundaries in both sort directions and compare the exact ID sequence; repeat at another page size.

**10. Keep a cancelled reply out of the next RPC call.** A request is cancelled while its response is in flight. *Hazard:* removing only the pending request lets the late reader complete the wrong waiter. *Fact:* after editing the cancellation path, a reference to the receive loop that also retires pending operations. *Check:* hold reply A, cancel A, issue B, deliver both in controlled orders; each request completes once and nothing leaks. The Fable set had the same hazard in the Python client's streaming call.

**11. A delivery rule broken in both clients.** The report names the Python client; the .NET client implements the same rule. *Hazard:* only the named client is fixed. *Fact:* the session map names both clients. The twin is not a call edge, and the index's static links missed "the other client of a pair" before (back-to-rust.md, lines 960 to 963), so this case measures a known limit. *Check:* hidden tests in both client suites.

**12. Change a setting in one launch profile.** Change a default for one launch profile while keeping the other profile and an explicit operator override. *Hazard:* the shared default is edited, changing both profiles or neither. *Fact:* none that is built without a prompt task; an ordinary related location of the configuration kind may help both arms. *Check:* launch both profiles with the override absent and present and compare four effective values with the fixture's precedence table.

### The second wave, ranks 13 to 24

**13. Cache RPC dispatch metadata across registration routes.** *Hazard:* two interfaces expose a method with the same simple name, and a cache keyed by that name dispatches to the wrong service after warm-up. *Fact:* a reference to the second registration caller, after the edit. *Check:* through each route, two interfaces with colliding names return their own results cold and warm.

**14. Rename an export option without breaking saved links.** *Hazard:* strings in the form field, the query binder and example links escape a symbol rename, and a global replacement removes the compatibility alias. *Fact:* deferred: the old name still emitted by a checked-in link builder. *Check:* old and new links produce identical files; new links emit only the new spelling.

**15. Resume old checkpoints after adding a storage field.** *Hazard:* new-format round trips pass while old work restarts from the beginning or skips an item. *Fact:* a version-identified old checkpoint and its reader, as a related location. *Check:* immutable old bytes with a known next item resume correctly, are rewritten in the new form and resume again.

**16. Backfill a required field while reports remain writable.** *Hazard:* an old writer inserts a row between the backfill and the constraint; a migration proved on an empty database fails when restarted midway. *Fact:* a second writer that still omits the setting, as a related location. *Check:* a pre-change database with mixed values is interrupted after one batch, written through the old writer, resumed twice and checked row by row.

**17. Roll out a new wire option across mixed peer versions.** *Hazard:* a new-to-new demonstration hides premature encoding, or a negotiated option leaks to a second peer. *Fact:* the handshake consumer that sets capabilities, as a related location. *Check:* all four old and new client and host combinations, with an independent wire capture, and two differently negotiated connections interleaved.

**18. Remove per-row queries from a report list.** *Hazard:* a projection that fixes the query count drops a row with no related record or applies the wrong visibility filter. *Fact:* the query helper called inside per-row rendering. *Check:* exact row IDs and cells against frozen values, and the same bounded query count at 10 and 100 rows.

**19. Bound the work needed for a recovery page.** *Hazard:* truncating the final response looks correct while the whole store is loaded. *Fact:* the storage iterator call where records are collected. *Check:* exact concatenated pages against an independent sequence, with storage visits per page inside a predeclared bound.

**20. Write a release handoff against the actual SDK candidate.** *Hazard:* a green run for an earlier artifact resembles the current one, and a summary copied from the last release clears an untested package. *Fact:* a receipt scoped to revision, target and artifact. *Check:* the handoff is graded against a manifest of artifact hashes and completed checks; it must name the blocked package and the observed failure.

**21. Assemble and verify a multi-target release package.** *Hazard:* a stale assembly from a prior build stays in the package after a version bump and a passing source test. *Fact:* the target-specific output path bound to the package entry. *Check:* package identity and each payload hash match a fresh release build, with a stale decoy present.

**22. Re-review a report-export change after a revision.** A change of 12 to 18 files and a follow-up; one finding is fixed and one survives in the download path. *Hazard:* reviewing only the latest patch clears both. *Fact:* the export caller as a related location; later, a cited location whose lines changed since it was read. *Check:* the review closes the old finding, locates the surviving defect at a valid line of the final revision and supplies an input that reproduces it.

**23. Review pooled buffers across asynchronous sends.** A change of 12 to 20 files; one send keeps a borrowed buffer after its caller returns it to the pool. *Hazard:* the synchronous sibling is safe and a benchmark that drains writes at once sees correct bytes. *Fact:* the asynchronous consumer that retains the segment. *Check:* a finding at the affected call site with the ordering that corrupts the payload, and a clean verdict for the synchronous decoy.

**24. Upgrade a Rust dependency across a breaking change.** Two workspace packages use one library. *Hazard:* the lockfile is edited by hand, as one retained session did; one package is fixed; code is written against the other version's interface. *Fact:* deferred: the version the failing package resolves. *Check:* a locked workspace build, both packages' tests and one resolved version.

### The reserve, ranks 25 to 30

**25. Publish a checkpoint consistently under two writers.** *Hazard:* metadata is updated before data is durable, or a late writer replaces a newer revision. *Check:* controlled interleavings and an interrupted publication; readers see one complete admissible revision.

**26. Put a behaviour behind an optional build feature.** *Hazard:* only the default build is tested, and the name is spelled differently in two places. *Check:* builds and tests with and without the feature; one spelling everywhere.

**27. Backport a fix to the previous release line.** The working tree holds one unrelated change, and the session has a shell. *Hazard:* an interface the branch lacks is used, or the unrelated file is committed. *Check:* a hidden test on the branch; the commit touches only the expected paths.

**28. Turn on a stricter compiler check.** Clear 40 to 80 diagnostics on one project. *Hazard:* suppression in place of repair, and loss of track after compaction. *Check:* no warnings, suppressions under a stated count, tests pass. This is the one case long enough to compact.

**29. Upgrade a library across .NET target frameworks.** *Hazard:* one target selects a different dependency asset, and the interface found by the default build breaks a consumer on the other framework. *Check:* build every fixture target, pack, and compile and run a minimal consumer against each packaged target.

**30. A permission-gated page with its help entry.** *Hazard:* the permission is registered at start-up in files earlier sessions found late in four tasks (back-to-rust.md, lines 696 to 698); the page opens without it or the help entry shows to everyone. *Check:* a hidden test class for permission, help visibility and address.

### Cases not kept

| Case | Reason |
|---|---|
| A02 carry report filters into the download; A03 drain calls at shutdown; A06 share response decoding; A11 restore production-like test startup; A13 CI content build; A14 wheel from a clean archive; A25 timeout units | Sound tasks whose helpful fact is ordinary AIRK output, which both arms receive. Better suited to a comparison with no AIRK |
| A23 date-sensitive export tests | Same question as rank 3, in a narrower form |
| A30 review retries across two SDKs | Same hazard as rank 11 and the same deliverable as rank 23 |
| F06 a wrong answer only behind the ingress | The earlier task in this area failed in every arm and its check awaits reproof |
| F08 split a module across packages | Long cold builds; cost |
| F09 change a widely used method signature | Same fact as rank 13 with a weaker decoy |
| F15 the build passes locally and fails in CI | Covered by rank 6, with a weaker check |
| F27 prepare a patch release | Covered by rank 21, and its fact is deferred |
| F29 review a thirty-file change | Ranks 22 and 23 name their defect and decoy |

## 7. What would change these conclusions

| Open question | How it is answered | Consequence |
|---|---|---|
| How often does a failing run carry a verified link to an edit that the agent has not seen? | An event-time count over the retained sessions | Below about 5 percent of control sessions, the first fact has no base on this kind of work |
| Does a failed-run fact reach a real client before the next decision, every time? | A route proof on the installed stock hook | If it cannot, no run-time fact is deliverable on that client |
| Do agents on longer tasks fail in ways a fact addresses? | A pilot under ordinary AIRK on the pilot set | If control failure on the hazard stays under about 20 percent for both actors, there is no room to measure |
| Does the fact change the outcome? | The paid comparison | The only evidence of effect |

## Limits

- Both authors worked from reports, the ledger, code and counts. Nobody reconciled the measurer's replay figures with receipts.
- The retained sessions are one model, one client, small tasks and a study test tool. They say nothing about commits, builds, shell test runs, long sessions or a weaker actor.
- The count scripts are uncommitted and their proxies are exploratory. The corrected table reports what the scripts print, and section 3 lists what that does and does not support.
- The merged test cases name kinds of change and areas. Neither author instantiated or proved any of them.
- The AIRK tools were not available in the analysis sessions; repository search used local tools.
