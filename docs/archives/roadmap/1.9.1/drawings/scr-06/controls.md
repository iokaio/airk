# Agents and Management control map

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../../../roadmap/README.md).

This is the drawing-stage control map. Each operation names the existing owner or the host wiring required to reach it. The build must still prove success and failure on a private service, read back the effect independently, retry after recovery without a reload, and break and restore the dispatch in the guard test.

## Management shell and projects

| Screen and control | Operation and result | Failure and recovery | Package part |
| --- | --- | --- | --- |
| Management • Overview, Projects, Indexes and sources, Jobs and logs, Service and recovery, Agents | Select the catalog destination. Browser navigation uses the Management route. VS Code sends `screen` and keeps the selected folder and project on return. Open Management starts on Overview. | Keep the shell and the current page visible. Show the actual readiness reason and the corresponding recovery action. | WP-06, WP-20, WP-21 |
| Management • Settings, Folder defaults, Record settings, Local scoring status | Expand the catalog group. Open the existing saved scope, records settings or scoring view. | The expand control works while the service is stopped. The target lists the read failure with a retry. | WP-05, WP-20, WP-21 |
| Management • Open Workbench | Existing Workbench command with the verified project or index scope. Use Projects when no project is selected. A focused index uses the reviewed window selection and its actual index ID. | If the index is outside the window, offer Open folder. Once the folder is open, show the preselected project for window-scope review, then open Workbench on the reviewed project. Preserve the previous scope until the review succeeds. | WP-06, WP-20, WP-21 |
| Management • Help | `open-guides` invokes `airk.management2.help` and opens Help in a separate VS Code editor. Browser follows the Help route. | The Management page and selection remain available if the Help read fails. | WP-20, WP-21 |
| Projects • project row, Choose folders for this window, Refresh | Read project membership through `catalog.page` and the window-scope read. Set the chosen project through the existing window-scope review and apply operation. Refresh uses the same catalog read. | Keep the prior project if the read or reviewed scope fails. Explain the reason and allow a fresh read. | WP-05, WP-06 |
| Projects • Add a folder, Open folder | Start the existing setup wizard or VS Code folder picker. Use the chosen folder and refresh project membership after setup succeeds. | Cancel preserves the current window selection. A failed setup reports its reason and recovery next to the action. | WP-05, WP-06 |
| Overview or stopped page • Start service, Check again, Try again | Existing verified lifecycle launch and controller `refresh`. Re-read the readiness facts. | Keep the stopped or unavailable reason near the action. When trust or native execution blocks startup, link to the existing remedy. | WP-20. Checklist depends on SCR-02. |
| Overview • Manage Workspace Trust, Enable Native Execution, Install AIRK Service, View progress, Agents | Reuse existing VS Code trust, native execution, setup, jobs and Agents actions from the readiness component. | Show the reason for the blocked row, preserving the other known facts. | WP-20, SCR-02 readiness |
| Focused index • Check again, View progress, Review resume, Indexes and sources | Existing status and progress reads. Open the selected job or enqueue the existing `indexes.pause` request with `paused: false` only after a resume review. | Show the actual failure. A stale window or index selection requires a fresh read. | WP-20, WP-18 formatter dependency |
| Activity • Open run, Review removal, Review changes and agent facts | Use the retained activity read and removal review. Invoke `airk.management2.impact` from Activity. | Launch nothing on a stale selection. Keep the run list and scope when returning. | WP-20, S-123. Shared Activity delivery needs its owner. |
| Saved observations • Export this page, observation rows, All or Selected, JSON or Markdown, Copy, Save | Toggle the export disclosure or selection. Send existing `copy` or `save` messages with selected IDs and format. Preserve complete observations and filter searched folders only from inventory reports. Copy writes to the clipboard. Save opens VS Code's save dialog. | Keep Selected disabled and explain which row to tick. Report a clipboard limit or save failure beside the action. A canceled save does not write. | WP-20, WP-21 |
| Shell • Dark, Sign out | Existing appearance toggle writes the host appearance preference. Browser Sign out requests logout and clears the session. | The theme control reflects the saved preference when the host returns it. A browser sign-out clears the local session. | Existing shell |

## Browser Agents

