# Hooks: from aid to trail

A proposal. The hook adapters keep running, but they record what an agent did and add nothing to its context. The record is the **trail**. Today's behaviour is defined in the [agent assistance contract](../../../../../crates/airk-core/src/agent_assist/CONTRACT.md), cited below by decision number.

## 1. Events captured for each agent CLI

The three clients are the ones with hook adapters today (A4 and A7, amended 28 November). The adapter stays `airkctl hook <client>`, reads at most 1 MiB, always exits 0 and prints nothing.

| Trail event | Claude Code | Codex | Copilot (CLI and VS Code agent) |
| --- | --- | --- | --- |
| Session start | `SessionStart` | `SessionStart` | `sessionStart` |
| Sub-agent start | `SubagentStart` | `SubagentStart` | `subagentStart`; documented as missing for the `general-purpose` sub-agent |
| Prompt | `UserPromptSubmit` | `UserPromptSubmit` | `userPromptSubmitted` |
| Tool start | `PreToolUse` | `PreToolUse` | **None.** Copilot denies the tool call if this hook fails, so AIRK installs none |
| Tool end | `PostToolUse` | `PostToolUse` | `postToolUse`; did not fire inside sub-agents in the probe |
| Compaction | `PreCompact` | `PreCompact` | `preCompact` |
| Session end | `SessionEnd` | `SessionEnd`, 3 second ceiling | `sessionEnd` |
| Turn end | To be probed | To be probed | To be probed |

What each client's tool events can say:

| Kind | Claude Code | Codex | Copilot |
| --- | --- | --- | --- |
| Edit | Path and edited lines | `apply_patch`, paths from the patch header | `apply_patch`, `edit`, `create`, `write`, `str_replace`, `insert` |
| Read | Path, line range and a fingerprint of each returned line | Through the shell, so recorded as a command | `view` |
| Search | Tool and path scope | Through the shell, so recorded as a command | `rg`, `grep`, `glob` |
| Command | Shell command; typed receipts for `cargo test`, `dotnet test` and pytest | Shell command | Shell command |
| Background command | **No hook on completion** (Claude Code 2.1.330, recorded in the [ledger](../../../../history/campaigns/bearing/ledger.md)) | Not probed | Not probed |

**Every trail view and every `trail_query` reply names these gaps for its client.** A person must be able to tell "the agent read nothing" from "this client reports reads as commands".

Two additions need a delivery probe on each client before they are designed, as the 28 November probes did for the existing events: a turn-end event, which marks where the agent's answer stops, and typed receipts outside Claude Code on Windows. Any other agent CLI has no adapter: Workbench can brief it and chat with it, and its trail screen says that nothing is recorded.

## 2. The trail record

One append-only record for each hook event, schema `airk.trail.event/1`. The neutral event `airk.agent.hook/1` already carries most of it.

| Field | Meaning | Source today |
| --- | --- | --- |
| `seq`, `time` | Order within the session, and the service clock | New |
| `session`, `client`, `agent` | Trail session, client family, sub-agent if any | A4, A5 |
| `turn` | Ordinal of the prompt this event follows | New, counted from prompt events |
| `index` | The index that owns the working folder | A6 |
| `kind` | `session_start`, `prompt`, `tool_start`, `tool_end`, `compact`, `turn_end`, `session_end` | A4 |
| `tool` | `read`, `search`, `edit`, `command`, `mcp` or `other`, and the client's tool name | A4; `mcp` is new |
| `paths` | Index-relative paths, at most 32. A path outside the index root is counted and not stored | A4 |
| `ranges` | Line ranges the result showed, with one fingerprint for each range | The A4/A5 observations |
| `edit` | Changed line range and counts of lines added and removed | The A73 amendment to A4 |
| `command` | Class (`test`, `build`, `version_control`, `package`, `other`), program name, exit state, and the typed receipt for a recognized test runner: selection, counts and failing names | A21 |
| `mcp` | Server and tool name. For an AIRK tool, its request identity and the number of citations returned | New |
| `result` | `ok`, `error`, `denied` or `unknown`, and the result's size in bytes | A4 |
| `prompt` | Size in bytes | New |

