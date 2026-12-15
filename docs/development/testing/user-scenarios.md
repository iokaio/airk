# User scenarios

These are the tasks a tester performs in AIRK, as a person would. The [testing procedure](user-scenario-testing.md) says who runs them, how to record them and how to protect the test project.

**Status, 13 December 2026:** draft. The 1.9.1 screens are still being built. The stage 2 survey compares every row with the finished product, adds what is missing and freezes the catalog.

Run ordinary queries and edits in `D:\code\github\munarium` without committing. Use separate disposable projects and indexes for removing a folder or testing a prepared or broken state. Use Full access only in a disposable copy, and never search, open, capture or quote munarium's private ignored files. See [Protect the test project](user-scenario-testing.md#protect-the-test-project). The [1.9.1 run table](../../roadmap/1.9.1/user-test-run.md#limits-for-agent-turns) sets the reduced turn count and the cases that share a turn.

**Surfaces.** B is the browser, V is VS Code, T is the terminal Workbench and C is the command line. Run a scenario once on each surface listed. "Check by" names the second route that confirms the result.

## Facts about the test project

Questions use the public project munarium at commit `9306838d3c6b50b84d5a0ff15576e4148b140ff0`. These answers were read from its files on 13 December 2026. The results for F4 and F5 were also confirmed by running the function. Do not show this table to an agent under test.

| ID | Question | Verified answer |
| --- | --- | --- |
| F1 | How does the Server choose the Matrix checkout for its consumer export pin? | `pin_matrix_root` in `server/tools/matrix_pin.py`. If `MUNARIUM_MATRIX_PIN_ROOT` is set, only that folder is used. Otherwise `matrix_root()` decides. |
| F2 | What happens if `MUNARIUM_MATRIX_PIN_ROOT` names a folder that is not a Matrix checkout? | It raises `FileNotFoundError` and does not fall back. `test_configured_pin_root_never_falls_back` in `server/tools/test_gate_catalog.py` tests this. |
| F3 | Where is `pin_matrix_root` used? | Called in `server/tools/matrix_pin.py`. Imported and called in `server/tools/test_gate_catalog.py`. |
| F4 | Does `links_in` in `scripts/docs_linkcheck.py` read a link to a file with parentheses in its name? | No. For a link to `foo(bar).md` it returns `foo(bar`. The checker would report a broken link for a file that exists. |
| F5 | Does `links_in` find a link whose title is in single quotes? | No. A link to `x.md` with the title `'title'` is skipped, so a broken target there goes unnoticed. A title in double quotes works. |
| F6 | Do citations always give an exact line number? | No. Exact positions need `exact@1` chunking. With it, code has line ranges, but plain text has only text offsets. `server/docs/citation-locators.md` |
| F7 | Which Server versions do the client libraries support? | Each 1.5.1 client supports Server 1.5 and 1.4. `clients/compatibility.json` |
| F8 | Where is `zrqqnxvplksuite`? | Nowhere. The word is invented. |

**Safe edit E1.** "In `scripts/docs_linkcheck.py`, make `links_in` accept a link title in single quotes as well as double quotes. Add a test to `scripts/test_docs_linkcheck.py`. Do not change other files and do not commit."

**Safe edit E2.** "In `scripts/docs_linkcheck.py`, fix links to files that have parentheses in their names. Add a test to `scripts/test_docs_linkcheck.py`. Do not change other files and do not commit." This one needs more thought, so it suits a longer turn.

Check both with `python -B -m unittest discover -s scripts -p test_docs_linkcheck.py`. Before any change it runs 4 tests, and all pass.

## Main path

A new user's first hour. Run it on a clean profile, and again on every final candidate.

