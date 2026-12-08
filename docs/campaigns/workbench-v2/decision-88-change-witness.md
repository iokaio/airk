# Decision 88 proposal: record file changes made during a Workbench turn

Status: approved by the coordinator and implemented, 7 December 2026.
[Decision 88](decisions.md) records the user's decision, the coordinator's
contract decisions and the before-hash ruling. The sections below are the
reviewed proposal. Where the approved build differs, this list governs:

- **Baseline.** Stat-only (size and modification time). Only files modified
  within 2 s of the baseline start are hashed before launch. A background
  pass at low OS priority, holding a 48 MiB optional-compute reservation
  from the service resource owner, hashes the rest and accepts a hash only
  while the file keeps its baseline stat. The index never supplies a before
  hash. A withheld before hash carries `before_unavailable`
  (`changed_before_hashed`, `budget` or `unreadable`).
- **Privacy.** Files the indexer excludes as secrets are never read or hashed; they keep only path and
  change kind (`sensitive: true`). Ignored build and dependency folders and
  permanent-policy exclusions produce no rows and are counted as `ignored`.
- **Routing.** `airk-ingest` is only a dev-dependency of `airk-service`, so
  the service reaches the witness through the kernel re-export
  `airk_kernel::change_witness`. No dependency edge changed.
- **Path spelling.** A removal is reported only when the exact spelling is
  absent from its directory listing, so a case-only rename on Windows or
  macOS is a removal plus an addition.
- **Review fixes (Grok, `d0fdcb142`).** A file replaced by a link, junction or
  directory, or under a folder replaced by a link, is a removal. Closing during
  the baseline walk records `settlement_missing` and installs no hasher. The
  hasher asks the resource owner's preset admission before each file.
- **Settlement missing.** The service records `settlement_missing` when the
  registration closes without a drain signal. The host sends
  `TreeDrained { confirmed: true }` only after a confirmed drain.

## What the user decided

1.9 fixes the known issue "Workbench does not record agent file edits"
([known issues](../../history/campaigns/arbiter/knownissues.md)) with layer 1 only. Layer 1 is
a host observation of the turn's write folder, and it works the same way
for every agent. Layer 2, which attributes changes from each agent's own
stream, comes later.

## Design summary

The service compares two snapshots of the turn's write folder. It takes the
first, the baseline, after the turn registers and before the agent receives
input. It takes the second, the settlement, after the agent's whole process
tree has drained. The diff becomes trail rows, one per changed file. Each
row is labelled "Changed during this turn" and is never attributed to the
agent. A coverage row states that only the write folder was observed and
whether the comparison is complete. AIRK never runs `git`.

## 1. Where the hook lives

Split plan U27 limits `airkctl` to `airk-core`, `airk-process` and
`airk-ipc`, so the host cannot call the indexer. The service already
depends on `airk-ingest`, and it already resolves the write folder at
registration: `RegisterTurn` canonicalizes `admitted.working_directory` and
`recording_owner` decides whether that folder lies inside the recording
index (`crates/airk-service/src/service_runtime/recording.rs`). The witness
therefore has these owners:

| Part | Owner | Change |
| --- | --- | --- |
| Walk, ignore rules, containment, hashing, line counts, diff | `airk-ingest`, new module `change_witness.rs` | New public API. It reuses the indexer's private `discovery_selected_with_controls` walk and `source_read::read`. No new crate. |
| Baseline and settlement lifecycle, budgets, row drafting | `airk-service` `workbench_records::binding`, new submodule `workspace_changes.rs` | A per-turn hook on the existing `TurnBinding` registration. It holds the baseline in memory and drafts rows through the existing trail append. |
| When to take each snapshot | `airkctl` workbench host | Sends one request after `TurnRegistered` and before vendor launch. Queues one activity after `poll_drain` confirms that the outer job, retained leaf and coordinator have all drained. |
| Row format and validation | `airk-core` `workbench_records::trail` | New payload version `/6` (section 3). |