**Capture levels,** set for each index in `trail.capture`:

| Level | Adds | Default |
| --- | --- | --- |
| `off` | Nothing is stored | |
| `structure` | Every field above. No prompt text, file content, search text, command line or diff | **Yes** |
| `full` | Prompt text, search text, command lines and edit diffs | No. The person turns it on for one index, and it has a shorter retention |

A chat held inside Workbench keeps its own transcript in the Workbench session store, which the person controls separately. The trail does not need `full` capture for that.

## 3. Storage, retention and privacy

| Subject | Proposal |
| --- | --- |
| Where | One SQLite file for each index, in that index's AIRK-owned data root. No external database |
| Owners | Types in `airk-core` (`trail`); persistence in `airk-store`; the service appends; one canonical read handler in `airk-mcp`, which is where the CLI, the UI and MCP all read from |
| Isolation | A trail belongs to one index. A read is admitted through that index's scope, like any other read, and a combined read returns each index's sessions separately |
| Not stored | Sessions in a folder with no live index, and sessions under a silent folder (`airkctl agents silence`). Both are counted in memory for the status view |
| Retention | 30 days, 500 sessions or 256 MiB for each index, whichever comes first, oldest first. `full` records last 7 days |
| Removal | By session, by index or all, from `airkctl trail clear` and the Trail screen. Retiring an index removes its trail. A reinstall starts empty, as the catalog does |
| Reach | Local and owner-private. AIRK sends the trail nowhere. Trail files are AIRK-private state, so indexing never captures them |
| Loopback | `/mcp` takes no token, so any local process can call `trail_query`, as it can read any index today (U110). This is decision 8 |
| Indicator | Each client row in Settings and each chat header shows whether recording is on, off or unsupported |

This changes A5, which keeps only keys, times and fact identifiers on disk. The trail keeps index-relative paths and event structure. That change needs the owner's decision.

## 4. From trail and retrieval to chat context

The person's turn is sent with a **context packet**, schema `airk.workbench.context/1`. Workbench builds it, shows it and sends it as visible text at the start of the turn. Nothing travels through hook output.

| Part | What is selected | Default budget |
| --- | --- | ---: |
| Brief | The task as the person wrote it, the role and the skill to use | 1,000 bytes |
| Pins | The evidence the person pinned: locations, quoted passages, earlier trail sessions | 2,000 bytes |
| Trail digest | For the linked session: files edited (up to 20), the last result of each test command with failing names (up to 16), counts of reads and searches, and the client's capture gaps | 600 bytes |
| Suggested locations | Up to 3 locations, each a path, a line and a one-line reason from index structure | 400 bytes |

**Budgets.** 4,000 bytes for a turn by default and 16,000 at most; 64,000 for a chat. Later turns send only what changed. Whatever does not fit is listed in the panel as not sent and is never cut in the middle. With several indexes, the suggested-location budget is split evenly among them, as combined reads already split theirs. The packet is small on purpose: the earlier additions cost 1.8 to 8.8 KB a session for a saving inside the noise, so the agent pulls anything further through `find_code`, `related_code` and `workbench_context`.

**How suggested locations are chosen.** For each file the trail shows edited, and each name in the person's message, `related_code` returns locations with `basis: fact`. Two trail filters then apply:

