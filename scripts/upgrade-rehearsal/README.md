# Standalone upgrade rehearsal

Run these checks on a reviewed disposable installation. This directory prepares the installed 1.9.0 → 1.9.1 journey. The Python controls use generated files and fake packages. They do not prove an installed upgrade.

## Release inputs

Use the standalone assets from the [published 1.9.0 release](https://github.com/iokaio/airk/releases/tag/v1.9.0). GitHub's per-asset digests agree with the release's [SHA256SUMS](https://github.com/iokaio/airk/releases/download/v1.9.0/SHA256SUMS), whose SHA-256 is `071cd421384df8c665ed4ddcf5bc5f5ec99f3e565dc411cba609d09160107d33`.

| Platform | Published 1.9.0 package | SHA-256 |
| --- | --- | --- |
| Windows x64 | [EXE](https://github.com/iokaio/airk/releases/download/v1.9.0/airk-1.9.0-x86_64-pc-windows-msvc-installer.exe) | `16270116f971d2a1dee1ce9de18e9dc197cd35d0e5bc446e78f7196a463160f9` |
| Linux x86-64 | [tar.gz](https://github.com/iokaio/airk/releases/download/v1.9.0/airk-1.9.0-x86_64-unknown-linux-gnu-installer.tar.gz) | `3d39141562967e9ed17d3f30897f9a4c9129425cfca8b1d1425579dbca853ba1` |
| Mac Neo / Apple silicon | [DMG](https://github.com/iokaio/airk/releases/download/v1.9.0/airk-1.9.0-aarch64-apple-darwin-installer.dmg) | `a0271e8d56b633590b6b72738082e82f64ce3ae4a37fa9e9714ab39c04509230` |
| Intel macOS, if separately scheduled | [DMG](https://github.com/iokaio/airk/releases/download/v1.9.0/airk-1.9.0-x86_64-apple-darwin-installer.dmg) | `7fc89b212e11208ba0a74caed22b021fd9ab3e87c61bc36d59dd9db06094da42` |

Download the appropriate asset into an owner-controlled ignored folder. For example, `gh release download v1.9.0 -R iokaio/airk --pattern '<exact asset name>' --dir artifacts/rehearsal-inputs`. The preflight hashes both local packages before making changes and pins the predecessor to the platform digest above. Supply the reviewed 1.9.1 package and its independently recorded SHA-256, alongside its source commit and signing or attestation receipt. Those candidate inputs are pending.

## Run

Use Python 3.13 or later and Git. Create the checkout's ignored `artifacts/` directory under checked ownership. Run `preflight` first. It reads free space, the execution account, host type, tools, the fixed native pointer, standard install locations, AIRK processes and login registrations. The free-space reservation adds eight times the compressed package bytes to the operator's floor. Account for all volumes, concurrent jobs and a VM's physical backing separately. The operator supplies the exact disposable hostname. Windows requires an interactive disposable VM. On Linux use a fresh Ubuntu 24.04 x86-64 VM with a working systemd user session. This exercises the real login unit and isolates home and installation roots from the host. A suitable dedicated container needs a real user session and systemd. WSL is refused. On the Mac Neo, verify the SSH UID against `/dev/console` for each batch and use the same logged-in person without `sudo`. Review that person's AIRK locations before scheduling any Mac run.

The default refuses every discovered existing installation or retained integration. Pass `--existing-program` only when the operator explicitly selects the canonical program folder of a disposable standalone 1.9.0 installation on the target. The pointer must authenticate that exact folder and package kind. Cleanup refuses to uninstall a predecessor supplied this way. Leave the owner's live AIRK untouched.

Replace the uppercase placeholders with the reviewed inputs. Use the same arguments for `preflight` and `run`. Use a new `--name` for each case. Run the setup and Workbench steps as the verified human. Close clients attached to the disposable fixture before upgrading.

**Windows, PowerShell 7 in the disposable VM**

```powershell
$journey = @('--name','win-normal','--disposable','WINDOWS_VM_HOSTNAME','--human-sid','HOST_HUMAN_SID','--min-free-bytes','161061273600','--old','ABSOLUTE_190_EXE','--old-sha256','16270116f971d2a1dee1ce9de18e9dc197cd35d0e5bc446e78f7196a463160f9','--new','ABSOLUTE_191_EXE','--new-sha256','CANDIDATE_SHA256')
python -B scripts/upgrade-rehearsal/rehearse.py preflight @journey
python -B scripts/upgrade-rehearsal/rehearse.py run @journey
python -B scripts/upgrade-rehearsal/rehearse.py cleanup --name win-normal --disposable WINDOWS_VM_HOSTNAME --human-sid HOST_HUMAN_SID
```

**Linux, shell in the disposable VM**

```sh
set -- --name linux-normal --disposable LINUX_VM_HOSTNAME --min-free-bytes REVIEWED_FLOOR_BYTES \
  --old /ABSOLUTE/190-installer.tar.gz --old-sha256 3d39141562967e9ed17d3f30897f9a4c9129425cfca8b1d1425579dbca853ba1 \
  --new /ABSOLUTE/191-installer.tar.gz --new-sha256 CANDIDATE_SHA256
python3 -B scripts/upgrade-rehearsal/rehearse.py preflight "$@"
python3 -B scripts/upgrade-rehearsal/rehearse.py run "$@"
python3 -B scripts/upgrade-rehearsal/rehearse.py cleanup --name linux-normal --disposable LINUX_VM_HOSTNAME
```

**macOS, shell on the Mac Neo under the verified human**

```sh
test "$(id -u)" = "$(stat -f %u /dev/console)" && test "$(id -u)" -ne 0 || exit 1
set -- --name mac-normal --disposable MAC_NEO_HOSTNAME --min-free-bytes REVIEWED_FLOOR_BYTES \
  --old /ABSOLUTE/190-installer.dmg --old-sha256 a0271e8d56b633590b6b72738082e82f64ce3ae4a37fa9e9714ab39c04509230 \
  --new /ABSOLUTE/191-installer.dmg --new-sha256 CANDIDATE_SHA256
python3 -B scripts/upgrade-rehearsal/rehearse.py preflight "$@"
python3 -B scripts/upgrade-rehearsal/rehearse.py run "$@"
python3 -B scripts/upgrade-rehearsal/rehearse.py cleanup --name mac-normal --disposable MAC_NEO_HOSTNAME
```

The runner installs the predecessor, applies a reviewed native library draft over a generated source, and changes the update setting to manual. At the prompt use the disposable Workbench, wait for the generated index to be Ready, search for `airkrehearsalwitness`, open its `witness.md` citation and save a review note. Reopen the note in Records and paste its ID. This is the saved-record journey already used by the [installed Workbench suite](../integrated-suite/workbench.md). After upgrading, check the same citation in Workbench and retain it with the CLI evidence. The runner compares the install ID, roots, publication, saved watch preference, exact saved-note read and generated source hash. It retains raw native responses. An approved change in transport fields would need a documented comparator before treating a difference as expected.

Use `--foreign` on a separate run. Keep the generated foreign file in place for the native decision. If the installer refuses, review the actual reason in the logs before assigning a verdict. After a successful upgrade the runner also tries the older standalone asset and checks nonzero exit, unchanged pointer, program roster and content, and the same index, preference and note. Review the actual downgrade refusal reason. AIRK can still write diagnostic logs and volatile service state.

### Operator-controlled checkpoints

Pass `--checkpoint before-record`, `--checkpoint after-record`, or `--checkpoint start-failure` on a separate run after arranging the exact fault controller. No production failpoint was identified. The runner emits `checkpoint-command.json` with the exact argv and waits. Have the controller prove the owned installer and its children settled at the required boundary under a deadline, record the original exit and logs in `checkpoint.log`, and enter the case name when prompted. A timeout or an interruption at an unconfirmed boundary is inconclusive. Do not edit the operation request, use `--no-start` to stand in for a failed start, or infer a failure from an exited wrapper alone.

- Before record on Unix, show that the candidate reached staging without changing the original active setup record or installed identity. The runner stops 1.9.0 before the attempt, starts it again after settlement, and compares the fixture. It then runs the same candidate normally. Capture evidence of the partial stage. Windows has no established supported pre-record checkpoint for the signed installer.
- After record, show the exact new active upgrade operation and original request. Re-run the same candidate and follow the recovery it prints. For Windows the original installer accepts `/AIRKOPERATION=<absolute original operation-request.json>` with no location overrides. On Linux and Mac use the canonical command the same package emits, which can identify the retained verified setup executable. Record the rediscovery and resumed exit. The runner checks that the final record binds the same operation ID.
- For failed startup, retain the wrapper's nonzero exit and native receipt containing `service_not_healthy`. Remove the reviewed fault and recover the original operation. On Windows record whether the wrapper returns finalization exit 11. On macOS also check that the displaced app remains held until the current service becomes healthy. The runner checks the upgrade owner and final state. The coordinator must still review the retained exit, receipt and recovery evidence.

## Expected results

| Case | Windows | Linux | macOS | Authority |
| --- | --- | --- | --- | --- |
| Upgrade in place | Existing identity, indexes, settings and records survive. I-01 also checks the GUI plan page. | Same kind and roots, original identity and data. | Same, with complete signed app exchange on the original volume. | [Native replacement contract](../../crates/airk-service/src/setup_role/CONTRACT.md#current-format-in-place-replacement), [decisions 131–133](../../docs/campaigns/workbench-v2/decisions.md), [user scenarios I-01–I-06](../../docs/development/testing/user-scenarios.md) |
| Interrupt after record | Original operation and identical payload; signed package checkpoint still needs a controller. | Re-running the same candidate prints recovery for the exact operation. | Same. | [Wrapper recovery](../../installers/CONTRACT.md#original-operation-wrapper-recovery), [standalone replacement](../../crates/airk-service/src/setup_role/CONTRACT.md#standalone-linux-and-macos-replacement-decision-131) |
| Interrupt before record | No signed checkpoint specified. | 1.9.0 starts when the lock is released. | Same. | [Decision 133](../../docs/campaigns/workbench-v2/decisions.md), [native replacement](../../crates/airk-service/src/setup_role/CONTRACT.md#standalone-linux-and-macos-replacement-decision-131) |
| New service fails | Report nonzero, finalization exit 11 and original-operation evidence. | Record failure and preserve exact operation for retry. | Same, including published pair and retained displaced app. | [Wrapper failure boundary](../../installers/CONTRACT.md#headless-and-failure-boundary), [native setup](../../crates/airk-service/src/setup_role/CONTRACT.md) |
| Refuse older package | Refuse before draining or changing installed state. | Same contract. The published older wrapper's exact diagnostic needs observation. | Same. | [Native setup](../../crates/airk-service/src/setup_role/CONTRACT.md), [Windows 1.9.0 compatibility](../../docs/releases/release-1.9.0.md#upgrade-and-compatibility) |
| Foreign program entry | Preserve the entry. The cited contract does not prescribe whether a disjoint new canary blocks an upgrade. | Preserve and report an unlisted entry. A changed candidate destination blocks and is preserved. | Preserve foreign entries. The exact result for an extra file beside the app versus one inside the signed app needs separate confirmation. | [Native program cleanup and Unix placement](../../crates/airk-service/src/setup_role/CONTRACT.md#standalone-linux-and-macos-replacement-decision-131), [wrapper program custody](../../installers/CONTRACT.md#workbench-installation-boundary) |

I-02, I-03 and I-06 exercise different Windows install or removal paths. I-04 and I-05 call for Unix first-use and cross-surface checks. The rehearsal does not assign verdicts to those separate scenarios. The Windows plan page, Unix printed first-use command, startup after a later login, and the full platform journeys require separate observation.

## Receipts and cleanup

Keep `artifacts/upgrade-<name>/receipt.json`, the original checkpoint logs, the small generated source and any unique diagnostic evidence. On failure, preserve the original setup request, staged payload and mounted image until the operator confirms recovery or disposes of the isolated target. Audit outputs and child writes using the active same-human procedure. Never kill by image name or recursively remove a live installation directory. The cleanup verb checks the recorded installation ID and all five roots, confirms that the installation was created by the run, and invokes its native uninstaller with explicit purge. If cleanup refuses, keep the failure evidence. After native cleanup and verified process exit, reclaim only verified run-owned package extraction copies or tear down the dedicated VM after exporting the receipts. Retain the original packages and the release checksum asset. On the Mac Neo, audit named run outputs and remove only verified disposable copies. Leave unexpected and foreign files in place.

Run the generated package controls with `python -B -m unittest discover -s scripts/tests -p test_upgrade_rehearsal.py -v`.
