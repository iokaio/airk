# Find every installed agent and show its status in the browser

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

**Decision 112 (owner, 13 December 2026):** the single agent catalog is built in Rust and served to every host, with generated TypeScript types; see [decisions](../../../campaigns/workbench-v2/decisions.md).

The defect was first recorded on 13 December 2026 from the owner's own test, as causes 1 to 4 below. The audit extended cause 4 and added causes 5 to 8.

## What the user sees

The owner installed AIRK 1.9.0 on a Windows laptop where Claude Code, Codex, GitHub Copilot, Grok, Google Antigravity and Gemini CLI are all installed and signed in. In the browser, **Management → Agents → Check installed agents** showed:

| Client | Connection | Sign-in |
| --- | --- | --- |
| Claude Code | Not checked | Not checked |
| Grok | Not checked | Not checked |
| Google Antigravity | Not checked | Not checked |

Above the table: "3 installed agents found." Codex, GitHub Copilot and Gemini CLI are missing. Clicking the button again changes nothing. The **Agent settings** tab on the same page lists all six agents in its Agent menu, so the two tabs disagree.

## Causes

The owner's test showed four separate defects (1 to 4). The UI audit found four more around connecting agents (5 to 8).

### 1. Windows looks only in fixed install folders

`installed_clients` (`crates/airk-https/src/admin_plane/local.rs`) calls `windows_executable` (`crates/airk-core/src/workbench_owner/inventory.rs`). That function checks a short list of fixed paths for each agent and never searches `PATH`:

| Agent | Paths checked on Windows |
| --- | --- |
| Claude Code | `%APPDATA%\npm\node_modules\@anthropic-ai\claude-code\bin\claude.exe`, `%USERPROFILE%\.local\bin\claude.exe` |
| GitHub Copilot | `%APPDATA%\npm\node_modules\@github\copilot\node_modules\@github\copilot-win32-x64\copilot.exe` only |
| Codex | `%LOCALAPPDATA%\Programs\OpenAI\Codex\bin\codex.exe`, two npm vendor paths under `%APPDATA%\npm`, `%USERPROFILE%\.codex\packages\standalone\current\bin\codex.exe` |
| Grok | `%USERPROFILE%\.grok\bin\grok.exe` |
| Google Antigravity | `%LOCALAPPDATA%\agy\bin\agy.exe` |

An agent installed any other way is not found. Examples:
- WinGet, Scoop or Chocolatey installs;
- an npm global prefix other than `%APPDATA%\npm`, as with nvm-windows, Volta, fnm or pnpm;
- an ARM64 build;
- a newer package layout.

On the owner's development workstation all five are found, because they were installed in exactly these folders. On the laptop, Codex and Copilot must have been installed somewhere else. The exact locations still need confirming there (see [Evidence still needed](#evidence-still-needed)).

**Owner report, 13 December 2026:** the agents on the laptop were installed in their default locations, three were listed and none showed as connected. So "installed somewhere else" does not mean an unusual choice by the user: the fixed list probably misses a default location of a supported installer. The exact paths are still unknown. WP-08 must therefore cover the default location of each official install method, not only custom folders.

On Linux and macOS, `path_executable` searches `PATH`, but it uses the service's own `PATH`. A background service started by launchd or systemd usually has a much shorter `PATH` than the user's shell. It often lacks `~/.local/bin`, the npm global folder and `/opt/homebrew/bin`, so those platforms can miss agents in the same way.

The same inventory feeds the Workbench agent picker ("shared by the Workbench picker and Admin" in `inventory.rs`). An agent missing here may therefore also be missing from the Workbench Send menu on that machine. That needs confirming on the laptop.

### 2. Gemini CLI is never looked for

`ADAPTERS` in `inventory.rs` lists five agents: `claude`, `copilot`, `grok`, `agy` and `codex`. `windows_executable` has a path for `gemini`, but `installed` only asks about the agents in `ADAPTERS`, so Gemini CLI is never reported. Meanwhile the Agent settings menu (`agent-settings.json` profiles) offers Gemini CLI, so the page offers settings for an agent it says is not installed. Decide whether Gemini CLI is a supported Workbench agent in 1.9. If it is, add it to `ADAPTERS` and give it a real executable path; its current path points at a JavaScript file, not an executable. If it is not, remove it from the Agent settings menu.

