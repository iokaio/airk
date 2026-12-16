# User testing for AIRK 1.9.1

This is the plan and record for the first run of the [user testing procedure](../../development/testing/user-scenario-testing.md), with the [scenario catalog](../../development/testing/user-scenarios.md). The owner asked for it on 13 December 2026 ([decision 129](../../campaigns/workbench-v2/decisions.md)).

**Status, 15 December 2026:** steps 1 and 2 are done. Both reviewers read `v1.9.0..1d8e65f95`, and the confirmed release problems are fixed at `77f837d17` ([ledger](../../campaigns/workbench-v2/ledger.md)). The private 1.9.2 packages passed their installation, upgrade and removal rehearsals on Windows and Ubuntu, and a clean 1.9.2 runs on both. The [stage 2 survey](user-test-survey.md) incorporates the checker’s corrections and is frozen. The trials were unscored. The private 1.9.3 packages hold the corrections for UT-001 to UT-006, UT-008, UT-009 and UT-011. 1.9.3 is installed on the Windows PC, and step 5 starts with it.

**16 December 2026.** The [Windows observations](#results) are ready for the checker. The first run is incomplete. No agent and surface combination has a confirmed pass yet. The original Windows service is still running.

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

Start step 5 in the driver’s private VS Code profile. Accept trust only for the test folder, type a search and capture the visible result before scoring further editor work. Then run the main path, agents one at a time, search, context and records, work by role, all three agents together, Management, VS Code, terminal and command line, then appearance and trouble. Run installer scenarios last. Only here may the candidate replace the PC installation. Interrupt and recover a Windows upgrade (I-01) and removal (I-02) on disposable copies at the end of step 5.

Use the [surface assignments](user-test-survey.md#who-can-run-each-check) and [owner checklist](manual-checklist.md). A pseudo-terminal counts for keyboard checks when the driver reads only the drawn screen, sends individual keys at a person’s pace and acts on visible results. It cannot establish mouse input, physical paste, manual resize or pictures. Record any inaccessible action separately.

Compare the project guard records around indexing in M-02 and each connection, change and removal in A-11 to A-13. Check the three clients’ own startup screens and server lists without prompting after G-06 stops the service and after I-02 removes it. When sessions close in M-08, check that only the service remains. Use an isolated installation for G-13 cleanup.

## Limits for agent turns

The catalog would need about 85 agent turns. This run schedules 35 turns ([decision 143](../../campaigns/workbench-v2/decisions.md), 14 December 2026). Where this table differs from the catalog, follow the table. The agents change surfaces between scenarios, as [Agents and surfaces](#agents-and-surfaces) shows.

| Scenarios | Agents | Turns |
| --- | --- | --- |
| A-01 with the U-05 double press and M-07 of the first main path | Each of the three | 3 |
| A-04, A-05 and A-07: approve an edit, refuse an edit, Stop | Each of the three | 9 |
| A-11: connect, then ask F1 outside AIRK | Each of the three | 3 |
| A-02 (1), A-03 (1), A-06 (1 for the edit and test), A-08 (2), A-10 (1), A-12 (1), and 2 spare turns within this group. | One agent per scenario, spread over the three; both A-08 trials use terminal Copilot | 9 |
| A-20 and A-21. A-22 is checked during the Codex edit of A-21. | All three | 6 |
| W-01 and W-04. The first A-04 turn also serves as W-02, and the F4 step of A-21 as W-03. | One agent each | 2 |
| Final main path | Each of the three | 3 |
| Total planned | All nine agent and surface combinations | 35 |

A-09 and A-13 are checked for all three agents without a turn. For A-09 the owner signs in once to one agent. Use the product or a stand-in for the other states. Never send Help chat because API use may be billed. Scenarios that need no agent turn stay as the catalog has them. If a scenario fails with one agent, repeat it with the other two before deciding whose fault it is. The survey confirms the count. Retests come on top.

| Related scenarios | Reuse and evidence |
| --- | --- |
| M-07, A-01 and U-05 | Ask F1 and F2 explicitly in the shared turn. Press the final confirmation twice quickly on each surface. Require one process start and one turn in Activity per review. Grade each answer and citation separately. |
| M-08, T-01 to T-04 and R-09 | Reuse scheduled live turns and their recordings. Terminal paste, index-setup return, review forms and saved scope checks need no new paid turn. The owner does T-02 and watches one scheduled turn in each host, A-01 in Windows Terminal and A-04 in the older console. Close the window on a stand-in only for T-03. |
| V-04 and A-20 | Use the A-20 VS Code turn for the running-turn reload. Check an outstanding read separately. Keep the live Windows upgrade rehearsal in the disposable lane alongside I-01 and installed case 12.6. |
| S-09, S-11, S-12 and V-02 | Use two disposable indexes and known source text. Installed 6.13 covers a removed browser folder; 13.19 covers two projects before Send. Check interrupted refresh and the VS Code scope-change leg separately. |
| G-09 and U-06 | Installed 6.14 checks two signed-in tabs with no turn. Use a stand-in for pending questions, live output and network isolation when those checks would require another paid turn. |
| A-11 and A-13 | Reduced A-11 asks F1 only. Use the saved copies for the owner's explicitly approved settings and disposable settings for refusal controls. Installed 13.20 covers Cancel and confirmed Codex edits in the private home. |
| R-02, R-03, R-10 and the prepared checks in T-01 | Astra runs the attachment-size limit, interrupted evidence read, witnessed-case mismatch checks, and terminal Add and trim against separate disposable projects. These checks need no agent turn. |
| R-05 and G-12 | Reuse installed 6.11 and the operator handoff in 13.12. Keep the delayed Windows Save dialog and following Help to five actual controls. |
| I-04, I-07 to I-10 | Reuse qualifying Linux/macOS rehearsal receipts with the same inputs. Run missing interrupted, login-startup and ignored-option legs separately. Use the owner’s short pass for Mac desktop checks or name each gap in step 7. These legs need no agent. |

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

Each cell needs both its surface test and the matching case in [`agent_matrix_native_outcomes`](../../../crates/airkctl/src/workbench/host/tests.rs). For [browser](../../../packages/admin/test/workbenchTurn.dom.test.mjs) and [VS Code](../../../packages/vscode/src/test/workbenchDelayed.dom.test.mjs), prefix the cell text with `Agent matrix: `. Both use Chromium. The [terminal](../../../crates/airkctl/src/cli/workbench/chat/live/tests.rs) and native tests run on Windows.

| Surface | Agent | Answer | Approved edit | Refused edit | Stop |
| --- | --- | --- | --- | --- | --- |
| Browser | Claude Code | Claude Code answer | Claude Code approved edit | Claude Code refused edit | Claude Code Stop |
| Browser | Codex | Codex answer | Codex approved edit | Codex refused edit | Codex Stop |
| Browser | GitHub Copilot | GitHub Copilot answer | GitHub Copilot approved edit | GitHub Copilot refused edit | GitHub Copilot Stop |
| VS Code | Claude Code | Claude Code answer | Claude Code approved edit | Claude Code refused edit | Claude Code Stop |
| VS Code | Codex | Codex answer | Codex approved edit | Codex refused edit | Codex Stop |
| VS Code | GitHub Copilot | GitHub Copilot answer | GitHub Copilot approved edit | GitHub Copilot refused edit | GitHub Copilot Stop |
| Terminal | Claude Code | `terminal_claude_answer` | `terminal_claude_approved_edit` | `terminal_claude_refused_edit` | `terminal_claude_stop` |
| Terminal | Codex | `terminal_codex_answer` | `terminal_codex_approved_edit` | `terminal_codex_refused_edit` | `terminal_codex_stop` |
| Terminal | GitHub Copilot | `terminal_copilot_answer` | `terminal_copilot_approved_edit` | `terminal_copilot_refused_edit` | `terminal_copilot_stop` |

The surface tests check the displayed reply, the permission labels and decision, or Stop during visible output. The native test separately exercises the same owner requests for all 36 cases through [`Host::request`](../../../crates/airkctl/src/workbench/host.rs). It runs Claude stream, Codex app-server and Copilot ACP stand-ins. `Turn::answer_human` relays the choice and `Turn::stop` cancels active work. Check the actual file after each case (only approval may change it) and the Windows job (live before, empty after). These paired checks leave the real client and live transport to the scored run.

- **When a combination fails.** Repeat the scenario with the same agent on the other two surfaces and with the other two agents on the same surface. That shows whether the agent, the surface or only the combination is at fault. The fix needs a page test for that combination.
- **When something changes.** A later change to the shared agent code, or a new version of an agent CLI, needs one new turn for each combination that it touches. A change to one surface needs one turn for each agent there.
- **Before the run can finish.** The table below needs a pass in all nine cells on the final candidate, or on an earlier one if no later change touched that combination. A cell passes only if both scheduled scenarios pass. One failure fails the cell even if the other passes. An incomplete or failed cell goes to the owner before release.

| Agent | Browser | VS Code | Terminal |
| --- | --- | --- | --- |
| Claude Code | A-01 and A-07 blocked (UT-018) | A-04 blocked (desktop), final later | A-05 blocked (UT-019), A-20 blocked |
| Codex | A-05 and A-20 blocked (UT-018) | A-01 and A-07 blocked (desktop) | A-04 blocked (UT-019), final later |
| Copilot | A-04 blocked (UT-018), final later | A-05 and A-20 blocked (desktop) | 1.9.3 A-01 stopped, answered on repeat (UT-016, UT-025). A-07 stopped on request. Verdicts pending. |

Record the candidate and verdict separately for each of the two scenarios in every cell.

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
| Candidate version, source commit and SHA-256 values | Windows 1.9.3, source `4c0f02960a5810c5f8b4ec76e42c2a0b86cafc81`. Installer `38bee8c489dd2e8dc4a87e0847209d988c8fed83fa342644b0d2e4c5675a8285`, VSIX `e8725959dea13f1fc5c9d50dec6237e15325bd8854048353fad089851670c7e0`. Both hashes and the running service version verified on 16 December. Silent upgrade by the coordinator. |
| Agent CLI versions and models | Signed in on 16 December. Claude Code 2.1.346 (`claude-haiku-5-5` planned), Codex 0.177.4 (`gpt-5.6-luna` planned), Copilot 1.0.125 (`/user` checked, `mai-code-2` required by adapter). |
| Test project commit and starting record | `9306838d3c6b50b84d5a0ff15576e4148b140ff0`. SHA-256 of `start.json` is `5a356bb9a08639a6e82b56df61fb66dc1b2058b23e5ffdeaa19ad5644f52833d`. Both edit targets saved in `saved.json` before indexing. |
| Survey rows, covered and not covered | 1,011 total, 989 mapped, 22 with reasons. No verdicts. |
| Agent turns used | Claude Code 0, Codex 0, Copilot 10. Total 10 of 35 including both spares. A-01 twice, A-07 once, A-03 once, A-08 three times, A-10 once, W-01 once and W-04 once. Subscription, no extra charge reported. |
| First run: pass, fail, note, blocked, not run | Windows 1.9.3 observations below. Verdicts pending Fable’s check. Eight agent and surface combinations blocked. One attempted. |
| Final run: pass, fail, note, blocked, not run | Not run, later. |
| Project and settings match their starting records | No unexpected project differences after indexing, after each of ten turns or at close. No client settings changed by the driver. No connection attempted or settings comparison taken. AIRK scoring and folder defaults restored. |

### Survey

See the [inventory and trial evidence](user-test-survey.md). Verify the trusted editor, console input and protection paths before scoring. The project fact check is separate from the scored starting record.

### Results

Private evidence for 16 December is under `artifacts/user-scenarios/win193-step5` in the landing worktree. Pictures are in `pictures/`. The [scenario catalog](../../development/testing/user-scenarios.md) gives the expected results for each ID. Fable assigns verdicts. Evidence names for UT-012 onward refer to this folder. Observed means the driver saw a result. Partial identifies a missing check. Neither is a pass. The desktop tool needs `node_repl`, unavailable in this driver session. No VS Code profile was opened. Browser checks use headed Playwright Chromium with pictures and coordinate input only. Terminal keyboard checks use a pseudo-terminal. No console window pictures or physical console checks are claimed.

Browser entry used a local build of the same CLI source with test support to deliver the Overview link privately. The pages and service are installed 1.9.3. Browser chat and direct installed browser launches are blocked by UT-018. UT-019 blocks terminal Claude Code and Codex turns. These constraints apply to all the rows below. No agent settings were edited. Terminal text files contain selected visible screens, with repeated redraws and borders reduced. The command-line evidence consists of command output and exit codes. Browser pictures show page content. The private tab selector only switched between the driver’s tabs. There is no desktop focus or native dialog evidence.

UT-012 to UT-034 cover 23 open findings on Windows 1.9.3, one Blocker, 13 Major and nine Minor. The ten subscription turns have ten distinct Activity sessions, six in the test project and four in demo. The spare turns repeated A-01 and A-08. No further cross-agent repeat was available. The private records are `T04-sessions.json`, `T04-cli.json` and `C02-extra.json`. Each turn has its own `after-*.json` comparison. No Help chat submission or extra charge was reported.

At close, `final.json` matched `start.json` under the project guard. Both fixture indexes were retired and their empty projects removed. Only munarium remained active. The fixture sources stayed in place. The service retained a retirement entry for Seasonal. The same sign-in service process remained, with no Workbench or Copilot process. See `G03-final-indexes.json`, `G03-end-projects.json`, `G03-end-sources.txt` and `cleanup.txt`.

| Scenario | Surface | Agent | Build | Verdict | Issue | Evidence name |
| --- | --- | --- | --- | --- | --- | --- |
| Trusted window and all VS Code legs | VS Code | All | 1.9.3 | Blocked | Desktop input unavailable | No trusted-window proof |
| M-01, I-01 to I-12, final main path | Setup and final run | All | 1.9.3 | Not run, later | Scheduled separately | None |
| T-02, watched console turns, physical paste, console mouse, manual resize, T-03 window close, A-09 sign-in, U-07, physical network isolation | Owner | All | 1.9.3 | Not run, owner | Requires owner | None |
| M-02 | Browser | None | 1.9.3 | Observed | Overview led to setup, then file reading. Text available during vector build. Project unchanged. | UT-012, M02-*, index.txt, after-index.json |
| M-03 | Browser | None | 1.9.3 | Observed | Four matches including F1. Partial coverage and cut short, no explicit vector progress on results. CLI showed 128 of 1,436 files. | M03-*, index.txt |
| M-03, T-06 | Terminal | None | 1.9.3 | Partial | Project ID alone opened one published index, no defaults or exit. Symbol search showed the definition. Scoring changed separately in G-07. | M03-terminal*.txt |
| M-04 | Browser, terminal | None | 1.9.3 | Observed | F1 returned the contract README, with indexed path and range. Browser open first failed, then worked. Terminal selected excerpt was truncated. | UT-014, M04-*, M04-terminal.txt |
| M-05 | Browser, terminal | None | 1.9.3 | Observed | Browser Context empty. Terminal picked a different file twice. Original position 6 included F1, 1,438 bytes verified on draft screen. | UT-014, UT-015, M05-*, A01-terminal.txt |
| M-06, A-09 | Browser, terminal | All | 1.9.3 | Partial | Helper needed in browser. Console offered five clients, Copilot subscription. Client list reported unverified Copilot sign-in. No signed-out example. | M03-result, M06-clients.txt |
| M-07, A-01, U-05 | Terminal | Copilot | 1.9.3 | Observed | Read only, F1 attached. Double F2 gave one observed start, no answer. Retry prompt empty. Retyped and repeated once with a spare turn. Repeat answered F1 (override or default) and F2 (invalid override raises an error without fallback). Cited attachment lines 11–22, not source lines 62–73. No verified jump to source. One Activity session per attempt. Delivery log unavailable. | UT-016, UT-017, A01-starts.txt, A01-terminal.txt, M08-* |
| M-08 | Browser, terminal | Copilot | 1.9.3 | Partial | Two sessions. Repeated /trail and browser both showed three events in the second session but no retained text. Live answer settled, recorded exit 1. No delivery proof. | M08-*, A01-terminal.txt |
| A-04, W-02, A-05 | Browser, terminal | All assigned | 1.9.3 | Blocked | No browser helper or approved model selection in terminal. No edit request or refusal sent. | See constraints above |
| A-07, T-03 | Terminal | Copilot | 1.9.3 | Observed | Ctrl+C during output showed stopping then stopped. No Copilot remained. The Stop notice ran into the preceding sentence. | UT-020, A07-terminal.txt, A07-process.txt, after-A07.json |
| A-02 | Terminal | Copilot | 1.9.3 | Blocked | History list had no selected exchange. No Earlier messages picker. Did not reconstruct the answer by hand. | A03-A14.txt |
| A-03 | Terminal | Copilot | 1.9.3 | Partial | Requested tracked Git grep only to protect ignored files. Read-only client had no shell and did not claim a match. Independent tracked search and CLI Find returned none. No looser retry. | A03-A14.txt, C02-scope.json |
| A-06 | Terminal | All | 1.9.3 | Blocked | Copilot offers Ask, no automatic edit. Other clients blocked by UT-019. | M06-clients.txt |
| A-08 | Terminal | Copilot | 1.9.3 | Inconclusive | Ask in disposable demo. On stopped without diagnostics, then reported delegation unavailable on spare repeat. Off returned the correct line after reopening. One process per send, no observed child. | UT-016, UT-021, A08-*, after-A08-* |
| A-10 | Terminal | Copilot | 1.9.3 | Partial | Acknowledged Full access in demo only. E1 stopped without diagnostics. Both copies unchanged. Revoked and saw the warning again. | UT-016, A08-off-A10.txt, after-A10.json |
| A-11, A-12, A-13 | VS Code and external clients | All | 1.9.3 | Blocked | No trusted window. No client connected, no settings intervention, no settings comparison. | Desktop input unavailable |
| A-14 | Terminal | Copilot | 1.9.3 | Partial | Inspected base plus Search instructions, cleared skill and turned context off. Fresh preview showed no evidence. No uncertain-delivery fixture. | A03-A14.txt |
| A-20, A-21, A-22, W-03 | All | All | 1.9.3 | Blocked | Cannot run three surfaces, browser reproduction or editor edit. No edited revision to compare. | UT-007, UT-018, UT-019 |
| S-01, S-02 | Browser, terminal, CLI | None | 1.9.3 | Partial | Code found the definition at 62–73. Scored and ordinary order differed. F8 had no Code or Document facts match, 32 related passages and zero CLI Find hits. F7 returned a document fact. CLI outline, lines, references, reversed and missing reads retained. No full same-revision comparison. | S01-*, C02-scope.json |
| S-03 | Browser | None | 1.9.3 | Observed | Opened the disposable 117-line script from Browse files. Scrolled both ways and added 51–54. Context rose to six. | S03-* |
| S-04 | Browser | None | 1.9.3 | Partial | F8 Load more showed Loading then still no document matches. Returned from a single file to Entire project. Switch warned of seven items, confirmed discard and saw empty search. | S04-* |
| S-05 | Browser, terminal | None | 1.9.3 | Observed | Changed watched demo twice. Browser refused the previous indexed text. Terminal returned old text with no stale warning twice. | UT-014, UT-022, S05-* |
| S-06 | Browser, CLI | None | 1.9.3 | Partial | Report confirmed the real citation and rejected an out-of-file range. CLI verified the correct hash and refused an altered one. Off and Require reads retained. | S06-typed, S06-outcome, C02-scope.json |
| S-07, R-09, V-01 to V-06 | VS Code | All | 1.9.3 | Blocked | No desktop input or trusted editor. | UT-007 |
| S-08 | Browser, terminal | None | 1.9.3 | Partial | During vector work and with scoring off, text search returned results. No explanation of scoring off in either browser search. | M03-*, S08-*, G08-S08.txt, UT-026 |
| S-12 | Browser | None | 1.9.3 | Blocked | No disposable service for interruption. | Installed service left running |
| S-13 | Browser, CLI | None | 1.9.3 | Partial | Two real paths had Open file, absent path did not. Checks off was explicit. Added result to context. CLI also reported tools disabled. Clipboard and native export untested. | S13-*, C02-reads.json |
| R-01, R-04 | Browser, terminal | None | 1.9.3 | Partial | Added five, trimmed, removed, restored and reopened two pins after another search. Terminal trim differs from display. One role decision saved and reopened. After a second save, the list stayed stale on reentry. Back to first page showed the notes. Filtered by title, type, folder and retention. No conflict or restart check. | R01-*, R04-*, T01.json, W01-*, UT-024 |
| R-03 | Browser | None | 1.9.3 | Partial | F6 document 34–47 and code 190–216 were both version 54. They agreed about offsets and line ranges. Saved and reopened three citations. A stale tab needed Refresh project. No service interruption. | R03-*, R04-reopened, UT-031, UT-032 |
| R-05, R-11, U-05 saves | Browser, terminal | None | 1.9.3 | Partial | Double-click saved one search. Ran search and guide. Cancel kept guide, confirmation removed it alone. Console exported 1,036 bytes, cancelled import, imported one, repeat detected duplicate. Browser export review named one record and zero omitted citations. Native dialogs unavailable. | R05-*, R11-*, U05-save, T01-R11.txt, fruit.json, UT-023 |
| R-06, R-07, R-08 | Browser, terminal | Copilot | 1.9.3 | Partial | Activity listed events and gaps. Browser read-only Capture was Outline only, 90 days. Empty Records offered creation and import. No archive or retention changes. | M08-*, R07-records, R08-page, UT-025 |
| R-10 | Browser | None | 1.9.3 | Blocked | Only ordinary sessions available in demo. No prepared Manuscript receipt to compare. | R10-* |
| W-01 | Terminal, browser | Copilot | 1.9.3 | Observed | Recommended rejecting fallback to avoid a wrong checkout, named the maintainer. Double F2 saved one note and one citation. Both hosts reopened the decision. Wrong record type gave guidance. | W01*, after-W01.json |
| W-04 | Terminal | Copilot | 1.9.3 | Observed | Read only. Requested a draft based on the F6 source. Stopped without a diagnostic before producing text. No spare left. | UT-016, W04.txt, after-W04.json |
| S-09 | Browser, terminal | None | 1.9.3 | Partial | Both hosts returned alpha and beta under one project with two folders. No unavailable member or completed reply to transfer. | S09-hits, G04-renamed.txt, T06-both.txt |
| S-10 | Browser, terminal | None | 1.9.3 | Partial | Search retained quotes, accents and a Windows path. A 178-character line ending in end-marker returned four hits. Terminal echoed the quoted accent and path. No agent start observed. Did not measure the input limit. | S10-*, T06-default.txt |
| S-11 | Browser | None | 1.9.3 | Partial | Removed other in a second tab. Refresh project dropped one Context item, file, results and answer. Search retained the words and now found four demo hits only. No old Add control, no helper for Preview or delayed reply. | S11-* |
| R-02 | Browser, terminal | None | 1.9.3 | Partial | Repeated prepared passages in demo. Terminal showed 128 active and 32 removed. Restore named the 128 limit twice. Removing one more silently displaced the oldest. No browser size test without a helper. No send. | R02-*, UT-018, UT-034 |
| G-01, G-02 | Browser, CLI | None | 1.9.3 | Partial | Followed Overview to Projects and Workbench and opened the Management links. Invalid page refused without listing choices. Native Back, reload, direct installed launches and recovery not exercised. | UT-033, G01-*, G04-*, S11-manage, UT-018 |
| G-05 | Browser | None | 1.9.3 | Partial | Completed demo vector job, attempt 1. Events and Logs opened. No waiting requests. Seven-day Usage showed 371 calls, three failed and incomplete coverage. No CSV comparison, live cancel or failed retry. | G05-* |
| G-06, G-13 | Management, terminal | None | 1.9.3 | Blocked | No isolated service or installation for interruption, settings and cleanup. Kept the sign-in service running. | No lifecycle action |
| G-07 | Browser, terminal, CLI | None | 1.9.3 | Partial | Saved the folder default, refreshed, found F1 in that workspace and removed the default. Defaults returned to zero. Switched scoring off and on in terminal. Starting settings revision restored. No invalid save or native reload. | G07-*, G08-S08.txt |
| G-08, G-14 | Browser, terminal, CLI | All | 1.9.3 | Partial | Five detected destinations. Browser referred to VS Code and showed manual instructions. Console skills listed as not installed. CLI read hook status and silence settings. No private connection, removal, default permission change or recovery proof. | G08-*, M06-clients.txt, A08-off-A10.txt |
| G-10, G-11, G-12 | Browser, terminal | None | 1.9.3 | Partial | Followed guides for Stop, passages, projects, defaults and feedback. Help chat warned about billing and refused scope. Report needed helper in browser. Terminal showed the fictional report without diagnostics. Cancelled. Zero submissions. | G10-*, G11-form, G12-* |
| C-01 | CLI, browser | None | 1.9.3 | Observed | Followed command and Find help to an explicit index search. F1 found in both hosts. | C02-help.txt, C02-scope.json, S01-* |
| C-02 | CLI | None | 1.9.3 | Partial | 131 help invocations. Compared 54 examples in text and JSON with invalid options and 24 scope cases. Reversed ranges, missing file and wrong hash refused. Three tools disabled. No sweep of mutations or all leaves. | C02-*, C04-registration.json |
| C-03 | CLI | None | 1.9.3 | Blocked | Default Windows browser excluded. No duplicate or occupied listener trial. | UT-018 |
| C-04 | CLI | None | 1.9.3 | Partial | 26 CLI tools, help, sample and malformed inputs, continuation and interactive shell. Service project refused scoped reads and did not recognize a listed tool. An explicit index admitted read_work and find_code. Version 9 read worked, then expired after version 11 published. No six-tool client comparison. | C04-*, UT-027 |
| G-04 | Browser, terminal, CLI | None | 1.9.3 | Observed | Created Orchard twin, added both indexes and renamed to Fruit pair. Picker showed the new name. Cancel preserved it. After refreshing Projects, deletion removed it from the picker. Both source files remained and direct reads found each one. | G04-*, UT-028 |
| T-01, T-03 idle | Terminal | None | 1.9.3 | Partial | Used F1 and filter, F3, Ctrl+Q, F10 and double Ctrl+C. Idle F8 kept the draft. Repeated phrase needed a unique match. Export after numeric trim retained five bytes. No empty picker for F4 or complete back and mode check. | T01-*, G04-final-picker.txt, UT-024 |
| T-04 | Terminal, browser | Copilot | 1.9.3 | Partial | Reopened by exact A-01 repeat session ID. Three outline events including unsuccessful end. Coverage notice said the indexed version could not be verified. CLI also returned three. No owner pictures or resizing. | M08-*, T04-*, UT-025 |
| T-05 | Terminal | None | 1.9.3 | Blocked | No client-free installation. Did not hide installed clients. | M06-clients.txt |
| T-06 | Terminal, browser, CLI | None | 1.9.3 | Observed | Invalid number allowed correction. Empty project named the Add action. Number opened two published indexes and found five passages. Saved only other as the default. Opening the project by ID then returned beta alone. | G04-empty.txt, T06-*, G04-renamed.txt |
| G-03 | Browser, CLI | None | 1.9.3 | Partial | Created demo and other. Duplicate root refused. Added extra. Excluding plum removed it from search. Removing the exclusion and updating restored it. Paused, resumed, stopped watching, turned meaning-based search off and renamed other to Seasonal. Secondary root removal refused. Cancel kept the index. Confirm retired it. No required rebuild state. | G03-*, UT-029, UT-030 |
| U-01 | Browser | None | 1.9.3 | Partial | Read Workbench pages in both themes, including Activity and Context. Dark selection propagated to Management. No terminal palette comparison or restart proof. | U01-*, G01-*, G09-* |
| U-02 | Browser | None | 1.9.3 | Partial | Ctrl+K from Records. Typed F1 symbol, Enter, six Tabs, Enter opened first result. Tab then Shift+Tab focused Add. Enter raised Context from three to four. Chat blocked. | U02-*, UT-018 |
| U-03 | Browser, VS Code | None | 1.9.3 | Blocked | Desktop unavailable for native zoom and editor contrast. | UT-007 |
| U-04 | Browser, terminal | None | 1.9.3 | Partial | Search and page loads returned during vector work. Some indexed opens failed. No measured timing or claim about other loads. | M03-*, M04-*, UT-013, UT-014 |
| U-06 | All | None | 1.9.3 | Not run, owner | Owner controls network isolation. | None |
| G-09 | Browser | None | 1.9.3 | Partial | Signed out in Management. Both Workbench tabs showed You signed out on inspection. The open indexed result and four Context items disappeared. New private entry reached Overview. No pending question, lost reply, reload or expiry simulation. | G09-*, U02-added-final |

### Issues

The fields, severities and closing rule are in the [procedure](../../development/testing/user-scenario-testing.md#stage-4-log-issues-and-fix-them). Keep the full entries here, newest last.

| ID | Severity | Type | Summary | Status | Fix | Retest |
| --- | --- | --- | --- | --- | --- | --- |
| UT-001 | Minor | Product | The preview of an index retirement says that no index files change, and then 16 are deleted. Source files are safe. [Decision 152](../../campaigns/workbench-v2/decisions.md). | Ready to test | `415b49d13` | CLI preview reported file_data_changes true for demo. Source files remained. See G-03. |
| UT-002 | Minor | Product | In the terminal, `/records` lists evidence beside review notes. `/review reopen` on an evidence row answers only `workbench_records_request_failed`. | Ready to test | `e59e167bd` | Wrong type now asks for a Review note row. The note reopened. |
| UT-003 | Minor | Installer | The first Windows uninstall question speaks of removing AIRK "and all of its components" before it says that indexes can be kept. | Ready to test | `e99770a5f` | |
| UT-004 | Minor | Installer | When AIRK refuses **Remove everything**, the message shows paths with a `\\?\` prefix and does not say which files retirement deletes. | Ready to test | `211b386ef` | |
| UT-005 | Major | Test environment | The choices and buttons in the Windows installer and uninstaller did not react, for a person either. Our page tests had filled a table of the Windows session that these windows need. After a restart the same installer works. The page tests now use one fixed profile folder name. | Ready to test | `a20d4bffc` | A full page test run left the table at 158 entries |
| UT-006 | Major | Test plan | On Windows create a project evidence folder with `project_guard.py`, then run the Windows guard. The parent lacks the required inheritable grant. Blocks A-04, A-05, A-06, A-12, the Codex edit in A-21 and W-02. | Ready to test | `f79a04cfc` | Fresh landing worktree accepted by Windows guard for rehearsal, record, save and compare. |
| UT-007 | Major | Test environment | Desktop control rejects both private Chromium windows before a click. Try the desktop tool for G-01 Back and reload, G-09 two tabs, R-05 Save and Choose file, U-03 zoom, S-13 clipboard denial, menus and focus. Name each blocked leg as a gap. | Open | Driver to retry each on the desktop | Desktop unavailable. G-09 inspected in private tabs. Other named actions remain blocked. |
| UT-008 | Blocker | Product | Open a browser M-02 project in terminal Workbench by ID. With readable members but no defaults the console exits. Confirmed in source for Management as well as library setup. Blocks terminal M-03 to M-08 and T-06. | Ready to test | `08246c087`, [decision 154](../../campaigns/workbench-v2/decisions.md) | ID alone opened the project and text search returned F1. Two readable members worked by number. Saved default selected only one. |
| UT-009 | Minor | Product | C-02 on Windows 1.9.2. Redirect console diagnostics. Two suggested one-shot commands are unavailable. | Ready to test | `33072fe7a` | Redirected diagnostic named Search, Records list and Workbench preview. All three have help. |
| UT-010 | Major | Test environment | Desktop control excludes both Windows console hosts. Affects T-01 to T-06, C-01, terminal M-03 to M-08 and eight scheduled turns. | Open | Driver uses visible keyboard input. Owner does physical checks and pictures. | Pending |
| UT-011 | Blocker | Product | Enable AIRK at Windows sign-in and sign in. An empty console stays open. Closing it stops AIRK. The owner saw this twice on 1.9.2. | Ready to test | `407e1a7a1`, `5439e67ac` | On installed 1.9.3 the login task leaves no window and the service runs. Pending owner U-07 |
| UT-012 | Minor | Test plan | Run the `project_guard.py save` example in `scripts/user-scenarios/README.md` with `start.json saved.json`. Exit 2, cannot read or write a record. Reproduced in a disposable project. CLI help specifies `saved.json start.json`, which worked. | Open | Pending | `ut012.txt` |
| UT-013 | Minor | Product | During the first vector build search for the F1 symbol. Results warn of partial coverage and truncation without naming unfinished vectors. Repeated with the plain question. CLI confirms vectors in progress. | Open | Pending | M03-result, M04-search, index.txt |
| UT-014 | Major | Product | During the first vector build search F1 and open the contract README. Indexed text unavailable, opened after a fresh search. Search the symbol and add its definition. Indexed text unavailable twice, Context stayed empty. | Open | Pending | M04-passage, M04-repeat-passage, M05-added, M05-repeat-added |
| UT-015 | Major | Product | In terminal scored search for the F1 symbol, the definition is labelled 3, originally 6. `/evidence add 3` includes a different file twice. `/evidence add 6` includes the definition. Preview before sending. | Open | Pending | M05-numbering.txt |
| UT-016 | Blocker | Product | Select signed-in Copilot, Read only in terminal. Preview the F1 and F2 prompt with evidence and double-press F2 after typing the confirmation. One process starts and stops without a diagnostic. No answer. | Open | Pending | A01-starts.txt, A01-terminal.txt |
| UT-017 | Major | Product | After that double press, Activity reports a draft edit. Type `/retry` as suggested after the stop. Preview keeps the evidence but has an empty prompt twice. | Open | Pending | A01-terminal.txt |
| UT-018 | Major | Test environment | Use a Windows installation where HTTP opens Edge. Installed Workbench uses the system handler even with AIRK_BROWSER set. The private debug launcher can open Overview but cannot register for installed chat. No default-browser launch attempted. | Open | Pending | M03-result, M08-activity |
| UT-019 | Major | Test plan | Select Claude Code or Codex in Workbench when configured models differ from the scheduled models. Neither production adapter pins the requested model or offers a per-turn choice. No settings change authorised for model selection. | Open | Pending | M06-clients.txt |
| UT-020 | Minor | Product | Press Ctrl+C as the first Copilot response streams. The Stop notice begins immediately after the last letter or punctuation. No repeat turn reserved for cosmetic checks. | Open | Pending | A07-terminal.txt |
| UT-021 | Major | Product | Keep a demo console open, add another project in Management, then preview a draft in the original console. Twice it returned only `scoped_read_unavailable`. Reopening demo allowed Preview. | Open | Pending | A08-on.txt, A08-off-A10.txt |
| UT-022 | Major | Product | Search a watched file in terminal. Change its repeated phrase and wait for publication. Open the older result with `/excerpt 1`. Twice it showed the previous phrase with no stale warning. | Open | Pending | S05-terminal.txt, S05-* |
| UT-023 | Minor | Product | Save and run Investigate a bug with search words and a symbol from a disposable script. Twice the five-step guide reported “Completed 7 of 5 guide steps”. | Open | Pending | R11-guide-out, R11-counter |
| UT-024 | Major | Product | In terminal add a repeated phrase and trim by byte range. `/evidence` still shows all original text without identifying the selection. Reproduced with 0–7 and 0–5. Export contained just the five selected bytes of text. | Open | Pending | T01-R11.txt, T01.json |
| UT-025 | Major | Product | Let Copilot finish a read-only answer, then run `/trail`. The live response said settled, but the saved command ended unsuccessfully. Browser Activity showed exit 1. Also seen after the correct demo file read and W-01. | Open | Pending | M08-session, A08-off-A10.txt, W01.txt |
| UT-026 | Minor | Product | Turn local scoring off in the terminal. Run two browser searches. Both return results without a notice explaining why scoring is off. | Open | Pending | S08-off-result, S08-off-second, G07-off.txt |
| UT-027 | Major | Product | Run `airk tools list --service-project ID`. Call the listed `read_work` with the same service project and a project_list request for its catalog project. Twice UNKNOWN_TOOL directed the caller back to the catalog. | Open | Pending | C04-registration.json, C04-repeat.json |
| UT-028 | Minor | Product | Leave Project settings open. Change that project’s default indexes in the CLI. Review deletion and choose Try again. Both attempts mention a source change instead of stale project settings. Refreshing Projects allowed review. | Open | Pending | G04-confirm, G04-detail, G04-again, G04-fresh |
| UT-029 | Major | Product | Add a secondary folder, exclude a file, remove the exclusion, update and turn off watching and meaning-based search. In Sources review removing the additional folder. Refused twice, including after reopening. Details said invalid_registry_request. Both sources still enabled. | Open | Pending | G03-source-removal, G03-removal-error, G03-refused-again, G03-sources.json |
| UT-030 | Minor | Product | Run `airk index --full` for a ready service project. Twice directed to Review rebuild. No such action in Overview or Settings. Rebuild guidance needs the required-rebuild condition. | Open | Pending | G03-rebuild*.json, G03-over-again, G03-no-rebuild |
| UT-031 | Minor | Product | Leave Workbench open while changing a different project in Management. Search and choose Try again. Both reported that the index or worker changed. Management → Refresh project restored Search without changing this project's membership. | Open | Pending | R03-symbol-result, R03-repeat-result, R03-refreshed, R03-hits-after |
| UT-032 | Major | Product | Save a recommendation. Close the form, leave Records and reopen it. Twice the new review note was missing until Back to first page, even on the first page. The list grew from one note to two, then three. | Open | Pending | R04-review, R04-reentered, R04-first, R04-repeat-stale, R04-again-fresh |
| UT-033 | Minor | Product | Run `airk open --page no-such-page`. Exit 2 says invalid value but omits the choices required by G-02. Repeated with a second invalid name in JSON. Help lists them. | Open | Pending | G02-invalid.json, G02-repeat.json |
| UT-034 | Major | Product | R-02 in terminal. Remove a distinctive passage first. Fill the draft to 128 active and 32 removed. Try restoring item 129, then remove item 1. The oldest removed passage disappears without the required notice. Refilled and repeated. Neither removal named the evicted item. | Open | Pending | R02-first.txt, R02-count.txt, R02-before.txt, R02-limits.txt |

### Survey issue evidence

UT-006 to UT-010 come from the 15 December 1.9.2 Windows survey. Evidence names refer to the private survey folder. UT-011 is the owner’s observation.

- **UT-005.** The page tests filled the Windows global atom table. After restart the owner completed license, plan, Install and Finish in 1.9.2 and Management opened. Retry desktop control for M-01. The owner takes over if needed and checks both uninstall windows.

- **UT-006.** The [Windows guard](../../../CONTRIBUTING.md#checked-windows-execution) refused both `artifacts/user-scenarios` and a disposable probe. `project_guard.py` line 56 creates directories with mode `0o700`. On Windows this leaves OWNER RIGHTS instead of the required inherited human grant. Use the Windows branch of `settings_guard.py` line 288 (`0o777`, inherit access). That parent passed. Leave existing permissions alone. Retest on disposable data with new parents before recording the project baseline.
- **UT-007.** The [procedure](../../development/testing/user-scenario-testing.md#stage-2-survey-the-product-and-finish-the-scenarios) requires real input and pictures. Desktop control reported “no longer belongs to Chrome; current owner is Chrome” with both Playwright builds 1243 and 1217. The accepted fallback reached the result in `browser.jpg`. This covers page input only. Record a result or a named gap for every desktop action listed above.
- **UT-008.** Use `airk library setup --root <fixture> --name BeaconSurvey --watch off --apply`, wait for publication, then run `airk workbench --project <created-project-id>` interactively. Twice the console said “BeaconSurvey has no default indexes. In AIRK Management, open this project in Projects and select Add an index, or select a readable index with --index.” See `project.txt`, `index.jpg` and `browser.jpg`. Management shows the sole searchable member and the browser finds its passage. In 1.9.2 `Chat::open` reads saved defaults without falling back to project members. Browser setup does not send `SetProjectDefaults`. Retest the browser-created project without an index override. When no defaults are saved, all readable members must be available.
- **UT-009.** Run `airk workbench` with redirected diagnostics. Observed once in `default.txt` with the fixture project selected. “Workbench needs interactive input and diagnostics. Use workbench search, preview or record for one-shot work.” The [terminal remedy](terminal-workbench-fix.md) requires a usable next step. Try `airk workbench search --help` and `airk workbench record --help`. Both said “This command is not served by this AIRK Service version.” The shipped help lists `airk search`, `airk records` and `airk workbench preview`.
- **UT-010.** The [survey](user-test-survey.md#what-the-driver-tried) transcripts `terminal.txt` and `cli.txt` show text only. The eight terminal turns are A-01, A-04, A-05, A-07, A-20, the final main path and both A-08 trials. Use the keyboard rule in step 5. The owner handles T-02 and one live observation per host, mouse, paste, manual resize and pictures, and closes the stand-in console in T-03.
- **UT-011.** About one minute after Windows sign-in the owner checks the whole desktop, taskbar, visible windows, process count and service status. Expect one running service and no AIRK window, console or taskbar button. Keep the desktop picture private.
