<!-- SPDX-License-Identifier: Apache-2.0 -->
# AIRK help documents

## getting-started
action: Find an answer in your own files
words: start, first use, begin, new user, quick start, tutorial, first folder, first search, what is airk, overview, introduction, how it works

AIRK searches the code and documents on this computer and shows where each answer comes from. It reads your files and never changes them. No account, model download or Internet connection is needed.

1. Open AIRK with `airk open`. The first time, it opens **Admin** with **Add your first folder**.
2. Choose one folder. Check its exact location, what is left out and where the index is stored, then approve it.
3. When the first index is ready, open **Workbench** and type a few words that stand together, a name or an ID.
4. Select a result. The preview shows the original lines, slide or cells and says if they still match the saved file.

### In a terminal

```
airk folder add ./exporter --name Exporter
airk search "settlement date" --in Exporter
airk map write_payout_row --in Exporter
```

AIRK shows evidence. It does not run your tests, change your code or decide for you.

This manual is also under **Help** in the browser. `airk help sharing --web` opens one topic there.

Next: `airk help indexing`, `airk help searching`, `airk help map-change`.

## installation
action: Install AIRK
words: install, setup, set up, download, installer, vsix, extension, zip, linux, macos, windows, silent, unattended, without prompts, offline, which package, shortcut, rk

Choose an offline package for your platform.

- **VS Code package (.vsix):** the extension with AIRK setup.
- **Standalone installer:** the service, `airk` and browser pages.
- **Portable ZIP:** run from an extracted folder. See `airk help portable`.

The VS Code package and standalone installer share one AIRK installation. See `airk help existing-vsix` if the extension came first.

### Standalone installer

On a Mac, open the AIRK disk image. For AIRK 1.10.4 or later, double-click **Install AIRK**. Review the folders, select **Install**, then choose **Open AIRK Management** to add your first folder. Setup can make the `airk` command available in new Terminal windows by updating your login startup file. The review names the file when Setup will edit it.

If macOS says it cannot verify **Install AIRK**, close the alert and download a fresh disk image for your Mac from https://airk.ioka.io/#downloads. If the alert returns, stop and report the message.

For AIRK 1.10.3 or earlier on a Mac, or if you use Terminal or automation, use the command on the mounted image. Use a disk image from the AIRK release and replace `<image>` with its mounted folder, such as `/Volumes/AIRK 1.10.3`.

```
/bin/bash "<image>/Install AIRK.command"
```

On Windows and Linux, review the folders and shortcut in the installer. The Mac Terminal installer can offer `rk`. For a fresh Linux or Mac Terminal installation, `--login-startup` starts AIRK at sign-in. On Mac it needs someone present. Compatible updates keep the sign-in choice.

### Check the result

Run `airk doctor` for versions and service status. With `airk doctor --json`, find paths under `data.location`. Choose what to index with `airk help indexing`. For damaged program files, see `airk help repair`.

## existing-vsix
action: If you already installed the VS Code extension
words: existing vsix, already installed, extension first, vs code, reuse, check again, set up airk, service missing, versions differ, extension and installer

In a local VS Code window, select AIRK Nav in the Activity Bar, then **Open Admin**. Check the extension version, the service version, the program folder and the service status. Then choose the case that matches.

- **The service is running and compatible.** Select **Open Workbench**. The `airk` command and the browser pages are ready. If you run the matching standalone installer, it offers **Reuse** and keeps your locations, settings, indexes and shortcut.
- **The service and its command are missing.** Approve the setup shown in Admin. You can also run the standalone installer once and then select **Check again**.
- **A compatible service is stopped.** Select **Start service**.
- **The installation is damaged.** Review **Repair** at the recorded location.
- If AIRK 1.9 is installed, this extension cannot use or upgrade it. Download the AIRK 1.10 standalone installer for your computer from https://airk.ioka.io/#downloads and run it. Return to VS Code and choose **Check again**. Setup leaves the old indexes and settings in place and starts with empty storage. Add your folders again to rebuild the indexes and review agent access.
- **The versions differ.** Read the compatibility result. Keep a compatible service, or follow the steps in `airk help upgrades`. If the installed service is newer than the extension, keep it and update the extension.
- **You want to try the portable ZIP.** Stop the installed service first and close AIRK windows. Your installed copy keeps its own indexes and settings.

## portable
action: Run AIRK from a ZIP
words: portable, zip, extract, without installing, rk.cmd, launcher, unblock-file, zone.identifier, alternate streams, manual recovery, private object, foreign access

Extract into a new folder using its real path. In PowerShell, from the download folder, replace `NAME.zip` with the downloaded filename. The `icacls` step removes inherited access from the new folder and grants your account full control.

```
$zip = 'NAME.zip'
$destination = Join-Path $env:LOCALAPPDATA 'AIRK Portable'
if (Test-Path -LiteralPath $destination) { throw 'Choose a new destination folder.' }
Unblock-File -LiteralPath $zip
New-Item -ItemType Directory -Path $destination -ErrorAction Stop | Out-Null
icacls $destination /inheritance:r /grant:r "${env:USERDOMAIN}\${env:USERNAME}:(OI)(CI)F"
if ($LASTEXITCODE -ne 0) { throw 'Could not make the destination private.' }
Expand-Archive -LiteralPath $zip -DestinationPath $destination
Set-Location -LiteralPath $destination
.\rk.cmd open
```

On Linux or macOS, from the download folder, replace `NAME.zip` with the ZIP for your system.

```
destination="$HOME/airk-portable"
mkdir -m 700 "$destination" &&
  unzip NAME.zip -d "$destination" &&
  cd "$destination" &&
  ./rk open
```

For `airk: alternate streams require manual recovery`, unblock the ZIP before extracting again. For `airk: private object grants foreign access`, use a new folder and run `icacls` before extracting on Windows or `mkdir -m 700` on Linux and macOS.

Approve source folders in **Admin**. The copy keeps its storage in `.airk-portable`. If another copy is running, stop it from its own **Admin** first.

The launcher also accepts `doctor`, `.\rk.cmd service stop` (`./rk service stop`), and bundled skills: `.\rk.cmd skills list`, `.\rk.cmd skills show NAME`, or `.\rk.cmd skills guide CLIENT` on Windows and `./rk skills list`, `./rk skills show NAME`, or `./rk skills guide CLIENT` on Linux and macOS. Other commands need an installed AIRK.

## upgrades
action: Upgrade to a new version
words: upgrade, update, new version, newer, version, roll back, rollback, downgrade, cancelled upgrade, failed upgrade, interrupted, move from 1.9, 1.9

For AIRK 1.9, see **Moving from AIRK 1.9** below.

1. **Check first.** Open **Diagnostics** in Admin or run `airk doctor --json` and look under `data.location` for the installed paths. For a portable copy use its own launcher. Note the version, the program folder and the data folder. Let indexing finish. Keep the old package.
2. **Upgrade with the steps for your package.** Updating the extension never replaces the AIRK service by itself.
3. **Check again.** Compare the service and command versions, the folders and groups, the exclusions, the shortcut and the MCP choices. Open a citation that you know in Workbench. Delete nothing until this works.

After updating, run Refresh now and wait for it to finish before moving or renaming an excluded folder. If you already moved or renamed it, exclude its new path too.

A compatible upgrade preserves your sign-in choice and a saved Stop.

- The VS Code package came first: `airk help upgrade-vsix`
- The standalone installer came first: `airk help upgrade-installer`
- Portable ZIP: `airk help upgrade-portable`

### If an upgrade stops

Run the same installer again. It continues the saved operation or prints the command that does. A cancelled or failed upgrade keeps the last verified installation recoverable. An installer never replaces a newer AIRK with an older one.

### Moving from AIRK 1.9

