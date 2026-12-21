# Product design for AIRK 1.10.0

[Plan and decisions](../drastically-simplify.md) · [Design gallery](README.md) · [Installer sequence](implementation-plan.md#internal-installer-sequence)

## Three ways into Workbench

Use the same three verbs on first run, in Help, the README, Marketplace copy and the skills. **Understand** is the purpose of the **Overview** tab. **Find** locates evidence. **Map change** follows supported relationships. Keep the three tabs together immediately below **Where** in the [browser](browser-overview.png) and the [VS Code panel](workbench-overview.png), including at [narrow widths](narrow.png).

| Entry point | Initial view |
| --- | --- |
| Open a newly indexed folder or group | **Overview** with the stack, start points, tests, gaps and **Copy briefing**. Show available facts while indexing continues. |
| Submit a search or open a pending query | **Find** with the supplied locations, query and filters. |
| Invoke Map change from selected code | **Map change** with the authorized file, symbol and revision. If the buffer is unsaved, explain what the saved index covers. |
| Return from an evidence preview or Help | Restore the previous tab and controls, then recheck access and revisions. |

Keep **Refresh** beside these controls. Show [index freshness separately from source verification](search-and-locations.md#index-freshness-and-source-verification). Switching tabs within the same investigation preserves **Where**. Keep Find and Map filters visible when active. Overview describes the selected locations regardless of result filters.

## How people reach the same evidence

- **Service.** One local service owns indexing, publication, profiles, search, source checks and read-only MCP. Its matched CLI and the editor can start it on demand. New installations default to watching and sign-in startup off. Preserve existing choices. An idle service may exit when no client, job, watcher or persistent endpoint needs it. [HTTP MCP clients connect directly](../architecture/process-model.md), so offer **Keep running for agents** and explain how to start a stopped service. An HTTP request alone cannot wake an exited process.
- **Admin.** Select **Add folder** or start a search against an unapproved folder. Show the exact root, exclusions, private storage, estimated cost when known and watching choice together. One explicit approval starts indexing. Opening a workspace grants nothing. Keep the query pending, show usable published matches with incomplete coverage, and offer repair beside the affected folder. Standalone users can reach Admin, Workbench and Help in the [service web UI](#the-local-service-web-ui).
- **VS Code.** The AIRK Activity Bar icon opens a compact folder list with **Open Admin** and **Open Workbench**. Open the full Admin in an editor tab. A folder's **Open Workbench** action passes that approved selection to the [Secondary Side Bar](https://code.visualstudio.com/updates/v1_106#_view-containers-in-secondary-side-bar). Respect a view the user has moved. Selection menu, keyboard shortcut and Command Palette can open **Map change** directly. A result opens beside the list without losing the query.
- **CLI.** Keep the optional `rk` shortcut. [Five everyday commands](cli.md#five-everyday-commands) cover overview, search, change mapping, reading and verification. Use [structured output and batches](cli.md#script-and-agent-interface) for automation.
- **Agents.** A coding agent can use [direct CLI reads or typed MCP tools](cli.md#one-investigation-two-agent-entry-points). Skills teach efficient use. AIRK never chooses, signs in to or launches an agent.

## The local service web UI

**Workbench, Admin and Help are three pages of one web UI served by `airksvc`.** The standalone installer and zero-install ZIP each provide all three without VS Code or an AI agent. The CLI opens this service in the user's default browser. It does not start a separate Workbench host. The VSIX provides the same reads in the editor.

| Page | What the user can do |
| --- | --- |
| [Workbench](browser-workbench.png) | Choose an approved folder or group, open its project overview, Find or Map change, sort, filter, continue, inspect a source and select citations to preview or copy. |
| [Admin](browser-admin.png) | Approve and group folders, configure indexing, exclusions, watching and storage, manage the local service, diagnose failures, connect an agent and rebuild indexes. **Open Workbench** carries the selected scope across. |
| [Help](browser-help.png) | Search the bundled manual, read guides and command references, copy examples and return to the current investigation. |

**Agent availability in Admin.** In both hosts open **Folders → Available to AI agents**. The [folder list](admin.png) shows the switch. [Manage exceptions](browser-access.png) previews the shared effect of enabling a folder or excluding subfolders. State that any local process reaching the agent endpoints can read the available material. In **Agent setup**, show **Default search location** beside the client, explain that it is a starting point and link back to the shared settings. [Help](mcp-and-skills.md#shared-mcp-availability) explains direct CLI and filesystem access separately.

**Skills in Agent setup.** Let the client selector serve both connection setup and [the skill catalog](browser-skills.png). A working MCP connection is optional for installing or reading guides. **Install all 11** opens one [review](agents-install.png) with the destination, impact on other clients and exact proposed changes. **Choose skills** offers recommended or individual selections. **Use once** opens [Help](browser-help-skills.png). Make these actions keyboard accessible in both hosts. [Installation results](agents-installed.png) distinguish files, client discovery and a successful read.

**Landing and navigation.** With no approved folders, `rk open` lands on Admin's **Add your first folder** screen. With an approved folder it lands on Workbench, even while a first index is building. Respect an explicit destination. If Workbench needs a folder, offer **Add folder** and retain the pending query. Ask the user to choose if more than one scope fits. Never combine folders implicitly. Keep Help available throughout setup.

**Browser Workbench.** Put Where and the three tabs above the content. Find and Map change share a query box and a two-column view. Results on the left retain the match reason, file, locator and inclusion in the citation preview. Selecting a row changes the read-only preview on the right without changing which citations are checked. Show the revision and exact line, heading, slide or cell. In the Payments example, follow **Compare with Payouts!D18** from the writer to the workbook and the reference back to line 84. Keep the potential importer impact and unrun checks visible. Opening an original requires an explicit user action. When unavailable, offer **Copy location** and explain why.

**Appearance.** Open the sun menu in the upper right. In the [browser](browser-appearance.png), default to **Follow system**. In [VS Code](appearance.png), default to **Follow editor**. Both menus also offer **Light** and **Dark** and show a check beside the current choice. Apply the change immediately to AIRK views in that host. Remember the choice separately for the browser profile and VS Code user. Keep the editor, operating system and terminal settings untouched. Honor high contrast first and restore the saved choice when it ends. Give the icon an accessible name, keyboard access and a visible focus indicator.

On a narrow screen, show results and preview in succession with **Back to results**. Preserve the query, page, scroll position, filters and selection while visiting Help or inspecting evidence. Revalidate access and revisions on return. Clear revoked evidence and mark a changed publication before loading another page. Preserve keyboard navigation, theme choice and clear loading, partial, empty and error states.

**Shared implementation.** Reuse the query controls, evidence cards, document preview, citation selection and Help content across browser and VS Code. In the editor, use the active file for code and the Secondary Side Bar for results. The service owns ranking, continuation and source checks for both. Keep existing local browser access controls and a single verified service instance. No agent launch, chat, sign-in relay, conversation recording or separate scoring path returns with the browser.

### Opening the browser from the CLI

| Invocation | Expected result |
| --- | --- |
| `airk open` or `rk open` | Open the appropriate landing page. |
| `rk open admin` | Manage indexed folders. |
| `rk open diagnostics` | Open Diagnostics within Admin. |
| `rk open workbench` | Open the service's Workbench directly. |
| `rk open workbench --in group:Payments` | Resolve the approved Payments group and show it as the search scope. |
| `rk open workbench --in group:Payments --search "settlement date"` | Start a Find request against that scope. Without `--in`, use the same scope resolution as the CLI. If unresolved, keep the query ready for review. |
| `rk open help` or `rk help --web` | Open the local Help home. `rk help search --web` opens the Search command reference. |
| `rk open --url` | Print the local service address without launching a browser. Also support a named page, for example `rk open workbench --url`. |

Reuse a running service or start it on demand. Honor a saved Stop with exit 3 and show `rk service start`. If the default browser cannot open, show the usable local address and the failure separately. Keep credentials, file contents, private paths, queries and grants out of printed URLs and browser history. Transfer a scoped search through the authorized local session. Allow [location selectors](cli.md#search-and-save-locations-from-the-cli) and search filters with `open workbench --search`. Reject `--url` combined with any scope, query or filter and explain how to open the scoped page directly. Launch success establishes neither search readiness nor permission to read a folder.

### Offline Help

`airk` alone prints the short command list. `airk help` opens a terminal guide with a first-use path, topic index and examples. Bundle the manual with the CLI and service so terminal Help still works when the service is stopped and the machine has no network. Browser Help needs the local service but no Internet connection or project index.

```text
$ rk help
AIRK Help    1.10.0    Offline

Start here
  rk open                        Open Workbench, Admin and Help
  rk folder add . --name Demo    Review a folder for indexing
  rk overview                    Inspect the current project
  rk map settlement_date         Trace a change

Topics
  getting-started  indexing       searching    architecture
  requirements     agents         skills       scripting
  mcp              troubleshooting
  installation     upgrades

Try    rk help folder add
       rk help "exclude markdown files"
       rk help --all
```

- **Commands.** `rk help search` and `rk help folder add` show syntax, defaults, side effects, common errors and worked examples. `rk help --all` lists every public command. `rk help search --json` exposes machine-readable options and output schemas.
- **Guides.** `rk help installation` covers [all three formats](installation-and-migration.md#required-packages) and [an existing VSIX](installation-and-migration.md#if-you-already-installed-the-vsix). `rk help upgrades` explains [version changes and rollback](installation-and-migration.md#upgrade-to-a-new-version) for each. `rk help searching` explains matching and filtering. `rk help agents codex` and `rk help agents claude` explain client-specific connection steps. `rk help skills` covers discovery, use without installation, shared folders, installation, update and removal. A name shared by a topic and a command shows the guide with a link to the command, available directly with `<command> --help`.
- **Search.** Resolve exact command paths and topics first. Search other text deterministically against titles, keywords, aliases and examples in the manual. For `rk help "exclude markdown files"`, lead with hiding Markdown for one query and distinguish a permanent folder exclusion. Show matching sections and the Help command to open each. Suggest nearby topics on a miss. Never query indexed source, execute examples or change settings.
- **One content owner.** Maintain versioned guides once. Generate syntax and tool details from the native catalogs. Terminal Help, browser Help, VS Code and `airk_help` use the same topic IDs, examples and capability limits. Keep the MCP response bounded and read-only. The web UI adds search results, linked articles and copy controls.

## Mock inventory for design review

[Open the design gallery](README.md) for all 79 studies, including two pilot concepts, each available as an SVG and a PNG. The service web UI, VS Code and console follow the Payments investigation. The examples use illustrative paths, revisions and service states. Several views are alternate states or overlays within one screen.

**Choose locations** · [Browser](browser-locations.png) · [VS Code](locations.png) · [Browser groups](browser-groups.png) · [VS Code groups](admin-groups.png) · [Payouts results](browser-payouts.png) · [PowerShell](console-locations.png)

![Include the API repository and Payments folder, exclude Drafts and save Payouts](browser-locations.png)

**Appearance menus** · [Browser](browser-appearance.png) · [VS Code](appearance.png)

**Service web UI** · [Workbench](browser-workbench.png) · [Dark](browser-workbench-dark.png) · [Worksheet](browser-sheet.png) · [Filtered search](browser-find.png) · [First-run Admin](browser-admin.png)

![Browser Workbench serves the Payments change map beside a read-only preview of csv.rs](browser-workbench.png)

**Browser Help** · [Light](browser-help.png) · [Dark](browser-help-dark.png) · [Search results](browser-help-search.png) · [Article](browser-help-topic.png)

![Browser Help shows the installed manual, search, getting started guides and common questions](browser-help.png)

**VS Code Admin** · [Light](admin.png) · [Dark](admin-dark.png)

![Indexed folders in the AIRK Admin editor tab beside the Activity Bar folder list](admin.png)

**VS Code Workbench** · [Dark](workbench.png) · [Light](workbench-light.png) · [Narrow dark](narrow.png) · [Narrow light](narrow-light.png)

![The CSV writer beside the four citations in the Secondary Side Bar](workbench.png)

| # | View | What the mock must communicate |
| --- | --- | --- |
| 1 | [Install and repair](install.png) | Show the native pair found, versions, proposed location and action. Show the [shortcut selector](shortcut.png) and [replacement steps](installation-and-migration.md#upgrade-a-19-installation). Show offline setup from the VSIX alone, reuse of an existing installation, a stopped service, an incompatible version and interrupted installation. Link existing-VSIX and upgrade instructions before setup starts. |
| 2 | [Folders and full Admin](admin.png) | Show the compact Activity Bar folder list beside the large Admin tab. Include an empty start, several roots, status, refresh, watching, exclusions, storage, removal and **Open Workbench**. |
| 3 | [Approve a folder](approve.png) | Show exact path, exclusions, storage estimate, watching and pending query. Include ambiguous roots, an excluded folder, cancellation and early text availability. |
| 4 | [Service and diagnostics](diagnostics.png) | Show start, stop, sign-in, MCP availability, indexed revision, failed or partial work, actionable repair and fresh rebuild progress. |
| 5 | [Agent integration and Help](agents.png) | Show the short note, client selector, default search location, shared availability link, catalog, manual and agent-assisted examples, connection test, conflicts and removal. |
| 6 | [Project overview](overview.png) | Show a compact stack summary and expandable components, neighbors, tests and guidance. Open an inferred relationship to expose its sources and freshness. |
| 7 | [Workbench results](workbench.png) | Show the active editor beside the Secondary Side Bar, Where, freshness, **Overview**, **Find** and **Map change**, four distinct results, page size and **More**. Include loading, no matches, partial coverage and expired continuation. |
| 8 | [Sort and filter](filter.png) | Show the dropdown and filter popover, an excluded Markdown type, category groups, active chips, hidden evidence warning and clear action. |
| 9 | [Evidence inspection](evidence.png) | Show a code line, a worksheet row with a highlighted cell, DOCX heading and slide variants. Include source versus candidate, stale evidence, unavailable original and test not run. |
| 10 | [Citation preview](citations.png) | Show the exact Markdown, chosen subset, revisions, outstanding gaps and copy confirmation. Leave sending to the user. |
| 11 | [Browser Workbench](browser-workbench.png) | Lead with Overview. In Find and Map change, show a read-only code or worksheet preview. Show the active scope, filter, selected citations, paging and unresolved compatibility. |
| 12 | [Browser Help](browser-help.png) | Search the local manual, distinguish search filters from indexing exclusions, copy a CLI example, [migrate a script](browser-migration.png) and return to Workbench. |
| 13 | [Browser Admin](browser-admin.png) | On first use, offer folder approval with Workbench, Admin and Help in the same service navigation. |
| 14 | [Locations and groups](README.md#locations-and-groups) | Distinguish a repository from its subtree. Include an ordinary folder, exclude Drafts, save the group and compare search results with the CLI. |
| 15 | [Appearance](README.md#appearance) | Show the host default and both explicit themes. Fit four compact rows in the narrow Secondary Side Bar. |
| 16 | [Freshness](browser-changes.png) | Distinguish new files, verified citations, [unknown freshness](unknown.png) and [refresh in progress](refreshing.png). |
| 17 | [Agent availability](agents-startup.png) | Choose startup and idle behavior independently. Show [an unavailable default](agents-blocked.png) without widening it. Compare [shared folder settings](browser-access.png) with their [CLI equivalents](console-access.png). |
| 18 | [Briefing](console-brief.png) | Identify locations, citations, limits and a suggested next read in the terminal. |
| 19 | [Skill collection](browser-skills.png) | Show [dark mode](browser-skills-dark.png), recommended and optional skills, [guide without installation](browser-help-skills.png), [one review](agents-install.png), [a conflict](agents-conflict.png), [results](agents-installed.png) and [PowerShell](console-skills.png). |
| 20 | [Agent usage](README.md#agent-usage) | Compare [agent totals](usage-dark.png) with calls per folder over 7 or 30 UTC days. Check [one folder](usage-folder.png), [narrow tool details](usage-narrow-dark.png), [setup](usage-empty.png), [no calls](usage-unused-dark.png), [incomplete counts](usage-partial.png) and [retry](usage-error-dark.png). |

The [PowerShell transcript](console.svg) shows the same investigation from one command and how to continue. Default to Follow system or editor. Check [high contrast](https://code.visualstudio.com/api/extension-guides/webview#theming-webview-content), keyboard focus, zoom and narrow widths in the actual clients.

![PowerShell returns the writer, worksheet cell, check, possible consumer and continuation](console.png)
