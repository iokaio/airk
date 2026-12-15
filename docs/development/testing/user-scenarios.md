# User scenarios

These are the tasks a tester performs in AIRK, as a person would. The [testing procedure](user-scenario-testing.md) says who runs them, how to record them and how to protect the test project.

**Status, 13 December 2026:** draft. The 1.9.1 screens are still being built. The stage 2 survey compares every row with the finished product, adds what is missing and freezes the catalog.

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
| M-02 | B | Without reading any documentation, add munarium as the first folder. | The first page leads there. Progress shows what is being indexed and when it can be searched. | `airk index status`, source files unchanged |
| M-03 | B, V, T | While meaning-based search is still being prepared, search for `pin_matrix_root`. | Text search works. The screen says which part is not ready yet. | F1 and the file itself |
| M-04 | B, V, T | Ask F1 in plain words. Open the best result and read the passage. | The passage shows the file, its lines and how current it is. | The file at those lines |
| M-05 | B, V, T | Add the passage to the context. | The count changes where you are looking. The preview holds the same text. | Text of the preview |
| M-06 | B, V, T | Choose an agent. Set it up if AIRK says that it is not ready. | Only installed, usable agents are offered. Any missing step says what to do. | The agent's own version command |
| M-07 | B, V, T | Ask F2, preview, then send. | The preview shows what leaves the machine and where the agent may write. Nothing starts before Send. The answer matches F2. | Process list before Send; F2 |
| M-08 | B, V, T | Close AIRK, open it again and find that conversation. | The question, answer and evidence are there. | Same conversation on another surface |

## Agents

Run A-01 to A-13 with each of Claude Code, Codex and Copilot. For A-01, every agent runs on B, V and T. For the rest, Claude Code uses B, Codex uses V and Copilot uses T. If a surface does not offer an action, confirm that it says where to do it, then use that surface. A release's run plan may name a smaller selection.

| ID | Do | Expect | Check by |
| --- | --- | --- | --- |
| A-01 | Select evidence for F1, ask the question and send it. | Text arrives as the agent works. The answer agrees with F1 and cites files that open at the right lines. | F1; the recorded turn |
| A-02 | After F2, ask: "What proves that?" | The agent keeps the conversation and names the test. | F2 |
| A-03 | Ask F8. | The agent says it found nothing. AIRK shows no false match. | F8 |
| A-04 | Choose **Ask before editing** and send E1. Approve the edit. | AIRK shows the exact change before it happens. Only the two named files change. Activity lists them. | Project comparison; the unit test |
| A-05 | Send E1 again with **Ask before editing** and refuse the edit. | No file changes. The agent is told, and the screen shows that you refused. | Project comparison |
| A-06 | Choose **Edit automatically** and send E2. Then ask the agent to run the tests. | Edits are listed as they happen. The screen separates a test run that AIRK observed from one that the agent only reported. | Project comparison; run the tests yourself |
| A-07 | Send a long request and press Stop. | The turn stops, and the screen says so. No agent process from that turn remains. | Process list |
| A-08 | Turn on **Allow sub-agents** and ask for code and documents to be checked separately. Repeat with it off. | Sub-agents run only when allowed and appear in the activity. | Activity record; process list |
| A-09 | Use a private test profile where the agent is signed out. | The agent is shown as not ready, with the step that fixes it. After the fix it works without restarting AIRK. | The agent's own status command |
| A-10 | Use **Full access** in a disposable copy of the project. Accept the warning, send E1, then take the permission back. | The warning comes first and is clear. After that the agent must ask again. | Permission settings; the copy's changes |
| A-11 | Connect the agent in Agents. Open the agent outside AIRK and ask F1, then F3. | The settings change matches what AIRK announced. The agent finds AIRK's tools and answers with citations. | Settings comparison; the session list in AIRK |
| A-12 | Use the connected agent outside AIRK to make edit E1, then look at its recorded session. | AIRK shows the session, the edit and the related test. | Project comparison |
| A-13 | Disconnect the agent. | Its settings file returns to what it was, and other entries stay. | Byte comparison |