Run the standalone installer from https://airk.ioka.io/#downloads. It replaces AIRK 1.9 and starts with an empty folder list. For old storage, see `airk help upgrade-installer`. Approve your source folders again, review what agents can read and wait for the indexes. A new portable ZIP starts with its own storage. If Setup refuses a portable registration, see `airk help portable-registration`. For scripts, see `airk help moving-to-1-10`.

## portable-registration
action: Setup refuses an old portable registration
words: portable registration, refused, older zip, retired portable setup, backing up, install

If Setup reports an old portable registration, close any old AIRK installer or uninstaller. Move only the active registration file named in the message into a private backup outside the installation metadata directory, then try again.

If Setup names a second file, back it up the same way. Keep the extracted folder and its own install record in place. Choose different managed installation folders if the old locations are occupied.

## upgrade-installer
action: Upgrade with the standalone installer
words: upgrade installer, newer installer, run setup again, upgrade at the recorded location, linux upgrade, mac upgrade, windows upgrade

Run the newer installer for the same platform. For Mac steps by version, see `airk help installation`. Review the recorded folders and approve the update. If you also use the extension, open **Admin** in VS Code and check compatibility. When both packages are new, the second one finds the finished upgrade and reuses it.

If another tab, such as Chat, disappears when you select AIRK, right-click the tab row and select that tab in the list. VS Code hides an unticked tab while another tab is open.

Before and after the upgrade, follow the checks in `airk help upgrades`.

If Setup refuses an unsupported storage schema, it leaves your files in place. To start with empty storage, follow `airk help uninstall-airk` to remove the old indexes and settings, then install again and add your folders.

### Storage from AIRK 1.9

Setup replaces the managed 1.9 program on Windows, macOS and Linux and starts 1.10 with an empty folder list. The upgrade leaves the 1.9 indexes and service state in place without reading them, and uninstalling 1.10 leaves them there too. Once 1.10 works, you can delete the old folders at the defaults below or at the locations you configured in 1.9.

| Default 1.9.0 folders | Index data | Service state |
| --- | --- | --- |
| Windows | `%LOCALAPPDATA%\AIRK Service\data\indexes` | `%LOCALAPPDATA%\AIRK Service\state\service` |
| macOS | `~/Library/Application Support/AIRK/data/indexes` | `~/Library/Application Support/AIRK/state/service` |
| Linux | `~/.local/share/airk/indexes` | `~/.local/state/airk/service` |

AIRK 1.10 keeps its own data in a `trim` folder alongside the old storage, so do not delete the parent folders `AIRK Service`, `AIRK` or `airk`.

## upgrade-portable
action: Upgrade the portable ZIP
words: portable upgrade, new zip, extract, move folder, import portable data, portable version, go back, unblock-file, alternate streams, manual recovery, private object, foreign access

Stop the old copy from its folder with `.\rk.cmd service stop` on Windows or `./rk service stop` on Linux and macOS.

On Windows, unblock the ZIP with `Unblock-File`, create a new folder in local app data and use `icacls` to make it private before extracting with `Expand-Archive`. Open it with `.\rk.cmd open` from that folder. On Linux and macOS, make a new folder under your home with `mkdir -m 700`, unzip there, change to that folder and run `./rk open`. See `airk help portable` for the commands.

If you see `airk: alternate streams require manual recovery`, unblock the ZIP before extracting it again. If you see `airk: private object grants foreign access`, choose a fresh destination and make it private with the `icacls` or `mkdir -m 700` step before extracting.

The new copy starts with empty storage. Approve your source folders again and build their indexes. To go back, stop the new copy and start the old one. Keep each copy in its original folder. If its path or drive letter changes, move it back or extract a new copy and add your folders again.

Use the launcher with `open`, `doctor`, and `.\rk.cmd service stop` (`./rk service stop`). To read bundled skills, use `.\rk.cmd skills list`, `.\rk.cmd skills show NAME` and `.\rk.cmd skills guide CLIENT` on Windows, or `./rk skills list`, `./rk skills show NAME` and `./rk skills guide CLIENT` on Linux and macOS.

## upgrade-vsix
action: Upgrade when the VS Code package came first
words: update extension, upgrade vsix, install from vsix, offline extension update, review upgrade, extension version, reload

Update the extension in VS Code. Offline, open **Extensions**, choose **Install from VSIX** and select the new package for your platform. Reload if VS Code asks.

If AIRK 1.9 is installed, this extension cannot use or upgrade it. Download the AIRK 1.10 standalone installer for your computer from https://airk.ioka.io/#downloads and run it. Return to VS Code and choose **Check again**. Setup leaves the old indexes and settings in place and starts with empty storage. Add your folders again to rebuild the indexes and review agent access.

For AIRK 1.10 or later, open **Admin** and compare the versions. If an upgrade is needed, select **Review upgrade** and approve it. The extension uses the installer inside the package.

If another tab, such as Chat, disappears when you select AIRK, right-click the tab row and select that tab in the list. VS Code hides an unticked tab while another tab is open.

Before and after the upgrade, follow the checks in `airk help upgrades`.

## repair
action: Repair an installation
words: repair, damaged installation, missing program file, changed program file, broken install, reinstall, checksum, sha256, deleted by hand, leftover uninstall entry

Run `airk service repair` to see what is wrong. It names each missing or changed program file and the installer that you need. Then run the installer for the installed version again, or add `--installer` and the path of that file to the command. On Linux also add `--sha256` and the SHA-256 value from the SHA256SUMS file on the release page. If the installer finds damage it offers **Repair**, which places the program files again and keeps your indexes, settings and shortcut. If Setup reports a changed program file, move it to another folder before trying again. On a Mac, if a file inside AIRK.app is missing or changed, move the whole AIRK.app to another folder before the repair.

If the settings database is missing or damaged, use the standalone installer. It shows where it keeps the old folders and asks before resetting damaged settings. Add your folders again afterward.

AIRK cannot be removed while a program file is missing or changed. The removal stops before it changes anything and names the file. Repair AIRK first, then remove it.

If installed AIRK files were deleted by hand on Windows, running Setup again replaces the leftover AIRK **Installed apps** entry, sign-in startup task, user `PATH` entry and Start menu shortcut once Setup confirms the deleted folder and uninstaller are gone on a connected, readable drive. If that drive is disconnected or no longer exists, a folder cannot be read, or the uninstall entry was modified, Setup stops and names the exact step that unblocks it. On Linux and macOS, Setup replaces a dangling `~/.local/bin/airk` link, orphaned CLI shortcut and leftover `airk-service-*` sign-in unit pointing to a deleted AIRK folder while leaving unrelated commands untouched.

## uninstall-airk
action: Remove AIRK
words: uninstall, remove airk, delete airk, remove extension, clean up, delete data, remove everything, keep my indexes, install again, portable remove

First disconnect your agents, so that they do not keep an entry for a service that is gone: `airk mcp disconnect codex`.

Removing the extension leaves the AIRK service, the `airk` command and your data in place. Removing the AIRK installation leaves the extension, which then shows that AIRK is not installed.

- **Extension.** Remove it in VS Code.
- **Installed AIRK on Windows.** Use **Installed apps** in Windows Settings. Deleting indexes and settings is a separate choice. If you keep them, the next installation uses them again. AIRK indexes a folder again if its index has an older format. If this version cannot use the kept data, Setup starts with new storage, leaves the old files in place and tells you to add your folders again. Choose other folders in Setup to start empty.
- **Installed AIRK on Linux and macOS.** Run `airk service uninstall --yes --purge-indexes`. This also deletes the indexes and settings.
- **Portable copy.** Stop it with its own launcher, then delete its folder. Its indexes and settings are inside that folder.

