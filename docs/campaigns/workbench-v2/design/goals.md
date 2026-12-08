# Workbench v2: goals

1 December 2026. This page states the goals of Workbench v2. They come from the four analyses in [`../analysis/`](../analysis/) and from the owner's decisions of 1 December 2026 on the questions where those analyses disagreed. The [design review](../design-review.md) evaluates each analysis.

**Where another document differs from this page, this page governs.** The [design recommendations](../design-recommendations.md) propose how to build these goals.

## The goal in one paragraph

**AIRK stops trying to steer the agent and helps the person steer it.** Bearing put facts into an agent's context through hooks and [closed as a failure](../../../history/campaigns/bearing/FAILURE.md). Workbench v2 turns to the person doing the work: an architect, a developer, a writer or a tester. From any screen that person can search code and documents, choose what context goes with a prompt, chat with an agent, check what the agent actually did, and leave a record that someone else can verify.

## Goals

| # | Goal | What it means |
| --- | --- | --- |
| 1 | **Serve the person, in four roles** | Architect, developer, writer and QA each get a starting question, default evidence and a check suited to their work. A role is an entry point. It hides no screen and grants no permission |
| 2 | **Agent chat in Workbench from the beginning** | The person chats with an agent inside Workbench in the first release. This is a crucial feature, not a later phase |
| 2a | **No agent runs without the person's click** | No screen starts an agent CLI on its own. Opening a screen, searching, switching screens and preparing context start no agent. An agent runs only when the person clicks **Send** or **Propose Options**. A button click is required |
| 2b | **Configured agents are selectable** | The person chooses which configured agent CLI a conversation uses, from any screen |
| 2c | **Sub-agents, when the person allows them** | A checkbox allows sub-agents. They may use any of the configured agent CLIs. The chat agent is the coordinating agent and controls them. Workbench shows them as its children, in the manner of Orca |
| 3 | **Context goes with a turn at the person's discretion** | Each screen prepares context for the prompt. A checkbox, checked by default, attaches it. The person can uncheck it, or click **Edit** to change the context that will go with the prompt. This applies on every turn |
| 4 | **Search on every screen, with results easy to include** | The search and other retrieval tools in the current AIRK code, on the current indexing features, are preserved. Screens offer free-form search and an easy way to add results to the context that is sent when the person submits a chat prompt |
| 5 | **Hooks record and add nothing** | No hook returns facts, reminders or context to an agent. Hooks record what the agent's client reported |
| 6 | **A trail that is on by default** | The trail shows what the agent read, edited and ran. The person can read it. The agent can fetch a slice of it by time through an MCP tool |
| 7 | **Make agent work checkable** | The agent's claim sits beside the recorded receipt, with a named witness for each row. A test launch with no witnessed result stays "completion unknown" |
| 8 | **Say what is not known** | Each client's recording gaps are named on every view. A gap is never counted as "nothing happened". A fact from a witness is kept apart from a candidate from index structure |
| 9 | **A durable record, configurable** | The record follows Codex's first proposal: briefs, decisions and their authority, selected evidence, change reports and review notes. Each element can be turned on or off in settings, and the record's time to live is set there too |
| 10 | **Collected data is kept as long as the person chooses** | Settings give the retention period. The default is 90 days |
| 11 | **Locally stored information can move to another workstation** | A person can transfer what Workbench has stored to a different machine |
| 12 | **One Workbench, served over HTTP, identical in VS Code** | The AIRK integrated HTTP host comes first. The VS Code extension is part of the first implementation, is based entirely on that host and looks identical. Every read goes through one canonical native handler |
| 13 | **Help with an agent that can advise** | The Help screen has an agent. A help tool lets that agent suggest ways to use AIRK successfully. Help answers come from release-owned content with citations and hold no project data |
| 14 | **A small agent tool surface** | No more than five or six MCP tools. Four is better. The count includes the help tool and the trail tool |
| 15 | **Local Qwen inference scores and selects evidence** | A screen may use local Qwen model inference to help score and select the evidence presented to the agent. The person can trim or edit that evidence before sending a prompt. Qwen never summarizes. It runs on the workstation and is not an agent call |
| 16 | **Skills that are visible and vendor-neutral** | One maintained instruction for each activity. The person sees it and chooses it. It works with any client because its text can travel with the message |
| 17 | **Proof before breadth** | Bearing built 52 cases before one worked. Build one slice, check it on real use, and stop when a check fails |
| 18 | **Keep AIRK's standing boundaries** | AIRK generates no text itself, calls no cloud provider, writes nothing to a source tree and approves nothing on the person's behalf. The agent's own permission prompts stay with the agent |
| 19 | **Remove what failed** | The prompt-gated Bearing cases and the prompt layer leave the executable path. Old state unrelated to the new Workbench features is discarded |

