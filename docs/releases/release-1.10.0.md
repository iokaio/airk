# AIRK 1.10.0

AIRK indexes approved folders and searches their code and documents locally. This release replaces model-based retrieval with deterministic search and simplifies the Workbench, command line and agent setup.

## Search and review evidence

- Workbench has **Overview**, **Find** and **Map change**. Select a folder or a group, search its contents and open cited source at its original location.
- **Search expressions (Preview)** combine words and filters in one line. Find in the browser and VS Code offers **Expression**, suggestions and **Query builder**. In a terminal, use `airk search --expr`. A connected agent can pass a person's expression to `search`. Plain search is the default and the expression syntax may change. Run `airk help search-expressions` for examples.
- **Quieter results.** Filter notices and warnings about unsupported files or size limits stay in **Details**. Workbench still names any selected folder it could not search. **Folders** in Admin shows the count of files left out.
- **Easier folder browsing.** Dialogs, menus and folder lists stay within the available window. In **Add folder → Browse**, a long list scrolls and the action buttons stay within reach.
- The CLI groups folder, index and job operations under `airk folder`, `airk index` and `airk job`. Use `airk overview`, `airk search`, `airk read`, `airk map` and `airk verify` to work with evidence. [CLI reference](../cli-reference.md)
- MCP offers `project_overview`, `search`, `read_source`, `map_change`, `related_code` and `airk_help`. [MCP tools](../product/interfaces/mcp.md)

## Connect an agent and see its usage

- **Agent setup** in Admin and VS Code Management helps you review and save AIRK's MCP entry, test it against AIRK, and manage optional skills. The CLI equivalents are `airk mcp` and `airk skills`. Start agent sessions from the client you use. [Agent setup](../product/setup/agent-integration.md)
- The **Usage** page shows calls and failures by agent program, tool and indexed folder over the last 7 or 30 UTC days. AIRK keeps these counts locally. [Usage](../product/usage/usage-reporting.md)

## Install or upgrade

Choose a standalone installer, a VSIX that contains the matching platform installer, or a portable ZIP.

For the portable ZIP, extract into a new private folder under your user profile or home. On Windows, unblock the ZIP and use the guide's `icacls` step to make the new folder private before extracting. Run `.\rk.cmd open` from that folder. On Linux and macOS, make the destination with `mkdir -m 700`, unzip there and run `./rk open`. Add folders in Admin. For headless use, choose an installer. [Portable instructions](../../installers/guide/installation.md#use-the-portable-zip)

Setup replaces the program from a published AIRK 1.9 release on Windows, macOS and Linux and starts 1.10 with an empty folder list. The upgrade leaves the 1.9 indexes and service state in place without reading them, and uninstalling 1.10 leaves them there too. Once 1.10 works, you can delete the old folders at the defaults below or at the locations you configured in 1.9.

| Default 1.9.0 folders | Index data | Service state |
| --- | --- | --- |
| Windows | `%LOCALAPPDATA%\AIRK Service\data\indexes` | `%LOCALAPPDATA%\AIRK Service\state\service` |
| macOS | `~/Library/Application Support/AIRK/data/indexes` | `~/Library/Application Support/AIRK/state/service` |
| Linux | `~/.local/share/airk/indexes` | `~/.local/state/airk/service` |

AIRK 1.10 keeps its own data in a `trim` folder alongside the old storage, so do not delete the parent folders `AIRK Service`, `AIRK` or `airk`.

