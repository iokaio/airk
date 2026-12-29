# AIRK 1.10.4

[Release status and downloads](https://github.com/iokaio/airk/releases)

**Upgrading with excluded folders?** After updating, run Refresh now and wait for it to finish before moving or renaming an excluded folder. If you already moved or renamed it, exclude its new path too. [Why this matters for agent searches](known-issues.md#moving-an-excluded-folder-before-the-first-refresh)

## Install on a Mac

- The disk image has a new app, **Install AIRK**. Open the image, double-click it, read what Setup will do and select **Install**, **Update**, **Replace** or **Repair**. You need no Terminal and no administrator password. The app is signed and checked by Apple. Earlier images asked you to open `Install AIRK.command`, which macOS refused. The command is still on the image for Terminal and automation. See [Mac installation](../../installers/guide/installation.md#install-the-standalone-package-on-a-mac).
- After a fresh Mac installation, replacement or update from an earlier AIRK 1.10 release, open a new Terminal window and type `airk`. Setup adds the command through your login startup file when it can do so safely. The review names that file. Setup explains how to use the full commands or add the short name yourself if it could not add it. See [the short name in Terminal](../../installers/guide/installation.md#use-a-permanent-short-name-in-terminal-on-macos).
- macOS now normally asks once per location for AIRK to read folders such as Documents or Desktop. If you previously allowed Install AIRK or Terminal to read those folders, macOS may ask again for AIRK. If macOS cannot ask for AIRK itself, it still asks for the app that started AIRK. See [known issues](known-issues.md#on-a-mac-macos-asks-for-folder-access-more-than-once).
- AIRK now runs at full speed when it starts at sign-in on a Mac. On our test Mac, rebuilding an index used to take about six times as long after sign-in, and `airk service settings` timed out. The update restarts AIRK. The new sign-in setting takes effect the next time you sign in. See [known issues](known-issues.md#on-a-mac-airk-is-slow-after-it-starts-at-sign-in).
- You can now run `airk service settings --login off` without stopping and starting AIRK first. If AIRK started at sign-in, the command restarts it once.
- Removing AIRK on Linux or a Mac no longer ends with `setup_operation_refused` after the removal has succeeded.

## Repair AIRK with Setup

- If AIRK's settings database is missing or damaged, Setup can start with new settings. It keeps your earlier settings and index folders under new names, shows you both names, and deletes nothing. For a damaged database, use the standalone installer to review and approve the reset. The VS Code extension cannot approve it. Add your folders again in AIRK Management afterward. If Setup is interrupted while it changes the folders, the next Setup puts them back or finishes the change. On a Mac, select **Restore Folders**. Setup still cannot continue if the whole settings folder was deleted; see [known issues](known-issues.md#setup-cannot-repair-a-deleted-state-folder).
- On Windows, if Setup stops before it changes anything, for example because an index is in use, you can now select **Back** and then **Install** to try again in the same window.
- When you continue a setup that had failed and it finishes, Setup removes that setup's recovery folder, which could hold about 220 MB. If it cannot verify the folder or remove its files, for example because one is in use, it keeps the folder and names it. If you start a new repair instead, the folder of the failed setup stays; see [known issues](known-issues.md#an-unfinished-setup-or-removal-can-leave-a-copy-of-airk).
- If AIRK cannot be removed because a program file is missing or changed, the uninstall command names the file, says that nothing was removed and says how to repair AIRK first. Before, it showed only a system error. A removal that is refused before it begins no longer leaves a copy of AIRK of about 220 MB.
- Setup no longer reports a missing index for a folder whose first indexing failed. It says that AIRK has not indexed the folder yet.

## Folders and indexing

- AIRK Management and `airk index status` now say when AIRK updates a watched folder but cannot confirm that it saw every change, as on a Mac. A folder over a watch limit has its own message.
- **Add folder** and `airk folder add` look for another automatic index location if the one suggested by the name is already in use. The review shows the location before you approve. If the suggested location still holds the index of a removed folder, AIRK says so and does not choose another.
- If a folder has exclusions and AIRK cannot read the Git files of one of its subfolders, a refresh now keeps the previous index and says why. Before, the refresh could remove that subfolder from the index.
- **Rebuild** now works for an index whose files or saved selection are damaged or partly missing. AIRK verifies the folder's saved settings first and keeps its exclusions, limits and additional folders. If it cannot verify them, it changes nothing and says why. If the whole index folder is gone, remove the folder and add it again with a new name; see [known issues](known-issues.md#rebuild-cannot-restore-an-entire-missing-index-folder).
- You can now add a linked Git worktree, a submodule or a folder inside one as a source with exclusions. This includes worktrees of a bare repository. When you index a larger folder with exclusions, AIRK skips nested linked checkouts. Add each one separately. If AIRK cannot use a Git folder, it says whether a link is broken, the layout is not supported, or the files could not be read at that moment.
- When you search or read while AIRK saves a change to folders or access, it says so and asks you to try again. Before, it could say that your locations were no longer available. If an agent is already reading over HTTP when the change is saved, the reply can still end without a message; see [known issues](known-issues.md#an-agents-read-over-http-can-end-without-a-reply-while-airk-saves-a-folder-change).
- If a search or another read of the folder is still running when AIRK applies an exclusion, AIRK now makes up to three attempts in total. Before, the exclusion could stop at once, and the folder stayed unavailable until you refreshed it. If reads block all three attempts, the exclusion can still stop. See [known issues](known-issues.md#an-exclusion-can-stop-while-airk-is-still-reading-the-folder).
- If you exclude an individual folder, AIRK can follow it when you rename it or move it within the same source folder. The original path stays excluded too. A copy is a new folder. Exclusions for individual files and exclusions based on size still follow paths, as do group rules. If AIRK says it can’t track a folder, exclude its new path after a move or rename.
- Automatic updates of a folder no longer stop when AIRK's record of its next attempt is damaged.
- If AIRK stops at the end of a rebuild, it still tries again soon for files that another program had open.

## Workbench, Admin and the command line

- For a folder that AIRK does not watch, or cannot watch completely, results now say when AIRK last checked it, if it has a complete check on record. An example is **Last checked 2 min ago · Watching off**. Before, results said **Freshness unknown**. Copied citations and briefings give the time of the check.
- The first search after a pause says so too. Before, it could say that the state is unknown.
- **Copy location** shows whether the location was copied. If the browser does not allow it, Workbench shows the location so that you can select it.
- When AIRK cannot start reading a folder, it now says so and suggests what to check on a Mac. Before, it could say that the service was busy or that your locations were no longer available. A group search can show results from the folders that answered and identify the folders AIRK could not read.
- If AIRK cannot confirm that a local connection belongs to your account, it still refuses the connection. The private service log can now record the reason and how long the check took. This helps diagnose the connection refusal seen on Ubuntu. Its cause is still unknown. See [how AIRK checks a local TCP connection](../tcp/README.md).
- A finished refresh says so in Workbench, in Admin and in `airk index refresh --wait`. The command gives the number of files in the index when it knows it.

## Downloads page

- Every download button names its system. The page highlights the cards that fit your computer and says how to find out which kind of Mac you have. It decides this in your browser and sends nothing.

## Install or upgrade

An ordinary upgrade from AIRK 1.10 keeps your folders, indexes and settings. If you use AIRK 1.9, follow the [upgrade instructions](release-1.10.0.md#install-or-upgrade).

## Known issues

- [VS Code cannot approve new settings for a damaged database](known-issues.md#vs-code-cannot-approve-new-settings-for-a-damaged-database).
- A [Mac permission question can make a folder read time out](known-issues.md#a-mac-permission-question-can-make-a-folder-read-time-out).

See [known issues](known-issues.md).
