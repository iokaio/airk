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