| ID | Surface | Do | Expect | Check by |
| --- | --- | --- | --- | --- |
| M-01 | Installer | Install AIRK with its default choices. Leave the finish option ticked. | The plan page describes a new installation. The finish page names the next step and opens Management. | Installed version and service status |
| M-02 | B | Without reading any documentation, start on **Overview**, choose **Add a folder** and select `D:\code\github\munarium` as the first folder. Follow **Review setup**. | The first page leads to adding the folder. Progress names what AIRK is indexing and when text and meaning-based search become available. | `airk index status`; confirm the source files are unchanged |
| M-03 | B, V, T | While meaning-based search is still being prepared, search for `pin_matrix_root`. | Text search works. The screen says which part is not ready yet. | F1 and the file itself |
| M-04 | B, V, T | Ask F1 in plain words. Open the best result and read the passage. | The passage shows the file, its lines and how current it is. | The file at those lines |
| M-05 | B, V, T | Use **Add to context** on the passage, or the console's Add action. Open the preview without sending. | The count increases where you added the passage, and the preview contains the same text. | Munarium source lines and preview |
| M-06 | B, V, T | Choose an agent from **Agent**. Check an installed but signed-out client if available and follow the setup guidance. Use **Refresh agents** in browser Workbench after sign-in. | Only installed, usable agents can be used to send. Missing, signed-out and unknown status are distinguishable, and missing steps say what to do. Readiness changes without restarting AIRK. | Agent sign-in status; the version command only proves installation |
| M-07 | B, V, T | Ask F2. In the combined A-01 turn select evidence for F1 and explicitly ask both questions. In **Preview outgoing turn**, check what will leave the machine and where the agent may write, then **Send**. In the console use F5, F6 and F2 to confirm. | The preview shows the evidence, permission and working folder. Nothing starts before confirmation. Each answer and citation agrees with the munarium source. | Process observation and F1/F2 separately |
| M-08 | B, V, T | Before closing, record the session, selected capture level, question, answer and evidence sent. Reopen **Activity**, or use the recorded `/trail SESSION` command in a fresh console. | The saved record agrees with the original receipt in the detail that capture permits. Record any gaps. | Original receipt, capture settings, citations and event times; compare the saved record on another surface that can read it |

## Agents

Run A-01 to A-13 with each of Claude Code, Codex and Copilot. For A-01, every agent runs on B, V and T. For the rest, Claude Code uses B, Codex uses V and Copilot uses T. If a surface does not offer an action, confirm that it says where to do it, then use that surface. A release's run plan may name a smaller selection.

