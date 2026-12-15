# Testing AIRK as a user

Use this procedure before a release to find out whether a person can do real work with AIRK. Two AI reviewers first read the code and the test plans. One of them then uses the installed product through its real windows, and the other checks what happened. Problems become numbered issues, a separate pair fixes them, and the fixes are tested the same way.

The steps a tester performs are in the [scenario catalog](user-scenarios.md). Each release keeps its own run record, with its dates, builds, decisions and results. The first is the [1.9.1 run](../../roadmap/1.9.1/user-test-run.md).

This testing does not replace the [installed suite](integrated-suite.md). That suite checks exact data and native behavior with scripts. This one checks whether each screen makes sense, answers a person's action and leads to a finished task.

## Who does what

| Role | Model in the 1.9.1 run | Does | Must not |
| --- | --- | --- | --- |
| Coordinator | Claude Opus 5.5 | Releases each stage, protects the test machine, decides disputed results, lands fixes, reports to the owner | Mark a scenario as passed |
| Driver | GPT Astra, through Codex | Reviews code and plans. Operates every screen with mouse and keyboard. Records what it saw. | Edit product code, or use scripts, APIs or test hooks to get past a screen |
| Checker | Claude Fable | Reviews code and plans. Checks each result by another route, such as the command line, a saved file or the agent's own log. Sets the verdict. | Operate the screen for the driver, or edit product code |
| Fix pair | GPT Sol and Claude Opus, in fresh seats | Reproduces and fixes issues together, with tests | Close its own issues |
| Agents under test | Claude Code, Codex and GitHub Copilot CLIs | Do the work that the scenarios ask for, started from AIRK or connected to it | Receive hints about expected answers |

The driver and the agents under test are separate processes. Codex is both a tool the driver runs in and an agent under test, so the driver never answers for the Codex turn.

## Stage 1: Review the code and the test plans

Start when every planned screen has landed and the coordinator has frozen a commit.

1. The driver and the checker each read the combined change since the last release, without seeing the other's notes. Each covers the product code, its contracts, its tests and the bundled Help.
2. Each also reviews the test plans: the installed suite, the manual checklist and the scenario catalog. The questions are: what could be broken while every planned test passes, and which tests check only what is drawn?
3. They compare notes with the `peer-review` skill. Each confirmed problem becomes an issue. A disagreement they cannot settle in three rounds goes to the coordinator with both views.
4. The fix pair corrects confirmed release problems before the candidate is built.

Result: a list of reviewed files and areas, the issues found, and the changes needed in the test plans.

## Stage 2: Survey the product and finish the scenarios

The catalog is written before the screens are final, so it must be compared with the real product.

1. **List every surface.** Walk the source and the running test build. List each page, panel, dialog, menu, command, key, message and setting in the browser Workbench, browser Management, VS Code, the terminal, the command line, the agent tools and the installers. Use the build's own command lists as an index, but also look for controls that are missing from them.
2. **List the states of each one.** Normal, empty, loading, slow, failed, refused, out of date and recovered.
3. **Map each row to a scenario.** The survey table has one row per control or state, with these columns: surface, control, state, and scenario ID or the reason no scenario covers it. An empty cell means the survey is unfinished.
4. **Write the missing scenarios** in the catalog's format. Take the expected result from the approved design, the remedy documents, the Help text or the source being searched. Never copy it from what the build happens to show.
5. **Check the questions about the test project again.** Confirm each expected answer in the catalog against the test project's current revision.
6. **Try one scenario on each surface.** This proves that the driver can see, click, type and capture there. If it cannot, record the surface as blocked and name who can test it. A script does not count as a person using the screen.
7. **Freeze.** The checker reviews the survey and catalog. The coordinator commits them before the first scored run. Later corrections are separate commits that name the reason.

Result: a committed survey table and a frozen catalog.

## Stage 3: Use the product

### Prepare

- Install the signed candidate with its normal installer. Record its version, SHA-256 and source commit. Install the matching VS Code extension in a separate test profile.
- Use a separate browser profile. Never use the owner's browser or VS Code profile.
- Record the versions and sign-in state of the three agent CLIs. Never record account names or tokens.
- Confirm the remaining paid-test budget and the limit on agent turns with the owner.
- Arrange a time when nobody needs the machine. The desktop control tool uses the real mouse and keyboard and cannot work in the background.
- Take the test project's [starting record](#protect-the-test-project).

### Run each scenario

1. Start from the state the scenario names. Do not prepare anything that a user would not have.
2. Act as a person would: find the control by looking, click it, and type at about 100 ms between keys. Wait for the visible result before the next action. A slow reply is normal. If the screen gives no sign of work within about one second, record that.
3. Take a full-window picture before the main action and after the result. Write down the exact message shown.
4. Write what you expected, what happened, and anything confusing, even when the scenario passes.
5. The checker confirms the result by the second route named in the scenario, then sets the verdict.
6. Put things back as the scenario says.

When something unexpected happens, capture it first. Try the same steps once more to learn whether it repeats, and log an issue either way. Do not retry until it passes. Continue with the next independent scenario.

| Verdict | Meaning |
| --- | --- |
| Pass | Every expected result was seen, and the second route agrees |
| Fail | A required result was missing, wrong or misleading |
| Pass with a note | The task worked, but a person could be confused. The note has an issue number. |
| Blocked | The scenario could not run. The record names the cause. |
| Not run | Nobody tried it. This is never reported as a pass. |

