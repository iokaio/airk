# 1.9.1 fixes

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

AIRK 1.9.0 shipped on 13 December 2026, but a large share of its Workbench and Management features are unfinished, fail without saying why, or assume setup the user has not done. A new user cannot get from installation to a useful agent turn without help. **1.9 will not be announced until the fixes in this folder land in 1.9.1.**

Each file describes one area. It covers what the user sees, the causes in the code with file references, a proposed fix, tests, any decisions for the owner, and a "Findings covered" table. Nothing here is fixed yet, and the owner approves each fix before work starts.

[Owner manual checklist for the 1.9.1 candidate](manual-checklist.md)

## How this inventory was made

- **Owner reports.** The owner found the first seven defects by hand on a fresh laptop install (marked † below).
- **Independent audit.** Seven agents then audited every UI surface from source, each independently: Claude Opus 5.5, Claude Fable 5.2, Codex GPT-6.2 Sol, Codex GPT-6.2 Astra, Grok 4.6, Antigravity (Gemini 4 Neon) and Copilot (MAI Code 2). The surfaces were browser Management and Workbench, the VS Code extension, shared UI, the terminal Workbench and the installers.
- **Inventory size.** Together they inventoried between 177 and 255 component groups each, and recorded **379 findings**: 41 blocker, 189 major, 131 minor and 18 cosmetic.
- **Merging and checking.** Four writers merged duplicates and checked each headline claim against the code. Claims they found wrong were corrected or dropped; each file says which. Examples:
  - adding a folder does make it searchable;
  - the proposed scope-mismatch cause of Inspect passage and Add to context does not hold.
- **Coverage.** Every one of the 379 findings is covered by at least one file. 21 findings appear in two files because each file handles a different side of the problem.

The counts below are audit findings by their original severity, before merging. One fix often closes several findings.

## Fix order

Fix the foundations first. They make every other screen honest about what is ready, and they give each later fix one shared pattern for progress, errors and gating.

### 1. Foundations: setup, feedback and first run

| # | File | What it fixes | Blocker | Major | Minor | Cosmetic |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| 1 | [setup-readiness-and-first-run.md](setup-readiness-and-first-run.md) | One readiness checklist computed by the service: service, trust, index, vectors, project space, agent installed, connected and signed in, browser helper, scoring model and MCP scope. Controls are disabled with a visible reason until their step is done, and the same guided first run appears in browser Management, VS Code and the terminal | 4 | 9 | 3 | 0 |
| 2 | [action-feedback-and-errors-fix.md](action-feedback-and-errors-fix.md) | One pattern for every action: a busy state on the control, an inline error with Retry, a plain message and next step, and technical details. Replaces the shared top-of-page error that also marks the search failed, rewritten or raw error codes, and silent copy buttons | 3 | 7 | 9 | 0 |
| 3 | [installer-first-run-fix.md](installer-first-run-fix.md) | Every installer ends with a next step. Renames the "AIRK Admin" shortcut to "AIRK Management", corrects the macOS and Linux finish text and PATH advice, gives the plan page a correct title on fresh installs, and fixes README contradictions | 3 | 10 | 3 | 1 |
| 4 | [vscode-entry-points-fix.md](vscode-entry-points-fix.md) | The walkthrough completes only on real state; the status bar runs the fix it names; the Activity Bar view lists setup steps; untrusted and not-installed states are no longer silent; command titles and settings are tidied | 3 | 14 | 16 | 6 |

### 2. Projects and agents: getting to a first agent turn

