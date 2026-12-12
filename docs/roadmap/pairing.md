# First-class AI pair programming

This file proposes making pair programming between AI agents a named, recorded way of working on AIRK, and something AIRK's Workbench can support for its users. It is proposed for after the 1.9 release. None of it is done for 1.9, and the owner must approve it before any work starts.

Statements marked **Observed** come from the repository's records at commit `978e1cbee` on `onnx/integrate`. Everything from "The proposal" onward is a proposal.

## Summary

- **Problem.** In 1.9, agents mostly worked alone and were reviewed afterwards. Reviews found real defects on every surface, but they found them late, after the work had been shown to the owner. Pairing happened once, between a design lead and implementers, and it was the part of the UI redesign the record credits with working.
- **Proposal.** Treat a pair as a unit of work: two agents, by default from different vendors, bound to one task, following a written protocol with named roles that swap. Apply the practices of eXtreme Programming (XP) where they fit agents, and say where they don't.
- **Limits.** Pairing roughly doubles what a task spends on models, so it is used where the record shows rework is likely, and not elsewhere. AIRK records and displays pair work. It does not run the pair: a person or their coordinating agent does.
- **First step.** A written protocol and a pilot of two pairs on post-1.9 tasks, measured against the 1.9 baseline below.

## The problem: what 1.9 shows

### How the work was organised

**Observed** ([current assignment](../campaigns/agent-current-work.md), [implementation plan](../campaigns/workbench-v2/implementation-plan.md), [final-days record](../history/campaigns/workbench-v2/release-1-9-final-days.md)):

| Role | Seat in 1.9 | What it did |
| --- | --- | --- |
| Coordinator | Claude Code | Recorded decisions, wrote dispatch briefs, reviewed contract and security changes, integrated |
| Implementers | Codex, mostly the Sol model, on several seats | Most implementation |
| Design lead | Codex, the Astra model | Reviewed every screen of the UI redesign, produced the mock-ups and audited all 604 findings |
| Independent reviewer | GitHub Copilot | Code review of each surface before its merge |
| Second reviewers | Grok and Antigravity | Security, contract and artifact reviews; independent fixtures and expected outcomes |

Two rules framed it. "No seat reviews its own code or the fixtures it wrote." And each assignment in the plan names an independent review partner.

### What worked

**Observed:**

- **The design pairing.** For the UI redesign, each implementer worked with the one design lead. The final-days record says this "kept the six surfaces visually consistent, while still letting them move in parallel". The ledger shows the loop in detail. Screens went back with a specific, checkable reason, and came back fixed: a label wrapping one letter per line, a missing unit on a deadline, a Light-mode control at about 1.16 to 1 contrast that passed at 14.24 to 1 after the fix.
- **Independent review.** It "found real issues on every surface": loosened tests, dropped coverage information, packaging gaps, a CI step that couldn't run, and an identifier that agents depend on changing silently (final-days record). The [UI fix inventory](../campaigns/workbench-v2/ui-fix-inventory.md) lists them by surface.
- **A reviewer changing a design.** Decision 21 exists because Antigravity found that, without sign-in, the service can't tell the browser from other programs running as the same account.
- **Disagreement escalated and recorded.** In decision 25 Antigravity recommended against the local HTTP token. The owner chose the token. The decision records both.
- **Test expectations written by someone else.** The assignment gave Grok the independent role fixtures and expected outcomes that other seats' code had to meet.
- **Checking against the real thing.** The control check exercised every control against a real private service. Of 1,049 reachable controls, 843 worked, 84 had to be fixed, and 122 could not be driven by the fixture and were accepted or sent to the owner's manual checklist (totals from the UI fix inventory). The final-days record says these checks found defects "that screenshot review and mocked tests had missed".

### What did not work

**Observed:**

