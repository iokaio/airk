# MCP: tools for agent chat and for help

A proposal. It follows the existing MCP crate: one canonical handler for each read in `crates/airk-mcp`, native names with an `airk_` prefix, typed errors as `{"error": {"code", "message"}}`, and "nothing found" as an outcome of a successful reply (decision A11 of the [agent assistance contract](../../../../../crates/airk-core/src/agent_assist/CONTRACT.md)).

## 1. The tool surface

MCP serves three tools today: `find_code`, `related_code` and `airk_help` ([tool_names.rs](../../../../../crates/airk-core/src/tool_names.rs)). I propose eight.

| Tool | State | Purpose |
| --- | --- | --- |
| `find_code` | Kept, unchanged | Where a name or phrase is defined, used or written |
| `related_code` | Kept, unchanged | What a change touches, and the tests that cover it |
| `search_passages` | **Returns** to MCP | Prose and document evidence with original page, slide or sheet locations |
| `read_indexed_range` | **Returns** to MCP | Follow a citation into extracted content the agent cannot read from disk, such as a PDF or a DOCX |
| `trail_query` | **New** | What an agent session did |
| `workbench_context` | **New** | Read the brief, pins and trail digest the person prepared |
| `workbench_propose` | **New** | Offer the person a pin, a note or a step result. Nothing changes until the person accepts |
| `airk_help` | Kept, extended | How AIRK and Workbench work, answered from the help index |