| # | File | What it fixes | Blocker | Major | Minor | Cosmetic |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| 5 | [project-spaces-and-terminology-fix.md](project-spaces-and-terminology-fix.md) | One user-facing name for a project, which today is called an index set, project space, project, workspace or window scope. Removes dead ends before the first project, refreshes the picker, and shows "Make readable" only when it is needed | 4 | 9 | 3 | 0 |
| 6 | [management-workbench-navigation-fix.md](management-workbench-navigation-fix.md) † | A Workbench link in browser Management. "Search and evidence" and "Review" are no longer bare pickers, and "Open Workbench" works from an index on both hosts | 2 | 5 | 2 | 0 |
| 7 | [agent-chat-readiness-fix.md](agent-chat-readiness-fix.md) | Agents load when the Workbench opens, without a hidden "Choose or refresh clients". The browser helper command is named. Preview and Send say why they are disabled. Also fixes the fixed working folder, the dead "Allow sub-agents" checkbox, level, billing and agent names, and the terminal defaulting to Claude | 8 | 20 | 14 | 4 |
| 8 | [agent-discovery-fix.md](agent-discovery-fix.md) † | Finds agents outside fixed Windows folders and Gemini CLI. Browser Agents can show connection and sign-in. Replaces 16 hand-written agent lists with one catalog, and fixes MCP `scope_required` after connecting and the hidden Copilot registration gate | 2 | 16 | 6 | 0 |
| 8a | [gemini-workbench-agent.md](gemini-workbench-agent.md) | **Removed on 14 December 2026 by decision 135.** Owner scope addition: Gemini CLI as a full Workbench agent. A CLI qualification probe first, then detection, an ACP client, sign-in, permission mapping (a contract decision), edit witness, recording hooks, MCP connect and names | — | — | — | — |

### 3. Workbench: search, results and context

| # | File | What it fixes | Blocker | Major | Minor | Cosmetic |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| 9 | [design-sample-content-fix.md](design-sample-content-fix.md) | Removes the design storyboard's sample content from the product: role guides that search for "settlement date" or "Manuscript DOCX", scenario launchers such as "Review exporter patch", fixed review flows behind Run activity and Change reports, and case review that needs typed run IDs and SHA-256 values | 3 | 14 | 3 | 0 |
| 10 | [inspect-passage-fix.md](inspect-passage-fix.md) † | The inspected passage, or its error, appears where the user clicked, with a busy state, in both hosts | 2 | 6 | 1 | 0 |
| 11 | [add-to-context-fix.md](add-to-context-fix.md) † | Add to context works, or says why next to the result. Truncated sources no longer add nothing silently | 4 | 3 | 0 | 0 |
| 12 | [evidence-desk-actions-fix.md](evidence-desk-actions-fix.md) † | Evidence desk results get Inspect, Open, Add to context and Check citation in both hosts. The form says why it is disabled | 1 | 6 | 3 | 0 |
| 13 | [search-consistency-fix.md](search-consistency-fix.md) | The same search types and header search in both hosts, Load more, visible failure reasons, no hidden duplicate result list, whole-passage tree adds, usable saved searches and guide results, and "Index this folder" keeping its folder | 0 | 23 | 10 | 1 |
| 14 | [search-notices-collapse-fix.md](search-notices-collapse-fix.md) † | One search status line; outline, coverage, limit and scoring notices move into one collapsed "Search details" section | 0 | 3 | 0 | 0 |
| 15 | [context-briefs-conflicts-fix.md](context-briefs-conflicts-fix.md) | "+ Add to context" in Conflicts and reviews actually adds. Briefs open after a new search, removed items stop filling the 128-item cap, claim statements are kept, and a scope change no longer wipes the draft | 0 | 12 | 7 | 0 |
| 16 | [browser-workbench-navigation-fix.md](browser-workbench-navigation-fix.md) | Browser Workbench rail entries no longer reload the page and lose context. Back and bookmarks work, there is one navigation row, and records export copies what it says | 0 | 14 | 8 | 1 |

### 4. Management and terminal

| # | File | What it fixes | Blocker | Major | Minor | Cosmetic |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| 17 | [browser-management-pages-fix.md](browser-management-pages-fix.md) | Every browser Management page finishes its job: scoring and records settings, the verification plan, a restart that restarts, logs that keep the folder, Load more, correct Help links, a session gate with buttons, and usable Impact results | 2 | 24 | 23 | 4 |
| 18 | [index-build-display-fix.md](index-build-display-fix.md) † | Vector-build progress shows files with vectors and "Building vectors" instead of "0 of 0 captured files", on Overview, index details and the VS Code explorer | 0 | 2 | 1 | 0 |
| 19 | [terminal-workbench-fix.md](terminal-workbench-fix.md) | The console keys do what users expect: Enter runs, Ctrl+C exits. `airk workbench --web` reports the real failure, `airk open` gives feedback, and the decorative tab strip and always-refusing `send` are fixed | 3 | 5 | 12 | 0 |
| 20 | [vscode-management-fix.md](vscode-management-fix.md) | VS Code Management gets an Overview and the same navigation as the browser. Agent buttons say why they are disabled, and the export block is trimmed | 0 | 0 | 10 | 2 |

