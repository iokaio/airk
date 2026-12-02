# Workbench v2: design recommendations

1 December 2026. These recommendations implement the owner's decisions recorded in [design/goals.md](design/goals.md) and use the interface shown in the [Workbench v2 screen mocks](design/ui-mocks.md), which are the only mocks. They were redrawn from Codex's agent-workbench pictures with the changes of section 2. They replace the earlier version of this page, which predated those decisions. The four source analyses are evaluated in [design-review.md](design-review.md).

The decisions are settled. What follows is my recommendation for how to build them. Section 11 lists what still needs the owner's word, and no work that depends on one of those items should start before it is given.

## 1. The recommendation in brief

**Build the Workbench that Codex drew: a work surface on the left and an agent conversation on the right, on every screen.** The integrated HTTP host serves it, and VS Code shows the same pages. Each screen prepares context from the index, the person decides whether it travels, and hooks record what the agent then does.

Three things turn the mocks into a product that holds up:

1. **Fable's and Astra's rules for honesty.** A witness for every recorded row, named gaps, "completion unknown", and the exact bytes shown before they travel.
2. **Bounded context.** Context is attached by default, as decided. It has a visible size and a default cap, because the project's own record shows that large attached context cost more than it saved.
3. **One slice before fifty-eight screens.** The mocks share one frame, so the frame, the conversation panel, search and the trail are built once. Screens are then added a few at a time, each with a check.

## 2. The screen frame

Every screen in the mocks has the same five regions. Build them once in `packages/ui`.

| Region | What the mocks show | Example |
| --- | --- | --- |
| **Navigation** | A dark rail in groups: Workspace (Workflow guide, Search, Evidence desk, Briefs, Conflicts), Supervision (Run activity, Change reports, Assignments, Query records), Manage (Indexes, Agents, Service, Jobs and logs), Settings (Conversation, Local records, Workspaces, Local model) and Workbench Help. The active project sits at the bottom | [Search and pin](design/images/11-search-and-pin-quiet.png) |
| **Header** | Breadcrumb, a title phrased as a task, one line saying what the screen is for, and **Switch workspace** | [Resolve conflicting claims](design/images/33-conflict-inbox-quiet.png) |
| **Work card** | The subject of the screen: results, claims, a timeline, a brief, a table | [Catch up on agent activity](design/images/17-agent-activity-quiet.png) |
| **Current source** | The selected item with one sentence about it, its root, and its actions: an action of its own such as **Inspect source**, plus **Add to context** and **Pin to brief** | Bottom left of every screen |
| **Agent conversation** | The CLI picker, the writable root and the read-only roots, tabs for Conversation, Context and Tool activity, **Curate messages**, **Propose Options**, **Attach source**, the composer and **Send** | [After Propose Options](design/images/33-conflict-inbox-options.png) |

### Changes made to the earlier pictures

