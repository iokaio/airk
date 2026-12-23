# AIRK 1.10.0

AIRK indexes approved folders and searches their code and documents locally. This release replaces model-based retrieval with deterministic search and simplifies the Workbench, command line and agent setup.

## Search and review evidence

- Workbench has **Overview**, **Find** and **Map change**. Select a folder or a group, search its contents and open cited source at its original location.
- The CLI groups folder, index and job operations under `airk folder`, `airk index` and `airk job`. Use `airk overview`, `airk search`, `airk read`, `airk map` and `airk verify` to work with evidence. [CLI reference](../cli-reference.md)
- MCP offers `project_overview`, `search`, `read_source`, `map_change`, `related_code` and `airk_help`. [MCP tools](../product/interfaces/mcp.md)

## Connect an agent and see its usage

- **Agent setup** in Admin and VS Code Management helps you review and save AIRK's MCP entry, test it against AIRK, and manage optional skills. The CLI equivalents are `airk mcp` and `airk skills`. Start agent sessions from the client you use. [Agent setup](../product/setup/agent-integration.md)
- The **Usage** page shows calls and failures by agent program, tool and indexed folder over the last 7 or 30 UTC days. AIRK keeps these counts locally. [Usage](../product/usage/usage-reporting.md)

## Install or upgrade

Choose a standalone installer, a VSIX that contains the matching platform installer, or a portable ZIP. The portable launcher runs the extracted copy without registering it with Setup.

When replacing a managed 1.9 installation, approve the source folders again to rebuild their indexes. The old Workbench records stay on disk. Setup refuses retired portable registrations and preserves the extracted files. Follow the recovery steps if Setup reports one. [Installation and recovery](../product/setup/service-installation.md#retired-portable-registrations)

On Windows, a new installation uses the data of the last uninstall with **Keep my indexes and settings** again. Your folders, groups, settings and indexes are back. If an index has an older format, AIRK indexes its folder again, and the new index replaces the old one. If Setup cannot use the data of another version, it says so, leaves the files in place and starts with new storage; add your folders again. Setup shows its choice and the folders in its review. Choose other folders to start empty. This also holds after the uninstall of AIRK 1.8.213 or earlier, where Setup used to ask for a reset of the old data. [Keep indexes and settings](../product/setup/service-installation.md#keep-indexes-and-settings-when-uninstalling-on-windows)

## Known issues

- **A disconnected drive or private network folder can block agent reads.** If a folder you added becomes unreachable, or an online network folder is withheld from agents, agents can lose access to other folders too. AIRK cannot prove that the folders do not overlap, so it refuses the reads to protect your private files. Searching other folders yourself still works. Reconnect the network folder or drive, or remove the folder from AIRK if it needs to stay private or you no longer need it there. For more help, run `airk help ts-agent-no-tools`.
- **AIRK does not change agent settings through a link.** `airk mcp connect`, Agent setup and skill installs refuse when a settings file, a folder on the way to it or your home folder path is a link. This happens with dotfiles that are linked into place, and on Linux systems where `/home` points to `/var/home`. Add the entry yourself: `airk mcp config <client> --in folder:<name>` prints it and names its file, and `airk skills guide <client>` gives the steps for skills. On Linux, Setup can also refuse a home folder that is itself a link. Make the real folder your account's home folder, then run Setup again.
- **Plain `airk index status` does not say why a refresh failed.** After a failed automatic refresh it shows only `unknown` or `changes detected`. Open the folder in **Admin**, which names the reason when AIRK knows it, or add `--json` to the command.
- **A portable copy does not start after its folder moves.** This happens when you move or rename the folder or one above it, or when its drive gets another letter. The launcher says that the AIRK service exited before it was ready. Move the folder back to where it first ran. To use AIRK in the new place, extract a new copy there and add your folders again.
- **A portable copy counts its own data as program files.** In **Admin**, under **Diagnostics**, **Storage**, the size of **Program files** already includes the indexes, settings, cache and logs listed below it, so do not add the rows together. On Windows these paths start with `\\?\`. Leave that prefix out when you type a path elsewhere.
- **On Linux and macOS, close AIRK before you repair it.** A repair stops the service before it looks for other AIRK programs, such as a command in another terminal. If one is open, the repair stops with `installation_files_in_use` and the service stays off. Close the listed programs, then run the command shown after `To finish it, run:`. Running the installer again only prints that command. Uninstall also refuses while a program file is missing, so run `airk service repair` first.
- **A watched folder that you delete, move or rename leaves AIRK.** When the folder is gone but the folder above it is still there, AIRK removes it from the library within seconds and deletes its index. Its exclusions and sharing choices go with it. Your files are not touched. To move a folder, turn off watching for it first (`airk index watch off --in folder:<name>`), or add it again at the new place and review its exclusions and sharing. A drive that is disconnected does not count as deleted.
- **A refresh can wait for minutes when the folder is missing.** For a folder without watching, `airk search --refresh` and `airk index refresh --wait` can give no result while AIRK tries again. Press Ctrl+C, or set a limit with `--timeout 30s`. The earlier index stays readable, and the refresh works again when the folder is back.
- **AIRK does not run inside a Docker container.** A container's own files are on overlayfs, a filesystem that AIRK does not support. The AIRK service does not start there, and its log shows `registry_wal_local_volume_required`. With the home folder on an ext4 volume the service starts, but adding a folder still fails with `index_setup_paths_overlap`. Install AIRK on Ubuntu itself or in Ubuntu under WSL, not in a container. Your own containers can keep running beside it.
- **Upgrading a default Mac installation of 1.9.0.** Setup can stop with “AIRK is still open” because the 1.9.0 login item keeps starting the AIRK service again. Turn off AIRK in **System Settings > General > Login Items & Extensions**, then run the installer again. This workaround has not been tested end to end. If Setup still stops, [open an issue](https://github.com/iokaio/airk/issues).
- **Windows uninstall can stop part way.** If it reports `inno_program_cleanup_incomplete`, start the AIRK uninstaller again to continue the saved removal. Let it finish before you run Setup.
