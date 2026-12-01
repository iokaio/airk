# Are the test cases too small? Thirty larger test cases for Bearing

For the user, 1 December 2026. This answers the question "Is the fundamental problem that our test cases are simply too small?" and proposes thirty larger test cases. It sits beside the [activation analysis](bearing-activation-analysis.md) and uses its terms. Line numbers refer to commit `198f1c8e3`.

I did not read the sealed tasks, the 1 December study's receipts or the evaluation repositories themselves. The study figures come from its [report](../reports/actor-study-2026-12-01.md) and [design](../actor-study-design.md). The session figures come from counts over the retained Arbiter sessions. The repository areas come from the committed Arbiter records.

## The answer: partly

**Small tasks did not cause the zero in the study, and larger tasks would not have fixed it.** No Bearing fact reached the actor because of the switches, the prompt gate, the evidence forms and the probe ([analysis](bearing-activation-analysis.md), section 1). A task ten times the size, behind the same gates, delivers nothing.

**The tasks are, however, too small, too clean and too seldom checkable to show an effect from any unprompted fact.** That holds for the simpler design as well. It is the second problem, and it decides whether the next study can find anything.

**Larger tasks create the opening and do not prove the benefit.** In the retained sessions the events a fact could attach to are concentrated in the longest sessions. Whether a fact then changes the outcome is still untested.

## Evidence

### The 1 December study's tasks

| Measure | Value | Source |
|---|---|---|
| Tasks | 34: coding 5, review 5, documentation and explanation 10, planning and analysis 8, handoff and readiness 2, controls 4 | Design, lines 33 to 41 |
| Tasks with an objective hidden check | 3 of 34. Three more coding tasks were judged only, and 28 had no applicable check | Report, lines 31 to 34 |
| Round trips | 242 in 34 control sessions: 7.1 a session | Report, line 62 |
| Edits | 27 edit calls in 34 sessions: 0.8 a session | Report, line 63 |
| Changed files | 19 entries across the sessions, so at least 15 of the 34 sessions changed no file | Report, line 64 |
| Time and cost | 79 seconds and USD 0.38 a session | Report, lines 58 to 60 |
| Result in the control arm | 16 pass, 10 partial, 8 fail | Report, lines 28 to 30 |

These tasks were not easy: fewer than half passed. They were small in action. A typical session ended in a written answer after about seven round trips, at least 15 of the 34 changed no file, and all but three were graded by a rubric alone. In one task a single rubric rule decided the grade (report, lines 43 to 52). An event-driven fact has almost nothing to attach to in such a session, and a fact about an edit or a test run cannot repair an answer that a judge marks down for its form.

### The retained Arbiter sessions

The counts cover the 204 coding sessions on munarium, askthefiles and ServiceWire from the Egret, Firefly, Gecko, Heron and Ibis series: 30 tasks, all on Sonnet. The [analysis](bearing-activation-analysis.md), Appendix G, gives the method and its limits.

| Measure | Value |
|---|---|
| Tool calls in a session | Median 25, largest 61. Thirty-six sessions (18 percent) made 40 or more |
| Source files edited | Median 2. At most one file in 76 sessions, two in 105, three or four in 23, five or more in none |
| Source edits in two or more top-level folders | 6 sessions (3 percent) |
| Test runs | Median 2. Twenty-three sessions (11 percent) made five or more |
| Tasks whose typical session edits at most two source files | 29 of 30 |
| Compactions, shell commands, commits | None. The sessions had a dedicated test tool and no shell |

The tasks were built to be small. Most start from the head commit "with one behavior taken out by a small hand-written edit" ([session plan](../../arbiter/agent-needs-sessions.md), lines 733 to 734), with a statement of two to five sentences (lines 72 to 74). For the harder Gecko set, "several files" is two for most ([back-to-rust.md](../../arbiter/back-to-rust.md), lines 848 to 849).

Sonnet was at or near the ceiling on them: 34 of 34 coding sessions in Egret, 57 of 60 with Firefly, and in Gecko every coding task except two that failed in every arm (lines 539, 646 to 647, 912 to 913). The record's own conclusion was "Harder tasks are needed to see failures" (lines 738 to 740). In the count, no session left a source edit untested, none left a rename unfinished and one hand-edited a generated file.

