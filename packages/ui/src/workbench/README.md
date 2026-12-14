# Workbench

This folder holds what the browser, the VS Code editor and the terminal share for the Workbench. The browser pages are built from `searchPage.ts`, `conversation.ts` and `projectTree.ts` with `searchPage.css`. The VS Code editor still uses `shell.ts`, `roleSurface.ts` and `shell.css` until its own Search page is rebuilt.

## The browser Workbench

A project has five Workbench pages: Search, Evidence, Context, Activity and Records. Management and Help follow in the same menu. Each has its own address. Moving between them keeps the question, the results, the message and the selected evidence. The **Project** menu changes the project. If a message, evidence or a running agent waits, the page names it first and asks.

**Search** starts with Passages. Type and Scope change what is searched. A result's title opens the indexed passage under it. **+ Add to context** selects it for the next message, and **Pin to brief** is in the opened passage. The line above the results says how many indexes answered; Details gives the reason for each one that did not.

**Browse files** under the menu lists the indexed files. A file opens above the results, where a person chooses the lines to add. **Find unindexed folders…** lists the subfolders that no index covers. **Index this folder** opens Add a folder with that folder filled in, and **Return to project** comes back to the same question and message.

The **Agent conversation** stands beside every Workbench page and can be collapsed. It names the agent, the working folder and the permission level. When something is missing, the line under the buttons says what it is and how to go on. `composerReadiness` in `composeDraft.ts` decides that line. **Preview outgoing turn** shows the exact message, its evidence and what was left out in the place of the results. Only a reviewed message can be sent. **Tool activity** lists the events of a turn once.

**Records** lists saved records across the project's admitted indexes. Filter by class, retention or a title on the current page. A notice gives the reason for each withheld record. Select a record to bookmark it, or expand it to request its saved text. Record transfer reviews one portable download at a time, with the source folder and omitted citations shown before download.

**Saved searches and workflow guides**, on Records, uses one selected index. Save a search with its
filters or save the portable inputs from a reviewed guide. Export one saved
recipe to a v2 bundle, then choose that file in another project's recipe view
and review the incoming manifest before importing. Run an imported query or
prepare its reusable plan against the newly selected index. Use **Preview
removal** to inspect the exact recipe before deleting it.

This directory projects scoped I3 code and document evidence into citations, coverage, and role prompts. Browser and editor search show `worker_start_exhausted` with the native startup-log and project restart guidance in the affected index's coverage or the whole-request error. The [Admin adapter](../../../admin/src/workbenchSearch.ts) sends the project's current catalog selection with each read and retains the complete indexed-evidence responses for inspection. The tests use the [Workbench role fixtures](../../../../fixtures/workbench-v2/README.md).

The graphical shell, recursive project tree, cards and agent panel share the renderer in shell.ts and the styles in shell.css. roleReview.ts renders cited claims, selected context and the frozen packet view. Host adapters supply the current scope, native observations and action handlers.

**Review decisions** saves a recommendation, patch offer, hold decision or wording approval with its selected source locations. Choose the owning folder, enter the reviewer and note, then select **Open saved decision** to check citation availability. Select the individual note or citation to read its details. The console and editor use the same scoped record operation. A note may cite several indexes in its project. Portable v2 transfer handles one index per bundle. [Known issue](../../../../docs/campaigns/workbench-v2/known-issues.md)

`editorialScreen.ts`, `dispositionScreen.ts`, `runEvidenceScreen.ts` and `caseScreen.ts` render the four role views through the host’s `h()` and hooks. The browser adapter lives in `packages/admin/src/reviewHost.ts`. `confirmedDisposition` checks that each native outcome belongs to the requested operation and record.

From **Conflicts**, select **Compare remedies** to prepare a recommendation. From a Writer search, select **Review guide wording** to draft and compare a replacement sentence. In **Edit review**, enter the two alternatives, who owns the decision or what the evidence covers, the reviewer, and the governing passage from the current context. Choose the owning index before saving. These screens use the same project disposition operation as Records. A recommendation leaves approval with the decision owner. Accepting wording records an editorial note. The review and its source selection are local to the current project scope.

The `roleSurface.ts` renderers accept host-supplied search controls, indexed result titles, selected roots and native turn controls. They supply the compact search field, result rows, agent boundaries, screen summary and composer markup. `conversationRoots` uses the canonical source paths to name the intended folder and classify each read root.

The project tree projects host-supplied nodes into the shared shell. Hosts bind opaque node actions and lazy pages to the current scope and publication. Root badges use the same write-access projection as the conversation panel.


The graphical run-review components present indexed logs, candidate files, worksheet observations and review dispositions. Positive sentinel matches describe the selected output passage. The Client reported badge requires a completed reply in the same project and working root with an explicit `Run log: <source-relative path> · SHA-256 <file hash>` reference. Other files retain their Indexed source label. The shared review screens retain draft selections and stable save IDs. The host supplies the active project, index membership and native disposition transport.


In the QA role, choose **Review a witnessed case**. Open a run returned by
`airk case run`, select the indexed fixture from context and enter the expected
build and fixture SHA-256 values and both literals. **Check this case** asks the
native witness to qualify that selection. **Accept this case** saves a Decision
for that run and records the name supplied by the reviewer. From Local records,
**Reopen a QA Decision** shows the recorded author and availability. Open the
note or linked receipt to inspect its contents. [Case contract](../../../../crates/airk-core/src/workbench_records/CASE_WITNESS_CONTRACT.md)


The browser and editor rails both render `projectTree.ts`. Browser nodes and their action handles come from the bookmarked project, root roster, verified file listing and native watch observation in `packages/admin/src/browserProjectTree.ts`. Both hosts pass the current member search coverage to the renderer. The rail shows **not published** for a confirmed absence and **unavailable** for a failed or unverified read. The badge stays on one line. In a narrow rail it sits below the index name. Without a search observation, a root outside the intended write folder remains **in scope**. The agent panel continues to show its access separately. The generic renderer forwards actions to the current host. File search and Add to context retain the originating project, index, source root and publication. The browser checks each listed file against the publication vector for its page and scopes watch labels to the current project observation.
