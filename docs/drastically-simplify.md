# Cut AIRK down to a map for one change

**Keep the local search engine. Retire the agent host. Ship one action that starts with a symbol, file or phrase and shows where to edit, what else to inspect and which test to open.** A developer should be able to use it from the current editor or shell. An architect should be able to paste the same citations into a review and point to the dependency nobody has checked.

This is a product proposal based on the 1.9.0 release and the 1.9.1 repair branch at `7aae15e3e` on 18 December 2026. The [checkout README](../README.md) calls the private build 1.9.15. The mockups show a proposed `airk map` command and **Map change** action with illustrative paths and status. The code locations are real. No adoption study or runtime benchmark was run for this proposal.

## Why I would expect people to leave

**AIRK loses the easy sale.** If I know an identifier, editor search costs me a keystroke. AIRK asks me to install a service, approve an index, wait for a publication and understand which folders a read will cover. It then offers [Management, three Workbench hosts, four role flows and five agent choices](../README.md). Search works without an agent. That makes the amount of product devoted to getting me into an agent conversation even harder to defend. Finding the same line I could already find earns none of that setup time back.

**The first useful result is measured too late.** The [manual checklist](roadmap/1.9.1/manual-checklist.md) starts the search stopwatch after the project is ready, the window is open and the identifier has been entered. That's a useful latency check. A prospective user starts the clock at download. The [first-run inventory](roadmap/1.9.1/README.md) recorded seven owner reports and an audit with 379 findings. Some reports overlap. The count gives no estimate of user churn. The [tracker](roadmap/1.9.1/findings-tracker.md) marks the seemingly dead Inspect and silent Add to context reports closed. Even a flawless handoff between those controls still makes the user assemble the answer.

**AIRK makes its hardest promise where its evidence is weakest.** A located test can be a name match. A caller in a different checkout can be missing entirely. The [test lookup contract](../crates/airk-core/src/agent_assist/CONTRACT.md) distinguishes references, mentions and naming conventions. Calling the resulting list “covering tests” invites a stronger conclusion than the evidence warrants. An architect who misses one consumer has a reason to distrust every subsequent list.

**Running agents is a second product.** The [temporary host](../crates/airkctl/src/workbench/CONTRACT.md) has to launch a real CLI, mediate permissions and follow a process tree. On older Linux kernels [peer verification blocks some agent launches](campaigns/workbench-v2/known-issues.md) while search still works. Keep that verification intact for supported launches. Stop selling launches. Every new review state also has to survive browser, editor, terminal and native boundaries. The [parity checks](product/interfaces/read-interface-parity.md) show the engineering bill. Users already have an editor, a review system and often an agent.

The best evidence for restraint is the [Bearing closure](history/campaigns/bearing/FAILURE.md). Its hook delivered in 35 of 35 route checks. Its proposed fact would have applied to zero of 29 observed openings and zero of 12 pilot tasks. At least seven tasks involved a second affected location. That's a reason to try showing the second location **before** editing. It says nothing about how many people will adopt AIRK.

## What I would ship

Start with an explicit **Map change** action on the current selection, or the equivalent command in a terminal. On first use, show the exact folder, exclusions, private storage destination and watching choice together. One approval starts indexing through the local service. No automatic scan on folder open. Keep the query pending, show usable text matches as they become available and label unfinished coverage. If the folder is ambiguous, show the competing paths. If it is empty or excluded, say why and offer the relevant correction.

Return one short list. Aim for four citations on the first screen. Lead with the definition, then the best supported caller or consumer, the nearest relevant test and the governing document if found. Prefer a direct reference over a mention and a mention over a filename guess. Show the reason beside each link. Suppress duplicates. Keep the full native reply, omissions, continuation and retry details available. **Open** goes to the original line, page or cell. **Preview citations** shows the exact filtered Markdown a person can copy. No account, agent launch, hidden send or mandatory saved record.

### Proposed Admin — approve a folder and get out

![Proposed Admin shows the approved airk folder, text and code readiness, refresh, exclusions, storage and a Search folder action.](drastically-simplify/admin.svg)

Leave one folder list and a diagnostics page. Search folder opens the same results view as the editor. Put repair next to the failing folder. Keep watching and sign-in startup opt-in for new users. Preserve existing choices.

### Proposed console — answer the question in one command

![Proposed PowerShell session maps request_budget to its definition, caller, boundary test and scoring contract, then returns to the prompt.](drastically-simplify/console.svg)

