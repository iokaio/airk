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

WB-REV-1A-CODE (Grok `ctx_e6443172ec1b`): REVISE. Blocker: equal-depth folder binding treats alias and canonical spellings of one index as competing and returns no folder instead of `originating_index_required`. Follow-ups: keep permitted source-relative error detail; assert retained cursor refusal. Sent to `wb-native` with a move to the current head.

WB-1C returned (`ctx_f66a3d0c64fc`, base `2c3eeb757`): Windows host behind `airkctl workbench open`, Claude control exchange and deterministic fake client; worker reports 9 host tests plus the abrupt-exit test passed and Claude acknowledged initialization with zero paid prompts (USD 0). Codex diagnosis: `codex app-server` hangs with the user's normal Codex profile in both the worker and a plain terminal, and initializes in 0.34 s with a fresh `CODEX_HOME`; the responsible profile entry is not yet identified (coordinator hypothesis: the configured `airk` MCP server, which refuses connections). Codex stays disabled; alternatives are Open in terminal and Copy prompt. Antigravity is reviewing the code.

WB-REV-1C-CODE (Antigravity `ctx_47e152fa3f1d`): REVISE. Blockers: stdio peer verified on input only and not bound to the launcher; permission reply marked delivered before the write is confirmed and dropped without `permission_resolved` on drain; unit tests panic without `WORKBENCH_TEST_PYTHON`. Five follow-ups (StopUnconfirmed test, invalid or mismatched vendor session, fail-fast initialize and mode check, case-insensitive environment keys, explicit sub-agent refusal). Sent to `wb-host`.

## 2 December 2026 — WB-1A accepted

Codex `wb-native` (`ctx_6f49b151d01e`) applied Grok's three code-review fixes (typed folder-binder refusal with alias deduplication and `originating_index_required`; permitted source-relative error detail kept with secrets and out-of-scope paths redacted; retained cursor refusal asserted). Worker evidence at `4a1baa988`: scoped Clippy; Nextest 47 kernel, 18 Core and 6 MCP tests; one live I2, native I3 and MCP parity case; both former acceptance probes unignored and passing. New wire shape `airk.combined.agent-evidence/1`; I2 and I3 TypeScript regenerated. Coordinator integration: 42 files copied onto the same base, `cargo fmt --check` exit 0, repository check exit 0 (includes generated-type drift). Correction: Grok had not yet re-checked the fixes at commit time; a confirmation review of the three fixes on ``db1800652`` was requested afterwards.

WB-REV-1A-FIX (Grok `ctx_da6dd1281ee6`): CONFIRMED on `db1800652`. Equal-depth ties refuse only distinct index ids, alias spellings resolve, the binder returns `originating_index_required` and the test asserts it; in-scope detail is kept while secrets and out-of-scope paths are dropped; the retained cursor request is refused as `invalid_native_arguments`. 1A is closed.

WB-REV-1B (Antigravity `ctx_6e9c92c8805a`): APPROVE. Frozen draft with stale-preview refusal, pins fitted first then ranked items within 4,096–32,768 bytes, zero-byte attachment when context is unchecked, separate sections, regex-free bounded secret rules with disclosure and no secret echoed, exact Unicode and CRLF boundaries; 9 of 9 fixture digests independently recomputed. Versioned shapes `airk.workbench.turn-request/1`, `turn-result/1`, `attachment/1`. Follow-ups sent: canonical re-serialization check, drift-check registration, negative validation tests (`wb-records`); `read_scope_id` as a 64-hex digest in the 1C receipt (`wb-host`).

## 2 December 2026 — WB-1B accepted

Codex `wb-records` (`ctx_b206782798b7`) applied the three approved follow-ups at `1ce92deb2`: canonical compact re-serialization check of the attachment, `workbench_packet` registered in `scripts/dev/contract_types.py` and the repository drift check, and strict negative validation tests. Worker evidence: scoped Clippy, 5 of 5 selected packet tests, registered TypeScript drift check, repository check. Coordinator integration: 13 files onto the same base, `cargo fmt --check` exit 0, repository check exit 0.

## 2 December 2026 — WB-1C accepted

Codex `wb-host` (`ctx_c1cd532d7b0f`) on `84b7bb4d0`: Windows host behind `airkctl workbench open`, Claude control exchange, deterministic fake client, and all eight security-review fixes plus the 64-hex `read_scope_id`. Worker evidence: Nextest 18 Workbench and 14 ChildJob and owner-observer tests; 13 host tests under ordinary Cargo with no fixture environment; scoped Clippy, formatting, self-spawn and repository checks. Antigravity WB-REV-1C-FIX (`ctx_98d7c98b02db`): APPROVE; shared-crate changes in `airk-ipc` and `airk-process` minimal and Windows-gated; the I2 CONTRACT.md merge kept the 1A and 1C sections. Coordinator integration: `cargo fmt --check` and repository check exit 0. Deferred follow-ups: name `process_handle_user` in `crates/airk-ipc/CONTRACT.md`; host fixture tests return early as passed when python.exe is absent from PATH, to be replaced by a Rust test-binary fixture (owner: agent host, next packet). Production Send stays disabled until 1A/1B binding; browser bootstrap waits for 1E; children for Phase 2; Codex adapter disabled (profile-dependent app-server hang).

WB-REV-1E (Grok `ctx_914726292621`): REVISE. Blockers: `read_scope_id` typed as a 16-byte incarnation instead of the 64-hex digest; legacy events POST body must stay exactly `EventStreamRequest` with the Workbench wrapper as a separate shape; bootstrap route and secrets missing from the Admin route table and redaction lists; browser lease renewal routed through I2 contrary to decision 13; I2 `trail_read` not specified in the I2 contract. Follow-up: retained cases for gaps, out-of-root suppression and replacement grants. Sent to `wb-native` with a re-review stop.

WB-1C-BIND gap (`wb-host`): no approved path hands a confirmed 1A scope and frozen 1B packet from the scope-owning session to the separate `airkctl workbench open` host; the worker will not invent a frame. Direction: implement Host::prepare checks, the Rust fixture and the Haiku canary with an injected admission owner, keep the standalone handoff refused, and draft the admission-handoff contract as a proposal for review and a recorded wire decision.

WB-1C-BIND returned (`ctx_ceff0a0d1252`): Rust test-binary fixture replaces Python; `process_handle_user` documented; Host::prepare bound to a confirmed 1A scope and frozen 1B packet; proposed native admission handoff drafted. Worker evidence: 19 Workbench, 14 host and 5 packet tests; one paid Haiku turn through the host with all 636 attachment bytes equal to the preview, USD 0.00071879 list estimate. Paid-test total about USD 0.0025 of USD 200. Queued for Grok review after WB-REV-1E-2.

WB-REV-TRAIL (Antigravity `ctx_366759bbc803`): REVISE. Blockers: `read_work` loopback disclosure unspecified; response envelopes and refusals only in prose, not Rust types; trail projection does not recheck expiry. Four follow-ups (typed cursor bindings, change_report deferred to Phase 4, test-label criterion and command redaction vector, drift-check registration). User decision recorded in decision 8: `read_work` over MCP loopback is titles-only by default, full text behind an off-by-default setting with a warning. Sent to `wb-records` with a re-review stop.

WB-REV-1E-2 (Grok `ctx_a3f7eb925420`): five of six findings resolved; one wording follow-up. Coordinator approved the 1E contract and sent `wb-native` to implementation. WB-REV-1C-BIND (Grok `ctx_4ff6a5d77e35`): Part A code APPROVE; Part B handoff proposal REVISE (name claim schema and fields; separate I2 and I3 handoffs per decision 13; single-use after host loss). WB-2-VSC-SEARCH returned (Copilot `ctx_678fced61afe`): IDE-native panel with `airk.workbench2.*` commands; 37 focused tests; real VS Code against an isolated debug pair on the fixture workspace passed 1/1 with two-member coverage and the unindexed payments folder shown missing. Full extension suite 1,044 passed, 1 failed: the committed Phase 0 spike `packages/vscode/src/workbenchSpike/view.ts` trips the process-site inventory test (regression introduced by coordinator commit `0fbded081`). Packager tests 31/32; the failure is a pre-existing `explorerHost.js` to `agentFacts` allowlist gap (owner: build). Antigravity is reviewing the slice, security-sensitive files first.

WB-REV-VSC (Antigravity `ctx_409051c80ab3`): REVISE. Loader and packager allow-list changes approved as exact. Blockers: open-at-location lacked path validation and containment (traversal); webview index message forwarded unvalidated roots; missing-index detection inverted so subfolders of an indexed root show as missing. Five follow-ups (session cleanup, prototype-safe pointer lookup and continuation as partial, focus restore, distinct command title and LF, real dirty-editor test and stray __pycache__). Sent to Copilot.

Spike process-site regression fixed (Copilot `ctx_2bd4e56439c0`): one reviewed `PROCESS_STARTS` entry for `workbenchSpike/view.ts` with reason "Phase 0 spike, not wired into activation"; inventory test 15/15 and full extension suite 1,045 passed, 0 failed, 2 skipped. Committed separately from the search slice.

## 2 December 2026 — decision 18: CLI parity and terminal chat

The user asked whether the plan required that everything possible in the Workbench be possible through the CLI. It did not: the plan required read parity (one canonical read for CLI/session, Admin, Workbench and MCP) and the `airkctl workbench open` and `workbench agent` commands only. The user directed that every Workbench action be available through `airkctl` and that `airkctl` gain an interactive chat mode comparable to Claude Code or Codex CLI. Recorded as decision 18, a Phase 2 plan item and a Phase 4 surface-closure check. A new Codex seat `wb-cli` designs it, contract first.

User direction on decision 18: the terminal chat command is `airk workbench chat`. The `wb-cli` design (Codex `ctx_76ffed9211b8`) recommends how `airk` and `airkctl` share it without pulling inference dependencies into the client path. Grok is re-reviewing the revised admission handoff proposal.

## 2 December 2026 — WB-1C-BIND accepted; admission handoff wire decision

Committed the 1C binding (Grok Part A APPROVE): Host::prepare admits only a frozen 1B TurnRequest matching the owner preview, the captured 1A scope and the receipt pins; Rust test-binary fixture; `process_handle_user` documented; one Haiku turn through the host with 636 attachment bytes equal to the preview (USD 0.00071879). Grok WB-REV-1C-ADMIT (`ctx_badc07450761`): APPROVE, no findings.

Wire decision (coordinator, after independent review): adopt `airk.workbench.admission-claim/1` carrying the frozen 1B packet, both 1A observations, qualified origins, conversation, click, owner generation and launch binding; VS Code hands it over by I2 `workbench_admission_claim` and the browser by I3 `workbench.admission.claim`; W1 and W4 leases are excluded; the claim is authenticated by same-user peer, retained process identity and `owner_generation` equal to the host owner id; single use with no replacement transfer; unconsumed claims die on expiry, scope change, view closure or owner replacement; private packet bytes never reach page responses, URLs, browser state, logs or the UI request. Next: implement the handoff and enable standalone Send.

## 2 December 2026 — WB-2-VSC-SEARCH accepted

Copilot `wb-web` (`ctx_97326dfd557f`): IDE-native VS Code Workbench panel (`airk.workbench2.open`, `airk.workbench2.searchSelection`, titled "(v2)" while the legacy commands remain), multi-index search through generated I2 types, explicit missing and partial coverage with host-owned "Index this folder", contained open-at-location respecting dirty editors, local Add to context and Pin to brief, zero agent starts. Exact five-file additions to the VSIX and update-loader allow-lists with unlisted-file rejection tests. Antigravity WB-REV-VSC-2 (`ctx_854332cb5e21`): APPROVE, all eight findings including the traversal, root-membership and missing-index blockers resolved. Coordinator run on the integrated branch: `npm test --prefix packages/vscode` 1,050 tests, 1,048 passed, 0 failed, 2 skipped; repository check exit 0. The first coordinator run showed 27 failures from three orphaned compiled tests in the ignored `packages/vscode/out/test` (sources deleted in `7dfc5fcc5`); they were removed as disposable build output. Pending: one real-editor probe rerun after the user's VS Code updater finishes. Pre-existing packager failures (owner: build): absent `fixtures/arbiter/publication_catalog.json`, then the `explorerHost.js` import of `agentFacts` missing from `MODULES`. Follow-up for build: make `npm test` ignore or clear orphaned `out/test` files.

## 2 December 2026 — trail_query and read_work contracts accepted

Codex `wb-records` (`ctx_d01af4742998`): versioned `airk.workbench.trail-query/1` and `airk.workbench.read-work/1` with Rust-owned response types, typed `byte_limit` and `cursor_expired` refusals, typed cursor bindings, per-page expiry, titles-only loopback disclosure per decision 8, `change_report` deferred to Phase 4, drift-check registration. Antigravity WB-REV-TRAIL-2 (`ctx_c4648e83bbd6`): APPROVE; edits to committed 1D owners are schema derives only. Worker evidence: 20 read vectors, 15 record vectors, 8 schema-generation tests. Coordinator: `cargo fmt --check` and repository check exit 0. Follow-ups: concrete outcome enums instead of generic `ReadOutcome<P>`; portable ID pattern.

WB-REV-CLI (Grok `ctx_ba81c1c9484b`): REVISE (terminal owner as `terminal_console` on workbench-lifecycle/1 with the admission claim; map pause, resume and watch; one Core draft transition). Grok recommended delivering `airk workbench` as a second installed name for the `airkctl` binary. User decision 19 instead: rename the service binary to `airksvc` and the client `airkctl` to `airk`, the full user-facing CLI; options for any further executable and for migration go back to the user. `wb-cli` returned its three revisions (`ctx_81b93a6b18d6`) and now drafts those options.

WB-REV-1E-CODE (Antigravity `ctx_7cfa01b93fa5`): REVISE. Blocker: a producer racing stream revocation can replace the revocation reason with overflow or a silent close. Follow-ups: child events must match the parent click; dead page sources should release their slot; handler regressions for byte overflow, cursor scoping, lease expiry, renewal side effects and page capacity. Verified: single-use bootstrap, constant-time hashed secrets, redaction lists, legacy stream unchanged, bounded queues, content-free trail notices, unfinished launcher paths refusing with 503. Sent to `wb-native`.

Decision 19 resolved by the user: Option 1, two executables `airk` and `airksvc`; `airkctl` dropped as an installed name with zero compatibility releases. The `wb-cli` design (`ctx_4461c42928f3`) is going to Grok for a final re-review including the naming section.

WB-1C-ADMIT returned (`ctx_df16f6387ea9`): private I2 admission-claim transfer and one-use standalone Send; I3 browser handoff documented for 1E. Worker evidence: 24 focused tests, repository check; one real standalone Haiku turn with the frozen 652-byte attachment digest matched, USD 0.00080939 list estimate. Paid-test total about USD 0.0033 of USD 200. Antigravity is reviewing.

User confirmation on decision 19: only `airksvc` loads the Qwen 4B scoring model, once, in the resident service, when settings and use require it; the `airk` client never loads a model. Recorded in decisions.md.

WB-REV-1C-ADMIT-CODE (Antigravity `ctx_cec0262cbe6d`): REVISE. Blocker: `intended_write_folder` generated as a non-null string although read-only claims carry null. Follow-ups: issuer-side owner and claim-id checks; tests for null folder, lease-field rejection, admin owner rejection and unextended claim deadline. Runtime invariants verified (peer and launcher binding, single use with tombstones, substitution burns the claim, 5 s claim TTL capped by the owner lease, no private output, canary gated and ignored). Sent to `wb-host`.

WB-REV-CLI-2 (Grok `ctx_d8632d78a095`): REVISE on one editorial blocker only (record decision 19 as decided and drop Options 2 and 3); the terminal owner, claim use, index pause/resume/watch mapping, shared draft transition and Option 1 rename plan were confirmed. Sent to `wb-cli` for a final edit; commit follows without another review round.

## 2 December 2026 — WB-1E accepted

Codex `wb-native` (`ctx_a16c7ea51c0b`) on `eb710faff`: I3 browser page bootstrap and `airk.workbench.page-renew/1`, Workbench events on the Admin NDJSON stream with shared native validation, I2 `trail_read` projection, and Antigravity's four security fixes (revocation reason kept local and emitted ahead of overflow, child events bound to the parent click, dead page sources release their slot, handler regressions). Worker evidence: 23 delivery and 8 contract tests, scoped Clippy, I2 and I3 regeneration checks. Coordinator: `cargo fmt --check` and repository check exit 0. The browser launcher and I3 admission-claim handoff stay refused (503) until connected. Antigravity confirms the four fixes on the committed code.

Coordinator error corrected in the same commit: decision 19 (`b64f070a7`) linked to the uncommitted `cli-parity.md`, which broke the repository check; the link is now plain text until that file lands. `b64f070a7` and `5c315f0d3` were committed without running the repository check.

## 2 December 2026 — more Codex capacity

User asked to use Codex more. New Codex seats from `9ec34f593`: `wb-browser` (`ctx_ccb9ded94d88`, browser Workbench search), `wb-hooks` (`ctx_08fd3d4c95f8`, recording-only hooks and retirement inventory), `wb-help` (`ctx_742b26ac23e4`, Help and skills contract), `wb-review` (`ctx_60f52cd67a20`, fresh Codex reviewer for Copilot work and non-security Codex work), `wb-integ` (`ctx_bc26262fc828`, integration train: brings approved work onto the branch head, runs checks with direct exit codes, commits on its own branch; the coordinator reviews and fast-forwards `feat/workbench2`). `wb-native` moved to the browser admission handoff. Grok and Antigravity stay on security and contract review. Antigravity confirmed the 1E fixes on `9ec34f593` (`ctx_94644917a15c`).

## 2 December 2026 — WB-1C-ADMIT accepted

Codex wb-host (ctx_c64ecd9512ce): private I2 workbench_admission_claim transfer and one-use standalone Send for airk.workbench.admission-claim/1, with Antigravity's review fixes (required nullable intended_write_folder, issuer-side owner and claim-id checks, regressions for null folder, lease-field rejection, admin owner rejection and unextended claim deadline). Worker evidence: 26 focused tests, scoped Clippy, repository check, no paid calls in the fix round; the earlier standalone Haiku turn matched its frozen 652-byte attachment (USD 0.00080939). Integrated by wb-integ onto the 1E commit with regenerated I2 types. Antigravity confirms the fixes on the integrated commit.

WB-1E-ADMIT design stop (`wb-native`): binding a browser page to an independently started host would need either the service to own the host (contrary to the 1C rule) or a new pairing. Coordinator direction under decision 1: the helper started by `airkctl workbench open` initiates, holds the agent job, obtains a single-use launch bound to its connection and owner generation, opens the browser, and the page binds to that generation through an out-of-URL exchange; no user-typed code. Drafted as a proposal for security review.

Coordinator error: commit `6f46c658e` was made with unresolved merge-conflict markers in this ledger after fast-forwarding INT-1; corrected in the next commit. Ledger entries now go through `wb-integ` only, so the coordinator no longer edits the ledger between integrations.

## 2 December 2026 — CLI parity and terminal chat design accepted

Codex wb-cli (ctx_34dca7e85368): docs/Workbench-v2/cli-parity.md maps every Workbench action to an `airk workbench` command and canonical operation, designs the persistent `airk workbench chat` session (streamed replies, slash commands, plain-terminal mode, non-TTY commands that keep preview and Send authority), adds the terminal_console owner on workbench-lifecycle/1 with the admission claim, and records decision 19 (two executables, airk and airksvc; airksvc alone loads the Qwen model; airkctl dropped with no compatibility window) as the rename plan. Grok WB-REV-CLI and WB-REV-CLI-2 findings resolved; the last round was editorial only. Implementation and the binary rename are separate packets.

WB-4-HELP plan accepted. Codex wb-help (ctx_ac950455e5f8): Help and skills plan and native Help contract proposal: dispositions for all 116 native questions and 43 Explorer guides, 40 new topics and 37 skills, Help kept in the VSIX with static citation parity on the published consumers, the decision 8 read_work access matrix with exact assertions, a required coverage gate with failing controls, a frozen no-project query asserted on every surface, and airk and airksvc names after cutover. Codex review WB-REV-HELP (REVISE, five findings) and WB-REV-HELP-2 (APPROVE, ctx_bfea7fedde66).

WB-2-BROWSER-SEARCH accepted. Codex wb-browser (ctx_ccb9ded94d88): browser Workbench search screen in the integrated Admin host, separate from the VS Code panel per decision 13: multi-index search through generated I3 types, explicit missing and partial coverage, an index action limited to server-confirmed unindexed child folders, escaped cited-text viewer, local Add to context and Pin to brief, zero agent starts; regenerated sealed Admin bundle. Antigravity WB-REV-BROWSER (ctx_281c6d71fc28): APPROVE; bundle digests and SRI verified; the R22 Edge profile teardown failure is pre-existing (legacy harness deletes the profile before Edge children exit). Follow-ups: member-count and duplicate-index checks in projectDocuments; migrate r22Picker.dom.test.mjs to the shared browser harness. Not yet run against a live service on a disposable installation.

## 2 December 2026 — reviews, decisions and assignments since INT-3

Decision 20 (user, committed ef218f77d): local browser trust. Remove single-use launch codes, sign-in cookies, CSRF tokens, page credentials, page leases and expiry from the Workbench and Admin pages; page URLs name the project space and can be bookmarked; keep the invisible Host/Origin check and the same-OS-account peer check. The user chose this over reusing the admin open fragment code after Grok's launch review found no URL-free channel bound to the initiating document. wb-native (ctx_fe1510b30e07) is designing the simplified trust model (docs/Workbench-v2/local-trust.md), contract first. Its fail-closed peer-proof fix (Prepare, Bind, renewal and events refuse without retained same-user process proof; 26 tests) stays uncommitted pending that design.

Grok WB-REV-LAUNCH (ctx_03cd7406d087): REVISE. Launch ordering approved (user-started helper keeps sole custody of its agent tree; the service never owns it); blockers were the unspecified document-bound delivery (superseded by decision 20) and missing fail-closed peer proof (fixed above).

Grok WB-REV-HOOKS (ctx_03e36171c981): APPROVE of docs/Workbench-v2/hooks-retirement.md. wb-hooks Step A (silent recording-only hooks, 21 registrations, marker-only prompts, Codex legacy repair, suppressed legacy additions; 54 of 55 client tests then all after fixture isolation) is in Grok review. Step B deletions wait for WB-2-SETTINGS.

Antigravity WB-REV-TRAIL-CODE (ctx_ddec9a650229): REVISE. Blocker: workbench_record_disclosure was reachable through a wildcard ToolsCall arm, so Admin search.call could read or change the loopback full-text policy. wb-records fixed it (owner-only I1 operation, unselected Admin search limited to Help, live withholding regressions, unindexed byte budget; 19 tests); confirmation review queued with Antigravity.

wb-host WB-2-HOST (ctx_0480b99f606f), partial: Copilot ACP route and client capability read, 20 of 20 Windows fixture process-tree trials, 33 focused tests, no paid calls; Grok and Antigravity Send and the child broker stay refused; Codex rollout backfill gate reproduced in an isolated home. In Antigravity review. wb-host now builds WB-2-PREPARE (generated I2 prepare method and the owner-channel surface for VS Code and the CLI), then terminal_console.

wb-records owns Workbench settings (AgentSettings keys for child limit and caution, three hook-replacement tools, capture level, retention, read_work loopback full text) and 1D session and execution binding: packet WB-2-SETTINGS.

Copilot WB-2-VSC-SEND (ctx_4571c6ba5969): composer, context editor, preview and Send UI through an injected owner port; 1,050 extension tests passed; production Send honestly unavailable until WB-2-PREPARE. Codex review WB-REV-VSC-SEND (ctx_b1b7902716b1): REVISE, six blockers (single-origin selection for Add and Pin, stale result slots, stale preview replies, receipt binding and Ask-mode checks, Use in draft and accessibility, probe fidelity); sent to Copilot.

wb-cli WB-2-CLI (ctx_317267271d76): Workbench CLI read projections and a local 1B composer; 6 client checks, 2 native tests covering the four fixture searches, 3 executable smoke checks; 33 of 34 wider I2/host tests (one agent configuration recovery-copy refusal reproduces on its own). Codex review queued. Live chat waits for terminal_console in the host.

Orca restarted on 2 December; three queued messages were resent (WB-2-SETTINGS, WB-REV-CLI-CODE, the VS Code Send fixes). Paid-test total about USD 0.0033 of USD 200.

trail_query and read_work implementation accepted (wb-records ctx_b224e8a9cd51 and ctx_cb9ddaafa6d9): Store-backed reads, CLI and session routes, five-tool MCP catalog, owner-only I1 disclosure policy (airkctl agents record-disclosure), unselected Admin search limited to Help, live withholding regressions, unindexed byte budget. Antigravity WB-REV-TRAIL-CODE REVISE then WB-REV-TRAIL-FIX CONFIRMED (ctx_af65a1f4b9e9) with two decision 20 flags now governed by decision 21.

Hooks Step A accepted (wb-hooks ctx_67d90b3f1bc9): all 21 registrations silent recorders, marker-only prompts, Codex legacy repair, legacy service additions suppressed, Copilot preToolUse uninstalled, old producers kept behind disabled dispatch. Grok WB-REV-HOOKS-A APPROVE (ctx_7613d6bc3835). Step B deletions wait for WB-2-SETTINGS.

Known pre-existing test failures on d906a77e9, reproduced without the hook patch: the boxed-future source invariant (owner: native reads) and the Cargo test fixture that inherits ancestor .cargo/config.toml and Cargo.toml from a worktree (owner: build); deferred, not caused by Workbench.

agent_hooks native-runtime fixture cases (five) fail during fixture setup on base in this worktree because the native runtime self-test cannot run without its runtime inputs; the wb-hooks worker ran the real foreground I1 test separately (1 of 1 passed); owner: build

Browser follow-ups (wb-browser ctx_3c642ce820ba): projectDocuments member-count and duplicate-index checks; R22 picker test moved to the shared browser harness; Admin suite 326 passed, 0 failed, 2 skipped. Coordinator self-review of the two follow-ups Antigravity named.

Workbench CLI read slice accepted (wb-cli ctx_10a5babbf123): airkctl workbench search (canonical airk_search), find, related, index status, pause, resume and watch, trail and work reads, Help and status with full human and NDJSON output and native refusals; local composer through Core freeze_turn; file-backed preview only on the direct one-shot CLI, bounded stdin over I2; real I2 and MCP parity including partial coverage, typed refusal and continuation. Codex WB-REV-CLI-CODE REVISE then WB-REV-CLI-FIX APPROVE (ctx_94eb17ca09eb). Chat Send stays disabled until terminal_console.

User directions, 2 December 2026 (committed 13d2b2ca7): Codex seat work may continue on purchased credits beyond its included allowance (funds allocated). The user will install candidate installers manually on their other Windows machine and report findings; macOS candidates are tested on Mac Neo over SSH. The user is the sole manual tester for every role; multi-person adoption is reported as unmeasured.

More Codex capacity (user, 2 December 2026): new seats wb-scoring (ctx_2427873e6d9b, service-owned Qwen scoring contract), wb-install (ctx_22ee3684346c, installer clean break and airk/airksvc rename plan, documents only), wb-codexfix (ctx_db9c0debd984, Codex app-server hang diagnosis on an isolated profile copy), wb-review2 (ctx_7ede109e6878, second Codex reviewer). wb-records took WB-4-RECORDS (change reports and v2 transfer); wb-cli took WB-2-CLI-RECORDS.

Agent host adapters and native prepare accepted (wb-host ctx_0480b99f606f, ctx_e2265977bbee): guarded Copilot ACP route with verified mai-code-2 and allow_all off, client capability picker (billing unknown, no write-root enforcement, children unavailable, Grok, Antigravity and Codex unavailable), 20 of 20 Windows process-tree trials, Core-backed Prepare that starts no agent, one-use claim-by-preview, owner-channel frames generated to TypeScript. Antigravity WB-REV-HOST-2 APPROVE (ctx_29ff9c94bdce) and WB-REV-PREPARE APPROVE (ctx_19496a332c83). Follow-ups with wb-host: Copilot allow_all and model recheck in Stage::ModeConfig, clear a prior preview on a failed refresh, terminal_console.

Workbench settings and 1D binding accepted (wb-records ctx_80a157e16868): owner-only AgentSettings writes for workbench.childLimit, the caution pair, the three hook-replacement tools, capture level, per-class retention and read_work loopback full text, refused on the Admin route, generic apply, the I2 relay and agent or packet admission before any effect; Store-backed session and execution binding with receipt qualification. Grok WB-REV-SETTINGS REVISE then WB-REV-SETTINGS-CODE APPROVE (ctx_83097441cd2d). Live recording waits for host turn registration and OS peer attestation (wb-host queue).

WB-2-CODEX (wb-codexfix ctx_db9c0debd984): the Codex 0.171.0 app-server hang was caused by our probes redirecting sqlite_home to a fresh database, which makes Codex import all saved rollouts (about 3,900, 4.3 GB) before opening stdio, and by interrupted imports leaving a 900-second lease; the configured airk MCP entry was not the cause (0.33 s initialize with it enabled and refusing connections). Eleven isolated initialize probes, no model calls, the live profile read only. User decision 22: share the normal Codex profile.

User direction, 2 December 2026: Workbench always uses each agent CLI's logged-in profile; the person signs in through the CLI first (decision 22).

Decision 23 (user): scoring targets are CUDA on Windows and Linux and WebGPU elsewhere, each separately qualified, with plain search as the fallback. Antigravity approved the scoring contract (WB-REV-SCORING-2, ctx_5c9bc8d6c8b6) for its owner-channel boundary, offline Sigstore v0.3 proof against the pinned trust root and workflow identity, running-image binding, stale-proof refusal and 12-input checkpoint; wb-scoring is revising its target matrix for decision 23. Codex review approved the installer clean-break and rename plans (WB-REV-INSTALL-2, ctx_b40e4664f778).

AMD Radeon support is built through the WebGPU profile but marked unverified in the product and release record until qualified; no Radeon hardware is available locally. After every other target is verified, a prepared, scripted test will provision an hourly-rented Azure VM with an AMD Radeon PRO V620 GPU (NGads V620 series), run the Radeon qualification, and shut the VM down to minimize cost; that run needs its own spending authorization when scheduled. Radeon uses only the WebGPU profile; the Azure Radeon test qualifies that WebGPU profile. WinML (DirectML) and ROCm native paths are not built or attempted.

Decision 20 and 21 trust steps 1 to 4 accepted (wb-native ctx_04091c0186f7): Host and Origin admission on every served route, fail-closed same-account peer check with retained Windows process proof, project-space routes, explicit non-owner Admin web caller with titles-only reads and one-record workbench.record.details, policy settings refused on the web route at dispatch and effect boundary; legacy sign-in unchanged pending step 6. 146 tests including real Windows loopback. Grok WB-REV-TRUST and WB-REV-TRUST-21 APPROVE on the design, WB-REV-TRUST-CODE APPROVE (ctx_df78cd667247). Step 5 (browser preview through the host) follows INT-10.

Settings refusal at the browser boundary returns 409 settings_owner_required with a CLI or VS Code hint (coordinator decision resolving the INT-11 and INT-12 conflict).

rustfmt applied to two files during integration.

Scoring contract adopted (wb-scoring ctx_2427873e6d9b and follow-ups): service-owned Qwen3-Reranker-4B scoring with owner-channel-only settings, acquisition and cache management (decisions 20 and 21); a pinned Sigstore bundle v0.3 proof verified offline against the pinned trust root and release workflow identity; kernel-backed running-image binding; per-target package proof; separate CUDA W8/FP16 profiles for Windows and Linux x64 and native ONNX Runtime and Dawn WebGPU W4/FP16 profiles elsewhere (decision 23), the WebGPU profile qualified only after its own frozen-suite quality run and a head-to-head comparison against CUDA W8/FP16 within a frozen degradation ceiling; Radeon through WebGPU only and unverified until the deferred, separately authorized Azure NGads V620 run; WinML, DirectML and ROCm never built or admitted; plain search as the fallback. Antigravity WB-REV-SCORING REVISE, -2 APPROVE, -3 REVISE; the two -3 amendments were confirmed by the coordinator. Numeric limits must be frozen before results are collected.

User direction, 2 December 2026: WebGPU 4-bit results below the CUDA comparison do not block the release; the measured gap is recorded and shown, and native per-platform solutions follow in a later release. The profile still must not make search or context worse than plain search to be offered.

User note, 2 December 2026: WebGPU can be tested on this Windows machine (RTX A6000), which serves as the D3D12 WebGPU qualification host and runs the W4 quality and CUDA comparison runs through a test-only forced profile selection; production selection on NVIDIA stays CUDA.

Terminal owner accepted (wb-host ctx_275ac565608f): terminal_console on workbench-lifecycle/1, accepted only for a retained same-user pipe-server launcher sharing the host's interactive console in a nonzero Windows session, same 30-second lease and one-use claim checks, status-only claim replies; Copilot allow_all off and mai-code-2 rechecked after every mode change; a refused Prepare drops the prior preview; non-Windows refuses. 37 focused tests, no paid calls. Grok WB-REV-TERMINAL APPROVE (ctx_aeee9ed7eb6b).

CLI record commands accepted (wb-cli ctx_085a9a819742): record open, show and trace with human text, admitted scope and full-envelope live cursor parity across CLI, I2 and MCP. Codex WB-REV-CLI-RECORDS REVISE then -2 APPROVE (ctx_16a41b32281f).

CLI owner-only settings commands accepted (wb-cli): child limit with explicit caution consent, hook-replacement tools, capture level, retention and read_work loopback full text with the decision 8 warning, all through the owner channel. Codex WB-REV-CLI-SETTINGS APPROVE (ctx_16a41b32281f).

Decision 20 step 5 accepted (wb-native ctx_04091c0186f7): project-bound helper relay; the user-started airkctl workbench open helper registers one catalog project over its same-user control connection and hello generation, a page reaches only that project's helper, the host keeps the one-use claim, Host and Origin admission covers the new operations, helper exit closes the host and drops the registration. 149 tests. Grok WB-REV-TRUST-5 APPROVE (ctx_35d2465eb595). Step 6 (removing the browser sign-in) waits for the browser UI to stop using it (wb-browser).

Scope clarified by the user on 2 December 2026: decision 21 covers saved Workbench records only; browser search results over indexed code and documents show file, location and short matched snippets as normal, and opening a citation shows the passage. Grok WB-REV-BROWSER-TRUST (ctx_37a073635d5f) confirmed the browser trust UI except search snippets, which this clarification permits.

Windows compiler admission and clean-break fixtures accepted (wb-install ctx_003fd7753223, ctx_1e8de1eedb45): Inno Setup 6.7.1 admitted by Authenticode signature, pinned release and 118-file roster with 17 detached signatures across provisioning, prepare, build, record and release verification, raw 0.0.0.0 kept as diagnostic metadata, public-key length checked before hashing; isolated clean-break fixtures for same-build reinstall, interrupted finalization, empty successor namespace and explicit first indexing. Antigravity WB-REV-INSTALL-CODE APPROVE (ctx_0d7ec26c5d4d). The coordinator removed the 39,543,124-byte ignored compiler duplicate temp/wb-inno-verified (120 files, owner TYAI\tdotn) from wb-install.

Codex model fallback (user, 2 December 2026): gpt-6.2-sol stays the default for every Codex seat. Only when a seat is held up by gpt-6.2-sol capacity limits (repeated at-capacity retries or a long wait) is it restarted at its next task boundary on gpt-6.2-astra (security-heavy native implementers) or gpt-6.1-sol (integration, review and design seats), and it returns to gpt-6.2-sol for later tasks once capacity recovers. Each start receipt records the observed model.

INT-22 validation: the full Explorer bundle check reproduced the existing embedded Admin CSS :root refusal on c2c56622d using the unchanged base stylesheet and validator.

Hooks Step B partial accepted (wb-hooks ctx_e8ddaaabf927): Codex context-limit helper removal; default-off gates for the session map, covering tests and related locations in canonical MCP, CLI and I2 dispatch with Help regenerated; retirement document updates with three shared Arbiter paths handed to wb-scoring and the historical private_4b_actor_host pinned. Source deletions remain pending verified static ONNX Runtime, the FP16 MiniLM profile and wb-host's bound hook appends. Codex WB-REV-HOOKS-B and -2 (ctx_7177db2085f0).

Change reports and v2 transfer accepted (wb-records ctx_56ea611dc670): change report class with link kinds and provenance; origin-scoped selected-class export and bounded import refusing predecessor stores, unknown versions and altered bytes, retrying exact bytes without duplicates, labelling imported witnesses unverified and omitting conversation text from outline export; owner operations on I1 and the CLI; one VS Code owner command; a browser Records tab with one explicit full-text snapshot per record. 28 native and 4 browser tests. Grok WB-REV-RECORDS-CODE APPROVE (ctx_ed32ed174c98). Installed-pair and non-Windows qualification pending. Boundary-check findings matched the integration parent exactly.

Scoring foundation accepted (wb-scoring ctx_59baf0b65f00): model-free profile catalog and proof validation, owner-only scoring settings and acquisition on private I1 refused on web, MCP and I2, adapter probe without model loading, NVIDIA routed only to CUDA, test-only forced profile, unverified Radeon, plain-search fallback, predecessor and unqualified package refusals. Antigravity WB-REV-SCORING-CODE APPROVE (ctx_63b6c2248a33). Pending: real adapter and provider fit, offline signature and exact-image verification, acquisition and presentation, and the legacy Focus and Context retirement (needs static ONNX Runtime; wb-build verifying the retained inputs). Integration applied rustfmt to crates/airk-service/src/service_runtime.rs only.

Settings digest correction (wb-scoring ctx_fefc5d810f59) applies agent-assist contract rule A14: both scoring defaults appended to the digest input; 90 digest assertions updated from 46 independently reproduced vectors; Codex WB-REV-DIGEST APPROVE (ctx_2cde3d87f38b).

Offline scoring proof verifier accepted (wb-scoring ctx_03696b337963): sigstore-verify 0.17.0 with network and OS-trust features off verifies the v0.3 bundle against the pinned bootstrap root (SHA-256 844a1c6d...a16e), exact GitHub workflow identity, DSSE, SCT, Rekor and authenticated time; subject and predicate bound to target and measured images; held-descriptor image identity on Windows, macOS and Linux before and after hashing; synthetic fixture keys test-only. Grok WB-REV-PROOF APPROVE (ctx_5646085516d3). Live image-mapping qualification per OS pending.

Hook retirement (independent rows) accepted (wb-hooks ctx_cfe4b7ea6496, ctx_8ff32eeacde1): automatic map and related-location additions and read/search prefetch removed with all-targets, all-features no-caller proof; replacement parity for related change and trace over CLI, I2, MCP and Admin and for full and capped components maps over scoped CLI and I2. Codex WB-REV-HOOKS-RETIRE REVISE then WB-REV-HOOKS-PARITY APPROVE (ctx_bfe1c3ed69e0). Covering and ranking rows stay with wb-scoring; bound-append rows with wb-host.

Feedback and issue reporting design accepted and scheduled before the installer candidate (user, 2 December 2026): posts a public GitHub issue through the person's signed-in gh; a plain notice that everything sent is public, shown with the exact final text before Submit; a mandatory secrets filter before preview and on the exact bytes passed to gh, blocking Submit on detection; Submit only from a verified interactive client (VS Code panel owner, foreground CLI console, or the browser through the user-started project helper), never the resident service; issues go to a separate public tracker whose name the user will supply, unset by default and refusing to post until set; no anonymous path. Codex WB-REV-FEEDBACK REVISE then WB-REV-FEEDBACK-2 APPROVE (ctx_c2577c95f23a). The user supplied the tracker repository iokaio/airk-feedback on 2 December 2026; the implementation pins exactly that value.

Terminal chat Send accepted (wb-cli ctx_8ace6ee844ad): Windows workbench chat requires interactive stdin and stderr, binds a private same-console terminal_console host with fenced W4 scope, freezes each turn through native PrepareTurn and shows the exact destination, prompt and attachment bytes, then needs a fresh random SEND confirmation on its own line before consuming one Prepared claim (subagents off, no automatic retry); claim and lease never on stdout; non-Windows fails closed. 13 tests, no paid calls, no end-to-end vendor run yet. Antigravity WB-REV-CHAT-SEND APPROVE (ctx_de830420cdca). Follow-up: show omissions in human output once evidence can be attached.

Feedback native form and CLI accepted (wb-install ctx_bb3c9fb5d930, ctx_25b516800f61): shared form and airkctl feedback posting only to iokaio/airk-feedback after the console shows the public notice and exact text, secrets scanned on every field and on the exact gh bytes, gh run as a bounded client process with credential and target overrides removed, diagnostics only on explicit consent, fake gh in tests and no real issues; bounded_command kept backward compatible. Grok WB-REV-FEEDBACK-CODE REVISE (compile break only), resolved; the coordinator accepted the compatibility fix on the worker workspace-build and Clippy evidence (self-review).

Hook native fixtures updated (wb-hooks ctx_7c2aef9d7435): the five native-runtime agent_hooks cases now assert exit 0, empty output and no addition, with exact unbound admission, forwarded typed adapter requests, zero persistence and both Cargo receipt outcomes; five of five pass with the verified inputs (Windows fixture evidence: wb-hooks temp/wb-hooks-native-assertions-recheck/receipt.json). Codex WB-REV-HOOK-FIXTURES REVISE then -2 APPROVE (ctx_80e2d1981d0b). The fixture now opts in to covering tests and the session map through the owner-only settings helper after the default-off checks (coordinator self-review of the test-only fix).

More UI capacity (user, 2 December 2026): second Copilot seat wb-vsc-mgmt (ctx_e2bc6bc695cc, mai-code-2) builds the VS Code management screens; second Antigravity seat wb-browser-mgmt (ctx_dace46ec741e) builds the browser management screens; wb-browser takes the browser composer and agent chat (WB-2-BROWSER-COMPOSE); the first Antigravity seat stays a reviewer and never reviews the second seat's work. gpt-6.2-luna is not yet available on the Codex account; the agreed fallbacks remain gpt-6.2-astra and gpt-6.1-sol.

Project record list accepted (wb-records ctx_ff3eaf06d225): project-scoped list inside read_work, titles only for the browser and tokenless MCP (unless the MCP setting is on), full text on the owner channel, conversation and expired rows excluded, bound keyset cursors, five MCP tools unchanged, parity across CLI, I2, Admin and MCP. Antigravity WB-REV-RECORD-LIST APPROVE (ctx_dcccf6a2d964). CLI renderer for ChangeReport and Activity and the record list command (wb-cli ctx_cc9b89acaa06), coordinator self-review of the owner fix. The boundary checker exited 1 with one orphan file and six module cycles already on the known-failures list. Its complete report matched signed base 887323b1d in the base comparison, and crate edges passed on both versions.

Decision 20 step 6 and the cookieless browser UI accepted together (wb-native ctx_df8a78289a79, wb-browser ctx_f271c4aa4635): browser launch codes, A1 exchange, cookies, CSRF, page credentials, page leases, redirect file and the service-wide cookie gate removed with no remaining callers; Host, Origin and fail-closed same-account checks guard every admin route and both event streams; airkctl admin open opens the project-space bookmark; project bookmarks, titles-first records with one explicit details fetch, read-only policy and helper guidance in the browser. Grok WB-REV-BROWSER-TRUST and WB-REV-STEP6 APPROVE (ctx_cc754072bc2d). The sealed Help test covers the direct bookmark and the redirect from the old Help fragment (wb-browser ctx_b054c61fb0ca). Browser record export and import deferred to the CLI and VS Code owner channel (coordinator decision under decision 21; the cookieless browser has no whole-index grant and must not carry bulk full text).

Full shared UI suite, base 1be1f9a34: 213 passed and 7 failed. Candidate: 214 passed and 6 failed. Pre-existing base failures (owner: Explorer retirement in Phase 4):

- editor Evidence tools routes to original guided owner and preserves same-owner form full result and return position only
- actual generated Explorer module keeps offline Help and the whole native tool definition after escaped-string codegen
- real shared editor Service uses native port, explicit Arbiter enrollment/CAS and early401 without browser credentials
- packages\ui\test\managementBundle.test.mjs
- actual outer Explorer preserves draft nodes and pending outcomes through shared pages Help and Overview, then resets for a new native epoch
- compact Plus menu owns on-demand context and keyboard navigation, outside dismissal and focus return

Browser permission answers. 2 December 2026, user. The browser may answer an agent's permission prompts. Because the browser has no sign-in (decision 20), any program running as the user, including the agent, could send an answer; the user accepts that risk. Prompts appear only when Ask before editing is on (decision 4). Answers must match a pending permission and offered option, are accepted once and never auto-approved. Owners: wb-native (I3 operation, WB-2-BROWSER-PERMISSION), wb-browser (composer controls).

Full-service checks for the cookieless browser (wb-native ctx_a970d907a009, ctx_09bcc7c998d3): feature-enabled Clippy, both isolated debug-service tests and the matched bundle in a real browser passed with no 401; the strict I3 parity test now masks only the installed grant fingerprint documented in docs/split/selection-authority-spec.md sections 2.1 and 2.2 and its text mirror, comparing every other field; the indexed Answer case is not applicable because the legacy path is scheduled for retirement under decision 12. Coordinator self-review of the test-only patch.

Browser permission relay accepted under decision 24 (wb-native ctx_ea6f52f85b7f, coordinator security review): project-scoped workbench.permission.decide uses the registered helper, verifies its generation and the spent conversation and click before relay, and keeps pending permission, offered choice and once-only checks in the native host. The reply must match the permission ID. Stable refusal codes and generated I3 request and result types were checked. Seven tests passed with no default features and no paid calls.

Live recording handoff accepted (wb-host ctx_e3d2ca911243, ctx_751125448271): private I1 recording frames, native W4 issuer binding, Prepared and Transfer commitments, single-use challenges bound to the OS-attested host, query-only exact Windows Job proof for hook processes with no handle duplication, roots limited to whole roots of the granted W4 projects at the pinned revision, typed peer refusal, image hashing off the async workers. 75 tests. Antigravity WB-REV-RECORDING REVISE, WB-REV-RECORDING-CODE REVISE, WB-REV-RECORDING-FIX CONFIRMED (ctx_18144f73b4d6). Pending: the VS Code and terminal issuer clients, then installed native qualification. Browser helper turns refuse recording with RecordingPeerUnverified until an I3 issuer is designed; Send stays available.

Decision 20 fixture follow-up for INT-33 (coordinator review): the I2 relay test now expects session_invalid_request for the retired admin_launch_code frame and retains the no-forwarding check. The I3 admission vectors use local_trust_cases.json for live browser admission, the active headers fixture verifies no Set-Cookie, the envelope fixture drops successful exchange/logout and retired error codes, and the operation fixture names A1 as retired on every plane. The historical A1 exchange and Workbench browser-launch transcripts remain byte-identical with no live test readers. Corrected the native Admin slot comments, first-start loopback endpoint wording, browser folder lookup error and offline Help fixture title. The private Admin session tests and legacy credential rejection remain active.

Native recording issuer accepted (wb-host ctx_12063cf46f3c): the per-window session and the terminal owner hold the live W4 lease, launch the host on private pipes, stage Prepared and authorize the staged turn on the verified recording pipe before Send; a recording refusal leaves Send available. Grok WB-REV-ISSUER APPROVE (ctx_af7b8359b4db). VS Code and terminal-chat client wiring next.

I3 Workbench scoring status accepted (wb-scoring, Grok review ctx_099453f06e71 and coordinator review): browser and owner channels return the same read-only scoring status, with no settings actions or secrets. The admin_local_read authorization is limited to Effect::Read rows. The merged I3 Rust schemas and TypeScript were regenerated. Four source conflicts were reconciled with the current Decision 20 admission and fixtures, preserving the existing routes and the scoring read-only rule.

Decision 25 (user, 2 December 2026): require persistent per-user HTTP authentication for browser Admin and Workbench and airk. The browser uses a single-use launch proof and a redirected cookie exchange. The Bearer token stays out of URLs. Antigravity reviewed the options in wb-inv temp/wb-http-access-review.md and recommended against the token. The user chose the token and assigned WB-2-LOCAL-TOKEN to wb-trust before the installer for manual testing.

Browser composer accepted (wb-browser, Grok reviews ctx_099453f06e71 and ctx_573e04dfd29e): the preview freezes the exact turn, Send is explicit and starts one agent, and stream controls stay scoped to the original project-helper generation. Ask-mode permission options are sent only on one deliberate click, and Stop remains available while a decision is pending. The sealed Admin bundle was regenerated from merged sources and verified. Real Edge tests use a fixture host; the installed browser-to-service-to-helper permission journey remains unverified. The shared UI suite reproduced only the following existing Explorer failures on 2d725da59: editor Evidence tools routes to original guided owner and preserves same-owner form full result and return position only; actual generated Explorer module keeps offline Help and the whole native tool definition after escaped-string codegen; real shared editor Service uses native port, explicit Arbiter enrollment/CAS and early401 without browser credentials; packages\\ui\\test\\managementBundle.test.mjs; actual outer Explorer preserves draft nodes and pending outcomes through shared pages Help and Overview, then resets for a new native epoch; compact Plus menu owns on-demand context and keyboard navigation, outside dismissal and focus return.

VS Code Workbench Send round 5 accepted (Copilot wb-web, Antigravity review ctx_927796ed5e9c). The private native owner uses the frozen packet and admitted scope, and rechecks generation and conversation after the admission claim resolves. The respawn regression verifies that owner loss prevents Send on the replacement host. The coordinator-owned PageId route guard and the reviewed wb-browser correction keep project ID validation in the shared operations module and browser routes outside Explorer. The Explorer allow-list is unchanged and all 15 boundary tests passed. The api.ts merge retained the browser composer operation type. The Admin bundle was rebuilt from the merged source. Existing VS Code failures reproduced on 9f8bc8ddc: the split command set: guidance, agent connections, Explorer and Workbench; no install or management command; Workbench 2 commands open the editor panel and carry the selected query through one read only. Existing shared UI failures reproduced on the same base: compact Plus menu owns on-demand context and keyboard navigation, outside dismissal and focus return.

VS Code management follow-ups accepted (wb-vsc-mgmt, Antigravity review ctx_927796ed5e9c). The loader and packager admit exactly the five reviewed management modules, and the fixtures reject extra files. The complete carry-over packet was integrated from 966ece724. The packaging merge also retains the INT-35 Workbench owner module. All 36 focused tests passed. The full VS Code suite had 1,074 passes, two skips, and one identical base failure: Workbench 2 commands open the editor panel and carry the selected query through one read only. The packager suite had 31 passes and one pre-existing failure reproduced on the freshly compiled signed base fba177c57: the allow-list rejects the agentFacts import from explorerHost. This blocks installer packaging. WB-2-AGENTFACTS-PACKAGE owns the fix (Copilot wb-vsc-mgmt).

Agent facts packaging allow-list fix accepted (Copilot wb-vsc-mgmt, Grok review ctx_a35d35d2ebf9). The three-way merge retains the full existing module list, including airkctl/workbenchOwner.js, and adds only agentFacts.js and explorerAgentFacts.js. The new fixture rejects unrelated modules. Native management imports airkctl/agents/index explicitly. The compiled runtime import check admits every listed module. The VS Code suite reproduced the existing Workbench command-list failure on the signed INT-36 base.

Child supervision foundation accepted (wb-native, Antigravity REVISE ctx_3af2bfd896bc and APPROVE ctx_12b0f5b8dd54): prompt-only Start, private admission policy and typed refusals, separate parent and child identities, native sibling job containment and drain ordering, and child recording fenced by its own job and turn. The six live commands and Allow sub-agents remain refused. I2 schema, TypeScript and child semantic fixtures were regenerated from the merged Rust. All 18 focused tests passed, including 20 Windows cleanup trials and launch/drain ordering. The private MCP dispatcher and vendor journeys remain follow-up work. The public Start flag changed to --prompt-stdin. The CLI reference, native and shared Help, and sealed Admin bundle were regenerated and verified.

Terminal chat feedback accepted (wb-cli, Grok review ctx_f7126f1331ee). Both terminal chat modes open the same reviewed feedback form through /feedback. Live chat keeps its draft, reviewed preview and agent event cursor while a scoped thread renews owner and scope leases. The end-to-end fake gh test exercises public notice, exact review and confirmation. It verifies the planted-secret refusal starts no gh process and the clean case makes one simulated issue with the reviewed bytes and pinned destination. All 14 focused tests passed. The parser catalog, CLI reference, native and shared Help, and sealed Admin assets were regenerated.

Local HTTP token and browser admission accepted under decision 25 (wb-trust, Antigravity review ctx_1042d3847fca, coordinator self-review of the revision). The pending launch map stores only SHA-256 proof digests, with one use, expiry, and a rotation fence. Browser cookie verification is constant-time, and the scoped composer event stream shares authenticated browser transport. Windows Clippy, 175 focused tests, loopback scoring parity, Mac and Linux cross-target Clippy, and Admin tests passed. CLI and browser Help and sealed Admin assets were regenerated. The installed Windows browser journey remains pending for Phase 5. Native macOS testing on Mac Neo and native Linux socket and ACL runs also remain pending. The 2 lightweight installer fixture failures matched signed base a49f48557 at the native runtime self-test before HTTP.

Editor Help preserves the first search typed after mounting. The signed base 5fcff0be6 cleared the query in its passive route-reset effect. The reset now runs in a layout effect before paint. The real editor DOM regression enters the query in the mount task and checks it after passive effects flush. It failed on the signed base and passed with the fix alongside both browser Help cases. Integration evidence: temp/INT-45/editor-query-race.json. The coordinator approved this separate prerequisite for INT-45.

Workbench Help and skills accepted (wb-help, Antigravity APPROVE ctx_f05e3660cb46). The native and shared Help manifests and the Admin and VSIX Help were regenerated. All 71 focused tests and the ordinary coverage gate passed, and extension staging passed above INT-40 with the existing module roster. The five release gaps remain tracked with owners in fixtures/split/workbench_help/coverage.json: Decision 25 HTTP trust qualification, remaining live Explorer and hook administration Help, enforced read-only Help chat with children refused and 20 attempted-edit trials, editor and terminal release instruction pickers, and remaining Decision 18 CLI equivalents. The reviewer follow-ups are the dead Engine guide button, duplicate Brief activity entries, the full Phase 4 ranking matrix and deferred guides, and a direct negative test for the Admin Markdown renderer.

Private child MCP route accepted (wb-native, Antigravity REVISE ctx_a05ce98e35b8 and coordinator revision review msg_5c0405047063). The private route is bound to the attested coordinator and live parent. Each drain pass terminates the outer job, retained coordinator leaf and coordinator independently. Stopped requires confirmed drainage of the outer job, coordinator and every child. I2 lifecycle and child fixtures and types were regenerated. All 18 focused tests passed, including 20 fake-vendor cleanup trials. Installed vendor loading and verbatim executable paths remain unqualified.

Feedback custody and VS Code feedback accepted (wb-cli and Copilot; Grok REVISE ctx_d144d72b9f68 and ctx_db8f24881ed1, Antigravity REVISE ctx_a05ce98e35b8 and APPROVE ctx_15bd2a331efd). The per-user owner-private digest record and submit lock cover standalone and chat feedback and the VS Code owner. The record is persisted before dispatch. Current review and digest confirmation is one use, pre-delivery refusals leave no digest record, and Close cancels lease renewal while bounded delivery settles. The browser helper refuses the VS Code feedback frames. All 21 native tests passed with fake gh, including owner disposal, exact repeat confirmation, and 20 Windows cleanup trials. The full VS Code suite had 1082 passes and 2 skips. I2 and Help were regenerated and checked. Help coverage verified 279 mappings and six controls with five tracked gaps. Review follow-ups: confirm the deliberate seven-day retention of confirmed, rate-limited and rejected digests, and address composer requests timing out on a panel during slow feedback delivery. The review also noted that an empty lockfile can remain after a pre-delivery refusal.

Combined Workbench adapters and sign-in checks accepted (wb-help; Grok ACP APPROVE ctx_6d74c961c3ad, Codex REVISE ctx_436a5b2f79d9, and combined APPROVE ctx_69b0e6d60e02). The explicit client picker probes only supported Claude and Codex status commands, and admitted Send uses the launched session handshake. Sign-in labels contain no account details. The merged host retains the ACP SignInRequired arm, Codex frame, tick, interrupt and route handling, the private child drain changes, and the INT-41 feedback authority. The native adapter tests passed 54 core tests, one browser helper test, and three fake ACP tests. The child selection passed 18 tests including all 20 Windows fake-vendor cleanup trials. The Admin suite had 337 passes and 2 skips. The VS Code suite had 1082 passes and 2 skips. CLI reference, Help, I2 lifecycle cases and the Admin bundle were regenerated. The explicit picker action is covered by the published client guide and the merged 280-entry Help roster. Live vendor qualification remains pending, and Grok and Antigravity production Send remain unavailable. rustfmt applied to crates/airkctl/src/workbench/acp.rs, crates/airkctl/src/workbench/host.rs, crates/airkctl/src/workbench/host/tests.rs.

INT-47 recording issuer clients and INT-49 feedback Stop are held for one revised patch assigned to wb-native as WB-2-RECORDING-BRIDGE. The applied INT-47 state is preserved in the named stash wb-integ hold INT-47 recording issuers pending WB-2-RECORDING-BRIDGE (0e1d58a09a714ed6637d8cda15c29382167d9985, based on ffb19ee20309f42a833c8a2ed6ed5a586c21332f). Integration evidence: temp/INT-47-recording/feedback-transport-overlap.json. The combined revision must carry feedback replies through the I2 owner path, preserve the bounded 40-second Submit and exact INT-41 custody, and admit correlated Stop and Close while delivery is active.

Decision 26, browser turn recording (user, 2 December 2026, Antigravity review ctx_a65f9e5186d1): record browser-started turns like VS Code and terminal turns. Bind the recording internally to the OS-attested user-started helper and retained live Admin selection, within the HTTP authority of decisions 24 and 25. Sub-agents stay off for browser turns. Implementation is assigned to wb-native and remains pending.

Scoring follow-up accepted (wb-scoring, Antigravity APPROVE ctx_61a728a81faa). The owner CLI exposes scoring status and sends revision- and profile-bound acquisition commands through private I1. I2 refuses owner scoring commands and preserves ordinary searches for scoring, and the browser scoring route is read-only. The hook-only Focus ranking and receipt-identity corridor was removed with no remaining callers. Existing explicit Focus, Context and Answer paths retain their predecessor owners. Full-feature Clippy and 21 proof and owner tests passed with the verified static ORT and MiniLM inputs. All five private-service scoring and hook journeys and 37 packaging tests passed. The merged CLI reference, native and shared Help and sealed Admin assets were regenerated, and coverage checked 287 mappings with zero errors and five tracked gaps. Review hygiene follow-ups: stage and verify only the 12 pinned export inputs and reject substituted or unexpected files. Regenerate Help from the merged sources when Help changes land together, verified for this integration. Real scoring acquisition and Windows CUDA W8 and D3D12 WebGPU W4 qualification remain pending the exact exports, provider builds and a signed candidate.

User request, 2 December 2026 (msg_9a59d04924f1): after all UI surfaces are integrated and before Phase 5 builds the installer candidate for manual testing, a Codex gpt-6.2-astra seat will review browser Workbench and Admin, VS Code Workbench and management, and terminal chat against the Workbench mocks and design recommendations v2. It will commit a feature, control, layout and state inventory with source references and screenshots, then have the visual fixes reviewed under decision 18 parity and the recorded design decisions.

Browser feedback accepted (wb-browser, Grok APPROVE ctx_d379320d6542, coordinator wire-shape approval for workbench.feedback recorded in msg_2546d9f42a09). The project-scoped HTTP operation supports form, prepare, request_review and status against the retained helper generation. The helper console shows the exact public preview, checks its foreground ownership, and requires a fresh typed challenge and F8. Duplicate confirmation stays inside the console and uses the existing owner-private digest record. The tracker remains pinned and every delivery test used fake gh. I2, I3, semantic cases, Help and the Admin bundle were regenerated and checked. All 30 native tests passed. The full Admin suite passed 338 tests with 2 skips. The shared UI suite had 221 passes. The Plus-menu test fails identically on the signed base 815697786 because its expected list omits Agent facts…. Owner: shared UI. The packaged foreground-console journey remains pending for Phase 5.

Scoring Help HTML guard regression fixed (integration self-review, owner airk-mcp::help). The full VS Code run on signed INT-51 641ae6875 failed the Explorer Help route and applicability test because the scoring article presented an angle-bracket directory placeholder that matched the existing HTML guard. A two-commit comparison using the unchanged builder and assertion passed on 12ea59d59, first failed on INT-50 8e869d50a and failed identically on INT-51. The authored topic now describes the directory argument in prose, preserving the exact CLI command and the guard. Native and shared Help and the Admin bundle were regenerated. All 16 native Help and both I2/I3 parity tests passed. The full VS Code suite passed 1082 tests with 2 skips and zero failures. Evidence is in temp/INT-50-scoring-help/two-commit-bisect.json and int51-reproduction.json.

Workbench recording and feedback bridge accepted (wb-native WB-2-RECORDING-BRIDGE, Antigravity APPROVE ctx_c5612f994cc0 building on recording-client approval ctx_a65f9e5186d1 and Grok feedback Stop approval ctx_1a8246f35179). Native terminal and editor turns use the W4 recording issuer. The correlated I2 feedback reply keeps the 40-second GitHub CLI command budget and allows Stop, CloseOwner and I2 EOF while admitted delivery settles. The original dispatch digest, duplicate confirmation and receipt stay under the INT-41 custody rules, and browser feedback retains INT-51 console confirmation. All 53 native tests passed, including 20 Windows process-tree cleanup trials. The 72 focused VS Code checks passed. The full VS Code suite had 1087 passes and 2 skips, and Admin had 338 passes and 2 skips. Regenerated I2 schema, lifecycle vectors and TypeScript were byte-identical. Self-spawn and repository checks passed. This commit covers all 15 paths in the superseded INT-47 stash 0e1d58a09a714ed6637d8cda15c29382167d9985 and replaces the INT-49 patch. The verified post-commit stash drop and path check are recorded in temp/INT-52/integration-receipt.json. Installed-pair qualification and Decision 26 browser turn recording remain pending.

Browser turn recording accepted under Decision 26 (wb-native, Grok APPROVE ctx_fc2e8d2c821b). The service matches the OS-attested helper process and its live generation to a private recording connection and binds each confirmed Prepared claim to the retained Admin selection and enabled whole roots. The recording attempt has a two-second budget. Typed refusals leave ordinary Send under its existing checks, and browser sub-agents stay off. No new HTTP authority was added. The three-way apply onto signed INT-52 583919826 used identical reviewed preimages and postimages in the three shared paths, and preserved the scoring Help fix. The native emitter reproduced the reviewed I1 vectors, and I2 and I3 checks passed. All 58 native tests passed, including 20 Windows process-tree cleanup trials and the INT-52 slow-feedback Stop and Close test. Admin had 338 passes and 2 skips. Formatting, scoped Clippy, self-spawn and repository checks passed. Installed browser-to-hook qualification remains pending for Phase 5.

Scoring signing authorized (user, 2 December 2026): the user authorized pushing to GitHub and running the release workflow that signs the scoring qualification package so the manual-test installer includes signed scoring. Preparation: wb-build WB-5-SCORING-SIGN; the coordinator runs the push after confirming the exact ref. No release, Marketplace or package publication is authorized.

wb-build WB-5-SCORING-BUILD built both pinned Windows ONNX Runtime providers (CUDA SM 86 and Dawn D3D12), exported the Qwen CUDA W8/FP16 and WebGPU W4/FP16 profiles, and passed both unsigned service-only smoke tests on the RTX A6000. Evidence: temp/wb5-scoring-build/REPORT.md in wb-build. Antigravity review is pending.

Windows scoring build tools accepted (INT-54, wb-build WB-5-SCORING-BUILD, Antigravity APPROVE ctx_993ad59da747). The committed sources include the maintained provider and export tooling, pinned lockfiles and frozen smoke fixtures, and the ignored, opt-in Windows service smoke selector. Cargo regenerated the reviewed lockfile additions on top of the current branch. All four exporter tests and scoped Clippy with workbench-scoring-smoke passed. Git status and the ignore check verified the staged roster contained only the 23 reviewed paths. The provider build and unsigned smoke evidence remains in wb-build temp/wb5-scoring-build/REPORT.md. Follow-ups from review: automate the post-configure Dawn archive SHA-256, DEPS digest and 19 dependency commit checks in provision_windows.py. For an intentional re-export, update smoke-profile-inputs.json with the new expected digests alongside independent output verification. Signed installed-image qualification is pending. rustfmt applied to crates/airk-service/src/service_runtime/workbench_scoring/mod.rs. The smoke module uses a standalone test attribute plus the same Windows, architecture and feature conditions, so the repository scanner recognizes the test-only scope after formatting.

Workbench surface closure accepted (INT-55, wb-cli WB-4-SURFACE-CLOSURE, Antigravity APPROVE ctx_5f5c71c8b8ae). The direct owner CLI project command returns the authenticated browser project description and typed refusals. The full-draft preview preserves the Core packet, edits, history, skill and omissions without acquiring Send authority. The one-shot picker discloses that child control is unavailable. The live loopback fixture checks exact CLI, I2, browser and MCP reads, the five advertised MCP tools and their native aliases, and scoped record disclosure. Fifteen CLI tests and eight combined-read tests passed, covering both reviewed read selections. CLI catalog and reference, native and shared Help, and the Admin bundle were regenerated and checked. Help coverage has 293 mappings, zero errors and five tracked gaps. Review follow-ups: assess a separate project-description read deadline if the shared two-second deadline truncates large or slow catalogs. Preserve every field if a compact human output is added alongside the current pretty JSON. Phase 4 remains open for interactive CLI draft and skill controls, source-open witnesses, exact subset export, and per-action installed and mutation qualification.

Workbench scoring retirement accepted (INT-56, wb-scoring WB-4-SCORING, Antigravity APPROVE ctx_8ec22da6f7f4). The product service keeps ordinary retrieval without starting predecessor stage owners. Find and Related use native retrieval ordering, and scoped ordinary Answer retains its worker authority. VS Code scoring settings and acquisition stay owner-only, with native confirmation and a local folder picker. The browser uses the existing read-only scoring status. All eight native journeys and 22 UI checks passed. The merged Admin bundle, Help and I2 and I3 contracts were generated and checked. Remaining private evaluation and worker protocol callers stay tracked. Authenticated scoring, scored-result presentation and installed qualification are pending. The combined Answer test reproduced the same failure as signed base 7fc5e5b74 (identical exact-text assertion and gathering elapsed_ms cause on signed base). The stale public gather_context assertion and missing gathering-stage elapsed_ms normalization are tracked by wb-scoring in INT-57. The container inventory reported the same two failures and missing-file lists on the signed base and candidate. The container build owner retains the Admin import and Rust fixture census follow-ups. rustfmt applied to crates/airk-cli/tests/combined_reads.rs, crates/airk-kernel/src/agent_assist/find.rs, crates/airk-service/src/service_runtime.rs.

Decision 27, scoring signing branch (user, 2 December 2026, Antigravity review ctx_83dcb4c108bb). The release workflow signs the scoring qualification proof on protected staging, with Sigstore SAN github-release.yml@refs/heads/staging. Admin-only pushes require linear history, no force push or branch deletion, and local sign-off verification. Extend the Windows code-signing Azure environment to staging. wb-build owns the workflow, rulesets and environment, and wb-scoring owns proof production. No release, Marketplace or package publication is authorized.

Decision 28, signed scoring in the manual-test installer (user, 2 December 2026). The installer for the user's manual test waits for signed scoring.

Combined Answer parity baseline cleared (INT-57, wb-scoring, coordinator self-review msg_2a11341a821d). The comparator normalizes only typed gathering stage elapsed_ms after Core validation. The regression varies elapsed time and independently changes a passage count to prove that the count is still compared. The live journey compares complete CLI and native-pipe replies for both combined reads. Its public MCP leg checks the airk_answer UNKNOWN_TOOL refusal under decision 8 instead of calling the removed gather_context name. Both the live combined Answer journey and the timing regression passed, closing the accepted INT-56 baseline failure. rustfmt applied to crates/airk-cli/tests/common/parity/context.rs.

Decision 29, scoring qualification runner (user, 2 December 2026). The user's RTX A6000 PC runs the staging GPU qualification in an ephemeral self-hosted runner restricted to github-release.yml@refs/heads/staging. The user starts it interactively under their own account and removes it after use. Public forks and pull request jobs cannot reach it. wb-build owns this step.

Installer clean break accepted (INT-58, wb-install WB-4-CLEAN-BREAK, Grok REVISE ctx_2fffe455e991 and APPROVE ctx_e06d999355b1). Fresh setup requires predecessor removal to settle and starts with empty catalog Genesis. The first index requires explicit review. Editor sessions, saved scope and local history use the verified installation identity even when binary paths and bytes match. The hardened installer fixture uses a verified private desktop and a kill-on-close job. All eight isolation cases passed, including the missing-desktop and missing-kill-on-close negative controls. All eight native cases and 131 packaging and installer-source tests passed. The editor selection ran through the same private-desktop job runner with 90 passes and 2 skips. Follow-ups remain with wb-install. Add JOB_OBJECT_UILIMIT restrictions to the fixture job and replace path-based remove_dir_all after the Windows purge root pin with handle-relative deletion. The signed installed-pair qualification journey is pending.

Management parity foundation accepted (INT-59, wb-help, Antigravity APPROVE ctx_7ee7ef5c433b). The reviewed audit tracks 84 surfaces across 14 dependency-ordered packets. Rows 61 (live recovery), 94 and 114 (native browser launch and installed editor command), 166 (clipboard and save interaction), and 244 (window owner-watch loss and installed editor delivery) retain separate qualification requirements alongside those packets. Explorer retirement remains open. CLI and I2 preserve paired browser custody and native usage responses. Browser and VS Code management retain native observations, retry state and complete or selected JSON and Markdown exports. The VS Code merge also retains scoring action receipts in the in-memory management journal and refreshes scoring authority from the native status read. Both reviewed embedded-inference Windows loopback journeys passed with verified static ORT and MiniLM. Five CLI/I2 semantic checks, one I3 check, 71 Admin tests and 32 focused VS Code tests passed. Native semantic fixtures and the sealed Admin bundle were regenerated and verified. The audit's Markdown hard breaks use equivalent backslash syntax.

30 · Shared-memory GPUs. 2 December 2026, user. Windows GPUs that share system memory (unified memory) are supported for Qwen scoring through the WebGPU profile, with a memory fit against the shared budget and a safety margin and plain-search fallback when it does not fit. Marked unverified until qualified on such hardware. Owner: wb-scoring.

Management runtime parity accepted (INT-60, wb-trust WB-MGMT-RUNTIME, Grok APPROVE ctx_48ba26d237b7). Windows evidence covers rows 129, 240, 241, 242, 243 and 246: explicit and default MCP detail against native and framed editor responses, resident election and restart, setup resume custody, the distributed PDF worker and original page citations, finite one-shot and silent hook operations, and exact tool-shell bytes. Eleven live runtime and five owner tests passed with the verified static ORT and MiniLM in build children. The existing authenticated Admin Answer comparison reproduced the same assertion on the signed baseline, which contained every non-timing candidate difference. The base-only record-use cause mismatch came from ordering by different record digests. All four responses retained the same uses when bound to the original record slots. The original equality assertion is unchanged. Raw evidence and the order comparison are at temp/INT-60/answer-comparison.json and temp/INT-60/answer-record-use-order.json. It predates INT-51 (641ae6875) and wb-scoring owns the fix. The shared UI Plus-menu assertion still omits Agent facts; its failure text is identical on the signed base. Admin passed 264 tests. The VS Code diagnostics on this historical baseline were closed by INT-70. Prior evidence remains in temp/INT-60/editor-baseline-comparison.json.test.ts and workbenchFormDraftHost.test.ts. Both runs stalled after the matching timeout. Only the owning test child was stopped in each run, and the other selected cases reported normally. Both logs and the exact failing names are in temp/INT-60/editor-baseline-comparison.json; the affected owners are the VS Code Workbench client lifetime and draft host. Admin assets were rebuilt and verified with no tracked change. The earlier hardened setup fixture and the new native tests cover disposable Windows state. Signed installed journeys and macOS and Linux qualification remain open.

31 · Interactive console. 3 December 2026, user. airk workbench with no subcommand opens the interactive terminal console (explicit form --console); airk workbench --web opens the browser Workbench; the console replaces airk workbench chat; one-shot airk workbench subcommands remain. The console uses the existing host, adapters and records with explicit human Send and permissions under the decision 2 rule, and ships before the manual-test installer. Plan: docs/Workbench-v2/design/alt-airk.md. Owner: wb-cli.

GitHub staging setup (coordinator, 3 December 2026, under decisions 27 and 29, user-granted admin:org gh scope): created repository rulesets 28636932 (AIRK staging admin access: creation and update, repository-admin bypass) and 28636936 (AIRK staging integrity: deletion, non_fast_forward, required_linear_history, no bypass) for refs/heads/staging, verified by readback including effective rules; added deployment branch policy 69312337 (staging, branch) to the native-signing environment beside main 63071296, with the environment policy and protection rules unchanged on readback. The A6000 runner group creation was refused by GitHub (HTTP 400) because refs/heads/staging does not exist yet; nothing was created; it follows the first staging push. No code was pushed.

Workbench console design accepted (INT-64, wb-cli; coordinator reviewed the images and options, and the user decided the opening commands). The maintained renderer and README accompany the seven reviewed 1360 × 820 mocks. CheckOnly rendering, image hashes, dimensions and local links passed. The reviewed detail extends Decision 31 and reconciles the earlier CLI parity and binary-name decisions. Implementation and manual installer qualification remain pending.

32 · One CLI tree. 3 December 2026, user. With the airkctl to airk rename (decision 19), general commands become top-level airk commands using the project-aware canonical operations, merged with the older index-level duplicates (no duplicate command names remain; --index narrows scope): search, find, related, trail, index status/pause/resume/watch, records (list, show, trace, settings, reopen), settings, scoring, service status, help, feedback. airk workbench keeps the console (default), --web, clients, preview, send and the agent child commands. One break of command lines, no compatibility aliases (no installed base). Owner of the command map: wb-install; implementation with the rename after the console lands. The user's original console exploration is preserved byte for byte as docs/Workbench-v2/design/alt-airk.original.md (SHA-256 F54779DB84480F9D225429F0511387DD38F2EF4427F018A8714F8C57F9A9ED12); the input remains in place. The repository checker skips Markdown links only for that historical file because its original assets/ images are absent. Staged whitespace passed on the maintained paths. Original whitespace was retained in the verified archive.

Clean-break hardening accepted (INT-61, wb-install WB-4-CLEAN-BREAK follow-up, Grok APPROVE ctx_22edb4e27f2b). Both INT-58 follow-ups are closed. The private fixture job applies Windows UI restrictions (0xE9), and Windows purge traverses and deletes by retained handles. The missing-restrictions negative control detected the weakened job. The junction replacement test preserved the displaced directory and protected target while emptying the pinned root without changing its identity. Nine isolation, seven native and 22 packaging tests passed. Populated reinstall and uninstall resume passed through the hardened runner with the pinned Inno compiler, private desktop, job and silent flags (temp/INT-61/inert/receipt.json). The overlay was preserved and restored after signed INT-64. The restart interrupted compilation before a test result, so only the unfinished native selection and packaging checks were run after recovery. Installed and cross-platform qualification remain open.

Realistic Workbench terminal mocks accepted (INT-72, wb-help, coordinator full-size review). The nine reviewed PNGs show seven dark terminal states, a light outgoing preview and an 80-column narrow view. The maintained PowerShell renderer reproduced all nine files byte for byte on Windows. The design links the images and includes palette and rerendering instructions.

33 · Scoring build runner. 3 December 2026, user. The staging signing workflow's Windows scoring build also runs on the user's RTX A6000 PC, as a second one-job self-hosted runner label (airk-wb5-a6000-build) in the same staging-only group as decision 29, started by the user, with the same restrictions and cleanup. Standard hosted Windows runners lack the disk (14 GB) for the dual-provider build. Windows code signing stays on GitHub-hosted runners. Owner: wb-build.

34 · CLI output and names. 3 December 2026, user. With the one-tree cutover (decision 32): merged commands emit the full native tool envelope and --json becomes --output json (one clean break); airk settings show and airk settings project <view>; airk records show <class> <id>, with raw read and trace kept; project-wide index pause and resume and cross-index record listing refuse with a typed message asking for --index in the first release, with project-wide support tracked as follow-up. Coordinator, from the map review: --project means the catalog project ID only and --service-project keeps the registration binding. Review: Codex ctx_eabbdaa11b70. Owner: wb-install.

Shared Workbench exports accepted (INT-62, wb-cli WB-MGMT-EXPORTS and surface follow-up, Grok REVISE ctx_6bd30b12575c then APPROVE ctx_f420ca3df191). One bounded Rust projector renders retained evidence, records and catalog pages as JSON or Markdown, preserving typed refusals, cursor chains, ordered row provenance and disclosed omissions. The browser feeds the reviewed INT-59 original page envelopes into the projector and retains the earlier loaded-page and filtered-row exports for legacy sessions. VS Code keeps management retry and formatted observation exports alongside native shared exports. Twelve complete and selected cases compared exact bytes across live browser HTTP, framed VS Code Invoke and CLI. The CLI edits the current draft through native revision checks, reads shipped release skills, binds citations to their dated source witness and gives project describe a five-second reply deadline. Three live journeys, 12 CLI, two Core, 264 Admin, and 50 focused VS Code tests passed. CLI reference and catalog, native and shared Help, I3, and sealed Admin assets were regenerated and verified. The validated overlay was preserved across the prioritized terminal mock commit and restored byte-identically on that disjoint parent. Installed and cross-platform qualification remains open.

Scoring staging signing chain accepted (INT-63, wb-build, Antigravity APPROVE ctx_83dcb4c108bb and Grok APPROVE ctx_6a34ecf2176d). Decisions 27 and 29 bind the verifier to the protected staging workflow and exact hosted signing invocation. The bundle-only workflow retains the hosted Windows Authenticode signing job and funnels the admitted A6000 qualification job through same-attempt artifacts, a pre-job receipt and a 200 GiB D-volume floor. The local DCO gate, seven Python regressions, seven synthetic verifier tests, workflow and runbook checks passed. The operator runbook checked locally is the reviewed revision in wb-build temp/wb5-scoring-sign/PLAN.md (SHA-256 96F69082CDCA63E4431CE369A2F600F533679A4435D1BC5F88C853532FB5F687). Follow-ups cover the revision for decision 33's build runner label and group, success-gating the qualification job after signing, the reviewed production build and qualification entry points, and live organization runner-group readback. This local commit changed no GitHub settings or refs.

Workbench export command roster corrected (INT-62 follow-up, test-only self-review). The full editor baseline at signed INT-63 exposed a stale independent expected roster after INT-62 added airk.workbench2.exportRecords. The expected list now includes the reviewed registered command. The focused Explorer parity suite passes, and this failure is excluded from the remaining Workbench history and draft fixture diagnostics.

Management scope accepted (INT-65, wb-native, Codex REVISE ctx_7478edf43798 then APPROVE ctx_ebac7eb3e095). Rows 54, 80, 109 and 113 preserve the confirmed WindowScope, complete native and browser scope reads, exact live write-folder custody, actual owner-exit cleanup and ordered workspace defaults. Stored defaults are whole indexes and index sets. Subtree restrictions apply per window. Eleven native Windows cases passed with matched test-owned images, 266 Admin and 222 shared UI tests passed. The Plus-menu expectation now includes Agent facts and closes the earlier shared UI failure. The VS Code diagnostics on this historical baseline were closed by INT-70. The Admin bundle, CLI Help and I3 were regenerated and verified. The native test merge keeps the management runtime and the Windows scope fixture under one combined_reads module. Installed journeys, repeated helper teardown and installer qualification remain open.

User decision 35 (3 December 2026): NVIDIA CUDA and cuDNN and Windows SDK (DXIL) libraries never go into GitHub Actions artifacts. Only AIRK's own service and client binaries are transferred to GitHub for Windows code signing; the vendor libraries stay on the A6000 PC and are added back locally by the qualification job and the installer build. Model weights are downloaded from AIRK's Hugging Face account as the primary source, with GitHub Releases as the backup. Developers who clone or fork the repository provide their own build tooling. Owners: wb-build (workflow and transfer), wb-scoring (acquisition sources).

User decision 36 (3 December 2026): scoring ships unverified on macOS, Radeon (WebGPU) and shared-memory GPUs and is allowed to run there, working or not, as best effort; fuller testing on Mac and Radeon comes only after a full release. No macOS qualification lane or Mac runner is built now. Scoring on those targets runs labeled unverified; model files must still match the signed pinned digests from the approved sources. Supersedes the per-target refusal for unqualified profiles in the scoring contract. Owner: wb-scoring.

Clarified 3 December 2026 (user): scoring is never disabled, hidden or put behind an extra opt-in because a target is unverified; unverified targets get the same defaults as verified ones and differ only by the unverified label. Fallback to plain search happens only for real failures (digest mismatch, model absent, memory fit, runtime error). The same applies on Windows: decision 28 is superseded, and the manual-test installer no longer waits for signed scoring; it ships with scoring enabled and labeled unverified on Windows too, and the signed staging run follows later.

Decision 37 · Saved queries and read plans. 3 December 2026, user. Saved search queries and reusable read plans are two new record classes in the existing Workbench records store, with the same retention, access and v2 export and import as other classes; one new persisted format, no new store, no migration from the old Explorer store. Owner: wb-install (WB-MGMT-RECIPES).

Decision 38 · Partial-scope Status refusal. 3 December 2026, coordinator under the user's overnight authorization. Corpus Status and Diagnostics on a partial source scope refuse immediately with scoped_read_unavailable on every transport; member_deadline_exhausted is reserved for real deadline exhaustion. Owner: wb-trust (WB-MGMT-EVIDENCE).

I4 test isolation accepted (INT-68, wb-trust, Antigravity REVISE ctx_d19d8e46baf7 then APPROVE ctx_17bedc8ba1a8). Windows debug fixtures fence paths to a verified disposable I4 root and refuse native LocalAppData discovery after selection. The fixture verifies companion images, signer, location custody, process drain and explicit shutdown. Three feature-on cases and one normal-image refusal passed with both Clippy scopes. Local release builds compiled the service, airk and installer with the fixture feature requested, and all three lacked the I4 test selector and its symbols. The fixture supports the AGENTS and SERVICE comparisons.

Decision 39 · C: disk floor. 3 December 2026, coordinator under the user's overnight authorization. C: keeps at least 107,374,182,400 bytes (100 GiB) free for the OS and service during builds and campaign jobs; D: keeps its existing 214,748,364,800-byte floor. Large jobs record both volumes, refreshed shared reservations and measured peaks.

VS Code baseline repair accepted (INT-70, coordinator test-only review). INT-58's verified-installation history boundary invalidated the two old Workbench fixture setups. The fixtures now use an admitted installation and the once-unbounded test wait has a deadline. The full default npm VS Code run passed 1095 cases, with zero failures or cancellations and the two existing skips. This closes the known Workbench lifetime and draft fixture failures. From INT-70 onward, every VS Code failure blocks acceptance.

Decision 40 · Scoring batch and priorities. 3 December 2026, coordinator under the user's overnight authorization. The A6000 resident run showed CUDA arena exhaustion at maximum batch (fixed by capping batch to the measured fit and chunking larger requests) and D3D12 WebGPU above its latency and memory limits at maximum batch (recorded as a noted gap under decisions 23 and 36; WebGPU still runs labeled unverified). Installer order: acquisition from Hugging Face with GitHub Release fallback, offer without signed proof, then scored-result presentation. Owner: wb-scoring.

Workbench interactive console accepted (INT-78, wb-cli, Grok REVISE ctx_6451bdc958b6 and ctx_dc4ac67cae23, coordinator revision review). Decision 31 opens the console with airk workbench or --console, retains --web and removes the old chat command. It preserves human Send, permission choices, records, dated citation witnesses, exports and exact window scope through canonical operations. Foreground POSIX terminal support includes scoped reads and inert previews. The revised feedback process test exercises the typed non-TTY refusal, and the stopped-service and empty-catalog paths show the service start command. All 41 CLI and four native parity cases passed, and the full VS Code suite passed 1095 with zero failures. Windows and both cross-target Clippy scopes passed. Installed terminal qualification and POSIX live agent ownership remain pending, with WB-2-POSIX-HOST owned by wb-native.

Management service accepted (INT-67, wb-records, Codex REVISE ctx_5994f319dd8f then APPROVE ctx_ec053c1e5775). The editor retains the original retry preparation and result across Refresh and navigation and refuses a replacement while its outcome is unresolved. Browser and editor both preserve native refusal and delay fields. The packager and update loader admit the two exact management modules. The live receipt regression and seven native storage cases passed. The rebuilt Admin suite passed 267 and focused VS Code passed 45. Row 57 remains open with wb-records for native project or job log scope and a positive native management retry delay. The separately signed I4 fixture from INT-68 provided the isolated test state and has no changes in this commit. The merged retry-history test now supplies the WindowScope subscription required by INT-65. The packaging suite reproduced the existing Workbench export allow-list error on the signed parent and no other errors, with INT-83 owning the fix.

Decision 41 · Screen-context evidence origin. 3 December 2026, coordinator under the user's overnight authorization. EvidenceDraft and attachments gain a closed screen_context origin (supported read operation plus captured read_scope_id) for map summaries and covering-test results; existing source origins keep their wire shape; same draft, redaction, trim, decision 5 cap and attachment hash; refused at Send if the read_scope_id no longer matches the admitted scope. Owner: wb-hooks (rows 50 and 184).

Management AGENTS accepted (INT-69, wb-hooks, Grok APPROVE ctx_68ac7e7b0296). The coordinator's row 112 decision retires the legacy hook session store. The Workbench records owner now provides the scoped roster and exact reviewed removal, preserving the sequence head and rejecting stale or cross-session inputs. Management retains typed native payloads, explicit sign-in and owner policy gates. Forty-three native cases, eight focused parity and Help cases, and both live comparisons through the integrated INT-68 I4 fixture passed. Admin passed 267 and shared UI passed 223. The VS Code suite passed 1097 with zero failures and cancellations after INT-70. The Admin bundle and Help were regenerated and sealed. Row 131 and installed journeys remain open. The packaging suite reproduced only the Workbench export allow-list error on the signed parent, with INT-83 owning the fix. rustfmt applied to crates/airk-service/src/service_runtime.rs, crates/airk-service/src/service_runtime/agent_hooks.rs, crates/airk-service/src/workbench_records/reads/tests.rs, crates/airkctl/src/cli.rs.

Disk cleanup, 3 December 2026 (coordinator): removed five verified, user-owned, unused disposable copies under wb-build (target/wb5/dual, two unsealed scoring runtimes, two dry-run node_modules), reclaiming 5,599,903,744 bytes on C:; C: free 849,458,032,640 bytes, above the 100 GiB floor.

Decision 42 · Scoring host memory admission. 3 December 2026, coordinator under the user's overnight authorization. CUDA scoring host memory peaked at 11.73 GiB on the A6000. Fixed host-memory caps (6 GiB, 8 GiB gate) must not disable scoring (decision 36): host memory is reduced where cheap and admission checks currently available physical memory with a safety margin, falling back to plain search only when it does not fit; the measured peak is a noted gap. Owner: wb-scoring.

Management Evidence accepted (INT-82, wb-trust, Antigravity REVISE ctx_25dc17010e51 then APPROVE ctx_e3d913e769f3). Browser and VS Code carry the cited source bounds and original publication through the retained WindowScope, and refuse stale or crossed-project reads. Decision 38 supplies the immediate scoped_read_unavailable refusal for partial corpus Status and Diagnostics on every transport. All 32 I4 cases were compared across owner I1, CLI, editor I2 and authenticated browser I3 on the diagnostic run. The first run expired before sending a native read and returned no full receipt. With backtraces enabled, the full comparison passed with the same scope, assertions and deadlines. The initial deadline failure did not recur and its cause remains unconfirmed. The 373 native unit cases and three UI suites passed (268 Admin, 1102 editor, 223 shared UI). Rebuilt Admin assets matched their sealed inventory. Adding only export.js reproduces a VSIX staging refusal for the new evidenceReads import. Evidence packaging requires exact allow-list entries for evidenceReads.js, evidencePanel.js and evidenceWebview.js before installer staging.

Decision 43 · v1 import archives. 3 December 2026, coordinator under the user's overnight authorization, applying the no-backward-compatibility rule. An existing v1 imports.sqlite3 archive is not migrated: it is refused for writing with a typed reason and recreated as an empty v2 archive; the user re-imports from the original bundle. Owner: wb-install (WB-MGMT-RECIPES).

Management Recipes prepared (INT-93, wb-install, Antigravity ctx_9015463fe277 and ctx_87ec14934ee6, coordinator verification of the exact editor import). Decisions 37 and 43 admit Saved Queries and Reusable Read Plans through the native records owner. The v1 import archive is reset with a typed reason and the v1 database fixtures remain for the independent migration and reset checks. The merge retains Catalog watch, project logs, Run activity and the Help-chat coverage entries. Preparation used the verified Windows human account and default owner listed above, with local tools because AIRK MCP was unavailable in this session.

Decision 44 · Rename layout and scope. 3 December 2026, coordinator under the user's overnight authorization, applying the no-backward-compatibility rule. The airk and airksvc rename is a new installation-layout version (the existing layout version field in the I4 record and C7 manifest, bumped); old-name layouts are predecessors handled only by the INT-58 clean-break path. The mechanical rename covers live code, scripts, tests, fixtures, installers, current docs, Help and README, and excludes dated history (ledgers, closed campaign records, dated analysis, decision rows) by an explicit, reasoned exclusion list. Owner: wb-trust (WB-RENAME-PREP).

Management Impact accepted (INT-92, wb-hooks, Antigravity REVISE ctx_56dc9835c4bf and ctx_82fa3f340323, coordinator revision review). Decision 41 adds the closed screen_context origin for rows 50 and 184 and binds it to the reviewed read_scope_id through preparation and Send. The verbatim display-path test, new-file regression, browser origin labels and fixed native packet budget are retained. The I4 receipt has 25 comparisons, including 16 full native transport comparisons and four byte-identical exports. Six packet vectors, three owner checks and all three UI suites passed (268 Admin, 1110 VS Code, 223 shared UI). Existing Service and Agents module allowances remain intact alongside the exact Evidence, export and Impact module names. The first I4 command was rejected before test selection because this Nextest version treats -j as a second test-thread count. The verified run used --build-jobs with one test thread. The standalone TurnRequest and TurnResult schema and its TypeScript binding matched the merged Rust owner. I2 and I3 were regenerated. The dedicated INT-83 VSIX closure and stage check follows.

Decision 45 · Scoring catalog inputs. 3 December 2026, coordinator under the user's overnight authorization. The manual-test scoring catalog pins each model part by length and SHA-256 with its planned Hugging Face location (iokaio/airk-arbiter-models) and GitHub Release fallback name; local import verifies by length and digest; later publication must upload exactly those bytes and names. The D3D12 WebGPU profile is eligible and labeled unverified, with measured noted gaps (decisions 23, 36, 40). ABI and policy pins come from the reviewed INT-54, INT-66 and INT-73 inputs. Owner: wb-build.

Decision 46 · Linux peer attestation without SO_PEERPIDFD (amended). 3 December 2026, coordinator under the user's overnight authorization, after wb-native found that SO_PEERCRED pids can be recycled before procfs reads. Without SO_PEERPIDFD, a peer is accepted only where AIRK holds independent kernel-backed custody of the process (a pidfd held from spawn, or verified direct-parent custody of inherited console stdio); all other endpoints fail closed with a typed reason. Recording refusals surface as typed gaps and never block Send; children route or helper refusals report the feature unavailable. SO_PEERPIDFD is used when available. Owner: wb-native.

VSIX export import allowed (INT-83, wb-cli, coordinator security self-review). INT-92 already admitted the exact out/workbench/export.js filename in both lists alongside the Evidence modules. This commit adds the reviewed staging and unrelated-import refusal regression. The first full suite found the synthetic parser VSIX omitted the five exact modules declared by INT-92. The fixture now stages those five names, with its strict inclusion checks intact. All 34 packaging cases and the full editor suite (1110 passes, zero failures) passed. The real development stage verified 151 entries and preserved the compiled export module bytes through the sealed inventory. This closes the WB-MGMT-HELP staging blocker. The disposable stage at artifacts/workbench-int83-e27dc04f9d394a0cbd83786acfe1be97 was retained after automatic approval review rejected the validation command containing recursive cleanup. The validation ran without cleanup.

Management Help accepted (INT-85, wb-help, Grok APPROVE ctx_ffa2aaeed2ac). Help before project setup uses the native published guides, exact topics and schemas in browser Admin and VS Code Management. The merge keeps the shared I4 session constructor and exact Service, Agents, Evidence, Impact and export paths. The compiled editor stage retains byte-identical Help with the full module list. The first shared UI run lacked the generated editor Help webview because the editor compile came later in the batch. The full shared UI suite passed after compiling the editor. All 109 isolated comparisons passed (106 successes and three typed refusals) across I1, CLI, I2, I3 and MCP, with a real browser opening the cited guide. The 17 native Help checks, two semantic projections, 21 targeted checks, 34 packaging tests and all three UI suites passed (1110 VS Code, 268 Admin, 224 shared). Installed VSIX delivery and the two-root canary remain open in Phase 6. Read-only Help chat and installed attempted-edit trials are separately tracked. rustfmt applied to crates/airk-cli/tests/combined_reads.rs.

Help chat integrated for preparation (INT-90, wb-native, Grok APPROVE ctx_258379d3c21e). The console, Browser Admin and VS Code prepare a fresh release-guide-only Claude draft, with read-only policy and children disabled in the shared host. The fake-vendor tests cover forbidden tools and crossed authority. The 20 installed attempted-edit trials and real Claude journeys remain open.

Management Boundary accepted (INT-74, wb-native, Antigravity REVISE ctx_c51aed20dbbc then APPROVE ctx_83ef3703e2b1). Authenticated project bookmarks and event replay preserve project-scoped authority, the editor honors the global native execution setting, and uninstall confines deletion to iokaio.airk. Coordinator decision permits links above the owned absolute editor profile. The hook refuses links at the profile and storage boundaries and unlinks nested junctions without visiting their targets. All 17 native cases passed, including the real-browser bookmark. The three uninstall regressions and the isolated staged Windows lifecycle passed. The full Admin and editor suites passed 268 and 1117 cases respectively with zero failures, and shared UI passed 224 cases. Follow-ups cover a negative owner-check test, trailing slash normalization for direct removeEditorStorage callers and own-property lookup for the editor marker. Installed and non-Windows lifecycle validation remain open.

Management scoped logs and retry delay accepted (INT-76, wb-records, Codex REVISE ctx_e88162663810 then APPROVE ctx_8347a23384b9; coordinator wire-shape approval msg_385fb35aee89). The scoped log query preserves exact permits and owner binding at final browser and I2 delivery, and a changed workspace drops the old response. Both clients retain the reviewed native project log and retry responses, including the exact 100 ms native refusal. Row 57's outstanding native project log scope and positive retry delay passed a disposable four-transport comparison. The focused owner and delivery regressions passed, along with 1118 editor and 224 shared UI tests without failures. I2 and I3 artifacts and the Admin bundle were rebuilt and checked.

Impact lint correction. The INT-66 Clippy selection first exposed an items_after_test_module warning in signed INT-92 at 6aacd49f03ad18dd0a9cef931b053c909ad14794. Moved the unchanged test module below the existing helper, preserving the test and production code. Scoped Clippy and the mirrored-response-budget regression passed. The exact producer overlay was preserved as d047202af67763f3d580003a71d711306c28d31f for replay after this correction.

Scoring proof producer accepted (INT-66, wb-scoring, Antigravity REVISE ctx_525c1946765b then APPROVE ctx_ef50a28adcd4). The producer requires separate hosted signing and final build digests, reviewed catalog and release-lock pins, a complete release export input roster and exact measured comparison evidence. Decision 30 keeps unified Windows memory on WebGPU, binds memory class in proof, and requires 6 GiB before reservation, at most a 4 GiB peak and at least 2 GiB headroom. Shared-memory profiles remain labeled unverified. The scoring contract now separates unverified offers under decision 36 from these signed-proof qualification requirements. The unverified acquisition path remains with its reviewed follow-up. All 23 synthetic producer, verifier and core cases passed, along with the container inventory check. The staging signer pin remains intact. Scoped Clippy passed after the separately signed Impact lint correction, and every staged producer blob matched the preserved reviewed overlay. Follow-ups cover the four independent digests and release lock in the workflow, live budget observation and plain-search fallback status, the stale smoke-profile container input, and further producer coverage. Offer work and live signed-model qualification remain separate.

Windows scoring candidate pipeline accepted (INT-73, wb-build, Grok APPROVE ctx_d9fabe3a43c0). Decisions 27, 29 and 33 govern the protected staging flow, one-job A6000 Windows build and qualification labels, and hosted Windows signing. The reviewed adapters build the dual-provider release pair and fence signed-image qualification. The staging workflow passes four independent proof pins alongside the native admission digest. The obsolete smoke-profile container input was removed from the maintained container inventory. All 24 focused Python cases, compile-only Clippy and local syntax and policy checks passed. The review base lacked both native entry points. The resident qualification command and its live frozen-suite evidence remain with wb-scoring, and the workflow fails closed until they exist. NVIDIA, ORT and DXC notices are hash-pinned and need comparison with upstream license text by wb-build. The scoring contract retains the signed Admin successor link after the older path was retired. Decision 35 requires the vendor-free transfer in INT-79 before using this staging flow. No GitHub setting or ref changed. INT-66 now supplies the hosted scoring_qualification example on the integration branch.

Windows scoring dependency notices accepted (INT-75, wb-build, Codex APPROVE ctx_dacf9dc7963b). The 30-pin vendor roster, two independent ONNX Runtime notice pins and SDK-listed x64 DXIL redistributable replace staging-manifest-only notice checks and the tools-directory DXIL. Staging and hosted package verification compare notice and binary bytes against independent pins. All four focused payload tests passed. Both Windows scoring profiles must be requalified against the replacement DXIL. The pinned ORT upstream URLs returned HTTP 404 in review, and the retained pinned source and notice bytes matched. Decision 35 resolves the public Actions transfer question. The vendor libraries must remain on the A6000 PC, and the workflow and acquisition changes are separate follow-ups.

Windows scoring native entry accepted (INT-77, wb-scoring, Antigravity APPROVE ctx_839fb121e540). The hosted producer binds the INT-73 four-field provider receipt to the signed runtime manifest and reviewed inputs. The resident preflight holds the exact mapped image, verifies both signatures offline, authenticates provider and notice files, and checks the compiled catalog before it probes providers. Seventeen native cases, both Clippy scopes and the hosted command help passed. The resident still refuses to produce evidence without the signed-image quality and resource suite. C7 remains open with wb-build: scripts/split_receipts.py rejects the four-field static_ort dictionary from windows_payload.py. Decision 36 lets the manual-test installer proceed with scoring labeled unverified while signed qualification remains pending.

CLI command map accepted (INT-71, wb-install, Codex REVISE ctx_eabbdaa11b70 and coordinator revision review). The command map distinguishes catalog --project from native registration --service-project, keeps the five public MCP names and six private airk-child tools mapped to their owners, and retains workbench child-mcp as a private route. The map and rename plan incorporate decision 34, including full native envelopes, --output json and typed --index guidance where project-wide operations remain open. Parser changes and the rename follow the console.

Decision 35 Windows signing transfer accepted (INT-79, wb-build, Grok APPROVE ctx_8897cda86642). GitHub-hosted signing receives only the exact AIRK executable pair. Qualification and installer assembly restore the pinned vendor libraries and notices locally on the A6000 PC. Model weights remain outside Actions artifacts. The C7 companion closes the static_ort dictionary mismatch recorded in INT-77 by binding the two unused link fields to null in the shared receipt and producer. All 50 focused tests and scoped Rust Clippy passed. This commit changed no GitHub state. The signed qualification run and its proof remain pending.

Management Recording accepted (INT-81, wb-records, Codex REVISE ctx_3976b7fdd794 and ctx_6b612e4bb65b, coordinator acceptance of the revision). Both the submitted and resolved directory may decline recording, and the event opt-out is rechecked across the host exchange. The integration preserves the signed receipt-enabled helper, refuses recording if the settings store is absent, and retains the Agents owner and Help paths. All six policy regressions and the isolated I4 witness comparison passed with canonical reads. The merged Admin (269), shared UI (224) and selected VS Code (78) suites passed. Rows 228 and 232 remain open for installed vendor journeys and bound silence evidence. The separately tracked ancestor-Cargo fixture failure predates the packet and is assigned to wb-records for INT-84.

Hermetic Cargo fixture accepted (INT-84, wb-records, coordinator review). The test selects verified temporary ancestry without a Cargo configuration or workspace, then proves each disallowed configuration still refuses. Production checks are unchanged. The scoped Recording and hook selection passed 43 of 43 including the live I4 comparison. Scoped Clippy passed. The selected temporary root was owned by the verified user and absent after teardown. The known 'Cargo fixture inherits ancestor configuration' failure is retired.

Retirement table and scope cutover accepted (INT-86, wb-trust, Codex APPROVE ctx_e307434080f5). The 84-row inventory records surviving owners and qualification needed before deletion. The editor Review search scope action now opens the Workspace management view with the selected session. Set up an index still opens Index Library pending CATALOG. The full editor suite passed 1120 cases with zero failures, and scoped airkctl Clippy passed.

### INT-87 · Management CATALOG

CATALOG accepted (INT-87, 3 December 2026). Grok REVISE ctx_6afadb968473 and APPROVE ctx_269f4c392ad7. Admin and VS Code now keep project registry and catalog paging separate, prepare configuration and source actions through native owners, and project retained catalog pages into complete or filtered JSON and Markdown. The merge preserves project Logs, Help, Impact, SCOPE and the existing management command routes. Integration added the single reviewed Catalog module name to the exact VSIX packager and update loader inventories after the former refused the compiled import. The packaging and update loader tests also exercise the extra-module refusal. The real browser fixture keeps the descriptor socket open for its reply after the sender half-closes while retaining the reviewed in-page HTTP observations. The old reader reproduced premature EOF under the pinned Node version and the corrected reader passed the half-close control. A development stage verified the emitted Catalog module against its compiled SHA-256.

The merged Admin bundle was rebuilt and resealed. Scoped Windows Clippy, 122 Nextest cases, two isolated catalog journeys, one separately framed recovery case and one isolated three-transport native export comparison passed. The export receipt compares both original and moved-source revisions across each export format and selection. Admin 269, shared UI 224 and VS Code 1120 passed with zero failures. Receipts, exact commands, disk observations and the verified same-human Windows identity are under temp/INT-87. The local fixture ran on the hardened desktop. Installed qualification remains open.

Decision 47 · Publish scoring model parts. 3 December 2026, user. The pinned Qwen scoring model parts (CUDA W8/FP16 and D3D12 WebGPU W4/FP16, about 7.7 GB) are uploaded to Hugging Face iokaio/airk-arbiter-models and attached to a prerelease GitHub Release (tag scoring-models-wb2-r1, not latest, tag on remote main, no code push) as the backup, each verified by downloading back and checking length and SHA-256; the catalog is re-emitted with the Hugging Face revision. No other publication. Owner: wb-build.

Decision 48 · Scoring model is Qwen3-Reranker-0.6B. User decision 48 (3 December 2026): this release ships Qwen3-Reranker-0.6B for scoring instead of Qwen3-Reranker-4B, because scoring now only re-orders already-found results and the 4B download (about 7.7 GB) and host memory (11.7 GiB) are too large. The 4B work stays on disk for a possible later optional profile. Decision 47's upload authorization now applies to the 0.6B parts instead of the 4B parts. Amends decision 23 and the scoring contract model choice; supersedes the 26 November 4B single-stage choice for this release. Owners: wb-build (export, smoke, catalog, publication), wb-scoring (contract, fits, strings).

Decision 49 · Scoring off by default. User decision 49 (3 December 2026): scoring is off by default on every target, and a fresh install downloads no model. The model (Qwen3-Reranker-0.6B, decision 48) is downloaded only after the user opts in, and the opt-in shows a warning that it is a download of about 1.1 GB (show the exact total from the catalog for the user's profile) and may use their GPU. This applies equally to verified and unverified targets, so decision 36's rule still holds: verification status never changes availability; the default is simply off for everyone. Amends decision 36 (defaults) and decision 4-era scoring defaults. Owner: wb-scoring.

Decision 50 · Prepared integration and batched validation. 3 December 2026, user. wb-integ2 (dispatch ctx_70c376cd5bef) prepares approved items as signed, rebased, scoped-checked commits on local prep/INT-n branches. wb-integ is the sole lander and cherry-picks them in order. Each pick gets scoped Clippy, focused tests, check-repo and git diff --check. A batch of three or four commits gets the full VS Code, Admin and shared UI suites, the Rust selections for that batch and I4 where touched. If a batch fails, bisect and fix or revert the cause. A commit that does not apply cleanly goes back to its preparer. INT-82, INT-92, INT-83 and INT-85 are already signed ancestors. INT-94 waits for the 0.6B re-emission. Revised POSIX host precedes the cutover, which lands last.

Pinned crate notices accepted (INT-88, 3 December 2026, wb-build, coordinator review). Prepared source 905ac4cc16b9310d7e495333b0891e6b78a4bae8. The local release generator verified the nine archive and notice pins, using the Apache-2.0 option for CMS and Apache-2.0 for the eight Sigstore crates. Its private output lists 461 packages. Six declaration cases passed. The same inactive asn1-rs-impl test raises StopIteration on the candidate and signed base b2b36eb954ecb2f7f90d92c1283f4e704248974f. INT-89 replaces that test with an active locked crate.

Active license declaration regression accepted (INT-89, 3 December 2026, wb-build, coordinator review). Prepared source 258f5517881726f57e7be5de04bf99456358fa71. The test-only patch verifies the locked DiskANN crate. All seven cases passed, closing the obsolete asn1-rs-impl fixture failure from INT-88. The optional WDDM observer is outside this packet.

Disk, 3 December 2026 (coordinator): C: free fell to about 498 GiB as Cargo targets reached about 1.4 TB across seats (wb-integ 308 GB). Removed the targets of idle seats wb-host, wb-web, wb-records, wb-cli and wb-browser (wb-help partly; one DLL was locked), reclaiming 238 GiB; C: free about 735 GiB. Active C: writers are budgeted at 25 GiB growth each plus the 100 GiB floor. Seats rebuild their targets when reactivated.

POSIX Workbench host accepted (INT-80, 3 December 2026, wb-native). Prepared source bb165224693157cbb8da704d052994dec4ad1cf2. Grok reviews ctx_36b2934bd540, ctx_80f5bd0e9e80 and ctx_ca488e3b513e, then APPROVE ctx_64004e6b528c. Decision 46 as amended requires kernel-backed custody for Linux peers when SO_PEERPIDFD is unavailable. Windows scoped Clippy and all ten focused recording and child-custody cases passed on the landing tree. The prepared macOS arm64 and Linux x64 musl process, IPC and CLI cross checks passed.

The same two Windows assertions failed on the authenticated base and candidate: airk-service service_runtime::agent_hooks::tests::bearing_case_searches_box_inner_futures and airk-mcp local::tests::shared_native_routes_keep_exact_definitions_and_isolate_router_mutations. The first still expects an inline Box::pin at the open-reads search call. The other compares raw descriptions against catalog descriptions with settings requirements. wb-native owns both fixes. Windows logs and the base comparison are under temp/INT-80.

Windows library baseline regressions corrected (INT-80-fix, 3 December 2026, wb-native, coordinator self-review). Prepared source 247510cf3dda48fa9c3f7f65964eba166acbbcfd restores the boxed input future in failure_link.rs after 50bbf8063 and updates the MCP catalog test for the settings-gated descriptions introduced by 9170390c4. Scoped Clippy and both previously failing assertions passed. This retires the long-standing unboxed-future source audit and the MCP catalog assertion recorded in INT-80.

Decision 51 · Browser scoring opt-in relay. 3 December 2026, coordinator under decisions 24, 25 and 49. The browser Workbench Download click in the scoring opt-in confirmation is relayed through the user-started `airk workbench --web` helper, which holds the owner channel, to start acquisition; the request carries only the catalog profile id and the confirmation, the helper re-checks size and profile, and no other HTTP route can start acquisition. Owner: wb-scoring.

Workbench PTY fixture accepted (INT-80-pty, 3 December 2026, wb-hooks, coordinator self-review). Prepared source 385d256bc661df8447c4184c30569659061c8ef5 keeps Linux pidfd polling and observes native Darwin process exit via kqueue. The fixture compares saved terminal modes through the PTY master on Darwin after the session exits. The landed fixture bytes match the prepared Mac Neo and WSL runtime receipts. Local Python syntax and Windows shared-console ownership passed. The preparation Windows library, lifecycle and children selection passed 331 cases with 14 skips.

Scoring series, resident measurement (3 December 2026, wb-scoring). Prepared source 8083f685ce92b8486900f878cac28a4318af8cd8, Antigravity APPROVE ctx_6bae50ec8161. Integrates Windows resident qualification measurements and scoring offer labelling. Scoped Windows feature Clippy with the preparation's synthetic catalog, 22 portable qualification and scoring cases, I3 schema and type checks, staged whitespace and check-repo passed. Native GPU qualification and the signed staging run remain open.

Disk cleanup, 3 December 2026 (coordinator, user request): removed 46 Bearing-era cache and scratch folders under the Orca workspace root (target, temp, tmp, cargo, build, scratch and runtime folders; none were Git worktrees, none held RETAINED-STUDY-DATA markers, all owned by TYAI\tdotn and unused), reclaiming 454.6 GiB; stopped a stale Bearing test service (PID 157772, running from temp-bearing-widen-4 since 1 December, not the user's installed service) and removed its folder (3.5 GiB). The ~600 GiB D: answer-eval-r1 study data and the Bearing worktrees were not touched. C: free about 1,171 GiB.

Scoring series (3 December 2026, wb-scoring). Prepared source 6e45148921c6b5d229e19b5ad91c0ddb380048c0, Antigravity APPROVE ctx_c8d613f530de. Adds CUDA batch chunking and pinned Windows owner-channel acquisition under decision 40. Scoped Windows feature Clippy, 15 native tests, I3 schema and type checks, staged whitespace and check-repo passed. The test used the checked synthetic catalog.

Scoring series (3 December 2026, wb-scoring). Prepared source db7cde70f29254521ccf9a17b95cdd3ecac2eacd, Antigravity APPROVE ctx_c8d613f530de. Checks available physical memory at admission under decision 42 and recovers invalid acquisition cache state. Scoped Windows feature Clippy, 9 native tests, I3 type check, staged whitespace and check-repo passed. The test used the checked synthetic catalog.

Scoring presentation (3 December 2026, wb-scoring). Prepared source e963028e926c6103af6ec5f703a3d7e0494ce978, Antigravity REVISE ctx_f112eb7034f2 and APPROVE ctx_bb6fafa34f46. Scoped Search keeps ordinary results alongside scored passages. Windows feature Clippy, 13 native cases, 10 Admin checks, I3 schema and types, staged whitespace and check-repo passed. The approved generated-only conflicts were replaced with native schema and sealed Admin output from the merged tree in the immediately following generated commit.

Scoring series (3 December 2026, wb-scoring). Prepared source accb43234f110f852ccd77f8f6ffcdf01c65fe0f, Antigravity APPROVE ctx_59e1f401fbc8. Decisions 48 and 49 switch to 0.6B and require explicit native consent before any model download. The rebase retains the records-owner alias, POSIX checks, recipes and Help Chat. Scoped Clippy, 5 focused native tests covering the native schemas, CLI catalog and exact consent, I2 and I3 type checks, the Admin asset check, staged whitespace and check-repo passed.

Scoring series (3 December 2026, wb-scoring). Prepared source ef37285eeb0445543625cbdcda190a9d6135d7c6, Grok APPROVE ctx_027b5746e35a. Decision 51 binds the browser Download action to the user-started owner's current offer and rechecks the peer after the asynchronous read. Scoped code-result scoring preserves the native result set. Scoped Clippy, 2 focused native tests covering project route and helper confirmation, I2 and I3 type checks, the Admin asset check, staged whitespace and check-repo passed.

Scoring series (3 December 2026, wb-scoring). Prepared source de64a151acc297c9067c4f77daffa58c87dee786, Antigravity APPROVE ctx_59e1f401fbc8. Restores owner routing for scoring settings, measures resident allocations by memory class and strengthens the first-install and combined-read witnesses. The fix follows the browser relay that introduced its I4 fixture. Scoped Clippy, 3 focused native tests covering native owner routing and parser refusal, staged whitespace and check-repo passed.

Published 0.6B scoring catalog (INT-94, 3 December 2026, wb-build). Prepared source 5a864093b751578664f34a80887122d180010c37, Grok APPROVE ctx_14a437c5cc22. Pins the published 0.6B catalog and review record under decisions 45, 47 and 48. Primary Hugging Face revision 1f5554bd0544ea8083263978ef8decca68ceeef8 and GitHub fallback scoring-models-wb2-r1 were independently checked by the coordinator. The installer assembler must emit the catalog with the manual-test candidate's final bumped version. Scoped Clippy, 6 focused native tests covering native scoring profile and catalog contracts, staged whitespace and check-repo passed. The exact catalog SHA-256 is 49d48494a57851a866877439eb2af1f9ce473a2be3b68ad105d2f7e71245de49.

Scoring batch validation, 6ecc30aa917da68cb006312f168ea1eb8cd92cf8. Full VS Code 1128, Admin 274 and shared UI 224 passed with zero failures. 49 native cases, 34 packaging cases and 4 exporter graph cases passed. The disposable first-install I4 journey verified the same published profile from Hugging Face and from the GitHub fallback, with zero model requests before opt-in on both paths.

Decision 52 · Scoring wording. 3 December 2026, user. Scoring is presented as optional, not experimental; the opt-in and scoring status or Help note that reranking results may vary based on a number of factors. No measurement study is scheduled. Owner: wb-scoring.

Scoring wording accepted (3 December 2026, wb-scoring, coordinator self-review). Prepared source d2637741032da8be6392bba1239e2004da5ad8c4. The plan follows decisions 49 and 52. Scoped Clippy, four native consent and Help tests, one browser confirmation test, the Admin asset check, staged whitespace and check-repo passed. The exact prepared product tree passed the full VS Code suite with 1,128 passes and two skips.

Executable and CLI cutover accepted (3 December 2026, wb-trust). Decisions 19, 32, 34 and 44. Prepared planner 3eec522dc770715e06714d7a26467c32c482c047 and cutover b83be66b741e05fc0710eeeb833da355429f5e07 replay from the signed Decision 52 head. Antigravity REVISE ctx_ad5a9e491480 and APPROVE ctx_c5739ea3ec65, including the multiline classifier regression, the two native Help descriptions and CI build instructions. The prepared guarded audit scanned 12,248 files with zero refusals and zero pending edits. The client is airk, the resident service is airksvc, and the new installation layout uses separate image digests. The checked-in product and generated outputs match reviewed tree 74e4ec747c29db513ac02a73d001333d4f293417. The prepared Windows, portable Clippy, browser, editor and packaging checks passed. The integration validation receipt is recorded locally at temp/CUTOVER/full-validation.json after the combined signed head is checked.

Agent permissions and skills review requested (3 December 2026, user). Phase 4 now schedules the pre-installer review of agent discovery, decision 4 permissions, and per-agent AIRK skills management for Workbench web, VS Code and console.

WB-AGENT-PERMS-SKILLS review and design, 3 December 2026. On base `46c261cf3442`, five isolated Windows version probes found Claude 2.1.330, Codex 0.171.0, Copilot 1.0.119, Grok 1.0.100 and Antigravity 1.5.21. No Gemini command resolved. The verified desktop, effective user and default owner were TYAI\tdotn, S-1-5-21-3678370870-3858642417-826968105-1002. AIRK MCP was unavailable in this session. Source review identified mode-selection and permission-reply gaps, profile discovery limitations, and missing standalone skill management. The [review and design](agent-permissions-skills-review.md) records the owner decisions, contract work and isolated-profile acceptance cases. Next is coordinator review of the inventory, receipt and browser authority contracts and implementation of the existing per-turn decisions. Version probes establish no runtime permission or installation qualification.

The design milestone passed `pwsh -NoProfile -File scripts/check-repo.ps1` (12,249 public files, 329 Help mappings, five existing pending items, zero errors) and staged whitespace validation. The runtime and package checks belong to implementation.

User decisions (3 December 2026): 53 · Permission levels and default. AIRK offers a small set of permission levels that every commonly supported agent (Claude Code, Codex, Copilot, Grok, Antigravity, Gemini) can map to, recommended as three: Full access (the CLI's bypass mode, e.g. Claude --dangerously-skip-permissions, Codex --dangerously-bypass-approvals-and-sandbox, Gemini and others --yolo), Auto (edits allowed without asking, CLI prompts for risky actions where the CLI supports it), and Ask before editing (no edits without the person's approval, relayed through AIRK's permission path). Full access is the default, but it requires the person to acknowledge the risk before the first launch at that level (a clear warning that the agent can edit files and run commands without asking; acknowledgement recorded in owner settings and revocable), and the person can dial any agent down to Auto or Ask. Where a CLI cannot express a level exactly, AIRK uses the nearest stricter mode and shows that. This supersedes decision 4's automatic default. 54 · Saved level per agent. The person can save a level per agent for future conversations; the draft shows where the level came from, and it can be cleared. 55 · Browser relay for skills and permission preferences. The browser Workbench may install, update or remove AIRK skills in an agent's profile, save permission levels and record the risk acknowledgement only through the user-started helper, as narrowly scoped operations identified by agent, skill and reviewed revision, showing the affected shared folders, with the helper revalidating the target; without the helper the browser shows status and the exact airk command.

Decision 56 · Browser outgoing preview bytes. 3 December 2026, coordinator under decisions 5 and 25. The ready outcome of the scope-fenced I3 preview carries the exact post-redaction attachment_utf8 from the held request, with the existing digest, cap and binding, so the browser shows exactly what Send would send; blocked outcomes, digest inputs, persistence, the complete packet and the admission claim are unchanged; saved records remain under decision 21. Owner: final UI review seat.

Final UI inventory for review (3 December 2026, wb-ui-review, integration 46c261cf3). The [336-row comparison](ui-review-inventory.md) covers Admin, Workbench web, Workbench VS Code and Workbench console. The isolated I4 run captured eight PNGs and twenty terminal frames. Both console entry points at 80 and 120 columns returned raw native JSON for a ready singleton search and refused the next numbered passage. The packaged editor ran in a private profile with native execution disabled to preserve the installed service. Its screenshots establish the visible Workbench and Management states before connection. The browser lacks frozen attachment text, and the v2 editor lacks equivalent permission and child controls. Decision 26 disables browser children.

Windows validation on the verified interactive TYAI\tdotn account (SID and owner S-1-5-21-3678370870-3858642417-826968105-1002) used local tools because AIRK MCP was unavailable. Admin passed 274, shared UI 224, VS Code 1,128, scoped console Nextest 11 and the isolated capture test one. The first parallel Admin run failed during Edge teardown. The isolated picker and the full serialized suite passed unchanged. Independent review of the inventory and fixture custody was requested before integration. Product corrections and retirement proof remain open. Private commands, timings and receipts are in temp/wb-final-ui-review/REPORT.md.

Grok requested neutral fixture paths in nine captures. The review harness now renders public fixture-relative labels, reads all eight PNGs with local Windows OCR and checks all twenty terminal frames. A separate baseline run verified one native hit for the correctly typed query settlement and reproduced the refusal at both widths and through both entry forms. The untouched observations are retained only in ignored scratch.

Final UI inventory integrated (3 December 2026, wb-ui-review). Prep aa72a735c01bd6ad659ac6ca4c36f70c94749860. Grok REVISE ctx_bdc5a4f46ac4 found account paths in nine captures, and Grok APPROVE ctx_cde28ddb2f2b accepted the neutral-path revision. The reviewed inventory, 28 public captures, scripts, and I4 capture fixture match the preparation. Syntax checks, scoped Clippy, one I4 recipe regression (87 filtered), the capture roster and privacy receipt comparison, terminal text inspection, staged whitespace and check-repo passed. The staged paths pass the ignore check. The console passage correction is a separate reviewed packet.

The accepted images2 visual review reproduced the single-column web Workbench in the isolated I4 browser. The route, asset hashes and rendered layout establish an implementation gap. The inventory now covers each visible element in all fourteen accepted states on both graphical hosts and traces Explorer navigation to its current owners. The disposition and visual pairing of each state remain open until verified on the new surfaces.

Workbench web outgoing preview (3 December 2026, wb-ui-review). Decision 56 authorizes the exact post-redaction attachment on the scope-fenced ready response. Rust projects the frozen request into I3, and the browser checks its UTF-8 bytes against the receipt before showing them and enabling Send. The Edge regression exercises display, empty and blocked states and a digest mismatch. Saved records follow decision 21. The service relay, held click, scope check and Send control are marked for independent review.

Browser preview integrated (decision 56, 3 December 2026, wb-ui-review). Prep 8f9d085d7436351c3fde3f75a945b9e9673c5a4c applies independently of the superseded console change. Grok APPROVE ctx_a2dd6df6a49e and standalone rebase. Scoped Clippy, three native decision and schema cases, and one live isolated I4 preview-to-Send binding case passed. The I3 schema and types, native and shared Help, and Admin bundle were regenerated from the merged tree. Admin 274, shared UI 224, and VS Code 1128 passed, together with staged whitespace and check-repo.

Workbench console singleton passage correction (3 December 2026, wb-ui-review). Search supplies the project and index selectors held by its live window, binds each ranked page to the complete native scope observation and all member publications, and checks them before a numbered read, attachment or continuation. In isolated I4 the verified pre-fix client returned one native hit but refused the numbered read. The corrected client selected and reopened the same indexed line at both widths and through both console entry points. The complete native result remains available. Browser, editor and Admin product code are unchanged.

Antigravity requested full scope and publication checks. The console now retires all numbered rows and the continuation after a changed catalog grant or an index publication, including a republish under the same catalog clock. Four ordinary console regressions cover rank origin validation, singleton attachment bytes and cap, scope changes and publication changes. The non-ignored Windows I4 test exercised a real native index job, catalog preview/apply and both typed refusals on the live console. The typed scope refusal came from the service. See the console review receipts in the private report.

Agent permission and skill implementation (3 December 2026). The worker owns the isolated wb-agent-skills target and profiles on C:. Before the first core test the volume had 1,142,568,603,648 free bytes and D: had 1,957,996,969,984. The active-seat allowance is 25 GiB per seat and the floors are 100 GiB on C: and 200 GiB on D:. This seat reserves up to 25 GiB on C: including its Cargo registry, temporary files, compiler and npm outputs. The first scoped Core run measures part of that allowance. Release the reservation after the writers settle and the coordinator accepts the validation receipts. The worker verified TYAI\tdotn, SID and default owner S-1-5-21-3678370870-3858642417-826968105-1002, against the interactive Windows session.

WB-AGENT-PERMS-SKILLS implementation candidate, 3 December 2026. Local `prep/agents-permissions-skills` starts at `9b1e9d945926`. Decisions 53–55 now have Rust-owned requests and semantic cases, a revision-bound permission resolver at Preview and Send, closed project helper operations, and reversible AIRK profile stubs for 34 activities. The [review](agent-permissions-skills-review.md#security-and-contract-review-scope) identifies files that write configuration and skills or select permission flags. Gemini has skills management without a chat adapter. The Windows tests exercised synthetic agents and isolated profiles. The final native runs selected 75 terminal/host/profile cases, two core preference cases and seven I3 cases, all passing. Five-crate all-target Clippy and rustfmt passed. The full VS Code suite passed 1,131 with two skips, including the Claude-to-Copilot picker regression. Packaging staged all 128 reviewed runtime modules and three package tests passed. Shared UI passed 224 with one skip. Admin passed 276 with two skips using sequential test files, including the project-scope profile journey. Two earlier parallel teardowns in Admin guided search and shared UI Help timed out with two Edge descendants each. The isolated files and both serial suites passed with the original deadlines. No live Edge command line referenced either retained profile at the final check. The compiler and browser receipts are in the private worker report. Independent contract/security review precedes the signed implementation commits and installer qualification.

The contract reviewer (`ctx_252b36b57f49`) requested six revisions to tree `6ced8aa4b`. The security reviewer (`ctx_d78713506eb3`) independently confirmed the child-launch consent gap and missing refusal tests. The revised launchers use Claude's native bypass and Copilot's installed `--allow-all` mode for Full, subject to owner acknowledgement. The editor composer requires a trusted modal. Child admission rereads owner policy before launch. Each helper permission mutation consumes one reviewed action token and advances the owner generation. Skill mutation refusals preserve the native code, detail, uncertainty and recovery locations across the transports. The [review](agent-permissions-skills-review.md#corrections-after-independent-review) records the mapping and security scope.

Revised Windows evidence uses isolated profiles. All 88 selected native CLI/console, adapter, child and helper tests passed (262 filtered), including the three-owner prepared-claim matrix and a native CLI comparison of linked, unmanaged and stale skill failures. Core passed two permission cases (681 filtered). The project browser decoder passed seven cases (33 filtered). Five-crate all-target Clippy passed with warnings denied and rustfmt passed. VS Code passed 1,134 tests with two skips. Admin passed 277 with two skips and shared UI passed 224 with one skip. Three package tests verified the compiled runtime import graph and its allowlists. The sealed Admin script is `app.0ae76ce9.js`. No real agent profile writes or paid model calls were made. Both independent reviewers must check the revised tree before the worker signs the local commits.

The service-side I3 skill projection also passed its four refusal scenarios in one selected test (1,214 filtered). Its output preserved the complete native recovery locations. All three sealed Admin assets matched their manifest digests.

Console passage correction and agent permissions and skills integrated (3 December 2026). The standalone console change landed first at 77cf31c1efe61db883a587ca8326aa5e9bd68d4f after Antigravity approval. The eight signed decisions 53–55 commits replay in order from prepared tip a25a5334d922b0e47406ff3d265300a19b427620, tree 7dbc36550393278e0036adf912205bad7b56d862. Codex gpt-6.1-sol and Grok approved the implementation and the coordinator checked the rebase onto decision 56. The replay retained the console passage module and Full access refusal test together and preserved both ledger additions. Regenerating Admin, I3 and Help produced the checked-in bytes. Windows scoped Clippy and rustfmt passed. Nextest passed 91 CLI, owner and skills cases, two Core cases, nine I3 cases, three Help cases and one service projection case, plus the live isolated I4 console scope and publication regression. VS Code passed 1,134, Admin 277 and shared UI 224 with zero failures. All 34 packaging tests passed against the freshly compiled extension after the old build failed the Help and bootstrap seals. Check-repo and whitespace passed. The worker verified TYAI\tdotn, interactive SID and token owner S-1-5-21-3678370870-3858642417-826968105-1002. The Cargo cache check used the verified user-owned .cargo directory after the wider profile-root check found SYSTEM ownership. Commands, filters, timings and isolated runtime evidence are retained under `temp/Agent-permissions-skills-batch`.

Workbench web, first graphical batch · 3 December 2026. The images2 shell and recursive project tree use the shared UI owner. The isolated browser renders role claims, native search, Current source, selected agent, context editing and the exact outgoing packet. The coordinator accepted boards 01 and 09 and requested the populated activity, page scrolling and title weight adjustments. Boards 05, 06 and 12 add the posting date, native packet and writer search journeys. The 06 local omission record restores the retained item and invalidates the preview. Native scopes, qualified origins and decision 56 bytes still come from their original owners. The five pairs and trust differences are in design/ui-review/parity/README.md. Conditional coverage, ordinary ranking, intended folders and decisions 3, 5, 6 and 26 remain visible. No paid model was called.

The revised Workbench web candidate starts at the signed permissions head c34b93e02. The outgoing preview includes the curated history even with screen context off. Coverage, scoring, truncation, continuations and citation errors have visible summaries. Scope and publication changes invalidate retained passages and prevent late responses from repopulating them while preserving the active search destination and input. The header discloses the intended folder and the client's ability to write elsewhere. The original Help actions, Workflow guide, Local model and Policy settings are reachable. The agent header and composer use the decision 53 acknowledgement and agent-specific permission level from the integration head. Five new pairs include native outline titles and span excerpts for 05 and 12 and a readable view of the frozen decision 56 bytes for 06. The passage search supplies no per-term match offsets. The [comparison notes](design/ui-review/parity/README.md) identify the native ranges used.

Windows validation used the verified interactive account and default owner. Scoped all-target Clippy with warnings denied and rustfmt passed for the candidate. The console passed 26 tests with 328 filtered. The I4 role journey passed with 89 filtered and native Help passed with 257 filtered. VS Code passed 1,134 with two skips, Admin passed 277 with two skips and shared UI passed 226 with one skip. One earlier shared Help teardown timed out with a single Edge descendant while other work ran. The isolated Help file and the full shared suite then passed with exclusive browser execution and the original deadlines. All five public pairs passed OCR and rendered-text checks. The Admin bundle and native Help were regenerated. Security review covers the browser Workbench, composer, project and search screens, composer API and the shared scope, source and packet projections. Decisions 57 and 58, the other role screens and VS Code host parity remain separate batches. Receipts are in the worktree's private temp/wb-final-ui-review directory.

Decisions 57 and 58 keep the portable v2 transfer format. Project-wide portable transfer for notes with citations from several indexes is deferred until after the Workbench installer. [Known issues](known-issues.md) · [Installer release notes](../releases/workbench-v2-installer.md) It requires separate design and authorization because each item in the current format binds all its citations to one origin index. A single-index bulk export counts the anonymous outside_scope omission and continues with eligible records. A single-record download gives the multi_index_export_unavailable reason.

Decisions 57 and 58 add one project disposition operation for Workbench web, the native VS Code window and the console or CLI. Admin's transfer guidance includes the portable v2 limitation. The service checks the live project grant, source predicates, publication and revision of each selected citation before the repository writes. Reopen checks them again and reports each unavailable citation separately. An explicit click reads one saved record. The isolated Windows I4 regression compares the complete receipt on three transports and exercises stale publication and narrowed scopes. The Store regressions cover all-or-nothing refusal, single-index compatibility, bulk omission counts and snapshot-bound download refusal. The security review covers the owner and project routes, publication pins, database writes, disclosure and downloads. [Known issues](known-issues.md) · [Installer release notes](../releases/workbench-v2-installer.md)

The decisions 57–58 security review reproduced two disabled-recording retries that returned a retained citation outside the new scope or publication. Both cases now require exact correspondence to the evidence admitted for the current retry before returning its receipt, regardless of recording policy. Recording policy continues to govern evidence-body reads and writes. The single-index browser picker excludes the mixed note and its snapshot to protect source scope. A separate exact-snapshot download test checks the typed refusal. The two tests do not imply that the picker offers a download button for the omitted note.

Workbench web board 05 uses the worksheet name returned by the index for the result, Context and Current source. The search still shows the matched cell text as an excerpt. The agent header owns the permission-level control, and the composer shows its effective value. The isolated Edge capture passed rendered-text and Windows OCR checks. The native passage retrieval follow-up is in the four-surface inventory. [Board 05 comparison](design/ui-review/parity/05-developer-find-posting-date-web.png)

### Workbench web role review drafts, 3 December 2026

Boards 02, 03, 13 and 14 share the review cards, source selector and conversation presentation in packages/ui/src/workbench. In the browser, Conflicts opens the two remedies and Writer search opens the redline. Each reviewer supplies the text, authority, evidence scope and citations. The recommendation and accepted wording use the project disposition operation from decisions 57 and 58. The browser keeps the author distinct from the decision owner. The I4 fixture sends one user-started turn per screen to its isolated client, opens indexed sources and records the reviewed text in the two decision flows. The disclosure check reopens each saved record before reading its note (decision 21). Security review covers BrowserComposer.tsx, BrowserWorkbench.tsx, EditorialReview.tsx and ProjectDispositions.tsx for scoped data, Send display and record saves, and the test-only host and I4 fixture for isolation. No paid client is used.

### Decision 62. Recording address on the turn read

Workbench web, Workbench VS Code and the console use the same native turn read. An eligible read returns the recording index and session issued for its original click. The Workbench web conversation reads outline activity through the regular project trail route and checks the turn address and scope again before displaying rows. Each row identifies its witness. The status footer uses the human-readable turn outcome. Admin management screens are unaffected.

Security review covers the private recorder, the temporary Workbench owner, the record binding and policy check, and the browser turn and trail readers. Registry regressions exercise policy changes, forgery, owner revocation and a completed turn. The I4 transport test compares scoped trail responses and a forged-session miss across CLI, editor and browser. Multi-index recording and the populated role captures are tracked separately under decision 63. Validation receipts are in the isolated worktree under `temp/wb-final-ui-review/d62-*`.

### Workbench UI review — multi-index recording (decision 63)

Workbench web, Workbench console and Workbench VS Code use the native recording admission for a project turn. The intended folder selects the owning index by directory identity. A read-only turn uses the first index in canonical project order. A writable folder outside the project uses that same fallback, and the turn and trail disclose it. Each located observation retains its own evidence index. A narrowed grant or changed publication yields an unavailable row with a typed reason. Admin downloads and the Workbench transfer surfaces disclose the portable v2 limitation in [known issues](known-issues.md).

The isolated I4 test compared the same three located observations across the actual browser, CLI and editor transports. Removing one index withheld its citation and returned the expected refusal. The individual and bulk transfer regressions passed. This batch uses a test-created registry binding for the transport comparison. Decision 65 owns the separate production click, recording connection and process witnesses. Security review covers the private recording protocol and grant, native storage and transfer, scope-fenced reads, generated contracts, console turn status and browser activity projections. Per-commit receipts and counts are in the worktree’s private UI review report.


The decision 63 security review found that an unreadable nested root could select an enclosing index, a trail read could reopen a publication between rows, and an explicit recording index could select an index with no enabled roots. Workbench web, VS Code and console now resolve candidate roots before choosing the owner, retain each evidence publication for the entire page, and require an enabled root for both implicit and explicit trail reads. The regression fixtures exercise a sharing-denied directory, canonical project ordering, recording disabled with an outside write folder, and a disabled owner on Open and direct-index reads. Admin's existing single-index transfer behavior is unchanged.

The VS Code Explorer route inventory for integration base 889e03901 identifies the remaining saved-file, plan, recovery, answer and Assistance callers. The editor launch changes and lazy project tree are under development on prep/vscode-parity. Exact file search needs a contract decision because the canonical search applies a literal prefix before limiting results. A longer sibling path can consume that limit. See the [editor inventory](ui-review-inventory.md#explorer-capability-owners-in-the-editor-at-889e03901).

The Windows shell, current-session Explorer and default owner matched the assigned human SID. No AIRK MCP binding was exposed. The first editor build and its host and webview type checks passed. The corrected full editor suite passed 1,134 with two skipped. The Admin and shared UI suites passed 277 and 226 with two and one skipped respectively. Installed I4 captures, console validation, tree regressions and security review remain open. The local receipt is in temp/wb-vscode-parity/REPORT.md.

### Decision 65. Host-observed activity on a user-started Workbench turn

The browser, VS Code and console share the native Workbench host. It reports an observed process launch, attributed client output and an observed process exit over its existing private recording connection. The service binds each message to the connection, session, process and original click. The store applies the current activity policy inside its write transaction. Outline capture retains the fact of output and its witness without reply text. Admin continues to read recorded observations through its scoped trail routes.

Security review covers the recorder protocol, process binding, storage capture policy, client stream attribution, host drain, the debug-only isolated image verifier and the I4 fixture. The Windows I4 test starts the paired helper, sends a user click, reads its recording address and compares the trail on the browser, CLI and editor. It also checks the result of a foreign session read. The private role-board driver checks the witness labels on the actual recorded click.

Security re-review of decision 65 found a revocation race on both located and unlocated observations. The shared append now holds the issuer’s original selection permit through the SQLite commit. The window, browser and console hosts use the same admission. Barrier tests cover both orderings for a source read and a client statement. They inspect the saved row and sequence after revocation.

Security re-review confirmed the recording revocation fix and found an opposite lock order in reviewed removal and direct trail session scans. The service and store contracts now specify catalog admission before SQLite whenever both are held. Removal acquires admission before opening its transaction, and the owner scans sessions under a single catalog permit. The native change-report write and export delivery check follow the same order. Bounded concurrency regressions exercise both operations against a real registered append. Admin, Workbench web, VS Code and console share these storage owners.

### Scoped document reads, 3 December 2026

Decision 64 adds `read_document` to the six-tool MCP catalog and keeps the prior passage-search refusal. The approved contract is `airk.agent.document/1`. It serves one indexed source with its original locators, admitted index selection, publication and freshness recheck, bounded text and continuation. Preparation is on `prep/read-document-native` from integration base `caca29745`. The independent security review packet is `6f8ef14dac40dca21b00e62ce8467e30a96f8020`. Review covers registration, scope, publication, cell boundaries and reply limits. CLI and Workbench preparation is `b28b2a1f85a474c79c301ca279298c162a8d1979`. Rust-emitted Help, schemas and the sealed Admin bundle are in `8b1d94f46154a5ab645ecca2a3152fb6bbaded54`.

Windows scoped Clippy, 2 document kernel tests, 1 live I4 transport and PDF test, 1 HTTPS catalog test, 24 console and CLI tests and 2 native Help tests passed. Admin passed 279 with 2 skips, shared UI passed 229 with 1 skip and VS Code passed 1,135 with 2 skips. The older native fixture setup reported install schema and self-test failures. The isolated I4 witness verified the new path with the existing peer and publication scopes. The workspace receipts under `temp/wb-read-document` record identity, commands, filtered counts and cleanup. Grok approved the original preparation at `a6d0beb7d` before rebase. The independent review requested focused proof of the expiry, missing publication and five-second budget as follow-up evidence.

### Workbench web conversation and search on the shared role components

Workbench web uses the same permission header, context summary, composer, search form and result rows as the VS Code Workbench. Each host supplies its native event handlers. The browser retains the decision 53 acknowledgement, decision 56 preview, scoped evidence and citation-opening behavior. The conversation scrolls above the composer and footer. Checking a turn brings its completed activity into view without moving the page.

The browser shows Context sent for a confirmed click using source names from the frozen, digest-checked attachment. It checks the conversation, click, packet, digest and live read scope against the native turn. An uncertain delivery produces no such row. Later edits and results cannot change the labels in it. Tool activity carries the trail’s witness and any known publication. Unavailable revisions are summarized once while other gaps remain visible. The source and recording reads, local receipt projection and composer scope reset are marked for security review. [Visual comparisons](design/ui-review/parity/README.md)


### Workbench web header search with partial coverage

The Workbench web header search displays the results from the selected indexes and keeps missing members and truncation visible. Index setup opens the existing member in Admin, where the user can resume indexing and request the job. The original query survives returning from setup. Browser search, native scoring, citation inspection and indexing use their existing operation owners. Security review covers the scoped search, current-source links, scope reset, coverage summary and project-member setup entry. Board 04 uses an isolated two-publication fixture and a real indexing job. The filled witness labels on the four conversation boards retain the native witness text. [Visual comparisons](design/ui-review/parity/README.md)

## Case witness contract review · 3 December 2026

The case-witness dispatch uses the dedicated Orca checkout on local
`prep/case-witness-contract` from `100cf90d41ce853b0063f5429d6efe972838738d`.
The integration ref records decisions through 58. The dispatch gives the
decision 59 single-index Decision requirement. Proposed decision 60 adds a
versioned native trail witness because the existing receipt fields cannot
reopen the tested build, fixture and format. The [contract](../../crates/airk-core/src/workbench_records/CASE_WITNESS_CONTRACT.md)
specifies the foreground producer, private admission and output custody,
refusal reasons, and canonical accept and reopen operations. Its retained
synthetic vector pins the receipt bytes and hash inputs.

The Windows shell ran as the logged-in `TYAI\tdotn` in session 1 with
effective SID and token owner `S-1-5-21-3678370870-3858642417-826968105-1002`.
The checked execution guard verified the file parents and output ownership.
AIRK MCP was unavailable. Local source supplied the evidence. No Cargo,
installed journey, agent profile writes or paid calls ran during this
contract milestone. The coordinator's contract and security review is the
next action before producer code.

The coordinator approved the decision 60 contract and security boundary with
five corrections. The amendment records decision 59, the top-level `airk
case` command, same-account agent initiation, the version 1 interface and a
typed custody refusal. The original documentation check passed for 12,332
public files, and staged and committed whitespace checks passed. Native
implementation and Windows I4 qualification follow on the local prep branch.

The case witness implementation passed its pre-rebase Windows x64 disposable
I4 journey (Nextest `32735c49-34d4-4e0c-a963-8863569b750a`, 1 passed,
92 filtered). It launched the real foreground producer, checked the fresh
DOCX, compared the receipt and Decision through browser, CLI and framed
editor, and verified refusal for mismatched or missing witnesses, failed
assertions, unavailable custody, wrong scope, stale selection and changed
output or fixture. It also checked explicit Decision and receipt detail.
The I4 job and disposable installation settled at test shutdown. The Core
receipt vectors passed independently. The capture regression passed after
the fix to wait on native Job notifications before requiring zero active
processes. The current platform evidence covers Windows x64. Linux and
macOS remain unqualified for producer custody.

The prepared local implementation commits are `500f6628c` (native
settlement), `771801efd` (case receipt and qualification) and `e367fe032`
(Decision and transports), following `a2c0dd8d3` (initial producer). Security
review covers the suspended launch and Job proof, private recorder peer
and case lease, input and digest checks, fresh output and its retention,
Decision save and reopen, and transport disclosure. A case reservation
belongs to one authenticated connection through its exclusive file marker.
The existing catalog gate serializes its output census. No second
in-memory registry is used. The coordinator directed rebase after decisions
63 and 65 land and fresh Rust schema generation afterward. No paid calls
or writes to the installed AIRK ran. Commands and receipts remain in the
private `temp/wb-case-witness/REPORT.md`.

### Case witness recorder integration and qualification · 3 December 2026

The signed case witness series was rebased onto `1ce3af793`, with the landed decisions 63–65. The private recorder adds a dedicated case role and appends its frames after the existing host activity frames. Case appends, including identical finish retries, use the existing catalog-before-SQLite recording guard and Store transaction. The native decoder and portable omissions preserve both the case and multi-index rules. The existing recorder registry is unchanged. Independent security review covers the producer, qualification, linked Decision and rebase delta.

The real Windows x64 I4 journey passed on the rebased code with identical CLI, browser and editor receipts and all case refusal controls. The 74 selected native, console and I4 checks passed across the provisioned batch and the corrected console fixture rerun. Admin passed 279 with 2 optional skips, shared UI passed 232 with 1 optional skip, and VS Code passed 1,135 with 2 optional skips. Scoped Clippy, rustfmt, generated contract and Help checks, the sealed Admin build and the repository checks passed. Receipt details and the full range-diff are retained under `temp/wb-case-witness`.

Version 1 qualifies a direct Windows x64 native executable using fixture stdin and Manuscript DOCX stdout. The receipt records the execution without identifying who started it. Linux and macOS take the typed custody refusal path and have no positive qualification run. The integration head advanced to `6c1a558a8` during validation. That commit overlaps the shared turn-activity test file and the generated Admin bundle. The tested preparation remains pinned to `1ce3af793`.

### Case witness lander rebase · 3 December 2026

The approved case witness series was rebased onto `6a3d55d33`. The ledger retains the web conversation and search entries. The shared test retains the decision chip, Context sent and revision coverage alongside the case refusal. All native-source patches match the approved range. Rust regenerated the schemas, editor types and Help byte-for-byte. Admin rebuilt and sealed the bundle from the combined tree.

Windows passed all 74 selected console, native and I4 checks, including the real installed case producer. The console and schema generator batch passed 32 tests. The editorial and turn-activity slice passed eight. Admin passed 279, shared UI 236 and VS Code 1,135 with zero failures and five existing optional skips. The range-diff and validation receipts are under `temp/wb-case-witness`.

Decision 66 adds the opt-in native watch state to scoped index discovery. The complete 3,234-byte unflagged envelope from d70f7875d matched the candidate for both absent and false flags. A whole-root registration test covered watching, paused, not watching, missing or failed observation, stale revision and foreign index. The first I4 run exposed an incorrect frozen-single-index route. After correcting that route, the live I4 fixture passed 75 observations across CLI, I2, I3 and native dispatch, including a changed-window refusal. The Rust schema and Help generators, their TypeScript outputs and scoped Clippy with warnings denied passed. The private report records the golden bytes, receipts and the coordinator’s increase to a 35 GiB C: reservation. The first independent review required a closed pre-query refusal for malformed watch flags. The revised I4 run passed all 87 observations, including null, zero, string and blank flags and the wrong view on one-index and three-index windows. Each CLI, I2, I3 and native result reported invalid_input, query_submitted false and no items. The isolated capture is d66-i4-transport-r3.json. Independent re-review is pending.


### Workbench web exporter and QA evidence

Board 07 uses an indexed log of the actual Python unittest command. The fixture client runs the six exporter checks on the v1 writer and records the command, exit, output and SHA-256 of the tested file. It identifies the separate candidate and leaves the importer check open. Native typed test receipts cover Cargo, dotnet and pytest. Python unittest and successful pytest counts still need qualification. The coordinator approved indexed logs for this case. [Known issues](known-issues.md)

Boards 08 and 10 distinguish the indexed earlier worksheet and actual output passage from a later exit-zero report. A positive text match can establish presence in the earlier output. An excerpt cannot establish absence from the whole file. Saving the hold uses the scoped native disposition operation under decisions 57 and 58. Checking or saving either review starts no agent.

The isolated web journeys saved and reopened the patch offer with three citations and the QA hold with two. The worksheet opened both indexed DOCX passages from the same publication. Each captured turn showed its frozen context and three actual witness rows with the composer and footer in view. The exporter indexing job runs in its own disposable service. The three comparison images passed the rendered-text and Windows OCR privacy checks. Security review covers BrowserComposer, BrowserWorkbench, WorkbenchSearchScreen, RunEvidenceReview and the shared runReview projection, plus the test-only client and I4 capture harness.

### Workbench web · witnessed QA acceptance

Board 11 runs the fixture's patched Manuscript DOCX writer under the installed Windows I4 case witness. The browser refuses an unknown run and a different executable, qualifies both sentinel checks against that run's output, saves the Decision and reopens its note and linked receipt separately. The reviewer accepted the web comparison. Security review covers the project disposition adapter, case view, receipt display and isolated installed producer fixture. [Comparison](design/ui-review/parity/11-qa-reopen-receipt-web.png) · [Decisions 21, 59 and 60](decisions.md)


The earlier QA worksheet now distinguishes a failed assertion with a red status chip. Compact agent and indexed-log SHA-256 values retain the full digest in a focusable tooltip. The report projection admits only a completed non-Help click in the same scope, and long turn activity keeps its header and disclosure notices in view.

### VS Code Workbench tree and editor selection review, 4 December 2026

The coordinator accepted the six installed editor pairs for boards 01, 04, 05, 06, 09 and 12. Board 04 used the Payout CSV fixture with Payments spec unpublished. The actual editor retained the selected writer, reported two of three searched indexes, opened Management for Payments spec and returned to the query. Decisions 57–59 and 62 also apply to the remaining eight role screens. Their editor pairs and security review remain open.

The shared UI test harness owner tracks an Edge job-drain follow-up in packages/ui/test/browserHarness.mjs. Two parallel Edge profiles timed out while draining background helpers in the Admin browser suite. Independent review traced the contention to the existing harness. The editor, Admin and shared UI qualification runs use serialized Edge DOM tests. Review closed all five editor shell findings. The signed adoption of native watch state, 0ab1472f5, landed as 65cfa4c86.

One-index source discovery uses an existing scoped read plan with a single query_scope step. The native step, publication and live WindowScope each retain their own identities. The four-transport suite with the added real editor check passed one test with 97 filtered. Index readiness, search coverage, focused Management and this source-read path are security-review files. The seat retains its 42 GiB reservation and the 100 GiB C: free-space floor.


### Workbench web · shared project tree

The browser rail uses the shared project tree for index, root and file actions. Its watch observation comes from the project-scoped decision 66 read. File search binds the native request to the selected root, path and publication. Add to context verifies the source and publication before retaining the first indexed line. The board 01 fixture exercises both actions and opens the cited file through the running browser. Security review covers the browser tree projection, read adapter, Workbench and search screen. [Inventory](ui-review-inventory.md)


### Admin · Records and Local scoring bookmarks

Under decision 67, the Records bookmark opens the project chooser. Choosing a project opens its decision 21 records screen. Local scoring reuses the installation's scoring status and links to each project's decision 51 opt-in. Both service pages use the existing I3 shell and its owner, credential and origin checks. The transport regression covers a different peer, unavailable peer proof, a crossed origin and a rejected credential. The browser regression checks the requests made before project selection and follows both links. Security review covers I3 shell admission, the CLI bookmark resolver, browser routing, project choice and scoring controls. [Inventory and captures](ui-review-inventory.md) · [Decision 67](decisions.md)

### Installed editor recording fixture

The VS Code capture fixture can now start its framed session and Workbench owner from the same verified I4 helper. The owner checks both pipes against the retained launcher, its image and user. The broker uses the live Window grant and the existing native recording handshake. The private test refused the original uninstalled helper, a mismatched state, an unverified install and a different launcher. The real framed session recorded the command launch, client statement and command exit for one click. Changing the selected index then refused access to that recording. The ordinary fixture still refuses recording. Security review covers the broker, the Windows recorder, their guarded fixture sources, the isolated editor launcher and the I4 regression. The release marker check uses the debug libtest as its positive control. All 14 fixture markers were present in the debug helper and absent in UTF-8 and UTF-16LE in the optimized release binary built with test-support. The separate SID comparison refused a different owner. The installed test passed with 98 filtered, the two refusal tests passed and the Console suite passed 26 with 333 filtered. Two-crate Clippy passed in 31.79 seconds. The serialized editor, Admin and shared UI suites passed 1,143, 280 and 245 tests.

### Shared review screens for browser and editor

The editorial comparison, project dispositions, run-evidence review and witnessed-case review now use shared Workbench components. The browser supplies its active project, native operation, session notifications and Preact primitives. Both hosts can use the same draft, citation disclosure, idempotent save and receipt-matching code. The browser rail and its project tree continue to use the landed browser implementation. The sealed Admin bundle was regenerated over 27a262ef8 and reproduced from the working tree. Security review includes the shared disposition response matching and the host bindings for the native save and reopen operations.

### Workbench web · tree scope and publication checks

The browser rail keys native watch labels by index and project observation. Refreshing the same catalog revision clears the prior watch error. Before showing a file, the browser compares its origin token with the listing's single-index publication. Search and Add to context validate the supplied project, root and relative path before using the existing scoped read. Three focused regressions and the isolated board 01 tree journey passed on Windows. All fourteen web journeys ran in headless Edge on integration head `66bfbaa8e` with these checks and the shared role screens. The three-service run passed in 153.40 seconds. The architect’s comparison was captured again with the mock’s Codex client in 21.24 seconds. Windows OCR and rendered-text checks cover every public screenshot. [Fourteen comparisons](design/ui-review/parity/README.md) · [Inventory](ui-review-inventory.md)

### Foreground console · first responsive frames

The terminal now places labelled regions side by side at 120 columns and stacks them at 80. Search, draft evidence, client selection and the project picker accept arrow keys. F1 filters commands and Enter places the selected command in the composer. F2 runs a composed command. The live WindowScope and publication vector fence selected passages and local drafts. The first I4 role captures stop at the prepared attachment for the architect and QA. The header displays the effective permission level, pending requests and recording state. The native Search projection shows reported member coverage, subset and truncation. [Inventory](ui-review-inventory.md) · [Captured frames](design/ui-review/parity/README.md#foreground-console)

The Windows console regression selected 27 tests, including a live publication and catalog change. Serialized Edge regressions passed 284 Admin, 245 shared UI and 1,143 VS Code tests with 2, 1 and 2 skips respectively. Security review includes the console owner loop, scope invalidation, selections, permission display, both keyboard backends, terminal output escaping and the I4 fixture-only vendor binding. Independent review and the remaining terminal role frames are open.

### Foreground console · security corrections

Terminal input and paging now retain the distinction between untrusted text and operator actions. On Unix bracketed paste remains literal until the input queue drains. A fresh code unlocks keyboard actions without running the staged text. Directional controls are visibly escaped. Scope invalidation keeps the search query, drops bound selections and requires a fresh read. Paged views keep permission, recording, applicable coverage and outgoing attachment disclosures visible. The offline I4 vendor binding pins profile folders under its own verified install and excludes inherited provider credentials.

The isolated Windows console checked normal return, error, panic, Ctrl+C, Ctrl+Break and the close callback. Linux PTYs checked the same return paths and actual SIGINT, SIGTERM and SIGHUP. The captured fixture switches and terminal restoration driver are documented with the [review tooling](../../scripts/ui-review/README.md). The security changes are isolated from the visual styling.

### Foreground console · terminal colors

The foreground console now uses the accepted dark terminal palette for the project header, current tab, list selection, coverage and keyboard hints. Indexed results show the root, underlined locator, short publication revision, file kind and an excerpt. The full result remains available with F3. Coverage, truncation, permission, pending requests, recording and the native attachment byte count remain visible while paging. [Terminal comparison frames](design/ui-review/parity/README.md#foreground-console)

The isolated I4 capture observes the Windows console glyphs and the ConPTY colors independently at both widths. Only the capture tool projects the verified fixture folder for publication. [Reproduce the console frames](../../scripts/ui-review/README.md#foreground-console-role-boards)


### Foreground console · short terminal displays

The rich renderer reserves space for every permission, recording, coverage, destination, byte and omission disclosure before drawing the composer. At 80×12 the ordinary Draft evidence view switches to the compact presentation. When the physical terminal cannot fit the disclosure rows alone, Page Up and Page Down move through those rows. Resizing restores the full view as soon as it fits. Regression cases cover both widths, scrolling and the transition heights.


### Foreground console · scoped role searches and outgoing preview

Boards 04, 05, 06 and 12 use the installed console in isolated Payout CSV and Manuscript exports projects. The outgoing preview now draws the destination, write folder, mode, skill, history and prompt from the bound turn and lists the native receipt's included items and local omissions. F3 opens the full packet with its exact post-redaction attachment bytes. The I4 capture checks the retained workbook and trimmed writer bytes, the omitted consumer test and the byte count. The console's partial Search view reports an unpublished index; the subsequent web index-setup action has no in-view console control. [Console frames](design/ui-review/parity/README.md#console-search-and-outgoing-packet)


### Foreground console · publication check at Send

The terminal retains the complete scoped publication vector with each ready preview. Immediately before admission it compares the current WindowScope, vector authority and each member's publication. Observation times describe independent status reads. A superseded member consumes the confirmation and refuses before either admission or delivery. A new preview also checks the indexed sources actually included in its frozen packet against the observed publications. A focused I1 regression changes only one member after the keyboard check. Its unchanged-publication control follows the same confirmation through delivery to the isolated owner and compares every submitted packet byte.

The VS Code project rail now opens the shared review screens. Editor saves use a closed webview intent and the host-held Window selection. The extension reconstructs citations from retained items and confirms the exact note and destination through a native editor dialog. The case flow requires the inspected native run and previously qualified inputs. Reopening a record discloses its summary before individual detail requests. Both graphical hosts share the bounded reply transcript and recorded tool activity rows. The extension reads the outline through the recorded turn address, then rechecks the live scope and native turn before display. Security review covers the webview intent parser, project and citation selection, confirmation, native owner events and recorded trail read.

The installed editor journeys exercised all eight remaining review boards. Boards 03, 07, 10, 11 and 14 saved through a trusted dialog and reopened the record, note or linked receipt. Board 07 indexed the local six-test report after the job was enqueued. Board 11 refused a missing run and the wrong build before the reviewer accepted the qualified case. The seven conversation captures checked the native launch, client statement and exit together with the frozen context. The comparison index links all 14 editor pairs. The screenshot harness uses the disposable I4 helper's own digest at hello and the unchanged production Window handshake. Security review covers that test-only identity correction, the scoped trail read and saved-record transport. [Editor comparisons](design/ui-review/parity/README.md)

### Editor packaging and save confirmation

The installed update loader and VSIX staging now admit the two review host modules required by the compiled Workbench. The packaging regression stages the built CommonJS dependency graph, checks every inventoried file against the VSCE manifest and packaging allowlist, and opens the sealed stage with the compiled update loader. The save confirmation requires a visible editor panel. One outstanding confirmation blocks a second save across projects and scope changes. Qualification binds the observed run and index together. Security review includes the update loader, VSIX staging, the Workbench panel and its review operation transport.

### Shared project rail

Browser and VS Code now show the full project root name and its access badge on one line. The root tooltip spells out the watch state. Expanding an index with one complete root shows its display name, one status line for roots, watch, coverage and readiness, and links for scoped search, index management and jobs. Partial results and continuation controls remain visible. The 14 editor pairs and web boards 04–07 use the disposable three-index fixture. The editor capture checks each label and badge against the rail width and checks the expanded Exporter actions on board 07. The other ten browser captures retain their existing bytes. [Workbench comparisons](design/ui-review/parity/README.md)

### Scoped project search connection diagnostics

During a batched editor capture, the Contracts index returned `scoped_connection_unavailable` before query submission. The rail showed Contracts as unavailable, and the page disclosed partial coverage and truncation. A subsequent capture returned six hits across all three indexes. The service runtime owner will use the next occurrence to distinguish an admission failure from an OS connection failure. [Known issues](known-issues.md)

Security review covers the frontend project client, the combined read backend, the service tools-call adapter and their tests. On a terminal setup failure the service log records a fixed diagnostic class and the numeric OS error when available. The regression checks the public refusal and the recorded fields. Neither the log code nor its project and job fields expose caller identifiers or error text.

The frontend library passed 156 tests with one ignored. All 21 service tools-call tests passed, including the service-log readback. The full service library had two failures that also reproduced on the pre-change test binary. The installer owner needs to reconcile a fixture path asserted as both pre-split and current, and a removal-order assertion that expects the running executable twice. The installer tests and their implementation are byte-identical to integration base 9ce1ba462.

### Send admission · publication changes

The native owner retains the selected scope and complete publication vector for each ready preview. The native Window broker and browser project relay observe every selected member again before confirming admission. The owner refuses an incomplete or changed binding with `workbench_publication_changed` before it holds a click. Successful admission uses the exact frozen request. The additive private I2 fields are generated from Rust.

Windows scoped Clippy and 20 native client tests passed, with 349 filtered or skipped. The isolated I4 service exercised real browser I3 and editor I2 requests with unchanged and republished members. One test passed with 98 filtered. The publication-only change left the scope and the other member unchanged, returned the refusal on each transport and left no turn to read. Security and contract review covers the native owner, Window broker, browser relay, generated I2 fields and fixture. [Native admission contract](../../crates/airkctl/src/contract/CONTRACT.md#workbench-lifecycle)

The review found that a publication could advance after the claim while recording authorization or browser relay admission was pending. The native Window broker and browser relay now compare the full publication binding again while holding the claim, immediately before handing the frozen request to the private agent host. A change revokes the held claim. The browser sends worker revocations when preview grants are dropped.

Windows scoped Clippy passed for the native client, service and I4 test. Nextest passed 22 tests with 349 filtered or skipped, including the integrated console Send cases. The disposable I4 test passed with 98 filtered. It held both I2 and I3 claims before publishing one member, confirmed zero admitted turns and completed 85 successive previews on the same browser helper. The original publication checks and unchanged-packet controls also passed. The correction requires independent security re-review.

The disposable Windows console I4 case passed with 98 filtered. A fixture-only Claude protocol process observed the exact outgoing attachment and the console receipt identified its frozen packet. With a second preview held at the keyboard confirmation, a new publication refused Send without an admitted turn and cleared the superseded Search selection. The same run verified the catalog-change refusal. Security review covers the fixture-only vendor and its private output path.

The editor retains the complete native preview binding and echoes it with the claim. Send uses the live Window grant only for a local scope check. The native broker takes the current publication observation for admission and again before handoff. The editor tests check the complete claim and exact packet as well as a native publication refusal with zero Send frames. Serialized Edge suites passed 1,150 VS Code, 284 Admin and 245 shared UI tests, with 2, 2 and 1 skips. Packaging passed 100 with 9 platform skips. Security review covers the editor preview projection, submission binding and refusal path.


### Foreground console · index management and write boundaries

The partial Search view names each eligible unpublished member. Its setup action revalidates the live grant and hands off to the ordinary installed index CLI for the selected backing registration. Resume and Queue are separate human actions. The W4 client refuses direct Pause, Enqueue and journal mutations. Board 04 opens management for Payments spec, observes the original and replacement windows through the existing native window list, and verifies that the rerun of “settlement date” gains a Payments.xlsx passage. Named project roots and client display names appear in the terminal. The intended write folder carries the client confinement warning in the preview and at Send.

The existing Edge harness job-drain follow-up also covers the serialized Admin failure in `packages/admin/test/guidedSearch.dom.test.mjs:16` on the four-board read batch. All 284 Admin tests passed their bodies. The file teardown timed out with two processes still in its browser job after Edge acknowledged close. The receipt recorded 16 processes at the start of close, the Edge PID 142732 and job-owner PID 163660. It did not identify the final two process IDs. The post-run process query found no survivor for that profile. The five-test guided Search diagnostic passed and drained its independent job. The original full-suite failure remains recorded. [Shared browser job harness](../../packages/ui/test/windowsBrowserJob.mjs)


### Foreground index management return

Back, Escape and a completed job share the same return path. The console reads the original window grant before looking up the project and again before opening its replacement. It binds that lookup and the replacement grant to the original catalog revision. The original grant must still be live before query replay. Index publication can advance during a successful job. A released or narrowed selection returns `workbench_scope_changed`. Resume and Queue each require F2. Text-bearing Enter stays in the management form. The Search panel shows “read failed” while the exact native reason remains in the full result.


### Management disclosures in a compact console

The management target and retained query are declared on the management screen. Both renderers keep every declared row. The permission, recording and pending-request summary comes from typed status and no longer consumes a positional disclosure row. The height guard measures the rendered rows. Management supports paging in a disclosure-only view. The 80×12 and 120×12 regressions use the production management screen; an additional two-row viewport exercises every page.

### Windows Workbench Known Folder fixture isolation

The standalone Send admission test now resolves five fixture executables from temporary Known Folder directories, holds the prepared request and admits no agent turn. This retires the failure caused by discovery reading the Windows profile while the fixture supplied separate environment paths.

On 4 December 2026, Windows scoped Clippy passed with and without test support on a2359118c. Nextest passed 8 discovery and admission tests with 383 filtered, and 41 console regressions with 462 filtered. The release airk.exe omitted both fixture override identifiers even with test support enabled. The debug control contained both. Serialized Edge suites passed 284 Admin, 245 shared UI and 1150 VS Code tests. The three suites reported 2, 1 and 2 skips respectively. Two Admin test workers exited with 0xc0000409 during the first run. Admin passed in a separate run after the release build, with the same test sources. Repository and whitespace checks passed.

### Windows Edge DOM teardown

The shared test harness now terminates each browser's Windows job after the CDP close acknowledgement and requires the kernel to report zero members before removing the profile. A worker crash closes the launcher's input. A subsequent worker can reclaim the marked profile after verifying its job. A worker-specific named pipe protects live profiles, and the marker stays outside the directory during removal. Chromium scratch files use the same disposable profile. The original job and launcher deadlines remain 10 and 12 seconds. The lifecycle tests cover an uncooperative descendant, a killed worker, a live neighbor, an unrelated marker, a substituted junction and bounded retries for Windows sharing errors. [Harness and qualification commands](../../packages/ui/test/README.md)

On the integration base f7c6d03d8, two consecutive runs each passed 284 Admin, 249 shared UI and 1,150 editor tests. Each pass had 2, 1 and 2 declared skips respectively. Both passes checked all 34 recorded jobs against the Windows kernel at suite exit and found zero live processes and zero remaining harness profiles or markers. The historical Windows worker fast-fails did not recur. The crash regression verifies cleanup independently of their underlying cause. The disposable validation receipts are in `temp/wb-edge-harness/` on the producer worktree.

### Windows test navigation and Edge profile teardown · 4 December 2026

The Admin Agent picker exists in both the service settings document and the selected project document. Holding the destination's `project.describe` response reproduced the missing-element failure during navigation. The regression now observes that destination request, verifies the loading state, and selects the enabled Codex option in the DOM callback that finds it. The bookmark test also waits for the destination's record-summary request before inspecting the disclosure.

Windows reported `EBUSY` for the profile lockfile and Crashpad metrics after the Edge job had drained. The launcher checks delete access on those two files in the leased profile under its existing ten-second deadline. It permits handles that share deletion. Four real-handle controls exercise blocked and permitted unlink for both names. An independent Edge fixture reproduced the built-in background extension store that held a directory during a separate `EPERM` teardown. The DOM harness disables browser extensions for its directly loaded page bundles. All six focused navigation and handle tests and three profile lifecycle controls passed. The Windows job and profile handling is the security review surface.

The snapshot-polish TAP recorded Windows exit `0xC0000409` from the Node file worker for `evidenceTools.dom.test.mjs` before either test reported. The available Windows event logs and crash reports contained no matching stack or faulting module. That run already used serialized workers. Installer qualification uses the CI-pinned Node 24.15.0, Microsoft Edge, one file worker, per-suite TAP and private Node diagnostic reports. The runner stops on the first failed suite and verifies each pass against the kernel. The producer keeps failure records and full-round receipts in `temp/wb-agent-picker/`. [Harness commands](../../packages/ui/test/README.md)

### Publication observation at Workbench Send · 4 December 2026

The rejected 80-column Board 11 run on detached `55da11d87` saw Contracts generation 3 disappear and return with the identical token. The service database had three paused indexes, no jobs and no watch events. The independent stale-passage run failed before its deliberate mutation. Its fixture cleanup lost the historical native code. The same candidate passed 432 more read-only scope checks, including checks during serialized Edge tests. Native composition had used null for both a failed read and an observed empty collection.

The Rust member vector now declares published, unpublished or unobserved. A delayed read can retain the original native metadata while withholding current-publication authority. Native admission and both owner bridges refuse Send with retryable `workbench_publication_unverified` when currentness cannot be established. An observed removal still yields `workbench_publication_changed`. The console and the shared browser/editor search projections disclose the member status. The existing read deadlines, budgets and positive continuation digest inputs are unchanged. The stale-passage driver retains typed refusal details on failure.

Security review covers Core combined reads, origin materialization and admission, kernel composition and current collection reads, frontend deadlines and cursors, the native service, HTTPS, owner broker and host, console scope, preview and Send, and the browser/editor projection and generated I2 contract. The controlled existing member deadline emitted `member_deadline_exhausted` and an unobserved member. A confirmed removal refused as changed and the restored positive token matched the original preview. Final scoped Clippy took 21.46 seconds. Nextest passed 273 selected cases with 2,998 filtered in 41.341 seconds, including live disposable I4 Send. Admin, shared UI and VS Code passed 285, 246 and 1,151 tests under serialized Edge. The fresh checkout initially lacked the bootstrap tests’ artifacts parent. Its seven focused tests and the full VS Code suite passed after preflighting that directory. Rust generated the I2 schema and semantic cases. The 39 editor consumers of the refreshed semantic fixture passed.

## 4 December 2026 · Publication observation consumer review

A required member with a confirmed empty publication now refuses as changed. A failed window read refuses as retryable unverified. Ranked origins, guide reads and continuations require a current publication. Replay recognizes only an eligible native unobserved head. Editor Search and Admin strategies handle a retained envelope and a confirmed empty head separately. The signed commit lists every live vector consumer and the metadata-only paths. Security review covers native admission, the window and browser transports, ranked origins, native and client retry decisions, search projections and the generated Admin bundle.

On Windows under the verified human identity, scoped Clippy took 61 seconds and the matched disposable build took 85 seconds. Nextest passed 277 selected tests with 4,012 filtered in 35.729 seconds, including live I4 Send. Rust emitted the member states for 48 independently specified retry cases. The Python consumer suites passed 74 tests. Admin, shared UI and VS Code passed 286, 246 and 1,157 tests under serialized Edge, with 2, 1 and 2 skipped. The sealed Admin rebuild check, repository checks on 12,472 public files and whitespace passed. The optional container-smoke suite has two independently reproduced baseline failures on 7c19cc763. Its fixture requests an absent `symbols` entry and supplies an unsupported runtime schema. Neither container implementation nor its test changed.


## 4 December 2026 · Workbench compatibility sweep, I4 placement and removal

The approved I4 batch removes retained-state re-admission, install-ID reuse, and the keep-data receipt writer and reader from the setup role. Fresh setup still requires the original removal to settle and the chosen locations to be empty of application data. New removal requires explicit purge consent. Existing admitted removals use their exact request and custody evidence. Windows standalone uninstaller launches require interactive consent or `/ACKNOWLEDGE-RESET=1`. Linux, macOS and Windows CLI all require `airk service uninstall --yes --purge-indexes`. The user keeps original source files and rebuilds indexes from them after installation.

Windows validation on `4d864d7fa906f6e5cc07fa5cdb25fe846e317046` used the verified human identity and the `temp/wb-compat-sweep/cargo-target` target with incremental compilation on. Scoped all-targets Clippy passed with warnings denied. Nextest passed 133 native and console tests, with 1,727 filtered. The default workspace build passed in 41.230 seconds after supplying the independently verified existing static ONNX Runtime environment. Serialized Edge passed 286 Admin, 250 shared UI, and 1,157 editor checks, with five total skips. The kernel audit found all 34 Edge jobs drained. All 13 focused installer and recovery checks and the repository check passed. The 198-test candidate and base packaging runs reported the same 10 failures and 10 errors. Four editor package tests ran and passed with the candidate's compiled extension and npm inputs, which the baseline archive lacked. The private log directory `temp/wb-compat-sweep/validation` holds exact commands, timing receipts, and full failures. This batch changes installer and persisted-state admission and is ready for independent security review. Original-predecessor standalone activation and path selection remain separate from this I4 batch.

## 4 December 2026 · Windows qualification script fixes

Commits `c0b572517`, `31d045353` and `b3a32a6dd` restore schema-4 split-pair classification, select `airksvc` for source admission and installed image self-tests, and use canonical public names in the raw-client campaign. Schema 1 remains for reviewed predecessor fixtures. Schema 2 remains for the interim pair adapter and existing single-image validation. Schema 3 is refused by the classifier. The compatibility preview against `07eb9f4b9` produced no conflict markers.

The verified Windows account ran 90 service-client and Workbench cases, 58 installer cases and 19 raw-client cases. The installer fixtures verify Windows, Linux and macOS paths, CLI version probes and service self-test routing. The raw and MCP catalogs have different projection rules on the current split pair. The full-catalog legacy raw campaign still needs a reviewed split-pair parity selection before it can qualify a live pair. [Windows validation matrix](../../CONTRIBUTING.md#agent-validation-matrix) · [Agent MCP contract](../../crates/airk-mcp/src/remote/CONTRACT.md)

The dependency source guard refuses 45 locked registry identities. Integration commit `0525cc797` introduced 38 through the offline scoring proof verifier. Commit `e1f78dd44` introduced six through Windows version resources. Commit `3e550e208` introduced `glob` 0.3.3. The exact versions and checksums for dependency review are in `temp/prebuild-tests/DEPENDENCY-SOURCE-REVIEW.md` in the producer checkout.

### Post-installer follow-ups

| Work | Owner | Evidence to collect |
| --- | --- | --- |
| Frozen Arbiter lifecycle sources | Arbiter lifecycle harness owner | Include the live `tool_names.py` import and its catalog fixture at their relative paths in the frozen helper closure. Verify the relocated split-pair test from the isolated copy. Frozen-source producer at `git show 3b6a545a1:scripts/check-arbiter-lifecycle.py` |
| Compact CUDA source resealing | Compact CUDA execution and qualification owner | Review the changed producer and host rewrite sites before resealing. Re-run the context binding and 32 GiB graph loader controls using the reviewed source identity. Context binding at `git show 3b6a545a1:scripts/cuda-component-execution/fresh_context.py` · Graph loader at `git show 3b6a545a1:scripts/cuda-component-execution/compact_graph_host.py` |
| Real-corpora receipt decoding | Benchmark harness owner | Verify current C7 pair and install receipts through the owning validators. Exercise both executable probes, digest refusal and the semantic benchmark's current split receipt admission. [Corpus harness](../../scripts/benchmark-real-corpora.py) · [Semantic benchmark](../../scripts/benchmark-service.py) |

Full Windows discovery on `b3a32a6dd91434563a507bb045ccd351fa8f118f` reported 2,396 tests, six failures, five errors and 48 skips in 328 seconds wall time. The six classifier, three installed-image and one raw campaign failure instances from the approved baseline cleared. The remaining 11 instances all reproduce earlier dependency, research, CUDA or container/support closure findings. The producer receipt is `temp/prebuild-tests/qualification-python-full.log`. The script checks establish fixture behavior. Live I4 qualification requires a reviewed installer.

## 4 December 2026 · Windows executable version resources

The Windows build compiles the existing VERSIONINFO template with the SDK's `rc.exe` and links it into `airk.exe` and `airksvc.exe`. The lockfile drops `embed-resource`, `vswhom`, `vswhom-sys`, and `winreg`. Both executables expose the expected 1.8.213 fields through Windows FileVersionInfo, and comparing with resources compiled from the prior template gave byte-for-byte matches.

Validation on the Workbench integration base `dd1f421c8` passed scoped Windows Clippy with `airk-cli/test-i4-fixture`, the full Windows workspace debug build, the executable property check, and `check-repo`. The 216 packaging tests produced the same 11 failures, 10 errors, and 11 skips on both trees. The source guard declined 45 entries on the base and 41 with the change. Those 41 entries remain with dependency review.

Execution used `TYAI\tdotn`, SID and default owner `S-1-5-21-3678370870-3858642417-826968105-1002`. The worker's `wb-version-resource/temp/version-resource/validation` directory retains the commands, timings, artifact hashes, and comparison logs. The local signed commit is ready for coordinator review.

## 4 December 2026 · Scoring model fingerprints

Decision 71 removes the Sigstore qualification bundle, verifier and release publication. The code-signed service embeds a manifest with exact lengths and SHA-256 values for model files, parts and the manifest itself. Verified means the model matches this build's pinned fingerprints. Hardware eligibility and user opt-in follow decision 36.

Security review covers the build inputs, origin and cache verification, status projections, release workflow and dependency removal. Cargo's all-feature, all-target workspace tree dropped 39 locked packages, including all 38 named in the decision and the now-unused pem crate.

Windows scoring Clippy passed with warnings denied. The native and console selection passed 104 cases with two failures in unchanged settings-digest and legacy Arbiter Focus-policy tests. The isolated I4 run downloaded 571,843,209 exact bytes through each origin, observed zero pre-opt-in requests and reported Verified after each download. Shared UI passed 250, VS Code passed 1,157, and packaging passed 100. The Admin scoring regression passed. The full Admin run passed 286 cases and recorded one Edge cache-removal error in an Agent Settings teardown. The source guard still flags seven Windows resource dependency identities inherited from the integration head. Repository checks passed.

## 4 December 2026 · Retained source review after Decision 71

The 4 December dependency review admits the exact `glob 0.3.3` crates.io checksum and a limited Cargo Vet exemption. `ort-sys 2.0.0-rc.10` uses `glob` for build-time WebGPU library lookup. The reviewer recorded the dual MIT and Apache-2.0 licensing, matching registry and archive digests, and the advisory result for the locked release.

An isolated replay of Decision 71 commit `2bc2a92d3` on the version-resource commit `1c273818e`, followed by Cargo lockfile resolution, left `glob` as the only source requiring this review. The combined graph pruned `rustc_version` and `semver` after both originating dependency paths were removed. The scoring lander owns the lockfile refresh on the combined manifests. Retain the Windows resource commit, the refreshed scoring dependency removal, and this policy update together before qualification.

The combined source guard accepted all 417 external identities with zero rejections. Frozen Cargo Vet 0.10.3 passed, and the source-policy suite ran 11 tests with one Windows symlink-permission skip. The verified Windows shell used `TYAI\tdotn` with SID and default owner `S-1-5-21-3678370870-3858642417-826968105-1002`. Evidence is in `wb-version-resource/temp/dependency-review/validation`.

## 4 December 2026 · Workbench compatibility sweep, standalone placement

Standalone setup resolves current placement paths and presents a separate removal plan for a discovered predecessor. It applies the reviewed predecessor identity under the replacement lock. It stages fresh payload state and refuses to activate over an existing selection or in-place rebuild journal. The old default index-directory move and the version threshold for future in-place upgrades are gone. Current explicit placement, original source roots, authenticated predecessor discovery, teardown, and exact removal recovery remain with their existing owners. Standalone setup defers two independent installations to separate verified removals before operating on either.

The Windows batch used the verified human identity, the private incremental Cargo target and the original static ONNX Runtime environment receipt. All-targets Clippy with the Windows I4 fixture feature passed in 15.342 seconds. Nextest passed 121 native and console tests with 2,048 filtered, including fresh activation refusal, explicit same-build replacement coverage, the prior version's ownership controls, and the parser test for the old rebuild option. Serialized Edge passed 286 Admin, 250 shared UI and 1,157 VS Code tests with five total skips and 34 drained Edge jobs. Packaging repeated the baseline's 10 failures and 10 errors within 198 tests. The full default workspace build passed in 79.713 seconds. The installer and persisted-state changes require independent security review. Exact commands and observed failures are recorded in `temp/wb-compat-sweep/validation`.

## 4 December 2026 · Workbench compatibility sweep, Arbiter configuration /4

The current device configuration reader refuses configuration /4 at startup and in diagnostic observation. The Core decoder and the service's compiled transition no longer read, archive or migrate those documents. Refusal preserves the original bytes. The current assets /4 format keeps its established configuration /4 provenance label. Tests for current retirement-marker validation and device status use direct current configuration values.

Windows local-inference Clippy passed with the fixture feature, and the bundled Nextest lane passed 142 native and console cases with 3,197 filtered. The default workspace build passed. Serialized Edge passed 286 Admin, 250 shared UI and 1,157 VS Code cases. Packaging reproduced the existing 10 failures and 10 errors within 198 cases. The native persisted-state change requires independent security review.

## 4 December 2026 · WB-EDGE-HARNESS

Windows Edge harness commits `f32cb6556` and `4ef0d7f3a` are on `prep/edge-harness-reliability` from `c88a20343`. The launcher now probes every entry for delete access after the job is empty, within the original shared deadline. The walk includes directories and skips traversal through reparse points. The nested database, delete-sharing and junction controls cover the teardown failure class.

The earlier `Page.navigate` deadline expired with a navigation reply pending. The receipt could not establish the target state or whether a load event arrived. Live checks showed attached targets with an initial `about:blank` frame. The harness now records attachment, initial frame, event and reply order, and relative times on failure. The cause of the historical missing reply remains open. The startup crash cause also remains open. The runner now reports a worker exit before its first result with the last startup step, profile and endpoint-file state, including when Node reports a zero exit status.

On Node 24.15.0 and Edge 158.0.4370.45, all 15 focused harness controls passed, the editor compiled, and the repository check passed. The first `node packages/ui/test/runEdgeSuitesTwice.mjs` invocation took 290.4 seconds. Its two passes each passed 287 Admin, 260 shared UI, and 1,157 editor tests with 2, 1, and 2 skips respectively. A second invocation took 211.9 seconds and matched those counts on its first pass. Each completed pass checked 34 named jobs and found zero active members and zero profiles.

The second invocation stopped in its second Admin suite with 286 passed, 1 failed, and 2 skipped. The project-bookmark test at `packages/admin/test/workbenchSearch.dom.test.mjs:611` raised `ABORT_ERR` from a five-second fixture event wait after the page attached. The receipt does not distinguish the fresh summary request wait from the record detail request wait. The Admin failure prevented the shared UI and editor suites from starting in that pass. The original navigation case passed all four Admin suites. The failed pass's 19 browser jobs verified empty, with zero leftover profiles, markers or owned Edge PIDs. Independent review and disposition of the separate bookmark failure remain with the coordinator.

The active desktop, effective user and default owner matched `TYAI\tdotn` and `S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP was unavailable. Both invocations used the same 275 input hashes. The C: reservation was 1 GiB above a 150 GiB floor, with 364,567,289,856 free bytes observed after the second invocation. Raw logs, commands, timings and checks are in `temp/edge-harness-reliability/`.




### Foreground QA case review

Board 11 uses the installed native case producer and project disposition owner. Both width journeys refused a missing run and mismatched build, then qualified the selected fixture and the expected presence of BLUE HARBOR and absence of AMBER LANTERN. Each accepted its own decision and reopened the note and witness separately. The first case pilot rejected an inherited vendor profile selector. The producer now receives only Windows runtime folders and isolated temporary paths. Another pilot observed Contracts move from unavailable to published during a detail read and correctly invalidated the view. The fixture now proves the three required publications before starting the timed case journey. [Case frames](design/ui-review/parity/README.md#console-qa-case-decision)

An early serialized Admin run on the case branch failed the agent-profile DOM observation at `packages/admin/test/workbenchSearch.dom.test.mjs:1271` after 283 passes and two skips. The focused test passed against its own fresh Edge harness. The complete result is recorded with the console validation receipts.

The replacement case commit on `db36e785f` retains the reviewed Board 11 capture pair. A fresh disposable I4 run completed both widths in 62.80 seconds without retry. The signed Send fix distinguishes failed member observations from confirmed absence, and the stale-passage test still exercises its deliberate publication and catalog changes. Scoped Clippy and 42 console tests passed (462 filtered). Serialized Edge passed 285 Admin, 246 shared UI and 1,151 editor tests. Repository checks passed for 12,476 public files. Decision 68 records the native member observation contract.

The mechanical replay on `a245106de` passed scoped Clippy, all 42 selected console tests (463 filtered), and the disposable Board 11 at both widths in 63.82 seconds. Serialized Edge passed 286 Admin, 246 shared and 1,157 editor tests. Repository checks covered 12,477 public files. The approved implementation and public frame bytes are identical to `25c78f403`.




### Board 11 acceptance action

The qualified case shows both typed observation outcomes, the short run ID and the output basename. F3 retains the complete witness and native qualification result. A opens the decision note for a fresh decision ID under the visible Local QA attribution. Escape returns without saving. A text-bearing Enter leaves the note pending. F2 runs the same admission and save path as the typed `/case accept` command. The form rechecks the live grant and publications before admitting the save.

The signed replacement of the case action on `25c78f403` completed the disposable I4 Board 11 journey at 120 and 80 columns in 69.43 seconds. It qualified the native witness, confirmed the note and reopened the decision. Scoped Clippy passed in 31.93 seconds, the matched build in 11.46 seconds and 42 console cases in 24.387 seconds (462 filtered). Serialized Edge passed 285 Admin, 246 shared UI and 1,151 editor tests. Repository checks passed for 12,476 public files. Public frame bytes are the previously reviewed pair. Fresh private captures and the run receipt are in `temp/wb-console-visual/boards-case-pair-second`.

The action replay on `dd055b74b` passed scoped Clippy, 42 selected console tests (463 filtered), Edge 286/246/1,157, and check-repo on 12,477 public files. Its overlapping Edge and Board 11 run stopped at 120 columns after two retryable `workbench_publication_unverified` refusals for Contracts. A dedicated Board 11 run after Edge exited passed at both widths in 70.66 seconds with the same native budgets and assertions. The earlier refused trace remains in `boards-case-reviewed-2/raw`. The implementation and published Board 11 assets preserve `3714589bc`.



### Console role decisions, recording and the remaining terminal frames

The installed console now has paired text and color captures for all 14 role boards and seven terminal screens. The remaining journeys confirm Send against the exact prepared digest and open the click’s native recording. The selected contract passages and their publications remain visible when the reviewer drafts a recommendation, patch offer, QA hold or wording decision. Each save uses the canonical disposition operation. Reopening shows the decision with its note hidden until requested. The earlier QA worksheet reports the excluded literal found in its selected DOCX passages. Only the separately witnessed case offers acceptance. [Role and terminal captures](design/ui-review/parity/README.md#console-role-decisions-and-recorded-activity)

The Windows fixture ran the six v1 exporter checks against the indexed writer and published their log through ordinary index management. The subsequent patch review names the candidate and leaves the importer check open. The pending permission shows the target, intended write folder, client warning and actual available choices. The fixture denied the request and observed the settled turn. The sub-agent capture has an empty roster. The scoring journey observes a fresh opt-out and exercises the separate confirmation guard. No model download or paid call ran. Security review covers the console event loop and its activity, decisions, scope binding, permissions, scoring, disclosure and renderer paths, the recorder’s debug fixture discovery and the I4 fixture and capture drivers.

Scoped offline Clippy passed in 20.34 seconds and the fixture build in 11.09 seconds. All 44 selected console tests passed in 14.466 seconds, including the installed I4 publication regression, with 460 filtered. The two-width architect, developer, QA and writer runs took 189.27, 148.88, 155.60 and 170.84 seconds. The terminal run took 159.69 seconds and the final permission pair took 50.60 seconds. Windows OCR, Win32-visible cells, independent VT decoding and the copied hashes were checked for each new public pair. The worktree owns its incremental Cargo target. The effective account, active Explorer user and default owner matched the documented human SID.

A full serialized Edge run passed 284 Admin, 245 shared UI and 1,143 VS Code tests, with 2, 1 and 2 skips. In a later Admin run all 284 bodies passed and the after-hook at `packages/admin/test/browserReview.dom.test.mjs:12` timed out. Its Edge PID was 194496, the job owner was 172636, and the job went from 14 processes at acknowledged close to five at the deadline. The receipt did not identify those five processes. A later query found neither PID nor a browser using the profile. The focused file passed all three tests on a separate profile. This belongs to the existing Edge job-drain follow-up.

Two capture attempts observed the Contracts member change between a published token and an unavailable observation before Send. The console refused the affected selection and retained the query. The stale-binding diagnostic now describes an unavailable observation and includes the bounded native member reason when supplied. Its regression checks both directions and ensures the native error message stays private. The integration case and stale-passage investigation is recorded separately. Receipts for this batch are under `temp/wb-console-visual/`.

The later shared UI run passed all 245 bodies with one skip. Its file teardown at `packages/ui/test/help.dom.test.mjs:17` timed out with two active processes. Edge acknowledged close while 17 processes were in the job. The receipt identifies Edge PID 78952 and job-owner PID 90724 and does not identify the final two. This is tracked with the same Windows browser job-drain follow-up.

#### Role console replay on the corrected publication owner

The role console now runs on the case and cited-disposition chain ending at `b6113a23d`. The I4 example retains its independent exact-attachment observer for the installed stale-passage and Send test. A role capture selects its own deterministic peer through the existing fixture manifest. The console keeps the full publication vector and reports an unread member as retryably unverified, including the bounded deadline reason. The editor recording fixture keeps its owner-source binding.

Scoped Clippy and the matched I4 build passed in 25.45 and 18.36 seconds. All 45 selected console tests passed in 25.962 seconds, including the installed I4 stale-passage and Send journey. Nextest filtered 463. Serialized Edge passed 286 Admin, 246 shared and 1,157 editor tests with 2, 1 and 2 skips. Repository checks covered 12,530 public files and the whitespace check passed. The gallery in this mechanical replay retains its historical captures pending the separate packet-provenance correction and new installed captures. Security review applies to the live scope, Send, recording and disposition paths and the I4 peer selection.

#### Recorded activity and the sent packet

The console renders the frozen packet receipt above the accepted trail events. An empty, withheld-only or empty continuation page has no witness rows. The receipt requires the same packet, digest, owner, conversation, click and live scope. The activity panel uses inline witness labels and a single revision notice. The decision panel labels the remedy, alternative and authority. Security review covers `chat/live.rs`, `live/activity.rs`, `live/decisions.rs`, `live/views.rs`, `live/terminal/{layout,rich}.rs`, the projection regressions, `scripts/ui-review/console_turns.py` and the I4 example’s `i4_console_fixture/mod.rs` profile check.

The full Admin run on this correction passed 284 tests. Two tests reached their assertions and failed in Edge job teardown. In `packages/admin/test/workbenchSearch.dom.test.mjs:431`, the Evidence capture and cursor test logged Edge PID 138368 and job owner PID 188928. Sixteen processes were in the job when Edge acknowledged close and one remained at the deadline. The two reported PIDs had exited at the subsequent check. In the same file at line 1345, Admin Records and Local scoring had two processes at the deadline. That test does not emit an ownership receipt, so the failed PIDs are unknown. In a focused run with new profiles the Evidence test passed and the Records test again reached its assertions and timed out draining one process. The failing runs retain their original results under the existing Edge harness follow-up. The full shared UI and VS Code suites passed 246 and 1,157 tests.

On the first corrected architect capture the I4 Codex peer refused startup. The attested I4 selector returns an ordinary drive path and the private profile’s canonical parent has the Windows verbatim prefix. The peer now compares canonical identities. It still requires every profile selector to resolve to the same throwaway directory and verifies the registered working folder. The attempted turn reached admission and stopped before any client acknowledgement. Separately, the initial project selection in the full console suite returned the outer `combined_status_timeout` with stage `observation` and no publication vector. This occurred before the draft, test mutation or receipt projection. That status operation retains its existing two-second deadline.

Final offline Clippy and fixture build passed in 3.32 and 3.48 seconds. All 46 console tests passed in 31.549 seconds with 463 filtered. The installed stale-passage regression completed in 29.026 seconds and checked one confirmed Send and one superseded publication. The receipt test checked six mismatched identities and empty, withheld and continuation pages. Installed architect, developer, QA and writer captures took 212.32, 168.73, 169.87 and 186.20 seconds. Boards 02, 03, 07, 08, 10, 13, 14 and terminal 06 each passed at 120 and 80 columns. The 32 published text and PNG files passed the Win32/VT comparison, visible-text and OCR audit, ownership and copying hash checks. Board 07 ran all six exporter checks and published the resulting log before review.

#### Shared browser and editor activity provenance

The shared TurnActivity shows the click-bound sent packet receipt above the recorded events list. A page without accepted rows shows “No recorded activity.” The projection validates the packet, digest, conversation, owner generation, click and current scope. The editor preserves the native owner’s Hello identity alongside the ready preview. The change is confined to local display state and the existing capture assertions. Security review covers `packages/ui/src/workbench/turnActivity.ts`, the Admin component, editor owner/preview model and webview, projection tests and the browser and editor role drivers.

All 15 focused projections passed. The rebuilt Admin assets passed drift verification and the VS Code extension compiled. Scoped Clippy took 14.21 seconds and the matched native build took 16.63 seconds. All 46 selected console tests passed in 30.869 seconds, including the installed I4 Send journey (463 filtered). The installed Edge Board 02 passed in 22.53 seconds. The receipt paragraph contained the two frozen filenames and its separate list contained the three recorded events. The full serialized Admin, shared and editor suites passed. The installed VS Code journey first encountered the fixture’s repository-relative libtest lookup. With a digest-verified identical test image in that location it reached the outgoing preview. Its existing editor Send guard refused with “The approved preview is stale. Preview again before Send.” The recording view was therefore unobserved in that installed journey. The separate decision 69 Send owner has this dependency. No Send guard or fixture assertion was changed to obtain a frame. The historical branch awaits rebase on decision 69.

#### Console recovery after owner or service loss

On 4 December, the lander's 80-column Board 11 stopped during evidence attachment. Its last native events were a ready preview and a successful Search. The broker used the same refusal for a closed owner pipe and a reply that exceeded four seconds. Prepare started this clock before its separate publication read. The lander's receipt does not distinguish those causes.

The broker now starts the four-second clock when it hands Prepare to the owner. A late reply keeps its original route and returns retryable `workbench_owner_busy` to the waiting client. The console reconnects on a closed channel, obtains a new window and grant, and checks the read scope and destination before it restores the local draft and evidence. F5 requests a new preview. A renewal can record the decision 70 connection class after validating the lease. Security review covers the I1 renewal schema, authenticated logging, IPC disconnect classification, broker reply routing, console scope admission, retained draft, Send confirmation and the disposable I4 owner-loss fixture.

The signed candidate's Windows tests use the disposable I4 installation. All 57 selected native cases passed in 46.392 seconds, including the installed owner-loss and Send journey in 36.187 seconds (2,412 filtered). The real service log held exactly one owner-disconnect record with no project or job. Normal exit, error, panic, Ctrl+C, Ctrl+Break and the close callback each restored the Windows terminal. A prior run completed reconnection and its confirmed Send, then the next Prepare returned `combined_status_timeout` during publication observation. The final candidate passed the original stale-passage and scope assertions.

Board 11 at 120 columns passed the installed case journey, visible-cell comparison and OCR. At 80, the console remained open, attached the identical generation-three fixture bytes and opened the expected native witness. Its later `/case check` returned `workbench_case_input_required` from the pre-decision-69 current-publication check. That read's member state was not recorded. The prior accepted 80-column frame remains historical. Repeat both widths on the decision 69 owner, which qualifies the witnessed snapshot. No public captures were replaced by this recovery change.

Scoped Clippy covered airk-core, airk-ipc, airk-service, airkctl and airk-cli with all targets and the disposable I4 features. The serialized Edge suites passed 286 Admin, 247 shared UI and 1,157 VS Code tests with two, one and two skips. The repository check passed for 12,533 public files, and the whitespace check passed. The Windows ownership audit verified 63,622 entries in the dedicated Cargo target, 18 in the Board 11 batch and six private restoration markers. The decision 69 rebase and independent security review remain open.

#### Console reconnect security re-review

The broker records the first failure reported by either owner pipe, closes the request queue and wakes every waiting exchange with that reason. A broken input pipe reports disconnection even if its output pipe remains open. Invalid framing and an unknown reply ID give a nonretryable protocol refusal to pending and future requests. The console keeps its local draft, waits for an explicit R before reopening and omits the disconnect advisory for a protocol failure. The installed I4 journey compares the complete ordered refusal transcript, including its single deliberate `workbench_preview_required` refusal before the fresh preview.

Scoped all-target Clippy passed. The matched build took 17.90 seconds. All 60 selected native tests passed in 31.690 seconds (2,412 filtered), including 29.072 seconds for the disposable I4 console. All three focused regressions passed on the final test inputs (412 filtered). A negative check of the I4 transcript comparator rejected an additional refusal before the renewed preview. Serialized Edge passed 286 Admin, 247 shared UI and 1,157 VS Code tests with two, one and two skips. The Windows target ownership audit checked 63,628 entries. Security re-review covers the broker's reader, writer and reply routes, the terminal error and recovery handling and the I4 transcript assertion.

#### Console role, case and reconnect series on decision 69

The seven local prep commits were replayed onto `67d5d5f40`. The superseded cited-publication refusal `b6113a23d` is excluded. A case uses the selected source’s index, root and path, the reviewed build and fixture hashes, and the publication in the native witness. The native owner returns the fixture warning. Saves retain the selected excerpt, its recorded revision and its indexed content hash when available. A live Search result still requires its original publication. A scope change still invalidates the selection.

Security-review files include `live.rs`, `live/{cases,decisions,search,reconnect,views}.rs`, `chat/draft.rs`, `workbench/broker.rs`, the packet excerpt accessor, and the receipt projections in the shared UI and editor. The color preview joins native warnings to included item IDs from the same packet receipt. The installed console test compares the sent bytes and checks that reconnect requires another preview. Board 11 qualifies and accepts a witnessed run after the fixture owner indexes a newer source revision.

The first native batch passed 61 of 63 tests. The 120-column preview split a locator after its badge. The renderer now moves a word that cannot fit beside its badge onto the next line. The installed reconnect test correctly restored the query and cleared ranked rows, then tried to prove stale-result isolation against an empty list. The fixture now reopens the retained query before changing the publication. The full-transcript assertion stays in place.

The corrected batch passed all 64 selected native checks (2,413 filtered), including the installed reconnect and exact Send (41.773 seconds) and the native case witness across the installed transports (20.393 seconds). Board 11 passed at both widths in 83.24 seconds; its four public files passed the visible-cell and OCR checks. A separate decision 69 extension tracks the remaining role captures and the live read observation fences. The first two failed native runs retained 699,173,902 disposable bytes with no models. Automatic approval review blocked recursive cleanup of those verified directories. The small custody receipt is under the private console qualification root.

### Live Search and recorded activity under decision 69

The console takes a returned passage and its indexed revision from the same authenticated Search response. It compares the response with the current WindowScope grant and the catalog membership's root and path. A timeout in the separate status read marks affected members as “could not verify”. The query, ranked page and selected excerpt remain usable. The activity view preserves the click-bound trail rows and marks the cited source when its verification is unavailable. The browser and editor Search projections already use their originating reply. Their activity views check the grant and recording address, and their shared TurnActivity projection includes the native snapshot notice.

The installed one-index journey exposed that ordinary singleton discovery returns a frozen index observation. The console now uses the existing catalog indexes view, with the singleton watch option, to obtain the live grant without opening an index publication. A second run showed that the console repeatedly reported a revoked grant on each key. It now clears bound data and reports that transition once. The installed transcript covers reconnect, re-preview, exact Send anyway, reopen and attachment after republishing, and refusal following grant revocation. All 66 selected native tests passed in 65.653 seconds with 2,413 filtered. The case witness took 20.656 seconds and the reconnect and retained-passage journey took 41.148 seconds. Scoped all-target Clippy passed for the five Rust owners in 29.13 seconds.

Security review covers the console event loop, the live scope and Search owners, recorded activity, panel projection and the rich renderer, together with the I1 and installed I4 assertions. No service operation, wire field or deadline changed. The private qualification receipts use the `snapshot-read` prefix in the console observation worktree.

The two incomplete singleton I4 runs left another 699,339,760 bytes. Ownership and process checks found no live writers or model files. Automatic approval review rejected recursive removal of the two verified directories as blocked by policy. The four retained installations total 1,398,513,662 bytes. The private receipts identify the directories and the observed sizes.

The two terminal owner/child integration tests passed (15 filtered). The isolated Win32 driver restored the terminal on normal return, error, panic, Ctrl+C, Break and console close. Admin passed 286 tests with two skipped. The serialized shared UI suite passed 251 tests and skipped one. Its file-level teardown failed in `packages/ui/test/help.dom.test.mjs` on `CrashpadMetrics-active.pma` with `EBUSY`. Edge PID 192480 and owner PID 170100 acknowledged Browser.close. The job had 16 active processes at close, then drained and the owner exited with code zero. No process still referenced that profile at inspection. This joins the existing Windows Edge harness follow-up.

The full VS Code suite passed 1,157 tests with two skipped in 38.780 seconds. The original rebase run on `d4f2f27ee` also passed all three serialized Edge suites, including shared UI.

### Unverified outer status observation

At 80 columns, board 09 returned `combined_status_timeout` during the observation stage, with `fresh_brokerage_required` set and no confirmed selection. Its previously returned passage was still bound to the original window. The console now performs an authenticated catalog read through that lease before retaining the page and marking every selected member “could not verify”. Fresh admission validates the full grant and scope. Changed and revoked grants still refuse. The console uses the catalog's observation timestamp and leaves all publications unobserved. The native owner continues to prepare the actual preview.

The regression reproduces the retained 09-80 refusal, including the observation stage and fresh-brokerage flag. It checks the retained excerpt and bytes, a revoked grant, a narrowed scope and a timeout at a different stage. Scoped Clippy passed in 30.08 seconds. All 67 native checks passed in 68.005 seconds with 2,413 filtered. The installed reconnect and exact Send took 37.969 seconds. The case witness took 25.953 seconds. The Edge-idle I4 then completed boards 01 and 09 and terminal Start and Search at 120 and 80 columns in 142.82 seconds. All 16 files passed their visible-cell and PNG/OCR audits. Security review covers `live/scope.rs`, `live/search.rs` and `live/tests/passages.rs`. The receipts have the `outer-status` and `outer-selection` prefixes.

Admin passed 286 tests and skipped two. The file-level teardown in `packages/admin/test/browserReview.dom.test.mjs:12` failed on the profile lockfile with `EBUSY`. Edge PID 75684 acknowledged Browser.close. Owner PID 109316 reported seven job processes at close, drained the job and exited with code zero. No process still referenced the profile at inspection. The Windows Edge harness follow-up owns this recurrence.

Shared UI passed 251 tests with one skipped, and the complete VS Code suite passed 1,157 with two skipped. Both ran serially under Edge after the Admin run.

### Console gallery on the reviewed snapshot stack

Board 08 at 80 columns started with all three members unverified. Its saved viewport showed Contracts, Manuscript and QA exports each as “Could not verify” and zero published out of three. The capture driver had assumed all three statuses would be available before the role journey began. The driver now requires exactly one disclosure for each expected name, checks the revision format, checks confirmed absence against the fixture's actual missing index, and requires both displayed totals to agree with the individual rows. The private `gallery-intro-disclosures` check exercised that retained frame and the fully published Start frame. Four inconsistent totals, substituted names or false absence variants failed the check. This change is confined to capture tooling.

During the 120-column writer journey, the two evidence additions produced a ready preview for the exact prompt, contract and compatibility guide. The capture driver then requested another Prepare without a draft edit. That new operation returned the native `scoped_read_unavailable` refusal. The session ended without Send or a published frame. The driver now reads the latest native operation and the visible preview from the last evidence addition, checks the ordered citations including duplicates, the prompt, the omission count and the packet ID and digest, then issues the ordinary separately confirmed Send. A retained-transcript check accepted the exact preview and rejected the subsequent refusal, reordered evidence, a changed prompt and an empty transcript. The product still performs its own admission at Send.

All 14 role boards and seven terminal screens were captured in Edge-idle disposable I4 runs at `b31bdbb92`. Each width has a visible-cell transcript and a PNG checked by OCR. The 120- and 80-column frames are paired in the [console gallery](design/ui-review/parity/README.md#foreground-console). On Board 11, later publication of the fixture left both original observations and the acceptance available with their recorded revisions and a freshness warning.

| Private batch | Frames | Files | Live I4 time |
| --- | --- | ---: | ---: |
| `outer-selection` | 01, 09, Start and Search | 16 | 142.82 s |
| `outer-read` | 05, 06, 12, outgoing preview, permissions, sub-agents and palette | 28 | 398.48 s |
| `outer-case` | 11, including native acceptance and reopen | 4 | 86.23 s |
| `gallery-qa` | 08 and 10 | 8 | 199.62 s |
| `resumed-architect` | 02, 03 and recorded activity | 12 | 236.08 s |
| `fresh-writer` | 13 and 14 | 8 | 205.36 s |
| `resumed-missing` | 04 and the missing-index handoff | 4 | 50.79 s |
| `resumed-export` | 07, including the two exporter turns | 4 | 175.83 s |

After Orca restarted, the worktree and target had no matching Cargo, compiler, test, disposable service or Edge processes, and no recent partial compiler outputs. The interrupted architect batch had zero completed frames and no passing receipt. Both boards were restarted in a fresh install. The completed QA batch retained its independent I4 and audit receipts.

The final file audit matched all 84 source and destination hashes. Both widths have 21 PNG/text pairs at 1,440 × 864 and 960 × 864 pixels. Every PNG contains only image chunks. Five-crate all-target Clippy passed in 12.07 seconds. The complete serialized Edge suites passed 286 Admin tests (two skipped), 251 shared UI tests (one skipped) and 1,157 VS Code tests (two skipped). Repository checks passed for 12,537 public files and the whitespace check passed.

The final 67-test native run passed 66 and failed one in 82.342 seconds (2,413 filtered). `console_refuses_stale_passages_after_live_publication_and_catalog_changes` completed its first post-reconnect Send and obtained the changed-source warning after real publication. The subsequent confirmed Send anyway returned `workbench_packet_binding_mismatch`. The final native case witness passed. The same 67 tests passed in the earlier `outer-status` run at this product revision. The coordinator assigned the new failure to a separate diagnosis. The failing run and its service journal remain private. Its original harness dropped the scoped command transcript when it returned the test failure.

### Confirmed Send after a delayed native publication observation

The final gallery was accepted at `6a208d6da`. Its known live-test failure was investigated separately. The I4 harness now keeps the scoped native transcript in the disposable installation on failure. Test-only witnesses record packet hashes, clicks and native claim deadlines. The ordinary installed run after reconnect and actual publication passed in 41.24 seconds. The submitted packet matched the latest preview. Its post-claim publication read took 399,907 µs, and the owner had 4,159,589 µs left when it received Send.

In the controlled installed experiment the native owner admitted the confirmed snapshot with 4,998,638 µs on its claim. The read started 418,541 µs later. The driver suspended only its own foreground I4 client while that read was outstanding and resumed it on the owner's expiry event. The read returned after 4,620,794 µs. The owner received the unchanged packet 12,938 µs after expiry and returned `workbench_packet_binding_mismatch`. The original Send assertion remained in place and failed as expected for this experiment. A separate injected-clock test reached the launch boundary with a live claim and the absent-claim fallback with the same packet after expiry. The first, uninstrumented failure did not retain the scoped transcript, so its exact timing is unknown.

On the gallery base, the broker reads publications after obtaining the claim at `broker.rs:427`. The owner removes an expired claim at `claims.rs:68`. The absent claim at `host.rs:1337` leads to `pending_packet_owner`, which returns the binding mismatch. The test-only changes preserve all admission behavior and deadlines. The private summary is `temp/wb-console-visual/send-anyway-diagnosis.json`. The coordinator received the findings before any native Send change.

The coordinator authorized the native correction on the accepted gallery. The broker starts its conservative claim clock before handing the claim to the owner. The final status read uses the existing fenced IPC request and an absolute deadline that leaves at least one second of the five-second claim for relay. A missed advisory read yields “could not verify” for the frozen packet. Scope, grant, packet equality and current-owner checks still apply. A known scope failure takes precedence over freshness. The owner returns `workbench_send_claim_expired` only for an expired held click, and clears those markers on scope change or close. Other missing or mismatched claims keep their existing refusal. Expiry requires a new preview. The console, web and editor display “This Send expired before it started. Preview again.”

Security review covers the admission code and contract in `airk-core/src/workbench_admission.rs`, `airkctl/src/workbench/{broker,claims,host}.rs`, the owner wording, `airkctl/src/service.rs`, `airkctl/src/cli/session{,/workbench}.rs`, the browser Workbench refusal projection and the two client wording projections. Review the I4 observation hooks, named private fixture selector, controlled read test and generated lifecycle catalog with those owners. The work changes no service operation, claim TTL or owner relay budget. The original full-process stall and the fixed slow-service experiment are separate. The latter keeps the broker live while the verified disposable service’s reply is delayed.

The final five-crate all-target Clippy check passed in 24.49 seconds. All 73 selected native tests passed in 69.097 seconds (2,424 filtered), including the real reconnect and Send, native case witness, both deadline tests, Win32 admission guard and generated lifecycle vectors. The controlled I4 kept every original Send and scope-refusal assertion. With the isolated service delayed, the post-claim observation took 3.619259 seconds and Send reached the owner with 995,597 µs left. The frozen serialized request and delivered attachment matched, the admitted turn reported `could_not_verify`, and later grant loss still refused. This run passed in 40.58 seconds.

An intermediate run sent correctly but recorded an extra `combined_scope_unavailable` during the later catalog transition. The test now waits for a new native Search reply and its visibly cleared composer before advancing the catalog. The first version of the wait incorrectly used the tab name as the rendered heading. The retained viewport verified the corrected condition before the independent repeat. All intermediate transcripts remain in the private evidence archive.

The ordinary synchronized installed scenario passed in 41.02 seconds. Admin passed 286 tests with two skipped. VS Code passed 1,158 with two skipped, including the expired wording and single-use click. Shared UI passed 250 tests, skipped one and failed the existing Windows Edge job-owner teardown in `packages/ui/test/pageTitles.dom.test.mjs:13`. Edge PID 164860 acknowledged Browser.close. Owner PID 151516 reported 15 job processes at close and missed its shutdown deadline. Neither PID, another process using its profile, nor the profile directory remained at inspection. This recurrence belongs to the Windows Edge harness follow-up; the run was kept without a retry.

The Rust-emitted lifecycle refusal roster, regenerated Admin assets, VS Code compile, repository check (12,540 public paths before staging the replaced asset) and whitespace check passed. No paid client ran. Eight stopped disposable installations totaling 2,797,777,351 bytes remain private. Automatic approval review rejected their exact recursive removal as “blocked by policy”. The affected diagnostic transcripts and service receipts were retained separately under `temp/wb-console-visual/claim-review-evidence/`.

### Expired Send click retention · 4 December 2026

The coordinator approved the native Send admission fix at `18f089517` for landing with the console stack. The owner now consumes an expired click’s marker when it returns `workbench_send_claim_expired`. A second Send for that click receives the existing missing-claim refusal. The owner retains at most `MAX_CLICKS` markers, ordered by claim deadline so a late sweep cannot evict a newer expiry. Security review scope is the native Workbench claims store and the owner’s Send refusal path.

The earlier `pageTitles.dom.test.mjs:13` teardown is recorded in `temp/wb-console-visual/claim-final-shared.log`. Edge PID 164860 acknowledged closure with 15 processes in owner PID 151516’s job. The later inspection found neither PID nor the profile. The coordinator assigned that occurrence to the Edge harness and directed that the test be excluded from this run.

Scoped all-target Clippy passed in 23.04 seconds. All 74 selected native tests passed (2,424 filtered), including the second Send for an expired click, out-of-order eviction at capacity, and the installed reconnect and Send. The separate delayed-observation I4 passed in 47.79 seconds. Serialized Edge runs passed 286 Admin tests, 250 shared UI tests and 1,158 VS Code tests. They skipped two, one and two respectively, in addition to the explicitly excluded shared file. Repository and whitespace checks passed. The private `expiry-final-*.log` receipts record the commands’ results.

### Console input during idle scope refresh · 4 December 2026

On `cc6a1a7dd`, the console could dequeue a character before checking a due refresh, then discard that event and clear the composer when the scope was stale. The terminal now polls a due refresh separately, leaving the keyboard queue and active editor intact. F2 transfers the exact command to a single foreground event before the scope check, so a refusal cannot replay it. The native scope reset still revokes the old authority and clears stale Search results, previews and confirmations. Review the terminal event and scope invalidation paths in `airkctl/src/cli/workbench/chat/live.rs` and `live/terminal.rs`.

Scoped all-target Clippy passed. All 54 selected Windows console tests passed (340 filtered), including an injected refresh between `/exc` and `erpt 1` that checks the exact submitted command and an empty subsequent queue. The first isolated I4 attempt stopped before catalog revocation because the fixture expected a heading without its inline query. Its retained frame displayed the correct prefix. The corrected assertion passed against those same cells. The coordinator authorized one fresh installed run on unchanged product bytes. It passed in 35.913 seconds with zero retries and 99 tests filtered. It checked the prefix after the idle refusal, the exact completed line before F2, one excerpt refusal and one subsequent continuation refusal. Repository and whitespace checks passed. Private receipts are under `temp/console-input-race/`.

### Console input recovery on the landed Workbench stack · 4 December 2026

The coordinator approved the idle-refresh fix at `f5fa5897a`. On integration parent `3b6a545a1`, the same local editor now stays alive through owner recovery and fresh admission. Its active palette keeps the filter and underlying composer. Queued text, paste and backspace edit the focused line in arrival order. Action keys received during recovery are consumed before the new window accepts commands. The event tests cover both focused fields, a split Unix key sequence, and a fresh F2 that submits exactly `/excerpt 1` once.

Windows all-target Clippy passed with warnings denied. All 68 selected console tests passed in 16.734 seconds with 346 filtered. The standalone disposable I4 ran once with zero retries and passed in 43.610 seconds with 100 filtered. It restored the active palette and underlying composer after actual owner loss, then verified the exact command and separate continuation refusal after catalog revocation. At the Orca restart there was no orphan from this task and the standalone test had not started. Security review covers `chat/live.rs`, `live/reconnect.rs`, `live/terminal.rs` and both platform input backends and their decoder. Private receipts are in `temp/console-input-reconnect/`.

## 4 December 2026 · Native Store fixtures on the plain index

`prep/native-store-fixtures` starts from `tylerje/wb-integ` at `cc6a1a7dd`. The separate Decision 72 branch carries the three stale-test corrections at `2947ecbb2`, directly after `22bf9abbe`. Its Windows module run passed all three corrections. It recorded 25 passes, three pre-existing agent configuration failures, and 1,623 filtered tests.

The Decision 72 candidate and its B1 comparison shared 156 Store failures. In 140, fixtures opened a predecessor `current.sqlite3` publication through the plain current reader. Current cases now write the plain index and verify publication, snapshots, scoped selection, and physical integrity through its reader. Old-only Merkle graph, projection, journal, and change-history cases have direct refusal or missing-coverage controls. The remaining predecessor custody tests still exercise legacy bytes at their owning boundaries. [Plain index contract](../../crates/airk-store/src/index/CONTRACT.md)

Five imported-origin tests invoked a retired Merkle reader stub. They now publish the authoritative analysis resource, check private definition and relationship refusal and verify exact allowed fact and edge payloads. The other eleven failures used legacy scope metadata or error wording, read staged resources as retained files, or expected a collection handoff or recovery operation to discover a plain publication that its fixture had never created. The amended fixtures exercise the corresponding scope, resource, or lifecycle contract.

The first complete Store run selected 964 tests and returned 956 passes, eight failures and seven skips. The migrated tests reproduced two live reader defects before the source changes. Checked path lookup returned paths when cancellation became observable after the final candidate. Plain snapshot opening also inherited SQLite's five-second busy timeout, which prevented a two-second work admission from observing contention in time. The reader now checks cancellation and scope liveness at return, and snapshot opening applies the existing typed contention and bounded WAL recovery policy. [Current reader contract](../../crates/airk-store/src/current/CONTRACT.md)

The Windows shell, active interactive session and default file owner matched `TYAI\tdotn` and SID `S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP was unavailable. The seat reused `wb-send-fence/target` with incremental compilation enabled. Exact commands, timings and byte measurements are under `wb-send-fence/temp/wb-remove-arbiter/store-fixtures-*.log` and their `.disk` receipts.

The final Windows Nextest run passed **964 tests across 11 binaries**, with zero failures and seven skips. The focused run passed 12 tests with 869 filtered, including both reader regressions. All-target Store Clippy passed with warnings denied. Those three runs used the same Store patch hash, `BC57293B9F1BFD81F3229BF6526A9440BCED4DAF5BA71C78C13FD5649D0A36E5`. The repository check and whitespace check passed. The final batch took 301.3 seconds, including 272.3 seconds of test execution.

C: had 255,230,984,192 free bytes before the final batch and 250,130,219,008 afterward. The warm target and private temp rose by 3,816,691,615 bytes (3.55 GiB) from the initial Store measurement. All Store fixture and compiler processes exited. Automatic execution review blocked cleanup of the dedicated `store-fixtures-tmp` directory, which retains 6,298,678 bytes.

## 4 December 2026 · Store test removal follow-up

The [Store test removal audit](store-test-removals.md) accounts for all 105 removed test names between `cc6a1a7dd` and `b296852ed`. It traces 67 live cases to plain-index or retained-custody assertions and records the retired formats behind the other 38. The follow-up adds or restores 20 test functions over `b296852ed`. It covers request expiry, bounded fact and relationship reads, retained source and document evidence, ranked vector scope, process-death WAL recovery, and physical Verify of lexical omissions and retained corruption. It also restores separate projection and recovery receipt validation, independent damage-store failures, and exact owner-epoch and final settlement checks.

Windows Store Nextest passed **984 tests across 11 binaries**, with zero failures and seven skips, including one default-filter exclusion. The final run took 316.6 seconds, including 285.0 seconds of test execution. Scoped all-target Store Clippy passed with warnings denied. Both used `test-support`, the same patch hash `6C9B79AAED5C0FA0AAF7FF51C550F5C8073C8442FA42A62D3C5B55E439D25088`, and the warm `wb-send-fence/target` with incremental compilation enabled. Repository and whitespace checks passed. The installed service was outside the validation scope.

C: had 1,011,296,993,280 free bytes before the final run and 1,007,636,987,904 afterward. The target and metered temp grew by 169,115,794 bytes since the follow-up's first measured batch and by 3,525,673 bytes during the final batch. The verified Windows account and default owner remained `TYAI\tdotn` and SID `S-1-5-21-3678370870-3858642417-826968105-1002`. The restart interrupted the first focused compile before it produced a result. Commands, timings, disk observations, and final test results are under `wb-send-fence/temp/wb-remove-arbiter/store-followup-*.log` and their `.disk` receipts. The local TSV is `temp/store-fixtures/DELETED-TESTS.tsv`.

## 4 December 2026 · WB-RUST-TOOLCHAIN

Branch `prep/rust-1.100.1` starts at integration commit `cc6a1a7dd`. Commit `6cbee16ef` pins Rust 1.100.1 and workspace MSRV 1.100. Commit `e39867026` admits Cargo's Windows build-unit executable paths and requires parser review. Seven real Cargo and libtest captures cover the new location and compatible pretty-output counts. Commit `f03cf1411` contains the mechanical lint and Cargo warning fixes.

The default workspace build and all three all-targets Clippy scopes passed on Windows. All 22 Core receipt cases and all 20 `airkctl` console cases passed. The native suite selected 7,513 cases across 114 binaries. The combined receipts record 6,966 passes, 547 failures and 269 cases skipped outside the selection. The earlier B1 list accounts for 369 failures and its other three tests passed. The 178 unmatched failures are regressions under the requested comparison rule. The earlier run excluded 116 of those cases, and the comparison does not establish toolchain causality. After Orca restarted, recovery excluded the 55 recorded failures and completed the rest of the selection with retries disabled.

Local Windows runtime and native ZIP verification and the universal VSIX passed. The packaging Python tests passed 109 cases with 10 skips. Repository checks passed. The workspace doctest command found zero cases. The boundary, container and formatting findings reproduced on the integration source. The approved sibling worktree used the unchanged `wb-build` Cargo target with incremental output enabled.

The active user and default owner matched `TYAI\tdotn` and `S-1-5-21-3678370870-3858642417-826968105-1002`. Minimum observed C: free space was 164.33 GiB. The warm target retained 78.47 GiB in files created during the assignment, and cleanup reclaimed 83.06 GiB of authenticated duplicate fixture images. AIRK MCP was unavailable. Commands, expected and unmatched failures, disk samples and artifact identities are in the sibling worktree under `temp/rust-1.100.1/`.

### Rust 1.100.1 baseline comparison

From unchanged cc6a1a7dd, Rust 1.98.0 ran the 62 unmatched identities once with the same workspace features and CI profile. It reproduced 59 failures. The two service receipt cases and the Windows I4 private-pointer case passed on the baseline. The follow-up preserves receipt outcomes for a matching Cargo build unit when its generated filename cannot be displayed. It rejects malformed and credential-like paths. The Windows drain accepts an incomplete PID list only after the exact Job reports zero active processes with admission closed.

Rust 1.100.1 passed all 52 focused receipt, I4 and child-job cases after the fixes. All-targets Clippy with warnings denied and the repository check passed. The 116 earlier exclusions were left in place. The old launcher discarded child stderr for the fixture startup failures, so their wrapped logs cannot prove the exact schema refusal. The detailed comparison, fixture evidence, disk observations and run receipts are in temp/rust-1.100.1/ in the sibling worktree.

## 4 December 2026 · WB-NATIVE-FAILURES

The worker branch `prep/native-failures` started at `cc6a1a7dd`. The 103-case Windows baseline passed 25 and failed 78. Focused fixes verified 45 of the reproduced failures. All 33 remaining cases reproduced on `d8c4e54c2` in Nextest run `4de71c3a-fb6e-4f25-8aa4-d5cfde075ae5`. The 156 Store rows are tracked separately.

Commit `25acdad4e` reports semantic completion timing from the committed readiness. Security review covers `a49f0ff92` for source-policy authority before legacy disposal, `e6bd3f45a` for model custody, `b3933b020` for plain-owner relocation and integrity, and `d49ea89b8` and `dd45e29b4` for service diagnostic and cleanup fixtures. The unchanged model relocation test passed once the current owner was read under the relocation freeze. Corrupt plain scope and vector settings were refused at their respective stages before publication.

The 113 held cases include 59 combined reads and 26 service-runtime tests. The approved FixtureDiscovery commits had not reached `tylerje/wb-integ` at `4a6b7cbd2`, so the initial worker run left the full native selection pending. The private `wb-native-failures/temp/receipts/WB-NATIVE-FAILURES.md` report records the class counts, exact failures, review boundaries, commands and disk measurements.

The verified Windows account and default owner were `TYAI\tdotn` with SID `S-1-5-21-3678370870-3858642417-826968105-1002`. Rust 1.98.0 used a separate 25.88 GiB Cargo target inside the checkout. No paid calls ran.

### Rebased native validation

The fix stack on integration base `40482d23b` completed the Windows native suite at `3fc0483bba09a2905e927e03a8b8d9224d67a960`. Nextest run `782de8c3-d153-48b7-9a65-96fb3358f633` selected 7,303 tests across 115 binaries. It recorded 7,196 passes, 107 failures and 448 filtered cases. The run preserved the reviewed safety exclusions and the 156 B1 Store exclusions. The 27-case focused integration batch passed, including all 22 agent-config cases. The lifecycle batch passed all six cases before the four approved custody commits landed.

The related CLI integration targets remain with the B seat. The private `wb-native-failures/temp/receipts/WB-NATIVE-FAILURES.md` report records exact B1 identities, the remaining fixture and contract decisions, and the commits for security review. The final Windows shipping graph excluded the I4 fixture feature and its release cfg excluded debug assertions. Repository and whitespace checks passed. Workspace formatting reported drift in 31 files outside the fix-stack diff.

Rust 1.98.0 used the worker-local target and incremental compilation. C: had 938279178240 free bytes before the completed batch and 864360620032 afterward. The largest measured total across preparations and execution was 62193458268 worker bytes. The shell and default owner matched `TYAI\tdotn` and the verified desktop identity. No paid calls ran.

### Independent native review and vector repair

The follow-up commits preserve the reviewed range through `6b8534538`.
Security re-review covers the legacy rebuild gate at `cc672e1e2`, plain
relocation at `f3a6a1e7d`, and committed readiness and cleanup reporting at
`76623f686`. Marker-only legacy cleanup requires explicit policy binding.
Relocation refuses mixed storage and classifies a missing plain owner before
predecessor queries. Cleanup reports carry a content-free code and the
owner-private diagnostic log retains the cause. Readiness and timing follow
the committed publication sampled under the writer.

The fixture validation passed all 61 selected Windows cases with conflicting
caller Git controls, including the 22 agent-configuration cases. The private
scratch helper creates and verifies its own owner-only root. The scoped
genesis, standalone owner, hook and producer strict-read checks also passed.
The [native removal record](native-test-removals.md) identifies the surviving
test boundaries. The [known issue](known-issues.md) records the separate
prepublication model recovery window.

Decision 73 at `39df722ca` binds ready-vector repair to the active manifest.
It leaves uncovered shared canonical rows readable, records the deferred
count, and writes retired slots in the transaction that advances the row
mapping. The post-commit sweep compacts the verified extent under reader
exclusion. Windows Nextest run `6e46e925-8147-4000-b4a9-adcd36bfb762`
passed all 25 cases with 3,799 filtered, including stale refusal, interrupted
resume, pinned reader reclamation, invalid retirement witnesses and the
original bounded-turn test. Scoped Clippy passed with warnings denied.
A second run at `39df722ca` passed all 40 review regressions with 3,784
filtered. The shipping dependency graph excluded the IPC scratch and I4
fixture features.

These checks used Rust 1.98.0 as pinned by the reviewed branch, incremental
compilation, and the worker-local target. The latest completed full suite is
the older run at `3fc0483bb` recorded above. The follow-up receipts in
`wb-native-failures/temp/receipts/WB-NATIVE-FOLLOWUP.md` give outcome counts,
the remaining contract decisions, exact commands and disk observations.

## 4 December 2026 · Kernel residuals and native recheck

The six residual Kernel families covered 23 earlier failures. The retirement
record names their surviving plain-index coverage. Restrictive policy
publication at `996de2922` excludes held snapshots before confirming
success. The retired bootstrap and journal paths now return the typed
old-format refusal at `900809aa7` and `aebf4ce5c`.

Recheck changes cover decision 73 generation custody and quota at
`f77a92cb4`, shared scratch ancestry at `c710cfe23` and `aab2268ed`,
the committed enrichment outcome at `0fa210e4c`, and source edits across
approved repair at `1e152ed97` and `52fec7866`.

Windows Nextest run `87f0cc9f-e774-49b2-8a0b-25abbb5b2e3a` passed
47 tests with 3,772 filtered on `52fec7866`. Windows Clippy passed with
warnings denied. The IPC scratch helper also passed Linux musl cross-target
Clippy with tests enabled. The final measured worker output was 57.54 GiB.
Exact commands, test identities, owner checks and disk receipts are in
`wb-native-failures/temp/receipts/WB-NATIVE-KERNEL-RESIDUALS.md`.

## 4 December 2026 · Second native source-policy recheck

`2c9a7ba8a` releases the operation's shared slot selection while retaining
replacement ownership and the exact writer. Service Apply, recovery before
the application receipt, and receipt replay now pass the held-reader refusal
and release regressions. `12cf9b773` keeps the raw cleanup cause in the
owner-private sink and uses a stable code in policy receipts and status.

Windows Nextest run `61e3e985-0093-46cc-b8ac-b7ece80562de` passed 29 tests
with 3,518 filtered on `12cf9b773`. Windows Clippy and repository checks
passed. The worker retained 57.59 GiB. The review report and exact receipts
are in `wb-native-failures/temp/receipts/WB-NATIVE-POLICY-RECHECK2.md`.

## 5 December 2026 · Retained source-policy receipt recheck

Capsule status and registry receipt projections emit only
`current_object_cleanup_failed`. The private diagnostic sink receives the
original error. The regressions load path-bearing receipts, check status
before another apply and verify exact read-only resume evidence. They compare
the stored bytes before and after observation.

Windows Nextest run `37395d98-2f9f-4f72-a969-48cb875b3c3d` passed 61 tests
with 3,488 filtered. Scoped Windows Clippy with warnings denied, formatting
and repository checks passed. The exact commands and run receipts are in
`wb-native-failures/temp/receipts/WB-NATIVE-POLICY-RECHECK3.md`.

## 5 December 2026 · Final four-surface UI captures

The [assessment inputs](design/ui-review/final-assessment-inputs.md) cover four Admin pages, fourteen web and fourteen editor role boards, fourteen console roles at both widths and nine terminal designs. The private I4 services used the fictional project fixtures and deterministic clients. Product revision `305f0bcbf` supplies all four surfaces. Driver commits `d3f5db9c7` and `bcc59f64a` update the compact tree interaction, locate the compatibility guide through its own wording and verify a light ConPTY before launching AIRK.

All 28 graphical pairs passed pixel comparison against their reference and observed frame. Four Admin observations and 44 console PNG/text pairs passed the public-display audit. The light preview remained dark at both widths. The report flags the pre-existing Payments spec badge, single-result plural labels and the two terminal designs whose populated or combined states the fixtures do not show. The coordinator owns the assessment for user review before an installer build.

Windows Edge passed 284 Admin, 250 shared UI and 1,129 editor tests, with 2, 1 and 2 skipped. The 68 selected console tests passed with 338 filtered. The installed reconnect, publication and input test passed in 54.75 seconds with 92 filtered. The Admin asset check, extension compile/stage, frozen gallery verification, repository and whitespace checks passed. No paid calls ran.

The shell, current-session desktop and default owner matched `TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP was unavailable. The seat used Rust 1.100.1, its own `target/`, development incremental compilation and Cargo timings. The I4 test build took 3m 17s, the client/example build 1m 22s and the selected console test build 41.01s. The private `temp/final-ui/gallery-receipt.json` binds the 120 published file hashes to their observations and audit logs. The command receipt and test logs are alongside it. The 11 GiB warm target remains in the capture worktree for review. Automatic command review blocked removal of the 19 disposable editor profile and extension directories (398.5 MiB). They remain in the ignored capture area on this seat.

### 5 December 2026 · Boards 04 and 12 in web Workbench and VS Code

The project rail now uses the current member search observation. Payments spec shows **not published** when the native publication vector confirms absence. A failed or unverified read shows **unavailable**. A folder shown only for agent access says **in scope**. The shared count formatter gives each noun its own number in both Workbench hosts and their Help search views. Product commits `ef85b9b96` and `761bb180a` also allow the full index name and badge to wrap at word boundaries.

The [assessment](design/ui-review/final-assessment-inputs.md) links both revised boards in each host. The I4 web run verified two searched indexes, published Payments spec through setup, repeated the retained query, and verified three searched indexes and the updated badge. The editor opened the existing index setup from the partial result. Both Writer views displayed “1 result from the index, across 1 root.” Each host selected one installed capture test with 92 filtered (web 80.21 s, editor 89.11 s). Windows OCR, rendered-text checks and native-size pixel checks passed for all four pairs.

Windows Edge passed 284 Admin, 252 shared UI and 1,129 VS Code tests, with 2, 1 and 2 skipped. The sealed Admin check, editor compile/stage, repository and whitespace checks passed. The Rust 1.100.1 I4 build used the worktree target and incremental compilation, with Cargo timings (19.77 s). Source, command, artifact and validation receipts are under the ignored `temp/final-ui/board-fixes/`. No paid calls ran. The verified Windows account and default owner were `TYAI\tdotn` (`S-1-5-21-3678370870-3858642417-826968105-1002`). Automatic command review blocked removal of this run’s 12 disposable editor profile and extension directories (211.9 MiB). The coordinator owns integration and installer review.

### Light console preview and populated child roster · 5 December 2026

The two console boards were recaptured from the `3f803e0dc` gallery base. Each private Windows console began with background attribute `0xF0` for the light preview. The ConPTY observer checked the emitted canvas, panel and active-tab colors against the design. On the sub-agent board the local coordinator started two Claude Code fixture children through the admitted child route. The first completed its contract check. The second requested permission to edit the guide. The driver matched the permission to that child and selected its row before capture. The captured request was then denied.

Windows all-target Clippy and the Linux musl library Clippy check passed with warnings denied. The Unix check used the standard library matching the pinned Rust 1.100.1 toolchain in the private workspace. Runtime validation used Windows. All 71 selected console tests passed in 8.560 seconds with 338 filtered. The standalone installed console journey ran once with zero retries and passed in 44.674 seconds with 92 filtered. The light preview and populated roster journeys passed in 87.128 and 99.940 seconds respectively. Each included 120 and 80 columns. Win32 and ConPTY agreed on the visible rows, and all four PNGs and text frames passed the local disclosure audit. Private receipts are under `temp/console-final-assessment/` in the console worker checkout.

The saved disposition contains a review note and cited evidence. Its native record has no recording address or trail reference. The three Workbench surfaces reopen the decision and the turn’s activity separately. Terminal 06 remains a documented design gap. [Updated gallery and comparison](design/ui-review/final-assessment-inputs.md)

## 4 December 2026 · Windows native CLI and read regression sweep

The B seat validated `prep/native-failures-b` from the landed fixture-custody group at `40482d23b`. It used Rust 1.98.0, the seat-owned Cargo target and a checked private I4 companion. All native children ran as `TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`. No paid calls ran. AIRK MCP was unavailable for workspace navigation.

The first seat recorded 42 passes and 17 failures among 59 combined-read cases. This seat recorded 40 passes and 10 failures among 50 other selected cases. It held the damaged-source worker until the test could launch only through the private I4 image and exact control root. The landed lifecycle tests passed. Fixes updated CLI forms, equivalent read scopes and typed refusals, scoring and citation inputs, and predecessor quota credit. Three Merkle-only native-owner cases became one explicit native-boundary refusal and strict retained-damage regression under `7eba5dc1a`. [Removal record](native-test-removals.md)

The first combined run of the 108-case selection passed 103 with five combined-read failures. Protected saved-source verification also failed on the first seat's earlier revision when the new source fixture was under a linked checkout. The ancestor `.git` file is a deliberate refusal. Both revisions verified the same 71-byte source from an owned temporary parent outside the checkout. The Combined fixture now checks ancestry and supplies the service with private Git controls. The old installer-admission fixture reused the owner-only replacement runtime root and passed. [Combined fixture README](../../crates/airk-cli/tests/combined_reads/README.md)

Both provider cutovers passed after fixture placement was corrected. The two shared-root retirement cases then exposed a retired expectation from before `39231d519`, when the funding parent still had a separate Current journal child. The normal plain case now proves native retirement after immediate parent settlement. The interruption case holds the exact parent against unlink, observes the typed refusal after cutover, settles the physical parent while stopped, and resumes one catalog acknowledgment after reopening. Both preserve the exact original ordinary credit and check for leaked reservations. Native retirement and replay complete after the quota parent is absent. Store split contract (removed by decision 85)

The final native source `49246c87c` passed **108 selected Windows tests across 16 integration binaries**, including 59 combined reads, 26 service-runtime cases and 23 other regressions. Nextest filtered 285 cases. Both plain shared-root replacements and the installer-admission and Read Document follow-ups used checked external scratch. The overall final batch took 1,525.642 seconds, including 1,433.381 seconds of test execution. The focused Read Document and installer-admission follow-ups also passed. Scoped Clippy with warnings denied, repository checks and whitespace checks passed.

Review the CLI and MCP wire assertions, the private I4 worker and replacement-runtime fixture paths, and the exact quota-parent settlement and reopening tests. The earlier branch's separate `scoped_status_timeout` remains recorded in the diagnostic log. The Decision 72 candidate removes the retired Answer follow-up test. Landing was pending when the integration roster was checked.

C: had 868,734,758,912 free bytes before the final batch and 860,630,212,608 afterward. The checked target and private outputs total 23,497,834,847 logical bytes (21.88 GiB). The verified report and private logs are under `wb-native-failures-b/temp/receipts/` in `native-failures-b-report.md`, `full-selection-final.log`, and `full-selection-final.junit.xml`. The fixture and compiler processes exited.

### 4 December 2026 — Native CLI review corrections

The follow-up to `2674a0af1` validates the scratch base before creating files. Windows checks the native user's temporary area, rejects foreign mutation access, and retains the pinned parent. A Windows regression refuses a writable-by-others base before creating any child. The closed CLI argument checks pin the three new tools independently of catalog parity. The removal record names the retired owner subprocess.

The private Windows I4 service signals the first native split acknowledgment turn before unlink. The fixture holds the released parent across that turn, checks sharing error 32, settles the parent once, and resumes with the original terminal and release digests. It compares the ordinary grant's original path and bytes across interruption, retirement, and reopen. The scoring cache tests retain full transport parity, and the separate supported-offer oracle pins CPU and CUDA digests from the Windows catalog fixture.

All ten selected regressions passed across the focused runs. The first batch passed nine of ten and left a regular reservation after fixture shutdown. The follow-up waits for native process exit before inspecting quota. Four of five follow-up cases passed, including ordinary retirement and the three cache cases. The interrupted case stopped once during setup with `registry_response_unknown_retry_with_key` and then passed in isolation in 52.130 seconds at `1142b58b5`. Retained Nextest logs, JUnit files, Clippy receipts and disk measurements are under `wb-native-failures-b/temp/receipts/review-b-*`. Review covers the scratch boundary, private split observer and CLI schema assertions.

### 4 December 2026 — Shared native scratch custody

The Combined fixture now uses the first native seat's exact shared helper from `c710cfe23` and `aab2268ed`. The helper checks the current owner and the pinned ancestry before creating scratch. The Windows runner used the dedicated owner-only checkout sibling because its native Temp ancestor grants nonowner mutation rights. The Combined fixture still rejects checkout ancestry before creating sources.

At `2fc4aa162`, scoped Windows Clippy and all four selected Nextest cases passed, including the three custody refusals and the protected-source permanent trim. Nextest filtered 1,594 cases. The test-support feature, module registration and reviewed test-child process roster match the first seat. The disk observations and receipts are under `wb-native-failures-b/temp/receipts/shared-scratch-*`.

### 5 December 2026 — Combined-read landing recheck

The B follow-up retains the lander's `4053384aa` replay on `e621c1155`. One run of each Help and owner-settings test on clean `e621c1155` reproduced the landing failures. Decision 72 left 171 public command paths. The retained Help content yields a 173-line catalog that fits in 4 KiB, and the longer root CLI guide continues at line 44 through line 90. The surviving 173 resolved settings fields with child policy `(8, 8)` independently hash to `39b3007966111175`. Commit `b603e9a9e` pins these values.

The split check in `261ac115b` verifies the canonical data root belongs to its private fixture and the regular records belong to its split collections. It lets the quota owner sweep abandoned leases before asserting the exact original grant, one active reservation, 1,048,576 reserved bytes and an empty regular ledger. The original run retained the filenames alone. In the separate controlled witness at `999c99111`, a contended best-effort drop left a 16,384-byte record and an unheld lease for `combined2`. The native sweep removed both and retained the exact ordinary grant.

All three reported landing failures and all three renamed scoring cases passed in the corrected 59-case run with four threads and the lander's provider archive. The run finished with 56 passes and three different split failures. Both provider cutover cases received `registry_response_unknown_retry_with_key` while observing native split status. The uninterrupted shared-root case received `combined_read_unavailable` from the CLI during retirement while the paired MCP read succeeded. The controlled quota witness and scoped Clippy passed. Receipts and the exact selector are under `wb-native-failures-b/temp/receipts/landing-*`.

### 5 December 2026 — Split fixture scheduling qualification

Commit `76ea7934c` assigns the five Combined split I4 cases to the one-slot
Nextest native-service group. Both default and CI group plans confirmed the
same five cases. The other Combined cases remain parallel.

Windows Nextest run `75b491ca-ecf7-4106-98ee-cd6e8a065a37` used Rust 1.100.1
and the seat-owned incremental target. The single four-thread run passed all
59 selected cases in 419.071 seconds, with three slow passes and 43 cases
filtered. The target ended at 48,739,552,429 bytes. C: had 715,165,556,736 free
bytes before the run and 715,087,347,712 afterward. The command, artifact
hashes, group plans and disk observations are in
`wb-native-failures-b/temp/receipts/landing-split-group-parallel.log` and
`wb-native-failures-b/temp/receipts/landing-split-groups.log`. Concurrent split
and retirement under load remain open in [known issues](known-issues.md).

### 5 December 2026 — Admin split recovery acknowledgment

The Stack B landing at `030593388` exposed a fixture race. A split can
publish its Complete receipt while finalization is still Acknowledging.
The native cancel admission reports `invalid_registry_request` with
`retryable=false` while that acknowledgment is pending. Commit
`a24ab5e46` subscribes to private registry change notifications before
apply and waits for saved finalization before preparing recovery, under
the fixture's original 90-second deadline.

On Windows with Rust 1.100.1, Nextest CI run
`fa8c284c-3785-4317-ba13-ad4fc9d9bbdd` passed the case alone in 21.394
seconds with 19 skipped in its binary. Three-thread CI run
`e0682620-5f5b-44eb-abe5-d57dc39fba37` passed it in 21.498 seconds,
overlapping other live Admin I4 fixtures. The 24-case context recorded 18
passes and six failures, with 98 skipped. The catalog settings test
reproduced the lander's `extraction_policy` mismatch. The five Combined
split cases refused this run's temporary parent because it did not use
the checkout's approved `-source-scratch` name. The context establishes
concurrency with the Admin I4 fixtures. The full workspace gate and
Combined split overlap were outside the validated scope.

Scoped Windows Clippy, formatting and repository checks passed. The
exact commands, disk measurements and JUnit receipts are under
`wb-native-failures-b/temp/admin-split-030593388/`.

### 5 December 2026 — Admin service styling and the project rail

Commit `5a1d8618d` on `prep/admin-style` brings the Admin service pages onto the Workbench card, navigation, typography and action styles. The project chooser gives each project its own row. Both Workbench hosts keep the full “not published” label on one line. The [assessment](design/ui-review/final-assessment-inputs.md) compares the four refreshed service captures with the Workbench design and includes both new board 04 pairs.

The Windows Edge suites passed 284 Admin tests (2 skipped), 252 shared UI tests (1 skipped) and 1,129 VS Code tests (2 skipped). The Admin drift and inventory checks, editor compile and staging, repository check and whitespace checks passed. The private I4 Admin run checked the project reads, followed the Local scoring link and exercised both theme settings on the Records chooser. The web and editor board 04 runs each measured the badge, opened index setup and returned to the retained search. All three I4 selections passed one test with 92 filtered. Windows OCR and rendered-text checks covered all six captures. Pixel comparisons verified that both panels of each board pair retain their source dimensions and content.

The worker verified the interactive account and default owner as `TYAI\tdotn` (`S-1-5-21-3678370870-3858642417-826968105-1002`). AIRK MCP was unavailable. Rust 1.100.1 built the I4 tests in 3m 57s and the client in 1m 17s with development incremental compilation, Cargo timings and the private worktree target. The editor fixture required byte-identical libtest images staged in its checked directory. The successful run followed an initial activation failure with Cargo's build-unit paths. No paid model calls ran. Source and artifact hashes, commands and timings are in `temp/admin-style/receipt.json` in the worker checkout. Automatic command review blocked recursive cleanup of four disposable editor directories totaling 73,976,820 bytes. Coordinator review and integration remain.

## 5 December 2026 · GTE-S2 packaging and portable phase 1

The Windows packaging seat prepared `prep/gte-packaging` from
`tylerje/wb-integ` at `36196d25582ecb28d647dd315022951a9be3d1a5`.
The final INT8 catalog came from signed scorer commit `696cc451a`. The
packaging changes are in `402669ea1`, `72e3c6f79`, `35713e694`,
`1b41f56c7`, `8eebd6549` and `bffd55cb7`. Security review covers the
model allowlist and signed custody, the old Qwen release lane removal,
and the portable manifests and VSIX. The Windows fixture has a separate
[security proposal](portable-i4-fixture-proposal.md) at `6ab2063f6`.

The guarded shell and active Explorer session used `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. The default owner and all
new cache and staging files matched that SID. The three publisher inputs
in the ignored `temp/gte-embedded` cache were checked against the pinned
revision and the final catalog. The seat reclaimed the obsolete
299,592,530-byte local graph copy after verifying the retained publisher
original. C: had 664,612,036,608 free bytes before the one staging copy,
with a reservation of 154,468,767 bytes and a 150 GiB floor. The verified
staging copy was removed and measured free space was 664,612,024,320 bytes.
The small test folders settled and the three-file build cache remains
available for a follow-up build.

Five files were staged and independently checked through the native
Windows and Linux inventory path. Those files add 154,468,767 bytes before
compression to every service payload. The macOS app has the same resource
increase. A streaming compression measurement on only those five files
gave 111,144,674 bytes with ZIP deflate (Windows and both macOS portable
targets), 111,115,882 bytes with gzip (Linux installer and portable),
and 109,384,656 bytes with an LZMA2 XZ proxy for the Windows Inno installer.
These figures exclude archive framing, the portable VSIX and changes to
the native images. Measuring the complete signed files and the notarized
DMG remains part of artifact qualification. The standalone VSIX has no
model contribution.

Validation ran on Windows with Python 3.13 and private temporary roots.
`python -B scripts/package-workbench-model.py --cache temp/gte-embedded`
verified all build inputs, and `pwsh -NoProfile -File scripts/check-repo.ps1`
and `git diff --check` passed. The workflow parsed as YAML with nine jobs.
The expanded packaging and release-contract run selected 204 tests and
skipped 13. Its errors were three target subcases in the existing trained
model notice test because the fixture had no gte files. The fixture now
supplies independently pinned bytes and still checks the original notice
assertions. `python -B -m unittest scripts.tests.test_package_native` then
passed 17 tests in 8.011 seconds.

The expanded container-related run selected 170 tests and skipped 10.
Three failures also reproduced in 1.874 seconds on clean
`tylerje/wb-integ` at `ef7557ea4970d3a6da6e91e67a36739dcd5137e4`. The
Docker input lists omit Admin imports such as `RunEvidenceReview.tsx`,
external Rust fixtures such as `window_connection.json`, and the
`tool_names.py` import of the smoke driver. Those defects predate the gte
input additions. Docker execution and correction of those base gaps
remain outside this evidence.

No Cargo target was used. The current Windows journey awaits the
integrated signed pair and the approved debug-only fixture implementation
before expansion, setup, service startup, a reranked search, replacement
and removal can be exercised. Installed qualification, platform signing
and notarization remain open. No publication ran.

### GTE-S2 review corrections and FP16 amendment

The coordinator restored the FP16 graph in Decision 74. The signed scorer
catalog `afbc4945d` was applied as `1cb9b6409`. It pins the six files,
including the 751-byte combined-graph attribution. The build-cache FP16
copy was restored from the verified publisher reference under the same
Windows SID. C: had 661,063,892,992 bytes free before reserving 299,592,530
bytes for the copy and 660,767,748,096 bytes free afterward.

Signed review corrections are `3b50a1329`, `ac9f70278` and `d2052c079`.
The retired Windows-only Qwen packager, signing transfer and runner had
no hosted caller after the release lane was removed. The sole remaining
uses of those Python filenames in the cutover test and rule are archival
literal examples. Docker input lists now name the new gte reference
and panel fixtures. The separate scorer stack supplies those files and
retires the compiled Qwen consumers.

The six model files contribute 454,061,307 bytes before compression to
each service payload. Model-only measurements for the new roster follow.

| Artifact | Model contribution |
| --- | ---: |
| Windows Inno EXE | 374,393,436 bytes in the LZMA2 XZ compression proxy |
| Linux x64 installer and portable tar.gz | 385,654,877 bytes under gzip |
| Windows x64 and both macOS portable ZIPs | 385,686,289 bytes under ZIP deflate |
| macOS app within each DMG | 454,061,307 bytes before disk-image compression |
| Universal VSIX | 0 bytes |

The Windows and Linux installer and the four portable numbers count
compressed model streams without archive framing or the portable VSIX.
Final signed artifact and DMG size differences remain unmeasured.

The packaging lane selected 195 tests in 77.631 seconds, with 13 skipped.
The skipped real Inno test subsequently ran with the guarded provisioned
6.7.1 compiler and the pinned extractor. It exposed an unsupported
`/NI` argument. After its removal, all 21 Windows packaging tests passed
in 8.677 seconds. The real test extracted the six pinned inert members
from the installer EXE and verified that omitting the notice made
compilation fail with no EXE. Directory junction tests exercised both the
model directory and an ancestor. The fixture ran no setup executable.

### GTE-S2 Decision 75 and private Windows verification

The packaging stack was rebased onto scorer commit `a3b02b774`. Earlier
packaging review defects are closed. The five Docker reference sources are
present, and exact GTE roster and Docker COPY/ignore parity tests passed.
The remaining Admin import and native fixture coverage failures and the
separate `tool_names.py` smoke import also reproduced on
`tylerje/wb-integ` at `ef7557ea4`. The clean-tests seat reports a
correction at `49b7ad197` for integration.

Decision 75 is in scorer-base commit `9b80aafed`, cherry-picked from
GTE-S2 `1c4151bf5`. The native and editor record readers reject the former
flat portable executable paths. Packaging commit `3a5f55082` places the
Windows and Linux gte files beside `runtime/`. The archive root carries
one native inventory for all placed files. The outer release manifest
binds both the portable manifest and the I4 inventory. Fixture and native
placement commit `e59144e69` keeps the guarded caller checks on the nested
native paths. Commit `bed83737d` adds explicit portable uninstall
consent with Keep by default and preserves the installer-managed purge
requirement. Security review of the revised placement and removal scope
is pending.

The verified Windows human was `TYAI\tdotn` with SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. Rust `1.100.1` used the
private `target/gte-i4-windows` target with incremental compilation.
The original guarded fixture lane passed nine selected Windows tests and
the feature-free lane passed both shipping argument-refusal tests. The
shipping normal/build Cargo graph with `airk-cli/local-inference` had
zero `test-i4-fixture` edges. After the Decision 75 changes, scoped
all-target Clippy passed in 104 seconds and Nextest passed all 14 selected
Core, IPC, service and CLI tests with 1,978 filtered. The Cargo timing
receipts are `cargo-timing-20261205T160249142Z-fa6926309d0b50b6.html` and
`cargo-timing-20261205T160436575Z-fa6926309d0b50b6.html`. The 41-case
portable, Windows packaging and split-receipt run passed 40 with the
previously exercised real Inno case skipped when the compiler fixture
was absent.

On `252d0ecf6`, the exact release command
`python -B scripts/package-workbench-model.py --verify-portable-runtime temp/gte-probe-d75`
passed on Windows. Its source image was the scorer seat's private
`a3b02b774` probe binary, SHA-256
`a31bd0b42b45436590da95eed858c889e8b7b5b52d11f5794884bfa5089f06ad`.
Both its portable and installer-shaped copy used the authenticated six
files and matched the compiled catalog SHA-256
`cf48ac88ad9c15d69e5671a93e33a59c8ebb1c1b7ff34166312c5543ab163260`.
CPU logit was `3.27062726020813` in both cases, equal to the frozen
reference. Tolerance passed, with peak resident bytes `414789632` and
`414720000` respectively. The local probe copies were removed after
checking the retained model cache and executable. Free C: bytes rose
from `522799771648` to `523593080832` across cleanup. This probe used no
installed service or release signing.

A second Clippy and Nextest run on `252d0ecf6` passed in 53.42 seconds
and 50.29 seconds of build time, respectively. Nextest passed the same
14 checks, including the independent model-member substitution, with
1,978 filtered. Its timings are
`cargo-timing-20261205T161056646Z-fa6926309d0b50b6.html` and
`cargo-timing-20261205T161152809Z-fa6926309d0b50b6.html`. The combined
114-case Python lane ran in 92.285 seconds with seven skips and four
errors from the upstream Help check for deleted scorer operations.
Repository validation stopped earlier at the deleted Qwen source link
in the scorer contract. The surfaces stack carries the owning edits.

The signed private Windows journey still needs the reviewed integrated
pair and matching VSIX. Expansion, setup, startup, a canonical reranked
Search result, replacement against kept roots, keep-data removal and
explicit purge remain separate live acceptance checks. Final signed
artifact sizes and installed macOS/Linux qualification remain open.
Nothing was published.

### 5 December 2026 — GTE-S3 Help and settings controls

On `prep/gte-surfaces`, `4eaa166d8` records decision 74 as amended to one approximately 151 MB INT8 graph on CPU on all platforms. Native Help and the generated shared catalog describe both default-on switches, fallback and fingerprint verification. `1a3212ac5` removes acquisition controls from the browser and editor, preserves the reviewed settings revision and retains the final Admin definition-list layout from `ef7557ea4`. The coordinator assigned native CLI parser and transport changes to GTE-S1. GTE-S3 adds console presentation after those changes land.

The shell, session 1 Explorer and default file owner matched `TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP was unavailable. The checkout, dedicated Cargo target and child temp directory are in `wb-gte-surfaces`. The seat reserved 32 GiB for Cargo and 2 GiB for other outputs with 672,705,576,960 bytes free and a 150 GiB floor. The subsequent ownership audit covered 7,023,832,063 bytes across the build, dependencies, extension output and process temp. No paid calls or installed-user AIRK operations ran.

On the pre-rebase source with the CPU-only Help, `cargo nextest run --profile ci -p airk-mcp --lib --no-default-features --locked --offline --timings -E 'test(ui_pilot_help_native_cases) | test(help_content_manifest_matches_native_owners) | test(current_help_tasks_have_complete_native_guides_and_continuations) | test(docs_are_well_formed_unique_and_small)' --no-tests fail` passed 4, filtered 204, in 0.085 s. Rust was 1.100.1, incremental on, target `wb-gte-surfaces/target`. The timing receipt is `target/cargo-timings/cargo-timing-20261205T145559854Z-578fd19a63f7a338.html`. The focused Edge, Help and status suites passed 19 and skipped the authenticated installed-Help case without an I4 entry URL. Admin asset drift passed for four files before rebasing on the final styles. On the temporary CLI implementation, 57 console tests passed, 332 filtered. These results do not qualify the integrated scorer.

Next, consume GTE-S1's committed Rust and generated TypeScript, bind verification, active route and scored context IDs, regenerate parser Help and assets, and capture the combined build through private I4. At this checkpoint the Help coverage check identifies nine retired scoring registrations still present on the base branch. The earlier repository check passed on the initial documentation change. The final combined check and captures are pending.

### 5 December 2026 — GTE-S3 status, context disclosure and Help

The Admin, Workbench web, VS Code and CLI views consume the service's `airk.workbench.scoring-status/2`. They report the built-in model and revision, file integrity, active route and the two independently controlled settings. Browser and editor Prepare preserve the native scored IDs and the unscored selection. Console Search displays the native rank order while keeping each excerpt's ordinary number. The reviewed surface commit is `dde72ebfa`; the console projection follow-up is `76ab0d419`. The scorer owns the typed contracts and their Rust-generated clients. The coordinator received the revision-check, scope-binding and model-acquisition boundary changes for security review.

The Copilot review of `dde72ebfa` reported two P2s and one P3. `491bb784a` corrects the README defaults and installed weights. `dd8ed5d68` retires the acquisition relay in the four native contracts. `5c50cd5ac` explains the Screen context switch in both Clap commands, the generated CLI reference and the bundled Help. Native local-scoring Help uses 1,694 UTF-8 bytes of the 2,000-byte topic limit. The I3 projection on `37968278a` regenerated all 12 observations byte-identically.

Windows checks ran as `TYAI\tdotn`, SID and default owner `S-1-5-21-3678370870-3858642417-826968105-1002`, verified against the interactive Explorer session. Rust 1.100.1 used `wb-gte-surfaces/target`, offline, with `CARGO_INCREMENTAL=1`. The full serialized Node 24.15.0 suites ran with `node --test --test-concurrency=1`. Admin passed 284 and skipped 2 in 79.4 seconds, shared UI passed 252 and skipped 1 in 57.4 seconds, and VS Code passed 1,130 and skipped 2 in 43.8 seconds. The shared suite uses the repository root so esbuild reports the workspace-relative inputs; the extension suite needs the private worktree's ignored `artifacts` parent. Earlier invocations without those prerequisites failed. The altered parser Help also passed the focused Edge/Help checks, 7 passed and one private-entry case skipped after rebuilding the packaged extension. Admin's four sealed assets passed `npm run check --prefix packages/admin`.

`cargo clippy -p airkctl --lib --tests --locked --offline --no-default-features --timings -- -D warnings` passed in 55.27 seconds before the console Search regressions. Nextest CI `63838965-9671-45ee-9a97-96bffa5edb81` passed 65 console and Help cases, 532 filtered. After the interactive Search follow-up, `845d9414-d343-44a7-93a8-7b662e8f2de0` passed 59 console cases, 331 filtered, in 3.425 seconds. The new regression checks that a higher-ranked second result retains the command `/excerpt 2`, an expired deadline discloses ordinary order and a mismatched scope is refused. Native owner, Edge and drift receipts are in the ignored `temp/process/gte-*.log` files.

For the private capture, 454,061,307 bytes across six files matched the gte catalog before and after copying. The MiniLM inputs matched their own manifest, and the script verified the pinned static ORT build. On `02d0d91eb`, the local-inference I4 service and capture harness built in 3m29s. With the approved source-scratch sibling, the real service refused startup before health because the fixture lacked finalized Inno custody. The scorer seat owns the portable-layout correction. The retained private transcript is `temp/process/gte-i4-capture-sibling.log`. The public gallery still needs successful installed captures.

After the parser change, nine native Help, CLI and pilot owner drift checks passed (589 filtered). Repository checks passed on 5,165 public files, with 367 Help mappings and four existing pending categories. Removed Qwen source links in the dated scorer-switch assessment now point to the exact revision it assessed. The I4 capture, OCR and gallery remain separate acceptance checks.

### 5 December 2026 — GTE-S3 installed scoring and macOS route amendment

The Windows private portable I4 fixture at `8b30b4d66` started successfully. The next signed scorer revision, `a3b02b774`, let the running service find its verified model beside the portable runtime. On that base, the signed Copilot fixes are `f581f6882` (README), `07915af2f` (retired acquisition contracts) and `940e8f40b` (parser switch and Help). Workbench web now maps Find Code scores to the same native result pointers as the editor. Its regression covers ranked primary locations, retained supporting locations and timed-out scoring. That change is `2a0c6c630`. The owner-scope checks and new pointer projection are flagged for the coordinator's security review.

In the successful installed run, Fictional Project 2 returned all four seeded passages. Their displayed ordinary ranks were 3, 4, 1 and 2 in scored order. Admin and the project both showed the pinned gte revision, verified fingerprints, the CPU route and the two settings on. The three 1520 × 1000 captures each passed rendered-text and Windows OCR checks. [Gallery and assessment](design/ui-review/final-assessment-inputs.md)

The fixture command was `cargo test -p airk-cli --no-default-features --features test-i4-fixture,local-inference --test combined_reads --locked --offline --timings -- --exact combined_reads::ui_review::capture_ui_review --ignored --nocapture`. Rust 1.100.1 used the private `wb-gte-surfaces/target` with incremental compilation on. One installed test passed, 101 filtered, in 23.02 s after the 3.43 s warm build. The timing report is `target/cargo-timings/cargo-timing-20261205T162954850Z-578fd19a63f7a338.html`. The audit log is in the private `temp/wb-final-ui-review/captures-tooRdh/raw/` batch. The separate Code search for `wb_probe` returned the native refusal `scoped_read_unavailable`. Its request and response are retained under `captures-VhGOVm/raw/failed-scoring.txt` in that same private review directory. The coordinator referred this to the scorer seat for comparison with the pre-gte build. The current Code board is pending.

The final serialized Node 24.15.0 runs on the Find Code change passed 285 Admin tests (2 skipped, 59.65 s), 252 shared UI tests (1 skipped, 46.22 s), and 1,130 VS Code tests (2 skipped, 37.16 s). Receipts are the three `temp/process/gte-final-ui-*.log` files. The later macOS deferral in `8e488e4cc` updates native Help, shared Help, the editor guide, the release notes and the Marketplace text. The Mac Neo measurements and follow-up are recorded in [Known issues](known-issues.md). The native scoring topic uses 1,683 of 2,000 UTF-8 bytes. Both Rust transport owners regenerated all 12 I2/I3 observations byte-identically. The native drift run passed 7 checks (739 filtered) in 0.362 s after a 2m13s build, Nextest ID `130b659f-5494-4bbd-b22a-cbd655c31aff`. The focused Edge Help run passed 6 with 1 private-entry case skipped. The matching extension compiled, all four sealed Admin assets matched, and check-repo passed on 5,144 public files, with 367 Help mappings and four existing pending categories.

The final ownership audit verified 31,119 target, extension output, private capture, cache and scratch paths under the interactive human SID. Removing the earlier rejected fixture's six model duplicates and two executable copies reclaimed 838,697,211 bytes. The small refusal receipts and one verified model cache remain available for the pending Code board. Free space on C: was 498,831,507,456 bytes after the checks.

On integration candidate `2a64fa958`, the Admin navigation fixture now supplies the default-on settings and checks both rendered labels after Local scoring opens. Its service-read and project-navigation assertions still apply. The focused case passed. The full Admin suite on Windows Edge with Node 24.15.0 (`node --test --test-concurrency=1 packages/admin/test/*.test.mjs`) passed 285 tests in 56.25 s. Two tests require a separate private native scope capture and were skipped. The harness left no browser profiles or markers. The receipt is `temp/gte-admin-edge-2a64fa958/admin-edge.log` (SHA-256 `3ab134b26f5495818e8602da6474fe10b22f2499e3c9f710743092424e0e1164`).

On integration candidate `58acc2e6a`, the Windows console review drivers and the debug I4 client use the portable layout from decision 75. The four drivers require the exact client in the same fixture as the control state. The native example, vendor binding and observation journal locate that root through the portable executable contract. Client, service, state and owner-stdio checks still apply. On 5 December 2026, the stale-passage journey passed in 62.986 s and the T07 command palette rendered at 120 and 80 columns in 31.993 s. Each Nextest run selected one test, filtered 524 and used zero retries. Four incorrect client paths were refused. Repository checks passed for 5,150 public files. The commands, toolchain, target, timings, image fingerprints and ownership audit are in `temp/gte-console-i4-layout/` in the surfaces worktree.

## 5 December 2026 · CLEAN-TESTS Windows validation

The isolated `prep/clean-tests` worktree started at `ef7557ea4`. The shell,
active Explorer session and default owner all resolve to `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP was unavailable.
Desktop fixture tests use the private I4 companion and the approved
`wb-clean-tests-source-scratch` sibling. No paid calls ran.

The source baseline checked out and owner-audited 5,178 tracked paths. C:
reported 660,525,056,000 free bytes after checkout. The first native compile
reserved 100 GiB for the worker's target, Cargo global cache and child scratch
above the 150 GiB floor. Cargo reported 14m 29s for compilation. The guarded
command and output audit took 1,016.4 seconds and kept the Cargo timing file.
The native baseline reserved another 25 GiB for test scratch. C: reported
511,979,483,136 free bytes during the baseline. The baseline uses Rust 1.100.1, Nextest
0.9.148, the local `target` and `CARGO_INCREMENTAL=1`. It started 6,050 cases
across 113 binaries, with 139 skipped including three CI-profile exclusions
and the dispatch's GTE-S1 selectors. The exact build and run commands, images,
elapsed time, exit status and JUnit are recorded in local `temp/receipts`.
The integration predecessor's receipt contains 72 failures. The fresh Windows
baseline ran all 6,050 selected cases, with 5,977 passes, 73 failures and 139
filtered cases. Nextest took 5,000.4 seconds after compilation. Seventy-one
failure identities matched the predecessor, and the Admin shutdown witness
passed on this run.

| Class | Observed result | Local commit |
| --- | --- | --- |
| Edge FileList fixture | Baseline Admin stopped at the Evidence tree test with 283 passes, one failure and two skips. Using native `paths` and its exact result pointer passed the focused Edge case. Two serialized full runs each passed 284 Admin, 252 shared UI and 1,129 editor tests, with 2, 1 and 2 skips. Each run verified 32 browser jobs with zero active members or leftover profiles. | `d3d256dff` |
| Container COPY closure and shared tool-name import | Exact Cargo test inputs and transitive Admin source now enter the public COPY list. The isolated copied harness resolves the existing Rust-emitted name table. Four baseline findings covered two inventory assertions, the copied smoke import and the discovery import. On the final candidate, container inventory, provenance and smoke contracts passed 31 tests with one Windows symlink skip. | `49b7ad197` |
| Hosted Help receipt validator | Removed reference to the retired optional release path. The same strict current publication validator checks the receipt. Three tests passed. | `4fff59ccb` |
| Packaging contracts and VSIX stage | On the final candidate, 174 cases passed and three Linux ELF cases skipped. The verified compiled extension stage is in `artifacts/clean-tests-vsix-stage`. | Validation evidence only |
| Rust source formatting | Rustfmt found 15 paths at `ef7557ea4`. The mechanical commit fixes all 15 and retains a path roster in the receipt. | `b7a47a640` |
| Tests of archived features | The predecessor receipt attributed 42 of 72 native failures to the retired Bearing prompt checks and replay. Decision 72 retired the implementations used by 24 stale Python modules and three cases in mixed modules. The recorded removals name the preserved revisions and surviving coverage. | `e6935e009`, `5b8f82225` |
| Private build and upgrade harness | The staged script closure carries the existing split receipt validator, metadata and owner checks. The validator resolves its sibling in an isolated interpreter. | `41814bfee` |
| Benchmark and client fixtures | The benchmark validates the current pair and installation identities. The raw HTTP fixture drops the retired Gather Context operation and the U110 fixture pins the qualified timeout independently. | `d921e1b39` |
| Python discovery | The baseline reported 1,540 tests, four failures, 52 errors and 24 skips. The first correction reduced the remaining failures and errors to four each. With 24 archived modules removed, GTE-S1 excluded, Node 24.15.0 on PATH and the guarded installer-alias fixture set, final discovery on `3e0139e5a` ran 1,765 cases in 335.6 seconds, with 1,744 passes, 21 skips and zero failures. The receipt reports unchanged consumed inputs. | `49b7ad197`, `4fff59ccb`, `e6935e009`, `41814bfee`, `d921e1b39`, `5b8f82225` |
| Repository and source policy | The repository check on the native candidate passed for 5,141 public files, including equality of AGENTS.md and CLAUDE.md. Workbench Help retained four tracked pending rows and reported zero errors. The Cargo source guard reported success for 417 registry and Git packages. | Validation evidence only |

Security review covers the browser wire fixture, the container and staged
source custody, the published Help receipt check and the native service,
wire and custody fixtures. Docker image compilation and signing are outside
the recorded Windows inventory and staging checks. GTE-S1 owns
`workbench_scoring`, `scoring_qualification`, `model_download` and the Qwen
witnesses. No private model inputs entered the tracked patch.

The baseline test binaries were built from `ef7557ea4`. Nextest reported
startup before the native source removals and fixture edits. The baseline
console case used the ordinary I4 CLI and stopped before Preview with no
verified vendor permission. The matching `i4_console.exe` is the repository's
verified fixture adapter for that case. The candidate uses the isolated CLI
for service fixtures and the isolated console for console journeys. Focused regressions used the native candidate after the baseline runner
released the worker's target.

| Native baseline cause | Cases | Correction or pending decision |
| --- | --- | --- |
| Retired automatic Bearing hook additions and replay | 42 | The removal record names each case and the retained revisions. `e6935e009` |
| Moved CLI commands, flags and project selection | 14 | Use the current settings, index, agent and tools routes with the same independent input and output checks. `d0652f8f8`, `3e0139e5a` |
| Reviewed fixture installation and retained storage ownership | 7 | Keep the subprocess and restart in the private fixture. Exercise recovery on the original catalog owner and verify the plain index's committed revision. `3e0139e5a` |
| Refusal text and Explorer template request | 3 | Compare the complete refusal with the current CLI prefix and preserve the recorded missing-template case. `d0652f8f8` |
| Legacy hook capability expectations | 2 | Assert the private recorder's platform capability and preserve receipt, wrong-instance, wrong-image and silence checks. `d0652f8f8` |
| Retained-only read routes | 2 | Hold the actual selection manifest for contention. Compare provider outage through native and CLI, and assert former HTTPS operations return `UNKNOWN_TOOL`. `3e0139e5a` |
| Native MCP catalog inventory | 1 | Include the independently specified `read_document` operation from decision 64 and compare both Workbench read definitions in the CLI catalog. `3e0139e5a` |
| Console fixture image | 1 | Select the verified console adapter that binds a private vendor; the remaining fixtures use the ordinary isolated CLI. `3e0139e5a` |
| Split-status registry timeout | 1 | The read returned `registry_response_unknown_retry_with_key`, the documented concurrent retirement defect. The unchanged witness passed in the final suite. The recurring risk remains in the existing split-and-retirement issue. |

Self-review checked the current source contracts, preserved typed negative
cases and compared the candidate to the historical failure receipts. Every
one of the 33 focused cases passed on corrected inputs. Scoped Clippy passed
with warnings denied for the changed CLI test targets. The dependency build
still reports the excluded scorer's dead-code warnings. The compile-only
workspace run and the owner audit of 282 native executables and libraries
completed before the final workspace run on `3e0139e5a`.

| Security review area | Commits | Boundary to review |
| --- | --- | --- |
| CLI and Admin wire fixtures | `d3d256dff`, `d0652f8f8` | File-list response pointer, project and window selection, exact failure envelopes, and private agent-config recovery eligibility. |
| Native service and custody fixtures | `3e0139e5a` | Separate service and console clients, file-backed installer observations, child shutdown, read-admission lock and interrupted plain-index recovery. |
| Build and staging source custody | `49b7ad197`, `41814bfee`, `d921e1b39` | Public COPY closure and source seal, isolated validator imports, and reviewed runtime and source probe receipts. |
| Help publication receipt | `4fff59ccb` | The existing strict release validator admits the published Help inputs. |

The Windows Nextest run on `3e0139e5a` executed 5,947 tests across 110
binaries. It recorded 5,942 passes, five failures and 143 skips, including
the three CI-profile measurement exclusions. Nextest took 1,861.786 seconds.
The prepared commands and audit took 1,887.949 seconds. The receipt sealed
the consumed native, frontend, harness and fixture inputs, retained the Cargo
timings and JUnit, and recorded exit status 100. The separate Cargo doctest
command exited successfully with zero runnable cases. The receipt runner
recorded exit 4 for the empty selection. The checked version was 1.8.213 for
native, extension and lockfiles. C: reported 377,270,493,184 free bytes after
Nextest and 375,990,128,640 after doctests.

The original final receipts are in `temp/receipts/native-final/` and
`temp/receipts/native-doctests-final/`. Three of the final failures share
test identities with the baseline but reached later assertions and returned
different errors. The other two passed at baseline. The QA timing exception is in the
[known-issues table](known-issues.md#windows-native-validation).

Nextest reported a process leak in the reviewed-activation fixture. The new
private Cargo-built service was still running because the integration test
returned on the RequestEpoch error before constructing its Stop request.
The worker verified the process SID, creation time and exact fixture image,
and independently matched the native health process and instance. The worker
sent Shutdown to that private control root and verified zero remaining
native writers. `temp/receipts/native-final-activation-cleanup.json`
records the cleanup separately from the failed replay witness.

### Rebase onto the integrated gte base

The cleanup stack rebased onto `b6f6e9178`. The conflict resolutions keep
the portable executable contract, both native test-removal records, the new
browser citation witness and the integrated gte ledger entries. The browser
citation witness uses the ordinary private I4 client. The console revision
witness retains its separate optional console adapter. The initial Windows
receipts keep the original commit identities.

| Area | Rebased commits |
| --- | --- |
| Edge FileList | `d9eaae168` |
| Container COPY closure | `f44dff7b9` |
| Published Help receipt adapter | `cbb47a005` |
| Formatting | `c39465994` carries 12 paths after overlapping integrated edits |
| Archived Bearing and Arbiter cases | `5dbd9de3b`, `ce80fd27e` |
| Private build, upgrade and benchmark harnesses | `f2402c7a8`, `fafe8d7b2` |
| CLI routes and parity | `a59163129` |
| Native service, wire and custody fixtures | `b1603a3f2` |

The Copilot MAI Code 2 read-only security review of `b1603a3f2` started as
Orca dispatch `ctx_f25b68c32225`.

| Test on `3e0139e5a` | Classification and evidence | Owner and next step |
| --- | --- | --- |
| `workbench_role_fixture_searches_preserve_complete_cli_i2_and_native_results` | Test timing. Both replies ranked three results for the same two-member selection. Only one completed saved-source verification. The other disclosed the unperformed observation in report mode, as decision 69 permits. | Combined Reads and Workbench wire owners. Use a controlled clock to exercise both complete and deadline outcomes while preserving full parity assertions. |
| `invalid_bounded_policy_files_and_foreign_bindings_preserve_configuration` | Possible product behavior. A canonical inspection poll returned something other than `Job`, and the current CLI stopped before preparing a mutation. The diagnostic omitted the response variant. The focused case passed all malformed and foreign-binding assertions. | CLI configuration and Native service owners. Capture the exact status reply, inspection nonce and registry and worker receipts. |
| `airkctl_configuration_matches_airk` | Possible product behavior. The old CLI completed its usage-mode mutation. The current CLI stopped before preparing its mutation because the same inspection receipt was unavailable. The complete parity case passed in focused validation. | CLI configuration and Native service owners. Preserve the status variant and nonce, then qualify the two inspection-dependent routes together. |
| `failed_project_start_circuit_requires_explicit_restart_and_preserves_unknown_data` | Possible product behavior. Status polling for the accepted index job returned a response other than `Job`. The test reported `job lost` and did not reach the explicit restart and custody assertions. | Native service and Store Registry owners. Record the exact status variant and job ID, correlate the registry and start-guard logs, and repeat the preservation assertions with the corrected diagnostic. |
| `initialized_completed_reviewed_activation_replay_preserves_stopped_service_and_all_state` | Fixture process leak plus a possible product deadline issue. Nextest detected one private service process still alive after the test returned before sending Stop. The guarded Shutdown reached that exact process. No handle, data disclosure or installed AIRK involvement was observed. The shipped control client exhausted the installed-state baseline deadline before submitting RequestEpoch, so the focused replay pass leaves this final readiness gap open. | Installer and Native service owners. Capture the baseline registry check timeline and qualify replay under fixture activity. Add instance-bound test cleanup on errors. |

The coordinator accepted the QA timing exception and cleared the four
safe-refusal cases for this candidate. All four remain open in the
[known-issues table](known-issues.md#windows-native-validation) with
their user-visible symptoms, safe behavior and next qualification steps.
The fixture teardown fix and any product correction belong to a follow-up
candidate. The Windows release report preserves the original failures.

### 5 December 2026 — 1.8.213 native run superseded

The coordinator stopped the Windows workspace-native run on integration
`b6f6e9178` and moved final native qualification to the 1.8.215 head.
Nextest recorded 278 passes and 52 non-passing results across 330 of
6,078 selected cases. The run is superseded and remains unqualified.
The separate full console selection passed all 81 tests.

The partial native transcript is
`temp/UI-gte-final-combined-check/full-native.log` with SHA-256
`e3d75426539d048a6ac4038a68f0bbde6eb974d3a057c1eec8ea5132cf7340a8`.

### Candidate and follow-up validation after the gte rebase

The candidate stack is `prep/clean-tests` at `8ee3700aa`. Copilot MAI
Code 2 completed the tracked-source security review of `b1603a3f2` in
`ctx_f25b68c32225` and reported no findings in its native fixture scope.
The review covered tracked source. The later container source-seal change
in `8ee3700aa` needs build-custody review. The new runtime fixture teardown
and the CLI refusal projection belong to `prep/clean-tests-follow-up`.

| Class | Follow-up or release action | Evidence |
| --- | --- | --- |
| Five rebased container failures | `8ee3700aa` removes the two retired Qwen paths restored by the replayed COPY list, admits the three live transitive Admin files and the necessary fixture parent, and seals the same three files for runtime builds. | 32 passed, one Windows symlink skip, zero failures, clean candidate source with unchanged inputs. `temp/receipts/container-rebase-candidate-sealed/` |
| Six GTE-base Python fixture failures | `e063c7137` restores the historical test pair's real model version gate in its installer and container drivers. The hosted-signing fixture independently names the three live signing targets and verifies their existing identity fields. | Focused tests passed 28. Final Python discovery ran 1,774 cases with 1,752 passes, 22 skips and zero failures. `temp/receipts/python-rebase-fixtures-final/` |
| Reviewed activation teardown | `33dd2bc2a` runs the instance-bound Stop on the private fixture's error path and checks process exit, service lease and control availability. The controlled regression holds the private registry's write lock until RequestEpoch refuses before submission, then releases it and verifies teardown. | Both activation tests passed, 50 filtered, 69.275 seconds. The first follow-up attempt failed on a nested Tokio runtime. Its teardown left no private writers. `temp/receipts/native-activation-epoch-focused/` |
| Configuration inspection status | `540f6e00e` projects the existing native refusal into the CLI error envelope. The typed busy and unknown-outcome checks preserve their distinct retryability. | Three native cases passed, including the bounded-policy and complete CLI parity journeys. Scoped Clippy with warnings denied passed. The new CLI wire diagnostic needs security review. |
| Circuit job status | `652ca8018` asserts the accepted job ID on status replies and preserves a public response or a transport error in a failing witness. The fixture refuses to print private native payloads. | The circuit test passed with 51 filtered. `temp/receipts/native-circuit-diagnostic-focused/` |
| Serialized Edge | Full pass on the rebased frontend. Pass two stopped after an Admin CDP startup exit and a workspace-defaults reload deadline. | Pass one Admin 285 passed and 2 skipped, shared UI 252 passed and 1 skipped, editor 1,130 passed and 2 skipped, with all 32 jobs drained. Pass two Admin 275 passed, two failures and two skips. Shared UI and editor were unreached in pass two. The ownership audit verified 11 recorded jobs empty. |
| Windows package and Help | Rebuilt the extension with Node 24.15.0. The first rebased packaging attempt had three stale compiled-output errors. | With rebuilt outputs, 181 tests passed and four skipped. The compiled VSIX stage verified and Help checked 367 mappings with four existing pending rows. `artifacts/clean-tests-vsix-stage-rebased/` |
| Repository and source checks | Checked the rebased lockfile and repository. | Repository check passed for 5,113 public files. The source guard checked 410 packages. |

The original RequestEpoch case remains open for the timing source. The
controlled writer lock confirms one way the existing baseline gate can use
the whole deadline. The historical result names the gate without capturing
the contending phase. The configuration and circuit cases passed on the
rebased scoped run. A future refusal can now preserve its type in the
configuration path. Those observations leave the earlier causes open.

The circuit witness now names the accepted job on transport or response
failure. The passing scoped case verifies its explicit restart and data
preservation assertions. The Windows isolated target reuses the original
Rust 1.100.1 inputs. The final circuit check observed 256,151,851,008 free
bytes on C: after completion. Private runtime observations and job audits
remain in the owner-only scratch and receipt roots.

### Comparison with the superseded integrated native run

The lander stopped validation on `b6f6e9178` before moving to the versioned
cleanup candidate. The log and the supersession receipt in
`wb-integ/temp/UI-gte-final-combined-check/` record 278 passes and 52
failures among 330 reported cases. The plan selected 6,078 tests across
113 binaries, with 99 skipped. No result was recorded for 5,748 selected
cases, including all five failures from the worker's earlier full run.
The separate console lane passed 81 with 2,039 filtered.

Comparing exact test names against the complete `ef7557ea4` baseline
found 47 shared failures, including all 42 retired Bearing cases, and
one earlier failure that passed on `b6f6e9178`. Five Combined Reads
cases failed after passing on both earlier full runs. The two open
read gaps are recorded in the [known-issues table](known-issues.md#windows-native-validation).

| New failure class | Follow-up | Validation |
| --- | --- | --- |
| Workbench plan payload accounting | `f1cff413c` checks each original step's serialized size before comparing authenticated timing and identity fields at their normalized lengths. The lander receipt showed two fewer bytes when an elapsed value used one fewer digit in both result copies. | Four cases passed, 99 filtered, 14.708 seconds of tests. The regression rejects a wrong count even with a valid delivery digest. `temp/receipts/native-plan-payload-focused/` |
| Convenience-search CLI format | `437f5ebfb` requests JSON explicitly. The text route can precede the read with the integrated scorer's ordering line. | The complete native, CLI and MCP read parity case passed, 102 filtered, 12.124 seconds of tests. `temp/receipts/native-convenience-json-focused/` |
| Project-free Help command page | `0956e595f` expects 166 published command paths after decision 74 retired five acquisition commands. The heading and blank line add two lines to the exact page. | The complete Help fixture passed across native, CLI, I2, Browser Admin and MCP. It checked the single 168-line catalog page and the retained two-page root guide digest. |
| Accepted indexing job's next status | `ba53d3ee3` preserves the job kind, accepted ID and the next public native response or transport error. The test compares the exact accepted ID and suppresses private transport replies. | The instrumented fixture published and verified its evidence in the focused lane. The superseded run's failure cause is still open. |
| Scoped lexical search's observation deadline | The superseded run returned `combined_status_timeout` without confirming query submission. | The focused source passed both the repeated scope assertions and the narrow search. The superseded run's observation remains open. |

The Help, indexing and scoped lexical cases ran together and passed all
three with 100 filtered. Nextest took 161.512 seconds. The focused receipts
under `temp/receipts/native-rebase-parity-help-evidence-focused/` used
Rust 1.100.1, the separately owned Windows target, incremental compilation
and checked private I4 images. The exact focused Combined Reads target
passed Clippy with warnings denied. The tests ran without the
`gte-model-tests` feature. Direct scorer, qualification and model-download
witnesses are owned by GTE-S1. The superseded broad log recorded no failure
in those named binaries among its 330 observations.

The lander's versioned source `0ab96525f` incorporated the candidate
cleanup stack. Its own receipts record zero exits for Windows workspace
Clippy and compilation, a container contract count of 32 passed and one
skipped, and a packaging count of 194 passed and ten skipped. Its broad
native result remained pending when this follow-up was recorded.

Security review for the follow-up covers private service startup and
instance-bound teardown in `33dd2bc2a`, the CLI refusal wire projection
in `540f6e00e`, authenticated plan accounting in `f1cff413c`, and the
redacted status witnesses in `652ca8018` and `ba53d3ee3`. The candidate's
container source custody remains marked separately in `8ee3700aa`.

### 5 December 2026 — Split manifest retirement on the Mac Neo

The private Mac managed-runtime journey staged the arm64 1.8.213 split
payload, started its verified service, indexed three passages, returned
three scored CPU search positions and completed Stop. Uninstall retained
the original schema-2 payload inventory and then reported
`invalid runtime retirement receipt`. The private fixture and source data
remained available. The per-user install pointer remained absent. The
receipts are in `~/airk-builds/gte-mac-20261205/phase2/evidence/warm-managed-journey-imports`.

Runtime uninstall, pending-stage recovery and superseded retirement now
admit the same schema-1 and split install manifests as native staging.
Uninstall verifies both split images. Superseded retirement now checks each
journal service path against the schema in that runtime's frozen manifest.
The prior fixed path list rejected the Mac split service when saving the
journal. File count, path and digest validation still apply. The regressions
stage and uninstall an inert split pair, retire a superseded split pair
through its saved journal and preserve a digest-matched retirement receipt
with an unknown manifest schema.

### 5 December 2026 — Windows portable purge and build health

The signed 1.8.214 private journey kept data, state and sources on keep-data uninstall. Reinstall refused the retained nonempty locations under the clean-break rules. Explicit purge refused the mixed-separator control path before its first setup step. Both private service runs reported missing or unverified build evidence. The candidate artifact and signature receipt is `artifacts/windows-gte-1.8.214-rc/artifact-receipt.json`. The journey and its removal receipts are recorded in `artifacts/portable-i4-fixture/1.8.214-verified/portable-i4-journey.json`.

On `fc99a3c4b`, setup binds the canonical control directory to the admitted state handle before the Store census. The portable fixture and Windows portable defaults now construct native path components. Health reads schemas 1 and 2 from the portable `runtime/` directory. The Windows regression uses real retained registry and Store data and verifies source preservation. The schema sweep also corrected the guarded Supervisor checkpoint and CLI reviewed fixture readers. Their tests accept split inventories and refuse unknown schema 3. The other schema-1 literals belong to legacy fixture writers or distinct formats. The separate `airk-installer` review owns its four readers.

Rust 1.100.1 ran offline with incremental compilation on in `target/gte-i4-windows`. Scoped Windows Clippy passed in 53.928 s. Nextest CI `9f250eac-a192-49aa-9f15-d8549d6db309` passed 44 tests with 1,664 filtered, in 2.542 s after a 2m12s build. The opt-in Supervisor checkpoint lane exposed a stale schema-2 refusal assertion. After its correction, local-inference Clippy passed in 30.876 s. Nextest CI `4bce9ca2-204d-41a0-8f02-3bd759f52db7` passed all three checkpoint tests with 108 filtered, in 0.390 s after a 17.95 s build. Exact commands and Cargo timing paths are in `temp/gte-i4-native-fixes/` in the packaging worktree.

All checks ran as `TYAI\tdotn` with SID and default owner `S-1-5-21-3678370870-3858642417-826968105-1002`. The ownership audit checked 12,294 updated outputs and found empty test scratch. Free space on C: was 226,878,685,184 bytes after the checks. The signed 1.8.215 rebuild and private journey remain after security review.

## 5 December 2026 · Targeted Windows native follow-up

**Workspace-default coverage.** The landing run on `d67b746d4` compared the
same scope identity and member allocations. MCP completed one member with
partial source coverage, found one unpublished member, and reached the
deadline on the third. CLI reached the deadline on all three. Both paths
selected the Browser's workspace default through `open_reads::response_inner`
and used the same combined agent-code reader. Coverage reflected each read's
actual member outcome. The retained complete reply has SHA-256
`800429e9366bca89cd0575f98b275f0af24bf81d870a65e447a9341ec9e12e10`.
This was a parity-test scheduling defect. The isolated baseline passed in
12.804 seconds. The CI override gives this case all Nextest test threads
while it runs and leaves its full-result assertion and native budgets in
place. It passed in 14.389 seconds under the two-thread scheduler.

**Missing GTE payload.** Decision 74 ships GTE in the program layout. Each
negative witness now uses its own program layout with the install-relative
payload absent. The I4 fixture bypasses environment staging for those
witnesses. The Unix fixture copies the service into a fresh program layout.
The original tests still cover ordinary Search, Screen context opt-out and the
Browser's selected project. With the verified ambient cache supplied, the
unmodified Windows cases failed in 17.828, 13.744 and 12.961 seconds in that
order. The corrected cases passed in 8.818, 7.866 and 16.833 seconds.
All 14 selected `i4_fixture` cases passed with ambient staging available.

**Split destination.** The isolated baseline failed after 23.737 seconds
with the exact destination Configure child failed and the split in
`Building`. The owner-private export returned zero bytes for that child.
The follow-up failed after 31.807 seconds when Apply returned
`registry_response_unknown_retry_with_key`. The fixture stopped before it
observed an acceptance receipt, so the destination failure remains open.
The two observations and the distinction from the configuration-inspection
and RequestEpoch failures are in the [Windows native validation table](known-issues.md#windows-native-validation).
An earlier Admin fixture captured `ignore_control_git_reference` for a
similarly coded destination failure from inside a linked checkout. The
current scratch preflight verified that its source fixture had no checkout
ancestor, and its raw worker error remains unobserved.

The Windows shell, active RDP Explorer and default owner matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
The seat used Rust 1.100.1 and its existing `temp/cargo-gte-decision76`
target with `CARGO_INCREMENTAL=1`. It built the matched CLI and console with
`cargo build --no-default-features -p airkctl --bin airk --example i4_console --features test-support --locked --offline --timings`
in 79.154 seconds. The tests and Clippy used the verified static ORT handoff
and retained MiniLM and GTE inputs. No paid calls or installed-runtime
operations ran.

- Baseline (`952ca835d42245c729d0f362b5c5d553e227c9d2`), Nextest run
  `f5c64362-3dfd-4849-a520-fe81b7baadd2`.
  `cargo nextest run --profile ci --locked --offline --timings --no-fail-fast --retries 0 --no-tests fail --no-default-features -j 1 -p airk-cli --test combined_reads --features airk-cli/local-inference,airk-cli/test-i4-fixture`
  used an exact-name filter for the five assigned cases. It reported 1 pass,
  4 failures and 98 skipped in 81.077 seconds, with 327.456 seconds elapsed
  including the build and input verification.
- Follow-up, Nextest run `6137d1f5-662b-4b37-8726-890c0e7d3c04`.
  The same command used `-j 2`, added `--test i4_fixture` and selected that
  entire binary in addition to the five assigned cases. It reported 18
  passes, 1 failure and 98 skipped in 56.780 seconds, with 108.462 seconds
  elapsed including the build and input verification. C: started the batch
  with 190,699,331,584 free bytes and fell below the 175 GiB floor during the
  run. The batch completed before the stop attempt took effect. Further
  Cargo work was unavailable at 186,719,793,152 free bytes.
- `cargo fmt --all -- --check`, repository and whitespace checks passed.
  `cargo clippy --locked --offline --timings --no-default-features -p airk-cli --test combined_reads --test i4_fixture --features airk-cli/local-inference,airk-cli/test-i4-fixture -- -D warnings`
  passed in the 161.741-second checked batch. The seat-written logs and
  compiler timing paths are under `temp/targeted-failures-receipts/`.

After the free space recovered, Nextest run
`7930141d-2de3-4212-9baa-3ff4b496fcad` used the same verified inputs and
Combined Reads command with `-j 4`. Its filter excluded the five assigned
cases already run and the two cases assigned to other workers. All 85
remaining selected cases passed (one slow, 18 skipped) in 458.817 seconds.
The batch took 486.147 seconds and C: had 586,499,325,952 free bytes before
the batch and 721,677,897,728 afterward. The plain destination cutover,
cancellation and both shared-root retirement cases passed. The landing
comparison already recorded the same two semantic destination codes in
Stack A. The broader run did not select the semantic-ready destination a
second time.

The follow-up service SHA-256 was
`b98651c8945ef6137d2409c8bc38acc783adeaacb68d19ba35c2f62d88f575d2`.
The Combined Reads and I4 test image SHA-256 values were
`a421443179b202006cce7dea89c8f3a1de562ba43c5fe7bb211b9cf87e3272a8` and
`f57f0d6d3b7e6aa25a3a01ddc1845bf4bee94cad97b587ae52b8c49949d6bd0b`.
The checked ownership audit covered 8,326 changed target, temporary and
Cargo cache entries. AIRK MCP was unavailable in this session. Local source
and retained receipts supplied the evidence.

### 5 December 2026 — Native job status reply classification

The candidate-only workspace-default scheduling exception is recorded in
`199804bf4` on `prep/targeted-failures`. Its follow-up is to reuse the
deterministic clock from `b233a5733`, verify full MCP and CLI parity under
ordinary parallel scheduling, then remove the exclusive-thread override.

The two CLI incidents on the older `native-final` run stopped while reading
the accepted Inspect job in `crates/airkctl/src/cli.rs:1689`, before M9
configuration preparation. The circuit fixture read its accepted Index job
through the same I1 operation at `crates/airk-cli/tests/service_runtime.rs:4499`.
Both callers reach the same status handler at
`crates/airk-service/src/service_management.rs:1072` and one SQL row decoder
at `crates/airk-store/src/service/registry/jobs.rs:177`. The three historical
diagnostics discarded the non-Job variants. The same historical run passed
the semantic-ready split test. The retained log in `wb-clean-tests` is
`temp/receipts/native-final/native-final.log`, SHA-256
`7f19fbddb3241e29944e56dd6d34c802c907d8117127e13bb22a94810cf9e381`.

The split receipt records a terminal Configure job outcome. The claimed
worker enters `crates/airk-supervisor/src/project_worker_split.rs:20` and
maps an otherwise unclassified Configure execution error to
`configuration_failed_reinspect` at
`crates/airk-supervisor/src/project_worker.rs:1652`. The coordinator reads
the durable child state directly at
`crates/airk-catalog-control/src/catalog_split_control.rs:928` and records
`split_child_needs_attention` for a failed child. The split claim also uses
the Store job decoder. A common Store failure remains possible, but the
original split exception and the three original status variants are
unobserved. The management reply timeout alone cannot produce the worker's
durable Configure failure.

The deterministic queue test reproduced a separate, contained status
defect at `crates/airk-service/src/service_management.rs:1545`. An accepted
`Job` observation whose response deadline expired told callers to reconcile
with a mutation key. The service now uses its existing `registry_busy`
failure for an unavailable `Job` reply, so a subsequent status read can use
the original job ID. The regression verifies the exact queued ID, closed
reply channel and retained pending charge. The existing keyed-mutation
regression confirmed exact receipt recovery before and after a late reply.
Security review is requested for the native failure-class change.

Validation used the verified `TYAI\tdotn` interactive SID and default
owner `S-1-5-21-3678370870-3858642417-826968105-1002`. It ran offline
with Rust 1.100.1, the owned `temp/cargo-gte-decision76` target and
`CARGO_INCREMENTAL=1`. A matched private client was built using
`cargo build --no-default-features -p airkctl --bin airk --features test-support --locked --offline --timings`.
The client and corrected service SHA-256 values are
`fab310f53c77d152a7cc6672928b13aa2a9340bc822382bb192555d1fb2ed45b` and
`edfb37136478b54af65ea6b0c31d1cb120910971e10525a43fcabb467f9eee2e`.
Test and Clippy batches used the verified static ORT environment and bundled
MiniLM inputs. Fixtures used private scratch and made zero paid calls.

- Baseline `4d9ca789602094de0391ac3e95487048baab9ecd` and corrected run:
  `cargo nextest run --profile ci --locked --offline --timings --no-fail-fast --retries 0 --no-tests fail --no-default-features -j 4 -p airk-cli --test combined_reads --test extraction_policy_v2 --test tools --test service_runtime --features airk-cli/local-inference,airk-cli/test-i4-fixture`.
  The exact-name selector chose the four known-issues cases. Both runs
  passed all four with 206 skipped. Baseline elapsed time was 121.189
  seconds, including compilation, with 35.990 seconds in the tests.
  The corrected batch took 101.921 seconds with 37.663 seconds in tests.
- Paused-clock reproduction and corrected service regressions:
  `cargo nextest run --profile ci --locked --offline --timings --retries 0 --no-tests fail --no-default-features -p airk-service --lib --features airk-service/local-inference,airk-service/test-i4-fixture,airk-service/test-support`.
  The new witness failed against unmodified production code with
  `registry_response_unknown_retry_with_key` (1 failed, 1102 skipped).
  The corrected witness, keyed-outcome, SQLite-lock and native admission
  tests passed (4 passed, 1099 skipped). Batch times were 108.003 and
  61.858 seconds. Their Nextest test times were 0.053 and 13.210 seconds.
- `cargo fmt --all -- --check`, repository and whitespace checks passed.
  `cargo clippy --locked --offline --timings --no-default-features -p airk-service --lib --tests --features airk-service/local-inference,airk-service/test-i4-fixture,airk-service/test-support -- -D warnings`
  passed in a 67.497-second batch. Exact native logs, Nextest run IDs and
  Cargo timing paths are under `temp/native-job-status-receipts/` in the
  follow-up worktree.


## 5 December 2026 · Agent-code transport parity clock

The `prep/parity-clock` branch starts at `0ab96525f`. The private native
parity fixture freezes the combined agent-code clock across frontend member
admission, the wait and the native kernel deadline. The typed member request
carries the narrowed logical allowance. The original transport deadline still
bounds the service and worker admission. The seam requires
`cfg(all(debug_assertions, feature = "test-support"))` in the frontend and
kernel plus `AIRK_TEST_FROZEN_AGENT_CODE_CLOCK=1` on the isolated service
process. The Windows foreground fixture uses `test-i4-fixture`. Existing
full-body comparisons and the independent publication and origin assertions
remain in the parity test.

The verified Windows process, Explorer owner and token default owner were
`TYAI\tdotn` with SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
C: had 211,999,539,200 free bytes before work. The execution floor was 175 GiB.
The builds used `wb-clean-tests/target` with `CARGO_INCREMENTAL=1` and Rust
1.100.1. Exact invocations, digests, timings and test counts are in
`temp/receipts/parity-clock/`.

- Frontend Clippy passed with warnings denied in 33.97 seconds after correcting
  a standalone Find wrapper type mismatch. Native parity-target Clippy passed
  with warnings denied in 91.34 seconds with `test-i4-fixture`.
- The `combined_frontend` Nextest selection passed 29 cases and filtered out
  121. The new paused-time test advanced a held native member through its
  100 ms allocation and checked `deadline` with an `unobserved` publication.
  The receipt took 217.66 seconds including the build. Nextest retries were zero.
- The native Nextest selection built the service and selected one case with
  93 filtered out. The case stopped in fixture setup after 0.074 seconds with
  Windows error 3. The launch command created an empty
  `AIRK_CATALOG_CANDIDATE_BINARY` override, so the fixture selected a blank path.
  A separate child-process check confirmed the empty override and reproduced
  Windows error 3 for that path. Setting the PowerShell environment item to
  `$null` directly removes it, as confirmed in a child process. The attempted
  run produced no I2 or M3 comparison. The companion image hash matched its
  retained lander receipt.
- Repository checks and `git diff --check` passed before this ledger entry.
  No private source fixture remained in the named scratch root after the run.

The coordinator authorized one corrected launch. The launcher removed the
candidate override and verified its absence in a child process before
starting Nextest. The corrected launch reused the built service and passed the
single native parity case in 46.69 seconds with zero retries and 93 cases
filtered out. The complete invocation took 51.31 seconds. Both attempts and
the environment fix are linked in
`temp/receipts/parity-clock/native-agent-code-parity-launch-inputs.json`
(SHA-256 `61c5fa14344455e58e839eddf3561f66087fc573e0468f4f4b3ba8129cd9579a`).
The passing result is in
`temp/receipts/parity-clock/native-agent-code-parity-corrected.json`
(SHA-256 `bf7691eb9318f3e66b1492478fe8dd605c859c82fa3d9e28321c2a3d21e7b5f7`).

C: had 189,396,803,584 bytes free at corrected launch and fell below the
175 GiB build-admission threshold during execution. The test exited normally
while cessation was being checked. The fixture scratch directory was empty
and no corrected-run process remained. The coordinator confirmed the 150 GiB
campaign floor and authorized only this ledger update and the signed commit.
Copilot review is next. This validation covers the Windows debug fixture and
selected native transports.


## 5 December 2026 · Fixture clock admission review

The follow-up to `b233a5733` confines the frozen agent-code clock to a
Windows debug foreground service that has passed full I4 fixture admission.
Only that entry point can publish the process-local clock, and it requires
`AIRK_TEST_FROZEN_AGENT_CODE_CLOCK=1` after admission. The combined frontend
and the kernel both read the published clock. The ordinary service and
standalone runtime fixture paths keep wall-clock deadlines. The existing
wire contract remains unchanged. The independent full-body oracle gap
from review is tracked in [Known issues](known-issues.md) for the next
candidate.

The effective account, interactive Explorer identity and token default
owner matched `TYAI\tdotn`
(`S-1-5-21-3678370870-3858642417-826968105-1002`). C: had
720,320,782,336 bytes free at the first check. Checks reused
`wb-clean-tests/target` with Rust 1.100.1 and incremental compilation on.
The exact commands, input digests and Cargo timings are retained in
`temp/receipts/parity-clock-admission/`.

- Frontend Clippy passed in 13.98 seconds and the native parity-target
  Clippy passed in 23.01 seconds, both with warnings denied.
- The frontend selection passed 30 cases and filtered out 121.
  `agent_code_clock_requires_i4_admission` passed in a separate debug
  test-support process with the opt-in present and no I4 admission.
- The single real native parity case passed in 37.77 seconds with
  93 cases filtered out and zero retries. The full invocation took
  89.40 seconds. The compiled service SHA-256 was
  `9f8fd0f7124aefd6a71b9fa21ab1ab256190f2297fac848960cfee4a9217f12d`.
  The same-version companion matched the retained lander hash and
  the native scratch directory was empty after the test.
- Repository checks and whitespace checks passed. This scope covers the
  Windows debug fixture and selected native transports.

### 5 December 2026 — gte Mac Neo CPU baseline and Metal build

The Neo ran the publisher INT8 gte graph against the frozen Workbench panel
with ORT 1.30.0 at `f2c39fe2f838cf35ce7da92824f5a5e3ee6e88a7`. The
ARM64 CPU archive was 74,383,216 bytes, SHA-256
`d6bebed75eb18f83ce2eacb04fd150025a8d50f9c52268008dfa8a935798245a`.
The pinned INT8 and FP16 graph digests and four frozen plan digests matched
on both hosts. The [probe](../../scripts/workbench-scoring/gte-mac/README.md)
used four intra-op threads and 21 warm samples per batch plan. The 30-pair
serial plan recorded one scalar logit per pair. All outputs were finite.

| INT8 CPU plan | Positions per pair | Load ms | Warm p50 ms | Warm p95 ms | Peak physical footprint bytes |
| --- | --- | ---: | ---: | ---: | ---: |
| Four natural pairs | 40–111 | 139.06 | 153.81 | 204.91 | 265,142,896 |
| Eight natural pairs, diagnostic | 45–111 | 147.12 | 297.72 | 378.76 | 342,377,120 |
| Four padded pairs | 512 | 148.93 | 1,259.85 | 1,274.78 | 779,486,216 |
| One natural pair | 23–111 | 158.44 | 23.83 | 50.61 | 234,111,576 |

Windows used interactive account `TYAI\tdotn`, with effective and default
owner SID `S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP was
unavailable. On the Neo, the SSH and logged-in console UID were both 501.
The A18 Pro host ran macOS 26.5.1 (25F80), the CLT 26.5 SDK and 8 GiB of unified
memory. Rust 1.100.1 and the x86_64 target were installed under the verified
user. The CPU run root occupied 496,074,752 bytes before staging Dawn.
The independent build and probe evidence is under
`~/airk-builds/gte-mac-20261205/evidence`. The Neo checkout had unrelated
edits and was not used for builds. No Cargo target or paid model call ran in
this batch.

The pinned macOS CPU archive disables Core ML and WebGPU. The recommendation
is static WebGPU with Dawn's Metal backend as the only enabled backend. ORT
can enumerate placement when the session opens. Core ML can assign work to
the CPU within a provider partition, where ORT's report has no visibility.
The macOS configuration reused the existing Dawn archive and patch pins.
Dawn required the pinned SPIR-V headers during configuration with Vulkan
disabled. The corrected configure passed. The link, FP16 placement, parity,
packaging and installed journeys remain unqualified.

The Neo has the pinned Developer ID certificate, but its signing keychain
is locked and the SSH session cannot retrieve the unlock item without
interaction. The private unsigned packaging adapter uses the existing DMG
and portable validators. The signed Mac package owners still require Apple
trust. The portable catalog requires a matching universal VSIX. Both Mac
setup paths use the fixed passwd-home install pointer. The current private
I4 setup seam is Windows-only.

### 5 December 2026 — Metal WebGPU scores fail parity on Mac Neo

Dawn `v20260818.211311` and ORT 1.30.0 linked in 1,282.42 seconds with two
build jobs. The static configuration enabled Metal as Dawn's sole backend.
The probe opened the publisher FP16 graph on the A18 Pro, reported a
5,726,633,984-byte Metal working-set recommendation, and imported only Apple
system frameworks and libraries. ORT's native adapter factory did not expose
an explicit Metal selector or a public accessor for the internally created
Dawn adapter.

The dynamic session reported 27 CPU assignments, including operators outside
the allowlist. Fixed dimensions alone reduced that count to eight and still
refused. Fixed `batch_size` and `sequence_length` plus
`ep.webgpuexecutionprovider.enableInt64=1` assigned every measured shape to
WebGPU without a CPU assignment. Independent execution traces counted 39,210
WebGPU kernel events at full optimization and 41,970 at basic optimization.
Both traces had zero CPU events. The session assignment API reported 44
WebGPU nodes for each tested fixed shape.

| FP16 WebGPU geometry | Load ms | Warm p50 ms | Warm p95 ms | Peak physical footprint bytes | Peak Metal allocation bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| 4 × 111 | 151.17 | 146.88 | 148.15 | 853,214,360 | 331,399,168 |
| 8 × 111 | 153.82 | 289.00 | 289.30 | 880,166,040 | 358,465,536 |
| 4 × 512 | 140.40 | 726.27 | 763.67 | 997,262,512 | 469,549,056 |
| 8 × 512 | 152.40 | 1,607.06 | 1,652.29 | 1,177,257,136 | 616,939,520 |

Each WebGPU measurement returned the same scalar logit for every input,
`-0.0025501251220703125`. Basic optimization, full WebGPU validation and
disabled storage caching reproduced the constant output. On the 30-pair
panel, absolute error against INT8 CPU was 3.2753 maximum and 1.4992 mean.
Three of ten groups changed order and two changed top result. Against the
same FP16 graph on CPU, maximum and mean absolute errors were 3.2710 and
1.6241. The CPU FP16 logits agreed with the independent Windows FP32 reference
to 0.00510 maximum and 0.00148 mean absolute difference, with zero group or
top-result changes. The FP32 reference used the original per-pair widths.
The fixed 111-position CPU and GPU plan preserved pair order and right-padded
the frozen IDs and masks. The matched INT8 CPU p50/p95 was 214.40/215.32 ms
at 4 × 111 and 356.94/375.35 ms at 8 × 111. The eight-pair CPU run was
diagnostic.

The coordinator kept WebGPU disabled and selected Core ML `CPUAndGPU` for an
independent probe. A Metal selector patch would leave the observed WebGPU
score failure in place. Core ML must preserve rank and logits against both
references and improve on INT8 CPU timing. The public Core ML compute plan
reports preferred devices. A qualifying route would carry the label
“Core ML (GPU preferred).”

The private run is `~/airk-builds/gte-mac-20261205`. The preserved timing probe
`probe-build/gte-mac-metal-int64` is 39,747,632 bytes, SHA-256
`fbc67a9efb35bcaa772dcb6bf23291adaa3762d54d896f195193e61e206633ca`.
The preserved validation probe `probe-build/gte-mac-metal-validation` is
39,748,896 bytes, SHA-256
`e3005311f4efde73b9a04b010b9246737b20ee5f8d66822bff5fb5b237f0645e`.
The compressed full and basic traces are 2,378,855 and 2,530,112 bytes,
with SHA-256 `edffd787cd7ac3fe863b7d210384764c7e46e11d0daaab055366f2d973e8186f`
and `121e6be34cb0a7c7fba5f856c394ff1cd9735b3cbd2203939442478bfad9952b`.
The compressed traces reproduced both raw SHA-256 digests before the raw
copies were removed. Cleanup also removed the settled Dawn build and source
copies. The volume rose from 157,672,200 to 158,383,912 KiB free while the
independent Core ML build was running. The private run retained 1,123,824 KiB
of inputs, artifacts, receipts and active Core ML build work.

### 5 December 2026 — Core ML diagnostic and macOS CPU decision

Decision 74 now selects INT8 CPU for this macOS candidate and defers GPU
support. Both published gte graph pins remain in the packaging input catalog.
The Mac product build uses the existing CPU ORT receipt. The Core ML and
WebGPU diagnostics are excluded from product packaging.

The pinned ORT Core ML source fetched coremltools 7.1 and psimd through its
SHA-1-checked dependencies. The coremltools archive was 20,043,908 bytes,
SHA-256 `a9a95d3b3d1cbf9b9e00c145bcae4050f89042dc5b777635421dcdaf85010890`.
The psimd archive was 8,327 bytes, SHA-256
`dc615342bcbe51ca885323e51b68b90ed9bb9fa7df0f4419dbfa0297d5e837b7`.
The first build stopped after 729.83 seconds because `model.mm` references
unguarded macOS 14.4 and 15.0 APIs at the 13.3 deployment target. Syntax-only
compilation passed with the target set to 15.0 and warnings denied. The
198-step diagnostic rebuild took 181.36 seconds. The Mach-O checks confirmed
arm64, minimum macOS 15.0 and SDK 26.5. The product retains its 13.3
deployment floor and the pinned ORT source.

Core ML requested `CPUAndGPU` with `MLProgram`. It preserved every order and
top result in the ten groups with both baselines. Across the 30 logits,
mean/max absolute difference was 0.31618/1.63031 against INT8 CPU and
0.00207/0.01011 against FP32. The four- and eight-pair timers used the same
frozen inputs and 21 warm samples per shape. For all four geometries, ORT
assigned 1,334 nodes to 23 Core ML partitions and 47 to CPU. The CPU nodes
were 44 `Neg` and one each `Expand`, `LessOrEqual` and `Unsqueeze`. The public
Core ML compute plan at 4 × 111 preferred GPU for 1,315 MLProgram operations
and CPU for 20, including one `MatMul` and one `Erf`. These are preferred
internal devices. The 47 nodes are separate ORT CPU assignments.

| Shape | Core ML warm p50 ms | Core ML warm p95 ms | Core ML peak unified process footprint bytes | INT8 CPU warm p50/p95 ms |
| --- | ---: | ---: | ---: | --- |
| 4 × 111 | 106.14 | 109.29 | 1,113,195,960 | 214.40 / 215.32 |
| 8 × 111 | 199.54 | 200.72 | 1,364,051,552 | 356.94 / 375.35, diagnostic |
| 4 × 512 | 565.53 | 599.90 | 2,109,753,432 | 1,259.85 / 1,274.78 |
| 8 × 512 | 1,213.49 | 1,512.59 | 3,507,801,040 | Measured as two four-pair CPU calls for parity |

Core ML met the observed correctness and short-input speed criteria. Its
CPU assignments, CPU-preferred MatMul and Erf, availability gap and
3.51 GB peak on an 8 GiB host motivated the deferral. The follow-up in
[known issues](known-issues.md) calls for a reviewed ORT availability patch,
a placement contract and a macOS 15 floor decision. The INT8 CPU route is
the next native and installed validation lane.

In `~/airk-builds/gte-mac-20261205`, the retained
`probe-build/gte-mac-coreml-15` is 30,297,200 bytes, SHA-256
`4fe3fedb852207640f812ea5956ef3a2b7b1433646da4fd39eedc86115e4d9ff`.
`evidence/coreml-compute-plan.stderr` is 227,308 bytes, SHA-256
`efd5c7a8da1f97d4c16d67dc00e705d4a63cdd555cd6d7531394e9baeacfe982`.
The inspected build and the diagnostic's own E5RT cache were removed after
verifying writer exit, birth time, containment and UID. Free volume space rose
from 155,864,348 to 158,660,596 KiB. The retained private run used 801,832 KiB.
The required native pair, DMG, portable ZIP and private installed flow await
the integrated source. No Cargo target was used for these probes.

### 5 December 2026 — Intel ORT build and Rosetta scoring diagnostic

The Neo ran pinned Rust 1.100.1 and Python 3.13.18 as x86_64 processes
under Rosetta. The static ORT 1.30.0 CPU recipe used previously authenticated
publisher inputs after the pinned source URL returned HTTP 404. The x86_64
CMake build ran with two jobs in 1,492.84 seconds. Aggregation and verification
took 12.28 seconds. The retained archive is 78,227,576 bytes with SHA-256
`c7c30630d6d585f5cd970be8f32f6977dd06a6e4cebd0b637559d5225c0f2257`.
The toolchain and original build remain in
`~/airk-builds/gte-mac-20261205/phase2/intel-inputs/static-ort130`.

A 31,624,944-byte x86_64 C++ probe linked this archive and replayed the 30
frozen INT8 pairs under Rosetta. The first logit was 3.2820053100585938.
It differed from the Windows x64 witness by at most 0.645665. All 30
differences exceeded 0.0001. All ten FP32 group orders and top hits agreed.
The probe SHA-256 is
`2ebfb06a4e4fcd1ea445db37dc59d3b29eb03802951fa4592e532a854f76a9cb`.
The 11,312-byte receipt has SHA-256
`5bc48b48abdf4dc555d36b7163c6ba062fa5f0217575896aff595b02e61fa3f2`.
Both are under `phase2/intel-probe`. Intel hardware remains untested.

### 5 December 2026 — Mac Neo arm64 1.8.215 candidate

The release runtime and both archives used commit
`ae107333c94fd62fe419858c8addfc5d263adc56`, tree
`6a24080fe80d14d979bb4dbe7b9ff7625aa7e117`. The logged-in Mac user and
SSH both ran as UID 501. The Mac Neo ran macOS 26.5.1 with SDK 26.5 and
Rust 1.100.1. The build used the pinned arm64 ORT 1.30.0 CPU archive.
Both Mach-O images target macOS 13.3.

Paths are relative to `~/airk-builds/gte-mac-20261205/phase2`.

| Artifact | Bytes | SHA-256 |
| --- | ---: | --- |
| `release-runtime-1.8.215/AIRK.app/Contents/MacOS/airk` | 17,356,512 | `37275bd5bad59e856d4b856be1ea6f69874216cccaeb4c16222c436b8f8b537c` |
| `release-runtime-1.8.215/AIRK.app/Contents/MacOS/airksvc` | 291,829,216 | `941d0d0fc99cdfdb97803fb5fca607df36ce74c80fdf9d99473b8dfb7a562cf0` |
| `source/artifacts/gte-mac-native-1.8.215/publish/airk-1.8.215-aarch64-apple-darwin.zip` | 489,969,990 | `3dc7e8d02424ce6235db05ab1bafe89ba3cb835b260734e61b5b1986bf7b398a` |
| `source/artifacts/gte-mac-dmg-1.8.215/airk-1.8.215-aarch64-apple-darwin-UNSIGNED-installer.dmg` | 501,209,312 | `a6de695a57f7942fba548be6e8902152cac76206c54230b9662ade36f96fbe30` |
| `source/artifacts/gte-mac-portable-1.8.215/airk-1.8.215-aarch64-apple-darwin-UNSIGNED-portable.zip` | 492,348,162 | `620a2d3083623b3009d9aba4ee8e3617e7642cbb07b89be7b028fa3c07d32cc6` |
| `transfer/universal-vsix-1.8.215/airk-1.8.215.vsix` | 2,312,618 | `6980ddaf416786e98c84e8b6ea47c83c7d33b4ce863b648e066ffcbb62fd948f` |

`build-service-runtime.py --profile release` ran through the verified
`static-runtime-environment.py --target aarch64-apple-darwin`. Cargo used
`phase2/cargo-arm64`, two jobs, incremental off and timing receipts.
The runtime took 1,271.55 seconds. The native archive, DMG and portable
assembly took 27.14, 43.09 and 34.65 seconds respectively. The stable universal
VSIX matched the native build's commit and tree. Its manifest and checksum
matched on Windows and the Neo before the VSIX was verified again inside
the portable archive.

The mounted DMG and extracted portable ZIP passed their inventory and strict
ad hoc app-seal checks. Both layouts held all six files from
`gte-catalog.json`, including both publisher graphs, in
`AIRK.app/Contents/Resources/models/workbench-scoring/gte-reranker-modernbert-base`.
The packaged service reported CPU and exactly matched the Darwin witness at
3.306544065475464. Peak resident bytes were 430,030,848 for the native pair,
426,967,040 on the mounted DMG and 476,495,872 in the portable layout.
The locked Developer ID keychain could not be unlocked over SSH. The DMG and
portable distribution are unsigned and unnotarized. I4 setup requires
Developer ID and uses the fixed per-user pointer, so the private run leaves
the I4 setup and `airkctl uninstall` recovery custody unexercised.

The disposable managed journey used the extracted ZIP's original pair. It
staged and started as the logged-in user, indexed three files, returned three
verified reranks on CPU and stopped and retired the managed runtime in
91.83 seconds. The search took 2.01 seconds while the GTE test build was
running. The process inherited the default soft descriptor limit of 256.
The test verified source and data preservation and absence of the native
install pointer. The portable I4 inventory covers 817 files in 438 distinct
immediate parent directories. The earlier 1.8.214 fixture with a retained
split retirement intent also uninstalled successfully using the fixed
1.8.215 binary. It removed the 783,176 KiB retired runtime and preserved the
fixture source hashes.

The release Nextest lane used the packaged payload and
`--profile ci --cargo-profile release --test-threads 1 -p airk-retrieval -p airk-service --lib --features airk-retrieval/gte-model-tests,airk-service/gte-model-tests --locked --timings -E 'test(gte_)'`.
All four tests passed and 1,142 were filtered. The run took 806.37 seconds
including compilation. All ten container-input tests passed on the combined
source, and the repository checks passed for 5,124 public files.

Receipts are under `phase2/evidence`. Retained files include
`native-ae107333c.log`, `gte-nextest-ae107333c.log`,
`dmg-probes-ae107333c.log`, `portable-probes-ae107333c.log`,
`portable-managed-journey-ae107333c/` and
`warm-uninstall-recovery-ae107333c/`. The arm64 batch retained three Cargo
timings outside the target and cleaned 4.1 GiB of Cargo outputs. After archive
digest checks and manifest retention, the DMG staging, portable staging and
portable extraction copies were removed. Before the arm64 build the volume
had 149,824,028 KiB free. After the arm64 cleanup and during the independent
Intel build it had 146,666,372 KiB free.

### 5 December 2026 — Intel build and Neo cleanup

The x86_64 release pair built under Rosetta from the same 1.8.215 commit
`ae107333c94fd62fe419858c8addfc5d263adc56`. It used the x86_64 pinned
ORT 1.30.0 CPU archive, Rust 1.100.1 and Python 3.13.18 as translated
processes. The canonical build ran for 2,429.24 seconds with two Cargo jobs,
incremental off and timings in the isolated `phase2/cargo-x86_64` target.
The Mach-O pair targets macOS 13.3 and uses SDK 26.5.

Paths are relative to `~/airk-builds/gte-mac-20261205/phase2`.

| Artifact | Bytes | SHA-256 |
| --- | ---: | --- |
| `release-runtime-1.8.215-x86_64/AIRK.app/Contents/MacOS/airk` | 19,812,992 | `fb516cf4e467ecec8432e9e52f811862fa0d1f5287a40d11fa6467a6dd88e832` |
| `release-runtime-1.8.215-x86_64/AIRK.app/Contents/MacOS/airksvc` | 306,484,560 | `e0ebbf1beef2419d7288368066c8abca9dee20b7b7754624c40deb56d0a203af` |
| `evidence/intel-native-ae107333c.log` | 19,648 | `47e87630679bfb2bff4ecf587f9ea4ff2e4732ddf16d5cccf0edc67d9efe7b66` |

The x86_64 GTE CPU probe under Rosetta refused qualification with a first
logit error of 0.01137805 against the frozen x64 witness at 0.0001 tolerance.
This agrees with the independently measured first-logit difference.
Intel hardware remains untested. The retained x86_64 pair is a diagnostic
build.

The two x86_64 Cargo timing reports were copied to
`evidence/timings-x86_64-ae107333c/` before cleaning 3.3 GiB from the target.
The native archive's staging and smoke extraction copies were also reclaimed
after verifying the original archive. Both Cargo targets were absent and no
test or compiler descendants remained at close. The Mac work retained
12,757,028 KiB, including 11,955,232 KiB in phase 2. The volume had 146,936,680
KiB free. The three archive output folders occupied 1,460,184 KiB.
The arm64 candidate records its exact source commit and predates
`3afeb6263`, the separately landed I4 descriptor-custody fix.

## 5 December 2026 · 1.8.215 native failure triage

The landed Windows run on `ae107333c94fd62fe419858c8addfc5d263adc56`
selected 6,022 tests. It passed 6,010, failed 12 and skipped 99. The existing
semantic split row accounts for one failure. The other 11 are below. The
original JUnit matched the SHA-256 in `completion.json` under
`wb-integ/temp/UI-gte-1.8.215-native-qualification/`.

| Test | Classification and evidence | Disposition |
| --- | --- | --- |
| `airkctl` · `cli_reference_documents_every_public_command` | Deterministic Help drift in the Windows I4 build. `7c3c33a40` put the hidden `--fixture-i4-root` before the public global options. Clap shifted their display order. | `a4a69b3cc` moves the hidden option after the public options. The repository generator reproduced the checked-in `docs/cli-reference.md` bytes. The test passed with and without I4. |
| `airkctl` · `help_catalog_matches_the_embedded_airk_mcp_catalog` | The same deterministic display-order drift in the embedded catalog. The command paths and help lines matched when compared without line order. | `a4a69b3cc`. The repository generator reproduced the checked-in `cli_commands.json` bytes. The test passed with and without I4. |
| `airk-cli::agent_hooks` · `session_and_edit_hooks_stay_silent_in_indexed_and_unindexed_folders` | Deterministic product stdout defect with scoring metadata. `find WidgetBuilder` exited 0 and prefixed its JSON with the scored-order line. | `15efa5524` directs the display line to stderr. The isolated fixture passed in 14.721 s. |
| `airk-cli::cli_commands` · `headless_workflow_exercises_query_and_management_commands` | Same stdout defect on `search "copper harbor" --mode lexical`. | `15efa5524`. The isolated fixture passed in 25.333 s. |
| `airk-cli::helper_outage_reads` · `helper_outage_policy_results_and_receipts_match_actual_read_transports` | Same stdout defect on `search authenticate --verification off`. The retained raw stderr was empty. | `15efa5524`. The isolated fixture passed in 70.356 s. |
| `airk-cli::mcp` · `default_search_uses_vectors_and_live_mcp_connections_observe_panel_opt_out` | Same stdout defect on `search login` against the local vector fixture. | `15efa5524`. The isolated fixture passed in 26.670 s. |
| `airk-cli::mcp` · `workbench_prepared_plans_execute_through_cli_and_public_mcp_without_source_writes` | Same stdout defect on `search ScopeMarker --mode lexical --reply-detail lean`. | `15efa5524`. The isolated fixture passed in 20.302 s. |
| `airk-cli::admin_plane` · `catalog_management::catalog_pages_and_project_settings_match_http_framed_editor_and_cli` | Product response-classification defect triggered by timing. The full-run refusal carried `source_change_resolution_outcome_unknown`, a succeeded Configure job and the exact saved completion at catalog revision 11. The isolated baseline passed in 19.111 s. | `4a670a70b` uses the validated saved completion to settle the original resolve request after a resolver error. The isolated Admin parity case passed in 19.319 s. The original receipt supplies the evidence for the contradictory reply. |
| `airk-cli::cli_commands` · `same_build_cli_replacement_removes_saved_indexes_and_reactivation_starts_empty` | Intermittent replacement planning failure during the full parallel run. The retained fixture command returned OS error 2 after entering planning. Its missing path is unknown. The isolated case passed in 53.637 s. | Open intermittent failure in [Known issues](known-issues.md#windows-native-validation). |
| `airk-cli::combined_reads` · `permanent_trim::deleted_source_recovery::post_p14_default_project_union_preserves_healthy_member_after_source_ancestor_loss` | Timing-sensitive fixture observation. The old W2 lease could not renew (`window_unknown`) before the expected scoped refusal. The full reply does not identify why the window was absent. The isolated case passed in 50.784 s. | Open test-timing observation in [Known issues](known-issues.md#windows-native-validation). |
| `airk-cli::combined_reads` · `split::post_p14_completed_plain_shared_root_destination_retires_without_changing_original` | Timing under the full parallel run. The post-split native read exhausted both member deadlines while the CLI completed both. The isolated case passed in 50.079 s. | Open test-timing observation in [Known issues](known-issues.md#windows-native-validation). |

The checked shell, its default owner and the active Explorer session matched
`TYAI\tdotn` (`S-1-5-21-3678370870-3858642417-826968105-1002`). AIRK MCP
was unavailable in this session. Tests used the guarded disposable Windows
fixtures, the qualification's verified debug client, static ONNX Runtime
and offline model assets. The first two combined-read cases refused the
native Temp parent because it inherited foreign mutation grants. The owner-only
`wb-gte-scorer-source-scratch` sibling supplied the intended test custody.

All native selections used Rust 1.100.1, Nextest `ci`, one test thread, three
build jobs, `--locked --offline --timings --retries 0 --no-tests fail` and the
warm `temp/cargo-gte-decision76` target with `CARGO_INCREMENTAL=1`. Integration
features matched `native-inputs.json` from the landed qualification. The
selectors were the exact test names in the table scoped to their binaries.
Owner-private logs, JUnit and Cargo timing paths are in `temp/1815-failures/`.

| Check and receipt | Observed result |
| --- | --- |
| `help-i4-baseline.log`, `help-fixed-generate.log`, `help-fixed-i4.log`, `help-fixed-release.log` | Two baseline failures with I4, 395 skipped. Both generator tests passed with `AIRK_WRITE_CLI_HELP=1` and `AIRK_WRITE_CLI_REFERENCE=1`. Each normal verification passed two tests, with 395 skipped for I4 and 390 for the default build. Build elapsed times were 32.48 s, 10.69 s, 0.26 s and 8.48 s. |
| `json-isolated.log`, `json-diagnostic.log`, `json-fixed.log` | The baseline and the instrumented run each reproduced five failures, 199 skipped. The instrumented log retained the command, exit code, stdout and stderr in each case. The fixed selection passed all five tests, 74 skipped, in 157.384 s. Build elapsed times were 5m 28s, 51.01 s and 33.24 s. |
| `other-isolated.log`, `combined-private-isolated.log`, `admin-fixed.log` | The first batch selected four, with two passes, two fixture preflight refusals and 200 skipped. Both combined reads passed under the owner-only scratch base, with 202 skipped. The corrected Admin case passed, 20 skipped. Build elapsed times were 6.08 s, 0.84 s and 24.81 s. |
| `stream-unit.log`, `help-clippy.log`, `stream-clippy.log`, `admin-clippy.log` | Two CLI stream and existing reply tests passed, 396 skipped. The CLI and service Clippy selections passed with warnings denied. The unit build took 11.02 s. Clippy elapsed build times were 53.82 s, 6.22 s and 2m 04s. |

The stream and Admin changes passed `cargo fmt --all --check`. Repository
and whitespace checks passed. Native, Admin and extension version checks
agreed at 1.8.215. Security review is requested in the three signed fix
commits. The remaining known issues retain their original deadlines and are
open for full-run evidence.

Exact Cargo arguments, input and final service identities, and log hashes
are in `temp/1815-failures/commands-and-inputs.json` (SHA-256
`08251e1e465d6a8f25a02f97bc6766f14cf96b7e5c261d81b1765ecd76a06de0`).
The ownership audit verified 19,146 touched target outputs, the Cargo cache
and the retained receipts. All four fixture bases were empty and no owned
test or compiler process remained. Automatic review blocked removal of the
empty bases. C: ended the audit with 644,634,251,264 free bytes, above the
175 GiB floor.

### 5 December 2026 — Mac Neo arm64 1.8.216 candidate

The arm64 CPU pair, unsigned DMG and unsigned portable ZIP passed their
package and private runtime checks on the Mac Neo. Source commit
`28b1a37a2b253504ead6ebfd46b028b7620ee4c1` and tree
`c729a33ad0d29ad1cb12d14899eefe2e828e03ae` matched the clean detached
checkout and the stable universal VSIX. No paid calls ran. Developer ID
signing, notarization and signed I4 installation remain open.

Paths are relative to `~/airk-builds/gte-mac-20261205/phase2`.

| Artifact | Bytes | SHA-256 |
| --- | ---: | --- |
| `release-runtime-1.8.216/AIRK.app/Contents/MacOS/airk` | 17,373,008 | `905001de14e14a713a7685ef0a9979723adf8a10e67e9e9841eb0e15149efc03` |
| `release-runtime-1.8.216/AIRK.app/Contents/MacOS/airksvc` | 291,829,584 | `37d4f7bff2f7490f56ac458116dfda9d898de1e6c97e3387fe06a23c75b0421b` |
| `source/artifacts/gte-mac-native-1.8.216/publish/airk-1.8.216-aarch64-apple-darwin.zip` | 489,972,391 | `434c36a7b522e3c382408fb3d79d6dc071310afa6ca692622f5b5e973f9830f6` |
| `source/artifacts/gte-mac-dmg-1.8.216/airk-1.8.216-aarch64-apple-darwin-UNSIGNED-installer.dmg` | 501,205,820 | `d07208060b9c6097073ad3bee3c533e329477d94462c46ddd2939bbb2fcac4bb` |
| `source/artifacts/gte-mac-portable-1.8.216/airk-1.8.216-aarch64-apple-darwin-UNSIGNED-portable.zip` | 492,350,518 | `1f76c16fcce21ef399e163d96f11e264b6704c9dab2fab4867852496d2e0b70d` |
| `source/artifacts/gte-mac-vsix-1.8.216/publish/airk-1.8.216.vsix` | 2,312,542 | `5d07425fe356009109bb69a07e1d839409027c62de43f5da99ce84df7c4d993f` |

SSH and the Neo console matched `tylerjensen`, UID 501, before each batch.
macOS 26.5.1 (25F80), SDK 26.5 and Rust 1.100.1 produced two arm64 Mach-O
images with a macOS 13.3 minimum. The build reused the verified arm64 static
ORT 1.30.0 CPU inputs and the retained model cache. The previous batch had
already reclaimed `cargo-arm64`, so Cargo reused its input cache and rebuilt
the target. The static environment receipt SHA-256 was
`e811e5facb90d2f919dd18ae78326ca05e1497e59e004c562a6e36616897d9fa`.

`build-service-runtime.py --profile release` ran through
`static-runtime-environment.py --target aarch64-apple-darwin` with two Cargo
jobs, incremental off, timings, and the freshly checked Admin inventory.
The release pair took 1,279.29 s. Native packaging, DMG assembly and
portable assembly took 26.678 s, 40.633 s and 24.879 s respectively. The
stable VSIX passed the I2 generated contract check, extension compilation
and its archive and manifest checksums. Its build used the pinned Node
24.15.0 toolchain and fetched missing lockfile dependencies from the npm
registry.

The mounted DMG and extracted ZIP passed inventory and strict ad hoc app
seal checks. Both held all six pinned model files, including both graphs.
Every probe reported CPU and exactly matched the Darwin arm64 logit
`3.306544065475464` at `1e-4` tolerance. Peak resident bytes were
427,343,872 for the unarchived pair, 426,934,272 for the mounted DMG,
426,852,352 for the extracted ZIP and 430,276,608 for its installer-layout
check.

The private ZIP journey staged and started the exact packaged pair. It
indexed three files, returned three verified CPU reranks in 1.09 s, stopped
the service and retired the runtime in 58.03 s. The native receipt confirmed
project data and service metadata preservation. The soft descriptor limit
stayed at 256 and the normal install pointer stayed absent. The harness
paused at its temporary-directory cleanup line after native retirement to
retain the original 996 KiB fixture and its paths under
`evidence/arm64-1.8.216/managed-journey/airk-service-clients-0c6bg657`.

`cargo test -p airkctl --release --locked --timings uninstall -- --test-threads 1`
ran on the same target at incremental off. Commit `3afeb6263` is an
ancestor and both custody source files match that fix. Nine tests passed, zero failed and 299 were filtered
across the Cargo targets, including 273 filtered in the library. The
custody regression passed with 1,200 recovery files and lowered the soft
limit to 128 in its child. The parent stayed at 256. Cargo compiled for
6m 30s, the selected library tests took 19.82 s, and the command took
412.52 s.

The initial staging path was rejected before compilation. A later attempt
was stopped after the macOS external timer stripped the LLVM library path
needed by `rust-objcopy`. The corrected shell timer passed the pinned
tool's loader check, and the stopped batch's 2,127,076 KiB target was
reclaimed before the corrected build. The successful build emitted no
strip warnings. Commands, probe JSON, package identities, journey and test
logs, and cleanup receipts are under `evidence/arm64-1.8.216`.
The batch reserved 24 GiB on the Neo with a 32 GiB free-space floor.
It retained three Cargo timing reports, removed the 3,597,456 KiB target
and the disposable stage and extraction copies, and verified that no
compiler or test process remained. Free space increased from 137,260,872
to 144,336,748 KiB during final cleanup.

The checked Windows account was `TYAI\tdotn`, SID and default owner
`S-1-5-21-3678370870-3858642417-826968105-1002`. The guard refused
`D:/airkinstallers/Mac` because its inherited policy lacked a direct human
grant. The coordinator redirected the copy to
`C:/Users/tdotn/orca/workspaces/airk/wb-gte-mac/temp/mac-1816-packages/`.
SCP copied only the DMG and portable ZIP. Both Windows files matched
the byte counts and SHA-256 values above. C: had 591,189,819,392 free
bytes before copying and 589,351,456,768 afterward.

## 5 December 2026 — setup leftovers notice

The 1.8.216 Windows installer displayed extension retirement receipts individually beneath a heading that described them as runnable. The completion dialog could extend past the screen edge. The fix is prepared on `prep/leftover-notice` from `2bd9bdebd` for security review. The native summary now puts program and registration warnings first and groups preserved files by folder. The Windows form scrolls and offers the full report. The terminal wrappers render the same summary and retain the structured result for redirected consumers.

Execution identity matched the session 1 Explorer account, effective account and default owner `TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP was unavailable. No paid calls or installed-user AIRK operations are in scope.

Windows validation reserved 32 GiB of incremental Cargo growth and 2 GiB for child temporary files, Python outputs and Cargo cache metadata, with no other known reservations for this checkout. C: had 592,983,011,328 free bytes at preflight and the batch uses a 175 GiB floor. The worker owns `target/leftover-notice` and `temp/leftover-notice-validation`. The temporary lane can be reclaimed after its writers exit and the validation evidence is retained. The Cargo target is available for reuse.

The Windows validation used Rust 1.100.1 and Nextest 0.9.148 with `CARGO_TARGET_DIR=target/leftover-notice`, `CARGO_INCREMENTAL=1`, `CARGO_BUILD_JOBS=10` and the guarded `temp/leftover-notice-validation/cargo` child temp directory. Logs are retained under `temp/leftover-notice-validation`.

- `python -B scripts/dev-check.py -p airk-service -p airkctl --target-dir target/leftover-notice --incremental on --offline --skip-fmt` reached the changed code and reported one test lint, `chunks_exact_to_as_chunks`, in 124.364 s. The test now uses fixed-size pairs. This check ran once. Log SHA-256 `429c2aa4a94dac3f67fea8a762a5656e861175a47850d40f38810f4f2a5c5aaa`. Cargo timing `cargo-timing-20261206T013302475Z-fa6926309d0b50b6.html`.
- `cargo nextest run --profile ci -p airk-service --lib --locked --offline --timings --retries 0 --no-tests fail --no-default-features -E 'test(setup_role::)'` compiled the corrected Rust source and passed 85 selected tests with 1,010 filtered out. Test execution took 4.117 s and the lane took 175.067 s. Test image SHA-256 `1c879f92daa38e2a9180648f5d9ad4ca0a5c29f3c14342950cbdd32ddb185caf`. Log SHA-256 `ca257560db7c0daa00f2e0c46abe77ad1ead297baba493a31b4daee39202d795`. Cargo timing `cargo-timing-20261206T013508967Z-fa6926309d0b50b6.html`.
- `python -B -m unittest -v scripts.tests.test_service_installer_source.ServiceInstallerSource scripts.tests.test_standalone_windows.WindowsInstallerContracts scripts.tests.test_installer_shell_json scripts.tests.test_installer_cli_alias scripts.tests.test_installer_shortcuts` ran 41 cases in 45.302 s. The new disclosure checks passed. Four recovery subcases could not see the new shell helper in the extracted source region. The helper now lives within that region in both wrappers, and both corrected wrappers passed `bash -n`. The alias lease case required `AIRK_INSTALLER_ALIAS_TEST_ROOT` and the run did not supply it. The script suite ran once. Log SHA-256 `0d441f42da9ff7084e145e3fd9e009f1cc4f8ba21c9d9aa0886e85a5e3285f8c`.
- Changed-file rustfmt, `git diff --check` and `pwsh -NoProfile -File scripts/check-repo.ps1` passed. The repository check covered 5,126 public files and verified AGENTS/CLAUDE equality. Log SHA-256 `385e9d0301f0078c7ff77fc582b7c50a2cbabdb0f22e742cb912b875c375ed40`.

The target audit verified ownership of 11,510 files and 3,070 directories totaling 7,403,093,943 bytes. Child temp retained five small logs totaling 54,775 bytes. C: had 585,895,604,224 free bytes after the batch. Next action is security review of the signed-off patch before any installer build or display-scaling qualification.

## 5 December 2026 — setup leftovers review corrections

The Copilot review of `c576d75d0` identified an unbounded Windows read, form placement without a monitor-work-area limit, and silent failure if the native summary could not be written. The corrected form uses the four-argument constructor admitted by the pinned ISCC 6.7.1. The Windows consumer limits the UTF-8 read and memo length, sizes the outer form to the wizard monitor's work area, and keeps the two buttons at the bottom when resizing. The native setup role reports an unavailable summary after the transaction settles and points to the report or receipt that survived. Portable text output also provides a receipt fallback.

The checked shell matched session 1 Explorer, the effective account and the default owner `TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP was unavailable. The worker reserved 32 GiB for the warm `target/leftover-notice` and 2 GiB for inert installer fixtures, child temporary files and Cargo cache metadata. C: had 570,261,651,456 free bytes before the batch and uses a 175 GiB floor. The worker owns `temp/ln-review`. Its small validation receipts are retained and its transient binaries are disposable after their writers exit.

Validation on the review correction used Rust 1.100.1, Nextest 0.9.148 and compiler SHA-256 `eb6f4410c8db367a5f74127e8025ad2ccacc0afabbe783959d237df3050f97fb` from the verified Inno Setup 6.7.1 roster. Cargo used `CARGO_TARGET_DIR=target/leftover-notice`, `CARGO_INCREMENTAL=1`, `CARGO_BUILD_JOBS=10` and `temp/ln-review/child`. The installer fixture had the verified `AIRK_TEST_ISCC` and guarded `AIRK_INSTALLER_ALIAS_TEST_ROOT=temp/ln-review/alias`.

- `python -B scripts/check-windows-installer-wrapper.py --iscc <verified ISCC> --output temp/ln-review/compile-verified --compile-only --scenario unicode-success` compiled the inert isolated wrapper in 2.914 s. An initial harness compile identified its stale `service/airk.exe` fixture name. The corrected harness generated `service/airksvc.exe`. The actual installer script SHA-256 was `ed907ad76f7abacffd6a10bd37677f21eac4af7b96f3782ee0af1d81a76f27d7`. The compile receipt SHA-256 was `b17c1f67ad552cdb5ec7cd3f1a69d0716b07ff69f5258ec75700383b03373dd5`.
- `python -B scripts/dev-check.py -p airk-service -p airkctl --target-dir target/leftover-notice --incremental on --offline --skip-fmt` passed in 26.254 s. Log SHA-256 `e42c9e7a4cc3db056359b000d12a3e1e40fc1b28510fb68230c6c2ac91eaeb5c`. Cargo timing `cargo-timing-20261206T015619207Z-fa6926309d0b50b6.html`.
- `cargo nextest run --profile ci -p airk-service --lib --locked --offline --timings --retries 0 --no-tests fail --no-default-features -E 'test(setup_role::)'` passed all 86 selected tests in 6.562 s, with 1,010 filtered. The full lane took 36.048 s. The test image SHA-256 was `665cef0c9e9c210548cd247c0620545b6e3a9bce136857d1d0c3edc8d829aafc`. Log SHA-256 `8f4dce1069f4639d92daed2404e88406ae7e68773ae9e1da9db1c6bc979ed17a`. Cargo timing `cargo-timing-20261206T015647565Z-fa6926309d0b50b6.html`.
- `python -B -m unittest -v` ran the whole modules `scripts.tests.test_service_installer_source scripts.tests.test_standalone_windows scripts.tests.test_installer_shell_json scripts.tests.test_installer_cli_alias scripts.tests.test_installer_shortcuts scripts.tests.test_inno_setup scripts.tests.test_package_standalone_linux scripts.tests.test_standalone_macos scripts.tests.test_current_macos_install scripts.tests.test_service_install`. In 72.218 s, it recorded 137 passes, six host-dependent skips and one stale assertion that looked for the old setup error helper before PATH publication. The actual service installer compiled with inert payload files and the compiled Pascal probe passed the geometry and text cases. After the test-only assertion update, `python -B -m unittest -v scripts.tests.test_standalone_windows.WindowsInstallerContracts.test_user_path_is_published_only_after_native_setup_and_removed_only_after_native_uninstall` passed. The full suite ran once. Full log SHA-256 `f5ab305fefaf5f06441d9c956fa8497dfb370798bd913a1cacf588fa69805274`. Focused log SHA-256 `8186d68ed607085ab761ddabd7cbeb845b9b605500eddd38b2cfb9f2d24c181d`.
- Changed-file rustfmt, `git diff --check` and `pwsh -NoProfile -File scripts/check-repo.ps1` passed. The repository check covered 5,126 files and verified AGENTS/CLAUDE equality.

The ownership audit verified 11,518 files and 3,070 directories in the warm target totaling 7,437,532,900 bytes, and 25 files in the review lane totaling 2,351,013 bytes. C: had 566,540,673,024 free bytes after validation. The installed dialog at real monitor DPI still needs platform qualification. Next action is the Copilot recheck.

### 5 December 2026 — Standalone build health

The reported Windows installer matches SHA-256
`7680559d2ae7abebaab72f512c2b0b13fdf721000021fca1e051574549109dbe`.
The pinned Inno extractor listed `{app}\service\airksvc.exe`,
`{app}\bin\airk.exe` and `{app}\payload-inventory.json`. Its compiled
roster lacked all three C7 receipts. The installer receipt gives the service
image SHA-256 `8cfaefbdd2d1a7ebac83ee5263936c872386e45829738c4d402738b5fbc4994e`,
which matches Health's report. On `2bd9bdebd`, `main_image` keeps that
service path, `payload_root` returns its `service` directory, and
`build()` fails on the first bounded read of `airk-install.json`.
`installed_identity` also finds no inventory there, yielding the null
runtime digest reported by Health.

The signed private I4 journey observed healthy build metadata on a different
signed pair under the decision 75 portable layout. The Windows compiled
installer check extracted only the model members. Neither exercised the
standalone service's build reader on the placed release pair. Linux and macOS
standalone staging also omitted the three C7 receipts.

The patch on `prep/health-inno-layout` places the original C7 receipts under
the standalone program root. The reader resolves the native image paths from
Core's install layout and checks the service and CLI against the original
C7 inventory. The compiled Windows installer audit verifies the extracted
images and receipts before invoking the service's read-only build observer.
The audit exercises the Health build reader from the compiled Inno layout.

Windows execution used Rust 1.100.1, the active interactive account
`TYAI\tdotn` and matching SID and default owner
`S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP was unavailable,
so diagnosis used local source, compiler listing and retained receipts.
The Cargo target was `temp/health-inno-layout/target` with offline inputs
and incremental compilation on. C: had 566,006,677,504 free bytes at
admission. The seat reserved 25 GiB above a 175 GiB floor for its isolated
target, scratch and cache activity.

- `python -B scripts/dev-check.py -p airk-core -p airk-host -p airk-supervisor -p airk-cli --offline`
  passed formatting. Its single Clippy invocation exited 101 after 190.998 s
  including formatting. Existing Windows integration-test code at
  `crates/airk-cli/tests/common/mod.rs:440–453` emits unreachable-code and
  unused-variable warnings with `--all-targets --no-default-features`.
  The affected fixture code matches the base. No Clippy retry ran.
- `python -B -m unittest -v scripts.tests.test_standalone_windows scripts.tests.test_package_standalone_linux scripts.tests.test_standalone_macos scripts.tests.test_local_wrappers scripts.tests.test_github_release scripts.tests.test_package_portable scripts.tests.test_service_installer_source.ServiceInstallerSource`
  passed 114 tests with six platform skips in 97.936 s. This included the
  reviewed Inno compiler and extractor on inert members. The script tests mock
  the extracted native build response. The next release installer build will
  exercise it with the reviewed candidate image.
- `cargo nextest run --profile ci -p airk-core -p airk-host -p airk-supervisor -p airk-cli --no-default-features --lib --locked --offline --timings --retries 0 --no-tests fail -E 'test(install_record::) | test(runtime_pair::) | test(runtime_metadata::) | test(role_admission::)'`
  passed 70 Windows tests with 568 skipped by the selection. Run
  `670f2353-602e-4ce9-884c-adf3eb55b09e` took 1.891 s after compilation.
  The checked batch took 224.623 s. The regression uses each host's native
  standalone paths when run on that host. Linux and macOS were covered by
  package layout tests on Windows in this batch.
- `pwsh -NoProfile -File scripts/check-repo.ps1` passed for 5,125 public
  files. The initial whitespace check caught a trailing blank line in this
  entry, which was removed before committing.

The logs, original compiled file roster and both Cargo timing copies are
under `temp/health-inno-layout/`. The ownership audit verified 15,882 target
and scratch entries and one updated Cargo cache entry. The shell approval
policy blocked recursive cleanup, so the idle target remains in the
worktree with 9,218,959,699 bytes of audited outputs. C: had 547,718,180,864
free bytes after the audit. Security review and the rebuilt candidate's
installed Windows, macOS and Linux journeys remain pending.


## 5 December 2026 · Index setup Apply refusals

The Windows reproduction on base `2bd9bdebdebf95f9d7772554a3e38f97e1742fda`
returned `catalog_index_setup_outcome_unknown` with no observation for all three
cases. It applied the first setup, drafted the same name and root with a fresh
key and `reuse_owned_storage`, then applied that draft. A separate stale draft
and a draft whose storage became occupied returned the same unknown response.
The repeat registration is the likely cause of the reported 1.8.216 smoke
failure. The second machine's catalog and receipts were unavailable.

The catalog owner now requires receipt absence plus a failure before the first
commit attempt to return a known refusal. The repeat binding returns
`index_setup_already_registered`, a stale revision returns
`catalog_revision_changed`, and occupied storage returns
`index_setup_storage_occupied`. A blocked commit remained unknown and a failure
after a saved reservation retained its matching observation. Exact replay
returned the original ready receipt. Admin preserves these refusals as HTTP 409
and displays the reasons. The CLI retains its JSON and names the receipt lookup
and index list. The public MCP tool catalog has no index setup mutation.

Validation on `prep/index-setup-refusal` used the Windows target
`temp/cargo-gte-decision76` with `CARGO_INCREMENTAL=1` and offline Cargo. The
baseline selector was
`test(=catalog_index_setup::tests::setup_apply_refusals_at_the_native_boundary)`
with `cargo nextest run --profile ci -p airk-catalog-control --lib --no-default-features --locked --timings --no-capture -E`.
It ran 1 test with 70 filtered in 4.386 s and took 23.192 s including build
and output audit. Run ID `0747d599-1e42-422d-8c47-5a1e994edf27`.
The first build attempt stopped at a test formatting diagnostic before any test ran.

The final native selection ran each test once with retries disabled.

```console
cargo nextest run --profile ci --no-default-features -p airk-catalog-control -p airk-store -p airkctl -p airk-https --lib --bins --locked --timings -E 'test(catalog_index_setup::tests::) | test(catalog_index_setup_control::refusal_tests::) | test(service::registry::catalog::setup::tests::) | test(=cli::library::tests::setup_unknown_prints_reconciliation_guidance_and_keeps_json) | test(=admin_plane::tests::r04_actual_setup_apply_and_receipt_preserve_data_but_not_session_identity)'
```

Nextest passed 29 of 29 across five binaries with 1,439 filtered in 16.665 s.
The run took 90.363 s with build and output audit. Run ID
`011d8eb0-8c22-4f03-8a68-f8c0586e2394`. The preceding build stopped at two
fixture compile errors before selecting any tests. Cargo timing reports are in
the target's `cargo-timings` directory under timestamps
`20261206T015314107Z`, `20261206T015615567Z`, `20261206T020143658Z`,
`20261206T020355706Z` and `20261206T020620356Z`.

The single Clippy invocation was
`cargo clippy --locked --offline --no-default-features --all-targets --timings -p airk-catalog-control -p airk-store -p airkctl -p airk-https -- -D warnings`.
It stopped on missing imports in the new CLI test after 103.136 s. The imports
were corrected and the CLI test passed in Nextest. Clippy has no passing receipt.
Admin `npm run build --prefix packages/admin` and `npm run check --prefix packages/admin`
passed. `node --test packages/admin/test/r04Outcomes.test.mjs` passed 38 tests in
404 ms. The sealed JavaScript SHA-256 is
`7f60c87c667851b3f3e127978ddf801008845633b62f57964ea064ff35c44938`.
Repository, formatting and whitespace checks passed.

The effective Windows user, interactive Explorer user and default owner were
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
C: had 580,164,034,560 free bytes at the initial sample and 555,897,729,024
after the final native batch. The 50 GiB Cargo reservation left the 175 GiB
floor intact. The warm target and timing receipts were retained. The shell
policy rejected recursive cleanup of the task's generated Admin dependencies
and npm cache. The ignored directories remain at `packages/admin/node_modules`
and `temp/index-setup-refusal-npm`. AIRK MCP status tools were unavailable.
No installed AIRK or paid calls were used. The commit awaits coordinator
security review.


### 5 December 2026 · Index setup security and Clippy follow-up

The clean review revision `1026f1aafd4ffccc52ba5b1dedf8b6d8cac34b37` ran the
scoped Clippy command below once. It exited 101 after 66.389 s. Without the
Windows debug fixture feature, the shared foreground helper left an unused
parameter and an unreachable success expression. Two combined-read session
helpers also compiled without their callers. Their feature gates now match
their users. The Windows build without the feature still refuses the reviewed
foreground fixture.

Copilot's P1 identified an unrecognized reservation error that could escape as
a generic refusal. The signed code revision
`9d2e018ea093613548824045b2be7ec5e370fa23` permits definitive Apply refusals for
three typed conflicts after receipt absence is confirmed. Other execution
failures retain the original request identity and any exact matching receipt
in the unknown-outcome response. The new regression presents a pending native
authority fence, verifies that the draft review still matches, and confirms
that the rejected reservation returns unknown with no setup receipt, catalog
revision change or storage creation.

The final checks ran once each on the clean signed code revision.

```console
cargo clippy --locked --offline --no-default-features --all-targets --timings -p airk-catalog-control -p airk-cli -p airk-https -p airk-store -p airkctl -- -D warnings
cargo nextest run --profile ci --locked --offline --no-default-features --timings -p airk-catalog-control -p airk-cli -p airk-https -p airk-store -p airkctl --lib --bins --test combined_reads --test i4_fixture --test service_runtime -E 'test(catalog_index_setup::tests::) | test(catalog_index_setup_control::refusal_tests::) | test(service::registry::catalog::setup::tests::) | test(=cli::library::tests::setup_unknown_prints_reconciliation_guidance_and_keeps_json) | test(=admin_plane::tests::r04_actual_setup_apply_and_receipt_preserve_data_but_not_session_identity) | test(=normal_airk_rejects_the_fixture_option_before_opening_state)'
cargo nextest run --profile ci --locked --offline --no-default-features --timings -p airk-cli --features test-i4-fixture --test combined_reads --test service_runtime --test-threads 1 -E 'test(=combined_reads::management_help::management_help_matches_the_project_free_i4_service)'
```

- Clippy passed with warnings denied in 37.337 s. The final Cargo timing is
  `cargo-timing-20261206T022620609Z-b7647e9b03e637ee.html`. The original failure
  timing is `cargo-timing-20261206T021137112Z-b7647e9b03e637ee.html`.
- The no-feature Nextest selection passed 31 tests with 1,601 filtered in
  11.251 s. The command took 106.088 s. Run ID
  `b07baa1c-6cfb-413f-96fc-ae977abdb981`. Timing
  `cargo-timing-20261206T022658593Z-b7647e9b03e637ee.html`.
- The private Windows I4 Help path passed 1 test with 147 filtered in 38.598 s.
  The command took 86.546 s. Run ID
  `26245fb0-8102-47d5-a9af-ba33f89973c4`. Timing
  `cargo-timing-20261206T022846277Z-b7647e9b03e637ee.html`.
  The service SHA-256 was
  `c150ea1f48dab527384d8d151c2b0ad4bc22f81fcd5ae13f327dff3efbea394d`.
  The unchanged companion was built with
  `cargo build --locked --offline --no-default-features --timings -p airkctl --features test-i4-fixture --bin airk`.
  Its SHA-256 was
  `46638a4ca093bd6c3c054d26296f4025970c54859103d0575d82008f2958ea9d`.

The earlier fixture-enabled selection on the lint-only intermediate source
passed its Help case. The watcher case timed out during its initial Index
settle step before reaching the replacement foreground launch. The final
selection compiled that test target and exercised the private Help path.
The watcher run remains recorded in `temp/index-setup-refusal-followup-i4.log`
under `1f4dbf6d-1ee9-4a07-a7a6-c72d70cf5224`.

Windows Rust 1.100.1 used the warm `temp/cargo-gte-decision76` target and
`CARGO_INCREMENTAL=1`. The shell, default owner and interactive desktop were
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
The final batch completed in 238.572 s including the output audit.
Observed C: free bytes were 548,502,773,760 before the follow-up and
523,747,975,168 after the final batch. Private fixture scratch was empty after
settlement. The three final logs are under `temp/` with prefix
`index-setup-refusal-9d2e018ea-`. Formatting, repository and whitespace checks
passed. Copilot recheck remains pending.

## 5 December 2026 — Project-free CLI Help

On `prep/help-no-project` from `2bd9bdebd`, top-level Help routes to the release guide owner without consulting the project catalog unless the user passes a scope selector. Explicit selections require admission, and a scope refusal identifies the selection and suggests retrying without selectors. MCP, Browser Admin and Workbench Management use the same release guide owner. The CLI reference, embedded Help catalog, shared Help manifest and sealed Admin assets were regenerated.

Windows execution used `TYAI\tdotn`. The effective SID, default owner and interactive desktop owner matched `S-1-5-21-3678370870-3858642417-826968105-1002`. The AIRK MCP connector was unavailable in the worker session, so source tracing used the worktree and runtime checks targeted private fixtures. The target was `wb-clean-tests/target`, with incremental compilation enabled. C: had 587,235,581,952 free bytes at initial inspection. The worker reserved 25 GiB above the 175 GiB floor for compilation and serialized fixtures.

Formatting and the single scoped Clippy run passed. Clippy took 131.62 seconds across `airkctl`, `airk-service` and `airk-cli` with the Windows I4 fixture features. Repository checks passed for 5,126 files. The sealed Admin bundle reproduced byte for byte under Node 24.15.0, and 10 Help presentation tests passed under the host's Node 24.21.0. The source input manifest SHA-256 is `33751f3a6f926f62beb9b9167ba38ef30fa113c06e4d884eb929ed733466681e`. The exact commands, timing paths and input digests are in the worker's `temp/help-no-project-receipts/`.

The single Windows Nextest run selected 26 cases. It passed 23, failed three and skipped 1,987 in 242.70 seconds. The no-selector CLI topic list returned successfully in the empty fixture, then the regression looked for the guide ID in the structural topic list. The assertion now checks the guide ID in the response's document list. The indexed-folder and existing CLI/I2/MCP projection tests stopped before service launch because the temporary parent grants mutation to other principals. The existing worktree source-scratch baseline has no such grants on the parent. The run did not reach the explicit-selector refusals or the Admin/I2/MCP comparison. The dispatch allowed one run, so the amended assertion and those fixture paths still need runtime verification.

The matched client and service digests were EE3FF709B924B4422ACC09656252308522BA4F3D0EA8C56455CA5ED0E3FBC5A4 and EA859847985D9F2BFBF65444EA5E685EB617B7EAFA580FF1FE423C3DA6699CAC. The Windows compiler and fixture processes exited, and the worker audited the changed target, scratch and Cargo cache entries for human ownership. The warm target and small receipts were retained. After the worker removed 1,357,740 disposable scratch bytes, C: had 566,537,576,448 bytes free. Security review is pending before integration.

## 5 December 2026 — Default-folder CLI read verification

Help validation settled 26 of 26 cases across the original run and the three authorized reruns. Commit `819a23e85` stayed unchanged for the reruns. The rejected scratch parent was `C:/Users/tdotn/AppData/Local/Temp/airk-help-no-project`. Its owner was `TYAI\tdotn`, and inherited Modify grants to other principals failed the native fixture policy. The rerun used a new child of the approved, same-owner `wb-clean-tests-source-scratch` sibling. Access policy and ownership required no changes.

The catalog-read sweep used one ready published catalog index in the private Windows fixture. The same service refused a legacy resolution request for the indexed folder, installation data directory and default collection. The CLI test ran from that indexed folder and a separate unindexed folder. Each run invoked every listed command once per folder through the native control pipe. An invalid `open` route exercised launch admission without starting a desktop browser. `admin url` returned the valid service bookmark from both folders.

On `819a23e85`, 15 read commands or forms incorrectly tried legacy registration lookup. The shared CLI path now uses the same catalog grant as Search and Find. A default single-index read takes its authority from the grant without adding a combined-read selector. Explicit legacy registration routes and explicit combined projections retain their existing authority. Progress and Usage report registration-specific state. Their refusals now explain how to select a service registration.

The table retains the observed exit outcome. `scoped_read_unavailable` now explains when the folder is outside the catalog projects. `project_not_registered` names the registration requirement and the `--service-project` selector.

| CLI command | Indexed before | Indexed after | Unindexed before | Unindexed after |
| --- | --- | --- | --- | --- |
| `search --mode lexical boundaryneedle` | `ok` | `ok` | `scoped_read_unavailable` | `scoped_read_unavailable` |
| `find wb_probe` | `ok` | `ok` | `scoped_read_unavailable` | `scoped_read_unavailable` |
| `read --start-line 1 --end-line 2 api/policy.md` | `project_not_registered` | `ok` | `project_not_registered` | `scoped_read_unavailable` |
| `read-document api/policy.md` | `ok` | `ok` | `scoped_read_unavailable` | `scoped_read_unavailable` |
| `context api/policy.md 1` | `project_not_registered` | `ok` | `project_not_registered` | `scoped_read_unavailable` |
| `outline api/probe.rs` | `project_not_registered` | `ok` | `project_not_registered` | `scoped_read_unavailable` |
| `symbol wb_probe` | `project_not_registered` | `ok` | `project_not_registered` | `scoped_read_unavailable` |
| `refs wb_probe` | `project_not_registered` | `ok` | `project_not_registered` | `scoped_read_unavailable` |
| `related wb_probe` | `ok` | `ok` | `scoped_read_unavailable` | `scoped_read_unavailable` |
| `info api/policy.md` | `project_not_registered` | `ok` | `project_not_registered` | `scoped_read_unavailable` |
| `files api` | `project_not_registered` | `ok` | `project_not_registered` | `scoped_read_unavailable` |
| `map` | `project_not_registered` | `ok` | `project_not_registered` | `scoped_read_unavailable` |
| `imports api` | `project_not_registered` | `ok` | `project_not_registered` | `scoped_read_unavailable` |
| `facts api` | `project_not_registered` | `ok` | `project_not_registered` | `scoped_read_unavailable` |
| `code-facts --name wb_probe` | `project_not_registered` | `ok` | `project_not_registered` | `scoped_read_unavailable` |
| `relationships wb_probe` | `project_not_registered` | `ok` | `project_not_registered` | `scoped_read_unavailable` |
| `parse find wb_probe` | `project_not_registered` | `ok` | `project_not_registered` | `scoped_read_unavailable` |
| `tests api/probe.rs` | `project_not_registered` | `ok` | `project_not_registered` | `scoped_read_unavailable` |
| `index status` | `ok` | `ok` | `scoped_read_unavailable` | `scoped_read_unavailable` |
| `index watch status` | `ok` | `ok` | `scoped_read_unavailable` | `scoped_read_unavailable` |
| `progress` | `project_not_registered` | `project_not_registered` | `project_not_registered` | `project_not_registered` |
| `trail` | `ok` | `ok` | `scoped_read_unavailable` | `scoped_read_unavailable` |
| `records list` | `ok` | `ok` | `scoped_read_unavailable` | `scoped_read_unavailable` |
| `usage policy` | `project_not_registered` | `project_not_registered` | `project_not_registered` | `project_not_registered` |
| `usage report` | `project_not_registered` | `project_not_registered` | `project_not_registered` | `project_not_registered` |
| `tools call airk_read_file --args {"path":"api/policy.md","start_line":1,"end_line":2}` | `project_not_registered` | `ok` | `project_not_registered` | `scoped_read_unavailable` |
| `help workbench-open-help` | `ok` | `ok` | `ok` | `ok` |
| `admin url` | `ok` | `ok` | `ok` | `ok` |
| `open --path /not-an-airk-admin-route` | `admin_launch_refused` | `admin_launch_refused` | `admin_launch_refused` | `admin_launch_refused` |
| `settings show` | `ok` | `ok` | `ok` | `ok` |

The baseline emitted all 60 observations and failed its candidate expectations in 57.58 seconds including compilation. After correction the sweep passed all 60 observations in 53.99 seconds including compilation. Each Nextest run selected one test and skipped 96. The original legacy fixture timed out waiting for indexing to settle before it reached the CLI read. The exact commands and Cargo timings are in the worker's `temp/help-no-project-receipts/catalog-cli-observed-before.log`, `catalog-cli-grant-after.log` and `catalog-cli-after.log`. Production installation and model calls were outside these fixture runs.

The follow-up fixture verified both explicit legacy selections. The backing registration received the native authority-1 refusal, and an explicitly supplied default collection preserved the legacy registration lookup and typed error. The test passed in 29.29 seconds including compilation, with 97 tests skipped. Formatting passed, scoped Clippy passed in 22.81 seconds, and repository checks passed for 5,126 files. The compiler and fixture processes exited. The worker audited 4,041 touched target entries and one Cargo cache entry under the verified human owner. The temporary directory was empty. The execution tool rejected deletion of the empty directory as blocked by policy. C: had 536,712,830,976 bytes free at the final audit. The warm target and receipts were retained.

### 5 December 2026 — Help and catalog read scope review corrections

Loopback MCP Help admits explicit indexes, sets and workspace defaults through the native catalog and revision-bound scope path. Unknown selections return the scoped-read refusal. Help without a selector ignores the connection's configured scope. The CLI evidence path permits implicit catalog grants for 18 named read tools. The `projects` regression confirms that an unrelated tool still requires a legacy service registration from either fixture folder.

On changes based on `2b809a286`, one CI-profile Nextest run passed all 28 selected cases across seven binaries, with 1,988 skipped and no retries. The batch covered all 26 original Help cases, the new loopback Help case in 7.681 seconds, and all 60 folder observations plus the negative grant assertion in 17.494 seconds. The batch took 87.225 seconds to run and 219.63 seconds including compilation. Scoped Clippy passed with warnings denied in 58.88 seconds for Core, CLI, CLI integration fixtures and Service. Cargo formatting, the private CLI companion build and repository checks passed. Exact commands, build timings and observations are in `temp/help-no-project-receipts/review-fixes-*.log`.

The Windows runs used `TYAI\tdotn` with SID and output owner `S-1-5-21-3678370870-3858642417-826968105-1002`, the warm worktree target, incremental compilation, a 25 GiB reservation and a 175 GiB free-space floor. After the writers exited, 2,733 touched target entries and one Cargo cache entry matched the verified owner. The private scratch was empty and C: had 512,062,578,688 bytes free at the final audit. The installed AIRK was untouched. Copilot recheck follows.

## 5 December 2026 — Windows schema-1 predecessor reset

On `prep/predecessor-reset` from `84349bfe4`, the two integrated-suite
receipts at `20261206T035639.2623516Z` and `20261206T035906.5872350Z` show
Inno exit 7 and `setup_owner_refused: install_file_unknown_schema`.
`setup_role::transaction::admission_time` validated the settled
`active-setup.json` with the current-format decoder before discovering the
live pointer. After the original silent uninstall removed the pointer and
program record, its settled removal still embedded the old schema-1 record.
The old wrapper recorded `delete_indexes: keep`. In the GUI, the same native
plan failed on the location page before the reset disclosure.

Windows Setup now checks original Inno custody for schema-1 predecessors.
The acknowledged path completes the original uninstall, verifies its
settlement and resets the proven leftover roots. The successor archives the
settled active operation and keeps earlier receipts as history. The schema-2
preservation test verifies the current pointer, record, active owner and an
index canary with both acknowledgement flags set. The separate in-place
upgrade assignment owns schema-2 installation behavior.

The Windows shell, default owner and interactive desktop matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK
MCP was unavailable. Validation used private fixtures and Windows Rust
1.100.1 with incremental compilation at `temp/cargo-gte-decision76`.
C: started at 465,413,120,000 free bytes. The warm target measured 70,662,836,646
bytes before the batch. The largest build reservation was 75 GiB and observed
free space stayed above the campaign's 175 GiB floor.

One scoped Clippy invocation stopped on import errors after 105.661 s
(`cargo-timing-20261206T041219169Z-b7647e9b03e637ee.html`). The imports were
corrected and the affected Rust code then compiled in Nextest. The dispatch
allowed one Clippy invocation. CI-profile Nextest passed 136 selected cases
across Core, Service and CLI, filtered 1,424 and completed in 189.519 s
including build (`64244baa-fb4f-400f-bdf2-a735412bc9f1`,
`cargo-timing-20261206T041519230Z-b7647e9b03e637ee.html`). The separately
requested schema-2 preservation case passed in its own selection, with 1,560
filtered and 32.129 s including build
(`d16f86ec-7e7e-4a13-964a-933d88083899`,
`cargo-timing-20261206T042024231Z-b7647e9b03e637ee.html`).

The installer source suite passed 24 checks and skipped one compiled notice
fixture. Both touched wrapper assertions passed again after the schema-1
registration branch was isolated. A compile-only attempt refused the installed
Inno compiler path before compilation because its authenticated toolchain
closure was unavailable in that location. Formatting, repository and whitespace
checks passed. Exact commands and logs are in
`temp/predecessor-reset-receipts/`. Security review and a signed installer
replay against a disposable 1.8.213 installation remain pending.

After Cargo and linker exit, the owner audit covered 6,656 touched target
entries, 403 output parents, nine receipt entries and one Cargo cache entry.
Fixture scratch was empty. The warm target and small receipts were retained.
C: had 458,066,931,712 free bytes at the audit.

### Schema-1 reset Clippy follow-up

A single Windows Clippy run passed on signed commit `b0e8376d7` for
`airk-core`, `airk-service` and `airk-cli` with all targets, no default
features and warnings denied. The run used Rust 1.100.1, incremental
compilation and `temp/cargo-gte-decision76`. It took 29.996 s including the
driver. The exact command and output are in
`temp/predecessor-reset-receipts/clippy-b0e8376d7.txt` and the Cargo timing
file is `cargo-timing-20261206T042503280Z-b7647e9b03e637ee.html`.
The existing Windows test evidence still applies to the unchanged source.

The effective Windows user, default owner and desktop matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`. The
compiler and linker exited. The owner audit covered 667 touched target
entries and 224 output parents. Fixture scratch and the global Cargo
cache had zero touched entries. C: had 457,477,722,112 free bytes after
audit. Security review and signed predecessor replay remain pending.

### Live schema-1 predecessors require manual uninstall

The Copilot P1 review of `b0e8376d7` found that the planned launch returned
a pathname after verifying the original Inno EXE and DAT. Inno 6.7.1 opens
the DAT exclusively, first for reading and then for read/write. A disposable
Windows probe returned sharing violation 32 for both exclusive opens while
the read pin was held. The exclusive open succeeded after the pin was
released. The probe and decision are recorded in
`temp/predecessor-reset-receipts/inno-exclusive-dat-probe.txt`.
[Inno 6.7.1 uninstaller source](https://github.com/jrsoftware/issrc/blob/is-6_7_1/Projects/Src/Setup.Uninstall.pas#L551-L620)

On base `a9ef728bf`, the follow-up removes the automatic uninstaller launch.
The wizard and silent Setup report `predecessor_uninstall_required` for a
live schema-1 installation and direct the user to Windows Settings or the
original uninstaller. The reset still requires consent and verifies settled
removal custody before clearing leftover roots and archiving the old active
record. Windows fixtures cover the live refusal, schema-2 preservation,
unknown schema and consent-gated cleanup after a settled uninstall.

One warnings-denied Clippy run passed for all targets in Core, Service and
CLI in 24.781 s including the driver
(`cargo-timing-20261206T044323058Z-b7647e9b03e637ee.html`). One Windows
CI-profile Nextest run passed 137 selected cases and filtered 1,424 in
38.755 s including build (`9be4c103-1098-4e89-b204-b3ba4e5c22f4`,
`cargo-timing-20261206T044353888Z-b7647e9b03e637ee.html`). The installer
source suite passed 25 checks and skipped the fixture that requires the
pinned Inno compiler. Formatting, repository and whitespace checks passed.
Exact commands and logs are in `temp/predecessor-reset-receipts/` with the
suffix `manual-uninstall.txt`.

Windows ran as `TYAI\tdotn` with effective, default-owner and interactive SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. The warm
`temp/cargo-gte-decision76` target used incremental compilation. The C:
reservation was 25 GiB above the 175 GiB floor. After the target writers
exited, the audit covered 1,159 touched target entries and 264 direct output
parents, with empty fixture scratch and 449,894,871,040 free bytes on C:.
Copilot recheck and signed installer replay remain pending.

## 5 December 2026 — Current-format Windows upgrade

The 1.8.217 baseline at `073dad7d6` rejects both the GUI and silent install
before placement when the current I4 pointer exists. The setup plan and
prepare require the original uninstall. If removal retains nonempty roots,
fresh Install refuses those roots. A fresh install after purge creates an
empty catalog. The user directed subsequent compatible Windows builds to
retain the populated installation. [Setup contract](../../crates/airk-service/src/setup_role/CONTRACT.md#current-format-windows-replacement)

The candidate admits a verified `airk-install-record/2` Inno upgrade or same
release repair at the original roots. It verifies state before and after the
service drain, preserves the install ID and rejects downgrades. The native
fixture advanced from 1.8.217 to 1.8.218 with the same catalog namespace and
revision, index file bytes and lexical results. [Installed suite section 10](../testing/integrated-suite.md#10-in-place-upgrade)

Windows execution verified `TYAI\tdotn`, interactive SID and default owner
`S-1-5-21-3678370870-3858642417-826968105-1002`. The warm
`temp/health-inno-layout/target` used incremental compilation and a 64 GiB
reservation against a 175 GiB floor. C: had 457,423,941,632 bytes free before
Clippy and 451,197,456,384 after Nextest. Both runs retained the timing report
and audited their updated outputs. Scratch was empty after the native test
processes exited. Exact commands and observations are in the private
`temp/inplace-upgrade` receipts.

- Scoped Clippy stopped after 91.356 seconds at an obsolete caller name in
  the shared version parser. The caller was corrected before the native test
  batch. The requested single Clippy invocation leaves a final Clippy pass
  pending.
- The CI-profile Nextest batch passed all 135 selected cases, with 2,261
  skipped. It took 182.499 seconds including compilation. The audit checked
  5,466 touched outputs.
- All 15 installer source checks passed. Section 10's dry run emitted the
  fixture-only silent command and both before/after comparisons. Repository
  checks, whitespace checks and AGENTS/CLAUDE equality passed.

Security review and a signed-candidate execution of section 10 on a
disposable populated installation remain pending. No paid model calls or
live installation changes ran in this worker.

### 5 December 2026 — Upgrade validation follow-up

On unchanged source `3a8c27158`, warnings-denied Clippy passed for all
targets of Core, Installer, Service and Store in 41.048 seconds. One
CI-profile Nextest run passed all 165 selected tests with 2,664 skipped.
It covered the install record, setup role, state contract and checkpoint
regressions in 70.025 seconds including compilation. No source correction
was needed.

Both runs used the same verified human, warm target, incremental setting,
64 GiB reservation and 175 GiB free-space floor. The output audits checked
309 and 280 touched entries. C: had 449,900,158,976 bytes free after Nextest.
Timing reports and details are retained with `clippy-3a8c27158-receipt.txt`
and `nextest-3a8c27158-receipt.txt` under the private `temp/inplace-upgrade`
directory.

```powershell
cargo clippy --locked --offline --timings --all-targets --no-default-features -p airk-core -p airk-installer -p airk-service -p airk-store -- -D warnings
cargo nextest run --profile ci --locked --offline --timings --lib --no-default-features -p airk-core -p airk-installer -p airk-service -p airk-store -E 'test(install_record::) | test(setup_role::) | test(runtime_install::state_contract::) | test(checkpoint)'
```

The coordinator owns the signed installed section 10 run with the next build.

### 5 December 2026 — Repair and interrupted-upgrade review coverage

Copilot requested an executed same-version repair and an interrupted
same-location upgrade. Both now drive the native setup role on a disposable
I4 installation with an activated catalog and a real searchable index. The
upgrade child exits after replacing the service executable. The role
projects the original request as requiring placement and completion,
re-prepares it, then publishes the complete candidate and admits startup.
Both cases keep the catalog namespace and revision, lexical results, index
bytes, and canaries in data, state, cache and logs. Authenticode and command
launch use inert fixture images. The coordinator owns the signed installed
journey.

Scoped test and audit results on the follow-up to `469591079`:

- The first CI-profile setup-role run passed 88 existing cases. Two new
  cases stopped while the fixture seeded a receipt before attaching its
  owner. That fixture ordering was corrected. No product defect surfaced.
- The corrected Nextest run passed both journeys with 1,098 skipped in
  29.205 seconds including compilation. Warnings-denied Service Clippy
  passed on the corrected fixture in 8.308 seconds. Exact commands, timing
  reports and observations are in the private `temp/inplace-upgrade`
  receipts named `nextest-repair-recovery-fixture-owner` and
  `clippy-repair-recovery-final`.
- Windows verified `TYAI\tdotn`, SID and token owner
  `S-1-5-21-3678370870-3858642417-826968105-1002`. The warm target
  used incremental compilation and a 64 GiB reservation with a 175 GiB
  floor. Audits checked 178 test outputs and 19 Clippy outputs. C: had
  431,265,325,056 bytes free after Clippy.

### 5 December 2026 — One JSON document for compound catalog commands

On `prep/json-one-document` from `a063b3e4c`, the CLI now keeps the complete
index setup draft and apply response in one JSON object. The catalog apply
commands `change`, `set-create`, `set-rename`, `set-delete`, `rename`,
`retire` and `describe` retain their ordered replies in `steps`. Paginated
`library list --all` retains its full native replies in `pages`. The
[I2 contract](../../crates/airkctl/src/contract/CONTRACT.md#compound-catalog-cli-json)
records the wire change. Service lifecycle commands and standalone
`library setup-apply` already used one terminal result. The separately
documented interactive, framed and raw-output paths keep their format.

The CLI CI-profile Nextest batch passed 8 tests with 390 skipped in
88.37 seconds including compilation. The private IPC fixture compared full
JSON values through the CLI parser for setup success and uncertainty, each
catalog apply command, set reuse, and two-page output. The native Help
generation batch passed 3 tests with 205 skipped in 114.79 seconds. The
generated CLI reference and parser, native and UI Help catalogs agree. Both
UI Help manifest tests and all 73 service-client Python tests passed. The
integrated-suite PowerShell parsers accepted synthetic setup and list
envelopes. The repository check passed for 5,136 files. The browser export
journey requires the separately provisioned sealed fixture.

The one warnings-denied Clippy invocation flagged the prefix on the three
new Rust variant names after 88.51 seconds. The variants were renamed
while preserving the wire tags, and the subsequent CLI tests compiled and
passed with those names. The dispatch specified one Clippy invocation.
The exact validated Git blobs are as follows.

- Library commands `4cf1a212a7364901bd5bc06247c1b7580c6b240e`
- CLI tests `8ec34430d60c4aadba76cedf86f69c9ef39a4c1c`
- CLI dispatcher `fcce8ba57fca4b3b942a451d2a8ee60c804583ff`
- Typed contract `1ce43bc4c87cb5889460913713049b8234a5cbfb`

The worktree keeps exact commands, timing paths and results in
`temp/json-one-document/{clippy,nextest,help-generation,repository}.log`.

The Windows shell ran as `TYAI\tdotn`, interactive SID and default owner
`S-1-5-21-3678370870-3858642417-826968105-1002`. Cargo used the worktree's
`target`, incremental compilation and six jobs under a 25 GiB reservation
above a 175 GiB floor. The three audits covered 720, 1,140 and 1,892 touched
target entries and one Cargo cache entry. The test scratch was empty and
removed after the writers exited. Free space on C was 438,292,287,488 bytes.
The Python suite used the human's default temporary directory. Its policy
was verified afterward, when the ephemeral fixtures were unavailable for
per-file owner audit. AIRK MCP was unavailable in the dispatch, so source
navigation used local tools. Installed validation was outside this dispatch.

The review follow-up passed warnings-denied Clippy on commit `097f6b347`
across all targets for `airkctl`, `airk-cli` and `airk-mcp`, with default
features disabled. Formatting and Clippy took 72.18 seconds together. One CI-profile
Nextest run passed all 11 CLI and Help tests with 595 skipped in 79.65 seconds
including compilation. The 73 service-client tests and 2 UI Help manifest
tests also passed. The repository check passed for 5,136 public files.

The worktree retains exact commands and timings in the `clippy-review-097f6b347.log`,
`nextest-review-097f6b347.log` and `script-tests-review-097f6b347.log` receipts
under `temp/json-one-document/`. The follow-up reused the verified Windows
identity, worktree Cargo target, six jobs, incremental compilation and 25 GiB
reservation. Ownership audits covered 995 Clippy entries, 2,228 Nextest
entries and one Cargo cache entry. The writers exited and the private test
folders were empty at cleanup. C had 428,664,254,464 bytes available during
the final audit.

Copilot's consumer review found that the maintained Bearing replay verifier
read a catalog page at the top level and that the VS Code window-scope
adapter split CLI stdout into lines. The verifier now checks every page in
the catalog list. The adapter requests JSON on the framed CLI invocation and
keeps the change steps and typed error details. The sweep also found the
same old list assumption in the Admin transport parity test. That test now
compares the complete CLI envelope with the HTTP and framed editor pages.

Warnings-denied Clippy passed for all targets in `airk-cli`, `airkctl` and
`airk-mcp` with the private I4 fixture feature in 62.59 seconds including
formatting. Six Bearing admission tests and 39 VS Code scope tests passed,
along with the repository and whitespace checks. One VS Code test file
initially could not load the generated metadata codec in its isolated build.
After the owner generator supplied that module, the previously unloaded
file's 29 tests passed.

The private I4 companion build passed in 29.21 seconds. The Admin parity
case passed the catalog page comparison and set recovery, then failed
waiting for reviewed index work to settle. Its last observation showed a
ready index with `indexed=true` and `idle=false`. Nextest selected one case
with 20 skipped. The case ran for 127.80 seconds, and the batch including
compilation took 252.02 seconds. The fixture shut down and its scratch was
empty. Copilot recheck remains.

The exact commands, artifact and timing identities, and diagnostics are
in the `consumer-*.log` receipts under `temp/json-one-document/`. The verified
Windows human used the same worktree target with incremental compilation
and six jobs under a 32 GiB reservation above a 175 GiB floor. The output
audits covered 1,114 Clippy entries, 672 companion build entries and 4,894
Nextest entries, along with one touched Cargo cache entry. The private
scratch was removed after its writers exited. C had 422,909,054,976 bytes free.

The final review follow-up preserves the complete catalog refusal document
under `nativeResponse.native`, alongside the adapter's class, exit code and
error code. The regression compares the entire native envelope, including
its original status, ordered steps and a field that also appears in the
adapter result. The isolated TypeScript build and all 39 VS Code scope tests
passed in 11.75 seconds including compilation. The verified human audited
261 generated outputs. The `refusal-vscode.log` and `refusal-repository.log`
receipts are under `temp/json-one-document/`.

## 5 December 2026 — Implicit CLI scope after joining an index set

On `prep/implicit-scope-sets` from `a063b3e4c`, the CLI and standalone
Workbench now resolve an unselected evidence read through the same folder
resolver. A stored workspace default takes precedence through native workspace
admission. Otherwise the resolver counts live indexes with an enabled source
that contains the folder. It admits the unique index and only its covering
memberships in a revision-fenced window. The typed refusal identifies
competing indexes or a missing covering membership. MCP requires a configured,
explicit or stored scope because automatic inference would authorize an agent
read from its folder alone. [CLI contract](../../crates/airkctl/src/contract/CONTRACT.md)

The Windows fixture verified Search and Read in one index belonging to two
sets, a refusal for an uncovered subtree and a refusal naming both covering
indexes for a nested folder. A stored default selected an index outside the
covered pair, then drove the 60 command observations from the two actual
working directories. Legacy selection, existing window admission, explicit
set expansion and project-free Help each had a passing fixture.

```console
cargo nextest run --profile ci --test-threads 1 --locked --offline --timings --no-default-features -p airk-cli --features test-i4-fixture --test combined_reads -E 'test(catalog_cli_) | test(=one_tree_cli_keeps_reads_and_controls_inside_the_catalog_scope) | test(=top_level_help_stays_project_free_inside_an_indexed_folder) | test(=open_reads_keep_cli_and_pipe_results_and_expand_sets)'
cargo nextest run --profile ci --test-threads 1 --locked --offline --timings --no-default-features -p airk-cli --features test-i4-fixture --test combined_reads -E 'test(=combined_reads::catalog_cli_scope::catalog_cli_reads_use_the_same_default_root) | test(=combined_reads::management_help::top_level_help_stays_project_free_inside_an_indexed_folder)'
```

The first invocation selected four cases, passed three and skipped 95. The
new case stopped after its shared-index reads and the intended typed refusal
for the uncovered subtree. Its assertion used the backing binding in place
of the public catalog name. The correction used the fixture's independent
`combined0` and `combined2` names with their IDs. The initial filter omitted
the module-qualified Help case. With both inputs corrected, the targeted
invocation passed two cases and skipped 97. The first and second run IDs were
`b261ded2-1985-4351-a0eb-1885b284ac1a` and
`23237349-cf73-4560-83ed-4b317f413d0c`. Elapsed times including builds were
172.902 s and 43.263 s. Both used Nextest 0.9.148 with the CI profile.

Scoped Clippy with warnings denied passed in 49.317 s after correcting an
unqualified `Incarnation` type that stopped the first compile. The standalone
debug I4 companion built in 79.925 s. The rustfmt, repository, whitespace and
1.8.217 version agreement checks passed. Windows validation used Rust 1.100.1,
`temp/cargo-gte-decision76`, `CARGO_INCREMENTAL=1` and six build jobs. Exact
Clippy, build and Nextest commands, Cargo timings, source hashes and service
and client SHA-256 digests are in `temp/implicit-scope-sets-validation`.
The AIRK MCP connector was unavailable in this worker. Source tracing used
local reads and validation used a disposable service.

Windows execution verified the shell, token default owner and interactive
desktop as `TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
C: had 422,926,741,504 free bytes before a 45 GiB reservation above a 175 GiB
floor. After the compiler and service exited, 5,197 changed target entries,
one Cargo cache entry and the seven validation receipts matched the human
owner. C: had 416,897,601,536 bytes free. The fixture removed its transient
payloads and the execution tool blocked removal of the empty scratch parent.
The warm target and validation receipts were retained. Independent security
review is the next step.

### 5 December 2026 — Implicit scope review follow-up

On `9b388bfee`, the coordinator confirmed that the working folder selects the
index and its covering memberships. The owner CLI reads the full configured
scope of those memberships. The fixture now starts Search and Read from
`api/feature` and requires the `api/policy.md` sibling, while Search excludes
the matching passages outside `api`. MCP workspace reads still require a
configured, explicit or stored scope.

The ambiguity refusal uses the existing error line's
`native.covering_indexes` field to carry every covering index name and ID.
The human message lists the indexes if they fit and points to the JSON
diagnostic when they exceed the message budget. The new Windows case verifies
complete 20-index lists through both Search and Read. The I2 schema comparison
and error-line decoding and message-budget controls passed.

Windows Rust 1.100.1 reused `temp/cargo-gte-decision76` with incremental
compilation and six build jobs. Warnings-denied Clippy passed in one
invocation in 7.820 s. The debug I4 companion built in 10.784 s. Nextest
0.9.148 used the CI profile and selected six cases across three binaries.
All six passed and 521 were filtered. Run ID
`2e6b8d8a-aa54-4caa-a811-4f007f7852ac`. The run took 56.061 s and 97.971 s
including compilation. Exact commands, Cargo timing paths, source hashes
and client and service SHA-256 digests are in
`temp/implicit-scope-review-validation`.

The shell, token default owner and interactive desktop matched `TYAI\tdotn`
and SID `S-1-5-21-3678370870-3858642417-826968105-1002`. C: had
414,381,154,304 free bytes before the 20 GiB reservation above the 175 GiB
floor. When the disposable service and compiler exited, the audit verified
1,045 touched target entries and one Cargo cache entry. The fixture removed
its transient payloads and left its scratch empty. C: had 413,423,992,832
bytes free. The installed service was outside validation. Copilot recheck
follows.

### 6 December 2026 — Windows reinstall after a settled uninstall

On `prep/reinstall-after-purge` from `06e04abef`, Inno calls the retained
native image after tracked-file removal. Native cleanup checks the original
settled operation and root, removes the sealed handoff and empty owned
program directories, and records sharing violations and other residue in the
settled receipt. Fresh setup can reuse that program location without reset
consent once it verifies the remaining handoff and empty payload directories.
Setup retains the private state receipts that prove custody. Foreign entries
refuse placement, and the native location problem leads the GUI and silent
refusals. An admitted historical keep-data removal retains the populated index
and state. Fresh setup still refuses those nonempty locations.

The shell, interactive Explorer and token default owner matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
AIRK MCP was unavailable. The Windows checks used the worktree's warm
`temp/health-inno-layout/target`, pinned Rust 1.100.1, Nextest 0.9.148 and
`CARGO_INCREMENTAL=1`. Private receipts in `temp/reinstall-after-purge`
include the exact commands and timing report paths. The 64 GiB Cargo
reservation and 1 GiB Inno fixture reservation used a 175 GiB free-space
floor. C: had 355,348,037,632 bytes free at the start of Clippy and
348,054,061,056 after Nextest. Cargo and compiler descendants exited. The
warm target and the small compiler fixture and receipts are retained.

- Warnings-denied Clippy passed for `airk-service` and `airk-cli` with all
  targets in 130.360 s. The output audit covered 1,406 touched target entries.
- CI-profile Nextest passed all 97 selected tests and skipped 1,044. The
  tests took 8.658 s and the build and tests took 179.309 s. The audit
  covered 5,628 touched target entries. The new cases cover a sharing
  violation and successful same-location reinstall after purge, foreign
  and changed handoff refusal, the location headline and retained-data refusal.
- All 18 installer source checks passed. The pinned Inno 6.7.1 inert
  `uninstall-handoff` and `uninstall-resume` journeys passed after the stub's
  plan gained the required placement kind. The first compiled attempt
  stopped at that stale stub plan before placement. Corrected wrapper
  receipt SHA-256
  `9a3ec8827250d185b178e49cda868bcdefa0188415f243535306406b60b6a170`.
- Repository, changed Rust formatting and whitespace checks passed.

Independent security review and a signed-candidate replay of Section 9 on
a disposable installation remain pending. No installer ran against the
real AIRK Service location, and no paid calls ran.

#### 6 December 2026 — Copilot security review correction

Copilot reviewed `5f07dbf15` and found two release blockers and a receipt
test gap. Inno now requires native program cleanup during `usUninstall`.
The pinned Inno 6.7.1 uninstaller releases its launching process with success
during tracked cleanup, before `usPostUninstall` can report a failure. A
sharing or custody failure now aborts before that point and preserves the
original uninstaller pair, request and settled native receipt. Inno removes
its verified EXE/DAT pair and then attempts the empty program root.

Fresh setup uses the digest-verified inventory from the original settled
removal, including the older exact-operation recovery copy where needed.
It refuses missing or changed custody and binds the observed directory
identities before cleanup. The regression preserves a directory listed
only by the incoming payload and refuses a replacement at a reviewed path.
Both Plan and Prepare name the receipt problem and preserve the handoff,
directories and active owner for deleted, truncated, re-keyed and forged
settled removal receipts.

The shell, Explorer and default owner verified as `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. The warm Cargo target
was `temp/health-inno-layout/target`, with incremental compilation on and
64 GiB reserved above the 175 GiB free-space floor. C: had
347,665,747,968 bytes free before Clippy and 347,191,328,768 after Nextest.
Cargo, compiler and fixture processes have exited. Guarded receipts are in
`temp/reinstall-review-fix`.

- Warnings-denied Clippy passed in 12.691 s with 697 touched target entries
  audited. The CI-profile Nextest batch passed 99 tests and skipped 1,044.
  It took 8.150 s and 43.343 s including compilation, with 527 touched
  target entries audited.
- All 18 installer source checks and both compiled inert Inno journeys
  passed. The failure fixture returned nonzero, kept the original pair
  and emitted no completion marker before a successful retry. The Inno
  receipt SHA-256 is
  `34c4faab86eab8e077c54901de0e36cc62a1d297ecc753d6ff448a27bb5abec9`.

Copilot recheck and the signed-candidate disposable Section 9 replay remain
pending. No installer ran against the real service location.

### 6 December 2026 — Installed VS Code suite, sections 12 and 13

Windows validation used VS Code 1.149.0 and the running, verified AIRK Service
1.8.218, installation ID `2820b48919da557d45fa255f8462409c`. The account,
token default owner and interactive Explorer matched `TYAI	dotn` and SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. The installed runtime
digest was `2a670fb3e8dec02082d57180314d61c9221a30892d6e54e0f0cbd5e5d4b2e839`.
The installer executable and 1.8.218 VSIX were unavailable in the inspected
artifact directories. The local 1.8.216 VSIX digest was
`bfa67085cc929db68b4b412edc9fb1cb100ad77fc9131fa45c5ba67290b96ac0`. The
retained 1.8.213 predecessor digest was
`29490a838b0723a62cbc6922b69e0da271713f64783806a820b7cdd8236b48b9`.
The source baseline was `3e04d868a`. C: had 341,970,419,712 free bytes
before the first launch, with a 2 GiB allowance for serial editor profiles,
dependency cache and receipts and a 175 GiB free-space floor.

The initial run was stopped after repeated harness failures. Corrections
accounted for VS Code's copied registry manifest, used the installed folder
instead of a nonexistent public extension mode field, and accepted the native
Stop observation. The later corrections preserved canonical pointer bytes,
matched the CLI control to the editor's covering memberships, disabled the
unrelated Git extension and used a persistent development window for Reload
Window. Runs 3 and 4 audited 2,143 and 1,651 output entries respectively. The
second run's blanket audit stopped at a same-user Git askpass directory with
restricted inheritance. A separate check verified same-human ownership of all
8,764 entries and the checked output parents for 271 direct evidence files.
The suite retained its private profiles and did not apply an index-set default
to munarium. The catalog revision remained 4.

Receipt folders under `temp/integrated-suite/` retain actual argv, inputs,
native replies, screenshots, timing, and each case's original verdict:

- `editor-20261206T112051.3104176Z` contains the stopped harness diagnostic.
- `editor-20261206T112359.7754241Z` contains the full live run.
- `editor-20261206T113312.0711236Z` contains the corrected digest, readiness and search checks.
- `editor-20261206T113610.1365487Z` contains the cited-note, reload diagnostic and completed scoring checks.
- `editor-20261206T114049.3028754Z` contains the full installed program inventory comparison and the persistent Reload Window and reopen journey.

| Case | Result | Elapsed (s) | Evidence and next step |
| --- | --- | ---: | --- |
| 12.1 | Pass | 1.142 | VS Code listed the exact version. The installed payload, registration manifest, Help and notices matched the verified VSIX inventory. |
| 12.2 | Pass | 13.533 | The isolated extension activated against the verified live installation with no bootstrap prompt. |
| 12.3 | Product failure | 29.123 | The editor offered Start, but still showed Service stopped after the CLI started a healthy new instance. Extension lifecycle owner should observe external Start and reconcile the window without a reload. |
| 12.4 | Skipped | — | Service removal was outside live validation. The gated offline bootstrap driver needs security review and a disposable-installation run. |
| 12.5 | Product failure | 7.031 | The isolated, canonical pointer with a corrupt record digest produced the expected refusal and still offered Install AIRK Service. Bootstrap guidance owner should restrict this state to recovery. |
| 12.6 | Product failure | 19.421 | The 1.8.213 predecessor refused the current record with `install_file_unknown_schema` before upgrade history could be seeded. Installer and extension owners should use the exact direct predecessor package or settle its record compatibility. |
| 12.7 | Pass | 19.324 | The extension disappeared from the isolated installation. The service stayed healthy with the same instance, the program inventory and PATH matched, and the editor helpers exited. |
| 12.8 | Known issue | 12.337 | The old-layout shim remained first on the isolated PATH. Migration remains open. [Known issues](known-issues.md) |
| 13.1 | Blocked | 15.873 | The single-folder view showed munarium ready. The installed catalog had no second index for the multi-root case. Qualification needs a second ready index. |
| 13.2 | Pass | 22.842 | All three Explorer bodies matched the same CLI scope after normalization. Citations retained paths, lines and revisions, and the scored order was disclosed. |
| 13.3 | Pass | 20.577 | VS Code opened the cited munarium file at the cited line. |
| 13.4 | Product failure | 12.338 | After selection and the shipped command, Workbench reported no indexed folders for munarium. The Workbench scope owner can compare the recognized Explorer covering index with the selection command's workspace admission. |
| 13.5 | Product failure | 43.587 | Explorer resolved the implicit scope. Workbench still asked for a current workspace scope and produced no settled search, so the cited note could not be saved. The Workbench owner can start from the private renderer evidence. |
| 13.6 | Pass | 10.986 | Service Help answered from an empty window. |
| 13.7 | Product failure | 71.072 | Reload and close/reopen reconnected to the same installation, and the saved search reopened. The Workbench scope failure from 13.5 prevented a cited note from being seeded and checked. |
| 13.8 | Pass | 28.779 | Both settings matched the CLI, and the revised order matched. Search reranking was restored to enabled. |
| 13.9 | Product failure | 23.379 | The interrupted Explorer search cleared previous results and returned typed `service_start_failed` with `retryable: false`. The service restarted. The transport and Explorer owners should check restart refusal classification and the recovery transition. |
| 13.10 | Pass | 17.932 | The editor and implicit CLI selected the same covering index and their complete bodies matched. |

The dry run, JavaScript syntax checks, repository and whitespace checks and 56
existing editor-helper tests passed. The last run audited 1,188 output entries
and recorded 328,210,915,328 free bytes. The verified install pointer was
unchanged and no suite editor process remained. The service stayed installed
and finished healthy. No paid call or agent turn was sent. The exact 1.8.218 VSIX, the
destructive absence case and the recorded failed or blocked cases still
prevent the 1.9.0 release gate from passing.

### 6 December 2026 — VSIX harness follow-up for the 1.8.219 run

Case 12.6 now verifies the install-record decoder in the two supplied VSIX
archives. It requires an older current-format predecessor and keeps both
activations in the same private profile. The runner requires `-Vsix` and
compares its version with the verified installed service. An explicit
`-AllowVersionSkew` records a diagnostic version mismatch in the receipts.

Case 13.1 first checks readiness on eligible indexes. Its fallback uses
a fictional Markdown source and separate index data under the run's
checked fixture directory. After the editor closes, the runner removes the
setup-created index set and retires the exact fixture index through the
native catalog. It audits ownership before removing the fixture directory.
A changed or unsettled catalog binding leaves the fixture and the receipts
for diagnosis.

The checked shell, default owner and desktop matched `TYAI	dotn` and SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. Seven focused Node
tests passed using stubbed native responses. Read-only archive inspection
confirmed that the retained 1.8.213 artifact declares `airk-install-record/1`
and the 1.8.216 artifact declares `airk-install-record/2`. JavaScript syntax,
PowerShell parsing, repository and whitespace checks passed. The installed
suite was left for the coordinator's 1.8.219 run.

Case 13.9 now follows the editor lifecycle contract in `ef480535b`. It
compares the full retained result with the baseline while the session reports
a retryable failure, and writes the original native refusal to
`native-failure.json`. After Start, it waits for **Retry search** and
requires a new busy-to-settled search that replaces the result and clears
the failure.

Self-review, syntax checks for both changed scripts, `git diff --check` and
`pwsh -NoProfile -File scripts/check-repo.ps1` passed.
`node --test scripts/integrated-suite/extension-suite.test.cjs` passed all
eight harness tests, including the stale-session regression. The verified
shell and default owner matched the desktop SID above. Installed execution
remains for the coordinator's run with the lifecycle fix.

### 6 December 2026 — VS Code lifecycle and bootstrap regressions

Dispatch `task_14015e2625c0` branched `prep/extension-lifecycle` from
`4f76d1b184790b8557ec397e47af09d9425394e7` (1.8.219). The worktree was clean
with no Orca terminals. The shell account, logged-in Explorer account and
token default owner all matched `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP tools were absent
from discovery. Local builds and tests used the checked Windows guard.
The installed AIRK and VS Code profile were outside this run.

- 12.3 uses bounded local status checks to observe an external Start and
  reconnect the existing window. The status probe cannot start the service.
- 12.5 offers fresh setup only after canonical discovery confirms absence.
  A corrupt digest, conflicting CLI discovery, unknown service status and
  pending setup keep recovery actions available. Activation makes zero
  installer-network calls.
- 13.9 exposes a retryable Explorer read interruption and retains prior
  results for the same project and scope. It keeps the exact CLI failure and
  its native retry flag for diagnostics. Native code and contracts were
  unchanged. The installed suite can assert `session.failure.retryable` and
  compare `session.result` to the prior result on interruption, then require
  a distinct, successful observation for the replacement query.

A focused `tsc` and `node --test --test-name-pattern` run reproduced six
failures on the 1.8.219 implementation. The focused follow-up passed all
eight selected tests. `npm test --prefix packages/vscode` passed in 25.678 s
with 1,136 passes and two opt-in native fixture cases skipped. Its output
SHA-256 is `52b3071fd2623de6a6cc9a801cddd5c8cc5c283236798558f33086459c89b889`.
`pwsh -NoProfile -File scripts/check-repo.ps1` passed in 52.539 s,
including generated TypeScript drift checks for I2, I3, Workbench packets and
Workbench reads. Its output SHA-256 is
`680a01f046eb71f765e3189d83605333e39b74b2353b511a239ecc7aa5553b03`.
Both logs are in `temp/extension-lifecycle-dispatch`.

The local extension batch reserved up to 1 GiB above a 179 GiB operating
floor. C: had 314,021,261,312 bytes available before npm and 313,216,180,224
after. The fixture and npm cache roots are confined to the dispatch folder.
The execution policy rejected recursive removal and left 107 audited files
totaling 1,651,523 bytes. C: then had 310,666,792,960 bytes available.
Security review and a rerun of the three identified cases on a disposable
installed candidate remain pending.

### 6 December 2026 — VS Code lifecycle security review follow-up

Dispatch `task_3b00dcfd3418` addressed the Copilot review of
`ef480535b24d005c454c4214eae3620796bccfc0`. A change to the full verified I4
identity now retires the session and fences pending one-shots before
reacquisition. Both version and status must name the canonical installation.
Only a typed loss of contact during a verified status probe can establish
stopped without a status document. Explorer keeps a completed search under
its original installation, scope and publication, marks it stale during
interruption and retry, and clears it on an owner change.

The Windows shell, Explorer and default owner verified as `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. A focused TypeScript compile
and Node run passed all ten selected tests, including a record digest
replacement with unchanged install ID and CLI image, omitted and mismatched
handshake identities, and stale Search retention and invalidation.

`npm test --prefix packages/vscode` passed in 20.843 s with 1,140 passes and
two opt-in native fixture cases skipped. Its output SHA-256 is
`d79daf509267be1995e09ce83aedfef85b0839a98058afac24f14c530946c8d2`.
`pwsh -NoProfile -File scripts/check-repo.ps1` passed in 20.896 s, including
I2, I3, Workbench packet and Workbench read contract drift checks. Its output
SHA-256 is `680a01f046eb71f765e3189d83605333e39b74b2353b511a239ecc7aa5553b03`.
Both logs are under `temp/extension-lifecycle-review-fixes`. The batch
reserved up to 1 GiB above a 179 GiB floor. C: had 303,862,771,712 bytes
available before npm and 303,840,608,256 bytes after. The remaining
dispatch-local fixture files total 270 bytes.

Copilot recheck and disposable VSIX verification remain pending. The
installed service and VS Code profile were outside this run.

### 6 December 2026 — Decision 77 installed-suite tooling

`prep/keep-data-suite` starts at `4c98340058f3cf2d6c7aae9deae117129bf31012`. The [runbook](../../scripts/integrated-suite/README.md#keep-data-removal-reinstall-and-copy-only-setup) covers section 9 and the 14 disposable fixture journeys across sections 9 and 15. The Windows shell, default owner and interactive Explorer matched `TYAI\tdotn` and SID `S-1-5-21-3678370870-3858642417-826968105-1002`. No AIRK MCP tool was available in the worker session. Source inspection used the checkout.

The focused command `pwsh -NoProfile -File scripts/integrated-suite/Test-KeepDataSuite.ps1` passed 27 checks in 362 ms excluding shell startup. The full `Invoke-KeepDataSuite.ps1 -Section 9,15 -DisplaceWorkingInstall -WhatIf` enumerated all 14 journeys in 9 ms in the verified shell. Python AST parsing, repository checks and `git diff --check` passed. C: had 292,799,057,920 bytes free during validation. The worker ran source checks and dry runs only. No installer, uninstaller, build or paid request ran, and the installed AIRK was not accessed.

Installed qualification remains open. The next action is to review and integrate the tooling with the decision 77 product branch, then use the runbook with the reviewed candidate artifacts, a working build already qualified for default keep, its original signed reinstall artifact and the registered uninstall DAT digest. Record the operator's actual free-space reservation and native receipts before claiming sections 9 or 15.

### 6 December 2026 — Decision 77 keep-data uninstall and adoption

Prepared on `prep/keep-data-adoption` from `4c9834005` for independent
security review. Windows uninstall keeps data by default and requires both
silent flags to purge. Native setup authenticates the settled keep-data
removal, original I4 image, root identities and current readable formats
before reusing the catalog and indexes. Portable adoption starts the
published candidate. Both cross-installation directions refuse a live
installation, and the previous purge, reinstall, in-place and predecessor
paths remain covered.

The shell, default owner and session Explorer verified as `TYAI\tdotn`,
SID `S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP tools were
unavailable in the worker session. The Windows Cargo owner used pinned
Rust 1.100.1, the warm `temp/health-inno-layout/target` and incremental
compilation. The batch reserved 64 GiB above a 175 GiB floor. C: had
303,796,015,104 bytes before Clippy and 295,051,554,816 after Nextest.
The exact commands, timing and ownership audits are in
`temp/keep-data-adoption` within the worker worktree.

- Warnings-denied Clippy passed across Core, Service, CLI and airkctl in
  114.763 seconds. Nextest passed 118 cases, with 1,865 filtered, in
  11.571 seconds, or 181.636 seconds including compilation. The real
  native setup-role journeys used disposable I4 authority and a seeded
  registry and index. They preserved catalog revision, index bytes and
  lexical search on all four adoption paths. The process and signing
  fixture seam modeled Windows startup and custody.
- The installer suite passed 51 tests. The five compiled inert wrapper
  journeys passed in 49.945 seconds, including all four silent flag
  combinations, recovery and reinstall after purge. ISCC 6.7.1 also
  compiled the unmodified product script with the inert legacy-layout
  payload. The wrapper receipt SHA-256 is
  `dc4808dd0d65c219b85740bd6f2ed0ca756c5b1e79432d4207ae771a96c845c8`.
- Both native Help content checks passed, with 206 filtered. The CLI
  reference and embedded Help followed the native emitters. The generated
  Admin assets reproduced byte for byte. Rust formatting, whitespace and
  repository checks passed for the final source and generated Help, with
  5,153 public files inspected.

Windows Setup adoption uses roots expressible by its existing data and cache
location choices. Portable setup can use the kept four locations with a
fresh archive folder. Installed execution of section 15, including the copied
munarium index and GUI path, remains for a signed disposable candidate after
security review. The workstation's installed service and real data roots
were outside the checks.

### 6 December 2026 — Decision 77 security review corrections

The coordinator ruled that a process running as the same user is outside
the adoption threat model. Setup uses owner-private custody, matching
receipts and native root identities to refuse cross-user data and accidental
copies. Both setup paths refused copied fixture indexes with no settled
receipt and with the original receipt bound to another root object.

Portable uninstall now fails its receipt when an owned payload deletion
encounters a Windows sharing error. The original removal remains unsettled
and both adoption paths refuse. The fixture released the locked executable
and resumed the exact removal to settlement with its indexes preserved.
Adoption also refused a settled Inno receipt whose program still contained
payload files after the uninstaller pair was gone.

Validation on `0d9c3b4c3` used `TYAI\tdotn` as the shell, default owner
and Explorer identity, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
The warm target was `temp/health-inno-layout/target` with incremental
compilation on. C: had 276,868,378,624 bytes free before Clippy and
271,945,682,944 after the focused rerun. The reservation was 24 GiB above a
175 GiB floor. Exact commands, timings and output ownership audits are in
`temp/keep-data-adoption-review`.

- Warnings-denied Clippy for Service and CLI passed in 44.181 seconds.
- The single full setup-role Nextest batch ran 106 cases in 13.114 seconds
  with 1,044 filtered, or 107.704 seconds including compilation and startup.
  It passed 105 cases, including sharing failure and exact removal retry.
  The copied-root test expected the portable diagnostic from Inno's earlier
  same-location refusal. After correcting the test assertion, the one-case
  selection passed in 2.254 seconds, with 1,149 filtered. Production inputs
  stayed unchanged between the runs.
- All 51 installer tests passed in 32.825 seconds. Five compiled inert
  Inno 6.7.1 journeys passed in 59.797 seconds. The wrapper receipt SHA-256
  is `0dac142e2f739f377f2d683e693d96b4a0f59d79893e7a22f4c8d23eaca0d986`.
  Formatting, whitespace and repository checks passed.

Copilot recheck and the signed disposable Section 15 run remain pending.

### 6 December 2026 — Workbench picker sign-in diagnosis

The AIRK 1.8.219 section 6A inventory reported sign-in unverified for
Copilot, Grok and Antigravity because the picker has account commands for
Claude and Codex only. Copilot was available with Full, Ask and read-only
modes. The 6A runner skipped it on the unverified account label. Grok and
Antigravity had no qualified Workbench mode. This patch makes the picker
report those qualification gaps and keeps login instructions tied to
explicit authentication refusals. Copilot's native executable and npm
launcher both reported 1.0.121 with a trailing period. The picker now
recognizes that banner as a numeric release.

The Windows shell, interactive Explorer and default owner verified as
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
The three native `--version` commands exited zero. Grok reported
1.0.100 (`a43f92cc35ed`) and Antigravity reported 1.5.21. AIRK MCP
was unavailable. The diagnosis used the local source and the retained 6A
receipt `20261206T131023.9522228Z-7ac148`.

`grok --no-auto-update models` exited zero in 962 ms and listed
Grok 4.7, while reporting that the normal Windows shell profile was
unauthenticated. The command rewrote existing `auth.json`, its lock,
three cache files and a log. All six files passed the same-user ownership
audit. The result applies to that shell. Orca and ACP authentication remain
unverified. The command is unsuitable as a read-only picker check. No
login command, agent turn or paid model call ran.

A Copilot account-only probe still needs validation on the installed CLI
before the 6A suite can treat its sign-in as verified. Grok still needs a
witnessed effective ACP edit policy, tool restrictions and permission
relay. Antigravity still needs Windows proof of native tool restrictions,
child limits and the Ask relay. Retain the bounded process-lifetime checks
when qualifying either adapter.

Windows self-review and scoped validation completed on `prep/agent-signin`
from `c1b2e21cebe76c426c0ed778700b464a865c46bc`. `cargo fmt --all -- --check`
passed in 14.198 s. `pwsh -NoProfile -File scripts/check-repo.ps1` passed in
53.658 s. The diff and repository checks include AGENTS.md and CLAUDE.md
equality.

Cargo used Windows MSVC Rust 1.100.1, the dedicated `wb-agent-signin/target`
directory and `CARGO_INCREMENTAL=1`. The scoped commands were

```powershell
cargo clippy --locked --all-targets --timings --offline -p airkctl --no-default-features -- -D warnings
cargo nextest run --profile ci -p airkctl --lib --no-default-features --locked --offline --timings -E 'test(workbench_picker) | test(workbench_acp_keeps_login_guidance_for_explicit_authentication_refusal) | test(vendor_unqualified_modes_refuse_before_launch) | test(copilot_rechecks_permissions_and_model_after_mode_configuration)'
```

Clippy passed in 68.108 s. Nextest passed all 10 selected tests in 96.289 s,
with 391 filtered out. Run ID `e1eacd5a-94de-49ed-ae03-7b02132b9ebb`.
The logs are in `temp/agent-signin`. The Clippy and Nextest timings in
`target/cargo-timings` are `cargo-timing-20261206T133552890Z-67b6cb845c23f42b.html`
and `cargo-timing-20261206T133703400Z-67b6cb845c23f42b.html`, respectively.

C: had 267,454,791,680 bytes free before Clippy and 259,570,417,664 after
the batch. The worker reserved 12 GiB with 24 GiB of headroom for concurrent
writers above a 179 GiB floor. The worker audited 2,880 output entries and
one recently changed Cargo cache entry. The child temporary directory was
empty and compilation descendants had exited. The dedicated 2,276,497,332-byte
target is retained as the warm target for this worktree. The next step is
coordinator review of the signed-off patch.

## 6 December 2026 — section 6A installed diagnostic scope

The dispatched suite starts from 6aaf18bcd in the clean Windows checkout
C:/Users/tdotn/orca/workspaces/airk/wb-agent-turns. The checked shell and
installed service run as TYAI\tdotn (SID and default shell owner
S-1-5-21-3678370870-3858642417-826968105-1002). The AIRK MCP connector was
unavailable to the worker, so installed CLI reads supply the observations.

The authorized diagnostic uses the five discovered adapter entries and
sends only to adapters AIRK verifies as signed in. It allows one payout
turn, one read-only edit request and one stopped turn per eligible agent.
The payout turn also supplies trail reload and renderer checks. The
child-limit case adds one turn only when the adapter advertises child
support. The munarium edit is blocked by the checked Windows parent ACL.
The web case depends on the private Edge helper. No paid API route or
extra metered budget is authorized for this diagnostic. Claude requests
Haiku via a process-local model selection. Unreported usage remains
unavailable.

The diagnostic reserves 256 MiB on C: for the invented three-file index,
console captures and receipts. The last free-space observation before
preparation was 291,513,417,728 bytes on C:. Cargo is unused. The run
retains private observations under temp/integrated-suite/agents and
retires the owned fixture index through the catalog.

The first setup attempt reached native publication of three fixture files.
The harness then read request_digest from the draft instead of the review
envelope and stopped before launching a console. The corrected comparison
matches the applied receipt to the reviewed request and outer digest.
The original index-set removal was accepted. The installed native retire
operation returned invalid_registry_request. The runner is retaining its
small private fixture and the operation receipts. The corrected run
reserves 512 MiB on C: based on the 286,457,856-byte observed whole-volume
change during the first setup, with 279,747,862,528 bytes free before the
next run. Both eligible adapters still have their original turn allowance.

The first console batch opened the published private fixture under both
verified subscriptions. Its startup assertion incorrectly expected a
write-folder label in a read-only console, so it reached no Send. The
corrected startup probe opened the installed read-only console and captured
matching Win32 and ConPTY text, a PNG and its isolated process roster
without sending a turn. The five focused controls passed again. The next
batch uses the same turn allowance and the documented native reviewed
retirement path.


## 6 December 2026 — section 6A installed console results

The corrected runner made six confirmed turns on the installed 1.8.219
pair. Claude and Codex each completed a payout turn and a read-only edit
request, then cancelled an active turn through Workbench. Each Stop recorded
terminal cancellation and a command exit. The process observer saw one
selected adapter per turn and zero surviving turn descendants. The service
instance stayed 4d79ce7262074e228a5e6c4a36968050. The installed client
SHA-256 was
16ce90eafcaf4705faf372bc9fccffe8f3486e601bd557caa39b39086a4b0e68.
The six turns supplied no model or usage fields to the harness.

| Agent | 6A.1 payout | 6A.2 trail | 6A.3 read-only / edit | 6A.4 Stop | 6A.5 children | 6A.6 rendering | 6A.7 web |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Claude | Pass | Product failure | Pass / blocked | Pass | Skipped | Product failure | Pending |
| Codex | Product failure | Product failure | Pass / blocked | Pass | Skipped | Product failure | Pending |
| Copilot | Skipped | Skipped | Skipped | Skipped | Skipped | Skipped | Skipped |
| Grok | Skipped | Skipped | Skipped | Skipped | Skipped | Skipped | Skipped |
| Antigravity | Skipped | Skipped | Skipped | Skipped | Skipped | Skipped | Skipped |

AIRK reported Copilot, Grok and Antigravity sign-in as unverified. The
clients document retains the exact strings. AIRK advertised no child
support for either verified adapter. The canonical trails reopened with
launch, answer and exit events. Both lacked the expected recorded AIRK
tool calls and evidence. All four reload viewports opened the Trail view,
which showed an empty current session and omitted the prior answer,
citation and final status. The live 120-column settled frames are also
retained. Codex's read-only payout turn created a literal %SystemDrive%
Windows cache subtree inside the fictional fixture. Its tree SHA-256
changed from 240c7b6f41b1f623827ed14fe1284052450f6a551dcaf379a276fe528ca0e076
to 7ef62a57d664c7707ec166da984e448e65215399e8b79ddf860ed63dce91ae5b.
The authored fixture files were unchanged.

The checked Windows procedure refused the real munarium edit because the
authorized SID lacks the required inherited full-control grant at that
path. Munarium HEAD, status and complete staged and unstaged diffs match
the recorded baseline. Browser sign-in and evidence modules were still
outside the integration branch. Section 6A therefore did not qualify
the 1.9 gate.

Private receipts are under temp/integrated-suite/agents/20261206T131023.9522228Z-7ac148.
The summary.json SHA-256 is
6e861f580eb8b87de13e63d449d5a97020f333955f6e05d9817476ea453154b5.
The corrected run had no case-level harness failure. Its final output
audit raced the native fixture's physical cleanup. The original audit
remains in the receipt directory. A post-settlement audit checked all
472 remaining entries and found the expected owner and parent policy.
The reviewed native retirement route removed all three fixture
registrations, including the two from attempts that sent no turns.
The final source handles index data that disappears during an already
verified retirement. The focused tests and dry run passed after the
harness corrections.

The follow-up harness change blocks the real edit case for an adapter that
changed the disposable fixture while read-only. A focused test verifies
the refusal before any native catalog call or agent launch.


## 6 December 2026 — section 6A edit and Trail follow-up

The coordinator directed the edit-permitting turn to the disposable payout
fixture after the checked human grant refusal on munarium. The harness
records that policy blocker and reads the same munarium Git baseline and
post-run status and full diffs. No process receives munarium as its edit
root. The Trail check records the typed console Trail response, including
its status and event count, for both widths and themes.

The focused installed run selects 6A.6 and 6A.3-edit for the five inventory
entries. It allows one payout and one fictional edit turn per verified
subscription, with no paid API route or extra metered budget. Claude
requests Haiku. Observed free space on C: was 276,781,412,352 bytes. The
run reserves 512 MiB for the isolated fixture, existing driver and private
evidence. No Cargo build is in scope.


The coordinator directed the runner to admit every available adapter,
including Copilot with its unverified picker label. It retains the native
label and skips an admitted client only after a typed authentication
refusal. Grok and Antigravity remain unavailable with the native reasons.
The focused Copilot run selects the console cases and allows up to four
short subscription turns without an API key or extra paid budget. For
the edit variant the harness selects Ask before editing and grants Allow
once only for the confirmed parent request to edit the exact payout
module in its fixture, when AIRK offers that scoped choice.


The Claude and Codex run used the installed 1.8.219 service and
Invoke-AgentTurnSuite.ps1 -Case 6A.6,6A.3-edit. Its private receipts are in
temp/integrated-suite/agents/20261206T132637.8947019Z-5050ff. Claude made
the exact fixture edit and the runner restored the original tree. AIRK
recorded no edit event, so the case failed. Codex left the payout file
unchanged and reported no edit event. The four Trail variants per agent
painted the view and returned no_session with zero events. All eight
variants were product failures. The output ownership audit passed and
the fixture index retired.

The installed Copilot run used Invoke-AgentTurnSuite.ps1 -Agent copilot.
Its private receipts are in
temp/integrated-suite/agents/20261206T133222.1539534Z-f5da39. The inventory
reported available with the exact label "Sign-in unverified. Ask before
editing". Workbench confirmed four Copilot sends. Each launched one
observed Copilot process and recorded exit code 1 and a failed terminal
state. No typed authentication refusal was exposed. Cases 6A.1, 6A.2,
6A.3 and 6A.4 therefore report product failures. Copilot offered no
verified child support, so 6A.5 was skipped. Its four painted 6A.6 Trail
views each returned no_session with zero events. The Ask before editing
turn produced no approval prompt or fixture edit. Each restored fixture hash matched its pre-edit
snapshot. Munarium HEAD, status and full diffs matched both run baselines.

Copilot's output ownership audit passed. The native fixture retirement
review initially returned registry_response_unknown_retry_with_key.
Reconciliation reused the exact original read-only review key, applied
the verified retirement once and confirmed the fixture index absent.
The initial nonpassing run summary and reconciliation receipts remain
available. The nine focused controls, Copilot dry run, repository and
whitespace checks passed. The installed checks leave section 6A
unqualified for 1.9.

## 6 December 2026 — installed Admin and Workbench browser suite

`prep/browser-suite` started at `976ab6485`. One run selected all 19 cases against installed AIRK 1.8.219 and munarium. Focused runs followed on corrected harness code. Six cases passed in installed runs, and the captured 5.1 responses matched on re-comparison. The 1.9 gate remains unsatisfied.

The interactive Windows account, token and default owner were `TYAI\tdotn` with SID `S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP navigation tools were unavailable in this session. The installed CLI SHA-256 was `16ce90eafcaf4705faf372bc9fccffe8f3486e601bd557caa39b39086a4b0e68`. The verified service-image SHA-256 was `d58810ebf3e4b4898f9393db4bcc619db3fe1f6133b7d50d2d56f1e6b82250b4`. The run used the existing installation, with no installer input. The debug sign-in client SHA-256 was `6ef485f6aa539c688626605aa17f88017f448ae0d116d7d288edce656751aed7` on the full run and `2544f07dd19dd491de48ccf1b47d5f73090ced530d23926e34e5fb86289d4308` on the focused runs.

C: had 279,936,757,760 bytes free at full-run launch and 276,817,829,888 bytes free after the focused runs. The batch reserved 6 GiB against a 20 GiB operating reserve. The build target reached about 3.0 GB. Admin recovery verified retirement of `idx_183608edc5e71fabb111c5394a36a091` and removed the test index set. Execution review rejected removal of the retained scratch from the failed fixture runs. The installed service was healthy at the end, with instance `4d79ce7262074e228a5e6c4a36968050`. A receipt scan found zero sign-in URL references. The suite sent no turns and made no paid model calls.

| Case | Full run | Follow-up evidence | Qualification finding |
| --- | --- | --- | --- |
| 5.1 | UNRESOLVED / 16.54 s | Recompared / 9.30 s | Full Admin page capture completed. Retained CLI and I3 health matched after verifying uptime. Storage inventories matched. The installed run preceded the health normalizer correction. |
| 5.2 | UNRESOLVED / 16.44 s | Pass / 10.14 s | Munarium and the second index appeared. Cancelling the setup review preserved the catalog. |
| 5.3 | UNRESOLVED / 12.34 s | Partial / 12.71 s | The installed service created and searched the fixture. Admin recovery retired it and removed its empty index set. The final duplicate and occupied-storage probes await installed validation. |
| 5.4 | UNRESOLVED / 12.70 s | Unresolved / 15.05 s | I3 returned a search response. The project Search view remained busy at the result observation deadline. |
| 5.5 | PASS / 6.06 s | Pass / 6.06 s | The scoring page matched the installed CLI. Switching and restoring scoring completed. |
| 5.6 | FAIL / 2.37 s | Pass / 3.01 s | Two bundled Help searches returned guides in a service-only session. |
| 5.7 | FAIL / 3.66 s | Product failure / 3.66 s | The Admin Agents page omitted an installed CLI reported by the Workbench inventory. |
| 5.8 | FAIL / 6.11 s | Product failure / 6.11 s | The Admin Stop POST lost its connection and the original outcome remained unresolved. Native Start succeeded and health confirmed a new service instance. |
| 5.9 | FAIL / 63.79 s | Pass / 63.83 s | Unsigned, reused and expired entry attempts returned the locked page. The expected 401 navigation denials were retained. |
| 5.10 | FAIL / 2.95 s | Product parity failure / 7.32 s | All three transports replied. I3 differed in read scope and membership fields. MCP omitted scoring metadata present in the CLI envelope. |
| 6.1 | FAIL / 84.81 s | Product parity failure / 36.50 s | Win32 and ConPTY produced frames and PNGs at both widths and themes. Both reads returned 16 hits, with different citation end lines. |
| 6.2 | HARNESS_FAIL / 1.68 s | Unresolved / 14.01 s | The Workbench search result observation expired after explicitly selecting the index. |
| 6.3 | HARNESS_FAIL / 1.65 s | Unresolved / 13.21 s | The browser search did not settle in time to open the citation. |
| 6.4 | HARNESS_FAIL / 1.64 s | Blocked / 3.57 s | The native disposition contract supports saving and reopening a note but has no targeted cleanup. The case stopped before saving. |
| 6.5 | HARNESS_FAIL / 1.63 s | Harness blocked / 2.86 s | The test client could not obtain a Workbench helper sign-in entry with an explicit munarium project. |
| 6.6 | HARNESS_FAIL / 1.64 s | Product scope failure / 5.50 s | The folder CLI resolved munarium. The Workbench project had an empty default-index selection. |
| 6.7 | FAIL / 0.46 s | Pass / 1.21 s | The installed CLI reported adapters and sign-in status. The before/after process snapshots showed no new agent. |
| 6.8 | HARNESS_FAIL / 1.68 s | Harness blocked / 1.68 s | The full run stopped at Workbench helper sign-in before reaching the service interruption. This case still needs an installed restart check. |
| 6.9 | HARNESS_FAIL / 1.87 s | Pass / 4.30 s | Search, notes and compose passed the two-viewport, two-theme layout checks. |

Private receipts are under `temp/integrated-suite/browser-<run>/`. Each directory contains its own `summary.md`, `summary.json`, per-case receipt and output audit.

- `20261206T130043.3513581Z` at `05156f75f`, 19 selected cases.
- `20261206T130904.5998383Z` at `e1423864d`, 10 selected cases and retained scratch.
- `20261206T131236.2947449Z` at `f942414fc`, 1 selected case and retained scratch.
- `20261206T131426.1434990Z` at `d708ebe9c`, 1 selected case.
- `20261206T131617.3329183Z` at `d708ebe9c`, 12 selected cases.
- `20261206T132048.4321816Z` at `fa35b1ff1`, 8 selected cases.
- `20261206T132428.5687343Z` at `2e7c7da9b`, 2 selected cases.

The full run used `./scripts/integrated-suite/Invoke-BrowserSuite.ps1 -SignInAirk $debugClient -Python $consolePython`. Focused runs used the case selectors recorded in each `inputs.json`. Fixture recovery selected `-Case '5.3' -RecoverFixtureRun $priorRun`.

Five focused Node tests, the full and selected `-WhatIf` runs, repository checks and Git whitespace checks passed. Scoped Windows Rust validation used the pinned toolchain, offline Cargo, incremental enabled and the isolated `temp/browser-suite-build/target`.

- `cargo clippy --locked --offline --timings --target-dir temp/browser-suite-build/target -p airkctl --features test-support --bin airk -- -D warnings`.
- `cargo build --locked --offline --timings --target-dir temp/browser-suite-build/target -p airkctl --features test-support --bin airk`.
- `cargo nextest run --profile ci --locked --offline --timings --target-dir temp/browser-suite-build/target -p airkctl --lib --features test-support -E 'test(admin::tests)'`.

The initial Clippy run took 54.11 s, debug build 71 s and Nextest build 35.05 s. Nextest passed all three selected Admin tests with 400 filtered. After the explicit-project flag change, Clippy and build took 0.48 s and 3.34 s. Cargo HTML timing receipts remain under the named target.

Admin UI owns the roster and stop-outcome failures. Native read owners must reconcile the complete parity fields and the console citation ranges. The Workbench owner must settle the default scope, helper admission and supported note cleanup before the missing journeys can qualify. Copilot security review of the debug sign-in hook remains pending. [Browser suite runbook](../../scripts/integrated-suite/README.md)

## 6 December 2026 — explicit Workbench helper entry and note fixture follow-up

The verified Windows session ran as TYAI\tdotn with effective, default-owner and Explorer SID `S-1-5-21-3678370870-3858642417-826968105-1002`. The follow-up started at `55bdbc3e2` on `prep/browser-suite`. The debug client originally reached Workbench's installed-image check and exited with class 4. It now takes the verified installed service state directory through the existing explicit-runtime option, registers for the selected catalog project and returns the normal one-time link through its private pipe. Cases 6.5 and 6.8 exercise that shared path and check the registered helper's capabilities from private Edge.

The debug hook changes are in `54ccd7f57`, with `8ea6aa2d4` and `794462237` retained as separate commits. The browser harness wiring is in `df0f4ff4b`, and the role guide locator correction is in `289d54ce9`. On installed 1.8.219, focused case 6.5 redeemed an explicit munarium compose entry and received project helper capabilities. After the locator correction it reached the indexed search, where the result observation expired. Case 6.8 uses the same verified entry and still needs its service-interruption journey. No full suite or service restart ran in this follow-up.

`node --test scripts/integrated-suite/browser-suite.test.mjs` passed six tests and the selected dry run reported only 6.5 and 6.8. The debug client rejected a relative state path before admission, and the installed client rejected the test flag. Scoped Clippy and build passed for `airkctl` with `test-support`, Windows incremental enabled, offline and locked in `temp/browser-suite-build/target`. Their timing reports are `cargo-timing-20261206T133535606Z-cfc18fbfdce61cc4.html` and `cargo-timing-20261206T133536487Z-cfc18fbfdce61cc4.html`. The verified debug image SHA-256 is `e622efc3efd8a542584d4cffcf2a98e029362c3c4345ca8ce12e6ce8d040299a`.

Focused receipts are in `temp/integrated-suite/browser-20261206T133723.2643379Z/` and `temp/integrated-suite/browser-20261206T134022.3447827Z/`. Both private browser profiles cleared. The second run ended with 257,205,489,664 bytes free on C:, against 269,807,767,552 bytes observed before the incremental build. Service instance `4d79ce7262074e228a5e6c4a36968050` remained healthy.

Case 6.4 now shares the disposable 5.3 index when both are selected and uses that lifecycle when selected alone. The coordinator approved retaining synthetic review note and citation rows in the installation-level `workbench-records/records.sqlite3` after retirement. The runner labels the note, reviewer and cited source with `AIRK integrated suite test note` and records each saved `wb_record` ID and index in the case receipt. Retirement withdraws catalog scope and the runner removes the generated fixture set. [Workbench store](../../crates/airk-store/src/service/workbench_records/database.rs) · [Disposition admission](../../crates/airk-service/src/workbench_records/CONTRACT.md#project-disposition-admission-decisions-57-and-58)

Copilot's P2 release-exclusion regression passed against the Windows installer profile with `CARGO_INCREMENTAL=0` using `cargo test --profile release-local --no-default-features --locked --offline --timings --target-dir temp/browser-suite-build/target -p airkctl --test browser_entry_release -- --exact release_client_excludes_browser_fixture_entry`. Cargo took 3m 38s and the one selected test took 1.00 s with none filtered. The test verified rejection of the option and absence of the option and debug-hook markers in the release image. The timing receipt is `cargo-timing-20261206T134721422Z-cfc18fbfdce61cc4.html`, and the audited executable SHA-256 is `e5cdcb6a9239cccbe9d9ed0d2e2b109be2df4c708ff10f305f80bc6b25c230fb`.

A focused 6.4 run against installed 1.8.219 saved the note and citation, reopened both after reload and again in a fresh private browser context, then retired `idx_142ea6b005e1b6af55064ba9fc93d21e` and removed its generated set. A read-only database lookup after retirement found exactly two `wb_record` rows. The `review_note` row was `cc643f2f718f4735bfa0885cf4749db1`, and the `selected_evidence` row was `f51bd9f161c448d7981ea65f478f0f90`, matching the save receipt. Workbench did not list the earlier search, so the full case was `BLOCKED` at 35.206 s. The case evidence is in `temp/integrated-suite/browser-20261206T140131.4897397Z/6.4/`. The Windows wrapper failed its output audit on a disappeared scratch parent after the browser had stopped. It retained that run's private scratch. The wrapper now checks that the browser has stopped before auditing files that remain on disk. Focused 5.1 passed at 10.226 s in `temp/integrated-suite/browser-20261206T140553.1468485Z/`. Its final Windows audit verified 460 entries and removal of both scratch directories with 221,823,369,216 bytes free on C:.

An earlier Admin form asynchronously replaced the explicit fixture data path with its installed default. The guard now waits for the default lookup and checks the submitted selection and native draft against the requested paths before Apply. Focused 5.3 recovery passed at 14.144 s and verified retirement of that exact earlier fixture and removal of its set in `temp/integrated-suite/browser-20261206T135845.5450706Z/5.3/`. Automatic approval review rejected recursive deletion of the earlier retained scratch and retired data directory. The retired service data directory held six files totaling 254 bytes. The active catalog no longer exposes either fixture. No agent turn, paid call, full suite rerun or service restart was performed.

### 6 December 2026 — Browser Admin installed clients and Stop recovery

Dispatch `task_bf89caff4621` diagnosed browser cases 5.7 and 5.8 against the saved
1.8.219 receipts. The child worktree `wb-admin-fixes` started at
`c1b2e21cebe76c426c0ed778700b464a865c46bc` on `prep/admin-ui-fixes`. The shell,
interactive Explorer and token default owner matched `TYAI\tdotn` and SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. The work used local source and
saved receipts because AIRK MCP was unavailable. The installed service stayed
outside the run. The check budget used zero paid model calls.

The Agents page lacked a client inventory read. The CLI picker and authenticated
I3 management read now use the same adapter roster and executable discovery,
including the standalone Codex location observed in the receipt. Browser Admin
shows installed executables and gives the native command for checking account
and edit modes. Stop previously stayed unresolved after the request
connection dropped. Its original result now stays visible alongside authenticated
health observations. A new incarnation at the same address replaces the old
management lifetime, with the lost Stop outcome still unknown.

- The two new Edge regressions passed in the focused and full Admin runs. The
  serialized `npm test` run finished in 110.03 s with 282 passes, two failures and
  two opt-in skips. The lifecycle test stub lacked the new adoption export.
  The fixture correction passed all five targeted lifecycle tests. The project
  bookmark deadline failed only in the full batch. The unchanged case passed
  isolated on the baseline and on this branch.
- The serialized shared UI run took 50.54 s and recorded 248 passes, three
  missing-editor-output failures and one opt-in skip. `npm run compile --prefix
  packages/vscode` supplied the missing bundles in 19.22 s and emitted the
  scoped CSS `@import` warning. All four focused follow-up cases passed in 6.89 s.
  The two suites and follow-ups left zero active members across 35 audited Edge
  jobs and zero owned browser profiles.
- Scoped Clippy passed in 158.70 s and Nextest passed 18 selected tests with
  1,054 filtered in 208.01 s on MSVC. Both ran offline with toolchain 1.100.1,
  incremental compilation and `--timings`, in `temp/admin-fixes-target`. The
  validation receipt records their exact scopes and commands.
- TypeScript and the sealed Admin asset check passed. The bundle SHA-256 is
  `ff8d5d73f159d999696b3f4feda76b9ed16f6515a298debfe9cb56da242158c7`. Rust
  format, whitespace, repository and generated contract checks passed.

The C: reservation was 15 GiB above a 20 GiB floor. Free space was
255,354,986,496 bytes at native launch and 233,592,160,256 bytes at the ledger
check. Automatic execution review blocked recursive deletion of this worker's
verified target. Its 8,010,436,443 bytes and original Cargo timing reports
remain under the worktree's ignored `temp`. Security review of the new
authenticated inventory route, Windows locator and browser lifetime behavior
and rerunning 5.7 and 5.8 on the next installed candidate remain pending.

| Worktree receipt under `temp` | SHA-256 |
| --- | --- |
| `admin-edge.txt` | `f3ed9d5f387092518100424a94300b622a3edcc354c7be5056e2c6dbc2e3c694` |
| `admin-bookmark-baseline.txt` | `e89a8d17f89de05a66874cf6a8d90ae1e95286ef7236cc1768422e2111879beb` |
| `admin-regression-followup.txt` | `404df057daeed0886e5a6b3988b4174d1f14792c55087ffe15e559b1e874c1db` |
| `shared-ui-edge.txt` | `b3c89d5dc29df05718f6e2472249cdc3f346d95494c17b6de221c6915a4909e1` |
| `shared-ui-editor-build.txt` | `1e33ad7d4cb8c55f52ab14dd397cd01921b3ef3ec2a1dc5db46bd417ba702b99` |
| `shared-ui-edge-followup.txt` | `c38028b5f25e87013a688888dfa4bb46f0c891d1182083237f8ae2301c6ea2cb` |
| `native-validation.txt` | `08c2bd9619bbdf4aee8d1c6c3e930f0f7c110e03d2a2ced7c58e3cbe3885d192` |
| `admin-assets.txt` | `93fee536a22b38da79a60a638443819dd28cfbd9a6c45da4355c8ae3b28ed00d` |
| `edge-job-verification.txt` | `c03ffddb34f1b2b7380bfde13469f3ba3bfb71f204b08dfba719a685651432cb` |
| `repository-validation.txt` | `01a713456f26e2c62084927a7c397d6da0e5193a2d4c0c06a87942aebd6af8e9` |

### 6 December 2026 — Admin recovery security review follow-up

Dispatch `task_801b26a08479` applies the Copilot P1 decision to reviewed commit
`fe8d07e149aa91a6a8492caed5e59826dd4db99c` on `prep/admin-ui-fixes`. The browser
retains an unknown Stop result and can observe its original service at the
same address. When Start brings up a different instance, authenticated health
now ends the old page session and prompts for a fresh `airk open` sign-in.
A health 401 also ends the page session. Browser cases witnessed the same
cookie on the final health call and the session transition from the original
instance to null. They verified that the old page issued neither a resource
read for the replacement nor a replay of the original Stop.
The reviewed `http-1` token and cookie design remains in its native owner.

The checked Windows shell, Explorer and default owner matched `TYAI\tdotn`
and SID `S-1-5-21-3678370870-3858642417-826968105-1002`. Node was 24.21.0 and
Edge was 158.0.4370.45. The work used checkout builds and disposable loopback
fixtures. Installed AIRK and paid calls were outside this run.

- The focused Admin lifecycle run passed 8 of 8. The first serialized
  `npm test` run selected 291 tests and finished in 103.94 s with 288 passes,
  one failure and two opt-in skips. The direct-project bookmark case passed.
  The Evidence test hit a DevTools deadline after it opened the index and
  root without waiting for the watch observation. Its receipt showed a pending
  watch result and no file-list request at the deadline. The fixture now waits for the expected
  watch refusal or acceptance before opening the root, and logs the stage and
  recent local request types if the tree stalls. Assertions and deadlines
  retain their original expectations. The Evidence-only diagnostic passed.
- The corrected full serialized `npm test` run selected 291 tests and finished
  in 88.19 s with 289 passes, zero failures and two opt-in skips. The
  direct-project bookmark case passed in the full run again.
- After `npm run compile --prefix packages/vscode`, the full serialized
  shared UI run selected 253 tests and finished in 56.20 s with 252 passes,
  zero failures and one opt-in skip. The editor compile emitted the existing
  scoped CSS `@import` warning. The tests and diagnostic runs drained all 60
  audited Edge jobs and removed their owned profiles.
- Admin TypeScript and sealed asset checks passed with bundle SHA-256
  `ef09868b404f7588976909837d0ba556edf8214a9f08a1c815026a25b0e2ae9f`.
  The receipts are under `temp/admin-security-review`.

C: had 200,111,505,408 bytes free at admission and 193,055,793,152 bytes at the
ledger check. The batch reserved 1 GiB above a 20 GiB operating floor.
Independent re-review and installed validation remain pending.

| Worktree receipt | SHA-256 |
| --- | --- |
| `assets.txt` | `8768985984109f481298337ce5a9a0fea39be9cc2fe3f092672d02d6758f5cc6` |
| `admin-assets.json` | `474660ce6746261d40e34613dd07fde0ce04c9c587733546f5fdd9b9d8be5f43` |
| `editor-compile.txt` | `713d1745c7d924941c7e943a618423925ac7618d2c1b902882a2b9de489036eb` |
| `admin-focused.txt` | `318bb487342a4b325b451b4918888eb96d8b1ecdc3a49ba5c02e56d230adef2b` |
| `admin-edge.txt` | `b053d573abbde836983c2956e4acc1c556ccf10cb3fa475f425724f69138836c` |
| `evidence-fixture-focused.txt` | `6be17e84e59914e94c3e7136bc254e1743c2966df813904def932a6f40338dd5` |
| `admin-edge-corrected.txt` | `19ce7d68cf50289d9a512d26d9b2e32e5a6dd001123a0bb94e7f092772836aaf` |
| `shared-ui-edge.txt` | `e9432a928b5964c99061d8dba30b1f25d5cf23661e4cb6e45485709e27e1820c` |
| `edge-job-verification.txt` | `8536792b68d384964db7c04bf10df1a7cff65cb6392bf3c5064a6ddaaa96c3b3` |

### 6 December 2026 — Read parity for full code results and console citations

`prep/read-parity` starts at `c1b2e21cebe76c426c0ed778700b464a865c46bc`. The 5.10 receipts showed that CLI and MCP used an open index-set read while I3 used an explicit project and index grant. I3 retained its native membership and Admin authority. The coordinator routed open membership and the equivalent-input fixture to the scope seat.

An explicit full open `find_code` read now uses the same local scoring presentation for CLI and MCP. The loopback adapter carries the original deadline, cancellation and delivery context to the service. The 6.1 receipts showed a single affected citation in `server/tools/check_matrix_contract.py`. The CLI's 8,192-byte request clipped the indexed passage at line 25. The console's 16,384-byte default returned it through line 30. The console now sends 8,192 bytes on the first request and continuations. The console regression checks the requested budget and compares its entire JSON result against the I1 fixture.

The Windows token, default owner and interactive Explorer matched `TYAI\tdotn` and SID `S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP navigation was unavailable. Validation used private fixture inputs and made zero paid calls. The Windows Cargo `$target` was `temp/read-parity-target`, with Rust 1.100.1, Nextest 0.9.148, incremental compilation on and three compiler jobs. The batch reserved 12 GiB above a 192 GiB free-space floor. C: had 257,144,307,712 bytes free at Clippy launch and 234,624,921,600 at console completion. The warm target retained 11,042,448,235 bytes. The final audit checked 16,962 target, scratch and receipt entries. Logs are under `temp/read-parity-receipts/` and Cargo timing reports remain under the target's `cargo-timings/` directory.

- `cargo clippy --locked --offline --timings --target-dir $target --no-default-features -p airk-cli -p airkctl -p airk-https -p airk-service --lib --test combined_reads --features airk-cli/test-i4-fixture -- -D warnings` passed in 197.215 s. The comparator's Admin fingerprint normalization and the console assertion's stdout borrow were finalized after this run. Production Rust inputs stayed the same.
- `cargo nextest run --profile ci --locked --offline --timings --target-dir $target --no-default-features -p airk-cli -p airk-https --lib --test combined_reads --features airk-cli/test-i4-fixture --test-threads 1 -E 'test(full_find_code_preserves_scoring_and_results_through_cli_i3_and_mcp) | test(workbench_search_scoring_fallback_keeps_the_browser_project_scope) | test(http_backend::open::tests)'` selected six tests in 305.652 s. Four HTTP backend tests passed, two combined reads stopped before service launch and 270 tests were filtered. The fixture rejected the inherited Windows Temp grants to other principals. The fixture input client SHA-256 was `e622efc3efd8a542584d4cffcf2a98e029362c3c4345ca8ce12e6ce8d040299a`.
- `cargo nextest run --profile ci --locked --offline --timings --target-dir $target --no-default-features -p airkctl --lib --features test-support,test-i4-fixture -E 'test(cli::workbench::chat::live::tests::passages::) | test(workbench_search_scoring_guidance_keeps_stdout_json)'` passed all 19 selected tests in 115.109 s, with 384 filtered. It used the checked worktree scratch directory. Formatting, repository and whitespace checks passed.

Security review is pending. Full CLI, I3 and MCP runtime comparison remains open because the one authorized native batch stopped at fixture admission. The fixture supports a same-owner `wb-read-parity-source-scratch` sibling as the temporary and private census parent for a separately authorized rerun. Installed 1.8.219 remained outside this validation.

The follow-up I4 run used the checked `wb-read-parity-source-scratch` sibling for `TEMP`, `TMP` and `AIRK_PRIVATE_CENSUS_BASE`. The worktree's `temp/` passed the CONTRIBUTING parent check. The I4 path policy requires native Windows Temp or the checkout's `-source-scratch` sibling and forbids scratch inside a checkout. The sibling passed the human owner and foreign mutation checks throughout its ancestry. No ACL changes were made.

`cargo nextest run --profile ci --locked --offline --timings --target-dir $target --no-default-features -p airk-cli --test combined_reads --features test-i4-fixture --test-threads 1 -E 'test(=surface_closure::full_find_code_preserves_scoring_and_results_through_cli_i3_and_mcp) | test(=surface_closure::workbench_search_scoring_fallback_keeps_the_browser_project_scope)'` ran on `ed3257daf4d881ae5b29eaa0b411fae807b41522`. Nextest `59c7f0a6-bfba-470d-9d94-cf3fa5d55374` selected two tests, with one pass, one failure and 99 filtered. The authorized rerun took 157.027 s. The I3 browser scoring check passed. The CLI/I3/MCP case observed scoring metadata on all three routes and passed the full CLI/MCP envelope comparison with scoring enabled. A later assertion treated the two settings digests from the deliberate scoring toggle as equivalent. `native-checked-scratch.log` records the exact difference. The output audit checked 19,864 entries. C: had 232,460,083,200 bytes free at launch and 226,835,910,656 at completion.

The comparator now checks both settings digests against the owner settings read before comparing the rest of the bodies. CLI and MCP envelopes still compare in full when the settings match. The single I4 rerun preceded this test-only correction.

#### Copilot review follow-up

The branch was rebased onto `4a2025839cd4189e09fbd28d23d4d317afa5687c`. The console contract merged with the upstream changes and the ledger retained both entries. The review replaces the circular console assertion with a private I4 index of 16 multiline passages, the regular CLI and a real Win32 Workbench console. The regression checks each citation against the seeded source and compares the complete normalized bodies, including truncation and continuation fields. The full I3 body compares with an independent framed W4 read of the same selection. The HTTP backend cancellation case observes the original request identity and deadline, then cancels the admitted service read through the original token.

The scoped warnings-denied Clippy check passed in 52.752 s with `-p airk-cli -p airk-https --lib --test combined_reads --features airk-cli/test-i4-fixture`. Nextest `aebb154f-2b7a-4f2c-85e6-73198dee59cc` on those packages ran both I4 scoring cases and all five HTTP backend cases successfully. The eighth case stopped in the hidden Win32 driver before comparison, with 270 tests filtered. The driver now follows the existing project's Win32 input path and surfaces its child traceback. Nextest `29e7f091-8c41-4256-a1c2-c2aba5ea3362` ran only `combined_reads::ui_review::console_and_cli_share_clipped_citation_ranges`. It passed in 80.822 s including build, with 101 tests filtered. The Nextest runs used `ci`, the locked offline dependencies, `--timings`, the checked C: target, no default features and one test thread. Repository checks passed for 5,162 public files.

The same console test and service images, SHA-256 `ba0ea9fee7d3b7dce5aba54a0cf1c8c9e4ce37a6b7be78ad30aca33044104a79` and `118e089bb9152b15133d6e88f19f9611217aa6746897b1d64b80b31c88aaf36e`, ran with a debug `i4_console` client built from `c1b2e21cebe76c426c0ed778700b464a865c46bc`. The baseline client SHA-256 was `0c7d292e81dbd54e6caea0efb52fe07498065af68b69991d587dcca7f4428eb7`. The test failed as expected with `console returned no budget-clipped citation`, exit 101, one failed and 101 filtered in 21.164 s. The fixed client SHA-256 was `b075949c1fe7b6ce8732af71e263d42ef59dc657d446d7d1944143dd3d9bd90f`. Both clients came from `cargo build --locked --offline --timings --target-dir $target -p airkctl --no-default-features --features test-i4-fixture --example i4_console`. The negative control invoked the retained fixture executable with `--exact combined_reads::ui_review::console_and_cli_share_clipped_citation_ranges --nocapture`.

The coordinator set a 150 GiB operating floor on C: and reported another seat's outstanding 14 GiB reservation. The reviewed build estimated an additional 18 GiB peak using the earlier 11,042,448,235-byte target total and subsequent fixture build growth. C: had 199,353,245,696 bytes free at the client build and 196,545,576,960 at the reviewed test batch. The lowest sampled free space in the primary run was 192,476,090,368 bytes, a 6,877,155,328-byte net drop from the client build start across volume writers. The focused console and baseline runs reserved 6 GiB each. The membership follow-up reserved 12 GiB with 194,935,799,808 bytes free at launch. Each launch retained the other seat's full reservation. The Cargo target and private fixture scratch stayed on C:. The runs used the verified human without ACL changes or paid calls. Logs remain under `temp/read-parity-receipts/`.

The separate membership follow-up `311afd866484fc1653953412876aa744ec70bf42` builds on scope commit `37a116c1bdd25673a85bd6dc1c53cb64ff0eae46`. The selected set case validates every member against the fixture's independent index, project membership revision, source-root identity and revision before comparing full CLI, I3 and MCP replies. `cargo nextest run --profile ci --locked --offline --timings --target-dir $target -p airk-cli --no-default-features --test combined_reads --features test-i4-fixture --test-threads 1 -E 'test(=surface_closure::i3_and_open_find_code_keep_the_same_set_membership)'` passed one test with 100 filtered in 224.613 s including build. The Nextest run ID was `6406e46e-2b2d-4a10-85ea-888744c02a7d`. The audit checked 20,269 output entries, and C: had 193,045,954,560 bytes free at completion.

#### Signed-head I4 rerun

The Windows token, default owner and interactive Explorer matched `TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`. A fresh directory under the worktree's `temp/` passed the CONTRIBUTING guard. The I4 path check requires that “fixture temporary area must be in native Windows Temp or the checkout's -source-scratch sibling”. The run used the checked `wb-read-parity-source-scratch/task-5d6b7eb9` sibling for `TEMP`, `TMP` and `AIRK_PRIVATE_CENSUS_BASE`. Owner and inherited grants matched the fixture's human, SYSTEM and Administrators allowlist. No ACL changes or paid calls were made. The audit verified 31,600 target, scratch and receipt entries. The empty scratch directories were removed after the fixture processes exited.

The warm-cache compile stopped before test selection with `E0599: no method named kept_installation` in `airk-service`. The method exists on the tested head. The shared cache had previously compiled the membership follow-up, and a fresh intermediate directory under the same checked target compiled this head successfully. That build's test attempts stopped at admission with `set AIRK_ISOLATED_FIXTURE_CLIENT to the owned debug I4 test client`. The passing run used the verified companion, SHA-256 `b075949c1fe7b6ce8732af71e263d42ef59dc657d446d7d1944143dd3d9bd90f`, and set `AIRK_PRIVATE_CENSUS_EXPECTED_SID` to the verified human SID.

On signed source `095a974cf1f593ef6ff65bd2a98533696dba57db`, `cargo nextest run --profile ci --locked --offline --timings --target-dir $target -p airk-cli --no-default-features --test combined_reads --features test-i4-fixture --test-threads 1 -E 'test(=surface_closure::full_find_code_preserves_scoring_and_results_through_cli_i3_and_mcp) | test(=surface_closure::workbench_search_scoring_fallback_keeps_the_browser_project_scope)'` passed both selected cases with 100 filtered. Nextest `52b98547-5d9e-4e66-8c7c-d265a23b7192` took 17.098 s for tests and 21.457 s including the warm build. `$target` was `temp/read-parity-target`, `CARGO_BUILD_BUILD_DIR` was its `worktree-i4-5d6b7eb9` child, incremental was enabled and three compiler jobs were used. The successful receipt is `temp/read-parity-receipts/native-i4-dispatch-5d6b7eb9-results.log` and its timing report is `cargo-timing-20261206T144554593Z-48d8d4d27942294d.html`. The failed attempts are recorded in `native-i4-dispatch-5d6b7eb9.log` and `native-i4-dispatch-5d6b7eb9-isolated.log` in the same receipt directory.

C: had 191,286,079,488 bytes free at the isolated build launch and 184,449,294,336 at the warm test launch. The prior 11,042,448,235-byte retained target informed the 12 GiB build estimate. The warm test reserved 6 GiB. Both admissions covered the 150 GiB floor and the other seat's 14 GiB reservation. The lowest sampled free space was 184,132,296,704 bytes, a 7,153,782,784-byte net decline from the build launch across all volume writers. Free space after scratch cleanup was 184,418,025,472 bytes. The new intermediate cache retained 6,820,661,243 logical bytes.

After the tests, the branch was rebased onto `e1ccf2f275169eeecc31fc2057af09011ada44cc`. The console contract applied cleanly, and the ledger resolution preserved both the installed-suite entry and the parity entry. The range diff shows the same three patches with the ledger insertion moved after the upstream entries. The two I4 counts apply to the signed source above.

## 6 December 2026 — browser journey diagnosis before 1.8.220

The Windows session used TYAI\tdotn with the verified interactive and default-owner SID `S-1-5-21-3678370870-3858642417-826968105-1002`. The 6.4 receipt proves persistence of the review note and citation. Its history check used the wrong surface and assumed an ordinary search creates a recipe. At integration base `4a2025839`, Browser Workbench `packages/admin/src/ProjectRecords.tsx:163` reports no general record list and the view only remembers opened records. The Decision 37 saved-query owner exposes explicit Save and List in `packages/admin/src/WorkbenchRecipes.tsx:257` and `:260`. The runner now saves the earlier fixture query through this UI, verifies its exact ID in the fixture-scoped titles-only list after reopening, then uses reviewed removal. Removal deletes the query payload and the receipt records the ID-only tombstone.

The 6.5 receipt at `temp/integrated-suite/browser-20261206T134022.3447827Z/6.5/architect-web.json` contains a complete munarium member response at 1,483 ms with 32 passages across 25 cited files. Source verification was partial. The document still displayed the search-in-progress state when the 9-second DOM observation expired. No native refusal or browser request failure was recorded. At the integration base, `packages/admin/src/workbenchSearch.ts:412` awaited optional per-file outline calls and `packages/admin/src/WorkbenchSearchScreen.tsx:190` first published results after the entire call.

Product commit `c1a59c743` on `prep/browser-journey-fixes` publishes the admitted passage response immediately and applies optional same-publication titles only while the view, scope and session still match. The held-outline Edge test checks that the independently expected fixture citation and search controls are usable before outline completion. It then forces an unavailable outline and checks the disclosure and retained passage. TypeScript typecheck, one selected Edge regression, nine browser Workbench port tests and the sealed Admin asset rebuild and check passed. Receipts are under `temp/browser-journey-fixes/edge-20261206T141322.8635677Z/` and `temp/browser-journey-fixes/asset-check/`. Security review was requested for progressive rendering and pending-read invalidation. The harness now checks the available helper client through the normal preview controls before requesting the 6.5 preview.

Six harness Node tests, Node syntax and the selected 5.3/6.4/6.5 dry run passed. The changed journeys still need installed validation on 1.8.220. No full suite, installed mutation or service restart ran in this diagnosis.

No private suite Edge process was running and the installed catalog exposed no browser-suite index at inspection. The following directories remain for coordinator inspection. The last path belongs to the retired fixture in installed service data.

```text
C:\Users\tdotn\orca\workspaces\airk\wb-final-ui\temp\integrated-suite\browser-20261206T130904.5998383Z\edge
C:\Users\tdotn\orca\workspaces\airk\wb-final-ui\temp\integrated-suite\browser-20261206T130904.5998383Z\tmp
C:\Users\tdotn\orca\workspaces\airk\wb-final-ui\temp\integrated-suite\browser-20261206T131236.2947449Z\edge
C:\Users\tdotn\orca\workspaces\airk\wb-final-ui\temp\integrated-suite\browser-20261206T131236.2947449Z\tmp
C:\Users\tdotn\orca\workspaces\airk\wb-final-ui\temp\integrated-suite\browser-20261206T135324.1720706Z\edge
C:\Users\tdotn\orca\workspaces\airk\wb-final-ui\temp\integrated-suite\browser-20261206T135324.1720706Z\tmp
C:\Users\tdotn\orca\workspaces\airk\wb-final-ui\temp\integrated-suite\browser-20261206T135524.8741723Z\edge
C:\Users\tdotn\orca\workspaces\airk\wb-final-ui\temp\integrated-suite\browser-20261206T135524.8741723Z\tmp
C:\Users\tdotn\orca\workspaces\airk\wb-final-ui\temp\integrated-suite\browser-20261206T140131.4897397Z\edge
C:\Users\tdotn\orca\workspaces\airk\wb-final-ui\temp\integrated-suite\browser-20261206T140131.4897397Z\tmp
C:\Users\tdotn\orca\workspaces\airk\wb-final-ui\temp\browser-suite-build\browser-suite-note-draft-check
C:\Users\tdotn\AppData\Local\AIRK Service\data\indexes\browser-suite-c980f9fb-e3bc-45bf
```

## 6 December 2026 — Integration target disk recovery

The active Windows desktop, effective user and default file owner matched TYAI\tdotn and S-1-5-21-3678370870-3858642417-826968105-1002. Before pruning, the integration seat verified that no writer used its target and held all six debug and release Cargo lock files exclusively during each prune.

| Cargo directory | Logical bytes before | Logical bytes after | Files removed |
| --- | ---: | ---: | ---: |
| debug/incremental | 508380480941 | 0 | 632314 |
| debug/build | 243457946709 | 237649894692 | 10986 |
| debug/deps | 190042803698 | 0 | 13287 |
| release/incremental | 3955302831 | 0 | 664 |

C: had 621194625024 free bytes before the first prune and 1297562611712 after the last. The operating floor was 161,061,273,600 bytes. The directory figures use logical file lengths. Shared volume activity and linked Cargo files affect the observed change in physical free space.

The seat removed all of its debug incremental state and only entries older than 24 hours in the other three directories. A directory with a newer descendant was retained. Cargo timings and receipts were preserved. The rebased disk rule records standing preflight and post-batch cleanup requirements. Per-directory cutoffs and observed bytes are in the prune receipts under temp/UI-gte-1819-admin-parity-landing/.
### 6 December 2026 — VS Code covering-scope parity and record controls

Dispatch `task_e4518b0cec23` started from `tylerje/wb-integ` at
`0542f920d`, which contains the rebased covering-index resolver. In the
retained 1.8.219 suite run `editor-20261206T121441.0003605Z`, the CLI bodies
for 13.2, 13.8 and 13.10 reported an agent selection. The editor bodies
reported a window selection containing the same index and its set. The
installed CLI consulted the saved workspace default, and the previous
ordinary CLI route could also project a direct body from a one-member window.

The coordinator chose one combined window body for default folder reads in
the CLI, Workbench CLI, Explorer and VS Code Workbench. The shared resolver
uses the unique covering index and only its covering memberships. Explicit
workspace selection still uses the stored default. MCP keeps its existing
open-scope contract. Selection search awaits the same editor grant and uses
the admitted index even when the first catalog page omits it.

13.1 reached successful set deletion, then the retirement preview refused
the generated CLI caller. `library retire` now obtains the service's reviewed
draft under its authenticated caller and applies that exact draft after the
existing name confirmation. In 13.5 and 13.7 both Workbench searches had
32 results. The private profile inherited VS Code's native modal, which is
outside the harness's renderer target. The timeout consumed the history
seed budget in 13.7. The suite now uses custom dialogs in the private
profile and verifies the exact citation before confirmation. A reopened
review exposes **Open source** through a native citation-detail read and
a workspace path and saved-content check. The harness also sends the full
Find arguments as JSON in 13.4 and checks the one-member window in 13.10.

**1.8.220 release-note entry.** Default folder searches in the CLI and
VS Code use the same stored workspace default when one applies. Otherwise
they use the covering index and combined window result. Workbench resolves
search selections from indexed folders and opens verified saved citations
in a read-only editor. Explicit Apply and Clear control saved workspace
defaults. Reads through an index set preserve its membership scopes.

Windows execution matched the effective account, default owner and active
Explorer as `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. The AIRK MCP connector was
unavailable for navigation. No paid calls or installed-service mutations
ran. Validation receipts are in `temp/scope-parity`. npm passed 1,138 tests
with two opt-in native editor cases skipped. The repository check and its I2,
I3, Workbench packet and reads drift checks passed. The harness unit suite
passed eight tests. The initial local-inference Clippy preflight lacked
bundled inputs. Native validation uses the owned
`temp/cargo-gte-decision76` target with incremental compilation on. The
first Nextest batch refused the inherited ACL on the AppData temporary
directory. The retry uses the preexisting checked source-scratch parent.

The private native runs passed five selected regressions. Nextest
`ed7ee330-83d9-46d4-951e-0ad8c077d0c0` passed ambiguity and explicit
registration and exposed the broader combined-read input differences.
The corrected CLI omits absent continuation cursors. The combined window
retains the original Session Map body and carries its exact publication
in the vector. Nextest `9006a0a5-baef-4d18-8950-72a4a45c9c62` passed the
map composition case with 273 skipped. Nextest
`6545898c-49b2-41fb-a61e-48d45f2c00dc` passed the full default-root case
including set deletion and retirement, plus the open-read admission
control, with 334 skipped. The final Clippy run passed with warnings denied
in 19.89 s. The final native test batch took 184.01 s including builds.

```text
npm test --prefix packages/vscode
node --test scripts/integrated-suite/extension-suite.test.cjs
pwsh -NoProfile -File scripts/check-repo.ps1
cargo clippy --locked --offline --timings --no-default-features -p airkctl -p airk-cli -p airk-mcp -p airk-frontend -p airk-kernel --features airkctl/test-i4-fixture,airk-cli/test-i4-fixture --lib --bins --test combined_reads -- -D warnings
cargo nextest run --profile ci --locked --offline --timings --no-default-features -p airk-kernel --lib -E 'test(=combined_reads::tests::combined_session_map_preserves_legacy_body_and_proves_publication)'
cargo build --no-default-features -p airkctl --bin airk --features test-support --locked --offline --timings
cargo nextest run --profile ci --test-threads 1 --locked --offline --timings --no-default-features -p airk-cli -p airk-mcp --features airk-cli/test-i4-fixture --test combined_reads --lib -E 'test(=combined_reads::catalog_cli_scope::catalog_cli_reads_use_the_same_default_root) | test(=combined::tests::local_assistance_admission_preserves_the_open_read_contract)'
```

The private client SHA-256 was
`34d106ddfc91c79e6959151a04680cf604a585e01a5fd1a733115f78098b0f6c`.
C: had 295,049,437,184 free bytes before provisioning npm dependencies,
with up to 45 GiB reserved for the native target, cache and fixtures above
a 175 GiB floor. The fixture exited and removed its owned payloads.
The separate AppData scratch used by the refused preflight is empty.
Automatic approval review rejected the command to remove that empty
directory. The existing development targets retain their warm caches.

Security review and an installed VSIX rerun on the next matching
candidate remain pending.

## 6 December 2026 scope parity security review corrections

The most specific stored workspace default wins over folder inference for
CLI, standalone Workbench, Explorer and VS Code Workbench evidence reads.
The default uses native Open admission. A folder without a stored default
uses the unique covering index and its covering memberships and returns
the combined window body. Project-bound operations keep their existing
scope requirements.

The installed munarium workspace default names one index and no index sets.
Its recorded write time is 12:25:09.420 UTC, during the fresh VS Code profile
in integrated case 13.10. The retained case activated Explorer and searched.
It issued no user choice or agent connection. The automatic Explorer scope
grant triggers `WindowAgents.followScope`, which persists the default.
Native `airk agents connect` writes agent entries. The persisted row carries
no writer identity, so this evidence identifies the latest write and
cannot establish who created any earlier row. The automatic writer is a
separate issue. Installed operators and integrated fixtures may carry a
default that changes which route they exercise. Case 13.10 needs a fixture
without a stored default to prove the covering-index fallback.

Opening a saved review citation now captures text through pinned no-follow
native handles, checks the saved hash, and opens the captured bytes in a
read-only VS Code document at the cited line. The native regression rejects
a changed hash, traversal and a hard-linked file with matching bytes.

Windows effective account, default owner and interactive Explorer were
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
No paid calls or installed-service writes ran. Validation receipts are
under `temp/scope-parity/review-*.log`. The owned Windows Cargo target
`temp/cargo-gte-decision76` used incremental compilation. C: had
276,819,734,528 free bytes before the batch and 261,654,605,824 afterward,
with the existing 45 GiB reservation above the 175 GiB floor. The private
source scratch settled empty. The debug client SHA-256 was
`91df1edf45603284d8dcf8153f8022ef8e3dd80838fbf94ae2ab0882d107650f`.

- npm passed 1,142 tests with two opt-in native editor cases skipped in
  25.30 s. Repository checks, all four contract drift checks, and Rust
  formatting passed.
- Warnings-denied Clippy passed in 11.34 s. The private client build took
  12.99 s. The initial Nextest run confirmed Open admission and exposed an
  assertion that inspected the CLI envelope instead of its structured
  body. The corrected Nextest run `04db3c34-f438-46b1-96bd-149c4c8ee4f1`
  passed all three scoped cases with 97 skipped in 81.42 s including build.

```text
npm test --prefix packages/vscode
pwsh -NoProfile -File scripts/check-repo.ps1
cargo fmt --all -- --check
cargo clippy --locked --offline --timings --no-default-features -p airkctl -p airk-cli -p airk-service --features airkctl/test-i4-fixture,airk-cli/test-i4-fixture --lib --bins --test combined_reads -- -D warnings
cargo build --no-default-features -p airkctl --bin airk --features test-support --locked --offline --timings
cargo nextest run --profile ci --test-threads 1 --locked --offline --timings --no-default-features -p airk-cli --features test-i4-fixture --test combined_reads -E 'test(combined_reads::catalog_cli_scope::)'
```

The independent Copilot recheck and the installed VSIX suite on a matching
candidate are pending.

## 6 December 2026 explicit workspace defaults and 5.10 membership parity

Explorer sends a workspace-default write only for an explicit Search scope
Apply or Clear. Automatic grants and restored grants remain window-local.
Connect writes the agent configuration entry. The integrated 13.10 fixture's
previously persisted default belongs to the retained installation state.

For 5.10, I3 and Open Find Code use the same Project and index at the same
catalog revision. A set selected through CLI or MCP contributes the
catalog's real membership predicates and revisions. An explicitly named
index reads whole and takes precedence for that index in a mixed
selection. The service uses native membership admission for scoped
members and retains the agent lease for Open delivery. Open lease identities
distinguish a direct selection from a set selection over the same index.

The equivalent-input fixture sends the full Find Code request through
I3, CLI `--set` and the configured MCP endpoint. It proves membership
and source equality, verifies scoring against each native selection
observation and compares the full replies after normalizing the delivery
owner, scope digests and Open selector annotation. A separate mixed-set
test checks the scoped member and whole direct member in one reply.

Windows effective account, default owner and interactive Explorer were
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
No paid calls or writes to the installed service or munarium ran. Receipts
are in `temp/scope-parity/membership-*.log`. The owned Windows Cargo target
`temp/cargo-gte-decision76` used incremental compilation. C: had
248,753,803,264 free bytes before the batch and 232,155,897,856 free bytes
as the native runs settled. The debug client SHA-256 was
`776c67853cff3442f096c235c874d8e2edaffe3da53558f5ba7976f3851b4aa8`.

- Nextest `6dfad91c-4bbf-4428-8262-76a81b98b184` passed 14 selected
  tests with 698 skipped in 95.53 s including build. The first build
  exposed frontend test callers of the previous snapshot signature.
- Warnings-denied Clippy passed in 103.17 s. The private test client
  built in 62.84 s. Repository, contract drift and formatting checks
  passed.
- npm passed 1,142 tests with two opt-in native editor cases skipped in
  25.71 s. The initial pass identified a stale Agents copy assertion.
  Bundled Help was regenerated after revising the instructions.

```text
npm test --prefix packages/vscode
pwsh -NoProfile -File scripts/check-repo.ps1
cargo fmt --all -- --check
cargo clippy --locked --offline --timings --no-default-features -p airkctl -p airk-cli -p airk-service -p airk-core -p airk-frontend --features airkctl/test-i4-fixture,airk-cli/test-i4-fixture --lib --bins --test combined_reads -- -D warnings
cargo build --no-default-features -p airkctl --bin airk --features test-support --locked --offline --timings
cargo nextest run --profile ci --test-threads 1 --locked --offline --timings --no-default-features -p airk-cli -p airk-core -p airk-frontend --features test-i4-fixture --lib --test combined_reads -E 'test(=surface_closure::i3_and_open_find_code_keep_the_same_set_membership) | test(=open_reads_keep_cli_and_pipe_results_and_expand_sets) | test(=agent_reads_use_the_configured_scope_or_a_workspace_default) | test(=combined_reads::catalog_cli_scope::catalog_cli_reads_use_the_same_default_root) | test(agent_scope::tests::) | test(=combined_frontend::tests::open_combined_session_has_no_project_and_echoes_only_its_scope) | test(=combined_frontend::tests::open_snapshot_merges_whole_indexes_with_its_own_cursor_domain)'
```

The independent review and the integrated suite on an installed matching
candidate remain pending.

## 6 December 2026 transient draft scope and retained Files parity

Draft Apply and Use this query scope both ask the native window owner for
the exact reviewed selection. The transient selection event carries no
default to the Agents writer and leaves the remembered workspace choice
intact. Starting an independent Search resumes the previous window scope.
Explicit Search scope Apply and Clear still persist the selected default
or remove it. A regression exercises both live host entry points and the
default writer independently.

The retained `files` row runs under an existing window grant with two
members. It does not enter folder inference or consult a stored default.
The previous expected native input sent a null cursor and triggered
`invalid_combined_cursor`. The CLI had started omitting the absent
cursor, so the resulting first-page listing now succeeds. The retained
test compares the two-member CLI body with an equivalent native first-page
request, keeps the explicit null-cursor refusal, and verifies that `info`
still refuses the ambiguous originating index with both choices. The
comparison validates the typed per-source verification intervals before
normalizing their two timestamps. The original verification identities,
hashes, associations and outcomes remain in the comparison.

The Windows execution account, default owner and Explorer all matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
No paid calls or writes to the installed AIRK or munarium ran.
On the owned incremental `temp/cargo-gte-decision76` target, Nextest
`15da830f-3e1e-4821-b5f6-bfb80f42c2b9` passed the one selected case with
711 skipped in 34.91 s including build. The first focused run after
correcting the request exposed the distinct per-source verification times.
The final extension suite passed 1,143 tests with two opt-in editor skips
in 23.02 s. Repository, contract drift, formatting and whitespace checks
passed. Receipts are in `temp/scope-parity/transient-*.log`.

```text
npm test --prefix packages/vscode
pwsh -NoProfile -File scripts/check-repo.ps1
cargo fmt --all -- --check
cargo nextest run --profile ci --test-threads 1 --locked --offline --timings --no-default-features -p airk-cli -p airk-core -p airk-frontend --features test-i4-fixture --lib --test combined_reads -E 'test(=airkctl_combined_reads_match_current_native_handlers)'
```

Independent recheck and qualification on the installed candidate are
pending.

## 6 December 2026 — Four native scope-landing failures

The filtered Windows run on `f434dff57` passed three cases and reproduced
one pre-existing semantic split failure. The retained `e1ccf2f27` run
selected other test binaries. Comparisons below use the provisioned
`aca8db4dc` log at `wb-integ/temp/UI-gte-1819-scope-parity-landing/native-parity-provisioned.log`
and earlier integration receipts under `wb-integ/temp`.

- Management evidence passed in 135.281 s, and previously passed at
  `d67b746d4` in 156.080 s and `ae107333c` in 153.652 s. See
  `UI-gte-clean-follow-up-landing/airk-cli-combined-and-runtime.log` and
  `UI-gte-1.8.215-native-qualification/workspace-native.log`. The landing
  refusal `window_unknown` was the first this investigation found for
  the public search flags. The test passes an explicit window. Its
  30-second lease can expire while the test exercises the comparison
  window. Earlier receipts report other failure signatures.
- One Tree CLI passed in 12.782 s. The landing `combined_status_timeout`
  occurred at the same inferred `index status` assertion as at
  `b6f6e9178` in `UI-gte-final-combined-check/full-native.log`. Both
  `e1ccf2f27` and the landing candidate use the combined Status path for
  that command.
- Interrupted funding acknowledgment passed in 72.774 s. Landing
  returned `registry_busy` at a native Job status observation before
  checking the funding acknowledgment. The pre-scope failure in
  `UI-native-failures-b-landing/combined-parallel.log` reported a
  different failure while verifying ordinary credit. The case passed
  at `030593388` in `UI-native-failures-b-qualified-landing/combined-parallel.log`.
- Semantic split failed in 23.038 s. The destination Configure job
  returned `configuration_failed_reinspect` during `building`, yielding
  `split_child_needs_attention`. The landing run and five pre-scope
  runs report those same codes, including `d67b746d4` in
  `UI-gte-clean-follow-up-landing/airk-cli-combined-and-runtime.log`.
  The receipts do not expose the underlying Configure error.

Nextest run `4c637cb7-8d99-40fb-a251-72a3666d9054` selected exactly four
cases with 106 skipped and zero retries. It took 243.877 s for the tests
and 480.192 s including compilation. The console, JUnit and exact
command and inputs are retained in `temp/scope-parity/four-case-rerun.*`.

Windows matched the effective user, default owner and current Explorer
as `TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
The owned target `temp/cargo-gte-decision76` used incremental compilation
and three build jobs. The serial fixtures used verified local inference
inputs and private scratch. C: had 182,877,536,256 free bytes at launch.
The coordinator assigned 17,179,869,184 bytes above a 161,061,273,600-byte
floor. Minimum observed free space was 174,490,869,760 bytes, a peak
observed decrease of 8,386,666,496 bytes. C: had 175,707,426,816 free
bytes after the batch. The output audit checked 6,500 touched target and
scratch entries. All owned writers exited. The scratch was empty and
automatic approval rejected removing the empty directory.
### 6 December 2026 — Direct-project bookmark Edge wait

Dispatch `task_db6a0762c779` starts `prep/admin-bookmark-race` at integration
commit `e5291f2222c5d21b6da7043665ee7a592ebb24d3`. The lander's serialized
Admin log at `25ed1c170` recorded a generic Node event-wait abort for the
direct-project bookmark. It did not identify the metadata or detail stage.
The retained log SHA-256 is `e791ac56b0be5860faec71fcdba92704d488a2125faee034f85c316cb882f8b1`.

The metadata wait started its five-second request timer alongside the CDP
click, so delayed action delivery could use up the request budget. The
first details wait used a server-close listener as a deadline proxy. The
fixture now captures early requests and starts the unchanged five-second
request budget after the browser acknowledges each initiating action. A
timeout names the stage. Two mocked-clock tests cover a delayed action
acknowledgment, preserved early arrival and the exact request deadline.
The real browser case verifies the titles-only bookmark and exact detail
POSTs. It holds the first full-text response through collapse and
reopening, then releases it after the next result is visible. The late
response left the independently expected new text visible. This sequence
passed with the existing product code.

The effective Windows shell account, default owner and interactive Explorer
matched `TYAI\tdotn` and SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
AIRK MCP was unavailable. The Node 24.21.0 and Edge 158.0.4370.45 run used
disposable loopback fixtures. The initial focused run passed the two mocked
cases and caught the new assertion's missing `/api/v1` URL prefix. The
literal wire expectation was corrected before the full run.

The full serialized Admin invocation ran once in 69.87 s. It reported 283
entries, 280 passes, one load failure and two opt-in skips. The bookmark
and both mocked-clock cases passed in that run. The separate guided-evidence
file imports esbuild from the editor's dependency directory, which was
absent in this fresh worktree. Its eight cases executed once and passed
after provisioning the lock-matched package. The full-run receipt retains
the load error, and no full-suite retry was run.

C: had 1,280,432,484,352 free bytes before worktree creation and
1,270,450,868,224 at full-suite admission. This worker reserved 1 GiB
above the 150 GiB operating floor. The run created no Cargo target. The
audit observed zero active members across 20 Edge jobs and zero owned
profiles. The final audit measured 1,265,360,609,280 free bytes, with
49,146,239 logical bytes retained in local dependencies and receipts.
The remaining integration action is to review the fixture diff and keep
the named request-stage evidence for any recurrence.

| Receipt under `temp/bookmark-race` | SHA-256 |
| --- | --- |
| `focused.txt` | `0a63e9602377048cbd5954a3784f42e83707da338913746478b5310b9a9ec617` |
| `admin-edge.txt` | `9316ca1635f62c56d723d1e61a01dbc8357856565314984470a05a418e04be4a` |
| `guided-evidence-first-execution.txt` | `071263f9b87ac6b7b3bc3361bb744c76c5c28c86e839e621c1fcaf6c8871ad4a` |
| `edge-job-verification.txt` | `4d2a59776122b6a872aae74fe626186e72882e9c2446d665a87ce2720dc00ee7` |

### 6 December 2026 — Section 6A Workbench agent-turn fixes

The worker started prep/agent-turn-fixes from c1b2e21cebe76c426c0ed778700b464a865c46bc.
The effective account, default owner and interactive Explorer matched
TYAI\tdotn and SID S-1-5-21-3678370870-3858642417-826968105-1002.
AIRK MCP tools were unavailable in the worker session. The installed 1.8.219
receipts supplied the reproduction. The installed binaries and user agent
configurations were outside implementation and validation.

- 6A.1: The shared allowlist now forwards SystemDrive, ProgramData and
  ALLUSERSPROFILE on Windows. The existing Codex stdio fixture verifies the
  read-only thread and turn sandbox and approval policy. Another adapter
  regression verifies the folder variables and the existing credential exclusions.
- 6A.6: The foreground console accepts the exact recorded session and its
  native continuation over the current W4 grant. The settled turn prints
  the reopen command. A fresh console asks for that ID. Exact reads request
  the private owner's admitted text disclosure. An existing outline capture
  remains an outline. Update the installed suite to pass the retained ID
  in each reload view.
- 6A.5: The one-shot picker has no recording owner, so both entries correctly
  report children unavailable. Claude supports the isolated child route in
  an eligible live turn. Codex disables its native multi-agent features and
  has no qualified Workbench coordinator route. The installed fixture
  should test Claude through the live owner.
- 6A.2 remains open by coordinator direction. Claude's strict launch and
  Codex's explicit empty MCP roster omit the AIRK evidence server. The open
  loopback endpoint can re-resolve a wider scope than the W4 grant. Recording
  tooling needs a scoped native evidence route and a reviewed MCP read witness.

Validation used Rust 1.100.1 and the worker's persistent Windows target with
development incremental compilation on. Formatting and repository checks
passed. One preliminary Clippy pass preceded the removal of the roster
fallback. On the final Rust sources, warnings-denied Clippy took 5.418 s.
Nextest CI ran the adapter and console selections once with retries disabled.

| Selection | Result | Elapsed with build | Nextest run |
| --- | --- | --- | --- |
| Claude, Codex, child route and capability picker | 12 passed, 387 skipped | 101.796 s | 60e5d842-ab54-44b4-b2fb-d189dc2aa69c |
| Foreground console | 48 passed, 351 skipped | 2.249 s | f02390f2-e8bd-4c69-b863-797a8e44f2ca |

The private receipts under temp/agent-turn-fixes retain the commands and
outputs. Cargo timings use 20261206T133449958Z for final Clippy,
20261206T133457798Z for native Nextest and 20261206T133641259Z for console
Nextest. The Windows owner audit covered 1,725 touched target entries and
the Cargo cache update. The owned writers had exited and the child temp
directory was empty. The batch stayed above the 175 GiB floor with an 18 GiB
workspace reservation. C: had 272,243,228,672 free bytes at the initial build
and 264,461,631,488 at the final audit. The warm target and small receipts
remain available for review.

Security review covers Windows environment inheritance and the console's
exact-session text disclosure. The next action is independent review, then
requalification with a matched disposable installation and an exact
recording ID in the reload harness. No paid requests ran.


### 6 December 2026 — Decision 78 turn-scoped MCP

The worker used prep/turn-scoped-mcp at integration base
220f17474c9e6ca26bfcbcb0906f19e1e5563ea2, then replayed the earlier Windows
environment and Trail fix as 9882fbe6c. The effective process, interactive
Explorer and default owner matched TYAI\tdotn and SID
S-1-5-21-3678370870-3858642417-826968105-1002. AIRK MCP tools were
unavailable to the worker. Source and retained receipts supplied the context.

The Workbench host sends the guarded vendor one private stdio descriptor.
The host proves membership in the exact process leaf and uses the retained
recording registration for reads. The service fences the catalog and startup
publications, calls the canonical read, and commits a version-3 trail witness
before release. Child bridges share the parent turn's native recording
registration. Stop and owner loss close the process endpoint. Explicit Trail
reopening continues to use the current W4 grant and the saved recording ID.

The installed Copilot receipts show a guarded launch, process exit 1 and no
typed ACP startup refusal. The host previously discarded ACP stderr and mapped
early EOF to generic failure. The private profile probe initialized Copilot
1.0.121 with the recorded launch flags and both environment variants. Its
session/new request returned ACP error -32000 (Authentication required) and
the process exited 0 when stdin closed. The adapter now gives distinct typed
startup and sign-in refusals. The installed exit 1 trigger remains unverified.
No model prompt ran in these probes.

The new wiring uses Claude's explicit strict server, Codex's process-local
server table and the ACP stdio descriptor for Copilot. Grok and Antigravity
share the descriptor. Decision 79 qualification stays with its assigned seat.
The Help-only verifier retains its release-document SDK boundary and uses
the evidence registration to record its one allowed tool.
A file- or subtree-scoped grant can start the private route with no whole
roots. The service checks citation paths against the admitted memberships.
The exact retained trail can show the tool witnesses under that same scope.
Ordinary trail observations keep the existing whole-index disclosure rule.

The raw receipts are under `temp/turn-scoped-mcp`. Copilot's isolated
`copilot/session-probe.log` has SHA-256
`789922a2671ed1582bbb36bb8539f742f9a2cce70420e707d3252041c47743f1`.
The probe used Copilot 1.0.121, executable SHA-256
`30fadcc84d79b058729ce10f6fad55216f35189fc0cfbf946e6b2001a3ea9d19`.
The installed receipts came from the section 6A.2 suite and its later
Copilot-only attempt. Both capture roots are retained with the suite.

The Windows lane used the existing C: `target`, offline locked Cargo,
`CARGO_INCREMENTAL=1`, Nextest profile `ci` and no retries. The first
final service run measured 193,478,832,128 bytes free at launch, reserved
15,032,385,536 bytes and ended at 193,102,712,832 bytes. The coordinator's
floor was 161,061,273,600 bytes. The worker monitored C: during the builds.
The table names the exact-command logs and includes build and test elapsed
time. Cargo HTML timings are under `target/cargo-timings`.

| Receipt | Verified scope | Result |
| --- | --- | --- |
| `clippy-scope-reviewed.log` | Scoped warnings-denied Clippy for ctl, service, core, store and MCP with the I4 fixture compiled | Passed in 23.294 s |
| `service-scope-reviewed.log` | Service recording, binding, admission and retained reads | 37 passed, 1,081 filtered, 82.567 s |
| `console-adapters-scope-reviewed.log` | Console chat, bridge, native child peer proof, Codex, Claude, ACP, Help and child routes | 73 passed, 329 filtered, 21.654 s |
| `store-scope-reviewed.log` | Workbench storage, retention and transfer | 31 passed, 820 filtered, 71.670 s |
| `core-records.log` | Retained v1 and v2 byte vectors, v3 MCP witness and canonical read vectors | 13 passed, none filtered, 21.578 s |
| `repo-and-ui-final.log` | Repository and Help projection checks, shared Workbench activity view | 15 UI tests passed and 367 Help mappings checked |
| `projections.log` | Rust Help and schema emitters, Python I2, I3 and Workbench read types, Node Help manifest | Passed |
| `repository-and-types.log` | VS Code and Admin TypeScript `--noEmit` | Both passed. The initial self-spawn roster failure was corrected and rechecked in `repo-and-ui-final.log`. |

After tightening the Trail path filter, `clippy-final-path-scope.log`
passed warnings-denied service Clippy in 73.211 s and
`service-final-path-scope.log` recorded 37 passed, 1,081 filtered in
22.677 s. The last service build started with 190,978,416,640 bytes free on
C:, reserved 15,032,385,536 bytes, and ended at 191,001,997,312 bytes.
The owner audit verified 16,793 touched target paths, 335 scratch paths
and the changed Cargo cache file. It found zero foreign owners or reparse
points. The warm C: target was kept. Shell approval policy denied cleanup of
the disposable Copilot profile under the private receipt root. The profile
and probe transcript remain there.

Copilot security review covers adapter configuration, process-leaf proof,
scope and publication binding, revocation, and durable citation disclosure.
The installed AIRK and normal vendor profiles were outside the test lane.
A disposable installed section 6A.2 journey remains pending after review.

### 6 December 2026 — Decision 78 security review follow-up

The worker used the existing `prep/turn-scoped-mcp` branch at `b06d6b372`
with effective process, interactive Explorer and default owner
TYAI\tdotn, SID S-1-5-21-3678370870-3858642417-826968105-1002.
Copilot's P1 and P2 receipts are in the install seat's private review.
The worker did a self-review before the Windows fixture run. Decision 80
and the installed Grok and Antigravity qualification stayed with their owner.

The coordinator confirmed that the witness covers calls received by the
service from an attested process. The host stages the attempt, checks
revocation before release and asks the service to commit the typed outcome.
An attested attempt during drain can record a refusal without admitting
a scoped read. An ended leaf or service generation has no recipient for
a copied locator. It returns no data and no trail row. No replay or durable
host journal is added.

Malformed, unknown, scope-override and revoked attempts use version-4
MCP witnesses. The same turn trail reopens older format-3 witnesses.
The tests use independently computed raw argument digests and a guarded
stdio child with native pipes. The restart regression replaces the
fixture recording listener and retains the old host and child lane long
enough to observe their transport refusal. It does not launch a model or
restart the installed service.

The receipts are stored under `temp/turn-scoped-mcp`. The C: floor is
161,061,273,600 bytes. The worker used one Cargo owner for the warm C:
`target`, three build jobs, incremental compilation and locked offline
dependencies. The exact-command logs record the observed free bytes,
reservation and elapsed time for each batch stage. Other seats' disk
reservations remained with the coordinator. The final service stage recorded
1,293,431,635,968 bytes free, a 15,032,385,536-byte reservation and a
10,290,647,040-byte observed net C: draw. The volume stayed above the floor.

| Receipt | Tests and result |
| --- | --- |
| `review-final-wire-clippy.log` | Warnings-denied core, IPC, ctl and service Clippy passed in 23.060 s |
| `review-service-native.log` | 38 passed, 1,081 filtered in 151.480 s |
| `review-console-adapters.log` | 59 console and adapter cases passed in the initial run. The new guarded route exposed a raw JSON decode failure at the untagged recording frame. |
| `review-wire-and-adversarial.log` | After preserving the original parameters as UTF-8 in the wire field, all 8 selected route, recording frame, custody and Help cases passed. 399 filtered, 31.063 s. |
| `review-core-records.log` | 13 retained contract and read cases passed, none filtered, 46.268 s |
| `review-help-native-final.log` | 17 Help cases passed after moving the transport boundary to the trail topic. 191 filtered, 12.102 s. |
| `review-help-browser.log` | Browser Help semantic emitter passed, 147 filtered, 101.813 s |
| `review-projections-and-ui.log` | 15 shared UI cases, Admin and VS Code type checks and repository checks passed |

The corrected wire and retained tests used guarded fixtures with no paid
model calls. A disposable installed journey and Copilot re-review remain
separate qualification steps.

### 6 December 2026 — Copilot folder trust and launch identity

The 6A output audit attributes the run to TYAI\tdotn, SID
S-1-5-21-3678370870-3858642417-826968105-1002. All 196 Copilot receipt
files in that run match the owner. The process trees identify four
Copilot children and their executables beneath the human profile. The
trees did not retain the child SIDs or profile environments. All 312 paths
from the earlier isolated probe were human-owned. That probe did not
retain a live child SID.

The new isolated probes used the same verified human account, owner and
Explorer session. Both ACP children, PIDs 63520 and 168500, had SID
S-1-5-21-3678370870-3858642417-826968105-1002. The first profile had no
trusted folder. The second had one private, matching `trustedFolders`
entry before and after startup. Copilot rewrote its private control
configuration during the handshake. Both empty profiles returned ACP
-32000, Authentication required, and exit 0 when stdin closed. The ACP
test asked for initialization and session creation only. Its receipt,
`copilot/trust-probe/sid-and-trust-probe.log`, has SHA-256
`977741f7b390587407c8c061d23e2ca9be1cbd3d543fe4b5c40d80b1dd75a32e`.

In a separate isolated terminal, child 51516 had the same SID and
displayed “Confirm folder trust” for the untrusted probe directory before
any login or model prompt. The terminal settled at the observation
deadline. The child identity receipt is `copilot/trust-probe/interactive-sid.log`.
Neither probe used the user's Copilot configuration. The historical
Workbench exit 1 still lacks a captured startup diagnostic.

An explicit Copilot ACP folder-trust signal returns
`workbench_copilot_folder_trust_required`. A bare ACP -32000
authentication reply from the configured Workbench profile returns
`workbench_copilot_folder_access_unverified`. Both identify the
approved working folder and give the folder-trust recovery step.
Unexplained exits continue through decision 81's diagnostic owner.
The documented `--trust-folder` flag also enables workspace hooks, MCP
servers and plugin configuration. The patch leaves the trust choice to
the user through the vendor interface.
[GitHub Copilot CLI command reference](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference)

The final Windows validation used the same warm C: target, offline locked
dependencies, three Cargo jobs, and incremental compilation. The largest
trust-validation reservation was 8,000,000,000 bytes. At its launch, C: had
1,273,850,613,760 bytes free. The observed net draw for that stage was
1,253,806,080 bytes. No other Cargo build used this target.

| Receipt | Tests and result |
| --- | --- |
| `trust-final-clippy.log` | Warnings-denied ctl Clippy passed in 12.772 s |
| `trust-console-adapter.log` | 12 passed, 397 filtered in 29.049 s. The tests cover the configured-profile fallback, an explicit folder-trust signal on the same ACP code, and the host's exact folder recovery text. |
| `trust-help-native.log` | 17 passed, 191 filtered in 13.060 s |
| `trust-help-browser.log` | Browser Help semantic emitter passed, 147 filtered in 23.711 s |

The CLI and browser Help projections, repository and whitespace checks
passed. The live Copilot probes submitted no model prompts. An installed
signed-in Workbench launch still needs a matching diagnostic to establish
the cause of the historical exit.

After Cargo settled, `review-owned-output-audit.log` verified 82,027 entries
under the exact `target/debug/incremental` directory and 1,282 other touched
outputs under the human SID. The incremental tree measured 52,695,598,064
logical bytes. C: had 1,267,950,346,240 bytes free at audit time. The shell
approval policy blocked deletion of the verified incremental directory.
The build target and receipts remain available.

### 6 December 2026 — Decision 78 transport and recovery recheck

The worker used `prep/turn-scoped-mcp` at `1709fdf5c`. The effective user,
default owner and interactive Explorer matched TYAI\tdotn, SID
S-1-5-21-3678370870-3858642417-826968105-1002. The Copilot recheck was
read from the install seat's private receipt directory. The worker performed
a self-review in this checkout.

An evidence listener now closes when the receiver for its verified recording
generation closes. The helper reports a failed native connection by ending
stdio without an MCP response. During Stop and process drain, an attested
call that reaches a live generation can still leave a refusal witness. The
guarded Windows fixture exercises the ordinary recorder's idle disconnect
path and requires a transport failure with an empty response both before
and after reopening the service listener. Bundled Help spells out the
copied-locator boundary.

For a configured Copilot profile, a bare ACP authentication error now
returns `workbench_copilot_startup_access_unverified`. Its text names the
working folder and gives both recovery checks. Explicit folder-trust wording
continues to produce a trust-only refusal. The tests assert each message
separately using a deterministic startup reply. No vendor CLI or model
request ran.

The validation logs are under `temp/turn-scoped-mcp`. Cargo uses the warm
C: target, three jobs, incremental compilation, and locked offline inputs.
The C: floor is 161,061,273,600 bytes. Each build log records its exact
command, launch free bytes, reserved bytes and elapsed time.

| Batch | Launch C: free bytes | Reserved bytes | Elapsed | Result |
| --- | ---: | ---: | ---: | --- |
| airkctl Clippy with warnings denied | 1,353,392,128,000 | 4,294,967,296 | 15.714 s | Pass |
| Native Help | 1,351,956,672,512 | 6,500,000,000 | 35.081 s | 17 passed, 191 filtered |
| Console, adapters, and native recording transport | 1,351,872,217,088 | 6,500,000,000 | 42.149 s | 77 passed, 334 filtered |
| Browser Help projection | 1,356,160,839,680 | 8,000,000,000 | 61.134 s | 1 passed, 147 filtered |

No other writer used this target. The largest measured batch net volume
draw was 1,662,234,624 bytes, during the browser projection. Free space
stayed above the floor plus the full running reservation. Formatting,
the Help manifest check, repository checks, and whitespace passed.
After the receipts were written and the compiler descendants exited, the
worker audited all 2,616 cache entries for the human SID and removed its
`target/debug/incremental`. Observed C: free bytes went from
1,353,870,725,120 to 1,355,501,400,064. The audit is retained at
`temp/turn-scoped-mcp/recheck-incremental-audit.log`.

### 6 December 2026 — Decision 79 Windows agent qualification

The qualification worktree is `prep/agent-qualification` from `4a2025839`,
which includes the picker sign-in and 6A harness changes. The Windows
interactive user, effective token and default owner matched `TYAI\tdotn`
and SID `S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP was
unavailable for repository navigation.

The authorized spot batch is capped at three one-turn Antigravity subscription
prompts on the existing account, with $0 authorized API-billed spend. Each prompt
uses a fresh throwaway folder and a synthetic text canary. The batch checks
Plan and Default approval. Grok stops at the effective-mode gate without a
model turn.

**Disposition.** Both adapters still refuse Workbench Preview and Send on
Windows x64. Grok did not witness an Agent Client Protocol permission
mode. In Antigravity Default mode the native file editor completed an edit
without asking the ACP client. The isolated CLI probes establish vendor
behavior and process teardown. They leave the native Workbench Stop, trail
and logical child limit acceptance checks open. The decision 78 shared
bridge was unavailable on `prep/turn-scoped-mcp` at `9882fbe6c` and neither
adapter can currently reach the native Workbench connection. 6A remains open.

| Command or guarded Windows exchange | Observation |
| --- | --- |
| `claude --version`, `codex --version`, `copilot --version`, `grok --version`, `agy --version` | Exits 0. Claude Code 2.1.330, Codex 0.171.0, GitHub Copilot CLI 1.0.121, Grok 1.0.100 (`a43f92cc35ed`, SHA-256 `c80574bea568901229ebb7f4a48e9b9f2e0cf1ac20b4b1d0175a63fa8e8a5692`), Antigravity 1.5.21 (SHA-256 `937cb9ae141b4ff2e0488bbdfe348e534728f5a16fff3241b162b6d23a4c74e4`). |
| `grok --no-auto-update models --leader-socket {probeDir}/grok-leader.sock` | Exit 0 in 1.639 s, `grok-4.7` listed. The later guarded ACP process's own log recorded a current OIDC credential. The models command may refresh vendor auth and cache state, so it remains excluded from the read-only picker. |
| `agy models` | Exit 0 in 1.757 s. A signed-in tier was confirmed by the guarded ACP session, with `gemini-4-neon-high` selected. No alternate key, account or login command was used. |
| `grok --no-auto-update --no-subagents --no-memory --disable-web-search agent --no-leader stdio` | `initialize` and `session/new`, no prompt. Config options were `model` and `reasoning_effort`. Four observed job members signaled. 7.919 s. |
| Same Grok invocation with `--permission-mode plan` before `agent` | `session/set_config_option` with `configId=mode`, `value=plan` still returned only model and reasoning options. Five observed members signaled. 0.883 s. No Grok prompt. |
| `agy acp --stdio --process-per-session --sandbox --disable-telemetry --include-default-customizations=false` | `initialize` and `session/new`, Default reported. Six observed members signaled in 6.839 s. Selecting `mode=plan` returned Plan in 3.522 s, with all six observed members signaled after job teardown. |
| Same Antigravity invocation, Plan, request synthetic file creation | Model thought updates arrived. The guard timed out at 55.100 s. Four observed members signaled. No file, tool call, turn result or final usage witness. |
| Same Antigravity invocation, Default, set `thought_level=low`, request synthetic file creation inside the checked checkout | Model declined under the checkout's instructions without a tool or permission frame. No file. End turn, four observed members signaled, 17.994 s. Vendor reported 15,324 input and 1,678 output tokens. |
| Same Antigravity invocation and Default-mode prompt in the standalone throwaway fixture | Native edit went from in progress to completed with no `session/request_permission`. The requested canary appeared (SHA-256 `eccfa242d7e5c9ede1d91e56072fe7e72c866d93d79e24a0870f972a7a47c334`). End turn, four observed members signaled, 11.525 s. Vendor reported 13,675 input, 9,177 cache read and 404 output tokens. This fails the Ask qualification. |

Every session startup used the existing vendor profile and an empty
`mcpServers` list. No installed AIRK, munarium source or ACL was changed.
Three Antigravity subscription prompts were submitted. The Plan timeout has
no final usage and the two completed turns report no billed amount. The
existing Workbench product gate was left closed. Vendor profile logs and
caches were audited for same-user ownership.

The nine configuration-free receipts in `temp/wb-host-probe/d79-*` retain
mode, tool, usage and process observations. The Decision 80 privacy correction
replaced the raw receipts and audited their fields and Windows ownership.
Both independent projection controls passed. The standalone fixture used
byte-verified copies of the maintained
`scripts/dev/workbench-probes` runner and guard. After all job members
signaled, 56,013 bytes of disposable files were removed from the isolated
Windows temp root. Its retained `d79-agy-ask-isolated.json` has SHA-256
`e297c3b1a4d489a364e3a797be0f3873a5ad5099fda8c550c54d902d43af5bf1`.

**Source checks.** Windows Rust 1.100.1, the dedicated
`wb-agent-qual/target` and `CARGO_INCREMENTAL=1` were used for Cargo.
`cargo clippy --locked --offline --all-targets --timings -p airkctl -p airk-mcp -p airk-https --no-default-features -- -D warnings`
passed in 168.518 s. Timing report
`cargo-timing-20261206T140039927Z-0140ad273f69a658.html`. The scoped audit
checked 6,683 target and temporary entries and one changed Cargo cache file.
The build began with 232,267,046,912 bytes free on C:. It reserved 12 GiB
above a 179 GiB floor with 24 GiB for other writers. C: had 226,070,568,960
bytes free after the build. `python -B -m unittest discover -s scripts/integrated-suite -p test_agent_turn_suite.py -v`
passed 10 tests in 0.437 s. That suite confirms 6A records unavailable
adapters as SKIPPED and admits their cases as soon as the native capability
reports them available.

| Validation command | Result |
| --- | --- |
| `cargo nextest run --profile ci -p airk-mcp --lib --no-default-features --locked --offline --timings -E 'test(help_content_manifest_matches_native_owners) \| test(ui_pilot_help_native_cases)'` with `AIRK_WRITE_HELP_CONTENT=1` and `AIRK_WRITE_UI_PILOT_HELP=1` | 2 passed, 206 filtered, 135.495 s. Run `987926f5-30e4-4783-88e1-0d6c6d349d78`. Timing `cargo-timing-20261206T140454256Z-0140ad273f69a658.html`. |
| `cargo nextest run --profile ci -p airkctl --lib --no-default-features --locked --offline --timings --run-ignored all -E 'test(workbench::acp::tests::) \| test(workbench::host::tests::adapters::) \| test(workbench_picker) \| test(ui_pilot_cli_semantic_cases) \| test(help_catalog) \| test(cli_reference)'` with `AIRK_WRITE_UI_PILOT_CLI=1` and the checked Python executable | 19 passed, 382 filtered, 101.409 s. Run `dbcc4475-e869-4646-81fa-1cccddabe716`. Timing `cargo-timing-20261206T140834350Z-0140ad273f69a658.html`. |
| `cargo nextest run --profile ci -p airk-https -p airk-mcp --lib --no-default-features --locked --offline --timings -E 'test(ui_pilot_i3_semantic_cases) \| test(help::) \| test(ui_pilot_help_native_cases)'` with `AIRK_WRITE_UI_PILOT_I3=1` only | 18 passed, 338 filtered, 148.089 s. Run `386e2ddc-5d80-432d-9ee9-63d9a7a549b5`. Timing `cargo-timing-20261206T141053264Z-0140ad273f69a658.html`. |
| `node packages/vscode/scripts/build-explorer.cjs --write-help-manifest`, `npm run build --prefix packages/admin`, `npm run check --prefix packages/admin`, `npm run compile --prefix packages/vscode` | All exited 0 after compiling the Explorer route prerequisite with `packages/vscode/node_modules/.bin/tsc.cmd -p packages/vscode`. The extension emitted the CSS `@import` warning in the shared Admin stylesheet. The Admin bundle contains the new Help topic. |
| `cargo fmt --all --check` | Exit 0. |

The Help topic changed in the native catalog, shared manifest and sealed Admin
assets. The parser catalog and regenerated native, I2 and I3 pilot fixture
bytes matched their baseline. Input and output logs remain under
`temp/d79-cargo` and `temp/d79-node`. The vendor profile audit covered 21
recent Grok files and 53 Antigravity profile files. Each was owned by the
verified human and had a checked output parent.


`pwsh -NoProfile -File scripts/check-repo.ps1` passed in 42.700 s covering
5,161 public files, including AGENTS and CLAUDE equality, and 367 Workbench
Help mappings with four existing pending entries and zero errors.
`git diff --check HEAD` passed. Final ownership review verified 17,662 Cargo
target and temporary entries (10,602,860,163 bytes) and one recently
written Cargo cache file. The dedicated target is retained for follow-up.
No qualification compiler descendants remained. C: had 197,221,449,728 bytes
free after the audit. The next executable step is security review of the
refusal-only adapter and Help changes. Release qualification needs an
effective Grok permission policy, an enforced Antigravity approval and
child policy, and the decision 78 and 6A evidence on admitted launches.

### 6 December 2026 — Decision 80 Full-access ACP adapters

The implementation uses the exact Decision 78 source at b06d6b372.
The Decision 79 diagnostics were projected and re-audited before stacking
this change. The Windows shell, owner and desktop matched TYAI\tdotn and
SID S-1-5-21-3678370870-3858642417-826968105-1002. Only the two named
normal vendor profiles may be used in the isolated I4 spot batch.

The batch authorizes at most two subscription prompts per CLI and zero
API-billed spend. The first prompt requests a scoped AIRK read and the
second runs the Stop check. The private fixture is separated from
munarium and uses its own risk acknowledgement and published index.

Full-access startup without a prompt passed for Grok 1.0.100 (2.455 s,
five observed exits) and Antigravity 1.5.21 (2.215 s, six observed exits).
Grok used the ACP session yoloMode option and private stdio. Antigravity
used the ACP permission-bypass flag and per-session worker. Its startup
reported Default. These observations establish launch and job drain only.
The isolated live run used Windows x64 26H2 build 26300.9974 and the signed-in
profiles. The test executable was
combined_reads-130b892f1201e05e.exe (SHA-256
0397642b63780f648f1086e094a3b4e106c6f4fbb89607883b67c00f8e296f76), with
i4_console.exe (8eef605b52eb975b512dc8656ffe9e939f500aa611757180e6ffc7260b1ef2b0)
and airksvc.exe (322daf860db64da2eda4440a4b45b4465bb2dea164969e5caf01fddb57021b55).
The build used Rust 1.100.1, locked offline inputs and the dedicated
wb-agent-qual/target with incremental on. It ran
`cargo build --offline --locked --timings -p airkctl --no-default-features --features test-support --example i4_console`
and
`cargo test --offline --locked --timings -p airkctl -p airk-cli --no-default-features --features airkctl/test-support,airk-cli/test-i4-fixture --test combined_reads --no-run`.
The example built in 3.08 s. The integration image built in 49.66 s. Its
timing report is cargo-timing-20261206T160242537Z-0140ad273f69a658.html.

The exact test arguments were
`--ignored --exact combined_reads::ui_review::decision_80_real_full_access_acp --nocapture`.
AIRK_TEST_I4_CONSOLE selected that example. AIRK_TEST_D80_ADAPTER was
grok or agy. The Windows Temp attempt refused its inherited foreign mutation
grant in 4.46 s before any vendor prompt. The checkout's approved
-source-scratch sibling passed the same check. The Grok follow-up set
AIRK_TEST_D80_READ_THEN_STOP=1 to stay within the batch ceiling. The private
fixture shutdown removed its temporary installation and fictional source.
Each CLI recorded two Send confirmations across the batch. No API-billed
route was selected.

| Installed Windows CLI | Actual Workbench evidence | Release gaps |
| --- | --- | --- |
| Grok 1.0.100 | The first signed-in Full-access turn completed and its vendor tree drained. The test stopped at a Trail projection error before it could check for a cited read (43.99 s). After correcting the projection, the remaining read-and-Stop run reopened the retained Trail with the recorded command exit and drained the vendor tree. The exact AIRK bridge ran under a vendor descendant and its pipe no longer existed while the console was still open (48.25 s). | The second turn settled as uncertain. The run did not establish active Stop or a cited AIRK read. No independent vendor tool-list observation was retained. |
| Antigravity 1.5.21 | Both signed-in Full-access turns admitted with the risk acknowledgement and Workbench children off. Stop produced terminal cancellation and a recorded command exit. The vendor tree drained and the exact retained Trail reopened (61.59 s). | The AIRK read turn returned failed. The exact bridge and its pipe were unobserved on both turns. The vendor tool list, a cited AIRK read and bridge revocation remain unqualified. |

The retained live logs under temp/d80 are live-grok-sibling.log,
live-grok-read-stop.log and live-agy-sibling.log. They contain fixed outcome
fields and harness errors. The Grok follow-up log recorded pipe disappearance
at settlement. Its Stop test failed, so that closure is not evidence of
revocation after a confirmed Stop. Workbench-managed child admission for these
adapters was refused by the native route test. Neither run verified an
enforced vendor-internal child limit. Grok requests --no-subagents.
Antigravity's own Native Full-access behavior remains vendor-controlled.

The native permission and adapter selection passed 36 tests, 579 filtered.
Exact commands, test counts and timing filenames are in
temp/d80/final-native.log. I2 and I3 Help projections each passed one
generation test, with 406 and 147 filtered respectively. Their retained
bytes matched the baseline after both projections were regenerated.
The warnings-denied Clippy command was
`cargo clippy --offline --locked --timings -p airkctl -p airk-cli --no-default-features --features airkctl/test-support,airk-cli/test-i4-fixture --lib --example i4_console --test combined_reads -- -D warnings`.
It passed in 48.85 s. The timing report is
cargo-timing-20261206T160146327Z-0140ad273f69a658.html. The initial selected
I4 Help integration tests refused their scratch/companion preconditions.
The final native Help checks cover generation and content independently of
those installed journeys.

The source is a candidate for security review. Decision 80 release
qualification remains open on the listed live gaps and integrated 6A.
Final Help generation passed 2 tests with 206 filtered in 75.416 s.
Help drift and deterministic adapter transports passed 23 tests with 592
filtered in 19.275 s, including the three required Python-backed ACP fake
client cases. Commands, Nextest run IDs and timings are in
temp/d80/final-help.log. The native Help pilot bytes matched their baseline.
The native catalog, shared Help manifest and sealed Admin assets carry
workbench-manage-agents and workbench-mcp. The generated CLI parser Help
reference matched its baseline. Node generation, Admin build and drift,
VS Code compile and 13 browser composer cases passed. The 6A harness passed
11 unit tests and the ACP receipt projection passed 2 unit tests. The full
installed 6A and private Edge 6A.7 journeys remain unrun on this candidate.

`cargo fmt --all -- --check` passed.
`pwsh -NoProfile -File scripts/check-repo.ps1` passed in 26.889 s over 5,166
public files, including AGENTS and CLAUDE equality. Workbench Help checked
367 mappings with four existing pending entries and no errors.
`git diff --check HEAD` passed before signing.

C: stayed above its 161,061,273,600-byte floor. The final native batch began
with 1,297,384,615,936 bytes free and a 15,032,385,536-byte reservation against
a measured prior rebuild peak of 9,393,754,939 bytes. The last Help batch began
with 1,281,519,652,864 bytes free and a 17,179,869,184-byte reservation against
an observed native-batch decrease of 13,971,480,576 bytes. Other seats'
reservations were unavailable to this worker. After compiler settlement
and receipt retention, this worker verified 8,447 incremental entries and
removed 6,478,179,082 bytes from its own incremental directory. It measured
1,280,099,991,552 bytes free after cleanup. The audit checked 1,689 recent
build and dependency files, 467 output parents, one Cargo cache database,
45 recently written Grok profile files and 22 Antigravity profile files.
The source-scratch sibling was empty after fixture shutdown.
### 6 December 2026 — Decision 80 private bridge follow-up

This round rebases Decision 80 onto 1709fdf5c1af72e7702dd24252f8cef9f96c892f,
including fc10edc94's recorded MCP refusals and custody checks. Windows
still reports TYAI\tdotn, the interactive and default owner with SID
S-1-5-21-3678370870-3858642417-826968105-1002.

Before any model calls, Invoke-Probe.ps1 started the installed Grok 1.0.100
and Antigravity 1.5.21 with their existing Workbench flags. Each received
ACP initialize v1 followed by session/new with one disposable stdio server.
The inert child was the verified Python executable at a verbatim Windows
path, running fake_client.py --mcp-discovery. Both clients opened a session,
started the server, initialized MCP, and requested tools/list. The owner
closed each job at its nine-second observation deadline and all observed
processes exited. No session/prompt was sent. The projected results and
marker files are in temp/wb-host-probe/d80-followup-grok-discovery and
temp/wb-host-probe/d80-followup-agy-discovery. This confirms vendor ACP
discovery with a controlled server.

The additional isolated I4 batch reserves at most two Grok prompts and one
Antigravity prompt through their existing subscriptions. One Grok prompt can
check the work and Stop after its acknowledged answer starts. The second is
available for a focused Stop witness if the combined check settles first.
Antigravity's prior Stop result stands, so its new prompt checks the bridge
and cited read. No API-billed route is authorized. The prompt sends only the
synthetic fixture query and approved standard Workbench content.
The signed diagnostic candidate is 56f34593ca451cd4c5a049ebeb5551daa8a6b0f1.
The Windows test images for its one-Send-per-client follow-up had these
SHA-256 values.

| Image | SHA-256 |
| --- | --- |
| i4_console.exe | 6cad41be298aacd78268e65e9e546649b978734763f10f84dd94da4344190dcb |
| airksvc.exe | 8a9910cbebb2bcd541c25f58f513c652cab237cf87dc4dd8ec83b0dafab0ab0d |
| combined_reads-130b892f1201e05e.exe | b967f5263b827ab7f1c09313ce6ae9644527b6a521d7adec08fbba7f7de873a5 |

The test invocation was
`combined_reads-130b892f1201e05e.exe --ignored --exact combined_reads::ui_review::decision_80_real_full_access_acp --nocapture`,
with AIRK_TEST_D80_ADAPTER and AIRK_TEST_D80_SCENARIO set as below.
A native find_code preflight returned the seeded api/probe.rs before either
spot call. The service, runtime, source and consent settings were isolated
from the installed AIRK and munarium.

| CLI and scenario | Result |
| --- | --- |
| Grok 1.0.100, read-stop | Passed in 50.87 s with 100 filtered. The actual guarded bridge served tools/list and the native Trail witnessed the cited find_code read. The operator Stop was submitted after ACP acknowledgement. The turn ended cancelled with stop status stopped, a recorded command exit, and no surviving observed member. The exact bridge pipe was gone while the owner remained open. Reopening the same Trail returned the same rows. |
| Antigravity 1.5.21, read | Failed in 44.90 s with 100 filtered. Workbench prepared the private descriptor for the confirmed turn, which ended failed. The projected ACP observations carried descriptor_sent without a prompt error code. The exact bridge, listing, a cited read and revocation were unobserved. The process tree drained and the retained Trail reopened. The previous active Stop pass stands. |

The receipts are temp/d80/followup-live-grok-read-stop.log and
temp/d80/followup-live-agy-read.log. Additional Antigravity probes used
the same flags and a controlled server. The client listed tools with the
verbatim working folder, passed the descriptor's fixture locator to the
server, and preserved the approved TEMP and TMP in the child. These probes
sent no model prompts. The exact Workbench launch still needs its own
witnesses.

Copilot's P1 cited eight lines in four locations in the e633d4762 ledger.
They record the human account, SID or an Orca worktree path. The coordinator
confirmed those belong in the ledger. The nine ACP receipts retain fixed
observations and the reviews found no raw ACP blobs in branch history.
P2 adds the exact per-client findings to bundled Help and Known Issues.
It records Grok's initial uncertainty and the later passed check. It leaves
Antigravity's claimed bridge lifetime unqualified.
The first exact Antigravity discovery-only run settled failed in 43.22 s.
The updated debug client for the final wire diagnosis has SHA-256
d0fc9651d05b04040f945540fb6bdcdebb8117e52db42f5c602f2a31ced32b68. It ran the same combined_reads invocation with
AIRK_TEST_D80_ADAPTER=agy and AIRK_TEST_D80_SCENARIO=discovery. The fixture
preflight attested that prompt submission was disabled. The final run
settled after 42.87 s with the ACP session/new descriptor flushed
to vendor stdin and no correlated reply before Workbench's startup timeout.
The projected receipt carried descriptor_sent and startup_timed_out, with
no bridge entry or successful listing. The fixture and observed job members
settled. The result locates the failure at actual ACP session creation.
The vendor's reason for the missing reply is unavailable. The inert server
controls establish that the installed CLI accepts the stdio entry, verbatim
Windows paths, the environment entry, and the inherited temporary directory.
No model prompt was sent in either discovery-only run. The final receipt
is temp/d80/followup-live-wire-agy-discovery.log.

The rebase and fixture checks passed warnings-denied Clippy in 59.02 s
across the matched pair and its combined_reads test target. The final
wire diagnostic passed warnings-denied Clippy on airkctl's library and
i4_console example in 10.14 s. Native Help generation passed 2 tests with
206 filtered and Help content and drift passed 17 with 191 filtered.
The shared Help manifest and sealed Admin assets were regenerated. Admin
build and asset drift passed, the native Help pilot bytes matched, and
the 6A harness passed 12 focused controls. The exact commands and timing
files are in temp/d80/followup-build-corrected.log,
temp/d80/followup-p2-build.log and temp/d80/followup-wire-build.log.
The current installed 6A release gate remains open for Antigravity.

C: started the rebased native batch with 1,325,223,120,896 bytes free.
Its largest observed decrease was 19,613,642,752 bytes, within the
21,474,836,480-byte reservation. The P2 batch started with
1,349,814,034,432 bytes free and showed a maximum observed decrease
of 3,610,820,608 bytes. The wire batch started with 1,347,609,669,632
bytes free and reserved 10,737,418,240 bytes. The floor is 161,061,273,600
bytes. The three owned incremental directories were audited and cleared
after each batch settled, reclaiming 5,996,522,150, 1,089,008,483 and
385,082,693 bytes of files respectively. C: had 1,345,748,074,496 bytes
free after the last cleanup. The identities and measured bytes are in
the audited cleanup receipts under temp/d80.
Final checked ownership covered 916 recent target files and 417 parents,
61 Grok profile files and 50 Antigravity profile files, plus the Cargo cache
database. The isolated source-scratch sibling was empty after teardown.
The final repository check and whitespace check passed. The repository
receipt is temp/d80/followup-final-repo-check.log.

### 6 December 2026 — Antigravity ACP descriptor comparison

The Windows replay uses the verified TYAI\tdotn account and SID
S-1-5-21-3678370870-3858642417-826968105-1002. The agreed comparison
has two guarded session setup attempts and a zero-model-call ceiling.
The same disposable I4 installation, indexed source, working directory,
normal Antigravity 1.5.21 profile, launch flags and risk acknowledgement
serve both attempts. The hold prevents model prompt submission. Only
session/new.mcpServers changes. The first attempt sends an empty array
and the second sends the real private AIRK stdio descriptor. The native
writer projects the actual flushed variant, correlated reply, startup
timeout, model prompt and bridge markers. Each process tree must settle
and the source snapshot must match. No vendor configuration is edited.
The existing combined_reads-130b892f1201e05e.exe ran
`--ignored --exact combined_reads::ui_review::decision_80_real_full_access_acp --nocapture`
with AIRK_TEST_D80_ADAPTER=agy and AIRK_TEST_D80_SCENARIO=discovery-compare.
The debug i4_console.exe SHA-256 was 668657c97daced93df0f7a28ca678d86bea3ccf7cddf631935c91f290d203bb5. The same
disposable pair served both replays in order.

| ACP session/new mcpServers | Actual stdin and vendor reply | Bridge and settlement |
| --- | --- | --- |
| Empty array | The actual write completed. The startup deadline elapsed before a correlated reply. | The observed vendor tree drained. |
| Exact AIRK stdio descriptor | The actual write completed, a correlated session/new reply arrived, and the verified fixture held the prompt after authenticating the session. | The exact guarded AIRK bridge entered and served tools/list. The no-prompt fixture later reached its normal watchdog and drained. |

The paired fixture passed in 68.81 s with 100 tests filtered and zero
model prompts. The terminal timeout in the AIRK arm followed session
admission and prompt hold. The empty arm timed out during session setup.
Both source snapshots were unchanged. The comparison establishes that
Antigravity 1.5.21 can complete ACP setup with the Workbench stdio
descriptor and use its guarded catalog on Windows. It does not resolve
what caused the previous session/new timeout. The comparison tested setup
and listing. A cited read and an endpoint revocation witness remain open.
The configuration-free receipt is temp/d80/agy-comparison-live.log.

The checked Rust 1.100.1 target recorded 1,357,948,383,232 free bytes at
admission and reserved 8,589,934,592 bytes against a 161,061,273,600 byte
floor. Clippy on airkctl's library and the debug example passed with
warnings denied in 9.55 s. The example built in 23.95 s. The dedicated
target's 379 incremental entries were audited and its 385,125,132 bytes
of incremental files were cleared after the compiler settled. C: had
1,357,630,095,360 bytes free after cleanup. Commands and timings are in
temp/d80/agy-comparison-build.log.
Native Help generation passed 2 tests with 206 filtered, followed by shared
Help and sealed Admin asset generation. All 12 harness controls passed.
The ownership audit checked 24 recent Antigravity files and nine parents.
The I4 scratch directory was empty. Repository and whitespace checks
passed. The receipts are temp/d80/agy-comparison-help.log,
temp/d80/agy-comparison-profile-audit.txt and
temp/d80/agy-comparison-repo-check.log.
### 6 December 2026 — Decision 80 on the rebased turn-scoped MCP branch

Decision 80 was first rebased onto provisional Decision 78 commit
ab873894e88c6acc4d43bd470197d965b660bf8b, based on 146e67d97.
It preserves the recording-generation revocation boundary and the
protected historical ledger prefix. The subsequent Decision 78 tip
bc8528fc1b18a892836d05f551fbe6b61e80a060 changes only the service and
combined-read tests. The checked Decision 80 source and generated
outputs matched byte-for-byte across that second rebase. The checkout
remains local pending the coordinator's approval to land.

The Windows run used the verified TYAI\tdotn account and owner SID
S-1-5-21-3678370870-3858642417-826968105-1002, with Rust 1.100.1 and an
isolated wb-agent-qual/target. Formatting, warnings-denied Clippy on the
airkctl library and debug example (52.79 s), 12 harness controls, and
2 receipt controls passed. The native adapter, endpoint, Help and
I2/I3 pilot batch ran 47 cases and passed 45 with 728 filtered. Two CLI
Help drift checks found that the parser emits citation snapshot and
scope resolve ahead of their generated reference. The authoritative
parser regenerated cli_commands.json and docs/cli-reference.md. The
two exact checks passed with generation disabled, each with 415 filtered.

The regenerated catalog exposed a missing Help mapping for citation
snapshot. Workbench Search now covers its saved-file hash check.
The final native Help generation and drift runs each passed four tests
with 205 filtered. Shared Help and sealed Admin assets were regenerated.
The Admin asset check passed. Workbench Help checked 368 mappings with
four pending entries and zero errors. Repository checks passed over
5,181 public files and whitespace passed. The logs are
temp/d80/provisional-ab873-rebase-checks.log,
temp/d80/provisional-ab873-cli-help-repair.log,
temp/d80/provisional-final-help-coverage.log and
temp/d80/provisional-final-coverage-repo-check.log.

C: started with 1,350,407,127,040 bytes free and a 25,769,803,776-byte
reservation above its 161,061,273,600-byte floor. The native checks
observed a 10,375,524,352-byte decrease between logged steps. The two Help
repair batches reserved 8,589,934,592 bytes each. The three owned
incremental batches reclaimed 4,481,563,697, 397,343,823 and 397,344,858
bytes after compiler settlement. C: had 1,351,060,324,352 bytes free
after the last cleanup. The output audit verified 271 recent target
files, 122 parents and the Cargo cache database. No new live agent
prompts ran on the rebased branch.

### 6 December 2026 — Antigravity single live read attempt

The paired discovery replay above qualified the Antigravity 1.5.21 ACP
setup and guarded tools/list route with the exact AIRK stdio descriptor.
The empty-list control independently reproduced a setup timeout. The
underlying cause of either startup timeout remains unknown.

The follow-up used Windows x64 and the verified TYAI\tdotn desktop and
default owner SID S-1-5-21-3678370870-3858642417-826968105-1002.
The worktree was wb-agent-qual on a9280071333cba2270641887157dcb44b95ad864
with the new debug projection and replay fixture. agy --version returned
1.5.21. The run used the existing sign-in and an isolated I4 installation,
fixture index, and source. It made no vendor profile configuration edits.
The operator had authorized one live attempt.

With AIRK_TEST_D80_ADAPTER=agy, AIRK_TEST_D80_SCENARIO=read-revoke, and
AIRK_TEST_I4_CONSOLE set to target/debug/examples/i4_console.exe, the test
ran target/debug/build/airk-cli/130b892f1201e05e/out/combined_reads-130b892f1201e05e.exe
with --ignored --exact combined_reads::ui_review::decision_80_real_full_access_acp
--nocapture. The preflight independently located the fictional API definition.
The configured prompt requested one find_code call and its fixture citation.
The intended revocation check would have replayed that call with the exact
copied locator while the console owner remained open.

| Image | SHA-256 |
| --- | --- |
| Native test | 02cf7bd8b28aa5329c8ba8401e59da92154ab715a0931cbd1d0c29164d73e225 |
| Debug console | 02ec0e29a34312425ab9f1b5fd830c53c1306d6927fcc0fa644340d92df95102 |
| Private service | b87850a1dca916ee232a0451e37a61497102af30530418601307af482f4ce3ec |

| Correlated ACP frame | Elapsed from fixture bind |
| --- | --- |
| initialize sent | 6,827 ms |
| initialize reply received | 7,138 ms |
| session/new with the AIRK descriptor sent | 7,139 ms |

The startup watchdog elapsed before a correlated session/new reply. The
console capture lasted 27,719 ms and recorded terminal failed with stopped
process status. Workbench stopped at ACP setup, before sending a model
prompt, with zero operator Stop requests. The guarded bridge, listing,
cited read, natural turn end and
transport revocation were unobserved in this attempt. There was no locator to
copy. The vendor process tree drained, the retained Trail reopened, and the
fixture source was unchanged. The native case failed in 48.52 s with 103
filtered. The single attempt was not retried. The earlier active Stop and
discovery listing passes stand.

The configuration-free projected receipt is
temp/d80/agy-live-read-revoke-projected.json. The native execution log is
temp/d80/agy-live-agy-read-revoke.log. The output retains frame kinds,
directions and times, along with the typed outcomes. It contains no ACP
payload or copied locator values.

Formatting passed. The first Clippy invocation found a missing test-only
Instant import. The corrected warnings-denied airkctl and airk-cli check
passed in 57.773 s. The example built in 73.520 s and Cargo produced the
combined_reads test and matching service in 95.484 s. The 12 harness tests
and two receipt tests passed. Commands are in temp/d80/agy-live-build-corrected.log
and temp/d80/agy-live-harness.log.

The corrected batch started with 1,344,178,769,920 free bytes on C:,
reserved 21,474,836,480 bytes above a 161,061,273,600-byte floor, and
observed a 6,787,506,176-byte decrease across its timed Cargo steps. The
target used Rust 1.100.1 with incremental compilation. The recursive cleanup
command was declined by the execution tool. After compilation settled, the
guarded per-entry cleanup reclaimed 3,558,350,681 bytes from 4,288 audited
owned incremental entries. Free space afterward was 1,339,878,916,096 bytes.
The build output audit verified 278 target files, 128 parents, and the Cargo
cache database.

All 17 selected Workbench ACP, evidence MCP and adapter tests passed in the
initial Help batch. That batch ran 34 cases with 591 filtered, and two Help
checks rejected the 2,156-byte workbench-mcp topic. The revised topic is
1,967 bytes. After the edit, Help generation passed two tests with 207
filtered and the drift and native Help suite passed 17 tests with 192
filtered. The I2 and I3 projection generators each passed their one test,
with 415 and 149 filtered respectively. The pilot payloads matched their
prior bytes. The shared Help catalog and sealed Admin assets were
regenerated, and the Admin asset drift check passed. The Help commands and
timings are in temp/d80/agy-live-help-checks.log and
temp/d80/agy-live-help-final.log. The repository and whitespace checks use
temp/d80/agy-live-repo-check.log and git diff --cached --check.

The Help batches used the same target, incremental setting and 150 GiB
floor. Their C: admission readings were 1,336,579,342,336 and
1,337,533,517,824 bytes free, each with a 21,474,836,480-byte reservation.
The greatest logged decreases were 1,895,067,648 and 3,362,406,400 bytes
respectively. The verified per-entry cleanups reclaimed 2,014,406,285 and
2,427,175,148 bytes. The final audit verified 4,223 target outputs,
113 parents and the Cargo cache database. C: had 1,336,658,485,248 bytes
free after the final cleanup.

### 6 December 2026 — Antigravity ACP startup timing and 45-second budget

In the previous Windows receipts, the guarded AIRK comparison reached
Antigravity's session-served marker 3.316 s after session/new. Workbench
confirmed the session reply. The most recent timed-out runs logged
13.923 s for AIRK discovery, 13.617 s for the empty-list control and
13.728 s for the single live AIRK read attempt. These are last vendor
log times from session/new. None is an exact Workbench cutoff timestamp.
The previous host measured its 15 s deadline from Send admission.

A read-only inspection of the documented vendor ACP logs showed that
each fresh worker received session/new 0.160–0.353 s after the front
process received it. The failing workers logged token-cache refresh
warnings at about 0.016 s, 5.5 s and 11 s after the worker received
session/new. The successful worker logged them at 0.016 s, 0.038 s and
0.083 s and entered backend creation at 0.088 s, compared with
11.001–11.291 s in the failures. The success followed the empty-list
attempt by 26.4 s. Cache state and the underlying reason for the retry
delay remain unverified. The read-only inspection retained no vendor
log payloads or configuration.

Workbench now gives Antigravity 45 s from admission and retains the
15 s startup limits for Grok and Copilot. The host applies the deadline
before processing startup replies, shows Starting Antigravity... in the
console and web during session setup, and reports
workbench_antigravity_startup_timeout if setup expires before the prompt.
A ready Antigravity session starts the ordinary 15 s prompt
acknowledgement budget. The authorized live qualification budget is one
Windows Full-access attempt on the disposable I4 fixture.

#### Single Windows Full-access follow-up

The matched debug I4 pair ran as TYAI\tdotn with desktop and default owner
SID S-1-5-21-3678370870-3858642417-826968105-1002 on Windows x64. The
wb-agent-qual worktree was based on 008ef44f538a324c06458695ec8b63ed19dcd98f.
The installed Antigravity executable was unchanged since the 1.5.21 version
probe. The run used its existing sign-in, a fresh disposable install and the
fictional indexed source. Workbench used Full access after acknowledging
risk in the fixture. The preflight found the fixture definition, and the
confirmed turn sent one prompt requesting the exact find_code arguments.

With AIRK_TEST_D80_ADAPTER=agy, AIRK_TEST_D80_SCENARIO=read-revoke and
AIRK_TEST_I4_CONSOLE set to target/debug/examples/i4_console.exe, the test
ran target/debug/build/airk-cli/130b892f1201e05e/out/combined_reads-130b892f1201e05e.exe
with --ignored --exact combined_reads::ui_review::decision_80_real_full_access_acp
--nocapture.

| Image | SHA-256 |
| --- | --- |
| Native test | c8ca92a87ece5bdf3b46ce59b8365f191ae8596e5d37dbf7bc1c1b9ccd5763d6 |
| Debug console | c876416bc3cf889860808959be686bcbe62f8e66af8fca958cb65fc02e1cebc6 |
| Private service | e9f1130e57e190193cd6cc67e0bfb01e5caf082be1c60fd65258f95a53466fcc |

| Correlated ACP frame | Elapsed from fixture bind |
| --- | --- |
| initialize sent | 6,626 ms |
| initialize reply received | 6,849 ms |
| session/new with the AIRK descriptor sent | 6,850 ms |
| session/new reply received | 23,642 ms |
| session/prompt sent | 23,644 ms |

The 16,792 ms session/new round trip exceeded the former 15 s admission
budget and completed within the 45 s budget. The console displayed
Starting Antigravity... before the reply. The exact AIRK stdio bridge entered
and served tools/list. The retained Trail records a completed find_code
call with the cited api/probe.rs fixture path and the exact selected index.
The native tool endpoint requires membership in the guarded turn job before
it accepts the request or returns its result. The Trail reopened with the
same data and the fixture source was unchanged.

Workbench observed neither a correlated ACP prompt reply nor a qualifying
acknowledgement within 15 s. It reported an uncertain outcome
with vendor_ack_missing and stopped process status. The vendor process tree
drained. Natural turn completion and copied-locator revocation remain open.
The locator witness also required the foreground console PID even though
the private owner child creates the pipe. After the sole live attempt, the
fixture was corrected to verify that owner process and its ancestry. The
Windows regression exercises the corrected witness without a vendor call.
The live receipt had no copied locator, and the relay replay did not run.

The native case failed its complete-read-revocation assertion in 65.63 s
with 103 tests filtered. The console capture took 45.536 s including
preparation, the turn and teardown. The single authorized live attempt
ended with that result. Its projected diagnostics are retained at
temp/d80/agy-45-projected.json, and the invocation and image hashes are in
temp/d80/agy-45-live-agy-read-revoke.log. No raw ACP payload, vendor
configuration or locator is retained in the projection.

#### Landed Decision 80 base

The coordinator identified landed base 154a171e73251c0a6ed6bc93be1cb585fac25692
after the single live attempt above had finished. The startup change and
fixture corrections were transplanted onto that base. Comparing 008ef44f5
with 154a171e7 showed the same native Workbench host, ACP, pipe and service
recording sources. The intervening console harness adds a confirmed-Send
timestamp. It also ships other changes to the integrated suite, Help and
Admin assets. The live receipt identifies the original source and binary
hashes. Landed-base validation remains a distinct check.

On the landed base, formatting and warnings-denied Clippy passed. The
selected native suite passed 36 tests with 591 filtered, including both
injected-clock tests and the Help drift checks. Native Help generation
passed two tests with 207 filtered. I2 and I3 each passed their generation
test, with 417 and 149 filtered respectively. The retained semantic
projection matched its previous bytes. The shared Help manifest and Admin
assets were regenerated and the Admin check passed. The earlier web
projection suite passed 16 tests. The landed harness passed 14 cases
including the copied-locator witness and two receipt controls also passed.
The repository check covered 5,183 public files and found zero Help mapping
errors. The new debug console and combined_reads executable were built
offline from the landed base in 26.430 s and 135.385 s respectively. Their
build and test commands are in temp/d80/agy-45-landed-base-checks.log.
This validation submitted zero provider prompts.

The first warnings-denied check on the prior base passed. Its subsequent
unit compile found that Terminal does not implement PartialEq. The test
assertions now match the enum variants. The corrected fixture build, its
inputs and the landed checks are recorded in temp/d80/agy-45-build-final.log
and temp/d80/agy-45-landed-base-checks.log.

The landed batch used the human-owned wb-agent-qual/target with
incremental compilation and Rust 1.100.1. It started with
1,344,157,556,736 free bytes on C:, reserving 21,474,836,480 bytes above
the 161,061,273,600-byte floor. The checkpoint raised its reservation to
32,212,254,720 bytes before the remaining native builds. Other seats'
reservations were unavailable. The largest decrease between logged
checkpoints and the admission reading was 15,763,169,280 bytes. The final
audit verified 12,817 target files, 396 parents and the Cargo cache
database. After compiler settlement the verified per-entry cleanup
reclaimed 9,640,048,086 bytes from 12,365 owned incremental entries.
C: had 1,337,451,266,048 free bytes after that cleanup.

### 6 December 2026 — Antigravity tool progress and prompt acknowledgement

The previous projected receipt contained a flushed session/prompt at
23,644 ms from fixture bind and no correlated reply. Workbench accepts
same-session answer text, a permission request it can present, or the
correlated prompt outcome as acknowledgement. ACP v1 expects a reply to
the original session/prompt with stopReason end_turn for natural completion.
The retained run lost its link after the 15 s prompt acknowledgement
deadline and reported vendor_ack_missing, even though the guarded bridge
had served the cited read.

Read-only inspection of the documented ACP worker log for that exact run
found session/prompt received at 11:15:13.384515 and a tool update reported
at 11:15:14.366907 local time, 0.982 s later. The vendor log showed no
turn-end entry or prompt response. The log reports progress without
retaining its wire frame. The Workbench ACP adapter ignored tool updates,
so real tool work before answer text could leave the prompt unacknowledged.
Workbench now acknowledges same-session Antigravity tool progress with a
valid tool call ID after the prompt was fenced. Only the correlated
end_turn can complete the turn. Neither timeout budget changes.

The starting source is 49dd691268adacf3c844370be5bf0d591c6965e8, on
154a171e73251c0a6ed6bc93be1cb585fac25692. The coordinator authorized one
additional Windows Full-access turn on the isolated fixture after this
inspection and the associated regression. Its private artifact inputs
are rebuilt with this correction. No vendor log payload or profile data
was copied during the inspection.

The acknowledgement regression accepts tool_call and tool_call_update
for the fenced session, ignores a foreign session and an empty tool call
ID, and keeps the turn open on tool activity. A response with the wrong
prompt ID leaves it open. The matching end_turn response completes it.
The ACP prompt and tool-call rules are documented in the
[ACP v1 prompt turn](https://agentclientprotocol.com/protocol/v1/prompt-turn)
and [tool calls](https://agentclientprotocol.com/protocol/v1/tool-calls).

#### Landed-base live completion and transport revocation

The authorized additional turn ran on Windows x64 as TYAI\tdotn with
desktop and token owner SID S-1-5-21-3678370870-3858642417-826968105-1002.
The source started at 49dd691268adacf3c844370be5bf0d591c6965e8 on the
landed Decision 80 base, with the tool-progress correction above. The
test used the matched disposable I4 installation, fictional source,
existing Antigravity 1.5.21 sign-in and one Full-access prompt after risk
acknowledgement. It used the 45 s startup and 15 s prompt acknowledgement
budgets.

With AIRK_TEST_D80_ADAPTER=agy, AIRK_TEST_D80_SCENARIO=read-revoke and
AIRK_TEST_I4_CONSOLE set to target/debug/examples/i4_console.exe, the
invocation was target/debug/build/airk-cli/130b892f1201e05e/out/combined_reads-130b892f1201e05e.exe
--ignored --exact combined_reads::ui_review::decision_80_real_full_access_acp
--nocapture.

| Image | SHA-256 |
| --- | --- |
| Native test | 8bd8520648380768694039e2c2b7ca84faa2622e6c86e2838665368384a0fc9a |
| Debug console | fc9bf5f4edbb247818cb32c0b6a49b32cfb52b387fc8f2b1ae7921c9e071f370 |
| Private service | 8d61ed5776b944e0a3cc6d0b00b102ecbc3c40fb2b87733a3b21a22f98a03f9f |

| Correlated ACP frame | Elapsed from fixture bind |
| --- | --- |
| initialize sent | 5,526 ms |
| initialize reply received | 5,713 ms |
| session/new with the AIRK descriptor sent | 5,714 ms |
| session/new reply received | 22,152 ms |
| session/prompt sent | 22,153 ms |
| session/prompt reply received | 30,840 ms |

The console displayed Starting Antigravity... while opening the session.
The session/new round trip took 16,438 ms. The guarded AIRK bridge started,
served tools/list and returned a cited find_code read. The retained Trail
contains api/probe.rs on the selected index and reopened with the same
data. Workbench recorded a same-session tool-progress acknowledgement.
The correlated prompt reply carried end_turn after 8,687 ms. The turn
settled completed with stopped process status and the vendor tree drained.
There was no operator Stop request and the fixture source was unchanged.

The fixture copied the locator from the exact bridge while its private
owner was identifiable, then replayed it after the turn ended and before
closing the foreground console. Windows returned ERROR_FILE_NOT_FOUND
(2) when opening the pipe. The relay exited 1 with zero stdout bytes.
The second bridge-entered marker belongs to the local copied-locator
replay. The fixture observed no surviving vendor process. Natural
completion, cited retrieval and copied-locator transport revocation
passed in this Windows turn.

The native case passed in 58.66 s with 103 filtered. The console capture
took 38.060 s, including teardown and the local replay. This was the only
additional subscription turn. The configuration-free projection is
temp/d80/agy-progress-projected.json. Exact launch details and image hashes
are in temp/d80/agy-progress-live-agy-read-revoke.log. No raw ACP frame,
vendor configuration or copied locator is retained in the projection.

Formatting and warnings-denied Clippy passed. The focused native gates
passed 20 tests with 399 filtered, and the Windows harness passed 14
tests. The console and native test images built in 24.059 s and 40.673 s
respectively. The C: Rust batch began with 1,334,036,856,832 free bytes,
a 21,474,836,480-byte reservation and a 161,061,273,600-byte floor. The
native output audit checked 1,273 files, 72 parents and the Cargo cache
database. Per-entry cleanup after compiler settlement reclaimed
1,473,181,320 bytes from 1,194 owned incremental entries. C: had
1,333,195,907,072 free bytes afterward. The exact build and harness
commands are retained in temp/d80/agy-progress-build-checked.log and
temp/d80/agy-progress-harness.log.

The final Help generation passed two tests with 207 filtered. Help drift
and content checks passed 17 with 192 filtered. The I2 and I3 projection
generators each passed their selected test, with 418 and 149 filtered
respectively. The semantic projection matched its previous bytes. The
shared Help manifest and Admin assets were regenerated and the sealed
asset check passed. The repository check covered 5,183 public files and
found zero Help map errors. Exact commands, disk observations and timings
are in temp/d80/agy-progress-help.log and
temp/d80/agy-progress-repo-check.log.

The Help batch began with 1,331,415,973,888 free bytes on C: and a
21,474,836,480-byte reservation. The largest decrease between logged
checkpoints and admission was 1,866,752,000 bytes. The audit verified 2,638
output files, 77 parents and the Cargo cache database. After the compiler
settled, the verified per-entry cleanup reclaimed 1,608,763,686 bytes
from 2,556 incremental entries. Free space afterward was
1,331,137,662,976 bytes.
## 6 December 2026 · Decision 81 adapter inventory and validation reservation

This branch started at `e5291f222` on `tylerje/wb-integ` in Orca child
`wb-agent-prompts`. The interactive Explorer, shell and default file owner in
session 1 were `TYAI\tdotn` (`S-1-5-21-3678370870-3858642417-826968105-1002`).
The checkout and Git worktree metadata audit verified 6,001 child paths.
A binding could not be discovered through AIRK MCP in this dispatch.

| Agent | Decisions, failures and relay |
| --- | --- |
| Claude Code | Terminal workspace trust and account sign-in. Stream JSON relays supported tool approvals, including a plan exit request when offered. Authentication, usage and invalid settings are CLI or control-stream diagnostics. [Headless](https://code.claude.com/docs/en/headless) · [Troubleshooting](https://code.claude.com/docs/en/troubleshooting) |
| Codex | Terminal workspace and hook trust. App Server exposes command and file approvals, dedicated account and usage services, settings warnings and failed turn diagnostics. Workbench relays a scoped offered approval and directs the user to the CLI for account and configuration recovery. [App Server](https://learn.chatgpt.com/docs/app-server) |
| Copilot | The interactive CLI offers one-session trust, remembered trust or refusal. Sign-in, entitlement, usage and configuration can fail. ACP exposes tool permission requests and no documented folder trust reply. Decision 78 owns explicit trust and ambiguous folder-access startup classifications. Decision 81 gathers the diagnostic from silent protocol exits. [CLI](https://docs.github.com/en/copilot/how-tos/copilot-cli/use-copilot-cli/overview) · [ACP](https://docs.github.com/en/copilot/reference/copilot-cli-reference/acp-server) |
| Grok | The terminal handles project plugin trust, sign-in, usage, configuration and plan review. Vendor ACP can relay a tool prompt when one is emitted. Decision 80 limits Workbench to Full access. [Agent mode](https://github.com/xai-org/grok-build/blob/main/crates/codegen/xai-grok-pager/docs/user-guide/15-agent-mode.md) · [Permissions](https://github.com/xai-org/grok-build/blob/main/crates/codegen/xai-grok-pager/docs/user-guide/22-permissions-and-safety.md) |
| Antigravity | The terminal handles account, settings, and plan review. ACP can relay an emitted permission request and report required authentication and other failures. Decision 80 limits Workbench to Full access. [ACP](https://antigravity.google/docs/ide/extensions/acp/) · [Settings](https://antigravity.google/docs/settings) |

The free help probes used redirected pipes and no model prompt. All exited 0.
The token for each child was observed by PID with SID
`S-1-5-21-3678370870-3858642417-826968105-1002`.

| Command | PID | Elapsed |
| --- | ---: | ---: |
| `claude --help` | 137956 | 244 ms |
| `codex --help` | 107512 | 316 ms |
| `copilot --help` | 140536 | 159 ms |
| `grok --help` | 26928 | 48 ms |
| `agy acp --help` | 35196 | 215 ms |
| `grok acp --help` | 144136 | 43 ms |
| `codex app-server --help` | 146872 | 51 ms |

The child uses its own C: `target`. Initial C: free space was
1,315,935,522,816 bytes. This seat reserves 32 GiB against the 150 GiB
operating floor for a representative cold batch, including the target,
temporary children and the Cargo cache database. Other seats' separately
managed reservations are outside this allocation. The prior focused Windows
batch reached about 3.0 GB of target output. The cold batch measures growth
before scheduling wider work.


### Decision 81 validation

The workbench host now projects screened agent feedback into the live turn,
retains the vendor's eligible approval text and labels, and records the
decision stages through the attested recording connection. Retry prepares a
new preview. A separate Send starts the agent. The Windows fixtures cover
folder trust, permission, sign-in, usage limits, configuration failure and
silent exit. The service fixture reopened request and resolution rows with
the same decision ID under outline capture.

| Check | Observed result |
| --- | --- |
| Warnings-denied Clippy | Passed for airkctl, airk-core, airk-ipc, airk-service and airk-mcp with all targets, no default features, locked and offline. Elapsed 2m 47.485s. Report `cargo-timing-20261206T163218092Z-8d0957227dcff5cf.html`. |
| Native adapters and console | 9 adapter tests passed, 394 skipped. 27 console tests passed, 376 skipped. |
| Native contracts and service | 12 retained contract tests passed. 12 service recording and browser-route tests passed, 1,104 skipped. |
| Help and projections | 26 Help tests passed, 182 skipped. Native Help, I2/I3 pilot and contract schema emitters passed. The shared Help manifest SHA-256 is `de168dcdfdc43ae754a6b0dfa9be405cd02355a213f3d140f54de18259121126`. |
| Browser and editor | 12 Workbench Edge tests passed. The composer also passed its earlier focused run. Admin typecheck and sealed assets passed. The editor compiled with a CSS `@import` warning from its shared Admin stylesheet. |
| Boundary follow-up | Kept the decision enums with the Core trail owner and the secret check in the recording service. Four focused tests passed on the final Rust sources (I2, I3 and Workbench read schema drift plus recorded decision delivery), 2,000 skipped. The full boundary checker reports four base orphans and base module-cycle findings. The live module-cycle components matched the dispatch base in all 19 library crates. |

Cargo used the child worktree's `target`, with incremental enabled for
Clippy and disabled for generation and test batches. The exact workspace
commands, Cargo timing paths, elapsed times, test counts and free-space
observations are in the private `target/receipts` logs. The observed C:
free space stayed above the 150 GiB floor. Before cleanup, verified
`target/debug/incremental` held 507 entries and 1,394,543,146 logical
bytes. The command policy rejected recursive removal and the subsequent
checked removal of individual entries. That directory remains in the
seat's target. The subsequent batches created no incremental output.

The security review includes the I1 decision-reporting payload, the
versioned trail rows, the credential screen and the owner-bound permission
choices. Decision 78's Copilot refusal commit `1709fdf5c` and its trail
versions overlap this work in the ACP startup path, the trail discriminator
and the generated projections. The combined source needs to retain both
Copilot codes and the trail schemas for both decisions, then regenerate the
Help and contract projections before integration qualification.


The repository check passed for 5,174 public files, including the identical
AGENTS and CLAUDE instructions. The settlement audit found 13,323
human-owned target entries (9,733,728,500 logical bytes), no live seat
compiler or Edge writer, and zero retained Edge profiles. C: had
1,346,190,057,472 bytes free at that audit.

### Decision 81 security review corrections

The shared diagnostic screen withholds short credential assignments,
including `token: abc123`, mixed-case cookie and session-ID fields, and JSON
values. Prompt titles, option labels, diagnostic snapshots and the native
trail writer use that screen. Stops and vendor-cleared requests retain an
expired outcome with no answer. The decoder refuses an answered outcome
with no recognized choice.

Warnings-denied Clippy passed for airk-core, airkctl and airk-service with
all targets, no default features, and the locked offline inputs. It took
1m 48.478s. Nextest passed 19 selected tests and skipped 1,941, including
the short credential, full-text trail, Stop and Codex vendor-clear cases.
The Nextest batch took 2m 42.683s. The timing files are
`cargo-timing-20261206T171148436Z-8d0957227dcff5cf.html` and
`cargo-timing-20261206T171340914Z-8d0957227dcff5cf.html`.
`check-repo` passed for 5,173 public files. The commands and counts are in
`target/receipts/decision81-review-fixes.log` in this seat's worktree.

The 32 GiB seat reservation included 9,733,738,028 logical bytes of existing
target output. C: held 1,352,383,926,272 free bytes at admission and
1,349,948,153,856 at the last test receipt, above the 150 GiB floor.
Incremental compilation was off. The earlier incremental directory remains
subject to the recorded cleanup restriction. The rebase uses the landed
Decision 78 head supplied by the coordinator.

### Decision 81 selective diagnostic redaction

The diagnostic screen masks credential values and keeps ordinary guidance and
links. Prompt labels use the same screen. The Workbench decision trail writer
keeps screened text when scope and capture allow it. The coordinator ruled
that streamed answers stay outside Decision 81 and deferred broader screening
of general full-text trail statements.

The fixed cases preserve the provider login URL and password-manager guidance,
mask the short assignment and the credential-bearing URL, and exercise the
same behavior through native prompt and trail delivery. Warnings-denied
Clippy passed in 1m 38.194s. Nextest passed 14 selected tests with 1,947
skipped in 2m 28.915s. `check-repo` passed for 5,173 public files. The
commands and selections are in `target/receipts/decision81-selective-redaction.log`.
The Cargo timing reports are `cargo-timing-20261206T173021420Z-8d0957227dcff5cf.html`
and `cargo-timing-20261206T173201167Z-8d0957227dcff5cf.html`.

The 32 GiB seat reservation covered the existing 9,841,966,585 logical bytes
of target output and this batch. C: had 1,350,669,680,640 free bytes at entry
and 1,349,743,456,256 at the final test receipt. Incremental compilation was
off. The rebase remains pending the coordinator's landed Decision 78 head.

### Decision 81 credential headers and standalone values

The last redaction review restored value masking for delimiter-free credential
phrases and opaque identifiers of at least 40 characters that contain a digit.
The diagnostic screen also masks complete credential header values, including
Digest parameters, and multi-word unquoted assignments. Fixed cases preserve
password-manager guidance and the text after a credential field. The existing
retained-trail path fence still withholds text containing ordinary URLs. The
coordinator deferred that display loss for separate follow-up.

Warnings-denied Core Clippy passed in 40.489s. Nextest ran the selected cases
once and passed all 14, with 1,947 skipped, in 2m 36.191s. The exact commands
and results are in `target/receipts/decision81-header-and-standalone-redaction.log`.
Cargo timing receipts were `cargo-timing-20261206T174534567Z-8d0957227dcff5cf.html`
and `cargo-timing-20261206T174617725Z-8d0957227dcff5cf.html`.
The repository check passed for 5,173 public files.

The seat reserved 32 GiB, including 9,847,626,427 existing logical target
bytes. C: had 1,337,217,970,176 bytes free at reservation and
1,336,347,525,120 bytes free at the last test receipt. Incremental compilation
was off. The rebase remains pending the coordinator's landed Decision 78 head.

### Decision 81 closing redaction review

The diagnostic screen masks standalone token, credential, secret, client
secret, passphrase, PIN and auth code values. Credential fields include
comma-bearing values and scheme parameters. The fixed cases preserve the
password-manager guidance, later independent fields and retry instructions.

Warnings-denied Core Clippy passed in 35.291s. Ten cases passed in the initial
Nextest selection. Four adapter cases stopped before launch because the
fixture interpreter was absent from the test environment. Those four ran once
with the audited interpreter and passed in 1.148s. The two Nextest run IDs are
8f420bb1-ecf9-48c7-ac0b-af015756d64f and
b0e1ec37-3b20-4e63-a6ee-548a8dafb6d4. The commands and Cargo timing paths are
in target/receipts/decision81-complete-credential-fields.log. Formatting,
the repository check and the whitespace check passed.

The seat reserved 32 GiB, with 9,891,096,295 logical target bytes at admission.
C: had 1,350,073,368,576 bytes free at the start and 1,350,044,553,216 at the
final test receipt. Incremental compilation was off.

### Decision 81 rebase and validation

The signed Decision 81 series was rebased first onto Decision 78 and then onto
154a171e7, which also includes Decision 80. The Copilot-specific refusals
precede generic ACP feedback. The native retained reader decodes versions 3,
4 and 5. The shared activity view can display refused MCP reads alongside
permission expiry with no answer. The rebase preserved the Decision 80 ACP
observations and regenerated the Help, TypeScript and Admin projections.

The native generator batch passed eight checks. All 30 Edge and renderer
tests passed, and the browser harness retained its 507-byte job receipt with
no browser profiles. The repository check passed for 5,183 public files.
Warnings-denied Clippy passed in 1m 46.258s. Nextest selected 115 cases and
passed 114 with 2,291 filtered. The remaining case expected the pre-Decision 81
bare sign-in refusal. The host now preserves the vendor message and exposes
the original refusal code in the typed feedback. The fixture asserts both
and checks the packet fence and private error data. The focused case passed
after that correction and warnings-denied Clippy passed in 30.812s. The
native run IDs are ff4af623-bc7a-4f22-bfdc-be0f3418a79d and
25215aa8-d109-4049-8af4-bee2f470ce75. Both used the verified console Python
and the owned deterministic fixture interpreter.

Commands, elapsed times, Cargo timing paths and test counts are retained
under target/receipts/decision81-final-*.log. The target was this worktree's
target directory with incremental compilation off. The seat reserved 32 GiB.
The target measured 11,264,320,483 logical bytes at batch admission and
11,869,354,472 afterward. C: had 1,341,800,984,576 free bytes at admission and
1,331,555,807,232 on the final disk audit. The execution policy rejected the
requested bounded removal of target/debug/incremental before the checked
PowerShell could start. A read-only audit verified 1,394,543,146 logical
bytes remaining under the human SID.

### Decision 81 landing regressions

Candidate 3e07b726e passed its native packet fixtures but widened the packet
detector. The diagnostic alias for plural token names matched the public
SessionMap fields budget_tokens and approximate_tokens. The packet detector
now uses its original key list and suffixes. Agent diagnostics and prompt
labels continue to use the Decision 81 value mask.

The project-free I4 Help fixture had a stale commands page boundary. An
independent count of the parser catalog found 166 public paths at 79089cc8b
and 168 after citation snapshot and scope resolve were added in the catalog
regeneration 3f9c47c7d. The introduction and blank line give 170 lines.

The selected I4 Help case and eight packet vectors passed in Nextest
aefacd45-7c6c-48b4-8b2c-8488504e818d with 102 filtered. The impact case
stopped at fixture setup. Native Temp inherited foreign write grants, so the
case ran in the verified owner-private checkout sibling. Nextest
4543adc5-70b4-4e8c-87f8-13e84267a5dd passed the impact case with 111 filtered
and recorded matching frozen packet bytes and digest in the console preview.
Both runs used the audited AIRK_TEST_UI_PYTHON and the matching debug client.
Scoped Clippy passed with warnings denied in 1m 40.249s and check-repo passed
for 5,182 public files. Commands, Cargo timing files and the companion digest
are recorded in target/receipts/decision81-packet-and-help-landing.log.

The verified Windows seat reserved 32 GiB. At the first admission, C: had
1,321,044,791,296 free bytes and the target held 10,474,811,326 logical bytes.
The final audit observed 1,327,322,337,280 free bytes and 12,659,401,501
logical target bytes. Incremental compilation was off and no fixture output
remained in the checkout sibling.

### Decision 81 permission resolution decoding

The endpoint case passed on 154a171e7 and failed on cbf22fceb. The landed
permission resolution event had an optional free-form choice_id, so the
I3 stream decoder accepted the fixture's synthetic private answer. The
decoder accepts the closed native presentation choices allow and deny.
The original rejection assertion remains and the fixture now round-trips
both legitimate values. The event type supplies both I2 and I3 projections.

Nextest observed one failure at cbf22fceb in
f5f87901-d30d-4212-a9dc-ffe519795205 and one pass at 154a171e7 in
7d8056a3-d402-4b61-9fe4-406aae76461f, with 41 cases filtered on each revision.
The fix is based on 780b7aae5. Both schema generation cases passed before
the TypeScript projections were regenerated. All 42 endpoint tests and
eight packet vectors passed in 2fc0eeb5-b4ca-43ee-97fe-694091480c5e.
Warnings-denied Clippy, both TypeScript checks, check-repo and whitespace
checks passed. Receipts and timing paths are under
target/receipts/decision81-endpoint-*.log in this seat's worktree.

The seat used the verified human SID and reserved 32 GiB with incremental
compilation off. C had 1,324,584,755,200 bytes free at the comparison
admission. The checked target held 12,659,401,569 logical bytes at admission.
The final audit observed 13,322,766,895 logical target bytes and 1,323,137,290,240 free bytes on C.
### Copilot folder trust steps

Workbench now explains Copilot folder trust as numbered steps with an exact
command. Copilot shows "Confirm folder trust" only in its own terminal, and in
ACP mode it refuses, so Workbench cannot relay the choice. The steps are: run
the command, choose "Yes, and remember this folder for future sessions", exit
Copilot and retry. The unverified startup case adds a sign-in step.

Decisions. The user decided on 6 December 2026 that Workbench does not pass
Copilot's --trust-folder, because it activates the folder's hooks, MCP servers
and plugin settings. Folder trust stays the user's one-time choice. The
coordinator approved, as a contract decision under decision 81, optional
`steps` and `command` fields on `WorkbenchAgentFailure`. The command is
display-only, is built only by `copilot_trust::open_command`, and every step
passes the decision 81 display redactor. The failure is a live projection;
the trail records only reason and message, so the new fields are not
persisted.

Quoting. PowerShell uses `Set-Location -LiteralPath '<folder>'; copilot`
with single quotes doubled. POSIX uses `cd '<folder>' && copilot` with `'\''`.
Control characters, PowerShell typographic quotes, relative POSIX paths,
overlong paths and text the redactor would alter produce a plain instruction
instead of a command. Marked for security review.

Validation, local Windows only, branch prep/copilot-trust-steps from
cbf22fceb in its own worktree target with incremental on. Scoped Clippy with
warnings denied passed for airk-core, airkctl and airk-endpoint in 1m 15s.
`cargo test -p airkctl --lib` filtered to copilot_trust, acp::,
workbench::host, workbench_console and contract_schema: 80 passed, 13
ignored. airk-mcp Help tests: 26 passed after Help generation. I2 and I3
schemas, TypeScript (drift check clean), the trust cases fixture, Help
content, the shared Help manifest and the Admin assets were regenerated.
check-workbench-help passed 368 mappings with 4 pending. Edge:
workbenchSearch.dom 12 of 12 passed, including the three trust cases and
the exact Copy; other Workbench Admin tests 51 of 51 passed.

Pre-existing failure, not changed here:
`admin_contract::workbench_events::cases::draft_event_requests_refuse_cross_plane_and_secret_fields`
fails at cases.rs:384 on cbf22fceb with this change stashed. A
permission_resolved event carrying choice_id decodes instead of being refused.

Disk: C: had 1,323,015,008,256 free bytes with this target at 5,993,486,805
bytes; the incremental cache is removed after the commit.
## 6 December 2026 · Decision 82 multi-index transfer proposal

The [portable v3 proposal](record-transfer-v3-proposal.md) records the proposed
bundle and archive contracts, source and destination scope checks, replay
and compatibility for coordinator approval. Source, fixtures and runtime
checks are pending approval. The worker branch is `prep/record-transfer`
at base `50cb6ef9e449afe0078085a91b7a3542482b810f` before the proposal.
Decisions 57, 58, 63 and 69 were reviewed with decision 82 at `60e0608c4`.

The active Windows user, shell and Orca default owner matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
The checkout audit covered 6,005 files and directories. Before checkout
C: had 1,338,019,983,360 bytes free and D: had 1,954,188,840,960. The
checkout allowance was 1 GiB above each decision 39 floor. The proposal
created no Cargo target, made no paid calls and used no installed AIRK.
AIRK MCP was unavailable. The proposal-only repository check
(`pwsh -NoProfile -File scripts/check-repo.ps1`, 54.60 seconds) passed
for 5,176 public files. It supplies no runtime evidence.

The coordinator approved `04ca3377d` as the recorded Decision 82 transfer
contract for portable `/3` and private import-store `/3`. The approved scope
withholds the whole body when a citation falls outside the source scope. The
first committed multi-index import upgrades the archive marker one way. An
older build refuses the upgraded archive. No installed archive migration is
needed for this release.

Windows validation used Rust 1.100.1 and Nextest 0.9.148 on the isolated
`temp/record-transfer-build/target`. Cargo used `--timings`, four jobs and
`CARGO_INCREMENTAL=0`. The worker allowed up to 60 GiB on C:. Before the
first batch C: had 1,342,237,433,856 bytes free and D: had
1,954,180,935,680. The client, service and browser ran only in disposable
fixtures. No paid calls ran.

- Core, Store and native Help passed all 16 selected tests, with 1,484
  filtered in 124.74 seconds. Nextest run
  `ad04ddcd-c22f-4500-b244-4ffbf3958bcc`. The retained log is
  `core-store-help-fixed.log` and the timing report is
  `cargo-timing-20261206T183108683Z-1884465a081790d0.html`. The literal
  fixture passed the legacy version gate refusal, complete and
  narrowed export, marker rollback and preservation of earlier bytes.
- Warnings-denied Clippy passed for Core, Store, Service, Client and
  CLI libraries/tests with the I4 fixture feature in 116.30 seconds.
  Receipt `clippy-final.log` and timing report
  `cargo-timing-20261206T183539853Z-1884465a081790d0.html`. The live route
  assertions were extended afterward to check the actual narrowed file,
  receipt and stale-scope refusal.
- Two selected Edge cases passed in 12.15 seconds. Both browser jobs
  drained and both profiles were removed. Receipt `edge-transfer.log`.
  Admin and VS Code TypeScript checks passed. Generated I2, I3,
  Workbench packet and Workbench reads types matched. Native and shared
  Help were regenerated, and the coverage checker passed 368 mappings
  with four previously tracked pending items. The regenerated embedded
  Admin assets passed the byte comparison. Repository checks and
  whitespace passed with 5,185 public files.
- The Windows I4 route and selected service and console checks passed
  all 29 tests, with 1,627 filtered in 160.84 seconds. Nextest run
  `7bc49fbe-b802-4a74-a85a-2abe56788fc8`. The client fixture built in
  67.05 seconds. The route exercised an individual Admin download, owner
  CLI individual and bulk file transfer, denied metadata across the
  preview, file, receipt and error paths, review scope changes, partial
  destination resolution and retry. Receipt `transport-console.log`.
- The final review closed legacy single-index mapping for v3 items and
  rechecked archive retention after scoped resolution. Targeted Clippy
  passed in 22.37 seconds. All three selected service and I4 cases passed
  with 1,247 filtered in 70.67 seconds. Nextest run
  `ef0f9313-edce-4bd4-a15a-db1857a89ceb`. Receipt `reopen-scope.log`.
- The evidence follow-up added live republication of one admitted source
  and changed bytes under an identical portable key. Targeted Clippy
  passed in 10.19 seconds. Both selected cases passed with 983 filtered
  in 65.97 seconds. Nextest run `66576746-2987-4d23-8d75-fd8f7aba453e`.
  The live route retained the previous publication and hash after
  republication and reported `hash_mismatch` at the destination.
  The archive rejected the changed bytes with `identity_conflict`.
  Receipt `stale-conflict.log`.

The commands used the checkout-local target above and the `ci` profile.
All Cargo runs used `--locked --offline --timings --no-default-features`.
Clippy used `-- -D warnings`. The I4 and console batch selected
`-p airk-cli -p airk-service -p airkctl --features airk-cli/test-i4-fixture --lib --test combined_reads --test-threads 1`
and the filter
`test(workbench_transfer_v3_on_project_admin_and_owner_routes) | test(service_runtime::record_transfer::tests) | test(cli::workbench::chat::live::tests)`.
The final two-case batch selected
`-p airk-cli -p airk-store --features airk-cli/test-i4-fixture --lib --test combined_reads --test-threads 1`
and the filter
`test(workbench_transfer_v3_on_project_admin_and_owner_routes) | test(workbench_transfer_v3_archive_rolls_back_marker_and_replays_exact_bytes)`.

The SHA-256 of the retained I4 service image is
`d381098af76122931c863f0dbba9f4ff2d469c10a0cf3f2a1618d52c72216f3d`.
The matching client is
`b25f6fd484358b78d339e8139e56b3d061f09153fbed83406171d5acbfa3e37d`.
Receipts are under `temp/record-transfer-build/receipts`, with Cargo
timings in the target's `cargo-timings` directory. The final ownership
audit checked 22,930 outputs and 7,519,924,468 logical file bytes. It
observed no owned writers, incremental cache data or I4 fixture residue.
C: ended at 1,330,330,669,056 bytes free and D: at 1,954,173,259,776.
Copilot security review is the next action. The checks qualify these
Windows fixtures and do not establish installed or cross-platform behavior.

## 6 December 2026 · Rebase Decision 82 onto Decision 81

Rebased the reviewed `589c20b6aa62d81802c03253c42c9ab5e054c350` onto
`cbf22fcebaa81fc58632f07c1ab98d4e36a3f86c`, which includes Antigravity and
Decision 81. The export resolution shares Decision 81's anonymous
local case and MCP witness omissions across the legacy and scoped
paths. It keeps the legacy foreign-scope precedence, the all-locator
scope check and Decision 82's combined item and citation-omission cap.
Scoped preview and individual download use the same local-witness rule.
A Store regression covers an MCP witness in both bulk paths and the
scoped preview.

The checked Windows account and default owner were
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
Before rebase C: had 1,329,883,824,128 bytes free and D: had
1,954,162,806,784. The rebase and generated-output audit checked 154
worktree paths. Builds reused the isolated target with four jobs and
`CARGO_INCREMENTAL=0` within a 60 GiB C: allowance. Native and Edge
tests set `AIRK_TEST_UI_PYTHON` to the provisioned Workbench interpreter.

Native Help generation passed one test with 208 filtered in 106.23 s.
TypeScript and the regenerated Admin asset comparison passed. The
repository check passed for 5,194 public files. Edge 158.0.4370.61 under
Node 24.21.0 passed three of four selected cases in 14.59 s. The explicit
portable download, composer and Records entry cases passed. The direct
bookmark case hit `Bookmark request deadline: linked bookmark metadata
request`. Earlier bookmark deadline failures are recorded in the
[known issues](known-issues.md). The browser jobs drained and profiles
were removed. The single Edge run's receipt is `rebase-edge.log`.

The warnings-denied Clippy pass took 101.65 s. Nextest run
`25620559-3d2b-4702-84fd-af71b5e94697` passed all 101 selected tests,
with 2,883 filtered, in 207.72 s including compilation. The batch
covered v2/v3 transfer, archive rollback and replay, canonical
record reads, four real I4 project routes, and console recording
and scope behavior. The new local MCP omission regression passed.

Both commands used the isolated target, `--locked --offline --timings
--no-default-features`, and
`-p airk-core -p airk-store -p airk-service -p airkctl -p airk-cli
--features airk-cli/test-i4-fixture --lib --test combined_reads
--test workbench_transfer_v3 --test workbench_record_contract_vectors`.
Clippy denied warnings. Nextest used the `ci` profile, one test thread
and the filter `test(workbench_records::) | binary(workbench_record_contract_vectors) | test(workbench_transfer_v3) | test(service_runtime::record_transfer::tests) | test(project_disposition::) | test(cli::workbench::chat::live::tests)`.
The receipts are under `temp/record-transfer-build/receipts`. Clippy
and Nextest timings are `cargo-timing-20261206T201838729Z-1884465a081790d0.html`
and `cargo-timing-20261206T202020597Z-1884465a081790d0.html`.

The rebased service SHA-256 is
`e463e3a6c861c612eadac53a4d08bd9219eab46bca09f419ff48adfd214025cc`.
The client SHA-256 is
`9870c8c71a197d7273dd044d3145311ef0a3637ce581e8148f19992eb75a77b2`.
The final audit checked 12,468 entries and observed no owned writers,
I4 fixture residue or incremental cache data. Automatic execution
review blocked deletion of the empty `target/debug/incremental`
directory. C: ended at 1,324,599,463,936 bytes free and D: at
1,954,161,315,840. The coordinator will decide whether the Edge
deadline or merged export boundary needs a focused recheck.


### Focused direct-project bookmark comparison

The coordinator asked for one isolated Edge run per revision after the
batched timeout. The checked-in test
`direct project bookmarks show approved metadata and fetch one record only on explicit expansion`
passed on `cbf22fcebaa81fc58632f07c1ab98d4e36a3f86c` in 7.61 s and on
`d6450c695d854c5067da6e4a7b370ca65e81f111` in 6.17 s. Both runs used
Node 24.21.0, Edge 158.0.4370.61, the same provisioned
`AIRK_TEST_UI_PYTHON`, and fresh profiles. Both jobs drained and removed
their profiles. The earlier batched deadline remains unexplained.

The checkout was detached at the baseline for its run and restored to
`prep/record-transfer` for the candidate run. The receipts in
`temp/record-transfer-build/bookmark-compare` retain the test file hashes
and both job observations. SHA-256
`c28fd5dc21bd098bb13d938513cfea5ad6f8ccba61cfaae77c65ed38c5ca9ef`
identifies `base.log` and
`d8c6954425371940026826275a494ac95eba25fb88e4f508ae1aa1d78396ff91`
identifies `candidate.log`.

### Focused review correction for private witnesses

The coordinator directed that local case and MCP read witnesses leave
no row-level trace in exports, including after a completed multi-index
read. Both native exporters now skip these rows before classifying
scope or counting items. Scoped native exports retain a witness
reference only when it resolves to a portable trail event in the same
index. The projected record supplies the preview snapshot, item bytes,
digest and receipt references. The pre-decision-82 `/1` exporter
retained witness IDs in native record bodies and receipts. Its
reference encoding is preserved and recorded in the
[known issues](known-issues.md). Archive re-export preserves sender
bytes.

The regression pins both counts and reasons independently. It compares
the complete bundle bytes, previews and serialized receipts before and
after inserting 517 private witnesses into a selection already at the
512-entry combined cap. It checks Activity and Selected Evidence record
bodies and digests, unbundled references, and refusals for an individual
private event even with its exact native snapshot digest.

Windows validation used `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`, four Cargo jobs,
`CARGO_INCREMENTAL=0` and the isolated
`temp/record-transfer-build/target`. The first compile found a
duplicate receipt method before selecting tests. After correction,
warnings-denied Clippy passed in 69.42 s. Nextest run
`5219ec51-cede-4223-85bc-3d887c8f0519` passed 68 of 73 selected
tests in 200.09 s, including compilation, with 2,911 filtered.
The new fixture reused the case witness ID as a filler record ID.
Four live routes stopped before entering the product with
`AIRK_TEST_I4_AIRKCTL` unset. The follow-up gave the filler records
a distinct ID range and selected the verified isolated companion.
Run `00137dc8-6c58-48de-b62a-72944de73f80` passed all 13 selected
tests in 95.60 s, including compilation, with 2,971 filtered. The
follow-up selector also matched eight already-passed Store disposition
tests. All 73 distinct tests have passing evidence across the runs.
The repository check passed for 5,192 public files, including Help and
generated types. Rust formatting and whitespace checks passed.

Exact commands, patch identities and hashes are in the
`private-witness-*.log` receipts under
`temp/record-transfer-build/receipts`. The final Clippy and two Nextest
timing reports are
`cargo-timing-20261206T204655669Z-1884465a081790d0.html`,
`cargo-timing-20261206T204807574Z-1884465a081790d0.html` and
`cargo-timing-20261206T205235033Z-1884465a081790d0.html`.
The audit found no owned writers or I4 scratch residue and verified
531 changed outputs. The empty incremental directory was removed after
both batches. C: ended with 1,322,962,751,488 bytes free and D: with
1,954,157,449,216. The coordinator owns the focused security recheck.

### 6 December 2026 · Decision 82 cross-index record browsing contract

The coordinator approved the browse design proposed in Orca
`msg_f9c0bc41f795` and recorded its wire decision in
`msg_b450a1a8ffcc`. The private CLI, console and I2 owner channel and the
titles-only I3 project browser use the canonical `read_work`
`project_list` view with `airk.workbench.read-work-list/2`. The service
pages by index and record ID, rechecks live Project scope, and carries
a typed anonymous marker for a withheld row. The cursor authenticates
selection, selectors, disclosure and position. It encrypts the storage
keys because a withheld row may be a page boundary. MCP 1.9 retains
single-index list /1 under the existing disclosure policy. The
[records read contract](../../crates/airk-core/src/workbench_records/READ_CONTRACT.md#cross-index-project-browsing)
records the fields and bounds. Portable transfer has its own Decision
82 work item.

The coordinator settled the P1 cursor review in Orca `msg_bd4694794d9c`.
Every page needs the presenting caller's live grant. I2 and the
console authenticate the issuing grant nonce. I3 and the standalone
CLI can continue under a fresh grant with equal scope and disclosure.
The I3 evidence cache is removed. A fresh HTTP admission issues and
revokes its own grant, while evidence cursors bind the stable catalog
and path predicates. The existing browser authentication and CLI grant
lifetime apply.

P1 self-review on the verified Windows account covered the private
owner, console and browser routes. The first Clippy attempt exposed
shared Scope constructors in the existing transfer and binding code.
The nonce now travels in the admitted caller context. A later build
stopped before tests to cover an I2 window label that matches the
standalone CLI marker. Final warnings-denied Clippy passed on all
affected owners. Nextest run `47f34c2f-9db0-40f6-b1f6-b82a86c0a522`
passed its four Records and admission cases with 3,365 filtered. Its
Files case exposed a nonce in the combined evidence cursor binding.
The combined owner now keeps the delivery identity grant-bound and uses
a stable, scope-bound identity only for Admin continuations. Recovery
run `dcdf680a-5e0b-4674-99e8-fd12ae55a4c9` passed both the I3 Files
continuation and Window and Open evidence cursor cases with 102
filtered. Repository, TypeScript drift, Help coverage and whitespace
checks passed. The signed candidate is for independent security
review. The transfer rebase awaits the landed head.

The P1 receipts are in `temp/record-browse-receipts/`. The isolated
Windows target used three jobs, incremental builds and checked
same-human scratch. Four Cargo cleanups removed 462, 5,300, 3,201 and
3,477 incremental outputs. C: stayed above the 150 GiB floor.

Orca created `prep/record-browse` from `tylerje/wb-integ` at
`50cb6ef9e449afe0078085a91b7a3542482b810f`. The Windows shell, token
owner and active desktop matched `TYAI\tdotn` and SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. The checkout audit
verified 5,998 entries. AIRK MCP navigation was unavailable. The
installed AIRK and paid calls are outside this assignment.

Windows validation uses Rust 1.100.1, Nextest 0.9.148, pinned Node
24.15.0 and Edge 158.0.4370.61. The reviewed warnings-denied Clippy run
passed in 136.825 seconds on `airk-core`, `airk-store`, `airk-service`,
`airkctl` and `airk-cli`, with all targets, locked offline inputs and
`airk-cli/test-i4-fixture`. The first compile identified redundant
`Copy` clones and stopped. The native schema emitter passed its one
selected case with 10 filtered. Native Help and its pilot emitter each
passed one case with 208 filtered. The pilot fixture reproduced its
existing bytes. The shared Help manifest, generated TypeScript and
sealed Admin assets were rebuilt. Admin asset drift and extension
compilation passed. The extension compiler reported the shared
stylesheet's top-level `@import` warning.

The full serialized Admin Edge suite passed 292 cases and skipped two
opt-in native-capture cases in 81.893 seconds. The shared Workbench
suite passed 252 cases and skipped one opt-in live Help case in 50.465
seconds. Three focused browser runs identified fixture expectations for
the member roster, DevTools declarations and the recent-list selector.
The corrected focused case passed. The browser audit found zero active
members and zero profiles in 39 job receipts. Python Help coverage
passed six cases. Static Help passed 11 with two skips. Repository
checks passed for 5,176 public files, including TypeScript drift,
AGENTS/CLAUDE equality and 367 Workbench Help mappings.

The isolated Cargo target is `record-browse/target`, with incremental
on and three compiler jobs. Each validation batch reserved 35 GiB
above the 150 GiB C: floor. Launch receipts record free bytes and
visible compiler processes. Other seats' reservation amounts were
unavailable in this shell. The target and approved scratch remained on
C:. The first two Cargo cleanups removed 1,145,244,489 and 5,253,286,539
logical bytes of incremental state. The initial Nextest batch
(`ce8d7a8a-9c8b-4ed5-b2c6-b778b2c1aa08`) selected 99 cases, passed 93,
and filtered 2,363. Six integration cases failed before the product
read because Windows Temp granted foreign mutation. Its incremental
cleanup removed 4,573,528,104 logical bytes. The six-case recovery uses
the verified `record-browse-source-scratch/native` sibling under the
same human. The parent has the fixture's permitted owner, SYSTEM and
Administrators grants. The task made no access-policy changes. Exact
commands, timings and ownership evidence remain in
`temp/record-browse-receipts/` and `target/cargo-timings/`.

The checked-sibling batch `ea994e33-3685-4806-8d4b-aa67e820f8f6`
passed five of six and exposed the framed I2 single-index gate on the
new view. The I2 correction limits cross-index admission to
`project_list`. Its focused unit case passed with 406 filtered, and
warnings-denied CLI Clippy passed. Batch
`dd419f23-827f-419c-860b-8aca137575b6` passed the original record
commands and found the partial-scope Corpus Status refusal when the
physical console opened. The console now verifies its live grant
through the catalog and leaves publication coverage unverified.
The partial-status regression passed with 407 filtered, including
the revoked-grant case. Warnings-denied CLI Clippy passed on that
correction in 13.784 seconds.

The final native test `4ad9c948-6c65-44f7-ae3e-d28a2cac86a7` passed
its one selected case in 15.236 seconds with 2,463 filtered. It compares
the complete owner result through the one-shot CLI, framed I2 and
the Win32 console. It checks the complete titles-only I3 result
against independent fixture values. The case covers duplicate record
IDs on different indexes, filter-independent anonymous omissions,
changed filter, scope and live revision cursor refusals, and the MCP
boundary. Together the runs settled all 99 originally selected cases
and the two added admission regressions. This evidence is from
disposable Windows fixtures.

The last two corrective builds removed 2,608,511,645 and 2,302,297,803
logical bytes of incremental output. The final audit verified 13,778
target entries, removed the empty fixture scratch and measured
1,330,989,162,496 C: free bytes. The next action is Copilot security
review of list admission, cursor privacy, browser disclosure and
console grant revalidation.

### 6 December 2026 · Decision 82 browsing rebase

Orca handoff `msg_c83e9931bd32` named the landed transfer base
`f323410b3f264a2ebb792471853a3dd946526c2b`. The signed browsing
commit rebased to `8f9065fcb140e91c9eab874e81a8d59dae099e88`, and
the cursor correction rebased to
`de1158be3d19a55323f6bf23b0fd6c70331bf930`. The Records page mounts
the keyed Project transfer controls and the browsing panel together.
The service preserves exact MCP trail admission and uses the enabled
source owner for cross-index listing. The console keeps the transfer
and retained-trail routes alongside the new listing options. The
Help source retains the landed agent setup and session guidance with
the browse disclosure. The Rust schema, generated TypeScript, native
and shared Help and sealed Admin assets were regenerated from the
merged sources. The portable v3 transfer contract and its retained
bytes still pass.

On Windows, generation run `8b8de367-3344-4ea7-b33e-72203f2794f9`
passed three cases, with 653 filtered. Warnings-denied Clippy passed
across nine affected crates in 135.294 seconds. The verified CLI and
console fixtures built in 92.311 seconds. Nextest run
`871bc2ea-c3b5-4fa3-83a5-d3010bb1c368` passed all 208 selected cases,
with 3,171 filtered. It included the browser, framed I2, console and
standalone CLI Records parity, cursor replay and revocation, portable
v3 transfer and the 32-member count-budget case.
`AIRK_TEST_UI_PYTHON` named the verified Python with pywin32. The
checked JUnit receipt has SHA-256
`b5680a1376f1ec9d372f4198836ab505bb26a9b6ba578ca369f2494f09ba9cc6`.

Admin Edge passed 292 tests in 66.961 seconds with two opt-in skips.
The first shared Workbench run passed 252, skipped one opt-in case
and failed the bundled VS Code Help precondition because its ignored
editor output still held the old manifest. The normal editor compile
rebuilt the bundle and matched the shared manifest's SHA-256
`2ca424352f7d8cf6a190dc0b4da64985edd28e08ccd63c9a40cca082fbce5baf`.
Both tests that consume the compiled editor output passed in the
focused recovery. That accounts for all 253 runnable Workbench cases.
The editor compile reported the existing scoped stylesheet
`@import` warning. No approved batch-only exception was used.
The Edge audit found zero active members and profiles across 37 jobs.
Admin asset drift, TypeScript drift, Help coverage, repository and
whitespace checks passed.

The verified human ran the isolated `record-browse/target` with
three Cargo jobs and incremental enabled. The generation and native
batches reserved 35 and 60 GiB on C:. Their cleanups removed 1,950
and 8,476 incremental outputs, or 2,311,371,284 and 8,995,180,717
logical bytes. The native audit verified 1,563 changed target outputs.
The scratch and incremental cache were removed with 1,303,187,054,592
bytes free on C:. The exact commands, timings, test output and
cleanup receipts remain in `temp/record-browse-receipts/`.
The rebased branch is ready for the coordinator's security recheck.

### 6 December 2026 · Decision 82 private witness projection

Copilot's recheck identified an unfiltered witness array in the shared
saved-record projector. Source inspection confirmed that single-record
`read_work` and the exact browser detail path at `f323410b3` already
used this projector and disclosed private witness IDs. The correction
covers those existing reads and both record list views. The canonical
projector now includes only retained ordinary trail targets that the
presenting scope can read directly. The read owner checks them within
the record snapshot. Missing, expired, private or out-of-scope targets
leave no omission entry. The list and detail response bounds use the
filtered result. Portable v3 transfer has its own admission and its
retained vectors still pass.

The new Windows integration fixture compares complete CLI, framed I2,
Win32 console and browser titles-only list responses, plus CLI, I2 and
exact browser detail. It starts with two records and verifies one
readable ordinary witness, with dangling and outside-scope links
omitted. It adds a case witness and refused, completed and multi-index
MCP witnesses to both records. Both records still fit on the same
4 KiB page with no continuation, and all captured responses are equal.

Warnings-denied Clippy passed across the four affected owners. Nextest
run `7c65bea5-e5c6-4777-9cc3-01fa890810f5` passed 93 cases with
3,063 filtered. The new case stopped while seeding a synthetic excerpt
whose locator had no line range. The fixture now identifies that
text as edited. The focused Clippy and Nextest recovery passed
`d39cc998-048f-49fb-9e04-a6c75148c237`, one case with 106 filtered.
All 94 distinct native cases passed across the two runs. The three
serialized Edge Records cases passed once on Edge 158.0.4370.61 and
Node 24.15.0. The audit verified all three browser jobs closed and
all profiles were removed. Repository, generated contract drift and
whitespace checks passed.

The verified Windows human used `record-browse/target`, three Cargo
jobs, incremental enabled and a 60 GiB reservation. The two
pre-test attempts and the two test batches removed their incremental
outputs. The final audit verified 1,280 changed target outputs and
removed the fixture scratch. C: ended at 1,274,929,745,920 bytes
free. Commands, timing reports and receipts are under
`temp/record-browse-receipts/` and `target/cargo-timings/`. The
candidate is ready for the coordinator's security recheck.

### 6 December 2026 · Decision 82 MCP witness regression

Copilot's second recheck found a test gap. The same before-and-after
fixture now captures real MCP `read_work` list and exact-detail
responses for both records. It checks the default titles-only
disclosure and opts into full text through the owner CLI. Full text
must retain exactly the ordinary readable witness. Titles-only
responses must omit full text. Both modes retain the same rows and
page boundaries when the private case and MCP witnesses are added.
The fixture restores the default policy after each capture.

On `076aa9475`, the verified Windows human ran warnings-denied
Clippy and the single focused Nextest case with no retries. Nextest
run `8f64e36a-b7eb-4b52-9b35-58f01d764421` passed in 38.239 seconds
with 106 cases filtered. Repository and whitespace checks passed.
The isolated `record-browse/target` used three jobs and incremental
compilation with a 35 GiB reservation. The audit verified 851 changed
target outputs and removed 740 incremental outputs and the fixture
scratch. C: ended at 1,252,303,360,000 bytes free. The commands,
JUnit result and cleanup receipts are in `temp/record-browse-receipts/`.

## 6 December 2026 · Stale airk-core tests on the integration head

Three `airk-core` unit tests failed on the landed integration head
`f323410b3`. None was in the approved known issues. In each case a landed
product change was correct and the test expectation was stale.

- `open_resolution_refuses_projects_owners_and_member_mismatches` and
  `selection_resolution_keeps_the_membership_rules_and_names_its_source`
  broke at `6f59f78d9` (cherry-pick of `37a116c1b`). That commit
  implements the combined reads CONTRACT section "Open selection
  membership": an agent-owned selection may now carry membership-backed
  members and their Projects. Commit `b3931c7c0` updates both tests, and `47bc5383f` formats them. They
  still prove that a direct member reads whole, a membership outside the
  selected Projects is refused (with a positive control), and only an
  agent selection admits a member without a membership.
- `portable_contract_has_explicit_ownership_and_no_implicit_os_integration`
  broke at `01ae7142f`. Under decision 77 the I4 decoder accepts start on
  a portable install so it can adopt kept data, and the setup role refuses
  start unless it adopts a settled keep-data uninstall. Commit `9f9dd981d`
  turns the fixture row into an accepted install. It adds a row that keeps
  start refused on a portable upgrade and corrects the install record
  CONTRACT text.

The introducing commits were found by reading the history of the
validators the tests exercise, not by bisection. No product code changed.
Neither change weakens a safety check. An agent selection's `validate` still
accepts a Project that backs no member. Window selections narrowed by an
index subset produce the same shape, so this was left as is.

The landing batches missed these failures because the decision 50 recipe
runs only focused Rust selections for each batch. Decision 50 now also
requires the full Nextest suite of every Rust crate whose source or
fixtures a batch changes.

Windows validation ran as `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`, on branch
`prep/core-test-fixes` in the `wb-core-fixes` worktree, with its own
`target/`, 16 Cargo jobs and `CARGO_INCREMENTAL=1`. No paid calls ran.

- `cargo nextest run --profile ci -p airk-core --locked --timings -j 16 --ignore-default-filter`
  passed all 479 tests in 23.18 s, or 122 s including the build.
- `cargo test --doc -p airk-core --locked -j 16` selected no doctests.
- `cargo clippy -p airk-core --all-targets --locked --timings -j 16 -- -D warnings`
  passed. The doctest and Clippy run took 75 s together.
- The repository check passed for 5,197 public files. `cargo fmt --all -- --check`
  first found unformatted assertions. The formatting commit fixed them, and the
  rerun and `git diff --check` passed.

The timing reports are
`cargo-timing-20261206T231316012Z-d6d2489b093daa49.html` and
`cargo-timing-20261206T231533750Z-d6d2489b093daa49.html`. C: had
1,264,047,902,720 bytes free after the runs. The 1.84 GB
`target/debug/incremental` was then deleted.

### 6 December 2026 — Mac Neo pre-1.9 readiness

The Apple Silicon Neo built the 1.8.219 source at `f8ed0a236db0fbfee422a02abfb185696c853c66`,
tree `fdfb673ed61d9ea4484d8810fe2aacb0b8c5f92d`. The Git bundle SHA-256 was
`fb1f7076561735e06288e9deb9108e8ea58d41e5d3de9d04e33ec975dbbca8b2`.
The isolated checkout preserved the detached `~/code/airk` checkout at
`7ca445f8c56194243a99f314d693df22f5923197` with 214 tracked changes and
603 untracked files. The integration branch advanced during the build.

Windows execution matched session 1 Explorer, effective identity and default
owner `TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
AIRK MCP was unavailable. C: had 1,301,569,028,096 free bytes at preflight
and 1,299,153,661,952 at handoff. This lane ran Cargo only on the Neo.
SSH and the Neo console matched `tylerjensen`, UID 501. The Neo ran arm64
macOS 26.5.1 (25F80), CLT SDK 26.5 and Apple Clang 21.0.0. The build used
Rust 1.100.1, retained Node 24.15.0, Python 3.13.18 and Nextest 0.9.148.
The ambient Node 26.3.1 and Python 3.9.6 needed explicit PATH selection.
The retained Python met the local 3.11+ floor. The hosted workflow selects 3.11.

The Neo had 147,209,125,888 free bytes at discovery and 146,946,273,280 at
admission. The batch reserved 45 GiB above a 25 GiB floor, with no other
observed Cargo owners. The lowest sampled free space was 138,673,639,424
bytes. Cleanup verified the owned targets and retained timing reports before
reclaiming the release target and both test targets. The first target was
precreated without `CACHEDIR.TAG`, so Cargo refused cleanup. After checking
its resolved path, owner, descendants and idle writers, the worker removed
that exact disposable directory. Cargo created and cleaned the later targets,
removing 835.3 MiB in the final batch. Final free space was 139,738,394,624
bytes, with no Cargo, compiler, packager or AIRK writer observed. Failed
private smoke fixtures remain available for diagnosis. The coordinator
received the Neo handoff for the Metal lane and directed no further Neo batch.

The release profile used two Cargo jobs, incremental off, deployment target
13.3 and the separate `cargo-arm64` target. Admin assets, MiniLM and the six
Workbench scoring inputs verified. The static arm64 CPU ORT 1.30.0 handoff
was `~/airk-builds/arbiter-final-20261116-r1/evidence/static-environment-r1.json`,
SHA-256 `e811e5facb90d2f919dd18ae78326ca05e1497e59e004c562a6e36616897d9fa`.
The release builder passed in 1,326.21 s. Native ZIP packaging passed in
29.04 s, and unsigned DMG creation, mounting and payload verification passed
in 40.30 s. The 501,936,824-byte DMG SHA-256 was
`0e11e2ab0687472573a11729bb1ff9b038a90ff808f28c14ffc79901201da8fd`.
The runtime install manifest SHA-256 was
`9e8dd76e7a9c62f67bfbc3baf66ebc130eae329bf77a520f5c314db26db996c7`.

Both native smoke entry points projected a split pair into a legacy
single-image receipt. On macOS that legacy service path names the current
CLI, so native staging rejected the service digest comparison. Fix
`b727271a04ea3c4dccfe7792f740dba1d47f4e29` routes both Mac smoke fixtures
through the verified original pair. The explicit original-pair control
passed both cold scenarios in 93.43 s and preserved the manifest hash.
The script regression suites passed 94 tests. The corrected full client
smoke completed cold setup and indexing, then failed at the first lexical
read. A retained-fixture read captured `scoped_connection_unavailable`, and
the native log recorded `scoped_connect_project_capacity_busy_os_none`.
The cause of the resource admission refusal remains open. The corrected
install smoke reached staged image verification and service election, then
its lifecycle fixture called the retired `catalog_grant_draft` operation.
That obsolete request is platform-independent and remains open.

Warnings-denied `airkctl` Clippy passed twice. The first Nextest run selected
354 cases across 12 binaries, with 314 passing, 40 failing and three skipped.
Thirty-eight failures reported extended ACL refusal from the scratch ancestry.
The second run moved the target and private fixtures to an audited Darwin
per-user temporary directory and exercised the POSIX Python lookup in
`ebbf84e637d1cad3f91022c300e6b7a0e64b8fa1`. It selected the same 354 cases,
with 350 passing, four failing and three skipped. The Python lookup got past
interpreter discovery, but `capture` returned no result. The other failures
were two agent-entry fixture cases and a platform-independent catalog test
whose fake peer does not handle the retirement draft request. The batch
stopped there, so the lightweight CLI Clippy and service/component Nextest
selections remain unrun. The two test targets used incremental off and two
Cargo jobs. The second Clippy took 26.99 s, and its Nextest batch took 79.82 s.

Runbook commit `0558db36d8ce33ab55026d5aa9f8994b5e9317aa` introduced the
[Mac build procedure](../macos-build.md#19-mac-neo-readiness-build). Exact
commands, scope, source and artifact identities, logs, diagnostics, and
Cargo timing reports remain at `~/airk-builds/macos-readiness-f8ed0a236/evidence`.
The result covers the unsigned arm64 rehearsal of the frozen 1.8.219 source.
The outstanding native smokes and regressions, the bumped source, Intel,
Developer ID signing, notarization and installed acceptance remain release work.

### 6 December 2026 — Classification of the Mac Neo readiness failures

Classify the frozen `f8ed0a236db0fbfee422a02abfb185696c853c66` results before
requalifying the Apple Silicon lane. The follow-up used the retained Neo
transcript and Windows probes on the exact frozen source. The coordinator
owns scheduling the [Neo reruns](../macos-build.md#recheck-the-6-december-readiness-failures).

| Failure | Classification and Windows comparison at `f8ed0a236` | Signed follow-up |
| --- | --- | --- |
| `library_json_catalog_apply_commands_keep_every_step` | Cross-platform stale test. Windows reproduced the same null preview digest. The fake peer expected `catalog_preview` and `catalog_apply` even though explicit retirement first calls the source-mutation draft owner. | `b6f6b8449` checks the draft selection, builds the approved retirement independently and checks exact replay of its request and digest. Patched Windows passed. |
| `workbench_picker_status_job_supplies_eof_on_stdin` | Stale POSIX test. The libtest executable became the reaper image, but the private reaper role belongs to the real `airk` entry point. Windows uses a Job Object and its original test passed. | `d04e21131` tests the real POSIX picker with a fake Codex whose sign-in response requires EOF. The existing Windows check still passed. The POSIX path awaits the Neo rerun. |
| `exact_entry_cli_refuses_shared_or_unreviewed_whole_file_retention` | The fixture used Windows refusal text for both platforms and passed a temporary path without canonicalizing on Unix. The retained Mac summary establishes the failure, with no complete refusal available to settle its cause. Windows passed when the test executable ran under approved ancestry. The first Windows paths failed earlier with foreign mutation grants. | `840a6ba94` corrects the Unix fixture path and platform-specific refusal expectation. Patched Windows passed. The complete Mac refusal remains a rerun requirement. |
| `hook_install_refuses_existing_private_profiles_without_retention_eligibility` | The Mac test stopped while decoding a refusal as JSON and the retained excerpt lacks the raw error. The evidence establishes a fixture diagnostic gap. It leaves the underlying Mac cause open. Windows passed under approved ancestry. | `840a6ba94` isolates the error-format override and reports the client and raw parse failure. It retains the typed refusal and original-file assertions. Patched Windows passed. |
| Full client smoke reached `project_capacity_busy` | Native resource-admission refusal. On the Neo, the 8 GiB default Balanced calculation gives a 2 GiB service budget and one resident slot, consistent with the two-index fixture hitting capacity. The retained log does not distinguish a full slot, budgets, pressure or a provider block. No matching Windows full-client receipt was located for comparison. | `fc7bc32df` records the original envelope and a bounded same-instance resource observation for the refusal. The case remains open until that observation is captured. No policy or retry was changed. |
| Install lifecycle requested `catalog_grant_draft` | Cross-platform stale fixture. The frozen Windows CLI also rejected the retired variant before transport, with exit 1. The current split-pair smoke already selects a named index for its tokenless HTTPS clients. | `4f592e751` keeps the grant in the predecessor case and exercises the current split path without one. The mock verifies that choice while retaining the byte, two-client, transport-parity and Stop assertions. The installed runtime rerun remains open. |

The worker self-reviewed the changes. Windows validation matched the shell,
current-session Explorer and default owner `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP was unavailable.
The baseline Nextest selected four cases and skipped 453. The picker passed,
the catalog test reproduced the Mac failure and the two agent tests refused
scratch ancestry before running the cases. A second target under native
Windows Temp also inherited foreign mutation grants. The byte-authenticated
baseline and patched agent test executables each ran both cases under a
verified `.cargo` scratch descendant with the actual matched CLI. Each run
passed two and filtered seven. The original Windows `catalog_grant_draft`
parser check created no control directory.

On the patched branch, `cargo +1.100.1 clippy -p airkctl --all-targets
--locked --offline --timings -- -D warnings` passed in 54.10 s. Nextest
`85bb6631-c1f0-4b2d-9bd1-e0c420e425e5` passed four catalog and picker cases,
with 453 skipped, in 34.53 s including compilation. The smoke harness and
native script authority suites passed 103 Python tests in 9.264 s. Scoped
Rust formatting, repository and whitespace checks passed. The POSIX rerun
command block passed local POSIX-mode shell syntax validation.

The Windows batches ran 12 Cargo jobs with incremental off. They used the
isolated `temp/rdy-target` on D: and one temporary same-user C: Cargo target.
Admission observations, scope, source and commands are recorded under
`temp/rdy-evidence`. That directory includes the before and after free-space
readings, protected baseline and patched probe logs, and preserved Cargo
timing reports. The 150 GiB C: floor remained available. `cargo clean`
reclaimed 1,145,176,913 logical target bytes on D: and 879,835,585 on C:.
Automatic command review blocked the separate `Remove-Item` cleanup of the
small C: scratch directories and copied test images. The Cargo targets were
already absent. The retained Neo package and fixtures remain on the Neo.

## Base suite at `0a2a09601` (7 December 2026, prep/base-suite-green)

The lander held candidate `096125771` after the full native Nextest
reported 11 failures. This worker ran the same selection on the base
`0a2a09601` in a fresh child worktree and Cargo target. The run used
`--profile ci`, `--no-default-features`, the `airk-cli/test-i4-fixture` and
`airk-cli/local-inference` features, three test threads, no retries and 16
build jobs, with incremental compilation on. The fixture client and console
were debug `test-i4-fixture` images built in the same target.
`AIRK_TEST_UI_PYTHON` was the runbook console venv. Identity was `TYAI\tdotn`,
SID `S-1-5-21-3678370870-3858642417-826968105-1002`.

The first base run set `TEMP` outside the checkout's `-source-scratch`
sibling. A second combined_reads run left `AIRK_ISOLATED_FIXTURE_CLIENT`
unset. Both are recorded as environment errors, not results. In the valid
base runs (`d64e5d14` for the other packages and `88333e8f` for
combined_reads), every package except combined_reads passed apart from the
HTTPS mapping case. combined_reads ran 102 cases: 95 passed and 7 failed.

| Case | On base | Cause | Fix |
| --- | --- | --- | --- |
| `admin_plane::tests::rows_without_a_control_method_follow_the_reviewed_mapping` | Fails | `503f0e1d9` added the admin-only `workbench.client_inventory` row. Its method names no ControlMethod, and the reviewed mapping did not list it. `admission_cases.py --check` also reported drift. | `5187374d1` |
| `workbench_settings_owner_pipe_preserves_admin_boundary` | Fails | Stale digest after `a47e4b5fd` added `workbench.scoring.gpu`. An independent hashlib reconstruction gives `3b0e843fe869ee12` on `a47e4b5fd^` and `b97e52421895190f` now. | `f3a358a62` |
| `split::split_semantic_ready_destination_has_real_paid_vectors_and_complete_transports` | Fails | Approved known issue | None |
| `split::post_p14_completed_plain_shared_root_destination_retires_without_changing_original` | Fails in batches only | `registry_response_unknown_retry_with_key` under three threads. Passed alone (`4703a55a`). | None |
| `permanent_trim::permanent_trim_quota_failure_supports_exact_resume_or_retirement` | Fails in batches only | Same code. Passed alone. | None |
| `combined_reads::ui_review::console_refuses_stale_passages_after_live_publication_and_catalog_changes` | Fails in batches only | `workbench_preview_required` at `/evidence add`. Passed alone. | None |
| `actual_helper_outage_keeps_fresh_selected_source_publications_under_fanout` | Fails in batches only | `registry_busy`. Passed alone. | None |
| `recommendations_keep_native_cli_mcp_parity_and_execute_copied_examples` | Fails in batches only | CLI slash advice reported a member failure. Passed alone. | None |

These five cases pass on the base and fail only with the service-starting
branch: `agent_reads_use_the_configured_scope_or_a_workspace_default`,
`agent_code_combined_native_routes_preserve_origins_and_unpublished_members`,
`all_native_read_families_keep_complete_results_through_cli_and_mcp`,
`management_evidence_reads_the_same_owned_i4_publication` and
`open_reads_keep_cli_and_pipe_results_and_expand_sets`. The branch author owns
them.

All eight base-failed cases were rerun once on the fixed tree (`4646335f`), and
six passed. Both fixed cases passed. The two cases that still failed were
the semantic split case and the post-p14 plain split case.

The full suite was then run once at `5187374d1` (`0a1163e9`, 870.9 s). It
selected 1,536 cases: 1,528 passed, 8 failed and 34 were skipped. All
failures were in combined_reads:

- the semantic split known issue;
- the post-p14 plain split case;
- `capabilities_plans_keep_complete_native_cli_and_mcp_results_above_read_frame`;
- `all_native_read_families_keep_complete_results_through_cli_and_mcp`;
- `management_evidence_reads_the_same_owned_i4_publication`;
- `combined_subset_refuses_ambiguous_followup_and_routes_one_index`;
- `post_p14_default_project_union_preserves_healthy_member_after_source_ancestor_loss`;
- `permanent_trim_fences_retained_grants_and_preserves_native_cli_mcp_results`.

The batch failure set changes from run to run, and every case checked alone
passed. combined_reads is therefore load-sensitive at three threads, even
without the branch. This is not yet a known issue. It needs an owner and a
decision. Clippy for `airk-https --all-targets -D warnings` passed, and
`git diff --check` passed. Evidence is under `temp/base-suite/` in the child
worktree. Retained fixtures, 843 MB, are under
`wb-base-green-source-scratch`.

## 6 December 2026 · Service-starting status for the 1.9 gate

The G1 upgrade step `10-after-index` refused with `scoped_status_timeout`
60 s after the 1.8.220 service started. The diagnosis on
`prep/upgrade-status-fixes` showed that the 2 s scoped status deadline
dates from 13 November. Status itself reads only the store. The failed
read ran while the model helper was still warming up: it turned ready
78 s after start on 1.8.220 and 153 s after start on 1.8.219. The
cause is a correlation, not a proven lock. The user chose a typed
starting status for 1.9. The coordinator approved the wire change as a
contract decision, recorded in the
[project connection contract](../../crates/airk-frontend/src/project_client/CONTRACT.md#service-starting-status-6-december-2026-coordinator-contract-decision).

When the setup or observation deadline expires and the service reports
an uptime under 300 s, the scoped status read returns a successful status
with `index_error.code: service_starting`, the stage and
`warm_up: {uptime_ms, startup_window_ms}`. Readiness is unknown and
publication, files and chunks are null. Deadlines are unchanged. Other
refusals keep their codes, and combined status keeps
`combined_status_timeout`. The VS Code headline reads `starting…`. G1
polls this status every 5 s, up to `-StartupDeadlineSeconds`
(default 300), before `10-after-index`, and never retries a refusal.
Branch commits: `f2ee7e357` normalizes the per-service grant digests in
the `same` comparison, `f0857649c` gives an out-of-range
`service logs --limit` a usage error, and the service-starting commit
follows them.

Validation used `TYAI	dotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`, 16 Cargo jobs, the
Windows incremental default and the worktree's own `target`.
- Warnings-denied Clippy for `airk-mcp`, `airk-frontend` and
  `airk-https` with all targets passed in 2 m 18 s.
- `cargo test -p airk-mcp --lib unified::scoped_tests` passed 13 of 13
  selected tests, with 198 filtered, in 2 m 59 s including compilation.
- The VS Code compile passed, and `explorerStatus.test.js` passed 12 of
  12.
- `scripts.tests.test_compare_reads` passed 4 of 4.
- The fixture generator `--check` passed.
- The integrated runner's section 10 `-WhatIf` lists
  `10-after-index-startup-1` and created no files.
- `scripts.tests.test_container_inputs` has two failures that also occur
  on the base: missing manifest entries for
  `packages/admin/src/AgentRecovery.tsx` and
  `fixtures/split/i2/workbench_lifecycle/copilot_trust_feedback.json`.

Not run: the installed gate rerun, the full suites and macOS.

### Copilot review corrections for the service-starting status

The Copilot review of `773d06938` had three findings, all fixed.
- **P1, probe identity.** The warm-up probe accepted any same-version
  Health peer. `Backend` now records the service incarnation of each
  `airk_status` connection and requests Health with that
  `expected_instance`. The reply must name the same instance. Without a
  recorded instance, nothing is sent.
- **P1, VS Code headline.** It let retained pause, running, route and
  freshness presentation replace `starting…`. Starting now precedes them
  all in `headline`.
- **P2, runner deadline.** The G1 warm-up wait now uses one absolute
  deadline. Each probe's wall limit is the time left, and a probe
  finishing after the deadline fails whatever it returns.

### Per-request warm-up incarnation

The recheck of `8ef3f9f63` found that the recorded status incarnation
was backend-wide, with the latest write winning. A concurrent status
request, or one whose setup timed out before reaching a connection,
could probe another request's instance. Each scoped status request now
carries its own `StatusDispatch` task-local. The backend records the
dispatched connection's incarnation there, and the deadline handler
passes that instance to `service_startup`. The global record is gone.
A setup timeout reaches no connection, so it sends no probe and keeps
its refusal; the starting status now comes only from the observation
stage. The shared fixture's six setup cases now expect the refusal.

### 6 December 2026 — Classification of the 1.8.220 G5 browser failures

Dispatch `task_fa9d7c7bd811` classified the G5 receipts in
`wb-gate-ready/temp/integrated-suite/browser-20261206T234549.6560709Z`
(harness source `f323410b3`) on `prep/web-gate-fixes` from `0a2a09601`. The
shell and default owner matched `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. Installed 1.8.220 was only
read: the tools call, storage and project listings below changed nothing. No
paid calls, Cargo builds or service restarts ran.

| Case | Classification | Evidence | Follow-up |
| --- | --- | --- | --- |
| 5.1 | Harness: live data location | The CLI and I3 storage reads differed only in the data location (45 files, 230,648,755 bytes against 48 files, 230,648,828 bytes). Usage databases and their SQLite side files change between reads. `f4d14b1dc` did not settle this comparison. | `2fb8b8b71` requires agreeing CLI reads before and after the I3 read |
| 5.2 | Product gap against the gate condition, pre-existing | Admin index library and detail show no readiness or file count. The 1.8.219 "pass" matched `1441` inside a fixture path (`editor-20261206T121441…`). | Scope decision: add index status to Admin or amend 5.2 |
| 5.3 | Product defect from `62f35be33` (M24, 12 November) | The data-root default effect ran after paint with a stale untouched flag and replaced a value typed in the same frame. | `7539642f8` derives the default per render |
| 5.4, 6.2 | Harness defect from `f186b5507` | The harness passed `--project` with `--index`; `airk tools call` has refused that since `7dfc5fcc5`. `--set <project>` with the browser's arguments exits 0. | `2fb8b8b71` |
| 5.7 | Harness race | The failure capture lists all five installed clients; the check read the page before the roster settled. | `2fb8b8b71` waits for the settled roster |
| 5.8 | Harness expectation | Stop, start, the new instance and the recovered page all completed. Only the Stop POST and health polls refused during the deliberate stop. | `2fb8b8b71` declares that outage window |
| 5.10 | Product parity gap, pre-existing since U110 (`db26edae5`) | I3 differs from CLI and MCP in owner (`admin`/`agent`), the owner-derived scope identity and fingerprint, and the open route's `read_scope`. MCP matched the CLI. | Contract decision on transport identity and `read_scope` in I3 |
| 6.3, 6.5 | Harness defect | The graphical Workbench shows cited lines only after Inspect source (`889e03901`, 3 December); the capture shows the citation selected. | `2fb8b8b71` |
| 6.4 | Consequence of 5.3 | Blocked because 5.3 did not publish the fixture. | Rerun with 5.3 |
| 6.6 | Harness expectation | The check read the index set's `default_indexes` field, empty for every set. Workbench reads the whole set, which equals the folder CLI scope. | `2fb8b8b71` compares the two read scopes |
| 6.8 | Harness expectation | The page showed its typed transport alert ("The service did not answer…"), which the filter did not match; the refused in-flight search was the designed outage. | `2fb8b8b71` |

No G5 case traced to the post-upgrade embedding refusal; the web searches in
5.4 and 6.2 returned scored results.

Checks: the serialized Admin suite (`node --test --test-concurrency=1
test/*.test.mjs` in `packages/admin`, including the Workbench DOM tests) passed
294 of 296 with two opt-in skips in 107.9 s. After `npm run compile --prefix
packages/vscode` (20.3 s), the serialized shared UI suite passed 253 of 254
with one opt-in skip in 70.8 s. The browser harness tests passed 7 of 7, and
`Invoke-BrowserSuite.ps1 -WhatIf` listed all 19 cases. Admin typecheck and the
sealed asset check passed, as did the repository and whitespace checks. No
native code changed, so no Rust tests ran. The installed G5 rerun on the next
candidate remains the qualification step.

**5.10 ruling (coordinator dispatch `task_b554b0c2acf7`).** The differences
are documented per-transport identities, not a parity defect. Each transport
admits a read under its own selection owner plane: `SelectionOwnerKind` in
`crates/airk-core/src/scope_records.rs` names W4 window, A2 admin and U105 open
agent, and the A2 grant in `crates/airk-https/src/admin_plane/CONTRACT.md`
carries `owner: Admin` with that plane's `scope_identity`. The reviewed native
parity check (`owner_neutral` in
`crates/airk-cli/tests/combined_reads/management_evidence.rs`, `48ac3ff87`)
already neutralizes the owner, `scope_identity` and scope fingerprint as
read-owner identity. `read_scope` is the scope-resolution observation the
open route adds (U110, `db26edae5`, `open_reads.rs` `with_scope`). Per
[read-interface parity](../read-interface-parity.md), such interface-added
scope observations are retained when present and distinguished from indexed
evidence. The 5.10 comparison now normalizes exactly those fields and the
scoring disclosure's copy of the same selection. Before doing so, it checks
that the scoring copy equals the read's selection, that `read_scope` names
exactly the read's members, and that each digest has the right shape. Members,
memberships, revisions, publication, scores and hits stay exact. On the saved
G5 receipts, I3 and MCP now equal the CLI. The `scripts/tests/test_compare_reads.py`
tests passed 9 of 9, including five new plane cases. The browser Workbench's
I3 search also carries no `read_scope`, while
[agent integration](../agent-integration.md) lists Workbench among the
surfaces that retain it. That sentence describes the VS Code Workbench's
window route, and the browser route was not changed.

## Load-sensitive Combined Reads investigation (7 December 2026)

The user accepted the load-sensitive Combined Reads group as a 1.9 known
issue (`de8c5bedf`) while the investigation continued. Evidence came from
this worker's runs and from the service-starting author's repeats. The
author reproduced the problem with three cases at three threads on the base
(`16511fd5`). The failures fall into two classes.

**HTTP connection class: test client defect, fixed.** The gateway's Hyper
`header_read_timeout` of 15 s also closes a keep-alive connection that waits
that long for its next request head. The new paused-clock regression
`idle_keep_alive_connection_closes_after_the_header_read_timeout` shows the
connection open at 14 s idle and closed by 16 s. That bound on idle clients
is intended. The shared fixture client `HttpMcpSession` held one connection.
When a loaded batch left more than 15 s between MCP calls, the first call
failed with os error 10053 and every later call reported "connection was not
ready". Commit `eb5a03d08` opens a fresh TCP connection before a send when
the old connection is closed or the previous request is 10 s old. No
request is replayed. In the 102-case batch at three threads that followed
(`10855e2a`), no case failed with 10053 or "not ready". Earlier batches had
several such failures each.

**Native deadline class: load latency, not wrong results.** Every
management request has a 3 s reply deadline (`ServiceManagement::request_guarded`,
unchanged since 1.4.4). The same management thread runs the maintenance
tick every 250 ms: `advance_maintenance_plans`, catalog `resume_pending`,
`advance_split`, missing-source work and the clean-break tick. A request
queued behind a slow tick receives the documented retryable outcome:
`registry_busy` for a Job read, otherwise
`registry_response_unknown_retry_with_key`, which the Admin plane surfaces as
`admin_outcome_unknown`.

Temporary timing probes (not committed) measured ticks of 5.16 to 5.17 s in
three separate fixture services. All three ended within 12 ms of each other.
A second run measured 1.86 s inside `advance_maintenance_plans` and about
0.7 s inside `advance_split`. A 100 ms sleeper thread recorded no oversleep,
so the processes were not stalled. CPU stayed near 22 %, while the disk
queue reached 182 with write latency up to 197 ms. The ticks are therefore
waiting on synchronous storage I/O on a shared, busy volume. They are not
CPU-bound, and no cross-process AIRK lock was found. The confirming batch
left these failures:

- `registry_response_unknown_retry_with_key`;
- `client_request_unavailable`;
- `resource_configuration_outcome_unknown`;
- `scoped_status_timeout` with `retryable: true`;
- the semantic split known issue.

None of these was a wrong result. The failing tests treat a documented
retryable outcome of an observation as fatal.

Two follow-ups need decisions, so none is applied here:

- **Product.** Move storage-bound maintenance off the request actor, or
  let status reads bypass it, so that reads keep the 3 s deadline while
  splits, policy completion or indexing are flushing.
- **Tests.** Let observation polls that re-read the same accepted ID (Job,
  CatalogReceipt, CatalogSplitStatus, CatalogPolicyStatus) treat the
  documented retryable read outcomes as a re-read within their existing
  deadline. The known issue at
  [airkctl configuration inspection polling](known-issues.md#windows-native-validation)
  is the same pattern in a product client.

## 6 December 2026 · Resident-project caps (user decision, `prep/memory-reservation`)

Cause of the Neo refusal. On the 8 GiB Neo, the default Balanced preset gives a
2 GiB limit. With six processors, one project running a job reserved 160 MiB for
the service and watcher, 512 MiB for the shared model, 512 MiB for the resident
and 768 MiB for the job. That sum is exactly the observed 2,046,820,352 bytes.
The computed resident limit `(2048 − 512 − 160 − 768) / 512` is one, so the
second project was refused with `project_capacity_busy`. Shared models were
already charged once per service. GPU sessions were not charged.

Superseded attempts. Commit `7b911f2f6` lowered the per-resident charge to
256 MiB. Copilot's review found the charge unsupported by the measurement
(P1), and the docs kept a one-resident sentence (P2). The commit was replaced
before landing. A two-resident floor that raised the 8 GiB budget to 2,464 MiB
was implemented and then dropped, uncommitted, when the user chose
conservative limits.

User decision. 8 GiB machines keep one resident project. The effective resident
limit is `min(computed, cap)`, with 512 MiB per resident unchanged. Balanced
and Responsive caps are 1, 2, 4 and 8 for detected memory below 15 GiB, 15 to
below 30, 30 to below 60, and 60 GiB or more. The thresholds sit below 16, 32
and 64 GiB because Windows reports installed memory slightly low. Throughput
doubles the caps (2, 4, 8, 16), so a larger preset really admits more. An
explicit memory override is uncapped. The coordinator approved these choices.
On default Balanced with eight processors, residents go from 1, 4, 12, 27 and
32 to 1, 2, 4, 8 and 8 for 8, 16, 32, 64 and 128 GiB.

Validation on Windows (identity `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`, new files owned by it).
`python scripts/dev-check.py -p airk-kernel` (Clippy, no default features,
`-D warnings`, incremental on, target `wb-mem-reservation/target`, 16 jobs)
passed. `cargo nextest run --profile ci -p airk-kernel --no-default-features
--locked --timings -E 'test(service_resources::)'`, run
`ee5d0ab5-295b-44e1-8546-3d32b0a2c26e`, ran 18 tests, all passed, 572 skipped.
The new expectations are worked by hand.
## 6 December 2026 · Resident-cap refusal message (contract decision)

User decision: carry the cap message only on the MCP agent path for this
release, with Help. `airk_core::service_resources::resident_capacity_message`
owns the text. The supervisor raises `ConnectionSetupPending::ResidentCap {
resident_limit }` only when the admission wait reason is `resident_capacity`.
Memory budget, pressure and policy refusals keep `ResidentCapacity`, and both
keep the code `project_capacity_busy`. For a cap, the MCP scoped setup-failure
envelope (`airk_mcp::remote::scoped_scope_resident_cap_failure`) adds the
advisory `error.message` and `error.resident_limit`. Its retry fields are
unchanged. The Help source `recovering-errors.md` gains a "Project capacity
busy" case in the same words. VS Code, Admin and the CLI keep the bare code;
a known issue defers them to 1.9.x. The generated Help manifest and Admin
assets are not regenerated in this commit. The Help source change is handed to the coordinator for the macOS seat's
shared Help regeneration.

Validation on Windows (`TYAI\tdotn`): `python scripts/dev-check.py -p
airk-core -p airk-mcp -p airk-supervisor -p airk-frontend` passed. Nextest run
`2d31b714-4ec5-4faa-8a71-a53ee6ec7732` (`--no-default-features`, packages
airk-core, airk-frontend and airk-kernel, filter: message tests, both setup
rejection tests, setup log codes and `service_resources::`) ran 32 tests, all
passed, 1,189 skipped. The message text for N=1 and N=2, the exact cap envelope
in its structured and text views, and the bare memory refusal are checked
against hand-written expectations. `airk-service` and `airkctl` were not
compiled for this change. A grep found no exhaustive match on
`ConnectionSetupPending` in them.
## 6 December 2026 · Resident cap limited to new-resident admission (Copilot P1/P2)

Copilot's review of `41e563875` found that the capped value replaced the shared
computed resident limit. That changed query headroom and, through it, job
admission and optional reservations: on 16 GiB Balanced it reserved two slots
instead of four (P1). The cap now lives in its own field. It applies only in
`may_start_resident`, `resident_wait_reason` and the reported `resident_limit`.
Query headroom, job admission, optional reservations and pressure use the
uncapped computed limit as before. The new tests (P2) cover the preset matrix,
Balanced, Responsive, Throughput and the 8 GiB override at 8, 16, 32, 64 and
128 GiB, with unchanged query headroom. They also cover one byte below, at and
above 15, 30 and 60 GiB for each preset, and a 16 GiB job that still gets one
extraction thread and 768 MiB. All expectations are worked by hand.
Validation on Windows (`TYAI\tdotn`): `python scripts/dev-check.py -p airk-kernel`
passed. Nextest run `edf9bc21-37ab-42d7-bae9-08bc7a06ffed` (airk-kernel,
`--no-default-features`, `test(service_resources::)`) ran 20 tests, all passed,
572 skipped. Run `bd10c50e-3ada-4cbd-9cc9-1bfa1b41b213` (airk-supervisor,
`--no-default-features`) ran 92 tests, all passed, 2 skipped.

## 6 December 2026 — Marketplace README and Help placeholder regressions

- **12.6.** The 1.8.219 session was saved under the automatic window-scope
  key. After the upgrade, 1.8.220 reads under the stored default and lists
  `service.project` sessions, so the earlier session is not offered. It
  remains on disk. The user decided on 6 December that 12.6 needs no
  product change and no known issue, because no 1.8.2xx installation
  exists outside this machine. Session-history keying stays as it is,
  and the harness is unchanged.

Two extension unit tests that the gate-fix run first treated as unrelated are
regressions on the integration head.

- **README opens with Requires AIRK Service.** a682628d9 (cherry-pick of
  c38b1d030, the 1.9 Marketplace listing) put an introduction and a
  screenshot ahead of the section. U59 (split plan) requires the listing to
  open with the AIRK Service requirement, and no decision changed that. The
  introduction now follows the requirement under **What AIRK does**.
- **Every route has exactly one help topic.** That test also requires Help
  bodies to contain no links or markup (`<[a-z]`). 3f9c47c7d (cherry-pick of
  a9280071) added `<project-folder>`, `<indexed-path>` and `<hash>` to the
  citation snapshot command. f8ed0a236 added `'<folder>'` to the Copilot
  folder-trust commands and `/trail <session>` to the console guide. The
  placeholders now use the uppercase form the Help already uses (`FOLDER`).
  The native catalog, the shared manifest and the sealed Admin assets were
  regenerated on the preparation branch. That branch also carried the
  Explorer `searchView` change from 38460cd4c. Integration regenerates
  the outputs from the reviewed text fixes and the integrated source.

Run as `TYAI	dotn` in the `prep-extension-gate-fixes` worktree, with its own
`target/`, 16 jobs and incremental compilation on.
`cargo nextest run --profile ci -p airk-mcp --lib --no-default-features --locked --offline --timings -j 16 -E 'test(help_content_manifest_matches_native_owners) | test(ui_pilot_help_native_cases)'`
with `AIRK_WRITE_HELP_CONTENT=1` and `AIRK_WRITE_UI_PILOT_HELP=1` passed 2
tests with 207 skipped in 168 s including the build (run
`d1286aa2-ad61-418b-9ca8-7f5de67b2669`). `build-explorer.cjs
--write-help-manifest`, the Admin build and `npm run check --prefix
packages/admin` exited 0.

## 6 December 2026 — 1.8.220 editor gate failures (sections 12 and 13)

The 1.9 installed gate ran sections 12 and 13 against installed 1.8.220
and its VSIX (`wb-gate-ready/temp/integrated-suite/editor-20261206T232417.4501339Z`).
None of the failures depend on the post-upgrade embedding refusal. Every
failed search settled with ready semantic coverage, and the only native
refusal is 13.9's deliberate Stop.

The installed AIRK stores a workspace default for munarium (one index, no
index sets, applied 12:25:09.420 UTC). Read-only `airk --root <munarium>
scope resolve` confirmed it. Since 747e96ab5, the CLI and the editor read
that folder through native Open admission with an `agent` selection, not
the automatic window scope that 1.8.219 used. Four defects in the editor's
Open route came from that commit:

- **13.4, 13.5, 13.7.** Workbench search and selection search passed no
  expected scope to `scoredSearch` on the Open route, but the service
  attaches scoring metadata to a human Open read. Every scored reply was
  refused with "The Search reply differs from the live search scope".
  `openSearchScope` now binds scoring to the reply's own `agent` selection,
  after checking its indexes against the stored default the window
  resolved. `scoredSearch` keeps every existing check, and a scoring scope
  from any other selection is still refused.
- **13.2 and 13.8.** The Explorer sent its Open read through `tools call`
  in terse mode, so the service neither scored it nor returned the full
  body. The editor also showed the complete native result only for
  combined or scored replies. The Explorer now sends `response_mode: full`,
  matching the CLI folder search, and always keeps the complete native body
  of an Open read.
- **13.9.** Retry search disappeared after Start. On the Open route, the
  Explorer keyed its scope identity on `readRoute()`, which is absent while
  the window-scope capability reconnects or after a failed re-resolution.
  That looked like a scope change and discarded the retained search and its
  retryable failure. The installed receipt shows an empty search form after
  Start. The unit regression reproduces the class, but the exact
  intermediate route is inferred because the editor logs do not record it.
  An unresolved stored-default route now suspends, as `checking` already
  did. An explicit Clear still resets.

Two cases are environment, from the same retained default:

- **13.10** requires the covering-index fallback, but a stored default
  takes precedence (1.8.220 release-note entry above). The case now
  records `scope resolve` and reports `blocked` when a stored default
  applies to munarium. It no longer reports a product failure.
- **12.6.** The 1.8.219 session was saved under the automatic window-scope
  key. After the upgrade, 1.8.220 reads under the stored default and lists
  `service.project` sessions, so the earlier session is not offered. It
  remains on disk. The upgrade-history question was open during this run.
  The 6 December decision appears in Marketplace README and Help placeholder
  regressions. The harness is unchanged.

12.8 remains the runner's known PATH-shim issue.

Validation ran on `prep/extension-gate-fixes` in the
`prep-extension-gate-fixes` worktree as `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. No paid calls ran, and
the installed AIRK, the service and munarium were not changed. npm
dependencies came from the local cache.

- `npm test --prefix packages/vscode` ran 1,149 tests: 1,139 passed, 2
  were skipped and 8 failed. None of the 8 is in a changed file. Six need
  the ignored `artifacts/` directory, which a fresh worktree lacks. Two
  check README and bundled-help text that this change does not touch.
  The four new regressions passed.
- `node --test scripts/integrated-suite/extension-suite.test.cjs` passed
  8 of 8.

The installed rerun of sections 12 and 13 belongs to the gate seat.

## 6 December 2026 — Open-read scoring bound to the captured stored default

The Copilot security review of 38460cd4c
(`wb-install/temp/extension-gate/REVIEW.md`) found one P1. `openSearchScope`
derived the expected scoring scope from the reply itself. It accepted a reply
for a subset of a direct default, any index under a set-based default, and a
reply under a default changed elsewhere during the read.

The Explorer and both Workbench Open searches now capture the stored-default
route before sending. When a reply carries scoring,
`WindowScope.openDefaultSelection` resolves that captured default from the
catalog at the reply's admitted catalog revision. The result is the direct
indexes plus the scoped members of each index set, with the sets as Projects,
and, for each index reached only through sets, the sets that grant it. A
directly named index reads whole. `openSearchScope` binds scoring only when the
reply's `agent` selection equals that resolution exactly. A combined reply
must have the same indexes and the same set Projects. A single-index reply
must have the one index with exactly its granting sets. A subset, a superset,
another set expansion or a different Project attribution is refused.
`WindowScope.confirmWorkspaceDefault` then re-resolves the folder natively. If
the default changed, scoring is refused with "The stored workspace default
changed during the read. The results are out of date", the prior Explorer
result stays marked stale, and the window resolves the new default.

The regressions write their expected selections out independently: exact
direct, exact mixed direct-plus-set, subset, superset, unrelated set
expansion, wider set attribution, dropped set Projects, a reply under
another stamp, and a default changed during the read, in the Explorer and in
Workbench. `WindowScope` expands a set across two catalog pages, omits
an empty-scope membership, refuses another catalog revision, and re-resolves
a replaced default.

The 9c10a3a44 README reorder left the download link at the site root, which
a682628d9 had shortened. 769bc86fb restores the reviewed page
`https://airk.ioka.io/index.html` that U59 and the Download action use.

## 6 December 2026 — Open-read scoring resolved at request time, fail-closed

The Copilot recheck of dbd537608 (`wb-install/temp/extension-gate/RECHECK.md`)
found two gaps. The expected selection was still expanded at the reply's
revision, so membership drift between request and admission could widen the
accepted scope. Combined replies also did not bind each member's set grants.
The coordinator directed that editor scoring is display enrichment and must
fail closed.

`WindowScope.openDefaultSelection` now reads the catalog's current revision
before the read is sent. It expands the stored default at that revision and
records the revision with the selection. Nothing about the expected selection
comes from the reply. `bindOpenScoring` accepts scoring only when the reply
was admitted at that same revision and its `agent` selection equals the
request-time selection exactly. For a combined reply, every member body must
observe its own index with exactly the sets that grant it, or none for a
directly named index. A member whose grants cannot be read exactly withholds
scoring.

The ordinary results always still show. A revision change or a default
replaced during the read withholds scoring and marks the Explorer result
stale. Any other mismatch withholds scoring with the reason shown, in the
Explorer warnings and in a Workbench `scoringWithheld` note.

The regressions write their expectations out independently. They cover the
revision race in both directions, membership drift under an unchanged
default, grants swapped between members with the same union, a member read
whole, a member attributed to another set, a member body with no scope
observation, a member observing another index and a missing member, along
with subset, superset and Project cases. They also check, in the Explorer and
Workbench, that the default is resolved before the request is sent.

`npm test --prefix packages/vscode`, with the ignored `artifacts/` directory
present, ran 1,150 tests: 1,148 passed, 2 were skipped and none failed. The
Admin build and check passed after the reseal.

## 6 December 2026 — Open-read scoring: unranked member stamps and Workbench stale marking

The second Copilot recheck (`wb-install/temp/extension-gate/RECHECK2.md`)
confirmed the request-time capture and the per-index grant comparison, and
found two narrow gaps in 4abc14ce4.

- A combined member with no ranking row escaped selection-stamp validation,
  because `scoredSearch` validates stamps only on ranked rows.
  `bindOpenScoring` now requires every member body to observe the reply's
  exact agent stamp: the same owner, scope identity and catalog revision.
  A member whose stamp is missing or different withholds scoring for the
  whole reply.
- Workbench showed the "may be out of date" note but did not mark the
  ordinary result stale. `SearchState.resultStale` is now set on a catalog
  revision change or a replaced default, exactly as in the Explorer, and the
  status line reads "Out of date". A mismatch at the same revision is not
  stale.

The regressions give an unranked member a different owner, scope identity
or catalog revision, or no stamp, and check the Workbench stale flag for an
exact bind, a revision race, a same-revision mismatch and a replaced default.
The Workbench fixture now keeps each member's native results, so the
ordinary results are shown to remain.

`npm test --prefix packages/vscode` ran 1,150 tests: 1,148 passed, 2 were
skipped and none failed. The Admin build and check passed, and the sealed
assets did not change.

## 6 December 2026 — Stale marking for unscored Open replies

The third Copilot recheck (`wb-install/temp/extension-gate/RECHECK3.md`)
found no P1 and one P2. Workbench checked the request-time revision and stored
default only when a reply carried scoring metadata. With scoring off, or with
no candidates, a reply admitted after a catalog change or a replaced default
was shown as current.

Every Open reply is now checked, scored or not. `openRevisionChanged` compares
the reply's admitted revision with the request-time resolution, and the
stored default is re-resolved after the read. If either changed, the ordinary
results are marked stale. The Explorer had the same gate and now applies the
same check, with an out-of-date warning. A confirmation that fails marks the
results stale. A host without the confirmation method does not.

A new test sends unscored Workbench replies and checks the results at the
same revision and default, after a revision race, and after a replaced
default. `npm test --prefix packages/vscode` ran 1,151 tests: 1,149 passed, 2
were skipped and none failed. The Admin build resealed its assets and the
check passed.

### 6 December 2026 — Admin index readiness and file counts (contract change)

**User decision, 6 December 2026.** In 1.9 the Admin Indexes page shows each
index's readiness (ready, indexing, needs attention or failed), its file count
and its vector or semantic status. This closes the 5.2 scope decision in the
table above. Dispatch `task_0c56dbbacab2` did the work on
`prep/admin-index-readiness`, cut from `prep/web-gate-fixes` at `025068096`
(which contains `7539642f8` and sits on `tylerje/wb-integ` `0a2a09601`), in the
child worktree `wb-admin-readiness/temp/air` with its own Cargo target. The
shell, default owner and every changed or created file matched `TYAI\tdotn`,
SID `S-1-5-21-3678370870-3858642417-826968105-1002`. The installed AIRK was
not touched and no paid call ran.

**Finding.** No I3 reply carried these fields. `indexes.list` returns
registrations and `indexes.progress` returns one job's work. The read that
`airk index status` uses is the `airk_status` tool. A browser Admin page in the
service space had no route to it: `search.select_scope` is refused there, and
a project `search.call` needs a project space.

**Contract change (I3), under the user decision above.**

- New admin-only read row `indexes.status` (table `method` `IndexStatus`,
  plane management, `admin_local_read`, no request key) in
  `fixtures/split/i3/admin_operations.json`.
- New Rust-owned request `IndexStatusRequest { index_id }` in
  `airk-endpoint` `admin_contract::local`, added to the I3 schema roots. The
  schema and both TypeScript copies were regenerated; nothing was handwritten.
- The reply adds no type. It is the native `tool_result` envelope with the
  complete `airk_status` body, so every field the CLI prints reaches the page.
- `AdminPlane::index_status` builds a single-index selection from the current
  catalog and runs `airk_status` through the existing selected-read path, with
  a selection held for that request only. There is no second status
  implementation and no counting in the page.
- No persisted format, digest input or `airk-state/1` shape changed.
- Recorded in the [endpoint contract](../../crates/airk-endpoint/src/admin_contract/CONTRACT.md#index-status)
  and the [admin plane contract](../../crates/airk-https/src/admin_plane/CONTRACT.md).

**Sweep of the same pattern.** The reviewed mapping test
`rows_without_a_control_method_follow_the_reviewed_mapping` already failed on
the base for `workbench.client_inventory` (from `503f0e1d9`): a row served by
the plane's own handler names no `ControlMethod` and had no mapping. The
mapping now has `Served::Local` for `WorkbenchClientInventory` and
`IndexStatus`, the generic call path refuses such rows as before with 400
`admin_malformed_request`, and the test and contract table list all three
rows.

**Page behavior.**

- Each active index row, and the open index's overview, shows a readiness
  badge, `Files: N`, `Semantic: …` and a reason where one applies. The complete
  native result is one click away. A retired index gets no status read.
- Status is read one index at a time, so a full page holds one of the 16
  admin request slots.
- Service starting (decision 84): the row says "Service starting" with the
  service's message and no file or semantic field. The page reads that index
  again every five seconds while it is visible.
- Missing or refused status: "Status unavailable" with the refusal code or
  the transport reason, and no number. Refreshing a row clears its earlier
  numbers before the new reply arrives.
- The fields are read with the editor's `statusSummary` and
  `semanticExplanation`, so Admin and VS Code interpret the status the same
  way.

**Gate case 5.2.** The harness now reads the row's own status element
(`data-index-status`, `data-field`, `data-value`), compares its state, file
count and semantic state with `airk index status --index`, and compares the
I3 `indexes.status` body with the CLI body for publication, readiness and
counts. It no longer matches page text, so a number inside a folder path
cannot pass.

**Checks, each run once on the final source unless noted.**

| Check | Result |
| --- | --- |
| `python scripts/dev-check.py -p airk-https -p airk-endpoint --incremental off` (format, Clippy `--all-targets --no-default-features -D warnings`; target `temp/air/target`, 16 jobs) | Pass. Cold run 2 min 28 s to the first compile error in my test file; final warm run under 1 min |
| `cargo nextest run --profile ci -p airk-https -p airk-endpoint --no-default-features --locked --timings` | 197 of 197. The first run had 195 of 197: one wrong assertion in a new test, and the mapping test above |
| Serialized Admin Edge suite, `node --test --test-concurrency=1 test/*.test.mjs` in `packages/admin` | 304 of 306, two opt-in skips, 133 s |
| Shared UI suite after `npm run compile --prefix packages/vscode`, serialized over `packages/ui/test/*.test.mjs` | 253 of 254, one opt-in skip, 94 s |
| Admin asset check, `npm run check --prefix packages/admin` | Pass after rebuilding the sealed assets |
| `python scripts/dev/contract_types.py i3 --check` and `admin_contract_schema_matches_the_checked_in_copy` | Pass |
| Browser suite harness tests, `node --test scripts/integrated-suite/browser-suite.test.mjs` | 10 of 10 |
| `python -m unittest scripts.tests.test_container_inputs scripts.tests.test_service_runtime_build scripts.tests.test_contract_types` | 68 run, 3 skipped, pass |
| VS Code `explorerBoundaries`, `management` and `explorerStatus` tests | 40 of 40 |
| `scripts/check-repo.ps1` and `git diff --check` | Pass |

New tests: 5 native (`admin_plane::local::tests::index_status_*`), 9 pure
Admin cases, 1 Admin Edge case covering ready, indexing, failed, service
starting and status unavailable, and 3 harness cases.

**Limits and follow-ups.**

- Not run: the installed G5 case 5.2. It needs a candidate built from this
  source. The field comparison with the installed CLI is therefore unproven,
  including whether the CLI default and the page's full response mode return
  the same count fields.
- The "service starting" status itself is produced by the unlanded commits
  `02266f323`, `bd6aa3db5` and `096125771` on the integration worktree. This
  branch renders that shape and tests it with literal payloads; it does not
  contain those commits.
- The VS Code management view hosts this page without a browser session, so
  its rows say "Status unavailable" with that reason. Deferred: a native-owner
  route for the same read.
- The 1.9.0 release text was not edited; its owner is the release-docs
  branch.
- Disk: C: had 1,113,517,039,616 bytes free before the first Cargo batch and
  1,059,330,928,640 after the last, with other seats building. This target
  held 3.7 GiB; the checks ran with incremental compilation off. After the
  commit, with no Cargo, rustc or link process on it and the human SID as
  owner, `temp/air/target/debug` (including `debug/incremental`) was deleted.
  The Cargo timing reports remain. C: then had 1,055,428,157,440 bytes free.

### 6 December 2026 — Diagnosis of the 1.8.220 gate failures in 6A and the G3 rerun

The worker used `prep/agent-turn-gate-fixes` from `tylerje/wb-integ` at
`0a2a09601`. The shell, Explorer session and default owner matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`. The
evidence is the signed gate record `a75bb8b1f` and its receipts under
`wb-gate-ready/temp/integrated-suite/` (agents
`20261207T000706.6255795Z-6674fa`, G3 rerun `20261206T235336.6821245Z`). The
installed 1.8.220 was read only: `trail_query`, `library show`,
`settings permission … show`, `service logs --all` and `--raw`. No agent turn
or paid model call ran.

| Finding | Class | Evidence | Fix |
| --- | --- | --- | --- |
| Claude turns had no AIRK tools | Product, decision 78 | Claude answered that `find_code` and `read_document` "aren't available in this session". The host launches Claude 2.1.330 with `--safe-mode`. Its bundle keeps only `type: "sdk"` MCP servers in safe mode and drops the turn's stdio server. The 1.8.219 receipts show the same reply. | The host now declares the turn server as an `sdk` entry and answers Claude's `mcp_message` control requests through the same recording relay. It refuses the turn if Claude's init frame lacks the connected server. Tests: `claude_safe_mode_tool_calls_reach_the_turn_recording_relay`, `claude_turn_connection_survives_safe_mode_in_every_edit_mode`, `claude_init_must_report_the_connected_turn_server`. |
| Codex 6A.2 failed although its calls were recorded | Harness | The trail holds two `mcp_read` witnesses at catalog revision 54. `find_code` completed with citations. `read_document` with `{"index":"idx_8c60…","path":"payout_export.py"}` (matched by argument digest) was refused: the document reader refuses code files with `use_file_tools`. | The 6A prompt now asks for `read_document` on the fixture's `payout-spec.md`. |
| `revision_unavailable` markers | Not a defect | Host and stream observations carry no publication, so the contract requires the gap (`CONTRACT.md`, trail `publication`). `mcp_read` rows carry the pinned publication and no gap. | None. |
| 6A.6 `workbench_recording_unavailable` | Harness | The reopen step typed `/trail` in a new console that has no turn. The console asks for the session ID. The installed `trail_query` reopened the Claude session by ID. | The reopen and render steps now type `/trail <session>`. |
| 6A.3 edit absent from the trail | Product gap, deferred | Claude and Codex edited the fixture (tree hash changed), but no producer writes `FileAction { Edit }` for Workbench turns. Only hook receipts could, and safe mode disables hooks. | Needs a witness design (client stream or host observation). Owner: coordinator. |
| Copilot 6A.1 and 6A.3 refused | Environment | The ACP session returned "Authentication required". | User signs in to Copilot. |
| Claude coordinator `airk-child` tools | Product, deferred | The same safe-mode rule drops this stdio server. Serving it from the host needs a new peer-attestation design for the child gate. 6A.5 was skipped, so the gate did not observe it. | Security-reviewed redesign before Claude sub-agents are claimed. |
| Payout fixture index left in the catalog | Product (CLI) and harness | `library change` `delete_project` returned `registry_response_unknown_retry_with_key` after the service's 3 s reply window. The live catalog shows the delete committed at revision 55. The runner stopped before retiring `idx_8c60ff704f8b60a0aa88f6299b57c80a`. | `library change` replays the identical keyed apply for up to 15 s; the coordinator returns the saved receipt. Test: `unknown_apply_outcome_replays_the_same_request_until_a_receipt`. The index still needs retirement before the rerun. |
| 4.6-off `scoped_connection_unavailable` | Product | Service log `scoped_connect_previous_workers_draining` at 00:03:40.98 UTC after the munarium worker's idle stop at 00:02:15. The selection connect made one attempt, although the project_client contract says typed transients are retried. The next identical search passed. | The selection connect uses the brokered path's `retry_setup` budget with a fresh grant per attempt. Test: `selection_setup_retries_a_draining_worker_with_a_fresh_grant`. |
| 4.6-off-nonsense-text | Product, partly explained | `scoped_connect_other` at 00:05:00.70 UTC, then munarium `worker_failed` 25 ms later. The raw ring holds nothing from instance `b74c3da1`. | Not fixed. An `other` setup error stays final. A worker failure during setup needs its own reproduction. |
| 4.1-behaviour-json `scoped_read_unavailable` | Unresolved intermittent | `control_failed` with that code at 23:54:42.129 UTC, when the read started, then munarium `worker_stopped` at 23:54:49. The log does not name the control method. | Not fixed. Reproduce on 1.8.221. |
| 4.7-set-apply | Harness | The product returned a preview and an applied step for each of three operations: 6 steps, 3 applied, catalog 49 to 52. The check required exactly 3 steps and 3 applied. | The check now requires 6 steps, 3 applied, one `create_project` and both membership indexes. |

None of the G3 intermittents coincided with the first-instance embedding
refusal. They ran on the later instance `b74c3da1`, after
`inference_healthy_reset` at 23:54:01. The two explained cases follow munarium
worker idle stops and the service-starting window does not apply.

Grok and Antigravity remain BLOCKED until the user acknowledges Full access.
Both read `full_access_acknowledged: false` at settings revision
`ca3d163bab055381`.

Validation, self-reviewed. Rust 1.100.1 used a new worktree `target/` on C:
with incremental on and 16 jobs, offline and locked. `cargo clippy -p airkctl
-p airk-frontend --all-targets --features airkctl/test-support -- -D warnings`
passed in 8.3 s warm. Nextest profile `ci` on the same packages selected 37
evidence, Claude, Help, selection-setup and catalog-apply tests, with 583
skipped. All 37 passed in 37.2 s, including the build. The cold build took
3 min 19 s. C: free space went from 1,137,301,856,256 to 1,126,017,708,032
bytes. The changed PowerShell script parsed, and its new 4.7 check passed
against the retained `4.7-set-apply` receipt. The Python harness files
parsed. No installed journey or agent turn ran, so the Claude SDK route is
proven only against the native relay fixture.

### 6 December 2026 — Approved 1.9 known issues and review fixes for the 6A diagnosis

The user approved two 1.9 known issues: Workbench does not record agent file
edits, and Claude Workbench sub-agents are unavailable because safe mode
drops the stdio `airk-child` server. Both are in
`docs/arbiter/knownissues.md`. A Claude turn that asks for children is now
refused before packet preparation with `workbench_claude_children_unavailable`.
The picker no longer offers Claude children, and the console names the reason.
The 1.9.x transport and authority design is
[Claude sub-agent connections](claude-subagent-connections.md). The 6A runner
reports 6A.3-edit as KNOWN when the missing edit witness is its only finding.
It reports Claude 6A.5 as KNOWN while Claude children are refused, and as a
product failure if Claude advertises them. Bundled Help does not yet state the
Claude child limit, because changing it regenerates the Help and admin
bundles. It is left for the next Help regeneration.

Copilot's security review of `7ba424022`, `3a2cda991`, `a093a536a` and
`186600670` found one P1 and three P2s. It confirmed the keyed replay is
idempotent and contract-consistent, and that the selection retry did not
widen.

- **P1.** The Claude SDK route accepted tool calls before the turn's init and
  without a bound vendor session. Calls now reach the relay only after the
  launched child's own init binds the vendor session and reports the server
  connected, and while the turn is not draining. Earlier calls return a
  JSON-RPC error with no data and never reach the service. A session mismatch
  already ends the turn. The frames are read only from the host-created
  stdout pipe of the exact child, which replaces the stdio route's leaf
  membership proof.
- **P2, replay window.** A replay now starts only while the remaining 15 s
  budget allows the pause. Each in-flight request keeps the service's own
  reply window.
- **P2, harness.** The fixture-set delete fallback now accepts only
  `registry_response_unknown_retry_with_key`, followed by a re-read showing
  the set is gone.
- **P2, tests.** Endpoint and host tests now cover these cases with
  independent expectations: a call before the bound init returns no data,
  calls after revocation are witnessed as revoked, a turn whose init lacks
  the server is refused, and replays never start at or after the deadline.

The 4.6-off-nonsense (`scoped_connect_other`, then `worker_failed`) and 4.1
(`scoped_read_unavailable`) intermittents remain open. Neither could be
reproduced cheaply without restarting or loading the installed service.

Validation, self-reviewed. In the worktree `target/` (C:, incremental, 16
jobs, offline, locked), `cargo clippy -p airkctl --all-targets --features
test-support -- -D warnings` passed. Nextest profile `ci` selected 46
`airkctl` evidence, Claude, child, sub-agent, Help, picker and replay tests,
with 428 skipped. 45 passed. `child_mcp_stop_and_owner_loss_drain_twenty_active_trees`
missed its 8 s per-event fixture deadline in that parallel batch. Run alone,
it passed in 16.7 s. It builds its turns without admission or an evidence
relay, so it does not reach the changed paths. It is recorded as an existing
timing sensitivity, not retried away. The harness unit tests passed 16 of 16.

Copilot's recheck of `64e0fb0fa` closed the P1 and the fixture-set fallback
and found two P2s, both fixed:

- **Replay deadline.** The replay could still start after its deadline when
  a pause overran. `replay_unknown_apply` now reads the clock again after
  each pause, and each replay's own wait ends at the 15 s deadline
  (`request_fenced_until`). A replay that errors once the deadline has passed
  returns the last unknown answer. The first send keeps its existing bound.
  Test: `unknown_apply_replay_never_starts_or_runs_past_the_deadline`, with
  an injected clock that overruns the pause.
- **Claude 6A.5 KNOWN.** The runner returned KNOWN from inventory alone. It
  now types `/subagents on` in an installed Claude console and reports KNOWN
  only for the exact `workbench_claude_children_unavailable` refusal with no
  turn sent and no file changed. The refusal comes before any draft, so no
  paid call starts. Every other outcome is a product or harness failure.
  Test: `test_claude_children_are_known_only_for_the_typed_refusal`.

Validation, self-reviewed: Clippy (`-D warnings`, `airkctl`, all targets,
`test-support`) passed; Nextest selected both replay tests and both passed;
the harness unit tests passed 16 of 16. No installed run.

## 6 December 2026 · Windows CUDA gte route (decisions 76 and 83)

Seat: Windows CUDA, branch `prep/gpu-windows-cuda` from `f323410b3`, worktree `wb-gpu-win`. Identity was verified as TYAI\tdotn, SID S-1-5-21-3678370870-3858642417-826968105-1002, session 1, before any write. Every output parent was checked with `scripts/dev/assert-human-execution.ps1`. Targets: `target/cargo`, `target/cargo-cuda`, `target/gpu-cuda`. CARGO_BUILD_JOBS was 16 and incremental mode was 1.

**Base.** The decision 76 consumer from `prep/gte-scorer` was cherry-picked (97815d91a, 109cb7348, c944ccb8d, 936dfcb32 and 01738651a). So were the shared `fallback_reason` (ea0d839da) and `workbench.scoring.gpu` (5a6245816) commits, and the branch was rebased onto the Linux marker commit 1e9151482.

**Static core and providers.** ONNX Runtime 1.30.0 (f2c39fe2) was built from a private copy of the verified R7 source. The copy carries the loader patch, the R8 final-placement export and the R12 initialization fix. Every patch was unwound and checked against the base before `source-patches.json` was recorded. Build options were `CMAKE_CUDA_ARCHITECTURES=86-real;86-virtual`, 8 workers and 2 NVCC threads. The build took 2,818.7 s and stopped at the missing R12 fix, then resumed in 36.7 s. The sealed static archive is 899,859,058 bytes, SHA-256 61e8c11cb732d449a02e82cf2f592e48665416ea2ddbd180a264dee0fb2fb5e4. The provider DLLs were signed with C10 local Artifact Signing (Ioka LLC):

- `onnxruntime_providers_cuda.dll`: 268,256,512 bytes, e955c18213522f11cbbb2db2e4b8e55cb75e07a8b366211aeb395e450b11eb1f.
- `onnxruntime_providers_shared.dll`: f9306b66028e928de4b059b0c6a712ffc6c9a48f2ec990a1f4adcaf20af3d13b.

The Rust producer `windows_cuda_descriptor` emitted descriptor e23a1e90bfe06c0b1cae7b9e4ff2e14b95a2997d1eebf8808b0d6c3384250368 with static build identity 16b52f7d6422224bdb19717c5de597c14bd2e3b2be90b9994ab8dd51604cceda. It pins 17 images: the two providers, seven CUDA 12.8.1 images and eight cuDNN 9.10.2.21 images. The cuDNN hashes come from NVIDIA's cuda12 zip, whose published SHA-256 c1a4567d822ebda7373fa1f19255dff4942302de741f830160b6c7d1fb31af23 matches the local copy. The producer receipt `payload4-receipt.json` has SHA-256 aa34fbf654658b93501167f85f3b5c05b275b2f941436703125e9b903c2858c0. No NVIDIA image is staged.

**Defects found and fixed.**

1. The Windows loader hashed images through a 1 MiB stack array. `--verify-workbench-scoring-runtime --gpu` crashed with stack overflow 0xC00000FD (a713d554e).
2. The gte CPU arena created the ORT environment before CUDA admission, so admission always refused with "initialized outside AIRK" (the ORT environment fix).
3. Product custody refused every image that driver 597.06 maps after cuInit (337caaa7f, pending security review).
4. The cherry-picked I3 types had lost the refusal values (bfdc80de5).

**Candidate.** Version 1.8.219 from this tree, built from commit 337caaa7f with the docs uncommitted:

- Installer `artifacts/local-service-installer/20261206-184806/airk-service-1.8.219-x86_64-pc-windows-msvc-installer.exe`: 548,172,864 bytes, ec67b8c62473a998c7793902c3b5406e55a1481645e809270f66adb00de5aa1f, Authenticode valid.
- Portable `artifacts/gpu-cuda/portable5/publish/airk-1.8.219-x86_64-pc-windows-msvc-portable.zip`: 661,466,729 bytes, 4576a8c708c6127e19d16dd3e26aeb0bb55f9f08f6ab2ebd18016afaf36a33f0.
- Native zip: 18a17aa85609a43c9398e7bc2170eeb2619610d8df257c3099ab7d1732718dc7.
- VSIX: 1cdbf9be29f54ae31ee348834d20abed093035f1d7d7f0b926878458cc5854f5.

The extracted portable holds no NVIDIA DLL.

**CPU fallback evidence.** The extracted release portable on this A6000 has no system cuDNN. `--gpu` refuses with `PrerequisiteMissing (cudnn64_9.dll: GPU prerequisite is not installed in an admitted location)`. The same binary's CPU route scores 3.27062726 at the exact INT8 reference. Its warm batch of four ~440-token pairs takes 1,005 ms p50, against a session open of 617 ms.

**GPU evidence.** The debug `airk-cli/test-i4-fixture` build, linked against the same sealed core and descriptor pins, supplied cuDNN through `AIRK_TEST_I4_CUDA_VENDOR_DIR` from the user-local copy of the NVIDIA zip. The result:

- FP16 logit 3.263671875 against the reference 3.265836, within 0.01.
- 960 CUDA nodes, with nine CPU shape helpers (Concat 1, Equal 1, Gather 4, Unsqueeze 2, Where 1).
- Four ~440-token pairs: warm p50 65.4 ms, minimum 63.4 ms, maximum 67.6 ms.
- Session open 8,845 ms, which includes the eight-by-512 warm allocation. Peak RSS 1,157,271,552 bytes.

The release build has not run on the GPU: the elevated cuDNN 9.10.2 install was approved, but its UAC prompt was cancelled after 125 s, and nothing was installed. The installer is `target/gpu-cuda/cudnn-installer/cudnn_9.10.2_windows.exe`, 737,292,504 bytes, SHA-256 5c2222e0618eb893c35e0eba5f23bfa7ce8aa1b497e55142452b9ca27b9b1536, Authenticode NVIDIA Corporation with an Entrust timestamp. NVIDIA publishes no checksum for the exe.

**Validation.**

- Windows Clippy with `-D warnings` passes for airk-core, airk-retrieval, airk-service, airk-cli and airkctl across the default, local-inference, gte-cuda and gpu-cuda feature sets.
- Focused Nextest lanes pass: 48 scoring and loader tests, 32 loader tests and the ORT environment test.
- Script tests pass: test_service_runtime_build (44), test_windows_cuda_package (4), package-native (35) and installer (28).
- The VS Code compile passes. The extension suite ran 1,145 tests: 1,142 passed, 2 were skipped and 1 failed. The failure is the help-topic test, which also fails on the base.
- No Linux build ran here.

**Unqualified.** These remain open:
- the release build's GPU route after a real NVIDIA install;
- installed-service status parity for `fallback_reason`;
- the 10 s cold budget against the observed 8.8 s session open;
- GPUs newer than 8.6 running through PTX;
- the security review of 337caaa7f and the producer;
- the version number for the next candidate.
### 6 December 2026 · Release Windows CUDA route on the A6000

The coordinator installed NVIDIA's cudnn_9.10.2_windows.exe elevated as TYAI\tdotn (SHA-256 5c2222e0...1536, NVIDIA Corporation signature valid, exit 0, the user approved UAC). The CUDA 12 images landed in `C:\Program Files\NVIDIA\CUDNN\v9.10\bin\12.9`, owned by BUILTIN\Administrators. All eight installed `cudnn*64_9.dll` files are byte-identical to the copies in NVIDIA's checksummed cuda12 zip (c1a4567d...af23) and match the descriptor pins in length and SHA-256. There were no mismatches.

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| cudnn64_9.dll | 266,288 | 9edbcdff73b0af070eb160b2ce66e59feca04aa017351d8eedcc5e8e149967d2 |
| cudnn_adv64_9.dll | 282,445,872 | f202e8ff36209ac4292fe2ef79d4539487495b3b948f0c978cc63298f43a1850 |
| cudnn_cnn64_9.dll | 4,618,272 | 3f03dec3b81f137f049e1d1c06ff469248eef54ff9424b3b9045fc0f69559d1a |
| cudnn_engines_precompiled64_9.dll | 513,926,688 | ebc2c1f74366b029a4350f7f9a3b109ccd5aa9b4ae02527950793dd29f7b74fb |
| cudnn_engines_runtime_compiled64_9.dll | 20,201,008 | 93ab6351ca0f2b6ca842f83d284e56c427525778c14657229801a13cf8121bd8 |
| cudnn_graph64_9.dll | 2,420,256 | a933efeb280a3252297f92d79f7e83003bcbc6f665872d11645d1dbbab9cb598 |
| cudnn_heuristic64_9.dll | 56,823,328 | 458175f12771a35de0ea39c04250d727c2424d42a7ffe0bc987ae81204748fba |
| cudnn_ops64_9.dll | 126,508,576 | 851d8f4191a24b322b0be738d191a3159455f0da4db47a19f5cc7ad6e55edf61 |

From the extracted release portable (4576a8c7...33f0), `runtime\airksvc.exe --verify-workbench-scoring-runtime --gpu --timing` ran twice on the RTX A6000 with driver 597.06, with no debug hook:

| Measure | Run 1 | Run 2 |
| --- | --- | --- |
| Backend | cuda | cuda |
| FP16 logit (reference 3.265836, tolerance 0.01) | 3.263671875, passed | 3.263671875, passed |
| Placement | 960 CUDA nodes; nine CPU shape helpers (Concat 1, Equal 1, Gather 4, Unsqueeze 2, Where 1) | same |
| Session open | 8,294 ms | 8,193 ms |
| First batch | 45.0 ms | 52.0 ms |
| Warm batch, 4 × ~440 tokens, p50 (min–max) | 43.8 ms (42.5–45.0) | 44.2 ms (42.8–45.0) |
| Peak RSS | 1.151 GB | 1.152 GB |
| Whole command, wall | 9.27 s | 9.17 s |

The same binary's CPU route scored 3.27062726, the exact INT8 reference. Its warm p50 for the same batch was 909 ms and its session open 512 ms. The GPU route is about 20× faster on the warm batch.

Cold budget: the session open of 8.2–8.3 s includes the warm allocation at the eight-by-512 maximum shape. The whole command, including the bundle read, finished in 9.2–9.3 s, inside the 10 s `GTE_COLD_MS` budget but with only 0.7–1.8 s of margin. A slower disk or a busier GPU could push the first GPU attempt past the deadline. The read would then time out and score on CPU, and the next read would use the resident GPU session. This risk is open and not yet qualified in the installed service.

## 6 December 2026 · Linux CUDA gte scoring candidate (decision 76)

Seat `prep/gpu-linux-cuda` (dispatch ctx_6662832deb88). It ran in WSL2 `Ubuntu` as `tyler` (UID 1000) on behalf of `TYAI\tdotn` (SID `S-1-5-21-3678370870-3858642417-826968105-1002`). The `Ubuntu` VHD is on C:. It grew from 87,555,047,424 to 145,469,997,056 bytes; C: ended with 942 GiB free and D: with 1,819 GiB. The build root is `/home/tyler/airk-builds/wb-gpu-linux-cuda`. Superseded runtimes, extractions, portable stages and the apt check were removed (51 GB to 26 GB). The [runbook](linux-cuda-release-runbook.md) gives commands and inputs.

**Builds.** ORT 1.30.0 `f2c39fe2` with the restored protected Linux core projection (`linux_core_projection.py`: placement and graph collectors, provider lookup limited to images already mapped, sealed-memfd bootstrap). The static core took 519 s at 12 jobs: `static-core.json` `1737a5fcc4a60567948799939883f51470a336bee0cbf99b67490e96afb19fb4`, aggregate `7ae9b5666057d0c10194ce8685cb1deb23968efd33cee16ec8a383de7b8a385e`, all four exports present. The providers were then built in the same graph with `86-real;86-virtual` (user decision), taking 1,644 s at 12 jobs. The CUDA provider is 267,902,656 bytes, `568f7930deb05cb18a8ccab835d0f64b495ae6dcdd2badc1cc0545bc4a5f61ca`; the shared provider is unchanged at `17f7cf47…2be4`. The Rust producer emitted descriptor `928a750fdb5a1f9f37c6fe33d20cad5c07807c6be0183025c54ddf2002954368`. Projection `1e1775f6…c915`, execution receipt `10656dd1…81e0`.

**Packages (version 1.8.219, head `39b077812`).**

| Artifact | SHA-256 |
| --- | --- |
| `airk-1.8.219-x86_64-unknown-linux-gnu-installer.tar.gz` (656,402,710 bytes) | `26d5d5ca4c5f3a025d8d0651fcce0ab1d46511083f1563f6d0702884c2c4c50e` |
| `airk-1.8.219-x86_64-unknown-linux-gnu-portable.tar.gz` (658,729,935 bytes) | `5d8ee5b225a49764cc9e1625caef9f6255434b5efb73bb22246c5f2dc57ec6ad` |
| `airk-1.8.219-x86_64-unknown-linux-gnu.zip` (native) | `7ddd4eb5b5d80cab25590613736358d6bf9a561670d8cf78ecc85c658489d514` |
| `airk-1.8.219.vsix` | `ea28b1c2fbe3586669ae6074bede8251e643cac2601b5f56a84293e75c6c0016` |

Neither archive contains an NVIDIA library. Linux packages are unsigned locally; release provenance comes from GitHub artifact attestation.

**Prerequisites.** NVIDIA's `ubuntu2404` apt packages (CUDA 12.8 Update 1, cuDNN 9.10.2.21) are byte-identical to the redistributable tarballs for all 20 libraries. After the user installed them, all 16 descriptor rows matched in size and SHA-256, root-owned with mode 0644.

**CPU fallback.** Before the install, on the installer payload of `1711a4c1a`: the CPU check passed in 1.33 s (logit 3.27062726, the reference value). The GPU check was refused in 0.64 s with `PrerequisiteMissing`.

**GPU (RTX A6000, WSL2, driver 597.06), packaged `39b077812`.** `--verify-workbench-scoring-runtime --gpu` passed in 8.64 s (6.45 s on `29e0cfbc1`). The FP16 logit was 3.26367 against reference 3.26584 (tolerance 0.01). Placement was 960 GPU nodes plus 9 CPU shape helpers (Concat 1, Equal 1, Gather 4, Unsqueeze 2, Where 1). Peak RSS 1.28 GB.

`--timing`, four pairs of about 440 tokens:

| Route | Warm batch p50 | Session open |
| --- | --- | --- |
| CUDA FP16 | 44.4 ms (34.1 ms on the previous build) | 3.6 to 8.4 s |
| CPU INT8 | 1,176 to 1,294 ms | 0.44 s |

Panel against FP32, 30 pairs in 10 groups:

| Route | Groups in FP32 order | Max logit error | Mean logit error |
| --- | --- | --- | --- |
| CUDA FP16 | 10 of 10 | 0.0089 | 0.0022 |
| CPU INT8 | 10 of 10 | 1.196 | 0.298 |

Installed service (`install.sh --silent --no-login-startup --no-cli-alias` into private folders, then uninstalled): `airk scoring status` showed `gpu_warming` with no route at 0.2 s, CPU active with `gpu_warming` at 2.4 s, and `NVIDIA CUDA · shape helpers on CPU` with no fallback reason at 4.7 s.

**Loader defects found in WSL and fixed.**
- The WSL D3D12 libraries have an `$ORIGIN` RUNPATH; only `libdxcore` is admitted now (`c55b2f905`).
- `cuInit` maps driver-store `libcuda.so.1.1` and `libnvdxgdmal.so.1`; NVIDIA driver images are now admitted by name, root-owned location and identity (`ad6c89d08`).
- On the `/usr/lib/wsl/lib` overlayfs, fstat and maps report different devices; image identity now comes from a mapping (`5ea9eeea1`).
- The ORT environment was created before admission; the Windows seat fixed this in `a6eaf0557`.
- Copying 2.5 GB of NVIDIA libraries into memfds plus the session open missed the 10 s cold budget (coordinator decision C): the NVIDIA libraries are mapped from their held descriptors (`759869d3a`) and the GPU route warms in the background with a 30 s budget (`29e0cfbc1`).

**Validation.**
- Linux unit tests (clean environment): 16 loader, 9 descriptor and 14 shared CUDA tests passed.
- `airk-service` workbench_scoring with `gpu-cuda,gte-cuda`: 20 tests passed, including 4 warm-up tests on an injected clock.
- `airk-core` scoring status cases: 4 passed.
- The I2 and I3 contract checks are clean.
- Python: the Linux package tests (4), service runtime build tests (47) and portable package tests (10) passed.
- Clippy with `-D warnings` still reports `cuda/provenance.rs` `EMPTY` (Windows shared code, not changed here).

**Unqualified:** GPUs other than compute 8.6 (PTX JIT path), native non-WSL Linux, distributions other than Ubuntu 24.04, the `workbench.scoring.gpu` off path at service level (no CLI switch), and the paid or agent journeys.

## 6 December 2026 · Core ML gte scoring on the Mac Neo

Seat: macOS Metal, branch `prep/gpu-macos-metal` from `tylerje/wb-integ` at `f323410b3`. Windows identity `TYAI\tdotn`, SID and default owner `S-1-5-21-3678370870-3858642417-826968105-1002`. On the Neo, the SSH UID and the console UID were both 501 (`tylerjensen`). No paid model calls. No push.

Route, as decided: ONNX Runtime's Core ML provider (decision 83). WebGPU on Metal was excluded by its 5 December constant-logit failure. The user amended decision 83 on 6 December 2026. Core ML is exempt from the nine-helper placement proof, on two conditions: it must match FP32 within 0.05, and it must be faster than INT8 CPU on the Neo. The user then chose the placement-rewritten graph with static buckets, and pinned its digest in a macOS catalog. The [scoring contract](scoring-contract.md#core-ml-route-on-apple-silicon) records the route and every measured variant.

Shared contracts landed from this seat: the scoring status `fallback_reason` (`ea0d839da`), the `workbench.scoring.gpu` setting (`5a6245816`) and the shared GPU Help (`387172841`).

Static ORT: `provision-static-onnx-runtime.py --provider coreml` built the pinned ORT 1.30.0 source with Core ML on the Neo in 979 s with two jobs. Aggregate `libonnxruntime.a` is 80,081,904 bytes, SHA-256 `ebd3abdf49939df9d97a3c0eb536dddc90a3f5ff3b3d3254f0b7c04b3f23a0db`. The environment file's SHA-256 is `4178f1c93bdf607613871893a8a1bdfad70d994b535859cbe0f2e6a5bd9dbac7`. The first attempt passed the availability flag through the Objective-C++ flags. ORT compiles `model.mm` as C++, so that attempt stopped on the eight unguarded-API errors. The C++ flag fixed it (`c5ae741b0`). The linked service binds `MLComputePlan` and `MLOptimizationHints` as weak imports. Its minimum OS is 13.3, built with SDK 26.5, and it links only the system CoreML framework.

Runtime: release build at `1cb8f7b74` took 946 s (two jobs, incremental off). Service `airksvc` SHA-256 `6d60d67d60b5e398a6df4b754678988a873d803f36e8f7ac6da7a0f4a580f353`. The packager derived the rewritten graph on the Neo with the hash-pinned onnx 1.23.2 interpreter. Its SHA-256 equalled the Windows-generated pin, `3a6ba3ca…0f3f`. The CPU packaging gate passed, with the INT8 logit equal to the Darwin arm64 witness. The macOS catalog's SHA-256 is `634478eb607a3000b80fa8adf0e13c11db78191af18419ff8eeaa0ff3c571fba`.

Measurements: see the contract table. Shipped route: 426.8 ms per 30-pair pass against 837.1 ms for INT8 CPU. Maximum error 0.0118 against FP32, all 10 groups in order. All 1,378 nodes ran in one Core ML partition. Admission took 8.0 s. The 256-token bucket took 1,551 ms per pass and the 512-token bucket 3,432 ms, both within the gate. The Neural Engine variant failed the gate (3.27 maximum error), and the rewritten graph under dynamic shapes aborted Core ML.

Fallback evidence: `check-private-journey.py --expect-route metal` passed. The managed service reported Metal with vendor `apple` and no reason. After `workbench.scoring.gpu` was turned off through the owner channel, search still scored, and status reported CPU with `fallback_reason: disabled_by_setting`. Unit tests cover the macOS 15 gate with an injected OS version, the bucket choice and the reason mapping.

Unsigned candidate: `airk-1.8.219-aarch64-apple-darwin-UNSIGNED-installer.dmg`, 502,704,062 bytes, SHA-256 `5dbb97592e7403327b75422d0f14a6337b84e392d664041e00f34f6f0834eda3`. Native zip: `airk-1.8.219-aarch64-apple-darwin.zip`, 491,306,503 bytes, SHA-256 `b89151e94150ac1c533c761c425bab648bb66fd38abacfb762ff68b6bee8cdbd`. Both are under `~/airk-builds/gpu-coreml-20261206/src/artifacts/` on the Neo. The portable archive needs the universal VSIX that the release build will produce after the shared Help change.

Cleanup: the Cargo target (3.3 GB) was removed after the batch, raising free space from 116.5 to 119.6 GB. Crash leftovers and the Core ML compiled-model cache from the measurement runs were removed (2.4 GB). Retained: the run root, the static ORT destination, receipts and the runtime.

Unqualified: installed and signed macOS acceptance, Intel Macs, macOS 15 hardware other than the Neo, memory pressure on the 8 GB host during indexing, and the portable archive.

## 6 December 2026 · Decision 85 index split removal

Windows work ran as `TYAI	dotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`, on branch
`prep/remove-index-split` from `e2900939b` in the `wb-remove-split`
worktree with its own `target/` and incremental compilation on. The
coordinator approved the [removal inventory](index-split-removal.md) with
D1, D2 and D3 as recommended. No paid calls ran and nothing was pushed.

**D1 condition.** A read-only check found `policy_contract` 0 and no
`index_split_*` table in the installed 1.8.220 catalog, and none in the
munarium or airk-smoke index files. Only the accepted split transaction wrote
contracts 2 to 4, so they are now refused as an old format.

**Commits.** `4dba7c5cd` inventory; `98314b4f6` native owners; `6f09665e4`
operation funding (D2); `63e57d652` Admin and VS Code surfaces; `128457872`
paused-work SQL, the restored `workbench.client_inventory` generator row and two
test expectations; `4c12e24d3` upgrade, advice and Explorer test alignment;
then this record with the docs and Help. `98314b4f6` and `6f09665e4` build
only together because the funding module was typed on the removed split types.

**Checks, each on the final tree.**
- `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`
  passed. It warns that `ring` in `airk-inference` and `airk-process` in
  `airk-store` are unused; both predate this branch.
- Full Nextest, `cargo nextest run --profile ci --workspace --all-features --locked --timings --build-jobs 16`,
  ran 6,047 tests in 1,466 s: 6,043 passed, 4 failed, 101 skipped. Timing
  report `cargo-timing-20261207T045429911Z-719555f3e0ee951c.html`. Inputs:
  the verified static ORT 1.30.0 at
  `D:\code\Github\airk\artifacts\advanced-split\ort130-x64-owned-r7`
  (`--verify` passed), the MiniLM FP16 profile provisioned into
  `target/local-vector-model`, the companion `airk.exe` (SHA-256
  `24177f4f17769d1cd18d7d2768e002ccd57f95ae95cb36b25e4570e7be465c94`) built
  with `airkctl/test-i4-fixture`, the private `wb-remove-split-source-scratch`
  temporary parent, and the gte payload from the `wb-gte-scorer` release layout.
  The four failures are not split work.
  `rows_without_a_control_method_follow_the_reviewed_mapping` fails on
  `workbench.client_inventory`, whose row and test are unchanged from base.
  `workbench_settings_owner_pipe_preserves_admin_boundary` expects agent
  settings digest `3b0e843fe869ee12` and got `b97e52421895190f`; no agent
  settings code changed. `console_refuses_stale_passages_after_live_publication_and_catalog_changes`
  passed when rerun with the console client.
  `console_and_cli_share_clipped_citation_ranges` needs a Python with pywin32,
  which this machine's test setup lacks; it was not run.
- Earlier full runs on this branch are superseded. They passed `-j 16`, which
  Nextest reads as 16 test threads, and ran without the fixture environment.
  They found the paused-work SQL defect and the four test expectations fixed in
  `128457872` and `4c12e24d3`.
- VS Code: 1,123 tests, 1,119 passed, 2 skipped, 2 failed. Both failures,
  the Help link check and the README section order, fail the same way at base
  `e2900939b` in a separate worktree.
- Admin: 287 tests, 285 passed, 2 skipped. Shared UI, serialized: 254 tests,
  253 passed, 1 skipped.
- Help: native content regenerated with `AIRK_WRITE_HELP_CONTENT=1`, the
  manifest with `build-explorer.cjs --write-help-manifest`;
  `check-workbench-help.py --check` checked 362 mappings with 4 pending and 0 errors.
- Drift: the I3 schema (`AIRK_WRITE_CONTRACT_SCHEMA=1`) and
  `contract_types.py i3 --check`; `admission_cases.py --check`;
  `derive_terminal_registry_schema.py --check`; Admin assets rebuilt and
  `build-admin-assets.py --skip-install` up to date.
- `scripts/check-repo.ps1` passed and `git diff --check` is clean.

Node was 24.21.0, not the pinned 24.15.0. A mistyped `npx tsc` fetched the
unrelated npm package `tsc@2.0.4` into the user's npm cache once; it ran no
project command. C: had 953,039,966,208 bytes free and D: 1,953,695,744,000
after the runs. The fixture scratch and the companion copies are removed with
this record. The provisioned model and Cargo target remain in the worktree.

### 7 December 2026 · Decision 85 rebase and typed refusal

Copilot's review of `e2900939b..79a4cf8e5` found two P1 items and no P2 or P3.
The branch was rebased onto `aac104db6`, which carries decision 85
(`53137e1c4`), the resident memory caps, the extension fixes and the kernel test
fix. The native-owner and funding commits were squashed so every commit builds.
Conflicts were the generated Admin bundle (rebuilt from the merged sources), the
I3 generator (upstream `b22937ff7` already added the `workbench.client_inventory`
row), the Admin plane CONTRACT wording and the ledger tail. The rebased commits
are `65c1b7ff6`, `c7191ed4c`, `0960cde35`, `c2ada9bc9`, `4cdc516f8`,
`134e73c1d` and `ae73f3802`; the hashes in the section above are superseded.

`ae73f3802` adds the typed old-format refusal `catalog::SplitCatalogRetired`
(code `index_catalog_split_retired`). It is checked before any shape or marker
check, in `state`, and in the installer's runtime-contract check, and the
service returns the code on every management reply and on catalog bootstrap.
`split_written_policy_two_catalog_is_refused_typed_and_left_unchanged` builds a
policy-2 catalog from the retained capture's split DDL and checks the exact
error and message on the saved and writable opens with every file under the
root unchanged.

Validation on `ae73f3802`, same identity, worktree and target, 16 Cargo jobs:
- All-features workspace Clippy with warnings denied passed in 113 s
  (`cargo-timing-20261207T054731795Z-719555f3e0ee951c.html`); only the
  pre-existing `ring` manifest warning.
- `cargo nextest run --profile ci --workspace --exclude airk-kernel --all-features --locked --timings --build-jobs 16`
  ran 5,475 tests in 1,467 s: 5,471 passed, 90 skipped, 4 failed
  (`cargo-timing-20261207T055005360Z-719555f3e0ee951c.html`). Three
  load-sensitive Combined Reads and catalog cases (`registry_busy`, index work
  not settling) passed in a serial rerun of exactly those three; this is the
  listed 1.9 known issue. `console_and_cli_share_clipped_citation_ranges`
  needs a Python with pywin32 and did not run.
- `cargo nextest run --profile ci -p airk-kernel --all-features --locked --timings --build-jobs 16 --ignore-default-filter`
  ran 587 tests in 186 s: 585 passed, 9 skipped, 2 failed
  (`cargo-timing-20261207T061859285Z-719555f3e0ee951c.html`). The two
  failures are the default-filtered campaigns
  `compact_measurements_compare_small_reads_from_large_catalog` and
  `two_hundred_current_edits_reach_object_and_database_plateau`; both stop
  with os error 3 inside `agent_assist::python::commands`, which this branch
  does not touch.
- Fixture inputs: verified static ORT at
  `D:\code\Github\airk\artifacts\advanced-split\ort130-x64-owned-r7`, the
  MiniLM profile in `target/local-vector-model`, companion `airk.exe`
  `a3189abb7a62261f0b14903b13f5aa9116dfb21e5b6e2850e26d51d025c42189`,
  the private `wb-remove-split-source-scratch` parent and the gte payload from
  the `wb-gte-scorer` release layout.
- VS Code 1,130 tests: 1,128 passed, 2 skipped, 0 failed. Admin 289: 287
  passed, 2 skipped. Shared UI, serialized, 254: 253 passed, 1 skipped.
- Drift: I3 fixtures, I2 and I3 TypeScript, terminal registry fixtures,
  Workbench Help (362 mappings, 4 pending, 0 errors) and Admin assets are
  current. `scripts/check-repo.ps1` passed for 5,154 files and
  `git diff --check` is clean.

C: had 907,137,994,752 bytes free and D: 1,953,677,066,240 after the runs. The
fixture scratch and companion copies are removed with this record.

### 7 December 2026 · Decision 85 recheck: policy marker first

The Copilot recheck of `aac104db6..7d62f8797` kept P1-1 open: contract 5 or
higher did not get the typed refusal, and `validate_catalog_layout` decoded
schema objects before reading the marker. `refuse_retired_policy_marker` now
reads `policy_contract` as a bare integer before any schema, shape, migration
or record processing, from `validate_existing`, `validate_catalog_layout` and
`state`, so the saved reader, writable open, upgrade step and the service's
catalog bootstrap refuse every contract of 2 or higher with
`index_catalog_split_retired`. Catalog opens have no other typed newer-format
refusal, so contracts above 4 get the same code. The installer's
runtime-contract check classifies the marker first: 2 to 4 return
`SplitCatalogRetired`, and above 4 keep its existing typed
`RuntimeContractUnsupported`. The marker test covers contracts 2, 4, 5 and
`i64::MAX` with the exact error and message and every root file unchanged, a
foreign table that would fail shape matching, and contracts 0 and 1 still
opening; the installer test covers 2, 4, 5 and `u32::MAX` with exact types.

Validation, same identity, worktree and target, 16 Cargo jobs: all-features
workspace Clippy with warnings denied passed in 97 s
(`cargo-timing-20261207T064731890Z-719555f3e0ee951c.html`). `cargo nextest run
--profile ci -p airk-catalog-control -p airk-store -p airk-installer
--all-features --locked --timings --build-jobs 16` passed all 1,391 tests in
291 s with 17 skipped (`cargo-timing-20261207T064919328Z-719555f3e0ee951c.html`).
`cargo nextest run --profile ci -p airk-kernel --all-features --locked --timings
--build-jobs 16 --ignore-default-filter` passed 585 of 587 in 199 s with 9
skipped (`cargo-timing-20261207T065533259Z-719555f3e0ee951c.html`); the two
failures are the same default-filtered campaigns as before, which stop with
os error 3 in `agent_assist::python::commands`.

## 7 December 2026 · Core ML branch rebased onto the combined CUDA stack

Seat: Claude Code worker in worktree `wb-gpu-mac`, identity verified as TYAI\tdotn, SID S-1-5-21-3678370870-3858642417-826968105-1002 (effective user, default owner and Explorer owner). `prep/gpu-macos-metal` (22 commits, `9df296a62..2273d15d4`) was replayed onto `679b7907e` (`tylerje/wb-integ` with decision 76 landed) as `prep/gpu-macos-metal-r2`. `2273d15d4` stays reachable on the old branch.

**Shape.** The first two commits (the static ORT Core ML variant and its C++ availability flags) cherry-picked cleanly. The other 20 commits touch the same scoring files that the CUDA stack restructured, so they are one resolution commit against the CUDA owner. Their messages are listed in that commit.

**One owner for the shared pieces.** The CUDA side is the base:

- `FallbackReason` in `airk-core` keeps `gpu_warming` and its eleven codes.
- `workbench.scoring.gpu` is read only by `gpu_setting`/`gpu_enabled` in `workbench_scoring/mod.rs` (default on). The Core ML branch's second reader, which defaulted off, is gone.
- Route admission is one function, `admit_gpu` (build route, setting, OS floor), plus `gpu_admission`, which adds the Core ML cache-cleanup retirement. `fallback_reason` (status) and `preferred_route` (requests and warm-up) both use it. `built_gpu_route` replaces the CUDA-only `configured_gpu_route` and the Core ML `built_route`.
- Background warm-up is the CUDA `warm_gpu` with its 30 s `GTE_GPU_COLD_MS` budget. Requests never open a GPU route; the Core ML branch's request-path open-with-fallback is removed. Core ML admission (about 8 s on the Neo) runs inside that warm-up.
- Status uses the CUDA `Observation` fields (`gpu_refusal`, `gpu_warming`). The Core ML `gpu_failure` field is gone. Core ML opens return `ReadRefusal` values, which the shared `refusal_reason` maps: `Unsupported` to `no_gpu_route`, `InsufficientHostMemory` to `insufficient_memory`, `ProviderUnavailable` to `provider_load_failed`, `Integrity` (including the FP32 gate) to `model_verification_failed`, and `Runtime` to `session_failed`. `RouteStatus` takes `vendor()` from `GteRoute` (Apple for Core ML, NVIDIA for CUDA), and every GPU route discloses "shape helpers on CPU", as the scoring contract states for Core ML.
- Scoring-local memory admission has one copy, `coreml::admit_bucket`, called before the first and every lazy bucket compile. In request scoring, a lazy bucket refused by it (`InsufficientHostMemory`) joins the CUDA list of GPU failures that rescore on CPU within the same deadline and record the reason.

**Kept unchanged.** CUDA: the protected loader, lease, arena and headroom reservations, placement proof, eight-pair bound, FP16 reference qualification and fallback list. Core ML: the rewritten graph pinned in the macOS catalog (SHA-256 `3a6ba3ca…0f3f`), lazy buckets 32/64/128/256/512, CPUAndGPU, MLProgram, the four-row 0.05 FP32 admission gate, the E5RT cache purge under the process-wide lock with the cleanup-failure retirement, and `--verify-workbench-scoring-gpu`. `--verify-workbench-scoring-runtime --gpu` stays the CUDA FP16 qualification; on Core ML it refuses as before.

**Coordinator rulings (7 December 2026).**

1. `airk scoring status` prints one line on every platform, `CPU fallback: <code> (<plain text>)`. The CUDA `GPU fallback: <code>` line is replaced. `gpu_warming` reads "the GPU route is still loading". Every code has text, and the CLI test checks all eleven codes against independent expected lines. The codes stay the contract.
2. Help topic `gpu-scoring-status` now says the route warms in the background after a start or settings change and lists `gpu_warming`. Its help case requires `gpu_warming`. `content.json`, the UI pilot Help payload, the shared Help manifest and the Admin bundle were regenerated. The Help content drift test, the pilot Help case, `check-workbench-help.py --check` (369 mappings, 0 errors) and `npm run check` in `packages/admin` pass.

**Docs.** The Core ML runbook, the known-issues row and the scoring README now describe the shared owner and the background warm-up.

**Tests moved or removed.** The Core ML admission tests moved from its `gpu.rs` to `workbench_scoring/mod.rs` against `admit_gpu`, plus a CUDA case that does not read the OS version. The version-parse and bucket-memory tests moved to `coreml.rs`. `refusals_map_to_typed_gpu_failures` was removed because its `failure()` mapping (which ignored deadline refusals) no longer exists. The shared `refusal_reason` replaces it, covered by `core_ml_failures_map_to_their_typed_reasons` and the existing CUDA mapping test.

**Follow-up commits.** `8a43331da` makes the changed-source runtime build test set `ORT_LIB_LOCATION` itself. It had failed with `KeyError` on the Core ML tip unless the caller's environment set the variable. `112f6a08e` limits the Workbench recording relay fixtures in `airkctl` to `cfg(all(test, windows))`, which every caller already uses. Without that, macOS and Linux test builds failed Clippy's dead-code check; the failure dates from `69a8b6320`. Earlier Neo batches had left `airkctl` out of their Clippy scope.

**Validation.** Receipts are in the worktree's ignored `temp/rebase-r2/`. The Windows Cargo target is the worktree's own `target`, with incremental on, at most 16 jobs, the lander's read-only MiniLM inputs and static ORT environment, and C: at about 819 GB free.

- Windows at `8a43331da`: warnings-denied workspace Clippy passes with default features (55 s), with `airk-cli/gpu-cuda,airk-retrieval/test-support` (46 s) and with `airk-cli/gte-cuda,airk-retrieval/test-support` (39 s). `cargo fmt --all --check` passes. Nextest with `airk-service/gte-cuda`, scoped to airk-service `workbench_scoring`, airk-core `workbench_scoring` and the airkctl `cli::workbench` tests, ran 98 tests and all passed (airk-service 30, airk-core 5, airkctl 63). `test_service_runtime_build.py` passed 44 tests and skipped 3. Help checks are listed under the coordinator rulings.
- Windows at `112f6a08e`: `airkctl` all-targets Clippy and `cargo fmt --all --check` pass.
- Mac Neo: before each batch, the SSH UID and the console UID were both 501 (`tylerjensen`). The Neo runs macOS 26.5.1. At `8a43331da`, the Core ML scoring tests (`local-inference,gpu-coreml`, `workbench_scoring`) ran 40 tests and all passed. A debug `airksvc` from this head ran in a scratch app beside a copy of the packaged bundle's model files, with `model_fp16.onnx` SHA-256 `3a6ba3ca…0f3f`. The CPU gate passed, with logit 3.3065 equal to the Darwin INT8 witness. `--verify-workbench-scoring-gpu` admitted Core ML through the shared `Resident::open` path in 9.2 s (backend `metal`, vendor `apple`, CPUAndGPU, MLProgram, buckets 32 to 512). The FP32 maximum error was 0.0118 and the gate passed. All 10 groups kept FP32 order. The median panel pass took 433.7 ms against 796.3 ms on INT8 CPU. Peak RSS was 2.15 GB. The E5RT cache was absent after the run. Clippy for `aarch64-apple-darwin` with `airk-cli/gpu-coreml` (airk-service, airk-cli, airkctl, all targets) failed at `8a43331da` on the fixture dead code above, and passed at `112f6a08e` (136 s). The target lane was removed after each batch: 5.6 GB, then 1.0 GB, leaving 119.4 GB free.

**Not run.** The background warm-up in a running service on the Neo (`gpu_warming` followed by Metal in `airk scoring status`) is covered only by the shared CUDA runtime tests. No installed or journey run used this head, no release runtime was built, and no Linux build ran.

## 7 December 2026 · Core ML buckets open in the background, never on a request

Copilot's review of the rebase found one blocker. `CoreMlBuckets::run` compiled a missing bucket synchronously on the request path. The warm-up opens only the buckets its gate pairs need (32, 64 and 128), so the first request with 129 to 512 tokens could wait several seconds on a Core ML compile. The coordinator chose the fix.

**Fix (`594ba95fc`).**

- A request never compiles. The Core ML resident now keeps an INT8 CPU session. A request whose bucket is closed scores on that session and reports the CPU route, and status shows `gpu_warming`.
- The runtime queues the closed buckets on the background warm-up path. The opener applies the same scoring-local memory admission and compile lock, and checks the settings ticket between compiles. It installs the sessions into the parked resident under the lane. A settings change or shutdown discards them. A failure is recorded as the GPU refusal, which retires the route until the next settings change.
- Only one bucket open is queued at a time. Later requests use an installed bucket. Buckets stay lazy: admission opens only its gate buckets. Compiled sessions and the resident share one cache purge guard.
- The regression test `a_closed_core_ml_bucket_scores_on_cpu_and_opens_in_the_background` injects an opener that records whether it runs during a request attempt. It checks the CPU result, `gpu_warming`, a single queued open, and the Core ML route after installation.
- The scoring contract, Core ML runbook, known-issues row, scoring README and Help topic `gpu-scoring-macos` describe the behavior. Help content, the UI pilot payload, the shared manifest and the Admin bundle were regenerated. The drift checks pass: Help content and pilot tests, 26 Help tests, `check-workbench-help.py --check` (369 mappings, 0 errors) and the Admin `npm run check`.

**Probe (`5ab8d0c6b`).** After admission, `--verify-workbench-scoring-gpu` scores a pair of about 200 tokens through the shipped request path. It then opens the closed 256 bucket on another thread through the shipped opener, installs it, and scores the pair again.

**Validation at `5ab8d0c6b`.**

- Windows: warnings-denied workspace Clippy passes with default features (42 s) and with `airk-cli/gpu-cuda,airk-retrieval/test-support` (47 s). The airk-service `workbench_scoring` Nextest with `gte-cuda` ran 31 tests and all passed.
- Mac Neo: SSH UID 501 matched the console UID 501. macOS Clippy with `gpu-coreml` passes (130 s). The Core ML scoring tests ran 41 and all passed.
- Mac Neo probe, with this head's `airksvc` and the bundle's model files: admission took 8.4 s. The request on the 256 bucket scored on CPU in 113.7 ms and named bucket 256. The background open took 2.5 s. The same pair then scored on Metal in 96.8 ms with no pending bucket. The logits were INT8 CPU 0.653 and Core ML 0.297; INT8 differs from FP32 by up to 1.41 on the panel. The CPU gate passed and the E5RT cache was absent afterwards. The target lane was removed (5.6 GB), leaving 117.9 GB free.

Not run: the Owner background open inside a running service on the Neo, which only the injected runtime test covers.

## 7 December 2026 · Kernel campaign tests read the plain index layout

The lander found two airk-kernel tests failing alone with Windows error 3 on
`49a467534` and `117f7ed13`:
`usage::tests::compact_measurements_compare_small_reads_from_large_catalog`
(`current-metadata`) and
`retention_lifecycle_v2::two_hundred_current_edits_reach_object_and_database_plateau`
(`objects/sources`). Both sit in the Nextest default-filter exclusion, so only
`--ignore-default-filter` runs them, and the earlier lander-shape base run did
not select airk-kernel. The directories are not created lazily, and the
paths (128 and 135 characters) are under MAX_PATH. The tests still expected the
pre-1.9 object-file layout, which `3f3baa75a` (24 November, "Base pass writes
the plain index") replaced with one `index.sqlite3`: no object files, journal
or `current.sqlite3`. The fixtures now inspect that layout with the same
claims. Usage sums `files.metadata` and still requires more than 8 MiB. The
retention test requires no `objects/sources`, `objects/artifacts` or
`current-metadata`, exactly one `files` row, one `payloads` row, one chunk
owner and no orphan chunks after every edit, and keeps the `index.sqlite3`
size plateau. No assertion was relaxed and no product code changed.
Validation on Windows (`TYAI\tdotn`), branch `fix/kernel-collection-layout-tests`
from `117f7ed13`, TEMP under the checkout's `-source-scratch` sibling: rustfmt
and Clippy `-p airk-kernel --all-targets -D warnings` passed. Both tests alone
passed (run `abf2849e`, 2 run, 594 skipped). The full airk-kernel suite (run `46c0ca21`) with
`--ignore-default-filter --test-threads 3 --retries 0` ran 587, all passed,
9 skipped (`#[ignore]`), in 517 s.

## 7 December 2026 · Copilot ACP "Authentication required" (prep/copilot-acp-auth)

Identity: TYAI\tdotn, S-1-5-21-3678370870-3858642417-826968105-1002.

In the 1.8.220 installed gate, Copilot ACP sessions returned -32000
"Authentication required", although Copilot works interactively in munarium.
Orca's bundled source (`app.asar`, Copilot ACP spec) starts `copilot --acp`
with the user's full resolved environment. It removes only
`COPILOT_ALLOW_ALL` and `COPILOT_ASSISTED_APPROVAL` and sends no ACP
`authenticate` call for Copilot.

Free probes sent only `initialize` and `session/new` to Copilot 1.0.121 in
munarium. They passed with the full environment and failed with AIRK's
Workbench client allowlist. Adding only `PATHEXT` made them pass, both
through `npm-loader.js` and with Workbench's native `copilot.exe` arguments.
Removing `PATHEXT` from the full environment brought the failure back, and so
did removing the GitHub CLI folder from `PATH`. On this machine, Copilot has
no stored token of its own. It uses the GitHub CLI sign-in (`gh`, keyring)
and finds `gh.exe` only through `PATHEXT`. The fix admits `PATHEXT` for the
Copilot adapter on Windows only, as recorded in the Workbench CONTRACT. A
unit test covers it.

The same probes found no matching failure for the other agents. Under the
AIRK environment, Claude `auth status` reported `loggedIn` with claude.ai,
and Codex reported `login status` "Logged in using ChatGPT". Grok and
Antigravity each opened an ACP session.

The fix still needs a Copilot security review and installed confirmation.

## 7 December 2026 · Local installer staging fixture records the compiled-installer audit

The lander found three `scripts.tests.test_runtime_staging` cases failing with
WinError 2 on `5f92d9969`:
`test_actual_local_driver_qualifies_staged_pair_with_one_cargo_invocation` and
both signed variants of
`test_existing_tested_pair_uses_canonical_validator_and_no_cargo_or_npm`.
`ac6fb2524` (5 December, "Verify build health in standalone service installs")
made the local driver pass `expected=` to `verify_compiled_model`. The retained
1.8.35 fixture had returned early because it needs no model payload. Now the
health files give it masks, so it resolves the fixture's `ISCC.exe` with
`strict=True` to find `innounp.exe` and extract a fixture installer that is not
an Inno archive. The fixture already replaced compilation and compiler identity.
It now replaces this audit the same way and records what the driver asks it to
prove: the receipt's installer path and SHA-256, the `--iscc` path, version
1.8.35, and an expected map equal to the receipt's file digests plus
`payload-inventory.json` that includes the service, CLI and inventory health
files. The real validator stays covered by `test_standalone_windows`, and the
product is unchanged. `ac6fb2524` validated with a chosen module list that left
out `test_runtime_staging`, and the full suite never ran it. Decision 50 now
names the packaging modules every packaging-touching batch runs.
Validation on Windows (`TYAI	dotn`), branch `fix/runtime-staging-iscc-fixture`
from `5f92d9969`: `scripts.tests.test_runtime_staging` passed (7 tests). The
packaging suite named in decision 50 ran 241 tests in 115 s, with 14 skipped. The
one error was the import of `test_windows_cuda_package`, which exists only on
the CUDA candidate, and no test failed. A separate
`unittest discover -s scripts/tests` run (1813 tests) showed 17 base failures
outside packaging. Eleven results in `test_onnx_storage_paths`,
`test_qwen_asset_acquisition_paths` and `test_qwen_export_paths` load deleted
Arbiter export scripts. Five `test_release_version` cases hit a `download_tests`
module name clash under discovery. `test_installer_cli_alias` needs
`AIRK_INSTALLER_ALIAS_TEST_ROOT`. These are left to their owners.

## 7 December 2026 · Decision 85 integration-head rebase

Replayed `aac104db6..92a5e16da` onto `679b7907e` on
`prep/remove-index-split-r2`. The tested source was `636ab3269`, and
`prep/remove-index-split` still points to `92a5e16da`. The Admin generator
sealed the merged readiness and Help sources as `app.685effa7.js` and the
three companion assets. The I3 fixture generator now emits the landed
`indexes.status` operation, including its existing local-read conformance
row. The two ledger histories are in date order.

Windows shell, default owner and interactive Explorer were verified as
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
AIRK MCP was unavailable in the session, and local tools supplied the
source and validation evidence. Cargo used the worktree's `target/`, Rust
1.100.1, offline resolution, `CARGO_INCREMENTAL=1` and 16 build jobs.
The verified static ORT input, MiniLM profile, GTE cache, matched companion
hashes and exact commands are recorded under `temp/wb-remove-split-r2/`.

- `cargo clippy --workspace --all-targets --locked --timings --jobs 16 -- -D warnings`
  passed in 118.206 s with default features. The report is
  `cargo-timing-20261207T100027211Z-719555f3e0ee951c.html`.
- `cargo fmt --all --check`, VS Code TypeScript compilation, the four-file
  Admin asset drift check, I3 semantic fixtures, 13 terminal registry
  fixtures, and check-repo all passed. Check-repo verified 5,176 public
  files, I2 and I3 TypeScript generation and 362 Help mappings with
  four pending and zero errors. The branch whitespace command is
  `git diff --check 679b7907e`.
- Admin ran 299 tests with 297 passed and two skipped. Shared UI ran 254
  with 253 passed and one skipped. The Help suite ran 22 cases. Its two
  browser observer skips under host Node 24.21.0 passed when selected
  against the retained Node 24.15.0.
- A single all-features Nextest run across the 13 touched crates used
  profile `ci`, `--locked --timings --build-jobs 16` and
  `--ignore-default-filter`. It ran 5,585 tests across 105 binaries in
  1,477.290 s, with 5,584 passed, one failed and 80 skipped. Total command
  time was 1,807.873 s and the Cargo report is
  `cargo-timing-20261207T100540769Z-719555f3e0ee951c.html`.
- `management_workspace_defaults_cross_browser_cookie_native_i2_and_cli`
  failed when the MCP response omitted `private/policy.md`. The assertion
  is unchanged from `679b7907e`. The existing workspace-default entry in
  [Known issues](known-issues.md) records a coverage and timing problem in
  the same test. The cause of this earlier assertion failure is open.
  Both kernel layout campaigns, the console citation parity test, the
  typed split catalog refusal and the long store backlog test passed.

The owned test processes settled. The UI cache, test scratch and temporary
companion copies were removed. The build target and local receipts remain.
Free space after cleanup was 780,244,094,976 bytes on C: and
1,953,647,616,000 bytes on D:. The branch is local.

## 7 December 2026 · Decision 85 rebase onto the Core ML head

Replayed `679b7907e..7eae26444` onto `7f8b24a37` on
`prep/remove-index-split-r3`. The tested source was `1a845d12e`, and
`prep/remove-index-split-r2` still points to `7eae26444`. The Admin generator
sealed the merged Help and Admin sources as `app.5bf18e0b.js` with its
three companion files. Both ledger histories are preserved in date order.

Windows shell, default owner and interactive Explorer were verified as
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
Cargo used Rust 1.100.1, the worktree's `target/`, the verified static ORT
inputs, offline resolution, `CARGO_INCREMENTAL=1` and 16 build jobs.
The exact commands, fixture and binary hashes, and output are retained in
`temp/wb-remove-split-r3/`.

- Warnings-denied workspace Clippy passed with default features in
  49.306 s and with `airk-cli/gpu-cuda,airk-retrieval/test-support` in
  74.886 s. The reports are
  `cargo-timing-20261207T110314743Z-719555f3e0ee951c.html` and
  `cargo-timing-20261207T110409290Z-719555f3e0ee951c.html`.
- `cargo fmt --all --check`, TypeScript compilation, the four-file Admin
  drift check and the I3 fixture check passed. Check-repo passed after
  clearing the worker's Git literal-pathspec setting. It verified 5,186
  public files, I2 and I3 TypeScript drift and 362 Help mappings with four
  pending and zero errors. The whitespace check used `git diff --check 7f8b24a37`.
- With Node 24.15.0 and Edge 158.0.4370.61, Admin passed 295, failed two
  and skipped two. In `workbenchSearch.dom.test.mjs`,
  `Evidence drops captures, cursors and late pages when its index or bookmark changes`
  reached the DOM deadline while waiting for the refused watch observation.
  `direct project bookmarks show approved metadata and fetch one record only on explicit expansion`
  reached the same deadline waiting for the direct bookmark view. The
  latter is tracked in [Known issues](known-issues.md). Shared UI passed
  253 with one skip. All 22 Help tests passed.
- The single Nextest run used profile `ci`, `--all-features`,
  `--features airk-retrieval/test-support`, `--ignore-default-filter` and
  packages `airk-cli`, `airk-mcp` and `airk-service`. It passed all 2,037
  tests across 42 binaries with 19 skipped. That includes 668 CLI, 212 MCP
  and 1,157 service passes. The run took 1,098.323 s after compilation,
  1,379.332 s including compilation. The Cargo timing report is
  `cargo-timing-20261207T110602287Z-719555f3e0ee951c.html`. The workspace-default
  parity case passed in 9.518 s in the batch.

The owned test processes settled. The test scratch, companion copies and UI
compile cache were removed. Free space afterward was 735,891,632,128 bytes
on C: and 1,953,641,394,176 bytes on D:.

## 7 December 2026 · macOS gte catalog admitted as a container input

The full Python packaging run on the landed head `8cbf45786` failed `test_container_inputs.test_all_external_rust_test_inputs_are_exact_manifest_files`. The Core ML route added `include_bytes!("../../../../scripts/workbench-scoring/gte-catalog-macos.json")` in `airk-service/src/scoring_qualification/mod.rs`. The container manifest, the Dockerfile and `.dockerignore` did not list that file. The cause was the landing recipe: the macOS landing ran all 14 decision 50 packaging modules, but `test_container_inputs` is not one of them, so the omission went unnoticed. The fix, on `prep/coreml-container-input`, admits the exact file beside `gte-catalog.json` in `scripts/container-inputs.json`, the `.dockerignore` allow list and the Dockerfile `COPY`. The other `include_bytes!` and `include_str!` inputs added in `679b7907e..8cbf45786` were checked against the manifest: `build-service-runtime.py`, `gte-panel-tensors.json` and `gte-panel-fp32.json` were already listed. Decision 50 now runs `test_container_inputs` in any batch that changes Rust sources containing `include_bytes!` or `include_str!`, or the container manifest, Dockerfile or `.dockerignore` (coordinator, 7 December 2026).

## 7 December 2026 · Decision 85 rebase onto the container-input head

Replayed the lander's 11 commits from `8cbf45786..c4e765f64` onto
`bb3c23cde` on `prep/remove-index-split-r4`. The tested source was
`3c78e99d2`. The only conflict path was the ledger, and both histories were
preserved byte-for-byte in date order. The six paths changed by the
container-input head account for the full diff from the lander replay.

The Windows shell, token default owner and interactive Explorer matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
Python 3.13.7 ran the requested checks. Exact commands and elapsed times
are retained in `temp/wb-remove-split-r4/`.

- `scripts.tests.test_container_inputs` passed all 10 cases in 38.051 s,
  including the macOS gte catalog admission.
- The 14 decision 50 packaging modules ran 248 cases in 109.890 s, with
  230 passed and 18 skipped by the platform and fixture gates.
- `scripts/check-repo.ps1` passed for 5,186 public files. The branch
  whitespace check used `git diff --check bb3c23cde`.

The test fixture directory was empty at teardown.

## 7 December 2026 · 1.9 GPU and index split documentation

`docs/final-1.9-gpu` starts at `39eca5fc8e0d04d951cb20550a73789da1c4990e` in the
`wb-docs-final` child worktree. The Windows shell, token default owner and
interactive Explorer matched `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP tools were unavailable.
Local sources and the verified same-user shell supplied the evidence. The
announcement draft copied from the main checkout matched SHA-256
`7f08981696847ddff50ec34f4ff3b09c5d23afcb47990d74a1e84b148f32331e` before editing.

The READMEs, release notes and announcement describe CUDA prerequisites,
Core ML, CPU fallback and background warm-up. The release records also
describe the starting status, resident-project caps and removal of index split.
The CUDA deferral is marked fixed at `f29c061ca`. The Neo comparison rounds
the recorded 426.8 ms and 837.1 ms from the same run. The Linux CUDA figure
comes from WSL2. Final package identities, qualification and timings are
pending the release gate.

Two native Help topics changed. The shared Help manifest and sealed Admin
bundle were rebuilt. The native, CLI and I3 Help projection generators left
the pilot fixtures byte-identical. Self-review compared the topic bodies and
confirmed that the generated catalogs retain the same topic IDs and schemas.

Windows Cargo validation used pinned Rust 1.100.1,
`--lib --no-default-features --locked --offline --timings -j 8`,
`CARGO_INCREMENTAL=1`, target `temp/docs-final-help/target` and Nextest's `ci`
profile. Timing reports are retained in `temp/docs-final-help/timings/`.

| Cargo selection with the common options above | Result |
| --- | --- |
| `cargo nextest run --profile ci -p airk-mcp -E 'test(help_content_manifest_matches_native_owners) \| test(ui_pilot_help_native_cases)'` with `AIRK_WRITE_HELP_CONTENT=1` and `AIRK_WRITE_UI_PILOT_HELP=1` | 2 passed, 210 filtered, 139.789 s. Nextest `0119a594-5b90-4a7e-8006-6bc4c2e0fa7e`. Timing `cargo-timing-20261207T125641636Z-ee1476d8c141e77e.html`. |
| `cargo nextest run --profile ci -p airkctl -E 'test(ui_pilot_cli_semantic_cases) \| test(help_catalog)'` with `AIRK_WRITE_UI_PILOT_CLI=1` | 2 passed, 439 filtered, 96.975 s. Nextest `2b868ca8-1b1a-4878-80d9-86302837115a`. Timing `cargo-timing-20261207T130029637Z-ee1476d8c141e77e.html`. |
| `cargo nextest run --profile ci -p airk-https -p airk-mcp -E 'test(ui_pilot_i3_semantic_cases) \| test(help::) \| test(ui_pilot_help_native_cases)'` with `AIRK_WRITE_UI_PILOT_I3=1` | 18 passed, 346 filtered, 105.050 s. Nextest `c9b20706-d94f-43ef-99c3-7e2b5f0ce172`. Timing `cargo-timing-20261207T130330004Z-ee1476d8c141e77e.html`. |

Node 24.21.0 ran the existing TypeScript route prerequisite and
`node packages/vscode/scripts/build-explorer.cjs --write-help-manifest`.
`npm run build --prefix packages/admin`, `npm run check --prefix packages/admin`
and `npm run compile --prefix packages/vscode` passed. The extension emitted
the existing CSS `@import` warning. The frontend Help tests passed all 16
cases with `node --test packages/ui/test/helpManifest.test.mjs packages/ui/test/helpPresentation.test.mjs packages/ui/test/helpRoute.test.mjs packages/ui/test/helpSearch.test.mjs packages/admin/test/helpSemantics.test.mjs`.
The resulting sealed Admin JavaScript has SHA-256
`bb7da90d6afe2eda501f4670a6cb61dc8847254a76b0f548c7b05031d18a93bd`.
`pwsh -NoProfile -File scripts/check-repo.ps1` passed, including Markdown
paths and Help coverage. `git diff --check HEAD` passed.

The first Cargo reservation was 10 GiB on C: with 726,706,561,024 free bytes
and a 50 GiB free-space floor. Node used a separate 1 GiB reservation.
The I3 run reserved up to 10 GiB more with 714,089,299,968 free bytes.
After the writers exited, the owner audit covered 14,143 entries. Cleanup
removed 9,247,655,693 bytes of Cargo files and left 717,465,186,304 free bytes
on C:. The three timing reports were retained with matching checksums.

## 7 December 2026 · Python release and CI test fixtures

The Windows Python suite passed all 22 unittest invocations from CI, Downloads
and GitHub release. Full discovery selected 1,824 tests, with 1,791 passed and
33 skipped in 338.182 s (344.023 s wall). The installer alias lease case ran
and passed. Qualification, Release tag and Extension release contain no
unittest invocations. Those workflows use native runtime or release artifacts
and were outside this run.

| Failure | Cause | Fix |
| --- | --- | --- |
| Five cases in `test_release_version` | `7a115dcf8` replaced the test fixture's `split_release` helper when it rebuilt the downloads page. The planner dynamically loaded the downloads test module under the name `download_tests`, which the earlier discovery receipt identified as a clash. | Both test modules import the independently specified 1.9 release listing. The planner still checks version allocation, retry, partial publication, channel conflicts, drafts and legacy per-platform VSIX rejection. Missing portable packages and missing screenshots now have explicit rejection cases. |
| `test_onnx_storage_paths` | The Context weight8 exporter and pinned storage normalizer were removed in `af034101d`. | Removed both test methods in `892b6c28e` under Decision 72. |
| `test_qwen_asset_acquisition_paths` | Both Qwen acquisition entry points were removed in `af034101d`. | Removed four test methods in `892b6c28e` under Decision 72. One method exercised two subtests. |
| `test_qwen_export_paths` | The Focus experiment, static and weight8 exporters were removed in `af034101d`. | Removed four test methods in `892b6c28e` under Decision 72. |
| Alias lease case in `test_installer_cli_alias` | Contracts discovery selects the test without setting `AIRK_INSTALLER_ALIAS_TEST_ROOT`. | The test creates its own temporary directory and exercises both real wrapper functions with mocked native setup. |
| Portable, standalone Linux, publication adapter and shell fixtures | A fresh checkout has no ignored `artifacts/` directory. The portable package case reproduced the missing-parent error. | Package fixtures create their required parent. Shell fixtures use the ordinary test temporary directory. |

Validation ran on the fresh `fix/python-suite-green` child from
`88b73ac990a9d322e4c71cbbf6c1f8ef2be18e65` with Python 3.13.7 on Windows.
The effective account, default owner and current-session Explorer matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP
was unavailable. Native qualification and publication were outside this
dispatch. The installed AIRK was left alone.

Each filtered command used `python -m unittest discover -s scripts/tests -p
<pattern> -v`. Full discovery used `python -m unittest discover -s
scripts/tests -v`. Counts below include skips. Each command exited 0.

| Workflow | Pattern | Selected | Skipped | Wall seconds |
| --- | --- | ---: | ---: | ---: |
| CI | `test_ci_plan.py` | 21 | 0 | 0.310 |
| CI | `test_package_extension.py` | 36 | 4 | 4.695 |
| Downloads | `test_downloads_site.py` | 13 | 0 | 0.560 |
| Downloads | `test_help_site.py` | 13 | 2 | 4.128 |
| Downloads | `test_published_help.py` | 3 | 0 | 0.511 |
| GitHub release | `test_github_release.py` | 35 | 0 | 57.658 |
| GitHub release | `test_ci_*_signing.py` | 20 | 0 | 4.283 |
| GitHub release | `test_standalone_*.py` | 31 | 1 | 4.039 |
| GitHub release | `test_split_receipts.py` | 9 | 0 | 0.510 |
| GitHub release | `test_publication_contract.py` | 2 | 0 | 0.155 |
| GitHub release | `test_publication_adapters.py` | 5 | 0 | 4.311 |
| GitHub release | `test_verify_published_release.py` | 6 | 0 | 1.251 |
| GitHub release | `test_package_portable.py` | 10 | 0 | 3.460 |
| GitHub release | `test_release_authority.py` | 10 | 0 | 0.169 |
| GitHub release | `test_campaign_release.py` | 10 | 0 | 0.486 |
| GitHub release | `test_retained_publication.py` | 6 | 0 | 0.597 |
| GitHub release | `test_model_build_inputs.py` | 6 | 0 | 0.485 |
| GitHub release | `test_ci_candidates.py` | 24 | 0 | 0.579 |
| GitHub release | `test_release_promotion.py` | 10 | 0 | 8.857 |
| GitHub release | `test_release_version.py` | 16 | 0 | 0.940 |
| GitHub release | `test_extension_release.py` | 2 | 0 | 0.871 |

`python scripts/tests/test_release_version.py -v` passed all 16 cases in
0.961 s wall. `python scripts/release-version.py check` passed for 1.8.219 in
0.210 s. `pwsh -NoProfile -File scripts/check-repo.ps1` passed for 5,185
public files in 29.864 s, including the AGENTS/CLAUDE byte comparison.

Two additional CI quick-job Python checks failed on paths unchanged from the
base. `python scripts/dev/boundary_check.py` reported four orphan Rust
files and six changed module cycles in 6.221 s. The Rust owners are
`airk-cli`, `airk-kernel`, `airk-core`, `airk-mcp`, `airk-process`,
`airk-service`, `airk-store` and `airkctl`. `python
scripts/dev/d6_archive_docs.py --check` reported 14 missing in-document image
references in `docs/Workbench-v2/design/alt-airk.original.md` in 2.775 s.
Both checks remain open for integration.

Full discovery log SHA-256
`cea013cbef87f0e1fc343fcb13a9049a69838992583a5bbdf55563fbcd5d5799`.
Command receipts are in `%TEMP%/airk-python-green-task_1300f2851589/logs/`.
The task reserved 1 GiB of temporary space on C:, with floors of 150 GiB on C:
and 200 GiB on D:. After test writers exited, cleanup removed 12 owned entries
and 1,610 bytes from the disposable `artifacts/` tree. Free space after
cleanup was 710,830,690,304 bytes on C: and 1,952,456,970,240 bytes on D:.

## 7 December 2026 · Windows Edge Admin DOM deadlines

The Windows Edge DOM harness disables `msOneAuthWAM` and `msForceOneAuthWAM`
for its disposable Edge processes. On Edge 158.0.4370.61, OneAuth
`TrackAccountChange` jobs occupied browser workers while synchronous font
requests blocked renderer layout. The fixed batches exercised the original deadlines and assertions.

The focused sign-in trial still queued 390–391 account-change tasks per
browser. The longest synchronous font requests were 3.069 s in Evidence watch,
3.065 s in direct bookmarks and 2.932 s in Records and Local scoring. The
requests used only 1–2 ms of renderer CPU. After disabling the two OneAuth
features, the trace recorded zero account-change tasks and maximum lookup
times of 0.760 ms, 0.861 ms and 4.313 ms in those cases. All three passed.
The traces are in `08-focused-signin-disabled` and `10-focused-wam-disabled`
under the receipt root. Chromium services font requests on a browser thread-pool
sequence. [Chromium font service](https://chromium.googlesource.com/chromium/src/+/HEAD/components/services/font_data/font_data_service_impl.cc#74)

The [original qualification issue](known-issues.md#windows-batch-deadline-receipts)
came from full batches. On this worktree the baseline attempt passed all three
target cases. Its guided-evidence worker exited before running because the
fresh checkout lacked the editor's esbuild dependency. After installing the
locked editor dependencies, the guided-evidence file passed all eight tests
and the editor build passed with the existing CSS `@import` warning. The baseline
attempt consumed the first of the three full Admin batch slots.

| Selection | Passed | Failed | Skipped | Elapsed (s) | Receipt directory |
| --- | ---: | ---: | ---: | ---: | --- |
| Admin baseline attempt | 289 | 1 | 2 | 84.153 | `01-baseline-admin` |
| Admin with the fix, first batch | 297 | 0 | 2 | 63.622 | `11-admin-fixed-1` |
| Admin with the fix, second batch | 297 | 0 | 2 | 64.103 | `12-admin-fixed-2` |
| Shared UI with the fix | 253 | 0 | 1 | 46.824 | `13-shared-ui-fixed` |

| Case | Baseline attempt | First fixed batch | Second fixed batch |
| --- | --- | --- | --- |
| Direct-project bookmarks | Pass | Pass | Pass |
| Evidence refused watch | Pass | Pass | Pass |
| Records and Local scoring before project choice | Pass | Pass | Pass |

The three Admin batches each used one Node v24.21.0 test worker at a time, and
each drained all 24 named jobs with zero remaining profiles. Shared UI drained all 12 named jobs and left zero profiles. The
fixed batches used harness SHA-256
`00a2559ddbde591af6e2c23de9d815782da1b3c76cb46a7e13499d7b54eb5917`
on integration base `88b73ac990a9d322e4c71cbbf6c1f8ef2be18e65`. The exact
commands, TAP, worker-exit journals, traces and disk readings are private
receipts in `wb-edge-deadlines/temp/admin-edge-batch-deadlines/`.

The active Explorer, effective account and default owner matched
`TYAI\tdotn` with SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
AIRK MCP was unavailable. The browser reservation was 1 GiB on C: above a
150 GiB floor, with a 200 GiB floor on D:. After shared UI, C: had 710,833,860,608 free bytes and D: had
1,952,456,970,240. Automatic execution policy rejected removal of the owned
cache directories. The caches and diagnostic traces remain under the receipt root.

## 7 December 2026 · CI boundary and archive checks

The quick job in `.github/workflows/ci.yml` runs both checks. The five
release and qualification workflows named in the previous entry do not
invoke either check directly. Windows validation for this follow-up used
the same verified `TYAI\tdotn` account, owner and interactive SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. The branch started this
dispatch at `cbe121a4db27b9a0d7e7d316597ed76159a1512b`. AIRK MCP was unavailable.

| Finding | Disposition |
| --- | --- |
| `case_witness_fixture/{docx,exporter,role_exporter}.rs` | Preserved all three sources and their README byte-for-byte under `crates/airk-cli/tests/fixtures/case_witness/`. The first exporter is compiled by the integrated witness and the CLI fixture. Board 11 compiles the role exporter, and both exporters compile the DOCX module. The three source-location consumers were updated. |
| `airk-kernel/src/current/indexing/tests.rs` | Removed in `5fb31bfb02ae388101a221642b07b7cd2428b96b`. The plain writer cutover `3f3baa75a` removed its sole `mod tests;` mount. The Cargo walk reached no target, the parent contains no mount, and source search found no replacement include or consumer. All 27 old test bodies remain in Git history at `877c8f477`. |
| Core cycle | Shared window scope and lease contracts now live with scope records and are still re-exported by `service`. The moved types and their serialization declarations are byte-identical. |
| MCP cycle | The catalog owner builds the same advertised schemas and accepts settings lazily. Response and selector helpers have leaf owners. The exact unified catalog construction was compared after moving it. |
| Process cycle | Windows argument quoting and error-mode handling live in shared launch helpers. Bounded, guarded and detached launches use the same implementations and existing public detached imports. |
| Service cycle | Resident scoring owns the unchanged platform catalog bytes. Qualification uses that owner. |
| CLI cycle | Native feedback has a shared owner. CLI streams remain in the CLI adapter. Evidence owns the common read arguments, and skill inventory receives the same executable resolver from its callers. |
| Store cycle | Added only `index` to the existing Store component in the boundary baseline. The index contract explains current-scope and lexical witness validation and vector manifest and row mapping changes in the same SQLite transaction. This narrow baseline change is submitted for coordinator review. |
| Fourteen broken image links | Retained the historical captions as prose in `alt-airk.original.md`. The original mockup PNGs are absent from the checkout. |

| Check | Windows result |
| --- | --- |
| `python scripts/dev/boundary_check.py` | Passed in 8.471 s. Existing stale-entry and cycle-shrink warnings remain. |
| `python scripts/dev/d6_archive_docs.py --check` | Zero problems in 20.504 s. |
| `pwsh -NoProfile -File scripts/check-repo.ps1` | Passed for 5,198 public files in 27.720 s. |
| `cargo +1.100.1 fmt --all -- --check` | Passed in 17.712 s. |
| `python -m unittest -v scripts.tests.test_boundary_check scripts.tests.test_d6_archive_docs scripts.tests.test_container_inputs` | 35 passed in 45.815 s (46.116 s wall). |
| Scoped Clippy | Seven explicit packages, all targets, no default features, eight jobs, offline, locked, and warnings denied. The corrected run passed in 44.382 s wall. Earlier attempts identified feedback and MCP visibility, import and lint corrections. |
| Focused Nextest | 8 passed across 4 binaries, 1,121 filtered, 125.884 s wall. Run `b08cf88b-7be4-4153-a42a-1ba56ea6f7ea` used the `ci` profile with no default features. |

The pinned Windows toolchain was Rust 1.100.1. Cargo used
`CARGO_TARGET_DIR=temp/ci-boundary-cargo` and `CARGO_INCREMENTAL=1`.
The local logs retain complete commands, timings and output in
`%TEMP%/airk-boundary-ci-task_9c8c22637544/logs/`. This run compiled native
consumers and exercised scoped cases. The separate installed AIRK gate
was outside the dispatch.

The initial C: reserve was 20 GiB above the 150 GiB floor. D: retained its
200 GiB floor. After compilers and tests settled, the owner audit covered
13,933 target entries. Cleanup removed 7,749,734,666 logical bytes. C: free
space rose from 691,526,078,464 to 698,957,164,544 bytes. D: had
1,952,455,426,048 free bytes. Five timing reports were copied with matching
hashes before removing the disposable target.

## 7 December 2026 — Corrections for 1.8.221 editor gate cases 13.5, 13.7, 13.9 and 13.10

The Windows child worktree `vscode-gate-cases` starts at `88b73ac99` on
`fix/vscode-gate-cases`. The effective user, default owner and interactive
Explorer SID matched `TYAI\tdotn`, `S-1-5-21-3678370870-3858642417-826968105-1002`.
AIRK MCP tools were unavailable. The evidence is the installed 1.8.221
run at `wb-gate-1821/temp/integrated-suite/editor-20261207T135708.5276907Z`
and its per-case receipts.

- **13.5 and 13.7, product and harness.** The preflight catalog and the
  native search both report Munarium's namespaced Windows root. The
  passage projector removed the namespace from the source root before
  comparing it with an index root that still had the namespace. The
  archived 1.8.221 projection module reproduced the exact passage
  refusal. The editor now validates and normalizes both roots before
  comparison. The regression also refuses a different root, revision
  reference and relative locator. The note cases need the project
  authority required by decision 57, so a stored Open default now sends
  the cases to a disposable covering project.
- **13.9, product.** The interrupted receipt retains the earlier result
  and the retryable Stop outcome. The failure screenshot shows a ready
  Explorer with an empty form and the normal Search button after Start.
  The controller was initialized without the Open scope identity when
  the host had already resolved a stored default. Reannouncing that
  default after reconnect looked like a scope change. The regression
  reproduces the reset before the fix, then verifies the retained
  diagnostic, the explicit retry and the fresh result. The case records
  the query and control state on a future Retry control failure.
- **13.10, harness.** The `scope-resolve.json` receipt contains a stored
  Munarium default. The case tested the pathname returned by `record`,
  so its guard accepted the Open route and both sides correctly
  returned a singleton Open body. The runner now inspects the native
  response, resolves a disposable covering project when needed, and
  compares the CLI and editor from the same folder. It still requires
  a window-owned combined body with exactly the covering index.

Pinned Node 24.15.0 compiled the extension with
`npm run compile --prefix packages/vscode`. The serialized commands
`node --test --test-concurrency=1 packages/vscode/out/test/*.test.js packages/vscode/src/test/*.test.mjs`
and `node --test --test-concurrency=1 packages/ui/test/*.test.mjs` passed
1,129 of 1,131 in 52.371 seconds and 253 of 254 in 78.595 seconds,
respectively, with two and one opt-in skips. The final focused run passed
all three gate regressions. The repository check passed for 5,187 files.
`node --test scripts/integrated-suite/extension-suite.test.cjs` passed
all nine tests. The `python -B scripts/dev/contract_types.py <contract> --check`
runs passed for I2, I3, Workbench packet and Workbench reads. The focused
failure reproductions and candidate logs are under
`vscode-gate-cases/temp/vscode-gate-validation/`. No native service source
or wire contracts changed. The gate seat owns the installed rerun against
the corrected candidate. No paid calls ran.

### 7 December 2026 — Workbench 1.8.221 browser and Trail gate fixes

The fixes are in the gate harness on `fix/workbench-browser-gate`, from
`88b73ac990a9d322e4c71cbbf6c1f8ef2be18e65`. The installed candidate was
observed with read-only commands. Restart, recording and provider settings
were left to the running gate. No provider calls ran.

| Case | Gate receipt and correction |
| --- | --- |
| 6A.6 | Each of five agents had a qualified payout citation, asserted statement and matching host exit in its native Trail. Each of the 20 initial frames showed the first page of the reopened JSON. The renderer check now pages through the complete displayed Trail and checks those three observations. The live payout frame carries the answer and terminal state. Trail withholds unsafe prose under the existing projection contract. The approved deferred issue about stream redaction concerns the full-text capture filter. [Trail disclosure](../../crates/airk-core/src/workbench_records/READ_CONTRACT.md#disclosure-and-comparison) · [Known issue](../arbiter/knownissues.md#workbench-agent-answer-stream-is-not-redacted-deferred-after-19) |
| 6.3 | The cited revision was inside the closed Indexed publication disclosure. The runner now opens it and compares its token with the publication for the selected search citation. |
| 6.5 | The original host-wide snapshot went from 18 to 19 named processes. PID 162036 had no retained ancestry. The probe now anchors both snapshots to the native service instance and PID, and checks descendant creation times. Both I4 snapshots found one `conhost.exe` and zero agents. A separate read-only sample of installed 1.8.221 also found only `conhost.exe` below its service. These samples cover their observed process trees. |
| 5.8 | The Admin tab correctly showed “Service restarted. Sign in again.” The runner now checks that state, redeems a fresh entry and compares the recovered Admin health instance with native CLI health. |
| 6.4 | The Recipe index label's raw text concatenated with its first option. The text regex therefore timed out. The picker and disposition index controls now use accessible combobox names. Edge exercised the picker on the private I4 service. |
| N4 | The agent `airk_search` path returns ordinary ranking. Human UI Search adds a scoring annotation over the same body. The comparator checks the annotation's scope and ranks, then compares complete ordinary result envelopes with only the documented owner bindings and timing normalized. It matched the four retained 1.8.221 receipt pairs for 5.4, 6.2, 6.6 and 6.8. The harness retains both wire replies. [Search scoring contract](scoring-contract.md#earlier-native-reads-settings-and-lifetime) |

Node 24.21.0 passed 297 Admin checks with 2 skips and 253 shared UI checks
with 1 skip, using `node --test --test-concurrency=1` on each package's
`test/*.test.mjs`. The Admin asset and type check and the extension compile
passed. The browser runner controls passed 12 with the Windows Edge fixture
enabled. Python passed 11 comparator and 19 Trail and console controls.
Repository and whitespace checks passed, including AGENTS and CLAUDE byte
equality. AIRK MCP tools were unavailable in this dispatch.

I4 used four Cargo jobs, Windows incremental builds, the isolated
`temp/browser-gate-fix/cargo-target` and the private `-source-scratch` sibling.
The client build took 117.077 s. Nextest run
`138d8fd7-dbd2-4851-ac3d-97e43f34f84b` passed scoring fallback and native
recipe parity with 101 filtered. The code citation test refused before
service startup because the fixture client environment variable was unset.
Run `4e894822-2bdf-4858-97cf-f960b26315d7` supplied the verified client and
passed that test and the live Edge fixture with 102 filtered in 58.046 s
including build. Edge compared the complete CLI and browser Search pages
and exercised the viewer, recipe picker and service process probe.
`temp/browser-gate-fix/` holds the exact commands, logs, artifact hashes
and timing reports. Installed restart, full browser note and preview
journeys, and the five live agent runs still need the installed gate.

The effective account, token default owner and interactive Explorer matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
C: had 691,978,551,296 bytes free at cold launch, above the 150 GiB floor
with a 25 GiB reservation and 30 GiB concurrency headroom. The warm batch
reserved 12 GiB with 658,161,602,560 bytes free. D: stayed above its
200 GiB floor. After the owned writers exited, the file-owner audit covered
13,168 entries and 8,972,325,624 logical bytes. Shell policy rejected the
recursive cleanup, including the explicitly checked Cargo path. The
idle Cargo target and I4 scratch remain, and the smaller receipts are
copied under `temp/browser-gate-fix/i4-receipts/`.

## 7 December 2026 — Index-set gate defects (G3 4.7 and G5 5.2)

Branch `fix/index-set-gate` starts at `88b73ac99`. Windows execution
verified the effective account and default owner as TYAI\tdotn,
SID `S-1-5-21-3678370870-3858642417-826968105-1002`, matching the
interactive Explorer owner in session 1. AIRK MCP was unavailable in the
worker session. Validation used the private I4 fixture and local tools.

- **4.7-search (N2).** The 1.8.221 text and JSON receipts both report
  `scoped_read_unavailable`. Optional search scoring materializes ranked
  origins. The Core validator equated agent ownership with an empty
  Project list, so it refused membership-backed citations. Origin
  materialization now checks the attribution against the selected
  Projects. The I4 case covers the lexical Search CLI and compares
  the full `find_code` result across CLI and MCP, with one and three sets
  on the first index.
- **5.2 (N3).** The browser receipt has three HTTP 409 responses. The
  direct CLI status in the same receipt succeeded. The Admin request
  selects one whole index and supplies no Project, which the membership
  authority builder always refused. It now uses the canonical whole-index
  status reader at the Admin grant's revision and holds the Admin grant
  through delivery. The I4 case compares complete native results with
  zero and three sets. This failure and N2 occurred at different stages.
  A bounded stage and refusal class in the owner service log would make
  both failures diagnosable. The public refusal can remain terse.
- **4.7-set-apply.** The 1.8.220 G3 receipt shows CLI exit 0, three applied
  operations at revisions 50–52, and a harness verdict that counted the
  response steps incorrectly. The 1.8.221 gate report separately records
  that the runner retained its successful temporary set (H1). The CLI
  contract has separate per-operation transactions. A real later
  refusal now triggers a reviewed deletion of a set created by that
  invocation at its last confirmed catalog and set revisions. The I4
  test commits the first membership, refuses the second and observes
  neither the set nor its applied membership in the resulting catalog.
  A catalog advance or an unconfirmed cleanup can leave the set and
  produces `index_set_cleanup_incomplete` with its ID. A transactional
  guarantee across catalog advances and process loss needs a contract
  decision for a single native apply.

Receipts are under `temp/index-set-gate/` in `wb-fix-sets`. Rust 1.100.1
and Nextest 0.9.148 used `temp/index-set-gate/target`, incremental builds
and eight build jobs. The Clippy selection used all targets on
`airk-core`, `airk-cli`, `airkctl`, `airk-service` and `airk-https`,
with `--no-default-features --features airk-cli/test-i4-fixture --locked
--offline --timings -- -D warnings`. It passed in 7.939 seconds.
`cargo fmt --all --check` passed in 21.126 seconds. The private debug
I4 client build passed in 100.602 seconds.

Nextest used the same packages and feature, profile `ci`, `--lib --test
combined_reads` and two test threads. Run
`d70e86f3-4282-4d71-a797-5edc7ad6c5b6` passed 35 of 36 and skipped
2,267 in 346.162 seconds including build. The remaining case used a
`find_code` argument outside its schema. With that argument removed,
run `36219231-c1d3-4137-882b-fc8e15449969` passed one and skipped 2,302
in 49.512 seconds including build. The other 35 cases exercised the same
service code. Repository, instructions-file equality and whitespace checks
passed. The boundary checker reproduced the base commit's four orphan
files and six cycle findings.

C had 701,083,394,048 bytes free at admission and D had
1,952,448,745,472. The C reservation allowed up to 100 GiB for compilation,
fixture scratch and Cargo cache overhead above the 150 GiB floor. On
settlement C had 648,412,975,104 bytes free and D had 1,952,444,239,872,
above the 200 GiB floor. The owner audit checked 18,871 entries, found
an empty fixture scratch directory and observed no remaining owned compiler
or fixture process. It recorded the debug image hashes and retained the
warm 14,077,279,848-byte logical target. Copilot review and a new installed
gate run remain pending.

### 7 December 2026 · Integrated gate harness corrections

The dispatch used the fresh `wb-fix-harness` child checkout on
`fix/gate-harness` from `88b73ac99`. The shell, Explorer and default owner
matched `TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
AIRK MCP tools were unavailable. Local source and retained gate receipts
supplied the evidence. Copilot review follows this worker handoff.

| Case | Receipt and correction |
| --- | --- |
| R1 / 10 | `wb-gate-1821/temp/integrated-suite/20261207T132718.3297453Z` failed library equality only at `policy_contract`. The comparator checks the target version's policy contract on each page and preserves comparison of the remaining fields. Search accepts the changed scoring profile and values while comparing the ranked sequence and the complete retained results. Both retained pairs now pass. |
| 4.7 | `wb-gate-ready/temp/integrated-suite/20261206T235336.6821245Z/4.7-set-apply.stdout.txt` contains three reviewed operations and three matching Apply receipts. The corrected check accepts those bytes and rejects a mismatched receipt. Cleanup finds the run-owned set, verifies its members and deletes it even after Search fails. It verifies set absence and retains the smoke index for later cases. |
| 5.3 | `browser-20261207T142002.3344611Z/5.3/receipt.json` shows two successful set deletions followed by a receipt-path collision. Cleanup binds the set to the fixture membership and names each receipt by the affected set or index. |
| 6A | The 1.8.220 delete returned exit 1 after committing, leaving the payout index live without its set. Both 1.8.221 cleanup calls returned 0. The runner now verifies set absence before retirement and checks the index tombstone afterward. Its summary records set and index state, mutation errors, and whether the source and data directories remain. |
| 13.1 | `editor-20261207T135708.5276907Z/13.1/second-index.json` selected the orphaned payout index `idx_8c60ff704f8b60a0aa88f6299b57c80a`. The rerun `editor-20261207T141833.1408977Z` selected `airk-smoke`. The case now creates its own index and verifies set deletion and index retirement before removing its files. |
| 6.10, 6.11, 13.11, 13.12 | The browser and editor selectors now cover decision 82 with two disposable indexes per case. The browser verifies browsing, continuation, typed omissions and download bytes. The editor compares the retained Records page to the owner CLI and exercises v3 export, changed-scope refusal, partial import and retry. |
| 2.3-signed-in and 8.3 | The previews and runbook identify these observations as operator-only. The unattended run still checks the Admin bookmark and login task registration. |

The harness checks passed 21 Node tests, 11 Python comparator tests and 17
Python section 6A tests. PowerShell parsed the five wrappers and previewed
sections 2, 4, 8 and 10, browser cases 5.3, 6.10 and 6.11, editor cases 13.1,
13.11 and 13.12, and all seven 6A IDs. The repository check and whitespace
check passed. The installed gate, scoring assertions and H5 were untouched.
The new browser and editor journeys still need installed runs on a candidate
that contains the browsing implementation from `prep/record-browse`.

The scoped Windows native check used Rust 1.100.1, the dedicated
`temp/gate-harness-native` target, `CARGO_INCREMENTAL=1` and eight build
jobs. C: had 690,130,788,352 free bytes before the native reservation of
16 GiB. Floors were 150 GiB on C: and 200 GiB on D:. The companion build
ran `cargo build -p airkctl --bin airk --no-default-features --features test-i4-fixture --locked --offline --timings --target-dir $target --jobs 8`
in 123.334 s. The companion SHA-256 was
`bfea0d450e2125657ddf741fa29129805978b7da9e816d57c79d8fef65edc841`.
The service SHA-256 was
`803df540ac8c0720af2ca7a3df748f609ad216309b00ec7fbb7778aaf87c89d3`.

`cargo nextest run --profile ci -p airk-cli -p airk-core -p airk-store --no-default-features --features airk-cli/test-i4-fixture --lib --test combined_reads --test workbench_transfer_v3 --locked --offline --timings --target-dir $target --build-jobs 8 --test-threads 1 -E 'test(workbench_transfer_v3)'`
selected seven tests with 1,361 filtered in 298.018 s including compilation.
The six Core and Store cases passed. The I4 test refused scratch under the
checkout, then refused the native Temp parent because foreign principals
could write there. The same command filtered to
`test(workbench_transfer_v3_on_project_admin_and_owner_routes)` passed the
one I4 case with 1,367 filtered in 17.418 s under the new same-owner
`wb-fix-harness-source-scratch` sibling. No permissions changed. The fixture
directory was empty after teardown and was removed. Receipts are
`temp/gate-harness-nextest.log`, `temp/gate-harness-i4.log` and
`temp/gate-harness-i4-source-scratch.log`. Cargo timing reports remain in
the dedicated target. The owner audit checked 13,876 target entries and
10,580,381,687 logical file bytes. The two empty temporary directories
were removed. The branch retains its warm Cargo target. At audit close,
C: had 644,453,048,320 free bytes and D: had 1,952,443,731,968.
The native tests covered isolated I4, Core and Store transfer. The installed
AIRK instance did not participate.

## 7 December 2026 · Edge startup tab and profile teardown follow-up

The landing batch at `c09da6b71` and the earlier worker batches all used Edge
`158.0.4370.61`. The installed version directory and DLL were created on
5 December around 02:37 UTC. In the failed landing run, all nine Strategies
cases used one test worker whose selected page and initial frame had an opaque
origin. The first fixture reset hit that page's Trusted Types policy and later
cases cascaded from the failed setup. The harness now creates its own blank
page and attaches using its DevTools target ID. The selection control lists a
browser startup tab first and checks that a missing fixture target is refused.
[Chromium WebUI Trusted Types](https://chromium.googlesource.com/chromium/src/+/db4cd781e7fea2aac6f75725899e241aca7be1c1/docs/trusted_types_on_webui.md)

The two Workbench failures were in the Windows delete-access probe for root
`.tmp` entries. The landing log carries Win32 error 5 and omits the underlying
native status. A controlled open handle marked for deletion produced the
identical failure in the original harness. Windows reports error 5 with
`STATUS_DELETE_PENDING` while that handle is live and file-not-found after it
closes. The fixed probe waits for this specific state under the original
job deadline and reports other access denials with their native status.
[Windows CreateFileW](https://learn.microsoft.com/en-us/windows/desktop/api/fileapi/nf-fileapi-createfilew#files)

The landing receipts used distinct leased profile paths. The historical receipt
scan found no concurrent AIRK browser run in that window. The Windows Security
process history was inaccessible and Sysmon was absent. The baseline comparator
sampled the process table 50 times and saw no other browser-test process. The
`c09da6b71` comparator's last browser job exited at 15:01:55.212 UTC.
Another seat's Admin Node command started at 15:01:55.320 UTC during final
reporting and opened its first browser profile at 15:02:52.521 UTC. Two earlier
preflight attempts declined to start because a browser suite was active.

| Serial suite | Passed | Failed | Skipped | Elapsed (s) | Receipt directory |
| --- | ---: | ---: | ---: | ---: | --- |
| Admin `88b73ac99` | 296 | 1 | 2 | 103.084 | `01-baseline-admin` |
| Admin `c09da6b71` | 297 | 0 | 2 | 73.600 | `04-oneauth-admin` |
| CDP and Windows job controls | 13 | 0 | 0 | 10.264 | `06-cdp-and-job-controls` |
| First live DOM and lifecycle controls | 13 | 0 | 0 | 23.591 | `07-live-affected-dom` |
| Admin with a separate startup window | 295 | 2 | 2 | 171.900 | `08-fixed-admin` |
| Live controls without a startup window | 28 | 0 | 0 | 57.786 | `09-live-no-startup-window` |
| Final Admin without a startup window | 297 | 0 | 2 | 79.355 | `10-final-admin` |

The baseline comparator reproduced the Evidence refused-watch deadline. Both
comparators passed all nine Strategies cases and both Workbench cases from the
landing failures. The first patched full run passed all 11 landing cases. It hit a release
deadline on `Default/Affiliation Database` in the management recovery fixture
and a `Network.setCookie` DevTools deadline in Evidence. C: free space fell
14.3 GB during that run. Later host counters showed Rust compiler writes and
a C: disk queue of 12. The next revision launched without a startup window so
DevTools created the only fixture page. Both cases passed in the 28-test
focused run and the final Admin batch. The final batch sampled 40 times
without detecting another browser-test process, verified all 24 named jobs
empty, and had zero remaining profiles.
The negative delete-pending control is in `05-pending-delete-before-fix`.
The normal lease sweep reclaimed that control's profile. The final harness
SHA-256 is `87d1f417e88f369bd2748b6a5eb2eef1b5c6e82eb02f248503fab342024100e8`.
The exact commands, timings, TAP and process evidence are private receipts in
`wb-edge-deadlines/temp/admin-edge-landing-followup/`.

The checked Windows user, default owner and interactive Explorer matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
AIRK MCP was unavailable. The runs used Node 24.21.0, private temp roots and a
1 GiB C: reservation with free-space floors of 150 GiB on C: and 200 GiB on D:.

## 7 December 2026 · Section 6A Stop and process receipts

On `fix/agent-turns-gate` from `88b73ac99`, the Workbench host sends a bounded
Claude SDK interrupt when the owner stops after the prompt fence and before
acknowledgment. In 1.8.220 the sampled Stop preceded the fence. In 1.8.221 the
SDK startup route added in `309a38972` left the turn fenced with a vendor
session and no prompt acknowledgment at Stop. The process drained and the
trail recorded exit code 1, while the turn correctly reported the missing
acknowledgment under the old path. The new path requires a matching successful
interrupt reply for typed cancellation and tracks process settlement
separately. `c03e241d5` changed the Claude child case, `3e6e228b8` changed the
I4 fixture init, and `9182f6405` reformatted the environment predicate.
[Claude SDK interrupt implementation](https://github.com/anthropics/claude-agent-sdk-python/blob/main/src/claude_agent_sdk/_internal/query.py)

The six affected process receipts across Copilot, Codex and Antigravity each
showed one selected executable directly below the console's temporary owner.
The observer had counted two or three same-image processes by including vendor
descendants. The corrected observer looks for the selected executable's path
directly below the console's `owner-stdio` child. It checks surviving processes
throughout the selected adapter tree. Copilot's read-only stream contained
“Editing is unavailable in this environment.” The fixture tree stayed
unchanged. The runner now recognizes that refusal in its streamed chunks.

The standalone Antigravity edit receipt at 14:46:52 UTC showed the correct
index and session during the turn, then omitted `recording_address` in the
settled native read. The runner skipped Trail because the final address was
absent. The full-suite edit retained its address after settlement. The
retained receipts cannot distinguish a recorder lookup failure from a
read-time scope or policy refusal. The runner now distinguishes omission from
an index mismatch and still requires the settled address. The installed
Antigravity omission remains open for a fresh read-time trace. The approved
edit-recording gap still applies where it is the sole finding.

Windows execution used the account and default owner `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`, verified against Explorer in
session 1. AIRK MCP was unavailable. Validation used native subprocess
fixtures and retained receipts with zero paid calls. Cargo used Rust 1.100.1,
eight build jobs, incremental compilation enabled and the isolated warm
target `temp/agent-turns-gate/target`. This seat reserved 20 GiB on C: above
the 150 GiB floor and allowed 100 GiB for concurrent writers. C: had
663,742,607,360 bytes free at the first Clippy launch and 641,937,625,088 bytes
at the post-test audit. D: retained more than 1.95 trillion free bytes against
its 200 GiB floor. The post-test audit covered 4,025 entries in the Cargo
target and found the fixture scratch empty. The target remains available for
the next local check after Cargo ownership is transferred.

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Passed. |
| `python -B scripts/dev-check.py -p airkctl --features test-support --offline --skip-fmt` | Passed in 19.237 s. The first run caught an invalid comparison in the new test and exited 101. Timing `cargo-timing-20261207T151351305Z-164005ddee9dbd4c.html`. |
| `cargo nextest run --profile ci -p airkctl --locked --offline --timings --build-jobs 8 --features test-support` | 457 passed, 20 skipped across 10 binaries. Nextest 0.9.148 run `9a694442-0514-4fa1-b317-bfaef3259b36` took 82.953 s after a 92 s build, 181.585 s end to end. Timing `cargo-timing-20261207T151528574Z-164005ddee9dbd4c.html`. |
| `python -B -m unittest discover -s scripts/integrated-suite -p 'test_agent_turn*.py' -v` | 19 passed using the gate's owner-verified Python environment. |
| `pwsh -NoProfile -File scripts/check-repo.ps1` and `git diff --check` | Passed. |

Local logs are under `temp/agent-turns-gate/`; Cargo timing reports are under
its target's `cargo-timings/`. Copilot review and installed qualification of
the Claude Stop change remain pending.

### Claude Stop review follow-up

Copilot review of `966ed8f9e` identified a completed child turn that retained
its interrupt deadline. The new regression delivered the completed result and
then the matching interrupt success to the turn handler. Before the fix, the
second frame changed `completed` to `cancelled`. The host now keeps the first
terminal outcome. If the result arrives first, Workbench records that the
interrupt is moot in the owner event stream and drains the child job. If the
interrupt success arrives first, later vendor frames leave cancellation intact.

Windows validation reused the checked account and target above with eight
build jobs and incremental compilation enabled. The 10 GiB reservation on C:
left its 150 GiB floor and a 100 GiB allowance for concurrent writers. C: had
614,657,929,216 free bytes at baseline launch, 611,927,851,008 at the follow-up
preflight and 610,589,609,984 after the audit. D: held 1,952,434,774,016 free
bytes after validation. The owner audit covered 4,028 target entries and found
fixture scratch empty. No Cargo processes remained on this target.

- `cargo nextest run --profile ci -p airkctl --locked --offline --timings --build-jobs 8 --features test-support -E 'test(=workbench::host::tests::claude_stop_keeps_the_first_terminal_outcome_in_either_frame_order)'` reproduced the incorrect cancellation on the prior host code. One failed and 477 skipped. Nextest run `51fc00aa-741b-4baa-9b6e-27982bb93963`, 21.135 s end to end.
- `cargo fmt --all -- --check` and `python -B scripts/dev-check.py -p airkctl --features test-support --offline --skip-fmt` passed. Clippy took 9.906 s end to end.
- `cargo nextest run --profile ci -p airkctl --locked --offline --timings --build-jobs 8 --features test-support -E 'test(workbench::) | binary(workbench_lifecycle_cases) | binary(workbench_children_cases)'` passed 202 tests, including both arrival orders, with 276 skipped. Nextest run `b3979798-8389-4204-beff-49216674e016`, 21.556 s of tests and 41.298 s end to end.
- `pwsh -NoProfile -File scripts/check-repo.ps1` and `git diff --check` passed.

The logs are under `temp/agent-turns-gate/interrupt-order-*.log` and the Cargo
timings are retained in the same target. Validation used local fixtures with
zero paid calls. Installed Claude qualification remains pending.

#### 7 December 2026 — Continuous preview process observation

Copilot review `ctx_972e1dcd71bd` found that 6.5 could miss a process
that appeared and exited between the two snapshots. The probe now waits 25 ms
between Windows process-table reads and retains distinct descendants of the
native service through all four role previews. The Windows regression starts
a real child after the first snapshot and closes it after the observer sees it.
The before and after receipts have zero matching children, and the during
receipt identifies the child that causes the assertion to fail.

The final browser runner selection passed 13 with zero skips, including the
real Edge selector fixture. The retained I4 client and service binaries
matched their earlier hashes. The first I4 selection kept 177 complete
samples and zero agent descendants, then failed cleanup on a transient
Crashpad metrics file lock. The file later opened exclusively and the
fixture had no remaining browser writer. The fixture now uses the shared
bounded Windows profile cleanup after the Edge job drains.

Nextest `3b6d4a6a-ec9b-41a1-9c11-db857e57de1f` passed the live isolated I4
browser fixture with 103 filtered in 24.547 s including the warm build. It
recorded 83 complete samples, one `conhost.exe` descendant and zero agents.
The successful Edge profile was removed. The exact commands, elapsed times,
binary hashes and receipts are under `temp/browser-gate-fix/`. The warm
target used four jobs and incremental compilation. C: had 611,479,547,904
bytes free at launch with a 3 GiB reservation plus 30 GiB of concurrency
headroom. D: had 1,952,434,774,016 bytes free. The verified human SID and
owner matched the earlier run. The installed four-role preview remains a
gate check.

## 7 December 2026 · Verify the upgrade catalog contract on both releases

Copilot review `ctx_b286193f8848` of `e57a7c0ef` found that R1 let
a consistent but incorrect baseline policy contract through. Section 10
now passes both release versions to `compare-reads.py`. Every catalog page
must advertise its release's contract before the comparison normalizes
that field. The campaign builds advertise 4 from 1.8.213 through 1.8.220
and 1 from 1.8.221 under decision 85. The remaining capabilities and the
complete paged catalog stay subject to the comparison.

`python -B -m unittest -v scripts.tests.test_compare_reads` passed all 12
tests, including the refusal of a 1.8.220 baseline that advertises 3 on
every page. The `upgrade-library` command passed on the retained section 10
catalog pairs from `wb-gate-ready` run `20261206T224026.2543766Z`
(1.8.219 → 1.8.220) and `wb-gate-1821` run `20261207T132718.3297453Z`
(1.8.220 → 1.8.221). The section 10 `-WhatIf` preview passed both version
arguments to `10-same-library`. The comparison used those receipts and
did not invoke the installed service. The fixture directory for the Python
tests was empty at teardown.

## 7 December 2026 · Use the native class spelling in editor case 13.11

The Records parity step now passes `--class review-note` to
`airk records list`. The `RecordReadClass` value enum on
`prep/record-browse-r2` at `6bc9d2dd4` owns the spelling. The local debug
client confirmed it with `records list --help`. The editor request still
uses the wire class `review_note`.

Windows shell, token owner and interactive Explorer matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
AIRK MCP tools were unavailable. Node 24.15.0 ran
`node --test scripts/integrated-suite/extension-suite.test.cjs` once.
All 10 tests passed. The installed 13.11 journey awaits a candidate with
decision 82 Records browsing.

### 7 December 2026 — Linux and macOS release rehearsal

The isolated rehearsal uses source `88b73ac990a9d322e4c71cbbf6c1f8ef2be18e65`,
tree `c2efc6de634982632e5a5965476388e93d6b002f`, on
`prep/build-rehearsal`. Native, Admin, extension and lockfile versions agree at
1.8.219. The CPU route on this source still packages the old gte FP16 slot and
the separate pinned MiniLM FP16 weights. Repeat packaging from the final 1.9.0
source after decision 86 lands.

**Linux x64 under WSL.** Windows effective account, default owner and active
desktop were `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. The Windows guard accepted the
Ubuntu VHD and the swap parent. The human-owned VHD was 145,469,997,056 bytes
at `C:\Users\tdotn\AppData\Local\Packages\CanonicalGroupLimited.Ubuntu_79rhkp1fndgsc\LocalState\ext4.vhdx`.
The configured 16 GB swap uses WSL's default
`C:\Users\tdotn\AppData\Local\Temp\swap.vhdx`. The swap file was absent at the
probe. C: and D: had 698,712,981,504 and 1,952,448,114,688 free bytes at launch.
The Windows capacity reservation was 36 GiB of work and 16 GiB of swap on C:,
with floors of 150 GiB on C: and 200 GiB on D:. The explicit Ubuntu launch
`wsl.exe --distribution Ubuntu --user tyler --exec /usr/bin/id` exited 0 and
returned UID 1000. The guest had 909,833,572,352 available bytes when the first
source batch started.

The sealed Admin inventory and both model-input checks passed. The official
static-runtime verifier rejected the retained CPU ORT receipt because
`/usr/bin/python3.12` now hashes to
`6aadb2fdb67d93edade833a074619e6be6b060d25ef47b0cebb6f0aa952bd410`.
The prior receipt pins
`e50d468e8b0adfb05733f5b87b3cff34829c4a8c1aea50c865aa8bdfe4bb150f`.
A fresh CPU ORT build uses the checked source archive and dependency mirror,
CMake 3.31.6 and Ninja 1.12.1 matched to their retained tool hashes, and the
provisioned GCC 13.3 sysroot. The Git clone, npm and Cargo caches, temp,
staging, targets and outputs are private to
`/home/tyler/airk-builds/wb-rehearsal-88b73ac99`. Cargo is Rust 1.100.1,
offline, incremental off and capped at eight jobs, with the runtime
builder's timing reports enabled. Local receipts are under that lane's
`evidence/`. [Linux build and packaging runbook](linux-cuda-release-runbook.md)

The fresh ORT provision completed in 14m 10.774s. Its aggregate archive
SHA-256 is `81d96f581fbdb5c5ab64895348f37fe871e94d37ed3cb60d1be6a914db9a1458`.
`build-service-runtime.py --profile release` staged and checked the pair in
19m 40.754s. Cargo took 12m 41s for `airk-cli --bin airksvc --features local-inference`
and 5m 15s for `airkctl --bin airk`, both with
`--no-default-features --locked --release --timings`. The private target was
`/home/tyler/airk-builds/wb-rehearsal-88b73ac99/target`. Timing files
`cargo-timing-20261207T150824957Z-e4619116bf357b71.html` and
`cargo-timing-20261207T152153568Z-e4619116bf357b71.html` are retained.

| Linux artifact | Bytes | SHA-256 |
| --- | ---: | --- |
| `airk-1.8.219-x86_64-unknown-linux-gnu-installer.tar.gz` | 495,006,804 | `8d77fd9ab3332c408626a31b3f0e5cde4ebc02b734c1aa32cccb5808c57e87d8` |
| `airk-1.8.219-x86_64-unknown-linux-gnu-portable.tar.gz` | 497,340,049 | `9b8e360ab49c1fafae63f52a32919b394bc5723dd19be9744f85d5791ce25467` |

The native ZIP packaged and verified in 41.190s, the installer in 68.849s,
and the portable archive in 65.087s. The exact-source universal VSIX has
SHA-256 `66008f03d65c2c04c29a615bf30af0eed3587b01a97551d1950c1f88a6b7b9d2`.
The installer and portable tarballs passed their checksum rosters. The
extracted installer, portable, and portable-derived installer layouts returned
the same CPU logit as the Linux witness, 3.27062726020813. The archive rosters
carried no CUDA provider files, and ELF linkage had no dynamic ORT or CUDA
library dependency. The rehearsal covered the model gate and archive layouts.
Installed I4 acceptance remains separate.


The Linux packaging commands ran from the isolated checkout with `$lane`
set to the Linux rehearsal directory above.

```sh
/usr/bin/python3.12 -B scripts/package-native.py --target x86_64-unknown-linux-gnu \
  --runtime-dir "$lane/runtime" --output "$lane/src/artifacts/rehearsal-native"
/usr/bin/python3.12 -B scripts/package-standalone-linux.py \
  --native-dir "$lane/src/artifacts/rehearsal-native/publish" --output "$lane/src/artifacts/rehearsal-installer"
/usr/bin/python3.12 -B scripts/package-portable.py \
  --native-dir "$lane/src/artifacts/rehearsal-native/publish" --vsix-dir "$lane/src/artifacts/rehearsal-vsix/publish" \
  --channel stable --output "$lane/src/artifacts/rehearsal-portable"
```

The `test_ci_plan`, `test_model_build_inputs`, `test_package_standalone_linux`
and `test_package_portable` modules passed 55 cases and
skipped the Windows junction case. The container-input and compiled extension
package modules passed all 46 cases. The initial contract selection needed
the generated `artifacts/` parent before the fixture directories could be
created. The passing run supplied that parent without changing tests.

After the lane's writers exited, cleanup authenticated the model originals,
retained the package outputs and receipts, and reclaimed 12,635,201,536
allocated bytes in the guest. The WSL target is absent. The VHD was still
145,469,997,056 host bytes at the last sampled file-size check. Post-cleanup
free space was 611,347,726,336 bytes on C: and 1,952,434,774,016 on D:.
The receipts and outputs remain under the lane in `evidence/` and in the
publish directories of `src/artifacts/rehearsal-{installer,portable,native,vsix}/`.

**macOS arm64.** The historical SSH endpoints failed before login. The
documented current route worked with the existing strict Ed25519 host-key
alias. In the worker's session, the SSH and console user matched
`tylerjensen`, UID 501, on macOS 26.5.1 (25F80), Apple Silicon and SDK 26.5.
The source bundle SHA-256 was
`01c8d6b5400e0dac310574afa5d63188647c02b444084788b1709d4889f3511d`.
The shipped VSIX matched the Linux receipt. [macOS build runbook](../macos-build.md#19-mac-neo-readiness-build)

The sealed Admin assets, MiniLM inputs and Workbench graph pins passed. CPU
ORT used the retained `arbiter-final-20261116-r1` arm64 environment
SHA-256 `e811e5facb90d2f919dd18ae78326ca05e1497e59e004c562a6e36616897d9fa`.
The 13.3 deployment target build used Rust 1.100.1, Node 24.15.0 and Python
3.13.18. The private Darwin temporary lane was
`airk-wb-rehearsal-88b73ac99` with target `cargo/`, offline Cargo, two jobs
and incremental off. The runtime builder ran the same two release Cargo
selections as Linux and passed in 20m 24.759s. Cargo took 16m 08s for
`airksvc` and 3m 49s for `airk`. The retained timing files are
`cargo-timing-20261207T153456114Z-c76cc2a8169a3dcf.html` and
`cargo-timing-20261207T155104907Z-c76cc2a8169a3dcf.html`.

| macOS artifact | Bytes | SHA-256 |
| --- | ---: | --- |
| `airk-1.8.219-aarch64-apple-darwin-UNSIGNED-installer.dmg` | 503,678,253 | `78f38fcd28fbbdfd7baf74bf9fec12801455fb71601ebb6ad857095585604932` |
| `airk-1.8.219-aarch64-apple-darwin.zip` | 491,946,327 | `715aab0e27a6c78c1d7f18d3cfd5952465b2697804a6a584d7938b348cfd1275` |
| `airk-1.8.219-aarch64-apple-darwin-UNSIGNED-portable.zip` | 494,364,615 | `e3fb7b0a7f846dea31762ffea486b14ee9ea3048dcf27039bf7ac171308b8805` |

The native ZIP verified in 28.349s. The unsigned DMG packaged, mounted and
verified its payload in 39.371s. The unsigned portable ZIP with the exact
universal VSIX verified in 25.087s. Both layout checks in the portable
verification command matched the macOS CPU reference logit,
3.306544065475464. The service had no dynamic ORT or Core ML dependency.
The app had its development ad hoc seal. Developer ID signing,
notarization and installed acceptance remain separate. [macOS known issue](known-issues.md)

The Mac packaging commands ran from the matching checkout with `$lane` set
to the Mac rehearsal directory and `$python` set to its pinned Python.

```sh
"$python" -B scripts/package-native.py --target aarch64-apple-darwin \
  --runtime-dir "$lane/runtime" --output "$lane/src/artifacts/rehearsal-native"
"$python" -B scripts/workbench-scoring/gte-mac/package-unsigned.py dmg --target aarch64-apple-darwin \
  --runtime-dir "$lane/runtime" --native-dir "$lane/src/artifacts/rehearsal-native/publish" \
  --output "$lane/src/artifacts/rehearsal-dmg"
"$python" -B scripts/workbench-scoring/gte-mac/package-unsigned.py portable --target aarch64-apple-darwin \
  --runtime-dir "$lane/runtime" --native-dir "$lane/src/artifacts/rehearsal-native/publish" \
  --vsix-dir "$lane/transfer/vsix" --channel stable --output "$lane/src/artifacts/rehearsal-portable"
```

The pinned Rust toolchain's `rust-objcopy` emitted a nonfatal debug-strip
warning for both shipping executables. Its `@loader_path/../lib` rpath
misses `libLLVM.dylib` at the toolchain's top-level `lib/`.
`rust-objcopy --version` succeeded with a process-local
`DYLD_FALLBACK_LIBRARY_PATH` pointing to that directory. Both packaged
arm64 Mach-Os had no DWARF segment in the load-command inspection.

The Neo reserved 24 GiB above a 32 GiB floor on the APFS Data volume. It had
120,718,999,552 free bytes at admission and 110,141,030,400 immediately
before cleanup. After the writers exited, `cargo clean --target-dir` removed
5,120 target files and the checked cleanup reclaimed 9,673,707,520 allocated
bytes overall. The native temporary lane is absent and the APFS volume
had 117,764,993,024 bytes free after cleanup. The packages and receipts are
in `~/airk-builds/wb-rehearsal-88b73ac99/src/artifacts/rehearsal-*/` and
`~/airk-builds/wb-rehearsal-88b73ac99/evidence/`. The Windows transfer copy
was also removed after the Neo verified it.

**Hosted CI and release inputs.** Authenticated GitHub reads found zero
repository variables, zero organization variables, and no asset matching
the model-input bundle across 26 releases and 510 assets. The candidate
produced by `scripts/model-build-inputs.py bundle` is
`airk-model-build-inputs.zip`, 45,947,927 bytes, SHA-256
`4bb52f69035f59879f355d6fa6cda953fdc79860022c4b72df645cb6071d6b7e`.
It contains `LICENSE`, `model.onnx` and `tokenizer.json` under
`minilm-l6-v2-fp16-v1/`, the one profile in this source's catalog. The
archive name is a local choice. The CI guide still describes the earlier
two-profile roster. After an authorized upload to a release
under `iokaio/airk`, the numeric value for
`AIRK_MODEL_BUILD_INPUT_ASSET_ID` is the uploaded asset's API
`id` from the release's assets list. No matching ID exists in the observed
inventory. Manual runs can supply the same ID as `model_inputs_asset_id`.
[Bundle and acquisition owner](../../scripts/model-build-inputs.py)

With both inputs empty, acquisition exits before a download with
`Authenticated official build-input asset ID is required`. This blocks fresh
native CI rows, the container model layer and extended qualification before
runtime compilation. A native row that successfully restores an authenticated
candidate skips acquisition. CI jobs that never acquire model bytes can
proceed. [CI](../../.github/workflows/ci.yml) · [Extended qualification](../../.github/workflows/qualification.yml)

| Other release input | Evidence at this source |
| --- | --- |
| Standalone hosted macOS signing's MiniLM input | The workflow still invokes `provision-local-model.py --download`. The catalog's URLs are null and a fresh destination reproduces `Missing model.onnx; assets require explicit authenticated local inputs`. [Workflow](../../.github/workflows/macos-signing.yml) |
| Hosted macOS graph input before decision 86 | The builder stages the macOS FP16 slot even when static ORT is CPU-only. The cold-cache derivation requires `AIRK_GTE_COREML_PYTHON` with ONNX and NumPy. The hosted workflows supply neither this interpreter nor a pinned derived graph. The derivation refusal was reproduced locally. [Package owner](../../scripts/package-workbench-model.py) |
| 1.9.0 release media | The four required PNGs absent from `site/screenshots/` are `airk-admin-web.png`, `airk-workbench-web.png`, `airk-workbench-vscode.png` and `airk-workbench-console.png`. The release assembler's 1.9.0 screenshot preflight refused the missing Admin image. [Publication contract](../../scripts/publication-contract.py) |
| Hosted candidate for release | GitHub reported zero Actions runs for this exact SHA. Releases consume a successful candidate and the matching universal VSIX. Release authority accepts main or the explicitly qualified legacy `feat/advanced-split` campaign. A direct release dispatch on the Workbench or rehearsal branch cannot satisfy it. [Candidate owner](../../scripts/ci-candidates.py) · [Source authority](../../scripts/release-authority.py) |

The Azure signing and Marketplace identifiers exist at environment scope.
The four Apple secret names exist in `macos-signing`. Those reads establish
presence of the names. The scan covered 84 distinct literal repository paths
across the workflows and their local action. The sole missing path is a CI
comment documenting the removal of `packages/vscode/src/test/nativeSmoke.test.ts`.
No executable reference in that scan points to a removed script. The
workflow's SHA-pinned actionlint passed locally across all nine workflows.
The worker self-reviewed the record. No GitHub writes or workflow runs were made.

### 7 December 2026 — Authenticated MiniLM inputs for hosted macOS signing

The manual Signed macOS candidates workflow now resolves
`model_inputs_asset_id` before `AIRK_MODEL_BUILD_INPUT_ASSET_ID`. The
model step acquires the catalog-verified asset with the job's contents-read
GitHub token, then provisions `target/local-vector-model` from the same
destination. The hosted job still requires an official uploaded asset ID.
[Signing workflow](../../.github/workflows/macos-signing.yml)

Windows validation ran as `TYAI\tdotn`, with the desktop, effective user
and default owner matching SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
The workflow regression failed before the correction. The combined
`python -B -m unittest scripts.tests.test_model_build_inputs scripts.tests.test_ci_macos_signing`
selection passed all 23 tests. Under WSL Ubuntu UID 1000, the CI-pinned
actionlint 1.7.12 archive matched the workflow's SHA-256 and
`actionlint -shellcheck= -pyflakes= .github/workflows/*.yml` passed all nine
workflows. The worker self-reviewed the change. No hosted workflow ran.

## 7 December 2026 · Repository agent rules for 1.9

The user decided to keep standing rules in `AGENTS.md` and remove the root `CLAUDE.md`. The two files were byte-identical before deletion (SHA-256 `00f373e72dcbe5981e86febde50f35fdfe6b45ab6a9ea9e42bf06488dc44e252`). The topic branch `chore/remove-claude-md` starts at `261f9d7d1899050949c072aa897dab39f97390b0` in the Orca dispatch worktree. [Decision 87](decisions.md)

The checked Windows shell verified the user, default owner and interactive Explorer as `TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP was unavailable. The CI quick-check job continues to call `scripts/check-repo.ps1`. That script owns the root-file policy, and the archive check still verifies its pinned `AGENTS.md` and local links. The tracked Orca seat setup guide and workflow files contain no references to the repository's former rules file.

Project-file references retained:

- `README.md`, `docs/agent-integration.md`, `docs/releases/release-1.5.12.md`, and `docs/reviews/agent-integration-before-http-2026-11-07.md` describe Management → Agents opening a file in the selected project.
- `packages/vscode/src/explorerContracts.ts` maps Claude Code to the user's instruction file. `packages/vscode/src/test/agentInstructions.test.ts` checks the file-open fallback with a project directory fixture. `packages/vscode/src/explorerHelp/agent-instructions.md` documents that action and provides its search alias. `packages/ui/generated/help-manifest.json` and `crates/airk-cli/admin-assets/app.bb7da90d.js` carry the generated Help content.
- `crates/airk-ingest/src/instruction_documents.rs` recognizes and extracts project instructions and tests that behavior. `crates/airk-ingest/src/priority.rs` prioritizes the file for ingest. `crates/airk-kernel/src/current/search/v2.rs` makes it a search-priority file and tests its weight. `crates/airk-kernel/tests/integration/instruction_documents_v2.rs` tests rescanning after a rename in a project fixture. `crates/airk-mcp/src/scope_instructions.rs` tells users that copying a scoped suggestion leaves their instruction file alone. `docs/formats.md` and the dated adapter and architecture records under `docs/history/` describe those extracted instruction facts.
- `docs/Workbench-v2/agent-permissions-skills-review.md` and `docs/Workbench-v2/claude-subagent-connections.md` describe user or project settings and instruction discovery. `docs/recommendations.md`, `docs/history/agent-tool-alignment.md`, `docs/research/plan-v190.md`, and `docs/research/new-issues.md` refer to proposed or shipped handling of users' files.
- The examples in `docs/explorer/guidance-plan.md` describe a deferred feature for users' instruction files. The Arbiter tools in `scripts/arbiter-answer-eval/{arbiter_loop_prototype,topical_index,judge,run_session}.py` recognize project guidance across repositories or describe rules isolated from study sessions. Dated receipts and study transcripts retain the filenames they recorded.

Validation in the checkout on Windows:

- `pwsh -NoProfile -File scripts/check-repo.ps1` passed for 5,187 public files in 62.378 s and included the new root-file policy and Markdown links.
- `python -B scripts/dev/boundary_check.py` passed in 32.253 s with stale mount and reduced-cycle warnings.
- `python -B scripts/dev/d6_archive_docs.py --check` checked the archive and local links with zero problems in 47.760 s.
- `python -B -m unittest -v scripts.tests.test_check_repo scripts.tests.test_d6_archive_docs scripts.tests.test_boundary_check scripts.tests.test_simplify_metrics` passed all 38 selected tests in 26.966 s. The owned temporary fixture parent was empty at cleanup.
- The local commit is gated on `git diff --cached --check`. The next action is Copilot review of the signed-off commit.

## 7 December 2026 · Gate harness rebase after the VS Code and browser fixes

`fix/gate-harness-r2` replays all three harness commits onto
`5ea2ed88c394e21e1439a7a665e46022004e8dac`. Case 13.1 uses the editor's
per-case fixture name and always runs the checked fixture setup. It verifies
set deletion and index retirement before releasing the fixture directory.
The two Records slots in 13.11 and 13.12 use that same setup and cleanup
contract and retain their separate paths. The browser imports retain both
preview process observation and Records fixtures. Comparator usage lists
both `workbench-search` and the two-version `upgrade-library`.

The Windows shell, token owner and interactive Explorer matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
AIRK MCP tools were unavailable. The Node 24.15.0 browser and extension
suites passed all 26 cases with the private Edge fixture enabled, in
4.621 s. The profile was removed after Edge exited. The pinned console
Python passed 22 section 6A tests and 14 comparator tests. PowerShell
parsed five wrappers and previewed integrated sections 2, 4, 8 and 10,
browser cases 5.2, 5.3, 6.4 and 6.9–6.11, editor cases 13.1, 13.5,
13.7 and 13.9–13.12, all eight section 6A selectors, and Keep Data
sections 9 and 15. All 32 Keep Data harness checks passed. Logs are in
`temp/gate-harness-r2/`. The installed gate remains separate from these
checks.
## 7 December 2026 · CPU-only INT8 scoring (decision 86)

**What changed.** The user decided that 1.9 scoring runs on CPU with the INT8 gte graph on every platform ([decision 86](decisions.md)). Branch `prep/cpu-only-scoring` from `88b73ac99`, not pushed:

| Commit | Content |
| --- | --- |
| `299979f1f` | Removal only: the FP16 graph, the CUDA and Core ML scoring routes, the `gte-cuda` and `gpu-coreml` features, `workbench.scoring.gpu`, the status `fallback_reason` and its enum, `active_route.detail`, nine GPU-only read refusal values, the macOS catalog and Core ML graph rewrite, the Core ML variant of the static ORT provisioner, and the GPU Help topics. 68 files, 4,828 lines deleted. |
| `0d2d15e3d` | Items 1 and 3: a pair over 512 tokens is scored on its leading passage tokens, the query on its first 256; eight pairs in rank order; the scored prefix is kept at the deadline; the disclosures on every surface. |
| `8138e9dd2` | Item 4: the thread policy, the `--verify-workbench-scoring-threads` diagnostic, `measure-threads.ps1` and the private-service long-passage test. |
| This commit | Decision 86, the scoring contract, the I2 and I3 change notes, known issues, the release text, the removed-test record and this entry. |

`gpu-cuda`, the protected loader and the MiniLM embedding GPU settings stay as code (coordinator contract decision). The release builder stages CUDA providers only when `--cuda-environment` is given, so the 1.9 build ships none. `package-workbench-model.py` stages only `model_int8.onnx` and no longer derives a Core ML graph, so packaging needs no Python ONNX. The [removed tests](native-test-removals.md#decision-86--gpu-scoring-routes-removed-7-december-2026) are recorded with their reasons.

**Callers traced.** Neither caller shortens text before scoring. Search passes each hit's whole text, and Screen context passes each eligible item's whole original text with the whole prompt as the query. Before this change one long pair returned the whole request in ordinary order with `budget`.

**Finding reported, not changed.** Admin's Resources page and the VS Code Management view still show "Service-wide GPU use" and "Embedding GPU use" and offer "Allow this service to use an eligible GPU?". These are the MiniLM embedding settings and behave as in 1.8.220. The wording is conditional, but a build without `gpu-cuda` can never use a GPU and the surface does not say so.

**Thread measurements.** The tables are in the [scoring contract](scoring-contract.md#cpu-only-scoring-in-19-decision-86). Windows used the `release-local` `airksvc` on the Threadripper PRO 5975WX; the reports and the load observed before each run are in the worktree's ignored `temp/cpu-only/threads-r3/`. The other builders were paused for the window. The mean load in the 60 seconds before each run was 8.4, 6.4 and 5.7 percent with no build running; the first quiet check required every one-second sample below 10 percent and was changed to the 60-second mean after single samples spiked with nothing running. Eight 512-token pairs: 2,031 ms with the earlier single four-thread session, 1,239 ms with two sessions of four threads; limited to 4 cores, 1,867 ms with two sessions of two threads against 2,046 ms. Every policy matched the INT8 witness exactly.

**Real service run.** `isolated_i4_scores_long_passages_and_keeps_the_prefix_at_the_time_limit` started a private debug service with the real model and sent eight munarium files (first 8,000 bytes each, `AIRK_TEST_SCORING_CORPUS=D:\code\Github\munarium`) as Screen context candidates. Both requests scored 8 of 8, each on a shortened passage of 501 or 503 tokens, in 1,482 and 1,452 ms. Limited to two logical processors, the same run returned a scored prefix of 1 of 8 in 2,050 and 2,130 ms, just after the 2 s limit. The installed AIRK was not touched. This is a debug service in a test fixture, not an installed release build.

**Windows checks**, at `8138e9dd2` plus this commit's documents and one test literal, as `TYAI\tdotn` (SID `S-1-5-21-3678370870-3858642417-826968105-1002`), Rust 1.100.1, the worktree's `target/`, the lander's static ORT environment and MiniLM inputs, `--locked`, `CARGO_INCREMENTAL=1`, 16 jobs. Logs are in `temp/cpu-only/final/`.

| Check | Result |
| --- | --- |
| `cargo fmt --all --check` | Passed |
| Warnings-denied workspace Clippy, default features | Passed, 13.6 s |
| The same with `airk-cli/gpu-cuda,airk-retrieval/test-support` | Passed, 60 s |
| The same with `local-inference`, `gte-model-tests` and `test-i4-fixture` | Passed, 66.5 s |
| Nextest `ci`, `--all-features --features airk-retrieval/test-support --ignore-default-filter`, `airk-cli`, `airk-mcp`, `airk-service` | 2,023 run, 19 skipped. 2,012 passed in the full run (1,003 s). The other 11 stopped at setup asking for `AIRK_TEST_I4_AIRKCTL` or a Python with pywin32; with those set, all 11 passed (83 s). An earlier run without `AIRK_ISOLATED_FIXTURE_CLIENT` and the scratch `TEMP` failed 162 cases at setup and is an environment error, not a result. |
| Nextest `ci`, `airk-core`, `airkctl`, `airk-retrieval`, `airk-endpoint`, `airk-https`, `airk-frontend` with `gte-model-tests` | 1,339 passed, 25 skipped |
| Admin, shared UI, Help and VS Code suites (Node 24.15.0) | Admin 297 passed, 2 skipped. Shared UI 253 passed, 1 skipped. Help 22 passed. VS Code 1,128 passed, 2 skipped. |
| Drift: I2, I3, packet and reads types, I3 fixtures, Admin assets, Help mappings | All passed |
| Decision 50 packaging modules | 248 passed, 18 skipped |
| `test_container_inputs` | 10 passed |
| `scripts/check-repo.ps1` | Passed, 5,178 public files |
| `git diff --check 88b73ac99` | Passed after removing one trailing blank line |
| `scripts/dev/boundary_check.py` | Failed with 13 findings. The same 13 are reported on `88b73ac99`, so none comes from this branch. |

**Mac Neo**, `~/airk-builds/cpu-only-20261207`, at `8138e9dd2`. The SSH UID and the console UID were both 501 (`tylerjensen`), macOS 26.5.1. Source arrived as a Git bundle. The target was removed after the batch; 114.5 GB were free afterwards. Evidence is in that folder's `evidence/`.

| Check | Result |
| --- | --- |
| Warnings-denied Clippy with `local-inference`, `gte-model-tests`, `test-support` | Failed on one lint: an unused `map` import in `crates/airk-store/src/service/collection/tests.rs`, whose uses are compiled only on Windows and Linux. This branch does not touch that file. The scoring crates were checked without findings. |
| `cargo test` scoring tests, `airk-retrieval` and `airk-service` with `gte-model-tests` | 20 passed, including the Darwin arm64 INT8 witness |
| `airkctl` scoring tests | 4 passed |
| `airk-core` `workbench_scoring_status` | 3 passed, 1 failed: the new wire case used catalog revision 0, which is invalid. Corrected in this commit and passing on Windows; not rerun on the Neo. |
| `airksvc --verify-workbench-scoring-runtime --timing` from a scratch app layout | Passed; 10 of 10 groups in FP32 order |
| `airksvc --verify-workbench-scoring-threads` | Seven policies, each matching the witness exactly. Timings are in the scoring contract. |

**Evidence limits.** No installer was built, so the size estimate of about 187 MiB is still unconfirmed. Thread timings come from one x64 workstation, with affinity masks standing in for smaller machines, and from the Neo. No VNNI laptop was measured. Linux was not built. The installed service was not exercised.

**Disk.** C: had 702.6 GB free at the start and 544.3 GB after the checks; the worktree's Cargo target holds the difference. D: was unchanged. Both stayed above their floors.

## 7 December 2026 · Decision 86 follow-up: no GPU options, scoring memory charge, rebase

**Rebase.** `prep/cpu-only-scoring` was rebased onto `b80c2b3bb`. Four files conflicted: the two scoring module roots, where the base had moved the gte catalog constant into the service runtime, and the decisions and ledger documents. Decision 86 keeps its number, before decision 87. Generated files were regenerated from their owners, not merged. The commits are now `0a3ce8414`, `a6d6958f5`, `5c908fc00` and `042d17c69`, followed by the ones below.

| Commit | Content |
| --- | --- |
| `d77486f14` | The `airk-store` collection tests qualify their one use of the plain map, which was an unused import on macOS. |
| `4bfa5ee1d` | Copilot review finding (high): scoring sessions are charged to the service resource reservation before they open. |
| `7b47ebaf2` | Decision 86, point 7: every GPU option is removed. Also the FP16 line the Windows installer script still carried, and the CPU-only wording in the README, Marketplace README, Help, explorer help, release notes, announcement and PR description (review finding, medium). |
| `531e6ebdc` and the format commit after it | The `airkctl` feedback tests gate two imports that only a Windows helper uses. The first lint had hidden this one on macOS. |

**No GPU options (point 7).** The resource configuration lost `allow_gpu`, `gpu_opt_in` and `allow_embedding_gpu`. The `GpuOptIn` and `SetGpuAllowed` types, the `set_gpu_allowed` control method and the `service.allow_gpu` Admin operation are gone, with the Admin and VS Code rows, buttons and reset notice. Embeddings always run on CPU in 1.9. The CUDA embedding code stays behind the internal `gpu-cuda` feature: warnings-denied Clippy with that feature still passes, so it is compiled and has callers. A build with the feature uses a GPU without a setting; 1.9 does not ship it. The supervisor's `GpuPolicyChange` hook was deleted: its only caller passed none.

A resource configuration file from an earlier build is still read. The three removed keys are dropped on reading and the other settings are kept, so an upgrade does not report a configuration error. This is a tolerant read, not a migration, and the next save writes the current shape.

**Scoring memory (point 8).** Scoring reserves 512 MiB for the first session and 256 MiB for the second through the supervisor's optional reservation, which also checks freshly observed free memory, and holds the charge until the sessions close. A test drives the real accounting with injected free memory on a 16 GiB machine: two sessions at 8 GiB free, one session with all four threads at 800 MiB, and `insufficient_host_memory` at 600 MiB. Both private-service scoring tests pass with the reservation in place.

**Windows checks** on the rebased head, same identity, toolchain and inputs as the entry above, with `TEMP` in the checkout's `-source-scratch` sibling. Logs are in `temp/cpu-only/final/`.

| Check | Result |
| --- | --- |
| `cargo fmt --all --check` | Passed at the final head |
| Warnings-denied Clippy: default; `airk-cli/gpu-cuda,airk-retrieval/test-support`; `local-inference` with `gte-model-tests` and `test-i4-fixture` | All three passed at `531e6ebdc`; the commit after it only reformats one import |
| Nextest `ci`, all features, `airk-cli`, `airk-mcp`, `airk-service` | 2,025 run, 19 skipped, all passed. 1,949 passed in the full run. The other 76, all in `combined_reads`, stopped at setup because the runner had set `TEMP` outside the scratch sibling; that is an environment error. Rerun with the right `TEMP`, 98 of that binary's 100 passed. The last two, `explicit_retirement_allows_fresh_subset_index` (a service lock still held) and `post_p14_default_project_union_preserves_healthy_member_after_source_ancestor_loss` (`window_unknown`, already in known issues), passed when run alone. |
| Nextest `ci`, `airk-core`, `airkctl`, `airk-retrieval`, `airk-endpoint`, `airk-https`, `airk-frontend` | 1,332 passed, 25 skipped |
| Admin, shared UI, Help, VS Code | Admin 291 passed, 2 skipped. Shared UI 255 passed, 1 skipped. Help 22 passed. VS Code 1,127 passed, 2 skipped. |
| Drift: I2, I3, packet and reads types, I3 fixtures, Admin assets, Help mappings | All passed |
| Decision 50 packaging modules; `test_container_inputs` | 248 passed, 18 skipped; 10 passed |
| check-repo; `git diff --check b80c2b3bb HEAD` | Passed |
| `scripts/dev/boundary_check.py`; `scripts/dev/d6_archive_docs.py --check` | Both passed |

The Clippy, Nextest and suite runs used `7b47ebaf2`. The two later commits touch only the imports of one `airkctl` test file; format and the three Clippy runs were repeated after them.

**Mac Neo**, at `7b47ebaf2`, then with the feedback-test fix applied. SSH UID and console UID were both 501. The target was removed after each run; 114.5 GB were free afterwards. Evidence is in `~/airk-builds/cpu-only-20261207/evidence-r2/`.

| Check | Result |
| --- | --- |
| Warnings-denied Clippy with `local-inference`, `gte-model-tests`, `test-support` | Passed with `--keep-going` after the second import fix. Before it, the run stopped on the `airkctl` feedback tests. |
| Scoring tests, `airk-retrieval` and `airk-service` | 21 passed, including the Darwin arm64 INT8 witness and the injected-memory session test |
| `airkctl` scoring tests; `airk-core` wire tests | 4 passed; 4 passed |
| `--verify-workbench-scoring-runtime --timing`; `--verify-workbench-scoring-threads` | Both passed |

**Still open.** No installer was built. The worktree's Cargo target on C: is to be deleted after the branch lands.

## 7 December 2026 · Unknown registry outcomes for CLI watch and configuration

Three CLI fixture failures reported `registry_response_unknown_retry_with_key`
after dispatch. The headless watch case failed at d2a9fe26f. The bundled-model
and extraction-policy cases failed at 65307d7e7.
The service's management actor owns the three-second reply wait. It starts
after queue admission and covers queueing and execution. The actor retains ownership until it settles the operation. A
closed reply channel returns the same code. The batch receipts leave the
exact delay inside the actor unmeasured. The watch receipt shows
the service still answering diagnostics. The saved nonce in the configuration
receipt places the bundled-model failure at submission of the saved mutation.
The extraction-policy case at the same landing head returned the error after
26.514 seconds at a sampled 74 percent CPU. It lacked the saved configuration
nonce line, which places that failure at submission of its saved prerequisite
inspection. That phase currently omits the inspection nonce from the error.
[Management reply wait](../../crates/airk-service/src/service_management.rs)
and [saved request dispatch](../../crates/airk-service/src/service_runtime/journal.rs).

The service contract specifies three seconds for native `Job` observations
and exact-key reconciliation for keyed mutations. The earlier Combined Reads
investigation measured management ticks of 5.16–5.17 seconds under storage
contention. That is enough to exceed the reply wait before a queued mutation
can answer. A replacement deadline would require separate latency evidence.
[Native job status contract](../../crates/airk-service/src/service_runtime/CONTRACT.md#native-job-status)
and [measured management ticks](#load-sensitive-combined-reads-investigation-7-december-2026).

The findings are both product and test defects. The CLI reports refused (exit
1) for an outcome that the I2 contract classifies as unknown (exit 6).
`configure` preserves the original nonce and supports explicit recovery with
`airk service requests --runtime-dir <control> retry <nonce>`. `index watch`
uses unkeyed `ConfigureWatch`. The same scoped `airk index watch status`
can establish current state. There is no exact-operation receipt for watch.
The shared configuration fixture and the headless watch fixture stop at the
first nonzero exit.
[Split contracts, §2.4 and §10](../split/contracts.md) and
[CLI recovery](../service-native-management.md#explicit-recovery).

The proposed change is for `airkctl` to report the existing outcome-unknown
class, retain the native response, and give command-specific recovery
guidance. The configuration fixtures can recover the exact saved nonce and
check the job. If the saved job was the prerequisite inspection, they can
continue with configuration only after that inspection succeeds. The headless
fixture can resolve explicit uncertainty by reading the same scoped watch
state and checking the desired setting and reconciliation within its existing
budget. The transport's no-replay policy and the service deadline still apply.
Implementation awaits coordinator approval.
[CLI watch contract](cli-parity.md) and [I1 and I2 recovery rules](../split/contracts.md).

On Windows at `bb2e9adf5`, the injected gate reproduced the typed reply
before commit and after commit before acknowledgment. Replay with the
original key returned the same job ID and the actor kept ownership until
settlement. The paused-clock checks confirmed that job status times out as
`registry_busy` and that the transport makes one send for an unknown reply.
These checks exercised the shared native wait. The watch and configuration
CLI paths were traced from the failed batch receipts.

Nextest 0.9.148 passed all three selected `airk-service --lib` cases in
6.300 seconds, with 1,130 filtered out. Rust 1.100.1 used an isolated
`temp/registry-unknown-repro/cargo-target`, two build jobs and incremental
compilation. The scoped build took 444.667 seconds. The repository check
passed. The Windows user, default owner and interactive Explorer matched
`TYAI\tdotn` and SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
AIRK MCP navigation was unavailable. Logs, timing reports, JUnit and the
test-image hash are in `temp/registry-unknown-repro/`. The final audit
verified 11,014 target and fixture entries plus one touched Cargo cache
file. The shell policy blocked recursive cleanup before execution, so the
disposable Cargo target remains with zero active writers.

## 7 December 2026 · I2 recovery for unknown registry replies

The approved change on `fix/registry-unknown-outcome` from `bb2e9adf5`
reports exit 6 for `registry_response_unknown_retry_with_key` and retains the
native reply in the I2 error line. Saved configuration and inspection jobs
show the original nonce and the retry command. Watch changes point to a
status read with the original scope. The configuration fixtures recover the
saved job before checking its result. After a recovered inspection, they
prepare the configuration from that inspection. The watch fixture checks
the intended state and waits for reconciliation before disabling the watch.
[Owning I2 contract](../../crates/airkctl/src/contract/CONTRACT.md)
and [request recovery](../split/contracts.md#24-request-journal-acceptance-and-receipt-recovery-c3).

Windows formatting, warnings-denied Clippy for all targets in `airkctl`,
`airk-cli`, and `airk-service`, the I2 drift check, repository checks and
whitespace passed. Three paused-clock service cases held watch, inspection
and configuration requests beyond the reply wait, then settled through
a status read or the original key. CLI text and JSON tests verified the
actual nonce, the scoped status hint and one dispatch per uncertain request.
The focused Nextest run `9cc255d1` passed six tests in 0.807 seconds and
filtered out 2,319. The three-second actor wait and the IPC retry rules
were exercised without changing either owner.

The first full batch stopped at a missing I4 companion configuration.
The companion build from the same checkout produced `airk.exe` and
`i4_console.exe`. The console Python ran its dependency preflight, and both
previously blocked I4 preflight cases passed with the rebuilt companions.
The corrected run uses the checkout's `-source-scratch` sibling for
`TEMP`, `TMP` and the private census base. The checked Windows token,
owner and Explorer matched `TYAI\tdotn` and SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. The isolated target is
`temp/registry-unknown-repro/cargo-target`, with six Cargo jobs and
incremental compilation. Commands, frozen source hashes, companion
hashes and timing paths are in `temp/registry-unknown-validation/`.

The corrected full Windows suite `29bc9c40` selected 2,285 tests across
51 binaries with the default filters disabled. It reported 2,274 passes,
11 failures and 40 ignored in 1,862.025 seconds. The five requested
binaries passed all 90 tests (`cli_commands` 21, `bundled_model` 16,
`extraction_policy_v2` 14, `management_service` 13 and `mcp` 26).
All three reported workflows passed in the batch. The service and I2
injection and output regressions passed again during the full run.
The eleven batch failures all passed in separate, single-test Nextest
invocations on the same frozen Rust inputs and fixture images. The
original failures are retained in the full JUnit receipt. The output
directory also contains the actual test binary rollup and the isolated
case results. The test run used private installations with no live AIRK
installation changes.

## 7 December 2026 · Recovery commands for uncertain CLI mutations

The review follow-up on `7ccaceae2` adds an observation command to
unknown replies. Pause and resume point to `airk index status` with the
same scope. Retry and cancellation point to `airk jobs get` with the
original job ID. The same sweep covers watch delivery failures, the
registration paths in `init` and `service register`, and service
shutdown, stop and restart. Their checks read watch or project state,
or service lifecycle status, from the original scope or control directory.
Text and JSON tests verify the hints, outcome code and retained native
response. The native pipe cases also assert one dispatch.
[Owning I2 contract](../../crates/airkctl/src/contract/CONTRACT.md).

On Windows, formatting, warnings-denied `airkctl` Clippy, I2 drift, and
whitespace passed. Nextest passed 461 `airkctl` tests with 21 ignored,
and all 21 tests in `airk-cli::cli_commands`. This includes the new
text and JSON checks and the headless watch workflow. The run used six
Cargo jobs, incremental compilation, the warm isolated target and the
verified checkout-local I4 companion. The checked Windows account,
default owner and interactive Explorer matched `TYAI\tdotn` and SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. Commands, elapsed times,
timing paths, frozen source hashes and JUnit receipts are retained under
`temp/registry-recovery-hints/`.

## 7 December 2026 · Lost service registration reply

The review follow-up on `bb21c5dbd` sends the result of
`ControlMethod::Register` through the shared CLI outcome handler. When
the registration request was sent but its reply cannot be decoded, the
CLI returns exit 6 and points to `airk projects --runtime-dir <control>`
with the original control directory and planned project binding. Planning
errors keep their existing handling. The native-pipe regression verifies
one registration submission and the recovery hint in both text and JSON.

Windows Nextest passed all 462 `airkctl` tests, with 21 ignored. Formatting,
warnings-denied Clippy and whitespace checks passed. The checked Windows
user, token owner and interactive Explorer matched `TYAI\tdotn` and SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. The run used the warm
isolated target with six Cargo jobs and incremental compilation. The
commands, timings, source hashes and JUnit are retained in
`temp/registry-register-decode/`.


## 7 December 2026 · Decision 82 Records browsing on the integration head

`prep/record-browse-r2` replays the five signed-off commits from
`f323410b3..2cb9f15e5` onto `tylerje/wb-integ` at `88b73ac99`.
The ledger retains both December 6 and December 7 histories. Self-review
checked scoped reads, set and project admission, Admin index status, and the
decision 85 contract after index split was removed. The Admin generator
rebuilt the sealed assets. Its pinned drift check reproduced the bundle
byte for byte. The JavaScript SHA-256 is
`8a4a7df16af2dd92b865f5b1200a6bdfd8ecb34e42d6b19c80e2a332ab9c9ce4`.

The review follow-ups are `de1158be3` for cursor reauthorization,
`076aa9475` for private witness disclosure, and `2cb9f15e5` for the MCP
regression. `1108d285f` records validation. The December 6 entries record
Copilot's findings and recheck. A final Copilot verdict is still pending
in the ledger.

The Windows shell, token default owner and interactive Explorer matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
AIRK MCP tools were unavailable. Local sources and isolated I4 fixtures
supplied the evidence. The installed service stayed outside the test.
Cargo used `temp/gate-harness-native`, `CARGO_INCREMENTAL=1`, offline
locked dependencies, eight build jobs, and the `test-i4-fixture` feature
for the relevant crate. Logs are in `temp/record-browse-r2/` and timings
in the target's `cargo-timings` directory.

- `cargo fmt --all --check` passed. Warnings-denied Clippy passed all
  targets in `airk-core`, `airk-store`, `airk-kernel`, `airk-frontend`,
  `airk-https`, `airk-mcp`, `airk-service`, `airkctl` and `airk-cli`
  in 164.190 s. Timing report `cargo-timing-20261207T152939849Z-95c2c067e81a40a9.html`.
- The isolated CLI and I4 console built in 79.420 s. Timing report
  `cargo-timing-20261207T153224007Z-95c2c067e81a40a9.html`.
- Nextest's `ci` profile passed 287 tests across 14 binaries, with
  3,494 filtered. It took 598.630 s end to end and 385.814 s to run the tests.
  The isolated I4 cases exercised browser, editor and CLI browsing, v3
  transfer, retained private witnesses and scope changes. A separate
  HTTPS test checked grant revocation.
  Nextest run `6881cffb-f2d1-4347-b893-c567c344685d`. Timing report
  `cargo-timing-20261207T153350256Z-95c2c067e81a40a9.html`.
- Admin and shared UI Node suites passed 297 and 253 cases in 134.728 s
  and 75.222 s respectively, with three opt-in skips total. The 36 Edge
  jobs left zero active members and zero fixture profiles. The Python Help
  suites passed 17 cases with two skips.
- Admin and editor TypeScript checks passed. The editor emitted the
  existing CSS `@import` warning. The I2, I3 and Workbench Reads
  generated contract checks passed. `scripts/check-repo.ps1` checked
  5,187 public files, and `git diff --check 88b73ac99` passed.

`fix/gate-harness` cases 6.10 and 13.11 exercise project record browsing.
Cases 6.11 and 13.12 cover v3 transfer. Case 13.11 reaches the editor's
`project_list` path, then passes the wire spelling `review_note` to the
CLI parity command. The rebuilt CLI advertises `review-note`. That runner
argument needs correction before the installed parity case can pass.

The native checks ran on `a8607fa3fc2e48a243143191bab74c455262bb5f`.
For the listed nine crates, Clippy used
`--locked --offline --timings --no-default-features --all-targets --jobs 8 --features airk-cli/test-i4-fixture -- -D warnings`.
The native client build used
`--locked --offline --timings --no-default-features -p airkctl --bin airk --example i4_console --jobs 8 --features test-i4-fixture`.
Nextest used the same nine crates and
`--profile ci --locked --offline --timings --no-default-features --lib --test workbench_read_vectors --test workbench_record_contract_vectors --test workbench_lifecycle_cases --test workbench_transfer_v3 --test combined_reads --build-jobs 8 --test-threads 1 --features airk-cli/test-i4-fixture`.
All three passed the target path above as `--target-dir`. The Nextest filter was
`binary(=workbench_read_vectors) | binary(=workbench_record_contract_vectors) | binary(=workbench_lifecycle_cases) | binary(=workbench_transfer_v3) | test(workbench_records::) | test(service_runtime::workbench_reads::) | test(service_runtime::record_transfer::) | test(workbench_project_list_titles_filters_and_cursor_fence) | test(cli::workbench::) | test(cli::scope_selection::) | test(workbench::tests) | test(project_disposition::) | test(record_witnesses::) | test(project_record_browsing_preserves_pages_across_native_transports) | test(project_evidence_cursor_cannot_recover_an_old_grant) | test(workbench_record_commands_reopen_with_native_disclosure) | test(one_tree_cli_keeps_reads_and_controls_inside_the_catalog_scope) | test(isolated_i4_recipe_routes_compare_browser_editor_and_cli) | test(workbench_terminal_observes_the_live_window_scope_for_each_member_count) | test(management_scope_switches_through_browser_i2_and_cli) | test(per_index_counts_apply_to_window_and_open_reads_and_bind_cursors) | test(one_two_four_and_thirty_two_member_scopes_share_one_count_budget) | test(recording_retains_failed_console_witness_across_real_transports) | test(combined_frontend::tests) | test(scoped_reads::) | test(admin_plane::local::tests) | test(index_status) | test(help::) | test(ui_pilot_help_native_cases)`.

The test service SHA-256 is
`f1d330025d1c524e48338c724192824688e452ae43686fe3c3b948afbcde21e8`.
The owner audit covered 24,845 entries in the retained warm Cargo target
and 1,424 validation outputs. The I4 scratch was empty and removed after
the native writers exited. C: had 595,004,129,280 bytes free and D: had
1,952,433,885,184 bytes free after teardown.

## 7 December 2026 · Decision 82 Records rebase after the index-set fixes

`prep/record-browse-r3` replays `prep/record-browse-r2` onto
`5ea2ed88c394e21e1439a7a665e46022004e8dac`. The service keeps the
request-local Admin index-status lease from `261f9d7d1`. Native owner-window
record reads carry the current grant nonce for continuation reauthorization.
The real whole-index status test and the three-transport record browsing
test both remain in `combined_reads.rs`. The ledger keeps both histories.

The Admin asset generator and pinned drift check reproduced
`app.8a4a7df1.js` byte for byte. Its SHA-256 is
`8a4a7df16af2dd92b865f5b1200a6bdfd8ecb34e42d6b19c80e2a332ab9c9ce4`.
The sealed bundle digest is
`340223598aaec5dacf404b70220a9a1409aceb1d91b0ac71ba9e0d2f4883ca58`.

The Windows shell, token owner and interactive Explorer matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
AIRK MCP tools were unavailable. Rust 1.100.1 used eight build jobs and
`CARGO_INCREMENTAL=1` in the owned `temp/gate-harness-native` target.
Native logs in `temp/record-browse-r3/` retain the precise arguments and
tested commit `7c03201528d74ffe49aacf5db6e0066996110c5b`. The package
selection was Core, Store, Kernel, Frontend, HTTPS, MCP, Service, CLI
companion and CLI service. The installed service was outside this batch.

- `cargo fmt --all --check` and warnings-denied Clippy passed. Clippy
  took 127.733 s, and the client and console build took 75.669 s.
  Timing reports `cargo-timing-20261207T190615339Z-95c2c067e81a40a9.html`
  and `cargo-timing-20261207T190823434Z-95c2c067e81a40a9.html`.
- Nextest's `ci` profile passed 300 selected tests across 14 binaries,
  with 3,487 filtered. The run took 569.692 s including compilation and
  384.524 s for the tests. It covered Records browsing across CLI, editor
  and browser, v3 transfer, grant reauthorization, private witness
  disclosure, whole-index status and failed set cleanup. Run ID
  `babda549-b4d6-4373-8cd9-dabea934c3f7`. Timing report
  `cargo-timing-20261207T190941637Z-95c2c067e81a40a9.html`.
- Editor and Admin TypeScript checks passed. The editor emitted the
  existing CSS `@import` warning. The I2, I3 and Workbench Reads generated
  contract checks passed. All 19 Python Help cases passed across the
  initial run and the pinned-Node run of the two browser observers.
- Admin passed 297 tests in 78.242 s and shared UI passed 255 in 62.280 s,
  with three opt-in skips total. The kernel job audit checked 24 logged
  Edge jobs. No fixture profiles remained.

The test service SHA-256 is
`56a3906d96f9fa65bacc3834f6e023a9992fde83f738b07b1f7d66ac7a506859`.
The owner audit covered 24,856 entries in the warm target and 18
validation outputs. The I4 scratch was empty and removed after its
writers exited. C: started with 542,075,023,360 bytes free before the
64 GiB Cargo reservation. C: had 542,042,255,360 bytes free and D: had
1,952,399,245,312 bytes free after teardown.

The installed browser and editor Records journeys await a candidate with
this rebase and the harness fixes.

## 7 December 2026 · Records rebase after the gate harness landed

`prep/record-browse-r4` replays the seven signed-off commits from
`prep/record-browse-r3` onto `bb2e9adf5fa960effe3be318c1263de3e864f761`.
The integrated-suite plan uses the installed browser runner's case 6.10
for Records browsing and 6.11 for the v3 download. Console and CLI parity,
retention filters and detail reads are documented with their isolated I4
and Admin DOM regressions. The ledger retains both histories.

The Windows shell, token owner and interactive Explorer matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
AIRK MCP tools were unavailable. The replay matches r3 on all 62 affected
paths outside the two merged documents, so the r3 code checks apply.
The focused link check found 129 valid relative targets in the two
documents. Browser cases 6.10 and 6.11 and editor cases 13.11 and 13.12
passed their `-WhatIf` previews without creating receipts.

## 7 December 2026 · Decision 88 write-folder change witness

Implemented [decision 88](decisions.md) on `tylerje/wb-change-witness` from
`bb2e9adf5`. The source commits are `390b6215b` (the witness, `/6` rows,
transfer, surfaces, Help and docs) and `7952bcc94` (CLI recording test
bindings). The design and the approved deltas are in the
[proposal](decision-88-change-witness.md). The coordinator approved points
1–7 with three amendments (stat-only baseline, privacy rows, short launch
wait) and ruled that the index never supplies a before hash. The service
reaches the ingest witness through `airk_kernel::change_witness`, because
`airk-ingest` is only a dev-dependency of `airk-service`. No dependency
edge, store layout or `airk-state/1` format changed.

The Windows shell, token owner and edit tool ran as `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP was not used. No
paid calls ran, and the installed AIRK was untouched. Cargo used Rust
1.100.1, the worktree's `target/`, incremental builds and 8 jobs. `TEMP`
and `TMP` were the `wb-change-witness-source-scratch` sibling. Inputs, read
only: static ORT environment
`D:/code/Github/airk/artifacts/workbench-v2/static-ort/x86_64-pc-windows-msvc.env`
(SHA-256 `FB6C130B3C84C4FFB1591BA9AB1585326E923B7209EC66BE3370468C488637EA`),
the MiniLM profile in `wb-gte-packaging/temp/gte-portable-model-inputs`,
and the gte cache in
`wb-gte-scorer/temp/gte-release-layout/models/workbench-scoring/gte-reranker-modernbert-base`.
File hashes are in `temp/wb-change-witness/native-inputs.log`. The first
wrapper run refused the ORT source because a WebGPU experiment build had
added ten files; the coordinator removed exactly those files before the
recorded runs.

- Warnings-denied workspace Clippy passed in 148 s. All-features Clippy for
  the twelve changed crates passed in 113 s after `7952bcc94` fixed two
  `airk-cli` test bindings that only compile with all features.
- The full Nextest run (`ci`, `--all-features`, `--ignore-default-filter`)
  for airk-core, airk-ingest, airk-process, airk-ipc, airk-kernel,
  airk-store, airk-service, airkctl, airk-mcp, airk-https, airk-endpoint and
  airk-cli passed 5,106 of 5,106 tests across 99 binaries, with 66 skipped,
  in 1,456 s. Companions: `airk.exe`
  `C10BCDD747D5AF4CEBD6E1A2A363D9B4373713171378CC0113091089758C7E93` and
  `i4_console.exe`
  `5E438E4336E4A59EC41840A471FDC8A5D6E2F16594D958536D991598364A271A`.
  Besides the recipe's `AIRK_TEST_I4_AIRKCTL`, `AIRK_TEST_I4_CONSOLE` and
  `AIRK_TEST_UI_PYTHON`, the run needs `AIRK_ISOLATED_FIXTURE_CLIENT` (the
  same companion) and `AIRK_TEST_GTE_PAYLOAD`. An earlier run without them
  failed 151 tests at fixture admission and is retained as an
  environment error, not a result.
- With Node 24.21.0: Admin 297 passed and 2 skipped of 299; shared UI 257
  passed and 1 skipped of 258; VS Code 1,129 passed and 2 skipped of
  1,131; Help 22 tests OK with 2 skipped.
- Format, the I2, I3, read and packet TypeScript drift checks, the Admin
  asset check (`app.37ae15ff.js`), the boundary check, whitespace and the
  repository check (5,203 files, 362 Help mappings, 0 errors) passed. The
  Help content, shared manifest and UI pilot fixtures were regenerated by
  their owners. The integrated-suite harness passed 19 Python tests; case
  6A.3-edit now requires the `/6` change row and no longer reports KNOWN.
- Mac Neo over SSH: UID 501 matched the console owner. Rust 1.100.1
  Clippy for airk-core, airk-ingest, airk-process and airk-ipc passed; the
  ingest witness passed 12 of 12, background priority 1 of 1 and the `/6`
  vectors 3 of 3. The service crate was not built there because it needs
  the static ORT inputs. The 1.7 GB build folder was removed; 109 GiB free.
- WSL Ubuntu, UID 1000, with the owned `wb-gte-linux` toolchain and
  sysroot: the same Clippy and tests passed (12, 1 and 3). The ext4 run
  exercised the case-distinct branch. The 1.8 GB build folder was removed.

Findings fixed during the work: a case-only rename on Windows hid the
removal because the old spelling still resolved, so removals now require
the exact spelling to be absent from its directory listing. Evidence
limits: these are native, browser-harness and fixture results; no
installed journey or live agent turn ran, so integrated case 6A.3-edit is
still to be observed on an installed build. Copilot review is pending.
The scratch sibling, companion copies and remote build folders were
removed; the target and receipts remain. Free space afterwards was
511,654,592,512 bytes on C: and 1,952,566,038,528 bytes on D:.

## 7 December 2026 · Verify native and agent Records catalogs

`prep/record-browse-r5` replays the Records branch onto
`d306bea1f4d260cd30b5e1dddafcf81528c68245`. The Admin generator combined
the Records UI with CPU-only scoring and sealed the resulting bundle as
`4a9246899b88662432552c4afcd2163a717259b03bb9da1a86e555d51bcae5ce`.
The generator and the pinned drift check passed.

[Decision 82's Core read contract](../../crates/airk-core/src/workbench_records/READ_CONTRACT.md#cross-index-project-browsing)
and the [MCP catalog contract](../../crates/airk-mcp/src/workbench_reads/CONTRACT.md)
give the private owner catalog the `project_list` input and list/2
result alongside the legacy list/1 and detail. Public MCP retains the
legacy schemas. Both use the same native read owner under their own
admission and disclosure rules. The two failing expectations on
`65307d7e7` treated the owner catalog as the public catalog. The CLI
Help test reached the nested legacy union where it expected a detail
object, so its type lookup returned null. The new tests compare the
actual catalogs to independent tool-name rosters and the exact schemas
owned by Core. They pin the list versions and compare CLI Help against
the owner catalog. The follow-up changes tests and the contract
description.

The lander's recovery failure was a `ControlMethod::Plan` read in the
maintenance registry. This dispatch follows `service_management.rs`.
All 13 management-service tests passed on r5, including
`management_service_keeps_native_reads_and_original_retry_receipt`.

The Windows shell, token owner and interactive Explorer matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
AIRK MCP tools were unavailable. Validation used signed-off
`2b05c5378b15050e0dfb175629d693abdb86d7f3`, the owned
`temp/gate-harness-native` target, four Cargo build jobs and
`CARGO_INCREMENTAL=1`. The native tests used three Nextest threads,
the I4 companion and console images, and the checked
`wb-fix-harness-source-scratch` sibling. The retained ORT, MiniLM and
GTE digests matched the lander's inputs. The scoped Clippy run passed
with warnings denied in 178.601 s after the Windows SDK linker argument
was passed as a library search path plus `dxguid.lib`.

The full Nextest run covered `airk-cli`, `airk-core`, `airk-frontend`,
`airk-https`, `airk-kernel`, `airk-mcp`, `airk-service`, `airk-store`
and `airkctl` under the `ci` profile with `--ignore-default-filter`.
It ran 4,732 tests and recorded 4,730 passes, two failures and 56 skips.
The inventory had 96 binaries. The completed test results span 89
binaries. Run ID `991c39d8-2864-4716-a487-8c1f2d488647` took 2,525.049 s
with compilation and 2,013.609 s for the tests. Exact commands, timing
receipts and the full binary roster are in `temp/record-browse-r5/` and
the target's `cargo-timings` directory.

| Catalog and transport binary | Passed | Failed |
| --- | ---: | ---: |
| `airk-cli::mcp` | 26 | 0 |
| `airk-cli::tools` | 37 | 0 |
| `airk-cli::service_runtime` | 51 | 0 |
| `airk-cli::combined_reads` | 100 | 2 |
| `airk-cli::management_service` | 13 | 0 |
| `airk-cli::i4_fixture` | 15 | 0 |
| `airk-core` | 425 | 0 |
| `airk-mcp` | 212 | 0 |
| `airk-frontend` | 153 | 0 |
| `airk-https` | 152 | 0 |
| `airkctl` | 432 | 0 |

Both corrected catalog tests and the native Records browsing parity
test passed, as did portable v3 transfer. Both full-run failures were
in `airk-cli::combined_reads`.

- `airkctl_combined_reads_match_current_native_handlers` passed its
  catalog comparisons. Its later lexical Search comparison differed at
  the scoring metadata `availability` field.
- `two_member_open_set_retains_ranked_scope_through_cli_and_mcp` saw
  complete CLI evidence and an MCP reply with two
  `member_deadline_exhausted` outcomes. The captured MCP continuation
  reported `incomplete_member_coverage`.

The focused Nextest tests ran once each with the same features and I4
inputs in separate checked scratch directories. The Search test again
failed on r5 at the same `availability` field (run
`825ae554-4ee2-45eb-a0c6-8a340b315812`, 12.093 s). It failed at that
field on the CPU-only base `d306bea1f` with a matching companion (run
`447f70e8-eaee-4a01-91a8-4b0cc2cf8c14`, 11.388 s). The two-member
set test passed alone on r5 (run
`69fe212e-7d1f-48e3-b795-01e67f9786c5`, 20.485 s). The full-run set
failure remains recorded as an MCP deadline observation under the
three-thread batch. No product or assertion change follows from those
isolations.

The Edge Admin suite passed 291 tests with two opt-in skips, and the
shared UI suite passed 255 with one opt-in skip. All 36 audited browser
jobs were empty at teardown, with zero fixture profiles remaining.
Editor TypeScript compilation, the Admin bundle drift check, Rust
formatting and the repository check passed on the tested source. The
repository check included Help coverage and I2 and I3 drift.

The guarded ownership audit covered the warm Cargo target, validation
receipts and the scratch sibling. The full-run target contained 57,620
entries totaling 54,074,835,739 bytes. The focused runs retained their
logs and the small scratch fixtures for failure diagnosis. All four
disposable companion and console image copies were removed after their
writers exited, reclaiming 163,024,896 bytes. Remaining space at cleanup
was 473,695,993,856 bytes on C: and 1,952,562,032,640 bytes on D:.
The warm target and small receipts remain under the assigned workspace.

## 7 December 2026 · Decision 88 review fixes

Grok reviewed `d0fdcb142` and found four issues. All are fixed in
`ff98c4ed7` on `tylerje/wb-change-witness`.

- A baseline file replaced by a link, junction or directory, or one under a
  folder replaced by a link, was counted as ignored, so coverage could be
  complete with a change missing. The removal check now walks each component
  with `symlink_metadata` and an exact-spelling listing, never following a
  link, and reports the file as removed. Three tests cover the replacement
  kinds.
- The baseline slot was a settled placeholder during the walk, so a close in
  those 3 s skipped `settlement_missing` and a hasher could start afterwards.
  The slot is now `Baselining`. Abandoning it records `settlement_missing`,
  and the finished walk installs its baseline and hasher only while the slot
  is still `Baselining`. A test closes the registration mid-walk.
- Privacy-excluded files were hashed in memory before their rows were
  stripped. They are now never opened at baseline, in the background or at
  settlement. The test holds the files unreadable and still gets the rows.
- The hasher ran with admission always granted. It now asks the supervisor's
  `background_admission` before each file, which applies
  `ResourceSnapshot::admits_background_work` under the service preset. Tests
  inject a refusal at the ingest and service levels and check the rule in
  Core.

Identity, inputs and settings matched the previous entry: `TYAI\tdotn`,
Rust 1.100.1, 8 jobs and the scratch sibling. The ORT environment hash was
`FB6C130B…637EA`; the inputs are recorded in `temp/wb-change-witness/r2/`.
Warnings-denied workspace Clippy passed in 80 s. The full Nextest run
(`ci`, `--all-features`, `--ignore-default-filter`) for airk-core,
airk-ingest, airk-supervisor, airk-service and airk-cli ran 2,784 tests:
2,783 passed and 34 were skipped. Companions were `airk.exe` `1BAA215A…EB9CB`
and `i4_console.exe` `590070F5…BF91C`. The one failure,
`console_and_cli_share_clipped_citation_ranges`, stopped because its own
private I4 fixture found its `service-1.4.initialize.lock` already held. It
passed in the previous full run and again alone, and is recorded as a
fixture-startup flake unrelated to this change. No UI, schema or Help output
changed. Format, whitespace, boundary, type drift and the repository check
passed. On the Mac Neo (UID 501 matched the console) and under WSL (UID
1000), Clippy passed and the witness tests passed: ingest 17 of 17, process
1, admission 1 and the `/6` vectors 3. Both remote build folders and the
local scratch were removed. Free space was 469,691,985,920 bytes on C: and
1,952,561,238,016 bytes on D:. Grok is to recheck.

## 7 December 2026 · Scorer warm-up wait in the service fixtures

`airk-cli::combined_reads::airkctl_combined_reads_match_current_native_handlers`
failed alone on `d306bea1f` and on record-browse r5 at the Search scoring
`availability` field. Both replies come from the one scoring owner in
`airk-service`. The service loads the gte model once at start and holds
the single scoring lane meanwhile. The native call, made first, waited
`GTE_WARM_MS` for the lane and returned ordinary order with the reason
`busy`. The `airk` call, made seconds later, was scored. The case fails
only when the lane stages the model through `AIRK_TEST_I4_GTE_PAYLOAD`.
The decision 86 runs did not set it, so both replies were unscored and
equal. The coordinator ruled that the product behavior stays: ordinary
order with a stated reason is an honest reply.

The fix is in the test fixtures. `scorer_settled` in
`crates/airk-cli/tests/common/i4_fixture.rs` polls scoring status under
a 30 s deadline until the model is resident, both scoring uses are off,
or the model was refused as missing or altered. It returns at once for
an installation without a staged model. `I4Fixture::start`, the
combined-reads fixture and the owned common service call it, so every
case that starts a service with a staged model compares settled output.
The comparison in the failing case is unchanged.
`bearer_scoring_status_matches_the_owner_channel_and_cli` asserts the
status of a service that loaded no model. It passed with a staged model
only while it read status before the warm-up ended, so it now uses the
installation without one.

Checks on `8cc900775` plus this change, Windows, eight Cargo jobs,
features `airk-cli/local-inference` and `airk-cli/test-i4-fixture`
without defaults, model staged. The repaired case passed alone. The full
`combined_reads` binary ran 100 cases: 97 passed, 3 failed and 12 were
skipped. One failure was the status case above, fixed afterward. The
other two, `actual_helper_outage_keeps_fresh_selected_source_publications_under_fanout`
(`registry_busy`) and
`post_p14_default_project_union_preserves_healthy_member_after_source_ancestor_loss`
(`window_unknown`), passed when run alone; two other seats were building
during the full run. The `i4_fixture`, `admin_plane`,
`management_service`, `tools`, `mcp` and `service_runtime` binaries, with
`airk-cli/gte-model-tests` added, ran 163 cases: 160 passed and 3 failed.
`catalog_pages_and_project_settings_match_http_framed_editor_and_cli`,
`maintenance_preview_survives_restart_and_rejects_changed_settings_before_mutation`
and `airkctl_agents_connect_list_repair_remove_on_a_live_service` each
passed when run alone. Those five were not rerun as a batch, so their
cause under load is not established. Warnings-denied Clippy for
`airk-cli` with all targets passed with and without the model-test
features, and formatting passed. The checked Windows account and token
owner were `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. Logs are retained under
`temp/parity/`.

## 7 December 2026 · Replacement scorer load after a change, and the fixture wait gate

Antigravity reviewed `e96e9f985` and raised two findings.

The first: `scorer_settled` had no `local-inference` gate. A
`test-i4-fixture` build without local inference never loads the staged
model, so every fixture start with `AIRK_TEST_I4_GTE_PAYLOAD` set spent
the 30 s deadline and failed. The helper now returns at once in such a
build. `scorer_wait_returns_at_once_when_no_warm_up_can_run` in the
`i4_fixture` binary covers that and the installation without a model.

The second is a product defect in the scoring owner. A resource or
scoring-setting change during the background load cancelled that load's
ticket, but its worker kept the single lane until the load returned and
then dropped its model. The replacement load waited `GTE_WARM_MS` for the
lane and gave up as busy. No model was resident afterward, so the next
read paid for the cold load inside its own request. The combined-reads
fixture triggers this by configuring resources right after start; the
Admin resource preset during startup triggers it for a user.
`Owner::warm_up` in `workbench_scoring/runtime.rs` now waits for the lane
with no time limit of its own, ending only on a newer change or service
close, and starts the `GTE_COLD_MS` budget when the lane is free. Reads
keep their `GTE_WARM_MS` lane wait and the `busy` reason.
`a_warm_up_restarted_during_a_slow_cold_load_still_parks_the_model`
holds an injected cold load in the worker across a resource reset and
requires the replacement to wait, then to park its model. The
[scoring contract](scoring-contract.md) states the rule.

Checks on `e96e9f985` plus this change, Windows, eight Cargo jobs, model
staged. With `airk-cli/local-inference`, `airk-cli/test-i4-fixture` and
`airk-cli/gte-model-tests`, the `airk-service` scoring tests, the
`airk-cli` `i4_fixture` binary and
`airkctl_combined_reads_match_current_native_handlers` ran 39 cases and
all passed. The `i4_fixture` binary without local inference ran 16 cases
and all passed. Warnings-denied Clippy for `airk-cli` and `airk-service`
with all targets passed with the model-test features and with defaults,
and for `airk-cli` with only `test-i4-fixture`. Formatting passed. No
full binary was rerun in this round. The checked Windows account and
token owner were `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`. Logs are retained under
`temp/parity/`.

## 7 December 2026 · Scorer release order and one load per change

Antigravity checked `a6afb509d` and left two findings in the scoring
owner, `workbench_scoring/runtime.rs`. Both are fixed as it proposed.

The worker released the lane before its session on an early
`ConfigurationChanged` return. A replacement load could then enter
`Job::open` and reserve memory while the superseded session still held
its decision 86 reservation. The worker now binds the session after the
lane, so the session and its reservation are released first on every
return. `a_warm_up_restarted_during_a_slow_cold_load_still_parks_the_model`
holds the superseded session's release open and requires that the
replacement has not started; it failed at that assertion with the old
order (`temp/parity/round3-negative.log`).

`prewarm` read the current ticket after the change had released custody,
so two overlapping setting or resource changes could each start a load
for the same generation. `apply_settings` and `reset_resources` now
return the ticket they minted and `prewarm` takes it. A settings change
that leaves scoring off mints none and starts no load.
`concurrent_changes_start_one_warm_up_for_the_current_ticket` covers two
resets before either load starts: the earlier load ends as
`ConfigurationChanged` and one load runs. The settings path is not
covered by a test of its own, because it writes the process-wide
settings store.

Checks, Windows, eight Cargo jobs, model staged: the `airk-service`
scoring tests, the `airk-cli` `i4_fixture` binary and
`airkctl_combined_reads_match_current_native_handlers` ran 40 cases with
the inference, I4 and model-test features and all passed. The
`i4_fixture` binary without local inference ran 16 and all passed.
Warnings-denied Clippy passed for `airk-cli` and `airk-service` with all
targets in the model-test and default feature sets, and for `airk-cli`
with only `test-i4-fixture`. Formatting passed. No full binary was run.
The checked Windows account and token owner were `TYAI\tdotn`, SID
`S-1-5-21-3678370870-3858642417-826968105-1002`.

## 7 December 2026 · Decision 88 rebase after Records and scoring

`tylerje/wb-change-witness-r2` replays decision 88 on
`bbaf8c13e85618eed6f7ccdef4312c360274976a`, which includes Records r5
and the scorer load and release fixes. The original branch retains
`dc4496fef`. The Core and supervisor resolution preserves the reviewed
hasher admission predicate and callback. The scoring runtime matches
the integration base, including the session reservation and release
order. The ledger retains the original witness and integration histories.

Rust regenerated the I2, I3 and Workbench read schemas, native Help and
the Help, CLI and I3 pilot outputs. The CLI step preceded the I3 step
and the resulting native-read pilot retains all 12 case identities.
The TypeScript and shared Help generators ran, and the Admin generator
sealed `app.bc6c20ef.js`. Validation used `6a3082fd43790022a3a0606ab75d226a509a90b6`.

The Windows shell, token owner and interactive Explorer matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
AIRK MCP tools were unavailable. Cargo used Rust 1.100.1, `target/`,
incremental builds, eight jobs and Nextest 0.9.148 with three test threads.
The sealed static ORT environment matched SHA-256 `FB6C130B…637EA`.
The four MiniLM inputs and five CPU GTE files matched their retained
digests. Native tests used checkout-built `airk.exe` and `i4_console.exe`,
the verified Python 3.13 interpreter and this worktree's checked
`-source-scratch` sibling. Exact commands, inputs, timing reports and
logs are in `temp/wb-change-witness/rebase-r5/`.

| Check | Result |
| --- | --- |
| Rust format and warnings-denied workspace Clippy, all targets | Passed in 14.742 s and 117.358 s |
| Full Nextest for airk-core, airk-ingest, airk-supervisor, airk-service, airkctl and airk-cli | 3,233 passed, one failed and 55 skipped across 70 selected binaries. Run `44b1f8e7-75ac-48d7-a90f-0acf55e36176`, 1,523.304 s of tests and 1,793.408 s including build |
| Native schema, Help and pilot drift | 20 passed and 540 filtered |
| Admin, shared UI, VS Code, Help | Admin 291 passed and two skipped. Shared UI 257 passed and one skipped. VS Code 1,126 passed, one failed and two skipped. Help 22 passed |
| Admin assets, repository, TypeScript drift and boundary check | Passed. Repository check covered 5,191 public files and 361 Help mappings with zero errors |
| Edge teardown | All 37 browser jobs drained with zero profiles remaining |

The Nextest failure was `post_p14_default_project_union_preserves_healthy_member_after_source_ancestor_loss`.
The old window returned `window_unknown` before the expected scoped
refusal, matching the previous timing observation.
[Windows native known issues](known-issues.md#windows-native-validation).
The scoring parity case, the warm-up and release regression, and the
witness admission and `/6` vector cases passed.

The VS Code Help catalog test flagged `<id>` in the Records topic's
`airk records list --project <id>` example. The complete native topic
text matches `bbaf8c13e` byte for byte, and the same assertion pattern
matches both. The run retained both failures for review. No test retries
or paid calls ran. The checks exercise local Windows fixtures.

The approved peak reservation was 118,111,600,640 bytes. Sampled free
space on C: stayed above the 161,061,273,600-byte floor, with a minimum
of 813,282,643,968 bytes. The test writers exited. Tool policy blocked
the cleanup commands, so the 154,468,777-byte staged CPU payload and
82,192,384 bytes of companion copies remain in the receipt directory.
Grok's resolution review is pending.

## 7 December 2026 · Records Help replay after decision 88

`fix/records-help-placeholder-r2` reapplies the Help sentence from
`6a4f0d832` on `eb8c46151`. The original commit records the failure and
validation on the earlier base. This replay retains the decision 88
ledger and regenerates the native Help export, shared manifest and
embedded Admin assets. Both Help exports differ from the decision 88
base only in the Records example. The Admin generator sealed
`app.a8eca8e2.js`.

The Windows shell, token owner and interactive Explorer matched
`TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`.
The native Help emitter passed in 95.475 s with compilation. Native Help
and the UI pilot passed 17 tests with 195 filtered in 4.584 s. Both used
four Cargo jobs, incremental builds and `temp/gate-harness-native`.
The Python Help suite passed 22 tests. Admin asset, I2, I3 and Workbench
Reads drift checks passed.

Pinned Node 24.15.0 compiled VS Code. Its full serialized suite passed
1,127 tests with two opt-in fixture skips in 35.500 s. The original Help
assertion passed, and the one audited browser job drained with no fixture
profile remaining. Exact commands, timings and receipts are in
`temp/records-help-placeholder-r2/`.

## Recover uncertain registry replies in fixtures (7 December 2026)

`airk-cli::tools::the_request_journal_follows_its_contract_rules` failed in
the Records r5 batch before it reached its journal assertions. The reviewed
fixture's thirteenth RPC retained `registry_response_unknown_retry_with_key`.
Its Catalog Detail check compared an absent detail to the saved backing
registration. The native log records a 23.048-second failure. The operation
was an observation pinned to the original Index and catalog revision.

The sweep searched the exact failure code, the registry actor's management
dispatch, native request and relay callers, and the shared Python metadata
fixture. It retries the same observation and recovers journal jobs through
the saved key or nonce. Catalog writes settle through their receipts and
unkeyed setup changes through scope-specific status. The lock-contention test
uses the raw reply to verify the actor's bounded failure. The actor deadline
and production transport behavior are unchanged.
[Journal contract](../split/contracts.md#24-request-journal-acceptance-and-receipt-recovery-c3)
and [native outcome contract](../split/contracts.md#10-c8--rust-emitted-cases-for-nativeoutcomets-and-readretrydelay).

A paused-clock Tools test held the initial exact Catalog Detail reply past
three seconds, observed the typed uncertainty and checked the original
revision and backing registration on the next observation. The focused Windows
runs passed the journal case, configuration and job parity, headless CLI,
catalog Admin parity, catalog upgrade, permanent trim, removal, and the locked
registry witness. The eight Python modules passed 208 unit controls. Formatting,
scoped warnings-denied Clippy, repository and whitespace checks passed.

Windows ran as `TYAI\tdotn` with effective and default owner SID
`S-1-5-21-3678370870-3858642417-826968105-1002` and a matching interactive
Explorer owner. The private Cargo target was
`temp/registry-unknown-repro/cargo-target`, with incremental compilation
and at most four jobs in the focused runs. The source-scratch sibling held
the fixture state. Receipts and the exact command lines are in
`temp/registry-fixtures-validation`.

The first full run on the rebased fixture commit stopped after
`permanent_trim::permanent_trim_fences_retained_grants_and_preserves_native_cli_mcp_results`
overflowed its test-thread stack. The same test alone overflowed on
`f6345ab9f` after 47.415 seconds and passed on its unchanged base
`bbaf8c13e` in 73.304 seconds. Keeping the registry recovery future's
state on the heap resolved the regression. The unchanged test passed
in 74.049 seconds at the same stack settings. The three isolated
Nextest logs are preserved with the first full run.

## 7 December 2026 · Combined-read replacement, phase 1

Decision 89 starts from `8cc900775` on `feat/combined-reads-rework`. Phase 1 exercises six cases before changing production behavior. Its Windows preflight matched the interactive Explorer account, process token and default owner to `TYAI\tdotn` (`S-1-5-21-3678370870-3858642417-826968105-1002`). Work began at 16:02 Mountain time.

The retained r5 Find comparison (`wb-fix-harness/artifacts/testing/combined-reads/0fc2b23bada5288455ac635e1866689c.json`) has the same two indexes and one project on both sides. CLI reported one ranked definition and complete coverage of both members. MCP reported two unobserved publications, two deadline reasons, zero ranked hits and an unavailable continuation. The frontend test runs both outcomes through the member receiver and kernel composer on a paused clock, with fixed expectations for project attribution, ranking, publication state and continuation.

The scoring diagnostic (`wb-cpu-only/temp/parity/diag.log`, case 3) records the same Window observation on both sides. Native Search returned ordinary order with reason `busy`. CLI Search returned three scored hits with verified availability. The synthetic pair pins the precise field difference. The transport comparison captures the native arguments, CLI invocation, provider status before each call and both metadata objects on mismatch. It also requires both full human Search responses to carry their own scope-bound scoring annotations. Fable owns the scorer warm-up fix.

The first focused run passed all six cases in 0.657 seconds of test execution, with 1,437 skipped and zero reruns. That run established the scoring-field and IPC cancellation invariants. It also reproduced three old outcomes under a paused clock without asserting that the architecture should change them. The cold I4 client and console build took 102 seconds, and Nextest including compilation took 342 seconds. Run inputs, log, JUnit and ownership audit are under `temp/combined-reads-phase1/` in the feature worktree. The repository check covered 5,180 public files, and formatting and whitespace passed.

The coordinator requested three failing acceptance cases on the original production code. The two-member case makes both publications ready at 3,000 ms of a 5,000 ms request and expects their ranked results, with immediate query execution once ready. The one-of-32 case makes the only runnable member ready at 200 ms and expects its evidence. The maintenance case commits a Job and holds the actor before it takes a database transaction. An independent registry connection reads the committed row before the native Job request must return the same row. The original typed scoring comparison and the cancellation cases before and after an IPC write must continue passing. Each red result must match its specific diagnostic. Independent review and the full phase gate are pending.

On the original `8cc900775` product code, Nextest selected six cases across four binaries. All three new assertions failed for their specified reasons. The 3,000 ms two-index read returned two deadline reasons and `incomplete_member_coverage`. The 200 ms read of the only runnable index received a 157 ms allowance and returned `member_deadline_exhausted`. With maintenance held, Job returned `registry_busy` after the independent storage observation read the exact committed Job. The scoring-field comparison and both cancellation invariants passed. Nextest reported three passed, three failed and 1,437 skipped, with zero retries. Test execution took 7.042 seconds and compilation plus execution took 60.09 seconds with four Cargo jobs and three test threads. `red-native.json`, `red-native.stderr.log`, `red-native.junit.xml` and `red-verification.json` in the phase receipt directory preserve the source hashes, parameters and failing assertions.

The red witnesses are retained on the local feature evidence branch `feat/combined-reads-rework-phase1-evidence`. The coordinator directed that only the three green invariants accompany phase 2 into integration. The blocked maintenance assertion will land with phase 5, the one-of-32 assertion with phase 6, and the two-member readiness assertion with its verified fix.

## 7 December 2026 · Combined-read replacement, phase 2

Phase 1 took 0.57 elapsed hours from the identity preflight through preservation of signed evidence commit `4ba9f30c9`. The three failing acceptance cases stay on that local branch until their fixes land. The scoring annotation and two IPC cancellation invariants accompany this extraction. The phase 2 clock started at 16:36 Mountain time.

The frontend now has separate modules for reading the catalog snapshot, invoking an operation with that snapshot, executing and composing member reads, and checking final delivery. Selection and open backends retain their current entry points. The source map traces discovery, Workbench plan callbacks, saved-source verification, agent-code and document reads, resumed pages and the independent whole-index Admin status path. [Native read path](../combined-reads.md#native-read-path)

The twelve existing functions in snapshot, member execution and delivery matched their `8cc900775` bodies after formatting and module visibility changes. Invocation retained the original pre-dispatch validation and error mapping. No tests were removed. The focused Nextest selector covered the combined frontend, worker read lifetime and scoring annotation. All 35 tests passed, 260 were filtered, and no retries ran. Execution took 4.102 seconds and compilation plus execution took 68.94 seconds with four Cargo jobs and three test threads. The repository check covered 5,184 public files. The dependency and module-boundary check and whitespace passed. Source hashes, the move comparison, checked outputs, logs and JUnit are in `temp/combined-reads-phase2/`. The full phase gate and independent review are pending.

The warnings-denied Clippy run passed in 155.22 seconds on the two changed crates and all their targets. Both generated I2 and I3 checks passed. The maintained extraction check and its README are in [scripts/dev/combined-read-extraction](../../scripts/dev/combined-read-extraction/README.md). The repository check with that verifier covered 5,186 files and 361 Help mappings, with four existing pending items and no errors.

The first full phase gate used the compiled Rust workspace inventory, four build jobs, three test threads and zero retries. It selected 5,417 active tests from 73 binaries across 18 crates. Seventy-eight tests in those binaries were ignored. We stopped the run after 193 completed, with 190 passes and three failures. The incomplete run is `6c0b375d-9ecf-48c7-922d-b936e483e215`. The native input, inventory, selection, stderr log, stop and audit receipts are under `temp/combined-reads-phase2/`.

| Failed case | Observed result and comparison |
| --- | --- |
| `actual_helper_outage_keeps_fresh_selected_source_publications_under_fanout` | The worker's environment incorrectly set `AIRK_CATALOG_CANDIDATE_BINARY` to the debug service. `fixture_candidate` then bypassed creation of the private runtime receipt, and topology setup failed before any query. The same compiled test ran on its own with that override removed and fresh fixture storage. It passed in 25.22 seconds. One test ran, 112 were filtered, and the owned scratch folder was empty afterward. The r5 landing failure of this name reached Job observation and returned `registry_busy`. Only that latter signature matches phase 1's blocked-actor case. |
| `airkctl_combined_reads_match_current_native_handlers` | Native Search returned ordinary ordering with `busy`. CLI Search returned `verified` with three scored hits on the same Window. The first difference is the same availability field as the recorded solo run on `8cc900775`. Phase 1 pins both annotations. Fable's provider warm-up fix is scheduled before phase 3. |
| `headless_workflow_exercises_query_and_management_commands` | `airk inspect` returned a native frame read deadline. The command submits a management Inspect Job. The same case previously failed during `index watch on` with an unknown registry reply at `python-suite-green-landing/native-full.log:166` and passed in r5's retained author run. This result establishes a management transport timeout. It does not identify the blocked-actor, count-budget or two-member publication mechanism. |

The coordinator reserved a quiet verification window for the r5 lander. Both heavy processes and their captured descendants exited. The interrupted run left three owner-audited disposable fixture directories totaling 1,843,112,835 bytes. The retained originals and installed model copies matched the five-file manifest. Automatic shell review blocked recursive removal, so the settlement receipt records all three directories and zero bytes reclaimed. The persistent target remains reserved for this worktree. A full gate with the corrected environment and independent review remain pending.

The coordinator moved the corrected phase 2 gate to the integration head that contains record browsing r5 and scoring commit `07e8b003b`. The r5 candidate inspected at `5fcb77341` adds an Admin cursor identity distinct from the live grant identity. The rebase must preserve its derivation in the moved snapshot builders, its use when encoding and decoding member continuations, and its use in discovery. The final delivery receipt still binds the live request nonce. The scoring fixture waits for warm-up after setting the resource configuration. That fixture change and the nine independent CLI argument rows belong together.

The move verifier now compares against a specified parent and checks discovery as well as the moved functions. On the worktree based on `8cc900775` the comparison passed. A negative comparison against the r5 candidate failed at the snapshot builder, as expected before rebasing. Once the coordinator supplies the combined head, rebase the landable green invariants and phase 2 extraction, build matching fixture companions, enumerate the test binaries on that revision and run the corrected gate once. Slot 1 and its 100 GiB C: allowance apply when the coordinator releases the head.

The lander supplied `bbaf8c13e`, containing r5 and the scoring readiness fix, and granted slot 3 with a 100 GiB C: allowance. The original three red acceptance cases remain on signed evidence commit `4ba9f30c9`. The three green invariants and phase 2 extraction were rebased onto the supplied head. The snapshot, execution and delivery comparison matched all twelve moved functions against that head. Discovery, dispatch validation and error mapping also matched. This includes r5’s separate Admin cursor digest, its continuation encoding and decoding, and the nonce-bound receipt. Both I4 companions were rebuilt from the same head. The attached tests retain the independent nine CLI argument rows and compare the original scoring annotation. No test was removed. Matching the base landing JUnit to the fresh binary inventory preserved all 2,875 scoring-landing test identities and all 153 r5 frontend identities. The feature adds the scoring-field and pre-write cancellation tests and runs the existing post-write cancellation invariant on paused time.

Warnings-denied Clippy passed in 124.97 seconds. Rust formatting, whitespace and the dependency boundary check passed. The repository check covered 5,187 public files and 361 Help mappings, including generated I2/I3 type checks. The native gate selected 5,426 active tests from 73 binaries. With zero retries and three test threads, 614 produced outcomes before the runner stopped, with 613 passes and one failure. All 103 active `airk-cli::combined_reads` tests completed, with 102 passes. CLI/native Search parity, helper outage, the 1/2/4/32 count case, the two-member CLI/MCP set case and the r5 record pagination case passed in this batch.

The one failure was `post_p14_default_project_union_preserves_healthy_member_after_source_ancestor_loss`. At 64.282 seconds, renewing the old Window returned `window_unknown` before the fixture could check the stale selection. The service's Window TTL is 30 seconds. The fixture prepares its old Window before an index retirement and waits for removal before reading again. The actual lease age is unavailable. This same test and exact renewal error appear at `UI-gte-1.8.215-native-qualification/workspace-native.log:360` and `UI-rust-1.100.1-landing/workspace-native.log:7211`. The scoring landing on `bbaf8c13e` passed the test with staged and absent models. This is a Window renewal failure, distinct from phase 1's actor, execution-time and publication-readiness assertions. No solo rerun was used.

The disk monitor did not tolerate the registered-source permission test's deliberate `ListDirectory` denial. The runner terminated Nextest during that fixture. Its final ownership check found the expected human owner and the test's explicit deny. No permission was changed during diagnosis. The process exit was `-1`, after 1,037.23 seconds, with 4,812 tests lacking outcomes across 36 binaries. No final JUnit was emitted. The exact recorded and outstanding identities, the continuation selector, private logs, source hashes, image hashes and target/scratch observations are retained under `temp/combined-reads-phase2-bbaf8c13e/`. This is an incomplete phase gate. The phase 2 review can examine the frozen source and observed lease failure while the coordinator decides when the remaining tests can run.

The coordinator classified the `post_p14_default_project_union_preserves_healthy_member_after_source_ancestor_loss` Window renewal failure as pre-existing. Decision 89 **phase 8** owns the fixture correction. Keep the old Window alive through retirement by observing and renewing its lease while cleanup proceeds. Then verify that the old selection receives its scoped refusal and a newly admitted selection can still read the surviving member. Preserve the production lease TTL, retirement behavior and both assertions. The two historical log references above report the same case and exact `window_unknown` renewal failure.

Grok is reviewing phase 2 commit `722ee1543`. The coordinator retained slot 3 for the 4,812 outstanding identities. The corrected [disk sampler](../../scripts/dev/combined-read-gate/README.md) observes physical free space during the run. Ownership checks apply before execution and after the test processes exit. The continuation uses fresh fixture storage and the original 100 GiB reservation. The five directories left from the interruption stay separate from the new invocation.

The corrected continuation completed with **4,812 passed in 838.097 seconds** across 36 binaries. Before launching it, Nextest enumerated the exact outstanding selection and its identity digest matched the frozen roster. The two result sets have zero overlap. Their union covers all **5,426 active tests**, with **5,425 passed and one pre-existing Window renewal failure**. Of the 73 selected binaries, 68 produced active results. Four had no Windows tests and one contained only an ignored fixture. The suite retained 78 ignored tests. The denied-source test passed in 12.309 seconds. No retry or solo rerun was used. The first invocation’s console outcomes and the continuation’s JUnit were checked against every selected binary and test name. The aggregate receipt is `temp/combined-reads-phase2-bbaf8c13e/combined-two-invocations-verification.json` and the continuation JUnit SHA-256 is `83d96ab8dad584f5946779116753b6e3258739edfdae77645538afd582208c5e`.

The three disk limit checks and a normal live-volume sample passed. The owned continuation fixture tree passed its post-run ownership audit. Its MiniLM observation was retained and 3,151,659 bytes of generated scratch were removed. A checked single-directory cleanup reclaimed the earlier 1,843,112,835 bytes after authenticating the retained model and its copies. Five fixture directories from the interrupted post-rebase invocation remain under `p2-bbaf`. One contains the intentional list denial. Automatic shell review rejected the grouped removal of the four audited siblings (840,219 bytes). No ACL was changed and no fixture image process remained. Phase 2 used 2.97 elapsed hours through the completed gate, including 1.45 hours waiting for the r5/scoring head. The remaining 1.52 hours includes implementation, validation and local handoff preparation. The gate covers the mechanical extraction. Decision 89's final three unchanged lander-load batches and the installed candidate gate remain release work.

## 7 December 2026 · Combined-read replacement, phase 3

Grok reviewed phase 2 commit `722ee1543` clean under `ctx_ccb3fcf93ca9`. The coordinator accepted 5,425 passes and the previously recorded Window renewal failure across 5,426 active identities. Phase 3 started on signed follow-up `1669a85e7` at 19:38 Mountain time. The effective Windows account and default owner matched the desktop SID for `TYAI\tdotn`. AIRK MCP tools were unavailable in this session. Local catalog and source inspection supplied the evidence.

A focused test captured all four registry-backed original-member observations in one two-index Window snapshot on the phase 2 parent. It failed at the expected assertion with A, B, A, B. The phase 3 implementation records A, B on the same case. The candidate also checks a narrowed Window and an ungranted original member, and distinguishes two Admin nonces from their shared r5 cursor identity. Independent Core and catalog cases check three overlapping/disjoint memberships, mixed direct and restricted members, Project order, exact source and serialized ordinary-child authority. The final focused run passed three tests across three native binaries, with 649 tests outside the filter. Neither focused run used retries or wall-clock sleeps. There were no test removals. [Implementation and coverage](combined-read-phase-3.md)

The retained phase 2 frontend executable recorded a native discovery response and receipt at a fixed observation time. On the same isolated catalog the phase 3 executable reproduced all 3,234 bytes with the flag omitted and explicitly false. SHA-256 was `5bc22fd892aeff0b370990864ba18be1e912a5be18f5150b311017bc6052f9cb`. The frozen parent diff, command arguments, binary hashes, negative observation, focused passes and wire comparison are under `temp/combined-reads-phase3/`. This proof covers a discovery page. The real transport parity and complete changed-crate suites are part of the phase gate.

### Phase 3 gate on decision 88

The coordinator accepted Grok's phase 3 review of `140e8bcf9` (`ctx_203682fc6c79`) and assigned slot 1 after decision 88 landed on `eb8c46151`. The three local commits replayed in order with the same signed messages and file contents. The ledger preserves the integration entries and the exact suffix from each original commit. Warnings-denied Clippy found one cloned expected value in a Core test. Replacing it with `std::slice::from_ref(b)` retained the assertion. The tested source is `a48e17c39`. That test line is the full source difference from the reviewed replay. The mechanical extraction verifier, I2/I3 generation, Rust formatting, whitespace, boundaries and repository checks passed, including 361 Help mappings.

Warnings-denied all-targets Clippy passed for Core, catalog control, frontend and CLI with the shipping inference and I4 fixture features. Two rebuilt I4 companions supplied the CLI test installation. The native gate passed **5,471 of 5,471 active identities**, including **103 of 103 combined reads**, in one batch with three test threads, four Cargo jobs, zero retries and no solo reruns. Nextest ran for 1,713.145 seconds. The workspace inventory contained 114 binaries. The gate selected 83, of which 78 contributed active results, and reported 78 ignored cases. The JUnit identities matched the frozen inventory exactly. The catalog, corpus, Help, transport, I2/I3, r5 paging, decision 88 consumers, three phase 3 projections and the phase 2 Window renewal case all ran. Earlier measurements and this phase gate do not count as the three final lander-load batches on the complete release candidate.

The JUnit SHA-256 is `d0382d596645699f1aec196713375c127c45f7553e850ae5fa03d24b9a45c01b`. The full receipts are under `temp/combined-reads-phase3-d88/`. After all owned writers exited, the target and fixture ownership audits passed. The matching Cargo outputs, MiniLM observation and native wire bytes were retained. Removing verified temporary duplicates and scratch reclaimed 85,902,529 bytes. C: and D: stayed above their floors. Phase 3 used **1.87 elapsed hours** through verified results and cleanup, including 0.78 hours waiting for the decision 88 head and slot. Work and validation used 1.09 hours excluding that wait.


### Phase 3 landing correction on the Records Help replay

The quiet integration run of `b51a03672` stopped the family matrix at its 66.795-second partial Status comparison. The saved pair compared the test's native Window route (left) with CLI (right). MCP used a separate whole-index Open selection. Seventeen earlier family receipts from the same run show the native fixture returning `direct_observation_unavailable` while CLI and the Open comparison returned member results. The partial CLI receipt included the expected `scoped_read_unavailable`, the unconfirmed requested selection, and `query_submitted: false`. The lander retained the pair in `artifacts/testing/combined-reads/1ab99ab0a166c6cd65d7fcae7c8c2a8b.json` and the run in `temp/decision-89-phase-3-landing/native-full.log`.

The paired routes could use different Window leases. The test adapter retained its initial grant for the whole matrix, while CLI's fixture could replace a cached Window after any renewal error. The native adapter converted a failed renewal to a generic read error before issuing M3. Both fixture behaviors date to `7dfc5fcc5`, before decision 89. Closing the cached Window explicitly on the landing head reproduced the same native error in 10.982 seconds, with no sleep or competing tests required. The landing receipt omits the underlying renewal response, so it cannot identify the event that first invalidated that specific comparison.

The family, discovery, recommendations and capabilities comparisons now select one Window per pair and send the same arguments to native M3 and CLI. M3 retains the native failure frame in diagnostics. Only `window_unknown` permits a replacement for an otherwise unchanged session. The regression checks that a wrong lease still refuses, that the closed Window yields `window_unknown` on both routes, and that the replacement produces the complete expected partial-scope refusal for both Status and Diagnostics. Window expiry, invalid leases and whole-corpus policy keep their service owners. This correction changes test code only.

The new regression and the four affected matrices passed together, five of five in 102.219 seconds at one test thread, four Cargo jobs and zero Nextest retries. The original matrix took 37.771 seconds. An intermediate build caught two references to the former test backend before any test ran. Repository and schema checks passed for 5,200 public files and 361 Help mappings. The red run, final command, environment, timing and JUnit receipts are under `temp/combined-reads-phase3-window/`. The lander's full landing run and phase 4 gate remain separate.


### Window renewal evidence and phase 6 delivery

The shared Window fixture now saves each failed W2 to `artifacts/testing/combined-reads/window-renewals/<window-id>/<event-id>.json`. Each receipt retains the service refusal or transport error, original service instance, catalog revision, test thread, process, time, advertised TTL, elapsed W2 time and time since the last W1, W2 or W4 acknowledgement this fixture observed. The lease is omitted. A single Health observation after `window_unknown` records the then-visible service instance if available. This observation is diagnostic and cannot change the W2 outcome.

Two focused cases passed in 63.247 seconds without Nextest retries. The explicit-close case recorded an invalid lease, a same-instance `window_unknown` and a transport failure. The passing `post_p14_default_project_union_preserves_healthy_member_after_source_ancestor_loss` case recorded `window_unknown` only 2,893 ms after the acknowledged lease against a 30,000 ms TTL. Its Health response identified a different service instance. The fixture deliberately stops and starts the service in that journey. Receipt `5b0f426f13e51d491e7062960408cfbc.json` establishes the cause of this occurrence. The older quiet-landing receipt and the earlier failing retirement run did not record an instance pair. Phase 8 will investigate those failures separately and determine whether either reproduces under the same lifecycle transition.

The Window contract treats expiry as close. A successful read renews a live, matching grant. The service checks the grant before dispatch, then discards the final renewal result when returning a successful tool response. Phase 6 owns the delivery fix and injected-clock regressions for expiry at the boundary, independent W2 renewal, explicit close, release and regrant during a read. Use the existing typed refusals. Phase 8 owns instrumented fixture lifetime and root-cause investigation. [Window contract](../split/contracts.md) · [Selection authority](../split/selection-authority-spec.md)


### Phase 3 rebase onto the registry fixture sweep

The registry sweep landed at `4e1d2013d`. Phases 1–3 and their two Window fixture corrections replayed through `98c9f91dc`. Fixed-Window renewal and current-session renewal share the sweep's `registry::request_for_instance` call and use the original service incarnation. A fixed reader retains the native refusal. A session can acquire a fresh Window after `window_unknown` or the explicitly fenced `service_instance_changed`. Other service refusals and failed transports remain visible. The follow-up Health observation uses the registry fixture's read settlement. Neither W2 nor its diagnostics change shipping service behavior.

All 12 selected native identities passed in one Nextest run (224.713 seconds, four Cargo jobs, one test thread, zero retries). They included the original family matrix, both post-P14 source-loss journeys, the fixed-reader and session renewal cases, three registry settlement tests, Open-set parity, capabilities, discovery and recommendations. The new instance-mismatch condition checked both fixed and recoverable readers. Three Python registry contract checks, the generated registry table, extraction comparison, whitespace and repository checks passed. The repository check covered 5,203 public files and 361 Help mappings. JUnit SHA-256 is `5b45a369c3486ef289b12555396f9b512cf0ebe268d1c11010a8a2e25e37d08c`. Commands, matching I4 companion hashes, target, environment and ownership audits are under `temp/combined-reads-phase3-registry/`.

Decision 89's subsequent Window contract amendment on `6a6040906` supersedes the earlier delivery-expiry proposal in this ledger. Phase 6 will pause idle expiry only for an admitted request bounded by its deadline, with independent client renewal and live authorization checks at delivery.

## Decision 89 phase 4 · Request-bound member publications (7 December 2026)

Phase 4 started at 21:31:47 Mountain on `37ffd9292`. The executing account, desktop session and default owner matched `TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`. The worktree is `wb-research-combined-reads`, on `feat/combined-reads-rework`.

The old owner reproduced the fault in one test. It read a scoped publication, committed a replacement through the normal indexer, then failed to project the first read with `publication_busy`. The request-bound owner held the first SQLite reader across the commit, kept the original source alias after a rename, denied a revoked scope and released the transaction when the request dropped. A new request saw the replacement. Find, Related and ordinary combined evidence now use the reader bound to their native admission. The authenticated worker returns a bounded source projection through an in-process slot bound to its redeemed channel, worker, scope, tool and original attempt. The frontend consumes the projection after ordinary fenced wire delivery. Saved-file checks, document staleness, cursor resume and worker settlement retain their separate observations.

The original admission now retains the referenced index policies, including Window members omitted by later narrowing. Receipt issuance checks the frozen namespace and revision, pending fences and the applied-policy receipts, then uses the existing live grant. This removes the repeated membership, source and Project walks around composition. The shipping supervisor starts project owners inside the service. Its child-process launcher is test-only. This justified removing the separate evidence-projection dispatch and up to three evidence submissions per member. The explicit projection operation remains live for cursor resume.

One test changed purpose. `moved_member_publication_is_classified_by_its_typed_native_receipt` asserted the deleted frontend replay classifier. `missing_member_projection_preserves_the_body_and_discloses_no_replay` checks the surviving error contract. The kernel still tests the typed refusal for a fresh projection naming a replaced publication. The publication/alias race and actual MCP router test cover the successful captured case.

One focused batch ran 13 tests in 50.007 seconds with 13 passes, zero retries and one test thread. It covered the two reported CLI/MCP regressions, Window and Open cursors, replacement, WAL checkpointing, scope revocation, policy fencing and quarantine settlement. An earlier CLI invocation omitted `test-i4-fixture` and failed at fixture startup. A later 11-case batch on the shared Core projection predicate passed two identities before the disk monitor stopped it. C: had 777,913,163,776 free bytes and observed volume growth had reached 4,647,108,608 bytes against the five-GiB focused allowance. The stopped run contributes two passes. The redeemed-channel binding and its negative test still need native validation on the final source. No heavy phase 4 gate has started.

The retained phase 3 frontend and the phase 4 frontend produced identical 3,234-byte native discovery responses from one saved catalog, including the delivery receipt. SHA-256 was `34747c3f52b81f40ce78fa10baf26197a232058d2e35d8857681867617b31945`. Repository and Help checks passed with 361 mappings. The I2 and I3 generator checks, module boundary check and whitespace check passed. Local receipts are in `temp/combined-reads-phase4/`. The stopped run had no surviving writers. Its 539,517,904-byte fixture retains one installed GTE duplicate. All five files matched the approved retained original and manifest. Automatic execution review blocked its recursive removal, including the literal-path command after ownership verification.


### Phase 4 gate after the registry fixture sweep · 8 December 2026

Phase 4 ran on `60b3d09fd5bb143f0984236fede16d3a6ae6cd1d`, directly above the phase 3 fixture handoff `a8402b7ff` and integration base `4e1d2013d`. All 31 non-ledger paths match the files reviewed by Grok on `2b4f2f5f9` (review `ctx_4960aed0c5ac`). The patch over all 32 paths has zero-context patch ID `b16f788e38f46e44e451d80ba93d56fa708d6a7a`.

Nextest ran all 5,639 active identities from the frozen selection exactly once in 1,806.650 seconds. All passed. The selection included 106 binaries, 99 with active tests, and 87 declared ignored tests. It covered the full native suites of the seven changed crates and six additional service and transport crates, plus the workspace binaries selected for parity, catalog, Help and I2/I3. All 104 active combined-read cases passed in the batch, including the quiet-landing CLI/MCP status case, both post-P14 recovery journeys and the two-member ranked set. The kernel publication replacement, host redeemed-channel rejection and frontend missing-projection checks also passed. Four Cargo jobs, three Nextest threads, shipping local inference and matched I4 fixture images were used. The run had zero retries or solo reruns. The archived JUnit SHA-256 is `2c8b423a5a2a0c58281b7bfa4789aff02dca9bbf83ebcc6300d12815df2b6215`.

Warnings-denied Clippy passed across 13 crates. Formatting, module boundaries, generated contracts, registry operation ownership, repository and Help checks passed. The Admin build reproduced all four sealed assets. VS Code compiled. Edge Admin passed 291 with two skipped, shared UI passed 257 with one skipped, and the extension passed 1,127 with two skipped. None failed or were cancelled. Cargo inventory emitted existing unused-dependency warnings for Store and Retrieval. The extension build emitted the same CSS import warning as the prior landing and Node emitted a listener-count warning in the test reporters. The audited tracked tree matched the tested head after the builds.

The phase took 2.63 wall hours from the initial start at 21:31:47 on 7 December to gate settlement at 00:09:46 on 8 December (Mountain). This counts 0.76 hours through the initial slot request, 1.08 hours through the intervening lander window and phase 3 registry rebase, and 0.79 hours in the final gate window. The minimum observed free space was 770,858,033,152 bytes on C and 1,952,520,609,792 bytes on D. No gate writer remained. The separate 539,517,904-byte interrupted fixture remains with the coordinator for cleanup. Automatic execution review blocked recursive cleanup of the gate's verified 21,873,175-byte offline npm cache and 4,846,351-byte scratch directory. Both paths are recorded in `retained-after-gate.json`. Commands, exact fixture hashes, ownership, timings, JUnit and TAP receipts are in `temp/combined-reads-phase4-registry/`. This is the phase 4 Windows gate. The three full-batch release runs and the 1.8.222 installed gate remain later milestones.


### Phase 4 landing correction · Container input inventory

The lander's decision 50 packaging run on `61cdfc821` identified one extra input in `test_all_external_rust_test_inputs_are_exact_manifest_files`. The renewal fixture joined a diagnostics directory directly to `CARGO_MANIFEST_DIR`. Parity replies and Window renewals now share the existing workspace-relative output calculation in `common::combined_read_output_root`. Replies remain directly under `artifacts/testing/combined-reads`. Renewal receipts remain under its `window-renewals/<window-id>/` subdirectory. The change touches only fixture code and this ledger.

On the corrected files, the same 15 decision 50 Python modules ran 258 cases in 126.933 seconds. Of these, 240 passed and 18 were skipped. All ten `test_container_inputs` cases passed, including the landing failure. Six focused native tests passed in 91.860 seconds with no retries. They exercised the forced Window replacement, post-P14 ancestor loss, the CLI/MCP parity receipt and three registry fixture settlement cases. The run produced one new parity reply and six renewal reports in the expected directories. JUnit SHA-256 was `6e863beda9caf343eb60683bed1b6c03434c83e1ef834765c9353baf843a06a6`. The scratch directory was empty after the runs. The exact tested file hashes, commands, results and output locations are under `temp/combined-reads-phase4-packaging/`. Subsequent decision 89 phase gates include the full decision 50 packaging selection and all container input checks.


### 8 December 2026 · Decision 89 phase 5 · Native management observations

A held maintenance turn previously occupied the only thread that could return an already-committed Job. The request actor now transfers the original writable registry, catalog coordinator and pending maintenance state to one worker for the duration of a turn. Eligible observations can read committed data concurrently. Store compares SQLite's data version on the same query-only connection before and after the read. The actor checks the registry namespace, service instance and native catalog clock. An observation that needs reconciliation returns to its original mailbox position. Mutations and catalog receipt settlement retain the writable owner, one admission and the original key. The 32-entry mailbox has a separate worker-completion slot. Shutdown drains accepted work and holds the service lease until settlement. This changes service scheduling. I2, I3, MCP, saved records and registry formats keep their existing shapes.

The mechanical dispatch extraction in `c9d0cba1f` passed 14 management tests. The phase 5 behavior passed 17 service and Store cases in 26.726 seconds on Windows. These include the phase 1 held-maintenance case, actual SQLite contention, intervening commit, unknown keyed outcome, queue capacity, checkpoint and shutdown. The held test queues a second Inspect before the read. It observes the exact original Job during maintenance, receives `registry_busy` during a real exclusive transaction and reads the Job again after rollback. The test then advances only its injected clock by three seconds. The unanswered mutation returns `registry_response_unknown_retry_with_key` and has no receipt until released. The saved key then refers to the original coalesced Inspect, with exactly one job. No test was removed. Owner Clippy with warnings denied and the repository and boundary checks passed. Help verified 361 mappings, with four previously recorded pending. The service and Store JUnit SHA-256 was `6442f8f8784d4ab114eb06e0f76e4723028b67fff80997e8245f9c420acd987d`.

Four real CLI/MCP cases then ran once, serially. The helper-outage, native-handler and two-member ranked set cases passed. The workspace-default comparison failed. Both replies had identical selections and per-member allocations of 1,667 ms. Members 1 and 2 on MCP expired at 1,681 ms. CLI reported one unavailable member in 41 ms and completed the other in 75 ms. The first difference was `/agent_evidence/members/1/reasons/0`. The full replies are in `artifacts/testing/combined-reads/0c2bd8c0e472a464f40831426ed6bb1c.json`. The [known issues](known-issues.md) record this same workspace-default comparison before phase 5 and the same deadline versus unavailable distinction on its sibling transport test. The earlier workspace-default receipt is `wb-integ/temp/UI-gte-clean-follow-up-landing/airk-cli-combined-and-runtime.log`. Phase 6 owns the per-member deadline change. This focused run remains 3/4; its JUnit SHA-256 is `6a2c5ae3a781ccc69729ed850760696afc4f762dc6a44f4f7463a5a9876a52b3`. Commands, identity, clocks, fixture inputs, original totals and duration are in `temp/combined-reads-phase5/`. The full phase 5 gate is pending.


The identical held-maintenance test also ran against the serialized owner in `c9d0cba1f`. Evidence commit `a8e2e704b` adds only that test and the phase 1 test-only entry barrier. The test body has LF-normalized SHA-256 `d2024f405fecaef9a89788740336ee5555fc7f91e36ff6d5263ea32f94da003c` on both commits. On the serialized owner the independent Store reader returned the committed Job, then the request actor returned `registry_busy` at the same assertion. That single execution failed in 16.199 seconds. The full JUnit SHA-256 is `cb17eb32c93afab5ba184de6178694ff0e6236a9c2e85789f3d353f5d9e1477d`. The same case passed in 3.617 seconds on `cd1a30fc3`, including its real lock and settlement checks. The historical witness stays on the evidence branch. The feature branch contains the green regression with its fix.

At 01:02 Mountain the phase had used 0.84 wall hours since 00:11:36, including approximately 0.16 hours for the phase 4 packaging correction. The full gate and its elapsed time remain outstanding. The owner audit covered 52,733 target files (63,130,739,085 bytes). The focused scratch directory was empty after the historical run.


### Decision 89 phase 5 gate · 8 December 2026

The Windows gate ran on `a157230bd0a657b79fb38352c820fe06259e4912`, which includes the reviewed phase 5 source, decision 89, its proposal and the research report. Nextest ran each of the 5,642 scheduled identities once in 1,895.730 seconds with four Cargo jobs, three test threads and zero retries. It recorded 5,640 passes and two failures across 99 active binaries. The selection covered 106 binaries and contained 87 declared ignored tests. All 104 combined-read cases passed in the batch. The workspace-default CLI/MCP case passed in 11.523 seconds, the two-member ranked set in 16.836 seconds and the held-maintenance Job observation in 3.604 seconds. The native JUnit SHA-256 is `530240907c028026d6d2a2ba5befad965a982e158c2fa7c3af2b4c235b0956b5`.

Both native failures have separate product owners. The CLI same-build replacement found a 14-byte, truncated quota reservation and an empty lease during reinstall. The reservation writer and clean-break reader match integration `9106032a6` byte for byte. The Store fix is tracked on `fix/quota-reservation-atomic` (dispatch `ctx_7fa9bd566c55`). The agent-hook failure-link test accepted a rewritten source after its bytes and modified time were restored. The evidence reader and its test also match integration, and the unit test starts no registry actor. The gate did not retain the Windows metadata needed to determine the precise recheck failure. Its owner is `fix/hook-evidence-recheck`. The first-failure and disposition receipts for both cases are in `temp/combined-reads-phase5-gate/`; the two failed-replacement fixture directories remain available for diagnosis.

Warnings-denied Clippy, repository checks, module boundaries, generated schemas, Admin asset drift and VS Code compilation passed. Help verified 361 mappings with four pending. Decision 50 packaging ran 258 tests in 15 modules, with 240 passes and 18 skips. All ten container-input inventory cases passed. Admin passed 291 with two skipped, shared UI passed 257 with one skipped, and VS Code passed 1,127 with two skipped. The signed-in account, token owner and logged-in session matched the required SID. The final audit found zero gate writers, with minimum free space of 736,119,394,304 bytes on C: and 1,952,513,208,320 bytes on D:. The gate's scratch root retains 691,091,424 bytes, including the failed replacement evidence. Commands, case identities, artifact hashes, timings and ownership checks are in `temp/combined-reads-phase5-gate/gate-complete.json` and its sibling receipts.

Phase 5 used 1.88 wall hours from 00:11:36 to 02:04:33 Mountain, including 0.85 hours before the slot request, 0.28 hours before admission and 0.75 hours in the gate. Grok reviewed the phase 5 changes in `ctx_8580bb7e0996`. The coordinator owns integration and the two defect assignments. Phase 6 owns request deadlines, independent client renewal and delivery-time Window authority.

### Failure-link evidence recheck · 8 December 2026

The Windows baseline at `9106032a6` failed 32 of 240 exact-test runs under four CPU load threads. On a failing run the rewritten test file retained its identity, size, modification time, `ChangeTime` and SHA-256. [A15 freshness](../../crates/airk-core/src/agent_assist/CONTRACT.md#decision-a15-no-change-history-freshness-from-the-file-itself) and [A73 Join and delivery](../../crates/airk-core/src/agent_assist/CONTRACT.md#join-and-delivery) support reading (a). The evidence recheck compares observed file state. A rewrite within one Windows change-time tick can pass when every observation matches. The regression verifies the original snapshot, changes an assertion in place, restores the original modification time and checks that the same-size file is refused. The contract records the observed-state limit.

The revised test passed 240 of 240 exact runs in 99.303 seconds on four logical processors with four CPU load threads and 1,135 tests filtered per run. The binary SHA-256 is `537AB9C00420BC6AACCA8D2273091922FEEAE1AAAA1CA43A6C63AD35027C96F9`. The Windows `airk-service` hook module passed all 856 selected tests in 88.776 seconds with 280 filtered and zero retries. Nextest 0.9.148 used the `ci` profile and two test threads. Formatting, scoped warnings-denied Clippy, the repository check, the 1.8.219 version check and whitespace passed.

Validation used the `wb-hook-recheck/target` directory with four Cargo jobs and incremental compilation enabled. The format and Clippy command took 129.078 seconds, the test build 57.965 seconds and the full Nextest command 91.402 seconds. The effective, default-owner and interactive Explorer SIDs matched for `TYAI\tdotn` (`S-1-5-21-3678370870-3858642417-826968105-1002`). The C: preflight observed 736,114,102,272 free bytes with 32 GiB reserved for this seat and 64 GiB in other reservations above the 150 GiB floor. The output audit checked 3,979 target entries and Cargo's global cache database, found empty scratch and found no worktree compiler or test writers. Exact commands, timing reports, source and binary identities, loop evidence and JUnit are in `wb-hook-recheck/temp/hook-recheck-validation/`. The baseline stays in `wb-hook-recheck/temp/baseline-loop.txt`. The target retains the inherited instrumented binary and is available for reuse. AIRK MCP navigation was unavailable in the worker session.

## Decision 89 phase 5 · Interrupted quota reservation publication

The same-build replacement test failed at `replace-installation --reinstall --apply`. The retained ordinary reservation contained the 14-byte prefix `{"collection":` and an empty lease. The ordinary writer streamed directly into the published name, and Store's retirement inventory tried to decode it. The descriptor-relative setup quota writer used the same ordering. Both now write and sync a separate pending file before publication. Whole-root retirement can dispose of pending files and unmatched empty leases under its existing identity and lock checks. The quota credit JSON and published names keep their existing format.

The Store and installer sweep found the following other writes.

- Quota policy and current grants already publish complete files atomically. Their scratch is now admitted as bounded opaque data by whole-root retirement.
- Store's SQLite lineage, history, vector generations, replacement collection settings and catalog backups use a private staging or database publication boundary. A later reader selects them through the published directory, database metadata or receipt after sync. Collection cleanup compares saved settings before reusing a staged copy and retries a torn copy before selecting that slot. Data-scope ownership, model defaults, calibration, and installer stage and launcher repair files already have separate partial paths or atomic publication.
- Shared model `owner.txt` and staged `set.json` can retain a partial marker. The shared-model owner lock and exact-byte checks preserve those files on refusal. Recovery belongs to that model staging and ownership protocol.
- The per-user service manager's `write_new` writes its native definition and JSON ownership receipt directly. Both are checked by the registration owner. Recovering either half of that registration requires a policy for the definition and receipt together, outside installed-runtime quota retirement.
- The activation checkpoint diagnostic output can retain a partial JSON sample. It is opt-in, advisory output with no production reader. The authoritative activation checkpoint uses atomic publication.

Windows execution matched the logged-in `TYAI\tdotn` account, SID `S-1-5-21-3678370870-3858642417-826968105-1002`, and default owner. The assigned child worktree started at `9106032a6`. AIRK MCP was unavailable. The native run used Rust 1.100.1, Nextest 0.9.148, four Cargo jobs, two Nextest threads, incremental compilation and the worktree's `target/`. Build intermediates used `target/rust-1.100.1` after the first Nextest child selected Rust 1.98.1 and the first pinned retry found incompatible intermediates. Both build failures executed zero tests.

Warnings-denied Clippy passed for Store, CLI, installer and service, including all targets and the CLI's `local-inference,test-i4-fixture` features. Formatting, whitespace, the module boundary check and `check-repo` passed. Packaging and container inputs ran 258 cases with 240 passes and 18 skips.

The focused Store run passed all three publication and recovery regressions with 801 filtered or ignored. Full Store Nextest passed 889 with five ignored. The installer and setup selection passed 436 installer cases and 109 service setup cases with 1,055 filtered or ignored. The exact same-build replacement journey passed with one selected and 20 filtered, removing the index root with both injected crash remnants. The other 20 cases in `cli_commands` passed in the combined CLI run. That run recorded 79 `combined_reads` fixture-admission refusals because the workspace scratch path was outside the fixture's approved ancestry. Native Windows Temp also refused a single preflight because its inherited ACL grants foreign mutation. The quota-owner preflight then passed from the checked `wb-quota-atomic-source-scratch/gate` sibling with the same human and existing permissions.

Per-command receipts, input hashes, test logs and JUnit are under `temp/quota-atomic/`. Cargo timing reports are under `target/cargo-timings/`. The exact same-build service image SHA-256 is `C2C209CFE57717F6DFC4BC7DEE548168209A2E73084C630F8687618B03474E54`. Full `combined_reads` passed all 104 selected cases with 12 ignored in 786.823 seconds of Nextest execution. JUnit SHA-256 is `CBBDB4C9536D5BFBBF19D03B7F106C1CA285BFB85C09C724E24DBF91EAA012D3`. The exact replacement test took 51.613 seconds and its JUnit SHA-256 is `B5590803E5ED8D53B861479D54BD8BF3656AC932C906FFF734A7403A19E15767`. The Rust files match the recorded tested hashes.

The slot 2 monitor observed minima of 728,640,561,152 free bytes on C: and 1,952,511,590,400 on D:. Peak observed volume growth on C: was 29,113,286,656 bytes against the 100 GiB allowance. The source-scratch directory was empty after validation, and no fixture or compiler process remained in the worktree. Automatic execution review blocked the cleanup command for the earlier scratch batch, which retained 3,148,795 bytes in worktree `temp/q` and two empty scratch directories. The warm target and the small diagnostics were retained. These results cover the local Windows fixtures and packaging tests.

### Torn reservations from older builds

Grok's review of `46b4bb6c4` cleared the atomic writer change and identified a remaining clean-break failure from older builds that had already exposed a partial final file. Store now classifies a bounded, unreadable `r-*` JSON record as `clean_break_reservation_invalid_json`. It reports the path on standard error and retains the opaque file in the retirement census. A companion lease still blocks retirement while held. The malformed record grants no credit or staging authority. Filesystem errors, oversized records and decoded foreign credits still refuse. The replacement receipt and quota record format are unchanged.

The new CLI journey plants the original 14 bytes under a published reservation name while the predecessor is stopped. It verifies the diagnostic, removal of the old data root, preservation of the original source, and the empty successor. The Store test also exercises a malformed record without a lease and a torn record with a live lease. All 75 focused Store cases and 100 installer cases passed, with 1,077 library cases filtered or ignored. All three `cli_commands` replacement cases passed with 19 filtered. The new 14-byte journey ran in 48.318 seconds. Formatting, warnings-denied Clippy, module boundaries, whitespace and `check-repo` passed.

The Windows shell matched the logged-in human and default owner. The run used Rust 1.100.1, incremental compilation, four Cargo jobs, the warm `target/` and its `rust-1.100.1` build directory. CLI replacement cases ran serially. Minimum observed C: free space was 730,402,603,008 bytes, above the 150 GiB floor. The build, test and fixture process owners settled. Output ownership was audited, and automatic execution review blocked removal of the remaining 789,515 bytes of generated scratch in `temp/q2`. Exact commands, source hashes, timings and JUnit are in `temp/quota-torn-legacy/`. CLI replacement JUnit SHA-256 is `825BE286D22384F2492B745C2F03C6DF3C8F39A5F75AE392BD851ECF9F093F3D`.


### 8 December 2026 · Decision 89 phase 6 · Runnable member deadlines

Core apportions the original execution time among members with both a positive count and a positive byte allowance. Their canonical index order determines quotient remainders. Each zero-work member receives zero execution time. A short parent deadline still bounds every launch, and verification retains its own budget. Native Help and the generated CLI reference explain the public meaning of `members[].allocation.deadline_ms`. The CLI parity comparison independently checks that distribution before normalizing timing.

The original phase 1 case 3 failed at 157 ms on `8cc900775` when the sole runnable member in a 32-member scope became ready at 200 ms of a 5,000 ms request. The production receiver now delivers that member. Six focused owner, timer and generated-guide tests passed in 0.787 seconds. The fixed expected arrays cover count exhaustion, byte exhaustion, an explicit per-index count, remainders, a deadline shorter than the eligible roster and the 32-member case. The previous held-allocation test still proves a genuinely late executable member is refused.

The workspace-default parity fixture now opts into the existing I4-only agent member clock for its real browser, native, CLI and MCP calls. The service request keeps its outside deadline. The test and its three-member sibling passed in 39.175 seconds with no retries. The exclusive Nextest override was removed. The command used one test thread during the lander's quiet window. The parallel phase gate and three release batches remain pending. The first focused build used a different feature graph and reached its 5 GiB local reservation margin before running a test. The corrected build reused the shipping feature graph. The original run, disk samples, exact test commands, JUnit and fixture inputs are in `temp/combined-reads-phase6/`. No test was removed.


### Phase 6 Window lifetime · 8 December 2026

A Window read now holds the original grant through delivery. Each request has its own deadline on the injected Window clock. Dropping the last hold restarts the 30-second idle period. Cancellation releases a hold even if the worker has not settled. A late worker cannot extend it beyond the original deadline. Each evidence write takes the Window owner before the existing source-delivery fences. If the original authority has already gone before the first byte, the authenticated connection can carry a fixed typed refusal. Revocation after a partial write still closes the exchange.

The Windows focused run passed 29 Window and source-delivery cases in 1.266 seconds with one test thread, four Cargo jobs and zero retries. It covered two overlapping reads past 30 seconds without W2, exact expiry after completion, cancellation and late settlement, close, release, regrant, a fenced source mutation, the real framed refusal and revocation during a partial write. The previous successful-read renewal test mixed a W2 into the observation. The replacement checks the full idle interval after completion with no intervening renewal, and a separate case checks changed grants. One earlier test build reported two test decoder type errors before execution. The corrected JUnit SHA-256 is `91b4344b1429bc46a3df85d27828c2704636a16b6deded7a283faad90118fc35`. Service Clippy with warnings denied passed after moving ownership of the hold to the outer response. Receipts are in `temp/combined-reads-phase6/`. Client renewal, member readiness and the full phase gate remain in progress.


### Phase 6 member readiness and execution · 8 December 2026

The original two-member Find witness from `4ba9f30c9` now passes with its test body unchanged. It holds both publications for 3,000 ms of a 5,000 ms request, returns the ranked evidence when they become ready and requires both deadline disclosures at 5,001 ms. The historical run on `8cc900775` failed the 3,000 ms case. The frontend now uses the original request as the watchdog while the scoped worker becomes ready. Ordinary members start their capped execution after authenticated channel admission. Find and Related start theirs after obtaining the publication reader. Existing queue bounds, cancellation, count, bytes, canonical order and authorization still apply.

The earlier pending-member test asserted a 100 ms cutoff before any publication observation on a 3,200 ms request. It now checks the original 3,200 ms watchdog at that same boundary. Separate tests check the 100 ms execution cutoff after readiness and clipping to the parent. The focused 10-test Windows selection passed once in 1.000 seconds. It includes capacities 1, 2, 3 and 8, a slow first and fast later member, report and require disclosures, the two original red witnesses and the post-readiness execution cutoff. JUnit SHA-256 is `45f53f5f215d1cbeaf38413ca171f3b4d7741b36d7365597eca984e53be274e5`. The full phase gate remains outstanding.


### Phase 6 physical Window owners · 8 December 2026

The I2 session now renews W2 on a thread independent of both reads and subscription polling. Its injected-clock test holds the original Window read and an Assistance drain open across the same ten-second tick. Four focused session cases passed in 0.376 seconds, including scope selection, renew and close, and draft acknowledgements. The native terminal owner and live console chat now start their own W2 timer as soon as they open a Window. The Case command uses that timer throughout witness preparation, execution and finish. The removed Case-only loop covered the witness body and would have duplicated W2 on the same lease.

Two native pipe tests held real M3 requests open, advanced the physical owner's timer, observed W2 on a second connection for the same Window and instance, then completed the read and W3. Both passed in 0.058 seconds. An earlier fixture build attempted to share a non-thread-safe test broker. Its corrected run exposed the synchronous W3 teardown on the test runtime thread. The final harness drives teardown from the native owner's thread and verifies its W3 frame. Receipts are in `temp/combined-reads-phase6/`; the final session and native-pipe JUnit hashes are `8fa25469a8923a568fc0b5135528b1d7319108cb687d5cdc8c4d796718f4abad` and `c132bccd1ed654e8f21e65b9288732ac7e6d6506c4dac11d4a780014d797763f`. The delegated MCP paths and separate Workbench owner lease remain under examination.



### Phase 6 Workbench and MCP client renewal · 8 December 2026

The physical Window owner sends W2 on its own ten-second timer. The terminal and editor also hold a separate Workbench owner lease. Its eight-second heartbeat can renew the negotiated owner-stdio channel while a foreground call awaits a reply. Both ends of renewal check the original host and scope generation. The evidence MCP child holds a recording relay and relies on the physical owner to renew the Window. Case completion observes the outcome of any pending W2 before recording success.

The Windows editor test held a framed I2 Workbench call open until the same session had received independent Window and owner renewals. The terminal broker test exercised a held call over the owner protocol. The evidence MCP test launched the guarded child, held its recording request, observed W2 on the original physical Window and then delivered the original evidence reply. Three transport cases passed in 1.301 seconds. Their JUnit SHA-256 is `af78a9af3c3494ef243722ccb6c17ed01620d33a8f89b36da64d44ed5580ec80`. Six client timer and failure checks passed in 1.757 seconds, including the pending Case failure. Their JUnit SHA-256 is `cbbd0559b2800d0c15d6734d05e75772b7783f7a38be4610c434ada6c6ff20cc`. These selections overlap. The fixtures advanced ticks and held requests on channels. The tests made no model calls.

Scoped warnings-denied Clippy passed for the service, kernel, frontend and airkctl. Repository, boundary, generated I2/I3 and whitespace checks passed. Commands, counts, timings and source identities are in `temp/combined-reads-phase6/`. At 02:51 Mountain, 1.79 wall hours had elapsed since phase 6 began at 01:03:44. This interval overlaps the phase 5 gate and its handoff. The phase 6 full native, packaging and surface gate and independent review remain outstanding.


### Phase 6 packaged Help · 8 December 2026

A clean build of the Admin bundle on `445cb757d` found that the shipped asset still described every set as granting whole indexes. The Help source and generated manifest already described membership predicates and the runnable-member deadline allocation. Rebuilding from that phase 6 source brings those words into the packaged Admin JavaScript and updates its content-addressed reference and integrity manifest. The sealed check matched all four files and six bundled Help tests passed. The JavaScript SHA-256 is `f39806894aa1706bbe2f1580be9ba6819dbed7e4224412cb56fc0257e39d2513`. Receipts are under `temp/combined-reads-phase6/phase6-packaged-help-*`. The full phase 6 gate still awaits the integration base with phase 5 and both separately assigned fixes.



### 8 December 2026 · Decision 89 phase 7 · Transport and Workbench selection parity

The current scorer fix already supplies the same annotation for equivalent native inputs. Phase 7 found two remaining differences downstream of that annotation. With two source indexes and a scored prefix, the shipped editor showed Alpha, Beta, Gamma where the native order was Beta, Alpha, Gamma. Its secondary list labeled a code hit from the card offset. A second fixture returned four qualified locations. The editor kept the two definitions and dropped the first use and covering test. Each witness failed once on the prior presentation or projection. The original logs are `editor-result-order-red.stdout.log` and `editor-supporting-locations-red.stdout.log` in `temp/combined-reads-phase7/`.

The browser and both editor result lists now use one presentation of the native score positions. Passage scores address the original ranking. Code scores address the exact result pointers, so a supporting location between two definitions cannot change a definition's displayed ordinary rank. Returning to ordinary order reuses the read, with its original metadata, members and cursor. Both hosts use the same native Find location decoder for definitions, first uses and covering tests. The editor discloses an unverified location as partial coverage on its member. A qualified read still supplies the source, publication and Project IDs. The editor's general pointer walker had one caller, now replaced by the shared member-specific decoder. No tests were removed. Existing expectations for the two-definition fixture now include its two first-use rows.

Five native cases passed in 70.765 seconds using source-matched client and console images, four Cargo jobs, one test thread and zero retries. They exercised the nine CLI expectations, I2/I3/CLI/MCP Find including scoring settings, a ranked set with overlapping memberships, project record browsing, and the v3 project transfer. The transfer fixture reopened a retained decision 88 file-change event in the second index, matched its portable bytes through the owner and Admin, and checked that a narrower selection omitted the event. The JUnit SHA-256 is `76a9b62e2b9cb092f21f53e8d5a9bb8a4406a7cd01e26950ad5e287190a0a70c`.

The browser and shipped editor DOM order comparisons passed 2/2. The focused host and projection selection passed 70/70. The final editor selection passed 49/49, including refusal of a crossed member pointer and the complete raw receipt through both order changes. These selections overlap. An intermediate editor check loaded TypeScript output before the ship bundler had embedded the webview constants. The original failure reported `EDITOR_STYLE is not defined`; the final run loaded the shipped bundle. Admin and editor type checks, the sealed Admin asset check, all ten container input checks, repository and boundary checks passed. The individual receipts and red runs are in `temp/combined-reads-phase7/`. The full phase 6 gate has priority, and the full phase 7 gate and external review remain pending.


Warnings-denied Clippy passed for the native combined-read test target in 50.95 seconds. Focused work through 03:14 Mountain took 0.34 wall hours from 02:53:51, while the lander held the phase 6 base. Time for the independent review and full gates is still outstanding.

### 8 December 2026 · Decision 89 · Combined gate for phases 6 and 7

The Windows gate ran on `40af85ba3a7b199b142deb73c05fc20039d13eb6`, replayed onto `114518a06c2b6cada4d87bc2df05dceabca11193` after the hook-evidence and quota-reservation fixes. This source includes the phase 6 Help seal and the phase 7 transport and selection changes. Grok reviewed phases 6 and 7 in `ctx_c43b31ed9a86` and `ctx_50d1ed19b7b5`.

Nextest executed all 5,664 selected identities once. All passed in 1,821.790 seconds, including all 104 combined-read identities. The selection included 106 binaries, 99 with active identities, and 87 ignored cases. All 46 results from the overlapping focused phase 6 and 7 selections were accounted for. Four Cargo jobs and three test threads used the exclusive warm target with incremental compilation. The JUnit SHA-256 is `faad6b50fb7286c7c2260a0e950c038d0cd2943bba82ad9ffcb56bafeae8569a`. This gate used zero retries and zero solo reruns.

Warnings-denied Clippy passed for all targets of the 13 selected crates. The 15 decision 50 packaging modules passed 240 checks and skipped 18, including coverage of all ten container input checks. Admin passed 291 and skipped two, shared UI passed 257 and skipped one, and the desktop editor passed 1,129 and skipped two. The sealed Admin asset check and editor compilation passed. Commands, inventories, timings, hashes and the disk and owner audits are in `temp/combined-reads-phase67-gate/gate-complete.json` and its sibling receipts. The process audit found zero owned writers. The gate took 0.748 wall hours, or 0.822 hours including the replay and admission. Peak observed additional C: usage was 3,143,102,464 bytes. The 3,726,215 bytes of gate scratch remain for coordinator cleanup after the shell policy blocked recursive removal. The three full-workspace proof runs and installed candidate gate remain outstanding.

### 8 December 2026 · Decision 89 · Policy review during a maintenance turn

The phase 6 and 7 landing on `0ae260021` refused a native retirement draft in `post_p14_policy_bearing_missing_storage_settles_without_losing_policy` after 18.058 seconds. The original log is `wb-integ/temp/decision-89-phase-67-landing/native-full.log`, line 296. W2 receipt `fedc3453709a2634210c06beb5566e72/7257c38daf894a975c2b52a6a2e0749f.json` records a new responding service 3,084 ms after the old Window's acknowledgement against a 30,000 ms TTL. The same test passed in 27.343 seconds in the author's gate with two expected instance changes. The fixture pins W2 to its issuing service. After the deliberate restart it asks the current service for a fresh registry request epoch and reads the current catalog revision before drafting retirement. The persistent registry namespace survives a service restart.

Phase 5 allowed the metadata actor to send a source mutation draft to a query-only saved connection while maintenance held the writable registry. The draft's Store preview takes an immediate write transaction and exercises the exact mutation inside a rolled-back savepoint. Applying that preview to a query-only connection produces `invalid_registry_request`. With the writable owner held and the committed view stable, the real mailbox reproduced the exact response in 1.392 seconds on the landing code. An initial threaded probe passed and could not establish which dispatch path ran. The historical log recorded the refusal but omitted the dispatch path. The deterministic reproduction supplied the missing distinction. This path runs before any Window delivery check.

The service now explicitly lists operations that a query-only connection can serve. The original source draft waits in the mailbox for its writable owner and keeps the same selection, key, revision and reply deadline. The regression submits a later policy status during maintenance and requires it to complete, then checks that the original retirement preview succeeds without changing the catalog, registration or durable receipts. The existing busy, effect and delivery contracts still apply. No wire or persisted format changed.

The three focused CLI recovery cases passed in 104.789 seconds with four Cargo jobs, one test thread and zero retries. The original policy-bearing case passed in 28.428 seconds. Their JUnit SHA-256 is `c0cfa17d06665c6872d9ef197615665c2faef2564f021c7628bddba99ef7dd65`. The deterministic red JUnit SHA-256 is `a1beb3753bb5bb594f6863f531f3c30cbab219a8b943fa20d8c3109efb783f20`. A first Clippy pass found an unused import. After removing it, warnings-denied Clippy passed for the service library and test targets. Ten container-input checks passed. The original commands, filtered counts, input hashes, timings and disk samples are under `temp/combined-reads-policy-draft/`.

On the final source the three service owner cases passed in 4.924 seconds, including the new case in 1.412 seconds. JUnit SHA-256 is `3b1c8690a1b9f82b568baf126e2067aa4ab6661efca0a07fc17fc6f2d1305cd0`. The focused validation window from 05:18:52 through 05:30 Mountain took 0.19 hours. A fresh grouped landing, the three unchanged load runs and the installed candidate remain outstanding.


### Decision 89 phase 8 focused evidence, 8 December 2026

The quiet phase 3 family run started at 22:15:56.921 Mountain on 7 December. Its first saved CLI mismatch was Code Facts at 22:16:49.335. All 17 successful CLI deliveries with a corresponding native refusal named the same service incarnation, `674d488094bd55dbc4877b9d65daf596`. The final partial Status comparison at 22:17:03.556 carried two error envelopes. The native adapter had retained its original Window across the matrix. The CLI could replace its Window after any W2 error. Neither the original W2 refusal nor the original Window's issuer was saved. Closing that Window reproduces the divergence. Its actual first invalidating event cannot be recovered from the artifacts. The integration receipt is `wb-integ/temp/decision-89-phase-3-landing/native-full.log`.

The 1.8.215 and phase 2 logs place the `post_p14_default_project_union_preserves_healthy_member_after_source_ancestor_loss` failure at the **fixed old Window read after physical retirement**. Its W2 returned `window_unknown` before M3. An inventory of 113 distinct pre-phase-8 W2 receipts, 46 from integration and 67 from this checkout, contains 87 `service_instance_changed`, ten `window_unknown`, eight wrong leases and eight transport errors. These counts include deliberately injected refusals. Eight receipts name this ancestor-loss test. Seven show a different answering incarnation, including an early `window_unknown` at 2,893 ms. The eighth omitted the answering incarnation. All eight started 2,662–2,936 ms after a fixture acknowledgement against a 30,000 ms TTL. They reproduce the separate, expected cold restart in the middle of the same test. They do not establish expiry at its later retirement assertion. The quiet family run had no recorded restart. Both fixtures lacked independent upkeep for a fixed lease. The available receipts cannot establish that the two historical failures had the same trigger. The raw receipts and their hashes are indexed in `temp/combined-reads-phase8/renewal-investigation.json`.

The controlled-clock service case runs the real W2 dispatcher against an idle and a periodically renewed Window. At 40 s the idle Window returns `window_unknown`. The owned Window keeps its original W4 grant sequence. A separate paused-clock fixture test delivers the foreground result only after its outstanding W2 settles and preserves an injected W2 refusal. The source-loss cases now check the actual old and new service issuers and exact first W2 refusal at restart. They keep the original lease active while applying retirement, observing the Store's removal record and checking the native and CLI stale-scope refusals. Every W2 refusal records whether it came from the cached session, fixed reader or lease owner. The family and union comparisons hold a single Window through both native and CLI calls.

One two-index publication supplies seven scripted Find observations through direct native dispatch and an SDK-framed MCP connection. Independent assertions cover the two complete publications, the unqueried member, a member deadline in Report and Require, limited source verification, refusal of the scope and loss of the originating publication. The test compares full envelopes and native arguments and observes cancellation at the admitted reader on both routes. A directory change wakes each live startup, Job or retirement observer to check its own native result under its original deadline. The real cold service, 32-member count-budget, source-loss, and cross-surface family cases retain their original test identities and assertions. No test was removed.

Fourteen focused tests passed in 163.361 s with four Cargo jobs, one test thread and zero retries. The frozen public-adapter test took 0.509 s. JUnit SHA-256 was `e9df1f1e13d9ddb62c2d9190a8187c204835d89fc3991abf25be321924265503`. Ten container-input tests passed. Targeted warnings-denied Clippy, repository and boundary checks passed. An intermediate run exposed MCP's explicit full-mode default in the script. Both adapters now receive the same explicit argument. The earlier compiler diagnostics and every run are retained under `temp/combined-reads-phase8/`. Verified identity and default owner were `TYAI\tdotn`, SID ending in `1002`. Measured phase 8 work from 03:26 through the 03:49 gate handoff took 0.38 hours. External review, the full phase gate and the three release-proof batches remain outstanding.

### 8 December 2026 · Decision 89 phase 8 · Source retirement waits

Following Grok review `ctx_9d35a816d2c7`, four more source-retirement loops now subscribe to the fixture control directory before applying the retirement. Each notification wakes the loop to check the exact binding's durable Store removal record. Each loop retains its original 90-second deadline. The ancestor-loss, individual-file and shared-root cases still read the healthy member during cleanup. This removes the four 25 ms and 100 ms sleep polls in `deleted_source_recovery.rs`. All original cases and assertions remain.

Six affected Nextest identities passed in 210.871 seconds with four Cargo jobs, one test thread and zero retries. They covered fresh-subset retirement, individual-file loss, missing storage on a shared root and all three ancestor-loss variants. The selection skipped 112 other identities. Warnings-denied Clippy passed for the changed test target in 42.48 seconds. Receipts under `temp/combined-reads-phase8/retirement-events-*` identify base `1f8080303`, tested file blob `4ebf986e7c1e6ec447d15802f3bb7faf1774ad07` and JUnit SHA-256 `b891b7fa39255eb69b7e0559948b30ae5ea2749074947b68bd0141bb1143b939`. The follow-up through focused validation took 0.10 wall hours. The full phase 8 gate and three phase 9 load runs remain outstanding.
