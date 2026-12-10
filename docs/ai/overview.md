# What AIRK is and why it exists

Part of the [agent entry set](README.md). Labels: **[current]**, **[plan]**, **[historical]**, as defined there.

## What it is

- **[current]** A local, per-user service (`airksvc`) that indexes code and documents and serves scoped, cited reads. One service stays resident per user and installation; indexing, cleanup and source watching run inside it. Source: [process model](../architecture/process-model.md), [Workbench decision 19](../campaigns/workbench-v2/decisions.md).
- **[current]** A command-line client (`airk`, shortcut `rk`) that carries the full command interface, including the interactive `airk workbench` console. Source: decisions 19, 31 and 32; [CLI reference](../cli-reference.md).
- **[current]** Six MCP tools for coding agents: `find_code`, `related_code`, `airk_help`, `read_document`, `trail_query` and `read_work`. Source: [agent tool contract](../../crates/airk-core/src/agent_assist/CONTRACT.md), decisions 8 and 64.
- **[current]** Browser Admin and Workbench run on loopback. The optional universal VSIX installs manually through **Extensions → … → Install from VSIX…**. In VS Code, **Themed** switches Workbench, Management and Help between AIRK style and the editor theme. [Extension guide](../../packages/vscode/README.md)
- **[current]** Workbench can start Claude Code, Codex, GitHub Copilot, Grok or Antigravity for a user-approved turn. [Agent CLI details](../releases/release-1.9.0.md#agent-clis-and-permission-levels)
- **[current]** The service uses SQLite WAL for the local registry. A supported 1.8.x registry converts once when it first opens after upgrade. Older versions cannot open the converted registry. [Upgrade compatibility](../releases/release-1.9.0.md#upgrade-and-compatibility)
- **[current]** Workbench scoring and indexing run on the CPU on every platform. Both models are built into the service as FP16 weights and run at FP32 with candle. MiniLM encodes indexed text. By default gte reranks Search results and selects Screen context offline. [Embedded CPU models](../product/indexing/embedded-models.md) · [Workbench scoring](../campaigns/workbench-v2/scoring-contract.md)

## Why it was created

AIRK began in October 2026 as a "local MCP power tool for coding agents": an agent working in a large repository spends much of its budget finding and reading files, and a local index can return the relevant definitions, uses and passages with their exact locations instead. Source: [1.0.0 release record](../releases/release-1.0.0.md), [decision record 001](../architecture/decisions/001-local-retrieval-kernel.md).

The design holds to a few commitments. Source for each: [architecture guide, principles](../architecture/airk-architecture.md#principles-and-vocabulary) and the standing rules in [AGENTS.md](../../AGENTS.md).

- **Local.** No cloud provider and no external database. Models run on the user's machine.
- **Read-only sources.** The user's files are the authority. Indexes are derived state that can be rebuilt.
- **Cited results.** A result carries its original location, its indexed revision, and its errors and gaps. Truncation is disclosed.
- **Bounded work.** Each read has a budget that nested calls cannot reset.
- **No orchestration.** AIRK does not plan, does not start agents on its own and does not route models. The one exception, decided 1 December 2026, is that a Workbench turn the user starts with a click may launch one selected agent CLI.

## What two campaigns taught

Read these before proposing that AIRK push information into an agent's context or add a model that judges evidence. Both were tried.

- **[historical] Arbiter** (November 2026) tested whether local models that rerank and gather evidence reduce an agent's cost on software tasks. Its legacy models and commands were removed on 4 December 2026 (decision 72); a small reranker remains. Source: [Arbiter overview](../history/campaigns/arbiter/README.md).
- **[historical] Bearing** (29 November to 1 December 2026) tried to deliver one relevant repository fact to an agent through agent hooks. It was closed as a failure: an actor study delivered no facts in 36 treatment sessions, and two independent evaluations put the chance of a measurable benefit at about 1 percent. Source: [closure record](../history/campaigns/bearing/FAILURE.md).
- **[current]** As a result, hooks record activity and add no context (decision 9). The agent asks AIRK through tools; AIRK does not interrupt the agent.

## What it is now becoming

- **[current, in progress] Workbench v2.** One Workbench, in the browser, the editor and the terminal, where a person starts from a dispute, selected code, a previous test or a draft sentence, gathers indexed evidence, asks a chosen agent CLI for help, and saves a decision another person can verify. Source: [implementation plan](../campaigns/workbench-v2/implementation-plan.md).
- **[plan]** Before publication, the release workflow signs and notarizes the macOS installers for Apple silicon and Intel. Read the release notes for the gate and publication status. [1.9.0 release notes](../releases/release-1.9.0.md)

## What to check before you rely on a claim

A statement that something is implemented describes source. Whether it was built into an installer, installed, and qualified on a given platform is recorded separately in the [Workbench ledger](../campaigns/workbench-v2/ledger.md), the [release records](../releases/README.md) and the [integrated test plan](../development/testing/integrated-suite.md). The project's own rule is that compilation is not runtime qualification and local success is not cross-platform qualification.
