# Agent evidence facts: contract

Owner: `airk-core/src/agent_assist.rs` (shapes and the compiled catalog) and
`airk-kernel/src/agent_assist.rs` (the lookup). Plan:
[back-to-rust.md](../../../../docs/history/campaigns/arbiter/back-to-rust.md), section 10,
Phases 1 and 2. Recorded 28 November 2026 as the contract decisions those
phases require before their transports.

Workbench v2 retires the legacy service hook session file and clear operation.
Hook output stays empty and qualified receipts belong to the Workbench trail.
`airk agents sessions --index <id>` lists retained Workbench trail sessions.
Add `--clear --session <id>` for a removal preview and use the returned review
with `--review <id>` to apply that exact Activity removal. Historical decisions
below describe the former hook session store. Existing legacy files are left
alone. [Current trail read and disclosure](../workbench_records/READ_CONTRACT.md)

## Decision A1: the test-run catalog, `airk.test-catalog/1`

- One data file, `test_catalog.json`, compiled into the product with
  `include_str!` and validated when first used. Correcting an entry is a data
  change with a test.
- The `shader-assembly` entry groups shader and assembly source files. Its
  languages and test-convention lookup are unchanged in 1.9.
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
defines). Under Trim Decision 180, the native argument decoder refuses
`assist_rank_permit` as an unknown field. Output, `CoveringTests`:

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
- For hook reads, each returned link may additionally carry up to 32
  `witnesses` in line order. Each witness identifies the enclosing `test`,
  target `symbol` and one-based reference `line` within that test file.
  Every hook link, including a mention or naming link without a witness, carries the indexed raw file's SHA-256 as
  `content_hash`. The hook consumer compares the digest with the working
  copy before relying on a previously observed line. An omitted witness
  provides no evidence for suppression.
- A hook command selecting a single xUnit method carries its short name in
  `method`. Its equality selector uses the qualified declaration in the
  indexed source. A literal file selector may instead carry `whole_file: true` for
  an explicitly file-level recommendation. Omit ambiguous or broader commands. Explicit covering-test
  requests retain their existing file-level command shapes.
- A hook reply may carry the source file's indexed SHA-256 as `target_hash`.
  A link's optional `verified_references` list (up to 32) records the
  attributed test, target member `symbol`, one-based test call `line`, and
  the target member's inclusive `source_start` and `source_end`. For C#
  xUnit, this requires a parsed direct call on an explicitly named type,
  a matching namespace and a unique indexed static member in the target
  file. For pytest, a top-level test can directly call a unique, undecorated
  module function imported from the test project's regular sibling `src`
  package. The test must explicitly prepend that directory and leave the
  import binding unshadowed. Qualified module calls also require an
  unambiguous package export. Verified pytest calls can carry the catalog's
  exact `file::test` selector. Dynamic dispatch, indirect helper calls,
  unproven import roots and ambiguous names leave that evidence absent.
  For a C# parser error at a conditional expression-bodied property, the
  lookup can recover one simple `#if`/`#else` pair by retaining each branch
  separately at its original offsets. Both complete trees must parse without
  errors and yield identical evidence. The same proof governs xUnit command
  selectors. Unresolved syntax elsewhere keeps the hook conservative.
  A lexical witness alone cannot establish a source-read recommendation.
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
It is reachable from `airk tools call` for people and tools. It is not in
`MCP_TOOLS`: the agent surface changes only in Phase 4.

## Decision A4: the neutral hook event and reply, `airk.agent.hook/1`