A developer wants to shorten a slow search. The example uses AIRK's own [budget function, call site and boundary test](../crates/airk-service/src/service_runtime/workbench_scoring/model.rs). At lines 50, 138 and 374 the developer can see why a single long pair changes the budget for the whole request. The [scoring contract](campaigns/workbench-v2/scoring-contract.md) explains when the clock starts. Changing just the six-second branch would leave the long case untouched. That discovery is worth more than a page of ranked snippets.

### Proposed VS Code Workbench — keep the file in front of the reader

![Proposed VS Code Workbench shows model.rs alongside four linked results, the unrun test warning and a citation preview button.](drastically-simplify/workbench.svg)

Selecting a result opens the file beside the list. The short explanations illustrate the facts a reader can verify at those links. Where AIRK can only extract a source line, show that line. Do not invent a summary. A reviewer can follow the maximum into [the runtime deadline calculation](../crates/airk-service/src/service_runtime/workbench_scoring/runtime.rs) and see that an outer deadline can end the request earlier. The four displayed citations are a starting set.

## Where this beats ordinary search

Consider an architect removing a field from a response. The server schema still lists the field. A client fixture mentions it. A deployment guide says a second client also consumes it. The architect needs to know whether removal is safe.

Show the schema as **declared**, the fixture as **mentioned in a test**, and the second client as **documented only**. Offer to inspect another authorized checkout. If its parser reads the field unconditionally, link that line and its revision on the same row as the producer. If the checkout is unavailable, keep the question open. If access is denied, reveal nothing from the denied scope. A clean search in one folder can never clear a change across three. A reviewer can now request the missing compatibility check without reading a chat transcript.

I read all four Markdown files supplied as private references. They describe a larger collection through reconstructed notes and a review. The underlying repository maps, repositories and execution evidence were absent. I could assess the design, not verify its accuracy or savings. Three ideas carry over.

- **Start small.** Use the selected approved folders to narrow the first read. Look up a neighboring contract only when a result points there. Never infer permission from workspace membership.
- **Make a claim expire.** Keep both ends of a relationship tied to source locations and indexed revisions. Compare saved bytes on both ends before presenting a current claim. A local edit at the same commit can invalidate it. On mismatch, mark it stale and offer refresh. On an exhausted budget, say what went unchecked.
- **Share pointers once.** A compact set of links can serve the implementer and reviewer. Each can reopen the originals independently. Avoid a second documentation tree, hand-maintained group summaries and a built-in peer workflow. Derive the view on request from code, manifests, existing decisions and tests. A missing link is a result worth reporting.

## What stays and what goes

| Area | Decision |
| --- | --- |
| Local engine | Keep [read-only extraction and document locators](product/indexing/formats.md), exact search, symbol facts, [snapshot reads and crash-safe publication](../crates/airk-store/src/index/CONTRACT.md), scope checks, quotas and [saved-byte verification](product/interfaces/source-verification.md). These let a second person check the work. |
| Interfaces | Compose [find_code, related_code and read_document](../crates/airk-mcp/src/unified.rs) through one native implementation. Keep read-only MCP for existing agents. Make the VS Code side panel and a one-shot CLI the main interfaces. Cut the separate terminal application, role launchers and duplicate browser workflows. |
| Setup | Keep one [service and thin client](architecture/process-model.md). Start on demand and exit when idle if no watch, job or client needs it. Hide collection names, index sets and storage internals behind folder choices and diagnostics. Keep repair, explicit removal and export accessible. |
| Agent work | Remove CLI discovery, sign-in relays, Send, sub-agent switches, permission prompts, automatic context selection and change surveillance from the new product. Let the user's chosen tool own execution. A copied citation has no authority to act. |
| History | Stop creating proprietary conversations, role decisions and reusable review plans. Keep old [records and trails](../crates/airk-core/src/workbench_records/CONTRACT.md) readable and exportable. Let the team own its decisions in its existing review system. |

The sacrifice is real. Teams that need a witnessed turn, exact outbound receipt or replayable approval lose that workflow in the smaller app. A clipboard preview cannot prove what another tool received. Keep the old reader available and tell those teams before they switch.

## Make each model earn its place

**MiniLM — keep for comparison, omit from the default install.** It can introduce a candidate that shares few words with a query, such as a policy about expiry when the user searches for how long a request can wait. That's a plausible advantage for prose. For an exact symbol, the extra indexing work is hard to justify. Its [45,441,912 bytes of weights](product/indexing/semantic-index-optimization.md) serve 384-dimensional vectors. AIRK also has to [publish, track and reclaim semantic work](../crates/airk-kernel/src/current/enrichment/CONTRACT.md). A previous engine can [force a reindex before search resumes](../crates/airk-core/src/readiness.rs). Keep the implementation available for an opt-in trial. Ship an optional offline pack only if it wins on held-out tasks.

