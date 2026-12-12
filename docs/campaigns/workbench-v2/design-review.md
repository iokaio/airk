# Workbench v2: review of the four analyses

> **The mocks this document refers to were removed on 1 December 2026.** The Workbench v2 mocks are now the single set in [`design/ui-mocks.md`](design/ui-mocks.md). The removed files remain in Git history at commit `77af87a80`. Links below to mock files no longer resolve.


1 December 2026. This page summarizes each analysis under [`analysis/`](analysis/) and judges its strengths and weaknesses, including its mocks. The shared goals are in [design/goals.md](design/goals.md). The direction I recommend is in [design-recommendations.md](design-recommendations.md).

**Basis.** I read every Markdown file in the four folders, except that I read the first 90 lines of Codex's 41-skill catalog. I read the text of all 18 HTML mocks. Of Codex's 125 PNG images I opened seven, chosen to cover both proposals, the three request states and a host screen. Judgments about the remaining images rest on those seven, the screen index and the mock data files.

## The four at a glance

| | [Astra](analysis/astra/README.md) | [Fable](analysis/fable/README.md) | [Codex](analysis/codex/README.md) | [Neon](analysis/neon/summary.md) |
| --- | --- | --- | --- | --- |
| Kind | Product proposal | Evaluation and product proposal | Two product proposals | Audit of code and history |
| Central idea | A person reviewing a change, with one work item passed through four roles | Six steps shared by four roles; the Check step compares the agent's claim with the trail | First: a portable brief and a change report. Later: an agent conversation on every screen | Keep the engine, cut the campaign code, lead with what AIRK does better than an agent's own tools |
| First thing to build | QA's lookup, inspection and handoff, with recording off | A free check on ten retained sessions, then the trail | Brief and handoff with manual capture; later, a three-screen slice with a live CLI | Not stated. It ends with six decisions |
| Agent chat | Deferred to a separate owner decision | Fourth phase, after four rule amendments | The centre of the later proposal | Not addressed |
| Trail default | Off, 7 days, private | On, structure only, 30 days, readable on `/mcp` | Opt-in, owner-bound | Hooks dropped, or one optional map |
| MCP tools | 3 public, plus a private catalog of 5 | 8 | 4 ordinary, 6 in Workbench | 2 or 3, or a CLI |
| Mocks | 8 HTML pages | 10 HTML pages | 125 PNG, 3 SVG, a comparison viewer | None |
| Stop rules | Yes, with thresholds | Yes, one for each phase | First proposal only | None |

All four agree that hook-delivered context should end, that existing search stays, and that the evidence from Bearing does not show whether a person-facing tool helps. Only Fable and Astra examine the project's standing rules, and only Neon measures the codebase.

## Astra

**What it proposes.** Build the first release around a person deciding whether a change can pass review. One work item follows a change from the architect's decision through development, QA and documentation, and each role adds citations to it. Search, comparison, export and help work with no agent and with recording off. Recording is enabled for a named work item. Chat is deferred, and private Workbench data stays off the public MCP endpoint.

**Strengths**

- **The narrowest useful first step.** It starts with one decision, QA handing a change back or passing it on, and shows what the person leaves behind at each role.
- **It can test whether the trail earns its place.** Because the tool works with capture off, the trail is an increment measured against a baseline. No other proposal isolates it this way.
- **The most careful treatment of trust.** It is the only proposal that follows through on the fact that the loopback endpoint takes no token: a selected index or a session identifier cannot protect a private record, so the trail and drafts need a separately admitted connection or must stay off MCP.
- **A witness for every row.** Claims are labelled "CLI reported", "indexed at publication", "human decision" or "agent suggestion". An even stricter point: an enrolled client can still report a wrong result, so a row is an observation from a named source and not a fact.
- **Send discipline.** Entries are trimmed whole and never cut inside a citation. An oversized pin blocks the send. The preview is bound to the bytes that travel, and an uncertain send is never repeated automatically.
- **Skills as a turn attachment.** The skill text travels in the visible message, which works with any client and writes nothing into a vendor's folder.
- **Measurable stop conditions.** The trail must let 6 of 8 people finish unaided and cut median time by 20 percent, with no reviewer calling an unobserved case passed.
- **It never puts the agent at risk.** It omits Copilot's pre-tool hook because a hook failure there can deny the user's tool call.

