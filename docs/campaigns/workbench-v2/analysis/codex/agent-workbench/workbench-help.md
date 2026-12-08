# AIRK Workbench Help

> **The mocks this document refers to were removed on 1 December 2026.** The Workbench v2 mocks are now the single set in [`design/ui-mocks.md`](../../../design/ui-mocks.md). The removed files remain in Git history at commit `77af87a80`. Links below to mock files no longer resolve.


Open **Workbench Help** from any feature screen, or open it before choosing a project. Ask the selected CLI how to do something in the Workbench. It can answer with the exact control to use, what to expect, and a link to the passage behind its answer. A person browsing alone can search or open the same guides locally. The localhost interface, VS Code extension, Orca panel, and any agent connected to AIRK MCP share the same published guidance.

## Screen 45 in three states

| State | What the user sees |
| --- | --- |
| [Quiet entry](../../../design/images/45-workbench-help-quiet.png) | Help opens from Conversation. The Master Index supplies the applicable curation guide up front. The selected CLI is idle. The person can read the guide or type their own question. |
| [Propose Options](../../../design/images/45-workbench-help-options.png) | On request, the selected CLI suggests keeping a decision while excluding brainstorming, or inspecting exactly what will travel. Each suggestion points to a short guide. **Use in draft** puts the choice in the composer. |
| [Follow-up turn](../../../design/images/45-workbench-help-direct.png) | The person asks whether switching CLI will bring excluded messages back. The screen carries the curation passage and adds the handoff guide for this question. The answer cites both and explains how to check the next packet. |

![Workbench Help follow-up showing the added Master Index passage, the selected agent’s answer, and the cited guide](../../../design/images/45-workbench-help-direct.png)

The same preparation applies to every screen. Help draws on product documentation. Requirements, Design, Development, and QA draw on their authorized project sources and retained history. The screen retrieves a bounded starting packet locally and updates it for each subsequent user message sent to the CLI. The user can inspect and cull the effective packet. Hooks record the harness’s reported activity for later analysis. [Screen context design](summary.md#how-the-screen-builds-the-next-turn) · [Recorder boundary](hooks.md)

## The Master Index

The **Master Index** is a release-owned, read-only AIRK collection of small Workbench guides. Ship an already published, version-matched index with the local service. Use AIRK’s existing document ingestion, searchable passages, revision identity, and retrieval mechanisms. An empty workspace, unindexed folder, disconnected network, or lack of VS Code should still leave a usable local Help collection. It contains product instructions. Project documents, private conversations, and activity receipts stay in their own authorized stores.

Give each guide one user task, a stable guide ID, descriptive headings, applicable hosts and versions, a short procedure, and a visible success condition. Use terms people type as well as the control names shown on screen. A result should be short enough for the agent to quote the relevant action and link the reader to its source. These three proposal articles are examples of indexable inputs. **P1** identifies the illustrative publication in the mockups.

| Guide | Question it answers |
| --- | --- |
| [Curate the next turn](master-index/curate-the-next-turn.md) | How do I drop the brainstorm and keep the decision? |
| [Preview the next turn](master-index/preview-the-next-turn.md) | What will the CLI receive, and why was a passage added? |
| [Switch CLI with curated history](master-index/switch-cli.md) | Can a new agent continue without replaying excluded messages? |

Build a new publication alongside the active one on upgrade, validate the articles and their targets, then switch the active reference atomically. Keep a known-good local publication available during rebuild. Show its version when it differs from the installed UI. If a guide revision has expired, or the local collection cannot be served, say so and offer a retry or the compatible bundled guide. A historical citation must never silently open different instructions.

## How an agent uses Help

The proposed read-only MCP tool is `workbench_help`. Any connected agent can search or reopen a cited passage without an active Workbench turn or project grant. For example, `workbench_help(query="will switching agents restore excluded messages?", screen="conversation")` can return *Switch CLI with curated history → Check the receiving session*, its exact reference, and the applicable hosts. `workbench_help(ref=…)` opens that same passage. General AIRK service help stays with `airk_help`. Authorized project facts and receipts use `find_work` and `read_work`. [MCP contract proposal](mcp.md#workbench_help-guides-the-user)

The agent names the next control, explains the expected result, and cites the guide section. The host can offer **Open Curate conversation** as a navigation action. If the guide says a CLI must support controlled history, the screen checks the selected profile before promising that behavior. A Help answer alone cannot establish what a particular instance sent or change its session.

## Design checks

- Start with no project, no network, and no model turn. Browse a guide in localhost and ask a standalone MCP client for the same passage. Both resolve to the same publication and section.
- Issue the same question in VS Code and Orca. Host-specific steps can differ, and shared steps resolve to the same cited source. A broad query or a pasted project path cannot cross from Help into private work.
- Open Help from Conversation, then ask about switching CLI. Verify that the next-turn receipt shows the carried curation source and newly selected handoff passage, the reason for the addition, and the same exclusions as the preview.
- Query a missing topic, an obsolete reference, and an unavailable publication. Each has a distinguishable result. A failed update leaves the last usable version visible.

The screens and articles document a proposed feature. The gallery of earlier concepts is preserved for comparison. [Earlier screen gallery](../../../design/ui-mocks.md) · [All 45 screens](summary.md#screen-index)