**GTE — remove from distribution and the interactive path.** It can promote a better passage already retrieved. It cannot find the missing consumer outside the first ten candidates. The [checkpoint](campaigns/workbench-v2/scorer-switch-assessment.md) adds 299,225,378 raw bytes. The [first scoring lane](../crates/airk-service/src/service_runtime/workbench_scoring/README.md) reserves 1,280 MiB. That reservation counts against the service budget. Actual memory use varies. The six- and twelve-second deadlines allow partial ranking. The reader can get a different order depending on which pairs finish. Removing automatic context selection also removes one of its two jobs.

The [10 December four-thread runs](campaigns/workbench-v2/onnx-removal-plan.md) measured MiniLM at 57.28 texts/s on Windows and 47.97 on Mac Neo. One eight-pair GTE request took 449 and 807 ms respectively, after loading. These are fixture observations. The [218 embedding examples and ten ranking groups](product/indexing/semantic-index-optimization.md) check fidelity. I found no controlled evidence here that either model improves completion of the proposed tasks. Turning settings off leaves both checkpoints in today's executable. Measure the signed package and cold start after actually excluding them.

## Cut over without stranding users

1. **Prove the view first.** Assemble the four links using existing native reads, [vectors disabled on a fresh test index](product/indexing/local-models.md) and both scoring switches off. Compare against today's product before changing distribution. Keep old commands and their full results working.
2. **Separate the small build.** After contract review, ship a matched client and service without either checkpoint. Give the pilot separate private storage for its rebuilt indexes. Preview disk cost and rebuild only with consent. Never reinterpret an old vector index, overwrite a registry or silently broaden a grant. Retain the prior matched binaries and untouched data for rollback. Stop and verify the old service before switching. Run only one service at a time.
3. **Retire by demonstrated replacement.** Test interrupted rebuild, stale citations, revoked access, mixed revisions, record reopen and export, and switching back. Compare the complete native results through every retained transport. Deprecate old entry points over a stated support window. Remove code only after identifying surviving callers and proving the replacement. Never purge user records as part of the upgrade.

## How to kill the idea cheaply

These are proposed decision thresholds. Use the pilot to reject a weak idea. A small sample cannot establish market demand.

- Recruit 12 developers and six architects. Ask each for two recent change investigations. If fewer than a third required chasing a second source, contract or test, narrow the audience before building more UI.
- On fixed revisions of munarium, askthefiles and ServiceWire, have maintainers independently identify the right edit sites, tests, consumers and unresolved gaps. Alternate equivalent tasks across ordinary editor search plus ripgrep, current AIRK and the smaller design. Rotate order, use fresh tasks and hold permissions constant. Include exact names, mismatched vocabulary, a dirty file at unchanged HEAD and a missing checkout.
- Count setup, indexing, refresh and failures. Require at least 14 of 18 people to open a correct citation unaided within five minutes of starting installation. Require at least 25% less median time to a correct change assessment than the faster baseline, with no increase in missed consumers. Report failures and each role separately. Stop on any scope leak or false compatibility assurance.
- On the same held-out questions, compare lexical plus code facts with and without MiniLM. Then toggle GTE on identical candidate lists for each retrieval mode. Record correct first-five hits, completed tasks, regressions, cold and warm latency, disk and peak memory. Require ten percentage points more correct completions on the intended task class without slower median completion or exact-name regressions. Repeat on fresh tasks before paying a permanent distribution cost.
- Leave the tool available for two weeks without reminders. Ask participants to show a second real use and what it changed. If fewer than half return voluntarily, stop expanding AIRK. Keep the useful reads in the CLI and MCP and retire the app experiment.

A faster demo buys one trial. Finding a consequential second file that the reviewer would otherwise have missed is the reason to come back.

## Appendix — Original prompt

> AIRK is a stupid application. I want you to attack its design, its functionality, its brittleness and complexity, its usability, and the unlikelihood that users will adopt it. I want you to be brutal. Then I want you to propose how you would strip it down even more to produce a real, simpler, more usable application that developers and architects would actually use. And I want you to read the files in C:\Users\tdotn\Downloads\TheProject-repo-meta and imagine how they might inspire your proposal. Identify what is good and worth keeping in AIRK. Identify explicitly what should be removed or simplified greatly. Evaluate whether the MiniML and GTE models are worth keeping. Write the proposal to docs/drastically-simplify.md
