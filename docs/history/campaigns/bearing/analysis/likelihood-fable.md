# Likelihood that Bearing succeeds: Fable's estimate

For the user, 1 December 2026. An independent estimate, requested before the paid pilot (phase 6 of the [revised plan](../revised-impl-plan.md)). Evidence is `feat/bearing` at `2fbd9a7c`, the held joins at `746c983d` (decision A74), their reviews, and the pinned pilot repositories, read only. No session ran and nothing was spent.

## Answer

**The chance that Bearing, as now built, shows a measurable benefit is about 1 percent (0 to 2).** The failure link would be delivered in none of the pilot sessions, so the comparison cannot pass its own delivery gate.

**If only reach is repaired, the chance is 3 to 8 percent.** The sentence speaks when a run is red. The pilot's hazards occur when the run is green. I estimate that the fact turns a failed result into a passed one in under 10 percent of deliveries, where the plan assumes 50.

**Recommendation: do not run the pilot. Run one free audit first** (section 6), then either stop the failure link or redesign it.

## 1. Reach: zero of 29 openings and zero of 12 tasks

I compared each profile's conditions in A74 with the project files, test layout and imports of ServiceWire `c0f99923`, askthefiles `f8081f52` and munarium `9948345d`.

| Profile | State | Phase 1 opening events it would fire on | Pilot tasks it would fire on | Why |
| --- | --- | ---: | ---: | --- |
| Rust | Installed in 1.8.213 | 0 of 0 | 0 of 0 | No opening and no task uses Cargo. The profile also needs a library crate with no dependencies, outside a workspace; munarium's Rust code is workspaces of many crates |
| C# | Held, not installed | 0 of 13 | 0 of 10 | All five test projects reference a separate product project, use default compile items and carry a package roster other than the pinned one. All 93 test source files have `using` directives and none calls through `global::`. Two repositories turn implicit usings on |
| Python | Held, not installed | 0 of 16 | 0 of 2 | The agent would have to type the isolated runner command. The client also has a `pyproject.toml` with pytest settings and a non-empty package initializer, and the profile refuses both |

T12 has no runner. T11 uses both runners and is counted under each. The exclusions are structural: no way of phrasing the test command changes them.

