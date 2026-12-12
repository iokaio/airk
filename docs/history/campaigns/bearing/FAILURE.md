# Bearing: closed as a failure

**Closed 1 December 2026 by the project owner.** Bearing set out to make AI coding agents do better work by putting one relevant repository fact into the agent's context at the right moment, through agent hooks. It did not work, and the evidence says it was unlikely to work as designed. Two independent evaluations put the chance of a measurable benefit, as built, at about 1 percent: [Astra](analysis/likelihood-astra.md) below 1 percent, and [Fable](analysis/likelihood-fable.md) 0 to 2. Both advised against spending on the planned pilot. The owner accepted that conclusion, and Bearing work ends here.

This document records what was tried, what was learned and why it failed. The [ledger](ledger.md) holds the detailed record.

## What Bearing tried to do

The [charter](charter.md) committed AIRK to "bringing [an agent] one repository fact that matters to the task at hand", with silence as an acceptable answer. Facts were produced by AIRK's indexing and retrieval kernel. They reached the agent through the hooks that Claude Code and other agent CLIs run before and after each tool call and prompt.

The work ran in two stages.

1. **The original design.** It covered 52 scenarios from the [coding](coding-playbook.md) and [developer-work](developer-work-playbook.md) playbooks, in 40-odd cases. Most were gated on recognizing the user's prompt: a case fired only when the prompt's wording signalled its intent.
2. **The [revised plan](revised-impl-plan.md),** adopted after the actor study failed. It cut Bearing to a single fact, the failure link: "The runner reported test T failed in target X. T's definition at L contains a reference to S, which this session changed at M." Six rules governed it: witness, join, form, completeness, scope and quiet failure. Gates and stop rules were fixed in advance. The plan froze the 40 prompt-gated cases.

## What happened

| Step | Result |
| --- | --- |
| [Actor study, 1 December](reports/actor-study-2026-12-01.md) | **Zero Bearing facts delivered** in all 36 treatment sessions. The prompt gates almost never matched how agents and users actually phrased tasks. Several cases also targeted switched-off code. Results were reported before delivery was checked, and that had to be corrected |
| [Combined analysis](analysis/bearing-analysis.md) | Found three kinds of cause: the prompt gate, the evidence gate, and timing and budget. Recommended one fact and larger, realistic tasks |
| [Phase 1: opportunity count](analysis/phase1-opportunity-count.md) | **Passed.** In retained sessions, a verifiable failure link that the agent had not yet seen occurred in 21 or 22 of 111 control sessions (about 19 percent), across 7 tasks. All of them were on pytest or `dotnet test`; none were on Cargo |
| [Phase 2: delivery route](analysis/phase2-route-proof.md) | **Passed after fixes.** On the installed 1.8.213 service, the fact reached the agent before its next action in 35 of 35 Cargo trials. These covered warm and restarted service, parallel calls, a next command and an immediate answer. Background runs have no completion hook and were excluded. Fixes on the way: absolute hook registration, sending the receipt with the event, and an installer that tolerates PATH junctions |
| Phase 3: the fact, in Rust | **Landed.** Several rounds of adversarial review found and removed false facts: compiled-out code, stale binaries, Cargo config in parent folders, edit ranges and Windows path case |
| Phase 4: readers and joins for `dotnet test` and pytest | Readers landed. The C# and Python joins **never passed review**. Each round found new false facts: shadowed names, overloads, inherited members, escaped identifiers, frames forged from printed output, shadow copies of installed packages, virtual environments. To pass, the joins were narrowed until real commands no longer matched them. They are held unlanded at `bearing-hold/joins-746c983d` |
| [Phase 5: pilot tasks](analysis/pilot-task-set.md) | **Built and approved.** Twelve realistic tasks on ServiceWire, askthefiles and munarium, each with a proved hidden check and a clean twin |
| Phase 6 onward: paid pilot and comparison | **Not run.** Stopped on the evaluation below |

