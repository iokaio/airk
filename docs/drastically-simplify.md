# AIRK 1.10.0 — Understand a project, find evidence and map a change

**AIRK is a local, deterministic indexing and retrieval service.** It helps developers, architects and AI coding agents understand projects, find relevant evidence and discover what a change might affect. AIRK works without AI models, cloud services, accounts or subscriptions.

This is the product plan for `feat/1.10-trim`, revised 18 December 2026 from the simplification proposal at `819d11d97`. [Decision 175](campaigns/workbench-v2/decisions.md) paused the 1.9.x repair campaign after the private 1.9.15 installer. The next internal installer is **1.9.201**. Each subsequent internal installer advances by one patch number, including corrections. **1.10.0** is the public release target. The three [distribution formats](#required-distributions) are mandatory. The screens, commands, tool changes and performance targets remain proposals. No 1.10 build or qualification is implied.

This page sets the product direction and release scope. The [detailed specifications](#detailed-specifications) explain the proposed behavior and how to test it. [Browse all 71 designs](drastically-simplify/README.md) or [jump to the installer sequence](#internal-installer-sequence).

## Three things AIRK should do well

| User goal | Workbench | CLI | A useful first answer |
| --- | --- | --- | --- |
| Understand a project | **Overview** | `rk overview --brief` | Languages, components, start points, tests, guidance and gaps, with sources. |
| Find evidence | **Find** | `rk search PAY-1047` | The matching code, document or worksheet location and why it matched. |
| Check the impact of a change | **Map change** | `rk map settlement_date` | The writer, relevant contract, possible consumer and test, with the evidence for each. |

Give all three tabs equal prominence. A newly opened folder starts in Overview. An explicit query goes to Find. Invoking Map change from a code selection starts at that location. Keep the question and selected locations when opening a result or Help.

![The browser Overview shows the Payments stack, first sources and a possible CSV consumer](drastically-simplify/browser-overview.png)

## Why use AIRK instead of editor search?

Finding a known identifier rarely repays the cost of installing a service and indexing a folder. Finding a consequential second location before editing might. In the [Bearing closure](history/campaigns/bearing/FAILURE.md), a hook delivered in 35 of 35 route checks, but its proposed fact applied to none of 29 observed openings or 12 pilot tasks. At least seven tasks involved a second affected location. That supports testing a user-initiated map. It gives no estimate of adoption.

The first useful result should arrive while the original question is still on screen. A person can use AIRK without an account, a model or an agent. People who already use an agent keep control of execution, review and permissions in that client.

### The Payments investigation

A developer selects `settlement_date` in a CSV exporter. Should the field contain the date a payout was submitted or the date the bank posted it? The existing synthetic Payments fixture supplies a concrete investigation.

**Payments** is a group of three indexed folders. **Exporter** contains the writer. **Specs** is the display name for the fixture's `payments` directory. **Importer** contains a downstream fixture. The physical paths in citations stay unchanged.

| Evidence | What a reader can establish |
| --- | --- |
| [Writer, lines 81–96](../fixtures/workbench-v2/workspace/exporter/src/csv.rs#L81) | The second value pushed into the row comes from `submitted_at`. The comment explicitly points to a workbook cell. |
| [Payments.xlsx](../fixtures/workbench-v2/workspace/payments/Payments.xlsx), `Payouts!D18` | The worksheet defines settlement date as the bank posting date. The [written specification](../fixtures/workbench-v2/workspace/payments/payments-spec.md) distinguishes submission date. |
| [Exporter checks, lines 27–39](../fixtures/workbench-v2/workspace/exporter/checks/test_csv_export.py#L27) | One check looks for a source spelling. Another tests a Python model of the row. Neither demonstrates that the Rust writer ran. |
| [Importer fixture, lines 25–33](../fixtures/workbench-v2/workspace/importer/tests/payout.rs#L25) | A downstream check expects the existing three-column row and identifies column two as submission date. Compatibility with changed output remains open. |

The Workbench mock shows the assignment, cell, relevant check and downstream candidate, with the specification available through **More**. A literal cell reference is strong evidence for following a link. Matching a field name alone only suggests a relationship. The reviewer decides whether to change the existing format or introduce a new one. A missing checkout leaves that question open.

## Required distributions

**Every supported operating system and architecture must ship all three packages.** Each must work offline from its own release file. A missing or unverified package blocks 1.10.0. See the [platform matrix](drastically-simplify/installation-and-migration.md#required-packages).

| Choose | What the user gets |
| --- | --- |
| **Self-contained VSIX** | Install the extension and approve its bundled service and CLI in VS Code. No additional download or separate installer step. |
| **Standalone installer** | Install the same service and CLI without VS Code. Both setup routes share one managed installation, preserve the optional `rk` shortcut and work in either order. |
| **Zero-install portable ZIP** | Extract and run the included launcher directly, including on Linux. No setup, registration, PATH change or extension required. Keep portable state separate. |

See [instructions for an existing VSIX](drastically-simplify/installation-and-migration.md#if-you-already-installed-the-vsix) and [upgrading each format](drastically-simplify/installation-and-migration.md#upgrade-to-a-new-version). Removing the extension leaves the managed service and CLI available.

## The local service web UI

All three packages include [Workbench](drastically-simplify/browser-workbench.png), [Admin](drastically-simplify/browser-admin.png) and [Help](drastically-simplify/browser-help.png).

Run `airk open` to open the service web UI. In a ZIP, use the [launcher inside the extracted folder](drastically-simplify/installation-and-migration.md#run-the-portable-zip). With no approved folders, start in Admin. Otherwise open Workbench. In VS Code the Activity Bar opens the compact list, [Admin](drastically-simplify/admin.png) opens in an editor tab and [Workbench](drastically-simplify/workbench-overview.png) opens in the Secondary Side Bar. Both hosts share retrieval, filters, continuation and citation behavior.

Use the upper-right appearance menu to select **Light**, **Dark** or the host default. The [browser](drastically-simplify/browser-appearance.png) follows the system and [VS Code](drastically-simplify/appearance.png) follows the editor by default. Remember choices separately and respect high contrast. See the [compact dark](drastically-simplify/narrow.png) and [compact light](drastically-simplify/narrow-light.png) layouts.

### Offline Help

`airk help` presents the local terminal guide even if the service is stopped. `airk help --web` opens the searchable browser manual. Both offer examples, the [CLI migration guide](drastically-simplify/browser-migration.png), client setup and recovery. [Opening pages and Help](drastically-simplify/product-design.md#opening-the-browser-from-the-cli) covers routing and failure cases.

## Search selected repositories and subfolders

Index a parent once. Choose where to look each time. Use six terms in the product.

| Term | What it means |
| --- | --- |
| **Indexed folder** | A location approved for indexing. |
| **Repository** | A detected Git boundary within an indexed folder, including at its top level. Selecting it stops at nested checkouts. |
| **Subfolder** | A directory within an indexed folder. Selecting its entire subtree includes eligible nested repositories. |
| **Group** | A named set of locations and exclusions. It grants no additional access. |
| **Component** | An application, package, project or library identified from evidence. |
| **Where** | The locations selected for the current question. |

In the separate [Work example](drastically-simplify/search-and-locations.md#search-selected-repositories-and-subfolders), choose a repository, add an ordinary requirements folder and exclude its drafts. Save this selection as **Payouts**. Change the search or clear result filters without changing Where. Apply permissions, locations and filters before ranking or paging.

### Search and save locations from the CLI

Use `rk folder tree --in Work --repos-only` to discover repositories. Save the exact locations for reuse, then apply file filters to individual searches. For example, the following group includes the API and requirements but leaves out drafts and the nested demo repository.

```console
rk group create Payouts --repo Work:apps/payments-api --path Work:specs/Payments --exclude-path Work:specs/Payments/Drafts
rk search PAY-1047 --in group:Payouts --exclude-ext .md --sort code-first
```

[Browser picker](drastically-simplify/browser-locations.png) · [VS Code picker](drastically-simplify/locations.png) · [Manage groups](drastically-simplify/admin-groups.png) · [CLI examples](drastically-simplify/cli.md#search-and-save-locations-from-the-cli)

### Freshness, coverage and source verification

A new test can be missing while every displayed source still matches. Show [current, changes detected, refreshing or unknown](drastically-simplify/search-and-locations.md#index-freshness-and-source-verification) for the index. Separately disclose skipped files and limits, then show which citations were verified. Default watching to off for new installations. Make **Refresh** visible, preserve the previous results during a job and recheck access before showing the new results.

![Three changes detected while four displayed sources still verify](drastically-simplify/browser-changes.png)

## Build a project profile from indexed evidence

Build the [profile](drastically-simplify/project-profile.md) in stages. Start with versioned recognition rules for languages, manifests, frameworks, components, tests and guidance. Add relationships where direct references or other evidence support them. Architecture can be explored from observed boundaries and documented decisions. Leave broad classification and inferred deployment topology for later.

The [compact briefing](drastically-simplify/console-brief.png) targets 4 KiB of structured evidence. It should tell an agent where to start and what is uncertain. Keep the important citations and limitations even if a large inventory requires paging.

## Search and Map change

Keep deterministic search across code, configuration, text, Markdown, DOCX, PPTX and XLSX, including precise sheet, row, column and range reads. Preserve original locations. Show a match or relationship as **observed**, **documented**, **inferred** or **unknown** and explain the basis. A matching field name or a verified fixture cannot establish compatibility.

Default to eight results for Find and four for Map change. Allow sorting, filters, page size and **More**. Carry choices into CLI and MCP reads. Keep omissions, freshness and remaining pages visible in copied evidence. See [ordering and filters](drastically-simplify/search-and-locations.md#sort-filter-and-continue) and [Office requirements](drastically-simplify/search-and-locations.md#keep-office-requirements-searchable).

## CLI for people, scripts and coding agents

Use `overview`, `search`, `map`, `read` and `verify` for daily work. Keep location discovery, group management, reviewed administration, JSON, Markdown, read-only batches and typed errors available without VS Code. Use the verified `airk` executable in integrations. Incompatible 1.9 syntax gets a migration hint and nonzero exit.

```console
rk index status --in group:Payments
rk overview --brief --in group:Payments
rk map settlement_date --in group:Payments --refresh
rk read Payments.xlsx --in Specs --sheet Payouts --range D18
```

[Command reference](drastically-simplify/cli.md) · [Refresh rules](drastically-simplify/cli.md#refresh-before-a-read) · [Scripts](drastically-simplify/cli.md#script-and-agent-interface) · [1.9 replacements](drastically-simplify/cli.md#replacing-the-19-cli)

## Agent setup, skills and plugins

Keep six read-only MCP tools in the target catalog. Propose `project_overview`, `search`, `map_change`, `related_code`, `read_source` and `airk_help`. Transition existing `read_document` clients under the reviewed compatibility policy. One agent can use AIRK without other skills, an orchestrator or a second model. Its host controls execution. MCP never writes to the client.

**Choose what every agent can search.** [Admin → Folders](drastically-simplify/browser-access.png) controls which indexed folders and subfolders are available through MCP and the equivalent local HTTP reads. Any local process that can reach those endpoints shares that limit. Keep sensitive folders off. Users can still search their own indexes in Workbench.

**Choose where each agent starts.** Set [Default search location](drastically-simplify/agents.png) to a folder or group. A client can change this preference within the shared limit. AIRK 1.10 provides no per-client isolation. See the [access rules](drastically-simplify/mcp-and-skills.md#shared-mcp-availability) and [CLI example](drastically-simplify/console-access.png).

[Agent setup](drastically-simplify/agents-startup.png) offers manual or sign-in startup and a separate keep-running choice. Diagnose service, endpoint, access, index and retrieval in order. A stopped service cannot be awakened by an HTTP request alone. A failed access check never widens a connection.

### Use a guide or install the collection

Offer [eleven self-contained skills](drastically-simplify/skills.md#catalog). Recommend **Navigate, Map change, Requirements, Plan and Review** first. Add Troubleshoot, Test, Decide, Issue, PR and Handoff as each qualifies. A user can [try a guide](drastically-simplify/browser-help-skills.png) through Help or `airk_help` without installing it. Every skill works alone.

**Proposed shortcut.** In [Agent setup](drastically-simplify/agents.png), choose a client and **Install all 11**. [Review one destination](drastically-simplify/agents-install.png) and confirm once. The count follows the available release catalog. Users can also [pick individual skills](drastically-simplify/browser-skills.png) or run `rk skills install codex --all`. Explain when other clients share the folder, preserve local edits and leave MCP settings untouched. See [installation and recovery](drastically-simplify/skills.md#install-all-in-one-review).

### How an agent would use the profile

Start with an exact read if the location is known. Otherwise use the briefing, inspect both sides of a relationship, verify the original requirement and report unchecked cases. [Follow the Payments example](drastically-simplify/mcp-and-skills.md#how-an-agent-would-use-the-profile) or [compare CLI and MCP](drastically-simplify/cli.md#one-investigation-two-agent-entry-points).

### Additional ways to help agents without controlling them

Use active-file orientation, a user-reviewed Markdown handoff, citation reopening, test checklists and offline setup help. Keep execution in the user's client. The [interaction priorities](drastically-simplify/mcp-and-skills.md#additional-ways-to-help-agents-without-controlling-them) separate release work from later experiments.

## Release scope

- **Keep** local indexing, deterministic retrieval, exact evidence, authorized legacy record access and export, offline Help and a shared implementation across clients.
- **Retire** the embedded models, vector indexing, reranking, PDF indexing, OCR, agent launching, conversations, automatic context injection, hooks and autonomous background analysis. Keep normal indexing and explicitly enabled file watching. Preserve recovery and never modify source files.
- **Ship all three [required distributions](#required-distributions)** on every supported platform. Verify fresh setup, coexistence, version upgrades and recovery before release.
- **Protect upgrades.** Show the [shortcut choice](drastically-simplify/shortcut.png) and [upgrade review](drastically-simplify/migration.png) before switching. Rebuild in separate storage with consent. Keep the old binaries and data together for rollback. Cleanup requires a separate choice.
- **Evaluate later** [saved searches and supplied path lists](drastically-simplify/search-and-locations.md#later-pilots), optional plugin packaging and broader inference. These experiments do not hold up 1.10.0. Keep Git execution, automatic skill installation, model routing and agent orchestration outside the product.

## Internal installer sequence

| Private build | Main result to verify |
| --- | --- |
| 1.9.201 | Reduced native service and CLI, deterministic search, installer, `rk` and rollback |
| 1.9.202 | Incremental refresh, freshness, repository discovery and subfolder selection |
| 1.9.203 | Saved groups, filters, ordering, pagination and scripting |
| 1.9.204 | Deterministic profile and compact agent briefing |
| 1.9.205 | Map change, relationship evidence and Office reads |
| 1.9.206 | Browser Workbench, Admin and offline Help |
| 1.9.207 | VS Code, appearance, shared views, offline VSIX, standalone reuse and portable ZIP |
| 1.9.208 | MCP, on-demand guides, optional skill installation and real client checks |
| 1.9.209 onward | Owner findings, performance, migration and qualification of every package on every target |

Each correction takes the next available number and shifts subsequent targets. Reserve **1.10.0** for the qualified public release. [Implementation sequence](drastically-simplify/implementation-plan.md) describes the evidence and open decisions for each step.

## How to decide whether the reduction worked

Measure correct answers and time to the second consequential location against editor search plus ripgrep and current AIRK. Include setup, refresh and errors. Try the same cases with and without a profile or skill. Stop for a scope leak, data loss or false assurance.

Initial engineering targets include a native installer under 50 MB, first usable search within five seconds on a small project, typical search below 150 ms, Map change below 500 ms, cached overview below 200 ms, idle memory below 100 MB and negligible idle CPU. Require zero model downloads and no Internet dependency for the local core. These are targets to measure. [Acceptance criteria](drastically-simplify/acceptance-criteria.md) explain the workloads and adoption pilot.

## Detailed specifications

| Area | Design and checks |
| --- | --- |
| [Product design](drastically-simplify/product-design.md) | First use, Workbench, service web UI, editor, Help and [screen inventory](drastically-simplify/product-design.md#mock-inventory-for-design-review) |
| [Project profile](drastically-simplify/project-profile.md) | Recognition rules, citations, briefing and limits |
| [Search and locations](drastically-simplify/search-and-locations.md) | Git boundaries, freshness, change mapping, Office formats and later pilots |
| [CLI](drastically-simplify/cli.md) | Commands, options, script examples, output, automation and compatibility |
| [MCP and skills](drastically-simplify/mcp-and-skills.md) | Six reads, shared MCP availability, client defaults, setup and handoff |
| [AIRK skill collection](drastically-simplify/skills.md) | Eleven independent workflows, guides, one reviewed installation and safe updates |
| [Installation and migration](drastically-simplify/installation-and-migration.md) | VSIX, standalone and portable ZIP instructions, version upgrades and rollback |
| [Removal inventory](drastically-simplify/removal-inventory.md) | Retired code, surviving owners, proof and safe cutover |
| [Implementation plan](drastically-simplify/implementation-plan.md) | Installer milestones and decisions before implementation |
| [Acceptance criteria](drastically-simplify/acceptance-criteria.md) | Budgets, representative projects, required cases and adoption measures |

## Appendix — Original prompt

> AIRK is a stupid application. I want you to attack its design, its functionality, its brittleness and complexity, its usability, and the unlikelihood that users will adopt it. I want you to be brutal. Then I want you to propose how you would strip it down even more to produce a real, simpler, more usable application that developers and architects would actually use. And I want you to read the files in C:\Users\tdotn\Downloads\TheProject-repo-meta and imagine how they might inspire your proposal. Identify what is good and worth keeping in AIRK. Identify explicitly what should be removed or simplified greatly. Evaluate whether the MiniML and GTE models are worth keeping. Write the proposal to docs/drastically-simplify.md
