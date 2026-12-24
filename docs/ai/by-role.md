# Using AIRK by role

Part of the [agent entry set](README.md). Labels: **[current]**, **[plan]**, **[historical]**, as defined there.

Use the scoped MCP tools from your coding agent, or run equivalent evidence workflows in the Workbench or CLI.

## What each role gains

| Role | The question they bring | What AIRK supplies |
| --- | --- | --- |
| Architect | Where does a proposed change reach? | **[current]** `map_change` gathers edit sites, tests, contracts and consumers. `related_code` follows one kind of relationship. |
| Developer | Where is this defined and used? | **[current]** Start with `project_overview`, then use `search` and `read_source` to inspect the cited code. |
| QA engineer | Is this claim supported by the indexed evidence? | **[current]** Inspect coverage and freshness, and reopen the citation with `read_source` to see the indexed passage. To check the saved file, run `airk verify <reference>`. |
| Technical writer | What source supports this product description? | **[current]** Search across folders and file types, then use `read_source` with a citation or original document locator. |

Tool inputs and limits are in the [agent tool schemas](../../crates/airk-core/src/agent_tools.rs). Command forms are in the [CLI reference](../cli-reference.md). Decision numbers refer to the [decision record](../campaigns/workbench-v2/decisions.md).

## Working well with the tools

- **Use the configured scope.** MCP uses the connection's starting scope or workspace default. If `scope_required` is returned, ask the user to configure one. [Agent setup](../product/setup/agent-integration.md)
- **Ask, then read.** Use `search` to locate a passage and `read_source` to inspect it. The tools return bounded results and say when they truncate.
- **Use `airk_help` for questions about AIRK itself.** It answers from Help bundled with the installed build, so it matches that build. Source: [Help contract](../../crates/airk-mcp/src/help/CONTRACT.md).
- **Keep the citation.** Retain the locator and indexed revision so another reader can check the evidence.
- **Check freshness before relying on old evidence.** Reopening a citation with `read_source` shows the indexed passage, not the saved file. To check the saved file before acting, read the freshness and verification result or run `airk verify <reference>`.
- **Do not expect pushed context.** AIRK adds nothing to your context through hooks. Source: decision 9.

## What to read to evaluate AIRK in each role

| If you evaluate as | Read | Then examine |
| --- | --- | --- |
| Architect | [how-it-works.md](how-it-works.md), [trust-and-scope.md](trust-and-scope.md) | The [architecture guide](../architecture/airk-architecture.md), the [contract map](../architecture/airk-architecture.md#component-contract-map), [`scripts/dev/boundary-exceptions.json`](../../scripts/dev/boundary-exceptions.json), the [decision records](../architecture/decisions/001-local-retrieval-kernel.md) |
| Developer | [CONTRIBUTING.md](../../CONTRIBUTING.md), [AGENTS.md](../../AGENTS.md) | The [validation matrix](../../CONTRIBUTING.md#agent-validation-matrix), [builds and CI](../development/ci-and-builds.md), the owning `CONTRACT.md` of the crate you touch |
| QA engineer | The [integrated test plan](../development/testing/integrated-suite.md) | The [suite](../../scripts/integrated-suite/README.md), the [known issues](../releases/known-issues.md), the [testing guide](../testing/guide.md), the [ignored-test inventory](../development/testing/ignore-triage.md), [read parity](../product/interfaces/read-interface-parity.md) |
| Technical writer | The [documentation hub](../README.md), [current-and-historical.md](current-and-historical.md) | The [Help contract](../../crates/airk-mcp/src/help/CONTRACT.md), the [installation guide source](../../installers/guide/README.md), the [history](../HISTORY.md) |

## Evidence of benefit

State this carefully when asked whether AIRK helps.

- **[historical]** The agent-cost studies of November 2026 found the best assistance saved 6 to 9 percent of an agent's cost, within the noise, and that Sonnet passed 34 of 34 and 57 of 60 coding tasks without help. Source: [Bearing closure record](../history/campaigns/bearing/FAILURE.md), "Why it failed".
- **[current]** Workbench gathers cited evidence. Use the coverage and freshness shown with a result when assessing what it supports.