Removing AIRK never deletes your source files.

After a finished installation, update or removal, Setup clears verified copies from earlier finished runs too. If Setup cannot delete a file, it shows where it is, its size if known and what you can do. Keep recovery folders for an installation or removal that still needs to finish.

On Windows, older setup copies are under `%LOCALAPPDATA%\airk-setup-recovery-*`. On Linux and macOS, look for `~/.airk-setup-recovery.*`. If Setup names an old Linux or macOS folder that has only a setup image and logs without a request, you can delete that folder when all AIRK Setup and removal programs are closed. Leave the small lock files, records that protect kept data, and any folder that holds files you need.

## privacy
action: What stays on this computer
words: privacy, local, private, cloud, network, internet, telemetry, data, who can read, source files changed, where is my data, storage location, secrets, usage counts, count of agent calls

AIRK reads the folders that you approve, builds its indexes on this computer and answers from them. It sends no source text, questions or usage data anywhere. It needs no account and downloads no model.

- **Your files are only read.** AIRK never edits, moves or deletes them.
- **The index holds text from your files.** It is stored in a private folder of your account. **Admin**, then **Diagnostics**, shows where.
- **Agent tool calls.** AIRK keeps the UTC day, agent family, tool, folder ID, and call and failure counts for 30 days. It keeps no questions, paths, arguments, results or time of day. AIRK infers the agent family from the program's self-reported name, which does not verify who called. Your own browser and terminal searches are excluded, except `airk mcp call`. Only you can read the counts. In your browser or VS Code Management, open **Admin**, then **Usage**. Choose 7 or 30 UTC days, filter by folder and use **Copy as CSV** to copy the current view. A call counts once for the agent and once for each folder it uses. Purging an index deletes its folder counts.
- The browser pages come from the service on this computer. Other sites cannot use them.
- **Your agent is a separate program.** When you let agents read a folder, they receive text from it, and your agent may send that text to its own provider. New folders are closed to agents until you turn them on.

Any program on this computer that reaches the agent address can read what you made available to agents. On a shared computer, keep sensitive folders off. See `airk help sharing`.

Logs can hold file paths and error text. Read them before you send them to someone.

## about-ioka
title: Who makes AIRK, and under what license?
words: license, licence, apache, apache-2.0, ioka, iokaio, open source, who made airk, notice, legal, copyright

AIRK is the independent Artifact Indexing and Retrieval Kernel: local indexed evidence for coding agents, with original locations, hashes and exact revision identities.

AIRK is an open-source project by Ioka LLC under the iokaio identity. Coding agents assist implementation under human design, verification and release authority. Original source and documentation are Apache-2.0; dependency notices retain their licenses.

Website: https://ioka.io/airk
Downloads: https://airk.ioka.io/index.html
Source: https://github.com/iokaio/airk
User feedback: https://github.com/iokaio/airk-feedback/issues/new
Contribution guidance: https://github.com/iokaio/airk/blob/main/CONTRIBUTING.md

## about-inspiration
title: Where did AIRK's design come from?
words: munarium, vcp, inspiration, history, attribution, design origin, credits, notice file

Munarium's extraction and provenance work and VCP's coding-agent retrieval experiments informed the design. Ioka's history records VCP paused on October 6, 2026 as its scope became too extensive alongside Munarium. Their implementation and orchestration stacks are not incorporated. The inspiration record and the NOTICE file preserve attribution.

## indexing
action: Index a folder
words: index, index a folder, add folder, folder add, approve, first index, index my code, storage, what gets indexed, file types, skipped files, pdf, languages, progress, indexing status, refresh, rebuild, keep current

An index is a private, searchable copy of approved text.

1. Open **Admin**, then **Folders**, and select **Add folder**.
2. Choose the folder. Review its exclusions, storage and watching. AIRK looks for another storage location if its suggestion is in use.
3. Select **Review folder**, read it, then select **Approve and index**. The review notes overlapping folders and generated files (`airk help generated-files`). Too large? See `airk help folder-size`.

In a terminal, `airk folder add` shows the same review and asks first. Add `--exclude docs/old/` to leave paths out:

```
airk folder add ./exporter --name Exporter
airk index status --in Exporter
```

To see your folders, use `airk folder list`. `airk folder show Exporter` gives the details of one, and `airk folder tree --in Exporter` its directories.

### What is included

- Source code, tests and configuration
- Text and Markdown
- Word, Excel and PowerPoint files

PDF files are not indexed. Diagnostics and search results name unreadable formats. Scans and pictures have no searchable text.

To leave something out, see `airk help index-exclude`.

### Keep it current

New folders start with watching on. A refresh checks for saved changes. The earlier index stays available until the refresh finishes.

```
airk index refresh --in Exporter --wait
```

A waited refresh reports completion and gives the file count if it confirms the publication. In **Folders**, **Refresh now** shows **Refresh finished.** when the job succeeds.

Use `airk index rebuild --in Exporter` only when AIRK says so. It reads every file again. To see first how much disk space the new index needs, without changing anything:

```
airk index rebuild --in Exporter --preview --json
```

## index-exclude
action: Leave files out of an index permanently
words: exclude, exclusion, permanent, ignore, skip, leave out, do not index, never index, node_modules, target, build output, drafts, secret files, exclude folder, exclude markdown files

To hide files for one search, see `airk help search-hide-files`.

**When you add a folder,** open **Exclusions** and choose a subfolder or a file. In a terminal repeat `--exclude`:

```
airk folder add ./exporter --name Exporter --exclude target/ --exclude docs/drafts/
```

**For a folder you already added,** open **Admin**, then **Folders**, choose the folder and select **Exclusions**. In a terminal:

```
airk folder edit Exporter --exclude docs/drafts/
```

- Use `/` between path parts. End a subfolder path with `/` to exclude everything in it.
- AIRK can track a folder you excluded individually through moves and renames within the same source. Copies are new folders. File, size and group rules follow paths.
- After updating, run Refresh now and wait for it to finish before moving or renaming an excluded folder. If you already moved or renamed it, exclude its new path too.
- AIRK removes the excluded text from the index. Your files stay where they are.
- An exclusion always wins over an ignore file. Exclusions do not accept wildcards. For patterns such as `*.pdf`, see `airk help ignore-files`.
- With an exclusion, AIRK leaves out nested Git worktrees and submodules. Add each one as its own folder.
- AIRK adds some when a folder is too large: `airk help folder-size`.
- For logs: `airk help generated-files`.

**Folders**, **Exclusions** and `airk index status` show missing paths and tracked moves. The original path stays excluded. If AIRK says it can’t track a folder, exclude its new path after a move or rename.

To keep a subfolder searchable for yourself but closed to agents, use an exception instead: `airk help sharing`.

## folder-size
action: Index a folder that is too large
words: too large, too big, size limit, file limit, large folder, big folder, too many files, leave out subfolders, left out because of the size, choose what to leave out, measure, folder does not fit

AIRK can index only so many files and so much text from one folder.

**When you add a folder,** the review measures it. If it is too large, AIRK marks enough subfolders to leave out. Change the marks if you want and select **Leave out and review again**. If you leave out nothing, the first indexing stops, and AIRK then tries to leave out enough by itself. In a terminal, `airk folder add` prints the `--exclude` options to add.

**When a folder you added is too large,** AIRK leaves out subfolders by itself and refreshes the index. Searches do not find what is in them. **Folders** in Admin and `airk index status` name each one with its size and the limit.

To leave out something else, select **Choose what to leave out**, then **Choose something else**. Pick files or a folder further down. The review shows whether the folder then fits. When you confirm, AIRK refreshes the index. In a terminal:

```
airk folder edit Exporter --replace-size-exclusion testdata/ --exclude testdata/raw/
```

