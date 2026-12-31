# AIRK 1.10.6

[Release status and downloads](https://github.com/iokaio/airk/releases)

AIRK 1.10.6 lets you connect every coding agent to AIRK in one review. Before, Agent setup changed one client at a time.

**Upgrading from 1.10.3 or earlier with excluded folders?** After updating, run Refresh now and wait for it to finish before moving or renaming an excluded folder. If you already moved or renamed it, exclude its new path too. [Why this matters for agent searches](known-issues.md#moving-an-excluded-folder-before-the-first-refresh)

## Agent setup

- **All clients** is a new choice in the **Client** list of Agent setup, in Admin in the browser and in VS Code. Pick one default search location, and AIRK prepares the change for Codex, Claude Code, VS Code, Copilot CLI, Grok CLI and Antigravity CLI together. Clear the box of a client to leave it as it is.
- One review shows everything before anything is written: AIRK's entry in each settings file before and after, the skills that would be installed or updated by name, and what AIRK leaves alone with the reason. Clear any change you do not want, then save.
- AIRK saves the files one after another and reports each result. A file that AIRK refuses, for example because it changed after the review, does not hold back the others. If an answer is lost, AIRK reads the file again and never sends the change a second time. If you open another page while AIRK saves, the save goes on, and Admin shows how it ended.
- The review installs missing skills and updates older ones unless you clear **Install or update the skills**. AIRK uses at most two folders, the shared `~/.agents/skills` and Claude Code's `~/.claude/skills`, and only those that the selected clients read. A copy that you changed, or that AIRK did not install, stays as it is, and the review names it. Connecting a single client still never adds a skill.
- In VS Code the default search location starts at the approved folder that contains your open workspace folder, so the review points every agent at the project you are working on. In the browser it starts at the location that your connected clients already share.
- **Test all connections** runs the connection test for each client that has AIRK's entry and links to the client's page when a test needs review. **Disconnect all** reviews the removal of AIRK's entry from each client and keeps your skills.

AIRK leaves out a client whose settings folder does not exist yet, which means that you never started that client on this computer. Start the client once and review again. Claude Code is the exception: it keeps its settings in a file in your home folder, so the review offers to create that file and to install the skills for it even if you never used Claude Code. Clear its box to leave it out. [Agent setup](../product/setup/agent-integration.md#set-up-every-client-at-once)

Each client still has one personal entry on a computer, which names one folder or group. An entry for a single project needs `--project-folder` in a terminal. [Proposal for project entries in Agent setup](../roadmap/agent-setup-projects.md)

## Install or upgrade

An ordinary upgrade from AIRK 1.10 keeps your folders, indexes and settings. If you use AIRK 1.9, follow the [upgrade instructions](release-1.10.0.md#install-or-upgrade).

In VS Code, update the extension to 1.10.6 to get **All clients**. In the browser it comes with the AIRK installation of 1.10.6.

## Known issues

- [Agent setup cannot write an entry for one project](known-issues.md#agent-setup-cannot-write-an-entry-for-one-project).
- [Map change does not list callers that use `require()`](known-issues.md#map-change-does-not-list-callers-that-use-require).
- [Search can report the service busy for minutes after a restart](known-issues.md#airk-index-status-and-airk-search-can-report-the-service-busy-for-a-few-minutes-after-a-forced-stop). The cause is unknown ([report 49](https://github.com/iokaio/airk-feedback/issues/49)).

See [known issues](known-issues.md).
