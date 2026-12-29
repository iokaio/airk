# Building and checking AIRK for macOS

<a id="19-mac-neo-readiness-build"></a>

## Build and check the AIRK 1.10 runtime on Mac Neo

Start from a clean checkout of the intended source revision. For an unpublished
revision, verify and fetch a Git bundle into a separate checkout on the Neo.
Compare `id -u` with `stat -f %u /dev/console` over SSH before each batch. Reserve
space for the Cargo target, package staging and receipts after checking `df -kP`
on the destination volume. Use the pinned Rust toolchain, Xcode Command Line
Tools, Node 24.15.0, CPython 3.13.7 and cargo-nextest 0.9.148. Run the
following from the source root on Apple Silicon. For Intel, use an Intel host,
`x86_64-apple-darwin`.

Set `lane` to an empty, human-owned directory on the audited volume outside the
checkout. For native tests, create `native_lane` in the logged-in user's Darwin
per-user temporary directory from `getconf DARWIN_USER_TEMP_DIR`. Resolve it to
its physical path and verify the ancestry has no extended ACLs or foreign write
grants. Some tests create private fixtures beside their executables. The
[CI build guide](ci-and-builds.md) describes the remaining prerequisites.

```sh
set -eu
umask 077
test "$(id -u)" = "$(stat -f %u /dev/console)"
export MACOSX_DEPLOYMENT_TARGET=13.3 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2
# Let Cargo create and tag its disposable target directory.
export CARGO_TARGET_DIR="$native_lane/cargo" CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export AIRK_PROCESS_DIAGNOSTICS=1 PYTHONDONTWRITEBYTECODE=1
export TMPDIR="$native_lane/tmp" AIRK_PRIVATE_CENSUS_BASE="$native_lane/census"
mkdir "$lane/evidence" "$lane/staging" "$TMPDIR" "$AIRK_PRIVATE_CENSUS_BASE"
mkdir -p artifacts
ulimit -Sn 4096
target=aarch64-apple-darwin

python3 -B scripts/build-admin-assets.py --output "$lane/evidence/admin.json"
python3 -B scripts/build-service-runtime.py --profile release \
  --destination "$lane/runtime" --staging-parent "$lane/staging" --admin-inventory "$lane/evidence/admin.json"
python3 -B scripts/package-native.py --target "$target" --runtime-dir "$lane/runtime" \
  --output artifacts/macos-readiness-native
python3 -B scripts/package-unsigned-macos.py --target "$target" \
  --runtime-dir "$lane/runtime" --native-dir artifacts/macos-readiness-native/publish \
  --output artifacts/macos-readiness-dmg
python3 -B scripts/package-local.py --target "$target" --runtime-dir "$lane/runtime" \
  --installer artifacts/macos-readiness-dmg/airk-<version>-"$target"-UNSIGNED-installer.dmg \
  --installer-receipt artifacts/macos-readiness-dmg/unsigned-candidate.json \
  --base-vsix <package-extension.py publish directory> --output artifacts/macos-readiness-packages
```

`package-local.py` writes the VS Code package around that image and the portable
ZIP. AIRK setup in the VS Code package refuses the unsigned image, so this package
checks contents only.

This run produces an unsigned disk image for packaging checks. Starting with the
signed AIRK 1.10.4 candidate, open the disk image in Finder and double-click
**Install AIRK** for the manual test. If macOS cannot verify the installer app,
close the alert and download a fresh copy of the signed candidate. Stop and
record the message if it recurs. [Signed Mac installer checklist](../testing/macos-installer.md)

