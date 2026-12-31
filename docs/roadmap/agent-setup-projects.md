# Agent setup for one project

**Proposal · 31 December 2026 · Baseline: AIRK 1.10.6. Not started. Nothing here is approved.**

AIRK 1.10.6 added **All clients** to Agent setup. One review sets the same default search location for every coding agent and installs or updates the skills. That was phase 1 of the owner's request to point all agents at the project in hand without visiting each client. This page describes phase 2: an entry that holds for one project only, so that two projects can each keep their own default.

## What phase 1 does, and where it stops

**All clients** writes each client's personal settings file. A client has one such file on a computer, and AIRK's entry in it names one folder or group. Opening another project therefore means another review that changes every client again. The entry of the first project is replaced.

The command line can already do better for three clients. `airk mcp connect`, `disconnect`, `config` and `test` take `--project-folder <PATH>` and then use the project's own file:

| Client | Project file | Phase 2 |
| --- | --- | --- |
| Codex | `.codex/config.toml` | Can be written |
| Claude Code | `.mcp.json` | Can be written |
| VS Code | `.vscode/mcp.json` | Can be written |
| Copilot CLI, Grok CLI, Antigravity CLI | None that AIRK knows | Stay with the personal file. The service refuses a project folder for them with `client_project_unsupported` |

Agent setup cannot reach those files. Its requests `AgentSetupPreview`, `AgentSetupApply` and `AgentSetupConfig` carry a client and a default, `AgentSetupTest` carries only a client, and none carries a folder. In VS Code the page calls `airk mcp … --setup`, and `--setup` excludes `--project-folder` for connect, disconnect, config and status. The results (`ClientReview`, `ClientResult`) already report a `project_folder`.

## Proposal

Add a choice above the default search location in Agent setup, for one client and for **All clients**:

- **Every project** writes the personal file, as today.
- **Only this project** writes the project file of each client that has one.

With **Only this project**, the page asks for a project. It offers the approved folders, and in VS Code it starts at the approved folder that contains the open workspace folder, as the default search location does in 1.10.6. The default search location then starts at the same folder. The review lists the three project files with their before and after entries. The three clients without a project file appear under **Left as they are** with one sentence that says why, and with a link to set their personal entry instead.

**Test all connections** and **Disconnect all** take the same choice, so that a project entry can be tested and removed where it was made.

## What has to change

1. **Requests.** The four Agent setup requests gain an optional project. This changes a wire shape, so it needs a recorded contract decision before any code, and the generated TypeScript types follow from the Rust owner.
2. **Which folders the page may name.** A browser page must not make the service write into a folder of its choosing. The proposal is that the page sends the stable ID of an approved folder and the service resolves the path, so that only folders the owner already approved can receive a file. The command line keeps its free path, because the person types it.
3. **Status.** `agents.status` reports personal entries only. With a project it must also report what the project files hold, which `airk mcp status --project-folder` already does on the command line.
4. **The VS Code host.** `AgentSetupHost` builds the `airk mcp` arguments. It needs the project argument, and the `--setup` view must accept it.
5. **The page.** The choice, the project list, the review rows and the texts. `AllClients.tsx` already saves each file on its own and reports each result, so the save needs no new design.

## Questions for the owner

1. **Files that a team commits.** `.mcp.json` and `.vscode/mcp.json` are often in Git. AIRK's entry holds a loopback address with this computer's port and the ID of a folder of this installation, so it works for nobody else. Should the review warn about a file that Git tracks, refuse it, or say nothing? AIRK would not edit `.gitignore` in any case.
2. **Two entries for one client.** When the personal file and the project file both hold AIRK's entry, each client decides which one it uses. Should Agent setup show both and say which one that client prefers, or only show the one that was asked for? Each client's documented order needs checking first.
3. **Approval inside the client.** A client may ask before it uses a server from a project file. The page can only say that AIRK did not see the client use the entry, as it does today. Is that enough?
4. **A group as the project's default.** A project folder and its default search location are different things: the file lies in one folder, and the default can be a group of several. Should **Only this project** always start with the folder itself, or remember the last group used with it?
5. **The command line.** `airk mcp connect all --in <folder>` and `airk skills install all` would give scripts what the page now has. They are a separate, smaller change that needs no wire change. Wanted?

## Smaller follow-ups from phase 1

These need no decision of the kind above and no wire change.

- **Removing skills for all clients.** Removal stays a choice for one client at a time, because it asks for the client's name as confirmation.
- **Clients that were never started.** AIRK learns that a client has no folder only when it asks for the review. The table could say so before the review if `agents.status` reported it. Claude Code has no such folder to miss, because its settings file lies in the home folder, so the review cannot tell whether Claude Code is in use.
- **Tests that were interrupted.** The service runs one connection test per session. A test that the person interrupts by opening a review can still be running when the next one starts, and that one then reports `agent_test_running`.
- **Remembering cleared boxes.** The page remembers the default search location while it is open, and forgets which clients were cleared.

## Checks that phase 2 would need

- A project entry is written only into an approved folder, and a page that names another folder is refused before any file is read.
- The personal file is byte for byte unchanged after a project save, and the reverse.
- The three clients without a project file are never asked for a project review.
- Browser Admin, VS Code Management and `airk mcp … --project-folder` produce the same review for the same request.
- A project file that changed after the review is refused, as a personal file is today.
