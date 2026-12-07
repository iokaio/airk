<!-- SPDX-License-Identifier: Apache-2.0 -->
# Integrated installed test suite

Use this suite to qualify signed Windows AIRK 1.8.217 against the actual installation and an index of munarium. It reads the source repository, uses the installed local service, and retains evidence for the [integrated test plan](../../docs/testing/integrated-suite.md).

The CLI sections create indexes and fixtures, change and restore Search scoring, and stop and start the service when selected. Sections 9 and 15 use the separate [keep-data runner](#keep-data-removal-reinstall-and-copy-only-setup) with a disposable install for each fixture journey. Removal requires explicit consent. The separate section 6A runner sends subscription-backed Workbench turns and tests one reversible working-tree edit when the Windows execution guard permits it.

## Gate runbook for 1.8.220

This is the command order for the [1.9.0 release gate](../../docs/testing/integrated-suite.md#11-release-gate-for-190) on the Windows 1.8.220 candidate. The working installation is 1.8.219 with a ready munarium index. Run every step as **TYAI\tdotn** in PowerShell 7 from a checkout of the reviewed 1.8.220 source commit, which must include `-Version` and `-UpgradeInstalled` on `Invoke-IntegratedSuite.ps1`. Durations are estimates unless a receipt is named; record the measured times in the ledger.

**Parallel or serial.** Steps P1–P6 can run in parallel with each other and while the build finishes. Gate steps G1–G9 and preflights F1–F3 share one installed service, its catalog, its settings and its restarts, so run them one at a time in the order given. G9 removes and restores the working installation, so it runs last.

**Prepared checkout.** On 6 December 2026 P2 and P3 were completed in the `wb-gate-ready` worktree (`C:\Users\tdotn\orca\workspaces\airk\wb-gate-ready`). The runners find `node_modules` next to themselves, so run the gate from that worktree after it advances to the 1.8.220 source commit, or repeat P2 in the checkout you use.

### Preparation (parallel)

| Step | Command or check | Pass condition |
| --- | --- | --- |
| P1 | `Get-PSDrive C,D` | C: at least 150 GiB free (161,061,273,600 bytes), D: at least 200 GiB. Record the free bytes and the G9 reservation in the ledger. |
| P2 | `npm ci --prefix scripts/integrated-suite --ignore-scripts` | `node_modules/@vscode/test-electron` and `playwright-core` exist. Required by G4, G5 and G9's 12.4. Done in the prepared worktree. |
| P3 | Console Python, created with the checked Windows execution guard: `python -I -m venv temp/console-python`, then `temp/console-python/Scripts/python.exe -I -m pip install --no-cache-dir pywin32==311 pywinpty==3.0.2 pyte==0.8.2 Pillow==11.3.0 psutil==7.0.0` (pip also installs `wcwidth` 0.9.6 for pyte). Then `$env:AIRK_TEST_UI_PYTHON = 'C:\Users\tdotn\orca\workspaces\airk\wb-gate-ready\temp\console-python\Scripts\python.exe'`. | `& $env:AIRK_TEST_UI_PYTHON -I -c "import win32api, winpty, pyte, PIL, psutil"` exits 0. Required by 6.1 and 6A. Done in the prepared worktree from Python 3.13.7; the environment holds 67 MB, all owned by the human SID. Set the variable in each gate shell. |
| P4 | `cargo build --locked --timings -p airkctl --features test-support --bin airk` at the candidate commit, with its own Cargo target and a C: reservation. | The debug client reports 1.8.220. It is the `-SignInAirk` client for G5 and stays outside the installation. |
| P5 | Harness checks: `node --test scripts/integrated-suite/browser-suite.test.mjs`, `node --test scripts/integrated-suite/extension-suite.test.cjs`, `python -B -m unittest discover -s scripts/integrated-suite -p test_agent_turn_suite.py`, `pwsh -NoProfile -File scripts/integrated-suite/Test-KeepDataSuite.ps1`. | 6, 8, 9 and 32 checks pass. |
| P6 | Source state, read only. In munarium: `git branch --show-current`, `git status --porcelain=v1`. | munarium is on `main` with only the pre-existing untracked `matrix/`. Copilot trusts `D:\code\Github\munarium`, so Copilot turns there do not stop at a trust prompt. Met on 6 December 2026: the user trusted the folder in Copilot with the remember option, and a read-only check found munarium in `~/.copilot/permissions-config.json`. Before G6, recheck read-only that munarium is still listed there, without reading or copying the file's other contents. Only the user changes that setting. |

Set the candidate inputs from the build receipt before G1: `$installer`, `$sha256`, `$vsix`, `$vsixSha256`, the 1.8.219 `$previousVsix` and `$previousVsixSha256`, `$portableZip` and `$portableSha256`, and for G9 the working installer, its digest and the registered uninstall DAT digest. After G1 the working installation is 1.8.220, so G9's working inputs are the 1.8.220 installer and its DAT digest, and that build must already be qualified for silent default keep.

### Catalog and agent preflights (serial, after G2)

These run against the upgraded 1.8.220 service. None of them ran during preparation.

| Step | Command | Pass condition |
| --- | --- | --- |
| F1 | `airk library list --all --output json`. For each index whose name starts with `editor-fixture-` and whose backing root lies under a checkout's `temp/integrated-suite/editor-*/13.1/fixture/`, confirm both from the listing, then `airk library retire --index <idx_…> --confirm <name> --yes`. On 6 December 2026 one such index was listed: `editor-fixture-66e274d32a5647ab9bc0cedd7b79a325`, from `D:\code\Github\airk\temp\integrated-suite\editor-20261206T121441.0003605Z\13.1`. Retire nothing that fails either check; report it instead. | The listing shows only munarium and indexes the user owns. Section 2 then sees its expected catalog. |
| F2 | `airk workbench clients --output json` | On 1.8.219, Grok and Antigravity showed "Sign-in unverified" because that build predates decision 80; the decision 80 seat ran a live Grok turn on 6 December 2026. Recheck on 1.8.220 before G6. Ask the user to sign in (`grok login`, `agy acp --login`) only if 1.8.220 still reports that agent signed out. Otherwise G6 records the exact status as SKIPPED. |
| F3 | For 13.5, 13.7 and 13.10, check `airk --root <munarium> scope resolve --output json`. When a workspace default applies, the runner creates and retires its own private index and set for each case. Without a workspace default, munarium needs a covering membership. If needed, create one with `airk library set-create --name gate-13-10-<yyyyMMdd> --index <munarium idx_…> --yes`, then remove that set after G4 with `airk library set-delete --set <set id> --confirm gate-13-10-<yyyyMMdd> --yes`. | The test records the resolved covering index and verifies the project grant. A fixture index and its set are retired after the editor closes. If F3 created a set for munarium, record both its creation and deletion receipts. |

### Gate sections (serial)

| Step | Sections | Command | Notes | Estimate |
| --- | --- | --- | --- | --- |
| G1 | 10 | `./scripts/integrated-suite/Invoke-IntegratedSuite.ps1 -Section 10 -UpgradeInstalled -Version 1.8.219 -UpgradeVersion 1.8.220 -InstallerPath $installer -InstallerSha256 $sha256` | In-place upgrade of the working installation, headless and without reset. It captures the library, munarium readiness and the `pin_matrix_root` search, upgrades, waits while status reports `service_starting` (5 s polls, up to `-StartupDeadlineSeconds`, default 300; a refusal is never retried), and requires the same install ID, locations, file count, library and ordered results. The library comparison validates the policy contract for both the baseline and target versions. The search comparison normalizes timing, per-service grant digests and profile-specific score values while checking the ordered ranks, selection, members, publication and results. A failure stops the gate. | 10 min |
| G2 | 1 | `./scripts/integrated-suite/Invoke-IntegratedSuite.ps1 -Section 1 -VerifyInstalledOnly -Version 1.8.220 -InstallerPath $installer -InstallerSha256 $sha256` | Signature, digest, setup receipt, PATH, health, scoring and process checks on the upgraded install. | 5 min |
| G3 | 2, 3, 4 | `./scripts/integrated-suite/Invoke-IntegratedSuite.ps1 -Section 2,3,4 -Version 1.8.220` | Section 3 resumes the existing munarium entry. Section 2 expects a clean catalog, so run F1 first. 4.7 creates the `airk-smoke` index; keep `smoke_root`. | 30 min |
| G4 | 12, 13 | `pwsh -NoProfile -File scripts/integrated-suite/Invoke-ExtensionSuite.ps1 -Vsix $vsix -VsixSha256 $vsixSha256 -PreviousVsix $previousVsix -PreviousVsixSha256 $previousVsixSha256 -ExpectedServiceVersion 1.8.220` | Needs P2. 12.3 and 13.9 stop and start the service; 13.8 toggles scoring and restores it. Run F3 before and after it. 12.4 is skipped here; it runs inside G9's empty-slot window. | 45 min |
| G5 | 5, 6 | `./scripts/integrated-suite/Invoke-BrowserSuite.ps1 -SignInAirk $debugClient -Python $env:AIRK_TEST_UI_PYTHON -ExpectedServiceVersion 1.8.220` | Needs P2, P3 and P4. 5.8 and 6.8 restart the service. 5.3 and 6.4 create and retire a fixture index. | 45 min |
| G6 | 6A | `./scripts/integrated-suite/Invoke-AgentTurnSuite.ps1 -Version 1.8.220 -Python $env:AIRK_TEST_UI_PYTHON -IncludeWeb`, then `-Case 6A.3-edit` | Needs P3 and F2. Subscription turns only, no paid API calls. Agents that 1.8.220 still reports unavailable are SKIPPED with their exact status. 6A.7 reports PENDING until the Edge sign-in helper is integrated, so it cannot pass yet. Check munarium's status and diff afterward against P6. | 1–2 h |
| G7 | 8 | `./scripts/integrated-suite/Invoke-IntegratedSuite.ps1 -Section 8 -Version 1.8.220` | Restarts the service. The operator completes 8.3 after the unattended run. | 15 min plus sign-in |
| G8 | 7 | [VS Code runbook](vscode-extension.md) | Manual extension checks not covered by 12 and 13. | 20 min |
| G9 | 9, 15, 12.4 | `./scripts/integrated-suite/Invoke-KeepDataSuite.ps1 @inputs` with `Section = @(9, 15)`, `DisplaceWorkingInstall = $true`, the candidate and working inputs above, `CandidateVersion = '1.8.220'`, `EmptySlotVsix = $vsix`, `EmptySlotVsixSha256 = $vsixSha256`, `ReserveGiB` from P1 and `FreeFloorGiB = 150` | Destructive. The runner copies the stopped working data and removes the working install with default keep, which leaves the installation slot empty without a purge. It then runs extension case 12.4 (`Invoke-ExtensionSuite.ps1 -Case 12.4 -AllowServiceRemoval`, which requires the account install pointer to be absent), checks that the slot is still empty and the kept data unchanged, and runs the section 9 and 15 rows on disposable install roots. Finally it reinstalls the working build and verifies munarium adoption. A 12.4 failure is recorded and the keep-data rows still run; the run exits nonzero. The GUI rows (15.1, 15.4 GUI) need the operator. Needs P2. | 2–3 h |

Preview any step first with its `-WhatIf` form: `-WhatIf` on the integrated runner (with the same `-Section`, `-Version` and `-UpgradeInstalled` options), the extension, browser and agent runners, and `-DisplaceWorkingInstall -WhatIf` on the keep-data runner. None of these launch processes or write receipts.

### Reporting (section 16)

Each runner writes `summary.md`, `summary.json` and its case receipts under `temp/integrated-suite/` (`<time>/`, `editor-<time>/`, `browser-<time>/`, `agents/`, `keep-data-<id>/`). Keep them private. Add one Workbench ledger entry with the candidate version and installer digest, the verified identity, C: and D: free space at start and end, and a table of every test with its result, elapsed time and receipt path. Give each new failure an owner, a reproduction and a fix candidate, or a `known-issues.md` row with its reason. The gate passes only when sections 5, 6 (with 6A), 12, 13 and 15 pass and every other section passes or has an accepted known issue.

## Gate rerun for 1.8.221 (GPU candidate)

The user decided on 6 December 2026 that the next candidate, expected to be 1.8.221, gets a full installed gate again once Windows CUDA is confirmed on the A6000, to prove it has no regressions against 1.8.220. Do not start until the coordinator sends the candidate's installer, VSIX and digests. The working installation is then 1.8.220 with a ready munarium index. Run from a checkout of the candidate's source commit, with the preparation steps P1–P6 repeated for it. P4 rebuilds the debug sign-in client at the candidate commit, in its own target.

**Not run.** G9 (sections 9, 15 and extension case 12.4) stays skipped by the user's decision of 6 December 2026. Record it as not run and cite the 1.8.219 receipts, as the 1.8.220 report does.

**Order.** Run the steps serially, in this order. They share one service.

| Step | Command or check | Pass condition |
| --- | --- | --- |
| R1 | G1 with `-Version 1.8.220 -UpgradeVersion 1.8.221` and the candidate installer and digest. | As G1. A failed `10-after-index` or search comparison is a regression. |
| R2 | Immediately after R1, without restarting the service and before any other command: from munarium, `airk search pin_matrix_root --mode vector --limit 8 --output json`. Then `airk service health --output json` and `airk service logs --raw --output-file <receipt dir>\R2-job-errors.jsonl --output json`. | The vector search succeeds on the first service instance after the upgrade. On 1.8.220 that instance refused every embedding request (`read_failed`, "embedding pool rejected request: pool request rejected or verified model unavailable") until a restart. Record the instance ID, any error and reason code, and the raw job errors, even when the search passes. |
| R3 | F1, then G2, F2 and F3 around G4, as in the 1.8.220 runbook. | As before. F1 retires nothing unless both of its checks pass. |
| R4 | G3, G4, G5, G6, G7 and G8, as in the 1.8.220 runbook. | As before. Case 12.6 must pass on a clean session history under the current scope; on 1.8.220 it was not applicable as a test-machine upgrade artifact (user decision, 6 December 2026). G6 runs only on a service whose default search succeeds. |
| R5 | GPU route on the A6000: `airk scoring status --output json` from munarium. | `active_route` reports CUDA on the NVIDIA A6000 with availability verified, and the model and catalog digests match the candidate's build receipt. |
| R6 | CUDA scoring timings: the scored search reads that G3's 4.6 already runs with scoring on, plus the scoring timing fields that the candidate's status and `_meta` report. | Record per-query scoring time on CUDA next to the 1.8.220 CPU times from the same 4.6 queries. These are measurements for the report, not a pass threshold. |
| R7 | The GPU off switch: set `workbench.scoring.gpu` to false through the revision-checked owner settings request (`airk settings show --output json`, then `airk settings apply` with that revision), read `airk scoring status --output json`, run one scored search, then restore the original value and revision-check it. | With the switch off, the GPU route reports `disabled_by_setting` and scoring uses the CPU route. After restore, the CUDA route is verified again. Confirm the setting key and field names against the candidate's `scoring-contract.md` before running. |
| R8 | The Records cases from decision 82, as the candidate's [integrated test plan](../../docs/testing/integrated-suite.md) defines them, using the browser and extension runners' `-Case` selectors. | Every decision 82 Records case passes. These were excluded from 1.8.220 because that build lacks decision 82. |

**Comparison with 1.8.220.** Report each section side by side with the 1.8.220 result. Use these columns: section, case, 1.8.220 verdict and receipt, 1.8.221 verdict and receipt, and change. Mark every case that passed on 1.8.220 and does not pass on 1.8.221 as a regression, and list regressions first. A case that failed on 1.8.220 and passes now is a fix; cite the change that fixed it. The 1.8.220 results are in the Workbench ledger entry for that gate run.

## Before running

- Use PowerShell 7 on the interactive workstation as **TYAI\tdotn** with SID **S-1-5-21-3678370870-3858642417-826968105-1002**. The receipt and scratch writers check the active account, output owner and parent policy.
- Have the signed 1.8.217 installer and its SHA-256 from the reviewed build receipt ready. The unattended setup pins the default per-user program, data and cache roots so the run cannot pick up a redirected location from a predecessor. If a predecessor is registered, finish its authorized clean break with its own installer before a fresh unattended run. The runner reports installer refusal and retains its evidence without repeating it.
- Verify that the agents' active AIRK MCP connector is separate from this installation. The plan records **https://127.0.0.1:61021/mcp** for that connector. The runner records candidate URLs in existing checkout configuration when present. The section 4.8 probe discovers the test installation's own loopback HTTP endpoint from verified native state.
- Leave room for the installed payload, the munarium index, model caches and receipts. Record the disk reservation in the Workbench ledger. Quiesce other writers to AIRK and the source during this run. The runner reloads its process PATH from the User and Machine registry values, then records the resolved `airk.exe`.
- Use Python 3 for result comparison and Node 22 or newer for Edge. The section 7 runbook uses a reviewed VSIX and an existing VS Code executable. All tools must already be available.

Start from the AIRK checkout. Preview the complete plan without launching any process from the runner or writing receipts.

```powershell
pwsh -NoProfile -Command '& ./scripts/integrated-suite/Invoke-IntegratedSuite.ps1 -Section 1,2,3,4,8 -WhatIf'
```

## CLI sections

The commands below assume you have set `$installer` and `$sha256` to the path and digest from the build receipt. Run 1.1 before removing the predecessor. For an unattended first install, provide the installer and digest to section 1. The runner uses `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-` and captures `/LOG=<receipt directory>\1.3-setup.log`. The default AIRK-specific options create login registration and start the service. The runner supplies `/DIR`, `/DATA` and `/CACHE` for those per-user roots. The installer selects tasks and its CLI alias and generates the operation ID. `-AcknowledgeInstallReset` passes `/ACKNOWLEDGE-RESET=1` only when the user has reviewed and approved the identified reset. Use `-Interactive` for the GUI and display-scaling observation in 1.3. Use `-Section 1 -VerifyInstalledOnly` to read the existing setup receipt and check the installation after setup ran separately.

```powershell
.\scripts\integrated-suite\Invoke-IntegratedSuite.ps1 -Section 1 -BeforeInstall -InstallerPath $installer -InstallerSha256 $sha256
.\scripts\integrated-suite\Invoke-IntegratedSuite.ps1 -Section 1 -InstallerPath $installer -InstallerSha256 $sha256
```

Use `-Skip` to omit a section or a supported test group when resuming. For example, `-Section 2,3,4 -Skip 2,4.7` uses the existing section 2 evidence and leaves the smoke index untouched. The summary keeps failed checks and continues independent groups. A failed prerequisite skips the group that consumes it. The verified installed pair is required for sections 2–8.

Run the next sections in order. Section 2 expects a clean catalog. Section 3 verifies an existing munarium catalog entry against the requested root before resuming. On a fresh catalog it previews the index and checks that storage is separate from the source before applying. The duplicate-setup check still requires a typed refusal. With `-Interactive` the operator reviews the draft and types `APPLY`. The default source is `D:\code\github\munarium`. If that checkout has moved, pass `-RepoRoot` and confirm the queries and file locations still apply. Section 4.7 reuses the owned `airk-smoke` root if it still exists. If its catalog name is taken and its source is gone, the runner checks the typed refusal and creates a uniquely named smoke index. Each run uses its own two-member index set and verifies its deletion after the search. Keep the root reported as `smoke_root` for the Admin and VS Code checks. Use `-Section 4 -ReadOnly` to repeat the read checks with the existing settings and indexes. To repeat only 4.1 and 4.2, add `-Skip 4.3,4.4,4.5,4.8`. A writable run verifies the typed Related refusal when the setting starts disabled, enables Related for the read and restores the original setting. A read-only run records the refusal and skips the enabled read.

```powershell
.\scripts\integrated-suite\Invoke-IntegratedSuite.ps1 -Section 2,3,4 -AdminDebugPort $edgePort
.\scripts\integrated-suite\Invoke-IntegratedSuite.ps1 -Section 8
```

Use the automated [section 5.10 browser suite](#admin-workbench-and-vs-code) for CLI, I3 and MCP parity. The older CLI runner's `-AdminDebugPort` remains available for retained section 4.8 diagnostics.

Run G3 and G7 without `-Interactive` for unattended execution. Step 2.3-signed-in is operator-only. Record it with `-Interactive` on a clean-catalog run when the operator can observe Admin and enter a verdict. The unattended runner records the Admin URL. Step 8.3 is operator-only and requires a separate observed login or verified Task Scheduler simulation. The unattended runner checks the task registration. Record the current service instance and the AIRK task history, sign out and back in, then capture `airk service health --output json` and the task execution history in the new session. Match the new service process to the task and the same verified installation. A service already running before the task is insufficient. Run the other lifecycle tests before signing out.

## Admin, Workbench and VS Code

Run sections 5 and 6 against the installed Windows service and the ready munarium index. The runner uses a dedicated Edge profile and connects through a verified IPv4 loopback DevTools listener. It uses the installed CLI for comparisons and the debug client only to sign in.

Prepare the pinned dependencies with the [checked Windows execution procedure](../../CONTRIBUTING.md#checked-windows-execution). Case 6.1 also needs a Python environment with Pillow, pywin32, pywinpty 3.0.2 and pyte 0.8.2.

```powershell
npm ci --prefix scripts/integrated-suite --ignore-scripts
cargo build --locked --timings -p airkctl --features test-support --bin airk
$debugClient = Resolve-Path target/debug/airk.exe
$consolePython = 'C:/path/to/console-env/Scripts/python.exe'
./scripts/integrated-suite/Invoke-BrowserSuite.ps1 -WhatIf
./scripts/integrated-suite/Invoke-BrowserSuite.ps1 -SignInAirk $debugClient -Python $consolePython
./scripts/integrated-suite/Invoke-BrowserSuite.ps1 -SignInAirk $debugClient -Case '5.9','5.10'
```

The debug client must match the installed service version. Its Windows-only flag sends the normal one-time sign-in link through stdout to a private pipe. Keep this client outside the installation. For cases 6.5 and 6.8 the runner names the munarium project and passes the state directory from the installed CLI's inventory. The debug client registers through the existing explicit-runtime path and stays alive through the browser case. The shipping client has no flag. Copilot reviewed the original debug hook commits. The release-profile regression checks the shipping client with `cargo test --profile release-local --no-default-features --locked --timings -p airkctl --test browser_entry_release`. It verifies that the executable rejects the flag and lacks its hook markers.

Case 6.5 starts the Windows process observer before any role preview and stops it after the last role. The observer waits 25 ms between native process-tree snapshots. The during receipt retains distinct service descendants by PID and creation time, including agents that appear between the initial and final snapshots.

The disposable I4 [browser gate fixture](../ui-review/README.md) drives the same Search, citation, recipe picker and process observation helpers against an isolated service. It uses a seeded source and leaves the installed service alone.

Select `-Case` to limit a run, and set `-ExpectedServiceVersion` when qualifying a different installed version. Use a quiet service window for 5.8 and 6.8. Case 5.8 verifies that the stopped session requires a fresh sign-in and that Admin sees the replacement instance after signing in again. The run restores service and scoring, retires its uniquely named fixture and deletes checked scratch when cleanup is verified. Case 6.4 saves, reloads and reopens a synthetic note on the fixture index. It shares the 5.3 fixture when both cases are selected and creates the same fixture when selected alone. The note text, reviewer label and cited source start with `AIRK integrated suite test note`. The receipt records the exact note and citation row IDs retained in the installation's Workbench database. The case explicitly saves its synthetic query and verifies it in Saved searches and plans after reopening. Reviewed removal deletes the query payload and leaves an ID-only tombstone recorded in the receipt. Retiring the index and removing its generated set withdraws access to the fixture records. If 5.3 or a standalone 6.4 retains an active fixture, rerun with `-Case '5.3' -RecoverFixtureRun $priorRun`. Recovery matches the saved creation receipt to the exact index and both backing paths before retiring it through Admin. If a prior Admin review used installed default storage, recovery also verifies that the data path matches the installed default for that fixture and checks its ownership.

Each case writes a receipt with its commands, elapsed time, verdict and evidence paths. Browser checks capture visible text, screenshots, console and same-origin request failures in the private run folder. Layout checks use both viewports and themes. A nonpassing result exits nonzero. Check `summary.md`, `summary.json` and `output-audit.json` under `temp/integrated-suite/browser-<time>/`. Keep the receipts private.

`browser-edge.mjs`, `browser-signin.mjs` and `browser-evidence.mjs` provide reusable launch, sign-in and evidence functions. The section 5 and 6 driver prohibits browser turn admission. It never actuates Send.

**Section 7.** Use the [VS Code runbook](vscode-extension.md) for the private extension profile and the installed service checks.

Select the Records cases on a candidate that includes decision 82 browsing and v3 transfer. Browser cases 6.10 and 6.11 browse and download Records through Admin in private Edge. Editor cases 13.11 and 13.12 use Export Workbench Records and Run Workbench Record Request in an isolated VS Code profile. Each case seeds its own two fictional indexes and verifies its set and index cleanup. The runner preserves the request, full replies and export bytes. [Portable record transfer](../../docs/testing/integrated-suite.md#portable-record-transfer-automated)

## Automated Workbench agent turns

Run section 6A against the installed service from the interactive Windows account. Use Python with `pywin32`, `psutil`, `Pillow`, `pywinpty==3.0.2` and `pyte==0.8.2`. The runner combines Win32 cell reads with an independent ConPTY capture and checks text agreement before producing a PNG.

```powershell
./scripts/integrated-suite/Invoke-AgentTurnSuite.ps1 -WhatIf -IncludeWeb
./scripts/integrated-suite/Invoke-AgentTurnSuite.ps1 -Agent claude,codex -Case 6A.1,6A.2,6A.6
./scripts/integrated-suite/Invoke-AgentTurnSuite.ps1 -IncludeWeb
```

With no selectors, the runner checks all five adapter entries and selects 6A.1 through 6A.6. It runs adapters AIRK marks available, records each picker label, and keeps exact authentication refusals as skips. `-IncludeWeb` adds 6A.7, which reports `PENDING` until the private Edge sign-in and evidence helper is integrated. The installed pair must match `-Version`, which defaults to `1.8.219`. `-WhatIf` lists cases without creating receipts or sending a turn.

The runner uses a private indexed payout fixture for the fixed-answer, read-only edit request and Stop cases. The payout turn supplies the trail reload and the 120- and 80-column, light and dark checks. The per-conversation read-only override ends when the console closes. The runner compares saved settings before and after. The sub-agent case checks the advertised capability before changing the child limit through revision-checked settings.

Use `-Case 6A.3-edit` for the edit-permitting variant alone. It asks for one comment in the fictional payout module, checks the file change and its recorded edit, then restores the original bytes and verifies the fixture hash. For adapters that offer Ask before editing without Automatic, the runner grants one explicit approval for that exact file. The runner records the munarium edit as blocked by policy and checks its Git status, HEAD and full diffs before and after. Case 6A.6 checks the payout answer and terminal state in the live console frame. At each width and theme it pages through the reopened Trail and checks the rendered statement observation, qualified citation and terminal event. Its receipt records the native Trail status, event count and number of rendered pages. Trail disclosure can withhold the statement text. [Native Trail disclosure contract](../../crates/airk-core/src/workbench_records/READ_CONTRACT.md#disclosure-and-comparison)

The 6A summary reports whether the fixture set is absent, whether the catalog retains an index tombstone, and which source and data directories remain. It retains the native cleanup observations with the run. Check any remaining live entries before reusing the installation for another gate.

Keep `summary.md`, `summary.json`, `output-audit.json` and case receipts private under `temp/integrated-suite/agents/`. The receipts retain the exact client statuses, fixture hashes, console frames and PNGs, trail, observed process identities, and any model and usage fields exposed by the installed client. Check the case verdicts before using the summary for the release gate.

Each live turn writes `timing.json`. When the same turn's trail exposes an AIRK tool-call witness, `connection_setup_upper_bound_ms` measures from the console's confirmed Send submission to the first such witness. It includes client startup, agent work and tool processing. Without that witness there is no sample. The trail has no connection-close timestamp, so the receipt omits revocation timing.

Run the focused harness controls from the checkout with `python -B -m unittest discover -s scripts/integrated-suite -p test_agent_turn_suite.py -v`. With the Windows console dependencies, select `test_agent_turn_console.py` for the paging and process witness controls. Set `AIRK_TEST_BROWSER_FIXTURES=1` with a checked private Windows temporary root when running `node --test scripts/integrated-suite/browser-suite.test.mjs` to exercise the citation and recipe controls in Edge.

## Automated VSIX bootstrap and extension tests

Run sections 12 and 13 using the installed Windows VS Code build and the active, verified AIRK service. Supply `-Vsix` and `-VsixSha256` for the candidate. The VSIX version must match the installed service version. An explicit `-AllowVersionSkew` permits a diagnostic run and labels the version skew in its receipts.

For 12.6, supply `-PreviousVsix` and `-PreviousVsixSha256` from the previous candidate's packaging receipt. Both packages must contain the current install-record decoder, such as 1.8.218 and 1.8.219. The same private profile and installed service are used for both activations.

Use a ready munarium index that belongs to an index set. Case 13.1 creates its second index from a fictional Markdown file beneath `temp/integrated-suite/` and waits for its publication. The runner removes the temporary index and its setup-created index set through AIRK, then removes the source and data after auditing ownership. If setup or retirement cannot be verified, the runner retains the fixture with its native receipts.

Use PowerShell 7, Node 22 or newer, and Python 3.12 or newer. Run `npm ci` in `scripts/integrated-suite` before running the extension suite. Use the checked Windows execution procedure for the dependency install. [CONTRIBUTING.md](../../CONTRIBUTING.md#checked-windows-execution)

```powershell
Push-Location scripts/integrated-suite
try { npm ci --ignore-scripts } finally { Pop-Location }
pwsh -NoProfile -File scripts/integrated-suite/Invoke-ExtensionSuite.ps1 -Vsix $candidate -WhatIf
pwsh -NoProfile -File scripts/integrated-suite/Invoke-ExtensionSuite.ps1 -Vsix $candidate -VsixSha256 $candidateDigest -PreviousVsix $predecessor -PreviousVsixSha256 $predecessorDigest
```

The runner uses `@vscode/test-electron` for test windows. The Reload Window step uses the private driver in a persistent development window because VS Code exits when its test host shuts down for reload.

Each case creates a private profile below `temp/integrated-suite/editor-<time>/` and installs the VSIX with the selected editor's CLI. `-Case` selects particular case IDs. The runner captures each case's commands, native and editor observations, duration and available screenshots. `summary.md` and `summary.json` record verdicts. `output-audit.json` records the final output-owner audit and free space. Keep these receipts private.

Sections 12.3 and 13.9 stop and start the installed service. Run during a quiet service window. Section 13.8 changes the Search reranking setting and restores its original value. The note cases use uniquely identified, local Workbench review notes and preserve their receipts. The editor profiles disable AIRK's automatic MCP registration. The suite submits local reads and record operations, with no agent turn or paid call.

Case 12.4 requires `-Case 12.4 -AllowServiceRemoval` and an already empty AIRK installation slot. On this workstation, pass `-EmptySlotVsix` and `-EmptySlotVsixSha256` to the keep-data runner, which runs 12.4 after its working keep-data removal. Otherwise run it before creating real indexes or on a disposable Windows installation after separately removing the service there. The runner checks that the account pointer is absent before opening the editor. The empty release catalog and manual URL observers belong to the external test driver. Security review should confirm that only its isolated Test window can activate the bootstrap probes and that the production VSIX has no added test API.

## Keep-data removal, reinstall and copy-only setup

Run sections 9 and 15 after the non-removal checks. Reserve the per-user AIRK slot for the entire run. Close clients and quiesce source and service writers. The working AIRK must be a signed default-location Inno installation with a ready munarium index and a build already qualified for silent default keep under decision 77. Use its exact signed reinstall artifact and the registered uninstall DAT digest recorded during that qualification. The runner checks the DAT before it stops the service. Supply the reviewed signed Inno EXE and Windows portable ZIP for the candidate, along with their SHA-256 hashes and version. [Decision 77](../../docs/Workbench-v2/decisions.md) · [Test plan](../../docs/testing/integrated-suite.md#15-keep-data-uninstall-and-copy-only-setup-decision-77)

Budget the stopped working data and state copy, the candidate install, up to two extracted portable payloads in one case, retained roots from the preceding fixture until their native owner is archived, native recovery payloads, service scratch and caches, and retained receipts. Set `$reservedGiB` from that peak budget. Set `$floorGiB` from the approved free-space floor for the workstation. Record both in the Workbench ledger before running.

From the repository root, preview the cases and run the focused harness checks.

```powershell
pwsh -NoProfile -File scripts/integrated-suite/Test-KeepDataSuite.ps1
./scripts/integrated-suite/Invoke-KeepDataSuite.ps1 -Section 9,15 -DisplaceWorkingInstall -WhatIf | ConvertTo-Json -Depth 10
```

Run the suite in the same interactive PowerShell 7 session after setting the variables from the reviewed receipts and disk reservation.

```powershell
$inputs = @{
    Section = @(9, 15)
    DisplaceWorkingInstall = $true
    InstallerPath = $candidateInstaller
    InstallerSha256 = $candidateInstallerDigest
    CandidateVersion = $candidateVersion
    PortableZip = $candidatePortableZip
    PortableSha256 = $candidatePortableDigest
    WorkingInstallerPath = $workingInstaller
    WorkingInstallerSha256 = $workingInstallerDigest
    WorkingUninstallerDatSha256 = $qualifiedWorkingUninstallDatDigest
    Munarium = 'D:\code\github\munarium'
    ReserveGiB = $reservedGiB
    FreeFloorGiB = $floorGiB
}
./scripts/integrated-suite/Invoke-KeepDataSuite.ps1 @inputs
```

1. The runner records the working installation, captures the munarium catalog and search state, stops the service, and makes a byte-verified copy of the stopped index and state below a unique LocalAppData run root.
2. It runs the working uninstaller silently with default keep. It checks that the program, login registration and PATH entry are gone and that the stopped index data still matches the copy.
3. It runs the selected cases serially. Each seeds its own disposable install root or portable folder and indexes two invented source files below `temp/integrated-suite/`. For GUI uninstall choose **Keep my indexes and settings (recommended)**. For GUI setup keep the supplied locations and continue without reset consent. The runner applies both purge flags only to disposable fixture data.
4. It reinstalls the exact working artifact in the original locations. It reads the adopted index immediately and compares the catalog revision, publication, file count, generation, vectors, saved settings and the ordered results of two lexical queries. It also verifies the working binary hashes, PATH and login registration.

Use `-Case` for an individual journey, for example `-Section 15 -Case 15.3`. Selecting 9.2 or 9.4 includes the preceding uninstall. Selecting 15.4 or 15.10 runs both variants. Live selections still require `-DisplaceWorkingInstall` and restore the working build.

`summary.json` and the case snapshots are under `temp/integrated-suite/keep-data-<id>/`. When the service is absent, the receipt gives the offline data census or purge observation and marks the live counters and search unavailable. Save screenshots from the GUI rows in that run directory. The successful run reclaims its disposable LocalAppData copies after the owning operations settle. Retain native recovery receipts and the test evidence.

A case failure stops new cases. The runner attempts restoration once the slot is clear, including a keep-only removal of a verified settled fixture if needed. If setup or removal is unresolved, follow the logged original native recovery operation first. Keep the working data at its original roots and retain the backup named in `working-copy.json`. After the slot settles, use the exact working installer and original roots from `working-installation.json`. The `working-restore` command receipt gives the attempted arguments when available. Confirm the recovered working index against `working-before.json` before disposing of the copy.

## In-place upgrade

Run section 10 in a disposable Windows installation where the same user's
active Inno registration and native install pointer already name the fixture.
The fixture must use a separate root under LocalAppData and contain a ready
munarium index built by 1.8.217. Freeze the source checkout and use the newer
signed installer and its SHA-256 from the reviewed build receipt.

```powershell
.\scripts\integrated-suite\Invoke-IntegratedSuite.ps1 -Section 10 `
    -UpgradeFixtureRoot $fixtureRoot -UpgradeVersion 1.8.218 `
    -InstallerPath $newInstaller -InstallerSha256 $newSha256
```

The runner captures the installed pair, locations, library and munarium
readiness before setup. It installs headless using those same locations and
compares the full library and ordered search result afterward. The receipt
keeps the raw outputs and setup log. See [section 10](../../docs/testing/integrated-suite.md#10-in-place-upgrade).

To upgrade the working default installation instead of a fixture, replace
`-UpgradeFixtureRoot` with `-UpgradeInstalled` and set `-Version` to the
installed baseline, as in step G1 of the [gate runbook](#gate-runbook-for-18220).
`-Version` also selects the installed version that sections 1–4 and 8 expect;
it defaults to 1.8.217.

## Receipts

`-ReceiptDir` defaults to a new timestamped folder below `temp/integrated-suite/`. The optional override must also name a fresh directory below that root. Each executed CLI check writes its argv, working directory, exit code, elapsed milliseconds, verdict and reason, plus separate UTF-8 stdout and stderr. The summaries are `summary.json` and `summary.md`. A failed assertion exits nonzero. The two-hour index observation budget and 15-second interval can be selected with `-ReadinessSeconds` and `-PollSeconds`. The readiness receipt measures elapsed time from before the setup draft on a fresh index. A resumed run records how long it took to observe readiness, with the original build timings left unset. The runner polls `airk index status` and stops after a failed sample. Section 3.3 separately verifies the typed `airk progress` refusal for the catalog index.

Retain screenshots and the receipts for the original operation on a failure. Report completion, qualified checks, failures and skips in the existing [Workbench ledger](../../docs/Workbench-v2/ledger.md). Keep evidence and fixture files private. This suite's source-only validation does not establish installed results.

### Decision 80 private Windows ACP qualification

Build the debug i4_console example via airkctl test-support and select it with
AIRK_TEST_I4_CONSOLE. Run the ignored decision_80_real_full_access_acp case
from airk-cli combined_reads with test-i4-fixture. Set AIRK_TEST_D80_ADAPTER
to grok or agy. AIRK_TEST_D80_SCENARIO selects separate, read, stop,
read-stop, read-revoke, discovery or discovery-compare. The separate scenario
submits up to two subscription prompts. Each read or Stop scenario submits at
most one. Read-revoke waits for natural completion, checks the cited Trail
read and replays it with the copied locator while the console owner is still
open. It requires a missing Windows pipe and zero response bytes from the
relay. The witness checks the private owner subprocess before keeping a
locator in memory. The Windows console regression is python -B -m unittest
discover -s scripts/integrated-suite -p test_agent_turn_console.py.
Discovery holds the prompt in the verified debug fixture and exercises the
real ACP setup without submitting a provider prompt.
For Antigravity, discovery-compare holds both prompts and compares an empty
MCP server list with the real AIRK stdio descriptor in the same I4 fixture.
It records the actual stdin write, session reply, setup timeout and bridge
outcomes for each run. Record the batch ceiling beforehand.
The case uses the existing I4 private install
and fictional index. It acknowledges Full access only in that private
installation and uses the selected vendor's existing Windows sign-in.
The retained native test log reports the guarded bridge, catalog listing,
read, Trail and typed Stop outcome. The debug fixture records a fixed
observation when the actual bridge relays tools/list. For a correlated ACP
prompt error, it reports the numeric code and a fixed error class. It also
retains timing and the method and direction of the most recent correlated
initialize, session/new and session/prompt frames. The console exchange and
observation file live inside the disposable fixture.
