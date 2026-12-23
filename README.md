# AIRK: Local Search for Coding Agents

> **AI agents:** read [docs/ai/README.md](docs/ai/README.md) first. It says what AIRK is, how it works, and which documents are current or historical. [llms.txt](llms.txt) lists the same entry points.

**Documentation.** The [documentation hub](docs/README.md) maps every folder under `docs/` and says where to start as a user, reviewer, architect, developer, QA engineer or technical writer. The [project history](docs/HISTORY.md) lists each effort and release in order.

AIRK (Artifact Indexing and Retrieval Kernel) builds a searchable index of your code and documents on your own machine. You, your coding agents and the AIRK Workbench use it to find definitions, uses, passages and document facts. Each result keeps its source location and indexed revision. Indexing and search run locally, so AIRK needs no cloud service or API key.

**AIRK 1.10.0** is described in the [1.10.0 release notes](docs/releases/release-1.10.0.md). This branch builds 1.9.206, the final-round private Trim build. [Release history](docs/releases/README.md)

## What AIRK includes

- **The AIRK service and the `airk` CLI.** One per-user service, `airksvc`, owns indexing, storage and reads. It runs in the background and is the only AIRK process that stays resident. Its SQLite registry uses write-ahead logging (WAL), so writes can commit alongside saved readers. The `airk` command-line client, installed with the default shortcut `rk`, covers indexing, search, scope and agent setup. [CLI guide](docs/cli.md) · [CLI reference](docs/cli-reference.md) · [Running AIRK headless](docs/headless-cli.md) · [Process ownership](docs/architecture/process-model.md)
- **Admin and Workbench in the browser.** Run `airk open admin` for Admin or `airk open workbench` for Workbench. Both are served on loopback. In Admin, open **Usage** to see agent tool calls by program and indexed folder for the last 7 or 30 UTC days, including failed calls.
- **The VS Code extension (optional).** The extension adds Workbench and Management to VS Code 1.140 or later and includes the installer for that platform. Choose the appearance from a view or with `airk.appearance`.<sup>[1](#notes)</sup>
- **MCP tools for coding agents.** Claude Code, Codex, GitHub Copilot, Grok and Google Antigravity can connect to AIRK and read the folders you make available to AI agents. See [Connect a coding agent](#connect-a-coding-agent).

## AIRK Workbench

Workbench searches the selected indexes and opens cited source passages at their indexed revisions. Use the browser or editor to browse evidence, compare results and review the source. Coding agents connect to the AIRK service through their own MCP client.

**Search expressions (Preview).** In Find, choose **Expression** to combine words and filters in one line. Use **Query builder** to assemble an expression. The syntax may change. Run `airk help search-expressions` for examples.

[Workbench decisions](docs/campaigns/workbench-v2/decisions.md) · [Known issues](docs/campaigns/workbench-v2/known-issues.md)

## Install

1. Choose the standalone installer, a platform-specific VSIX that includes the installer, or a portable ZIP. [Installation](docs/product/setup/service-installation.md)
2. For a manual VSIX install, open **Extensions → … → Install from VSIX…**, select the package for your platform, and open **Set up AIRK** from the AIRK Activity Bar view. [AIRK downloads](https://airk.ioka.io/)
3. Add a folder in Admin under **Folders**, or run `airk folder add <path> --name <name>`. Opening a folder alone does not index it.
4. Open the Workbench with `airk open workbench` or **AIRK: Open Workbench** in VS Code.
5. Connect a coding agent, as described below.

When upgrading a managed 1.9 installation, Setup keeps the verified program location and uses fresh managed storage. Add and approve your source folders again to rebuild their indexes. Setup refuses [old portable registrations](docs/product/setup/service-installation.md#retired-portable-registrations) and preserves the extracted copy. Windows uninstall keeps indexes and settings unless you choose **Remove everything**. [Keep indexes when uninstalling](docs/product/setup/service-installation.md#keep-indexes-and-settings-when-uninstalling-on-windows)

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
- [Workbench decisions](docs/campaigns/workbench-v2/decisions.md) and [known issues](docs/campaigns/workbench-v2/known-issues.md) for Workbench v2.
- [CONTRIBUTING.md](CONTRIBUTING.md) and the [architecture](docs/architecture/airk-architecture.md) to build or change AIRK.
- [Release notes](docs/releases/README.md) for published releases and candidates.

Earlier campaigns are history. Bearing closed as a failure on 1 December 2026; see its [closure record](docs/history/campaigns/bearing/FAILURE.md). The dated notices below describe their original builds and do not override this section.

The README notices from the 1.8.x candidate series are in [docs/history/readme-candidate-notices-1.8.md](docs/history/readme-candidate-notices-1.8.md).

**Find the code and documents behind a feature. Give your coding agent cited evidence, or explore it yourself in AIRK Workbench.**

AIRK builds a searchable local index of your project so you and your coding tools can retrieve relevant passages, definitions and document facts without loading entire files into every request. Use it with MCP clients such as Claude Code, Codex and GitHub Copilot, or work directly in VS Code with no coding agent required.

**Cited evidence across interfaces.** Search results include the indexed revision and original source locations. Inspect coverage and freshness before using a result to support a claim.

- **Find useful context:** search code and documents together, then narrow the scope to a file, folder or named definition.
- **Inspect the evidence:** open cited sources, read surrounding context and keep source locations and indexed revisions with your results.
- **Keep retrieval local:** indexing and lexical search run on your machine, with no cloud service or API key.

Run **AIRK: Open Workbench** to search and inspect cited sources. Use **AIRK: Open Admin** for folders, jobs, service health and Agent setup. Help provides release guides before you select a project.

## Try AIRK

1. Follow the [installation steps](#install) to install AIRK Service and the optional VS Code extension.
2. **Create an index and choose what to search.** In a trusted workspace, use **Add folder** to review and index a folder. In **Where to search**, select a folder, group or part of a folder. Opening a folder alone does not register or index it. Activity and index details show progress, readiness and skipped or failed work.
3. Run **AIRK: Open Workbench**. Search for a term from your project, inspect a cited result and open its source.
4. To connect an agent, use **AIRK: Open Agent Setup** or run `airk mcp connect claude --in <folder-or-group>`. Use `airk mcp test claude` to test that entry against AIRK.

Try asking “I want to know about struct Owner.” with a symbol from your project, finding a feature’s implementation and design notes, collecting code and test mentions for a bug, or exporting a cited evidence set for a change. AIRK retrieves indexed evidence; your agent handles reasoning and edits. Returned evidence can go to that agent’s provider under its policies. AIRK does not promise complete language understanding, live-file freshness or universal token/cost savings.

The [parser-training fork guide](docs/development/parser-training.md) shows how to inspect the included exact training corpora, add original role examples, regenerate splits, evaluate a new candidate and test a suggestion-only asset. Historical datasets and attribution remain reviewable in the [public data catalog](tools/parser-train/data/README.md).

<details>
<summary>Development updates and earlier release history</summary>

**1.7.2 development candidate:** [Workbench features, upgrade policy and validation limits](docs/releases/release-1.7.2.md).

The 1.7.2 candidate added session history, settings, recipes and scope selection to its composer.

The [1.7.2 implementation record](docs/history/campaigns/workbench-1.7/implementation.md) documents its evidence transcript, bounded local sessions and editable read-only plans.

**Version 1.6.4 — runtime upgrades, project cleanup and responsive diagnostics.** This public release consolidates the unpublished 1.6.1–1.6.3 branch work. Supported runtimes upgrade before connection checks; uninstall removes owned executables and recorded agent entries while preserving index data. Trusted open folders register and index automatically, subject to saved opt-out, pause and manual-update settings. Removing a project drains its workers and deletes its AIRK index and saved settings while preserving source files.

The Workbench development catalog following 1.6.4 exposed 29 tools, including read-only `parse` plan preparation/execution and grant-bound `query_scope` discovery; the preceding 1.6.4 catalog has 27 tools. `status` is a lightweight readiness check; `diagnostics` provides detailed runtime, job and watcher observations. Cold MCP verification survives individual status timeouts, so later polls reuse the same authenticated setup. CLI request-epoch preparation uses a bounded wait for explicit busy/uncertain registry responses and retains failure codes. Connection checks keep unknown readiness distinct from a confirmed unavailable index. Agent connections follow their configured source folders across index replacement. Explorer bounds status polling, keeps local log actions responsive and reconciles uncertain requests internally without replaying them. Installation migrates registered historical default index roots to `index-v1`, preserving publications and settings; custom roots stay in place. See the [1.6.4 release notes](docs/releases/release-1.6.4.md). [Process ownership](docs/architecture/process-model.md) explains the current one-resident-process model and keeps the earlier per-connection frontend and Windows launcher layers as dated history.

**Introduced in 1.6.0 — offline semantic index optimization.** Two bundled INT8 MiniLM exports replace the previous FP32 model. Native CPU detection chooses unsigned INT8 on x64 without VNNI and signed INT8 on VNNI x64 and ARM64. Installation and rebuilding require no model download. Upgrade rebuilds semantic vectors and caches while preserving text/fact evidence, pause and semantic opt-out settings. See the [1.6.0 record](docs/releases/release-1.6.0.md) and [optimization rationale](docs/product/indexing/semantic-index-optimization.md).

The following notes describe the management and agent features introduced in 1.5.12.

Management → Agents now offers **Copy instructions** and separate buttons to open Claude Code (`CLAUDE.md`), Codex (`AGENTS.md`) and GitHub Copilot (`.github/copilot-instructions.md`) project instructions. The suggestion teaches agents to discover deferred AIRK tools, confirm status and use focused evidence. Existing files stay unchanged; missing files open as unsaved drafts for review and saving. The bundled **Project instructions for AI agents** help topic also covers other assistants.

Version **1.5.12** includes the index-management and startup improvements described below. Explorer opens while runtime checks continue in the background. Healthy completed installations reconnect without running native startup again, and simultaneous discovery requests share work. Agent configuration uses current native registrations. The Agents panel displays connection-check stages, elapsed time and copyable connection results. The full inline agent setup guide remains a proposal. See the [1.5.12 release record](docs/releases/release-1.5.12.md).

AIRK 1.5.12 also ties MCP process lifetime to its client and gives installed service, index and source workers distinct executable names. Role copies are created locally; downloads still include one main engine. Live agents keep independent MCP connections, while background indexing remains service-owned.

Overview and Management show published files, text chunks and discovery coverage. Current indexing and cleanup progress appear separately from the last published counts.

The [1.5.10 candidate](docs/releases/release-1.5.10.md) adds local raw job-error logs, continued cleanup of obsolete index objects, explicit failed repair results, and [storage format identifiers](docs/product/indexing/storage-formats.md) independent of application versions. Existing owned storage locations remain compatible; fresh installations use `runtime`, `index-v1` data and `service-v1` state defaults.

Version 1.5.9 fixes MCP discovery followed by a legacy handshake: a delayed discovery response no longer leaves a successfully initialized connection rejecting its tool requests. Protocol state stays per connection, so assistants can share one project using different handshake styles. Modern requests still require valid metadata. See the [1.5.9 compatibility record](docs/releases/release-1.5.9.md).

Failed jobs observed by the service now produce retained `job_failed` events with the exact job and safe failure code. Index preparation and discovery preserve stage and recognized native causes. Older generic failures cannot be reconstructed; unknown causes remain explicit.

**Management features introduced in 1.5.12.** Management uses consistent horizontal tabs for Indexing, Activity, Storage, Recovery, Service, Agents, Usage and Logs. Indexing contains a health banner, current progress, published search availability, and three everyday settings: search mode, updates and evidence detail. Semantic enablement verifies/prepares the offline model before saving the policy and requests source and semantic work. Registration records native setup durably, so closing the editor does not strand a newly registered project before its initial index requests. See the [1.5.8 development record](docs/releases/release-1.5.8.md).

Queued repair requests whose plan has finished or lost its owner are settled without replaying old approvals, so they cannot indefinitely block otherwise eligible source work. Overview and Management update automatically while visible. Management exposes plan gates, confirms manual diagnostic status checks, separates old counters from queued work, and provides Copy details for troubleshooting panels.

In that release, the loader reloaded the extension after detecting a replacement and reopened Explorer if it had been open. Native runtime activation was tracked separately. Dismissing notices preserved accepted work and connection permissions. The first transition required VS Code to activate the new loader.

Indexing recovery now belongs to the native service: accepted search/detail settings finish without the editor, temporary source/storage failures wait for restored conditions, and worker/helper retry budgets survive service restarts. Version 1.5.7 corrects a completed-bootstrap marker that repeatedly requested recovery, resumes outstanding source work after successful recovery, and prevents source hints from replenishing repeated failure budgets. Pause, Cancel, manual updates, custom models and guarded cleanup remain authoritative. Management can open/copy/save a captured diagnostic report and export the full retained service log ring. Verified completed installations reopen quietly without repeating terminal installation or runtime cleanup.

Management separates current work from published evidence. Captured files, newly extracted payloads, publications, phase time and last advancement remain distinct; unknown totals stay unknown. Each Management section has its own tab; inactive sections are unmounted, and project selection persists across tabs. Existing Management URLs open the corresponding tab. In 1.6.4, removal preserves source files and automatically deletes AIRK index data and saved project settings after owned workers drain. Only opaque identifiers and a removal timestamp remain in native history; incomplete cleanup resumes automatically.

**Published 1.5.4:** Installer upgrades stop verified previous AIRK processes, including older versions and Windows clients holding the launcher open. Existing watcher metadata migrates at service startup; shutdown ownership checks read saved metadata without migration and preserve the actual failure cause. See the [1.5.4 development record](docs/releases/release-1.5.4.md). Earlier candidate and validation records retain their original scope. This release also carries the previously unpublished 1.5.3 semantic preparation fix, Semantic/Hybrid search controls, missing-source project removal and bounded watcher directory diagnostics.

Historical 1.4.4 release: the GitHub release verifier now follows the same macOS app-bundle layout as native packaging and signing. A narrowly pinned release-tool repair reuses the already-tested 1.4.4 binaries; its original source and CI identity remain unchanged. See the [release record](docs/releases/release-1.4.4.md).

1.4.4 corrects Unix cleanup after a child exits naturally. Cleanup confirms that the owned child has exited and its process group has drained before releasing it; transient native errors remain bounded by the existing deadline.

1.4.4 also creates staged Windows runtime directories with explicit current-user ownership and owner-only access, including nested payload directories, so elevated installations satisfy the same strict ownership checks. Installed macOS runtime validation, self-test and retirement read the complete app payload from its outer root. Cold service starts coordinate registration-metadata setup before source watching.

1.4.4 corrects a fixed WAL limit that could block indexing and repeatedly fail recovery despite free disk space. WAL and shared-memory allowances now scale with admitted database capacity; retained reads and pending replay inputs are preserved. SQLite growth admission includes uncheckpointed pages. See the [storage-recovery release record](docs/releases/release-1.4.4.md). This source fix still requires installation and recovery verification in affected workspaces.

1.4.2 scales Balanced admission to one quarter of detected RAM (2–32 GiB), protects capacity for up to four project query workers, and raises Balanced source pacing to 64 MiB/s per job within a 256 MiB/s shared ceiling. Native watching supports 8,192 directories per project and 32,768 shared, with bounded incremental traversal and specific limit diagnostics. Existing manual resource overrides and storage quotas are preserved. These are admission policies, not hard OS memory or disk-I/O limits.

Installation and upgrades now display a VS Code progress notification with the current stage: version and payload checks, staging, native activation, agent connection updates, workspace setup and cleanup. Progress uses actual stages without an invented percentage. On Windows and Linux, an admitted upgrade hard-stops verified preceding AIRK processes and disconnects their clients; success and failure remain explicit. VS Code owns the earlier VSIX installation UI, before AIRK can activate.

Successful runtime activation finishes quietly. The active AIRK loader handles later detected extension replacements automatically; external coding-agent sessions may need their own restart to load the new tool connection. Connection or cleanup issues produce a specific warning and details instead of a clean success message.

For 1.8.14, trusted startup and **Install or Repair CLI** migrate recognized owned project-local Codex, Claude Code and VS Code/Copilot Chat connections to the native HTTPS endpoint, preserving complete original authority, other servers, disabled state and tool policies. Successful installation then requires verified native removal of old launcher images, their processes and eligible approved superseded runtime executables, including skipped-release and later modern-to-modern updates. Unsupported clients, unproven/custom declarations, conflicts, unsafe files, unsaved edits and blocked cleanup remain incomplete. Restart external agents to load the new connection; a saved file alone does not prove reconnection.

At this checkpoint the published stable release was **1.7.6** (see its [release record](docs/releases/release-1.7.6.md)); the previous release, 1.7.3, is described in [its record](docs/releases/release-1.7.3.md). The earlier 1.5.0 candidate superseded 1.4.4; its [release notes](docs/releases/release-1.5.0.md) retain their original validation scope.

Successful CLI installation removes obsolete extension-managed terminal executable copies and eligible approved nonselected runtime payloads regardless of version, after activation and complete known-client configuration migration. It preserves the selected runtime, sources, indexes and settings. In that release, locked files left cleanup pending until old clients disconnected and the installation resumed. Close old terminal sessions completely; **Developer: Reload Window** can preserve their environment.

Trusted VSIX activation can install the approved native runtime and terminal integration; `airk.cli.autoInstall: false` disables automatic installation. Opening a folder does not create an index or grant evidence access. Use **Indexes > Index library** to review sources, storage and watching, then create the index. In **Search scope**, select the indexes or index sets to search and apply the selection. Saved watching, pause and manual-update preferences govern existing work; explicit Stop remains authoritative. Upgrade preserves existing saved evidence and settings rather than requesting a fresh reindex as migration proof. Agent connection is a separate scoped action. See [reviewed setup](docs/product/setup/service-project-setup.md); earlier automatic-folder behavior remains in the dated release records.

The [Windows build and editor harness](docs/development/windows-local-build.md) uses the verified single-image runtime and reviewed native authority. Runtime pairs remain authentic predecessor fixtures. An approved development stage can be exercised before creating a VSIX; final artifact acceptance remains separate.

AIRK indexes local code and documents and serves bounded, cited evidence to coding agents through read-only MCP tools. It preserves original document locations and exact indexed revision identities. It provides native syntax facts and candidate relationships without claiming complete language understanding or resolved references. Original files remain outside derived storage.


</details>

## Native service ownership

A per-user service owns loopback HTTP ingress, registration, durable work and resource policy. It is the only resident AIRK process: project owners, cleanup owners and the source watcher run inside it, and an owner that does not drain by its deadline is quarantined (its project reports a stuck owner and the other projects keep running) until an explicit service restart. Its asynchronous adapter routes canonical evidence reads to those in-process project owners; source scanning runs outside the serialized metadata actor.

The native payload contains matching service and CLI executables and their dependency notices. Replacing a 1.9.x installation keeps its verified program location. Approve source folders again to build fresh indexes in separate storage. The installer stops the verified predecessor before starting the new service.

The Mac layout keeps the service and matching client in its verified app payload, with a macOS 13.3 deployment target and direct managed service startup. See the [current signing contract](docs/development/native-signing.md) and [native installation](docs/product/setup/service-installation.md). Signing, lifecycle and installed-platform qualification remain separate from portable ownership/package checks.

Each project has a canonical source, separate data root, collection name and opaque service binding. Registration reserves disjoint storage before creating it. Sources cannot overlap registered data, runtime state, control or bound logs. In-process native owners handle indexing and source watching. Automatic watching explicitly continues after editor windows close. Login startup is an explicit native installation/lifecycle choice on supported platforms. Portable setup registers neither login startup nor PATH; macOS login registration remains unavailable.

## Historical 1.4 namespace transition

The following clean-break and automatic-folder behavior describes the historical
1.4 transition, not current setup or instructions to discard existing state.
For the inherited setup behavior during 1.8.14 implementation, follow [reviewed setup](docs/product/setup/service-project-setup.md).

The [native management clients](docs/architecture/service/service-native-management.md) provide direct settings reads, bounded exports and guarded project changes. Shared quota updates reject stale policies.

1.4 is a clean break. It does not read, convert or share live 1.3 indexes, journals, jobs or revision tokens. Old state and agent configurations remain for explicit review. Fresh indexing requires additional disk space. Known older workers can still compete for resources; review and stop their owned registrations separately.

Use **AIRK: Open Admin** to review folders and indexes. Open **Diagnostics** to see jobs, logs and service controls.

## Current native management

Removing a folder from the library requires review and preserves both the source and the stored index. A separate purge deletes the removed folder's index and usage counts. See [folder removal](docs/product/setup/service-project-retirement.md).

## Native CLI

These examples use an installed AIRK, its default shortcut `rk`, and a folder named `project-a` that you have added in Admin. For the portable ZIP, open AIRK with `./rk open` on Unix or `.\rk.cmd open` on Windows, then use Admin and Workbench to manage and search your folders.

```console
rk folder list
rk index refresh --in project-a
rk index status --in project-a --json
rk search "configuration" --in project-a
```

`index refresh` returns the accepted job. `index status` reports the publication, readiness and typed errors through the same owner operation Admin uses. The CLI saves the request key before submitting a job so you can check the outcome if the reply is lost. See the [CLI guide](docs/cli.md), [CLI reference](docs/cli-reference.md) and [request recovery](docs/architecture/service/service-client-adapters.md).

## Indexed evidence and response size

The [MCP tool catalog](docs/product/interfaces/mcp.md) explains the six scoped tools, including how to resume a bounded read. From the CLI, use `airk verify <reference>` to check the freshness of a citation.

Storage uses independent collection ownership, admitted publication/replacement space, bounded readers and conservative recovery. Scoped repair preserves original sources and reports partial failures. See [publication](docs/architecture/service/service-publication.md), [storage ownership](docs/architecture/service/service-storage-ownership.md) and [maintenance plans](docs/architecture/service/service-maintenance.md).

## Development and records

[Build tooling](scripts/README.md) documents native producers and verification. Generated artifacts stay outside the tracked source checkout.

Developer references include the [MCP developer guide](docs/product/interfaces/mcp-developer-guide.md) and the [CLI developer guide](docs/product/interfaces/cli-developer-guide.md). Use `rk mcp tools` for the agent catalog and `rk mcp describe <tool>` for one tool's schema.

Read [CONTRIBUTING.md](CONTRIBUTING.md), [architecture and dependency boundaries](docs/architecture/airk-architecture.md) and the [documentation index](docs/README.md). For scoped Clippy, persistent targets and timed local iteration, follow the [local Rust workflow](CONTRIBUTING.md#local-rust-iteration). The runtime builder stages a matched native service and client. Each release VSIX carries the matching platform installer. Formatting, Clippy, workspace tests, repository checks and exact artifact verification remain release gates. Installed-platform evidence is recorded separately from development fixtures. AIRK 1.8.7 shipped a CI update that separates builds from validation, reuses verified payloads from the same run and adds bounded Darwin failure diagnostics. The release build passed the Intel cold-client checks. The original intermittent failure remains undiagnosed. [CI history](docs/development/ci-and-builds.md#native-build-reuse-and-darwin-failure-diagnostics)

The [1.3.2](docs/releases/release-1.3.2.md), [1.3.1](docs/releases/release-1.3.1.md), [1.3.0](docs/releases/release-1.3.0.md) and earlier release notes are historical records. Their direct-helper/window-scheduler instructions do not describe 1.4 defaults. Existing public releases are separate from this source candidate; publication requires successful exact-main CI and the release workflows.

Arbiter research credits include [CoSQA (Huang et al., 2021)](https://aclanthology.org/2021.acl-long.442/), [CodeSearchNet (Husain et al., 2019)](https://arxiv.org/abs/1909.09436), ContextBench, [TechQA (Castelli et al., 2020)](https://aclanthology.org/2020.acl-main.117/), QASPER, HotpotQA and Requests contributors. The [Arbiter README](docs/history/campaigns/arbiter/README.md) records full authors, separate code/data terms and historical versus candidate use; [research notices](docs/history/campaigns/arbiter/ARBITER-RESEARCH-NOTICES.md) preserve the original attribution for that research. No raw research corpus is bundled, and acknowledgement of a candidate dataset does not assert training admission or qualified models.

AIRK is [Apache-2.0 licensed](LICENSE). Preserve [NOTICE](NOTICE), [third-party notices](THIRD_PARTY_NOTICES.md), original SPDX headers and dependency license bundles. Commits use the authorized human contributor's DCO sign-off.

## Notes

1. To try AIRK in the VS Code Agents window, see [Using AIRK in the VS Code Agents window](docs/agents-window.md).
