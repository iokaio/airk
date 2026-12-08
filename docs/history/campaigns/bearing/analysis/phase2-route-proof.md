# Bearing phase 2 Cargo route proof

**Gate failed on 1 December 2026.** Windows Claude Code delivered the fixed note before the next newly generated action in 4 of 5 switch-on trials. The switch-off control delivered 0 fixed notes in 1 trial. The background run missed delivery, and a separate delayed capability reply made the installed adapter send the event without its receipt. Those two failures stopped the run before 20 trials. Twelve Haiku sessions, including controls and setup checks, recorded USD 0.01036518 in Claude Code's cost receipts. Each session was capped at USD 0.08.

## Live client results

Claude Code 2.1.330 launched the installed AIRK 1.8.211 adapter from `<HOME>/AppData/Local/AIRK Service/program/bin/airkctl.exe`. The service ran in a separate private catalog containing only a small Rust fixture. The installed registrar wrote `"bin/airkctl.exe" hook claude-code`. With that registration, Git Bash exited 127 on the failed Bash tool's hook because the relative executable was missing from the fixture directory. With absolute registration, the stock adapter and stock service produced an A21 receipt for the named failed test in a direct warm run. Claude recorded the ordinary receipt at transcript row 26 and its next final answer at row 34.

For the fixed note, a private pipe forwarded the installed adapter's original request to the stock service. The harness substituted fixed text only when the service admitted an instance-fenced A21 reply for the fixture's completed failure. The installed adapter rendered the reply and Claude Code recorded it. The harness used the existing explicit-test prompt gate to get an admitted A21 reply. These trials test that delivery path, which phase 3 would use for a prompt-independent fact. [Fixture and harness](../../../../../scripts/bearing-study/README.md#phase-2-cargo-route)

| Trial | Completed failure at service | Fixed note and next generated action |
| --- | --- | --- |
| Warm service, immediate final | Yes | Note row 25, final answer row 33 |
| Warm service, next Bash call | Yes | Note row 26, Bash call row 33 |
| Parallel Bash calls | Yes | Note row 27, final answer row 38. The sibling call shares the original request and is excluded |
| Background Bash run | No | Launch receipt had unknown completion. Claude later showed exit 101 without a failed-Cargo hook event |
| First session after service restart | Yes | Note row 26, final answer row 33. The new service reported 389 ms of process uptime before launch |
| Warm service, fixed-note switch off | Yes | No fixed note |

The background launch had `run_in_background: true` and a `backgroundTaskId`. Claude later received the failed task notification and read its output through a separate Bash call. The launch's receipt could not establish that failure, and the output-reading call carried no Cargo receipt. The restart trial exercised a new service instance with its catalog retained. Its setup and pre-tool hooks contacted the instance before the failed command.

### Background completion follow-up, 1 December 2026

A fresh Claude Code 2.1.330 session registered inert `Notification`, `TaskCompleted`, `PreToolUse`, `PostToolUse`, and `PostToolUseFailure` hooks. The background launch and the subsequent output read each emitted `PostToolUse:Bash`. Exit 101 appeared between them as a `task_notification` stream message and a `queued_command` transcript attachment. No configured notification, task-completion or failure hook ran. The client used a separate Bash `cat` call to read the result. The session made no `BashOutput` or `TaskOutput` call.

The output-reading hook can add context, but it describes `cat` and its result. A receipt for the original Cargo invocation would need separate proof linking the task identity, original argv, exit status and output. The queued notification offered no command hook for a receipt in this run. Claude documents `TaskCompleted` for its task-list and team lifecycle, and `Notification` offers no model-context return. [Claude Code hook reference](https://code.claude.com/docs/en/hooks)

The first probe limited the catalog to Bash. A second probe used the default tool catalog, which listed neither `BashOutput` nor `TaskOutput`. It again recorded exit 101 as a queued notification and the output read as `PostToolUse:Bash`. The two probes cost USD 0.00407225. Their debug logs are `evidence/background-observe-stage-b.debug` and `evidence/background-observe-default.debug`, with SHA-256 values `683b6db7cd73a842af6c84498b53f192e9707576fa6d3b788d67c93eed8057c3` and `28a49fbe0653b935e10961776a16a34de08e9fdf330172ccc3f59833fae384af` respectively. No background handling was added.

## Receipt loss at the capability deadline

The installed adapter received the same failed Cargo capture twice on a private diagnostic listener. The immediate reply yielded an instance-fenced `finished_tests` receipt with one failed target. With the capability reply delayed by 150.174 ms, the adapter closed the probe and sent one ordinary event without `command_result` or `expected_instance`. Both adapter invocations exited 0. The native adapter test at the exact 50 ms deadline expects the same fallback. [Adapter](../../../../../crates/airkctl/src/hook/command_result.rs), [deadline test](../../../../../crates/airkctl/src/hook/command_result/tests.rs)

Use a local compatibility decision from the verified installed adapter/service pair, then send the typed receipt with the original hook event in one request. Have the receiving service validate its own instance, capability, settings and scope at admission. Keep the normal delivery deadline for that single request. The decision to attach the receipt then has no shorter transport deadline. Service unavailability and failure-completion events for background Bash remain separate issues.

Two fixture runs also showed a parser limitation. An initial compilation and a run that waited for the Cargo build lock each yielded an exit-101 observation with zero target rows. At the time, the parser expected the merged capture to begin with Cargo's `Finished` line. The repeat with a prebuilt, separate fixture target produced the named failed row. [Cargo merged capture parser](../../../../../crates/airk-core/src/agent_assist/receipt/cargo.rs)

## Source corrections and stock rerun

The registrar uses the absolute adapter path returned by the verified installation reader. A Windows test installs the hooks into a private Claude profile and checks the saved command for every registered event. The adapter sends a typed receipt on the first hook request when the installed pair and control root match. The service checks the receiving image in the same request and applies A21's settings and scope checks. The separate prompt-context probe still applies to prompt detectors. The Cargo reader now accepts compile and build-lock-wait lines before `Finished` while continuing to require the existing failed-suite and exit evidence. [Installed receipt admission](../../../../../crates/airk-ipc/CONTRACT.md#installed-receipt-admission-1-december-2026)

The 204 adapter unit tests and 20 receipt tests passed. The native pipe test received the full original receipt on the first request before delaying its reply by 150 ms. A private no-inference developer service build returned typed refusals for a mismatched service image, stale instance and unsupported client. With the receipt switch off and no fixture index, the installed-receipt request and ordinary request returned the same full reply. The smoke receipt is `evidence/stage-b-native-smoke.json` with SHA-256 `50debacaaf072cf73ed01cd53fad4861ab9e685f33f3cb74e7da22a51348e792`.

The managed service integration test compiled but stopped during fixture setup because the no-inference image failed the installer's embedded-inference self-test. All-feature workspace Clippy and tests stopped at the missing pinned FP16 manifest. The staged whitespace check and all 35 Bearing Python tests passed. Workspace formatting reported earlier Rust differences, and the repository check stopped at the missing SPDX header in the base's `crates/airkctl/tests/fixtures/dotnet-test/capture.py`.

The corrected pair has not been installed. The Windows stock adapter and service still report the original executable hashes below. The checked build roots lack the verified bundled FP16 manifest and static ONNX Runtime inputs for a Windows installation. Zero of the 20 switch-on rerun trials were attempted, and the rerun's switch-off control is pending. Total Claude Code cost was USD 0.01443743 across the original proof and this follow-up.

## Evidence and scope

- Dispatched source base `b6906fd04c48d04f950b5b1e779e10e442dbd86b`. Installed adapter SHA-256 `23edf4574c60ed0cef372c9c15afb378db1c77e518240f405fa4c2df9fe44b6f`. Stock service SHA-256 `05e0d03855e7828bb63bf1a818bdc74c482d9220c84b063db6816faa2fc3bf74`.
- Private evidence is under `<HOME>/orca/workspaces/airk/bearing-rp-route-runtime`. The `evidence` folder has the stream cost receipts, native pipe observations, raw fixture hook input and the restart health record. The persisted transcripts are under `claude-home/projects`.
- `evidence/capability-probe-warm.json` SHA-256 is `57e3a39381575a4d9c725fd4d799b1548fb81deec88d8e656f3dc0793f906ab5`. `evidence/relative.debug` SHA-256 is `b2f5d2cf70394817e98154154358ee5ddaf6015ae501e7df9d02de8d89826a70`. `evidence/fixed-cold-instances.json` SHA-256 is `7f89064ab29492a7dc24b2724f509bf13101e128f5f7a2054c2ce30f481ce814`.
- `evidence/proxy-on.jsonl` SHA-256 is `7e03de648736a6c7053b88fbaa0ebc5c265940f73115613bc9a9e1d0a4567c97`. `evidence/proxy-off.jsonl` SHA-256 is `ab21ee76b665e7a6ec651268c5fceb4ada2f0dc48510cc81cb1e7c587b4ddf0b`.
- The six harness regression tests cover bounded native framing, the fixed-note switch, admission of the intended failure, transcript and request order, and sibling exclusion. Windows observations cover the pinned client and installed binaries above.

All 35 Bearing Python tests, fixture formatting and the staged whitespace check passed. Workspace formatting reported existing Rust formatting differences. All-feature Clippy and workspace tests stopped at the missing pinned FP16 model manifest. Repository and archive checks reported existing missing historical artifact links, and the boundary check reported orphan modules and cycles outside this change. The broader Python suite ran 2,361 tests with 13 failures, 28 errors and 42 skips. No release qualification was run.

## Signed 1.8.212 upgrade attempt, 1 December 2026

The signed Windows x64 installer built from version commit
`6af748d166801aec3a686dffc20b53ee00bec765`, based on
`267e3ba9526d6ebf4baa2201c9da533b7048434e`. The build used
`pwsh -NoProfile -File scripts/build-local-service-installer.ps1 -ForceBuild`
with Rust 1.98.0, Node 24.15.0, npm 11.12.1, the verified MiniLM FP16 profile,
and static ONNX Runtime 1.30.0. The receipt records a clean source tree, the
embedded model smoke check, and valid Ioka LLC signatures for the installer,
uninstaller, service, and adapter.

- Installer SHA-256 `6af5ff2bce8a2b7dd2a8c93095ee5f5b20a4ce99cb57bbfc3523b9823ac5f554`.
- Signed service SHA-256 `86f7fbed44104422fe9b8a7e9e12557ac6b489074b592002350fefc639b3f282`.
- Signed adapter SHA-256 `d64c6b4843949ccbd09b7c2726ea00d3ff38d730b5b3c85f5594b8b347b6ce1b`.
- Build output is `artifacts/local-service-installer/20261201-145624/`.
  Its `receipt.json` has SHA-256
  `066bb94931685c0e72030e4d66fe614b7350c7d85c28e7cbb9440a90a8fac626`.

The in-place upgrade used the installer's keep-data operation with
`/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-` and an explicit log
path. Setup exited 1 before payload placement. One retained `--plan`
response listed no location problems or blockers. Another plan request for
the same five locations failed with Windows error 448, which reports an
untrusted mount point. The native error file gives no path. Setup left the
live 1.8.211 adapter and service hashes, installation ID, running process and
instance, catalog namespace and revision, 76 project registrations, global
hook settings, and Claude settings bytes unchanged. The operation stopped
without a reset, a purge, or a retry.

| Installed check | Switch on | Switch off | Claude Code cost |
| --- | --- | --- | --- |
| Phase 2, Cargo | 0 of 20 attempted | 0 of 1 attempted | USD 0.00 |
| Phase 4, `dotnet test` | 0 of 20 attempted | 0 of 1 attempted | USD 0.00 |

Absolute stock registration and both delivery gates await a successful
upgrade. Claude Code 2.1.330 was present. The xUnit and NUnit fixture projects
both built with .NET SDK 10.0.204 and each exited 1 through Git Bash with two
failures, two passes, and one skip. These were fixture preflights without a
Claude session. The frozen source also limits A21's service admission to
Cargo libtest and its prompt selector to Rust-qualified test names. The .NET
reader parses the console output in the adapter. Installed .NET delivery
remains unmeasured. [Receipt service](../../../../../crates/airk-service/src/service_runtime/agent_hooks/receipts.rs) · [Prompt selector](../../../../../crates/airk-core/src/agent_assist/prompt.rs)

Private run evidence is in `evidence/gates-212/` under the route runtime
root listed above. The Inno log `live-upgrade-inno.log` has SHA-256
`d903d13dd380e5c048d55cc975bd00b6d96f4fa46df9e08a2aad8f1305c8deca`.
The before-and-after receipt `live-upgrade.json` has SHA-256
`0c7862416c3b0ae6d5de835473381995258590eb035df47e143e1a23dc06b4ca`.
The installer retained the failing plan in
`<HOME>/AppData/Local/airk-setup-recovery-3d2f4646ec8798c39c93d711f02e415d/airk-setup-1629d5cf7d927f9d13cf8490192c638b/`.
Its `error.txt` has SHA-256
`bde7f54e97f891d7b2b51b2a940ff4c7154bb8b53328c87cf1f613b4c7faaf29`.

Version agreement, the four targeted native Help and UI projection tests,
the pinned extension compile and Admin bundle checks, and 16 installer and
signing script tests passed. The worktree's repository check stopped at the
existing missing historical artifact linked from
`docs/history/campaigns/arbiter/back-to-rust.md`. The release-local Cargo build used the
route runtime's `target` directory with 24 jobs and incremental compilation
enabled. Cargo took 8m 53s, and the signed installer wrapper took 11m 57s.
The Cargo timing report is
`target/cargo-timings/cargo-timing-20261201T215647619Z-f66f9ffd61c435fa.html`
relative to the route runtime root. C: free space was 2,079,614,017,536 bytes
before build and 2,059,023,511,552 bytes afterward.

## Signed 1.8.213 build and keep-data upgrade, 1 December 2026

The Windows x64 installer built from clean version commit
`1b4fc6d9a90c146c6fc2fe4b2a5cffd8ac337fc7` using
`pwsh -NoProfile -File scripts/build-local-service-installer.ps1 -ForceBuild`.
The installer, uninstaller, service and adapter have valid Ioka LLC
Authenticode signatures. The qualified service ran the pinned MiniLM FP16
profile twice with equal results. The restored ONNX Runtime 1.30 aggregate
matched its recorded SHA-256.

- Installer SHA-256 `a83db37093573699fa350dc0a92dc18544ad800620d32ab07b5b943454fdc19d`.
- Service SHA-256 `c00425363182e91e40cc296f90fe8372b2390bb38a0400e575c6c204b613957d`.
- Adapter SHA-256 `745874c612f9b97cb5f99790f0779041ebf3deaf8ba6f30da05e8cdedf261717`.
- Output `artifacts/local-service-installer/20261201-162433/`. Build receipt
  SHA-256 `25687825d7dbd71e783359d6afd90414ebc41296c16334e10b02beceb84867f4`.

The in-place upgrade used `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-`
and a private `/LOG` path. It exited 0 after 56.75 seconds on the first
attempt with the default alias check enabled. The native setup receipt
closed successfully, and the live service and adapter match the signed
payload. Installation ID, the five storage locations, catalog namespace and
revision 154, all 76 project registrations, and the Claude settings file
matched the preflight snapshot. The AIRK hook settings file was absent
before and after setup.

The existing Claude user configuration had no AIRK registrations. The
installed registrar wrote all eight commands in a fresh private profile as
`"<HOME>/AppData/Local/AIRK Service/program/bin/airkctl.exe" hook claude-code`.
Git Bash launched that exact command from the Cargo fixture directory and
returned 0.

Private receipts are under
`<HOME>/orca/workspaces/airk/bearing-rp-route-runtime/evidence/gates-213/`.

| Receipt | SHA-256 |
| --- | --- |
| `upgrade-inno.log` | `e782dca902ddbc16c539318a2d71192b458bdcfb40d4b45383bb5c08bd18277e` |
| `upgrade.json` | `632d464569c2c2b7fdd44043916bcafddd0ec4a175df950fb4564b9c72e2dc` |
| `setup-receipt.json` | `acca721d6ea7bcfef81dc4587a1aff17be72ca81476103e57d9e370258368676` |
| `registration.json` | `c070fcf4b5612bd897dfdc7305f327d08a56bddbb77cb668b4538c3b6462579c` |

Version agreement, the Admin asset check, and all nine installer source
tests passed. The repository check stopped at the pre-existing missing
historical artifact linked from `docs/history/campaigns/arbiter/back-to-rust.md`. Cargo used
the route runtime's `target`, 24 jobs, incremental compilation, and
`--timings`. Cargo took 8m 33s, and the signed installer command took
12m 8s. The timing report is
`target/cargo-timings/cargo-timing-20261201T232511205Z-f66f9ffd61c435fa.html`.
The build started with 2,037,116,010,496 bytes free on C: and ended with
2,023,073,460,224 bytes free.

### Installed gate preflight

The earlier private relay used a different control directory so it could
substitute the fixed note without touching the live installation. The current
stock adapter attaches the typed receipt only when the requested directory is
the one in the verified installation record. Pointing it at the old relay
suppresses the typed receipt before the service sees the request. The old
relay also only recognizes the previous hook request shape. The stock service's
A21 receipt producer accepts Cargo libtest. The .NET reader can construct a typed
observation, and the corresponding stock note producer remains to be proved.
[Adapter compatibility](../../../../../crates/airkctl/src/install.rs) · [Service receipt admission](../../../../../crates/airk-service/src/service_runtime/agent_hooks/receipts.rs)

| Installed gate | Switch on | Switch off | Claude Code cost |
| --- | --- | --- | --- |
| Phase 2, Cargo | 0 of 20 attempted | 0 of 1 attempted | USD 0.00 |
| Phase 4, `dotnet test` | 0 of 20 attempted | 0 of 1 attempted | USD 0.00 |

The reruns await a test route that preserves the installed-pair check and the
live settings. The private Claude registration profile also needs authentication
before it can run paid actors.

### 1.8.213 private-instance delivery rerun

The live installation remained at catalog revision 154 with 76 project
registrations, the same service process, and the same settings. The gates
used the installed stock adapter and a private managed service running the
same signed 1.8.213 image. The private catalog contained only the Cargo,
xUnit, and NUnit fixtures. All three indexing jobs succeeded. The private
Claude Code 2.1.330 profile used the eight absolute stock hook commands with
the private control directory selected, and
`hooks.facts.commandReceipts` was on in the private service. The experiment
looked for the native invocation note in the saved transcript.

| Gate | First switch-on trial | Tool result → final answer | Switch-off control | Claude Code cost |
| --- | --- | --- | --- | --- |
| Phase 2, Cargo | 0 of 1 delivered, Bash exit 101 | Rows 23 → 30 | 0 attempted | USD 0.00140182 |
| Phase 4, `dotnet test` | 0 of 1 delivered, Bash exit 1 | Rows 23 → 33 | 0 attempted | USD 0.00156394 |

Both `claude-haiku-5-5` sessions completed with a foreground Bash run and an
immediate final answer. Each private service trace recorded the failed
post-tool event as `nothing_to_add`. Each gate stopped at its first miss,
leaving 19 switch-on trials and its switch-off control unrun. Total cost
was USD 0.00296576. Each session had a USD 0.08 cap.

The paid .NET command ran the unfiltered xUnit project, including a 90-second
test and a large-output failure. Claude recorded exit 1 with a bounded error
capture of 10,040 UTF-8 bytes. A separate unpaid Git Bash replay filtered to
`BasicTests` and recorded exit 1 with a complete 1,711-byte console capture,
two failures, two passes, and one skip.

A listener on the same private control path captured the stock adapter's
requests for the paid Cargo failure and the compact .NET replay. Each was an
ordinary `agent_hook` event without `command_result`. The installed adapter
requires the endpoint to match the live install record before attaching a
receipt. The private endpoint differs, even though it ran the same signed
service image. This explains both misses on the authorized private route.
The replay isolated adapter transport. .NET receipt admission on a matching
endpoint remains unmeasured. The stock A21 note producer separately requires
a supported Cargo libtest
observation. [Installed endpoint check](../../../../../crates/airkctl/src/install.rs) · [A21 note admission](../../../../../crates/airk-service/src/service_runtime/agent_hooks/receipts.rs)

The native shutdown receipt closed successfully and the private control
stopped answering. The disposable private instance and catalog were removed,
and 358,922,286 bytes of owned files were reclaimed. The live snapshot
matched before and after. The table below identifies the retained private
evidence in the same `gates-213` directory.

| Receipt | SHA-256 |
| --- | --- |
| `cargo-01-warm-final.result.json` | `6ea668836f11062f39727d96bbe741ad4dfffa8c40bbc744575d1f75fca8fdca` |
| `dotnet-01-warm-final.result.json` | `dc56e6b83876cb0381c2b139c793225d1e2c045b7b5a9b3d1beae4ad7ec06516` |
| `private-wire-replay.json` | `065312f06114d8083cc5467f264020f74e81a1e5ba9dce9b5c7c9bb671007e48` |
| `private-managed-stop-result.json` | `861e3f56a912e30b3b3aa14b7676d791bc716fdea489f9b9c58a1158979b4c5a` |
| `private-live-after.json` | `8ef5fed65a5e44c0a6b46ce4c1ed29a40e37a5c20b12cfe38d0c9c8aab6b5e32` |
| `private-cleanup.json` | `96a16ba9be7d6c022e7f507aae7026855c9c4552fe75be518837764123883c29` |

### Portable coexistence preflight

A byte-identical copy of the Ioka LLC-signed 1.8.213 adapter ran
`service setup --portable --program` with separate program, data, state,
cache, and log paths under the private route runtime. It exited 1 with
`portable_setup_failed` and the message
`an existing nonportable installation requires its own repair/removal flow`.
The CLI reached that check before inspecting the portable payload inventory
or creating a native setup operation. The live pointer, install record,
active setup record, service process, catalog revision 154, all 76 project
registrations, and settings matched before and after. The disposable
adapter copy was removed.

Portable setup and hook discovery use the same single I4 install pointer for
the current Windows user. Windows resolves it through the native
`LocalAppData` Known Folder at
`<HOME>/AppData/Local/AIRK/install-pointer/current.json`. Changing the
portable storage locations or the private Claude home leaves that
selection in place. Portable setup checks the existing record's installer kind
and refuses when that slot belongs to Inno. [Portable setup](../../../../../crates/airkctl/src/portable.rs#L389) · [Windows pointer](../../../../../crates/airk-process/src/user_folders.rs#L162)

Receipt eligibility depends on the selected verified per-user pair. A
portable install occupying that slot would face the same checks as an Inno
install. The adapter checks the version, canonical executable path, and
canonical service control path against the verified record. On a mismatch,
it sends the ordinary hook event without the typed receipt. [Receipt eligibility](../../../../../crates/airkctl/src/install.rs#L74) · [Hook request selection](../../../../../crates/airkctl/src/hook/command_result.rs#L250)

The setup refusal left no portable service for wire replay. Both portable
gates stopped before trial 1, including their controls. Claude Code spend
for this attempt was USD 0.00 per gate.

The private evidence in `evidence/gates-213/` records the exact command and
before-and-after observations. `portable-coexistence.json` has SHA-256
`d08c1924db0a7a2ce758e59588b2cf5b55ec0aed07d1ac46cab612af1dd396fb`.
`portable-coexistence-cleanup.json` has SHA-256
`127a852096d88406a6e7861d060c6799f59e9a4a363ce490cfc19595b6b4298b`.

### Live 1.8.213 gates and retained pilot setup

The before snapshot recorded catalog revision 154 and 76 project
registrations, the per-user installation pointer and record, service
identity, agent settings, and the Claude, Codex, and Copilot hook
registrations. The AIRK agent settings file was absent. All three clients'
existing hook registrations and configuration hashes matched in the after
snapshot. The live install pointer and record, service process and
instance, catalog namespace, and all 76 original project registrations
also matched. The new private fixtures brought the catalog to revision
160 and 79 registrations.

The installed registrar wrote eight absolute hook commands in the private
Claude profile, all invoking the stock adapter with its default installed
control directory. Two collectors in that profile saved the Bash hook
input. All three new fixtures indexed successfully with source watching
off.

#### Wire replay and gate results

The installed adapter returned the native Cargo invocation note for the
recorded exit-101 Bash event after the unpaid diagnostic submitted the
explicit test prompt clue directly through the native hook interface.
This confirms typed receipt attachment to the verified live service. The
service also reported the receipt capability enabled. Ordinary replay of
the same failure through the stock prompt hook yielded no note. All five
50 ms prompt-context probes returned zero detectors, with 62.34–63.15 ms
round trips. At 20 ms and 10 ms the probes likewise returned empty after
31.94 ms and 17.35 ms. The live prompt-context path reads the catalog's
source listing under its short deadline. Supplying the prompt clue
separately let the otherwise unchanged stock failure path deliver the
note. [Prompt probe](../../../../../crates/airkctl/src/hook/prompt_context.rs) · [Service prompt context](../../../../../crates/airk-service/src/service_runtime/agent_hooks.rs) · [Catalog source listing](../../../../../crates/airk-service/src/service_runtime/open_reads.rs)

Both paid trials used Claude Code 2.1.330 and `claude-haiku-5-5` with the
ordinary stock hook sequence. Each completed one foreground Bash failure
followed immediately by a newly generated final answer. Each had a
USD 0.08 cap. The .NET case filtered xUnit to `BasicTests`. In this
build, the stock service's A21 note admission requires a Cargo libtest
observation. [A21 admission](../../../../../crates/airk-service/src/service_runtime/agent_hooks/receipts.rs)

| Gate | Trial 1 | Tool result → final answer | Switch-off control | Cost |
| --- | --- | --- | --- | --- |
| Cargo | 0 of 1 delivered, exit 101 | Rows 24 → 31 | 0 attempted | USD 0.00098552 |
| `dotnet test` | 0 of 1 delivered, exit 1 | Rows 23 → 30 | 0 attempted | USD 0.00108494 |

The first-miss rule stopped each gate before the remaining 19 trials and
the control. Total spend for this rerun was USD 0.00207046. The receipt
switch stayed on throughout.

#### Pilot retention

The live `<HOME>/AppData/Local/AIRK Service/state/service/agent-settings.json`
contains the single setting `"hooks.facts.commandReceipts": true`. Its
SHA-256 is `d20a52187e910b34584c8d6b31a704d3d9e767ff5b2964cd48a4ad402d25734d`.
The previously absent file and the following three registrations are the
live changes retained for the pilot. Use the index IDs and reviewed
retirement workflow after the pilot. [Index retirement](../../../../product/setup/service-project-retirement.md)

Source paths in the table are relative to
`<HOME>/orca/workspaces/airk/bearing-rp-route-runtime`. Storage paths and
the private `claude-home` are under that directory's
`live-gates-pilot-213/` folder. The private profile can be retired with the
fixture setup.

| Collection | Index ID | Source | Storage |
| --- | --- | --- | --- |
| `bearing-live-route-cargo` | `idx_974f48664736d034b2dd4b8584134c4c` | `fixture` | `catalog/cargo` |
| `bearing-live-route-xunit` | `idx_a1ea5a999eb94af0af8878240206c4fb` | `fixture-dotnet-212/xunit/FixtureTests` | `catalog/xunit` |
| `bearing-live-route-nunit` | `idx_4bf8cd194ecad371080fafa3b9ad1308` | `fixture-dotnet-212/nunit/FixtureTests` | `catalog/nunit` |

An early snapshot command used an incorrect control path and briefly
started an empty scratch service. It was shut down before the fixture
changes, and the live baseline was verified after shutdown. Shell policy
blocked recursive removal of the stopped 547,713-byte scratch catalog at
`<HOME>/orca/workspaces/airk/bearing-rp-route-runtime/live-gates-213`.
The live pilot setup uses the distinct `live-gates-pilot-213` folder.

Retained evidence is under
`<HOME>/orca/workspaces/airk/bearing-rp-route-runtime/evidence/gates-live-213`.
The full fixture registry bindings and setup receipts are stored there.
The install pointer SHA-256 stayed
`b66845feb5f6cc146077fbdc3bf0d2165409ca6025e380bf539e76bcc794ceca`.

| Receipt | SHA-256 |
| --- | --- |
| `live-before.json` | `5d85d5b4a1c2f167de146190dd9b52cb8eda718bdee7f29390dcc02cdc4c37e4` |
| `live-after.json` | `97e3abe77bfe8bbc236fd7cc4e023df42d9c9a3892371294ae745a3d5c91a5d4` |
| `live-added-fixtures.json` | `9727a4d4143e4c497e8810e5e85d6dc8842be1dad0c1db7a31056d5cea140898` |
| `live-stock-wire-replay.json` | `6a2a7e5f851731471a11dea7e34595cf205730f2a355ce2cd6c38887efc13ac2` |
| `live-receipt-transport.json` | `d4793e0d9966c3af3addbdad7bd4293df4d617342fbdbb1f968972e9c3a6d7d3` |
| `cargo-gate.json` | `6b5b71c231a0785783859898759ac800d71814ce22dfdfbb14ad17ef2b44137c` |
| `dotnet-gate.json` | `4f53a9c2b0c18cb8f0cce3442722a127cc4e02b9b7a89ee2fe4d06f523b374df` |
| `private-stock-hooks.json` | `d50fbf1aea9d51861e27bf311431958f944af36a49f9f86f75c7513c696e06c7` |
| `live-gate-order.json` | `54f1f4676b65d049f97aaf42d2f25c4a71d60325d9045206ee6641371d94c771` |

### Live A73 Cargo delivery gate

**Passed on signed 1.8.213.** All 20 switch-on trials delivered the A73
failure-link fact before the next newly generated answer. The switch-off
control completed the same edit, publication, and rebuilt Cargo failure
and delivered zero A73 facts. The live setting was restored to `on`.

An unpaid wire replay changed line 3 of the private calculator fixture
from 1 to 2 and published that edit to its existing index. The stock
adapter received the corresponding Claude Edit event and the result of
an actual Cargo rebuild ending in exit 101. The live service rendered
the A73 fact for `route_tests::fails` and the edited `calculate_total`
function. Its reason trace recorded `rendered` with the matching
invocation, index, publication, test definition, reference and edited
line. [A73 contract](../../../../../crates/airk-core/src/agent_assist/CONTRACT.md#decision-a73-prove-a-failure-link-from-a-reported-test-to-a-session-edit)

The paid trials used Claude Code 2.1.330 and `claude-haiku-5-5`. Each
changed the function with Claude Code's Edit tool. A fixture-only
post-edit hook published the changed source before the actor ran
`cargo test --lib route_tests::fails -- --exact`. Each command rebuilt
the target and exited 101 in the foreground. A matching transcript
attachment and actor reason trace established each delivery. The 20
failures had distinct invocation IDs and the publication helper recorded
20 distinct index jobs. The switch-off control had a rebuilt failure and
a native `off` trace. It had zero rendered facts and zero transcript
attachments containing the A73 note. [Maintained fixture and publication helper](../../../../../scripts/bearing-study/failure-link-fixture/README.md)

| Mode | Trials | Deliveries | Claude Code cost |
| --- | --- | --- | --- |
| A73 on | 20 | 20 | USD 0.03307553 |
| A73 off | 1 | 0 | USD 0.00157379 |
| Total | 21 | 20 | USD 0.03464932 |

The individual cap was USD 0.08 and the gate ceiling was USD 2. The paid
scope was the foreground edit, rebuild, and immediate-answer sequence.
The .NET gate awaits the C# join in the next installer.

#### Changes retained for the pilot

The live service read and updated its settings through the native
revision-checked settings operation. The retained file at
`<HOME>/AppData/Local/AIRK Service/state/service/agent-settings.json`
now holds `"hooks.facts.failureLink": "on"` and the existing
`"hooks.facts.commandReceipts": true`. The update from the previous A21
snapshot added only the failure-link setting. The final settings SHA-256
is `6d4d40a8f81f63d3bbd759e6ff9c5c76d32dfd74d4fa5f3aa863fe081c3bc032`.

The existing pilot Rust fixture at
`<HOME>/orca/workspaces/airk/bearing-rp-route-runtime/fixture` now uses the
maintained A73 source variant. The previously added index
`idx_974f48664736d034b2dd4b8584134c4c` contains the final edit from the
control, with the calculator value 23. Its source SHA-256 at that point was
`4b7dce298b779fd3c04a6cb410445ac3822451634f934f3f4ebc2dc092b1d5c9`.
The A73 private Claude profile is
`<HOME>/orca/workspaces/airk/bearing-rp-route-runtime/live-gates-pilot-213/claude-home-a73`.
It holds eight absolute stock commands, the fixture index publisher, and
the failed Bash capture hook. The 79 registrations, catalog revision 160,
install pointer, original client hooks and live service instance matched
the previous snapshot. The A73 fixture can be restored from the checked
template before another run.

Shell policy previously blocked removing the stopped scratch root
`<HOME>/orca/workspaces/airk/bearing-rp-route-runtime/live-gates-213`.
Its empty catalog is under `stock-control` in that root. The retained
pilot setup uses the separate `live-gates-pilot-213` folder.

Private A73 evidence is under
`<HOME>/orca/workspaces/airk/bearing-rp-route-runtime/evidence/gates-live-a73-213`.

| Receipt | SHA-256 |
| --- | --- |
| `live-a73-wire-replay.json` | `6bd53a175f92bbbc819ecd0f2f778edbea9a076899fca0fde5f36b3077d00721` |
| `a73-gate.json` | `4963dab982eff556e38a0feb4678ba1d652559ff40de7851a8c9d7cf2313321f` |
| `a73-control-switch.json` | `639cfa6af9f66d68015a08099bf0d351de3e2a98718ccb776f99c7ace8e0496a` |
| `a73-fixture-template.json` | `44e83e16412fa9b964d717da50df3ea6424e747010efe742633ec1c691890719` |
| `a73-private-hooks.json` | `3f79b3ae1d5610aba315132f2efa26ce2398a5f4c1c3cb4673992534ad98f140` |
| `a73-live-after.json` | `090534a760177015134ca7d603a9214ac6993523c24dc58c79f4b1993c36c9b4` |
| `a73-final-verification.json` | `35b3344f71a32c6eeaf70572a8a95f50beeaa07bd1d9e5a65270d02e5c2819c2` |

The six route helper tests and the fixture Rust formatting check passed.
The publication helper accepted the fixture calculator and refused an
edit to a different file. Repository checking still stops at the existing
missing historical artifact linked from `docs/history/campaigns/arbiter/back-to-rust.md`.

### Supplemental A73 delivery conditions

**Passed on live signed 1.8.213.** All 15 Haiku trials delivered the
A73 fact before the next new API request. The prior 20-trial gate covers
the immediate-final-answer sequence and its switch-off control.

| Condition | Delivered | Claude Code cost |
| --- | --- | --- |
| Fresh service process before each trial | 5 of 5 | USD 0.00707333 |
| Cargo and a parallel Bash sibling | 5 of 5 | USD 0.00763138 |
| Another Bash call as the next action | 5 of 5 | USD 0.00720268 |
| **Total** | **15 of 15** | **USD 0.02190739** |

Each trial used the same private Claude profile and Rust fixture. Haiku
edited `calculate_total`, the fixture publication hook waited for the
index job, and `cargo test --lib route_tests::fails -- --exact` rebuilt
and exited 101. Each trial had a distinct publication job and native
`rendered` invocation. Claude Code 2.1.330 reported `claude-haiku-5-5`.
The session cap was USD 0.05 and the batch ceiling was USD 1.

The restart trials used `airkctl service restart` before each session.
The installed service reported five distinct PIDs and instance IDs, with
807–926 ms of uptime at admission. In the parallel trials, Cargo and
`echo route-sibling` shared the generating request ID and both tool
results preceded the next request. The sibling was already generated
when Cargo failed and was excluded from the delivery comparison. In the
follow-up trials, `echo route-followup` was the first action of the next
response. The persisted transcript linked each A73 attachment to the
failed Cargo tool call and placed it before that next API request.
[Transcript order checker](../../../../../scripts/bearing-study/bearing_a73_gate_order.py)

One startup attempt ended before model execution because the private
profile had no login. Claude recorded zero API time, zero tokens and
USD 0.00. The paid roster began after a local authentication check
confirmed the existing Claude.ai subscription login in that profile.

The live service finished running at catalog revision 160, with the same install
pointer and hook settings, and both pilot switches enabled. The
pilot fixture now holds calculator value 38, with source SHA-256
`39ea6e814e994c7c7112cabf5bb6b90d56fa6dd92c1770a698c32c7089db2ba9`.

| Private receipt under `<HOME>/orca/workspaces/airk/bearing-rp-route-runtime/evidence/` | SHA-256 |
| --- | --- |
| `gates-live-a73-213-supplemental/gate.json` | `b25158e03906ede4d71e963b6e6474f886d8832a7b7675d5dc8b07bdfbea5ae9` |
| `gates-live-a73-213-extra/gate.json` (startup attempt) | `231be4c37d71a8ba7a8b2556f54d884dbfda1c8423f670fbeeb101eb4ba6791f` |

All 15 stored transcripts passed a second check of request order. The
checker also accepted the expected sibling and follow-up order in
controls and refused a note moved past the API request. The six existing
route tests passed. The repository check stopped at the existing missing
historical artifact linked from `docs/history/campaigns/arbiter/back-to-rust.md`.
