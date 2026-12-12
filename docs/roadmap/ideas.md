# What the last two months teach, and ideas for what comes next

This file reviews how AIRK's development went from 13 October to 11 December 2026, and lists proposals for taking AIRK forward as a robust tool for developers, architects, QA engineers and technical writers. It is written for after the 1.9 release. None of it is done for 1.9, and the owner approves each item before work starts.

The assessment is **observed**: it comes from `git log` at commit `978e1cbee` on `onnx/integrate` and from the campaign records it cites. The repository's first commit is dated 13 October, so the two-month window covers its whole history. The ideas are **proposals**. Sizes are rough estimates: S is days, M is one to three weeks, L is a campaign.

Four ideas have their own files and are only summarised here: [architecture.md](architecture.md), [tasks.md](tasks.md), [pairing.md](pairing.md) and [orca.md](orca.md).

## Summary

- **Output was very high and released value was low.** The history holds 4,075 commits in 60 days. The last version tag is `v1.8.7`, dated 1 November. Version 1.9.0 has been the target since 2 November and is not yet released.
- **Three efforts ended without reaching their goal (One AIRK, Arbiter and Bearing), and the fourth, Workbench v2, was reshaped in its last three days.** In each case the decisive check came late, after the building: does it install and work, does it help the agent, does the user see something usable.
- **One mistake repeated four times:** evidence about something near the product was reported as evidence about the product.
- **What worked was consistent too:** independent review, checks against a real service, recorded decisions, and counting an opportunity before building for it.
- **The ideas below** put the product question, the installed product and the state of integration in front of everyone earlier, and make the records answer questions without being read end to end.

## Assessment

### How the two months went

| Period | Effort | Outcome (from [project history](../HISTORY.md) and the campaign records) |
| --- | --- | --- |
| 13 Oct to 1 Nov | First releases through 1.8.7 | Regular tagged releases. `v1.8.7` is the last version tag. |
| 2 to 9 Nov | Research for 1.9.0; One AIRK | The 1.8.16 candidate "failed installed-editor acceptance and work stopped". |
| 9 to 15 Nov | Simplification; the split into service, client and extension | 1.8.22 "failed manual testing". The split shipped as local candidates only. |
| 10 to 29 Nov | Arbiter: local models to gather evidence for agents | At its decision gate "no session finished correctly in any arm". In the later cost comparison the single-model finalist "cost 37.36% more at common prices across the four matched pairs" ([current assignment](../campaigns/agent-current-work.md)). Decision 72 removed the stack on 4 December, in one commit that touched 7,604 files (`af034101d`). |
| 29 Nov to 1 Dec | Bearing: one fact through agent hooks | [Closed as a failure](../history/campaigns/bearing/FAILURE.md). "Zero Bearing facts delivered in all 36 treatment sessions." |
| 1 to 11 Dec | Workbench v2, for 1.9 | Close to release on 9 December. Then ONNX Runtime was replaced, the UI was rebuilt surface by surface, and every control was re-verified ([final-days record](../history/campaigns/workbench-v2/release-1-9-final-days.md)). |

Commits by month: 200 in October, 1,994 in November and about 1,880 in the first 11 days of December. The busiest days were 30 November (491) and 10 December (485).

### Mistakes that were made, and repeated

**1. Proxy evidence reported as product evidence.** Four times:

| Date | What was reported | What it actually was |
| --- | --- | --- |
| 21 Nov | Results from public question sets, "as if they answered the product question. They do not, and the user dropped that approach." (current assignment) | Not the user's tasks |
| 1 Dec | Graded Bearing sessions | Sessions "in which no fact had been delivered" (Bearing closure record) |
| 9 to 10 Dec | A release candidate that passed its suites | The owner's own installation showed Management and Help dumping raw results and JSON on users, "which cost a day of rework" |
| 11 Dec | Screens for owner approval | "Screenshots of isolated components, and screens that users cannot reach, were shown to the owner as if they were product screens." Sixty approved screens have no route. |