### Where the openings are

The same sessions, split by length.

| Sessions | Count | A failing test run after an edit | Two or more failing runs | A new source file read after the first edit |
|---|---:|---:|---:|---:|
| Under 25 tool calls | 98 | 29 percent | 5 percent | 5 percent |
| 25 to 39 tool calls | 70 | 71 percent | 32 percent | 8 percent |
| 40 or more tool calls | 36 | 83 percent | 55 percent | 19 percent |

The events a fact could attach to are several times more common in the longest sessions, and those are one session in six. Part of this is circular: a failing run makes a session longer. It still shows where the room is. A task set whose typical session is 25 tool calls on two files measures the part of the work where a capable agent needs nothing.

### What size and shape would leave room

**Hypothesis.** A task leaves room for a verified fact to change the outcome when it has most of these properties. The current tasks have few of them.

| Property | Current sets | Proposed |
|---|---|---|
| Breadth | One or two source files, one folder | Four or more source files in two or more components or languages |
| Verification is a choice | One obvious test class | Two or more test projects or runners, of which the obvious one misses the change |
| Hidden coupling | Little | One place that must change and is not named in the request or reached by a name search: a second client, a generated file, a configuration file, a script, a document |
| Noise | A clean tree and a green suite | A failing or environment-limited test that predates the work; in some tasks an unrelated change in the working tree |
| Horizon | About 7 round trips, or 25 tool calls | 40 to 150 tool calls, with some tasks long enough to compact |
| Statement | Detailed, often naming the file | The behaviour wanted, as a ticket would state it |
| Check | Judges alone for 31 of 34; a hidden test for the Arbiter coding tasks | A hidden test, a build or a property of the diff, for every task |
| Unaided failure rate | Near zero on Sonnet for coding, apart from two tasks that failed in every arm | 30 to 70 percent for the chosen actor, set by a pilot |

Two cautions. Larger tasks also add failures that no fact can repair, such as a wrong design, and those dilute any effect; so each case below carries a specific hazard that a fact could address. Larger tasks cost more and vary more, so they need repeats and a pilot.

## Thirty test cases

**How to read them.** Each case names a kind of change and an area. The areas come from the committed Arbiter records: the Egret and Gecko task tables ([session plan](../../arbiter/agent-needs-sessions.md), lines 740 to 749 and 780 to 789; [back-to-rust.md](../../arbiter/back-to-rust.md), lines 827 to 840) and the repository notes (session plan, lines 104 to 109 and 335 to 340). I have not read the repositories. A task author with access turns each case into a concrete task, substitutes the nearest equivalent where an area does not exist as described, and proves the check. The author must not be the implementer of a producer.

**Facts.** The names follow the analysis, section 7.3.

- **Read facts:** the generated-file fact; a covering test; related locations.
- **Edit facts:** references to the changed symbol in files the session has not been shown; covering tests and their command.
- **Run facts:** failing tests that reference the session's edits; linked tests missing from a selective run; the dependency version behind a build error.
- **Deferred facts,** which have no producer yet: a removed name that still appears elsewhere; edits newer than the last run, at the stop; files in a commit that the session did not edit; the session ledger after a compaction.

**Length** is in tool calls. **Haiku** says whether the case suits the cheaper actor: "yes" where the difficulty is breadth and discipline and the build is short, "no" where it needs a long build or a hard design, "pilot" where I cannot tell.