The mocks were redrawn on 1 December 2026 with these changes. The [gallery](design/ui-mocks.md#what-changed-from-the-earlier-pictures) shows each one.

| Change | Reason | Example |
| --- | --- | --- |
| **The context control is in the composer:** a checkbox "Send screen context", checked by default, with its size and an **Edit** link | The owner's decision. The earlier pictures showed context only on a separate tab | [Any screen](design/images/05-development-quiet.png) |
| **A search box is in the header of every screen,** and results have **Add to context** | The owner's decision. Earlier, search was one screen | [Search](design/images/11-search-and-pin-quiet.png) |
| **"Hook context" became "Recorded",** which says what the selected client reports and what it does not | Hooks supply no context | [Recording detail](design/images/18-observer-coverage-quiet.png) |
| **The Workflow guide starts from a role.** The role orders the stages and hides nothing | The rail is organized by activity. The four roles need an entry point | [Workflow guide](design/images/01-workflow-guide-quiet.png) |
| **Tool activity labels each row by its witness:** client reported, typed receipt, Workbench, or agent statement | The earlier pictures blurred what was observed and what was said | [A direct turn](design/images/05-development-direct.png) |
| **The writable root is shown on every screen,** as section 8.6 specifies | A workspace can hold several repositories, and the person must always know where the agent can write | [Choosing it](design/images/42-writable-root-quiet.png) |
| **Help is drawn as read-only** | The owner's decision that the Help agent edits nothing | [Help](design/images/45-workbench-help-quiet.png) |
| **A Manage group in the navigation,** with Indexes, Agents, Service, and Jobs and logs; Local model under Settings | The merge of Explorer (section 9) needs a home for management | [Manage agents](design/images/49-manage-agents-quiet.png) |
| **Every quiet screen says no agent has run,** and names the local model's part | The owner's decision that no screen starts an agent without a prompt | [Any quiet screen](design/images/11-search-and-pin-quiet.png) |
| **The agent selector is drawn open,** listing the configured agents | Configured agents must be selectable | [Selector](design/images/38-select-cli-quiet.png) |
| **An Allow sub-agents checkbox in the composer, and sub-agents on any configured agent shown as children of the coordinating agent** | The owner's decisions, following Orca | [Sub-agents](design/images/55-sub-agents-direct.png) |
| **Three worked examples of search, edit and send,** nine images | The path from index results to a sent prompt was not drawn | [Developer example](design/images/56-context-developer-search.png) |
| **Eleven screens added,** including the report beside the record, record transfer and the extension's own screens | Decided features that had no picture | [Gallery list](design/ui-mocks.md#screens-added) |
| **The Orca picture removed** | That host is deferred | |

**Still to do in working components, because a picture cannot show them:** a dark theme, keyboard path, visible focus and forced-colours support.

## 3. The conversation

### 3.1 No agent runs without the person's prompt

**No screen executes an agent CLI unless the person asks.** This is the owner's decision and the first rule of the conversation.

| Starts an agent CLI | Never starts an agent CLI |
| --- | --- |
| A click on **Send**, with a message the person wrote | Opening or switching a screen |
| A click on **Propose Options** | Searching, from the header or the Search screen |
| | Preparing, refreshing or editing the screen context |
| | Choosing an agent, a workspace or a writable root |
| | Opening Help, a guide, a record or the trail |
| | Any timer, hook, notification or background job |

- **What a screen may do on its own is local.** It reads the index, and it may run local Qwen inference to score and select evidence for the context and for the person's searches (section 7). Neither is an agent call, neither leaves the workstation, and both happen before the person engages the agent through the chat on that page.
- **The screen says so.** The quiet state of every screen reads "Prepared locally from the index. No agent CLI runs until you send a message" and "No agent has run for this view".
- **One click, one coordinator run.** A click starts one run of the selected CLI. That run may start sub-agents only while **Allow sub-agents** is checked (section 3.6). Workbench itself starts nothing more: it never sends a follow-up turn, retries a turn, or continues a conversation by itself.
- **A button click is required** (owner's decision, 1 December 2026). An agent starts only when the person activates **Send** or **Propose Options**. "Click" means activating the button, with the mouse or by moving keyboard focus to it and pressing Enter or Space, so the rule holds for keyboard users. Typing starts nothing, and pressing Enter in the message box adds a line and never sends. No timer or screen event stands in for the click.

**The check.** An instrumented build counts agent processes started. Opening every screen in turn, searching on each, and editing context on each must leave the count at zero.

**Three ways to use a screen.** Keep Codex's three entrances exactly.

- **Quiet entry.** Opening a screen runs local index reads to prepare context and makes no agent call.
- **Propose Options.** An explicit request. The agent researches and returns a few different next actions, each grounded in something the person can open. **Use in draft** puts one in the composer. A suggestion never edits, runs or sends.
- **Direct work.** An ordinary message. The agent uses its normal tools in its assigned root under its own permission prompts.

### 3.2 How a turn runs

| Subject | Recommendation | Source |
| --- | --- | --- |
| One turn | One click starts one run of the selected CLI in its non-interactive mode, which stays open while any sub-agent it started is still working. **Stop** ends the whole process tree, children included | Fable |
| Permissions | The CLI's permission requests are shown in the conversation. AIRK passes the answer back and approves nothing | Fable, Astra |
| Read scope and write root | Shown separately under the picker, as section 8.6 specifies. An index hit in one repository can inform a patch in another, but editing it needs a conversation bound to that root | Codex |
| Uncertain sends | A lost stream marks the turn uncertain. AIRK never resends it | Astra |
| Conversation identity | A Workbench conversation has its own identity, separate from the vendor's session, so it survives a switch of CLI | Codex |
| Before the first send | Show the executable, its folder, where the text goes and the billing mode, or "unknown" | Astra |

### 3.3 Which process starts the CLI

This is the first open decision. The browser cannot start a program, and today's rules keep one resident process.

- **Recommended:** an agent host inside `airkctl`. VS Code uses the window's existing `airkctl session` helper. The browser uses a helper started by `airkctl workbench open`, which opens the page and ends with it. The service relays messages and never owns an agent process. This is Fable's design and changes the fewest rules.
- **Alternative:** the service starts the CLI directly. The browser then needs no helper, but the resident service owns agent processes, which is a larger change to the one-resident-process rule and to what a service fault can leave running.

### 3.4 Selecting an agent

**Every configured agent is selectable from the conversation panel of any screen.** The selector at the top of the panel lists each configured CLI with a one-line note of what it can do, and **Manage agents…** opens the list for adding or repairing one. Choosing an agent starts nothing; it sets which CLI the next message goes to. A conversation that already has turns continues under the new agent with the curated context (section 3.5).

Start with Claude Code and Codex together, so that selection is real from the first stage and sub-agents can run on two CLIs. Copilot follows. These are the three with hook adapters. The [agent picker](design/images/38-select-cli-quiet.png) lists each configured agent with what it supports, and lists nothing else. A custom CLI appears as "no structured hooks" and gets chat with no trail. Each client and version is probed before the picker calls a capability available.

### 3.5 Curating and switching

- **Curate messages** opens the [next-turn editor](design/images/37-curate-conversation-quiet.png): each exchange, decision, note and the working diff is marked Keep or Exclude, with **Preview next turn** and **Undo**.
- Because one turn is one run, Workbench composes the history it sends. Exclusion is therefore effective on any client driven this way. Where a client is resumed through its own session and would replay excluded turns, say so before sending and offer a fresh session.
- **Switching CLI** continues the same Workbench conversation with the curated packet.
- **Independent reader** gives a second agent the question and the sources without the first agent's recommendation. Build it after the first slice.

### 3.6 Sub-agents

**The person can allow sub-agents, and the chat agent then coordinates them.** These are the owner's decisions of 1 December 2026: sub-agents are allowed behind a checkbox, they may use any of the configured agent CLIs, and the chat agent is the coordinating agent and must be able to control them. Workbench shows them the way Orca's agent dashboard does.

- **The checkbox.** The composer has **Allow sub-agents**. I recommend it start unchecked in each conversation, so that sub-agents are always a choice the person made. While it is unchecked, the coordinating agent cannot start one through Workbench.
- **Any configured agent.** A sub-agent can run on any configured CLI, not only the coordinator's. The person can name the agent in the prompt ("use a Codex sub-agent to review the patch"), or leave the choice to the coordinator.
- **The coordinator controls them.** The chat agent starts a sub-agent, sends it a message, reads its output and state, waits for it, and stops it. It does this through `airkctl workbench agent` commands: `start`, `send`, `read`, `wait`, `stop` and `list`. Commands cost no MCP tool slot, so the tool list stays at four. Orca gives its coordinating agent the same kind of command set.
- **Still set in motion by the person.** A sub-agent starts only inside a run the person started with a click, with the box checked. No screen starts one.
- **The coordinator's run stays open while its children work.** That is how the coordinator keeps control: it can read, message, wait for and stop a child until the last one finishes. It is still one click and one run. The turn ends when the coordinator finishes or the person clicks **Stop**. No child outlives the coordinator's run, so nothing runs between turns without a coordinator.
- **Where they appear.** Under the parent conversation, as children. The parent row carries an "N children" chip. Each child card shows its name, its agent, a state glyph, a one-line preview of what it is doing, and a footer with its root, whether it writes, and its age. The conversation panel shows the same children in a strip under the coordinator's reply.
- **States.** Working, Needs you, Done, Blocked and Idle, each with a glyph and a word. **Needs you** means a child is waiting on a permission request.
- **What the person can do.** Open a child to see its recorded activity, answer its permission request, stop it, or stop all of them. The person's Stop always overrides the coordinator.
- **Permissions stay with the person.** The coordinator cannot answer a child's permission request. It is relayed to the person, as the coordinator's own requests are.
- **Roots.** A child inherits the conversation's writable root and read scope. The coordinator cannot give a child a different writable root; work in another root is a separate conversation (section 8.6).
- **Recording.** Each child is recorded as its own session under the parent, with the gaps of its own client stated on its card.
- **Limits.** A cap on children in a conversation, set in settings. Workbench adds no scheduler, no task graph and no retry of its own.
- **Not on Help.** The Help screen has no **Allow sub-agents** checkbox, because Help is read-only (section 8.4).
- **Cost is the person's.** Each child is another agent run on the person's own account. The checkbox says so.

## 4. Context on every turn

### 4.1 What the person sees

In the composer: **☑ Send screen context · 2,140 bytes · Edit**.

- **Checked (the default):** the prepared context travels with the prompt.
- **Unchecked:** the prompt travels alone.
- **Edit** opens the context editor, shown step by step in section 4.2 and in overview [here](design/images/39-screen-context-quiet.png). Each item has an **origin**, which is "From search", "Chosen by the screen" or "Carried from an earlier turn", and a **state**, which is Kept, Trimmed, Edited or Removed. The person can change any item, and the Context tab shows the exact text that will be sent.
- The control keeps its state for the conversation and is shown on every turn.

### 4.2 From search to a sent prompt: three worked examples

These examples show the whole path on one screen: results from the index, the same results as context in the chat, the edits the person makes, and what was sent.

| Example | What the person does | 1. Search | 2. Edit | 3. Sent |
| --- | --- | --- | --- | --- |
| **Developer** | Searches “settlement date”, adds a workbook definition, a function and a test. Trims the function to six lines and removes the test. Local model on | [Search](design/images/56-context-developer-search.png) | [Edit](design/images/56-context-developer-edit.png) | [Sent](design/images/56-context-developer-sent.png) |
| **Writer** | Searches “cut scenes”, adds a contract clause, a guide sentence and a code loop. Adds a note to the guide sentence and trims the code. Local model off | [Search](design/images/57-context-writer-search.png) | [Edit](design/images/57-context-writer-edit.png) | [Sent](design/images/57-context-writer-sent.png) |
| **QA** | Searches “two-scene export sentinels”, adds a fixture, an earlier worksheet and a contract clause. Notes that the worksheet was the old build and removes the clause. Local model on; the writable root is QA exports | [Search](design/images/58-context-qa-search.png) | [Edit](design/images/58-context-qa-edit.png) | [Sent](design/images/58-context-qa-sent.png) |

**Step 1, Search.** The work card lists results from the index. Each has a kind badge, a title, its root and location, and one line of the source's own text. With the local model on, each also has a score. **+ Add to context** adds a result, which then reads **In context**. The conversation panel's **Context** tab lists what has been added, each item tagged "From search" with its excerpt, and gives the running size. The prompt is typed in the composer. Nothing has been sent, and no agent has run.

**Step 2, Edit.** **Edit** opens the same items for change. Each item has three controls:

| Control | What it does | How the item is then marked |
| --- | --- | --- |
| **Trim** | Narrows the item to fewer lines of the same source | "Trimmed", with the old and new line range and size |
| **Edit** | Lets the person change the text or add a note | "Edited by you". The record keeps the mark, because the text is no longer the source's exact words |
| **Remove** | Leaves the item out of this turn | "Removed", with **Restore**. A removed pin stays on the brief |

The size updates with each change. While the person edits, the Context tab shows **the exact text that will be sent**: a fixed header marking it as evidence and not instructions, each item with its root, location and revision, any "trimmed by you" or "edited by you" mark, the person's notes in brackets, and a "Not sent" line for anything removed. What the person reads there is what the agent receives.

**Step 3, Sent.** After the click on **Send**, the turn keeps a receipt. The work card lists each item as Sent, Sent · trimmed, Sent · edited or Not sent, with the time, the size and the digest of the packet. Under the person's message the conversation reads, for example, "Sent with 2 items · 300 bytes · 1 trimmed · 1 left out", with **View exact text**. The agent's reply and the recorded activity follow as on any turn.

### 4.3 How a screen prepares context

1. **On entry,** the screen runs its retrieval question against the selected indexes. Each screen has one: Requirements starts from the governing passage and an acceptance example, Verify from the fixture and the expected behaviour, Help from the help index. No agent is called. If the person has turned the local Qwen model on, it scores and selects among what was retrieved (section 7).
2. **While the person types,** the screen refreshes its suggestions for the new message. A suggestion appears in the Context tab marked as new, with a one-line "why this turn", and the size updates. **Nothing is added after the click on Send.** The packet that travels is the one shown.
3. **Pins come first.** Search results added with **Add to context** are pins and are never dropped silently.
4. **The local model, when enabled,** scores the candidate passages before they are fitted to the limit (section 7).

### 4.4 Limits and provenance

| Subject | Recommendation | Source |
| --- | --- | --- |
| Default size | 4,000 bytes for a turn, adjustable in settings up to 16,000 | Fable |
| Why a cap | In the project's own studies, attached context of 1.8 to 8.8 KB a session saved 6 to 9 percent, inside the noise, and seven tool definitions with a skill raised cost by 37 percent. A small default with a visible size lets the person spend more when it pays | Fable, Neon |
| Fitting to the limit | When the context exceeds the limit, whole items are left out and listed as not sent. An item is never cut in the middle. An item the person added that cannot fit blocks the send until the person changes the selection. **Trim** is a different thing: it is the person's own control (section 4.2) | Astra |
| Later turns | Each turn is a fresh run, so the evidence still in context is sent again. The Context tab marks it "Carried from an earlier turn" and counts it in the size, and the person can remove any of it | Fable, revised |
| Each item | Index, revision, exact location and live state, or the trail session and event numbers | Fable |
| Labelling | The packet sits in a fixed block marked as evidence, not instruction. Text from a repository file enters only as a quoted passage | Fable |
| Receipt | Each sent turn keeps its packet, byte count and SHA-256 | Astra, Fable |

## 5. Search on every screen

- **Keep every existing retrieval tool** on the current indexing features: guided search, code and document reads, `find_code`, `related_code`, covering tests and the session map.
- **The header search box** runs free-form search over the workspace's linked indexes from any screen. Results show their kind (code, test, document cell, page or slide), location and revision, as in the [Search and pin mock](design/images/11-search-and-pin-quiet.png).
- **Each result has two actions:** **Add to context**, which pins it for the next turn, and **Pin to brief**, which also saves it to the work record with a role: requirement, implementation evidence, counterexample or open question.
- **The Search screen** is the full view: filters, the existing search operations, and comparison.
- **The Evidence desk** holds what search feeds: definitions compared side by side, the impact map with fact and candidate kept apart, and finding the maintained source of a generated file.

This is where AIRK is strongest. Neon's audit identifies search inside PDF and Office documents with page, cell and slide citations, across several repositories and offline, as the capability an agent's own tools lack.

## 6. The trail

### 6.1 Recording

- **Hooks record and return nothing.** Every hook addition is removed, including the map, covering tests and related locations, which remain available as tools. The adapter always exits 0 and never blocks the agent. Copilot's pre-tool hook stays uninstalled because a failure there can deny a tool call.
- **On by default,** as decided, for sessions in a folder with a live index. A switch for each index turns it off, and every conversation header shows whether recording is on, off or unsupported.
- **Structure only by default:** session, client, turn, kind, tool, index-relative paths, line ranges with fingerprints, edit ranges and typed test receipts. No prompt text, file content, command line or diff. A path outside an index root is counted and not stored. A fuller capture level is a setting the person turns on.
- **Each row carries its source and status:** client hook, typed receipt or Workbench; and attempted, reported success, reported failure, interrupted or unknown.
- **Kept for the period in settings.** The default is 90 days.

### 6.2 What the person sees

- **Tool activity** in the conversation panel shows the current turn as it happens.
- **Run activity** is the reviewer's view, as [mocked](design/images/17-agent-activity-quiet.png): events grouped by behaviour since the last review, with states Reviewed, Reverted, Observed, Passed and **Unknown**, and **Mark through here reviewed**.
- **Report beside record.** When the agent's final statement and the recorded receipts disagree, say so at the top. [Check the report against the record](design/images/46-check-report-quiet.png) shows this.
- **Related, not opened.** List places the index relates to the edited files that the session never read, labelled as a lead and not a finding. This targets the failure Bearing's pilot found: a passing run with a second affected place untouched.
- **Gaps are always visible.** For example, Claude Code reports no completion for background commands, and Codex reads appear as shell commands.

### 6.3 The agent's read

One MCP tool, `trail_query`, returns a slice by time.

| | |
| --- | --- |
| **Inputs** | `since` and `until` as times, or `since_seq`; `session` (`current` by default); optional `kinds` and `path`; `limit`, `cursor`, `max_bytes` |
| **Output** | The records in the window, a summary (files edited, test runs with counts and failing names), the client's `gaps`, the capture level, and a continuation when cut |
| **Outcomes that are answers** | `found`, `no_session`, `recording_off`, `not_indexed`. An empty window carries its capture status |

Because the loopback endpoint takes no token, any local process can call this tool. That is the reach the indexes already have, and settings should say so beside the recording switch.

## 7. Local Qwen inference

**A screen may use local Qwen model inference to help score and select evidence.** That is its whole job, by the owner's decision of 1 December 2026: it helps choose what is presented to the agent, and the person can trim or edit that evidence before sending a prompt. It runs on the workstation, it is not an agent call, and it needs no click from the person.

- **Qwen never summarizes.** It writes no summary, no paraphrase and no reply. Every piece of evidence it selects is shown in the source's own words, with its citation.
- **What it does.** It scores candidate passages and search results with the Qwen 4B model, and the highest-scoring ones are selected for the screen context and listed first in search.
- **The person has the last word.** The selected evidence appears in the context editor (sections 4.1 and 4.2), where the person can remove an item, trim it, edit it or add another before the prompt is sent. An item the person edited is marked as edited, so the record shows it is no longer the source's exact text.
- **A setting, off by default:** "Score and select with the local Qwen 4B model", separately for search results and for screen context.
- **It never decides what is a fact.** A high score is a reason to show a passage, not a finding about it.
- **Visible when active:** results and context rows show that the model scored them, and the unscored order is one click away.
- **Graceful when absent:** if the model is not installed or the device cannot run it, search behaves as it does today and the setting says why.
- **Measure before recommending it to users.** Earlier tests of this model picked the right file in 2 of 4 cases and the right test in 0 of 4. Those tests were of an agent hook, not of search ordering for a person, so they do not settle the question. A side-by-side check on real searches should decide whether the setting is described as experimental.
- **Scope of the Arbiter code.** Keep the Qwen 4B scoring model, its runtime and its model provisioning. The Answer loop and the other Arbiter models are not needed for this and remain candidates for removal under Neon's recommendation.

## 8. The durable record, skills, tools, help, hosts and multi-root workspaces

### 8.1 The durable record

Adopt the record from Codex's first proposal. Each element is a record class with its own switch and its own time to live, set on the [Local records screen](design/images/29-local-records-quiet.png).

| Record class | Holds | Default |
| --- | --- | --- |
| Briefs | Each issued brief with its version, purpose and recipient | On, 90 days |
| Decisions | The decision in the person's words, who made it, its scope and any later correction | On, 90 days |
| Selected excerpts | Passages the person chose to retain, with index, revision and location | On, 90 days |
| Change reports | The six-question report and its evidence list | On, 90 days |
| Review notes | Annotations, dispositions and dissent | On, 90 days |
| Conversations | Curated exchanges and the packet sent with each turn. Unlike the trail, this class holds the person's prompts and the evidence text | On, 90 days |
| Activity | The trail | On, 90 days |
| Handoffs and assignments | Who carried work forward, with the revision handed over | Off until the Assignments screen exists |

- **Time to live** is set for each class. The default is 90 days for every class, as the mock shows. Whether "keep until I remove it" should also be offered is an open question for the owner (section 11, item 7); a decision is often worth keeping longer than activity.
- **Expiry is honest.** When a retained excerpt expires, the report that cited it says the claim no longer has a witness that can be reopened. **Review deletion impact** shows this before anything is removed.
- **The change report** answers six questions in plain sentences, each linked to a record: what was requested, who decided, why this approach, what was done, what the evidence establishes, and what remains. It keeps four kinds of statement apart: observed result, stated rationale, inferred risk and open question.
- **Authority is recorded, not verified.** Where it cannot be established, the report says "Authority unverified".

**Moving to another workstation.** The decision requires that stored information can be transferred.

- Records live in one AIRK-owned store, separate from the indexes, which can be rebuilt.
- Records use index-relative paths, content digests and a logical index name. They hold no absolute path and no machine-specific index identity.
- `airkctl workbench export` writes one bundle of the selected record classes with a manifest of digests. `airkctl workbench import` reads it on another machine and reports which citations resolve against the indexes there.
- A retained excerpt stays readable after import even where the index is absent. A bare locator shows as unresolved until that source is indexed.

The record classes and the bundle are new persisted formats and need a recorded contract decision before implementation.

### 8.2 Skills

- **A common base block** travels with every turn. Codex's text is a sound start: treat source text as evidence, wait for a sent instruction before acting, cite location and revision, and state gaps.
- **One short skill for each screen,** named in the Context tab as "Screen skill". Write a skill when its screen is built, not before. Codex's catalog of 41 is a reference, not a backlog.
- **Delivered as visible text in the turn,** so it works with every client and writes nothing into a vendor's folder. The person can read and remove it.
- **A skill never** tells the agent to bypass a permission prompt or states a test result it did not observe. It never starts an agent on its own initiative, and never when **Allow sub-agents** is unchecked.
- **The base block covers sub-agents.** When the box is checked, one added line tells the agent that it may start and control sub-agents with the `airkctl workbench agent` commands. When it is unchecked, the line is absent and the commands refuse.

### 8.3 MCP tools

Four tools at release, within the decided limit.

| Tool | State | Purpose |
| --- | --- | --- |
| `find_code` | Existing | Where a name or phrase is defined, used or written |
| `related_code` | Existing | What a change touches, and the tests that cover it |
| `airk_help` | Extended | How to use AIRK and Workbench, from the help index. One tool serves both, so the Help screen's agent and any standalone agent ask the same thing |
| `trail_query` | New | A slice of the trail by time |

Two slots remain. I recommend leaving them empty at release and filling one only when use shows a need. The candidates, in order:

1. `read_work`, which reopens a cited passage or record by reference, with a detail view and a trace view. It serves document evidence and the durable record with one definition.
2. `find_work`, which finds a decision, brief or receipt when the agent has no reference.

Until then the screen's context supplies document passages and record references. Measure the size of the tool list in bytes at four and again before adding a fifth.

### 8.4 Help

- **The Help screen** follows the [mock](design/images/45-workbench-help-direct.png): a guide search and the matching guide on the left, the agent conversation on the right, and the guides sent with the turn listed as carried or added.
- **The agent advises through `airk_help`.** Asked how to approach a task, it retrieves guides and suggests ways to use AIRK, citing the guide section behind each suggestion. The cited guides remain the authority.
- **The Help agent can read the local project.** When a project is open, the agent runs in that project's folder with its normal read access and has `find_code` and `related_code` for the selected indexes. It can therefore answer how to use AIRK for this repository, citing real locations, and not only general questions. With no project open it answers from the guides alone.
- **The Help agent does not edit files** (owner's decision, 1 December 2026). A Help conversation runs the CLI in the client's read-only mode, so a request to edit cannot arise. Each client's read-only mode is probed first. **Help chat is offered only for a client that can enforce read-only.** For any other client the Help screen still searches and shows the guides, and says that chat is unavailable for that agent. Workbench therefore never answers a permission prompt on the person's behalf. A check runs Help conversations that ask for an edit: zero edits recorded is the pass.
- **Help starts no sub-agents.** The Help screen has no **Allow sub-agents** checkbox.
- **An answer says where each part comes from:** a guide, with its section, or the project, with its location and revision.
- **The help index** is built from the existing generated help manifest, one small document for each topic, indexed by the ordinary pipeline as a service-owned index that no project scope can select. It holds no project data.
- **Each guide covers one task,** with a short procedure and a visible success condition. Help is readable before a project is open and without an agent: the guide search works alone.
- **A build test fails** when a screen, tool or command has no guide.

### 8.5 Hosts

**One UI, built once and shipped with the service. The VS Code extension is a thin harness that loads that UI from the installed service and shows it in a webview.** It is neither a second copy of the UI nor a frame around the localhost page. This is my decision between the two approaches the owner named, and the reason is deployment: the extension and the service are installed and updated separately.

#### The three approaches

| | A. Unique harness with its own UI copy | B. Wrapper: a frame around the localhost page | **C. Thin harness, UI loaded from the service (recommended)** |
| --- | --- | --- | --- |
| Where the UI code ships | In the extension package and again in the service | In the service only | In the service only |
| Version skew | **The main defect.** A Marketplace update and a service install move at different times, so extension UI of one version meets a service of another. Today this is held together by a rule that the two versions stay synchronized and by a custom hot-swap loader that Neon's audit calls brittle | None for the UI | None for the UI |
| What must stay compatible across versions | Every screen and every operation the UI calls | The page's sign-in and the frame rules | One small harness contract |
| Data path | The window's `airkctl session`, as today | Browser requests from inside the frame, signed in by cookie | The window's `airkctl session`, as today |
| Sign-in | Already works; no cookie | **The weak point.** The Admin pages sign in with a one-time redirect and a strict same-site cookie, and check the request origin. A page framed inside a webview is a cross-site frame, so that sign-in would have to be redesigned | Already works; no cookie |
| Editor integration | Direct | Messages relayed across two frame boundaries. Keyboard shortcuts, focus and clipboard inside nested frames are a known source of defects | Direct, as today |
| Identical to the browser | Only by discipline and tests | Yes | Yes: the same files |
| Work beyond today's code | Least to start, most to keep in step | A new sign-in path and a relay | Serving the bundle to the extension, and a cache |

Approach A is what the extension does now: it bundles `explorerWebview.js` and reaches the service through the window's `airkctl session`, which already carries the same operations the browser calls over HTTP. The shared `ApiPort` in `packages/ui` hides the difference from the screens. Approach C keeps that proven data path and removes the duplicated UI. Approach B keeps the single UI and gives up the proven data path.

#### How approach C works

1. **The service owns the bundle.** The release build produces one Workbench bundle and a manifest of its files with SHA-256 digests. The service embeds both, as it embeds the Admin assets today.
2. **The browser gets it over HTTP** from the integrated host, with the existing sign-in.
3. **The extension asks its `airkctl session` for the manifest,** over the owner-checked local channel. It then fetches the files from the service, checks each against the manifest, and stores them in its own storage folder under the bundle's digest.
4. **The webview loads those files as local resources** under the strict content policy the extension uses today: no network access from the page, scripts by nonce.
5. **The page gets an `ApiPort` backed by the `airkctl session`.** In the browser the same interface is backed by HTTP. Screens never know which.
6. **The harness adds what a browser cannot do,** through capabilities the page asks for: open a source location in the editor, pass the current selection, report unsaved changes, and host the agent CLI for the window (section 3.3).
7. **Open it as an editor panel,** since the layout is wide. A narrow side bar layout is deferred.

The code fetched from the service runs only inside the sandboxed webview. It never runs in the extension host, which is what distinguishes this from the hot-swap loader. The trust is the same as opening the localhost page in a browser: the user's own installed service supplies the page.

#### The deployment story

| Situation | What happens |
| --- | --- |
| **Service updated, extension not** | The extension sees a new bundle digest, fetches the new bundle and shows the new UI. No extension release is needed for a UI change |
| **Extension updated, service not** | The harness shows the UI the installed service ships. Nothing in the extension assumes a newer screen |
| **Harness contract mismatch** | The manifest states the range of harness versions it supports, and the extension states its own. On a mismatch the extension shows one native screen naming which side to update, with **Open in browser** as the way to keep working |
| **Service not installed or not running** | The extension shows its own small native screens: install, start, connect. These are the only UI the extension ships |
| **Offline, or the service restarts** | The cached bundle is used when its digest matches the running service. Otherwise it is fetched again |
| **Any failure of the harness** | **Open Workbench in browser** always works, because the HTTP host is the product |

**The harness contract** is the one interface that must stay stable across independent updates: get the bundle manifest, carry `ApiPort` calls and the event stream, and offer the named capabilities. It is versioned, small and changes rarely. A capability the harness lacks is reported as absent and the screen adapts, so an older extension degrades instead of breaking.

**What this changes elsewhere**

- **Releases decouple.** The extension is released when the harness changes, not with every service build. The standing rule that native and extension versions are synchronized would be replaced by harness-contract compatibility. That is a rule change and needs the owner's word (section 11, item 13).
- **The extension shrinks.** It no longer ships Workbench screens or the help content, and the hot-swap loader has no remaining purpose.
- **Both transports need a live event stream** for chat and the trail. The Admin event stream is not served today, so this is new work on the HTTP side and on the session side.

**Not yet verified.** I chose this by reasoning from the current code and have not built it. Stage 0 must show a service-supplied bundle loading in a webview under the strict content policy and completing one call through the session. Two further checks belong there: remote workspaces (SSH, WSL and containers), where the extension and the service may not be on the same machine, and Marketplace policy on an extension that displays code supplied by a local service. Separately, Neon's audit reports that the Admin pages refuse every request on macOS for want of a peer check; that blocks the browser host there until fixed, though not the VS Code harness, which does not use that path.

- **Orca and all other hosts are deferred.**
- **The old Explorer and the old secondary-panel Workbench are removed.** Their features that must be preserved are merged into the new Workbench first. Section 9 gives the instructions.

### 8.6 Workspaces with more than one root

A VS Code workspace can hold several repositories or folders as separate roots. **Treat it as one Workbench workspace with many read roots and exactly one writable root for each conversation.**

#### Reading spans every root

- A Workbench workspace is a named set of roots. In VS Code it mirrors the workspace folders. In the browser the person picks the folders. A single-folder workspace is the same thing with one root.
- Each root maps to its own index, and the set of those indexes is the read scope for search, screen context and the evidence desk.
- Every result, pin and citation is labelled with its root. The same relative path in two roots stays two distinct results.
- A root with no index shows as "not indexed" with an offer to index it. It is never silently skipped, and a search says which roots it covered.

#### Writing is bound to one root

- An agent CLI runs in one folder, so each conversation has one writable root.
- The default is the root of the active editor file, then the root last used in this workspace. Otherwise the person is asked before the first send.
- The other roots still inform the agent through attached context and the AIRK tools. The agent edits only in its own root.
- To change two repositories, use two conversations, one for each root. A handoff between them carries the decision and the revision handed over.
- Changing the writable root of an existing conversation is an explicit action with a confirmation. It starts a fresh CLI session behind the same Workbench conversation, with the curated packet.
- The writable root never changes on its own. Opening a file from another root, switching screens or selecting a search result leaves it as it was.

#### Making the writable root clear in the UI

The person must be able to tell where the agent can write from any screen, without opening a panel. Every indicator uses words and an icon, never colour alone.

| Place | What is shown |
| --- | --- |
| **Conversation header** | Two labelled lines. **Writes to:** the root's name, its branch or worktree and a pencil icon. **Reads:** the other roots, each with a lock icon and the word "read-only". This is always visible while the conversation panel is |
| **Composer** | One line directly above **Send**: "Edits go to *Exporter*". It names the root on every turn, so the last thing read before sending is where changes will land |
| **Navigation rail, active project** | The list of roots, with the writable one marked "writable" and the others "read-only" for the current conversation |
| **Results, pins and the current-source card** | A root badge on every item. An item from a non-writable root also carries "read-only in this conversation" |
| **Selecting something outside the writable root** | A notice in the current-source card: "This file is in *Importer*, which this conversation cannot edit," with one action, **Start a conversation in Importer**. The conversation is not rebound |
| **Permission requests** | A relayed edit or command request names the root it targets. A request that targets a root other than the writable one is marked as such before the person answers |
| **Tool activity and Run activity** | Each edit row shows its root. An edit outside the writable root is raised to the top as **Edit outside the writable root** |
| **Changing the writable root** | A confirmation that names the old and the new root and says a fresh CLI session will start |
| **Settings › Conversation** | Each open conversation is listed with its agent and its writable root, so two conversations in two roots cannot be confused. The agent picker lists agents only |
| **Workbench Help** | "Writes to: nothing. Help is read-only" (section 8.4) |

**What the indicator can and cannot promise.** Starting a CLI in a folder does not confine it there. Workbench shows where the agent was started, relays its permission requests with the target root named, and flags any recorded edit outside that root. Whether the client itself refuses such an edit depends on the client, and the picker states that for each one.

#### The trail and the record

- Each trail event is resolved to its root by path. A session that touches several roots is shown as one session with root-labelled rows.
- A path outside every root is counted and not stored.
- Briefs, decisions and reports belong to the workspace and cite locations as root name plus relative path. This keeps them transferable to another workstation.
- A test receipt names the revision of each root it ran against. When a consumer root was tested against an older revision of a producer root, the view says **verification pending**.

#### Cases to settle in design

- **Roots added or removed while the Workbench is open.** The read scope updates and says so. If the writable root is removed, the conversation stops accepting sends until the person picks another.
- **Nested roots.** The innermost root owns a path.
- **Workspace identity.** It follows the set of roots, not the path of the `.code-workspace` file, so a moved or renamed workspace file keeps its records.

**Not yet verified.** Whether `find_code` and `related_code` accept a scope of several indexes today; if they do not, that is the first piece of work. And whether some clients can be given additional writable folders; if so it could later be an option for each client, but the design does not depend on it.

## 9. Merging Explorer and the old Workbench

**The new Workbench is the only AIRK interface.** Every Explorer feature that must be preserved is merged into it, on the frame of section 2. The old Explorer UI and the old Workbench in the secondary side bar are then deleted. Nothing is left running beside the new Workbench, and no screen is embedded from the old UI.

### 9.1 Instructions

1. **Inventory first.** Before any old code is removed, list every Explorer route, every old Workbench action, every contributed command and view, and every setting, and give each one row in a merge table: its new home, or "retired" with a reason. Section 9.2 is the starting table. The inventory is taken from the code, not from documents: `MAIN_DESTINATIONS` and `EVIDENCE_TOOLS` in `packages/ui/src/navigation.ts`, `packages/vscode/src/explorerRoutes.ts`, the `explorer*` and `workbench*` modules, and `contributes` in `packages/vscode/package.json`.
2. **Merge the feature, not the screen.** A preserved feature becomes part of a new Workbench screen: it uses the new navigation, header, work card, current-source card and conversation panel. Do not re-host an Explorer page inside the new shell.
3. **Keep the read, replace the presentation.** Each preserved feature keeps its canonical native read, its full inputs and its complete result: citations, publication identity, readiness, coverage, continuations, truncation notices and error and retry details. Only the rendering changes.
4. **Every merged result gains the two new actions:** **Add to context** and **Pin to brief** (section 5). This is what the merge adds for the user.
5. **Preserve the full exports.** Structured, JSON and Markdown views, and complete versus selected copy and export, carry over to every screen that shows results.
6. **Prove parity before deleting.** For each row, compare the complete result of the same read in the old view and the new screen, normalizing only transport identity and timing. A row is done when the comparison passes and the new screen is reachable from the navigation.
7. **Then delete the old code in the same milestone.** Remove the routes, modules, webview bundles, commands, views, the view containers and their settings. Keep no fallback switch. A feature marked "retired" is deleted with its row's reason recorded.
8. **Discard old state.** Old Explorer and old Workbench saved state (sessions, transcripts, drafts, saved strategies, the suggestions inbox) is not migrated. The new Workbench starts empty, apart from indexes and their catalog, which are unaffected.
9. **Re-point entry points.** The activity-bar icon, the getting-started walkthrough, the status-bar item and the editor context-menu command open the new Workbench. Commands that only made sense in the old UI are removed, not aliased.
10. **Update help in the same change.** Each merged or retired feature has its guide rewritten or removed, so help never describes a screen that no longer exists.

### 9.2 The merge table

The owner confirmed the "Retire" rows on 1 December 2026. Everything else in Explorer is preserved and merged.

| Explorer feature today | Disposition | New home |
| --- | --- | --- |
| **Overview** | Preserve | **Workflow guide**, the home screen: index readiness, service state, agent state, work in progress |
| **Search** (guided query, filters, saved-source verification) | Preserve | **Search** screen and the header search box |
| **Code**: symbols, textual references, selected-source outline | Preserve | **Search**, as result kinds and a code filter; outline opens in the current-source card. References stay labelled textual, not resolved |
| **Documents**: document facts with page, slide and sheet locations | Preserve | **Search**, as a documents filter; **Evidence desk** for comparing definitions |
| **Evidence**: citation inspector and citation checker | Preserve | **Evidence desk**. The checker also runs in the context editor and on a change report's evidence list |
| **Review**: Git changes, impact candidates, test candidates | Preserve | **Evidence desk › Map impact** for impact and test candidates; **Run activity** for changes. They still execute no tests and claim no complete impact |
| **Agent facts**: covering tests, related code, session map | Preserve | **Evidence desk** and the context a screen prepares |
| **Indexes**: library, sources, index sets, indexing progress, splitting, folder browser | Preserve | New **Manage › Indexes** screen |
| **Workspaces and projects**, scope banner | Preserve | **Settings › Workspaces** and **Switch workspace** in the header |
| **Agents**: connect, repair, reconnect, MCP entries | Preserve | New **Manage › Agents**, merged with the agent picker's profiles and each client's recording coverage |
| **Service**: status, start, connect, storage, recovery and repair | Preserve | New **Manage › Service** |
| **Activity**: jobs, usage, logs | Preserve | New **Manage › Jobs and logs**. The name avoids confusion with Run activity |
| **Help** | Preserve | **Workbench Help** (section 8.4) |
| **Notices and precise error recovery** | Preserve | Shared components in the new frame |
| **Strategies › Library**: templates that run | Preserve, reduced | **Workflow guide** recipes. Only templates that actually run are carried over |
| **Strategies › Studio and Planner**; templates that cannot run | Retire | Neon's audit found 22 of 25 templates are preview stubs. The brief composer and screen context replace hand-built plans |
| **Suggestions inbox and Explorer Assistance** (the separate tool server and its drafts) | Retire | **Propose Options** and **Use in draft** replace them |
| **Embedded Admin pages inside Explorer** | Retire | The new Workbench is the one UI; nothing is embedded |

| Old Workbench feature today (secondary side bar) | Disposition | New home |
| --- | --- | --- |
| Composer and transcript of evidence requests | Replaced | The **Agent conversation** panel for conversations; **Search** for reads |
| Cited evidence cards with copy | Preserve | The result and evidence cards of the new frame |
| JSON and Markdown export, complete and selected | Preserve | Every result screen (instruction 5) |
| Search the editor selection | Preserve | The same command, opening the new **Search** with the selection |
| Views of covering tests, related code and the session map | Preserve | **Evidence desk** |
| Plan review and reusable search plans | Preserve, reduced | **Workflow guide** recipes |
| Sessions: new, clear, recent | Replaced | Workbench conversations and **Local records** |
| The Answer client | Retire | AIRK runs no model that writes replies |

### 9.3 What is deleted

When the table's rows have passed parity:

- **Views and containers:** `airk.dashboard` ("AIRK Explorer") and `airk.workbench` in the `airk-workbench` secondary side bar container.
- **Commands:** the `airk.explorer.*` and `airk.workbench.*` commands, except those re-pointed under instruction 9.
- **Extension modules:** the `explorer*` modules and `explorerWebview/`, the `workbench*` modules and `workbenchWebview/`, and `explorerAssistance/`, apart from any native-read binding the new screens still call.
- **The bundled UI copies and the hot-swap loader:** once the harness of section 8.5 loads the UI from the service, the extension's own webview bundles and `extensionUpdateLoader.ts` have no purpose.
- **Navigation:** `MAIN_DESTINATIONS` and `EVIDENCE_TOOLS` are replaced by the new navigation.
- **Admin pages** that duplicate a new Workbench screen. The Workbench is the only UI the HTTP host serves.

Under the project's deletion rule, each removal needs evidence: no caller after a clean compile and lint, or a merge-table row naming the tested surviving owner.

### 9.4 Changes this makes to the frame

Codex's pictures had no home for index, agent and service management. The mocks now have one navigation group, **Manage**, with Indexes, Agents, Service, and Jobs and logs. These four screens use the same frame, with the conversation panel available so a person can ask the agent about a failed index or a broken agent connection.

## 10. Order of work

The decisions fix what the first release contains. They do not require every screen at once. Each stage ends with a check on real use, and a failed check is fixed or reported before the next stage starts.

| Stage | Delivers | Check |
| --- | --- | --- |
| **0. Rules and contracts** | The rule amendments and contract decisions in section 11. The merge inventory of section 9. A spike of the VS Code harness of section 8.5. A probe of each client's non-interactive mode. A check of whether `find_code` and `related_code` accept several indexes | The spike loads a service-supplied bundle in a webview under the strict content policy and completes one call through the session, on Windows. Remote workspaces and Marketplace policy are checked. Each probed client completes one turn and stops cleanly |
| **1. Frame, chat, context and search** | The screen frame; the conversation panel with Claude Code and Codex; quiet entry, Propose Options and direct work; the context checkbox and editor; header search with Add to context; Search and pin, with Explorer's search, code and document reads merged in (section 9); the agent picker | Opening, searching and editing context on every screen start zero agent processes. Both agents can be selected. With the box unchecked, zero context bytes travel. The sent packet equals the previewed packet byte for byte. Stop ends the process tree in 20 of 20 trials and no agent process outlives its host. In a workspace with two roots, the writable root is named in the header and above Send on every turn, never changes without a confirmation, and an edit outside it is flagged |
| **2. Silent hooks and the trail** | Hooks record and add nothing; the prompt-gated Bearing cases and prompt layer removed; the trail store; Tool activity; Run activity; `trail_query` | Zero bytes of hook output on every event, with the service up, down and at mixed versions. Twenty live sessions produce a trail with its gaps named. No path outside an index root is stored. The CLI, the UI and MCP return the same complete trail |
| **3. One case end to end** | Conflicts, a writer's edit and a QA verification, with curation, a switch of CLI and a turn that asks for sub-agents. This is the slice Codex proposes for its first prototype | A second reader who did not see the session states who decided, what changed, which build was tested and what remains. Excluded exchanges are absent from the next packet. A launch with no result stays unknown. With Allow sub-agents unchecked the coordinator can start none. With it checked, the coordinator starts, messages, reads and stops children on two different CLIs, and the person's Stop ends them all |
| **4. The record** | Briefs, decisions, the change report, Local records with switches and time to live, export and import | A record exported on one machine opens on another, and its citations resolve or say why they do not. Turning a class off stores nothing of that class |
| **5. Help and the local model** | The help index, the Help screen, extended `airk_help`; the local model setting | Each help question returns its guide in the first three. Help works with no project open. With a project open, the Help agent cites a project location. No Help conversation edits a file, in 20 of 20 trials that ask it to. Help chat is absent for a client with no enforceable read-only mode. With the local model off, search behaves exactly as today |
| **6. Finish the merge and delete the old UI** | The Manage screens (Indexes, Agents, Service, Jobs and logs) and every remaining "Preserve" row of section 9.2. Then the deletions of section 9.3 | Every merge-table row passes its parity comparison. The extension contributes no Explorer or old Workbench view or command. A clean compile and lint find no caller of the removed modules |
| **7. Remaining screens and clients** | Copilot; the role-specific screens for architect, developer, QA and writer; the workflow stages | Each added screen is used on real work before the next group is built |

**Screens for the first release.** The mocks hold 58 screens: 55 distinct screens and three worked examples. I recommend these 25 for the first release. They cover all four roles and every decided feature.

| Group | Screens |
| --- | --- |
| Start and search | Workflow guide; Search and add to context, with the search, edit and sent steps of section 4.2; Edit the context for this turn |
| Evidence | Compare definitions; Map impact; Resolve conflicting claims |
| Role work | Prepare development work; Verify the disputed behaviour; Revise a document; Decide a contract; Compose a brief |
| Agents | Select an agent; Curate the next turn; Choose where the agent can write; Follow the sub-agents you allowed |
| Supervision | Catch up on agent activity; Check the report against the record; Read the change report |
| Settings and records | Manage local records; Use the local Qwen model |
| Manage | Indexes; Agents; Service; Jobs and logs |
| Help | Workbench Help |

The assignment board, cross-repository handoff, audience redaction, workflow recipes, record transfer and the record-query screens follow in stage 7 or later.

**The limit of these checks.** With one owner and no other users, most checks have a sample of one. The second reader in stage 3 can be an independent agent given only the exported record, which is a weaker test than a person.

## 11. What still needs the owner's word

| # | Item | My recommendation |
| --- | --- | --- |
| 1 | **Which process starts the agent CLI** | An agent host in `airkctl`, started by the VS Code window or by `airkctl workbench open`. The service never owns an agent process |
| 2 | **Amend the standing rules for chat.** `CLAUDE.md` and `AGENTS.md` forbid agent orchestration; the process model allows one resident process and a fixed list of temporary ones | Permit one CLI run for each turn the person starts with a click, and sub-agents on any configured CLI that the coordinating chat agent starts and controls while the person has the Allow sub-agents box checked. AIRK itself runs no planning loop, starts no agent on its own and routes no model. Add the agent and sub-agent children to the list of allowed temporary processes |
| 3 | **Context assembled by AIRK goes to the agent's vendor.** The rule is no cloud providers. AIRK calls none, but it now builds what the CLI sends | Accept, with the exact packet shown and the destination named before the first send |
| 4 | **An agent started from Workbench edits the workspace** | AIRK still writes nothing. The agent keeps its own permission prompts, and a new conversation starts in the client's ask-before-edit mode |
| 5 | **Default context size** | 4,000 bytes a turn, adjustable to 16,000 |
| 6 | **Trail capture level** | Structure only by default; fuller capture as a setting |
| 7 | **"Keep until I remove it" as a time-to-live value** | Offer it, with 90 days as the default for every class |
| 8 | **The fifth and sixth MCP tools** | Leave empty at release. `read_work` first if use shows a need |
| 9 | **End every hook addition,** including the map, covering tests and related locations | Yes. They remain as tools |
| 10 | **Remove the 40 frozen Bearing cases and the prompt layer now** | Yes. The branches stay tagged |
| 11 | **New persisted formats:** trail, record classes, conversation, export bundle | Each needs a recorded contract decision before its stage |
| 12 | **How much of the Arbiter stack stays for local scoring** | The Qwen 4B scoring model, its runtime and model provisioning only |
| 13 | **The VS Code harness.** A thin extension that loads the UI from the installed service (section 8.5), and with it the replacement of the synchronized-version rule by harness-contract compatibility | Yes to both, subject to the stage 0 spike. Open as an editor panel, with no side bar layout at first |
| 14 | **The 25 first-release screens** | As listed in section 10 |
| 15 | **Paid model calls** for client probes and live-session checks | A few cents for each client in stages 0 to 3. Needs authorization when each stage starts |
| 16 | **Allow sub-agents starts unchecked** in each conversation, and the cap on children | Unchecked, with a cap of four until use shows a need for more |
| 17 | **Sub-agent control through `airkctl` commands,** not MCP tools | Yes. It keeps the MCP list at four |

## 12. Risks

| Risk | Response |
| --- | --- |
| Breadth before proof, as in Bearing | One frame, 25 screens built in stages, four tools; a check ends each stage |
| Attached context costs more than it saves | A small default, a visible size on every turn, and one click to turn it off |
| Agent clients change their stream formats and hooks | A versioned probe for each client. The picker shows only what was probed |
| A client cannot do what a screen promises, such as controlled history or an enforced write root | The picker and the conversation header state the limit before the send |
| A trail gap is read as "nothing happened" | Gaps named on every view; "unknown" is a status, not an absence |
| The trail and records hold sensitive detail, and the trail is readable on the loopback endpoint | The trail is structure only by default. The conversation record does hold the person's prompts and the evidence sent, because a durable record was decided; it is not served on the endpoint. Each index and each record class has its own switch and time to live, and settings state the reach |
| An agent process outlives its conversation | The host owns the process tree; the stage 1 check counts survivors |
| The VS Code harness cannot load a service-supplied bundle as assumed, or fails in remote workspaces | The stage 0 spike decides before any screen is built. Approach A, a bundled copy with strict version checks, is the fallback |
| The extension and the service drift apart between independent updates | One small versioned harness contract, a mismatch screen, and Open in browser |
| Records accumulate that nobody reads | Each class has a switch and a time to live; stage 4 checks that the report is used by a second reader |
| Local scoring does not improve what a person sees | Off by default; measured side by side before it is recommended |
