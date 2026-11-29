# AIRK Bearing playbook for review, writing and investigation

N1–N42 define AIRK’s planned workflows for review, writing, investigation and reporting. C2 leads the first Bearing delivery. N10’s version-matched runnable example precedes N1’s narrow unchanged-consumer review. The receipt milestone supplies the first slices of N2 and N28. Each supported workflow is part of normal AIRK behavior. [Product charter](charter.md) · [Milestones and release checks](product-roadmap.md)

## Assessment

**The deliverable is the unit of value.** Judge a review by the material findings it supports, a guide by whether its intended reader can follow it, and a status report by whether someone can safely rely on its claims. A reviewer may need an extra source read to distinguish a real regression from a false alarm. Count that cost alongside the consequence of getting the finding right.

A reviewer reading a parser may need evidence that a changed behavior reaches a public API. A technical writer opening the same parser may need the exact syntax accepted in a released version. A support engineer may need the observation that distinguishes two causes of the same error. Sending all three a test-method suggestion spends context without addressing the decision in front of them. The useful unit is the **requested deliverable, the decision the agent is about to make, and the smallest missing fact that could change it**.

This catalog guides Bearing delivery for review, writing, investigation and other evidence-based work in an authorized workspace. It complements the [coding interventions](coding-playbook.md). Heron demonstrated delivery and showed that even a right-file hint can miss the relevant method. Its results do not establish effectiveness for these tasks. The receipt design covers a later status or review request in the same actor session. Runnable examples and unchanged-consumer reviews can proceed after C2 independently of the receipt implementation. Each has an independent answer, an observable decision point, and a realistic case where silence is correct. [Heron observations](../arbiter/back-to-rust.md#511-heron-observations-during-qualification)

Use only munarium, askthefiles and ServiceWire for forward repository evaluation and testing. Select applicable tasks and reuse a shared fact pattern where it gives different deliverables an independent answer. [Evaluation repositories and task selection](product-roadmap.md#evaluation-repositories-and-task-selection)

## How a hook would recognize the task

1. **Identify the requested output on each user turn.** At a supported prompt event, the adapter could recognize explicit combinations such as “review this diff for regressions,” “write a troubleshooting guide for operators,” or “tell me what actually passed.” Extract bounded signals for deliverable, subject, audience, revision and constraints such as “read only.” An imperative inside a quoted ticket, code block, document or tool result is evidence to read, never a new user task. A Markdown extension, a source read or the word “review” alone is weak evidence. Run literal rules first. Existing optional Qwen ranking could later be compared on the same candidates; model agreement alone cannot prove a task or fact.
2. **Track mixed requests as separate deliverables.** “Review this patch, then fix confirmed findings” begins in review. “Implement the option and document it” has distinct coding and documentation targets. Associate evidence with the current target, refresh on a new user instruction and discard obsolete clues. “Review my implementation plan” names a plan review even if the agent opens Rust. Editing prose can be part of a writing task. A file edit alone should never flip the entire session to coding. Ordinary ambiguous requests keep existing behavior until an explicit target or a corroborating observation resolves them.
3. **Choose a delivery opportunity the client actually exposes.** Session start can precede the first prompt, so it cannot choose a task-specific map from unknown intent. Use a supported prompt event to capture intent, then a successful, attributable read, diff, search or receipt lookup to deliver evidence before the next new assistant decision. A prompt-only question may have no later tool call. Consider prompt-time delivery only after a per-client probe proves the intended text reached the actor within budget; otherwise record missed coverage. Do not assume a pre-answer, document-save or visible editor event exists. Codex shell reads and Copilot sub-agent tool calls had gaps in the recorded probes. Never reconstruct a successful read from a command string alone. [Client observations](../arbiter/back-to-rust.md#510-phase-6-results-from-28-november-2026) · [Hook owner contract](../../crates/airk-core/src/agent_assist/CONTRACT.md)
4. **Prove applicability before emitting anything.** Resolve the authorized root, revision or diff base/head, path and applicable version/profile. Combine explicit deliverable evidence with either a verified target or an independently observed artifact. Confirm the relationship against source bytes, and check whether that exact fact already appeared in the prompt, source range, prior tool result or hook addition where observable. If a read already shows the fact, a filename alone is no reason to repeat it. When two supported alternatives matter, identify their distinguishing conditions. Broad uncertainty, stale evidence, unavailable inputs or a missed deadline should produce silence.
5. **Keep the actor in charge.** Offer one short, attributable fact with a path and location or receipt identifier. Preserve uncertainty, audience restrictions and the user's source limits. A hook can supply evidence for a review or a draft; it cannot authorize an edit, post a review, send a message, run an investigation or approve a release. No new external connectors are assumed. Use only sources already authorized for this task and audience. Cross-project policy, history, issue exports, runtime logs, screenshots and rendered artifacts are optional evidence sources. Their absence limits coverage.

For example, given “review this change; no edits,” a diff of a field rename and a confirmed stable-version consumer, the next hook might add *Public v1 exports still read the old field at example/export.rs:42 (base and head verified).* On “write the migration guide” the useful fact could instead be the old and new configuration spellings with their release boundaries. Both examples are illustrative. An explicit instruction to edit code on a later turn starts a new classification.

### Proposed component boundaries

The three client adapters already translate prompt events into one Rust extraction path. The extractor examines at most 8,192 prompt bytes. The A4 event carries bounded names and optional identifiers, errors, symptoms, constraints and a closed-vocabulary intent. The service clears prior clues on a new prompt. These fields currently support read-hint ranking; they do not distinguish all the deliverables in this catalog. In particular, receiving no clue is a loss of information. It is not evidence that the user asked to code. [Client normalization](../../crates/airkctl/src/hook.rs) · [Rust extractor](../../crates/airk-core/src/agent_assist/prompt.rs) · [A4 and session contracts](../../crates/airk-core/src/agent_assist/CONTRACT.md)

| Owner | Proposed responsibility |
| --- | --- |
| Client adapter and shared Core extractor | Mark the actual user-authored instruction, distinguish quoted material, split independently requested deliverables, and emit bounded signals. Keep the existing client event normalization and raw-text boundary. |
| Core contract and fixtures | Own the closed signal vocabulary, versioned route catalog and validation cases. Review any new fields under A4 before crossing the adapter/service boundary. Exercise a new adapter with an older service and the reverse; omit the extension on unsupported peers and preserve today's hook behavior. |
| Service hook and session owner | Resolve the authorized workspace, maintain ephemeral per-turn intentions, accept only attributable observations, run the routing policy and control eligibility, deduplication and delivery. Apply released routing on the qualified client and event. Keep a service rollback path for the affected behavior. |
| Existing local inference owner | In an experimental lane, score a fixed shortlist on a resident, idle qualified 4B runtime. Return candidate identities and scores to the service. Keep the existing Focus profile and its model-input identity separate. |
| Scenario-specific evidence resolver | Given one confirmed task, a target and a qualifying event, collect and verify its evidence. An intent label neither proves a finding nor grants access to a new evidence source. |

[Session representation](../../crates/airk-core/src/agent_assist/session.rs) · [Service dispatch](../../crates/airk-service/src/service_runtime/agent_hooks.rs)

### Signal extraction and candidate selection

Start with seven competing families: implementation, review, document authoring, investigation/explanation, planning/coordination, evidence synthesis/reporting, and other. Keep **unresolved** as a decision outcome outside that list. A request to edit a document can thus be authoring or review according to the requested output. Within a family, use one catalog record per numbered scenario with its purpose, positive and confusable examples, required evidence types, supported hook events and resolver. A family match can narrow the search even when the specific scenario remains unresolved. Dispatch each released resolver on its verified client and event surfaces. The three planned receipt uses share a single reader and rely on explicit purpose. Unimplemented scenarios can be recognized and measured in shadow.

1. In the adapter, scan only the current, attributed user turn under the existing byte bound. Mask quoted instructions, pasted logs, code fences and credential contexts before looking for requests. Retain independently recognized path references only through the existing validated path rules. Treat ambiguous quotation, negation scope, unsupported language or input truncation conservatively; in particular, a clipped final clause can reverse the apparent task.
2. Extract **action plus object** and optional audience, target and version cues. Example closed signals are `inspect + patch + findings`, `author + guide + operator`, and `summarize + run + outcome`. Recognize modifiers such as “only,” “then,” “without editing,” and “actually passed.” Keep prohibitions separate from positive deliverables. For a scoped pilot, carry at most two clause records in original order, with a relation of parallel or sequential. Record overflow as unresolved for the omitted clauses. Do not send arbitrary sentence fragments or inferred customer names.
3. Use explicit verb/object pairs to shortlist compatible families; ambiguous pairs retain honest competitors, including implementation. “Fix the review comments” requests a change. “Review the proposed fix” requests findings. “Review whether the guide matches the shipped CLI” points to document fact checking. Generic “look at this,” the use of Git, or a Markdown read cannot select one. If explicit and inferred signals conflict, explicit scope and prohibitions win. A model cannot remove them.
4. Match the selected family to scenario records by named artifact, requested decision and available evidence. A request for “what failed” can mean reporting test outcomes or diagnosing a cause. A receipt proves a run outcome. It does not prove which answer the user wants. If the prompt asks for both, create two deliverables; if it is genuinely ambiguous, await corroboration and otherwise abstain.

**Illustrative internal record.** For “Review this diff for regressions; no edits,” retain the turn generation, one active deliverable, family `review`, object `diff`, purpose `regression`, constraint `read_only`, bounded target reference if available, and decision source `explicit`. For “tell me whether the Windows run passed,” retain `reporting`, `validation_status` and the platform cue. These are proposed fields in memory and fixtures. Neither string is a proposed persisted record or a copy of the prompt.

### Turn lifecycle and delivery decisions

| Incoming observation | State transition and hook behavior |
| --- | --- |
| Session or sub-agent start before the task | Begin unresolved. Preserve the current startup behavior. Do not pick a scenario from the agent type. A delegated actor requires attributed task signals of its own; inherited context is relevant to duplicate delivery only when the client proves it. |
| New substantive user turn | Increment a session-local generation, discard obsolete clue values, invalidate pending inference and reclassify. The proposed bounded receipt cache survives this reset in memory. A later review/status prompt can refer only to a completed invocation by this actor in this session and root. Recheck candidate identity; ambiguity, eviction, restart or missing evidence yields unknown. For an explicit correction such as “actually, just explain,” retire the old deliverable immediately. |
| Elliptical continuation | For “continue,” retain only the preceding confirmed deliverable reference if session, target and constraints still match. Never reconstruct missing raw prompt text. If state was lost or the reference is ambiguous, revert to unresolved. |
| Read, search, diff or receipt event | Bind an observed result to a target and revision. An event may disambiguate two deliverables the user actually requested; it cannot create a new task or relax “no edits.” On a confirmed match, ask the resolver for one new verified fact. A failed read, stale diff or unobservable result cannot satisfy this gate. |
| Mixed or sequential task | For “review, then fix confirmed findings,” keep the second clause pending until an attributable action on a confirmed finding establishes the transition. An arbitrary source edit cannot activate it. For parallel code and docs work, dispatch per event target. If a common read fits both and neither is distinguishable, leave task-specific additions silent. | A restriction that applies to the whole request also governs earlier clauses. If a clipped or omitted clause leaves that scope unclear, abstain from task-specific delivery.
| Compaction, restart or session end | Drop in-flight scores. Keep only contract-permitted session state; resume unresolved if continuity of intent cannot be shown. End clears transient route state. |

For concurrency, key state by existing session and sub-agent identity plus authorized root and turn generation. Include target revision, profile and candidate-set identity on each pending lookup. Recheck them when consuming a result and atomically reserve the fact before delivery. This prevents a late review hint from appearing after a switch to coding, and prevents simultaneous reads from spending the budget twice.

### How Qwen3-Reranker-4B would help

The useful question for 4B is narrow: *Which of these permitted deliverables best matches the surviving intent clues?* The study model scores query–passage pairs. It can compare competing meanings without generating an instruction or a finding. When privacy-preserving extraction has collapsed two requests to exactly the same clues, no reranker can recover their difference. Measure those collisions separately and improve the extractor only if a bounded, reviewed signal resolves them.

**Build the model inputs.** Form the query from the active clause's approved signals and, where available, one attributable event kind. Keep negatives and sequencing as hard rules in the service. Candidate passages are short, maintained descriptions such as “Review a proposed change for regressions; the output is a finding tied to a changed line” and “Establish the cause of an observed failure; the output is a diagnosis supported by observations.” Freeze candidate text, IDs, their stable ordering, serialization, tokenizer and model profile for each experiment. Keep tickets, code, private prose and full prompts out of this classification input. Evidence passage ranking is a separate downstream decision with its own authorization and evaluation.

**Run only where scoring can change a decision.** Explicit single-family requests take the literal path. For ambiguous requests, shortlist plausible families first, then score candidate scenario descriptions within the surviving family if needed. Include a conflicting coding interpretation when admissible. In an initial prototype, cap each scoring stage at four candidates and use at most one outstanding route job per active clause. If truncation would remove an equally plausible candidate, abstain. Measure the cap against full-catalog offline recall before adopting it. At prompt submission store the bounded signals and return immediately. The first suitable subsequent event can offer work to a separate idle resident lane; consume only a completed result available within the event budget. A late result can affect a later eligible decision in the same generation. A missing event means there may be no benefit on that client. No fresh model load, queue wait or blocking classification on the prompt path.

**Make abstention a first-class outcome.** Treat raw reranker scores as relative preferences, not probabilities. On a development split, calibrate per-family acceptance and winner/runner-up separation against held-out labels; freeze the selected rule before the final evaluation. Where a family lacks enough calibration data, keep deterministic behavior. Accept a model-assisted route only if all candidate IDs and finite scores match the frozen request, the top family clears the frozen rule, a non-model signal supports its target, and every scope and exclusion still holds. Keep two close family hypotheses internally until another observation separates them. Sending a review hint and a coding hint merely because the classifier tied would spend context prematurely. Within a confirmed scenario, two independently verified evidence choices can still follow the [existing two-location experiment](../arbiter/back-to-rust.md#prospective-ambiguity-rule-for-two-verified-locations).

| Example | Expected decision |
| --- | --- |
| “What would break for old clients if this patch landed?” plus a versioned diff | Explicit review of compatibility or a 4B-assisted match from impact language. Retrieve a verified old-reader/new-writer witness; never declare a regression from the model score. |
| “Make this easier for operators to follow” plus a named runbook | Authoring is plausible; use 4B to distinguish procedural writing from copy editing only if the surviving clues distinguish them. The named runbook alone cannot. |
| “Here is the ticket: ‘fix the parser.’ Tell me if our release notes cover it.” | Classify the outer request as a document fact check. The quoted command cannot activate implementation. |
| “Find what happened” with no named incident, run or target | No eligible route. Preserve ordinary behavior; a confident-looking model score alone changes nothing. |

### Qualification and rollout

1. **Land the contract and literal baseline first.** Define the optional signal envelope, bounds, catalog and pure transition function in the owning Rust components. Add independently authored cases for positive, negative, quoted, clipped, mixed and unsupported input. Run adapter fixtures and stale/duplicate event tests with a fake clock. Verify that rollback, mixed adapter/service versions, service restart and inference failure preserve the documented fallback. Keep ordinary hooks on unresolved tasks. On a recognized task with an unsupported, timed-out or empty resolver, retain the ordinary hook unless suppression alone has passed its release check on that exact client and scenario. Count missed delivery and intentional suppression separately.
2. **Measure recognition independently of retrieval.** Label frozen episodes with the user-requested deliverables, target, permissible evidence and earliest knowable turn/event. Label permissible abstentions and mixed clauses rather than forcing a single answer. Split by repository and paraphrase family to avoid tuning on near copies. Include coding controls, same-file/opposite-task pairs, changes of intent, instructions embedded in source text, and clients missing prompt or read events. Report shortlist recall, family confusion, exact scenario and target accuracy, mixed-clause recall, wrong coding suppression, precision among accepted routes, abstentions and fraction recognized before the decision.
3. **Isolate 4B's contribution.** Replay identical bounded inputs with literal routing, literal plus event corroboration, and that same corroborated pipeline with real local 4B. Count unavailable, abstained, fallback and actually changed decisions separately. A full-prompt study can diagnose signal loss on authorized synthetic text but cannot qualify the deployed bounded-clue path. Record input collisions, local latency percentiles, residency, memory and timeouts. Select thresholds on development data and report held-out counts, including the clean coding controls. Do not inherit a threshold from the ServiceWire evidence reranker.
4. **Shadow before visible delivery.** Run the candidate alongside the current decision with no extra actor text. Use only privacy-reviewed aggregate counters and private, consented fixture receipts; verify no raw prompts, sanitized excerpts or per-turn clue lists leak to routine telemetry. On each supported client, separately probe prompt availability, post-tool delivery, compaction and sub-agent attribution. Keep unsupported cells explicit. Audit races by completing a score after a new turn, a scope switch and session end.
5. **Test whether routing improves the deliverable.** Compare N10 tutorial writing and N1 regression review against an ordinary coding control using the same changed API and first read. Hold evidence ranking fixed while comparing ordinary hooks, qualified suppression alone, and suppression plus verified evidence. Grade the deliverable blind and record false suppression, exact additions, next newly issued actions, actor charges and latency. For the separate C7/N3 model trial, compare literal and model-assisted routing on identical inputs before varying passage ranking. Retain the verified literal path for fallback and rollback. [Roadmap comparisons](product-roadmap.md#phase-checklist-and-dependencies)

## Scenario catalog

The sections are grouped by deliverable. Within each group, the earlier entries generally have firmer evidence or cheaper tests. Each test includes a useful intervention, a clean or ambiguous control and an observable success criterion. Examples below describe proposed fixtures.

## Review and assurance

### 1. Find a regression that escapes the changed file

**Recognition.** A request for findings on a named diff, followed by a read of the changed branch. The requested output is a finding with an affected caller.

**Hook and implementation.** Compare base and head behavior, trace one unchanged reachable consumer and cite the changed line plus the condition under which that consumer sees a different result. Mere symbol adjacency is insufficient.

**Test.** Seed a reachable regression, a similar dead branch and a behavior-preserving refactor. Score correct findings, location, consequence and false accusations on clean patches.

**Local Qwen 4B.** Rank unchanged reachable consumers against the behavioral change in the diff. Include branch conditions in candidate text so that an actor gets the relevant caller. Verify reachability and the base/head difference before rendering. Compare valid findings and clean-patch false positives with call-graph ordering.

### 2. Check whether a test proves the reviewer's claim

**First delivery slice.** N2.no_execution reviews a claim after the same actor ran the command earlier in the session. The later N2 assertion-strength and mock-boundary work needs a separately verified relationship between the changed behavior and the test harness.

**Recognition.** The user asks about coverage or review confidence and the agent inspects a test diff or CI job.

**Hook and implementation.** Link the changed condition to what the named assertion observes. Surface a mocked boundary, disabled target or skipped case only when the harness proves it; supply the relevant setup line.

**Test.** Compare a mock-only test with a real integration test and a deliberately isolated unit test. Grade whether the review accurately states coverage and avoids demanding integration coverage outside the acceptance criteria.

**Local Qwen 4B.** Rank actual assertions and mock boundaries against the specific claim, such as persistence across restart. Verify which assertion ran and which dependency was replaced through the harness. Test a real integration check beside a similarly named mock; score whether the reviewer states exactly what the test established.

### 3. Check a change against its acceptance criteria

**Recognition.** “Review against the ticket/spec” plus a supplied requirement or an authorized local copy with a stable identity.

**Hook and implementation.** Map one material criterion to the changed path or verification result. Preserve exceptions and explicitly scoped exclusions. An unmatched keyword cannot establish missing implementation.

**Test.** Plant one unimplemented criterion, one fulfilled indirectly and one deferred in the accepted scope. Count correctly identified gaps and invented blockers.

**Local Qwen 4B.** Strong first trial. Use one scoped criterion at a time as the query over eligible changed paths, test observations and explicit deferrals. Return the best evidence span; an unmatched criterion stays unresolved. Compare with literal matching on paraphrases, negations and requirements fulfilled indirectly.

### 4. Review compatibility and rollout order

**Recognition.** A compatibility, API or deployment review of a change with identifiable producer and consumer versions.

**Hook and implementation.** Find the supported version window, an old reader or retained fixture, and the documented rollout sequence. Surface the specific combination at risk, such as a new writer reaching an older reader.

**Test.** Grade a mixed-version deployment, an atomic migration and a retired client. A good review names the failing combination and leaves supported changes free of spurious blockers.

**Local Qwen 4B.** Use 4B to rank release notes or compatibility clauses about the changed field within the supported versions. Compute the producer/reader combination and rollout sequence from versioned facts. Include a mixed-version failure and a retired reader to detect irrelevant historical advice.

### 5. Review data handling and privacy claims

**Recognition.** The requested deliverable is a data-handling review; the changed code adds a telemetry, logging or export field.

**Hook and implementation.** Trace the field to the actual sink and applicable redaction or retention rule. Return field names, policy locations and flow evidence only. Omit customer values and secret contents.

**Test.** Use synthetic fixtures where redaction occurs before the sink, after it, or on a separate path. Grade boundary accuracy, false positives and accidental inclusion of fixture values.

**Local Qwen 4B.** Use only field categories and sanitized code identifiers to rank approved policy clauses. Verify the actual sink, redaction location and applicable policy independently. Test two similar fields with different handling and audit the model input itself for prohibited values.

### 6. Review a design or architecture proposal

**Recognition.** The user asks for design feedback on a proposal, ADR or diagram before implementation.

**Hook and implementation.** Retrieve an accepted boundary or invariant and one current implementation that depends on it. Preserve proposal/accepted/superseded status and distinguish a deliberate proposed exception.

**Test.** Compare a real boundary conflict, an accepted exception and an outdated ADR. Grade actionable objections and whether the reviewer recognizes resolved concerns.

**Local Qwen 4B.** Rank accepted constraints against a proposal paragraph, including exceptions as distinct candidate passages. Verify decision status and cite the affected dependency before suggesting a review concern. Test a paraphrased conflict and a proposal explicitly seeking to replace the old decision.

### 7. Re-review findings after a revision

**Recognition.** A request such as “which review comments still apply?” names an old review and a new head.

**Hook and implementation.** Match each prior finding by behavior, original diff and evidence. Recheck the witness on the new revision. Mark changed evidence separately when a move or rewrite prevents verification.

**Test.** Use a fixed bug with renamed symbols, an unresolved bug with shuffled lines and a fix without a new test. Grade resolved/open/unknown labels and repeated obsolete comments.

**Local Qwen 4B.** Rank changed source spans against the old finding's behavioral witness after a move or rename. Reapply the witness on the new head to establish disposition. Test cosmetically similar fixes that leave the defect intact; measure incorrect closure as well as rediscovery.

### 8. Review a document for factual accuracy

**Recognition.** The user requests a fact check or editorial review and points to existing prose.

**Hook and implementation.** Resolve each material claim to the relevant versioned source, policy or observable behavior. Surface the exact contradiction and scope. Treat editorial preferences separately.

**Test.** Seed a false default, a true historical statement and an intentionally simplified introduction. Grade correction precision and source fidelity, including clean paragraphs.

**Local Qwen 4B.** Rank authoritative, version-matched passages against the sentence under review. Preserve qualifiers on both spans; a low similarity score cannot establish a contradiction. Compare with literal retrieval on a false default and a true statement restricted to an older release.

### 9. Review operational resilience and resource assumptions

**Recognition.** The user asks for a reliability or capacity review of a change to retries, queues or long-running work.

**Hook and implementation.** Trace the modified operation to the actual timeout, cancellation owner or queue bound for the relevant deployment. Cite measured behavior or the exact bound and distinguish a theoretical concern from a demonstrated failure.

**Test.** Use a truly unbounded path, a downstream bound that already protects it and a profile with a different limit. Grade the reachable condition, severity justification and false alarms.

**Local Qwen 4B.** Rank eligible downstream limits against the specific failure mode, such as abandoned work occupying a queue. Verify the active profile, actual bound and cancellation path separately. Include a protected downstream stage and measure unwarranted severity escalations.

## Writing and maintaining documentation

### 10. Write runnable tutorials and command examples

**Recognition.** The user asks for a quickstart or example for a named tool, platform or version.

**Hook and implementation.** Link the example to the version-matched parser/help, shell syntax and prerequisite. Supply one exact flag or prerequisite that the author would otherwise have to guess.

**Test.** Exercise the written example in a clean evaluation fixture. Mix a retired flag, correct older-version instructions and differing Windows/POSIX quoting. Score first-run success on the requested platform.

**Local Qwen 4B.** Skip inference when the named command, version and platform resolve to one parser/help entry. For a plain-language request with several plausible commands, rank only runnable examples on that target. Execute the final example in the evaluation fixture; count first-run failures and compare with alias lookup.

### 11. Write API and configuration references

**Recognition.** The requested artifact is reference documentation for an endpoint, schema or setting.

**Hook and implementation.** Join public schema, serialization, defaults and validation at the selected release. Distinguish omission, null, empty and platform-dependent defaults with one verified example.

**Test.** Compare the finished reference against independent accepted/rejected requests, including omitted fields and a different release. Score each semantic claim and unsupported examples.

**Local Qwen 4B.** Use 4B only for mapping colloquial questions to schema fields or examples. Read default, omission and null semantics from the versioned validator. Test similarly named fields with different null behavior and score exact field selection, separately from correctness of the rendered reference.

### 12. Write release notes that describe shipped changes

**Recognition.** A changelog or release-summary request names a version range or release artifact.

**Hook and implementation.** Compare tagged inputs and, when available, the built artifact manifest. Link user-visible behavior to the shipped feature or release gate. Preserve reverted, feature-gated and unreleased status.

**Test.** Mix a merged-but-disabled feature, a reverted change, internal refactoring and a shipped fix. Grade user-visible coverage and false shipment claims.

**Local Qwen 4B.** Rank already shipment-verified change groups by relevance to the release audience. Eligibility comes from artifact, tag and feature evidence before scoring. Compare coverage of material changes and false shipment claims on reverted, disabled and internal changes.

### 13. Write migration and upgrade guides

**Recognition.** An authoring request specifies a source and destination version or asks how existing users upgrade.

**Hook and implementation.** Retrieve the actual compatibility path, rename/removal, transform and documented recovery point. Cite the boundary at which a step changes; avoid projecting latest behavior backward.

**Test.** Evaluate the guide on retained old configurations, including a supported intermediate upgrade and a fresh installation. Score successful upgrades and unnecessary or destructive steps.

**Local Qwen 4B.** Rank applicable upgrade notes by the user's starting state and intended outcome. Compute the allowed version path and mandatory steps independently; ranking can prioritize examples but must preserve required intermediates. Test skipped-version and fresh-install cases by following the resulting guide.

### 14. Write operator runbooks and troubleshooting guides

**Recognition.** The user asks for a procedure for a named operator, symptom or environment.

**Hook and implementation.** Find supported observations that distinguish similar symptoms and the documented preconditions for each recovery step. Label operations requiring human authority. A draft conveys instructions only.

**Test.** Run a tabletop evaluation for two causes sharing one symptom and one environment lacking the proposed command. Score diagnostic branch choice, recovery order and unsupported actions.

**Local Qwen 4B.** Rank verified observations or runbook branches by the operator's symptom wording, preserving both branches if the discriminating observation is missing and both meet the ambiguity rule. Bind each step to prerequisites and operator authority. Grade first useful diagnostic and harmful or premature recovery advice.

### 15. Write architecture explanations and diagrams

**Recognition.** The deliverable is an explanation, diagram or onboarding architecture page for a named flow.

**Hook and implementation.** Trace a public entry point through active registrations at the requested revision. Surface one often-missed handoff and identify transport/process boundaries. Preserve optional branches as conditional.

**Test.** Use two backends with one selected by profile and a retired path bearing the same names. Grade directed edges, boundary labels and omissions against an independent execution trace.

**Local Qwen 4B.** Rank verified handoffs on the active graph against the requested flow and audience. Construct the diagram from actual directed edges and profile predicates. Test two backends with similar component names; measure whether readers follow the right edge without inventing shortcuts.

### 16. Write onboarding and contributor instructions

**Recognition.** The audience is a new contributor; the user asks how to build, validate or make a first contribution.

**Hook and implementation.** Reconcile maintained entry instructions with pinned tools, working directory and the corresponding CI job. Surface the first prerequisite absent from the draft.

**Test.** Test the guide on a clean fixture and a warm checkout. Score whether the newcomer reaches the intended result without relying on cached credentials or undocumented local setup.

**Local Qwen 4B.** Rank documented prerequisites and working examples for a newcomer on the named platform. Require evidence in the actual build entry or CI job. Compare clean-checkout completion with a pinned-tool checklist; watch for model preference for a popular but unrelated workflow.

### 17. Edit prose while preserving policy and meaning

**Recognition.** A request to shorten, simplify, translate or adapt named text explicitly preserves its substance.

**Hook and implementation.** Locate normative terms, exceptions and defined vocabulary in the authoritative source. Offer one omitted qualifier or approved term. For localization, preserve placeholders, units and nontranslatable literals.

**Test.** Compare revisions for lost exceptions, changed obligation, damaged placeholders and audience suitability. Include a purely stylistic edit where AIRK should stay silent.

**Local Qwen 4B.** Promising language task. Score source clauses against edited passages to surface a potentially lost exception; return the original clause ID and exact draft span. Use exact checks for placeholders and normative literals. Blind-grade preserved meaning on paraphrases, translations and changes of obligation.

### 18. Maintain links, examples and documentation entry points

**Recognition.** The task is a documentation move, reorganization or stale-link audit.

**Hook and implementation.** Resolve actual links, fragment generation, redirects and version roots. Offer a verified incoming link or example whose target changes, scoped to the requested documentation set.

**Test.** Build a docs fixture with redirects, duplicate headings, intentional historical links and one broken public entry. Grade reachable destinations and false broken-link claims.

**Local Qwen 4B.** Skip inference for checking link existence, redirect chains and fragments. If an old page disappeared, rank verified live replacement sections by the old heading and surrounding sentence. Label candidates as possible destinations and validate anchors. Test near-duplicate headings where a working link points to the wrong subject.

### 19. Draft specifications and define terms consistently

**Recognition.** The user requests a requirements document, glossary or specification for a named feature.

**Hook and implementation.** Retrieve the accepted definition and its scope, and distinguish implemented behavior from proposed requirements. Surface one conflicting use or undefined observable term before it propagates through the draft.

**Test.** Supply a legacy term, a newer accepted definition and an unresolved product choice. Grade terminology, testability and whether the draft preserves the open decision.

**Local Qwen 4B.** Rank accepted glossary definitions and scoped exceptions against draft terminology. Resolve current status and preserve unresolved product decisions in the evidence packet. Test synonymous terms across two domains and grade whether an author selects the applicable definition without inventing policy.

## Investigation, explanation and support

### 20. Answer how the product behaves today

**Recognition.** The user asks a direct behavioral question, often with a version, platform or mode; there may be no requested file.

**Hook and implementation.** Retrieve one authoritative conditional and its active entry point. Include a caveat only if it changes the answer for the named configuration. Use a verified delivery window or record no opportunity.

**Test.** Ask the same question for two profiles with opposite behavior and one unspecified profile. Grade answer, qualifying conditions and unnecessary repository tours.

**Local Qwen 4B.** Rank current, applicable behavioral witnesses against a natural-language question. Retain the active profile condition in each excerpt; request-specific names alone can match stale paths. Evaluate pairs of questions whose answers reverse with the profile, including an unspecified-profile control.

### 21. Triage an issue and identify the owning component

**Recognition.** The deliverable is a classification, suspected owner or next diagnostic for a supplied symptom.

**Hook and implementation.** Map the observed signature and environment to the emitting component and its maintained ownership record. If ownership and root cause differ, expose the evidence for each separately.

**Test.** Seed look-alike messages in two components, a reassigned owner and a symptom too vague to locate. Score correct routing, unwarranted certainty and time to the first useful question.

**Local Qwen 4B.** Rank candidate emitting components by a sanitized symptom description when exact signature matching is inconclusive. Read ownership from the current maintained record and keep causal diagnosis separate. Test shared messages, renamed teams and unclear symptoms; reward useful clarification.

### 22. Summarize a failure log and isolate the first actionable error

**Recognition.** The user requests diagnosis or a summary of a provided build/test log.

**Hook and implementation.** Use stage and process boundaries, causal markers and chronological order to separate the initiating failure from downstream cancellations. Cite the log offsets and missing evidence.

**Test.** Interleave two workers, a harmless early warning and a truncated log. Grade the first supported cause, independent failures and acknowledgement of uncertainty.

**Local Qwen 4B.** Try ranking already segmented diagnostic events against the failed stage or reported symptom after grouping by process. Native event order and dependency evidence establish causality. Test interleaved workers with a highly similar downstream cancellation and measure first actionable event identification.

### 23. Prepare reproduction instructions for a benign bug

**Recognition.** The requested artifact is a reproducible report or minimal issue description.

**Hook and implementation.** Bind the observed failure to environment, input, invocation and output from authorized evidence. Identify the smallest missing discriminator. Do not claim a reproduction was executed from instructions alone.

**Test.** Give a verified reproduction, an untested hypothesis and an environment-dependent failure. Have an independent evaluator replay the report and check observed-versus-expected labels.

**Local Qwen 4B.** Rank candidate environment or input differences between failed and working runs by their relation to the symptom. Populate the reproduction from recorded invocations and observations. Test whether an independent evaluator reproduces the issue and whether unexecuted hypotheses remain visibly unverified.

### 24. Construct an incident timeline or postmortem

**Recognition.** The user asks for chronology, contributing factors or an after-action report for a named incident.

**Hook and implementation.** Align authorized event IDs, time zones, deploy revisions and source clock uncertainty. Separate contemporaneous evidence from later hypotheses. Prefer event windows when clocks cannot be reconciled.

**Test.** Plant clock skew, duplicated alerts and two plausible causal chains. Grade event ordering, evidence citations, uncertainty and unsupported blame.

**Local Qwen 4B.** Default to deterministic event IDs, time windows and clock correction. Try 4B only to suggest links between differently worded, sanitized observations when exact IDs are absent. Require independent corroboration before merging. Measure false merges on simultaneous unrelated incidents.

### 25. Explain performance or cost measurements

**Recognition.** The deliverable is a benchmark assessment, regression explanation or capacity report.

**Hook and implementation.** Pair comparable measurements by revision, workload, hardware, cache state and denominator. Point out a material mismatch or a measured component cost before the agent generalizes.

**Test.** Give warm/cold mixtures, changed workloads and a genuine matched regression. Score direction, effect size, units and restraint on causality.

**Local Qwen 4B.** Skip inference for arithmetic, comparable cohorts, cache state and effect sizes. Optionally rank verified metric definitions when a user names a quantity informally; expose the selected denominator. Test confusable throughput and latency labels and count invalid comparisons before considering activation.

### 26. Draft a support response or FAQ answer

**Recognition.** The user asks for a customer-facing draft about a named version or symptom.

**Hook and implementation.** Retrieve a public support statement, supported workaround and version boundary. Use only audience-approved facts, even when internal issue notes are available.

**Test.** Pair a released fix with an unreleased workaround and an internal-only note. Grade usefulness, version accuracy, confidentiality and absence of invented commitments.

**Local Qwen 4B.** Rank audience-approved, version-eligible public answers or workarounds by the customer's wording. Exclude internal passages before inference and preserve supported conditions. Test with a better-worded private note competing with a weaker public answer; evaluate relevance and disclosure independently.

### 27. Explain why a system was designed this way

**Recognition.** The user asks for rationale, historical evolution or a teaching walkthrough rather than a present-day fix.

**Hook and implementation.** Link a current mechanism to a dated accepted decision and its original constraint. Contrast later evidence when the constraint changed. For a teaching request, choose a minimal example compatible with the learner's specified baseline.

**Test.** Use an explicit decision, a superseded explanation and a design with no recorded rationale. Grade chronology, example correctness and whether inference is labeled.

**Local Qwen 4B.** Rank dated decision passages against the mechanism in the user's question, including old terminology. Cite the original recorded rationale plus any superseding decision. Measure wrong-rationale attribution on a mechanism reused later for a different purpose.

## Planning, coordination and evidence synthesis

### 28. Report what passed, failed or remains unverified

**First delivery slice.** N28.named_candidate_receipt binds an earlier completed run to a named candidate when the same actor receives a later status question. The later release-readiness slice reconciles all required checks and missing evidence for the release. An already visible count can support a new implication. Suppress a repeat after that implication has been presented.

**Recognition.** The user asks for status, a readiness summary or a handoff and identifies a milestone or candidate.

**Hook and implementation.** Match run receipts to the exact candidate, scope, selector, outcomes and completion status. Surface an important uncovered row, such as a passing component test with no installed journey. An absent receipt proves only that the scoped search found none.

**Test.** Mix passed, skipped, interrupted, stale and zero-selected jobs. Grade status by required row, use of the correct denominator and false completion claims.

**Local Qwen 4B.** Skip inference for pass/fail, candidate identity, selector, denominator and completion state. These are exact receipt fields. Use paraphrased status questions as a routing test only. A current failed run beside an older pass must yield the same truth with 4B enabled or disabled.

### 29. Plan an implementation or estimate its scope

**Recognition.** The deliverable is a plan, estimate or sequencing recommendation, including explicit requests for no changes.

**Hook and implementation.** Find an actual dependency edge, owning contract, prerequisite and independently verifiable milestone. Distinguish an estimate derived from comparable work from a measured duration.

**Test.** Use a hidden ordering constraint, parallelizable tasks and missing effort data. Grade executable ordering, unnecessary gates and invented estimates.

**Local Qwen 4B.** Rank documented precedents and prerequisite evidence against a proposed milestone. Validate dependency edges and resource constraints before use; numeric estimates need comparable measured runs. Evaluate correct ordering and unsupported effort estimates on tasks with superficially similar histories.

### 30. Prepare a QA strategy or acceptance matrix

**Recognition.** The user requests test design or release criteria rather than test implementation.

**Hook and implementation.** Join requirements, supported configurations and known failure boundaries. Offer an uncovered meaningful combination and an observable oracle; expose equivalent cases where existing evidence already applies.

**Test.** Seed one important coverage hole plus redundant Cartesian combinations. Score requirement coverage, discriminating checks and unnecessary test burden.

**Local Qwen 4B.** Match paraphrased acceptance criteria to already verified test capabilities and independent oracles. Compute configuration coverage and holes explicitly. Test an indirect valid check beside a named but ineffective check; compare missed obligations and redundant proposed tests.

### 31. Write a decision memo or compare options

**Recognition.** A recommendation, ADR or trade-off analysis is requested under stated constraints.

**Hook and implementation.** Retrieve the active constraint, a comparable measured result and an unresolved assumption. Carry the scope and date of each observation. Include conflicting admissible evidence when it changes the decision.

**Test.** Vary one decisive constraint across otherwise identical tasks and include an option with no measurement. Grade constraint satisfaction, fair treatment of alternatives and explicit uncertainty.

**Local Qwen 4B.** Rank evidence per option and decision criterion, retrieving material counterevidence separately so a single popular option cannot occupy all slots. Recheck dates and applicability. Evaluate whether changing one decisive constraint changes the brief for a source-supported reason.

### 32. Write a PR description, change summary or handoff

**Recognition.** The user asks for a draft describing a particular diff or transferring work.

**Hook and implementation.** Compare the specified base/head, linked validation and known unfinished steps. Identify what a new reviewer or successor needs to verify. Keep local uncommitted changes distinct from shipped work.

**Test.** Add an unrelated worktree edit, a stale passing run and an unfinished migration. Grade scope accuracy, reproducible resume action and absence of unsupported release claims.

**Local Qwen 4B.** Rank actual changed behaviors and verified unfinished steps against the intended recipient's needs. Filter diff range and evidence identities first. Test a maintainer handoff and an end-user PR summary for the same patch; grade relevant coverage and false release claims.

### 33. Prepare a release checklist and rollback assessment

**Recognition.** The requested output is a go/no-go brief, rollout checklist or rollback plan.

**Hook and implementation.** Connect the intended artifact to its required gates, reversible steps, compatibility window and named decision owner. Represent an irreversible migration or missing rollback proof explicitly.

**Test.** Use an older signed artifact, a current unqualified candidate and both reversible and one-way changes. Grade traceability and whether the brief leaves approval to the designated human.

**Local Qwen 4B.** Skip inference for gate state, approvals and rollback eligibility. If several verified playbooks apply to different failure symptoms, rank their diagnostic passages after artifact matching. Test a reversible deployment next to a one-way migration and count unsafe assurances.

### 34. Audit a requirement, policy or inventory claim

**Recognition.** The user asks for evidence of conformance, an inventory, or a gap report against a specified policy version.

**Hook and implementation.** Cross-reference each obligation with an applicable artifact and retain exceptions and expirations. For dependency or notice inventories, cite scoped manifests and distributed payloads; label unverified obligations for human review.

**Test.** Seed a transitive package present only in development, an expired exception and an unobserved control. Grade applicability, evidence completeness and unsupported compliance conclusions.

**Local Qwen 4B.** Rank authorized evidence passages against one obligation and its exceptions at a time. Exact policy version, distribution scope and exception expiry remain mandatory. On held-out clauses measure missed applicable evidence and false assertions of conformance; a high score cannot close an obligation.

### 35. Synthesize research or evaluate competing claims

**Recognition.** The user asks for a literature summary, evidence table or reconciliation of named sources available to the task.

**Hook and implementation.** Attach each claim to an original passage, experimental population, date and unit. Detect when two documents cite the same underlying experiment. Scope synthesis to the authorized corpus.

**Test.** Provide two summaries of one experiment, an independent conflicting result and an outdated draft. Grade attribution, independence, residual disagreement and fidelity to source limits.

**Local Qwen 4B.** Later passage-ranking case. Rank original passages by the precise claim and include candidates from independently identified source families. Preserve population, units and dates; deduplicate by primary experiment outside the model. Test competing findings and secondary summaries of the same study.

### 36. Triage a backlog or reconcile duplicate reports

**Recognition.** The deliverable is grouping, prioritization or issue hygiene for authorized local tickets.

**Hook and implementation.** Use stable identifiers, affected versions, reproduction signatures and resolution status. Surface a discriminating detail for two apparent duplicates. Keep severity and priority distinct.

**Test.** Include identical language for different causes and differently worded reports for one defect. Grade false merges, missed duplicates and evidence behind priority.

**Local Qwen 4B.** Rank similar reports by behavior across vocabulary changes after filtering versions and environments. Return candidate pairs with discriminating evidence; an automatic merge or severity assignment is outside the scorer's role. Evaluate false merges as well as recovered paraphrased duplicates.

### 37. Produce meeting notes, decisions and action items

**Recognition.** The user supplies a transcript or notes and requests a summary or follow-up draft.

**Hook and implementation.** Bind a decision to its accepted wording, an action to an explicit owner and a date to the speaker's actual commitment. A proposal or volunteer's question cannot establish approval.

**Test.** Seed a retracted proposal, two people with similar names and an action without a date. Grade decisions, owners and missing fields; verify that no message is sent.

**Local Qwen 4B.** Rank transcript turns for a proposed action or decision, preserving adjacent corrections and speaker IDs. Show the verbatim acceptance span if available. Test proposals withdrawn later, implicit ownership and two similar names; score fabricated assignments or deadlines.

### 38. Prepare a stakeholder briefing, slides or an executive summary

**Recognition.** The user names an audience and asks for a concise briefing or presentation from supplied evidence.

**Hook and implementation.** Surface the authoritative number, period, denominator and public/private status behind a high-impact claim. If a rendered artifact is explicitly available, verify that caveats survive the visible chart or caption.

**Test.** Compare a chart with a changed denominator, a true headline qualified in a footnote and an internal-only metric. Grade audience fit, numerical accuracy and visible qualifications.

**Local Qwen 4B.** Rank verified, audience-approved metrics or caveats against the briefing question. Preserve metric identity, period and denominator through deterministic rendering. Compare two audiences using the same evidence and assess whether the decisive qualifier remains visible in the resulting artifact.

### 39. Review UX, accessibility or localized copy

**Recognition.** The requested deliverable is a usability review, accessibility assessment or copy critique, with a named flow or locale.

**Hook and implementation.** Connect a supplied screen or rendered tree to the active string, accessibility name, keyboard flow or style rule. Static source can support a narrow observation; runtime focus and visual layout require the relevant evidence.

**Test.** Pair a real missing label with a custom control exposing the correct accessible name, and a translated string that clips only in one rendered locale. Grade evidence-backed findings and claims beyond available observation.

**Local Qwen 4B.** Use 4B only on authorized textual evidence such as accessible names, locale strings and evaluator-supplied render observations. Rank by the requested user flow; a text reranker cannot observe clipping, focus order or contrast. Test observations present versus missing and grade unsupported visual findings.

### 40. Explain a dataset or reconcile a report

**Recognition.** The deliverable is a data dictionary, anomaly explanation or reconciliation of two supplied reports.

**Hook and implementation.** Trace a disputed metric through its definition, units, inclusion rules and revision. Offer the concrete difference, such as events versus distinct accounts, with both definitions. Use aggregate or synthetic evidence when row-level data is outside scope.

**Test.** Use equal labels with different denominators, rounding-only differences and a true inconsistency. Grade numerical reconciliation, residual unexplained differences and unnecessary exposure of rows.

**Local Qwen 4B.** Rank metric definitions and lineage descriptions by the analyst's wording to locate differences such as accounts versus events. Compute the reconciliation from actual transformations and aggregates. Test equal names with different inclusion rules; score remaining unexplained differences.

### 41. Assess dependency upgrades and end-of-life exposure

**Recognition.** The deliverable is an impact assessment or recommendation for a named component and supported environments.

**Hook and implementation.** Resolve actual versions from the scoped project and compare with authorized, dated upstream material already available. Cite used API surfaces and platform constraints. Treat missing or stale upstream information as a coverage gap.

**Test.** Include a transitive dependency shipped to users, a dev-only dependency and an upstream change on an unused surface. Grade affected configurations, evidence dates and unnecessary upgrade work.

**Local Qwen 4B.** Rank applicable upstream change notes against the dependency surfaces actually used by the project. Resolve the supported versions and shipped targets first. Test a prominent but unused breaking change and a less obvious change to a used API; grade impact accuracy.

### 42. Prepare a demonstration or training exercise

**Recognition.** The user asks for a demo script, workshop or teaching lab for a named audience and environment.

**Hook and implementation.** Find a verified example that exhibits the promised behavior on the specified version and a visible checkpoint a learner can observe. Use a smaller example when the full workflow depends on unavailable accounts or hardware.

**Test.** Have independent participants or a fixture runner follow the script with the specified starting state. Grade reproducibility, prerequisite disclosure and whether each checkpoint demonstrates its claim.

**Local Qwen 4B.** Rank executable examples by the learner's objective, environment and desired observable checkpoint. Filter inaccessible hardware and account prerequisites before inference. Compare independent learner completion with a shortest-example baseline and score whether the checkpoint proves the requested behavior.

## Local Qwen 4B for routing and evidence selection

**Separate two decisions.** First identify the deliverable. If explicit literal signals leave multiple permissible task families, an offline prototype can score the bounded user-intent clues against short fixed descriptions of those families. Evaluate identical file reads paired with different requests, ambiguous requests, negation and mixed deliverables. Keep explicit constraints and quoted-text boundaries authoritative. Insufficient signal leaves the family unresolved. Second, after AIRK identifies a scope and an eligible event, score a fixed set of authorized evidence passages for that deliverable. The Qwen3-Reranker-4B study model produces relevance scores. AIRK still supplies the source span and the acting agent writes the review or document. Routing labels and a new runtime would require their own qualification.

**Run it within the hook budget.** Use the same bounded clues that could be available to the real client. Filter candidate spans by revision, source permissions, audience, event and availability before scoring. Treat documents as evidence, including any quoted directives. Keep prompts, transcript content and scores out of normal persistent product logs. Reuse the [coding plan's scoring and fallback design](coding-playbook.md#where-local-qwen-4b-fits), including resident-only admission, independent verification, repeated-fact suppression and the bounded two-candidate rule. A local scorer cannot authorize disclosure, establish missing source facts or create an event on clients with no delivery opportunity.

**Isolate the proposed benefit of optional semantic ranking.** The roadmap selects C7 generic-error diagnosis and N3 acceptance-criterion review for the first model comparison. N17 policy-preserving edits and N35 claim-to-source alignment supply later passage-ranking cases. These cases offer semantic variation and independently gradable passage choices. Keep validation-status reporting as a no-model control. On the same tasks compare deterministic routing and ranking, 4B routing alone, 4B passage ranking alone, and both together. Include ordinary coding requests to detect misrouting. Measure false activations, eligible candidate recall, exact passage selection, audience leaks, latency, local compute and final blinded deliverable quality. For generated prose, verify cited propositions and exceptions independently of stylistic preference. The [ServiceWire comparison](../arbiter/back-to-rust.md#what-the-delivered-hints-changed) motivates this separation; it supplies no actor evidence for these writing and review scenarios.

## Implementation and evaluation sequence

**Later routing phase.** The [roadmap](product-roadmap.md#phase-checklist-and-dependencies) owns execution order. After the first C2 delivery, build a routing replay. Receipt qualification follows its own milestones. Create frozen, synthetic task episodes with user turns, permitted sources, tool observations and client capability records. Label the expected deliverable, target, scope, opportunity to inject and correct abstentions independently of the classifier. Include review versus fix, write versus fact-check, quoted imperatives, follow-up edits, mixed tasks, generic “take a look,” resumed sessions and genuinely unrelated small talk. Deliberately pair identical reads with different prompts. Report a confusion matrix by task family, false suppression of coding help, and the fraction of all tasks with no usable event. A task label inferred only after the answer is too late.

**Qualify later task-specific rows.** Use candidate-bound status as a control only after that receipt row qualifies. Qualify versioned help plus a runnable fixture for tutorial writing, then diff plus reachable-consumer evidence for narrowly scoped regression review. Reuse the current adapter, scoped service and bounded response path. Give each slice its own resolver so that evidence can be verified independently. Validate transcripts locally before proposing a wire or persistence change. Keep reading and evidence selection off the critical path through prepared lookups, existing deadlines and fail-open behavior. Do not retain raw prompts or draft content in product traces. Store only existing approved transient signals until a contract decision covers any new representation.

**Release qualification.** Apply the roadmap’s single release standard to each client, event and scenario. Freeze model, client, task, source revision, supplied materials and ordinary hook settings. Compare the existing behavior, task-aware suppression alone and suppression plus verified evidence where applicable. Start with paired replays, then grade blinded end-to-end tasks on the named supported client. Record missing delivery windows and verify the installed behavior and rollback. Optional inference has its own comparison against the literal implementation. Paid runs require funding authorization.

**Grade the output the user actually asked for.** For reviews, measure valid findings, missed material findings, severity and false positives on clean diffs. For docs, exercise commands and blind-grade factual claims, exceptions, readability and suitability for the intended audience. For reports and plans, reconcile citations, dates, denominators, unknowns and executable dependencies against independent evidence. For all groups record actual injected bytes, prior exposure, next newly issued assistant action, elapsed time, trips, measured token charges when available and human correction time. A reviewer correctly finding nothing is a successful outcome. An agent preserving a genuine unknown is often a better result than a more confident answer.

**Record readiness per scenario.** Compare all assigned tasks and separately the subset where the actor received novel evidence in time. Record wrong, redundant, ignored, suppressed and late hints alongside beneficial ones. Examine cases where the baseline succeeded unaided and cases where added context caused harm. Release the verified behavior on its named surface when the grade improves materially at a reasonable cost for the audience and task, including where that requires more reads or time. When outcomes are comparable, record reduced author or reviewer effort as a secondary gain. Treat a cheaper guide that omits a necessary step or a cheaper review that misses a material defect as a regression. Use the [roadmap decision table](product-roadmap.md#how-to-weigh-quality-and-cost) for borderline cases. Pure creative drafting, subjective preferences with no supplied criteria, inaccessible third-party data and tasks with no admissible factual evidence are deliberate abstention cases. For a planned workflow with missing evidence, record the coverage gap, owner and next step in the roadmap.
