# AIRK Workbench concept

> **The mocks this document refers to were removed on 1 December 2026.** The Workbench v2 mocks are now the single set in [`design/ui-mocks.md`](../../design/ui-mocks.md). The removed files remain in Git history at commit `77af87a80`. Links below to mock files no longer resolve.


This folder holds a product-design exercise for a new AIRK Workbench: proposals, screen mockups, agent skill specifications and an MCP tool design. No production code, live MCP endpoint, hook behaviour or host integration was changed. Runtime behaviour has yet to be prototyped and validated.

**Start with [agent-workbench/summary.md](agent-workbench/summary.md).** It is the current proposal and indexes all 45 screens.

## Where the exercise started

The exercise began from the [Grok analysis](../../../../history/reviews/grok-analysis-2026-12-01/summary.md) and the [Neon analysis](../neon/summary.md). (The folder names are spelled `analyisis` in the repository.) The conclusion drawn from them:
- developers already have many ways to search;
- hook-based context injection offers little advantage.

The [Bearing actor study](../../../../history/campaigns/bearing/reports/actor-study-2026-12-01.md) is consistent with this: it delivered no Bearing facts in 36 treatment sessions.

The new direction is for AIRK to help people do three things:
- understand unfamiliar code and documents;
- decide what work is needed;
- prepare a purpose-built prompt for any coding agent.

All existing search capabilities stay.

## How the design evolved

1. **A workflow guide.** It spans requirements, research, design, development, refactoring, feature additions, performance, testing and review. Each stage connects to the next through reusable evidence, decisions, briefs and open questions. Someone outside the original conversation can learn what changed, why, under whose authority, with what consequences, and on what evidence. The idea extends across repositories and agents.

2. **A first proposal and an alternative.** The [first proposal](summary.md) has a PNG mock for each feature. A comparable alternative was informed by Orca ADE. In it, AIRK Workbench replaces AIRK Explorer and the old standalone chat-like Workbench inside the VS Code extension. The same experience is available through a localhost HTML interface and, potentially, an Orca ADE plugin.

3. **A conversation on every screen.** Each feature screen has its own conversation with an agent CLI that the user selects and configures. A developer, architect, writer or QA professional can give an ordinary instruction straight away. The agent keeps its normal ability to edit and run commands within its assigned folder or worktree and its permissions.
   - Opening a screen makes no model call.
   - A user who wants guidance clicks **Propose Options**. The selected agent researches alternatives.
   - **Use in draft** puts a chosen option into the composer for editing.

4. **Curated conversations.** Users can cull individual exchanges while keeping the same logical Workbench conversation. The screen shows exactly what the next agent will receive. Users can:
   - switch CLIs;
   - hand work to another agent;
   - seek an independent assessment without exposing the earlier recommendation.

   Conflicts among documents, code, owner decisions and observed behaviour are treated as first-class work.

## Context and hooks: the final direction

**Each screen prepares the agent's context.**
- **On entry,** the screen uses AIRK's index to retrieve a bounded starting packet suited to its purpose. Requirements might open with a governing passage and an acceptance example. QA might open with a failing fixture, the expected behaviour and the tested build.
- **Before each later message goes to the selected CLI,** the screen adds relevant material. It works from the new question, the current selection, the permitted history and the user's pins.
- **The user can inspect** what carried forward, what was added, why it was selected, and which revisions will travel.

**Hooks are recorders only.** Using hooks to enhance agent context is explicitly abandoned.
- A hook records actions and results that the chat harness already reported.
- It does not discover or reopen files, gather extra evidence, search the index, or inject facts into a prompt.
- A test launch without a witnessed completion stays **completion unknown**.
- On later turns, screens and agents can query the permitted history: what was tried, which build was tested, what remains unresolved, and what the next prompt should ask.

## Skills, MCP and Workbench Help

**Skills** ([skills.md](agent-workbench/skills.md)). A common base instruction block for configured CLIs, plus 41 distinct screen skills across the 45 screens. They cover:
- authority;
- readable sources versus writable roots;
- conversation curation;
- evidence quality;
- verification;
- handoffs.

**MCP** ([mcp.md](agent-workbench/mcp.md)). The surface stays small. AIRK currently gives agents `find_code`, `related_code` and `airk_help`. Three reads are proposed:

| Tool | Purpose |
| --- | --- |
| `workbench_help` | Search or reopen a short, cited Workbench guide from a bundled **Master Index**. Works offline with the local service and before a project opens. The Master Index uses AIRK's existing indexing and passage retrieval |
| `find_work` | Discover permitted decisions, briefs, changes, receipts and other work records |
| `read_work` | Open an exact record or source revision, or trace a supported chain from authority through action to consequence |

An ordinary connection has four tools: the three existing ones plus `workbench_help`. A bound Workbench connection adds the two private work reads, for six in all.

**Help** ([workbench-help.md](agent-workbench/workbench-help.md)). The Help design comes with three example guides in [master-index/](agent-workbench/master-index/):
- [curate the next turn](agent-workbench/master-index/curate-the-next-turn.md);
- [preview the next turn](agent-workbench/master-index/preview-the-next-turn.md);
- [switch CLI](agent-workbench/master-index/switch-cli.md).

## What is in this folder

| Path | Contents |
| --- | --- |
| [summary.md](summary.md) and [images/](../../design/images/) | The first planning and supervision proposal, with 32 feature mocks |
| [mockups/](../../design/mockups/) | The renderer and data that produce the first proposal's mocks |
| [agent-workbench/summary.md](agent-workbench/summary.md) | **The current proposal**: screen-local agents, with an index of all 45 screens |
| [agent-workbench/compare.html](../../design/ui-mocks.md) | An offline comparison of the first 44 alternative screens: quiet entry, requested options and selected direct-action examples. Its older "Hook context" label is superseded by screen-owned indexed context |
| [agent-workbench/skills.md](agent-workbench/skills.md), [mcp.md](agent-workbench/mcp.md), [hooks.md](agent-workbench/hooks.md) | Proposed agent instructions, tool contracts and recording boundaries |
| [agent-workbench/workbench-help.md](agent-workbench/workbench-help.md) and [master-index/](agent-workbench/master-index/) | The Help design and its three example guides |
| [agent-workbench/images/](../../design/images/) | The screen mocks. The newest screen, Workbench Help, is shown in three states ([quiet](../../design/images/45-workbench-help-quiet.png), [options](../../design/images/45-workbench-help-options.png), [follow-up](../../design/images/45-workbench-help-direct.png)). The follow-up carries the curation guide forward, and adds the handoff guide when the user asks whether switching CLIs restores excluded messages |
| [agent-workbench/mockups/](../../design/mockups/) | The SVG sources, screen data and build script for the current mocks |

## Worked cases

Two cases run through the design:
- **A payout-format change,** where the Exporter and the Importer may have been tested against different builds.
- **A Manuscript export,** where the approved rule, the implementation and the QA output disagree about cut scenes.

Both show the intended outcome. A later reviewer can:
- recover the decision;
- inspect the surviving change;
- identify what the evidence establishes;
- turn the remaining gap into the next assignment.

## Status of checks

The latest documentation checks verified the three Help PNGs and 328 local links. The repository-wide check still stops at a missing historical artifact linked from `docs/history/campaigns/arbiter/back-to-rust.md`; that failure predates this work.