| Screen and control | Operation and result | Failure and recovery | Package part |
| --- | --- | --- | --- |
| Agents • Find installed agents, Service and recovery | Explicit local `workbench.client_inventory` request. Display found locations, not-found rows, typed skips and searched folders. Service and recovery follows the existing route. | Show pending and refusal by the button. Retry the same request after restoring service. Unknown catalog rows and skip reasons render generically. | WP-08, OWNER-01 browser companion case |
| Agents • Folders searched, Agents AIRK does not check | Show the live `searched` display and catalog capability reasons. Anchor takes the reader to the search folders. Neither action changes service state. | Older responses with no `searched` say the folders were unavailable. Reports exclude this field recursively without dropping unrelated fields. | WP-08 |
| Agents • Details, Copy result, Download result | Open the existing technical details disclosure for the public inventory record. Preserve all public fields through clipboard and download. | Say that the download includes local paths. Clipboard or download failure belongs with the control. | WP-08, WP-21 |
| Agents • Manual setup, Connect an agent, Copy command, Copy endpoint, Copy entry, Other connection options | Expand the existing manual help, read `agents.endpoint` and copy the endpoint, native manual snippet or real CLI command. For Codex use `airk agents connect --client codex` from the project folder. | If the endpoint read fails, open Service and recovery. If the catalog omits an agent for a capability, name that agent and the reason. | WP-08 |
| Codex details • Details, Back to Agents, Copy command | Read existing browser agent settings and navigate back with the inventory still in view. Copy the exact native review commands for settings, skills and hook status. | Use the read-only fallback when the host cannot read a setting. Clipboard failure leaves the command selectable. | WP-08 |
| Agent profiles • Manage agent profiles | Open the chosen project's Workbench with its scope retained. With no running browser helper, show the `airk workbench --web --project <id>` command and its Copy action. | No project yields the project empty state. A failed profile operation exposes its real error. | WP-08, WP-05 |

## VS Code Agents and agent settings

| Screen and control | Operation and result | Failure and recovery | Package part |
| --- | --- | --- | --- |
| Agents • Check installed agents and sign-in, Try again | `agent-clients` → verified owner one-shot `airk workbench clients --output json`. Retain result or failure from the same attempt and associate it with the check button. | While pending show progress next to that button. On a refusal show the reported reason and a retry next to it. Recheck without reloading once ready. | WP-08, OWNER-01 |
| Agents • Workspace folder, Open folder | Select a currently open folder for the connection write. Open folder invokes VS Code's folder chooser. | Disabled write actions say Open a folder first. A changed folder during review requires a new review. | WP-08, WP-20 |
| Agents • Connect, Review connection, Cancel | Row stages the review. Confirm sends `agent-connect` with the catalog client and selected folder to existing `airk agents connect`. Cancel closes the review and restores focus. | Show trust, service, pending and needs-check reasons by disabled actions. A refused edit shows the native reason and exact entry for manual edit. Unknown write outcome requires a new connection read before retry. | WP-08, WP-20, decisions 120 and 122 |
| Agents • Review repairs, Review disconnection, Repair connections, Disconnect agents | Inspect and confirm the existing workspace-wide matching operations `agent-repair` or `agent-disconnect`. Preserve each result entry. | Review identifies all affected folders. Show exact per-entry outcomes and next steps for partial, refused or unknown changes. Re-read afterward. | WP-08, WP-20 |
| Agents • Copy recovery path, Copy entry, Check connections again | Copy the current native `recovery.path` or the exact manual setup edit. Existing `refresh` reruns `agents.list`. | Show the native `recovery.message` after a successful change to an existing file. For refusal retain the original file and explain what to edit manually. Reports flag local paths. | WP-08, decisions 120 and 122 |
| Agents • Save this folder as the default scope | Existing reviewed `scope.default` write with this folder and its selected project or index. Repeat the original read after the default is verified. | If no project can be selected or a changed scope is refused, show the reason and link to Projects. | WP-08, WP-05 |
| Agents • Copy sign-in command, Other agents, Manual setup | Copy the catalog's typed terminal command or show the omission sentence for each row. Manual setup presents the native manual entry. | No sign-in command is offered for rows without one. Where applicable show the reason, including the Gemini CLI reason when AIRK found the program or its settings. | WP-08 |
| Agents • Make AIRK available to Copilot in this window, Manage Workspace Trust, Open Settings, Start service | Switch calls `manageVscodeMcp`; re-read whether `provideDefinitions` offers the definition for this install. Remediation actions open the existing trust or settings UI or launch the verified service. | Explain trust, registration disabled, stopped service and changed installation ID as distinct conditions. Keep CLI sign-in separate from VS Code Copilot Chat. | WP-08, WP-20 |
| Agent settings • Agent settings, Back to Agents, Check skills and permissions | Open the selected agent ID and retain the Agents view on return. Check sends `agent-skills` and `agent-level` through the verified owner route. | Show why a catalog capability is unavailable and how to re-read after readiness recovers. | WP-08, WP-20, choice 5 |
| Agent settings • Review install, Review update, Review remove, Review restore | Confirm `agent-skill-change` with that agent, skill and the reviewed revision. Read back through `airk agents skills list`. | Stale revision or owner refusal stays beside the review. Refresh and review the current state again. | WP-20 |
| Agent settings • Check recording hooks, Review repair, Review removal, Pause recording for this folder | Send `agent-hooks` for status or the reviewed change, or `agent-silence` for the selected folder. | Show the capability reason when hooks are unavailable. Re-read status after repair or removal. | WP-08, WP-20 |
| Agent settings • Saved permission level, Review permission, Review default permission, Review Full access risk | Stage the chosen permission. Confirm `agent-level-change` with the exact expected revision, then read it back with `agent-level`. Edit automatically keeps the existing automatic value. | Unavailable mode, stale revision or missing acknowledgement shows the specific reason. Read the policy again after resolving it. | WP-20, decision 116 |

