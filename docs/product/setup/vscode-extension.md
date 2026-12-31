# AIRK in VS Code

This guide describes the extension of AIRK 1.10. The [extension README](../../../packages/vscode/README.md) is the short version for the Marketplace.

Install the extension from the Marketplace, or install the [VSIX for your platform](../../../packages/vscode/README.md#install-the-vs-code-extension-from-a-vsix). The VSIX contains the matching [AIRK installer](service-installation.md). The extension reuses a compatible installation.

If Setup finds a damaged settings database, use the standalone installer for your installed version or a newer one. The VS Code extension can’t approve starting with new settings. Review the folders the installer will keep, then approve the change if you want to proceed. Add your folders again in AIRK Management and choose **Check again** in VS Code.

## Views

| View | Place | Use |
| --- | --- | --- |
| Folders | **AIRK Nav** in the Activity Bar | Lists the folders and groups, their state and the state of the service. Select one to search it in the Workbench. |
| Workbench | **AIRK** tab in the Secondary Side Bar | **Overview**, **Find** and **Map change**, with the preview, the citations and the copied brief. You can move the view, and AIRK opens it where you put it. |
| Admin | Editor tab | Folders, groups, Add folder, Agent setup, Usage, index health, storage, the service and Help. These are the pages of Admin in the browser. |

If another tab, such as Chat, disappears when you select AIRK, right-click the tab row and select that tab in the list. VS Code hides an unticked tab while another tab is open.

**Map Change** starts at a selected symbol: use the context menu, `Ctrl+K Alt+M` (`Cmd+K Alt+M` on macOS) or the Command Palette. AIRK reads saved files, and the Workbench says so when the file has unsaved changes. Opening a folder in VS Code creates no index. When two approved folders hold the file by the same source folder, AIRK chooses none of them, and you select where to search.

**Open original** checks the cited place with AIRK, then opens the file in the editor with the cited lines selected. If the file changed after it was indexed, it opens without a selection and VS Code says that the lines may have moved. When AIRK cannot check the place, it opens nothing and says so. Office documents, PDF files and pictures open in your own program for them. For another file that VS Code cannot show, use **Copy location**.

When the service stops, the results on the page stay and the view says that AIRK does not answer. When another service starts, or access to the folders ends, the view removes its results and keeps the question that you typed.

## Installation and evidence privacy

**Set up AIRK** shows one review with the version, the program folder and the shortcut choice. Nothing is installed before you approve it. An approval counts for the review on the page only. If the computer changed after it, AIRK shows a new review and does nothing.

| State | What the extension offers |
| --- | --- |
| No AIRK | **Install**, or **Not now**. **AIRK: Set Up or Repair AIRK** opens the review again. |
| A compatible AIRK | It is reused. A stopped service offers **Start**. |
| A damaged installation | **Review repair** |
| AIRK 1.9 | If AIRK 1.9 is installed, this extension cannot use or upgrade it. [Download the AIRK 1.10 standalone installer](https://airk.ioka.io/#downloads) for your computer and run it. Return to VS Code and choose **Check again**. Setup leaves the old indexes and settings in place and starts with empty storage. Add your folders again to rebuild the indexes and review agent access. |
| An earlier AIRK 1.10 | **Review upgrade**. An update of the extension alone never changes the service. |
| A newer AIRK, also a damaged one | **Update extension**. The extension never installs an older version over a newer one. |
| An interrupted setup | The review continues or starts again, as AIRK reports it. |
| A setup whose result is not known | **Check again**, which finds out what is installed. |
| A remote window, or a package without an installer | No setup. The view gives the reason, and Help still works. |

A portable copy runs separately. The extension uses the managed installation. If Setup refuses an older portable registration, follow [the recovery steps](service-installation.md#retired-portable-registrations).

AIRK sends no source text to a remote service. When a coding agent reads evidence from AIRK, the privacy rules of that agent and its provider apply.

### Native execution and workspace trust

`airk.runtime.nativeExecution: false` in the User settings stops every start of an AIRK program from the extension, including setup and the MCP entry. **AIRK: Turn On Native Execution** allows it again. Restricted Mode does the same for a folder that you do not trust. In both cases the views say what is off and how to turn it on.

### Sensitive files and saved evidence

Indexing saves text from your files. Choose what to leave out before you create an index, and look at hidden files. When AIRK finishes applying an exclusion, it removes that text from the active index. Your source files and any copies you made remain. To remove the whole index, remove the folder in Admin and then purge its stored index under **Folders → Removed folders**, or use `airk folder remove <folder>` followed by `airk index purge --in <removed-folder>`. Review each operation.

AIRK checks saved files, not editor buffers. The extension never edits an indexed file. A copied citation or brief is a part of a result and names its folder, revision and lines.

## Coding agents

In Management, open **Agent setup**, or run **AIRK: Open Agent Setup**. Select a client and its default search location. Review AIRK's entry in your personal client settings, then use **Test connection** to check it against AIRK. Choose **All clients** to review and save the entries of every client at once; the default search location then starts at the approved folder that contains your open workspace folder. The same page manages optional skills. An agent can search only the folders that you share with AI agents. AIRK starts no agent programs.

GitHub Copilot in VS Code can use AIRK without a configuration file. **AIRK: VS Code and Copilot MCP Server** turns the entry on or off for a workspace. See [agent setup](agent-integration.md).

When it starts, the extension sets `chat.agentHost.experimental.mcpToolRouting` to `false` in User settings if VS Code supports it and you haven’t set it yourself. This lets agents see tools directly for all MCP servers in chats you start afterwards, without a restart. An open chat keeps the placeholder that says the server is unavailable. Set the value to `true` to keep VS Code’s own behavior. The setting can sync to other computers and stays after you remove AIRK.

## Settings

| Setting | Effect |
| --- | --- |
| `airk.runtime.nativeExecution` | Allows the extension to run AIRK on this computer. |
| `airk.appearance` | `editor` follows the color theme. `light` and `dark` keep one appearance. A high contrast theme takes priority. AIRK in a browser keeps its own choice. |
| `airk.mcp.registrationEnabled` | Offers the MCP entry of AIRK to VS Code. |

The settings of earlier versions for the command line, the index folder and the installation folder have no effect.

## Updates

VS Code installs a newer extension beside the running one. The extension then checks the new files and moves the open views to it without a reload. An incomplete package leaves the running version in place. An extension of version 1.9 or earlier cannot take over 1.10 in this way. Reload the window once after that update.

<a id="removing-the-terminal-command-and-uninstalling"></a>
## Uninstalling

Removing the extension removes the storage that it owns in VS Code. The service, the folders, the indexes and the agent settings stay. Remove AIRK itself with its [uninstaller](service-installation.md).

## Earlier versions

The [guide before the HTTP service](../../history/reviews/vscode-extension-before-http-2026-11-07.md) and the [release notes](../../releases/) describe the extension of earlier versions.