**Weaknesses**

- **Heavy machinery ahead of proof.** Per-session enrollment secrets, revocable capabilities bound to a process, turn nonces and preview digests are a large security design for a single-user local tool whose value is still unmeasured.
- **It plans migration the owner has ruled out.** Read-only access to old transcripts, redirects for old commands and "no forced rewrite of user data" conflict with the 1 December rule that old local state is reset.
- **Recording off by default starves the best-supported feature.** A person who never enables capture has no trail when they first want one.
- **The relay assumes a team.** One item passed between four people fits an organization. A single person who plays all four roles in a day gets little from the handoff framing.
- **The trial needs eight people across the roles,** and the proposal does not say where they come from.
- **It keeps "small" by moving tools elsewhere.** Three public tools plus five private ones is eight in a Workbench session.
- **It says nothing about slimming the product** and little about the search and gather screens where a person spends the most time.
- **The prose is dense.** Several paragraphs carry a dozen requirements each, which makes the documents hard to review and easy to misread.

**Mocks.** Eight self-contained HTML pages follow one fictional retry-limit change.

- *Strong:* they are the most careful about accessibility: a skip link, visible focus, a forced-colours rule, a content security policy and a reflow at 375 pixels that the author checked. The QA and writer pages show "Unverified", "Completion unknown" and "Hold for evidence" in plain words, and the chat page shows an omitted row with its reason. One story runs through all pages, so a reader can follow a change end to end.
- *Weak:* the serif, editorial styling reads as a document and not as a tool that sits beside code. The pages are light only. They are sparse: no search, no dense trail, no index management, and few real controls. There is no dedicated narrow layout for the VS Code sidebar beyond the reflow.

## Fable

**What it proposes.** Every role uses the same six steps: Frame, Gather, Brief, Run, Check and Record. The agent first runs in its own terminal while Workbench follows it through the trail; embedded chat comes fourth. The trail records structure only. A small context packet travels with a turn, and the agent pulls anything further through tools. Fourteen skills are planned and six ship first.

**Strengths**

- **It evaluates the owner's vision line by line and disagrees where the evidence points.** Its sharpest point is that supplying context into a chat is the bet Bearing lost, moved from the hook to the prompt.
- **One implementation for four roles.** The six steps are shared, and roles differ only in defaults, skills and checks.
- **The Check step is a concrete, distinct product.** The agent's report sits beside the recorded edits and test receipts, and "related, not opened" lists places the index relates to the edited files that the session never read. That list targets the failure Bearing's pilot found: a green run with a second affected place untouched.
- **The cheapest proof of all.** Phase 0 renders ten retained sessions by hand as a trail and stops the plan if fewer than four show something worth acting on. It costs no code.
- **The terminal-first Run step needs no rule change.** The person copies the brief, and the trail follows the session.
- **It names the rule conflicts.** Four decisions amend project rules, and no phase that depends on one starts before it is taken. Twelve decisions are listed with a recommendation each.
- **Concrete code disposition,** with files, line counts and contract decision numbers for what is kept, changed, removed and frozen.
- **A small packet, justified by the record,** and `workbench_context` returns the same packet the person saw, so the two cannot differ.
- **Skills end in a report drawn from receipts,** with one source text and build checks that the three delivery routes carry identical bytes.
- **Help needs no agent by default** and reuses the existing generator and ranker.
- **It says what it did not verify:** the skill folders of the three clients, and whether the two code tools accept a multi-index scope.

**Weaknesses**

- **The weakest privacy position.** The trail is on by default, kept 30 days and readable by any local process through `/mcp`. The argument that indexes are already exposed this way understates the difference: a trail is a record of a person's behaviour, not of their files.
- **Eight MCP tools against the measured cost.** Neon's record shows seven tools and a skill added about 12,900 cached tokens and raised matched-pair cost by 37 percent. Fable defers the question to a measurement in phase 1.
- **Skills are installed into vendor folders at user level.** Agent configuration writers have caused regressions in this project before, and Astra's turn attachment avoids the risk.
- **The agent audits itself.** Asking the agent to call `trail_query` and report only what the receipts show adds tool calls for a check the person's screen already performs.
- **Acceptance rests on one person.** "The owner completes 5 real tasks" has no baseline and no second reader.
- **The record is thin.** Step 6 is an export. There is no saved decision, no open-question list carried to the next person and no handoff between roles.
- **The shell is rebuilt before a journey is proven.** Phase 2 re-hosts every Explorer and Admin screen in a new shell, which is breadth before the first journey has been used.
- **"Suggested locations" still pushes context,** though the amount is small and visible.

