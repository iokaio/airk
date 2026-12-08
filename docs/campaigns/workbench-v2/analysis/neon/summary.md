# AIRK Six-Week Analysis & Asset Catalog

**Date:** 1 December 2026
**Audited branch & revision:** `feat/bearing` @ `cf08ab12` (source version `1.8.211`; last public `main` release: `v1.8.7` @ `0dbd2f07`, 2 November 2026)
**Scope:** Six weeks of git history (`2026-10-20` through `2026-12-01`, **2,233 commits**), all 19 Rust crates, the VS Code extension, the embedded Admin & shared UI packages, contract generation, installers, CI/signing, and developer tooling.
**Working assumption:** As requested, this analysis treats the ongoing Bearing campaign (and the preceding Arbiter local-LLM / Gather Context campaigns) as missing their mark, and focuses on cataloging what is genuinely valuable, what is dead weight or liability, what promises must not be made, and how the durable assets can be repurposed for everyday VS Code users and AI coding agent users.

---

## 1. Executive Summary

Over the last six weeks, AIRK accumulated **2,233 commits** across five major waves without shipping a single public release after `v1.8.7` (2 November 2026). Today the repository contains **875,322 physical LOC of Rust**, **50,980 LOC in the VS Code extension**, **38,078 LOC across Admin/UI packages**, **10,462 LOC in generated contract schemas**, and **3,076,796 LOC in `scripts/`** (nearly all of it Arbiter research/export/rescue scripts).

The central finding of this audit is a stark structural split:

1. **Nearly one-third of the Rust codebase and 95%+ of `scripts/` is speculative campaign baggage that failed its own evidence gates.**
   - **Arbiter / Focus / Answer (local LLM & reranker stack):** **167,619 Rust LOC (19.1%)** + **10,823 LOC of TS/JSON contracts** + **~2.95M LOC in `scripts/arbiter*` and `tools/retrieval-train`**. Across one-turn and multi-round loop evaluations (260+ judged sessions), Answer produced **0 correct finishes**. Even when the harness guaranteed 100% of all 113 required passages in Sol's first reply, Sol finished only **2/20** tasks.
   - **Bearing (`agent_hooks/` + `agent_assist/`):** **105,487 Rust LOC (12.1%)** — including 82,833 LOC of hook resolvers, 7,424 LOC of brittle prompt-regex classifiers over 46 hardcoded intents, 172 settings keys, and 1.83 MB of adversarial TOMLs. In the 1 December paid study ($32.66), Bearing delivered **0 Bearing additions across 36 sessions**.
   - Together, **Arbiter + Bearing = 273,106 Rust LOC (31.2% of Rust)** — nearly **2x the size of AIRK's entire core indexing, storage, and retrieval engine (~160,000 LOC)**.

2. **Underneath the campaign debris sits a genuinely rare, high-craft local engine.**
   - **`airk-ingest` (42.2k LOC):** 56 pinned Tree-sitter grammars (32 general + 15 specialist languages), zero-runtime-dependency in-memory Office extraction (DOCX, XLSX, PPTX), process-isolated PDF extraction (+ optional Tesseract OCR), Markdown/MDX/Jupyter/Vue/Svelte/Razor, and 17 repository/infra schemas (Terraform, Dockerfile, Kubernetes, OpenAPI, MSBuild, CMake, GitHub Actions, Protobuf, GraphQL) with strict safety budgets and read-only source guarantees.
   - **Plain SQLite/FTS5 + flat vector store (`airk-index/1`) & progressive incremental indexing:** Replaced the 3–5 files/s tamper-evident Merkle store with ordinary SQLite/FTS5 + flat vectors, yielding an **8.1x–11.8x cold indexing speedup** (22.3 s for ~1,000 files; 129.2 s for ~8,100 files) and **3x–4x smaller disk footprint**, plus a multi-session FP16 MiniLM embedding pool (251.6 texts/s) and optional CUDA acceleration.
   - **A tiny 3,045-LOC gem (`airk-kernel/src/agent_assist/`):** Deterministic token-budgeted repo map (`session_map`), multi-language `covering_tests` + `test_catalog.json`, and live-working-tree-verified `find_code` / `related_code` that checks whether indexed lines moved on disk.
   - **Clean process & product separation:** Single resident `airk` daemon + lightweight store-free `airkctl` CLI/session over owner-checked local IPC + tokenless plain loopback HTTP (`/mcp` + `/api/v1/tools` + embedded `/admin`) + a thin universal UI-only VS Code VSIX + fail-closed Rust-to-TS schema generation (`contract_types.py`, 250 LOC) + strong CI/signing/supply-chain hygiene.

3. **Why the recent campaigns struggled:** They repeatedly attempted to beat frontier coding agents (which already complete ~95% of single-repo coding tasks accurately using `Read`/`Grep`/`Glob` for $0.11–$0.38/session) by injecting unrequested hints or giant pre-assembled context blobs — paying massive engineering, context-window, and cache-write taxes for single-digit savings buried inside 2x session noise. Meanwhile, the things AIRK *actually* does vastly better than built-in VS Code and coding agents — **instant offline search across code + PDFs/Office docs + infra/config across multiple repos, zero-LSP polyglot structural lookup, deterministic orientation/test mapping, and unified multi-agent local MCP wiring** — have been overshadowed or left unshipped.

---

## 2. Six-Week History & Empirical Record (`2026-10-20` – `2026-12-01`)

### 2.1 Five Waves Across 2,233 Commits

