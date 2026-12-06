<!-- SPDX-License-Identifier: Apache-2.0 -->
# Integrated installed test suite

Use this suite to qualify signed Windows AIRK 1.8.217 against the actual installation and an index of munarium. It reads the source repository, uses the installed local service, and retains evidence for the [integrated test plan](../../docs/testing/integrated-suite.md).

The CLI sections create indexes and fixtures, change and restore Search scoring, and stop and start the service when selected. Sections 9 and 15 use the separate [keep-data runner](#keep-data-removal-reinstall-and-copy-only-setup) with a disposable install for each fixture journey. Removal requires explicit consent. The separate section 6A runner sends subscription-backed Workbench turns and tests one reversible working-tree edit when the Windows execution guard permits it.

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

Run the next sections in order. Section 2 expects a clean catalog. Section 3 verifies an existing munarium catalog entry against the requested root before resuming. On a fresh catalog it previews the index and checks that storage is separate from the source before applying. The duplicate-setup check still requires a typed refusal. With `-Interactive` the operator reviews the draft and types `APPLY`. The default source is `D:\code\github\munarium`. If that checkout has moved, pass `-RepoRoot` and confirm the queries and file locations still apply. Section 4.7 reuses the owned `airk-smoke` root if it still exists. If its catalog name is taken and its source is gone, the runner checks the typed refusal and creates a uniquely named smoke index. Each run uses its own two-member index set. Keep the root reported as `smoke_root` for the Admin and VS Code checks. Use `-Section 4 -ReadOnly` to repeat the read checks with the existing settings and indexes. To repeat only 4.1 and 4.2, add `-Skip 4.3,4.4,4.5,4.8`. A writable run verifies the typed Related refusal when the setting starts disabled, enables Related for the read and restores the original setting. A read-only run records the refusal and skips the enabled read.

```powershell
.\scripts\integrated-suite\Invoke-IntegratedSuite.ps1 -Section 2,3,4 -Interactive -AdminDebugPort $edgePort
.\scripts\integrated-suite\Invoke-IntegratedSuite.ps1 -Section 8
```

Before section 4.8, start an operator-owned Microsoft Edge window with a loopback debugging port. Open the Admin overview in the same Edge profile through `airk open --page overview`. A profile selected to handle external links can be used when Edge requires a dedicated `--user-data-dir` for DevTools. Confirm that the signed-in page belongs to that instance. Keep the debugging socket local and close it with Edge when the checks end.

```powershell
$edgePort = 9222
$edge = 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'
& $edge "--remote-debugging-port=$edgePort" '--remote-debugging-address=127.0.0.1' 'about:blank'
$bookmark = airk admin url --page overview --output json | ConvertFrom-Json
airk open --page overview
$origin = ([uri]$bookmark.url).GetLeftPart('Authority')
```

Pass `-AdminDebugPort` for the authenticated I3 comparison in section 4.8. It uses the signed-in tab and compares the complete envelope with the CLI and the real MCP `tools/call` reply using the repository's `http_fixture.parity_envelope`. The raw packets remain available if a difference survives that comparison.

Section 8.3 requires a separate observed login or verified Task Scheduler simulation. Record the current service instance and the AIRK task history, sign out and back in, then capture `airk service health --output json` and the task execution history in the new session. Match the new service process to the task and the same verified installation. A service already running before the task is insufficient. Run the other lifecycle tests before signing out.

## Admin, Workbench and VS Code

**Section 5.** Keep the signed-in Edge debugging window from section 4.8. Set `$installReceipts` to the section 1 run folder and `$smokeName` to `smoke_name` from the section 4 summary. From the checkout, capture the two CLI controls with the same lexical search options that the Admin page uses by default. Save these in the private Admin receipt folder along with the three section 1 controls. Use a fresh empty folder under the suite's scratch area for the canceled setup review.

```powershell
# Use the checked Windows execution procedure to create these fresh paths first.
$adminReceipts = Join-Path $PWD 'temp/integrated-suite/admin'
$cancelRoot = Join-Path $env:TEMP 'airk-integrated-admin-review'
$source = 'D:\code\github\munarium'
Push-Location $source
try {
    airk search pin_matrix_root --mode lexical --limit 10 --output json |
        Set-Content -LiteralPath (Join-Path $adminReceipts 'admin-search-identifier.stdout.txt') -Encoding utf8
    airk search MUNARIUM_MATRIX_PIN_ROOT --mode lexical --limit 10 --output json |
        Set-Content -LiteralPath (Join-Path $adminReceipts 'admin-search-config.stdout.txt') -Encoding utf8
} finally { Pop-Location }
Copy-Item -LiteralPath (Join-Path $installReceipts '1.5-health.stdout.txt'),
    (Join-Path $installReceipts '1.5-status.stdout.txt'),
    (Join-Path $installReceipts '1.5-inventory.stdout.txt') -Destination $adminReceipts
node scripts/integrated-suite/edge-admin.mjs pages $origin $edgePort $adminReceipts $adminReceipts $cancelRoot $smokeName
```

Save the script's stdout, stderr and exit code with its PNGs. A changed service instance invalidates the dashboard comparison, so take the CLI controls against the same service lifetime. The Admin scoring page in the landed source displays status and directs changes to CLI or VS Code. The harness records Admin scoring status and skips the unavailable page toggle in 5.4. The CLI checks exercise both settings.

**Section 6.** Use the [Workbench runbook](workbench.md) for the two console sizes, browser, client inventory and four previews.

**Section 7.** Use the [VS Code runbook](vscode-extension.md) for the private extension profile and the installed service checks.

## Automated Workbench agent turns

Run section 6A against the installed service from the interactive Windows account. Use Python with `pywin32`, `psutil`, `Pillow`, `pywinpty==3.0.2` and `pyte==0.8.2`. The runner combines Win32 cell reads with an independent ConPTY capture and checks text agreement before producing a PNG.

```powershell
./scripts/integrated-suite/Invoke-AgentTurnSuite.ps1 -WhatIf -IncludeWeb
./scripts/integrated-suite/Invoke-AgentTurnSuite.ps1 -Agent claude,codex -Case 6A.1,6A.2,6A.6
./scripts/integrated-suite/Invoke-AgentTurnSuite.ps1 -IncludeWeb
```

With no selectors, the runner checks all five adapter entries and selects 6A.1 through 6A.6. It runs adapters AIRK marks available, records each picker label, and keeps exact authentication refusals as skips. `-IncludeWeb` adds 6A.7, which reports `PENDING` until the private Edge sign-in and evidence helper is integrated. The installed pair must match `-Version`, which defaults to `1.8.219`. `-WhatIf` lists cases without creating receipts or sending a turn.

The runner uses a private indexed payout fixture for the fixed-answer, read-only edit request and Stop cases. The payout turn supplies the trail reload and the 120- and 80-column, light and dark checks. The per-conversation read-only override ends when the console closes. The runner compares saved settings before and after. The sub-agent case checks the advertised capability before changing the child limit through revision-checked settings.

Use `-Case 6A.3-edit` for the edit-permitting variant alone. It asks for one comment in the fictional payout module, checks the file change and its recorded edit, then restores the original bytes and verifies the fixture hash. For adapters that offer Ask before editing without Automatic, the runner grants one explicit approval for that exact file. The runner records the munarium edit as blocked by policy and checks its Git status, HEAD and full diffs before and after. The 6A.6 receipt records the actual Trail response and event count at each width and theme.

Keep `summary.md`, `summary.json`, `output-audit.json` and case receipts private under `temp/integrated-suite/agents/`. The receipts retain the exact client statuses, fixture hashes, console frames and PNGs, trail, observed process identities, and any model and usage fields exposed by the installed client. Check the case verdicts before using the summary for the release gate.

Run the focused harness controls from the checkout with `python -B -m unittest discover -s scripts/integrated-suite -p test_agent_turn_suite.py -v`.

## Automated VSIX bootstrap and extension tests

Run sections 12 and 13 using the installed Windows VS Code build and the active, verified AIRK service. Supply `-Vsix` and `-VsixSha256` for the candidate. The VSIX version must match the installed service version. An explicit `-AllowVersionSkew` permits a diagnostic run and labels the version skew in its receipts.

For 12.6, supply `-PreviousVsix` and `-PreviousVsixSha256` from the previous candidate's packaging receipt. Both packages must contain the current install-record decoder, such as 1.8.218 and 1.8.219. The same private profile and installed service are used for both activations.

Use a ready munarium index that belongs to an index set. Case 13.1 uses the ready index specified by `-SecondIndexedFolder` or selects a ready index from the installed catalog. When no second ready index exists, it creates one from a fictional Markdown file beneath `temp/integrated-suite/` and waits for its publication. The runner removes the temporary index and its setup-created index set through AIRK, then removes the source and data after auditing ownership. If setup or retirement cannot be verified, the runner retains the fixture with its native receipts.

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

Case 12.4 requires `-Case 12.4 -AllowServiceRemoval` and an already empty AIRK installation slot. Run it before creating real indexes or on a disposable Windows installation after separately removing the service there. The runner checks that the account pointer is absent before opening the editor. The empty release catalog and manual URL observers belong to the external test driver. Security review should confirm that only its isolated Test window can activate the bootstrap probes and that the production VSIX has no added test API.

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

## Receipts

`-ReceiptDir` defaults to a new timestamped folder below `temp/integrated-suite/`. The optional override must also name a fresh directory below that root. Each executed CLI check writes its argv, working directory, exit code, elapsed milliseconds, verdict and reason, plus separate UTF-8 stdout and stderr. The summaries are `summary.json` and `summary.md`. A failed assertion exits nonzero. The two-hour index observation budget and 15-second interval can be selected with `-ReadinessSeconds` and `-PollSeconds`. The readiness receipt measures elapsed time from before the setup draft on a fresh index. A resumed run records how long it took to observe readiness, with the original build timings left unset. The runner polls `airk index status` and stops after a failed sample. Section 3.3 separately verifies the typed `airk progress` refusal for the catalog index.

Retain screenshots and the receipts for the original operation on a failure. Report completion, qualified checks, failures and skips in the existing [Workbench ledger](../../docs/Workbench-v2/ledger.md). Keep evidence and fixture files private. This suite's source-only validation does not establish installed results.
