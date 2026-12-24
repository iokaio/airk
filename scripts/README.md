# Repository tooling

The [source rescue catalogue](../docs/history/campaigns/arbiter/source-rescue.md) links every receiving README and records coverage and reproduction limits.

Build, verification and fixture implementation belongs in tracked
source folders. Generated artifacts, datasets, weights, caches and execution
receipts remain separate inputs/outputs; they are not a substitute for source.

- Arbiter research and reproduction (`git show 609d3ae1e:scripts/arbiter/README.md`): training, export,
  evaluation, analysis, versioned recipes and source provenance.
- [Local build workflow](local-build-README.md): application build and packaging.
  The Windows standalone packager extracts the compiled installer and checks
  its signed images, notices and C7 receipts. The extracted service image reports
  build health through `observe-runtime-build` without running Setup.
- Three independent packages are built for each target, always in this order:
  the standalone installer from the verified native pair, the VSIX with that same
  installer ([package-vsix.py](package-vsix.py)), then the portable ZIP with the
  same pair and a copy of the VSIX ([package-portable.py](package-portable.py)).
  Each writes a manifest with the exact name, size and SHA-256. The release
  assembly refuses a set with a missing, extra or changed package.
- [package-local.py](package-local.py) writes the same VSIX and ZIP from local
  inputs. `package-vsix.py` and `package-portable.py` accept only the receipts of
  a hosted release run.
- [check-package-installs.py](check-package-installs.py) installs, repairs,
  interrupts, upgrades and removes the three real packages of one target and
  writes a JSON report. It **deletes the AIRK that it installs**, so it needs
  `--delete-airk-from-this-account` and an account that has no AIRK. It records
  the identity and folders of its own installation and checks them before every
  change and removal. If anything differs, it stops, removes nothing and keeps
  its files. Nothing else may install, repair or remove AIRK on that account
  during the run. `--case <name>` runs one case. `--earlier <1.9.201 installer>`
  with `--earlier-sha256 <digest>` adds the upgrade, interruption, failure,
  recovery and downgrade cases. Take the digest from the record of that release. It is
  part of qualification and is never run in CI.
- [install_guide.py](install_guide.py) renders the installation and upgrade
  instructions in every package from one source,
  [installers/guide](../installers/guide/installation.md).
- [Release media](release-media.py) validates the public screenshot URLs and
  bytes from published GitHub release asset metadata. The Marketplace publisher
  checks them against the signed assembly, and the downloads page stages those
  same PNGs. See the [release workflow](../docs/development/release-workflow.md).
- [Bearing study tools](bearing-study/README.md): readers of the finished
  sessions and opportunity counting.

On Windows, `python scripts/build-service-runtime.py --diagnose-publish --profile release --destination <fresh-directory>` writes and probes the images in the final directory. For a checked local build, supply `--staging-parent <private-parent>` to inherit the verified human ACL. This reserves an empty directory before writing the images. It commits the completed inventory last. A failed build leaves the directory available for inspection. The builder reports open-file PIDs and process parents. The release workflow also runs `windows-staging-diagnostics.py` after failed Windows packaging, signing and uploads. A process that has released its handle can be absent. [CI and builds](../docs/development/ci-and-builds.md)

Each workflow README states prerequisites, commands, output locations and limits.
A source migration or passing lightweight test is not release qualification.

Run `python -B scripts/check-product-labels.py` to check product text and generated
UI assets for the retired version suffix. The check reads Git-eligible product
files and reports the file and line of each occurrence.

[The availability name table generator](dev/availability_names.py) writes
`crates/airk-core/src/agent_availability/ascii_names.rs` from the Unicode data
of Python's `unicodedata`: the characters outside ASCII that can become ASCII
text in a name, and the assigned code points. Agent availability uses it to
treat names that a file system may show as one directory as one name. Run it
with `--check` to compare the table with this Python's Unicode data; the check
fails when the Unicode version differs.

[The read vector script](dev/read_vectors.py) derives the pinned digests of
scoped reads from the read contract's digest framing, without the Rust code: the
worked `EvidenceRead` page tokens of a search and an overview, the scope digests,
the two authority fingerprints and the combined selection identity. The Core and
kernel tests pin the same values. It reads and writes nothing.

