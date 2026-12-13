# Find every installed agent and show its status in the browser

Status: defect recorded on 13 December 2026 for 1.9.1. No code has changed. The owner approves the fix before work starts.

## What the user sees

The owner installed AIRK 1.9.0 on a Windows laptop where Claude Code, Codex, GitHub Copilot, Grok, Google Antigravity and Gemini CLI are all installed and signed in. In the browser, **Management → Agents → Check installed agents** showed:

| Client | Connection | Sign-in |
| --- | --- | --- |
| Claude Code | Not checked | Not checked |
| Grok | Not checked | Not checked |
| Google Antigravity | Not checked | Not checked |

Above the table: "3 installed agents found." Codex, GitHub Copilot and Gemini CLI are missing. Clicking the button again changes nothing. The **Agent settings** tab on the same page lists all six agents in its Agent menu, so the two tabs disagree.

## Causes

There are four separate defects.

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

On Linux and macOS, `path_executable` searches `PATH`, but it uses the service's own `PATH`. A background service started by launchd or systemd usually has a much shorter `PATH` than the user's shell. It often lacks `~/.local/bin`, the npm global folder and `/opt/homebrew/bin`, so those platforms can miss agents in the same way.

The same inventory feeds the Workbench agent picker ("shared by the Workbench picker and Admin" in `inventory.rs`). An agent missing here may therefore also be missing from the Workbench Send menu on that machine. That needs confirming on the laptop.

### 2. Gemini CLI is never looked for

`ADAPTERS` in `inventory.rs` lists five agents: `claude`, `copilot`, `grok`, `agy` and `codex`. `windows_executable` has a path for `gemini`, but `installed` only asks about the agents in `ADAPTERS`, so Gemini CLI is never reported. Meanwhile the Agent settings menu (`agent-settings.json` profiles) offers Gemini CLI, so the page offers settings for an agent it says is not installed. Decide whether Gemini CLI is a supported Workbench agent in 1.9. If it is, add it to `ADAPTERS` and give it a real executable path; its current path points at a JavaScript file, not an executable. If it is not, remove it from the Agent settings menu.

### 3. The browser page can never show Connection or Sign-in

In `packages/admin/src/agents.tsx`, `Connections` gets its Connection and Sign-in values only from the VS Code editor bridge (`editor.connections` and `editor.checks`). In a browser there is no editor, so `connectionOf` and `checkLabel` always return "Not checked", whatever the button does. In the browser the button only runs `workbench.client_inventory`, which lists installed programs and checks no connection or sign-in. The heading and the button label promise more than the browser page can deliver.

### 4. Agent dropdowns list different agents

The owner noticed that some agent dropdowns list three agents and others list all six. AIRK keeps at least four separate agent lists, each written out by hand:

| Where | Agents listed | Source |
| --- | --- | --- |
| Agents → Agent settings → Agent profiles, Agent menu | Claude Code, Codex, GitHub Copilot, Grok, Google Antigravity, Gemini CLI (6) | `agents` in `packages/admin/src/AgentProfiles.tsx` |
| Agents tab in VS Code, Client menu for Connect, Repair and Disconnect | Claude Code, Codex, GitHub Copilot (3) | hard-coded `<option>` elements in `Connections`, `packages/admin/src/agents.tsx` |
| Installed-agent check and the Workbench agent picker | Claude Code, GitHub Copilot, Grok, Google Antigravity, Codex (5) | `ADAPTERS` in `crates/airk-core/src/workbench_owner/inventory.rs` |
| `airk agents` configuration recognizer | Codex, Claude Code, VS Code / GitHub Copilot Chat, Gemini CLI, Google Antigravity, Cursor, Roo Code, JetBrains Junie (8; no Grok) | `Agent` in `crates/airkctl/src/agents/config.rs` |

The Client menu has only three entries because `airk agents connect` can write only three configuration formats: Claude Code's `.mcp.json`, Codex's `.codex/config.toml` and VS Code's `.vscode/mcp.json`. That is a real limit, but the page never explains it. A user who sees Grok in one menu and not the next assumes AIRK lost it.

The fix is one shared agent catalog that lists every agent once with what AIRK can do for it:
- whether AIRK can find it installed;
- whether it can launch it from Workbench;
- whether it can connect it to AIRK;
- whether it can manage its permissions and skills.

Each menu then filters that catalog. Where a menu leaves an agent out, it says why, for example "Grok and Google Antigravity connect through their own settings. See Manual setup." The catalog belongs in the Rust contract and reaches TypeScript through the generated types, not as another handwritten list.

## Proposed fix

1. **Search the user's `PATH` as well as the fixed folders on Windows.** Read `PATH` from the user's environment (registry `HKCU\Environment` plus the system value), not just the service process's own. Accept `.exe` files and the npm `.cmd` shims, and resolve a shim to the program it launches. Keep the fixed folders as a fallback.
2. **On Linux and macOS, also search the user's login-shell `PATH`** and the usual user folders (`~/.local/bin`, the npm global `bin`, `/opt/homebrew/bin`, `/usr/local/bin`), not only the service's `PATH`.
3. **Show what was searched.** When an agent is not found, its row should say "Not found" and the technical details should list the folders checked. Then a user can see why, and can name the location in a setting if needed.
4. **Settle Gemini CLI** as described above, so the Agents and Agent settings tabs list the same agents.
5. **Make the browser page honest, or make it complete.** Either:
   - (a) drop the Connection and Sign-in columns in the browser and label the button "Find installed agents"; or
   - (b) add a service read that checks each found agent's AIRK connection and sign-in status, so the browser shows the same results as VS Code.

   Option (b) is the larger change. It needs a contract decision because it adds an operation.
6. **Use one agent catalog for every menu** (cause 4). Each menu filters it by capability and explains any agent it leaves out.
7. **Check the Workbench picker** on the same machine after the fix: every agent found on the Agents page must be offered under Send.

## Tests

- Inventory unit tests with injected folders and `PATH` values: an npm shim under a custom prefix, a WinGet link, an agent present only on the user's `PATH`, and an agent absent everywhere. The expected results are written out in the test, not taken from `ADAPTERS`.
- A test that every agent menu takes its entries from the shared catalog, and that each agent a menu leaves out has a stated reason. The expected lists for each menu are written out in the test.
- An Admin test that the browser page never shows "Not checked" for a column it cannot check.
- An installed check on a machine where Codex and Copilot were installed outside the fixed folders: all agents are listed, and the Workbench picker offers them.

## Evidence still needed

On the laptop, run this in PowerShell and add the output to this file:

```powershell
Get-Command codex, copilot, gemini -All -ErrorAction SilentlyContinue | Format-List Name, Source
```

Also save the **Technical details** JSON from the Agents tab after clicking **Check installed agents**, and note whether the Workbench Send menu offers Codex and Copilot.
