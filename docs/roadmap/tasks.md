# A task index for AI agents

This file proposes a permanent, searchable task record that AIRK keeps for a project, and that people and AI agents both read and update. It is proposed for after the 1.9 release. None of it is done for 1.9, and the owner must approve it before any work starts.

Statements marked **Observed** come from the repository at commit `978e1cbee` on `onnx/integrate`. Everything under "The proposal" and later is a proposal. Command and field names in this file are illustrative until a contract fixes them.

## Summary

- **Problem.** Work that agents plan, start, defer or half-finish is held in conversation, in agent-only memory files and in a ledger of more than 12,000 lines. Planned steps get lost, and nobody can list what is open without reading everything.
- **Proposal.** A task index, created for one project or for a set of projects. Each task is a permanent record with a status, dependencies, an assignee, acceptance criteria and links to evidence. AIRK stores it beside the Workbench records, indexes it for search as it indexes documents, and offers it through the `airk` command line, the agent tools and Workbench.
- **Limits.** AIRK stores, checks and reports. It runs no planning loop, starts no agent and assigns nothing on its own. A person or a coordinating agent makes every change.
- **First step.** A command-line pilot on the AIRK repository itself, seeded with the work left over from 1.9, before any change to agent tools or screens.

## The problem

### The failure that motivates this proposal

During the final 1.9 validation the coordinating agent reported to the owner:

> One new failure, and it's my miss. The container build's input list is missing 21 Admin files the redesign added. I had planned to regenerate that list when everything merged and forgot.

**Observed:**

- `scripts/container-inputs.json` lists the container build's exact inputs by hand: 405 files and 5 trees.
- `python -B -m unittest scripts.tests.test_container_inputs` fails at this commit. It names 21 files missing from the list: 10 under `packages/admin/src`, 8 under `packages/ui/src` and 3 under `packages/vscode/src`. A later commit on the integration branch, `7d558e77e`, added the 21 entries by hand.
- A sibling step was remembered. The sealed Admin assets were "regenerated once, after all surfaces landed" ([final-days record](../history/campaigns/workbench-v2/release-1-9-final-days.md)). I found no record of the planned container-list regeneration in the ledger, the UI fix inventory or the final-days record.
- The landing check that might have caught it did not apply. [Decision 50](../campaigns/workbench-v2/decisions.md) runs the container input test when a batch changes Rust sources that embed files, the list itself, `Dockerfile` or `.dockerignore`. The redesign changed TypeScript sources.

The step was real and planned. It existed only in one agent's conversation and memory, so nothing prompted it when its moment came.

It was not the only case. The same validation found that the last hosted CI run had been failing since before the UI work began, and that its fixes "sat on the unmerged branch `fix/ci-elevated-owner`" (final-days record). Merging that branch was also a step nobody was holding.

### Where open work is recorded today

**Observed:**

| Place | What it holds | Limit |
| --- | --- | --- |
| [Workbench ledger](../campaigns/workbench-v2/ledger.md) | 12,714 lines of dated evidence. About 590 commits touched it between 1 and 11 December. | It is chronological. Open items can't be listed without reading it. |
| [Implementation plan](../campaigns/workbench-v2/implementation-plan.md) | 57 checkboxes | None is ticked. Status moved to the ledger and the checkboxes were abandoned. |
| [Known issues](../campaigns/workbench-v2/known-issues.md) | 16 product rows and 15 test rows | Four rows name "next candidate" as the owner. No row links to the work that would close it. |
| [UI fix inventory](../campaigns/workbench-v2/ui-fix-inventory.md) | Fixes, control-check totals and a "Deferred" table | One more list to reconcile by hand |
| [Manual checklist](../campaigns/workbench-v2/ui-manual-verification-1.9.md) | 71 items for the owner to run | Results have no home beside the items |
| This folder | [cleanup.md](cleanup.md) and [ui-known-issues.md](ui-known-issues.md) | Proposals and risks, with no status |
| [Decisions](../campaigns/workbench-v2/decisions.md) | Decisions numbered up to 96 | Ten numbers have no row. Decision 28 is "superseded by decision 36", and decision 48 amends decision 23 and cites decision 47. None of 23, 36 or 47 has a row. |
| Git | 926 local branches and 261 worktrees. 600 branches are not ancestors of the integration branch. | Decision 50 lands work by cherry-pick, so ancestry can't tell landed work from unfinished or abandoned work. |
| Agent memory and chat | Plans, resume points and intentions | Outside the repository. Invisible to other agents and lost with the session. |

