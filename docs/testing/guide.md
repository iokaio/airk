# Help test AIRK 1.10

AIRK makes a searchable copy of the text in folders you choose. It finds code and documents and shows where
each match came from. Your files stay unchanged, and AIRK sends nothing off your computer on its own.

Allow about 15 minutes to install AIRK and try a search, or up to an hour to explore. As you go, note
anything that feels wrong, confusing or slow. That is as useful to us as a failure. Choose
**[VS Code](#install-in-vs-code)** or **[the service alone](#install-the-service-alone)**. After
installation, start with case 1 on your route. Then try any of the others, including
[an optional agent test](#try-an-agent-on-either-route). Stop after any case to
[send feedback](#send-feedback) or [remove AIRK](#when-youre-done).

## Choose a folder

Use a small local copy of a project you can discuss in public, or an empty folder. Check hidden files for
secrets first. An index contains text from your files. You won't need an agent or an API key.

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

For **1.10.1**, use the candidate files or, after publication, get them from [AIRK downloads](https://airk.ioka.io/#downloads) or
[GitHub Releases](https://github.com/iokaio/airk/releases). Use the row for your computer. The VS Code
package includes the service installer. You need just one file.

| System | VS Code package | Service alone |
| --- | --- | --- |
| Windows x64 | `airk-1.10.1-win32-x64.vsix` | `airk-1.10.1-x86_64-pc-windows-msvc-installer.exe` |
| Mac with Apple silicon | `airk-1.10.1-darwin-arm64.vsix` | `airk-1.10.1-aarch64-apple-darwin-installer.dmg` |
| Mac with Intel | `airk-1.10.1-darwin-x64.vsix` | `airk-1.10.1-x86_64-apple-darwin-installer.dmg` |
| Ubuntu x64 | `airk-1.10.1-linux-x64.vsix` | `airk-1.10.1-x86_64-unknown-linux-gnu-installer.tar.gz` |

If you already use AIRK, read the [upgrade notes](../releases/release-1.10.1.md#install-or-upgrade) first.
Both routes use the same installation for your account.

### Install in VS Code

1. Use VS Code 1.140 or later. Open your test folder in a local window. Setup needs a trusted workspace. If
   you're unsure about the project, use the three sample files in a new folder instead.
2. In **Extensions**, choose **… → Install from VSIX…** and select your file. Alternatively, install
   [AIRK: Local Search for Coding Agents](https://marketplace.visualstudio.com/items?itemName=iokaio.airk)
   from the Marketplace. Check that the extension version is 1.10.1.
3. Open **AIRK Nav** in the Activity Bar and choose **Set up AIRK**. If you dismissed setup, press F1 and run
   **AIRK: Set Up or Repair AIRK**.
4. Check the version and installation folder. Select **Choose shortcut**, keep `rk` or select
   **No shortcut**, then select **Install**. A compatible installation is reused. If stopped, choose
   **Start service**.
5. Look for **Service running** in **AIRK Nav**. Opening a project alone leaves it unindexed. Continue with
   the [VS Code cases](#vs-code-cases).

### Install the service alone

You need a browser and a terminal. Use PowerShell on Windows or bash or zsh on macOS or Ubuntu. Run the
installer as yourself.

- **Windows** — Open the `.exe`. Review the program and data folders and shortcut, then finish setup. Leave
  **Open AIRK Management to add your first folder** selected to open Admin. Open a new PowerShell window.
- **macOS** — Open the `.dmg` and double-click `Install AIRK.command`. Terminal asks for the program folder
  and four storage folders. Press Enter at each to keep the location shown in brackets. Setup then prints
  its plan and installs. Eject the disk image when it finishes.
- **Ubuntu** — Open a terminal in the download folder. Run these commands without `sudo`. Press Enter at
  each folder question to keep the location shown in brackets, then press Enter at `Continue? [Y/n]`.

  ```sh
  tar -xzf airk-1.10.1-x86_64-unknown-linux-gnu-installer.tar.gz
  cd airk-1.10.1-x86_64-unknown-linux-gnu-installer
  ./install.sh
  ```

On Mac or Ubuntu, if setup prints an `export PATH=` line, run that line in the terminal you'll use. It
applies to that session only.

1. Run `airk service status`. Expect `Installation: complete` and `Service: running` with version 1.10.1. If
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

Expect Trip in **Folders** with a file count once indexing finishes. Did the terminal and page agree about
its progress?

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

The browser should explain why it can't open a local file. The location should identify `trip.txt` and the
line should say the orchard opens at nine. Did you have enough information to find the passage?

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

Both searches should now find your new line. Was it clear when the refresh finished?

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

This optional case checks whether an agent can cite a file you know. Use a client you already have, such as
Codex or Claude Code. Its provider may receive what it reads. Sharing applies to all local clients that can
reach AIRK under your account. Skip this case if you don't want to share Trip or change your client
settings.

1. Run **AIRK: Open Admin** or `airk open admin`. In **Folders**, expand Trip if needed. Beside
   **Available to AI agents**, choose **Change**.
2. Turn on the switch for Trip only, then choose **Review changes → Save sharing** after checking which
   files will be available.
3. Open **Agent setup** or run **AIRK: Open Agent Setup** in VS Code. Choose your **Client** and set
   **Default search location** to **Trip**. Choose **Connect**. Compare **In the file** with
   **After saving**. If there's already an AIRK entry, choose **Cancel** and skip to the sharing cleanup in
   step 6.
4. Choose **Save change → Test connection**. Look for **AIRK answered**. This tests AIRK. Start a new
   session in your client and approve the tools if you agree. Ask it “Use AIRK to find when the orchard
   opens. Cite the file and line. Don't change any files.”
5. Expect nine and a citation to `trip.txt`, line 1. Open **Usage** in Admin and look for the call under
   **7 days**. Could you tell whether the agent used AIRK?
6. If you added an entry, choose that client in **Agent setup**, then **Disconnect → Save change**. In
   **Folders**, choose **Manage exceptions** for Trip, switch it off, then
   **Review changes → Save sharing**.

## Known limits

- A map can take several seconds on a large project.
- If you move, rename or delete a watched folder, AIRK can remove its index and sharing settings. Turn off
  **Watch files** before moving it.
- A damaged or very complex Office document may be missing even when AIRK reports complete coverage.
- Linked settings files can prevent agent setup. A disconnected drive can block agent reads even in other
  folders.
- On Linux, install on Ubuntu itself. AIRK doesn't run in Docker.

See the [1.10.1 release notes](../releases/release-1.10.1.md#known-issues) for workarounds and other limits.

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
5. Check the preview for anything private, then submit the issue.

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
```

Here's a sample report for the title above.

> AIRK 1.10.0 from the Ubuntu 24.04 installer, Firefox. In Find I searched for orchard, chose File types →
> Only, entered .md and applied the filter. I expected just visit.md. Both times I tried, trip.txt stayed in
> the list. The terminal expression found only visit.md. No error appeared.

For conversation, open **Join the community** in Help or visit the
[Ioka Discord](https://discord.gg/hZXq6HgdYx).

## When you're done

Collect diagnostics first if you want them. Undo any test sharing and client entry
[in Agent setup and Folders](#try-an-agent-on-either-route).

- **VS Code** — In **Extensions**, find AIRK and choose **Uninstall**. This leaves the service, indexes and
  client settings in place.
- **Windows** — To remove the service, open **Settings → Apps → Installed apps**. Find **AIRK Service** and
  choose **Uninstall**. Select **Keep my indexes and settings (recommended)** to reuse them later or
  **Remove everything** to delete AIRK's local data.
- **macOS and Ubuntu** — To keep indexes and settings, leave AIRK installed and run `airk service stop`. To
  uninstall **and delete all its indexes and settings**, close other AIRK windows and commands, then run
  `airk service uninstall --yes --purge-indexes`.

Removing AIRK leaves your original files in place.
