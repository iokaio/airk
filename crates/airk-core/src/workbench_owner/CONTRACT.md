# Agent catalog

The Rust catalog owns each agent's ID, display name, aliases, executable
candidates, availability by capability and optional sign-in guidance. The IDs
are claude, copilot, grok, agy, codex, gemini, cursor, roo and junie. Claude has
the claude-code and claude_code aliases. The vscode alias belongs to Copilot's
MCP configuration target. Antigravity has the antigravity alias. Existing wire
and configuration spellings retain their meanings.

Generated TypeScript contains the same static rows for Windows, Linux and macOS.
`AgentCatalogRow` remains a schema root so clients have those rows before
service admission.

sign_in_command is text the user can copy, or null.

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
