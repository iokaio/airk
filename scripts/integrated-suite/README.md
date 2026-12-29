<!-- SPDX-License-Identifier: Apache-2.0 -->
# Installed AIRK qualification

Run the installed suite on a disposable Windows installation with the candidate, predecessor and digests named by the coordinator. The suite document contains the numbered cases, acceptance criteria, inventory and evidence limits. [Qualification map](../../docs/development/testing/integrated-suite.md)

## Before running

Use the same verified Windows human and the checked execution procedure. Reserve the peak space for each install, backup, index and output on its destination volume. Keep the setup receipts for the isolated predecessor and candidate. A separate installation directory alone cannot isolate the per-user registration. The working installation, its catalog and the owner's editor profile are outside this gate. [Execution and validation](../../CONTRIBUTING.md#checked-windows-execution)

Pass the seed’s absolute CLI path with -Airk and the ID from its setup receipt with -DisposableInstallId to each PowerShell runner. Each live runner matches the registered program, record digest and CLI version response before it writes. The seed’s program and storage folders share one disposable root. [`artifact-contracts.json`](../artifact-contracts.json) names the commands and the storage folders of each build. A working installation in the per-user slot prevents the run. The coordinator provisions the fixture slot in an isolated Windows environment. Installer tests change that environment’s HKCU registration, service task and user PATH.

Setup and removal also need proof that the suite created the seed. An install ID and the right folders do not prove it, because every installation has them. Section 10, case 1.3 and the keep-data runner refuse a live run without `-SeedReceipt`. They check the receipt at the start and again directly before Setup or the uninstaller runs. Write the receipt when you create the seed. The first call needs an empty per-user slot and an unused folder, and the last call refuses an installation in another folder.

```powershell
. scripts/dev/assert-human-execution.ps1
. scripts/integrated-suite/SuiteBinding.ps1
$null = Assert-AirkHumanExecution $humanSid
$start = Start-SeedCreation $env:LOCALAPPDATA $seedRoot $signedInstaller
Start-Process $signedInstaller -Wait -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/SP-',"/DIR=`"$seedRoot\program`"","/DATA=`"$seedRoot`"","/CACHE=`"$seedRoot`""
Save-SeedReceipt $start $env:LOCALAPPDATA $seedReceipt
```

The receipt stays valid after a repair or replacement, because both keep the install ID and the root. After a removal, create a new seed.

Run 4.8 and 4.9 while catalog writers are idle. They compare exact publications. Case 4.9 runs an installed expression search, corrects a qualifier and checks a cited line and page two in the CLI and signed-in browser. Its receipts omit the expression and correction text.

Prepare the pinned Node dependencies under this directory and a Python environment with pywin32, pywinpty, pyte, Pillow and psutil. Browser sign-in uses a matching test-support CLI. Supply the installed shipping CLI separately. The desktop cases use private browser or editor profiles.

## Installed candidate gate

| Driver | Inputs and observations |
| --- | --- |
| `Invoke-IntegratedSuite.ps1` | Sections 1–4, 8 and 10. Set `-Version` and `-PredecessorVersion` explicitly. These sections need AIRK 1.10 or later. Section 10 replaces a 1.9 predecessor. It stops the predecessor, records its store with `store_census.py` and compares the files afterwards. It takes the predecessor as `-Version`, the new version as `-UpgradeVersion`, the signed installer with its digest and the reviewed payload-inventory digest. Supply `-DisposableInstallId` from the predecessor receipt when replacing an existing installation. For section 8 supply the current fixture install ID. |
| `../ui-review/browser-journey.mjs` | The browser checks are one journey through the Workbench, Admin and Help against a private service. The [review README](../ui-review/README.md) gives the command. |
| `Invoke-ExtensionSuite.ps1` | Supply the candidate VSIX and its SHA-256. The cases `setup` and `update` need nothing else. `views`, `investigation`, `search-expression`, `map-change` and `upgrade` also need `-Airk`, `-DisposableInstallId` and `-Journey`, and `upgrade` the VSIX of an earlier release with its digest. [Cases and inputs](vscode-extension.md) |
| `capture.py` | Generate three privacy-checked PNGs using the release screenshot runner. [Capture inputs and output filenames](../release-screenshots/README.md) |


Run clean and forced exits separately. For a clean observation run 8.5 with 8.6 skipped. Repeat for 8.6 and `forced`, skipping 8.5. Skip the other section 8 lifecycle operations when collecting each observation.

