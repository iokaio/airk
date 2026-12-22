// SPDX-License-Identifier: Apache-2.0
//! The structural Help topics. Authored task guides live in docs.md.
use super::Topic;

pub(super) const TOPICS: &[Topic] = &[
    Topic {
        id: "overview",
        title: "What AIRK does",
        text: r#"AIRK indexes local code and documents so you can find passages and open their original locations. Each passage identifies the indexed revision. AIRK reads the original files and stores its index separately.
The local service builds the indexes and watches the source folders. The browser and VS Code show Workbench for reading evidence, and Folders, Groups, Agent setup and Diagnostics for managing AIRK. The terminal and connected agents read the same evidence.
Help needs no folder and no running service."#,
    },
    Topic {
        id: "topics",
        title: "Help topic catalog",
        text: "Ask a question in Help or browse the release guides by title. Open a guide and continue in the same release if the reader offers another section.",
    },
    Topic {
        id: "cli",
        title: "CLI scope and invocation",
        text: r#"Use `airk --help` to list public commands or append `--help` to a command for its options. Name the folder or group with `--in` when you request evidence.
Run `airk help --all` for every command and guide. Help needs no folder and no running service. Use `airk overview`, `airk search`, `airk map`, `airk read` and `airk verify` to inspect indexed evidence, and add `--json` for one complete JSON document.
A read or a change can start an exited service if the installed pair is verified. A saved Stop stays in effect until you start it. Version, status checks and `airk doctor` leave a stopped service alone. If you lose a change's reply, run `airk doctor --request` with its request ID before trying again.
`airk version` shows the versions of the command and of the installation. `airk completion <shell>` prints a completion script for PowerShell, bash, zsh or fish."#,
    },
    Topic {
        id: "commands",
        title: "Public CLI command catalog",
        text: "The command paths come from the current AIRK parser. Read an exact command's help for its current flags, defaults and requirements.",
    },
    Topic {
        id: "tools",
        title: "MCP tool discovery and arguments",
        text: r#"Check the current client catalog for each tool's inputs. `project_overview` describes the project. `search` finds names, phrases, IDs and values. `read_source` opens the indexed path and place, or an earlier citation's `ref`. Use `map_change` for a planned change and `related_code` for one kind of link from a known target. `airk_help` reads these guides.
The terminal has its own commands for the same evidence; run `airk help --all` for the list. `airk mcp call` runs one agent tool with the access that an agent has."#,
    },
    Topic {
        id: "glossary",
        title: "Terminology",
        text: r#"An index is the searchable copy of one folder. A group is a name for several folders, or for parts of them. Deleting a group keeps its folders and their indexes. An indexed revision identifies the evidence at the time when AIRK published it.
The service builds the indexes and answers every reader. Coverage shows which folders supplied evidence. Freshness says whether an index accounts for the saved files in its folder, and when that was last checked. A citation names a passage, its location and its revision, so that you can verify it later.
A project overview describes what a folder or group contains. A change map shows what a change touches. A skill is a guide that an agent can follow.
A preview shows a change before anything happens. A receipt records what the change did. If AIRK could not confirm a change, check the original request before you repeat it."#,
    },
];
