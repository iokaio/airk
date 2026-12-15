# AIRK 1.9.1 manual checklist

Use the signed candidate on this Windows PC. First read the [installed suite receipts](../../development/testing/integrated-suite.md) and the [user test results](user-test-run.md#results). Those runs cover native search comparisons, saved records, service recovery, setup entry points and the nine agent combinations. This checklist covers the remaining observations that need a person at the controls or a native installer or console. The [1.9.0 checklist](../../campaigns/workbench-v2/ui-manual-verification-1.9.md) keeps its dated results.

- **Candidate and date** ____________________
- **Windows installer version and SHA-256** ____________________
- **VSIX version and SHA-256** ____________________
- **Starting version, service and login startup state** ____________________
- **Installed suite and user test receipts** ____________________

Use the disposable Windows installation and a separate private browser and VS Code profile. Index only the test fixtures. Use the published 1.9.0 predecessor where the upgrade calls for it. Keep verified copies before any approved agent settings changes. Have Claude Code, Codex and GitHub Copilot ready for the scheduled user test. Agents may also list Antigravity, and Gemini CLI is listed as unavailable in Workbench. Reuse the scheduled turns and their records. Prepare the fixtures and receipts before the sitting.

Allow about **60–80 minutes** for the Windows checks after preparation. Linux and macOS have their own sessions at the end. For each result record Pass, Fail, Blocked or Not run, with a receipt or a short note. Record timings where asked. Keep captures private.

## Windows

| Step | Open | Do | See | Result |
| --- | --- | --- | --- | --- |
| 1 | Candidate installer, from a fresh disposable slot | Check the plan for a first install, read the finish page and leave **Open AIRK Management to add your first folder** selected. Open **AIRK Management** from Start afterward. Read the opening line of the packaged README at normal desktop scaling. | Fresh setup skips **Earlier AIRK installations**. Both launches lead to **Overview**, where **Add a folder** is reachable. The finish instructions and README render clearly. | |
| 2 | Browser Workbench and VS Code **Workbench**, **Management** and **Help** | Switch to Light and navigate away and back. Close and reopen the browser page. In VS Code turn on a high-contrast theme, narrow the pane and navigate with the keyboard. | Light is retained without a dark flash. Each editor panel follows high contrast, explains the unavailable colour switch and keeps focus and controls visible. | |
| 3 | **Projects** in browser Management | Use **Open Workbench** on the intended fixture. Time a representative **Search** in VS Code from submission to usable results. Read the folder names and version on **Search** and **Evidence**, then copy a citation into Notepad. | The handoff opens the intended project. Record the time separately from the search and evidence verdicts. The shown and copied source, lines and version agree with the fixture. | |
| 4 | Workbench **Context** and **Preview outgoing turn** | In a prepared browser fixture, try an outgoing request above 64 KiB and below the item limit. Inspect per-item sizes. Remove enough evidence and preview again without sending. | The size warning keeps the message and evidence and disables Send until the request fits. | |
| 5 | Workbench **Evidence** on a kept fixture citation | If a read was interrupted in the scheduled service recovery, use **Retry** or **Try again** on that original read after the external Start. Compare the reopened passage with the saved lines and revision. | The initial failure explains what happened. The retry uses the original admissible citation and does not reveal a removed folder. | |
| 6 | Workbench **Records → New review → Review a witnessed test case** | Use the prepared witnessed run. Use the independently recorded **Expected executable SHA-256** and **Expected fixture SHA-256**. Mismatch each once, then use the correct values. | Each mismatch is refused before sign-off. The matching case refers to the selected run and the evidence actually witnessed. | |
| 7 | VS Code Management **Agents** and **Repair Agent Connections…** | Use the prepared private file for **Repair** and **Activity recording**. Compare the named changes before choosing the action. On the approved change, use **Copy recovery path** and compare the copied file with the saved original. | Each changed file has its own notice and working copy action. The final connection and hook results are separate and unrelated entries stay. Use A-11/A-13 receipts for a refused backup and an unconfirmed change; check the file before trying again. | |
| 8 | Browser Management **Agents** | Choose **Find installed agents**, then open **Folders searched** and inspect an absent client. Show the browser connection guidance beside VS Code's actual connection command. | The folders visited and absent client are understandable. Browser guidance points to VS Code without reporting a sign-in check it cannot make. | |
| 9 | Terminal Workbench with two fixture projects | Open **F1 Actions**, enter an invalid choice in the project picker and correct it. Use F3 on a selected result, page to older activity, open the older entry and use **F10 Exit** at the end. Compare the Action choices with the graphical Workbench. | The picker explains the bad choice and permits a correction. Details and earlier activity are readable. Navigation responds. The available console actions and the surface to use for the rest are discoverable. | |
| 10 | Disposable terminal Workbench with an unindexed fixture folder | Use the displayed setup action to add the test folder, then open it when ready. In a test draft use the trim action twice on the same excerpt, once by line number as described in the command's Help. | Successful Add stays successful. Repeated text and numeric trim are accepted and the preview describes the actual retained excerpt. | |
| 11 | Shell running the installed candidate | Open `airk workbench --web` with one then two fixture projects, and try a bad choice and a stopped service. Read the console handoff and browser address. Use `airk workbench send --preview-file` with the disposable reviewed fixture. Check refusal with no live terminal, then use the approved live terminal lane with a stand-in or a scheduled turn. | Each launch opens the intended project or lists choices with usable IDs. The terminal says what it is keeping open and why. Failures distinguish the unavailable service from a bad project. Reviewed send explains the live owner on refusal and accepts only the matching live review. | |

## Finding coverage

The IDs below point to rows in the [findings tracker](findings-tracker.md). A named suite or scenario receipt can carry the finding. Where a row has two platform observations, retain both. The two occurrences of AGY-IN-05 belong to different work packages and share the same final removal observation.

| Finding | Where to record the result |
| --- | --- |
| COP-B01 | Windows 1 and scenario M-01/M-02 |
| AGY-IN-01 | Windows 1 and Unix 1 |
| grok-002 | Windows 1 |
| ASTRA-045 | Windows 1 and Unix 1, with first fixture search |
| SOL-044 | Windows 1 |
| fable-INS-01 | Windows 1 |
| OPUS-046 | Windows 1 |
| grok-023 | Windows 1 and final removal, including the recorded file-in-use limitation |
| AGY-IN-02 | Windows 1 |
| AGY-IN-03 | Unix 1 |
| AGY-IN-04 | Unix 1 |
| ASTRA-015 | Installed 9.1–9.4 and 15.4; scenarios I-02 and I-07 |
| grok-035 | Unix 1, Mac consent leg |
| SOL-045 | Unix 1 |
| AGY-IN-05, WP-03 | Final removal, compare every installed hook client and unrelated entries |
| AGY-IN-07 | Windows 1 and Unix 1, packaged README |
| OPUS-045 | Windows 11, browser handoff and retained terminal |
| AGY-CLI-05 | The terminal cells of the user test and A-05 |
| SOL-040 | The terminal A-05 receipt |
| AGY-IN-05, WP-07 | Final removal, compare each removed client's hook list |
| SOL-041 | Windows 10 |
| SOL-042 | Windows 10 |
| AGY-CLI-01 | T-02 in both Windows console hosts |
| AGY-CLI-02 | T-03, including the disconnected draft |
| AGY-CLI-03 | Windows 11 |
| ASTRA-041 | Windows 11 |
| SOL-043 | Windows 11 |
| grok-024 | Windows 11 |
| AGY-CLI-06 | Windows 9 |
| AGY-CLI-07 | T-02 in both Windows console hosts |
| OPUS-044 | T-02 and Windows 9 |
| grok-033 | Windows 9 |
| fable-TRM-03 | Windows 11 |
| ASTRA-014 | Windows 9 |
| SOL-039 | Windows 9 and 11 |
| ASTRA-043 | T-02 in both Windows console hosts |
| ASTRA-044 | Windows 9 |
| fable-TRM-02 | Windows 9 and the browser, editor and terminal scenario receipts |
| AGY-CLI-09 | Windows 11 |
| grok-015 | Windows 11 |
| fable-BWB-08 | The approved 1.9.1 display is **Unknown**. No installed proof of a billing value is expected. |

Installed 6.14 and G-09 cover the sign-out note, two tabs and reopening AIRK. R-02 covers item counts. I-07 through I-10 carry the plain and interrupted upgrade, startup retention and ignored-option checks on Unix. 13.12 and scenario R-05 cover the browser import handoff and the Windows Save dialog. Installed 6.13 and scenarios S-11/S-12 cover removed and unconfirmed folders. Scenario G-07 covers folder defaults after reload. Installed 13.19 and 13.20 cover the two-project review and the private Codex Connect/Cancel flow. Scenarios A-08 and A-10 cover terminal sub-agents and revoking Full access acknowledgement. Use their recorded results for those behaviors.

## Linux and macOS

Use matching rehearsal receipts for I-04 and I-07 through I-10. For a missing leg, use a disposable login, public fixture sources and the documented native installer. These sessions take roughly **30–60 minutes per platform** with a retained index, excluding provisioning and repeated upgrade rehearsals.

| Step | Open | Do | See | Result |
| --- | --- | --- | --- | --- |
| Unix 1 | Candidate installer terminal and the packaged README | Read the first-run lines and follow them from a new terminal. Check an installation that creates the `~/.local/bin` link and one whose PATH needs an extra step. On the **Mac**, observe the consent request and open the named settings pane. Reach **Overview**, add or open the fixture and find an indexed passage. | The printed commands resolve to the installed candidate. PATH advice matches what was created. The next-step guidance and README render clearly. The Mac consent step names the settings pane that opens. | Linux: __ Mac: __ |
| Unix 2 | Browser Management **Agents** in the disposable Unix login | With a client available only through login PATH, choose **Find installed agents** three times. If the login starts `ssh-agent`, count its processes before and after. Check whether the same client is offered in Workbench **Agent**. | Discovery does not multiply login startup processes. Record separately what Management found and what Workbench can start. | Linux: __ Mac: __ |

## Removal last

| Step | Open | Do | See | Result |
| --- | --- | --- | --- | --- |
| Final | Windows **Settings → Installed apps → AIRK Service**, or the documented Linux/macOS uninstall command in its disposable lane | After every other check, remove AIRK under the approved retention choice. Use the installed keep-data and purge receipts for the other policy. Before testing a file-in-use refusal use only the designated disposable Windows slot. Check that the uninstaller has finished, then inspect the shortcuts, login setting, agent hooks and source files. | The selected retention policy matches what remains. The program, owned shortcut and owned hook entries are gone. Unrelated agent settings, custom shortcuts and source files stay. Any file-in-use limitation is recorded with its actual outcome. | Windows: __ Linux: __ Mac: __ |
