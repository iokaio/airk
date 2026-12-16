# User testing for AIRK 1.9.1

This is the plan and record for the first run of the [user testing procedure](../../development/testing/user-scenario-testing.md), with the [scenario catalog](../../development/testing/user-scenarios.md). The owner asked for it on 13 December 2026 ([decision 129](../../campaigns/workbench-v2/decisions.md)).

**Status, 15 December 2026:** steps 1 and 2 are done. Both reviewers read `v1.9.0..1d8e65f95`, and the confirmed release problems are fixed at `77f837d17` ([ledger](../../campaigns/workbench-v2/ledger.md)). The private 1.9.2 packages passed their installation, upgrade and removal rehearsals on Windows and Ubuntu, and a clean 1.9.2 runs on both. The [stage 2 survey](user-test-survey.md) is ready for checker review. The trials were unscored. See UT-006 to UT-010 for preparation and input gaps.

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
| 4 | Build and sign the candidate | Step 3, the next patch number ([decision 151](../../campaigns/workbench-v2/decisions.md)) | Installer, portable ZIP and VS Code extension |
| 5 | Run the scenarios on Windows | Step 4, the owner's answers below | Verdicts and issues |
| 6 | Fix issues in groups and retest on a new candidate | Step 5 | Closed issues |
| 7 | Main path on Linux and macOS | Step 6 | Verdicts, or a named gap |
| 8 | Final main path with all three agents | The final candidate | Run finished |

