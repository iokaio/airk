# AIRK documentation

AIRK (Artifact Indexing and Retrieval Kernel) is a local service that indexes code and documents and returns cited evidence to people and coding agents. This page routes you to the right document and states which folders describe AIRK 1.10.6 and which are records of earlier work. A folder name alone does not tell you that, so use the [map](#map).

## Where to start

| You are | Start with | Then |
| --- | --- | --- |
| A user | The [README](../README.md): [install AIRK](../README.md#install) and run a [first search](../README.md#from-a-folder-to-a-cited-result) | `airk help`, the [command-line guide](cli.md), [agent setup](product/setup/agent-integration.md), [operations](operations.md) |
| A tester | The [testing guide](testing/guide.md) | [Send feedback](testing/guide.md#send-feedback) |
| A contributor | [CONTRIBUTING.md](../CONTRIBUTING.md) | The [architecture guide](architecture/airk-architecture.md) and its [component contract map](architecture/airk-architecture.md#component-contract-map) |
| An AI agent | [ai/README.md](ai/README.md) to answer questions about AIRK | [AGENTS.md](../AGENTS.md) before changing the repository |

## For reviewers

- **AIRK 1.10.6.** Read the [release notes](releases/release-1.10.6.md), [upgrade warning for excluded folders](releases/known-issues.md#moving-an-excluded-folder-before-the-first-refresh) and [checks for the change](campaigns/1.10.6/plan.md). The [release records](releases/README.md) distinguish the checkout from the latest published version.
- **Claims and limits.** The [README](../README.md) says what AIRK does and what it does not do. [Trust and scope](ai/trust-and-scope.md) says who may read what, and which limits the owner accepted.
- **What was checked for 1.10.2.** AIRK 1.10.2 is published as [v1.10.2](https://github.com/iokaio/airk/releases/tag/v1.10.2). On Windows, 441 VS Code, 494 Admin and 85 selected Rust tests, scoped Clippy and the repository checks passed. In a private VS Code 1.151.1, the first start wrote the routing setting and a value set by the user survived the next start. [1.10.2 record](campaigns/trim/ledger.md#airk-1102-agents-are-no-longer-told-that-airk-is-unavailable-24-december-generations-32-and-33)
- **What was not checked.** For 1.10.2, no agent turn ran with the changed extension, the record names no Linux or macOS run, and no installed, upgrade or fresh-install test is recorded. AIRK 1.10.0 shipped on a qualification that the owner shortened on all three platforms. [1.10.0 record](campaigns/trim/ledger.md#the-owner-accepts-19207-and-asks-for-the-release-of-1100-23-december-generations-29-and-30)
  - *Windows.* The signed build, the upgrade from 1.9.207, uninstall, a fresh installation, the VSIX and the portable ZIP were verified in place of the full local procedure.
  - *Linux.* The run was stopped with 1,639 native tests passed, six failed and 297 not started. One of the six failures is unexplained.
  - *Mac.* The full Mac test was waived. The Mac ran the checks that hosted CI runs on macOS. Separately, 1,922 of 1,924 native tests of the six affected crates passed; the other two need more open files than its SSH session allows and pass at the Terminal's limit.
- **Known issues.** [Known issues](releases/known-issues.md) lists every open issue with its workaround and status.
- **Boundaries.** In the code, clients call the service, and the lower crates do not depend on the higher ones. CI runs `scripts/dev/boundary_check.py`, which fails on a crate dependency outside the reviewed list. [Components and dependency direction](architecture/airk-architecture.md#3-native-components-and-dependency-direction) For access, the agent routes accept only a loopback caller under the same OS account, with the listener's exact Host and no browser Origin, and return only folders shared with agents. [HTTP read contract](../crates/airk-mcp/src/remote/CONTRACT.md) · [agent tools and sharing](../crates/airk-service/src/service_runtime/CONTRACT.md#agent-tools-t15)
- **Security.** AIRK serves one OS account on loopback, and agents use no token. [Trust and scope](ai/trust-and-scope.md#the-boundary) states the model, and the [local HTTP API](product/interfaces/local-http-api.md#what-still-guards-the-api) says what guards each route. [SECURITY.md](../SECURITY.md) says how to report a vulnerability and what purge does and does not delete.
- **Decisions.** [Decisions 176 to 210](campaigns/workbench-v2/decisions.md#decision-176--rebuild-every-index-for-110) govern 1.10. Each names who made it, and most give the reason. For example, decision 176 has every index rebuilt for 1.10 because 1.9 had no production use and keeping its readers and data conversion would have delayed the smaller product. [Decision 177](campaigns/workbench-v2/decisions.md#decision-177--remove-gte-scoring-local-inference-and-vector-search-in-trim) removed the embedding and reranking models and vector search.

## Map

**Current: these describe AIRK 1.10.6.** A page that keeps a passage about an earlier version marks it.

| Folder or file | Holds |
| --- | --- |
| [ai/](ai/README.md) | Short pages for AI agents: what AIRK is, how it works, its trust model and where each fact is owned |
| [testing/](testing/guide.md) | Volunteer testing in VS Code or with the service alone |
| [product/](product/) | `setup/`: installation, agent setup, the extension and Admin. `interfaces/`: the [MCP tools](product/interfaces/mcp.md), the local HTTP API and read behavior. `indexing/`: formats, storage and indexing policy. `usage/`: usage counts |
| [architecture/](architecture/airk-architecture.md) | The architecture guide with the component contract map, the process model and `service/` component pages |
| [tcp/](tcp/README.md) | How AIRK checks who owns a local connection, with before and after diagrams and links to the code |
| [development/](development/) | Builds, CI, signing, versioning, the release workflow and `testing/` |
| [releases/](releases/README.md) | One record per version, and the [known issues](releases/known-issues.md) |
| [cli.md](cli.md), [cli-reference.md](cli-reference.md), [headless-cli.md](headless-cli.md) | The command-line guide, the reference generated from the parser, and running AIRK without VS Code |
| [operations.md](operations.md), [agents-window.md](agents-window.md), [inspiration.md](inspiration.md) | Operating and recovering an installation; why AIRK 1.10 uses an ordinary VS Code window and not the Agents window; the projects that informed the design |
| [campaigns/agent-current-work.md](campaigns/agent-current-work.md) | The current assignment for agents working in this repository |

**Records and proposals.** These mostly preserve earlier procedures, decisions and plans. For 1.10 instructions, follow the current page that a record links to. The Trim and decision records hold observations and decisions about 1.10; read them for evidence.

| Folder or file | Holds | Status |
| --- | --- | --- |
| [archives/](archives/README.md) | Guides, interface pages and plans for earlier versions, moved on 24 December 2026 | Earlier versions. Each page names its versions and its 1.10 replacement |
| [history/](history/README.md) | Closed campaigns, dated reviews and superseded plans | Historical. Kept unchanged |
| [split/](split/split-plan.md) | The Split campaign of November 2026 | Closed. Kept at this path because wire fixtures and receipts cite its contracts |
| [research/](research/plan-v190.md) | The research plan for 1.9.0 and its contract fixtures | Closed. Kept at this path because tests read the fixtures |
| [indexing/](indexing/performance-plan.md) | The index store plan of 24 November 2026 | Closed. Its vector and change-history parts describe features that 1.10 removed |
| [campaigns/trim/](campaigns/trim/ledger.md) | The delivery record of 1.10.0 to 1.10.2: what was built, run and observed | A record. Read it for evidence, not for instructions |
| [campaigns/workbench-v2/](campaigns/workbench-v2/implementation-plan.md) | The delivery record of 1.9.0 | Historical, except the [decision record](campaigns/workbench-v2/decisions.md), which continues through decision 210 |
| [campaigns/docs-reorg/](campaigns/docs-reorg/plan.md) | The plan and decisions for this documentation reorganization | A record of December 2026 |
| [drastically-simplify.md](drastically-simplify.md), [drastically-simplify/](drastically-simplify/README.md), [trim-plan.md](trim-plan.md) | The design and the implementation plan of 1.10.0 | Delivered. The mockups and targets describe the design, not the release |
| [design/](design/screens/README.md) | The screen gallery of 1.9, and [research on local Git history](design/usinggit.md) | 1.9 screens. The research is not built |
| [roadmap/](roadmap/README.md) | Proposals and follow-up lists | Not commitments. The index says what shipped |

**Dated pages that stay in current folders.** These were not moved, mostly because a contract, a tool or a published link uses the path. Read each as a record of the version or date it names.

- [architecture/architecture.md](architecture/architecture.md), [architecture/decisions/](architecture/decisions/001-local-retrieval-kernel.md) and `architecture/extraction/`: the earlier architecture, three decision records and the extraction contract revisions.
- [product/interfaces/mcp-response-modes.md](product/interfaces/mcp-response-modes.md), [product/setup/upgrade-rebuild-fallback.md](product/setup/upgrade-rebuild-fallback.md) and [product/usage/usage-evaluation.md](product/usage/usage-evaluation.md): an interface contract of 1.4 to 1.8, the clean-break record of 1.8.16 and the retired Usage and Savings evaluation.
- [development/testing/user-scenarios.md](development/testing/user-scenarios.md): a scenario catalog written for 1.9.2.
- [performance-improvements-1.8.2.md](performance-improvements-1.8.2.md) and [drastic-method.md](drastic-method.md): a performance analysis of 1.8.2 and a retrospective on the 1.10 working method.
- `images/`, `workbench/images/` and `explorer/images/`: images that the extension, the downloads page and release notes use.

The [reorganization tooling](../scripts/dev/docs-reorg/README.md) holds the move maps and the reason for each kept path.

## Campaign names

A *campaign* is a named body of work with its own plan, decisions and ledger. A *ledger* is the running record of what was done and observed. The [project history](HISTORY.md) gives the dates, outcomes and records of each.

| Name | What it was | Status |
| --- | --- | --- |
| [Trim](drastically-simplify.md) | Deterministic search, a smaller Workbench and optional agent skills | Delivered in 1.10.0 on 24 December 2026 |
| [Workbench v2](campaigns/workbench-v2/implementation-plan.md) | One Workbench in the browser, the editor and the terminal, with embedded models for indexing and scoring | Delivered in 1.9.0 on 13 December 2026. 1.10 removed the models and agent launching |
| [Bearing](history/campaigns/bearing/FAILURE.md) | Putting one relevant repository fact into an agent's context through agent hooks | Closed as a failure, 1 December 2026 |
| [Arbiter](history/campaigns/arbiter/README.md) | Optional local models that rerank and gather evidence, with the agent-cost studies that tested them | Closed 29 November 2026 |
| [Split](split/split-plan.md) | Separating the service, the command-line client and a UI-only extension | Closed, November 2026 |
| [Simplify](history/campaigns/simplify/simplify-plan.md) | Restructuring the code and reducing AIRK to one resident process | Closed, November 2026 |
| [One AIRK](history/campaigns/one-airk/one-airk.md) | A single executable with a loopback MCP endpoint | Closed, November 2026 |
| [Explorer](history/campaigns/explorer/README.md) | The editor interface introduced in 1.5.0 | Closed, October 2026 |
| [Workbench 1.7](history/campaigns/workbench-1.7/design.md) | The first Workbench, introduced in 1.7 | Closed, October 2026 |
| [Sidebar 1.1](history/campaigns/sidebar-1.1/README.md) | Renderings of the first sidebar and usage report | Closed, October 2026 |
| [Research for 1.9.0](research/plan-v190.md) | The November 2026 research plan for projects, shared indexes and source verification | Closed |

## Glossary

Product terms such as index, publication and grant are defined in the [architecture guide](architecture/airk-architecture.md#9-terms-used-in-this-guide). Terms used in plans and ledgers, such as receipt, qualification, I1, I2 and I3, are in its [agent workflow glossary](architecture/airk-architecture.md#agent-workflow-glossary).