**Why two tools return.** The owner removed seven retrieval tools from MCP on 28 November because the two code tools served coding agents better. Writers, testers and architects work from requirements, decisions and specifications, which `find_code` does not return: it is built from index structure and returns no passage text. The two tools are the smallest set that reaches document evidence. This reverses part of that decision, so it is decision 7 in the [summary](summary.md#8-rule-conflicts-and-open-decisions).

**Cost.** Each tool definition sits in every session's cached prefix. Phase 1 measures the tool list in bytes at three tools and at eight, so the owner can cut the set with a number in hand.

**Server instructions** stay one short statement of what the tools return, as A13 requires. Guidance on when to use them lives in the skills.

**Prompts.** The server also lists each shipped skill as an MCP prompt, with the same name and the same body as the installed file ([skills.md, section 5](skills.md#5-consistency-across-vendors)). This adds the prompts capability to a server that offers only tools today.

## 2. Scope: one or more indexes

Every read is scoped the way reads are today: by `index_ids`, `index_set_ids` or `workspace`, resolved by native admission. MCP's advertised schemas leave those fields out, because a call reads its connection's scope.

- **In a Workbench chat,** the person chooses the indexes in the Frame step. The agent host starts the CLI with an MCP entry that carries a chat identity header, and the service resolves each call to that chat's scope. This is a consistency check, not a security boundary: since U110 any local process may read any index.
- **Outside Workbench,** a call resolves by `workspace`, as now.
- **With several indexes,** each answers separately. Results stay grouped by index, with each member's revision and failures kept, as the combined reads already do. Budgets are shared evenly.

I did not verify whether `find_code` and `related_code` accept a multi-index scope today. If they do not, that is the first piece of MCP work.

## 3. Retrieval tools

| Tool | Inputs | Output | Failure |
| --- | --- | --- | --- |
| `find_code` | `query`, `kind`, `path`, `limit`, `detail` (A9) | `airk.agent.find/1`: locations with role, live state, uses and covering tests | `invalid_input`, `scope_refused`, `index_unavailable` |
| `related_code` | `target` or `change`, `purpose`, `deadline_ms`, `detail` (A10) | `airk.agent.related/1`: 5 to 10 locations with a reason and basis, the tests and their commands | The same three |
| `search_passages` | The existing native `airk_search` schema | Cited passages with publication, original location, coverage and continuation | The existing typed errors |
| `read_indexed_range` | The existing native `airk_read_file` schema: path, inclusive lines, revision | The cited range. A superseded revision is refused, not silently replaced | The existing typed errors |

None of these four changes its contract.

## 4. `trail_query`

Native name `airk_trail_query`. It reads the trail defined in [hooks.md](hooks.md) and opens no collection content.

**Inputs**

| Field | Meaning |
| --- | --- |
| `session` | `current` (the default), `latest`, or a trail session identity |
| `view` | `summary` (the default), `events` or `sessions` |
| `kinds` | Event or tool kinds to keep, for `events` |
| `path` | An index-relative path prefix |
| `since_seq` | Return events after this sequence number |
| `limit`, `cursor`, `max_bytes` | 1 to 200 (default 50); a continuation; 8,192 bytes by default and 65,536 at most |

**Output,** schema `airk.trail.query/1`

| Field | Meaning |
| --- | --- |
| `outcome` | `found`, `no_session`, `recording_off` or `not_indexed`. All four are answers |
| `resolved_by` | `chat` when a Workbench chat is bound to the session, otherwise `latest` in the workspace |
| `session` | Identity, client, start, last event, turns |
| `summary` | Files read (a count), files edited (paths), searches, commands, and each test run: runner, selection, counts, failing names, exit state |
| `events` | Trail records, for `view: events` |
| `sessions` | Recent sessions in scope, for `view: sessions` |
| `gaps` | What this client cannot report, from a closed list: `no_tool_start`, `reads_as_commands`, `no_subagent_tools`, `no_background_completion` |
| `capture`, `retention_until` | The capture level in force, and when the records expire |
| `total`, `cursor`, `truncated` | As in other reads. A cut is always stated |

**Failure.** `invalid_input`; `scope_refused` when the session belongs to an index outside the caller's scope; `trail_unavailable` when the store cannot be read. A missing session is an outcome, and the reply never invents events.

**Uses.** An agent recovers what it did after a compaction. A second agent picks up where the first stopped. A skill's last step compares the agent's own claims with its receipts before it reports.

## 5. `workbench_context` and `workbench_propose`

These two are the only Workbench actions on MCP. Starting a chat, installing a skill and changing a setting belong to the person and have no MCP tool.

### `workbench_context` (native `airk_workbench_context`)

| | |
| --- | --- |
| **Inputs** | `parts`, a subset of `brief`, `pins`, `trail`, `suggested` and `map`; `max_bytes` (8,192 by default) |
| **Output,** `airk.workbench.context/1` | `outcome` (`found` or `no_chat`), `role`, `journey` and step, `brief`, `pins` with their sources, the `trail` digest, `suggested` locations, the session `map` when asked, `not_sent`, and the packet's `bytes` and `sha256` |
| **Failure** | `invalid_input`, `scope_refused`, `index_unavailable`. With no chat bound, the outcome is `no_chat` and only `map` is filled |

It returns the same packet Workbench shows the person, so what the agent reads and what the person reviewed cannot differ.

### `workbench_propose` (native `airk_workbench_propose`)

| | |
| --- | --- |
| **Inputs** | `kind` and its fields. `pin`: a path, a range and a reason. `note`: a title, up to 4 KiB of text, citations. `step_result`: a summary, changed paths, the tests it says it ran, open questions. `open`: a location to show |
| **Output,** `airk.workbench.proposal/1` | `outcome` (`queued`, `no_chat` or `inbox_full`), the proposal's identity, `state: pending`, its expiry |
| **Failure** | `invalid_input`, `proposal_too_large`, `scope_refused` |

Rules:

- **Inert.** A proposal changes nothing until the person accepts it in the panel. It never writes a file, runs a command or changes a setting.
- **Bounded.** At most 32 pending for a chat and 16 KiB each. An oversized proposal is refused, never cut.
- **Checked.** AIRK checks each citation against the live file (A15) and shows it as current, moved or not found.
- **Labelled.** The text is shown as the agent's, and a `step_result` appears beside the trail's receipts for the same turn.

The Explorer Assistance drafts and the Suggestions Inbox set the precedent. This replaces that separate server.

## 6. `airk_help` and the help index

### The tool

`airk_help` keeps its selectors: `topic`, `command`, `tool`, `question`, `max_bytes` and the continuation ([help contract](../../../../../crates/airk-mcp/src/help/CONTRACT.md)). I propose these additions.

| | |
| --- | --- |
| **New inputs** | `area`, from a closed list (`workbench`, `roles`, `indexing`, `search`, `agents`, `skills`, `trail`, `service`, `cli`, `mcp`, `troubleshooting`); `client` (`web`, `vscode` or `cli`), to prefer topics that apply |
| **New output fields** | On each document, `citation` (topic, heading, lines, help version) and `route`, the Workbench screen the topic describes. On the reply, `index` with its `source` (`index` or `bundled`) and publication |
| **Failure** | Unchanged. Nothing matching is a `note`, not an error. With no help index, the bundled ranker answers and `source` says `bundled` |

A second path, `/mcp/help`, lists only `airk_help` and reaches the same handler. The help chat gives its agent that path alone, so a help question cannot read project code.

### What the help index holds

| Indexed | Source today |
| --- | --- |
| The 116 question documents | `crates/airk-mcp/src/help/docs.md` |
| The structural topics | `help/topics.rs` |
| The 43 authored guides, including the four role guides | `packages/vscode/src/explorerHelp/*.md` |
| CLI command help | The generated `cli_commands.json` |
| Tool descriptions and schemas | The actual native catalog |
| **New:** a guide for each v2 screen and journey step, each skill's description, and the installed version's release notes | To be written |

Design documents, ledgers and dated plans are left out. The help contract already forbids presenting stale instructions as current.

### How it is built

1. **Build.** The existing generator already merges these sources into `packages/ui/generated/help-manifest.json`. A new step writes the manifest out as one Markdown file for each topic, with its identity, area, aliases, route and version in the front matter. That folder is the **help payload**, and it enters the install inventory with file digests.
2. **Install.** The service registers one service-owned index whose only source root is the payload folder, and runs the ordinary ingest, store and publication path over it. Lexical search is enough. Vectors are used when the local model is ready and are never required.
3. **Read.** `airk_help` in `question` mode runs the canonical search over that index and returns whole documents within the byte budget.

The help index is a system index. It belongs to no index set, cannot be selected as a project scope, is never a workspace default and is reported separately in usage. Only `airk_help` and the Help screen read it. Install starts with an empty catalog today, so adding this one index at install is decision 10.

### How answers cite, and how help stays current

- **Citations.** Each returned document carries its topic identity, heading, line range and help version. The Help screen always lists the retrieved topics with those citations. When an agent phrases the answer, its prose appears above the list as the agent's text, and the list remains the authority.
- **Version.** The help version equals the package version, which the contract already requires of the native and extension builds. The index's publication binds the payload digest, and an upgrade rebuilds it.
- **Coverage test.** The existing drift and findability tests stay. A new test fails the build when a screen route, a tool or a CLI command has no topic, and a question list for each v2 screen must return that screen's topic in the first three.
- **Fallback.** Until the index is ready, and whenever it cannot be read, the existing term ranker answers from the bundled documents.

## 7. Parity

The CLI, Admin, Workbench and MCP must return the same complete result for the same read.

| Read | CLI | UI | MCP |
| --- | --- | --- | --- |
| Trail | `airkctl tools call airk_trail_query`, and `airkctl trail sessions`, `show`, `events`, `clear` | The Trail screen and the chat panel | `trail_query` |
| Context | `airkctl tools call airk_workbench_context` | The Context panel and its complete JSON | `workbench_context` |
| Help | `airkctl tools call airk_help` | The Help screen | `airk_help` |

Each row gets a regression test that compares full results across the three transports, leaving out only transport identity and timing, and that exercises the native handler and the real CLI and MCP paths. `clear` is a mutation and stays with the CLI and the UI.
