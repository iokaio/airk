# Agent configuration and retained-edit records

Owner: `airkctl::agents::config`. The invoking user's CLI owns configuration
writes; the service, extension and MCP do not. Existing connect/repair/remove
classification, unrelated-byte preservation, linked-file refusal and the 1 MiB
input/output bounds remain in force.

U110 entries carry only the loopback endpoint URL and the
`X-AIRK-Response-Mode` header. HTTPS entries are recognized by that URL plus
an AIRK server key or a legacy AIRK credential marker; entries still carrying
`Authorization`, `headersHelper`, `http_headers_helper` or
`bearer_token_env_var` are reported as `https_unknown_connection` with a
detail naming U110, and `repair` strips those fields (and an unreferenced
VS Code token input) while keeping every other field. Recognition applies in
both scopes and the stale-credential status precedes every observation. The
hand-reviewed `fixtures/split/agents/config_cases.json` pins these rules for
this module and for the extension's removal-only recognizer
(`packages/vscode/src/airkctl/agents/recognizer.ts`).

The I2 Entry and its Agent, Scope, Class and Transport data live in
`contract::agent_entry`, with their original decode/schema rules. This module
reexports those same types and retains classification, labels, findings and
editing behavior; contract generation has no dependency on these adapters.

Connect returns hook edit outcomes separately from the connection edit. See
the [CLI result contract](../../contract/CONTRACT.md#fixtures) for the refusal
fields in `hooks` (decision 146).

## Retained existing-file publication

The approved [D8 decision](../../../../../docs/split/contracts.md#313-approved-d8-decision-retaining-displaced-agent-configuration)
selects retention of displaced objects. Decisions 171 and 172 of 18 December
2026 make one exception for shared Windows project files, described below.
`io`, `eligibility`, `retention` and its native adapter now consume the Rust
record owner. Existing-file edits use one retained publication; absent-file
creation keeps the original no-clobber behavior. The service never writes
agent files. There is no native restore/discard command or automatic cleanup.

The writer requires native identity,
privacy, durability, all source/read exclusions and actual Git/package
eligibility exclusions at the target location. Unsafe, unsupported or unproven
paths require explicit refusal/manual editing. Existing root privacy helpers,
this repository's ignore rules and relative `.airk` discovery exclusions alone
do not establish those prerequisites for arbitrary target parents or roots
explicitly selected inside an archive. Never modify user ignore files, adopt
an unmarked subtree or treat a same-user directory mode as an indexing fence.

Admission opens/pins the actual parent and checks handle-based privacy and
mutation policy. Windows user-level edits and private project replacements
require an owner-private parent and source. No ACL is changed to qualify them.
Write-capable source and directory handles establish permissions before
reading original bytes. Native
volume, Git/package and retention-root ownership, capacity and pending-state
checks also precede source reads. No-op edits may initialize the private
ownership marker but create no transaction or copy.

Source handles are released after capturing the immutable bounded snapshot;
they do not lease or lock the user's file while an edit is prepared. This is
required for ordinary Windows editor `MoveFileEx(REPLACE_EXISTING)` saves, which
refuse an open destination even with delete sharing. Publication still reopens
the live target and compares its full original identity, bytes and metadata
before staging; pinned parent/archive ownership and displaced-object proof are
unchanged.

Automatic eligibility follows the settings file's directory. A bounded
inspection without redirects checks every ancestor to the filesystem root.
A bare repository or an unreadable or ambiguous Git marker requires manual
editing. Installed Git must agree with the inspection. A conclusive
outside-worktree inspection suffices when Git is absent. A failed or timed-out
Git check refuses the edit. Outside every worktree, package markers do not
block user-level locations resolved by AIRK, including `CLAUDE_CONFIG_DIR`,
`CODEX_HOME` and `COPILOT_HOME`. Package markers in any ancestor of a
project-level settings file outside Git still require manual editing.

AIRK creates `.airk/agent-edits/.gitignore` with `*` for a new private archive
or a validated AIRK archive, inside or outside a worktree. A valid 1.9.0 archive
may gain the file. The file and directory are synced before AIRK writes
source-derived bytes. Foreign, redirected or changed ignore files require
manual editing. In a worktree, AIRK checks the index before archive creation
and proves that Git ignores the archive and tracks none of its files before
writing source-derived bytes. AIRK repeats the proof before staging and
publication. Git commands use bounded local observations and disable
fsmonitor. AIRK strips the inherited variables `GIT_ASKPASS`, `GIT_EDITOR`,
`GIT_SEQUENCE_EDITOR`, `GIT_PAGER`, `GIT_TERMINAL_PROMPT`, `GIT_AUTHOR_NAME`,
`GIT_AUTHOR_EMAIL`, `GIT_AUTHOR_DATE`, `GIT_COMMITTER_NAME`,
`GIT_COMMITTER_EMAIL` and `GIT_COMMITTER_DATE` from Git's environment.
Any other inherited `GIT_` variable refuses the edit and the message names
the variable without its value. Windows compares variable names without regard
to case.

An npm package must use the independently probed npm 11.12.1 profile and
explicit disjoint literal payload allowlists. Automatic main, browser and bin
entries are included in the proof. Package hooks, bundled dependencies,
workspaces, unmodeled options and wildcard or overlapping allowlists refuse.
Cargo, Python, Maven and Gradle package markers require manual editing. A
worktree without a recognized package qualifies for ordinary Git staging
protection. Case-insensitive Dockerfile, Containerfile and Compose markers from
the target directory through the worktree root require manual editing in that
case. This proof does not cover forced staging or scripts that archive the
whole working folder. AIRK does not interpret `.dockerignore`.

A successful edit that retains the previous settings reports the full copy
path and the full path of the numbered folder the user can delete when the
earlier settings are no longer needed. A refused or uncertain edit keeps its
existing recovery instructions. No settings contents, hashes or receipt data
are added to the result notice. The count and archive-size refusals give the
full `v1` path, state the 16-copy limit, and instruct the user to leave
`owner.json` when deleting numbered folders. A free-space refusal identifies
the lack of space. Deleting an individual recovery file does not free a
transaction slot.

Definitive protected-parent, private-metadata, recovery space or capacity,
volume-durability and Git/package eligibility failures before configuration
publication report `recovery_copy_unavailable`. Active locks, stale targets,
unsupported scopes, retained transactions awaiting review, unreadable or
changed retained metadata, marker corruption, unknown prior objects, target
validation and generic refusals keep their existing classifications.

On Windows, displayed copy, folder and archive paths use ordinary drive or
UNC syntax when the ordinary spelling preserves the name and fits the Win32
path limit. Long paths and names that Win32 would reinterpret keep their
extended syntax. These are display paths. The writer uses the original
pinned native paths.

Tests exercise this admission in an exact child test with a private Git
home and no inherited Git controls. The fixture redirects HOME and XDG
configuration before starting Git or the CLI. The parent process keeps its
environment and the production refusal applies in the child.

The native adapter admits local NTFS, Linux ext-family and macOS APFS profiles
and requires successful directory flush. Only the observed Windows API profile
has preparation measurements here; Unix remains separately uncompiled and
unqualified until its platform checks. Unrecognized volumes refuse. NTFS
alternate streams currently require manual editing rather than silently
bypassing source/retained byte accounting.

The displaced-object writer syncs prepared data and its receipt, records start,
attempts publication once, observes every role even on failure, and syncs data,
directories and the final observation. Windows uses zero ReplaceFile flags;
Unix uses descriptor-relative exchange/swap. Never fall back to overwrite
rename/copy-delete. Receipt updates use the owned private receipt object;
interrupted/incomplete metadata is manual evidence, never replay. Name binding
is checked before publication and before acknowledging success. Directory
flush API success is not claimed power-loss qualification.

Known early changes refuse before publication. Late in-place/editor changes
retain the actual displaced object and return a published-conflict result;
deletion remains absence. Typed local errors distinguish refusal, retained
conflict and uncertain outcome. Connect checks admission before reading the
live endpoint URL; under U110 it enrolls no connection, so its errors name
none. Existing repair/remove action shapes keep complete error strings and
partial outcomes.

## Shared Windows project files

The Windows project writer covers Claude Code `.mcp.json`, Codex
`.codex/config.toml` and GitHub Copilot `.vscode/mcp.json`. Connect installs
hooks only at user level. Project repair and removal use the same file writer.
Absent files keep their no-clobber creation path.

When the existing parent or file is shared, AIRK checks ownership and access
masks on open handles. Ordinary inherited Modify and read grants, including
unresolved SIDs, are allowed. Foreign ACL control, ownership control and
directory child-deletion authority refuse the edit. The parent and target
must belong to the invoking user. System-owned ancestors are permitted.
AIRK checks each pinned ancestor binding with a relative NTFS open and
refuses reparse points, aliases, extra data streams and unsupported volumes.
A shared, user-owned `.airk` may contain other state. Its `agent-edits`
subtree must still be private and pass the existing marker and exclusion
checks. AIRK supplies a protected owner-only DACL at creation for new
project archive directories, the backup and its receipt.

After preparing the edit, AIRK opens the reviewed basename relative to the
pinned parent with no read, write or delete sharing. It checks the file ID,
original bytes, owner, DACL and name binding again. A busy or changed target
refuses the write. While holding the exclusive handle AIRK creates a fresh
transaction under the same locked `v1` archive with the same capacity limits,
Git checks and ingest exclusions. It writes the original bytes to `before`,
flushes the copy, pending receipt and directories, rereads the copy and
rechecks the target. AIRK writes and sets the length through the same live
handle, flushes and verifies the byte result, file ID, permissions and
bindings, then flushes and checks the completed receipt. It never replaces
the live object or edits its ACL on this path.

This transaction contains only `before` and `receipt.json`. Its separate
compact JSON schema `airk.agent-config-locked-copy/1` binds the root marker,
transaction ID, target basename, operation, original snapshot, distinct
backup identity, proposed snapshot on the original ID and a completion
flag. The existing byte and receipt limits apply. Admission verifies the
completed record and the private copy against the recorded ID, size and
digest. Missing, damaged or incomplete records block further edits.
A failed write or completion reports an unknown outcome and the recovery
path. A crash can leave a partial file. Inspect both files, restore manually
if needed and discard the numbered folder only after review. AIRK never
replays a pending transaction. Flush verification is local API evidence,
without power-loss qualification.

## Versioned private bytes

The reserved layout is
`<target parent>/.airk/agent-edits/v1/<transaction-id>/`. A marker at the owned
`v1` root uses schema `airk.agent-config-edit-root/1`, the current owner, root
directory identity and target parent identity. Its fixed name is `owner.json`.
Never alter an existing `.airk` owner, permissions or unrelated contents.

The displaced-object transaction owns only fixed names: `receipt.json`, `prepared`, and on
Windows `before`. Receipt schema `airk.agent-config-edit/1` binds the transaction
ID, owner, root/parent identities, exact target basename, operation, original
and prepared object identities/lengths/SHA-256, primitive, state, sequence and
optional post-publication observations. No record accepts a restore/delete
path. Every struct and tagged variant rejects unknown fields; required fields,
canonical hex, duplicate fields, unsupported schema/enum values, mismatched
platforms, different volumes and unsafe basenames refuse. Records use compact
UTF-8 JSON in Rust declaration order, without whitespace or trailing newline.
Both marker and receipt input/encoding bounds are 64 KiB. Independent fixtures
pin exact bytes; changing them requires a recorded format decision.

Native identities are tagged `unix` (`device`, `inode`, unsigned 64-bit values)
or `windows` (`volume_serial`, unsigned 64-bit value, and `file_id`, 128 bits in
canonical lowercase byte-order hex). Windows file IDs represent native
`FILE_ID_128.Identifier` bytes in their returned order, not a path or digest.
Owners are a Unix unsigned 32-bit UID or canonical Windows SID. Identity
allocation and OS qualification are future consumers, not validation claims.

Original/prepared snapshots are distinct regular-file object identities on
the root volume, each at most 1 MiB, with complete SHA-256. Post-observations
are `absent`, `complete` with a bounded snapshot, or `incomplete` with optional
identity/length, bounded observed-byte count and an explicit reason:
`oversized`, `changing`, or `unreadable`. Incomplete observations cannot carry
a complete hash. Oversized observations retain the actual observed length;
an open writer may exceed admission limits and its object must remain intact.
The optional unsigned 32-bit native error preserves a Win32 error or positive
Unix errno, interpreted using the recorded primitive. Error codes alone never
establish publication or lack of effects.

## Displaced-object states and reconciliation

- `prepared`, sequence 0: no post-observations; the future writer must sync
  proposal bytes and this receipt before advancing.
- `publication_started`, sequence 1: no post-observations; persist/sync this
  state before a single native publication attempt.
- `published_retained`, sequence at least 2: target matches prepared snapshot
  and displaced object matches reviewed original at this observation.
- `conflict_retained`, sequence at least 2: target matches prepared snapshot,
  while an identified displaced object differs or is incompletely observed.
  Proposed bytes may already be published; never claim nothing was written.
- `outcome_unknown`, sequence at least 2: required post-observations record
  uncertainty without inferring success, rollback or replay.
- `refused_retained`, sequence at least 2: staged proposal remains, target is
  not the prepared object and Windows has no retained `before` object. These
  are necessary consistency checks; the native owner must still prove refusal.

Windows records `replace_file`, with the displaced object at `before`; Unix
records `rename_exchange` (Linux) or `rename_swap` (macOS), with the displaced
object at `prepared` and no `before` artifact. Publication observations use
these fixed roles. Receipt successors preserve every immutable lineage field
and increment sequence exactly once. Prepared can advance only to started;
started/unknown can advance to an observed state. Published/conflict/refused
can later record conflict/uncertainty, accommodating open-writer changes.
No successor returns to publication admission or authorizes another attempt.

Recovery first validates the entire marker/receipt and exact caller-observed
owner, root, parent, transaction and basename binding. A valid record is still
only evidence: separately reopen/revalidate the live objects. Missing, foreign,
changed or incomplete artifacts never authorize an inferred restore, replay
or deletion. This step adds no recovery filesystem actions. Human review and
explicit OS-level discard remain the only approved restoration/discard workflow;
there is no automatic restore, retention expiry, sweep or uninstall cleanup.

## Admission

Unix disk availability widens both native `statvfs` fields to `u128`, checks the
product, then requires an exact `u64` result. Overflow still refuses admission;
native field-width differences do not change any reservation or disk budget.

Under the owner-marker admission lock, count pending reservations with undiscarded
transactions. Refuse a seventeenth transaction. Reserve 2 MiB plus 128 KiB
metadata headroom, require that much observed available space and refuse if
observed contents plus existing reservations plus this reservation exceeds
64 MiB. Overflow refuses. These are admission checks, not a hard disk cap
against external writers. No eviction, truncation or automatic cleanup is
permitted. The pure contract predicate creates no files or locks.

## Evidence and remaining gates

`fixtures/split/agents/config_edits/` contains independently specified Unix
and Windows markers, all six states, native 1177 uncertainty, macOS swap,
retained open-writer growth, deletion refusal, transition, changed-binding,
malformed and count/byte/disk-bound cases. Tests compare exact encoding and
strict validation; they exercise no OS publication and qualify no platform.
The original five `late_config_publication_*` failed diagnostic receipts remain
historical evidence of canonical-path loss. Their approved Option A expectation
change is a distinct test step: the same after-staging interleavings now require
the exact proposal at the target and exact displaced user edit in its original
private typed transaction, with owner/root/parent/native-object identity and
snapshot hashes checked. Deletion and absent-file no-clobber still refuse;
no-op publication retains the exact original object. Isolated fixtures satisfy
the actual private/Git/package admission policy. This never relabels the
original canonical-path failures or establishes unrun platform qualification.

T0 selector, for the primary Cargo owner:

```console
cargo nextest run --profile ci -p airkctl --lib --locked --timings -E 'test(config_shared_windows_) | test(retained_edit_) | test(config_retained_) | test(late_config_publication_)'
```

Run scoped Clippy before the test batch. Actual retained-object identity,
native failure phases, durable interruption, concurrent/open-writer behavior,
privacy, direct/root/auxiliary ingestion, public reads, Git/package eligibility
and caller conflict/unknown presentation require their identified native,
transport and platform evidence. Scoped tests do not establish a release.

## Final-plan D04 manual recovery decision (15 November 2026)

Decisions 171 and 172 supersede the private-parent and displaced-object
requirements for [shared Windows project files](#shared-windows-project-files).
All other retained edits still require the complete displaced file and
recovery path, including unrelated secrets and concurrent edits, to satisfy
every existing retention fence. U110's token-free fields do not establish
eligibility. AIRK leaves existing ACLs unchanged.

Core `agent_manual` owns the inert `AgentManualEntry` projection: `client`,
`scope`, exact `file`, `format` (`json` or `toml`) and complete `text`. The CLI
resolves its selected file and renders from the checked live loopback endpoint.
`agents manual --client <claude|codex|vscode> --project <folder> [--user]`
reads no configuration contents and creates no target/recovery artifacts. Text
is an entry to merge, never permission to replace unrelated configuration.
A port change needs freshly rendered text. Rust's I2/I3 schemas and semantic
cases carry this same data to both clients; TypeScript builds no configuration.

Connect success includes `manual`. Writer failures retain the native exit code
and complete detail, with typed `AgentConfigRefusal` in `ErrorLine.native`:
`reason`, `detail`, `file`, `manual` (null only if the live endpoint is
unavailable). Reasons distinguish `automatic_policy`, `conflict_retained` and
`outcome_unknown`; consumers never parse the English prefix. A policy refusal
cannot imply that the current target changed; conflict/unknown never authorizes
an automatic retry or manual replacement before retained artifacts are reviewed.

The real session-command removal regression uses the same test-only `Editable`
private Git/npm fixture as retained-writer regressions and compares the complete
canonical action/error/blocker result. The fixture is shared crate-locally only
under `cfg(test)`; production eligibility, ownership and recovery checks remain
the actual writer's checks, with refusal coverage retained separately.


## Codex tool timeout (final plan 12.4, step L2, 22 November 2026)

Codex cuts a tool call off after 60 s by default (`tool_timeout_sec`). A
connected Codex table carries `tool_timeout_sec = 125` after its `url`
(Answer's 600 s plus 5 s for delivery, `CODEX_TOOL_TIMEOUT_SEC`). Repair sets
it when the entry has none or a smaller value, and keeps a larger one the user
chose. `agents repair` also selects an otherwise healthy (`Class::Ok`) Codex
entry whose timeout is missing or below 125 (`codex_timeout_short`), edits only
that field, and reports `"toolTimeoutSec": 125` on its action; entries that are
healthy and already at 125 or more see no edit attempt. The shared
`fixtures/split/agents/config_cases.json` connect and repair expectations
include it; recognition and removal are unchanged.

## Compatibility rows kept by local trust plan B (23 November 2026, change-log entry 68)

| Duty | Surviving owner | Test |
|---|---|---|
| Recognise a pre-U110 entry carrying `Authorization: Bearer …`, `headersHelper`, `http_headers_helper` or `bearer_token_env_var` (including the retired `airk agents credential` and `airk runtime http-credential` helper forms) as `https_unknown_connection`, and let `repair` strip those fields | this module (`recognize`, `classify`, `edit`) | `agents::config::tests` (the config cases fixture) |
| The same recognition in the extension's removal-only sweep | `packages/vscode/src/airkctl/agents/recognizer.ts` | `packages/vscode` `airkctlAgents` tests |
| A pre-U110 VS Code entry whose `Bearer ${input:airkToken_<id>}` runs `airk.httpCredential` | `packages/vscode/src/airkctl/agents/index.ts` `inputCredential`: validates the old input and answers the fixed placeholder `airk-local-session`; nothing is read or issued and the endpoint strips the header | `airkctlAgents.test.ts` "credential input and the endpoint URL are strict" |

`airk agents credential`, `info`, `verify`, `revoke`, `launch` and
`default`, and `agents list --connection-id`, are removed; an old helper
command that still names them fails, and `agents repair` (or the extension's
Reconnect) rewrites the entry to the URL-only form.

## Plain-HTTP endpoints (23 November 2026, local trust plan C, change-log entry 71)

- `connect` and `repair` write only `http://127.0.0.1:<port>/mcp`
  (`recognize::current_url`); `admin url` prints an `http://` launch URL.
- `recognize::http_url` accepts that form and the `https://127.0.0.1:<port>/mcp`
  form an HTTPS build wrote (`recognize::legacy_url`). A legacy entry is still
  AIRK's by the same key/marker rules and is always `https_endpoint_mismatch`
  (after stale credential fields, which still come first), whatever the live
  endpoint is; `repair` rewrites it to the live endpoint. The class and
  transport wire names (`https_*`, `"https"`) are unchanged identifiers.
- `HttpsTrustMissing` (`https_trust_missing`) and the `trust_installed`
  observation are removed; there is no trust to observe. The I2 schema and
  TypeScript are regenerated.

| Compatibility row | Owner | Test |
|---|---|---|
| Recognise an `https://127.0.0.1:<port>/mcp` entry as a legacy AIRK entry, classify it `https_endpoint_mismatch` and let `repair` rewrite it to the current `http://` endpoint | `recognize`, `classify`, `edit` | `agents::config::tests` (config cases "an https entry from an HTTPS build …"), `airk-cli` `tools` `airkctl_agents_connect_list_repair_remove_on_a_live_service` |

## Personal activity skill ownership and rollback

The invoking-user client owns these writes under decision 55. The service
can relay a project browser request to its registered helper. The helper
accepts only a supported agent, a shipped activity ID, an operation and the
revision it showed. It resolves the documented personal home again. Explicit
native restore is also available. The MCP configuration editor continues to
own its separate recovery format.

Inventory enumerates release activities, their local Help topic and reader
agents, physical target, release, status and reviewed revision. The revision
binds the path, nearest existing directory identity, current ownership
receipt, published bytes and release template. A skill ID selects one
`SKILL.md`. Pre-existing directories, user edits, file aliases, redirections
and unexpected directory entries refuse mutation.

Private AIRK state holds `agent-skill-receipts-v1/<target-sha256>/`.
A writer locks `writer.lock` and re-observes the revision. Immutable sequential
`receipt-NNNN.json` files have schema `airk.agent-skill-receipt/1`, sequence,
absolute target, native directory ID, random transaction ID, nullable previous
and installed images, and nullable retained removal name. Each image records
its native file ID, SHA-256, release and exact UTF-8 bytes. AIRK flushes and
publishes the receipt before changing the live entry. The next read verifies
the actual directory and image. A matching name or digest alone grants no
ownership.

Fresh installs publish a complete private directory without replacing an
entry. Updates use the native retained exchange and validate both resulting
images. Removal moves only the verified stub to its unique retained name.
Restore publishes the recorded previous bytes under the same checks. Where
publication cannot establish the resulting identities, the operation reports
the uncertainty and preserves the transaction. Rollback never recursively
deletes a profile directory. User instructions, other agents' configuration
and other vendors' skills are outside this operation.

After an exchange, subsequent review also verifies the retained predecessor. If a concurrent edit displaced a different object, the writer moves the candidate aside, verifies its identity, and returns the user's object only to an empty live name. A second conflicting write prevents replacement and leaves the objects in the named transaction for inspection. A stale revision or unavailable action is refused before creating profile or receipt entries. The physical-home journal serializes changes from all consuming agents.

Every skill mutation refusal carries the Rust-owned `SkillFailure` with a stable code, diagnostic detail, an uncertainty flag and an array of recovery locations. A stale revision, unmanaged or modified directory, and an unsafe file each have a distinct code. If publication fails after the durable receipt, preserve the live path, transaction or retained entry and receipt directory and return all three locations with `uncertain=true`. CLI and console JSON put the four fields in `ErrorLine.native`. The native helper and browser return `{skill_error: SkillFailure}`. Editor Management retains the complete native error and command result. A refusal is an operation result and leaves helper availability intact.
