# AIRK 1.10.0 design gallery

[Return to the plan](../drastically-simplify.md) · [Locations and groups](#locations-and-groups) · [Appearance](#appearance) · [Browser Workbench](#browser-workbench) · [Help](#browser-help) · [Browser Admin](#browser-admin) · [Usage](#agent-usage) · [VS Code Admin](#folders-and-admin) · [Agent skills](#agent-integration-and-help) · [Project overview](#project-overview) · [VS Code Workbench](#workbench-results) · [PowerShell](#console)

These 79 static studies cover the [local service web UI](../drastically-simplify.md#the-local-service-web-ui), VS Code and the console. Start with **Overview**, then use **Find** and **Map change**. In the Payments example, **Payments** is the group and **Exporter**, **Specs** and **Importer** are its three indexed folders. The writer uses the submission date, the workbook defines settlement as the bank posting date and the importer may still depend on the old format. The [fixture walkthrough](../drastically-simplify.md#the-payments-investigation) explains the evidence.

Each row opens an editable SVG or its 2160 × 1440 PNG. Paths, revision labels, versions, service and connection status, and the additional slide example are illustrative. The states show separate moments in the proposed product. Two [pilot concepts](#pilot-concepts) are outside release scope. See the [screen inventory](product-design.md#mock-inventory-for-design-review) for what to check.

## Open an unfamiliar project

Start with [the browser Overview](browser-overview.png) or [the VS Code panel](workbench-overview.png). Look for the likely starting file, the conflicting workbook definition and the missing end-to-end check. The [terminal briefing](console-brief.png) presents the same evidence for an agent.

![Overview explains the Payments export and an inferred relationship](browser-overview.png)

## Locations and groups

In the [Work example](../drastically-simplify.md#search-selected-repositories-and-subfolders), select the API repository and the Payments folder. Leave the nested demo unchecked and exclude Drafts. Save this selection as **Payouts**, then search for PAY-1047. Compare the source line and workbook cell across Workbench and PowerShell.

![Choose locations and save the Payouts group in the browser](browser-locations.png)

| State | Vector | Raster |
| --- | --- | --- |
| Browser · Choose locations and save a group | [SVG](browser-locations.svg) | [PNG](browser-locations.png) |
| VS Code · Choose repositories and subfolders | [SVG](locations.svg) | [PNG](locations.png) |
| Browser Admin · Manage Payouts | [SVG](browser-groups.svg) | [PNG](browser-groups.png) |
| VS Code Admin · Manage Payouts | [SVG](admin-groups.svg) | [PNG](admin-groups.png) |
| Browser · Search Payouts with Markdown excluded | [SVG](browser-payouts.svg) | [PNG](browser-payouts.png) |
| PowerShell · Inspect and search the same group | [SVG](console-locations.svg) | [PNG](console-locations.png) |

## Appearance

Open the sun menu in the upper right. The browser defaults to **Follow system** and VS Code defaults to **Follow editor**. Each menu also offers **Light** and **Dark**. Compare both [narrow panel designs](#workbench-results) at the same width.

| State | Vector | Raster |
| --- | --- | --- |
| Browser · Appearance menu | [SVG](browser-appearance.svg) | [PNG](browser-appearance.png) |
| VS Code · Appearance menu | [SVG](appearance.svg) | [PNG](appearance.png) |

## Browser Workbench

The local service serves this page with or without VS Code. Map the writer, follow its workbook reference and return to the same result list. Find can narrow results to spreadsheets. The second workbook in the filtered example is illustrative.

![Browser Workbench — Map change and inspect the writer](browser-workbench.png)

| State | Vector | Raster |
| --- | --- | --- |
| Overview · Start here | [SVG](browser-overview.svg) | [PNG](browser-overview.png) |
| Changes detected with four verified sources | [SVG](browser-changes.svg) | [PNG](browser-changes.png) |
| Map change and inspect the writer | [SVG](browser-workbench.svg) | [PNG](browser-workbench.png) |
| Dark appearance | [SVG](browser-workbench-dark.svg) | [PNG](browser-workbench-dark.png) |
| Compare with Payouts!D18 | [SVG](browser-sheet.svg) | [PNG](browser-sheet.png) |
| Find with an Excel filter | [SVG](browser-find.svg) | [PNG](browser-find.png) |

## Browser Help

Search the bundled guide independently of any project index. Follow “exclude markdown files” to the article and compare the Workbench steps with the equivalent terminal command.

![Browser Help — Help home](browser-help.png)

| State | Vector | Raster |
| --- | --- | --- |
| Help home | [SVG](browser-help.svg) | [PNG](browser-help.png) |
| Dark appearance | [SVG](browser-help-dark.svg) | [PNG](browser-help-dark.png) |
| Search the manual | [SVG](browser-help-search.svg) | [PNG](browser-help-search.png) |
| Migrate 1.9 scripts | [SVG](browser-migration.svg) | [PNG](browser-migration.png) |
| Read a guide and copy a command | [SVG](browser-help-topic.svg) | [PNG](browser-help-topic.png) |
| Use Review without installing it | [SVG](browser-help-skills.svg) | [PNG](browser-help-skills.png) |

## Browser Admin

With no approved folders, the service opens Admin first. Workbench and Help remain in the same navigation bar. Once a folder has been approved, the default landing page is Workbench.

![Browser Admin — First visit](browser-admin.png)

| State | Vector | Raster |
| --- | --- | --- |
| First visit | [SVG](browser-admin.svg) | [PNG](browser-admin.png) |
| Shared MCP availability and subfolder exceptions | [SVG](browser-access.svg) | [PNG](browser-access.png) |

## Agent usage

In **Admin → Usage**, compare tool calls by agent, then choose a folder to compare the agents that used it. One call can appear under several folders. It counts once for the agent. For example, Codex made 196 calls, including 139 that used Exporter. The numbers are illustrative.

![Agent totals and folder rows with six tool columns](usage-dark.png)

| State | Vector | Raster |
| --- | --- | --- |
| All folders · Dark | [SVG](usage-dark.svg) | [PNG](usage-dark.png) |
| All folders · Light | [SVG](usage.svg) | [PNG](usage.png) |
| Narrow VS Code editor · Exporter tools expanded | [SVG](usage-narrow-dark.svg) | [PNG](usage-narrow-dark.png) |
| No agent calls yet · MCP setup | [SVG](usage-empty.svg) | [PNG](usage-empty.png) |
| Exporter · Compare agents and review sharing | [SVG](usage-folder.svg) | [PNG](usage-folder.png) |
| Work · No calls in 30 days | [SVG](usage-unused-dark.svg) | [PNG](usage-unused-dark.png) |
| Three days available · Some counts could not be saved | [SVG](usage-partial.svg) | [PNG](usage-partial.png) |
| Could not read counts · Try again | [SVG](usage-error-dark.svg) | [PNG](usage-error-dark.png) |

## Install and repair

The extension includes the shared installer. The user can review the pair and the destination before making a change.

![Install and repair — First install](install.png)

| State | Vector | Raster |
| --- | --- | --- |
| First install | [SVG](install.svg) | [PNG](install.png) |
| Native shortcut choice · rk, custom or none | [SVG](shortcut.svg) | [PNG](shortcut.png) |
| Historical upgrade study, superseded by [decision 176](../campaigns/workbench-v2/decisions.md#decision-176--rebuild-every-index-for-110) | [SVG](migration.svg) | [PNG](migration.png) |
| Reuse the standalone pair | [SVG](reuse.svg) | [PNG](reuse.png) |
| Start a stopped service | [SVG](stopped.svg) | [PNG](stopped.png) |
| Incompatible versions | [SVG](upgrade.svg) | [PNG](upgrade.png) |
| Resume setup | [SVG](repair.svg) | [PNG](repair.png) |

## Folders and Admin

The Activity Bar opens the compact folder list. In the full Admin tab, a folder opens directly in Workbench.

![Folders and Admin — Light](admin.png)

| State | Vector | Raster |
| --- | --- | --- |
| Light | [SVG](admin.svg) | [PNG](admin.png) |
| Dark | [SVG](admin-dark.svg) | [PNG](admin-dark.png) |
| First folder and keyboard focus | [SVG](admin-empty.svg) | [PNG](admin-empty.png) |

## Approve a folder

Keep the pending search while the user checks the root, indexing exclusions, storage and watch settings.

![Approve a folder — Review and approve](approve.png)

| State | Vector | Raster |
| --- | --- | --- |
| Review and approve | [SVG](approve.svg) | [PNG](approve.png) |
| Choose a checkout | [SVG](ambiguous.svg) | [PNG](ambiguous.png) |
| Resolve an exclusion | [SVG](excluded.svg) | [PNG](excluded.png) |

## Service and diagnostics

Show where work stopped and put recovery beside the affected folder. Legacy export controls in earlier studies are out of scope.

![Service and diagnostics — Running service and index health](diagnostics.png)

| State | Vector | Raster |
| --- | --- | --- |
| Running service and index health | [SVG](diagnostics.svg) | [PNG](diagnostics.png) |

## Agent integration and Help

Start with [shared availability in Admin](browser-access.png). Every client can search enabled folders except for excluded subfolders. A [default search location](agents.png) chooses where a particular client starts. A user can set up skills before connecting or [use one guide](browser-help-skills.png) without installing anything.

![Browser Admin — Shared availability and a subfolder exception](browser-access.png)

![Agent integration and Help — Connect and discover skills](agents.png)

The [collection](skills.md) works with one agent. The full catalog has five recommended skills and six additional choices. Install all in [one review](agents-install.png), select individual skills or [use PowerShell](console-skills.png). A customized file stays in place.

![Select from the eleven AIRK skills](browser-skills.png)

| State | Vector | Raster |
| --- | --- | --- |
| Sign-in startup and a successful connection test | [SVG](agents-startup.svg) | [PNG](agents-startup.png) |
| Manual startup and an unavailable default | [SVG](agents-blocked.svg) | [PNG](agents-blocked.png) |
| Connect and discover skills | [SVG](agents.svg) | [PNG](agents.png) |
| Choose all, recommended or individual skills | [SVG](browser-skills.svg) | [PNG](browser-skills.png) |
| Skill catalog in dark mode | [SVG](browser-skills-dark.svg) | [PNG](browser-skills-dark.png) |
| Review all eleven for one personal folder | [SVG](agents-install.svg) | [PNG](agents-install.png) |
| Keep a modified skill and add eight missing skills | [SVG](agents-conflict.svg) | [PNG](agents-conflict.png) |
| Verify discovery after installation | [SVG](agents-installed.svg) | [PNG](agents-installed.png) |
| Setup examples | [SVG](agent-help.svg) | [PNG](agent-help.png) |

## Project overview

Follow an inferred consumer relationship to both sources. The test uses a fixture, so compatibility is still open.

![Project overview — Payments profile](overview.png)

| State | Vector | Raster |
| --- | --- | --- |
| Payments profile | [SVG](overview.svg) | [PNG](overview.png) |

## Workbench results

The editor stays visible while the Secondary Side Bar connects the selected symbol to a requirement, test and potential consumer.

![Workbench results — Dark](workbench.png)

| State | Vector | Raster |
| --- | --- | --- |
| Overview in the Secondary Side Bar | [SVG](workbench-overview.svg) | [PNG](workbench-overview.png) |
| Freshness unknown | [SVG](unknown.svg) | [PNG](unknown.png) |
| Refresh in progress with earlier results | [SVG](refreshing.svg) | [PNG](refreshing.png) |
| Dark | [SVG](workbench.svg) | [PNG](workbench.png) |
| Light | [SVG](workbench-light.svg) | [PNG](workbench-light.png) |
| Search in progress | [SVG](loading.svg) | [PNG](loading.png) |
| No matches | [SVG](empty-results.svg) | [PNG](empty-results.png) |
| Text ready before code links | [SVG](partial.svg) | [PNG](partial.png) |
| Index changed between pages | [SVG](expired.svg) | [PNG](expired.png) |
| Narrow panel · Dark | [SVG](narrow.svg) | [PNG](narrow.png) |
| Narrow panel · Light | [SVG](narrow-light.svg) | [PNG](narrow-light.png) |

![Four citations in the compact Secondary Side Bar](narrow.png)

## Sort and filter

Filtering Markdown affects only this search. The grouped result shows the active exclusion and a reminder about hidden evidence.

![Sort and filter — Filter popover](filter.png)

| State | Vector | Raster |
| --- | --- | --- |
| Filter popover | [SVG](filter.svg) | [PNG](filter.png) |
| Sort by menu | [SVG](sort.svg) | [PNG](sort.png) |
| Grouped results | [SVG](categories.svg) | [PNG](categories.png) |

## Evidence inspection

Inspect the original locator and check freshness. The Word and slide examples show what happens when the saved source changes or disappears.

![Evidence inspection — Excel cell D18](evidence.png)

| State | Vector | Raster |
| --- | --- | --- |
| Excel cell D18 | [SVG](evidence.svg) | [PNG](evidence.png) |
| Word heading and stale text | [SVG](document.svg) | [PNG](document.png) |
| Slide with unavailable original | [SVG](slide.svg) | [PNG](slide.png) |

## Citation preview

Review the selected Markdown and unresolved question before copying. Nothing is sent to an agent.

![Citation preview — Preview](citations.png)

| State | Vector | Raster |
| --- | --- | --- |
| Preview | [SVG](citations.svg) | [PNG](citations.png) |
| Copy confirmation | [SVG](copied.svg) | [PNG](copied.png) |

## Console

One command returns the same investigation and shows how to continue.

![Console — PowerShell transcript](console.png)

| State | Vector | Raster |
| --- | --- | --- |
| Compact project briefing | [SVG](console-brief.svg) | [PNG](console-brief.png) |
| PowerShell transcript | [SVG](console.svg) | [PNG](console.png) |
| Manage shared availability and set a client default | [SVG](console-access.svg) | [PNG](console-access.png) |
| Install the collection and check a repeat request | [SVG](console-skills.svg) | [PNG](console-skills.png) |

## Pilot concepts

These [later experiments](search-and-locations.md#later-pilots) help evaluate the cost and benefit of reusing a query or reviewing several paths together. They do not add commands to 1.10.

| State | Vector | Raster |
| --- | --- | --- |
| Save query, locations, filters and order | [SVG](pilot-search.svg) | [PNG](pilot-search.png) |
| Review user-supplied paths | [SVG](pilot-paths.svg) | [PNG](pilot-paths.png) |

See the [rendering instructions](../../scripts/design-screens/README.md#airk-110-proposal) to reproduce these files.