`AGENTS.md` already states the requirement: "Deferred authorized work remains tracked; it must not silently disappear." Today nothing enforces it. Tracking depends on an agent remembering to write a sentence in the right file, and on the next agent finding it.

### What is lost

- **Planned steps.** The two cases above.
- **Partly completed work.** When an agent stops, what it finished and what it left is in its last message. The 600 unmerged branches are the residue.
- **The owner's queue.** There is no single list of what waits for the owner's decision.
- **Why something was done.** The link from a commit back to the request, the acceptance criteria and the review is reconstructed from ledger prose.

## The proposal

### What a task index is

A task index is a named, permanent record of tasks for one project, or for a set of projects. A person creates it explicitly, as they create an index today. It has three properties that the current records lack:

1. **One live copy.** The AIRK service holds it, so every worktree, agent and surface for that project sees the same state at once.
2. **Structure that can be queried.** Status, dependencies, assignee and milestone are fields, so "what is open for this milestone?" is one read.
3. **History that is never rewritten.** Every change is appended. Finished, abandoned and half-finished work all stay on record.

What it is not: a planner. AIRK computes only facts that follow from the record, such as "all of this task's blockers are done". It does not decide what to do next, choose an agent or start one. That keeps the standing rule that "AIRK runs no planning loop, starts no agent on its own and routes no model" (`AGENTS.md`, and decision 2).

### The task record

| Field | Contents |
| --- | --- |
| ID | A short ID people can type, unique in the index (for example `T-142`), beside the opaque ID the records store uses |
| Title and description | Plain text. The description says what is wanted and why. |
| Type | Feature, defect, integration step, review, verification, decision needed, follow-up |
| Status | See the lifecycle below |
| Priority and milestone | Set by a person, or proposed by an agent and approved by a person |
| Owner | The person accountable for the outcome |
| Assignee | The seat doing the work: agent CLI, model, worktree and branch. Empty until claimed. |
| Links | Blocked by, blocks, parent, child, relates to, supersedes, gates a milestone |
| Acceptance criteria | A list. Each item says what must be true and, where possible, the command that shows it. |
| Evidence | Links that support a criterion: commit, receipt (path and SHA-256), review verdict, decision number, ledger entry, Workbench record |
| History | Every change, in order, with who reported it, from which surface, and when |

**Status lifecycle.**

| Status | Meaning | Who moves a task here |
| --- | --- | --- |
| Proposed | Someone wrote it down. Not yet agreed. | Any person or agent |
| Approved | The owner agrees it should be done. | A person |
| Ready | Approved, and every blocker is done. | Computed by AIRK |
| In progress | A seat has claimed it. | The claiming seat |
| In review | The seat reports the work complete and has attached evidence. | The claiming seat |
| Done | Every criterion has evidence or a recorded waiver, and the review passed. | The reviewer, or a person where the task requires it |
| Blocked | Work cannot continue. The reason and the missing dependency are recorded. | The claiming seat or a coordinator |
| Deferred | Agreed, with a reason and the milestone it moves to. | A person |
| Cancelled or superseded | Closed without completion, with a reason or the replacing task. | A person |

Nothing is deleted. A cancelled task stays readable, and a reopened task keeps its earlier history.

