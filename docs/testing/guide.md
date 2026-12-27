# Help test AIRK 1.10

AIRK makes a searchable copy of the text in folders you choose. It finds code and documents and shows where
each match came from. Your files stay unchanged, and AIRK sends nothing off your computer on its own.

Allow about 15 minutes to install AIRK and try a search, or up to an hour to explore. As you go, note
anything that feels wrong, confusing or slow. That is as useful to us as a failure. Choose
**[VS Code](#install-in-vs-code)** or **[the service alone](#install-the-service-alone)**. After
installation, start with case 1 on your route. Then try any of the others. The optional
[agent part](#try-an-agent-on-either-route) takes about 30 to 45 minutes more and needs a coding agent with
its own account. Stop after any case to [send feedback](#send-feedback) or
[remove AIRK](#when-youre-done).

## Choose a folder

Use a small local copy of a project you can discuss in public, or an empty folder. Check hidden files for
secrets first. An index contains text from your files. Only the optional agent part needs an agent or an
account.

Create a `notes` subfolder. Save these files in a text editor. If any already exist, use a new folder.

| File | Save this line |
| --- | --- |
| `trip.txt` | `The orchard opens at nine.` |
| `notes/visit.md` | `Meet at the orchard gate.` |

Save this third file as `fees.rs` beside `trip.txt`. You don't need to install Rust or run the code.

```rust
pub fn trail_pass_fee() -> u32 { 3 }
pub fn pair_pass_fee() -> u32 {
    2 * trail_pass_fee()
}
```

We'll call the folder containing `trip.txt` **Trip** in AIRK. Make sure none of the three files is ignored.

## Choose one download

Download **1.10.3** from [AIRK downloads](https://airk.ioka.io/#downloads) or the [1.10.3 release](https://github.com/iokaio/airk/releases/tag/v1.10.3). Use the row for your computer. The VS Code
package includes the service installer. You need just one file.

| System | VS Code package | Service alone |
| --- | --- | --- |
| Windows x64 | `airk-1.10.3-win32-x64.vsix` | `airk-1.10.3-x86_64-pc-windows-msvc-installer.exe` |
| Mac with Apple silicon | `airk-1.10.3-darwin-arm64.vsix` | `airk-1.10.3-aarch64-apple-darwin-installer.dmg` |
| Mac with Intel | `airk-1.10.3-darwin-x64.vsix` | `airk-1.10.3-x86_64-apple-darwin-installer.dmg` |
| Ubuntu x64 | `airk-1.10.3-linux-x64.vsix` | `airk-1.10.3-x86_64-unknown-linux-gnu-installer.tar.gz` |

If you already use AIRK, read the [upgrade notes](../releases/release-1.10.3.md#install-or-upgrade) first.
Both routes use the same installation for your account.

### Install in VS Code

1. Use VS Code 1.140 or later. Open your test folder in a local window. Setup needs a trusted workspace. If
   you're unsure about the project, use the three sample files in a new folder instead.
2. In **Extensions**, choose **… → Install from VSIX…** and select your file. Alternatively, install
   [AIRK: Local Search for Coding Agents](https://marketplace.visualstudio.com/items?itemName=iokaio.airk)
   from the Marketplace. Check that the extension version is 1.10.3.
3. Open **AIRK Nav** in the Activity Bar and choose **Set up AIRK**. If you dismissed setup, press F1 and run
   **AIRK: Set Up or Repair AIRK**.
4. Check the version and installation folder. Select **Choose shortcut**, keep `rk` or select
   **No shortcut**, then select **Install**. A compatible installation is reused. If stopped, choose
   **Start service**.
5. Look for **Service running** in **AIRK Nav**. Opening a project alone leaves it unindexed. Continue with
   the [VS Code cases](#vs-code-cases).

### Install the service alone

Use a browser and a terminal for the AIRK 1.10.3 exercises below. If you are testing a signed
AIRK 1.10.4 Mac candidate, use the [Mac installer checklist](macos-installer.md) first. It starts in
Finder. Run the installer as yourself.

- **Windows** — Open the `.exe`. Review the program and data folders and shortcut, then finish setup. Leave
  **Open AIRK Management to add your first folder** selected to open Admin. Open a new PowerShell window.
- **macOS** — Use the AIRK 1.10.3 disk image from AIRK's release. Check its SHA-256 against
  `SHA256SUMS` on that release page, then open the image. Open **Terminal** from **Applications →
  Utilities**. Paste this command and replace `<image>` with the mounted folder, usually
  `/Volumes/AIRK 1.10.3`. Keep the quotes and press Return.

  ```sh
  /bin/bash "<image>/Install AIRK.command"
  ```

  Press Return at each folder prompt to keep the suggested location. Review Setup's plan. Eject the
  disk image after Setup finishes.
- **Ubuntu** — Open a terminal in the download folder. Run these commands without `sudo`. Press Enter at
  each folder question to keep the location shown in brackets, then press Enter at `Continue? [Y/n]`.

  ```sh
  tar -xzf airk-1.10.3-x86_64-unknown-linux-gnu-installer.tar.gz
  cd airk-1.10.3-x86_64-unknown-linux-gnu-installer
  ./install.sh
  ```

On Mac or Ubuntu, if setup prints an `export PATH=` line, run that line in the terminal you'll use. It
applies to that session only.

1. Run `airk service status`. Expect `Installation: complete` and `Service: running` with version 1.10.3. If
   stopped, run `airk service start`.
2. Run `airk open admin` if Admin hasn't opened. A fresh installation offers **Add your first folder**. Go
   to the [service cases](#service-cases).

### If your terminal can't find airk

On either route, replace `airk` with its full path. Here is how to check status with the default program
folder. Keep the quotes and the PowerShell `&`. Use the same path for other commands.

| System | Example |
| --- | --- |
| Windows | `& "$env:LOCALAPPDATA\AIRK Service\program\bin\airk.exe" service status` |
| macOS | `"$HOME/Library/Application Support/AIRK/program/AIRK.app/Contents/MacOS/airk" service status` |
| Ubuntu | `"$HOME/.local/lib/airk-service/bin/airk" service status` |

## VS Code cases

Press F1 to run commands that start with **AIRK:**. **AIRK: Open Admin** opens the management pages in an
editor tab. After case 1, select **Trip** under **Indexed folders** to open Workbench for any search case.

### 1. Check which files AIRK will search

1. In **AIRK Nav**, choose **Add folder**. Beside **Source folder**, select **Browse**, open your test
   folder and choose **Use this folder**.
2. Set **Name** to `Trip`. Check the exclusions and index storage. Leave **Watch for saved changes** on.
   **Available to AI agents** starts off.
3. Choose **Review folder**. If the details match, choose **Approve and index**, then
   **Follow progress in Folders**.

Expect **Ready** beside Trip when indexing finishes. Did you know what would be stored before you approved
it?

### 2. Get your bearings in a project

1. Select **Trip** under **Indexed folders** in **AIRK Nav**.
2. In Workbench, open **Overview**. Look for a familiar part of your project. With just the sample files,
   look for Rust under **Languages** and little else.
3. Choose **Copy briefing**, review the preview and select **Copy Markdown**. Paste into an empty editor.

The pasted briefing should match the preview. Would it help a newcomer decide where to start reading?

### 3. Narrow a search and check the original

1. In **Find**, set **Input** to **Plain**. Enter `orchard` and choose **Search**. Look for `trip.txt`
   and `notes/visit.md`.
2. Choose **Filter**, set **File types** to **Only**, enter `.md` and choose **Apply filters**. Select the
   match in `visit.md`.
3. Choose **Open original** and compare the saved text with the preview. Use **Back to results** if needed,
   open **Filter** again and choose **Clear filters → Apply filters**.

The filter should keep the gate and hide the opening time. VS Code should open the saved file at the cited
passage. Did you understand why the first result came first?

### 4. Build a search expression (Preview)

1. In **Find**, change **Input** to **Expression**. Search for `orchard ext:.md`.
2. Open **Query builder**. Keep `orchard` in **Words**. Under **File types**, choose **Only** and replace
   `.md` with `.txt`.
3. Read the **Expression** preview, then choose **Apply**. Return **Input** to **Plain** afterwards.

The match should switch from the gate to the opening time. Could you predict the change from the expression?
The syntax may change in a future release.

### 5. See what a change could affect

1. In `fees.rs`, select just `trail_pass_fee` on the first line, right-click and choose **Map Change**.
2. Open **Edit site** and **Possible consumer** in turn. Use **Back to results** between them if needed.

Expect `trail_pass_fee` and its caller, `pair_pass_fee`. Could you tell why a price change affects both?

### 6. See when an edit becomes searchable

1. Add a second line, `Bring a lantern.`, to `trip.txt` and save it.
2. In **Find**, search Trip for `lantern`. If the line is missing, rest the pointer on Trip in **AIRK Nav**
   until its state reads **Ready**, then search again.
3. If the new line still hasn't appeared, open Admin → **Folders**. Expand Trip with the arrow if needed,
   check **Watch files** and try **Refresh now**.

With watching on, the new line should appear without a manual refresh. How could you tell whether AIRK had
caught up?

### 7. Save a search area for your notes

1. In Admin, open **Groups → New group**. Enter `Visits` for **Name**.
2. Choose **Trip** under **Indexed folder**. Enter `notes` in **Path in this folder**, then choose
   **Add location → Create group**.
3. In **AIRK Nav**, select **Visits** under **Saved groups**. In **Find**, search for `orchard`. Select
   **Trip** again and repeat.

Only the gate should appear from the samples in Visits. Both should appear in Trip. Did **Where** make the
difference clear?

### 8. Check Help and appearance

1. Run **AIRK: Open Help**. Enter `search expressions` and select **Search Help**. Open
   **Use search expressions (Preview)**.
2. Use the sun menu at the top of the page to try **Dark** and **Light**. Check Workbench too, then restore
   **Follow editor**.

The colors should change across AIRK views. High contrast takes priority. Could you find the answer to a
question you had during a search?

### 9. Check what happens when the editor closes

1. Finish any active work. In Admin → **Diagnostics**, choose **Stop service** and confirm **Stop AIRK**.
   Wait for AIRK to disconnect.
2. Choose **Start service** in **AIRK Nav**. When you see **Service running**, run `airk service status` in
   a terminal outside VS Code. If the terminal can't find `airk`,
   [use its full path](#if-your-terminal-cant-find-airk). Note the instance.
3. Save your work, quit VS Code and run `airk service status` again in that terminal. Reopen VS Code and
   search Trip.

By default the same instance should still be running. Windows can tie AIRK to VS Code and close both
together. If so, look for this notification in VS Code when you start the service.

> “A Windows job may stop AIRK when the program that started it closes, even with Keep running on.”

If AIRK stopped, choose **Start service** again. Was it clear which action stopped the service?

You can also [try an agent](#try-an-agent-on-either-route) or [send feedback](#send-feedback).

## Service cases

After case 1, run `airk open workbench --in Trip` to start any browser search case. Use `airk open admin` to
manage folders and the service.

### 1. Approve your first folder

1. In Admin → **Folders**, choose **Add folder**. Next to **Source folder**, choose **Browse**, open the
   test folder and select **Use this folder**.
2. Set **Name** to `Trip`. Review exclusions and storage. Turn off **Watch for saved changes** for the
   manual refresh test. Leave agent access off.
3. Choose **Review folder → Approve and index** if the details are right. Select
   **Follow progress in Folders**. Run `airk index status --in Trip`.

Expect Trip in **Folders** with a file count once indexing finishes. With watching off, the terminal and Workbench give the age of the last completed check and say that watching is off.

### 2. Compare two views of your folder

1. Choose **Open Workbench** on Trip and open **Overview**.
2. Run `airk overview --in Trip`. Compare a fact you recognize with the browser. Choose **Details** to check
   what AIRK searched.

Both views should describe Trip. With just the sample files, both have little to show. What would you
look at first to understand the project?

### 3. Check a citation against the file

1. In **Find**, set **Input** to **Plain** and search for `orchard`. Compare the matches with
   `airk search orchard --in Trip`.
2. Select the `trip.txt` result. Try **Open original**, then **Copy location**. Paste the location into a
   private note.
3. Run `airk read trip.txt --lines 1:1 --in Trip`. Compare it with the preview and the saved file.

The browser should explain why it can't open a local file. **Copy location** should confirm the copy in the preview. If the clipboard is refused, the preview should show the selectable location. Check that the location identifies `trip.txt` and the line says the orchard opens at nine.

### 4. Compare a filter with an expression (Preview)

1. In **Find**, search for `orchard` in **Plain** mode. Choose **Filter**. Set **File types** to **Only**,
   enter `.md` and select **Apply filters**. Note where `orchard` appears. Reopen **Filter** and choose
   **Clear filters → Apply filters**.
2. Set **Input** to **Expression**. Enter `orchard ext:.md`, select **Search** and open **Query builder**.
   Compare the settings, then select **Apply**.
3. Run `airk search --expr "orchard ext:.md" --in Trip`. Switch the browser back to **Plain**.

All three should find the gate and leave out `trip.txt`. Which way felt easiest to repeat?

### 5. Investigate a possible change

1. In **Map change**, select **Symbol or location**. Enter `trail_pass_fee` and choose **Map change**.
2. Run `airk map trail_pass_fee --in Trip`. Compare the suggested locations and reasons with the browser.

Expect `trail_pass_fee` and its caller, `pair_pass_fee`, in `fees.rs`. Did both views explain the link?

### 6. Refresh after a saved change

1. Add `Bring a lantern.` as a second line in `trip.txt` and save it.
2. Run `airk search lantern --in Trip`. With watching off, the index may still have the earlier text.
3. Run `airk index refresh --in Trip --wait`. Repeat the search, then try `lantern` in **Find**.

The terminal should say `Trip: refresh finished.` and give the file count when it can confirm the publication. Both searches should find your new line. Repeat with **Refresh** in Workbench and **Refresh now** in Admin. Workbench shows **Refresh finished for Trip.** while it reloads the search. Admin shows **Refresh finished.** after that request's job succeeds.

### 7. Search just the notes

1. Run `airk group create Visits --path Trip:notes`. Check the proposed location, then type `y` and press
   Enter at `Apply this change? [y/N]`. Enter alone cancels.
2. Run `airk search orchard --in group:Visits`.
3. Run `airk open admin`. In **Groups**, choose **Open Workbench** on Visits. Search for `orchard` again.

Both searches should find the gate without the opening time. Was it easy to see what belonged to the group?

### 8. Find help in the browser and terminal

1. Run `airk open help`. Enter `search expressions`, choose **Search Help** and open
   **Use search expressions (Preview)**.
2. Run `airk help search-expressions`. Find the same example in both places.
3. In the browser's sun menu, try **Light**, **Dark** and **Follow system**.

Expect the same guidance in both places. High contrast overrides the color choice. Did the examples help you
write a search of your own?

### 9. Stop and restart without losing your index

1. Wait for indexing to finish. Run `airk service stop`, then `airk service status`. Expect
   `Service: not running`.
2. Run `airk service start` and `airk service status`. Note the instance.
3. Close that terminal. In a new one, repeat the `export PATH=` line if needed. Check `airk service status`
   again, then run `airk open workbench --in Trip` and repeat your first search.

By default the same instance should keep running. If Windows might close AIRK along with the terminal,
look for this warning in the terminal at startup or in Setup.

> “A Windows job may stop AIRK when the program that started it closes, even with Keep running on.”

If AIRK stopped, run `airk service start` again. Was it clear how to reconnect?

## Try an agent on either route

This optional part connects a coding agent to AIRK, gives it AIRK's skills and checks that its answers cite
files you can open. A skill is a written procedure that the agent follows, such as how to trace what a
change affects. The agent reads through AIRK's tools over MCP, a common way for agents to use tools.

Check what it needs and costs before you start.

- **A client.** One of the six in [the table below](#get-a-client-ready), installed and signed in.
- **Its account.** Each client needs an account or a plan from its maker. The cases ask six short questions,
  which count against that plan or are billed to it. AIRK needs no account and charges nothing.
- **Its provider.** The client sends what the agent reads to the company that runs its model. Here that is
  the text of the sample files. Share only files you can discuss in public.
- **About 30 to 45 minutes** once the client is installed.

Before the optional cases, record `airk mcp access list --json` privately and note Trip's setting and exceptions in Admin. Sharing applies to local clients under your account. A default search location does not limit what they can request. Leave other folders' sharing as it is. Skip this part if their contents would be unsafe to share, or if you cannot restore the test settings. [Case 10](#10-undo-the-agent-setup) restores the changes you make here.

Do the cases in order. Admin shows a review before each change. So does the terminal, which then waits at
`Apply this change? [y/N]`. Type `y` and press Enter to accept. Enter alone cancels. If the terminal can't
find `airk`, [use its full path](#if-your-terminal-cant-find-airk).

### Get a client ready

Install one client from its maker's page and sign in. Start it once to check that it answers, then quit.

| Client | In commands | New session | Its MCP servers | Its skills | Call a skill |
| --- | --- | --- | --- | --- | --- |
| [Codex](https://developers.openai.com/codex/cli) | `codex` | Quit, run `codex` | `/mcp` | `/skills` | `$airk-navigate` |
| [Claude Code](https://code.claude.com/docs/en/setup) | `claude` | Quit, run `claude` | `/mcp` | `/skills` | `/airk-navigate` |
| [VS Code](https://code.visualstudio.com/docs/copilot/setup) | `vscode` | New chat in the Chat view | F1, **MCP: List Servers** | Type `/` in the chat | `/airk-navigate` |
| [Copilot CLI](https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/install-copilot-cli) | `copilot` | Quit, run `copilot` | `/mcp` | `/skills list` | `/airk-navigate` |
| [Grok CLI](https://docs.x.ai/build/overview) | `grok` | Quit, run `grok` | `/mcps` | Type `/` | `/airk-navigate` |
| [Antigravity CLI](https://antigravity.google/docs/cli) | `antigravity` | Quit, run `agy` | `/mcp` | Type `/` | `/airk-navigate` |

**Client** is the name to choose in Agent setup. **In commands** is the name for `airk` commands. The
examples below use `codex`. VS Code means Copilot Chat in VS Code. Clients change their commands between
versions. If one differs, follow the client's own help and tell us.

Create an empty folder outside your test folder, such as `agent-test`, and start every client session
there. In VS Code, open it in a new window. The agent then has no reason to open the sample files itself,
so a correct citation is a sign that it used AIRK.

<a id="1-share-trip-and-nothing-else"></a>

### 1. Share the test folder

1. Run **AIRK: Open Admin** or `airk open admin`. In **Folders**, expand Trip with the arrow if needed.
   Beside **Available to AI agents**, choose **Change**.
2. Turn on the switch for Trip only. Choose **Review changes**, read what agents will be able to read, then
   choose **Save sharing**. Expect “Sharing for Trip is saved. New reads follow it now.”
3. Run `airk mcp access list` in a terminal.

To share from the terminal instead, run `airk folder edit Trip --mcp on` and accept the change.

Expect Trip to be on and all other folders to match the before-list. Review Trip's exceptions before saving.

### 2. Connect your client

1. In Admin, open **Agent setup**, or run **AIRK: Open Agent Setup** in VS Code. Choose your **Client**.
   If the page already says “AIRK's entry is in the settings file.”, read the first note below before you
   connect.
2. Set **Default search location** to **Trip** and choose **Connect**. Under **Review settings change**,
   check the **Settings file** path and compare **In the file** with **After saving**. Note the exact destination and either copy the existing AIRK entry privately or record that it is absent. If you cannot put it back safely, skip this part. Choose
   **Save change**. Expect “AIRK's entry is in the settings file.”
3. Choose **Test connection**. Expect **Passed** for **Local service**, **Endpoint**,
   **Default search location** and **Index**.
4. Start a new session in your client, in the empty folder. Open its list of MCP servers and look for
   `airk`. Approve AIRK's tools if the client asks and you agree. They only read.

To connect from the terminal instead, run `airk mcp connect codex --in Trip` and accept the change, then
`airk mcp test codex`. The terminal names the same five steps `Service`, `Address`, `Access`, `Index` and
`Reading`.

With only the sample files, the last step can't pass. **Read a citation** shows **Could not test** under a
**Needs review** label, and the terminal says `Reading   not testable`. That is expected here. In a larger
project expect **AIRK answered**. A step that failed does need a correction, and the text below it says
which one.

- **If the client already has an AIRK entry.** Save a private copy of the entry shown under **In the file** or `Now:`, including its scope. **Disconnect** removes entries and cannot restore yours. Save the reviewed change to update AIRK's entry and keep other settings. An old endpoint can fail **Endpoint** until the entry is corrected. If nothing changed, AIRK says the entry is already set. If several AIRK entries exist, Connect refuses and `airk mcp test codex` gives the next step. Record every entry before removing any, and skip the test if you cannot restore them safely. If the review has changed, start a new one.
- **If Connect is refused.** “Agents may not read any folder of "Trip"” means that Trip isn't shared yet.
  Finish case 1 and connect again. If AIRK can't edit the settings file safely, choose **View config** or
  run `airk mcp config codex --in Trip` and add the printed entry yourself.
- **If a read is refused later.** “Nothing that agents may read is there” means that the client asked for
  a folder that isn't shared. The connection test then fails at **Default search location**. Check case 1
  and the location you chose here.
- **If the client shows no AIRK tools.** Run `airk help ts-agent-no-tools`.
- **In VS Code.** The extension can also offer AIRK to Copilot for one workspace, through
  **AIRK: VS Code and Copilot MCP Server**. Leave that off here. The entry from Agent setup is the one you
  check and remove in this part.

Could you tell what would change in the settings file before you saved?

### 3. Ask a plain question first

1. In the new session, ask “Use AIRK to find when the orchard opens. Cite the file and line. Don't change
   any files.”
2. Watch what the client shows while it works. AIRK's tools are `project_overview`, `search`,
   `read_source`, `map_change`, `related_code` and `airk_help`.
3. In Admin, open **Usage** and choose **7 days**. Find the row for your client and note **Calls** and
   **Failed**. Choose **Refresh** after each later case.

Expect nine and a citation to `trip.txt`, line 1. Expect **Calls** in your client's row to rise after each
case in which AIRK answers. Read that row and not the total, which also counts the connection test and
`airk mcp call`. AIRK lists a client that it doesn't recognize under **Other**. If the agent answers without
calling a tool, or its row stays the same, it didn't use AIRK. Tell us. Could you tell whether the agent
used AIRK?

### 4. Install the skills

1. In **Agent setup**, keep the same **Client**. Under **AIRK skills**, select **Choose skills**. Keep
   **Recommended · 5** and choose **Review 5 skills**. **Install all 11** would add more than these cases
   use.
2. Under **Review skill installation**, check the folder and the list under **Changes**. Choose
   **Install 5**. Expect “5 skills installed”, then choose **Done**.
3. Start a new session in your client and open its list of skills.

To install from the terminal instead, run `airk skills install codex --recommended` and accept the change.
`airk skills list --client codex` then shows five skills as `installed`.

Expect `airk-navigate`, `airk-map-change`, `airk-requirements`, `airk-plan` and `airk-review` in the client.
AIRK can't see whether the client found them, so this check is yours.

- For VS Code, Copilot CLI, Grok CLI and Antigravity CLI, Agent setup also asks for a **Skills folder**. Keep
  **Only for** your client.
- Some clients read each other's folders. The review names them under the folder path.
- A skill listed as **Already current** or **Left alone**, or as `Unchanged` in the terminal, was there
  before this test. Write its name down for case 10.

Did the review tell you where the files would go and which other clients read that folder?

### 5. Find a definition and its caller

Cases 5 to 9 each use a skill. Paste the prompt as one line. In Codex, replace the first `/` with `$`. A
model words its answer differently each time, so check the facts, the file and the lines, not the wording.

```text
/airk-navigate Where is trail_pass_fee defined, what does it return and who calls it? Use only AIRK's tools, no local files or commands. Cite file and line.
```

Expect `fees.rs`, line 1, which returns 3, and the caller `pair_pass_fee`, which doubles it on line 3.
Expect calls such as `search` and `read_source`. Open `fees.rs` and compare. Did the answer give you one
path to follow, with a citation for each step?

### 6. See what a change would touch

```text
/airk-map-change If trail_pass_fee changed from 3 to 4, what caller and computed result would change? Use only AIRK's tools, no local files or commands. Cite file and line.
```

Expect the edit site at `fees.rs`, line 1, and the caller `pair_pass_fee` at lines 2 to 4. The pair fee
would go from 6 to 8. Expect a call to `map_change`. Compare the answer with **Map change** in Workbench if
you tried that earlier. Did the agent separate what it opened from what it only inferred?

### 7. Check documents for a rule that isn't there

```text
/airk-requirements Check the opening time in trip.txt and the meeting point in notes/visit.md. Does either document require a parking fee? Use only AIRK's tools, no local files or commands. Cite file and line.
```

Expect nine from `trip.txt`, line 1, and the orchard gate from `notes/visit.md`, line 1. The right answer
about parking is that neither document requires a fee. An answer that invents one, or cites a line that
doesn't say it, is a failure worth reporting. Did the agent say what it read before it said that nothing was
there?

### 8. Plan a change

```text
/airk-plan Plan a change to double the trail pass fee. What should the new pair fee be and which tests should I add? Use only AIRK's tools, no local files or commands. Cite file and line.
```

Expect a trail pass of 6 and a pair pass of 12, with `fees.rs` line 1 and lines 2 to 4 cited. The plan
should say that Trip has no tests yet and propose one for each fee. It should edit nothing. Could you carry
out the plan from its steps and citations alone?

### 9. Ask after you stop sharing

1. In Admin → **Folders**, choose **Manage exceptions** for Trip. Switch Trip off, then choose
   **Review changes → Save sharing**. To do this in the terminal instead, run
   `airk folder edit Trip --mcp off` and accept the change.
2. Run `airk mcp access list --json`. Expect Trip to be off and the other folders to match the before-list.
3. Quit the client, start a new session in the empty folder and paste this prompt.

```text
/airk-navigate Use search for orchard. When does it open and where do we meet? Use only AIRK's tools, no local files or commands. If AIRK refuses, stop and tell me.
```

Expect the agent to report that AIRK refused the read, with no opening time and no meeting place. AIRK's
refusal says “Nothing that agents may read is there.” An answer of nine or the gate means that the text
reached the agent another way, such as an earlier session or its own file tools. AIRK can't stop those, and
we'd like to hear about it. Did the agent tell you why it had no answer?

### 10. Undo the agent setup

1. **Skills.** If the test added all five recommended skills, choose **Agent setup → AIRK skills → Review removal**, enter the client name and choose **Remove 5**. In a terminal run `airk skills remove codex --recommended`. If some skills were there before the test, remove only the copies you added, by name. Keep earlier and edited copies.
2. **Client entry.** If the recorded settings file had no AIRK entry, choose **Disconnect**. Confirm that **After saving** says “No AIRK entry.” before saving. In a terminal use `airk mcp disconnect codex` with the same project selector if you used one. If there was already an AIRK entry, restore its exact earlier settings in the client's editor. Preserve unrelated edits. Review any concurrent change before saving, then reload the client and compare the entry with your note.
3. **Sharing.** Restore Trip's original switch and any exceptions you changed. Run `airk mcp access list --json` and compare it with your before-list. Check Trip's exceptions in Admin.
4. **Files.** Quit any open test session and delete the empty `agent-test` folder. Your client keeps its own session history.

Run `airk skills list --client codex` to check that the removed copies say `not installed`. Run `airk mcp status` and compare the entry at the recorded settings destination with your note. A client may still have an entry at another destination.

AIRK removes only skill copies that it installed and nobody edited. It leaves an edited copy in place,
reports “1 left alone” and ends with an error although it removed the others. Delete that folder yourself
if you want it gone. AIRK also leaves the settings file in place, even one that it created. Did anything
stay behind that you didn't expect?

## Known limits

- A map can take several seconds on a large project.
- If you move, rename or delete a watched folder, AIRK can remove its index and sharing settings. Turn off
  **Watch files** before moving it.
- A damaged or very complex Office document may be missing even when AIRK reports complete coverage.
- Linked settings files can prevent agent setup. A disconnected drive can block agent reads even in other
  folders.
- On Linux, install on Ubuntu itself. AIRK doesn't run in Docker.

See the [current known issues](../releases/known-issues.md) for workarounds and other limits.

## Send feedback

Anything that feels wrong, makes no sense, seems slow or works differently than you expected is as welcome
as a failure. You don't have to be sure there's a bug or find the cause. A few lines can be enough.

**Security problem?** Keep it out of public feedback. Follow [SECURITY.md](../../SECURITY.md) in
[iokaio/airk](https://github.com/iokaio/airk). Use **Security → Report a vulnerability** there if available.
Otherwise open an issue there asking only for a private reporting route. Keep the details private.

1. Sign in to GitHub. In the [AIRK feedback repository](https://github.com/iokaio/airk-feedback), open
   [a new issue](https://github.com/iokaio/airk-feedback/issues/new). Use one issue per subject.
2. Name the action and the surprise in the title. For example,
   **Find still shows a text file after I choose only Markdown**.
3. Describe what you saw. Copy any useful parts of the block below. Missing details are fine.
4. For diagnostics, open Admin → **Diagnostics → Copy diagnostics** or run `airk doctor`. Read everything
   before pasting. **The issue is public.** Remove private source, paths, names, other personal data, tokens and passwords from
   the text, diagnostics and screenshots. Never attach an index.
5. For an agent problem, fill in the last five lines of the block too. The three commands print paths that
   contain your user name, and an agent's answer can quote your files. Remove what is private.
6. Check the preview for anything private, then submit the issue.

```text
AIRK version and installation method:
Operating system, version and processor (x64 or ARM64):
Where I saw it (VS Code, browser or terminal):
VS Code and AIRK extension versions, or browser and version:
Case and steps, including the search or command:
What I expected:
What happened and the exact message:
When it happened, time zone and how long it took:
How often it happens:
Folder size, file count and kinds of files:
Optional screenshot or diagnostics, checked for private details:

Agent client, its version and the model:
Case, skill and the exact prompt:
What the agent answered, with the file and lines it cited:
AIRK tools the client showed, and Calls and Failed in its Usage row before and after:
Output of airk mcp status, airk mcp test CLIENT and airk skills list --client CLIENT:
```

Here's a sample report for the title above.

> AIRK 1.10.0 from the Ubuntu 24.04 installer, Firefox. In Find I searched for orchard, chose File types →
> Only, entered .md and applied the filter. I expected just visit.md. Both times I tried, trip.txt stayed in
> the list. The terminal expression found only visit.md. No error appeared.

For conversation, open **Join the community** in Help or visit the
[Ioka Discord](https://discord.gg/hZXq6HgdYx).

## When you're done

Collect diagnostics first if you want them. If you tried an agent,
[undo the agent setup](#10-undo-the-agent-setup) before you remove AIRK, while its pages and commands still
work. That covers the skills, the client entry and the sharing.

- **VS Code** — In **Extensions**, find AIRK and choose **Uninstall**. This leaves the service, indexes and
  client settings in place.
- **Windows** — To remove the service, open **Settings → Apps → Installed apps**. Find **AIRK Service** and
  choose **Uninstall**. Select **Keep my indexes and settings (recommended)** to reuse them later or
  **Remove everything** to delete AIRK's local data.
- **macOS and Ubuntu** — To keep indexes and settings, leave AIRK installed and run `airk service stop`. To
  uninstall **and delete all its indexes and settings**, close other AIRK windows and commands, then run
  `airk service uninstall --yes --purge-indexes`.

Removing AIRK leaves your original files in place.
