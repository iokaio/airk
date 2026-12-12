# Manual checks before the 1.9 release

The owner works through this checklist by hand on this machine, using a newly built 1.8.x installer, before 1.9 is published. Each item is one that the agents' control check could not prove against a real service, or could prove only with a stand-in such as a test agent, a private service, branch-built pages or a fictional folder. The coordinator adds to it whenever an agent marks a control as accepted, blocked or observed only through a stand-in.

The control-check totals are in [ui-fix-inventory.md](ui-fix-inventory.md#control-check).

## Before you start

1. Install the new 1.8.x installer and the matching VS Code extension on this machine.
2. Index `D:\code\Github\munarium`, or use the existing index once it shows Ready.
3. Have Codex and Claude Code installed and signed in, as they normally are.

Mark each item **Pass**, **Fail** (with a note) or **Not tried**.

**Result, 11 December 2026:** the owner approved every manual check on the installed 1.8.231. Two known 1.8.231 defects are fixed for 1.8.232 and are covered there by the automated installed suite: the VS Code search delay (item 16a, `79cade130` and `e698464d0`) and the uninstaller `unins000.msg` failure (item 35, `a419c9775`).

## Installed product

| # | Check | How | Expected | Result |
| --- | --- | --- | --- | --- |
| 1 | The service serves the redesigned Admin pages | Open Management in a browser through the installed AIRK (`airk open`). | The new title bar, the single Dark switch and the side navigation appear. No "Themed" control. | |
| 2 | Light mode doesn't flash dark | Choose Light, close the page, then reopen it. | The page opens in Light, with no dark flash first. | |
| 3 | Appearance carries across views | Switch to Light in Workbench, then open Management and Help in VS Code. | All three are Light. | |
| 4 | High contrast is readable | Turn on a VS Code high-contrast theme. | Workbench, Management and Help follow the high-contrast colours. The switch is disabled with a note explaining why. | |

## Workbench with real agents

These use real agent CLIs. The automated checks used only a test stand-in.

| # | Check | How | Expected | Result |
| --- | --- | --- | --- | --- |
| 5 | Send to Codex | In VS Code Workbench on munarium, choose Codex, write a short question, preview it, then Send. | The turn streams and finishes. Run activity records it. | |
| 6 | Send to Claude Code | As in 5, with Claude Code. | As in 5. | |
| 7 | Stop | Send a longer request, then press Stop. | The turn stops, and the screen says so plainly. | |
| 8 | Send is disabled on a conflict | Freeze a review, then choose an agent whose editing level conflicts with it. | Send is disabled, with guidance on what to change. | |
| 9 | Full access | Grant Full access to one agent, acknowledge the warning, then revoke it in Agent profiles. | The warning dialog appears before access is granted. After revoking, the agent asks before editing again. | |
| 10 | Allow sub-agents | Turn on Allow sub-agents and send a turn that starts a sub-agent. | The sub-agent runs while the switch is on, and only then. | |

## Run activity and records

| # | Check | How | Expected | Result |
| --- | --- | --- | --- | --- |
| 11 | Run activity with real sessions | After 5 and 6, open Run activity in the browser and in VS Code. Pick each session. | Each event appears in order, with its time, what happened and the outcome. Paging works. No IDs are shown. | |
| 12 | VS Code Run activity session picker | Use the VS Code picker to choose a session. | The sessions are named by date. Cancel changes nothing. | |
| 13 | Export saved records | Export saved records from VS Code to a file through the Windows save dialog. | The file is written where you chose. Cancelling writes nothing. | |
| 14 | Import in the browser | Use "Import in browser" from VS Code (N15). | The browser opens the project's Local records page, already signed in. | |
| 15 | Remove a saved review | Remove a saved review, cancelling once, then confirming. | Cancel keeps it. Confirm removes only that review. | |

## Search and evidence on munarium

| # | Check | How | Expected | Result |
| --- | --- | --- | --- | --- |
| 16a | Search speed in VS Code | In VS Code Workbench on munarium, search for a phrase and time it until results appear. | Results appear within a few seconds of the search finishing (about 10 s with scoring at most), not after a minute. 1.8.231 has a known delay of about 65 s here; the fix comes in the next build. | |`n| 16 | Per-folder Search line | Search munarium in browser Management, browser Workbench and VS Code Workbench. | Each folder gets one line: name, indexed version, freshness, coverage and reason, verification, warnings. | |
| 17 | Partial results | Search with a low result limit. | "Partly searched (result limit reached)" appears, separate from ordinary paging. | |
| 18 | Evidence desk | Find passages and inspect one, in the browser and in VS Code. | The source folder, indexed version and coverage are shown next to the evidence. | |
| 19 | Management Investigate hand-offs | From browser Management, open Search and evidence, then Review. | Each opens the right Workbench page for the chosen project. Review lands on the Change files form. | |
| 20 | Back to Workbench | From VS Code Management (full, and with one folder selected), press Back to Workbench. | Workbench comes to the front with the same folder selected. | |

## Management and service states

| # | Check | How | Expected | Result |
| --- | --- | --- | --- | --- |
| 21 | Change in progress | Start a reindex of munarium from Management. | "Request sent" appears, then "Request accepted" while the reindex runs, then the result. | |
| 22 | Change could not be confirmed | Stop the AIRK service while a change is being submitted (Service and recovery). | "Change could not be confirmed" appears, with Check original request, which opens the receipt read-only. | |
| 23 | Service unreachable | Stop the service, then reload browser Management. | "Service unreachable" appears with Check again. It does not say the session expired. | |
| 24 | Session expired, restarted and signed out | Let a browser session expire, restart the service, and sign out. | Each shows its own notice, keeps the side navigation, and Help returns to Overview. Nothing protected works until you sign in again. | |
| 25 | Index Library Technical details | Make an Index Library change, then open Technical details. | Your original input is shown, and no sign-in token. | |
| 26 | Reconnect agents | In VS Code, run Reconnect agents when there are both repairs and removals to make. | Repairs are confirmed first (N10). Removals are confirmed separately and list only matching entries (N10a). The outcome lists both separately (N11). | |

## Help

| # | Check | How | Expected | Result |
| --- | --- | --- | --- | --- |
| 27 | Free-text Help search | Ask "how do I reindex a folder" in browser Help, VS Code Help and the console (`/help`). | The same relevant guides appear in each, with plain previews. | |
| 28 | Offline Help | Stop the service, then open Help. | The installed guides are searchable, with a note that release search is unavailable. | |
| 29 | Report a problem | Open Report a problem in VS Code Help. | A blank feedback draft opens. Don't submit it. | |
| 30 | Workspace Trust guidance | Open the Workspace Trust link from Help in an untrusted folder. | VS Code's trust manager opens. | |

## Console (`airk workbench`)

| # | Check | How | Expected | Result |
| --- | --- | --- | --- | --- |
| 31 | Search and paging | `/search` on munarium, then `/more`. | Results say "N loaded · more available" when there are more, and "indexed version", never "generation". | |
| 32 | QA-run picker | Check a QA case. | You pick a witnessed run by name. You never type IDs or hashes. | |
| 33 | Records paging | List saved records when there are more than one page. | "More records available" appears with a count. | |

## VS Code and console controls proven only in parts

These controls passed in two halves: against the real service and in their own UI tests. The combined path was not driven end to end.

| # | Check | How | Expected | Result |
| --- | --- | --- | --- | --- |
| 36 | Impact: next changed-file page | In VS Code, run Impact on a large change in munarium, then load the next page and Show retained pages. | More changed files load in order. Retained pages reappear. | |
| 37 | Impact: evidence problem and retry | Run Impact while one evidence read fails, for example by stopping the service partway through. | A plain problem message with retry guidance appears, and no code. | |
| 38 | Related code: describe a change | Use Related code, then Describe a change, and type a short description. | Related files are listed for that description. | |
| 39 | Saved records: next page | In VS Code, list saved records when there are more than one page, then Load next page. | The next page loads. | |
| 40 | Console: formatted details (F3) | In `airk workbench`, select a result or activity and press F3. | Readable details open, not raw JSON. | |
| 41 | Console: more activity | In the console Run activity, load more activity and select an older entry. | Older events appear in order, and the selected entry opens. | || 42 | Evidence: Retry after a failed read | In Workbench (browser and VS Code), start an evidence read, stop the AIRK service partway through, start it again, then press Retry. | A plain failure message appears, then Retry reads the evidence successfully. | |
| 43 | Loading notices | On a busy service (for example while munarium reindexes), open browser Overview, Usage, a project, and an evidence read. | Each shows a short loading notice, keeps the previous Usage report visible while it reloads, and then shows the result. | |
| 44 | Usage retry delay | If the service refuses a Usage read and asks you to wait, read the message. | It says how long to wait before trying again, in plain words. | |
| 45 | Review scope changed | Start a review in browser Workbench, then change the selected folders before it finishes. | The review is refused with a plain explanation that the scope changed, and nothing is saved. | |

## Workbench controls the private fixture couldn't produce

| # | Check | How | Expected | Result |
| --- | --- | --- | --- | --- |
| 46 | Search edge states | In Workbench, search a folder that isn't indexed yet, search with no matches, and search while one folder is unavailable. | A loading notice, "no matches" and an error each read plainly. Skipped folders are listed with the reason. | |
| 47 | Copy to clipboard | Use Copy, Copy JSON and Copy Markdown on search results and exports, then paste into Notepad. | The pasted text matches what's shown, with no internal IDs in the Markdown. | |
| 48 | Agent profiles and skills | Open Manage agent profiles and skills. Add a skill with a name and text, then choose activity instructions and Use selected instructions. | The skill is saved and appears for that agent. The chosen instructions apply to the next turn. | |
| 49 | Editing level in VS Code | In VS Code Workbench, save a preferred editing level for an agent, reload, then clear it. | The level is kept after reloading and removed after clearing. | |
| 50 | Permission requests | Send a turn that makes Codex or Claude ask permission to edit. Allow once, then on a second turn Deny. | The request text reads plainly. Allow lets that one edit happen. Deny stops it, and the turn says so. | |
| 51 | Context limits and Preview again | Attach several large files to a message and preview it. | The preview says what was left out and why. Preview again refreshes it. | |
| 52 | Retry a failed agent turn | Make a turn fail (for example by stopping the agent CLI), then Retry. | A plain failure message appears, and Retry sends the same turn again. | |
| 53 | Reload project and record activity | Use Reload project, then open a query record's activity. | The project reloads with the same scope, and the record's activity is listed readably. | |
| 54 | Import conflicts | Import a records file that conflicts with existing records. | The source, the proposed count and each conflict are listed by name, and nothing is imported until you confirm. | |
| 55 | Save confirmations with citations | Save an editorial review and a run evidence review that have citations, including an omitted one. | The confirmation lists each citation, and any omitted citation with the reason. | |
| 56 | Refusals | Read a source outside the selected scope, and export evidence you aren't allowed to export. | A plain refusal with guidance appears. Technical details holds the rest. | |
## Management controls the private fixture couldn't produce

| # | Check | How | Expected | Result |
| --- | --- | --- | --- | --- |
| 57 | Long lists continue | With munarium indexed, page through long lists: indexes, folders, events, planned checks, saved defaults, sessions and an activity timeline. | Each "more" adds the next items in order and keeps the selected folder or index. | |
| 58 | Service start, stop and restart | In Service and recovery, stop, restart and start the service (from VS Code too), and check an original request afterwards. Restore the sign-in startup setting at the end. | Each result matches what the service actually did. Checking an original request never sends it again. | |
| 59 | Recorded sessions | After items 5 and 6, select a recorded run in Management, read its timeline, open its events from the removal review, then remove only that session. | Names and outcomes match the run. Only that session is removed. | |
| 60 | Agent sign-in and recording hooks | In Agents, check Codex and Claude Code, then turn activity recording on, repair it and turn it off for one client. | Connection, sign-in and hooks each report their own state. Only the reviewed client's configuration changes. | |
| 61 | Jobs: retry and cancel | Start a reindex and cancel it from Jobs and logs. Retry a failed job if one exists. | Names and phases are correct. Retry links to the exact failed job, and cancel affects only that job. | |
| 62 | Indexing rules | Open Check settings on an index that has extraction or semantic rules. | Each rule's path or matcher is shown beside its action. | |
| 63 | Disconnect an agent with a recovery copy | Disconnect one agent connection. | Only that connection is removed, and its original file is kept as a recovery copy. If no copy can be made, the message names the file and explains how to save one. | |
| 64 | Index start-up and Open Workbench | Open an index while it is still starting. Then, from Management, use Open Workbench on a different index. | The status updates when the index is ready. Workbench opens on the index you chose. | |
| 65 | Folder setup choices | Add a folder with an extra source and an exclusion, and try a folder AIRK refuses. | The refusal explains why and offers Retry or the folder chooser. The source and exclusion applied are the ones you reviewed. | |
| 66 | Index sets and cancelling settings | Use Make readable on an index that's in no index set. Open a semantic settings review, then cancel it. | The new and reused sets are named correctly. Cancel closes the review without changing anything. | |
| 67 | Source policy resolution | Change a folder's source policy and let it finish. Check it again afterwards. | Success replaces the earlier pending notices. Resume appears only while cleanup is still pending. | |
| 68 | VS Code start-up and session recovery | Stop the service, open VS Code, then start the service again. Let a Management session expire. | Messages name the current problem, and Retry and Reconnect bring you back. | |
| 69 | Scope controls with no folder open | Open VS Code with no workspace folder. Use the folder picker, the activity-recording client picker, and Open Workspaces from empty activity. | Each control opens or selects the named folder or client. | |
| 70 | Export save and Technical details | Save an export with a filename you choose, and open Technical details on a connection result. | The file is saved where you chose, with the shown contents. Technical details holds the exact result. | |
| 71 | Invalid agent policy | If a saved agent policy has an invalid entry, open both policy views and start an edit in VS Code without applying it. | Each warning names the setting, its scope and the allowed range, with units. Nothing changes until you apply. | |
## Upgrade and uninstall

| # | Check | How | Expected | Result |
| --- | --- | --- | --- | --- |
| 34 | Upgrade keeps indexes | Install the next 1.8.x build over this one. | The munarium index survives, and Workbench works straight away. | |
| 35 | Uninstall | Uninstall at the end of testing, if wanted. | AIRK is removed cleanly. Indexed source folders are untouched. | |
