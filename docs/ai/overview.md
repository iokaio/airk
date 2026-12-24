# What AIRK is and why it exists

Part of the [agent entry set](README.md). Labels: **[current]**, **[plan]**, **[historical]**, as defined there.

## What it is

- **[current]** A local, per-user service (`airksvc`) that indexes code and documents and serves scoped, cited reads. One service stays resident per user and installation; indexing, cleanup and source watching run inside it. Source: [process model](../architecture/process-model.md), [decision 19](../campaigns/workbench-v2/decisions.md).
- **[current]** A command-line client (`airk`, shortcut `rk`) that carries the full command interface, including `airk open workbench` to open the browser Workbench. [CLI reference](../cli-reference.md)
- **[current]** Coding agents can call six MCP tools: `project_overview`, `search`, `read_source`, `map_change`, `related_code` and `airk_help`. [Agent tool catalog](../../crates/airk-core/src/agent_tools.rs)
- **[current]** Browser Admin and Workbench run on loopback. Install the extension from the Marketplace or use the VSIX for your platform. The extension includes the matching installer. [Extension guide](../../packages/vscode/README.md)
- **[current]** In **Agent setup** in Admin and VS Code Management, review the MCP entry and optional skills. The CLI equivalents are `airk mcp` and `airk skills`. AIRK starts, contacts and searches for no agent program. Admin **Usage** shows local call counts by client label, tool and indexed folder. [Agent setup](../product/setup/agent-integration.md) · [Usage](../product/usage/usage-reporting.md)
- **[current]** The service uses SQLite WAL for the local registry. Replacing AIRK 1.9 starts with an empty folder list: approve source folders again to build new indexes. [Upgrades](../../installers/guide/upgrades.md)
- **[current]** The service ranks indexed text and extracted facts deterministically. [Search execution](../product/interfaces/search-execution.md)

## Why it was created

AIRK began in October 2026 as a "local MCP power tool for coding agents": an agent working in a large repository spends much of its budget finding and reading files, and a local index can return the relevant definitions, uses and passages with their exact locations instead. Source: [1.0.0 release record](../releases/release-1.0.0.md), [decision record 001](../architecture/decisions/001-local-retrieval-kernel.md).

The design holds to a few commitments. Source for each: [architecture guide, principles](../architecture/airk-architecture.md#principles-and-vocabulary) and the standing rules in [AGENTS.md](../../AGENTS.md).

- **Local.** No cloud provider and no external database. Indexing and retrieval run on the user's machine.
- **Read-only sources.** The user's files are the authority. Indexes are derived state that can be rebuilt.
- **Cited results.** A result carries its original location, its indexed revision, and its errors and gaps. Truncation is disclosed.
- **Bounded work.** Each read has a budget that nested calls cannot reset.
- **No orchestration.** AIRK runs no planning loop and routes no models. The Workbench host that could launch an agent CLI for a turn was removed in 1.10.

## What two campaigns taught

Read these before proposing that AIRK push information into an agent's context or add a model that judges evidence. Both were tried.

- **[historical] Arbiter** (November 2026) tested whether local models that rerank and gather evidence reduce an agent's cost on software tasks. Its legacy models and commands were removed on 4 December 2026 (decision 72). Source: [Arbiter overview](../history/campaigns/arbiter/README.md).
- **[historical] Bearing** (29 November to 1 December 2026) tried to deliver one relevant repository fact to an agent through agent hooks. It was closed as a failure: an actor study delivered no facts in 36 treatment sessions, and two independent evaluations put the chance of a measurable benefit at about 1 percent. Source: [closure record](../history/campaigns/bearing/FAILURE.md).
- **[current]** AIRK installs no hooks and adds no context through them. The agent asks AIRK through tools; AIRK does not interrupt the agent.

## What 1.10 removed

Older documents describe these as present. None is in AIRK 1.10.

- **[current]** No embedding or reranking model and no vector search, so there is no model to choose, download or change. Ranking is deterministic; a small fixed [intent scorer](../../crates/airk-retrieval/src/intent.rs) that uses no embeddings remains in the retrieval crate. Source: [decision 177](../campaigns/workbench-v2/decisions.md#decision-177--remove-gte-scoring-local-inference-and-vector-search-in-trim).
- **[current]** No agent launching. AIRK only helps to install its MCP entry and its skills. Source: [decision 190](../campaigns/workbench-v2/decisions.md#decision-190--airk-only-helps-to-install-its-mcp-entry-and-its-skills).
- **[current]** No PDF indexing. PDF files are refused by name. Source: [`documents.rs`](../../crates/airk-ingest/src/documents.rs).
- **[current]** No reading of 1.9 storage. Every index is rebuilt for 1.10, and replacing 1.9 uses new storage. Source: decisions 176, 179 and 180 in the [decision record](../campaigns/workbench-v2/decisions.md#decision-176--rebuild-every-index-for-110).
- **[historical]** In 1.9.0, one Workbench in the browser, the editor and the terminal also asked a chosen agent CLI for help and saved a decision another person could verify. Source: [implementation plan](../campaigns/workbench-v2/implementation-plan.md).

## What to check before you rely on a claim

A statement that something is implemented describes source. Whether it was built into an installer, installed, and qualified on a given platform is recorded separately in the [1.10 delivery record](../campaigns/trim/ledger.md), the [release records](../releases/README.md), the [known issues](../releases/known-issues.md) and the [integrated test plan](../development/testing/integrated-suite.md). The project's own rule is that compilation is not runtime qualification and local success is not cross-platform qualification.