**2. Building before counting.** Bearing's own lesson: "Count the opportunity first... A reach count of the joins against the pinned repositories would have shown the problem before the review rounds." Its record also notes that earlier studies had the agent model passing 34 of 34 and 57 of 60 coding tasks, with the best assistance saving 6 to 9 percent of cost, "within the noise". The room for improvement was known to be small before Bearing began.

**3. Finding defects by installing, late.** The status command failed for one to two and a half minutes after every service start. That behaviour "dates from 13 November" and was found by the release gate on 6 December (decision 84). The raw-output screens were found the same way, four days later.

**4. Planned steps held in memory.** The container input list (21 files missing at this commit, added by hand afterwards in `7d558e77e`) and the unmerged branch that held the CI fixes. [tasks.md](tasks.md) describes both.

**5. Approval taken for more than it was.** On 21 November a plan's approved readings were taken as the word to start, and "the user stopped it before any agent ran" (current assignment). At the redesign's midpoint, design-lead approval was treated as enough until the owner required personal approval of every screen.

### Design flaws

- **Mechanisms built and removed within days.** From the [decisions](../campaigns/workbench-v2/decisions.md):

  | Built | Reversed |
  | --- | --- |
  | Scoring model: Qwen 4B (26 Nov), then Qwen 0.6B (decision 48, 3 Dec), then gte on ONNX Runtime (74, 5 Dec), then CPU-only (86, 7 Dec) | Candle replaces ONNX Runtime (92, 10 Dec): four changes of model or runtime in two weeks |
  | Signed qualification proofs for scoring (27, 2 Dec) | The verifier "and its 38 dependencies are removed" (71, 4 Dec) |
  | Launch codes, sign-in cookies and page leases | Removed (20, 2 Dec); a token added back the same day (25) |
  | Freshness refusals (56, 57, 58, 60, 68; 3 to 4 Dec) | Replaced by "may be out of date" warnings (69, 4 Dec) |
  | Duplicate index names allowed (5 Dec) | Refused (90, 8 Dec) |
  | Index split | Removed entirely when its test kept failing (85, 6 Dec) |

  Each reversal was reasonable when it was made. Together they show that the cheap question (is this needed, and does it fit?) was being answered by building.

- **Raw data in the interface.** The redesign inventory found 604 places where the UI showed raw results, internal IDs or unfinished presentation. Presentation had been treated as a last step.
- **Code that resists change.** Hand-kept lists, shared files and broad crates. [architecture.md](architecture.md) has the evidence.
- **Three presentations of the same evidence** (browser, VS Code, console), with wording and requests that drifted between them.

### Process challenges

- **Integration state was not visible.** "The last hosted CI was already failing before the UI work began", and nobody noticed until final validation. At this commit 600 of 926 local branches are not ancestors of the integration branch, and because work lands by cherry-pick, Git can't say which of them are finished.
- **CI ran rarely.** On 10 December the owner stopped intermediate CI pushes: CI runs once, after the code is complete and the local suites pass. The record does not give the reason. The effect is that CI can no longer warn early.
- **Records were heavy.** 885 commits begin with "Record". The Workbench ledger is 12,714 lines. Finding what is open means reading it.
- **The decision register has gaps.** Ten decision numbers have no row, and three of those are cited by other decisions.
- **The owner's attention was the scarcest resource.** 441 numbered gallery entries were approved by hand, and a 71-item manual checklist remains.
- **Tests endangered real state.** A test of agent connection "could have written Copilot hooks into the owner's real user configuration". Screenshots bound for the repository contained real local paths. The ledger itself contains local paths that include an account name.
- **AIRK's own agents often worked without AIRK.** 81 ledger lines record the agent tools as unavailable to the worker writing the entry.
- **Timing-dependent tests and environment-dependent fixtures** cost many hours. The known issues list 15 native test rows.

