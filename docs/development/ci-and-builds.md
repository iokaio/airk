# GitHub CI, native artifacts and spending controls

Qualify release changes on the hosts required by [Before a release PR](../../CONTRIBUTING.md#before-a-release-pr) and the current assignment. Pull requests and pushes to main run free feedback checks.
The manual **GitHub release** workflow builds the four shipping pairs once on
a nominated main commit. Its default run signs and assembles a rehearsal. A
later publication dispatch consumes that exact assembly. [Local qualification](../../CONTRIBUTING.md#before-a-release-pr) · [Release procedure](release-workflow.md)

## Checks selected by the change

| Event | Checks | Distributable builds |
| --- | --- | --- |
| Prose-only PR | Quick checks, final required gate and DCO | Zero |
| Other PR | Quick, Python contracts on four OS images, Admin and VS Code tests, lightweight Linux CLI compile and launch, one Windows and one macOS process fixture, required gate and DCO | Zero |
| Main push, manual or called CI | Same code checks | Zero |
| Manual GitHub release rehearsal | Four native build/test jobs, one base extension, restricted signing, the twelve release packages and assembly | One native pair per architecture |
| Manual publication | Reauthenticate the successful rehearsal, publish its signed bundle and verify the downloads site | Zero |

The PR classifier reads the complete base-to-head diff and treats a rename as
a removal and an addition. Only Markdown under `docs/roadmap/` and `docs/development/` and
the root README, CONTRIBUTING and AGENTS files qualify for the exemption. An empty or unrecognized diff selects code checks. The
**Required checks** gate runs even when a dependency fails and checks the
complete expected job set and each result. A missing result, failed job,
cancellation or unexpected skip fails the gate. **signed-off** is the separate
DCO check. [CI workflow](../../.github/workflows/ci.yml) · [Planner](../../scripts/ci-plan.py)

## Build matrix

| Host | Standard label | PR code feedback | Release rehearsal |
| --- | --- | --- | --- |
| Linux x64 | `ubuntu-24.04` | Quick, contracts, UI/extension and feature-light `airk --version` | Service and CLI, lexical indexing and search, Linux packaging, base extension and assembly |
| Windows x64 | `windows-2025` | Contracts and the token-user/default-owner fixture | Service and CLI, signing copy, Authenticode and installer |
| Apple Silicon | `macos-15` | Contracts and the child-process group fixture | Native arm64 service and CLI, Developer ID signing and notarization |
| Intel Mac | `macos-15-intel` | Contracts | Native x64 service and CLI, Developer ID signing and notarization |

Each release row builds a model-free runtime, runs the service self-test and exercises lexical indexing and retrieval through the matched CLI. Each platform reports its tests independently. The hosted rehearsal verifies the staged runtime and packages. Local qualification covers the installed lifecycle and abrupt-kill recovery before the release PR. The rehearsal builds no container image. [AIRK 1.10 does not run inside Docker](../releases/release-1.10.0.md#known-issues).


<a id="split-products-admin-bundle-service-pair-and-universal-vsix-unreleased"></a>

## Release products: admin bundle, service pair and packages

The checked Admin inventory precedes native compilation.
Each architecture builds the model-free `airksvc` and the lightweight
`airk` from `airkctl`. The builder checks the two images, import inventory,
compiled Admin assets. Its install manifest
binds the complete distributable payload. The runtime checks use the packaged
service and its corresponding CLI.

On Windows the build writes the pair directly into a fresh final runtime
directory. On the checked Windows workstation, pass `--staging-parent` with a
verified private sibling of the destination so the new runtime inherits the
human ACL. It runs probes there and writes `airk-install.json` last with an
atomic metadata replacement. Incomplete output cannot supply a verified
package. Publication never renames, moves or deletes a fresh image or a
directory containing one. Each downstream consumer that needs another copy
writes a new one. The packager streams the validated files into its ZIP,
verifies the member digests, then exercises an extracted copy. Runner teardown
owns the transient copies. This accommodates a hosted observer opening a
fresh executable. The Windows failure step identifies open files, PIDs,
images and parents. The hosted rehearsal is the proof for the actual runner
agent. [Builder](../../scripts/build-service-runtime.py) · [Native packager](../../scripts/package-native.py)

The extension job packages one platform-independent base extension. The
packaging jobs add each target's verified installer to it and publish only those
four VSIXs. The native
receipts bind the image and Admin inventories, version, commit, tree
and locks. Signing uses the tested native receipt and archive. Linux promotes
the existing archive. The release checks any channel change to the base
extension against its tested source. [Release workflow](../../.github/workflows/github-release.yml)

## Downloadable candidates

During rehearsal each native job uploads `airk-native-<target>-<commit>-<run>-<attempt>`
after its canary. The extension uploads
`airk-vsix-universal-<commit>-<run>-<attempt>`. Protected preflight checks the
workflow, exact commit, all four successful target jobs, the extension
jobs, and each artifact's GitHub ID and digest. The `universal` artifact is the base
extension. Signing jobs restore the verified
inputs from this record. The final assembly is
`airk-release-<commit>-<run>-<attempt>`. Candidate artifacts have seven-day
retention. Published assets use GitHub Releases. [Verify a published release](../product/setup/release-verification.md)

## Test execution and measurements

Local qualification owns workspace Clippy and debug suites, Windows installer
and guarded installed journeys, manual review and the broader product checks.
Use the native Windows workstation for the untrusted-junction fixture that an
elevated hosted account cannot exercise. For changes to the release scripts,
exercise their normal entry points locally on the relevant OS and run the
Python contract tests. The release rehearsal runs the native client fixture on all four architectures, including Intel. The packaging jobs also run the applicable checks on the assembled copies. Each PR therefore gives
earlier feedback on compilation and fixture behavior than on shipped native
behavior. Local diagnostic suites retain service-client and cold-start checks,
document tables, retrieval quality and storage lifecycle. Keep the known
configured-quota issue visible in the local qualification record. [Qualification commands](../../CONTRIBUTING.md#before-a-release-pr)

Decision 102 sets `AIRK_TEST_TIME_SCALE=4` on hosted tests and the default
is 1 locally. Scale fixture observation budgets only. Observe documented
readiness and accepted job receipts within a bounded deadline. Preserve
the applicable contract deadlines, failure detail and the original attempt count. The earlier scoped-status and scoring deadlines describe AIRK 1.9. A typed safe-read retry requires explicit replay safety or
an observation-stage refusal indicating that the query was never submitted.
Maintain canonical temporary-root and readiness behavior in the shared
harness helpers. [Workbench decisions](../campaigns/workbench-v2/decisions.md)

`scripts/benchmark-scale.py` measures a bounded synthetic workload through the
`airk` CLI. The qualification workflow runs it with `--binary` for the `airksvc`
image, `--airkctl` for the `airk` image of the same pair, `--files`,
`--command-timeout-seconds` and `--output` for a new directory. `--cpython`
adds a pinned public CPython release. The defaults are 16,384 files of 8,192
bytes and 1,800 seconds for each command. The run writes `report.json` to the
output directory, with `passed: false` when a command or a check fails.

## Native build reuse and Darwin failure diagnostics

The release reuses exact tested archive bytes across jobs. Diagnose a failed
row from that row's first failure and compare the same platform's checks
locally. A signing or assembly retry within the same run can use its earlier
complete native attempt. A partial rebuild with inconsistent candidate
attempts fails preflight. Inspect all platform results before deciding on a
retry. Historical PR promotion, Intel canaries and separate build/validation
jobs are described in the [Workbench ledger](../campaigns/workbench-v2/ledger.md)
and [1.8.7 release record](../releases/release-1.8.7.md).

## Repository-owner spending setup

PRs and rehearsals select only standard public runners. The configured larger
runner spend is **$0**. The owner caps larger-runner spend at **$10 per
release**, including retries. If a standard runner reaches a measured limit,
record that job's label, duration, disk and memory readings, the failing step
and expected charge before the owner changes placement for that row. There is
no paid-runner dispatch input. Reproduce functional failures locally. Allow
at most one operator-initiated retry after identifying the cause and checking
the remaining budget. Keep Actions storage and external signing charges
separate from runner minutes.

## Optional distribution credentials

Only the protected release jobs consume Windows Azure OIDC or macOS Developer
ID/notary credentials. GitHub release publication, Marketplace and Pages use
their own permissions. The separate manual scale/corpus workflow and standalone
Mac signing diagnostic cannot supply the canonical release producer. The
dependency audit retains its own scheduled and change-based triggers.
[Native signing](native-signing.md) · [Release workflow](release-workflow.md) · [Dependency audit](dependency-advisories.md)

## Storage concurrency and fixture capacity

**Earlier 1.8–1.9 fixture records.** For current index pressure policy use [storage quotas](../product/indexing/storage-quotas.md).

Windows concurrent publication exposed `SQLITE_PROTOCOL` with the bundled SQLite 3.53.2: its VFS classified canonical extended local paths (`\\?\C:\...`) as UNC network paths and selected shared-handle WAL locking. The exact upstream SQLite 3.53.3 bundle in [Cargo.toml](../../Cargo.toml) includes the [path classification fix](https://github.com/sqlite/sqlite/commit/2429af2e0ce2e4c643786f8d2533f79d974e3270). The [dependency notice](../../THIRD_PARTY_NOTICES.md) records the source pin and package versions. The store's `sqlite_wal` integration test exercises concurrent read transactions and connection churn on a canonical path longer than 260 characters, without AIRK retries. The kernel's `publication_v2` test additionally checks publication, pinned metadata and search consistency.

Retention lifecycle fixtures configure a 512 MiB root and 128 MiB default collection allowance **before initialization**. SQLite precharges its maximum page allowance, so leaving a tiny fixture at the production 256 GiB default can instead fail on changing hosted-runner physical capacity. All fixture collections share the explicit policy; pressure tests then set their deliberate tighter limits. The 200-edit plateau and exact retained-object assertions remain in place. Physical admission remains enforced.

Real index/provider pressure tests live in the kernel's unit harness so successful single-retry reclamation can use a private, instance-scoped test budget (30 seconds) without exposing a production setting. Their first publication contains real data, and manual mode preserves a known obsolete backlog; no preparatory timed cleanup determines whether reclaimable payloads exist. The index test first proves that the same publication fails with typed quota pressure in manual mode and releases admission without advancing the head. Separate tests exhaust the explicit one-second test budget before retirement authorization: both index and provider publication must then fail with typed quota pressure, preserve every generation and the head, report pending maintenance, and release reservations. Explicit bounded maintenance must recover before a new request succeeds. Provider invocation counts remain exactly one per request, including the failed automatic retry. The test budget field is absent from production builds.

Recovery and idle-worker tests inspect maintenance receipts and continue explicitly reported pending work within a finite pass limit. A single bounded maintenance pass does not promise complete cleanup. Fault tests drain setup backlog and, if a pass expires before the injected stage, continue pending maintenance without publishing until that stage is reached. The recovery test deliberately exhausts the deadline after retirement authorization, reopens again, and requires complete cleanup with zero pending intents, the exact protected generations/objects, unchanged publication identity and no leaked reservations. Failed or quota-blocked maintenance is rejected instead of retried. Reader-release tests likewise require eventual removal while preserving the active and predecessor revisions.

Usage accounting has a separate best-effort contract: successful and failed jobs can both lose optional observations when nonblocking locks or the 10 ms quota-admission budget prevent recording. Scheduler integration tests run in isolated processes and require exactly one persisted observation or one visible drop for each job, correct collection attribution, exact recorded work, and no extra observation for idle or disabled workers. Held usage locks deterministically exercise loss for successful and failed jobs. Exact payload, reuse, failure, revision-baseline, feedback and privacy assertions use the existing strict store path in unit fixtures; production admission budgets and behavior are unchanged.

### Current macOS I4 installed journey

`check-current-macos-install.py` is an opt-in driver for the actual current DMG
wrapper and I4 installation. Run it only on a matching native Mac logged in as
its standard human user, after reviewing the exact tested source pair, signed
pair, notarized DMG and installer manifest. It refuses occupied or retained AIRK
locations, processes and login definitions. The fixed pointer is resolved from
the native home; alternate accounts, `HOME` overrides and ACL changes do not
isolate this journey. Existing source checkouts remain untouched. Process
preflight parses PID, UID and the complete executable path, then matches only
current/retained AIRK executable basenames for this UID, as the native Mac
`PROC_UID_ONLY` audit does. Cached Python, Node or CMake below `airk-builds` are
not AIRK processes. Other users' AIRK rows are retained as observations and grant
no termination or cleanup authority.

```sh
python3 -B scripts/check-current-macos-install.py --allow-install --target aarch64-apple-darwin --runtime-dir <tested-source-pair> --signed-dir <verified-signing-directory> --installer <candidate.dmg> --manifest <installer.json> --approved-installer-sha256 <reviewed-dmg-digest> --approved-manifest-sha256 <reviewed-manifest-digest> --out <fresh-human-owned-evidence-directory>
```

The driver delegates artifact checks to the existing packaging/signing owners,
checks the complete mounted roster and canonical wrapper, then uses `--silent`
with fresh explicit program/data/state/cache/log roots. It validates native I4
and setup receipts, same-user service image/health, original-operation wrapper
reconciliation, actual Stop/Start and keep-data removal. Kernel events retain
original observation deadlines, rejecting read/kernel results at or after their
original boundary. Only an `ESRCH` registration race permits one read of the
original PID to establish actual absence; permission and other errors remain
unknown. Failures retain requests, mounts and diagnostics
without automatic replay or cleanup. Headless setup skips login startup. A disabled/pending Login Items registration is not disproved by
an absent launchd job, and native admission failures remain failures.

A real upgrade additionally requires all six `--previous-` inputs matching the
current input options, for a genuine strictly older independently approved
installer/source/signed pair. Without them `upgrade_exercised` remains false.
Successful original-operation reconciliation does not qualify interrupted
recovery, read transports, login consent, Intel or oldest macOS.
The older `check-macos-login.py` is historical schema-1 coverage;
`check-macos-direct-runtime.py` consumes schema-2 runtime operations and does not
qualify this current I4 journey. The new driver's mock/pure tests run with
`python -B -m unittest scripts.tests.test_current_macos_install -v`; they establish
harness guards only. Actual candidate execution remains a separate gate.

### Focused status and Mac loader regressions

The 1.10 split-bundle layout check is:

`python -B -m unittest scripts.tests.test_service_runtime_build.ServiceRuntimeBuildTests.test_split_mac_bundle_nests_and_signs_airkctl_before_the_bundle -v`

**Earlier AIRK status and loader fixtures.** The following selectors and commands record their original environment.

The earlier cold-status investigation used these commands:

```text
npm run test:status --prefix packages/vscode
cargo test -p airk-mcp quick_status -- --nocapture
python -m unittest scripts.tests.test_service_runtime_build.ServiceRuntimeBuildTests.test_development_mac_helper_loads_its_adhoc_signed_library -v
```

The process tests launch small Node children to verify actual exit codes, typed refusal handling, diagnostic preservation and admission deadlines. The Rust tests cover timeout, refusal and recovery without invented evidence; `quick_status_forwards_typed_admission_refusal_after_a_deadline_without_evidence` reproduces the hosted sequence deterministically: a deadline expires, then the abandoned query's admission slot causes an unsubmitted busy refusal that the frontend forwards unchanged.

Session reads in native tests go through `requestWithReadRetry` or `observeQuickStatus`, which repeat only a complete typed hint within the original deadline and report any other failure with a bounded copy of the reply. [The contract test](../../scripts/tests/test_native_read_contract.py) rejects unexplained raw native MCP calls and error assertions that omit the reply.

**Current local Windows timing.** Run `pwsh -File scripts/ci-local.ps1 -Cores 4 -Repeat 5` (add `-Load 2` for competing CPU work). Use `-SkipBuild -RuntimeDir <path>` to qualify a separately staged pair while preserving the default runtime directory. It restricts itself and every child process, including detached service roles, to the requested processors, then repeats the routine native smokes without retries. The earlier loader test ran an ad hoc signed helper and library on macOS.

**AIRK 1.10.** Run the model-free client preflight with `python scripts/check-service-clients.py --runtime-dir <runtime-directory> --files 16 --preserve-pair-metadata --report <report.json>`. The cold-client and full fixtures consume the original verified pair and recheck its install manifest after the run. The installed journey separately exercises the packaged service and CLI.

**AIRK 1.5.12.** For those process changes, routine native CI ran the offline installed-runtime lifecycle fixture. It verifies generated role executables and helper identity, real MCP EOF/abrupt client loss through stable and universal launchers, preservation of another live session and the shared service, and owned retirement. This focused installer gate covers the changed lifecycle on the existing four native hosts; it does not enable the broad opt-in qualification matrix.


## Isolated real-corpus measurements

`scripts/benchmark-real-corpora.py` measures the selected AIRK and BigDotNetProject repositories without modifying either source tree. Supply explicit corpus roots on every platform, an isolated release runtime from `scripts/build-service-runtime.py`, its independently recorded `airk-install.json` SHA-256, and a new report path outside the runtime and both source roots. Record the builder's source identity and command: the approved builder checks the main's dependency boundary and builds it without default features; a payload seal alone does not prove that feature selection.

```powershell
python scripts/benchmark-real-corpora.py --runtime-dir $runtime --runtime-sha256 $approved --airk D:/code/Github/airk --BigDotNetProject D:/code/Github/BigDotNetProject --report $newReport --excerpt-path README.md --samples 1
```

The one-sample default is for development smoke; request `--samples 30` explicitly for the comparison campaign. `--state-parent` defaults to the system temporary directory and must remain inside it. Runtime, control, indexes, logs and reports stay outside both source roots. The runner verifies the approved inventory, executable pair and compiled versions before corpus registration; it disables watchers and submits owned jobs once. Read-only Git-visible source identities are checked before and after work; a changed identity invalidates the campaign. Public reports contain aliases, opaque identities, aggregate counts, timings and fixed failure codes, never source paths, queries, excerpts or raw errors. Existing reports are not overwritten.

Modern single-main campaigns use the shared loopback HTTP client and exact reviewed scope; fresh-session timings measure a new MCP session, not a new frontend process or a cold filesystem. Historical schema-1 campaigns retain stdio and label their fresh-process basis separately. Managed reopen uses canonical exact-instance Stop followed by explicit Start, and uncertain Stop retains the owned fixture for inspection. Initial indexing, fresh MCP sessions, retained-index reopen and unchanged-source reconcile are separate observations. Each session records its exact first status reply before other tools; a transport/protocol failure retains timing and prior measurements and aborts without replay. Detailed diagnostics collect native observations only after the initial measured observations. Healthy reopen restarts the owned service once per corpus, records shutdown/start duration and the exact first frontend sample, then makes at most 32 separately counted independent availability observations before any remaining requested frontend samples. It retains failed first rows and records elapsed time from restart to each first usable probe; uncertain transport/protocol failures abort without replay. Cancellation runs after this healthy-reopen scenario, targets an unchanged reconcile and records when completion wins the race. An existing common `--excerpt-path` enables excerpt evidence; missing usable probes remain visible.

Reports identify probe order and lexical mode and retain an opaque query SHA-256 for comparison without query text. They record OS/release, architecture, logical CPU count and Python version; storage class, antivirus activity and effective affinity remain unmeasured, and cache eviction is not performed. Registration and indexing durations are recorded separately. The harness records the first native status reply before further diagnostic reads.

`completed` and exit zero mean the requested workflow completed, not that every probe succeeded. `observation_outcome` and bounded per-phase/per-probe counters retain native errors, transport failures, empty/typed-no-content results and missing observations even if later calls succeed. Initial-index polling uses counters plus first/error/usable/last events rather than an unbounded log. First-status summaries separately count requested sessions, recorded sessions, recorded first-call observations and missing observations; percentiles include recorded call durations with failures, not exclusively received native replies.

Expiration before submission is recorded as `budget_exhausted` with `submission=not_submitted`; an uncertain timeout after sending remains a transport failure and is never replayed. Cleanup retains fixed failed-stage labels and the owned-child reap outcome. A successful forced reap does not erase an earlier graceful-cleanup failure. The initial-index loop observes status and the accepted job, probes each kind until first usable, and then waits about 200 ms between turns; initial readiness times therefore include this measurement workload. A budgeted failure leaves later cohorts unmeasured and must not be reported as successful corpus qualification.

These measurements use an owned explicitly selected service, not the installed launcher. Fresh processes do not imply cold filesystem caches. Installed-editor state, modified-source incremental work, sustained interruption and background-audit interference require separate evidence. Tests of the runner are not native or corpus qualification; record approved runtime smoke and actual campaign results in the [optimization execution ledger](../history/optimizations.md).