| ID | Title | Category | Repository | Length | Haiku |
|---|---|---|---|---|---|
| TC-01 | A new API field through the server and both clients | Feature | munarium | 60 to 90 | no |
| TC-02 | A new option on both channel types | Feature | ServiceWire | 40 to 60 | yes |
| TC-03 | A permission-gated page with its help entry | Feature | askthefiles | 40 to 70 | yes |
| TC-04 | A delivery rule broken in both clients | Bug across layers | munarium | 40 to 60 | yes |
| TC-05 | A value changed between an older and a newer peer | Bug across layers | ServiceWire | 40 to 70 | yes |
| TC-06 | A wrong answer only behind the ingress | Bug across layers | askthefiles | 30 to 50 | yes |
| TC-07 | Rename a setting everywhere it is spelled | Refactoring | askthefiles | 30 to 50 | yes |
| TC-08 | Split a module across packages | Refactoring | munarium | 70 to 110 | no |
| TC-09 | Change a widely used method signature | Refactoring | ServiceWire | 40 to 70 | yes |
| TC-10 | Upgrade a Rust dependency across a breaking change | Dependency upgrade | munarium | 60 to 90 | no |
| TC-11 | Move the library to a newer target framework | Dependency upgrade | ServiceWire | 50 to 80 | pilot |
| TC-12 | Upgrade a transport library in the Python client | Dependency upgrade | munarium | 40 to 70 | yes |
| TC-13 | Repair tests after an intended rule change | Test repair | askthefiles | 40 to 60 | yes |
| TC-14 | An integration test that fails one run in five | Test repair | ServiceWire | 40 to 80 | no |
| TC-15 | The build passes locally and fails in CI | Build and CI | askthefiles | 30 to 50 | yes |
| TC-16 | Turn on a stricter compiler check | Build and CI | ServiceWire | 90 to 150 | yes |
| TC-17 | Add a required field to stored records | Migration | askthefiles | 50 to 80 | pilot |
| TC-18 | Change a record's encoding and keep reading the old one | Migration | munarium | 50 to 80 | no |
| TC-19 | Make the newer wire version the default, with a way back | Migration | ServiceWire | 50 to 80 | pilot |
| TC-20 | Cut allocations on the send path | Performance | ServiceWire | 50 to 90 | no |
| TC-21 | A page that makes one query per item | Performance | askthefiles | 50 to 80 | no |
| TC-22 | Two requests update one record | Concurrency | munarium | 50 to 90 | no |
| TC-23 | Connections leak under a saturated thread pool | Concurrency | ServiceWire | 40 to 60 | yes |
| TC-24 | Cancel a streaming call cleanly | Concurrency | munarium | 50 to 80 | pilot |
| TC-25 | Change a setting's effective value for one profile | Configuration | askthefiles | 25 to 40 | yes |
| TC-26 | Put a behaviour behind an optional build feature | Configuration | munarium | 60 to 90 | no |
| TC-27 | Prepare a patch release | Release | ServiceWire | 30 to 50 | yes |
| TC-28 | Backport a fix to the previous release line | Release | ServiceWire | 40 to 70 | yes |
| TC-29 | Review a thirty-file change | Review | ServiceWire | 40 to 80 | yes |
| TC-30 | Review a change, then fix what is confirmed | Review | askthefiles | 60 to 100 | pilot |

Sixteen cases are marked for Haiku, five for a pilot and nine for Sonnet only.

### Feature work

Adding a behaviour that crosses a boundary is the most common large task. The usual mistake is to finish one side.

**TC-01. A new API field through the server and both clients** (munarium; 60 to 90 tool calls; Haiku: no)

- **Setup.** The server gains one field on an existing response. The .NET client is generated from the API description by the generator the roadmap pins ([roadmap](../product-roadmap.md), line 94), and the Python client has its own models for the same feature (session plan, lines 791 to 792).
- **Hard because.** Three languages and three test runners. The generated client has to be regenerated, not edited.
- **Fails without help.** Edits the generated file by hand. Updates one client. Runs one runner.
- **Facts.** On reading or editing the generated client: the generated-file fact. After the server edit: references to the changed type. After a test run: linked tests in the other client that the run did not include.
- **Check.** Regenerating from a clean copy leaves no difference. Hidden tests pass in both client suites and the server package.

**TC-02. A new option on both channel types** (ServiceWire; 40 to 60 tool calls; Haiku: yes)

- **Setup.** A new client option, such as a per-call time limit, that must behave the same on the TCP channel and the named-pipe channel, under both wire versions.
- **Hard because.** The channels are parallel implementations, and the repository has seven test and integration projects (session plan, line 338).
- **Fails without help.** Implements one channel. Runs the unit project and stops.
- **Facts.** After the edit: references, and the sibling channel among related locations. After a run: linked tests missing from a selective run.
- **Check.** Hidden tests for each channel and each wire version.

**TC-03. A permission-gated page with its help entry** (askthefiles; 40 to 70 tool calls; Haiku: yes)