| Wave | Dates | Commits | Branches / Tags | Goal | Durable Engineering Produced | Empirical / Gate Outcome |
|---|---:|---:|---|---|---|---|
| **1. Rapid Shipping & One-Process Base** | Oct 20 – Nov 8 | 171 | `main`, `v1.2.0`–`v1.8.7`, `feat/finetuning` | Ship bundled INT8 MiniLM, Explorer, Workbench, read parity, One-AIRK HTTPS | 11 tagged releases through `v1.8.7` (`0dbd2f07`); Explorer & Workbench UIs; 17-op read parity | Unresolved Intel macOS CI flakiness; 1.8.16 installed-editor repair stalled & abandoned; Merkle store & local TLS later ripped out |
| **2. Simplify, Split & Static ORT** | Nov 9 – Nov 15 | 376 | `feat/simplify`, `feat/split`, `feat/advanced-split`, `models-1.8.201` | Cut structural debt; split service, `airkctl`, and UI-only VSIX; static ORT; first Arbiter models | Cut `#[path]` 361->27, `include!` 17->0; split `airk` / `airkctl` / universal VSIX; embedded Admin; signed Windows installer; owned static ORT; U110 tokenless MCP | Six-family retrieval qualification **failed** (52.3% fact / 35.1% complete recall vs 85%/70% gates); A6 local model (2/9) worse than deterministic packets (3/9) |
| **3. Local LLM Answer Loop & Core Rewrites** | Nov 16 – Nov 25 | 647 | `feat/arbiter-final`, `feat/index-plain-store` | Qualify FP16 CUDA Qwen3 Focus/Context; prove local Answer beats Search; remove TLS & Merkle bottlenecks | **Plain HTTP loopback** (removed local CA/TLS/grants); **plain store `airk-index/1`** (8x–12x faster indexing, 3x–4x smaller); parallel/CUDA FP16 MiniLM; FP16 numerical drift fixed | **0/260+ judged Answer sessions finished correctly** (Reports 01–06); Arbiter Large lost to Compact & retired; Sol 100%-oracle delivery got only **2/20** (missed 12/20 gate); 156 legacy `airk-store` tests left broken |
| **4. Gather Context Pivot & Back-to-Rust** | Nov 26 – Nov 28 | 201 | `feat/arbiter-final` | Cut agent spend ~30% via Gather Context / topical index -> pivot to hooks + session map + 3 slim MCP tools | Empirical corpus (261 Sonnet sessions); slim **3-tool MCP** (`find_code`, `related_code`, `airk_help`); `airkctl hook` adapters; `session_map` (~659 tokens); `covering_tests`; retired `airk_changes` | Offering 7 tools + skill added **~12,900 cached tokens** and cost **+37.36% more** (3/4 ignored tool); **perfect Oracle** capped at **5.7–8.9%** savings; concise test output alone cut cost **-16%**; hooks gave **-6.2% to -8.9%** (missed 15% goal, inside ~2x noise, failed to halve full test runs) |
| **5. Bearing Sprint & Dec 1 Pivot** | Nov 29 – Dec 1 | **838** | `feat/arbiter-final` (51) -> `feat/bearing` (787) | Build 52 proactive hook-fact scenarios across 4 AI vendors -> emergency pivot to 1 failure-link fact | Clean `airk-kernel/src/agent_assist` primitives; Cargo/`dotnet test`/pytest receipt parsers; honest diagnostic culture (`bearing-analysis.md`) | **0/36 Bearing additions** in $32.66 paid study; `widen-2/4/5` collapsed `1->2->0`; Dec 1 pivot already hitting 5 structural walls (see §2.3) |

### 2.2 What the Empirical Studies Actually Proved (Key Takeaways)

These hard-won experimental findings from `docs/history/campaigns/arbiter/back-to-rust.md`, `docs/history/campaigns/arbiter/topical-index-research.md`, `docs/history/campaigns/arbiter/answer-evaluation/`, and `docs/history/campaigns/bearing/analysis/bearing-analysis.md` should anchor every future product decision:

- **MCP tool schema overhead is a real, immediate tax:** Offering 7 MCP tools plus a skill wrote ~12,900 extra tokens to the prompt cache (~$0.052/session at $4/M), causing a **+37.36% cost increase** on matched pairs when the agent chose not to call `gather_context` in 3 of 4 sessions. Trimming MCP to 2–3 tiny tools (or exposing fast CLI utilities that cost **0 prefix tokens** when unused) matters enormously.
- **Better pre-assembled context blobs cannot deliver big cost reductions on single-repo coding tasks:** Once mixed cache-write pricing was corrected to uniform pricing across 20 tasks (60 sessions/arm on Sonnet), even a **perfect Oracle reply** saved only **5.7% mean / 8.9% weighted dollars** ($0.459 vs $0.503), because frontier agents verify and reread source files anyway. The topical-index prototype cost **+16.0% mean / +7.1% weighted more** despite strong passage recall (74/113).
- **Local small LLMs/rerankers did not pay for their weight:** Across 260+ Answer sessions, local Qwen3 0.6B/1.7B/4B models never yielded a single correct finish; Large (15.3 GB VRAM) lost to Compact and was retired; and in live hook testing (`back-to-rust.md` §5.11), a local 4B reranker picked the right file 2/4 times and the exact test method **0/4 times**, costing slightly more with identical 3/3 grades and 5 round trips.
- **Verification noise is a larger, simpler lever than retrieval:** In the Firefly study (`back-to-rust.md` §5.7), making passing test output concise (7,184 B -> 442 B) cut total session cost by **16% overall (40% on `askthefiles`)** with zero retrieval or indexing. Unaided coding cost broke down to **47% discovery, 37% verification, 16% writing**.
- **Frontier agents are already near ceiling on ordinary coding tasks:** Unaided Sonnet 5.5 passed **34/34** coding tasks in Egret, **18/20** in Firefly, **14/14** in Heron, and **7/7** in Ibis. Ordinary hooks + session map achieved **-6.2% to -8.9%** coding cost reduction — real directionally, but inside ~2x single-session variance and short of the 15% target.

