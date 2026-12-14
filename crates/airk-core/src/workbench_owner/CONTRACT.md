# Agent catalog and discovery

The Rust catalog owns each agent's ID, display name, aliases, executable
candidates, availability by capability and optional sign-in guidance. The IDs
are claude, copilot, grok, agy, codex, gemini, cursor, roo and junie. Claude has
the claude-code and claude_code aliases. The vscode alias belongs to Copilot's
MCP configuration target. Antigravity has the antigravity alias. Existing wire
and configuration spellings retain their meanings.

The optional catalog on I3 workbench.client_inventory selects the service's
platform. Generated TypeScript also contains the same rows for Windows, Linux
and macOS as a static value clients can use before service admission, when a
service is absent or with an older service that sends neither new field.
The clients array preserves adapter_id and executable. The optional searched
field is live only. Clients should render an unknown ID or skip reason
generically and continue with the known rows. Only the native sign-in code
receives its argument lists. sign_in_check is a capability flag.
sign_in_command is a command the user can type, or null.

Each menu applies the capability for its action and gives a reason for an
omission. Workbench prefers the row's workbench_unavailable_reason, when
present. Decision 135 preserves passive Gemini CLI discovery and its saved
settings. Agents shows Gemini CLI only when the program or a settings file is
observed. The reason is "Workbench does not support starting Gemini CLI. Use
Google Antigravity (agy)." Workbench does not offer Gemini CLI for launch,
sign-in or a permission change.

| Action | Omission condition | Sentence |
| --- | --- | --- |
| Check installation | detect_installed is false | AIRK does not check for an executable for this agent. |
| Launch in Workbench | launch_workbench is false | Workbench cannot start this agent. |
| Connect | connect_client is null | AIRK cannot edit this client's MCP configuration. |
| Manage hooks | hook_client is null | AIRK does not manage hooks for this agent. |
| Manage permissions | manage_permissions is false | AIRK does not manage permissions for this agent. |
| Manage skills | manage_skills is false | AIRK does not manage skills for this agent. |
| Check sign-in | sign_in_check is false | AIRK cannot check this agent's sign-in. |

The existing EditMode names describe what the adapter admits on its platform.
An installed program and applicable sign-in are separate launch requirements.
"Edit automatically" is the display label for the automatic mode. The Copilot
executable and Workbench capability describe GitHub Copilot CLI. The vscode
connect_client describes Copilot Chat's VS Code configuration. Observing one
does not establish the presence of the other. They share the Copilot hook setting.

## Search scope and budgets

An explicit local Admin response reports the checked folders in searched.folders
and typed skips in searched.skipped. A discoverable id missing from clients
means AIRK did not find the program within that search. Keep searched out of
logs, copied or downloaded reports and exported diagnostics. The local
airk workbench clients command can report its own discovery. A user-invoked
inventory does not run an agent, its shim or a sign-in check.

Search absolute directories from trusted installation locations and the
account's PATH. Treat empty and relative entries, traversal and the current
directory as skipped. Requests and open projects supply no directories.
The saved Windows PATH comes from the user environment block without inherited
service values. On failure use the service PATH and report
saved_user_path_unavailable with a null folder. Extra Windows PATH directories
on a network share or mapped network drive can be skipped. The legacy default
directories remain eligible even when redirected, within the same two-second
passive filesystem wait. The npm prefix can come from the process environment
or a bounded read of the user's .npmrc. Windows puts shims in the prefix and
Unix uses its bin directory.

