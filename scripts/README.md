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
- `python -B scripts/package-portable.py --native-dir <C7 publish dir>
  --vsix-dir <matching VSIX publish dir> --output artifacts/<fresh dir>`
  produces a Windows or macOS ZIP or a Linux tar.gz with the selected
  channel's VSIX. Its manifest binds the same native bytes used by the
  corresponding installer. See the [portable plan](../docs/history/superseded/alt-installers.md).
- [Release media](release-media.py) validates the public screenshot URLs and
  bytes from published GitHub release asset metadata. The Marketplace publisher
  checks them against the signed assembly, and the downloads page stages those
  same PNGs. See the [release workflow](../docs/development/release-workflow.md).
- [Bearing study tools](bearing-study/README.md): retained actor and replay tools,
  opportunity counting, pilot checks and route fixtures.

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

Repository checks run [the Linux peer custody lint](dev/check-native-peer-custody.py).
It checks the Workbench attestation sources for Linux start ticks or direct
numeric process lookups outside the native peer owner.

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

The private evaluation fixture uses [process_owner.py](arbiter-answer-eval/process_owner.py) to launch its observer, retain a bounded log and record descendant settlement on its host.

Use the private macOS packager to assemble unsigned DMG or portable ZIP candidates from a verified native pair. [macOS build and check procedure](../docs/development/macos-build.md)
