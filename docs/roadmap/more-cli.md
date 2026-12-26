# Expanding the AIRK CLI for indexing

**Proposal · 24 December 2026 · Baseline: AIRK 1.10.2, building on 1.10.3 ([F1, F2, F4](../campaigns/1.10.3/plan.md)).**

## 1. Summary and recommendation

**Build first (Set 1):** Proposals 1, 2, and 3 only—paste guard, failure/watch text in `airk index status`, and viewing/removing one exclusion (`3a`). All three are small, low risk, need **no service or wire changes**, add no commands, and revive nothing removed in [AIRK 1.10](../drastically-simplify.md).

**Choose later (Set 2):** Proposals 4–7 (folder wait, short job IDs/`job cancel --in`, all-folder status/omissions/default `--name`, and deeper subfolder sizes). On 24 December 2026 the owner decided against a `--yes` option (see section 4).

### Steps today across the eight indexing tasks

Verified against 1.10.2 (`crates/airkctl/src/cli/manage/`, [CLI reference](../cli-reference.md)), assuming F1, F2, and F4 land in 1.10.3:

- **Add folder:** 1 interactive (`folder add <path> --name <n>`) or 2 scripted (`--preview`, `--apply`), then poll; `--name` required, no `--wait`, text hides `likely_omitted`.
- **See indexed / left out:** `folder list` + N × `index status --in <f>` + Admin; `index status` needs `--in` and drops `omissions`; `folder show` hides exclusions.
- **Exclude / un-exclude:** 1 path per `folder edit <f> --exclude <p>`; no CLI list, remove, batch, replace, or `--wait`.
- **Refresh:** 1 step (`index refresh --in <scope> --wait`); silent while waiting.
- **Follow work:** 3 steps (`job list --in <f>`, copy 64-char ID, `job wait <id>`); no folder wait after adds/edits.
- **Understand failure:** 2–3 steps (`index status --json`/Admin, `job show`, `service logs`); plain `index status` drops failure/watch text ([known issue](../releases/known-issues.md#plain-airk-index-status-does-not-say-why-a-refresh-failed)); `job show` is one line.
- **Fix failure:** 3 steps to cancel a user job; Admin needed to un-exclude/replace; no deeper size view.
- **Script / paste:** 2+ steps (`--preview --json`, parse 230-char `request_id`, `--apply <id> [--confirm <n>]`); pasted blocks lose lines into `[y/N]` and `Type "<name>"`.

## 2. All proposals

| Rank | Set | What the user types | What it saves | Effort | Risk |
| --- | --- | --- | --- | --- | --- |
| 1 | 1 | Reviewed commands (paste guard + hints) | Leaves pasted lines for the shell. | Small | Low |
| 2 | 1 | `airk index status --in <scope>` | Failure/watch text without `--json`/Admin. | Small | Low |
| 3 | 1 | `folder show <f>`; `folder edit <f> --remove-exclusion <p\|id>` | Lists exclusions, removes one (`3a`); `3b` after F1. | Small (`3a`)/Med (`3b`) | Low |
| 4 | 2 | `job wait --in <scope>`; `folder add\|edit --wait` | Replaces polling `index status`/`job list` + 64-char IDs. | Medium | Low |
| 5 | 2 | `job show\|wait\|cancel <8+ hex>`, `job cancel --in <f>` | Drops 64-char copy-paste; one-call cancel; richer `job show`. | Small | Low |
| 6 | 2 | `index status [--in] [--omissions]`; `folder add <p> [--name]` | All-folder status, omission text, optional `--name`. | Small | Low |
| 7 | 2 | `folder tree --in <f> [--parent <d>] --sizes [--include-excluded]` | Deeper subfolder sizes under AIRK ignore rules. | Medium | Low |

## 3. Proposal details

All proposals keep `airk.cli/1` JSON and I2 exit codes (`0` ok, `1` refused/failed/timeout, `2` usage, `3` service missing, `4` incompatible, `5` unsupported, `6` outcome unknown, `7` unverified install, `8` internal).

### 1. Paste guard on interactive prompts and shell-safe hints *(Set 1)*

- **Problem:** Pasting a block breaks reviewed commands. `Apply this change? [y/N]` (`folder add`, `folder edit --rename`/`--mcp`/`--storage`, `group create`/`edit`, `mcp connect`/`disconnect`, `skills install`/`update`) and `Type "<name>" to apply this change:` (`ChangeIndexPolicy` on `folder edit --exclude`/`--remove-exclusion`, `folder remove`, `group remove`, `index purge`, `skills remove`) both call `Terminal::line`, reading the next pasted line as the answer, declining the change, and swallowing that command. Also, `manage.rs` formats one `folder remove` hint with `{name:?}` instead of `printed::command`.
- **Syntax:** No new flags. Before `Terminal::line`, `Terminal::agrees` checks for waiting console input without consuming it and refuses if queued.
- **Output:**
  ```text
  # ok
  Apply this change? [y/N] y
  Applied.

  # error (waiting input detected before read; exit 1, review_declined)
  airk: Waiting input on stdin; nothing changed, remaining lines left for your shell.
  Try: airk folder edit ledger --exclude testdata/ --preview
  ```
- **Platform & pasted block:** Windows checks queued key-down events without reading via `PeekConsoleInputW`/`GetNumberOfConsoleInputEvents` (ignoring focus/resize; **unverified** on PowerShell 5.1, PSReadLine, ConPTY). POSIX checks readiness without reading via `poll(STDIN_FILENO, POLLIN, 0)` (**unverified** on macOS/Linux terminals and bracketed paste). Leaving queued bytes unread lets the shell execute remaining pasted lines; later lines still run against the unchanged folder. Where a shell line editor (e.g. PSReadLine bracketed paste) buffers lines inside the shell rather than the child console buffer, the guard sees nothing waiting (**unverified**; test on target terminals).
- **Scripts:** Non-TTY stdin and `--json` already return `review_required` (exit `1`). Route all hints through `printed::command(..., Shell::host())` for PowerShell (single quotes, doubled `'`, trailing `\`) and POSIX (`'\''`).
- **Service / wire / surfaces:** Reuses review flow; **no wire change**. CLI only.

### 2. Failure and watch text in `airk index status` *(Set 1)*

- **Problem:** `index status --in <scope>` fetches `freshness.failure`, `freshness.reason`, `watch.failure`, and `watch.backend` (`disabled`, `native`, `periodic_fallback`), yet text drops all four.
- **Syntax:** `airk index status --in <folder-or-group> [--json]` (unchanged).
- **Output:**
  ```text
  # ok
  ledger
    Files: 0
    Freshness: unknown
      Reason: the last full check failed (reconciliation_failed)
      Failure: The folder is larger than AIRK can index. Exclude some of it, then refresh. (source_limit_exceeded)
    Index: failed
    Watching: on (periodic fallback; backend unavailable)

  # error (exit 1)
  airk: The index status of ledger is not available (source_unavailable).
  ```
- **Text rules:** `Failure` words `freshness.failure` as Admin does. `Reason` words `freshness.reason`, a fixed set in `index_freshness.rs`. `Index` keeps printing the discovery state: `pending`, `partial`, `paused`, `ready` or `failed`. `Watching` adds `watch.backend` and `watch.failure`.
- **Scripts:** `--json` unchanged (`index_status`/`watch` already carry these fields). Read-only; never prompts.
- **Service / wire / surfaces:** Reuses `IndexStatus` (`airk.index.status/3`), `Progress`, `Watch`; **no wire change**; builds on F1/F2. Matches Admin (`health.ts`); VS Code/MCP already carry these fields.

### 3. View and remove exclusions in `folder show` and `folder edit` *(Set 1: `3a`)*

- **Problem:** `folder show` ignores `CatalogPolicyStatus`, hiding exclusions in text and JSON. `folder edit` lacks `--remove-exclusion` (unlike `--mcp-remove-exclusion`).
- **Syntax:** `airk folder show <folder> [--json]` and `airk folder edit <folder> --remove-exclusion <path-or-deny-id> [--preview | --apply <id> --confirm <folder>] [--json]`. `3a` keeps `EditFolder::change`'s one-change rule; repeatable `--exclude` and atomic replace (`3b`) wait for F1 Slice C.
- **Output:**
  ```text
  # ok (existing fields only; size/auto notes depend on F1 Slice C)
  ledger (idx_00112233445566778899aabbccddeeff)
    Path: D:\work\ledger
    Exclusions:
      testdata/  (subtree, trim)  deny_8a12...
      docs/drafts/plan.md  (exact, trim)  deny_4f09...
    MCP access: off

  # error (exit 1, location_not_found)
  airk: No exclusion matches "testdata/missing/" on ledger.
  ```
- **Scripts:** `folder show --json` adds `folder.policy_status` beside `index`, `sources`, `availability` (keeping `folder.index.policy` as `PolicyReference`). `--remove-exclusion` (`ChangeIndexPolicy`) needs `--preview` then `--apply <id> --confirm <folder>` without a terminal (missing/wrong `--confirm` exits `1`, `confirmation_mismatch`). Ambiguous multi-root paths exit `1` with matching `deny_` IDs.
- **Service / wire / surfaces:** **`3a` (no wire change):** `CatalogPolicyStatus`, `SourceMutationSelection::UnblockPath { rule_id }`. **`3b` (Set 2, wire change):** extends `SourceMutationSelection`/`PolicyChange` (touches digests; needs contract decision). Matches Admin (`Exclusions.tsx`); MCP stays read-only.

### 4. Folder-level wait: `airk job wait --in` and `folder add|edit --wait` *(Set 2)*

- **Problem:** `folder add` and `folder edit --exclude` print no job ID (`Applied.`), and excluding runs `configure` then `index`, forcing users to poll `index status`/`job list` and copy 64-char IDs.
- **Syntax:** `airk job wait --in <scope> [--timeout <d>] [--json]` and `airk folder add|edit ... [--wait [--timeout <d>]]` (`--timeout` requires `--wait`).
- **Wait contract:** `job wait --in` snapshots at start all active (`running`/`pending`) jobs, `pending_job`, and `queued_jobs` from `Progress`, plus any pending/running `job` from `CatalogPolicyStatus`, across `<scope>`, then polls those exact IDs via `ControlMethod::Job` until terminal. Later unrelated jobs (automatic checks or watch events) are ignored so waiting ends. Empty snapshot exits `0` immediately (`No jobs are running or waiting.`). **Start race:** because `CatalogApplied`/`IndexSetupReceipt` omit follow-up job IDs, `job wait --in` right after `Applied.` can snapshot before a job queues or stop between `configure` and `index`. Race-free `folder add|edit --wait` needs the wire field below. Output reports job completion, **never** index freshness ("ready").
- **Output:**
  ```text
  # ok (TTY stderr F2 progress; stdout job outcome)
  stderr: ledger: removing excluded files (9,000 removed, 18s)
  stdout: ledger: 1 job succeeded (18s). Check freshness: airk index status --in ledger

  # error (exit 1, job_failed / job_canceled / job_wait_timeout)
  airk: The job failed: index_scan_sources_source_byte_limit_exceeded.
  ```
- **Scripts:** `--json`/non-TTY suppresses progress and emits waited job records. Exit `1` sets `error.job_id` (work continues on timeout); exit `6` on uncertain write. `--wait` pairs with `--apply`, conflicts with `--preview`.
- **Service / wire / surfaces:** Snapshot `job wait --in` reuses `CatalogPage`, `Progress`, `Job`, `CatalogPolicyStatus` (**no wire change**). Race-free `--wait` needs optional `follow_job_id` on `CatalogApplied`/`IndexSetupReceipt` (**wire change**; **unverified** whether `CatalogApplied` knows it at commit time). Shares F2 step text with Admin/VS Code.

### 5. Short job ID prefixes, `airk job cancel --in`, and richer `airk job show` *(Set 2)*

- **Problem:** Job IDs are 64 hex chars; canceling a user job takes 3 steps; `job show` prints only `<id>  <kind>  <state> [(code)]`.
- **Syntax:** `airk job show|wait|cancel <id-or-prefix> [--json]` and `airk job cancel --in <folder> [--kind <kind>] [--json]` (`--in` conflicts with ID). Prefixes need ≥8 hex chars (`plan_confirmation_text` uses 12 on plan IDs). `--kind` accepts all ten `JobKind` codes (`index`, `reconcile`, `rebuild`, `configure`, `inspect`, `plan_inspect`, `repair`, `verify`, `recover`, `maintain`).
- **Output:**
  ```text
  # ok (job show)
  5c5591c96e09...  mun  reconcile  running
    Step: reading files (1,240 of 3,679, 14s)

  # error (exit 1, job_ambiguous)
  airk: Two jobs are active or waiting for mun. Name one ID or add --kind.
  ```
- **Scripts:** `--json` emits full 64-char `job.id`, `folder_name`, active `progress`. Prefix <8 hex chars exits `2`.
- **Service / wire / surfaces:** Active/queued prefixes, `cancel --in`, richer `job show` reuse `CatalogPage`, `Progress`, `Job`, `Cancel` (**no wire change**). Finished-job prefixes need `JobByPrefix` (Question 3). CLI only; reuses F2/`FailureCode` text.

### 6. All-folder `index status`, omission views, and default `--name` on `folder add` *(Set 2)*

- **Problem:** Checking all folders needs `folder list` plus N `index status --in` calls. `index status` (`omissions`) and `folder add` (`likely_omitted`, 3s/100k cap) emit omissions in JSON but drop them in text. `folder add` requires `--name` unlike Admin (`AddFolder.tsx`).
- **Syntax:** `airk index status [--in <scope>] [--omissions] [--json]` and `airk folder add <path> [--name <n>] [--exclude <p>]... [--watch on|off] [--preview | --apply <id>] [--json]`.
- **Output:**
  ```text
  # ok (folder add --preview)
  Add folder ledger
    Path: D:\work\ledger
    Likely left out: about 1,250 files (1,100 .png, 120 .webp, 20 .gz, 10 .pdf). Judged from file names.

  # error (bare drive root without --name; exit 2)
  airk: Could not infer a folder name from "D:\". Pass --name <name>.
  ```
  `index status` adds one omitted-count line; `--omissions` lists up to 8 formats (`MAX_FORMATS`) with 3 sample paths (`MAX_EXAMPLES`), `withheld_folders`, `unexamined_roots`.
- **Scripts:** `--json` unchanged (`index status` keeps completed rows on exit `1`; `folder add` already emits `likely_omitted`/`name`). Scripts should pass `--name`.
- **Service / wire / surfaces:** Reuses `CatalogPage`, `IndexStatus`, `CatalogIndexSetupDraft.likely_omitted`, `label()`; **no wire change**. Matches Admin (`AddFolder.tsx`, `omissions.ts`).

### 7. Deeper subfolder sizes in `airk folder tree --sizes` *(Set 2)*

- **Problem:** F1 Slice B/C measure/auto-exclude **only first-level subfolders** (`testdata/`). Picking a deeper subfolder (`testdata/recordings/`) per [Decision 194](../campaigns/workbench-v2/decisions.md#decision-194--folders-over-the-size-limit) still needs `du`/PowerShell, which ignore `.airkignore`/`.gitignore` and AIRK eligibility.
- **Syntax:** `airk folder tree --in <folder> [--parent <dir>] [--depth <1..16>] --sizes [--include-excluded] [--timeout <d>] [--json]`
- **Output:**
  ```text
  # ok
  ledger   parent testdata   eligible scan complete (1.2s)
    testdata/recordings/   4.5 GiB   40,000 files   (excluded via testdata/)

  # partial timeout (exit 0 with disclosure)
  ledger   parent testdata   scan stopped at 10s (partial; counts are lower bounds)
  ```
- **Scripts:** `--json` adds `eligible_bytes`, `eligible_files`, `excluded_by`, `scan_complete`. Exit `2` with `--repos-only` or groups. Read-only; never prompts.
- **Service / wire / surfaces:** Reuses F1 Slice B scanner and `LocationTree`. **Small read-only wire addition:** optional size fields on `LocationTreeInput`/`LocationTreeReply` or single-folder `ControlMethod::FolderSizes`; no digest/format change. Admin's F1 Slice C picker can share it.

## 4. Considered and left out

- **A `--yes` option on reviewed commands:** the owner decided against it on 24 December 2026. AIRK 1.10 asks for a preview before a change is applied, and scripts keep `--preview` and `--apply`. Proposal 1 removes most of the need.
- **Removed 1.10 commands** (`inspect`, `progress`, `configure`, `library`, `jobs`, `service rpc`): deliberately retired (`retired.rs`).
- **1.10.3 fixes (F1, F2, F4):** automatic checks yielding, `SourceChangeBusy` details, level-1 size checks/auto-exclusion, live progress, partial-index status, duplicate-folder notes, `selection_busy` text.
- **New subcommands (`index follow`, `folder diagnose`, `index watch-status`):** existing commands suffice.
- **Inferring `--in` from cwd on mutating `index` commands:** risky on writes; optional `--in` stays read-only.
- **Wildcards in `--exclude` (`*.bin`):** `SourcePolicy` stores literal paths; patterns belong in `.airkignore`.
- **Auto-canceling user jobs or toggling watch in `folder edit`:** unsafe; F1 handles automatic checks.
- **Interactive TUI pickers:** fragile in scripts/agents and duplicate Admin.

## 5. Questions for the owner

1. **Ship `3a` first or wait for `3b`?** *Recommended:* `3a` in Set 1; `3b` on F1 Slice C in Set 2.
2. **Keep `--watch on` as default for `folder add`?** (1.10 design proposed `off`; 1.10.2 ships `on`.) *Recommended:* Keep `on` for Admin/CLI parity.
3. **Match finished jobs with short prefixes (Proposal 5)?** *Recommended:* Active/queued first; `JobByPrefix` only if needed.
4. **Release order?** *Recommended:* Keep 1.10.3 on F1–F4; ship Set 1 (1–3) next, then pick from Set 2 (4–7) after F1/F2 settle.