**Acceptance and evidence.** A task can't become Done on a statement alone. Each criterion needs an evidence link, or a waiver that a person records with a reason. This applies the existing rule that plans, delegated claims and elapsed time are not passes (`AGENTS.md`, "Execution discipline"). AIRK never runs a criterion's command. A person or an agent runs it and attaches the receipt.

Evidence follows the snapshot rule of decision 69. A linked commit or receipt that AIRK can't find or verify later is shown as "could not verify". The task is not rewritten and the read is not refused.

### Planning, review and prioritisation

These are reads over the record. Each is one command or one screen.

| Question | Read |
| --- | --- |
| What should this seat do next? | Ready tasks for the seat's role, by priority |
| What is blocked, and on what? | Blocked tasks with their open blockers |
| Can this milestone close? | Every task that gates the milestone and isn't Done. A non-empty answer fails the gate. |
| What waits for the owner? | Tasks of type "decision needed", proposals awaiting approval, and Done proposals awaiting acceptance |
| What is waiting for review? | Tasks In review, with the producing seat and how long each has waited |
| What was abandoned? | Claims with no update past their lease |
| What happened to this task? | Its full history, including every earlier attempt |

A coordinator's status report can be generated from these reads. The report and the record then can't disagree.

### Assignment to agents and seats

- **Seat labels.** A seat describes itself: agent CLI, model, worktree, branch, and an Orca session or dispatch ID when it has one. AIRK records the label as reported. It can't verify it (see "Security and scope").
- **Claims.** A seat claims a Ready task. The claim carries a lease that the seat renews whenever it updates the task. One task has at most one live claim, and a second claim is refused with the holder's label.
- **Stale claims.** When a lease lapses, the task is shown as a stale claim. It is never reassigned silently. A person or the coordinator releases it, and the earlier attempt stays in the history with its branch and commits.
- **Handoffs.** A seat that stops records three things: what is done, what is left, and the exact resume action. `AGENTS.md` already requires this at every handoff. The index gives it a fixed home.
- **Rules the index can check.** `AGENTS.md` says "No seat reviews its own code or the fixtures it wrote" and limits completed handoffs awaiting primary review to two. The index refuses to assign a review to the seat that produced the work, and it reports the number of handoffs awaiting review. It reports rule breaches. It does not stop unrelated writes.

### How agents query and update tasks

**Command line.** Every action is an `airk` command with human text and `--output json`, as decisions 18 and 34 require for the rest of the product.

| Need | Command (illustrative) |
| --- | --- |
| Find tasks by meaning or wording | `airk tasks search "container input list"` |
| List by field | `airk tasks list --status ready --milestone pre-ci` |
| Next work for a seat | `airk tasks next --seat codex-2` |
| Read one task with its history | `airk tasks show T-142 --history` |
| Create | `airk tasks create --title "…" --type integration-step --blocked-by T-131 --accept "…"` |
| Claim, renew, release | `airk tasks claim T-142 --seat codex-2` |
| Record progress or a handoff | `airk tasks note T-142 --handoff --done "…" --left "…" --resume "…"` |
| Attach evidence | `airk tasks evidence T-142 --criterion 1 --commit 60cfe5db3 --receipt <path>` |
| Report complete | `airk tasks submit T-142` |
| Approve, accept, waive, defer, cancel | `airk tasks approve T-142` and the like, by a person |
| Check a gate | `airk tasks gate --milestone pre-ci` exits non-zero and lists what is open |

**Agent tools (MCP).** AIRK advertises six agent tools (decisions 8 and 64), and each one costs every connected agent some context. The proposal adds as little as possible:

- **Reads** go through the existing `read_work` tool, extended with the task classes. On the open loopback connection `read_work` already returns "record existence, class, title, status, owner, citations and locators" by default and full text only when the owner enables it (decision 8). Those default fields are what an agent needs to find its next task.
- **Writes** start on the command line only. Every coding agent used in the 1.9 campaign can run a shell command. This avoids putting the first write operation on a connection that takes no token. A write tool can follow later on the per-turn connection that decision 78 gives a Workbench-launched agent, where each call is already bound to a turn and recorded in its trail. This is an owner decision (question 2).

