# Workbench ledger

This ledger records Workbench v2's actual progress: decisions, verified identities, dispatches, validation and receipts. The [implementation plan](implementation-plan.md) owns the work; the [current assignment](../agent-current-work.md) owns seats, spending and branch scope. Add new entries at the end. Bearing's history remains in the [Bearing ledger](../Bearing/ledger.md).

## 1 December 2026 — Workbench assignment and execution terms

The user assigned Workbench v2 on `feat/workbench2` and set the terms recorded in the current assignment: Claude Code Opus 5.5 coordinates; Codex carries most implementation; Copilot on MAI Code 2, Grok and Antigravity are the other seats; $200 in tokens for paid tests, Haiku first and Sonnet as a second line for confirmation. CLAUDE.md and AGENTS.md were updated to this assignment and remain byte-identical.

Identity: the checked Windows shell verified TYAI\tdotn, SID and default owner S-1-5-21-3678370870-3858642417-826968105-1002; the output parent `docs/Workbench-v2` is owned by TYAI\tdotn.

Blocker: the Copilot CLI's configured model is `claude-sonnet-5.5`. No Copilot seat starts until the user supplies or sets the MAI Code 2 model.

Next action: the user answers original design items 1–17; meanwhile Phase 0 work that does not depend on them is dispatched.
Paid-test scope (user, same day): spot tests and proofs of AIRK driving each CLI interface use every agent CLI installed here. Installed: `claude`, `codex`, `copilot`, `grok` and `agy` (Antigravity).

## 1 December 2026 — design items 1–17 decided

The user answered all 17 open design items; [decisions.md](decisions.md) records each answer, owner and first consuming task. Differences from the design's recommendations: automatic edit mode by default with an Ask before editing checkbox; secrets filtered from outgoing evidence; 4,096-byte default with a user maximum up to 32,768; `read_work` ships as a fifth MCP tool; the sub-agent limit can be raised in settings after a caution; Bearing branches are left untouched. On item 11 the coordinator's recommendation (one versioned contract per new format before its writer, no predecessor migration) was accepted. The orchestration rule in AGENTS.md and CLAUDE.md was amended for item 2. The implementation plan's Phase 0 decision table was updated to match.

Next action: run the seat checks, starting with Antigravity, then dispatch Phase 0. Copilot stays blocked on its model setting.
## 1 December 2026 — Copilot model set

The user asked to retry the Copilot model. Its default in `~/.copilot/settings.json` was `claude-sonnet-5.5` (`config.json` only listed `mai-code-2` as recently used). The coordinator set the default to `mai-code-2`, keeping a backup at `settings.json.bak-20261201`. One prompt run of `copilot -p` with no model flag answered, and its session events record `selectedModel` and every request model as `mai-code-2` (1.17 AI credits). The Copilot model blocker is closed; the remaining seat checks still apply.

## 1 December 2026 — seat checks and Phase 0 dispatch intent

Seat checks (subscription-dispatch guide steps 1–7), run from the verified TYAI\tdotn shell:

| Seat | Launcher and version | Result |
| --- | --- | --- |
| Claude (coordinator) | Claude Code 2.1.330, `claude-opus-5-5` | `claude auth status`: logged in, claude.ai, first-party, max. No credential or provider override variables present. Ready. |
| Codex | codex-cli 0.171.0 | Logged in using ChatGPT; `gpt-6.2-sol` listed in `codex debug models`. Ready. Spending terms beyond included allowance not restated for Workbench; asked the user. |
| Copilot | GitHub Copilot CLI 1.0.118 | Stored login works; no token, provider or offline overrides; no `providers.json`. Default model `mai-code-2` observed in session events. Ready; not dispatched in the first wave. |
| Grok | grok 1.0.97 | `grok models`: "You are not authenticated." **Blocked** until the user runs `grok login`. No API-key or auth-provider entries in `~/.grok/config.toml`. |
| Antigravity | agy 1.5.20, Orca agent `antigravity` | Print-mode prompt succeeded (15,092 tokens). No model pinned in `~/.gemini/antigravity-cli/settings.json`; runs on its default, model name not observed. Ready. |

Data transfer: recorded in the current assignment for Copilot, Grok and Antigravity; Codex as in earlier campaigns. Disk: D: free 1,958,020,882,432 bytes against the 214,748,364,800-byte floor; reservation for four worktrees with Cargo targets up to 240 GB.

