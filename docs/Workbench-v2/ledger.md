# Workbench ledger

This ledger records Workbench v2's actual progress: decisions, verified identities, dispatches, validation and receipts. The [implementation plan](implementation-plan.md) owns the work; the [current assignment](../agent-current-work.md) owns seats, spending and branch scope. Add new entries at the end. Bearing's history remains in the [Bearing ledger](../Bearing/ledger.md).

## 1 December 2026 — Workbench assignment and execution terms

The user assigned Workbench v2 on `feat/workbench2` and set the terms recorded in the current assignment: Claude Code Opus 5.5 coordinates; Codex carries most implementation; Copilot on MAI Code 2, Grok and Antigravity are the other seats; $200 in tokens for paid tests, Haiku first and Sonnet as a second line for confirmation. CLAUDE.md and AGENTS.md were updated to this assignment and remain byte-identical.

Identity: the checked Windows shell verified TYAI\tdotn, SID and default owner S-1-5-21-3678370870-3858642417-826968105-1002; the output parent `docs/Workbench-v2` is owned by TYAI\tdotn.

Blocker: the Copilot CLI's configured model is `claude-sonnet-5.5`. No Copilot seat starts until the user supplies or sets the MAI Code 2 model.

Next action: the user answers original design items 1–17; meanwhile Phase 0 work that does not depend on them is dispatched.
Paid-test scope (user, same day): spot tests and proofs of AIRK driving each CLI interface use every agent CLI installed here. Installed: `claude`, `codex`, `copilot`, `grok` and `agy` (Antigravity).

## 1 December 2026 — design items 1–17 decided

The user answered all 17 open design items; [decisions.md](decisions.md) records each answer, owner and first consuming task. Differences from the design's recommendations: automatic edit mode by default with an Ask before editing checkbox; secrets filtered from outgoing evidence; 4,096-byte default with a user maximum up to 32,768; `read_work` ships as a fifth MCP tool; the sub-agent limit can be raised in settings after a caution; Bearing branches are left untouched. On item 11 the coordinator's recommendation (one versioned contract per new format before its writer, no predecessor migration) was accepted. The orchestration rule in AGENTS.md and CLAUDE.md was amended for item 2. The implementation plan's Phase 0 decision table was updated to match.

Next action: run the seat checks, starting with Antigravity, then dispatch Phase 0. Copilot stays blocked on its model setting.
## 1 December 2026 — Copilot model set

The user asked to retry the Copilot model. Its default in `~/.copilot/settings.json` was `claude-sonnet-5.5` (`config.json` only listed `mai-code-2` as recently used). The coordinator set the default to `mai-code-2`, keeping a backup at `settings.json.bak-20261201`. One prompt run of `copilot -p` with no model flag answered, and its session events record `selectedModel` and every request model as `mai-code-2` (1.17 AI credits). The Copilot model blocker is closed; the remaining seat checks still apply.