Approve your source folders again to rebuild their indexes. Setup refuses retired portable registrations and preserves the extracted files. Follow the recovery steps if Setup reports one. [Installation and recovery](../product/setup/service-installation.md#retired-portable-registrations)

On Windows, a new installation uses the data of the last uninstall with **Keep my indexes and settings** again. Your folders, groups, settings and indexes are back. If an index has an older format, AIRK indexes its folder again, and the new index replaces the old one. If Setup cannot use the data of another version, it says so, leaves the files in place and starts with new storage; add your folders again. Setup shows its choice and the folders in its review. Choose other folders to start empty. This also holds after the uninstall of AIRK 1.8.213 or earlier, where Setup used to ask for a reset of the old data. [Keep indexes and settings](../product/setup/service-installation.md#keep-indexes-and-settings-when-uninstalling-on-windows)

### Service lifetime

On Windows, the AIRK service normally keeps running when you close the terminal or editor that started it. **Stop service** still stops it deliberately. With **Keep running** off, AIRK ends after three minutes without work, a watched folder, or a connection or signed-in browser that needs it.

### Help and feedback

**Report a problem** and **Join the community** are on the Help home page, in VS Code and in terminal Help. Run `airk help report-a-problem` for the issue link and diagnostics guidance, or `airk help join-the-community` for the Ioka Discord.

## Known issues

- **A Windows job can still stop AIRK when its starter closes.** Some terminals, editors and other host programs run in a Windows job that forbids child processes from leaving it. If Windows refuses the breakaway, AIRK starts inside that job and warns: “A Windows job may stop AIRK when the program that started it closes, even with Keep running on.” Start AIRK from a regular terminal outside the restricted job if you need it to stay running.
- **A disconnected drive or private network folder can block agent reads.** If a folder you added becomes unreachable, or an online network folder is withheld from agents, agents can lose access to other folders too. AIRK cannot prove that the folders do not overlap, so it refuses the reads to protect your private files. Searching other folders yourself still works. Reconnect the network folder or drive, or remove the folder from AIRK if it needs to stay private or you no longer need it there. For more help, run `airk help ts-agent-no-tools`.
- **AIRK does not change agent settings through a link.** `airk mcp connect`, Agent setup and skill installs refuse when a settings file, a folder on the way to it or your home folder path is a link. This happens with dotfiles that are linked into place, and on Linux systems where `/home` points to `/var/home`. Add the entry yourself: `airk mcp config <client> --in folder:<name>` prints it and names its file, and `airk skills guide <client>` gives the steps for skills. On Linux, Setup can also refuse a home folder that is itself a link. Make the real folder your account's home folder, then run Setup again.
- **Plain `airk index status` does not say why a refresh failed.** After a failed automatic refresh it shows only `unknown` or `changes detected`. Open the folder in **Admin**, which names the reason when AIRK knows it, or add `--json` to the command.
- **Windows can refuse a downloaded portable ZIP.** For `airk: alternate streams require manual recovery`, use `Unblock-File` on the ZIP and extract it again. For `airk: private object grants foreign access`, use the guide's `icacls` step on a new destination before extracting again. [Portable instructions](../../installers/guide/installation.md#use-the-portable-zip)
- **A portable copy does not start after its folder moves.** This happens when you move or rename the folder or one above it, or when its drive gets another letter. The launcher says that the AIRK service exited before it was ready. Move the folder back to where it first ran. To use AIRK in the new place, extract a new copy there and add your folders again.
- **A portable copy counts its own data as program files.** In **Admin**, under **Diagnostics**, **Storage**, the size of **Program files** already includes the indexes, settings, cache and logs listed below it, so do not add the rows together. On Windows these paths start with `\\?\`. Leave that prefix out when you type a path elsewhere.
- **On Linux and macOS, close AIRK before you repair it.** A repair stops the service before it looks for other AIRK programs, such as a command in another terminal. If one is open, the repair stops with `installation_files_in_use` and the service stays off. Close the listed programs, then run the command shown after `To finish it, run:`. Running the installer again only prints that command. Uninstall also refuses while a program file is missing, so run `airk service repair` first.
- **A watched folder that you delete, move or rename leaves AIRK.** When the folder is gone but the folder above it is still there, AIRK removes it from the library within seconds and deletes its index. Its exclusions and sharing choices go with it. Your files are not touched. To move a folder, turn off watching for it first (`airk index watch off --in folder:<name>`), or add it again at the new place and review its exclusions and sharing. A drive that is disconnected does not count as deleted.
- **A refresh can wait for minutes when the folder is missing.** For a folder without watching, `airk search --refresh` and `airk index refresh --wait` can give no result while AIRK tries again. Press Ctrl+C, or set a limit with `--timeout 30s`. The earlier index stays readable, and the refresh works again when the folder is back.
- **A Git worktree or submodule cannot be indexed with an exclusion.** This happens when the folder you add is itself a linked Git worktree or a submodule and you leave out a path inside it. The folder stays in the list with `Index: failed` and no files, and AIRK does not name the reason. Remove the folder and add it again without the exclusion, or add an ordinary clone of the repository.
- **A damaged Office file can be missing without notice.** When a Word, Excel or PowerPoint file is damaged or too complex, AIRK leaves it out of the index. Reading it says `Nothing is published there in this selection`, while search and overview can still show `Coverage complete`. Open the file in its Office program and save it again, or split a very large one. AIRK indexes it at the next refresh.
- **Map change can take seconds on a larger project.** On a fast desktop it took 3 to 4 seconds in a project of 1,100 files and 9 seconds in one of 840 files. Names that come from a library and have no definition in the project cost the most. Search and overview answered in under half a second in the same projects.
- **AIRK does not run inside a Docker container.** A container's own files are on overlayfs, a filesystem that AIRK does not support. The AIRK service does not start there, and its log shows `registry_wal_local_volume_required`. With the home folder on an ext4 volume the service starts, but adding a folder still fails with `index_setup_paths_overlap`. Install AIRK on Ubuntu itself or in Ubuntu under WSL, not in a container. Your own containers can keep running beside it.
- **Upgrading a default Mac installation of 1.9.0.** Setup can stop with “AIRK is still open” because the 1.9.0 login item keeps starting the AIRK service again. Turn off AIRK in **System Settings > General > Login Items & Extensions**, then run the installer again. This workaround has not been tested end to end. If Setup still stops, [open an issue](https://github.com/iokaio/airk-feedback/issues/new).
- **Windows uninstall can stop part way.** If it reports `inno_program_cleanup_incomplete`, start the AIRK uninstaller again to continue the saved removal. Let it finish before you run Setup.

## Downloads and verification

For the installer, VS Code package or portable ZIP, choose your platform on the [AIRK downloads page](https://airk.ioka.io/#downloads) or in [GitHub Releases](https://github.com/iokaio/airk/releases). Check the filename and SHA-256 before installation. The [artifact verification guide](../product/setup/release-verification.md) explains the manifests and signatures. In VS Code, you can also install AIRK from the [Visual Studio Marketplace](https://marketplace.visualstudio.com/items?itemName=iokaio.airk).
