# A pair coordinator inside AIRK

This file proposes that AIRK itself runs a pair of agents through the owner's peer skills: peer review, peer decision-making, peer planning and peer implementation. Today those skills need the Orca development environment. Here, code inside AIRK takes Orca's place for one pair in one folder. It is planned for after 1.9.1. On 14 December 2026 the owner agreed with the recommendations; see [Owner's decisions](#owners-decisions). None of it is built, and work starts only when the owner says so.

The file separates three kinds of statement:

- **Observed in the skills:** from the public repository [iokaio/peer-skills-and-workflows-iokaio](https://github.com/iokaio/peer-skills-and-workflows-iokaio) at commit `5f6588b`. It is MIT licensed and a fork of [corrobora-io/peer-skills-and-workflows](https://github.com/corrobora-io/peer-skills-and-workflows).
- **Observed in AIRK:** from this repository at commit `fc6f1b1c5` on `fix/1.9.1-fixes`. Statements about Orca come from the help text of its command line, version 1.4.309. Statements about agent command lines come from their help text on one Windows machine on 14 December 2026, and from AIRK's [client inventory](../campaigns/workbench-v2/phase0/client-matrix.md).
- **Proposed:** everything from "The proposal" onward. Command and field names are illustrative. Nothing proposed here was run, and no model was called.

## Summary and recommendation

- **What the skills are.** Four peer skills carry the value. Each is a written protocol for two agents: assess alone, exchange, discuss for at most three rounds, then act. Today one of the two agents, the host, runs the protocol and uses Orca to start, message and release the other.
- **What Orca supplies.** It starts a second agent with chosen settings, carries messages and cleans up. AIRK's Workbench host already starts five agent command lines, stops them, passes permission prompts to the person and records each turn.
- **Proposal.** A coordinator: a small state machine in the Workbench host that holds the protocol. It decides which agent acts next and what that agent may see, counts rounds, checks limits and stores every step. The agents do the thinking. The person starts the session, sets its limits and settles what the agents cannot agree.
- **The conflict.** `AGENTS.md` says AIRK starts no agent on its own and adds no agent orchestration. A coordinator that passes turns without a click breaks both rules. A coordinator in which the person confirms every turn breaks neither.
- **Recommendation.** Build the coordinator once and run it first in **stepped mode**: one keypress per turn, no rule change, peer review only, in the terminal. A peer review needs about six to ten turns, so stepping is tolerable. Decide on automatic turn passing, which needs an amendment to `AGENTS.md`, after the stepped stages. Peer implementation needs automatic mode to be practical, and comes last.
- **What stays with Orca.** The supervised plan workflow, worktrees, and several lanes at once.

[pairing.md](pairing.md) proposes pairing as a way of working. This file keeps its roles, its rules for when to pair, its cost rules, its order for resolving disagreement and its point that a pair does not replace independent review. It extends its section on Workbench support. It replaces one recommendation: `pairing.md` prefers an outside coordinator (its option A), then a partner started as a sub-agent (B), and lists turn passing by Workbench (C) only for the owner's ruling. This file recommends a stepped form of C that needs no ruling, then C itself if the owner agrees later, and advises against B. The plugin in [orca.md](orca.md) starts no agent and is independent of this. A pair session should bind to a task from [tasks.md](tasks.md) once the task index exists.

## What the skills contain

### The skills

**Observed in the skills.** The repository holds 17 skills.

| Skill | What it does for the user | What it needs from a coordinator | In AIRK |
| --- | --- | --- | --- |
| [peer-review](https://github.com/iokaio/peer-skills-and-workflows-iokaio/blob/5f6588b/skills/peer-review/SKILL.md) | Two agents assess the same work alone, then debate as equals, for at most three rounds per disagreement. The existing writer applies what both agree. The rest goes to the user. | A fresh second agent that cannot edit. One snapshot for both. Each assessment withheld until both are fixed. Paired, counted rounds. A record. | **Adapt.** Built first. |
| [peer-decision-making](https://github.com/iokaio/peer-skills-and-workflows-iokaio/blob/5f6588b/skills/peer-decision-making/SKILL.md) | The same exchange on an open decision. It returns a joint recommendation or both positions, and edits nothing. | As peer review, without edits | **Adapt.** Same steps, other instructions. |
| [peer-plan](https://github.com/iokaio/peer-skills-and-workflows-iokaio/blob/5f6588b/skills/peer-plan/SKILL.md) | One agent drafts a plan from the repository's guidance. A read-only peer challenges it. | Peer review of a plan | **Adapt** as a review session. |
| [peer-implementation](https://github.com/iokaio/peer-skills-and-workflows-iokaio/blob/5f6588b/skills/peer-implementation/SKILL.md) | Two writers alternate. Each turn makes the received failing check pass, writes the next failing check and hands over. Both then assess completion alone. | Two agents that edit one folder, never at once. A handoff that the receiver verifies. One partner over many turns. Dispute rounds. | **Adapt, last.** The peers talk only at handoffs. |
| successor | Replaces a session whose context is degrading, and carries over its state. | Session logs, hooks, an Orca launch and tab titles | **Leave out.** The coordinator holds the state, so each turn can start fresh. |
| plan-coordinator, plan-responsible-party, plan-reviewer, review-adjudicator | Run a plan phase through an implementer, four reviewers and two adjudicators, with a stop for the operator after each review. | Orca Runs and tasks, seven workers per wave, quality profiles | **Leave with Orca.** Too many agents for AIRK's rules, and the [1.9.1 plan](../archives/roadmap/1.9.1/impl-plan.md#pairs-skills-reviews-and-cargo-targets) did not use it. |
| bind-agent-workflow | Records where a repository keeps its guidance and checks. | Nothing from Orca. A Node tool that edits Git's local exclude file. | **Leave out.** Workbench supplies project, folder and scope. |
| clarify-artifact, write-for-humans, write-for-agents, maintain-glossary, record-decision, write-issue, write-pr | Writing methods for one agent | Nothing | **Outside this proposal.** They work as they are. |

AIRK needs little of the rest. `workflow/` holds the plan workflow's rules and [ORCA.md](https://github.com/iokaio/peer-skills-and-workflows-iokaio/blob/5f6588b/workflow/ORCA.md), which maps them onto Orca. `tools/` holds Node programs for settings, record folders, binding, succession and installation. `hooks/` holds three hooks that only run the succession helper. `plugins/` is a generated copy of the skills, and `devops/` with the quality documents are that repository's own gates. Two parts are useful. The [acceptance scenarios](https://github.com/iokaio/peer-skills-and-workflows-iokaio/tree/5f6588b/tests/skills/scenarios) in `tests/skills` can serve as acceptance checks for AIRK's protocols. `defaults.yaml` and `IOKA.md` suggest an agent, model and effort for each role; AIRK would show these and never apply them silently.

### What a replacement for Orca must supply

**Observed** in the skills, in Orca's help, and in AIRK's [Workbench host contract](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench/CONTRACT.md). A small addition fits inside an existing owner. A large addition needs a new contract or a new stored format.

| Need | From Orca today | AIRK today | For a pair coordinator |
| --- | --- | --- | --- |
| Start an agent | `worker-start`, in the current or a new worktree | The host starts Claude Code, Codex, Copilot, Grok and Antigravity, each in a contained process tree. | Already in AIRK |
| Model and effort | Flags on `worker-start`; `orca agent models` lists valid values | Workbench passes neither. Copilot is fixed to MAI Code 2. | Small addition: chosen per agent, checked against what the command line reports, never substituted |
| Give a task | A task text and a preamble that Orca writes | A frozen packet, previewed and recorded | Already in AIRK. Packet templates per step are a small addition. |
| Messages and waking | `send`, `check`, `ask`, `reply`. Orca wakes a worker with its answer. | Nothing between agents | Not needed. The coordinator carries each result into the next packet. A typed result is a small addition. |
| Waiting | A blocking `ask`, up to 30 minutes per wait | Turn states. No session clock. | Small addition: turn and session deadlines |
| Ownership | Runs, dispatches, `worker-stop`, `worker-abandon` | One process owner per turn, and Stop with proof that the processes have gone | Already in AIRK |
| Worktrees | `worker-start --worktree new-child` | None. AIRK never runs Git (decision 88). | Not needed for one pair. Stays with the user or Orca. |
| Permission prompts | They reach the coordinating agent, which may `deny` them | Passed only to the person who owns the page, panel or terminal | Already in AIRK, and stricter |
| Results | `worker_done` with outcome and report path; `worker-read` | Terminal state, recorded trail, and the files changed during the turn (decision 88) | Already in AIRK |
| Retries | `--retry-of`; replay of a request by ID | The contract forbids automatic retry. | Not needed. Running a step again is the person's choice. |
| Cleanup | `worker-release` | The process tree is drained when the turn settles. | Already in AIRK |
| Session state | Runs and tasks, and files under `.peer-skills-and-workflows/` in the checkout | Records per turn. Nothing spans two agents. | **Large addition:** the session record and the state machine |

Orca's remote servers, nested helpers and decision gates are not needed.

### What 1.9.1 shows

**Observed** in the [1.9.1 plan](../archives/roadmap/1.9.1/impl-plan.md) and the entries of 13 and 14 December 2026 in the [ledger](../campaigns/workbench-v2/ledger.md):

- Three pairs built 1.9.1 through Orca, with a fresh host and companion for each package, in one worktree.
- Companions found real defects before handoff: six blockers in two rounds on SCR-01, and five defects in the SCR-03 drawings.
- Pairing did not replace independent review. The coordinating agent found a defect in WP-08 that the pair's own tests could not show. An outside reviewer found faults in three screens that the pair had handed over and the coordinating agent had reviewed, and decision 140 added two independent reviewers for large screens.
- A protocol step was skipped without notice. On SCR-03 "the companion has not seen the last two corrections", although the skill has the companion inspect changes before the pair calls them verified.
- Succession was not turned on until the owner asked, and Orca could not rename the chat tabs as that skill requires.
- The ledger records no turn counts, round counts or model spend per pair.

So a step that depends on an agent remembering it gets skipped, where code would not skip it. And nobody knows what pairing cost, so the first stage must measure it.

## The proposal

### Terms

- **Pair session:** one run of one protocol on one task, by two agents, in one folder.
- **Peer:** one of the two agents. The **driver** may edit in the current step. The **navigator** is read-only in that step. In a review the roles are fixed. In an implementation they swap at each handoff.
- **Step:** one position in the protocol, done by one peer as one Workbench turn: one launch of one agent with one packet.
- **Session terms:** what the person confirms before the first step: the brief, the two agents with model and permission level, the folder, the project scope, the limits and the mode.
- **Coordinator:** the code that runs the session.

### The coordinator

The coordinator lives in the temporary Workbench host, which already owns agent processes. The service stores the session record and, as today, owns no agent. There is no new resident process.

```mermaid
stateDiagram-v2
    NeedsYou: Needs you
    [*] --> Draft
    Draft --> Ready: person confirms the terms
    Ready --> Running: go (a keypress in stepped mode)
    Running --> Checking: the turn settles
    Running --> NeedsYou: permission prompt
    Checking --> Ready: result valid, next step known
    Checking --> NeedsYou: question, dispute at its limit, invalid result, failed turn, limit reached
    Checking --> Done: protocol complete
    NeedsYou --> Running: prompt answered
    NeedsYou --> Ready: person decides
    Running --> Paused: window closed or host lost
    Paused --> Ready: person resumes
    Running --> Stopped: person stops
    Done --> [*]
    Stopped --> [*]
```

Stopping and closing also work from Ready and Needs you. A protocol is a fixed order of steps:

| Protocol | Steps |
| --- | --- |
| Peer review, also used for decisions and plans | 1. The navigator assesses alone. 2. The driver assesses alone, without seeing step 1. 3. Rounds: both respond to the same pair of positions, at most three rounds per disagreement. 4. The driver applies the agreed changes. 5. The navigator checks them. 6. Report. |
| Peer implementation | 1 and 2. Each peer records its reading of the task alone. 3. One round to agree the approach and the first check. 4. Driving steps alternate: make the received check pass, write the next failing check, hand over. 5. After a handoff with no next check, the receiver examines the result. 6 and 7. Each peer assesses completion alone. 8. Report. |

**How a turn passes.** The coordinator builds each packet from the step's instructions, the brief and the earlier texts that this step may see. A peer's assessment enters the other peer's packet only after both are stored. The skills ask the host to withhold its own text; here code does it.

Each reply must end with a small block in a fixed format: an outcome (`handoff`, `no_next_check`, `positions`, `question` or `blocked`) and, for each open issue, `hold`, `adopt_other` or `revise`. The coordinator reads only this block. It stores all other text and forwards it as quoted material. A missing or invalid block moves the session to Needs you. When both peers answer `adopt_other` on one issue in one round, the coordinator closes the issue as the earlier position of the peer that drove first, labelled "resolved by swap", as the skill specifies.

**What it stores.** One session record, private to the owner, in the service's record store:

- the protocol and its version, the brief and the session terms;
- for each step: its kind, the peer, the turn and recording, the packet digest, the typed result, the peer's text, the files changed, the times and the reported usage;
- each disagreement with both positions, its round count and how it closed;
- the counters, the current state and the next step.

This is a new stored format and needs a recorded contract decision.

**How it stops.** A session ends when the protocol completes or the person stops it. Stop is the existing Workbench Stop: it closes pending approvals, cancels the agent and drains its processes. Otherwise the session waits in Needs you or Paused. After three rounds it does not settle a dispute: both positions go to the person.

**Limits.** The terms hold a turn limit, a time limit and a token limit; the defaults in the examples below are guesses until stage 1 gives figures. The coordinator checks them before it admits a step, and a deadline per turn stops a running turn with the existing Stop. Turns and time are exact. Tokens are only what each command line reports, and subscription charges are not visible to AIRK, so that limit is labelled "reported".

**After a crash or restart.** When the host is lost or its window closes, the existing containment ends the agent's processes and the session becomes Paused. Nothing restarts by itself. The person opens Workbench and resumes, and the next step follows from the record. If the outcome of the last turn is unknown, the session shows the files changed since that step began and offers three choices: run the step again, accept it by hand, or stop. An unknown turn is never sent again; the host contract already forbids that.

### Who decides what

| Code decides | An agent decides | The person decides |
| --- | --- | --- |
| Which step comes next, and which peer does it | What its assessment says | Whether to start, and the brief |
| What each packet may contain | Whether to hold, adopt or revise a position | The two agents, their models and permission levels |
| Round counts and the swap rule | The next check, and the code that passes it | The folder, the scope and the limits |
| Whether a typed result is valid | Whether the work meets each requirement | Every turn, in stepped mode |
| Whether a read-only step changed a file | What to ask the person | Every permission prompt |
| Whether a limit is reached | | Disagreements left after three rounds |
| When to stop and ask | | Any change to objectives, scope or architecture, also when both peers agree |
| | | Whether to commit, and when to stop or resume |

### What the user sees

Stage 1 appears in the terminal: in the `airk workbench` console and as a command with JSON output. VS Code follows with automatic mode. The browser shows a session read-only at first, in line with decision 26, which keeps sub-agents off for browser turns.

**A peer review, stepped mode.** The user wants a second opinion before a commit.

```text
> airk pair review --driver claude --navigator codex
    --work "the changes on this branch since main"
    --question "Is the retry change correct, and do the tests prove it?"

Pair review · session ps-7f3a · draft
  Driver     Claude Code · may edit (Auto)        sends to Anthropic
  Navigator  Codex · read-only, enforced          sends to OpenAI
  Folder     ~/work/orders · project orders, indexed revision 41
  Limits     12 turns · 60 minutes · 400,000 reported tokens
  Records    full text is kept for this session
[Enter] start

Step 1 · Navigator assesses alone                 [F2] send · [p] preview packet
  Codex · 3 min 12 s · 4 findings · no files changed
Step 2 · Driver assesses alone (step 1 is withheld)                   [F2] send
  Claude Code · 2 min 40 s · 3 findings · no files changed
Coordinator: 5 distinct findings. Both assessments are exchanged.
Steps 3-4 · Round 1, each responds to the same two assessments  [F2] send, twice
Coordinator: 4 agreed · 1 open (F3, round 1 of 3)
Steps 5-6 · Round 2 on F3                                       [F2] send, twice
Coordinator: F3 agreed, no change needed.
Step 7 · Driver applies the 4 agreed changes                          [F2] send
  Claude Code · 6 min · changed during this turn: 3 files
Step 8 · Navigator checks the changes                                 [F2] send
  Codex · reran the tests · all 4 changes confirmed

Done · 8 turns · 31 minutes · 212,000 reported tokens
  Applied: F1, F2, F4, F5.  Agreed without change: F3.  Open for you: none.
  Not committed. Record: airk pair show ps-7f3a
```

The user typed one command and pressed a key nine times. Had F3 still been open after round 3, the session would have shown both positions and waited.

**A peer implementation, automatic mode.** This needs the rule change discussed below.

```text
> airk pair implement --first codex --second agy --auto
    --brief docs/tasks/retry-budget.md --limits "40 turns, 3 hours"

Pair implementation · session ps-91c2 · draft
  Peers  Codex (Auto) and Antigravity (Full access; read-only steps not enforced)
  One peer edits at a time. AIRK starts each turn until the session is done,
  stopped, at a limit or needs you.
[Enter] start

Steps 1-3    Both read the task alone, then agree the approach and first check.
Step 4       Codex writes check 1 and sees it fail. Hands over.
Step 5       Antigravity makes check 1 pass, writes check 2, sees it fail. Hands over.
Step 6       Codex makes check 2 pass ...
  Needs you: Antigravity asks whether a request that never left the client counts.
Step 11      Antigravity: no next check.
Step 12      Codex examines the result: no gap.
Steps 13-14  Each assesses completion alone. Both: all 6 requirements met.

Done · 14 turns · 1 h 52 min · changed: 7 files · not committed
```

The user typed one command, confirmed the terms and answered one question.

### How each agent command line can take part

**Observed** in the [agent catalog](../../crates/airk-core/src/workbench_owner/agent_catalog.rs), the host contract, the client inventory and each command line's help. The installed versions are newer than those qualified for 1.9.

| Agent, installed version | Workbench permission levels | Read-only enforced | Resume a session |
| --- | --- | --- | --- |
| Claude Code 2.1.346 | Full access, Auto, Ask, Read-only | Yes | The adapter resumes a verified session. |
| Codex 0.177.4 | Full access, Auto, Ask, Read-only | Yes | Unavailable in the adapter. The command line has `exec resume`. |
| GitHub Copilot 1.0.125 | Full access, Ask, Read-only | Yes | Refused until verified. The command line has `--resume`. |
| Grok 1.0.112 | Full access, on Windows only | No | Withheld until verified. The command line has `--resume`. |
| Antigravity 1.5.30 | Full access, on Windows only | No | Withheld until verified. The command line has `--conversation`. |

What follows for the design:

- **Instructions travel in the packet,** so no skill needs to be installed. Workbench starts Claude Code in safe mode and Copilot without custom instructions; whether installed skills load there is unverified.
- **Stage 1 uses a fresh session for every step,** which all five adapters support. Each step reads its context again, at an unmeasured cost.
- **Grok and Antigravity can drive.** As navigator they are read-only by instruction only.
- **Sub-agents are not used.** Today only Copilot can start them in Workbench.

### License and updates

**Observed.** The skills are under the MIT License, copyright 2026 cerebralkungfu. AIRK is under Apache License 2.0 and keeps [third-party notices](../../THIRD_PARTY_NOTICES.md). The fork's `IOKA.md` says "Personal use exclusively on iokaio projects" and "Do not publish releases".

**Proposed.** The coordinator, the record and the commands are written new, in Rust; the Node tools serve Orca and the checkout folder and are not reused. The step instructions are adapted from the four peer skills, kept in one maintained folder and shipped through release Help, as AIRK's other activity instructions are. That needs the MIT copyright and permission notice in the third-party notices and beside the adapted text, with the source commit. AIRK ships none of the other skills.

Updates are pulled by hand. Someone compares the four skills between the recorded commit and the new one, carries over what applies, and runs the stage 0 tests again. The owner agreed to use the adapted text in public releases (decision 3).

## Fit with AIRK's rules

### Where the coordinator conflicts

| Rule | Stepped mode | Automatic mode |
| --- | --- | --- |
| AIRK "starts no agent on its own" ([AGENTS.md](../../AGENTS.md)) | Kept. The person starts every turn. | **Broken.** From the second step on, code starts the agent. |
| A turn the user starts with a click "may launch one selected agent CLI" | Kept. One agent per keypress. | **Broken.** One confirmation launches two agents over many turns. |
| "Do not add ... agent orchestration" | Kept, by the owner's decision 2. The code orders steps and starts nothing. | **Broken.** |
| AIRK "runs no planning loop" | Kept. | Open to reading. The loop follows a fixed protocol and plans no work, but it starts agents. |
| Host contract: the request sent equals the approved preview | Kept. Each packet can be previewed. | **Changed.** The person approves terms, not each packet. |

Both modes keep four rules. AIRK routes no model: the person picks both agents and models, and the coordinator never substitutes. Only the service stays resident: the coordinator ends with its terminal or panel. One turn is active per conversation. Nothing is retried automatically. Both modes need a contract decision for the session record.

### Options

| Option | How it works | Rules | Assessment |
| --- | --- | --- | --- |
| 1. Stepped coordinator | Code works out each step and its packet. The person confirms each one: about 6 to 10 keypresses for a review, perhaps 20 to 60 for an implementation. | Kept as they are | **Recommended first.** |
| 2. Host agent with a sub-agent partner | The person starts one agent, which starts its partner with `airk workbench agent`, as the skills do with Orca. | Inside the 1 December exception, if a partner on another vendor counts as a sub-agent | **Not recommended.** Only Copilot can start sub-agents today, and a child runs on its parent's vendor unless the owner confirms another. The protocol again depends on an agent following it. |
| 3. Automatic coordinator | As option 1, but after the person confirms the terms, the coordinator passes turns until the session is done, stopped, at a limit or needs the person. | Needs an amendment | **Recommended second,** if the owner agrees after option 1 has run. |
| 4. Stay with Orca | Nothing is built. | Kept | Correct if stage 1 shows no gain. |

For option 3 the exception of 1 December could gain one sentence, for example: "A pair session whose terms the user confirmed may launch its two selected agent CLIs, one at a time, through the temporary Workbench host until it ends or reaches a confirmed limit. The coordinator follows a fixed protocol and chooses no work, no agent and no model."

### Source, permissions, privacy and safety

- **Source.** AIRK writes nothing in the project. Session records go to AIRK's private store, not to a folder in the checkout.
- **Permission levels.** The driver gets the level the person chose for that agent, and the navigator gets Read-only. Settings are read again before every step. Full access needs the existing risk acknowledgement. Only the person answers a permission prompt.
- **Read-only that is not enforced.** After each read-only step by Grok or Antigravity, the coordinator reads the list of files changed during the turn and stops the session if any changed. This detects a breach. It does not prevent one.
- **One writer, one folder.** Steps never overlap, and a turn settles only when its whole process tree has exited. AIRK creates no worktree and runs no Git. Committing stays with the person.
- **Privacy.** A session must keep each peer's text, to pass it on and to resume, so it records its own steps in full text whatever the general setting (decision 6). The terms say this and name both vendors, because each vendor receives text that the other's model wrote. The secret filter (decision 3) runs on every packet, and the text stays out of the public trail.
- **Instructions inside messages or files.** The coordinator acts only on the typed block. No text from an agent or a file can change the agents, the level, the folder, the scope or the limits. Peer text is forwarded as quoted, unverified material, and no peer gets a tool that starts agents. One risk remains in automatic mode: nobody reads a handoff before the other agent acts on it, so text planted in a file can pass from one agent to the other. Limits, an enforced navigator and stepped mode reduce this. They do not remove it.

## Stages

S is days, M is one to three weeks, L is a campaign. Sizes and thresholds are my estimates.

| Stage and what is built | What it proves | Acceptance checks | Size | Stop if |
| --- | --- | --- | --- | --- |
| **0. The protocol in tests.** Step instructions and the typed result for peer review, and the state machine with stand-in agents. | That the protocol can be written as states | Step sequences written by hand for a clean review, a dispute settled in round 2, a swap, a dispute at its limit, an invalid result and a lost host. An injected clock. No model call. | S | The protocol needs a judgment between steps that code cannot make. |
| **1. Stepped peer review in the terminal.** The session record, `airk pair review`, resume, and limits on turns and time. Two vendors. | That fresh-session turns give a useful review, and what a session costs | The peer-review acceptance scenarios, as far as they apply. Three real reviews, each also done through Orca: accepted findings, turns, minutes, reported tokens, invalid results. Contract and security review of the record. | M | More than about one result in ten is invalid, or the reviews find clearly less than the Orca reviews. |
| **2. Decision and plan sessions.** Two more sets of instructions. | That one state machine serves three skills | One real decision and one real plan, judged by the owner | S | They need steps that the review protocol lacks. |
| **3. Automatic mode,** after the owner's amendment. Session terms, the token limit, VS Code. | That unattended turn passing stays inside its limits and stops cleanly | Limit, Stop and lost-host tests with an injected clock. No turn sent twice. A read-only step that changes a file stops the session. Security review. | M | The owner declines. Stages 1 and 2 stay useful. |
| **4. Peer implementation.** Alternating drivers, and session resume or session-long agent processes, qualified per adapter. | That alternating implementation works without a host agent, at an acceptable cost | The "small script" acceptance scenario. Two real tasks against two comparable solo tasks, with the measures in `pairing.md`. | L | Reported tokens per accepted task pass about three times solo, with no fewer findings at independent review. |
| **5. Pair view** in VS Code and the browser, with role labels on recorded turns. | That the record can be read without the terminal | The owner's approval of each screen, and the control check | M | Sessions are rare in practice. |

I would not build: the supervised plan workflow or anything with more than two agents; worktree or Git handling; a message service between agents; automatic retry, automatic resume or a session without a window; a choice of agent or model by AIRK; the succession skill, the binding tool and the hooks; pairing through sub-agents; or an automatic session started from the browser.

## Risks

| Risk | Mitigation |
| --- | --- |
| A fresh session per step costs much more than Orca, where each agent keeps its context. | Stage 1 measures it on reviews, which have few steps. Stage 4 waits for resume or long-lived processes. |
| Agents do not reliably end a reply with a valid typed block. | An invalid block stops and asks. Stage 1 counts them per agent. |
| Strict alternation loses what the skill gains from talk during a turn. | Stage 4 compares against Orca. |
| Automatic mode is a first step toward AIRK as an orchestrator. | The amendment has fixed bounds, and the list above names what stays out. |
| The session record holds full text from two vendors. | A private store, stated in the terms, removable by the person. |

## Owner's decisions

On 14 December 2026 the owner answered the proposal's questions: "I agree with your recommendations, record them in the proposal". The table records each question with the recommendation that the owner accepted.

| Question | Decision |
| --- | --- |
| 1. May AIRK pass turns in a pair session without a keypress per turn (option 3)? | Not yet. Stepped mode comes first. The owner decides on automatic turns, and on the amendment to `AGENTS.md`, after the stepped stages have shown cost and quality. |
| 2. Does the stepped coordinator count as "agent orchestration"? | No, because the person starts every agent. |
| 3. May AIRK ship text adapted from the peer skills in public releases? | Yes, with the MIT notice. The upstream author is told before the first release that contains it. |
| 4. Is this for AIRK's users, or for work on this repository? | It is a product feature. It is tried first on AIRK's own tasks, where it can be compared with Orca. |
| 5. May a session keep full text and send each vendor the other's output? | Yes, stated in the session terms with both vendors named. |
| 6. May Grok and Antigravity be navigators without an enforced read-only? | Yes, with a visible label and the changed-files check after each step. |
| 7. Should Workbench let the person choose model and effort per agent? | Yes, checked against what the command line reports. |

**Stages approved first:** 0 and 1, the protocol in tests and the stepped peer review in the terminal. Stage 2 follows if stage 1 meets its checks. Stages 3 to 5 each need a new decision.

**Still needed before work starts:**

- The owner's explicit start, after 1.9.1.
- A recorded contract decision for the stored session record, with its contract and security review, in stage 1.
- `AGENTS.md` reconciled with this proposal. Its rules on agent orchestration, on starting agents and on the 1 December exception were written before a pair coordinator was considered. Decision 2 must be written there before stage 1, and any later stage must be checked against the rules again. [Where the coordinator conflicts](#where-the-coordinator-conflicts) lists them.
- Decisions between competing proposals. [pairing.md](pairing.md) prefers an outside coordinator and then a partner started as a sub-agent; this file advises against the sub-agent. [orca.md](orca.md) keeps Orca as the orchestrator, and [tasks.md](tasks.md) proposes the task index that a session would bind to. The owner decides which of these go ahead, in what order, and which text is changed or withdrawn.

## What I did not verify

- I read Orca's help text, not its source. I did not read the private pair records of the 1.9.1 lanes or run the skills' acceptance scenarios, and I started no agent.
- Whether installed skills load under the Workbench launch settings, and how reliably each model ends a reply with a block in a fixed format.
- Resume inside the Workbench adapters for Codex, Copilot, Grok and Antigravity.
- What a fresh session per step costs, and whether a command line can cap spend during a turn.
- Anything on Linux or macOS, where Workbench does not offer Grok or Antigravity.
