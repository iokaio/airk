# AIRK: what is worth keeping, and what to do with it

*Grok analysis, 1 December 2026. Branch `feat/bearing` at `cf08ab12`, AIRK source version 1.8.211. Not committed.*

This is a read-only review. I read the README, `AGENTS.md`, the `docs/` tree (mainly `docs/history/campaigns/bearing/`, `docs/history/campaigns/arbiter/`, `architecture*`, `decisions/`, `mcp.md`, `vscode-extension.md`) and the commit history from 20 October to 1 December 2026, which is 2,187 commits. I checked a few claims against the source with file greps on the checkout. I did **not** build the code, run tests or install anything, so build health and runtime behavior are unverified (see §8).

---

## 1. Executive summary

1. **AIRK started as a capable local code index, and most of its value is still there.** The core is a Rust service with 57 tree-sitter grammars, SQLite FTS5 lexical search, DiskANN vectors, bundled MiniLM embeddings, scoped MCP reads, and a VS Code extension that registers it as an MCP server. The rest of the project depends on it.
2. **Each campaign after the index produced a negative or null result, and each was replaced by a narrower one.** In order: Arbiter local-LLM answers (0 correct finishes), Gather Context (0 to 2 of 20), then hooks plus a session map (about 8% cheaper with correctness unchanged), then Bearing's 52 cases. In the Bearing actor study, **0 Bearing facts reached the agent in 36 sessions**. Bearing has since been narrowed to one "failure link" fact.
3. **The measured wins are small, real and cheap to reproduce, and none of them needs a model.** They are a session-start repository map (−8.3% cost over 144 sessions), concise test output (−16% cost per session), and knowing which tests cover an edit. Covering tests on their own added nothing over the map on the tasks studied.
4. **The process now costs more than the product.** Over the last 3 days, 572 of 838 commits touched only docs and ledgers. `docs/history/campaigns/bearing/ledger.md` is 366 KB and `docs/history/campaigns/simplify/one-process-ledger.md` is 2 MB. Four to six AI agent "seats" are coordinated through dispatch packets, and seats have run out of quota or been stopped for not following instructions. The codebase is about 1.6 M lines (875 K Rust, 613 K Python) after 7 weeks. No single person can review that, and the reliability of most of it is unproven.
5. **The best repurposing is a lean product, not a new research program.** The candidate is a local code index plus MCP server plus a few deterministic agent hooks (repository map, covering tests, quiet test output), packaged for everyday VS Code and Copilot, Claude Code and Codex users. Large parts would be frozen or deleted: Arbiter, CUDA, FP16, model training, Bearing cases, the qualification apparatus and most ledgers.

---

## 2. What the project is

- **Service (`airk`, Rust, edition 2024, `Cargo.toml` v1.8.211).** One resident per-user process. It handles ignore-aware discovery, 57 tree-sitter grammars (`crates/airk-ingest`), and content-addressed storage in SQLite with FTS5, postings and a fact/relationship graph (`crates/airk-store`). It also has DiskANN vectors and ONNX MiniLM inference (`crates/airk-retrieval`, `airk-kernel`), MCP over Streamable HTTP on `127.0.0.1` (`crates/airk-mcp`, `rmcp =3.9.0`), and a local HTTP API. It runs per-project worker owners with bounded admission and quarantine (`crates/airk-service/src/service_runtime`, 134 K LOC).
- **CLI (`airk`, alias `rk`).** All user commands go through it: `status`, `search`, `index`, `tools call`, `agents connect|repair|hooks status`, and `service start|stop`. It talks to the service over owner-checked named pipes or Unix sockets (`crates/airk-ipc`).
- **VS Code extension (`packages/vscode`, 1.8.211, engine `^1.140.0`).** About 47 K lines of TypeScript, 20 commands, two webviews (**AIRK Explorer**, **AIRK Workbench**). It calls `vscode.lm.registerMcpServerDefinitionProvider('airk.collections', …)` (`serviceExtension.ts:418`). Since split phase 6 it installs nothing native: it finds the service, verifies `airk`'s signature, and reaches the service through `airk session`. Management screens moved to a browser Admin UI (`packages/admin`, `packages/ui`).
- **Installers and tooling.** Windows, macOS and Linux installers (`crates/airk-installer`, `installers/`), signing (`scripts/sign-native.py`, `ci-windows-sign.py`, `ci-macos-sign.py`), and 9 GitHub workflows (`ci`, `dco`, `dependency-audit`, `qualification`, `extension-release`, `github-release`, `macos-signing`, `release-tag`, `downloads`). Supply-chain reviews live in `supply-chain/` and `deny.toml`. A crate-boundary checker lives at `scripts/dev/boundary_check.py`.
- **History.** First commit 2026-10-13, 2,311 commits in total, all by one author (agent-driven). The last public tag is `v1.8.7`, plus `models-1.8.201`. Everything since then, 1.8.8 to 1.8.211, is an unpublished candidate. "1.9.0 is reserved for final delivery."