For the 1.8.232 rerun, the coordinator's private desktop lane allows visible windows, including private VS Code windows and the graphical installer journeys 15.1 and 15.4-gui.

## Keep-data removal and reinstall

`Invoke-KeepDataSuite.ps1` runs the managed Inno keep/reinstall and removal cases with a suite-owned seed. Supply `-DisposableInstallId`, the signed installer and digest, the registered non-default seed’s `-SeedUninstallerDatSha256` and a measured space reservation. With a signed version from 1.9.204, 9.2 and both 15.4 cases require reuse and verify cited searches, a saved keep-running off and no new index request. The searches before and after a refusal or reinstall must have equal replies. Only `checked_unix_ms` of an entry in `data.folders` may differ, and only for a folder that is not `current`, where it is the time of the report. Case 9.2 removes a running service and requires Setup to start the reused one; the 15.4 cases stop it first and require Setup to leave it stopped. The sign-in choice stays at its default in these cases, so they do not prove that it is kept. For 15.4-gui wait on Finish until the runner records the visible confirmation. Case 15.10-inno requires fresh storage without an index request, an explanation in the setup result and unchanged old data and state. Use `../check-package-installs.py` for the extracted portable copies, which have no registered setup or adoption step.

`Test-SuiteBinding.ps1` and `Test-KeepDataSuite.ps1` check both runners without an installation. Each check that decides a verdict also has wrong replies that it must refuse. `python -B -m unittest scripts.tests.test_store_census scripts.tests.test_compare_reads scripts.tests.test_keep_data_evidence` does the same for the Python helpers.

The release capture uses `resize-editor-window.ps1` to size the visible private VS Code window. The driver passes the PID it launched and the requested width and height. The helper verifies that the window belongs to that process before resizing it.

## Receipts

Retain the run-specific summaries, typed refusals, original raw read and service outputs, and cleanup observations in the private artifact root. A `-WhatIf` plan exercises argument selection only. An installed verdict requires execution with the reviewed artifact identities.

### W0 recovery evidence

Run `recovery-census.py` as the verified human from the checkout. It reads
native LocalAppData and writes only to new paths in the private run records.
Use the Windows ownership guard on the evidence parent and audit the resulting
files. The script pins each opened directory, does not follow junctions,
symlinks or other reparse points, and refuses outputs in the recovery or
installation-pointer trees. It reports links by name. Copying refuses a link
or special entry, rather than guessing what to back up.

```powershell
$local = [Environment]::GetFolderPath('LocalApplicationData')
python -B scripts/integrated-suite/recovery-census.py --local $local list --dry-run $dryRunLog --out "$evidence/before.json"
python -B scripts/integrated-suite/recovery-census.py --local $local copy --before "$evidence/before.json" --out "$evidence/small-files"
```

Use the full, read-only Rust census log for the forecast. The collector
checks the names, folder sizes, and the settled active owner. It lists the
files under `AIRK/install-pointer`, including history, removal operations,
and the current pointer. The backup copies regular files up to 4 MiB and
excludes `.exe`, `.dll`, and `.dat` regardless of case. It reads back each
copy and records SHA-256. Skipped programs still have size and timestamps in
the list. The backup directory must be new.

Rerun `list` to a new file immediately before opening Setup, with the desktop
checked for running installers. Cancel at review unless it offers Upgrade and
the recorded locations. Record the action and five locations you observed.
Record the exact Inno temporary helper path while the wrapper runs. After
Setup exits, capture actual JSON and process exit codes from
`airk doctor --json` and `airk service status --json`, then run:

```powershell
python -B scripts/integrated-suite/recovery-census.py --local $local list --after --dry-run $dryRunLog --out "$evidence/after.json"
python -B scripts/integrated-suite/recovery-census.py --local $local compare --before "$evidence/before.json" --after "$evidence/after.json" --backup "$evidence/small-files/backup.json" --observations "$evidence/observations.json" --setup-log "$evidence/setup.log"
```

In `observations.json`, put `review_action` (the wizard's action in lower
case), `review_locations` (the observed `program`, `data`, `state`,
`cache`, and `logs` paths), integer `doctor_exit` and
`service_status_exit`, and the `temporary_helper_paths` array of absolute
`airk-setup.exe` paths observed during Setup. `compare` uses those paths
and the actual log to check for an unexplained remaining current image. It
also checks the forecast folder by folder, checks retained small files
against backup digests, checks skipped file sizes and timestamps, and
verifies history and removal operations. The exit status reports a stop
condition. It launches no product binary. Temporary-folder tests are in
`scripts/tests/test_recovery_census.py`.
