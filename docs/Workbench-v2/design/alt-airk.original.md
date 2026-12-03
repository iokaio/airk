# airk — A common CLI for AI coding agents

This is an exploration of an alternative approach, not for direct use or implementation but as a basis for analysis and discovery of options for AIRK.

**Product:** Ioka · **Executable:** `airk` · **Implementation:** Rust  
**Platforms:** Windows, Linux, macOS  
**Prepared for:** Tyler Jensen, Ioka LLC  
**Revision:** December 2, 2026 · Requirements and implementation plan

## Recommendation

Build a small, familiar terminal interface over the installed **Codex, Claude Code, GitHub Copilot, Antigravity, and Grok** executables. Let any supported CLI act as the orchestrator, delegate to the others, and remain accessible through native pass-through. Keep the everyday vocabulary to **twelve commands**, with `/skills` and `/permissions` as the two additions to the original ten-command design.

Use **global `auto` permissions by default**, with the orchestrator authorized to resolve eligible child requests. Install and maintain Ioka-owned skills automatically while listing each provider's real native skills and preserving user customizations. Display effective provider behavior and session activation state rather than hiding capability differences.

![Proposed airk agent board showing one orchestrator and four workers on different CLIs.](assets/04_agent_board.png)

*Design concept: a single console supervises the user's real agent processes. All mockup identities, versions, results, and readiness indicators are illustrative.*

### Evidence and document status

This is a documentation-led survey as of December 2, 2026, followed by a proposed product and engineering design. Native product facts link to primary sources. The only local CLI inspection was Codex help; no authenticated five-provider compatibility or performance test was performed. Documented features can vary with binary version, account, model, transport, and operating system. Proposed `airk` commands, configuration, event schemas, and screens are design contracts, not existing implementation claims.

This Markdown edition includes eleven console states and two architecture diagrams. Images use relative `assets/` paths; keep that directory alongside this file when opening or moving it. The companion ZIP contains the complete portable document.

## Contents