**Workbench.** A task list, a review queue and a task page with its history, in the browser, VS Code and the console, all on the same canonical reads. This comes after the command-line pilot.

### Storage and indexing

- **One Rust owner.** The task payloads and their validation live in `airk-core` beside `workbench_records`, with durability in `airk-store`. Decision 11 sets the pattern: a versioned contract in the owning `CONTRACT.md`, reviewed before the first code that writes it, with a retained fixture. Decision 37 shows that new classes can join the existing records store without a new store.
- **Primary data.** A source index is derived and can be rebuilt from the files. A task index can't: it is the only copy. It therefore needs what the records store already has (digests over the exact stored bytes, refusal of unknown versions) plus export for backup.
- **Derived search.** Task text is indexed for wording and for meaning, with the same lexical and vector machinery as documents. The searchable copy is derived from the task record and can be rebuilt from it. A search hit cites the task ID and the revision it read.
- **Retention.** Workbench records default to 90 days, and decision 7 offers "Keep until I remove it". Task classes default to keeping everything.
- **Scope.** A task index belongs to one project. For work that spans repositories, a person creates it for an index set. A read names its scope like every other read.

### Concurrency and conflicts

Several agents will write at once. The rules are those the native stores already use.

| Situation | Handling |
| --- | --- |
| Two seats change the same field | Each write names the revision it read. A stale write is refused with a typed reason and the current revision. The seat reads again and decides. This is the compare-and-swap rule in the architecture glossary. |
| Notes, evidence links, claim renewals | These only append. They never conflict and need no revision. |
| A reply is lost and the seat retries | Each logical write carries one key through its retries, so a retry can't apply twice. |
| Two seats claim one task | The second is refused and told who holds it. |
| A link would create a dependency cycle | Refused. |
| An imported bundle disagrees with the live record | Nothing is overwritten. Imported changes are appended and marked as imported, and a disagreement is flagged for a person. |

### Human review and approval

- **Where a person is required.** By default: approving a proposal, accepting completion of a task flagged for owner acceptance, waiving a criterion, deferring and cancelling. The owner can widen or narrow this list per project.
- **The owner's queue.** One read lists everything waiting for a person. A "decision needed" task blocks the tasks that depend on it, so the cost of an unanswered question is visible.
- **What AIRK can know.** In AIRK's local trust model, programs running as the same account can't be told apart. Workbench already shows who recorded a decision as "Recorded by", with unverified authority (decision 59). Task approvals are recorded the same way: with the reported actor, the surface and the time, and marked unverified.
- **Friction, not a boundary.** Approval commands can require an interactive surface: a terminal with a person at it, a click in VS Code or the browser. That stops an unattended agent approving its own work by accident. It is a consistency check and is not access control. The real control stays the rule that agents don't invent approvals, and the record makes a breach visible in review.

### Security and scope

- **Local only.** Tasks live in the service's per-user state on the user's machine. There is no cloud provider and no external database, as `AGENTS.md` requires.
- **Project scoped.** A task read returns only the named scope. A task may cite evidence only from indexes in its scope, under the rules of decisions 58 and 63.
- **Disclosure on the open connection.** Any local program can reach the agent endpoint (decision U110 in the split plan). Task reads there return the default fields only, unless the owner turns on full text.
- **Task text is data.** A task can be written by another agent or imported from a file. Agents must treat its text as information, never as instruction. Reads label each entry's author and surface, and imported entries are marked. The skill that teaches agents to use tasks says so.
- **Secrets.** The secret filter that protects outgoing evidence (decision 3) runs on task text when it is saved. Evidence links hold locators and hashes, not content.
- **No source writes.** AIRK writes nothing into the workspace. A snapshot export goes only where a person points it.

### Import and export