The Rust route has one more gap. In the [phase 2 proof](phase2-route-proof.md#live-a73-cargo-delivery-gate), a hook written for the fixture published each edit to the index before the test ran. No trial showed the stock service doing that between an agent's edit and its test.

## 2. Value per fact: low

**The fact arrives at the wrong moment for the hazards.** The [task set](pilot-task-set.md#proof-results) records that the incomplete patch turns the public test green in every task that has one, while the hidden check still fails. The agent goes wrong when its run passes, and the failure link needs a failed run. In at least seven tasks (T01, T05, T07, T08, T11, T12, T13) the hazard is a second place the change also affects, which the sentence never names.

**Agents already act at once on a failed run.** I counted the retained control sessions of the phase 1 series by tool name and path. This proxy uses a looser roster than the phase 1 counter: 96 failing runs after an edit, against 80.

| After a failing run that followed an edit | Events |
| --- | ---: |
| A later edit or test run exists | 84 |
| ... reached with no read or search in between | 69 (82 percent) |
| ... reached after three or more reads or searches | 4 |
| The run's output names a source file the session had edited | 9 of 96 |

The link is seldom printed in the output, so the fact would be new text. The agent's next action rarely waits for it. Earlier studies agree: Sonnet passed 34 of 34 and 57 of 60 coding tasks, and the best assistance saved 6 to 9 percent of cost, inside the noise ([analysis](bearing-analysis.md#27-earlier-results-for-contrast)).

**My estimate:** the fact changes the next action in about 10 percent of deliveries (5 to 20), and changes the hidden-check result in fewer. No session has yet shown an agent receiving this sentence on a real task, so this is a judgement.

## 3. Measurability: not at the plan's sizes

I recomputed the plan's sign test and reproduced its five rows exactly. The comparison's ceiling is about 60 pairs.

| Exposure | Control failure | Conversion | Power at 60 pairs | Pairs for 80 percent power |
| ---: | ---: | ---: | ---: | ---: |
| 90 percent | 40 percent | 50 percent (the plan) | over 80 percent | 57 |
| 90 percent | 40 percent | 10 percent | 10 percent | over 400 |
| 50 percent | 40 percent | 25 percent | 15 percent | 398 |
| 20 percent | 40 percent | 50 percent | 11 percent | over 400 |
| 0 (as built) | any | any | none | the delivery gate fails first |

The pilot itself has no treatment arm. It can pass its gate, a control failure rate of 30 percent, and still lead to a comparison that cannot start.

## 4. Safety against reach

Effort is in seat-days, untested, and excludes review rounds.

| Design | Keeps zero false facts? | Reach | Effort | Note |
| --- | --- | --- | --- | --- |
| **A weaker sentence:** "T's definition mentions the name S; this session changed a declaration named S. Names match; the reference is not resolved" | Yes. It claims text, which a live line witnesses. Every false fact the reviewers found is true under this wording | About the phase 1 level | 4 to 7 | Needs the user to relax rule 2. Cheapest way to fire on real commands. Does not raise value |
| **Result files** (TRX, JUnit XML) | Yes for which test failed | Unchanged | 5 to 8 | Fixes test identity and cut output only. The reference binding stays unsolved. A logger must be added to the agent's command, and the virtual-environment false fact came from altering the run |
| **Compiler binding** (Roslyn; the PDB's source hashes prove which bytes were compiled) | Yes for C#. The compiler resolves overloads, shadowing and imports | Real C# projects | 12 to 20 | Needs a .NET helper process that loads a solution inside the hook's time limit. Python has no equivalent: pyright infers and does not prove |
| **Runtime witness** (coverage for each test: "T ran lines this session changed") | Yes, and it covers indirect calls | Highest | 15 to 25 | Instruments the agent's run, slows the timing-sensitive tests, and .NET has no stock coverage record for each test |

## 5. What would raise the probability

1. **Make the fact fire on real commands.** The weaker sentence or compiler binding. Necessary, and alone worth only the 3 to 8 percent above.
2. **Move the moment from red to green.** After an edit, or when a selective run passes, list what the change touches that the session has not read or run. This is the deferred fact P3, aimed at the hazards the twelve tasks hold. Ordinary AIRK gives related locations only before the first edit. My guess is 10 to 20 percent, with no count behind it.
3. **List every failing test that matches in one message.** The fact now names one. This matters on tasks shaped like T03.
4. **Use a weaker actor.** Haiku fails and searches more, which leaves more for a fact to change.

## 6. Recommendation

**Is the pilot worth USD 50 to 130?** Not now. It measures how often agents fall into the hazards. That number is useful only to a fact that can reach those sessions. The twelve tasks stay valid and can be run after a redesign.

**The cheapest experiment that settles the main doubt** costs nothing and takes one seat-day. The phase 1 counter already identifies the 29 opening events. For each, record the agent's next three actions, whether the output already showed the link, and whether the session's final check passed. Fix the rule first: **if the sentence could have saved or corrected something in fewer than 6 of the 29, stop the failure link.** My proxy suggests between 2 and 5.

**If the audit finds 6 or more,** test value before building reach: inject a hand-verified sentence through the phase 2 fixed-note route on the two munarium tasks with the most openings (G1 and G5), about ten pairs, for USD 10 to 20.

**If it finds fewer,** close the failure link with its exceptions recorded. Before any redesign, count openings for the green-moment fact on the same retained sessions, as phase 1 did, and take the plan's decision 9 on the frozen cases.

## Limits

- I read the C# and Python profiles from the contract, the reviews and the project parser at `746c983d`. I did not run them against the repositories.
- The transcript count reads tool names and paths, not what the agent reasoned. The audit in section 6 replaces it.
- The hazard timing comes from the committed task summary. I did not open the private task material.
- Every probability here, and every effort figure, is a judgement. The reach count and the power table are computed.
