# Standalone upgrade rehearsal

Run these checks on a reviewed disposable installation. The rehearsal upgrades the published 1.9.0 installation to the version in the candidate checkout. The Python controls use generated files and fake packages. They do not prove an installed upgrade.

## Release inputs

Use the standalone assets from the [published 1.9.0 release](https://github.com/iokaio/airk/releases/tag/v1.9.0). GitHub's per-asset digests agree with the release's [SHA256SUMS](https://github.com/iokaio/airk/releases/download/v1.9.0/SHA256SUMS), whose SHA-256 is `071cd421384df8c665ed4ddcf5bc5f5ec99f3e565dc411cba609d09160107d33`.

| Platform | Published 1.9.0 package | SHA-256 |
| --- | --- | --- |
| Windows x64 | [EXE](https://github.com/iokaio/airk/releases/download/v1.9.0/airk-1.9.0-x86_64-pc-windows-msvc-installer.exe) | `16270116f971d2a1dee1ce9de18e9dc197cd35d0e5bc446e78f7196a463160f9` |
| Linux x86-64 | [tar.gz](https://github.com/iokaio/airk/releases/download/v1.9.0/airk-1.9.0-x86_64-unknown-linux-gnu-installer.tar.gz) | `3d39141562967e9ed17d3f30897f9a4c9129425cfca8b1d1425579dbca853ba1` |
| Mac Neo / Apple silicon | [DMG](https://github.com/iokaio/airk/releases/download/v1.9.0/airk-1.9.0-aarch64-apple-darwin-installer.dmg) | `a0271e8d56b633590b6b72738082e82f64ce3ae4a37fa9e9714ab39c04509230` |
| Intel macOS, if separately scheduled | [DMG](https://github.com/iokaio/airk/releases/download/v1.9.0/airk-1.9.0-x86_64-apple-darwin-installer.dmg) | `7fc89b212e11208ba0a74caed22b021fd9ab3e87c61bc36d59dd9db06094da42` |

Download the appropriate asset into an owner-controlled ignored folder. For example, `gh release download v1.9.0 -R iokaio/airk --pattern '<exact asset name>' --dir artifacts/rehearsal-inputs`. The preflight hashes both local packages before making changes and pins the predecessor to the platform digest above. Supply the reviewed candidate package and its independently recorded SHA-256, alongside its source commit and signing or attestation receipt. Run from the commit used to build that package. The runner and the failed-start check both require the version recorded in `packages/admin/package.json`, which the release checks match against Cargo.

## Run

Use Python 3.9 or later. On Linux, Python must provide the standard-library tar extraction safety filter. Use Python 3.13 or later for the Windows settings guard. Create the checkout's ignored `artifacts/` directory under checked ownership. Run `preflight` first. It reads free space, execution identity, required tools, the fixed native pointer, standard installation locations, AIRK processes and login registrations. The reservation adds eight times the compressed package bytes to the operator's floor. Account for all volumes and concurrent jobs separately.

Name the Windows PC and each Unix host explicitly. On Windows use the verified interactive human account. On Linux use the owner's named WSL 2 distribution with a working systemd user session and a private checkout on its Linux filesystem. The probe matches `WSL_DISTRO_NAME` exactly and verifies the effective UID against the registered non-root default UID in the logged-in Windows human's own distribution registration. A reviewed Linux VM or container with a real user session and systemd remains an alternative. On the Mac Neo verify the SSH UID against `/dev/console` before each batch and use the same logged-in person without `sudo`. The Mac Neo refuses an existing installation.

Existing AIRK or unknown retained integration is refused by default. The rehearsal replaces or purges only an installation that one of its own runs created. On this PC or the named WSL distribution, `--remove-existing-program ABSOLUTE_RECORDED_PROGRAM --created-by RUN` selects the installation that run `RUN` left behind. The receipt of that run must record the same human, install pointer, install ID and five folders. The five folders must be exactly those that run `RUN` named to the installer, and no part of their paths may be a link. An installation without such a receipt is never touched, also when its path is named. Remove a real installation with its own uninstaller. Read-only preflight displays the creating run, the version, install ID, five roots and exact native purge command. Supply one `--settings-baseline ABSOLUTE_ROOT RUN` argument for each reviewed settings root on both `preflight` and `run`. AIRK checks each named baseline against its root and the current files before accepting the plan and again immediately before invoking the uninstaller. After the original uninstaller settles, the runner records its result and pauses for the settings comparison before installing 1.9.0. Keep the distribution, source folders, other applications and unrelated files. Teardown always uses the native scope of the recorded AIRK installation.

Before purging a recorded installation, follow [Protect agent settings](../user-scenarios/README.md#protect-agent-settings-for-a-11-to-a-13) for every Claude Code, Codex and Copilot settings file that AIRK's hook remover may touch. In WSL run the Unix form of the guard from that same named distribution against its Unix user and project settings. When the rehearsal pauses, compare the settings with the private pre-removal record. Review and restore unexpected changes and confirm the final comparison before continuing. Before cleanup, record fresh baselines and supply the same kind of root and run pairs. List the settings paths AIRK may change, including paths that do not yet exist. The runner reads only the named baselines and the files they list.

Append the purge and settings options to both platform commands as applicable.

```powershell
$settings = @('--settings-baseline','ABSOLUTE_USER_ROOT','remove-user','--settings-baseline','ABSOLUTE_PROJECT_ROOT','remove-project')
python -B scripts/upgrade-rehearsal/rehearse.py preflight @journey --remove-existing-program "$recordedProgram" --created-by "$earlierRun" @settings
python -B scripts/upgrade-rehearsal/rehearse.py run @journey --remove-existing-program "$recordedProgram" --created-by "$earlierRun" @settings
```

```sh
set -- "$@" --remove-existing-program "$recorded_program" --created-by "$earlier_run" \
  --settings-baseline /ABSOLUTE/USER_ROOT remove-user --settings-baseline /ABSOLUTE/PROJECT_ROOT remove-project
python3 -B scripts/upgrade-rehearsal/rehearse.py preflight "$@"
python3 -B scripts/upgrade-rehearsal/rehearse.py run "$@"
```

When an earlier run stopped after it installed 1.9.0 on the Windows or Linux target, `--existing-program ABSOLUTE_RECORDED_PROGRAM --created-by RUN` uses that predecessor and skips the initial install. The new receipt names the earlier run, and cleanup checks both receipts.

Replace the uppercase placeholders with the reviewed inputs. Use the same arguments for `preflight` and `run`. Use a new `--name` for each case. Run it as the verified human. Close clients attached to the disposable fixture before upgrading.

**Windows, PowerShell 7 on this PC**

```powershell
$journey = @('--name','win-normal','--disposable','WINDOWS_PC_HOSTNAME','--human-sid','HOST_HUMAN_SID','--min-free-bytes','161061273600','--old','ABSOLUTE_190_EXE','--old-sha256','16270116f971d2a1dee1ce9de18e9dc197cd35d0e5bc446e78f7196a463160f9','--new','ABSOLUTE_CANDIDATE_EXE','--new-sha256','CANDIDATE_SHA256')
python -B scripts/upgrade-rehearsal/rehearse.py preflight @journey
python -B scripts/upgrade-rehearsal/rehearse.py run @journey
python -B scripts/upgrade-rehearsal/rehearse.py cleanup --name win-normal --disposable WINDOWS_PC_HOSTNAME --human-sid HOST_HUMAN_SID --settings-baseline "ABSOLUTE_USER_ROOT" cleanup-user
```

**Linux, in the named WSL 2 distribution**

Before starting WSL, the selected distribution is `Ubuntu`. Its observed VHD is `%LOCALAPPDATA%\Packages\CanonicalGroupLimited.Ubuntu_79rhkp1fndgsc\LocalState\ext4.vhdx` on C:. The configured swap reservation is 16 GB and the observed default swap path is `%TEMP%\swap.vhdx`, also on C:. Recheck both locations and their actual Windows volumes before launch, including the VHD's physical growth, the configured swap, Windows temporary copies and concurrent reservations. For a different approved distribution, resolve its unique registration under `HKCU:\Software\Microsoft\Windows\CurrentVersion\Lxss` and confirm `BasePath` plus its VHD filename. Inspect the `[wsl2]` section of `%USERPROFILE%\.wslconfig` for changes to `swapFile` or `swap`. Check physical free bytes on each volume with `Get-PSDrive` and keep at least 150 GiB free on C: after the peak. A guest `df` check cannot substitute for the Windows measurements. [WSL disk paths](https://learn.microsoft.com/en-us/windows/wsl/vhd-size) · [WSL swap settings](https://learn.microsoft.com/en-us/windows/wsl/wsl-config)

Open the matching registered distribution explicitly with `wsl.exe --distribution Ubuntu` after the Windows disk check, and use the default non-root human. Do not launch a Windows checkout from `/mnt/c` for the Unix run. For Linux VM or container use, omit `--wsl-distro Ubuntu --human-sid HOST_HUMAN_SID` and the WSL disk steps.

```sh
set -- --name linux-normal --disposable WSL_HOSTNAME --wsl-distro Ubuntu --human-sid HOST_HUMAN_SID --min-free-bytes REVIEWED_FLOOR_BYTES \
  --old /ABSOLUTE/190-installer.tar.gz --old-sha256 3d39141562967e9ed17d3f30897f9a4c9129425cfca8b1d1425579dbca853ba1 \
  --new /ABSOLUTE/candidate-installer.tar.gz --new-sha256 CANDIDATE_SHA256
python3 -B scripts/upgrade-rehearsal/rehearse.py preflight "$@"
python3 -B scripts/upgrade-rehearsal/rehearse.py run "$@"
python3 -B scripts/upgrade-rehearsal/rehearse.py cleanup --name linux-normal --disposable WSL_HOSTNAME --wsl-distro Ubuntu --human-sid HOST_HUMAN_SID --settings-baseline /ABSOLUTE/USER_ROOT cleanup-user
```

**macOS, shell on the Mac Neo under the verified human**

```sh
test "$(id -u)" = "$(stat -f %u /dev/console)" && test "$(id -u)" -ne 0 || exit 1
set -- --name mac-normal --disposable MAC_NEO_HOSTNAME --min-free-bytes REVIEWED_FLOOR_BYTES \
  --old /ABSOLUTE/190-installer.dmg --old-sha256 a0271e8d56b633590b6b72738082e82f64ce3ae4a37fa9e9714ab39c04509230 \
  --new /ABSOLUTE/candidate-installer.dmg --new-sha256 CANDIDATE_SHA256
python3 -B scripts/upgrade-rehearsal/rehearse.py preflight "$@"
python3 -B scripts/upgrade-rehearsal/rehearse.py run "$@"
python3 -B scripts/upgrade-rehearsal/rehearse.py cleanup --name mac-normal --disposable MAC_NEO_HOSTNAME --settings-baseline /ABSOLUTE/USER_ROOT cleanup-user
```

The runner installs the predecessor, checks that its service runs and stops it. It writes a marker file into the data folder and records every file of the store with [`store_census.py`](../integrated-suite/store_census.py). Directly before the replacement it reads the installation again and stops if anything in its record changed. It then runs the candidate installer with the same program folder and new storage folders below `replacement` in the run folder. [Decision 179](../../docs/campaigns/workbench-v2/decisions.md#decision-179--fresh-managed-storage-when-replacing-19x) sets what it checks: the install ID and program folder are unchanged, the data, state, cache and logs folders are new and lie in the named folders, every file of the predecessor's store is unchanged, the candidate's service runs, and `airk folder list` is empty. Every index is built again from its source, so the rehearsal creates no 1.9 index, record or setting to carry over.

Use `--foreign` on a separate run. Keep the generated foreign file in place for the native decision. If the installer refuses, review the actual reason in the logs before assigning a verdict.

## Expected results

| Case | Windows | Linux | macOS | Authority |
| --- | --- | --- | --- | --- |
| Replace 1.9.0 | Same install ID and program folder, fresh storage in the run folder, old store unchanged. | Same. | Same, with complete signed app exchange on the original volume. | [Decision 179](../../docs/campaigns/workbench-v2/decisions.md#decision-179--fresh-managed-storage-when-replacing-19x), [native setup](../../crates/airk-service/src/setup_role/CONTRACT.md) |
| Foreign program entry | Preserve the entry. The cited contract does not prescribe whether a disjoint new canary blocks an upgrade. | Preserve and report an unlisted entry. A changed candidate destination blocks and is preserved. | Preserve foreign entries. The exact result for an extra file beside the app versus one inside the signed app needs separate confirmation. | [Native program cleanup and Unix placement](../../crates/airk-service/src/setup_role/CONTRACT.md#standalone-linux-and-macos-replacement-decision-131), [wrapper program custody](../../installers/CONTRACT.md#workbench-installation-boundary) |

I-02, I-03 and I-06 exercise different Windows install or removal paths. I-04 and I-05 call for Unix first-use and cross-surface checks. The rehearsal does not assign verdicts to those separate scenarios. The Windows plan page, Unix printed first-use command, startup after a later login, and the full platform journeys require separate observation.

## Receipts and cleanup

On Windows, an early zero exit from Inno does not settle removal. The rehearsal waits under a deadline for the matching closed native receipt and the wrapper's final `complete` result with the original request's SHA-256. It then checks that the program folder, owned login task and PATH entry, AIRK Management shortcut and installed-app entry are gone. A terminal failure is recorded as failed. A stale or missing result, a result still pending at the deadline, or a remaining integration is recorded as not confirmed. Preserve the wrapper result and original operation request for recovery. After checking the settings baselines, cleanup removes the rehearsal's own `--foreign` marker if its recorded identity and SHA-256 still match. If the marker changed, cleanup stops before starting the uninstaller. Stop if any installation files remain and leave them in place. On Linux and macOS the native command settles when its matching removal receipt closes successfully and the install pointer is gone.

Keep `artifacts/upgrade-<name>/receipt.json` and any unique diagnostic evidence. On failure, preserve the original setup request, staged payload and mounted image until the operator confirms recovery or completes authorized native teardown. Audit outputs and child writes using the active same-human procedure. Never kill by image name or recursively remove a live installation directory. The cleanup verb accepts only an installation that the receipt of the run records. It checks the installation ID, computes the first folders and the folders after the replacement again from the run, refuses links in their paths, and then invokes the native uninstaller with explicit purge. If cleanup refuses, keep the failure evidence. The receipt entries `observed_predecessor` and `observed_replacement` say what a run found before it checked it. They never permit cleanup. When a run stopped because the replacement lies in other folders, only `observed_replacement` names them. Review that installation and remove it with its own uninstaller. After native cleanup and verified process exit, reclaim only verified run-owned package extraction copies. A separately authorized disposable VM can be torn down after exporting receipts. Keep this PC and its WSL distribution intact. Retain the original packages and the release checksum asset. On the Mac Neo, audit named run outputs and remove only verified disposable copies. Leave unexpected and foreign files in place.

Run the generated package controls with `python -B -m unittest discover -s scripts/tests -p test_upgrade_rehearsal.py -v`.