---

## 3. Six weeks of history: what each campaign tried and what it found

Commits per day rise from under 10 in late October to 126 (11 Nov), 154 (20 Nov), 230 (29 Nov) and **491 (30 Nov)**.

| Period | Campaign (branch) | What it tried | Outcome (source) |
|---|---|---|---|
| 13 Oct to early Nov | Kernel, 1.2 to 1.8.7 (`main`) | Local index, FTS5 replacing Tantivy (ADR 001), DiskANN, MiniLM INT8 (1.6.0, `5e0b8b3b`), Explorer UI, MCP | Shipped tags up to `v1.8.7`. This is the durable asset. |
| about 9 to 20 Nov | Split and simplify (`feat/split`, `feat/advanced-split`, `feat/simplify`) | Split `airk` (service) from `airk` (CLI), one resident process, native Admin, removal of the loopback CA and token (U110, local trust plan C) | Real simplification of the topology. It left a 2 MB ledger and many "historical" README notices. |
| 15 to 26 Nov | Arbiter (`feat/arbiter-final`) | Local Qwen3 reranker plus 1.7B/4B "Context" models, an `answer` tool, Windows CUDA, FP16 export, static ONNX runtime builds | **0 of 20 correct finishes** for every model arm (`c347dd7a`). The Large model was retired (`360178c5`). Search first-reply coverage went from 14 to 20 of 113 notes. Complete-evidence delivery still gave 2 of 20 (`docs/history/campaigns/arbiter/README.md` §3 to §7). |
| 27 to 28 Nov | "Back to Rust" (`docs/history/campaigns/arbiter/back-to-rust.md`) | Measure what agents actually spend effort on (Egret, Firefly, Gecko series) | Verification is 37 to 52% of coding cost. Concise test output cut cost 16%. A hand-made map cut cost 8.3% with correctness unchanged. Covering tests added nothing over the map. Unaided Sonnet was already correct on most tasks. |
| 28 to 29 Nov | Hooks, map and two tools (phases 0 to 7) | Session-start map, covering-test hook, `find_code` and `related_code` plus `airk_help` replacing seven tools, Claude Code, Codex and Copilot hook installers | Heron part 2: small map 19/22 against default map 18/22, which is noise. Delivery to sub-agents is unreliable, and VS Code hook delivery is unverified (README). |
| 29 Nov to now | **Bearing** (`feat/bearing`) | 52 "verified fact" cases (generated-file owner, glossary, receipts and so on), behind prompt detectors and a shared intent layer, built by 4 to 6 parallel AI seats | **The actor study delivered 0 Bearing facts in 36 S1 sessions** (`docs/history/campaigns/bearing/reports/actor-study-2026-12-01.md`). The plan was revised to one fact, the "failure link" (`revised-impl-plan.md`). |