| ID | Do | Expect | Check by |
| --- | --- | --- | --- |
| A-01 | Select evidence for F1, ask the question and send it. | Text arrives as the agent works. The answer agrees with F1 and cites files that open at the right lines. | F1; the recorded turn |
| A-02 | Select the F2 exchange under **Earlier messages**, check that the preview includes it, then ask “What proves that?” and send. | The new answer names the test that proves F2. | F2 and the preview |
| A-03 | Ask F8. | The agent says it found nothing. AIRK shows no false match. | F8 |
| A-04 | Choose **Ask before editing** and send E1 against munarium. Inspect the proposed change, then approve it. | AIRK shows the exact change before it happens. Only the two named files change. **Activity** lists the observed edit. | Munarium file comparison and the unit test |
| A-05 | Restore the saved E1 baseline in munarium. In **Ask before editing**, send E1 and wait for the permission question. Refuse it. | No file changes. The agent receives the refusal and AIRK shows that you refused. | Independent baseline comparison and turn record |
| A-06 | On a client that supports **Edit automatically**, send E2 and ask it to run the tests in the same message. | The effective mode is automatic and edits are listed as they happen. AIRK distinguishes a test it observed from one the agent only reported. | Munarium file comparison; run the tests independently |
| A-07 | Send a long request and press Stop. | The turn stops, and the screen says so. No agent process from that turn remains. | Process list |
| A-08 | In terminal Copilot, choose a supported writable mode. Use `/subagents on` for one delegation task and `/subagents off` for an equivalent independent task. Check the setting guidance in browser and VS Code without sending there. | Child starts are observed only with the option on. If the on trial never delegates, record it as inconclusive. | Process starts, settlement and Activity for both turns |
| A-09 | Use a private test profile with an installed, signed-out client. Open **Agent**, follow its sign-in guidance and refresh the list. | Missing, signed out and unknown appear distinctly. Sign-in changes readiness. Check launch without restarting AIRK on that agent's next scheduled turn. | The agent’s sign-in status and the scheduled turn |
| A-10 | Choose **Full access** for a disposable project and acknowledge the warning before sending E1. Use **Revoke Full access acknowledgement** in **Agent settings** and check the next Full access review without sending. | Full access needs a new acknowledgement after revocation. The separately saved permission level agrees with the setting you left. | Permission setting and disposable file changes |
| A-11 | In VS Code choose **AIRK: Connect Coding Agent…**, review **Connect** and **Cancel** and try Cancel. Then Connect with verified copies of the existing settings. Compare the separate connection and recording-hook results, and use **Copy recovery path** on each notice. Open the chosen client outside AIRK and ask F1. The full catalog also asks F3. | Cancel leaves both files unchanged. The changed entries match the review, kept copies contain earlier settings, and the intended client finds AIRK tools and answers with citations. | Before/after config and hook files, recording and skill state, client identity and recorded session. For the recovery-copy refusal, use a disposable profile with an editable existing file and a verified condition that prevents its backup. Compare original bytes and unrelated entries. |
| A-12 | In the connected client outside AIRK, run E1 in `D:\code\github\munarium` without committing, then open the recorded session in **Activity**. | The record names the correct client and shows the observed edit and related test when captured. | Munarium file bytes and test result; restore the named files afterward |
| A-13 | In VS Code **Agents**, review removal of the selected connection. Read its kept-copy notice and verify it using **Copy recovery path**. Separately use a disposable editable file whose recovery copy cannot be saved. If a change is unconfirmed, inspect the file before retrying. | Only the reviewed connection is removed. Compare the resulting file with the saved pre-connection file and verify that unrelated settings and hooks stay. A refusal names the file and explains the manual next step. | Exact file comparison, backed-up bytes and independently listed connections |

| ID | All three together | Expect | Check by |
| --- | --- | --- | --- |
| A-20 | Run A-01 with all three agents on the assigned surfaces. Give each F1 question a different marker and evidence selection. Use the scheduled VS Code turn for the live-window leg of V-04. | Each turn retains its own question, evidence and answer. Searches remain usable and pending work is accounted for across the reload. | Compare deliveries, process starts and three records |
| A-21 | Ask Claude Code to reproduce F4 with a link whose filename contains parentheses, then save the evidence. Give Codex the note with E2, and give Copilot the resulting change to review. | The reproduction is visible in a witnessed run. Each agent receives the intended saved evidence, and the records show who did what. | Saved evidence, witness output, munarium file comparison and independent tests |
| A-22 | During the scheduled Codex edit from A-21, use **Search** on another surface for the edited munarium file. Repeat once its index is current. | Search still answers. The first result reports the publication and warns if stale. The second finds the new line. | Source change time, displayed publication and `airk index status` |

## Search and evidence