**Mocks.** Ten static HTML pages with placeholder data.

- *Strong:* they look like a working tool: dense, with a navigation rail, light and dark themes and a banner on each page saying where it appears. The Developer Check page is the best single screen in the four folders: "Report and trail disagree" above the agent's text and the witnessed record, then "Related, not opened" marked "a lead, not a finding". The Trail page states what the client cannot report and what the capture level leaves out. The QA Brief page shows the exact text the agent receives, its byte count and what did not fit. A sidebar mock shows the narrow layout and a table of what differs between hosts.
- *Weak:* each role is shown at a different step, so no role is shown from start to finish. Frame, Record and evidence search have no mock. The rail lists the roles as navigation, which reads as modes although the text says a role is only a starting point. The pages have no interaction.

## Codex

The folder holds two proposals. The README says the later one is current.

### First proposal: a brief and a change report

**What it proposes.** Thirty-two screens across nine workflow stages. The developer pins evidence, composes a brief with a purpose (Investigate, Implement or Review) and copies it to any agent. Afterwards a change report answers six questions about what was requested, authorized, chosen, done, established and left open. Hooks are optional recorders, and manual capture comes first.

**Strengths**

- **The clearest statement of the user's problem.** Before an agent starts, the developer lacks the vocabulary to ask a good question. After it finishes, the next reader lacks the context to assess a confident answer.
- **The brief is portable.** Markdown works with a terminal agent, a chat client or a colleague, so the feature needs no integration.
- **Purpose changes the brief.** A missing product decision is the deliverable of an investigation and a reason to defer an implementation.
- **Pins carry a role:** requirement, implementation evidence, counterexample or open question.
- **The change report keeps distinctions other proposals blur:** an observed result, a stated rationale, an inferred risk and an open question; evidence as used and as it stands now; and separate witnesses for "edited", "accepted", "merged" and "deployed".
- **The best experiment design.** A second developer who never saw the session decides what is safe to do next, scored against a prepared answer key. A fabricated approval or a false verification claim counts as a defect even if the summary reads well. If the brief helps and the activity feed adds noise, ship the brief alone.
- **It includes work the roles alone miss:** refactoring invariants, a performance experiment with a pinned workload, and a consumer that tested an older build than the one selected.

**Weaknesses**

- **Thirty-two screens surround a "smallest experiment".** The proposal does not say which screens the experiment needs.
- **Authority records, dissent, redaction, audiences and an assignment board assume a team** and each needs a new persisted format outside the repositories.
- **It overlaps tools teams already use** for decisions and review, and does not say why a person would keep the record here.
- **The assignment board sits close to orchestration,** which project rules exclude, though the text leaves launching to Orca or the client.

### Later proposal: an agent at every screen

**What it proposes.** Forty-five screens, each with a conversation panel bound to a CLI the user selects. A screen opens quietly and makes no model call. **Propose Options** asks the agent for researched alternatives, and **Use in draft** puts one in the composer. Each screen retrieves context on entry and adds to it before every send. The user can exclude exchanges from the next turn, switch CLIs and ask for an independent assessment. The Workbench runs in the browser, VS Code and an Orca panel.

**Strengths**

- **Quiet entry.** Opening a screen costs nothing and assumes nothing about what the person wants. Suggestions arrive only on request and never act.
- **Curation with an exact preview.** The person removes exploratory exchanges, keeps the conclusion as a note and sees what the next turn will receive.
- **The independent reader.** A second agent gets the question and the sources, without the first agent's recommendation or the person's preference.
- **Conflict as first-class work.** The conflict screen sets a policy, an observed implementation and a reproduced QA result side by side, each with its evidentiary role. This is the best treatment of documents and code disagreeing.
- **Read scope and write root are separate choices,** shown separately.
- **The tool surface is folded down.** Three illustrative reads become `read_work` with a detail view and a trace view, plus `find_work`.
- **The recorder boundary has a test:** given a result that mentions an unopened file and a launch with no completion, the hook performs zero reads and returns zero context.
- **Help guides have a good shape:** one task, a short procedure and a visible success condition, readable before a project opens.

