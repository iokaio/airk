# Language Targeted Peer Pairing for Complex Development Tasks

*A retrospective on the campaign to drastically simplify AIRK, December 2026*

## Summary

AIRK is a local Artifact Indexing and Retrieval Kernel written mainly in Rust, with TypeScript and Python around it. Version 1.10 had one goal: make the product drastically smaller. It removed local model inference, vector search, the agent connections and the large compatibility layer from earlier releases, while keeping indexing and retrieval correct on Windows, Linux and macOS.

The work ran as a campaign of about seventeen work packages over roughly four days. It was carried out by AI agents in pairs, under one AI coordinator and one human owner. Three choices shaped it:

1. **Heavy testing was suspended until all the code was written.** Each slice had to compile and pass a strict lint gate, and its writer ran only the tests for what it changed. Every other test was owed to one final round.
2. **Every slice was written by one agent and reviewed by a different agent from another model family.** The reviewer read the change independently and could refuse it.
3. **Both writer and reviewer loaded a Rust-specific engineering skill** that told them how to reason about contracts, preserved behavior and evidence in Rust code.

Compared with the main branch, the campaign branch removed about 456,000 lines and added about 253,000 lines under `crates/`, the Rust source tree. The branch line counts include some earlier work on it; most of the removal belongs to this campaign. The Linux and macOS code paths were not compiled at all until the final round. When the final round ran the whole suite on all three platforms for the first time, the results were:

| Platform | Tests run | Passed | Failed |
| --- | ---: | ---: | ---: |
| Windows | 5,710 | 5,708 | 2 |
| Linux (WSL) | 5,350 | 5,342 | 8 |
| macOS | 5,342 | 5,336 | 6 |

Linux needed one line of platform gating to compile. In total the final round recorded 47 repair rows. About eight were real product defects, about 28 were tests, fixtures or scripts that had not kept up with the product, and the rest were environment issues, withdrawn rows, load-only intermittent failures or notes. All of the repairs went through ten reviewed and gated landings.

This paper describes the method, shows the instruments it used, and speculates on why the combination worked. The evidence supports the claim that the combination produced a good result. It does not isolate how much each part contributed; the last sections say what would.

## The problem

A drastic simplification is harder than it looks. Removing a subsystem changes the answers other parts of the system give: a refusal code, a capacity limit, a retry, the order in which a recovery happens. The risk sits in the boundaries between components, and in behavior that tests describe only implicitly.

The campaign also had practical limits:

- **One shared workstation** for Windows builds and tests, one WSL distribution for Linux, and one small Mac reachable over SSH. A full Windows gate took about 25 to 35 minutes. The full Linux suite took about two and a half hours.
- **Token budgets.** Halfway through, the owner moved all writers and reviewers off the most expensive model because of cost.
- **A single human owner** who wanted to test only the final installer, by hand, on a separate laptop.

Running the complete test suite on every slice would have serialized the whole campaign behind the shared machine. The owner chose a different trade.

## The method

### 1. Defer heavy testing, keep a strict compile gate

The owner's instruction was short: "Find ways to compress delivery by eliminating heavy testing with a final round of heavy testing at the end." The coordinator recorded it as a decision, with the risk stated up front:

```text
Decision 187 · One heavy test round, after all the code

- Until T16 lands. No phase has a test-and-repair round, and no intermediate
  installer is built. Every slice still passes the compile gate and an
  independent source review before it lands. Writers write the tests with
  their code, and build them without running them.
- Final round. After T16, all owed tests run on one integrated head, on
  Windows, Linux and the Mac at the same time. Failures form one list,
  which pairs repair by area.
- Nothing is waived. Every test a slice owes stays in its receipt until
  the final round runs it.
- Risk. Faults in the shared read path, in Linux and macOS code, and in
  packaging appear later, and more of them appear at once.
```

A day later the owner allowed one relaxation, recorded as the next decision: a writer may run the tests its slice added or changed, and the existing tests of the functions it changed, selected by name. No writer ran a whole crate suite, an installed journey or a platform campaign.

Every slice still had to pass a compile gate before it landed. The gate built everything and ran nothing:

```text
cargo fmt --all --check
cargo clippy --workspace --all-targets --no-default-features \
    --features airk-cli/test-i4-fixture -- -D warnings
cargo test --no-run (same features)          # builds every test binary
model-free airk/airksvc debug pair, i4_console example
generated-contract drift checks for touched outputs
check-repo, check-self-spawn, boundary check, archive check, git diff --check
```