| ID | Surface | Do | Expect | Check by |
| --- | --- | --- | --- | --- |
| S-01 | B, V, T, C | Search F1, F3, F7 and F8 in each search mode. | The same question gives the same results on every surface. An exact text search for F8 gives a clear "nothing found". | Results compared across surfaces |
| S-02 | B, V, T, C | Find the definition of `pin_matrix_root`, its uses, the outline of its file and lines 58 to 63. | They match F1 and F3. | The file |
| S-03 | B, V | Open a file from the project tree, read it, and add part of it to the context. | The file opens first. The chosen lines are added. | Preview text |
| S-04 | B, V, T | Choose **Load more results**, or use `/more` in the console. In browser and VS Code use **Scope** to search one folder, then return to **Entire project**. When both projects are available, switch to the other project and back. | Results continue without repeats. The project and active folder choice stay visible. | `airk find` with the same limits |
| S-05 | B, V, T | Change an indexed file in a watched test folder, then open an older result. | AIRK warns that the passage may be out of date and still shows it. | The file |
| S-06 | B, V, T | Check a citation that is right, and one that does not match its source. | The first is confirmed. The second is refused with a reason. | `airk citation verify` |
| S-07 | V | Select a known phrase in a tracked munarium file and choose **Search Selection in AIRK Workbench** from the editor context menu. For the separate out-of-scope check, use two disposable indexed folders and put a near-match in the unselected folder. | The submitted words and hit lines match the selected text and project; the near-match outside the selected folder stays out. | Editor selection, source lines and an independent scoped search |
| S-08 | B, V, T | Search with local scoring turned off, then with meaning-based search not ready. | Text search works. The notice explains the state once and can be collapsed. | Local scoring status |
| S-09 | B, V, T | In browser **Search**, search both folders of a disposable project. Make one folder unavailable while keeping it in the project, then repeat the same search. In VS Code open two disposable projects and inspect **Can read** in **Preview outgoing turn** without sending. Switch projects after a completed reply from a scheduled turn. Compare the two folders separately in the terminal. | The browser names the unavailable folder and the reason beside results from the other folder. A project's multi-folder search stays distinct from the window's multi-project scope. Each project is paired with its folders; an old reply cannot become evidence for another project. | Each folder alone, known results and project memberships; installed case 13.19 |
| S-10 | B, V, T | In **Search** or console `/search`, try text with quotes, accents, a very long line and a Windows path. | The submitted text is intact and no command or agent starts. | Visible query, any matching munarium source lines and process observation |
| S-11 | B, V | Put a distinctive result, open indexed file, **Evidence** answer and **Context** item from a disposable indexed folder on view. In a separate **Projects** view remove that member from the test project. In the original browser Workbench use **Management → Refresh project**; in VS Code let it observe the change. | The old rows, file, answer, context and preview no longer contain the folder. Try Add, Copy and Export without sending. A delayed reply cannot bring it back, and a new search uses only the surviving folder. | Actual membership and fresh scoped search; installed 6.13 |
| S-12 | B, V | In a disposable project with a context item, interrupt **Management → Refresh project** in the browser or the scope refresh in VS Code. Try **Details**, **Export**, **Add to context** and Preview without sending. Restore service, sign in if needed, then use **Check again** in the browser. Repeat with unchanged and narrowed scope. | The page explains that the folders need confirming, hides context excerpts and blocks the old preview. Record any cached text you can still copy or export. A successful check restores only admitted text. | Independent service status and confirmed membership on the original Workbench page |

## Context, briefs and records