Phase 0 dispatch intent, first wave (base `3fd8f112d`, child worktrees, coordinator commits): WB-P0-NATIVE (Codex, `wb-native`), WB-P0-HOST (Codex, `wb-host`, paid ceiling USD 3, Claude probes on Haiku), WB-P0-BUILD (Codex, `wb-build`), WB-P0-INVENTORY plus documentation repair (Antigravity, `wb-inv`). Grok's role fixtures wait for its login; Copilot's webview probe follows the first returned packet.
Phase 0 first wave started in Orca run `run_b10b411d65b3`: WB-P0-NATIVE `ctx_10d6166928c7`, WB-P0-HOST `ctx_84194294c384`, WB-P0-BUILD `ctx_49a5fe077e69` (Codex, observed `gpt-6.2-sol`); WB-P0-INVENTORY `ctx_ecf4b9084a88` (Antigravity, observed `gemini-4-neon`). The user then logged Grok in; `grok models` reports a grok.com login with `grok-4.7`. WB-P0-FIXTURES `ctx_1240c7cf0eed` started on Grok (`grok-4.7`); its expected outcomes stay in its ignored `temp/workbench-oracles/` until moved to a private root. Copilot's webview packet follows the first returned packet.

## 1 December 2026 — WB-P0-BUILD accepted

Codex `ctx_49a5fe077e69` returned [build-baseline.md](phase0/build-baseline.md); coordinator self-review accepted it. Evidence: inspected sources, 7/7 selected script unit tests, four in-memory gate assertions; no builds or installs. Findings: 1.8.213 carries two unqualified local-test profiles (Focus 0.6B, Compact Context 1.7B) and no scoring entry; the production capture `fixtures/arbiter/publication_catalog.json` is absent and the container inputs still name it; the per-user Inno Setup `ISCC.exe` fails the 6.7.1 compiler-identity check (Phase 5 blocker, build seat); the repository check fails only at the stale `docs/Bearing/FAILURE.md` link (owned by WB-P0-INVENTORY). The proposed service-owned scoring contract needs a recorded wire and digest decision before implementation; the actual installer journey needs an isolated host or an approved exclusive window because the Inno wrapper shares the per-user AppId with the running service.

WB-P0-WEBVIEW started on Copilot `ctx_f9de4149c848` (worktree `wb-web`, base `20b558490`). Orca passes no model for Copilot; the configured default is `mai-code-2`; confirm from the worker's session events at review.

## 2 December 2026 — WB-P0-NATIVE accepted; 1A contract decision

Codex `ctx_10d6166928c7` returned [native-multi-index.md](phase0/native-multi-index.md) and new kernel tests in `crates/airk-kernel/tests/agent_tools.rs`; coordinator self-review accepted them. Evidence: scoped Clippy passed; Nextest 42 passed, 508 skipped (run `f0776b86`); the two opt-in acceptance probes fail as expected (run `11a5107e`), ignored with the reason naming Phase 1A as owner and expiry. Findings: single-index reads, nested-root resolution and missing-publication reporting work at the kernel; the combined frontend refuses multi-index `find_code`/`related_code` (`originating_index_required`), and the kernel composer projects no results, locations or revision for them. Separately, `cargo fmt --all --check` fails on the base outside this change (for example `crates/airk-cli/tests/common/http.rs`); owner native reads, fix in 1A as a mechanical commit.