- **Review came after the work, not during it.** Copilot's review of Management found 15 Admin tests and 2 VS Code tests failing on the branch, and test replacements that weren't recorded. On Browser Admin Search it found that a test had been loosened. Each finding meant rework on code that had already been presented as complete.
- **Approval came before verification.** The owner approved 441 numbered gallery entries: 371 screens on five surfaces and 70 layout changes. Sixty of those screens turned out to have no route in the product. The final-days record lists "Too many approvals before testing" under what went poorly.
- **Pairs integrated late.** "Cross-surface dependencies led to many disposable 'capture joins' before integration, and to several merge conflicts in shared files."
- **Roles never rotated.** The implementing model always implemented, the reviewing model always reviewed. No seat saw the work from the other side.
- **One design lead served six implementers.** That is a hub with spokes. It gave consistency, and it made one agent's queue the pace of six.
- **Self-review was still common.** The ledger uses the label "self-review" 44 times, as `AGENTS.md` requires when an agent works alone.
- **Review that never converges.** In the Bearing campaign the C# and Python joins "never passed review. Each round found new false facts", and to pass they "were narrowed until real commands no longer matched them" ([closure record](../history/campaigns/bearing/FAILURE.md)). More review rounds could not fix a design that was wrong.
- **Tests that were not independent.** A Copilot review found parity tests that "use one route as the expected result for another" ([known issues](../campaigns/workbench-v2/known-issues.md)).

The pattern: where two agents with different strengths worked on the same thing at the same time, quality held. Where one agent finished and another inspected afterwards, defects were found, but late and at the price of rework.

## The proposal

### What a pair is

A pair is two agent seats working on one task at the same time, under a protocol both were given, with these properties:

- **Different models by default.** Usually different vendors. The Bearing record notes that independent reviewers' "views also differed: a passing verdict from one did not mean the next found nothing". That difference is what pairing buys.
- **One task.** The pair is bound to a single entry in the task index proposed in [tasks.md](tasks.md). The task holds the acceptance criteria, and it is where the pair's shared context lives.
- **One worktree and one build.** `AGENTS.md` allows one Cargo owner per target. The driver owns the build. Ownership passes with the role, after the previous owner's compiler processes have exited.
- **Named roles that swap.**

| Role | Does | Does not |
| --- | --- | --- |
| Driver | Writes the change, runs the build and tests, commits | Approve its own slice |
| Navigator | Holds the acceptance criteria and the test list, reads each slice as it lands, challenges the approach, writes the next expectations | Edit the driver's files during the slice |

A pair does not replace the coordinator, who still integrates, or the owner, who still decides.

### Four protocols

A pair is started with one of these. Each ends with a short record in the task.

| Protocol | Use it for | Steps |
| --- | --- | --- |
| Propose and critique | Designs, contracts, plans | One agent drafts. The other critiques in writing against the owning contract and decisions. They converge on a short agreed text, or record the disagreement. No code until then. |
| Test first, split | Behaviour changes | The navigator writes the failing tests and expected outcomes from the acceptance criteria. The driver implements until they pass. The navigator reviews the diff. For the next slice they swap. |
| Implement and review, in slices | Larger changes | The work is cut into small slices. The navigator reviews each slice when it lands, not at the end. Roles swap at a slice boundary. |
| Build and verify | UI and anything a user operates | One agent builds the control table or fixture. The other runs it against a real private service and reports what didn't work. This is the 1.9 control check, done during the work. |

"Test first, split" also satisfies a standing rule. `AGENTS.md` says test expectations "must be independent of the code under test". When a different agent, on a different model, writes the expectation before the code exists, independence follows from the way the work is done and does not rely on discipline.

### XP practices, applied to agents

