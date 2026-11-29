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

## Decision A8: the session map, `airk.agent.map/1`

Recorded 28 November 2026 for Phase 3 (`docs/arbiter/back-to-rust.md`
section 6.10, "The session map" and "Map size").

| Field | Meaning |
| --- | --- |
| `schema` | `airk.agent.map/1` |
| `publication` | The publication token the map describes |
| `focus` | `full` at session start; `components` for a sub-agent that explores, searches, plans or researches; `testing` for any other sub-agent |
| `files` | Indexed files counted for the size rule |
| `budget_tokens` | Under 500 files 1,000; under 5,000 2,500; under 50,000 4,000; otherwise 6,000 |
| `approximate_tokens` | Bytes of `text` divided by four, rounded up; never above `budget_tokens` |
| `cuts` | Parts left out to fit; each is also said in `text` |
| `text` | The map: languages, test projects with catalog commands (placeholders `<Class>` and `<test>`), test folders, components and entry points |

- Built from index structure only: paths, languages, roles and project
  files classified by the test catalog (A1). No free text from a
  repository file is copied in, so a file cannot plant instructions in
  what the hooks inject. The hook prefixes it as facts, not instructions.
- Deterministic: the same publication and focus give the same bytes. The
  kernel holds at most 32 maps in memory, keyed by collection,
  publication and focus; a new publication makes a new map.
- Delivery: the session-start hook adds it once per session as fact
  `map` (A5), again after a compaction, and not on resume; a sub-agent
  start adds the focused map. The `airk_session_map` operation serves the
  same map to the CLI (`airkctl tools call airk_session_map`); it is not
  on MCP (A13).

## Decision A9: the `find_code` reply, `airk.agent.find/1`

Recorded 28 November 2026 for Phase 4 (plan section 10.4), before code; the
names and schemas are the accepted answer to question 23 of section 6.10.
Shapes: `airk-core/src/agent_assist/tools.rs`; lookup:
`airk-kernel/src/agent_assist/find.rs`.

Input, `FindRequest`: `query` (a name, a dotted or `::` name, or a phrase; 1 to
512 bytes, no NUL), optional `kind` (`definition`, `uses`, `text`), optional
`path` (an indexed path prefix, never absolute), optional `limit` (1 to 32,
default 8) and `detail` (default false). Without `kind` the order is
definitions first, then uses, then text. A phrase (anything that is not one
name) is searched as text only.

Output, `FindReply`:

| Field | Meaning |
| --- | --- |
| `schema` | `airk.agent.find/1` |
| `query`, `kind` | The input, echoed (`kind` absent when the default order was used) |
| `revision` | The index revision the reply describes (`airk-r1:...`) |
| `outcome` | `found`, `nothing_found` or `not_indexed` (the `path` filter names nothing indexed); all three are answers, not failures |
| `results` | At most `limit` locations, each with `path`, `line`, `kind` (what matched), `role` (the file's role, decision A2), `name` and `range` of the enclosing definition when one is indexed, and `live` (`current` or `moved`). A definition also carries `uses` (how many places the lexical index finds the name, other than its own definitions), up to 3 `first_uses` (`path:line`) and up to 3 covering test files (`tests`, from `covering_tests`) |
| `total` | Every location found before the cut; `total > results.len()` is a visible cut |
| `dropped` | Locations left out because live confirmation could not confirm them |
| `changed` | Cited files whose live bytes differ from the indexed ones |
| `limit_reached` | `time` or `size` when a bound stopped the work; absent otherwise |

`detail` adds each definition's `syntax_kind` and `signature` when indexed.

## Decision A10: the `related_code` reply, `airk.agent.related/1`

Input, `RelatedRequest`: exactly one of `target` (a path, a `path:line`, or a
symbol name) or `change` (1 to 1,024 bytes saying what is to be changed);
optional `purpose` (`change` or `trace`, default `change`); optional `since`
(a revision from an earlier reply, to report what changed after it); optional
`deadline_ms` (1 to 30,000) and `detail`.

Output, `RelatedReply`:

| Field | Meaning |
| --- | --- |
| `schema`, `purpose`, `revision` | `airk.agent.related/1`, the purpose served, the index revision |
| `target` | What the input resolved to (`path:start-end` and name), or absent with `outcome` `nothing_found` / `not_indexed` |
| `locations` | For `change`: 5 to 10 locations, each with `path`, `range`, `name`, `role` (`definition`, `caller`, `callee`, `configuration`, `document`), the file's role, `why` (one line built from index structure, never copied prose), `basis` (`fact` or `candidate`) and `live`. For `trace`: the path in order, entry point to outcome, with role `step` |
| `more` | Further locations found beyond the cut |
| `tests`, `commands` | The covering test files (path, tests inside, evidence) and the commands that run only those, from `covering_tests` of the target |
| `changed` | Cited files changed since `since` (republished in the index) or edited in the working folder and not yet indexed |
| `order` | `rule`, or `model` when the local model reranked (decision A12) |
| `dropped`, `limit_reached`, `note` | As in A9; `note` says why nothing was found |

Rules for both tools:

- **A candidate edge is a fact only when the called name has exactly one
  definition in scope.** Otherwise it is sent with `basis: candidate`, at most
  two per name, and never in hook additions (question 13).
- **Live confirmation (capability 7).** Before a location is sent, its file is
  compared with the indexed bytes in the registered source root, read-only. An
  unchanged file is `current`. A changed file is read (at most 4 MiB) and the
  location is re-located by its first indexed line, else by its name, nearest
  the indexed line: found is `moved` with the shifted range; not found, a
  missing file, or a file that cannot be read is dropped and counted.
- **Short by default.** A concise reply is at most 8 KiB of JSON for
  `find_code` and 12 KiB for `related_code`; `detail` raises both to 32 KiB.
  Entries are cut from the end and the cut is stated.
- Scope is the connection's; a path outside it is refused as for every read.
  Built from index structure only: no passage text is returned.
- Nothing runs a test, writes into a repository or reads outside registered
  roots.

## Decision A11: time limits and typed errors

- `find_code` works for at most 5 s; `related_code` for 15 s, or the caller's
  `deadline_ms` up to 30 s (section 6.10, "Time limits"). At the limit the
  reply holds what was found, with `limit_reached: time`. A late reply is
  never padded with unconfirmed locations.
- Errors are typed, as `{"error": {"code", "message"}}` in an error tool
  result: `invalid_input` (a field out of bounds, both or neither of `target`
  and `change`, an unknown `since`), `scope_refused` (the existing scope
  refusal) and `index_unavailable` (no current publication). "Not indexed" and
  "nothing found" are outcomes of a successful reply, not errors.

## Decision A12: optional reranking with the local model

`related_code` for `change` reorders its candidates with the resident local
model only when the native owner reports the model ready (no load is waited
for) and there are at least 12 candidates; the model sees the change text (or
the target name) and the indexed text of each candidate's file through the
canonical Focus path (`Kernel::focus_search`). Otherwise the order is by rule:
definition, then callers and callees with facts before candidates, then
configuration, then documents, each by path and line. The reply's `order`
says which applied.

## Decision A13: the agent surface becomes the two tools

The user's decision on question 22 (28 November 2026): the seven tools
`gather_context`, `search_passages`, `find_definition`,
`find_identifier_occurrences`, `read_indexed_range`, `outline_file` and
`list_indexed_files` are dropped from MCP outright, with no period of overlap
and no replacement notice. `MCP_TOOLS` (`airk-core/src/tool_names.rs`) is
exactly `find_code` and `related_code`, native `airk_find_code` and
`airk_related_code`; their public and operation names are the same, so they
need no rename row. Every other operation, the seven included, stays in the
native catalog for the CLI (`airkctl tools call`), Explorer and Workbench,
and an MCP call to any of them is refused as an unknown tool.

The MCP server instructions, the only AIRK text an MCP client places in an
agent's context, become one short statement of what the two tools return.
`airkctl agents connect` writes only MCP and hook configuration; no product
code installs a skill (checked 28 November 2026). The one skill file in the
tree, `crates/airkctl/skills/airk-tools/SKILL.md`, still describes the seven
dropped tools; only the study harness (`scripts/arbiter-answer-eval/`) reads
it, and the running Gecko series checks its digest, so it is left in place
and its removal is a follow-up for the harness owner. Help for people
(`airk_help`, CLI help, Explorer help) keeps every operation.

After a search or a read on tracing work, the after-tool hook offers two to
four `related_code` locations with `basis: fact` (decision A10), confirmed in
the working folder, once each a session and never a file the agent has
already read; nothing when the search or read named no indexed definition.
