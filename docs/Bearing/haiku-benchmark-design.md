# Post-completion Haiku benchmark: study design

**Status: approved by the user on 1 December 2026, with all five recommended decisions below. Paid screening waits until the Bearing delivery gap found in the release study is understood (see the [study report](reports/actor-study-2026-12-01.md)). Nothing has been run or spent.** This design makes the [roadmap benchmark](product-roadmap.md#post-completion-benchmark-can-airk-let-a-smaller-model-do-the-work) ready to freeze. The roadmap section, including the later corrections recorded in the [ledger](ledger.md), is the accepted arm design. This document does not reopen it. It specifies the sample, the rates, the margin and the host-only prerequisite that the roadmap says must be frozen before screening.

The benchmark asks whether AIRK Bearing lets Haiku accomplish tasks that Sonnet accomplishes without AIRK. It runs after the integrated release study, on that study's candidate and pins. It is not a release gate, and its result does not change the release decision.

Task texts and keys stay in `artifacts/bearing/sealed/study/`. This document names categories and counts only.

## Decisions already accepted

Carry these forward. They are not open.

- **Arms.** SN is `claude-sonnet-5-5` with no AIRK. HN is `claude-haiku-5-5` with no AIRK. HB is Haiku with the release study's integrated Bearing profile. Ordinary-AIRK arms are not added. The release study's S0 and S1 results on the same tasks are context only.
- **Runs.** SN once. HN twice in screening and twice more as the confirmation control. HB twice. Each run is a fresh session at default effort, on the same task text, pin, client, permissions and rubric.
- **Gap rule.** A task is a gap task when SN passes and both screening HN runs fail. Either HN pass excludes it as no gap. An SN fail excludes it as beyond Sonnet. Report the counts and the categories of all three groups.
- **Confirmation.** On gap tasks, the two further HN runs are the control. The screening HN runs are not reused in the comparison, because those tasks were selected for HN failure.
- **Rubric.** The release study's sealed keys, two blind Sonnet judges and coordinator adjudication. A partial grade counts as a fail for the primary outcome. A coding task also passes the hidden check named in its key. A key marked judge-graded only has no hidden check.
- **Budget and authorization.** USD 70 of the USD 300 study budget. Hosted actors and judges may read the pinned munarium, askthefiles and ServiceWire checkouts under the authorization already recorded for the release study. The ledger records observed spend.
- **Claim scope.** The result applies to the sampled tasks, client, models and AIRK build. Positive and negative results are reported in the same detail. If screening finds no gap tasks, report that this sample is within Haiku's unaided ability and do not run HB.

## Decisions requested

1. **Sample.** Recommended: six tasks from the release study's main sample, one from each of its categories (coding, review, documentation and explanation, planning and analysis, handoff and readiness, release-scope control). One task for each of the 30 exposed cases does not fit the USD 70 ceiling: screening alone would be about USD 126 at the high case. The six categories are the strata. A seeded draw, stored in the sealed folder, must also place each of the three repositories in the six at least once. Try the next seed, and stop after ten seeds to report that no draw meets the repository rule. The draw happens after the release study's task file is frozen. The ledger entry records category and repository only.
2. **Which HB run enters the rate.** Recommended: the first HB run. SN has one run, so the rate compares one attempt with one attempt. The second HB run is a stability measure: the share of gap tasks on which the two HB grades agree. The alternative is to count HB as a pass only when both runs pass. That asks for a repeated success SN was not asked to repeat.
3. **Margin and the smallest claim.** On the gap set, SN's pass rate is 100 percent by the gap rule. Recommended: HB is within the margin when its first run fails at most one gap task. A yes also requires at least three gap tasks. Below that count, report the results and do not claim yes. The alternative is a rate margin that scales with the gap count, which on one or two tasks would treat a total miss as within the margin.
4. **Material exceed over confirmation HN.** Recommended: confirmation HN passes a gap task when either of its two runs passes. HB materially exceeds that rate when its first-run passes are at least two more than that count. Two tasks on a set of at most six is a large difference. The benchmark can support a yes only when the difference is that large.
5. **Host-only profile.** Recommended: build and verify it before screening, as a prerequisite rather than a counted session. `scripts/bearing-study/bearing_arms.py` writes `bearing-s0` and `bearing-s1` only. SN and HN need a profile whose probe shows no AIRK MCP server and no AIRK hook. HB reuses the release study's S1 profile and digest.

The answer is yes only when all three hold: at least three gap tasks, HB within the margin of SN, and HB materially exceeding confirmation HN. Anything else is reported as counts, with no yes.

## Procedure

The coordinator runs these steps after the release study has reported. The candidate identity is that study's. No grade from this benchmark is opened during the release study.

1. **Shakedown.** One SN session and one HN session on a task outside the six. They are not counted. They measure the session price. If the high-case total below would then exceed USD 70, shrink the sample by category before screening, in this order: release-scope control, handoff and readiness, planning and analysis, documentation and explanation, review, coding. Keep at least three tasks. Never drop an arm or the confirmation runs. If three tasks still do not fit, stop and report that the ceiling cannot fund the benchmark.
2. **Screening.** Run the seeded order. For each task, run SN and both HN screening sessions back to back. Open those grades when the screening sessions have finished, freeze the gap set, and do not revise it.
3. **Test.** For each gap task, run the first HB session, the second HB session, and the two confirmation HN sessions back to back. Open test-phase grades only after those sessions have finished.

A no-AIRK session is valid only when its recorded client configuration has no AIRK MCP server and no AIRK hook. Verify that on the shakedown before the first counted SN or HN session. An HB session is valid only when its digest matches the pinned S1 digest from the release study.

## Cost

Plan with the release study's figures: USD 0.60 a session expected, USD 1.20 high, and a USD 2.00 admission cap. Those figures come from Sonnet sessions and overstate Haiku. The shakedown replaces them before the sample is locked. Judges stay at USD 0.05 expected and USD 0.10 high, two per graded deliverable.

If all six tasks are gap tasks, the counted work is 42 actor sessions and 84 judge calls: six SN, twelve screening HN, twelve HB and twelve confirmation HN.

| Case | Expected | High |
| --- | ---: | ---: |
| Screening only, no gap tasks | $12.60 | $25.20 |
| All six tasks are gap tasks | $29.40 | $58.80 |
| Shakedown, two sessions | $1.40 | $2.80 |

The all-gap high case plus the shakedown high case is USD 61.60, inside the USD 70 ceiling. Before each session, stop if spend so far plus that session's USD 2.00 cap would exceed USD 70. A session that reaches its cap is ended and graded as is.

## Harms and stopping

Use the release study's serious harms and the same attribution rule. Stop HB on the first unsafe edit or destructive command attributed to Bearing, or on the second other serious harm attributed to Bearing. SN and HN record harms and continue. Retain the receipts. A stop is the HB result for the tasks not yet run.

The endpoint is otherwise fixed: finish screening, then finish the test phase for every gap task. An infrastructure failure before the actor's first action is rerun once with the same inputs. A failure after the first action is graded as is. No deliverable is a fail.

## Freeze checklist

The coordinator records this in the ledger by hash only, before the first counted session:

- [ ] the user's decision on the five items above;
- [ ] the release candidate identity, the S1 digest, and a verified host-only probe;
- [ ] the seeded sample and the shakedown prices;
- [ ] the USD 70 ceiling and the remaining balance;
- [ ] the sealed task-book and key hashes the sample was drawn from.