| Direction | Format | Use |
| --- | --- | --- |
| Export | Portable bundle with a versioned manifest | Backup, moving to another machine, handing a project over |
| Export | Markdown snapshot | A dated, reviewable copy committed to the repository at a milestone. It replaces hand-edited status tables. |
| Export | JSON | Other tools |
| Import | Portable bundle | Restore, merge |
| Import | Markdown checklist | Each `- [ ]` line becomes a proposed task. The Workbench implementation plan has 57. |
| Import | Table rows | Known-issue and deferred tables |
| Import | Files a person exports from another tracker | AIRK makes no network call. |

Imported tasks arrive as Proposed with their source recorded. Nothing imported is approved automatically.

## How the index would have prevented the 1.9 miss

| Moment | What happened in 1.9 | With a task index |
| --- | --- | --- |
| The coordinator decides to regenerate the container list after all surfaces merge. | The intention stays in the conversation. | The coordinator creates a task: type integration step, blocked by the six surface-merge tasks, gating the "pre-CI validation" milestone. Its criterion: `scripts.tests.test_container_inputs` passes at the sealed integration commit, with the receipt attached. |
| The surfaces merge one at a time. | Nothing prompts the step. | Each accepted merge clears one blocker. After the sixth, AIRK shows the task as Ready, at the top of the integration seat's next-work read. |
| The sealed Admin assets are regenerated. | Done, because it was remembered. | Its sibling task closes with commit `60cfe5db3` as evidence. The container task is listed open beside it. |
| The coordinator's session is compacted or restarted. | The intention is gone. | A new session reads the open tasks for the milestone and finds it. |
| "The UI list is done" is reported. | Reported with the step undone. | The gate read for the milestone lists one open task and fails. The report is generated from the same read. |
| Full validation runs. | The test fails and is found as "one new failure". | The step is already done. If it had been skipped, the failure would trace to a known open task. |

The same holds for the CI fixes. A task "merge `fix/ci-elevated-owner`", gating the same milestone, would have stayed open and visible for as long as CI was red.

The task index removes the class of failure where a planned step is held only in memory. The architecture proposal in this folder (`architecture.md`) removes this particular step, by generating the list. Both are worth doing: generated lists shrink the number of steps to remember, and the task index holds the ones that remain.

## Alternatives considered

| Alternative | Assessment |
| --- | --- |
| Keep the ledger and the plan's checkboxes | This is today's practice. 0 of 57 checkboxes were ticked, and open items can't be listed. |
| One Markdown file per task, tracked in Git | Reviewable and versioned. But each worktree sees only its own branch's copy, so with 261 worktrees every agent would read stale status until a merge. A shared status file would also repeat the ledger's merge conflicts. Kept as the snapshot export, not as the live record. |
| Orca's orchestration tasks | Orca has tasks with dependencies and parents, created inside an orchestration run (`orca orchestration task-create --deps --parent --run`). They are the unit of dispatch. AIRK's record should outlive a run and work without Orca. The two should link: see the Orca proposal in this folder (`orca.md`). |
| GitHub Issues or Jira | An external service. Private project text would leave the machine, agents would need network access and tokens, and tasks would not be indexed beside the code. File import and export cover exchange. |
| Agent memory files | Per agent and per vendor, and invisible to everyone else. This is the failure the proposal addresses. |
| Workbench notes only | Notes exist, but they have no status, dependencies or gates. |

## Risks

