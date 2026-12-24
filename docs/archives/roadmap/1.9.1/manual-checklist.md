# AIRK 1.9.1 manual checklist

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Date ________________

Allow **45–60 minutes** on Windows once the coordinator has set everything up. Allow **20–35 minutes** on each available Unix computer. Record what you see, even if a check fails.

## Before you start

The coordinator prepares the test windows and tells you when to do each check.

- A separate Windows test installation, the AIRK 1.9.1 installer and a VS Code window with the AIRK extension. The driver tries the installer first. Use the browser and VS Code windows the coordinator points out.
- The indexed `D:\code\github\munarium` project for read-only searches. The coordinator keeps its private ignored files out of search.
- Two separate test projects named **Harbor** and **Weather Desk**. Their folders are `D:\AIRK-check\Harbor` and `D:\AIRK-check\Weather Desk`. **Harbor** has a passage containing `harbor sample` and enough saved activity to page back.
- Test agent settings in the separate VS Code window, with one connection to repair and no connections to remove. An agent AIRK can detect and one it cannot find. The coordinator keeps copies of the settings before you change them. They put the earlier connection and recording files in `D:\AIRK-check\Before` for you to compare.
- Terminal windows prepared for one-project and two-project checks, and a saved message review at `D:\AIRK-check\preview.json`. The coordinator puts an unrelated shortcut and a separate agent setting in the test installation so you can see that removal leaves them alone.
- If you are doing Linux or macOS, two prepared Linux sessions for the command path check, the AIRK disk image on the Mac, and a folder called `Harbor` in your home folder on each computer. The coordinator tells you which agent is set up to be found only after signing in.

### 1. Finish setup and open AIRK

1. If the driver cannot use the installer, accept the license, keep the default folders and read the plan. Otherwise skip to step 6.
2. Select **Install**.
3. Read the last page.
4. Leave **Open AIRK Management to add your first folder** selected.
5. Select **Finish**.
6. Open **AIRK Management** from **Start**. After upgrade, check that there is still just one shortcut and open it again.
7. Read the first line of the packaged `README.txt` that the coordinator opened.

**You should see**

A first installation skips **Earlier AIRK installations**. **Finish** and the **Start** shortcut both open **Overview** in AIRK Management. **Add a folder** is visible. No console stays open. The last page tells you what to do next and the first line of the README has no garbled characters.

When the coordinator says startup is on, sign out of Windows and sign back in. Wait about a minute without opening AIRK. Check the whole desktop and taskbar. There should be no AIRK window, empty console or taskbar button. Keep a private picture. With the coordinator, list visible windows and check that one AIRK service is running. Reopen AIRK and check your earlier work.

- **Result** ☐ Pass ☐ Fail ☐ Not tried
- **Note** ________________________________________________________________

### 2. Check light and high-contrast colours

1. In browser Workbench, turn off **Dark** in the title bar.
2. Select **Evidence** in the Workbench menu.
3. Select **Search** in the same menu.
4. Close the browser tab.
5. In PowerShell, run `airk open`.
6. In VS Code, choose **Preferences: Color Theme** from the **Command Palette**.
7. Choose **Dark High Contrast**.
8. Look at each open **AIRK Workbench**, **AIRK Management** and **AIRK Help** tab.
9. Make the VS Code editor pane narrow.
10. Press **Tab** to move through the visible controls.

**You should see**

The browser stays light when you move between pages and when you open AIRK again. It does not flash dark first. The VS Code tabs follow the high-contrast theme. **Dark** cannot be changed there, and the title bar says **High contrast from VS Code**. In a narrow pane you can still see which control has focus and reach each control you need.

- **Result** ☐ Pass ☐ Fail ☐ Not tried
- **Note** ________________________________________________________________

### 3. Find a line in munarium

1. In browser AIRK Management, select **Projects** in the side menu.
2. Select **munarium**.
3. Select **Open Workbench** on that project.
4. In the prepared munarium window in VS Code, open **AIRK Workbench**.
5. Select **Search** in Workbench.
6. Type `pin_matrix_root` in **Search this project**.
7. Start timing when you select **Search**.
8. Stop timing when you can open the first result.
9. Select the result from `server/tools/matrix_pin.py`.
10. In browser Workbench, select **Evidence** in the menu.
11. Under **Find evidence**, choose **Read indexed lines** from **Task**.
12. Enter `server/tools/matrix_pin.py` in **Indexed file path**.
13. Enter `58` in **First line**.
14. Enter `63` in **Last line**.
15. Select **Read indexed lines**.
16. Open **Details** below the answer.
17. Open **Replies as JSON**.
18. Select **Copy JSON**.
19. Paste into Notepad.

