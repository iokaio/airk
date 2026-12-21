# Using AIRK by role

Part of the [agent entry set](README.md). Labels: **[current]**, **[plan]**, **[historical]**, as defined there.

Workbench is designed around four roles, each with a worked example on an invented workspace. If you advise a person in one of these roles, or act in one yourself with AIRK's tools connected, start from the matching row. Sources: [design recommendations v2](../campaigns/workbench-v2/design-recommendations-v2.md), which governs the four role flows, and the [role fixtures](../../fixtures/workbench-v2/README.md).

## What each role gains

| Role | The question they bring | What AIRK supplies | Fixture |
| --- | --- | --- | --- |
| Architect | Does the implementation honor the contract? Where does a proposed change reach? | **[current]** `related_code` for the locations a change touches; `find_code` for definitions and uses; `read_document` for the contract text with section, table and cell locators; a saved recommendation with citations | [architect](../../fixtures/workbench-v2/architect) |
| Developer | Where is this defined and used? What should I read before editing? | **[current]** `find_code` and `related_code` from the agent or from `airk find` and `airk related`; covering tests as a tool turned on in settings, and `airk overview` for what a folder holds | [developer](../../fixtures/workbench-v2/developer) |
| QA engineer | Is this claim supported by evidence, and was the evidence there when the decision was made? | **[current]** Saved records that keep each citation's root, locator, revision and content hash; a hold decision when evidence is missing and a later decision when it arrives; `airk case run` for a witnessed check (decision 60) | [qa](../../fixtures/workbench-v2/qa) |
| Technical writer | Is this sentence true of the product? | **[current]** Search across code and Word, Excel and PowerPoint documents; `read_document` with original locators; a saved wording approval tied to its sources | [writer](../../fixtures/workbench-v2/writer) |

Tool inputs and limits are in the [agent tool contract](../../crates/airk-core/src/agent_assist/CONTRACT.md). Command forms are in the [CLI reference](../cli-reference.md). Decision numbers refer to the [Workbench decisions](../campaigns/workbench-v2/decisions.md).

## Working well with the tools

- **Name a scope.** Each MCP read takes `index_ids`, `index_set_ids` or `workspace`. Source: [MCP tools](../product/interfaces/mcp.md).
- **Ask, then read.** `find_code` locates; open the cited lines yourself when you need more than the returned passage. The tools return bounded results and say when they truncate.
- **Use `airk_help` for questions about AIRK itself.** It answers from Help bundled with the installed build, so it matches that build. Source: [Help contract](../../crates/airk-mcp/src/help/CONTRACT.md).
- **Keep the citation.** A locator and revision let a second reader check your claim. A saved record without them is an opinion.
- **Expect snapshots.** Saved evidence may be out of date, and AIRK says so. Re-read the source before acting on an old record. Source: decision 69.
- **Check trail coverage.** A file change row shows that a file changed during the turn. Read its coverage row before treating the list as complete. Per-agent attribution is future work. [Decision 88](../campaigns/workbench-v2/decisions.md)
- **Do not expect pushed context.** AIRK adds nothing to your context through hooks. Source: decision 9.

## What to read to evaluate AIRK in each role

| If you evaluate as | Read | Then examine |
| --- | --- | --- |
| Architect | [how-it-works.md](how-it-works.md), [trust-and-scope.md](trust-and-scope.md) | The [architecture guide](../architecture/airk-architecture.md), the [contract map](../architecture/airk-architecture.md#component-contract-map), [`scripts/dev/boundary-exceptions.json`](../../scripts/dev/boundary-exceptions.json), the [decision records](../architecture/decisions/001-local-retrieval-kernel.md) |
| Developer | [CONTRIBUTING.md](../../CONTRIBUTING.md), [AGENTS.md](../../AGENTS.md) | The [validation matrix](../../CONTRIBUTING.md#agent-validation-matrix), [builds and CI](../development/ci-and-builds.md), the owning `CONTRACT.md` of the crate you touch |
| QA engineer | The [integrated test plan](../development/testing/integrated-suite.md) | The [suite](../../scripts/integrated-suite/README.md), [known issues](../campaigns/workbench-v2/known-issues.md), [fixture compatibility](../development/testing/fixture-compatibility.md), the [ignored-test inventory](../development/testing/ignore-triage.md), [read parity](../product/interfaces/read-interface-parity.md) |
| Technical writer | The [documentation hub](../README.md), [current-and-historical.md](current-and-historical.md) | The [Help plan](../campaigns/workbench-v2/help-plan.md), the [Help contract](../../crates/airk-mcp/src/help/CONTRACT.md), the [history](../HISTORY.md) |

## Evidence of benefit

State this carefully when asked whether AIRK helps.

- **[historical]** The agent-cost studies of November 2026 found the best assistance saved 6 to 9 percent of an agent's cost, within the noise, and that Sonnet passed 34 of 34 and 57 of 60 coding tasks without help. Source: [Bearing closure record](../history/campaigns/bearing/FAILURE.md), "Why it failed".
- **[current]** Workbench does not claim to make an agent cheaper. Its claim is that a person can gather evidence, involve an agent, and leave a decision that another person can verify. Source: [implementation plan](../campaigns/workbench-v2/implementation-plan.md), "Delivery target".
- **[current]** The [agent table](../releases/release-1.9.0.md#agent-clis-and-permission-levels) lists supported modes by client. On Windows 1.8.227 all applicable console cases passed and five browser cases remained pending. The 1.8.228 recheck passed one fictional payout turn per client. [Installed results and limits](../releases/release-1.9.0.md#agent-clis-and-permission-levels)