### 3. The browser page can never show Connection or Sign-in

In `packages/admin/src/agents.tsx`, `Connections` gets its Connection and Sign-in values only from the VS Code editor bridge (`editor.connections` and `editor.checks`). In a browser there is no editor, so `connectionOf` and `checkLabel` always return "Not checked", whatever the button does. In the browser the button only runs `workbench.client_inventory`, which lists installed programs and checks no connection or sign-in. The heading and the button label promise more than the browser page can deliver.

The two hosts also label the button differently: "Check installed agents" in the browser, "Check installed agents and sign-in" in VS Code (`agents.tsx:494-496`). The VS Code page's own gaps (no login command in the Sign-in cell, and buttons disabled without a reason) are in [vscode-management-fix.md](vscode-management-fix.md).

### 3a. The VS Code button is always refused, and the page hides it

**Owner report, 13 December 2026:** in VS Code 1.9.0 on the laptop, clicking **Check installed agents and sign-in** appears to do nothing.

Every click fails:
- The button runs `airk workbench clients` through the long-lived session (`runAgentCommand`, `packages/vscode/src/airkctl/agents/management.ts`). `Command::needs_native_owner` includes `Clients`, so the session refuses it with `workbench_owner_unverified` ("Workbench requires its private native owner channel.").
- `agentView` (`packages/vscode/src/editorWebview/management.tsx`) uses only successful `workbench.clients` results. It shows a failure only for `agents.list`. The refusal reaches only **Technical details**.

Reproduced on 13 December 2026 on the development workstation with AIRK 1.8.234: the same request over `airk session` was refused in about 15 ms, while `airk workbench clients --output json` run directly returned all five agents. The 1.9.0 source has the same routing.

The existing page test (`packages/vscode/scripts/management-dom.test.mjs`) supplies a ready-made successful result, so it never ran the command.

**Fix (WP-08).**
1. Run the check through the verified one-shot route that the skill and permission commands already use.
2. Show progress while it runs, and show a failure beside the button with a next step.
3. Test the button's request against a real `airk` process, not a supplied result, and show that the test fails on the 1.9.0 routing.
4. Check every other VS Code command sent through the session against the commands that need the owner channel, and add a test that fails when one is routed wrongly.

### 4. Agent dropdowns list different agents

The owner noticed that some agent dropdowns list three agents and others list all six. AIRK keeps at least four separate agent lists, each written out by hand:

| Where | Agents listed | Source |
| --- | --- | --- |
| Agents → Agent settings → Agent profiles, Agent menu | Claude Code, Codex, GitHub Copilot, Grok, Google Antigravity, Gemini CLI (6) | `agents` in `packages/admin/src/AgentProfiles.tsx` |
| Agents tab in VS Code, Client menu for Connect, Repair and Disconnect | Claude Code, Codex, GitHub Copilot (3) | hard-coded `<option>` elements in `Connections`, `packages/admin/src/agents.tsx` |
| Installed-agent check and the Workbench agent picker | Claude Code, GitHub Copilot, Grok, Google Antigravity, Codex (5) | `ADAPTERS` in `crates/airk-core/src/workbench_owner/inventory.rs` |
| `airk agents` configuration recognizer | Codex, Claude Code, VS Code / GitHub Copilot Chat, Gemini CLI, Google Antigravity, Cursor, Roo Code, JetBrains Junie (8; no Grok) | `Agent` in `crates/airkctl/src/agents/config.rs` |

The Client menu has only three entries because `airk agents connect` can write only three configuration formats: Claude Code's `.mcp.json`, Codex's `.codex/config.toml` and VS Code's `.vscode/mcp.json`. That is a real limit, but the page never explains it. A user who sees Grok in one menu and not the next assumes AIRK lost it.

The audit found many more hand-written lists than the four above. Every one of these was checked in the source:

| Where | Agents listed | Source |
| --- | --- | --- |
| Agent profiles, Agent menu | 6: claude, codex, copilot, grok, agy, gemini | `agents` in `packages/admin/src/AgentProfiles.tsx:18` |
| Agents → Manual setup tabs | 4: Claude Code, Codex, VS Code / Copilot, Other MCP clients | `CLIENTS` in `packages/admin/src/agents.tsx:197-204` |
| Agents table display names | 7 ids, including `vscode` and `copilot` both as "GitHub Copilot"; any other id shows as "Installed agent" | `CLIENT_NAMES` in `agents.tsx:301-304` |
| Agents → Client menu (Connect, Repair, Disconnect) | 3 | hard-coded options, `agents.tsx:505-507` |
| Agents → Activity recording menu | 3: claude, codex, copilot | `agents.tsx:583-585`, `HookClient` type at `agents.tsx:540` |
| Workbench agent picker display names | 4: claude, codex, copilot, grok; others shown raw, so Antigravity is "agy" | `agentDisplayName` in `packages/ui/src/workbench/roleSurface.ts:9-12` |
| VS Code notifications and repair messages | 8, no Grok; Antigravity's id here is `antigravity`, not `agy` | `agentLabels` in `packages/vscode/src/serviceExtension.ts:55-58` |
| VS Code **Connect Coding Agent…** quick pick | 3: Claude Code, Codex, VS Code / GitHub Copilot Chat | `connectAgent`, `serviceExtension.ts:507-509` |
| VS Code repairable agents | 3: claude, codex, copilot | `serviceExtension.ts:359` |
| VS Code `airk agents` wrapper client type | 3: claude, codex, vscode | `Client` in `packages/vscode/src/airkctl/agents/index.ts:13` |
| `airk agents connect` clients | 3: Claude, Codex, Vscode | `Client` in `crates/airkctl/src/agents.rs:172-177` |
| Terminal Workbench display names | 6 | `agent_name` in `crates/airkctl/src/cli/workbench/chat/live.rs:2571-2581` |
| Sign-in commands | 5; any other id reaches `unreachable!` | `login_command` in `crates/airkctl/src/workbench/auth.rs:28-37` |
| Hook clients | 3: claude-code, codex, copilot | `HookClient` in `crates/airk-core/src/agent_assist/hook.rs:43-47` |
| Windows uninstaller hook cleanup | 3: claude, codex, copilot | `MaintainHookEntries` in `installers/windows/airk-service.iss:440-445` |
| Installed-agent inventory | 5 searched (`ADAPTERS`), 6 with Windows paths | `crates/airk-core/src/workbench_owner/inventory.rs` |

Some short lists reflect real limits:
- `airk agents connect` writes three configuration formats.
- Activity hooks exist for three clients (`HookClient`), so the uninstaller's three hook clients are currently complete. One auditor's claim that it leaves other agents' hooks behind does not hold today. It is still a fourth copy of that list, in Pascal.

Other differences are plain drift:
- Antigravity is `agy` in one list and `antigravity` in another.
- Copilot is `copilot` in some lists and `vscode` in others.
- Display names differ between the hosts.
- `login_command` would panic if Gemini CLI were added to `ADAPTERS` without it.

The fix is one shared agent catalog that lists every agent once with what AIRK can do for it:
- whether AIRK can find it installed;
- whether it can launch it from Workbench;
- whether it can connect it to AIRK;
- whether it can manage its permissions and skills.

Each menu then filters that catalog. Where a menu leaves an agent out, it says why, for example "Grok and Google Antigravity connect through their own settings. See Manual setup." The catalog belongs in the Rust contract and reaches TypeScript through the generated types, not as another handwritten list.

### 5. A connected agent still cannot read until a default scope is saved

An MCP agent's unscoped reads return `scope_required` until the user saves a folder default with `airk scope default`, or the agent passes explicit `index_ids`. `SCOPE_REQUIRED` is defined in `crates/airk-core/src/service_http.rs:237`. The VS Code README lists this under Known limits (`packages/vscode/README.md:111`).

Nothing in the connect flow mentions it:
- **VS Code.** **Connect Coding Agent…** ends with "<client> is configured for <folder>." and an **Open Agents** action (`connectAgent`, `serviceExtension.ts:494-516`). It does not offer to save the folder as a default, does not say a running agent must be restarted, and does not say how to check the connection.
- **Browser Agents page.** It says nothing about this either.
- **Workbench.** The Workbench infers its scope from the window, so its own searches work. That makes the agent's refusal more surprising.

A new user who indexed a folder and connected an agent gets a refusal on the agent's first read.