Paid model spend was small: about USD 33 on the earlier studies and under USD 0.10 on the route proofs.

## Why it failed

The two evaluations reached the same conclusion independently, and they agree on the reasons.

**1. It reached nothing.** As built, the fact would fire on none of the 29 phase 1 opening events and none of the twelve pilot tasks.
- The only working join is for Rust, and no opening or pilot task uses Cargo.
- The Python join fires only when the agent runs AIRK's own isolated runner command, which no agent types.
- None of the 24 C# projects in the three repositories meets the C# conditions. All 99 test files scanned use `using` directives.
- Background test runs give no completion hook at all.

**2. Safety and reach pulled in opposite directions.** A fact injected into an agent's context has to be true, because a wrong one misleads the agent. Proving "this test refers to the symbol you changed" from source text alone kept producing false facts. Every fix that removed one narrowed the fact further. The ways out are compiler binding, runtime coverage, or a weaker sentence that claims less. Each costs weeks of work, or gives up part of what made the fact useful.

**3. It spoke at the wrong moment.** The failure link speaks when a test run fails. In every pilot task, the agent's mistake happens when its run passes: the incomplete fix turns the public test green while the real defect remains. In at least seven tasks, the hazard is a second place the change affects, which the sentence never names.

**4. Agents rarely needed it.** In the retained sessions, agents went straight to an edit or a rerun after 82 percent of failed runs. Earlier studies had Sonnet passing 34 of 34 and 57 of 60 coding tasks. The best assistance saved 6 to 9 percent of cost, within the noise. Fable judged that the fact would change the agent's next step in about 10 percent of deliveries.

**5. The benefit could not be measured.** At realistic conversion rates, the planned comparison of about 60 pairs has 10 to 15 percent power. With zero reach, the delivery gate fails before any measurement starts.

Fable estimated that even with reach repaired, the chance of a measurable benefit is 3 to 8 percent.

## What we learned

- **Check delivery before reading results.** The actor study's first report graded sessions in which no fact had been delivered.
- **Gating on prompt wording does not work.** Agents and users do not phrase tasks the way a case author expects.
- **A hook can deliver reliably.** The phase 2 route works on the stock installation: 35 of 35. Delivery was not the obstacle. Having something true and useful to deliver was.
- **Source-text binding is not proof.** Without a compiler or runtime witness, name binding in C# and Python could not be made both safe and useful.
- **Adversarial review earns its cost.** Independent probers and reviewers found false facts that the builders' own tests missed in every round. Their views also differed: a passing verdict from one did not mean the next found nothing.
- **Match the fact to where agents actually fail.** Agents go wrong on green runs and on second sites, not on red runs they already react to.
- **Count the opportunity first.** The phase 1 count was cheap and ran before anything was built. A reach count of the joins against the pinned repositories would have shown the problem before the review rounds.

## What remains

**Kept as record:**
- the plan, analyses, reports and ledger in this folder;
- the frozen case branches, tagged `bearing-frozen/*`;
- the held joins, tagged `bearing-hold/joins-746c983d`;
- the twelve private pilot tasks.

**Reusable:**
- the route proof and its fixes: absolute hook registration, the receipt sent with the event, and the installer's PATH-junction handling;
- the console receipt readers for `dotnet test` and pytest;
- the replay and opportunity-count tools in `scripts/bearing-study/`.

**To clean up:** the live AIRK service still carries the pilot setup: three small fixture indexes, with receipts and the failure link switched on. These should be removed when convenient. The [ledger](ledger.md) records exactly what was added.

**Where the work goes next:** the Workbench redesign treats hooks as a record of agent actions rather than a channel for injecting facts. Its proposals are in [`docs/campaigns/workbench-v2/`](../../../campaigns/workbench-v2/) and [`docs/campaigns/workbench-v2/analysis/codex/README.md`](../../../campaigns/workbench-v2/analysis/codex/README.md).
