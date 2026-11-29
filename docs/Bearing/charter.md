# AIRK Bearing charter

**AIRK Bearing is AIRK’s committed developer-assistance product.** AIRK remains the indexing and retrieval kernel. Bearing is the product built on it that brings evidence into the developer’s existing agent. Qualification decides which interventions ship, on which clients, and with which defaults.

**Bearing helps an AI agent decide what to do next by bringing it one repository fact that matters to the task at hand.** Sometimes the right result is silence. The first users are developers and maintainers who ask an agent to change software, review a patch, explain a failure, write a guide or report what has actually been verified.

**Bearing’s primary goal is a better outcome for the user at a reasonable cost.** A fix that survives an upgrade, a review that catches a consequential regression, or a guide that works on the first attempt can justify extra tokens, compute or time. Judge the improvement against the task’s stakes and the user’s budget. When two approaches deliver work of comparable quality, prefer the one that costs less.

## Why the work is called Bearing

*Arbiter* fit a research program concerned with judging and ranking evidence. As a product name it suggests a verdict. The developer still owns the decision, and the acting agent still does the work. *Bearing* has two meanings that fit the role we actually observed: it helps someone get their bearings, and a fact can **have a bearing on** the particular choice in front of them. The name works equally well when that choice is where to edit, whether to raise a review finding, or what a release note can truthfully say.

The naming discussion produced three finalists. **Bearing** describes the whole product. **Margin** captures how a quiet, well-placed note feels to the user. **Waymark** captures why the same note can be valuable before a decision and useless after it. Keep those last two ideas as design tests: would this earn space in the margin, and did it arrive at the fork?

| Name considered | What it captured |
| --- | --- |
| Bearing | Orientation and relevance to the decision. Chosen because it covers the experience and the underlying engineering. |
| Margin | A short note beside the work, worth showing only when it adds something. |
| Waymark | Guidance at the point where the actor can still choose a different path. |
| Fieldnote | An observation grounded in the workspace, particularly useful to reviewers and investigators. |
| Second Chair | A collaborator who follows the work while the primary agent leads it. |
| Sightline | A relationship made visible, such as a public caller affected by an internal change. |
| Footing | Firm ground for the agent's next claim, such as proof that the intended test executed. |
| Relevé | A detailed survey or record of observations. Its spelling and pronunciation add friction. |
| Crosscheck | Independent verification, especially apt for factual review and release reporting. |
| Concordance | An index connecting words to occurrences and contexts, reflecting AIRK's retrieval origins. |

## What Arbiter established

AIRK began with an indexing and retrieval kernel. Arbiter explored how an agent finds useful code and context, what an index or repository map can supply, and whether local ranking can improve the selection. Client hook work then made a different question testable: **can AIRK volunteer one verified fact before an agent spends a turn finding it for itself?** Session evidence, direct source witnesses, bounded delivery and duplicate suppression became part of the answer.

In the ServiceWire G1 replay a source read could surface a 201-byte verified test relationship before the agent's later search. That demonstrated a timing opportunity. In a separate live 4B comparison, the reranker found the right file but suggested the wrong method. Both agents searched next and scored 3/3 in five trips. In Heron Part 2 the small map passed 19/22 and the default map 18/22; ten pairs received identical text. Both arms had AIRK. These results establish delivery and expose a precision problem. The open product question is how often timely evidence improves an actual decision compared with the ordinary agent. [First-read replay](../arbiter/back-to-rust.md#first-read-treatment-and-same-binary-control) · [4B comparison](../arbiter/back-to-rust.md#what-the-delivered-hints-changed) · [Paired map results](../arbiter/back-to-rust.md#completed-part-2-results)

Arbiter remains the name on its experiments, receipts, code identities and Phase 7 decisions. Bearing names the next product effort and inherits the evidence, including negative results. The retained private studies remain in their existing locations under the [study-data retention rules](../arbiter/study-data-retention.md).

## First installable release

