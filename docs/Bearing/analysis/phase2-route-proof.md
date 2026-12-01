# Bearing phase 2 Cargo route proof

**Gate failed on 1 December 2026.** Windows Claude Code delivered the fixed note before the next newly generated action in 4 of 5 switch-on trials. The switch-off control delivered 0 fixed notes in 1 trial. The background run missed delivery, and a separate delayed capability reply made the installed adapter send the event without its receipt. Those two failures stopped the run before 20 trials. Twelve Haiku sessions, including controls and setup checks, recorded USD 0.01036518 in Claude Code's cost receipts. Each session was capped at USD 0.08.

## Live client results

Claude Code 2.1.330 launched the installed AIRK 1.8.211 adapter from `C:/Users/tdotn/AppData/Local/AIRK Service/program/bin/airkctl.exe`. The service ran in a separate private catalog containing only a small Rust fixture. The installed registrar wrote `"bin/airkctl.exe" hook claude-code`. With that registration, Git Bash exited 127 on the failed Bash tool's hook because the relative executable was missing from the fixture directory. With absolute registration, the stock adapter and stock service produced an A21 receipt for the named failed test in a direct warm run. Claude recorded the ordinary receipt at transcript row 26 and its next final answer at row 34.

For the fixed note, a private pipe forwarded the installed adapter's original request to the stock service. The harness substituted fixed text only when the service admitted an instance-fenced A21 reply for the fixture's completed failure. The installed adapter rendered the reply and Claude Code recorded it. The harness used the existing explicit-test prompt gate to get an admitted A21 reply. These trials test that delivery path, which phase 3 would use for a prompt-independent fact. [Fixture and harness](../../../scripts/bearing-study/README.md#phase-2-cargo-route)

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

The probe cost USD 0.00147756. Its debug log is `evidence/background-observe-stage-b.debug` with SHA-256 `683b6db7cd73a842af6c84498b53f192e9707576fa6d3b788d67c93eed8057c3`. No background handling was added.

## Receipt loss at the capability deadline

The installed adapter received the same failed Cargo capture twice on a private diagnostic listener. The immediate reply yielded an instance-fenced `finished_tests` receipt with one failed target. With the capability reply delayed by 150.174 ms, the adapter closed the probe and sent one ordinary event without `command_result` or `expected_instance`. Both adapter invocations exited 0. The native adapter test at the exact 50 ms deadline expects the same fallback. [Adapter](../../../crates/airkctl/src/hook/command_result.rs), [deadline test](../../../crates/airkctl/src/hook/command_result/tests.rs)

Use a local compatibility decision from the verified installed adapter/service pair, then send the typed receipt with the original hook event in one request. Have the receiving service validate its own instance, capability, settings and scope at admission. Keep the normal delivery deadline for that single request. The decision to attach the receipt then has no shorter transport deadline. Service unavailability and failure-completion events for background Bash remain separate issues.

Two fixture runs also showed a parser limitation. An initial compilation and a run that waited for the Cargo build lock each yielded an exit-101 observation with zero target rows. The parser expects the merged capture to begin with Cargo's `Finished` line. The repeat with a prebuilt, separate fixture target produced the named failed row. [Cargo merged capture parser](../../../crates/airk-core/src/agent_assist/receipt/cargo.rs)

## Evidence and scope

- Dispatched source base `b6906fd04c48d04f950b5b1e779e10e442dbd86b`. Installed adapter SHA-256 `23edf4574c60ed0cef372c9c15afb378db1c77e518240f405fa4c2df9fe44b6f`. Stock service SHA-256 `05e0d03855e7828bb63bf1a818bdc74c482d9220c84b063db6816faa2fc3bf74`.
- Private evidence is under `C:/Users/tdotn/orca/workspaces/airk/bearing-rp-route-runtime`. The `evidence` folder has the stream cost receipts, native pipe observations, raw fixture hook input and the restart health record. The persisted transcripts are under `claude-home/projects`.
- `evidence/capability-probe-warm.json` SHA-256 is `57e3a39381575a4d9c725fd4d799b1548fb81deec88d8e656f3dc0793f906ab5`. `evidence/relative.debug` SHA-256 is `b2f5d2cf70394817e98154154358ee5ddaf6015ae501e7df9d02de8d89826a70`. `evidence/fixed-cold-instances.json` SHA-256 is `7f89064ab29492a7dc24b2724f509bf13101e128f5f7a2054c2ce30f481ce814`.
- `evidence/proxy-on.jsonl` SHA-256 is `7e03de648736a6c7053b88fbaa0ebc5c265940f73115613bc9a9e1d0a4567c97`. `evidence/proxy-off.jsonl` SHA-256 is `ab21ee76b665e7a6ec651268c5fceb4ada2f0dc48510cc81cb1e7c587b4ddf0b`.
- The six harness regression tests cover bounded native framing, the fixed-note switch, admission of the intended failure, transcript and request order, and sibling exclusion. Windows observations cover the pinned client and installed binaries above.

All 35 Bearing Python tests, fixture formatting and the staged whitespace check passed. Workspace formatting reported existing Rust formatting differences. All-feature Clippy and workspace tests stopped at the missing pinned FP16 model manifest. Repository and archive checks reported existing missing historical artifact links, and the boundary check reported orphan modules and cycles outside this change. The broader Python suite ran 2,361 tests with 13 failures, 28 errors and 42 skips. No release qualification was run.