- AIRK never changes your own exclusions. What it left out stays out until you change it.
- Generated files go first: `airk help generated-files`.
- If you only remove such an exclusion and the folder is still too large, AIRK leaves the subfolder out again.
- If no choice is enough, or the next refresh fails for size too, AIRK says so and changes nothing. Exclude some of the folder yourself, then refresh it.
- Measuring ends after about 25 seconds. The review then says that it is not known whether the folder fits.
- One limit counts the text that AIRK takes out of the files. It is checked only while AIRK indexes, so a folder that fits in the review can still be too large.

For your own exclusions, see `airk help index-exclude`.

## generated-files
action: Leave out logs and other generated files, or keep them
words: generated files, generated, logs, log files, run output, written by a program, keep logs, missing logs, index logs, site-packages, python packages, suggestion, leave them out, index them all

Generated files are files that a program wrote by itself, such as logs. AIRK leaves them out of a new folder, and searches do not find what is in them. Your files stay as they are.

AIRK knows them by their names, such as `run-2026-12-01T10-30-00.123.json`, and only if a folder has at least 50 of them and almost nothing else. The installed packages of a Python environment count too. Source code and documents stay in the index.

**In Admin,** the review of a new folder shows what is left out, with the number of files and their size. **Keep in the index** beside a folder keeps it. **Index them all** turns this off. Later you find the same choices in **Folders** under **Review exclusions**.

An index from an earlier version keeps these files. AIRK only suggests to leave them out, except when the folder is over a size limit. Then it leaves them out first.

In a terminal, `airk index status --in Exporter` lists them. To keep one folder:

```
airk folder edit Exporter --keep-generated runs/nightly/logs/
```

- `--keep-generated 'runs/*/logs/'` keeps every `logs` folder in a subfolder of `runs`, later ones too.
- `--stop-keeping-generated` with the same folder takes that back.
- `--leave-out-generated off` indexes all of them, and `on` leaves them out again. What you kept stays kept.
- `airk folder add` takes `--keep-generated` and `--leave-out-generated` too.

What you exclude yourself stays out, also in a folder that you keep.

## ignore-files
action: Leave files out by pattern
words: ignore file, gitignore, airkignore, pattern, wildcard, glob, asterisk, all pdf, all log files, extension, by type, exclude pattern

AIRK follows the ignore files in your folder: `.gitignore`, `.ignore` and `.airkignore`. Use `.airkignore` for rules that only AIRK needs. It uses the same syntax as `.gitignore`.

Create `.airkignore` at the top of the folder:

```
# Generated files
*.min.js
build/

# Large samples, but keep one
samples/*.csv
!samples/small.csv
```

- A name without `/` matches in every subfolder.
- A `/` at the end matches folders only.
- `!` brings back a file that an earlier rule left out.
- `.airkignore` can bring back a file that `.gitignore` leaves out. It cannot bring back a path that you excluded in Admin.

Save the file. A watched folder is checked again by itself. Otherwise run `airk index refresh --in Exporter`.

Ignore files are part of your source folder, so your team can share them through version control.

## index-watching
action: Keep an index up to date
words: watch, watching, watcher, automatic, auto update, keep current, stop watching, watch on, watch off, large repository, battery, freshness

With watching on, AIRK notices saved changes in a folder and updates its index. New folders start with watching on.

Turn it on or off for a folder in **Admin**, or in a terminal:

```
airk index watch off --in Exporter
airk index watch on --in Exporter
```

With watching off, results show when AIRK last checked the folder. On a Mac, saved changes prompt scans, but AIRK cannot confirm that it saw every change. If the folder is over a watch limit, AIRK checks it from time to time. A plain search shows the age of the last completed check when the watcher cannot account for every later change. Update a folder when you need to:

```
airk index refresh --in Exporter --wait
airk search "settlement date" --in Exporter --refresh
```

`--refresh` indexes saved edits first. That check dates the results for one minute after it ends.

### What the status means

- **Index current.** At the time shown, the index accounted for every saved file in the folder.
- **Changes detected.** AIRK knows of saved changes that are not in the index yet.
- **Refreshing.** An update is running. The earlier results stay available.
- **Last checked.** The date is for a completed check. **Watching off** or **Later changes may be missing** explains the limit. **Oldest check** gives the earliest of several different check times.
- **Freshness unknown.** AIRK could not establish freshness. Details give the reason and, for a whole folder with a completed check, its age if available.

Unsaved text in an editor is never part of an index.

`airk index pause` holds all indexing for a folder. `airk index resume` continues it.

`airk job list` names the running and waiting jobs. Follow one with `airk job show <ID>`, wait for it with `airk job wait <ID>` or stop it with `airk job cancel <ID>`.

## index-move
action: Move an index to another drive
words: move index, storage, change storage, storage location, other drive, larger drive, disk full, relocate, index location, folder edit storage

An index can take a lot of space. You can keep it on another drive while your source folder stays where it is.

In **Admin**, then **Folders**, choose the folder, open **Storage and removal** and select **Move index**. Choose an empty or new folder, check both places and select **Move index** again. In a terminal:

```
airk folder edit Exporter --storage D:\airk\exporter
```

- AIRK builds the index again in the new place. Until it is ready, searches and the Workbench cannot read the folder.
- Then AIRK deletes the old index.
- If you stop the first build, the old index stays. Refresh the folder to finish the move.
- The name, exclusions, groups, sharing with agents, watching and usage counts stay.
- Limits that were set only for this folder return to the default.

If the old drive is not connected, AIRK deletes the old index when the drive is back. It cannot tell this for a drive that is mounted inside a folder. Then some old files can stay there, and you can delete them yourself.

A folder with more than 64 exclusions cannot move its index. If AIRK says that another change is not finished, wait for it and try again. A move is finished when the new index is complete and AIRK has deleted the old one, so a folder moves once at a time.

## index-remove
action: Remove a folder and its index
words: remove folder, delete index, delete usage counts, folder remove, purge, free disk space, retained index, unregister, stop indexing, stored index

Removing a folder and deleting its index are two steps. Neither touches your source files.

**1. Remove the folder.** In **Admin**, then **Folders**, choose the folder, open **Storage and removal** and select **Review removal**. Type the folder's name to confirm. Searches, groups and agents no longer use it. Its index stays on disk, and until you delete it you cannot use the same storage for a new folder.

**2. Delete the stored index.** The folder is now under **Removed folders**. Open it and select **Review and delete**. The review names each storage folder and its size. AIRK then deletes the index and this folder's usage counts. The total of each agent stays. Type the name again to confirm. This cannot be undone, but AIRK can build a new index from your files at any time.

In a terminal, the first command prints the folder ID that the second one needs:

```
airk folder remove Exporter
airk index purge --in <folder ID>
```

If you remove a folder before a move of its index has finished, the review lists both storage folders.

If the source folder itself is gone and you confirm that, AIRK deletes the index together with the folder.

## groups
action: Search several folders together
words: group, groups, several folders, multiple repositories, project, combine, workspace, set of folders, member, subfolder, part of a folder, default scope

A group is a name for a set of folders, or for parts of them. Use it to search a service, its specifications and its consumers at once. You need no group to search one folder. AIRK creates none for you.

If a path you left out is gone, the group page and `airk group show` say so. Files moved or renamed to a new path may now appear in the group's searches. Choose **Edit locations** to exclude the new path or remove the old exclusion.

In **Admin**, open **Groups** and select **New group**. Then choose folders and subfolders. In a terminal:

```
airk group create Payments --member Exporter --member Specs --member Importer
airk search "settlement date" --in group:Payments
```

To use only parts of a folder, name the folder and the path:

```
airk group create Payouts --repo Work:apps/payments-api --path Work:specs/Payments --exclude-path Work:specs/Payments/Drafts
```

