# Workbench v2: screen mocks

1 December 2026. These are the screen mocks for Workbench v2: 58 screens in 126 images under [`images/`](images/). **They are the only Workbench v2 mocks.** The earlier sets in the analysis folders were removed so that no one designs from a superseded picture; they remain in Git history at commit `77af87a80`.

The mocks follow the [goals](goals.md) and the [design recommendations](../design-recommendations.md). They are static pictures with invented data. They show layout and wording and are not evidence of behaviour. [`mockups/`](mockups/README.md) holds the generator.

## The frame every screen shares

![Search and add to context](images/11-search-and-pin-quiet.png)

| Region | What it holds |
| --- | --- |
| **Navigation rail** | Five groups: Workspace, Supervision, Manage, Settings and Help. The active project and its roots sit at the bottom |
| **Header** | Breadcrumb, a search box, a title phrased as a task, one line of purpose, and **Switch workspace** |
| **Work card** | The subject of the screen |
| **Current source** | The selected item, its root, and its actions |
| **Agent conversation** | The CLI picker, where it writes and reads, the tabs, and the composer |

## The three states of a screen

| State | What happened | Example |
| --- | --- | --- |
| **Quiet** | The screen opened and prepared its context locally. No agent CLI has run, and none runs until the person sends a message | [05 quiet](images/05-development-quiet.png) |
| **Options** | The person clicked **Propose Options**. The agent returned suggestions and edited or ran nothing | [05 options](images/05-development-options.png) |
| **Direct** | The person sent an ordinary message and the agent did the work | [05 direct](images/05-development-direct.png) |

The three worked examples (screens 56 to 58) use their own three steps instead: `search`, `edit` and `sent`.

## From search to a sent prompt: three examples

Each example is one screen in three steps. Follow a row from left to right.

| Example | What the person does | 1. Search | 2. Edit | 3. Sent |
| --- | --- | --- | --- | --- |
| **Developer** | Searches “settlement date”, adds a workbook definition, a function and a test. Trims the function to six lines and removes the test. Local model on | [Search](images/56-context-developer-search.png) | [Edit](images/56-context-developer-edit.png) | [Sent](images/56-context-developer-sent.png) |
| **Writer** | Searches “cut scenes”, adds a contract clause, a guide sentence and a code loop. Adds a note to the guide sentence and trims the code. Local model off | [Search](images/57-context-writer-search.png) | [Edit](images/57-context-writer-edit.png) | [Sent](images/57-context-writer-sent.png) |
| **QA** | Searches “two-scene export sentinels”, adds a fixture, an earlier worksheet and a contract clause. Notes that the worksheet was the old build and removes the clause. Local model on; the writable root is QA exports | [Search](images/58-context-qa-search.png) | [Edit](images/58-context-qa-edit.png) | [Sent](images/58-context-qa-sent.png) |

![Developer example, step 1: search results from the index and the context they build](images/56-context-developer-search.png)

**Step 1** shows results from the index in the work card and, in the conversation panel's Context tab, the items the person added from them. The prompt is typed and not yet sent.

![Writer example, step 2: editing the context](images/57-context-writer-edit.png)

**Step 2** shows each item with **Trim**, **Edit** and **Remove**, the mark each change leaves, and on the right the exact text that will be sent.

![QA example, step 3: what was sent](images/58-context-qa-sent.png)

**Step 3** shows the receipt of the turn: what was sent, what was edited, what was left out, and the agent's reply with its recorded activity.

