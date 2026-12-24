# AIRK 1.10.2

- When VS Code supports `chat.agentHost.experimental.mcpToolRouting` and you haven’t set it, AIRK sets it to `false` for all MCP servers so new chats see tools directly without a restart. Open chats keep the placeholder, and the setting stays after you remove AIRK, so set it to `true` to keep VS Code’s routing behavior.
- The first AIRK tool, skills and Help explain what to do when a route or connect tool says AIRK is unavailable. Call it once to connect, then use AIRK’s tools.
- Agent setup and the terminal no longer warn about other copies of a skill or folders AIRK did not check. The details remain in `--json` output.

## Install or upgrade

Upgrading from AIRK 1.10 keeps your folders, indexes and settings. Search, the index format and Setup are unchanged. If you use AIRK 1.9, follow the [upgrade instructions](release-1.10.0.md#install-or-upgrade).

## Known issues

The [known issues in 1.10.1](release-1.10.1.md#known-issues) still apply.