| XP practice | What it means for a pair of agents | 1.9 evidence | Proposed practice |
| --- | --- | --- | --- |
| Pairing | Two models on one task at once | The design pairing worked. Review after the fact found defects late. | The four protocols above |
| Role rotation | Each agent both writes and reviews | Roles never rotated. | Swap at slice boundaries. Record who drove each commit. |
| Test-first | The expectation exists before the code, written by the other agent | Independent fixtures worked. Some parity tests used the code under test as their oracle. | "Test first, split" for behaviour changes |
| Small releases | Small slices that each pass their checks | 485 commits in the integration branch's history are dated 10 December alone. The last version tag is `v1.8.7`, dated 1 November. | A slice is one reviewable commit with its checks. A pair's task ends in a landed change, not a branch. |
| Continuous integration | Integrate into the shared branch often and keep it green | Integration came late. The last hosted CI was red, unnoticed. | The pair rebases on the integration branch at every swap and lands through the existing integration train (decision 50). |
| Collective ownership | Either agent may change any code the task owns | Each surface had one owning seat. | Collective inside the pair. Shared contracts, generated outputs and package lists keep one writer, as the plan requires. |
| Simple design | Build what the criterion needs | Several mechanisms were built and then removed: launch codes and page leases (decision 20), a signature verifier with 38 dependencies (decision 71), freshness refusals (decision 69), index split (decision 85). | The navigator's standing question in "propose and critique": what is the least that meets the criterion? |
| Refactoring | Improve structure without changing behaviour, in its own commit | `AGENTS.md` already separates mechanical restructuring from behaviour change. | Unchanged. A refactoring slice is verified by unchanged test identities, and it does not need a pair (see below). |
| Sustainable pace | For agents: bounded context, bounded queues and bounded demands on the owner | 441 gallery entries for the owner to approve. The agent runtime "twice halted the diagnosis" of one harness fault (known issues). The owner asked on 10 December for "a more methodical working relationship". | A pair hands over to fresh sessions before its context degrades, using the task's handoff note. No more than two handoffs wait for review. The owner sees verified work only. |

### When to pair, and when not to

Pairing costs about twice the model spend of solo work on the same task. That is an estimate, and the pilot should measure it. So the default is solo work with independent review, and pairing is chosen for a reason.

| Pair | Why |
| --- | --- |
| Changes to wire shapes, digest inputs, persisted formats or contracts | A mistake is expensive, and `AGENTS.md` already requires a recorded decision |
| Security-sensitive changes | 1.9 used a second reviewer for these every time |
| Changes that cross several layers or both UI hosts | These produced the late-integration and parity defects |
| User-facing flows | The design pairing and the control check both paid off here |
| Any task that has already come back from review once | The first review showed the solo approach wasn't enough |

| Don't pair | Why |
| --- | --- |
| Mechanical restructuring verified by a script | The check is the reviewer |
| Regenerating generated files, version bumps, documentation edits | Low risk and cheap to review afterwards |
| Reproducing a failure | One agent and a clear receipt are enough |
| Exploratory spikes | Explore alone, then bring the result to "propose and critique" |
| Small fixes with a strong existing test | Independent review afterwards is enough |

The existing independent reviews stay. `AGENTS.md` says "Separately required security/contract reviews still apply", and a pair does not waive them: the pair's navigator is not the independent reviewer of a contract change.

### Resolving disagreement

A pair will disagree. The order of resolution:

1. **Evidence.** A failing test or a reproduction settles a factual question. The agent making the claim writes it.
2. **The record.** The owning `CONTRACT.md`, the decisions file and `AGENTS.md` settle what they cover.
3. **A limit.** Two written exchanges on one point. After that, the pair stops arguing.
4. **A third seat,** for technical questions inside existing authority. The coordinator, or a reviewer on a third model, decides and records why.
5. **The owner,** for anything `AGENTS.md` reserves: unresolved owner decisions, material scope expansion, a new crate, wire shapes, digest inputs and persisted formats. Also whenever a reviewer recommends against a security trade-off, as in decision 25.

Two further rules come from the record:

- **Dissent is kept.** The losing position is written into the task with its reasons, as decision 25 keeps Antigravity's recommendation.
- **Stop when review stops converging.** If two successive review rounds each find a new class of defect, the pair stops and takes the design back to "propose and critique". This is the lesson of Bearing's phase 4. Narrowing a design until the reviewer has nothing left to object to is not a pass.

### Cost control

