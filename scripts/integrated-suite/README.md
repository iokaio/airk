<!-- SPDX-License-Identifier: Apache-2.0 -->
# Installed AIRK qualification

Run the installed suite on a disposable Windows installation with the candidate, predecessor and digests named by the coordinator. The suite document contains the numbered cases, acceptance criteria, inventory and evidence limits. [Qualification map](../../docs/development/testing/integrated-suite.md)

## Before running

Use the same verified Windows human and the checked execution procedure. Reserve the peak space for each install, backup, index and output on its destination volume. Keep the setup receipts for the isolated predecessor and candidate. A separate installation directory alone cannot isolate the per-user registration. The working installation, its catalog and the owner's editor profile are outside this gate. [Execution and validation](../../CONTRIBUTING.md#checked-windows-execution)

Pass the seed’s absolute CLI path with -Airk and the ID from its setup receipt with -DisposableInstallId to each PowerShell runner. Each live runner matches the registered program, record digest and CLI version response before it writes. The seed’s program, data/indexes, state/service, cache/service and logs/service directories share one disposable root. A working installation in the per-user slot prevents the run. The coordinator provisions the fixture slot in an isolated Windows environment. Installer tests change that environment’s HKCU registration, service task and user PATH.

Run the stable native 3.4 and 4.3 observations while catalog writers are idle. These cases compare exact publication and catalog identities. The concurrent mutation and read check is 4.9.

Prepare the pinned Node dependencies under this directory and a Python environment with pywin32, pywinpty, pyte, Pillow and psutil. Browser sign-in uses a matching test-support CLI. Supply the installed shipping CLI separately. The desktop cases use private browser or editor profiles. The agent cases need the subscription CLIs, a signed-in adapter and the supported permission modes reported by that adapter.

## Installed candidate gate

| Driver | Inputs and observations |
| --- | --- |
| `Invoke-IntegratedSuite.ps1` | Sections 1–4, 8 and 10. Set `-Version` and `-PredecessorVersion` explicitly. Section 10 takes the predecessor as `-Version`, the new version as `-UpgradeVersion`, the signed installer with its digest and the reviewed payload-inventory digest. Supply `-DisposableInstallId` from the predecessor receipt when replacing an existing installation. For section 8 supply the current fixture install ID. |
| `Invoke-BrowserSuite.ps1` | Set `-Airk`, `-SignInAirk`, `-ExpectedServiceVersion`, `-Python` and `-Edge <path to msedge.exe>`. Use quoted case IDs. Cases 5.1–5.13 and 6.1–6.14 drive Admin, browser Workbench and console. Case 4.9 observes concurrent reads and native service logs. Case 6.11 checks the Local records download and a native v3 round trip on the same disposable project. |
| `Invoke-AgentTurnSuite.ps1` | Set `-Version` and `-Python`. When using `-IncludeWeb`, pass both `-SignInAirk` and `-Edge <path to msedge.exe>`. The default adapter matrix includes Claude Code, Codex, Copilot, Grok and Antigravity. The payout workspace belongs to the fixture. Preserve the capture, grant, turn, tool-event and settlement receipts. |
| `Invoke-ExtensionSuite.ps1` | Supply the candidate VSIX and SHA-256, matching installed service version and, for upgrade coverage, the previous VSIX and digest. Cases 13.1–13.20 use private user data and extensions. Case 13.18 opens a fresh folder and requires the Restricted Mode indicator without a prompt. Record [13.12](vscode-extension.md#1312-browser-import-handoff) in the operator checklist. |
| `installed-fidelity.py` | Run the comparator in `scripts/ui-review` with `--browser`, `--editor` and a fresh `--output` after capture. Its pairs and measured differences await coordinator and owner review. |
| `capture.py` | Generate four privacy-checked PNGs using the release screenshot runner. [Capture inputs and output filenames](../release-screenshots/README.md) |

Browser cases 6.13 and 6.14 cover removal of a folder from a disposable project and sign-out across two tabs in one guarded session. The first case uses two private indexes. The second opens indexed project text without starting an agent.

Editor cases 13.19 and 13.20 cover the two-project Can read review and the Connect Coding Agent confirmation. Both use disposable fixtures. Before confirming 13.20, the runner checks the installed command's reported targets inside the case workspace and private agent home. Cancel must preserve the bytes of both files. Case 13.16 also checks two windows on one private profile in a separate step.

Run clean and forced exits separately. For a clean observation run 8.5 with 8.6 skipped, then 5.13 and 13.17 against that receipt with `-ExitMode clean -ExitReceipt <directory>`. Repeat for 8.6 and `forced`, skipping 8.5. Skip the other section 8 lifecycle operations when collecting each observation. The replacement instance must still be live when the dependent surfaces read it. Run `node scripts/integrated-suite/previous-exit.cjs <clean-browser-run> <clean-editor-run> <forced-browser-run> <forced-editor-run>` to produce the combined gate summary. It requires all four passing receipts and matches both surfaces to each replacement.

For the 1.8.232 rerun, the coordinator's private desktop lane allows visible windows, including two simultaneous private VS Code windows for 13.16 and the graphical installer journeys 15.1 and 15.4-gui.

## Keep-data removal, reinstall and copy-only setup

`Invoke-KeepDataSuite.ps1` runs sections 9 and 15 against its own predecessor in the isolated per-user slot. It requires the matching `-DisposableInstallId`, installer and portable digests, the registered non-default Inno seed’s -SeedUninstallerDatSha256 and a measured space reservation. Case 12.4 runs during the empty-slot interval when supplied with the candidate VSIX and digest. Preserve the baseline and post-adoption read controls through verified teardown.

## Receipts

Retain the run-specific summaries, typed refusals, original raw read and service outputs, and cleanup observations in the private artifact root. A `-WhatIf` plan exercises argument selection only. An installed verdict requires execution with the reviewed artifact identities.
