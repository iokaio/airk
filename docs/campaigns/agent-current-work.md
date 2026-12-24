# Current agent assignment

**AIRK 1.10.2 · Trim · release from `main` · 24 December 2026**

**AIRK 1.10.1 is published** on GitHub, on https://airk.ioka.io/ and on the VS Code Marketplace, from main dd745b0b5. **AIRK 1.10.2** follows from `fix/1.10.2-ui-tweaks`; [GitHub Releases](https://github.com/iokaio/airk/releases) shows whether it is out. The newest section of the [ledger](trim/ledger.md) holds the evidence and the work left for after 1.10. Reuse the existing Trim Run.

The owner's authority for the release pull request, merge, tag and publication covers 1.10.2 and nothing later. What remains after it is the cleanup of our own test copies, and then the Trim campaign is closed. `feat/1.10-trim` and `fix/1.10.1-fix` are closed, and `fix/1.10.2-ui-tweaks` closes when its pull request merges: do not commit to them, push them or branch from them. Later work starts on a new branch from the updated `origin/main`, under the [authority rules](../../AGENTS.md#authority), and each PR and merge needs a new yes from the owner. Never start `extension-release.yml` again with `publish=true` for a published version: it would open a pull request for the next version.

A later release follows [Before a release PR](../../CONTRIBUTING.md#before-a-release-pr) on its exact final commit, then the [release procedure](../development/release-workflow.md). Earlier decisions stay in force: [Decision 175](workbench-v2/decisions.md) ended 1.9.x, and its coordinator chain is never resumed. The [implementation plan](../trim-plan.md) and the [accelerated plan](trim/faster-delivery-proposal.md) describe how the finished packages were built.

## Where to start

| Need | Read |
| --- | --- |
| Product requirements and proposed experience | [The plan](../drastically-simplify.md), its [specifications](../drastically-simplify.md#detailed-specifications) and [mock gallery](../drastically-simplify/README.md) |
| Implementation sequence, ownership and acceptance | [Trim implementation plan](../trim-plan.md), starting with [Start or resume](../trim-plan.md#start-or-resume) |
| Progress, contracts and evidence | Use the [Trim ledger](trim/ledger.md) for Trim entries and [decision record](workbench-v2/decisions.md) for contract decisions. Check the current package and live checkout before acting. |

Keep the reviewed plan, linked specifications, mocks and generator together. They may include uncommitted files. Verify the exact inputs before creating a worktree or handing off work. The branch name or HEAD alone cannot identify the reviewed design.

## Authority and costs

- Decision 189 (20 December), which had each landed milestone pushed to `feat/1.10-trim` as a backup, ended with the release. A new assignment names its own branch and push scope. Any PR, merge, tag, deployment, publication or announcement needs separate authorization.
- **No new spending is required for planning.** Earlier test budgets, purchased-credit permissions and vendor data grants do not carry over. For authorized execution, check [subscription and launcher status](../history/campaigns/bearing/subscription-dispatch.md#check-once-per-launch-environment), allowed data and coverage before using a seat. Use included capacity within that authority. Before using purchased credits, making a metered call or incurring another charge, check for a current Trim approval covering that cost. If none exists, explain the purpose and expected cost and obtain approval. Record the ceiling and actual usage in the ledger. Continue independent work within scope.
- Keep credentials, private study material, indexed sources, live state and transcripts out of worker checkouts and packets. Confirm what each provider may receive before sharing. Forward evaluation uses only munarium, askthefiles and ServiceWire. Payments and Work are synthetic regression cases.

## How the work runs

1. One coordinator works in Orca, with [`peer:successor` for handoff](../trim-plan.md#transfer-the-coordinator-role). A successor inherits only the remaining authorized work. On resume, reconcile the live workers and pending reviews first.
2. Codex GPT 6.2 Sol writes and Grok 4.7 reviews, both with high effort. A reviewer never wrote what it reviews. The coordinator also reads each change and alone integrates, pushes and starts workflows.
3. Keep development coordination outside the product. The [release scope](../drastically-simplify.md#release-scope) retires model-based retrieval and agent launching. Rebuild every index from approved sources; 1.9.x data is not migrated.
4. Private builds used the numbers from 1.9.201 to 1.9.207. **1.10.2** is the current public version. A later private build consumes the next free number.
5. Each supported OS and architecture needs a self-contained offline VSIX, a standalone installer and a portable ZIP. Any missing or unverified combination blocks the release. [Required packages](../drastically-simplify/installation-and-migration.md#required-packages) · [Upgrade checks](../drastically-simplify/acceptance-criteria.md#distribution-and-upgrade-checks)

## Build targets and private state

This workstation is dedicated to Trim. AIRK installations and indexes here may be replaced after the owner is told. The owner uses the installed copy, so leave it alone until then. Use isolated state for tests. Keep installer replacement separate from data deletion and protect source folders, research inputs and unrelated files.

Apply [disk and fixture protections](../../AGENTS.md#disk-space-and-fixture-retention) on each volume. These limits apply when work is authorized. They grant no host access or cleanup exception.

- On `C:\`, monitor available space continuously while workers are active. Warn below 250 GiB and keep at least 150 GiB free. Before each Cargo batch record free bytes, reservations and measured peak. Keep one owner per target. Before cleanup, retain timings and receipts, verify the exact target and human SID and confirm no Cargo, compiler or linker process uses it. For coordinator-owned Windows validation on the shared landing target, pass `--incremental off` to the development check and set `CARGO_INCREMENTAL=0` for direct Cargo and Nextest commands. Verify the incremental directory is absent or empty after each landing batch and before assigning the target again. Use guarded cleanup only if incremental output is present. Remove a worker's target after its branch lands or the worker retires.
- For an authorized Mac Neo batch use POSIX `sh`, the existing checkout at `~/code/airk` and only the current SSH host `192.168.68.60` on port 22. Verify the logged-in human separately, retain evidence outside the target and clean the target after every batch, including failures.
- Preserve the [protected study data](../history/campaigns/arbiter/study-data-retention.md), research inputs, checkpoints, receipts and rollback originals. Never clear `artifacts/` as a build cache. Keep private fixture and state roots out of packages and source control. Earlier ownership exceptions are inactive.

## Prior campaigns

[Earlier assignments through 1.9.15](../history/campaigns/agent-assignments-through-1.9.15.md) preserve the historical authorizations, checkpoints and [build locations](../history/campaigns/agent-assignments-through-1.9.15.md#build-targets-and-private-state). Consult them only to investigate a specific predecessor. The [1.9 repair plan](../archives/roadmap/1.9.1/impl-plan.md) is suspended. The [Workbench v2 plan](workbench-v2/implementation-plan.md) and its [revised design](workbench-v2/design-recommendations-v2.md) describe the shipped predecessor, including its user-triggered agent turns. The [Bearing closure](../history/campaigns/bearing/FAILURE.md) remains on record.