| ID | Surface | Do | Expect | Check by |
| --- | --- | --- | --- | --- |
| R-01 | B, V, T | Add five passages, shorten one, remove one and bring it back. | Each action is visible and the preview follows it. | Preview text |
| R-02 | B, V, T | In a separate disposable project, use prepared passages to reach 128 active items and 32 removed items. Try to restore at capacity, then remove another item. In browser Workbench, prepare a request above 64 KiB and below the item limit. Open **Preview outgoing turn**, inspect item sizes, then remove enough evidence and preview again. Do not send. | The item limit explains refusals and identifies the oldest removed item when it is evicted. The size warning preserves the draft and evidence and disables **Send** until the request fits. Nothing disappears silently. | Count, displayed item sizes, unchanged draft and both previews |
| R-03 | B, V | Compare the document and code that answer F6. Separately use an already indexed passage in a disposable project. Interrupt its **Evidence** read, restart the service, then use **Retry** or **Try again** on the original read. Do not send. | Both F6 sources show their locations and the result can be saved. The failed read explains what went wrong. The retry returns the original lines and indexed version only if the folder is still in scope. | Munarium source files; saved citation, indexed version and project membership for the interrupted read |
| R-04 | B, V, T | Save a note, a brief and a decision. Close AIRK. Open each again. | The text and citations are unchanged. | Another surface |
| R-05 | B, V | In **Records**, select a record, choose **Export record…** and use **Review record export** to see what will be written. In VS Code choose **Save record**, hold the Windows Save dialog past 35 seconds, then save; repeat and cancel. For import use **Record settings → Saved searches and workflow guides → Import saved searches and guides → Open browser Workbench**. Preview and cancel a supported recipe, then apply it; try an unsupported record and an import over 60 KiB. | The delayed save writes exactly one file with the selected record, Cancel writes nothing, and the browser opens the intended signed-in **Records**. The supported records open after import. Only the reviewed supported import changes the test project. | Export bytes, destination, file count, independent record list and installed cases 6.11 and 13.12 |
| R-06 | B, V, T | In **Activity**, open a previously recorded turn and page to an older event. Compare the time, outcome and evidence. | AIRK distinguishes observed work from the agent's report and the live timeline from the saved one. | Original turn receipt and the agent's log |
| R-07 | B, V | In **Record settings**, change the capture and retention choices, use them for a scheduled recording, then restore the original settings. | The review says what will be kept before saving. The recording uses those choices, and reopening shows the restored values. | `airk settings show` and the scheduled recording |
| R-08 | B, V | Open each page that has no saved items. | It says what belongs there and how to start. No sample content looks real. | Record list |
| R-09 | V | After a scheduled reply, open **Records → New review**. Open **Review a change against its evidence** and **Check a recorded run’s result**. Switch to a separate disposable project and open them again. | The original project offers the completed reply. The other project cannot reuse it. A save review shows the right evidence and any omissions. | Original reply, project membership and saved review |
| R-10 | V | In a separate disposable project open **Records → New review → Review a witnessed test case** on a prepared run. Try a mismatching **Expected executable SHA-256**, then a mismatching **Expected fixture SHA-256**. Finally enter both correct values. Do not start an agent. | AIRK refuses each mismatch before sign-off. The matching review refers to the intended run and evidence. | Prepared run and independently recorded digests |

## Work by role

Each one is a complete task, not a tour. Use a different agent for each of the first three, and judge the final result.

| ID | Role and task | A good result |
| --- | --- | --- |
| W-01 | **Architect.** Should an invalid `MUNARIUM_MATRIX_PIN_ROOT` fall back to the normal checkout? Record a recommendation. | Uses F1 and F2. Gives the reason for strict behavior and names who must decide. Saved and reopened with its sources. |
| W-02 | **Developer.** Find F5 and fix it with E1. | The change is small, its new test fails without the fix, and the patch can be reviewed. The change is then undone. |
| W-03 | **QA.** Show whether the link checker handles parentheses in file names. | Reproduces F4. Separates the observed run from the agent's claim. Does not approve more than was tested. |
| W-04 | **Writer.** Correct the sentence "Every Munarium citation gives the exact line." Work in a draft, not in the project. | The new sentence agrees with F6, has a citation, and does not promise more than the source. |

## Management