**Weaknesses**

- **It makes the most expensive and least proven feature the core.** Embedded chat on every screen requires AIRK to manage permissions, cancellation, partial edits and each vendor's history.
- **It does not examine the project's rules.** The local service "manages the user-owned session bridge", which conflicts with the one-resident-process rule and the rule against agent orchestration. Fable found four such conflicts; this proposal names none.
- **It reintroduces pushed context at scale.** Each screen retrieves and attaches material before every send, with no stated budget. That is the bet the README says was abandoned for hooks, moved into the prompt.
- **It repeats Bearing's shape:** 45 screens, 41 skills and three hosts before one slice exists, with no phases, costs or stop rules beyond the first prototype.
- **Several promises depend on capabilities most CLIs lack:** controllable turn history for culling, a research-only mode enforced across native tools, and enforced write roots. The text says to disclose the limits, which leaves the feature unavailable where it matters.
- **"Any configured CLI", including custom executables, has no bound.**
- **The Orca host was not verified;** the executable was unavailable when the proposal was written.

### Mocks for both proposals

- *Strong:* the highest visual finish of any set, at a consistent size, generated from JSON by scripts so they can be reproduced and revised. One fictional case runs through each proposal. The original set varies by task: the brief composer, the activity stream with a "Background result missing" panel, and the change report each show a distinct, credible layout. The comparison viewer puts original, quiet, options and direct states side by side.
- *Weak:* the later set is one template. Every screen has the same card on the left and the same conversation panel on the right, so 45 screens show far less design than the number suggests. The "VS Code host" image is the same full-width layout under a menu bar and does not show how the Workbench fits a sidebar or an editor panel. Images cannot show reflow, focus order or a dark theme. The earlier images still carry a "Hook context" row that the text says is superseded.

## Neon

**What it is.** An audit of six weeks of history and the whole codebase at `cf08ab12`, not a Workbench design. It catalogs what is valuable, what is dead weight, which promises must not be made, and four directions for repurposing the engine.

**Strengths**

- **It is the only analysis grounded in measurement of the whole product:** line counts by subsystem, commit waves, and the outcome of every study.
- **It supplies the empirical limits every design must respect.** Seven tools and a skill added about 12,900 cached tokens. A perfect reply saved 5.7 to 8.9 percent. Concise test output alone cut session cost by 16 percent. Unaided agents passed about 95 percent of the tasks studied.
- **It identifies what AIRK does that an agent's own tools cannot:** search inside PDF and Office documents with page, cell and slide citations, across several repositories, offline; and structural lookup with no language server.
- **Nine promises not to make,** each tied to evidence.
- **It finds problems the designs build on without noticing:** 22 of 25 strategy templates cannot run, the Admin pages refuse all requests on macOS, the extension's engine pin blocks VS Code forks, and 156 store tests are broken.
- **A CLI costs no context when unused.** Reads offered as commands avoid the tool-definition cost entirely.

**Weaknesses**

- **No design, no roles and no mocks.** It ends with six questions and answers none.
- **It predates the close of Bearing** and was written against an earlier revision than Astra and Fable used. Its line counts and failure counts should be rechecked before anyone acts on them.
- **Its audience is "everyday VS Code and agent users",** not the four roles the owner named.
- **It recommends cutting screens the other three would re-host,** including Explorer search, Strategies and the duplicated Admin pages. The conflict is real and unresolved.
- **It keeps an optional session-start map hook,** which is still injected context.
- **It floats extracting the core into a new codebase and renaming the CLI,** which are larger steps than its evidence supports.

## Housekeeping found while reading

- **Relative links are broken in Astra, Fable and Codex.** The folders were moved one level down after the documents were written. Links such as `../../Bearing/…` now resolve inside `docs/campaigns/workbench-v2/`, and Codex's links to `../grok-analyisis/` and `../neon-analyisis/` point at folders that are not there. The mock build commands in Codex's two README files still name `docs/codex-analysis/`.
- **[FAILURE.md](../../history/campaigns/bearing/FAILURE.md) points to `docs/codex-analysis/`,** which no longer exists.
- **The Grok analysis that Codex started from is outside this folder,** at `docs/history/reviews/grok-analysis-2026-12-01/`, and is not reviewed here.
