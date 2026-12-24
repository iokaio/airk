# Known issues

As of AIRK 1.10.2, published 24 December 2026 ([GitHub release](https://github.com/iokaio/airk/releases/tag/v1.10.2)). An entry affects 1.10.0 to 1.10.2 on every platform unless it says otherwise. "No change planned yet" means that no work on the issue is scheduled. To report a new problem, run `airk help report-a-problem` or [open an issue](https://github.com/iokaio/airk-feedback/issues/new). Report a security problem as [SECURITY.md](../../SECURITY.md) describes, not in a public issue.

For maintainers: this page owns the list of open issues, and other pages link to it. Update it in the same pull request as each release note. Each status comes from the [1.10 delivery record](../campaigns/trim/ledger.md). The notes for [1.10.0](release-1.10.0.md#known-issues), [1.10.1](release-1.10.1.md#known-issues) and [1.10.2](release-1.10.2.md#known-issues) keep the lists as published.

## Install, upgrade and repair

### Upgrading a default Mac installation of 1.9.0

**Affects:** macOS, when the 1.10 installer replaces 1.9.0. Setup can stop with "AIRK is still open" because the 1.9.0 login item keeps starting the AIRK service again.

**Workaround.** Turn off AIRK in **System Settings > General > Login Items & Extensions**, then run the installer again. This workaround has not been tested end to end. If Setup still stops, open an issue.

**Status.** Open. No change planned yet.

### Windows uninstall can stop part way

**Affects:** Windows. The uninstaller reports `inno_program_cleanup_incomplete`.

**Workaround.** Start the AIRK uninstaller again to continue the saved removal. Let it finish before you run Setup.

**Status.** Open. No change planned yet.

### On Linux and macOS, close AIRK before you repair it

**Affects:** Linux and macOS. A repair stops the service before it looks for other AIRK programs, such as a command in another terminal. If one is open, the repair stops with `installation_files_in_use` and the service stays off. Uninstall also refuses while a program file is missing.

**Workaround.** Close the listed programs, then run the command shown after `To finish it, run:`. Running the installer again only prints that command. Before an uninstall that refuses, run `airk service repair`.

**Status.** Open. No change planned yet.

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

**Affects:** portable copies. In **Admin**, under **Diagnostics**, **Storage**, the size of **Program files** already includes the indexes, settings, cache and logs listed below it. On Windows these paths start with `\\?\`.

**Workaround.** Do not add the rows together. Leave the `\\?\` prefix out when you type a path elsewhere.

**Status.** Open. Listed for work after 1.10.

## Folders and indexes

### A watched folder that you delete, move or rename leaves AIRK

When the folder is gone but the folder above it is still there, AIRK removes it from the library within seconds and deletes its index. Its exclusions and sharing choices go with it. Your files are not touched. A disconnected drive does not count as deleted.

**Workaround.** Before you move a folder, turn off watching for it with `airk index watch off --in folder:<name>`. Otherwise add it again at the new place and review its exclusions and sharing.

**Status.** Intended behavior that has surprised people. No change recorded.

### A refresh can wait for minutes when the folder is missing

**Affects:** folders without watching. `airk search --refresh` and `airk index refresh --wait` can give no result while AIRK tries again. The earlier index stays readable, and the refresh works again when the folder is back.

**Workaround.** Press Ctrl+C, or set a limit with `--timeout 30s`.

**Status.** Open. Listed for work after 1.10.

### A Git worktree or submodule cannot be indexed with an exclusion

**Affects:** a folder that is itself a linked Git worktree or a submodule, added with an exclusion for a path inside it. The folder stays in the list with `Index: failed` and no files, and AIRK does not name the reason.

**Workaround.** Remove the folder and add it again without the exclusion, or add an ordinary clone of the repository.

**Status.** Open. No change planned yet.

### A damaged Office file can be missing without notice

When a Word, Excel or PowerPoint file is damaged or too complex, AIRK leaves it out of the index. Reading it says `Nothing is published there in this selection`, while search and overview can still show `Coverage complete`.

**Workaround.** Open the file in its Office program and save it again, or split a very large one. AIRK indexes it at the next refresh.

**Status.** Open. Listed for work after 1.10.

### Plain `airk index status` does not say why a refresh failed

After a failed automatic refresh it shows only `unknown` or `changes detected`.

**Workaround.** Open the folder in **Admin**, which names the reason when AIRK knows it, or add `--json` to the command.

**Status.** Open. Listed for work after 1.10.

### Map change can take seconds on a larger project

On a fast desktop it took 3 to 4 seconds in a project of 1,100 files and 9 seconds in one of 840 files. Names that come from a library and have no definition in the project cost the most. Search and overview answered in under half a second in the same projects.

**Workaround.** None.

**Status.** Open. The fix needs a larger change to the reader and is listed for work after 1.10.

### Linux can report "Waiting for memory" when memory is free

**Affects:** 1.9.0 to 1.10.2 on Linux, when a cgroup memory limit applies to the AIRK service. AIRK measures free memory as the limit minus the group's current use, and that use includes file cache that Linux can reclaim. After a lot of file reading, a new folder can wait with "Waiting for memory". It was seen only in a 1.9 test container limited to 7 GB. No 1.10 run has shown it, and the calculation is unchanged.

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

## VS Code

### VS Code can move tabs into Additional Views

**Affects:** 1.10.1 and 1.10.2, with four or more tabs at the default side bar width.

**Workaround.** Widen the side bar to show more tabs.

**Status.** VS Code behavior. No change recorded.

### Chat can disappear when you select AIRK

**Affects:** 1.10.1 and 1.10.2. VS Code hides a tab that is not ticked in its own list while another tab is active.

**Workaround.** Right-click the tab row and tick **Chat**.

**Status.** VS Code behavior. AIRK does not work around it, decided on 24 December 2026.

### The MCP routing setting stays after you remove AIRK

**Affects:** 1.10.2. When VS Code supports `chat.agentHost.experimental.mcpToolRouting` and you have not set it, AIRK sets it to `false`. The setting covers every MCP server in VS Code and stays after AIRK is removed. A chat that was already open keeps VS Code's placeholder tool.

**Workaround.** Set it to `true` to keep VS Code's routing behavior. AIRK leaves a value that you set yourself.

**Status.** An accepted cost of the 1.10.2 fix.

## Not tested

For the qualification that was shortened or not run for 1.10.0 and 1.10.2, see [the reviewer record](../README.md#for-reviewers).

<a id="no-test-on-an-intel-mac"></a>
### No qualification on a physical Intel Mac

**Affects:** 1.9.0 to 1.10.2 on Intel Macs. Ordinary CI runs repository contracts on hosted Intel macOS. The release workflow builds the Intel package there and runs an indexing and read check on it. The local Mac checks for 1.10 ran on Apple silicon only.

**Workaround.** Report install problems on Intel Macs.

**Status.** Accepted for 1.9.0 on 13 December 2026. No run on a physical Intel Mac is recorded.
