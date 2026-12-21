# Current agent assignment

**AIRK 1.10.0 · Trim · `feat/1.10-trim` · 19 December 2026**

**The CLI and evidence phase (T06 to T11) is active on Windows.** The Foundation phase (T02 to T05) passed and is pushed. Its private installer, 1.9.201, is being built and validated on the development machine. Follow the newest sections of the [ledger](trim/ledger.md) for assignments and the [phase record](trim/phase-trial.md) for progress. From T06 an Opus writer and a Sol reviewer form each pair. [Decision 181](workbench-v2/decisions.md#decision-181--code-the-whole-phase-first-then-one-pair-tests-and-repairs-it) sets how a phase runs, and [Decision 183](workbench-v2/decisions.md#decision-183--the-owner-tests-only-the-final-installer) reserves the owner's hands-on check for the final installer. Reuse the existing Trim Run. Proceed within the recorded cost, machine, data and publication limits.

[Decision 175](workbench-v2/decisions.md) suspended 1.9.x after the signed 1.9.15 owner delivery. Never resume the old coordinator chain for Trim. Follow the [standing rules](../../AGENTS.md) and the owner's latest instructions for this branch.

Apply the [accepted accelerated plan](trim/faster-delivery-proposal.md). Use two pairs by default and a third for independent work in the active increment only when capacity is verified and fewer than two completed handoffs await integration. Schedule four private installers at T05, T11, T14 and T16. Follow the [test and repair checkpoints](../trim-plan.md#test-and-repair-checkpoints). Use focused checks on changed behavior, batch validation at the reviewed source milestone and run broader regressions at T05, T11, T14 and T16. Reserve full qualification for T17 and the required release gates. Reuse unchanged evidence across corrections.

## Where to start

| Need | Read |
| --- | --- |
| Product requirements and proposed experience | [The plan](../drastically-simplify.md), its [specifications](../drastically-simplify.md#detailed-specifications) and [mock gallery](../drastically-simplify/README.md) |
| Implementation sequence, ownership and acceptance | [Trim implementation plan](../trim-plan.md), starting with [Start or resume](../trim-plan.md#start-or-resume) |
| Progress, contracts and evidence | Use the [Trim ledger](trim/ledger.md) for Trim entries and [decision record](workbench-v2/decisions.md) for contract decisions. Check the current package and live checkout before acting. |

Keep the reviewed plan, linked specifications, mocks and generator together. They may include uncommitted files. Verify the exact inputs before creating a worktree or handing off work. The branch name or HEAD alone cannot identify the reviewed design.

## Authority and costs

- Push `feat/1.10-trim` to origin after each landed milestone, so that a hardware failure loses nothing that has landed (Decision 189, 20 December). A pushed commit is a backup and not a passed phase. A PR, merge, tag, deployment, publication or announcement each needs separate authorization.
- **No new spending is required for planning.** Earlier test budgets, purchased-credit permissions and vendor data grants do not carry over. For authorized execution, check [subscription and launcher status](../history/campaigns/bearing/subscription-dispatch.md#check-once-per-launch-environment), allowed data and coverage before using a seat. Use included capacity within that authority. Before using purchased credits, making a metered call or incurring another charge, check for a current Trim approval covering that cost. If none exists, explain the purpose and expected cost and obtain approval. Record the ceiling and actual usage in the ledger. Continue independent work within scope.
- Keep credentials, private study material, indexed sources, live state and transcripts out of worker checkouts and packets. Confirm what each provider may receive before sharing. Forward evaluation uses only munarium, askthefiles and ServiceWire. Payments and Work are synthetic regression cases.

## When the owner assigns execution

1. Record the authorized increment, machines, data, spending, build and Git scope. Follow the [coordinator procedure](../trim-plan.md#run-a-package). Use one coordinator in Orca with [`peer:successor` for handoff](../trim-plan.md#transfer-the-coordinator-role). By the owner's 19 December instruction, generation 4 runs Claude Code `claude-opus-5-5` with high effort after the committed handoff. Keep the existing Run, handoff thresholds and pair assignments. A successor inherits only the remaining authorized work.
2. On resume, reconcile the current package and pending reviews first. Use the [parallel assignments](../trim-plan.md#parallel-assignments) for T02 onward. Pair each fresh Codex GPT 6.2 Sol lead with a fresh independent reviewer. Grok and Google Antigravity each cover half the assignments. The lead owns edits and corrections. The reviewer checks the frozen change and fixtures read-only. The coordinator verifies the combined result and integrates within authority.
3. Keep development coordination outside the product. The [release scope](../drastically-simplify.md#release-scope) retires model-based retrieval and agent launching. The [AIRK skills](../drastically-simplify/skills.md) must work with one agent. Reuse the 1.9.15 installer replacement path. Rebuild every index from approved sources. Drop 1.9.x data migration, legacy PDF reads and backward compatibility checks.
4. Begin private installers at **1.9.201**. Each new candidate, including a correction, consumes the next number. Retesting identical bytes keeps the number. Reserve **1.10.0** for the separately authorized public release.
5. Require a self-contained offline VSIX, an independent standalone installer and a zero-install portable ZIP for every supported OS and architecture. Verify all [required packages](../drastically-simplify/installation-and-migration.md#required-packages) and [upgrade scenarios](../drastically-simplify/acceptance-criteria.md#distribution-and-upgrade-checks) at T17. Any missing or unverified combination blocks release.

## Build targets and private state

This workstation is dedicated to Trim. No installed AIRK copy or installed state here needs preservation. Leave retired services stopped. Use isolated state for tests. Keep installer replacement separate from data deletion and protect source folders, research inputs and unrelated files.

Apply [disk and fixture protections](../../AGENTS.md#disk-space-and-fixture-retention) on each volume. These limits apply when work is authorized. They grant no host access or cleanup exception.

- On `C:\`, monitor available space continuously while workers are active. Warn below 250 GiB and keep at least 150 GiB free. Before each Cargo batch record free bytes, reservations and measured peak. Keep one owner per target. Before cleanup, retain timings and receipts, verify the exact target and human SID and confirm no Cargo, compiler or linker process uses it. For coordinator-owned Windows validation on the shared landing target, pass `--incremental off` to the development check and set `CARGO_INCREMENTAL=0` for direct Cargo and Nextest commands. Verify the incremental directory is absent or empty after each landing batch and before assigning the target again. Use guarded cleanup only if incremental output is present. Remove a worker's target after its branch lands or the worker retires.
- For an authorized Mac Neo batch use POSIX `sh`, the existing checkout at `~/code/airk` and only the current SSH host `192.168.68.60` on port 22. Verify the logged-in human separately, retain evidence outside the target and clean the target after every batch, including failures.
- Preserve the [protected study data](../history/campaigns/arbiter/study-data-retention.md), research inputs, checkpoints, receipts and rollback originals. Never clear `artifacts/` as a build cache. Keep private fixture and state roots out of packages and source control. Earlier ownership exceptions are inactive.

## Prior campaigns

[Earlier assignments through 1.9.15](../history/campaigns/agent-assignments-through-1.9.15.md) preserve the historical authorizations, checkpoints and [build locations](../history/campaigns/agent-assignments-through-1.9.15.md#build-targets-and-private-state). Consult them only to investigate a specific predecessor. The [1.9 repair plan](../roadmap/1.9.1/impl-plan.md) is suspended. The [Workbench v2 plan](workbench-v2/implementation-plan.md) and its [revised design](workbench-v2/design-recommendations-v2.md) describe the shipped predecessor, including its user-triggered agent turns. The [Bearing closure](../history/campaigns/bearing/FAILURE.md) remains on record.