- A group does not copy or index anything.
- A group gives no new access. An agent sees only the members that you made available to agents.
- Deleting a group keeps its folders and their indexes.
- If a group has the name of a folder, write `folder:Payments` or `group:Payments`. The plain name then means both, and AIRK asks which one you want.
- A new subfolder inside a chosen folder belongs to the group automatically.

`airk group list` names every group, and `airk group show Payments` gives its rules. Change them with `airk group edit Payments`. Delete the group with `airk group remove Payments`.

To use a group as the usual choice in a working folder: `airk group default --workspace . --in group:Payments`.

## searching
action: Search code and documents
words: search, find, query, phrase, exact, identifier, words, definition, references, sort, filter, page, more results, continue, match mode, where, scope

Type words, a name or an ID in **Workbench**, or use `airk search`. Choose **Where** first: a folder, a group, or some subfolders of them.

```
airk search "settlement date" --in group:Payments
airk search PAY-1047 --in group:Payments --match exact
airk search write_payout_row --in Exporter --kind definition
```

### How words match

- `--match terms` is the default. Every word must be in the same passage or in the path of its file, in any order. The result shows the line with the most of them.
- `--match phrase` finds the words together. Quotes in the shell alone do not do this.
- `--match exact` finds one identifier or ID as you typed it.

Type a few words that stand together in the text. A full question often finds nothing, because no passage holds every word of it.

With `--match terms` or `--match exact`, search matches whole words (and identifier parts such as `settlementDate` and `settlement_date`), not partial words; `--match phrase` finds a shorter piece inside a word too. An exact spelling comes first.

### Search expressions (Preview)

Combine your search text and filters in one line. See `airk help search-expressions` for the syntax and shell examples.

### Narrow and order the results
- Hide files for this search: `airk help search-hide-files`.
- Choose file types and languages: `airk help search-file-types`.
- Choose locations with `--path`, `--repo` and `--exclude-path`.
- Order with `--sort code-first`, `documents-first`, `category` or `path`.

A page holds eight results. Select **More results**, or repeat the command with the `--continue` value that it printed.

An empty result means that nothing matched in the locations and file types that were searched. AIRK names what it could not search.

## search-expressions
action: Use search expressions (Preview)
words: search expression, query builder, qualifier, syntax, preview, quoted phrase, expr

Search expressions are a Preview. Their syntax may change. In Find, choose **Expression** from **Input**. Type an expression or choose **Query builder** to assemble one. Plain is the default.

Start with words separated by spaces, or quote one phrase with single or double quotes. Quote punctuation such as `Auth::authenticate`. Inside quotes, use a backslash to escape a backslash or the opening quote. Unquoted words match as terms. A quoted target matches as a phrase. Set `match:terms`, `match:phrase` or `match:exact` to choose.

Add lowercase qualifiers after the target. Use `kind` for definition, reference, file or text, `language` for an indexed language, `type` for a category, and `ext` for a literal suffix. Only `type` and `ext` take uppercase `NOT`. Repeat list values for alternatives within a list. Different lists must all match. Exclusions win.

```
SearchInput kind:definition language:rust
SearchInput kind:reference NOT type:tests
PAY-1047 kind:text match:exact ext:.xlsx
'settlement date' NOT ext:.md
Cargo.toml kind:file match:exact
retry budget type:tests
payout ext:.rs ext:.ts
'Auth::authenticate' match:terms
```

Expressions fit in 512 UTF-8 bytes. Correct any marked text and choose Search again. For `OR` between words, run separate searches. For a pattern such as `*.rs`, use the literal qualifier `ext:.rs`.

In Command Prompt, PowerShell 5.1 or 7, and `sh`, wrap the expression in double quotes and quote the phrase inside with single quotes.

```
airk search --expr "'settlement date' NOT ext:.md" --in group:Payments
```

Use `rk.cmd` in place of `airk` with the managed Windows shortcut. In Command Prompt, `%VAR%` expands before AIRK runs. With delayed expansion on, `!VAR!` expands too. Give `--in` separately. The expression takes the place of the query and its match, kind and filter options.

## search-hide-files
action: Exclude Markdown from a search
words: exclude markdown files, exclude markdown, hide markdown, hide files, hide documents, without markdown, md, mdx, exclude extension, exclude-ext, filter out, only code, one search

To hide Markdown files in one search, use `--exclude-ext`:

```
airk search "settlement date" --in group:Payments --exclude-ext .md --exclude-ext .mdx
```

In **Workbench** open **Filter** and exclude `.md`. The filter stays visible above the results. Select it to remove it.

The files stay in the index, and the next search without the filter finds them again.

- Hide every document type with `--hide-documents`. Configuration files stay visible.
- Show code and tests only with `--code-only`.
- Leave out tests as well with `--code-only --exclude-type tests`.

If a filter hides a possible requirement or test, AIRK says so beside the results.

### To leave files out for good

A filter is not an exclusion. If AIRK should never index some files, change the folder: `airk help index-exclude` for a file or subfolder, `airk help ignore-files` for all files of a type.

## search-file-types
action: Choose file types and languages
words: file type, extension, ext, language, only rust, only excel, xlsx, docx, code only, tests, configuration, documents, category, type filter

Keep only the kinds of file that can hold the answer:

```
airk search PAY-1047 --in group:Payments --ext .xlsx --ext .docx
airk search settlement_date --in Exporter --language rust
airk search settlement_date --in group:Payments --type tests
```

- `--type` accepts `code`, `tests`, `configuration`, `documents` and `misc`.
- `--ext` keeps files with that ending. `--exclude-ext` hides them. Write the ending in small letters.
- Repeat an option to allow more than one value.
- Different options must all match. An exclusion always wins.

In **Workbench** the same choices are under **Filter**. **Clear filters** removes them and keeps your folder choice.

## search-citations
action: Check and copy a citation
words: citation, cite, reference, verify, source verified, changed, missing, copy, markdown, evidence, line number, copy for agent

Every result names its folder, its original path and the exact lines, slide or cells.

**Check it.** Open the result. AIRK compares the indexed text with the saved file and shows the outcome:

- **Source verified.** The text still matches the saved file.
- **Source changed since indexing.** The saved file no longer has this text at that place.
- **Source file is missing.** The file was moved or deleted.
- **Not checked.** AIRK did not compare the file. The preview gives the reason.

**Copy it.** Mark the results that you want and select **Preview citations**. You see exactly the text that is copied: locations, revisions and gaps. Nothing is sent.

In a terminal each result has a reference that you can read or check again:

```
airk read --ref ref_42 --in group:Payments
airk verify ref_42 --in group:Payments
airk search PAY-1047 --in group:Payments --markdown
```

`--json` gives the reference of each place, and `--markdown` gives it where you copy a citation. It holds no permission: opening it needs the same access as the file. Passages of a document that you read and statements of an overview have no reference.

`airk help verify-outcomes` explains the answers of `airk verify`. A verified citation does not show that the whole index is current. See `airk help index-watching`.

## verify-outcomes
title: What does the check of a reference say?
words: airk verify, verify, reference, matched, moved, changed, missing, unchecked, stale citation, outcome, open a reference

`airk verify` compares the whole file as it is now with the file that the reference cites. An edit outside the cited lines counts as changed too.

- **matched.** The file is in its place and has the same content.
- **changed.** It is in its place with other content.
- **moved.** It is gone. One file that the index lists with this content still has it. The answer names that place.
- **missing.** It is gone, and the index does not list exactly one file that still has this content. When several have it, you see their number. An agent does not.
- **unchecked.** AIRK could not tell. The answer gives the reason.

Moved and missing cover the files that the index lists with the cited content, and AIRK checks each of them as it is now. Files that changed since the last index run were not searched. Refresh the folder and check again if that matters.