**You should see**

The browser opens Workbench on **munarium**. The VS Code result identifies the file and its indexed version. The source in **Evidence** is the same file and shows lines 58 to 63. The pasted JSON matches the file and lines in the answer.

- **Result** ☐ Pass ☐ Fail ☐ Not tried
- **Time to the first usable result** __________ **Note** _______________________

### 4. Check copies of earlier agent settings

1. In the separate test window in VS Code, open **AIRK: Repair Agent Connections…** from the **Command Palette**.
2. Read the list of changes before choosing **Repair connections**.
3. Select **Repair connections**.
4. Copy the **Recovery path** from the file's row in **Recovery copies** on the **Agent connection repair** page.
5. Paste the path into File Explorer's address bar.
6. Compare the copy with the corresponding file in `D:\AIRK-check\Before`.
7. In VS Code AIRK Management, select **Agents**.
8. Select **Agent settings** for the prepared client.
9. Open **Activity recording**.
10. Choose **Repair activity recording…**.
11. Select **Repair activity recording** in the review.
12. Select **Copy recovery path** for the changed recording settings.
13. Paste the second path into File Explorer's address bar.
14. Compare the copy with the earlier recording file in `D:\AIRK-check\Before`.

**You should see**

The two reviews describe the changes before they happen. The connection report lists the earlier file under **Recovery copies**. **Activity recording** shows **Copy recovery path** for the earlier recording file. The copies match the earlier settings. The connection and recording results are shown separately. The unrelated setting remains in place.

- **Result** ☐ Pass ☐ Fail ☐ Not tried
- **Note** ________________________________________________________________

### 5. Check where AIRK looks for agents

1. In browser AIRK Management, select **Agents** in the side menu.
2. Select **Find installed agents**.
3. Open **Folders searched** below the **Detected agents** table.
4. Find the agent marked **Not found** in **Location**.
5. Read the connection instructions on the same page.
6. In VS Code, find **AIRK: Connect Coding Agent…** in the **Command Palette**.
7. Sign in once to the prepared Claude Code or Codex client. Refresh agents in Workbench. Check that it shows the new sign-in without a restart. Leave account names out of notes.

**You should see**

AIRK names the folders it looked in. It marks the missing agent clearly. The browser tells you to use VS Code for connection setup without claiming it checked whether you are signed in.

- **Result** ☐ Pass ☐ Fail ☐ Not tried
- **Note** ________________________________________________________________

### 6. Check terminal controls

1. In the prepared terminal with two projects, run `airk workbench`.
2. Type `999` in the project list and press **Enter**.
3. Enter the number shown next to **Harbor**.
4. Press **F1** for **Actions**.
5. Find **Search · Search indexed passages** in **Actions**.
6. Press **Esc** to return.
7. Enter `/search harbor sample`.
8. Use **Down** to select the result.
9. Press **F3** for **Full result**.
10. Enter `/trail current`.
11. Enter `/trail more`.
12. Select an older event.
13. Press **F10** for **Exit**.

**You should see**

The list explains that your first number has no project and lets you correct it. **Actions** helps you find Search. **Full result** shows readable details. The activity list loads older entries and the selected entry opens. **F10** exits the console.

**In both Windows Terminal and the older console**, try right-click paste and Ctrl+V. Paste several lines including `/send`, then a short line ending in Return. Both should wait for review. Never confirm `/send`. Compare with pasting one to three characters and pressing Enter yourself. Paste a single-line `/search harbor sample` and run only that search with F2 after review.

Watch one planned turn in each window. Resize by hand. Take private pictures of the whole window before and after the action. Check that text stays readable and each key or click acts once. Close a window during output only on the coordinator’s stand-in turn. Check together that its processes exit.

- **Result** ☐ Pass ☐ Fail ☐ Not tried
- **Note** ________________________________________________________________

### 7. Open browser Workbench from a terminal

