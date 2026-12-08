# AIRK for AI agents: start here

You are an AI agent that has been pointed at this repository. Read this page first. It orients you in five short documents, then sends you to the authoritative sources. These pages summarize and link; they do not replace the contracts, plans and code they cite. Where a page here disagrees with a linked owner, the owner is right.

**Snapshot.** Updated 8 December 2026 against Workbench integration commit `d2f2e69b7`. The checked-in source version is 1.8.219. Version 1.9.0 is reserved and unreleased. Check [the release index](../releases/README.md) and [the current assignment](../campaigns/agent-current-work.md) for anything newer.

## What AIRK is, in one paragraph

AIRK (Artifact Indexing and Retrieval Kernel) is a local service that indexes a user's code and documents on their own machine and returns bounded, cited evidence to people and to coding agents. Agents reach it over MCP on loopback HTTP; people use a command line (`airk`, shortcut `rk`), a browser Admin and Workbench, and a VS Code extension. Source files are read-only inputs; indexes are derived and can be rebuilt. AIRK runs no planning loop, starts no agent on its own and routes no model.

## Reading order

| Read | To learn | Length |
| --- | --- | --- |
| [overview.md](overview.md) | What AIRK is, why it exists, what it does not do | Short |
| [how-it-works.md](how-it-works.md) | Processes, components, and the data flow from indexing to retrieval to the Workbench | Medium |
| [trust-and-scope.md](trust-and-scope.md) | Who may read what, and what each interface is trusted with | Short |
| [current-and-historical.md](current-and-historical.md) | Which documents describe the product now and which are records of past work | Short |
| [by-role.md](by-role.md) | How an architect, developer, QA engineer or technical writer can use AIRK, and what to read for each | Short |

## How claims are marked

Every claim in these pages carries one of three labels:

- **[current]**: implemented in the source on the snapshot branch, according to the cited contract, decision or code. Implemented in source does not mean released, installed or qualified on every platform. Evidence of qualification lives in the ledgers and release records.
- **[plan]**: decided or planned and not established as implemented by the cited source.
- **[historical]**: true of an earlier version or a closed campaign, and not current behavior.

## Rules that bind you if you change this repository

If your task is to edit code or documents here, you are a contributor. Read [AGENTS.md](../../AGENTS.md), the repository's standing agent rules, and [the current assignment](../campaigns/agent-current-work.md) before your first command. They govern execution identity, authority, validation and commits. If your task is only to understand or evaluate AIRK, these five pages and their links are enough to begin.

## If you need a fact these pages do not give

| Question | Owner |
| --- | --- |
| What does a command do? | [CLI reference](../cli-reference.md), generated from the parser |
| What does an agent tool accept and return? | [Agent tool contract](../../crates/airk-core/src/agent_assist/CONTRACT.md) |
| Which crate owns a behavior, and under which contract? | [Component contract map](../architecture/airk-architecture.md#component-contract-map) |
| What was decided for the current product? | [Workbench decisions](../campaigns/workbench-v2/decisions.md) |
| What was actually built, run and observed? | [Workbench ledger](../campaigns/workbench-v2/ledger.md) |
| What is known not to work? | [Known issues](../campaigns/workbench-v2/known-issues.md) |
| What happened before, and why? | [Project history](../HISTORY.md) |
| Where is everything? | [Documentation hub](../README.md) |
