# Make Gemini CLI a full Workbench agent

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

**Cancelled on 14 December 2026 by [decision 135](../../../campaigns/workbench-v2/decisions.md).** AIRK supports Google Antigravity, not Gemini CLI. This note is kept as a record.

Status: scope added by the owner on 13 December 2026 for 1.9.1. It replaces the earlier "MCP client only" decision recorded the same day. No code has changed.

## Decision

In 1.9.1, Gemini CLI becomes a full Workbench agent, alongside Claude Code, Codex, GitHub Copilot, Grok and Google Antigravity. A user who has Gemini CLI installed and signed in can do everything they can with the others:
- find it with Check installed agents;
- choose it in the Workbench agent menu;
- send a reviewed turn with evidence;
- answer its permission requests through Workbench;
- connect it to AIRK's MCP tools.

## What exists today

| Area | State for Gemini CLI | Where |
| --- | --- | --- |
| Installed-agent detection | Not looked for. `ADAPTERS` lists five agents without `gemini`. A Windows path exists but points at `@google/gemini-cli/dist/index.js`, a JavaScript file, not an executable. | `crates/airk-core/src/workbench_owner/inventory.rs:8`, `:74` |
| Workbench launch (ACP) | No client. `Client` covers Copilot, Grok and Antigravity; Claude and Codex have their own modules. | `crates/airkctl/src/workbench/acp.rs:150-175` |
| Capability and billing line | No entry. The capability `match` treats any other id as unreachable. | `acp.rs:823-844` |
| Sign-in check and login command | None. `login_command` has no Gemini case and would panic if Gemini were added to `ADAPTERS` without one. | `crates/airkctl/src/workbench/auth.rs:34` |
| Permission levels | No variant in the permission agent enum. | `crates/airk-core/src/agent_assist/settings/workbench_permissions.rs:56` |
| Display names | Shown raw as `gemini` in Workbench (`agentDisplayName` knows four ids); the CLI knows "Gemini CLI". | `packages/ui/src/workbench/roleSurface.ts:9-12`, `crates/airkctl/src/cli/workbench/chat/live.rs:2578` |
| MCP connection | `airk agents` recognizes Gemini's configuration, but `connect` writes only Claude Code, Codex and VS Code formats. | `crates/airkctl/src/agents/config.rs`, `agents.rs` |
| Activity recording hooks | No hook client. `HookClient` has Claude Code, Codex and Copilot. Gemini CLI has an `AfterTool` hook, so recording is possible. | `crates/airk-core/src/agent_assist/hook.rs:43-47` |
| Agent settings menu | Listed, but with nothing behind it. | `packages/admin/src/AgentProfiles.tsx:18` |

## Work

Follow the Antigravity and Grok adapters, which are the closest pattern: ACP clients with their own startup limits, permission limits and edit witness.

1. **Qualify the CLI first.** Before writing the adapter, run a one-hour scripted probe of the installed Gemini CLI version. It should confirm:
   - its ACP mode: the flag, the transport and session start;
   - how it reports sign-in and its billing route;
   - how its permission modes map to AIRK's levels (Ask before editing, Edit automatically, Full access);
   - that the edit tool behaves correctly in each mode;
   - that approval requests can be relayed;
   - that the process tree tears down cleanly.

   Record the results in the Workbench ledger. This is the "qualify agent CLIs at campaign start" lesson from the 1.9 postmortem. Antigravity's default-mode edits cost a full candidate cycle because they were found late.
2. **Detection.**
   - Add `gemini` to `ADAPTERS`.
   - Replace the JavaScript path with real executable discovery: the npm shim and the user's `PATH`. This is the same fix as cause 1 of [agent-discovery-fix.md](agent-discovery-fix.md).
   - If the CLI is a Node script, decide how the service launches it: through the shim, or through the resolved `node` plus the script, with the path and version recorded.
3. **ACP client.**
   - Add `Client::Gemini`, with its startup limit and destination text.
   - Add the capability entry, the sign-in probe, `login_command` (for example `gemini` then its auth command, as the probe establishes) and the usage hint in `agent_feedback.rs`.
4. **Permissions.**
   - Add the permission agent variant and map Gemini's modes to AIRK levels.
   - Admit only the modes the probe proves safe; Antigravity and Grok ship in Full access only for this reason (decision 80).
   - Sub-agent support follows the probe.
   - **Owner approved on 13 December 2026 (decision 111):** the new enum variant changes a persisted settings shape and the generated TypeScript type.
5. **Edit witness and recording.** Bind Gemini edits to the selected index, as decision 88 does for Antigravity. Add a `HookClient` for Gemini's `AfterTool` hook so activity recording works. Hooks record only; they add nothing to the prompt.
6. **MCP connection.**
   - Teach `airk agents connect` to write Gemini's MCP configuration.
   - Add Gemini to Manual setup, to the hook-maintenance list in the uninstaller, and to the one agent catalog proposed in [agent-discovery-fix.md](agent-discovery-fix.md).
7. **Names.** Use "Gemini CLI" everywhere the agent catalog supplies names: the Workbench picker, Agent profiles, Check installed agents and the terminal.

## Tests

- Inventory: Gemini found through the npm shim, a custom npm prefix, and the user's `PATH`; absent when not installed.
- Capability: signed out shows "Not signed in. Run `<login command>`."; signed in shows its billing route.
- ACP: session start, a turn, Stop, approval relay, and teardown with no leftover child processes. Each runs against a scripted fake and once against the real CLI.
- Permissions: each admitted mode allows or refuses an edit as declared; modes that are not admitted are refused before launch.
- Installed: the 6A agent journeys and the edit witness pass for Gemini on Windows, macOS and Linux, as they do for the other five agents.

## Findings covered

This item comes from the owner's laptop report ([agent-discovery-fix.md](agent-discovery-fix.md), cause 2) and from these audit findings, which [agent-discovery-fix.md](agent-discovery-fix.md) also covers. It adds no new audit IDs.

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| grok-known-02 | Grok | blocker | Check installed agents omits Gemini (`ADAPTERS` has no `gemini`) |
| fable-VWB-24 | Fable | minor | Workbench shows unknown agent ids raw |
| grok-016 | Grok | minor | `agentDisplayName` knows four ids |