Steps 5 to 8 use the same final candidate as the [release gates](impl-plan.md#candidate-gates-before-the-release-pr). Run the long Linux and macOS source checks after step 6, so that fixes do not force them to run twice. This run is an added gate. It replaces none of the others.

Within step 5, run the scenarios in this order, so that early results help later ones: main path; agents one at a time; search, context and records; work by role; all three agents together; Management; VS Code, terminal and command line; appearance and trouble; installer scenarios last, because they remove AIRK.

## Limits for agent turns

The catalog would need about 85 agent turns. This run uses about 35 ([decision 143](../../campaigns/workbench-v2/decisions.md), 14 December 2026). Where this table differs from the catalog, follow the table. The agents change surfaces between scenarios, as [Agents and surfaces](#agents-and-surfaces) shows.

| Scenarios | Agents | Turns |
| --- | --- | --- |
| A-01, done together with M-07 of the first main path | Each of the three | 3 |
| A-04, A-05 and A-07: approve an edit, refuse an edit, Stop | Each of the three | 9 |
| A-11: connect, then ask F1 outside AIRK | Each of the three | 3 |
| A-02 (1), A-03 (1), A-06 (1 for the edit and test), A-08 (2), A-10 (1), A-12 (1), and 2 spare turns within this group. | One agent per scenario, spread over the three; both A-08 trials use terminal Copilot | 9 |
| A-20 and A-21. A-22 is checked during the Codex edit of A-21. | All three | 6 |
| W-01 and W-04. The first A-04 turn also serves as W-02, and the F4 step of A-21 as W-03. | One agent each | 2 |
| Final main path | Each of the three | 3 |
| Total planned | All nine agent and surface combinations | 35 |

A-09 and A-13 are checked for all three agents without a turn. Scenarios that need no agent turn stay as the catalog has them. If a scenario fails with one agent, repeat it with the other two before deciding whose fault it is. The survey confirms the count. Retests come on top.

| Related scenarios | Reuse and evidence |
| --- | --- |
| M-07 and A-01 | Ask F1 and F2 explicitly in the shared turn. Grade each answer and citation separately. |
| M-08, T-01 to T-04 and R-09 | Reuse scheduled live turns and their recordings. Terminal paste, index-setup return, review forms and saved scope checks need no new paid turn. Execute the Windows paste leg in both console hosts. |
| V-04 and A-20 | Use the A-20 VS Code turn for the running-turn reload. Check an outstanding read separately. Keep the live Windows upgrade rehearsal in the disposable lane alongside I-01 and installed case 12.6. |
| S-09, S-11, S-12 and V-02 | Use two disposable indexes and known source text. Installed 6.13 covers a removed browser folder; 13.19 covers two projects before Send. Check interrupted refresh and the VS Code scope-change leg separately. |
| G-09 and U-06 | Installed 6.14 checks two signed-in tabs with no turn. Use a stand-in for pending questions, live output and network isolation when those checks would require another paid turn. |
| A-11 and A-13 | Reduced A-11 asks F1 only. Use the saved copies for the owner's explicitly approved settings and disposable settings for refusal controls. Installed 13.20 covers Cancel and confirmed Codex edits in the private home. |
| R-02, R-03, R-10 and the prepared checks in T-01 | Astra runs the attachment-size limit, interrupted evidence read, witnessed-case mismatch checks, and terminal Add and trim against separate disposable projects. These checks need no agent turn. |
| R-05 and G-12 | Reuse installed 6.11 and the operator handoff in 13.12. Keep the delayed Windows Save dialog and following Help to five actual controls. |
| I-04, I-07 to I-10 | Reuse qualifying Linux/macOS rehearsal receipts with the same inputs. Run missing interrupted, login-startup and ignored-option legs separately. These legs need no agent. |

### Agents and surfaces

With fewer turns, a fault in one combination of agent and surface could be missed, for example Copilot in VS Code. This rotation uses each of the nine combinations at least twice and needs no extra turns. A-01, A-20 and the final main path all ask a first question, so each combination also gets one of those.

| Scenario | Browser | VS Code | Terminal |
| --- | --- | --- | --- |
| A-01 with M-07 | Claude Code | Codex | Copilot |
| A-04, approve an edit | Copilot | Claude Code | Codex |
| A-05, refuse an edit | Codex | Copilot | Claude Code |
| A-07, Stop | Claude Code | Codex | Copilot |
| A-20, all three at once | Codex | Copilot | Claude Code |
| Final main path | Copilot | Claude Code | Codex |

Run A-01, A-04 and A-05 before the other agent scenarios, so that all nine combinations have been tried early in step 5.

- **Before the candidate.** Page tests with a stand-in agent cover an answer, an approved edit, a refused edit and Stop for each of the nine combinations. They use no agent turns. They show that AIRK handles each agent on each surface, and they do not prove that the real agent behaves the same way.
- **When a combination fails.** Repeat the scenario with the same agent on the other two surfaces and with the other two agents on the same surface. That shows whether the agent, the surface or only the combination is at fault. The fix needs a page test for that combination.
- **When something changes.** A later change to the shared agent code, or a new version of an agent CLI, needs one new turn for each combination that it touches. A change to one surface needs one turn for each agent there.
- **Before the run can finish.** The table below needs a pass in all nine cells on the final candidate, or on an earlier one if no later change touched that combination. An empty or failed cell goes to the owner before release.

| Agent | Browser | VS Code | Terminal |
| --- | --- | --- | --- |
| Claude Code | | | |
| Codex | | | |
| Copilot | | | |

Each cell names the scenario, the candidate and the verdict.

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
| Reviewed commit | `6e21450ff`. Later commits before the review change only records and tests. |
| Candidate version, source commit and SHA-256 values | |
| Agent CLI versions and models | [Survey snapshot and unverified Copilot login](user-test-survey.md#agents-and-turn-budget). Recheck at candidate freeze. |
| Test project commit and starting record | |
| Survey rows, covered and not covered | 1,001 total, 975 mapped, 26 with reasons. No verdicts. |
| Agent turns used | |
| First run: pass, fail, note, blocked, not run | |
| Final run: pass, fail, note, blocked, not run | |
| Project and settings match their starting records | |

### Survey

See the [inventory and trial evidence](user-test-survey.md). Verify the trusted editor, console input and protection paths before scoring. The project fact check is separate from the scored starting record.

### Results

| Scenario | Surface | Agent | Build | Verdict | Issue | Evidence name |
| --- | --- | --- | --- | --- | --- | --- |

### Issues

The fields, severities and closing rule are in the [procedure](../../development/testing/user-scenario-testing.md#stage-4-log-issues-and-fix-them). Keep the full entries here, newest last.

| ID | Severity | Type | Summary | Status | Fix | Retest |
| --- | --- | --- | --- | --- | --- | --- |
| UT-001 | Minor | Product | The preview of an index retirement says that no index files change, and then 16 are deleted. Source files are safe. [Decision 152](../../campaigns/workbench-v2/decisions.md). | Ready to test | `415b49d13` | |
| UT-002 | Minor | Product | In the terminal, `/records` lists evidence beside review notes. `/review reopen` on an evidence row answers only `workbench_records_request_failed`. | Ready to test | `e59e167bd` | |
| UT-003 | Minor | Installer | The first Windows uninstall question speaks of removing AIRK "and all of its components" before it says that indexes can be kept. | Ready to test | `e99770a5f` | |
| UT-004 | Minor | Installer | When AIRK refuses **Remove everything**, the message shows paths with a `\\?\` prefix and does not say which files retirement deletes. | Ready to test | `211b386ef` | |
| UT-005 | Major | Test environment | The choices and buttons in the Windows installer and uninstaller did not react, for a person either. Our page tests had filled a table of the Windows session that these windows need. After a restart the same installer works. The page tests still have to stop filling it. | Fixing | | |
| UT-006 | Major | Test environment | Windows, protection preflight. Check a new run below the existing project evidence parent with the Windows guard. It refuses the parent. A fresh directory created like the project guard reproduces it. | Open | Pending | Pending |
| UT-007 | Minor | Test environment | Windows browser trial. Target either private Playwright Chromium window with desktop control. Window identity fails before a click. Coordinate input through the browser works. | Open | Pending | Pending |
| UT-008 | Major | Product | T-06 on Windows 1.9.2. Add one folder with library setup, then open the created project with just its ID. The console exits and suggests adding an index that is already a member. | Open | Pending | Pending |
| UT-009 | Minor | Product | C-02 on Windows 1.9.2. Redirect console diagnostics. Two suggested one-shot commands are unavailable. | Open | Pending | Pending |
| UT-010 | Major | Test environment | T-02 and C-01 on Windows. The driver cannot use desktop control on either console host. Arrange a person for clicks, paste and pictures. | Open | Pending | Pending |

### Survey issue evidence

All five entries come from the 15 December 1.9.2 Windows survey. Evidence names refer to the private survey folder. No fix or retest has run.

- **UT-006.** [Checked Windows execution](../../../CONTRIBUTING.md#checked-windows-execution) requires a direct inheritable grant to the human SID. The existing `artifacts/user-scenarios` grants OWNER RIGHTS instead. The guard reported “No explicit human full-control grant covering parent and inherited outputs” there and under a disposable `guard-probe` created with the same Python `mkdir(mode=0o700)` used by `project_guard.py`. Both checks refused. Leave the existing permissions alone. Use a clean worktree and pre-create and audit the evidence and run parents with ordinary inherited access before a disposable rehearsal. A fresh worktree alone can reproduce the refusal. `settings_guard.py` uses `artifacts/agent-settings` instead. That parent passed preflight here. No real baseline was taken.
- **UT-007.** The [procedure](../../development/testing/user-scenario-testing.md#stage-2-survey-the-product-and-finish-the-scenarios) requires real input and pictures. Desktop control reported “no longer belongs to Chrome; current owner is Chrome” with both Playwright builds 1243 and 1217. The accepted fallback reached the result in `browser.jpg`. Desktop focus, native dialogs and browser chrome still need another driver.
- **UT-008.** Use `airk library setup --root <fixture> --name BeaconSurvey --watch off --apply`, wait for publication, then run `airk workbench --project <created-project-id>` interactively. Twice the console said “BeaconSurvey has no default indexes. In AIRK Management, open this project in Projects and select Add an index, or select a readable index with --index.” See `project.txt`, `index.jpg` and `browser.jpg`. Management shows the sole searchable member and the browser finds its passage. Adding `--index <member-id>` works (`terminal.txt`). The [project remedy](project-spaces-and-terminology-fix.md) calls for an actionable recovery. Check the instruction for an existing member separately from the missing-default rule.
- **UT-009.** Run `airk workbench` with redirected diagnostics. Observed once in `default.txt` with the fixture project selected. “Workbench needs interactive input and diagnostics. Use workbench search, preview or record for one-shot work.” The [terminal remedy](terminal-workbench-fix.md) requires a usable next step. Try `airk workbench search --help` and `airk workbench record --help`. Both said “This command is not served by this AIRK Service version.” The shipped help lists `airk search`, `airk records` and `airk workbench preview`.
- **UT-010.** The [desktop trial](user-test-survey.md#what-the-driver-tried) requires a window picture and physical input check. The computer-use skill excludes terminal applications. This restriction applies to both hosts without a product failure. No desktop action was attempted there. `terminal.txt` and `cli.txt` establish text results only.
