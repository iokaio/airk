# Workbench v2: evaluation and design summary

For the project owner, 1 December 2026. Evidence is `feat/bearing` at `048358b60`, read only. Every design statement below is a proposal.

## 1. Evaluation of the conclusions

| The owner's conclusion | My view | Evidence |
| --- | --- | --- |
| Bearing failed | **Agree, with one correction to the wording.** Bearing failed to deliver. Its effect was never measured | The study delivered 0 Bearing facts in 36 treatment sessions ([report](../../../../history/campaigns/bearing/reports/actor-study-2026-12-01.md)). The failure link would fire on 0 of 29 counted openings and 0 of 12 pilot tasks ([Fable](../../../../history/campaigns/bearing/analysis/likelihood-fable.md), [Astra](../../../../history/campaigns/bearing/analysis/likelihood-astra.md)) |
| Hook-injected aid did not prove useful | **Agree, and it holds beyond Bearing.** The ordinary additions (map, covering tests, related locations) did not prove useful either | The best earlier help saved 6.2 to 8.9 percent of cost, inside the noise, with correctness unchanged. Sonnet was at or near the ceiling on those tasks: 34 of 34 and 57 of 60 ([analysis, section 2.7](../../../../history/campaigns/bearing/analysis/bearing-analysis.md#27-earlier-results-for-contrast)) |
| Stop delivering facts into agent context | **Agree.** I would also stop the ordinary hook additions, which the vision does not mention | In the study, 357 hook events were refused for budget and 433 had nothing to add, against 88 additions. Earlier whole-product additions cost 1.8 to 8.8 KB a session |
| Hooks become a record | **Agree strongly.** This is the part of the vision with direct evidence | The hook route delivered on 35 of 35 live trials. The counts that shaped every Bearing decision came from reading what agents did |
| Focus on the person, in four roles | **Agree with the direction, disagree with the size of the first step.** | The role guides, Strategies, Planner and Review already exist. Nothing yet shows that a person completes work faster with them |
| Supply trail and index context into the chat | **Partly disagree.** This pushes context at an agent again, by a different route | Same evidence as row 2. What differs is that the person sees and chooses the context, and it arrives with the question instead of in the middle of a turn |
| Chat with any agent CLI from Workbench | **Disagree on order and scope.** It conflicts with four project rules and duplicates each vendor's own chat | [Section 8](#8-rule-conflicts-and-open-decisions) |
| A help chat over a help index | **Agree, with a default that needs no agent.** AIRK has no text generator, so the baseline answer is ranked, cited topics | `airk_help` already answers questions from 116 help documents without an index ([contract](../../../../../crates/airk-mcp/src/help/CONTRACT.md)) |

Three points behind those rows:

1. **The redirect does not follow from the failure.** Bearing's result says nothing about whether a guided workbench helps a person. Workbench v2 is a new bet and needs its own cheap proof before it grows.
2. **Bearing's costliest mistake was breadth before proof:** 52 cases, 172 settings and more than 62,000 lines of case code and tests before one fact reached a real session. Four roles, several agent CLIs, a skill set, a trail and a help index have the same shape. The plan in section 6 builds one slice and sets a use check before each widening.
3. **The truth standard was right and should carry over.** The Bearing reviews rejected every claim that rested on a grammar and accepted claims that rested on a witness: a live line, a command receipt or the session's own events. Workbench v2 shows the person witnessed facts and labels everything else as a candidate.

## 2. What to keep from Bearing

| Keep | Why |
| --- | --- |
| The hook adapters and registration for Claude Code, Codex and Copilot | They are the trail's capture route, and they are proven on live clients |
| Typed command receipts and the Cargo, `dotnet test` and pytest readers | They turn "a command ran" into "3 of 41 tests failed, named" |
| Read observations with line fingerprints, and the end-of-file correction | They record what the agent was actually shown, which is what a novelty filter needs |
| The six rules a fact must pass | They become the rules for what Workbench may state as fact |
| The study tooling: replay harness, opening counter, exposure classifier | They become trail fixtures and the first trail analytics |
| The failure link (Rust) and generated-file ownership | Frozen. Each could become an annotation shown to the person in the trail, where a miss costs nothing |

[hooks.md, section 6](hooks.md#6-what-happens-to-the-bearing-code) gives the full disposition.

## 3. Product thesis

**AIRK stops steering the agent and helps the person steer.**

A person doing software work with an agent has three recurring problems: finding what matters in the repository, telling the agent enough, and knowing what the agent really did. AIRK already answers the first. Workbench v2 answers the other two with a brief the person has reviewed and a trail the agent cannot edit. The roles organize the same six steps around different work.

AIRK itself still generates no text, runs no model beyond its local retrieval models, and writes nothing to a source tree.

## 4. The four role journeys

Every journey uses the same six steps, so the four roles share one implementation and differ in defaults, skills and checks.

| Step | The person does | AIRK contributes |
| --- | --- | --- |
| 1. Frame | States the task and picks the indexes | Index readiness, scope, and a warning when a needed format is not extracted |
| 2. Gather | Reviews evidence and pins what matters | Canonical reads through the existing plan runner, with citations and gaps |
| 3. Brief | Reviews the text the agent will get | A brief built from the pins, the role's skill and a trail digest, with its exact bytes shown |
| 4. Run | Chats with the agent, or runs it in a terminal | MCP tools and skills for the agent; the trail recorded live |
| 5. Check | Compares what the agent said with what it did | The trail, test receipts, citation checks and a list of related places the session never opened |
| 6. Record | Saves the result | A cited export in Markdown or JSON. The person saves it; AIRK does not write to the workspace |

| Role | Main tasks | Gather defaults | Skills | What Check shows |
| --- | --- | --- | --- | --- |
| **Architect** | Map a component; assess the impact of a change; record a decision | Session map, outlines, imports, decision and design statements from documents | `airk-arch-map`, `airk-arch-impact`, `airk-arch-decision` | Boundary files the agent read and did not read; each claim's citation; dated decisions kept apart from current code |
| **Developer** | Fix a bug; make a change; refactor; understand code | `find_code`, `related_code`, covering tests | `airk-dev-change`, `airk-dev-debug`, `airk-dev-review` | Files edited; test runs with counts and failing names; related locations of edited files that the session never opened |
| **QA** | Plan tests from requirements; verify a change; triage a failing run | Requirement and acceptance statements from documents; test catalog; covering tests | `airk-qa-plan`, `airk-qa-verify`, `airk-qa-triage` | Which tests ran, by receipt, against which were planned; requirements with no cited test |
| **Writer** | Draft or update a document; check a document against the source; write release notes | Document facts and passages with original page, slide or sheet locations; code definitions | `airk-doc-draft`, `airk-doc-check`, `airk-doc-notes` | Citations that are current, moved or missing; sentences with no citation |

A role is an entry point, not a mode: the same person moves between them in a day, and no role hides a screen or grants a permission. The role guides already in the help catalog (`role-architect`, `role-developer`, `role-tester`, `role-writer`) become the journeys' step text. [mock-screens.md](mock-screens.md) shows each journey.

The Check step is the product's distinct value. It rests on witnesses only: the agent's statement "all tests pass" sits beside a receipt that says one test command ran and exited 1.

### How the Run step reaches an agent

| Subject | Proposal |
| --- | --- |
| Two ways to run | **In a terminal:** the person copies the brief, and Workbench follows the session through the trail. **In Workbench chat:** an agent host starts the CLI. The first way needs no rule change and ships first |
| The agent host | A part of `airkctl`, used by both clients: the window's `airkctl session` helper in VS Code, and a user-started `airkctl workbench` helper for the web UI. The service never starts an agent |
| One turn | One message starts one run of the CLI in its non-interactive mode, in the workspace folder, with the person's own environment. Stop ends the process tree |
| Adapters | One small adapter for each CLI's input and output stream, probed and pinned by client version |
| Permissions | The CLI's own permission requests are relayed to the person. AIRK approves nothing |
| AIRK tools | The run gets an MCP entry for the local endpoint, with the chat's identity, so its reads use the chat's indexes |
| What AIRK does not do | Plan steps, call a model, start a second agent, or retry a turn on its own |

## 5. Kept, changed and removed

| State | Code or contract | Note |
| --- | --- | --- |
| **Kept** | `crates/airkctl/src/hook.rs` and `hook/` (2,801 lines); `crates/airkctl/src/agents/config/hooks.rs` | The adapter and the hook entries (decisions A4 and A7 of the [agent assistance contract](../../../../../crates/airk-core/src/agent_assist/CONTRACT.md)) |
| Kept | `crates/airk-core/src/agent_assist/receipt.rs` and its readers; `hook.rs`; `locate.rs` | Receipts (A21), the neutral event, folder-to-index resolution (A6) |
| Kept | `find_code`, `related_code`, `covering_tests`, the session map (A1 to A3, A8 to A11, A15) | They stay as tools the agent or the person calls |
| Kept | `crates/airk-core/src/workbench.rs`, `crates/airk-kernel/src/workbench.rs`, `crates/airk-mcp/src/workbench.rs` | The plan and recipe runner drives the Gather step |
| Kept | `packages/admin` management screens; `packages/ui` shared presentation and the generated help manifest | Re-hosted in the new shell |
| Kept | `crates/airk-mcp/src/help/` | Becomes the source of the help index |
| **Changed** | `crates/airk-service/src/service_runtime/agent_hooks.rs` (2,196 lines) | From "compute an addition" to "append a trail event". The reply carries no text |
| Changed | `agent_assist/session.rs` (A5) and `agent-trace.jsonl` (A14) | Replaced by the trail store |
| Changed | `agent_assist/settings.rs` (A14, 172 keys) | Keeps the tools' keys, adds `trail.*`. No migration: the project has no installed base |
| Changed | `crates/airk-core/src/tool_names.rs`, `MCP_TOOLS` | Three tools become eight ([mcp.md](mcp.md)) |
| Changed | `packages/ui/src/navigation.ts`, `MAIN_DESTINATIONS` | Twelve destinations become the v2 set |
| Changed | I2 (`crates/airkctl/src/contract/CONTRACT.md`) and I3 (`crates/airk-https/src/admin_plane/CONTRACT.md`) | New trail reads, chat methods and an event stream. The Admin event stream is `not_yet_served` today |
| Changed | `crates/airkctl/skills/airk-tools/SKILL.md` | It describes seven tools that MCP no longer serves. Replaced by the skill set |
| **Removed** | The 40 prompt-gated cases under `service_runtime/agent_hooks/` (more than 62,000 nonblank lines by the [revised plan's](../../../../history/campaigns/bearing/revised-impl-plan.md) count; the folder holds 76,404 in 145 Rust files, and 53 scenario files) and their decisions A17 to A20, A23 to A63, A65, A67, A72 | Never delivered a fact in a study |
| Removed | `agent_assist/prompt.rs`, `prompt/intent.rs`, `prompt/cue.rs`, `airkctl/src/hook/prompt_context.rs`, the 50 ms probe (A64-W) | The prompt gate |
| Removed | Hook delivery of the map, covering tests and related locations, with its budgets, supplied-fact list and `crates/airk-mcp/src/hook_rank_permit.rs` | Needs decision 5 |
| Removed | `packages/vscode/src/explorerAssistance/` (a separate stdio MCP server for help and drafts) | Its two jobs move to `airk_help` and `workbench_propose` |
| Removed, after parity | The Explorer panel routes and the old Workbench view in `packages/vscode` (`airk.dashboard`, `airk.workbench`) | Each screen is re-hosted first, then its old route is deleted |
| **Frozen** | The failure link (A73), generated-file ownership (A16), bounded Git evidence (A22) | Decide at phase 5 whether each becomes a trail annotation |

## 6. Phases and acceptance checks

Each phase ends with a check on real use. A phase that fails its check stops the plan there.

| Phase | Delivers | Acceptance |
| --- | --- | --- |
| **0. Decide, and one free check** | The decisions in section 8. Ten retained sessions rendered by hand as a trail with claims beside receipts | The owner marks, for each of the ten, whether the trail showed something worth acting on. **Fewer than 4 of 10 stops the plan before any code** |
| **1. Trail** | Hooks record and add nothing. Trail store. `airkctl trail`, the Trail screen, `trail_query` | 20 of 20 live sessions per client produce a trail with its gaps disclosed. Hook output is 0 bytes in every event. Hook latency is no higher than today. CLI, MCP and UI return the same complete result in a parity test. A test proves no path outside an index root is stored |
| **2. Shell and help** | One UI bundle in the web UI and VS Code, hosting the existing screens. Home, Settings, the help index and the help screen | One bundle digest in both builds. A checklist shows every Explorer and Admin destination reachable or deliberately retired. Each help findability question returns its topic in the first three, with a citation. Help answers with an empty catalog |
| **3. Skills and briefs** | The skill set, installed for each client. The Developer journey through all six steps, with the agent in its own terminal and Workbench following by trail | Skill status, install, repair and remove work for each client. Every brief shows its exact bytes and sources. The owner completes 5 real tasks through the journey |
| **4. Embedded chat** (needs decisions 1 to 4) | The agent host in `airkctl`; chat for Claude Code, then Codex and Copilot. The QA, Writer and Architect journeys | One user turn starts one agent run. Stop ends the process tree in 20 of 20 trials. No agent process outlives its host. Each added journey is used on 5 real tasks before the next is built |
| **5. Review and widen** | Decisions on the frozen annotations, more agent CLIs and the remaining skills | Two weeks of the owner's own use, read from content-free usage counts by screen |

Phases 1 and 2 need none of the four rule amendments; they need decisions 5 to 11. Phase 3 adds nothing to that list. Phase 4 needs decisions 1 to 4 and 12.

The live-session checks in phases 1, 3 and 4 run real agent CLIs, which costs a few cents in model calls for each client. That spending needs the owner's authorization when the phase starts.

## 7. Risks

| Risk | Response |
| --- | --- |
| Breadth before proof, as in Bearing | One client, one journey first; a use check ends each phase |
| Pushed context is still unproven | A small, visible packet; the agent pulls the rest; phase 5 reads whether people remove what is attached |
| Agent CLIs change their stream formats, hooks and skill folders | A versioned probe for each client, adapters kept apart, and a fallback to "run it in your terminal" |
| A trail gap is read as "nothing happened" | Every trail view and `trail_query` reply names what the client cannot report ([hooks.md, section 1](hooks.md#1-events-captured-for-each-agent-cli)) |
| The trail holds sensitive detail | Structure only by default; no prompt text, file content or command line unless the person turns that on |
| Any local process can read the trail through `/mcp` | The same exposure the indexes already have since U110. Decision 8 |
| Replacing two UIs at once | Re-host screens in the new shell first; delete old routes afterwards |
| The browser cannot start an agent | A user-started `airkctl workbench` helper hosts it. Without one, the web chat says so and offers the brief |
| Eight tool definitions cost more context than three | Measured in phase 1 as bytes of the tool list; the owner can cut the set |

## 8. Rule conflicts and open decisions

The first four decisions amend a project rule. I assume none of them.

| # | Decision | Conflict or reason | Recommendation |
| --- | --- | --- | --- |
| 1 | May Workbench start and relay an agent CLI? | `CLAUDE.md`: "Do not add agent reasoning, orchestration". The architecture says AIRK does not "run an agent" | Allow one user-driven run per turn, hosted by `airkctl`, never by the service. No planning loop, no agent-to-agent calls, no model routing |
| 2 | May an agent CLI run as a child of an `airkctl` helper? | The one-resident-process rule lists the allowed temporary processes, and this is not one | Add it, owned by the window helper or by a user-started `airkctl workbench` |
| 3 | An agent started from Workbench edits the workspace | Source read-only behaviour | AIRK still writes nothing. The agent keeps its own permission prompts, and chat starts in the client's ask-before-edit mode |
| 4 | The brief goes to the agent's vendor | "No cloud providers". AIRK calls none, but it now assembles what the CLI sends | Accept, with the exact packet shown before each send |
| 5 | Turn off every hook addition, including the map, covering tests and related locations? | The vision names only Bearing's facts | Yes. They stay available as tools |
| 6 | Delete the 40 frozen cases and the prompt layer now? | The revised plan deferred this to its phase 8 | Yes. The branches stay tagged |
| 7 | Grow MCP from three tools to eight? | Reverses part of the 28 November decision that cut MCP to two tools | Yes: two document reads return, three are new |
| 8 | Store index-relative paths and structured events for 30 days, readable by any local process through `/mcp`? | A5 stores no folder and no content today. `/mcp` takes no token | Yes, structure only, with a switch for each index |
| 9 | Help answers without an agent by default? | A chat implies generated prose, and AIRK generates none | Yes. An agent may phrase the answer when the person picks one |
| 10 | Build the help index at install with the ordinary indexer? | Install starts with an empty catalog today | Yes, as a service-owned index outside every project scope |
| 11 | Replace the Explorer and the old Workbench only after each screen is re-hosted? | The 23 November decision made Explorer the complete interface in VS Code | Yes |
| 12 | Which agent CLIs first? | "Any installed agent CLI" has no bound | Claude Code, then Codex and Copilot: the three with hook adapters. Others get the brief and no trail |
