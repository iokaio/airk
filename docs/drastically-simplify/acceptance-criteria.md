# Acceptance criteria for AIRK 1.10.0

[Plan and decisions](../drastically-simplify.md) · [Design gallery](README.md) · [Installer sequence](implementation-plan.md#internal-installer-sequence)

## Engineering targets

These are initial budgets to test on representative machines. They are neither measured results nor release guarantees. Freeze the workload and reference hardware with the baseline, publish misses with their causes, and review any revised target before qualification. Zero required model downloads, offline use and the full [distribution matrix](installation-and-migration.md#required-packages) are product requirements.

| Measurement | Initial target | How to measure |
| --- | --- | --- |
| Native installer download | Under 50 MB | Measure each signed standalone package. Report the VSIX, portable ZIP and extracted footprint separately. Size targets never excuse a missing format. |
| First usable search on a small project | Under 5 seconds | From approved index start to the first page with a correct, openable citation from a fresh index. Also report time to complete indexing. |
| Typical indexed search | Under 150 ms | Median elapsed time from request to usable first page with default filters, including scope checks. |
| Typical Map change | Under 500 ms | Median elapsed time to the first four supported roles or an explicit gap, with source checks. |
| Cached project overview | Under 200 ms | Median on repeated requests for the same publications. Include authorization checks. Report cold and uncached behavior independently. |
| Idle service memory | Under 100 MB | Measure settled resident memory including required child processes. Record OS-specific metric, baseline and peak separately. |
| Idle CPU | Effectively zero | Sample CPU time over a quiet interval and compare with machine noise. Investigate sustained polling. Separate watcher costs. |
| Required model downloads | Zero | Inspect build payloads and exercise installation, indexing, profile and search without model provisioning. |
| Required Internet connections | Zero | Start offline from each local release file and continue through Help, search, Office reads and local MCP. External client and model services have their own requirements. |

Use the same hardware, power settings, OS, data revisions and feature settings for comparisons. Record file counts, sizes, technology mix and permissions. For each workload report sample count, median, tail latency, incomplete responses and errors. Separate service time from launch, transport and UI display time. Report cold starts and steady state, with watching on and off. An incomplete or incorrect answer cannot count as a fast success.

Track large-tree full indexing, one-file and bulk refresh, mixed repository search, peak memory, temporary space and final index bytes per source byte separately. Compare actual 1.9 and reduced signed payloads and keep the first measurements with the candidate identity. Test at least one change at unchanged Git HEAD, a new file and an interrupted rebuild under disk pressure.

## Distribution and upgrade checks

For every supported OS and architecture, keep one result per [required format](installation-and-migration.md#required-packages). Record version, package identity, platform checks, native payload identity, observed paths, commands, outcome and recovery evidence. Use a clean user profile with networking disabled, no prior AIRK or cached packages and only the artifact under test. Use a separate predecessor fixture for upgrades. A missing artifact, failed scenario or untested target blocks release.

| Scenario | Pass condition |
| --- | --- |
| VSIX alone | With local VS Code installed, complete one AIRK review and use the service, CLI and editor offline. Confirm the bundled installer matches the standalone artifact. No second package, external installer step or download. Decline leaves no managed installation. |
| Standalone alone | With no editor installed, verify service, CLI, shortcut choice, Admin, Workbench, Help and a cited read. No dependency on a VSIX. |
| Portable ZIP alone | Extract an actual ZIP on each target. Verify the inventory and platform signatures, executable permissions, direct launcher, fresh index, cited read, restart and stop. Compare the machine and user profile before and after. No setup, registration, PATH, shortcut, startup or extension changes. |
| Already installed | Follow [the existing-VSIX instructions](installation-and-migration.md#if-you-already-installed-the-vsix) for extension only, compatible pair, stopped service, damaged pair and older extension. Run the two managed routes in both orders and concurrently. Require one managed record and one healthy pair. Check an installed shortcut cannot redirect portable reads. Keep the two data stores separate. |
| Upgrade | Follow [the version guide](installation-and-migration.md#upgrade-to-a-new-version) from the legacy release and between successive trim builds. Exercise VSIX first, standalone first, ZIP to a fresh directory and explicit import of previous portable data. Check both managed routes together replace the pair at most once. Verify matching versions, retained settings, working citations and the optional shortcut. |
| Failure and rollback | Test wrong architecture, tampered or missing payload, newer installed pair, denied migration, interrupted replacement or import, and insufficient space. No download workaround, silent downgrade, simultaneous services, overwritten predecessor data or silent loss of approvals. Demonstrate recovery and independent removal. |
| User instructions | From each package, find the existing-VSIX and version-upgrade instructions offline before starting the service. Use them to complete the relevant journey. Verify the release page and Help match the shipped commands and filenames. |

## Required scenarios

| Concern | Evidence to collect |
| --- | --- |
| Lost discovery | With watching off, add an implementation and a test while all prior citations still verify. Do not claim current coverage. Refresh and find both. Repeat with a watcher gap, deletion, rename, cancellation and access revocation. |
| Precise refresh | A whole-folder `--refresh` waits for a successful publication. A failed job, partial group, continuation or read-only batch never causes a broader job or a fresh-looking stale answer. Reuse unchanged page settings and reject stale cursors. |
| Locations and parity | Run the [Work selection cases](cli.md#replacing-the-19-cli). Compare effective permissions, ranking, provenance, omissions, pages, errors and retries through the CLI, MCP, browser and VS Code, including a removed group. Match the effective selection when comparing native and agent reads. |
| Evidence | Distinguish the Payments writer, candidate, workbook, spelling check and importer fixture. Verify both endpoints. Use independent expected citations, include contradictory and missing evidence, skip fabricated links and verify Office range boundaries. |
| Shared availability | Enable Work, exclude `specs/Payments/Drafts` and leave Personal off. Test Payouts and Work defaults in two real clients. Change and omit headers, edit the group and try the same read through local HTTP and `mcp call`. A different enabled selection can succeed. No hidden paths, counts, suggestions, claims or citations may escape. |
| Revocation and migration | Revoke a folder mid-read. Replay a warmed profile, a citation and a continuation. Test partial and wholly unavailable groups, an overlapping root, a moved exclusion, old endpoints and first 1.9 upgrade. Check that protected native reads still work. A disconnect leaves the shared rules unchanged. |
| Profiles and agents | Check briefing size, unsupported frameworks, docs-only roots, misleading names and stable claim order. Test all [connection stages](mcp-and-skills.md#service-availability-and-connection-test) and a client with no installed skills. |
| Skills with one agent | Exercise each [catalog case](skills.md#catalog) alone, with no workflow software, other skills or special project instructions. Compare one-use Help, MCP and CLI guides. Confirm a single reviewer reports limitations and a handoff can be resumed manually. Test all shipped skills together for conflicting triggers. |
| Install all | From a clean client profile, preview and cancel, then install all available skills in one confirmation. Repeat with five recommended, one skill and a smaller interim catalog. Compare UI and CLI. A second install makes no changes. A pure MCP caller can only read the guide. |
| Existing profiles | Exercise eight missing, two current and one customized skill. Preserve the edit byte for byte. Check shared and shadowed paths, missing permissions, changed targets after preview, package tampering, interruption, retry, upgrade and removal. Verify discovery separately from copied files and a real read. No change to MCP, source folders, hooks or unrelated client settings. |
| Installation and migration | Exercise the [migration matrix](installation-and-migration.md#migration-matrix), both install orders, failure between steps, preserved groups, rollback, no automatic indexing or model downloads, owned cleanup and collision-safe launchers. Old incompatible CLI input must fail with a useful replacement. |
| Accessibility and usability | Test keyboard-only navigation, zoom, compact mode, theme persistence, high contrast and original locations after opening Help. Compare actual behavior with the [gallery](README.md). |

Stop qualification for access leaks, source changes caused by a read, loss of user data, false claims of verification or unmet required functionality. Record optional improvements separately. Assess the usefulness targets below independently from runtime correctness.

## How to decide whether the reduction worked

These proposed pilot thresholds test usefulness. A small sample cannot establish market demand.

- Ask 12 developers and six architects for two recent investigations each. If fewer than a third involved a second source, contract or test, reconsider the audience before expanding the UI.
- Use fixed revisions of munarium, askthefiles and ServiceWire for forward evaluation. Payments is a synthetic regression example. Have maintainers independently identify expected locations, consumers, tests and gaps. Rotate equivalent fresh tasks across editor search plus ripgrep, current AIRK and the reduced product with equal permissions.
- Include exact names, mismatched vocabulary, a dirty file at unchanged HEAD, missing and denied neighbors, partial publication, a stale continuation and filters hiding critical evidence. Measure the cost of losing semantic matches. Compare guided and unguided agent reads with the same model and permissions, counting effort to the first correct citation, missed consumers and unsupported claims.
- Start timing at download. Aim for 14 of 18 people to open a correct citation unaided within five minutes. Require at least 25% lower median time to a correct assessment than the faster baseline without more missed consumers. Count setup, indexing, refresh and failures. Report roles separately. Stop on a scope leak or false assurance of compatibility.
- After two weeks without reminders, ask for a second real use and what changed. If fewer than half return, pause expansion and reassess the value of the UI separately from CLI and MCP reads.
