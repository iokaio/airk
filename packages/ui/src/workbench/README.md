# Browser Workbench

Open a project from the Admin picker. Its Workbench URL identifies the project and screen. Search reads the project's admitted indexes. To check for missing indexes, choose a workspace folder before searching. **Index this folder** opens Index Library with that folder filled in. Return to the project and run the retained query after indexing completes.

**Run activity** lists recorded sessions in a selected folder. The date comes from the first event still available in that session. Select a session to read events, recording gaps and test results. Use **Show more activity** to continue and **Technical details** to inspect the complete public receipt.

**Open citation** reads the indexed revision in the browser viewer. Context and Brief keep selected citations in the page. Add or pin an opened excerpt to bring it into Agent chat. The composer lets you inspect and edit the excerpt, remove it, restore it, or turn off the attachment. The base instruction and selected activity skill are visible and can be omitted independently. Preview shows what the registered helper prepared. Send submits the reviewed turn. If the agent requests permission, review the action and target, then choose one of the options the helper offers. Closing or reloading the tab disconnects the live view. Use Stop to stop the original turn.

**Records** lists saved records across the project's admitted indexes. Filter by class, retention or a title on the current page. A notice gives the reason for each withheld record. Select a record to bookmark it, or expand it to request its saved text. Record transfer reviews one portable download at a time, with the source folder and omitted citations shown before download.

**Saved searches and plans** uses one selected index. Save a search with its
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
