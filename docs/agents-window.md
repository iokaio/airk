# Using AIRK in the VS Code Agents window

The VS Code Agents window is the separate window where VS Code runs agent sessions with GitHub Copilot, Claude or Codex. An ordinary local VS Code window is the documented AIRK 1.10 setup path. The setup and command names below record the AIRK 1.9 experiment. Plans for full support are in the [Agents window proposal](roadmap/vscode-agents-window.md).

## AIRK 1.9 experiment

- **The AIRK icon and sidebar do not appear.** The Agents window has no Activity Bar or extension sidebars.
- **Workbench and Management open as editor tabs.** Open them from the Command Palette: **AIRK: Open Workbench** and **AIRK: Open Management**. Both open in editor tabs, a kind of view the Agents window supports. We have not yet confirmed that every control works there.
- **AIRK is off until you turn it on.** VS Code turns off extensions that contribute a sidebar in the Agents window by default, and AIRK contributes one.
- **Agent access to AIRK is not confirmed.** An agent session may or may not see AIRK's MCP tools. That depends on the harness and on where it reads its MCP configuration. Ask the agent to list its tools if you need to know.

## Turn AIRK on

1. Install AIRK Service and the AIRK extension as usual. See [Install](../README.md#install). The extension must be in your **default** VS Code profile, because the Agents window loads only extensions from that profile.
2. Open your user settings (JSON) and add:

   ```json
   {
     "extensions.supportAgentsWindow": {
       "iokaio.airk": true
     }
   }
   ```

   This applies only to the Agents window. Ordinary editor windows are unaffected.
3. Reload the Agents window.

The Agents window also has a settings page for this, under **Customizations → Extensions**. It is experimental. If it is missing, add `"extensions.experimental.agentsWindowManagement": true` to your user settings and reload.

To turn AIRK off again, set `"iokaio.airk": false` or remove the entry, then reload.

## Using it

- **Search and review evidence.** Run **AIRK: Open Workbench** and search, inspect sources and choose evidence as you would in an editor window.
- **Manage indexes and the service.** Run **AIRK: Open Management**, or a focused command such as **AIRK: Manage Indexes and Sources**.
- **Search from a selection.** Select text in an editor tab and run **AIRK: Search selection in Workbench**.
- **Switching sessions.** In the Agents window, the workspace folders follow the active agent session. AIRK reconnects when they change. An open Workbench tab may still show the previous repository's context, so check the index it names, or close and reopen it after switching.

## AIRK 1.10

Use an ordinary VS Code window and **AIRK: Open Admin** to manage folders and the service. Use **AIRK: Map Change** to start from a selected symbol. Open browser Workbench with `airk open workbench`, or use `airk search` in a terminal.

## Sources

- [Agents window configuration](https://code.visualstudio.com/docs/agents/run/agents-window-configuration) (VS Code documentation)
- [Canvases](https://code.visualstudio.com/docs/agents/run/canvases) (VS Code documentation; AIRK does not provide a Canvas)