The first beta delivers individually switchable assistance for named client versions, event surfaces, repository ecosystems and platforms. Its first new opt-in beta unit is C2 generated-source ownership on one verified generator and client surface. The retained-session census found no confirmed false success claim after a wholly empty run, so the receipt unit is deferred. If independent evidence later justifies it, one attributable receipt can support coding, same-session coverage review and same-session status reporting. A supported row names the witness Bearing requires and the cases in which it stays silent. Bearing includes the existing session map and covering-test hooks as inherited, configurable AIRK capabilities on their already supported surfaces. Preserve their existing settings and behavior as the comparison baseline. C3 effective configuration is the next repository-specific capability. The 52 catalog entries guide expansion; published support follows the qualified rows in the [product roadmap](product-roadmap.md#support-boundary).

## The product that follows

**Start host-independent.** Claude Code, Codex or another supported host owns the conversation, tool execution and approvals. Bearing owns a narrower decision: whether a particular actor, pursuing a particular deliverable in this workspace, would benefit from a specific piece of verified evidence now. Each client adapter needs evidence that the event and its addition actually reach the actor. An unavailable read or sub-agent hook is a coverage limit.

**Use one path across jobs.** Observe a completed, attributable event. Identify the current deliverable when the evidence supports it. Resolve a fact against the authorized worktree, revision, configuration or run. Check whether the actor already saw it. If it is still useful, render a short addition with a source location or receipt before the next newly issued action. An ambiguous task, stale witness, exhausted budget or missing delivery window can end the path silently. A hook supplies evidence; permission to edit, send, publish or release stays with the user and host.

**Keep the source of truth outside the model.** Runner counts, dependency versions, precedence rules and shipment status have authoritative owners. A local Qwen 4B reranker may help choose among eligible passages when wording is ambiguous. Compare it with literal ordering on the same candidates and bounded clues. A score cannot establish which test ran or make an inaccessible source permissible. An unavailable model must leave the ordinary path usable.

**Deliver C2 first.** Direct the actor from generated output to a verified maintained input. Grade the finished patch after clean regeneration and reward silence on handwritten neighbors. **Keep the receipt design ready.** If admitted later, have each actor run the command itself; for review and status, ask the follow-up on a subsequent turn in the same session. For a coding request, the useful action is to run the intended test. For a review, it is to qualify the unsupported verification claim. For a status report, it is to distinguish command success from test coverage. Repeat with a valid passing receipt and with an already obvious result. Grade the final result first. Running the missing test may add a trip and still be the most valuable action in the session. Record the added cost and whether it was reasonable for the verification gained. This compares three uses of one fact before investing in a general classifier.

Bearing ships through existing hosts first. Its durable asset is the relationship between the user's purpose, the evidence available at a particular revision, and the actor's next decision. A separate agent loop is a later product choice. Revisit it if matched studies show that useful interventions repeatedly succeed when Bearing sees the event and fail to reach the actor because existing hosts hide it. Until then, host independence lets us test the same idea across agents and learn which part of the system contributed the benefit.

## Execution and branch handoff

1. **Finish the current Arbiter work and Phase 7 on `feat/arbiter-final`.** Use the Arbiter plan, its qualification record and the required user review to establish completion. The Bearing planning documents do not close an Arbiter gate. [Arbiter completion checklist](../arbiter/back-to-rust.md)
2. **Record the starting commit.** After completion, confirm the accepted Phase 7 work and the intended Bearing planning baseline are committed on `feat/arbiter-final`. Record its full commit ID in the handoff. Preserve unrelated local work separately; never carry a dirty index or worktree into the new branch.
3. **Cut `feat/bearing` cleanly from that exact `feat/arbiter-final` commit.** Verify that both refs initially resolve to the recorded ID and that the Bearing checkout is clean. Use the explicit branch name. Subsequent Bearing product work belongs on that branch. This charter describes a future cut.
4. **Deliver the selected opt-in beta row.** Phase 0 paperwork can start on the Arbiter branch now; Bearing product implementation starts after the handoff. Use the roadmap's dependencies and independent controls. Advance each intervention on demonstrated actor benefit, recording technical delivery, clean-case silence, costs and unresolved limitations separately.

## Working documents

- [Product roadmap](product-roadmap.md) owns phase order, checklists, parallel work and qualification decisions across all 52 candidate scenarios.
- [Coding playbook](coding-playbook.md) owns the ten coding scenarios, their independent witnesses and their local-model experiments.
- [Review, writing and investigation playbook](developer-work-playbook.md) owns the 42 broader developer workflows, task recognition, client coverage and scenario-specific evidence.

The catalogs define Bearing’s development portfolio. Each entry carries a testable claim about the benefit of that intervention. A scenario earns its place in Bearing when the actor can use its evidence in time, the work improves against a fair baseline, and the gain justifies the total cost. Savings on equivalent work are a worthwhile secondary benefit.