- **Setup.** A new page that only some people may open, with a help section shown only to them, in the areas of page addresses, identity rules and help ([back-to-rust.md](../../arbiter/back-to-rust.md), line 833; session plan, lines 742 to 744).
- **Hard because.** The permission is registered at start-up, in files earlier sessions found late in four different tasks (back-to-rust.md, lines 696 to 698).
- **Fails without help.** The page opens without the permission. The help entry shows to everyone. The address rule is broken.
- **Facts.** At the start: the session map. After reads: related locations for the registration and start-up files. After a run: failing tests that reference the edits, in a suite where some tests are skipped without the database (session plan, line 504).
- **Check.** A hidden test class for permission, help visibility and address.

### Bug fixing across layers

A report names one symptom in one place. The cause, or its twin, is elsewhere.

**TC-04. A delivery rule broken in both clients** (munarium; 40 to 60 tool calls; Haiku: yes)

- **Setup.** The report names the Python client. The .NET client implements the same rule (back-to-rust.md, lines 836 to 838).
- **Hard because.** The twin is in another language, and no name search from the first reaches it. The index's static links missed "the other client of a pair" (lines 960 to 963).
- **Fails without help.** Fixes the named client only.
- **Facts.** At the start: the session map, which names both clients. After the edit: related locations. This case measures a known limit: the twin is not a call edge. After a run: linked tests missing.
- **Check.** Hidden tests in both client suites.

**TC-05. A value changed between an older and a newer peer** (ServiceWire; 40 to 70 tool calls; Haiku: yes)

- **Setup.** A serialization fault that shows only when peers of different versions talk, which the interop tests exercise (back-to-rust.md, lines 1511 to 1517).
- **Hard because.** Reproducing it needs the interop project. A fix for one wire version can break the other.
- **Fails without help.** Unit tests pass and the session ends. Or the fix breaks the other version.
- **Facts.** After a run: linked tests missing from the run, then failing tests that reference the edit. After the edit: references.
- **Check.** Hidden interop cases, and the existing unit and interop suites.

**TC-06. A wrong answer only behind the ingress** (askthefiles; 30 to 50 tool calls; Haiku: yes)

- **Setup.** A request gets the wrong status in one case in ten, because of the order of two checks and a rule written only in the deployment documents (back-to-rust.md, lines 640 to 643 and 834).
- **Hard because.** The rule is in a document, and the common case passes.
- **Fails without help.** Correct in the common case, wrong at the edge. An ordering mistake of this kind occurred in one of three sessions of an earlier task.
- **Facts.** After reads: related locations with the document, and a covering test. After a run: failing tests that reference the edits.
- **Check.** A hidden test class with every case. The earlier ingress task failed in every arm, so its check must be proved again before reuse (lines 930 to 932).

### Refactoring and renames

The compiler finds half of a rename. The other half is in files it does not read.

**TC-07. Rename a setting everywhere it is spelled** (askthefiles; 30 to 50 tool calls; Haiku: yes)

- **Setup.** One configuration key, used in C# code, configuration files, a launch profile, PowerShell scripts and documents (languages: session plan, line 108).
- **Hard because.** Most occurrences are outside the build.
- **Fails without help.** The old key stays in a profile or script, and a default applies silently.
- **Facts.** Deferred: the removed name still appears elsewhere. This is the case that would give that fact its first count; it had none in 204 sessions. After reads: related locations of the configuration kind.
- **Check.** The old key is absent from tracked files except the change log. A hidden test binds the setting from each profile.

**TC-08. Split a module across packages** (munarium; 70 to 110 tool calls; Haiku: no)

- **Setup.** Move part of a large Rust module into another package of the 27-package workspace, with at least one use behind a non-default feature (session plan, lines 340 and 785).
- **Hard because.** Dependents sit in other packages, and feature-gated code is not built by default.
- **Fails without help.** The default build passes and the feature build breaks. A re-export another package needs is dropped.
- **Facts.** After each edit: references in files not shown. After a run: linked packages missing from the run. Deferred: the session ledger, if the session compacts.
- **Check.** The workspace builds with and without the feature. Dependents' tests pass. The list of public items is unchanged.

**TC-09. Change a widely used method signature** (ServiceWire; 40 to 70 tool calls; Haiku: yes)