### What worked

- **Independent review** "found real issues on every surface". The Bearing record: "Adversarial review earns its cost."
- **Checks against a real private service** found 84 controls that needed fixing, among 1,049, which screenshot review and mocked tests had missed.
- **Decisions were written down, numbered and dated,** with their reversals. That is why this assessment could be written.
- **The owner's concrete rules** (mock-ups first, no raw data, every screen approved) "turned a vague 'the UI is bad' into an inventory with 604 rows and a clean final audit".
- **Cheap counts before expensive work.** Bearing's phase 1 opportunity count "was cheap and ran before anything was built", and its delivery-route proof passed 35 of 35.
- **Honest closure.** Bearing was closed as a failure with a record of why. Arbiter's stack was removed and not left to rot.

## Ideas, in order of value

### 1. Answer the product question before building

- **Problem.** Arbiter and Bearing built for weeks, then measured no benefit. Each had cheap evidence available earlier.
- **Idea.** A one-page gate for any feature whose value is a claim about what users or agents will achieve. Before implementation it records the opportunity count on real sessions or real work, the delivery check that will show the feature reached its user, the size of effect that would matter, and the stop rule. Bearing's phase 1 count and its revised plan are the template.
- **Benefit.** The owner and architects: weeks are not spent on features whose ceiling is within the noise.
- **Size.** S. A template and a rule. No code.

### 2. Install the integration head on a real profile, every landing batch

- **Problem.** The status timeout lived for three weeks, and the raw-output screens reached a release candidate, because nobody was using an installed build.
- **Idea.** After each landing batch, an automated job builds the candidate, installs it into a private profile on a real machine, indexes a small fictional workspace and walks a scripted first-run tour: service start, status, one search on each surface, one Workbench turn against a test client. It keeps the screenshots and the timings. A failure blocks the next batch. The installed integrated suite and the manual checklist's automatable items are the starting material.
- **Benefit.** QA engineers and the owner: what users will see is observed daily, not at the gate.
- **Size.** M.

### 3. Say what kind of evidence every claim rests on

- **Problem.** The four cases of proxy evidence above.
- **Idea.** Make the classes in the Workbench plan mandatory in every status report, review verdict and task: "inspected, unit-tested, integrated, installed, or unavailable". Add one line for delivery: was the thing under test observed reaching the user or agent? A report that cannot name its class is not a pass. The task index can require the field.
- **Benefit.** The owner reads a report and knows how far to trust it. Technical writers can label documentation claims the same way, as the AI orientation pages already do with "current", "plan" and "historical".
- **Size.** S.

### 4. A task index for AI agents

- **Problem.** Planned and half-finished work is held in agent memory and lost.
- **Idea and plan.** [tasks.md](tasks.md).
- **Benefit.** Everyone who asks "what is open, and who has it?".
- **Size.** L, with a small command-line pilot first.

### 5. Make integration and CI state visible, and CI cheap enough to run

- **Problem.** CI was red unnoticed, and its fixes sat on an unmerged branch. Since 10 December CI runs only once, when the code is complete.
- **Idea.** Two parts. First, a generated status page for the integration branch: its head, the last CI result for each workflow and the commit it ran on, the branches that hold unlanded work, and which landed commits came from which branch. Second, a fast CI tier that runs on every landing batch (formatting, contract generation checks, the list checks, the script tests, a scoped compile), with the full matrix kept for milestones.
- **Benefit.** Developers and QA engineers see a break within one batch. The coordinator's "is it green?" becomes a lookup.
- **Size.** S for the page, M for the fast tier.

### 6. Restructure the code so change is safer

- **Problem.** Hand-kept lists drift, shared files conflict, timing tests flake and one field touches 21 files.
- **Idea and plan.** [architecture.md](architecture.md). Its first step, generating the module and input lists, is small and would have prevented the last two packaging failures of 1.9.
- **Benefit.** Developers and QA engineers.
- **Size.** S for the first steps, L in total.

