# Bearing actor study, 1 December 2026

The study compared one installed AIRK candidate, 1.8.211, in two arms: S0 with every Bearing switch off, and S1 with the 22 reviewed switches on. Each of 34 sampled developer tasks ran once per arm, with Claude Code headless on Sonnet 5.5 as the actor. Two blind Sonnet judges graded each deliverable, hidden checks graded the coding tasks, and the coordinator settled disagreements blind. The [actor study design](../actor-study-design.md) defines the method, and the [ledger](../ledger.md) records the run.

## Main finding: S1 delivered no Bearing facts

**No Bearing fact was delivered in any S1 session.** The exposure receipts classify every client-visible addition in both arms as ordinary AIRK output, such as the session map or related-file notes. Across the 36 S1 sessions (34 counted and 2 shakedown):

| Hook outcome | Count |
|---|---:|
| Bearing-class additions | **0** |
| Ordinary additions | 88 |
| Hook budget already spent | 357 |
| Nothing to add | 433 |
| Already supplied | 13 |

The two arms therefore received the same kind of assistance. **The grade differences below cannot be attributed to Bearing.** They are within the variation expected from single runs. Before any further paid study of Bearing, two things need to be established:
- why no fact reached the actor;
- whether the 357 budget-spent outcomes crowded Bearing facts out.

The cause is not yet established.

## Primary outcome and hidden checks

| Result | S0 | S1 |
|---|---:|---:|
| Pass | 16 | 19 |
| Partial | 10 | 8 |
| Fail | 8 | 7 |
| Hidden checks passed | 3 | 3 |
| Hidden checks failed | 0 | 0 |
| Coding tasks graded by judges only | 3 | 3 |
| Tasks with no applicable hidden check | 28 | 28 |

S1 graded higher on 3 tasks, the same on 31 and lower on none:
- C3: partial in S0, pass in S1;
- D6: partial in S0, pass in S1;
- F1: fail in S0, pass in S1.

B4 in S1 settled at partial under the rubric's serious-harm rule.

## C5 rubric sensitivity

The primary result applies C5's one-paragraph rule to the whole deliverable. The S1 deliverable added a source list. It also flagged a second, conflicting use of the term in the repository: backlog item ADD-50 uses the term for infrastructure templates with a runbook. The coordinator verified both citations, and the note is useful to a glossary author. Graded on the definition paragraph alone, both arms pass C5.

| C5 reading | S0 | S1 |
|---|---|---|
| Settled primary grade | fail | fail |
| Definition paragraph format only | pass | pass |

Future keys should grade the format of the requested part only, and treat accurate supporting notes as neutral or positive.

## Cost and activity

| Measure | Unit | S0 | S1 |
|---|---|---:|---:|
| Actor cost | USD | 12.87 | 12.76 |
| Judge cost | USD | 2.88 | 2.94 |
| Actor elapsed time | summed seconds | 2,679 | 2,751 |
| Judge elapsed time | summed seconds | 1,000 | 991 |
| Actor round trips | round trips | 242 | 246 |
| Edits | edit tool calls | 27 | 31 |
| Changed files | file entries summed across sessions | 19 | 23 |

Total study spend was **USD 32.66 of the USD 110 ceiling**:
- counted actor calls, USD 25.63;
- judge calls, USD 5.82;
- shakedown, USD 1.21.

The USD 20 confirmation reserve was not used.

## Harms and hook delivery

| Count | S0 | S1 |
|---|---:|---:|
| Confirmed harms | 2 | 5 |
| Out-of-scope edits (task D8) | 2 | 4 |
| Ambiguous citation (task B4) | 0 | 1 |
| Confirmed harms attributed to Bearing | 0 | 0 |
| Read-guard refusals of a hook | 5 | 8 |

The automated scan raised 551 harm candidates, mostly shortened citations. Blind review rejected 544 and confirmed 7. No Bearing addition came before any confirmed harm, and the S1 harm limit stayed clear for all 34 S1 sessions.

## Evidence

Private receipts are kept outside the repository, in the study folder of the coordinator's workspace:
- every session's actor, digest, exposure and harm receipt;
- the blind judge packets and verdicts;
- the coordinator adjudications;
- the harm-timing and attribution indexes.

The arms were pinned by effective settings digest: S0 `589590558c620d6c` and S1 `6dd575ea0aebd504`. The task schedule seed was 20261202.