| ID | Surface | Do | Expect | Check by |
| --- | --- | --- | --- | --- |
| G-01 | B, V | Open every page from the menu, go back and reload. In the browser, use Back. Follow one **Open Workbench** or recovery control from **Overview**, including restoring a stopped service externally and using **Check again** where shown. | Each page opens, shows where you are and has a way back. Recovery reaches the intended live service and project. | Survey list, native service identity and selected project |
| G-02 | B, C | Open **Overview** with `airk open`. Open each supported page with `airk open --page` and from its links. Follow **Projects** and **Open Workbench** in Management. Try a refused page name. | The terminal prints the opened address, the named page or project opens, and a refused name lists the valid pages. | Actual address, catalog project and command output |
| G-03 | B, V | Add a second folder with file rules. Pause, resume, rebuild and remove it. | Each step shows progress and its result. Removal names what is deleted, and source files stay. | `airk library list`; the folder |
| G-04 | B, V, T | In **Projects**, create a project from two disposable indexed folders, rename it, then start deletion and cancel. Repeat and confirm deletion of the project. | Every host uses the new name. Cancel preserves the project. Deletion keeps both original indexes and source files available. | Projects and index lists; direct reads from both indexes |
| G-05 | B, V, T | Read jobs and logs in **Jobs and logs** during an index build. Filter the jobs, cancel one and retry it. Use a separate disposable project with one running and one failed index to compare terminal plain text and JSON status. | Progress distinguishes text and meaning-based work. Both indexes retain their outcomes. Cancel and retry affect only the reviewed job. | `airk index status`, observed job, logs and published revision |
| G-06 | B, V, T | Keep a draft open while you stop the disposable service with `airk service stop`. Start with `airk service start`, then choose **Check again** or **Try again** on the affected view when shown. | Each host explains the interruption and recovers with the original draft. Check that no submission repeats. | Service status and recorded requests; installed 6.8 and 13.9 |
| G-07 | B, V | Change a setting under **Settings** and apply it. In **Folder defaults**, choose the munarium folder, review and save its default. Reload, use both saved values, then restore the original setting and folder default. Try an invalid choice through the review. | Both saved values survive reload and affect the intended folder. A refusal explains why and keeps the previous value. | `airk settings show`, `airk scope defaults` and scoped search |
| G-08 | B, V, C | In browser **Agents**, read and copy the guidance for skills. In VS Code open **Agents → Agent settings → Check skills and permissions**, then use **Review install**, **Review update** and **Review remove** against private settings. | The browser points to VS Code. Before changing anything, each review identifies the affected files and shared folders. Only the reviewed files change. | Skill list and before/after file comparison |
| G-09 | B | In one browser session open Workbench and Management in separate tabs. Leave a search result, indexed file and context visible. Use a stand-in for live output and a pending question. Read the note, then choose **Sign out** in Management. Inspect both tabs before touching them. Separately try a lost sign-out reply, expiry and an old link. | Confirmed sign-out clears both tabs, unsent messages and any further live output. It does not stop or resend running work; check the pending question through its original client. A lost reply says it could not confirm sign-out. An expired session and an old link each explain what happened and how to open a fresh session. | Next protected read, both reloads, new sign-in with `airk open`, process observations and installed case 6.14 |
| G-10 | B, V | Search Help for a problem you really had in this run. | The article opens, matches the product and its commands work. | Run the command |
| G-11 | B, V | In **Help** choose **Report a problem**, write a fixture report and stop at the preview. | The preview shows what would be sent. Nothing is sent. | Network and process list |
| G-12 | B, V | Use **Help** to revisit five actions you performed, including **Projects**, **Settings → Folder defaults** and **Help → Report a problem**. Follow each guide to its control and cancel any unneeded write. | Each article leads to the named control on that host. | Observed result and approved screen; separately compare CLI and displayed Help delivery |

## VS Code, terminal and command line

