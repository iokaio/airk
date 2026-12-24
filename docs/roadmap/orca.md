# An Orca plugin for AIRK

This file proposes a plugin that brings AIRK's evidence, index status, reviews and records into Orca, the agent development environment the team used to run the 1.9 campaign. It is proposed for after the 1.9 release. None of it is done for 1.9, and the owner must approve it before any work starts.

The file separates three kinds of statement:

- **Observed in the repository:** from AIRK's records at commit `978e1cbee` on `onnx/integrate`.
- **Observed in Orca:** from the Orca command line installed on the development machine on 11 December 2026 (version 1.4.304): its help text, the plugin templates it scaffolds, and the TypeScript typings it writes for plugin authors (host API 1.10). I did not read Orca's source or its online plugin-authoring reference, and I did not load a plugin into a running Orca.
- **Proposed:** everything from "The proposal" onward. No Orca interface is assumed beyond what is listed under "What Orca offers a plugin". Each gap is an open question.

## Summary

- **Problem.** The 1.9 campaign ran in two tools that did not know about each other. Orca held the worktrees, the agents and their dispatches. AIRK held the indexed evidence and the Workbench records. People and coordinating agents carried context between them by hand, and the campaign's review material (screen galleries, control tables, activity records) lived in private scratch folders.
- **Proposal.** A read-mostly Orca plugin: index status and AIRK search for the focused worktree, the task list from [tasks.md](tasks.md), a pair view from [pairing.md](pairing.md), viewers for galleries and control tables, and optional recording of agent activity. It reaches AIRK only through the local `airk` command line.
- **Limits.** The plugin starts no agent, creates no workspace, schedules nothing and rewrites no prompt. AIRK stays a local evidence service. Orca stays the orchestrator.
- **First step.** No plugin at all: register AIRK's agent endpoint and an AIRK skill for agents running in Orca, and check that scope resolves for a worktree. Then a status item and a search panel.

## The problem

**Observed in the repository:**

- **Orca ran the campaign.** The [current assignment](../campaigns/agent-current-work.md) says the coordinator "coordinates in Orca". The Workbench ledger refers to Orca dispatches, runs, messages and worktrees throughout, for example the Phase 0 wave "started in Orca run" with one dispatch per seat.
- **The scale was large.** At this commit the repository has 261 Git worktrees and 926 local branches.
- **AIRK was often not connected.** 81 lines of the Workbench ledger record that AIRK's agent tools were unavailable to the worker writing the entry, in words such as "AIRK MCP was unavailable" and "AIRK MCP tools were unavailable in this worker". The work fell back to local search. `AGENTS.md` asks each session to discover the AIRK tools once and carry on without them if they are absent.
- **Review material had no home.** Each surface's control table was written to `temp/<surface>/control-verification.md`. The galleries the owner approved, 441 numbered entries, were private HTML and image files. The [UI fix inventory](../campaigns/workbench-v2/ui-fix-inventory.md) holds only their totals.
- **The owner asked for visibility.** On 10 December the owner asked for "a more methodical working relationship, with clear knowledge of what each agent is doing" ([final-days record](../history/campaigns/workbench-v2/release-1-9-final-days.md)).

The gap is not a missing feature in either tool. Each tool holds half of the picture. Orca knows which agent is working in which worktree on which dispatch. AIRK knows what the code says, what was recorded and what was decided. Neither shows the other's half.

## What Orca offers a plugin

**Observed in Orca.** This is the complete basis for the proposal.

### Plugin kinds and how they run

| Kind | What it is | Approval |
| --- | --- | --- |
| Theme, terminal theme, icon theme, syntax, language pack | Content only | None needed |
| Panel, custom editor | Code in a sandboxed frame inside Orca | The person approves the access it asks for |
| Components panel | A panel written in TSX with Orca's own components and no build step | As above |
| Worker | The plugin's own TypeScript process. Orca's inspection describes it as running "in a separate Node.js process on the Orca host, with your user account's access to that machine". | Loading needs approval of a fingerprint. Orca reports a content hash of the plugin's files. |
| Hook | A worker that is called before or after an Orca action | As for a worker |

A manifest (`orca-plugin.json`) declares what the plugin contributes (panels, hooks, events, status bar items, settings) and the capabilities it needs. A plugin has its own storage, settings and encrypted secrets.

