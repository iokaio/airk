# AIRK project history

This page is for a reviewer who needs to know what the repository holds today and how it came to be that way. The first part describes the current structure. The second part lists each significant effort in order, with its dates, the problem it addressed, what shipped or was decided, and where its records live. The last part lists every release record.

Written 6 December 2026 from `docs/releases/`, the campaign plans and ledgers, [the current assignment](campaigns/agent-current-work.md) and `git log` on `feat/workbench2` at `e5291f222`. The Workbench section was updated against integration commit `d2f2e69b7`. Each statement names its source. Where the records disagree or are silent, this page says so.

The December delivery account includes the [1.9.0 publication on 13 December](releases/release-1.9.0.md#publication-2026-12-13). On 24 December 2026 the page was brought up to AIRK 1.10.2 from the [1.10 delivery record](campaigns/trim/ledger.md), the [decision record](campaigns/workbench-v2/decisions.md) and the 1.10 release notes: the current structure, the last three efforts and the last rows of the release table.

The repository's first commit is dated 13 October 2026, and it held 2,992 commits when this page was first written: 200 in October, 1,994 in November and 798 in the first six days of December (`git log`). The 1.9.0 and 1.10.0 releases each reached `main` as one squashed commit, so `main` shows far fewer; the full history stayed on the feature branches.

## 1. Current structure

### Documentation

The [documentation hub](README.md) maps the `docs/` folders. In short: `product/` and `architecture/` describe the current product, `development/` covers building and testing, `releases/` holds one record per version and the known issues, `campaigns/` holds the delivery records and the current assignment, `archives/` holds pages for earlier versions, and `history/` holds closed work.

### Native code: `crates/`

The Rust workspace has 18 crates. The [architecture guide](architecture/airk-architecture.md#native-crate-owners) identifies each owner. AIRK 1.10 removed the nineteenth, `airk-inference`, with the models. [Decision 19](campaigns/workbench-v2/decisions.md) records the service and CLI rename.

| Crate | Purpose |
| --- | --- |
| `airk-core` | Shared types and contracts: identities, budgets, citations, service and install records. No AIRK dependencies |
| `airk-process` | Process containment and low-level operating system adapters. No AIRK dependencies |
| `airk-host` | Install layout, checkpoint fences and native command adapters |
| `airk-ipc` | Same-user local transport and its control frames (contract I1) |
| `airk-endpoint` | Endpoint and Admin admission contracts and typed routes |
| `airk-ingest` | File discovery, hashing, parsing and extraction, with original document locations |
| `airk-store` | Persisted catalogs and index state, locks, quotas and guarded file ownership |
| `airk-retrieval` | Deterministic retrieval algorithms |
| `airk-kernel` | Index-scoped execution: publication, query, ranking and Workbench plans |
| `airk-mcp` | The MCP transport adapters, bundled Help and the private worker's reads on one index. Agent reads run through the executor in `airk-service`, and the tool schemas are in `airk-core` |
| `airk-catalog-control` | Catalog changes, index setup and management jobs |
| `airk-installer` | Installation, replacement and removal of predecessors |
| `airk-supervisor` | In-process worker lifetime and admission |
| `airk-frontend` | Service-side clients, scope resolution and combined reads |
| `airk-https` | The loopback HTTP listener, browser and Admin handlers |
| `airk-service` | Composition of the resident service, setup and login roles |
| `airk-cli` | The entry point of the service executable, `airksvc` |
| `airkctl` | The source of the user command, `airk` (shortcut `rk`): commands, sessions and agent configuration |

Clients and transports call the service and kernel. The kernel uses ingest, store and retrieval, which use the core contracts. The exact permitted edges are in the Cargo manifests and [`scripts/dev/boundary-exceptions.json`](../scripts/dev/boundary-exceptions.json).

### Interface packages: `packages/`

| Package | Purpose |
| --- | --- |
| `packages/vscode` | The VS Code extension: AIRK Nav, Workbench and Management. Each release VSIX carries the installer for its platform |
| `packages/admin` | The browser Admin shell that the service serves at `/admin/` |
| `packages/ui` | Interface components and generated Help data shared by the browser and the editor |
| `packages/contracts-gen` | Generates TypeScript types from the Rust contract schemas |

### Tooling and data

| Path | Purpose |
| --- | --- |
| `scripts/` | Build, packaging, signing, release and check scripts; its [README](../scripts/README.md) is the index |
| `scripts/dev/` | Developer gates and one-time restructuring tools, including the [boundary check](../scripts/dev/boundary_check.py) and the [documentation reorganization](../scripts/dev/docs-reorg/README.md) |
| `scripts/tests/` | Python tests of the scripts |
| `scripts/integrated-suite/` | The installed-product test suite described in the [integrated test plan](development/testing/integrated-suite.md) |
| `scripts/arbiter-answer-eval/`, `scripts/bearing-study/` | Evaluation tooling retained from the Arbiter and Bearing campaigns |
| `scripts/workbench-scoring/`, `scripts/ui-review/` | Scoring model packaging and interface review capture, retained from Workbench v2. AIRK 1.10 ships no embedding or reranking model |
| `installers/` | Installer wrappers for Windows (Inno Setup), macOS and Linux, under one [wrapper contract](../installers/CONTRACT.md) |
| `fixtures/cli-golden/` | Expected command-line output |
| `fixtures/wire/`, `fixtures/split/` | Wire cases and receipts shared by the Rust, TypeScript and Python tests |
| `fixtures/schema/` | Retained `airk-state/1` state fixtures |
| `fixtures/models/` | Model policy fixtures |
| `fixtures/workbench-v2/` | The invented workspace for the four Workbench role examples; see its [README](../fixtures/workbench-v2/README.md) |
| `tools/parser-train/`, `tools/retrieval-train/` | Training and evaluation tooling for the request parser and retrieval models, retained from earlier versions |
| `examples/` | MCP setup templates and local HTTP client samples |
| `site/` | The downloads page |
| `supply-chain/`, `third_party/` | Dependency review records, licenses and research notices |

## 2. Efforts in order

The version numbers below are source versions. A version with a release record was not necessarily published; section 3 separates the two.

### First releases and the first interface (13 to 18 October 2026)

- **Problem.** Give coding agents local, cited search over code and documents through MCP.
- **Outcome.** The first commit is dated 13 October. Tags `v0.2.1-build.4` and `v1.0.0-build.7` are dated 16 October. Versions 1.1.0, 1.1.1 and 1.1.2 were published as GitHub releases on 17 October ([combined summary](releases/releases-2026-10-17.md)); they added workstation sizing, a dashboard and coding-agent connection setup. 1.1.3 added the Usage & Savings report and 1.1.4 applied a code review.
- **Records.** [0.1.0 checklist](releases/release-checklist-0.1.0.md), [0.1.0 review](history/review-0.1.0.md), [1.0.0](releases/release-1.0.0.md), [code review plan](history/airkimprovements.md), [sidebar renderings](history/campaigns/sidebar-1.1/README.md).

### Architecture v2 (proposed 14 October 2026)

- **Problem.** Answer "what changed?" and "is this remembered evidence still usable?", and extend extraction to more languages and formats.
- **Outcome.** The plan was proposed on 14 October. Its extraction and profile contracts are maintained under [architecture/extraction/](architecture/extraction/v2-extraction-contract.md). Change history was later retired on 29 November 2026 ([retired change contract](archives/architecture/service/service-change-retention.md)). The records do not state one closing date for the whole plan.
- **Records.** [Plan](history/architecture-v2.md), [ledger](history/architecture-v2-ledger.md), [local qualification](history/v2-final-qualification.md).

### One current index and Agent Lean (1.2, 20 to 21 October 2026)

- **Problem.** Indexing kept searchable generations that were costly to store and slow to build.
- **Outcome.** 1.2.0 replaced generations with one current index per collection and required fresh collections. 1.2.3 made the Agent Lean evidence level the default. 1.2.2 and 1.2.4 fixed indexing stalls.
- **Records.** [1.2.0](releases/release-1.2.0.md) to [1.2.4](releases/release-1.2.4.md), [indexing plan](history/indexingenhancements.md), [21 October reviews](history/indexing-speed-review-2026-10-21.md).

### Independent project workers (1.3, 22 October 2026)

- **Outcome.** 1.3.0 retired several MCP tools; 1.3.1 gave each collection its own worker so projects sharing a storage root no longer block each other; 1.3.2 fixed publication for empty indexes.
- **Records.** [1.3.0](releases/release-1.3.0.md), [1.3.1](releases/release-1.3.1.md), [1.3.2](releases/release-1.3.2.md), [tool retirement](history/unreleased-mcp-tool-retirement.md).

### The local service (1.4, 22 to 26 October 2026)

- **Problem.** Each editor window and agent ran its own helper, with no shared ownership of indexing, models or storage.
- **Outcome.** A per-user native service took ownership of workers, shared inference, publication and maintenance. 1.4.0 to 1.4.3 were local candidates; 1.4.4 is tagged 26 October. Most documents under [architecture/service/](archives/architecture/service/service-protocol.md) originate here.
- **Records.** [Service plan](history/airkservice-architecture.md), [completion checklist](history/service-implementation-checklist.md), [requirements review](history/service-requirements-review.md), [1.4.4](releases/release-1.4.4.md).

### Explorer (1.5, 26 to 28 October 2026)

- **Problem.** The first VS Code panel was crowded and limited.
- **Outcome.** 1.5.0 added the Explorer, an editor interface for evidence search, inspection and index management. 1.5.1 to 1.5.12 refined management, recovery and MCP negotiation. Tags exist for 1.5.2, 1.5.4, 1.5.5 and 1.5.12.
- **Records.** [Explorer design records](history/campaigns/explorer/README.md), [1.5.0](releases/release-1.5.0.md) to [1.5.12](releases/release-1.5.12.md).

### Smaller offline models (1.6, 28 to 29 October 2026)

- **Outcome.** 1.6.0 replaced FP32 inference with two bundled INT8 MiniLM models. 1.6.4 is the public release that consolidated the unpublished 1.6.1 to 1.6.3.
- **Records.** [1.6.0](releases/release-1.6.0.md), [1.6.4](releases/release-1.6.4.md), [optimization rationale](archives/product/indexing/semantic-index-optimization.md).

### The first Workbench and two repository reviews (1.7, 30 to 31 October 2026)

- **Outcome.** 1.7.0 to 1.7.2 added the Workbench, where a person collects cited evidence directly. 1.7.3 and 1.7.6 were published as stable releases; 1.7.6 answered the second repository review (setup review, native execution control, uninstall cleanup, data purge, advisory gate). The release index dates the 1.7.6 publication 31 October; its tag is dated 30 October.
- **Records.** [Workbench 1.7 design](history/campaigns/workbench-1.7/design.md), [1.7.6](releases/release-1.7.6.md), [review 1 response](history/reviews/reporeview01-response.md), [review 2 response](history/reviews/review02-response.md).

### Startup and tool performance (1.8.0 to 1.8.7, 31 October to 1 November 2026)

- **Problem.** A status timeout in 1.7.6 and slow first responses.
- **Outcome.** 1.8.7 consolidated the unpublished 1.8.0 to 1.8.6 work and made CLI and Workbench reads use the MCP handlers. `v1.8.7`, dated 1 November, was the latest version tag at that checkpoint.
- **Records.** [Optimization plan](history/optimizations.md), [performance analysis](performance-improvements-1.8.2.md), [1.8.7](releases/release-1.8.7.md).

### Research for 1.9.0 (2 to 7 November 2026)

- **Problem.** Projects, shared indexes, cross-project queries, source verification and reply detail needed design before a 1.9.0 release.
- **Outcome.** A research plan of 2 November was implemented in phases P1 to P14 on working builds 1.8.8 to 1.8.12, which were Windows manual-test candidates. The 1.9.0 promotion did not happen in this period.
- **Records.** [Plan](research/plan-v190.md), [implementation ledger](research/implementation-v190.md), [design contracts](research/contracts-v190/README.md), [1.8.8](releases/release-1.8.8.md) to [1.8.12](releases/release-1.8.12.md), [branch review](history/reviews/branch-v190-review-2026-11-06.md).

### One AIRK (7 to 9 November 2026)

- **Problem.** Several executables and launchers made installation and upgrades fragile.
- **Outcome.** One native executable with an embedded model and a loopback MCP endpoint (1.8.14). An upgrade from 1.8.11 failed on 8 November, and the user approved 1.8.16 as a clean-break baseline: earlier installations start from fresh state. The 1.8.16 candidate failed installed-editor acceptance and work stopped on 9 November.
- **Records.** [One AIRK plan](history/campaigns/one-airk/one-airk.md), [completion plan](history/campaigns/one-airk/one-airk-completion-plan.md), [implementation ledger](research/one-airk-implementation.md), [stop record](research/installer-stop-2026-11-09.md), [1.8.16](releases/release-1.8.16.md).

### Simplification and one resident process (9 to 10 November 2026)

- **Problem.** The code had grown hard to change, and several resident processes were hard to reason about.
- **Outcome.** The simplification plan separated release stabilization from restructuring, and its milestones S1 to S7 were carried out on `feat/simplify`. From 1.8.22 the service is the only resident process, with workers inside it. Candidates 1.8.18 to 1.8.23 were manual-test builds; 1.8.22 failed manual testing and the 1.8.23 repair was stopped on 10 November at the user's direction.
- **Records.** [Plan](history/campaigns/simplify/simplify-plan.md), [S1 review](history/campaigns/simplify/s1-review.md), [handoff](history/campaigns/simplify/handoff-2026-11-10.md), [execution ledger](history/campaigns/simplify/one-process-ledger.md). That ledger continued to serve as the main execution record through the Arbiter work.

### Split into service, client and extension (10 to 15 November 2026)

- **Problem.** The extension carried native binaries and owned installation, so the product could not be installed or used without VS Code.
- **Outcome.** A service-only executable, a command-line client, browser Admin pages and a UI-only universal VSIX, with a locally signed Windows installer. Candidates 1.8.24 to 1.8.35 were built on 12 and 13 November; 1.8.31 split `airk-cli` into ten crates. On 15 November the user decided that agents connect to `/mcp` with no token (decision U110).
- **Records.** [Split plan](split/split-plan.md) with decisions U1 to U110, [contracts](split/contracts.md), [1.8.24](releases/release-1.8.24.md) to [1.8.35](releases/release-1.8.35.md).

### Arbiter: local models for gathering evidence (10 to 29 November 2026)

- **Problem.** Would an optional local model that reranks and gathers evidence reduce what an agent spends to complete software tasks?
- **Outcome.** A concept of 10 November became an implementation plan authorized on 15 November (candidate 1.8.207). An evaluation plan of 21 November measured whether the `answer` tool helps an agent; a prototype of 26 to 28 November, called Gather Context, used a single model. In the same period the local trust plan removed loopback TLS and credentials (1.8.208, 23 to 24 November), a plain index store replaced the earlier storage (plan of 24 November), agent hooks were added (28 November) and index change history was retired (29 November). The user declared the final phase complete on 29 November. On 4 December, Workbench decision 72 removed the legacy Arbiter and Focus models and commands.
- **Unclear.** `docs/releases/` has no records for versions 1.8.36 to 1.8.206. A tag `models-1.8.201` is dated 15 November.

### Agent rules restructuring (17 November 2026)

- **Outcome.** `AGENTS.md` and `CLAUDE.md` were restructured and made byte-identical.
- **Records.** [Preservation map](history/superseded/agent-rules-migration.md).

### Bearing: one fact through agent hooks (29 November to 1 December 2026)

- **Problem.** Make coding agents do better work by placing one relevant repository fact in the agent's context at the right moment.
- **Outcome.** Closed as a failure by the project owner on 1 December. An actor study delivered no facts in 36 treatment sessions. A revised plan reduced the design to one fact, the link from a failed test to an edit in the session, and two independent evaluations put its chance of a measurable benefit at about 1 percent. Candidates 1.8.210 to 1.8.213 belong to this work. Workbench decisions 9 and 10 then stopped hooks from adding context.
- **Records.** [Closure record](history/campaigns/bearing/FAILURE.md), [charter](history/campaigns/bearing/charter.md), [revised plan](history/campaigns/bearing/revised-impl-plan.md), [ledger](history/campaigns/bearing/ledger.md), [actor study report](history/campaigns/bearing/reports/actor-study-2026-12-01.md).

### Workbench v2 delivery (1–13 December 2026)

- **Problem.** Give a person one place to gather indexed evidence, ask a chosen agent CLI for help and leave a decision another person can verify, in the browser, the editor and the terminal.
- **Delivery.** The service becomes `airksvc` and the client becomes `airk` (19). Browser pages use a per-user local token (20, 25), and the MCP catalog has six tools (8, 64). The early December candidates used an INT8 gte scorer (86). `AGENTS.md` becomes the sole standing agent rules file (87). The turn trail records observed changes in the write folder (88). Combined reads use one membership-aware request plan with per-member published readers and delivery checks (89). Candidates 1.8.214 to 1.8.219 were built from 5 to 6 December. Workbench shipped in 1.9.0 on 13 December. [Workbench decisions](campaigns/workbench-v2/decisions.md)
- **Records.** [Implementation plan](campaigns/workbench-v2/implementation-plan.md), [decisions](campaigns/workbench-v2/decisions.md), [ledger](campaigns/workbench-v2/ledger.md), [known issues](campaigns/workbench-v2/known-issues.md), [installer notes](releases/workbench-v2-installer.md).
- **10 December 2026.** Workbench scoring and indexing run on the CPU on every platform. Both models are built into the service as FP16 weights and run at FP32 with Candle. MiniLM supplies the index vectors and gte scores Workbench results. On upgrade, an index that contains previous-engine vectors requires an explicit reindex in Management before search can resume. [Embedded CPU models](archives/product/indexing/embedded-models.md)

### The 1.9 repair plan (13 to 18 December 2026)

- **Problem.** After 1.9.0 shipped, an audit found that much of its Workbench and Management was unfinished, failed without saying why or assumed setup the user had not done.
- **Outcome.** Fixes were planned for a 1.9.1 patch and built as private candidates up to 1.9.15. None was published. On 18 December the owner suspended the 1.9 line after the signed 1.9.15 build and opened `feat/1.10-trim` to simplify the product instead ([decision 175](campaigns/workbench-v2/decisions.md)).
- **Records.** [1.9.1 repair plan](archives/roadmap/1.9.1/README.md), [1.9.12 notes](releases/release-1.9.12.md), [assignments through 1.9.15](history/campaigns/agent-assignments-through-1.9.15.md).

### Trim: AIRK 1.10 (18 to 24 December 2026)

- **Problem.** The 1.9 product had more features than could be made reliable: models, vector search, agent sessions and their records.
- **Outcome.** AIRK 1.10.0 replaced model-based retrieval with deterministic search. It removed the embedding and reranking models and vector search ([decision 177](campaigns/workbench-v2/decisions.md#decision-177--remove-gte-scoring-local-inference-and-vector-search-in-trim)), and agent launching, so that AIRK only helps to install its MCP entry and skills ([decision 190](campaigns/workbench-v2/decisions.md#decision-190--airk-only-helps-to-install-its-mcp-entry-and-its-skills)). Every index is rebuilt, and replacing 1.9 starts with new storage (decisions 176, 179 and 180). Workbench has Overview, Find and Map change, the six MCP tools stay, and search expressions ship as a preview ([decision 193](campaigns/workbench-v2/decisions.md#decision-193--search-expressions-and-the-query-builder-ship-in-110-as-a-preview)). Private candidates were numbered 1.9.201 to 1.9.207. 1.10.0, 1.10.1 and 1.10.2 were published on 24 December; 1.10.1 gave the AIRK tab in VS Code a shorter name so that Chat keeps its place, and 1.10.2 stopped VS Code from telling agents that AIRK is unavailable.
- **Records.** [Design](drastically-simplify.md), [implementation plan](trim-plan.md), [delivery record](campaigns/trim/ledger.md), decisions 176 to 193 in the [decision record](campaigns/workbench-v2/decisions.md#decision-176--rebuild-every-index-for-110), release notes for [1.10.0](releases/release-1.10.0.md), [1.10.1](releases/release-1.10.1.md) and [1.10.2](releases/release-1.10.2.md), [known issues](releases/known-issues.md), [working-method retrospective](drastic-method.md).

### Documentation archive (24 December 2026)

- **Problem.** Many pages in the current folders described versions before 1.10, and the entry pages sent readers to them.
- **Outcome.** Pages that do not apply to 1.10 moved to `docs/archives/` with a notice and a link to the current page, and the entry pages were rewritten for 1.10.2.
- **Records.** [Plan](campaigns/docs-reorg/plan.md), [archive index](archives/README.md), [tooling](../scripts/dev/docs-reorg/README.md).

## 3. Release records

A Git tag shows that a version was tagged for release. Publication to GitHub Releases or the Marketplace is stated only where a record states it. "Candidate" means a local build for testing that its record says was not published.

| Versions | Dates | Status in the records | Content |
| --- | --- | --- | --- |
| [0.1.0](releases/release-checklist-0.1.0.md) | 14 October | Review checklist | First release review |
| [1.0.0](releases/release-1.0.0.md) | 16 October | Tagged `v1.0.0-build.7` | First stable release preparation |
| [1.1.0](releases/release-1.1.0.md), [1.1.1](releases/release-1.1.1.md), [1.1.2](releases/release-1.1.2.md) | 17 October | Published (records and tags) | Workstation sizing; dashboard, storage and recovery; agent connection setup |
| [1.1.3](releases/release-1.1.3.md), [1.1.4](releases/release-1.1.4.md) | 18 October | Tagged | Usage & Savings; code review improvements |
| [1.2.0](releases/release-1.2.0.md), [1.2.1](releases/release-1.2.1.md), [1.2.2](releases/release-1.2.2.md), [1.2.3](releases/release-1.2.3.md), [1.2.4](releases/release-1.2.4.md) | 20 to 21 October | Tagged, except 1.2.1 | One current index; documentation refresh; semantic indexing fix; Agent Lean default; contention and diagnostics |
| [1.2.5](releases/release-1.2.5.md) | 22 October | Candidate, not released | Superseded by 1.3.0 |
| [1.3.0](releases/release-1.3.0.md), [1.3.1](releases/release-1.3.1.md) | 22 October | Tagged | Tool retirement; independent project workers |
| [1.3.2](releases/release-1.3.2.md) | 26 October | No tag | Empty-index publication fix |
| [1.4.0](releases/release-1.4.0.md), [1.4.1](releases/release-1.4.1.md), [1.4.2](releases/release-1.4.2.md), [1.4.3](releases/release-1.4.3.md) | 25 to 26 October | Candidates | Local service; upgrade progress; resource policy; storage recovery |
| [1.4.4](releases/release-1.4.4.md) | 26 October | Tagged | Storage admission and sizing corrections |
| [1.5.0](releases/release-1.5.0.md), [1.5.1](releases/release-1.5.1.md), [1.5.2](releases/release-1.5.2.md), [1.5.3](releases/release-1.5.3.md), [1.5.4](releases/release-1.5.4.md), [1.5.5](releases/release-1.5.5.md) | 26 to 27 October | 1.5.2, 1.5.4 and 1.5.5 tagged; the documentation index of the time calls 1.5.4 published | Explorer and its refinements |
| [1.5.6](releases/release-1.5.6.md), [1.5.7](releases/release-1.5.7.md), [1.5.8](releases/release-1.5.8.md), [1.5.9](releases/release-1.5.9.md), [1.5.10](releases/release-1.5.10.md), [1.5.11](releases/release-1.5.11.md), [1.5.12](releases/release-1.5.12.md) | 27 to 28 October | Development records; 1.5.12 tagged | Index management, recovery, update lifecycle, MCP negotiation, failure evidence |
| [1.6.0](releases/release-1.6.0.md) | 28 October | Tagged | INT8 offline models |
| [1.6.1](releases/release-1.6.1.md), [1.6.2](releases/release-1.6.2.md), [1.6.3](releases/release-1.6.3.md) | 29 October | Candidates, not published | Installer fixes; project removal; status and index directory migration |
| [1.6.4](releases/release-1.6.4.md) | 29 October | Public release (record and tag) | Runtime upgrades, project cleanup, diagnostics |
| [1.7.0](releases/release-1.7.0.md), [1.7.1](releases/release-1.7.1.md), [1.7.2](releases/release-1.7.2.md) | 30 October | Candidates; 1.7.2 tagged | Workbench and Explorer interface |
| [1.7.3](releases/release-1.7.3.md), [1.7.6](releases/release-1.7.6.md) | 30 to 31 October | Published stable releases | Marketplace images and promotion; review 2 follow-up |
| [1.8.7](releases/release-1.8.7.md) | 1 November | Tagged | Consolidates unpublished 1.8.0 to 1.8.6; read parity |
| [1.8.8](releases/release-1.8.8.md), [1.8.9](releases/release-1.8.9.md), [1.8.10](releases/release-1.8.10.md), [1.8.11](releases/release-1.8.11.md), [1.8.12](releases/release-1.8.12.md) | 3 to 7 November | Manual-test working builds | 1.9.0 research phases; simplified Indexing; notices and extension refresh |
| [1.8.14](releases/release-1.8.14.md), [1.8.15](releases/release-1.8.15.md), [1.8.16](releases/release-1.8.16.md) | 8 to 9 November | Unpublished; 1.8.16 stopped after failed acceptance | One AIRK; upgrade correction; clean-break baseline |
| [1.8.18](releases/release-1.8.18.md), [1.8.19](releases/release-1.8.19.md), [1.8.20](releases/release-1.8.20.md), [1.8.22](releases/release-1.8.22.md), [1.8.23](releases/release-1.8.23.md) | 9 to 10 November | Manual-test candidates; 1.8.22 failed, 1.8.23 stopped | Simplification closeout; empty installation; login startup; one resident process |
| [1.8.24](releases/release-1.8.24.md), [1.8.25](releases/release-1.8.25.md), [1.8.26](releases/release-1.8.26.md), [1.8.27](releases/release-1.8.27.md), [1.8.29](releases/release-1.8.29.md), [1.8.30](releases/release-1.8.30.md), [1.8.31](releases/release-1.8.31.md), [1.8.32](releases/release-1.8.32.md), [1.8.33](releases/release-1.8.33.md), [1.8.34](releases/release-1.8.34.md), [1.8.35](releases/release-1.8.35.md) | 12 to 13 November | Local Windows split candidates | Service, client and UI-only extension; installer corrections; index creation; open agent connections |
| [1.8.207](releases/release-1.8.207.md), [1.8.208](releases/release-1.8.208.md), [1.8.209](releases/release-1.8.209.md) | 15 to 24 November | Local source candidates | Arbiter final plan; local trust simplification; unified interface on loopback HTTP |
| [1.8.210](releases/release-1.8.210.md), [1.8.211](releases/release-1.8.211.md), [1.8.212](releases/release-1.8.212.md), [1.8.213](releases/release-1.8.213.md) | 30 November to 1 December | Local source candidates | Bearing study builds; setup receipt and hook route fixes |
| [1.8.214](releases/release-1.8.214.md), [1.8.215](releases/release-1.8.215.md), [1.8.216](releases/release-1.8.216.md), [1.8.217](releases/release-1.8.217.md), [1.8.218](releases/release-1.8.218.md), [1.8.219](releases/release-1.8.219.md) | 5 to 6 December | Workbench source candidates | Bundled gte scorer, portable setup, installed-suite fixes |
| [1.9.0](releases/release-1.9.0.md) | 13 December | Published stable release | Workbench v2; [GitHub release, Marketplace and downloads site](releases/release-1.9.0.md#publication-2026-12-13); the record also holds development checkpoints since 2 November |
| [1.9.12](releases/release-1.9.12.md) | 17 to 18 December | Notes for a private candidate, not published | The first Workbench journey of the 1.9 repair plan |
| [1.10.0](releases/release-1.10.0.md) | 24 December | Published stable release (tag `v1.10.0`; [delivery record](campaigns/trim/ledger.md)) | Deterministic search; a smaller Workbench, command line and agent setup; search expressions as a preview |
| [1.10.1](releases/release-1.10.1.md) | 24 December | Published stable release (tag `v1.10.1`; delivery record) | The AIRK tab in VS Code; a message when 1.9 is installed |
| [1.10.2](releases/release-1.10.2.md) | 24 December | Published on GitHub; the repository does not yet hold its publication record | Agents in VS Code see AIRK's tools directly |

Versions with no record in `docs/releases/`: 1.7.4, 1.7.5, 1.8.0 to 1.8.6 (consolidated in 1.8.7), 1.8.13, 1.8.17, 1.8.21, 1.8.28 (its successor's record says it was unused), 1.8.36 to 1.8.206, the private candidates 1.9.1 to 1.9.11 and 1.9.13 to 1.9.15, and the private candidates 1.9.201 to 1.9.207 that preceded 1.10.0. Dates in the table come from the records where they state one, and otherwise from the date the record was first committed.
