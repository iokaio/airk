**Yes. Claude Code, Codex, and GitHub Copilot all now provide documented ways for AIRK to add context after native tool calls.** Several other coding agents do as well. For the three you named, this can be implemented through their existing extension mechanisms without building a replacement agent application. [Claude Code Docs](https://code.claude.com/docs/en/hooks?utm_source=chatgpt.com)

The sentence you quoted describes a viable direction. The part that remains experimental is **whether AIRK’s additions improve retrieval and coding outcomes enough to justify their latency and context cost**.

I checked current documentation and relevant implementation notes as of **November 28, 2026**. This is a comparison of supported mechanisms; I have not run these AIRK integrations.

## Which agents allow it?

| Agent | Integration point | What AIRK can contribute |
|---|---|---|
| **Claude Code** | `PostToolUse`; also `PostToolBatch` | Add context beside native tool results. Current versions also support replacing built-in tool output. [Claude Code Docs](https://code.claude.com/docs/en/hooks?utm_source=chatgpt.com) |
| **Codex** | `PostToolUse` | Add model-visible developer context after shell commands, MCP calls, and other supported local tools. [ChatGPT Learn](https://learn.chatgpt.com/docs/hooks?utm_source=chatgpt.com) |
| **GitHub Copilot** | `postToolUse` | Append context directly to the model-facing tool text, or replace the result. [GitHub Docs](https://docs.github.com/en/copilot/reference/hooks-reference?utm_source=chatgpt.com) |
| **Gemini CLI** | `AfterTool` | Append `additionalContext` to the tool result. [Gemini CLI](https://geminicli.com/docs/hooks/reference/?utm_source=chatgpt.com) |
| **Cursor Agent** | `postToolUse` | Documented `additional_context` injection after a tool result; qualify the installed version because there have been delivery bugs. [Cursor Docs](https://cursor.com/docs/hooks?utm_source=chatgpt.com) |
| **OpenCode** | Server plugin tool hooks | Modify completed tool results, with additional hooks for changing outgoing model context. [OpenCode](https://opencode.ai/docs/build/plugins/server/?utm_source=chatgpt.com) |
| **Cline** | Extension file hooks; SDK/CLI plugin hooks | Extension hooks return `contextModification`; plugin hooks can append context or replace results. [GitHub](https://github.com/cline/cline/blob/main/.clinerules/hooks/README.md?utm_source=chatgpt.com) |
| **Kiro** | Post Tool Use hook with a shell action | Successful hook stdout is added to agent context. [Kiro](https://kiro.dev/docs/hooks/types/?utm_source=chatgpt.com) |
| **Devin CLI / Devin Local** | `PostToolUse` | Return `hookSpecificOutput.additionalContext`; the local desktop agent shares the CLI’s customization system. [Devin Docs](https://docs.devin.ai/cli/extensibility/hooks/overview?utm_source=chatgpt.com) |

One distinction matters throughout: **the agent application controls these capabilities, not the selected language model.** Choosing a Claude model inside Copilot does not give that session Claude Code’s hook interface. VS Code explicitly distinguishes the Copilot, Claude, and Codex execution systems and their hook formats. [code.visualstudio.com](https://code.visualstudio.com/docs/agent-customization/hooks?utm_source=chatgpt.com)

## What “reaching into the native loop” actually means

Normally, exposing AIRK through MCP gives the model tools it can discover and invoke. MCP’s tool interface does not, by itself, install a listener around a client’s built-in search or file-reading tools. The client needs an extension point for that. [modelcontextprotocol.io](https://modelcontextprotocol.io/specification/2026-07-28/server/tools?utm_source=chatgpt.com)

For AIRK, I would implement this flow:

```mermaid
flowchart TD
    A["Agent runs a native search or read"] --> B["Client invokes the AIRK hook"]
    B --> C["AIRK checks related evidence"]
    C --> D{"Useful new evidence?"}
    D -->|Yes| E["Return a short context note"]
    D -->|No| F["Return no addition"]
    E --> G["Client continues with the tool result"]
    F --> G
```

The hook can therefore contribute evidence without requiring the model to decide, “I should call AIRK now.”

There are three capabilities to distinguish:

- **Observation:** a program receives tool activity for logging or analytics.
- **Context addition:** its response becomes visible to the model before subsequent reasoning.
- **Result replacement:** it changes the tool result the model receives.

AIRK’s proposed “related files and tests” feature needs the second capability. Result replacement is useful for other designs, but I would begin by preserving the original result and attaching a clearly identified AIRK note.

## 1. Claude Code: a strong fit, including its desktop application

Claude Code’s `PostToolUse` event supplies the tool name, arguments, result, and session information. A matcher can select native `Grep` and `Read` calls. The hook can return `hookSpecificOutput.additionalContext`. [Claude Code Docs](https://code.claude.com/docs/en/hooks?utm_source=chatgpt.com)

### A minimal integration

The following examples are **proposed AIRK adapters**. `airk-hook` is an illustrative executable name, not a claim that AIRK already has that command.

A project configuration in `.claude/settings.local.json` could contain:

```json
{
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "^(Grep|Read)$",
        "hooks": [
          {
            "type": "command",
            "command": "airk-hook claude",
            "timeout": 2
          }
        ]
      }
    ]
  }
}
```

The command would read the event JSON from stdin, query the running AIRK service, and print a response such as this. The paths are illustrative:

```json
{
  "hookSpecificOutput": {
    "hookEventName": "PostToolUse",
    "additionalContext": "AIRK related evidence:\n- src/parser.rs:80-130 implements the parsing behavior.\n- src/config.rs:20-45 supplies its defaults.\n- tests/parser_cases.rs:40-75 covers the boundary case."
  }
}
```

Claude Code also supports HTTP hook handlers, so an AIRK endpoint could receive the event directly instead of spawning an adapter process. The endpoint receives the same event data and returns the hook response as JSON. [Claude Code Docs](https://code.claude.com/docs/en/hooks-guide?utm_source=chatgpt.com)

The two-second timeout above is my suggested starting bound for an experiment, not a vendor recommendation.

### The especially useful feature: `PostToolBatch`

Claude Code now documents **`PostToolBatch`**, which runs once after all tools in a batch have completed and before the next model request. It receives the full set of calls and their model-facing results. There is no matcher; the handler filters the batch itself. [Claude Code Docs](https://code.claude.com/docs/en/hooks?utm_source=chatgpt.com)

For AIRK, I would consider that particularly promising. If Claude reads four files in parallel, AIRK could:

1. Consider the four results together.
2. Remove evidence the agent already received.
3. Identify one missing dependency or test.
4. Return a single addition within one shared context budget.

That should be easier to control than independently attaching similar suggestions to every read. This is an architectural inference, not a measured result.

### It can also replace native output

Current Claude Code supports `updatedToolOutput` for built-in tools as well as MCP tools. Its changelog records that expansion in **v2.1.121, April 28, 2026**. Older descriptions saying replacement is MCP-only are outdated. [Claude Code Docs](https://code.claude.com/docs/en/changelog?utm_source=chatgpt.com)

Replacement values must respect the tool’s output structure. For an initial AIRK integration, I would use `additionalContext`; the SDK explicitly exposes that separate augmentation channel. [Claude Code Docs](https://code.claude.com/docs/en/agent-sdk/hooks?utm_source=chatgpt.com)

### Desktop and tool coverage

Claude Code’s desktop sessions share hook settings with the CLI. The VS Code extension also exposes loaded hooks. This applies to Claude **Code** sessions; ordinary Claude chat should not be assumed to have the same extension interface. [Claude Code Docs](https://code.claude.com/docs/en/desktop?utm_source=chatgpt.com)

Also, a `Grep|Read` matcher does not catch a `Bash` call that happens to run `rg`, `cat`, or `sed`. Supporting those requires a Bash hook and inspection of its arguments. [Claude Code Docs](https://code.claude.com/docs/en/hooks?utm_source=chatgpt.com)

## 2. Codex: supported directly, with different tool matching

Codex supports project and user hooks through `hooks.json` or inline TOML configuration. For example, an AIRK adapter could be registered in `.codex/config.toml`: [ChatGPT Learn](https://learn.chatgpt.com/docs/config-file/config-advanced?utm_source=chatgpt.com)

```toml
[[hooks.PostToolUse]]
matcher = "^Bash$"

[[hooks.PostToolUse.hooks]]
type = "command"
command = "airk-hook codex"
timeout = 2
```

### Why `Bash`, even when Codex uses `exec_command`?

Codex maps shell execution, including `exec_command`, to the hook name **`Bash`**. AIRK would inspect `tool_input.command` and `tool_response` to recognize relevant searches and reads. Other local function tools can be matched by their own names; hosted tools are outside the ordinary local hook path. [ChatGPT Learn](https://learn.chatgpt.com/docs/hooks?utm_source=chatgpt.com)

This makes the Codex adapter somewhat different from the Claude adapter. A structured `Read` call directly identifies a file and range. A shell command might combine a search, filtering, and output formatting. I would support a deliberately limited set of recognizable command patterns initially and skip ambiguous commands.

The adapter returns the same nested `hookSpecificOutput.additionalContext` shape shown in the Claude example. **Codex adds it as extra developer context.** Plain text printed to stdout is ignored for this event. [ChatGPT Learn](https://learn.chatgpt.com/docs/hooks?utm_source=chatgpt.com)

### Codex can call AIRK through MCP from the hook

Codex also supports **`type: "mcp_tool"` hook handlers**. These invoke a tool through an existing MCP connection, synchronously, without recursively triggering other hooks. [ChatGPT Learn](https://learn.chatgpt.com/docs/hooks?utm_source=chatgpt.com)

That provides a potentially useful route for AIRK’s existing MCP architecture. The release history documents MCP hook support in the August 2026 CLI releases, including session integration in 0.149.0. [ChatGPT Learn](https://learn.chatgpt.com/docs/changelog?utm_source=chatgpt.com)

I would still begin with the command adapter because its input/output contract is straightforward to inspect. For direct MCP invocation, the prototype should verify how the MCP result carries the hook response; an ordinary `gather_context` prose result should not be assumed to become hook context automatically.

### Relevant limitations

Codex currently lists `updatedMCPToolOutput` as unsupported. Its normal augmentation route is `additionalContext`; blocking feedback has different semantics and should not be used merely to attach related evidence. [ChatGPT Learn](https://learn.chatgpt.com/docs/hooks?utm_source=chatgpt.com)

Hooks can be packaged with a Codex plugin. Installing that plugin does not automatically trust its hooks: the user reviews the hook definition before it runs. Scripts also have to exist in the execution environment. [OpenAI Developers](https://developers.openai.com/plugins/build/plugins?utm_source=chatgpt.com)

**For your Codex desktop workflow, this is a concrete integration option.** The desktop hook review interface and hooks’ general availability are documented in the product’s release history. [ChatGPT Learn](https://learn.chatgpt.com/docs/changelog?utm_source=chatgpt.com)

## 3. GitHub Copilot: supported, but identify the execution system

Current VS Code documentation says the **Copilot execution system is shared by VS Code, the GitHub Copilot app, and Copilot CLI**. You do not need to install or use the CLI to configure hooks in the editor. [code.visualstudio.com](https://code.visualstudio.com/docs/agent-customization/hooks?utm_source=chatgpt.com)

### A minimal integration

A repository hook could live in `.github/hooks/airk.json`:

```json
{
  "version": 1,
  "hooks": {
    "postToolUse": [
      {
        "type": "command",
        "matcher": "grep|view|glob",
        "command": "airk-hook copilot",
        "timeoutSec": 2
      }
    ]
  }
}
```

Copilot’s native names include `grep` for content searches, `view` for reading files, and `glob` for finding paths. Shell operations use `bash` or `powershell` and would require additional filtering. [GitHub Docs](https://docs.github.com/en/copilot/reference/hooks-reference?utm_source=chatgpt.com)

The response shape differs from Claude and Codex:

```json
{
  "additionalContext": "AIRK: tests/parser_cases.rs covers the boundary behavior associated with these search results."
}
```

Here, `additionalContext` is **top-level**. Copilot appends it to the tool’s model-facing text in the same turn. Combined additions from multiple hooks are capped at 10 KB. Configuration-file command and HTTP hooks can also return `modifiedResult` to replace the result. [GitHub Docs](https://docs.github.com/en/copilot/reference/hooks-reference?utm_source=chatgpt.com)

### Be careful with older VS Code examples

VS Code’s older **Local** execution system uses a different format, including nested `hookSpecificOutput.additionalContext`. Its migration documentation warns that event names, input fields, tool names, and output semantics differ. Changing only the selected model does not test compatibility with a different execution system. [code.visualstudio.com](https://code.visualstudio.com/docs/agent-customization/migrate-customizations?utm_source=chatgpt.com)

Consequently, AIRK should record which Copilot interface it supports rather than offering one undifferentiated “VS Code hook” configuration.

### SDK and cloud options

The Copilot SDK offers `onPostToolUse`, with context addition, result replacement, and output suppression. That is useful if you eventually want AIRK to host a Copilot session programmatically; ordinary editor integration can use the configuration-file hook. [GitHub Docs](https://docs.github.com/en/copilot/how-tos/copilot-sdk/hooks/post-tool-use?utm_source=chatgpt.com)

Copilot’s cloud agent also supports post-tool hooks, but they execute in its cloud environment. AIRK would need to run or be reachable there. A hook running remotely cannot reach your desktop AIRK process merely by using `localhost`. [GitHub Docs](https://docs.github.com/en/copilot/reference/hooks-reference?utm_source=chatgpt.com)

## 4. The other agents worth considering

### Gemini CLI

Gemini CLI provides a direct `AfterTool` interface. The handler receives the tool name, arguments, and response; it can append context with:

```json
{
  "hookSpecificOutput": {
    "additionalContext": "AIRK related evidence: ..."
  }
}
```

This text is appended to the result delivered to the model. The interface also supports more intrusive result control, but simple augmentation needs only that field. [Gemini CLI](https://geminicli.com/docs/hooks/reference/?utm_source=chatgpt.com)

Hooks are configured in Gemini settings and run synchronously. Native tools include `read_file` and `grep_search`, making them straightforward targets. [Gemini CLI](https://geminicli.com/docs/hooks/?utm_source=chatgpt.com)

**My assessment:** Gemini CLI is a good additional client for testing whether AIRK’s enrichment logic works across different agent implementations.

### Cursor

Cursor documents `postToolUse` with a top-level, snake-case response:

```json
{
  "additional_context": "AIRK related evidence: ..."
}
```

Its separate `updated_mcp_tool_output` field replaces MCP results only. Native-result enrichment uses the additional-context channel. [Cursor Docs](https://cursor.com/docs/hooks?utm_source=chatgpt.com)

There is a material testing caveat: Cursor’s support forum contains confirmed historical reports of the hook running successfully and logging its output while the model failed to receive the context. Those reports do **not** establish that the current release remains broken. They do establish why a successful hook log is insufficient validation. [Community Forum](https://forum.cursor.com/t/native-posttooluse-hooks-accept-and-log-additional-context-successfully-but-the-injected-context-is-not-surfaced-to-the-model/155689?utm_source=chatgpt.com)

I would support Cursor after verifying delivery on the exact installed version.

### OpenCode

OpenCode’s current plugin API supports:

```typescript
ctx.tool.hook("execute.after", ...)
```

The callback can inspect completion or failure and modify the completed result. Its session hooks also allow changes to outgoing model context. This gives AIRK both a tool-result insertion point and a broader context assembly point. [OpenCode](https://opencode.ai/docs/build/plugins/server/?utm_source=chatgpt.com)

Versioning matters: older examples use `tool.execute.after`. The V2 migration guide explicitly says V1 plugin implementations do not run unchanged under V2. [OpenCode](https://opencode.ai/docs/build/plugins/migrate-v1/?utm_source=chatgpt.com)

I would treat this as a small TypeScript plugin around AIRK’s retrieval service.

### Cline

Cline has two relevant interfaces.

Its extension file-hook system supports a `PostToolUse` script returning:

```json
{
  "cancel": false,
  "contextModification": "AIRK related evidence: ..."
}
```

That context is carried into subsequent model processing. [GitHub](https://github.com/cline/cline/blob/main/.clinerules/hooks/README.md?utm_source=chatgpt.com)

Its SDK/CLI plugin system separately offers `afterTool`, which can return `appendContext` or a replacement `result`. The plugin installation documentation distinguishes this from the extension interface, so they should be separate adapters. [docs.cline.bot](https://docs.cline.bot/sdk/plugins.md?utm_source=chatgpt.com)

For your Windows environment, current extension source discovers **`PostToolUse.ps1`** and intentionally ignores extensionless hook files on Windows. That is worth checking against the installed extension release because the repository’s older README still contains conflicting platform guidance. [GitHub](https://github.com/cline/cline/blob/main/apps/vscode/src/core/hooks/hook-factory.ts?utm_source=chatgpt.com)

### Kiro

Kiro supports a Post Tool Use trigger with access to results across its IDE, CLI, and web surfaces. A Shell Command action adds stdout to agent context when it exits successfully. [Kiro](https://kiro.dev/docs/hooks/types/?utm_source=chatgpt.com)

For AIRK, this is simple: invoke the adapter, print a concise evidence note, and return success. There is no need to use an agent-prompt action for the enrichment itself.

### Devin CLI and Devin Local

Devin supports `PostToolUse` and the nested `hookSpecificOutput.additionalContext` response. Devin Local shares the CLI customization format, so the same integration can cover the local desktop agent. [Devin Docs](https://docs.devin.ai/cli/extensibility/hooks/overview?utm_source=chatgpt.com)

Its event supplies tool arguments and a result containing success, output, and error information. AIRK would normalize those into its own event representation. [Devin Docs](https://docs.devin.ai/cli/extensibility/hooks/lifecycle-hooks?utm_source=chatgpt.com)

## What I would build in AIRK

The client support is sufficient to justify a prototype. I would organize that prototype around **one shared retrieval operation with small client adapters**.

The following is my proposed design, rather than a description of existing AIRK functionality.

### 1. Give automatic enrichment a narrow job

Keep `gather_context` available for broad, task-driven retrieval. Give the hook a narrower question:

> Given what the agent just searched or read, is there a small amount of related evidence that would materially improve its next decision?

That could identify:

- A definition behind a reference.
- A test that captures behavior the implementation alone does not explain.
- A configuration default that changes the interpretation of a function.
- A caller that demonstrates the intended contract.
- A project rule relevant to the file being examined.

I would avoid automatically running the full broad-context workflow after every read. The hook should be inexpensive to decline: “Nothing useful to add” is a successful outcome.

### 2. Normalize client events before retrieval

Each adapter should translate its client’s payload into a common internal representation.

| Information | Purpose |
|---|---|
| Client and adapter version | Interpret the correct event and response contract. |
| Session, turn, and tool-call identifiers | Keep additions associated with the right conversation. |
| Working directory or worktree | Query the code the agent is actually using. |
| Operation type | Distinguish reading, searching, and unrelated commands. |
| Paths, symbols, query, and returned ranges | Establish what the operation revealed. |
| Evidence already supplied | Avoid repeating earlier AIRK additions. |
| Available task intent | Rank relationships according to the user’s objective. |

The retrieval logic should consume that representation. It should not need separate Claude, Codex, Copilot, and Gemini ranking implementations.

### 3. Preserve task intent separately

A single file read rarely tells AIRK why the agent opened the file.

Reading a parser could mean the agent is investigating a bug, documenting a format, optimizing allocations, or assessing security. The same related files will not be equally useful for each task.

Where the client provides a prompt-submission event, I would capture the current task into session state and associate later tool events with it. I would also allow the adapter to operate with incomplete intent, using a stricter threshold for adding context.

I would not make transcript scraping the initial dependency. A small explicit session record is easier to validate and maintain.

### 4. Make every addition earn its context cost

I would initially cap an addition at roughly **200–400 tokens**, with perhaps **two to four references**, and return less whenever possible. Those are proposed experiment settings, not measured optimums.

Each reference should explain its relevance. Compare:

> Related: `config.rs`, `parser.rs`, `parser_test.rs`.

with:

> `parser_test.rs:90–125` establishes that empty input is accepted. `config.rs:30–48` changes that behavior when strict mode is enabled.

The second gives the agent a reason to follow the references.

There is also an important choice between **pointers and evidence**. A list of paths may improve navigation but still require several more reads. A short, verified passage may save those calls, while consuming more context immediately. I would evaluate both.

### 5. Account for repeated and parallel operations

The hook needs a record of what AIRK has already contributed. Otherwise, a sequence of nearby reads could repeatedly produce the same test and configuration suggestions.

Claude’s batch event offers a natural place to deduplicate across parallel calls. For clients with individual events, I would apply a shared session budget and suppress repeated evidence.

I would also keep AIRK’s retrieval process warm. Starting a model or rebuilding an index for every hook invocation would put expensive work on the agent’s critical path.

### 6. Bind evidence to the active files

For AIRK, this is particularly important when agents use separate worktrees or have uncommitted edits.

An addition should be based on the active working directory and a sufficiently fresh index. A correct reference from a different checkout can still mislead the agent. If AIRK cannot establish freshness, it should either verify the relevant passage or omit the recommendation.

The adapter should also respect the session’s file-access scope. Hook execution is not a reason to expose material the agent was not supposed to read.

### 7. Verify delivery before measuring quality

I would begin each adapter with a tiny delivery probe:

1. Trigger a known native read or search.
2. Have the hook return a unique, harmless marker.
3. Establish that the marker reaches the next model request or is available to the model.
4. Confirm that the original tool result remains available.
5. Confirm that an empty response and an AIRK timeout leave ordinary work functioning.

That separates an integration failure from a retrieval-quality failure. Cursor’s historical issue is a concrete example of why this distinction matters.

Then compare the same tasks under several conditions:

| Condition | What it measures |
|---|---|
| Native tools alone | Baseline agent behavior. |
| Native tools with AIRK MCP tools available | Benefit from model-selected AIRK retrieval. |
| Native tools with automatic AIRK additions | Benefit from hook-driven retrieval. |
| MCP tools plus automatic additions | Whether the two approaches complement each other. |

Measure task correctness, missing evidence, unnecessary reads, total tokens, added latency, and repeated context. Fewer tool calls alone would not establish an improvement if the additions consume more tokens or steer the agent toward irrelevant files.

## My recommendation for your experiments

**Start with Claude Code and Codex, then add Copilot.** They cover your immediate workflow and provide different enough integration paths to test whether the shared design holds up.

For Claude, I would compare individual `PostToolUse` enrichment with `PostToolBatch` enrichment. For Codex, I would start with a synchronous command adapter around recognizable search and read commands, then evaluate direct MCP hook invocation. Copilot would test the same retrieval logic against a different result format and shared editor/CLI environment.

The opportunity for AIRK is substantial: it can participate when an agent uses its normal tools, while still offering `gather_context` for deliberate investigation. The experiment should establish **when a small automatic addition supplies missing evidence—and when AIRK should remain silent**.