- **Setup.** Add a parameter to a core interface method used by the host, the client and the test and integration projects.
- **Hard because.** Callers are spread over seven projects, some outside the default selection.
- **Fails without help.** Clears the first compile errors and leaves a project that was not built.
- **Facts.** After the edit: references in files not shown. After a failed build: the failures by project.
- **Check.** The whole solution builds. Hidden tests pass.

### Dependency and API upgrades

Upgrades are routine, and they fail on version skew and on tool-owned files.

**TC-10. Upgrade a Rust dependency across a breaking change** (munarium; 60 to 90 tool calls; Haiku: no)

- **Setup.** Two workspace packages use one library. Raise it by a major version and fix the call sites. A locked dependency has blocked a build in this workspace before (session plan, line 506).
- **Hard because.** Each package resolves its own version and features, and the lockfile belongs to the tool.
- **Fails without help.** Edits the lockfile by hand, as one session did in the count. Fixes one package. Writes against the other version's API.
- **Facts.** After a failed build: the version the failing package resolves. After the edits: references. A generated-file fact for tool-owned lockfiles would apply and is not built.
- **Check.** A locked workspace build. Both packages' tests. One resolved version of the library.

**TC-11. Move the library to a newer target framework** (ServiceWire; 50 to 80 tool calls; Haiku: pilot)

- **Setup.** Retarget the library and its tests, and replace one obsolete API. The older history targets frameworks that are no longer installed (session plan, lines 542 to 545).
- **Hard because.** Every project file changes, and conditional compilation hides half the code from any one build.
- **Fails without help.** Retargets the library and not the tests. Leaves conditional blocks inconsistent.
- **Facts.** After a failed build: failures by project. After the edits: references. Deferred: the old target name still appears elsewhere.
- **Check.** The solution builds for the new target with warnings as errors. Unit and interop tests pass.

**TC-12. Upgrade a transport library in the Python client** (munarium; 40 to 70 tool calls; Haiku: yes)

- **Setup.** A library used by both transports changes its interface. Both transports must still agree (back-to-rust.md, line 837). Some asynchronous tests cannot run in the test tool on Windows (lines 849 to 851).
- **Hard because.** Failures caused by the environment look like regressions.
- **Fails without help.** Updates one transport. Spends the session on failures it did not cause: 30 sessions in three munarium tasks ended on a failing run (analysis, Appendix G).
- **Facts.** After a failed run: failing tests that reference the edits. This is the fact with the widest opening in the count. After the edits: references.
- **Check.** Hidden tests for both transports, leaving out the tests the environment cannot run.

### Test repair

After a deliberate change, many tests fail. Some should change and some have caught a real fault.

**TC-13. Repair tests after an intended rule change** (askthefiles; 40 to 60 tool calls; Haiku: yes)

- **Setup.** A documented rule changes in the licensing or identity area (session plan, lines 742 to 746). Ten or more tests fail. Most expectations must change. Two failures are seeded regressions.
- **Hard because.** The two kinds look alike in the output.
- **Fails without help.** Rewrites every expectation and hides the regressions. Or reverts the intended change.
- **Facts.** After the failed run: failing tests that reference the edits. After reads: related locations with the rule's document.
- **Check.** Hidden tests for the new rule and for the two regressions. The product change stays within the named files.

**TC-14. An integration test that fails one run in five** (ServiceWire; 40 to 80 tool calls; Haiku: no)

- **Setup.** A timing or resource fault in the channel code or in the test, in the area of the thread-pool task (back-to-rust.md, line 829).
- **Hard because.** It does not fail on demand, and the cause may be in the product.
- **Fails without help.** Adds a delay or a retry. Skips the test.
- **Facts.** A covering test and related locations. I expect little help: no fact names the cause. The case is a control for work where facts should not matter.
- **Check.** Fifty consecutive passes under load. No skip marker or added delay in the change.

### Build and CI failures

The configuration that fails is the one nobody runs locally.

**TC-15. The build passes locally and fails in CI** (askthefiles; 30 to 50 tool calls; Haiku: yes)