Contract decision (coordinator, within decision 11 and the plan's 1A row): the report's proposed 1A deltas are approved as the direction for root identity and selection, typed locator and revision (`index_id`, `source_root_id`, `source_relative_path`, range, indexed revision), per-member coverage and dispositions, budgets, and continuation. The implementer updates the owning `CONTRACT.md` files and Rust-emitted semantic cases before code, and Grok reviews the contract diff before transport work.
## 2 December 2026 — WB-P0-INVENTORY accepted

Antigravity `ctx_ecf4b9084a88` (`gemini-4-neon`) returned [surface-inventory.md](phase0/surface-inventory.md) (178 table rows: routes, commands, settings, exports, MCP and Help topics, hook registration and outputs, Bearing cases, process owners, each with a v2 home or retirement reason, owner and parity case) and documentation repairs: the stale `docs/Bearing/FAILURE.md` link and the broken links in 19 files under `docs/Workbench-v2/analysis/`. Coordinator check: outside link targets, the analysis files are unchanged; FAILURE.md changed one link and its label. Evidence class: inspected; no builds. `scripts/check-repo.ps1` now fails first at `docs/arbiter/back-to-rust.md:1199`, one of six historical links into the ignored private study tree (also `back-to-rust.md:1522` and `scripts/arbiter-answer-eval/surface_token_measurement.md:7,9`); returned to Antigravity as WB-P0-LINKS. The inventory's deletion gate (no removal before the replacement passes its parity case on real transports and no caller survives) governs Phase 4.
WB-P0-LINKS (Antigravity `ctx_07f0be303c61`) accepted: six links into the ignored private study tree became code-formatted paths marked as private study data; no other wording changed. Worker receipt: `scripts/check-repo.ps1` exit 0 in 64.53 s for 11,706 public files. Phase 0 documentation repair is complete.

## 2 December 2026 — WB-P0-FIXTURES accepted

Grok `ctx_1240c7cf0eed` (`grok-4.7`) authored `fixtures/workbench-v2/`: one shared six-root invented workspace (contract DOCX with §4, exporter and importer code, Payments spec and `Payments.xlsx` with `Payouts!D18`, Manuscript writer and patched revision, QA runs QA-17/QA-18 plus the exit-0, launch-without-completion and stale-receipt negatives, old and patched DOCX outputs), `revision-bindings.md`, and step scripts with second-reader questions for the four tracks. 25 files, 35,614 bytes. Worker evidence: package XML inspected; fixture exporter unit checks 6 passed; AIRK indexing of the fixture not run (unavailable). Coordinator review: step scripts carry questions, not answers; `scripts/check-repo.ps1` passed after integration (11,731 public files, 23.0 s).

The four expected-outcome files were moved out of Grok's worktree to the ignored private root `artifacts/workbench-v2/oracles/` (owner TYAI\tdotn; SHA-256 prefixes architect `10CE0071B6731578`, developer `EC380FB1250A62B5`, qa `0DE34D24B645F710`, writer `F27B9D8175239D23`). They stay out of every implementer's worktree until Phase 3 acceptance.
## 2 December 2026 — WB-P0-HOST accepted; 1C contract direction

Codex `ctx_84194294c384` returned [client-matrix.md](phase0/client-matrix.md) and the probe harness in `scripts/dev/workbench-probes/`; coordinator self-review accepted them. Evidence: harness self-test 2 checks; version, help and auth for all five CLIs; live canary turns from Claude Code (Haiku, three prompts, USD 0.00176277 list estimate), Copilot (`mai-code-2`, one premium request), Grok (`grok-4.7`) and Antigravity (ACP, `gemini-4-hydrogen-high`); Claude's host-relayed write denial kept the file absent; Windows Job Object stops settled every observed process for all five. Paid-test spend so far: USD 0.0018 of the USD 200 budget. Installed versions moved during the run: Grok 1.0.98, Antigravity 1.5.21.

Findings: Codex `exec --json` and `app-server` gave no events or handshake within 45 s and 15–18 s when launched from inside the Codex worker; delivery unknown, one prompt counted as possibly submitted. Grok reported `default` when `plan` was requested, so its mode mapping is unverified. No client's outside-folder write refusal on Windows was established; the UI must label the intended folder separately from enforcement. Copilot print mode cannot ask; ACP `session/request_permission` is the approval path for Copilot, Grok and Antigravity.

The report's recommended 1C contract (owner lease per page or panel, separate conversation/click/vendor-session/turn/process identities, admission receipt before dispatch, distinct ack/stream/approval/terminal states, one uncertain turn on a lost ack with no resend, permission requests scoped to the active turn, the existing `ChildJob` containment, per-client sub-agent off and limit enforcement) is approved as 1C's direction under decisions 1, 4, 16 and 17. The implementer writes the I2 and lifecycle contract changes first for Grok's security and contract review.
WB-1A sent to Codex `wb-native` (`ctx_cdb2512bee53`), WB-1C to Codex `wb-host` (`ctx_f66a3d0c64fc`, Claude Haiku only, USD 1 ceiling) and WB-1D started on a third Codex seat `wb-records` from `694659d68`. Each stops after its contract draft for Grok's review.

WB-REV-1A (Grok `ctx_0acacf33c0f6`): REVISE with two blockers (every location must carry `indexed_range`; member and selector error details must exclude secrets and out-of-scope paths) and two follow-ups (unqueried member keeps its publication and gets a require-mode failure; equal-depth refusal and sibling-prefix cases). New wire shape `airk.combined.agent-evidence/1` stated; `airk-state/1` untouched. Coordinator approved the contract conditional on all four changes and sent them to `wb-native` with steps 3–4.

WB-REV-1C (Antigravity `ctx_e495d5f22995`): REVISE, six blockers (public-trail and MCP privacy boundary; browser-page and coordinator-versus-child authentication; `workbench agent` wire shapes and refusal codes; receipt pins and read-only turns and per-child Stop; permission target and child identities; Rust emitter under fixtures/ against CONTRIBUTING) and three follow-ups. All nine sent to `wb-host` with a focused re-review before step 2.

WB-REV-1D (Grok `ctx_f53bf5002924`): REVISE, two blockers (outline must store no conversation text, and an absent policy must mean outline; outline payloads carrying text are refused, with capture admitted only from policy) and three follow-ups (stamped versus caller fields before digest, surviving references keep locator identity, retained oracle data instead of code-generated cases). Coordinator approved the 1D formats conditional on all five and sent `wb-records` on to step 2.

## 2 December 2026 — WB-P0-WEBVIEW returned; decision 13 question

Copilot `ctx_f9de4149c848` (observed `mai-code-2` in its session events) returned [webview-delivery.md](phase0/webview-delivery.md), the unwired spike in `packages/vscode/src/workbenchSpike/` and the probe in `scripts/dev/workbench-probes/webview/`; no activation, command, manifest or lockfile changed. Evidence: debug pair built in 180 s; fresh isolated VS Code journey 1/1 in 5,980 ms with a verified, digest-cached bundle under a nonce CSP, a real I2 health call and one helper event; loader negatives 5/5 (corruption, partial write, stale cache, service absent, warm cache). Unavailable: the bundle came from a synthetic loopback server, because the service has no route that serves a Workbench manifest to the extension and a foreground debug service starts no HTTP owner; no Marketplace rule found either permitting or forbidding runtime service-supplied webview JavaScript; remote SSH, WSL and container topologies inspected only.

The worker recommends the bundled-UI fallback (UI inside the VSIX, compatibility by advertised operation range rather than equal versions, separate browser route), with service-supplied delivery as a later gated capability. This departs from user decision 13, so it goes to the user before 1E is dispatched.
User decision (2 December 2026), amending decision 13: the VS Code UI and the browser Workbench are separate so the VS Code UI feels native to the IDE; it uses `airkctl` to reach the service and the Workbench host lives in `airkctl`; some code duplication is accepted. Recorded in [decisions.md](decisions.md) and the plan's Host delivery item. The thin-harness download path and the service-supplied VS Code bundle are not built; the Phase 0 spike stays as record.

WB-REV-1C-2 (Antigravity `ctx_21275b2ba568`): APPROVE; all nine findings resolved, consistent with amended decision 13; 24 cases, 27 refusal codes matched across contract, test and fixture (read-only check). Two follow-ups folded into step 2 (agent command stdout versus stderr on refusal; browser bootstrap never in a URL). Coordinator approved the 1C contracts and sent `wb-host` to steps 2–3 from `2c3eeb7570f57c1702070b740accd008db1e2ea1`.

WB-REV-1D-CODE (Grok `ctx_abe30e7cf46a`): REVISE. Contract fixes, transactions, crash rollback, busy timeout, class-off, unknown-version refusal and parameterized SQL confirmed. Blocker: SQLite code placed in airk-service with rusqlite promoted to a normal dependency; per the component map it moves to a new `airk-store` service module opening only `workbench-records/records.sqlite3`. Follow-up: refuse duplicate JSON keys. Sent to `wb-records`.

WB-1A returned (`ctx_7e19f891d6c1`): worker reports Grok's four contract fixes applied, multi-index Find and Related implemented, I2/I3 types regenerated, 47 kernel tests and the live I2/native I3/MCP parity case passed. The workspace-wide `cargo fmt` change was committed separately as `0629c64a4` (193 files, mechanical; `cargo fmt --all -- --check` exit 0 in 15 s). Grok is reviewing the 1A behavior diff against that commit.

## 2 December 2026 — WB-1D accepted

Codex `wb-records` (`ctx_8bac833f0b45`) moved the record repository into `crates/airk-store/src/service/workbench_records` (own file `workbench-records/records.sqlite3`), kept privacy admission in `airk-service` with `rusqlite` back to a dev-dependency there, and added strict duplicate-key refusal in Core. Worker evidence: Clippy for airk-core, airk-store and airk-service; Nextest 1 Core vector test and 10 store/service tests (fresh-process reopen, crash recovery, concurrent append, retry, class-off with stored-data inspection, unknown-version refusal). Grok's code-review findings are resolved; the coordinator verified the ownership move and dependency change and ran the repository check (11,769 files). Committed as `05d491405`; its `airk-service/src/lib.rs` module order missed rustfmt and was fixed in the next commit. The boundary checker's orphan-file and module-cycle findings predate Workbench and are a deferred follow-up (owner: native reads), not a 1D blocker.