1. In the terminal prepared with only **Harbor**, run `airk workbench --web`.
2. Read the message in that terminal.
3. Look at the project name in the browser.
4. In the terminal prepared with both projects, run `airk workbench --web`.
5. Run `airk workbench --web --project prj_00000000000000000000000000000001` in that terminal.
6. In the separate test installation, run `airk service stop`.
7. Run `airk workbench --web` there again.
8. Run `airk service start`.
9. Run `airk workbench send --preview-file "D:\AIRK-check\preview.json"`.
10. Go to the terminal Workbench with the prepared message.
11. In the open terminal Workbench, enter `/preview` on the prepared message.
12. Enter `/send` to see the review.
13. Press **Esc** without confirming.

**You should see**

With one project, the browser opens **Harbor**. With two, the terminal lists the projects and their IDs. The invalid ID and the stopped service give different explanations. The browser launch tells you to keep the terminal open for agent chat and identifies the working folder. The command with the saved preview file cannot send from that file. It tells you to run `airk workbench` and use `/preview` and `/send` there. No agent starts in this check.

- **Result** ☐ Pass ☐ Fail ☐ Not tried
- **Note** ________________________________________________________________

## Linux and macOS

Use only prepared computers. On the Mac keep the desktop check brief. Note anything you skip.

### Unix 1. Read the next step after installation

1. On Linux, in the prepared installer terminal, run `./install.sh`.
2. On the Mac, open **Install AIRK.command** from the AIRK disk image.
3. Read the last instructions shown by the installer.
4. Read the first line of the packaged `README.txt`.
5. If the Mac asks for approval, open **System Settings**.
6. Select **General**.
7. Select **Login Items**.
8. Allow **AIRK**.
9. Open a new terminal.
10. Run `airk open` in the Linux session with the prepared command link.
11. In the other Linux session, run `"$HOME/.local/lib/airk-service/bin/airk" open`.
12. In the Mac terminal prepared with AIRK on the command path, run `airk open`.
13. In **Overview**, select **Add a folder**.
14. Choose the **Harbor** folder in your home folder.
15. Select **Review setup**.
16. Select **Add folder** in the review.
17. Select **Open Workbench** for **Harbor** in **Projects** when it is ready.
18. In **Search**, look for `harbor sample`.

**You should see**

The installer tells you which command to run next and when you need a new terminal. The Linux instructions match whether an `airk` link was made in `~/.local/bin`. The Mac consent instructions name **Login Items**. The README opens without garbled characters. **Overview** leads to adding **Harbor**, and the first search finds its passage.

- **Linux result** ☐ Pass ☐ Fail ☐ Not tried
- **Mac result** ☐ Pass ☐ Fail ☐ Not tried
- **Note** ________________________________________________________________

### Unix 2. Find agents after login

1. In the terminal prepared for this check, run `pgrep -u "$(id -u)" -x ssh-agent | wc -l`.
2. In browser AIRK Management, select **Agents** in the side menu.
3. Select **Find installed agents**.
4. Select **Find installed agents** two more times.
5. In the same terminal, run `pgrep -u "$(id -u)" -x ssh-agent | wc -l` again.
6. In browser Workbench, open the **Agent** menu.
7. Note whether the agent shown in Management also appears in Workbench.

**You should see**

Repeated discovery does not leave more copies of `ssh-agent` running. Record separately what Management finds and what Workbench offers to start.

- **Linux result** ☐ Pass ☐ Fail ☐ Not tried
- **Mac result** ☐ Pass ☐ Fail ☐ Not tried
- **Note** ________________________________________________________________

## Remove AIRK last

### Final. Remove the test installation

1. On Windows, open **Settings → Apps → Installed apps**.
2. Find **AIRK Service**.
3. Choose **Uninstall** from its menu.
4. Read the first question. It should say the next window lets you keep or remove your data. Choose **No** and check that nothing changes. Start again and choose **Yes**.
5. In the second window, check that **Keep my indexes and settings** is selected. Read the **Remove everything** warning and cancel. Repeat with **Keep** and choose **Uninstall**. Only on the separate disposable copy, try **Remove everything** with the coordinator. Check the refusal for external storage and follow the review before trying again.
6. On a prepared Linux or Mac installation, run `airk service uninstall --yes --purge-indexes` after the coordinator confirms that installation's indexes can be deleted.
7. Wait for the uninstaller to finish.
8. Check that **AIRK Management** is gone from **Start** after each removal, before reinstalling.
9. Check that the unrelated shortcut remains.
10. Check that AIRK is no longer set to start when you sign in.
11. Check the saved comparison files with the coordinator.

