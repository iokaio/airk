**There are ten lifecycle purposes shared by Claude Code, Codex, and GitHub Copilot.** That is enough for AIRK to define a common event interface, with an adapter for each client.

The important distinction is between **an event being available** and **what the client lets the hook do in response**. The events overlap more consistently than their permissions to add context, change inputs, or continue execution.

## 1. The common event map

Using the current configurable hooks in local clients as the baseline, these are the shared purposes. Copilot uses different capitalization and sometimes different names. [Claude Code Docs](https://code.claude.com/docs/en/hooks?utm_source=chatgpt.com)

| Common purpose | Claude Code | Codex | GitHub Copilot |
|---|---|---|---|
| **A session starts or resumes** | `SessionStart` | `SessionStart` | `sessionStart` |
| **The user submits a prompt** | `UserPromptSubmit` | `UserPromptSubmit` | `userPromptSubmitted` |
| **A tool is about to execute** | `PreToolUse` | `PreToolUse` | `preToolUse` |
| **A tool permission decision is being made** | `PermissionRequest` | `PermissionRequest` | `permissionRequest` |
| **A tool has completed and produced a result** | `PostToolUse` | `PostToolUse` | `postToolUse` |
| **A subagent starts** | `SubagentStart` | `SubagentStart` | `subagentStart` |
| **A subagent is finishing** | `SubagentStop` | `SubagentStop` | `subagentStop` |
| **The main agent is finishing its turn** | `Stop` | `Stop` | `agentStop` |
| **Conversation compaction is about to begin** | `PreCompact` | `PreCompact` | `preCompact` |
| **A session ends** | `SessionEnd` | `SessionEnd` | `sessionEnd` |

For Copilot in VS Code, this refers to its current Copilot execution system, which is shared with the Copilot app and CLI. The older VS Code Local execution system has a different contract. [code.visualstudio.com](https://code.visualstudio.com/docs/agent-customization/hooks?utm_source=chatgpt.com)

Two coverage qualifications apply: Copilot’s cloud agent does not provide the same useful permission hook, and its built-in `general-purpose` subagent does not emit the subagent lifecycle events. [GitHub Docs](https://docs.github.com/en/copilot/reference/hooks-reference?utm_source=chatgpt.com)

## 2. What those events would mean for AIRK

I would give AIRK neutral names for these purposes and keep the client-specific names inside the adapters. The following uses are architectural suggestions.

| AIRK event | What AIRK could do |
|---|---|
| **Session started** | Associate the session with its repository and worktree; initialize evidence tracking; supply a small project introduction. |
| **Prompt submitted** | Record the current task, extract identifiers and constraints, and reset the retrieval budget for the new request. |
| **Before tool execution** | Examine the intended operation and prepare a relevant lookup. Optionally adjust supported tool arguments. |
| **Permission requested** | Integrate with a configured policy, if that is part of AIRK’s intended role. |
| **After tool execution** | Learn what evidence the agent received, update known ranges, and add missing related evidence. |
| **Subagent started** | Initialize a separate evidence record for the delegated task and provide relevant project context. |
| **Subagent finishing** | Examine the result for unresolved evidence needs and retain useful references for the parent. |
| **Turn finishing** | Check whether the answer or change has enough supporting evidence; record outcomes. |
| **Before compaction** | Save a compact record of task intent, evidence references, and unresolved questions outside the conversation. |
| **Session ended** | Persist useful state and release session resources. |

For your immediate retrieval work, I would prioritize **prompt submitted**, **after tool execution**, and **before compaction**. Together, they let AIRK track what the agent is trying to do, what it has learned, and what should survive conversation compression.

## 3. The differences that matter when implementing this

### Prompt submission is common; prompt enrichment is not fully portable

Claude Code and Codex can add context at prompt submission. Copilot’s ordinary command and HTTP `userPromptSubmitted` hooks receive the prompt, but their returned output is discarded. Copilot’s SDK has a separate programmatic prompt-modification capability. [Claude Code Docs](https://code.claude.com/docs/en/hooks?utm_source=chatgpt.com)

For AIRK, the portable use is therefore:

> Capture the task when the user submits it, then use that task information when enriching later tool results.

That is still valuable. AIRK can know that the agent is fixing a parser bug rather than documenting the parser, even if the prompt hook itself cannot deliver an evidence note.

### After-tool context addition is a strong common capability

All three provide a model-visible context channel after a supported tool call. The response location differs:

| Client | Field used to add context after a tool |
|---|---|
| Claude Code | `hookSpecificOutput.additionalContext` |
| Codex | `hookSpecificOutput.additionalContext` |
| Copilot | Top-level `additionalContext` |

Claude adds context alongside the result; Codex adds developer context; Copilot appends the addition to the model-facing tool text. These are useful equivalents for AIRK, although they are not identical message representations. [Claude Code Docs](https://code.claude.com/docs/en/hooks?utm_source=chatgpt.com)

I would have AIRK return a neutral object such as “evidence note plus references,” then let each adapter produce the required response.

### Turn completion, interruption, and session termination are different

**`Stop` and Copilot’s `agentStop` concern completion of a turn.** A hook can request further work by blocking that completion with a reason. `SessionEnd` concerns the end of the session and is appropriate for cleanup. [Claude Code Docs](https://code.claude.com/docs/en/hooks-guide?utm_source=chatgpt.com)

For example, AIRK might use a turn-completion hook to flag:

> The proposed change affects this interface, but no evidence from its compatibility test has been examined.

Whether that should force more work is a separate policy choice. I would initially make such checks selective and measurable.

A user pressing Stop or interrupting the agent is another event entirely. Codex has an explicit `Interrupt` hook; it should not be treated as the same event as ordinary turn completion. [ChatGPT Learn](https://learn.chatgpt.com/docs/hooks?utm_source=chatgpt.com)

### Before compaction is shared, but its control semantics differ

The common guarantee is that AIRK can be notified before the conversation is compacted. **Copilot’s `preCompact` is observational:** its response does not control compaction. [GitHub Docs](https://docs.github.com/en/copilot/reference/hooks-reference?utm_source=chatgpt.com)

For a portable design, I would use that event to save AIRK’s own state. I would not assume that returning a summary from the hook automatically inserts it into every client’s compacted conversation.

Claude Code and Codex both document restoration through **`SessionStart` with a `compact` source or matcher**. That is a distinct mechanism from simply receiving an after-compaction notification. [Claude Code Docs](https://code.claude.com/docs/en/hooks-guide?utm_source=chatgpt.com)

## 4. Useful hooks that are not common to all three

These should be optional capabilities in an AIRK adapter.

| Purpose | Claude Code | Codex | Copilot |
|---|---|---|---|
| **After compaction** | `PostCompact` | `PostCompact` | No corresponding event documented |
| **A tool fails** | `PostToolUseFailure` | No dedicated equivalent; nonzero Bash exits still reach `PostToolUse` | `postToolUseFailure` |
| **An entire parallel tool batch finishes** | `PostToolBatch` | No corresponding event documented | No corresponding event documented |
| **A system notification occurs** | `Notification` | No corresponding lifecycle hook documented | `notification` |
| **The user interrupts an active turn** | No equivalent standalone event in this hook reference | `Interrupt` | No equivalent standalone event in this hook reference |
| **Before and after each model request** | No equivalent pair in this hook reference | `PreModelRequest`, `PostModelRequest` | No equivalent pair in this hook reference |

This comparison concerns the documented configurable lifecycle hooks; an SDK or custom application can expose additional integration points. Codex’s model-request hooks are diagnostic and do not provide a general context-rewriting interface. [Claude Code Docs](https://code.claude.com/docs/en/hooks?utm_source=chatgpt.com)

For AIRK, **Claude’s batch event is the most interesting optional enhancement**. It provides a natural point to combine several reads into one relevance decision. Where that event is unavailable, AIRK would need to manage deduplication and budgets across individual tool events.

## 5. How I would define the common AIRK interface

I would separate **event identity** from **response capabilities**.

An event would describe:

- What happened.
- Which client, session, and subagent it belongs to.
- The active worktree.
- The available prompt, tool arguments, or result.
- Whether the event represents success, failure, or an incomplete operation.

Separately, the adapter would declare which responses it supports at that event:

| Capability | Meaning |
|---|---|
| `observe` | AIRK can inspect the event and update its own state. |
| `add_context` | AIRK can return information that reaches the model. |
| `change_arguments` | AIRK can alter a pending tool’s inputs. |
| `deny_action` | AIRK can prevent the pending operation. |
| `replace_result` | AIRK can replace the result presented to the model. |
| `request_continuation` | AIRK can ask the agent to continue working instead of finishing. |

These are proposed AIRK capability names. They would prevent mistakes such as treating every prompt hook as a context-injection point or treating every `block` response as having the same meaning.

**My recommended first implementation would use four shared events:**

1. **Session started:** establish the repository, worktree, and session state.
2. **Prompt submitted:** capture the task and constraints.
3. **After tool execution:** track received evidence and contribute useful additions.
4. **Before compaction:** checkpoint task and evidence state.

I would then add **subagent started** for delegated context and **turn finishing** for carefully bounded evidence checks. That gives AIRK a useful common foundation while allowing each client’s stronger hooks to improve the integration.