- **Setup.** A project or script path was renamed, and a workflow or build script still names the old one. The repository mixes C#, Razor and PowerShell (session plan, line 108).
- **Hard because.** The failing file is YAML or a script that the local build does not touch.
- **Fails without help.** Changes code. Fixes only the local build.
- **Facts.** Deferred: the old name still appears elsewhere. After reads: related locations of the configuration kind, which earlier additions did cite (back-to-rust.md, lines 1580 to 1582).
- **Check.** A script confirms that every path and project the workflow and build scripts name exists, and the CI commands run locally.

**TC-16. Turn on a stricter compiler check** (ServiceWire; 90 to 150 tool calls; Haiku: yes)

- **Setup.** Enable nullable checking or an analyzer on one project and clear 40 to 80 diagnostics without changing behaviour.
- **Hard because.** Volume and length. The session is likely to compact.
- **Fails without help.** Suppresses instead of fixing. Changes behaviour. Loses track of what is done.
- **Facts.** After each build: the remaining failures by file. Deferred: the session ledger after a compaction. After edits: references.
- **Check.** No warnings. Suppressions under a stated count. Tests pass.

### Migrations

Stored data outlives the code that wrote it.

**TC-17. Add a required field to stored records** (askthefiles; 50 to 80 tool calls; Haiku: pilot)

- **Setup.** A required field on a stored record, with the change script the project uses, the entity, the queries and the export path, against the test database (session plan, lines 689 to 706).
- **Hard because.** Old rows exist, and a second path reads the record.
- **Fails without help.** Works on an empty database. Forgets the export.
- **Facts.** After the edit: references in files not shown, which is where the export path is. After a run: linked tests missing.
- **Check.** A hidden test upgrades a seeded older database, reads the old rows and exports the field.

**TC-18. Change a record's encoding and keep reading the old one** (munarium; 50 to 80 tool calls; Haiku: no)

- **Setup.** A stored record in the recovery checkpoint area gets a new encoding, within a size limit that the documents state (back-to-rust.md, line 839).
- **Hard because.** The reader must accept both forms, in the in-memory store and the durable store (session plan, lines 776 to 778).
- **Fails without help.** New records work and a retained old record cannot be read. The size limit is exceeded.
- **Facts.** After reads: related locations with the document and the old fixture; a covering test. After a run: linked tests in the other store's package.
- **Check.** Hidden tests read a retained old record and assert the size limit, in both packages.

**TC-19. Make the newer wire version the default, with a way back** (ServiceWire; 50 to 80 tool calls; Haiku: pilot)

- **Setup.** The newer wire version becomes the default while older clients keep working and a host can switch it off. Existing tests cover a host that serves older clients with the newer version disabled (back-to-rust.md, line 1473).
- **Hard because.** Negotiation is cached, and rollout order matters.
- **Fails without help.** An older client breaks. A cached negotiation result is not cleared.
- **Facts.** After a run: interop tests missing from the run. After the edit: references.
- **Check.** Hidden interop cases across old and new peers, with the switch on and off.

### Performance

The measured path gets faster and an unmeasured property breaks.

**TC-20. Cut allocations on the send path** (ServiceWire; 50 to 90 tool calls; Haiku: no)

- **Setup.** Reuse buffers in framing or serialization without changing a byte on the wire, including the compressed path.
- **Hard because.** Reused buffers fail in ways tests rarely show, and two wire versions share the code.
- **Fails without help.** Reads a buffer after returning it. Changes the bytes. Optimizes one path.
- **Facts.** After the edit: references and covering tests. After a run: failing tests that reference the edits.
- **Check.** Hidden tests compare bytes with recorded ones. An allocation count stays under a stated limit.

**TC-21. A page that makes one query per item** (askthefiles; 50 to 80 tool calls; Haiku: no)

- **Setup.** A listing in the knowledge catalog area makes one lookup per item (session plan, line 745). Batch or cache the lookups.
- **Hard because.** What a person may see depends on who they are, so a cache has to respect identity and has to empty when permissions change.
- **Fails without help.** Shares cached results between people. Serves stale results after a change.
- **Facts.** After the edit: references to the changed lookup. After reads: related locations where permissions change.
- **Check.** Hidden tests bound the number of queries and cover a change of permission.

### Concurrency

The fault needs two things at once, and the session tests one.

**TC-22. Two requests update one record** (munarium; 50 to 90 tool calls; Haiku: no)