Strict Clippy over all targets means every test, example and benchmark has to type-check and pass lints. In Rust that catches a large share of mistakes, including stale call sites after a removal, before any test runs.

### 2. Pair a writer with an independent reviewer from another model family

Each slice had exactly one writer and one reviewer. The writer was the only agent allowed to edit that slice's files. The reviewer worked read-only, in its own checkout of the frozen candidate, and produced one list of findings graded as blocker, should fix, or note. A slice landed only after the reviewer accepted it.

The pairing changed during the campaign. It started with Claude Opus writing and Codex Sol reviewing. When costs rose, the owner moved every pair to Codex Sol writing and Google Antigravity (Gemini) reviewing, with Grok as the reviewer when Antigravity ran out of capacity. Keeping writer and reviewer in different model families was deliberate: two models trained differently are less likely to share a blind spot.

A typical review brief from the final round shows what the reviewer was asked to do:

```text
Re-check: the writer made correction round 1 for your review of rp-native
and rebased everything onto h3 merged with h1, adding the row 35 quota fix.
Load rust-power (references/review.md). Review `git diff 742a4d9a4 739e70cf8`
against your earlier findings:
- the h1 conflict is gone with h1's version of the two tests kept and
  nothing duplicated;
- row 22's retry deadline leaves room for at least one full retry without
  lengthening any product deadline;
- row 19 compares roots with matches_live on Unix;
- the refusal_code cfg compiles on Windows, Linux and macOS.
Review row 35 in full as product code: the plain writer charges the prepared
batch estimate to the quota grant before applying, a refusal is typed quota
pressure and preserves the selected publication, no deadline is lengthened
and no retry added, the regression tests fail on the old code, and the
CONTRACT.md text matches.
Write rp-native-review-2.md (accept or not, with any remaining finding).
```

A coordinator agent dispatched the pairs, decided routine technical questions, merged accepted work, ran the gates and kept a ledger. It ran in fresh sessions handed over at fixed limits, 40 turns or three context compactions, so no single context grew stale. By the end of the final round it was on its twenty-first generation. Each handover froze the instructions, the state and the next action, and the new coordinator had to confirm them before taking over.

### 3. Give both seats a language-targeted skill

Writers and reviewers loaded a skill written for Rust work, called rust-power. A skill here is a short instruction document the agent loads before it starts. It is not a linter or a library. This one tells the agent how to think about a Rust change before, during and after editing. Its opening sets the stance:

```markdown
# Rust power

Start with what a caller can observe. Find the smallest case where a
plausible implementation would give the wrong answer. Follow that case
through the code and verify the result at the boundary that matters.
```

It sorts each change into a risk tier, and the tier sets the minimum work:

```markdown
| Tier | Trigger | Minimum work |
| --- | --- | --- |
| 1 Routine | Local logic or refactor with stable external guarantees | Inspect callers, identify a preserved behavior, target tests and add regression coverage for defects. |
| 2 Significant | Changed behavior or errors across a boundary, parsing, public API, serialization, lock order, evidence interpretation or binding resource limit | Write the map below, cover change and preservation, challenge one plausible defect, check affected budgets and seek independent review. |
| 3 Critical | Authorization, deletion, migration, recovery, unsafe obligations, FFI | Extend Tier 2 across components and failure paths. Require independent review. Record remaining exposure. |
```

For Tier 2 and above, the writer records each consequential promise as one row before editing:

```markdown
| Promise and source | Enforcement → affected consumer → visible outcome | Counterexample and expected result | Preserved case and check |
| --- | --- | --- | --- |
| Lookup requires complete evidence for uniqueness | Resolver → adapter → report | One visible writer after truncation yields indeterminate | One complete writer still yields unique. Assert both at the report boundary. |
```

Its preservation guide makes the writer name the nearest behavior that must survive a fix:

```markdown
Before a fix, choose one behavior that should change and the closest
behavior that must survive. Identify shared branches, validation order and
state touched by both. For a correction, rerun the original failing case,
a preserved success and affected earlier fixes.
```

Its review guide makes the reviewer form expectations before reading the writer's explanation, and fixes the shape of a finding:

```markdown
Before reading the writer's explanation where possible, derive the
observable guarantee, one case likely to defeat a naive implementation and
a behavior that must survive.

For each finding give severity, file and symbol, triggering input or
sequence, expected and observed behavior, source of the expectation and a
minimal acceptance check. Label reasoned predictions separately from
reproduced outcomes.
```