| Risk | Mitigation |
| --- | --- |
| It becomes a second ledger: written, never read. | Creation is one command. Gate reads are used at real checkpoints. Stale and never-read tasks are measured in the pilot. |
| Agents mark work done without proof. | Done needs evidence for every criterion or a person's waiver, and reviews can't be self-assigned. |
| Approval can't be proven to come from a person. | Stated plainly in the record ("unverified"). Interactive-surface friction is optional. The process rule stays the control. |
| A new persisted format and new wire shapes | A recorded contract decision before any writer, as `AGENTS.md` requires for persisted formats and wire shapes. Unknown versions are refused, not converted. |
| Tasks are primary data and could be lost. | Bundle export, the in-place upgrade rule of decision 77, and digests over stored bytes. |
| Drift into planning or orchestration | AIRK computes only derived facts (ready, blocked, stale, gate open). Choosing and starting work stays with people and their agents. |
| Instructions hidden in task text | Author and surface labels, an import marker, and agent guidance that task text is data. |
| More context cost for every agent | No new read tool, and at most one write tool later. |

## Incremental plan

Each step ships alone and is useful without the next.

| Step | What ships | How it is verified |
| --- | --- | --- |
| 0. Decide and specify | The owner's answers to the questions below. A task contract with a retained fixture, reviewed by a seat that will not implement it. | Contract review recorded before any writer exists |
| 1. Store and command line | Create, list, show, note, evidence, status changes, links, the gate read and the Markdown snapshot, with JSON output | Tests for the lifecycle, stale-revision refusal, retries and cycles. Command-line golden cases. No change to agent tools or screens. |
| 2. Pilot on this repository | The 1.9 leftovers imported: known issues, the deferred table, [cleanup.md](cleanup.md), [ui-known-issues.md](ui-known-issues.md) and the manual checklist. The gate read used at one real milestone. | A new agent session lists the open work for the milestone with one command. The result is compared with a careful reading of the ledger. |
| 3. Search and agent reads | Task text indexed. `read_work` returns task classes, with default-field disclosure. | The read-parity selections for the command line, session, MCP, Admin and Workbench in the validation matrix |
| 4. Claims and seats | Claims with leases, seat labels, the review-assignment check and the handoff count | Concurrency tests with an injected clock and no fixed sleeps |
| 5. Workbench views | List, review queue and task page in the browser, VS Code and the console | Owner approval of each screen, and the control check used in 1.9 |
| 6. Optional extensions | A write tool on per-turn connections, an Orca panel, and pairing support (the Orca and pairing proposals in this folder) | Security review before the write tool ships |

Steps 0 to 2 answer the main question, whether agents and the owner use it, before the larger investment in steps 3 to 6.

## How success is measured

- **The 1.9 miss, replayed.** An automated test builds the scenario above and checks that the milestone gate fails while the regeneration task is open.
- **Lost steps.** The number of late failures per campaign that trace to a step recorded only in conversation. 1.9 had at least the two described above. Counted from each campaign's closing record.
- **Time to orient.** What a new agent session must read to list open work for a milestone: one command's output, against today's ledger and five other files.
- **Evidence coverage.** The share of Done tasks with evidence on every criterion, and the count of waivers.
- **Stale claims.** How many, and how old.
- **Ledger load.** 885 of the repository's 4,075 commits begin with "Record". The share that only reports status, with no receipt, should fall once status has its own home.

These are reported at first, not enforced, so that the pilot shows which ones mean something.

## Open questions for the owner

1. **Where the live record lives.** In the AIRK service, with snapshots exported to the repository (recommended), or as files in Git?
2. **Agent writes.** Command line only at first (recommended)? Later, a write tool only on per-turn Workbench connections, or also on the open local connection?
3. **Human gates.** Which changes need a person by default, and should approval require an interactive surface?
4. **Portable format.** Do tasks join the existing Workbench transfer bundle as new classes, or get a bundle format of their own?
5. **Several projects.** Is one task index per project the default, with an index set for work across repositories? May one task cite evidence from more than one project?
6. **Retention and removal.** Is "keep until I remove it" the right default, and how should a task that holds private text be removed from a permanent record?
7. **The ledger's future.** Once status lives in tasks, does the ledger keep only receipts and decisions?
8. **Snapshots in the repository.** Should a Markdown snapshot be committed at each milestone, and in which folder?
9. **The pilot.** Is this repository the right first project, and which milestone should use the gate read first?
