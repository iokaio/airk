# Contributing to AIRK

## Clone to checks

From a clone with the prerequisites below installed, run `pwsh -File scripts/bootstrap.ps1 --download` on Windows or `sh scripts/bootstrap.sh --download` on Linux/macOS.
Omit `--download` to verify supplied offline inputs and use only cached Cargo/npm dependencies; `--check-only` checks installed tools without provisioning or creating logs.
`--no-tests` provisions/verifies and builds; `--fast` skips Clippy and does not satisfy full phase acceptance.
The wrapper reuses pinned provisioning/build/test owners, changes no global tools/PATH and starts no installed AIRK service.
Per-run logs, actual suite summaries and a JSON receipt are under ignored `artifacts/bootstrap/`; on failure start with its last step log and the actionable prerequisite message.
Fresh-machine duration and test counts depend on platform/cache/source and are **not yet qualified**; historical phase counts are in the [ledger](docs/research/implementation-v190.md).
Skipped tests and separately gated fixtures remain visible in the [ignore inventory](docs/development/testing/ignore-triage.md); a completed wrapper run is not installed-editor or cross-platform qualification.

Bootstrap also requires cargo-audit 0.22.2, cargo-deny 0.20.2 and cargo-vet 0.10.3.
Prepare these tools explicitly using the [dependency-check setup](docs/development/dependency-advisories.md#contributor-setup-and-offline-checks).
The wrapper checks their exact versions and runs the canonical dependency gate before provisioning or building project dependencies.
Offline results disclose that npm advisories and fresh/yanked Rust coverage were not checked; they cannot qualify a fresh release audit.

Main normally promotes the merged PR's tested Linux, Windows and Apple Silicon candidates for an identical source tree and builds macOS Intel; see [CI and builds](docs/development/ci-and-builds.md#checks-selected-by-the-change). The narrowly pinned [1.4.4 release-tool repair](docs/development/release-workflow.md#pinned-144-release-tool-repair) is the only other exception to rebuilding native candidates on main. Complete diff, version, ancestry and runtime-identity checks must prove that only the permitted release tooling/tests/docs changed. Its PR/main gates still run quick checks and all four host contract suites; source or extension changes restore normal CI. It applied only to the pinned 1.4.4 source and cannot apply to 1.5.0 or later sources; removing its tooling is a separate change.

**Current installation policy.** Complete the owned predecessor's uninstall
before installing, including when reinstalling the same build. The new install
has its own identity and starts with empty data, state and catalogs. Reopen the
editor to use the current service. Add sources and index them explicitly after
installing. Original source files remain in place. Qualify exact shutdown,
resumable removal, owned-artifact cleanup and the empty successor before
claiming installed acceptance. Keep native and extension versions and lockfiles
synchronized for each candidate. Compatibility work begins after 1.9, using 1.9
as its first baseline. [Installation and recovery](docs/product/setup/service-installation.md#workbench-clean-reinstall)

**Candidate builds** use a matched `airksvc` service and lightweight `airk` CLI. The service runs MiniLM and gte on the CPU with Candle 0.11.1. It embeds both models as pinned FP16 safetensors.

Prepare the cache before Cargo with `python -I -B scripts/provision-local-model.py --source-directory <publisher-inputs> --destination <cache>`. Set `AIRK_BUNDLED_MODEL_DIR` to the absolute cache path for subsequent commands. To verify a populated cache, omit `--source-directory`. [Model provisioning](docs/product/indexing/embedded-models.md) · [Build gates](docs/development/ci-and-builds.md)

Contributions to code, extraction fixtures, retrieval quality and documentation are welcome. Read the [architecture](docs/architecture/architecture.md) and [roadmap](docs/history/superseded/roadmap.md) before choosing a change. Small focused pull requests are easiest to review; discuss changes to collection identity, index formats, MCP contracts and default dependencies in an issue first.

## Development

Install Git, Rust 1.100.1 as pinned in [rust-toolchain.toml](rust-toolchain.toml), native C/C++ build tools for Tree-sitter grammars, and PowerShell 7 for repository checks. On Windows use the Visual Studio C++ build tools; macOS uses Xcode command line tools; Linux needs a C/C++ toolchain. Python 3.11+ is needed for the complete packaging/release contract suite and third-party license bundles, not running AIRK.

For the native Mac workflow and architecture-specific release steps, see [the macOS build guide](docs/development/macos-build.md). For the app and extension together, see [Windows build/review](docs/development/windows-local-build.md). Extension development also needs Node.js 24.15.0/npm; use `npm ci --ignore-scripts --no-audit --no-fund --prefix packages/vscode` and `npm test --prefix packages/vscode`. `npm run compile` compiles the host modules with `tsc` and bundles the extension with the pinned esbuild. esbuild works without install scripts through its locked optional platform packages. New host modules must be added to the `MODULES` list in `scripts/package-extension.py` (paths below `out/`, including `airkctl/...`), and new bundles to `BUNDLES`. Import index modules by name (`./airkctl/index`), not by directory: the packager applies the isolated update loader's `x`, `x.js`, `x.json` resolution rule and refuses anything else.

### Checked Windows execution

For the same-user campaign execution rule, dot-source
`scripts/dev/assert-human-execution.ps1` in the verified human shell. Call
`Assert-AirkHumanExecution -ExpectedSid <human-SID>` to verify the effective
user, default owner and current-session Explorer owner. Before each write, call
`Assert-AirkOutputParent -Path <absolute-output> -Root <approved-root> -ExpectedSid <human-SID>`;
then audit each output with `Assert-AirkCreatedOutput` using the same arguments
before consuming it. Create and audit missing parents one level at a time.
Include child-process outputs and caches. The helper is read-only and refuses
foreign owners, ambiguous paths and unsupported access policies; it does not
repair permissions, confine processes atomically or enumerate outputs for you.
Run its focused controls with `pwsh -NoProfile -File scripts/tests/test-human-execution.ps1`.

Assign one Cargo owner per host and target directory. Windows and Mac Neo may
build concurrently with separate targets; never share a target between concurrent
owners. Reuse warm targets. Independent tests with isolated state can run in
parallel, while resource/latency qualification retains its prescribed isolation.

### Local product builds (split, Windows)

The split products are built locally, before CI, by three wrappers (split plan §10.5.1, U21/U37). Each requires `-ForceBuild`, writes a fresh timestamped folder under `artifacts/` (never reusing an earlier artifact; the Cargo target and npm caches are still reused), stops at the first failing step with a non-zero exit, prints the produced file and its receipt, and never installs, starts, trusts or publishes anything:

```powershell
pwsh -NoProfile -File scripts/build-local-installers.ps1 -ForceBuild -Iscc $reviewedIscc
pwsh -NoProfile -File scripts/build-local-service-installer.ps1 -ForceBuild -Iscc $reviewedIscc
pwsh -NoProfile -File scripts/build-local-vsix.ps1 -ForceBuild                # universal VSIX
```

Set `$reviewedIscc` to the path returned by the [Inno Setup provisioner](scripts/inno-setup/README.md).

- **Service installer** (`build-local-service-installer.py`): checks Cargo, rustc, Node/npm, PowerShell 7, Git and the authenticated Inno Setup closure; runs the admin bundle check (`scripts/build-admin-assets.py`: `npm ci` and `npm run check` in `packages/admin`); builds one matched `release-local` pair of `airk` with shipping inference and lightweight `airk` through `build-service-runtime.py`'s Cargo owner (with the `airk` dependency proof and the verified model cache); stages the §9.5 layout and compiles `installers/windows/airk-service.iss`. By default, the implemented local Artifact Signing adapter (`scripts/local_signing.py`) uses the existing Azure CLI credential and pinned `scripts/signing-identity.json` policy/client to sign fresh copies of both images, the Inno uninstaller and the outer EXE. It verifies the signed runtime before sealing the payload and retains local signing receipts; unavailable signing access fails the build. `-Unsigned` explicitly produces a labeled `...-UNSIGNED-installer.exe` packaging check that setup refuses to install. Output: `artifacts/local-service-installer/<time>/`.
- **VSIX** (`build-local-vsix.py`): checks Node/npm and Git; runs `npm ci --ignore-scripts` in `packages/vscode`, the I2 generated-type drift check (`python scripts/dev/contract_types.py i2 --check`), `npm run compile`, then `scripts/package-extension.py`. It needs no native build and no installed service, but final packaging still requires the genuine current-tag qualified native publication capture matching the compiled model catalog. Output: `artifacts/local-vsix/<time>/`.
- Both refuse a version before the split threshold (`split_receipts.SPLIT_VERSION`, 1.8.24). The 1.9.0 source version meets it; honor the agreed version increment rather than bumping again for each local build.
- A separate tested Windows pair can be signed with `sign-native.py --local-artifact-signing --runtime-dir <tested-pair>` and consumed by `package-native.py --local-artifact-signing --signed-dir <signed-copy>`. These explicit flags retain local provenance; default hosted readers still refuse local receipts. The EXE wrapper selects its local adapter automatically. See [native signing](docs/development/native-signing.md) for complete commands and unchanged trust/qualification gates.
- Historical status at 12 November 2026 (not current readiness): the wrappers' command construction, ordering, fail-fast and build-only behavior are covered by mocked Python cases (`scripts/tests/test_local_wrappers.py`), and the VSIX packager had produced and verified a real universal VSIX from the compiled extension. At that checkpoint, no full wrapper run, Cargo build, ISCC compilation, signing or local installation had been performed.

### Local Rust iteration

The local helper checks formatting first, then runs scoped Clippy for the affected owner with Cargo timings enabled and warnings denied:

```console
python scripts/dev-check.py -p airk-store
```

If formatting already passed for the same edits, `--skip-fmt` reuses that completed check. Scoped iteration uses `--no-default-features`; `--features` adds the explicit comma-separated features needed by the change. An explicit broad pass is `python scripts/dev-check.py --workspace --all-features`. `--target-dir` selects an existing persistent target, including the isolated P10 target; otherwise keep the same checkout's target warm between runs. Coordinate one Cargo owner among parallel agents and queue compilation, Clippy and tests. Do not precede Clippy with `cargo check` for the same feature/target configuration; the separate lightweight-main check below remains a required gate.

The helper defaults to Windows development incremental compilation on (`CARGO_INCREMENTAL=1`) and off on other hosts (`0`); use `--incremental on` or `--incremental off` for an explicit per-run override. This is a local development choice, with no change to release profiles or CI qualification. Avoid routine Windows `cargo clean` or fresh target directories. Batch required Mac Neo checks over its existing SSH connection, preserve the complete results/timing reports, and run `cargo clean` there after testing even if a check failed, to recover its limited drive space.

Structural steps ([simplification plan](docs/history/campaigns/simplify/simplify-plan.md)) compare selected test identities and outcomes, never counts: `python scripts/dev/test_identities.py record --output <file> -- <cargo test selection>` records them per test binary, and `compare` reports added, removed and changed identities. `python scripts/dev/simplify_metrics.py` prints the plan's structural metrics; they are reported, never gates. The S5 boundary gates are enforced: `python scripts/dev/boundary_check.py` fails on an unreviewed `#[path]` mount, `include!` of Rust source or orphan file, a workspace crate edge outside the allowed list, or a module joining or merging a top-level module cycle. Its expectations live in `scripts/dev/boundary-exceptions.json`. A change there is a reviewed diff; `--write-baseline` regenerates it from the tree only for that review, keeping existing reasons. Leaving a cycle always passes, so shrink the baseline in the same change that untangles a module.

Two receipt helpers support the ledger. `python scripts/dev/receipt_runner.py --tier T0 <name> <command…>` runs one check and writes a receipt (consumed-input digests before and after, selected-test count, Cargo timings and nextest JUnit copies) to the ignored `artifacts/split/receipts/`; a recognized test execution command that selects no tests fails. Cargo `build`, `check` and `clippy` target selectors such as `--test` and `--bench` compile targets and do not claim runtime test selection. Before launching the child it flushes an immutable `<name>-start.json`, the exact runner source and a provisional `<name>.json` with `status: started` and `passed: false`. The start records the exact command, selected source/command/runtime hashes and timestamp; it remains evidence of an attempt if the runner is killed. A started receipt never qualifies a completed run, and the same name cannot be replayed over retained evidence. SIGINT/SIGBREAK or KeyboardInterrupt finalizes an interrupted, nonpassing receipt and returns 130; `exit_code` and `child` describe only the direct child actually observed, while `runner_exit_code` records the wrapper's disposition. A missing child exit or descendant settlement is never invented. Uncatchable termination can leave the provisional receipt; inspect retained processes and diagnostics before starting another Cargo owner. `python scripts/dev/cli_golden.py capture --binary <exe> --cases fixtures/cli-golden/cases.json --out <file>` records exit status, stdout and stderr for each reviewed case, with and without `AIRK_ERROR_FORMAT=json`, against owner-only fixture folders, normalizing machine paths and user names; `compare <expected> <actual> [--replace OLD=NEW]` checks a later capture against it.

Every helper invocation includes Cargo `--timings`. On the next necessary build or Clippy run, record the exact command, selected packages/features/targets, persistent target directory, incremental setting, elapsed time, result and timing-report location. Retain evidence outside the target before Neo cleanup. Use those observations to investigate cost; do not launch speculative benchmarks or broad builds just to compare workflow settings. A scoped pass proves only its selected configuration. Required workspace, lightweight component, in-process inference, applicable legacy-helper, runtime, packaging and release checks below remain in force.

### Required qualification

```console
cargo fmt --all --check
cargo check -p airk-cli --no-default-features --all-targets --locked
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
python scripts/build-service-runtime.py --destination target/service-runtime --profile debug
cargo build --workspace --locked
cargo test --workspace --all-features --locked
python scripts/check-service-clients.py --runtime-dir target/service-runtime --files 16 --model
pwsh -NoProfile -File scripts/check-repo.ps1
python scripts/dev/boundary_check.py
python scripts/dev/d6_archive_docs.py --check
python scripts/license-notices.py --output target/notices --release
python scripts/dependency-audit.py
python -m unittest discover -s scripts/tests -v
git diff --check
```

Routine Linux CI uses pinned cargo-nextest 0.9.148 with the checked-in `ci` profile and all features, followed by serial `cargo test --doc --workspace --locked`; local `cargo test` remains supported. Windows and macOS run focused process, CLI library, installer and retrieval regressions with `--no-default-features --features local-inference` and two test processes, exercising the shipping in-process inference path. A separate scoped `--no-default-features --all-targets` CLI compile gate retains lightweight component coverage; it does not qualify the distributed runtime. Linux CI shares one nextest slot across CLI integration tests so their native fixtures can use the runner without competing with one another. Other hosts share that slot across five native integration binaries. Library tests can run in parallel. Existing process diagnostics are retained on failure. Full workspace Clippy/tests/doctests on those hosts are opt-in qualification. Feature-enabled tests cover the in-process inference owner; explicit legacy helper components retain predecessor coverage. The modern runtime builder separately verifies the sealed main, embedded model execution and static import inventory. Kernel inference/cache performance regressions now live in `crates/airk-kernel/tests/vector_performance.rs`: run that target with `--features local-inference -- --ignored --test-threads=1` and `AIRK_TEST_MODEL_DIR` set to the absolute directory of verified offline assets; Cargo starts integration tests from the crate directory. They are component measurements, separate from the native client and helper qualification scripts. CI builds/tests native binaries on Windows, macOS and Linux and checks the container recipe on Linux. Report what actually ran, including unavailable checks. The local Windows result alone does not qualify all platforms. See [CI and downloadable native candidates](docs/development/ci-and-builds.md) for the explicit architecture matrix, build credentials and spending controls.

PR CI builds and tests native candidates on Linux x64, Windows x64 and Apple Silicon, plus the container, extension and contract checks. macOS Intel runs after merge on main. When the main tree is identical to the merged PR's tested merge ref, main promotes that PR run's three native candidates and builds only Intel. A main push that changes dependency, toolchain, Docker, nextest or CI inputs, or that cannot authenticate the PR producer, rebuilds all four targets. Native builds and runtime validation use separate jobs with a verified same-run payload handoff. Routine managed MCP validation runs one full pass plus two extra cold-client regression passes; qualification runs three full passes. The earlier Intel failure and correction remain historical evidence; 1.8.23 hosted qualification remains pending. Failed passes are not retried. Rerun all CI jobs for a complete release attempt: successful build jobs can reuse their exact earlier payload and passed regression evidence in that run; `fresh_build` disables reuse. See [native build reuse](docs/development/ci-and-builds.md#native-build-reuse-and-darwin-failure-diagnostics).

Hosted CI builds and tests Linux and Windows on the AIRK-only 8-core runners `airk-linux-8` and `airk-windows-8`, Apple Silicon on `macos-15-xlarge` and macOS Intel on the standard `macos-15-intel`; the container job also uses `airk-linux-8`. These runners are billed, so every other job stays on a free standard label, and a change to that placement needs the repository owner's approval. See the [build matrix](docs/development/ci-and-builds.md#build-matrix). Test concurrency kept the limits the suites were qualified under.

The local hosted-runner reproduction defaults to four logical processors. The macOS Intel runner and the free standard runners are smaller than a workstation; see [runner specifications](https://docs.github.com/en/actions/reference/runners/github-hosted-runners). Deadline races and memory pressure on those hosts may not appear on a high-core workstation. Before a PR that touches native service, MCP, installer or smoke-test code, run `pwsh -File scripts/ci-local.ps1` on Windows. It builds a fresh source-sealed runtime (a modern main, or an explicitly selected historical pair), then repeats the managed MCP, native-client and installed-process smokes five times while every child process is restricted to four processors. `-Cores`, `-Repeat`, `-Load` and `-Suites` adjust it; `-SkipBuild` reuses `artifacts/runtime/x86_64-pc-windows-msvc`; add `-RuntimeDir <path>` to select a separately staged versioned runtime without replacing that default. Its logs stay in ignored `artifacts/ci-local/`. Native test reads must use the shared typed-retry helpers in `packages/vscode/src/test/nativeReadRetry.ts`. A raw MCP call that must run exactly once, such as a deliberate negative test, needs a `// native read:` comment that gives the reason. Every native error assertion includes the reply. `scripts/tests/test_native_read_contract.py` enforces these rules.

Routine CI excludes three current long workload/measurement tests through the nextest profile's default filter. The historical fourth, `measure_small_and_larger_sparse_catalog_edits`, retired with its uncalled prototype in accepted R2 commit `69677a29`; see the [experiment decision](docs/history/v2-incremental-catalog-experiment.md). It is not pending CLI coverage or a renamed current campaign. An explicit **CI** dispatch with `qualification` enabled restores the full workspace on every native host, container workspace tests, the full installed-runtime extension lifecycle/multi-project suite, and extended campaigns. Routine container builds run image smoke without duplicating the Linux workspace suite; use `--build-arg AIRK_QUALIFICATION=true` for local container qualification. To run the complete non-ignored suite locally with nextest, add `--ignore-default-filter`; ordinary `cargo test` remains unfiltered. All native release builds, managed-install/MCP smoke and package verification remain routine gates. Record manual multi-project/multi-editor release checks separately from automated qualification.

With Docker available, use `docker build --target test -t airk:local-test .` for the Linux test stage, then `docker build -t airk:dev .` and `python scripts/check-container.py --image airk:dev` for an isolated one-container smoke test. It creates/removes only its uniquely named test container and volume.

## Changes and fixtures

Native-owner fast-path tests require a supported write boundary. In a sandbox or shared temporary namespace with foreign write grants, set `AIRK_PRIVATE_CENSUS_BASE` to an isolated, owner-controlled test directory with inheritable owner permissions; both the store and actual-process fixtures support it. Do not change a user's existing directory ACL or accept foreign writes to obtain eligibility. Ordinary developer directories may use strict verified-read fallback. Windows read/execute sharing is compatible with the native write boundary; it does not establish per-object confidentiality. Record initial capability failures and the qualified fixture rerun separately.

For the checked Windows service-client preflight, also set `AIRK_PRIVATE_CENSUS_EXPECTED_SID` to the verified human SID. The private base must already grant access only to that human, SYSTEM and Administrators. The harness checks the inherited access policy and audits the fresh outputs before cleanup.

On Unix, inspect the test shell's descriptor limits with `ulimit -Sn` and `ulimit -Hn` before full native qualification. The 64-channel capacity fixture needs more than the 256-descriptor soft limit inherited by some macOS SSH shells. If the existing hard limit permits it, use `ulimit -Sn 4096` in the owned test shell before starting the suite. This changes only that shell and its children; do not change global limits or reduce the fixture's concurrency or assertions. Preserve any initial limit-related failure separately from the qualified rerun.

`AIRK_TEST_MODEL_DIR` selects the verified `minilm-l6-v2-fp16-v1` profile directory. `AIRK_BUNDLED_MODEL_DIR` selects its parent directory. `setup-local-test.py` has no native fixtures: its tests are mocked and run no service. Current service pairs supplied through `AIRK_TEST_BINARY` are qualified through the managed runtime/client/installation fixtures.

- Keep Rust source under `crates/`, extension source under `packages/vscode/`, and add an SPDX Apache-2.0 header to original Rust, TypeScript/JavaScript, TOML, Python, PowerShell and YAML files. Preserve third-party licenses.
- Add meaningful tests for parsing, provenance, budgets, collection isolation, persistence or failure behavior. Use original tiny fictional fixtures.
- Update support tables and documentation with behavior. Grammar loading alone does not establish complete language coverage; document partial extraction.
- Keep `Cargo.lock` tracked. New dependencies need license/provenance review and a reason that fits the local retrieval scope. Do not add remote inference, external database requirements or automatic provider fallbacks.
- Do not copy source from Munarium, VCP or `temp/`. Future reuse requires a separate reviewed decision and attribution. Do not include private corpora, state snapshots, credentials or local reference files in submissions.
- Edit standing agent rules in [AGENTS.md](AGENTS.md). Claude Code 2.1.277 and later can read it directly. [Claude Code project instructions](https://code.claude.com/docs/en/memory.md#agents-md)

## Candidate and release versions

Follow [versioning](docs/development/versioning.md) before distributing a changed installable candidate or preparing a feature/fix PR. The release source version is **1.9.0** for Workbench. The release notes track the installed gate and publication and retain the earlier source-candidate record under Development history. [1.9.0 release notes](docs/releases/release-1.9.0.md)

Earlier versions 1.8.35 ([record](docs/releases/release-1.8.35.md)); 1.8.34 ([record](docs/releases/release-1.8.34.md)); 1.8.33 ([record](docs/releases/release-1.8.33.md)); 1.8.32 ([record](docs/releases/release-1.8.32.md)); 1.8.31 ([record](docs/releases/release-1.8.31.md)); 1.8.30 ([record](docs/releases/release-1.8.30.md)); 1.8.29 ([record](docs/releases/release-1.8.29.md)); 1.8.28 was not used; 1.8.27 ([record](docs/releases/release-1.8.27.md)), 1.8.26 ([record](docs/releases/release-1.8.26.md)), 1.8.25 ([record](docs/releases/release-1.8.25.md)), 1.8.24, the first split build ([record](docs/releases/release-1.8.24.md)), and 1.8.23 ([record](docs/releases/release-1.8.23.md)) are dated history.

The workspace, Admin and extension manifests and lockfiles are synchronized at 1.9.0. Verify agreement with `python scripts/release-version.py check --expected 1.9.0`. Do not repeat that bump for the same candidate or relabel earlier binaries. The [task ledger](docs/history/campaigns/simplify/one-process-ledger.md#manual-test-installer-correction-10-november-2026) and [release-readiness ledger](docs/history/campaigns/simplify/release-readiness.md) retain exact validation identities and limits. Candidate build, package checks, installed acceptance and platform qualification remain separate. Local/manual testing does not waive full main CI before publishing.

## Before a release PR

Before creating a release PR, qualify the candidate in Windows and WSL on the maintainer's workstation and on Mac Neo. Run the debug Rust suites on all three. PR and ordinary manual CI run the release canary after local qualification. The container smoke covers the Linux install path. Record each step's commands, commit, counts and receipts in the campaign ledger, including any unavailable check.

1. **Windows source qualification.** Run every quick-job gate on the candidate commit:
   - `python scripts/release-version.py check`;
   - `pwsh -NoProfile -File scripts/check-repo.ps1`;
   - `python scripts/dev/boundary_check.py`;
   - `python scripts/dev/d6_archive_docs.py --check`;
   - `git diff --check`.

   Then run the [Required qualification](#required-qualification) above: workspace Clippy with `-D warnings`, the workspace Nextest default profile, the Admin and VS Code `npm test` suites, `python -m unittest discover -s scripts/tests` and the VSIX stage-only packaging check. Report failures that predate the change separately, with evidence from the base commit.
2. **Linux source qualification in WSL.** Run workspace Clippy, the debug workspace Nextest `ci` profile with all features, and the doctests. Use a WSL2 Linux environment on the same workstation, limited to 2 CPUs and 7 GB of memory. That is the small-runner size this step was defined for; hosted Linux CI now runs on the 8-core `airk-linux-8` runner, so the local limit is the stricter check. Either use a container on Docker Desktop's WSL2 backend with `--cpus 2 --memory 7g`, or use a dedicated WSL distribution. Never change the global `.wslconfig` that the maintainer's other distributions use.
   - Mount a fresh clone, not the maintainer's working checkout.
   - Before the first run, find the distribution's virtual disk and swap file and the physical volume they live on, and budget their growth against the disk floors in [AGENTS.md](AGENTS.md#disk-space-and-fixture-retention).
   - Remove the container images and volumes afterwards.
   - Do not relax deadlines, assertions or retries to pass. A failure that only the small runner shows is a finding to fix, not a reason to loosen the test.
3. **macOS source qualification on Mac Neo (`192.168.68.60`).** Before the SSH batch, verify that the SSH UID matches the logged-in human's UID. Use the pinned toolchain and provisioned model inputs to run `cargo nextest run --profile ci --workspace --all-features --locked --timings` on the candidate commit. Use a dedicated Cargo target and retain receipts outside it. Verify that the compiler processes have exited and clean that target after the batch, including on failure. [Execution and disk rules](AGENTS.md#working-procedure)
4. **Installer and installed suite on Windows.**
   - Build the signed candidate installer, the portable zip and the VSIX ([Local product builds](#local-product-builds-split-windows)). Verify their signatures, contents and the model smoke test, and record their SHA-256 values.
   - On this workstation, uninstall the previous AIRK with its own uninstaller. The uninstall must succeed; a failure is a release blocker.
   - Run the guarded integrated suite (`scripts/integrated-suite`) from a disposable install of the candidate. It refuses the default installation by design.
   - Tear the disposable install down, and confirm that the install slot, startup task and PATH are clean.
   - Reinstall the candidate for the maintainer, and reindex the evaluation project.
   - Record the search scoring timings on the installed service, compared with the previous candidate.
5. **The maintainer's manual checks.** The maintainer works through the release's manual checklist on the installed candidate, for example `docs/campaigns/workbench-v2/ui-manual-verification-1.9.md`. Any failed item blocks the PR, unless the maintainer explicitly defers it as a known issue.

After all five steps pass on unchanged inputs, run hosted CI once for confirmation before creating the release PR.

## Submitting

Explain the concrete behavior change, relevant tests and limitations in the PR. Original contributions use Apache-2.0. Sign your commits using the [Developer Certificate of Origin](https://developercertificate.org/):

```console
git commit -s
```

The sign-off belongs to the authorized human contributor. Do not invent author identities or add agent signatures. Disclose borrowed material and review all submitted code. Community participation follows the [code of conduct](CODE_OF_CONDUCT.md); sensitive reports follow [SECURITY.md](SECURITY.md).


### CPU-only runtime in 1.9

1.9 ships the CPU runtime only. Workbench scoring uses the embedded FP16 gte
model on CPU on every platform, and embeddings run on the CPU pool
([decision 86](docs/campaigns/workbench-v2/decisions.md)).


## Agent command reference

Run from the repository root with pinned toolchains and provisioned inputs. Select the affected crate/features/tests; these commands are a menu, not a mandatory full run for every edit.

Restore the locked Admin and extension dependencies and run `npm run compile --prefix packages/vscode` before full Python discovery under `scripts/tests`. The extension compile recreates its disposable `out/` directory and records the hashes of its sources and emitted files. The VSIX staging tests and packager check that receipt against the current checkout.

| Purpose | Command |
|---|---|
| Format / verify | `cargo fmt --all`; `cargo fmt --all -- --check` |
| Scoped Rust check (Clippy) | `python scripts/dev-check.py -p <crate>` plus needed features/targets |
| Scoped tests | `cargo nextest run --profile ci -p <crate> --locked --timings -E '<test expression>'` (add required features/target directory) |
| Integration preflight | `python scripts/check-service-clients.py --runtime-dir <matched-debug-pair-dir> --files 16 --model --report <receipt.json>` |
| Doctests | `cargo test --doc --workspace --locked --timings` |
| Extension type check / build | `npm run compile --prefix packages/vscode`; tests: `npm test --prefix packages/vscode` |
| Admin build / verify / tests | `npm run build --prefix packages/admin`; `npm run check --prefix packages/admin`; `npm test --prefix packages/admin` |
| Read-surface parity | Use the [per-surface selections](docs/product/interfaces/read-interface-parity.md#current-per-surface-selections) for CLI/session, MCP, Admin and Workbench |
| Final workspace gate | `cargo clippy --workspace --all-targets --all-features --locked --timings -- -D warnings`, then `cargo test --workspace --all-features --locked --timings` |
| Package tested native pair | `python scripts/package-native.py --target <native-target> --runtime-dir <tested-pair-dir> --output artifacts/<fresh-output>` |
| Package compiled universal VSIX | `python scripts/package-extension.py --channel stable --output artifacts/<fresh-output>` |
| Repository / whitespace checks | `pwsh -NoProfile -File scripts/check-repo.ps1`; `git diff --check` |

For a transport-parity failure on a retained 16-file Windows client fixture, the fixture owner may start its existing private installation and run
`python scripts/check-service-clients.py --runtime-dir <matched-debug-pair-dir> --retained-agent-parity <fixture-root> --report <fresh-private-json>`.
The diagnostic verifies service, CLI, and source identities and captures both native agent reads on MCP, the local JSON API, and CLI. The owner starts and stops the private installation separately.

`AIRK_TEST_TIME_SCALE` multiplies adopted fixture wait budgets with a positive
integer. It defaults to 1 locally and CI sets it to 4. Use the shared Rust or
Python test helper for service startup, indexing and readiness waits. Keep
product request timeouts and timing assertions outside the scale.

Nextest is pinned to `0.9.148`; the `ci` profile disables retries and excludes long campaigns by default. Final qualification restores excluded campaigns with `--ignore-default-filter` when using Nextest and runs doctests separately.

Build the matched debug pair with `python scripts/build-service-runtime.py --destination <matched-debug-pair-dir> --profile debug` after provisioning both model checkpoints and sealing Admin assets. See [required qualification](CONTRIBUTING.md#required-qualification) and [split build order](docs/development/ci-and-builds.md). The builder stages matching `airksvc`/`airk` images and metadata; do not mix binaries from separate builds. Packaging consumes tested artifacts; full local build wrappers are in CONTRIBUTING.md.

Do not run `cargo check` before an equivalent Clippy run; it compiles the same code twice.

## Agent validation matrix

Select checks by changed behavior and the claim being made, using the owning contract, actual callers and active plan. Confirm selectors/features against live source. Combine applicable rows; broaden only for changed dependencies, unexplained failures or uncovered acceptance criteria. This is a selection aid, not an approval gate.

| Change | Checks | What it proves |
|---|---|---|
| Prose or agent instructions | Relevant content and links, repository check for root `AGENTS.md` and absence of root `CLAUDE.md`, and whitespace | Documentation consistency, not runtime behavior |
| Rust in one crate | Format, scoped dev-check and focused regressions, including refusal/recovery; report selected count | Selected crate behavior in the tested configuration |
| Built-in Workbench scorer | [Model qualification](#built-in-workbench-scoring) with the verified five-file cache and `gte-model-tests` | Tokenizer, CPU inference, ordering, memory and the Windows fixture layout |
| Platform-only Rust | Scoped Clippy first on that platform, then affected regressions | Changed platform path only |
| Component interface/state/invariants/lock order/test commands | Applicable checks plus owning CONTRACT.md update | Contract and implementation remain aligned |
| Shared native contract | Reviewed contract and fixtures landed before consumers; affected consumer checks | Agreed shape/semantics and exercised consumers |
| Structural move | Exact bytes for digested/persisted formats, parsed equality elsewhere; unchanged test identities/assertions; rerunnable script for large moves; affected embedded/package checks | Preserved behavior at measured boundaries |
| CLI/session, Admin, Workbench or MCP reads | [Per-surface selections](docs/product/interfaces/read-interface-parity.md#current-per-surface-selections), full-result/input comparisons through canonical handlers and affected real transports; document inapplicable operations | Equivalent exercised inputs/results; mocks alone do not qualify transport parity |
| Frontend callback/view | Typecheck, affected behavior tests, regenerated asset verification; embedded/package consumer checks when qualifying an artifact | UI logic; artifact checks additionally cover shipped bytes |
| Harness/script | Focused script tests and affected consumers; no unrelated native rebuild | Harness behavior, not fresh native qualification |
| Installer, persistence or process ownership | Cheap failure/recovery regressions, then affected real process/platform/artifact checks on reviewed inputs | Ownership/recovery at the exercised boundary |
| Release or platform outcome | Final workspace gate, doctests, runtime/package checks and active plan's qualification campaigns | Only the qualified platforms/artifacts; scoped passes do not replace final gates |

### Built-in Workbench scoring

Run the model lane with `gte-model-tests` and the service build's `AIRK_BUNDLED_MODEL_DIR`. For tests that open the gte cache directly, set `AIRK_TEST_GTE_PAYLOAD` to the absolute path of its `gte-reranker-modernbert-base` directory. Use the verified service pair for the Windows production-layout smoke.

```console
cargo nextest run --profile ci -p airk-retrieval -p airk-service --lib --features airk-retrieval/gte-model-tests,airk-service/gte-model-tests --locked --timings -E "test(gte_)"
cargo nextest run --profile ci -p airk-cli --test i4_fixture --features gte-model-tests,test-i4-fixture --locked --timings -E "test(isolated_i4_scores_screen_context_from_the_built_in_cpu_model)"
```