For AIRK 1.10.3 and earlier, use the [Mac Terminal installation steps](../../installers/guide/installation.md#install-the-standalone-package-on-a-mac).

The runtime builder applies its normal ad hoc app seal for native execution.
Run the native client and install smokes against the exact runtime, then the
platform regressions selected by CI. Both smokes stage the original macOS pair
and its sealed manifest.

```sh
python3 -B scripts/check-service-clients.py --runtime-dir "$lane/runtime" --files 16 --preserve-pair-metadata \
  --report "$lane/evidence/clients.json"
python3 -B scripts/check-service-install.py --runtime "$lane/runtime" --preserve-pair-metadata
cargo clippy -p airk-cli --no-default-features --all-targets --locked --timings --target "$target" -- -D warnings
cargo clippy -p airkctl --all-targets --locked --timings --target "$target" -- -D warnings
cargo nextest run --profile ci --test-threads 2 -p airk-process -p airkctl --locked --timings --target "$target"
cargo nextest run --profile ci --test-threads 2 -p airk-cli --no-default-features \
  --features airk-cli/test-i4-fixture --lib --test native_read_retry --test legacy_native \
  --test unix_guardian --test native_worker_storage --test combined_reads \
  --locked --timings --target "$target"
cargo nextest run --profile ci --test-threads 2 -p airk-host -p airk-endpoint \
  -p airk-catalog-control -p airk-installer -p airk-supervisor -p airk-frontend -p airk-https -p airk-service \
  --no-default-features --lib --locked --timings --target "$target"
```

Save the commit and tree, tool versions, disk readings, command logs, test counts,
package manifests and checksums outside the target. Copy the Cargo timing reports
and available Nextest receipts out of the target. Once all workers have exited
and ownership is verified, run `cargo clean --target-dir "$CARGO_TARGET_DIR"`
on the Neo even if a check failed. Record the reclaimed space. Release signing,
notarization and installed acceptance use the [release workflow](release-workflow.md).

## Recheck the 6 December readiness failures

**AIRK 1.9 only, 6 December 2026.** The `--model` commands below require the earlier runtime and client fixture. In AIRK 1.10 use the model-free commands above.

When the coordinator schedules the Neo, transfer the reviewed
`prep/macos-readiness` revision by Git bundle into a clean checkout. Use the
identity, disk and environment setup above. Use a fresh
`lane` and a fresh `native_lane` for the test target and private fixture paths.
Retain the exact source identities for the rerun checkout and the runtime.

Run the focused Nextest and the two smokes as separate checks, with Clippy
before the native tests. For the two runtime smokes, reuse the retained arm64
runtime at `~/airk-builds/macos-readiness-f8ed0a236/runtime` once its manifest
matches the recorded digest. The patches change tests and harnesses. The
runtime remains the frozen `f8ed0a236` build.

```sh
runtime="$HOME/airk-builds/macos-readiness-f8ed0a236/runtime"
printf '%s  %s\n' \
  '9e8dd76e7a9c62f67bfbc3baf66ebc130eae329bf77a520f5c314db26db996c7' \
  "$runtime/airk-install.json" | shasum -a 256 -c
cargo clippy -p airkctl --all-targets --locked --timings --target "$target" -- -D warnings

cases='test(=cli::tests::library_json::library_json_catalog_apply_commands_keep_every_step) |
       test(=workbench_picker_status_job_supplies_eof_on_stdin) |
       test(=exact_entry_cli_refuses_shared_or_unreviewed_whole_file_retention) |
       test(=hook_install_refuses_existing_private_profiles_without_retention_eligibility)'
cargo nextest run --profile ci -p airkctl --locked --timings --target "$target" \
  --test-threads 2 -E "$cases" >"$lane/evidence/airkctl-recheck.log" 2>&1

# AIRK 1.9 historical model smoke. Use the model-free 1.10 check above.
python3 -B scripts/check-service-clients.py --runtime-dir "$runtime" --files 16 --model \
  --preserve-pair-metadata --report "$lane/evidence/clients.json" >"$lane/evidence/clients.log" 2>&1

python3 -B scripts/check-service-install.py --runtime "$runtime" >"$lane/evidence/install.log" 2>&1
```

The Nextest selection must run four cases, including the picker case from
`workbench_posix`. Record each exit status. If the client smoke receives
`scoped_connection_unavailable`, retain the original envelope and the
same-instance `resources` observation it logs. Compare resident limit and
count, memory reservation and RSS, pressure and pending provider drains.
Retain the corresponding native `connection_failed` log record. The harness
leaves that read failed and makes one bounded metadata observation.

For the routine native packaging checks left open at handoff, run the
lightweight CLI Clippy, native CLI Nextest and component Nextest selections
above. Retain timings and clean the Neo test target using the procedure
above after the batch. The [validation ledger](../campaigns/workbench-v2/ledger.md#6-december-2026--mac-neo-pre-19-readiness)
records the original frozen inputs and failures.

Both 1.9.0 DMGs shipped signed and notarized. The hosted Intel release canary exercised real-model search. Install lifecycle is qualified locally on Apple silicon, with a dated hosted Intel check and no physical Intel qualification. [Publication](../releases/release-1.9.0.md#publication-2026-12-13) · [Intel Mac limits](../campaigns/workbench-v2/known-issues.md#intel-mac-qualification)

## Historical 1.8.14 build

**AIRK 1.8.14 and 1.9 development evidence.** The following layout, model and signing details describe those builds. For 1.10 use the runtime above and the [current release workflow](release-workflow.md).

**1.8.14 source implementation; unpublished and not yet Mac-qualified.** Build
and exercise the single-executable runtime on the intended architecture. Apple
Silicon preparation, portable tests or signing alone do not qualify Intel,
installed Code, model execution, upgrades or publication. Actual evidence and
remaining gates belong in the [working record](../releases/release-1.8.14.md).
The [dated predecessor guide](../history/reviews/macos-build-before-static-main-2026-11-07.md)
preserves the former pair/dynamic-library/copied-launcher instructions and results.

## Prerequisites and native layout

**AIRK 1.8.14 model-bearing build.** The `local-inference` and `--model` recipe below is historical. See [the 1.10 build](#build-and-check-the-airk-110-runtime-on-mac-neo).

Use the repository-pinned Rust 1.100.1, Xcode Command Line Tools, Python 3.11+,
Node.js 24.15.0 and locked extension dependencies. PowerShell 7 runs repository
hygiene checks. Inspect the existing SDK/compiler with `xcrun --find clang` and
`xcrun --sdk macosx --show-sdk-path`; do not change global Xcode selection to make
a fixture pass. The builder requires `MACOSX_DEPLOYMENT_TARGET=13.3`. The actual
build SDK is separately recorded; using a newer SDK is not oldest-OS acceptance.

| Native host | Rust target | VSIX platform |
| --- | --- | --- |
| Apple Silicon | `aarch64-apple-darwin` | `darwin-arm64` |
| Intel | `x86_64-apple-darwin` | `darwin-x64` |

In the AIRK 1.8.14 bundle, the service and CLI stayed inside `AIRK.app/Contents/MacOS/`. The service embedded the models. Its builder inspected native imports, checked and exercised the models, and sealed the app resources and notices in the install manifest. [Model provisioning](../archives/product/indexing/embedded-models.md)

With the verified model cache selected, one coordinated Cargo owner runs:

```sh
npm ci --ignore-scripts --no-audit --no-fund --prefix packages/vscode
cargo fmt --all --check
python3 scripts/dev-check.py -p airk-cli --features local-inference --target-dir target
python3 scripts/build-service-runtime.py --profile release --destination artifacts/local/macos-1.8.14/runtime
# AIRK 1.8.14 historical model smoke. The 1.10 checker has no --model option.
python3 scripts/check-service-clients.py --runtime-dir artifacts/local/macos-1.8.14/runtime --files 16 --model
python3 scripts/check-service-install.py --runtime artifacts/local/macos-1.8.14/runtime
npm test --prefix packages/vscode
```

Keep one warm Cargo target per checkout; retain the exact command, source seal,
feature/target identity, logs and Cargo timings. Development Clippy defaults to
incremental off on Mac; release profiles are unchanged. These scoped commands
do not replace [required qualification](../../CONTRIBUTING.md#required-qualification).
The builder verifies embedded inventory, executes the real model smoke and
checks actual native imports. Link/build success alone is not model correctness
or installed-client readiness.

For space-limited Mac Neo, batch necessary checks through the existing SSH setup,
retain all evidence outside the target, then run `cargo clean` there after the
batch, including failures. This exception does not authorize routine cleanup on
other Macs. Preparation recorded for 1.8.14 recovered and reverified 51 consumer
archives, including real re2, while retaining the original 79-archive producer.
The earlier supplemental runner lost its exit observation and remains a failed
or unknown attempt; the explicit no-build recovery does not turn it into a fresh
build. SDK 26.5 and minimum deployment target 13.3 are distinct. None of those
static-library observations qualifies an AIRK link, model, installer or GUI run.
See the [implementation ledger](../research/one-airk-implementation.md).

## Package and sign the exact tested runtime

**AIRK 1.8.14 packaging and signing record.** For 1.10 use the [current release workflow](release-workflow.md).

Package the matching native architecture:

```sh
python3 scripts/package-native.py --target aarch64-apple-darwin --runtime-dir artifacts/local/macos-1.8.14/runtime --output artifacts/local/macos-1.8.14/native
python3 scripts/package-extension.py --target aarch64-apple-darwin --native-dir artifacts/local/macos-1.8.14/native/publish --output artifacts/local/macos-1.8.14/vscode
```

These commands verify complete payloads, executable modes, source/lock/build
receipts, actual embedded inference and the extension loader inventory. Ad-hoc
development signatures do not establish Developer ID trust, notarization or
Gatekeeper acceptance. Never copy the app-bound main out as an executable client.
MCP clients use the saved HTTPS endpoint; optional terminal integration forwards
to the approved main, and manager definitions target it directly in the bundle.

Release signing works on a fresh copy of this tested runtime with
`sign-native.py --runtime-dir <runtime>` and the exact approved identity. It
signs the main and enclosing app, verifies Developer ID/team/hardened runtime/
timestamp and the pinned public leaf, obtains Apple's explicit Accepted result,
then staples and validates the app ticket. No modern helper/dylib/launcher copy
is manufactured. Full legal/resource/runtime/VSIX inventories remain intact.
See [native signing](native-signing.md) for explicit local keychain selection and
CI's ephemeral keychain. Certificate/keychain preparation and publication require
their own authorization; no credentials belong in logs or repository files.

Signed VSIX promotion replaces the native subtree/wrapper without recompiling
host/UI/parser files. Loader inventory changes only the native-wrapper digest;
reviewed product manifest fields and other module digests remain unchanged.
Installed Code's top-level `__metadata` and JSON formatting are the only allowed
manifest rewrite. Apple trust, payload integrity and actual Code acceptance are
separate checks.

## CI, upgrades and installed-client acceptance

**AIRK 1.8.14 and 1.9 evidence.** For current lexical canaries and signed packages, see [CI and builds](ci-and-builds.md).

PRs and main run Python contracts on both Mac architectures and a small Apple Silicon process fixture on code changes. The release rehearsal builds each native Mac pair once, verifies installation, model search and abrupt-kill recovery, and supplies the tested archive to its respective signer. [CI selection](ci-and-builds.md#checks-selected-by-the-change)

Hosted signing imports the protected `macos-signing` identity into a temporary
keychain, validates its exact public leaf and matching identity, preserves the
original search list and removes temporary credentials after success or failure.
Signed release/promotion verifies the complete tested native and compiled VSIX
graph. A local keychain path is not proof of which certificate CI imported.

Actual installed-client acceptance must cover normal CA validation, protected
credentials, saved-port conflicts, exact native scope and complete canonical
read results. Internal AIRK HTTPS success does not qualify Code's trust cache or
an external client. Current Code credential command inputs require no environment
reload; actual cold/running-host transport observations remain separate gates.
Do not remove quarantine, disable TLS/signature checks or spoof HOME to pass them.
An isolated Code profile is not a new OS user.

Checkpointed upgrades preserve canonical state, original requests and source
bytes. Old multi-process adapters disclose committed-store/verified-exit
boundaries rather than pretending old runtimes implemented the new protocol.
Mac native graceful exit does not provide Windows
HANDLE/Linux pidfd census or global all-process proof. For automatic removal of
authenticated obsolete process images, the installer retains a read-only Mach
task-name right, obtains its native audit token and uses the kernel's atomic
PID/idversion signal API. It never requests debugger/task-control rights or
signals a numeric PID after a path check. This later-added API is discovered at
runtime: macOS 13.3 remains the deployment minimum, but older systems without
the API must release predecessors through authenticated graceful shutdown or
Service Management. A stalled owner produces
`macos_atomic_process_stop_unavailable`; it is not silently declared stopped.
The first failed graceful attempt remains bounded diagnostic evidence in the
upgrade journal even if a later exact-image hard stop succeeds. No unexecuted
branch is recorded as a successful Mac upgrade.

Review index setup, scope selection and index sets in Management. Workbench
editor activation, compatible AIRK host handoff,
dismissed notices, typed source-change busy refusals without mutation replay,
Stop/uninstall ownership and exact-owned fixture cleanup remain installed tests.
Mac login consent/registration, signed upgrade/rollback, offline extracted-ticket
behavior, source preservation, semantic inference and Intel execution require
their own receipts. See [installation](../product/setup/service-installation.md),
[extension behavior](../product/setup/vscode-extension.md) and [1.8.14 gate record](../releases/release-1.8.14.md).

## Native direct-manager acceptance

**AIRK 1.8.14 record.** For 1.10, use the [build and check above](#build-and-check-the-airk-110-runtime-on-mac-neo).

On the selected standard user's Mac GUI session, current schema-2 acceptance is:

```sh
python scripts/check-macos-direct-runtime.py --runtime <signed-runtime> --approved-sha256 <independently-selected-inventory-digest> --evidence-parent <existing-private-directory> --allow-preview-registration
```

This explicitly authorizes the otherwise unused preview registration for the
owned fixture. The script verifies the actual payload and native manager
identity, exercises direct main execution and HTTPS sessions, and retains
uncertain ownership evidence. Existing foreign registrations remain refused.
The old `check-macos-login.py` fixture only accepts schema-1 1.4 payloads and
copied-launcher behavior; it cannot qualify the current runtime. Record actual
consent, signing/notarization, upgrade/rollback and installed-editor results
separately when those paths are exercised.

## Prior failures and remaining evidence

**AIRK 1.8.14 record.**

The dated predecessor guide retains CI 41380069062 attempts 1/2, later cold-client
fixes and authenticated historical Mac successes. Their exact source/artifacts
do not qualify the current 1.8.14 tree. Earlier Neo Developer ID/copied-launcher
observations are historical schema-1 evidence. Current Windows installer, Mac
Neo build/model/sign/notarize/installed-editor and independent Intel qualification
must be recorded as actually run, failed, skipped or unavailable. No compiler
or Docker is needed on an end user's Mac, but that packaging goal does not replace
those release gates.