- A client hook runs `airk hook <client>` (one stable command line for
  every event; Claude Code: `"<airk>" hook claude-code`, the path in forward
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
- For Claude Code reads that reach EOF, the adapter drops the extra empty line
  the client counts after the final newline. Physical blank lines and
  non-EOF read bounds remain part of the observations.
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

### Workbench v2 recording-only transition

Decisions 9 and 10 supersede the A4 output behavior above. The command
always exits 0 with empty stdout and stderr, including when the service is
unavailable, returns a mismatched protocol, or returns a legacy addition.
The adapter sends only a structural prompt marker and keeps existing
typed receipt admission. Codex registration repair drops the old
`additionalContextLimit` field while preserving its command and timeout.

The existing event and reply wire shapes remain available for older clients.
The service returns an empty addition and an empty legacy prompt detector
list. An unbound I1 vendor session cannot create a Workbench trail row.
[Implementation and remaining admission work](../../../../docs/campaigns/workbench-v2/hooks-retirement.md)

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
- `airk agents sessions` lists the records (key, folder, last event,
  whether working state is held, facts given); `--clear` clears all, or one
  with `--client` and `--session`.

### A4/A5 amendment: observations and covering-test delivery

A successful read or search may carry up to 32 observations on its post-tool
event. Each observation carries a path and optionally both ends of an inclusive,
one-based line range proven by the returned result. Omission of the field is
the original event shape. Missing, failed, truncated or unrecognized results
establish at most the locations actually visible. For range evidence the adapter
sends one SHA-256 fingerprint per returned line, up to 256 lines across the
event. Suppressing a relationship requires matching fingerprints against the
current working copy and a confirmed indexed reference. The service accepts only
in-scope paths and retains bounded metadata in the session's working state.
Raw result text is never forwarded in this field or persisted.

Covering-test delivery checks the evidence for each test relationship and tracks
each delivered relationship and command separately. A filename alone cannot
suppress a relationship. A command's stated selections must agree with its
actual scope. Earlier observations of a file cease to establish its contents
after edits. Observation state follows session isolation, expiry and compaction.
The persisted supplied-fact list retains its existing format. Only facts
delivered within the output budget are marked supplied.

### A4 amendment: completed command results, `airk.agent.command-result/1`

Accepted 29 November 2026. The bounded `command_result` extension belongs
on an attributable terminal `PostToolUse` event for `Other`. The
[approved proposal](../../../../docs/history/campaigns/bearing/0R-receipt-observation-proposal.md)
owns the field meanings, budgets and [0E surface pin](../../../../docs/history/campaigns/bearing/0R-receipt-observation-proposal.md#0e-surface-pin).
The adapter parses the observed invocation and output once through the
[Core parser](receipt.rs) and sends only its typed observation. A bounded
unknown result carries no inferred execution. The read/search observation
format continues to carry only locations and fingerprints.

The observation binds the Cargo runner and dialect, versions, invocation
identity, effective directory and selection, exit and completion state,
capture completeness, overflow and the attributable target roster. Each
target has typed optional selected, executed and ignored counts and named
outcomes. An exit code alone cannot supply a count. Complete zero or named
absence requires a complete roster and reconciled summaries. An ignored
test counts as selected when the runner includes it in the selection.
Terminal passes and failures count as executed. Nextest is a recognized
dialect with an unsupported result pending separate 0E qualification.

Keep the 1 MiB adapter input ceiling. The parser accepts up to 64 KiB of
combined output, 4 KiB per record and 1,024 records. An observation allows
at most 16 target rows and 32 named outcomes in total. Use the proposal's
field limits and checked `u32` counts. Typed observations fit within
16 KiB and the I1 request within its 64 KiB frame. Structs and tagged
enums reject unknown fields. Receivers also check semantic bounds and
count consistency after decoding. Partial capture and overflow remain
visible and cannot establish a zero.

Part 2a implements the optional field and the
[stateless I1 capability read](../../../airk-ipc/CONTRACT.md#agent-hook-capabilities).
An explicit unknown contains only the schema and a closed `reason`.
The Windows Claude Code Bash hook can supply an invocation-only result
for a plain `cargo test` command, within the capture limits in A21.
Completed and failed client events both use `post_tool_use` with
`tool = other`. The client tool-call ID correlates the invocation and
the reported directory anchors its authorized scope. Neither supplies
a process identity, effective arguments, or a candidate witness.

The installed adapter makes the compatibility decision from the verified
installation and sends one `AgentHookReceipt` request. A21 governs when the
service consumes the extension. The earlier adapter used a stateless 50 ms
capability read before an instance-fenced `AgentHook`. The service retains
that wire path for earlier adapters. [Installed receipt admission](../../../airk-ipc/CONTRACT.md#installed-receipt-admission-1-december-2026)

Part 2b implements invocation-only receipt custody and delivery. Future
candidate evidence must verify scope, invocation and target before attaching the
completion worktree witness. It uses A15's live per-file checks, hashes
the admitted Cargo inputs and effective build selection within the
proposal's limits, and rechecks the same scope before delivery. Candidate
evidence requires an observed Cargo build and test, attributable
executables and coverage of the build interval through the completion
snapshot. Older, changed or unverifiable inputs leave an invocation
claim only. A verified executable seal can support a claim scoped to
that executable. Named-candidate status stays unknown without candidate
evidence.

Receipts and deduplication keys live in memory, keyed by actor, authorized
root and invocation. Apply the 16-per-actor, 256-global and 30-minute
limits, oldest-first eviction, and clear on session end, explicit clear,
logical reset, service restart or loss of scope. A new prompt clears intent
clues and can reuse the same actor's receipt. There is no inheritance.
The persisted session file, existing digest inputs and A14 settings stamp
stay unchanged. Opt-in full trace still records rendered additions. Raw
streams, argv and receipt objects are outside persisted state and traces.

## Decision A6: from a working folder to an index

- The service lists every live index's enabled source folders and aliases
  from the catalog and picks the longest one that contains the working folder
  (separator-aware; case-insensitive on Windows and macOS). Canonical and alias
  spellings of the same index share one owner. Distinct indexes at the
  same deepest match require explicit selection (`originating_index_required`).
  A worktree's main checkout is found from its `.git` file
  (`gitdir: <main>/.git/worktrees/<n>`) and uses the same rule.
- "Not indexed" is an ordinary reply, and so is a folder under one of the
  user's silent folders (`agent-silent-folders.json`, owner-private in the
  control folder, written by `airk agents silence`).

## Decision A7: the hook entries AIRK owns in a client's configuration

- Claude Code, at user level only (`CLAUDE_CONFIG_DIR/settings.json`, else
  `~/.claude/settings.json`); nothing is written into a repository.
- One group for each of `SessionStart`, `SubagentStart`, `UserPromptSubmit`,
  `PreToolUse` (matcher `*`), `PostToolUse` (matcher `*`), `PreCompact` and
  `SessionEnd`, each with one command hook running the stable command, with
  the client time limits 5, 5, 3, 3, 10, 3 and 3 seconds.
- A group is AIRK's when every hook in it runs a command naming `airk` and
  ending in ` hook claude-code`. `agents connect --client claude` and `agents
  hooks install` add or repair AIRK's groups; `agents hooks remove` removes only
  them (and an event key, or the `hooks` object, left empty by that); `agents
  hooks status` reports each event as installed and current or not. Every
  other hook and the file's layout are preserved (the JSONC editor).

### A7 amended, 28 November 2026: entries follow the installation

At the user's direction, so that an upgrade never leaves hooks pointing at a
stale program:

- Hook entries name only the verified installation's own `airk`. Use the
  absolute executable path resolved by the I4 reader from the program root and
  the record's relative executable path. The Windows path is
  `{app}\bin\airk.exe` and has no version in it. Without a verified installation, `install`
  and `repair` refuse unless `--development` asks to write the running
  `airk`'s path. `agents connect --client claude` reports a refused hook
  edit beside its MCP result instead of failing.
- `agents hooks repair` rewrites AIRK's existing groups to the current command
  and changes nothing where AIRK has none, so it never adds hooks for a user
  who did not connect. The Windows installer runs it after setup completes an
  install or upgrade.
- `agents hooks remove` needs no installation (an entry may name a deleted
  program). The Windows installer runs it before removal, and `airk service
  uninstall` runs it before handing the uninstall to setup, reporting the
  outcome beside its result.
- All of these are best effort: a refused or failed edit is logged or
  reported and never fails an install, upgrade or uninstall.
- Not yet covered: the macOS and Linux installers (outside this campaign's
  Windows scope).

### A4 and A7 amended, 28 November 2026: Codex and GitHub Copilot (Phase 6)

From the delivery probes of `docs/history/campaigns/arbiter/back-to-rust.md` section 5.10
(Codex 0.171.0, Copilot CLI 1.0.117):

- `HookClient` gains `codex` and `copilot`; `copilot` is Copilot's CLI and its
  VS Code agent, which share one hook runtime and one user configuration.
  The change is additive: an `airk.agent.hook/1` event or an
  `agent-sessions.json` key naming `claude-code` reads as before. Each
  client's family (`claude`, `codex`, `copilot`) selects its
  `map.clientCap.*`.
- `airk hook <client> [event]`. Codex sends Claude Code's field names
  (`session_id`, `cwd`, `hook_event_name`, `source`, `tool_name`,
  `tool_input`, `agent_id`, `agent_type`) and takes the same
  `hookSpecificOutput.additionalContext` output on the same five events.
  Copilot sends camelCase fields (`sessionId`, `cwd`, `source`, `toolName`,
  `toolArgs`, `agentId`, `agentType`) and no event name, so its command line
  carries the event (`hook copilot postToolUse`); it takes
  `{"additionalContext": ...}` on session start, sub-agent start, prompt and
  after a tool. Under a Claude Code event name Copilot sends Claude Code's
  fields, which the adapter also reads.
- Tool kinds: Codex `apply_patch` is an edit (paths from the patch's `***
  Add/Update/Delete File:` and `*** Move to:` lines, relative to `cwd`);
  Codex reads and searches through its shell, which is `other`. Copilot
  `apply_patch`, `edit`, `create`, `write`, `str_replace` and `insert` are
  edits, `view` a read, `rg`, `grep` and `glob` searches. Copilot's source
  `new` is a startup.
- A7 for the two clients, user level only, nothing in a repository:
  Codex in `CODEX_HOME/hooks.json` (else `~/.codex/hooks.json`), the same
  group shape as Claude Code, each handler with `command` (`"<airk>" hook
  codex`, forward slashes) and `commandWindows` (`& "<airk>" hook codex`:
  Codex runs Windows hooks through PowerShell, where a quoted program needs
  the call operator), `SessionEnd` at most 3 seconds (Codex's ceiling), and
  `additionalContextLimit` on `SessionStart` and `SubagentStart` set to the
  largest map budget plus a quarter, rounded up to a hundred (7,500 with the
  default budgets). Copilot in the `hooks` key of `COPILOT_HOME/settings.json`
  (else `~/.copilot/settings.json`), one entry per event with `bash`,
  `powershell` and `timeoutSec`, for `sessionStart`, `subagentStart`,
  `userPromptSubmitted`, `postToolUse`, `preCompact` and `sessionEnd`. No
  `preToolUse`: Copilot denies the tool call when that hook fails, so a
  missing `airk` would block every tool.
- An entry is AIRK's when every command field in it names `airk` and runs
  ` hook <adapter>` as a whole word. Codex skips a new or changed hook until
  the user trusts it (`/hooks` in Codex), and trust is tied to the hook's
  hash, so each command is one stable line naming the installed `airk` at
  its version-free path; `install` reports this beside a changed Codex file.
  A repair that changes a Codex limit or path needs the user's trust again.
- `agents connect --client codex` installs Codex's entries and `--client
  vscode` Copilot's, beside the MCP entry. `agents hooks <action> --client
  claude|codex|copilot` acts on one client; without `--client`, `install` is
  Claude Code's (as before) and `repair`, `remove` and `status` run for all
  three, each result under `clients`. `airk service uninstall` includes
  these results in its response. Windows setup selects each client separately
  so it can log which client and action failed and continue with the others.
- `map.clientCap.codex` now defaults to 0 (no cut), since the installed
  entries raise Codex's own limit (2,500 by default) above the largest map
  budget; set it to 2500 for entries written by hand.
- Known limits (section 5.10): Copilot fired no tool hook inside either
  sub-agent, so a Copilot sub-agent gets no covering tests or related
  locations; Copilot documents that its `general-purpose` sub-agent emits no
  start event (CLI 1.0.117 did emit one in the probe; VS Code was not
  probed), so such a sub-agent may get no map; context added at Copilot's
  `explore` sub-agent start did not reach that agent in the probe; whether
  Copilot runs session start again after compaction is not documented and
  was not probed; Codex sub-agents inherit the parent's session-start
  context, so a Codex sub-agent may see both maps.

### Manual hook setup, repair and removal

The [D8 writer contract](../../../airkctl/src/agents/config/CONTRACT.md) applies to automatic hook edits. AIRK can create an absent file without replacing another file when its path passes the private-file checks. Once the file exists, automatic replacement requires the retained-publication checks, including Git and package exclusions. Ordinary home profiles require a manual edit. A successful MCP connection can report a separate hook refusal.

1. Run `rk agents hooks status --client codex`, substituting `claude` or `copilot` as appropriate. The `file` field names the user-level file, `command` gives the installed executable and first event's command, and `events` reports the presence and currency of each entry. An ordinary profile can use these reads even when the writer refuses replacement, subject to its read checks.
2. For installation, open that file and append one AIRK entry to each event's array under the top-level `hooks` key. Create the key or array if missing. Use the installed executable's absolute, version-free path. The table below shows a single entry in each client's `SessionStart` or `sessionStart` array with default limits. Replace the sample path and JSON-escape the resulting command strings. The [event lists, shell quoting and entry builder](../../../airkctl/src/agents/config/hooks.rs) define the exact names, matchers, timeouts and platform commands for every event.
3. For repair, update the existing AIRK entries to match the current installed path and settings, filling any missing AIRK events. Preserve unrelated entries, including other handlers in an event array. For removal, delete only the AIRK entries. An event array or the `hooks` key can be removed when empty. Check the per-event results again with `agents hooks status`.
4. In Codex, run `/hooks` to review and trust new or changed entries, including edits to the command, timeout or context limit. Codex silently skips untrusted hooks.

| Client | Example entry for session start (one array element) |
| --- | --- |
| Claude Code | `{"hooks":[{"type":"command","command":"\"C:/AIRK/bin/airk.exe\" hook claude-code","timeout":5}]}` |
| Codex | `{"hooks":[{"type":"command","command":"\"C:/AIRK/bin/airk.exe\" hook codex","commandWindows":"& \"C:\\AIRK\\bin\\airk.exe\" hook codex","timeout":5,"additionalContextLimit":7500}]}` |
| Copilot | `{"type":"command","bash":"\"C:/AIRK/bin/airk.exe\" hook copilot sessionStart","powershell":"& \"C:\\AIRK\\bin\\airk.exe\" hook copilot sessionStart","timeoutSec":5}` |

## Decision A8: the session map, `airk.agent.map/1`

Recorded 28 November 2026 for Phase 3 (`docs/history/campaigns/arbiter/back-to-rust.md`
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
  same map to the CLI (`airk tools call airk_session_map`); it is not
  on MCP (A13).

## Decision A9: the `find_code` reply, `airk.agent.find/2`

Recorded 28 November 2026 for Phase 4 (plan section 10.4). Version 2 replaced
version 1 in Trim T07 (contract row 16 of
`docs/campaigns/trim/t06-t11-read-contract.md`). Nothing produces or reads
version 1 in the service, the hooks or the CLI; only the Workbench search view
still decodes it, until T12 replaces that view.

Input, `FindRequest`: `query` (a name, a dotted or `::` name, or a phrase; 1 to
512 bytes, no NUL), optional `kind` (`definition`, `uses`, `text`), optional
`path` (an indexed file or folder, matched by whole path components, never
absolute), optional `limit` (1 to 32, default 8) and `detail` (default false).
A continuing call also sends `continuation` and may send `context`, both from
the previous reply. `max_bytes` bounds the reply.

Output: `schema` and one `EvidenceReadReply` of a search
(`airk-core/src/evidence_read.rs`), produced by the service's one executor:

| Field | Meaning |
| --- | --- |
| `schema` | `airk.agent.find/2` |
| `status` | The scope, the folders read at which revisions, coverage with its gaps, and freshness |
| `result.output.results` | At most `limit` results, each with `at` (index, source root, path within it), `path` (the indexed spelling), `revision`, `content_hash`, `category`, `hit`, and when known `text`, `definition`, `verification` and `citation` |
| `result.output.total` | The number of results, exact or at least |
| `result.output.filtered` | Present when filters hid matches |
| `continuation` | The token of the next page, absent on the last |
| `context` | The scope digest and the publications this page describes |

`detail` adds each definition's `syntax_kind` and `signature` when indexed. An
empty result is a success. The version 1 fields `uses`, `first_uses`, `tests`,
`live`, `dropped`, `changed` and `settings` have no successor. The query is not
echoed.

## Decision A10: the `related_code` reply, `airk.agent.related/1`

Input, `RelatedRequest`: exactly one of `target` (a path, a `path:line`, or a
symbol name) or `change` (1 to 1,024 bytes saying what is to be changed);
optional `purpose` (`change` or `trace`, default `change`); optional
`deadline_ms` (1 to 30,000) and `detail`. There is no `since` (decision A15).

Output, `RelatedReply`:

| Field | Meaning |
| --- | --- |
| `schema`, `purpose`, `revision` | `airk.agent.related/1`, the purpose served, the index revision |
| `target` | What the input resolved to (`path:start-end` and name), or absent with `outcome` `nothing_found` / `not_indexed` |
| `locations` | For `change`: 5 to 10 locations, each with `path`, `range`, `name`, `role` (`definition`, `caller`, `callee`, `configuration`, `document`), the file's role, `why` (one line built from index structure, never copied prose), `basis` (`fact` or `candidate`) and `live`. For `trace`: the path in order, entry point to outcome, with role `step` |
| `more` | Further locations found beyond the cut |
| `tests`, `commands` | The covering test files (path, tests inside, evidence) and the commands that run only those, from `covering_tests` of the target |
| `changed` | Cited files whose live bytes differ from the index, found by the freshness check (decision A15) |
| `order` | `rule` for the related-location order |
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
- **Short by default.** A concise `related_code` reply is at most 12 KiB of
  JSON; `detail` raises it to 32 KiB. A `find_code` reply is fitted to its
  byte limit by the evidence executor.
  Entries are cut from the end and the cut is stated.
- Scope is the connection's; a path outside it is refused as for every read.
  Built from index structure only: no passage text is returned.
- Nothing runs a test, writes into a repository or reads outside registered
  roots.

### Workbench combined reads

This section describes `related_code`, until T11 replaces it. Find runs on the
evidence executor and has no combined composition. The A10 single-index reply
schema retains its established fields.
The combined agent-code path captures its additional provenance during the
same native read. It uses the authenticated revision and source projection
for that read and preserves the original indexed range before live
relocation. A live range describes the working file. A source mismatch,
missing file or incomplete check remains visible through the native
`changed`, `dropped`, limit and error fields and combined member
coverage. Supporting test and target references remain indexed
unless they have their own live observation. The full native payload stays
available in its own member result.

The A6 folder rule chooses the deepest containing registered source under
the same path policy. An equal-depth ambiguity requires a selected
origin. That decision applies when binding a new scope or admitting an
explicit location. It does not replace a conversation's authority on active
document changes.
[Combined agent evidence and scope](../combined_reads/CONTRACT.md#workbench-agent-code-evidence)

## Decision A11: time limits and typed errors

- `find_code` has the time limit of the evidence executor and refuses with its
  typed error (`EvidenceReadError`); the rest of this decision is about
  `related_code`. It works for at most 15 s, or the caller's
  `deadline_ms` up to 30 s (section 6.10, "Time limits"). At the limit the
  reply holds what was found, with `limit_reached: time`. A late reply is
  never padded with unconfirmed locations.
- Errors are typed, as `{"error": {"code", "message"}}` in an error tool
  result: `invalid_input` (a field out of bounds, both or neither of `target`
  and `change`), `scope_refused` (the existing scope
  refusal) and `index_unavailable` (no current publication). "Not indexed" and
  "nothing found" are outcomes of a successful reply, not errors.

## Workbench decision 64 · The `read_document` reply, `airk.agent.document/2`

The Core agent-assist contract owns the request, reply and refusal shapes.
The kernel serves one document from an authorized current publication
using the native outline, document facts and indexed range reads. No
calls to an extractor, passage ranker or model are needed at read time.
The public name is `read_document`, the native name is
`airk_read_document`, and the CLI entry is `airk read-document`. The
operation needs no rename-table row. [Workbench decision 64](../../../../docs/campaigns/workbench-v2/decisions.md)

Version 2 replaces version 1 without a compatibility reader. Decision 182
removed the `page` selector, which had no extractor behind it, and added the
native Office selectors, header reads, candidates and disclosures below.

### Request

| Field | Meaning |
| --- | --- |
| `path` | Required exact canonical indexed path, 1 to 4,096 UTF-8 bytes. Relative to the index namespace, including a registered root alias when the index uses one. |
| `index` | Optional native index ID or unambiguous index name within the admitted selection. It only narrows that selection. |
| `section` | Optional indexed heading, 1 to 512 UTF-8 bytes. An exact heading or its full indexed heading path selects its section, ending at the next heading of equal or higher level. Multiple identical matches require a more specific heading path. |
| `slide` | Optional PowerPoint slide number in presentation order, from 1. |
| `block` | Optional original Word paragraph number, from 1. It counts every paragraph, including empty ones and those inside tables. |
| `table` | Optional original Word table number, from 1. |
| `row` | Optional original row number, from 1, in the named `table` or `sheet`. |
| `sheet` | Optional exact indexed worksheet name, 1 to 256 UTF-8 bytes. |
| `range` | Optional A1 cell address or inclusive A1 rectangle within the named sheet, for example `B2:D5`. |
| `header` | Optional worksheet column header, 1 to 512 UTF-8 bytes, in the named sheet. The comparison ignores case and repeated whitespace. Add `phrase` or `row` to choose the row. |
| `phrase` | Optional literal phrase, 1 to 512 UTF-8 bytes, compared case-insensitively in the selected document span. A match returns its enclosing indexed section, slide, paragraph or cell. With `slide`, `block` or `table` it returns only the matching paragraphs or rows. With `header` it chooses the rows to read. Multiple matching locations are in document order. Matching uses indexed addressable text, with no cross-document lookup or ranking. |
| `detail` | Optional boolean, false by default. |
| `continuation` | Optional opaque token from the previous reply. Repeat the path and selection fields. |

`section`, `slide`, `block`, `table` and `sheet` are mutually exclusive. A
`range` or `header` requires a `sheet`. A `row` requires a `table` or
`sheet` and excludes `range`. `slide` applies to PPTX, `block` and `table` to
DOCX, and `sheet` to XLSX. The optional phrase narrows the selected span. A request without
selectors reads from the beginning. Unknown fields, NUL, blank selectors,
invalid ranges and selectors incompatible with the document format are
`invalid_input`.

### Reply

| Field | Meaning |
| --- | --- |
| `schema` | `airk.agent.document/2`. The typed reply does not decode with any other value. |
| `path`, `revision` | The one resolved indexed path and its verified publication token (`airk-r1:…`). |
| `outcome` | `found` when a selected location is established, `nothing_found` after a completed selection yields no locations within the reported coverage, `ambiguous` when a header read could mean more than one cell, or `incomplete` if a deadline stops the selection before its first match or a header read can name only evidence gaps. |
| `locations` | Ordered rows with `text`, one-based inclusive indexed `start_line` and `end_line`, and the exact native `location`. A row carries `heading_path` when known and `cell` when the text comes from a specific indexed worksheet cell. A cell row also carries `header` (its `text`, its own `cell` address and the `basis` that chose it) and `formula` (`text`, and `cached` when the row text is the stored result). A DOCX table row carries `blocks`, its first and last original paragraph numbers. `hidden` marks content the workbook hides. |
| `candidates` | Present with `ambiguous`. Each entry names the `sheet`, an exact A1 `range`, the matching `header` text and its `header_cell`. It carries no other cell text, and `locations` is empty. |
| `hidden_cells_omitted` | Present and true when the requested `range` holds a stored cell that the workbook hides, or when the reply leaves out the text of a hidden header. |
| `unavailable` | Selected content the reply cannot supply, by native location. For a slide: `notes`, `chart` or `image_text` that indexing did not extract. The list covers the selected slides, or only the slides a `phrase` matched, and uses at most a quarter of the reply. A longer list is cut and sets `indexed_detail_limited`. For a worksheet row in a header read: `header` when no header can be shown for the row, because none labels it or the workbook hides the one that does, and `cells` when the index did not keep every cell of the row that the read needs. Every such row has its own entry, and these entries page together with `candidates`. For a worksheet cell in `locations`: `formula`, with the cell's address in `cell`, when the index left the formula out because of a hidden header. The same page returns the cell with its cached value and without a `formula` object. An entry whose `cell` lies outside its own sheet row does not decode. |
| `truncated`, `limit_reached`, `continuation` | `truncated` is always present. A cut due to a response budget sets it to true, sets `limit_reached` to `size` or `time`, and supplies a token at the next unread location or UTF-8 boundary. |
| `indexed_detail_limited` | Boolean indicating whether retained index detail limits coverage, independently of reply pagination. |

Native locations preserve DOCX blocks (original paragraph
ordinals) and table rows, PPTX slides, worksheet rows and native line
coordinates for structured text documents. A DOCX section carries the
indexed heading path and keeps the locator for each constituent row.
DOCX table rows appear where the document has them and belong to the
heading above them. A PPTX heading governs its own slide only.
A deck with no text but with notes, charts or pictures stays indexed. Its read
is `nothing_found` with the `unavailable` list. A picture linked from outside
the deck is listed from its relationship, and AIRK never opens its target.
A worksheet-only or whole-workbook read can return indexed worksheet
row text. A cell-range read or spreadsheet phrase match uses retained
cell facts with exact A1 addresses. Native facts may contain a bounded
cell excerpt. Report limited detail when the selected cell text or
phrase coverage is limited by the retained facts. A range must never
substitute full row text, which could disclose adjacent cells. An omitted
value has no continuation beyond the text the index retained.

### Worksheet headers, ambiguity and hidden cells

Extraction records which table a row belongs to. A table the workbook
declares supplies its own range and header row. Only a table part that the
sheet references counts, and overlapping declared ranges make the workbook
malformed. Every other stored cell
belongs to a block bounded by blank rows or columns, so tables stacked or
side by side stay separate. A lone title or header row joins the one block
below it. The header of an undeclared block is its first row with two or
more stored values, and its `basis` says it is a candidate.

A header read returns cell text only when the selected rows belong to one
table, that table has one column with the header, and the phrase, if any,
matches one row. The index must hold complete evidence for the header row, the
phrase and every selected cell inside the selected coordinates. That includes a
read of a whole column. Otherwise the reply gives the
candidate ranges it knows and an `unavailable` entry for each row it cannot
settle. Its outcome is `ambiguous`, or `incomplete` when it knows no range.
This covers a repeated header, stacked or
side-by-side tables, a phrase that matches several rows, a matching row
outside every table, and cells the index did not keep. Shortened detail
elsewhere does not matter: a `range` whose cells are all kept still resolves.
The indexed row text holds every stored value, so a missing cell counts only
when that text repeats the header or phrase more often than the kept cells do.
Read a candidate's `range` to choose it. A matched row that
stores nothing in the column returns the empty cell's address and empty
text. Merged cells never supply a value.

A formula's text is never presented as its result. AIRK does not
recalculate, so `cached` true means the row text is the result the workbook
last stored, and `cached` false means it stored none.

Search and reads treat hidden content the same way. Hidden sheets, rows and
columns stay searchable, because a saved filter hides ordinary rows. Every
hidden cell in indexed row text has `[hidden]` after its label, so a search
hit shows it. A read by phrase, header, row, or sheet returns hidden content
with `hidden` true. A `range` read withholds each hidden cell, sets
`hidden_cells_omitted`, and never carries `hidden` true. To read a withheld
cell, select its `row` or a `phrase` in the sheet. Every detail level,
including Search Only, records which columns of a row are hidden. A
`hidden_cells` fact names them exactly, in spans such as `B:C,F` of at most
1,024 bytes, and up to eight such facts combine for one row. What does not fit
those facts or the 10,000 facts of a document becomes an `unknown_cells` fact with
the same spelling. When the other facts of a workbook already fill the 10,000,
one `table_cell` fact gives its place to these records. Only a fact whose column
the `table_row` fact of the same row also keeps can do so, and row facts never
change, so reads still find the cell. A workbook without such a fact is refused
because the document exceeds 10000 facts. A cell the index kept
states its own visibility, so an unknown span matters only for cells it did not
keep. No reply calls such a cell hidden. The reply sets `indexed_detail_limited`
instead. A whole row is `hidden` when an exact record, its kept row fact or a
kept cell says so, whatever else about the row is unknown. A `range` over every
column of a hidden row's table sets `hidden_cells_omitted` on the row fact alone.
A narrower one needs evidence for a cell inside it.

A header in a hidden sheet, row or column is a hidden cell like any other. Its
own row shows it, marked `[hidden]`. Nothing else repeats its text. Extraction
attaches a header to a cell only when the workbook shows the header, and row
text, range replies and candidates all use that one label. The other rows of
the table use cell addresses instead. A column that matches only a hidden header
is reported as a `header` gap, not as a candidate.

A formula can repeat a header as a column name or inside quoted text. When the
text of a hidden header occurs anywhere in a formula of the workbook, AIRK leaves
the whole formula out of the index. The comparison ignores case, repeated spaces
and the quotes that escape special characters. A short hidden header can therefore
withhold formulas that only happen to contain its letters. A formula is also
withheld when the workbook has too many hidden headers and formulas to compare
within 256 MiB of text. The cell keeps its cached value, its evidence says
`formula_withheld`, and a withheld formula with text does not decode. Row text
says `stored formula withheld` in place of the formula.

### Authority and bounds

Use the same live window scope admission as `find_code` and keep it
through delivery. Resolve the path exactly in the authorized selection
before loading document text. In a multi-index scope admit the unique
matching indexed document. An ambiguous match asks the caller to retry
with `index`. A selector outside the admitted selection is `scope_refused`, whether or not the file exists. Enforce the
virtual path and original source root restrictions and make no
out-of-scope existence checks. Pin one publication across native reads.
The reply answers from that publication and names it in `revision`. A
publication that is committed during the read does not end it. Confirm the live
source digest using the native guarded verification, without relocation, and
recheck authority and the saved file before delivering text. An edited or
missing live file cannot yield old text. The operation is read-only.

The tokenless same-user loopback returns the bounded indexed document
text under the same admission as the other MCP agent tools. Workbench
decisions 8 and 21 govern saved records. Decision 25's loopback peer,
Host and Origin checks still govern document requests. The seven
retrieval tools removed by A13 remain unknown on MCP, including
`search_passages` and `read_indexed_range`.

The complete serialized reply body is capped at 12 KiB, or 32 KiB with
`detail`. The five-second deadline includes scope admission, guarded
source verification, lookup and reply construction. An incomplete scan
cannot yield `nothing_found`. If a deadline expires before authority or
freshness can be confirmed, return the typed refusal and no text. A
continuation is bound to the selected publication, scope, exact path
and selectors, including `index` exactly as the caller sent it. An index ID, its
name and no `index` are three different selectors, even when they reach the
same document. It grants no authority, requires current admission and
freshness on every call and cannot change the selected document.

A continuation is stateless and it is not a secret. The service keeps no record
of it and does not authenticate it. It checks the version, the bounds and the
bindings. The same continuation with a changed, added or removed `index` is
refused before the reply holds any document text: `stale` for another admitted
index or spelling, `originating_index_required` when the read now needs an
`index`, and `scope_refused` for an index outside the scope. In a combined scope
the frontend seals the selector into the token it delivers, because the member
index receives the read without it.

A caller who builds or edits a token can choose the position where a page of
their own current read starts, and can resume that read under another spelling of
the same index. A first request with those selectors returns the same text to the
same caller. The caller cannot reach another index, path, publication or scope,
select hidden cells in a range, read a changed source or exceed a budget, because
every page goes through the same admission and checks as a first request. A
position outside the reply is `invalid_input`.

The service's one evidence executor runs this read since Trim T07. It decides
the selection, the folder that holds `path` and every refusal below that is
about scope, freshness or the page token, and returns them as its typed
`EvidenceReadError` (`invalid_arguments`, `scoped_read_unavailable`,
`stale_continuation`, `continuation_invalid`, `read_attempt_expired`). The codes
in this table are the kernel's reasons for one document; the executor passes on
those that reach it, and names a code file `use_file_tools`.

In that executor a continuation is bound to the digest of the whole request and
to the scope digest, not to a grant. An unchanged request therefore continues
after a reconnect, and a changed selector, limit, `detail`, scope or publication
refuses it. Every page also holds to the bytes that the service leaves for it
(`payload_bytes`), which may be less than the caps above. A page that cannot
deliver anything new is refused with `invalid_input` and issues no token.

Refusals use the A11 `{"error":{"code","message"}}` tool-error form, with
stable messages that disclose no other source roots or file content.

| Code | Condition |
| --- | --- |
| `invalid_input` | Invalid request, incompatible or ambiguous selector, or malformed continuation. |
| `scope_refused` | The path or read falls outside the admitted live scope, or that authority changes. |
| `originating_index_required` | The same path matches multiple selected indexes, or the index name is ambiguous. The message names `index` and asks for the native ID. |
| `index_unavailable` | The current publication is unavailable or its native read cannot be verified. |
| `not_indexed` | An admissible document path has no indexed document in the eligible publication. |
| `source_missing` | The path is indexed in the admitted scope, but its live source is gone. A caller without access to the path gets `scope_refused` or `not_indexed` instead. |
| `stale` | The live source differs from indexed bytes, or the continuation's publication, scope or selectors no longer match. |
| `unsupported_format` | The known format has no supported document extraction. |
| `use_file_tools` | The indexed content is code or plain text. The message directs the caller to its own file tools. |
| `source_unverified` | A guarded source check cannot establish freshness within its budget or deadline. |

Retain independent request and reply cases in
`fixtures/split/agent_document/contract.json` for a DOCX section, an XLSX
cell range, one-document phrase lookup, a paginated reply, and typed
refusals. The kernel test builds its own workbook, document and deck for
header, ambiguity, hidden-cell, table-row and slide cases. The expected text and coordinates come from the
document fixtures. Normalize only test-assigned publication and
continuation identities when comparing snapshots. Require exact field
and value equality across MCP, CLI and native when they use the same
publication and scope. The reply and cursor are transient and add no
persisted state format.

## Related-location order

`find_code` and `related_code` use ordinary retrieval, rule order and role
weights. Related locations list the definition first, followed by callers
and callees, configuration and documents. Structural facts precede
candidates, with paths and lines ordering equivalent locations. The reply
identifies its rule order.

## Decision A13: the agent surface becomes the two tools

The user's decision on question 22 (28 November 2026): the seven tools
`gather_context`, `search_passages`, `find_definition`,
`find_identifier_occurrences`, `read_indexed_range`, `outline_file` and
`list_indexed_files` are dropped from MCP outright, with no period of overlap
and no replacement notice. `MCP_TOOLS` (`airk-core/src/tool_names.rs`) is
exactly `find_code` and `related_code`, native `airk_find_code` and
`airk_related_code`; their public and operation names are the same, so they
need no rename row. The surviving native reads remain in the catalog for the CLI (`airk tools call`),
Admin and Workbench.

The resident MCP instructions describe its tools. `airk agents connect`
writes MCP and hook configuration. Workbench uses its owned base instructions
and tool guidance for the selected agent. Help documents the current tools.

Amended 28 November 2026 (question 29, approved for Phase 5): `airk_help` is
a third MCP tool. It answers how AIRK works from the bundled help documents
(`airk-mcp/src/help/CONTRACT.md`) and retrieves no code, so it does not compete
with the two agent tools. Its cost is one short definition in each session's
cached prefix.

After a search or a read on tracing work, the after-tool hook offers two to
four `related_code` locations with `basis: fact` (decision A10), confirmed in
the working folder, once each a session and never a file the agent has
already read; nothing when the search or read named no indexed definition.

## Decision A14: agent settings, `airk.agent.settings/1`

Decided by the user on 28 November 2026 (`docs/history/campaigns/arbiter/back-to-rust.md`
question 30): the tuning levers become settings, kept in one JSON file and
edited on an Admin page, so experiments change behavior without a rebuild.
Owner: `airk-core/src/agent_assist/settings.rs`.

**The file.** `agent-settings.json` in the service's control root, read and
written owner-private (`airk-ipc` private records). It is shaped like a VS Code
settings file: flat dotted keys, only values that differ from the default are
stored, and `//` and `/* */` comments and trailing commas are accepted when
read. Sections `[profile:NAME]` (letters, digits, `.`, `_`, `-`) and
`[repository:PATH]` override the global part. A write from Admin or
`AgentSettingsApply` rewrites the file whole, in catalog order, without
comments. At most 256 KiB and 64 sections.

**Resolution.** Compiled defaults, then the global part, then the repository
section whose path is the longest prefix of the index root, then the profile:
the one a hook event names (`AIRK_ASSIST_PROFILE` in the hook command's
environment, carried as `HookEvent.profile`), else `profile.active`. Keys
marked global-only are refused in sections. A value outside its limit, an
unknown key, a broken pair (`hooks.related.min` ≤ `hooks.related.max`,
`model.minCandidates` ≤ `model.maxCandidates`, `find.defaultLimit` ≤
`find.maxLimit`, `related.timeLimitMs` ≤ `related.maxDeadlineMs`) or an
unknown profile is reported in `problems` and the default is used. The file
is read again when its size or modification time changes, so a hand edit
takes effect on the next call.

**The catalog.** 172 keys in 19 groups as of A72. Text from A16 to A27 said 22 groups, but the settings macro has 19.
128 keys in 19 groups when this decision was recorded. Each key has a description, kind
(`boolean`, `integer`, `number`, `choice`, `text`, `words`), default and hard
limit; every default was the value built before this decision, so an absent
file changed nothing (checked by the existing kernel and end-to-end tests).
`hooks.facts.generatedOwner` (A16) keeps that rule: it defaults off and is
included in the digest like every other key.
The defaults are pinned in `settings.rs` tests. Values that stay compiled:
reply schemas, the security rules (maps from structure only, root isolation,
read-only sources) and the hard limits themselves.

**Methods.** `ControlMethod::AgentSettings { section }` answers
`ControlResponse::AgentSettings { document }` (`SettingsDocument`: path,
existence, revision, digest, every entry with its value in force and whether
the file stores it, the sections, the problems).
`ControlMethod::AgentSettingsApply { request }` (`SettingsApply`:
`expected_revision`, `section`, `changes` of key and optional value,
`restore_all`, `remove_section`) applies against the revision read; a change
without a value restores that key's default, `restore_all` restores every
value of the section. Refusals: `settings_revision_changed`,
`settings_unknown_key`, `settings_invalid_value`, `settings_global_only`,
`settings_section_invalid`, `settings_too_many_changes`,
`settings_too_many_sections`, `settings_too_large`, `settings_file_unreadable`,
`settings_write_failed`, `agent_settings_unavailable`. Both are Admin rows
(`agents.settings`, read; `agents.settings_apply`, natural mutation) in
`fixtures/split/i3/admin_operations.json`; the I3 schema carries both shapes.
The Admin page is the "Agent settings" view of the Agents destination, with
Restore Default on each row and Restore All Defaults for a section.

The retired keys `workbench.scoring.search` and `workbench.scoring.screenContext`
report `unknown_key` on load and leave the file usable. Applying either key
returns `settings_unknown_key`. The resolved digest covers the retained
settings in their declared order. [Decision 177](../../../../docs/campaigns/workbench-v2/decisions.md#decision-177--remove-gte-scoring-local-inference-and-vector-search-in-trim)

The flag `hooks.facts.coveringTests` controls all covering-test additions.
With that flag enabled, `hooks.covering.onRead` (default true) offers at
most one previously unseen relationship by default on a successful source
read whose returned lines establish the relevant definition. Read hints contain no run
command. `hooks.covering.includeCommand` controls commands after an edit.
The existing file and section formats accept either flag independently.
An older settings file inherits the new flag's compiled default.

A4 prompt events may include a `clues` object beside the existing `names`.
A17 adds the closed intent `change_configuration` for an explicit positive
change request naming `Knowledge:AllowLocalHttp` and one supported Compose
launch. It uses the existing identifier list and bounds. The adapter carries
the normalized key `Knowledge__AllowLocalHttp` and one of
`compose.knowledge.yaml` or `compose.private.yaml`. An older service rejects
the intent and the hook fails open. The adapter performs no retry.
Each of `identifiers`, `errors`, `symptoms` and `constraints` holds at most eight
values. Identifiers are bounded code-shaped names or relative paths. Errors
are recognized codes or standard phrases. Symptoms, constraints and the optional
task intent use a closed vocabulary. Adapters omit unsupported input, credential
contexts and arbitrarily quoted values. The service validates the fields, keeps
the supported inputs in transient session working state for relevant checks
and clears previous clues at the next prompt. The state file and hook traces
omit prompt clues.

**Receipts.** Every hook reply, `related_code`,
`covering_tests` and session map reply carries `settings`
(`SettingsStamp`: profile, 16-hex digest of the values in force, trace label).
With `trace.level` on, each hook event appends one JSON line to
`agent-trace.jsonl` in the control root (event, reason, bytes, time, shadow,
profile, digest, label; `full` adds the text), renamed to
`agent-trace.1.jsonl` past 16 MiB.

**Amendments to earlier decisions.**
- A4: `HookEvent.profile` (optional); `UserPromptSubmit { names }`, the
  identifiers and paths the adapter finds in a prompt (at most 32, 128 bytes
  each; never the prompt text), used only with `hooks.prompt.useNames`; new
  reasons `disabled`, `late` (an addition not ready by its
  `hooks.deadlineMs.*` deadline is dropped) and `shadow`; `HookReply.settings`.
- A5: the record keeps prompt names in working state, bytes added since the
  last prompt (`hooks.addition.maxBytesPerPrompt`) and whether its working
  state expired (`hooks.expired.stricter`). Neither is persisted.
- A7: install and repair write `hooks.timeoutSeconds.*` from the settings file
  of the installation's control root; a changed timeout is a repair.
- A8: the map budget, its parts, components, project reads, entry names, a
  client's cap, the sub-agent focus words, the facts prefix and path style
  are settings; the map is cached by settings digest, cap and working folder
  too; `map.center.*` centers a large index's components on the working folder.
- A9, A10: `Live::Unchecked` when `tools.liveCheck` samples or is off. A custom
  role weight can reorder text matches and related locations. Vector fallback
  follows `find.vectorFallback`.
- The four MCP handlers accept `assist_profile` and `assist_hook` (and for the
  map `max_tokens` and `folder`) from the hook path; they are not in the
  advertised schemas. MCP calls from an agent carry no session profile: they
  use `profile.active` and the repository section.

### Workbench v2 settings

This amendment covers decisions 6–9, 16 and 21. The AgentSettings owner
declares these global keys in the existing catalog and stores them in
`agent-settings.json`. A profile or repository override is refused under
A14. The default is compiled into every setting reader. The conversation's
**Allow sub-agents** choice starts unchecked and travels with the
human-confirmed Send. [Workbench decisions](../../../../docs/campaigns/workbench-v2/decisions.md)

| Key | Type and accepted values | Default |
| --- | --- | --- |
| `workbench.childLimit` | Integer from 1 through 4,294,967,295, the range of the host's nonzero u32 limit | 4 |
| `workbench.childLimitCautionAcceptedFor` | Integer 0 (no acceptance) or 5 through 4,294,967,295 | 0 |
| `tools.map.enabled` | Boolean for `airk_session_map` | false |
| `tools.coveringTests.enabled` | Boolean for `airk_covering_tests` | false |
| `tools.related.enabled` | Boolean for `related_code` and `airk_related_code` | false |
| `workbench.review.testPathPattern` | Nonempty Rust regex, at most 512 UTF-8 bytes, without control characters, subject to a bounded regex compile | Match test directories and common test file names |
| `workbench.records.activity.capture` | Choice `outline` or `full_text` | outline |
| `workbench.records.conversation.capture` | Choice `outline` or `full_text` | outline |
| `workbench.records.conversation.retention` | Choice `days_90` or `until_removed` | days_90 |
| `workbench.records.brief.retention` | Same retention choices | days_90 |
| `workbench.records.decision.retention` | Same retention choices | days_90 |
| `workbench.records.selectedEvidence.retention` | Same retention choices | days_90 |
| `workbench.records.changeReport.retention` | Same retention choices | days_90 |
| `workbench.records.reviewNote.retention` | Same retention choices | days_90 |
| `workbench.records.activity.retention` | Same retention choices | days_90 |
| `workbench.readWork.loopbackFullText` | Boolean, with the owner-only access rules below | false |

Workbench review captures the effective test-path pattern in each result. The
pattern controls review classification and stays outside the retrieval
settings digest. Use the revision-checked owner settings operation to change
it. A rejected pattern leaves the prior revision in place.

Decisions 53 and 54 add six optional global entries to the existing owner settings file.
The keys are `workbench.permissions.claude`, `workbench.permissions.codex`,
`workbench.permissions.copilot`, `workbench.permissions.grok`,
`workbench.permissions.agy` and `workbench.permissions.gemini`. Each accepts
`inherit` (the default), `full_access`, `automatic` or `ask_before_editing`.
Clearing a preference removes the key. The owner resolves a draft override,
then the selected agent's saved level, then Full access. The result names its
source as `draft`, `saved` or `factory`. Changing one agent's preference leaves
the other five and the independent child settings intact.

The optional global boolean `workbench.permissions.fullAccessAcknowledgedV1`
records acknowledgement of the warning “Full access lets the agent edit files
and run commands without asking.” Absence or false requires acknowledgement
before a Full access launch. Removing the key revokes it for all agents.
An unavailable, malformed or ambiguous global policy cannot authorize launch.
The protected global integer `workbench.permissions.generation` defaults to zero. The owner increments it under the settings write lock on every accepted permission mutation, including a repeated value or clear. An invalid or exhausted counter refuses writes. Generic apply and reset preserve it. Advancing this field prevents an earlier reviewed revision from recurring when consent is revoked. Permission preferences, generation and acknowledgement are excluded from the retrieval settings digest. The owner rereads their current file revision for permission review and admission. All writes
carry the expected global file revision. The native helper accepts one closed
agent ID and one named change for a reviewed revision under decision 55.

Use the authenticated owner I1 channel for every write to these keys.
The CLI, editor and project helper submit permission changes through
`WorkbenchPermissionApply`. The service owns the revision comparison and
generation increment. The CLI and VS Code use `AgentSettingsApplyOwner`
with the revision-checked `SettingsApply` body for the separate child settings.
The dedicated I1 disclosure operation handles the loopback key. The cookieless Admin
agents.settings_apply operation and all generic AgentSettingsApply
requests refuse an explicit change to any key in this amendment with
settings_owner_required. Restoring all defaults from those routes
preserves these keys. Those routes can still apply pre-existing
settings. Administrator HTTP origins and the native Admin broker do
not convey owner I1 settings authority. Agent CLIs and frozen packets
cannot supply either child setting.

Apply a limit above four and the acceptance for that exact value in the
same owner revision-checked write after showing the caution. The acceptance
applies to the stated limit. At a limit of four or fewer the acceptance
must be zero. Validate the entire candidate after applying all changes.
A candidate with a mismatched pair refuses the write with
`workbench_child_limit_caution_required`; an invalid type or range uses
`settings_invalid_value`. Restoring both defaults clears an earlier
acceptance. For a hand-edited file with a mismatched pair, expose the
pair's problem on the global settings read so the host can refuse enabled
child admission with `workbench_child_limit_caution_required`.
An invalid value, unavailable owner read, or service/catalog without both
keys refuses enabled child admission with `workbench_settings_unavailable`.
A verified read of an absent settings file supplies both compiled defaults.

The host reads the two child keys from one global AgentSettings response
from the same verified service instance. At Send, if Allow sub-agents is
enabled, the host freezes the validated u32 limit for that turn. The
turn's receipt carries that limit, or zero when Allow sub-agents is off.
Later settings changes apply to later turns. Child starts, terminal and
ambiguous children count toward the same per-turn allowance under the
host contract. Operating system resource bounds apply independently.
[Host child admission](../../../airkctl/src/workbench/CONTRACT.md#children)

The tool flags gate the explicit canonical operation across the surfaces
and aliases that serve it. A disabled invocation returns `tool_disabled`
in the existing error response for that transport. The service takes a
settings snapshot at admission, together with the native scope. The
session map and covering tests are native catalog operations. Public MCP
keeps the five-name discovery contract with `related_code` advertised and
its disabled invocation reported explicitly. Related leads in the trail
also honor the related flag and report unavailable lead coverage when off.
The old `hooks.facts.*` settings supply no tool opt-in. Every combination
of the tool flags keeps hook output empty. [MCP discovery](../../../airk-mcp/src/workbench_reads/CONTRACT.md)

The service takes one current global settings observation for capture
and retention at each record write. Apply both within the admitted write
alongside the class recording gate. Activity policies apply to trail
events and Activity records. Conversation capture projects prompt, reply,
attachment and attachment hash to null under outline. On-demand tools
confer no capture authority. An absent or invalid capture selection uses
outline. An absent or invalid retention selection uses days_90. Stamp
retention and admitted capture on the accepted row through the record
format owner. **Keep until I remove it** selects until_removed. A change
applies to new writes. Retained rows and retries use their original
acceptance metadata and the narrower capture rule. The resident service
takes capture and retention from AgentSettings, including when old
Workbench Store class-policy fields contain different values.
[Core Workbench record contract](../workbench_records/CONTRACT.md)

The dedicated owner-authenticated I1 disclosure operation reads and
edits `workbench.readWork.loopbackFullText` through AgentSettings. The
response and the enable action carry the warning “Local programs running
as you can read saved records when full text is enabled.” Generic
AgentSettings documents omit the entry and its stored value. Generic
AgentSettingsApply refuses explicit changes to the key and preserves it
during restore-all. Admin search, ToolsCall, MCP and generic I2 cannot
invoke the owner operation. The former experimental Workbench read-policy
file supplies no settings and is outside the AgentSettings format.

Sample the effective disclosure from the current authoritative settings
at loopback read and delivery admission. Serialize owner changes and
loopback delivery admission. Turning the setting off immediately admits
titles only and invalidates prior loopback cursors. The runtime binds each
cursor to the effective mode and an instance-local policy generation that
advances on every observed mode change, including off followed by on.
An identical accepted apply preserves the generation. On an unreadable or
invalid policy, use titles only. Read the current owner-private settings
bytes at the disclosure boundary so a file cache stamp cannot authorize
stale prose. Scope, retention and conversation exclusions apply to both
loopback disclosures. [I1 owner route](../../../airk-ipc/CONTRACT.md#workbench-loopback-disclosure) · [Saved-work read contract](../workbench_records/READ_CONTRACT.md#read_work)

The A14 settings digest is the first 16 lowercase hex characters of
SHA-256 over the compact UTF-8 JSON of the typed, resolved AssistSettings
in its declared field order. Every new value, including defaults and both
child keys, enters that serialization. Add the fields at the end of the
current settings order and in the table order above. Their serialized field
names use the listed keys with dots replaced by underscores and each camelCase
segment converted to snake_case. A missing key and an explicit default
produce the same resolved digest. Changing the accepted
value changes that digest, even when the setting will only be sampled by a
later turn or write. The file revision is the separate SHA-256 prefix of
the actual file bytes, or the existing `absent` sentinel. It is the
compare-and-apply condition. Neither value authorizes the owner-only read
or mutation. Pin the default resolved digest and independent changed-value
vectors when implementing the catalog. Test the caution pair and atomic
write against stale revisions, refusal of section overrides and generic
workbench writes including restore-all, runtime revocation, and each
tool flag through its real entry points.

## Decision A15: no change history; freshness from the file itself

Recorded 29 November 2026 with the user's approval of
[back-to-rust.md step 7.5](../../../../docs/history/campaigns/arbiter/back-to-rust.md#retiring-retained-change-history-75).
It amends A9 and A10.

- **History is retired.** AIRK keeps no record of past publications' changes.
  There is no `changes` operation, CLI change command.
- **`related_code` loses `since`.** A request that carries it is refused as an
  unknown field. `changed` lists cited files whose freshness check found the
  live file different from the index.
- **Freshness before authority.** Every location, test and fact that
  `find_code`, `related_code` or a hook addition states as fact passes one
  check of its file first:
  1. Size, modification time in nanoseconds and file identity equal the
     stored values, and the stored modification time is more than 2 seconds
     older than the indexing moment: current.
  2. Otherwise the live bytes, within the capability 7 bound, are hashed with
     SHA-256 and compared with `source_hash`. Equal: current, and the stored
     stat is refreshed without a publication.
  3. Different: the reply is built from the live file. A location is
     re-located as capability 7 does (`moved`) or dropped; a derived fact for
     that file is sent with `basis: candidate`, never as fact from the
     stored rows. Hook additions send no candidate.
  4. Missing, unreadable or over the bound: dropped and counted.
- Each location reports `live` as `current`, `moved` or, for text read live,
  `live`. The checker takes an injected clock and file observer, so its
  decisions are tested without the filesystem's timing.
- Saved evidence is checked the same way. Exact current conditional reads
  (`not_modified` for an unchanged token) are kept; they are not history.

## Decision A16: the maintained owner of a generated file (Bearing C2)

Recorded 29 November 2026 for Bearing Phase 2 item 2A
([coding playbook section 2](../../../../docs/history/campaigns/bearing/coding-playbook.md));
revised twice the same day after independent review, the second time to a
strict recognizer. It amends A4, A5 and A14 without changing the event, the
reply or the state file's format. Owner:
`airk-service/src/service_runtime/agent_hooks/generated.rs`, whose module
documentation lists the supported shape and every refusal; the admission step
is `Sessions::admit` in `session.rs`.

- **What is said.** After a completed read of a generated file, one
  conditional hint: the file is written by its generator (cited by the line of
  the recognized output-map entry); a change to per-entry values belongs in the
  generator's verified inputs (each cited by the line that reads it); a change
  to how the file's code is written belongs in the generator; then rerun it.
  No field owner is named in this slice: a requested field (for example
  munarium's HTTP path) still gets the conditional hint. Paths are inline code
  spans (or wiki links); the label says the facts were read from the working
  folder, not the index.
- **When.** A post-tool `read` whose observations carry returned line ranges
  with fingerprints for a file inside the located working folder. The first
  such file is resolved. Every returned line must match the current file, and
  the header line must be one of them; otherwise nothing is added. Every stated
  location is read from the live file at the event, so A15's freshness check
  holds by construction.
- **Recognized generator.** Python only, read by a complete tokenizer
  (strings with every quote form, escapes, backslash-newline, prefixes and
  f-string fields; comments; brackets; continuation lines). The header (first
  8 comment lines) names `<path>.py`. A top-level `def` returns, at its body's
  own indentation, a dict literal on one logical line, and exactly one direct
  key of such literals is a plain string literal naming the read file, compared
  through canonical paths. Assigned, printed, logged, nested, comprehension,
  splat, f-string and non-path-keyed maps, duplicates and tokenizer errors give
  nothing.
- **Recognized inputs.** The literal path argument of `open(ROOT / "p", ...)`
  without a write mode, or of `(ROOT / "p").read_text()`, `.read_bytes()` or
  `.open()` in a read mode, where `ROOT` is bound exactly once, at top level,
  to `Path(__file__)` steps that reach the repository root; the path has a data
  extension (`json`, `yaml`, `yml`, `toml`, `proto`, `graphql`, `gql`, `xml`,
  `csv`). No other path on the line counts; a current-folder or written path is
  not an input. A generated input is followed to its own verified generator,
  three generators deep. A missing, unreadable, outside or unverifiable input,
  or more than four inputs, gives nothing.
- **Contained, bounded work.** Each path is canonicalized and must lie under
  the canonical working-folder root; a non-regular file is refused before it is
  opened; the opened handle must be the same regular file (device and inode, or
  creation time, write time and size on Windows). One resolution opens at most
  24 files and reads at most 16 MiB, never past what remains; each generator is
  tokenized once; the tokenizer and recognizer check a cancellation flag as they
  go. At most one resolution runs per session and two across the service; more
  add nothing. The flag is set when the hook's wait ends by the deadline, by
  returning or by being dropped. The hint and the covering read that follows
  share this event's after-tool window; a step does not start once the window
  has ended. A hint too large for `hooks.addition.maxBytes`, a spent budget or
  an already-given fact leaves the ordinary path to run.
- **Facts and admission.** `generated:<index>:<worktree>:<file>`, where
  `<worktree>` is the first 16 hex digits of the SHA-256 of the canonical
  working-folder root, so linked worktrees never share suppression and the
  state file holds no folder (A5). The service takes a ticket at the event's
  admission, before any lookup: the record's generation (never reused in a
  service lifetime, so a session that ended and began again refuses older
  tickets), its prompt count and its working folder. Every prompt, including
  one whose event is switched off, starts a new turn. After resolving, under
  the session lock, the service rechecks the deadline and the ticket, then
  decides, charges and records the fact with the repository-scoped budgets in
  one step; a newer turn, an ended session or another folder drops the result
  uncharged; a full fact list adds nothing. In shadow mode nothing is charged
  or recorded.
- **Settings.** `hooks.facts.generatedOwner` defaults off (the user's
  decision of 29 November 2026); with it off the ordinary read path runs
  unchanged. It accepts profile and repository sections. It is included in the
  settings digest like every other key, so adding it changed the default
  configuration's digest once, from `5ad3b26940cdb2e2` to `7f226c0918d33d2a`.
- **Safety bounds.** Brackets and strings nested inside f-string fields are
  followed at most 64 deep; deeper input is refused, with no unbounded
  recursion. A read is capped at its limit plus one byte into a buffer sized
  from the limit, never from a length the file reports; more is refused. Every
  prompt, enabled or not, starts a new turn before any lookup. A poisoned lock,
  a failed or panicked resolution, or any C2 error leaves the ordinary path
  (covering, related locations, the existing reply) to run.
- **Recorded exceptions.** A parent directory swapped for a link between the
  canonical check and the open (local only; the switch ships off); blocking
  disk calls that cannot be interrupted while holding a slot; the state file
  written synchronously under the session lock.
- **Not claimed.** Field-level ownership; generators in other languages or
  other shapes; checked-in (Git) status; freshness of the output against its
  generator (the generator is never run); reachability of the returning
  function; a path swapped between the canonical check and the open, beyond the
  handle identity check.

## Decision A17: the effective setting for a named launch (Bearing C3)

Recorded 29 November 2026 from the user's accepted Bearing decisions. Owners
are `prompt.rs`, `settings.rs`, and
`airk-service/src/service_runtime/agent_hooks/configuration.rs`.
The worktree resolver is read-only and answers only for
`Knowledge:AllowLocalHttp` in the supported .NET 10 loader and named Compose
launches. It uses the reviewed askthefiles loader at
`f8081f521930a5d311896fdd574561d9190cf1d7` or the exact minimal loader form
documented in the resolver.

- **When.** A positive change request states this key and an explicit knowledge
  or private Compose launch. A completed read returns matching fingerprints at
  a loader, setting or selected profile anchor inside that worktree. The launch
  identity follows the documented recipe in the live source. An implicit,
  unsupported or ambiguous launch leaves the ordinary read path available.
  AIRK's own settings profile continues to select AIRK settings.
- **Evidence and wording.** Precedence follows the module's pinned .NET 10
  rule, the recognized loader's additions and the observed Compose file order.
  A verified assignment requires every higher source to be observed or ruled
  out. When an unresolved source might win, give the observed configured
  boolean, its location and the condition under which it applies. Opened
  sources are bounded to 16 paths, 128 KiB per file and 512 KiB total. The
  SDK loader also requires a stable, bounded inventory of its project tree.
  Any other C# source with a potentially competing loader name, including
  `AddOptions`, unsupported identifier spelling or conditional compilation
  leaves the resolution open. An ancestor build props or targets file leaves
  the loader unproved, except for the repository-root props file whose exact
  supported contents the reader verifies. The inventory and ancestor checks
  repeat before delivery. Rooted file opens refuse redirected sources. Source identities and write times
  are checked again after resolution. Repository snippets, other setting
  values, raw argv, runtime mount contents and secrets stay out of the hint.
  The inline result describes the documented launch and does not attest a
  running process. External images, app arguments and mounted configuration
  remain unobservable without the required source evidence.
- **Admission.** C3 follows C2 inside the same after-tool deadline and uses the
  same bounded background gate and atomic session admission. The scope is an
  explicit prompt and its worktree before the first edit. Later prompts,
  compaction, expiry, session end and edits invalidate it. The ticket and
  applicable launch are checked again under the session lock. The fact ID is
  a digest of the index, worktree, recipe and rendered conclusion. Only
  delivered complete hints spend the existing prompt/session and byte budgets.
  An inapplicable, failed, duplicate or over-budget hint leaves other read
  handling available within the remaining window.
- **Settings.** `hooks.facts.configurationOverrides` defaults off and is
  repository/profile scoped. The key is a normal A14 digest input. Adding it
  changed the default digest from `7f226c0918d33d2a` to `c261bcd38887257f`.
  Clues used for C3 stay in working memory for its own session checks.
  The event and reply fields and the persisted session format are unchanged.

## Decision A18: explain the active source conditional (Bearing N20)

After a direct behavior question and a completed read of a Rust mode
selector, the hook supplies the setting, literal default, accepted values, and
branch and error locations. The owner is
`airk-service/src/service_runtime/agent_hooks/behavior.rs`.

- **Intent.** A14 adds the closed `explain_behavior` intent. The existing
  bounded identifier list carries an optional literal mode and requested
  revision using the reserved `mode_value.` and `mode_revision.` prefixes.
  The request scope is transient and worktree-bound. Older services reject the
  new intent and the adapter fails open without retrying.
- **Source.** A bounded Rust tokenizer recognizes a literal standard-library
  environment read feeding a literal `match` or equality `if` chain. It can
  follow an immutable local binding or an injected lookup with a unique
  same-file wrapper passing through its argument to the standard environment
  reader. Unverified helpers and conditionally available Rust items supply
  nothing. A possible local or imported binding for `std` defeats the standard
  environment claim. A possible binding for `Err` defeats an error site spelled
  with that name. A single completed Rust read must include a matching
  selector-header fingerprint. Ambiguous selectors, changed evidence and
  exhausted bounds give no fact.
- **Resolution.** A named value binds to its accepted branch. An unnamed
  value retains the branch alternatives. A source default applies if the
  selector receives no value. A Compose setting in an unbound service
  can corroborate uncertainty about deployment. It does not supply an override
  citation or value. A requested revision yields a condition until the source
  selector itself can be pinned to that revision.
- **Citations.** Branch and error sites cite the live read. Up to four
  additional files can supply observed Compose evidence or revalidated,
  unique indexed function declarations for simple call targets. The hook
  emits no excerpts, application behavior summaries, runtime values or secrets.
- **Admission.** A64's prompt permit stores a typed worktree-bound task
  slot. One bounded resolution includes the index lookup and both blocking
  stages. The guarded fact uses a rooted evidence receipt and admission checks
  its slot ID and ticket. The worktree qualifies the fact ID. Declined results
  leave the ordinary path available within the remaining window.
- **Settings.** `hooks.facts.profileConditionals` defaults off and enters
  the A14 digest normally. The event, reply and persisted session shapes
  are unchanged.

## Decision A19: branches of one generic error (Bearing C7)

Recorded 29 November 2026 from the user's accepted Bearing decisions. Owners
are `prompt.rs`, `settings.rs`, and
`airk-service/src/service_runtime/agent_hooks/diagnostic.rs`. The recognizer
reads only the files a completed search or read already named.

- **When.** The prompt explicitly asks to diagnose a failure, error, or
  exception. A negation, or a request that appears only inside quotes, does
  not. `diagnose_error` is one closed A14 intent and carries no prompt text.
  An older service rejects the value and the hook fails open, with no retry.
  A completed read or search then returns line fingerprints for the files it
  named. The scope is that prompt and its worktree until the next prompt, an
  edit, compaction, or a cleared session.
- **Evidence and wording.** A reporting method is one method with two or more
  `throw new Type("same literal")` sites. Every one of those lines must be
  inside the returned ranges, and every returned line hash must match the
  file. Exactly one such method is reported. A single same-text throw in
  another method, including an unrelated test, is not a branch. A heading in
  a non-source file is not a branch. Each branch names its throw as
  `path:line` and the nearest preceding distinct C# `.Debug(` call. The
  message and that Debug text are short quoted literals from the file. When
  the call is written only when a boolean assigned in the same method is
  true, the hint names that call. The hint states that the message alone
  cannot select a branch, and it gives a trigger for each branch taken from
  the condition in the named file. It does not claim one root cause. Files
  are bounded to 8 paths, 128 KiB each and 512 KiB total. A source file whose
  strings the scanner cannot track is refused. Secrets and raw excerpts stay
  out of the hint; only a short Debug literal that passes the secret check
  is quoted.
- **Admission.** C7 follows C2 and C3 inside the same after-tool deadline and
  uses the same bounded background gate and atomic session admission. The
  turn ticket is taken at admission and checked again before delivery. The
  fact ID is a digest of the index, worktree, message identity and rendered
  text. Only a complete hint spends the existing prompt, session and byte
  budgets. A disabled switch, a missing request, a stale hash, an over-bound
  read, or any other incomplete result leaves the ordinary path available.
- **Settings.** `hooks.facts.diagnosticBranches` defaults off and is
  repository/profile scoped. The catalog is 146 keys in 19 groups. The key is
  a normal digest input. Adding it changed the default digest from
  `8ec7a74ff85c53fc` to `5f0e25daeddd6ef2`. The diagnose scope stays in
  working memory and is not part of the persisted session. The event and
  reply fields are unchanged.

## Decision A20: fact-checking documentation against versioned source (Bearing N8)

Recorded 30 November 2026 from the user's accepted Bearing decisions. Owners
are `prompt.rs`, `settings.rs`, and
`airk-service/src/service_runtime/agent_hooks/claims.rs`.

- **When.** The prompt is an explicit positive fact-check request (the closed
  A14 intent `fact_check`: "fact-check ...", "check whether ... matches the
  source", "review/audit/verify ... for accuracy"). A negated, quoted or
  indirect mention is not a request. An older service rejects the intent value
  and falls through to the ordinary path; there is no retry path. A completed
  read of a `.md` or `.markdown` file returns matching line fingerprints for
  the lines the claims sit on.
- **Closed claim shapes.** Only three shapes are recognized, on observed lines
  only: a table row naming an environment variable or setting with its default
  (including a `NAME / _SUFFIX` composite with `a / b / c` defaults), a stated
  source or current version against the nearest manifest `version`, and a
  stated required Rust version against `rust-version`. A name must be read
  exactly once as a literal in non-test `.rs` code below the document's
  package. The default must be mechanically evaluable: a literal or integer
  argument, `unwrap_or`, or a field of a named constant profile. Every other
  claim, correct statement, unverifiable value and ambiguous name gets no
  delivery.
- **Scope.** A claim under a released-version heading (any ancestor heading, not
  only the nearest), inside a fenced block or HTML comment, or qualified by
  since/as of/before/until/prior to, is a historical or illustrative statement
  and is never corrected against the present source. The service does not read
  release tags, so claims scoped to a release stay silent.
- **Narrowing (refuse rather than infer).** A contradiction is reported only
  when the claim's setting name, unit and value form match the single source
  site exactly. The name must occur once in non-test, non-comment code, read
  through `env::var(..).unwrap_or(..)` or through a helper defined once whose
  body reads the environment; a comma-argument call on `env::var` or an
  unwrap on a local `var` is refused. A name ending `_MIB` needs a mebibyte
  helper and an exactly divisible byte constant; `_SECS`/`_SECONDS` need
  seconds (a `Duration` read through `.as_secs()`, or a seconds field); any
  other unit is unresolved. The claimed number must be a plain decimal (no
  sign, zero padding, separators or unit text). A constant profile needs one
  `impl` owner, one constant and one binding in the enclosing function. A
  version or `rust-version` is bound to the nearest manifest: a literal in
  `[package]`, or `key.workspace = true` climbing to `[workspace.package]`; a
  package that declares neither refuses. An eligible source file that cannot
  be read, or a cancelled check, leaves the claim unresolved. Provisional and
  off-by-default qualifiers are kept only when not negated.
- **Evidence and wording.** A delivery states the documented value, the source
  value and the source `path:line` (and the constant's line when a profile
  supplies it). It does not state a commit. It keeps the
  qualifiers: allowed values, "applies to X only", provisional, off by default,
  floor, platform notes, the section's stable or fail-closed statement, a
  source-declared `NAME=value requires OTHER` condition and a source comment
  calling a documented-provisional profile frozen. Credential-looking names,
  values, paths and prose never appear. Bounds are 256 KiB for the document,
  512 KiB per source file, 8 MiB and 400 files in total, 4,000 directory
  entries, depth 8, 24 claims, 6 names per row and 6 findings. Files are opened
  through an owned directory handle (no redirected component) and their
  identities are checked again before delivery.
- **Admission.** N8 follows C2 and C3 inside the same after-tool deadline, with
  the same background gate, turn ticket and atomic session admission. The fact
  ID is a digest of the index, worktree and rendered conclusion. An
  inapplicable, failed, cancelled or over-bound check leaves other read
  handling available.
- **Settings.** `hooks.facts.claimSources` defaults off and is repository and
  profile scoped. It is a normal A14 digest input; adding it changed the
  default digest to `350c370b0bf5b951` (re-pinned when sibling switches
  merge). The event and reply fields and the persisted session format are
  unchanged.

A64 migration. The request is a `TaskKind::ClaimCheck` slot installed by
`finish_hook_prompt` (the per-case session field is gone). One `Resolution`
covers the blocking read; the document, manifests and sources are loaded only
through `Evidence`, the source listing and every file charge the scan budget,
and the reply is built only from `render_token`/`render_citation`/`FactText`.
Names are identifier tokens and values are value tokens, so a claimed or actual
value containing a colon (for example a socket address) delivers nothing. A
Keep qualifier is a typed variant rendered from guarded tokens; one that cannot
render is omitted, and a finding that cannot render is dropped whole. Admission
takes only the `VerifiedFact` and rechecks the slot id. The document line
citation keeps the established `` `path`:line `` form.

Narrow pass (Codex2 review of `af2ee232`). Each change refuses rather than
guesses:
- **Helper binding.** A helper default counts only when the helper is defined
  once as `fn helper(key, fallback, ..)`, every `env::var`/`env::var_os` read in
  its body takes exactly its first parameter, its second parameter is used, and
  its body holds no raw string. A quoted name whose only occurrence lies in a
  raw string literal is not a live read.
- **Source listing.** The listing refuses an unreadable entry, a link, an entry
  that is neither file nor directory, and a directory whose canonical path is
  not its own place under the root. Every listed directory is listed again just
  before verification; any added, removed or replaced entry refuses the fact.
- **Markdown visibility.** A fence closes only on the same character, at least
  as long, with nothing after it. Headings inside fences or comments do not take
  part in the released-version ancestor walk.
- **Qualifier polarity and binding.** A fail-closed line with a negation (not,
  never, no longer, no, `n't`) or the word unstable refuses the row; "stable"
  counts only as a whole word. A `NAME=value requires TARGET` message counts
  only when it is returned as an error (`return Err(`, `Err(`, `bail!(`,
  `anyhow!(`) directly under an `if` guard; otherwise the row is refused.
- **Bounded rescans.** Each lookup, helper check and prefix probe charges one
  unit per source file and per 4 KiB and checks cancellation per file, within a
  400,000-unit lookup allowance.

Recorded exceptions: the guard above a requirement message is not proved to
test the same values; a helper that reaches the environment through another
helper is not followed; a directory replaced and restored between the two
listings is not detected; and the source listing uses path names checked by
canonical path rather than pinned directory handles, because the shared
evidence reader has no rooted listing.

## Decision A21: invocation-only command receipts (Bearing 1A receipts)

`hooks.facts.commandReceipts` is a global switch, off by default, in the
A14 digest. Added after A20's switch, it changes the default digest from
`350c370b0bf5b951` to `13d38d99165e3636`; N20's A18 field, merged after it, made the default `e128137b61c7fe4f`, and N32's A22 field made it `61b55576c66b9c8d`. I1 can advertise
`command_result/1` only while the switch is on. The service consumes receipts
on the installed admission path or the legacy instance-fenced path. The
ordinary event still runs with the switch off.

The Windows Claude Code 2.1.330 0E capture pins the Bash adapter shape.
`PostToolUse` carries merged output in `tool_response.stdout` and
empty `stderr`. The result has `interrupted`, `isImage` and
`noOutputExpected`, with no observed exit code. Images are refused.
`PostToolUseFailure` carries `error` and `is_interrupt` and has no
`tool_response`. A leading `Exit code N` line reports the exit and
the remainder is one merged stream. The adapter registers the failure
event for Bash under the ordinary post-tool timeout and returns context
under the original client event name.
[Claude Code failure hook](https://code.claude.com/docs/en/hooks#posttoolusefailure-decision-control)

A `persistedOutputPath` or `persistedOutputSize` reports host truncation.
The capture retained the first 30,000 characters without an in-band
marker. The adapter marks byte overflow and never follows the saved path.
An interruption flag reports cancellation. `timedOutAfterMs` reports
the host's wait limit and a `backgroundTaskId` can name a command
still running. Neither proves an underlying process exit or pass.

The capture correlates the event by session and tool-call ID. The
adapter qualifies only plain direct command text. Actual child argv,
toolchain versions, package identity and the effective executable
roster remain unobserved. The Cargo reader admits one reconciled
failed unit-test suite after Cargo's observed status 101 and failure
footer. The one row carries a redacted executable label and the roster
stays partial. The Windows hook recognizes the Cargo 1.100 build-unit
executable suffix and the earlier `deps` suffix. The directory hash in the
build-unit suffix must match the executable hash. An explicit Cargo library
invocation can carry the optional
`cargo_lib_rebuild` witness from A73. The witness identifies the reported
build package and a directory digest. The suite row still carries the
redacted executable label and an unknown package. A success-shaped result
cannot establish a pass or an invocation-wide zero without further evidence.

The adapter parses command output once. For Cargo, the service revalidates
the typed observation and pin, then binds the command selection,
completion, executable identities and counts to the actor, authorized
index, physical worktree, effective command directory and invocation.
Unattributed, unsupported or malformed extensions supply nothing.
Truncation, interruption, overflow, build or discovery alone, and an
incomplete executable roster are incomplete evidence. A reconciled
failed suite may identify the exact failed test. Incomplete receipts
cannot claim a pass or an invocation-wide zero. A completed zero or a
similar test name cannot verify execution of the requested test. A
completed roster is reconciled across all executables before delivery.

An explicit request with exactly one qualified Rust test name can use
the same event's invocation or a uniquely matching cached run on a
follow-up prompt. Use the current turn ticket, exact target and name,
the ordinary hook deadline and addition budgets, and atomic admission
under the hook state lock. Receipt delivery charges the usual in-memory
budgets and supplies the receipt once during its cache lifetime. It adds
no persistent fact identifier. Shadow mode does not charge or consume it.
A64 binds the request to a typed prompt slot in the physical worktree.
The shared resolution reopens the root and recorded command directory before
guarded admission. The fact claims directory identity and invocation data
only. The directory proof can finish only a citation-free receipt fact.
Admission for file facts requires a separate proof that the evidence was
reopened. Executable labels pass through the value guard without citing files.
The reconciled live failure names its target and keeps the executable
correlation digest internal.
Admission rechecks the prompt slot, ticket and live cache token together.

Keep at most 16 entries per actor and 256 globally for up to 30 minutes
from admission. Duplicate events do not refresh age. Conflicting
observations for the same invocation are unusable. Clear on actor or
session end, logical clear, administrative clear, observed scope loss
or service restart. There is no parent or sibling inheritance. A later
edit marks the summary historical and suppresses its pass wording.
Delivery always identifies the candidate revision as unverified. The
completion-worktree witness and N28 candidate claims remain pending.
The verbatim C1 request names an unqualified Rust test, so it does not
activate the named-test prompt path.

### Console failure lists

The Windows Bash adapter also accepts direct `dotnet test`, `pytest` and
`python -m pytest` commands with literal arguments. Shell operators, redirects,
expansions and wrapper commands are outside this route. These readers use
`airk.agent.command-result/1`, `selection.kind = "console"`, and the same
invocation digest, capture bounds and hook-directory correlation as Cargo.
The verified installed pair sends either runner in the same `AgentHookReceipt`
request as Cargo. The Cargo named-test and repro consumers keep their own
runner checks. See [I1 installed receipt admission](../../../airk-ipc/CONTRACT.md#installed-receipt-admission-1-december-2026).

Console observations carry at most one reported target. A row's `complete`
coverage means the distinct failed names reconcile to the runner's terminal
summary for the selected run. The invocation's target coverage is `partial`.
The row leaves `selected`, `executed` and `ignored` unset. These are
invocation-only display labels with no binary or worktree seal. The adapter
requires an observed exit 1 and bounded output with a matching terminal
summary before recording failed names. A success envelope records the target
when visible and leaves termination and outcome unknown. A partial row holds
only the target label. Missing summaries, cutoff, interruption or overflow
leave the failure list incomplete. The Windows Ctrl+Break exit is preserved
as signed status `-1073741510` and marks completion interrupted.

#### `dotnet test` reader

The `dotnet_test` runner reads `vstest_console_text`. A single assembly banner
and its matching one-file discovery line supply the assembly basename. The
reader checks console failure rows against the compact `Failed!` footer for
that assembly. xUnit's qualified names and NUnit's short display names are
preserved as printed. The target label drops `.dll` and the executable label
is `reported/<assembly>.dll`. Other summary forms or multiple assembly banners
cannot establish a complete list. See the [VSTest captures](../../../airkctl/tests/fixtures/dotnet-test/README.md).

#### pytest reader

The `pytest` runner reads `pytest_terminal_text`. The `rootdir` line of the
session header supplies the project folder's leaf name when present. The
reader checks `FAILED` node IDs in the short summary against the final failure
count. A compact progress display must reach `100%`. The reader reconciles the
final outcomes with the selected and deselected collection counts when the
header is present. For a quiet run it reconciles the outcomes and failures
with the progress marks. The project label is
`unknown` when the root banner is absent. The executable label is `pytest`.
The reader preserves relative node IDs verbatim. If literal brackets or
separators make the boundary between an ID and its message ambiguous, the
failure list remains incomplete. See the [pytest captures](../../../airkctl/tests/fixtures/pytest/README.md).

## Decision A22: bounded Git evidence for Bearing N32

- Resolve explicitly named SHA-1 commits, HEAD, local branches and tags in
  the located worktree. Accept ordinary loose and packed refs and peel
  annotated tags. Refuse a short selector shared by a branch and tag.
- Read the repository through rooted directory handles and read-only
  opens. Decode loose objects and ordinary pack/index v2 pairs with
  bounded zlib and OFS/REF deltas. The service does not launch Git.
  Commit parents determine ancestry and the exact reachable difference
  of an ancestor-to-head range.
- For the one named handoff path, follow its entries from the head
  commit's root tree and read the leaf blob. Open at most eight path
  components and inspect at most 256 entries per tree. A matching
  live document and committed blob verify the cited step at the head.
  A missing, different, unsupported or over-bound blob leaves the step
  unverified at head, with its typed reason. Other trees are not read.
- Recheck the root, evidence and named refs before admission. Use up
  to 500 ms from the remaining after-tool window and reserve 100 ms
  for ordinary handling. Visit up to 1,024 commits and admit up to 256
  range entries. Limits are 1 MiB per metadata file, 32 packs, 4 MiB per
  index, 512 MiB per pack, 512 KiB compressed and 256 KiB decoded per
  object, 24 delta levels, 16 MiB input and 8 MiB decoded per lookup.
  Incomplete, ambiguous, corrupt, unsupported, late or oversized range
  evidence leaves the ordinary hook path available.
- Readers check zlib integrity, type, size and index/pack consistency.
  N32 and N12 also recompute the Git SHA-1 framing digest of every resolved
  object before using it. N33 also recomputes the Git SHA-1 framing digest
  of every resolved object before using it. Readers in the original mode retain the SHA-1
  exception.
  Linked worktrees,
  alternates, grafts, replace refs, shallow histories, commit graphs,
  multi-pack indexes and SHA-256 repositories are outside its support.
  General tree traversal and revert verification are deferred. Git data
  is read on demand. Persist only an opaque A5 deduplication key.

## Decision A23: explicit change-handoff prompts and A14

- Add the closed A14 intent **prepare_change_handoff**. A positive request
  of the form “Prepare a change handoff from BASE to HEAD” can add
  “at PATH” and “using receipts NAME …”. The existing identifiers vector
  carries the ordered base, head, optional handoff path, and up to four
  receipt selectors. Selectors are independent of ranking and bound to
  the current working root and turn. An older strict service rejects the
  intent and fails open. No new event or reply field is introduced.
- **hooks.facts.changeHandoff** defaults off and enters the A14 digest.
  A completed handoff read can supply its own path when its Markdown
  filename names a handoff. When the prompt names the handoff path, a
  named receipt or a diff with matching base/head headers can also
  trigger lookup. Returned line fingerprints must match the live
  anchored file. A new prompt, edit, compaction or session closure
  closes the handoff. Use the A64 prompt permit, worktree-bound task slot,
  shared resolution and verified atomic admission. A declined handoff
  leaves the reserved time for the ordinary hook.
- A named JSON receipt supplies a source_commit and clean flag. A named
  Markdown citation can declare an exact commit in an inline code span
  immediately following a plain `Built from:`, `Source commit:` or
  `Tested commit:` line. Compare the declared source as same, different
  or unknown. A dirty
  or absent clean witness cannot establish a matching tested head.
  Report the committed range when it fits. Cite numbered items and unchecked
  tasks in an explicit next, remaining, pending or unfinished steps section.
  State the scope of dirty and untracked edits. The A64 renderer accepts a
  full commit ID only with a proof from the Git object reader. Render paths,
  line numbers and typed results. Do not emit receipt data, arbitrary
  excerpts or original command text. The hook does not execute the step.

The strict trigger does not fire on the verified N32 public prompt. That
request asks for a handoff for the current branch without naming base and
head selectors. The public replay remains open with its original request.

## Decision A24: tagged release history for Bearing N12

- The closed A14 intent **draft_release_notes** recognizes a positive request
  to draft or write release notes for a version tag. An explicit “tag NAME”
  accepts a non-version tag. The request may add “since VERSION” or
  “since tag NAME”. The existing
  identifiers vector retains the requested tag and optional previous tag in
  order. The selectors are scoped to the current prompt and worktree,
  independent of ranking. Edits and compaction close the request. Older
  strict receivers reject the new intent and fail open. Event, reply and
  persisted session shapes are unchanged.
- **hooks.facts.releaseNotes** defaults off and enters the A14 settings
  digest. Adding it changes the default digest from `61b55576c66b9c8d` to
  `4c81d15278a3335a` (re-pinned to `48f7bb3fbfb0b2cd` once A27 merged). The hook starts after a returned changelog, release-notes or
  release-guide read whose line fingerprints match the live file. Accept
  recognized Markdown document names outside vendored paths and require one
  explicit heading naming the requested release. The A64 permit, shared
  resolution, verified evidence and atomic admission bind delivery to the
  current root and turn. Use the SHA-1-verifying A22 reader. Tag enumeration
  allows up to 128 names and eight loose path components. The hook resolves
  exact tag names and refuses a catalog with case-folded duplicates. To infer
  an omitted previous tag, require an older stable numeric version and the
  unique matching strict ancestor at the shortest parent-edge distance.
  An explicit previous tag may name a prerelease or a non-version tag.
  The hook rechecks the worktree, tag catalog, document and applicable HEAD
  before admission.
- Report the release tag, verified peeled commit and UTC tagger date for
  annotated tags or committer date for lightweight tags. The date records
  Git metadata. Identify the previous tag and whether it was inferred. A
  verified non-ancestor previous tag yields only the typed non_ancestor
  result. Otherwise give the exact commit count within the A22 limit and
  up to 32 verified commit IDs, disclosing omitted entries. Commit subjects,
  bodies and document excerpts are excluded under A64.
- Cite the live release heading and report whether the tag contains
  matching UTF-8 text after newline normalization, different text naming
  the same release, or no such path. Ambiguous or unusable evidence leaves
  ordinary hook handling available. Reuse the A22 single-path limit. A verified descendant HEAD adds the exact
  number of later commits within the A22 commit-visit limit. Changes after the
  tag are outside the release. The agent still needs artifact availability
  and feature state evidence before claiming shipment. The disabled-feature
  control remains agent-owned in this slice.

## Decision A25: the units of a field across a boundary (Bearing C6)

Recorded 30 November 2026 for the Bearing C6 packet and narrowed after the
independent reviews `C6-review-codex-1` and `-2`: anything outside these rules
is silence, never an inferred answer. Owners are `prompt.rs`, `session.rs`,
`settings.rs` and `airk-service/src/service_runtime/agent_hooks/units.rs`.

- **When.** The prompt holds one explicit positive request to fix a wrong
  size, timeout or limit (the closed A14 intent `fix_unit_mismatch`): a
  sentence with a fix verb (fix, correct, repair) and a magnitude noun (size,
  timeout, limit, deadline, budget, interval, duration, cap, quota), where the
  noun follows the verb or the sentence calls it wrong, incorrect, mismatched
  or broken. A sentence that starts with a quote, a negated sentence or a
  how-to sentence is not a request. The intent replaces only an absent, `fix`
  or `investigate` intent. An older service rejects the value and falls
  through to the ordinary path; there is no retry path. The request stays open
  for the prompt's working root until the first edit. A completed read of a
  `.rs` file returns matching line fingerprints.
- **Code only.** Matching runs on the shared bounded Rust token pass of A18.
  Comments, string bodies and raw strings are never code. The shared reader
  excludes items affected by conditional compilation, including test-only pins
  under a cfg gate, and normalizes raw identifiers before binding. The interior of every
  macro invocation and every `macro_rules!` definition is opaque, so no writer
  is read inside `format!` or any other macro; only `assert_eq!` arguments are
  read, and only for known values.
- **Units.** A closed identifier suffix (`_bytes`, `_kib`, `_mib`, `_gib`,
  `_ms`, `_millis`, `_secs`, `_seconds`, `_us`, `_ns`), also on environment
  names and command-line flags. Comments do not supply a unit. A `Duration`
  constructor or accessor counts only when it resolves syntactically to
  `std::time::Duration`: an unshadowed full path, an unaliased direct or
  singleton-group import, or a field declared with that exact type on the resolved
  receiver. A possible alternative binding defeats the classification.
- **Endpoints.** Delivery needs exactly one connected pair: one sender
  `.arg("--flag").arg(<receiver>.field[.to_string()])` and one receiver
  `"--flag" => local = ...` whose local initializes one field of one struct,
  joined by the same literal flag, with no other writer or parser of that flag
  and the opened read touching one of the two structs. Receivers resolve only
  through `self` in an `impl`, exactly one typed parameter, or exactly one
  top-level `let` before the use (from `T::...`, `match T::...`, `T { ... }`
  or a same-file function returning `T`), and concrete declared field types.
  A generic receiver, destructuring, a shadowed or nested binding, a closure
  parameter, or a `for` binding is unresolved. An unresolved writer refuses the
  hint and an unresolved consumer is omitted. Type names must resolve to a
  concrete declaration in scope. A cross-file producer needs the defining
  crate's direct import, with no competing binding.
- **Producer.** Exactly one non-constant, non-test initializer of the sending
  field, reading exactly one environment-style literal with a unit suffix; two
  or more producers are silence. At most one constant default is cited. The
  conversion line and the warning "already converted at path:line; a second
  conversion would apply it twice" appear only when the uniquely resolved
  helper's whole return expression is `parameter * CONSTANT` (or the reverse)
  with exactly the factor between the two units; any post-processing omits
  them.
- **Facts.** `path:line` facts only: the producer and its unit, the proven
  conversion, the boundary, up to two consumers (receiving side first), the
  constant default and up to two test assertions cited only as the values
  they pin. Test inputs are never paired and never yield an inconsistency. A
  writer whose own arithmetic leaves the flag's unit, a standard `Duration`
  constructor or accessor whose propagated unit differs, and a conversion
  after a proven helper are mismatches; units propagate only through `*` or
  `/` by a unit factor. Every rendered identifier, conversion factors included,
  passes the credential-segment guard, or the hint is withheld.
- **Reads, bounds and admission.** The follow-up files are the first six Rust
  paths among the index's lexical hits for the field name. Files are opened
  through C3's rooted reader (`configuration::Files`) with one aggregate
  allowance, and any refused, changed or over-budget read fails the whole
  resolution; identities and freshness are rechecked before admission. The
  whole resolution, selection, lexical search and analysis, holds one
  background-gate admission. Every loop checks cancellation and the absolute
  deadline, and every result list is bounded. C6 follows C2, C3, N8 and N20 in
  the shared after-tool window with the same turn ticket and atomic session
  admission; the fact ID is a digest of the index, worktree and text.
- **Settings.** `hooks.facts.unitBoundaries` defaults off and is repository and
  profile scoped. It is a normal A14 digest input; adding it after C9's switch
  changed the default digest from `7feacdfebefe3dc7` to `06ff1788d8ecd8f7`
  (re-pinned when sibling switches merge). The event and reply fields and the
  persisted session format are unchanged.
- **Public fixture.** The public munarium path writes its flag through
  `format!`, which these rules do not read, so its replay row is expected to
  stay silent. The cross-case prompt fence, quoted requests inside a sentence
  and wiki delimiters are tracked once for every case module.

- **Recorded exceptions (closed complete with exceptions, 29 Nov 2026).** From the
  third independent review (`c6-review-attempt3`):
  1. A matching flag spelling can still be reported as a connected pair: the
     positive fixture's two-element argv differs from its `=`-splitting parser,
     and parser locals are matched to initializers by spelling across the function.
  2. Duration recognition is conservative across the whole file. An import in
     a separate scope or an unrelated glob can suppress a mismatch.
  3. The helper check proves `parameter * CONSTANT` on its first parameter but not that the setting reaches that parameter, and the helper is resolved by name across the file rather than in the call's scope.
  4. The `assert_eq!` exception exposes macro interiors to production scans, so a local `macro_rules! assert_eq` that discards its tokens can hide a writer that C6 still reports.
  5. Producer discovery misses member assignments that later override the cited initializer, and accepts an environment-looking literal passed to a function that ignores it.
  6. The gate admission can end before a native lexical search settles, freeing the slot while the detached exchange still runs; the environment-literal scan and the macro-masking inner loop do not check the clock.
  7. An assertion operand's nested struct literal can be cited as a pinned value that the equality never checks.

## Decision A26: cite a same-key contended writer (Bearing C9)

After an explicit repair request for a contended write, the hook can cite
a protected sibling and a concurrency test on the first relevant Rust read.
The owner is `airk-service/src/service_runtime/agent_hooks/contention.rs`.

- **Intent.** A14 adds `fix_contended_write`. The root-bound intent is
  transient and closes on the first edit,
  new prompt or compaction. An older service rejects the intent and the
  adapter fails open without retrying.
- **Evidence.** A returned SQL line must still match its fingerprint in the
  live worktree. The recognizer follows literal SQLx calls to their executor.
  The shared reader excludes source items affected by conditional compilation
  and normalizes raw identifiers before checking bindings. A possible shadow
  of the SQLx root or a witness name leaves that evidence unresolved. A sibling
  must write the same table and share the verified pool or local transaction
  boundary. A transaction reached by destructuring or rebinding is unresolved. The target's bound key columns must agree with the
  sibling's protection scope. Advisory matching retains column order,
  hash operation, separators and seed. Conflicting signatures leave the
  match unresolved. The supported protections also include row locks,
  explicit conflict targets, generation or version fences, and explicit
  serializable transaction isolation.
- **Witness.** A test in the crate shows concurrent calls to the writer or a
  direct forwarding method and asserts a result after an await. The hook
  cites the test function. The workspace and index determine the candidate
  files, and at most six live files are read and revalidated.
- **Delivery.** The fact contains identifiers, line locations, the mechanism
  and any verified nearby difference in advisory scope. Ambiguous keys,
  unknown owners, unsupported source, missing witnesses and expired turns
  fall through. The hook shares the existing deadline, guarded reader, and
  atomic admission. Fact identifiers include the worktree.
- **Setting.** `hooks.facts.contentionSiblings` defaults off and enters the
  settings digest. The existing event, reply and persisted session shapes
  are unchanged.

- **A64 migration.** The root-bound contention task uses the shared prompt
  permit. A single gated resolution covers discovery and both bounded scans.
  A rooted Cargo package manifest establishes the search boundary. Conditional
  or test-only writers cannot establish a production transaction owner.
  The guarded fact cites only reverified paths. The public prompt describes
  the symptom and request in separated sentences and does not arm the strict
  detector. Its recorded read continues to be a silence control.

## Decision A27: where a specification term is defined (Bearing N19)

`hooks.facts.termDefinitions` is a repository and profile scoped switch,
off by default, in the A14 digest. Added after A21's switch, it changes the
default digest from `61b55576c66b9c8d` to `d1b4ad250772ca3c`, after A22 and A23
(re-pinned when later sibling switches merge). The closed A14 prompt intent `define_term` is an
explicit positive request that names exactly one term in backticks or quotes
(one to three words of at most 40 bytes, no secret-looking text), such as
"define", "what does ... mean", "what is meant by" or "write a glossary
definition of" (optionally requesting one paragraph). Negated or ambiguous
prompts set no intent. The term travels as the first bounded identifier; an
older service rejects the intent or the identifier and fails open. The event
and reply fields and the persisted session format are unchanged. The request
is a transient, root-bound session slot that closes at the first edit.

After the intent and a completed read of a Markdown file, the hook searches the
file read plus at most 6 more Markdown files returned by the index's own text
search for the term (never a repository scan). The reply must be a typed
`FindReply` for the requested text query. A full result page, `NotIndexed`,
any reported limit, a drop, a count mismatch, a malformed result or too many
Markdown paths prevents a comparison. The requested page is capped by the
profile's text-hit limit and at 32 results. Files must be readable through the rooted A64 reader
and are rechecked before delivery.

A site requires an exact term in a defining bold or italic lead
(`**term**:`, `**term** means`), the first cell of a glossary row with a value,
or a sentence beginning "X is ...", "X means ..." or "X are ... only when".
Headings establish scope. An "Open questions" section ends at the next heading
of the same or higher level. Fenced and indented code, block quotations and
HTML comments cannot provide evidence. The scan abstains on front matter,
recognized hidden HTML markup and ambiguous quotation continuations.

The nearest marker in the same section gets cited, with ties going to the
marker above. A marker uses a closed status word in a whole `Status:` line or
on its own, `Superseded by ...`, or `Decided [on] <date>` with a complete
calendar date and optional final period. Abbreviations and full month names
are supported in day-month-year or month-day-year form alongside ISO dates.
An invalid explicit marker or conflicting markers in a site's section
prevents delivery. The reply lists paths and line numbers with closed status
labels. It chooses a site only when exactly one outside open questions has an
accepted or decided marker. It reports competing accepted sites and the lack
of an accepted site as distinct outcomes. It never quotes the definitions.

A64 migration. `finish_hook_prompt` installs a `TaskKind::Definition` slot.
One `Resolution` covers the search and reads with a fallback reserve. Work is
bounded to 256 KiB per file, 4 KiB per line, eight sites and 32,768 scan steps
shared across the resolution, with cancellation and deadline checks at line
chunks, matches and section marker comparisons. A comparison requires at least
two sites and one status marker. When a comparison is unavailable, the hook
can cite one definition outside open questions in the completed read. It
checks the returned line hashes and discloses that it could not establish a
comparison or an accepted definition. Rendering uses guarded citation and value
tokens. Admission takes a `VerifiedFact` and rechecks the turn ticket and slot
with a worktree-qualified fact ID.

6C migration. The search reply is decoded and judged complete by the shared
`search.rs` (`decode_reply`, `classify`); only the query, kind and
outcome-consistency checks remain local. Sites, markers, headings and quote
state are matched only on each line as one whole statement from the shared
Markdown reader (A68): its live spans with every inline code operand kept in
place, including a leading or trailing one, so a qualified `Status:` line stays
an invalid marker. Fences, indented code, quotations and whole-line HTML
comments are decided there. Any other inert gap sharing a line with live text,
such as a comment, refuses the comparison rather than read a fragment as the
whole line. The physical line is consulted only to
abstain on front matter and recognized hidden markup. The shared scan used by
the acceptance, obligation, proposal and prose hooks is unchanged until their
own migrations. The `define_term` prompt cue is unchanged.

Recorded exceptions: definitions that exist only in Git history require the
revision-history reader. The bounded grammar also leaves narrative amendments,
date attributions with trailing prose and defining clauses whose subject is
different from the requested term to the agent. In the verbatim public
example the dated amendment and observation rule use this wider prose, so
this narrow hook may remain silent. The public task and read are unchanged.

## Decision A28: which decisions a design proposal rests on (Bearing N6)

`hooks.facts.proposalDecisions` is a repository and profile scoped switch,
off by default, in the A14 digest. Added after A27's switch, it changes the
default digest from `48f7bb3fbfb0b2cd` to `3e44c24e2aed1b48` (after A24's
switch; re-pinned when later sibling switches merge). The closed A14 prompt intent
`review_proposal` is an explicit positive opening request to review or
critique a proposal, design, ADR or RFC; negated, quoted or ambiguous
prompts set no intent. An older service rejects the value and fails open.
The event and reply fields and the persisted session format are unchanged.
The request is a transient, root-bound session slot that closes at the first
edit.

After the intent and a completed read of a Markdown file, the hook takes at
most six decision identifiers or relative links on observed lines. An ID
resolves through the index's text search and the observed document, with at
most four distinct Markdown candidates per search. Saturated or partial
replies, stale or unchecked hits, unreadable candidates and lookup errors
refuse. Listed files are opened and verified through A64 Evidence.

An owner is a unique heading consisting of the ID alone or the ID followed
by a colon and title. A heading that names several decisions owns none. A
linked fragment must resolve to one heading. A fragmentless link needs a
single-heading document. A status must appear in the direct body of its own
heading: an exact accepted, proposed, deprecated, draft or superseded marker,
optionally prefixed with Status, or Superseded by followed by one exact ID.
Conflicting, repeated or qualified markers refuse. An Open questions section
labels its decisions as open. The hook reports only explicit Accepted
exception or Proposed exception lines in a governing decision's direct body,
and omits lines with uncertainty or negation.

Delivery contains guarded decision identifiers, status and file line
citations. A labeled superseded decision cannot block. The hook does not
read implementation definitions or claim that an invariant is enforced
or unimplemented. The observed proposal discovery reads one document, and
the remaining read budget is reserved across resolution and verification.
The combined input and verification budget is 2 MiB, with 256 KiB per
document and a 4,096-byte line cap. Budgeted scans skip correctly delimited
fences and refuse documents with uncertain containers, including raw HTML,
comments, block quotations, indented markup and front matter. One Resolution
and its shared afterTool deadline cover both blocking phases and every
search. The slot, ticket, worktree fact ID and atomic VerifiedFact admission
still govern delivery.

**Known exceptions.** List-numbered decisions without an ADR or Decision
label, date-only status markers and superseded text in Git history are out
of scope. The public replay remains unchanged and its numbered ledger
decisions can deliver nothing. The text index cannot attest to repository-wide
completeness or disclose every internal search cut. The fact covers only
the verified candidate files. Implementation and caller scope are withheld
because an index definition alone cannot establish enforcement.

## Decision A29: caller review evidence (Bearing N1)

An explicit `review_change` prompt of the form “Review the change from BASE
to HEAD” records two validated A22 selectors through the A64 request view
and prompt permit. The task slot is bound to the worktree and turn. A completed
read must carry matching line fingerprints inside the changed function. The
slot closes on an edit, a new turn, compaction or session closure. An older
service refuses the closed A14 intent and the adapter falls through without
retrying.

N1 uses A22 to resolve an ancestor range and read paths at base and head. It
follows at most eight paths, including the observed file, the manifest and
the crate root, with no tree enumeration. A22's existing commit, object and
aggregate byte limits apply. A64 evidence must match the head bytes and is
reopened before delivery. Syntax is bounded to 128 KiB per file, 32,768
tokens and 64 functions. A68 matches ordered Rust tokens against live source
spans in one charged pass. The shared request cue checks the directive before
selector operands. One admission to the shared work gate covers the reference
query and scans. A saturated 24-hit response supplies no hint.
The report cites at most six unchanged direct calls and labels its coverage
as a sample.

The recognizer requires an unchanged Cargo library manifest and a conventional
`src/lib.rs` containing only direct, unconditional module declarations and
comments. The observed and caller files must be top-level sibling modules
declared by that root. Inside these modules, only ordinary functions are
recognized. A caller must have identical base, head and live bytes and a
public body consisting solely of an explicitly qualified call to the changed
function. That function must be public with the same signature on both ends.
The fact cites one changed integer or comparator in the first simple guard,
or a changed literal integer returned directly. Guarded calls, ambiguous
symbols, renames and moves, and unsupported syntax supply no hint.

The fact contains guarded revision IDs and path:line anchors, plus the kind
of changed site. It asks the agent to establish the behavior by running or
reasoning about the caller and states that Bearing did not observe it.
Identifiers and source excerpts stay out of the reply. A64 verification
and the ref checks precede worktree-qualified atomic admission against the
current ticket and task slot.

The public ServiceWire replay remains open. The direct callers are in the
changed blob, and the unchanged route uses reflection. The recognizer also
leaves C# silent until it can establish assembly and overload identity.
The verbatim ServiceWire request supplies only the head commit, so it does
not activate the two-selector prompt detector.

The switch `hooks.facts.callerRegressions` defaults off. The A14 default
digest with this field changes from `58e266d3e74f3f1e` to
`0d46799a9e926262`.

## Decision A30: candidate and rollback evidence for Bearing N33

- **hooks.facts.releaseReadiness** defaults off and enters the A14 digest.
  The ordered default digest changes from `0d46799a9e926262` to
  `c5a8671168fb0221`. The closed **assess_release_readiness** intent takes
  an explicit readiness request naming a candidate version or tag and
  optionally a rollback target. Selectors occupy the existing identifiers
  vector. The A64 permit and transient worktree-bound slot bind the request
  to the current prompt. Edits, later prompts, compaction and session
  closure invalidate the slot and pending installation. Older peers fail
  open. Event, reply and persisted shapes stay the same.
- Start after a completed read of a supported JSON gate catalog, a
  Markdown gate table or a release checklist or migration document.
  Inspect up to four fingerprinted returned files under one A64 resolution.
  Require one usable document and normalized equality with its verified
  candidate Git blob. Resolve a tag exactly or require a unique tag matching
  the requested version. Anchor the candidate to a literal Cargo package
  or workspace package version. Choose the closest earlier stable ancestor
  tag whose version matches the same component manifest. A rollback tag
  for that component gives an identity only.
- Recognize a gate catalog by document structure. A JSON array, or one
  such array in an object, holds at most 32 entries with unique IDs and
  a required boolean or explicit gate IDs and a closed status. A Markdown
  table has corresponding columns under an active release checklist, gate
  catalog or release gates heading. Archived sections are ignored.
  An optional receipt names an A23 selector. Compare up to four distinct
  receipts. Report declared and required counts, same, different and
  unknown receipt counts, and up to eight unknown IDs with any omitted
  count. A read without a catalog supplies no gate count.
- Compare candidate and earlier release trees under the same Cargo
  component. Skip identical trees and visit at most 128 differing directory
  pairs with the A22 path and tree bounds. Count up to 32 committed ordinal
  SQL additions and list the unique ordinals without paired down or revert
  naming evidence. This count covers the supported filename convention.
  SQL bodies and working-tree or untracked changes are outside the check.
- Cite a sole active release owner or sole global CODEOWNERS handle whose
  live record matches the candidate blob. Code ownership alone does not
  establish release authority. Guard every rendered token and cite only
  A64-reverified live files. Recheck refs and root before verified atomic
  admission. An older signed artifact does not establish candidate
  readiness. The decision and verified recovery eligibility remain with
  the owner.

## Decision A31: what a prose rewrite must not lose (Bearing N17)

`hooks.facts.proseInvariants` is a repository and profile scoped switch, off by
default, in the A14 digest. Added after A28's switch, it changes the default
digest from `3e44c24e2aed1b48` to `8f627dd92e01b589` (re-pinned when later
sibling switches merge). The closed A14 prompt intent `edit_prose` is an
explicit positive opening request to shorten, tighten, simplify, reword,
rephrase or rewrite named text, naming a Markdown file or a prose noun; negated,
quoted or ambiguous prompts set no intent. An older service rejects the value
and fails open. The event and reply fields and the persisted session format are
unchanged. The request is a transient, root-bound session slot that closes at
the first edit.

After the intent and a completed read of a Markdown file whose returned,
hash-verified line range is the span (at most 400 lines; a read without a range
is not a span), the hook scans only that span outside code fences for four
mechanical item kinds: exception clauses (a closed list of cue phrases such as
`except`, `unless`, `does not apply`, `other than`, `provided that`, `regardless
of` and `only after`); placeholders (`{{name}}`, `${name}`, `<NAME>`, a
lowercase `<name>` inside code, `[TODO]`, `TBD` and similar); capitalized
`MUST`, `MUST NOT`, `SHALL`, `SHOULD` and `MAY`; and defined terms, which are
backticked names with a definition site of A27's reader (or a table row that
lists the name as a value) in the file read or in at most 4 Markdown files
returned by the index's own text search (at most 4 searches, 256 KiB per file,
never a repository scan). Exception and modal checks require complete line
coverage. Typed inline operands stay opaque for exception checks. Modal
findings require an entirely live line without inline operands and a visible
word after the modal.

Delivery is mechanical: each item's kind and `path:line`, the term, token or
closed cue itself, a term's definition `path:line`, at most 12 items with the
overflow counted, and the closing line "Keep these when rewriting the span." It
never quotes clause text and carries no secret-looking token. A span without any
item (a stylistic edit), an unverified or stale range, or an unreadable or
over-bound file or a failed search delivers nothing. It uses the turn ticket
taken at admission, rechecked before delivery, a worktree-qualified fact ID and
atomic admission under the session lock.

Recorded exception: exceptions phrased outside the closed cue list are not
found, and a definition that exists only in Git history is out of scope.

A64 migration: the request is a session task slot (`TaskKind::ProseEdit`)
carrying the one Markdown path the prompt names, installed only when the switch
is on and exactly one safe prose path was named; a prompt with a prose noun but
no file gets no slot. The read must be of that file and its observed lines one
contiguous range of at most 400 lines. The prompt's own line range is not
available to the hook and is not bound. One `Resolution` covers the searches and
both blocking passes; reads go through `Evidence` and end in `verify_cited`, and
the reply is built only from render tokens and citations, so credential-shaped
placeholders or paths drop the item. The shared Markdown reader excludes fences,
indented examples, comments and hidden markup. Same-line inline code supplies
only placeholder operands and term names. Bare angle forms treated as markup
supply no operand. A searched definition is cited only from a complete FindReply
and readable candidate files. A definition with several sites is omitted. Line,
item and byte bounds refuse. The header no longer names the Git commit and reads "Meaning
inside the span `path:a-b` (AIRK, read from the working folder):".

## Decision A32: cite a versioned API declaration (Bearing N11)

An explicit request to document one Rust field or setting adds the closed
A14 intent `document_api`. It carries one field or `Owner.field` and an
optional stable version tag in the bounded identifier list. An older service
rejects the intent and the adapter fails open without retry. The hook stores
a transient, root-bound slot for its own session checks and clears it
on the first edit, new prompt or compaction.

The strict trigger does not fire on the verified N11 public prompt, which
begins with "Write the API reference entry". The public replay remains open
with its original request.

A completed, fingerprinted read of a supported file-scope declaration triggers
the fact. Conditional declarations, nested modules and qualified or ambiguous
type names are outside this slice.
Rooted evidence supplies the live text. The A22 reader compares it against
HEAD or the named stable tag and probes the same path at up to eight stable
tags. The hook reads one Rust path within 192 KiB. Introduction evidence
requires the same owner, field and syntactic type. A missing historical file
or a type mismatch leaves introduction undetermined. A declaration absent
from an existing file at the latest stable tag is stated with that path.

The output cites types, recognized Serde attributes, field names derived from
supported rename rules, literal or built-in defaults, enum labels and any
fallback. It states omission, null and empty behavior only when determined
from the supported declaration. It withholds arbitrary literals and
excerpts. Transport behavior depends on the transport's own evidence. The
source citation names the verified HEAD file or release tag. Introduction
evidence cites the path without a line anchor and gives the historical
position as the declaration name, line number and tag. Line anchors require
verified live bytes.

A64's prompt permit installs a typed task slot. One gated resolution bounds
the source and Git work. The guarded fact requires a rooted evidence receipt.
Admission checks the slot ID and turn ticket and deduplicates within the
worktree. Refused results leave the ordinary path available.

Known exceptions: a busy resolution or late admission falls through and
leaves the ordinary hook to report the outcome. Serde aliases leave decode
behavior undetermined and are omitted from the displayed field and enum
names. A missing intermediate tag blob leaves the introduction undetermined
because this same-path reader cannot verify a historical rename or absence.

`hooks.facts.apiDeclarations` defaults off and enters the A14 settings digest.
The hook event and reply fields and persisted session format are unchanged.

## Decision A33: bind an obligation to its exception, expiry and evidence (Bearing N34)

`hooks.facts.requirementObligations` is a repository and profile scoped
switch, off by default, in the A14 digest. Added after A26's switch, it changes
the default digest from `c5a8671168fb0221` to `8ec7a74ff85c53fc` (re-pinned when
later sibling switches merge). The closed A14 prompt intent `audit_requirement`
is an explicit positive opening request to audit something against a
requirement, policy, inventory, obligation, compliance or exception set;
negated, quoted or ambiguous prompts set no intent. An older service rejects
the value and fails open. The event and reply fields and the persisted session
format are unchanged. The request is a transient, root-bound session slot that
closes at the first edit.

After the intent and a completed read of a Markdown file, the hook examines
only the returned span, outside code fences and headings. An obligation is a
line with a capitalised whole-word MUST, SHALL or REQUIRED (including
MUST NOT), with its first requirement ID token (`R-12`, `SEC-3`, `REQ-...`),
falling back to an ID in its section heading. Exception cues include except,
exemption and waiver terms, the `Exception:` or `Exceptions:` label, and the
grant forms `exception for`, `exception granted` and `exception to R-…`.
Dates use ISO, `31 Dec 2026` or `Dec 31, 2026`. The service clock
determines whether a date has expired.

Evidence comes from the text after MUST, SHALL or REQUIRED on a
non-negated obligation line. A relative Markdown link qualifies directly.
A relative backticked path requires an earlier evidence cue on the same
line, such as `evidence:`, `see`, `verified by`, `checked by`, a gate
label or another relative Markdown link. Absolute paths stay unresolved,
and prohibitions supply only the obligation and applicable exceptions.
The rooted reader checks each resolved path within the working folder.
Status uses A27's marker reader. Tests inject the clock.

Delivery is mechanical: each obligation with ID and `path:line`, its
exceptions and their state, its evidence paths marked present or missing, and
"An expired exception or missing evidence cannot close this obligation" where
that applies. It never quotes obligation prose and carries no secret-looking
identifier or path. No obligation, a stale, unreadable or over-bound file (more
than 8 obligations, 3 exceptions or 6 evidence paths per obligation), or an
unverifiable path delivers nothing. It uses the turn ticket taken at admission,
rechecked before delivery, a worktree-qualified fact ID and atomic admission
under the session lock.

Recorded exception: whether an unlisted control observes an obligation is not
decided; only files the Markdown trigger reads (not TOML, YAML or code) are
audited, and exception conditions other than dates are not interpreted.

A64 migration: the request is a `RequirementAudit` task slot of the shared
session store (no per-case session field). The hook reads through `Evidence`
(rooted, identity-checked, verified immediately before delivery), runs one
`Resolution` with a `ScanBudget`, and renders only through `render_token` and
`render_citation`; admission accepts a `VerifiedFact` only. Obligations and
exceptions are read from operative prose only, so inline code, quotes, block
quotes, comments, templates, RFC 2119 boilerplate and negated wording ("no
waiver", "does not have a waiver", "exceptions: none") add nothing. A bare
date counts as an expiry only when no approval or grant wording sits beside
it. Through and till qualify only before a date. An undated expiry cue or
conflicting dates give `expiry unclear`. An explicit date before today
still prevents closure when other wording makes the expiry unclear.
An exception binds to its own line's obligation, the obligations it
names, or the single obligation of its paragraph then its section; an
exception that could belong to several obligations delivers nothing. A
backticked path that exists both from the root and from the document folder is
ambiguous and delivers nothing.

Known exceptions from the N34 review.

- F1. The negation window can omit a real waiver on a line such as `There is no expiry for this waiver`.
- F2. Unreadable evidence still receives the same closure warning as missing evidence.
- F3. Presence checks read the complete bounded file, so large files can exhaust the audit budget.
- F4. Technical tokens such as `P-256` can be mistaken for requirement identifiers.
- F5. Indented code blocks and single-quoted text can be treated as operative prose.
- F6. A waiver in a sub-bullet can fall back to an ambiguous section and silence the audit.

Public replay row: the verified task asks for an audit of `server/deny.toml`,
which is TOML, so the Markdown-only trigger and hook cannot deliver on it. The
replay row keeps the verified text and the ledger read unchanged and records
that miss; the TOML audit is outside A33.


Phase 6C migration (A68 primitives). The shared layout (with N3) reads only
live text from the structural reader instead of its own fence and comment
masking: each line keeps its live spans and its inline code at their original
columns, and every other byte is blank, so a comment sharing a line with prose
is never read. Status markers and open-question ranges are read from that live
text, charged to the hook's scan budget. A document the reader cannot scan
completely delivers nothing. Date and line numbers go through the shared checked decimal parser. Activation also
requires the shared same-clause, unnegated request cue (`audit` with one of the
recognizer's object nouns, or "against" for a policy object), in addition to the
existing opening-request recognizer.
## Decision A34: preserve an older persisted encoding (Bearing C5)

`hooks.facts.persistedFormats` defaults off and enters the A14 settings
digest. A positive encoding-change instruction sets the closed intent
`change_encoding`. A service that does not recognize the intent uses the
ordinary hook path. The bounded intent is held in memory for the current
turn and working root until an edit, compaction, or a new prompt.

After a completed C# or Rust read, matching line fingerprints must cover an
arm of a byte-tag or version switch or match. The arm must call a read or
write operation. Select one tag from the observed arms, using an exact
prompt identifier to resolve ambiguity. A writer read requires a matching
decoder in the same source file. The recognizer follows unique direct calls
within the same type or module to public codec entry points. It accepts a
literal byte code, a matching declared byte constant, or a literal Rust enum
discriminant. A default version may come from a same-name decoder overload
that passes a version constant. Unsupported syntax or competing evidence
leaves the ordinary hook path available.

Search the selected index for tests naming the entry points and Markdown
naming the format. Search entry names independently, with at most four
entry queries. Inspect at most six test paths and six Markdown paths.
Use full chunks within the result and text budgets so an excerpt limit
does not mark the result list incomplete.
Source line fingerprints, indexed follow-up content hashes and rooted
working-folder file identities must agree. A recognized test must contain
the selected code in a literal byte array or a C# byte write. A test that
calls the decode entry point, directly or through one local helper, is a
decode fixture. The hint reports this syntactic evidence as a path and line.
Within inspected fixtures, an encode-only result calls for a decode test.

Policy references use whole format or version tokens and the closed cues
`byte-identical`, `wire protocol break`, `reads and writes`,
`compatible with` and `older peers`. A named heading can supply the token
for an explicit reference to “this format”. Waive the old-fixture requirement
only for a standalone declaration that the selected format is retired, is no
longer supported or that support for the format was removed. Conditional
statements and removal of a component or option cannot waive it. Conflicting
policy evidence declines delivery. A retirement for a different format does
not change the selected format’s policy. A policy search that the index
reports as truncated, or that matches more Markdown files than the six
inspected, declines delivery, because an unseen file could hold a conflicting
statement. A partly visible policy statement also declines delivery because
the omitted structure could affect that conclusion.
A truncated or capped fixture search may still cite the decode
fixtures it found, but it cannot claim that no inspected fixture decodes the
old form. A Markdown fence closes only on a line of the same character, at
least as long as the opener, with nothing after it.

The hook reports only bounded names, code and citation locations. It
neither runs fixture tests nor emits payload bytes or policy excerpts. A64
binds the intent to the prompt permit and working root. A single resolution
covers decoder selection, index lookup and follow-up analysis. Admission
rechecks the task slot and turn after reopening the evidence and finishing
the guarded fact.

## Decision A35: independent sources before an expectation is rewritten (Bearing C8)

`hooks.facts.expectationSources` is a repository and profile scoped switch, off
by default, in the A14 digest, added after A31's switch. The closed A14 prompt
intent `update_expectation` is an explicit positive request to update, change,
rewrite or fix a failing expectation, assertion, snapshot or table row; negated,
quoted or ambiguous prompts set no intent. An older service rejects the value
and fails open. The event and reply fields and the persisted session format are
unchanged. The request is a transient, root-bound session slot that closes at
the first edit.

After the intent and a completed read of a Rust or C# file whose returned,
hash-verified line range (at most 400 lines) holds an assertion (`assert_eq!`,
`assert!`, `Assert.Equal` and similar, `expect(` with a matcher) the hook takes
the function called in the first operand and finds its definition through the
index. It takes the string literals of the expected operand (3 to 32 characters,
never secret-looking, at most 4 values, at most 4 index searches) and finds
Markdown, JSON or YAML files that contain them. A file is independent only if it
has no generated or do-not-edit header, no maintained generator found by A16's
recognizer names it, and it is not a test file. Other calls whose bodies derive
from the function under test count as one source with the test.

Delivery is mechanical: the expectation `path:line`, the function under test
`path:line`, each independent source `path:line` labelled independent (at most
3), the same-source items (at most 3), and, when no source qualifies, "No
independent source found in the completed search: the expectation cannot be
justified by the implementation alone." It never quotes prose. A missing definition, an
unverified or stale range, an unreadable or over-bound file, or a failed search
delivers nothing. It uses the turn ticket taken at admission, rechecked before
delivery, a worktree-qualified fact ID and atomic admission under the session
lock.

Recorded exception: only Rust and C# assertions are read, and same-source
detection follows direct calls one level deep.

A64 migration: the request is an `ExpectationUpdate` task slot of the shared
session store (no per-case session field). The hook reads through `Evidence`
(rooted, identity-checked, every cited file verified immediately before
delivery), runs one `Resolution` with a `ScanBudget`, and renders only through
`render_token` and `render_citation`; admission accepts a `VerifiedFact` only,
and the commit label is no longer read. Only equality assertions count
(`assert_eq!`, `assert!(a == b)`, `Assert.Equal`, `expect(..).toEqual`); comments,
strings, `!=`, negations and `assert_ne!` add nothing. The expected operand must
be a bare name bound to exactly one named table whose whole span lies inside the
returned lines; inline literals and ambiguous bindings deliver nothing, and the
failing row is not singled out, so every row of the table is checked. The
function under test must have one indexed non-test definition that the live file
confirms at the indexed line. An independent source is a Markdown table row or a
`key: value` line that states both the key and the value, outside test, fixture,
archive and generated files, with no negating wording on the line. Any failed
search or read refuses; when searches are cut or evidence is missing, no
"independent source" absence is claimed. Each typed find reply must report
indexed coverage, no dropped results, no time or size limit, and a total
matching the returned results. A full result page is also inconclusive.
Phase 6C decodes those pages separately from transport metadata and requires
complete search proof for the absence sentence. Shared live spans supply the
assertion and table syntax, with literals and data values as typed operands.
Only a closed leading comment marker supplies generated-header exclusion.

Recorded exception: the same-source caller list includes production callers
of the function under test. They derive from the same implementation and
can take space from transport-test callers in the bounded list.

## Decision A36: cite release-matched tutorial parameters (Bearing N10)

The repository and profile switch `hooks.facts.releaseParameters` defaults off
and enters the A14 digest. A positive opening request to write a tutorial,
quickstart or example with one named tag can supply the closed
`write_tutorial` intent through the A64 request view. The prompt permit
installs one transient worktree-bound slot. An edit, new turn, compaction or
session closure clears it. An older service keeps ordinary hook behavior.

The slot holds the latest unambiguous fingerprinted read of a parser entry and
a Markdown guide from that turn. The shared structural reader must identify a
complete typed shell fence inside the observed guide range. Literal interpreter
invocations must name the entry's exact relative path. The hook compares exactly
two named blobs through A22, at the peeled A24 tag and HEAD. The tag must be
on HEAD's bounded first-parent path. The live entry must match the HEAD blob after newline normalization.
Each input is limited to 128 KiB. The tagged and HEAD catalogs allow up to 32
literal spellings. One A64 work admission and scan budget cover the check.

The closed parser shapes are PowerShell switches, strings and aliases,
straight-line Python argparse options, literal shell getopts options and Rust
clap derive fields and linked unit subcommands. Compiled Rust binary names
do not bind a source entry under the guide grammar. A fact identifies the
tag and observed paths and gives declaration lines at the tag, spellings
added after it, and spellings removed after it. Positions from the tag name
the line and tag as guarded values and cite only the file path. Live line
anchors cite verified HEAD or guide bytes. The Git object IDs bind
deduplication internally. Up to eight unmatched guide flags are cited, with
an omission notice when there are more. The fact reports observed declarations
and commands. Execution and prerequisites require separate evidence.

A64 guards every rendered field and reopens both cited files before atomic
admission. Missing, stale, ambiguous or over-bound evidence fails open.
The public replay stays open because the observed guide gives an inline
relative launcher whose working directory is unbound.

## Decision A37: where a named field's data goes (Bearing N5)

`hooks.facts.dataSinks` is a repository and profile scoped switch, off by
default, in the A14 digest. Added after the persisted-formats switch, it changes
the default digest from `568c31725934b541` to `af1f3bb25c571e25` (re-pinned when
sibling switches merge). The A14 detector `review_data_handling` reads the A64
direct request view: a review verb (`review`, `check`, `verify`, `audit`,
`trace`, `confirm`, `assess`) and a data-handling cue (redaction, retention,
erasure, purge, privacy, logging, storage, sink) in the opening sentence, with
no negation, and an ordinary intent that is absent or `trace`. Its one operand
is the single `Type.field` identifier, else the single snake_case field name.
A bare name may repeat the qualified field; a second distinct field, two
qualified names or none select nothing, and a credential-like name never
selects. The operand is installed as the typed `DataHandling` task slot under
the A64 prompt permit and closes at the first edit or compaction. Event, reply
and persisted shapes are unchanged.

After a completed Rust read whose hash-verified returned range contains the
field's declaration in exactly one top-level struct (at most 4 returned files),
one A64 resolution asks the index for the field's uses (`airk_find_code`, kind
`uses`, limit 32). The list must be complete and current: no `limit_reached`,
no dropped results, no changed files, totals equal to the results, every use
live, at most 8 files and at most 6 reading functions. The finder discloses a
list cut for size or an incomplete index page as `limit_reached: size` even
before its deadline. Every indexed use line must still contain the live identifier or an exact string
key, or the list is stale. A string key is not a typed field read. The shared
Rust reader excludes items affected by conditional compilation. Raw identifiers
use their canonical spelling for binding checks. One work and byte budget spans
the whole resolution: the reader
stage continues what the declaration stage left, and backward scans charge
every token they visit.

A function is a reader only with typed evidence whose full type path resolves
to the declaring struct. The struct's path is its crate (the directory before
`src`), its module directories and file, and its name. A repository-root `src`
uses a private crate identity for `crate::` imports. A written path resolves
through `crate::`, a single `use` import of the name or an external crate
prefix, and a bare name declared in the same module resolves there. A path
that ends in the struct's name but resolves elsewhere or not at all (a glob
import, `self::`, `super::`, two imports) refuses the whole fact, as does a
receiver that the body rebinds. Carried evidence starts at a typed parameter or
`self` in an `impl` of the struct. A pattern can locate a field occurrence.
Values from destructuring supply no provenance. Reader files are
opened through the rooted evidence reader and every cited file is reverified
immediately before admission.

A sink from the closed set is reached when one of its argument ranges carries
the field, directly or through the single write of a local:
- an executed `sqlx::query`, `sqlx::query_as` or `sqlx::query_scalar` chain
  (`execute` or a `fetch` method, then `.await`) whose statement literal starts with
  `INSERT INTO t (cols)` or `UPDATE t SET col =`, with the value in a `.bind`;
- `serde_json::to_*`;
- a `tracing::`, `log::` or bare log macro, `println!` or `eprintln!`;
- `std::fs::write` or `.write_all`.

A possible binding of a sink root or a bare logging macro refuses the fact.
Write keywords elsewhere in an SQL literal, a bound write that is not executed
in its chain, unreadable columns or table, and a sink shape inside an
unexpanded macro refuse the fact. Several writes of a local, a write in a block
that does not enclose the use, provenance deeper than four writes, a method
outside a closed read-only list or a compound assignment on a carried local,
and the whole struct moved into a local, a method or a non-`serde_json`
serializer are unknown provenance and refuse the fact. Each sink call keeps its
own identity, and calls sharing a line are numbered.

A sink reports "raw" when the trace finds a raw input for the field. A
candidate transform on the traced value or a serialization call that receives
the whole typed parameter reports "not established" when no raw input is
found. Call names and serde attributes do not prove that data is redacted,
masked, digested or skipped. The fact gives no assurance of protection.
Only guarded identifiers, values and verified citations are rendered.

Recorded exceptions: a value reached through another function, a field access
on an untyped receiver or a longer chain, a whole-body capture of the raw
request, a length comparison and a non-Rust reader are not traced, so they
deliver nothing rather than a guess. Re-exported paths and names imported
through a glob refuse rather than resolve. The finder's live check confirms
each cited range, but a reader changed after that check is caught only if a
listed use line no longer names the field; final verification proves the cited
files current, not that the use list is. The public N5 request names no struct
field, so the detector selects nothing and the replay row stays open. Its
active sink is a whole-body capture, which this slice does not trace. The
synthetic tests use their own names, not the evaluation repository's.

## Decision A38: reconcile reported numbers before explaining them (Bearing N40)

`hooks.facts.reportReconciliation` is a repository and profile scoped switch,
off by default, in the A14 digest; with it the default digest is
`568c31725934b541` (re-pinned when sibling switches merge). The closed A14
intent `reconcile_reports` is the `report_reconciliation` detector of the A64
registry, after the existing detectors, and needs an empty, `explain` or
`investigate` ordinary intent. It accepts a direct opening `reconcile ...` or
`explain the discrepancy|mismatch`, or a direct question clause that asks where
figures come from, why they differ or which figure, number or value to use,
when the direct request holds at least two percent or ratio figures. Reported
and quoted text cannot activate it. The public N40 prompt activates it.

The request installs an empty A64 task slot for the turn and working root. A
completed read of a Markdown or SVG file through A64's rooted evidence reader,
with hash-verified returned lines, becomes the held source when it has 1 to 64
claims; the slot then holds that read's exact returned line digests. A second
such read in the same turn is compared with the held lines, which must still
match the live file; lines read in earlier turns are never evidence. Both files
are reverified immediately before admission, and the fact cites only them.

Claims are percent and ratio figures (`%`, `percent`, `×`, `x`, `times`) only,
with exact decimals (at most six places, twelve integer digits). A signed figure,
a descending or mixed-unit range, a clause or chart node that states both
directions, a figure inside a code fence (a closer must match the opener's
marker and length) and a line over 4 KiB are refused. More than 64 claims, more
than 400 returned lines or a file over 256 KiB deliver nothing; the claim bound
is enforced during extraction, inside A64's scan budget and cancellation.
Subject words come from the claim's own clause, table row label or nearest
chart label; qualifiers (`all`, `only`, `across`, `of N`, `on`, `excluding`,
`including`, `except`, `without`, `per` with up to three words) come from the
same clause, table row, chart node or chart caption. A qualifier renders as its
closed cue followed by each word as a guarded A64 value, and only qualifiers
whose every word passes that guard are compared or shown.

Two claims are compatible when they have the same unit and direction (`faster`,
`higher`, `up` and similar against `slower`, `lower`, `down`), magnitudes within
a factor of two, and every subject word of the narrower claim prefix-matches a
word of the other. A pair needs each side to be the other's only compatible
claim; a range may gather several single values that are compatible with it
alone. Ties and shared-word matches with an extra unmatched subject stay
unpaired. Each bound pair is quantized once, half away from zero, from its
exact decimals at the coarser precision of that pair. A pair whose bounds agree
and whose stated qualifiers are the same is "rounding only: ... agree at <p>".
When the bounds agree but the qualifiers differ, both values and qualifiers are
cited with "the values agree at <p> but the stated scope differs"; otherwise
with "differs beyond rounding; compare the inclusion rules above". At most 6
pairs and 8 values a side are listed. No cause is attributed, nothing beyond
guarded values, qualifier phrases and citations is rendered, and no Git or
commit metadata is read.

Recorded exceptions: CSV, JSON, time and size units and computed quantities are
not reconciled; transformation revisions are not traced; a table cell's
direction comes only from a returned column header; lexical subjects pair only
same-named metrics.

## Decision A39: audience-approved, version-fitted support sources (Bearing N26)

Recorded 30 November 2026 for the Bearing N26 packet and built on the A64
foundation. Owners are `prompt.rs`, `session.rs`, `settings.rs` and
`airk-service/src/service_runtime/agent_hooks/support.rs`.

- **When.** The `SupportAnswer` detector in the A64 request registry sees one
  direct sentence with a draft verb (draft, write, prepare, compose) followed
  by `support`, `customer` or `faq` and `answer`, `reply`, `response`, `entry`
  or `article`, in a request that names exactly one product version (`1.4`,
  `v1.4.0`), with no ordinary intent. Negated and how-to sentences are not
  requests; quoted and reported words never reach the detector. The closed
  A14 intent is `draft_support_answer`; the version leads the identifiers as
  `v<version>` and the next identifier, else the first symptom, is the search
  term. The request is a typed `SupportAnswer` task slot for the prompt's
  working root, cleared by the first edit, compaction or a newer prompt. An
  older service rejects the intent and falls through; there is no retry path.
- **Audience.** The document read and at most six more Markdown files from a
  text search of the index for the term are classified by a closed rule set.
  Internal paths include a `design` or `internal` directory or a segment
  containing `ledger`. A `guides` directory, `docs/api/` or a README supplies
  a public classification when the file has no front matter. A file with
  front matter requires a closed block within 64 lines whose sole field is
  the exact plain `audience: public` declaration. Other blocks refuse the
  resolution. Internal paths take precedence. Other paths without front
  matter are unknown and neither cited nor counted. Hits internal by path are
  excluded before candidates are chosen and counted unread; more than six
  remaining candidates refuse rather than truncate. The output says only
  "internal note excluded" with the count.
- **Version fit.** A version marker is a dotted version with a `v` prefix or
  directly after `version`, `release`, `since`, `from`, `until` or `before`.
  A line's constraint is its own single marker or complete since/until
  interval, else that of its nearest enclosing heading, found in the same
  fence-aware pass that chooses the lines. Any other combination on a chosen
  line or its scoping heading, or a prerelease suffix, refuses the whole
  resolution. A line applies to the requested version, describes another
  version, or carries no marker.
- **Delivery.** Guarded `path:line` citations, version numbers and closed
  labels only; prose is never quoted and the label never reads Git metadata.
  Nothing is delivered without a public line carrying a marker, with more
  than eight cited lines (refused as soon as the ninth is chosen), an
  unreadable, oversized or changed document, or a stale read. The search and
  the scan run in one A64 resolution with a charged scan budget, and every
  cited file is reverified before verified admission.
- **Settings.** `hooks.facts.supportSources` defaults off, is repository and
  profile scoped and enters the A14 digest; with it after
  `fact_api_declarations` the default digest at `738e2ad9` changes from
  `893144c9cb6838a2` to `399db03bfdc76349`. Event, reply and persisted
  formats are unchanged.

Recorded gap: the verbatim public request asks what operators should do
about a stuck job. It gives no direct instruction to draft a support
answer, so the detector leaves the replay silent. The parity corpus also
covers a separate prompt that directly requests a draft.

Safety passes after the re-reviews of `a8c0a271` and `ba8dc923`. A byte-order
mark, alternate front-matter syntax or any other field in the block refuses
rather than falling back to the path. The marker scan checks cancellation at
each step through the line, numeric run and preceding cue. It bounds the
version before splitting it and charges each recognized marker. The version
operand must pass the event identifier grammar, so a version with more than
four digits is not a request.

Known exceptions, recorded when N26 closed complete with exceptions:
- A row that mixes a newer and an older version's behaviour is labelled by
  its one marker; the hook does not prove that every clause fits.
- Marker comparison treats a shorter version as naming every longer one, so
  "since 1.4.9" applies to a 1.4 request, and "from 1.4 to 1.5" reads as
  "since 1.4" because `to` is not a range keyword.
- Fences toggle on any three-backtick or three-tilde line; a shorter or
  different fence inside a longer one is not matched to its opener.
- Internal-by-path hits are removed after the index search returns, so a
  search capped by stronger internal matches can omit the public candidate.
- The detector accepts a draft verb anywhere in the sentence and any dotted
  number of two or three parts as the version, including a noun use of
  "draft" and a measurement such as 2.4 seconds.
- The synthetic tests supply search results directly and do not exercise
  retrieval capping with private matches ranked first.

Phase 6C (A68 primitives). The shared front-matter parser must accept the
document before the case's own audience rule applies. Every chosen line,
heading and version marker is read from that line's live text in the shared
structural reader: live prose with live one-line inline code restored. Fenced,
quoted, indented, commented and hidden text is never cited, which closes the
fence-toggle exception above. Version parts use checked parsing, and the
request detector also requires the shared same-clause cue for a draft verb
with a support, customer or FAQ answer object. A read-me is recognized by its
conventional stem and Markdown extension.

## Decision A40: match each acceptance criterion to where its identifiers occur (Bearing N3)

`hooks.facts.acceptanceCriteria` is a repository and profile scoped switch, off
by default, in the A14 digest. Appended to the fact switches in declaration order, it
changes the default digest to `893144c9cb6838a2` (re-pinned when later sibling
switches merge). The closed A14 prompt intent `review_acceptance` is an
explicit positive opening request to review, check or verify something
against a requirement, criteria, acceptance, ticket, spec or story; negated,
quoted or ambiguous prompts set no intent. An older service rejects the value
and fails open. The event and reply fields and the persisted session format are
unchanged. The request is an `AcceptanceReview` task slot of the shared session
store that closes at the first edit; the detector is registered in the
RequestView registry.

After the intent and a completed read of a Markdown file, the hook examines only
the returned span, outside code fences, comments, block quotes and templates. A
criterion is a list item under a heading that names acceptance or criteria,
operative prose with a capitalised MUST, SHALL or REQUIRED, or a paragraph that
opens with a bold label such as `**R1.**` or `**R1-T2.**`; a line that only
states an exception or exclusion is never a criterion. Its ID is that label,
else its first requirement ID, else its heading's. Its exceptions are A33's
exception lines and their expiry rules, plus explicit exclusion labels
and whole-word scope predicates such as `is out of scope`, `is outside
this requirement` and `is deferred`. A scoped noun can have one modifier.
Ambiguous scope phrases and operative MUST, SHALL or REQUIRED sentences
stay eligible for search. The shared layout binds an exception on a
criterion's own line belongs to it; one that names criterion IDs (by the label
grammar as well as requirement tokens) belongs to those criteria; any other
belongs to the single criterion of its paragraph, else its section; one that
could belong to several delivers nothing. A status marker counts only inside
the criterion's own section. The backticked identifiers and quoted literals of
its non-exception sentences, at most 4 per criterion, are searched as text, at
most 6 searches for the whole document inside one `Resolution`, the first
identifier of every criterion before any second. The document and every hit
path are then reopened through `Evidence`: a hit whose file is gone, changed,
larger than 1 MiB, shorter than the hit line or without the searched text, or a
requirement that changed since the extraction, delivers nothing. Each hit
outside the requirement is classed as a test (role test, `tests.rs`,
`*_tests.rs` or a `tests/` folder), a document, or code.

Delivery is mechanical and renders only through `render_token` and
`render_citation`; admission accepts a `VerifiedFact` only. It lists each
criterion with ID and `path:line`, its exceptions and their dates, and
"referenced in code at", "referenced in tests at" or "referenced in docs at"
with up to two `path:line` each. Absence statements require all of a
criterion's identifiers to have complete indexed replies. Each typed reply
must have zero drops, no `limit_reached` value, a total equal to its returned
row count and fewer than eight rows. An incomplete index reply leaves the
ordinary hook path available. Local identifier or search caps produce a
search-incomplete line for the affected criterion.
It says that a reference is an index locator, not evidence about the change
under review, and never that a feature is missing. It never quotes criterion
prose and carries no secret-looking identifier or path. No criterion, a stale,
unreadable or over-bound file (more than 8 criteria or 3 exceptions per
criterion), a failed search or a closed window delivers nothing.

Recorded exceptions: a requirement fulfilled indirectly, for example by a
default, names no identifier a search can find; the line says only that no
reference was found. The files of a review range are not in the source, so the
hook reviews the requirement and the index, not the change. The public replay
row keeps the verified task text and records the verified observation span
823-831 of the requirement; the earlier span 815-835 pulled in an unrelated
criterion (`U11`, line 833) and is not used.

Known exceptions from the N3 review.

- F1. A hit can retain a stale line number when the identifier moves within the same file.
- F2. Headings that contain the word `criteria` can include unrelated list items.
- F3. Whole-file hit verification can exhaust the aggregate read budget and silence the review.
- F4. The plan and finish jobs each use a separate scan budget within the shared resolution.

Phase 6C migration (A68 primitives). A text search counts only when
`search::classify` proves it complete, and the reply is kept as that proof. The
absence lines are written through the proof-gated claim builder:
"its identifiers: not found in the completed search" and "code and tests: not
found in the completed search". A criterion without identifiers says "names
nothing to search", and the closing lines carry no absence wording. The shared
layout (with N34) reads only live text from the structural reader, so code
fences matched by character and length, indented code, comments, hidden markup
and block quotes are not criteria, and inline code stays in place between its
backticks. Status markers come from the same live text, and every walk over
lines, markers and items is charged to the scan budget. A document the reader
cannot scan completely (for example a line over 1 KiB, or front matter the
status reader declines) delivers nothing. Recorded exception: the
shared same-clause request cue is not adopted for N3. Its object phrase ends at
the first preposition, and the verified public request names the change before
"in ... against the ... requirement", so the cue would refuse the verbatim
public prompt; the existing opening-request recognizer stays.

## Decision A43: cite a tagged upgrade path (Bearing N13)

`hooks.facts.upgradePath` defaults off. An explicit upgrade-guide request
with both versions adds the closed `write_upgrade_guide` intent and retains
its two selectors in an A64 typed task slot for the current turn and
working root. An edit, new prompt or compaction closes the request. Older receivers reject the new
intent and follow ordinary hook handling.

A completed read must fingerprint a changelog, a release or upgrade guide,
or a migration directory's saved listing. Reuse A22 rooted Git reads, A24
tag peeling and ancestry, and N33's changed-tree migration inventory. Both
selectors must resolve to version tags and the source must be an ancestor
of the destination. Bare versions may select their unique tag spelling.
Intermediates are the version tags on a single verified ancestry path
between the endpoints. A competing path, missing tag or limit leaves the
ordinary hook path available.

The destination tag must contain the observed document and each cited
migration. Their bounded live bytes must match the tagged blobs. Only
fingerprinted lines in the destination section or the named listing can
cite recovery cues and standalone required-intermediate directives. Cite up to 32 added forward SQL
migrations by file entry, using N33's naming and same-directory reverse
pairing. An unpaired file is irreversible by file evidence. The result
reports that upgrade-only steps do not apply to fresh installs. It says
the destination runs all migrations from empty when the returned
destination text explicitly describes that behavior.

Delivery names the verified tag path after peeling, migration counts and
path:line locations. The peeled commit IDs establish ancestry in the Git
reader and stay inside it. The fact never orders operator steps, emits
excerpts or claims a
version shipped. A64 provides one resolution, guarded rendering, live-file
verification and verified admission. The resolver rechecks the rooted
Git tag map and the hook rechecks the slot and turn. The pinned public
fixture names an untagged destination and stays open under this tagged
contract.

## Decision A44: which stated combinations tests are named for (Bearing N30)

`hooks.facts.testMatrix` is a repository and profile scoped switch, off by
default, in the A14 digest; with it the default digest is `48f723a42f6b7886`
(re-pinned when sibling switches merge). The closed A14 intent
`design_test_matrix` is the `test_matrix` detector of the A64 registry and
needs an empty ordinary intent. It accepts a direct clause that opens with
`design`, `draft`, `build`, `create`, `write`, `prepare`, `plan`, `propose` or
`outline` (after `please`, `can you` and similar) and names a `QA`, `test`,
`testing`, `acceptance` or `coverage` `matrix` within six words, where the
matrix ends the object or is followed by `for`, `of`, `covering`, `that`,
`which`, `to`, `so` or `and`, so the matrix itself is the deliverable ("Build a
test matrix export endpoint" is an implementation request and stays silent);
A68 direct request matching excludes negated, reported and quoted clauses. The request opens an A64 task slot for the turn
and working root.

After a completed read of a Markdown document with hash-verified returned lines
(at most 400 returned lines and a file of at most 256 KiB, read through A64's
rooted evidence reader and the A68 structural scan), the intact live lines must hold
exactly one table whose header names at least two closed dimensions (`platform`,
`OS`, `operating system`, `runtime`, `version`, `mode`, `profile`, `backend`,
`database`, `store`, `transport`, `browser`, `arch`, `architecture`,
`configuration`, `deployment`, `edition`, `tier`). Each row is a stated configuration: only the value pairs one row
states are combinations, and no cross product is formed. More than 24 rows, more
than 6 distinct values, a value that is not a guarded A64 value of at most 40
characters, a second dimension table, a list instead of a table, or no table
delivers nothing.

Each distinct value is searched once in the index (at most 6 text searches of
20 requested results, subject to the configured text cap). The A68 completeness
proof covers the issued limit. Any failed, not-indexed, dropped, size- or time-limited search, or
one that returns its full limit, refuses the fact, so an incomplete inventory is
never reported as complete. At most 8 Rust test files from the results are read
through the same evidence reader. A `#[test]`, `#[tokio::test]` or
`#[async_std::test]` function counts for a value only when its name contains
the value's words in order. A different qualified test attribute or a local
binding that could change test attribute resolution refuses the inventory.
The bounded Rust lexer supplies declaration tokens and keeps literals and
macro bodies out of the inventory. Raw identifiers use their name without
the prefix. A test under an `ignore` attribute, or a file with any conditional
range in the shared Rust reader, refuses the whole fact. Only the literal
outer `#[cfg(test)]` on an inline module wrapper is exempt. Qualified
conditional attributes stay in the shared ranges. A qualified `ignore`
attribute also refuses the inventory. File names are never evidence. Every cited file is reverified
before admission, after all scanning, and the slot must still be the one opened
by the request.

Delivery is fixed text, closed dimension labels, guarded values and citations:
the table's range, the number of stated combinations, test files and complete
searches; for each combination (at most 8 listed, the rest counted) its row and
either up to three tests named for both values, by line, or "no inspected test
is named for both" with the complete-search proof for the checked value; and "Test names show intent, not what a test exercises; no
oracle is inferred." It never names an oracle, never calls a combination
uncovered beyond the inspected files, and reads no Git metadata. A fact over
`hooks.addition.maxBytes` delivers nothing.

Recorded exceptions: the public N30 prompt activates the intent, but the LOGIN1
requirement span (`server/docs/design/airk-analysis.md:823-831`) states its
configurations in prose without a dimension table, so the case stays open with
silence as the correct result rather than a matrix inferred from prose. Lists of
values under a heading, `cfg` guards as positive evidence, equivalent-check
detection and external oracles are not implemented; non-Rust tests are not
inspected.

Narrowing after review (Codex4, 0fea59d6). A table is visible only outside code
fences, HTML comments (including a line that opens one) and indented code (four
spaces or a tab). A row's cells are split after removing exactly one leading and
one trailing pipe, so an empty cell keeps its column; a row whose cell count
differs from the header's refuses the fact, and the separator must have exactly
the header's cell count, each cell dashes with optional alignment colons. A
header that repeats a dimension, or has more than 8 columns, refuses the fact.
The distinct-value cap is enforced as each value is added, and each pair charges
the A64 scan budget, which checks cancellation. Byte and C raw strings (`br`,
`cr`) are blanked like raw strings; a test file containing `macro_rules` refuses
the fact, since templates can carry unexpanded test-shaped items; an attribute
left unclosed at the end of a file refuses the fact. The kernel caps text matches
at `find.textHits` before counting `total`, so a reply whose results reach the
smaller of that setting and the 20-result request is treated as a full page and
refuses the fact. No review item was left as an exception.

## Decision A46: resolve the Cargo dependency API for the consuming target (Bearing C4)

The closed A14 intent `fix_compile_error` accepts an explicit positive
compile repair request with a dependency path or identifier. It can carry an
explicit Cargo package or Rust path. A64's request detector and prompt permit
install a typed, root-bound slot. Older services reject the intent and fail
open without retry.

A fingerprinted Rust read in a package's `src/` can anchor a normal dependency
entry, including aliases and workspace inheritance. The consuming member's
lock edge must resolve uniquely. The fact cites the entry, any inherited
entry, the locked version and declared features. Optional, target-specific
and ambiguous dependencies fall through. Transitive unification and actual
command-line features remain unverified.

Checked local calls with an unambiguous dependency path or a typed receiver
supply locations. A derived receiver is a related use. The slice does not
resolve method signatures. A shadowing import, alias or module suppresses
the use evidence. A candidate member comparison requires its complete live
manifest to match the index hint. The consumer must itself declare the
workspace for a comparison to fit the two-manifest limit.

A64 bounds two index searches and the blocking scan inside one resolution.
The reader handles up to two manifests (64 KiB each), one lockfile (256 KiB)
and up to two same-directory Rust neighbors in addition to the anchor.
Rooted evidence and guarded rendering produce the fact. Atomic admission
checks the slot ID and turn ticket, and the worktree qualifies deduplication.
The hook never runs Cargo or queries a registry.

`hooks.facts.dependencyTargets` defaults off and enters the settings digest.
Event, reply and persisted session shapes are unchanged.

## Decision A47: reproduction recipes and observed executions (Bearing N23)

The repository and profile switch `hooks.facts.reproSteps` defaults off and
enters the A14 digest. The A64 request view accepts an explicit direct request
for reproduction steps with an issue, test name or literal symptom. A direct
closing request can take one backticked symptom from a preceding report.
The A64 prompt permit installs a transient slot for the current worktree and
turn. An edit, compaction, new prompt or session closure clears it.

A completed fingerprinted read anchors one literal xUnit Fact or Rust libtest
function. An issue-document read must witness the named issue or exact symptom
and can nominate one test file through the index. Cites cover the declaration,
assertions, bounded setup tokens, guard declarations and one adjacent project
manifest. String literal sites omit their values. Two bounded index searches
can nominate one test file and up to three workflow paths. A saturated,
unindexed, dropped, limited or internally inconsistent search declines the
recipe. Phase 6C validates the scoped find payload separately from transport
metadata and uses live source spans, typed issue operands, and typed project
and workflow values. Literal CI command sites must name the verified project
or Cargo target. A Rust `cfg` predicate can be cited as a guard when all
conditions on the declaration and its enclosing modules are captured. An
unsupported guard, an inner Rust conditional attribute, conditional setup or
assertions, or a C# conditional region leaves the test unproved. The shared
Rust liveness ranges enforce this check, including qualified attributes. A
recipe exempts only outer attributes already captured as quoted guards.
The C# scan refuses conditional regions before projecting code. A possible
same-name declaration or import of either test marker also leaves it unproved.
Conditional workflows, matrix exclusions and commands with
filters or other unsupported arguments supply no CI citation. The hook reports
the declared recipe. It neither runs the commands nor infers the reporter's
environment.

One A64 resolution covers the searches and scans. Evidence reads at most six
paths, with 128 KiB per file and 512 KiB total. The guarded fact is admitted
after all dependencies are reopened and the turn and worktree are checked.

An A21 receipt can attest an exact attributable pass, failure or ignored test
in the current session. A reconciled failed lib suite can attest an exact
failure when the captured invocation names the package and lib target.
A read-only lookup checks actor, session generation, worktree identity,
manifest directory, target, exact test name and invocation lifetime.
An ignored row records selection without execution. The receipt is checked
again by its cache serial during atomic admission. Candidate revision remains
unverified. Without an attributable receipt, the addition is a recorded
recipe. The public replay input stays byte-identical and remains open.

The default digest on this base changes from `5e86f1617f9df63a` to
`e9c6ebfbb80e68f0`. The hook event, reply and persisted formats are unchanged.

## Decision A48: a caption's measure against its cited source (Bearing N38)

Recorded 30 November 2026 for the Bearing N38 packet and built on the A64
foundation. Owners are `prompt.rs`, `session.rs`, `settings.rs` and
`airk-service/src/service_runtime/agent_hooks/measure_caption.rs`.

- **When.** The `MeasureCaption` detector in the A64 request registry sees one
  direct sentence with a draft verb (draft, write, prepare, compose, create)
  followed by brief, briefing, summary, announcement, newsletter, slides, deck
  or presentation, in a request that names an audience (customers,
  stakeholders, executives, board, investors, partners, leadership,
  management, users), with no ordinary intent. Negated and how-to sentences
  are not requests; quoted and reported words never reach the detector. The
  closed A14 intent is `check_measure_caption`, held as a typed
  `MeasureCaption` task slot for the prompt's working root and cleared by the
  first edit, compaction or a newer prompt.
- **Claim.** A completed read of a Markdown or SVG file returns matching line
  fingerprints. On the returned lines, a claim is a percentage or multiplier
  (bounded to nine integer and six fraction digits) with a closed direction
  word. Evidence comes from an uninterrupted live Markdown line or a live
  span in a supported SVG text element. Comments, hidden markup and metadata
  cannot supply or join evidence. Ambiguous SVG visibility refuses. A Markdown caption is exactly one claim line; an SVG chart is one
  caption of at most four claim lines that share one direction word.
- **Source.** A Markdown file linked (not as an image) from the claim line,
  or, for an SVG, a Markdown file that embeds it as an image and that a text
  search of the index returns for its file name. More than six candidates
  refuse rather than truncate. A source or caption that marks itself
  internal, confidential, embargoed or not for publication refuses.
- **Scope.** Every source line that states a claimed value with the same unit
  and sign must lie in one level-two section of one source; otherwise nothing
  is delivered. Only that section's prose and headings (not table rows) give
  the closed denominator and inclusion words and up to two lines with the
  opposite direction word. Reporting periods (quarters, halves, fiscal years,
  calendar years and months) must be the same in the caption and the section.
- **Delivery.** Guarded `path:line` citations, the claim's numbers, closed
  words, whether the caption states each, and any claimed value the cited
  source never states. No prose is quoted and the label never reads Git
  metadata. The search and the scan run in one A64 resolution with a charged
  scan budget, and every cited file is reverified before verified admission.
- **Settings.** `hooks.facts.captionMeasures` defaults off, is repository and
  profile scoped and enters the A14 digest; with it after
  `fact_api_declarations` the default digest at `d19cbdd9` changes from
  `877d653b106e1713` to `64d0a6c82168e8de`. Event, reply and persisted
  formats are unchanged.

Recorded exception: a claimed value that appears only in a different metric's
section refuses the whole fact rather than choosing a section, and value
witnesses are matched by number, unit and sign, not by metric name.

Narrow pass after the re-review of `b5838489` (the case then closes complete
with exceptions). An SVG with hidden, invisible, transparent, commented or
definition-only content refuses, and a Markdown claim line with a code span
or hiding markup refuses; fences close only on the opener's character and
length. A link fragment binds its heading's section and an unmatched
fragment refuses. A claim needs exactly one direction word and no negation,
and a negated source line is never reported as the opposite caveat. A month,
quarter or half keeps the year that follows it, and a vague period word
refuses. Front matter must declare a public audience in plain or quoted form,
and a restricted heading, a byte-order mark or an unreadable block refuses.
A typographic minus keeps its sign in the claim and the missing-value list,
and a line with more than eight measures refuses. Each digit run is read
once, measures are charged and long lines check cancellation. An SVG's
embedding-page search must be complete (nothing dropped, no limit reached,
total equal to the results). The detector reads typographic apostrophes and
needs the audience in the drafting sentence. The case future is boxed.

Known exceptions: value witnesses still match by number, unit and sign
rather than by metric name inside the bound scope, and the slug rule follows
the common Markdown form, so a renderer with another anchor scheme refuses.

## Decision A49: state each plan item's prerequisites and completion conditions (Bearing N29)

`hooks.facts.planPrerequisites` is a repository and profile scoped switch, off
by default, in the A14 digest. At integration, the default digest became
`28593c5f1577fd3b` (with only this switch on, `9be0ca870fb6c4a6`).
The closed A14 prompt intent `plan_implementation` is an explicit positive
sentence that opens with "plan" (after an optional polite prefix) and names a
step, implementation, rollout, transfer, migration, roadmap, work, milestone or
phase; it may follow a sentence of context. Negated, quoted or ambiguous
prompts set no intent. An older service rejects the value and fails open. The
event and reply fields and the persisted session format are unchanged. The
request is a transient, root-bound `PlanCheck` session slot that closes at the
first edit; its identity is rechecked at admission.

After a completed Markdown read, the resolver accepts explicit ledger tables
with ID, Status and Prerequisites columns in that order, plus an optional
Completion column. Only observed dependent rows nominate prerequisites. A
status is an exact complete, pending or open marker in the row's Status
cell. The Prerequisites cell must state a positive after, depends on or
requires cue followed by a comma-separated list of IDs. An alternative,
negation, extra qualifier or conflicting row leaves the fact ineligible.

A bare ID resolves only in the dependent row's own table. A relative
Markdown link can bind an ID to a unique row in a different ledger, but
only after the index confirms the named file with a complete reply. Missing
or malformed search metadata, NotIndexed, drops, a limit marker, mismatched
totals, a full page, changed hits and unchecked hits all refuse. An id found
only in an unlinked file establishes no status. There are at most four
boxed searches and four external files. Discovery, searches and final
verification share one A64 resolution window. The plan digest is checked
again before final file-identity and content verification.

The fact cites the row that states each dependency and each status, in
document order. A Completion cell of the exact form test `name` passes
can establish a recorded test criterion. The fact claims neither that the
test ran nor that an unrecognized condition is absent. Long or ambiguous
lines, hidden markup and uncertain front matter refuse. Fences are matched
by character, length and indentation. The guard and atomic admission retain
the same task, turn and worktree binding.

**Known exceptions.** The hook leaves checklist and heading items, reused
IDs without a binding, inferred ordering, general prose conditions and
unstructured or mixed durations unresolved. It neither estimates a duration
nor classifies one as measured from nearby wording. The public replay row is
verbatim and can stay silent because its ledger uses a combined status and
evidence column and its handoff conditions are written in prose. The index
reply cannot attest to search cuts it does not disclose; a link and unique
live row are still required.

## Decision A50: count summaries of one experiment once (Bearing N35)

`hooks.facts.researchSources` defaults off and enters the settings digest.
A direct, unnegated synthesis request or an evidence-strength question opens
the A64 task slot. The resolver uses only rooted, verified lines returned by
read tools in that turn. Read fingerprints are recorded independently of
search and earlier turns. A conflicting fingerprint, truncated observation
store or a new read during resolution leaves the fact ineligible.

A line can nominate a result artifact with a standalone Markdown link,
optionally prefixed by Results. Only relative, fragmentless links to CSV and
TSV are recognized. The supported unquoted tables must have one run_id or
experiment_id column, with the identical nonempty ID on every row and a
numeric measurement on each row. The same verified file must be cited by at
least two current-turn documents. The fact counts only this result artifact
once and cites the linking lines. It does not group the documents' other claims.
The read and render budgets, file identity verification, task slot and atomic
admission continue to follow A64. Long lines and excessive work refuse.

6C migration. A citation is read only from the shared Markdown reader's live
spans (A68): the link must be the whole physical line as one live span.
Fences, indented code, inline code, comments and quotations are decided by the
reader, so a link there nominates nothing; the rest of the document can still
cite. The physical line is used only to verify the observed fingerprints, to
refuse front matter and, on a line with live text, to refuse markup (`<`, `>`)
or template syntax. Markup inside a fence or other inert block cannot veto a
later citation. Front matter (`---`, `+++` or `{`) is recognized only at column
0 of the first nonblank line; an indented first line is an inert code block.
Source lines follow the reader's 1 KiB line bound.
Measurements are finite decimals: an optional sign, an integer part read by the
shared checked parser (at most 20 digits and no larger than `u64::MAX`) and an
optional fraction of 1 to 20 ASCII digits that is never given an integer value;
exponents and named values do not count. The
synthesis prompt cue is unchanged.

**Known exceptions.** A DOI or arXiv ID identifies a publication, and a bare
run ID may be reused. Markdown reports can describe several experiments.
None establishes a unique experiment in this slice. The public ServiceWire
row remains unchanged and can stay silent because its links target a prose
report. Dates, versions and populations are not compared because nearby
tokens alone do not bind them to the same claim or measurement. Quoted tables,
unproven artifact formats, and paraphrased or unlinked claims are left open.

## Decision A51 (Bearing N16). Cite contributor setup evidence

`hooks.facts.contributorPins` defaults off. The A64 request registry recognizes
an explicit request to onboard a contributor. The closed
`onboard_contributor` intent can carry one bounded component selector. The
prompt permit installs a slot for the turn and worktree. An edit, new prompt
or compaction closes it. Older receivers reject the new intent and follow
ordinary handling.

A completed read must fingerprint CONTRIBUTING, a README development section
or a supported build or validation script. A component row locates its
relative scripts. Bare commands need an explicit directory cue. The resolver
compares literal standalone commands with workflow and job defaults and step
overrides in up to four inspected GitHub Actions workflows. It normalizes
path separators in displayed commands and treats Python launchers as equal
only for the same literal arguments. It reports CI setup versions, explicit
working directories, literal matches and documented directory differences.

The rooted working-tree reader supplies literal toolchain channels, SDKs,
engines, Python and framework pins, and PowerShell version directives in
named scripts. The fact can cite a required pin when no single line of the
guide contains both a recognized tool name and the matching version. It scopes its claims to the inspected workflows
and discloses omitted workflow candidates or extra CI commands. Compact
replies list at most one CI command beyond the guide comparisons. The
resolver draws no conclusion from a warm cache. Shell expansion, reusable workflows and
requirements outside the supported pins and literal steps stay unresolved.

A single bounded A64 resolution guards discovery, reads and scanning.
The case verifies cited evidence before atomic admission of its guarded,
worktree-qualified fact. Incomplete, ambiguous, stale or over-budget evidence
leaves ordinary handling available.

## Decision A52: whether two measurements are comparable (Bearing N25)

`hooks.facts.measureDenominators` is a repository and profile scoped switch, off
by default, in the A14 digest. Added after the persisted-formats switch, it
changes the default digest from `85f4ee3c2ec9b089` to `91307ff3c1f6976f`
(re-pinned when sibling switches merge). The A14 detector `explain_benchmark`
reads the A64 direct request view: one sentence that asks (`did`, `does`, `is`,
`has`, `how`, `why`, `what`, ending in `?`) or directs (`explain`, `compare`,
`check`, `assess`, `review`, `quantify`) about a regression, a speed change or a
benchmark, with no negation and an ordinary intent that is absent, `explain` or
`investigate`. Its operands are one or two pairs: consecutive values that each
carry a unit (closed codes `ns`, `us`, `ms`, `s`, `pct`, `b`, `kb`, `mb`) under
the latest backticked row name, packed as `measure_pairs.row:<n><unit>:<n><unit>`,
plus at most 6 other prompt numbers as `measure_terms.`. A value without a row,
an unpaired value, two rows in one pair or more than two pairs selects nothing.
The scope is the typed `MeasureComparison` task slot under the A64 permit.

After a completed read of at most 4 Markdown files (128 KiB, 8,000 lines each)
through the rooted evidence reader, each value must match exactly one table cell
in a row whose label cell is the pair's row, whose number equals the value and
whose unit (the cell's suffix, else the column header, the table's heading or
own lines, else a `<unit> per X` phrase in the enclosing section's opening
lines) equals the prompt's unit, inside the hash-verified returned lines. A
tie goes to the column header sharing most of the prompt's numbers; anything
else is unlocated. Conditions come only from the cell's column header and row,
the table's own section and the enclosing section's opening lines (never the
title's): the denominator class, the period (month and year, ISO date, or
`same day`, which matches only its own line), the revision (a version in the
column header or the table's heading), the `.NET` runtime version and the
hardware label as exact strings, the `BenchmarkDotNet` and `.NET SDK`
versions, and the cache state (steady state, warm or cold).

Delivery cites each cell as `path:line` with its column number, never a row
label, with the arithmetic difference and percentage. Conditions are grouped as
the same (stated and exactly equal), differing, not established as the same
(unequal runtime or hardware strings) and not stated on both sides; unstated
cache state is never the same and says that a warm or cold comparison cannot be
established. A pair whose other conditions are all stated and equal apart from
the revision says the document does not state a cause; any other pair says the
difference does not establish a regression or an improvement. Pairs that do not
fit the addition bound are counted. Only guarded values and verified citations
are rendered, and the work is charged to one A64 scan budget.

The narrow reader accepts unique `Benchmark` or `Method` label columns and
`Mean` or explicit `.NET <runtime> <library revision>` measurement columns.
It refuses comments, front matter, competing cache declarations and an
overlong caption scope. A fenced table is accepted only in an explicit text
dump with a BenchmarkDotNet header. A relative `same day` claim is bound to the
verified file and line. A BenchmarkDotNet Mean supplies no denominator on its
own.

Known exceptions: conditions outside bounded scope, unsupported numeric
formats and unrecognized hardware families remain undetermined. The Markdown
reader cannot establish a changed harness or an unrecorded runtime patch.
The open public row remains unchanged. Its appendix supplies a Mean and
units without an explicit per-call denominator, so that side's denominator
remains undetermined in the fact.

## Decision A53: who said what, before a commitment is assigned (Bearing N37)

`hooks.facts.speakerAttribution` is a repository and profile scoped switch, off
by default, in the A14 digest; with it the default digest is
`4c5525b59858341e` on the merged train. The closed A14
intent `summarize_decisions` is the `speaker_attribution` detector of the A64
registry, after the existing detectors, and needs an empty ordinary intent. It
accepts a direct clause that opens with a request verb (`summarize`, `list`,
`draft`, `compile`, `record`, `capture`, `prepare`, `extract`, `write up`, `pull
out`, `sum up`, after `please`, `can you` and similar) and names decisions,
action items, minutes or follow-ups. A number or quantity before `minutes`
indicates a duration. A68 excludes negated, reported and quoted clauses. The verbatim N37
request includes all twelve numbered transcript lines and does not activate
the detector. Its pasted transcript contains a credential-marker word,
so A14's shared secret guard gives that prompt no clues, and the guard is not
weakened.

The request installs an A64 task slot for the turn and working root. After a
completed read of a Markdown or text file with hash-verified returned lines (at
most 400 lines, physical lines of at most 1 KiB, and a file of at most 256 KiB),
the hook scans one contiguous returned span. A64 rechecks the rooted read before
admission. A68 masks fences, comments and front matter. Only whole visible
lines establish turns, and a clipped line declines the fact. Audience metadata,
when present, must be public. Task markers and quoted or indented blocks do
not establish speaker turns. The
recognized forms are `[Label] ...`, and `**Label**: ...` or `Label: ...` only when
that label recurs in the lines read. A label is one to four words outside a
closed list of field words, each word a guarded A64 value, and never
credential-like. More than 64 turns deliver nothing.

Turns are classed from closed cues, and nothing is inferred from adjacency:

- a question (ends with `?`) or a proposal (`Proposal`, `I propose`, `should
  we`, `how about` and similar) is never a decision or assignment;
- a decision needs an explicit opening `Decision:`, `Decided:`, `Agreed:` or
  `Approved:` from the named speaker;
- a commitment needs a first-person singular opening (`I'll`, `I will`, `I'm
  going to`) with no negation in the utterance apart from `no later than`. Its
  owner is that speaker. Its due date is reported only when exactly one
  calendar-valid date (ISO, day and month, month and day, or a weekday)
  follows `by`, `before`, `due` or `no later than` and no other date appears.
  Otherwise it reports "no due date stated" or "no single valid due date stated".
  Group and third-person
  commitments and one-off field labels are statements;
- a correction (`correction`, `amended`, `update`, `clarified` and similar) or a
  retraction (`withdrawn`, `retracted`, `I withdraw line N`, `I retract line N`)
  applies only when it names exactly one earlier `line N` from the same
  speaker. A retracted turn is reported as withdrawn and loses its decision
  or assignment. An amended turn keeps its kind and drops the owner and date.
  Competing corrections of one line decline the fact. An unlinked correction
  is listed as not applied.
  Signed targets and ranges do not bind a line.

Delivery names only speaker labels (word by word), dates and `path:line`,
statements grouped by speaker, and similar labels kept distinct. It closes with
"Only explicit decision cues and first-person commitments are attributed; a
question or proposal establishes no approval." A fact over
`hooks.addition.maxBytes`, notes with fewer than two turns and no decision,
commitment, question, proposal or correction, and any stale, unreadable,
redirected or over-bound file deliver nothing.

Recorded exceptions: replies such as `yes` or `no` are statements, not approvals;
corrections must cite a line number; owners named in the third person are not
resolved; only the file just read is evidence.

## Decision A54: an embedded image's accessible-name evidence (Bearing N39)

Recorded 30 November 2026 for the Bearing N39 packet and built on the A64
foundation. Owners are `prompt.rs`, `session.rs`, `settings.rs` and
`airk-service/src/service_runtime/agent_hooks/accessibility.rs`, which reuses
N38's link resolver.

- **When.** The `Accessibility` detector in the A64 request registry sees one
  direct sentence with a review verb (review, check, audit, verify, assess,
  evaluate, test) in a request that names accessibility (accessibility,
  accessible, screen reader, a11y, alt text, aria-label), with no ordinary
  intent. Negated and how-to sentences are not requests; quoted and reported
  words never reach the detector. The closed A14 intent is
  `check_accessibility`, held as a typed `Accessibility` task slot for the
  prompt's working root and cleared by the first edit, compaction or a newer
  prompt.
- **Markup.** The shared structural reader returns live Markdown and typed
  HTML or SVG tags separately. Front matter must establish public eligibility
  when present. HTML comments, code spans and fences supply no markup.
  Tags are parsed with quoted attribute values and may
  span lines; an unterminated tag refuses. On the returned lines of a page
  read, the hook recognizes inline Markdown images with alt text and a source,
  and HTML `<img>` tags. Every inline `<svg>` root counts. More than one inline
  SVG or more than four images in all refuses the fact. An
  SVG root's `role`, `aria-label` and `aria-labelledby` come from its own
  tag, and its `<title>` and `<desc>` only from direct children before its
  end tag; a root that cannot be parsed to its end refuses.
- **Name evidence.** An `<img>` with a competing name attribute and an
  inlined SVG with `aria-labelledby` refuse. The fact records the embedding's
  alt text presence and length and the SVG root's own attributes separately.
  Accessible-name computation requires a rendered check.
- **SVG read.** At most six current Markdown or HTML candidates from a
  complete index search for the filename. Each candidate must contain an exact
  local embedding of the SVG before it supplies evidence.
- **Delivery.** Guarded `path:line` citations, attribute names, presence and
  character counts, and a closing statement that a rendered check is needed.
  An image file other than an SVG is not read and its path is not rendered.
  Alt and label text, rendering results and Git metadata never appear. The
  search and the scan run in one A64 resolution with a charged scan budget,
  and every cited file is reverified before verified admission.
- **Settings.** `hooks.facts.renderedAccessibility` defaults off, is
  repository and profile scoped and enters the A14 digest; with it after
  `fact_caption_measures` the default digest at `dd9c8d1e` changes from
  `64d0a6c82168e8de` to `317108038187ea55`. Event, reply and persisted
  formats are unchanged.

Recorded exception: names supplied by CSS, `<label>` association or
`role="presentation"` on an ancestor are not detected; the closing rendered
check remains required.

Narrow pass after the re-review of `43175aae` (the case then closes complete
with exceptions). Code spans close only on a backtick run of the opener's
length and an unmatched run refuses; fences close on the opener's character
and length. A page with a template, noscript, script, style, textarea, base
URL, picture, source, `srcset` or any hiding markup refuses, as does an
`<img>` that is hidden or selects among sources. An SVG root that is hidden
or has a role outside img, graphics-document, graphics-symbol and figure
refuses. Page scans index lines once, charge each match and stop at the first
match over 64. An SVG's embedding-page search must be complete. The detector
reads typographic apostrophes and needs the accessibility cue in the review
sentence. The case future and its dispatcher call are boxed.

Known exception: hiding by an ancestor, a stylesheet class or script is not
detected beyond the page-wide markers, so the closing rendered check remains
required.

## Decision A55: state each option's measurement evidence and unknowns (Bearing N31)

The default-off `hooks.facts.optionEvidence` switch enters the A14 settings
digest. The closed intent `compare_options` accepts a direct comparison with
two to four distinct quoted or backticked option operands. The A64 request
registry preserves ordinary extraction with the switch off. A typed prompt
permit binds the task to the working root and pre-edit turn. Older services
reject the intent and fail open.

The hook examines a completed, fingerprinted Markdown read. A measurement
belongs to one positive measured assertion or to one numeric column whose
option and unit are in a verified table header. Limits, examples, fenced or
inert markup and ambiguous statements supply no measured result. Each
location retains its unit, available metric, stated condition dimensions and,
for a labeled table, workload. Nested headings preserve parent conditions.
A mismatch cites the actual pair. Constraint and counterevidence locations
require an affirmative assertion about that option.

One A64 resolution covers up to four anchor documents, one lookup per
unmeasured option and up to four nominated Markdown files. Each file is
capped at 64 KiB with a 512 KiB aggregate per pass. The final pass rechecks
anchor digests and observed lines, and verifies all loaded paths before
admission. Unusable inputs, incomplete lookups and over-bound evidence give
no fact. The hook stores at most 40 mentions per option and renders up to
three locations per evidence kind. The guarded fact cites locations and says
when an option is unmeasured in the checked evidence. Recommendations,
measured values and excerpts are outside this slice.

The original public replay remains open. Its request quotes no options, so
the strict trigger yields no fact. Its returned read covers the Linux
comparison only, without the other platform and build-toolchain controls.

## Decision A58: order incident events across logs (Bearing N24)

`hooks.facts.incidentTimeline` defaults off and enters the settings digest.
An explicit timeline request adds the closed `build_timeline` intent: one
direct clause that starts with a construction verb, names a timeline or
chronology and names incident evidence. A user-interface timeline or a
negated request is not one. The intent installs an A64 typed task slot
stamped with the current session turn. Older receivers reject the intent
and follow ordinary hook handling.

After a completed read, the resolver considers only lines stamped with the
request's turn or later. It verifies each line against the live file. A
saturated session observation budget, malformed or zoneless timestamp, mixed
or duplicate source labels, overlong line or excess group refuses. Two to four
plain `.log` timestamped sources qualify. Front matter and markup refuse. A source is labeled by its one explicit
`host=` value or its file stem.

An operator offset is a complete `<source> clock offset <signed value> <unit>`
line in a returned plain `.txt` note. The reader also accepts `skew` and
minutes. Ambiguous lines, duplicate offsets and magnitudes greater than one day
refuse. For a shared explicit zone with an offset for every source, timestamps
can establish cross-source order only when separated by more than twice the
largest absolute offset. Otherwise only time windows or within-source timestamp
order are available. The conclusion is conditional on the stated offsets.

A shared `job_id` groups events only in the same explicit tenant scope, or when
neither event states a tenant. Incidental identifiers do not form groups.
Conflicting duplicate fields refuse. Differing counter values are reported as
unresolved. The output omits ID values and causes, and cites grouped events,
zones and offset lines. A64 supplies one gated resolution with charged scans,
guarded rendering, rooted revalidation and slot-checked admission.

Known exceptions: returned naming and increment snippets cannot prove that both
deployed writers advance one monotonic counter for the same job. The resolver
therefore withholds counter order, including the generation order expected by
the unchanged open N24 v2 positive row. Timestamps alone cannot supply it. The
replay runner bounds composed sidecars separately from its pinned blob cap, so
its combined fixture can exceed the pinned 8 MiB by the bounded sidecar amount.

Phase 6C (A68 primitives). A returned line is evidence only when its whole
text is one live span of the shared Markdown reader, so fenced, commented,
quoted and hidden lines are skipped. Each file is split into lines once,
charged per line, and every timestamp, counter and stated-offset number is
parsed with checked arithmetic. An overflowing stated offset leaves the
time evidence unresolved, and the hook stays silent.

## Decision A61: what a demo document needs and shows (Bearing N42)

`hooks.facts.demoCheckpoints` is a repository and profile scoped switch, off by
default, in the A14 digest; with it the default digest is `a3241d6f0bfa2367`
(re-pinned when sibling switches merge). The closed A14 intent `prepare_demo`
is the `demo_checkpoints` detector of the A64 registry, after the existing
detectors, and needs an empty ordinary intent. A positive clause opening with
a request to prepare, plan, pick, run or teach a demo, workshop, lab or similar
must state at least one closed audience constraint in the same clause. The
supported constraints are `audience.no-cloud-account`
(a negated `cloud account`),
`audience.linux` or `audience.minutes-N` (1 to 600). The codes are the
detector's selectors, validated by A14 and kept out of ranking terms; reported
and quoted text cannot activate it. The public N42 prompt does not activate it:
it mentions a model API key, so A14's shared secret guard gives that prompt no
clues, and the guard is not weakened.

The request installs an A64 task slot holding its audience codes for the turn
and working root. After a completed read of a Markdown or text document with
hash-verified returned lines (at most 400 lines of at most 4 KiB, a file of at
most 256 KiB, read through A64's rooted evidence reader and reverified before
admission), only one contiguous span of returned lines can supply facts.
Front matter and HTML markup that can hide text decline the fact. Blockquotes,
indented examples and unknown command contexts supply no evidence.

- prerequisites: prose lines with a closed cue (`requires`, `required`,
  `prerequisite`, `you need`, `needs`, `subscription`, `account`, `billing`,
  `Windows only`, `Linux`, `macOS`, `SDK`, `API key`) on
  unnegated lines, and bullet items under an observed prerequisites heading.
  An explicit optional marker withholds a conflict;
- version pins: `dotnet add package`, `dotnet tool install`, `pip install`,
  `npm install`, `yarn add`, `pnpm add`, `cargo add`, `cargo install`, `go get`,
  `gem install` and `docker pull` commands in shell fences or paired inline
  code. Only closed option shapes and recognized version forms are reported.
  Image tags are floating. A SHA-256 digest must have 64 lowercase hex digits,
  and A64 must approve the full value before the output can show its first
  twelve digits;
- learner-visible outcomes: an `output`, `text`, `stdout`, `log`, `plaintext`
  or `result` fence opener, or a prose line with `you should see`, `should
  print`, `should report`, `should return`, `prints`, `expected output`, `ends
  with` or a similar closed cue.

Fences are tracked by marker and length, so a fence shown inside a longer fence
is not an opener. The conflict table applies only to an explicit, unnegated
requirement in a single clause. It pairs a cloud account with `no cloud
account` and `Windows only` with `Linux`.
Delivery is fixed text, closed cue and audience labels, guarded package names
and versions, and citations: the prerequisites, "prerequisite <x> at path:line
conflicts with the stated audience constraint <y>", "install of <p> at path:line
pins <v>", "the install at path:line is unpinned: a floating restore does not
reproduce this revision", observed outcome lines when present, and "These are
the document's stated facts; choosing the example is left to you." It never
chooses the demo. At most 10 prerequisites, 12
installs and 8 outcome lines are listed with the rest counted; more than 64
findings of one kind, a fact over `hooks.addition.maxBytes`, a document without
any finding, and any stale, unreadable, redirected or over-bound file deliver
nothing. No Git metadata is read.

Recorded exceptions include product version comparison, time estimates,
execution from the stated start state, output comments in console blocks and
facts requiring multiple documents. Unsupported option forms, ambiguous prose
and digests refused by A64 are omitted. The public replay observes only a
subset of the verified example, omitting the image declaration and later
checkpoints.

## Decision A63: verify a recorded reversal before surfacing it (Bearing C10)

- **hooks.facts.revertedChange** defaults off and enters the A14 settings
  digest. Adding the switch changes the ordered default digest from
  `893144c9cb6838a2` to `15493a73155ee033` on this base. An explicit restore
  request naming a full commit ID adds the closed **restore_reverted**
  intent through the A64 registry. Ordinary edits and quoted requests
  keep their original clues. The task slot closes at the first edit,
  a new prompt, compaction or session closure.
- After an affected-source read, require in-process SHA-1 verification,
  matching live and committed bytes, and matching line fingerprints. In
  one budgeted walk of at most 1,024 commits, require a unique explicit
  full-ID revert marker and prove the observed file transition in both
  directions. The walk stops at the named commit. It reports an off-branch
  commit only after reaching the root of the supported linear history.
  Merge, ambiguous or incomplete history leaves ordinary hook handling.
- Require a unique surviving pre-change hunk overlapping the observed
  lines, or whole-file equality when common context is unavailable.
  Refuse when the original changed lines reappear, including after a
  revert of the revert or a manual reapply. This is a byte and line check
  for the scoped hunk. The fact cites the verified original and reversal,
  the historical revert message ID, and up to eight later same-file
  commit IDs, with omissions disclosed. It makes no restoration decision.
- Inspect up to six bounded historical body lines for guarded prerequisite
  operands. Check named paths against HEAD and identify occurrences in the
  verified live source. Conditional code cannot prove a prerequisite, and
  the prefix of a Rust raw identifier is not itself an identifier occurrence.
  Other identifier states remain unknown. Reopen cited
  live dependencies before admission. Free-form messages, subjects and
  linked decision lookup are deferred in this slice. The verbatim public
  case stays open because its request names no commit and its maintainer
  removal carries no literal full-ID revert marker.

## Decision A64: shared Bearing hook foundations

New and migrated Bearing resolvers use the shared rendering, evidence and
budget primitives. The fact builder accepts fixed prose and guarded tokens
whose shape and length depend on their kind. Use the code-identifier grammar
for identifiers. Values reject high-entropy hex and base64-like runs as well
as credential markers. Git commit IDs use the typed renderer with the A22
proof that the decoded commit hashes to that ID. Roles and prose must exactly
match an entry in a closed phrase set declared by the case. Citations require normalized
worktree-relative components. Wiki links use code spans for markup
delimiters. A code span chooses a fence longer than any internal backtick run.

Open follow-up evidence through a pinned working-tree directory, count the
files and bytes, and retain the relative paths and content stamps. Before
admission, reopen the cited evidence through the same root and compare root
identity, regular-file identity and content. A changed, replaced, unreadable
or enlarged dependency declines delivery. Apply a single global and per-session
admission to the whole resolution, including search. Reserve time for the
ordinary hook. Cooperatively check deadline and cancellation inside scans.
A blocking job holds its admission until it exits, including after timeout.
A result is still subject to the ordinary atomic turn, worktree, deduplication
and charging checks. Admission takes a VerifiedFact created by finishing
the guarded builder with a completed evidence receipt. Every cited path must
be a file verified by that receipt. An exhausted scan budget prevents the
whole resolution from delivering, including when a caller ignores an iterator
error. Compatibility calls reserve time for fallback in the same window.

Amendment to A5. Take a transient prompt permit under the session lock before
any folder lookup, including when a new prompt disables the hook. Consume it
under the lock. An edit or compaction observed during lookup lets the current
prompt finish ordinary bookkeeping but prevents installing a task slot. A
newer prompt, working-folder change, session end or clear also invalidates a
pending permit. Store typed slots by task and working root in working memory.
Check the slot identity again when a fact is admitted. No permit or task slot
is persisted.

Amendment to A14. Run case detectors over one direct request view. Quoted or
reported words cannot supply a task command. Typed parsers can use well-formed
quoted operands only in their argument positions. Keep the ordinary lexical
ranking clues independent of these detectors. Choose the first matching entry
in the intent registry: structured selectors first, direct task requests
second, and secondary task requests last. Secondary requests that require an
empty or compatible ordinary intent keep that requirement. A21 requires the
qualified test name in the same direct request as the test command. Only the
selected detector can contribute operands. An enabled A30 diagnosis may emit
its closed intent label for a credential-bearing prompt. No operands or
other clues from that prompt are copied.

C2, C3 and C6 (A25) use verified admission. C6's explicit request is a typed
`UnitFix` task slot that the first edit or compaction clears. Its whole
resolution, including the index search, runs under one resolution admission.
The legacy admission caller allowlist covers the unmigrated resolvers. Each
migration removes its caller, and the last migration removes the legacy
adapter. Command receipts keep their existing invocation-token proof.

Recorded exceptions. Pending prompt pressure can evict the oldest permit,
which makes a still-running lookup stale. An edit fences only the actor that
reports it, so a subagent's edit does not clear the parent's slot. The rooted
reader refuses symlinks and multiply linked files, including regular files
that earlier cases could resolve within the worktree. Windows preflights the
leaf by name under pinned ancestors and repeats the checks through the
opened handle.

### A64-W: read-only prompt-context capability

The adapter computes candidate matches locally. It makes a prompt-context
control request only when a task detector can change the ordinary clues.
The probe sends the event's cwd, profile and remaining probe budget. The
same-user service checks the silent-folder list before resolving the indexed
cwd and profile. For a silenced cwd it returns no detectors. The reply
contains the instance fence and a bounded set of enabled detector IDs.
Both sides cap the probe at 50 ms. The reply carries no settings values,
paths, prompt text or secrets.
The probe and hook send use the caller's original deadline.

The adapter sends the exact ordinary clues from 3677cef6 when the probe
returns no applicable detector, times out, fails, or reaches an older
service. A probe runtime initialization failure also uses the ordinary send.
The adapter sends an enabled detector's task operands in the existing
UserPromptSubmit fields, keeping the ordinary names, errors, symptoms and
constraints. It fences the send to the probed instance. Only a definite
pre-admission instance refusal permits a retry with ordinary clues.
An older adapter can send its original neutral event directly to a newer
service. Hook event, reply and persistence shapes remain unchanged.

The 149-prompt fixture records every ordinary field at 3677cef6 with no
switch-off allowances. Single-switch tests allow owned intent and operand
changes only. The 12 originally observed own-positive payload differences
are reviewed only with their owning detector enabled. The N1 control that
differs from its positive only by the optional "Please" is also allowed
only with N1 enabled. The service still requires the case's evidence before
delivering a fact.

## Decision A65: verify a local documentation link fragment (Bearing N18)

`hooks.facts.docLinks` defaults off and enters the A14 settings digest. An
explicit positive documentation link repair request selects the closed
`repair_doc_link` intent. A64 installs the current turn's root-bound task
with its prompt permit. An edit, compaction or new turn closes the slot.

A fingerprinted Markdown read anchors one working-tree document. Inspect
simple inline navigation links in the verified lines, outside comments,
code and quoted blocks. Follow only same-page and root-contained relative
Markdown links with a plain fragment. For an existing destination, check
supported GitHub-style ATX heading slugs in file order, including numeric
suffixes on collisions, and explicit HTML IDs or anchor name aliases.
Working fragments stay silent. When exactly one checked fragment is
unresolved, cite the incoming line and existing target and give the
fragment. The hook supplies no replacement and quotes no prose.

The evidence scope is the working tree. External URLs, version-labeled paths
and explicitly versioned repair requests remain outside it. Missing files,
unsupported heading syntax, ambiguous markup, redirect metadata and
unobservable destinations leave ordinary handling available. A single A64
resolution checks file and scan budgets, reopens its evidence and admits
only a guarded, worktree-qualified fact for the same turn and task slot.

## Decision A67: what a rollout guide says about two versions (Bearing N4)

`hooks.facts.rolloutCompatibility` is a repository and profile scoped switch,
off by default, in the A14 digest. Appended after
`hooks.facts.researchSources`, the switch made the default digest
`594c4a5759f0fc3d` at integration. The closed A14 prompt intent `review_rollout` needs a
request that names exactly two distinct dotted product versions (two or three
numeric parts) and one direct sentence that opens with review, check, assess,
audit or evaluate (after an optional please, can you or could you) and names
rollout, rolling, compatibility, rollback, downgrade, roll out, roll back or
upgrade order. A dotted number after a section, chapter, step, page, figure,
table, item, clause, appendix, paragraph or line word, after `§`, or before a
time, size, percent or count unit is an operand, and any operand sets no
intent. A sentence with a negation (typographic apostrophes read as straight
ones) is not a request, and quoted or reported words never reach the detector
(A64). An older service rejects the value and fails open. The event and reply
fields and the persisted session format are unchanged. The two versions are an
A64 `RolloutReview` task slot for the turn and working root, closed by an
edit, new prompt or compaction.

After the intent and a completed read of a Markdown file, the hook loads that
file through `Evidence` and scans only its returned lines under one
`Resolution`. Only visible prose is evidence: closed YAML front matter, code
fences (opened and closed with at most three columns of indentation, closed
only by the opener's character and at least its length), indented code, block
quotes, inline code spans (closed only by a backtick run of the same length)
and HTML comments are dropped. Unclosed or TOML front matter, a line longer
than 16 KiB, or a line with `aria-hidden`, a `hidden` attribute or
`display: none` refuses the document. Every line, every dotted run (read once,
linearly) and every table row is charged to the scan budget, and each charge
checks cancellation and the deadline.

A version token is a dotted run of two to four parts whose first part (after an
optional `v`) and later parts are one to four digits or `x`; `net8.0`, `1.5x`
and longer chains are not versions. A token names a requested version when
their parts agree up to the shorter, or up to an `x`. A returned line with a
token that shares a requested major but not its numbers (an older or other
release line such as 7.9 for 7.0) refuses the document. It finds:

- order: "in any order", "in whatever order", "no flag day", "nothing has to
  move in lockstep" or "order does not matter" say no order is required;
  "upgrade the hosts (clients, servers) first", "must be upgraded first",
  "before upgrading the clients" or a "flag day" other than "no flag day" say
  one is. An order line with a negation outside the closed free-order phrases
  above (two of which, "no flag day" and "order does not matter", carry their
  own negation word) or naming any
  version other than the requested ones refuses the document;
- a version pairing table, only when verified: a header, a separator whose
  cells are all dash runs, and at least two body rows, all returned and
  contiguous in the file and of one cell count, where header cells and
  first-column cells each pair a host, server, client, reader, writer,
  producer or consumer role with exactly one requested version and together
  cover both. Other tables are not evidence;
- unclassified references: unnegated lines naming both requested versions
  with rollback or replacement wording (replace, downgrade, roll back, back
  out, revert), or else with failure wording (fail, break, reject). They are
  rendered as references with that wording, never as a caveat or a failure
  finding.

Delivery needs both requested versions on one returned line and an order
statement; both order kinds, more than 6 lines of one kind, two requested
versions of one major, a stale, unreadable or over-bound file, a cancelled scan
or a closed window deliver nothing. The fact names the two versions as guarded
values and cites each statement by `path:line` (the table by its range, with
row and column counts) through `render_token` and `render_citation`. It quotes
no prose, says the statements are the document's and that the code paths they
describe are not verified, and never orders operator steps. Admission accepts a
`VerifiedFact` only and rechecks the slot.

Recorded exceptions: the public fixture lists no observation ranges, so the
replay row reads the whole guide (`docs/migrating-to-v7.md` lines 1-117) and
the control reads `docs/performance.md` lines 1-11; on the pinned guide the
fact cites the order lines 9, 11 and 77, the table at 13-16, and line 101
(replacement wording) and line 31 (failure wording). The back-out note at
`docs/migrating-to-v7.md:88` names no version and is not cited, and the wire
protocol and code locations the fixture lists are outside the read. Scope is
by version numbers only: an order rule written for another product or
deployment mode that uses the same version numbers, or one scoped by a heading
rather than its own line, cannot be told apart. Polarity is lexical: a
negation elsewhere on an order line refuses even when it qualifies another
clause, and a reference line's wording may describe another subject, which is
why those lines are unclassified. Two releases of one major (for example
2.1.0 and 2.2.0) are recognized in the prompt but always refused by the
reader. A dotted operand with no section word or unit beside it ("budget of
4.0") is read as a version.

Phase 6C (A68 primitives). Statements come from the shared structural reader
(`structural_spans`): each line's live prose in source order, with live inline
code kept in place as a blank. Front matter (YAML, read by the reader's
front-matter format), fences, indented code, block quotes, comments and hidden
markup are not statements, replacing the case's own lexer. A line whose live
parts a hidden gap separates (a comment or hidden markup inside it), inline
code that crosses lines, TOML front matter, a reader error or a line over the
reader's 1 KiB limit refuses the document. Every line, span, operand and the
piece sort are charged. The request detector keeps its own sentence rule: the
shared same-clause cue ends the object phrase at "for", so it would no longer
recognize the verbatim public request ("Review the wire-version negotiation
change for rollout safety"), which is a recorded exception.

## Decision A68: evidence and claim guards for the Bearing harvest

New and migrated cases use the shared search, text, rendering and scan
primitives with A64 verification and admission. Phase 6B makes them available.
Phase 6C moves each existing case to these APIs.

A `CompleteSearch` certifies one typed find reply for the limit used in the
request. A reply is incomplete if it is not indexed, drops any result, reports
a limit, reports a total different from its result count, or fills the
requested page. The proof covers only this reply. The case establishes the
query scope and checks which results satisfy its predicate before rendering
an absence claim. `ClaimText::absence` requires the proof and uses fixed,
scoped wording for not found, no matches, unmeasured and no independent source.

The structural reader takes the file bytes, format and inclusive one-based
read range. It reads from line one to establish context and returns the
original visible slices and their physical line numbers within the range.
An opt-in reader also returns closed live shell and output fences, with the
first whitespace-delimited word of the info string selecting the type.
Supported shell labels include `sh`, `zsh`, `console`, `shell-session`
and `pwsh`. Output labels have their own type. The reader also provides
inline code, Rust literals, C# string fragments outside interpolation holes,
and supported YAML, TOML and JSON values with structural paths as typed
operands separate from prose and code.
Additional opt-in views support bounded YAML block sequences, literal XML
attributes bound to element paths, leading generated-header metadata used
only to exclude a file, and physical statements with source and view offsets
for inline operands and explicit
gaps where comments or other stripped content break adjacency. The strict
Markdown projection preserves verified inline code delimiters and physical
line numbering, and refuses the document on a hidden gap in a live statement.
Markup capture retains opening and closing positions, depth and attribute
operands, with at most 24 attributes per tag. SVG title and description tags
remain available as markup, with their contents excluded from captured live
text.
The Markdown reader excludes leading YAML or TOML front matter, fenced and
indented code, inline code and HTML comments. In all Markdown views, the
contents of `<pre>`, `<code>`, `<script>`, `<style>`, `<textarea>`, `<del>`,
`<s>`, `<strike>` and `<blockquote>` supply no live spans, operands or
statements. Visible `<details>` and `<summary>` keep their ordinary Markdown
semantics. The HTML and SVG views retain their own visibility rules.
A fence closes with the same character, at least the opener's length and
only whitespace following it.
Inline code closes with a backtick run of exactly the opener's length.
The source reader excludes Rust and C-family comments, doc comments and
supported quoted, raw and verbatim literals. The Rust lexer preserves the
source spelling of a raw identifier and supplies its unprefixed name.
A conditional Rust attribute or cfg macro removes its owning file-level
item from evidence, including that item's other statements. A conditional
inner crate attribute excludes the crate file. The C# reader excludes every
arm of a conditional directive region. No reader evaluates a predicate.
The markup reader excludes
inert elements and descendants hidden by `hidden`, `aria-hidden`, `display` or
`visibility` attributes and inline styles. Attribute and CSS checks cover
ASCII case and spacing variations. The markup reader uses explicitly balanced
tags, recognizes HTML void elements and accepts SVG self-closing tags.
It abstains on ambiguous syntax, including encoded or complex visibility
declarations, unclosed comments, unmatched inline delimiters and unsupported
source interpolation. It also abstains on
invalid encoding, ranges or exhausted scan bounds. The reader does not
resolve stylesheet rules or external resources.

`ClaimText` reserves the absence, protective and equivalence vocabulary.
Unproved phrases fail verification even when split across literal or guarded
fragments. Protective proofs cover a verified redaction or mask replacement,
a guard-rejected token and a checked owner-private file handle. The handle
check proves file permissions for that handle. A64 still binds the file to
the evidence. An equivalence proof requires two guarded values with the same
normalized period, unit, scope or precision. The case owns the extraction
and normalization of the two operands. Colloquial or inferred equivalence
cannot support a claim.

The byte scanner checks cancellation and charges the shared budget before
each chunk of up to 1 KiB. The structural reader caps a file at 256 KiB, a
physical line or markup tag at 1 KiB and nesting at 64. Decimal helpers
accept bounded ASCII integers and refuse overflow. A stopped scan cannot
supply a partial fact.

## Decision A72: re-review an original behavioral witness (Bearing N7)

- **hooks.facts.findingReview** defaults off and enters the A14 settings
  digest. On this base the ordered default changes from `a9f97ec0014e6867`
  to `e1b3e52e8b6e4529`. The A64 request view recognizes a direct
  **rereview_finding** request of the form `Re-review finding from BASE to HEAD
  with witness PATH`. An optional `and receipt PATH` names a JSON record.
  The shared worktree-bound permit expires at the first edit, a new prompt,
  compaction or session closure.
- Wait for a fingerprinted read of the named witness. A22 verifies both
  commits and the candidate's ancestry. Require the named candidate to be
  current HEAD and require the live witness to match its verified blob.
  Compare the whole original witness to the candidate witness. Cite only
  current line numbers. A changed or moved witness without byte equality
  makes the disposition unknown. Implementation names, line movement and
  the presence of added tests do not establish resolution.
- A named read-only JSON receipt, at most 4 KiB, can record the outcome of
  the same witness at each revision. The top-level `witness` is its rooted
  path and `witness_sha256` is the SHA-256 of the unchanged Git blob.
  The `prior` and `current` records each name `source_commit`, `clean`
  and `outcome`. Require both clean revision identities and a failed prior
  result. A current pass supports resolution under the recorded witness.
  A repeated failure leaves the finding open under that witness. Dirty,
  ignored, mismatched or unavailable results leave the disposition unknown.
  This is reported evidence from the named receipt. The hook executes no
  witness and provides no receipt authentication. AIRK stores no new format.
- The one A64 resolution uses the A22 ancestry and byte bounds and reopens
  every live dependency before delivery. The verbatim public case remains
  open. Its original review record is unavailable, and the request lacks
  the explicit base and witness selectors required by this slice. The
  recorded test source there supplies a reading-based witness.
## Decision A73: prove a failure link from a reported test to a session edit

A failure link connects one reported failing test in an attributed target to
one definition edited by this actor. It uses one template with typed values
and guarded file locations.

> The runner reported test T failed in target X. T's definition at L contains a reference to S, which this session changed at M.

`hooks.facts.failureLink` is global. `off` is the default. `shadow` computes
the fact with its own budget and delivery history. `on` admits a visible fact
against the ordinary hook budget. The failure link and generated-file
ownership (C2) take precedence over ordinary additions on their events.
Charge a delivered message once even when it records multiple fact IDs.

### A4 amendment for failure-link witnesses

`HookEvent.failure_link` is an optional extension. A completed edit can
carry `edit` with up to eight inclusive one-based ranges on reported paths.
Each range contains the first line and a SHA-256 per inserted or replaced
line. The stock adapter projects a Claude Code Edit response's structured
patch and omits unknown shapes, shared lines in a replacement block and
deletion-only hunks. On Windows equivalent path spellings identify the
same file only after the service resolves the indexed spelling and verifies
both rooted file identities. It reopens the file and verifies each line. A `command_start` extension on a
pre-tool event carries the invocation digest used by the receipt reader.
These records contain no command or patch text. Carry the extension on
the verified installed pair's `AgentHookReceipt` request. Without a paired
service image the adapter sends the ordinary event. The failure-link
switch also enables receipt transport. A21 still
owns its prompt-driven summaries under its own switch.

### Join and delivery

1. Associate a witnessed edit with the current actor, session generation,
   authorized index and physical root. On Windows, equivalent working-folder
   spellings retain the same session ticket and known live range observations.
   Only the current edit witness can start a proof. A command start and its receipt must share the invocation
   digest, actor, turn and working folder. An intervening hook action by
   this actor invalidates the pending command proof.
2. Prove the reported test maps to one definition in that exact target and
   the cited reference resolves to the edited symbol. The covering view
   provides candidate reference positions. For a dependency-free Cargo
   library in the command directory, the manifest and module declarations
   bind the reported library target and the external test module. Traverse
   the complete namespace along the qualified libtest name. Require one
   built-in test and a direct `crate::` call to a free function reached
   through that library's module tree. An ordinary call argument can
   qualify. Unknown attributes on the inspected body, imports that change
   namespace binding and macro-generated definitions leave the proof
   unavailable. Verify the test declaration shape, callee visibility and
   argument count. Require one byte revision when the declaration and test
   use the same module. Refuse a definition whose boundary lines include
   other syntax, and require the edited range to lie strictly between the
   opening and closing lines of the resolved function.
3. Establish the proof before the command against the current publication
   and live hashes. Match the canonical reply's named scope to the
   authorized index before decoding its covering evidence. At completion
   require a reported rebuild of that package in the command directory
   during the explicit `--lib` invocation. The Windows adapter checks for
   Cargo configuration in the command directory, its ancestors and the
   adapter's effective Cargo home at start and completion. A discovered
   config file, inherited workspace manifest, compiler or runner override
   in the adapter environment, or inaccessible check leaves the link
   unproven. The ordinary invocation receipt remains available. The receipt
   records a typed package and directory digest from the qualified build
   prelude. Cached
   executables and commands with multiple possible build units leave the
   target's source binding unavailable. Match only attributable failed
   target/name pairs from the same invocation, and require the package
   in a qualified rerun footer to match the selection. Before rendering,
   recheck the publication and absence dependencies. Reopen the edited
   file, test, manifest and module declarations to verify their hashes,
   identities and change timestamps. A passing recheck establishes that the
   evidence matches the observed file state. A rewrite can pass if the file
   identity, bytes and timestamps still match. On Windows, `ChangeTime`
   can stay the same across a rewrite. When more than one failure matches,
   select the first whose witnesses have not all been seen and whose fact
   was not already admitted. Decline when no candidate qualifies or work
   exceeds a bound or misses the delivery deadline.

The initial reader accepts qualified Cargo/libtest library failures from
the rebuilt target.
Receipt readers project positive target/name pairs to the join. The
source proof currently covers a conventional Rust library with a
covering link to an out-of-line test module.

Each hook event has a bounded reason in the rotating owner-private
`failure-link-trace.jsonl` file. Rows use `unsupported`, `no_candidate`,
`proof_failed`, `duplicate`, `late`, `budget` or `rendered`. A rendered
row carries the invocation digest, index, publication and typed locations
needed to audit the fact. The trace carries no command, source lines or
rendered text. Quiet failures leave the ordinary hook path available.

## Shared Bearing activation

Hook adapters project positive developer requests into a closed intent catalog.
The event carries typed path, symbol, version and identifier selectors. Quoted
operands cannot supply action words. A same-clause negation or a credential
marker suppresses recognition. Path selectors come from the operands of direct
requests such as a review or a read. Cases choose intent and operand kinds
through the shared projection and apply their own evidence requirements.

Path recognition includes a fixed list of conventional filenames, including
names without extensions. The evaluation-literal ratchet tracks conventional
names shared with the replay book by source file and exact occurrence count.

The CLI hook adapter projects tool replies into Core's neutral observations.
The service keeps a bounded, in-memory sample of session evidence candidates
scoped to the actor and working root. Claude Code Read, numbered Grep and
source-qualified AIRK CLI search and read ranges must agree with the live lines.
Indexed ranges also require a matching source-byte digest. The returned revision
identifies the live file bytes. The reported index publication remains intake
metadata. MCP code locations from `find_code` and `related_code`, Glob,
filename-only Grep and direct prompt paths select files for a fresh working-tree
read. The source kind records whether earlier lines were observed. The adapter
charges the case's scan budget for every dependency recheck and rechecks the
root before supplying a range. Cases that need to establish absence still
require complete searches.