### What a worker can ask Orca to do

| Area | Calls in the typings | Used by this proposal |
| --- | --- | --- |
| Read workspaces | The focused workspace's ID, branch, name and terminals; a list of all workspaces with path, branch, project and host; a list of projects | Yes |
| Read agents | Agents in a workspace with terminal, kind, state, session ID and the title of a dispatched task; past agent sessions with title, agent, workspace, branch, times and token counts. The typings say this call "never gives the conversation or file paths". | Yes |
| Show things | Open a file in an editor tab; show a desktop notification; update a status bar item; open a workspace | Yes |
| Read a terminal | A terminal's newest output, at most 2,000 lines | No |
| Act on terminals | Create a terminal, type text into one, close one | Only typing, only on a click (see "Sending evidence to an agent") |
| Start work | Launch an agent, resume a session, create a workspace, create or change a scheduled automation | **Never** |

A panel can ask its own worker for data, receive what the worker posts, subscribe to events, open an external URL in the default browser, and offer a file in a save dialog.

### Events and hooks

| Name | What a plugin receives | Can it change the action? |
| --- | --- | --- |
| Workspace created, removed or changed | IDs, path, branch | No |
| Agent status changed | Workspace, terminal, state (working, blocked, waiting, done), session ID and, for the main agent, an outcome | No |
| Before an agent runs a tool | Agent, workspace, terminal, tool name and input | Yes: it may deny or change the input. The typings say Claude Code waits for the answer, other agents "only report the call", and agents on SSH or WSL hosts "are not hooked yet". |
| After an agent ran a tool | The same, plus the output | No. Observe only. |
| Before Orca submits a prompt to an agent | Agent, terminal, the prompt, and whether it is a launch, an orchestration dispatch or a driving prompt | Yes: it may rewrite or deny. A prompt a person types is never hooked. |
| Before an agent launch, a workspace creation, a terminal send, an editor save | The details of each | Yes |

Orca gives a hook about 2 seconds. Past that, or on an error, it carries on as if the plugin had passed, unless the manifest says to deny on error.

### What I did not find

These are not in the typings. They may exist elsewhere, so each is an open question, not a statement that Orca lacks it.

- Any call that reads orchestration runs, dispatch IDs, task IDs or agent mail. The Orca command line has these (`orca orchestration …`). The plugin interface shows only the title of an agent's dispatched task.
- Any call that drives Orca's built-in browser, or that lets a panel frame a local web page.
- A line or range argument when opening a file in the editor.
- Clipboard access from a panel.
- Whether a components panel can import shared code from another package.

## The proposal

### Design rules

1. **One way in: the `airk` command line.** The plugin's worker runs `airk` commands with JSON output and reads the result. This is AIRK's caller contract for clients (I2). The plugin opens no AIRK store, handles no HTTP token and adds no new AIRK interface. Opening the browser Workbench goes through `airk open`, which already handles the launch proof of decision 25.
2. **Read-mostly.** The first four steps of the plan only read AIRK and only read Orca.
3. **The plugin starts nothing.** AIRK "runs no planning loop, starts no agent on its own and routes no model" (`AGENTS.md`). The plugin is AIRK code, so it never calls Orca's launch, resume, workspace-create or automation calls, and its manifest does not request those capabilities. The 1 December exception covers one agent CLI started by a user's click through `airk workbench open`. It does not cover a plugin launching agents through Orca, and this proposal does not ask for that.
4. **The plugin never alters an agent's input.** Workbench decision 9 stopped hooks adding context, after the Bearing campaign closed as a failure. The plugin observes. It uses no hook that can rewrite a prompt or a tool input, and it never denies an action.
5. **One presentation of evidence.** `AGENTS.md` requires reads on every surface to preserve provenance, readiness, coverage, continuations and error details, and to disclose truncation. The Orca panel is another surface under that rule. It shows the same per-folder line the owner approved for Search on 11 December: folder, indexed version, freshness, how much was searched and why it stopped, completeness, verification, then warnings.
6. **Generated types.** The plugin consumes the TypeScript that is generated from the Rust contracts. It does not hand-write a copy.
7. **Source in the repository.** The plugin lives in a maintained folder, for example `packages/orca-plugin/`, with a README, as `AGENTS.md` requires for all authored code.