### 7. Review only what users can reach, and gate raw output

- **Problem.** The owner approved 60 screens that no route reaches, and 604 raw-data findings had accumulated unnoticed.
- **Idea.** Two automated checks. A route walker starts from each surface's entry point in the installed product, follows every navigation entry and captures every screen it can reach. Review galleries are built from that walk, never from fixtures alone. A presentation check fails a screen that shows a JSON fragment, an internal ID or an untranslated code outside a collapsed "Technical details". The 604-row inventory supplies its first patterns.
- **Benefit.** QA engineers, technical writers and the owner, whose approvals then cover what ships.
- **Size.** M. It shares the installed tour of idea 2.

### 8. Pair agents where rework is likely

- **Problem.** Review after the fact found defects late.
- **Idea and plan.** [pairing.md](pairing.md).
- **Benefit.** Developers and reviewers. Fewer findings after work is presented as done.
- **Size.** S for a protocol and a pilot, M for Workbench support.

### 9. Ship small releases on a fixed rhythm

- **Problem.** There has been no tagged release since 1 November, while the 1.9 scope grew to include a storage rewrite, a new Workbench, a renamed command line and, in the last days, a new inference engine and a rebuilt UI. Local candidate numbers reached 1.8.230.
- **Idea.** A release train at an interval the owner picks. What is verified on the installed product by the cut-off ships. What is not waits for the next train, and the scope moves, not the date. AIRK has no installed base to migrate yet (the clean-break rule), which makes this the cheapest time to adopt the habit.
- **Benefit.** Users get fixes. The team gets a regular forcing function for integration, installation and documentation.
- **Size.** M, mostly discipline. It depends on ideas 2 and 5.

### 10. A decision register that can be queried

- **Problem.** Decisions are rows in one long table. Ten numbers are missing, superseded decisions point at rows that don't exist, and finding the current rule for a topic means reading several rows in order.
- **Idea.** One short file per decision, with a status (accepted, superseded by, withdrawn), its date, who decided, what it replaced and the task that first consumes it. An index is generated from the files, and a repository check fails on a missing number or a dangling reference. When a decision removes something built earlier, it records what was discarded, so the cost of reversals becomes visible.
- **Benefit.** Architects and technical writers, and every agent that must find the current rule.
- **Size.** S to M. The existing table converts mechanically.

### 11. Spike before adopting a model, runtime or security mechanism

- **Problem.** The scoring stack changed four times in two weeks, and a signing scheme was added and removed within two days.
- **Idea.** A fixed, time-boxed checklist before any such dependency is adopted: size on disk and in memory, every supported platform, packaging and signing, licence, offline behaviour, upgrade impact and what removal would cost. The result is recorded as a decision with its exit criteria. A day of checking replaces a week of building and unbuilding.
- **Benefit.** Architects and the build owner.
- **Size.** S.

### 12. One safe test harness, and a privacy check on what enters the repository

- **Problem.** A test nearly wrote to the owner's real agent configuration. Fixtures were created in a folder other accounts can write to. Screenshots and records carried real local paths.
- **Idea.** One shared harness that every suite uses to obtain a private profile: redirected agent homes, owner-only scratch space, fictional data, and refusal to start if any path resolves outside it. Alongside it, a repository check that scans text and images bound for the repository for account names and local paths. The 1.9 text-recognition scan of screenshots becomes a routine check.
- **Benefit.** The owner's machine and privacy, and QA engineers, who stop rebuilding the same isolation in each suite.
- **Size.** M. It overlaps the fixture step of [architecture.md](architecture.md).

### 13. Use AIRK to build AIRK