## Exclusions and build evidence

- The browser omits connection and sign-in writes, inert global agent profile menus and placeholder write controls. The terminal instructions and VS Code own the supported writes. Decision 135 keeps installed Gemini CLI discoverable and preserves its saved settings. Its row explains Workbench availability without offering a launch, sign-in or permission control. No Gemini CLI row or menu option appears without an observed installation or saved settings.
- When available, the native manual setup snippets are rendered directly under their client selectors. The omission list explains each catalog row the selectors leave out.
- S-053, S-137 and S-138 are outside this package. Saved runs and their removal belong on Activity under S-123.
- Keep the source guard and hand-written expected agent menu tables independent from the production catalog. The browser and VS Code checks must exercise the real routes before acceptance. The current DOM fixtures only establish what today's renderers display. Read only is a per-turn Workbench mode. The saved policy operation accepts Ask before editing, Edit automatically and Full access.

## Findings by screen

| Finding IDs | Stage 1 frame or remaining dependency |
| --- | --- |
| OWNER-01, fable-VMG-03 | VS Code Checking, Check failed, Sign-in needed and No folder open |
| grok-known-02, OPUS-054, grok-049 | Browser Before a search, Some agents found and No agents found. The native inventory and laptop diagnosis are separate evidence. |
| fable-SHR-01, AGY-UI-02, OPUS-039, AGY-VS-07 | Browser discovery and manual setup, VS Code Connections and Codex settings. Catalog use needs the source guard and work in shared and terminal consumers. |
| fable-VSX-10, grok-011 | VS Code Connect review, Connected with a recovery copy and Default scope needed |
| ASTRA-038, SOL-024, fable-VSX-06, grok-041 | The five Copilot registration frames |
| fable-BMG-01, grok-004, AGY-BM-08, fable-BMG-10, OPUS-040 | Browser Agents and An agent’s details. Record and usage pages have separate screen owners. |
| AGY-BM-04, fable-BMG-03, SOL-004, ASTRA-012, COP-M05 | Agent profiles project chooser and helper readiness. Shared Workbench affordances need the SCR-02 and SCR-03 owners. |
| AGY-IN-05 | Landed native hook command. The installer invocation is SCR-10. |
| fable-VMG-02, COP-N01, grok-007 | Overview ready and Overview not ready |
| OPUS-028, grok-037, grok-021, grok-020 | Side menu and the separate Help editor target |
| fable-VMG-04 | Saved observations and Selected observations |
| grok-030, S-123 | Saved run activity and the existing Impact command |
| grok-046, grok-036 | Focused index progress, paused and failure states. Management timed out depicts recovery. Workbench loading timeout also needs the Workbench host path. |
| grok-027 | Codex settings |
| COP-M01, OPUS-053 | Index outside the window, Project picker and No projects |
| OPUS-032, COP-M14, grok-038 | Projects, Management side menu, Scope and Overview wording |
| AGY-UI-05 | Help. Browser Help deep links depend on the shared navigation owner. |

### Additional drawing evidence

The gallery shows the manual entries for Codex, Claude Code and GitHub Copilot, the generic MCP setup, the agent profiles project picker and helper state, the catalog-backed Workbench agent menu, the reviewed Harbor Notes scope and its Workbench action, the partial repair and disconnection results, and a skill restore review. The browser inventory provides searched folders. The current VS Code native admin transport has no callable passive inventory operation and the one-shot check does not return searched folders. Showing them in VS Code needs a separate route or response decision.