**You should see**

On Windows, Keep preserves indexes and settings. Remove everything deletes the test indexes and settings and leaves the source folders alone. The Linux or Mac command removes the indexes for that test installation. The program and its shortcut are gone after either choice. AIRK's entries that record agent activity are removed. Other agent settings, unrelated shortcuts and source files stay. If a file in use prevented removal, record what the uninstaller showed.

- **Windows result** ☐ Pass ☐ Fail ☐ Not tried
- **Linux result** ☐ Pass ☐ Fail ☐ Not tried
- **Mac result** ☐ Pass ☐ Fail ☐ Not tried
- **Note** ________________________________________________________________

## Appendix for the coordinator

The table maps all open rows in the [findings tracker](findings-tracker.md) to checks. The coordinator records versions, SHA-256 values, starting state, installed suite evidence and user test results in [user-test-run.md](user-test-run.md#results). The two AGY-IN-05 rows track separate work packages.

| Finding | Where to record the result |
| --- | --- |
| COP-B01 | Windows 1 and scenario M-01/M-02 |
| AGY-IN-01 | Windows 1 and Unix 1 |
| grok-002 | Windows 1 |
| ASTRA-045 | Windows 1 and Unix 1, with the first search in Harbor |
| SOL-044 | Windows 1 |
| fable-INS-01 | Windows 1 |
| OPUS-046 | Windows 1 |
| grok-023 | Windows 1 and final removal, including the recorded file-in-use limitation |
| AGY-IN-02 | Windows 1 |
| AGY-IN-03 | Unix 1 |
| AGY-IN-04 | Unix 1 |
| ASTRA-015 | Installed 9.1–9.4 and 15.4; scenarios I-02 and I-07 |
| grok-035 | Unix 1, Mac consent check |
| SOL-045 | Unix 1 |
| AGY-IN-05, WP-03 | Final removal, compare every installed hook client and unrelated entries |
| AGY-IN-07 | Windows 1 and Unix 1, packaged README |
| OPUS-045 | Windows 7, browser handoff and retained terminal |
| AGY-CLI-05 | The terminal cells of the user test and A-05 |
| SOL-040 | The terminal A-05 receipt |
| AGY-IN-05, WP-07 | Final removal, compare each removed client's hook list |
| SOL-041 | T-01, prepared terminal Add and trim |
| SOL-042 | T-01, prepared terminal Add and trim |
| AGY-CLI-01 | T-02 in both Windows console hosts |
| AGY-CLI-02 | T-03, including the disconnected draft |
| AGY-CLI-03 | Windows 7 |
| ASTRA-041 | Windows 7 |
| SOL-043 | Windows 7 |
| grok-024 | Windows 7 |
| AGY-CLI-06 | Windows 6 |
| AGY-CLI-07 | T-02 in both Windows console hosts |
| OPUS-044 | T-02 and Windows 6 |
| grok-033 | Windows 6 |
| fable-TRM-03 | Windows 7 |
| ASTRA-014 | Windows 6 |
| SOL-039 | Windows 6 and 7 |
| ASTRA-043 | T-02 in both Windows console hosts |
| ASTRA-044 | Windows 6 |
| fable-TRM-02 | Windows 6 and the browser, editor and terminal scenario receipts |
| AGY-CLI-09 | Windows 7 |
| grok-015 | Windows 7 |
| fable-BWB-08 | The approved 1.9.1 display is **Unknown**. No installed proof of a billing value is expected. |

Installed 6.14 and G-09 cover the sign-out note, two tabs and reopening AIRK. R-02 covers the context item and attachment byte limits. I-07 through I-10 cover the plain and interrupted upgrade, startup retention and ignored-option checks on Unix. 13.12 and R-05 cover the browser import handoff and the Windows Save dialog. Installed 6.13 and S-11/S-12 cover removed and unconfirmed folders. G-07 covers folder defaults after reload. Installed 13.19 and 13.20 cover the two-project review and the private Codex Connect/Cancel flow. A-08 and A-10 cover terminal sub-agents and revoking Full access acknowledgement.

Astra runs the four prepared checks taken out of the owner's sitting without starting an agent. The attachment-size check is R-02, the evidence retry is R-03, the witnessed test case is R-10 and terminal Add and trim are T-01.
