# AIRK 1.9.12

AIRK 1.9.12 focuses on the first Workbench journey, from installing AIRK Service and indexing a folder to reviewing an agent’s work. AIRK indexes and searches locally. The agent you choose runs through its own CLI and account.

## Publication

Publication details and checksums will be linked here after the release is published.

## What's new

### Workbench from first run

- Setup and Service status are easier to find from VS Code. Workbench distinguishes the folders you selected from project-wide settings and offers actions where a missing folder, index, or service blocks the next step.
- Search shows coverage by index. Select a result to inspect its passage and source, then add it to the outgoing context. Preview shows the destination, working folder, effective permission and the evidence the agent will receive.
- The browser and VS Code use the same Workbench navigation for Search, Context, Records and Activity. Management is separate for service, project, index and agent settings.
- Choose **Read only** for the conversation even if the agent has a saved edit permission. It stays a conversation choice and can’t be saved as the default. When an agent sends a proposed change with an edit approval request, Workbench shows it before you decide. Large changes are labeled when truncated.

### Review a recorded turn

VS Code lists recorded sessions with their agent and date and opens the selected session under the window’s folder scope. Browser Activity and the CLI can read the same saved record. The record includes approval decisions, the agent’s recorded statement and command exit, and file changes and coverage when the write folder was observed.

## Fixes

- The browser helper can start an account-backed Copilot turn from Preview without interrupting live replies.
- Workbench reads the proposed changes supplied by the Copilot ACP client. For a Codex request covering several files, the approval applies to the whole request, and Workbench shows the affected files and their changes. A path that cannot be resolved inside the write folder blocks approval.
- A completed Copilot edit turn shows the approvals, exit and edits in live Tool activity and in the saved record. A read-only terminal Codex turn retains its exit and settlement.
- Browser navigation between projects keeps the draft. The browser and VS Code run the guide selected in Records. In the terminal, Enter submits a typed Send confirmation, and a numbered record opens across the selected indexes.
- Windows Setup recognizes its own CLI shortcut files during removal. It reports files kept during removal without interrupting a completed uninstall. On Unix, the uninstall command reports the outcome, and a stopped removal can print the command to resume it.

## Upgrade and compatibility

- Launch the installer for your platform. Setup verifies the existing installation before an in-place replacement and keeps its indexed data and settings. If setup reports an interrupted operation, keep the named recovery files and follow the instructions it prints.
- On removal, **Keep** preserves indexes and settings. **Remove everything** removes storage whose ownership AIRK can verify. Review the outcome for paths that remain.
- Downgrades are unsupported. In particular, the 1.9.0 Linux installer can refuse the setup records that a newer purge leaves for recovery.
- VS Code 1.140 or later and a separately installed compatible AIRK Service are required. To install the universal VSIX, open **Extensions → … → Install from VSIX…**, or run `code --install-extension airk-1.9.12.vsix` from its download folder.
- Workbench agent sessions on Linux require kernel 6.5 or newer. macOS installers require macOS 13.3 or later.

## Platforms and packages

Use the [downloads page](https://airk.ioka.io/) for platform instructions. Check the published asset list and SHA-256 checksums for the exact files in this release.

| Platform | Release workflow outputs |
| --- | --- |
| Windows x64 | Signed installer and portable ZIP |
| macOS Apple silicon and Intel x64 | Signed and notarized DMG and portable ZIP |
| Linux x64 | Installer and portable tar.gz |
| VS Code | Universal VSIX |

## Known issues

- **Recovery messages.** The Linux installer can print the interruption command twice with different recovery folders. On Windows, the displayed recovery command for an unfinished 1.9.0 removal can start an older uninstaller that cannot accept it. Run Setup again in that Windows case.
- **Removal leftovers.** The Windows result can omit the AIRK Service parent folder even when it names the folders inside. Index retirement can leave empty scaffolding in an external storage directory and omit it from the result.
- **Upgrading a default Mac installation of 1.9.0.** Setup can stop with “AIRK is still open” (UT-104).<sup>1</sup>
- **macOS command path.** A new Terminal may not find `airk` after a default installation. The Mac installer README gives the link location under `~/.local/bin`.
- **Browser helper exit.** If the helper ends during a turn, **Check turn status** can retry the old helper without restoring live replies.
- **VS Code project selection.** A window selection that includes a folder outside the selected project can be refused without a corrective step on screen. An earlier folder notice may also stay visible after you discard a draft and switch projects. Review the current selection before applying.
- **Terminal notices.** Some permission or child-agent notices can appear on the same line as the preceding reply.
- **Storage and memory.** New plain indexes can exceed configured storage quotas. In memory-constrained Linux environments, the service can count reclaimable file cache as memory in use. The known-issues list gives workarounds.
- **Intel Mac qualification.** Current testing uses Apple silicon for local installation journeys. See the known-issues list for the earlier hosted Intel coverage.

[Workbench known issues](../campaigns/workbench-v2/known-issues.md) · [User test run and deferred findings](../archives/roadmap/1.9.1/user-test-run.md)

## Validation

The scored Workbench run recorded two accepted scenarios for each combination of Claude Code, Codex and GitHub Copilot in the browser, VS Code and the terminal. That is scoped evidence of those scenarios. Final candidate and publication checks have their own records.

[Implementation plan](../archives/roadmap/1.9.1/impl-plan.md) · [Findings tracker](../archives/roadmap/1.9.1/findings-tracker.md) · [User test run](../archives/roadmap/1.9.1/user-test-run.md)

<sup>1</sup> If you have installed 1.9.0 on a Mac with the default login startup, the upgrade can stop with “AIRK is still open” because the 1.9.0 login item keeps restarting the AIRK service. Turn off AIRK in System Settings > General > Login Items & Extensions and try the installer again (this workaround has not been tested end to end), then [open an issue](https://github.com/iokaio/airk/issues) if it still stops.
