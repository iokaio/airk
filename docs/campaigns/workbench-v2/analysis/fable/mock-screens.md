# Mock screens

> **The mocks this document refers to were removed on 1 December 2026.** The Workbench v2 mocks are now the single set in [`design/ui-mocks.md`](../../design/ui-mocks.md). The removed files remain in Git history at commit `77af87a80`. Links below to mock files no longer resolve.


Ten static mocks, each one self-contained HTML file with inline styles, no scripts and placeholder data. Open them in a browser; they follow the system's light or dark setting. They show layout and wording, and they are not evidence of behaviour.

## 1. The screens

| Screen | Mock | Web UI | VS Code | What it shows |
| --- | --- | :---: | :---: | --- |
| Home and role picker | [home.html](../../design/ui-mocks.md) | Yes | Yes | The four roles, work in progress, index and agent state |
| Architect journey | [journey-architect.html](../../design/ui-mocks.md) | Yes | Yes | Step 2, Gather: component map, dated decisions, dependents with fact or candidate basis, gaps |
| Developer journey | [journey-developer.html](../../design/ui-mocks.md) | Yes | Yes | Step 5, Check: the agent's report beside the trail, and related places the session never opened |
| QA journey | [journey-qa.html](../../design/ui-mocks.md) | Yes | Yes | Step 3, Brief: requirements with their tests, the exact text the agent receives, what did not fit |
| Writer journey | [journey-writer.html](../../design/ui-mocks.md) | Yes | Yes | Step 5, Check: each sentence beside its cited source and that citation's state |
| Agent chat | [chat.html](../../design/ui-mocks.md) | With a helper | Yes | The transcript, a relayed permission request, a pending proposal, and the Trail and Context panels |
| Trail | [trail.html](../../design/ui-mocks.md) | Yes | Yes | Sessions, one session's events, and what the client cannot report |
| Help chat | [help.html](../../design/ui-mocks.md) | Yes | Yes | A question answered with cited help topics and links to the screens they describe |
| Settings | [settings.html](../../design/ui-mocks.md) | Yes | Yes | Agents, skills and indexes |
| Chat in the VS Code sidebar | [vscode-sidebar.html](../../design/ui-mocks.md) | | Yes | The narrow layout, and a table of what differs between the hosts |

Screens with no mock:

| Screen | Content |
| --- | --- |
| Step 1, Frame | The task text, an index picker with readiness, and a warning when a needed document type is not extracted |
| Step 6, Record | The cited result as Markdown or JSON, with the trail summary. The person saves it; the web UI downloads it |
| Evidence search | The existing guided Search with the old Workbench's commands and recipes, unchanged in behaviour |
| Settings › Service, Storage, Activity | The existing management pages, re-hosted as they are |

## 2. The flow

1. **Home.** The person picks a role and an activity, or continues earlier work.
2. **Frame, Gather, Brief.** The journey collects evidence and builds the brief. The right-hand panel holds the pins and the byte budget throughout.
3. **Run.** The person either sends the brief in **Agent chat** or copies it for an agent in a terminal. In both cases hooks record the session and the chat's side panel follows it.
4. **Check.** The journey reads the trail and shows it beside what the agent reported.
5. **Record.** The person exports the result.

Trail, Help and Settings are reachable from every screen. A chat can also start from Home with no journey; it then has a scope, an agent and no step.

## 3. One implementation for two clients

Explorer already mounts the Admin application inside VS Code through a native session bridge, so the pattern exists. Workbench v2 makes it the rule.

| Part | Proposal |
| --- | --- |
| The application | One Preact application in `packages/ui`: every screen, the navigation and the presentation logic |
| The browser host | `packages/admin` shrinks to the entry page, the sign-in session and the transport over the browser management contract (I3) |
| The editor host | `packages/vscode` supplies one webview view, as a wide editor panel or a narrow sidebar, and the transport over the window's `airkctl session` (I2) |
| The seam | One host interface, grown from today's [`ApiPort`](../../../../../packages/ui/src/apiPort.ts): calls, an event stream, and a list of capabilities |
| Capabilities | `openSource`, `editorBuffers`, `agentHost`, `saveFile`. A screen asks for a capability and never checks which host it is in |
| Native side | Every read goes to the same canonical handler through either transport. Neither host implements a read |
| Proof | One bundle digest in both builds, and the transport parity test in [mcp.md, section 7](mcp.md#7-parity) |

The web UI needs two things it lacks today. The first is an event stream on I3 for live trail and chat updates, which the Admin pages report as not yet served. The second is an agent host: a browser cannot start a program, and the service must not start one, so the person runs `airkctl workbench open`. That command starts a helper, opens the page, and ends with the page. Without it the chat screen offers the brief to copy, and everything else works.

## 4. What replaces what

| Today | In Workbench v2 |
| --- | --- |
| Explorer › Overview | Home |
| Explorer › Search, Code, Documents, Evidence | Evidence search, and the Gather step |
| Explorer › Review | The Check step of the Developer and QA journeys |
| Explorer › Strategies: Library, Studio, Planner | Gather recipes, the Brief step, and Home's list of work in progress |
| Explorer › Indexes and Agents; Admin › Agents | Settings › Indexes, Agents and Skills |
| Explorer and Admin › Activity, Service, Storage, Usage, Logs | Settings › Service, Storage, Activity, unchanged |
| Explorer and Admin › Help | Help |
| The Workbench view: composer, transcript, sessions | Evidence search for reads; Agent chat for conversations |
| The Suggestions Inbox | Pending proposals in the chat and the Check step |

Each row is moved before its old route is deleted. The parity checklist of phase 2 lists every existing destination and its new place, as the Explorer design did for the Service Console.
