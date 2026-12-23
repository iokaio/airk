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
