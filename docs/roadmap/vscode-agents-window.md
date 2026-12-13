# AIRK in the VS Code Agents window

This proposal covers how the AIRK extension can work in the VS Code Agents window, the separate window in which VS Code runs agent sessions. It is proposed for after the 1.9 release. None of it is done for 1.9, and the owner must approve it before any work starts. The current user how-to is [Using AIRK in the VS Code Agents window](../agents-window.md).

**Summary.** AIRK can show its interface in the Agents window through the editor webview panels it already opens from commands. The Activity Bar icon and the AIRK sidebar cannot appear there. Because the extension contributes that sidebar, VS Code leaves it turned off in the Agents window unless the user enables it or the extension declares support. Nobody has yet run AIRK in the Agents window.

## What VS Code provides

Statements in this section come from the VS Code 1.150.0 source and the VS Code documentation dated 9 December 2026. They were checked on 13 December 2026.

| Extension surface | In the Agents window |
| --- | --- |
| Editor webview panel, opened with `vscode.window.createWebviewPanel()` | Available. The Agents workbench loads the webview, webview panel and custom editor contributions. |
| Activity Bar icon and view container (`viewsContainers`) | Not available. |
| Sidebar tree view or webview view (`views`, `viewsWelcome`) | Not available. VS Code lists them as missing features of the Agents window. |
| Canvas tied to an agent session | Available in preview, only in sessions that use the GitHub Copilot harness. Claude, Codex and Local harness sessions are not supported. |

Sources: [Agents workbench contributions](https://github.com/microsoft/vscode/blob/1.150.0/src/vs/sessions/sessions.common.main.ts) · [extension support rules](https://github.com/microsoft/vscode/blob/1.150.0/src/vs/workbench/services/extensions/common/extensionManifestPropertiesService.ts) · [Agents window configuration](https://code.visualstudio.com/docs/agents/run/agents-window-configuration) · [Canvases](https://code.visualstudio.com/docs/agents/run/canvases)

How VS Code decides whether an extension runs in the Agents window:

- If the manifest declares `capabilities.agentsWindow.supported`, that value decides.
- Otherwise an extension is enabled only if it contributes no debuggers, views, view containers or walkthroughs.
- The user setting `extensions.supportAgentsWindow` overrides either result for a named extension ID. It does not affect ordinary editor windows, and the Agents window must be reloaded after a change.
- Extensions must be installed in the default VS Code profile.
- **Customizations → Extensions** in the Agents window manages this when `extensions.experimental.agentsWindowManagement` is on.

VS Code also exposes `vscode.workspace.isAgentManaged`. In an agent-managed workspace the workspace folders follow the active agent session, so they can change when the user switches sessions.

## Where AIRK stands

Observed in the 1.9.0 source (`packages/vscode`):

- The extension ID is `iokaio.airk`. It contributes an Activity Bar container (`airk`) with one view, the AIRK Workbench launcher (`airk.workbenchLauncher`). By VS Code's default rule, the whole extension is therefore off in the Agents window.
- The Workbench and Management already open as editor webview panels: **AIRK: Open Workbench** (`airk.workbench2.open`, `src/workbench/panel.ts`) and **AIRK: Open Management** (`airk.management2.open`, `src/management/panel.ts`). Help and result panels do the same. So no new renderer is needed; the change suggested by the original research is already in place.
- The extension restarts its service connection when the workspace folders change (`onDidChangeWorkspaceFolders` in `src/serviceExtension.ts`). It does not read `isAgentManaged`.
- The extension registers AIRK's MCP servers with VS Code through an MCP server definition provider (`airk.collections`). Claude Code and Codex read the configuration that **Connect Coding Agent…** writes for them. Whether Agents window sessions use either source has not been tested.

## Proposed work

1. **Test before declaring anything.** Enable `iokaio.airk` with `extensions.supportAgentsWindow` on a test machine and record:
   - whether **AIRK: Open Workbench** and **AIRK: Open Management** open and render;
   - whether their webview messages reach the service;
   - whether search, Send and record export work;
   - what happens to the open panels when the user switches agent sessions.
2. **Follow the session's workspace.** Where `isAgentManaged` is true, refresh the Workbench's index and repository context when the session's folders change, or show clearly which repository the panel is pinned to. Test it with two sessions on different repositories.
3. **Check the agents' access to AIRK.** For Copilot, Claude and Codex sessions in the Agents window, check whether the agent sees AIRK's MCP tools, and from which configuration. Document the result in the user how-to.
4. **Declare support once it works.** Add the following to `packages/vscode/package.json` only after steps 1 to 3 pass:

   ```json
   {
     "capabilities": {
       "agentsWindow": {
         "supported": true
       }
     }
   }
   ```

   This declaration turns the extension on in the Agents window. It does not create a sidebar there. The Activity Bar launcher stays limited to editor windows, and the Command Palette becomes the way in.
5. **Consider a Canvas later.** A Canvas could suit a view tied to one conversation, such as an evidence review that both the user and Copilot update. Canvases use a separate Copilot extension mechanism and currently work only with the Copilot harness. AIRK Workbench also works with Claude Code and Codex, so the editor webview should remain the main route.

## Open questions for the owner

- Should Agents window support be in the next release, or wait until the VS Code feature leaves preview?
- When the workspace changes under an open Workbench panel, should the panel follow the active session, or stay on its repository and say so?
