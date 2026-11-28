# Agent assistance facts: contract

Owner: `airk-core/src/agent_assist.rs` (shapes and the compiled catalog) and
`airk-kernel/src/agent_assist.rs` (the lookup). Plan:
[back-to-rust.md](../../../../docs/arbiter/back-to-rust.md), section 10,
Phases 1 and 2. Recorded 28 November 2026 as the contract decisions those
phases require before their transports.

## Decision A1: the test-run catalog, `airk.test-catalog/1`

- One data file, `test_catalog.json`, compiled into the product with
  `include_str!` and validated when first used. Correcting an entry is a data
  change with a test.
- An entry groups languages that share test conventions. Each language of the
  indexer's adapter registry is in exactly one entry; the conformance test
  `airk-ingest/tests/test_catalog_conformance.rs` fails when a registered
  language has none, or the catalog names a language the registry does not.
- An entry either says `none` (no test convention of its own, with the
  reason) or gives: frameworks (literal markers and imports), test paths
  (folder segments, file-stem suffixes and prefixes, test-only extensions),
  pairing templates over `{stem}`, the project file that marks a test project,
  command templates for all tests, a file, a class and one test, whether a
  test file's stem names its class, a verification level and a note.
- Command templates may use only `{project}`, `{package}`, `{file}`,
  `{file_stem}`, `{dir}`, `{class}` and `{test}`; any other placeholder is
  refused when the catalog loads. A command is given only when every
  placeholder it uses has a value (no command without confidence).
- Verification levels: `verified` (run on a real project), `consistent`
  (checked against a real project's files and documentation), `catalog`
  (general knowledge only). All entries start at `catalog`; Phase 1 step 1.8
  raises them with its evidence.

## Decision A2: the `covering_tests` reply, `airk.agent.tests/1`

Input: `path` (an indexed file) and optional `symbol` (one name the file
defines). Output, `CoveringTests`:

| Field | Meaning |
| --- | --- |
| `schema` | `airk.agent.tests/1` |
| `target` | The input, echoed |
| `role` | `source`, `test`, `configuration`, `build` or `document`, from the catalog and the indexed language |
| `language`, `catalog_entry` | The file's indexed language and its catalog entry |
| `symbols` | The definitions links were sought for (names of 3 or more characters, common names left out) |
| `links` | At most 8 test files, strongest first, each with `evidence` (`reference`, `mention`, `naming`), `confidence` (`high`, `medium`, `low`), the target names it `uses`, the test definitions whose ranges use them (at most 6) and the framework recognized |
| `more_links` | Further linked test files beyond the 8 |
| `commands` | One command per selector, with `trust` (`verified`, `consistent`, `catalog`), the `project` file, the test files it `selects` and stated `preconditions` |
| `note` | Why there is no link, or no command; absent when both exist |
| `examined`, `examination_truncated` | Test files examined (at most 600) and whether the bound was reached |

Rules:

- A derived view of the current publication: nothing is stored, no index
  format or digest input changes (question 24 of section 6.10). It honors the
  read scope: the target must be readable in the scope.
- Evidence strength: a use inside a test definition is `reference`; a use
  elsewhere in a test file is `mention`; a paired file name with no use is
  `naming`. Confidence is `high` for a reference with two or more names used
  or with a paired name, `medium` for one name or a paired mention, `low`
  otherwise.
- A test file is never its own target: asking for one returns no links and
  says so. Languages whose entry is `none` return its reason.
- Static reading only. A test that reaches code through HTTP, reflection or
  generated clients is not seen, and the note says so. Nothing runs a test.
- Preconditions are listed only when the repository states them; the first
  version states none.

## Decision A3: what the operation is called and where it is served

The native operation is `airk_covering_tests`, a read in the evidence plane
with the same scope, admission and usage accounting as `airk_file_info`.
It is reachable from `airkctl tools call` for people and tools. It is not in
`MCP_TOOLS`: the agent surface changes only in Phase 4.

## Decision A4: the neutral hook event and reply, `airk.agent.hook/1`

- A client hook runs `airkctl hook <client>` (one stable command line for
  every event; Claude Code: `"<airkctl>" hook claude-code`, the path in forward
  slashes because Claude Code on Windows runs hook commands through Git Bash).
  The adapter reads the client's JSON on standard input (at most 1 MiB),
  translates it into `HookEvent`, sends the I1 control method `AgentHook`, and
  prints the client's output (Claude Code: `hookSpecificOutput` with
  `additionalContext`, only for events that take context) or nothing. It
  always exits 0 and prints nothing on any failure, refusal or unreachable
  service (fail open). It keeps no state.