### 5. Consistency

| # | File | What it fixes | Blocker | Major | Minor | Cosmetic |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| 21 | [shared-catalogs-and-wording-fix.md](shared-catalogs-and-wording-fix.md) | One source for navigation destinations, which today has thirteen hand-written lists, plus host-aware Help links and rules for page and control labels | 0 | 1 | 1 | 0 |

## Related work

- [impl-plan.md](impl-plan.md): the work packages, the [finished screens](impl-plan.md#screens) they are built as, and the waves, checks and release gates for these fixes.
- [findings-tracker.md](findings-tracker.md): the status and proof of every audit finding.
- [simplification.md](simplification.md): a separate review of how busy each screen is and which controls and features to cut, with impact scores and [mockups](simplification-mockups/README.md). The owner's choices where it conflicted with this plan are recorded above.
- [drawings](drawings/README.md): the approved drawings of each 1.9.1 screen, with who approved them and where the corrections are.

## Owner choices between this plan and the simplification proposal (13 December 2026)

The simplification proposal ([simplification.md](simplification.md)) conflicted with this plan in 13 places. The owner decided them as nine choices; where the simplification won, the affected item's fix shrinks or changes as described. The owner also decided D-03: the Workbench agent conversation stays open by default and is collapsible.

| # | Decision | Recommendations | 1.9.1 item | Chosen | Result |
| ---: | --- | --- | ---: | --- | --- |
| 1 | D-04 | S-078, S-098, S-117, S-148, S-151 | 9 | Simplification | Role guides and review launchers leave Search. Role guides become Help articles; reviews start from "New review", a comparison or a saved record. #9 drops its neutral-launcher work. |
| 2 | — | S-067 | 16 | Simplification | The Workbench rail has 7 entries: Search, Evidence, Context, Activity, Records, one Management link and Help. #16 gives addresses and kept state to those 7 only. |
| 3 | — | S-072 | 13 | Simplification | "Pin to brief" lives in the opened passage; a result title opens the passage and each row keeps only "+ Add to context". #13 does not add Pin to every row. |
| 4 | D-09 | S-099 | 7 | Simplification | "Propose Options" and "Use in draft" are removed. The send row holds Preview and Send. #7 drops their repair. |
| 5 | — | S-124 | 20 | Simplification | VS Code Management Agents shows connections and their actions; each agent's skills, recording and policy move to a per-agent settings page opened from its row. |
| 6 | D-11 | S-132 | 4 | Simplification | The AIRK side bar always shows a small panel (setup state, Open Workbench, Open Management, recent projects) and never auto-opens the Workbench or closes itself. |
| 7 | — | S-134 | 4 | 1.9.1 plan | VS Code recovery commands stay listed in the Command Palette; running one that does not apply explains why. S-134 is rejected. |
| 8 | — | S-165 | 1 | 1.9.1 plan | Terminal Actions entries that cannot act yet stay listed with a reason (item #1's rule). S-165 is rejected; S-164's grouping still applies. |
| 9 | D-08 | S-160 | 19 | Simplification | The terminal header strip becomes a plain "[project] / [view]" label; F1 and typed commands switch views. #19 does not make it navigable. |

## Decisions the owner must make

Several files end with "Owner decisions". The ones that block implementation are:
- ~~**Project name.**~~ Decided 13 December 2026: "project" everywhere users see it (item 5).
- ~~**Workbench URLs.**~~ Decided 13 December 2026: each of the seven rail entries gets its own route (decision 109, item 16).
- ~~**Gemini CLI.**~~ Decided 13 December 2026: Gemini CLI becomes a full Workbench agent in 1.9.1 (item 8a). Replaced on 14 December 2026: AIRK supports Google Antigravity, not Gemini CLI (decision 135).
- ~~**Progress fields.**~~ Decided 13 December 2026: vector-build file counts are shown live beside the progress record and never saved (decision 110 as amended, item 18).
- **Sample content.** Which design-sample features are removed outright and which wait for real data: item 9.
