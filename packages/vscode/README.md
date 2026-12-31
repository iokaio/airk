# AIRK: Local Search for Coding Agents

AIRK 1.10.6 indexes folders you approve and finds cited passages in code and documents. Indexing and search run on your computer, without a cloud service or API key.

## Set up AIRK

1. In a local VS Code window, open **Extensions**, search for “AIRK: Local Search for Coding Agents” by Ioka (`iokaio.airk`) and choose **Install** from the Marketplace. Use VS Code 1.140 or later and a workspace you trust.
2. Open **AIRK Nav** in the Activity Bar and choose **Set up AIRK**. This package includes the service, command line and installer for your platform. A new installation needs no download and no second package. If you have AIRK 1.9, see **Upgrade from AIRK 1.9** below.
3. Choose **Review setup** if it is offered. Check the version and installation folder, then open **View setup details** to see the storage folders. Nothing is installed before you approve it.
4. Select **Choose shortcut** and keep `rk` or select **No shortcut**, then choose **Install**. When the service is ready, choose **Add folder** and approve your first folder.

Already have AIRK? The extension reuses a compatible installation. A stopped service offers **Start service** and a damaged installation offers **Review repair**. An earlier 1.10 installation can offer **Review upgrade**. Updating the extension alone leaves the installed service in place. A newer service offers **Update extension**. Setup never installs an older version over a newer one.

If Setup finds a damaged settings database, use the [standalone installer](https://airk.ioka.io/#downloads) for your installed version or a newer one. The VS Code extension can’t approve starting with new settings. Review the folders the installer will keep, then approve the change if you want to proceed. Add your folders again in AIRK Management and choose **Check again** in VS Code.

Choose **Not now** to leave Setup. **AIRK: Set Up or Repair AIRK** opens the review later. Set up the service in a local window. A remote window cannot run this setup for the local computer.

To use AIRK without VS Code, choose a standalone installer or portable ZIP from the [AIRK downloads page](https://airk.ioka.io/index.html) or [GitHub Releases](https://github.com/iokaio/airk/releases). A portable copy keeps its own storage in the extracted folder. The extension connects to the managed service. [Use the portable ZIP](https://github.com/iokaio/airk/blob/main/installers/guide/installation.md#use-the-portable-zip)

## Install the VS Code extension from a VSIX

For an offline installation, get the 1.10.6 VSIX for your platform. In VS Code, open **Extensions**, then **…** and **Install from VSIX…**, and choose the file. Continue with **Set up AIRK**.

## Upgrade from an earlier AIRK 1.10 release

If you use folder exclusions, leave the excluded folders in place while you update AIRK. After updating, run Refresh now and wait for it to finish before moving or renaming an excluded folder. If you already moved or renamed it, exclude its new path too. Until the first refresh, AIRK may index files at the new path and return them to agents.

## Upgrade from AIRK 1.9

If AIRK 1.9 is installed, this extension cannot use or upgrade it. [Download the AIRK 1.10 standalone installer](https://airk.ioka.io/#downloads) for your computer and run it. Return to VS Code and choose **Check again**. Setup leaves the old indexes and settings in place and starts with empty storage. Add your folders again to rebuild the indexes and review agent access. Reconnect your clients. Check the [1.10.0 upgrade notes](https://github.com/iokaio/airk/blob/main/docs/releases/release-1.10.0.md#install-or-upgrade) if Setup reports a retired portable registration.

## Screenshots

![AIRK Workbench in VS Code showing cited search results and a Python passage](https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/release-1.10/airk-workbench-vscode.png)

![AIRK Workbench in the browser showing ranked results and a cited Python passage](https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/release-1.10/airk-workbench-web.png)

![AIRK Admin in the browser showing three indexed folders of a fictional payout project](https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/release-1.10/airk-admin-web.png)

## Search with the Workbench

Select an indexed folder in **AIRK Nav** to open Workbench on the **AIRK** tab in the Secondary Side Bar. Use **Where to search** to choose folders, parts of a folder or a saved group.

- **Overview** shows what the selected folders contain and where to start reading.
- **Find** searches for words, names or IDs. Filter by category, language or file type and open a match at its cited passage.
- **Map change** shows a symbol’s edit sites, possible consumers and related tests or requirements where it finds evidence. Select a symbol in a saved file and choose **Map Change** to start from the editor.

Results carry the indexed revision and citations back to the source. Open **Details** for coverage and freshness. In Find, **Expression** and **Query builder** are a Preview. Plain search is the default.

## Manage folders and connect agents

**AIRK: Open Admin** opens folders, groups, service controls and diagnostics in an editor tab. Add folders, choose exclusions, watch for saved changes and decide what AI agents may search. **AIRK: Open Admin in Browser** opens Admin in your browser.

**Usage** shows agent tool calls and failures by agent program, tool and indexed folder over the last 7 or 30 UTC days. You can copy the current view as CSV.

**Agent setup** lets you review and test the MCP entry for Claude Code, Codex, GitHub Copilot, Grok or Google Antigravity, for one client or for all of them at once, and manage optional skills. Open it with **AIRK: Open Agent Setup**. Start agents in their own clients. When an agent reads evidence, its provider’s privacy rules apply.

GitHub Copilot can use the extension’s MCP server in VS Code. Use **AIRK: VS Code and Copilot MCP Server** to change workspace registration. Set `airk.mcp.registrationEnabled` to false to disable registration.

When it starts, the extension sets `chat.agentHost.experimental.mcpToolRouting` to `false` in User settings if VS Code supports it and you haven’t set it yourself. This lets agents see tools directly for all MCP servers in chats you start afterwards, without a restart. An open chat keeps the placeholder that says the server is unavailable. Set the value to `true` to keep VS Code’s own behavior. The setting can sync to other computers and stays after you remove AIRK.

## Files and appearance

AIRK indexes saved code, configuration, Markdown, text, DOCX, XLSX and PPTX. Citations identify places such as lines, sections, worksheet cells and slides. Unsaved edits are not indexed.

AIRK follows the editor theme. Use `airk.appearance` or the appearance menu to choose light or dark. A high contrast theme takes priority. The browser keeps its own appearance choice.

## Help and feedback

Open AIRK Help and choose **Report a problem** or **Join the community**. [File an issue](https://github.com/iokaio/airk-feedback/issues/new) or [join the Ioka Discord](https://discord.gg/hZXq6HgdYx). Check any copied diagnostics before sharing them.

Removing the extension leaves the service, indexes and settings in place. To remove the service, use AIRK’s uninstaller. AIRK is licensed under Apache-2.0.

[Website](https://airk.ioka.io/) · [Source](https://github.com/iokaio/airk)