Generic indexing, worker and MCP paths get no feature branch. The only
ingest change is a subtree selector for the existing discovery walk, which
today supports exact-file selection only.

## 2. Indexer API reused

The witness uses the same rules as indexing, so the two never disagree
about what counts as a file:

- **Walk.** `discovery_selected_with_controls`, rooted at the source root
  that contains the write folder. A new `Selection::Subtree` variant keeps
  the write folder's ancestors (so `.gitignore` and `.airkignore` controls
  above it still apply) and its descendants. The walk keeps
  `follow_links(false)`, the source-root admission
  (`source_scope::require_source_root`), the hard exclusions in `excluded`
  (`.git`, `.airk`, `node_modules`, `target`, `.venv`, `__pycache__`,
  credential folders and key files), the credential defaults, and the
  index's permanent `SourcePolicy`, which the service already passes to
  `scan_payloads_with_execution_source_policy`.
- **Reads.** `source_read::read`, the no-follow, root-contained reader with
  before and after metadata checks. A symbolic link or junction is never
  followed out of the root. Both are counted in coverage as
  `links_not_followed` and produce no row.
- **Change detection.** The indexer decides change by content hash. File
  metadata never proves freshness (`inventory.rs`). The published index has
  no modification time, and its stored hash describes the last
  publication, not the moment the turn started. The baseline therefore
  hashes every file it covers and keeps size, modification time and
  SHA-256 in service memory for the turn. Nothing is persisted.
- **Settlement.** A file whose size or modification time changed is hashed
  again. A file whose metadata is unchanged is still hashed if its
  modification time is no more than 2 seconds before the baseline began,
  or falls anywhere in the turn window. This catches edits on FAT, exFAT,
  network shares and Windows drives mounted in WSL, whose timestamps have
  1–2 second resolution. Any other file reuses its baseline hash.
- **Paths.** Rows use the indexer's exact walk spelling: slash-separated and
  relative to the source root, with no case folding. A case-only or
  Unicode-only rename on a case-insensitive or normalizing volume appears
  as a removal plus an addition. This matches the indexer's artifact keys.
  A platform name profile (`native_name_boundary`: Windows insensitive,
  Apple local insensitive with NFC/NFD equivalence, Linux exact) identifies
  equivalent spellings, so that one file is never reported as both
  unchanged and added. Tests inject the profile.

Line counts come from a sequence of 64-bit hashes, one per line, kept for
each UTF-8 text file without NUL bytes, up to 1 MiB per file. Settlement
runs a bounded Myers diff over the two sequences. Binary files, files over
the limit and diffs that exceed the budget have null line counts. No file
content is kept after hashing.

## 3. Trail row shape and format impact

`file_action { edit, source }` cannot hold this observation. Its locator
has one content hash and no change kind, so it cannot distinguish an
addition, a removal or a before and after hash, and it cannot hold line
counts. Its locator must also name a publication that contains those bytes,
and the edited bytes are not published. A client-hook `file_action` also
has different meaning. The proposal adds payload version
`airk.workbench.trail-event/6` with two observations. Its status is
`observed`, its witness is `workbench_host` with a null client, and it
belongs to the turn's recording session and turn:

```json
{"kind":"workspace_change","source_root_id":"src_…","path":"crates/foo/src/lib.rs",
 "change":"modified","before_sha256":"…","after_sha256":"…",
 "lines":{"added":12,"removed":3}}
```

- `change` is `added`, `modified` or `removed`. A rename is a removal plus
  an addition.
- `before_sha256` is null only for `added`. `after_sha256` is null only for
  `removed`. `lines` is nullable and is null for binary, oversized or
  unbudgeted files.

```json
{"kind":"workspace_change_coverage","source_root_id":"src_…","write_folder":"crates/foo",
 "observed":"write_folder_only","complete":false,
 "limits":["time"],
 "window":{"baseline_started_ms":…,"settled_ms":…},
 "counts":{"added":3,"modified":5,"removed":1,"listed":9,"unlisted":0,
           "compared":4210,"unreadable":0,"links_not_followed":1}}
```