## What a person should be able to do

These outcomes follow from the goals and give each one a test.

- **Architect.** Compare two candidate owners of a behaviour against a cited requirement, record the choice with its assumptions, and hand the open question to whoever must answer it.
- **Developer.** Find the definition, its dependents and its candidate tests, ask an agent in the chat to make the change, and then see which files it edited, which tests ran with what result, and which related places it never opened.
- **QA.** List the cases a change must satisfy, match each to an observed run, and pass the change or send it back with the missing check named.
- **Writer.** Check each sentence of a draft against its source, see which citations are current, moved or missing, and publish only the supported claims.
- **Anyone, on any screen.** Search, tick the results that matter, review or edit the context, and send the prompt.
- **Anyone joining later.** Open the record and learn what was asked, what changed, what was verified on which revision, and what decision remains.

## The owner's decisions

The four analyses disagreed on eight questions. The owner answered each on 1 December 2026, and added four further decisions the same day: on when an agent may run, on selecting agents, on sub-agents, and on the local Qwen model.

| Question | Decision |
| --- | --- |
| **Is agent chat inside Workbench part of the first release?** | Yes. It is in Workbench from the beginning. This is a crucial feature |
| **Does AIRK attach context to a turn?** | Yes, at the user's discretion. A checkbox is checked by default. The user can uncheck it, or click **Edit** to edit the context that will go with the prompt, on every turn |
| **Is the trail on by default, and who can read it?** | On by default. The user can read it, and the agent can fetch a slice by time using an MCP tool |
| **How many MCP tools?** | No more than five or six; four is better. The count includes the help tool, which lets the agent in the Help screen suggest ways to use AIRK successfully |
| **How much durable record?** | The Codex proposal, with each element selectable in configuration settings and the record's time to live configurable as well |
| **How many hosts?** | The AIRK integrated HTTP host first. The VS Code extension is part of the first implementation, based entirely on the HTTP host and visually identical. All others, including Orca, are deferred |
| **How is old state treated?** | Old state unrelated to the new Workbench features is discarded. Collected data is kept as long as the user indicates in settings. The default is 90 days |
| **May a screen start an agent by itself?** | No. No screen executes an agent CLI without a prompt from the user, and a button click is required |
| **Which agent does a conversation use?** | The configured agents are selectable |
| **Can the chat use sub-agents?** | Yes, with a user checkbox to allow it. Sub-agents may use any of the AI CLI agents. The chat agent is the coordinating agent and must be allowed to control them. The UI follows Orca |
| **What may the local Qwen model do?** | Only help score and select evidence for presentation to the agent. The user can trim or edit that evidence before sending a prompt. Qwen never writes summaries |
| **Is the first step a UI or a slimmer product?** | The UI. Existing search and other retrieval tools, on the current indexing features, are preserved and offered on screens through free-form search, with an easy way to include results in the context sent with the chat prompt |

## What follows from the decisions

These points need attention before design work starts. None reopens a decision.

- **Chat from the beginning touches standing project rules.** Fable's analysis identifies four: the rule against agent orchestration, the one-resident-process rule, source read-only behaviour, and the rule against cloud providers, since AIRK now assembles what the agent's CLI sends to its vendor. The required amendment to the standing rules in `AGENTS.md` is recorded in [decision 2](../decisions.md).
- **Four tools leaves one free slot.** `find_code`, `related_code`, the help tool and the trail tool make four. A fifth or sixth would have to be chosen among document reads and the durable-record reads that Codex proposes.
- **The trail on MCP is readable by any local process,** because the loopback endpoint takes no token. This is the same reach the indexes have today.
- **Local Qwen scoring keeps part of the Arbiter stack.** Neon recommends archiving that stack, and its record shows the local 4B model did not improve agent results in earlier tests of agent hooks. The decision makes scoring and selecting evidence a user option, so that model and its runtime stay in the product.
- **A transferable store shapes the record's format.** Records that must move between machines cannot depend on absolute paths or on one machine's index identities.

## What Workbench v2 does not aim for

- **Lower agent cost on ordinary coding tasks.**
- **A local model that answers or summarizes.** AIRK runs no model that writes replies or summaries. Local Qwen inference only scores and selects evidence, as goal 15 states.
- **Agent orchestration by AIRK.** AIRK does not plan steps, route models or start agents on its own. Sub-agents are started and controlled by the chat agent the person prompted, and only while the person has allowed them. Codex's assignment board is a view of work, not a dispatcher.
- **Access control between users or projects.** The loopback endpoint takes no token. AIRK is a single-user workstation service.
