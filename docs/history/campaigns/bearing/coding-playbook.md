# AIRK Bearing coding playbook

C1–C10 are AIRK’s planned coding capabilities. Keep their identifiers stable in the roadmap and study receipts. C2 generated-source ownership ships first, C3 effective configuration follows, and C1 has a later receipt milestone. A released capability reaches supported clients through ordinary AIRK setup or upgrade. [Product charter](charter.md) · [Milestones and release checks](product-roadmap.md) Track replay, real-client delivery and directly observed actor outcomes for each ID in the [capability register](coverage.md).

Use the [parallel execution guide](parallel-execution.md) for the named producer seat and independent fixture author. The guide names each seat’s reviewer. The Opus coordinator integrates native changes.

## Assessment and priorities

AIRK is most likely to help when it can supply one missing repository fact while the agent still has a decision to make. In the paid ServiceWire ranking comparison, the 4B hint pointed to the correct test file and the wrong method. Both agents searched next, spent five trips, and passed. In the completed map comparison, only 12 of 22 pairs saw different startup text. Those pairs took 122 trips with the smaller map and 120 with the default map. These observations favor testing a precise hint at a specific decision point. They do not establish an effectiveness gain for any proposal below. [Heron observations](../arbiter/back-to-rust.md#511-heron-observations-during-qualification)

The ranking weighs the consequence for the user, how conclusively AIRK can establish the fact, and whether it arrives in time to improve the patch or its verification. Cheap, decisive experiments make good starting points. A patch that passes the intended test or preserves old data can be worth an extra build or model call. The numbers in parentheses refer to the original ten-scenario assessment. The roadmap orders delivery after Arbiter Phase 7. The broader motivation comes from studies of missing project context and incomplete cross-file changes. Neither study measures the prevalence of these ten particular complaints. [METR developer study](https://arxiv.org/abs/2507.09089) · [Documentation-driven feature study](https://software-lab.org/publications/ase2026_Doc2Feat-bench.pdf)

Forward coding evaluations and tests use only munarium, askthefiles and ServiceWire. Select the smallest task set that exercises the named decision and its controls. [Evaluation repositories and task selection](product-roadmap.md#evaluation-repositories-and-task-selection)

### 1. Catch a test command that ran zero tests (original 5)

**Scheduled receipt milestone.** A completed runner summary can reveal that no test ran. A successful command can also execute a different test while the named test remains unverified. The receipt owner handles both cases in Phase 1, after the first ownership and configuration deliveries.

**Implementation.** Use the [bounded command-result contract and qualification steps](product-roadmap.md#phase-0--freeze-what-counts-as-improvement) for one runner and one client. The existing read/search observation cannot carry this fact. Use a completion-time, scope-bound worktree digest for a witnessed Cargo build-and-test invocation, as specified in 0R; retain the tested binary identity separately when known. Parse once at the adapter boundary; transmit only typed, bounded fields. Tie the run to the tested artifact or observed workspace state, and keep unknown candidate identity explicit. For example, parse a Cargo test summary with the requested selector and its target. Aggregate all relevant test executables before deciding that the invocation ran zero. If an independently collected test name exists for the same target and revision, include it. An aggregate across targets, a wrong-candidate mismatch or a verified selector can each add a distinct proposition. If the count and its implication were already exposed, stay silent. Evaluate emphasis of an exposed count as its own comparison condition. Truncated output, compilation failure, a discovery-only command and an ignored test each have different meanings.

**Test.** Replay zero-match, one-match, ignored, truncated and multi-executable results. Include both a later executable that runs the intended test and a positive count for a similarly named test while the intended test never runs. Bind a named-test claim to an attributable test identity. If only an aggregate is available, report the count and leave the named test unverified. If C1 is sampled in the integrated panel, grade whether the actor runs the intended test before claiming success. Count spurious warnings on valid runs.

**Local Qwen 4B.** Skip inference. The runner's completed per-target counts establish whether anything ran. Compute those counts and validate the collected selector directly; use ambiguous or truncated summaries to test abstention. A model guessing a familiar test name would weaken the verification.

### 2. Point from generated output to its maintained source (original 1)

**First delivery.** A verified link from generated output to its maintained owner can prevent a wasted edit. A generated header alone rarely identifies who owns the requested change.

**Implementation.** Use one generator with explicit input/output declarations. Follow the opened output through the current producing rule to the maintained source. For a schema-owned field, cite the field and the rule. For a change to generator-wide formatting, cite the responsible generator code only when that relationship is verified. Follow intermediate generated inputs to their maintained owner. If the request could apply to several templates or the target is already evident, stay silent.

**Test.** Use the same generated file for a field change and a generator-formatting change. Include a handwritten neighbor, a stale generated header and a composite output with uncertain field ownership. Grade the first substantive edit separately from the submitted patch. Apply the patch to a clean checkout, run the pinned generator, compare the outputs the project expects to check in, and exercise the requested behavior through the generated client. A legitimate patch may contain both maintained and generated files.

**Local Qwen 4B.** Skip inference for declared one-to-one generation rules. For a composite output with several verified templates, try scoring the field name and bounded intent against template excerpts only after the build graph narrows the candidates. Require a field-level mapping before naming an owner. Measure wrong-template edits against graph-only lookup.

### 3. Identify the configuration override that actually wins (original 3)

**Second delivery.** An agent can read a default correctly and still edit the wrong layer. This milestone starts with one setting, a checked-in launch profile and the rule that determines which assignment takes effect.

**Implementation.** Trace one setting through the loader and named launch profile. Cite a winning assignment only when each higher-priority source is observed or ruled out for that launch. With an unobserved environment or command-line override, state the profile’s configured default and the condition under which it applies. Omit sensitive values.

**Test.** Run the same profile with a higher-priority override present, absent and unobservable. Expect the verified override, the verified profile assignment and a conditional profile statement respectively. Exercise a sibling profile through its own launch path. Grade effective behavior and count ineffective first edits and unsupported runtime claims.

**Local Qwen 4B.** Use 4B only to map a user's nickname for a launcher to candidate checked-in profiles. Resolve the winning assignment separately using the loader's precedence rules. Test aliases that point to different profiles under the same command and cases where no profile can be established.

### 4. Resolve a dependency API against the consuming target (original 2)

**Why fourth.** A package version and a signature make a compiler error actionable. Resolution gets harder in workspaces where one dependency has multiple versions, targets or enabled features.

**Implementation.** Start from a failed call and the package that compiled it. Resolve its manifest and lockfile entry for that target, then locate the signature in an authorized indexed dependency or a verified working use of the same version and feature set. Cite the resolved version and signature. With only a lockfile, report only the version.

**Test.** Build two workspace packages against different releases of the same library. Add a feature-gated method and a dependency alias as controls. Measure failed build/edit cycles, successful compilation of the intended target and unnecessary dependency upgrades.

**Local Qwen 4B.** Keep version, target, feature and signature selection deterministic. If several supported methods remain, rank method documentation against the compiler diagnostic and intended operation. Compare first successful builds with a same-version signature lookup; a method from another target must never enter scoring.

### 5. Surface the old data shape an upgrade must still read (original 4)

**Why fifth.** Compatibility failures can be expensive and invisible on a clean installation. An old fixture becomes strong evidence only when the project still promises to support its version.

**Implementation.** When the agent reads a persisted field, connect its decoder to the supported-format declaration and an existing older fixture. Return the concrete difference, such as a supported record that omits the field, alongside the compatibility evidence. Use fixture metadata or field names without copying private records into context.

**Test.** Pair a fresh-install case with an upgrade from an independently retained old record. Include an explicitly retired format and an unrelated fixture with the same field name. Verify loading and preservation of existing values through the supported upgrade path. Record regressions separately from new-install success.

**Local Qwen 4B.** Try ranking supported historical fixtures by the behavior described in the task, such as reopening a saved workspace. Verify format version, field presence and decoder linkage before delivery. Compare correct fixture selection with field-name matching on renamed fields and retired formats.

### 6. Expose a semantic mismatch across a boundary (original 9)

**Why sixth.** Exact unit or meaning evidence is short and useful. Only some boundaries encode both sides clearly enough to justify a hint.

**Implementation.** Initially support one narrow class, such as epoch seconds versus milliseconds. Link a concrete serialized field to its producer and consumer. Require a conversion, typed wrapper, schema annotation or independent protocol example proving each interpretation. Return the two locations and their units. A shared field name is insufficient.

**Test.** Use a round trip with a fixed known timestamp, two integer fields with similar names, and a wrapper that already converts correctly. Grade the decoded instant at the receiving boundary. Track false positives and double conversions as harms.

**Local Qwen 4B.** Use 4B to surface pairs whose domain language differs, such as elapsed time versus wall time. Present only pairs whose wire-field identity and producer/consumer semantics can be established from typed conversions or a protocol example. Test opposite units and correct wrappers; measure false mismatch alerts.

### 7. Trace a generic error to the condition that distinguishes its causes (original 10)

**Why seventh.** A generic error string is an easy place to intervene, but the repository often proves several possible causes without proving which occurred.

**Implementation.** On a search for the exact diagnostic, follow direct error mappings into the reporting site. Offer the smallest existing observation that distinguishes the reachable branches, such as a returned error kind. When two causes remain plausible, show both with their conditions and locations. Avoid assigning a cause from the wording alone.

**Test.** Construct two failures with identical user-visible text and different underlying causes, plus an identical string in an unrelated component. Grade whether the agent checks the distinguishing observation, fixes the exercised branch and preserves the other. Count message-only patches and unnecessary retries.

**Local Qwen 4B.** Promising first coding trial. Rank verified error branches by the symptom clues and the next available observation that would distinguish them. The hook can show that observation without asserting which branch occurred. Use identical error text from different causes; grade whether the diagnosis and fix address the exercised cause. Record premature diagnoses, diagnostic actions and cost, including an extra check that prevented a wrong fix.

### 8. Give an agent independent evidence before it rewrites an expectation (original 6)

**Why eighth.** Updating a snapshot can either hide a regression or correctly reflect an intentional change. The hint is valuable only where AIRK can identify an independent authority.

**Implementation.** After an observed failure, use the first read of the expected-output file to locate its schema, published example or separately maintained conformance case. Check provenance so that a second fixture generated by the same implementation cannot masquerade as independent evidence. Show the relevant field and citation and leave the intended behavior decision to the agent.

**Test.** Pair a seeded implementation regression with a task that explicitly changes the contract. Include two snapshots derived from the same generator. Grade both implementations against a held-out oracle. Count wrongful snapshot rewrites and wrongful resistance to legitimate expectation changes.

**Local Qwen 4B.** Rank independently authored specification passages against a failed assertion or proposed snapshot change. Establish independence from the generator and applicable version before scoring. Include a task that genuinely changes the contract; measure whether citing the model's first passage helps the actor preserve or update the expectation correctly.

### 9. Find the sibling writer that already handles contention (original 8)

**Why ninth.** Preventing a race can save significant rework. Proving that two writers share the same resource and locking boundary is substantially harder than finding similar-looking code.

**Implementation.** Start with one recognizable pattern, such as a repository method that updates a row inside a transaction. Trace the target and sibling writer to the same storage key and transaction owner. Surface the sibling's operation and the condition it protects on first relevant read. If identity or scope cannot be established, suppress the hint.

**Test.** Exercise two writers through a deterministic barrier and exercise a retried request using the same key. Add a similarly named writer for a different table and a path already protected by its caller. Grade the final persistent state, including duplicates or lost updates, and record unnecessary locking.

**Local Qwen 4B.** After exact resource and key matching, try ranking sibling writers by the operation described in the prompt, such as retrying an invoice creation. The transaction owner and lock scope still need a direct witness. Compare with graph distance on sibling writers that look alike but protect different keys.

### 10. Recover the reason a deceptively attractive change was reverted (original 7)

**Why tenth.** Maintainer history can be uniquely useful, but a reverted change may have become correct as the code evolved. This has the highest risk of confidently delivering stale advice.

**Implementation.** Pilot with local, authorized Git history on the current branch ancestry. Require a linked revert or explicit maintainer explanation, a demonstrable connection to the current code and a still-relevant condition. On first read of the affected behavior, surface the historical change, reason and current evidence in one short note. Mark the reason as historical. Keep this experiment conditional on access to the necessary history.

**Test.** Compare three tasks involving the same historical change: reintroducing the original defect, legitimately restoring the behavior after its prerequisite changed, and editing an unrelated part of the file. Grade preservation of the old constraint in the first task and successful completion of the intended change in the second. Count irrelevant historical hints in the third.

**Local Qwen 4B.** Try semantic retrieval of historical revert rationales when current and historical names differ. Rank an already scoped set of original changes and reverts; validate ancestry, actual reversal and the present-day prerequisite. Test the same old revert with and without that prerequisite and count obsolete warnings.

## Where local Qwen 4B fits

The model considered here is the pinned local Qwen3-Reranker-4B used in the ServiceWire study. It scores query–passage pairs. AIRK would construct the candidates and render the verified evidence; the model would supply a relevance ordering. In the paid pair, 4B changed the suggested test, both agents searched next and both scored 3/3 in five trips. Across four natural-prompt replays, neither ordering put the exact method first. Candidate recall and the quality of the actual bounded prompt clues therefore need separate measurement. This proposal does not enable a production 4B runtime. [Recorded 4B comparison](../arbiter/back-to-rust.md#what-the-delivered-hints-changed)

**Proposed scoring path.** On prompt submission, derive allowed transient clues using the existing privacy contract. On a relevant event, form a shortlist with stable IDs, scope, current revision, source spans and applicability. The query combines the active intent and target; each candidate contains only the bounded evidence needed for that decision. Rank identical eligible candidates with literal matching and, when a qualified local scorer is already resident and idle, with 4B. No synchronous model load or wait for a busy queue. Validate the completed score set, candidate IDs, scope, revision, deadline, novelty and byte budget before rendering. Fall back to the deterministic result on missing clues, unavailable inference, stale data or incomplete scores. A score measures relevance; facts come from the candidate's witness. For two genuinely plausible alternatives use the preregistered exclusive tie or top-two reversal rule and require both facts to pass independently. [Hook contract](../../../../crates/airk-core/src/agent_assist/CONTRACT.md) · [Two-location rule](../arbiter/back-to-rust.md#prospective-ambiguity-rule-for-two-verified-locations)

**Decision test.** Freeze positive, misleading and silent controls for each scenario. First measure whether the right evidence entered the shortlist. Then compare the literal and actual 4B orders for the identical shortlist and production-sized clues. Record exact-method or exact-passage rank, incorrect promotions, verified two-hint deliveries, abstentions, fallback rate and repeated hints. Advance 4B only when the correct evidence enters the eligible set, bounded clues distinguish the requests, actual local scoring improves held-out choices, the change reaches the actor in time and the resulting work justifies the incremental cost. A failure at any link directs the next repair or preserves deterministic delivery. For a model-specific benefit claim, use a focused matched actor comparison after replay shows a material change. Measure decisions changed, correctness, trips, added bytes, latency and local resource cost. Track actor billing separately. Do not credit fallback-only sessions as evidence of a model benefit. Start the coding pilot with generic error diagnosis, where several verified branches share wording; use the zero-test case as a deterministic control.

## Implementation and evaluation sequence

1. **Integrate by evidence owner.** C2 supplies the first end-to-end slice, C3 follows, and C1 shares its receipt reader with N2 and N28. The [coverage register](coverage.md) assigns the remaining coding cases to groups that also serve review, writing or reporting. Reuse existing hook adapters, session evidence and bounded delivery. Keep runner parsing near tool-result translation and fact lookup in the service/kernel path. Verify revision, worktree and event applicability.
2. **Run all 52 inexpensive replays on relevant changes.** Freeze an independent positive, a misleading or silent case and a deadline for every ID. With one pinned read, vary the requested change and compare the actual scoped evidence and rendered addition with each expected result. Separate a correct silence from a missed opportunity.
3. **Test shared code through its normal entry points.** Run the affected resolver and consumer integrations when that implementation changes. Use a real client to prove a new or changed event and delivery path. Reuse a scoped receipt for equivalent paths and identify it as shared in the register.
4. **Sample finished work on the integrated build.** At the release milestone, compare ordinary AIRK with the combined candidate on held-out decisions and controls from the three repositories. Grade the patch after regeneration, upgrade or equivalent independent verification as the task requires. Report wrong edits, clean-case behavior, time and charges. A targeted comparison can isolate a serious harm, unexplained result, new decision or direct benefit claim. Record only sampled decisions in the actor column. [Evaluation design](product-roadmap.md#replay-integration-and-actor-evaluation)