The [design recommendations, section 4.2](../design-recommendations.md#42-from-search-to-a-sent-prompt-three-worked-examples) describe each control.

## What changed from the earlier pictures

Each change below was recommended in the design recommendations and is now drawn on every screen it applies to.

### No agent runs without a click

**No screen starts an agent CLI on its own. A button click is required.** Every quiet image says so in the conversation panel: "Prepared locally from the index. No agent CLI runs until you send a message", and below it "Waiting for your message. No agent has run for this view". Only a click on **Send** or **Propose Options** starts an agent.

### The local Qwen model scores and selects, and never summarizes

A screen may do local work by itself. The **Local model** row says whether the optional local Qwen model helped: "Qwen 4B scored and selected this, on this machine", or "Off. The index alone prepared this context". The [Search screen](images/11-search-and-pin-quiet.png) shows results scored by the local model. The person trims or edits the selected evidence in [Edit the context for this turn](images/39-screen-context-quiet.png) before sending. [Use the local Qwen model](images/52-reranking-quiet.png) is the setting, and it states that the model writes no summary.

### Agents are selectable

The selector at the top of the conversation panel lists every configured agent. It is drawn open on [Select a configured agent](images/38-select-cli-quiet.png), with **Manage agents…** at the foot. Choosing an agent starts nothing.

### Sub-agents are allowed by a checkbox and coordinated by the chat agent

Every composer has an **Allow sub-agents · any configured agent** checkbox, drawn unchecked. On [Follow the sub-agents you allowed](images/55-sub-agents-direct.png) it is checked, and the person has asked for three sub-agents on three different agents. They appear as children under the coordinating agent, in the manner of Orca's agent dashboard: an "N children" chip on the parent, and a card for each child with its agent, a state glyph, a preview, its root and age, and **Open** and **Stop**. The states shown are Working, Needs you and Done. The coordinator's run stays open while its children work, and **Stop** ends them all. The conversation panel lists the same children under the coordinator's reply.

### 1. The context control is in the composer

Under the message box: a checked box **Send screen context**, the size in bytes, and **Edit**. Unchecking it sends the prompt alone. **Edit** opens [Edit the context for this turn](images/39-screen-context-quiet.png), where each item shows its origin (from search, chosen by the screen, or carried from an earlier turn) and its state (Kept, Trimmed, Edited or Removed). The control is on every screen and every turn.

### 2. Search is on every screen

A search box sits in the header of every screen and covers every root. On the [Search screen](images/11-search-and-pin-quiet.png) each result has **+ Add to context**, and a result already added shows **In context**. The current-source card on every screen offers **+ Add to context** and **Pin to brief**.

### 3. "Hook context" is gone; "Recorded" says what the client reports

The quiet state used to list a "Hook context" row, which suggested that hooks supply context. They do not. The row is now **Recorded** and states what the selected client reports and what it does not, for example "Not recorded: background command results". The line under the composer repeats the gap. [See what is recorded for this client](images/18-observer-coverage-quiet.png) gives the detail.

The quiet state also now says "Prepared from the index when this screen opened. No agent was called", and the "MCP read" row became **Agent tool**. It names one of the four release tools, or says that none is needed because the context carries the record.

### 4. The Workflow guide starts from a role

[Guide this work](images/01-workflow-guide-quiet.png) has a **Start as** row: Architect, Developer, QA or Writer. The role orders the stages and hides nothing.

### 5. Tool activity names the witness of each row

In a direct turn, each row of Tool activity carries a label: **Client reported**, **Typed receipt**, **Workbench** or **Agent statement**. A statement by the agent is tinted differently from a recorded event. See [05 direct](images/05-development-direct.png) and [36 direct](images/36-qa-witness-direct.png).

### 6. The writable root is shown everywhere

A workspace can hold several roots. Every screen now shows which one the agent can write to, in words and with an icon, never by colour alone:

- **Conversation header:** "Writes to" with the root, its branch and a "writable" tag; "Reads" with the other roots and a "read-only" tag.
- **Composer:** "Edits go to *Exporter*", directly above **Send**.
- **Navigation rail:** each root under the active project, marked writable or read-only.
- **Current source:** a root tag, reading "read-only in this conversation" when the source is in another root.

Two screens show the cases that need care: [Choose where the agent can write](images/42-writable-root-quiet.png), with the confirmation that precedes any change, and [Open a result from another root](images/47-outside-writable-root-quiet.png), where selecting a file elsewhere leaves the writable root as it was.

### 7. Help is read-only and says so

Help has no **Allow sub-agents** checkbox. On [Workbench Help](images/45-workbench-help-quiet.png) the header reads "Writes to: Nothing. Help is read-only", and the composer reads "This agent edits nothing". The [follow-up turn](images/45-workbench-help-direct.png) lists the guides sent with the turn as Carried and Added, with the reason.

### 8. The navigation has a Manage group

Index, agent and service management had no place in the earlier pictures. **Manage** holds Indexes, Agents, Service, and Jobs and logs. Settings gains Local model. Help has its own entry.

### 9. VS Code shows the same pages; Orca is gone

[The same screen in VS Code](images/41-vscode-host-quiet.png) is the browser's page inside an editor tab. The Orca picture was removed because that host is deferred.

## Screens added

| Screen | Why it was needed |
| --- | --- |
| [42 · Choose where the agent can write](images/42-writable-root-quiet.png) | Multi-root workspaces: pick the writable root, with a confirmation |
| [46 · Check the report against the record](images/46-check-report-quiet.png) | The agent's statement beside the recorded edits and test receipts, and "Related, not opened" |
| [47 · Open a result from another root](images/47-outside-writable-root-quiet.png) | What happens when a selected file is outside the writable root |
| [48 · Manage indexes](images/48-manage-indexes-quiet.png) | Merged from Explorer: the index library, with the recording switch for each root |
| [49 · Manage agents](images/49-manage-agents-quiet.png) | Merged from Explorer: each CLI's tools, what is recorded and whether it can chat |
| [50 · Manage the service](images/50-manage-service-quiet.png) | Merged from Explorer: service state, storage and recovery |
| [51 · See jobs and logs](images/51-manage-jobs-quiet.png) | Merged from Explorer: jobs, usage and logs |
| [52 · Use the local Qwen model](images/52-reranking-quiet.png) | The optional local Qwen model that scores and selects evidence and never summarizes |
| [53 · Move records to another workstation](images/53-transfer-records-quiet.png) | Export and import of the durable record |
| [54 · Connect the extension to the service](images/54-vscode-harness-quiet.png) | The only screens the VS Code extension ships itself |
| [55 · Follow the sub-agents you allowed](images/55-sub-agents-direct.png) | Sub-agents on any configured agent, coordinated by the chat agent and shown as its children |

Screens changed in substance: [29 · Manage local records](images/29-local-records-quiet.png) now shows a switch and a time to live for each record class, with 90 days as the default. [38 · Select a configured agent](images/38-select-cli-quiet.png) now says what each client can and cannot do. [45 · Workbench Help](images/45-workbench-help-quiet.png) is redrawn in the shared frame.

## What the pictures do not show

- **A dark theme, keyboard order, focus and high-contrast behaviour.** These need working components, not images.
- **A narrow layout.** VS Code opens the Workbench as an editor panel. A side bar layout is deferred.
- **Reflow and scrolling.** Every picture is one fixed size.
- **The first-release subset.** All 58 screens are drawn. The design recommendations list the ones recommended for the first release.
- **The list of open conversations** with their agents and writable roots, which belongs under Settings › Conversation, is not drawn.
- **Screens 23 to 25** show a person querying the record in the Workbench. The matching agent tools are not among the four of the first release.

## All screens

### Guide and workflow stages

| Screen | What it shows | States |
| --- | --- | --- |
| 01 · Guide this work | Choose the question you need to answer for the payout export. | [quiet](images/01-workflow-guide-quiet.png) · [options](images/01-workflow-guide-options.png) |
| 02 · Define the requirement | Turn a customer request into an observable acceptance example. | [quiet](images/02-requirements-quiet.png) · [options](images/02-requirements-options.png) |
| 03 · Trace the payout export | Follow one payout from its definition to the consumer that reads it. | [quiet](images/03-reading-path-quiet.png) · [options](images/03-reading-path-options.png) |
| 04 · Compare design options | Choose an export format while preserving the behavior of installed consumers. | [quiet](images/04-design-options-quiet.png) · [options](images/04-design-options-options.png) |
| 05 · Prepare development work | Translate the accepted design into a bounded assignment for agent A. | [quiet](images/05-development-quiet.png) · [options](images/05-development-options.png) · [direct](images/05-development-direct.png) |
| 06 · Refactor the payout writer | Identify what must survive a change to the internal writer structure. | [quiet](images/06-refactoring-quiet.png) · [options](images/06-refactoring-options.png) |
| 07 · Extend an accepted feature | Compare a requested feature with the promises in the last accepted report. | [quiet](images/07-feature-design-quiet.png) · [options](images/07-feature-design-options.png) |
| 08 · Measure month-end exports | Pin a comparable workload and test the bottleneck before choosing an optimization. | [quiet](images/08-performance-quiet.png) · [options](images/08-performance-options.png) |
| 09 · Verify the acceptance claims | Read each claim alongside the actual check, revision, and remaining gap. | [quiet](images/09-test-coverage-quiet.png) · [options](images/09-test-coverage-options.png) |
| 10 · Review the change | Evaluate each claim and leave a decision another reviewer can follow. | [quiet](images/10-review-quiet.png) · [options](images/10-review-options.png) |

### Search and evidence

| Screen | What it shows | States |
| --- | --- | --- |
| 11 · Search and add to context | Search code and documents in every root, then add what matters to the next turn or pin it to a brief. | [quiet](images/11-search-and-pin-quiet.png) · [options](images/11-search-and-pin-options.png) |
| 12 · Compare source definitions | See which event each source calls settlement before choosing a field. | [quiet](images/12-definition-comparison-quiet.png) · [options](images/12-definition-comparison-options.png) |
| 13 · Map the impact | Inspect the basis for each relationship before trusting a predicted consequence. | [quiet](images/13-impact-map-quiet.png) · [options](images/13-impact-map-options.png) |
| 20 · Inspect evidence across revisions | Compare the passage used by the agent with the current working copy. | [quiet](images/20-evidence-history-quiet.png) · [options](images/20-evidence-history-options.png) |
| 32 · Ask for evidence at the source | Choose a specific question about a file, symbol, or product claim. | [quiet](images/32-evidence-actions-quiet.png) · [options](images/32-evidence-actions-options.png) |
| 47 · Open a result from another root | A result in a read-only root can be read, added to context and pinned. This conversation cannot edit it. | [quiet](images/47-outside-writable-root-quiet.png) · [options](images/47-outside-writable-root-options.png) |

### Briefs

| Screen | What it shows | States |
| --- | --- | --- |
| 14 · Compose an agent brief | Choose a purpose, edit the assignment, and order the evidence that travels with it. | [quiet](images/14-brief-composer-quiet.png) · [options](images/14-brief-composer-options.png) |
| 15 · Preview the recipient’s packet | Check the exact text, excerpts, and locators this recipient will receive. | [quiet](images/15-packet-preview-quiet.png) · [options](images/15-packet-preview-options.png) |
| 16 · Compare issued briefs | See what changed after the developer issued the original prompt. | [quiet](images/16-brief-history-quiet.png) · [options](images/16-brief-history-options.png) |
| 28 · Start the next investigation | Turn an unresolved review finding into a brief with a new owner and explicit scope. | [quiet](images/28-next-brief-quiet.png) · [options](images/28-next-brief-options.png) |

### Agent activity and the trail

| Screen | What it shows | States |
| --- | --- | --- |
| 17 · Catch up on agent activity | See meaningful changes since your last review and open the evidence behind each event. | [quiet](images/17-agent-activity-quiet.png) · [options](images/17-agent-activity-options.png) |
| 18 · See what is recorded for this client | Recording is on by default. Each client reports some events and not others. | [quiet](images/18-observer-coverage-quiet.png) · [options](images/18-observer-coverage-options.png) |
| 31 · Reconcile who changed what | Compare events against the starting diff and distinguish the surviving edit from the attempted one. | [quiet](images/31-change-attribution-quiet.png) · [options](images/31-change-attribution-options.png) |
| 46 · Check the report against the record | The agent’s own account beside what was recorded, and the related places it never opened. | [quiet](images/46-check-report-quiet.png) · [options](images/46-check-report-options.png) |
| 55 · Follow the sub-agents you allowed | With Allow sub-agents checked, the chat agent coordinates sub-agents on any configured agent. They appear as its children. | [quiet](images/55-sub-agents-quiet.png) · [options](images/55-sub-agents-options.png) · [direct](images/55-sub-agents-direct.png) |

### Records and reports

| Screen | What it shows | States |
| --- | --- | --- |
| 19 · Inspect decision authority | Trace a permitted action to its issuer, revision, conditions, and source. | [quiet](images/19-decision-authority-quiet.png) · [options](images/19-decision-authority-options.png) |
| 21 · Read the change report | A standalone account of what was requested, authorized, changed, and verified. | [quiet](images/21-change-report-quiet.png) · [options](images/21-change-report-options.png) |
| 22 · Export a recipient-safe report | Choose what can leave the local record, then inspect the redacted output. | [quiet](images/22-export-and-redaction-quiet.png) · [options](images/22-export-and-redaction-options.png) |
| 29 · Manage local records | Switch each record class on or off and set how long it is kept. | [quiet](images/29-local-records-quiet.png) · [options](images/29-local-records-options.png) |
| 53 · Move records to another workstation | Export the record classes you choose as one bundle, then import it on the other machine. | [quiet](images/53-transfer-records-quiet.png) · [options](images/53-transfer-records-options.png) |

### Querying records

| Screen | What it shows | States |
| --- | --- | --- |
| 23 · Find work across repositories | Ask a scoped question from Workbench, CLI, or a read-only MCP client. | [quiet](images/23-find-work-quiet.png) · [options](images/23-find-work-options.png) |
| 24 · Read a work record | Inspect the exact brief, cited authority, correction, and result for a selected record. | [quiet](images/24-read-work-quiet.png) · [options](images/24-read-work-options.png) |
| 25 · Trace a change decision | Follow a question from the selected change to its evidence and unresolved consequences. | [quiet](images/25-trace-change-quiet.png) · [options](images/25-trace-change-options.png) |

### Assignments across roots

| Screen | What it shows | States |
| --- | --- | --- |
| 26 · Oversee repositories and agents | Track each assignment with its own actor, baseline, worktree, and review state. | [quiet](images/26-assignment-board-quiet.png) · [options](images/26-assignment-board-options.png) |
| 27 · Compare a cross-repo handoff | See which revision a consumer checked and which one integration actually selected. | [quiet](images/27-cross-repo-handoff-quiet.png) · [options](images/27-cross-repo-handoff-options.png) |

### Recipes

| Screen | What it shows | States |
| --- | --- | --- |
| 30 · Reuse a workflow recipe | Carry useful research questions into another project and bind fresh evidence. | [quiet](images/30-workflow-recipes-quiet.png) · [options](images/30-workflow-recipes-options.png) |

### The Manuscript conflict case

| Screen | What it shows | States |
| --- | --- | --- |
| 33 · Resolve conflicting claims | Documentation, code, and QA disagree about Cut scenes. | [quiet](images/33-conflict-inbox-quiet.png) · [options](images/33-conflict-inbox-options.png) |
| 34 · Revise the compatibility guide | Redline the documentation against an explicit editorial decision. | [quiet](images/34-writer-redline-quiet.png) · [options](images/34-writer-redline-options.png) · [direct](images/34-writer-redline-direct.png) |
| 35 · Decide the export contract | Resolve the conflict between the approved rule and a later writer change. | [quiet](images/35-architect-contract-quiet.png) · [options](images/35-architect-contract-options.png) · [direct](images/35-architect-contract-direct.png) |
| 36 · Verify the disputed behavior | Use distinct text sentinels and inspect the actual exported file. | [quiet](images/36-qa-witness-quiet.png) · [options](images/36-qa-witness-options.png) · [direct](images/36-qa-witness-direct.png) |
| 40 · Review an agent’s file changes | Inspect the result of a normal CLI edit requested from the document screen. | [quiet](images/40-act-from-chat-quiet.png) · [options](images/40-act-from-chat-options.png) · [direct](images/40-act-from-chat-direct.png) |

### The conversation

| Screen | What it shows | States |
| --- | --- | --- |
| 37 · Curate the next turn | Choose messages, evidence, and decisions to include while keeping this conversation. | [quiet](images/37-curate-conversation-quiet.png) · [options](images/37-curate-conversation-options.png) |
| 38 · Select a configured agent | Choose a local CLI profile. Each row says what that client can and cannot do. | [quiet](images/38-select-cli-quiet.png) · [options](images/38-select-cli-options.png) |
| 39 · Edit the context for this turn | Opened by Edit beside “Send screen context”. Change any row, or uncheck the box to send the prompt alone. | [quiet](images/39-screen-context-quiet.png) · [options](images/39-screen-context-options.png) |
| 44 · Request an independent assessment | Give a second agent the evidence before it sees the first agent’s conclusion. | [quiet](images/44-independent-reader-quiet.png) · [options](images/44-independent-reader-options.png) |

### Workspaces and hosts

| Screen | What it shows | States |
| --- | --- | --- |
| 41 · Resolve conflicting claims | VS Code shows the same pages from the local service, and adds the editor selection. | [quiet](images/41-vscode-host-quiet.png) · [options](images/41-vscode-host-options.png) |
| 42 · Choose where the agent can write | A workspace can hold several roots. Every root is read. One is writable in each conversation. | [quiet](images/42-writable-root-quiet.png) · [options](images/42-writable-root-options.png) |
| 43 · Resolve conflicting claims | Localhost · the integrated HTTP host serves every screen. | [quiet](images/43-browser-host-quiet.png) · [options](images/43-browser-host-options.png) |
| 54 · Connect the extension to the service | The extension loads the Workbench from the installed service. These are the only screens it ships itself. | [quiet](images/54-vscode-harness-quiet.png) · [options](images/54-vscode-harness-options.png) |

### Manage

| Screen | What it shows | States |
| --- | --- | --- |
| 48 · Manage indexes | Every root of the workspace, its index, and whether agent sessions there are recorded. | [quiet](images/48-manage-indexes-quiet.png) · [options](images/48-manage-indexes-options.png) |
| 49 · Manage agents | Each installed CLI: its AIRK tools, what is recorded, and whether it can chat from Workbench. | [quiet](images/49-manage-agents-quiet.png) · [options](images/49-manage-agents-options.png) |
| 50 · Manage the service | The one resident AIRK process, its storage and its recovery actions. | [quiet](images/50-manage-service-quiet.png) · [options](images/50-manage-service-options.png) |
| 51 · See jobs and logs | Indexing jobs, usage and the service log. Agent activity is under Run activity. | [quiet](images/51-manage-jobs-quiet.png) · [options](images/51-manage-jobs-options.png) |

### Settings

| Screen | What it shows | States |
| --- | --- | --- |
| 52 · Use the local Qwen model | The local model scores and selects evidence. It never summarizes, and it is never an agent call. | [quiet](images/52-reranking-quiet.png) · [options](images/52-reranking-options.png) |

### Worked examples: search, edit and send

| Screen | What it shows | States |
| --- | --- | --- |
| 56 · Developer example | Find the code to change, trim it, and send | [search](images/56-context-developer-search.png) · [edit](images/56-context-developer-edit.png) · [sent](images/56-context-developer-sent.png) |
| 57 · Writer example | Find what the guide may claim, annotate it, and send | [search](images/57-context-writer-search.png) · [edit](images/57-context-writer-edit.png) · [sent](images/57-context-writer-sent.png) |
| 58 · QA example | Find what the retest must show, correct the build, and send | [search](images/58-context-qa-search.png) · [edit](images/58-context-qa-edit.png) · [sent](images/58-context-qa-sent.png) |

### Help

| Screen | What it shows | States |
| --- | --- | --- |
| 45 · AIRK Workbench Help | Find a guide, or ask your selected agent how to use AIRK for this project. The Help agent edits nothing. | [quiet](images/45-workbench-help-quiet.png) · [options](images/45-workbench-help-options.png) · [direct](images/45-workbench-help-direct.png) |
