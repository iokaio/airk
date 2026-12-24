# User-test survey for AIRK 1.9.1

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

**15 December 2026 · Stage 2 · Revised after checker review.** The private Windows build was 1.9.2. The [catalog](../../../development/testing/user-scenarios.md) maps 989 of 1,011 rows to scenarios. The other 22 give a reason. No row has a verdict. See the [run record](user-test-run.md#issues) for faults and the [turn rotation](user-test-run.md#agents-and-surfaces) for release requirements.

## What the driver tried

| Surface | Input and visible result | Private evidence or remaining check |
| --- | --- | --- |
| Browser | From Overview, clicked Open Workbench, selected the Search field, typed `riverglyph` at about 100 ms per key and clicked Search. “Searching 1 index…” became “1 match” in guide.md, lines 1–2. Also visited Evidence, Records, Management, Projects, index settings, Agents, Settings, Service and recovery, and Jobs and logs. | `before.jpg`, `browser.jpg`, `index.jpg` and page pictures. Chromium content only. See UT-007 for checks outside the page. |
| VS Code | Opened the generated file in an isolated profile. Typed the command name in the palette and clicked Open Workbench. “Trust this workspace first” appeared and Send was disabled. Check for AIRK Service Again also accepted a click. | `palette.jpg` and `code.jpg`. The trusted editor still needs a typing and reading check. |
| Terminal | Opened the project with an explicit index. Entered `/search riverglyph` through an interactive pseudo-terminal. It identified pasted text. F2 ran the reviewed search. One selectable passage pointed to guide.md lines 1–2. Two idle Ctrl+C presses exited. | `terminal.txt` and `project.txt`. Text and key input worked. This trial did not demonstrate human typing speed, paste, mouse input or pictures. |
| Command line | Followed library and find help. Ran `airk find riverglyph --index BeaconSurvey --output json` and read guide.md in the result. | `cli.txt`. Direct commands only. |

The desktop tool refused both Playwright Chromium windows by identity. The agreed fallback used headed Chromium 1217 via `AIRK_BROWSER`, an isolated profile, window pictures and coordinate mouse and keyboard events through the browser input channel. No page script or selector drove the walk. The retained 1.9.0 debug client supplied only the piped one-time Overview handoff to avoid launching the default browser. The installed 1.9.2 service supplied the pages. Native launcher behavior, browser chat with a helper, and trusted VS Code reads remain unproved.

Private evidence is in the coordinator-approved `artifacts/survey-191/`. The VSIX SHA-256 was `e9134f1d472c03b9687023768321157ec7c7fce152d680459e136dacf2b05aa3`. The one-file generated project used manual updates. Its index was retired and its empty project deleted. Both catalog lists were empty at revision 6. No installer, connection, agent turn, agent setting change or performance assessment was part of this survey.

### Who can run each check

| Surface | Scored input and limits |
| --- | --- |
| Browser | The driver uses pictures of headed private Chromium, visible coordinates, the wheel and individual keys about 100 ms apart. Wait for the result in another picture. No selectors, page queries or scripts. For G-01 Back and reload, G-09 two tabs, R-05 Save and Choose file, U-03 zoom, S-13 clipboard denial, browser menus and window focus, try the desktop tool. Record each inaccessible action as a named UT-007 gap. |
| VS Code | First in step 5, the driver accepts trust for the test folder in the isolated profile only, types a search and reads the result with the desktop tool. Record proof before scoring further editor work. |
| Terminal | The driver uses a pseudo-terminal for keyboard legs. Read only the drawn screen, type one key at a time at human speed and act on visible results. The owner handles mouse, paste, manual resize and pictures, runs T-02 and observes one scheduled live turn in each Windows host. The owner closes a console on a stand-in in T-03. |
| Command line | The driver uses the same visible keyboard method for interactive checks. The owner handles physical input and window pictures. Command output alone cannot prove either. |
| Agent tools | The driver compares the client log with AIRK records. The owner signs in once for A-09. Use the product or a stand-in for the other states. |
| Windows setup | After the page tests exhausted the Windows session’s global atom table, buttons stopped responding. After restart the owner completed license, plan, Install and Finish on 1.9.2 and Management opened. Retry desktop input for M-01 in the scored run. If it fails the owner takes over. The owner checks Start and both uninstall windows. |
| Desktop and Unix | The owner checks Windows sign-in and the whole desktop in U-07 and handles physical network isolation. The driver uses the Unix shell. Include Mac desktop checks in the owner’s brief pass or name each missing leg in step 7. |

## Agents and turn budget

| Agent | Installed CLI | Sign-in evidence | Planned model |
| --- | --- | --- | --- |
| Claude Code | 2.1.346 | Signed in, CLI auth status and AIRK subscription probe agree | `claude-haiku-5-5` |
| Codex | 0.177.4 | Signed in, CLI login status and AIRK subscription probe agree | `gpt-5.6-luna`, the older fast model still listed in both local catalogs |
| GitHub Copilot | 1.0.125 | Unverified. AIRK reports “Sign-in unverified”. This adapter has no sign-in check and the installed CLI exposes no login status subcommand. Check the CLI’s `/user` before scoring. | `mai-code-2`, the model required and checked by the Workbench ACP adapter. Flash options in CLI help do not satisfy that check. |

These are selections for the run. Verify the actual model on each scheduled launch. The installed Workbench has no general per-turn model selector. Its ordinary Claude and Codex paths can inherit client settings. The test-only Claude canary does not establish the live model. Confirm the route and remaining allowance before spending. Full access remains confined to disposable projects.

| Allocation | Turns | Use |
| --- | ---: | --- |
| M-07 with A-01 | 3 | Each agent answers F1 and F2 in one turn. Double-press Send for U-05 on all three. |
| A-04, A-05, A-07 | 9 | Three agents per task. Run Copilot first for W-02. Use Ctrl+C for the terminal stop in T-03. |
| A-11 | 3 | F1 in each external client after separate connection review. |
| A-02, A-03, A-06, A-08, A-10, A-12 | 7 | Claude browser follow-up, Codex editor negative search, Claude browser automatic edit, two terminal Copilot delegation trials, Codex editor disposable Full access and one connected Claude edit. |
| A-20 and A-21 | 6 | Preserve the three simultaneous starts and the three-step handoff. Observe A-22 during the edit and W-03 during the Claude reproduction. A-21 uses browser Claude, VS Code Codex and a fresh browser conversation with Copilot. |
| W-01 and W-04 | 2 | Codex and Claude respectively. W-02 uses Copilot and W-03 uses Claude. |
| Final main path | 3 | Rotate as specified, keeping all nine cells. |
| Reserved | 2 | Within the single-agent group only. |
| Total | 35 | 33 assigned and 2 spare. No turns spent here. |

Use the [run plan](user-test-run.md#limits-for-agent-turns) for shared receipts and stand-ins. The added checks need no additional turns. Use a stand-in for uncertain delivery and any extra live F8 stop. A-08 needs a live recording owner. The one-shot client list cannot demonstrate child admission. Failure isolation, changed combinations and retests cost extra. Never send Help chat. Its API use may be billed.

## How to read the inventory

B means browser and V means VS Code. A shared row applies where the host offers the action, including an explicit handoff on a read-only host. Rows map checks to tasks. An ID alone makes no claim that every variation ran. Exercise the named states and record each missing leg separately. A review or confirmation always includes Cancel where offered. Apply U-04 to waiting and slow loads, G-06 to interrupted reads and recovery, and U-05 to duplicate save or send. For stale scope use S-11 and S-12. Never manufacture these failures in the real project.

The inventory starts with the [1.9.2 Help manifest](../../../../packages/ui/generated/help-manifest.json), [Help coverage](../../../../fixtures/split/workbench_help/coverage.json), [VS Code contributions](../../../../packages/vscode/package.json), [terminal commands](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/live.rs), [draft commands](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/chat/draft.rs), key decoders, live `airk tools list`, the [Windows wizard](../../../../installers/windows/airk-service.iss) and Unix wrappers. The CLI rows name command-specific options alongside their command. Shared options have separate rows. Use only the options in that command’s own help. Group entries also cover child discovery. The 26 CLI catalog operations differ from the six tools exposed to a client in [the tool registry](../../../../crates/airk-core/src/tool_names.rs).

Expected results come from the [remedies](README.md), [manual checklist](manual-checklist.md), bundled Help and [installer contract](../../../../installers/CONTRACT.md). In particular, use the conversation and instruction guides for A-14, impact for S-13, transfer and record settings for R-11, service and permission guidance for G-13 and G-14, the setting descriptions for V-06, project and terminal recovery guidance for T-06, tool Help for C-04 and installer upgrade and shortcut rules for I-11 and I-12. The [facts](../../../development/testing/user-scenarios.md#facts-about-the-test-project) were checked against tracked objects at `9306838d3c6b50b84d5a0ff15576e4148b140ff0`. No working files or ignored entries were inventoried there.

## Accepted gaps

- **Real turns (decision 143).** Approval, refusal and Stop each use a real agent in only 3 of 9 cells. The [rotation](user-test-run.md#agents-and-surfaces) identifies them. The other six per action have stand-ins only. Only Claude edits automatically and only Codex uses Full access. The other combinations of permission and agent flags remain unproved. Copilot skips follow-up history, negative search and recorded outside editing. Codex skips A-02, A-06 and A-12. Claude skips A-03 and A-10.
- **Controls.** U-01 does not verify how the terminal follows its background or `NO_COLOR`. There is no separate 8,192-byte message or 16,384-byte retained-history boundary, or overlong “Paste limited” case. No dedicated VS Code check of automatic, manual or deferred service install, progress and cancellation, extension removal, interface rollback or five other native Save dialogs. Installed cases 12.4–12.7 cover related paths.
- **Related tasks only.** The service stop button, terminal `/worksheet`, Mac Command+K and silent Windows upgrade have related scenarios but no direct leg. No separate session rotation, ungranted private agent command or child stop. No unexpected service exit followed by command restart, saved Stop across sign-in or Windows sign-in with startup disabled. Installed cases 6.13, 6.14, 13.19 and 13.20 are in scripts but missing from the suite guide.
- **Installation and other apps.** No default or other browser check (including Safari), console flash, automatic sign-in, address bar or history check on default launches. No downloaded-file SmartScreen, publisher or signature display, first firewall prompt or Installed apps count and metadata after upgrade. No full check of both command names across PowerShell, Command Prompt, Git Bash, VS Code and WSL in new, already open or post-removal shells. No separate Extensions view, Copilot server list, tool picker or server trust check.
- **Across sessions.** No upgrade with browser and terminal Workbench open, sign-out or shutdown mid-turn, sleep and resume with live service, events and watcher, or survey of leftover temporary files and log or cache growth. Mac Finder launch, Gatekeeper, Login Items approval and background notices remain gaps unless seen during the short owner pass.

## Coverage by surface

| Surface | Mapped | With reason | Total |
| --- | ---: | ---: | ---: |
| [Workbench](#workbench) | 283 | 2 | 285 |
| [Management](#management) | 229 | 0 | 229 |
| [VS Code](#vs-code) | 90 | 0 | 90 |
| [Terminal](#terminal) | 124 | 1 | 125 |
| [Setup](#setup) | 73 | 0 | 73 |
| [CLI](#cli) | 151 | 19 | 170 |
| [Agent tools](#agent-tools) | 39 | 0 | 39 |

## Workbench

| Surface | Control | State | Scenario ID or reason |
| --- | --- | --- | --- |
| Workbench · B/V | Project picker | Opening, connected, unavailable, retry after recovery | G-01 |
| Workbench · B/V | Search | Opening, connected, unavailable, retry after recovery | G-01 |
| Workbench · B/V | Evidence | Opening, connected, unavailable, retry after recovery | G-01 |
| Workbench · B/V | Context | Opening, connected, unavailable, retry after recovery | G-01 |
| Workbench · B/V | Activity | Opening, connected, unavailable, retry after recovery | G-01 |
| Workbench · B/V | Records | Opening, connected, unavailable, retry after recovery | G-01 |
| Workbench · B/V | Management | Opening, connected, unavailable, retry after recovery | G-01 |
| Workbench · B/V | Help | Opening, connected, unavailable, retry after recovery | G-01 |
| Workbench · B/V | Project name and folder count | No project, one, several, renamed, deleted | G-04 |
| Workbench · B/V | Active scope and unavailable folders | One member missing, partial coverage, changed selection | S-09 |
| Workbench · B/V | Refresh project / Check again | Refresh pending, failed, unchanged, narrowed or recovered | S-11, S-12 |
| Workbench · B/V | Folder path disclosure | Refresh pending, failed, unchanged, narrowed or recovered | S-11, S-12 |
| Workbench · B/V | Cached reads and draft visibility | Refresh pending, failed, unchanged, narrowed or recovered | S-11, S-12 |
| Workbench · B/V | Open Workbench | Current project and installation links, return with selection | G-01 |
| Workbench · B | Project logs | Current project and installation links, return with selection | G-01 |
| Workbench · B | Policy settings | Current project and installation links, return with selection | G-01 |
| Workbench · B | Scoring options | Current project and installation links, return with selection | G-01 |
| Workbench · B/V | Browse files | No folders, unpublished, ready | M-02 |
| Workbench · B | Find unindexed folders | No folders, unpublished, ready | M-02 |
| Workbench · B/V | Add a folder | No folders, unpublished, ready | M-02 |
| Workbench · B/V | Folder tree | Collapsed, expanded, loading, empty, more children, failed | S-03 |
| Workbench · B/V | Refresh tree | Collapsed, expanded, loading, empty, more children, failed | S-03 |
| Workbench · B/V | Open indexed file | Collapsed, expanded, loading, empty, more children, failed | S-03 |
| Workbench · B/V | File details | Current, changed or unavailable original | S-03, S-05 |
| Workbench · B/V | Open original | Current, changed or unavailable original | S-03, S-05 |
| Workbench · B/V | Select lines | Current, changed or unavailable original | S-03, S-05 |
| Workbench · B/V | Add selection to context | Current, changed or unavailable original | S-03, S-05 |
| Workbench · B/V | Search this project | Before search, typing, submitted, waiting, complete | M-03, M-04 |
| Workbench · B/V | Search button | Before search, typing, submitted, waiting, complete | M-03, M-04 |
| Workbench · B/V | Ctrl+K | Before search, typing, submitted, waiting, complete | M-03, M-04 |
| Workbench · B/V | Passages | Terms, natural language, no hits, no files searched | S-01 |
| Workbench · B/V | Code | Terms, natural language, no hits, no files searched | S-01 |
| Workbench · B/V | Document facts by name | Terms, natural language, no hits, no files searched | S-01 |
| Workbench · B/V | Scope | Entire project, one folder, switched, back | S-04 |
| Workbench · B/V | Load more results | Entire project, one folder, switched, back | S-04 |
| Workbench · B/V | Query input and clear | Quotes, accents, paths, overlong text, cleared | S-10 |
| Workbench · B/V | Readiness notice | Building vectors, scoring off or unavailable, recovered | S-08 |
| Workbench · B/V | Collapse and expand notice | Building vectors, scoring off or unavailable, recovered | S-08 |
| Workbench · B/V | Show ordinary order / scored order | Ordinary order, locally scored, original positions and ties | S-01, S-08 |
| Workbench · B/V | Score and rank | Ordinary order, locally scored, original positions and ties | S-01, S-08 |
| Workbench · B/V | Result details | Ordinary order, locally scored, original positions and ties | S-01, S-08 |
| Workbench · B/V | Coverage and folder messages | Partial, failed, stale response, retry | S-09, S-12 |
| Workbench · B/V | Search retry | Partial, failed, stale response, retry | S-09, S-12 |
| Workbench · B/V | Result title | Indexed text, line numbers, current, stale or missing | M-04, S-05 |
| Workbench · B/V | Inspect passage | Indexed text, line numbers, current, stale or missing | M-04, S-05 |
| Workbench · B/V | Verification details | Indexed text, line numbers, current, stale or missing | S-05, A-22 |
| Workbench · B/V | Add to context | Available, already attached, full, scope refused | M-05, R-02 |
| Workbench · B/V | Context count | Available, already attached, full, scope refused | M-05, R-02 |
| Workbench · B/V | Task | Valid, blank, wrong folder, invalid path or reversed range | S-02 |
| Workbench · B/V | Folder | Valid, blank, wrong folder, invalid path or reversed range | S-02 |
| Workbench · B/V | Find passages | Valid, blank, wrong folder, invalid path or reversed range | S-02 |
| Workbench · B/V | Find a symbol | Valid, blank, wrong folder, invalid path or reversed range | S-02 |
| Workbench · B/V | Find references | Valid, blank, wrong folder, invalid path or reversed range | S-02 |
| Workbench · B/V | Show file outline | Valid, blank, wrong folder, invalid path or reversed range | S-02 |
| Workbench · B/V | Read indexed lines | Valid, blank, wrong folder, invalid path or reversed range | S-02 |
| Workbench · B/V | Check original file | Valid, blank, wrong folder, invalid path or reversed range | S-02 |
| Workbench · B/V | Search query | Required, optional, outside scope or invalid | S-02, S-10 |
| Workbench · B/V | Search within folder | Required, optional, outside scope or invalid | S-02, S-10 |
| Workbench · B/V | Symbol name | Required, optional, outside scope or invalid | S-02, S-10 |
| Workbench · B/V | Indexed file path | Required, optional, outside scope or invalid | S-02, S-10 |
| Workbench · B/V | First line | Required, optional, outside scope or invalid | S-02, S-10 |
| Workbench · B/V | Last line | Required, optional, outside scope or invalid | S-02, S-10 |
| Workbench · B/V | Evidence answer | Loading, complete, partial, failed, retried, changed scope | R-03, S-13 |
| Workbench · B/V | Follow related evidence | Loading, complete, partial, failed, retried, changed scope | R-03, S-13 |
| Workbench · B/V | Next page | Loading, complete, partial, failed, retried, changed scope | R-03, S-13 |
| Workbench · B/V | Technical details | Loading, complete, partial, failed, retried, changed scope | R-03, S-13 |
| Workbench · B/V | Retry | Loading, complete, partial, failed, retried, changed scope | R-03, S-13 |
| Workbench · B/V | Check citation | Known citation, mismatch, unavailable revision | S-06 |
| Workbench · B/V | Passage to check | Known citation, mismatch, unavailable revision | S-06 |
| Workbench · B/V | Verification result | Known citation, mismatch, unavailable revision | S-06 |
| Workbench · B/V | Impact and agent facts | Known change, missing path, no coverage, partial results | S-13 |
| Workbench · B/V | Changed files or diff | Known change, missing path, no coverage, partial results | S-13 |
| Workbench · B/V | Related locations | Known change, missing path, no coverage, partial results | S-13 |
| Workbench · B/V | Candidate tests | Known change, missing path, no coverage, partial results | S-13 |
| Workbench · B/V | Evidence · Copy shown results | Known change, missing path, no coverage, partial results | S-13 |
| Workbench · B/V | Export result | Known change, missing path, no coverage, partial results | S-13 |
| Workbench · B/V | View selected evidence | On, off, empty or populated | R-01 |
| Workbench · B/V | Context tab | On, off, empty or populated | R-01 |
| Workbench · B/V | Context inclusion | On, off, empty or populated | R-01 |
| Workbench · B/V | Item details | Original, shortened, invalid range, restored | R-01, R-02 |
| Workbench · B/V | Edit excerpt | Original, shortened, invalid range, restored | R-01, R-02 |
| Workbench · B/V | Keep selection | Original, shortened, invalid range, restored | R-01, R-02 |
| Workbench · B/V | Restore original | Original, shortened, invalid range, restored | R-01, R-02 |
| Workbench · B/V | Remove item | Present, removed, full list, evicted, restored | R-01, R-02 |
| Workbench · B/V | Restore item | Present, removed, full list, evicted, restored | R-01, R-02 |
| Workbench · B/V | Forget removed items | Present, removed, full list, evicted, restored | R-01, R-02 |
| Workbench · B/V | Budget | Below limit, too large, fits again | R-02 |
| Workbench · B/V | Item sizes | Below limit, too large, fits again | R-02 |
| Workbench · B/V | Attachment limit warning | Below limit, too large, fits again | R-02 |
| Workbench · B/V | Pin / unpin | None, one or several, earlier search replaced | R-04 |
| Workbench · B/V | Open pinned source | None, one or several, earlier search replaced | R-04 |
| Workbench · B/V | Brief | None, one or several, earlier search replaced | R-04 |
| Workbench · B/V | Conflicts | Neither, first, both, cleared | R-04 |
| Workbench · B/V | First source | Neither, first, both, cleared | R-04 |
| Workbench · B/V | Second source | Neither, first, both, cleared | R-04 |
| Workbench · B/V | Clear selection | Neither, first, both, cleared | R-04 |
| Workbench · B/V | Agent | Checking, installed, missing, signed out, unverified, refreshed | M-06 |
| Workbench · B/V | Refresh agents | Checking, installed, missing, signed out, unverified, refreshed | M-06, A-09 |
| Workbench · B/V | Destination and billing | Checking, installed, missing, signed out, unverified, refreshed | M-06 |
| Workbench · B/V | Agent conversation | Expanded, collapsed, draft retained | A-14 |
| Workbench · B/V | Conversation tab | Expanded, collapsed, draft retained | A-14 |
| Workbench · B/V | Message | Expanded, collapsed, draft retained | A-14 |
| Workbench · B/V | Working folder | One or several choices, unavailable or changed | A-14, M-07 |
| Workbench · B/V | Can read | One or several choices, unavailable or changed | A-14, M-07 |
| Workbench · B/V | Can write | One or several choices, unavailable or changed | A-14, M-07 |
| Workbench · B/V | Permission | Supported, unavailable, inherited or overridden | A-04, A-05, A-06, A-10 |
| Workbench · B/V | Read only | Supported, unavailable, inherited or overridden | A-04, A-05, A-06, A-10 |
| Workbench · B/V | Ask before editing | Supported, unavailable, inherited or overridden | A-04, A-05, A-06, A-10 |
| Workbench · B/V | Edit automatically | Supported, unavailable, inherited or overridden | A-04, A-05, A-06, A-10 |
| Workbench · B/V | Full access | Supported, unavailable, inherited or overridden | A-04, A-05, A-06, A-10 |
| Workbench · B/V | Instructions and saved permission | Saved, cleared, acknowledged, revoked | A-10, G-14 |
| Workbench · B/V | Save level | Saved, cleared, acknowledged, revoked | A-10, G-14 |
| Workbench · B/V | Clear level | Saved, cleared, acknowledged, revoked | A-10, G-14 |
| Workbench · B/V | Full access warning and acknowledgement | Saved, cleared, acknowledged, revoked | A-10, G-14 |
| Workbench · B/V | Base instruction | Base on or off, selected, cleared, preview changed | A-14 |
| Workbench · B/V | Activity skill | Base on or off, selected, cleared, preview changed | A-14 |
| Workbench · B/V | Suggested evidence | Base on or off, selected, cleared, preview changed | A-14 |
| Workbench · B/V | Use draft | Base on or off, selected, cleared, preview changed | A-14 |
| Workbench · B/V | Earlier messages | Empty, included, excluded, restored | A-02, A-14 |
| Workbench · B/V | History selection | Empty, included, excluded, restored | A-02, A-14 |
| Workbench · B/V | Allow sub-agents guidance | Not supported or owner unavailable, route to terminal | A-08 |
| Workbench · B/V | Preview outgoing turn | Blank, preparing, ready, stale, refused, refreshed | M-07, A-14 |
| Workbench · B/V | Review evidence | Blank, preparing, ready, stale, refused, refreshed | M-07, A-14 |
| Workbench · B/V | Review instructions | Blank, preparing, ready, stale, refused, refreshed | M-07, A-14 |
| Workbench · B/V | Recipient and scope | Blank, preparing, ready, stale, refused, refreshed | M-07, A-14 |
| Workbench · B/V | Send | Blank, preparing, ready, stale, refused, refreshed | M-07, A-14 |
| Workbench · B/V | Send confirmation | Quick second click, one process and Activity turn, outcome unknown, reconnect without resend | U-05, A-01, A-14 |
| Workbench · B/V | Delivery status | Repeated click, outcome unknown, reconnect without resend | U-05, A-14 |
| Workbench · B/V | Live reply | Waiting, streaming, complete, no supporting evidence | A-01, A-03 |
| Workbench · B/V | Open answer citation | Waiting, streaming, complete, no supporting evidence | A-01, A-03 |
| Workbench · B/V | Permission question | Question pending, approved or refused, settled | A-04, A-05 |
| Workbench · B/V | Proposed edit | Question pending, approved or refused, settled | A-04, A-05 |
| Workbench · B/V | Approve | Question pending, approved or refused, settled | A-04, A-05 |
| Workbench · B/V | Refuse | Question pending, approved or refused, settled | A-04, A-05 |
| Workbench · B/V | Stop | Running, previous project still stoppable after switch, stopping, stopped, detached and reopened | A-07, A-20 |
| Workbench · B/V | Live turn status | Running, browser identifies previous scope, VS Code asks before switching without a confirmed stop, stopped or reopened | A-07, A-20 |
| Workbench · B/V | Folder selection | Live versus saved, complete, gaps, older events | R-06, M-08 |
| Workbench · B/V | Find recorded sessions | Live versus saved, complete, gaps, older events | R-06, M-08 |
| Workbench · B/V | Recorded sessions | Live versus saved, complete, gaps, older events | R-06, M-08 |
| Workbench · B/V | Load more activity | Live versus saved, complete, gaps, older events | R-06, M-08 |
| Workbench · B/V | Copy shown events | Live versus saved, complete, gaps, older events | R-06, M-08 |
| Workbench · B/V | Observed file changes | Live versus saved, complete, gaps, older events | R-06, M-08 |
| Workbench · B/V | Recorded tests | Live versus saved, complete, gaps, older events | R-06, A-21 |
| Workbench · B/V | Record title | Loading, empty, selected, out of scope or missing | R-04, A-21 |
| Workbench · B/V | Filter titles on this page | Loading, empty, selected, out of scope or missing | R-04, R-08 |
| Workbench · B/V | Record type | Loading, empty, selected, out of scope or missing | R-04, R-08 |
| Workbench · B/V | Saved under | Loading, empty, selected, out of scope or missing | R-04, R-08 |
| Workbench · B/V | Retention | Loading, empty, selected, out of scope or missing | R-04, R-08 |
| Workbench · B/V | Back to first page | Loading, empty, selected, out of scope or missing | R-04, R-08 |
| Workbench · B/V | Records · Copy shown results | Loading, empty, selected, out of scope or missing | R-04, R-08 |
| Workbench · B/V | Record details | Loading, empty, selected, out of scope or missing | R-04, R-08 |
| Workbench · B/V | New decision | Incomplete, ready, cancelled, saved, reopened | R-04, R-09 |
| Workbench · B/V | New review | Incomplete, ready, cancelled, saved, reopened | R-04, R-09 |
| Workbench · B/V | Subject | Incomplete, ready, cancelled, saved, reopened | R-04, R-09 |
| Workbench · B/V | Author | Incomplete, ready, cancelled, saved, reopened | R-04, R-09 |
| Workbench · B/V | Basis | Incomplete, ready, cancelled, saved, reopened | R-04, R-09 |
| Workbench · B/V | Save review | Incomplete, ready, cancelled, saved, reopened | R-04, R-09 |
| Workbench · B/V | Architect recommendation | Recommendation with sources, unresolved decision | W-01 |
| Workbench · B/V | Review a change against its evidence | Patch available or no eligible reply | W-02, R-09 |
| Workbench · B/V | Check a recorded run’s result | Observed result, assertion only, omitted evidence | W-03, R-09 |
| Workbench · B/V | Output worksheet | Observed result, assertion only, omitted evidence | W-03, R-09 |
| Workbench · B/V | Wording review | Unsupported assertion, revised draft with source | W-04 |
| Workbench · B/V | Review a witnessed test case | Wrong fixture, wrong executable, both verified | R-10 |
| Workbench · V | Expected executable SHA-256 | Wrong fixture, wrong executable, both verified | R-10 |
| Workbench · V | Expected fixture SHA-256 | Wrong fixture, wrong executable, both verified | R-10 |
| Workbench · B/V | Sign-off | Wrong fixture, wrong executable, both verified | R-10 |
| Workbench · B/V | Export record | Partial selection, citation omitted, copy, cancel, save | R-05 |
| Workbench · B/V | Export scope | Partial selection, citation omitted, copy, cancel, save | R-05 |
| Workbench · B/V | Filter exported rows | Partial selection, citation omitted, copy, cancel, save | R-05 |
| Workbench · B/V | Review record export | Partial selection, citation omitted, copy, cancel, save | R-05 |
| Workbench · B/V | Copy export | Partial selection, citation omitted, copy, cancel, save | R-05 |
| Workbench · B/V | Save / download | Partial selection, citation omitted, copy, cancel, save | R-05 |
| Workbench · B/V | Import records | Supported, duplicate, wrong type, oversized, cancelled or applied | R-05, R-11 |
| Workbench · B/V | Choose file | Supported, duplicate, wrong type, oversized, cancelled or applied | R-05, R-11 |
| Workbench · B/V | Import preview | Supported, duplicate, wrong type, oversized, cancelled or applied | R-05, R-11 |
| Workbench · B/V | Apply import | Supported, duplicate, wrong type, oversized, cancelled or applied | R-05, R-11 |
| Workbench · B/V | Import receipt | Supported, duplicate, wrong type, oversized, cancelled or applied | R-05, R-11 |
| Workbench · B/V | Saved searches and workflow guides | New, saved, rerun, stale, removed | R-11 |
| Workbench · B/V | Run saved search | New, saved, rerun, stale, removed | R-11 |
| Workbench · B/V | Investigate a bug | New, saved, rerun, stale, removed | R-11 |
| Workbench · B/V | Trace an API contract | New, saved, rerun, stale, removed | R-11 |
| Workbench · B/V | Explain a component | New, saved, rerun, stale, removed | R-11 |
| Workbench · B/V | Review removal | New, saved, rerun, stale, removed | R-11 |
| Workbench · B/V | Help search | No project, search, no topics, article, follow and return | G-10, G-12 |
| Workbench · B/V | Help chat | Selected, API billing warning, missing API key or scope refused, preview only | G-10 |
| Workbench · B/V | Guide selection | No project, search, no topics, article, follow and return | G-10, G-12 |
| Workbench · B/V | Related guides | No project, search, no topics, article, follow and return | G-10, G-12 |
| Workbench · B/V | Copy command | No project, search, no topics, article, follow and return | G-10, G-12 |
| Workbench · B/V | Report a problem | Blank, preview only, discard | G-11 |
| Workbench · B/V | Report type | Blank, flagged, preview, edit and discard | G-11 |
| Workbench · B/V | Title | Blank, flagged, preview, edit and discard | G-11 |
| Workbench · B/V | Details | Blank, flagged, preview, edit and discard | G-11 |
| Workbench · B/V | Include diagnostics | Blank, flagged, preview, edit and discard | G-11 |
| Workbench · B/V | Preview issue | Blank, flagged, preview, edit and discard | G-11 |
| Workbench · B/V | Request issue confirmation | Public confirmation, uncertain posting and resubmission | No publication authority |
| Workbench · B/V | Submit issue | Public confirmation, uncertain posting and resubmission | No publication authority |
| Workbench · B/V | Appearance | Dark, light, zoomed and narrow | U-01, U-03 |
| Workbench · B/V | Panel sizing | Dark, light, zoomed and narrow | U-01, U-03 |
| Workbench · B/V | Focus order and keyboard activation | Keyboard only, focus restored | U-02 |
| Workbench · B/V | Progress indicators | Loading, slow, service down, restored with draft | U-04, G-06 |
| Workbench · B/V | Inline errors and recovery | Loading, slow, service down, restored with draft | U-04, G-06 |
| Workbench · B/V | Offline Send | Local results available, external route down and restored | U-06 |
| Workbench · B/V | Reopened session | After sign-in, one service and no AIRK window, console or taskbar button before reopening, retained selection | U-07 |
| Workbench · B | Copy helper command | No helper, running, disconnected, wrong project, rechecked | C-03, M-06 |
| Workbench · B | Setup · Check again | No helper, running, disconnected, wrong project, rechecked | C-03, M-06 |
| Workbench · B | Browser event stream | No helper, running, disconnected, wrong project, rechecked | C-03, M-06 |
| Workbench · B | Installation links from Management | New tab, retained draft, back to project | G-01 |
| Workbench · B | Session gate | Signed out elsewhere, expired, stale link, lost acknowledgement | G-09 |
| Workbench · B | Pending output and unsent draft | Signed out elsewhere, expired, stale link, lost acknowledgement | G-09 |
| Workbench · B/V | Search inside this file | Selected file or whole project, more available | S-03, S-04 |
| Workbench · B/V | Search whole project | Selected file or whole project, more available | S-03, S-04 |
| Workbench · B/V | More files | Selected file or whole project, more available | S-03, S-04 |
| Workbench · B/V | Load more folders | Selected file or whole project, more available | S-03, S-04 |
| Workbench · B/V | Copy source location | Inspecting, copy denied, closed and focus restored | M-04, S-05 |
| Workbench · B/V | Close source | Inspecting, copy denied, closed and focus restored | M-04, S-05 |
| Workbench · B/V | Escape in passage | Inspecting, copy denied, closed and focus restored | M-04, S-05 |
| Workbench · B/V | Relative paths | Paths or diff, known, unknown, paged | S-13 |
| Workbench · B/V | Git unified diff | Paths or diff, known, unknown, paged | S-13 |
| Workbench · B/V | Load more changed files | Paths or diff, known, unknown, paged | S-13 |
| Workbench · B/V | References to the symbol | Paths or diff, known, unknown, paged | S-13 |
| Workbench · B/V | References from the symbol | Paths or diff, known, unknown, paged | S-13 |
| Workbench · B/V | Show relationship candidates | Paths or diff, known, unknown, paged | S-13 |
| Workbench · B/V | Load more facts | Paths or diff, known, unknown, paged | S-13 |
| Workbench · B/V | Raw result | Complete, subset, clipboard denied, exported | S-13 |
| Workbench · B/V | Copy selected row JSON | Complete, subset, clipboard denied, exported | S-13 |
| Workbench · B/V | Copy shown results manually | Complete, subset, clipboard denied, exported | S-13 |
| Workbench · B/V | Use complete result | Complete, subset, clipboard denied, exported | S-13 |
| Workbench · B/V | Copy complete Review Markdown | Complete, subset, clipboard denied, exported | S-13 |
| Workbench · B/V | Export complete Review Markdown | Complete, subset, clipboard denied, exported | S-13 |
| Workbench · B/V | Compare two options and record a decision | New, reviewed, dismissed or saved | R-04 |
| Workbench · B/V | Find saved decisions | New, reviewed, dismissed or saved | R-04 |
| Workbench · B/V | Review documentation wording | New, reviewed, dismissed or saved | R-04 |
| Workbench · B/V | Close review | New, reviewed, dismissed or saved | R-04 |
| Workbench · B/V | Load more records | Current page, filtered, subset, selected, exported | R-04, R-05 |
| Workbench · B/V | Close record | Current page, filtered, subset, selected, exported | R-04, R-05 |
| Workbench · B/V | Select rows | Current page, filtered, subset, selected, exported | R-04, R-05 |
| Workbench · B/V | Select all shown | Current page, filtered, subset, selected, exported | R-04, R-05 |
| Workbench · B/V | Prepare export | Current page, filtered, subset, selected, exported | R-04, R-05 |
| Workbench · B/V | Export selected types | Current page, filtered, subset, selected, exported | R-04, R-05 |
| Workbench · B/V | Download record | Current page, filtered, subset, selected, exported | R-04, R-05 |
| Workbench · B/V | Save search | Available, paged, conflicting, previewed, applied or cancelled | R-11 |
| Workbench · B/V | Save workflow guide | Available, paged, conflicting, previewed, applied or cancelled | R-11 |
| Workbench · B/V | List saved recipes | Available, paged, conflicting, previewed, applied or cancelled | R-11 |
| Workbench · B/V | More saved recipes | Available, paged, conflicting, previewed, applied or cancelled | R-11 |
| Workbench · B/V | Preview workflow guide | Available, paged, conflicting, previewed, applied or cancelled | R-11 |
| Workbench · B/V | Run reviewed guide | Available, paged, conflicting, previewed, applied or cancelled | R-11 |
| Workbench · B/V | Run reviewed plan | Available, paged, conflicting, previewed, applied or cancelled | R-11 |
| Workbench · B/V | Keep recipe | Available, paged, conflicting, previewed, applied or cancelled | R-11 |
| Workbench · B/V | Remove saved recipe | Available, paged, conflicting, previewed, applied or cancelled | R-11 |
| Workbench · B/V | Import reviewed items | Available, paged, conflicting, previewed, applied or cancelled | R-11 |
| Workbench · B/V | Reopen guide | Available, paged, conflicting, previewed, applied or cancelled | R-11 |
| Workbench · B/V | Exact title | Preview, revised, discarded | G-11 |
| Workbench · B/V | Exact issue body | Preview, revised, discarded | G-11 |
| Workbench · B/V | Copy issue text | Preview, revised, discarded | G-11 |
| Workbench · B/V | Open a new feedback form | Preview, revised, discarded | G-11 |
| Workbench · B/V | Show earlier lines | First page, previous or following lines, end of file | S-03 |
| Workbench · B/V | Show more lines | First page, previous or following lines, end of file | S-03 |
| Workbench · B/V | Add lines | First page, previous or following lines, end of file | S-03 |
| Workbench · B/V | Search cited folder | Mismatch, repeat in original folder, return | S-06 |
| Workbench · B/V | Back to Evidence | Mismatch, repeat in original folder, return | S-06 |
| Workbench · B/V | Add impact result to context | Eligible result, added, refused | S-13 |
| Workbench · B/V | Check turn status | Live, detached, unknown delivery or recovered | A-14 |
| Workbench · B/V | Open context file | Current, unavailable, returned | R-01 |
| Workbench · B/V | Find evidence | Current, unavailable, returned | R-01 |
| Workbench · B/V | Back to Search | Current, unavailable, returned | R-01 |
| Workbench · B | Command+K | Mac browser shortcut with search available | U-02 |
| Workbench · B | code/symbols | Picker handoff, selected indexed folder, no target | S-02, G-02 |
| Workbench · B | code/references | Picker handoff, selected indexed folder, no target | S-02, G-02 |
| Workbench · B | code/outline | Picker handoff, selected indexed folder, no target | S-02, G-02 |
| Workbench · B | docs/facts | Picker handoff, selected indexed folder, no target | S-02, G-02 |
| Workbench · B | evidence/inspector | Picker handoff, selected indexed folder, no target | S-02, G-02 |
| Workbench · B | evidence/checker | Picker handoff, selected indexed folder, no target | S-02, G-02 |
| Workbench · B | review/changes | Saved guided route, empty or selected project | S-13, G-02 |
| Workbench · B | review/impact | Saved guided route, empty or selected project | S-13, G-02 |
| Workbench · B | review/tests | Saved guided route, empty or selected project | S-13, G-02 |
| Workbench · B | Fact kind | Exact or broad, valid or invalid inputs | S-02 |
| Workbench · B | Exact name | Exact or broad, valid or invalid inputs | S-02 |
| Workbench · B | Fact result limit | Exact or broad, valid or invalid inputs | S-02 |
| Workbench · B | Report or citations | Current, mismatched or missing source | S-06 |
| Workbench · B | Use current setting | Current, mismatched or missing source | S-06 |
| Workbench · B | Report checks | Current, mismatched or missing source | S-06 |
| Workbench · B | Require matching saved files | Current, mismatched or missing source | S-06 |
| Workbench · B | Skip checks | Current, mismatched or missing source | S-06 |
| Workbench · B | Copy complete guided run Markdown | Complete, partial, copy denied or export cancelled | S-13 |
| Workbench · B | Export complete guided run Markdown | Complete, partial, copy denied or export cancelled | S-13 |

## Management

| Surface | Control | State | Scenario ID or reason |
| --- | --- | --- | --- |
| Management · B/V | Overview | Loading, current, failed, reopened | G-01 |
| Management · B/V | Projects | Loading, current, failed, reopened | G-01 |
| Management · B/V | Indexes and sources | Loading, current, failed, reopened | G-01 |
| Management · B/V | Jobs and logs | Loading, current, failed, reopened | G-01 |
| Management · B/V | Service and recovery | Loading, current, failed, reopened | G-01 |
| Management · B/V | Agents | Loading, current, failed, reopened | G-01 |
| Management · B/V | Settings | Loading, current, failed, reopened | G-01 |
| Management · B/V | Open Workbench | Loading, current, failed, reopened | G-01 |
| Management · B/V | Help | Loading, current, failed, reopened | G-01 |
| Management · B/V | Setup checklist | First run, incomplete, ready, expanded, hidden | M-02, G-01 |
| Management · B/V | Show setup | First run, incomplete, ready, expanded, hidden | M-02, G-01 |
| Management · B/V | Service status | First run, incomplete, ready, expanded, hidden | M-02, G-01 |
| Management · B/V | Indexes summary | First run, incomplete, ready, expanded, hidden | M-02, G-01 |
| Management · B/V | Indexing activity | First run, incomplete, ready, expanded, hidden | M-02, G-01 |
| Management · B/V | Check progress | First run, incomplete, ready, expanded, hidden | M-02, G-01 |
| Management · B/V | Overview details | First run, incomplete, ready, expanded, hidden | M-02, G-01 |
| Management · B/V | Project selection | Empty, current, one or several members | G-04 |
| Management · B/V | Refresh projects | Empty, current, one or several members | G-04 |
| Management · B/V | Create project | Empty, current, one or several members | G-04 |
| Management · B/V | Project name | Empty, current, one or several members | G-04 |
| Management · B/V | Member indexes | Empty, current, one or several members | G-04 |
| Management · B/V | Member status | Empty, current, one or several members | G-04 |
| Management · B/V | Add index | Eligible, existing, removed or cancelled | G-04, S-11 |
| Management · B/V | Select member roots | Eligible, existing, removed or cancelled | G-04, S-11 |
| Management · B/V | Review membership | Eligible, existing, removed or cancelled | G-04, S-11 |
| Management · B/V | Remove member | Eligible, existing, removed or cancelled | G-04, S-11 |
| Management · B/V | Project settings | Invalid name, reviewed, cancelled or confirmed | G-04 |
| Management · B/V | Review rename | Invalid name, reviewed, cancelled or confirmed | G-04 |
| Management · B/V | Review deletion | Invalid name, reviewed, cancelled or confirmed | G-04 |
| Management · B/V | Confirm project name | Invalid name, reviewed, cancelled or confirmed | G-04 |
| Management · B/V | Index list | Empty, checking, partial, ready, no match | M-02, G-03 |
| Management · B/V | Filter indexes | Empty, checking, partial, ready, no match | M-02, G-03 |
| Management · B/V | Refresh indexes | Empty, checking, partial, ready, no match | M-02, G-03 |
| Management · B/V | Index detail | Empty, checking, partial, ready, no match | M-02, G-03 |
| Management · B/V | Back to indexes | Empty, checking, partial, ready, no match | M-02, G-03 |
| Management · B/V | Add a folder | Empty, valid, missing, already indexed, overlap refused | M-02, G-03 |
| Management · B/V | Folder path | Empty, valid, missing, already indexed, overlap refused | M-02, G-03 |
| Management · B/V | Browse | Empty, valid, missing, already indexed, overlap refused | M-02, G-03 |
| Management · B/V | Parent folder | Empty, valid, missing, already indexed, overlap refused | M-02, G-03 |
| Management · B/V | Choose folder | Empty, valid, missing, already indexed, overlap refused | M-02, G-03 |
| Management · B/V | Index name | Empty, valid, missing, already indexed, overlap refused | M-02, G-03 |
| Management · B/V | File rules | Empty, valid, missing, already indexed, overlap refused | M-02, G-03 |
| Management · B/V | Review setup | Draft, changed, cancelled, applying, accepted, pending or failed | M-02, G-03 |
| Management · B/V | Confirm setup | Draft, changed, cancelled, applying, accepted, pending or failed | M-02, G-03 |
| Management · B/V | Setup receipt | Draft, changed, cancelled, applying, accepted, pending or failed | M-02, G-03 |
| Management · B/V | Setup · Check again | Draft, changed, cancelled, applying, accepted, pending or failed | M-02, G-03 |
| Management · B/V | Files indexed | Scanning, published, vectors building, verified, stopped or failed | M-03, G-05 |
| Management · B/V | Vector coverage | Scanning, published, vectors building, verified, stopped or failed | M-03, G-05 |
| Management · B/V | Watching status | Scanning, published, vectors building, verified, stopped or failed | M-03, G-05 |
| Management · B/V | Indexing job | Scanning, published, vectors building, verified, stopped or failed | M-03, G-05 |
| Management · B/V | View jobs | Scanning, published, vectors building, verified, stopped or failed | M-03, G-05 |
| Management · B/V | Projects using this index | Already searchable or unattached | G-03, G-04 |
| Management · B/V | Make this folder searchable | Already searchable or unattached | G-03, G-04 |
| Management · B/V | Sources | Primary, additional, pending, conflict, recovered | G-03 |
| Management · B/V | Add source | Primary, additional, pending, conflict, recovered | G-03 |
| Management · B/V | Remove source | Primary, additional, pending, conflict, recovered | G-03 |
| Management · B/V | Review source change | Primary, additional, pending, conflict, recovered | G-03 |
| Management · B/V | Pending source request | Primary, additional, pending, conflict, recovered | G-03 |
| Management · B/V | Included folders | Included, excluded, stale rules, failed update, resumed | G-03 |
| Management · B/V | Excluded paths | Included, excluded, stale rules, failed update, resumed | G-03 |
| Management · B/V | Review policy | Included, excluded, stale rules, failed update, resumed | G-03 |
| Management · B/V | Policy status | Included, excluded, stale rules, failed update, resumed | G-03 |
| Management · B/V | Resume policy change | Included, excluded, stale rules, failed update, resumed | G-03 |
| Management · B/V | Index settings | On, off, pending, confirmed or failed | G-03 |
| Management · B/V | Pause / resume indexing | On, off, pending, confirmed or failed | G-03 |
| Management · B/V | Start / stop watching | On, off, pending, confirmed or failed | G-03 |
| Management · B/V | Meaning-based search | On, off, pending, confirmed or failed | G-03 |
| Management · B/V | Update the index | On, off, pending, confirmed or failed | G-03 |
| Management · B/V | Rename index | Draft name, invalid, accepted or declined | G-03 |
| Management · B/V | Review index rename | Draft name, invalid, accepted or declined | G-03 |
| Management · B/V | Advanced | Reviewed, blocked, cancelled, retiring, settled | G-03, I-03 |
| Management · B/V | Rebuild | Reviewed, blocked, cancelled, retiring, settled | G-03, I-03 |
| Management · B/V | Retirement evidence | Reviewed, blocked, cancelled, retiring, settled | G-03, I-03 |
| Management · B/V | Remove index | Reviewed, blocked, cancelled, retiring, settled | G-03, I-03 |
| Management · B/V | Confirm retirement | Reviewed, blocked, cancelled, retiring, settled | G-03, I-03 |
| Management · B/V | Jobs | None, queued, active, completed, failed, cancelled | G-05 |
| Management · B/V | Jobs · Check again | None, queued, active, completed, failed, cancelled | G-05 |
| Management · B/V | Job detail | None, queued, active, completed, failed, cancelled | G-05 |
| Management · B/V | Job progress | None, queued, active, completed, failed, cancelled | G-05 |
| Management · B/V | Cancel job | None, queued, active, completed, failed, cancelled | G-05 |
| Management · B/V | Retry job | None, queued, active, completed, failed, cancelled | G-05 |
| Management · B/V | Pause or resume an index | No selection, current, paused, loading | G-05 |
| Management · B/V | Reload indexes | No selection, current, paused, loading | G-05 |
| Management · B/V | Events | Empty, filtered, older entries, pending outcome | G-05 |
| Management · B/V | Requests | Empty, filtered, older entries, pending outcome | G-05 |
| Management · B/V | Logs | Empty, filtered, older entries, pending outcome | G-05 |
| Management · B/V | Usage | Empty, filtered, older entries, pending outcome | G-05 |
| Management · B/V | Recent service logs | Empty, filtered, older entries, pending outcome | G-05 |
| Management · B/V | Check folder logs | Empty, filtered, older entries, pending outcome | G-05 |
| Management · B/V | Project and job filter | Empty, filtered, older entries, pending outcome | G-05 |
| Management · B/V | Usage report | Empty, filtered, older entries, pending outcome | G-05 |
| Management · B/V | Check service | Running, stopped, disconnected or reconnected | G-06, G-13 |
| Management · B/V | Stop the service | Running, stopped, disconnected or reconnected | G-06, G-13 |
| Management · B/V | Review recovery options | Running, stopped, disconnected or reconnected | G-06, G-13 |
| Management · B/V | Restart guidance | Running, stopped, disconnected or reconnected | G-06, G-13 |
| Management · B/V | Reconnect | Running, stopped, disconnected or reconnected | G-06, G-13 |
| Management · B/V | Refresh resources | Observed, unavailable, changed, rejected | G-13 |
| Management · B/V | Request concurrency | Observed, unavailable, changed, rejected | G-13 |
| Management · B/V | Review resource settings where enabled | Observed, unavailable, changed, rejected | G-13 |
| Management · B/V | Check index workers | Observed, unavailable, changed, rejected | G-13 |
| Management · B/V | Start AIRK when I sign in | Enabled, disabled, unavailable, restored. Owner checks whole desktop, taskbar and one service after sign-in with startup enabled | G-13, U-07 |
| Management · B/V | Review startup change | Enabled, disabled, unavailable, restored | G-13, U-07 |
| Management · B/V | Storage | Empty, selected, stale inventory, review cancelled | G-13 |
| Management · B/V | Storage inventory | Empty, selected, stale inventory, review cancelled | G-13 |
| Management · B/V | Purge plan | Empty, selected, stale inventory, review cancelled | G-13 |
| Management · B/V | Clean up the cache | Review files and cancel without deletion | G-13 |
| Management · B/V | Clean up closed logs | Review closed files in isolated installation | G-13 |
| Management · B/V | Remove reviewed files | Confirm closed logs only, compare folder and active log | G-13 |
| Management · B/V | Verification | Not checked, planned, loading, partial or finished | G-13 |
| Management · B/V | Create plan | Not checked, planned, loading, partial or finished | G-13 |
| Management · B/V | Plan items | Not checked, planned, loading, partial or finished | G-13 |
| Management · B/V | Review checks | Not checked, planned, loading, partial or finished | G-13 |
| Management · B/V | Verification result | Not checked, planned, loading, partial or finished | G-13 |
| Management · B/V | Find installed agents | Installed, not found, no sign-in probe, refresh | G-14 |
| Management · B/V | Connection status | Installed, not found, no sign-in probe, refresh | G-14 |
| Management · B/V | Sign-in guidance | Installed, not found, no sign-in probe, refresh | G-14 |
| Management · B/V | Agent profiles | Installed, not found, no sign-in probe, refresh | G-14 |
| Management · B/V | Local agent connection | Ready, unavailable, copied or failed | G-14 |
| Management · B/V | Copy endpoint | Ready, unavailable, copied or failed | G-14 |
| Management · B/V | Refresh endpoint | Ready, unavailable, copied or failed | G-14 |
| Management · B/V | Manual setup | Ready, unavailable, copied or failed | G-14 |
| Management · B/V | Agent settings | Read-only handoff, changed locally, stale review | G-08, G-14 |
| Management · B/V | Permission default | Read-only handoff, changed locally, stale review | G-08, G-14 |
| Management · B/V | Skills and permissions | Read-only handoff, changed locally, stale review | G-08, G-14 |
| Management · B/V | Folder defaults | No default, saved, changed, invalid, restored | G-07 |
| Management · B/V | Folder browser | No default, saved, changed, invalid, restored | G-07 |
| Management · B/V | Project checkbox | No default, saved, changed, invalid, restored | G-07 |
| Management · B/V | Index checkbox | No default, saved, changed, invalid, restored | G-07 |
| Management · B/V | Review folder default | No default, saved, changed, invalid, restored | G-07 |
| Management · B/V | Save default | No default, saved, changed, invalid, restored | G-07 |
| Management · B/V | Record settings | Browser read-only handoff, editor change, outdated review, restored | R-07 |
| Management · B/V | Capture level | Browser read-only handoff, editor change, outdated review, restored | R-07 |
| Management · B/V | Record class | Browser read-only handoff, editor change, outdated review, restored | R-07 |
| Management · B/V | Retention period | Browser read-only handoff, editor change, outdated review, restored | R-07 |
| Management · B/V | Keep until removed | Browser read-only handoff, editor change, outdated review, restored | R-07 |
| Management · B/V | Access and full text disclosure | Browser read-only handoff, editor change, outdated review, restored | R-07 |
| Management · B/V | Review settings | Browser read-only handoff, editor change, outdated review, restored | R-07 |
| Management · B/V | Saved searches and workflow guides | Guide handoff, unavailable, returned | R-05, R-11 |
| Management · B/V | Local scoring status | Available, off, not ready, rechecked | S-08, G-07 |
| Management · B/V | Search reranking | Available, off, not ready, rechecked | S-08, G-07 |
| Management · B/V | Screen context | Available, off, not ready, rechecked | S-08, G-07 |
| Management · B/V | Review setting | Available, off, not ready, rechecked | S-08, G-07 |
| Management · B/V | Guides | Search, open, copy, return to action | G-10, G-12 |
| Management · B/V | Topic links | Search, open, copy, return to action | G-10, G-12 |
| Management · B/V | Command examples | Search, open, copy, return to action | G-10, G-12 |
| Management · B/V | Report a problem | Blank, preview only, discard | G-11 |
| Management · B | overview | From command, deep link, Back and reload | G-02 |
| Management · B | index-library | From command, deep link, Back and reload | G-02 |
| Management · B | activity | From command, deep link, Back and reload | G-02 |
| Management · B | agents | From command, deep link, Back and reload | G-02 |
| Management · B | storage | From command, deep link, Back and reload | G-02 |
| Management · B | recovery | From command, deep link, Back and reload | G-02 |
| Management · B | service | From command, deep link, Back and reload | G-02 |
| Management · B | logs | From command, deep link, Back and reload | G-02 |
| Management · B | usage | From command, deep link, Back and reload | G-02 |
| Management · B | records | From command, deep link, Back and reload | G-02 |
| Management · B | scoring | From command, deep link, Back and reload | G-02 |
| Management · B | search | From command, deep link, Back and reload | G-02 |
| Management · B | help | From command, deep link, Back and reload | G-02 |
| Management · B | Projects route | Via link, including return to the starting project | G-02 |
| Management · B | Agent settings route | Via link, including return to the starting project | G-02 |
| Management · B | Back to project | Via link, including return to the starting project | G-02 |
| Management · B | Saved path | Supplied, incompatible, missing or refused | G-02 |
| Management · B | Prefilled folder | Supplied, incompatible, missing or refused | G-02 |
| Management · B | Index detail link | Supplied, incompatible, missing or refused | G-02 |
| Management · B | Project link | Supplied, incompatible, missing or refused | G-02 |
| Management · B | Invalid page message | Supplied, incompatible, missing or refused | G-02 |
| Management · B | Sign out | Current, expired, revoked, lost reply | G-09 |
| Management · B | Session status | Current, expired, revoked, lost reply | G-09 |
| Management · B | Fresh entry guidance | Current, expired, revoked, lost reply | G-09 |
| Management · B | Service event stream | First event, resumed stream, disconnected | G-01, G-09 |
| Management · B | workspace-switching | Direct route, back and reload | G-01 |
| Management · B | agent-settings | Direct route, back and reload | G-01 |
| Management · B | View original job | Active, previous attempt, no matching logs | G-05 |
| Management · B | View job logs | Active, previous attempt, no matching logs | G-05 |
| Management · B | Clear job filter | Active, previous attempt, no matching logs | G-05 |
| Management · B | Check paused folders | Active, previous attempt, no matching logs | G-05 |
| Management · B | Next requests | First, middle, end or empty | G-05 |
| Management · B | Previous requests | First, middle, end or empty | G-05 |
| Management · B | Show usage | No measurements, partial, measured, exportable | G-05 |
| Management · B | Estimated context savings | No measurements, partial, measured, exportable | G-05 |
| Management · B | Measured activity | No measurements, partial, measured, exportable | G-05 |
| Management · B | Additional usage measurements | No measurements, partial, measured, exportable | G-05 |
| Management · B | CSV | No measurements, partial, measured, exportable | G-05 |
| Management · B | Markdown | No measurements, partial, measured, exportable | G-05 |
| Management · B | Check local models | Loading, unavailable or installed | G-03 |
| Management · B | View rebuild options | Loading, unavailable or installed | G-03 |
| Management · B | Check original request | No change, pending, stale, reviewed, cancelled | G-03 |
| Management · B | Edit sources | No change, pending, stale, reviewed, cancelled | G-03 |
| Management · B | Only this path | No change, pending, stale, reviewed, cancelled | G-03 |
| Management · B | Folder and its contents | No change, pending, stale, reviewed, cancelled | G-03 |
| Management · B | Remove exclusion | No change, pending, stale, reviewed, cancelled | G-03 |
| Management · B | Refresh policy | No change, pending, stale, reviewed, cancelled | G-03 |
| Management · B | Show more indexes | One page, next page, selection retained | G-04 |
| Management · B | Show more projects | One page, next page, selection retained | G-04 |
| Management · B | Add another source folder | Primary or additional, edited or withdrawn | M-02 |
| Management · B | Change the setup | Primary or additional, edited or withdrawn | M-02 |
| Management · B | Prepare plan | Draft, reviewed, expired, settled | G-13 |
| Management · B | Review verification plan | Draft, reviewed, expired, settled | G-13 |
| Management · B | Run verification | Draft, reviewed, expired, settled | G-13 |
| Management · B | Check plan | Draft, reviewed, expired, settled | G-13 |
| Management · B | Folder browser Tab / Shift+Tab | Dialog open, trapped focus, restored focus | U-02 |
| Management · B | Folder browser Escape | Dialog open, trapped focus, restored focus | U-02 |
| Management · B/V | 90 days | Temporary fixture only, selected class and revision | R-07 |
| Management · B/V | Until removed | Temporary fixture only, selected class and revision | R-07 |
| Management · B/V | Access by other local programs | Temporary fixture only, selected class and revision | R-07 |
| Management · B/V | Review access | Temporary fixture only, selected class and revision | R-07 |
| Management · B/V | Browse saved run activity | First page, later page, scan limit, session gone | R-06, R-07 |
| Management · B/V | Recording folder | First page, later page, scan limit, session gone | R-06, R-07 |
| Management · B/V | Check saved sessions | First page, later page, scan limit, session gone | R-06, R-07 |
| Management · B/V | Saved session | First page, later page, scan limit, session gone | R-06, R-07 |
| Management · B/V | Read activity | First page, later page, scan limit, session gone | R-06, R-07 |
| Management · B/V | Read saved events | First page, later page, scan limit, session gone | R-06, R-07 |
| Management · B/V | Load more sessions | First page, later page, scan limit, session gone | R-06, R-07 |
| Management · B/V | Review session removal | Fixture session, cancellation, confirmation, uncertain result | R-07 |
| Management · B/V | Cancel session removal | Fixture session, cancellation, confirmation, uncertain result | R-07 |
| Management · B/V | Remove saved activity | Fixture session, cancellation, confirmation, uncertain result | R-07 |
| Management · B/V | Agent profile section | Effective or inherited, edited, stale, invalid, cancelled | G-14 |
| Management · B/V | Unsaved setting changes | Effective or inherited, edited, stale, invalid, cancelled | G-14 |
| Management · B/V | Review default permission | Effective or inherited, edited, stale, invalid, cancelled | G-14 |
| Management · B/V | Apply changes | Effective or inherited, edited, stale, invalid, cancelled | G-14 |
| Management · B/V | Confirm remove section | Effective or inherited, edited, stale, invalid, cancelled | G-14 |
| Management · B/V | Confirm restore all | Effective or inherited, edited, stale, invalid, cancelled | G-14 |
| Management · B/V | Getting started | Before setup, online or offline, no results | G-10, G-12 |
| Management · B/V | Common problems | Before setup, online or offline, no results | G-10, G-12 |
| Management · B/V | Browse by topic | Before setup, online or offline, no results | G-10, G-12 |
| Management · B/V | Read offline Help | Before setup, online or offline, no results | G-10, G-12 |
| Management · B/V | Related topics | Before setup, online or offline, no results | G-10, G-12 |
| Management · B/V | Workbench roles | Before setup, online or offline, no results | G-10, G-12 |

## VS Code

| Surface | Control | State | Scenario ID or reason |
| --- | --- | --- | --- |
| VS Code | Status bar | Absent service, stopped, disconnected, incompatible, trusted or restricted | V-01, V-02 |
| VS Code | Setup walkthrough | Absent service, stopped, disconnected, incompatible, trusted or restricted | V-01, V-02 |
| VS Code | Activity Bar | Absent service, stopped, disconnected, incompatible, trusted or restricted | V-01, V-02 |
| VS Code | Setup actions | Absent service, stopped, disconnected, incompatible, trusted or restricted | V-01, V-02 |
| VS Code | Extension output | Absent service, stopped, disconnected, incompatible, trusted or restricted | V-01, V-02 |
| VS Code | Walkthrough service step | Incomplete, service checked, folder indexed, agent connected | V-01, M-02 |
| VS Code | Index step | Incomplete, service checked, folder indexed, agent connected | V-01, M-02 |
| VS Code | Optional connection step | Incomplete, service checked, folder indexed, agent connected | V-01, M-02 |
| VS Code | Window project choice | No folder, one folder, multi-root, untrusted, changed | V-02 |
| VS Code | Review window scope | No folder, one folder, multi-root, untrusted, changed | V-02 |
| VS Code | Workspace Trust notice | No folder, one folder, multi-root, untrusted, changed | V-02 |
| VS Code | Window restoration | Same or different project, reload mid-read or turn, upgrade | V-04 |
| VS Code | Command registration | Same or different project, reload mid-read or turn, upgrade | V-04 |
| VS Code | Sidebar view | Moved, split, narrow, closed, high contrast | V-05, U-03 |
| VS Code | Workbench editor | Moved, split, narrow, closed, high contrast | V-05, U-03 |
| VS Code | Management editor | Moved, split, narrow, closed, high contrast | V-05, U-03 |
| VS Code | airk.runtime.nativeExecution | Enabled, disabled, restored | V-06 |
| VS Code | airk.mcp.registrationEnabled | Enabled, disabled, restored | V-06 |
| VS Code | airk.appearance | Light, dark and restored | V-06 |
| VS Code | airk.mcp.responseMode | Terse, full, reload and restore | V-06 |
| VS Code | Editor context menu | No selection, selected phrase, wrong scope | S-07 |
| VS Code | Client choice | Private baseline, reviewed, cancelled, applied, uncertain, refused | A-11, A-13 |
| VS Code | Workspace folder | Private baseline, reviewed, cancelled, applied, uncertain, refused | A-11, A-13 |
| VS Code | Connect | Private baseline, reviewed, cancelled, applied, uncertain, refused | A-11, A-13 |
| VS Code | Remove connection | Private baseline, reviewed, cancelled, applied, uncertain, refused | A-11, A-13 |
| VS Code | Copy recovery path | Private baseline, reviewed, cancelled, applied, uncertain, refused | A-11, A-13 |
| VS Code | Recording hooks | Private baseline, reviewed, cancelled, applied, uncertain, refused | A-11, A-13 |
| VS Code | Connection list | Connected, missing, manual, repair review | G-14, A-11 |
| VS Code | Repair | Connected, missing, manual, repair review | G-14, A-11 |
| VS Code | Manual instructions | Connected, missing, manual, repair review | G-14, A-11 |
| VS Code | MCP controls | Connected, missing, manual, repair review | G-14, A-11 |
| VS Code | Sessions | Connected, missing, manual, repair review | G-14, A-11 |
| VS Code | Recording silence | Connected, missing, manual, repair review | G-14, A-11 |
| VS Code | Check skills and permissions | Absent, installed, modified, removal or recovery | G-08 |
| VS Code | Review install | Absent, installed, modified, removal or recovery | G-08 |
| VS Code | Review update | Absent, installed, modified, removal or recovery | G-08 |
| VS Code | Review remove | Absent, installed, modified, removal or recovery | G-08 |
| VS Code | Restore skill | Absent, installed, modified, removal or recovery | G-08 |
| VS Code | Revoke Full access acknowledgement | Saved, overridden, revoked | A-10, G-14 |
| VS Code | Native Save record dialog | Pending, delayed, saved or cancelled | R-05 |
| VS Code · command | Open Management in Browser (`airk.openAdmin`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Start AIRK Service (`airk.serviceStart`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Install AIRK Service (`airk.downloadService`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | AIRK Service Installation Instructions (`airk.installationInstructions`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Review Setup Attempt (`airk.reviewSetupAttempt`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Show Setup (`airk.showSetup`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Check for AIRK Service Again (`airk.checkAgain`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Connect / Reconnect Service (`airk.serviceConnect`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Enable Native Execution (`airk.enableNativeExecution`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Manage Workspace Trust (`airk.manageWorkspaceTrust`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Show Extension Output (`airk.showExtensionOutput`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Connect Coding Agent… (`airk.setupAgent`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Repair Agent Connections… (`airk.reconnectAgents`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | VS Code / Copilot MCP Controls (`airk.manageVscodeMcp`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Read and Export Workbench Records (`airk.workbench2.exportRecords`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Open Workbench (`airk.workbench2.open`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Feedback and Issue Reporting (`airk.feedback`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Open Management (`airk.management2.open`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Review Changes and Agent Facts (`airk.management2.impact`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Manage Indexes and Sources (`airk.management2.indexes`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Manage Jobs and Logs (`airk.management2.jobs`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Manage Service and Recovery (`airk.management2.service`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Choose Folders for This Window (`airk.management2.workspace`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Open Agents (`airk.management2.agents`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Manage Record Settings (`airk.management2.records`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Local Scoring Status (`airk.management2.scoring`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Open Help (`airk.management2.help`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code · command | Search Selection in Workbench (`airk.workbench2.searchSelection`) | Palette or contextual entry, eligible and unavailable | V-03 |
| VS Code | Walkthrough trust and execution step | Untrusted, execution off, eligible | V-01 |
| VS Code | Walkthrough search step | Search attempted, completed | V-01, S-07 |
| VS Code | Check recording hooks | Present, absent, changed, repair reviewed | G-14 |
| VS Code | Enable activity recording | Present, absent, changed, repair reviewed | G-14 |
| VS Code | Repair activity recording | Present, absent, changed, repair reviewed | G-14 |
| VS Code | Disable activity recording | Present, absent, changed, repair reviewed | G-14 |
| VS Code | Silence workspace activity recording | Available, blocked, restored | G-14 |
| VS Code | Child limits | Read-only or reviewable, original values retained | G-14, A-08 |
| VS Code | Tool settings | Read-only or reviewable, original values retained | G-14, A-08 |
| VS Code | Review this window’s search folders | Workspace project, this window, global, invalid selection | V-02 |
| VS Code | Apply to this window | Workspace project, this window, global, invalid selection | V-02 |
| VS Code | Save this folder as the default scope | Workspace project, this window, global, invalid selection | V-02 |
| VS Code | GitHub Copilot in this window | Registered, manually configured, unavailable or refreshed | G-14 |
| VS Code | Other agents | Registered, manually configured, unavailable or refreshed | G-14 |
| VS Code | Connection details | Registered, manually configured, unavailable or refreshed | G-14 |
| VS Code | Check connections again | Registered, manually configured, unavailable or refreshed | G-14 |
| VS Code | Choose folders from setup | Setup incomplete, selected, returned | V-02 |
| VS Code | Next setup step | Setup incomplete, selected, returned | V-02 |
| VS Code | Leave pending file open | Left view while checking or preparing, late response | V-04 |
| VS Code | Leave pending preview | Left view while checking or preparing, late response | V-04 |
| VS Code | Dismiss passage problem | Read failed, dismissed, retry after recovery | S-12 |
| VS Code | Close notice | Read failed, dismissed, retry after recovery | S-12 |

## Terminal

| Surface | Control | State | Scenario ID or reason |
| --- | --- | --- | --- |
| Terminal | Project picker | No project, invalid number, one, several, all readable members without defaults, saved defaults, empty project | T-06 |
| Terminal | Membership and coverage | No project, invalid number, one, several, all readable members without defaults, saved defaults, empty project | T-06 |
| Terminal | Working folder | No project, invalid number, one, several, all readable members without defaults, saved defaults, empty project | T-06 |
| Terminal | F1 Actions | Idle, filtered, selected action, invalid selection, back | T-01 |
| Terminal | All commands | Idle, filtered, selected action, invalid selection, back | T-01 |
| Terminal | Command filter | Idle, filtered, selected action, invalid selection, back | T-01 |
| Terminal | Up / Down | Idle, filtered, selected action, invalid selection, back | T-01 |
| Terminal | Enter | Idle, filtered, selected action, invalid selection, back | T-01 |
| Terminal | Backspace | Editable, cleared, new line, draft preserved | T-01 |
| Terminal | Esc | Editable, cleared, new line, draft preserved | T-01 |
| Terminal | Shift+Enter | Editable, cleared, new line, draft preserved | T-01 |
| Terminal | Typed slash command | Editable, cleared, new line, draft preserved | T-01 |
| Terminal | Plain draft | Editable, cleared, new line, draft preserved | T-01 |
| Terminal | Right-click paste | Short burst, multiline paste, command in paste, explicit confirmation | T-02 |
| Terminal | Ctrl+V | Short burst, multiline paste, command in paste, explicit confirmation | T-02 |
| Terminal | Enter after paste | Short burst, multiline paste, command in paste, explicit confirmation | T-02 |
| Terminal | F2 | Short burst, multiline paste, command in paste, explicit confirmation | T-02 |
| Terminal | F3 | Formatted or raw, scrolling and resizing | T-01 |
| Terminal | Page Up / Page Down | Formatted or raw, scrolling and resizing | T-01 |
| Terminal | Home / End | Formatted or raw, scrolling and resizing | T-01 |
| Terminal | F4 Add folder | New folder, setup failed, published, return with draft | T-01 |
| Terminal | /index-setup | New folder, setup failed, published, return with draft | T-01 |
| Terminal | F5 | Fresh preview, changed, refused, confirmed | M-07 |
| Terminal | F6 | Fresh preview, changed, refused, confirmed | M-07 |
| Terminal | F2 confirmation | Fresh preview, changed, refused, confirmed twice with one start and one recorded turn | M-07, A-01, U-05 |
| Terminal | Close console window | During stand-in output, no session processes left | T-03 |
| Terminal | /preview | Fresh preview, changed, refused, confirmed | M-07 |
| Terminal | /send | Fresh preview, changed, refused, confirmed | M-07 |
| Terminal | /permission | Pending question, selected, accepted or denied | A-04, A-05 |
| Terminal | F2 permission answer | Pending question, selected, accepted or denied | A-04, A-05 |
| Terminal | Ctrl+C | Active, idle twice, disconnected | T-03 |
| Terminal | F8 | Active, idle twice, disconnected | T-03 |
| Terminal | /stop | Active, idle twice, disconnected | T-03 |
| Terminal | Ctrl+Q | Idle and exiting | T-01 |
| Terminal | F10 | Idle and exiting | T-01 |
| Terminal | /exit | Idle and exiting | T-01 |
| Terminal | Resize | Narrow, wide, scrolled, running | T-04 |
| Terminal | Live output | Narrow, wide, scrolled, running | T-04 |
| Terminal | /activity | Narrow, wide, scrolled, running | T-04 |
| Terminal | /turn-activity | Current, saved, more, no recording | T-04, R-06 |
| Terminal | /trail | Current, saved, more, no recording | T-04, R-06 |
| Terminal | /search | Empty, literal, natural language, overlong, failed | M-04, S-10 |
| Terminal | /excerpt | Empty, literal, natural language, overlong, failed | M-04, S-10 |
| Terminal | /more | Another page, exhausted, changed query | S-04 |
| Terminal | /find | Valid target, invalid target, no matches, incomplete | S-02, S-13 |
| Terminal | /read-document | Valid target, invalid target, no matches, incomplete | S-02, S-13 |
| Terminal | /impact | Valid target, invalid target, no matches, incomplete | S-02, S-13 |
| Terminal | /related | Valid target, invalid target, no matches, incomplete | S-02, S-13 |
| Terminal | /map | Valid target, invalid target, no matches, incomplete | S-02, S-13 |
| Terminal | /tests | Valid target, invalid target, no matches, incomplete | S-02, S-13 |
| Terminal | /export | New file, existing file refused | S-13 |
| Terminal | /evidence | Inspect, add from screen or result, duplicate, full | R-01, R-02 |
| Terminal | /evidence add | Inspect, add from screen or result, duplicate, full | R-01, R-02 |
| Terminal | /evidence pin | Inspect, add from screen or result, duplicate, full | R-01, R-02 |
| Terminal | /evidence remove | Inspect, add from screen or result, duplicate, full | R-01, R-02 |
| Terminal | /evidence restore | Inspect, add from screen or result, duplicate, full | R-01, R-02 |
| Terminal | /evidence forget | Inspect, add from screen or result, duplicate, full | R-01, R-02 |
| Terminal | /evidence trim | Unique text, repeated text, valid or invalid byte range | T-01 |
| Terminal | /evidence original | Unique text, repeated text, valid or invalid byte range | T-01 |
| Terminal | /draft | Set, show, replace, stale preview | A-14 |
| Terminal | /context on / off | Set, show, replace, stale preview | A-14 |
| Terminal | /context list | Set, show, replace, stale preview | A-14 |
| Terminal | /context budget | Set, show, replace, stale preview | A-14 |
| Terminal | /context add | Set, show, replace, stale preview | A-14 |
| Terminal | /context pin / unpin | Eligible or invalid ID, excerpt or original | R-01 |
| Terminal | /context remove / restore | Eligible or invalid ID, excerpt or original | R-01 |
| Terminal | /context original | Eligible or invalid ID, excerpt or original | R-01 |
| Terminal | /context trim | Eligible or invalid ID, excerpt or original | R-01 |
| Terminal | /context edit | Eligible or invalid ID, excerpt or original | R-01 |
| Terminal | /history list | Selected, excluded, undone, invalid entry | A-14 |
| Terminal | /history add | Selected, excluded, undone, invalid entry | A-14 |
| Terminal | /history keep | Selected, excluded, undone, invalid entry | A-14 |
| Terminal | /history exclude | Selected, excluded, undone, invalid entry | A-14 |
| Terminal | /history undo | Selected, excluded, undone, invalid entry | A-14 |
| Terminal | /skill list | No skill, selected, changed, cleared | A-14 |
| Terminal | /skill show | No skill, selected, changed, cleared | A-14 |
| Terminal | /skill select | No skill, selected, changed, cleared | A-14 |
| Terminal | /skill base | No skill, selected, changed, cleared | A-14 |
| Terminal | /skill set | No skill, selected, changed, cleared | A-14 |
| Terminal | /skill clear | No skill, selected, changed, cleared | A-14 |
| Terminal | /clients | No client, signed out, unverified, selected | T-05, M-06 |
| Terminal | /client | No client, signed out, unverified, selected | T-05, M-06 |
| Terminal | /skills install | Private home, list, review, refused, recovery | G-08 |
| Terminal | /skills update | Private home, list, review, refused, recovery | G-08 |
| Terminal | /skills remove | Private home, list, review, refused, recovery | G-08 |
| Terminal | /skills restore | Private home, list, review, refused, recovery | G-08 |
| Terminal | /mode | Full, auto, ask, inherited, read-only, unsupported | G-14, A-10 |
| Terminal | /mode save | Full, auto, ask, inherited, read-only, unsupported | G-14, A-10 |
| Terminal | /mode clear | Full, auto, ask, inherited, read-only, unsupported | G-14, A-10 |
| Terminal | /mode acknowledge | Full, auto, ask, inherited, read-only, unsupported | G-14, A-10 |
| Terminal | /mode revoke | Full, auto, ask, inherited, read-only, unsupported | G-14, A-10 |
| Terminal | /subagents | Live Copilot owner, writable, on, off, unavailable | A-08 |
| Terminal | /stop child | Live Copilot owner, writable, on, off, unavailable | No child stop scheduled. A-08 checks admission only |
| Terminal | /retry | Agent feedback, fresh review, disconnected | A-14 |
| Terminal | /records | List, continuation, selected, wrong record kind | R-04 |
| Terminal | /record | List, continuation, selected, wrong record kind | R-04 |
| Terminal | /review reopen | List, continuation, selected, wrong record kind | R-04 |
| Terminal | /review note | List, continuation, selected, wrong record kind | R-04 |
| Terminal | /review citation | List, continuation, selected, wrong record kind | R-04 |
| Terminal | /review new | Approval, patch, hold, wording, missing inputs | R-04 |
| Terminal | /review subject | Approval, patch, hold, wording, missing inputs | R-04 |
| Terminal | /review first | Approval, patch, hold, wording, missing inputs | R-04 |
| Terminal | /review second | Approval, patch, hold, wording, missing inputs | R-04 |
| Terminal | /review basis | Approval, patch, hold, wording, missing inputs | R-04 |
| Terminal | /review author | Approval, patch, hold, wording, missing inputs | R-04 |
| Terminal | /review save | Approval, patch, hold, wording, missing inputs | R-04 |
| Terminal | /review confirm | Approval, patch, hold, wording, missing inputs | R-04 |
| Terminal | /transfer | Transfer preview or host guidance | R-05 |
| Terminal | /case open | Prepared, mismatch, candidate verified, accepted, reopened | R-10 |
| Terminal | /case check | Prepared, mismatch, candidate verified, accepted, reopened | R-10 |
| Terminal | /case accept | Prepared, mismatch, candidate verified, accepted, reopened | R-10 |
| Terminal | /case reopen | Prepared, mismatch, candidate verified, accepted, reopened | R-10 |
| Terminal | /case note | Prepared, mismatch, candidate verified, accepted, reopened | R-10 |
| Terminal | /case receipt | Prepared, mismatch, candidate verified, accepted, reopened | R-10 |
| Terminal | /worksheet | Present, absent, contradictory excerpts | W-03 |
| Terminal | /scoring | Status, on, off, screen context on or off | S-08 |
| Terminal | /help | Question, no matches, read-only preview without Send | G-10 |
| Terminal | /help-chat | Question, no matches, read-only preview without Send | G-10 |
| Terminal | /feedback | Preview only, discard | G-11 |
| Terminal | --web helper messages | Temporary host ready, already open, busy or stopped | C-03 |
| Terminal | Interactive input required | Redirected diagnostics or noninteractive input | C-02 |
| Terminal | Picker setup command | Empty, newly added, invalid, refreshed | T-01, T-06 |
| Terminal | refresh | Empty, newly added, invalid, refreshed | T-01, T-06 |
| Terminal | Copilot trust guidance | Missing folder trust, startup unverified, already trusted | T-01, A-08 |
| Terminal | --output json | Console with separate event stream | C-02, T-04 |

## Setup

| Surface | Control | State | Scenario ID or reason |
| --- | --- | --- | --- |
| Setup · Windows | Welcome | Fresh install, accepted or declined, Next disabled or enabled | M-01 |
| Setup · Windows | License text | Fresh install, accepted or declined, Next disabled or enabled | M-01 |
| Setup · Windows | I accept the agreement | Fresh install, accepted or declined, Next disabled or enabled | M-01 |
| Setup · Windows | I do not accept | Fresh install, accepted or declined, Next disabled or enabled | M-01 |
| Setup · Windows | Next | Fresh install, accepted or declined, Next disabled or enabled | M-01 |
| Setup · Windows | Back | Fresh install, accepted or declined, Next disabled or enabled | M-01 |
| Setup · Windows | Install · Cancel | Fresh install, accepted or declined, Next disabled or enabled | M-01 |
| Setup · Windows | Program location | New installation, repair or upgrade, existing roots | M-01, I-01 |
| Setup · Windows | AIRK data locations · index data and service state | Default or custom folder | M-01, I-11 |
| Setup · Windows | AIRK data locations · cache and logs | Default or custom folder | M-01, I-11 |
| Setup · Windows | /DATA | Custom index data and service state folder | I-11 |
| Setup · Windows | /CACHE | Custom cache and log folder | I-11 |
| Setup · Windows | Checking AIRK data locations | Wait for folder validation | M-01, I-11 |
| Setup · Windows | Data location refusal | Change folder, update extension or close VS Code and retry | I-11 |
| Setup · Windows | Review the installation plan | New installation, repair or upgrade, existing roots | M-01, I-01 |
| Setup · Windows | Ready to install | New installation, repair or upgrade, existing roots | M-01, I-01 |
| Setup · Windows | Install | New installation, repair or upgrade, existing roots | M-01, I-01 |
| Setup · Windows | Install · Progress | New installation, repair or upgrade, existing roots | M-01, I-01 |
| Setup · Windows | Earlier AIRK installations | Conflicting older install, checkbox clear or ticked | I-11 |
| Setup · Windows | Acknowledge data loss | Conflicting older install, checkbox clear or ticked | I-11 |
| Setup · Windows | CLI shortcut | Automatic, occupied, custom, blank, conflicting options | I-11 |
| Setup · Windows | /CLIALIAS | Automatic, occupied, custom, blank, conflicting options | I-11 |
| Setup · Windows | /NOCLIALIAS | Automatic, occupied, custom, blank, conflicting options | I-11 |
| Setup · Windows | /AUTOCLIALIAS | Automatic, occupied, custom, blank, conflicting options | I-11 |
| Setup · Windows | Finish | Started, startup failed, guidance, checked or unchecked | M-01, I-01 |
| Setup · Windows | Open Management | Started, startup failed, guidance, checked or unchecked | M-01, I-01 |
| Setup · Windows | Start menu Management shortcut | One after install or upgrade, opens Overview and leaves no console, absent after either removal | M-01, I-01, I-02, I-03 |
| Setup · Windows | PATH advice | Started, startup failed, guidance, checked or unchecked | M-01, I-01 |
| Setup · Windows | /VERYSILENT | Attended and silent upgrade | I-01 |
| Setup · Windows | /SUPPRESSMSGBOXES | Attended and silent upgrade | I-01 |
| Setup · Windows | /NORESTART | Attended and silent upgrade | I-01 |
| Setup · Windows | /LOG | Attended and silent upgrade | I-01 |
| Setup · Windows | Downgrade message | Older over newer, refused | I-12 |
| Setup · Windows | Setup needs recovery | Interrupted upgrade, retained request and recovery instructions | I-01 |
| Setup · Windows | /AIRKOPERATION | Resume exact original upgrade or removal, no overrides | I-01, I-02 |
| Setup · Windows | /AIRKRECOVERYIMAGE | Resume interrupted removal with matching original uninstaller and data file | I-02 |
| Setup · Windows | Uninstall entry | Installed apps, warning, decline, proceed, cancel | I-02 |
| Setup · Windows | Initial Yes / No | Installed apps, warning, decline, proceed, cancel | I-02 |
| Setup · Windows | Keep my indexes and settings | Installed apps, warning, decline, proceed, cancel | I-02 |
| Setup · Windows | Removal · Cancel | Installed apps, warning, decline, proceed, cancel | I-02 |
| Setup · Windows | Close | Installed apps, warning, decline, proceed, cancel | I-02 |
| Setup · Windows | Uninstall button | Keep or purge, complete, refused, partial cleanup | I-02, I-03 |
| Setup · Windows | Removal · Progress | Keep or purge, complete, refused, partial cleanup | I-02, I-03 |
| Setup · Windows | Open full report | Keep or purge, complete, refused, partial cleanup | I-02, I-03 |
| Setup · Windows | OK | Keep or purge, complete, refused, partial cleanup | I-02, I-03 |
| Setup · Windows | Remove everything | Loss warning, external data refusal, confirmed removal | I-03 |
| Setup · Windows | /PURGE | Loss warning, external data refusal, confirmed removal | I-03 |
| Setup · Windows | /ACKNOWLEDGE-RESET | Loss warning, external data refusal, confirmed removal | I-03 |
| Setup · Windows | Portable ZIP | Fresh extraction, verified setup, invalid path | I-06 |
| Setup · Windows | Portable setup | Fresh extraction, verified setup, invalid path | I-06 |
| Setup · Windows | Portable receipt | Fresh extraction, verified setup, invalid path | I-06 |
| Setup · Linux/macOS | Install script | Fresh, upgrade, same version, launch deferred | I-04, I-07 |
| Setup · Linux/macOS | Installation plan | Fresh, upgrade, same version, launch deferred | I-04, I-07 |
| Setup · Linux/macOS | --no-start | Fresh, upgrade, same version, launch deferred | I-04, I-07 |
| Setup · Linux/macOS | Finish and PATH instructions | Fresh, upgrade, same version, launch deferred | I-04, I-07 |
| Setup · Linux/macOS | Explicit service start | Fresh, upgrade, same version, launch deferred | I-04, I-07 |
| Setup · Linux/macOS | --cli-alias | Automatic, occupied, custom or disabled shortcut | I-11 |
| Setup · Linux/macOS | --no-cli-alias | Automatic, occupied, custom or disabled shortcut | I-11 |
| Setup · Linux/macOS | --program-dir | Default, custom or incompatible root choice | I-11 |
| Setup · Linux/macOS | --data-dir | Default, custom or incompatible root choice | I-11 |
| Setup · Linux/macOS | --state-dir | Default, custom or incompatible root choice | I-11 |
| Setup · Linux/macOS | --cache-dir | Default, custom or incompatible root choice | I-11 |
| Setup · Linux/macOS | --logs-dir | Default, custom or incompatible root choice | I-11 |
| Setup · Linux/macOS | Reset disclosure | Interactive, declined, unattended without consent | I-11 |
| Setup · Linux/macOS | --silent / --yes | Interactive, declined, unattended without consent | I-11 |
| Setup · Linux/macOS | --acknowledge-reset | Interactive, declined, unattended without consent | I-11 |
| Setup · Linux/macOS | Recovery command | Interrupted, pending, resumed, conflicting overrides | I-08 |
| Setup · Linux/macOS | --resume | Interrupted, pending, resumed, conflicting overrides | I-08 |
| Setup · Linux/macOS | --no-login-startup | Enabled, disabled, ignored upgrade flag, next login | I-09, I-10 |
| Setup · Linux/macOS | Login registration | Enabled, disabled, ignored upgrade flag, next login | I-09, I-10 |
| Setup · Linux/macOS | Post-install directions | First search and browser or terminal entry | I-05 |
| Setup · Linux/macOS | airk service uninstall --yes --purge-indexes | Final removal of disposable installation and indexes, sources retained | I-04 |
| Setup · Linux/macOS | Linux --help | Recognized or invalid option | I-04 |

## CLI

| Surface | Control | State | Scenario ID or reason |
| --- | --- | --- | --- |
| CLI | `airk --help` | Entry, examples and missing command | C-01 |
| CLI | `airk admin` | Group help and unknown subcommand | C-02 |
| CLI | `airk admin url` | Valid and invalid input, reply and error · --runtime-dir --page --for-folder --show-index | C-02 |
| CLI | `airk agents` | Group help and unknown subcommand | C-02 |
| CLI | `airk agents connect` | Disposable settings review and refusal only · --runtime-dir --client --user --project-folder --server-key --scope --client-executable | C-02, G-14 |
| CLI | `airk agents endpoint` | Valid and invalid input, reply and error · --runtime-dir | C-02 |
| CLI | `airk agents hooks` | Disposable settings review and refusal only · --runtime-dir --client --development | C-02, G-14 |
| CLI | `airk agents list` | Valid and invalid input, reply and error · --runtime-dir --project-folder --no-user | C-02 |
| CLI | `airk agents manual` | Valid and invalid input, reply and error · --runtime-dir --client --user --project-folder --server-key | C-02 |
| CLI | `airk agents remove` | Disposable settings review and refusal only · --runtime-dir --connection-id --entry --project-folder --no-user | C-02, G-14 |
| CLI | `airk agents repair` | Disposable settings review and refusal only · --runtime-dir --connection-id --project-folder --no-user --client-executable | C-02, G-14 |
| CLI | `airk agents sessions` | Valid and invalid input, reply and error · --runtime-dir --after --clear --session --review | C-02 |
| CLI | `airk agents silence` | Disposable settings review and refusal only · --runtime-dir --remove | C-02, G-14 |
| CLI | `airk agents skills` | Disposable settings review and refusal only · --agent --skill --expected-revision | C-02, G-14 |
| CLI | `airk case` | Group help and unknown subcommand | C-02 |
| CLI | `airk case run` | Prepared witnessed fixture and invalid case | C-02, R-10 |
| CLI | `airk case show` | Prepared witnessed fixture and invalid case | C-02, R-10 |
| CLI | `airk citation` | Group help and unknown subcommand | C-02 |
| CLI | `airk citation open` | Verified, mismatching or unavailable · --revision --known-hash --start-line --end-line | S-06, C-02 |
| CLI | `airk citation snapshot` | Verified, mismatching or unavailable · --path --known-hash | S-06, C-02 |
| CLI | `airk citation verify` | Verified, mismatching or unavailable · --revision --known-hash --require-match | S-06, C-02 |
| CLI | `airk code-facts` | Valid and invalid input, reply and error · --verification --verification-max-sources --verification-max-bytes --verification-deadline-ms --name-match --include-count --compact --cursor --symbol-key --name --kind --language --path-prefix --path --start-line --end-line --minimal --limit --max-bytes | C-02 |
| CLI | `airk configure` | Valid and invalid input, reply and error · --file --stdin | C-02 |
| CLI | `airk context` | Valid scope, invalid input, no match or limited reply · --verification --verification-max-sources --verification-max-bytes --verification-deadline-ms --revision --if-evidence --follow-moves --known-hash --artifact-id --before --after --max-bytes | C-02, S-01 |
| CLI | `airk facts` | Valid scope, invalid input, no match or limited reply · --verification --verification-max-sources --verification-max-bytes --verification-deadline-ms --compact --cursor --document-key --name --kind --limit --max-bytes | C-02, S-01 |
| CLI | `airk feedback` | Preview and cancel only | G-11 |
| CLI | `airk files` | Valid scope, invalid input, no match or limited reply · --verification --verification-max-sources --verification-max-bytes --verification-deadline-ms --cursor --limit --max-bytes | C-02, S-01 |
| CLI | `airk find` | Valid scope, invalid input, no match or limited reply · --kind --path --limit --detail | C-02, S-01 |
| CLI | `airk folders` | Valid and invalid input, reply and error · --hidden --after --runtime-dir | C-02 |
| CLI | `airk help` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk hook` | Installed callback, observed through scheduled client | A-11, A-12 |
| CLI | `airk imports` | Valid and invalid input, reply and error · --verification --verification-max-sources --verification-max-bytes --verification-deadline-ms --compact --cursor | C-02 |
| CLI | `airk index` | Group help and unknown subcommand · --full | C-02 |
| CLI | `airk index pause` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk index resume` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk index status` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk index watch` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk info` | Valid scope, invalid input, no match or limited reply · --include-profile-families --verification --verification-max-sources --verification-max-bytes --verification-deadline-ms --revision --if-evidence --follow-moves --known-hash --artifact-id | C-02, S-01 |
| CLI | `airk init` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk inspect` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk jobs` | Group help and unknown subcommand | C-02 |
| CLI | `airk jobs cancel` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk jobs get` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk jobs retry` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk library` | Group help and unknown subcommand | C-02 |
| CLI | `airk library change` | Fixture catalog, valid and invalid selectors or review · --operation --yes --confirm --runtime-dir | C-02 |
| CLI | `airk library describe` | Fixture catalog, valid and invalid selectors or review · --text --clear --yes --confirm --runtime-dir | C-02 |
| CLI | `airk library list` | Fixture catalog, valid and invalid selectors or review · --kind --after --revision --limit --max-bytes --all --runtime-dir | C-02 |
| CLI | `airk library rename` | Fixture catalog, valid and invalid selectors or review · --name --yes --confirm --runtime-dir | C-02 |
| CLI | `airk library retire` | Fixture catalog, valid and invalid selectors or review · --yes --confirm --runtime-dir | C-02 |
| CLI | `airk library set-create` | Fixture catalog, valid and invalid selectors or review · --name --yes --confirm --runtime-dir | C-02 |
| CLI | `airk library set-delete` | Fixture catalog, valid and invalid selectors or review · --yes --confirm --runtime-dir | C-02 |
| CLI | `airk library set-rename` | Fixture catalog, valid and invalid selectors or review · --name --yes --confirm --runtime-dir | C-02 |
| CLI | `airk library setup` | Fixture catalog, valid and invalid selectors or review · --name --index-collection --additional --watch --revision --apply --runtime-dir | C-02 |
| CLI | `airk library setup-apply` | Fixture catalog, valid and invalid selectors or review · --draft-file --runtime-dir | C-02 |
| CLI | `airk library show` | Fixture catalog, valid and invalid selectors or review · --revision --runtime-dir | C-02 |
| CLI | `airk map` | Valid and invalid input, reply and error · --focus | C-02 |
| CLI | `airk model-catalog` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk open` | Local page, SSH or no display refused with `admin_no_local_desktop` · --path --page --for-folder --show-index | G-02, I-04, I-05 |
| CLI | `airk outline` | Valid scope, invalid input, no match or limited reply · --verification --verification-max-sources --verification-max-bytes --verification-deadline-ms --cursor --compact --revision --if-evidence --follow-moves --known-hash --artifact-id --limit --max-bytes | C-02, S-01 |
| CLI | `airk parse` | Valid and invalid input, reply and error · --verification --verification-max-sources --verification-max-bytes --verification-deadline-ms --execute --request --path-prefix | C-02 |
| CLI | `airk progress` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk project` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk projects` | Valid and invalid input, reply and error · --runtime-dir | C-02 |
| CLI | `airk read` | Valid scope, invalid input, no match or limited reply · --verification --verification-max-sources --verification-max-bytes --verification-deadline-ms --revision --if-evidence --follow-moves --known-hash --artifact-id --start-line --end-line --max-bytes | C-02, S-01 |
| CLI | `airk read-document` | Valid scope, invalid input, no match or limited reply · --document-index --section --page --sheet --range --phrase --detail --continuation | C-02, S-01 |
| CLI | `airk records` | Group help and unknown subcommand | C-02 |
| CLI | `airk records list` | Valid and invalid input, reply and error · --class --retention --limit --max-bytes --cursor | C-02 |
| CLI | `airk records read` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk records settings` | Group help and unknown subcommand | C-02 |
| CLI | `airk records settings disclosure` | Valid and invalid input, reply and error · --full-text | C-02 |
| CLI | `airk records settings set` | Valid and invalid input, reply and error · --expected-revision --capture --retention | C-02 |
| CLI | `airk records show` | Valid and invalid input, reply and error · --limit --max-bytes | C-02 |
| CLI | `airk records trace` | Valid and invalid input, reply and error · --limit --max-bytes --cursor | C-02 |
| CLI | `airk refs` | Valid scope, invalid input, no match or limited reply · --verification --verification-max-sources --verification-max-bytes --verification-deadline-ms --language --evidence-kind --exclude-path-prefix --cursor --order --include-files --include-count --path-prefix --limit --max-bytes | C-02, S-01 |
| CLI | `airk related` | Valid and invalid input, reply and error · --change --purpose --deadline-ms --detail | C-02 |
| CLI | `airk relationships` | Valid and invalid input, reply and error · --verification --verification-max-sources --verification-max-bytes --verification-deadline-ms --direction --kind --path-prefix --hops --limit --max-bytes | C-02 |
| CLI | `airk result` | Group help and unknown subcommand | C-02 |
| CLI | `airk result export` | Group help and unknown subcommand | C-02 |
| CLI | `airk result export catalog` | Valid and invalid input, reply and error · --filter --format | C-02 |
| CLI | `airk result export management` | Valid and invalid input, reply and error · --select --format | C-02 |
| CLI | `airk result export retained` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk rotate` | Help only, separate from sign-out | Would revoke other live browser sessions |
| CLI | `airk scope` | Group help and unknown subcommand | C-02 |
| CLI | `airk scope default` | Valid and invalid input, reply and error · --runtime-dir | C-02 |
| CLI | `airk scope defaults` | Valid and invalid input, reply and error · --runtime-dir | C-02 |
| CLI | `airk scope resolve` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk scope select` | Valid and invalid input, reply and error · --runtime-dir --namespace --revision --tool | C-02 |
| CLI | `airk scoring` | Group help and unknown subcommand | C-02 |
| CLI | `airk scoring off` | Valid and invalid input, reply and error · --screen-context | C-02 |
| CLI | `airk scoring on` | Valid and invalid input, reply and error · --screen-context | C-02 |
| CLI | `airk scoring status` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk search` | Valid scope, invalid input, no match or limited reply · --verification --verification-max-sources --verification-max-bytes --verification-deadline-ms --language --evidence-kind --exclude-path-prefix --mode --semantic --path-prefix --exact-path --source-root-id --limit --max-bytes | C-02, S-01 |
| CLI | `airk service` | Group help and unknown subcommand | C-02 |
| CLI | `airk service abandon-lifecycle` | Help only, no live request · --runtime-dir --request-id | Requires private service control or a pending lifecycle outside this run |
| CLI | `airk service health` | Valid and invalid input, reply and error · --runtime-dir | C-02 |
| CLI | `airk service inventory` | Valid and invalid input, reply and error · --runtime-dir | C-02 |
| CLI | `airk service login` | Valid and invalid input, reply and error · --runtime-dir | C-02 |
| CLI | `airk service logs` | Valid and invalid input, reply and error · --runtime-dir --limit --project-binding --all --raw --output-file --format | C-02 |
| CLI | `airk service prepare-configuration` | Help only, no live request · --runtime-dir | Requires private service control or a pending lifecycle outside this run |
| CLI | `airk service prepare-registration` | Help only, no live request | Requires private service control or a pending lifecycle outside this run |
| CLI | `airk service prepare-storage` | Help only, no live request · --runtime-dir | Requires private service control or a pending lifecycle outside this run |
| CLI | `airk service purge` | Help only, no live request · --kind --plan-digest --confirm --runtime-dir | Requires private service control or a pending lifecycle outside this run |
| CLI | `airk service purge-plan` | Valid and invalid input, reply and error · --kind --runtime-dir | C-02 |
| CLI | `airk service record-error` | Help only, no live request · --runtime-dir --operation | Requires private service control or a pending lifecycle outside this run |
| CLI | `airk service register` | Help only, no live request · --runtime-dir | Requires private service control or a pending lifecycle outside this run |
| CLI | `airk service requests` | Group help and unknown subcommand · --runtime-dir | C-02 |
| CLI | `airk service requests forget` | Help only, no live request | Requires private service control or a pending lifecycle outside this run |
| CLI | `airk service requests list` | Valid and invalid input, reply and error · --full | C-02 |
| CLI | `airk service requests prepare` | Help only, no live request · --kind | Requires private service control or a pending lifecycle outside this run |
| CLI | `airk service requests prepare-configuration` | Help only, no live request · --file | Requires private service control or a pending lifecycle outside this run |
| CLI | `airk service requests retry` | Help only, no live request | Requires private service control or a pending lifecycle outside this run |
| CLI | `airk service restart` | Isolated service only, current and interrupted · --runtime-dir | G-06, C-02 |
| CLI | `airk service rpc` | Help only, no live request · --runtime-dir --request-file --stdin | Requires private service control or a pending lifecycle outside this run |
| CLI | `airk service setup` | Portable setup and resume guidance · --portable --program --resume --skip-path-alias-check --data --state --cache --logs | I-06 |
| CLI | `airk service setup-receipt` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk service shutdown` | Isolated service only, current and interrupted · --runtime-dir | G-06, C-02 |
| CLI | `airk service start` | Isolated service only, current and interrupted · --runtime-dir | G-06, C-02 |
| CLI | `airk service status` | Valid and invalid input, reply and error · --runtime-dir | C-02 |
| CLI | `airk service stop` | Isolated service only, current and interrupted · --runtime-dir | G-06, C-02 |
| CLI | `airk service uninstall` | Removal lane only, Keep or purge · --yes --purge-indexes | I-02, I-03 |
| CLI | `airk session` | Valid and invalid input, reply and error · --label --owner-watch | C-02 |
| CLI | `airk settings` | Group help and unknown subcommand | C-02 |
| CLI | `airk settings apply` | Private settings, valid and rejected values | C-02 |
| CLI | `airk settings child-limit` | Private settings, valid and rejected values · --expected-revision --accept-caution-for | C-02 |
| CLI | `airk settings permission` | Private settings, valid and rejected values · --expected-revision --accept-risk | C-02 |
| CLI | `airk settings project` | Private settings, valid and rejected values · --validate-file | C-02 |
| CLI | `airk settings show` | Private settings, valid and rejected values | C-02 |
| CLI | `airk settings tool` | Private settings, valid and rejected values · --expected-revision | C-02 |
| CLI | `airk setup-model` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk symbol` | Valid scope, invalid input, no match or limited reply · --verification --verification-max-sources --verification-max-bytes --verification-deadline-ms --name-match --include-count --compact --cursor --language --path-prefix --limit --max-bytes | C-02, S-01 |
| CLI | `airk tests` | Valid and invalid input, reply and error · --symbol | C-02 |
| CLI | `airk tools` | Group help and unknown subcommand | C-02 |
| CLI | `airk tools call` | Discovery, admitted and refused input | C-04 |
| CLI | `airk tools help` | Discovery, admitted and refused input | C-04 |
| CLI | `airk tools list` | Discovery, admitted and refused input | C-04 |
| CLI | `airk tools shell` | Discovery, admitted and refused input | C-04 |
| CLI | `airk trail` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk usage` | Group help and unknown subcommand | C-02 |
| CLI | `airk usage calibrate` | Isolated usage data, present, empty or invalid · --tokenizer --baseline --returned --generation --content-kind --record | C-02 |
| CLI | `airk usage clear` | Isolated usage data, present, empty or invalid | C-02 |
| CLI | `airk usage configure` | Isolated usage data, present, empty or invalid · --mode | C-02 |
| CLI | `airk usage feedback` | Isolated usage data, present, empty or invalid · --usefulness | C-02 |
| CLI | `airk usage import` | Isolated usage data, present, empty or invalid · --preview --if-sha256 | C-02 |
| CLI | `airk usage policy` | Isolated usage data, present, empty or invalid | C-02 |
| CLI | `airk usage report` | Isolated usage data, present, empty or invalid · --days --format --price-scenario | C-02 |
| CLI | `airk version` | Valid and invalid input, reply and error | C-02 |
| CLI | `airk workbench` | Interactive, web, already open or busy · --console --web --adapter --edit-mode | C-03, T-06 |
| CLI | `airk workbench agent` | Group help and unknown subcommand | C-02 |
| CLI | `airk workbench agent list` | Private owner command and refusal without grant | Initiating child grant required. A-08 observes delegation only |
| CLI | `airk workbench agent read` | Private owner command and refusal without grant · --child-id --cursor | Initiating child grant required. A-08 observes delegation only |
| CLI | `airk workbench agent send` | Private owner command and refusal without grant · --child-id --message-id --message-stdin | Initiating child grant required. A-08 observes delegation only |
| CLI | `airk workbench agent start` | Private owner command and refusal without grant · --adapter --child-request-id --prompt-stdin | Initiating child grant required. A-08 observes delegation only |
| CLI | `airk workbench agent stop` | Private owner command and refusal without grant · --child-id | Initiating child grant required. A-08 observes delegation only |
| CLI | `airk workbench agent wait` | Private owner command and refusal without grant · --child-id --deadline-ms --cursor | Initiating child grant required. A-08 observes delegation only |
| CLI | `airk workbench clients` | Installed, unavailable, verified and unknown | M-06 |
| CLI | `airk workbench preview` | Valid and invalid input, reply and error · --scope-id --destination --prompt-file --draft | C-02 |
| CLI | `--output` | Where offered, omitted, valid, invalid or conflicting | C-02 |
| CLI | `--service-runtime-dir` | Where offered, omitted, valid, invalid or conflicting | C-02 |
| CLI | `--service-project` | Where offered, omitted, valid, invalid or conflicting | C-02 |
| CLI | `--project` | Where offered, omitted, valid, invalid or conflicting | C-02 |
| CLI | `--root` | Where offered, omitted, valid, invalid or conflicting | C-02 |
| CLI | `--data-dir` | Where offered, omitted, valid, invalid or conflicting | C-02 |
| CLI | `--collection` | Where offered, omitted, valid, invalid or conflicting | C-02 |
| CLI | `--reply-detail` | Where offered, omitted, valid, invalid or conflicting | C-02 |
| CLI | `--args` | Where offered, omitted, valid, invalid or conflicting | C-02 |
| CLI | `--args-file` | Where offered, omitted, valid, invalid or conflicting | C-02 |
| CLI | `--index` | Where offered, omitted, valid, invalid or conflicting | C-02 |
| CLI | `--set` | Where offered, omitted, valid, invalid or conflicting | C-02 |
| CLI | `--workspace` | Where offered, omitted, valid, invalid or conflicting | C-02 |

## Agent tools

| Surface | Control | State | Scenario ID or reason |
| --- | --- | --- | --- |
| Agent tools | capabilities | Before indexing, ready, missing capability | C-04 |
| Agent tools | index_status | Before indexing, ready, missing capability | C-04 |
| Agent tools | diagnostics | Before indexing, ready, missing capability | C-04 |
| Agent tools | help | Known, unknown, scoped, missing scope | C-04 |
| Agent tools | projects | Known, unknown, scoped, missing scope | C-04 |
| Agent tools | query_scope | Known, unknown, scoped, missing scope | C-04 |
| Agent tools | list_indexed_files | Known file, missing or changed, limited response | C-04 |
| Agent tools | file_info | Known file, missing or changed, limited response | C-04 |
| Agent tools | read_indexed_range | Known file, missing or changed, limited response | C-04 |
| Agent tools | read_around | Known file, missing or changed, limited response | C-04 |
| Agent tools | read_document | Known file, missing or changed, limited response | C-04 |
| Agent tools | search_passages | Matching, absent, ambiguous or continued | C-04 |
| Agent tools | document_facts | Matching, absent, ambiguous or continued | C-04 |
| Agent tools | find_code | Matching, absent, ambiguous or continued | C-04 |
| Agent tools | find_definition | Matching, absent, ambiguous or continued | C-04 |
| Agent tools | find_identifier_occurrences | Matching, absent, ambiguous or continued | C-04 |
| Agent tools | outline_file | Matching, absent, ambiguous or continued | C-04 |
| Agent tools | code_facts | Matching, absent, ambiguous or continued | C-04 |
| Agent tools | related_code | Known, no link or incomplete | C-04 |
| Agent tools | relationships | Known, no link or incomplete | C-04 |
| Agent tools | imports | Known, no link or incomplete | C-04 |
| Agent tools | session_map | Known, no link or incomplete | C-04 |
| Agent tools | covering_tests | Known, no link or incomplete | C-04 |
| Agent tools | parse | Supported or malformed content | C-04 |
| Agent tools | trail_query | Scoped, empty, older or refused | C-04, R-06 |
| Agent tools | read_work | Scoped, empty, older or refused | C-04, R-06 |
| Agent tools | response_mode | Terse, full, budget exceeded or stale continuation | C-04 |
| Agent tools | Cursor | Terse, full, budget exceeded or stale continuation | C-04 |
| Agent tools | Scope and revision | Terse, full, budget exceeded or stale continuation | C-04 |
| Agent tools | Coverage and omissions | Terse, full, budget exceeded or stale continuation | C-04 |
| Agent tools | Scheduled client tool discovery | Exactly `find_code`, `related_code`, `airk_help`, `trail_query`, `read_work` and `read_document` for an admitted project | A-11, C-04 |
| Agent tools | Private turn connection | Admitted project versus out-of-scope read | A-11, C-04 |
| Agent tools | MCP registration | Connected, cancelled, removed, manual entry preserved | V-06, A-11 |
| Agent tools | Recording hooks | Connected, cancelled, removed, manual entry preserved | A-11, A-13 |
| Agent tools | External edit event | Recorded, capture gap, observed versus reported | A-12 |
| Agent tools | Related test event | Recorded, capture gap, observed versus reported | A-12 |
| Agent tools | airk_help | Available alias or unknown tool, compare with advertised help | C-04 |
| Agent tools | Tool call details | Match successful call in client log and AIRK record, refused read or missing capture, compare previewed evidence with Activity and log | A-01, M-07, A-11, A-20, R-06 |
| Agent tools | Approved scope and revisions | Observed, refused or missing capture | A-01, R-06 |
