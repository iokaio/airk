# AIRK: Local Search for Coding Agents

> **AI agents:** read [docs/ai/README.md](docs/ai/README.md) first. It says what AIRK is, how it works, and which documents are current or historical. [llms.txt](llms.txt) lists the same entry points.

**Documentation.** The [documentation hub](docs/README.md) maps every folder under `docs/` and says where to start as a user, reviewer, architect, developer, QA engineer or technical writer. The [project history](docs/HISTORY.md) lists each effort and release in order.

AIRK (Artifact Indexing and Retrieval Kernel) builds a searchable index of your code and documents on your own machine. You, your coding agents and the AIRK Workbench use it to find definitions, uses, passages and document facts. Each result keeps its source location and indexed revision. Indexing, search and scoring run locally with bundled models, so AIRK needs no cloud service or API key.

**Current source version: 1.9.0.** See the release notes for publication status and installed qualification. [1.9.0 release notes](docs/releases/release-1.9.0.md) · [Release notes index](docs/releases/README.md)

AIRK 1.8.7 was published on 2 November 2026. [1.8.7 publication record](docs/releases/release-1.8.7.md#publication-2026-11-02)

## What AIRK includes

- **The AIRK service and the `airk` CLI.** One per-user service, `airksvc`, owns indexing, storage and reads. It runs in the background and is the only AIRK process that stays resident. Its SQLite registry uses write-ahead logging (WAL), so writes can commit alongside saved readers. The `airk` command-line client, installed with the default shortcut `rk`, covers indexing, search, scope, records, scoring, agent setup and the Workbench. [CLI guide](docs/cli.md) · [CLI reference](docs/cli-reference.md) · [Running AIRK headless](docs/headless-cli.md) · [Process ownership](docs/architecture/process-model.md)
- **Admin and Workbench in the browser.** `airk open` opens the Admin pages: Overview, Index library, Activity, Agents, Storage, Recovery, Service, Logs, Usage, Records, Scoring, Search and Help. `airk workbench --web` opens the browser Workbench for the current project. Both are served only on the loopback address.
- **The Workbench console.** `airk workbench` with no subcommand opens the Workbench in the terminal. One-shot subcommands such as `airk workbench preview` and `airk workbench send` run the same steps from a script.
- **The VS Code extension (optional).** The extension adds the Workbench and Management views to VS Code 1.140 or later. Install AIRK Service first. Use the **Dark** switch at the right of the AIRK title bar to choose Dark or Light. Dark is the default. VS Code views share the user setting, and the browser remembers its own choice.
- **MCP tools for coding agents.** Claude Code, Codex and GitHub Copilot in VS Code connect to the service over MCP and read the indexes you assign. See [Connect a coding agent](#connect-a-coding-agent).

## AIRK Workbench

The Workbench is where you check agent work against evidence. It has four starting points, one for each role:

- **Architect.** Find which behavior governs when a contract and its implementation disagree. Record a recommendation that names the owner who must decide.
- **Developer.** Find the definition behind a field, even in a workbook outside the repository. Send the selected evidence to an agent, then review the patch with any remaining consumer check named.
- **QA.** Compare an agent's report with what was actually observed on a build. Hold sign-off until a receipt covers the case, then accept that case.
- **Writer.** Check which sentence the sources support. Accept wording with a citation for that claim.

Searching, indexing, editing evidence and reopening a record start no agent. An agent runs only when you click Send. Workbench then launches the one agent CLI you selected under its normal signed-in profile: Claude Code, Codex, GitHub Copilot, Grok or Antigravity. It starts sub-agents only while **Allow sub-agents** is on. Before you send, Workbench shows the destination and the exact evidence that will travel, with secrets filtered out. AIRK writes nothing to your workspace. The agent's permission level decides what it can change. Full access is the default after you acknowledge the risk. Choose Auto, Ask before editing or Read-only where the client supports them. Grok and Antigravity offer Full access only.

When an agent asks about folder trust, a permission or sign-in, or stops with a reason, Workbench shows you the agent's own message. It relays only the option you pick and never answers for you. Each turn gets its own AIRK tool connection, limited to the indexes approved for that turn, and the turn's trail records every AIRK tool call. The trail also lists file changes observed in the turn's write folder and discloses incomplete coverage.

[Four ways to review agent work](docs/campaigns/workbench-v2/design-recommendations-v2.md) · [Workbench decisions](docs/campaigns/workbench-v2/decisions.md) · [Known issues](docs/campaigns/workbench-v2/known-issues.md)

## Install

1. Install the AIRK service. Windows has a Setup installer and Linux has its own installer. The release workflow signs and notarizes macOS installers for Apple silicon and Intel. Portable archives are available for each platform. Setup offers `rk` as a shortcut for `airk`. [Installation](docs/product/setup/service-installation.md) · [Run commands with rk](docs/cli.md#run-commands-with-rk)
2. To install the optional VS Code extension manually, download the universal VSIX. In VS Code, open **Extensions → … → Install from VSIX…** and choose the file. [AIRK downloads](https://airk.ioka.io/)
3. Create an index. Use **Index library** in Admin (`airk open --page index-library`) or `airk library setup`. Opening a folder does not index it.
4. Open the Workbench with `airk workbench`, `airk workbench --web` or **AIRK: Open Workbench** in VS Code.
5. Connect a coding agent, as described below.

Windows Setup upgrades a current-format installation in place and keeps its indexes. AIRK converts a supported 1.8.x registry to WAL once on first start. Older builds cannot open the converted registry. Windows uninstall keeps indexes and settings unless you choose **Remove everything**; silent uninstall keeps them too. A later setup under the same account can reuse the kept data at its original locations or start fresh at separate locations. [Keep indexes when uninstalling](docs/product/setup/service-installation.md#keep-indexes-and-settings-when-uninstalling-on-windows)

## Connect a coding agent

Agents connect to the service at `http://127.0.0.1:<port>/mcp` over plain HTTP, with no token and no certificate step. AIRK ignores any `Authorization` header. Because there is no token, any local process that can reach that endpoint can read the indexes this installation serves.

- `rk agents endpoint` prints the URL. Regenerate a client's entry if the service port changes.
- `rk agents connect --client claude|codex|vscode` writes the client's MCP entry. The Admin **Agents** page offers the same connection.
- `rk --output json agents manual --client codex --project-folder "<absolute project folder>"` prints the exact file and entry for manual setup. Replace `codex` with `claude` or `vscode` for those clients.
- An agent does not choose its own scope. Its calls read the scope configured in its entry, or else the workspace default for the folder its client has open. `rk scope defaults` lists the saved defaults.

[Agent setup](docs/product/setup/agent-integration.md)

**Agent tools in 1.9.** The agent-facing catalog has six tools. [Agent tool contract](crates/airk-core/src/agent_assist/CONTRACT.md)

| Tool | What it does |
| --- | --- |
| `find_code` | Finds a definition, its uses or a text passage in the connected index. |
| `related_code` | Takes a symbol, a path or a proposed change and returns relevant locations for the change or a trace. |
| `read_document` | Returns indexed Word, Excel and PDF text with original locators such as page, sheet and cell, or paragraph. |
| `airk_help` | Answers questions about AIRK from the bundled help. |
| `trail_query` | Reads the Workbench trail. |
| `read_work` | Reads saved Workbench records. Over the tokenless agent connection it returns titles only by default. |

Locations that `find_code` and `related_code` return are checked against the file itself. AIRK keeps no change history, so use Git to see what changed.

**Hooks.** Connecting Claude Code, Codex or GitHub Copilot also tries to install user-level hooks. In Workbench, hooks only record activity. They add nothing to the agent's prompt and exit silently. The session map, covering tests and related locations remain available as tools that you turn on in settings.

- `rk agents hooks status --client codex` shows the hook file, the installed command and each event's status. Use `claude` or `copilot` for those clients.
- AIRK can create a missing hook file. An existing ordinary profile needs a manual edit: follow the [manual setup, repair and removal steps](crates/airk-core/src/agent_assist/CONTRACT.md#manual-hook-setup-repair-and-removal).
- In Codex, open `/hooks` to review and trust new or changed entries.

## Bundled models and scoring

The service bundles two models and runs them offline. MiniLM builds the semantic index used for retrieval. gte-reranker-modernbert-base reranks Search results and selects suggested Screen context. Both scoring settings are on by default, and each can be turned off on its own with `airk scoring off` or `airk scoring off --screen-context`. `airk scoring status` shows the model, its verification and CPU scoring readiness.

Indexing and scoring run on the CPU on every platform. The service embeds MiniLM for retrieval and gte for scoring. Nothing else needs to be installed. AIRK re-ranks up to the top 10 results within 6 seconds, or 12 seconds when any result is long. The same limits apply to Screen context. If a query and passage exceed the model's 512-token input, AIRK scores the leading passage tokens that fit and reports the shortened span. At the deadline, AIRK keeps the scores for the consecutive leading candidates that finished, reports how many scored, and keeps the rest in ordinary order. If scoring cannot run at all, AIRK gives the reason and returns ordinary Search order or the unscored Screen context selection. Reranked results can vary with the query and the indexed content. [Scoring contract](docs/campaigns/workbench-v2/scoring-contract.md)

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

**Configurable concurrent evidence requests.** Service → **Concurrent requests…** selects **4, 8, 16, 32 or 64**, default **16**, with one additional status/control slot. MCP admission, independent native channels and project workers use the same setting. Changes apply to subsequent requests without restarting agents; accepted work drains when capacity decreases. Finite queues, source scope, revision identity and typed retry receipts remain authoritative.

**Complete evidence across interfaces.** CLI and Workbench retain the MCP handlers' full results: provenance, readiness, coverage, continuations and retry details. Workbench exposes filters, exact/suffix/contains matching, count/file summaries and conditional/continuity inputs. **Complete response** and full JSON/Markdown exports retain the result even when cited cards are shown; selected-evidence exports identify their subset. Status and diagnostics report configured capacity, including inside completed plan steps. See the [1.8.7 behavior and validation](docs/releases/release-1.8.7.md).

- **Find useful context:** search code and documents together, then narrow the scope to a file, folder or named definition.
- **Inspect the evidence:** open cited sources, read surrounding context and keep source locations and indexed revisions with your results.
- **Keep retrieval local:** indexing, lexical and semantic search run on your machine with bundled models. AIRK needs no cloud service or API key.

Open **AIRK: Open Workbench** to search from the main editor panel, inspect cited sources and choose which evidence to send with an agent turn. Use **AIRK: Open Management** for indexes, jobs, service health and agent connections. Help provides release guides before you select a project.

## Try AIRK

1. Install [AIRK Service](docs/product/setup/service-installation.md), then optionally install the extension from the [Visual Studio Marketplace](https://marketplace.visualstudio.com/items?itemName=iokaio.airk), or use an identified candidate VSIX when testing unreleased changes. The extension contains no service runtime; VS Code 1.140+ is required for the editor client.
2. **Create an index and choose what to search.** Open a trusted folder, then use **Indexes > Index library** to review source, storage and watching choices and create the index. In **Search scope**, check the indexes or index sets you want and apply the selection. Opening a folder alone does not register or index it. Activity and index details show progress, readiness and skipped or failed work.
3. Run **AIRK: Open Workbench**. Search for a term from your project, inspect a cited result and open its source.
4. To connect an agent, use **AIRK: Connect and Repair Agents** or run `airk agents connect --client claude` from the project folder. Use `codex` or `vscode` for those clients. Verify the connection with a scoped read.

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

Overview and Management now lead with published files, text chunks, vectors and semantic file coverage. Current work appears separately with counters appropriate to source indexing, semantic batches or cleanup. The display updates automatically; starting another attempt does not replace saved index counts with zeros.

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

The current published stable release is **1.7.6** (see its [release record](docs/releases/release-1.7.6.md)); the previous release, 1.7.3, is described in [its record](docs/releases/release-1.7.3.md). The earlier 1.5.0 candidate superseded 1.4.4; its [release notes](docs/releases/release-1.5.0.md) retain their original validation scope.

Successful CLI installation removes obsolete extension-managed terminal executable copies and eligible approved nonselected runtime payloads regardless of version, after activation and complete known-client configuration migration. It preserves the selected runtime, sources, indexes and settings. In that release, locked files left cleanup pending until old clients disconnected and the installation resumed. Close old terminal sessions completely; **Developer: Reload Window** can preserve their environment.

Trusted VSIX activation can install the approved native runtime and terminal integration; `airk.cli.autoInstall: false` disables automatic installation. Opening a folder does not create an index or grant evidence access. Use **Indexes > Index library** to review sources, storage and watching, then create the index. In **Search scope**, select the indexes or index sets to search and apply the selection. Saved watching, pause and manual-update preferences govern existing work; explicit Stop remains authoritative. Upgrade preserves existing saved evidence and settings rather than requesting a fresh reindex as migration proof. Agent connection is a separate scoped action. See [reviewed setup](docs/product/setup/service-project-setup.md); earlier automatic-folder behavior remains in the dated release records.

The [Windows build and editor harness](docs/development/windows-local-build.md) uses the verified single-image runtime and reviewed native authority. Runtime pairs remain authentic predecessor fixtures. An approved development stage can be exercised before creating a VSIX; final artifact acceptance remains separate.

AIRK indexes local code and documents and serves bounded, cited evidence to coding agents through read-only MCP tools. It preserves original document locations and exact indexed revision identities. It provides native syntax facts and candidate relationships without claiming complete language understanding or resolved references. Original files remain outside derived storage.


</details>

## Native service ownership

A per-user service owns loopback HTTP ingress, registration, durable work and resource policy. It is the only resident AIRK process: project owners, cleanup owners and the source watcher run inside it, and an owner that does not drain by its deadline is quarantined (its project reports a stuck owner and the other projects keep running) until an explicit service restart. Its asynchronous adapter routes canonical evidence reads to those in-process project owners; source scanning and inference do not execute in the serialized metadata actor. The service owns shared in-process inference with bounded admission and truthful completion barriers.

The split native payload contains matching `airksvc` and `airk` images and both model publishers’ notices. The service embeds the MiniLM and gte checkpoints and runs retrieval and scoring offline with Candle on the CPU. After upgrading, open Management and reindex any index containing vectors from the previous engine. The client is a separate executable. MCP clients connect directly over HTTP; inference has no separate `airk-embed` process. Since 1.8.22 the temporary processes are one window helper per VS Code window (`airk session` after the split), CLI and installer one-shots, at most one isolated PDF parser child and a user-opened `tools shell`. Windows, Linux and both Mac architectures are targets; final native, model and installed-platform qualification of the 1.9.0 candidate remains separately recorded. Earlier runtime-pair evidence retains its original version and scope.

The Mac layout keeps the service and matching client in its verified app payload, with a macOS 13.3 deployment target and direct managed service startup. Static inference and model license notices remain in the distribution. See the [current signing contract](docs/development/native-signing.md) and [native installation](docs/product/setup/service-installation.md). Signing, lifecycle and installed-platform qualification remain separate from portable ownership/package checks.

Each project has a canonical source, separate data root, collection name and opaque service binding. Registration reserves disjoint storage before creating it. Sources cannot overlap registered data, runtime state, control or bound logs. In-process native owners handle indexing and source watching. Automatic watching explicitly continues after editor windows close. Login startup is an explicit native installation/lifecycle choice on supported platforms. Portable setup registers neither login startup nor PATH; macOS login registration remains unavailable.

## Historical 1.4 namespace transition

The following clean-break and automatic-folder behavior describes the historical
1.4 transition, not current setup or instructions to discard existing state.
For the inherited setup behavior during 1.8.14 implementation, follow [reviewed setup](docs/product/setup/service-project-setup.md).

The [native management clients](docs/architecture/service/service-native-management.md) provide direct usage/settings reads, bounded exports and guarded project changes. Usage & Savings waits for native completion; imports bind the reviewed input bytes, and shared quota updates reject stale policies.

1.4 is a clean break. It does not read, convert or share live 1.3 indexes, journals, jobs or revision tokens. Old state and agent configurations remain for explicit review. Fresh indexing requires additional disk space. Known older workers can still compete for resources; review and stop their owned registrations separately.

Use **AIRK: Manage Indexes and Sources** to review the project and its index. **AIRK: Manage Jobs and Logs** shows indexing work. **AIRK: Manage Service and Recovery** opens service controls.

## Current native management

Native project retirement is reviewed and preserves source files. Permanent exclusions keep their stable owner after retirement; review a distinct new index setup when a new independent index is intended. Reopening folders grants no authority. See [project retirement](docs/product/setup/service-project-retirement.md), [permanent exclusions](docs/product/indexing/source-policy.md) and [reviewed setup](docs/product/setup/service-project-setup.md).

Native project settings can reset scan-limit overrides to automatic limits. Native quotas apply to manual and automatic work; retired editor timer/soft-budget settings no longer appear. Workspace tree actions use the clicked project, and native usage counts performed source, semantic and replacement work independently of job acceptance.

The MCP provider advertises only reviewed bindings. **Connect Coding Agent** creates native HTTP configurations for the supported Codex, Claude Code and VS Code/Copilot Chat adapters while preserving unrelated client settings. Historical launcher and split Retrieval/Explorer entries require exact native ownership and complete original-scope migration before obsolete-executable cleanup. Unproven configurations remain incomplete; the [legacy transition record](docs/architecture/service/service-legacy-transition.md) retains its historical behavior. Saving configuration is separate from actual client reconnection and native HTTP verification.

The console separately reviews old login startup and offers ownership-verified removal with its own approval and resumable receipts. Review never executes the old command. Startup removal preserves sources, settings and indexes; candidate process matches do not authorize stopping unrelated workers. A separate [offline CLI preview and deletion](docs/architecture/service/service-legacy-transition.md) retires owner-verified 1.3 derived files while preserving sources, settings and usage history. Mac loaded-registration proof is implemented; actual native removal qualification remains pending.

Approved managed payloads can remain read-only. In 1.8.14, clients use HTTPS and the provider retains control of its payload and direct service lifecycle; no client launcher is copied. Separately signed copied launcher images belong only to historical predecessor payloads. Development test evidence and remaining gates are recorded in [cutover qualification](docs/history/service-cutover-qualification.md).

## Native CLI

Install/select an independently approved matching service/client payload using the [installation contract](docs/product/setup/service-installation.md). A manifest's own checksum is not executable approval. The CLI uses the verified service control owner; MCP clients use HTTP. `airksvc` is the service and `airk` is the canonical CLI executable. User examples use the default `rk` shortcut. Substitute the selected alias recorded in `airkctl-aliases.txt`: unattended setup uses the first available `rk`, `rk1`, `rk2`, and so on; interactive setup offers a custom name or no alias. Use `airk` if you chose no alias. Run `airk service start` to start the service. `airk` finds the installation from its install record; neither executable edits `PATH`. Portable setup uses `./rk service setup --portable --program <absolute runtime folder>` on macOS/Linux or `.\rk.cmd service setup --portable --program <absolute runtime folder>` on Windows; recovery uses `service setup --resume <absolute original private request>`. The commands below assume `rk` is on PATH; use `.\rk.cmd` from a portable Windows package root or `./rk` from a portable macOS/Linux package root. They also assume an already reviewed Index mapping; `init` does not create one from a folder. For guided first use, see [standalone onboarding](docs/product/setup/agent-integration.md#standalone-onboarding-without-vs-code).

```console
airk
rk --root <source> --data-dir <data> --collection project-a init
rk --root <source> --data-dir <data> --collection project-a index
rk --root <source> --data-dir <data> --collection project-a tools call airk_status
rk agents connect --client codex
```

`init` acknowledges an existing reviewed Index mapping; it does not register an unreviewed folder or create storage. `index` reports durable job acceptance; completion and semantic readiness are separate. CLI requests save their exact key before submission and support explicit recovery after a lost acknowledgment. Read aliases and `tools shell` share native authority checks and canonical read handlers. A saved opaque binding supports retained reads when sources are unavailable. Missing or incompatible service state fails explicitly; there is no local-store fallback.

The old window scheduler and public direct-store maintenance commands are retired. Full rebuilds require a guarded native preview and separate approval. Advanced native management is available through bounded typed metadata RPC (`rk service rpc`). See [client adapters and request recovery](docs/architecture/service/service-client-adapters.md) and [project setup](docs/product/setup/service-project-setup.md).

## Indexed evidence and response size

The agent catalog offers `find_code`, `related_code`, `airk_help`, `trail_query`, `read_work` and `read_document`. Use `airk_help` for version-matched Workbench guidance, CLI commands and tool schemas. Native diagnostics report jobs, queues, watcher status and sampled waits.

`airk_status` includes a runtime JSON bundle for the MCP frontend, index worker and native service: compiled versions, process identities, executable/payload hashes and available build receipt metadata. Missing observations remain explicit; see the [MCP contract](docs/product/interfaces/mcp.md).

Native reads provide bounded file discovery, outlines, symbols, code/document facts, imports, references, relationships, search, reads, context and capabilities. **Terse is the default.** It sends the exact token once, uses shared source bindings and `items`, and avoids repeated static diagnostics. Full mode supplies detailed provenance, coverage and readiness for audits or surprising results; agents can request it per call. Compact navigation uses names, kinds, lines and signatures. Syntax call targets remain labeled candidates.

Results describe indexed evidence. AIRK keeps no change history (retired 29 November 2026, [plan step 7.5](docs/history/campaigns/arbiter/back-to-rust.md#retiring-retained-change-history-75)): `find_code` and `related_code` check each location against the file itself, and index readiness alone is never proof that a file is unchanged. Reads retain usable prior generations during publication or disclose a finite retry hint. See [response modes](docs/product/interfaces/mcp-response-modes.md) and the [MCP contract](docs/product/interfaces/mcp.md).

Storage uses independent collection ownership, admitted publication/replacement space, bounded readers and conservative recovery. DiskANN is the selected disk-backed vector engine; bootstrap lexical/retained-snapshot adapters are not a substitute for that engine. Scoped repair preserves original sources and reports partial failures. See [publication](docs/architecture/service/service-publication.md), [storage ownership](docs/architecture/service/service-storage-ownership.md) and [maintenance plans](docs/architecture/service/service-maintenance.md).

## Local Workbench scoring

Workbench ranks retrieved passages and selects suggested Screen context locally. Reranking results may vary with the query, indexed content, and scoring model. Use `airk scoring off` to disable Search reranking or `airk scoring off --screen-context` to disable context scoring. If scoring misses its deadline or cannot run, Workbench explains why it used ordinary order or the unscored selection. [Workbench scoring contract](docs/campaigns/workbench-v2/scoring-contract.md)

## Development and records

[Build tooling](scripts/README.md) documents native producers and verification. [Workbench scoring](scripts/workbench-scoring/README.md) documents the embedded scorer’s catalog and qualification. Model weights and generated artifacts are external to the source checkout.

Developer references: [every MCP tool: purpose, contracts and examples](docs/product/interfaces/mcp-developer-guide.md) and [every CLI command: behavior and implementation](docs/product/interfaces/cli-developer-guide.md). Current CLI `tools list/help/call/shell` and the local HTTP API share the Rust-owned unified catalog. Read `rk tools list --json` for the actual complete schemas and supported operations.

Read [CONTRIBUTING.md](CONTRIBUTING.md), [architecture and dependency boundaries](docs/architecture/architecture.md) and the [documentation index](docs/README.md). For scoped Clippy, persistent targets and timed local iteration, follow the [local Rust workflow](CONTRIBUTING.md#local-rust-iteration). The runtime builder stages a matched native service and client. The service contains both models. The universal UI-only VSIX is packaged separately. Formatting, Clippy, workspace tests, repository checks and exact artifact verification remain release gates. Installed-platform evidence is recorded separately from development fixtures. AIRK 1.8.7 shipped a CI update that separates builds from validation, reuses verified payloads from the same run and adds bounded Darwin failure diagnostics. The release build passed the Intel cold-client checks. The original intermittent failure remains undiagnosed. [CI history](docs/development/ci-and-builds.md#native-build-reuse-and-darwin-failure-diagnostics)

Workbench scoring and indexing run on the CPU on every platform. Both models are built into the service as FP16 weights and run at FP32 with candle. MiniLM produces 384-dimensional vectors for retrieval, and gte scores Workbench candidates. After upgrading an index that contains vectors from the previous engine, open Management and choose **Reindex**. [Semantic index optimization](docs/product/indexing/semantic-index-optimization.md)

The [1.3.2](docs/releases/release-1.3.2.md), [1.3.1](docs/releases/release-1.3.1.md), [1.3.0](docs/releases/release-1.3.0.md) and earlier release notes are historical records. Their direct-helper/window-scheduler instructions do not describe 1.4 defaults. Existing public releases are separate from this source candidate; publication requires successful exact-main CI and the release workflows.

Arbiter research credits include [CoSQA (Huang et al., 2021)](https://aclanthology.org/2021.acl-long.442/), [CodeSearchNet (Husain et al., 2019)](https://arxiv.org/abs/1909.09436), ContextBench, [TechQA (Castelli et al., 2020)](https://aclanthology.org/2020.acl-main.117/), QASPER, HotpotQA and Requests contributors. The [Arbiter README](docs/history/campaigns/arbiter/README.md) records full authors, separate code/data terms and historical versus candidate use; [research notices](docs/history/campaigns/arbiter/ARBITER-RESEARCH-NOTICES.md) preserve the original attribution for that research. No raw research corpus is bundled, and acknowledgement of a candidate dataset does not assert training admission or qualified models.

AIRK is [Apache-2.0 licensed](LICENSE). Preserve [NOTICE](NOTICE), [third-party notices](THIRD_PARTY_NOTICES.md), original SPDX headers and dependency license bundles. Commits use the authorized human contributor's DCO sign-off.