- **Drop what the session has already been shown,** when the stored fingerprint still matches the live file. This is Bearing's novelty rule, applied to a list the person can see.
- **Prefer related locations of edited files that the session never opened.** The Bearing pilot found its hazards there: the public test passed while a second affected place was untouched ([Fable's estimate, section 2](../../../../history/campaigns/bearing/analysis/likelihood-fable.md)).

The same list appears in the Check step as "related, not opened". It is a lead from index structure and is labelled so. It does not claim that the change affects those places.

**Provenance.**

- Each item shows its source: index name, revision, path and lines and live state (`current` or `moved`), or the trail session and event numbers.
- The freshness check of A15 runs when the packet is built. A changed location is re-located or dropped, and the drop is counted.
- Each sent turn keeps a "Sent with" line and the complete packet as JSON, with its byte count and SHA-256.
- The packet sits in a fixed, labelled block that says it is evidence and not instruction.
- The trail digest and the suggested locations are built from index structure and trail fields only. No text from a repository file enters them, which preserves the rule that a file cannot plant instructions (A8). Passage text enters only through a pin, where the person chose it, and it is quoted and fenced.

When the agent runs outside Workbench, in its own terminal, nothing is pushed. The agent calls `workbench_context` to read the same packet, and the person sees in the panel that it did.

## 5. Changes to hook behaviour

| Today | Proposed |
| --- | --- |
| The service computes an addition within the event's deadline and may return text | The service appends one record and returns `observed`. `add` is never set |
| Budgets: 6 additions between prompts, 60 a session, 1,600 bytes each | None. Nothing is added |
| The supplied-fact list, kept 24 hours, and the re-add after compaction | Removed |
| Client time limits of 3 to 10 seconds for each event | 2 seconds for every event. Codex must trust the changed entries once, because its trust follows the hook's hash |
| Opt-in `agent-trace.jsonl` | Replaced by the trail |

The adapter stays fail-open: an unreachable service, an unindexed folder or a full store records nothing and never delays or blocks the agent.

## 6. What happens to the Bearing code

| Code | Disposition | Evidence |
| --- | --- | --- |
| The hook adapter and client registration (`crates/airkctl/src/hook*`, `agents/config/hooks.rs`) | **Reused** unchanged as the capture route | Ran on every study session; 35 of 35 live trials |
| Command receipts and the three runner readers (`agent_assist/receipt*`, A21) | **Reused** as trail fields | Landed and reviewed in phases 2 and 4 of the revised plan |
| Read observations and the end-of-file correction | **Reused** for the "already shown" filter | The uncorrected count was wrong on 287 of 433 reads; the fix is landed |
| Folder-to-index resolution and silent folders (A6) | **Reused** | In use by every hook event |
| The dispatcher (`service_runtime/agent_hooks.rs`) and the session record (`agent_assist/session.rs`) | **Rewritten** as the trail writer | Their main job, deciding what to add, ends |
| The 40 prompt-gated cases and their switches | **Removed** | 0 facts in 36 sessions. About 25 failed two cross-vendor reviews. For 12, the contract records that the case's own example may not activate it |
| The prompt detectors, the intent layer and the 50 ms probe | **Removed** | Of 54 plain requests, 14 passed the shared layer. The probe was lost in 3 of 4 identical replays |
| Hook delivery of the map, covering tests and related locations; the hook ranking permit | **Removed** (decision 5). The operations stay as tools | Savings of 6.2 to 8.9 percent, inside the noise; 357 budget refusals in the study |
| The failure link (A73, Rust) and generated-file ownership (A16) | **Frozen.** Candidates for trail annotations shown to the person | Zero false facts in review, and 35 of 35 delivery. Reach is the limit: no counted opening used Cargo |
| The held C# and Python joins (`bearing-hold/joins-746c983d`) and the frozen branches | **Left tagged,** never merged | Narrowed until real commands no longer matched |
| The replay harness, the opening counter and the exposure classifier | **Reused** as trail fixtures and analytics | They produced every count this proposal cites |
| The pilot setup on the live service: three fixture indexes and two switches | **Removed** when the owner closes Bearing | Listed in the ledger's resume state |
| `docs/history/campaigns/bearing/` | **Kept** as a dated record, with one closing ledger entry | |

Deleting the cases needs no migration. Under the owner's 1 December rule, old local state is reset rather than converted.
