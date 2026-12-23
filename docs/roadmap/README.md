# Roadmap

This folder records decisions made for 1.9.0, remaining risks and proposals for later work. The owner approves new work before it moves into a campaign plan and ledger.

| File | Contents |
| --- | --- |
| [1.9.1/](1.9.1/README.md) | Small defects collected for the 1.9.1 patch, one file each |
| [querylang.md](querylang.md) | Proposal: try an optional query language for search in 1.11, with eight familiar syntaxes compared and the same seven searches in the top three |
| [todo.md](todo.md) | Open follow-ups from the 1.9.0 publication: Marketplace check window, Linux and macOS asset re-verification, the Windows uninstall fix and the owner's open decisions. |
| [architecture.md](architecture.md) | Proposal: a staged reorganization of the code (generated lists, test seams, narrower crate boundaries) that keeps every behaviour and makes change safer |
| [vscode-agents-window.md](vscode-agents-window.md) | Proposal: run the AIRK extension in the VS Code Agents window through its existing editor panels, follow the active session's workspace, and declare support once tested |
| [orca.md](orca.md) | Proposal: a read-mostly Orca plugin that shows AIRK index status, search, tasks, reviews, galleries and agent activity beside the worktrees and agents Orca manages |
| [tasks.md](tasks.md) | Proposal: a permanent, searchable task index that people and AI agents read and update, so planned and partly finished work is never held only in agent memory |
| [pairing.md](pairing.md) | Proposal: AI agent pair programming as a first-class way of working, with roles, protocols, cost limits and the XP practices that fit agents |
| [pair-programming-agents.md](pair-programming-agents.md) | Proposal: a pair coordinator inside AIRK that runs the peer skills (review, decision, plan, implementation) for two agents without Orca, first with one keypress per turn. The owner agreed with its recommendations on 14 December 2026; work has not started |
| [ideas.md](ideas.md) | An assessment of the last two months of development, and 17 ideas for taking AIRK forward, ordered by value |
| [ci-and-release.md](ci-and-release.md) | December cost comparison and the parts adopted for 1.9, including standard PR feedback and the four-target release rehearsal |
| [deployment.md](deployment.md) | Proposed WSL and Linux packaging improvements, plus the source-built container supported after decision 107 |
| [remote-server/](remote-server/remote-server.md) ([extended enterprise proposal](remote-server/remote-server-extended.md)) | Proposal: an AIRK Remote Server that keeps indexes for a team's git repositories and branches, serves them read-only to local AIRK services, and offers a web interface for management, search and AI chat, with the architecture, retrieval engine, API, identity and operations options compared |
| [cleanup.md](cleanup.md) | Cleanup after 1.9, starting with removing the unreachable Management bridge pages |
| [ui-known-issues.md](ui-known-issues.md) | Outstanding regression work, dated Windows results, and the Linux file-cache and plain-index quota issues |
