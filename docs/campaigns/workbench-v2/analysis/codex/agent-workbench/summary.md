# AIRK Workbench with an agent at every screen

> **The mocks this document refers to were removed on 1 December 2026.** The Workbench v2 mocks are now the single set in [`design/ui-mocks.md`](../../../design/ui-mocks.md). The removed files remain in Git history at commit `77af87a80`. Links below to mock files no longer resolve.


Alternative product proposal · 1 December 2026

A developer opens a failing test in Workbench and types “Fix the v1 writer and run this fixture.” A writer opens a compatibility guide, sees an unfamiliar conflict, and clicks **Propose Options**. Both work with a CLI they selected, in a folder they assigned. The developer can go straight to the change. The writer can inspect the choices before deciding what work to commission.

In this design **Workbench becomes the AIRK workspace**. In VS Code it replaces AIRK Explorer and retires the separate chat-style AIRK Workbench. Search, indexes, evidence, assignments, reviews, and service navigation get explicit destinations in the new workspace. The normal VS Code file explorer continues to serve the editor. The complete new Workbench also runs at localhost, including file and folder selection, a diff viewer, and an agent conversation. An Orca panel presents the same features inside a selected worktree.

**[Open Workbench Help and its three screen states](workbench-help.md#screen-45-in-three-states)**. The [side-by-side comparison](../../../design/ui-mocks.md) preserves the 44 earlier screen studies and their 32 original counterparts. Screen 45 shows the revised context behavior shared by all screens. In the earlier artwork, the “Hook context” row is superseded by the screen’s indexed context preview. All pictured actions, results, and guide publications are illustrative. [Screen index](#screen-index)

## What changes for the user

| Moment | Original proposal | Screen-local agent alternative |
| --- | --- | --- |
| A developer understands the request | Assemble a brief, copy it to an agent, then associate the resulting run with the brief. | Type into the screen that holds the approved design or test. The selected CLI can inspect sources, edit its assigned root, run commands, and return a diff or receipt to the same screen. |
| An architect encounters an ambiguous boundary | Follow a reading path and compare alternatives in Workbench. | Keep the alternatives open while asking the agent to trace a caller, explain a disagreement, or draft the decision. The architect can interrupt and inspect the cited edge. |
| A writer needs a way into an unfamiliar task | Use a workflow recipe and gather evidence for a writing brief. | Open the passage and click **Propose Options**. The selected agent can suggest a source comparison or a redline, with the exact passage behind each suggestion. |
| QA or a later reviewer needs to establish what happened | Read the exported report and interrogate the record. | Open the disputed claim, ask an independent agent to reproduce it, inspect the native test result, and attach the finding to the original decision. |

The trade-off is operational. The original brief travels easily, even to an agent AIRK cannot drive. A live CLI can close the gap between understanding a change and making it, but AIRK now has to handle permissions, cancellation, partial edits, vendor-specific history, and the difference between an agent’s reply and an observed result. Keep the portable Markdown brief and report available in both designs.

## Two entrances to every screen

**Quiet entry.** The work product comes first. The user sees the selected passage, test, diff, or decision, the CLI profile, and its working root. The conversation has a composer, source attachment control, and **Propose Options** button. Opening a screen retrieves starting context locally from the AIRK index and shows what is ready for the first send. It sends no opening message to the agent and makes no assumption about what the person wants. If they know, they type it. The screenshot below shows the evidence already selected for a manuscript conflict.

![Quiet entry with the governing document, writer behavior, QA witness, CLI selection, and empty composer](../../../design/images/33-conflict-inbox-quiet.png)

**Requested options.** Clicking **Propose Options** sends an explicit request to the selected CLI. It receives the current selection, applicable skill, visible pins and uncertainties, and available tool descriptions. It can request further permitted evidence through MCP and consult permitted activity recorded from earlier turns. It returns a few materially different actions, each grounded in something the user can inspect. **Use in draft** places the choice in the composer. The user can edit it, send it, or type something else. Generating the suggestions is a research action. An edit, test run, or disclosure described in a suggestion starts only when the user requests it under the session’s normal permissions.

![The same manuscript conflict after the user requests options from Claude Code](../../../design/images/33-conflict-inbox-options.png)

**Direct work.** An ordinary message can request the agent’s full native workflow. “Implement the v2 writer and run the v1 fixture” can produce an edit and a foreground test result. “Explain this decision” can produce a cited answer without touching a file. The conversation exposes native permission requests, a running command, stop, and the resulting working diff. Keep direct file editing available to the person too. If a second editor changes the same file, show the revision difference and preserve the user’s draft. [Developer’s direct instruction](../../../design/images/05-development-direct.png) · [Writer’s direct edit](../../../design/images/34-writer-redline-direct.png) · [QA’s direct verification](../../../design/images/36-qa-witness-direct.png)

## What the screen contributes to the agent

Think of the screen as the subject of the conversation. On **Performance**, the subject is a workload, baseline, build, and target. On **Review**, it is a specific claim, its authority, the surviving change, and the tests attached to that revision. Switching screens can keep the same work conversation. Before the next send, show which context the newly active screen will contribute.

| Ingredient | Proposed behavior |
| --- | --- |
| **Selected CLI and instance** | Offer any locally configured agent CLI, including a custom executable/profile. Show its folder or worktree, native session status, and supported capabilities. Use the installed CLI’s normal tools, account, and approval mechanisms. Something the agent can ordinarily accomplish inside that root remains available from a writing, research, or QA screen. |
| **Screen skill** | Provide a short, inspectable set of instructions for the purpose of the screen. A writing skill compares claims with their intended audience and sources. A verification skill asks for the exact command, fixture, revision, result, and coverage gap. The user’s direct instruction supplies the task. |
| **Indexed context** | On entry, query the AIRK index for the screen’s purpose and selected object. Before each subsequent send, retrieve relevant additions using the new message and retained conversation. Show which items are carried, added, replaced, excluded, or available by reference. Include locators, revisions, source freshness, and size in the preview. |
| **MCP reads and proposed screen actions** | Reuse scoped search, related code, and test candidates. Offer purpose-specific reads such as looking up a decision, following a claim to its sources, or reading a receipt. An adapter can offer a draft annotation or proposed pin back to the Workbench. Bind the response to the selected object and revision. Tool names in the mocks illustrate product interfaces. |
| **Recorded activity** | Hooks record only actions and results already reported by the chat harness. They never open discovered files, seek additional evidence, or deliver context to the CLI. The screen can retrieve permitted records when preparing a subsequent turn. |
| **Results** | Link the human message, CLI instance, tool observation, and resulting object. A patch can appear in the working tree before the user reads the reply. Mark drafts, observed writes, accepted decisions, and verified runs separately. A model’s narrative cannot establish who approved a change or that an unobserved command passed. |

AIRK already has human-facing maps, related-code and covering-test reads, publication-aware evidence, and a local service. Its existing MCP endpoint accepts no token and query scope selects indexes. A bridge that launches a local CLI or changes a file needs its own owner-bound, authenticated control channel. Private conversations also require enforceable audience rules on discovery, read, and export. A browser origin or an index selection alone cannot confer execution authority. [Workbench evidence features](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/agentFacts.ts) · [Workbench source actions](https://github.com/iokaio/airk/blob/618cb98e1a6b61efb7c0bdc03a74281e397523c0/packages/vscode/src/workbenchView.ts) · [Current MCP boundary](../../../../../product/interfaces/mcp.md) · [Observed hook limits](../../../../../history/campaigns/bearing/analysis/phase2-route-proof.md)

**Read scope and write root are separate choices.** An Exporter session might cite a Payments workbook and inspect Importer while its editable worktree belongs to Exporter. Display both boundaries. To commission an Importer patch, bind an instance to that root with applicable authority. Preserve the user’s normal CLI permission dialogs and the host’s enforcement for shell tools and file operations. A working directory alone cannot enforce confinement. Surface adapter limits before a user relies on root enforcement, structured tool calls, or automatic attribution. If automatic MCP or hook integration is unavailable, offer the CLI’s interactive terminal and user-selected evidence packet with visible capture limits. A configured profile can therefore participate without AIRK claiming every vendor supports the same capabilities.

### How the screen builds the next turn

Each screen owns a retrieval question and a small source budget. Requirements starts with the governing passage, disputed term, and acceptance example. Performance starts with the workload and comparable measurements. Help starts with short guides from the **Master Index**. These local reads run when the screen opens, even with no agent running. Each excerpt shows its origin, locator, and version.

Before each send, use the screen intent, current selection, user’s message, and permitted history to retrieve relevant additions. Give explicit pins priority, deduplicate by source and revision, preserve conflicting witnesses, and move lower-priority material to fetchable references when the budget is full. Apply audience scope and exclusions before retrieval and again before dispatch. Show *why this turn* for each addition. The user can pin or remove it. Send the bounded packet with the message to the selected CLI and retain a receipt of what actually traveled. Historical claims keep their original source revisions.

For example, QA opens a failed export and sees the fixture and expected behavior. On “Did we ever retest this build?” the screen adds the permitted run receipt or identifies the missing check. The agent can investigate further through MCP within that request. The hook records whichever actions and results the harness reports. [Recorder boundary](hooks.md) · [Help and the Master Index](workbench-help.md)

## A continuous conversation the user can curate

Keep a stable Workbench conversation ID and separate it from a provider’s native session ID. One project can have several conversations. Each can revisit screens, carry forward a decision, or return to a previous line of inquiry.

1. **Cull in place.** Select messages, excerpts, or a whole exploratory exchange, then choose **Exclude from next turn**. Keep any useful conclusion as an editable note with its citations. Preview exactly what the next agent turn will receive, including the working diff. Undo the selection or restore individual messages later. The person stays in the same Workbench conversation. [Curation screen](../../../design/images/37-curate-conversation-quiet.png) · [Exact context preview](../../../design/images/39-screen-context-quiet.png)
2. **Make culling effective.** On a CLI with controllable turn history, send the selected history and pins. If a resumed native session would still replay excluded messages, disclose that before sending and offer a fresh native context populated from the retained packet, behind the same Workbench conversation. If a CLI supports neither mechanism, show the limitation and let the user choose how to continue. Exclusion affects future context. Permanent local deletion and a provider’s retention of previously submitted text are separate operations.
3. **Switch or seek a second opinion.** A continuation gets the curated packet, scope, open questions, and exact worktree state. An independent reader gets the original question, permitted source evidence, and selected diff. The earlier agent’s recommendation and the human’s preference are excluded by default. Preview the inputs either way. When a writer is still active, offer to wait or stop it and show its partial diff before a replacement takes over. Bind the independent assessment to the revision it saw and mark it stale after a relevant edit. [CLI selector](../../../design/images/38-select-cli-quiet.png) · [Independent reviewer inputs](../../../design/images/44-independent-reader-quiet.png)
4. **Keep curation distinct from the review record.** Removing eight turns from a future prompt need not remove a still-valid human decision, accepted citation, disputed observation, or historical receipt. Conversely, keeping a message for personal use does not automatically share it. Only deliberately retained, audience-approved evidence goes into a handoff or report.

## Two situations where this changes the work

### A developer and an architect change the payout format

The developer reads a request for a settlement date. The workbook defines the date as bank posting. The existing exporter uses submission time. From **Compare definitions**, the developer can ask the agent to find an example where those business events diverge. From **Map impact**, the architect can ask it to inspect the real parser. A matching column name is a lead. A parser that rejects four fields at an identified revision is evidence.

Once the product owner chooses a separate v2 format, the developer moves to **Development** with the same conversation, binds the Exporter worktree, and sends the implementation request. The agent edits the writer and runs the v1 fixture. The surviving patch and receipt appear beside the instruction. If QA tested an earlier exporter build, **Cross-repository handoff** identifies the mismatch. The next brief can request the installed importer check without carrying the entire architecture discussion. [Compare definitions](../../../design/images/12-definition-comparison-options.png) · [Development result](../../../design/images/05-development-direct.png) · [Build handoff](../../../design/images/27-cross-repo-handoff-options.png)

### A writer, architect, and QA reviewer resolve a conflict in documents and code

A writer notices that a supposedly excluded scene appears in a manuscript. The fictional case has three witnesses. The approved export contract dated **12 November** says Manuscript DOCX omits scenes marked Cut. A writer change dated **18 November** includes all scenes. On **20 November**, QA exports two uniquely identifiable scenes and finds both sentences in the resulting file. The latest implementation is strong evidence of behavior. It leaves the intended product rule unsettled.

| Participant | What they can do in the screen | What can settle their question |
| --- | --- | --- |
| Writer | Open the existing help paragraph. Ask for a cited redline or use **Propose Options** to compare narrowing the promise with flagging it for review. Save the working draft in the assigned documentation folder. | Approved wording for Manuscript versus Archive. An Archive claim stays open until someone tests that format. |
| Architect and owner | Inspect the code change and the decision trail. Compare restoring omission with deliberately revising the contract. Identify who can authorize the choice and keep the author’s objection alongside it. | A dated owner decision with scope and rationale. In the example, D17 reaffirms omission for Manuscript. |
| Developer | With authority on the writer repository, patch the filter and preserve the original QA fixture. A separate docs-root instance can edit the guide. | A diff against the correct baseline and an identified build to retest. |
| QA and reviewer | Run the two-scene export from the writer-facing entry point and inspect the resulting DOCX. Record whether **BLUE HARBOR** (Active) and **AMBER LANTERN** (Cut) appear. | On a repaired build the Active text must appear and the Cut text must be absent. QA-17 is the earlier failing observation. It stays attached to its original build. A passing retest and a release witness are still needed before the team can describe the fix as shipped. |

The conflict can be closed for the Manuscript case while the Archive question remains assigned. Keep the superseded wording, the dissent, the before/after observations, and their revision identities available to the next reader. This gives the agent useful work even when a human decision is pending. It can locate the governing passage, draft alternatives, build the distinguishing fixture, and identify the smallest unresolved question. [Conflict triage](../../../design/images/33-conflict-inbox-options.png) · [Architect’s direct investigation](../../../design/images/35-architect-contract-direct.png) · [QA’s observed failure](../../../design/images/36-qa-witness-direct.png) · [Review the documentation edit](../../../design/images/40-act-from-chat-direct.png)

## One Workbench in three hosts

| Host | Primary experience | Host-specific contribution |
| --- | --- | --- |
| **Localhost browser** | Complete project opening, source viewing, conversation, CLI binding, editing, diff review, execution receipts, curation, and export. This is the reference experience for a writer or QA professional with only a folder. | The local service manages the user-owned session bridge, root picker, embedded file preview, native approval relay, and reconnect after a browser tab closes. |
| **VS Code** | One AIRK Workbench destination replaces AIRK Explorer and the old chat view. The same feature screen and conversation can open beside code. | Pass the selected range, unsaved-buffer status, workspace folder, diagnostics, and diff target. Distinguish dirty editor content from the indexed publication before handing it to the CLI. Provide a migration entry for recoverable saved searches, briefs, and old sessions, with provenance and limits. |
| **Orca ADE** | A Workbench panel for the selected worktree shows the same task, evidence, and agent controls. | Bind to the selected worktree, terminal and starting revision where the host exposes them. Reopen Orca’s diff or resume a linked session without starting a duplicate writer. Validate panel, terminal, lifecycle, and permission APIs against the installed version. A local Workbench link with an explicit worktree binding is the fallback. |

The three host mocks show the *same Manuscript conflict* so reviewers can assess what belongs in the shared UI. The Orca design draws on its published model for worktrees, terminals, review, and plugins. The local Orca executable was unavailable in this shell, so the panel and session-attachment behavior remain proposed integration work. [Browser mock](../../../design/images/43-browser-host-quiet.png) · [VS Code mock](../../../design/images/41-vscode-host-quiet.png) · [Orca mock](../../../design/ui-mocks.md) · [Orca worktrees](https://orca.dev/docs/model/worktrees) · [Orca plugins](https://orca.dev/plugins)

## What to prototype first

Build one browser-first vertical slice with **Conflict**, **Edit the passage**, and **Verify the behavior**. Use a real configured CLI, one writable root, a second read-only evidence collection, a purpose-specific skill, a scoped MCP read, and one observable foreground test. Exercise both entrances. Then cull an exchange, switch profiles, and have a second person review the change. This slice forces the hardest product promises into the open before replicating the interface across every stage.

Compare the slice with the original brief-and-handoff design on the same unfamiliar case. Include developers, architects, writers, and QA reviewers. Measure time to a defensible decision, correction or rework, whether users distinguish policy from observed behavior, and whether another person can recover authority and verification a day later. Separately check that quiet entry makes zero agent calls, **Propose Options** reads only the permitted evidence, direct instructions use the expected root, excluded text stays out of the actual next-turn payload, interrupted edits are recoverable, and a missing hook receipt stays unknown. A fresh reviewer should be able to recognize an untested consumer even when both agents describe the work as complete.

**What to compare in review:** the original may suit someone who wants a portable brief and an occasional handoff. The alternative earns its extra machinery if people can resolve a conflict, carry out the chosen change, and verify its consequences with less reconstruction and equally clear authority. The screenshots establish the interaction design. Native session control, secure root enforcement, cross-client behavior, and the benefit to users require a working prototype.

## Screen index

The first 32 rows map directly to the original designs. Rows 33–44 introduce conflict, curation, review, and host presentations. Row 45 adds Help and illustrates indexed context on initial and subsequent turns. Open a PNG to inspect the full 1680 × 1030 layout. The comparison viewer also works offline. [Compare two screens](../../../design/ui-mocks.md) · [Reproduce the PNGs](../../../design/mockups/README.md)

| Feature | Original | Quiet entry | After Propose Options | Direct request |
| --- | --- | --- | --- | --- |
| 01 · Guide this work | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/01-workflow-guide-quiet.png) | [Options](../../../design/images/01-workflow-guide-options.png) | — |
| 02 · Define the requirement | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/02-requirements-quiet.png) | [Options](../../../design/images/02-requirements-options.png) | — |
| 03 · Trace the payout export | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/03-reading-path-quiet.png) | [Options](../../../design/images/03-reading-path-options.png) | — |
| 04 · Compare design options | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/04-design-options-quiet.png) | [Options](../../../design/images/04-design-options-options.png) | — |
| 05 · Prepare development work | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/05-development-quiet.png) | [Options](../../../design/images/05-development-options.png) | [Direct](../../../design/images/05-development-direct.png) |
| 06 · Refactor the payout writer | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/06-refactoring-quiet.png) | [Options](../../../design/images/06-refactoring-options.png) | — |
| 07 · Extend an accepted feature | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/07-feature-design-quiet.png) | [Options](../../../design/images/07-feature-design-options.png) | — |
| 08 · Measure month-end exports | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/08-performance-quiet.png) | [Options](../../../design/images/08-performance-options.png) | — |
| 09 · Verify the acceptance claims | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/09-test-coverage-quiet.png) | [Options](../../../design/images/09-test-coverage-options.png) | — |
| 10 · Review the change | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/10-review-quiet.png) | [Options](../../../design/images/10-review-options.png) | — |
| 11 · Search and pin evidence | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/11-search-and-pin-quiet.png) | [Options](../../../design/images/11-search-and-pin-options.png) | — |
| 12 · Compare source definitions | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/12-definition-comparison-quiet.png) | [Options](../../../design/images/12-definition-comparison-options.png) | — |
| 13 · Map the impact | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/13-impact-map-quiet.png) | [Options](../../../design/images/13-impact-map-options.png) | — |
| 14 · Compose an agent brief | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/14-brief-composer-quiet.png) | [Options](../../../design/images/14-brief-composer-options.png) | — |
| 15 · Preview the recipient’s packet | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/15-packet-preview-quiet.png) | [Options](../../../design/images/15-packet-preview-options.png) | — |
| 16 · Compare issued briefs | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/16-brief-history-quiet.png) | [Options](../../../design/images/16-brief-history-options.png) | — |
| 17 · Catch up on agent activity | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/17-agent-activity-quiet.png) | [Options](../../../design/images/17-agent-activity-options.png) | — |
| 18 · Configure observation and coverage | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/18-observer-coverage-quiet.png) | [Options](../../../design/images/18-observer-coverage-options.png) | — |
| 19 · Inspect decision authority | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/19-decision-authority-quiet.png) | [Options](../../../design/images/19-decision-authority-options.png) | — |
| 20 · Inspect evidence across revisions | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/20-evidence-history-quiet.png) | [Options](../../../design/images/20-evidence-history-options.png) | — |
| 21 · Read the change report | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/21-change-report-quiet.png) | [Options](../../../design/images/21-change-report-options.png) | — |
| 22 · Export a recipient-safe report | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/22-export-and-redaction-quiet.png) | [Options](../../../design/images/22-export-and-redaction-options.png) | — |
| 23 · Find work across repositories | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/23-find-work-quiet.png) | [Options](../../../design/images/23-find-work-options.png) | — |
| 24 · Read a work record | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/24-read-work-quiet.png) | [Options](../../../design/images/24-read-work-options.png) | — |
| 25 · Trace a change decision | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/25-trace-change-quiet.png) | [Options](../../../design/images/25-trace-change-options.png) | — |
| 26 · Oversee repositories and agents | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/26-assignment-board-quiet.png) | [Options](../../../design/images/26-assignment-board-options.png) | — |
| 27 · Compare a cross-repo handoff | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/27-cross-repo-handoff-quiet.png) | [Options](../../../design/images/27-cross-repo-handoff-options.png) | — |
| 28 · Start the next investigation | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/28-next-brief-quiet.png) | [Options](../../../design/images/28-next-brief-options.png) | — |
| 29 · Manage local records | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/29-local-records-quiet.png) | [Options](../../../design/images/29-local-records-options.png) | — |
| 30 · Reuse a workflow recipe | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/30-workflow-recipes-quiet.png) | [Options](../../../design/images/30-workflow-recipes-options.png) | — |
| 31 · Reconcile who changed what | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/31-change-attribution-quiet.png) | [Options](../../../design/images/31-change-attribution-options.png) | — |
| 32 · Ask for evidence at the source | [Original](../../../design/ui-mocks.md) | [Quiet](../../../design/images/32-evidence-actions-quiet.png) | [Options](../../../design/images/32-evidence-actions-options.png) | — |
| 33 · Resolve conflicting claims | New feature | [Quiet](../../../design/images/33-conflict-inbox-quiet.png) | [Options](../../../design/images/33-conflict-inbox-options.png) | — |
| 34 · Revise the compatibility guide | New feature | [Quiet](../../../design/images/34-writer-redline-quiet.png) | [Options](../../../design/images/34-writer-redline-options.png) | [Direct](../../../design/images/34-writer-redline-direct.png) |
| 35 · Decide the export contract | New feature | [Quiet](../../../design/images/35-architect-contract-quiet.png) | [Options](../../../design/images/35-architect-contract-options.png) | [Direct](../../../design/images/35-architect-contract-direct.png) |
| 36 · Verify the disputed behavior | New feature | [Quiet](../../../design/images/36-qa-witness-quiet.png) | [Options](../../../design/images/36-qa-witness-options.png) | [Direct](../../../design/images/36-qa-witness-direct.png) |
| 37 · Curate the next turn | New feature | [Quiet](../../../design/images/37-curate-conversation-quiet.png) | [Options](../../../design/images/37-curate-conversation-options.png) | — |
| 38 · Select a configured agent | New feature | [Quiet](../../../design/images/38-select-cli-quiet.png) | [Options](../../../design/images/38-select-cli-options.png) | — |
| 39 · Inspect the screen context | New feature | [Quiet](../../../design/images/39-screen-context-quiet.png) | [Options](../../../design/images/39-screen-context-options.png) | — |
| 40 · Review an agent’s file changes | New feature | [Quiet](../../../design/images/40-act-from-chat-quiet.png) | [Options](../../../design/images/40-act-from-chat-options.png) | [Direct](../../../design/images/40-act-from-chat-direct.png) |
| 41 · Resolve conflicting claims | New feature | [Quiet](../../../design/images/41-vscode-host-quiet.png) | [Options](../../../design/images/41-vscode-host-options.png) | — |
| 42 · Resolve conflicting claims | New feature | [Quiet](../../../design/ui-mocks.md) | [Options](../../../design/ui-mocks.md) | — |
| 43 · Resolve conflicting claims | New feature | [Quiet](../../../design/images/43-browser-host-quiet.png) | [Options](../../../design/images/43-browser-host-options.png) | — |
| 44 · Request an independent assessment | New feature | [Quiet](../../../design/images/44-independent-reader-quiet.png) | [Options](../../../design/images/44-independent-reader-options.png) | — |
| 45 · AIRK Workbench Help | [Screen guide](workbench-help.md) | [Quiet](../../../design/images/45-workbench-help-quiet.png) | [Options](../../../design/images/45-workbench-help-options.png) | [Follow-up](../../../design/images/45-workbench-help-direct.png) |