1. [Recommendation and scope](#1-recommendation-and-scope)
2. [What the five CLIs have in common](#2-what-the-five-clis-have-in-common)
3. [Where their behavior differs](#3-where-their-behavior-differs)
4. [Provider assessments](#4-provider-assessments)
5. [The common interaction contract](#5-the-common-interaction-contract)
6. [Twelve commands with a small everyday vocabulary](#6-twelve-commands-with-a-small-everyday-vocabulary)
7. [A complete cross-provider workflow](#7-a-complete-cross-provider-workflow)
8. [Skills inventory, distribution, and upgrades](#8-skills-inventory-distribution-and-upgrades)
9. [Global permissions and delegated child approvals](#9-global-permissions-and-delegated-child-approvals)
10. [Runtime architecture](#10-runtime-architecture)
11. [Provider adapter contracts](#11-provider-adapter-contracts)
12. [Orchestration and result semantics](#12-orchestration-and-result-semantics)
13. [Switching orchestrators](#13-switching-orchestrators)
14. [Rust code organization](#14-rust-code-organization)
15. [State, configuration, and events](#15-state-configuration-and-events)
16. [Windows, Linux, and macOS](#16-windows-linux-and-macos)
17. [Workspace isolation and authorized integration](#17-workspace-isolation-and-authorized-integration)
18. [Additional workflow requirements](#18-additional-workflow-requirements)
19. [Console colors and visual language](#19-console-colors-and-visual-language)
20. [Console contexts and states](#20-console-contexts-and-states)
21. [Build sequence and release gates](#21-build-sequence-and-release-gates)
22. [Acceptance criteria](#22-acceptance-criteria)
23. [Primary sources](#23-primary-sources)

## 1. Recommendation and scope

Build airk as a standalone Rust application with a familiar conversational prompt, twelve top-level commands, a small agent command family, and a local supervisor that can run any of the five real CLIs as the orchestrator or as a worker. Keep the provider’s agent loop, tools, authentication, and native sessions in that provider’s process.

The common layer should own the user’s workflow: selecting an orchestrator, creating workers, inspecting progress, handling supported questions and approvals, reviewing results, and resuming work. The adapters should translate that workflow into each CLI’s documented interface. A native mode should give users the complete original CLI whenever they need a feature outside the shared interface.

### The product contract

| Decision | Proposed behavior |
| --- | --- |
| A small vocabulary | Twelve canonical commands; natural language for coding work; worker, skill, and permission operations stay within their existing families. |
| Real CLI execution | Launch installed codex, claude, copilot, agy, or grok. Do not substitute a direct model API or a different product. |
| One orchestrator | One real CLI holds dispatch authority for a run. The user can change it with /use. |
| Mixed workers | Each worker has a named task, its own provider session, visible status, and recorded result. |
| Portable core | One Rust binary and Cargo workspace. No GUI, Electron, or mandatory Node/Python runtime for airk itself. |
| Skills for every provider | Inventory native `SKILL.md` bundles; install and maintain Ioka-owned skills automatically. |
| Automatic permissions | Global `auto` by default; the orchestrator can resolve eligible child requests within that policy. |
| Honest capability labels | Supported, partial, unverified, and unavailable are distinct. Account and OS restrictions remain visible. |

### Scope and evidence

All five have official local agent CLIs in the sources reviewed. Antigravity is agy; Grok is the official Grok Build CLI. The survey concerns those products, not Gemini CLI, the older gh copilot extension, or community Grok clients. [O1](https://learn.chatgpt.com/docs/codex/cli) [C1](https://code.claude.com/docs/en/cli-reference) [G1](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference) [A1](https://antigravity.google/download) [X1](https://docs.grok.com/build/overview)

The available Codex binary reported 0.172.0-alpha.2, and its help confirmed exec, resume, app-server, JSONL output, and native modes. No authenticated coding task was executed. The other four products were assessed from current official documentation; this plan does not claim hands-on five-provider compatibility or performance results.

All later implementation details are proposals unless explicitly attributed. Exact versions are implementation inputs, not inferred from a product name or documentation page. Vendor release drift is a first-class adapter concern.

### Naming and decisions carried forward

The executable is **`airk`**. The product and bundled skill publisher remain **Ioka**; bundled skills use the `ioka-` namespace. All shell examples, package entry points, help text, and project-owned configuration use `airk`. There is one executable on Windows, Linux, and macOS.

This revision makes the following requirements part of the release contract: a compact common command vocabulary; any supported provider as orchestrator or worker; real vendor CLI execution and native pass-through; complete provider-aware skill inventory; automatic maintenance of Ioka-owned skills during upgrades; a persistent global `/permissions` control; and automatic handling of eligible child requests by the orchestrator. Missing or partially supported provider capabilities must be visible in the same interface.

## 2. What the five CLIs have in common

The shared interaction pattern is already strong enough to support a small common front end. “Yes” means the native product documents the capability. It does not mean the syntax, side effects, or programmatic transport are identical.

| Native capability | Codex | Claude Code | GitHub Copilot | Antigravity | Grok |
| --- | --- | --- | --- | --- | --- |
| Official local agent CLI | Yes | Yes | Yes | Yes | Yes |
| Windows, Linux, macOS launch | Yes | Yes | Yes | Yes | Yes |
| Conversational coding loop | Yes | Yes | Yes | Yes | Yes |
| Read files, edit, run commands | Yes | Yes | Yes | Yes | Yes |
| Multiline input and history | Yes | Yes | Yes | Yes | Yes |
| Slash commands and completion | Yes | Yes | Yes | Yes | Yes |
| @ file/path references | Yes | Yes | Yes | Yes | Yes |
| ! local shell entry | Yes | Yes | Yes | Yes | Yes |
| Model selection | Yes | Yes | Yes | Yes | Yes |
| Planning workflow | Yes | Yes | Yes | Yes | Yes |
| Saved sessions and resume | Yes | Yes | Yes | Yes | Yes |
| Provider-native subagents | Yes | Yes | Yes | Yes | Yes |
| MCP extension support | Yes | Yes | Yes | Yes | Yes |
| Lifecycle hooks | Yes | Yes | Yes | Yes | Yes |
| Headless structured output | Yes | Yes | Yes | Yes | Yes |
| `SKILL.md`-based skills | Yes | Yes | Yes | Yes | Yes |

Core UX and session evidence. [O2](https://learn.chatgpt.com/docs/developer-commands?surface=cli) [C2](https://code.claude.com/docs/en/interactive-mode) [G1](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference) [A2](https://antigravity.google/docs/cli/reference/) [A3](https://antigravity.google/docs/cli/using/) [X3](https://docs.grok.com/build/modes-and-commands) [X4](https://docs.grok.com/build/keyboard-shortcuts)

Delegation and extension evidence. [O5](https://learn.chatgpt.com/docs/agent-configuration/subagents) [O7](https://learn.chatgpt.com/docs/hooks) [C3](https://code.claude.com/docs/en/sub-agents) [C8](https://code.claude.com/docs/en/hooks) [G4](https://docs.github.com/en/copilot/how-tos/copilot-cli/use-copilot-cli/speed-up-task-completion) [A6](https://antigravity.google/docs/subagents/) [A7](https://antigravity.google/docs/hooks/) [X5](https://docs.grok.com/build/features/subagents) [X7](https://docs.grok.com/build/features/hooks)

Platform evidence. “Launch” is deliberately separate from sandbox coverage. [O6](https://learn.chatgpt.com/docs/windows/windows-sandbox) [C4](https://code.claude.com/docs/en/setup) [G6](https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/install-copilot-cli) [A1](https://antigravity.google/download) [X1](https://docs.grok.com/build/overview)

Skill support is documented by each provider. Discovery, precedence, activation, and permissions are compared separately below. [Codex skills](https://learn.chatgpt.com/docs/build-skills), [Claude skills](https://code.claude.com/docs/en/skills), [Copilot skills](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference), [Antigravity skills](https://antigravity.google/docs/skills/), [Grok skills](https://docs.grok.com/build/features/skills-plugins-marketplaces).

### What airk should standardize

Standardize the intent and outcome: plan this change, use this orchestrator, start this worker, show progress, review this result, resume this run. Preserve ordinary text as an ordinary prompt. Translate supported operations through adapters, and show a clear fallback when a capability is missing. Keep provider-specific command catalogs out of the default help screen.

## 3. Where their behavior differs

| Area | Codex | Claude Code | Copilot | Antigravity | Grok |
| --- | --- | --- | --- | --- | --- |
| Managed transport | App-server<br>JSON protocol | CLI stream;<br>MCP/hooks | ACP<br>preview | ACP | ACP |
| First-party ACP verified | Unverified | Unverified | Yes, preview | Yes | Yes |
| Stream-output flag | exec --json | --output-format stream-json | --output-format json | --output-format stream-json | --output-format streaming-json |
| Approval hosting | App-server requests | Partial; MCP plus hooks | ACP requests | ACP requests | ACP; capability tests required |
| Native delegation UX | /subagents; agent center | Subagents; agents view | /fleet; /tasks | /agents; /swarm; /teamwork | Subagents; dashboard |
| Enter while busy | Steers current turn | Queues; may join at next tool boundary | Mode-dependent controls | Steering available in ACP | Queues by default; configurable |
| Automatic permission policy | Native auto-review | Native `auto` | Assisted approvals; ACP host decisions | Native `auto`, account/platform gates | Native `auto`; transport/identity gates |
| Native Windows sandbox | Documented; host-dependent | No shell sandbox | Requires supported Windows 11 capabilities | Availability-dependent; verify | Not established by reviewed sandbox page |

“Unverified” in the ACP row means no first-party ACP interface was established by the reviewed documentation; it does not rule out community bridges. Transport evidence. [O3](https://learn.chatgpt.com/docs/app-server) [O4](https://learn.chatgpt.com/docs/non-interactive-mode) [C1](https://code.claude.com/docs/en/cli-reference) [G2](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-programmatic-reference) [G3](https://docs.github.com/en/copilot/reference/copilot-cli-reference/acp-server) [A4](https://antigravity.google/docs/ide/extensions/acp/) [A5](https://antigravity.google/docs/cli/headless/) [X2](https://docs.grok.com/build/cli/headless-scripting)

### Differences the common UI must resolve

Shell context. Claude’s ! mode adds output to the conversation. Copilot’s ! mode leaves commands and output outside the conversation. airk should make ! local-only by default and offer an explicit “Attach output” action. Native mode preserves the original behavior. [C2](https://code.claude.com/docs/en/interactive-mode) [G1](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference)

Completion. Antigravity headless mode can soft-deny a tool that needs approval and still exit 0. A successful process exit cannot stand in for an accepted task result or passing checks. [A5](https://antigravity.google/docs/cli/headless/)

Session and model controls. Resume is usually a native operation within one product. Switching between products requires a handoff. Antigravity offers third-party models over ACP only to named supported editors; an airk client should show its actual server-advertised catalog and identify itself accurately. [A4](https://antigravity.google/docs/ide/extensions/acp/)

Containment. Permission prompts, plan mode, worktrees, and OS sandboxing answer different questions. In particular, native Windows launch does not imply equal sandbox enforcement. [C5](https://code.claude.com/docs/en/sandboxing) [G5](https://docs.github.com/en/copilot/how-tos/cloud-and-local-sandboxes/configuring-local-sandbox-settings) [X6](https://docs.grok.com/build/features/sandbox)

The automatic-policy row describes different mechanisms, not identical permission semantics. The global permissions chapter gives the exact mapping, limitations, and source links. In particular, automatic review, a host decision, no-prompt denial, and blanket bypass are different behaviors.

## 4. Provider assessments

### Codex

Codex’s terminal workflow combines conversational work with model and permission selection, a planning command, review, saved chats, and subagent inspection. Its command vocabulary and prompt conventions provide a useful reference for airk. The current shortcuts distinguish steering with Enter from queuing with Tab; airk should choose one consistent rule of its own. [O2](https://learn.chatgpt.com/docs/developer-commands?surface=cli) [O5](https://learn.chatgpt.com/docs/agent-configuration/subagents)

Use codex app-server for managed conversations. Its documented lifecycle includes initialization, thread creation or resume, turns, streamed items, interruption, and approval handling. Use codex exec --json for bounded batch jobs. The local help labels app-server experimental, while the protocol documents stable and opt-in experimental surfaces; support must be tied to a tested CLI version and schema. [O3](https://learn.chatgpt.com/docs/app-server) [O4](https://learn.chatgpt.com/docs/non-interactive-mode)

### Claude Code

Claude offers rich prompt editing, shell mode, resumable conversations, hooks, and specialized subagents. Its current /agents behavior is guidance for agent definitions; background session supervision has a separate agents view. The wrapper should present its own stable /agent screen rather than reproducing an older vendor menu. [C1](https://code.claude.com/docs/en/cli-reference) [C2](https://code.claude.com/docs/en/interactive-mode) [C3](https://code.claude.com/docs/en/sub-agents)

A pure Rust subprocess integration is an officially documented path. Start with one structured CLI invocation per turn, retain the native session ID, and resume it for the next turn. Use the documented MCP permission tool and scoped hooks for supported questions. Rich persistent SDK control messages should remain an experimental, version-pinned option until their contract is established. [C6](https://code.claude.com/docs/en/agent-sdk/overview) [C1](https://code.claude.com/docs/en/cli-reference) [C8](https://code.claude.com/docs/en/hooks)

The permission bridge has real limits: an MCP tool marked as requiring user interaction cannot be approved through --permission-prompt-tool. A supported native handoff is required for such interactions. Native Windows does not provide Claude’s shell sandbox; macOS, Linux, and WSL2 do, and that sandbox covers shell commands rather than all Claude tools. [C9](https://code.claude.com/docs/en/mcp) [C5](https://code.claude.com/docs/en/sandboxing)

### GitHub Copilot

Use the current copilot executable. The terminal includes model selection, plan and execution modes, file and GitHub references, custom agents, and parallel delegation through /fleet. Its /tasks view is a useful precedent for a compact shared worker board. [G1](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference) [G4](https://docs.github.com/en/copilot/how-tos/copilot-cli/use-copilot-cli/speed-up-task-completion)

Use copilot --acp --stdio to drive the actual CLI. ACP is public preview and some tool or reasoning settings are fixed when the server starts. Prefer a process per independently configured worker. Do not substitute the current Copilot SDK v2 without changing the product contract: its documented default is a separate native runtime loaded in-process, not the user’s installed CLI. [G3](https://docs.github.com/en/copilot/reference/copilot-cli-reference/acp-server) [G7](https://github.com/microsoft/copilot-sdk)

### Antigravity

Antigravity now has the official agy CLI, with native installers, a configurable terminal, planning, saved conversations, subagents, and higher-order team workflows. The shared wrapper can use its real agent process without requiring the Antigravity IDE or relabeling Gemini CLI. [A1](https://antigravity.google/download) [A2](https://antigravity.google/docs/cli/reference/) [A3](https://antigravity.google/docs/cli/using/) [A6](https://antigravity.google/docs/subagents/)

Use agy acp for managed interaction. Its ACP documentation covers permissions, session loading, model choices, and steering. Its headless stream is useful for batch work but is not interchangeable with Claude’s control protocol: control_request/control_response and CLI-only slash commands are rejected there. Required approvals can be denied while the process still exits normally. [A4](https://antigravity.google/docs/ide/extensions/acp/) [A5](https://antigravity.google/docs/cli/headless/)

Check the installed release and the capabilities reported to airk. The reviewed download and reference pages expose different version milestones, so they do not establish a single reliable “latest” build. A custom ACP client must also respect the documented restriction on third-party model availability. [A1](https://antigravity.google/download) [A2](https://antigravity.google/docs/cli/reference/) [A4](https://antigravity.google/docs/ide/extensions/acp/)

### Grok

The official Grok Build CLI provides a terminal coding agent, planning and Ask modes, saved sessions, native subagents, hooks, and a dashboard. Enter queues by default; Escape closes menus, while cancellation uses Ctrl+C. Its built-in child types distinguish general work from limited explore and plan agents. [X1](https://docs.grok.com/build/overview) [X3](https://docs.grok.com/build/modes-and-commands) [X4](https://docs.grok.com/build/keyboard-shortcuts) [X5](https://docs.grok.com/build/features/subagents)

Use grok agent stdio for managed ACP interaction. Assistant text arrives in session/update notifications; the prompt response carries completion metadata. For batch work the exact output spelling is streaming-json. The documentation recommends suppressing automatic updates during automated operation; airk should pin and record a tested binary for each attempt. [X2](https://docs.grok.com/build/cli/headless-scripting)

The sandbox documentation describes Linux and macOS mechanisms, is off by default, and limits child-network enforcement to Linux. It does not establish equivalent native Windows containment. airk should report the verified scope, including unknowns, instead of displaying a universal “safe” badge. [X6](https://docs.grok.com/build/features/sandbox)

### What to borrow from Orca

Orca’s orchestration model distinguishes runs, tasks, dispatch attempts, inbox messages, and decision gates, with worktree placement and worker completion authority. Its existing CLI drives an Orca runtime. airk should adopt the durable supervision concepts while making the console a complete standalone interface. Structured chat and terminal views are presentation choices; they do not prove that native conversation state can move between providers. [R1](https://orca.dev/docs/cli/orchestration) [R2](https://orca.dev/docs/cli/overview) [R3](https://orca.dev/docs/agents/native-chat)

## 5. The common interaction contract

Typing airk opens the familiar chat loop in the current project. The prompt identifies the active provider, model when known, working directory, mode, and worker count. Keep completed conversation in normal terminal scrollback. Open the worker board, review screen, and pickers as temporary full-screen views; restore the conversation when they close.

| Input or action | One airk meaning |
| --- | --- |
| Ordinary text | Send work to the selected real CLI. No wrapper model runs first to reinterpret it. |
| Enter while idle | Submit the prompt. Bracketed paste never submits itself. |
| Enter while running | Queue the prompt for the next turn; label it Queued and let the user edit/remove it. |
| Steer action | Offer inside the queue only when the current adapter verifies live steering. Otherwise keep the message queued. |
| Shift+Enter or Alt+Enter | Insert a newline where the terminal supports it. Provide Ctrl+J as the fallback. |
| Tab | Complete a slash command, provider, worker name, or file reference; never overload it with hidden dispatch. |
| @path | Select a file or folder. Attach a bounded snapshot or resource reference with path and content hash. |
| !command | Run in the visible local shell context. Show output locally; Attach output is an explicit separate action. |
| Ctrl+R / Up / Down | Search history and navigate drafts. Keep history scoped to a project by default. |
| Ctrl+C | Cancel the focused running turn. At idle, clear the draft. A second press requests stronger cancellation, with the target named. |
| Escape | Close an overlay or completion menu. It does not silently stop other workers. |
| Ctrl+D or /quit | Exit if idle. With work running, offer Detach, Stop work and exit, or Cancel. |
| External editor | Offer from prompt actions; honor the configured editor with a temporary UTF-8 file and safe argument handling. |

The command vocabulary stays the same in every provider. The selected CLI may implement an action natively, receive a wrapper-supplied planning brief, or require a native handoff. Show that distinction in the action’s details. Planning is a task intent; permissions and sandbox enforcement remain separately labeled.

No required mouse, animation, icon font, or modifier chord. Screen-reader mode uses a linear transcript and explicit state messages. All controls are reachable through words and ordinary keys.

## 6. Twelve commands with a small everyday vocabulary

These twelve commands form the complete default help screen. They are proposed `airk` commands; adapters translate their intent into the selected real CLI. Missing arguments open a picker or the relevant view. Provider-specific commands remain available through `/native`.

| Command | Purpose | Example |
| --- | --- | --- |
| `/help` | Show commands and contextual keys. | `/help` |
| `/use [provider]` | Choose or switch the orchestrator. | `/use claude` |
| `/model [model]` | Choose a model available to the active CLI. | `/model` |
| `/plan [task \| off]` | Enter planning or return to execution. | `/plan Add a cache` |
| `/agent` | Create and supervise workers. | `/agent` |
| `/status [name]` | Show progress, health, effective settings, limits, and diagnostics. | `/status tests` |
| `/review [name \| all]` | Inspect findings, diffs, checks, and integration. | `/review all` |
| `/resume [run]` | Continue a saved run and its provider sessions. | `/resume` |
| `/native [provider]` | Hand the terminal to the real CLI. | `/native grok` |
| `/skills [provider]` | List native and Ioka skills; inspect and synchronize managed bundles. | `/skills claude` |
| `/permissions [mode]` | Inspect or change the persistent global permission policy. | `/permissions auto` |
| `/quit` | Leave the interface with explicit detach/stop behavior. | `/quit` |

### One worker vocabulary

| Agent form | Meaning |
| --- | --- |
| `/agent` | Open the board; select a worker with arrows and Enter. |
| `/agent new NAME PROVIDER "TASK"` | Create a named worker on any supported provider. |
| `/agent open NAME` | Focus its transcript, evidence, or pending request. |
| `/agent send NAME "MESSAGE"` | Deliver a follow-up; report queued, delivered, or scheduled for a resumed turn. |
| `/agent stop NAME` | Stop that worker and its managed descendants. |
| `/agent stop all` | Stop the active orchestrator turn and all managed workers in this run; retain history and workspaces. |

### Skills and permission forms

| Form | Meaning |
| --- | --- |
| `/skills` | List skills for all installed providers in the current workspace. |
| `/skills PROVIDER` | Filter to one provider's actual inventory. |
| `/skills show PROVIDER:NAME` | Inspect the full source, scope, dependencies, and installation/activation state; disambiguate duplicate paths in the picker. |
| `/skills sync` | Reconcile Ioka-owned skills now; the same operation runs automatically on install and upgrade. |
| `/permissions` | Show global requested policy, effective controls, delegation route, and pending changes. |
| `/permissions auto` | Restore the default automatic workflow across orchestrator and workers. |
| `/permissions ask` | Route actions that require approval to the user; do not broaden grants through the orchestrator. |
| `/permissions read-only` | Select the restrictive profile only where the adapter can enforce its advertised scope. |

Retries, attaching output, answering questions, accepting a result, integration, limits, and provider setup are contextual actions. They do not add top-level command families. The canonical provider IDs are `codex`, `claude`, `copilot`, `antigravity`, and `grok`; the Antigravity adapter resolves the real executable `agy`.

Shell equivalents use the same words without the slash: `airk use claude`, `airk skills`, `airk skills sync`, `airk permissions auto`, and `airk agent new`. Machine-only operations such as `airk skills get` serve the runtime bridge and stay out of the default help screen. Unknown slash commands show help and are never silently forwarded to a different interpreter.

## 7. A complete cross-provider workflow

Start in a repository, choose an orchestrator, and ask it to plan. The user can create workers explicitly; the selected orchestrator can also delegate task-relevant work under the run’s policy and worker limit without a second permission step. The task graph is an internal model; daily work should not require task IDs, dispatch IDs, inbox commands, or graph syntax.

```text
airk
/use codex
/skills
/permissions
/plan Add cancellation and clean process shutdown
/agent new design claude "Review the cancellation design"
/agent new tests copilot "Add process shutdown tests"
/agent new pty antigravity "Review terminal resize handling"
/agent new audit grok "Audit process cleanup edge cases"
/agent
/agent open tests
/agent send tests "Include Windows child processes"
/review all
/use claude
Integrate the accepted changes and explain remaining risks.
```

`/permissions` opens the current global setting; it is already `auto` on a fresh installation. `/skills` shows the catalog; Ioka-owned synchronization happens automatically, so these inspection steps are optional.

The names are examples of parallel assignments, not claims that a particular model is best for them. Each worker receives its brief, relevant context, base revision, workspace, and allowed operations. A worker’s output enters the orchestrator’s inbox as a bounded result with links to larger evidence.

### The same interface from scripts

```text
airk agent new tests copilot --task-file tests.txt --json
airk status tests --json
airk skills --json
airk skills sync
airk permissions auto
airk agent open tests --follow --json
airk agent send tests --message-file followup.txt
airk -p --provider codex --task-file task.txt --json
airk native grok -- --no-alt-screen
```

The print flag -p runs one bounded prompt. With --json, stdout contains only versioned JSONL records; diagnostics go to stderr. --task-file and --message-file avoid shell-specific quoting for long text. Native arguments after -- are passed as arguments to the chosen executable, preserving their order and values.

An interactive session is already bound to a run. An external command resolves that binding from an inherited run capability or the current workspace. If several runs match, require a selection or --run rather than silently choosing. The wrapper remains usable without scripting knowledge.

The proposed JSON contract should distinguish completed, failed, cancelled, blocked, and interrupted outcomes. Exit 0 means the requested airk operation completed under its result contract; a provider’s exit code is recorded separately.

## 8. Skills inventory, distribution, and upgrades

**Ioka is the product; `airk` is the executable.** Ioka must expose the skills that each real CLI can use, install its own reusable skills, and keep that bundle current when Ioka updates. This is part of the product, not a separate setup exercise. The shared interface gains only two top-level commands, `/skills` and `/permissions`, bringing the original ten-command vocabulary to twelve. Provider-native commands remain available through native mode.

### The `/skills` experience

Bare `/skills` opens a searchable catalog grouped by provider, with the current orchestrator selected. The user can inspect a skill, open its full `SKILL.md`, see why it is or is not available, and refresh the catalog. The detail view includes supporting files as well as the entry-point Markdown; a skill is a directory bundle, not merely a description string.

| Shared command | Behavior |
|---|---|
| `/skills` | Open the catalog for all five providers, highlighting the current orchestrator. |
| `/skills codex` | Filter to the skills resolved for that provider's current session. |
| `/skills show claude:ioka-worker` | Open the matching skill, including provenance and its actual native invocation. Resolve ambiguity by path or plugin identity in the picker. |
| `/skills reload` | Refresh inventories and request supported native reloads; report sessions that require a new turn or restart. |
| `/skills sync` | Reconcile the installed Ioka-owned bundle with the running Ioka release. Normally automatic; useful for repairing an interrupted update. |

These are proposed Ioka commands. Their subcommands do not add to the twelve-command top-level vocabulary. Selecting a skill invokes it through the provider's supported mechanism; Ioka does not assume that every CLI uses the same slash syntax.

Each catalog entry records the following distinct facts:

| Field | Meaning |
|---|---|
| Provider and launch context | Executable identity/version, working directory, configuration profile, additional roots, and relevant discovery settings. |
| Identity and provenance | Skill name, native invocation, resolved path or remote identifier, source scope, plugin identity, and publisher when supplied. |
| Installed state | Files currently present, Ioka bundle version when owned, content digest, and any local modifications. |
| Effective state | Enabled, disabled, shadowed, conflicting, unavailable, or not yet verified under the provider's current rules. |
| Loaded state | What the live session has confirmed discovering or invoking; record the observed version/digest when available. Use “unknown” when the provider does not expose it. |
| Invocation capabilities | User-invocable, model-invocable, native command name, and supported provider-specific metadata. |

An installed file is not proof that a live agent loaded it. A displayed slash command is not proof that it is enabled for automatic model invocation. Name collisions are retained as separate records instead of being silently merged.

### Provider-specific discovery

The following are current documented integration points. They are adapter inputs, not a promise that one directory scan reproduces every provider's live state.

| Provider | Native sources and distinctions | Inventory and refresh integration |
|---|---|---|
| Codex | Repository `.agents/skills` from the working directory toward the repository root; user `~/.agents/skills`; admin/system sources. Same-name skills can both appear instead of merging. | App-server `skills/list` supports `cwds`, `forceReload`, and per-directory extra roots. `skills/changed` invalidates the cache; `skills/config/write` changes enablement by path. Explicit `skill` input items bind invocation to a known file. [Build skills](https://learn.chatgpt.com/docs/build-skills) [Codex App Server](https://learn.chatgpt.com/docs/app-server) |
| Claude Code | Enterprise, personal `~/.claude/skills`, and project `.claude/skills`; enterprise precedes personal, which precedes project. Plugins use namespaced invocations. Nested directories and added roots affect discovery. | Watches ordinary skill directories; `/reload-skills` refreshes. SDK initialization reports user-invocable skills, omitting model-only skills. Include filesystem candidates and observed live state separately. [Extend Claude with skills](https://code.claude.com/docs/en/skills) [Extend agents with skills](https://code.claude.com/docs/en/agent-sdk/skills) |
| GitHub Copilot | Project `.github/skills`, `.agents/skills`, and `.claude/skills`; parent/project, personal, plugin, extra-directory, and built-in sources have ordered precedence. Project entries precede personal ones, unlike Claude. | `copilot skill list --json` supplies native inventory. `/skills reload` refreshes. ACP command updates report the available invocation surface, not every hidden/model-only skill. [Copilot CLI command reference](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference) [Adding agent skills for Copilot CLI](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-skills) [Copilot CLI ACP server](https://docs.github.com/en/copilot/reference/copilot-cli-reference/acp-server) |
| Antigravity | Repository `.agents/skills` including ancestors; shared user `~/.gemini/config/skills`; plugin sources. The CLI additionally reads `~/.gemini/antigravity-cli/skills` and `~/.gemini/skills`. | `/skills reload` or a new conversation refreshes slash commands. `agy plugin list --json` includes plugin skill names and paths, but is not a complete inventory of loose skills. [Antigravity agent skills](https://antigravity.google/docs/skills/) |
| Grok Build | Repository `.grok/skills` through the repository root; `~/.grok/skills`; enabled plugins; configured `[skills] paths`. Compatibility discovery must follow the installed version's documented settings. | Use confirmed native discovery where exposed and a filesystem resolver otherwise. Do not invent a `grok skills list --json` command or promise live reload without a verified contract. [Skills, plugins and marketplaces](https://docs.grok.com/build/features/skills-plugins-marketplaces) |

For Claude, account-synced and remote skills may not originate in user-maintained local folders; its synced cache is not an installation target for Ioka. Plugin qualification also differs: Claude commonly uses `/plugin:skill`, while Copilot supports `/plugin/skill`. [Extend Claude with skills](https://code.claude.com/docs/en/skills) [Copilot CLI command reference](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference)

### A complete, portable Ioka bundle

Ship four role skills: `ioka-orchestration`, `ioka-worker`, `ioka-review`, and `ioka-handoff`. Their proposed initial portable `SKILL.md` role contracts appear below. Detailed command schemas and release-specific guidance come from the pinned runtime guide described after the templates. Store the source files in the Rust repository and embed or package them with every release; no marketplace connection is required to install the bundled version.

Use a conservative common frontmatter subset: `name` and `description`, lowercase hyphenated names of at most 64 characters, and concise descriptions below 1,024 characters. Provider-specific manifests and optional metadata live in adapter overlays. Avoid shared `allowed-tools` declarations: tool names differ, and in Claude/Copilot this field preapproves tools rather than establishing an exclusive tool boundary. Permissions belong to the runtime policy. [Extend Claude with skills](https://code.claude.com/docs/en/skills) [Adding agent skills for Copilot CLI](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-skills)

The skill text describes how to work with Ioka's proposed bridge. Installing a skill does not itself create a tool, grant a permission, or enable unsupported orchestration. The adapter must separately expose the advertised bridge capabilities and bind them to the current session.

#### `ioka-orchestration/SKILL.md`

```markdown
---
name: ioka-orchestration
description: Coordinate a task through Ioka, delegating bounded work to real CLI workers and integrating their results. Use when this session is the active Ioka orchestrator.
---

# Coordinate work through Ioka

Read the current task, workspace, available providers, worker limits, and
effective permission policy from the Ioka session context. Treat the user's
latest instruction as the task authority. Preserve earlier accepted decisions.

Split independent work into bounded assignments with a clear output, relevant
context, file ownership, and completion criteria. Use the Ioka bridge's advertised
worker operations to create and supervise workers. Select the provider that fits
the assignment and the user's preferences. Do not substitute an unrelated model
API for a requested real CLI.

Maintain one integration owner for overlapping files. Workers may investigate
and propose changes concurrently; reconcile their outputs before presenting a
completed result. Inspect evidence instead of accepting a worker's success label.

In global Auto mode, decide host-exposed child permission requests within the
user-authorized task. Use the exact operation, arguments, target, scope, and
current policy supplied by Ioka. Choose an offered outcome and give a short
reason. Do not change policy, treat a denial as approval, or impersonate a
human-only consent step. Continue independent work when one worker is blocked.

Keep the user informed of material progress and unresolved decisions. Finish
with the integrated result, validation evidence, and any remaining limitation.
If bridge operations are unavailable, report that capability gap accurately.
```

#### `ioka-worker/SKILL.md`

```markdown
---
name: ioka-worker
description: Execute a bounded assignment as an Ioka-managed worker and return evidence to its parent. Use when this session receives an Ioka worker task envelope.
---

# Complete an assigned work item

Read the assignment, parent identity, workspace, owned files, relevant context,
completion criteria, and effective permission policy. Work within that scope.
Ask the parent through the advertised Ioka bridge when a missing decision
materially blocks progress. Continue useful independent work while waiting.

Use the real CLI's available tools. Let the runtime deliver approval requests
to Ioka; do not simulate approval by writing text or switching permission modes.
If an operation is denied, report the reason and pursue a materially different
authorized approach when one exists. Do not retry the same denied operation
through another provider or command spelling.

Preserve concurrent changes outside your assignment. Report overlapping edits
before integrating them. Create descendants only when the task envelope grants
that capability, and keep their work within the delegated scope and budget.

Return a compact result with: outcome; files or artifacts changed; evidence and
checks performed; unresolved issues; and the next useful action. Identify tests
you actually ran separately from tests you recommend. Do not claim that sending
the result means the parent has reviewed or integrated it.
```

#### `ioka-review/SKILL.md`

```markdown
---
name: ioka-review
description: Review another Ioka worker's proposed result against the original task and return concrete findings. Use for independent review before integration.
---

# Review a proposed result

Read the original objective, applicable constraints, proposed changes, and
reported evidence. Examine the actual artifacts and relevant surrounding code
or source material. Prioritize correctness, compatibility, and incomplete user
requirements over stylistic preferences.

Verify meaningful claims with focused checks where practical. Distinguish an
observed defect from an inference and from a question that requires more data.
Do not report hypothetical problems as confirmed findings.

Return findings ordered by impact. For each finding, identify the affected
artifact, explain the concrete consequence, and propose a correction. Report
what you reviewed and what remained outside scope. If no material defect is
found, say so without claiming exhaustive correctness.

Keep review and integration separate unless your assignment explicitly asks
you to make the fixes. Send the result to the assigned parent through Ioka.
```

#### `ioka-handoff/SKILL.md`

```markdown
---
name: ioka-handoff
description: Prepare or consume an Ioka handoff when the orchestrator or worker provider changes. Use to preserve task continuity across real CLI sessions.
---

# Preserve continuity across a provider change

Summarize the user's current objective, accepted decisions, constraints,
completed work, remaining work, workspace base revision, pending changes,
active workers, and useful evidence. Include references to artifacts rather
than copying entire transcripts when a concise description is sufficient.

Record pending questions and approval request identifiers, but do not convert
an approval from one provider into a grant on another. Ioka revalidates any
pending request against the exact operation and current policy.

Exclude credentials and provider-private reasoning. Distinguish observed facts
from assumptions. Explain any capability required by the next step that the
incoming provider does not expose.

When consuming a handoff, verify workspace identity and the relevant artifacts.
Continue the accepted task without repeating completed work. Use the capabilities
and effective permissions actually advertised for the new session. Claim
continuation of the task, not transfer of an inaccessible native conversation.
```

### Installation and update lifecycle

The bundle is installed automatically for discovered, supported CLIs during Ioka setup and reconciled whenever the installed Ioka release changes. A newly detected CLI receives the current bundle at its first Ioka launch. This fulfills the update requirement without asking the user to approve each routine refresh.

1. **Stage a versioned bundle.** Package the full directories, a bundle schema version, release version, per-file hashes, compatible adapter versions, and ownership records. Validate filenames and frontmatter before exposing the bundle.
2. **Choose one installation strategy per provider.** Prefer a supported native user-scope installation or directory registration so the real CLI can discover the skills. Use a provider's plugin/directory mechanism where it preserves namespacing and lifecycle reliably. Do not copy the same skill into every compatibility search directory.
3. **Preserve user content.** Replace only files that Ioka owns and whose prior digest matches the ownership record. Preserve modified copies and unrelated skills; stage the new owned version separately and report any name conflict; do not activate a duplicate merely to outrank a user customization. Do not rewrite project instructions or the vendor's synced caches.
4. **Commit idempotently.** Re-running installation for the same bundle and provider configuration makes no changes. Stage before switching, use an installation lock, and retain a rollback manifest. Use atomic replacement where supported; otherwise use a bounded, rollbackable replacement while new launches are held. Do not require symlink privileges on Windows.
5. **Verify the effective result.** Re-query native discovery when available, then reconcile the filesystem catalog. A name shadowed by a project or personal skill remains visibly shadowed; Ioka does not secretly alter the provider's precedence to win.
6. **Refresh deliberately.** A normal upgrade affects new runs. Keep existing runs on their recorded bundle, including workers they launch later. Only an explicit run migration at a safe boundary uses a supported reload or replacement session; otherwise show pending next run. Keep old assets while retained runs still reference them.

Claude's `--plugin-dir` is a documented **session-only** option; it is useful for isolated managed launches but must not be labeled a persistent native installation. Copilot's `copilot skill add <DIRECTORY>` registers the directory without copying it. These differences belong in adapter implementation and the catalog's scope label. [CLI reference](https://code.claude.com/docs/en/cli-reference) [Copilot CLI command reference](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference)

### Runtime guides and run-pinned activation

Bundle discovery stubs and full guides with Ioka. The stub obtains the exact guide from the run-associated runtime executable or its versioned local service, using the run's immutable bundle identifier. For example, the machine interface may expose `airk skills get ioka-orchestration --bundle <digest> --run <run-id> --json`. This is a proposed Ioka command, not vendor syntax.

The launcher supplies the resolved runtime executable and run identity; it must not rely solely on whichever `airk` appears first on a subsequently changed `PATH`. Retain the versioned guide data needed by resumable runs. New runs use the new bundled version after an upgrade. Existing runs and their newly created workers keep their recorded bundle until explicitly migrated at a safe session boundary. An upgrade does not hot-edit instructions inside an active turn.

Where a provider supports launch-scoped skill locations, use an immutable per-run view. Otherwise use a stable discovery stub that resolves the run's pinned guide. Record the provider limitation if skill-content isolation cannot be guaranteed. Installation writes use staging and atomic replacement where supported; manifest updates record partial failures and are safe to retry. An interrupted update must leave a usable old or new managed file, not a truncated `SKILL.md`.

Orca documents this thin-discovery-stub pattern with runtime-supplied guides and installation freshness. Ioka adopts that idea while maintaining a complete catalog of both its owned skills and existing provider skills. [Orca skills registry](https://orca.dev/docs/cli/skills)

The full role contracts above are source content. An adapter may expose an immutable per-run copy of that content or a small stable `SKILL.md` discovery stub that obtains the corresponding guide through the run-bound `airk skills get` operation. Bootstrap the role explicitly and verify the bridge; do not depend on the model randomly matching a skill description. A skill can be installed outside a managed run, but the stub must report that no active run capability exists rather than starting an unrelated orchestrator.

## 9. Global permissions and delegated child approvals

### One persistent default

**Auto is the persistent default for all Ioka-launched orchestrators and workers.** Ioka stores that choice once and applies it across providers. Switching orchestrators or creating a worker does not reset the setting. Existing sessions receive supported live changes; other changes become effective at the next safe process boundary and are labeled accordingly.

`/permissions` opens a single panel showing the global requested mode and each running session's effective policy. `/permissions auto` restores the default. The other common modes are `ask` and `read-only`. `ask` routes actions that still require approval to the user, disables orchestrator approval of those requests, and selects the provider's verified manual configuration with supported native automatic reviewers disabled. Existing explicit grants remain visible; actions already permitted by those grants need not prompt. If the native reviewer cannot change live, use a supported process boundary and show the change as pending until effective. `read-only` selects a verified restrictive profile with its filesystem, command, network, and external-tool scope displayed. If the requested boundary cannot be enforced, the affected managed launch is unavailable. Planning alone is not a read-only control. Broader provider-specific bypass modes remain visible only in native configuration; the common `auto` mode never selects them silently.

Auto means: allow already-permitted work; use a provider's supported automatic review where available; and let the authorized orchestrator decide residual approval requests exposed to Ioka. It does not mean that every action must succeed or that the wrapper may silently weaken a native restriction.

The panel distinguishes:

| State | What the user sees |
|---|---|
| Requested | `Auto · global · persistent` |
| Applied | The actual native mode, approval reviewer, host routing, and relevant sandbox boundary. |
| Delegation | `Orchestrator decides eligible child requests`, or the specific unavailable bridge. |
| Constraint | An account, platform, administrator, native deny rule, or human-required interaction that limits the requested setting. |
| Transition | `Applied now`, `next turn`, or `restart required`; never display an unapplied mode as active. |

Ioka controls processes it launches and records their effective configuration. It does not rewrite the policy of unrelated CLI processes that the user started elsewhere.

### Native Auto mappings

| Provider | Native implementation to request | Integration qualification |
|---|---|---|
| Codex | Eligible `approval_policy = "on-request"` plus `approvals_reviewer = "auto_review"`. | `never` removes approval requests; it is not automatic review. Native review and host approval are different decision owners, so request only flows the installed app-server actually exposes. [Auto-review](https://learn.chatgpt.com/docs/sandboxing/auto-review) |
| Claude Code | `--permission-mode auto`. | Classifier review can still block or fall back to prompting. In print mode, route exposed prompts to the configured permission MCP tool; without a responder, needed prompts are denied. [Permission modes](https://code.claude.com/docs/en/permission-modes) [CLI reference](https://code.claude.com/docs/en/cli-reference) |
| GitHub Copilot | Interactive `/permissions assisted`; programmatic `--assisted-approval`. | Do not assume the programmatic-only flag is valid for ACP. Managed ACP can use the host callback for requests it receives; report that as Ioka-hosted approval when native assisted mode is not established. [Allowing safe commands](https://docs.github.com/en/copilot/concepts/customizations/allowing-safe-commands) [Copilot CLI programmatic reference](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-programmatic-reference) |
| Antigravity | `--mode=auto` when the installed version, account, and platform support it. | Auto depends on sandbox support. Headless mode can warn and fall back to `default`; Ioka must detect and surface that. Flag support and mode changes in ACP require a tested adapter contract. [Choose an execution mode](https://antigravity.google/docs/cli/modes/) |
| Grok Build | Native `auto` permission mode; use the installed CLI's verified `--permission-mode auto` surface where available. | Auto still honors denials and may require confirmation. Validate hosted approval behavior, client identity, and version before promising ACP delegation; some headless paths deny unresolved requests. [Permissions](https://docs.grok.com/build/features/permissions) [Grok Build permission and safety guide](https://github.com/xai-org/grok-build/blob/main/crates/codegen/xai-grok-pager/docs/user-guide/22-permissions-and-safety.md) |

Antigravity's current Windows Auto requirements include Windows 11 24H2 with the August 2026 update or later; some Linux namespace-restricted hosts also cannot offer the required sandbox. The product remains cross-platform, but this provider feature cannot be promised on every supported OS installation. [Choose an execution mode](https://antigravity.google/docs/cli/modes/)

Copilot `--allow-all` and Claude `bypassPermissions` are broader native choices. Copilot autopilot concerns continuation of work, not the approval reviewer. Ioka must never use these merely to make the Auto badge appear uninterrupted. [Copilot CLI programmatic reference](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-programmatic-reference) [Permission modes](https://code.claude.com/docs/en/permission-modes)

### Approval broker and exact hosting contracts

The user authorizes the orchestrator to approve child requests. Implement this in the runtime, not solely as a prompt instruction. Each child approval is associated with its session, worker task, exact operation, arguments, target, offered choices, policy revision, orchestrator role epoch, expiry, and request identifier. The active orchestrator receives this event and returns a decision through the bridge. Ioka checks that the response still matches the pending request and applies only an offered outcome.

**ACP.** `session/request_permission` supplies `sessionId`, `toolCall`, and `options`. The response chooses an `optionId` actually supplied by the agent:

```json
{
  "jsonrpc": "2.0",
  "id": 5,
  "result": {
    "outcome": { "outcome": "selected", "optionId": "allow-once" }
  }
}
```

The example is valid only when that request offered `allow-once`. Cancellation returns `{"outcome":{"outcome":"cancelled"}}` inside `result`. ACP explicitly permits clients to decide automatically according to user settings. Remembered decisions are owned by the agent; Ioka must preserve their offered scope rather than inventing its own interpretation. [Tool calls and permission requests](https://agentclientprotocol.com/protocol/v1/tool-calls)

Copilot's documented real-process launch is `copilot --acp --stdio`. Its available command notifications are authoritative for commands the session can dispatch. ACP support is preview, so record negotiated capabilities and retain versioned contract fixtures. [Copilot CLI ACP server](https://docs.github.com/en/copilot/reference/copilot-cli-reference/acp-server)

**Claude print-mode MCP bridge.** Launch the real CLI with a loaded MCP configuration and `--permission-prompt-tool mcp__ioka__approve`; `--permission-prompts host` is the documented routing choice. The tool response contains exactly one text block whose text is a JSON decision:

```json
{
  "content": [
    { "type": "text", "text": "{\"behavior\":\"allow\"}" }
  ]
}
```

For denial, that embedded JSON is `{"behavior":"deny","message":"Reason"}`. `updatedInput` is an optional modification of the input; older supported versions require a compatibility treatment. Do not return `structuredContent` for this contract. This documented mechanism permits a Rust MCP server without claiming that an undocumented persistent SDK control stream is a public Rust API. [CLI reference](https://code.claude.com/docs/en/cli-reference) [Permission prompt tool result contract](https://code.claude.com/docs/en/errors#permission-prompt-tool-returned-an-invalid-result)

Approval is separate from asking for missing task information, MCP elicitation, authentication, or provider-required human consent. Claude specifically prevents the permission-prompt tool from approving MCP tools marked `requiresUserInteraction`. A native hard deny may never reach the host. Ioka must identify these outcomes rather than presenting a successful orchestrator approval that the real CLI cannot honor. [CLI reference](https://code.claude.com/docs/en/cli-reference)

### Runtime behavior and fallback

The supervisor's request broker has its own event queue and reserved scheduling capacity. It must not wait for worker completion, a worker concurrency slot, or the ordinary result-delivery queue before recording or resolving a request. Fixed-rule auto decisions can complete directly. Requests needing orchestrator judgment wake its control path and receive priority at a valid turn boundary.

A coordinator wait operation must return an attention event when a child needs a decision, or release the coordinator turn and subscribe for a wake-up. It must not hold a synchronous wait that prevents the same coordinator from answering. Preserve one writer per vendor session; do not solve the deadlock by issuing concurrent turns into a session whose protocol does not support them. User actions and orchestrator actions race through the same atomic resolver, with the losing action receiving the existing decision.

Permission requests and substantive questions are different records. The orchestrator answers worker questions using the user's goal, shared context, and established decisions. Only missing user intent or an external restriction becomes a visible blocker; this design does not introduce a new review gate for ordinary authorized work.

In Auto, resolve ordinary host-exposed requests without prompting the user again. If native automatic review is unavailable but a tested host bridge exists, show `Auto via Ioka` and use the authorized parent. If neither exists, retain the requested global Auto setting, show the effective limitation, and keep only the affected operation blocked or transfer it to native interaction. Do not relabel a failed or stricter fallback as Auto, retry the same denial through a different provider, or silently turn on bypass.

Native mode remains a faithful passthrough to the real CLI. Ioka applies supported startup settings, but a raw PTY does not provide a reliable structured approval bridge. Display `native owns approvals` where appropriate. Return to managed mode for the delegated-approval guarantee; do not infer grant decisions by scraping terminal prompts.

### Implementation limits and verification

Keep the skill registry, bundle installer, and permission broker in reusable runtime modules, independent of the terminal renderer. Provider adapters own native discovery, registration, reload, mode translation, and approval serialization. The UI renders facts from those modules rather than predicting vendor behavior.

Suggested internal records are `SkillIdentity`, `SkillSource`, `InstalledSkill`, `EffectiveSkill`, `SessionSkillObservation`, `BundleManifest`, `RequestedPermissionPolicy`, `EffectivePermissionPolicy`, `PendingApproval`, and `ApprovalDecision`. Preserve native opaque identifiers and raw protocol payloads alongside normalized fields. Unknown fields and unobserved capabilities remain explicit.

Release tests must demonstrate: installation is idempotent; an interrupted update rolls back; modified and unrelated user skills survive; duplicate precedence matches each provider; a worker launched in a worktree gets the correct catalog; a reload cannot falsely claim changed past context; Auto survives restart and provider changes; approvals reach the actual parent without deadlock; cancellation invalidates outstanding decisions; request changes invalidate stale grants; explicit native denials remain denials; and an unavailable mode is visibly reported. Run the filesystem/update and process-boundary cases on Windows, Linux, and macOS.

The remaining implementation uncertainty is concentrated in **version-specific live mode changes, exact approval exposure, and skill reload confirmation**, particularly for Antigravity/Grok ACP and Copilot assisted approval under ACP. Resolve these through small real-CLI contract tests before advertising parity. They do not change the shared command vocabulary or the global Auto default.

### Global policy changes and durable decisions

Changing `/permissions` advances the persistent policy revision across all affected runs. A restrictive change immediately invalidates old Ioka-issued grants for new requests and blocks new affected dispatches. Native automatic reviewers, remembered native grants, and tools without a host callback may still act under the previous effective configuration. Apply a verified live update; otherwise interrupt the affected session and restart/resume under the new policy. Keep the previous effective revision visible until acknowledgment or confirmed process teardown. Already dispatched and in-flight operations cannot be undone, and the transition must not be labeled complete while native enforcement is still pending.

The supervisor resolves each request atomically. The first valid decision wins; a duplicate returns the existing receipt and a conflicting response is rejected. Record exact action arguments and scope, native option ID, request/session/attempt IDs, policy revision, role epoch, issuer, reason, and expiry or use count. Handoff invalidates the old orchestrator's approval authority without changing the child's request identity. Cancellation and request replacement invalidate stale grants.

The orchestrator's own requests have no parent to approve them. Native automatic review or the supervisor's already-authorized fixed policy handles those it can resolve. A request needing judgment beyond that authority becomes a visible user/native decision. Do not make the orchestrator wait on a permission question that only the same blocked turn could answer, and do not secretly substitute another reasoning agent.

## 10. Runtime architecture

![Proposed process topology. A shared supervisor owns managed work; adapters call actual vendor processes. Delegation returns to the same run through a small broker.](assets/airk_architecture.png)

*Proposed process topology. A shared supervisor owns managed work; adapters call actual vendor processes. Delegation returns to the same run through a small broker.*

The supervisor performs deterministic scheduling, lifecycle management, persistence, and permission routing. The selected provider remains the reasoning orchestrator. The TUI and command-line client share the same versioned local IPC API, so a provider’s shell tool can invoke airk without creating an unrelated in-memory run.

Orca supplies the precedent for durable runs and attempt authority. The airk architecture is an original proposal. The shared MCP bridge is a delegation service; it does not replace each provider’s tool permission implementation. [R1](https://orca.dev/docs/cli/orchestration) [T12](https://github.com/modelcontextprotocol/rust-sdk)

## 11. Provider adapter contracts

Use three execution surfaces. Managed mode renders normalized events in airk. Native mode gives the original CLI the terminal. Batch mode consumes structured output for scripts and bounded workers. Preserve raw provider payloads for diagnostics, but never infer approval or completion by scraping terminal paint sequences.

| Provider | Real managed launch | Batch fallback |
| --- | --- | --- |
| Codex | codex app-server --listen stdio:// | codex exec --json "TASK" |
| Claude | claude -p --output-format stream-json --verbose; session resume on later turns | claude -p "TASK" --output-format json |
| Copilot | copilot --acp --stdio | copilot -p "TASK" --output-format json |
| Antigravity | agy acp | agy -p "TASK" --output-format stream-json |
| Grok | grok agent stdio | grok -p "TASK" --output-format streaming-json |

Native command spellings are documented examples; airk supplies the actual prompt, working directory, session configuration, and supported permission controls as separate arguments or structured input. [O3](https://learn.chatgpt.com/docs/app-server) [O4](https://learn.chatgpt.com/docs/non-interactive-mode) [C1](https://code.claude.com/docs/en/cli-reference) [G2](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-programmatic-reference) [G3](https://docs.github.com/en/copilot/reference/copilot-cli-reference/acp-server) [A4](https://antigravity.google/docs/ide/extensions/acp/) [A5](https://antigravity.google/docs/cli/headless/) [X2](https://docs.grok.com/build/cli/headless-scripting)

### Capability discovery before promises

Record the resolved executable path, version, adapter version, host OS, transport, configuration fingerprint, and negotiated protocol. Capability entries need a status and evidence, not a Boolean alone: supported, partial, unavailable, or unverified. Probe features without running a paid model turn unless the user requests a connectivity check.

Track structured turns, resume, fork, cancellation, steering, approval hosting, question hosting, model listing, MCP configuration, usage reporting, native subagent visibility, skill inventory and activation, native automatic review, child approval delegation, live policy updates, and enforcement scope. ACP initialization provides version and capability negotiation, but each provider needs its own conformance profile. Advertise only filesystem or terminal client services that airk actually implements and constrains. [T11](https://agentclientprotocol.com/protocol/v1/initialization)

### Claude’s managed boundary

Use the documented permission-prompt MCP tool and supported question hooks. Its result is one text block containing allow/deny JSON, without structuredContent. Reapply the validated permission mode, MCP and permission-host configuration, and tool/settings restrictions on every per-turn invocation; resume alone does not preserve the permission mode. Unsupported interactions become visible blockers with a native continuation option. [C1](https://code.claude.com/docs/en/cli-reference) [C7](https://code.claude.com/docs/en/errors#permission-prompt-tool-returned-an-invalid-result) [C8](https://code.claude.com/docs/en/hooks) [C9](https://code.claude.com/docs/en/mcp)

An unsupported Claude approval may already have been denied by the CLI. Label it “interaction unsupported; original action did not run,” and never assume a pending dialog can migrate. Native continuation may need an explicit re-request. Keep SDK-internal control experimental and vendor wire types adapter-local.

### Contract extensions for skills and permissions

Keep discovery and control operations separate: `discover_skills`, `prepare_skill_view`, `refresh_skills`, `resolve_permission_policy`, `apply_permission_policy`, and `answer_request`. These are proposed adapter method names. A result includes capability status, evidence, the native mapping, and when it takes effect: immediately, next turn, next process, or unsupported.

Do not infer readiness from successful argument parsing alone. A managed launch records what was requested and what the provider acknowledged or what the tested adapter can establish. If no authoritative acknowledgment exists, report the effective setting as unverified. Preserve native request option IDs exactly and retain raw structured payloads for diagnosis.

## 12. Orchestration and result semantics

A run contains the goal, orchestrator, workers, evidence, and decisions. A task describes work; an attempt is one execution try and may span several CLI invocations. A native session maps to the run and worker; attempts reference it. Record processes and turns separately. Distinguish process state, turn completion, result acceptance, and integration, retaining Orca’s useful task/dispatch distinction. [R1](https://orca.dev/docs/cli/orchestration)

| Internal entity | Required information |
| --- | --- |
| Run | Goal, workspace, active orchestrator, role epoch, policy and limits. |
| Task | Brief, acceptance conditions, dependencies, result state. |
| Attempt / invocation | Attempt and task IDs; provider session reference. Child invocation records hold process, turn, version, timestamps, and exit status. |
| Workspace | Base commit or snapshot, worktree path, branch, changed-file manifest. |
| Message / question | Sender, recipient, attempt, content reference, delivery and acknowledgment state. |
| Approval | Exact request, source provider, attempt, action fingerprint, available choices, resolution. |
| Result / artifact | Summary, files or patch, tests and exit codes, limitations, content hashes. |

### The broker tools

Expose `create`, `inspect`, `send`, `wait`, `complete`, `ask`, and `resolve_request` through a small stdio MCP service. They call the same supervisor API as the console. A shell fallback uses the corresponding airk command or an internal bridge operation. Workers receive only a run-bound capability for their own attempt and explicitly allowed child creation. `resolve_request` is available only to the current orchestrator or an explicitly delegated controller; a worker cannot approve its own action or alter global permissions. Keep one active writer lease per native session.

Default to four airk workers and one level of nested delegation. Hidden native subagents are not necessarily covered by that limit; constrain native nesting where supported and label unknown counts. Reject dependency cycles. Queue ready tasks within the limit, and pause rate-limited providers without changing them automatically.

Creation requests carry an idempotency key. Completion includes both task and attempt IDs, so a late report cannot finish a newer retry. Messages use at-least-once delivery with acknowledgment and deduplication. Long waits are bounded, return pending status, and resume through an event cursor; they do not hold a global dispatch lock.

### What “done” means

A finished turn produces a candidate result. Separate provider-reported checks, observed tool outcomes, and checks rerun by the supervisor. Record changed files and accept results against declared criteria. Acceptance and integration remain separate states; a plausible summary is not proof of a passing check.

### Assignment and follow-up contracts

Assignments include an objective, acceptance criteria, provider/model preference, workspace base, relevant context, permission scope, budget, and expected result. Logical tasks, execution attempts, vendor sessions, and subprocess invocations have separate identities. A retry creates a new attempt; an uncertain delivery is reconciled before any write-producing work is replayed.

Results include outcome, concise findings, changed files or artifacts, validation commands and results, unresolved issues, and the attempt/base identifiers. A completed investigation may successfully report defects; its result is not equivalent to a completed fix. `/agent send` returns whether the message was queued, delivered to a current turn, scheduled for a next turn, or used for a resumable follow-up assignment.

Define completion at two levels: the worker has delivered its assignment, and its selected changes have been integrated into the destination. Integration checks the expected base, preserves unrelated tracked and untracked changes, performs the run's required validation, and records the resulting revision or remaining patch. Follow the configured automatic integration policy when its conditions are met. Conflicts or failed required checks remain explicit unresolved work, not successful integration and not an automatic mandatory user approval screen.

## 13. Switching orchestrators

![Proposed handoff protocol. Observable context moves to a target provider while run identity, workers, and pending approvals remain stable.](assets/airk_orchestrator_handoff.png)

*Proposed handoff protocol. Observable context moves to a target provider while run identity, workers, and pending approvals remain stable.*

The role epoch protects broker authority. It does not revoke a process’s OS access: settle or stop the old orchestrator before transferring authority. Preserve its saved session for later inspection or resume.

### A handoff is visible context, with explicit boundaries

/use is the only command a user needs. At idle it switches immediately after displaying a concise transfer summary; while busy it offers “After this turn” or “Interrupt and switch.” A preview remains available. Do not impose a second confirmation for an ordinary already-requested switch unless an actual data-sharing policy requires it.

| Include in the packet | Keep separate |
| --- | --- |
| Current goal and acceptance criteria | Credentials, secrets, native auth stores |
| User constraints and accepted decisions | Hidden reasoning and model internal state |
| Short visible conversation summary | KV caches and vendor token accounting |
| Workspace base revision and current change manifest | Provider-native permissions and model entitlements |
| Task roster, accepted results, blockers, questions | Opaque provider tools and session objects |
| Global permission revision, delegated authority, pinned skills and instruction sources | Vendor-local policy implementation details |
| Evidence links, test outcomes, unresolved risks | Automatically discovered private files unrelated to the task |

Build the packet from a deterministic manifest plus an optional summarization step. Summary text must not replace evidence links or recorded decisions. If a model produces the summary, record its provider and source range. Bound it to the target’s context budget; keep large transcripts as local artifacts that can be retrieved on demand.

Preflight the target and, where supported, create or resume an idle session without sending a work turn. Atomically transfer the role and increment the epoch, then send the packet and queued work. For a per-turn CLI, commit before launching the work invocation. Stale requests are rejected. Preflight failure keeps the old role; failure after activation becomes an explicit recovery state, with no automatic replay of uncertain actions.

Workers and pending approvals remain with the run and retain their exact identities. The new orchestrator cannot reinterpret an approval. A durable outbox and delivery receipts deduplicate queued messages. If a crash leaves provider acceptance unknown, mark delivery uncertain rather than replaying potentially mutating work.

### Changing the presentation

Bare /native changes who renders the current provider’s interface. /native PROVIDER first performs the normal /use handoff if the provider differs, then opens it natively. Outside a run, airk native simply launches that CLI in the foreground. Use a native resume ID only after compatibility is verified; close the previous writer first. If resume is unavailable, disclose a new native session with a handoff.

Initially, restore the terminal and launch the native child with inherited input/output. Register its owner, process/start identity, and session writer lease. Exit returns to airk; a UI crash leaves an uncertain invocation to reconcile, not an attachable managed job. Persistent PTY attachment can follow, with explicit escape and resize behavior.

The new orchestrator inherits the same global permission ceiling and run-pinned skill bundle. Pending child requests move with the run, but approval authority uses the new role epoch. The old orchestrator can no longer resolve them. A native foreground session only retains automatic orchestration and hosted approval capabilities that its tested control channel actually supports; terminal ownership alone is not a control channel.

## 14. Rust code organization

Retain eight crates. Use `airk` as the binary package and executable; the seven supporting packages use the `airk-` prefix. Skills and permission enforcement are modules within the existing boundaries rather than additional crates.

| Crate | Added or clarified responsibility |
|---|---|
| `airk` | `commands/skills.rs`, `commands/permissions.rs`, shell JSON commands, runtime executable resolution, onboarding, and the `airk` binary. |
| `airk-core` | `skills.rs` for manifest/installation/bundle IDs; `policy.rs` for policy epochs, scoped grants, requests and decisions; `context.rs` for instruction provenance and handoff material; `tasks.rs` for assignment/result contracts. No vendor wire types or terminal rendering. |
| `airk-runtime` | `skills/registry.rs`, `reconcile.rs`, `activation.rs`; `permissions/broker.rs`, `resolver.rs`, `grants.rs`, `control_lane.rs`; effective configuration, tool dependency planning, run authority, scheduler limits, and stop/recovery coordination. This is the sole authority for managed grants and lifecycle transitions. |
| `airk-adapters` | Provider modules plus shared ACP support; each profile implements skill discovery, automatic-policy translation, supported request hosting, configuration injection, and refresh capabilities. Vendor-specific settings, payloads, and restrictions stay here. |
| `airk-tui` | Skill inventory/details, permission policy and effective-mode views, pending refresh indicators, approval/question panels, budget status, and contextual actions within the twelve-command interface. |
| `airk-workspace` | Immutable run context artifacts, workspace ownership, base revisions, change manifests, integration criteria, validation provenance, and conflict state. |
| `airk-store` | Versioned records for skill bundles/installations, configuration snapshots, policy epochs, grants, requests/decisions, attempts, result artifacts, and integration outcomes; transactional event log and migrations. |
| `airk-protocol` | Versioned local IPC and JSON schemas for skills, policy changes, scoped requests, task/results, and diagnostics; MCP delegation tool schemas. Public wire types remain independent of any one vendor protocol. |

Place bundled stubs and guide sources under `bundles/skills/<skill-name>/`; generate a deterministic manifest containing schema version, minimum compatible runtime version, file hashes, dependency declarations, and provider applicability. Put provider/version fixtures under `tests/fixtures/<provider>/<version>/`, cross-platform lifecycle scenarios under `tests/integration/`, and compatibility records under `docs/compatibility/`.

Keep the dependency direction simple: core domain types at the base; storage, workspaces, protocols, and adapters build on them; the runtime composes services; CLI and TUI call the runtime through the same versioned boundary. The UI never edits manifests, grants, or provider configuration directly. The supervisor serializes managed mutations and publishes their outcomes as events, allowing `/skills`, `/permissions`, automation, and recovery to show the same state.


### Dependency choices

Use Ratatui with Crossterm for the full-screen views and an inline viewport; clap for the shell interface; Tokio for async work; portable-pty for later retained terminals; rusqlite for local transactional state; and the official Rust MCP SDK for the broker. Use serde/serde_json for typed messages and TOML for configuration. Resolve compatible versions when implementation starts and commit Cargo.lock. [T1](https://ratatui.rs/concepts/backends/) [T2](https://docs.rs/crossterm/latest/crossterm/) [T3](https://docs.rs/portable-pty/latest/portable_pty/) [T4](https://docs.rs/tokio/latest/tokio/process/index.html) [T5](https://docs.rs/clap/latest/clap/) [T6](https://docs.rs/rusqlite/latest/rusqlite/) [T12](https://github.com/modelcontextprotocol/rust-sdk)

Ratatui documents backend-version compatibility concerns. Ensure the dependency graph uses a compatible Crossterm version. Run blocking database and PTY work on dedicated workers, keeping the async scheduler and UI responsive. [T1](https://ratatui.rs/concepts/backends/) [T7](https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session)

## 15. State, configuration, and events

SQLite is the authoritative local event and state store, with one writer. Commit a transition and its event in the same transaction. Raw provider streams and large artifacts are bounded diagnostic files with indexed references, not a second source of truth. Keep databases on local storage; use the supervisor to mediate other processes.

```toml
# Proposed per-user airk configuration. /permissions updates this global policy.
[session]
provider = "codex"
view = "inline"
theme = "harbor"

[agents]
max_workers = 4
max_depth = 1
workspace = "worktree"

[permissions]
mode = "auto"
child_approvals = "orchestrator"
require_verified_sandbox = false

[skills]
sync = "automatic"
namespace = "ioka"
preserve_modified = true

[integration]
mode = "when-authorized"
require_declared_checks = true

[providers.antigravity]
command = ["agy"]
transport = "acp"
```

Use the platform’s conventional per-user config and data directories. A trusted project may carry .airk/config.toml and worker templates; .airk/worktrees is an optional ignored location shown in the mockups. An external worktree root is also supported. Native CLI credentials and histories remain under their native ownership.

Resolve ordinary presentation and project settings as session overrides, trusted project settings, then user defaults. Permissions have a separate rule: `/permissions` changes the persistent per-user policy for every run controlled by that user's supervisor; projects, workers, and resumed sessions may narrow it but cannot widen it. Organization policy and provider-enforced limits remain ceilings. Record the source of each effective setting.

Use one per-user supervisor authority, with run-specific scopes, or an equivalent coordinated authority if implementation uses more than one supervisor process. A global policy revision must reach all affected active runs and become part of future launches. Apply a restrictive change before issuing another Ioka-hosted grant and block new affected dispatches. Native classifiers, remembered native grants, and unmediated tools remain under the prior effective configuration until a verified update or process teardown. Interrupt and restart/resume when a live update cannot enforce the new boundary; show that transition as pending. Already dispatched or running operations cannot be undone retroactively.

Provider launch arguments, supported configuration overlays, and explicitly Ioka-owned entries apply these defaults. Launching through `airk` does not silently rewrite unrelated native global configuration. Installed Ioka skill stubs can be available in the native CLI outside a managed run, but runtime control tools require a valid run capability. The example `when-authorized` integration policy permits authorized implementation work to complete without a repetitive approval step; a review-only request remains review-only.

### Normalized event envelope

```json
{
  "schema": 1, "seq": 184,
  "run": "r7", "attempt": "a12",
  "provider": "claude", "kind": "approval_requested",
  "data": {
    "request_id": "p9", "scope": "once",
    "policy_revision": 7, "role_epoch": 3,
    "decision_route": "orchestrator"
  },
  "native_ref": "events/a12/000042.json"
}
```

This is a proposed airk schema, not a vendor event. Add provider sequence IDs, timestamps, protocol version, and content hashes in the full contract. Preserve ordering per stream; do not infer causality from timestamps alone. Report unprovided usage as unknown, not zero.

### Configuration provenance and tool dependencies

Every launch produces an inspectable effective configuration: provider executable and version, adapter version, model, transport, working directory, instruction sources, skill bundle, MCP servers, hooks, permissions, environment references, and reload status. Show provenance and redacted values in `/status`. Native credentials remain vendor-owned and must not be copied into the shared context or event log.

Use one shared instruction/context model with source identifiers and provenance: user goal, durable decisions, project instructions, role-specific brief, relevant evidence, and worker result references. Keep it bounded and provide artifact links for large material. Provider-native instruction files continue to have their native meaning; adapters add an Ioka envelope without claiming that all providers share identical precedence rules. Handoff transfers this observable material, not hidden provider state.

Skill manifests declare required tools, MCP servers, executable dependencies, configuration keys, and supported providers. Installation and onboarding resolve these through the configured dependency policy and report available, missing, or incompatible components. A skill is not operational merely because its Markdown was installed. Workers receive the subset of declared tools they need within the parent policy. MCP endpoints and hooks use launch-scoped configuration or explicitly Ioka-owned entries, preserving unrelated settings and avoiding duplicate hook execution.

Record which settings are live, next-turn, or next-launch. Apply the documented refresh path to skills, instructions, tools, hooks, models, and permissions. Do not claim that a resumed provider automatically retained launch settings; reconstruct the validated configuration for each new process invocation.

## 16. Windows, Linux, and macOS

Build the wrapper natively on all three platforms. Provider launch support, CPU architecture, terminal behavior, and sandbox support form separate compatibility rows. WSL is an optional Linux environment, not a hidden requirement or an automatic path translation layer.

| Concern | Windows | Linux | macOS |
| --- | --- | --- | --- |
| Initial target | x86-64 MSVC; Windows 11 baseline; evaluate Windows 10 compatibility separately. | x86-64 GNU baseline; validate distro dependencies. | Apple Silicon and Intel, subject to vendor binary support. |
| Managed transport | Pipes and user-restricted named-pipe IPC. | Pipes and Unix-domain socket IPC. | Pipes and Unix-domain socket IPC. |
| Retained terminal | ConPTY through portable-pty. | Unix PTY. | Unix PTY. |
| Process cleanup | Job Objects, graceful cancel, then group termination. | Process groups; signals; explicit reaping. | Process groups; signals; explicit reaping. |
| Shell entry | Configured PowerShell or CMD; explicit Git Bash/WSL profile if selected. | Configured shell; direct process args for agent launch. | Configured shell, commonly zsh; direct process args. |
| Packaging | Signed executable; later WinGet manifest. | Release archive; later package channels. | Signed/notarized binaries; later Homebrew formula. |

Spawn executables with argument arrays and an explicit working directory. Treat Windows .cmd/.bat shims as a distinct launch case; prefer a verified native binary and test any required launcher quoting. Prompts must never be interpolated into a shell command string. Preserve path spaces, Unicode, CRLF, and non-UTF-8 Unix paths at filesystem boundaries. [T10](https://doc.rust-lang.org/std/process/struct.Command.html)

ConPTY uses synchronous communication channels; service reads and writes on separate blocking workers to avoid deadlocks. Tokio child handles do not guarantee cleanup when dropped. Implement provider interruption, a graceful timeout, escalation to a process group or Job Object, and an awaited final status. [T7](https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session) [T4](https://docs.rs/tokio/latest/tokio/process/index.html) [T8](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects)

Use bounded channels, concurrent stdout/stderr drains, and disk spooling for large transcripts. Coalesce repaint events without dropping approval, completion, or error records. Restore raw mode, cursor visibility, alternate-screen state, and paste settings after normal exit and panics.

ARM64 Windows/Linux builds and additional distro families can follow verified vendor availability. airk itself should not promise a provider binary or sandbox that the provider does not ship.

## 17. Workspace isolation and authorized integration

### Three separate controls

Show task intent, approval policy, and containment separately. “Plan” asks for planning; it does not guarantee zero writes. An approval governs a specific action. An OS sandbox limits what an approved process can do. A worktree isolates code changes and branch activity; it is not an OS sandbox. [G5](https://docs.github.com/en/copilot/how-tos/cloud-and-local-sandboxes/configuring-local-sandbox-settings) [T9](https://git-scm.com/docs/git-worktree)

### Independent edits and authorized integration

Create a separate worktree and branch for each editing worker, recording its base revision. Reviewers may use the same immutable snapshot. A fresh worktree omits uncommitted changes, so capture an explicit source snapshot including selected dirty and untracked files before launching workers. Preserve the user’s checkout and index; do not reset, stash, or commit them implicitly. [T9](https://git-scm.com/docs/git-worktree)

Store tracked patches and selected untracked content in an isolated snapshot with hashes. Exclude credentials and ignored build output unless a setup recipe specifically needs them. Build caches and dependencies need separate, explicit setup; concurrent workers should not share mutable build directories by accident. For a non-Git folder, use a copied snapshot or allow only one editing worker.

Collect the worker diff and verification evidence. Stage accepted patches in an integration worktree in dependency order, detect conflicts, and rerun relevant checks against the combined result. Applying the result to the user checkout requires an unchanged base/content check and authorization from the user's task or integration policy. The default `when-authorized` policy lets the orchestrator finish an implementation task after its declared checks pass; it does not add a mandatory human review step. A request only to investigate or review produces findings rather than modifying the destination. A conflict or failed check becomes unresolved work that the orchestrator can try to resolve within the task. Committing, pushing, and publishing require their own task authorization; automatic tool permissions do not expand the user's goal.

### Accounts and data

Let each vendor CLI perform its own login. Do not extract or replicate provider tokens, spoof a client identity, or assume that an SDK product grants the same subscription access as a local CLI. Redact credentials from logs and handoff previews. Sending context to a new provider follows the user’s selected provider and applicable workspace policy; distribution terms need a release review. [A4](https://antigravity.google/docs/ide/extensions/acp/) [C6](https://code.claude.com/docs/en/agent-sdk/overview)

## 18. Additional workflow requirements

These requirements make the automatic multi-agent workflow dependable without expanding the command vocabulary. `/status`, the worker board, and contextual actions expose them.

### Limits, recovery, and unattended operation

Configure global and per-provider worker limits, maximum delegation depth, deadlines, retry/backoff limits, and optional token or monetary budgets. State whether each limit stops new dispatches, pauses work, or cancels active work. Do not invent cost figures where accounting is unavailable; distinguish unknown usage from zero. Report Ioka-managed workers separately from partially observable provider-native subagents.

Unattended runs use the same auto policy and durable state as interactive runs. Rate limits, required logins, unavailable models, and unresolved questions produce distinguishable states with a recorded next action. Resume reconciles processes, vendor sessions, outstanding requests, and workspace changes before dispatching replacements. A timeout or lost connection is not proof that a process exited. Stop the full managed process tree using the host OS's supported mechanisms and preserve the distinction between stopping, stopped, and unverified.

The shell interface has stable exit codes and machine-readable events for completion, blockage, cancellation, and failure. Leaving the UI does not implicitly cancel a detached run. Budget exhaustion, crash recovery, or a changed policy must not silently switch providers or replay uncertain external side effects.

### Defaults that need explicit semantics

| Requirement | Proposed default or behavior | Where the user sees it |
| --- | --- | --- |
| Concurrency and depth | Four managed workers, one nesting level; per-provider caps can narrow the total. | `/status`, worker board |
| Automatic delegation | Orchestrator may create task-relevant workers within the run policy. | `/agent` |
| Worker timeout and retries | Bounded waits; retry transient read-only operations within configured caps; reconcile uncertain writes before a new attempt. | Worker details, recovery |
| Cost and usage | Optional budgets; report only supplied or defensibly measured usage, with unknown values explicitly unknown. | `/status` |
| Model fallback | Do not silently change provider or model when a limit, entitlement, or outage occurs. Show the alternative as a contextual choice. | `/model`, `/status` |
| Stop behavior | `/agent stop all` cancels active orchestrator work and known managed descendants; report unconfirmed exits. | `/agent` |
| Detach behavior | Leaving the UI can leave work running with the supervisor; the user chooses Detach or Stop when work is active. | `/quit`, `/resume` |
| Successful completion | Assignment accepted against declared criteria; integrated completion separately proves the destination and checks. | `/review` |
| Source visibility | Preserve user constraints, durable decisions, native instruction sources, tool dependencies, and evidence provenance. | `/status`, handoff |
| Offline behavior | Catalog, history, review, and diagnostics still work locally; model work reports unavailable connectivity. | Existing views |

### Stop-all is a durable run transition

Before cancelling processes, `/agent stop all` atomically moves the run to `stopping`. Fence new dispatches and late creation requests, cancel retry/wake timers, suspend queued follow-ups and pending tasks, and invalidate outstanding Ioka-issued action grants. A late worker result may be recorded as evidence but cannot restart scheduling. Then stop known managed processes and record confirmed exits separately from uncertain ones.

Persist paused queued work with its previous state and keep the run `stopped` once managed execution is confirmed stopped. Unknown process status remains visible. Scheduling restarts only through an explicit resume-work action or new authorized user work; merely reconnecting the UI does not restart it. Reconcile uncertain side effects before releasing paused work, preserve completed results, and retain workspaces and history.

### Machine-readable results

Use stable named outcomes in JSONL independently of shell exit-code differences: `completed`, `blocked`, `failed`, `cancelled`, `interrupted`, and `uncertain`. Publish a wrapper exit-code mapping with a reserved range for invocation/configuration errors; retain the native exit code in the event record. Stop, inspect, and request-submission commands report the outcome of that operation, not an invented success for the entire run.

Export a run as a manifest plus redacted transcript, task/result records, configuration fingerprints, referenced artifacts, and validation evidence. Export should be available as a contextual `/status` action and a machine option in the same family. Do not claim exact model replay; the export makes decisions and effects inspectable.

### Onboarding diagnostics

First use discovers installed CLIs and records exact paths, versions, supported transports, authentication state where safely observable, skill roots, and effective automatic permission behavior. It also checks required MCP/tool dependencies and platform-specific process control. Do not launch a paid model turn merely to populate this inventory. `/status` retains the diagnostic details and offers the appropriate native installation/login/continuation path when required.

## 19. Console colors and visual language

Use a palette named Harbor: a dark blue-gray base, sea-glass input accents, violet for the orchestrator role, and conventional amber, green, and red for state. Provider identity remains written as text. A provider never owns the error color, and no status depends on color alone.

| Role | RGB value | Meaning | On base |
| --- | --- | --- | --- |
| Background | #101820 | Terminal canvas | — |
| Surface | #18252F | Selection and panel fill | — |
| Text | #E6EDF3 | Primary content | 15.1:1 |
| Muted | #A7B5C3 | Secondary labels | 8.6:1 |
| Sea glass | #56D6C9 | `airk` prompt, selected command, worker IDs | 10.1:1 |
| Violet | #B6A0F5 | Orchestrator role and handoff | 8.0:1 |
| Amber | #F4C477 | Waiting, permission, unresolved decision | 11.1:1 |
| Green | #8FD694 | Successful check or accepted result | 10.4:1 |
| Red | #F28B82 | Failure, conflict, removed diff line | 7.5:1 |
| Blue | #89B4FA | Active work, path links, additional detail | 8.5:1 |

Contrast values are calculated from the proposed sRGB colors against #101820 using relative luminance; they are design calculations, not terminal measurements. Surface and border fills are not text colors.

Use the user’s terminal font. Cascadia Mono or JetBrains Mono are suitable choices; do not require them or an icon font. The mockups use a modern monospaced fallback. Use bold sparingly for a focused item or a request that needs attention, and show readable labels such as RUNNING, WAITING, DONE, FAILED, and INTERRUPTED.

Support truecolor, 256-color approximations, the user’s 16-color palette, and --color never or NO_COLOR. Provide a light theme using dark ink and darker teal/violet accents. In narrow terminals, stack details and hide secondary columns. Below the full-screen minimum, use the linear view. Keep diffs readable with + and - markers in monochrome.

## 20. Console contexts and states

### A. Starting and discovering providers

![Proposed welcome and /status view. Readiness is illustrative; real output must come from local probes and negotiated capabilities.](assets/01_welcome.png)

*Proposed welcome and /status view. Readiness is illustrative; real output must come from local probes and negotiated capabilities.*

Startup identifies installed executables and the selected orchestrator. Authentication shown as ready requires a real provider status check; otherwise show unknown or login needed. Probe failure for one provider does not stop the others. /status exposes version, path, transport, and the reason a capability is unavailable without crowding the normal prompt.

Do not install or update providers automatically just because they are missing. Offer the official installation or login action in context. Avoid a setup wizard that asks the user to learn all five providers before starting a single conversation.

### B. Conversation, references, and queued input

![Proposed conversation state with file completion and a visible queued follow-up.](assets/02_conversation.png)

*Proposed conversation state with file completion and a visible queued follow-up.*

The transcript gives the user the task, visible progress, and result. The composer retains the draft while tools run. @ completion shows candidate paths; an attachment records the chosen snapshot, rather than changing silently when a background worker edits the file.

While busy, Enter queues. The queue offers edit, remove, and a supported steering action. A background worker’s token stream stays in its own transcript; the main view receives meaningful milestones, questions, failures, and completed results. This keeps multiple agents from overwhelming ordinary conversation.

### C. Switching the orchestrator

![Proposed /use handoff summary. Excluded items and transferred evidence are visible.](assets/03_handoff.png)

*Proposed /use handoff summary. Excluded items and transferred evidence are visible.*

The switch card names the source and destination providers, explains the current boundary, and shows a compact packet summary. The illustrated card is an optional preview; its “Switch” action completes the requested change after the old turn is settled. The packet can be expanded before transfer; the normal case should not require several repetitive dialogs.

The design preserves the task roster and existing workers. It also makes exclusions explicit: native credentials, hidden provider state, and unrelated private material do not become a universal conversation. A failed target launch leaves the previous orchestrator recoverable.

### D. Creating and supervising workers

![Proposed /agent board with one orchestrator and four workers on different CLIs.](assets/04_agent_board.png)

*Proposed /agent board with one orchestrator and four workers on different CLIs.*

The board uses one row per airk worker. Show provider, status, task, and a short blocker or result. Selecting a row opens its transcript and evidence. Native provider subagents may appear beneath it when observed, with a distinct label so users do not mistake them for independently controlled airk workers.

Create uses the same simple grammar in every provider. The orchestrator may create workers through the broker under the same rules. A waiting worker never forces the other workers to stop, and stopping one named worker does not silently cancel the run.

### E. Approvals and user questions

![Proposed residual request under auto: an explicit user-defined publishing rule reserves this action for the human.](assets/05_approval.png)

*Proposed residual request under auto: an explicit user-defined publishing rule reserves this action for the human.*

A request has a named origin, command or tool arguments, scope, and workspace. The screen must make it clear which agent will receive the answer. An affirmative response is scoped to the original request. This example includes a user-defined publishing rule; it is not the default for all commands. Routine eligible approvals proceed automatically or reach the orchestrator, while this exact request remains human-only.

User questions use the same focused panel with choices or free text, but they are not permission grants. When the native adapter cannot host the interaction, show that limitation and a safe continuation path. Do not translate an unsupported choice into an automatic allow.

### F. Results, diffs, and conflicts

![Proposed /review state separating a worker result from successful integration.](assets/06_review_conflict.png)

*Proposed /review state separating a worker result from successful integration.*

Review begins with the result and evidence: changed files, checks actually run, failures, and remaining work. A worker may be done while integration is blocked. Show the conflicting file and selected result without claiming that the combined branch is verified.

Contextual actions offer inspect, accept, reject, or resolve. Integration runs in its own worktree and produces fresh verification evidence. Preserve the worker’s original patch so that a retry or a changed orchestrator can still inspect what happened.

### G. Native pass-through

![Proposed transition screen. The vendor renders the next interface; airk does not imitate it.](assets/07_native_passthrough.png)

*Proposed transition screen. The vendor renders the next interface; airk does not imitate it.*

The transition names the exact executable and arguments. In native mode the vendor owns the keys, commands, appearance, and permission prompts. Background managed workers remain with the supervisor, and their output is not written into the foreground native terminal.

Exit restores the wrapper interface and records the native process outcome. A real native resume is used only when the adapter has validated it. Do not advertise complete semantic observability of an opaque terminal session or pretend that a running structured process can become a TUI in place.

### H. Disconnects and recovery

![Proposed recovery screen with preserved evidence and an explicit decision for the exited worker.](assets/08_recovery.png)

*Proposed recovery screen with preserved evidence and an explicit decision for the exited worker.*

If the UI disconnects, the supervisor retains managed processes and the user can reconnect through /resume. If a provider exits, record the attempt and keep its files, messages, and evidence. Show whether native session resume is supported, a new attempt is required, or the result is uncertain.

If the supervisor itself dies, do not infer task success from an old PID. Reconcile sessions and workspaces, mark uncertain attempts interrupted, and prevent duplicate dispatch. Never automatically replay a write-producing prompt whose previous effects are unknown. Retrying starts a new attempt with its own identity.

### I. Narrow and monochrome terminals

![Proposed compact view with the same command vocabulary and readable monochrome statuses.](assets/09_compact_no_color.png)

*Proposed compact view with the same command vocabulary and readable monochrome statuses.*

Keep the prompt, active provider, current state, and pending decision visible before secondary telemetry. A narrow terminal stacks fields instead of truncating the only useful part of a task description. The user can still create a worker, inspect it, and review results with the same commands.

Support an accessible linear transcript for screen readers and logging. Do not require color to tell a failed check from a completed one. Status changes should be announced once, while high-frequency token updates should not cause repeated screen-reader interruptions.

### J. Skill inventory and upgrade synchronization

![Proposed skills catalog with provider scope, source SKILL.md, managed ownership, installed version, and active-session version.](assets/10_skills_catalog.png)

The catalog includes both existing native skills and Ioka-owned skills. Selecting a row reveals the exact `SKILL.md`, companion files, provider discovery root, dependencies, precedence or shadowing, and the last verification evidence. Names and versions in this mockup are illustrative.

An upgrade can install a new bundle while a running session stays pinned to its current version. The screen distinguishes confirmed activation, activation unknown, and pending next launch. `/skills sync` is an idempotent repair/reconciliation action; ordinary upgrades do this automatically. A modified user copy is preserved and shown as an override.

### K. Global automatic permissions and child decisions

![Proposed global permissions view: requested auto, effective native mode or orchestrator route for each provider, and explicit capability gaps.](assets/11_permissions_auto.png)

The top line is the user's global intent. Each row shows a tested effective mapping or a pending capability check. The illustrated Copilot route uses the orchestrator through ACP; Antigravity is pending account/platform verification; Grok requires a verified identified client for hosted residual requests. These are example states, not compatibility test results.

The decision history identifies whether the native automatic reviewer, orchestrator, or user resolved a request. Policy changes report live, next-turn, or restart-required application. The mockup's publishing restriction is an explicit user override and demonstrates that delegation stays inside the global policy.

## 21. Build sequence and release gates

Build one vertical workflow early: launch a real CLI, stream a turn, apply its effective `auto` mapping, load the pinned Ioka role skill, handle an eligible child request, persist the result, and resume. Then add providers against the same contract. The simple command set remains the release surface.

| Phase | Deliverable | Exit gate |
| --- | --- | --- |
| 0. Compatibility spike | Verify all five actual executables, transports, skill roots, automatic-mode behavior, approval hosting, and supported platform combinations. Capture fixtures. | Publish gaps before promising parity; prove Claude hosted interactions and the ACP identity/mode differences. |
| 1. Shell and state foundation | Twelve-command UI, `/status`, native pass-through, per-user supervisor, IPC, event store, cancellation, and config. | Native argument fidelity, clean process exit, terminal restoration, and global policy propagation work on all three OSs. |
| 2. Skills and managed adapters | Codex app-server, Claude per-turn stream, shared ACP engine with three provider profiles; catalog, immutable bundles, automatic sync, and active-version tracking. | Every advertised adapter handles prompt, stream, failure, cancel, resume, skill loading, and its actual permission semantics. |
| 3. Mixed-provider orchestration | Broker, delegated child decisions, independent approval lane, worker limits, worktrees, task/result contracts, handoff, and authorized integration. | Each provider can orchestrate workers on the other four where its tested capabilities permit; waiting and approval cannot deadlock. |
| 4. Recovery and release | Upgrade/rollback, stopped/uncertain reconciliation, bounded logs, compatibility matrix, packaging, accessibility, and narrow layouts. | Acceptance scenarios pass on supported provider/version/OS combinations; unsupported cells stay explicit. |

The earlier 12–18 engineer-week allowance covered the smaller wrapper scope. Skills reconciliation, global policy propagation, delegated approvals, and version-pinned recovery add material work. Use Phase 0 to produce a revised estimate from working adapters; this document does not turn the earlier allowance into a promise for the expanded scope.

### Release and update policy

Publish a matrix containing `airk` version, provider version, OS, account/model constraints, transport, and verified capabilities. A provider update starts unverified for changed surfaces until the compatibility checks establish support. It may use a constrained managed profile or native pass-through without inheriting an older release's capability label.

Ship `airk` as a signed standalone Rust binary with completions and prerequisite checks. Bundle Ioka skills, their content-addressed manifest, and the compatible guide data. An `airk` upgrade automatically reconciles owned installations, while active runs retain their bundle and executable association. Keep rollback data until no retained run depends on it, subject to retention policy. Never replace a vendor binary during an active attempt.

Users install and authenticate the vendor CLIs separately. Provider installation and updates can be offered through contextual setup actions; missing software does not trigger an unsolicited install. Check redistribution and subscription conditions before shipping vendor software. Remote hosts, a skill marketplace, and persistent raw-PTY multiplexing remain later work.

## 22. Acceptance criteria

Verification should establish the product’s promises. Use deterministic protocol fixtures and fake child processes for the common runtime, then small authenticated smoke tasks against explicitly configured vendor test accounts. Record live compatibility outcomes separately from simulated tests.

| Scenario | Required observable result |
| --- | --- |
| Learn once | A user completes the same plan, worker, status, review, and resume workflow with each provider, using the same twelve-command vocabulary. |
| All five orchestrators | Rotate the orchestrator through the five CLIs; create and inspect a worker on each other provider. |
| Permissions and questions | Native auto review, orchestrator decisions, human-only requests, denial, timeout, unsupported interaction, and hard provider rejection are accurately distinguished. |
| State and side effects | Process exit, turn completion, result acceptance, and patch integration cannot substitute for one another. |
| Handoff | No duplicated work; stale role requests rejected; packet visible; worker and approval identities preserved. |
| Dirty workspace | Tracked and untracked user changes survive; selected snapshot matches worker input; changed bases block integration. |
| Conflict | Two workers edit the same region; integration stops with both patches retained and checks invalidated appropriately. |
| Failure and recovery | UI disconnect, provider crash, supervisor crash, expired auth, and rate limits retain evidence and do not replay uncertain mutations. |
| Terminal fidelity | Unicode, paste, resize, 60/80/120 columns, dark/light/no-color, full-screen children and raw-mode restoration work. |
| Process cleanup | Cancellation reaches known descendants; cleanup reaps them; breakaway or unknown processes are reported. |
| Machine output | JSONL is parseable under partial reads, huge outputs and unknown events; stdout contains no UI decoration. |
| Platform coverage | Test Windows, Linux and macOS separately; publish unsupported cells rather than inferring parity. |

Suggested engineering targets, to be validated on reference machines: input-to-paint under 50 ms at the 95th percentile under a recorded four-worker stream; warm UI startup under 250 ms excluding provider startup; bounded in-memory transcript storage; and zero lost approval or completion events during a stress replay. These are proposed targets, not vendor benchmarks.

Release only when a Windows user can start one familiar prompt, delegate to other real CLIs, review results, switch the orchestrator, and resume after a disconnect without needing a GUI or learning a second workflow vocabulary.

### Added release gates for skills and automatic permissions

| Gate | Required evidence |
|---|---|
| Skill discovery | Correct provider roots and precedence; shared-path deduplication; modified and shadowed copies visible. |
| Skill upgrade | Automatic idempotent update; preserved modified/user files; interrupted-write recovery; old run stays pinned; new run activates the new bundle. |
| Default auto | Each provider's tested effective mapping is shown; routine authorized work proceeds without repeated user prompts; no hidden bypass flags. |
| Delegated approval | Exact child/action scoping; stale-epoch rejection; duplicate/conflicting decisions; provider restriction preserved. |
| Approval liveness | A child request is resolved while the coordinator waits on that child; no second writer enters the same vendor session. |
| Policy change | Live and restart-required updates are distinguished; old Ioka-issued grants cannot authorize new requests; native changes remain pending until verified update or teardown, including remembered native grants. |
| Configuration | Resume reconstructs required settings; tool dependencies and hook effects are verified; credentials are redacted. |
| Worker/result lifecycle | Retry identities, stale result rejection, follow-up delivery states, and worker-complete versus integrated-complete outcomes. |
| Stop and recovery | Stop-all fences queued tasks, retries, wakeups, and late creation before cancelling descendants; no redispatch until explicit resume; honest unknown state and no replay of uncertain writes. |
| Platform parity | The advertised launch, IPC, terminal restoration, permissions, update, and process-control behaviors pass on Windows, Linux, and macOS. |

## 23. Primary sources

Primary documentation checked for this survey on December 2, 2026. Vendor documentation is mutable; implementation must additionally record exact tested binary versions, effective configuration, and captured protocol fixtures. Source identifiers in the original survey remain stable; the skills and permission additions use descriptive links.

| ID | Publisher | Document |
| --- | --- | --- |
| O1 | OpenAI | [Codex CLI](https://learn.chatgpt.com/docs/codex/cli) |
| C1 | Anthropic | [Claude Code CLI reference](https://code.claude.com/docs/en/cli-reference) |
| G1 | GitHub | [Copilot CLI command reference](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference) |
| A1 | Google | [Antigravity download](https://antigravity.google/download) |
| X1 | xAI | [Grok Build terminal overview](https://docs.grok.com/build/overview) |
| O2 | OpenAI | [Developer commands and interactive shortcuts](https://learn.chatgpt.com/docs/developer-commands?surface=cli) |
| C2 | Anthropic | [Interactive mode](https://code.claude.com/docs/en/interactive-mode) |
| A2 | Google | [Antigravity CLI reference](https://antigravity.google/docs/cli/reference/) |
| A3 | Google | [Antigravity CLI settings and tips](https://antigravity.google/docs/cli/using/) |
| X3 | xAI | [Grok modes and commands](https://docs.grok.com/build/modes-and-commands) |
| X4 | xAI | [Grok terminal keyboard shortcuts](https://docs.grok.com/build/keyboard-shortcuts) |
| O5 | OpenAI | [Subagents](https://learn.chatgpt.com/docs/agent-configuration/subagents) |
| O7 | OpenAI | [Hooks](https://learn.chatgpt.com/docs/hooks) |
| C3 | Anthropic | [Create custom subagents](https://code.claude.com/docs/en/sub-agents) |
| C8 | Anthropic | [Hooks reference](https://code.claude.com/docs/en/hooks) |
| G4 | GitHub | [Parallel work with /fleet](https://docs.github.com/en/copilot/how-tos/copilot-cli/use-copilot-cli/speed-up-task-completion) |
| A6 | Google | [Antigravity subagents](https://antigravity.google/docs/subagents/) |
| A7 | Google | [Antigravity hooks](https://antigravity.google/docs/hooks/) |
| X5 | xAI | [Grok terminal subagents](https://docs.grok.com/build/features/subagents) |
| X7 | xAI | [Grok terminal hooks](https://docs.grok.com/build/features/hooks) |
| O6 | OpenAI | [Windows sandbox](https://learn.chatgpt.com/docs/windows/windows-sandbox) |
| C4 | Anthropic | [Advanced setup](https://code.claude.com/docs/en/setup) |
| G6 | GitHub | [Installing Copilot CLI](https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/install-copilot-cli) |
| — | Primary documentation | [Codex skills](https://learn.chatgpt.com/docs/build-skills) |
| — | Primary documentation | [Claude skills](https://code.claude.com/docs/en/skills) |
| — | Primary documentation | [Antigravity skills](https://antigravity.google/docs/skills/) |
| — | Primary documentation | [Grok skills](https://docs.grok.com/build/features/skills-plugins-marketplaces) |
| O3 | OpenAI | [Codex App Server](https://learn.chatgpt.com/docs/app-server) |
| O4 | OpenAI | [Non-interactive mode](https://learn.chatgpt.com/docs/non-interactive-mode) |
| G2 | GitHub | [Copilot CLI programmatic reference](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-programmatic-reference) |
| G3 | GitHub | [Copilot CLI ACP server](https://docs.github.com/en/copilot/reference/copilot-cli-reference/acp-server) |
| A4 | Google | [Antigravity ACP integration](https://antigravity.google/docs/ide/extensions/acp/) |
| A5 | Google | [Antigravity headless mode](https://antigravity.google/docs/cli/headless/) |
| X2 | xAI | [Grok headless execution and ACP](https://docs.grok.com/build/cli/headless-scripting) |
| C5 | Anthropic | [Configure the sandboxed Bash tool](https://code.claude.com/docs/en/sandboxing) |
| G5 | GitHub | [Local sandbox settings](https://docs.github.com/en/copilot/how-tos/cloud-and-local-sandboxes/configuring-local-sandbox-settings) |
| X6 | xAI | [Grok sandbox](https://docs.grok.com/build/features/sandbox) |
| C6 | Anthropic | [Agent SDK overview](https://code.claude.com/docs/en/agent-sdk/overview) |
| C9 | Anthropic | [MCP and required user interaction](https://code.claude.com/docs/en/mcp) |
| G7 | Microsoft / GitHub | [Copilot SDK architecture](https://github.com/microsoft/copilot-sdk) |
| R1 | Orca | [Orchestration](https://orca.dev/docs/cli/orchestration) |
| R2 | Orca | [CLI overview](https://orca.dev/docs/cli/overview) |
| R3 | Orca | [Native chat and terminal surfaces](https://orca.dev/docs/agents/native-chat) |
| — | Primary documentation | [Extend agents with skills](https://code.claude.com/docs/en/agent-sdk/skills) |
| — | Primary documentation | [Adding agent skills for Copilot CLI](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-skills) |
| — | Primary documentation | [Orca skills registry](https://orca.dev/docs/cli/skills) |
| — | Primary documentation | [Auto-review](https://learn.chatgpt.com/docs/sandboxing/auto-review) |
| — | Primary documentation | [Permission modes](https://code.claude.com/docs/en/permission-modes) |
| — | Primary documentation | [Allowing safe commands](https://docs.github.com/en/copilot/concepts/customizations/allowing-safe-commands) |
| — | Primary documentation | [Choose an execution mode](https://antigravity.google/docs/cli/modes/) |
| — | Primary documentation | [Permissions](https://docs.grok.com/build/features/permissions) |
| — | Primary documentation | [Grok Build permission and safety guide](https://github.com/xai-org/grok-build/blob/main/crates/codegen/xai-grok-pager/docs/user-guide/22-permissions-and-safety.md) |
| — | Primary documentation | [Tool calls and permission requests](https://agentclientprotocol.com/protocol/v1/tool-calls) |
| C7 | Anthropic | [Permission prompt tool error contract](https://code.claude.com/docs/en/errors#permission-prompt-tool-returned-an-invalid-result) |
| T12 | MCP | [Official Rust SDK](https://github.com/modelcontextprotocol/rust-sdk) |
| T11 | ACP | [Protocol initialization and capabilities](https://agentclientprotocol.com/protocol/v1/initialization) |
| T1 | Ratatui | [Terminal backends](https://ratatui.rs/concepts/backends/) |
| T2 | Crossterm | [Crate documentation](https://docs.rs/crossterm/latest/crossterm/) |
| T3 | WezTerm | [portable-pty documentation](https://docs.rs/portable-pty/latest/portable_pty/) |
| T4 | Tokio | [Async process management and cancellation](https://docs.rs/tokio/latest/tokio/process/index.html) |
| T5 | Clap | [Command-line argument parser](https://docs.rs/clap/latest/clap/) |
| T6 | Rusqlite | [SQLite integration](https://docs.rs/rusqlite/latest/rusqlite/) |
| T7 | Microsoft | [Creating a Pseudoconsole session](https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session) |
| T10 | Rust | [std::process::Command](https://doc.rust-lang.org/std/process/struct.Command.html) |
| T8 | Microsoft | [Job Objects](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects) |
| T9 | Git | [git-worktree reference](https://git-scm.com/docs/git-worktree) |