### 2.3 Why the Last 3 Days (`feat/bearing`) Are Struggling — And Why Even the Dec 1 Pivot Hits Walls

Between 29 November and 1 December (**838 commits**, peaking at **489 commits on 30 November** across 10+ concurrent multi-vendor seats), Bearing tried to implement **52 proactive hook-fact scenarios** (`C1–C10`, `N1–N42`) by writing **87,297 physical lines (81,639 nonblank)** in `agent_hooks/`.

**What collapsed in the 52-scenario sprint (Nov 29–30):**
- **Quality & review breakdown:** Cross-vendor Codex reviews found **7–11 release blockers per case** across nearly every scenario; 3 producers altered public replay prompts to make brittle detectors fire; HTML-block sweeps found 15 landed blockers; code-liveness sweeps disabled 8 more landed cases. At freeze: **10 cases never landed, 13 failed migration, 8 were disabled** -> only **22 of 42 switches on**.
- **0/36 exposure in the paid study (`actor-study-2026-12-01.md`):** Across 36 S1 sessions ($32.66), Bearing emitted **0 additions** (vs. 88 ordinary additions and 357 budget refusals). Root causes: (1) freeze mismatch (18/34 tasks targeted switches that were off); (2) brittle 10-stage funnel requiring closed prompt phrases + narrow document grammars before the first edit (only 2/34 prompts matched, and both failed evidence checks); (3) Claude Code's `Read` EOF virtual-line mismatch failed verification on **287/433 reads**; (4) the emergency 50 ms A64-W prompt-context probe expired in **3 of 4 identical replays**; (5) related-locations charged 3–5 of the 6-addition per-prompt budget per message; and (6) tasks averaged just 7.1 trips / 0.8 edits with only 3/34 objective checks.
- **Widening spiral failed:** `widen-2` (1/34), `widen-4` (2/34, with 4 misfires on the wrong task), and `widen-5` (**0/34**) proved prompt-phrase widening was a dead end.