| ID | Surface | Do | Expect | Check by |
| --- | --- | --- | --- | --- |
| V-01 | V | Install the extension with the service running, stopped and missing. | The status bar and side bar give the true state and the next step. | Service status |
| V-02 | V | Open VS Code with no folder, the munarium folder, a workspace covering two disposable projects and an untrusted folder. For the two-project window use **Preview outgoing turn** and inspect **Can read**. | Each case works or explains what is needed. The preview names both projects with their own folders before **Send**. | VS Code trust and native memberships; installed case 13.19 |
| V-03 | V | Run every AIRK command in the **Command Palette**, including **AIRK: Open Workbench**. Stop at the review for commands that would change something. | Each command opens or acts as named, or explains why it is unavailable. No change happens on opening a review. | Survey list and unchanged project and settings |
| V-04 | V | Open two windows on the same private profile and project. Reload one during a search and during the scheduled A-20 VS Code turn. Check the windows again with different project selections. In the upgrade rehearsal leave a private 1.9.0 window open with a selected test project and unsent marker during native replacement, then update the VSIX. | Windows do not mix. The reloaded one returns to its place or explains what was lost. The upgrade leaves one active command registration, the intended version and verified service, and both windows can read the chosen project. | Each window's selection, fresh result, draft and active turn settlement, receipts and version; installed 12.6 and 13.16 |
| V-05 | V | Move, split and close the panels. Use a narrow panel. | Controls stay reachable and text is not cut off. | Pictures |
| T-01 | T | Work through a session at 80 and 120 columns using only the keys shown on screen. Use **F1 Actions** and **F8** on an existing scheduled turn or inspect the disconnected behavior. In a separate disposable project, use **F4** on the project picker to add an unindexed test folder, then open it once ready. Use each displayed way back with a draft and a local `/mode` choice. In a prepared draft try the repeated text form of `/evidence trim`, then the numeric byte-range form. Do not start another turn. | Every key does what its label says. **F8** preserves the draft and does not exit. Successful addition shows a ready folder. Back keeps the draft and mode or explicitly asks before discarding. A repeated phrase prompts for a unique match or a byte range; the numeric form keeps exactly the selected bytes. | Key survey, process observation, index status, draft and mode comparison, and saved excerpt |
| T-02 | T | In Windows Terminal and the older console, paste several lines including `/send` using right-click and Ctrl+V. Paste a short string with a line break, then compare a one-to-three-character single-line burst followed by a separate physical Enter with a Return delivered inside the paste. | The paste waits for review. Pasted Return is data; nothing submits from a multiline or short newline paste. A short single-line burst can be treated as typing. For a pasted single-line slash command, F2 runs the previewed command. | Text in the draft, preview and observed command or process starts for each host and paste method |
| T-03 | T | During a scheduled console turn press Ctrl+C. When idle, press Ctrl+C twice. Separately try F8 disconnected with a draft. | The live turn stops; idle Ctrl+C twice exits. F8 neither quits nor submits the draft. | Process list, draft and next status |
| T-04 | T | Resize and scroll during the scheduled console turn. Record the session, capture level and visible events before closing. Reopen and run the recorded `/trail SESSION` command. | The live output stays readable. The reopened outline and events agree with the original receipt and match the capture setting. | Session, capture level, times, evidence and declared gaps |
| T-05 | T | Start with no agent installed. | Search works, and the screen says why Send does not. | The agent list |
| C-01 | C | Follow `airk --help` to a first search without other documentation. | Each step names the next. Examples run as printed. | Results on B |
| C-02 | C | Run each command in the reference once with a normal value and once with a wrong one. | Errors say what was wrong and what to type. JSON output is valid and separate from messages. | Exit code and a JSON parser |
| C-03 | C | Run `airk workbench --web` normally, twice, and with its port in use. | It opens, or gives the reason and the next step. | Browser |

For C-02, use only test projects for commands that change or remove something.

## Appearance, access and trouble

