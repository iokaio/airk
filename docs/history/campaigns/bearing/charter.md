# AIRK Bearing charter

**Closed, 1 December 2026: Bearing ended as a failure. See [FAILURE.md](FAILURE.md).**

> **Superseded in part, 1 December 2026.** The user accepted the [revised implementation and testing plan](revised-impl-plan.md). Where it conflicts with this document (see its section 8), the revised plan governs for this round. The text below is kept as the record.

**Bearing is AIRK’s committed direction for developer assistance.** AIRK’s indexing and retrieval kernel supplies the evidence. Bearing brings it into the developer’s existing agent as part of normal AIRK installation or upgrade. Each release identifies the clients, events and repository tools on which that behavior has been verified.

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

## First delivery milestone

A maintainer asks an agent to change a field and the agent opens a generated client. On a supported read, C2 identifies the field's maintained source and producing rule before the agent edits. The agent changes the source, regenerates the client and exercises the requested behavior. If the maintainer asks for a change to how that same client is generated, the relevant owner can be the generator itself. Opening a handwritten neighbor should produce no addition. The maintainer uses the existing host connection and permissions. The session map and covering-test hooks continue to honor their settings.

C2 supplies the first installed slice on one generator and client surface. C3 follows with effective configuration for a named launch profile. The later receipt milestone serves coding, same-session coverage review and same-session status reporting. The retained census helps explain that order. The [roadmap](product-roadmap.md#support-boundary) records the witness, silence conditions and installed behavior required for each capability.

Forward Bearing evaluation and testing use only **munarium, askthefiles and ServiceWire**. Select the smallest set of tasks that can answer the current release question. Bookbuilder’s size, complexity and multiple distinct projects and technology stacks make it atypical of the work AIRK is being built for. Its completed studies remain historical evidence. [Evaluation repositories and task selection](product-roadmap.md#evaluation-repositories-and-task-selection)

## The product that follows

**Start host-independent.** Claude Code, Codex or another supported host owns the conversation, tool execution and approvals. Bearing owns a narrower decision: whether a particular actor, pursuing a particular deliverable in this workspace, would benefit from a specific piece of verified evidence now. Each client adapter needs evidence that the event and its addition actually reach the actor. An unavailable read or sub-agent hook is a coverage limit.

**Use one path across jobs.** Observe a completed, attributable event. Identify the current deliverable when the evidence supports it. Resolve a fact against the authorized worktree, revision, configuration or run. Check whether the actor already saw it. If it is still useful, render a short addition with a source location or receipt before the next newly issued action. An ambiguous task, stale witness, exhausted budget or missing delivery window can end the path silently. A hook supplies evidence; permission to edit, send, publish or release stays with the user and host.

**Keep the source of truth outside the model.** Runner counts, dependency versions, precedence rules and shipment status have authoritative owners. A local Qwen 4B reranker may help choose among eligible passages when wording is ambiguous. Compare it with literal ordering on the same candidates and bounded clues. A score cannot establish which test ran or make an inaccessible source permissible. An unavailable model must leave the ordinary path usable.

**Use one observation across several decisions.** The same generated-file read can precede a field change, a generator change or an explanation. Replay all three against their own expected outcomes. A later receipt reader can serve coding, coverage review and same-session status from the same attributable fact. Verify new delivery surfaces in the real client. At release milestones, judge a compact sample of finished actor work against ordinary AIRK and report exactly which decisions were observed. After the release study, a [post-completion benchmark](product-roadmap.md#post-completion-benchmark-can-airk-let-a-smaller-model-do-the-work) asks whether AIRK lets a less capable model, Haiku, accomplish work that would ordinarily require Sonnet. It counts only tasks on which Haiku alone falls short of Sonnet alone.

Bearing ships through existing hosts first. Its durable asset is the relationship between the user's purpose, the evidence available at a particular revision, and the actor's next decision. A separate agent loop is a later product choice. Revisit it if matched studies show that useful interventions repeatedly succeed when Bearing sees the event and fail to reach the actor because existing hosts hide it. Until then, host independence lets us test the same idea across agents and learn which part of the system contributed the benefit.

## Execution and branch handoff

1. **Finish the current Arbiter work and Phase 7 on `feat/arbiter-final`.** Use the Arbiter plan, its qualification record and the required user review to establish completion. The Bearing planning documents do not close an Arbiter gate. [Arbiter completion checklist](../arbiter/back-to-rust.md)
2. **Record the starting commit.** After completion, confirm the accepted Phase 7 work and the intended Bearing planning baseline are committed on `feat/arbiter-final`. Record its full commit ID in the handoff. Preserve unrelated local work separately; never carry a dirty index or worktree into the new branch.
3. **Cut `feat/bearing` cleanly from that exact `feat/arbiter-final` commit.** Verify that both refs initially resolve to the recorded ID and that the Bearing checkout is clean. Use the explicit branch name. Subsequent Bearing product work belongs on that branch. This charter describes a future cut.
4. **Deliver C2 through the ordinary AIRK installation and upgrade path.** Phase 0 planning can start on the Arbiter branch. Product implementation starts after the handoff. Implement related cases together, verify their shared delivery surfaces, and grade the combined candidate at release milestones.

## Working documents

- [Parallel execution guide](parallel-execution.md) is the entry point for a new Claude Code Opus 5.5 coordinator. It assigns all 52 IDs across the Codex, Copilot, Grok and Claude producer seats and defines the first dispatch and handoffs.
- [Subscription and CLI guide](subscription-dispatch.md) owns authentication, spending limits, data-transfer checks, Orca dispatch and recovery at a provider limit for all four subscriptions.
- [Bearing ledger](ledger.md) records actual progress: decisions, packet checkpoints, validation and receipts.
- [Product roadmap](product-roadmap.md) owns milestone order, evaluation repositories, task selection and release checks for all 52 scenarios.
- [Capability coverage](coverage.md) tracks each required case, its positive and misleading examples, replay, client delivery and direct actor evidence.
- [Coding playbook](coding-playbook.md) owns the ten coding scenarios, their independent witnesses and their local-model experiments.
- [Review, writing and investigation playbook](developer-work-playbook.md) owns the 42 broader developer workflows, task recognition, client coverage and scenario-specific evidence.

The 52 scenarios define Bearing’s scope from the start. Each has its own acceptance case. Teams can build and test a shared source of evidence once, then integrate all the workflows that use it. Run the full inexpensive replay suite on relevant changes. Use the integrated release study for the decisions that need an acting agent, and keep unsampled cases visible in the coverage register.