Repository checks run [the Linux peer custody lint](dev/check-native-peer-custody.py).
It checks the native peer sources for Linux start ticks or direct numeric process
lookups outside the native peer owner.

The container smoke uses `test_time.py` to scale its service startup, index
job and readiness waits with `AIRK_TEST_TIME_SCALE` (default 1). Evidence
requests keep their original deadlines and acceptance checks.

The Python suite under `scripts/tests/` runs with
`python -m unittest discover -s scripts/tests -v`. The downloads-page and
release-planner tests share `release_listing_fixture.py`. Its synthetic
GitHub listing and serialized build record use an independently specified
AIRK 1.9 asset roster and need no network credentials or installed service.

## Windows checkout permissions

The [checkout permissions helper](dev/protect-airk-checkout.ps1) shows
inheritable write grants that would make a checkout unsuitable for held protected
inputs. Run it as the checkout owner from the repository root.

TICKTICKTICKpowershell
pwsh -NoProfile -File ./scripts/dev/protect-airk-checkout.ps1 -Repository .
TICKTICKTICK

Review the proposed changes before supplying TICK-ApplyTICK. Apply saves the
original checkout-root DACL to LocalApplicationData and protects the root
from inheriting new grants from its parent. Children inherit the checkout
policy according to their own inheritance settings. Use TICK-ProbeTICK to inspect
repository-relative files and directories for remaining grants.

Use the private macOS packager to assemble unsigned DMG or portable ZIP candidates from a verified native pair. [macOS build and check procedure](../docs/development/macos-build.md)


## Windows printed-command qualification

The ignored `printed_arguments_round_trip_through_a_real_windows_shell` test
in `airkctl` runs product-rendered arguments through a selected real shell.
The output is a JSON array from a native Python process, compared against the
original arguments. The test needs a private Windows test environment,
`AIRK_TEST_UI_PYTHON` and `AIRK_OWED_SHELL` set to absolute executable paths,
and `AIRK_OWED_SHELL_MODE` set to `powershell51`, `legacy`, `standard` or
`git-bash`. Run the test separately for each shell and mode.

```powershell
cargo test --locked --offline --timings -p airkctl --lib printed_arguments_round_trip_through_a_real_windows_shell -- --ignored --nocapture
```

## Windows private-service final-round checks

`node scripts/ui-review/windows-owed.mjs <case> <debug-pair> <empty-private-dir>`
runs one native Windows case against the repository's private Workbench
service fixture. Build the pair with `airk-cli/test-i4-fixture` and supply a
fresh private directory for each invocation. The script prints one JSON
witness after its assertions and stops the fixture service on exit.

- `tree` reads one row per protected-pipe page at 16 KiB, changes sharing
  between pages and verifies that a new publication invalidates the old token.
- `long-path` registers a root longer than 260 characters and proves that
  native watching advances its revision and makes a new document citable.
- `short-path` needs `AIRK_TEST_UI_PYTHON`. It registers the volume's actual
  8.3 alias, proves the same watcher behavior, and exits 77 when the volume
  supplies no short name.
- `data-burst` writes 400 files through a source-local junction into
  registered storage. The revision stays unchanged until a positive-control
  source edit, which advances it exactly once.
- `freshness-whole` and `freshness-limited` use the scope-bound loopback HTTP
  MCP session before and after native watching is disabled. They assert the
  whole and limited freshness fields and the private document's visibility.

## Disposable Windows test infrastructure

[The Windows fixture script](dev/windows-test-infra.ps1) provisions the
final-round ReFS, folder-mount, SMB and symbolic-link fixtures on the Trim
workstation. It uses the interactive `TYAI\tdotn` account and owns
`D:\code\Github\airk\temp\airk-test-infra`. Setup creates a dynamic VHDX
with a 50 GiB Dev Drive on `R:`, a 512 MiB dynamic NTFS VHDX mounted under
`airk-test-source\airk-test-mount`, and the private
`\\localhost\airk-test-infra` share. It saves the previous Developer Mode
setting before enabling unprivileged symlinks.

Run `pwsh -NoProfile -File scripts/dev/windows-test-infra.ps1 -Prepare` in
the normal test session to create the private directories and both VHDX files.
Setup defers attachment to the elevated pass when Hyper-V reports that the
normal session lacks the required privilege.

