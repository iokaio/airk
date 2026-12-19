# Current agent assignment

**AIRK 1.10.0 · Trim · `feat/1.10-trim` · 18 December 2026**

**Planning and owner review only.** Continue the requested design, documentation and mock revisions. Wait for an explicit execution assignment before starting a Run, enabling succession, dispatching workers, changing product behavior or building an installer.

[Decision 175](workbench-v2/decisions.md) suspended 1.9.x after the signed 1.9.15 owner delivery. Never resume the old coordinator chain for Trim. Follow the [standing rules](../../AGENTS.md) and the owner's latest instructions for this branch.

## Where to start

| Need | Read |
| --- | --- |
| Product requirements and proposed experience | [The plan](../drastically-simplify.md), its [specifications](../drastically-simplify.md#detailed-specifications) and [mock gallery](../drastically-simplify/README.md) |
| Implementation sequence, ownership and acceptance | [Trim implementation plan](../trim-plan.md), starting with [Start or resume](../trim-plan.md#start-or-resume) |
| Progress, contracts and evidence | Use the [existing ledger](workbench-v2/ledger.md) for Trim entries and [decision record](workbench-v2/decisions.md) for contract decisions. Check the current package and live checkout before acting. |

Keep the reviewed plan, linked specifications, mocks and generator together. They may include uncommitted files. Verify the exact inputs before creating a worktree or handing off work. The branch name or HEAD alone cannot identify the reviewed design.

## Authority and costs

- The owner authorized one push of the reviewed planning work to `origin/feat/1.10-trim`, followed by a fresh GPT-6.2 Sol session for owner review. This grants no ongoing push permission. Keep subsequent work local unless the owner extends the scope. A PR, merge, deployment, publication or announcement each needs explicit authorization.
- **No new spending is required for planning.** Earlier test budgets, purchased-credit permissions and vendor data grants do not carry over. For authorized execution, check [subscription and launcher status](../history/campaigns/bearing/subscription-dispatch.md#check-once-per-launch-environment), allowed data and coverage before using a seat. Use included capacity within that authority. Before using purchased credits, making a metered call or incurring another charge, check for a current Trim approval covering that cost. If none exists, explain the purpose and expected cost and obtain approval. Record the ceiling and actual usage in the ledger. Continue independent work within scope.
- Keep credentials, private study material, indexed sources, live state and transcripts out of worker checkouts and packets. Confirm what each provider may receive before sharing. Forward evaluation uses only munarium, askthefiles and ServiceWire. Payments and Work are synthetic regression cases.

## When the owner assigns execution

1. Record the authorized increment, machines, data, spending, build and Git scope. Follow the [coordinator procedure](../trim-plan.md#run-a-package). Use one Codex GPT 6.2 Sol coordinator in Orca with [`peer:successor` for handoff](../trim-plan.md#transfer-the-coordinator-role). A successor inherits only the remaining authorized work.
2. Begin Trim at T00. On resume, reconcile the current package and pending reviews first. Pair a fresh Codex GPT 6.2 Sol lead with a fresh Google Antigravity reviewer for each package. The lead owns edits and corrections. Antigravity independently reviews the frozen change and fixtures read-only. The coordinator verifies the combined result and integrates within authority.
3. Keep development coordination outside the product. The [release scope](../drastically-simplify.md#release-scope) retires model-based retrieval and agent launching. The [AIRK skills](../drastically-simplify/skills.md) must work with one agent. Keep applicable predecessor checks through the T04 validation transition, including migration and rollback.
4. Begin private installers at **1.9.201**. Each new candidate, including a correction, consumes the next number. Retesting identical bytes keeps the number. Reserve **1.10.0** for the separately authorized public release.
5. Require a self-contained offline VSIX, an independent standalone installer and a zero-install portable ZIP for every supported OS and architecture. Verify all [required packages](../drastically-simplify/installation-and-migration.md#required-packages) and [upgrade scenarios](../drastically-simplify/acceptance-criteria.md#distribution-and-upgrade-checks) at T17. Any missing or unverified combination blocks release.

## Build targets and private state

Apply [disk and fixture protections](../../AGENTS.md#disk-space-and-fixture-retention) on each volume. These limits apply when work is authorized. They grant no host access or cleanup exception.

- On `C:\`, monitor available space continuously while workers are active. Warn below 250 GiB and keep at least 150 GiB free. Before each Cargo batch record free bytes, reservations and measured peak. Keep one owner per target. Before cleanup, retain timings and receipts, verify the exact target and human SID and confirm no Cargo, compiler or linker process uses it. Clear the lander's `target/debug/incremental` after each landing batch. Remove a worker's target after its branch lands or the worker retires.
- For an authorized Mac Neo batch use POSIX `sh`, the existing checkout at `~/code/airk` and only the current SSH host `192.168.68.60` on port 22. Verify the logged-in human separately, retain evidence outside the target and clean the target after every batch, including failures.
- Preserve the [protected study data](../history/campaigns/arbiter/study-data-retention.md), research inputs, checkpoints, receipts and rollback originals. Never clear `artifacts/` as a build cache. Keep private fixture and state roots out of packages and source control. Earlier ownership exceptions are inactive.

## Prior campaigns

[Earlier assignments through 1.9.15](../history/campaigns/agent-assignments-through-1.9.15.md) preserve the historical authorizations, checkpoints and [build locations](../history/campaigns/agent-assignments-through-1.9.15.md#build-targets-and-private-state). Consult them only to investigate a specific predecessor. The [1.9 repair plan](../roadmap/1.9.1/impl-plan.md) is suspended. The [Workbench v2 plan](workbench-v2/implementation-plan.md) and its [revised design](workbench-v2/design-recommendations-v2.md) describe the shipped predecessor, including its user-triggered agent turns. The [Bearing closure](../history/campaigns/bearing/FAILURE.md) remains on record.
