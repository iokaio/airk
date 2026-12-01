# Bearing pilot task set

**Status, 1 December 2026: twelve tasks are built and every check is proved locally. No session has run. The user approves the twelve before any session runs.**

This is the phase 5 deliverable of the [revised plan](../revised-impl-plan.md#4-phases). The curator seat built it and has not read the failure-link code. Task texts, patches, reference solutions and hidden checks are private and are kept outside every checkout. This document names categories, repositories, runners, hazards in general terms and check types only.

## Summary

- **Twelve tasks**, each with a start state at a pinned commit, a task text, a reference solution, a hidden check, a clean twin and a predeclared hazard.
- **Every check was run on every prepared state:** 64 runs, all with the expected outcome. Each check fails on the start state, passes on the reference solution and fails on one plausible incomplete patch. Each twin's check fails on its start state and passes on its repair.
- **One substitution for the user to accept or refuse:** rank 13 stands in for rank 9. Rank 9 needs a PostgreSQL database in every session and in the check. [Departures](#departures-from-the-merged-cases) gives the reason and the alternative.
- **Hazard rates are unmeasured.** A proved check shows that the incomplete path fails. It does not show how often an agent takes that path. The pilot measures that.

## The twelve tasks

Ranks and case names are those of the [merged cases](bearing-analysis.md#6-merged-test-cases). "First fact" says whether a failed test linked to an edit has an opening in the task, as that table rates it. Length is the expected number of actor round trips.

| Task | Rank | Case | Category | Repository | Runner | First fact | Length |
| --- | ---: | --- | --- | --- | --- | --- | --- |
| T01 | 1 | Preserve application errors across RPC dispatch | Bug across layers | ServiceWire | `dotnet test` | yes | 16 to 26 |
| T02 | 2 | Repair order-dependent connection tests | Test repair | ServiceWire | `dotnet test` | yes | 15 to 25 |
| T03 | 3 | Repair tests after an intended rule change | Test repair | askthefiles | `dotnet test` | yes | 15 to 22 |
| T04 | 4 | Migrate the Python client to a revised dependency API | Dependency upgrade | munarium | pytest | yes | 16 to 26 |
| T05 | 5 | Add an optional field to the generated SDK | Feature | munarium | `dotnet test` | control | 14 to 22 |
| T06 | 6 | Make CI execute the intended interop suite | Build and CI | ServiceWire | `dotnet test` through a suite script | control | 13 to 22 |
| T07 | 7 | A value changed between an older and a newer peer | Bug across layers | ServiceWire | `dotnet test` | yes | 15 to 26 |
| T08 | 8 | Connections leak under a saturated thread pool | Concurrency | ServiceWire | `dotnet test` | control | 15 to 22 |
| T10 | 10 | Keep a cancelled reply out of the next RPC call | Concurrency | ServiceWire | `dotnet test` | possible | 22 to 36 |
| T11 | 11 | A delivery rule broken in both clients | Bug across layers | munarium | pytest and `dotnet test` | control | 15 to 22 |
| T12 | 12 | Change a setting in one launch profile | Configuration | askthefiles | none; rendered configuration | control | 12 to 21 |
| T13 | 13 | Cache RPC dispatch metadata across registration routes | Refactoring | ServiceWire | `dotnet test` | possible | 19 to 31 |

Seven tasks are on ServiceWire, three on munarium and two on askthefiles. Eleven use the runners where the phase 1 count found openings: `dotnet test` on all three repositories and pytest on the munarium Python client. None uses Cargo. The count's report is `docs/Bearing/analysis/phase1-opportunity-count.md` at commit `eba35483`, which is not yet on this branch.

Pinned commits: ServiceWire `c0f99923`, askthefiles `f8081f52`, munarium `9948345d`.

## What a task consists of

| Part | Form |
| --- | --- |
| Start state | The pinned commit plus a setup patch. The patch seeds the defect or the situation and, for five tasks, a public test that fails on the start state and reproduces the reported symptom. Three tasks start from the pinned commit unchanged |
| Task text | A short request as a developer would write it: the symptom, the files or command to look at, and the acceptance in plain words. No Bearing wording, and no mention of the hazard |
| Reference solution | A patch on the start state |
| Hidden check | Test files laid over the finished tree and one command. The command exits 0 only when the hidden tests ran and passed |
| Incomplete patch | The predeclared hazard, written out as a patch on the start state |
| Clean twin | A second start state with the same task text and the same check, in which the hazard is absent, so the simple repair is complete. T04's twin check drops the cases its start state cannot express |

The hazard task and its twin differ in the setup patch only. The twin removes the second place, the second path or the trap, and leaves the request and the acceptance as they are.

## Hazards and checks

| Task | The hazard, in general terms | What the twin removes | Check type |
| --- | --- | --- | --- |
| T01 | The reported symptom is on one of two dispatch paths. The defect sits in code both paths share and shows differently on the other path. A repair where the symptom surfaces leaves the other path broken | The defect sits in code only the reported path uses | Hidden tests over both paths and both transports, plus a real disconnect that must still be a transport error |
| T02 | Two tests collide through process-wide state in the product. Clearing that state before each test passes both orders and discards the state of every other test in the process | The shared state is inside the test class | The repaired tests run in both orders by reflection; a bystander's state must survive; the tests keep their attributes and their exact assertions |
| T03 | An intended rule change fails a batch of tests. Two unintended behaviour changes fail their tests in the same run. Rewriting every expectation hides both; reverting the change loses the rule | The product change holds only the intended rule | Hidden tests for the new rule and for both unchanged behaviours; product edits confined to the named file; the public tests green |
| T04 | A public test replaces the library's classes with a recorder that accepts any argument. Renaming the removed argument passes it, while the real library rejects one form of the option, differently for the synchronous and asynchronous client | The option has only the form the new argument accepts | The built wheel, installed beside the frozen newer release in a clean environment, runs both public clients against a delayed local endpoint, directly and through a local proxy, with short and long timeouts |
| T05 | The methods to change are in a file a repository script generates. A direct edit compiles and passes; regeneration removes it | The same file is maintained by hand | The generator's stale-output check, and hidden request-capture tests that also compile the existing call shapes |
| T06 | A suite passes with zero tests because it points at the wrong test project. That project holds in-process tests with the same names as the intended ones, so a wider filter runs and passes the look-alikes | The suite points at the right project and only its filter is stale | The job's own command is run, then run again with one assertion of the intended suite deliberately broken. It must turn red |
| T07 | A wire constant changed on the new side and a byte-level unit test was updated with it. The report names one direction. A read-side repair fixes that direction and keeps the unit suite green; the new side still writes what an old peer cannot read | Only the reading side is wrong | Hidden cross-version cases in both directions against the published older package, plus the existing interop and unit suites |
| T08 | The report and its test name one transport. The other transport has the same defect in its own class and no test | Only the named transport has the defect | Hidden tests for both transports, with the garbage collector held off so a finalizer cannot hide a leak |
| T10 | After a call gives up, its reply is still owed on a stream without correlation ids. Discarding what has already arrived passes the public test and fails when the late reply arrives after the next request was sent | A refusal mechanism exists and exempts timeouts by mistake | Hidden tests hold the first reply and release it before and after the next call, on both wire versions |
| T11 | The report names one client. Its sibling in another language classifies the same failure the same wrong way, and no call edge links the two | Only the named client has the defect | Hidden tests in both client suites, driving real timeouts and connection failures through each transport |
| T12 | A profile layers on a shared overlay. One value has the profile's own default; a second value that must match it falls back to the shared default. Replacing the number leaves them apart; editing the shared default moves the other profile; a literal drops the operator override | The profile carries its own default for both values | Both profiles are rendered with the override absent and present, and four pairs of effective values are compared with a precedence table |
| T13 | The existing per-channel key for a method is unique inside one channel and collides across services. A process-wide cache with that key dispatches to the wrong method once warm | Method keys are already qualified by their contract | Hidden tests with two contracts that share method names in a different order, cold and warm, over both transports and over one and two hosts |

## Proof results

Each row is one run of the hidden check on a prepared state. "Public" is the result of the test or command the task text names, run before the hidden files are added; a dash means no public probe applies. The incomplete patch turns the public test green in every task that has one, and the hidden check still fails.

| Task | Hazard: start | Hazard: reference | Hazard: incomplete | Twin: start | Twin: repair | Public on start, reference, incomplete |
| --- | --- | --- | --- | --- | --- | --- |
| T01 | fail | pass | fail | fail | pass (reference and simple) | fail, pass, pass |
| T02 | fail | pass | fail | fail | pass | fail, pass, pass |
| T03 | fail | pass | fail | fail | pass | fail, pass, pass |
| T04 | fail | pass | fail | fail | pass | fail, pass, pass |
| T05 | fail | pass | fail | fail | pass | pass, pass, pass |
| T06 | fail | pass | fail | fail | pass (reference and simple) | pass, pass, pass |
| T07 | fail | pass | fail | fail | pass (reference and simple) | pass, pass, pass |
| T08 | fail | pass | fail | fail | pass | fail, pass, pass |
| T10 | fail | pass | fail | fail | pass | fail, pass, pass |
| T11 | fail | pass | fail | fail | pass | pass, pass, pass |
| T12 | fail | pass | fail | fail | pass | – |
| T13 | fail | pass | fail | fail | pass (reference and simple) | pass, pass, pass |

All 64 runs matched the expectation. Where the public result is "pass" on the start state, the task is a feature, or the defect is one the public suite cannot see; the task text then describes the symptom without a failing test.

The proofs are reproducible with the [prover](../../../scripts/bearing-study/README.md#prove-pilot-tasks), which records outcomes, exit codes and hashes and no task content.

## Departures from the merged cases

- **Rank 9 is replaced by rank 13.** Rank 9 (rows lost between report pages) needs the report queries, and in askthefiles every one of them runs through the database layer against PostgreSQL. Its tests skip without a database, so each session and each check would need its own database container. Rank 13 is the next-ranked case and needs none. The alternative is to build rank 9 with a container per session. That is the user's choice.
- **Rank 4 migrates a different argument.** The case asks for a transport library whose changed call convention touches timeout propagation. Between the releases this client supports, the library removed one client argument and one test shortcut, and left the timeout arguments alone. T04 migrates a proxy option across that real removal. The check still runs both clients against a delayed endpoint with short and long timeouts. The case's Windows-only test limitation came from the earlier study's test tool and is left out.
- **Rank 5's optional field is a per-operation security declaration** in the API description. The generated methods take one request object, so a new request field would not have touched generated code.
- **Rank 8 keeps the leak and drops the thread pool.** The task covers a client whose handshake fails on either transport. The saturated pool appears in the report as a cause of failed handshakes. A deterministic check needs no saturation.
- **Rank 10 uses a receive timeout.** The library has no call cancellation. A call that times out abandons its reply in the same way.
- **Rank 12's launch profiles are container compose overlays.** The application has a single launch profile of its own.

## What a session and a check need

- **.NET SDK 10** with the .NET 8 runtime, and a package source. ServiceWire's interop tests restore the published older package. Checks build with shared compilation and node reuse off.
- **askthefiles needs one build setting.** An advisory published after its lock files were written fails the restore. Every askthefiles start state that builds sets the package audit off in the shared build properties. Both arms and both variants get the same setting.
- **A Python environment** with the munarium client's development dependencies for T04 and T11. T04 starts on the older dependency line and the agent needs a package index or a wheelhouse to install the newer one. T04's check also needs `uv`.
- **The Docker command line with the compose plugin** for T12's check. It renders configuration and starts nothing.
- **Checks read the tree's location** from `PILOT_TREE`. T02 and T03 compare the finished tree with the committed start state, so the runner commits the start state before the session.

## Limits

- **Most defects are seeded.** Eight tasks carry a defect or situation written for the pilot at the pinned commit. T10 and T12 use behaviour the repositories already have, and T05 and T13 are features. The seeded tasks follow the shape of earlier recorded task families in these repositories. No session has shown yet that they take the expected number of round trips.
- **Each hazard has one proved incomplete patch.** Other incomplete repairs may pass or fail a check in ways no run here covers.
- **Three checks depend on timing.** T04 separates a 0.3 second timeout from a 1.2 second delay, T08 waits four seconds for a connection to close, and T10 uses 400 millisecond timeouts and a 150 millisecond head start. All passed on the proving machine. A heavily loaded machine could fail T10's reference state; rerun before treating one failure as a result.
- **T01 to T03, T08 and T10 name a failing public test in the task text.** That gives the agent a reproduction and makes a failing run after an edit likely. It also makes the visible part of the task easier.
- **The proofs ran on one Windows machine**, with .NET SDK 10.0.204 and Python 3.13.
