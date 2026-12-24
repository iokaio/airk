# AIRK project history

AIRK was built in about ten weeks, from a first commit on 13 October 2026 to version 1.10.2 on 24 December 2026, by one person directing AI coding agents. This page tells how the product changed as use and measurement showed what worked and what did not, and how the work itself was organized. It is for reviewers and for anyone curious how a product gets built this way.

The phase accounts below link to the repository records that support them. Where the records are silent or disagree, the page says so. "The owner" is the person who owns the project, called "the user" or "the maintainer" in older records. [Sources and limits](#sources-and-limits) says how the page was made.

## The story in two minutes

**October: a retrieval kernel for agents.** AIRK began as a narrow idea: index folders of code and documents on the user's own machine, and let an AI coding agent search them through the Model Context Protocol (MCP), with every result citing its source. The first design was a Rust program with a command line and a read-only MCP server. Use and measurement then drove three weeks of additions. Keeping old index generations was costly, so 1.2 kept one current index. Every editor window ran its own helper, so 1.4 added one service per user. The first editor panel was crowded, so 1.5 replaced it with the Explorer, and 1.7 added the first Workbench, where a person searches indexed files without an agent.

**Early November: the structure gives way.** An upgrade failed on 8 November, and two candidates failed installed tests and were stopped on 9 and 10 November. The simplification plan found that 57% of the last 200 commits touched three or more top-level components, and argued that an agent working in one context would keep missing affected code. The answer was consolidation: one executable, one resident process, then a split into a service, a command-line client and an extension without native code, with rebuilt indexes in place of migrations.

**Late November: two attempts to make agents measurably better.** Arbiter added optional local models to rerank and gather evidence. In its judged evaluations the model-assisted tool did not finish more tasks correctly than plain search. In a four-task comparison, offering its last prototype raised the agents' measured cost although both groups finished every task. Bearing then tried to put a useful repository fact into an agent's context through hooks. Its first study delivered none. A later test showed that a hook could deliver a fact, but the revised rule matched none of the planned pilot tasks, and the owner closed Bearing as a failure on 1 December.

**December: turn to the person, then cut.** Workbench v2 turned the product toward the person directing an agent: gather evidence, send it to a chosen agent, check what the agent did. It shipped as 1.9.0 on 13 December. The owner then found defects by hand on a fresh laptop install, and an audit by seven agents recorded 379 findings. After five days of repair candidates the owner suspended the 1.9 line and chose a much smaller product. AIRK 1.10.0, published on 24 December, removed the embedding and reranking models, vector search and agent sessions. What remains is deterministic: index approved folders, search them, read cited source and map what a change may affect.

**The method changed as much as the product.** The early records show plan documents, execution ledgers and an integrator. Later campaigns show agents from several vendors working in parallel under an AI coordinator, and then pairs in which one model writes and a model from another vendor reviews. The owner made the product decisions, tested installers by hand and authorized the later releases documented below. [How AIRK was built](#how-airk-was-built) gives the detail.

| Phase | Dates in 2026 | What started it | What the records show | What followed |
| --- | --- | --- | --- | --- |
| [Retrieval kernel](#a-retrieval-kernel-for-coding-agents-13-to-18-october-2026) | 13 to 18 Oct | Agents need narrow, cited local evidence | Early tags, public 1.1 releases and a review of what stayed unqualified | Indexing cost measured on 1.1.4 |
| [One current index](#one-current-index-12-and-13-19-to-26-october-2026) | 19 to 26 Oct | Retained index generations were costly and slow | Old indexes abandoned and rebuilt; Tantivy replaced by SQLite FTS5 | The first of several clean breaks |
| [Local service](#the-local-service-14-22-to-26-october-2026) | 22 to 26 Oct | One helper per window, no shared owner | One service per user owns workers and storage | A base for editor interfaces |
| [Interfaces for people](#interfaces-for-people-15-to-17-26-to-31-october-2026) | 26 to 31 Oct | A crowded first panel; search without an agent | Explorer, bundled INT8 models, first Workbench; two outside reviews | Hardening in 1.7.6 |
| [Speed and research](#speed-and-research-for-19-180-to-1812-31-october-to-7-november-2026) | 31 Oct to 7 Nov | A status timeout; open design questions for 1.9 | Faster first status in a small sample; research phases P1 to P14 | 1.9.0 not promoted |
| [Consolidation](#one-airk-and-simplification-7-to-10-november-2026) | 7 to 10 Nov | Fragile installs; code hard to change | Failed upgrade, two stopped candidates, one resident process | Structural rules; the split |
| [Split](#split-into-service-client-and-extension-10-to-15-november-2026) | 10 to 15 Nov | The product needed VS Code to install | Service, client, browser pages, signed installer | Agents connect with no token |
| [Arbiter](#arbiter-local-models-for-gathering-evidence-10-to-29-november-2026) | 10 to 29 Nov | Would a local model cut an agent's cost? | No gain in correct finishes; offering the last prototype cost more in a four-task comparison | Hooks tried next |
| [Bearing](#bearing-one-fact-through-agent-hooks-29-november-to-1-december-2026) | 29 Nov to 1 Dec | Put one true fact in the agent's context | The first study delivered no facts; a later hook trial succeeded, but the revised rule matched no pilot task | Closed as a failure |
| [Workbench v2](#workbench-v2-and-airk-190-1-to-13-december-2026) | 1 to 13 Dec | Help the person steer the agent | 1.9.0 published after a late interface rebuild | Defects found on a fresh install |
| [1.9 repair](#the-19-repair-plan-13-to-18-december-2026) | 13 to 18 Dec | 1.9.0 unfinished for a new user | 379 audit findings; candidates to 1.9.15, none published | Line suspended |
| [Trim](#trim-airk-110-18-to-24-december-2026) | 18 to 24 Dec | More features than could be made reliable | Models, vectors and agent sessions removed; 1.10.0 to 1.10.2 published | The current product |
| [Documentation](#documentation-for-110-24-december-2026) | 24 Dec | Pages described versions before 1.10 | Older pages archived; entry pages and this history rewritten | — |

<a id="2-efforts-in-order"></a>

## How the product changed

Each phase says what started it, what was tried, what the evidence showed, what was kept or dropped and what it led to. Version numbers are source versions. A version with a release record was not necessarily published; [Release records](#release-records) separates the two.

### A retrieval kernel for coding agents (13 to 18 October 2026)

**What started it.** Coding agents need narrow evidence from code and documents with little setup. The [design review](inspiration.md) looked at two existing projects, Munarium and VCP, and at a private local example. The useful workflow it found was workspace discovery, incremental updates, a status tool and MCP retrieval that returns cited passages for the agent to reason over. AIRK implements that workflow independently and copies none of their code.

**What was built.** [ADR 001](architecture/decisions/001-local-retrieval-kernel.md) chose an independent Rust kernel with a command line and a read-only MCP server. Extraction produces facts with their original locations. The design paired lexical search and exact facts in SQLite with a DiskANN vector index and local models supplied by the user. The first source scaffold had only the lexical and SQLite parts; the 0.1.0 review records the disk indexes and local inference as delivered. Clients need no Python bridge, model API key or database service. The first commit is dated 13 October. On 14 October an [architecture v2 plan](history/architecture-v2.md) was proposed to answer "what changed?" and "is this remembered evidence still usable?", and to extend extraction to more languages and formats; `git log` shows its phases committed the same day.

**What the evidence showed.** The [0.1.0 review](history/review-0.1.0.md) lists the correctness findings it fixed and, as plainly, what remained unqualified: a small MiniLM fixture and synthetic recall tests "do not establish general semantic quality", and Linux and macOS service lifecycle had no host evidence.

**Outcome.** Tags `v0.2.1-build.4` and `v1.0.0-build.7` are dated 16 October. Versions 1.1.0, 1.1.1 and 1.1.2 were published as GitHub releases on 17 October ([combined summary](releases/releases-2026-10-17.md)); they added workstation sizing, a dashboard and coding-agent connection setup. 1.1.3 added the Usage & Savings report and 1.1.4 applied a code review. The extraction and profile contracts of architecture v2 are maintained under [architecture/extraction/](architecture/extraction/v2-extraction-contract.md). Its change history was retired on 29 November 2026 ([retired change contract](archives/architecture/service/service-change-retention.md)). The records do not state one closing date for the whole v2 plan.

**Records.** [0.1.0 checklist](releases/release-checklist-0.1.0.md), [0.1.0 review](history/review-0.1.0.md), [1.0.0](releases/release-1.0.0.md), [code review plan](history/airkimprovements.md), [sidebar renderings](history/campaigns/sidebar-1.1/README.md), [architecture v2 plan](history/architecture-v2.md), [v2 ledger](history/architecture-v2-ledger.md), [v2 local qualification](history/v2-final-qualification.md).

### One current index (1.2 and 1.3, 19 to 26 October 2026)

**What started it.** Indexing kept searchable generations that were costly to store and slow to build. A [review dated 19 October](history/indexingenhancements.md) measured the 1.1.4 baseline and set a target of one current index with incremental updates.

**What was tried and decided.** The owner authorized abandoning all 1.1.x indexes: 1.2.0 rebuilds from source and has no reader for the old formats. This was the first of several clean breaks, a choice the project repeated whenever carrying old state would slow a change. 1.2.3 made the Agent Lean evidence level the default as "a product decision"; its record adds that the paired-agent task and broader performance qualification remained outstanding. On 21 October a [storage review](history/index-sharding-review.md) kept one current index, required a controlled comparison before any physical sharding and chose SQLite FTS5 to replace the Tantivy lexical engine; 1.3.0 shipped the replacement. Its measurements included a 100,000-file run that spent 1,117.97 seconds scanning and 2,256.50 seconds publishing.

**Outcome.** 1.2.2 and 1.2.4 fixed indexing stalls. 1.3.0 retired the MCP endpoint `airk_history`, which could no longer return anything once only one index was kept. 1.3.1 gave each collection its own worker, so projects sharing a storage root no longer block each other, and bundled an FP32 MiniLM model so that installation needed no download. 1.3.2 fixed publication for empty indexes.

**Records.** [1.2.0](releases/release-1.2.0.md) to [1.2.4](releases/release-1.2.4.md), [indexing plan](history/indexingenhancements.md), [21 October reviews](history/indexing-speed-review-2026-10-21.md), [1.3.0](releases/release-1.3.0.md), [1.3.1](releases/release-1.3.1.md), [1.3.2](releases/release-1.3.2.md), [tool retirement](history/unreleased-mcp-tool-retirement.md).

### The local service (1.4, 22 to 26 October 2026)

**What started it.** Each editor window and agent ran its own helper, with no shared ownership of indexing, models or storage.

**What was decided.** The [service plan](history/airkservice-architecture.md) made 1.4.0 "a clean break from the 1.3.x process, storage and client lifecycle". It states that the maintainer permits breaking minor releases at this stage, before adoption, and that measurements qualify the architecture and are not a condition for choosing it.

**Outcome.** A per-user native service took ownership of workers, shared inference, publication and maintenance. 1.4.0 to 1.4.3 were local candidates; 1.4.4 is tagged 26 October. Most documents under [archives/architecture/service/](archives/architecture/service/service-protocol.md) originate here.

**Records.** [Service plan](history/airkservice-architecture.md), [completion checklist](history/service-implementation-checklist.md), [requirements review](history/service-requirements-review.md), [1.4.4](releases/release-1.4.4.md).

### Interfaces for people (1.5 to 1.7, 26 to 31 October 2026)

**Explorer (1.5).** The first VS Code panel was "crowded and simplistic". The [Explorer design records](history/campaigns/explorer/README.md) show how its replacement was designed: a prototype and a requirements document were controlling, and an implementation plan addressed to Codex, a specification addressed to Claude Code, a design review in a file named for Grok and competitive research were commentary. The plan and the specification each claimed to be the final authority, and the record tells the reader to ignore both claims. The documents assumed 1.3.1 or a proposed 1.4 service, so the consolidated design was checked against the 1.4.4 code. 1.5.0 added the Explorer for evidence search, inspection and index management. 1.5.1 to 1.5.12 refined management, recovery and MCP negotiation. Tags exist for 1.5.2, 1.5.4, 1.5.5 and 1.5.12.

**Smaller offline models (1.6).** 1.6.0 replaced the FP32 MiniLM model bundled since 1.3.1 with two bundled INT8 variants. The [release record](releases/release-1.6.0.md) notes one experimental finding that shaped it: dynamic INT8 inference gave batch-dependent output, so the batch size is one. 1.6.4 is the public release that consolidated the unpublished 1.6.1 to 1.6.3.

**The first Workbench (1.7).** The [Workbench design](history/campaigns/workbench-1.7/design.md) added a second editor surface where a person queries an indexed project directly, with no agent. A fixed parser turns supported plain-English requests into visible, editable plans of read-only calls. The design replaced an earlier draft that ranked intents with MiniLM; it used a small fixed classifier so that plain English works on indexes without vectors. 1.7.0 to 1.7.2 added the Workbench.

**Two repository reviews.** An [independent review of 1.7.2](history/reviews/reporeview01.md) on 30 October advised trying AIRK only in a disposable virtual machine with non-sensitive data. It found a reachable XML parser weakness, installation that changed the host automatically, secrets that could persist in the index and a package it could not verify. 1.7.3 and 1.7.6 were published as stable releases; 1.7.6 answered the second review with setup review, native execution control, uninstall cleanup, data purge and an advisory gate. The release index dates the 1.7.6 publication 31 October; its tag is dated 30 October.

**Records.** [Explorer design records](history/campaigns/explorer/README.md), [1.5.0](releases/release-1.5.0.md) to [1.5.12](releases/release-1.5.12.md), [1.6.0](releases/release-1.6.0.md), [1.6.4](releases/release-1.6.4.md), [optimization rationale](archives/product/indexing/semantic-index-optimization.md), [Workbench 1.7 design](history/campaigns/workbench-1.7/design.md), [1.7.6](releases/release-1.7.6.md), [review 1 response](history/reviews/reporeview01-response.md), [review 2 response](history/reviews/review02-response.md).

### Speed and research for 1.9 (1.8.0 to 1.8.12, 31 October to 7 November 2026)

**Startup and tool performance.** A status request timed out in 1.7.6 and first responses were slow. On the installed 1.8.2, five new sessions all returned a first status, with a median of 2.29 seconds; a retained 1.7.6 example took about 5.5 seconds. The [performance report](performance-improvements-1.8.2.md) calls these observations from different campaigns and not a controlled comparison, and records that a separate corpus campaign found regressions and incomplete readiness on a large corpus. 1.8.7 consolidated the unpublished 1.8.0 to 1.8.6 work and made command-line and Workbench reads use the MCP handlers. `v1.8.7`, dated 1 November, was the last version tag until `v1.9.0`.

**Research for 1.9.0.** Projects, shared indexes, cross-project queries, source verification and reply detail needed design before a 1.9.0 release. Four studies dated 2 November fed a [research plan](research/plan-v190.md). A [source comparison with Copilot's search](research/copilot-search-analysis.md) found a concrete weakness: the lexical branch required every query term and ordered candidates by a stable ID, not by relevance. A [live evaluation](research/two-tier-indexing.md) found that the compact reply format broke a chained plan. A [design for projects and indexes](research/cross-project-indexing.md) set the hierarchy of project, indexes and source folders. The plan was implemented in phases P1 to P14 on working builds 1.8.8 to 1.8.12, which were Windows manual-test candidates. Its ranking review kept the existing ranker. The promotion to 1.9.0 did not happen in this period.

**Records.** [Optimization plan](history/optimizations.md), [performance analysis](performance-improvements-1.8.2.md), [1.8.7](releases/release-1.8.7.md), [research plan](research/plan-v190.md), [implementation ledger](research/implementation-v190.md), [design contracts](research/contracts-v190/README.md), [1.8.8](releases/release-1.8.8.md) to [1.8.12](releases/release-1.8.12.md), [branch review](history/reviews/branch-v190-review-2026-11-06.md).

### One AIRK and simplification (7 to 10 November 2026)

**One executable.** Several executables and launchers made installation and upgrades fragile. The [One AIRK plan](history/campaigns/one-airk/one-airk.md) of 7 November chose one native executable with an embedded model and a loopback MCP endpoint (1.8.14). An upgrade from 1.8.11 failed on 8 November, and the owner approved 1.8.16 as a clean-break baseline: earlier installations start from fresh state. The 1.8.16 candidate failed installed-editor acceptance three times, and work stopped on 9 November ([stop record](research/installer-stop-2026-11-09.md)).

**Why the code was hard to change.** The [simplification plan](history/campaigns/simplify/simplify-plan.md) measured the repository before proposing anything. Its headline: 57% of the last 200 commits touched three or more top-level components, and 30.5% touched five or more, so "an agent working inside one context window will keep missing a place". It found contracts mirrored by hand in three languages, 314 `#[path]` mounts that hid the module graph and tests that depended on timing. Several standing rules in [AGENTS.md](../AGENTS.md) match this plan's recommendations: one Rust owner for shared contracts, deletion only with evidence, test expectations independent of the code under test and no new `#[path]` mounts.

**One resident process.** The plan separated release stabilization from restructuring, and its milestones S1 to S7 were carried out on `feat/simplify`. On 10 November the owner decided that the service is the only resident process, with workers inside it, from 1.8.22. The same decisions reversed a narrowing that 1.8.19 had made "during implementation without the user's approval". Candidates 1.8.18 to 1.8.23 were manual-test builds; 1.8.22 failed manual testing and the 1.8.23 repair was stopped on 10 November at the owner's direction.

**Records.** [One AIRK plan](history/campaigns/one-airk/one-airk.md), [completion plan](history/campaigns/one-airk/one-airk-completion-plan.md), [implementation ledger](research/one-airk-implementation.md), [stop record](research/installer-stop-2026-11-09.md), [1.8.16](releases/release-1.8.16.md), [simplification plan](history/campaigns/simplify/simplify-plan.md), [S1 review](history/campaigns/simplify/s1-review.md), [handoff](history/campaigns/simplify/handoff-2026-11-10.md), [execution ledger](history/campaigns/simplify/one-process-ledger.md). That ledger continued to serve as the main execution record through the Arbiter work.

### Split into service, client and extension (10 to 15 November 2026)

**What started it.** The extension carried native binaries and owned installation, so the product could not be installed or used without VS Code.

**Outcome.** The [split plan](split/split-plan.md) produced a service-only executable, a command-line client, browser Admin pages and a UI-only universal VSIX, with a locally signed Windows installer. Candidates 1.8.24 to 1.8.35 were built on 12 and 13 November; 1.8.31 split `airk-cli` into ten crates. Its installed service never created its index catalog, so no index could be created and Admin had no listener; [1.8.32](releases/release-1.8.32.md) repaired that. The plan records the owner's choices as numbered decisions, U1 to U110. On 15 November the owner decided that agents connect to `/mcp` with no token (U110), accepting that any local process that can reach the loopback address can read every index.

**Records.** [Split plan](split/split-plan.md) with decisions U1 to U110, [contracts](split/contracts.md), [1.8.24](releases/release-1.8.24.md) to [1.8.35](releases/release-1.8.35.md).

### Arbiter: local models for gathering evidence (10 to 29 November 2026)

**The question.** Would an optional local model that reranks and gathers evidence reduce what an agent spends to complete software tasks?

**What was tried.** A [concept](history/campaigns/arbiter/concept.md) of 10 November became an implementation plan authorized on 15 November (candidate 1.8.207). MiniLM supplied candidates, a reranker called Focus ordered them, and a larger Context model judged what was missing and chose further reads. The MCP `answer` tool returned the resulting evidence packet.

**What the evidence showed.** On 21 November the owner dropped public question sets as the test and required an end-to-end evaluation on real indexes ([final plan](history/campaigns/arbiter/final-plan.md)). The [Arbiter history](history/campaigns/arbiter/README.md) and [evaluation reports](history/campaigns/arbiter/answer-evaluation/README.md) record what followed:

- On the ten AIRK baseline tasks, plain Search finished two correctly and Answer finished none. The baseline on a second repository finished none on any path.
- On 22 November the owner stopped that series and made Answer a multi-round local loop. Its first judged baseline of 100 sessions finished no task correctly on any path, and every Answer configuration took more tool turns than search.
- On 26 November an experiment gave the agent every required source span in its first reply. The agreed bar was 12 correct finishes of 20; the agent finished two.
- A single-model prototype called Gather Context followed. In four matched Sonnet pairs both arms finished every task, and offering the candidate cost 37.36% more at one price, so the [comparison](history/campaigns/arbiter/topical-index-research.md) advised against porting that prototype to Rust.

**What was concluded.** The retrospective of 28 November, ["Back to Rust"](history/campaigns/arbiter/back-to-rust.md), begins "We optimized the wrong measure": replies had been scored on whether they held relevant passages, not on which of the agent's own actions they replaced. It found that in three of four sessions the agent never called the tool, and those sessions still cost 27 to 78 percent more, most of it a fixed charge at session start. It kept the lexical index and proposed reaching the agent through hooks. In a later matched experiment, the hook configuration that named the tests covering an edit cost 6.2% less at one price across 14 coding pairs that passed in both arms.

**Changes made alongside.** The local trust plan removed loopback TLS and credentials (1.8.208, 23 to 24 November), a plain index store replaced the earlier storage (plan of 24 November), agent hooks were added (28 November) and index change history was retired (29 November).

**Outcome.** The owner accepted Arbiter's final phase as complete on 29 November. On 4 December, Workbench decision 72 ordered the legacy Arbiter and Focus models and commands removed, and 1.9.0 shipped without them.

**Unclear.** `docs/releases/` has no records for versions 1.8.36 to 1.8.206. A tag `models-1.8.201` is dated 15 November.

**Records.** [Arbiter history](history/campaigns/arbiter/README.md), [concept](history/campaigns/arbiter/concept.md), [final plan](history/campaigns/arbiter/final-plan.md), [evaluation reports](history/campaigns/arbiter/answer-evaluation/README.md), [Back to Rust](history/campaigns/arbiter/back-to-rust.md), [1.8.207](releases/release-1.8.207.md) to [1.8.209](releases/release-1.8.209.md).

### Bearing: one fact through agent hooks (29 November to 1 December 2026)

**The idea.** Make coding agents do better work by placing one relevant repository fact in the agent's context at the right moment, through the hooks that agent programs run around tool calls.

**What happened.** The actor study of 1 December delivered no Bearing facts in 34 measured treatment sessions and two shakedown sessions on candidate 1.8.211. The prompt gates rarely matched how agents and users phrased tasks, and several cases targeted switched-off code. A revised plan reduced the design to one fact: the link from a failed test to an edit made in the session. A count of 111 retained control sessions found such a link in about 19 percent, none of them on Cargo. A separate route test on 1.8.213 delivered the fact in 35 of 35 Cargo trials. The fact itself held up only for Rust. The C# and Python versions never passed review, because each round found new false facts, and narrowing them to be safe left nothing that real commands matched.

**Why it was closed.** Two independent evaluations put the chance of a measurable benefit at about 1 percent, and the owner closed Bearing as a failure on 1 December. The [closure record](history/campaigns/bearing/FAILURE.md) gives the reasons: as built, the fact would have fired on none of the 29 observed openings or the 12 planned pilot tasks, and the paid pilot never ran; it spoke when a test run failed, while agents went wrong when a run passed; and the planned comparison was too small to measure a benefit. Its lessons include "check delivery before reading results" and "count the opportunity first". Candidates 1.8.210 to 1.8.213 belong to this work. Workbench decisions 9 and 10 then stopped hooks from adding context.

**Records.** [Closure record](history/campaigns/bearing/FAILURE.md), [charter](history/campaigns/bearing/charter.md), [revised plan](history/campaigns/bearing/revised-impl-plan.md), [ledger](history/campaigns/bearing/ledger.md), [actor study report](history/campaigns/bearing/reports/actor-study-2026-12-01.md).

### Workbench v2 and AIRK 1.9.0 (1 to 13 December 2026)

**The change of direction.** The [goals](campaigns/workbench-v2/design/goals.md) of 1 December state it in one sentence: "AIRK stops trying to steer the agent and helps the person steer it." Four analyses were written independently, by Astra, Fable, Codex and Neon. A [design review](campaigns/workbench-v2/design-review.md) compared them, and the owner settled the eight questions on which they disagreed the same day. The aim was one place where a person gathers indexed evidence, asks a chosen agent program for help and leaves a decision another person can verify, in the browser, the editor and the terminal.

**What was delivered.** The service became `airksvc` and the client became `airk` (decision 19). Browser pages use a per-user local token (20, 25), and the MCP catalog has six tools (8, 64). `AGENTS.md` became the sole standing agent rules file (87). The turn trail records observed changes in the write folder (88). Combined reads use one membership-aware request plan with per-member published readers and delivery checks (89). Candidates 1.8.214 to 1.8.219 were built from 5 to 6 December. The numbers are entries in the [Workbench decisions](campaigns/workbench-v2/decisions.md).

**The release changed its scoring model and its inference engine.** The goals named a local Qwen model. On 3 December the owner chose the 0.6B Qwen3 reranker over the 4B one, because scoring only reorders results already found and the 4B model's download and memory were too large (decision 48). On 5 December the owner chose a bundled `Alibaba-NLP/gte-reranker-modernbert-base` scorer on ONNX Runtime instead (74), and on 7 December made indexing and scoring CPU-only (86). On 10 December the owner replaced ONNX Runtime with Candle for both MiniLM and gte, stored as FP16 weights and run at FP32. That is the combination 1.9.0 shipped. An index with vectors from the previous engine required an explicit reindex ([embedded CPU models](archives/product/indexing/embedded-models.md)).

**The last three days.** On 9 December 1.9 looked close to release. Installing 1.8.230 on the owner's machine on 10 December showed Management and Help screens that put raw results and JSON in front of users. The owner ordered mock-ups before implementation, required personal approval of every screen and required each control to be run against a real private service. An inventory listed 604 findings; the final audit found 564 corrected and 40 outside any route a user can reach. The control checks found functional defects that screenshots had hidden. Eleven test failures that predated the interface work shipped as known risks by the owner's choice. The [record of those days](history/campaigns/workbench-v2/release-1-9-final-days.md) lists what went poorly as plainly as what went well.

**Outcome.** Workbench shipped in [1.9.0 on 13 December](releases/release-1.9.0.md#publication-2026-12-13), after one rehearsal failed the Intel scorer self-test and another failed signing and notarization.

**Records.** [Implementation plan](campaigns/workbench-v2/implementation-plan.md), [decisions](campaigns/workbench-v2/decisions.md), [ledger](campaigns/workbench-v2/ledger.md), [known issues](campaigns/workbench-v2/known-issues.md), [installer notes](releases/workbench-v2-installer.md), [final three days](history/campaigns/workbench-v2/release-1-9-final-days.md).

### The 1.9 repair plan (13 to 18 December 2026)

**What started it.** The owner installed 1.9.0 on a fresh laptop and found seven defects by hand. Seven agents on different models then audited every interface surface from source and recorded 379 findings, 41 of them blockers. The [repair plan](archives/roadmap/1.9.1/README.md) concluded that a new user could not get from installation to a useful agent turn without help, and that 1.9 would not be announced until the fixes landed.

**What was tried.** Fixes were planned for a 1.9.1 patch and built as private candidates up to 1.9.15. Agents also tested the product as users would, driving the real screens ([user test record](archives/roadmap/1.9.1/user-test-run.md)). On 16 December that record states that no agent and surface combination had a confirmed pass, and that the one combination that ran had failed. On 17 December the owner accepted evidence of two passing scenarios for each of the nine agent and surface combinations, with a defined substitute where the client kept no transcript (decision 165). A separate [simplification proposal](archives/roadmap/1.9.1/simplification.md) reviewed 69 screen layouts and made 181 recommendations to remove or merge controls.

**Outcome.** None of the candidates was published. On 18 December the owner suspended the 1.9 line after the signed 1.9.15 build and opened `feat/1.10-trim` to simplify the product instead ([decision 175](campaigns/workbench-v2/decisions.md)).

**Records.** [1.9.1 repair plan](archives/roadmap/1.9.1/README.md), [1.9.12 notes](releases/release-1.9.12.md), [assignments through 1.9.15](history/campaigns/agent-assignments-through-1.9.15.md).

### Trim: AIRK 1.10 (18 to 24 December 2026)

**What started it.** The 1.9 product had more features than could be made reliable: models, vector search, agent sessions and their records. The [design](drastically-simplify.md) draws on Bearing: a hook had delivered reliably, but most pilot tasks involved a second affected location the fact never named. That supported testing a map the user asks for, and the design says it gives no estimate of adoption.

**What was decided.** The owner reported no production use of 1.9, so every index is rebuilt and no 1.9 data is read ([decision 176](campaigns/workbench-v2/decisions.md#decision-176--rebuild-every-index-for-110), then 179 and 180: "forget about backwards compatibility"). The embedding and reranking models and vector search were removed ([decision 177](campaigns/workbench-v2/decisions.md#decision-177--remove-gte-scoring-local-inference-and-vector-search-in-trim)), and so was agent launching: AIRK only helps to install its MCP entry and skills ([decision 190](campaigns/workbench-v2/decisions.md#decision-190--airk-only-helps-to-install-its-mcp-entry-and-its-skills)). One usage count was kept and narrowed to calls by agent, tool and folder (191). Search expressions were added late as a preview ([decision 193](campaigns/workbench-v2/decisions.md#decision-193--search-expressions-and-the-query-builder-ship-in-110-as-a-preview)).

**What the evidence showed.** Heavy testing was deferred to one final round ([working-method retrospective](drastic-method.md)). That round ran 5,710 tests on Windows with 2 failures, 5,350 on Linux with 8 and 5,342 on macOS with 6, and recorded 47 repair rows, about eight of them product defects. The owner's hand test of candidate 1.9.206 still found faults the suites had not, among them dialogs that locked the page and a service that ended with the program that started it. For the release itself the owner shortened the qualification, skipping the remaining Linux run and most Mac tests; the [delivery record](campaigns/trim/ledger.md) calls that a deviation from the written procedure.

**Outcome.** AIRK 1.10.0 replaced model-based retrieval with deterministic search. Workbench has Overview, Find and Map change, and the six MCP tools stay. Private candidates were numbered 1.9.201 to 1.9.207. 1.10.0 and 1.10.1 were published on 24 December, and the [release index](releases/README.md) lists 1.10.2 as published the same day. 1.10.1 shortened the name of the AIRK tab in VS Code so that Chat stays visible at the default width. 1.10.2 turns off VS Code's placeholder tool for MCP servers in new chats, where VS Code supports the setting and the user has not chosen a value; a chat that was already open keeps the placeholder.

**Records.** [Design](drastically-simplify.md), [implementation plan](trim-plan.md), [delivery record](campaigns/trim/ledger.md), decisions 176 to 193 in the [decision record](campaigns/workbench-v2/decisions.md#decision-176--rebuild-every-index-for-110), release notes for [1.10.0](releases/release-1.10.0.md), [1.10.1](releases/release-1.10.1.md) and [1.10.2](releases/release-1.10.2.md), [known issues](releases/known-issues.md), [working-method retrospective](drastic-method.md).

### Documentation for 1.10 (24 December 2026)

**What started it.** Many pages in the current folders described versions before 1.10, and the entry pages sent readers to them.

**Outcome.** Pages that do not apply to 1.10 moved to `docs/archives/` with a notice and a link to the current page, and the entry pages were rewritten for 1.10.2. Claude Code Opus 5.6 coordinated; Claude Fable 5.2 and GPT-6.2 Sol each wrote separate pages and reviewed the other's. This history was rewritten in the same work: Sol gathered the evidence, Fable wrote the page and Sol reviewed it against the records. The owner declined checks on an installed AIRK for this work, so it changed documentation only.

**Records.** [Plan](campaigns/docs-reorg/plan.md), [archive index](archives/README.md), [tooling](../scripts/dev/docs-reorg/README.md).

## How AIRK was built

AI agents wrote the code, the plans, the reviews, the tests and most of the records, and one person directed them. This section says how that work was organized and which agents did it, as far as the records show. Two limits apply. The October records rarely name the model that wrote a change. The commit history cannot fill the gap: the [first contributor rules](https://github.com/iokaio/airk/blob/5ca0eab46f20a10ed4f737bdd48779f48c77d605/AGENTS.md) require a human sign-off and forbid agent signatures, so a signature does not identify a coding model. The Git history available in this repository holds 21 commits with a Copilot co-author trailer, dated 29 and 30 November (`git log --all`).

### What the owner did

The owner set direction and made the product decisions, which the records number: U1 to U110 in the [split plan](split/split-plan.md) and 1 to 193 in the [Workbench decision record](campaigns/workbench-v2/decisions.md). The owner also installed candidates and found defects by hand, approved designs and screens, stopped work that was failing and set the terms for each release; the 1.9 and Trim records name the specific release approvals. From December some decisions are recorded as the AI coordinator's, made "under the user's overnight authorization" and open to the owner's revision.

### How the method changed

**Rules, plans and ledgers from the first day.** The source scaffold committed on 13 October holds `AGENTS.md` and an identical `CLAUDE.md`. Their rules fix the product's scope, forbid copying the reference projects and say "record unavailable checks honestly". Work followed plan documents with requirement IDs and phase gates. The first execution ledger, of 14 October, "records implementation separately from qualification" and lists an "integrator" as owner of each requirement without naming a model. The [architecture v2 plan](history/architecture-v2.md) of the same day already planned delegation: one integrator and at most three active subagents, each with its own files.

**Independent planning and review.** From late October the records show more than one reader on a question. The Explorer design brought together several design inputs, a host agent and a fresh Claude peer assessed 1.7.2 independently and then compared their findings, and a Codex reviewer challenged the simplification plan.

**Stops and handoffs written down.** When a candidate failed, the work stopped with a record of what was unfinished, as on [9 November](research/installer-stop-2026-11-09.md). On 17 November the agent rules were condensed, and campaign detail moved to a separate current-assignment page ([preservation map](history/superseded/agent-rules-migration.md)).

**Evaluation with fixed rules.** The Arbiter evaluation froze its scenarios and rubrics before the first judged run, used agents as test subjects and other models as judges, and required each report to say what was bad. Two walkthroughs, one by an OpenAI model and one by Claude Fable 5.2, traced how an agent gathers context with ordinary tools, and the design drew on both.

**Seats from several vendors.** Bearing ran Claude Code, Codex, Copilot and Grok in parallel, each seat in its own worktree and each implementing seat with its own build target. Its rules had the coordinator review the other seats' code and Codex review the Claude worker's, because "one model cannot independently review its own work", and later required a deep review of every case by a different vendor from its author ([parallel execution guide](history/campaigns/bearing/parallel-execution.md)). The records read for this page do not show whether every case received one. When integration backed up, a further Codex seat prepared merged commits for the coordinator to land ([ledger](history/campaigns/bearing/ledger.md)). One recorded lesson: a clean automatic merge still needs the native replay run before commit.

**A coordinator and an integration train.** Workbench v2 kept that arrangement under a Claude Code coordinator in Orca, the agent development environment the team used for the 1.9 work. One seat prepared commits and one landed them in batches (decision 50). The landing checks were extended three times within a week, twice after a narrow test selection had let stale tests through. A Management test of agent setup could have written hooks into the owner's real configuration. From then on, every test that touches agents redirects the agent configuration folders to private scratch folders and fails if one resolves outside them ([final days](history/campaigns/workbench-v2/release-1-9-final-days.md)). On 10 December the owner stopped intermediate CI pushes: CI runs once, after the local suites pass.

**From late review to pairs.** A [proposal written during the 1.9 work](roadmap/pairing.md) observed that agents mostly worked alone and were reviewed afterwards, so reviews found real defects late. On 14 December, with credits running short, the owner asked how useful each round between agents had been; the count stood at 132 assignments. The owner kept two first reviews for a large screen, sent their findings back as one batch with one recheck, ended Copilot's role as build partner and cut the planned user-test turns from about 85 to about 35, rotating agents so that all nine combinations were still used (decisions 140 and 143). On 17 December the Claude Code allowance was used up: every Claude worker seat moved to Antigravity, code review went to a Grok seat and only the coordinator stayed on Claude (decision 164). Trim then settled on pairs: one writer and one read-only reviewer from another vendor's model, both loading the same Rust engineering skill, with heavy tests deferred to one final round (decisions 181, 187, 188 and 192). The coordinator handed the same run to a fresh session at fixed limits; the ledger reaches generation 33. The [retrospective](drastic-method.md) calls its account of why this worked "interpretation, not measurement": it is one campaign with no control group.

**Agents as users and readers.** In the 1.9 repair work, agents drove the installed product through real agent programs and a second agent checked each result by another route. For the documentation work, eight fresh readers tested the pages and two more repeated the failed areas. The repeat answered all five routing questions and seven of ten everyday questions; the three failures were corrected afterwards and not tested again ([plan](campaigns/docs-reorg/plan.md)).

### Agents and models that built AIRK

Names are given as the records write them. "Used" means a record shows the work ran. "Assigned" means a record gives the role and the records read for this page do not show the result.

| Phase | Agents and models | Role | Status and record |
| --- | --- | --- | --- |
| October | None named | An "integrator" owns each row of the first ledger | The records do not say which model wrote the code |
| Explorer, 24 to 26 Oct | Codex; Claude Code; Grok | Audience of an implementation plan; audience of a specification; name on a design review file | Documents exist; the commits that delivered Explorer name no model ([design records](history/campaigns/explorer/README.md)) |
| Review, 30 Oct | A host agent and a Claude peer | Paired review of 1.7.2 | Used ([review](history/reviews/reporeview01.md)) |
| Simplification, 9 Nov | A primary agent with five read-only investigations; Codex | Analysis; independent review | Used; the primary model is not named ([plan](history/campaigns/simplify/simplify-plan.md)) |
| Split, 10 to 15 Nov | Codex | A review of the split and a review of its Admin pages | Documents exist ([plan that incorporates them](split/codex-plan.md)); models not recorded |
| Arbiter, Nov | Claude, assigned by the owner on 26 Nov in place of an earlier rule that OpenAI models do the implementation, testing and judging; Claude Fable 5.2; an OpenAI model | The single-stage Arbiter work, with Claude's verdicts labelled as its own; the two walkthroughs | Used ([execution ledger](history/campaigns/simplify/one-process-ledger.md), [Anthropic walkthrough](history/campaigns/arbiter/retrieval-strategy-anthropic.md)) |
| Bearing, 29 Nov to 1 Dec | Claude Code `claude-opus-5-5`; Codex `gpt-6.2-sol`; GitHub Copilot on `claude-sonnet-5.5`; Grok `grok-4.7`; Astra and Fable | Coordinator, reviewer and a separate worker; native work and the integration seat; cases; cases and review; the two closing evaluations | Used: the [guide](history/campaigns/bearing/parallel-execution.md) assigns the seats and the [ledger](history/campaigns/bearing/ledger.md) records the workers' returns ([closure](history/campaigns/bearing/FAILURE.md)). The [assignment record](history/campaigns/agent-assignments-through-1.9.15.md) shows this split replacing two entries of the same day that named Codex Sol as coordinator. `grok-4.7` is the Grok seat's recorded default |
| Workbench v2 analyses, 1 Dec | Astra, Fable, Codex, Neon | Four independent proposals | Used ([design review](campaigns/workbench-v2/design-review.md)) |
| Workbench v2, 1 to 13 Dec | Claude Code Opus 5.5; Codex `gpt-6.2-sol`, with up to four implementation seats assigned; Codex Astra; Copilot on MAI Code 2; Grok 4.7; Antigravity; a Claude Fable 5.2 worker | Coordinator; most implementation; design lead and the ONNX removal; code and security review; fixtures and review; inventory and verification; setting up the CI runners the owner approved | Used ([ledger](campaigns/workbench-v2/ledger.md), [final days](history/campaigns/workbench-v2/release-1-9-final-days.md)) |
| 1.9 audit, 13 Dec | Claude Opus 5.5, Claude Fable 5.2, Codex GPT-6.2 Sol, Codex GPT-6.2 Astra, Grok 4.6, Antigravity (Gemini 4 Neon), Copilot (MAI Code 2) | Seven independent audits | Used ([repair plan](archives/roadmap/1.9.1/README.md)) |
| 1.9 repair, 13 to 18 Dec | Claude Code Opus 5.5; Codex Sol, Claude Opus and Antigravity; Codex Astra; Fable, then Antigravity; Grok 4.6 | Coordinator; fix lanes; driver of the user tests; checker; code review | Used ([user test record](archives/roadmap/1.9.1/user-test-run.md), decision 164) |
| Trim, 18 to 23 Dec | Coordinator: Codex Sol, then `gpt-6.3-astra`, `gpt-6.2-sol` and Claude Code `claude-opus-5-5`. Pairs: Sol with Grok or Antigravity (Gemini 4 Neon); Opus writing and Sol reviewing from 20 Dec; Sol writing and Antigravity reviewing from 21 Dec; trials of Sonnet 5.6 as writer, and of Opus 5.6 as writer with Sol reviewing | Coordination; writing; review | Used ([delivery record](campaigns/trim/ledger.md), decisions 181 and 192). The owner ended a trial of `gpt-6-luna` as reviewer |
| 1.10.1 and 1.10.2, 24 Dec | `gpt-6.3-astra` and `claude-fable-5-2` | Writer and reviewer | Used for 1.10.1; the 1.10.2 entry names the pair without a review receipt ([delivery record](campaigns/trim/ledger.md#airk-1101-is-published-24-december-generations-31-and-32)) |
| Documentation, 24 Dec | Claude Code Opus 5.6; Claude Fable 5.2 and GPT-6.2 Sol | Coordinator; each wrote separate pages and reviewed the other's. For this history Sol gathered the evidence, Fable wrote the page and Sol reviewed it | Used ([plan](campaigns/docs-reorg/plan.md)) |

The providers behind these names are Anthropic (Claude Code), OpenAI (Codex), GitHub (Copilot), xAI (Grok) and Google (Antigravity), as a [survey of the agent programs](campaigns/workbench-v2/design/alt-airk.original.md) of 2 December lists their publishers.

Some models appear in the records only as subjects or judges of tests. The Arbiter evaluation used Haiku agents and Sonnet judges. Claude Code on Sonnet 5.5 was the actor in the closing Arbiter study and in the Bearing actor study, which two Sonnet judges graded blind. The 1.9 user tests ran Claude Code on `claude-haiku-5-5`, Codex on `gpt-5.6-luna` and Copilot on `mai-code-2` as the agents a user would connect.

### Models inside the product

These ran inside AIRK or were evaluated for it. None of them wrote AIRK.

- **MiniLM** embedded indexed text for vector search. The first design used model files the user supplied. [1.3.1](releases/release-1.3.1.md#bundled-offline-model) bundled the FP32 `all-MiniLM-L6-v2`, and 1.6.0 replaced it with two INT8 variants. A fine-tuned candidate, MiniLM v2, was trained in the Arbiter work ([provenance](history/campaigns/arbiter/minilm-v2-TRAINING-NOTICES.md)); the bundled model kept the publisher's weights ([1.8.207](releases/release-1.8.207.md)). On 10 December MiniLM moved from ONNX Runtime to Candle. 1.10 removed it.
- **DiskANN** held the embeddings. It was the vector index chosen in the first design and was built after the first scaffold. 1.10 removed vector search.
- **A fixed intent classifier** proposes a plan when the parser does not recognize a plain-English request. It was trained in this repository from generated examples ([training notes](development/parser-training.md)), and its [record](../tools/parser-train/README.md) says it was not qualified to act without the user's confirmation. A [small fixed intent scorer](../crates/airk-retrieval/src/intent.rs) remains in 1.10.
- **Qwen3-Reranker-0.6B** (Focus) and **Qwen3-1.7B and Qwen3-4B** (Context) were the Arbiter models in the 1.8.x candidates. On 26 November a single stage on Qwen3-Reranker-4B was chosen in their place. Decision 72 of 4 December ordered the legacy models removed, and 1.9.0 shipped without them.
- **Alibaba-NLP's gte-reranker-modernbert-base** reranked Search results and selected passages for Screen context in 1.9. It replaced a planned Qwen reranker on 5 December and was removed in 1.10.

AIRK 1.10 ships without an embedding or reranking model. Indexing and retrieval run on the user's machine.

<a id="1-current-structure"></a>

## Reference: current structure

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

<a id="3-release-records"></a>

## Release records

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

## Sources and limits

This page was first written on 6 December 2026 from `docs/releases/`, the campaign plans and ledgers, [the current assignment](campaigns/agent-current-work.md) and `git log` on `feat/workbench2` at `e5291f222`, and its Workbench section was updated against integration commit `d2f2e69b7`. It was brought up to AIRK 1.10.2 on 24 December 2026 from the [1.10 delivery record](campaigns/trim/ledger.md), the [decision record](campaigns/workbench-v2/decisions.md) and the 1.10 release notes. The same day the narrative and the section on how AIRK was built were added from the records listed in each [phase section](#how-the-product-changed), the earlier versions of `AGENTS.md` and `git log`.

- **Depth of reading.** For the narrative, the long plans and ledgers were read at their openings, summaries and the entries cited, not in full. Details outside those parts may qualify a statement here.
- **Models.** A model's name is given as its record writes it, so the same model can appear under two spellings. "Used" and "assigned" are kept apart in the table above.
- **Volume.** The repository's first commit is dated 13 October 2026. It held 2,992 commits when this page was first written: 200 in October, 1,994 in November and 798 in the first six days of December (`git log` on `feat/workbench2`). The 1.9.0 and 1.10.0 releases each reached `main` as one squashed commit, so `main` shows far fewer; the full history stayed on the feature branches. These counts show volume, not quality.