### Which worktree maps to which index

This is the main design problem, and it is easy to get wrong.

An AIRK index describes one source folder at one indexed revision. An Orca worktree is a different folder, usually on a different branch. Evidence from the index of the main checkout is not evidence about a worktree's files.

| Case | What the plugin shows |
| --- | --- |
| The worktree's folder is itself an indexed source root | That index, with its indexed version and freshness |
| The worktree belongs to a repository whose other checkout is indexed | That index, labelled plainly as a different checkout: "Indexed from another folder of this repository. Files in this worktree may differ." |
| Nothing covers it | "Not indexed", with the `airk` command that creates an index. The plugin never creates one itself, as selecting an index never creates one in AIRK today. |

The label in the second case follows decision 69: evidence is a snapshot, and AIRK says when it may be out of date instead of refusing. Whether worktrees should get indexes of their own is an owner question (question 4). With 261 worktrees it is a real cost in disk and CPU.

Orca can also run workspaces on other machines over SSH. AIRK is a per-user local service. The plugin supports workspaces on the local host only, and says so for the others.

### Features

| Feature | What the person or coordinator sees | AIRK side | Orca side (observed) |
| --- | --- | --- | --- |
| Index status | A status bar item and a panel for the focused worktree: ready, indexing, service starting, reindex required, not indexed | `airk index status`, including the "service starting" result of decision 84 and the reindex refusal of decision 93 | Status bar item, panel, workspace-changed event |
| Search and evidence | A search box scoped to the worktree's project. Results with file, location, snippet, indexed version, coverage and warnings. Open a result in the editor. | `airk search`, `airk find`, `airk related`, with the node filters of decision 61 | Panel with its worker, open-file call |
| Tasks | Ready, blocked, in review and waiting-for-owner tasks for the project. Which task each agent in the workspace has claimed. | The task reads proposed in [tasks.md](tasks.md) | Panel, agent list |
| Reviews | For the worktree's changed files: the impact and test checklist that Workbench Review assembles. A button that opens the full Workbench page in the browser. | The existing Review reads; `airk open` for the browser page | Panel, external-URL call |
| Screen galleries | A numbered gallery, dark and light, with each screen's state: proposed, returned with a reason, approved. | Approval recorded as task evidence | A custom editor for a gallery manifest file |
| Control tables | One row per control: screens, handler, operation, result against a real private service, test, status. Totals by status. Handler links open in the editor. | Totals attached to the surface's task | A custom editor for a control-table file |
| Agent activity | Per agent and, where it can be known, per dispatch: tools called, files touched, tests run, time in each state | Recorded in AIRK's trail (see below) | Agent-status event, after-tool hook |
| Pair view | The two agents on one task, their roles, each slice's change report, the agreement and any open disagreement | The pair records proposed in [pairing.md](pairing.md) | Panel, agent list |

**Galleries and control tables** need one thing from AIRK's own process first: a structured file format. In 1.9 the control table was Markdown in a scratch folder. A small JSON format for each, with a schema, lets the plugin display them, lets the totals be computed and not typed, and lets the approval history be kept. The same files can be rendered into the repository's records. The 1.9 privacy rule carries over: captures use fictional data, and a gallery destined for the repository is scanned for real local paths before it is committed.

### Recording agent activity

