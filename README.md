# AIRK: Local Search for Coding Agents

> **AI agents:** read [docs/ai/README.md](docs/ai/README.md) first. It says what AIRK is, how it works, and which documents are current or historical. [llms.txt](llms.txt) lists the same entry points.

**Documentation.** The [documentation hub](docs/README.md) maps every folder under `docs/` and says where to start as a user, reviewer, architect, developer, QA engineer or technical writer. The [project history](docs/HISTORY.md) lists each effort and release in order.

AIRK (Artifact Indexing and Retrieval Kernel) builds a searchable index of your code and documents on your own machine. You, your coding agents and the AIRK Workbench use it to find definitions, uses, passages and document facts. Each result keeps its source location and indexed revision. Indexing and search run locally, so AIRK needs no cloud service or API key.

See [what changed in AIRK 1.10.2](docs/releases/release-1.10.2.md), including how to upgrade from 1.9.

## What AIRK includes

- **The AIRK service and the `airk` CLI.** One per-user service, `airksvc`, owns indexing, storage and reads. It runs in the background and is the only AIRK process that stays resident. Its SQLite registry uses write-ahead logging (WAL), so writes can commit alongside saved readers. The `airk` command-line client, installed with the default shortcut `rk`, covers indexing, search, scope and agent setup. [CLI guide](docs/cli.md) · [CLI reference](docs/cli-reference.md) · [Running AIRK headless](docs/headless-cli.md) · [Process ownership](docs/architecture/process-model.md)
- **Admin and Workbench in the browser.** Run `airk open admin` for Admin or `airk open workbench` for Workbench. Both are served on loopback. In Admin, open **Usage** to see agent tool calls by program and indexed folder for the last 7 or 30 UTC days, including failed calls.
- **The VS Code extension (optional).** The extension adds Workbench and Management to VS Code 1.140 or later and includes the installer for that platform. Choose the appearance from a view or with `airk.appearance`.<sup>[1](#notes)</sup>
- **MCP tools for coding agents.** Claude Code, Codex, GitHub Copilot, Grok and Google Antigravity can connect to AIRK and read the folders you make available to AI agents. See [Connect a coding agent](#connect-a-coding-agent).

## AIRK Workbench

Workbench searches the selected indexes and opens cited source passages at their indexed revisions. Use the browser or editor to browse evidence, compare results and review the source. Coding agents connect to the AIRK service through their own MCP client.

**Search expressions (Preview).** In Find, choose **Expression** to combine words and filters in one line. Use **Query builder** to assemble an expression. The syntax may change. Run `airk help search-expressions` for examples.

[Known issues for 1.10.2](docs/releases/release-1.10.2.md#known-issues)

## Install

1. In VS Code, install [AIRK: Local Search for Coding Agents](https://marketplace.visualstudio.com/items?itemName=iokaio.airk) from **Extensions**. The extension includes the AIRK installer for your platform.
2. For offline installation, choose **Extensions → … → Install from VSIX…** and select the package for your platform. To use AIRK without VS Code, choose a standalone installer or a portable ZIP. [Downloads](https://airk.ioka.io/#downloads) · [Installation](docs/product/setup/service-installation.md)
3. In VS Code, open **AIRK Nav** in the Activity Bar, choose **Set up AIRK** and approve the review.
4. Add a folder in Admin under **Folders**, or run `airk folder add <path> --name <name>`. Opening a folder alone does not index it.
5. Open the Workbench with `airk open workbench` or **AIRK: Open Workbench** in VS Code.

When upgrading a managed 1.9 installation, Setup keeps the verified program location and uses fresh managed storage. Add and approve your source folders again to rebuild their indexes. Setup refuses [old portable registrations](docs/product/setup/service-installation.md#retired-portable-registrations) and preserves the extracted copy. On Windows, choose **Keep my indexes and settings** during uninstall if you plan to use them again. [Keep indexes when uninstalling](docs/product/setup/service-installation.md#keep-indexes-and-settings-when-uninstalling-on-windows)

If the signed Windows uninstaller reports “file in use,” it may leave program files behind and setup can report `kept_program_cleanup_incomplete`. Keep preserves your indexes and settings. [Windows recovery steps](docs/campaigns/workbench-v2/known-issues.md#windows-uninstall-stops-with-file-in-use)

## Connect a coding agent

In Admin or VS Code Management, open **Agent setup** to review and save AIRK's MCP entry and manage optional skills. In a terminal, `rk mcp status` shows the endpoint and saved defaults, `rk mcp connect codex --in <folder-or-group>` reviews and saves the entry, and `rk mcp config codex --in <folder-or-group>` prints it for manual setup. `rk skills list` shows the available skills.

Agents connect to `http://127.0.0.1:<port>/mcp` without a token. Any admitted process running under your OS account can request evidence from folders you share with agents. A client's configured scope or workspace default determines where its reads start. Refresh the client's entry if the service port changes. AIRK starts no agent programs.

[Agent setup](docs/product/setup/agent-integration.md)

**Agent read tools.** [Agent tool schemas](crates/airk-core/src/agent_tools.rs)

| Tool | What it does |
| --- | --- |
| `project_overview` | Describes the folders, indexed content and structure in the connected scope. |
| `search` | Finds names, phrases, IDs and values in indexed code and documents. |
| `read_source` | Opens cited source lines or document locations such as a section, slide or table cells. |
| `map_change` | Maps edit sites, tests, contracts and consumers for a proposed change. |
| `related_code` | Follows one type of link, such as callers, from a known target. |
| `airk_help` | Answers questions about AIRK from the bundled Help. |

Results include source citations, freshness and coverage. Use Git for change history.

## Local text indexing and search

The service indexes and searches text locally. Workbench keeps the native result order and original source locations.

## Where to go next

- [Documentation index](docs/README.md) for every guide.
- [CLI guide](docs/cli.md) and [Running AIRK headless](docs/headless-cli.md) to work without VS Code.
- [Agent setup](docs/product/setup/agent-integration.md) for coding-agent connections.
- [CONTRIBUTING.md](CONTRIBUTING.md) and the [architecture](docs/architecture/airk-architecture.md) to build or change AIRK.
- [Release history](docs/releases/README.md) and the [1.10.2 release notes](docs/releases/release-1.10.2.md).

[Project history](docs/HISTORY.md) follows earlier releases and campaigns. The [previous project README](https://github.com/iokaio/airk/blob/9df454e25ec55fbf97ec6b7d3a6819b59ad1e943/README.md) preserves their detailed development notices.

## Native service ownership

A per-user service owns loopback HTTP ingress, registration, durable work and resource policy. It is the only resident AIRK process: project owners, cleanup owners and the source watcher run inside it, and an owner that does not drain by its deadline is quarantined (its project reports a stuck owner and the other projects keep running) until an explicit service restart. Its asynchronous adapter routes canonical evidence reads to those in-process project owners; source scanning runs outside the serialized metadata actor.

The native payload contains matching service and CLI executables and their dependency notices. Replacing a 1.9.x installation keeps its verified program location. Approve source folders again to build fresh indexes in separate storage. The installer stops the verified predecessor before starting the new service.

The Mac layout keeps the service and matching client in its verified app payload, with a macOS 13.3 deployment target and direct managed service startup. See the [current signing contract](docs/development/native-signing.md) and [native installation](docs/product/setup/service-installation.md). Signing, lifecycle and installed-platform qualification remain separate from portable ownership/package checks.

Each project has a canonical source, separate data root, collection name and opaque service binding. Registration reserves disjoint storage before creating it. Sources cannot overlap registered data, runtime state, control or bound logs. In-process native owners handle indexing and source watching. Automatic watching explicitly continues after editor windows close. Sign-in startup is an explicit installation choice where supported. A portable copy does not register sign-in startup or change PATH.

## Current native management

Removing a folder from the library requires review and preserves both the source and the stored index. A separate purge deletes the removed folder's index and usage counts. See [folder removal](docs/product/setup/service-project-retirement.md).

## Native CLI

These examples use an installed AIRK, its default shortcut `rk`, and a folder named `project-a` that you have added in Admin. For the portable ZIP, follow the [portable instructions](installers/guide/installation.md#use-the-portable-zip), then use Admin and Workbench to manage and search your folders.

```console
rk folder list
rk index refresh --in project-a
rk index status --in project-a --json
rk search "configuration" --in project-a
```

`index refresh` returns the accepted job. `index status` reports the publication, readiness and typed errors through the same owner operation Admin uses. The CLI saves the request key before submitting a job so you can check the outcome if the reply is lost. See the [CLI guide](docs/cli.md), [CLI reference](docs/cli-reference.md) and [request recovery](docs/archives/architecture/service/service-client-adapters.md).

## Indexed evidence and response size

The [MCP tool catalog](docs/product/interfaces/mcp.md) explains the six scoped tools, including how to resume a bounded read. From the CLI, use `airk verify <reference>` to check the freshness of a citation.

Storage uses independent collection ownership, admitted publication/replacement space, bounded readers and conservative recovery. Scoped repair preserves original sources and reports partial failures. See [publication](docs/archives/architecture/service/service-publication.md), [storage ownership](docs/archives/architecture/service/service-storage-ownership.md) and [maintenance plans](docs/archives/architecture/service/service-maintenance.md).

## Development and records

[Build tooling](scripts/README.md) documents native producers and verification. Generated artifacts stay outside the tracked source checkout.

See the [MCP developer guide](docs/product/interfaces/mcp-developer-guide.md), [agent tool catalog](docs/product/interfaces/mcp.md) and [CLI developer guide](docs/archives/product/interfaces/cli-developer-guide.md).

Read [CONTRIBUTING.md](CONTRIBUTING.md), [architecture and dependency boundaries](docs/architecture/airk-architecture.md) and the [documentation index](docs/README.md). For scoped Clippy, persistent targets and timed local iteration, follow the [local Rust workflow](CONTRIBUTING.md#local-rust-iteration). The runtime builder stages a matched native service and client. Each release VSIX carries the matching platform installer. Formatting, Clippy, workspace tests, repository checks and exact artifact verification remain release gates. Installed-platform evidence is recorded separately from development fixtures. AIRK 1.8.7 shipped a CI update that separates builds from validation, reuses verified payloads from the same run and adds bounded Darwin failure diagnostics. The release build passed the Intel cold-client checks. The original intermittent failure remains undiagnosed. [CI history](docs/development/ci-and-builds.md#native-build-reuse-and-darwin-failure-diagnostics)

Arbiter research credits include [CoSQA (Huang et al., 2021)](https://aclanthology.org/2021.acl-long.442/), [CodeSearchNet (Husain et al., 2019)](https://arxiv.org/abs/1909.09436), ContextBench, [TechQA (Castelli et al., 2020)](https://aclanthology.org/2020.acl-main.117/), QASPER, HotpotQA and Requests contributors. The [Arbiter README](docs/history/campaigns/arbiter/README.md) records full authors, separate code/data terms and historical versus candidate use; [research notices](docs/history/campaigns/arbiter/ARBITER-RESEARCH-NOTICES.md) preserve the original attribution for that research. No raw research corpus is bundled, and acknowledgement of a candidate dataset does not assert training admission or qualified models.

AIRK is [Apache-2.0 licensed](LICENSE). Preserve [NOTICE](NOTICE), [third-party notices](THIRD_PARTY_NOTICES.md), original SPDX headers and dependency license bundles. Commits use the authorized human contributor's DCO sign-off.

## Notes

1. To try AIRK in the VS Code Agents window, see [Using AIRK in the VS Code Agents window](docs/agents-window.md).