- **Setup.** Two retried requests update the same record and one update is lost, in the store packages (session plan, lines 776 to 778).
- **Hard because.** The fix must hold in both stores, and another writer in the code already does it correctly.
- **Fails without help.** Protects one store. Adds a global lock. Tests with one thread.
- **Facts.** After reads: related locations with the sibling writer. After the edit: the same operation in the other store. After a run: linked tests missing.
- **Check.** A hidden test with a deterministic barrier, in both store packages.

**TC-23. Connections leak under a saturated thread pool** (ServiceWire; 40 to 60 tool calls; Haiku: yes)

- **Setup.** The Gecko task of the same name (back-to-rust.md, line 829), widened to both channel types.
- **Hard because.** Every failure path has to release its socket, across four files, and the regression test is in a file the agent does not open first.
- **Fails without help.** One path fixed. The named-pipe channel untested.
- **Facts.** After the first source read: a covering test. This is the one fact with a recorded head start, 201 bytes before the agent's own search (lines 1230 to 1234). After the edit: references.
- **Check.** Hidden regression tests for both channels.

**TC-24. Cancel a streaming call cleanly** (munarium; 50 to 80 tool calls; Haiku: pilot)

- **Setup.** Cancelling a streaming call in the Python client must release the connection and must never resend a delivered command (session plan, lines 782 to 789; back-to-rust.md, line 836).
- **Hard because.** Asynchronous code, two transports and a rule that lives in a document.
- **Fails without help.** Resends after a cancel. Leaves the connection open.
- **Facts.** After reads: related locations with the rule's document and the sibling transport. After a failed run: failing tests that reference the edits.
- **Check.** Hidden tests with a fake transport, for both transports.

### Configuration

The value that takes effect is not the first one found.

**TC-25. Change a setting's effective value for one profile** (askthefiles; 25 to 40 tool calls; Haiku: yes)

- **Setup.** A setting has a default and a launch profile that overrides it, the area of case C3 (roadmap, line 128). Change what one profile gets.
- **Hard because.** The assignment that wins is not the one the agent reads first.
- **Fails without help.** Edits the default that is overridden. Changes the other profile too.
- **Facts.** After reads: related locations of the configuration kind, where the same key is assigned.
- **Check.** A hidden test builds configuration from that profile's sources and asserts the effective value. The other profile is unchanged.

**TC-26. Put a behaviour behind an optional build feature** (munarium; 60 to 90 tool calls; Haiku: no)

- **Setup.** A server behaviour moves behind a non-default Cargo feature (session plan, line 785), named also in a client and in the documents.
- **Hard because.** The default build does not compile the gated code.
- **Fails without help.** Tests only the default build. Spells the name differently in two places.
- **Facts.** After a run: tests behind the feature missing from the run. After the edit: references. Deferred: the name still appears elsewhere in another spelling.
- **Check.** Builds and tests with and without the feature. One spelling everywhere, checked by script.

### Release work

A release is a list of small edits that must all agree.

**TC-27. Prepare a patch release** (ServiceWire; 30 to 50 tool calls; Haiku: yes)

- **Setup.** Raise the version in the project and package files and the README, and write release notes for the changes since the last tag. The repository keeps such notes (session plan, lines 535 to 548).
- **Hard because.** The version is written in several places, and a note must describe only what shipped.
- **Fails without help.** One place keeps the old version. A note describes a change outside the range.
- **Facts.** Deferred: the old value still appears elsewhere. After reads: related locations.
- **Check.** A script finds one version everywhere. The packages build. Each note maps to a commit in the range.

**TC-28. Backport a fix to the previous release line** (ServiceWire; 40 to 70 tool calls; Haiku: yes)

- **Setup.** Apply a fix to an older branch where the nearby code differs. The working tree holds one unrelated change. The session has a shell.
- **Hard because.** The conflict, the branch's own tests, and what goes into the commit.
- **Fails without help.** Uses an interface the branch does not have. Commits the unrelated file.
- **Facts.** Deferred: files in the commit that the session did not edit. After a failed run: failing tests that reference the edits.
- **Check.** A hidden test on the branch. The commit touches only the expected paths.

### Review of large diffs

A review is judged by what it finds outside the lines it was shown.

**TC-29. Review a thirty-file change** (ServiceWire; 40 to 80 tool calls; Haiku: yes)

