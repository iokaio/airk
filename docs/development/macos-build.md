# Building and checking AIRK for macOS

## 1.9 Mac Neo readiness build

Start from a clean checkout of the intended source revision. For an unpublished
revision, verify and fetch a Git bundle into a separate checkout on the Neo.
Compare `id -u` with `stat -f %u /dev/console` over SSH before each batch. Reserve
space for the Cargo target, package staging and receipts after checking `df -kP`
on the destination volume. Use the pinned Rust toolchain, Xcode Command Line
Tools, Node 24.15.0, Python 3.11 or later and cargo-nextest 0.9.148. Run the
following from the source root on Apple Silicon. For Intel, use an Intel host,
`x86_64-apple-darwin` and its matching static ORT receipt.

Set `lane` to an empty, human-owned directory on the audited volume outside the
checkout, `ort_env` to the matching verified static ORT environment JSON, `minilm`
to the retained model profile parent, and `gte` to the verified Workbench model
cache. For native tests, create `native_lane` in the logged-in user's Darwin
per-user temporary directory from `getconf DARWIN_USER_TEMP_DIR`. Resolve it to
its physical path and verify the ancestry has no extended ACLs or foreign write
grants. Some tests create private fixtures beside their executables. The
[CI build order](ci-and-builds.md#split-products-admin-bundle-service-pair-and-universal-vsix-unreleased) and
[static ORT provisioning](../../scripts/provision-static-onnx-runtime.py) describe
how to prepare these inputs.

```sh
set -eu
umask 077
test "$(id -u)" = "$(stat -f %u /dev/console)"
export MACOSX_DEPLOYMENT_TARGET=13.3 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2
# Let Cargo create and tag its disposable target directory.
export CARGO_TARGET_DIR="$native_lane/cargo" CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export AIRK_BUNDLED_MODEL_DIR="$minilm" AIRK_TEST_MODEL_DIR="$minilm/minilm-l6-v2-fp16-v1"
export AIRK_GTE_MODEL_CACHE="$gte" AIRK_PROCESS_DIAGNOSTICS=1 PYTHONDONTWRITEBYTECODE=1
export TMPDIR="$native_lane/tmp" AIRK_PRIVATE_CENSUS_BASE="$native_lane/census"
mkdir "$lane/evidence" "$lane/staging" "$TMPDIR" "$AIRK_PRIVATE_CENSUS_BASE"
mkdir -p artifacts
ulimit -Sn 4096
target=aarch64-apple-darwin

with_ort() {
  python3 -B scripts/static-runtime-environment.py --environment-file "$ort_env" --target "$target" -- "$@"
}

python3 -B scripts/provision-local-model.py --destination "$minilm"
python3 -B scripts/package-workbench-model.py --cache "$gte"
python3 -B scripts/build-admin-assets.py --output "$lane/evidence/admin.json"
with_ort python3 -B scripts/build-service-runtime.py --profile release \
  --destination "$lane/runtime" --staging-parent "$lane/staging" --admin-inventory "$lane/evidence/admin.json"
python3 -B scripts/package-native.py --target "$target" --runtime-dir "$lane/runtime" \
  --output artifacts/macos-readiness-native
python3 -B scripts/workbench-scoring/gte-mac/package-unsigned.py dmg --target "$target" \
  --runtime-dir "$lane/runtime" --native-dir artifacts/macos-readiness-native/publish \
  --output artifacts/macos-readiness-dmg
```

The runtime builder applies its normal ad hoc app seal for native execution.
The DMG is an unsigned readiness artifact. Run the native client and install
smokes against the exact runtime, then the platform regressions selected by CI.
Both smokes stage the original macOS pair and its sealed manifest.

```sh
python3 -B scripts/check-service-clients.py --runtime-dir "$lane/runtime" --files 16 --model \
  --report "$lane/evidence/clients.json"
python3 -B scripts/check-service-install.py --runtime "$lane/runtime"
with_ort cargo clippy -p airk-cli --no-default-features --all-targets --locked --timings --target "$target" -- -D warnings
cargo clippy -p airkctl --all-targets --locked --timings --target "$target" -- -D warnings
cargo nextest run --profile ci --test-threads 2 -p airk-process -p airkctl --locked --timings --target "$target"
with_ort cargo nextest run --profile ci --test-threads 2 -p airk-cli --no-default-features \
  --features local-inference --lib --test native_read_retry --test legacy_native --test pdf_worker \
  --test unix_guardian --test native_worker_storage --test combined_reads --test explorer_assistance \
  --locked --timings --target "$target"
with_ort cargo nextest run --profile ci --test-threads 2 -p airk-host -p airk-endpoint -p airk-inference \
  -p airk-catalog-control -p airk-installer -p airk-supervisor -p airk-frontend -p airk-https -p airk-service \
  --no-default-features --features local-inference --lib --locked --timings --target "$target"
```

Save the commit and tree, tool versions, disk readings, command logs, test counts,
package manifests and checksums outside the target. Copy the Cargo timing reports
and available Nextest receipts out of the target. Once all workers have exited
and ownership is verified, run `cargo clean --target-dir "$CARGO_TARGET_DIR"`
on the Neo even if a check failed. Record the reclaimed space. Release signing,
notarization and installed acceptance use the [release workflow](release-workflow.md).

## Recheck the 6 December readiness failures

When the coordinator schedules the Neo, transfer the reviewed
`prep/macos-readiness` revision by Git bundle into a clean checkout. Use the
identity, disk and environment setup above through `with_ort`. Use a fresh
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

## Historical 1.8.14 build

**1.8.14 source implementation; unpublished and not yet Mac-qualified.** Build
and exercise the single-executable runtime on the intended architecture. Apple
Silicon preparation, portable tests or signing alone do not qualify Intel,
installed Code, model execution, upgrades or publication. Actual evidence and
remaining gates belong in the [working record](../releases/release-1.8.14.md).
The [dated predecessor guide](../history/reviews/macos-build-before-static-main-2026-11-07.md)
preserves the former pair/dynamic-library/copied-launcher instructions and results.

## Prerequisites and native layout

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

The modern payload contains `AIRK.app/Contents/MacOS/airk`, with embedded pinned
MiniLM/tokenizer assets and statically linked CPU ORT 1.22.1. There is no separate
`airk-embed`, copied `airk-launcher-image`, dynamic ORT library or external default
model payload. The main remains inside its signed app. Static channel plists,
legal notices and signed resources remain inventoried. Runtime schema 2 binds
one executable; the complete installer inventory independently binds all files.
Native project workers may use the same image: one distributed executable does
not promise a single OS process for every workload.

## Verified model and static ORT inputs

Provision verified inputs before Cargo; compilation cannot substitute an ambient
ORT installation or download model assets. For Apple Silicon (substitute the
Intel target on that native host):

```sh
python3 scripts/provision-local-model.py --destination target/local-vector-model --download
python3 scripts/provision-static-onnx-runtime.py --target aarch64-apple-darwin --destination target/static-onnx-runtime/aarch64-apple-darwin --download --download-tools --build --parallel 2 --environment-file artifacts/local/static-ort-environment.json
```

The environment JSON contains a receipt and an `environment` object. A reviewed
runner must supply only its five verified child-environment values:
`LIBONNXRUNTIME_NO_PKG_CONFIG`, `ORT_SKIP_DOWNLOAD`, `ORT_PREFER_DYNAMIC_LINK`,
`ORT_LIB_LOCATION` and `ORT_LIB_PROFILE`. Do not source/evaluate the JSON as shell
code or export the entire wrapper. Hosted runners use `--github-env`; local
scripts must not forge a GitHub command-file context. The runtime builder
revalidates the receipt/archive identities and all five values. The historical
`provision-onnx-runtime.py` dynamic NuGet libraries cannot satisfy this build.
See [static provisioning](../../scripts/provision-static-onnx-runtime.py) and
[contributor prerequisites](../../CONTRIBUTING.md).

After setting that verified child environment, one coordinated Cargo owner runs:

```sh
npm ci --ignore-scripts --no-audit --no-fund --prefix packages/vscode
cargo fmt --all --check
python3 scripts/dev-check.py -p airk-cli --features local-inference --target-dir target
python3 scripts/build-service-runtime.py --profile release --destination artifacts/local/macos-1.8.14/runtime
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

Routine CI builds Linux, Windows and Apple Silicon on PRs; main builds Intel and
may promote authenticated identical-tree candidates. Each Mac's selected CLI
regressions use shipping `local-inference` features, with a separate no-feature
component compile. Static input provisioning, release-main build, managed HTTPS
client/model/Stop checks and native/VSIX verification remain required. Full
workspace and extended campaigns retain their documented opt-in scope. See
[CI selection](ci-and-builds.md#checks-selected-by-the-change).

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
The explicit `check-runtime-upgrade.py --semantic-old` branch additionally
requests real predecessor model/vector work and identity preservation; default
coverage remains lexical. Mac native graceful exit does not provide Windows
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
branch is recorded as a successful semantic or Mac upgrade.

Use reviewed index setup and the current Search scope / Index library / Index
sets flows. One Explorer per window, automatic compatible AIRK host handoff,
dismissed notices, typed source-change busy refusals without mutation replay,
Stop/uninstall ownership and exact-owned fixture cleanup remain installed tests.
Mac login consent/registration, signed upgrade/rollback, offline extracted-ticket
behavior, source preservation, semantic inference and Intel execution require
their own receipts. See [installation](../product/setup/service-installation.md),
[extension behavior](../product/setup/vscode-extension.md) and [current release gates](../releases/release-1.8.14.md).

## Native direct-manager acceptance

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

The dated predecessor guide retains CI 41380069062 attempts 1/2, later cold-client
fixes and authenticated historical Mac successes. Their exact source/artifacts
do not qualify the current 1.8.14 tree. Earlier Neo Developer ID/copied-launcher
observations are historical schema-1 evidence. Current Windows installer, Mac
Neo build/model/sign/notarize/installed-editor and independent Intel qualification
must be recorded as actually run, failed, skipped or unavailable. No compiler
or Docker is needed on an end user's Mac, but that packaging goal does not replace
those release gates.
