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

Use Python 3.9 or later and Git. On Linux, Python must provide the standard-library tar extraction safety filter. Use Python 3.13 or later for the Windows settings guard. Create the checkout's ignored `artifacts/` directory under checked ownership. Run `preflight` first. It reads free space, execution identity, required tools, the fixed native pointer, standard installation locations, AIRK processes and login registrations. The reservation adds eight times the compressed package bytes to the operator's floor. Account for all volumes and concurrent jobs separately.

Name the Windows PC and each Unix host explicitly. On Windows use the verified interactive human account. On Linux use the owner's named WSL 2 distribution with a working systemd user session and a private checkout on its Linux filesystem. The probe matches `WSL_DISTRO_NAME` exactly and verifies the effective UID against the registered non-root default UID in the logged-in Windows human's own distribution registration. A reviewed Linux VM or container with a real user session and systemd remains an alternative. On the Mac Neo verify the SSH UID against `/dev/console` before each batch and use the same logged-in person without `sudo`. The Mac Neo refuses an existing installation.

Existing AIRK or unknown retained integration is refused by default. On this PC or the named WSL distribution, `--remove-existing-program ABSOLUTE_RECORDED_PROGRAM` selects one authenticated recorded installation. Read-only preflight displays the version, install ID, five roots and exact native purge command. Supply one `--settings-baseline ABSOLUTE_ROOT RUN` argument for each reviewed settings root on both `preflight` and `run`. AIRK checks each named baseline against its root and the current files before accepting the plan and again immediately before invoking the uninstaller. After the original uninstaller settles, the runner records its result and pauses for the settings comparison before installing 1.9.0. An unrecorded installation is a blocker. Keep the distribution, source folders, other applications and unrelated files. Teardown always uses the native scope of the recorded AIRK installation.

