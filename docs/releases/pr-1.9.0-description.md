# AIRK 1.9.0: Workbench

**Preparation history.** This is the pre-merge draft for [PR #85](https://github.com/iokaio/airk/pull/85). Its proposed wording and empty fields record what was known before merge. AIRK 1.9.0 shipped on 13 December 2026. For the final packages, screenshots, signing and current limitations, see the [publication](release-1.9.0.md#publication-2026-12-13) and [Workbench known issues](../campaigns/workbench-v2/known-issues.md).

Merge `feat/workbench2` into `main` for the AIRK 1.9.0 release.

> **Not ready to open.** This PR is opened only after the [1.9.0 release gate](../development/testing/integrated-suite.md#11-release-gate-for-190) passes on the installed 1.8.x candidate specified by the release gate, and the user authorizes the PR. Items marked `TBD` are filled in at that point.

## Summary

This branch delivers AIRK Workbench and the release work around it. [Release notes](release-1.9.0.md)

- **Workbench.** Four role flows (architect, developer, QA and writer) in the browser, VS Code and the terminal console. Agents run only on a user's Send, under the selected CLI's own signed-in profile. The exact post-redaction evidence is previewed before it leaves.
- **Per-turn AIRK tools.** Each launched agent gets a private MCP connection limited to the turn's grant, bound to its process, revoked at the end of the turn and recorded in the trail.
- **Agent CLIs and permission levels.** Full access, Auto and Ask before editing, mapped to Claude Code, Codex, GitHub Copilot, Grok and Antigravity. Grok and Antigravity are offered in Full access only.
- **Agent prompts and feedback.** Folder trust, permission, sign-in, usage and configuration prompts reach the user. AIRK relays only the user's choice and never answers for them.
- **Six-tool MCP catalog.** `find_code`, `related_code`, `read_document`, `airk_help`, `trail_query` and `read_work`, over plain HTTP on loopback with no token.
- **Offline Workbench scoring.** Workbench scoring and indexing run on the CPU on every platform. Both models are built into the service as FP16 weights and run at FP32 with candle. Search reranking and Screen context selection default on. AIRK re-ranks up to the top 10 results within 6 seconds, or 12 seconds when any result is long. Screen context uses the same limits. AIRK discloses shortened passages and retains the consecutive leading scores available at the deadline. The service sets its inference thread budget at startup.
- **Installation.** `airk` and `airksvc` replace `airkctl` with a clean break. Windows upgrades current-format installations in place. Uninstall can keep data, and installer or copy-only setup adopts it.
- **Records.** Saved dispositions, case acceptance, saved queries and read plans. Browse project records across indexes in the browser, console or CLI. Portable v3 transfers multi-index records and triggers a one-way import-archive upgrade on the first such import (decision 82).
- **File changes in Trail.** AIRK compares the turn's write folder before and after the process tree runs. The trail shows changes by any person or process in that folder and discloses incomplete coverage (decision 88).
- **Combined reads.** Phases 1–7 resolve membership once, read pinned publications, let status reads proceed during maintenance and allocate execution time to runnable indexes. The CLI, MCP, Admin and both Workbench hosts preserve native results and coverage. Phase 8 separated frozen parity comparisons from live fixture timing, and phase 9 completed the full-workspace Windows load proof (decision 89).
- **Release media.** The downloads page lists only 1.9.0 files, with sizes and SHA-256 values from the release record, and four product screenshots. The release bundle carries the same four PNGs beside `release.json`; the Marketplace README links them.
- **Removals.** Index split and its recovery paths (decision 85), the legacy Arbiter and Focus stack, Answer, Gather Context, change history, hook-added context and the Qwen scorer. The repository now has one agent rules file, `AGENTS.md`, which Claude Code reads directly (decision 87).

## Fixes and build inputs

- Index-set reads enforce the selected memberships. Failed set creation clears the incomplete registration. VS Code Search recovers stale selections, and the gate verifies covering-index selection.
- Claude Stop interrupts the pending acknowledgment and preserves the first terminal outcome. The process observer checks the selected adapter tree. The turn harness recognizes Copilot's read-only refusal, and the browser and Trail harnesses check settled records and native receipts.
- Admin Edge bookmark and Evidence watch deadline fixes preserve the original assertions. The hook evidence recheck uses a controlled clock in its regression.
- Registry clients surface unknown outcomes and check recovery with the original key where supported. Fixtures settle every registry request. The service publishes quota reservations atomically and can retire owned roots after a writer leaves a partial reservation.
- The background scorer reloads when settings or resources change during warm-up. Native fixture reads wait for readiness. Records Help explains cross-index browsing and opening record details.
- Hosted workflows fetch the six original MiniLM and gte files from Hugging Face at pinned publisher revisions. They verify each file’s length and SHA-256, convert the FP32 weights to FP16 and verify the converted digests before building the service. [Authenticated model build inputs](../development/ci-and-builds.md#authenticated-trained-model-build-inputs)

## Version and build identities

| Item | Value |
| --- | --- |
| Version | TBD (1.9.0) |
| Head commit | TBD |
| Gate candidate | TBD (decision 89 calls for installed 1.8.222) |
| Installer, portable archive and VSIX sizes and SHA-256 values | TBD |
| Product screenshots in `site/screenshots/` (captured with `scripts/release-screenshots`) | TBD |

## Decisions included

All decisions are in [Workbench decisions](../campaigns/workbench-v2/decisions.md). Rows that were later superseded remain as record.

| Area | Decisions |
| --- | --- |
| Agent host, launch and sub-agents | 1, 2, 16, 17, 22 |
| Evidence, preview and snapshots | 3, 5, 41, 56, 69 |
| Permission levels and relays | 4 (superseded by 53), 24, 53, 54, 55 |
| Recording, records and retention | 6, 7, 11, 26, 37, 43, 57, 58, 59, 60, 62, 63, 65 |
| MCP catalog and hooks | 8, 9, 10, 64 |
| Separate VS Code UI | 13 |
| CLI parity, names and console | 18, 19, 31, 32, 34, 44 |
| Local trust and HTTP | 20, 21, 25, 46, 70 |
| Scoring | 12, 23, 36, 40, 42, 45, 52, 71, 74 (supersedes 48 and 49), 76, 83. Historical: 27–30, 33, 35, 47, 51 |
| Search and management reads | 38, 61, 66, 67, 68 |
| Store repair | 73 |
| Legacy removal | 72 |
| Packaging and installation | 75, 77 |
| Turn-scoped AIRK tools | 78 |
| Grok and Antigravity | 79, 80 |
| Agent prompts and feedback | 81 |
| Record browsing and multi-index transfer | 82 |
| Index split removal | 85 |
| CPU scoring, truncation and deadline behavior | 86, with the embedded-model change of 10 December 2026 |
| Sole repository agent rules file | 87 |
| Turn file-change witness | 88 |
| Combined reads | 89 |
| Process | 14, 15, 39, 50 |

## Validation performed

The [Workbench ledger](../campaigns/workbench-v2/ledger.md) holds the exact commands, source identities, test counts, timings, disk observations and receipt paths. All runs below are local Windows x64 unless stated. They are not cross-platform qualification.

### Release gate

| Gate item | Result |
| --- | --- |
| Current fix work landed | TBD |
| Sections 12 and 13: VSIX installation and the extension on the real installed service | TBD |
| Section 15: keep-data uninstall and copy-only setup | TBD |
| Sections 5 and 6: Admin web UI, Workbench web UI and console | TBD |
| Section 6A: real agent turns with every signed-in agent CLI | TBD |
| CPU scoring on the installed release candidate (decision 86) | TBD |
| Remaining sections pass or are accepted known issues | TBD |

### Recorded before the gate

These receipts are scoped evidence. None of them is a gate pass.

- **Installed 1.8.219, section 6A console** ([ledger](../campaigns/workbench-v2/ledger.md#6-december-2026--section-6a-installed-console-results)). Six confirmed turns. Claude and Codex each completed a payout turn and a read-only edit request, and Stop passed for both. Trail recording of AIRK tool calls, trail reload and rendering failed. Copilot, Grok and Antigravity were skipped as not verified signed in. 6A did not qualify. The fixes followed in decisions 78 and 81 and the [edit and Trail follow-up](../campaigns/workbench-v2/ledger.md#6-december-2026--section-6a-edit-and-trail-follow-up).
- **Installed 1.8.219, browser suite** ([ledger](../campaigns/workbench-v2/ledger.md#6-december-2026--installed-admin-and-workbench-browser-suite)). 19 cases selected. Six passed in installed runs, and 5.1 matched on re-comparison. Admin Agents roster, Admin Stop outcome, read parity (5.10, 6.1) and Workbench default scope failed. The [journey diagnosis](../campaigns/workbench-v2/ledger.md#6-december-2026--browser-journey-diagnosis-before-18220) prepared fixes that still need installed validation on 1.8.220.
- **Decision 78** ([turn-scoped MCP](../campaigns/workbench-v2/ledger.md#6-december-2026--decision-78-turn-scoped-mcp), [security review follow-up](../campaigns/workbench-v2/ledger.md#6-december-2026--decision-78-security-review-follow-up), [transport and recovery recheck](../campaigns/workbench-v2/ledger.md#6-december-2026--decision-78-transport-and-recovery-recheck)). Warnings-denied Clippy and scoped Nextest batches for service, console and adapters, store and Core records passed with guarded fixtures and no model calls. Copilot reviewed the security-sensitive paths. A disposable installed journey remains part of 6A.
- **Decisions 79 and 80** ([qualification](../campaigns/workbench-v2/ledger.md#6-december-2026--decision-79-windows-agent-qualification), [Full-access adapters](../campaigns/workbench-v2/ledger.md#6-december-2026--decision-80-full-access-acp-adapters), [Antigravity completion and revocation](../campaigns/workbench-v2/ledger.md#6-december-2026--antigravity-tool-progress-and-prompt-acknowledgement)). Grok and Antigravity failed the restricted-mode checks, which led to decision 80. In the private Windows fixture, both started Full-access turns, made a cited read through the AIRK bridge, drained their process trees and reopened the Trail. A copied locator after teardown returned zero bytes.
- **Decision 81** ([validation](../campaigns/workbench-v2/ledger.md#decision-81-validation), [rebase](../campaigns/workbench-v2/ledger.md#decision-81-rebase-and-validation), [landing regressions](../campaigns/workbench-v2/ledger.md#decision-81-landing-regressions), [permission decoding](../campaigns/workbench-v2/ledger.md#decision-81-permission-resolution-decoding), [Copilot trust steps](../campaigns/workbench-v2/ledger.md#copilot-folder-trust-steps)). Clippy, adapter, console, contract, service, Help and Edge batches passed. The rebase Nextest selected 115 and passed 114. The remaining case expected the old sign-in refusal and passed after correction.
- **Decision 77** ([keep-data adoption](../campaigns/workbench-v2/ledger.md#6-december-2026--decision-77-keep-data-uninstall-and-adoption), [suite tooling](../campaigns/workbench-v2/ledger.md#6-december-2026--decision-77-installed-suite-tooling)). Clippy and 118 Nextest cases passed, including native setup-role journeys on disposable I4 roots. Installed section 15 is part of the gate.
- **Installer and upgrade** ([schema-1 predecessor reset](../campaigns/workbench-v2/ledger.md#5-december-2026--windows-schema-1-predecessor-reset), [current-format upgrade](../campaigns/workbench-v2/ledger.md#5-december-2026--current-format-windows-upgrade)). The native fixture advanced 1.8.217 to 1.8.218 with the same catalog namespace, revision, index bytes and lexical results.
- **Decision 89, phases 6–7.** The Windows gate on `40af85ba3` passed all 5,664 selected native cases, including all 104 combined-read cases, in one batch with three test threads and zero retries. [Windows batch receipt](../campaigns/workbench-v2/ledger.md#8-december-2026--decision-89--combined-gate-for-phases-6-and-7)
- **Decision 89, phases 8–9.** Three full-workspace Windows runs on unchanged inputs each passed 6,083 of 6,083 active tests, including 106 of 106 combined-read cases, with zero retries. The installed 1.8.222 gate remains TBD. [Full-workspace proof receipts](../campaigns/workbench-v2/ledger.md#8-december-2026--decision-89-phases-8-and-9--three-full-workspace-windows-runs)
- **Native suites** ([CLEAN-TESTS Windows validation](../campaigns/workbench-v2/ledger.md#5-december-2026--clean-tests-windows-validation), [1.8.215 native failure triage](../campaigns/workbench-v2/ledger.md#5-december-2026--18215-native-failure-triage), [four native scope-landing failures](../campaigns/workbench-v2/ledger.md#6-december-2026--four-native-scope-landing-failures)). The remaining failures have owners and are listed in the known issues.

Not performed yet: macOS and Linux installed journeys, Intel Mac qualification and macOS signing and notarization.

## Known issues

The release notes summarize them. The full lists with owners and receipts are:

- [Workbench known issues](../campaigns/workbench-v2/known-issues.md), covering product limits and accepted Windows native test exceptions.
- [Candidate known issues](../history/campaigns/arbiter/knownissues.md), covering the 1.9 agent CLI limits, the two deferred trail redaction items and the native scope-landing failures.

The most significant are MCP `scope_required` without a saved default, Grok and Antigravity in Full access only, unsigned macOS packages, the deferred trail redaction and URL-guidance items, and the remaining timing and installed-gate evidence for combined reads.

## Reviewer guide

### Where to look

| Area | Start here |
| --- | --- |
| Workbench host, adapters and turn lifecycle | `crates/airkctl/src/workbench/` and its `CONTRACT.md` |
| Turn-scoped MCP bridge and recording | `crates/airk-service/src/workbench_records/` and `crates/airk-mcp/` |
| Trail and record formats | `crates/airk-core/src/workbench_records/` (trail, transfer and case witness contracts) |
| Store, retention and transfer | `crates/airk-store/src/service/workbench_records/` |
| Setup, upgrade and keep-data | `crates/airk-service/src/setup_role/CONTRACT.md` and the Inno wrapper |
| Scorer | `crates/airk-inference/` and the [scoring contract](../campaigns/workbench-v2/scoring-contract.md) |
| Loopback HTTP, token and browser planes | `crates/airk-https/` and the [local HTTP API](../product/interfaces/local-http-api.md) |
| Browser and editor UIs | `packages/admin/`, `packages/ui/`, `packages/vscode/` |
| Generated contracts and Help | `packages/contracts-gen/`, `packages/ui/generated/` |

### Security-sensitive areas

- **Turn-scoped MCP (decision 78).** Process-leaf proof, grant and publication fencing, revocation at Stop and owner loss, and citation path checks under file- or subtree-scoped grants.
- **Agent feedback relay (decision 81).** Diagnostic redaction, owner-bound permission choices (only `allow` and `deny` decode), and the display-only Copilot trust command quoting.
- **Full-access acknowledgement (decisions 53–55 and 80).** Recorded owner acknowledgement, revocation and the refusal of unsupported modes.
- **Loopback HTTP (decisions 20, 21 and 25).** Token file permissions, launch proof and cookie, Host, Origin, `Sec-Fetch-Site` and `X-AIRK-Request` checks, the peer check on `/mcp`, and titles-only record disclosure in the browser.
- **Linux peer attestation (decision 46).** Fail-closed behavior without `SO_PEERPIDFD`.
- **Keep-data adoption (decision 77).** Authentication of the kept removal, root identities and format before reuse, and the two-flag purge.
- **Scorer verification (decisions 71, 74 and 86).** Pinned lengths and SHA-256 values for the five model files, checked at load against fingerprints compiled into the build.
- **Record transfer (decision 82).** Omission disclosure, archive marker upgrade and rollback, and witness exclusion.

### Running the integrated suite

The [integrated suite](../development/testing/integrated-suite.md) runs against a real installation on the workstation, as the verified human account, with no paid model calls. The [gate runbook](../../scripts/integrated-suite/README.md) gives the command order for the 1.8.220 candidate, for example:

```powershell
./scripts/integrated-suite/Invoke-IntegratedSuite.ps1 -Section 10 -UpgradeInstalled -Version 1.8.219 -UpgradeVersion 1.8.220 -InstallerPath $installer -InstallerSha256 $sha256
./scripts/integrated-suite/Invoke-IntegratedSuite.ps1 -Section 2,3,4 -Version 1.8.220 -Interactive
pwsh -NoProfile -File scripts/integrated-suite/Invoke-ExtensionSuite.ps1 -Vsix $vsix -VsixSha256 $vsixSha256 ...
./scripts/integrated-suite/Invoke-AgentTurnSuite.ps1 -Version 1.8.220 -Python $env:AIRK_TEST_UI_PYTHON -IncludeWeb
./scripts/integrated-suite/Invoke-KeepDataSuite.ps1 @inputs
```

Receipts go under the ignored `temp/integrated-suite/` folder, and the summary goes in the ledger. For source-level checks, follow the [validation matrix](../../CONTRIBUTING.md#agent-validation-matrix) and run `pwsh -NoProfile -File scripts/check-repo.ps1` and `git diff --check`.