- **Pair by rule, not by default.** The table above.
- **A ceiling per task.** Recorded in the task before the pair starts, as paid test batches already record their ceiling in the ledger before they run.
- **Small slices.** The navigator reads a diff and the task record. It does not re-read the repository each time.
- **Shared context, written once.** See the next section. Each agent re-deriving the other's context is the main avoidable cost.
- **One build.** One worktree and one Cargo target per pair. In 1.9 one seat's warm target reached 961 GB (current assignment, C: disk rule).
- **Stop rules.** The disagreement limit and the non-convergence rule above.
- **Measured.** Spend per accepted task and rework after acceptance, paired against solo, reported from the pilot.

### How a pair shares context

The pair's shared memory is the task record in [tasks.md](tasks.md), not either agent's private memory.

| What | Where it lives |
| --- | --- |
| What is wanted and how it will be judged | The task's description and acceptance criteria |
| What the pair agreed | A note on the task from "propose and critique", with any dissent |
| Who drove and who navigated each slice | The task history: each commit recorded with its driver and its reviewer |
| What the navigator found | Notes and evidence links on the task |
| Where the work stands | The handoff note: done, left, and the exact resume action |
| The evidence both rely on | AIRK search and reads over the same project scope, cited by indexed revision |

A fresh session of either agent can then join the pair from the record alone.

### How Workbench and recording could support pairing

AIRK already records most of what a pair needs. **Observed**, from the [decisions](../campaigns/workbench-v2/decisions.md):

| Existing mechanism | Use for pairing |
| --- | --- |
| Per-turn scoped agent connection, with every tool call recorded in the turn's trail (decision 78) | What each agent read, by turn |
| Host-observed turn activity (decision 65) | When each agent started and stopped |
| The write-folder change witness (decision 88) | Which files changed during each slice, labelled "Changed during this turn" |
| Saved decisions and notes with cited evidence (decisions 57 to 59) | The agreement record, and the dissent |
| The case witness (decision 60) | A receipt that the test run the pair relies on actually happened |
| Sub-agents under one user-started turn (decisions 2 and 16) | One way to run a pair inside Workbench |

Proposed additions, each small:

- **A role label on recorded turns:** driver, navigator or reviewer, with the pair's task ID. This is content-free metadata on the existing trail.
- **A pair view:** both agents' turns for one task side by side, the change report for each slice, the agreement record and any open disagreement.
- **A slice review hand-off:** the existing Review hand-off, opened on one slice's change report for the navigator.

**The limit that matters.** AIRK "runs no planning loop, starts no agent on its own and routes no model". The 1 December exception allows one agent CLI per user click, plus the sub-agents that agent starts while Allow sub-agents is on. So AIRK must not run the pair's back-and-forth by itself. There are three ways to stay inside the rule:

| Option | How it works | Fit with the rule |
| --- | --- | --- |
| A. An outside coordinator runs the pair | A person, or their coordinating agent in a tool such as Orca, starts both agents and passes turns. AIRK only records and displays. | Inside the rule today. This is how 1.9 worked. |
| B. One user-started turn, with the partner as a sub-agent | The person clicks once. The chosen agent starts its partner as a sub-agent, within the sub-agent limit (decision 16). | Inside the 1 December exception, if the partner counts as a sub-agent the agent starts. Sub-agents are off for browser turns (decision 26). |
| C. Workbench alternates two agents after one click | Workbench itself passes turns between the two. | Outside the rule today. It needs an explicit owner decision to widen the exception. |

This proposal recommends A first, then B as an experiment. C is listed so the owner can rule on it, and is not assumed.

## Alternatives considered

| Alternative | Assessment |
| --- | --- |
| Keep solo work with review afterwards | It found the defects in 1.9, but late. It remains the default for low-risk work. |
| Add more reviewers after the fact | Bearing shows that more rounds don't converge on a weak design, and each round costs a full review. |
| Pair two sessions of the same model | Cheaper to arrange. It loses the different view that made independent review worth its cost. Acceptable only when a second vendor is unavailable, and recorded as such. |
| Pair everything | Twice the spend on work where the record shows little rework. Rejected. |
| A cheaper model as navigator | Plausible for slice review. Unproven: the 1.9 reviews that found defects ran on full-strength models. A pilot question, not an assumption. |
| Mob work: three or more agents on one task | Higher cost and more coordination. The hub-and-spoke design review already showed one agent's queue setting the pace. Not proposed. |