Before purging a recorded installation, follow [Protect agent settings](../user-scenarios/README.md#protect-agent-settings-for-a-11-to-a-13) for every Claude Code, Codex and Copilot settings file that AIRK's hook remover may touch. In WSL run the Unix form of the guard from that same named distribution against its Unix user and project settings. When the rehearsal pauses, compare the settings with the private pre-removal record. Review and restore unexpected changes and confirm the final comparison before continuing. Before cleanup, record fresh baselines and supply the same kind of root and run pairs. List the settings paths AIRK may change, including paths that do not yet exist. The runner reads only the named baselines and the files they list.

Append the purge and settings options to both platform commands as applicable.

```powershell
$settings = @('--settings-baseline','ABSOLUTE_USER_ROOT','remove-user','--settings-baseline','ABSOLUTE_PROJECT_ROOT','remove-project')
python -B scripts/upgrade-rehearsal/rehearse.py preflight @journey --remove-existing-program "$recordedProgram" @settings
python -B scripts/upgrade-rehearsal/rehearse.py run @journey --remove-existing-program "$recordedProgram" @settings
```

```sh
set -- "$@" --remove-existing-program "$recorded_program" \
  --settings-baseline /ABSOLUTE/USER_ROOT remove-user --settings-baseline /ABSOLUTE/PROJECT_ROOT remove-project
python3 -B scripts/upgrade-rehearsal/rehearse.py preflight "$@"
python3 -B scripts/upgrade-rehearsal/rehearse.py run "$@"
```

For a separately prepared recorded standalone 1.9.0 on the Windows or Linux target, `--existing-program` keeps that predecessor and skips the initial install. A fault checkpoint requires a fresh run-owned installation. Cleanup will not purge an operator-supplied predecessor.

Replace the uppercase placeholders with the reviewed inputs. Use the same arguments for `preflight` and `run`. Use a new `--name` for each case. Run the setup and Workbench steps as the verified human. Close clients attached to the disposable fixture before upgrading.

**Windows, PowerShell 7 on this PC**

```powershell
$journey = @('--name','win-normal','--disposable','WINDOWS_PC_HOSTNAME','--human-sid','HOST_HUMAN_SID','--min-free-bytes','161061273600','--old','ABSOLUTE_190_EXE','--old-sha256','16270116f971d2a1dee1ce9de18e9dc197cd35d0e5bc446e78f7196a463160f9','--new','ABSOLUTE_191_EXE','--new-sha256','CANDIDATE_SHA256')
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
  --new /ABSOLUTE/191-installer.tar.gz --new-sha256 CANDIDATE_SHA256
python3 -B scripts/upgrade-rehearsal/rehearse.py preflight "$@"
python3 -B scripts/upgrade-rehearsal/rehearse.py run "$@"
python3 -B scripts/upgrade-rehearsal/rehearse.py cleanup --name linux-normal --disposable WSL_HOSTNAME --wsl-distro Ubuntu --human-sid HOST_HUMAN_SID --settings-baseline /ABSOLUTE/USER_ROOT cleanup-user
```

**macOS, shell on the Mac Neo under the verified human**

```sh
test "$(id -u)" = "$(stat -f %u /dev/console)" && test "$(id -u)" -ne 0 || exit 1
set -- --name mac-normal --disposable MAC_NEO_HOSTNAME --min-free-bytes REVIEWED_FLOOR_BYTES \
  --old /ABSOLUTE/190-installer.dmg --old-sha256 a0271e8d56b633590b6b72738082e82f64ce3ae4a37fa9e9714ab39c04509230 \
  --new /ABSOLUTE/191-installer.dmg --new-sha256 CANDIDATE_SHA256
python3 -B scripts/upgrade-rehearsal/rehearse.py preflight "$@"
python3 -B scripts/upgrade-rehearsal/rehearse.py run "$@"
python3 -B scripts/upgrade-rehearsal/rehearse.py cleanup --name mac-normal --disposable MAC_NEO_HOSTNAME --settings-baseline /ABSOLUTE/USER_ROOT cleanup-user
```

The runner installs the predecessor, applies a reviewed native library draft over a generated source, and changes the update setting to manual. At the prompt use the disposable Workbench, wait for the generated index to be Ready, search for `airkrehearsalwitness`, open its `witness.md` citation and save a review note. Reopen the note in Records and paste its ID. This is the saved-record journey already used by the [installed Workbench suite](../integrated-suite/workbench.md). After upgrading, check the same citation in Workbench and retain it with the CLI evidence. The runner compares the install ID, roots, publication, saved watch preference, exact saved-note read and generated source hash. It retains raw native responses. An approved change in transport fields would need a documented comparator before treating a difference as expected.

Use `--foreign` on a separate run. Keep the generated foreign file in place for the native decision. If the installer refuses, review the actual reason in the logs before assigning a verdict. After a successful upgrade the runner also tries the older standalone asset and checks nonzero exit, unchanged pointer, program roster and content, and the same index, preference and note. Review the actual downgrade refusal reason. AIRK can still write diagnostic logs and volatile service state.

### Controlled checkpoints

Pass `--checkpoint before-record`, `--checkpoint after-record`, or `--checkpoint start-failure` on a separate Linux or Mac run. The runner writes a receipt-bound `checkpoint-command.json` and calls `fault_controller.py`. The controller validates the named host, distribution where applicable, installation identity, staged wrapper and argv. It creates a new process group, observes the native boundary, and records the exit, output, boundary and group settlement in `checkpoint.log`. A missed boundary, timeout, unexplained refusal or uncertain settlement is inconclusive.

- Before record, the controller stops the group only after it sees this candidate's private `.airk-replacement-<operation-id>` stage or its temporary `.partial` sibling, with the original active record still unchanged or absent. The same condition must remain true after settlement. The runner starts 1.9.0, compares the fixture, then runs the same candidate normally.
- After record, the controller interrupts the group on a new active upgrade for the exact five roots while the predecessor's pointer is unchanged. After settlement it rechecks the operation. When prompted, re-run the same candidate and follow its exact recovery guidance. Save the rerun output and recovery exit. The runner checks the final install record binds the operation ID.
- For failed startup, the stopped predecessor's private `<state>/control/http-1/endpoint.json` is moved to the same directory as `endpoint.json.airk-rehearsal-original`. A run-owned empty directory at the original filename prevents the new service from opening its saved endpoint. The installer runs to exit. The controller requires a nonzero exit, a published record at the candidate version for the same operation and the closed native receipt with `service_not_healthy`. After the group settles and the installed service is confirmed absent, the controller removes only its empty obstruction and restores the original descriptor. If the backup remains after an interrupted run, first review `checkpoint.log`, confirm the run's installer and detached service have exited, verify the backup hash, remove only the exact empty directory the controller created and rename the backup to `endpoint.json`. Preserve unknown files, the signed package and the native request. Then follow the original recovery command as above. [Native startup contract](../../crates/airk-service/src/setup_role/CONTRACT.md#standalone-linux-and-macos-replacement-decision-131)
- Windows interruption and startup-failure controls remain open. This controller does not run or signal Windows installers. The original installer recovery contract still accepts `/AIRKOPERATION=<absolute original operation-request.json>` with the same payload and no location overrides. [Wrapper recovery](../../installers/CONTRACT.md#original-operation-wrapper-recovery)

## Expected results

| Case | Windows | Linux | macOS | Authority |
| --- | --- | --- | --- | --- |
| Upgrade in place | Existing identity, indexes, settings and records survive. I-01 also checks the GUI plan page. | Same kind and roots, original identity and data. | Same, with complete signed app exchange on the original volume. | [Native replacement contract](../../crates/airk-service/src/setup_role/CONTRACT.md#current-format-in-place-replacement), [decisions 131–133](../../docs/campaigns/workbench-v2/decisions.md), [user scenarios I-01–I-06](../../docs/development/testing/user-scenarios.md) |
| Interrupt after record | Original operation and identical payload; signed package checkpoint remains open. | Re-running the same candidate prints recovery for the exact operation. | Same. | [Wrapper recovery](../../installers/CONTRACT.md#original-operation-wrapper-recovery), [standalone replacement](../../crates/airk-service/src/setup_role/CONTRACT.md#standalone-linux-and-macos-replacement-decision-131) |
| Interrupt before record | No signed checkpoint specified. | 1.9.0 starts when the lock is released. | Same. | [Decision 133](../../docs/campaigns/workbench-v2/decisions.md), [native replacement](../../crates/airk-service/src/setup_role/CONTRACT.md#standalone-linux-and-macos-replacement-decision-131) |
| New service fails | Report nonzero, finalization exit 11 and original-operation evidence. | Record failure and preserve exact operation for retry. | Same, including published pair and retained displaced app. | [Wrapper failure boundary](../../installers/CONTRACT.md#headless-and-failure-boundary), [native setup](../../crates/airk-service/src/setup_role/CONTRACT.md) |
| Refuse older package | Refuse before draining or changing installed state. | Same contract. The published older wrapper's exact diagnostic needs observation. | Same. | [Native setup](../../crates/airk-service/src/setup_role/CONTRACT.md), [Windows 1.9.0 compatibility](../../docs/releases/release-1.9.0.md#upgrade-and-compatibility) |
| Foreign program entry | Preserve the entry. The cited contract does not prescribe whether a disjoint new canary blocks an upgrade. | Preserve and report an unlisted entry. A changed candidate destination blocks and is preserved. | Preserve foreign entries. The exact result for an extra file beside the app versus one inside the signed app needs separate confirmation. | [Native program cleanup and Unix placement](../../crates/airk-service/src/setup_role/CONTRACT.md#standalone-linux-and-macos-replacement-decision-131), [wrapper program custody](../../installers/CONTRACT.md#workbench-installation-boundary) |

I-02, I-03 and I-06 exercise different Windows install or removal paths. I-04 and I-05 call for Unix first-use and cross-surface checks. The rehearsal does not assign verdicts to those separate scenarios. The Windows plan page, Unix printed first-use command, startup after a later login, and the full platform journeys require separate observation.

## Receipts and cleanup

On Windows, an early zero exit from Inno does not settle removal. The rehearsal waits under a deadline for the matching closed native receipt and the wrapper's final `complete` result with the original request's SHA-256. It then checks that the program folder, owned login task and PATH entry, AIRK Management shortcut and installed-app entry are gone. A terminal failure is recorded as failed. A stale or missing result, a result still pending at the deadline, or a remaining integration is recorded as not confirmed. Preserve the wrapper result and original operation request for recovery. After checking the settings baselines, cleanup removes the rehearsal's own `--foreign` marker if its recorded identity and SHA-256 still match. If the marker changed, cleanup stops before starting the uninstaller. Stop if any installation files remain and leave them in place. On Linux and macOS the native command settles when its matching removal receipt closes successfully and the install pointer is gone.

Keep `artifacts/upgrade-<name>/receipt.json`, the original checkpoint logs, the small generated source and any unique diagnostic evidence. On failure, preserve the original setup request, staged payload and mounted image until the operator confirms recovery or completes authorized native teardown. Audit outputs and child writes using the active same-human procedure. Never kill by image name or recursively remove a live installation directory. The cleanup verb checks the recorded installation ID and all five roots, confirms that the installation was created by the run, and invokes its native uninstaller with explicit purge. If cleanup refuses, keep the failure evidence. After native cleanup and verified process exit, reclaim only verified run-owned package extraction copies. A separately authorized disposable VM can be torn down after exporting receipts. Keep this PC and its WSL distribution intact. Retain the original packages and the release checksum asset. On the Mac Neo, audit named run outputs and remove only verified disposable copies. Leave unexpected and foreign files in place.

Run the generated package controls with `python -B -m unittest discover -s scripts/tests -p test_upgrade_rehearsal.py -v`. Run the process-group controls with `python3 -B -m unittest discover -s scripts/tests -p test_upgrade_fault_controller.py -v` on Unix.
