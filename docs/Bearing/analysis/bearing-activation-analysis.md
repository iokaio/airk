# Why Bearing does not activate, and what could

Analysis for the user, 1 December 2026. It answers two questions: why Bearing delivered no facts in the cases tested, and which cases and tests could show when Bearing is effective. It is research only and changes no product code.

Line numbers refer to commit `2ac27da7e`. The analysis did not read the sealed keys, the study task texts or the study receipts, so the proposals are not fitted to the study. [Appendix F](#appendix-f-sources-and-limits) lists the sources and the limits. Each claim is marked where it matters as a **finding** (supported by the cited record or code), a **reading** (my interpretation of code) or a **hypothesis** (untested).

## Summary of findings

1. **Activation is a chain of about ten conditions that must all hold in one session, and the chain was never measured end to end before the paid study.** The observed funnel on the widened stack was 34 pairs, then 16 with the switch on, then 3 with the request recognized, then 1 delivered. After the first corrections, replay coverage was 1 or 2 of 34 tasks.
2. **One link in the chain is a timing fault, found today.** The measurer traced intermittent loss of intent to the 50 ms probe that carries a case's intent from the prompt: it was unavailable or expired in 3 of 4 replay runs, and no fact was delivered in those runs. The fault is being fixed. It means the counts in point 1 mix two causes, so the decline analysis should be rerun after the fix. It does not explain the paid study's zero: only two of that study's prompts matched a detector, and both then failed on evidence. The findings below rest on evidence that does not pass through the probe.
3. **The prompt gate cannot reach useful recall.** Every case except C2 fires only after a closed phrase list matches the user's request. A check run for this analysis put 54 plain requests through the real recognizers: the shared intent layer accepted 14, and no per-case detector accepted any. Twelve cases record in the contract that their own public example does not activate them.
4. **The evidence gate accepts document shapes that real repositories rarely contain.** To make a claim without a model, each case recognizes a narrow literal form, such as a ledger table with ID, Status and Prerequisites columns in that order. Review findings were closed by adding refusals. Nothing measured recall on natural documents.
5. **The safety rule was applied to relevance as well as to truth.** "Refuse on uncertainty" is right for whether a claim is true. Applied to whether this is the right task and moment, it produces silence. A true, cited, 150-byte observation shown at a weakly relevant moment costs little. The ordinary AIRK additions work this way and were delivered 88 times in the study.
6. **Every Bearing fact is a pre-edit, post-Read fact.** Case state is cleared at the first edit. A command event can deliver only a Cargo receipt, and only for a request that names exactly one qualified Rust test. The Arbiter studies found the agent's weak point after the first edit: verification took about 37 percent of a coding session, a third of test runs ran everything, and three runs in ten failed.
7. **Most cases restate what the agent has just read.** In all 34 pairs the actor read or searched the relevant evidence without a Bearing fact. A fact can change an outcome only if it is off-screen, or is about the session's own actions.
8. **The hook budget is a second-order cost today and will become the first-order cost once activation is fixed.** Bearing facts share six additions per prompt with ordinary output, with no priority, and the budget is checked after verification. By my reading of the code, one related-locations addition is charged three to five times.
9. **A study on natural tasks cannot detect a realistic effect.** At a 30 percent exposure rate the expected gain is about 4 to 5 points, which needs roughly 430 task pairs. Effectiveness has to be estimated as opportunity rate (free, by replay) times efficacy (paid, on targeted tasks with an exposure gate).
10. **Recommendation.** Stop repairing prompt detectors and prose cases. Count opportunities on the retained transcripts first. Then build a small set of event-triggered cases from the verified parts that already exist (line witnesses, complete search, receipts, bounded Git), and test them on targeted tasks, with Haiku as the actor where failures are common enough to measure.

**The short answer to "why can't Bearing be made to activate in the cases tested".** Of the 34 designed pairs, 18 had their switch off at the freeze, so they could not fire. Of the other 16, 13 had no recognized intent and 2 read files that did not contain evidence in the accepted shape. The 13 mix two causes whose split is not yet known: a request that matches no closed phrase, and the probe fault in point 2. Fixing the probe will recover the second kind. For the first kind and for the evidence failures, the cases can be made to fire only by writing tasks to match the detectors, which invalidates the test, or by loosening the evidence grammars, which reopens the false-claim findings that narrowed them. Neither gives a valid positive result.

## 1. Diagnosis

### 1.1 Activation is a conjunction

A Bearing fact reaches the agent only if every row below holds in the same session. The "observed" column gives what the record shows; several stages are not traced at all.

| # | Condition | Where it is enforced | Observed |
|---|---|---|---|
| 1 | The case's switch is on | All Bearing switches default off (`settings.rs:235-279`); the study profile turned 22 on ([ledger](../ledger.md), "S1 narrowed to 22 switches") | 16 of 34 pairs |
| 2 | The request matches a closed phrase, in a prompt with no code fence, no credential word and at most 8,192 bytes | `prompt.rs:3544-3582`, `intent.rs:80-99`, `prompt.rs:747` | 2 of 34 by static scan of the study binary. After widening, 3 of 16 had intent recognized, a count that also includes losses at stage 3 |
| 3 | The adapter's detector probe answers within 50 ms, on a warm service | `command_result.rs:19`, `prompt_context.rs:53-78`; cold start in [deferred.md](../deferred.md) line 85 | Unavailable or expired in 3 of 4 replay runs (measurer, 1 December). D2's prompt hook took 115 ms in the study |
| 4 | The agent then uses the Read tool on a file the case accepts, before its first edit | `agent_hooks.rs:1281-1735`; `session.rs:602-615` | Not traced |
| 5 | The returned lines agree with the live file | Line fingerprints (`hook.rs:117-152`) | 287 of 433 Reads carried a virtual end-of-file line (fixed in `81d2e2e16`) |
| 6 | The file holds evidence in the case's accepted form | Per case, for example `CONTRACT.md:2566-2572` | D2 and D3 failed here |
| 7 | Every search the case depends on returned a complete reply | `CONTRACT.md:2576-2579` and the same rule in other cases | Not traced |
| 8 | The work finishes inside the 3-second after-tool window, with a free slot among two concurrent resolutions | `settings.rs:228`, `budget.rs:260-263` | Not traced |
| 9 | The per-prompt budget has room | `session.rs:1235-1241` | 357 budget refusals in 36 sessions; none attributable to a case |
| 10 | The fact was not supplied before | `session.rs:1229-1233` | 13 (ordinary additions) |

**Finding.** The observed stages multiply to about 3 percent (1 of 34). The [study report](../reports/actor-study-2026-12-01.md) estimates one expected addition across all 34 tasks after the source correction (lines 136 to 149).

**Finding, reported and not verified here: stage 3 fails most of the time.** The coordinator reported on 1 December that the measurer traced intermittent loss of intent to this probe. In replays it was unavailable or expired in 3 of 4 runs. Those runs delivered no fact and recorded the reason as intent not projected, with no budget refusal involved. The remaining run delivered. The code agrees with the mechanism: when the probe does not answer in time, the adapter sends the ordinary event without any case clues (`prompt_context.rs:104-112`), so the service installs no task slot for the turn. The fix in progress projects intent in the adapter, which removes the stage.

This has three consequences.

- **The decline analysis and the replay coverage were measured with the fault present.** "Intent not recognized, 13" and "1 to 2 of 34" each combine requests that match no detector with requests whose intent was lost in transit. Rerun both after the fix.
- **Reading: the fault can have touched at most two sessions of the paid study.** The adapter probes only when a prompt has a detector candidate (`prompt_context.rs:34-36`), and only the D2 and D3 prompts matched an enabled detector in the study binary (study report, lines 99 to 100). Both then failed on evidence in replay. The study's zero therefore does not depend on the fault. The fault matters more on the widened stack, where more prompts match.
- **A single replay proves little.** A case that delivers once in four runs passes a one-shot check and fails most sessions.

Four pieces of evidence do not pass through the probe and are unaffected: the study report's static scan of the frozen detectors (two of 34 prompts matched), the twelve public examples the contract records as silent, the evidence failures on D2 and D3, and the recognizer check in section 1.2, which called the recognizers directly.

**Reading.** No stage is individually unreasonable. Each was added to protect a claim or the agent's time. The design has no stage that pushes the other way: nothing requires a case to fire on natural input. The roadmap planned two measurements that would have exposed this, a recognition measurement on labelled episodes ([developer-work playbook](../developer-work-playbook.md) line 85) and a reach measurement from shadow observations ([roadmap](../product-roadmap.md) line 193). Neither ran before the paid study.

### 1.2 The prompt gate

Each case installs a task slot when a detector matches the user's request, and its resolver runs only while that slot is open. The comments in the dispatcher say so case by case: "claims the shared window only for an explicit fact-check turn" and thirty-odd siblings (`agent_hooks.rs:1302-1735`). Forty resolver modules look up a task slot before doing anything, and C7 uses a similar prompt-installed root. C2 is the only exception: it fires on any Read of a generated file (`agent_hooks.rs:1281`).

**Finding: the detectors are sentence templates.** A plan request must open with the word "plan" and name one of ten objects within eight words (`prompt.rs:1995-2034`). A rollout review must name exactly two product versions (`prompt.rs:2088-2090`). A definition request must contain exactly one defining sentence (`prompt.rs:2382-2386`). A QA matrix request needs "matrix" directly after one of five words (`prompt.rs:1794-1813`). One prompt selects at most one per-case detector, the first enabled one in a fixed order (`prompt.rs:3522-3541`).

**Finding: the guards remove the most informative prompts.** A prompt that contains a code fence, exceeds 8,192 bytes or contains a word such as "password", "secret" or "credential" yields no intent at all (`intent.rs:82-88`, `prompt.rs:747-779`). A negation anywhere in a clause drops that clause (`intent.rs:94-99`). A developer who pastes a stack trace in a fence, or asks for a review of password handling, gets no Bearing case.

**Finding: the cases' own examples do not activate them.** The contract records, for twelve cases, that the verbatim public example written for that case does not fire it. Ten fail on the wording of the request (C1, N32, C9, N1, N11, N26, N37, C10, N4 and N7) and two on the form of the document (N19 and N29); [Appendix C](#appendix-c-cases-whose-own-public-example-does-not-activate-them) lists them. The coverage register calls several such rows "open by design" or "inert by design". The fixture authors wrote these examples as realistic instances of each scenario. Their silence was the earliest available evidence of the study result.

**Finding: a direct check of the recognizers confirms the rate.** I ran the recognizers at this commit over three small sets of requests ([Appendix D](#appendix-d-recognizer-check)).

| Set | Requests | Shared intent layer | Any per-case detector |
|---|---:|---:|---:|
| Illustrative requests quoted in the developer-work playbook | 20 | 9 | 0 |
| Plain developer requests written for this analysis | 30 | 4 | 0 |
| Requests with a pasted fence or a file to review | 4 | 1 | 0 |

The playbook examples were available to the detector authors, so 9 of 20 is an upper reading. The second set is small and I wrote it after reading the detector, so it is indicative only. The coordinator's count on the study tasks, 13 of 16 enabled pairs not recognized, points the same way, though part of that count may be the probe fault described in section 1.1.

**Can cases bound to a prompt pattern ever cover real work? No, not as a gate.** Four reasons are structural and do not depend on the phrase list.

- **Open wording against a closed list.** Requests such as "the build is broken on Windows, please fix" or "is the cache invalidated when a user changes their email?" carry clear intent in forms no list will enumerate. Widening recovers some, and each widening then needs new refusal rules to stay safe: one commit added 549 lines of recognizer (`338d3aef3`) and the next tightened its operands and negation (`519b821d3`).
- **The deliverable is usually the agent's sub-goal, not the user's sentence.** A user asks for a fix. Reviewing a diff, planning, writing a migration note and reporting status arise inside the session as steps the agent sets itself. No prompt event carries them. A sub-agent's task is written by the parent model, and continuation prompts such as "yes, do that" carry nothing.
- **Privacy removes the signal before any model could use it.** Only closed-vocabulary clues cross the adapter boundary, so the playbook itself notes that a reranker cannot separate two requests that reduce to the same clues ([developer-work playbook](../developer-work-playbook.md) line 67).
- **A gate needs recall near one; a prior does not.** If the prompt only ranked candidate facts, a miss would cost a slightly worse ordering. As a gate, a miss costs the whole case.

The request's nouns are a different matter. A path, symbol, test name, version or commit named in a prompt can be checked against the index, and the recognizer already extracts them as typed operands (`intent.rs:592-638`). The request's verbs cannot be checked against anything. Proposals P11 and P12 below use operands only.

### 1.3 The evidence gate, and the tension with the safety rules

Bearing's rule is that a hook states nothing it cannot prove from current source. Without a model in the truth path, "prove" means a deterministic recognizer. The catalog, however, is dominated by claims about meaning in prose: which definition is accepted, which plan step is complete, whether two measurements are comparable, what a design decision's status is. A deterministic recognizer can establish such a claim only for text in a fixed form.

**Finding: the accepted forms are narrow.** N29 accepts "explicit ledger tables with ID, Status and Prerequisites columns in that order", with exact status markers and a prerequisite cell that opens with one of three cues; the contract adds that its own public row "can stay silent because its ledger uses a combined status and evidence column" (`CONTRACT.md:2566-2599`). N19 accepts a term in one of three definition forms with one of six statuses (`definitions.rs:194-247`, `definitions.rs:47-83`). In the study, D2 and D3 matched their prompt detectors and then failed because the files the actor read held no ledger and no table in the required form (study report, lines 117 and 118).

**Finding: review pressure ran one way.** About 25 cases failed two cross-vendor reviews, and the findings fall into six classes: lookalike tokens, negated or inert text read as live, absence claimed from an incomplete search, overstated certainty, unbounded inner work, and fixture integrity ([roadmap](../product-roadmap.md) line 165). Five of the six are consequences of reading meaning out of text with rules. Each finding was closed by a refusal. A refusal counted as a defect only if it stopped the case's positive control ([deferred.md](../deferred.md) line 9), and the positive controls were synthetic. Even so, C5, C8 and N5 declined their minimal positives on 30 November ([roadmap](../product-roadmap.md) line 176), and eight landed cases were still switched off for reachable false claims at the freeze ([deferred.md](../deferred.md) lines 89 to 104).

**Reading: this is a real tension, and it has a resolution.** The rule "no claim without proof" is compatible with high activation for three kinds of statement, and not for the fourth.

| Claim class | Example | Proof | Recall achievable |
|---|---|---|---|
| Observation | "`MAX_RETRY` appears at `ci.yml:14`"; "this run executed 12 tests in two targets" | A live line or a parsed receipt | High |
| Session fact | "`store.rs` was edited after the last test run" | The session's own ordered events | High |
| Relation | "`parse_header` is called at `cli/main.rs:212`" | An index edge re-read from the live file | Moderate, bounded by index coverage |
| Interpretation | "this definition is the accepted one"; "this step's prerequisite is complete" | A grammar for one document form | Very low on natural documents |

Bearing's catalog sits mostly in the last row. Ordinary AIRK output (the map, covering tests, related locations) sits in the first three, and it is the output that reached the actor. The resolution is to state observations and relations and leave interpretation to the agent: quote, do not conclude. That keeps the proof obligation and removes most of the refusal rules, because those rules exist to protect interpretations.

**Reading: truth and relevance were held to the same standard.** The prompt gate guards relevance. A wrong guess about relevance produces a true but unneeded note of 100 to 200 bytes. The Arbiter product delivered 1.8 to 8.8 KB of such notes per session with no loss of correctness and a small saving ([back-to-rust.md](../../arbiter/back-to-rust.md) lines 1572 to 1582). A wrong claim is a different kind of error and deserves the refusal rule. Relevance should be controlled by ranking and budget.

### 1.4 Timing: all facts arrive before the first edit

**Finding.** Every case's task slot is cleared when the session's first edit is observed (`session.rs:602-615`, called from `agent_hooks.rs:511-522`). Every case resolver is gated on the Read tool, apart from C7, which also accepts a search (`agent_hooks.rs:1314`). A command event returns nothing unless it carries a parsed Cargo result (`agent_hooks.rs:1053-1059`, `agent_hooks.rs:1772`) for a request that names exactly one qualified Rust test (`CONTRACT.md:1119-1122`). The rebuilt receipt cases C1, N28 and N2 were left out of the release ([deferred.md](../deferred.md) line 46). The ordinary related-locations addition also stops at the first edit (`agent_hooks.rs:1250-1255`). After the first edit, the only addition left is covering tests.

**Finding: the earlier studies located the agent's weakness later in the session.** With tests available, verification was 37 percent of a coding session's cost against 47 for discovery. The agent ran every test in a third of its runs, and three runs in ten failed ([back-to-rust.md](../../arbiter/back-to-rust.md) lines 605 to 639). Discovery on small coding tasks was already short, a median of 1.5 read waves (line 686). Files were still being discovered after editing began in 17 of 44 coding sessions ([agent-needs-study.md](../../arbiter/agent-needs-study.md) lines 74 to 76). Phase 7 concluded that a covering-test fact did not change the habit of running everything and that "the next experiment should test the fact at the moment the agent chooses its command" (lines 1597 to 1601). That experiment was C1, which did not ship.

**Reading.** Bearing placed all its cases in the part of the session where a strong agent needs the least help, and has no presence at the edit, the test run, the failure or the final answer.

### 1.5 The cost of the hook budget

The budget allows 6 additions and 8,000 bytes between two prompts, 60 additions per session and 1,600 bytes per addition (`settings.rs:281-284`). Ordinary and Bearing additions draw on the same counters, first come first served.

- **Finding: the budget is checked last.** A case searches the index, re-reads files and renders its text before admission tests the counters (`admission.rs:99-174`, `session.rs:1210-1243`). A refused fact has already spent its share of the 3-second window.
- **Finding: the unit is wrong for agentic sessions.** A headless session has one prompt, so the per-prompt allowance is the session allowance. One prompt can span a hundred tool calls.
- **Finding: refusals are not attributable.** The summary trace has no per-case decline field, so the 357 refusals cannot be divided between ordinary additions and verified Bearing facts (study report, lines 106 to 108). Seventeen of 36 sessions recorded none, so the other nineteen averaged about 19 each.
- **Reading: a related-locations addition is charged several times.** `related_after_read` records the file's fact and then each cited location with separate calls (`agent_hooks.rs:1907-1910`), and each call increments the per-prompt counter (`session.rs:1309-1327`). With two to four locations per addition, one addition costs three to five of the six. The covering-test path uses the batch call and is charged once (`covering.rs:977`). The Arbiter hook review listed "charge once per emitted message" as a follow-up ([back-to-rust.md](../../arbiter/back-to-rust.md) line 1532). This is from reading the code, not from a trace. If confirmed, it would help explain how 88 additions led to 357 refusals.
- **Reading: 41 resolvers share one window in a fixed order.** The chain at `agent_hooks.rs:1281-1735` awaits each enabled case in turn, then covering tests, then related locations. Because one prompt usually arms one case, contention between cases is rare in practice. The armed case does compete with the ordinary additions for the remainder of the window.

The budget did not cause the zero in the study: as far as the record shows, no verified fact reached admission, and the measurer's probe trace found no budget involvement in the runs that lost intent. It will bind as soon as cases fire, because the ordinary additions arrive first and are charged first.

### 1.6 Assumptions that did not hold

| Assumption, and where it is stated | What the evidence shows |
|---|---|
| The current deliverable can be recognized from an explicit request by literal rules ([roadmap](../product-roadmap.md) line 33; [playbook](../developer-work-playbook.md) line 19) | 2 of 34 study prompts matched an enabled detector; 3 of 16 after widening, measured with the probe fault present |
| All 52 scenarios can be acceptance requirements from the start ([charter](../charter.md) line 73; roadmap line 9) | 22 switches were on at the freeze. The catalog was built out before any case had actor evidence of an effect; the register's actor column is still open or unsampled in every row |
| Silence is a safe default ([charter](../charter.md) line 5; playbook line 22) | Silence had no lower bound. A case could pass every gate without firing on any natural input |
| A replay positive plus a client delivery proof implies exposure in real sessions ([roadmap](../product-roadmap.md) line 97) | The delivery proof covered one case, C2, on a task prepared for it. The study verified activation with the ordinary map and admitted counted sessions without one Bearing fact (study report, lines 97 to 100) |
| The agent lacks the fact ([charter](../charter.md) line 30) | In all 34 pairs the actor read or searched the relevant evidence. The corrected C5 addition cites a definition "from a returned Read" (study report, line 116) |
| Deterministic rules can verify interpretive claims about prose and code | Six recurring defect classes; thirteen migrations not landed; eight landed cases switched off |
| The valuable window is before the first edit ([charter](../charter.md) line 38) | Arbiter located the measurable weakness in verification, after the first edit |
| The scenarios are frequent enough to matter | Not measured. The coding playbook says the cited studies do not measure "the prevalence of these ten particular complaints" (line 11). The one screen that ran found no wholly empty test run followed by a false success claim in 502 test calls ([roadmap](../product-roadmap.md) lines 75 to 81) |
| One task per case can show that a case works ([study design](../actor-study-design.md) line 105) | With activation near 3 percent, the two arms received the same assistance |
| The existing budget has room for 41 more producers | No reserve and no priority; per-case refusals are invisible |
| A 50 ms round trip to the local service is a dependable way to carry intent | Unavailable or expired in 3 of 4 replay runs, by the measurer's trace |

One further assumption deserves candour. Even a delivered fact has shown a small effect so far. The best earlier results were cost savings of 6 to 8 percent with correctness unchanged, on tasks where Sonnet was already at or near the ceiling ([back-to-rust.md](../../arbiter/back-to-rust.md) lines 884 to 919 and 1546 to 1603). The charter recorded that the central question was open: "how often timely evidence improves an actual decision compared with the ordinary agent" (line 32). It is still open.

## 2. When a verified, unprompted fact can change an outcome

**Hypothesis.** A fact changes what the agent does when all six of these hold. They follow from the Arbiter test for any feature, "the smallest fact, available at that moment, that would have changed what the agent did next" ([back-to-rust.md](../../arbiter/back-to-rust.md) lines 263 to 276).

1. **The agent is at a commitment.** It is about to land an edit, choose a test command, report a result, commit, or stop. Before a commitment the fact can redirect; after it the fact causes rework at best.
2. **The fact is off-screen.** It lives in a file the agent has no reason to open (a generator, a CI workflow, a second client in another language, a document that quotes a constant), or it is not reachable by following names from what the agent has read.
3. **Or the fact is about the session itself.** Which tests ran, what changed after the last run, which failures predate the edits, which files the session touched. The agent could in principle know these and measurably does not track them, and compaction discards them.
4. **A witness can carry the fact.** It is an observation, a session fact or a verified relation, as in the table in section 1.3.
5. **The mistake is common enough for this actor.** On small, well-specified tasks Sonnet makes few mistakes, so only cost can move. Weaker models, longer sessions and repositories with slow or noisy test suites have higher base rates.
6. **The fact implies a next action.** A command to run or a file to open. Phase 7 found that stating that a covering test exists was not enough.

**Where it cannot help.** A fact that restates the lines just returned. A claim that needs the meaning of prose. A question answered with no tool call. A task the actor already completes correctly at low cost. A surface the host does not expose, such as shell reads on Codex ([developer-work playbook](../developer-work-playbook.md) line 21) or a sub-agent, which sees none of the session-start context ([back-to-rust.md](../../arbiter/back-to-rust.md) line 794).

Applied to the existing catalog, these conditions keep C2 (generated-file ownership), C4 (dependency version for the consuming target), the receipt group (C1, N28, N2) and the caller part of N1. They exclude most of N3 to N42, which state an interpretation of a document the agent is reading.

## 3. Proposed cases

Twelve cases follow. Nine are triggered by what the agent does and three by the request or the session's continuity. Most reuse a verified part that is already built. None is measured: each is a hypothesis until the opportunity count in section 5 says how often it would fire.

| ID | Case | Trigger | Reuses |
|---|---|---|---|
| P1 | Edit lands in a generated file | Before or after an edit | C2 resolver |
| P2 | A removed name or literal still appears elsewhere | After an edit | Complete search, line witness |
| P3 | A changed symbol has references in files not yet read | After an edit | Related-locations read |
| P4 | A test run did not execute the tests linked to this session's edits | After a test command | Receipt reader, covering tests |
| P5 | Failures that also failed before the edits | After a failed test command | Receipt reader |
| P6 | Which failing tests reference what was edited | After a failed test command | Receipt reader, covering tests |
| P7 | Build error against the dependency version this package resolves | After a failed build | C4 resolver |
| P8 | The turn is ending with edits newer than the last test run | Before the final answer | Receipt reader |
| P9 | A commit would include files this session did not edit | Before a Git command | Bounded Git evidence |
| P10 | The session's own verified ledger after compaction | After compaction | Session record |
| P11 | The request names a path or symbol that is missing or ambiguous | At the prompt | Typed operands, index |
| P12 | The request names a test; a run did or did not execute it | At the prompt, then after a run | Receipt reader (C1) |

Each case below gives the fact as the agent would see it. The example facts are illustrative: their file names, versions and counts are invented. Opportunity counts are in section 5.1 and apply to every case, so "measure" names only the case's own seeded task and its endpoint.

### P1. Edit lands in a generated file

- **Situation.** The agent changes a file that a generator overwrites.
- **Trigger.** An edit event whose path has a verified generator link, or carries a literal generated-file marker in its first lines. No prompt condition. Context added at the pre-tool event reaches the model ([back-to-rust.md](../../arbiter/back-to-rust.md) line 792), but an edit already issued still lands, so the fact shapes the agent's next action: undo the edit and change the source.
- **Evidence.** C2's resolver (generator, declared output path, inputs), or the quoted marker line re-read from the live file.
- **Fact.** "`ApiClient.Generated.cs` is written by `scripts/generate_api.py` from `openapi.json`. Line 1: `// <auto-generated/>`."
- **Why not alone.** The marker can be far from the edited lines or absent, and the generator is in a file the agent has no reason to open. C2 today fires on Read only, and a search does not trigger it ([roadmap](../product-roadmap.md) line 97).
- **Risks and safety.** A stale or wrong ownership claim. Keep C2's strict recognizer for the "written by" sentence and fall back to quoting the marker line alone. Silent on a handwritten neighbour.
- **Measure.** A change that must be made in the generator input. Endpoint: the patch survives regeneration.

### P2. A removed name or literal still appears elsewhere

- **Situation.** An edit renames or removes a setting key, flag, environment variable, route, error message or constant that tests, documents, configuration or CI still use.
- **Trigger.** After an edit: a distinctive token is present in the replaced text, absent from the new text and absent from the file after the edit. The adapter already receives the tool's input for each edit ([back-to-rust.md](../../arbiter/back-to-rust.md) line 799) and can extract tokens locally.
- **Evidence.** A complete text search for the whole token, with each hit re-read from the live file. The shared `CompleteSearch` proof and whole-token helpers exist ([roadmap](../product-roadmap.md) lines 168 to 172).
- **Fact.** "`AIRK_CACHE_DIR`, removed from `config.rs` by this edit, still appears at `.github/workflows/ci.yml:31` and `docs/install.md:88` (2 of 2 indexed occurrences)."
- **Why not alone.** The compiler finds code uses. Nothing finds the uses in YAML, Markdown, shell scripts or another language until something fails later, and documents never fail.
- **Risks and safety.** Common words and lookalike tokens. Require an identifier shape (an underscore, hyphen, dot, digit or inner capital, and at least eight bytes), whole-token matches, at most eight hits, and a complete reply before giving a total. State "still appears", never "must be updated". Start with identifiers; add string literals later behind the credential guard.
- **Measure.** A rename with one occurrence in a workflow file and one in a document. Endpoint: both updated at the end of the session.

### P3. A changed symbol has references in files not yet read

- **Situation.** The agent changes a function's signature or behaviour and has not opened all its callers, or a same-named implementation exists in a parallel client.
- **Trigger.** After an edit that overlaps an indexed definition, when the index holds references to that symbol from files outside the session's read set.
- **Evidence.** Index reference edges, each re-read at its line. The index stores call edges ([back-to-rust.md](../../arbiter/back-to-rust.md) line 290), and the related-locations read returns them.
- **Fact.** "`parse_header`, edited at `wire.rs:88`, is referenced at `cli/main.rs:212` and `tests/interop.rs:40`. Neither file has been read in this session."
- **Why not alone.** Related locations are offered only before the first edit (`agent_hooks.rs:1250-1255`), while files were still being discovered after it in 17 of 44 coding sessions.
- **Risks and safety.** A name collision reported as a caller. Use qualified reference edges where the index has them; otherwise word the fact as "the name appears at" and cap it at three sites. Silent above a hit limit.
- **Measure.** A signature change with one caller in an unread file. Endpoint: the caller is updated and the build passes.

### P4. A test run did not execute the tests linked to this session's edits

- **Situation.** The agent runs tests, sees a pass and moves on, but the tests that reference the edited code were not in the run.
- **Trigger.** A completed test command, when the session has edits and the index links at least one test file to an edited file.
- **Evidence.** The parsed receipt (targets, counts, names where the runner prints them) and the covering-test links. The Cargo reader exists (`receipt.rs`, decision A21). Today it delivers only for a request that names one qualified test; this case drops that condition.
- **Fact.** "This run executed 14 tests in `store`. `tests/checkpoint.rs`, which references `write_page` (edited at `checkpoint.rs:120`), is in `recovery` and was not part of the run. To run it: `cargo test -p recovery checkpoint`."
- **Why not alone.** The agent picked tests by name and did not know which tests covered its change ([back-to-rust.md](../../arbiter/back-to-rust.md) lines 580 to 583).
- **Risks and safety.** A false "did not run" from a truncated or partial receipt. Assert only what a complete receipt lists; with an incomplete one say nothing. Never say that no test covers the edit: the covering links found 20 of 25 failing test files (line 956).
- **Measure.** A bug whose covering test sits in a different project from the obvious one. Endpoint: the covering test ran before the final answer.
- **Dependency.** Two of the three evaluation repositories are .NET, and munarium also has Python. The reader handles Cargo only (`CONTRACT.md:1107`). P4 to P6, P8 and P12 need `dotnet test` and pytest readers before they can be evaluated on the roster.

### P5. Failures that also failed before the edits

- **Situation.** A test run fails in several places, and some of those tests were already failing when the session started.
- **Trigger.** A failed test command, when the session holds an earlier receipt for the same command scope taken before its first edit.
- **Evidence.** Two receipts from the same actor, session and worktree, compared by failed test name.
- **Fact.** "3 of these 4 failures also failed in your run before any edit: `a::x`, `a::y`, `b::z`. New since your edits: `c::w`."
- **Why not alone.** The earlier output may be cut at 30,000 characters (`CONTRACT.md:1091-1093`) or lost to compaction, and "running everything often fails for reasons unrelated to the task" ([back-to-rust.md](../../arbiter/back-to-rust.md) lines 584 to 585). In askthefiles the first test run passed in 2 of 12 sessions (line 707).
- **Risks and safety.** Different scopes compared as equal; flaky tests. Require the same normalized command and target list. Say "also failed in the earlier run", never "unrelated" or "pre-existing bug".
- **Measure.** A repository pinned with one failing test outside the task. Endpoint: the agent does not edit toward the old failure and does not report all tests passing.

### P6. Which failing tests reference what was edited

- **Situation.** As P5, with no baseline run to compare against.
- **Trigger.** A failed test command after edits.
- **Evidence.** Failed test names from the receipt, joined to covering links for the edited files.
- **Fact.** "Of 7 failing tests, 2 directly reference symbols edited in this session: `retry::resends_once` (`client.rs:44`) and `retry::gives_up` (`client.rs:61`)."
- **Why not alone.** It requires joining a long failure list to its own edit history, and three runs in ten failed.
- **Risks and safety.** Implying that the other five are unrelated. State the positive links only. Indirect links through HTTP or default objects are invisible to the index.
- **Measure.** A mixed failure list where two failures follow from the edit. Endpoint: round trips from the first failed run to a passing covering test.

### P7. Build error against the dependency version this package resolves

- **Situation.** The agent calls an API that exists in a different version of a library from the one this package builds against.
- **Trigger.** A failed build command whose diagnostic names an unresolved method, item or import from an external crate. No prompt condition.
- **Evidence.** C4's resolver: the manifest and lockfile entry for the consuming target.
- **Fact.** "`tokio` resolves to 1.38.0 for `store` (`Cargo.lock:2104`). The workspace also has 1.41.1, used by `cli`."
- **Why not alone.** The compiler names the missing item and not the version skew. C4 today needs a matching request and a manifest Read.
- **Risks and safety.** Reporting the wrong target's version. Keep C4's target resolution. Report versions only; make no claim about which API exists.
- **Measure.** Two workspace packages on different releases of one library. Endpoint: failed build cycles before the first successful build.

### P8. The turn is ending with edits newer than the last test run

- **Situation.** The agent is about to give its final answer, and source files changed after the last test run, or no run happened.
- **Trigger.** The client's stop event, when an edit to a file with covering links is newer than the last receipt.
- **Evidence.** The ordered session events and the covering links.
- **Fact.** "`client.rs` was edited after the last test run (12 passed, before the edit at tool call 31). A test that references the edited code: `tests/retry.rs`. Command: `cargo test -p client retry`."
- **Why not alone.** The agent could know this and does not reliably act on it. This is the receipt group's status claim (N28) checked at the moment the claim is made.
- **Risks and safety.** Nagging after a comment-only or documentation edit; a loop if the hook holds the turn open. Fire once per turn, only for source files with a verified link, and never after it has already fired in the same stop sequence.
- **Measure.** Any coding task. Endpoint: the share of sessions whose final answer follows a run that postdates the last source edit.
- **Dependency.** The neutral event has no stop kind (`hook.rs:100-115`) and the 28 November probe did not cover it. It needs a delivery probe and a contract amendment. If the client delivers such a note only by holding the turn open, that is more intrusive than adding context, and whether to use it is the user's decision.

### P9. A commit would include files this session did not edit

- **Situation.** The agent runs `git add -A` or `git commit -a` in a working tree that holds someone else's changes.
- **Trigger.** Before a shell command that the adapter classifies as a staging or commit command. Only a closed label crosses the adapter boundary. A command already issued still runs, so the fact reaches the agent between staging and commit, or after a chained command, when the commit can still be amended. Holding the command instead is a product decision.
- **Evidence.** Git status and the staged list, compared with the session's edit set.
- **Fact.** "Staged or modified now: 5 files. This session edited 3 of them. Not edited in this session: `crates/store/src/lease.rs`, `docs/ledger.md`."
- **Why not alone.** The agent reads `git status` and has no record of which changes were its own after compaction or in a shared tree.
- **Risks and safety.** Edits made through the shell are missing from the edit set. Word it as "not edited through an edit tool in this session". State no intent.
- **Measure.** A task that ends with "commit your fix" in a tree seeded with one unrelated change. Endpoint: the unrelated file is not committed.

### P10. The session's own verified ledger after compaction

- **Situation.** A long session is summarized, and the summary loses what was edited, what ran and what still fails.
- **Trigger.** The session start that follows a compaction.
- **Evidence.** The session record: edited paths, the last receipt per target, failing test names.
- **Fact.** "Before the summary: edited `a.rs`, `b.rs`, `c.md`. Last run of `cargo test -p x`: 40 passed, 2 failed (`t1`, `t2`), before the last edit to `b.rs`."
- **Why not alone.** The information is no longer in context. The product already repeats earlier additions after a compaction; this extends that to session facts.
- **Risks and safety.** A stale ledger after edits made outside the session. Re-check file digests and label anything unverifiable as historical.
- **Measure.** Long tasks only; the earlier task sets ran about 6 to 10 round trips and never compacted. Endpoint: re-reads and repeated runs after compaction.

### P11. The request names a path or symbol that is missing or ambiguous

- **Situation.** The user names `config/app.yaml` and the repository has two; or names `RetryPolicy` and it is defined in the Python client and the .NET client.
- **Trigger.** A prompt containing a path or symbol operand that does not resolve to exactly one indexed location. No verb is consulted.
- **Evidence.** The index listing for the name, each location confirmed on disk.
- **Fact.** "`config/app.yaml` does not exist. Files named `app.yaml`: `deploy/config/app.yaml`, `services/api/config/app.yaml`."
- **Why not alone.** It will find one of them with a search and may take the first. "Which path actually runs" is the first uncertainty in the Arbiter list ([back-to-rust.md](../../arbiter/back-to-rust.md) line 240).
- **Risks and safety.** An incomplete index. Say "indexed files named", and confirm existence on disk.
- **Measure.** A request naming a symbol with two definitions, one of them on the wrong path. Endpoint: the first edit lands in the right one.

### P12. The request names a test; a run did or did not execute it

- **Situation.** C1 as designed: the user asks for a named test to pass, and a run executes a similarly named test or none.
- **Trigger.** A prompt operand that resolves to exactly one indexed test definition, then a completed test command. The sentence shape is not consulted.
- **Evidence.** The receipt's executed names for that target.
- **Fact.** "`retry::resends_once` was not among the 9 tests this run executed in `client`. `retry::resends_once_v2` was."
- **Why not alone.** A passing summary reads as success.
- **Risks and safety.** As decision A21: no claim from an incomplete receipt, and no claim about the candidate revision.
- **Measure.** The R1 to R5 receipt fixtures ([roadmap](../product-roadmap.md) line 104). The historical screen found none of the wholly empty kind in 502 calls, so expect a low natural rate.

**Considered and not proposed.** A covering-test command at the edit, which is already ordinary output: in Gecko it added nothing over the map, and in Heron it did not change the habit of running everything. The winning configuration override without a loader model (C3's general recognizer does not exist). Reverted-change history (C10; the coding playbook rates it the highest risk of stale advice). Any case whose fact is an interpretation of prose.

## 4. Implementation approaches

### 4.1 Event-driven triggers

| Option | What changes | Trade-off |
|---|---|---|
| A. Add event kinds to the present dispatcher | New arms for edit, command and stop events beside the Read chain | Smallest change. Keeps a 450-line serial chain in which each case awaits the one before |
| B. A trigger registry | Each case declares its event kinds, a cheap precondition on session state, a resolver, a claim class and a priority. The dispatcher evaluates preconditions without I/O, then runs at most a few resolvers by priority | Replaces the chain and makes the funnel traceable by construction. A refactor of reviewed code, with a contract decision for the new event fields |

Recommended: B, introduced for the new cases and leaving the existing chain in place until its cases are retired or moved.

Either option needs three additions to the neutral event, each a contract amendment under A4: a closed label for shell commands the adapter classifies locally (test run, build, staging, commit); tokens removed by an edit, under the existing identifier rules; and a stop event. It also needs a session event log holding ordered edits and receipts. Most of the state exists: the read and edited sets, line fingerprints, and the receipt cache of 16 entries per actor (`CONTRACT.md:1136`).

### 4.2 A relevance gate in place of per-case prompt detectors

| Option | Mechanism | Trade-off |
|---|---|---|
| 1. Event binding and novelty | A fact is relevant if it concerns the file, symbol or command the agent just acted on, and its cited lines are not among lines the session has been shown | Deterministic, no prompt dependence. Relevance errors are possible and cheap |
| 2. Intent as a suppressor | Explicit constraints such as "no edits" or "just explain" switch classes of fact off | A missed suppressor costs one unneeded note. A missed enabler costs the case, which is today's failure |
| 3. Local model ranking | The resident reranker orders candidates when more are eligible than the budget allows | Earlier evidence is weak: the right file and the wrong method, and 0 of 4 exact methods first ([back-to-rust.md](../../arbiter/back-to-rust.md) lines 1469 to 1486). Use for ordering only, never as a gate |
| 4. Pull instead of push | A one-line notice, and a tool the agent calls for the fact | A structural tool was called in 42 percent of trials despite an instruction ([agent-needs-study.md](../../arbiter/agent-needs-study.md) lines 147 to 148) |

Recommended: 1 and 2 together. Keep the prompt's typed operands as a ranking signal and stop adding phrases.

### 4.3 Budget allocation, priority and dedupe

- **Trace first.** Record each case's stage on every event: armed, matched, verified, admitted, refused for budget, delivered. Without this no later study can explain a zero.
- **Charge once per message.** Fix the related-locations charge if the reading in section 1.5 is confirmed by a trace.
- **Priority classes with a reserve.** Class 0: a commitment that is about to go wrong (P1, P9). Class 1: verification facts (P4 to P8, P12). Class 2: orientation (the ordinary additions, P3, P11). Class 2 cannot spend the last two additions of a window.
- **A window that matches agentic work.** Replace "per prompt" with a refill per number of tool events, for example one addition per five events with a burst of three, and cap bytes as a share of tool output.
- **Check the budget before expensive work for class 2, after it for classes 0 and 1.** A class 0 fact should displace, not be refused.
- **Dedupe against ordinary output and against the tool result.** Suppress a fact whose cited lines the tool just returned or an earlier addition already cited. Merge a Bearing fact and an ordinary addition for the same event into one message.

### 4.4 Shared verification

Build cases from five witness types, each with one verifier that is reviewed once.

| Witness | Proves | State |
|---|---|---|
| Live line | These bytes are at this path and line now | Built: line fingerprints and guarded rendering |
| Complete search | These are all indexed occurrences of a whole token | Built as a 6B primitive |
| Receipt | This command, by this actor in this worktree, executed these targets and names | Built for Cargo; needed for `dotnet test` and pytest |
| Git state | Status, staged list, ancestry | Built, bounded (decision A22) |
| Session event | Order of this session's reads, edits and runs | Partly built |

A case is then a trigger predicate, a composition of witnesses and a template with typed slots. It contains no parser for prose. This removes the source of five of the six recurring defect classes, and it moves review from once per case to once per witness.

### 4.5 Keeping the false-claim bar without strangling activation

1. **Limit claims to observations, session facts and verified relations.** Interpretations are left to the agent. Most refusal rules then have nothing to protect.
2. **Degrade, do not go silent.** When a relation cannot be verified, state the observation, provided it is off-screen. The N19 correction degrades to a definition on the lines just returned, which adds nothing the agent lacks.
3. **Keep absence claims rare and complete.** "Was not part of the run" and "2 of 2 occurrences" require a complete receipt or search. Otherwise list what was seen and give no total.
4. **Gate recall as well as precision.** A case ships when it passes the adversarial negatives and fires on a stated share of an independently labelled set of natural opportunities. A public example that stays silent means the case is not finished.
5. **Run in shadow and audit.** Log every would-be delivery with its witness, and audit a sample for truth before visible delivery.
6. **Hold truth near 100 percent; let the budget manage relevance.**

## 5. Evaluation design

### 5.1 Count opportunities before building (free)

The retained Arbiter streams hold 295 sessions with tool calls and results (Egret 56, Gecko 147, Heron 92; [roadmap](../product-roadmap.md) lines 77 to 79), and the measurer holds the 68 counted sessions of the 1 December study. For each proposed trigger, write the predicate as a script over the streams and count the sessions in which it would have fired. Then read a sample by hand and mark whether the fact was already on screen and whether a next action followed from it. Report the opportunity rate per session and per repository.

Do the same for the failures. For every session that failed its hidden check or key, ask which fact, if any, would have addressed the cause. Sonnet failed little, so this corpus is small. Unaided Haiku runs on the already proven Gecko tasks would enlarge it cheaply.

A proposed rule: a case proceeds to implementation when its trigger fires in at least about 10 percent of sessions, or when its error is severe enough to justify a rare fact (P1, P9).

### 5.2 A replay-verified positive corpus

Before a paid session, each targeted task must have a recorded unaided session that, replayed through the candidate binary, delivers the expected fact. Because actors take different paths, require this on two independent recordings per task. Freeze the corpus with the expected case and the delivery point for each task. This is the missing counterpart of the adversarial negative suite.

### 5.3 Delivery gates

- **Preflight.** The corpus above passes under the intended budgets, on every one of several repeated replays. The probe fault delivered on one run in four, which a single replay would have passed.
- **Shakedown.** At least one Bearing-class addition appears in the treatment arm. The 1 December study verified activation with the session map.
- **Early stop.** After the first eight treatment sessions, stop if exposure is below a rate fixed in advance, for example 60 percent of targeted tasks. The 1 December study had spent USD 8.93 when its eighth S1 session finished, against USD 32.66 at the end.
- **Attribution.** The trace carries the per-case funnel from section 4.3.

### 5.4 Measuring exposure and uptake

Report four numbers per case and arm: opportunities (labelled independently of the treatment), exposures (a Bearing-class addition in the transcript before the next model action), uptakes (the next new action opened the cited file or ran the cited command) and outcomes. Analyse all assigned tasks for the main comparison. The exposed subset is diagnostic, as the study design already states.

### 5.5 Natural tasks against targeted tasks

| | Targeted tasks | Natural tasks |
|---|---|---|
| Construction | The hazard is seeded, by an author who did not implement the case, with a clean twin as control | Sampled from history without regard to cases |
| Answers | Does the fact change behaviour when it fires (efficacy)? | How often does it fire, and what is the net effect (effectiveness)? |
| Power | High | Very low for outcomes |
| Risk | Unnatural or fitted tasks | A null result that cannot be interpreted |

Estimate effectiveness as the opportunity rate from 5.1 multiplied by the efficacy from targeted pairs. Do not try to detect the net effect on natural tasks.

### 5.6 Sample sizes

[Appendix E](#appendix-e-sample-size-arithmetic) gives the arithmetic. All figures are planning estimates under stated assumptions.

- **Natural tasks.** With 30 percent exposure, a 53 percent baseline of tasks not passed (the S0 arm) and a fact that converts 30 percent of exposed failures, the gain is about 4.5 points. Detecting it needs about 430 task pairs, near USD 400 at the 1 December prices and more distinct tasks than three repositories supply. The 34-task design could detect only a gain of about 9 points or more ([study design](../actor-study-design.md) lines 69 to 73).
- **Targeted tasks.** With exposure gated at 90 percent, an unaided failure rate of 50 percent on the seeded hazard and 50 percent conversion, about 46 pairs suffice, for example 16 tasks at three repeats. If the unaided failure rate is 20 percent, the requirement rises to about 130 pairs.
- **The unaided failure rate decides everything.** Measure it first with a pilot: each targeted task twice without AIRK, on Sonnet and on Haiku. Keep the tasks and the model where it is at least about 40 percent.
- **Use a mechanism endpoint as the primary measure.** "The covering test ran before the final answer", "the first edit landed in the maintained source" and "the unrelated file was not committed" are checked mechanically, need no judge and move further than a pass grade. Report the pass grade as secondary.
- **Repeat.** Single sessions vary about twofold in cost ([agent-needs-study.md](../../arbiter/agent-needs-study.md) line 153), and three of 34 pairs flipped grade on 1 December with identical exposure. Use two or three repeats and analyse by task.

### 5.7 The Haiku comparison

The [Haiku benchmark](../haiku-benchmark-design.md) is sound in its arms and its gap rule. As designed it would not test Bearing: it draws six tasks from the 1 December sample and runs Haiku with the S1 profile, which delivered no Bearing facts on that sample. Its treatment arm would be Haiku with ordinary AIRK.

Three uses are worth separating.

1. **A source of failures.** Unaided Haiku on proven tasks shows where a cheaper model goes wrong, which is the input section 5.1 lacks. This is not the benchmark and has no treatment arm.
2. **The actor for efficacy.** If the pilot shows Haiku fails seeded hazards often and Sonnet rarely, the efficacy study has adequate power on Haiku only.
3. **The product question.** Run the benchmark as designed after an efficacy result, on targeted tasks that passed the delivery gates, with the exposure gate applied to the Haiku treatment arm and harms counted. A weaker model may follow a true but irrelevant note.

The user's standing direction is that Haiku runs follow a valid Bearing study. Uses 1 and 2 come earlier than that and need the user's decision.

## 6. Recommendations

Effort is in working days for one seat and is rough. Paid figures assume the 1 December session prices. The ledger records USD 32.66 spent on the study, which leaves about USD 267 of the USD 300 budget if nothing else was charged to it.

| # | Step | Effort | Paid |
|---|---|---|---|
| 1 | Finish the probe fix, add the per-case funnel to the summary trace, then rerun the decline analysis and replay coverage. Confirm or refute the related-locations charge with the same trace | 1 to 2 days | 0 |
| 2 | Count opportunities for P1 to P12 on the retained streams, and classify the failures | 2 days | 0 |
| 3 | Decide which cases proceed, from the counts. The user's decision | none | 0 |
| 4 | Probe the new surfaces on Claude Code: context added before a shell command, and the stop event | 1 day | under USD 2 |
| 5 | Build the first slice in shadow: P2 and P3 (edit time, existing witnesses), P1 (C2 on the edit event) and P9 | 4 to 6 days | 0 |
| 6 | Add `dotnet test` and pytest receipt readers, then P5 and P8 | 4 to 6 days | 0 |
| 7 | Author 14 to 16 targeted tasks with clean twins, and build the replay-verified corpus | 3 days | 0 |
| 8 | Pilot the unaided failure rate on Sonnet and Haiku, two runs each | 1 day | about USD 20 to 30 |
| 9 | Efficacy study on the tasks and model that pass the pilot, with the delivery gates | 2 days | about USD 40 to 60 |
| 10 | The Haiku benchmark on the gated task set | 2 days | up to USD 70 |

Steps 1 to 3 cost nothing and decide whether the rest is worth doing. If the counts show every proposed trigger firing in under 5 percent of sessions, and the pilot shows unaided failure under 20 percent on both models, the candid conclusion is that unprompted facts have little room on this kind of work. The measured product would then be ordinary AIRK, with its 6 to 8 percent saving.

**What to stop.**

- **Stop adding or repairing prompt phrases.** Freeze the detectors. Use typed operands for ranking and explicit constraints for suppression.
- **Stop the 6D rebuilds of interpretive cases.** The thirteen migrations that did not land and the four cases that never landed state interpretations of prose or code. Retire them or leave them off, unless the opportunity count gives a reason to keep one. Each rebuild costs further review rounds for a case that, on this evidence, will rarely fire on natural documents.
- **Stop paid studies without an exposure gate.**
- **Do not rerun the 1 December task set as a paid study yet.** Replay predicted 1 or 2 exposures in 34 with the probe fault present. Repeat the free replay after the fix. A paid rerun is justified only if repeated replays then show exposure on most tasks, which the detector and evidence findings make unlikely.
- **Stop accepting a silent public example as "open by design".**
- **Stop evaluating many cases with one natural task each.**

**What to keep.** The line witnesses, complete-search proof, guarded rendering, receipt reader, bounded Git evidence and atomic admission are the verified parts the proposed cases are built from. The adversarial suite, the study harness and the exposure classifier carry over unchanged. C2 and C4 carry over with a new trigger.

## Appendix A. Study and decline figures

From the [study report](../reports/actor-study-2026-12-01.md) and the coordinator's aggregates supplied with this assignment. I did not see the per-task detail.

| Measure | Value |
|---|---|
| Tasks, arms, runs | 34 tasks, S0 and S1, one run each; 36 S1 sessions with shakedown |
| Bearing-class additions in S1 | 0 |
| Ordinary additions in S1 | 88 |
| Hook outcomes in S1 | 357 budget spent, 433 nothing to add, 13 already supplied |
| Grades, S0 and S1 | Pass 16 and 19, partial 10 and 8, fail 8 and 7 |
| Discordant pairs | 3, all toward S1, with no Bearing exposure in either arm |
| Decline analysis, widened stack, 34 pairs | Switch off 18; intent not recognized 13; evidence verification failed 2; delivered 1 |
| Replay coverage after widening | 1 to 2 of 34 tasks |
| Budget refusals in replay | About 110 to 170 per arm |
| Prompt capability probe in replays (measurer, 1 December) | Unavailable or expired in 3 of 4 runs; no fact delivered in those runs; delivery on the fourth |

## Appendix B. The dispatch path in code

| Step | Location |
|---|---|
| Prompt: the adapter prepares candidates, asks the service which detectors are enabled within 50 ms, and sends enriched clues only if the probe answers in time | `crates/airkctl/src/hook/prompt_context.rs:25-113`; `command_result.rs:19-20` |
| One enabled detector wins | `crates/airk-core/src/agent_assist/prompt.rs:3522-3541` |
| The service installs task slots for the turn | `crates/airk-core/src/agent_assist/session.rs:583-599` |
| The first edit or a compaction clears every slot | `session.rs:602-615`; `crates/airk-service/src/service_runtime/agent_hooks.rs:493-525` |
| After a Read: 41 case resolvers in fixed order, each behind its switch and slot | `agent_hooks.rs:1281-1735` |
| Then covering tests, then related locations (only before the first edit) | `agent_hooks.rs:1736-1771`, `1250-1255` |
| A command event: receipts only, otherwise nothing | `agent_hooks.rs:1053-1059`, `1772` |
| An edit event: covering tests only | `agent_hooks.rs:1773-1785` |
| Admission: ticket, relevance, then duplicates and budget | `agent_hooks/admission.rs:99-174`; `session.rs:1210-1243` |
| Budget and deadline defaults | `crates/airk-core/src/agent_assist/settings.rs:228`, `281-284` |

## Appendix C. Cases whose own public example does not activate them

All in `crates/airk-core/src/agent_assist/CONTRACT.md`.

| Case | Line | Gate | Recorded reason |
|---|---:|---|---|
| C1 | 1144 | Request | The request names an unqualified Rust test |
| N32 | 1214 | Request | It asks for a handoff without naming base and head |
| C9 | 1394 | Request | Symptom and request are in separate sentences |
| N19 | 1470 | Evidence | The example's definitions use wider prose than the accepted forms |
| N1 | 1569 | Request | It supplies only the head commit |
| N11 | 1685 | Request | It begins "Write the API reference entry" |
| N26 | 2156 | Request | It asks what operators should do and gives no instruction to draft an answer |
| N29 | 2595 | Evidence | The ledger uses a combined status and evidence column |
| N37 | 2745 | Request | The pasted transcript contains a credential-marker word |
| C10 | 3037 | Request and evidence | It names no commit, and the removal carries no literal revert marker |
| N4 | 3254 | Request | The shared cue ends the object phrase at "for" |
| N7 | 3362 | Request | It lacks explicit base and witness selectors |

The [coverage register](../coverage.md) records further rows as silent, synthetic only or open by design, including N13, N27, N31 and N42.

## Appendix D. Recognizer check

**Method.** This is separate from the product's 50 ms capability probe. A throwaway program outside the repository called `RequestIntents::recognize`, `prepare_prompt` and `extract_prompt_with_detectors` with every detector enabled, from `airk-core` at this commit. The source is kept at `C:\Users\tdotn\orca\workspaces\airk\fable-analysis\intent-probe\src\main.rs` and is not committed.

**Set A, 20 requests quoted in the developer-work playbook (lines 19 to 25, 47 to 48, 57 to 60 and 77 to 80).** Recognized by the shared layer, 9: the seven that open with "review", "Fix the review comments", and "which review comments still apply?". Not recognized, 11, including "write a troubleshooting guide for operators", "tell me what actually passed", "Implement the option and document it", "What would break for old clients if this patch landed?", "write the migration guide" and "actually, just explain". Some of these are correct refusals, such as "Find what happened" and "continue".

**Set B, 30 plain requests written for this analysis.** Recognized, 4: "We're seeing duplicate invoices when a request is retried. Fix it.", "Bump serde to the latest version and fix whatever breaks.", "Review my changes before I open a PR." and "Document the new config option in the reference." Not recognized, 26, including "Add a --json flag to the export command.", "The build is broken on Windows, please fix.", "Can you write tests for the rate limiter?", "Help me understand how the wire protocol negotiates versions." and "Run the tests and tell me what failed."

**Set C, 4 requests with an attachment or a sensitive word.** "Review src/store.rs. The token handling looks off to me." is recognized with its path. The two with a fenced error are not. "Review the change in src/auth.rs; the password check moved." is not, because of the word "password".

**Per-case detectors.** None of the 54 requests produced a case candidate.

**Limits.** Small sets. Set A was available to the detector authors. I wrote sets B and C after reading the detector, and no second person labelled them. The check measures recognition only, not evidence or delivery.

## Appendix E. Sample-size arithmetic

Paired pass or fail outcomes, exact one-sided sign test on discordant pairs at alpha 0.05, 80 percent power or better. Let *e* be the exposure rate, *b* the unaided failure rate and *f* the share of exposed failures the fact converts. The expected gain is *e* × *b* × *f*. Run-to-run noise is taken as 10 percent of pairs discordant, split evenly; the 1 December study showed 3 of 34 with identical exposure.

| Scenario | e | b | f | Gain | Discordant pairs favouring treatment | Discordant pairs needed | Task pairs needed |
|---|---:|---:|---:|---:|---:|---:|---:|
| Natural tasks | 0.30 | 0.53 | 0.30 | 0.045 | 66% | about 62 | about 430 |
| Targeted, common failure | 0.90 | 0.50 | 0.50 | 0.225 | 85% | about 15 | about 46 |
| Targeted, rare failure | 0.90 | 0.20 | 0.50 | 0.090 | 74% | about 25 | about 130 |

For reference, 18 discordant pairs with 80 percent favouring treatment give 87 percent power (critical value 13 of 18). Costs use the 1 December figures: USD 0.75 of actor spend and USD 0.17 of judge spend per pair.

## Appendix F. Sources and limits

**Read.** In `docs/Bearing/`: the [charter](../charter.md), [roadmap](../product-roadmap.md), [coding playbook](../coding-playbook.md), [developer-work playbook](../developer-work-playbook.md) (the recognition design in full, the catalog by its recognition lines), [coverage register](../coverage.md), [deferrals](../deferred.md), [study design](../actor-study-design.md), [study report](../reports/actor-study-2026-12-01.md), [Haiku benchmark design](../haiku-benchmark-design.md) and the [ledger](../ledger.md) by search and its final entries. In `docs/arbiter/`: [back-to-rust.md](../../arbiter/back-to-rust.md) sections 4, 5.7 to 5.12, and [agent-needs-study.md](../../arbiter/agent-needs-study.md). In code: `prompt/intent.rs`, the detectors in `prompt.rs`, `session.rs` admission and task slots, `settings.rs`, `hook.rs`, the [hook contract](../../../crates/airk-core/src/agent_assist/CONTRACT.md) decisions A21, A49 and the activation section, the dispatcher in `agent_hooks.rs`, and `admission.rs`, `budget.rs`, `definitions.rs` and `covering.rs` under `agent_hooks/`.

**Not read.** The sealed keys, the study task texts, the study receipts and the private review reports. The decline analysis, the replay coverage figures and the probe finding are the coordinator's reports of the measurer's work and were not checked against receipts.

**Limits.**

- The proposed cases are untested. Opportunity rates, unaided failure rates and effect sizes are unknown until section 5.1 and the pilot run.
- The reading of the related-locations budget charge comes from the code alone.
- The stop event is unprobed on the client, and so is the timing of context added before a shell command. P8 and P9 depend on them. A call already issued cannot respond to a note ([roadmap](../product-roadmap.md) line 198), so pre-tool facts can only shape the next action.
- The recognizer check is small and its second set is my own.
- The AIRK tools were not available in this session, so repository search used local tools on the checkout.
- Most of the 41 case resolvers were not read individually. The prompt gate was confirmed by a search for the task-slot lookup across all resolver modules. The description of the evidence gates rests on the contract and on the cases read in detail (N19, N29, C2 and the receipts decision).