## Risks

| Risk | Mitigation |
| --- | --- |
| Cost grows without a matching gain in quality. | Pair by rule, a ceiling per task, and the pilot's paired-against-solo figures. |
| Two agents agree with each other and both are wrong. | Different vendors by default, a test or reproduction for factual claims, and the independent third-seat review kept for contract and security changes. |
| The pair argues instead of working. | The two-exchange limit, then a third seat. |
| Rotation erodes "no seat reviews its own work". | The rule is applied per commit: every commit records a driver and a different reviewer. |
| A pair becomes a silo with private context. | Context lives in the task. A fresh session must be able to join from the record. |
| Two agents in one worktree collide. | One driver writes at a time. One Cargo owner. The swap is an explicit, recorded step. |
| Pairing support drifts AIRK into orchestration. | Options A and B only. AIRK records and displays. Option C needs the owner's decision. |
| The owner's review load grows. | The owner sees a pair's work only after "build and verify" has run. |

## Incremental plan

| Step | What happens | How it is judged |
| --- | --- | --- |
| 1. Write the protocol | A short maintained document with the four protocols, the roles, the disagreement order and the stop rules, plus a brief template for dispatching a pair. No code. | Reviewed by a seat on each vendor that will pair |
| 2. Pilot two pairs | Two post-1.9 tasks, one contract change and one user-facing fix, each run as a pair. Two comparable tasks run solo with review afterwards. | The measures below, reported for all four tasks |
| 3. Record pairs in tasks | Driver, navigator, protocol and rotation in the task record, once the task index exists | A fresh session joins a pair from the record alone |
| 4. Label recorded turns | The role label and task ID on the existing trail | The label appears on every surface that shows the trail, through the one canonical read |
| 5. Pair view in Workbench | Side-by-side turns, change report per slice, agreement and dissent | Owner approval of each screen, and the control check |
| 6. Experiment with option B | One user-started turn with a sub-agent partner, in VS Code and the console | Security review. Stop, teardown and sub-agent limits proven as decision 80 required for other adapters |

Steps 1 and 2 need no product change and give the evidence for the rest.

## How success is measured

Baseline figures are from 1.9, as recorded in the UI fix inventory and the final-days record.

| Measure | 1.9 baseline | What to compare |
| --- | --- | --- |
| Defects found after the work was presented as complete | 84 of 1,049 controls fixed during the control check, after design approval | The same count for paired work |
| Review findings that force rework | Present on every surface | Findings per task at independent review, paired against solo |
| Tests loosened or replaced without a record | Found by Copilot on two surfaces | Occurrences per task |
| Time a finished handoff waits for review | Not recorded in 1.9 | Recorded from the pilot onward |
| Model spend per accepted task | Not recorded per task in 1.9 | Paired against solo |
| Escalations to the owner | Not counted in 1.9 | Count and reason |
| Rotation actually happened | Never | Share of paired tasks where both agents drove |

Where 1.9 has no baseline, the pilot's solo tasks supply one. No figure here is a target yet. The pilot shows what a realistic target is.

## Open questions for the owner

1. **Which pairings?** Which two vendors pair by default for implementation, and which seat stays the independent third reviewer?
2. **Budget.** What ceiling applies to a paired task, and does pairing draw on subscription seats or on purchased credits?
3. **Mandatory rotation.** Must roles swap on every paired task, or only where both agents are qualified to drive?
4. **The design lead.** Should UI work keep one design lead for consistency (a hub), or pair each implementer with its own design partner under a shared style reference?
5. **Workbench as host.** Is option B acceptable inside the 1 December exception? Is option C wanted at all?
6. **Pairing for AIRK's users.** Is pairing a feature AIRK offers its users through Workbench, or first a working practice for this repository only?
7. **A cheaper navigator.** May the pilot test a smaller model in the navigator role?
8. **Where the protocol lives.** In `AGENTS.md`, or in a separate maintained document that `AGENTS.md` links?
