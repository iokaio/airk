# AIRK documentation

> **AI agents:** read [ai/README.md](ai/README.md) first. It tells you what AIRK is, which documents are current and which are historical records.

AIRK (Artifact Indexing and Retrieval Kernel) is a local service that indexes code and documents and returns cited evidence to people and coding agents. This page is the map of its documentation. Each folder holds one kind of document, so you can tell from a path whether a page describes the current product or records past work.

[AIRK 1.10.2 release notes](releases/release-1.10.2.md) · [Release history](releases/README.md)

Search is lexical and needs no AI model. The service registry uses SQLite WAL. Coding agents connect through their own MCP client. The sun menu in Workbench, Admin and Help sets the palette. In VS Code, AIRK follows the editor theme until you choose Light or Dark. In the browser, it follows the system theme until you choose Light or Dark. Each host remembers its own choice. The release workflow signs and notarizes the macOS installers for Apple silicon and Intel. [What's new in 1.10.0](releases/release-1.10.0.md#search-and-review-evidence)

## Where to start

| You are | Start with | Then |
| --- | --- | --- |
| A user installing or running AIRK | [Service installation](product/setup/service-installation.md) and [manual VSIX installation](../packages/vscode/README.md#install-the-vs-code-extension-from-a-vsix) | [Agent setup](product/setup/agent-integration.md), the [command-line guide](cli.md), [operations](operations.md) |
| A volunteer testing AIRK 1.10 | [Testing guide](testing/guide.md) | [Send feedback](testing/guide.md#send-feedback) |
| A reviewer new to the project | The [1.10.2 release notes](releases/release-1.10.2.md) and [known issues](releases/release-1.10.2.md#known-issues) | [Project history](HISTORY.md), [architecture](architecture/airk-architecture.md), [Workbench decisions](campaigns/workbench-v2/decisions.md) and [roadmap](roadmap/README.md) |
| An architect | The [architecture guide](architecture/airk-architecture.md) | The [component contract map](architecture/airk-architecture.md#component-contract-map), [process model](architecture/process-model.md), [decision records](architecture/decisions/001-local-retrieval-kernel.md) |
| A developer | [CONTRIBUTING.md](../CONTRIBUTING.md) | [Builds and CI](development/ci-and-builds.md), the [Windows build guide](development/windows-local-build.md), the [repository tooling](../scripts/README.md) |
| A QA engineer | The [integrated installed suite](development/testing/integrated-suite.md) | [User testing](development/testing/user-scenario-testing.md) and its [scenarios](development/testing/user-scenarios.md), [Fixture compatibility](archives/development/testing/fixture-compatibility.md), [read parity](product/interfaces/read-interface-parity.md), [1.10.2 known issues](releases/release-1.10.2.md#known-issues), [1.9.0 issue list](campaigns/workbench-v2/known-issues.md) |
| A technical writer | This page and the [history](HISTORY.md) | The [Help plan](campaigns/workbench-v2/help-plan.md) and the [bundled Help contract](../crates/airk-mcp/src/help/CONTRACT.md) |
| An AI agent | [ai/README.md](ai/README.md) | The documents it routes you to |

## Map

| Folder | Holds | Status |
| --- | --- | --- |
| [ai/](ai/README.md) | A short set of documents written for AI agents: what AIRK is, how it works, its trust model, and which records are current | Current |
| [testing/](testing/guide.md) | Volunteer testing in VS Code or with the service alone | AIRK 1.10 |
| [product/](product/) | Product and user documentation. `setup/` covers installation, agent connection, the extension and Admin. `interfaces/` covers MCP tools, the local HTTP API and read behavior. `indexing/` covers formats, profiles, storage and indexing policy. `usage/` covers usage reporting | Current, with dated sections marked in each page |
| [architecture/](architecture/airk-architecture.md) | The architecture guide and its diagrams, the process model, `service/` component documents, `extraction/` profile contracts and `decisions/` (architecture decision records) | Current, with dated sections marked in each page |
| [development/](development/) | Builds, CI, signing, versioning, the release workflow, parser training and `testing/` | Current |
| [releases/](releases/README.md) | Versioned records for releases and candidates | Includes [AIRK 1.10.2](releases/release-1.10.2.md) |
| [campaigns/](campaigns/) | The [Workbench v2 delivery record](campaigns/workbench-v2/implementation-plan.md) and [current agent assignment](campaigns/agent-current-work.md) | See each campaign |
| [history/](history/README.md) | Closed campaigns, dated reviews and superseded plans | Historical; not current guidance |

A *campaign* is a named body of work with its own plan, decisions and ledger. A *ledger* is the running record of what was done and what was observed.

### Files at this level

| File | What it is |
| --- | --- |
| [HISTORY.md](HISTORY.md) | The project's efforts in order, with every release |
| [cli.md](cli.md), [headless-cli.md](headless-cli.md) | The command-line guide, and running AIRK without VS Code |
| [cli-reference.md](cli-reference.md) | Every command and its help text, generated from the parser |
| [operations.md](operations.md) | Operating and recovering an installation |
| [agents-window.md](agents-window.md) | Trying AIRK in the VS Code Agents window today |
| [inspiration.md](inspiration.md) | The projects that informed the design, and how AIRK stays an independent implementation |
| [performance-improvements-1.8.2.md](performance-improvements-1.8.2.md) | A dated performance analysis that published listings link to |

### Campaign names

The folders under `campaigns/` and `history/campaigns/` use the names the work was given at the time.

| Name | What it was | Status |
| --- | --- | --- |
| [Trim](drastically-simplify.md) | AIRK 1.10.0 design and implementation record for deterministic search, a smaller Workbench and optional agent skills. [Screens and specifications](drastically-simplify/README.md) · [Implementation plan](trim-plan.md) | [Implementation record](campaigns/trim/ledger.md) |
| [Workbench v2](campaigns/workbench-v2/implementation-plan.md) | One Workbench in the browser, the editor and the terminal, where a person gathers evidence, asks a chosen agent CLI for help and saves a decision. The service embeds MiniLM for indexing and gte for offline scoring on every platform. [Workbench decisions](campaigns/workbench-v2/decisions.md) | Delivered in 1.9.0 on 13 December 2026 |
| [Bearing](history/campaigns/bearing/FAILURE.md) | Putting one relevant repository fact into an agent's context through agent hooks | Closed as a failure, 1 December 2026 |
| [Arbiter](history/campaigns/arbiter/README.md) | Optional local models that rerank and gather evidence, with the agent-cost studies that tested them | Closed 29 November 2026; the legacy model stack was removed on 4 December 2026 |
| [Split](split/split-plan.md) | Separating the service, the command-line client and a UI-only extension | Closed, November 2026 |
| [Simplify](history/campaigns/simplify/simplify-plan.md) | Restructuring the code and reducing AIRK to one resident process | Closed, November 2026 |
| [One AIRK](history/campaigns/one-airk/one-airk.md) | A single executable with a loopback MCP endpoint | Closed, November 2026 |
| [Explorer](history/campaigns/explorer/README.md) | The editor interface introduced in 1.5.0 | Closed, October 2026 |
| [Workbench 1.7](history/campaigns/workbench-1.7/design.md) | The first Workbench, introduced in 1.7 | Closed, October 2026 |
| [Sidebar 1.1](history/campaigns/sidebar-1.1/README.md) | Renderings of the first sidebar and usage report | Closed, October 2026 |
| [Research for 1.9.0](research/plan-v190.md) | The November 2026 research plan for projects, shared indexes and source verification | Closed |

The [project history](HISTORY.md) gives the dates, outcomes and records of each.

### Folders kept at their original paths

These folders and files were not moved in the December 2026 reorganization, because code, test fixtures, packaging or published pages read their paths:

- [split/](split/split-plan.md): the closed Split campaign. Wire fixtures and receipts cite its contracts.
- [research/](research/plan-v190.md): the 1.9.0 research campaign. Tests read its contract fixtures.
- [indexing/performance-plan.md](indexing/performance-plan.md): the plain index store plan of 24 November 2026. The model catalog cites it.
- `images/`, `workbench/images/` and `explorer/images/`: images packaged into the extension, the downloads page and release notes.
- The files listed under "Files at this level", and the 43 dated records directly under [history/](history/README.md).

The [reorganization tooling](../scripts/dev/docs-reorg/README.md) holds the move map and the reason for each kept path.

## Glossary

Product terms such as index, index set, publication and grant are defined in the [architecture guide](architecture/airk-architecture.md#9-terms-used-in-this-guide). Terms used in plans and ledgers, such as receipt, qualification, I1, I2 and I3, are in its [agent workflow glossary](architecture/airk-architecture.md#agent-workflow-glossary).

## Rules for contributors and agents

Contributor policy is in [AGENTS.md](../AGENTS.md), the standing rules for repository agents, and [CONTRIBUTING.md](../CONTRIBUTING.md). The index this page replaced is kept as a [dated record](history/superseded/documentation-index-2026-12-06.md).