### 3.1 The current campaign and why we assume it misses

Bearing's revised goal is to tell the agent, after a test fails following an edit, which failing test references the symbol it just changed. Phase 1 counted openings in **22 of 111** past control sessions (`analysis/phase1-opportunity-count.md`). The Rust join landed (`a68c5f6a` to `aed60015`), and the C# and Python joins are being added now (`cf08ab12`).

The ledger's own evidence supports the doubt:

- **The opportunity is narrow and late.** It appears only after an edit and a failing run, in about 20% of sessions across 7 of 30 tasks. The agent already holds the failure output at that point, and the fact adds a "this test references what you changed" link, which a capable agent usually infers from the stack trace. Back-to-Rust itself found that unaided agents "mostly found and ran the right tests already". Covering-test facts added no measurable value in Gecko.
- **The earlier, broader version reached the agent 0 times.** The causes were a task/profile freeze error, narrow prompt and evidence gates, a 50 ms probe that expired, and an EOF off-by-one in 287 of 433 reads (`analysis/bearing-analysis.md` §2). The narrowed version still needs per-language join proofs (Rust done, C# and Python in progress), shadow audits, a pilot and a powered comparison before any claim.
- **The effect size will be hard to measure.** Single-run grade differences were "within the variation expected" (S1 19 pass against S0 16, all attributed to ordinary AIRK). Sonnet is already correct on most tasks, so the only remaining gain is cost, and the map already captures about 8%.
- **The process overhead is large.** In the last 3 days, 572 of 838 commits were docs- or ledger-only, with 201 K lines inserted. The Bearing case code is frozen at more than 62 K nonblank lines (`crates/airk-service/src/service_runtime/agent_hooks`, about 80 K LOC). A $300 to $370 paid-study budget sits on top of the seat subscriptions.

**Caveat:** the failure-link idea is not unreasonable, and it fails closed. It is simply a small effect with a high cost of proof.

---

## 4. Inventory of value

Maturity scale: **Proven** means shipped in a tag or measured in a paid study. **Built** means the code and tests exist but there is no installed or public qualification. **Experimental** means research only.

### 4.1 Service

| Asset | Where | Maturity and evidence | Why it matters |
|---|---|---|---|
| Multi-language ingest (57 tree-sitter grammars, document extraction, PDF in an isolated child, ignore-aware discovery, chunking) | `crates/airk-ingest`, `docs/v2-*`, `docs/product/indexing/formats.md` | Built and partly proven (ingest existed in shipped tags). Per-language extraction quality is not documented in one place. | Broad coverage few local tools match, from COBOL and VHDL to Razor and Solidity |
| Storage: content-addressed sources, SQLite FTS5, postings, facts and relationship graph, quotas, relocation, recovery | `crates/airk-store` (156 K LOC) | Built and partly proven. Pins a rusqlite git rev for a Windows UNC fix (`Cargo.toml`). | Fully local and rebuildable. Source files stay authoritative (ADR 001). |
| Hybrid retrieval: FTS5 plus DiskANN plus bundled MiniLM INT8 (ONNX, static runtime) | `crates/airk-retrieval`, `airk-kernel`, `docs/architecture/service/service-retrieval.md` | Proven since 1.6.0 (`5e0b8b3b`). Arbiter showed ranking plus packing can still lose the essential evidence (14 to 20 of 113 notes in the first reply). | A good candidate generator. It does not answer questions by itself. |
| Scoped MCP read surface: `find_code`, `related_code`, `airk_help`, `list_scopes`, per-call `index_ids` / `index_set_ids` / `workspace`, `limit_per_index`, structured read failures | `crates/airk-mcp`, `crates/airk-kernel/src/agent_assist/{find,related}.rs`, `docs/product/interfaces/mcp.md` | Built. The tool names are present in the source (grep: `find_code` 54 refs, `related_code` 14, `airk_help` 49). The two-tool catalog is unpublished. | Small tool catalog: back-to-rust found that the seven-tool catalog plus skill alone cost about 12.9 K tokens per session |
| Session map generator (repository map at session start, sub-agent start and after compaction) | `crates/airk-core/src/agent_assist`, `crates/airk-service/.../agent_hooks`, commit "Phase 3: the session map…" (28 Nov) | **Proven in a paid study** (Gecko hand-made map −8.3% cost, 144 sessions; the built map matched in Heron) | **The single best-evidenced agent feature** |
| Covering-test lookup plus exact narrow test command (Cargo, `dotnet test`, pytest; some `go test` handling) | `agent_hooks`, `crates/airkctl/src/hook/command_result` | Built. Its value **over the map** was not shown (Gecko). The first-read delivery replay worked (201 bytes, `IssueRegressionTests.cs:123`). | Useful as a tool or command that people and agents call, rather than as an unprompted hook |
| Test-runner receipt parsing (Cargo, VSTest, pytest failure lists) | `crates/airk-core/src/agent_assist/receipt*`, `crates/airkctl/src/hook/command_result` | Built. A parser gap was noted for Cargo build-lock and preludes (`phase2-route-proof.md`). | The basis for quiet test output |
| Service robustness: bounded admission, per-project owners, quarantine, no replay of uncertain mutations, watcher, quotas | `crates/airk-service`, `airk-supervisor`, `airk-process`, `docs/architecture/process-model.md` | Built and heavily tested (about 7,100 `#[test]` attributes across crates) | Good engineering, but heavier than an everyday tool needs |

### 4.2 VS Code extension

| Asset | Where | Maturity | Notes |
|---|---|---|---|
| MCP server definition provider (VS Code and Copilot discover AIRK with no JSON editing) | `packages/vscode/src/serviceExtension.ts:418` | Built and in use | The most valuable editor integration point, and small |
| Explorer webview: Overview, Search, Indexes, Activity, Agents, Service, Help | `explorerController.ts`, `packages/ui` | Built | A unified surface is shared with the browser Admin |
| Workbench: search-selection, sessions, strategies | `workbenchView.ts`, `workbenchWebview/` | Built | Mostly a developer and evidence tool. Unclear everyday value. |
| Agent connect, repair and manual-entry flows (Claude, Codex, VS Code) | `airk agents …`, `docs/product/setup/agent-integration.md` | Built | Writing other tools' configuration files is real user value, but brittle as clients change |
| Signature-verified `airk` handshake, per-window session, window scope | `src/airkctl/session.ts`, `features/windowScope.ts` | Built. Window-scope reads (W4) are "not yet". | Sound security posture |
| Generated contracts (`src/generated/*.d.ts` from `packages/contracts-gen`) | | Built | Keeps the TypeScript and Rust wire formats aligned |

### 4.3 Architecture and tooling

- **Clean crate boundaries with an enforced checker** (`docs/architecture/architecture.md`, `scripts/dev/boundary_check.py`, `boundary-exceptions.json`). This is reusable discipline.
- **Per-component `CONTRACT.md` files** state the interface, owned state, invariants and test command. They are good for agent-driven development, though many have grown very long.
- **Installer, signing and release pipeline for Windows, macOS and Linux**, with portable mode, silent install and resume (`crates/airk-installer`, `scripts/build-local-service-installer.py`, workflows). This is hard-won and valuable for any native product.
- **Supply-chain hygiene**: `deny.toml`, `supply-chain/reviews/*`, dependency-audit workflow, DCO.
- **Agent study harness**: `scripts/bearing-study`, `scripts/arbiter-answer-eval`, `scripts/bearing-adversarial`. It covers paired arms, blind judges, cost receipts, hidden checks and harm scans. It is a reusable evaluation asset for any agent-tooling change. The method (frozen tasks, S0/S1 digests, blind grading) is better than the conclusions the project has been able to draw with it so far.
- **Client hook adapters for Claude Code, Codex and Copilot CLI**, with documented delivery limits (`docs/history/campaigns/arbiter/agent-hooks*.md`, `knownissues.md`). This knowledge of what each host actually delivers is scarce and goes stale quickly.

---

## 5. Repurposing opportunities (honest feasibility)

Effort is a rough estimate for one focused developer with agents, assuming the code builds.

| # | Opportunity | Audience | Evidence | Effort | Main risks |
|---|---|---|---|---|---|
| A | **"AIRK Lite": local code index plus 3-tool MCP server for VS Code, Copilot, Claude Code and Codex.** Keep ingest, store, retrieval, the MCP reads, the MCP definition provider and `rk agents connect`. Drop Arbiter, Workbench and Bearing. | Both | The kernel shipped through 1.8.7. Two small tools cost less context. | 2 to 4 weeks to strip, build, package and publish | Crowded space (Copilot workspace index, Cursor, Sourcegraph, Serena and similar). Users need a concrete reason, such as offline use, privacy or multi-repo index sets. Do not promise better answers. Arbiter showed retrieval alone does not finish tasks. |
| B | **Session map as a standalone feature** (hook or MCP resource): a short repository map with test commands per project | AI agent users | **Best evidence:** −8.3% cost, correctness unchanged, 13 of 16 tasks cheaper (Gecko) | 1 to 2 weeks on top of A | The gain is modest. Sub-agent and VS Code delivery are unverified. Map quality depends on project conventions. |
| C | **Quiet test runner (MCP tool or CLI wrapper)**: run Cargo, dotnet or pytest, return a few lines on pass and full detail on failure, and optionally run only the covering tests | Both | −16% cost per session (Firefly). Passing-run output went from 7,184 to 442 bytes. 27 of 93 runs ran everything. | 1 to 2 weeks (the receipt parsers already exist) | The measurement came from a study harness tool, not the product. Many runners are unsupported (no jest, vitest or JUnit). Must fail open to the full output. |
| D | **"Which tests cover this?"** as an on-demand tool, command or CodeLens instead of an unprompted hook | Both, including humans in VS Code | Built. Unprompted delivery showed no gain. On-demand value is unmeasured. | 1 to 2 weeks | Precision across languages. Shared-name references such as `Dispose` are a known false-link class. |
| E | **Agent configuration manager**: connect, repair and remove MCP entries and hooks for Claude, Codex and Copilot | Both | Built (`airk agents`) | Small if kept within A | Client file formats change often, so maintenance is ongoing |
| F | **Agent-tooling evaluation kit** (paired arms, blind grading, cost receipts) as an internal or open-source harness | Tool builders | Used across more than 400 paid sessions | 1 to 2 weeks to extract | Niche. Paid-API cost and data-disclosure rules apply. |
| G | **Failure link (current Bearing)**: keep it as an off-by-default experiment only if it costs nothing to keep | Agents | 22 of 111 openings, no outcome yet | — | Do not market it |

**Not recommended for revival:** the local LLM answer loop (Arbiter or Gather Context), CUDA and FP16 builds, model fine-tuning (`tools/parser-train`, `tools/retrieval-train`, `feat/finetuning`), and the 40 prompt-gated Bearing cases. Each has recorded negative results and a large maintenance surface.

---

## 6. What to drop or not rely on

- **Claims in README and release notes.** The README is 74 KB of layered "historical checkpoint" notices, and much of it describes candidate or qualification state rather than user-facing behavior. Treat the docs as a lab notebook. `docs/architecture/architecture.md` itself says it is a "historical reference" with the current guide elsewhere.
- **Ledgers as the source of truth**: `docs/history/campaigns/simplify/one-process-ledger.md` (2 MB), `docs/history/campaigns/bearing/ledger.md` (366 KB), `docs/research/implementation-v190.md` (375 KB). They record a great deal but are impractical to navigate. The source and its `CONTRACT.md` files are more reliable.
- **Arbiter, CUDA and FP16 code and scripts**: `scripts/arbiter*` (about 445 K Python LOC plus 57 K eval), `crates/*/src/arbiter` (about 89 K Rust LOC), `scripts/cuda-*`, `static-onnx-*`. These should be frozen on a tag and removed from a lean product.
- **Bearing case code**: `crates/airk-service/src/service_runtime/agent_hooks` (about 80 K LOC), whose 40 cases are already frozen by the revised plan.
- **The "qualification" vocabulary and gates** (sealed candidates, receipts, digests). Rigor is good, but at this scale it has displaced shipping. There have been no public releases since `v1.8.7`.
- **Unauthenticated loopback MCP (U110).** Any local process can read every index. This is acceptable for a dev tool, but it needs a clear statement, and possibly an opt-in token, before broad distribution.
- **Multi-seat AI orchestration as a delivery method.** The ledger records quota exhaustion and seats being stopped for ignoring instructions (ledger lines around 1936 to 2175).

---

## 7. Open questions and decisions for you

1. **Base for a lean product**: `main` at `v1.8.7`, which is public and simpler but predates the split and token removal, or a trimmed `feat/arbiter-final` or `feat/bearing`, which has the split, the two-tool catalog, map hooks and agent connect?
2. **Which differentiator to lead with**: offline and private multi-repo search, cheaper agent sessions (map plus quiet tests), or test intelligence for humans in VS Code? Each implies a different minimal product.
3. **Stop the Bearing paid studies now, or let the failure-link pilot finish** under its own stop gates as a free byproduct?
4. **Keep MiniLM and vectors at all?** Lexical plus structural facts may carry most of the value, and dropping ONNX would shrink installers, signing and the native runtime greatly. This is unmeasured.
5. **Scope of native ceremony**: keep signed installers and a service for everyday users, or ship a single binary started by the extension?
6. **Docs reset**: archive the ledgers and historical notices into `docs/history/` and write a short README for the new scope?
7. **How to re-verify the measured wins** (map −8%, quiet tests −16%) on the trimmed product before claiming them publicly.

---

## 8. What I could not verify

- **Build and test health.** I did not run `cargo build` or `cargo test`, the extension tests, or CI. Remote CI status was not checked.
- **Installed behavior** of the service, the extension or the hooks in VS Code.
- **Paid-study numbers.** They are taken from the docs. The private receipts live outside the repo (`artifacts/…`, coordinator workspace).
- **Extraction quality** per language, and performance on large repositories.
- **The size of the cut.** Whether removing Arbiter and Bearing code is as separable as the crate boundaries suggest. `airk-kernel`, `airk-core` and `airk-retrieval` each have arbiter modules that other code may depend on.

## Key references

- Campaign: `docs/history/campaigns/bearing/charter.md`, `revised-impl-plan.md`, `reports/actor-study-2026-12-01.md`, `analysis/bearing-analysis.md`, `analysis/phase1-opportunity-count.md`, `analysis/phase2-route-proof.md`, `ledger.md`
- Prior campaigns: `docs/history/campaigns/arbiter/README.md` (history §1 to §7), `docs/history/campaigns/arbiter/back-to-rust.md` §1, §5.7 to §5.11, `docs/history/campaigns/arbiter/knownissues.md`
- Architecture: `docs/architecture/architecture.md`, `docs/architecture/airk-architecture.md`, `docs/architecture/decisions/001-*.md`, `docs/product/interfaces/mcp.md`, `docs/product/setup/vscode-extension.md`, `docs/product/setup/agent-integration.md`
- Commits: `5e0b8b3b` (MiniLM, 1.6.0), `c347dd7a` (0/20 model gate), `360178c5` (Large retired), `26fbdc93` (needs and anchors), `a68c5f6a` to `aed60015` (Rust failure-link join), `cf08ab12` (HEAD, C# and Python joins)
