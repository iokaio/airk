# Known issues

This page covers [AIRK 1.10.6](release-1.10.6.md) and earlier versions. See the [release records](README.md) for publication dates. An entry applies on every platform unless it names a platform. Each entry states which versions it covers when its scope is known. "No change planned yet" means that no work on the issue is scheduled. To report a new problem, run `airk help report-a-problem` or [open an issue](https://github.com/iokaio/airk-feedback/issues/new). Report a security problem as [SECURITY.md](../../SECURITY.md) describes, not in a public issue.

For maintainers: this page owns the list of open issues, and other pages link to it. Update it in the same pull request as each release note. Check the [1.10.6 plan](../campaigns/1.10.6/plan.md), the [1.10.5 plan](../campaigns/1.10.5/plan.md), the [1.10.4 plan](../campaigns/1.10.4/plan.md) and the earlier [1.10 delivery record](../campaigns/trim/ledger.md) for context. The notes for [1.10.0](release-1.10.0.md#known-issues), [1.10.1](release-1.10.1.md#known-issues), [1.10.2](release-1.10.2.md#known-issues) and [1.10.3](release-1.10.3.md#known-issues) keep the lists as published.

## Install, upgrade and repair

### Upgrading a default Mac installation of 1.9.0

**Affects:** macOS, when the 1.10 installer replaces 1.9.0. Setup can stop with "AIRK is still open" because the 1.9.0 login item keeps starting the AIRK service again.

**Workaround.** Turn off AIRK in **System Settings > General > Login Items & Extensions**, then run the installer again. This workaround has not been tested end to end. If Setup still stops, open an issue.

**Status.** Open. No change planned yet.

### On a Mac, macOS asks for folder access more than once

**Affects:** In 1.10.3 and earlier, macOS asks for access on behalf of the app that started AIRK. If you start AIRK from a different app, you may see another question for the same place.

**Workaround.** Check which app macOS names and which place it wants to read before you decide.

**Status.** In 1.10.4, macOS normally asks once per location for AIRK itself. A permission you gave another app does not cover AIRK. If macOS cannot ask for AIRK itself, it still asks for the app that started AIRK.

### On a Mac, AIRK is slow after it starts at sign-in

**Affects:** In 1.9.0 through 1.10.3, when Start at sign-in is on, macOS limits AIRK’s speed. Searches and indexing can take several times longer. `airk service settings` can time out, and AIRK Management may be unable to show the sign-in setting.

**Workaround.** After signing in, run `airk service stop` and then `airk service start`.

**Status.** The 1.10.4 update restarts AIRK at full speed and corrects how it starts the next time you sign in.

### Windows uninstall can stop part way

**Affects:** Windows. The uninstaller reports `inno_program_cleanup_incomplete`.

**Workaround.** Start the AIRK uninstaller again to continue the saved removal. Let it finish before you run Setup.

**Status.** Open. No change planned yet.

### After Setup is refused, Install does not work in the same window

**Affects:** 1.10.2 and 1.10.3 on Windows. If Setup stops before it changes anything, for example because an index is in use, **Back** and then **Install** end with "AIRK could not retain its setup recovery request."

**Workaround for 1.10.2 and 1.10.3.** Close Setup and start it again.

**Status.** Fixed in 1.10.4. After a refusal that changed nothing, **Back** and **Install** start a new attempt in the same window. If Setup had already begun its changes, it continues that setup.

### Setup leaves the folder of a setup that failed and was continued

**Affects:** 1.10.3 on Windows. If Setup fails after its changes began and you finish it with the retained request, its `airk-setup-recovery-*` folder can stay, with up to about 220 MB. The Setup report names it.

**Workaround for 1.10.3.** When AIRK runs and no Setup or removal is open, delete the folder that the report names.

**Status.** Fixed in 1.10.4. Setup removes a continued attempt's recovery folder when it can verify the finished request and remove its files. A folder with incomplete proof, such as one containing only a marker left by 1.10.3, stays and is named in the report. If cleanup is interrupted, Setup clears its own marker and temporary file once it can verify them. If you start a new repair instead of continuing the failed setup, its folder stays; see [the next entry](#an-unfinished-setup-or-removal-can-leave-a-copy-of-airk).

### An unfinished setup or removal can leave a copy of AIRK

**Affects:** Windows, macOS and Linux, 1.10.4 and earlier. Setup and removal keep a private copy of AIRK until they finish, about 220 MB each time. That folder can stay in these cases:

- Setup or a removal is interrupted, for example because the computer shuts down, and you do not continue it.
- Setup stops after you approve it and before it begins its changes, for example because the disk is too full.
- On Windows, a repair fails at one of its last steps, such as adding AIRK to `PATH`, and you start a new repair instead of continuing the failed one. The new repair works. The failed one can no longer be continued, and a later repair or removal does not delete its folder.
- AIRK 1.10.3 or earlier refused `airk service uninstall`, for example because a program file was missing.

**Where the folder is.**

- **Windows:** `%LOCALAPPDATA%\airk-setup-recovery-` followed by 32 letters and digits.
- **macOS and Linux:** `.airk-setup-recovery.` followed by 10 letters and digits, in your home folder.
- **After `airk service uninstall`:** `airk-setup-` followed by 32 letters and digits, in the `removal-operations` folder. That folder is in `%LOCALAPPDATA%\AIRK\install-pointer` on Windows, `~/Library/Application Support/AIRK/install-pointer` on a Mac and `~/.config/airk/install-pointer` on Linux.

**When you can delete it.** Close every AIRK Setup and removal, then start Setup again. If it continues an earlier setup or removal, or tells you how to finish one, do that first. Keep a folder that Setup tells you to keep. You can delete any other folder from this list when no AIRK Setup or removal is running, unless it holds something that you or another program put there. Your indexes and settings are not in these folders.

**Status.** Open. From 1.10.4, a removal that is refused before it begins deletes its own copy. If the folder holds something that AIRK cannot identify or delete, AIRK keeps the folder and names it. Check what is in it before you delete it.

### On Linux and macOS, close AIRK before you repair it

**Affects:** Linux and macOS. A repair stops the service before it looks for other AIRK programs, such as a command in another terminal. If one is open, the repair stops with `installation_files_in_use` and the service stays off. Uninstall also refuses while a program file is missing or changed.

**Workaround.** Close the listed programs, then run the command shown after `To finish it, run:`. Running the installer again only prints that command. If an uninstall refuses because of a program file, repair AIRK with the installer for your version first. From 1.10.4, the refusal names the file and gives the steps.

**Status.** Open. No change planned yet.

### Setup does not reset a missing or damaged settings database

**Affects:** 1.10.3. Setup can repair missing program files and request index rebuilds. It stops when AIRK's settings database is missing or damaged. The steps below apply when the original state folder and its setup receipt still exist.

**Workaround.**
- **Setup names `service-1.4.sqlite3` and tells you to move the registry files:** Restore `service-1.4.sqlite3` from a backup and run Setup again. Without a backup, stop AIRK, move `service-1.4.sqlite3`, `service-1.4.sqlite3-wal`, `service-1.4.sqlite3-shm`, `service-1.4.owner.json` and `index-catalog-genesis.json` out of the state folder while leaving its `setup` folder in place, move the data folder to another folder, and run Setup again. You will then have to add your folders again. This works whether the program folder is still there or was deleted.
- **Setup tells you to move the state folder or data folder away:** Restore the state folder from a backup and run Setup again. Without a backup, move the folder or folders Setup names to another folder, then run Setup again to install AIRK fresh. You will then have to add your folders again.

**Status.** Fixed in 1.10.4 for an existing installation with its verified state folder and setup receipt. If the settings database is missing, Setup offers the repair or update with new settings. For damaged settings, it asks before continuing. Setup names the earlier folders it keeps. Add your folders again in AIRK Management after Setup.

### VS Code cannot approve new settings for a damaged database

**Affects:** AIRK 1.10.4. When Setup asks for permission to start with new settings because the database is damaged, the extension cannot read that request. A missing database follows the ordinary repair or upgrade review.

**Workaround.** Use the standalone installer for your installed version or a newer one. Review the folders the installer will keep, then approve the change if you want to proceed. Add your folders again in AIRK Management and choose **Check again** in VS Code.

### Remove everything can stop when the settings database is damaged

**Affects:** 1.10.4 on Windows, macOS and Linux. If AIRK cannot read the damaged
settings database, removal can stop with an error such as “file is not a
database.” This affects **Remove everything** on Windows and
`airk service uninstall --yes --purge-indexes` on macOS and Linux.

**Workaround on Windows.** Run removal again and choose **Keep my indexes and
settings**. AIRK removes the program and leaves those folders in place.

**Workaround on macOS and Linux.** Run AIRK 1.10.4 Setup again. On a Mac, open the
disk image and double-click **Install AIRK**. On Linux, run `./install.sh` from
the extracted installer folder. Review the names of the earlier folders, agree
to start with new settings, and let Setup finish.

Then run `airk service uninstall --yes --purge-indexes`. If Setup showed a full
path to `airk`, use that path in the command. Removal names the earlier settings
and index folders and leaves them in place. They use disk space until you
delete them.

### AIRK can refuse to start after another program opens its settings database

**Affects:** 1.10.4. Another SQLite program can close the settings database and remove its write-ahead log. Setup sees healthy settings, but AIRK refuses to start and reports `registry_wal_recovery_required`. There is no tested workaround.

### Setup cannot repair a deleted state folder

**Affects:** 1.10.3 and 1.10.4 when the whole state folder and its original setup receipt are gone. Setup reports `setup_owner_refused` and names the original state folder.

**Workaround.** If you moved the original state folder, put it back at the path named by Setup and try again.

On Windows, if the original state folder is gone and you know this installation's exact program and data folders, close AIRK and Setup. Move the program folder, the data folder and `%LOCALAPPDATA%\AIRK\install-pointer\active-setup.json` into a backup folder. Leave the other files in `install-pointer` in place. Run Setup. Continue only if it offers a fresh installation. If it does not, cancel and put the moved items back. After a fresh installation, add your folders again in AIRK Management. The files you moved stay in the backup folder.

**Status.** Open.

### Rebuilding an unreadable index can fail after Setup

**Affects.** AIRK 1.10.3. Setup keeps saved service settings and healthy indexes and requests rebuilds for indexes with unreadable or missing storage. A rebuild can fail if AIRK cannot read which index copy to use or that copy is gone.

**Workaround.** Check the folder's status in AIRK Management. If the rebuild fails, open the Storage page for the folder in AIRK Management and choose Review removal, then Remove folder. Use Add folder with a new name and check its exclusions and other settings. The new name gives the folder new index storage. Your source files and the old storage stay in place.

**Status.** Fixed in 1.10.4 when AIRK can verify the saved settings and the selected copy or its selection record is missing or damaged. [The limit for an entire missing index folder](#rebuild-cannot-restore-an-entire-missing-index-folder) still applies. When the first indexing failed before any index existed, Setup says the folder has never been indexed or leaves it to its regular indexing job. It does not queue a rebuild for an index that never existed.

### Rebuild cannot restore an entire missing index folder

**Affects.** AIRK 1.10.4. If the entire stored index folder is missing, Rebuild cannot restore a folder added in AIRK Management or with `airk folder add`. This applies even when you used the settings AIRK suggested. An automatic check or Refresh can create the index again without its scan limits, its rule for generated files or its additional folders.

**Workaround.** In AIRK Management, remove the folder, then add it again with a new name. Review its exclusions and other settings.

**Status.** Open.

### AIRK does not run inside a Docker container

**Affects:** Linux containers. A container's own files are on overlayfs, which AIRK does not support. The service does not start, and its log shows `registry_wal_local_volume_required`. With the home folder on an ext4 volume the service starts, but adding a folder fails with `index_setup_paths_overlap`.

**Workaround.** Install AIRK on Ubuntu itself or in Ubuntu under WSL. Your own containers can keep running beside it.

**Status.** A documented limit, decided on 22 December 2026. Container support is not scheduled.

### A Windows job can stop AIRK when its starter closes

**Affects:** Windows. Some terminals, editors and other host programs run in a Windows job that forbids child processes from leaving it. AIRK then starts inside that job and warns: "A Windows job may stop AIRK when the program that started it closes, even with Keep running on."

**Workaround.** Start AIRK from a regular terminal outside the restricted job if it must keep running.

**Status.** Open. No change planned yet.

## Portable ZIP

### Windows can refuse a downloaded portable ZIP

**Affects:** Windows. AIRK reports `airk: alternate streams require manual recovery` when the ZIP still carries the download mark, and `airk: private object grants foreign access` when other accounts can use the destination folder.

**Workaround.** For the first message, use `Unblock-File` on the ZIP and extract it again. For the second, run the guide's `icacls` step on a new destination before extracting. [Portable instructions](../../installers/guide/installation.md#use-the-portable-zip)

**Status.** Open. Accepting the download mark, and refusals that say what to do, are listed for work after 1.10.

### A portable copy does not start after its folder moves

**Affects:** a portable copy whose folder, or a folder above it, was moved or renamed, or whose drive got another letter. The launcher says that the AIRK service exited before it was ready.

**Workaround.** Move the folder back to where it first ran. To use AIRK in the new place, extract a new copy there and add your folders again.

**Status.** Open. No change planned yet.

### A portable copy counts its own data as program files

**Affects:** portable copies. In **Admin**, under **Diagnostics**, **Storage**, the size of **Program files** already includes the indexes, settings, cache and logs listed below it.

**Workaround.** Do not add the rows together.

**Status.** Open. Listed for work after 1.10. (The `\\?\` prefix on Windows storage paths was removed in 1.10.3.)

## Folders and indexes

### Moving an excluded folder before the first refresh

**Affects:** upgrades from earlier AIRK 1.10 releases to 1.10.4. Earlier releases recorded only the excluded path. If you move or rename the folder before the first refresh in 1.10.4, AIRK can index its contents at the new path and return them to agents.

**Workaround.** After updating, run Refresh now and wait for it to finish before moving or renaming an excluded folder. If you already moved or renamed it, exclude its new path too.

### A Mac permission question can make a folder read time out

**Affects:** macOS. AIRK may have trouble starting a read of a protected folder such as Documents while macOS asks for access. A search can take more than 10 seconds before AIRK shows “AIRK could not start reading this folder. On a Mac, check whether macOS is asking for access, then try again.”. AIRK cannot tell whether macOS is asking for permission. A slow drive can cause the same delay. We have not yet confirmed the sequence on a Mac.

- A group search can show results from the folders that answered. If you selected a particular location in the group, AIRK may still say that the service is busy or that your locations are no longer available.
- Each blocked folder can add more than 10 seconds to a group search. With several blocked folders, the whole search can time out.
- Opening one document can time out without showing the message.
- While AIRK waits for a blocked folder, another search can say “The service is busy. Try again.” even when that search is in a different folder.

**Workaround.** Check whether macOS is asking for access. Answer the question, then try again. If you deny access, AIRK keeps any existing index and cannot refresh the protected folder. To update the index, allow access in macOS settings, then refresh.

**Status.** Open in 1.10.4.

### A watched folder that you delete, move or rename leaves AIRK

When the folder is gone but the folder above it is still there, AIRK removes it from the library within seconds and deletes its index. Its exclusions and sharing choices go with it. Your files are not touched. A disconnected drive does not count as deleted.

**Workaround.** Before you move a folder, turn off watching for it with `airk index watch off --in folder:<name>`. Otherwise add it again at the new place and review its exclusions and sharing.

**Status.** Intended behavior that has surprised people. No change recorded.

### Automatic indexing can lose a retry

**Affects:** 1.10.3. A damaged retry record can keep a folder out of automatic updates. If a rebuild is interrupted after holding files aside because another program was using them, the earlier retry time can also be lost.

**Status.** Fixed in 1.10.4. AIRK replaces a damaged record and updates the folder again. An interrupted rebuild keeps the early retry for files in use.

### A refresh can wait for minutes when the folder is missing

**Affects:** folders without watching. `airk search --refresh` and `airk index refresh --wait` can give no result while AIRK tries again. The earlier index stays readable, and the refresh works again when the folder is back.

**Workaround.** Press Ctrl+C, or set a limit with `--timeout 30s`.

**Status.** Open. Listed for work after 1.10.

### A Git worktree or submodule cannot be indexed with an exclusion

**Affects:** 1.10.3 and earlier, when an indexed folder is a linked Git worktree or submodule, or lies inside one, and AIRK applies an exclusion. The exclusion can be one you added or one AIRK added because the folder was over a size limit.

**Status.** Fixed in 1.10.4. Add the worktree or submodule as its own source. When a larger source has exclusions, AIRK still skips nested linked checkouts. AIRK now checks that Git links back to the checkout and names the reason if it cannot index the folder. Some arrangements are still unsupported, including Git data kept separately with no link back to the checkout, Git data reached through a filesystem link or network drive, and folder names AIRK cannot compare safely. A folder that looks like Git's own storage can also be refused.

**Workaround for unsupported layouts.** Remove the folder's exclusions to index it. Use an ignore file inside the indexed folder (`airk help ignore-files`) to leave out files, or index an ordinary clone.

### A Git worktree or submodule can index files from its shared exclude list

**Affects:** files named only in the shared `info/exclude` of a Git worktree or submodule. AIRK indexes them while the indexed folder has no exclusions.

**Workaround.** Put the rules in an ignore file inside the indexed folder (`airk help ignore-files`).

**Status.** Open in 1.10.4.

### An exclusion can stop while AIRK is still reading the folder

**Affects:** 1.10.3, on all platforms, and in rare cases 1.10.4. If a search or another read of the folder is still running when AIRK applies an exclusion, the exclusion can stop. This can also happen with an exclusion that AIRK adds by itself. The folder then cannot be searched, its status is not available, and further changes to it are refused. The excluded files stay hidden.

**Workaround.** Run `airk index refresh --in folder:<name>`. AIRK applies the exclusion again.

**Status.** Improved in 1.10.4. AIRK now tries up to three times, over about 10 seconds. The exclusion can still stop if reads block all three attempts. The workaround is the same.

### An index with about 50 automatic exclusions cannot always move

**Affects:** 1.10.3 and 1.10.4, an index out of which AIRK left about 50 subfolders because of the size, when the path of the source folder is long. AIRK refuses to move the index with `index_setup_too_many_exclusions` and changes nothing.

**Workaround.** In Admin, open **Exclusions** and choose **Leave out all of** the folder that holds these subfolders, which replaces them with one exclusion, and then move the index.

**Status.** Open. No change planned yet.

### AIRK does not recognize every generated file

**Affects:** 1.10.3 and 1.10.4, folders with logs or other files that a program wrote. AIRK knows them by a date and a time in their names together with a fraction of a second or a long ID, and leaves out only folders with at least 50 of them. Other logs, such as `server.log` or `2026-12-01.log`, stay in the index. A folder that always holds about 50 such files can be left out at one check and be indexed at the next. The rule can also take files that you want to search, if a program saved them with such names. Examples are the recorded sessions of an agent and notes that an automation saved.

**Workaround.** To leave other files out, exclude their folder or use an ignore file (`airk help ignore-files`). To keep a folder in the index at all times, select **Keep in the index** in **Exclusions**.

**Status.** Works as designed in 1.10.3 and 1.10.4. See [generated files](../product/indexing/ingestion-limits.md#generated-files).

### A file limit above 100,000 does not work fully

**Affects:** a folder with a saved file limit above 100,000. Its first index can succeed, but AIRK refuses later work on it, such as an exclusion.

**Workaround.** Keep each folder at 100,000 files or fewer. Leave out subfolders, or add parts of it as separate folders.

**Status.** Open. No change planned yet.

### A damaged Office file can be missing without notice

When a Word, Excel or PowerPoint file is damaged or too complex, AIRK leaves it out of the index. Reading it says `Nothing is published there in this selection`, while search and overview can still show `Coverage complete`.

**Workaround.** Open the file in its Office program and save it again, or split a very large one. AIRK indexes it at the next refresh.

**Status.** Open. Listed for work after 1.10.

### A declared header configuration file held by another program fails the pass until it is closed

When a declared header configuration file (such as `compile_commands.json`) is held exclusively by another program during a scan, the pass fails and retries automatically with growing waits rather than skipping the file like an ordinary indexed file.

**Workaround.** Close the program holding the configuration file. AIRK retries automatically, or you can run `airk index refresh --in <folder>`.

**Status.** Open.

### A file that changes while AIRK reads it fails the pass and retries with longer waits

If a file (such as an actively growing log file) changes while AIRK reads it during a scan, the scan fails and retries automatically with growing waits rather than skipping the file.

**Workaround.** Exclude fast-changing log or build output files in `.airkignore` or Admin **Exclusions**.

**Status.** Open.

### Plain `airk index status` does not say why a refresh failed

After a failed automatic refresh, the command can show only `unknown` or `changes detected`. In 1.10.4, it gives more detail for a file in use and for failures reading Git’s control files.

**Workaround.** Open the folder in **Admin**, which names the reason when AIRK knows it, or add `--json` to the command.

**Status.** Open. Listed for work after 1.10.

### `airk index status` and `airk search` can report the service busy for a few minutes after a forced stop

**Affects:** Windows. After adding about 3,000 files to a watched folder of about 2,000 files, forcing `airksvc` to stop and starting it again, `airk index status` and `airk search` returned a busy error (`selection_busy`) for a few minutes before AIRK recovered and search found the new files.

A tester also saw it after an ordinary `airk service stop` and `airk service start`, with two folders of 3 and 17 files and VS Code open. Search worked for 20 to 40 seconds and then answered `selection_busy` for between 90 seconds and more than 11 minutes ([report 49](https://github.com/iokaio/airk-feedback/issues/49)).

**Workaround.** Wait a few minutes and run the command again.

**Status.** Open in 1.10.5. The cause of the prolonged busy period is unknown; `airk index status` now prints plain guidance while busy.

### Folder reads can be refused for a few seconds while AIRK saves a folder change

**Affects:** 1.10.3, on all platforms. While AIRK saves a change of the folder list or of an exclusion, also one that it makes by itself, status and search can be refused for a few seconds. The code can be `scoped_read_unavailable`, which does not say that trying again helps.

**Workaround.** Run the command again after a few seconds.

**Status.** Fixed in 1.10.4, except for [an agent's read over HTTP that is already running](#an-agents-read-over-http-can-end-without-a-reply-while-airk-saves-a-folder-change). While AIRK saves a change to folders or access, it asks you to try again in a few seconds. If it is applying a change to one folder, wait for that folder's job. If the folder list has changed, start a new command or reload a page that still shows the old selection.

### An agent's read over HTTP can end without a reply while AIRK saves a folder change

**Affects:** AIRK 1.10.3 and 1.10.4, for agents connected over HTTP. If AIRK saves a change to folders or access while a read is already running, the connection can close before the agent gets a result or a message. In 1.10.4, a read that starts during the save gets a message to try again.

**Workaround.** Ask the agent to read again. In 1.10.4, the same session continues to work.

**Status.** Open.

### Map change does not list callers that use `require()`

**Affects:** JavaScript and TypeScript files that load a module with `require()`, in every version. AIRK does not follow the names that a script takes from `require()`, so Map change does not list the callers in such a file. In 1.10.4 and earlier the map also said that its coverage was complete ([report 34](https://github.com/iokaio/airk-feedback/issues/34)).

Since 1.10.5 the map says that its coverage is partial, gives its total as "at least", and names the first file and line that load the target's file with `require()`. The note needs a file that writes the target's name and calls `require("./file")` with a relative path that fits exactly one indexed file. The map gives no such note, and can still say that its coverage is complete, in these cases:

- The module name is computed while the script runs, or it is a path alias or the name of a package.
- The relative path fits more than one indexed file, for example `money.js` beside `money.ts`.
- The file declares a `require` of its own, for example with `createRequire`.
- The file uses TypeScript's `import x = require("./file")`.
- The file takes the function under another name and never writes the target's name.
- The file reaches the target only through another file that requires it.

**Workaround.** Read the file that the note names. To list every file that writes the name, search for it, for example `airk search formatPrice --match exact --in Shop`.

**Status.** Open. Following these names is not scheduled.

### Map change can take seconds on a larger project

On a fast desktop it took 3 to 4 seconds in a project of 1,100 files and 9 seconds in one of 840 files. Names that come from a library and have no definition in the project cost the most. Search and overview answered in under half a second in the same projects.

**Workaround.** None.

**Status.** Open. The fix needs a larger change to the reader and is listed for work after 1.10.

### Linux can report "Waiting for memory" when memory is free

**Affects:** 1.9.0 to 1.10.4 on Linux, when a cgroup memory limit applies to the AIRK service. AIRK measures free memory as the limit minus the group's current use, and that use includes file cache that Linux can reclaim. After a lot of file reading, a new folder can wait with "Waiting for memory". It was seen only in test containers limited to 7 GB, with 1.9 and with 1.10.3.

**Workaround.** Restart the AIRK service, or raise the memory limit.

**Status.** An accepted risk, decided on 11 December 2026. No fix is planned unless users report it. [Proposed fix](../roadmap/ui-known-issues.md#linux-file-cache-and-memory-admission)

## Agents

### A disconnected drive or private network folder can block agent reads

If a folder you added becomes unreachable, or an online network folder is withheld from agents, agents can lose access to other folders too. AIRK cannot prove that the folders do not overlap, so it refuses the reads to protect your private files. Searching other folders yourself still works.

**Workaround.** Reconnect the network folder or drive, or remove the folder from AIRK if it must stay private or you no longer need it there. For more help, run `airk help ts-agent-no-tools`.

**Status.** Shipped as it is, decided on 22 December 2026. Narrowing the refusal is planned after 1.10.

### AIRK does not change agent settings through a link

`airk mcp connect`, Agent setup and skill installs refuse when a settings file, a folder on the way to it or your home folder path is a link. This happens with dotfiles that are linked into place, and on Linux systems where `/home` points to `/var/home`. On Linux, Setup can also refuse a home folder that is itself a link.

**Workaround.** Add the entry yourself: `airk mcp config <client> --in folder:<name>` prints it and names its file, and `airk skills guide <client>` gives the steps for skills. If Setup refuses the home folder, make the real folder your account's home folder, then run Setup again.

**Status.** Open. No change planned yet.

### Agent setup cannot write an entry for one project

Agent setup, also with **All clients**, writes each client's personal settings file. A client has one such file on a computer, and AIRK's entry in it names one folder or group. When you change to another project, the entry still names the first one until you review and save again.

**Workaround.** For Codex, Claude Code and VS Code, write the project's own file from a terminal: `airk mcp connect <client> --in <folder-or-group> --project-folder <path>`. Copilot CLI, Grok CLI and Antigravity CLI have no project file that AIRK knows. Or make a group of the folders that you work on together and set it as the default once.

**Status.** Open in 1.10.6. A [proposal](../roadmap/agent-setup-projects.md) describes the change. It is not scheduled.

## VS Code

### VS Code can move tabs into Additional Views

**Affects:** 1.10.1 to 1.10.4, with four or more tabs at the default side bar width.

**Workaround.** Widen the side bar to show more tabs.

**Status.** VS Code behavior. No change recorded.

### Chat can disappear when you select AIRK

**Affects:** 1.10.1 to 1.10.4. VS Code hides a tab that is not ticked in its own list while another tab is active.

**Workaround.** Right-click the tab row and tick **Chat**.

**Status.** VS Code behavior. AIRK does not work around it, decided on 24 December 2026.

### The MCP routing setting stays after you remove AIRK

**Affects:** 1.10.2 to 1.10.4. When VS Code supports `chat.agentHost.experimental.mcpToolRouting` and you have not set it, AIRK sets it to `false`. The setting covers every MCP server in VS Code and stays after AIRK is removed. A chat that was already open keeps VS Code's placeholder tool.

**Workaround.** Set it to `true` to keep VS Code's routing behavior. AIRK leaves a value that you set yourself.

**Status.** An accepted cost of the 1.10.2 fix.

## Not tested

For the qualification that was shortened or not run for 1.10.0 and 1.10.2, see [the reviewer record](../README.md#for-reviewers).

<a id="no-test-on-an-intel-mac"></a>
### No qualification on a physical Intel Mac

**Affects:** 1.9.0 to 1.10.4 on Intel Macs. Ordinary CI runs repository contracts on hosted Intel macOS. The release workflow builds the Intel package there and runs an indexing and read check on it. The local Mac checks for 1.10 ran on Apple silicon only.

**Workaround.** Report install problems on Intel Macs.

**Status.** Accepted for 1.9.0 on 13 December 2026. No run on a physical Intel Mac is recorded.
