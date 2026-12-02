# Workbench v2 · Four ways to review agent work

Design alternative · 1 December 2026. Read beside the [original recommendations](design-recommendations.md) and the [owner’s goals](design/goals.md).

A QA reviewer asks whether the patched Manuscript DOCX still includes a scene marked Cut. The agent says the export is fixed. Workbench shows an earlier worksheet, the patched build, and a command that exited successfully. The reviewer opens the record and finds the missing piece: no one recorded which strings appeared in the new document. They hold sign-off. On a later turn, a receipt ties both observations to the generated file and the patched build. Now a second reader can approve that case and explain why Archive remains open.

**Build toward that decision, with four equal entry points.** An architect needs to know who can decide. A developer needs to know what a patch and its tests cover. QA needs to know what actually happened on this build. A writer needs to know which sentence the sources support. Give each role a question, something worth opening, a decision they own, and a record the next person can use.

| Start here | First question | What the person takes away |
| --- | --- | --- |
| [Architect](#architect) | Which behavior governs when the contract and implementation disagree? | A recommendation with the owner and the unresolved decision named |
| [Developer](#developer) | Which date does the workbook mean, and what must change? | A reviewable patch with the remaining consumer check identified |
| [QA](#qa) | What proves the patched export omitted the Cut scene? | A scoped sign-off or a request for the missing observation |
| [Writer](#writer) | What can the compatibility guide safely say? | A redline with a governing citation and the unsupported claim removed |

## Compare the proposals

| Design choice | Original proposal | Recommended change |
| --- | --- | --- |
| First encounter | A role-ordered guide, persistent search, and chat on every screen | Let the person enter from a selected line, a disputed claim, a previous run, or a sentence in a draft. Offer the role guide when they want a starting question. [Original frame](design-recommendations.md#2-the-screen-frame) |
| First useful result | Worked searches start with indexed roots and configured agents | Show the first local citation before asking for agent setup. If a root is missing, show the partial result, offer indexing, and keep the query and selection while it finishes. [Original multi-root behavior](design-recommendations.md#86-workspaces-with-more-than-one-root) |
| Evidence and disclosure | The context editor previews the packet and lists items removed from it | Show the exact outgoing evidence and a separate local omission record. Describe the client’s actual write boundary beside Send. [Original context editor](design-recommendations.md#42-from-search-to-a-sent-prompt-three-worked-examples) |
| End of a session | The report puts an agent’s account beside its witnesses | Let the person record the consequence in their own terms: request owner approval, offer a patch for review, hold a release check, or accept wording. Link each decision to something the next reader can reopen. [Original trail](design-recommendations.md#62-what-the-person-sees) |
| Release investment | A first slice followed by 25 proposed release screens, with most checks performed by the owner | Prototype one complete example for each role using the same frame. Expand a track when people use it again on their own work. Preserve the original parity and process checks for the implementation. [Original rollout](design-recommendations.md#10-order-of-work) |

The numbered PNGs below form one gallery. **Original** means a byte-for-byte copy from the [first gallery](design/ui-mocks.md). **New** means a proposed screen state. Copied screens preserve the first design’s wording for comparison. In particular, their “read-only” badges require the capability check described below. All builds, decisions, receipts, and conversations in the storyboard are illustrative. Architect, QA, and writer revisit the same Manuscript issue from different positions. The developer example uses a separate payout project.

## Architect

**A later writer implementation includes Cut scenes. Does its date give it the authority to change the contract?** Open the conflict from the guide or a cited claim. Compare contract §4 with the writer at `b83e219` and QA-17. The code and worksheet establish that behavior diverged from the contract. To change the contract, the architect needs a decision from Maya, the product owner in this example.

| Step | Screen | What the architect does |
| --- | --- | --- |
| 01 · Original | [Open the conflicting claims](design/images2/01-architect-open-conflict.png) | Inspect the passage, the writer change, and the reproduction. Each answers a different question. |
| 02 · Original | [Compare the two remedies](design/images2/02-architect-compare-remedies.png) | Ask the agent to trace the change. Compare restoring omission with revising the contract to allow inclusion. |
| 03 · New | [Record a recommendation for Maya](design/images2/03-architect-record-recommendation.png) | Recommend restoring omission. Save the recommendation with its source, the alternative, and the owner’s reply still pending. |

![The architect can save a recommendation to restore omission while Maya’s approval remains pending.](design/images2/03-architect-record-recommendation.png)

**Handoff check.** A colleague can open §4, explain why restoration was recommended, and identify who can authorize a product change. Discovering no approval in the reviewed material leaves approval unverified.

## Developer

**“Settlement date” appears in the code, but which date should the v2 export write?** Start with the selected phrase in the editor. The first search covers Exporter and Importer. Payments spec still needs indexing. When that root is ready, reopen the same search and follow it to `Payments.xlsx`, cell `Payouts!D18`: the bank posting date. The existing writer uses the submission date.

| Step | Screen | What the developer does |
| --- | --- | --- |
| 04 · New | [Search from the editor with an unindexed root](design/images2/04-developer-search-selection.png) | Read the two available roots and request indexing for the workbook. In the browser the same query starts in the header search box. |
| 05 · Original | [Find the workbook cell, writer, and candidate test](design/images2/05-developer-find-posting-date.png) | Inspect the governing cell and pin it with the relevant code. The image shows optional local scoring enabled. |
| 06 · New | [Preview the evidence and intended folder](design/images2/06-developer-preview-send.png) | Trim the code, remove the importer test, and inspect the outgoing attachment. The local omission record can restore the item. Click Send to ask the selected CLI for the patch. |
| 07 · New | [Review the patch and its outstanding consumer check](design/images2/07-developer-review-patch.png) | Compare the diff with the cell. Six exporter tests passed on the pictured revision. Send the patch for code review and record the importer compatibility check as open. |

![The developer can inspect the complete outgoing attachment and restore a removed test from a separate local record.](design/images2/06-developer-preview-send.png)

**Handoff check.** Another developer can reopen the defining cell, inspect the changed writer, name the tested revision, and identify the consumer test they still need. A general “six passed” result alone cannot establish that the date comes from the right field.

## QA

**Did the generated DOCX actually contain the active scene and omit the Cut scene on this build?** Start at QA-17, the earlier worksheet on `b83e219`. Its result explains the defect. Only a fresh observation of the output can answer the question about `c41d7a0`.

| Step | Screen | What QA does |
| --- | --- | --- |
| 08 · Original | [Reopen the earlier failure](design/images2/08-qa-reopen-old-run.png) | Inspect the earlier two-scene run. The worksheet records both strings appearing. The activity panel distinguishes the agent’s account from a typed receipt. |
| 09 · Original | [Gather evidence for the patched build](design/images2/09-qa-select-retest-evidence.png) | Select the fixture, label the worksheet with its old build, and use the contract to establish the expected behavior. Review the packet and ask the agent to retest. |
| 10 · New | [Compare the agent’s report with the witnessed activity](design/images2/10-qa-hold-signoff.png) | The command exited 0. The client reported reading the DOCX. Neither observation records the strings in it. Hold sign-off and prepare a request for both checks. |
| 11 · New | [Reopen the receipt and accept the tested case](design/images2/11-qa-reopen-receipt.png) | On a separately requested turn, QA-18 records BLUE HARBOR present and AMBER LANTERN absent in the output on `c41d7a0`. A second reader opens the receipt and accepts this build, fixture, and format. |

![The reviewer can hold sign-off even after the command succeeds because the record lacks both sentinel observations.](design/images2/10-qa-hold-signoff.png)

**Handoff check.** Give a reviewer the records through step 10, then separately give them QA-18. They should be able to explain both decisions. If a client records only the launch, display **completion unknown**. If it records an exit code, display that code and identify the missing assertion. Archive requires its own check.

## Writer

**The guide says “All exports omit scenes marked Cut.” What could a reader reasonably take that to mean?** Start from the sentence. Open contract §4, which covers Manuscript DOCX, then look at the writer loop and the QA record. These sources support different kinds of wording: the contract sets the rule, and the observed run describes one build and fixture.

| Step | Screen | What the writer does |
| --- | --- | --- |
| 12 · Original | [Find the sources for the guide sentence](design/images2/12-writer-find-governing-passage.png) | Pin the disputed sentence, the governing passage, and the relevant code. Search works with local scoring disabled. |
| 13 · Original | [Review the agent’s first redline](design/images2/13-writer-redline-guide.png) | The redline drops “All exports.” Read it as a draft and check whether it still states an implementation guarantee broader than the evidence. |
| 14 · New | [Accept wording with a claim-level citation](design/images2/14-writer-approve-wording.png) | Accept “The Manuscript DOCX contract requires exports to omit scenes marked Cut.” Cite §4 for that sentence, link QA-18 for the observed run, and leave Archive out of the guide’s promise. |

![The writer compares the overbroad sentence with contract-scoped wording and can open the cited passage before accepting it.](design/images2/14-writer-approve-wording.png)

**Handoff check.** A second editor can follow the sentence to §4 without reading the chat. They can say which build QA checked and why the guide makes no assertion about Archive. Accepting the wording records an editorial decision. Publication is a separate action.

## What people must be able to trust

- **What travels.** Keep context checked by default, show its byte count beside Send, and identify the selected CLI and destination. Before the first send, show the executable and known billing mode, or label the mode unknown. Keep the prompt, curated history, skills, and the evidence attachment distinguishable. Preview the exact Workbench-supplied evidence that will travel. A removed item contributes no excerpt, name, path, or removal marker to that attachment. Freeze the preview at Send and retain the matching digest with the local receipt, subject to the conversation record setting. If the same locator occurs independently in retained history or the user’s own prompt, show it in that part of the complete turn preview.
- **Where the agent can act.** When the client enforces confinement, show the verified boundary. When a folder is a working directory only, show **Intended write folder** and **This client can write elsewhere** in the header and beside Send. Show search coverage separately. Keep permissions with the person and flag any witnessed edit outside the intended folder.
- **Who initiated work.** Search, indexing, editing a packet, saving a disposition, and reopening a receipt start no agent. A person activates Send or Propose Options. Keep configured-agent selection, explicit sub-agent permission, and Stop for the process tree. A prepared follow-up stays in the composer until the person sends it.
- **Why a conclusion is credible.** Attach the source location and revision, the witness and its gaps, and the decision owner where applicable. On reopening, report moved, expired, or unresolved evidence. When recording is off, the screen can still help the person work, and its ability to support a later review is visibly reduced.

## What would justify adoption

My strongest expectation of repeat use is for QA reviewers and maintainers who already reconstruct what an agent changed and tested. The other tracks have their own reasons to return: an architect can recover the authority behind a decision, a developer can find a field definition outside the repository, and a writer can defend a sentence without replaying the chat. Routine edits in a familiar file have a higher bar. Setup, context curation, and reading the trail all cost time. Measure that cost from the person’s own starting point.

Pilot the four paths with people who already do each job. Give each person two comparable, unfamiliar tasks, one in their usual tools and one in Workbench. Alternate the order across participants. Include a cold start on their own workspace and a later task with the index and agent already configured. Time from the first action to a correct disposition, including the time a colleague takes to verify it.

| Track | Evidence that the flow paid for itself |
| --- | --- |
| Architect | The next reader identifies the deciding authority, governing clause, and pending approval without contacting the author. |
| Developer | The developer finds the workbook cell and delivers a correctly scoped patch. The reviewer identifies the outstanding importer check. |
| QA | The reviewer holds on the incomplete record and accepts only the case covered by the later receipt. Record false sign-offs separately from time saved. |
| Writer | A second editor can reopen the citation and detect an unsupported claim about Archive without reconstructing the agent conversation. |

For the following week, leave the prototype available. Record whether participants had another suitable task, who voluntarily chose Workbench again, which track they chose, and whether someone reopened the evidence. Count opportunity and repeat use separately. Invest in more screens for a track when people return and their colleagues reach sound decisions with less reconstruction. If they abandon it, identify where they switched tools. This pilot would guide product scope. The original host, parity, permission, retention, and process-lifecycle checks still govern implementation.

[Numbered image folder](design/images2/) · [Mock sources and reproduction](design/review-flow/README.md)
