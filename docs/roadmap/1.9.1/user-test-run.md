# User testing for AIRK 1.9.1

This is the plan and record for the first run of the [user testing procedure](../../development/testing/user-scenario-testing.md), with the [scenario catalog](../../development/testing/user-scenarios.md). The owner asked for it on 13 December 2026 ([decision 129](../../campaigns/workbench-v2/decisions.md)).

**Status, 13 December 2026:** planned. Nothing has run. It starts when all ten screens have landed.

## Assignments

| Role | Seat |
| --- | --- |
| Coordinator | Claude Opus 5.5 |
| Driver, and reviewer 1 | Codex on `gpt-6.3-astra`, in a fresh seat. If it is not available, `gpt-6.2-astra`, recorded here. |
| Checker, and reviewer 2 | Claude Code on `claude-fable-5-2`, in a fresh seat |
| Fix pair | Codex on `gpt-6.2-sol` with Claude Code on `claude-opus-5-5`, in fresh seats and their own worktree |
| Agents under test | Claude Code, Codex and GitHub Copilot CLIs, at the versions installed when the candidate is frozen |

The driver and the checker wrote none of the 1.9.1 code, so they review it without defending their own work. The fix pair's models did write parts of it, so its fixes always go to the checker for review. Lane B writes the project protection tool early, on 14 December 2026, because it was free. The coordinator reviews it before its first real record.

## Order of work

| Step | Work | Needs | Result |
| --- | --- | --- | --- |
| 1 | Code and test plan review | All planned work landed, one frozen commit | Reviewed areas, issues, changes to the test plans |
| 2 | Fix confirmed release problems | Step 1 | Landed fixes with tests |
| 3 | Survey, missing scenarios, project protection tool, one trial per surface | Step 2, a private test build | Frozen catalog and survey table |
| 4 | Build and sign the candidate | Step 3, a version number from the owner | Installer, portable ZIP and VS Code extension |
| 5 | Run the scenarios on Windows | Step 4, the owner's answers below | Verdicts and issues |
| 6 | Fix issues in groups and retest on a new candidate | Step 5 | Closed issues |
| 7 | Main path on Linux and macOS | Step 6 | Verdicts, or a named gap |
| 8 | Final main path with all three agents | The final candidate | Run finished |

Steps 5 to 8 use the same final candidate as the [release gates](impl-plan.md#candidate-gates-before-the-release-pr). Run the long Linux and macOS source checks after step 6, so that fixes do not force them to run twice. This run is an added gate. It replaces none of the others.

Within step 5, run the scenarios in this order, so that early results help later ones: main path; agents one at a time; search, context and records; work by role; all three agents together; Management; VS Code, terminal and command line; appearance and trouble; installer scenarios last, because they remove AIRK.

## Limits for agent turns

The catalog needs about 85 agent turns before retests: 48 for A-01 to A-13, 7 for the three-agent scenarios, 6 for the role tasks, 12 for the first and final main path, and about 12 for the other scenarios that send. The survey replaces this estimate with an exact count.

- Use the owner's signed-in subscriptions. Use the smallest model that can do the task: Haiku 5.5 for Claude Code, and the lowest suitable model that Codex and Copilot offer. The survey records the exact names.
- Use a larger model only to learn whether a failure came from the small model.
- Spend at most $200 on paid model calls for this testing, retests included. Record the cost as the run goes, and stop paid calls before the limit. 120 turns is the planning figure: at that point, report the cost to the owner and continue.
- Subscription use does not count toward the $200. Anything billed beyond a subscription does.

## Questions for the owner

The owner answered all five on 13 December 2026.

| # | Question | Recommendation | Blocks | Answer |
| --- | --- | --- | --- | --- |
| 1 | How much of the $200 paid-test budget is left, and is the 120-turn limit right? | Allow 120 turns, then ask | Step 5 | $200 at most. No separate limit on turns. |
| 2 | When may the driver use this PC's screen, mouse and keyboard? Nobody else can use the PC meanwhile. | Two sessions of several hours, agreed when the candidate is ready | Steps 3 and 5 | Any time. The PC is not in use for anything else now. |
| 3 | May the connection scenarios change the real Claude Code, Codex and Copilot settings on this PC for a short time? Exact copies are taken first and compared afterwards. | Yes. A private copy of the settings would not show what a user gets. | A-11 to A-13 | Yes. Change them back afterwards. |
| 4 | May the candidate replace the AIRK installed on this PC, as it did for 1.9? | Yes. The removal scenario I-03 uses a separate disposable installation. | Step 5 | Yes. |
| 5 | Who uses the screens on the Mac? It is reached only by remote shell today. | The agent does the terminal and command line. The owner does one short browser pass. | Step 7 | Yes, but brief. Do not stop the run for it. |

## Record

Fill this in during the run.

| Item | Value |
| --- | --- |
| Reviewed commit | |
| Candidate version, source commit and SHA-256 values | |
| Agent CLI versions and models | |
| Test project commit and starting record | |
| Survey rows, covered and not covered | |
| Agent turns used | |
| First run: pass, fail, note, blocked, not run | |
| Final run: pass, fail, note, blocked, not run | |
| Project and settings match their starting records | |

### Survey

Stage 2 adds `user-test-survey.md` in this folder, with one row per control or state.

### Results

| Scenario | Surface | Agent | Build | Verdict | Issue | Evidence name |
| --- | --- | --- | --- | --- | --- | --- |

### Issues

The fields, severities and closing rule are in the [procedure](../../development/testing/user-scenario-testing.md#stage-4-log-issues-and-fix-them). Keep the full entries here, newest last.

| ID | Severity | Type | Summary | Status | Fix | Retest |
| --- | --- | --- | --- | --- | --- | --- |
