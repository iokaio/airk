# AIRK: Local Search for Coding Agents

AIRK indexes the folders that you approve and finds cited evidence in your code and documents. Indexing and search run on this computer. They need no cloud service and no API key.

## Set up AIRK

This package contains the AIRK service, the `airk` command line and their installer for your platform. Setup needs no download and no second package.

1. In a local VS Code window, open **AIRK** in the Activity Bar and select **Set up AIRK**.
2. Read the review. It shows the version, the program folder and the shortcut choice. Nothing is installed before you approve it.
3. Select **Install**. AIRK installs the service and connects to it.
4. Select **Add folder** and approve the first folder.

- **AIRK is already installed.** The extension reuses a compatible installation, whichever package installed it. A stopped service offers **Start**. A damaged installation offers **Review repair**.
- **The installed version is older.** The extension offers **Review upgrade**. Updating the extension alone never changes the installed service.
- **The installed version is newer.** The extension keeps it and offers **Update extension**. It never installs an older version over a newer one.
- **You are not ready.** Select **Not now**. The command **AIRK: Set Up or Repair AIRK** opens the same review later.
- **A remote window.** Setup works on this computer only. Open a local VS Code window to set up AIRK here.

AIRK also comes as a standalone installer and as a portable ZIP for use without VS Code. Get them from the [AIRK downloads page](https://airk.ioka.io/index.html) or [GitHub Releases](https://github.com/iokaio/airk/releases). A portable copy stays separate, and the extension does not connect to it.

Removing the extension leaves the service, your folders, your indexes and your agent settings in place. Use the uninstaller of AIRK to remove the service.

## Install the VS Code extension from a VSIX

AIRK 1.9.206 is the final-round private Trim build for AIRK 1.10.0. Use the VSIX that matches your VS Code platform. In VS Code, open **Extensions**, then **…** and **Install from VSIX…**, and choose the file.

If a managed AIRK 1.9 installation is present, the setup review explains the replacement. Add your source folders again to build fresh indexes. If Setup refuses an old portable registration, it identifies the metadata that needs review and leaves the extracted copy in place.

## Search with the Workbench

The Workbench opens in the Secondary Side Bar. You can move it, and AIRK opens it where you put it. It has three tabs:

- **Overview** shows the structure of the selected folders and good places to start.
- **Find** shows cited passages for a few words that stand together, a name or an ID. Filter them by category, language and file type.
- **Map change** shows what a change to a symbol could reach.

**Where to search** selects a group, folders or parts of a folder. Select a result to read the passage, and open the original beside the list. Results show when their files have changed since the index was built.

**Search expressions (Preview).** In Find, choose **Expression** from **Input**, or use **Query builder** to assemble the expression. The syntax may change. Open Help and look for **Use search expressions (Preview)**.

To start from code, select a symbol and choose **Map Change** from the context menu, or press `Ctrl+K Alt+M` (`Cmd+K Alt+M` on macOS). AIRK reads saved files. The Workbench says so when the file has unsaved changes.

## Manage folders, groups and the service

The AIRK view in the Activity Bar lists your folders and groups. **AIRK: Open Admin** opens the full page in an editor tab, with the same steps and reviews as Admin in the browser:

- Add a folder, choose what to leave out and watch it for changes.
- Combine folders into a group.
- Choose which folders AI agents may search.
- Check the service, index status, storage and diagnostics.
- Review calls and failures by agent program, tool and indexed folder in **Usage**. Choose 7 or 30 UTC days and copy the selected view as CSV.

**AIRK: Open Admin in Browser** opens the same Admin in your default browser.

## Connect a coding agent

Open **Agent setup** in Management with **AIRK: Open Agent Setup**. Review and test AIRK's MCP entry for Claude Code, Codex, GitHub Copilot, Grok or Google Antigravity. The page also manages optional skills. An agent can search only the folders that you share with AI agents. AIRK starts no agent programs.

GitHub Copilot in VS Code can use AIRK without a configuration file. **AIRK: VS Code and Copilot MCP Server** turns this on or off for a workspace. The setting `airk.mcp.registrationEnabled` removes the entry everywhere.

## Appearance

AIRK follows the color theme of the editor. The setting `airk.appearance` or the appearance menu of a view can keep AIRK light or dark. AIRK in a browser keeps its own choice. A high contrast theme takes priority.

## Code and documents

AIRK reads source code, Markdown, text, PDF, DOCX, XLSX and PPTX. Citations keep the place in the original, such as lines, pages, slides and worksheet cells. Unsaved edits are not indexed. Code references are candidates and do not prove an impact.

## Privacy

AIRK sends no source text to a remote service. When a coding agent reads evidence from AIRK, the privacy rules of that agent and its provider apply.

AIRK stands for **Artifact Indexing and Retrieval Kernel**. It is licensed under Apache-2.0.

[Website](https://airk.ioka.io/) · [Source](https://github.com/iokaio/airk) · [Feedback](https://github.com/iokaio/airk-feedback/issues/new)
