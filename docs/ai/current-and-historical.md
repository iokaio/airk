# What is current and what is historical

Part of the [agent entry set](README.md). Use this page to decide how much weight a document carries before you quote it.

## By location

| Path | Status | How to use it |
| --- | --- | --- |
| `crates/**/CONTRACT.md` | Current, authoritative | The owner of a component's behavior. Prefer it over any prose elsewhere |
| [AGENTS.md](../../AGENTS.md), [CONTRIBUTING.md](../../CONTRIBUTING.md) | Current policy | Binding on contributors |
| [docs/campaigns/workbench-v2/](../campaigns/workbench-v2/implementation-plan.md) | 1.9 delivery record | Decisions, implementation plan and [open issues](../campaigns/workbench-v2/known-issues.md) |
| [docs/campaigns/agent-current-work.md](../campaigns/agent-current-work.md) | Active | Check the scope and authority before acting. [Earlier assignments through 1.9.15](../history/campaigns/agent-assignments-through-1.9.15.md) are archived. |
| [docs/cli-reference.md](../cli-reference.md) | Current, generated | Exact commands of the source build |
| [docs/product/](../product/), [docs/architecture/](../architecture/airk-architecture.md), [docs/development/](../development/) | Current in intent, uneven in fact | Many pages open with dated notices and keep text from earlier versions. Check the date in the page and confirm against a contract or the decisions |
| [docs/releases/](../releases/README.md) | Versioned | Use each record for its named version. The records identify published releases and local candidates |
| [docs/history/](../history/README.md) | Historical | Closed campaigns, reviews and superseded plans. Evidence of what was tried, never of current behavior |
| [docs/split/](../split/split-plan.md), [docs/research/](../research/plan-v190.md), [docs/indexing/performance-plan.md](../indexing/performance-plan.md) | Historical campaigns kept at their paths | Their contracts are still cited by fixtures. Later decisions amend them |

## Campaign records

| Campaign | Status | Entry record |
| --- | --- | --- |
| Trim | AIRK 1.10.0 development · [release notes](../releases/release-1.10.0.md) | [Product plan](../drastically-simplify.md) · [Implementation plan](../trim-plan.md) |
| Workbench v2 | Delivered Workbench in 1.9.0 on 13 December 2026 | [Implementation plan](../campaigns/workbench-v2/implementation-plan.md) |
| Bearing | **Historical.** Closed as a failure, 1 December 2026 | [FAILURE.md](../history/campaigns/bearing/FAILURE.md) |
| Arbiter | **Historical.** Closed 29 November 2026; legacy stack removed 4 December 2026 | [Overview](../history/campaigns/arbiter/README.md) |
| Split | **Historical.** November 2026 | [Split plan](../split/split-plan.md) |
| Simplify, one resident process | **Historical.** November 2026 | [Simplification plan](../history/campaigns/simplify/simplify-plan.md) |
| One AIRK | **Historical.** November 2026 | [Plan](../history/campaigns/one-airk/one-airk.md) |
| Research for 1.9.0 | **Historical.** November 2026 | [Plan](../research/plan-v190.md) |
| Explorer, Workbench 1.7, Sidebar 1.1 | **Historical.** October 2026 | [Explorer](../history/campaigns/explorer/README.md), [Workbench 1.7](../history/campaigns/workbench-1.7/design.md) |

Three historical records still carry live duties. The [subscription and CLI guide](../history/campaigns/bearing/subscription-dispatch.md) governs how work is delegated to agent CLIs. The [study data retention list](../history/campaigns/arbiter/study-data-retention.md) names data that must never be deleted. The Arbiter [known issues](../history/campaigns/arbiter/knownissues.md) page still receives entries.

The [project history](../HISTORY.md) gives dates, outcomes and records for each campaign and release.

## Names that changed

Older documents use earlier names, and an automated rename left some passages ambiguous.

| You may read | Current meaning | Source |
| --- | --- | --- |
| `airk` as the service | `airksvc` | [Workbench decision 19](../campaigns/workbench-v2/decisions.md) |
| `airkctl` | `airk`, shortcut `rk`. The crate folder is still `crates/airkctl` | Decision 19 |
| "`airk` is the service only and `airk` is the client" | The first is `airksvc`, the second `airk` | Decision 19 |
| collection, project | Usually an index; see the [terms](../architecture/airk-architecture.md#9-terms-used-in-this-guide) | Architecture guide |
| Answer, Gather Context, Focus, Arbiter | Retired model features. Trim uses deterministic search. | [Workbench scoring contract](../campaigns/workbench-v2/scoring-contract.md) |
| `answer`, and catalogs of 16, 27, 28 or 29 MCP tools | Earlier tool catalogs. The current agent catalog has six tools | [Current catalog](../../crates/airk-core/src/agent_tools.rs) |
| Explorer | Earlier editor name. In 1.10 use AIRK Nav in the Activity Bar, Workbench and Admin | [Extension guide](../product/setup/vscode-extension.md) |
| Repository-root `CLAUDE.md` | [AGENTS.md](../../AGENTS.md) supplies the standing agent rules for Codex and Claude Code | [Decision 87](../campaigns/workbench-v2/decisions.md) |

## Rules of thumb

1. When two documents disagree, the order of authority is: the owning `CONTRACT.md` and the code, then the Workbench decisions by number, then product and architecture pages, then everything dated.
2. A date in a page's opening lines is a warning. Text below a "historical" or "dated" notice describes that date.
3. "Implemented", "candidate" and "built" do not mean published. Section 3 of the [history](../HISTORY.md#3-release-records) states what each release record claims.
4. The root [README.md](../../README.md) describes the current Trim source. Its collapsed “Development updates and earlier release history” block records earlier versions.
5. Older documents used 1.9.0 for development checkpoints. The release notes identify the release source, gate and publication status. [1.9.0 release notes](../releases/release-1.9.0.md)