AIRK already records agent work in a trail. Each recorded event names its witness: the Workbench host, a client hook, a client stream, a typed receipt or the agent, and the client it came from ([Workbench records contract](https://github.com/iokaio/airk/blob/a100a4efbe39455f8963de665699ecf48e27ddf6/crates/airk-core/src/workbench_records/CONTRACT.md)). Decision 65 is strict that only the Workbench host can submit host observations.

The plugin can observe, for agents running in Orca terminals, each tool call after it completes and each change of agent state. Proposed handling:

- **A new, clearly labelled source.** Observations from Orca enter the trail as reported by Orca, never as witnessed by the Workbench host. This adds a witness kind or client value to a persisted format, so it needs a recorded contract decision before any code (`AGENTS.md`, "Authority").
- **Outline by default.** Decision 6 records actions and results by default and full text only when the user's settings select it. The plugin sends tool names, locators and digests. Tool inputs and outputs can contain source text, so they are sent only under the full-text setting.
- **Nothing kept in Orca's plugin storage** beyond settings. The record lives in AIRK, under AIRK's retention and scope rules.
- **Gaps are stated.** The typings say that only some agents report tool calls and that remote hosts are not hooked. Where the plugin cannot observe, the trail carries a gap, as the trail contract already requires.
- **Per dispatch, only if Orca supplies the identity.** The plugin interface shows a dispatched task's title and no stable dispatch ID. Reading IDs out of prompt text would be fragile, and it would need the prompt hook this proposal avoids. Until Orca exposes the identity, activity is grouped by agent session and workspace, and linked to an AIRK task when the agent has claimed one.

### Sending evidence to an agent

A person looking at a search result will want to give it to an agent. Orca lets a worker type text into a terminal. Used carelessly, that would be the context injection that decision 9 retired.

Proposed, as a late and optional step: a **Send to agent** button that always shows the exact text first, and types it into the terminal the person picked, only on that click. The text comes from AIRK's existing frozen attachment and preview, so the secret filter of decision 3 and the exact-bytes guarantee of decision 56 apply. Nothing is ever sent without a click, and nothing is added to prompts that Orca or a coordinator sends. Whether this counts as a user-started turn under decision 2 is an owner question (question 3).

### Capabilities the plugin would request

| Capability | Why |
| --- | --- |
| Read workspaces and projects | Map the focused worktree to an AIRK project |
| Read agents and their status events | Tasks, pair view, activity |
| Own storage and settings | Panel preferences only |
| Status bar item, notifications, open file | Display |
| After-tool hook | Activity recording, step 5 only |
| Type into a terminal | Send to agent, step 7 only, if approved |

Not requested, ever: launching or resuming agents, creating workspaces, automations, the hooks that can rewrite or deny, secrets, reading terminal output.

Because the worker runs with the user's account, the capability list is not a sandbox. It is a statement of intent that a reviewer can check against the code, and Orca's content hash shows when the code changes.

## Alternatives considered

| Alternative | Assessment |
| --- | --- |
| No plugin: register AIRK's agent endpoint in Orca and give agents an AIRK skill | Agents get search and records through the six agent tools. Costs almost nothing. It is step 0 of the plan. It gives the person and the coordinator no view, and it does not fix "AIRK MCP unavailable" being noticed late. |
| Open AIRK's browser Workbench in Orca's browser | No new code if Orca's browser can open a local page after `airk open`. It shows AIRK's half only, with no link to worktrees, agents or dispatches. Worth doing first if it works. |
| Build dispatch, worktrees and agent mail into AIRK | Outside AIRK's rules: no agent orchestration, and no planning loop. Rejected. |
| A plugin that also launches and dispatches agents | The same objection. It would make AIRK code an orchestrator. Rejected. |
| Read Orca's agent session history instead of hooking | Orca can list past sessions but the plugin interface withholds the conversation and file paths. Not enough for activity records. An open question for Orca's maintainers. |
| Wait for a second agent environment and build a neutral integration | Reasonable caution. The plan's early steps use only the `airk` command line, so most of the work is not specific to Orca. |

## Risks

| Risk | Mitigation |
| --- | --- |
| Orca's plugin interface is young and may change. | The plugin checks the host API version and each method before calling it, as the typings advise. Steps are small. The plan's first steps depend on few calls. |
| AIRK comes to depend on one vendor's tool. | AIRK itself gains nothing Orca-specific except, if approved, one witness label. Everything else is a client of the `airk` command line. |
| A fourth presentation of evidence (after the browser, VS Code and the console) adds to duplicated UI logic. | Panels stay thin. Wording and result presentation come from the shared UI package where the panel type allows it. The architecture proposal in this folder (`architecture.md`) treats this duplication as a problem to shrink, not grow. |
| Evidence from another checkout is read as evidence about this worktree. | The explicit "different checkout" label, and the same staleness wording as decision 69. |
| A worker has the user's full access. | Minimal declared capabilities, no secrets, no network use, source in the repository, independent code review, and Orca's fingerprint approval on every change. |
| Recording captures private content. | Outline by default, full text only under the existing setting, nothing stored in Orca. |
| Hooks slow agents down or fail silently. | Only the after-tool hook, which Orca does not wait for. Gaps are recorded. |
| The plugin drifts into steering agents. | Design rules 3 and 4 are tested: a check that the manifest requests no launch capability and registers no rewriting hook. |

## Incremental plan

| Step | What ships | Needs | How it is verified |
| --- | --- | --- | --- |
| 0. No plugin | AIRK's agent endpoint registered in Orca, an AIRK skill for agents there, and a saved workspace default so a worktree's agent reads resolve scope | Nothing new | An agent in an Orca worktree runs an AIRK read and gets cited results, or a clear `scope_required` with the fix |
| 1. Status | Status bar item and panel: index status for the focused local worktree, with the three mapping cases | The worktree-to-index mapping | Tested against a real private AIRK service with indexed, differently checked out and unindexed folders |
| 2. Search and evidence | The search panel with the approved per-folder line; open a result in the editor | Generated I2 types | Read-parity comparison with the command line for the same request; owner approval of each screen |
| 3. Tasks | The task panel | [tasks.md](tasks.md) steps 1 and 2 | The panel and `airk tasks` show the same rows |
| 4. Galleries and control tables | JSON formats with schemas, two custom editors, approval recorded as task evidence | Tasks; a decision on the formats | A 1.9 control table and gallery converted and displayed; totals match the UI fix inventory |
| 5. Activity recording | Orca-reported observations in the trail | A recorded contract decision; security review | Trail rows carry the new label on every surface, through the one canonical trail read |
| 6. Review and pair views | Review checklist panel; pair view | [pairing.md](pairing.md) steps 3 and 4 | Control check against a real private service |
| 7. Send to agent | The previewed, click-only send | The owner's ruling on question 3 | Exact-bytes test: what is typed equals what was previewed |

Steps 0 to 2 are useful alone and need no AIRK contract change.

## How success is measured

- **Connection.** The share of agent sessions in Orca that complete an AIRK read. In 1.9 the ledger records AIRK as unavailable on 81 lines. The status item should make that visible at the start of a session, not in a ledger entry afterwards.
- **Orientation.** Whether the owner can answer "what is each agent doing, on which task, and what is waiting for me?" from one Orca view. Judged by the owner.
- **Review evidence kept.** The share of gallery approvals and control-table totals that exist as records, against 1.9, where they were private files summarised by hand.
- **Rule compliance.** Zero agents, workspaces or automations started by the plugin, and zero prompts altered. Checked by test and by inspecting the manifest.
- **Parity.** The search panel's results equal the command line's for the same request.

## Open questions

### About Orca, for its maintainers or its documentation

1. Can a plugin read orchestration runs, dispatch IDs, task IDs and messages? Without stable IDs, activity can't be grouped by dispatch.
2. Can a plugin open a page in Orca's built-in browser, or frame a local page in a panel?
3. Can a file be opened at a line or range?
4. Can a panel write to the clipboard?
5. Can a components panel share code with other packages, or must a panel that reuses AIRK's presentation code be a bundled panel?
6. Which agents report tool calls to hooks today, and is coverage of remote hosts planned?
7. How are plugins distributed and updated to a team, and can a plugin be pinned to a reviewed content hash?
8. What stability does the host API promise between versions?

### For the owner

1. **Scope.** Is an Orca plugin wanted for AIRK, given that it ties review tooling to one agent environment? Is step 0 enough for now?
2. **Recording.** May Orca-reported observations enter the trail under a new, clearly labelled witness, by a recorded contract decision?
3. **Send to agent.** Is a previewed, click-only send into an Orca terminal acceptable, and does it count as a user-started turn?
4. **Worktree indexes.** Should a worktree be able to have its own short-lived index, or is the labelled index of another checkout enough?
5. **A resident helper.** May the plugin's worker own an `airk session` helper for its lifetime, as each VS Code window does, or must it use one-shot commands only? One-shot commands are assumed until decided.
6. **Galleries and control tables.** Should their JSON formats become part of AIRK's UI review tooling whether or not the plugin is built? This proposal recommends yes.
7. **Distribution.** Is the plugin for this repository's team only, or a product feature for AIRK's users who also use Orca?