- `HookEvent`: `schema`, `client` (`claude-code`), `session`, optional `agent`
  (the sub-agent), `cwd`, and `event`, one of `session_start {source}`,
  `subagent_start {agent_type}`, `user_prompt_submit`, `pre_tool_use {tool,
  paths}`, `post_tool_use {tool, paths}`, `pre_compact`, `session_end`. Tool
  kinds are `edit`, `read`, `search` and `other`. Fields are bounded (4 KiB
  each, 32 paths, no NUL); a client event AIRK does not handle is not sent.
- `HookReply`: `schema`, optional `add` (text for the agent's context), and
  `reason` (`added`, `not_indexed`, `silenced`, `nothing_to_add`,
  `already_supplied`, `budget_spent`, `observed`, `ended`, `failed`). The
  service never answers an error to a hook: a failure is `failed` with nothing
  added.
- The first version adds context only after an edit: for each edited file
  inside the located index, the `covering_tests` reply, rendered as at most four
  test files confirmed to exist in the working folder, why each covers the
  file, and the commands that select only those; at most 1,600 bytes. It
  never denies a tool, rewrites arguments, replaces results or runs tests.
  Session start and sub-agent start add the session map in Phase 3.

## Decision A5: the session record and its state file, `airk.agent.sessions/1`

- Keyed by client, session and sub-agent; a sub-agent's record is separate,
  so a fact given to the parent may still be given to a sub-agent once.
- Working state (files read and edited) is kept in memory only and ends one
  hour after the session's last event. The supplied-facts list (fact
  identifiers such as `tests:<path>`, with times) ends 24 hours after the last
  event and is kept in the owner-private file `agent-sessions.json` of the
  service's control folder, so it survives a restart. The file holds keys,
  times and fact identifiers only: no prompt text, no file content, no working
  folder. A damaged or foreign-schema file is ignored and replaced.
- Both parts end at once at the client's session end. Caps: 256 sessions (the
  oldest goes first), 512 facts and 2,048 paths a record. Budgets: 6 additions
  between two prompts and 60 a session.
- A fact is never added twice, except once after a compaction: the
  before-compaction event marks earlier additions as possibly forgotten.
- `airkctl agents sessions` lists the records (key, folder, last event,
  whether working state is held, facts given); `--clear` clears all, or one
  with `--client` and `--session`.

## Decision A6: from a working folder to an index

- The service lists every live index's enabled source folders and aliases
  from the catalog and picks the longest one that contains the working folder
  (separator-aware; case-insensitive on Windows and macOS). A worktree's main
  checkout is found from its `.git` file (`gitdir: <main>/.git/worktrees/<n>`).
- "Not indexed" is an ordinary reply, and so is a folder under one of the
  user's silent folders (`agent-silent-folders.json`, owner-private in the
  control folder, written by `airkctl agents silence`).

## Decision A7: the hook entries AIRK owns in a client's configuration

- Claude Code, at user level only (`CLAUDE_CONFIG_DIR/settings.json`, else
  `~/.claude/settings.json`); nothing is written into a repository.
- One group for each of `SessionStart`, `SubagentStart`, `UserPromptSubmit`,
  `PreToolUse` (matcher `*`), `PostToolUse` (matcher `*`), `PreCompact` and
  `SessionEnd`, each with one command hook running the stable command, with
  the client time limits 5, 5, 3, 3, 10, 3 and 3 seconds.
- A group is AIRK's when every hook in it runs a command naming `airkctl` and
  ending in ` hook claude-code`. `agents connect --client claude` and `agents
  hooks install` add or repair AIRK's groups; `agents hooks remove` removes only
  them (and an event key, or the `hooks` object, left empty by that); `agents
  hooks status` reports each event as installed and current or not. Every
  other hook and the file's layout are preserved (the JSONC editor).

### A7 amended, 28 November 2026: entries follow the installation

At the user's direction, so that an upgrade never leaves hooks pointing at a
stale program:

- Hook entries name only the verified installation's own `airkctl`
  (`record.executables.airkctl.path`; on Windows `{app}\bin\airkctl.exe`, a
  path without a version in it). Without a verified installation, `install`
  and `repair` refuse unless `--development` asks to write the running
  `airkctl`'s path. `agents connect --client claude` reports a refused hook
  edit beside its MCP result instead of failing.
- `agents hooks repair` rewrites AIRK's existing groups to the current command
  and changes nothing where AIRK has none, so it never adds hooks for a user
  who did not connect. The Windows installer runs it after setup completes an
  install or upgrade.
- `agents hooks remove` needs no installation (an entry may name a deleted
  program). The Windows installer runs it before removal, and `airkctl service
  uninstall` runs it before handing the uninstall to setup, reporting the
  outcome beside its result.
- All of these are best effort: a refused or failed edit is logged or
  reported and never fails an install, upgrade or uninstall.
- Not yet covered: the macOS and Linux installers (outside this campaign's
  Windows scope).
