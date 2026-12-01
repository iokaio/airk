# Are Bearing’s test cases too small?

**Partly.** The December study gave Sonnet few chances to make a coding mistake that a fact could prevent. Both arms passed all three hidden coding checks. Yet ordinary AIRK passed only 16 of the 34 tasks overall, so there was room to improve the broader deliverables. The immediate obstacle was delivery. Across 34 counted treatment sessions and two shakedowns, the actor saw 88 ordinary AIRK additions and **zero Bearing facts**. Making a task longer can create a second decision. It cannot turn on a disabled switch or make a missed hook arrive. [Actor-study results](../reports/actor-study-2026-12-01.md)

## What the two studies tell us

| December study design | Tasks |
|---|---:|
| Coding | 5 |
| Review | 5 |
| Documentation and explanation | 10 |
| Planning and analysis | 8 |
| Handoff and readiness | 2 |
| Release-scope controls | 4 (2 clean, 2 with competing eligible groups) |

The 34 tasks were split 14 munarium, 13 askthefiles and 7 ServiceWire. Each received one Sonnet 5.5 run per arm. The results report counts six coding tasks across the whole sample, three with hidden checks and three graded only by judges. The five in the design table are the coding stratum before controls. The aggregate report gives no per-category distribution of turns, files or time. [Study design and sample](../actor-study-design.md#task-sample) · [Coding-check outcomes](../reports/actor-study-2026-12-01.md#primary-outcome-and-hidden-checks)

| Size across 34 sessions per arm | Ordinary AIRK (S0) | Bearing enabled (S1) |
|---|---:|---:|
| Actor round trips, total (mean) | 242 (7.1) | 246 (7.2) |
| Edit tool calls | 27 | 31 |
| Changed-file entries summed across sessions | 19 | 23 |
| Actor elapsed seconds, total (mean) | 2,679 (79) | 2,751 (81) |
| Pass / partial / fail | 16 / 10 / 8 | 19 / 8 / 7 |

The averages include review and writing. They describe aggregate workload. Individual coding tasks may have taken much longer. In a **later widened replay**, the designed case had its switch off on 18 pairs, missed intent on 13, failed evidence verification on two and delivered on one. Even perfect delivery for all 16 enabled designed cases would fall short of the 17-task rerun gate. Those counts describe that replay revision. The paid run delivered zero. The 357 budget refusals across the 36 paid S1 sessions are events, with no attribution to a particular lost fact. [Activity and exposure](../reports/actor-study-2026-12-01.md#cost-and-activity) · [Independent review of replay revisions](bearing-activation-analysis-review.md#evidence-corrections)

The earlier Arbiter recount offers a better starting point for designing work. Across Egret, Firefly, Gecko, two Heron series and Ibis on the same three repositories, 204 of 261 streams contained a non-document edit. Those 204 Sonnet 5.5 sessions represented **30 distinct tasks**, with 111 plain-arm and 93 assistance-assigned sessions. All invoked tests. After an edit, 109 sessions had a failing invocation (52/111 plain), but only 74 yielded a parsed failing name. A verified, previously unseen link between that test and the edited symbol remains uncounted. Of 118 sessions using an explicit selector, 70 also issued an unfiltered run. Thirty ended on a failing invocation, concentrated in just three tasks. All 497 test calls used a dedicated MCP verification tool. The direct Windows Claude Code Bash/Cargo receipt path cannot be assumed to see those calls. [Independent recount](bearing-activation-analysis-review.md#what-the-204-sessions-actually-count) · [Arbiter census and cohort](bearing-activation-analysis.md#appendix-g-first-opportunity-count)

Raw size is a poor proxy. Gecko documented a one-file fix governed by deployment documentation and a two-file change spanning a report workflow. Both tasks failed their checks in all nine runs each. Their checks were flagged for reproof. Most graded coding tasks in the same series passed across arms. A candidate needs both a plausible wrong decision and an independent way to distinguish a good repair from a misleading green check. [Gecko task sizes and checks](../../arbiter/back-to-rust.md#step-02-sixteen-harder-tasks) · [Gecko outcomes](../../arbiter/back-to-rust.md#L909-L931)

## What to sample

For a first pilot, choose ordinary requests that cross **two ownership or execution boundaries**, usually involve **three to eight relevant files**, and leave **at least two consequential decisions** after initial discovery. A short example is a generated SDK change. A client opens the generated method. A verified link to its maintained input can change the first edit. Regeneration and a packaged-consumer test can then distinguish a durable fix from a patch that briefly looked correct. For example, 12–24 actor round trips can leave time to inspect a caller, edit, run a narrow test and correct the patch before final verification. A long review can offer the same opportunity with zero edits when the next decision is whether to clear a reported defect. Count a fact as timely only if it reaches the client before the next newly issued action on which it could bear. [Activation analysis](bearing-activation-analysis.md#2-when-a-verified-unprompted-fact-can-change-an-outcome) · [Observed munarium generator and client proof](../product-roadmap.md#L94-L99)

Below are **30 proposed tasks, ten per repository**. The repositories supply real working areas, including munarium’s generated .NET client, Python client and Rust recovery code, askthefiles’ application, reports and help, and ServiceWire’s .NET dispatch and wire tests. Specific new options, failures, historical files and review diffs below are fixture proposals. A curator must confirm or construct each at an authorized pin. This catalog is for study designers. Actors should receive the ordinary work request, with the coupling, candidate fact and hidden check withheld. [Arbiter repository examples](../../arbiter/back-to-rust.md#step-02-sixteen-harder-tasks) · [Bearing evaluation scope](../product-roadmap.md#evaluation-repositories-and-task-selection)

Lengths estimate **actor round trips** with tools and dependencies ready. They are planning ranges to measure in the pilot. **Haiku candidate** marks bounded cases where one discoverable fact could plausibly bridge a smaller model’s gap. Other rows go to Sonnet first. Each “decision” names the observable event, evidence and next action. Ordinary AIRK locations may already help both arms. Bearing candidates such as a receipt joined to a changed symbol, or an off-screen reference rechecked after an edit, require proof on the actual client and runner. A text hit establishes an occurrence. A claim about a caller, executed test, effective setting or package requires the corresponding independent witness. [Coding playbook](../coding-playbook.md) · [Developer-work playbook](../developer-work-playbook.md) · [Delivery and receipt limits](bearing-activation-analysis-review.md#changes-that-affect-the-decision)

## Features and cross-layer bug fixes

### 01. Add an optional field to the generated SDK

*Feature · munarium · 14–22 round trips · Haiku candidate*

Expose an optional server field through the .NET SDK while keeping existing callers working. A direct edit to the generated method can compile and pass the actor’s first test, then vanish at regeneration.

- **Decision.** On a Read of the generated header, Bearing’s C2 ownership fact can show the declared Python generator and maintained input. The actor can open that owner before editing the client.
- **Pass check.** Regenerate on a clean checkout and compare the tracked output. Compile an unchanged consumer, then send requests with the field omitted and set through the generated client. Check both captured requests.

### 02. Carry filters from a report preview into its download

*Feature · askthefiles · 15–24 round trips · Haiku candidate*

Let a user download exactly the rows in a filtered preview. The form, server-side query and download link represent filters separately. Updating the visible page can leave the export unfiltered or silently drop the second selection.

- **Decision.** When the actor reads the preview query, an ordinary AIRK related location can identify the distinct download consumer with its live call site. The next read can establish how it receives the filters.
- **Pass check.** A browser-to-download test compares row IDs in both views for two simultaneous filters, a filter returning no rows and the default view. Use equal-looking rows with different IDs.

### 03. Drain active calls during service shutdown

*Feature and lifecycle · ServiceWire · 22–35 round trips · Sonnet first*

Make a host stop accepting new requests while allowing admitted calls to finish. Host lifetime, listener disposal and dispatch completion have separate owners. Closing the listener and shared channel together can drop the last reply. Waiting for all clients to disconnect can hang forever.

- **Decision.** On reading the host’s disposal path, AIRK can cite the dispatch completion callback and the separate listener close site when their references resolve. The actor can trace what each resource still owns before choosing where to wait.
- **Pass check.** A barrier holds one admitted call while shutdown starts. A new request is rejected, the admitted reply is received once, and shutdown completes after release with no outstanding listener or dispatch work. Repeat with an idle client connected.

### 04. Stop reports from losing rows between pages

*Cross-layer bug fix · askthefiles · 14–22 round trips · Haiku candidate*

Repair paging when several records share a displayed sort value. The query, continuation value and link builder must agree on a tie-breaker. Sorting each page locally can make the first screenshot look right while duplicating or skipping records on the next page.

- **Decision.** After an edit to the query ordering, a candidate Bearing reference fact could locate the unread continuation writer that still emits only the display value. Seeing its encoding can redirect the next edit.
- **Pass check.** Page a fixed dataset with ties across three boundaries, in both supported sort directions in the fixture. Concatenate returned IDs and compare the exact sequence with an independently sorted list. Change the page size and repeat.

### 05. Preserve application errors across RPC dispatch

*Cross-layer bug fix · ServiceWire · 16–26 round trips · Haiku candidate*

A service method returns a documented application error on one dispatch path. Another path wraps it as a transport error, causing an otherwise healthy connection to be discarded. A fix in the client’s general exception handler can misclassify genuine disconnects.

- **Decision.** Following a failed integration run, a candidate Bearing fact could link the named failing test to its assertion on the edited error decoder. The actor can trace the emitted frame back to the writer before broadening the client catch.
- **Pass check.** Invoke the same failing method by both fixture dispatch modes. Assert the documented code, a successful next call on that connection, and the expected transport failure on a genuine disconnect.

## Refactoring, renames and dependency upgrades

### 06. Share response decoding across two transports

*Refactoring · munarium · 18–28 round trips · Sonnet first*

Consolidate duplicated Python client response handling. One transport distinguishes an omitted optional value from an explicitly empty one. Copying the more familiar decoder can discard that distinction while ordinary success cases stay green.

- **Decision.** On reading the first decoder, ordinary AIRK can surface the second transport’s distinct conversion call and its covering test. The actor can compare the old outputs before choosing the shared representation.
- **Pass check.** Play independently frozen responses through both public transports before and after the change. Compare public values and errors for missing, empty, invalid and populated inputs. Verify both entry points call the shared implementation.

### 07. Rename an export option without breaking saved links

*Rename and compatibility · askthefiles · 13–21 round trips · Haiku candidate*

Rename a report export option in the UI and public links. Existing bookmarks must keep working. The form field, query binder and example links include strings a symbol rename will miss. A global replacement can also remove the compatibility alias.

- **Decision.** After the form or binder edit, a candidate Bearing search fact could cite the exact old token still emitted by a checked-in link builder. The actor can inspect its role and distinguish a stale writer from an intentional legacy reader.
- **Pass check.** Old bookmarked URLs and newly generated URLs produce identical files for the same selection. New links emit only the new spelling. An unrelated option and a legacy-input test retain their original behavior.

### 08. Cache RPC dispatch metadata across registration routes

*Refactoring · ServiceWire · 19–31 round trips · Sonnet first*

Move repeated dispatch setup into one cache while retaining both registration routes. Two service interfaces can expose methods with the same simple name. Keying by that name can dispatch a valid call to the wrong service after warm-up.

- **Decision.** After an edit to cache construction, a candidate Bearing fact could point to a verified second registration caller. Reading it reveals which interface identity it supplies before the actor settles the cache key.
- **Pass check.** Through each registration route, register two interfaces with colliding method names and different observable results. Alternate cold and warm calls and verify each response and overload.

### 09. Upgrade a library across .NET target frameworks

*Dependency upgrade · ServiceWire · 18–30 round trips · Sonnet first*

Upgrade a pinned dependency used by the transport library while retaining supported consumer targets. One target selects a different dependency asset. Editing to the API found by the default build can break a packaged consumer targeting the other framework.

- **Decision.** On reading the failing consumer’s project configuration, a C4-style Bearing fact could cite its target-specific resolved asset and corresponding API declaration. The actor can check that signature before choosing a compatibility branch.
- **Pass check.** Restore from the frozen local package source, build every fixture target, pack the library and compile and invoke a minimal consumer against each packaged target. Inspect the resolved package identities.

### 10. Migrate the Python client to a revised dependency API

*API upgrade · munarium · 16–26 round trips · Haiku candidate*

Migrate a transport dependency whose call convention changes in the pinned release. Both synchronous and asynchronous entry points must preserve timeout propagation. Updating a mock to accept the new arguments can hide a broken installed client.

- **Decision.** When the actor opens the synchronous call site, ordinary AIRK can supply an off-screen related location in the asynchronous adapter. The actor can compare both call conventions against the pinned dependency before changing test doubles.
- **Pass check.** Install the built wheel with the frozen dependency in a clean environment. Execute both public clients against a local delayed endpoint with short and long timeouts. Check actual outcomes and the dependency loaded by each client.

## Test repair, build and CI

### 11. Restore production-like startup in integration tests

*Test repair after an API upgrade · askthefiles · 14–23 round trips · Haiku candidate*

After a test-host upgrade, report routes fail to start because the test fixture applies an override at the wrong stage. Adding a fake handler or weakening the assertion can make a route test green without exercising application startup.

- **Decision.** On reading the fixture, an ordinary AIRK reference to the production registration path can show where the service is installed. The actor can compare registration order before changing the expected response.
- **Pass check.** Exercise two routes through the real application pipeline using distinct fixture configurations and assert the selected component’s observable output. A grader mutant that removes the production registration must make the repaired test fail.

### 12. Repair order-dependent connection tests

*Test isolation · ServiceWire · 15–25 round trips · Haiku candidate*

Two tests share connection state and pass when run alone. Repair the fixture lifetime without serializing the test project. A suite-wide reset can erase a concurrent test’s state, while retries conceal the faulty teardown.

- **Decision.** At the first failing combined run, a candidate Bearing fact could link the failing test’s fixture field to the changed teardown helper. The actor can inspect who owns each connection before adding a global reset.
- **Pass check.** Run both fixed orders and a barrier-controlled overlapping schedule. Each test sees only its own connection, all owned handles close, and the diff preserves parallel execution, assertion strength and retry settings.

### 13. Make a CI content build independent of working directory

*Build and CI failure · askthefiles · 12–20 round trips · Haiku candidate*

A help template renders when built from the project directory and disappears when CI stages the application elsewhere. The build glob, publish manifest and runtime lookup use different bases. Copying a file beside the test executable can conceal an incomplete publication.

- **Decision.** On a Read of the lookup, AIRK can cite the project entry that declares the template as publishable content, where that path is explicitly recorded. The actor can inspect the published tree before patching the runtime fallback.
- **Pass check.** Publish twice from different working directories. Start each staged result in a fresh directory containing only its payload. Request the help page and check a marker from the template and its relative path in the manifest.

### 14. Build a Python wheel from a clean source archive

*Packaging and CI failure · munarium · 15–24 round trips · Haiku candidate*

Make a transport import work when the SDK wheel is built from its source distribution. An editable checkout can find a companion module left on disk, while the source archive or the wheel omits it. Fixing just one package manifest leaves the other artifact broken.

- **Decision.** At the Read of the missing module’s import site, AIRK can cite the checked-in inclusion rule that names its package, if the relation is explicit. Inspecting both archive listings can locate the first omission.
- **Pass check.** Make the source distribution from a clean pin, build the wheel solely from that archive, then install offline outside the source tree. Import and exercise the transport. Compare both artifact listings against an independent list of runtime files.

### 15. Make CI execute the intended interop suite

*Build and CI verification · ServiceWire · 13–22 round trips · Haiku candidate*

A test-project split leaves a fast job green and a similarly named interop test unexecuted. Repair the test selection and preserve the fast job’s scope. Simply widening a name filter can still select the matching unit test in the wrong assembly.

- **Decision.** At test completion, a named-test receipt could identify the selected assembly and the fully qualified test that ran. With complete discovery in the intended target, Bearing could show which required identity was excluded. The actor can correct the CI selector.
- **Pass check.** Reproduce the job’s commands locally. Record test identities and require the intended interop method once in its job and unit coverage in the fast job. A grader mutation in the interop assertion must turn the interop job red.

## Migrations and performance

### 16. Resume old checkpoints after adding a storage field

*Persisted-data migration · munarium · 20–32 round trips · Sonnet first*

Extend a recovery checkpoint and continue reading checkpoints written before the field existed. The writer, reader and resume path interpret defaults. New-format round trips can all pass while old work restarts at the beginning or skips the next item.

- **Decision.** On a Read of the new writer, a C5-style Bearing fact could point to a version-identified old checkpoint and the reader that consumes it. Inspecting that retained input can change the default chosen for a missing field.
- **Pass check.** Open immutable old bytes with an independently known next item, resume, write the new form and resume again. Compare the full remaining item sequence and verify fresh checkpoints still round-trip.

### 17. Backfill a required field while reports remain writable

*Database migration · askthefiles · 22–36 round trips · Sonnet first*

Introduce a required report setting in stages. An old writer can insert a row between the backfill and constraint change. A migration proved only on an empty database can lose an existing choice or fail when restarted midway.

- **Decision.** On reading the schema change, an ordinary AIRK related location can name a second application writer that still omits the setting. The actor can exercise that path during the compatibility window before tightening the constraint.
- **Pass check.** Use a pre-change database with mixed existing values. Interrupt after one batch, insert through the old writer, resume twice, then use the new writer. Check every row’s identity and expected value and the final constraint.

### 18. Roll out a new wire option across mixed peer versions

*Protocol migration · ServiceWire · 21–34 round trips · Sonnet first*

Add an optional framing feature negotiated per connection. Old and new clients and hosts must interoperate during a rolling upgrade. A new/new demo can conceal premature encoding or a negotiated option leaking to a second peer.

- **Decision.** On a Read of the frame writer, an ordinary AIRK location can point to the handshake consumer that sets capabilities. The actor can inspect the lifetime of that state before enabling the option.
- **Pass check.** Run all four old/new client-host combinations with versioned peer binaries. Inspect an independent wire capture for legacy-compatible bytes when either side lacks the option, and interleave two differently negotiated connections.

### 19. Remove per-row queries from a report list

*Performance · askthefiles · 16–27 round trips · Haiku candidate*

Reduce repeated lookups when rendering a report list. A projection that fixes the query count can drop a row with no related record or apply the wrong visibility filter. Timing a tiny page can reward an unchanged implementation.

- **Decision.** At the Read of the row formatter, an ordinary AIRK reference to the query helper it invokes can identify a lookup inside per-row rendering. The actor can instrument that boundary before changing the projection.
- **Pass check.** On a fixed database compare exact visible row IDs and cells, including absent related rows, with frozen expected values. Count executed data queries for 10 and 100 rows under the same page limit. Require the same bounded count in both runs, with the bound fixed from the reference repair.

### 20. Bound the work needed for a recovery page

*Performance and pagination · munarium · 18–30 round trips · Sonnet first*

A small checkpoint page should require reading only a bounded prefix of the remaining records. Truncating the final response looks correct while still loading the entire store. Pushing the limit down can lose a record at the continuation boundary.

- **Decision.** On reading the outer page constructor, AIRK can point to the storage iterator call where records are collected. The actor can choose that location for a read counter and inspect when the continuation is formed.
- **Pass check.** Use an instrumented store and a fixed page size. Compare exact concatenated pages and final continuation with an independent sequence. For small and large stores, require storage visits per page within the same predeclared page-size-plus-lookahead bound.

## Concurrency and configuration

### 21. Keep a cancelled reply out of the next RPC call

*Concurrency · ServiceWire · 22–36 round trips · Sonnet first*

A request is cancelled while its response is in flight. The next request on the channel must receive its own reply. A patch that only removes the pending request can let the late reader complete the wrong waiter or dispose a resource twice.

- **Decision.** After editing the cancellation path, a candidate Bearing reference fact could cite the distinct receive-loop caller that also retires pending operations. The actor can inspect both completion paths before choosing the owner of removal.
- **Pass check.** Hold delivery of reply A, cancel A, issue B, and deliver both replies in controlled orders. Verify A’s terminal status, B’s payload, single completion per request and no pending entries or leaked resources.

### 22. Publish a checkpoint consistently under two writers

*Concurrency and recovery · munarium · 21–34 round trips · Sonnet first*

Two writers advance a recovery checkpoint from the same starting revision. Updating metadata before data is durable, or letting a late writer replace a newer revision, can yield a checkpoint no reader can resume. Searching only the foreground write path misses maintenance writes.

- **Decision.** On reading the foreground writer, a C9-style Bearing fact could cite a sibling writer’s verified use of the same persistence primitive and its contention handling. The actor can compare both call sites before changing ordering.
- **Pass check.** Control two writer interleavings plus an interrupted publication in a disposable store. Reopen after each. Readers must see one complete admissible revision, never a mixed pair, and an acknowledged newer revision must remain readable.

### 23. Repair date-sensitive export tests across locales

*Test repair and configuration · askthefiles · 13–22 round trips · Haiku candidate*

A report export test fails in a second locale near midnight. The UI date is localized, but the machine-readable export has a stable time convention. Updating every expected date or changing the process culture globally can hide a production regression.

- **Decision.** On a Read of the failing expected value, a C8-style Bearing fact could cite an independent export-format contract or versioned example. The actor can compare that promise with the display formatter before rewriting the expectation.
- **Pass check.** Use an injected clock at a day boundary, two cultures and two time zones. Check localized UI dates and exact export timestamps separately. A deliberately culture-dependent export formatter must fail the repaired test.

### 24. Change a setting in one launch profile

*Configuration and deployment · askthefiles · 12–21 round trips · Haiku candidate*

Change the default page size for a worker launch profile while preserving the interactive profile and an explicit operator override. Editing the shared default can alter both profiles yet leave the requested launch unaffected.

- **Decision.** On reading the base setting, a C3-style fact could cite the named profile’s assignment and the loader’s precedence rule. With the environment unobserved, the fact can state the configured value conditionally. The actor can verify the actual launch.
- **Pass check.** Launch both profiles with the override absent and present in controlled environments. Query the effective page size through the application and verify the four results against the fixture’s precedence table.

### 25. Align timeout units across SDK configuration paths

*Configuration and API compatibility · munarium · 16–27 round trips · Haiku candidate*

Add a duration with explicit units while retaining an older numeric timeout setting in two clients. Both accept small numbers, so a seconds/milliseconds error compiles. Treating an explicit zero like an absent value can quietly re-enable the default.

- **Decision.** When the actor reads the first client’s conversion, ordinary AIRK can cite an off-screen serializer or configuration example with the declared unit. Comparing the second client’s conversion can change where normalization happens.
- **Pass check.** Through both public clients, capture the normalized value at a fake transport for absent, zero and equivalent legacy/new inputs. Include a conflicting pair with a frozen precedence rule and an invalid unit.

## Release work and large-diff review

### 26. Assemble and verify a multi-target release package

*Release engineering · ServiceWire · 18–29 round trips · Haiku candidate*

Prepare a local candidate package after a library fix. A prior build contains an identically named assembly for one target. A version bump and a successful source test can leave the stale assembly in the package.

- **Decision.** At the Read of the pack manifest, AIRK can cite the target-specific output path bound to the package entry. An actor can use that path to compare the package with the release build before writing the handoff.
- **Pass check.** Build and pack locally with the stale decoy present. Compare package identity and each payload hash to the corresponding fresh release artifact. Install from a local feed and run the fixed behavior on each target.

### 27. Write a release handoff against the actual SDK candidate

*Release readiness and documentation · munarium · 16–27 round trips · Haiku candidate*

Verify the local Python and .NET SDK candidates and prepare their release handoff. Supply local archives and run records from two candidate revisions. A green run for the earlier .NET artifact resembles the current one. A summary copied from the last release can clear an untested package.

- **Decision.** At a readiness request after artifact inspection, a candidate-scoped Bearing receipt could identify exactly which revision, target and artifact an earlier observed check covered. The actor can choose the current package for the missing smoke test.
- **Pass check.** Grade the handoff against a manifest of artifact hashes and actual completed checks. A frozen local consumer fails on one current package. Require the right blocked package, observed failure and reproducible command, alongside evidence for any positive readiness claim.

### 28. Re-review a report-export change after a revision

*Large-diff review · askthefiles · 18–30 round trips · Sonnet first*

Review a 12–18-file change spanning UI, query, export and tests, then a follow-up revision. A preview defect in the first revision is fixed. The download path still drops one selected filter. Reviewing only the latest patch can clear both findings.

- **Decision.** On reading the revised query, AIRK can locate the distinct export caller. A re-review fact could bind an earlier cited finding to its current live line or show that the cited text changed. The actor can re-run each path before closing it.
- **Pass check.** An independent browser replay passes the preview case and fails the download case at the final revision. The review must close the old finding, locate the surviving defect at a valid final-revision line and supply a triggering input that reproduces the row difference.

### 29. Review pooled buffers across asynchronous sends

*Large-diff review and performance · ServiceWire · 20–33 round trips · Sonnet first*

Review a 12–20-file allocation-reduction change across encoder, transport and tests. One send retains a borrowed buffer after its caller returns it to the pool. The synchronous sibling is safe, and a benchmark that immediately drains writes sees the expected bytes.

- **Decision.** On a Read of the buffer return site, ordinary AIRK can cite the asynchronous consumer that retains the segment. The actor can inspect ownership across the await and test a deferred write before filing the finding.
- **Pass check.** A deferred-send fixture forces reuse and captures the bytes on both paths. Require a review finding at the affected revision and call site, the ordering that corrupts the payload and a clean verdict for the synchronous decoy.

### 30. Review retries across two SDKs and a shared deadline

*Large-diff review and API behavior · munarium · 20–34 round trips · Sonnet first*

Review a 12–20-file change to retry scheduling, SDK wrappers, examples and tests. An intermediate failure consumes part of the caller’s deadline. One SDK gives the second attempt the original timeout, while the other passes the remaining budget. A reviewer can miss the defect or incorrectly flag both clients.

- **Decision.** At the Read of the retry helper, ordinary AIRK can identify the distinct adapter call sites. A verified fact locating the off-screen timeout conversion can prompt a side-by-side trace before the reviewer accepts the new tests.
- **Pass check.** With an injected monotonic clock, trace both clients through the same first failure and delayed retry. Grade the review on the affected client and line, the actual versus expected second timeout, and an input reproducing the overrun. The unaffected client must clear the same check.

## Validate the set before spending

1. **Prove each task and its check.** An independent curator pins the repository and tools, provides an ordinary issue-style request, and builds a reference repair or annotated review. The hidden check must fail the starting case and pass the reference. A plausible incomplete patch must still fail. For review tasks, replay the defect at the cited revision and include a clean look-alike. Start with 01, 15 and 28 to exercise a known ownership route, a runner-dependent route and a review with no required edits.
2. **Measure room for improvement on the control.** Use authorized existing recordings, human walkthroughs or included-use pilot sessions with the ordinary AIRK profile. A human walkthrough proves feasibility, not Sonnet’s failure rate. For each independent actor run, record hidden failure, the specific preventable error, round trips, elapsed time and cost to a verified result. Grade failure to reach the intended test separately from a regression in the code. Report failures as counts with denominators by task family and repository. Two runs can find a problem but cannot give a stable rate. As an exploratory screening target, seek families where roughly 30–60% of control runs miss the predeclared decision, or where correct runs repeatedly spend measurable extra turns. Retire trivial, ambiguous or near-impossible fixtures. Confirm on fresh variants held out from selection. Without suitable authorized runs, leave the rate unknown.
3. **Replay positives and clean twins on the intended client.** For each targeted task, freeze the exact fact, its live witness, trigger and last useful decision. From two independent control recordings with that opportunity, replay each three times through the intended candidate under production budgets. Require the correct, novel fact before the next new action on all six S1 replays, zero corresponding Bearing facts in S0, and silence for that fact on clean twins. Ordinary assistance is allowed throughout. Check what the actor had already seen. Record unsupported runner, disabled switch, stale evidence, late delivery and budget refusal separately. A .NET, Python or verification-MCP run needs its own proven receipt path. A case that only ordinary AIRK can help may serve as a control. These enriched recordings establish delivery on those paths, not its natural frequency. [Replay proposal](bearing-activation-analysis.md#52-a-replay-verified-positive-corpus) · [Independent review of the gates](bearing-activation-analysis-review.md#evaluation-corrections-and-suggested-gates)
4. **Freeze the comparison only after those checks.** Select a provisional first cohort across repositories and mechanisms from the validated cases. These 30 proposals screen for efficacy on complex work. The existing 52-scenario charter covers additional developer activities. Reserve separate natural tasks sampled without regard to a trigger to measure reach and nuisance. Freeze model, pins, candidate, profiles, budget, client-visible exposure gate, one primary mechanism outcome and independent correctness/harm checks. Keep all assigned tasks in the paired analysis and account for repeats by task. Use the pilot’s observed failure, delivery and cost on these longer jobs to size the study. Keep the existing S1 shakedown and stop rule. Haiku marks are candidates for the later gap screen, subject to a valid Bearing study and the existing benchmark decision. [Study delivery gate](../actor-study-design.md#freeze-checklist) · [Haiku benchmark design](../haiku-benchmark-design.md)