The skill is "language targeted" in that it encodes failure modes that matter in Rust systems code: exhaustive matches broken by a removed variant, lock order, cancellation in async code, persistence across restarts, unsafe obligations, and resource limits that must be checked before the effect they govern. A general review checklist would not ask, for a removed enum variant, which downstream crates still compile.

### 4. One final round, repaired by area

When the last code slice landed, the final round ran in four stages:

1. **Full source run** on Windows, Linux and macOS at the same time, plus harnesses for every test the slices had owed.
2. **Repair list.** Each failure was rerun alone. Failures that also failed alone became repair rows with an owning area; failures that passed alone were logged as intermittent and not fixed.
3. **Installer, packages and installed journeys**, including upgrades from earlier versions and agent skill tests.
4. **Qualification** of one frozen candidate before the owner's hand test.

Repair rows were grouped by area and given to writers, each reviewed by a different agent before landing. A repair row recorded the evidence, not a guess:

```text
35. Storage quota: a succeeded index of 9,868,283 bytes beside a
    1,242,107-byte root limit (Windows script evidence). The reserve path
    already enforced the configured limits, but the plain writer guarded
    only physical volume growth. Assigned to rp-native as a separate commit.
```

Accepted repairs were merged onto the head one at a time, or two together when their files did not overlap, and each merge went through the full gate. The gate ran about 4,640 library tests and about 1,100 live service tests, plus every script check, on the exact commit to be landed. Any gate failure was rerun alone before it was judged.

## What happened

### Defects the final round found

The full first run surfaced few failures for the amount of change. The roughly eight product defects were concentrated where the decision had predicted: shared read paths, cross-platform code and old scripts.

- **Receipt binding (S-ARCHIVE).** A newer setup preparation admitted an unrelated failure receipt because the check compared name, digest and operation ID but did not bind the receipt to the active operation.
- **Agent-read admission (C-SPELL).** After an exclusion was saved again with different letter case, protected agent reads refused folders the stored policy still allowed.
- **Overlap refusal (C-JUNCTION).** After a source's placement changed, Apply reported an unknown outcome instead of the documented overlap refusal.
- **Member loss (STALE512).** A read that lost one worker held its lease until the frame deadline instead of answering from the healthy members with partial coverage.
- **Storage quota.** The plain index writer did not charge its growth to the configured quota. This was a defect inherited from the previous release, found through an old script.
- **Foreign settings on macOS.** The first read for an unregistered binding retried a permanently refused settlement for 60 seconds.

The rest were tests and scripts that described the old product: a fixture still serving four agent tools when the product offered six, a container manifest missing new files, a script submitting a retired vector setting, a Help check rejecting the new wording.

### Reviews stopped bad work before the gate

In the final round alone, reviewers refused the first version of seven work items:

| Item | First review | Outcome |
| --- | --- | --- |
| Owner-tree witnesses | 2 blockers | Accepted after one correction round |
| Watcher witnesses | 2 blockers, 1 should fix | Accepted after one round |
| Measurement witnesses | 2 blockers, 2 should fix | Accepted after one round |
| T07 witnesses | 5 blockers | Accepted after correction and a product fix |
| Native repairs | 1 blocker, 3 should fix | Accepted with no findings after one round |
| UI repairs | 1 blocker, 1 should fix | Accepted with no findings after one round |
| macOS repairs | 1 blocker | Accepted after one round |

None of the refused versions reached a gate. Several reviews did more than refuse. The macOS review traced a test failure to a registry retry loop, which turned a test change into a product fix. The T07 review led to the member-loss defect being found and fixed in product code. The Linux review checked whether two fixture changes were hiding real ordering bugs in the product, and showed with evidence that they were not:

```text
Verdict: accept, 0 blockers, 0 should fix, 2 notes. Neither row 42 nor
row 44 hides a product ordering defect: row 42 wires the missing-source
reporter as the service runtime does rather than synthesizing it from a
stale watch snapshot; row 44 waits on the removal marker because the purge
turn must delete files before releasing the cleanup guard.
```

### Fixes kept to the rules the skill asked for

Across the repairs, the same properties appear again and again in reviews and receipts: no deadline lengthened, no retry or sleep added, no assertion weakened, regression tests that fail on the old code, platform code gated so the other platforms still compile and behave the same, and CONTRACT.md text that matches the code. A review of the member-loss fix records it this way:

```text
Deadlines and retries: no deadline lengthened; no retry added. The failed
exchange returns an error, the connection is cleared and the loop exits.
Exact-reap and custody fences: the detached task keeps its custody guard
until the worker is confirmed reaped. All three new unit tests and the live
scenario fail on the code before the fix.
```

