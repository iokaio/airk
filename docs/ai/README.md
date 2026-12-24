# AIRK for AI agents: start here

You are an AI agent that has been pointed at this repository. This page is the one map for agents: it states what is current, names the owner of each kind of fact and gives the route for an agent that changes the repository. The five pages beside it summarize and link. Where a page here disagrees with a linked owner, the owner is right.

## Version and status rule

These pages describe AIRK 1.10.2, which is the current release and the source in this checkout. [1.10.2 release notes](../releases/release-1.10.2.md)

- Treat a statement about the product as current only when an owner in the table below supports it.
- Decisions 176 to 193 in the [decision record](../campaigns/workbench-v2/decisions.md#decision-176--rebuild-every-index-for-110) govern 1.10. An earlier decision in that record still applies unless a later decision or a contract replaces it.
- AIRK 1.10 has no AI model, vector search, PDF indexing, change history or agent launching. A document that describes one of these describes an earlier version.
- Pages under `docs/archives/` and `docs/history/` never describe 1.10. [current-and-historical.md](current-and-historical.md) gives the status of every other folder.

Each claim in these pages carries one label. **[current]** is implemented in this checkout according to the cited contract, decision or code. **[plan]** is decided or planned and not established as implemented. **[historical]** was true of an earlier version or a closed campaign.

## What AIRK is

AIRK (Artifact Indexing and Retrieval Kernel) is a local service that indexes a user's code and documents on their own machine and returns bounded, cited evidence to people and to coding agents. Agents reach it over MCP on loopback HTTP. People use a command line (`airk`, shortcut `rk`), a browser Admin and Workbench, and a VS Code extension. Source files are read-only inputs; indexes are derived and can be rebuilt. AIRK runs no planning loop and starts, contacts and searches for no agent program.

## The six tools

An agent connected to AIRK has six read-only tools: `project_overview`, `search`, `read_source`, `map_change`, `related_code` and `airk_help`. [MCP tools](../product/interfaces/mcp.md) owns what each accepts and returns.

`airk_help` answers questions about AIRK from the Help bundled with the installed build. For a question about an installed AIRK, prefer it to these pages, because it matches that build.

Catalogs of 16, 27, 28 or 29 tools, and a tool named `answer`, belong to earlier versions.

## Where each fact is owned

| Question | Owner |
| --- | --- |
| What does a command do? | [CLI reference](../cli-reference.md), generated from the parser |
| What does an agent tool accept and return? | [MCP tools](../product/interfaces/mcp.md) and the [tool schemas](../../crates/airk-core/src/agent_tools.rs) |
| How is AIRK structured? | [Architecture guide](../architecture/airk-architecture.md) |
| Which crate owns a behavior, and under which contract? | [Component contract map](../architecture/airk-architecture.md#component-contract-map), then that crate's `CONTRACT.md` |
| How is AIRK installed or upgraded? | [Installation](../../installers/guide/installation.md) and [upgrades](../../installers/guide/upgrades.md) |
| What is known not to work? | [Known issues](../releases/known-issues.md) |
| What was decided for 1.10, and why? | Decisions 176 to 193 in the [decision record](../campaigns/workbench-v2/decisions.md#decision-176--rebuild-every-index-for-110) |
| What was built, run and observed for 1.10? | [1.10 delivery record](../campaigns/trim/ledger.md) |
| What changed in each version? | [Release index](../releases/README.md) |
| What happened before, and why? | [Project history](../HISTORY.md) |
| Where is everything else? | [Documentation hub](../README.md) |

## Reading order

| Read | To learn |
| --- | --- |
| [overview.md](overview.md) | What AIRK is, why it exists and what it does not do |
| [how-it-works.md](how-it-works.md) | Processes, components and the data flow from indexing to retrieval |
| [trust-and-scope.md](trust-and-scope.md) | Who may read what, and what each interface is trusted with |
| [current-and-historical.md](current-and-historical.md) | Which documents describe the product now and which are records |
| [by-role.md](by-role.md) | How an architect, developer, QA engineer or technical writer can use AIRK |

## If you change this repository

To answer questions about AIRK, this page and its links are enough. To edit code or documents, read these before your first command, in this order:

1. [AGENTS.md](../../AGENTS.md): the standing rules for execution identity, authority, validation and commits.
2. The [current assignment](../campaigns/agent-current-work.md): the branch, the scope and the authorized actions.
3. The [component contract map](../architecture/airk-architecture.md#component-contract-map): find the `CONTRACT.md` that owns the behavior and read it before you change that behavior.
4. The row of the [validation matrix](../../CONTRIBUTING.md#agent-validation-matrix) that matches your change: it names the checks you must run.