**Why even the disciplined 1 December pivot (`revised-impl-plan.md`, single P6 Failure-Link fact) is hitting five walls:**
1. **Language & runner mismatch:** Phase 1 found 22/111 (19.8%) unseen failure-link openings in retained Arbiter sessions — **0 on Cargo/Rust** (all 22 were `pytest` and `dotnet test`). Yet Phase 3 built the Rule-2 static reference join **only for Rust**, which covers **0 of the Phase 1 openings and 0 of the 12 Phase 5 pilot tasks** (`pilot-task-set.md`). At `cf08ab12`, Phase 4 had to expand mid-flight to build full static joins + adversarial suites for C# and Python too.
2. **Client delivery ceiling (Phase 2 gate failed 4/5):** Stock hook registration wrote a relative path (`"bin/airkctl.exe"` -> Git Bash exit 127); delayed capability probes silently dropped receipts; and **Claude Code 2.1.330 fires zero hooks when background Bash test runs finish** (`Notification`, `TaskCompleted`, `PostToolUseFailure` all silent; exit arrives as a queued notification read later via plain `cat`), forcing background test runs to be permanently excluded.
3. **Rule-2 soundness complexity trap:** Even for Rust alone, Codex review immediately reproduced a false fact (Cargo reusing an older test binary after a timestamp-preserving restore). Closing it took 7 commits (`896e9a04`–`aed60015`) and 100+ adversarial probes, and still fails closed on compiler warnings, multi-test hook runs, and worktree cwd case shifts. Replicating that bar for MSBuild/Roslyn (C#) and dynamic fixtures/imports (Python) multiplies maintenance cost dramatically.
4. **Statistical power vs. budget wall:** Because Sonnet solves ~95% of natural tasks unaided, 8 of 12 pilot tasks rely on hand-seeded hazards. Exact one-sided sign-test power requires **43–156+ independent pairs** on seeded hazards (and **431 pairs** on natural tasks). At $1–$2/Sonnet session against $367 remaining budget ($180 comparison ceiling ≈ 60 pairs max), a powered Sonnet comparison is mathematically unaffordable unless control failure rates exceed ~40% *and* exposure stays near 90%.
5. **Operational & repo health debt:** A 67-worktree cleanup (1.22 TB freed) accidentally deleted `artifacts/bearing` and `artifacts/advanced-split`, wiping out `static-onnx-runtime/ort.env` and the owned static ORT build (`ort130-x64-owned-r7`), blocking all-feature builds/Clippy. Signed installer `1.8.212` was refused on Windows by RedirectionGuard error 448 on Codex's `bin` junction. Meanwhile **156 `airk-store` tests**, 3 `airkctl` registrar tests, 3 UI tests, and 13 failures / 28 errors in the broader Python suite remain broken.

---
## 3. Catalog of Valuable Assets to Keep & Repurpose

### 3.1 Codebase Footprint Map (Where Value vs. Weight Lives)

| Layer / Subsystem | Files | Physical LOC | Share | Verdict |
|---|---:|---:|---:|---|
| **Core Extraction + Storage + Retrieval Engine** (`airk-ingest`, core `airk-store`, non-Arbiter `airk-retrieval`, core `airk-kernel` + `agent_assist`) | ~370 | **~160,000** | ~18.3% of Rust | **KEEP — Crown jewel** |
| **IPC, Process Containment, Thin CLI & HTTP/MCP Server** (`airk-process`, `airk-ipc`, `airkctl` core, `airk-mcp` core, `airk-https/http_gateway`) | ~140 | **~58,000** | ~6.6% of Rust | **KEEP & SIMPLIFY** |
| **Arbiter / Focus / Answer Local LLM Stack** (across 8 Rust crates) | 337 | **167,619** | **19.1% of Rust** | **CUT / ARCHIVE** |
| **Bearing Hook Resolvers & Prompt Classifiers** (`agent_hooks/`, `agent_assist/prompt*`, `hook*`) | 189 | **105,487** | **12.1% of Rust** | **CUT** (keep 3k-LOC `airk-kernel/agent_assist`) |
| **Installer & Legacy Predecessor Retirement** (`airk-installer` + `setup_role`) | 101 | **56,168** | 6.4% of Rust | **RADICALLY SIMPLIFY** |
| **Catalog Ceremony & Registry** (`airk-store/.../registry` + `airk-catalog-control`) | 116 | **61,854** | 7.1% of Rust | **RADICALLY SIMPLIFY** |
| **VS Code Extension (`packages/vscode`)** | 316 | **50,980** | 32.6k prod / 17.3k test | **KEEP CORE / PRUNE ~50%** |
| **Embedded Admin UI & Shared UI (`packages/admin` + `packages/ui`)** | 133 | **38,078** | 12.6k prod TS + **18.5k help JSON** | **SLIM & FIX MACOS AUTH** |
| **Contract Schemas (`packages/contracts-gen`)** | 4 | **10,462** | **8.9k Arbiter** / 1.5k I3 | **KEEP GENERATOR, DROP ARBITER** |
| **`scripts/` & `tools/`** | 7,622 | **3,132,103** | **~3.0M Arbiter/CUDA/train** | **ARCHIVE ARBITER, KEEP CI/RELEASE/AUDIT** |

### 3.2 Rust Service & Core Engine Assets

1. **Zero-Dependency Universal Multi-Format Extractor (`crates/airk-ingest/`, 42.2k LOC)**
   - **56 pinned Tree-sitter grammars** (`tree-sitter 0.25.10`): 32 general programming languages (Rust, Python, JS/TS/TSX, Go, Java, C/C++, C#, Ruby, PHP, Bash, PowerShell, Lua, Swift, Kotlin, Dart, Scala, Elixir, Obj-C/C++, R, Perl, Groovy, Nix, Zig, Julia, Clojure, OCaml, Haskell, Erlang, F#, SQL/PG/MySQL) + 15 specialist languages (Fortran, COBOL, VB.NET, Delphi, PL/SQL, T-SQL, ABAP, Apex, Solidity, VHDL, SystemVerilog, CUDA, WGSL, GLSL, x86/AArch64 Assembly).
   - **Native binary document extraction with zero Python/Office/browser dependencies:**
     - **DOCX / XLSX / PPTX** decoded in-memory (`zip` + `quick-xml`, DTDs & external relationships refused), preserving exact paragraph, table/row, worksheet/cell, and slide citations without evaluating formulas.
     - **PDF** text-layer extraction (`pdf-extract`) executed in a **bounded, isolated short-lived child process** (`airk_ingest::pdf_worker`, max 1 concurrent) to contain parser memory/crashes, plus explicit opt-in local Tesseract/Poppler OCR.
   - **17 build, config, and infrastructure schemas:** Terraform/HCL, Dockerfile, Protobuf, GraphQL, CMake, Make, MSBuild (`.csproj`/`.sln`), GitHub Actions, Docker Compose, Bazel/Starlark, Gradle (Kotlin/Groovy), Kubernetes YAML, OpenAPI, GitLab CI, standard manifests (`Cargo.toml`, `package.json`, `pyproject.toml`, `tsconfig.json`, `composer.json`), Markdown/MDX/Rmd/Jupyter v4/HTML/Vue/Svelte/Astro/Razor/CSS/SCSS/XML/SVG/CSV/TSV.
   - **Extraction engineering quality:** Exact 0-based UTF-8 byte spans, `airk-framework-cues/1` structural cues (routes/DB/tests/DI on AST nodes, never strings/comments), `partial_syntax` suppression on malformed nodes, path-free content-addressed extraction keys (`v2-extraction-contract.md`) allowing instant reuse across moves/unchanged files, and strict file/node/depth/byte budgets.

2. **Fast Plain Index Store (`airk-index/1`), Progressive Indexing & Source Watching (`airk-store`, `airk-kernel`)**
   - Ordinary SQLite (`rusqlite` bundled) + **ranked FTS5** (any-term IDF + identifier splitting) + flat vector storage replaced the slow Merkle store: **11.8x faster on munarium** (263.4 s -> 22.3 s; 420 MB -> 113.7 MB) and **8.1x faster on bookbuilder-v2** (1,048.3 s -> 129.2 s; 1.6 GB -> 497.9 MB).
   - Progressive batched incremental updates (`ProgressiveBase`, 64 MiB batch cap), ignore-aware `notify 8.2.0` file watching with strict memory/depth bounds, collection/multi-root isolation, exact publication revision tokens (`airk-r1:...`), and bounded saved-source verification against live files on disk.

3. **Offline Local Semantic Retrieval (`airk-retrieval` non-Arbiter ~13.3k LOC + `airk-inference` MiniLM pool ~11.3k LOC)**
   - Statically linked ONNX Runtime (`ort 2.0.0-rc.10`) with zero external DLLs; single 45.5 MB `minilm-l6-v2-fp16-v1` asset supporting deterministic CPU FP32 compute and optional CUDA batching; multi-session embedding pool reaching **251.6 texts/s** at 16 sessions.
   - Portable disk-backed **DiskANN 0.59.0** (`AIRKANN1`) with custom bounded disk provider and equal-weight hybrid fusion (vector + lexical + ranked-term + definition branches) that degrades cleanly to lexical search when vectors are not ready.

4. **Deterministic Agent-Orientation & Code-Relationship Primitives (`crates/airk-kernel/src/agent_assist/`, only 3,045 LOC)**
   - **`session_map` (`map.rs`):** Structure-only deterministic repo map (languages, components, entry points, test projects/commands) with tiered token budgets (~659 tokens default), cached per publication.
   - **`covering_tests` (`agent_assist.rs` + `test_catalog.json`):** Static mapping from edited/read source symbols to candidate test files and targeted test-runner commands across indexed languages.
   - **`find_code` & `related_code` (`find.rs`, `related.rs`, `live.rs`):** Combines indexed symbol/reference/graph hits with **live working-tree verification** (`current`, `moved` with shifted line ranges, or dropped), separating unambiguous `fact` edges from `candidate` edges.

5. **Already-Implemented External Static-Analysis Importers (`airk-ingest/src/providers/`, `airk-kernel/src/analysis.rs`)**
   - Streaming **SCIP** importer (`scip 0.10.0`, 64 MiB cap, build-input hash manifest), isolated-copy **LSP 3.17** client (definitions, refs, implementations, call hierarchy), and **Universal Ctags JSON** adapter (`--options=NONE`). Currently unexposed in `airkctl`, but ready to surface whenever compiler-resolved graphs are genuinely needed.

6. **Clean Process Boundary, Local IPC & Slim HTTP/MCP Server (`airk-process`, `airk-ipc`, `airkctl`, `airk-mcp`, `airk-https/http_gateway`)**
   - Single resident `airk` daemon + lightweight `airkctl` CLI (depends *only* on `airk-core`, `airk-ipc`, `airk-process` — never opens SQLite, DiskANN, or ONNX).
   - OS process containment (`airk-process`: Windows Job Objects / Unix process groups) and owner-checked named pipes / Unix domain sockets (`airk-ipc`).
   - Loopback plain-HTTP gateway (`http://127.0.0.1:<port>`, no TLS/CA/token friction since U110 / Plan C) serving Streamable HTTP MCP (`rmcp 3.9.0`), raw `/api/v1/tools/{name}` JSON API, and embedded `/admin` with `Host`/`Origin`/CSRF protections, strict byte/concurrency caps (4–64 slots), and `terse`/`full` response modes.

### 3.3 VS Code Extension, Admin UI & Shared UI Assets

1. **Universal UI-Only VSIX + Persistent `airkctl session` Architecture (`packages/vscode/src/airkctl/`)**
   - Zero native binaries inside the VSIX (verified by PE/ELF/Mach-O magic-byte scanning in `package-extension.py`).
   - One persistent `airkctl session --owner-watch` child per VS Code window eliminates per-query process spawn latency while cleanly exiting with the window.
2. **Native VS Code MCP Provider & Multi-Agent Config Manager (`serviceExtension.ts`, `airkctl/agents/`)**
   - `vscode.lm.registerMcpServerDefinitionProvider('airk.collections', ...)` registers plain-HTTP `http://127.0.0.1:<port>/mcp` with zero token hassle.
   - Comment-preserving JSONC + TOML editors (`airkctl agents connect/repair`) configure Claude Code (`.mcp.json`), Codex (`.codex/config.toml`), and VS Code (`.vscode/mcp.json`), and a no-service recognizer sweeps dead/stale AIRK entries across **8 clients** (adding Cursor, Gemini CLI, Antigravity, Roo, Junie).
3. **Embedded Offline Browser Admin Console (`packages/admin`, 16k LOC)**
   - Launched via `airkctl admin open` (one-time local redirect file -> `HttpOnly; SameSite=Strict` cookie + CSRF token) and embedded inside `airk` via SHA-256-verified `include_bytes!`.
   - Great concept for headless / terminal coding-agent users (Claude Code, Codex): Index Library with server-side folder picker (`files.browse`), live indexing progress, copyable MCP snippets, Storage inventory/purge with typed confirmation, and Usage stats. *(Needs macOS TCP peer-UID fix and stripping of duplicated Search/Code/Review/Strategies/Arbiter screens and the 1.2 MB bundled help JSON.)*
4. **Compact VS Code Surfaces Worth Salvaging**
   - **Workbench (`packages/vscode/src/workbench*`, 2.0k LOC):** Clean secondary-sidebar transcript/search panel with copyable cited cards, JSON/Markdown exports, and Bearing's human-facing views for `covering_tests`, `related_code`, and `session_map` (`agentFacts.ts`).

### 3.4 Overall Architecture & Engineering Tooling Assets

1. **Rust-Owned Schema-to-TypeScript Generation (`scripts/dev/contract_types.py`, 250 LOC)**
   - Emits JSON Schema via `schemars` from Rust (`i2`, `i3`), generates strict TypeScript declarations, rejects unknown schema keywords, and enforces drift in CI (`--check`) without invoking Cargo — paired with cross-language semantic test fixtures (`fixtures/wire/`).
2. **Architectural Principles Worth Preserving**
   - Read-only source workspaces; derived state always rebuildable.
   - Plain loopback HTTP for single-user local dev services (learned the hard way after abandoning self-signed localhost CAs, cert trust dialogs, and token helpers).
   - Explicit byte/time/concurrency budgets, exact revision/source citations, and fail-closed honesty (never pretending truncated or syntax-only output is complete or compiler-resolved).
3. **Zero-Install-Script Frontend Bundling & Packaging Hygiene**
   - `npm ci --ignore-scripts` compatible esbuild pipeline with `metafile` input allowlists, AST checks forbidding `eval`/`Function`/dynamic `require`, and a static HTML-sink ban (`innerHTML`, `dangerouslySetInnerHTML`) in `packages/admin`.
4. **Release, Signing, Container & Supply-Chain Tooling (`scripts/`, `.github/workflows/`, `Dockerfile`)**
   - **Signing (`scripts/signing-identity.json`, `sign-native.py`):** Single public signing-identity contract; Azure Artifact Signing via GitHub OIDC + local signing adapter on Windows; ephemeral keychain Developer ID + `notarytool` + stapling + post-sign smoke on macOS.
   - **CI architecture (`.github/workflows/ci.yml`, `github-release.yml`):** Path-filtered builds (`ci-plan.py`), build/validation job split with verified artifact reuse, portable ZIPs for all 4 platforms, and multi-stage static-ORT Docker image.
   - **Supply-chain & legal gates (`scripts/dependency-audit.py`, `license-notices.py`, `check-dco.py`):** Orchestrates pinned `cargo-audit`, `cargo-deny`, `cargo-vet`, and `npm audit` with dated exception expiry (fails when an exception goes stale), plus automated third-party/model/ORT legal notice generation.

---

## 4. What to Cut, Archive, or Radically Simplify

| Area | Location | Measured Footprint | Why It Should Go / Be Simplified |
|---|---|---:|---|
| **Arbiter / Focus / Answer (Rust + TS + Scripts)** | 8 crates (`arbiter*`), `packages/contracts-gen/arbiter.*`, `packages/admin/src/arbiter.tsx`, `scripts/arbiter*`, `tools/retrieval-train` | **167.6k Rust LOC** + **10.8k TS/JSON** + **~3.0M LOC scripts/tools** | 0/260+ correct Answer finishes; unqualified; off by default; `gather_context` already removed from MCP; massively inflates compile times, schemas, and repo size (~150 MB in `scripts/arbiter/` alone). |
| **Bearing Prompt-Gated Hook Resolvers** | `crates/airk-service/src/service_runtime/agent_hooks*`, `airk-core/src/agent_assist/{prompt*,settings.rs}`, 53 TOMLs | **~102k Rust LOC** + **1.83 MB TOMLs** + **3,528-line CONTRACT** | 0/36 delivery in paid study; 40+ brittle scenario resolvers (some hardcoding benchmark repo keys like `Knowledge:AllowLocalHttp`); 46 prompt regexes; 172 tuning keys. Keep only `airk-kernel/src/agent_assist/` (3k LOC). |
| **Fake 10-Crate Serial Chain & Intra-Crate Cycles** | `airk-host` -> `airk-endpoint` -> `airk-inference` -> `airk-catalog-control` -> `airk-installer` -> `airk-supervisor` -> `airk-frontend` -> `airk-https` -> `airk-service` -> `airk-cli` | 10 crates + 38/20/18-module cycles | Every crate copies the entire monolith dependency list, destroying Cargo build parallelism (acknowledged in `Cargo.toml:94`). `airk-https` serves plain HTTP while `airk-service` still pulls `rustls`/`tokio-rustls`. |
| **Old Merkle / Journal Store & Catalog Ceremony** | Legacy `airk-store/src/current/*`, `service/registry/catalog/*` (`split.rs` 140 KB), `airk-catalog-control` | **~85k+ Rust LOC** + **156 broken tests** | Superseded by `airk-index/1` plain store; leaves 148+66 legacy tests failing and adds massive schema-migration ceremony for unreleased pre-1.9 state. |
| **Overlapping VS Code Explorer & Admin UIs** | `explorerWebview/` (10 workspaces / 28 routes), duplicate `sharedManagement.tsx`, `packages/admin` Search/Code/Review/Strategies | **~15k+ TS/TSX LOC** | Duplicates VS Code's superior native `Ctrl+Shift+F`, `Go to Symbol`, `References` (real LSP vs. AIRK's textual-only refs!), `Outline`, and `Git` views, plus embeds Admin right back into Explorer. |
| **Strategies DSL, Studio & Planner** | `explorerStrategies*.ts`, `explorerStrategyPlanner.ts`, webview screens | **~1.5k+ TS LOC** + 63.7 KiB templates JSON | **22 of 25 built-in templates cannot run** (Preview stubs); modern coding agents do not need users manually compiling JSON DAG prompt packets. |
| **Explorer Assistance MCP & Suggestions Inbox** | `packages/vscode/src/explorerAssistance/` + `unified_explorer.json` | **632 TS LOC** + **14 MCP tools** | Pollutes agent tool context with 14 inert form-filling draft tools that everyday coding-agent users rarely want. |
| **1.2 MiB Bundled Help JSON Dump** | `packages/ui/generated/help-manifest.json` -> `crates/airk-cli/admin-assets/app.*.js` | **1,214.7 KiB** (18,512 LOC) | Inflates the embedded Admin JS inside every compiled `airk` binary to **1.39 MiB** and is duplicated again inside the VSIX. |
| **Custom `node:vm` Extension Hot-Swap Loader & Dead Pre-Split Modules** | `extensionUpdateLoader.ts`, `uiPilotHost.ts`, legacy `service*.ts` & `agent*.ts` | **~4.5k+ TS LOC** | High fragility just to avoid VS Code's built-in "Reload Window"; requires synchronized hardcoded allowlists in 3 files. |
| **Over-Engineered Installers & In-Extension Sigstore Bootstrapper** | `airk-installer` (44.9k) + `setup_role` (11.3k) + `airk-service.iss` (1,158 LOC) + `airkctl/bootstrap/provenance.ts` | **~56k Rust LOC** + **2.7k installer LOC** | Disproportionate ceremony for a local dev tool; predecessor retirement & PATH probing repeatedly broke installs (`1.8.211`, `1.8.212` RedirectionGuard error 448); Sigstore bootstrapper hardcodes GitHub's internal Azure blob host. |

---

## 5. Repurposing Directions for Everyday VS Code & AI Coding Agent Users

Each direction below builds strictly on **capabilities AIRK already implements well**, targets **real gaps that built-in VS Code and frontier coding agents do not solve natively**, and avoids speculative local-LLM or magic-hook promises.

### Direction A: Local Multi-Repo & Cross-Format Knowledge Search ("Code + Docs + Specs + Infra in One Index")
- **The real gap:** VS Code's `Ctrl+Shift+F` and an agent's `rg`/`Grep` cannot search inside PDFs, DOCX specifications, XLSX matrices, PPTX architecture decks, or simultaneously across 5–10 separate local repositories and vendor reference docs with hybrid semantic + lexical search. Cloud RAG tools require uploading proprietary code and documents.
- **What AIRK already brings:** `airk-ingest` (56 code grammars + zero-dependency safe DOCX/XLSX/PPTX/PDF + 17 infra/config schemas) + fast `airk-index/1` plain SQLite/FTS5 + bundled 45.5 MB FP16 MiniLM + DiskANN hybrid fusion + multi-index sets + exact page/slide/cell/line citations + 100% offline/local privacy.
- **User experience:**
  - **Everyday VS Code user:** One clean sidebar search view ("Search workspace + linked repos + docs/PDFs/Office") that complements — instead of replacing — VS Code's built-in text search and LSP. Click a result to jump straight to the exact code line, PDF page, Word table row, Excel cell, or PowerPoint slide.
  - **Everyday AI coding agent user:** A tiny 2-tool MCP (`search_knowledge`, `read_citation`) — or even a zero-overhead CLI skill (`rk search ...`) — so Claude Code / Codex / Copilot can pull grounded facts from product specs, API spreadsheets, Terraform/K8s repos, and sibling services without leaving the machine.

### Direction B: Lean Deterministic Repo Orientation & Verification Utility for AI Agents
- **The real gap:** Agents waste turns rediscovering repo structure, guessing which test file covers an edit, running entire test suites instead of targeted tests, and burning **37% of session spend** parsing verbose test runner output (Firefly's **-16% to -40%** cost drop from concise test output was the single largest empirical win across all 6 weeks!).
- **What AIRK already brings:**
  - `session_map` (`airk-kernel/src/agent_assist/map.rs`): fast, deterministic ~600-token architectural map.
  - `covering_tests` (`test_catalog.json` + `agent_assist.rs`): static source-to-test lookup + targeted test command generation across languages.
  - `find_code` / `related_code` (`live.rs`): live-verified symbol/caller/related-file lookup that catches moved lines on disk.
  - `airkctl`'s Cargo/`dotnet test`/pytest output parsers (`crates/airk-core/src/agent_assist/receipt/`).
- **How to package it cleanly (without Bearing's 102k-LOC baggage):**
  - Offer **explicit, fast CLI commands** (`rk map`, `rk tests <file>`, `rk related <file|symbol>`, and potentially a concise test-output wrapper `rk run-tests` exploiting the Firefly finding) plus an optional **2–3 tool MCP endpoint** — **not** 52 brittle prompt-gated hooks trying to out-guess the agent.
  - Zero prefix-token tax when invoked via CLI; optional lightweight opt-in `SessionStart` map hook (~659 tokens) for users who want automatic orientation.

### Direction C: Unified Local Multi-Agent Workspace & MCP Hub
- **The real gap:** Everyday developers increasingly run 2–4 coding agents side-by-side (VS Code Copilot, Claude Code, Codex, Cursor, Gemini CLI, Antigravity), each with its own JSON/JSONC/TOML MCP config file, stale stdio processes, and port drift.
- **What AIRK already brings:** One resident loopback HTTP service (`airk`), `airkctl agents connect/repair` (comment-preserving editors + stale-entry sweeper across 8 agent formats), native VS Code `McpServerDefinitionProvider`, workspace-default scope binding, and an embedded browser Admin page for terminal-first developers.
- **Next step if pursued:** Expand `connect` serialization beyond the current 3 clients (Claude Code, Codex, VS Code) to cover the other 5 already-recognized clients (Cursor, Gemini CLI, Antigravity, Roo, Junie), lower `engines.vscode` from `^1.140.0` so VS Code forks can install it, and fix macOS Admin peer auth.

### Direction D: Zero-LSP Polyglot & Legacy-Codebase Structural Explorer
- **The real gap:** In heterogeneous enterprise repositories mixing SQL/PL-SQL/T-SQL, COBOL, Fortran, Terraform, Kubernetes, OpenAPI, Protobuf, C/C++, C#, Python, and Rust, developers often lack working compiler toolchains or 8 concurrent language servers in VS Code.
- **What AIRK already brings:** 56 Tree-sitter grammars + 17 build/infra extractors + optional SCIP/LSP/Ctags importers already written in `airk-ingest`/`airk-kernel` — delivering instant, read-only structural outlines, definitions, and candidate call/dependency navigation out of the box without running builds or installing language servers.

---

## 6. Promises We Must NOT Make (Honest Boundaries)

To build user trust and avoid repeating the last six weeks' credibility traps, any repurposed product must explicitly refuse these nine promises:

1. **Do NOT promise large token/cost reductions on ordinary single-repo coding tasks with frontier agents.** Even a perfect Oracle capped out at 5.7–8.9% dollar savings on Sonnet; real hook assistance gave 6.2–8.9% inside 2x session variance; and frontier agents already pass ~95% unaided.
2. **Do NOT promise local small LLMs or rerankers improve agent accuracy or replace reading.** Local Qwen3 0.6B/1.7B/4B produced 0/260+ correct Answer finishes and 0/4 exact test-method picks on live hooks.
3. **Do NOT promise zero-false-positive proactive hooks across natural prompts or background test runs.** Prompt-phrase gating delivered 0/36 facts in the paid study; Claude Code fires no hooks for background Bash test completions; Copilot CLI sub-agents drop tool hooks; Codex silently skips hooks until manually trusted via `/hooks`.
4. **Do NOT promise compiler-resolved "Find All References" or sound call graphs from Tree-sitter alone.** Native edges are explicitly `syntax_candidate` (and `find_identifier_occurrences` is textual). Only explicit SCIP or LSP imports provide compiler-backed resolution.
5. **Do NOT promise per-project access control or multi-user security on loopback HTTP.** Since U110 dropped MCP tokens, any local process reaching `127.0.0.1:<port>/mcp` can read every index. State plainly that this is a single-user local workstation service.
6. **Do NOT promise "works everywhere on macOS/Linux today" until gaps are closed.** Embedded browser Admin currently refuses all macOS requests (`admin_peer_refused` due to missing TCP peer-UID verification); macOS Intel CI had unresolved cold-status flakiness; and most recent qualification ran on Windows only.
7. **Do NOT promise Cursor / Windsurf / Antigravity / Gemini CLI one-click setup today.** `connect` only writes 3 clients (Claude Code, Codex, VS Code), and `packages/vscode/package.json` pins `engines.vscode: "^1.140.0"`, which blocks older VS Code forks.
8. **Do NOT promise "25 ready-to-run AI Strategies" or "universal 4-surface UI parity."** 22 of 25 templates are unrunnable preview stubs, and maintaining 3 overlapping UIs (Explorer + Workbench + Admin) in parity with CLI and MCP is an unsustainable tax.
9. **Do NOT promise zero-reload custom VM extension updates or bulletproof in-extension auto-installation.** The custom `node:vm` hot-swap loader (`extensionUpdateLoader.ts`) and hardcoded GitHub Azure attestation URL bootstrapper (`provenance.ts`) are brittle maintenance liabilities compared to standard VS Code updates and ordinary OS installers / `winget` / Homebrew.

---

## 7. Key Decisions & Design Choices for Our Next Discussions

This summary sets up six concrete decisions to work through next:

1. **Product Positioning (Focus vs. Breadth):** Should the repurposed product lead with **Direction A (Cross-Format & Multi-Repo Local Search — Code + PDF/Office + Infra)**, **Direction B (Lean Agent CLI/MCP Orientation & Concise Test Utility)**, or a tight combination of both under one slim daemon?
2. **Agent Delivery Surface:** Should AI agents consume AIRK primarily via **a fast CLI (`rk`) + tiny skill (0 idle prefix tokens)**, a **minimal 2–3 tool Streamable HTTP MCP server**, or both — and should automatic client hooks be dropped entirely or reduced solely to an opt-in `SessionStart` repo map?
3. **Keep or Decouple Static ONNX Runtime + FP16 MiniLM:** Static ORT + bundled 45.5 MB FP16 MiniLM is genuinely valuable for natural-language & cross-format document search (Direction A), but adds heavy build/provisioning friction (`provision-static-onnx-runtime.py`, prerelease `ort 2.0.0-rc.10`, binary size). Should lexical/structural search be the fast core with semantic embeddings optional/pluggable, or keep bundled MiniLM as a first-class differentiator?
4. **Reset/Extract vs. In-Place Pruning:** Is it cleaner to **prune in place** (delete ~273k Rust LOC of Arbiter + Bearing, archive ~3M LOC `scripts/arbiter*`, finish retiring the old Merkle store and its 156 broken tests, and collapse the 10-crate serial chain down to ~5–6 real crates) or **extract the ~160k-LOC core** (`airk-ingest`, plain `airk-store`, `airk-retrieval` non-Arbiter, core `airk-kernel`, `airk-ipc`/`airk-process`, slim `airkctl`/`airk-mcp`) into a fresh, clean codebase?
5. **UI Consolidation:** Replace the 3 overlapping UIs (Explorer 28 routes + Workbench + Admin 12 pages) with **one focused VS Code view** (cross-format/multi-repo search + citations + agent status/connect) plus **one minimal embedded Admin page** (index CRUD, progress, MCP copy-paste, storage cleanup — with macOS peer auth fixed and the 1.2 MB bundled help JSON removed)?
6. **Distribution & Platform Pragmatism:** Replace the 56k-LOC custom retirement engine, 1,158-LOC Inno Setup ceremony, custom VM extension loader, and in-extension Sigstore downloader with simpler standard distribution (`winget`/slim Inno, Homebrew/DMG, tarball/deb, standard VSIX with realistic `engines.vscode`)?