| ID | All three together | Expect | Check by |
| --- | --- | --- | --- |
| A-20 | Run A-01 with the three agents at the same time, on three surfaces. | Each conversation keeps its own question, evidence and answer. Searches stay usable. | Three records compared |
| A-21 | Ask Claude Code to find the cause of F4, and save its answer as a note. Give that note to Codex with E2. Give the resulting change to Copilot and ask what is untested. | Each agent receives the saved evidence. The records show who did what. | Project comparison; records |
| A-22 | While Codex edits a file, search for that file on another surface. | The search still answers and warns that the index may be out of date. After indexing, the new text is found. | The file; `airk index status` |

## Search and evidence

| ID | Surface | Do | Expect | Check by |
| --- | --- | --- | --- | --- |
| S-01 | B, V, T, C | Search F1, F3, F7 and F8 in each search mode. | The same question gives the same results on every surface. An exact text search for F8 gives a clear "nothing found". | Results compared across surfaces |
| S-02 | B, V, T, C | Find the definition of `pin_matrix_root`, its uses, the outline of its file and lines 58 to 63. | They match F1 and F3. | The file |
| S-03 | B, V | Open a file from the project tree, read it, and add part of it to the context. | The file opens first. The chosen lines are added. | Preview text |
| S-04 | B, V, T | Ask for more results, then narrow to one project and back. | Results continue without repeats. The project in use is always visible. | `airk find` with the same limits |
| S-05 | B, V, T | Change an indexed file in a watched test folder, then open an older result. | AIRK warns that the passage may be out of date and still shows it. | The file |
| S-06 | B, V, T | Check a citation that is right, and one that does not match its source. | The first is confirmed. The second is refused with a reason. | `airk citation verify` |
| S-07 | V | Select text in the editor and choose to search it in the Workbench. | The same words are searched in the right project. | Visible query |
| S-08 | B, V, T | Search with local scoring turned off, then with meaning-based search not ready. | Text search works. The notice explains the state once and can be collapsed. | Local scoring status |
| S-09 | B, V, T | Search two projects together, then make one unavailable. | Results name their project. The failure is named beside the results that did arrive. | Each project alone |
| S-10 | B, V, T | Search for text with quotes, accents, a very long line and a Windows path. | The text is searched as typed, and nothing is run. | Visible query |

## Context, briefs and records

| ID | Surface | Do | Expect | Check by |
| --- | --- | --- | --- | --- |
| R-01 | B, V, T | Add five passages, shorten one, remove one and bring it back. | Each action is visible and the preview follows it. | Preview text |
| R-02 | B, V, T | Add evidence until the limit. | The screen says when the limit is reached and what to do. Nothing disappears silently. | Count and preview |
| R-03 | B, V | Compare the document and the code that answer F6. | Both are shown with their places, and the result can be saved. | The two files |
| R-04 | B, V, T | Save a note, a brief and a decision. Close AIRK. Open each again. | The text and citations are unchanged. | Another surface |
| R-05 | B, V | Export chosen records and import them into a test project. | The review shows what will be written. The records open after import. | Exported file; record list |
| R-06 | B, V, T | Look at the activity of an earlier turn. | It separates what AIRK saw from what the agent said. | The agent's own log |
| R-07 | B, V | Change record settings, use them, then put them back. | The screen says what will be kept before you save. | `airk records settings` |
| R-08 | B, V | Open each page that has no saved items. | It says what belongs there and how to start. No sample content looks real. | Record list |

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
| G-01 | B, V | Open every page from the menu, go back and reload. In the browser, also use the Back button. | Every page opens, shows where you are and has a way back. | Survey list |
| G-02 | B | Open each page with `airk open --page` and from its links. | The right page and project open. | Page address |
| G-03 | B, V | Add a second folder with file rules. Pause, resume, rebuild and remove it. | Each step shows progress and its result. Removal names what is deleted, and source files stay. | `airk library list`; the folder |
| G-04 | B | Rename a project, group folders in a set and remove the set. | All surfaces use the new name. Removing a set keeps its folders. | Other surfaces |
| G-05 | B, V | Read jobs and logs during an index build. Filter them, cancel one job and retry it. | Progress is truthful, including for the meaning-based part. Cancel and retry affect only that job. | `airk jobs` |
| G-06 | B, V, T | Stop the service while a page is open. Start it again. | Each screen says what happened and recovers without losing your text. | Service status |
| G-07 | B, V | Change settings and folder defaults, use them, then restore the defaults. | Saved values survive a reload. A refused value says why. | `airk scope defaults`; reload |
| G-08 | B, V | Install an agent skill, update it and remove it. | AIRK shows which shared folders change before it changes them. | The agent's skill folder |
| G-09 | B | Open an old sign-in link, and let a session expire. | The page explains it and gives the way to open a new session. | A new session works |
| G-10 | B, V | Search Help for a problem you really had in this run. | The article opens, matches the product and its commands work. | Run the command |
| G-11 | B, V | Write a feedback report and stop before sending. | The preview shows everything that would be sent. Nothing is sent. | Network and process list |