### Gates and intermittent failures

Every merge ran the full gate. Most gate failures were load-only: Windows running out of local ports under the live suite (os error 10048), or timing pressure. Each one was rerun alone, passed, and was logged as an intermittent row rather than fixed or retried until green. Five such rows were open at the end of the source stages.

## Why it worked: an interpretation

The following is interpretation, not measurement. The campaign had no control group.

**Deferred testing was safe because something else carried the risk.** Skipping per-slice suites removes a feedback loop. Three things replaced most of it. The compile gate, with strict lints over all targets, caught structural breakage. The reviewer read every change against its contract before it landed. And the skill made the writer state, before editing, which promises the change touched and which neighboring behavior must survive. Together these moved much of the defect-finding from test execution to reasoning about the code, which is cheap to run in parallel. The tests then confirmed the reasoning rather than discovering everything for the first time.

**Rust made the compile gate unusually strong.** A removal in Rust leaves a trail the compiler follows: unmatched enum variants, dangling imports, type mismatches at every caller. Strict Clippy over all targets extends that into test code. In a dynamically typed language, deferring tests would expose far more breakage at the end. The low cross-platform failure count, with one line of platform gating needed on Linux, suggests the type system caught most of what would otherwise have waited.

**Different model families disagreed usefully.** A writer and reviewer from the same model can share a misreading. The reviews that found causes the writer had not, such as the retry loop on macOS and the member-loss defect, are the kind a second, differently trained reader is good at.

**The skill aligned two independent agents on what matters.** Because writer and reviewer loaded the same language-targeted guidance, the review was not open-ended. Both expected a contract map, a preserved case and a failing-on-old-code test, and both treated a lengthened deadline or a removed assertion as suspicious. That shared vocabulary made reviews shorter and findings more specific.

**Rules about evidence kept the final round honest.** Failures were rerun alone before they were judged, intermittent failures were logged rather than hidden, and no acceptance criterion was relaxed to get a pass. That kept the repair list small and trustworthy, so the repair round could finish.

## Limits and costs

- **No baseline.** Every slice used pairs and the skill, so their individual effects cannot be separated from each other, from the detailed contract files, from the compile gate, from small slices or from capable models.
- **Defects arrived together.** As the decision predicted, faults in shared paths and cross-platform code appeared at once. Some repairs conflicted in test files and had to be moved onto new heads several times.
- **Some defects were old.** The quota defect predates the campaign and surfaced only through a script. Deferred testing does not find what no test asks about.
- **Intermittent failures remain.** Load-only failures under the full live suite were logged, not fixed.
- **Coordination overhead.** A coordinator that hands over every 40 turns spends real effort on handovers, ledgers and merges. The method trades compute for discipline, and the discipline has to be written down.
- **Not yet proven installed.** At the time of writing, the installer stage, the upgrade journeys and the agent skill tests had not run. Installed behavior is the most user-visible evidence, and it is still to come.
- **Infrastructure gaps.** Tests that need a removable drive or a file-system monitor could not run on the workstation and remain unverified.

## How to measure it next time

To turn the interpretation into evidence:

1. **Tag every finding by what caught it**: the writer's own map, the pair review, a specific skill checklist item, the compile gate, the full gate or the final round. The tally shows where defects are actually stopped.
2. **Run a controlled comparison** on a small slice: once with a single writer and no skill, once paired with the skill, and compare review findings, gate failures and final-round failures.
3. **Record review cost** in tokens and wall time per slice, so the cost of pairing can be weighed against the defects it stops.
4. **Track the escape rate**: defects first found in the final round, the installed journeys or the owner's hand test, per slice.

## Recommendations

For a large removal or rewrite in a strongly typed language, this combination is worth using:

- **Defer whole-suite runs, never the compile gate.** Build every test, lint every target, and let writers run only the tests of what they changed. Write down which tests each slice owes, and run them all in one final round.
- **Pair across model families.** One writer per slice, one read-only reviewer from a different model, and no landing without acceptance.
- **Give both seats the same language-targeted skill.** Make the writer state promises and preserved cases before editing, and make the reviewer derive expectations before reading the explanation.
- **Rerun every failure alone before judging it.** Fix what fails alone; log what passes alone; never relax an assertion to get a pass.
- **Keep one coordinator, refresh its context on a schedule, and keep the ledger as the memory.**

The method does not replace testing. It moves most defect-finding earlier, into the reading and writing of the code, and saves the expensive test runs for confirming the result.