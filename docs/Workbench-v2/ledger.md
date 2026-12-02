# Workbench ledger

This ledger records Workbench v2's actual progress: decisions, verified identities, dispatches, validation and receipts. The [implementation plan](implementation-plan.md) owns the work; the [current assignment](../agent-current-work.md) owns seats, spending and branch scope. Add new entries at the end. Bearing's history remains in the [Bearing ledger](../Bearing/ledger.md).

## 1 December 2026 — Workbench assignment and execution terms

The user assigned Workbench v2 on `feat/workbench2` and set the terms recorded in the current assignment: Claude Code Opus 5.5 coordinates; Codex carries most implementation; Copilot on MAI Code 2, Grok and Antigravity are the other seats; $200 in tokens for paid tests, Haiku first and Sonnet as a second line for confirmation. CLAUDE.md and AGENTS.md were updated to this assignment and remain byte-identical.

Identity: the checked Windows shell verified TYAI\tdotn, SID and default owner S-1-5-21-3678370870-3858642417-826968105-1002; the output parent `docs/Workbench-v2` is owned by TYAI\tdotn.

Blocker: the Copilot CLI's configured model is `claude-sonnet-5.5`. No Copilot seat starts until the user supplies or sets the MAI Code 2 model.

Next action: the user answers original design items 1–17; meanwhile Phase 0 work that does not depend on them is dispatched.
Paid-test scope (user, same day): spot tests and proofs of AIRK driving each CLI interface use every agent CLI installed here. Installed: `claude`, `codex`, `copilot`, `grok` and `agy` (Antigravity).