## VS Code, terminal and command line

| ID | Surface | Do | Expect | Check by |
| --- | --- | --- | --- | --- |
| V-01 | V | Install the extension with the service running, stopped and missing. | The status bar and side bar give the true state and the next step. | Service status |
| V-02 | V | Open no folder, one folder, several folders and an untrusted folder. | Each case works or explains what is needed. | VS Code's trust state |
| V-03 | V | Run every AIRK command in the command palette. | Each one opens or does what its name says. | Survey list |
| V-04 | V | Use two windows on one project. Reload one during a search and during a turn. | Windows do not mix. The reloaded one returns to its place or says what was lost. | Other window |
| V-05 | V | Move, split and close the panels. Use a narrow panel. | Controls stay reachable and text is not cut off. | Pictures |
| T-01 | T | Work through a session with only the keys shown on screen. | Every key does what its label says, at 80 and 120 columns. | Survey list |
| T-02 | T | Paste several lines, one of them `/send`, by right-click and Ctrl+V, in Windows Terminal and the older console. | The paste waits for review. Nothing is sent. | Process list |
| T-03 | T | Press Ctrl+C during a turn, and twice when idle. | The first stops the turn. The second exits. | Process list |
| T-04 | T | Resize the window, scroll back through a long answer, close the window and start again. | The text stays readable, and the conversation can be opened again. | Saved conversation |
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
| U-06 | B, V, T | Disconnect the network, then search and send. | Local search works. The agent's failure is explained and the message is kept. | Saved conversation |
| U-07 | B, V, T | Sign out of Windows or restart it, then sign in again. | AIRK starts as chosen in setup and earlier work is there. | Service status |

The driver cannot work through U-06 or U-07 if it loses its own connection. The survey decides whether the owner does them by hand.

## Installers

| ID | Platform | Do | Expect | Check by |
| --- | --- | --- | --- | --- |
| I-01 | Windows | Install over the previous release. | Indexes and settings are kept. The plan page says so. | Library before and after |
| I-02 | Windows | Uninstall and keep data, then install again. | Agent hooks are removed, other agent settings stay, and the indexes return. | Settings comparison; library |
| I-03 | Windows | Uninstall and remove everything, on a disposable installation. | The warning names what is lost. Nothing of AIRK remains, and source folders are untouched. | Program, data and startup checks |
| I-04 | Linux, macOS | Install, follow the printed next step exactly and reach a first search. Uninstall. | The printed commands work as shown. | Shell in a new session |
| I-05 | Linux, macOS | Run M-02 to M-08 and A-01 in the browser and terminal. | As on Windows. | As on Windows |
| I-06 | Windows | Set up from the portable ZIP. | The documented steps work. | Installed version |

## Adding or changing a scenario

Give it the next free ID in its section. Write one task, what the user should see, and a second way to check it. Include at least one way it can fail. Verify any question about the test project by reading the source, and add the answer to the facts table. Do not change an expected result to match the product. First decide which of the two is wrong, and record why.