AIRK reads no file that the index does not hold. An agent learns only that the index does not hold such a place. You see unchecked when something lies there. When nothing does, and AIRK could check every file with this content, you see moved or missing.

`airk read --ref` opens the passage. It is refused when the content changed. An agent that may read the file is told the same, and reads the file by its path or searches again.

## architecture
action: See how a project fits together
words: architecture, overview, project profile, components, structure, stack, interfaces, dependencies, deployment, tests, briefing, understand a repository, unfamiliar code

Open **Overview** in **Workbench**, or run:

```
airk overview --in group:Payments
airk overview --in group:Payments --focus interfaces
airk overview --in Exporter --at src/csv.rs
```

An overview shows the languages, components, interfaces, tests and governing documents that the files declare. Each statement names its source. `--at` starts from a file that you know.

`--focus` accepts `locations`, `stack`, `components`, `interfaces`, `dependencies`, `deployment`, `tests`, `guidance` and `requirements`.

For a short version to give to a colleague or an agent:

```
airk overview --brief --in group:Payments --markdown
```

The briefing stays within 4,096 bytes. Alongside components, test projects, requirements and guidance, it adds a starting file, up to three languages and up to two test files as space allows without pushing out those earlier facts. Recognized test files that belong to no test project appear as inferred test files rather than test projects, and AIRK runs no tests. Test files inside fixture, example or sample folders are left out and leave the test total as a lower bound so AIRK does not claim there are none.

If a project declares nothing about a subject, the overview says that it is unknown. It does not guess. A Word, Excel or PowerPoint file is listed as a place to look for requirements. The overview does not read its content; a search or a preview does.

## map-change
action: Map a change
words: map, change map, impact, what uses this, consumers, callers, callees, tests, contracts, related code, refactor, before editing, dependency

Before you edit, see what a change touches. Select **Map change** in **Workbench**, or name a symbol, a file, a line or a requirement ID:

```
airk map write_payout_row --in group:Payments
airk map src/csv.rs:89 --in Exporter
airk map --change "Use the bank posting date in payout exports" --in group:Payments
```

The map starts with up to four different kinds of location: the place to edit, a consumer, a test and the document that sets the rule. Each one says why it is there.

- **Observed** means that the code itself shows it, for example a call or an assignment.
- **Documented** means that a document states it.
- **Inferred** means that names or values match. Check it yourself.
- **Unknown** means that AIRK found no evidence.

Follow one kind only with `--focus callers`, `callees`, `tests`, `contracts`, `consumers` or `trace`. Add `--strict` when a script must fail on an incomplete map. `airk help map-rules` lists the rules that put a place in the map.

AIRK runs no tests. A test in the map was found, not passed. A short map does not prove that a change is safe.

A map that could not follow every use says so: its coverage is partial and its total is "at least". It names the first file that imports the target under another name, or that loads the target's file with a `require` call. AIRK does not follow the names that a script takes from `require`, so read that file.

If a requested line is past the end of the indexed copy, AIRK states the indexed line count, for example: "The indexed copy of fees.rs has only 4 lines. Choose a line from 1 to 4, or refresh the index if the file changed."

## map-rules
title: Why is a place in the map of a change?
words: map rules, rule, basis, observed, documented, inferred, candidate, relationship, map.target, map.binding, map.definition, map.assignment, map.call, map.reader, map.shared-field, map.test-assertion, map.document, map.configuration, map.unproven-consumer, map.trace, map.order

A map starts from the definitions that your target names. If it names several, the map lists them. If AIRK cannot establish that there is only one, the map says that too. One rule puts each place in the map:

- **Definition, assignment and call.** Where to edit. The code ties the place to exactly that definition. Otherwise it is a candidate.
- **Reader.** Code that reads or imports the target.
- **Shared field.** One file writes a named field and another reads the same field in the same format, CSV or JSON.
- **Test assertion.** An assertion of the language or of a known test library names the target. Any other use in a test is a mention.
- **Document.** A passage defines or mentions the target or the requirement. A workbook cell counts as its definition only when a comment at the code names the file, the sheet and the cell.
- **Configuration.** A build or configuration file names it.
- **Unproven consumer.** Something is written, and no reader is proved.
- **Trace.** Each step has exactly one proved caller or callee.

AIRK shows a condition that is written around the code and does not evaluate it. A lookup that stopped early never proves that something is absent or the only one. The map says what is missing and which check would settle it. That check is yours to do.

## requirements
action: Find a requirement
words: requirement, requirement id, acceptance criteria, specification, spec, word, excel, powerpoint, spreadsheet, workbook, slide, cell, heading, PAY-1047, document

Search for the requirement's ID or a phrase from it. You do not need to know which file holds it.

```
airk search PAY-1047 --in group:Payments --ext .xlsx --ext .docx
```

A result in a workbook names the sheet and the cell. A result in Word names the heading. A result in PowerPoint names the slide.

Open the result to read the original passage, or read more of it in a terminal:

```
airk read Payments.xlsx --in Specs --sheet Payouts --row 18 --column "Acceptance criteria"
```

Then look for the code that belongs to it:

```
airk map PAY-1047 --in group:Payments
```

If no code refers to the ID, AIRK says that it found no reference in the places it searched. That does not prove that the requirement is not implemented. More about documents: `airk help read-document`.

## read-document
action: Read Word, Excel and PowerPoint files
words: read document, docx, xlsx, pptx, sheet, range, cell, row, column, header, table, section, slide, notes, formula, hidden cells, merged cells

`airk read` returns only the part that you ask for, with its original location.

```
airk read Payments.xlsx --in Specs --sheet Payouts --range D18:F20
airk read Payments.xlsx --in Specs --sheet Payouts --row 18 --column "Settlement date"
airk read export.docx --in Specs --section "Export rules"
airk read rollout.pptx --in Specs --slide 4
```

- **Workbooks.** If a header repeats or a sheet has several tables, AIRK lists the possible ranges. Choose one. A cell with a formula shows the formula and its saved result separately. AIRK calculates nothing and runs no macros.
- **Hidden cells.** A range leaves out hidden cells and says so.
- **Word files.** Locations are headings, paragraphs and tables. AIRK gives no page numbers, because a Word file does not store them.
- **Presentations.** Slides keep their order. AIRK names notes, charts and pictures whose text it could not read.

A long reply ends with a `--continue` value for the next part.

## scripting
action: Use AIRK in a script
words: script, automation, json, ci, exit code, batch, machine readable, output, stdin, pipeline, preview, apply, request id, timeout, noninteractive

Add `--json` to a public command. It writes one JSON document to standard output.

```
airk search PAY-1047 --in group:Payments --json
airk index refresh --in Exporter --wait --timeout 2m --json
airk help search --json
```

- `ok` says if the command worked. The result is in `data`. A failure is in `error`, with `code`, `message` and `retryable`.
- Always give `--in`, so that the script does not depend on the working folder.
- Exit 0 is success and exit 2 is wrong usage. `airk help <command> --json` lists every option.
- `--strict` fails when the evidence is stale, unchecked or incomplete.
- `airk batch --input reads.jsonl` runs several reads in one call.

### Commands that need a review

A script cannot approve a change that nobody saw. Ask for a preview, read it, then apply exactly that request:

```
airk folder add ./exporter --name Exporter --preview --json
airk folder add ./exporter --name Exporter --apply <ID> --json
```

If something changed in between, the command stops and you start with a new preview. Removing a folder or group also needs `--confirm` with its current name. If you lost the answer, `airk doctor --request <ID>` shows what happened.

Scripts from AIRK 1.9: `airk help moving-to-1-10`.