With the owner's UAC approval, launch a dedicated elevated `pwsh` process
as the same user to run the script with `-Setup`. This pass attaches any remaining VHDX files,
partitions and formats them, assigns the mount paths, creates the share,
and enables Developer Mode. It prints both volume root owners. Pass an absolute
`-LogPath` to append setup diagnostics, failures and the final status to an
existing human-owned log below an approved directory. Create that file in the
normal session before launching elevated setup.
Run `-Setup` again in the normal test session to create an `airk-test-output`
directory on each mounted volume and map `M:` for that session. Use those
human-owned output directories for test writes. Run one operation at a time.

`-Status` prints read-only JSON with the fixture paths, root owner SIDs and
output directory owner SIDs. `-TestTokenOwner` exercises the current-process
owner setting from the normal session without provisioning any fixtures.

After the owner authorizes removal, stop the fixture consumers and clear
their outputs in the host share and source directories. Run `-Teardown`
in the normal test session to remove the mapping. Then run `-Teardown`
elevated to remove the share, dismount and delete both VHDX files, restore
Developer Mode and remove the fixture root.

[Dev Drive prerequisites and sizing](https://learn.microsoft.com/en-us/windows/dev-drive/)

## Windows mounted-volume and SMB witnesses

For the checked Windows infrastructure run, use the human-owned parents
reported by `scripts/dev/windows-test-infra.ps1 -Status`.

- Run the ignored `airk-process` `file_values` witnesses with
  `AIRK_FILE_VALUES_RELIABLE_DIR` or `AIRK_FILE_VALUES_UNRELIABLE_DIR`.
  `AIRK_H5_FIXTURE` selects the matching indexed measurement source.
- Run the ignored `trim_refs_posts_a_buffered_directory_completion_before_the_second_mark`
  test in `airk-kernel` with `AIRK_TEST_WATCH_REFS_DIR` on fixed ReFS.
- Run `t07_workspace_read_from_a_mapped_drive` with
  `AIRK_TEST_T07_LOCAL_SCRATCH` and `AIRK_TEST_T07_MAPPED_SCRATCH` naming
  the same private share directory via its local and mapped spellings.
  The service and its other workspace checks use the normal private scratch.
- In `windows-owed.mjs`, `watch-mapped` and `watch-unc` use
  `AIRK_TEST_T07_MAPPED_SCRATCH` and `AIRK_TEST_T07_UNC_SCRATCH` respectively.
  `mount-containment` uses `AIRK_TEST_CENSUS_MOUNT_ROOT` for the source above
  the volume and `AIRK_TEST_MOUNT_OUTPUT` for the owned directory on it.
- Run `net-agent`, `net-toggle`, `net-return`, `net-eight` and `group-share`
  serially. They use the `M:` mapping to the disposable loopback share,
  require its stored source to become unreachable when the mapping is
  disconnected, and restore the mapping before exiting.

### Controlled loopback SMB outage

Use a fresh control directory for each batch. In a normal same-human session,
run `windows-test-infra.ps1 -Outage prepare -OutageDirectory <directory>`.
The directory must be directly under the fixture root and named
`airk-test-outage-` followed by 16 hexadecimal digits. Preparation creates
its private directory and event log. Before the test batch, launch a single
owner-approved elevated PowerShell process with `-Outage batch -OutageDirectory
<directory>`.

In the normal test session, set `AIRK_TEST_SMB_OUTAGE_DIR` to that directory
and run `net-agent`, `net-toggle`, `net-return`, `net-eight` and `group-share`
in order. The harness requests each transition with a local file and waits
for the matching event. The controller removes only the verified disposable
share and recreates it with the setup ACL and options. The harness independently
checks the registered UNC path and verifies access on restore.

On harness failure, the controller restores the share in `finally` when it
receives the online request, a stop request, or its outage deadline expires.
To stop a batch early, create `batch.stop` in the private control directory
from the normal session. If the controller itself is forcibly terminated
during removal, `-Outage restore -OutageDirectory <directory>` checks the
last recovery event and restores the share from an elevated same-human session.
Keep the controller and its event log until access to the share is verified.