- `observed` is fixed to `write_folder_only`.
- `limits` names every reason coverage is not complete. The values are
  `time`, `files`, `bytes`, `rows`, `unreadable`, `drain_unconfirmed`,
  `baseline_unavailable`, `settlement_missing` and
  `write_folder_outside_project`.
- `complete` is true only when `limits` is empty. Readers present
  incomplete coverage as "Partial: some changes may be missing" and never
  present the listed rows as the whole set.
- When the write folder lies outside the project (decision 63), the
  service walks nothing. It writes no file rows, only this coverage row
  with `write_folder_outside_project`, so no path is recorded.

The trail `publication` field is the recording index's publication pinned
at turn start. It records context, not the edited bytes. Without one, the
existing `revision_unavailable` gap applies.

**Redaction and capture.** Rows contain no file content and no text.
Outline and full text capture store the same rows, because the trail
contract already allows root-relative locations in outline. The walk's
credential exclusions keep secret files out of the rows. A file or subtree
grant discloses only the rows whose paths lie inside the grant, using the
same path test the trail reader applies to locators.

**Persisted format.** This adds a trail payload version, as decision 81
did with `/5`. The store's row format, digest domain and `airk-state/1`
layout stay the same. Versions `/1`–`/5` keep their bytes. A new retained
fixture pins the `/6` bytes and their digest.

**I2 and I3.** The canonical trail read (`reads.rs` `EventKind` and the
projected `TrailEvent`) adds `workspace_change` and
`workspace_change_coverage`, so the generated `workbench_reads`, I2 and I3
schemas gain these variants through the existing generation pilot. Older
clients refuse unknown kinds, and no installed base exists. The private
host-to-service recording wire (`airk-ipc` `workbench_recording`) gains a
`WorkspaceBaseline { binding }` request with a
`WorkspaceBaselineTaken { complete }` reply, and a
`HostActivity::TreeDrained { confirmed }` activity. That channel ships
with both ends in the same release.

**Record transfer v3 (decision 82).** Transfer currently carries only
`/1` trail events. Its `/2`–`/5` rows are local and excluded. To meet the
"every surface, including transfer" requirement, `/6` becomes a portable
trail source schema. The payload keeps the ordered transfer fields, and
`source_root_id` becomes the portable `root_scope`. Activity records may
then keep witness references to change rows.

## 4. Budgets

| Phase | Files | Bytes hashed | Time | When the limit is reached |
| --- | --- | --- | --- | --- |
| Baseline, before vendor launch | 20,000 | 256 MiB | 3 s | Launch proceeds. Coverage records the limit. Files outside the baseline cannot be classified, so they are counted as `unlisted`. |
| Settlement, after drain | 20,000 | 256 MiB | 10 s | Coverage records the limit. Rows for compared files stay. |
| Line counts | 1 MiB per file, 2,000,000 line hashes per turn | — | Myers edit distance of at most 10,000 per file | `lines` is null. |
| Rows | 500 file rows per turn | Existing 64 KiB per event | — | The coverage row counts the rest as `unlisted`, by kind. |

The host waits up to 3.5 s for the baseline reply. A missing or refused
baseline never blocks the turn. It produces coverage with
`baseline_unavailable` and no file rows. If the host closes the
registration without sending `TreeDrained`, for example because Stop is
unconfirmed or the host was lost, the service writes coverage with
`settlement_missing`. A `TreeDrained { confirmed: false }` settles but adds
`drain_unconfirmed`. Read-only and Help turns have no write folder and no
witness. Children share the parent's write folder. The parent's settlement
waits for their drain, so they are covered by one witness.

**Concurrent edits.** Any change made in the window by the user, an editor,
a formatter or a build appears with the same label, "Changed during this
turn". The row's witness is the host with a null client, so it attributes
nothing to the agent.

