# Current agent assignment

These instructions are mandatory for the active assignment. Standing rules remain in [AGENTS.md](../../AGENTS.md). Historical receipts and prior decisions remain in the ledger; this file records the effective campaign scope.

All unlinked filesystem paths below are repository-relative unless absolute or prefixed with `~/`.

**Release milestone, 13 December 2026.** Workbench v2 shipped in AIRK 1.9.0. [Merged PR #85](https://github.com/iokaio/airk/pull/85) · [Publication record](../releases/release-1.9.0.md#publication-2026-12-13) · [Open issues](workbench-v2/known-issues.md)

**13 December 2026 — AIRK 1.9.1 (current assignment).** The owner started the [1.9.1 implementation plan](../roadmap/1.9.1/impl-plan.md) on `fix/1.9.1-fixes` ("Add those changes to the plan and push the fix branch. Then launch the pairs."). It repairs the 1.9 first-run experience before 1.9 is announced.

- **Coordinator.** Claude Code Opus 5.5 coordinates in Orca, integrates and keeps the ledger. It does not write product code.
- **Seats from 17 December 2026 ([decision 164](workbench-v2/decisions.md)).** The owner moved every Claude Code worker seat to Antigravity (`agy`), because the Claude Code allowance is used up and further use draws paid credits. Only the coordinator and its successors stay Claude Code. A Grok seat reviews every candidate diff instead of the coordinator; the coordinator rules on the findings and lands. Claude Code stays an agent under test; ask the owner before any further Claude Code test turn.
- **Pairs.** Until 17 December, lane A was Claude Opus 5.5 with Antigravity (Gemini 4 Neon). Lanes B and C are each Codex GPT 6.2 Sol, in separate seats. GitHub Copilot no longer builds or reviews in 1.9.1 ([decision 143](workbench-v2/decisions.md), 14 December 2026); it stays an agent under test. Each lane has its own worktree and Cargo target. Grok 4.6 only reviews and writes no product code ([decision 140](workbench-v2/decisions.md)). No seat reviews its own code.
- **Billing, data and paid tests.** The Workbench v2 terms below still apply: seat billing, the data each vendor may receive, and the $200 cap on paid model tests. The owner confirms the remaining budget before any paid test batch.
- **Authorized.** Implementation, local signed-off commits on package branches, landing reviewed packages on `fix/1.9.1-fixes`, and pushing that branch to `origin` as a backup. Product decisions and screen approvals stay with the owner as the plan describes.
- **Not authorized.** A pull request, a merge to `main`, publication, deployment or announcement.

**1 December 2026 — Workbench v2 (shipped in 1.9.0).** Bearing closed as a failure ([closure record](../history/campaigns/bearing/FAILURE.md)). The user assigned Workbench v2 on `feat/workbench2` under the [implementation plan](workbench-v2/implementation-plan.md) and set its execution terms. Progress is recorded in the [Workbench ledger](workbench-v2/ledger.md).

- **Coordinator.** Claude Code Opus 5.5 coordinates in Orca, records decisions, writes dispatch briefs, reviews contract and security changes and integrates. It continues coordinating on purchased credits if its included usage runs out.
- **Seats.** Codex GPT 6.2 Sol carries most implementation, on up to four seats, each with its own Cargo target: native reads and contracts; agent host and adapters; trail and records; build and qualification. GitHub Copilot on MAI Code 2 owns the shared TypeScript interface and host delivery. Grok authors the independent role fixtures and expected outcomes and reviews security and contracts. Google Antigravity, on a full subscription the user made available for unrestricted use, owns the feature inventory, Help content, cross-host review and independent artifact inspection. No seat reviews its own code or fixtures. Each seat passes the [subscription and CLI checks](../history/campaigns/bearing/subscription-dispatch.md) before its first packet. Copilot starts only after its configured model is confirmed as MAI Code 2.
- **Paid tests.** $200 in tokens for paid model calls across all of Workbench, including real client probes, live trail sessions, Help edit trials and independent-reader runs. Use Haiku (`claude-haiku-5-5`) first. Use Sonnet (`claude-sonnet-5-5`) only as a second line where a result needs confirmation. Spot tests and checks that AIRK can drive each CLI interface use every agent CLI installed on this machine: on 1 December 2026, Claude Code (`claude`), Codex (`codex`), GitHub Copilot (`copilot`), Grok (`grok`) and Antigravity (`agy`). Claude Code calls follow the Haiku-then-Sonnet rule. The other CLIs run on their subscription allowance, and any metered charge they incur counts against the $200. Record each paid batch's ceiling in the ledger before it runs.
- **Codex spending (user, 2 December 2026).** Codex seat work may continue on purchased credits once its included allowance is used; funds are already allocated for it. Copilot and Grok stay on included usage.
- **Data.** Copilot, Grok and Antigravity may receive this repository's tracked source and the Workbench fixtures. Private inputs, study data and credentials stay outside worker worktrees.
- **Decisions.** The user answered original design items 1–17 on 1 December 2026; the [Workbench decisions](workbench-v2/decisions.md) record them.

Push, PR, merge, publication and deployment of `feat/workbench2` require explicit authorization. The entries below are earlier campaign history.
**29 November 2026 — Bearing plan approved; paid study budget.** The user reviewed and approved the Bearing plan and directed execution to begin under the four-seat split below. The user set **$300 total for paid actor and judge tests across the whole Bearing plan** (API-billed or extra-usage runs, such as Sonnet actor comparisons in the release studies) and enabled paid usage on the Claude Code account for that purpose. Producer and coordination work on all four seats still uses included subscription allowance only; any Claude extra-usage draw observed during seat work counts against the $300 and pauses the Claude worker. Each paid study still freezes its tasks, models, pairs and cost ceiling within the remaining budget before it runs. Push, PR, merge, publication and deployment of `feat/bearing` still need explicit authorization.

**29 November 2026 — third Claude worker and fifth Codex seat.** The user authorized a third Claude worker and one more Codex worker ("Open a third Claude worker then. And one more Codex worker if you can use it"). The fifth Codex seat is the integration-train worker: it prepares merged commits for coordinator review, and the coordinator still decides and commits. Recorded in the [parallel execution guide](../history/campaigns/bearing/parallel-execution.md).

**29 November 2026 — second Claude worker.** The user authorized another Claude worker ("You could open another Claude worker"). It uses Claude seat spend, which may use purchased credits. Codex reviews its code. Recorded in the [parallel execution guide](../history/campaigns/bearing/parallel-execution.md).

**29 November 2026 — second Copilot and Grok seats.** The user authorized a second Copilot and a second Grok worker ("If it will help, open a second Copilot and a second Grok worker"). Both stay on included usage. Recorded in the [parallel execution guide](../history/campaigns/bearing/parallel-execution.md).

**29 November 2026 — fourth Codex seat.** The user authorized another Codex worker ("You can open another Codex seat"). Bearing may run up to four concurrent Codex workers (`bearing-codex` to `bearing-codex4`), each with its own target or no build. Recorded in the [parallel execution guide](../history/campaigns/bearing/parallel-execution.md).

**29 November 2026: further authorizations (user: "You are certainly authorized to do all three when you're ready").** The coordinator may do each of the following when ready:

1. Install Bearing builds on this machine for the installed-client checks (0D, 0E and the installed journey), replacing or upgrading the user's running AIRK service.
2. Push `feat/bearing` to origin and open a pull request. Merging is **not** authorized.
3. Run the paid Sonnet release study and the post-completion Haiku benchmark within the $300 study budget. Each study is frozen and recorded in the ledger before it runs.

**29 November 2026: post-completion Haiku benchmark added.** The user added a benchmark that runs after the Sonnet release study. It asks whether AIRK lets Haiku (`claude-haiku-5-5`) accomplish tasks that would ordinarily require Sonnet. The design is in the [roadmap](../history/campaigns/bearing/product-roadmap.md#post-completion-benchmark-can-airk-let-a-smaller-model-do-the-work). Sonnet and Haiku first run with no AIRK. Tasks where Haiku alone matches Sonnet alone are screened out. On the remaining gap tasks, Haiku with Bearing is compared with Sonnet alone, and fresh Haiku-alone runs serve as a control. No ordinary-AIRK arms are run beyond the existing ones. It is paid from the $300 study budget and is not a release gate.

**29 November 2026 — Bearing decisions accepted; C2 closed with exceptions.** The user accepted all five coordinator recommendations ("Do what you would recommend"):
- New fact switches enter the settings digest normally.
- New fact switches ship off until their row qualifies.
- `change_configuration` is accepted as a closed prompt intent.
- The 0R `command_result` and the I1 capability read are approved.
- 0R scope: Claude Code with Cargo libtest first, invocation-only evidence for C1 and N2, and the proposed bounds.

C2 is marked complete with the exceptions recorded in the [ledger](../history/campaigns/bearing/ledger.md#29-november-2026--c2-complete-with-exceptions-and-recorded-decisions) and the [register](../history/campaigns/bearing/coverage.md#source-ownership-and-reachable-relationships). Work moves on to the receipt milestone and C3 wiring.

**29 November 2026 — Codex spending exception.** The user reset the Codex account and directed that **Codex auto-renews**: Codex seat work may draw on purchased ChatGPT credits and automatic reload once its included allowance is exhausted, within the amounts configured in the user’s ChatGPT settings. This replaces zero incremental spend for the Codex seat only, and its spend is separate from the $300 paid-test budget. **Copilot and Grok must not auto-renew**: they stay on included usage, with paid overage off. The user then extended the same exception to **Claude Code**: the coordinator and the Claude worker may use purchased credits and auto-reload if needed. That spend is also separate from the $300, which still caps paid actor and judge tests.

**29 November 2026 — Bearing four-seat split.** The user replaced the two-seat split described in the two entries below; their branch, gate, repository and publication terms still apply. Claude Code Opus 5.5 coordinates in Orca, reviews the other vendors’ code and integrates. Codex GPT 6.2 Sol (`gpt-6.2-sol`), GitHub Copilot (`claude-sonnet-5.5`) and Grok (`grok-4.7`) are producer seats. A separate Claude Code Opus 5.5 worker also authors seven cases, which Codex reviews. The user weighted capacity 3 for Codex, 2 for Claude and 1 each for Copilot and Grok. Zero incremental spend applies to all four accounts. The [parallel execution guide](../history/campaigns/bearing/parallel-execution.md) owns the roster and the [subscription and CLI guide](../history/campaigns/bearing/subscription-dispatch.md) owns the checks before dispatch. Bearing progress is recorded in the [Bearing ledger](../history/campaigns/bearing/ledger.md); earlier campaigns remain in the one-process ledger. Codex and Claude Code already work in this repository under the earlier entries. On 29 November 2026 the user authorized data transfer to GitHub (Copilot) and xAI (Grok) of this repository’s tracked source and of Bearing packet task material from the three evaluation repositories, and confirmed that paid overage is off on the Copilot and Grok accounts. Private held-out labels and private study material stay outside every worker’s worktree. The remaining per-seat checks in the dispatch guide still run before a seat’s first packet. The user reviews this plan before work starts; no worker has been launched.

**29 November 2026 — Bearing execution on user start or resume.** For Bearing only, Codex GPT 6.2 Sol is the coordinator and Claude Code Opus 5.5 is the delegated implementation, fixture or independent review worker. Use both native subscription harnesses under the verified human with zero incremental spend. The coordinator assigns, dispatches, reviews and integrates work according to the [parallel execution guide](../history/campaigns/bearing/parallel-execution.md) and its [subscription checks](../history/campaigns/bearing/subscription-dispatch.md). This authorizes the scoped model split for Bearing packets when the user starts the plan. Existing data-transfer limits and study funding decisions still apply. Phase 0 planning can proceed on the Arbiter branch. Product implementation requires the accepted Phase 7 review and clean `feat/bearing` handoff. Keep the Windows review and publication boundaries. Other campaigns retain their own instructions.

**29 November 2026 — Bearing (current assignment).** The user declared Arbiter Phase 7 complete (gate D). Handoff per the [charter](../history/campaigns/bearing/charter.md#execution-and-branch-handoff): the accepted Phase 7 work and the Bearing planning baseline are committed on `feat/arbiter-final` at `b4db389cf673255b7b70a43db103b8ea7ec5c83e`, pushed to origin. `feat/bearing` was cut from that exact commit with a clean checkout, and Bearing product work belongs there. Start from the [parallel execution guide](../history/campaigns/bearing/parallel-execution.md); Codex GPT 6.2 Sol coordinates. Push, PR, merge, publication and deployment of `feat/bearing` need explicit authorization. Evaluation repositories: munarium, askthefiles, ServiceWire. Carried from Phase 7 ([results](../history/campaigns/arbiter/back-to-rust.md#512-phase-7-results-29-november-2026)): the old journal store's recent-changes component and the trained Workbench intent class `changes` (retire with the old store); Ibis with the two MCP tools and their token cost; related-code additions that cite configuration lines naming the project; the six Ibis tracing verdict files the judge graded but could not write. The entries below are earlier campaign history.

**29 November 2026 — retained study data.** Never remove the agent-study folders listed in [study-data-retention.md](../history/campaigns/arbiter/study-data-retention.md) when recovering D: space. They are the baseline for the interventions plans.

**28 November 2026 — Gather Context amendment accepted.** The user authorized the [single-Arbiter campaign](../history/campaigns/arbiter/topical-index-research.md#proposed-amendment-for-review-on-28-november-2026) through a Rust port decision. The 20-task replay and budget comparison selected bundled file scoring with protected source expansion. The [completed agent cost comparison](../history/campaigns/arbiter/topical-index-research.md#completed-agent-cost-comparison-and-rust-decision) recommends against porting this candidate. Both arms finished 4/4 tasks correctly. The finalist cost 37.36% more at common prices across the four matched pairs.

**Resume here.** The work stopped on 27 November 2026 for handoff to a new session: [topical-index-handoff.md](../history/campaigns/arbiter/topical-index-handoff.md) gives the state, the loose end, the next actions and how to run things.

**27 November 2026 — Topical index research (active).** The user authorized a prototype of a topical index of files with real-time reads, after the first real-data results of Gather Context. Plan, measures and gates: [topical-index-research.md](../history/campaigns/arbiter/topical-index-research.md). It is evaluation tooling in Python and changes no product code until a gate there is decided by the user.

**27 November 2026 — Gather Context strategy (current direction).** The user
set the strategy for Gather Context after reviewing the prototype and the
first kernel results. It governs Gather Context work from this date:
[Strategy from 27 November 2026](../history/campaigns/arbiter/retrieval-strategy-combined.md#strategy-from-27-november-2026).
In brief: the goal is to reduce what an agent spends on its model. That
comes from fewer round trips, not none. The agent is expected to call
Gather Context several times in a task, and a 30 percent average reduction
with results no less correct would be an outstanding outcome. Elapsed time
is recorded and is not a constraint in the first solution. The means are deterministic
fetching, a map-first reply, stated absences and calls cheap enough to
repeat, with the model only choosing among what was fetched. The working development set is
6 of the existing broad tasks and 14 new narrow tasks, the narrow set
counting four times. Sonnet and Opus act on each task with the tool
available and without it, the result is the percentage lower model cost,
and Claude judges correctness directly. Claude carries out this
work (user direction, 26 November 2026), which is an exception for Gather
Context to the OpenAI-models instruction in the entry below. Work in the
order that section gives, starting with the three faults of the first
kernel baseline. Commits stay on feat/arbiter-final; push, PR, merge to
main, publication and deployment still need their own authorization.
[Decisions 15 and 16](../history/campaigns/arbiter/completion-plan.md#decisions-for-the-user-at-this-review) ·
[Results record](../history/campaigns/simplify/one-process-ledger.md#27-november-2026--last-prototype-measurements-the-merges-the-index-rebuild-and-the-first-kernel-baseline)

| Need | Source |
|---|---|
| Ordered implementation plan and D01–D08 user decisions | [docs/history/campaigns/arbiter/final-plan.md](../history/campaigns/arbiter/final-plan.md) |
| Known issues and historical candidate evidence | [docs/history/campaigns/arbiter/knownissues.md](../history/campaigns/arbiter/knownissues.md) |
| Weight-experiment rationale | [docs/history/campaigns/arbiter/weights-v2-plan.md](../history/campaigns/arbiter/weights-v2-plan.md) |
| Progress ledger | [docs/history/campaigns/simplify/one-process-ledger.md](../history/campaigns/simplify/one-process-ledger.md) |
| Existing split decisions and contracts | [docs/split/split-plan.md](../split/split-plan.md), [docs/split/contracts.md](../split/contracts.md) |
| Standing simplification decisions | [docs/history/campaigns/simplify/simplify-plan.md](../history/campaigns/simplify/simplify-plan.md) |

## Authority and deadline

- Branch: feat/arbiter-final, created from feat/advanced-split. Commit locally. The user authorized pushing
  this branch to origin on 20 November 2026, Denver time. No PR, merge, publication or deployment is authorized.
- **Deadline and gate rule, 22 November 2026 at about 19:00 UTC (user).** The
  user needs results to review together within 12 hours (by about 07:00 UTC on
  23 November): "We're not after perfection. We're after a decision gate and
  data to allow that decision to be made relatively reliably." Decisions:
  - **Corrected by the user shortly after:** "The LG is where we need to get
    to in order to make choices." The 12-hour target is the LG gate report.
    LG stops for the user's choices as plan 12.9 says; the report states
    what the 12.7.1 and 12.7.2 bars indicate, with the evidence limits, as
    input to those choices. L7 waits for them. (The earlier "no stop" and
    "one change set" answers are withdrawn.)
  - Work not needed for a reliable gate moves after the review: L3-10 (c)
    deletions, L5b concurrent runs, the job-table wiring and the gate's
    concurrency test, and the combined multi-index Answer if it is not on the
    gate's path. Each deferral is logged in answer-loop-changes.md.
  - The evaluation's two repositories are munarium (commit `9948345d`) and
    bookbuilder (as `bookbuilder-v2`, commit `238b22a7`). No evaluation
    lifetime indexes airk. Both sources are read-only: indexes are built from
    `git archive` exports inside the evaluation root.
  - munarium gets ten new development scenarios with reference notes, frozen
    before any run; bookbuilder's ten are unchanged; airk's ten are history.
  - Checks that passed on unchanged inputs are not repeated, and no one-turn
    result is measured again.
  - The LG roots are the new series `06-gate-lg`. The plan records the
    change in section 2, "munarium replaces airk".
- **D: allowance doubled, 22 November 2026.** The user doubled the D: growth
  allowance for the Answer-loop campaign: "Allow more disk if needed. Just
  watch available space." The D budget against the original Windows baseline
  1233246265344 bytes rises from 195421011968 to 390842023936 bytes, so the D:
  free-space floor falls from 1037825253376 to 842404241408 bytes. The 100 GiB
  physical floor, per-job reservations, cleanup owners and monitoring of
  actual free space still apply.
  - LG runs with all three arms and is documented. There is no stop at LG;
    the next stop is after L7.
  - After LG: Large is removed with evidence; the remaining Context model is
    called Arbiter; Answer runs with neither model, Focus only, Arbiter only
    or both. Focus for other tools is a later question.
  - By my reading: if the gate shows Large meeting its bar by a wide margin,
    that is reported before anything is deleted; L7 is the baseline and the
    three change sets of the standing rule.
  - Recorded in the plan, section 2 ("after LG") and steps LH and LX.
- **LG finished, 23 November 2026.** Series `06-gate-lg`, report 04
  (04-gate-lg.md). Neither bar
  was met: Large won 0 and lost 1 against Compact; Compact won 1 and lost 1
  against Focus only; no session finished correctly in any arm. Large is
  dropped. Work continues with plan step LH; the next stop is after L7.
- **Earlier agent assignment, since superseded. New agents used Opus at medium reasoning** (user, 23 November 2026,
  about 01:25 UTC: "We're nearing our Fable limit").
- **D: floor lowered to 200 GiB free, 23 November 2026 at about 00:20 UTC.**
  The user wrote: "You can take the D drive down to 200GB free if needed."
  The D: free-space floor for the Answer-loop campaign is now
  214,748,364,800 bytes (read as 200 GiB, the stricter reading), in place of
  842,404,241,408 bytes. It is a limit to stay above, not space to use up:
  per-job reservations, cleanup owners and monitoring of actual free space
  still apply.
- **Earlier evaluation model selection, superseded by the OpenAI direction above.** "The test
  agent is named as Haiku. In spite of the cost, let's make it Sonnet for
  some and Opus for some." The user then confirmed the recommended mix. For
  the fresh series Sonnet (`claude-sonnet-5-5`) is the gate agent on all 20
  scenarios and five paths in every series. Opus (`claude-opus-5-5`) runs
  Search, Parse and Answer with both models at the baseline and the last
  change set. Two Opus judges grade every judged session. All run at medium
  effort. This replaces the Haiku agents and Sonnet judges of 21 November.
  Earlier series keep their own models as history. The harness defaults
  change with the baseline harness and its new prompt freeze. The plan's
  other open decisions, and the word to start, are still the user's.
  [Models table and reasons](../history/campaigns/arbiter/completion-plan.md#agent-and-judge-models)
- The final plan supersedes the old advanced-split execution deadline and
  campaign ordering. Preserve prior ledger entries as historical evidence.
- The user approved separate Linux ELF runtime manifests for scientific and
  product runs, with pinned Linux dependencies and a Linux compatibility
  digest. Preserve the existing Windows manifest and compatibility identities.
## Models and qualification

- On 18 November the user approved an exact 32 GiB Windows Compact host
  process cap. Use a 32 GiB aggregate Job cap so the process can use that
  allowance. Preserve the 24 GiB device budget, original 120-second deadline
  and strict placement. Keep the earlier 16/24 GiB
  attempt evidence under its own identity.
- The approved FP32 Context matrix for Compact and Large is 32, 128, 1024
  and 8192 tokens. Reuse exact independent results for unchanged 128 and
  8192 inputs. Generate independently pinned references for the new 32 and
  1024 inputs. Retain the 17-token evidence under its original identity.
- Run the approved bounded-hybrid experiment with full final graph and CPU
  tensor bounds checked before scoring. Measure actual runtime profiling
  and verify scores against both independent references. Use one loaded
  session for the first four-case profiling pass within the original
  deadline. Collect required cold and warm qualification separately.
- Preserve the selected bundled MiniLM plus independent optional Focus
  (Qwen3-Reranker-0.6B) and Context Compact/Large (Qwen3-1.7B/4B). Terminal
  classes stay unavailable until their own evidence passes. Use suitable
  existing human-reviewed labels; missing labels block only dependent
  acceptance/promotion, while independent work continues.
- The approved qualification target is a new default of 8192 shared input tokens
  and 120 seconds, including all client timeouts, with a measured p95 limit of
  120 seconds. Report actual component and end-to-end latency. Historical
  2048-token/30-second evidence remains historical. The user selected a
  static 1,024-token query/passage pair for Focus on 19 November Denver
  time. Re-export and qualify the 1,024 graph and compiler under fresh
  identities. Use the existing 8,192-token shared budget and 120-second
  deadline. Existing 512-token runs retain their historical artifact identity.
## Recovery and execution

- Automatic agent-config edits require a reviewed safe policy for the entire
  file and recovery path; otherwise provide the complete canonical manual
  entry. No account, ACL or retention-policy workaround.
- Current-version index regeneration is authorized when upgrade cannot preserve
  the current contract. Preserve source files and unrelated user work. DiskANN
  remains the selected disk-backed vector engine. The superseded installed-editor
  repair does not resume.
- Resume from live source, the final plan, ledger and exact receipts. Keep
  contract-first ordering, explicit parallel file ownership, one Cargo
  owner per host/target and primary review before expensive integrated runs. A failing model
  or unavailable host does not stop independent product checks.
## 18 November extension restart checkpoint

- The corrected Large Windows Resource20 completed with one cold load, one
  warmup and twenty unprofiled 8192-token samples. Both comparisons, the
  120-second operation deadlines, original 48 GiB process and Job caps,
  44 GiB device reservation and settlement passed. Retain the evidence under
  `large-fp32-batch-view-resource20-r1/execution.json` at SHA-256
  `8ff0d3ed5152ea533a46ab1dc258b96b536aa7df2948b49400f275aabda8fc7b`.
  [Windows Large Resource20 ledger](../history/campaigns/simplify/one-process-ledger.md#2026-11-18--windows-large-fp32-resource20-passed)

## Scoped ownership exceptions

- User exception approved during implementation: reviewed in-scope tracked-file
  content edits may proceed while preserving each existing owner and ACL exactly.
  This does not authorize writing foreign-owned ignored artifacts, caches or
  private state, or changing ownership/access policy.
- Read the final 17 November restart checkpoint and subsequent entries in
  docs/history/campaigns/simplify/one-process-ledger.md before resuming. The permanent checked
  execution helper is implemented and reviewed as scripts/dev/assert-human-execution.ps1. Dot-source it through the
  verified human shell, call Assert-AirkOutputParent before writes and
  Assert-AirkCreatedOutput before consuming outputs. Enumerate child/cache outputs;
  the guard is a read-only metadata preflight, not atomic confinement.
- The user explicitly authorizes repairing foreign ownership in this repository
  to TYAI\tdotn, SID S-1-5-21-3678370870-3858642417-826968105-1002. The user is
  handling existing owner/access repair through the Windows UI. This supersedes
  the earlier ownership-preservation restriction for that repair only. No
  alternate account, new sandbox account, global permission change or agent-led
  access-policy workaround is authorized. Reobserve affected metadata before
  consuming historical custody; retain the original receipts unchanged.
## Build targets and private state

- Retained training data, checkpoints, calibration/reference inputs and receipts
  under artifacts/ are not disposable Cargo caches. The current Cargo target is
  target/. Never delete all artifacts/ as a build cleanup. Preserve exact
  research outputs and use reviewed build-output cleanup when space requires it.
- Build target for this execution: target/ (human-owned checkout target).
  The user requested Cargo cleanup on 19 November due to low D: space. The
  target was removed after the retained build and diagnostic receipts were
  verified. The next necessary Rust build will recreate it. Keep one Cargo
  owner per target.
- The old persistent target artifacts/v190/p10-target was deleted on
  22 November 2026 on the user's word ("You can delete that old cargo target
  and remove the instruction that says preserve it. A lot has changed since
  then."). Only its cargo-timings reports remain, because dated documents
  cite them. Earlier documents that name it as the persistent target are
  history.
- **C: disk rule, 6 December 2026 (user: "You need to start watching C drive
  space like you do D drive space and preserving space properly").** The Orca
  worktrees and their Cargo targets live on C:. Keep at least 150 GiB
  (161,061,273,600 bytes) free there. The coordinator warns below 250 GiB and
  watches C: continuously while seats are active.
  - Before every Cargo batch, record the free bytes, the outstanding
    reservations and the batch's measured peak.
  - After each landing batch, once its receipts are written, the lander deletes
    `target/debug/incremental`.
  - When a seat's branch has landed, or the seat has retired, delete its
    target. Keep `cargo-timings` and receipts.
  - Delete only after checking that the human SID owns the target and that no
    cargo, rustc or link process uses it.
  - Before this rule, C: fell to 169 GB free. The lander's warm target alone
    held 961 GB, of which 508 GB was `debug/incremental`.
- Mac Neo: SSH host **192.168.68.60**, port 22 (the only current address; the old `.50` and `.61` addresses are retired and must never be used), POSIX sh batches, checkout ~/code/airk;
  connection details in ignored artifacts/v190/neo-connection.local.json.
  Verify the host's logged-in user before any batch. Preserve evidence outside
  its target and clean that target after each batch, including failures.
- Private state includes temp/, .airk/, artifacts/one-process/native-fixtures*/,
  artifacts/editor-qualification/, artifacts/advanced-split/models/weights-v2/,
  artifacts/v190/final-plan/ and any fixture/state/cache/data roots under
  campaign artifacts. Never stage or package private state, credentials,
  indexed source copies or training examples. Verified distributable outputs
  belong in separate fresh package directories.

### Windows Compact memory pressure, 20 November 2026 after 11:02 UTC

### Windows and Ubuntu checkpoint, 20 November 2026 at 11:02 UTC

### Windows calibration and release-path checkpoint, 20 November 2026 at 11:21 UTC

### Windows and Ubuntu checkpoint, 20 November 2026 at 12:12 UTC

The R5 service stopped with 98 complete questions. Question 99 has an Answer and four of its five follow-up probes. Question 100 was never issued. The service, Job and exclusive installation lock closed. No complete 100-question capture exists at Focus 1024. The 40 Compact requests with both independent reference panels had 40 matching winners. They support development comparisons only. The next calibration step is a timed comparison of the last four original questions on the one retained installation. Preserve the frozen 120-second request and 125-second admission requirements.

Large passed at 32, 128 and 1024 tokens. At 1024 the maximum matching error was 0.0001831055 and both reference winners agreed. A two-part CPU run reproduced all eight uninterrupted 1024-token score words. Independent 8192-token reference computation is proceeding under the same per-Job limits. Compact returned all eight expected 8192-token scores at the five pressure tiers. The 6 GiB ballast lost residency during the forward and the other tiers showed unresolved nonlocal memory. No dedicated-only capacity floor is admitted.

### Windows campaign checkpoint, 20 November 2026 at 12:49 UTC

Windows Compact and Large both passed the matching raw limit of 0.007, mass and winner checks at all four development widths. Large at 8192 had matching maximum 0.00038146973. The original seven-option near-tie remains under examination. Independent width controls do not complete model fit, calibration or paired evidence qualification.

Two timing passes on the original last four CAL questions completed eight independently granted Answer windows. The observed tail requires 133.14 seconds beyond the original three-hour capture allowance. The 98 complete original R5 questions remain development evidence only. A prospective three-hour-fifteen-minute fresh capture awaits a decision. Commit ee56afc2 identifies the readers and ledger.

### Extension restart checkpoint, 20 November 2026 at 13:54 UTC

Windows Compact/Large passed 0.007 matching raw at all four widths. Fixed20 model p95s were 1.7721 and 4.793535 seconds. Large native cold+21 finished in 115.850005 seconds, combined custody and native run exceeded the original combined limit at 153.544792. No dedicated-only floor established. Large pressure native image and operand passed but none of its five capacity trials ran. The debug Windows CPU installer built locally; its unsigned artifact was never executed or published.

AWS R5 verified all 27 positive files and 41 eligible source ranges in the original publication. It observed 15800 files through one service cursor before fresh brokerage was required. R5 206021 checked immutable entries remained intact. The separate AWS R2 witness was stopped on request before native census; original owned 11c6d55c5c79a8c9bf129a6bb1b4946590febbafe1bcc8687bbc099be2862bad, zero surviving children. Resume with a fresh witnessed census and pretested whole-guide queries. The 24 ambiguous selectors remain excluded.

### Live resume checkpoint, 20 November 2026 at 15:58 UTC

R7 calibration resumed under the original common clock with plan SHA
`c04be2262a32d8318f9aa222e73ea9bf078ad80d7975d907eebefe486895a2eb`.
The first R7 lifetime closed naturally, and its exact native compiler
replayed all 56 captured inputs for both Context models with zero forwards.
Reobserve the second native lifetime and eventual outer terminal before
opening the full population. The 16:59:12.847 UTC common deadline includes
the original setup debit. Inspect the R4 volume watcher before starting
writers and retain the original cutoffs.

The R7 CPU references need an affinity check that authenticates the new
service image before inference. Historical serial timings put the final
44 dual-reference rows beyond the original cutoff at the observed capture
pace. A concurrent two-role run would need separate memory admission and
disjoint observed core placement. Neither release is ready, and no artifact
was published.

### Isolated Windows phase 11 completed, 20 November 2026 at 19:31 UTC

The same-image 8-question timing replay closed naturally with all 56 ordered
native calls matching. The 787.790-second worker was 398.896 seconds faster
than the original. Fresh setup through closure took 837.948 seconds. Treat
this as sufficient timing evidence and proceed to the next full Windows
capture. Use the newest timing retirement linked in the ledger as physical
handoff evidence alongside the original R3 restart anchor. Bind a distinct
full-capture launcher and volume monitoring for the complete original
10,800-second common budget, and reserve Windows against competing heavy
work. Review completion after all four final questions and fixture shutdown.
R7 remains at 96 closed rows. The timing run has settled and no full
successor is running.

### Full Windows R8 capture completed, 20 November 2026 at 23:08 UTC

### Evaluation direction, 21 November 2026 (America/Denver)

The user redirected the work after the first measured results. I had reported
results from public question sets (a 100-row calibration panel and 76 TechQA
cases) as if they answered the product question. They do not, and the user
dropped that approach. The purpose, in the user's words, is to learn whether
"the 'answer' tool improve[d] substantially the results for an AI agent
tasked with a common set of ten software development instructions that one
might encounter including architectural, writing, documentation, testing,
and coding."

- **Do not start step E1 or later until the user explicitly says to start.**
  The user read the plan, corrected it and approved its main readings on
  21 November (reading 4, then readings 1, 3, 5, 8 and 9). That approval was
  not the word to start: the primary agent took it as one, the user stopped
  it before any agent ran, and said "do not execute on the plan yet". No
  service, index, scenario, harness or test exists. The other readings of
  section 9 stand as written unless the user corrects them.
- The user then passed on an outside review and the plan adopted its four
  points: the benchmark's own files are excluded from the airk index, with a
  leak probe; a turn count ends at a correct finish (evidence and brief both
  right), with the headroom reported at the baseline; every report shows
  what each model adds over the stage below it; and shared search fusion is
  held back from the first change set.
- Two new indexes are built from the branch as it builds today, for
  `D:\code\github\airk` and `D:\code\github\bookbuilder`. The user's
  running service is not used, and nothing is written into either
  repository.
- The agent judges with the plan's two rubrics. First priority: fewer turns
  for an AI agent to get the context for the task. Lower priority: useful
  detail for a person.
- Weights are adjusted after each test, from what the scenarios show, as
  comprehensive change sets: the set of changes most likely to improve
  results, built together and then iterated. Do not alter one thing at a
  time; the user said time is short. Do not present results from public
  question sets or calibration panels as evidence about product value.
- "Weights" and "adjustments" cover every adjustable value, including how
  Answer gathers evidence. The user confirmed this reading.
- Every series of changes and tests gets a report in
  `docs/history/campaigns/arbiter/answer-evaluation/`, with the fixed sections its README
  lists, including what was good and what was bad. A step is not done until
  its report is committed. Reports are written for a reader who was not
  there, and quote none of the bookbuilder repository's source.

State when the plan was rewritten. Resume from the ledger entries of
21 November and not from this summary.

- Retired as acceptance evidence: everything measured on the calibration
  panel and on TechQA. The stage-arm tools and the slot diagnosis remain in
  the repository as tools.
- Linux: the campaign distribution is `Ubuntu` with user `tyler`; never run a
  bare `wsl` command. Platform work waits for step E9 of the Arbiter plan.
- Open user decisions: readings 2, 6, 7, 10, 11, 12 and 13 of the Arbiter
  plan's section 9 are followed as written and are the user's to correct.
  Still open from before and not urgent: the Linux guest and VHD caps, the
  Linux `install.sh` per-user pointer, and a release tag for catalog rows.