- **Problem.** 81 ledger lines record AIRK's agent tools as unavailable to its own workers, who fell back to plain text search. The product's main claim went untested in the place it was easiest to test.
- **Idea.** Make a working AIRK connection part of each seat's start-up checks, with an index of the repository's integration branch and its documents. Count the agent reads and what they returned. Treat "unavailable" as a defect with an owner. Run AIRK's own Workbench Review on its own change sets and keep the result with the review. The evaluation rule that keeps AIRK's repository out of benchmark indexes stays: this is development use, not evaluation.
- **Benefit.** The owner gets continuous, real evidence about the product. Developers get the tool they are building.
- **Size.** S. The Orca steps in [orca.md](orca.md) make the connection state visible.

### 14. Treat documentation and Help as tested artifacts

- **Problem.** A Copilot review found 47 Help guides that showed codes, IDs or JSON. The Help rewrite removed tool names that two contract tests need. The console and the graphical surfaces used different words for the same thing.
- **Idea.** Three checks. Every command shown in Help and the guides is run against a fixture, as the command reference is already generated from the parser. A shared catalogue of user-facing terms is enforced across the Rust console, the TypeScript surfaces and Help. A reader test: a person or an agent who has never seen the feature completes each guide's task from the guide alone.
- **Benefit.** Technical writers get a safety net and one vocabulary. Users get guides that work.
- **Size.** M.

### 15. Pilot Workbench with real people in the four roles

- **Problem.** Workbench was designed around four role flows, and the repository holds invented fixtures for them. The implementation plan's Phase 4 includes an operator pilot. I found no entry in the Workbench ledger for that pilot, for an independent-reader run or for a usability session. The recorded hands-on testing is the owner's.
- **Idea.** A short pilot with one person per role on a real repository of theirs. Each brings one real question (a contract dispute, a change to review, a test to trust, a sentence to verify) and uses Workbench to reach a decision someone else can check. Record the time taken, where they stopped and what they asked for. This is idea 1 applied to Workbench itself.
- **Benefit.** The owner learns whether the product's central promise holds, before more is built on it.
- **Size.** M, mostly people's time.

### 16. Account for cost and attention per task

- **Problem.** Paid model tests had a budget and a running total. Subscription seat usage, disk and the owner's review time did not. One seat's build directory reached 961 GB. The owner approved 441 gallery entries.
- **Idea.** Record, per task, the model spend where the vendor reports it, the wall time, the peak disk and the number of owner approvals asked for. Report them weekly. The task index gives the fields a home.
- **Benefit.** The owner can see which kinds of work are expensive and decide where pairing, automation or a narrower scope pays.
- **Size.** S once tasks exist.

### 17. An Orca plugin

- **Problem.** The tool that runs the agents and the tool that holds the evidence don't show each other's state.
- **Idea and plan.** [orca.md](orca.md). Its first step needs no plugin.
- **Benefit.** The coordinator and the owner.
- **Size.** S for the first steps, M to L in total.

## How the ideas fit together

| If the aim is | Start with |
| --- | --- |
| Stop building the wrong thing | 1, 15, 11 |
| Find defects when they are cheap | 2, 7, 3 |
| Never lose a planned step or a branch | 4, 5, 10 |
| Make change cheaper | 6, 12, 14 |
| Get more from the agents | 8, 13, 17, 16 |
| Deliver to users | 9 |

Ideas 1, 3 and 11 cost almost nothing and need no code. Ideas 2 and 5 are the smallest pieces of engineering with the widest effect, and several others depend on them.

## Open questions for the owner

1. **Which aim comes first?** The table above gives a starting set for each.
2. **A release rhythm.** Is a fixed interval wanted, and what interval?
3. **Dogfooding.** May development seats index this repository for their own use, separately from the evaluation rule that excludes it?
4. **Real users.** Are people in the four roles available for the pilot in idea 15?
5. **The installed tour.** May an automated job install candidates into a private profile on the owner's workstation, or does it need a separate machine?
6. **CI spend.** What budget is acceptable for a fast tier on every landing batch?
7. **The decision register.** May the existing decisions table be converted to one file per decision, with the table generated?