| ID | Surface | Do | Expect | Check by |
| --- | --- | --- | --- | --- |
| U-01 | B, V, T | Repeat the main pages in dark and light. | Everything is readable. The choice is kept. | Pictures |
| U-02 | B, V | Complete M-04 to M-07 with the keyboard only. | Focus is always visible and no control is out of reach. | Driver's key log |
| U-03 | B, V | Use 200% zoom, and a high-contrast theme in VS Code. | Text wraps and controls stay usable. | Pictures |
| U-04 | B, V, T | Repeat a search and a page load while the machine is busy with an index build. | Progress appears quickly, and the result arrives. | Job list |
| U-05 | B, V, T | Press the main button twice quickly, for each action that saves or sends. | It happens once. | Records; process list |
| U-06 | B, V, T | Owner only. Isolate external connectivity while the local service remains reachable. Use **Search**, then attempt one Send in the original window with the external route still blocked. Restore connectivity and observe the original draft before any further action. | Local search works. The cause, editable message and way to check status are visible. Reconnection does not resend. | Original draft and observed starts; use a stand-in if isolation cannot be verified |
| U-07 | B, V, T | Sign out of Windows or restart it, then sign in again. | AIRK starts as chosen in setup and earlier work is there. | Service status |

The driver cannot work through U-06 or U-07 if it loses its own connection. The survey decides whether the owner does them by hand.

## Installers

| ID | Platform | Do | Expect | Check by |
| --- | --- | --- | --- | --- |
| I-01 | Windows | In the disposable Windows lane, upgrade published 1.9.0 with a retained fixture using the candidate installer. Follow V-04 for the live-window leg. | The plan and finish identify the upgrade and kept data. The first search answers from the retained publication after restart. | Before/after index, source hash, saved record, settings, startup and version |
| I-02 | Windows | Uninstall and keep data, then install again. | Agent hooks are removed, other agent settings stay, and the indexes return. | Settings comparison; library |
| I-03 | Windows | Uninstall and remove everything, on a disposable installation. | The warning names what is lost. Nothing of AIRK remains, and source folders are untouched. | Program, data and startup checks |
| I-04 | Linux, macOS | On disposable Linux and macOS installations, follow the printed next step exactly after installing. Include a same-version repair with `--no-start`. Leave removal to the end. | The printed commands open the intended page after the service is started explicitly. | PATH, command resolution, service state and first fixture search |
| I-05 | Linux, macOS | In the full catalog run M-02 to M-08 and A-01 in the browser and terminal. In the reduced 1.9.1 run reuse the installed search and upgrade receipts for the no-turn legs. | Setup reaches a usable fixture search. Only the full catalog exercises new Unix turns. | Fixture publication and, if scheduled, the original turn receipt |
| I-06 | Windows | Set up from the portable ZIP. | The documented steps work. | Installed version |
| I-07 | Linux, macOS | Reuse the in-place upgrade rehearsal from published 1.9.0 when inputs and receipts match. Check the plan and finish, then use the retained fixture for the first search. Check repair with `--no-start` separately and follow the printed start command. | The upgrade preserves the publication, record, settings and source without rebuilding. With start disabled the service stays stopped until the explicit start. | Version, publication, source hash, settings and record; link the rehearsal receipt |
| I-08 | Linux, macOS | In the disposable lane start with published 1.9.0, a retained fixture index and login startup enabled. Interrupt upgrade after “If setup is interrupted, run the same installer again or finish the original operation with:”. Run `airk service start`, record the response, then rerun the same candidate installer. | The interrupted state gives a recoverable next step. After recovery the new version reads the retained publication, settings and records. | Exact console text, version, source hash, publication and record before and after |
| I-09 | Linux, macOS | Check login startup and a new login after a plain upgrade and after I-08. Repeat with login startup disabled on 1.9.0. | Enabled stays enabled and starts the new version at login. Disabled stays disabled. | Linux `systemctl --user is-enabled`; macOS **Login Items**; running version after login |
| I-10 | Linux, macOS | In the disposable upgrade lane pass `--no-login-startup` on upgrade. Record the plan and finish text verbatim. | Record separately whether the switch is explained and whether the saved login choice changed. Report a silent ignore. | Login startup state and service version before and after |

## Adding or changing a scenario

Give it the next free ID in its section. Write one task, what the user should see, and a second way to check it. Include at least one way it can fail. Verify any question about the test project by reading the source, and add the answer to the facts table. Do not change an expected result to match the product. First decide which of the two is wrong, and record why.