## moving-to-1-10
action: Moving your scripts to 1.10
words: 1.9, migration, migrate, old command, retired, removed, renamed, replacement, find, map, files, symbol, library, tools call, output json, command_removed

AIRK 1.10 has new command names. An old command does nothing and names its replacement. Here the old names stand without `airk`:

- `map` is now `airk overview`
- `find` is now `airk search <query>`
- `files`, `symbol` and `refs` are now `airk search <query> --kind <kind>`
- `related` and `tests` are now `airk map <target> --focus <focus>`
- `outline`, `info` and `read-document` are now `airk read <reference>`
- `citation verify` is now `airk verify <reference>`
- `library` is now `airk folder --help` and `airk group --help`
- `scope default` is now `airk group default`
- `progress` is now `airk index status`, and `jobs` is `airk job list`
- Connecting an agent is now `airk mcp connect <client>`
- `login` of the service is now `airk service settings --login on`
- Opening the Workbench is now `airk open workbench`
- `admin url` is now `airk open admin --url`
- `--output json` is now `--json`

`airk map` still exists with a new meaning. It needs a target and shows what a change touches.

With `--json` the result is in the `data` member. Commands for agent turns, recorded sessions, hooks, usage and models are gone.

Retired syntax stops with exit 2. Nothing is changed before it stops.

## mcp
action: Agent tools and the local address
words: mcp, model context protocol, server, endpoint, address, port, http, tool list, tools, catalog, loopback, token, client

AIRK offers its reads to coding agents through MCP, a common way for agents to use tools. The service listens on this computer only. It needs no token.

Your agent gets a short list of tools. They read and never write:

- `project_overview`: what a project contains and how it fits together
- `search`: code and documents
- `read_source`: exact lines, sections, slides or cells, or an earlier citation’s `ref`
- `map_change`: edit sites, tests, contracts and consumers for a planned change
- `related_code`: one kind of link, such as callers, from a known target
- `airk_help`: this manual and the skill guides

No tool adds a folder, starts indexing or changes a setting.

Two choices decide what a client reads:

1. **Which folders agents can read at all.** This is the same for every client: `airk help sharing`.
2. **Where a client starts.** Set it for each client: `airk help agents`.

`airk mcp status` shows the address and the clients that are connected.

The same tools work in a terminal:

- `airk mcp tools` lists them.
- `airk mcp describe search` shows the arguments of one tool.
- `airk mcp call search --in group:Payments --input request.json` runs one with the access that an agent has. The file holds the arguments as one JSON object.

## sharing
action: Choose what agents can read
words: sharing, available to ai agents, agent access, permission, exception, exclude from agents, mcp access, private folder, turn off, revoke, restrict, allow

A new folder is closed to agents. You can search it yourself in Workbench and with `airk`.

In **Admin**, then **Folders**, turn on **Available to AI agents** for a folder. Select **Manage exceptions** to keep subfolders closed. Review the effect and save.

```
airk mcp access list
airk folder edit Work --mcp on --mcp-exclude specs/Payments/Drafts
airk folder edit Personal --mcp off
```

- The choice applies to every agent on this computer. AIRK cannot tell which program is asking, so there are no separate rights for each agent.
- An exception stays closed even if a group or a client names it.
- Turning a folder off stops every later read. AIRK cannot take back what an agent already received.
- Turning a folder off keeps its exceptions for the next time.

AIRK checks that MCP clients run under your OS account. Keep folders off if you do not want local agents to read them.

An agent that can run commands or open files may also read your files directly. This setting controls AIRK only.

An exception is not an exclusion. To keep a path out of the index completely, see `airk help index-exclude`.

## agents
action: Connect a coding agent
words: agent, connect, codex, claude code, copilot, vs code, grok, antigravity, configuration, set up agent, disconnect, default search location, project instructions, all clients, every client

1. Make at least one folder available to agents: `airk help sharing`.
2. In browser **Admin** or VS Code Management, open **Agent setup** and choose your client and where it starts to search. Choose **All clients** to review and save every client at once.
3. Review the exact change to the client's configuration, then save it.
4. Reload the client and accept its question about the new tools.

In a terminal:

```
airk mcp connect codex --in group:Payments
airk mcp config claude --in group:Payments
airk mcp disconnect codex
```

`config` only prints the entry, so that you can add it yourself. `connect` shows the change and asks first. `disconnect` removes only the AIRK entry of that client.

The client reads the folder or group where it starts, and nothing else. A request can narrow that to some paths, and never widen it.

If the service is stopped, an agent cannot start it. Start it with `airk service start`. See `airk help service` for the sign-in and idle settings.

Use `--project-folder PATH` for a Codex, Claude Code or VS Code project. Review the resolved folder. If the file or its link changes before you apply, review again.

### Test the connection

Run `airk mcp test CLIENT` with optional `--project-folder PATH`. The report covers service, address, access, index and reading. The first step that cannot pass gives a next action. A partial or outdated index passes with a note.

For code, AIRK checks the file hash and reports the lines it opened. For a document, AIRK confirms the place by its path. The test sends requests only to AIRK and leaves service and access as they are. Start a new client session to check that it uses the entry.

If the agent shows no AIRK tools, see `airk help ts-agent-no-tools`.

## skills
action: Use the AIRK skills
words: skill, skills, guide, install skills, recommended, use once, instructions, procedure, catalog

A skill is a written procedure that a coding agent can follow, for example how to review a change with cited evidence. AIRK includes a set of them. They are text only. They start nothing and give no access.

- **Use one without installing.** Ask your agent: "Ask AIRK for its Review guide and follow it for this change without installing anything."
- **See what is included.** `airk skills list`. To print one complete guide: `airk skills show <name> --guide`.
- **Install them for your agent.** `airk skills install <client> --recommended` shows the changes and asks first. `airk skills update` and `airk skills remove` change only copies that AIRK installed and nobody edited.
- **Install them in Admin or VS Code Management.** Open **Agent setup**. It shows the same changes and asks first.
- **See what differs in a copy.** `airk skills compare <client> <name>` lists its files. With `--json` it prints both texts.
- **Do it by hand.** `airk skills guide <client>` prints the steps.

Skills are separate from the connection. Installing AIRK, updating it or connecting one agent never adds, changes or removes a skill. The review for **All clients** in **Agent setup** lists the skills as changes of their own, and you can leave them out.

A skill reads through the same tools as the agent. It cannot reach a folder that you closed to agents.

## usage
action: Review agent tool calls
words: usage, agent calls, tool calls, failures, indexed folder, counts, csv, 7 days, 30 days

Open **Usage** in browser Admin or VS Code Management. Choose 7 or 30 days. AIRK groups unrecognized clients under **Other**. Expand an agent to see which indexed folders its calls used. Select a folder to see calls and failures for that folder. Use **Copy as CSV** when you need the selected view outside AIRK.

A call that reads several folders counts once for the agent and can appear under several folders. The page names any limits that make the folder counts incomplete. AIRK keeps counts on this computer for up to 30 days and does not record the question, paths or results. Purging an index deletes that folder's counts.

## troubleshooting
action: Solve a problem
words: problem, help, error, broken, does not work, fix, diagnose, doctor, support, report, bug, repair

Start with a check. It changes nothing.

```
airk doctor
```

It shows the versions, service and service state folder. Use `--json` for the exact installed paths under `data.location`, or add `--in Exporter` to check one folder. **Admin**, then **Diagnostics**, shows the same facts and can copy them as a report.

- The service does not run: `airk help ts-service-down`
- A folder gives no results: `airk help ts-not-indexed`
- Results look old: `airk help ts-stale`
- Your agent shows no AIRK tools: `airk help ts-agent-no-tools`
- The program files are damaged: `airk help repair`