Search at most 64 folders. An overflow reports one folder_limit with a null
folder. A filesystem scan waits up to two seconds. Windows .cmd inputs have
a 16 KiB and 32-line cap. AIRK matches the direct executable wrapper and
the two Node templates exactly, including their indentation, blank lines
and launch spacing. In cmd-shim 6 through 9.0.1, the Node wrapper adjusts
PATHEXT in the ELSE block. In 9.0.2 and main it adjusts PATHEXT in the
launch line. The wrapper must identify a canonical, existing package
entry inside the prefix's node_modules tree. AIRK prefers native executables
for Workbench launch. An unknown wrapper or absent target leaves the name
unfound, with the wrapper's folder included in the report.
[npm folders](https://docs.npmjs.com/cli/v11/configuring-npm/folders/) ·
[cmd-shim 9.0.1](https://github.com/npm/cmd-shim/blob/v9.0.1/lib/index.js) ·
[cmd-shim 9.0.2](https://github.com/npm/cmd-shim/blob/v9.0.2/lib/index.js)

## Login-shell observation

On Linux and macOS, an explicit admitted inventory click may probe the login
shell after a passive miss for an executable candidate. Such misses are
expected on most clicks. Simultaneous requests share one probe. The account
database supplies an absolute sh, dash, bash or zsh. After resolving links and
just before starting, AIRK checks that the executable is a regular file owned
by root or the effective user, has an execute bit and cannot be written by the
group or others. The interval between check and start leaves a replacement race.

The shell runs in the account's home with no terminal and closed input. The
fixed environment holds HOME, USER, LOGNAME, SHELL, TERM=dumb, LC_ALL=C, a
system PATH, the output marker and AIRK_RESOLVING_PATH=1. The fixed login
command prints PATH between unique marker lines. AIRK discards startup noise
and stderr and caps stdout at 32 KiB. It keeps only absolute directories.
Non-interactive zsh skips .zshrc, and .bashrc can return early in a
non-interactive shell. Regular version-manager paths supplement those limits.
At most eight entries per version-manager directory are inspected.

The shell has up to five seconds inside the nine-second inventory wait.
The process owner drains the shell's group on every outcome. A startup daemon
that creates a separate session, such as ssh-agent, can leave that group.
Startup files may check AIRK_RESOLVING_PATH=1 to avoid side effects.
shell_unsupported, shell_not_trusted, shell_terminal_present, shell_timed_out,
shell_failed and shell_output_not_usable each have a null folder and leave
the passive result intact. Startup and timed jobs do not probe the shell.

### Publisher locations

- Claude Code native .local/bin, npm and WinGet. [Claude Code setup](https://code.claude.com/docs/en/setup)
- Codex native, standalone, npm and Homebrew. [Codex CLI](https://learn.chatgpt.com/docs/codex/cli) ·
  [Windows installer](https://github.com/openai/codex/blob/main/scripts/install/install.ps1) ·
  [Unix installer](https://github.com/openai/codex/blob/main/scripts/install/install.sh)
- GitHub Copilot CLI npm, WinGet, Homebrew and the Unix native installer.
  WinGet portable links use LocalAppData or Program Files. [Copilot setup](https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/install-copilot-cli) ·
  [Copilot installer](https://github.com/github/copilot-cli/blob/main/install.sh) ·
  [WinGet runtime](https://github.com/microsoft/winget-cli/blob/master/src/AppInstallerCommonCore/Runtime.cpp)
- Grok .grok/bin on Windows and .local/bin or .grok/bin on Unix.
  [Windows installer](https://x.ai/cli/unified/install.ps1) ·
  [Unix installer](https://x.ai/cli/unified/install.sh)
- Antigravity CLI .local/bin on Unix and LocalAppData/agy/bin on Windows.
  [Antigravity CLI troubleshooting](https://antigravity.google/docs/cli/troubleshooting/)
- Gemini CLI npm, Homebrew, MacPorts and the documented gemini_env Conda
  environment. [Gemini installation](https://geminicli.com/docs/get-started/installation/) ·
  [Gemini package](https://github.com/google-gemini/gemini-cli/blob/main/packages/cli/package.json) ·
  [Homebrew prefixes](https://docs.brew.sh/FAQ)

The Unix passive search also reads the supported Node and package-manager
directories without starting the tools. [nvm](https://github.com/nvm-sh/nvm) ·
[fnm directories](https://github.com/Schniz/fnm/blob/master/src/directories.rs) ·
[fnm versions](https://github.com/Schniz/fnm/blob/master/src/config.rs) ·
[Volta](https://docs.volta.sh/advanced/installers) ·
[asdf configuration](https://asdf-vm.com/manage/configuration.html) ·
[mise folders](https://mise.jdx.dev/directories.html) ·
[pnpm paths](https://github.com/pnpm/get.pnpm.io/blob/main/install.sh) ·
[Bun installer](https://bun.com/docs/installation)
