# Roadmap

This folder holds proposals and follow-up lists. None of them is a commitment, and none is a guide to the current release. The owner approves each item before work starts. Most were written for the time after 1.9, before 1.10 removed models, vector search and agent launching, so check a proposal against the [current product](../README.md) before you rely on it.

## Shipped

| File | Contents |
| --- | --- |
| [querylang.md](querylang.md) | Search expressions, the query builder and suggestions. Shipped in 1.10.0 as a preview under [Decision 193](../campaigns/workbench-v2/decisions.md#decision-193--search-expressions-and-the-query-builder-ship-in-110-as-a-preview); the syntax may change. The file keeps the proposal as written, with its [mockups](querylang/README.md) |

## Adopted, in whole or in part

| File | Contents |
| --- | --- |
| [ci-and-release.md](ci-and-release.md) | The workflow used for the 1.9.0 release, and the cost comparison of 12 December 2026 behind it |
| [pair-programming-agents.md](pair-programming-agents.md) | A pair coordinator inside AIRK that runs the peer skills for two agents without Orca. The owner agreed with its recommendations on 14 December 2026; work has not started |

## Follow-up lists

| File | Contents |
| --- | --- |
| [todo.md](todo.md) | Follow-ups from the 1.9.0 publication of 13 December 2026: the Marketplace check window, Linux and macOS asset verification, the Windows uninstall fix and the owner's open decisions. None had started when the list was written |
| [ui-known-issues.md](ui-known-issues.md) | Test failures that shipped as known risks in 1.9, with dated Windows results, and the proposed fix for the [Linux memory issue](../releases/known-issues.md#linux-can-report-waiting-for-memory-when-memory-is-free). Its storage quota item was closed in 1.10 |
| [cleanup.md](cleanup.md) | Cleanup proposed after 1.9, starting with the unreachable Management bridge pages |
| [bugplan.md](bugplan.md) | Assessment of feedback issues 33 to 52, filed on 30 December 2026 against 1.10.4: 12 defects and 8 suggestions, each checked against the source, with a proposed order. None has started |

## Proposed, not started

**[Suggest an `.airkignore` rule for wildcard folder exclusions (#32)](https://github.com/iokaio/airk-feedback/issues/32).** When someone enters a folder pattern while adding a folder or editing exclusions in Admin, show the matching rule and file location beside the field. For example, if the indexed folder is `D:\code\myproj` and the entry is `D:\code\myproj\wt-*`, show “Add `/wt-*/` to `D:\code\myproj\.airkignore` to exclude folders here whose names start with `wt-`.” Keep the entry visible. Do not save it as a literal path or edit the ignore file.

| File | Contents |
| --- | --- |
| [agent-setup-projects.md](agent-setup-projects.md) | Agent setup that writes an entry for one project, as phase 2 of **All clients** in 1.10.6, with the wire change it needs and questions for the owner |
| [codemode.md](codemode.md) | A Code Mode experiment for cited searches, with JavaScript examples, a sequence diagram and a design for running scripts locally in a WebAssembly sandbox. |
| [more-cli.md](more-cli.md) | Seven small additions to the `airk` command line that make indexing and managing indexes easier, with questions for the owner |
| [architecture.md](architecture.md) | A staged reorganization of the code (generated lists, test seams, narrower crate boundaries) that keeps every behavior and makes change safer |
| [vscode-agents-window.md](vscode-agents-window.md) | Running the AIRK extension in the VS Code Agents window through its editor panels |
| [orca.md](orca.md) | A read-mostly Orca plugin that shows AIRK index status, search, tasks and reviews beside the worktrees and agents Orca manages |
| [tasks.md](tasks.md) | A permanent, searchable task index that people and AI agents read and update |
| [pairing.md](pairing.md) | AI agent pair programming as a first-class way of working, with roles, protocols and cost limits |
| [ideas.md](ideas.md) | An assessment of development from October to December 2026, and 17 ideas for taking AIRK forward |
| [deployment.md](deployment.md) | WSL and Linux packaging improvements. Its container section predates 1.10, which [does not run in a Docker container](../releases/known-issues.md#airk-does-not-run-inside-a-docker-container) |
| [remote-server/](remote-server/remote-server.md) | An AIRK Remote Server that keeps indexes for a team's Git repositories and serves them read-only to local AIRK services. [Extended enterprise proposal](remote-server/remote-server-extended.md) |

## Archived

The [1.9.1 repair plan](../archives/roadmap/1.9.1/README.md) collected defects for a 1.9.1 patch. It was suspended when [decision 175](../campaigns/workbench-v2/decisions.md) ended the 1.9 line.