### 6. VS Code's MCP registration offers AIRK to Copilot only after a hidden per-window choice

`provideDefinitions` (`packages/vscode/src/serviceExtension.ts:520-535`) returns an empty list unless all of these hold:
- the workspace is trusted;
- the setting `airk.mcp.registrationEnabled` is on (it defaults to `true`);
- the service is ready;
- the workspace-state key `airk.vscodeMcp.provide` equals the current install id.

Only one command sets that key: **VS Code / Copilot MCP Controls**, with its choice "Make AIRK available to Copilot" (`manageVscodeMcp`, `serviceExtension.ts:536-548`). The setting's description says it will "Offer AIRK collections through VS Code's MCP registration provider" and does not mention the per-window choice. A reinstall changes the install id and silently turns the choice off.

After the user chooses, nothing reports whether a definition is now offered, or which gate blocks it. Copilot Chat simply sees no AIRK server, with no explanation in the Agents page or the walkthrough.

### 7. Browser Agents pages send the user to VS Code

In browser Management, the agent pages are mostly read-only, and they send the user to VS Code without naming the terminal command that does the same:

- **How to connect an agent** says only "In VS Code, open AIRK Management and choose Agents. Select your client and the workspace folder it should read, then review the connection." (`ConnectCard`, `packages/admin/src/agents.tsx:123-128`). It also says "Use Workspaces", while the sidebar calls the page "Workspace switching". Connect, Repair, Disconnect and Activity recording render only with the VS Code editor bridge (`agents.tsx:503`). The browser page never says that `airk agents connect --client <name>` exists, or that the snippets under **Manual setup** are the browser's way to connect.
- **Local agent connection** shows a badge ("Ready: agents can connect now.") or "Connection status unavailable." and **Refresh**, with no next step (`EndpointCard`, `agents.tsx:152-192`). The address an agent needs is hidden in the collapsed **Manual setup** section, and each snippet sits behind a second **Technical details** disclosure (`agents.tsx:651`).
- **Agent settings** are read-only in the browser (`readOnly={browser}`, `packages/admin/src/app.tsx:456`). Their only explanation is a collapsed "How to change agent settings" with "In the VS Code Command Palette, open AIRK Management. Choose Agents, then Agent policy settings." (`ReadOnlySettings`, `packages/admin/src/settings.tsx:355-363`). The page gives no terminal command.
- **Record settings, usage and local scoring** follow the same pattern. Those pages are covered in [browser-management-pages-fix.md](browser-management-pages-fix.md). The Evidence desk's "Turn it on in Agent settings" refusal, which leads to the read-only Agent settings page, is covered in [evidence-desk-actions-fix.md](evidence-desk-actions-fix.md).

### 8. Agent profiles at service level does nothing

**Agent profiles** at service level is rendered without a project (`<AdminAgentProfiles />`, `app.tsx:456`):
- It shows an Agent menu of six agents that does nothing, because **Check skills and permissions** renders only with a project or the editor bridge (`AgentProfiles.tsx:127-129`).
- Below it is "Open the project with its Workbench helper running to review skills and permissions." (`AgentProfiles.tsx:136`).
- **Find a project helper** (`AdminAgentProfiles`, `AgentProfiles.tsx:178-201`) only lists project spaces, then links to "Manage profiles in this project". It never checks whether a helper is running, and never explains what a helper is or how to start one (`airk workbench --web`).
- A failed profile action shows "AIRK could not complete the profile action. Check the selected agent and try again." (`AgentProfiles.tsx:132`), with the actual error only under **Technical details**.

## Proposed fix

1. **Search the user's `PATH` as well as the fixed folders on Windows.** Read `PATH` from the user's environment (registry `HKCU\Environment` plus the system value), not just the service process's own. Accept `.exe` files and the npm `.cmd` shims, and resolve a shim to the program it launches. Keep the fixed folders as a fallback.
2. **On Linux and macOS, also search the user's login-shell `PATH`** and the usual user folders (`~/.local/bin`, the npm global `bin`, `/opt/homebrew/bin`, `/usr/local/bin`), not only the service's `PATH`.
3. **Show what was searched.** When an agent is not found, its row should say "Not found" and the technical details should list the folders checked. Then a user can see why, and can name the location in a setting if needed.
4. **Gemini CLI becomes a full Workbench agent (owner decision, 13 December 2026; cancelled on 14 December by decision 135, discovery stays).** Add it to `ADAPTERS` and the one agent catalog, and replace the JavaScript path with real executable discovery. The adapter, sign-in, permission and recording work is in [gemini-workbench-agent.md](gemini-workbench-agent.md).
5. **Make the browser page honest, or make it complete.** Either:
   - (a) drop the Connection and Sign-in columns in the browser and label the button "Find installed agents"; or
   - (b) add a service read that checks each found agent's AIRK connection and sign-in status, so the browser shows the same results as VS Code.

   Option (b) is the larger change. It needs a contract decision because it adds an operation.
