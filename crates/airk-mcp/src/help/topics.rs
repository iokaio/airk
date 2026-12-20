// SPDX-License-Identifier: Apache-2.0
//! The structural Help topics. Authored task guides live in docs.md.
use super::Topic;

pub(super) const TOPICS: &[Topic] = &[
    Topic {
        id: "overview",
        title: "What AIRK does",
        text: r#"AIRK indexes local code and documents so you can find passages and open their original locations. Each passage identifies the indexed revision. AIRK reads the original files and stores its index separately.
The local service hosts indexes and watches source folders. The browser and VS Code provide Management, Workbench and Help. Use Management to configure indexes and clients, and Workbench to read evidence or reopen saved records.
Ask a question in Help before choosing a project. If the local service is unavailable, browse the installed release guides."#,
    },
    Topic {
        id: "topics",
        title: "Help topic catalog",
        text: "Ask a question in Help or browse the release guides by title. Open a guide and continue in the same release if the reader offers another section.",
    },
    Topic {
        id: "cli",
        title: "CLI scope and invocation",
        text: r#"Use `airk --help` to list public commands or append `--help` to a command for its options. Select the intended folder or index set before requesting evidence.
Run `airk tools list --output json` for complete tool definitions, or `airk tools help find_code` for one description. Run `airk help` to open release guidance without choosing a project. Use `airk tests`, `airk find`, `airk related` or `airk map` to inspect indexed evidence.
Ordinary online commands can start an exited service if the installed pair is verified. A saved Stop stays in effect until you start it. Version, service status, lifecycle and offline diagnostics leave a stopped service alone. If you lose a change's reply, check the original request before trying again."#,
    },
    Topic {
        id: "commands",
        title: "Public CLI command catalog",
        text: "The command paths come from the current AIRK parser. Read an exact command's help for its current flags, defaults and requirements.",
    },
    Topic {
        id: "mcp",
        title: "MCP connections and response modes",
        text: r#"Agents connect to the local HTTP tool address at `127.0.0.1`. The address takes no token and there is no certificate to trust. A local program can reach the service without a credential helper.
To read a folder, the agent uses the index or set chosen when it was connected, or the default for its open workspace folder. If neither is set, connect again with the intended folders or save a workspace default.
The connection offers `find_code`, `related_code`, `airk_help`, `trail_query`, `read_work` and `read_document`. Reconnect if the client still shows an older catalog. Detailed replies include source locations, scope, coverage and readiness."#,
    },
    Topic {
        id: "tools",
        title: "MCP tool discovery and arguments",
        text: r#"Check the current client catalog for each tool's inputs. `find_code` locates names and phrases. `related_code` finds evidence near a target or follows a call path. `airk_help` reads release guides. `trail_query` opens the Workbench trail. `read_work` reopens saved references. `read_document` reads indexed documents with their original locations.
Run `airk tools list` to see additional command-line tools. `airk_list_files` lists indexed paths, `airk_search` finds passages, `airk_context` and `airk_read_file` expand excerpts, and `airk_file_info` explains extraction and source locations.
`airk_outline`, `airk_symbols` and `airk_code_facts` navigate code. `airk_imports`, `airk_references` and `airk_relationships` find bounded dependency and occurrence evidence. `airk_document_facts` finds structured and prose facts.
`airk_capabilities` reports supported adapters, and `airk_status` reports index, service and work status. `airk_covering_tests` finds candidate tests, and `airk_session_map` summarizes repository structure.
Run `airk tools help` with a tool name for its accepted arguments. Long argument files are limited to 64 KiB."#,
    },
    Topic {
        id: "glossary",
        title: "Terminology",
        text: r#"An index holds searchable evidence from selected folders. An index set groups indexes under a name. Removing a set leaves the indexes it grouped. An indexed revision identifies the searchable evidence at the time AIRK published it.
The service manages indexes. Search coverage shows which folders supplied evidence. Freshness says whether an index accounts for the saved files in its folder, and when that was last checked. Check the original file when it matters whether one passage is current.
A session map summarizes a repository's structure. Covering tests are files that reference or exercise a piece of code. Agent settings control which tools and observations are available.
A receipt records an action's observed outcome. If AIRK could not confirm a change, check the original request before repeating it."#,
    },
];
