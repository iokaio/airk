# Codex app-server startup on Windows

**WB-2-CODEX, 2 December 2026.** AIRK base `13d2b2ca74d8f9998e9ce908d40547354e66a60c`. This packet adds only this report.

Codex CLI 0.171.0 imports saved rollout metadata into a new `state_5.sqlite` before it opens stdio. The earlier probes kept the ordinary `CODEX_HOME`, redirected `sqlite_home` to a new directory on every attempt, and stopped Codex while it was still importing. A fresh Codex home starts quickly because it has no saved rollouts to import. Codex answered `initialize` in 0.329 s with AIRK enabled even though its endpoint refused TCP connections. [Phase 0 client matrix](client-matrix.md) · [Codex 0.171.0 app-server startup](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/app-server/src/lib.rs#L669-L687)

## What blocked the handshake

- **Inspected.** The Phase 0 stdio timeout receipts ran for 15.043 s and 18.041 s. Their disposable databases had a backfill watermark, status `running`, and 816 and 1,237 checkpointed thread rows. The two later terminal and worker probes timed out at 20.054 s and 20.050 s, with 1,307 checkpointed rows each. All four receipts redirected `sqlite_home` and cleared `mcp_servers`. The row counts come from the main database files, so they exclude any newer work in SQLite write-ahead logs. Checkpoint progress in separately created databases identifies an active import in those launches.
- **Inspected.** The live profile contained 3,935 rollout files totaling 4,327,461,585 bytes when inventoried. A separate immutable read of its default `state_5.sqlite` showed `complete` and 3,935 checkpointed thread rows. This read ignored the live write-ahead log. The historical probes used different databases, and this packet did not launch a server against the live profile. The measured failure is startup with a redirected cold database and existing history.
- **Inspected and integrated.** Codex opens the SQLite runtime and waits for its backfill gate before starting the stdio connection. Given a cold database, it scans `sessions` and `archived_sessions` beneath `CODEX_HOME`, loads rollout records, and checkpoints import progress. If a prior importer was stopped and the next process reuses its database, a `running` row with a recent `updated_at` prevents a new worker from claiming it for 900 seconds after the last update. This second failure mode reproduces with just one synthetic rollout. The wait loop can return an error after roughly 30 seconds while a lease is held. An importer that acquires the lease does its work inline before the loop checks that deadline. [Startup gate](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/rollout/src/state_db.rs#L100-L191) · [Rollout import](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/rollout/src/metadata.rs#L193-L388) · [Lease claim](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/state/src/runtime/backfill.rs#L19-L45)

## Windows probe results

All times include process launch and observed Windows job drain. Every successful exchange returned a matching RPC result for request 1. Every observed job member exited. The standalone TCP connect to `127.0.0.1:61021` returned `ConnectionRefused`. The global user config had `node_repl` as its only MCP entry. The AIRK cases added the HTTPS endpoint from the WB-2-HOST evidence. The config copy retained the model, reasoning, service tier, Windows, TUI and desktop settings and the `node_repl` executable and timeout. It used an isolated child home for `node_repl` and omitted external hook, notification, plugin and trust settings, credential stores, raw databases and transcript bodies. The session-state cases used a synthetic index and rollout. Historical receipts supply the full-profile import evidence.

| Isolated home and starting state | Elapsed | Observed result |
| --- | ---: | --- |
| `airk-enabled` · AIRK configured and enabled | 0.329 s | **Integrated.** Acknowledged. |
| `airk-disabled` · same config shape, AIRK disabled by override | 0.323 s | **Integrated.** Acknowledged. |
| `fresh` · empty home | 0.398 s | **Integrated.** Acknowledged. |
| `config-profile-and-airk` · copied settings with both MCP entries enabled | 0.369 s | **Integrated.** Acknowledged. |
| `config-profile-airk-disabled` · same settings with AIRK disabled | 0.457 s | **Integrated.** Acknowledged. |
| `config-profile-both-mcp-disabled` · same settings with both MCP entries disabled | 0.425 s | **Integrated.** Acknowledged. |
| `index-only` · synthetic session index, empty SQLite directory | 0.327 s | **Integrated.** Acknowledged. Backfill completed with zero threads. |
| `rollout-fresh-db` · index and one rollout, SQLite redirected to a new directory | 0.323 s | **Integrated.** Acknowledged. Backfill reached `complete` after importing one thread. |
| `rollout-complete-db` · index and one rollout, database seeded with `complete` | 0.343 s | **Integrated.** Acknowledged. The thread count stayed zero. |
| `rollout-running-recent` · same fixture with a newly timestamped `running` lease | 30.631 s | **Integrated reproduction.** No initialize reply. Codex exited 1 and reported a backfill timeout. The row stayed `running` with zero threads. |
| `rollout-running-expired` · same fixture with a 905-second-old `running` lease | 0.430 s | **Integrated recovery.** Acknowledged after reclaiming the lease and importing one thread. The row reached `complete`. |

The first attempt at the projected config serialized a nested TUI table as JSON inside TOML. One launch fell back to defaults in 0.318 s and two failed configuration loading in 0.281 s and 0.157 s. The table above uses the corrected cases, which passed a separate `tomllib` parse before launch and produced no config warnings.

## Fix choices

1. **Reuse the existing Codex home and its completed SQLite store.** For the shared-profile route, remove the per-launch `sqlite_home` override or point it at the user's existing configured store. This retains the existing login, settings and resumable local history. Workbench would use and write the same Codex state as other clients. A future Codex migration or a stale lease can still delay startup. The completed-state branch was verified in isolation, and the current user's live profile was inspected read-only. [Codex configuration reference](https://learn.chatgpt.com/docs/config-file/config-reference)
2. **Provision a dedicated, persistent Workbench `CODEX_HOME`.** Start with an empty history store and let the user sign in to the same ChatGPT account through Codex in that home. The tested fresh-home handshake took 0.398 s. Workbench would keep a separate history and require its own initial sign-in. In 0.171.0, file-based credentials live under the selected home and the OS keyring lookup is keyed by the canonical home path. Pointing the host at a new home does not carry the existing login across. [Codex authentication](https://learn.chatgpt.com/docs/auth) · [Codex 0.171.0 keyring lookup](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/login/src/auth/storage.rs#L307-L320)

After the user chooses the shared or dedicated route, the adapter owner can qualify a same-user launch through the Workbench host and verify its account route and effective permissions before enabling Send. **Unavailable in this packet.** Existing-login reuse, a signed-in Workbench launch, permission relay, resume and billing were outside these initialize-only probes. Keep the terminal and verified-copy actions available under the [Workbench lifecycle contract](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench/CONTRACT.md).

## Commands and receipts

Probe executable `codex.exe` reported `codex-cli 0.171.0`, SHA-256 `cefea4ffee1fff04983a99c0dda99944d8b380e891e740a28b32f4b815a6e0b7`. For the checkpoint reads, Python 3.13 opened `Path.as_uri() + '?mode=ro&immutable=1'` and ran `SELECT status, last_watermark IS NOT NULL, last_success_at, updated_at FROM backfill_state` and `SELECT count(*) FROM threads`. The lease cases changed only the synthetic database with `UPDATE backfill_state SET status=?, last_watermark=NULL, updated_at=? WHERE id=1`. The exact launch arguments and stdin are in `temp/wb2-codex/<case>/receipt.json`. The harness received only the following initialize frame on stdin.

```json
{"id":1,"method":"initialize","params":{"clientInfo":{"name":"airk_wb2_codex","version":"0.1.0"},"capabilities":{"experimentalApi":false}}}
```

The common command below uses absolute paths for `$case`, `$db`, and `$codex`. `$db` was `$case\home` except for `rollout-fresh-db`, which used `$case\redirected-db`. `$deadline` was 6 seconds except for the recent-lease case (38). `$init` is the frame above. `@override` adds `-c mcp_servers.airk.enabled=false` and, where listed, `-c mcp_servers.node_repl.enabled=false`.

```powershell
$env:CODEX_HOME = "$case\home"
$env:TEMP = "$case\tmp"
$env:TMP = "$case\tmp"
$env:GIT_CEILING_DIRECTORIES = $case
$env:PYTHONDONTWRITEBYTECODE = '1'
python -B scripts/dev/workbench-probes/probe.py --cwd "$case\cwd" --timeout $deadline `
    --input $init --keep-stdin --stop-on 'id=1' -- $codex `
    -c "log_dir='$case\logs'" -c "sqlite_home='$db'" `
    -c "cli_auth_credentials_store='ephemeral'" -c "mcp_oauth_credentials_store='file'" `
    @override app-server --listen stdio://
```

- **Inspected, two checks.** `Invoke-Probe.ps1 -Client codex -Name wb2-codex-version -ExpectedSid $sid -TimeoutSeconds 6 -ChildEnvironment @{CODEX_HOME='{probeDir}';PYTHONDONTWRITEBYTECODE='1'} -ClientArguments @('--version')` and the equivalent `wb2-codex-help` run with `@('app-server','--help')` exited 0 in 0.141 s and 0.140 s. App-server help exposes configuration overrides and no backfill bypass.
- **Unit-tested, two checks.** `python -B scripts/dev/workbench-probes/probe.py --cwd temp/wb2-codex/harness-self-test --self-test` passed in 0.690 s wall time. Normal exit took 0.188 s and explicit stop took 0.395 s with all five witnessed handles signaled.
- **Integrated, 11 valid probe cases.** The table contains 10 acknowledgments and one reproduced startup failure. No login command, model turn, Cargo run or service installation ran.
- **Inspected, repository validation.** `pwsh -NoProfile -File scripts/check-repo.ps1` passed for 11,854 public files and 50 reviewed process starts in 88.492 s. `git diff --check` passed in 0.063 s. `git diff --no-index --check -- /dev/null docs/campaigns/workbench-v2/phase0/codex-hang.md` reported no whitespace diagnostics in 0.106 s and exited 1 for the new file diff.

The shell account, interactive Explorer SID, token default owner and first file owner matched `TYAI\tdotn` (`S-1-5-21-3678370870-3858642417-826968105-1002`). The checked Windows guard audited isolated outputs. The real-profile `config.toml` hash matched before and after the probe batch, and all launches used isolated `CODEX_HOME` directories. The AIRK MCP binding was unavailable in this session, so inspection used local files. The retained ignored probe output was 12,077,106 bytes, including the first owner-check file and version/help receipts. C: had 1,860,966,334,464 bytes free at the end of the probe batch.
