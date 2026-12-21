# Build and review the Windows app and VS Code extension

For 1.9, build a matched `airksvc` service and `airk` CLI, then package the universal UI-only VSIX separately. Install the service before trying the editor client. [Contributor build instructions](../../CONTRIBUTING.md) · [Windows installer](../../installers/windows/README.md) · [1.9.0 release packages](../releases/release-1.9.0.md#platforms-and-packages)

The [1.8.14 manual-test record](../releases/release-1.8.14.md) describes the earlier bundled-extension build and its installed-editor evidence.

The [1.8.7 predecessor record](../releases/release-1.8.7.md) consolidates the earlier unpublished 1.8.0-1.8.6 work and retains its dated preparation and publication evidence. At that preparation checkpoint, the stable version was [1.7.6](../releases/release-1.7.6.md). These and the prior 1.4.x build records retain their original scope.

MCP clients connect to the service's loopback HTTP endpoint (`http://127.0.0.1:<port>/mcp`); the matched AIRK pair serves lexical and document reads. Project workers and the source watcher run inside the service process. The Windows service manager starts the approved main image directly. See the [local HTTP API](../product/interfaces/local-http-api.md) for discovery, port fallback and the guards that remain.

Recognized existing agent configurations can migrate only when their original saved authority and configuration preimage are verified. Ambiguous configurations require review; migration must not invent a grant or narrow a multi-project connection to the active folder. Restart external clients after their connection changes. Serialization tests are not installed-client qualification; retain actual editor and platform results separately.

For this checkout's **scoped developer Codex setup**, `scripts/setup-local-test.py`
accepts an explicitly approved runtime pair, the running service's control
directory and an explicit read scope:

```console
python scripts/setup-local-test.py --runtime-dir <verified-runtime> --approved-sha256 <inventory-sha256> --control-dir <service-control-dir> --index <index> [--index-set <set>] [--apply-config] [--report artifacts/local/<run>/agent-setup.json]
```

It verifies the approved inventory, then runs only the pair's `airk mcp
status` and `airk mcp config codex --project-folder <checkout>`, and smoke-tests
the HTTP endpoint with the named scope on every read (`--workspace-default`
reads the checkout's existing workspace default instead; it creates none).
Without `--apply-config` it prints the exact manual entry and changes nothing.
With it, the script needs exactly one `--index` or `--index-set`, and asks `airk mcp connect codex
--in <folder or group> --project-folder <checkout>` to write the project entry (the endpoint URL and the response-mode
header only), keeps the complete native outcome, and never retries an uncertain
one. It creates no index, selection, registration, credential or enrollment,
does not edit configuration itself and never touches user-level configuration or other clients' files.
The earlier single-helper, connection-enrollment and launcher-cleanup forms
were removed with the credential (local trust plan, phase B).

Historical October 25 manual-test checkpoint: cleanup, help and live-status changes used 1.4.0. The later 1.4.1 installer candidate is also historical; follow [versioning](versioning.md) and [1.8.14 candidate notes](../releases/release-1.8.14.md). Those earlier Windows checks do not replace installed-editor acceptance or native macOS/Linux qualification. The historical catalog advertised 29 tools. The current agent interface offers scoped reads. See [the MCP catalog](../product/interfaces/unified-mcp.md).

Historical October 25 onboarding follow-up: automatic trusted-workspace setup was covered by extension regressions and package closure checks. The current working build uses [explicit index setup and search selection](../product/setup/service-project-setup.md); opening a trusted folder does not register or index it. Earlier installed-editor receipts and the manual-dialog harness below retain their original VSIX scope.

From the repository root, build the matched native service and CLI.

    pwsh -NoProfile -File scripts/build-windows.ps1

The builder checks the model-free dependencies and imports for both images. The build receipt binds the pair to the sealed Admin assets. [CI and native builds](ci-and-builds.md)

The existing npm test step compiles the current extension before Python packaging
contracts inspect its runtime module closure. Stale output from an earlier build
cannot substitute for that compilation, and the wrapper adds no duplicate compile.

Indexing requires reviewed setup and accepted work. Pause and manual-indexing choices remain authoritative.

## Verify Windows executable version properties

Cargo compiles the version resources for `airk.exe` and `airksvc.exe` with the
Windows SDK's `rc.exe`. Use the Visual Studio developer environment to select
the SDK, or set `RC` to the full compiler path when needed. To read the
built executables' version fields as Windows exposes them in Properties,
run this check with the Cargo workspace version and the build output directory.

```powershell
pwsh -NoProfile -File scripts/tests/test-windows-version-resource.ps1 -RuntimeDir <build-output> -Version <workspace-version>
```

## Developer prerequisites

- Windows x64 and PowerShell 7.
- Git, rustup and the repository-pinned Rust toolchain.
- Visual Studio C++ tools with MSVC and the Windows SDK for the native Rust target.
- Node.js 24.15.0 (the CI version) and npm; VSCE requires Node 22 or newer.
- CPython 3.13.7 and NumPy 2.3.2 to convert the pinned publisher weights.
- Initial network access for locked Cargo/npm dependencies and missing Rust components.
- VS Code 1.140+ with its `code` launcher on PATH, only for editor testing/review.

The universal 1.9 VSIX uses VS Code’s JavaScript runtime and connects to the separately installed AIRK service. End users do not need the developer toolchain. The packaged Windows service installer is signed. [Publication checks](../releases/release-1.9.0.md#publication-2026-12-13)

## Results and repeat builds

Every run creates a fresh ignored `artifacts/local/<timestamp>-<id>/` directory:

| Path within the run | Contents |
|---|---|
| native/publish/ | Native ZIP, native manifest and SHA256SUMS |
| vscode/publish/ | Matching VSIX, extension manifest and SHA256SUMS |
| build.log | Original local build/check output |
| result.json | Native/VSIX paths and whether checks/editor tests ran |
| vector-check.json | Real-model/DiskANN verification and process measurements |

The verified schema-2 main-only runtime is in the run's `runtime/` directory. The script prints its main executable path, the VSIX path and the build directory. It leaves prior run directories intact and never deletes index state or source files. Intermediate staging and compiler outputs are not distributed.

If you deliberately want to omit routine checks during an iterative build:

```powershell
pwsh -NoProfile -File scripts/build-windows.ps1 -SkipChecks
```

Compilation, real-model/DiskANN verification, embedded-model and static-import validation and native/VSIX archive verification still run. `result.json` explicitly records that routine checks were skipped and points to the vector verification report.

For constrained-CPU checks against a newly built runtime, `scripts/ci-local.ps1` uses the same verified model cache and accepts `-ModelSourceDirectory`. Reuse an already sealed runtime explicitly with `-SkipBuild -RuntimeDir <runtime-directory>`; this does not qualify it as a fresh build. Fresh builds use a new run directory and preserve previous outputs.

## Connect this checkout for local agent testing

Use **Connect Coding Agent** after explicitly reviewing index setup and search scope. The current setup writes the `http://127.0.0.1:<port>/mcp` URL and the response-mode header and preserves other server settings; no certificate trust step is needed. Do not create a new stdio launch entry for 1.8.14. The native CLI, Workbench and MCP share the same reviewed authority and complete read contracts. See [service project setup](../product/setup/service-project-setup.md) and the [local HTTP API](../product/interfaces/local-http-api.md).

## Review in an isolated editor

```powershell
pwsh -NoProfile -File scripts/build-windows.ps1 -OpenReview
```

This installs the generated VSIX in a separate extensions directory and opens a private VS Code profile with a copy of the public project-a fixture. It does not install into or alter your normal profile. The extension looks for AIRK in your own user account, so the private window uses the AIRK that is installed there. To look at the views without it, set `airk.runtime.nativeExecution` to `false` in the private profile.

To install the reviewed package into your normal profile later, use **Extensions: Install from VSIX** and choose the printed VSIX path. Installation is not performed in the normal profile by this script. VS Code skips a VSIX whose version is already installed, so a rebuilt package with an unchanged version looks installed while the old code keeps running. Use `scripts/install-local-vsix.ps1` (or `scripts/install-local-vsix.sh`) instead. It runs `code --install-extension <vsix> --force` and verifies that the installed code matches the VSIX. A forced reinstall is an update, not an uninstall, so AIRK's uninstall cleanup does not run. A running VS Code on Windows locks the installed folder, so close every VS Code window before a same-version reinstall; a higher version installs beside the running one without closing it. The 1.8.14 loader reloaded AIRK after detecting an extension replacement. A window still running an older extension needs VS Code to activate the new loader first; use **Restart Extensions** in VS Code’s Extensions pane for that one-time transition.

## Check the packaged extension in VS Code

```powershell
pwsh -NoProfile -File scripts/build-windows.ps1 -RunEditorTests
```

The build then installs its VSIX in private VS Code profiles and runs the cases `setup` and `update` of the [installed extension suite](../../scripts/integrated-suite/vscode-extension.md). These cases need no AIRK. They show private VS Code windows for a short time.

With `-Airk`, `-DisposableInstallId` and `-Journey` it also runs `views`, `investigation` and `map-change` on a [disposable installation](testing/integrated-suite.md). The suite never uses your normal profile. A passing run says nothing about the Marketplace, a remote window or another platform.

## Troubleshooting

The pinned quick-status native smoke emits content-free attempt timing/outcome observations separately from confirmed recovery, without a diagnostic warm-up. It retains the first 64 attempts, a separate final confirmation and a dropped count; errors and unrecognized states never become confirmed availability. Native stage/hash counts remain unmeasured. These test observations do not establish a production latency improvement or cold filesystem-cache conditions.

- The script fails at the first unsuccessful tool/check; retain its build.log.
- Missing C/C++ compiler: install the Visual Studio C++ build tools/Windows SDK.
- Locked dependency restoration fails: check network/registry access; do not regenerate locks or enable dependency scripts just to suppress a failure.
- Missing native executable or platform mismatch: use the produced win32-x64 VSIX, not the raw TypeScript package directory. Native binaries are staged only during packaging.
- Writer lock after an interrupted native job: follow [operations and recovery](../operations.md); do not delete a live writer's lock.
- Index budget reached: manage unused collections or raise the machine-scoped soft budget, then Resume. Manual indexing intentionally overrides the soft limit.

Hosted equivalents and credentials are described in [CI and builds](ci-and-builds.md).

### Native replacement of a 1.9 installation

AIRK 1.10 replaces 1.9 without reading its indexes, so there is no carry-over
journey. `scripts/upgrade-rehearsal` installs a published 1.9 installer, replaces
it with the candidate and checks that the program changed, the old store stayed
untouched and the new service starts with no folders. See its
[README](../../scripts/upgrade-rehearsal/README.md).

### Installed-editor legacy scenario (retired)

**9 November 2026:** the native in-place catalog upgrade (P5) was removed, and
every pre-1.8.16 installation now takes the
[clean break](../product/setup/upgrade-rebuild-fallback.md). The automated `legacy` installed-editor
scenario depended on that upgrade's native roster (`index-catalog-upgrade.json`)
and imported legacy scope, so it could no longer produce or qualify a fixture.
By user decision it was retired: `scripts/prepare-native-editor-legacy.py`,
`scripts/native-editor-legacy.cjs`, the `AIRK_EDITOR_LEGACY_FIXTURE` input, the
`legacyUpgradeCoverage` summary field and their synthetic tests were removed.
Upgrades from old installations are tested manually in installed editors. The
earlier design and evidence remain in the
[fixture compatibility record](testing/fixture-compatibility.md) and Git history.

### Reviewed old-VSIX upgrade helper

`scripts/check-vsix-upgrade-editor.cjs` implements a separate reviewed real
old-VSIX/new-VSIX upgrade journey with a private driver. It has not been executed
for this checkpoint, and its contract tests are not upgrade acceptance.
**9 November 2026:** its imported-legacy HTTPS migration check (which read the
removed upgrade roster) was removed. When the old 1.8.7 setup indexed the
fixture, the journey now goes straight to the current Index library and reviewed
selection; it does not yet qualify the clean-break rebuild.