6. **Use one agent catalog for every menu** (cause 4). Each menu filters it by capability and explains any agent it leaves out.
7. **Check the Workbench picker** on the same machine after the fix: every agent found on the Agents page must be offered under Send.
8. **Replace every list in the cause 4 tables with the catalog.**
   - One Rust-owned catalog row per agent: id, display name, executable candidates, whether `airk agents connect` supports it, hook support, sign-in command, sign-in check, and Workbench modes.
   - Generate the TypeScript from it, through the approved schema-to-TypeScript path.
   - Use one id per agent (`agy` or `antigravity`, `copilot` or `vscode`), with any aliases recorded in the catalog.
   - `login_command` returns an explicit "no sign-in command" value instead of `unreachable!`.
   - The installer calls one Rust command to remove hooks for every hook client, instead of listing them in Pascal.
   - Add a test that fails when a new literal agent list appears in `packages/` or `crates/`.
9. **Finish the connect flow with a working scope** (cause 5).
   - After **Connect Coding Agent…** succeeds, offer **Save this folder as the default scope**, which runs the existing scope-default operation.
   - Say "Restart <agent> so it reads the new configuration, then ask it which folders AIRK can search."
   - When a `scope_required` refusal reaches Workbench or Management, show the same action.
   - Name the step in the walkthrough's "Connect a coding agent".
10. **Make the Copilot registration visible** (cause 6).
    - On VS Code's Agents page, show "GitHub Copilot in this window: On / Off" with a switch that runs `manageVscodeMcp`.
    - Under the switch, list whichever gate blocks the provider: workspace not trusted, `airk.mcp.registrationEnabled` off, service not ready, or a reinstall cleared the choice.
    - After a change, read back whether a definition is now offered, and report it.
    - Reword the setting's description to say the per-window choice is also needed.
11. **Give the browser Agents pages a terminal route** (cause 7).
    - **Connect.** Replace `ConnectCard` with "Connect from VS Code (AIRK: Connect Coding Agent…) or run `airk agents connect --client <name>` in the project folder. For other agents, copy a snippet below."
    - **Endpoint.** Show the endpoint URL with **Copy** in `EndpointCard`. When it is unavailable, add a link to **Service and recovery**.
    - **Snippets.** Show them directly under each **Manual setup** tab, with **Copy**, not behind **Technical details**.
    - **Agent settings note.** Expand `ReadOnlySettings`' "How to change agent settings" and add the exact `airk` command beside the VS Code route. The existing VS Code route there (`settings.tsx:361`) is correct: VS Code's Agents page has a collapsed section named "Agent policy settings" (`packages/vscode/src/editorWebview/management.tsx:224-229`).
12. **Remove the inert Agent profiles menu at service level** (cause 8).
    - `AdminAgentProfiles` loads the project list on mount and shows each project with **Manage agent profiles**. It does not render `<AgentProfiles />` without a project.
    - Replace "helper" with the command: "Profiles are managed through the project's Workbench. Run `airk workbench --web --project <id>` and keep it open."
    - Use the shared helper-readiness card from [agent-chat-readiness-fix.md](agent-chat-readiness-fix.md), and show the profile action's real error message rather than only the generic sentence.

## Tests