## 5. Surfaces

All surfaces use the one canonical trail read. The CLI (`airk workbench
trail` and the console Trail view), MCP `trail_query`, Admin, the web
Workbench (`packages/ui` `turnActivity.ts`), VS Code, and record export and
import show the rows. Each shows the label "Changed during this turn", the
change kind, the path, both short hashes and the line counts, followed by
the coverage sentence: "Only the write folder was observed." Coverage that
is not complete reads "Partial: some changes may be missing", followed by
the reasons. Help explains the witness and its limits.

## 6. Tests

Each test's expected values come from the fixture, not from the code under
test.

| Test | Owner | Expectation |
| --- | --- | --- |
| Added, modified, removed and renamed file | ingest `change_witness` unit and service binding | Exact rows: a rename gives a removal and an addition, with the hashes of the fixture bytes and the line counts written in the fixture |
| Ignored folder | ingest | Writes under `target/`, `node_modules/` and a `.gitignore`d folder produce no row |
| Same-size edit within one second | ingest, with an injected clock and `set_modified` back to the baseline time | The file is reported as `modified` |
| Symlink or junction pointing outside the root | ingest (Unix symlink, Windows junction) | No row for the outside target. Its edit is not observed. `links_not_followed` is 1 |
| Budget exhaustion | ingest, with injected limits | `complete` is false, `limits` names the limit, and `unlisted` is counted |
| Concurrent user edit | service binding | A file the test changes outside the agent appears as `changed during this turn`, with the host witness and a null client |
| Case and Unicode paths | ingest, with an injected name profile | A case-only rename gives a removal and an addition. NFC and NFD spellings are not double counted under the Apple profile. Linux treats `A.rs` and `a.rs` as distinct files |
| Row format | core trail | `/6` round trip, refusal of unknown fields, digest against the retained fixture, and validation of null-hash rules |
| Lifecycle | airkctl host recording fixture | Baseline before launch, `TreeDrained` after drain, `settlement_missing` on close without drain |
| Agent-turn harness | existing agent-turn fixture | One edit made by a scripted agent appears through the canonical read |
| Transfer | core transfer | A `/6` row exports and imports under v3 with the retained fixture |
| Surfaces | Admin, shared UI, VS Code and Help suites, MCP parity | Same rows and coverage text everywhere |

## Contract points for the coordinator

1. **Snapshot owner.** The service owns the snapshots through `airk-ingest`,
   and the host only signals when to take them. This keeps U27 intact.
   *Recommendation: approve.*
2. **New trail payload `/6`.** Reusing `file_action` cannot hold before and
   after hashes, change kind or line counts, and would misuse the
   publication locator. *Recommendation: approve `/6` with a retained
   fixture.*
3. **Path base.** The brief says "relative to the write root". The proposal
   stores the path relative to the source root that contains the write
   folder, and puts the write folder's own relative path on the coverage
   row. That works with the existing `ReadPath` filter, grant disclosure
   and portable `root_scope`. Surfaces display paths relative to the write
   folder. The two are identical when the write folder is the project
   root. *Recommendation: source-root-relative storage with
   write-folder-relative display.*
4. **Transfer.** Accept `/6` as a portable trail source inside
   `airk.workbench.transfer/3`, which has no released reader, rather than
   introducing `/4`. *Recommendation: extend v3, with a retained fixture
   proving that v1 and v3 bundles without change rows keep their bytes.*
5. **Pre-launch wait.** The agent launch waits for the baseline, at most
   3 s. *Recommendation: approve. A shorter cap makes coverage incomplete
   more often on large folders.*
6. **Write folder outside the project.** Write a coverage row only, with no
   walk. *Recommendation: approve, consistent with decision 63.*
7. **Private recording wire.** Add one request and one activity to the
   private host-to-service channel without a version bump.
   *Recommendation: approve. Both ends ship in the same release.*
