# Agent catalog

The Rust catalog owns each agent's ID, display name, aliases, MCP configuration
target, hooks target and managed-skills capability. The IDs are claude, copilot,
grok, agy, codex, gemini, cursor, roo and junie. Claude has the claude-code and
claude_code aliases. The vscode alias belongs to Copilot's MCP configuration
target. Antigravity has the antigravity alias.

Generated TypeScript contains the same static rows for Windows, Linux and macOS.
Agent setup and the MCP and skill installers can use these rows before contacting
the service. A null connection or hook target omits the corresponding action.
The skills installer uses the managed-skills flag and the agent ID.