Judge an agent's work by the facts in its answer, the files it changed and what AIRK recorded. Do not expect the same words twice. A wrong answer by the agent is an AIRK issue only if AIRK gave it wrong, missing or misleading evidence.

### Protect the test project

Real questions and edits run in a disposable copy of the pinned public munarium commit. Create it from the tracked public files in a separate checkout and point every AIRK index, editor workspace and agent working folder at that copy. Leave the owner's repositories, other source folders and private ignored files outside the fixture. Use separate disposable indexes for any scenario that removes a project member.

**Before the run,** record the fixture's commit, references, stash list, configuration hash and working-tree status. Copy the fixture files named in edit scenarios to private storage. Use Git commands with `--no-optional-locks` for read-only status checks. Verify that indexes and records were created for the fixture paths.

**During the run:**
- Agents may edit only the files the scenario names. Each edit request says not to commit.
- No commit, push, stash, reset, branch change or configuration change, by a tester or an agent.
- **Full access** runs in its own disposable fixture copy outside the normal test workspace.
- Leave the owner's real repositories and any private ignored files outside search, indexing, evidence and captures.

**After each edit scenario,** compare the changed files with the list AIRK shows, then restore the saved copies and remove only files that the scenario created. Compare the whole state with the starting record.

**If anything else changed,** stop all agent scenarios. Do not repair history with Git commands. Keep the evidence and tell the owner at once.

`scripts/user-scenarios/` will hold the small tool that takes and compares this record. The fix pair writes and tests it during stage 2, against a disposable repository that includes a commit, a stash and a changed ignored file as known bad cases. No edit scenario runs before it works.

### Protect the owner's settings

Use private settings for rehearsal and refusal controls. When the 1.9.1 run explicitly uses the owner's signed-in agent settings, keep verified private copies of the exact files first. Review the connection and recording changes separately, cancel once and compare the bytes, then perform the approved change. Check each **Copy recovery path** against the retained bytes. Compare after removal, preserving unrelated settings and hooks. If a change is unconfirmed, inspect the files and the connection list before attempting another change. Restore from the saved copies if the comparison fails, and log an issue.

### Keep evidence

Pictures, recordings, agent output and starting records stay in `artifacts/user-scenarios/<run>/`, which Git ignores. Committed records hold only scenario IDs, verdicts, short descriptions and issue numbers. Remove local paths, account names and source text that is not already public.

## Stage 4: Log issues and fix them

Each unexpected result gets one entry in the run's issue log.

| Field | Content |
| --- | --- |
| ID | `UT-001`, `UT-002` and so on |
| Found by | Scenario, surface, build and platform |
| Steps | The shortest steps that show it, starting from a stated state |
| Expected, with source | What should happen, and which design, Help page or file says so |
| Actual | What happened, the exact message, and the evidence name |
| Repeats | Always, sometimes with counts, or seen once |
| Severity | See below |
| Type | Product, Help text, installer, test plan, agent CLI or test environment |
| Status | Open, Fixing, Ready to test, Closed, Deferred or Not a problem |
| Fix and retest | Commit, guard test, build retested and checker's verdict |

| Severity | Meaning | Effect on release |
| --- | --- | --- |
| Blocker | Data is lost or exposed, an action happens without consent, or a main task cannot be finished | Must be fixed |
| Major | A feature fails or misleads, and a user is unlikely to find the way around it | Must be fixed, unless the owner defers it |
| Minor | The task works, with extra effort or confusion | Fix it, or defer it with a reason and the owner's approval |
| Cosmetic | Appearance only | Fix it, or defer it with the owner's approval |

The fix pair works with the `peer-implementation` skill:

1. Reproduce the issue on a private test build. If it does not reproduce, return it with what was tried.
2. Find the cause. Look for the same fault in the other surfaces and fix the whole class.
3. Add a test that fails without the fix. Run the affected suites.
4. Hand the fix to the checker for review. The coordinator lands it and marks the issue **Ready to test**.

Collect fixes and make one new candidate for a group of them. Build sooner only when a blocker stops other scenarios. Issues of type agent CLI or test environment are recorded with their cause and do not need a product change.

## Stage 5: Retest and finish

On the new candidate the driver repeats every failed scenario, every scenario that touches a changed surface, and the [main path](user-scenarios.md#main-path). The checker closes each issue.

The run is finished when:

- every survey row has a verdict, or a reason that the owner has seen;
- no blocker or major issue is open, except a major issue that the owner has deferred;
- every minor and cosmetic issue is fixed or deferred with the owner's approval;
- the final candidate has passed the main path on every surface with all three agents;
- the test project and the agents' settings match their starting records;
- the run record lists the builds, agent versions, counts, deferred issues, and everything that was blocked or not run.

If the product changes after that, repeat stage 5 for the changed surfaces.

## Repeat this for another release

1. Copy the [1.9.1 run record](../../roadmap/1.9.1/user-test-run.md) to the new release's folder and clear its results.
2. Update the models, builds, agent versions and owner decisions.
3. Run stage 1 on the change since the last release.
4. Run stage 2. Compare the survey with the previous one, so that new and removed controls stand out.
5. Keep scenario IDs. Give a new scenario a new ID, and mark a removed one as retired with its reason.

Another test project can replace munarium. It needs both code and documents, questions whose answers are verified by hand, and a small safe edit with a fast test.