If AIRK is saving a change to your folders or access, try again in a few seconds. If AIRK is applying a change to one folder, try again when its job has finished. If the folder list changed, reload it, then try again. If the read was interrupted, run a new read.

On a computer that can keep only a few folders in memory, AIRK can give a waiting search, overview or status check the place of an idle folder. If all places are busy, try again when another read or indexing job has finished.

If the problem persists, see Report a problem with `airk help report-a-problem`.

## report-a-problem
action: Report a problem
words: report a bug, github issue, bug report, problem report, security vulnerability

Open https://github.com/iokaio/airk-feedback/issues/new with a GitHub account.

Say what you did, what you expected and what happened, and include your AIRK version and system. Anything that feels wrong or makes no sense is welcome.

In **Admin**, open **Diagnostics** and choose **Copy diagnostics**, or run `airk doctor`. Read the report before you paste it yourself. It can contain folder names and paths. The issue is public, so leave out private source, indexes, tokens and passwords. AIRK sends nothing by itself.

Keep security problems out of the public feedback repository. Follow SECURITY.md in `iokaio/airk`. Use Security → Report a vulnerability there if available. Otherwise open an issue in `iokaio/airk` asking for a private reporting route and leave out the vulnerability and affected data.

For questions and feedback, see Join the community with `airk help join-the-community`.

## join-the-community
action: Join the community
words: ioka community, discord, ask a question, share feedback

Join the Ioka Discord community for questions and feedback at https://discord.gg/hZXq6HgdYx.

For bugs, see Report a problem with `airk help report-a-problem`.

## ts-stale
title: Why does a result look old?
words: stale, old, out of date, outdated, not updated, latest edit missing, changed, moved line, freshness unknown, citation stale, refresh

Results come from the last finished index. Two different things can be old.

**One citation changed.** The preview says **Source changed since indexing** when the saved file no longer matches. The rest of the index can still be current. Refresh the folder to read the new text.

**The index may be behind.** The status above the results may say **Changes detected**, **Freshness unknown**, or **Last checked** with a limit on later changes. A new file can be missing even when every citation on the page is verified.

```
airk index status --in Exporter
airk index refresh --in Exporter --wait
```

In **Workbench** select **Refresh** beside the status. `Refresh finished for Exporter.` confirms the update. The search result may still be reloading.

If it happens often:

- Turn on watching: `airk help index-watching`.
- Check that indexing is not paused: `airk index resume --in Exporter`.
- Save the file. AIRK does not see unsaved text.

If a group has several folders, check each one. One folder can be behind while the others are current.

## ts-service-down
action: The service is not running
words: service down, not running, cannot connect, connection refused, stopped, start service, unavailable, page does not load, no response, saved stop

The browser pages, Workbench and agents need the AIRK service. This manual in the terminal does not.

```
airk service status
airk service start
```

- **You stopped it.** AIRK remembers that and stays stopped until you start it. No page, search or agent starts it for you.
- **It does not start.** Run `airk doctor`, then read `airk service logs`. The first message that names an error is usually the cause.
- **Another copy runs.** A portable copy and an installed copy cannot run at the same time. `airk doctor` names the active one.
- **The versions differ.** Repair or upgrade the installation: `airk help upgrades`.

A browser page cannot start a stopped service. Start it in the terminal, then run `airk open`.

## ts-not-indexed
action: A folder gives no results
words: no results, nothing found, not indexed, empty, missing file, index missing, folder missing, skipped, not found, partial coverage

Check these in order.

1. **Is the folder added?** Run `airk folder list`. Opening a folder in an editor does not add it.
2. **Is its index ready?** Run `airk index status --in Exporter`. The first index takes time.
3. **Are you searching there?** Look at **Where** above the results, or give `--in`.
4. **Does a filter hide it?** Select **Clear filters**, or remove `--ext`, `--type` and the exclusions.
5. **Is the file left out or in use?** Open the folder in **Folders** in Admin or run `airk index status --in Exporter` to see omitted formats, files held open by another program (which AIRK skips and retries automatically while keeping any earlier text marked as possibly out of date), and example file names (including text files that could not be read as UTF-8), and check the folder's exclusions and ignore files. PDF files and very large files are not indexed. If the folder is too large, AIRK leaves out subfolders: `airk help folder-size`.
6. **Is it the agent that sees nothing?** Check that the folder is available to agents: `airk help sharing`.

If all of these are right, try fewer words or `--match exact` with one identifier.

If AIRK could not start reading a folder on a Mac, check whether macOS is asking for access, then try again. A group search can still show results from the folders that answered. Opening one document can still time out. If you deny access, AIRK keeps any existing index. To update it, allow access in macOS settings, then refresh.

## ts-agent-no-tools
action: My agent shows no AIRK tools
words: tools missing, no tools, agent does not see airk, mcp not connected, tool not found, reload, restart client, trust prompt, connection, agent reads refused, scoped_read_unavailable, disconnected drive, network folder

1. Check that the service runs: `airk service status`. A saved connection does not start it.
2. Check the connection: `airk mcp status`. If your client is not listed, connect it: `airk help agents`.
3. Reload the client. Most clients read their tool list only when they start.
4. Accept the client's question about AIRK. Until then it hides the tools.
5. Connect again if the address changed: `airk mcp connect codex --in group:Payments`.

### An agent says AIRK is not currently available

VS Code can give an agent one route tool for each MCP server in place of the server's tools. Its text says the server is not currently available. AIRK is then only not connected yet: the agent calls that tool once and then uses AIRK's tools. The AIRK extension sets `chat.agentHost.experimental.mcpToolRouting` to `false` in your user settings, so new chats list the tools directly. Set it to `true` to keep VS Code's own behavior.

If the tools are there but reads are refused, check the client's start location and **Available to AI agents** in Admin. See `airk help sharing`.

### A disconnected drive can block agent reads

If AIRK cannot reach a folder you added, or a network folder is withheld from agents, AIRK can refuse agent reads across the library. To protect private files, AIRK blocks those reads when it cannot prove the folders do not overlap. You can still search your other folders yourself.

Reconnect the network folder or plug the drive back in. If a network folder needs to stay private, or you no longer need the folder in AIRK, remove it from AIRK. This leaves your files on disk.

## service
action: Start, stop and check the service
words: service, start, stop, restart, sign in, login, startup, keep running, idle, background, process, logs, log files, locations, disk usage, storage, health

One AIRK service runs for your account. It does the indexing and answers the browser pages, VS Code, the terminal and agents.

```
airk service status
airk service start
airk service stop
airk service restart
airk service logs --limit 20
```

- `airk open` and a search start the service when it is needed. After `airk service stop` it stays stopped until you start it.
- Sign-in startup is off for a new installation. On Windows or macOS use `airk service settings --login on` or `--login off`. If sign-in started AIRK, `--login off` restarts it once. On Linux use the fresh installer's `--login-startup` option. An upgrade keeps your choice.
- AIRK stays on when idle by default. Use `airk service settings --keep-running off` to let it exit after three idle minutes. An open connection, an active request or a watched folder keeps it running. `airk service settings` names what needs it now.
- macOS may ask for permission before AIRK can read a folder in Documents, Desktop, Downloads, iCloud Drive or other cloud storage, or on an external or network drive. It normally asks once for each place, for AIRK. If the question names the app that started AIRK, macOS may ask again when a different app starts AIRK. To change your answer, open System Settings > Privacy & Security > Files & Folders.
- If Windows keeps AIRK in a job that can stop it when the program that started it closes, AIRK warns when it starts. This can happen even with Keep running on.
- **Admin**, then **Diagnostics**, shows the versions, the locations and their sizes. There you can restart or stop the service and clear the cache or old logs.

Stopping the service deletes nothing. The saved indexes are there after the next start.
