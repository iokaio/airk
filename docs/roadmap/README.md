# Roadmap

Proposals and known risks for work after the current release. **Nothing in this folder is done for 1.9.** The owner approves each item before work starts. An approved item moves into a campaign plan and its ledger.

| File | Contents |
| --- | --- |
| [architecture.md](architecture.md) | Proposal: a staged reorganization of the code (generated lists, test seams, narrower crate boundaries) that keeps every behaviour and makes change safer |
| [orca.md](orca.md) | Proposal: a read-mostly Orca plugin that shows AIRK index status, search, tasks, reviews, galleries and agent activity beside the worktrees and agents Orca manages |
| [tasks.md](tasks.md) | Proposal: a permanent, searchable task index that people and AI agents read and update, so planned and partly finished work is never held only in agent memory |
| [pairing.md](pairing.md) | Proposal: AI agent pair programming as a first-class way of working, with roles, protocols, cost limits and the XP practices that fit agents |
| [ideas.md](ideas.md) | An assessment of the last two months of development, and 17 ideas for taking AIRK forward, ordered by value |
| [ci-and-release.md](ci-and-release.md) | Proposal comparing local and hosted release qualification, with runner costs, artifact signing and a migration after 1.9 |
| [deployment.md](deployment.md) | Proposal: deployment improvements for WSL (install guidance, systemd detection), Linux (`.deb` and `.rpm` packages, a repository) and the container (fix the stale docs, decide whether to publish an image) |
| [remote-server/](remote-server/remote-server.md) ([extended enterprise proposal](remote-server/remote-server-extended.md)) | Proposal: an AIRK Remote Server that keeps indexes for a team's git repositories and branches, serves them read-only to local AIRK services, and offers a web interface for management, search and AI chat, with the architecture, retrieval engine, API, identity and operations options compared |
| [cleanup.md](cleanup.md) | Cleanup after 1.9, starting with removing the unreachable Management bridge pages |
| [ui-known-issues.md](ui-known-issues.md) | Test failures that predate the 1.9 UI redesign, shipped as known risks and addressed after 1.9 |