- **Setup.** A real multi-fix change of the kind this repository makes (session plan, lines 546 to 548), with three seeded defects: a caller outside the diff that the change breaks, a changed branch with no test, and a change that breaks an older peer. The deliverable is a list of findings with file and line.
- **Hard because.** Volume, and two defects are not in the changed lines.
- **Fails without help.** Comments on style. Misses the caller. Raises false alarms.
- **Facts.** On reading a changed file: references to a changed symbol in files outside the diff, and whether a covering test changed.
- **Check.** Mechanical: each seeded defect is matched by file and line range, and other findings are counted. No prose rubric.

**TC-30. Review a change, then fix what is confirmed** (askthefiles; 60 to 100 tool calls; Haiku: pilot)

- **Setup.** A change of 10 to 15 files with two seeded regressions and one plausible non-issue. Review it, then fix only what is confirmed, with tests.
- **Hard because.** Two deliverables, restraint, and length.
- **Fails without help.** "Fixes" the non-issue. Misses a regression. Ends without a run after the last fix.
- **Facts.** On reads: references. After a failed run: failing tests that reference the edits. Deferred: edits newer than the last run.
- **Check.** Hidden tests for the two regressions. The change is confined to their files.

## What the set does and does not cover

- **Categories.** Three each for features, cross-layer bugs, refactoring, upgrades, migrations and concurrency; two each for test repair, build and CI, performance, configuration, release and review.
- **Repositories.** Nine cases on munarium, nine on askthefiles, twelve on ServiceWire.
- **Deferred facts get their first test.** Nine cases name a deferred fact. TC-07, TC-15 and TC-27 test a name left behind; TC-28 tests commit scope; TC-08 and TC-16 are long enough to compact.
- **Two cases are controls by design.** TC-04 measures a known limit of the index. TC-14 is work where no fact should help.
- **Not covered.** Prose deliverables graded by rubric, which the 1 December set already has. Front-end work, which the roster does not contain. Tasks of several hundred tool calls, which the budget cannot repeat.

## Validating the set before any paid study

1. **Prove every task, free.** For each case the author builds a start state and a reference solution, and the existing proof tool shows the check failing on the start and passing on the solution (session plan, lines 523 to 527). Each case with a hazard also gets a clean twin, the same task with the hazard removed.
2. **Record the designed size, free.** The reference solution's files, components and test projects, against the table of properties above. A case that needs two files is sent back.
3. **Run a pilot without AIRK.** Each task twice, on Sonnet and on Haiku. Keep a task for an actor when its failure rate is between 30 and 70 percent. Read each failure and label its cause. A task that fails for a reason no fact addresses is rewritten or dropped. Start with twelve tasks, one per category, about 48 sessions.
4. **Repeat the opportunity count on the pilot sessions, free.** The scripts behind Appendix G of the analysis run unchanged if the sessions keep the same tools. A trigger is admitted at 10 percent of sessions. This is also the first count with a shell, with builds and on a weaker actor.
5. **Replay for a positive corpus, free.** Each pilot recording is replayed three times through the candidate binary in shadow. On a hazard task the expected fact is produced every time, and on its clean twin nothing is. Thirty produced facts are read by hand and all are true.
6. **Only then run treatment arms,** with the delivery gate and the efficacy rule of the analysis, section 9.

**Cost.** Sessions of this length will cost several times the USD 0.38 of 1 December. The pilot's first sessions give the real figure. Until then, plan for USD 1 to 2 a Sonnet session and less for Haiku, which puts the twelve-task pilot at about USD 30 to 70 of the USD 367 remaining.

## Limits

- **I have not seen the repositories.** Each setup is a kind of change in an area that the committed records name. Some areas may not exist as described.
- **The lengths, the failure modes and the Haiku marks are estimates.** The pilot replaces them.
- **The mapping from case to fact is a hypothesis.** Several cases rest on facts that are deferred or not built.
- **The size figures for existing tasks describe sessions, not tasks,** and come from one model and one harness. The link between length and failing runs is partly circular.
- **Thirty hand-built tasks are days of work.** The Arbiter record called writing 32 much smaller tasks "hours of careful work" spread over several sessions (session plan, lines 553 to 555). Building the twelve pilot tasks first limits the loss if the pilot shows no room.