- Inventory unit tests with injected folders and `PATH` values: an npm shim under a custom prefix, a WinGet link, an agent present only on the user's `PATH`, and an agent absent everywhere. The expected results are written out in the test, not taken from `ADAPTERS`.
- A test that every agent menu takes its entries from the shared catalog, and that each agent a menu leaves out has a stated reason. The expected lists for each menu are written out in the test.
- An Admin test that the browser page never shows "Not checked" for a column it cannot check.
- An installed check on a machine where Codex and Copilot were installed outside the fixed folders: all agents are listed, and the Workbench picker offers them.
- A source scan test that fails when a new literal list of agent ids appears outside the catalog and its generated output.
- A VS Code test: after a successful connect, the notification offers **Save this folder as the default scope**, and accepting it calls the scope-default operation for that folder.
- A VS Code test of the Copilot switch: with each gate set in turn (untrusted, setting off, service not ready, install id changed), the Agents page names that gate, and `provideDefinitions` returns no definition.
- Admin DOM tests: the browser **How to connect an agent** card contains the `airk agents connect` command; `EndpointCard` shows the URL with **Copy**; `AdminAgentProfiles` without a project renders the project list and no Agent menu.
- An owner-approval screenshot gallery of the changed browser Agents page and VS Code Agents page before implementation.

## Evidence still needed

On the laptop, run this in PowerShell and add the output to this file:

```powershell
Get-Command codex, copilot, gemini -All -ErrorAction SilentlyContinue | Format-List Name, Source
```

Also save the **Technical details** JSON from the Agents tab after clicking **Check installed agents**, and note whether the Workbench Send menu offers Codex and Copilot.

## Owner decisions

1. **Gemini CLI** (cause 2). **Decided by the owner, 13 December 2026:** a full Workbench agent in 1.9.1; see [gemini-workbench-agent.md](gemini-workbench-agent.md).
2. **Browser Connection and Sign-in columns** (cause 3): option (a) or (b)?
3. **Browser changes to agent settings.** Keep the browser read-only for agent policy and connections, and add only the terminal route (this plan)? Or add Admin operations for these changes, which needs a contract decision?

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| grok-known-02 | Grok | blocker | Browser Connection and Sign-in always "Not checked"; fixed folders; no Gemini; four lists (recorded in this note) |
| OPUS-054 | Opus | major | Inventory and Connection columns (recorded in this note) |
| grok-049 | Grok | major | Browser button and table promise sign-in checks they cannot make |
| fable-SHR-01 | Fable | major | At least twelve hand-written agent lists, not four |
| AGY-UI-02 | Antigravity | major | Five divergent hand-written agent lists |
| OPUS-039 | Opus | minor | Activity recording has its own agent menu; browser omits connect actions without saying why |
| AGY-VS-07 | Antigravity | major | `airk agents connect` and its VS Code wrapper support only three clients |
| fable-VSX-10 | Fable | minor | Connect quick pick is hand-written; success message gives no next step |
| AGY-IN-05 | Antigravity | minor | Uninstaller hard-codes three hook clients (complete today, but a duplicate list) |
| grok-011 | Grok | blocker | Connected MCP agents get `scope_required` until a default scope is saved |
| ASTRA-038 | Astra | major | Copilot MCP choice can yield no definitions with no explanation |
| SOL-024 | Sol | major | Per-window Copilot opt-in invisible; provider gates silent |
| fable-VSX-06 | Fable | major | Registration setting defaults on, but a hidden per-window choice is also needed |
| grok-041 | Grok | major | No in-UI explanation when Copilot cannot see AIRK |
| fable-BMG-01 | Fable | major | Browser agent, settings, record and usage pages send the user to VS Code with no command |
| grok-004 | Grok | major | Browser Connect card and Agent settings point only to VS Code |
| AGY-BM-08 | Antigravity | major | Endpoint URL hidden; snippets behind a second disclosure; "Workspaces" name mismatch |
| fable-BMG-10 | Fable | minor | Local agent connection card shows no address and no next step |
| OPUS-040 | Opus | minor | Browser Agent settings read-only; only a collapsed VS Code instruction says why |
| AGY-BM-04 | Antigravity | major | Service-level Agent profiles menu does nothing; error text generic |
| fable-BMG-03 | Fable | major | Inert Agent menu and "Find a project helper"; "helper" never explained |
| SOL-004 | Sol | major | "Find a project helper" is a project chooser; helper launch never explained |
| ASTRA-012 | Astra | minor | "Find a project helper" lists projects without checking any helper |
| COP-M05 | Copilot | major | Agent profiles offer actions before helper availability (fix shared with agent-chat-readiness-fix.md) |
