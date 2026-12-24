# AIRK 1.9.0

**Status: Published on 13 December 2026.** [Publication record](#publication-2026-12-13) · [Release gate](../development/testing/integrated-suite.md#11-release-gate-for-190)

| Item | Value |
| --- | --- |
| Version | 1.9.0 |
| Published source commit | main `fbc68cdb38cbf6c0036a3b43690211f4460dffe3`, tag [`v1.9.0`](https://github.com/iokaio/airk/releases/tag/v1.9.0) |
| Installed gate candidate | 1.8.229 on Windows x64 |
| Installed 1.8.229 gate result | **Pending.** Coordinator records the verdict and receipt. |

AIRK 1.9 introduces AIRK Workbench. Workbench is where you check an agent's work against indexed evidence, in the browser, in VS Code and in the terminal. AIRK still indexes and searches on your own machine. The bundled scorer now ranks results offline as well.

## Publication (2026-12-13)

| Step | Result |
| --- | --- |
| Source | Main `fbc68cdb38cbf6c0036a3b43690211f4460dffe3`, after [#85](https://github.com/iokaio/airk/pull/85) (1.9.0), [#86](https://github.com/iokaio/airk/pull/86) (listing), [#87](https://github.com/iokaio/airk/pull/87) (release canary, decision 106), [#88](https://github.com/iokaio/airk/pull/88) (no container build, decision 107), [#89](https://github.com/iokaio/airk/pull/89) (no speed limit in the scorer self-test, decision 108) and [#90](https://github.com/iokaio/airk/pull/90) (rooted Windows standalone signing paths) |
| Signed rehearsal | Run `49071014250`, publication off, succeeded: all four native candidates on free standard runners, Windows signing (Azure Artifact Signing, runtime, uninstaller and installer), Apple silicon and Intel macOS signing and notarization, Linux packaging and assembly |
| GitHub release | Run `49080250904` published [`v1.9.0`](https://github.com/iokaio/airk/releases/tag/v1.9.0) from that rehearsal at 2026-12-13T07:13:14Z with 33 assets and redeployed the downloads site |
| Published-asset check | `scripts/verify-published-release.py --platform win32-x64 --authenticode --commit fbc68cdb3…` on the downloaded Windows assets: no failures, including the installer's Authenticode signature and the portable archive's match with the published candidate |
| Marketplace | Run `49081054841` published the universal 1.9.0 VSIX. Its download check gave up before Marketplace listed the version, and its re-run could not fetch the first attempt's artifact. 1.9.0 was listed by 07:30Z. The Marketplace download, gzip-decoded, has SHA-256 `a101c23c6064105f2d44de39e386904a959cf411741b0945dc91efff2d25b616`, identical to `airk-1.9.0.vsix` in the release's `SHA256SUMS`. The listing shows "What's new in AIRK 1.9" and all five screenshots load |
| Earlier attempts | Rehearsal `49055021394` failed on the Intel scorer self-test's 10-second limit (fixed by decision 108). Rehearsal `49062902005` failed Windows signing on unrooted paths (fixed by #90) and macOS notarization credentials until the owner accepted a pending Apple agreement |

## Screenshots

Owner-approved 1.9 screens with fictional data. The full archive is in [docs/design/screens](../design/screens/README.md).

![AIRK Workbench in VS Code](https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/host/w08-outgoing-evidence-human-readable-covering-tests-and-exact-attachment-disclosure/dark-wide.png)

![AIRK Workbench in the browser](https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/workbench/005-search-scored-matches-and-inspected-passage/dark-wide.png)

![AIRK Workbench console](https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/host/c07-search-indexed-passages-and-pagination/dark-120-columns.png)

![AIRK Management in VS Code](https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/management/008-indexes-and-sources-index-list/dark-wide.png)

![AIRK Admin in the browser](https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/admin/001-overview-service-running-and-named-index-observations/dark-wide.png)

## What's new

### Workbench and the four role flows

Workbench starts from what each role is trying to settle. [Four ways to review agent work](../campaigns/workbench-v2/design-recommendations-v2.md)

- **Architect.** Find which behavior governs when a contract and its implementation disagree. Save a recommendation that names the owner who must decide.
- **Developer.** Find the definition behind a field, even in a workbook outside the repository. Send the selected evidence to an agent and review the patch, with any remaining consumer check named.
- **QA.** Compare an agent's report with what was observed on a build. Hold sign-off until a receipt covers the case, then accept that case.
- **Writer.** Check which sentence the sources support, and accept wording with a citation.

Workbench has three front ends over the same service operations:

- `airk workbench` opens the terminal console. `airk workbench --web` opens the browser Workbench. One-shot subcommands such as `airk workbench preview` and `airk workbench send` run the same steps from a script ([decision 31](../campaigns/workbench-v2/decisions.md#decision-31--opening-workbench)).
- The VS Code extension has its own Workbench and Management views, built for the editor. They reach the service only through `airk` (decision 13).
- Everything you can do in a Workbench UI you can also do with the `airk` CLI. The CLI calls the same service operation and offers text and JSON output (decision 18).

How a turn works:

- Searching, indexing, editing evidence and reopening a record start no agent. An agent runs only when you click Send. Workbench then starts the one agent CLI you selected, under its normal signed-in profile (decisions 1, 2 and 22).
- Sub-agents start only while **Allow sub-agents** is on. It starts off, with a limit of four (decision 16).
- Before Send, Workbench shows the destination and the exact bytes that will leave, after secrets are filtered out. The default evidence size is 4,096 bytes, and a setting raises it to at most 32,768 (decisions 3, 5 and 56).
- AIRK writes nothing to your workspace. The agent's permission level decides what it can change (decision 4).
- Saved evidence is a snapshot. AIRK records where each citation came from. On reopen, a source that changed shows "may be out of date", and the saved text still shows. If sources change after a preview, Send warns you and offers **Send anyway** or **Refresh preview** (decision 69).
- Turns are recorded in outline form by default, or in full text if you choose. Records keep the 90-day default, or you can choose **Keep until I remove it** (decisions 6 and 7).
- Saved records include recommendations, holds, decisions and accepted wording, saved search queries and reusable read plans (decisions 37 and 57). **Accept this case** links a witnessed local run of your build (decisions 59 and 60). See the case witness limits under Known issues.

### Appearance, Management and browser navigation

Workbench, Management and Help share a **Dark** switch at the right of the AIRK title bar. Turn it off to use the Light palette. Dark is the default. VS Code views share your user setting, and your browser remembers its own choice. VS Code high-contrast themes use editor colors. In Management, **Copy or save…** contains the complete and selected JSON and Markdown exports. Service controls show when an action is running, refresh the service status when it settles, and display the outcome or refusal. Browser Admin refreshes after Stop or Stop for restart. In VS Code, review and confirm Stop or Stop for restart before Management submits the prepared request. The page reports acceptance from the service receipt. After Start launches a replacement, the same Management panel connects to it before enabling another review. If the panel asks you to sign in again, choose **Reconnect**.

The `airk.appearance` setting now accepts `dark` or `light`. Existing `airk` and `vscode` values are treated as Dark.

Browser project pages share the Workbench sidebar, breadcrumb and project picker. **Indexes** opens the Index Library in the current page, and **Return to project** restores the page you came from. In VS Code, the Workbench breadcrumb shows the project's catalog display name when it is available. Workbench shows the effective read scope even when the active editor belongs to a different project.

### Per-turn AIRK tools for Workbench agents

Each agent CLI that Workbench starts for a turn gets its own private AIRK MCP connection (decision 78). The connection:

- is limited to the indexes, sets and memberships approved for that turn, fixed to the catalog revision and publications at turn start;
- is bound to the turn's agent process and is shared by the sub-agents that turn starts;
- is revoked when the turn ends or you press Stop. A locator copied out of a finished turn returns no data.

Every AIRK tool call on that connection is recorded in the turn's trail, with the tool, the argument digest, the scope, the revision, the result digest and the citations. The trail reopens after a reload. Claude Code receives the connection as an explicit strict server, Codex as a process-local server entry, and the ACP clients (Copilot, Grok and Antigravity) as a private stdio descriptor. [Decision 78 receipt](../campaigns/workbench-v2/ledger.md#6-december-2026--decision-78-turn-scoped-mcp)

### Agent CLIs and permission levels

Workbench offers four permission levels that map onto each CLI's own modes: **Full access**, **Auto**, **Ask before editing** and **Read-only**. Full access is the default. Before the first launch at that level, you acknowledge that the agent can edit files and run commands without asking. You can revoke the acknowledgement, lower any agent's level, and save a level per agent. Where a CLI cannot express a level exactly, Workbench uses the nearest stricter mode and shows it (decisions 53–55).

These versions were checked on Windows x64 on 6 December 2026. [Current adapter status](../campaigns/workbench-v2/phase0/client-matrix.md#current-workbench-adapter-status)

| Agent CLI | Workbench levels | Limits |
| --- | --- | --- |
| Claude Code 2.1.330 | Full, Auto, Ask, Read-only | Ask uses Workbench's approval relay. Auto uses restricted file tools. |
| Codex 0.171.0 | Full, Auto, Ask, Read-only | Auto uses workspace-write with networking off. Ask starts read-only with a one-edit approval relay. Workbench-managed children are unavailable. |
| GitHub Copilot CLI 1.0.121 | Full, Ask, Read-only | Uses MAI Code 2 with a fixed tool list. Auto resolves to Ask. |
| Grok 1.0.100 | Full access only | Read-only, Auto and Ask are refused because the effective restricted mode cannot be verified. Starts with `--no-subagents`. |
| Antigravity 1.5.21 | Full access only | Read-only, Auto and Ask are refused because its file tool wrote without asking in Default mode. |

Grok and Antigravity are offered only in Full access, after the risk acknowledgement (decision 80). Their AIRK connection is still limited to the approved turn scope. Workbench never signs in for you. A CLI that is not signed in shows as unavailable, with the command to run (decision 22).

Workbench uses HTTP for Copilot ACP model requests to avoid an upstream WebSocket error that can stop a turn.

On the installed Windows x64 1.8.227 candidate, section 6A recorded 33 passes, six skips, one known outcome and five pending browser rows. Every applicable console case passed. All five clients completed fictional payout, cited read, Stop and replay cases. Claude Code, Codex and Copilot passed the read-only and permitted-edit paths. Grok and Antigravity passed permitted edits in Full access, their supported mode. The trail recorded the expected file change and complete write-folder coverage for each client. Claude Code returned the expected managed-children refusal in the child case. The five browser 6A.7 rows, the unknown-tool and out-of-scope probes, and the installed 6A.8 decision-trail journey remained unqualified in that run.

Installed 1.8.228 repeated section 6A.1 and passed one fictional payout turn per client. This recheck covered five turns in 214 seconds. The 1.8.227 results supply the earlier console evidence for the other cases.

### Agent prompts and feedback

When an agent that Workbench started needs a decision, or stops with a reason, Workbench shows it to you in the console and the browser (decision 81). This covers folder or workspace trust, permission and approval requests, sign-in or account problems, usage limits and configuration errors.

- Where the vendor's interface can relay a choice, Workbench shows the agent's own text and options and passes on only the option you pick. AIRK never answers for you and never writes the agent's configuration.
- Where it cannot, Workbench shows the agent's message or its last diagnostic output with secrets removed, a typed reason and the exact step to take. An exit code alone is never the only result.
- Copilot asks to confirm folder trust only in its own terminal. Workbench shows numbered steps with the exact command: run Copilot in that folder, choose "Yes, and remember this folder for future sessions", exit and retry. Workbench does not pass Copilot's `--trust-folder`, because that also activates the folder's hooks, MCP servers and plugin settings. [Copilot folder trust steps](../campaigns/workbench-v2/ledger.md#copilot-folder-trust-steps)
- The turn's trail records each prompt, your answer and the outcome.

### Files changed during a turn

The trail now lists the files that changed in the turn's write folder (decision 88). AIRK compares the folder just before the agent starts with the same folder after every agent process has exited, using the indexer's own rules. It never runs `git`. Each changed file gets a row labelled "Changed during this turn" with its path, whether it was added, modified or removed, and the available before and after SHA-256 values and text line counts. A rename shows as a removal and an addition.

- The rows describe changes by any process or person during the turn. Per-agent attribution is future work.
- Rows hold no file content. Secret files such as `.env` and keys keep only the path and change kind. Build and dependency folders such as `target` and `node_modules` produce no rows.
- A coverage row says that only the write folder was observed. When a time, file or hashing limit is reached, or the agent's exit was not confirmed, it says the list is partial and why.
- The rows appear in the CLI, the console, MCP `trail_query`, Admin, the browser Workbench and VS Code, and travel in record exports.

### Agent tools over MCP

The public MCP catalog has six tools: `find_code`, `related_code`, `read_document`, `airk_help`, `trail_query` and `read_work`. `read_document` is new in 1.9 (decision 64). It returns the indexed text of one Word, Excel, PDF or other extracted document, with page, section, sheet and cell, or paragraph locators and the revision. The CLI form is `airk read-document`. `read_work` returns record titles only over the tokenless MCP connection, unless an off-by-default setting enables full text (decision 8). [Agent tool contract](../../crates/airk-core/src/agent_assist/CONTRACT.md)

Hooks no longer add context to the agent's prompt. They record activity and exit silently. The session map, covering tests and related locations are tools you turn on in settings (decision 9).

### Plain-HTTP agent connection

Agents connect to the service at `http://127.0.0.1:<port>/mcp` over plain HTTP, with no token and no certificate step. AIRK ignores any `Authorization` header. Because there is no token, any local process that can reach the endpoint can read the indexes this installation serves. The service checks Host and Origin and accepts only the same OS account on the `/mcp` routes (decisions 20 and 25). [Local HTTP API](../product/interfaces/local-http-api.md) · [Agent setup](../product/setup/agent-integration.md)

- `airk agents endpoint` prints the URL. `airk agents connect --client claude|codex|vscode` writes the client's entry.
- An agent does not choose its own scope. Its reads use the scope in its entry or the saved workspace default.
- Browser Admin and the browser Workbench are different. They need a local token kept in a user-only file. `airk open` exchanges it for a cookie, so the token never appears in a URL. `airk rotate` replaces the token (decision 25).
- Setup retires the AIRK certificate authority and TLS files left by an older HTTPS installation.

### Bundled gte scorer

The service executable includes `Alibaba-NLP/gte-reranker-modernbert-base` in both installer and portable releases. Search reranking and Screen context selection work offline and are both on by default. Each can be turned off on its own:

- `airk scoring status` shows the model, its verification and CPU scoring readiness.
- `airk scoring off` turns off Search reranking. `airk scoring off --screen-context` turns off Screen context selection.

The service verifies the model inputs against the lengths and SHA-256 digests in its catalogs. Workbench scoring and indexing run on the CPU on every platform. Both models are built into the service as FP16 weights and run at FP32 with candle.

- **Up to 10 candidates.** AIRK re-ranks up to the top 10 results within 6 seconds, or 12 seconds when any result is long. Screen context uses the same limits. A request qualifies for 12 seconds when any compiled query-passage pair exceeds 256 tokens after truncation.
- **Long passages are scored on their first tokens.** The model reads 512 tokens for each pair of query and passage. A longer passage is scored on the leading tokens that fit, and a query on its first 256. The result names each item scored this way. Every result keeps its full text, location and ordinary position.
- **The time limit keeps the scored prefix.** At the deadline, AIRK keeps the scores for the consecutive leading candidates that finished, reports how many scored, and leaves the rest in ordinary order.
- **Threads follow the service preset.** At startup, AIRK sizes the shared inference pool from the service CPU budget and honors existing `RAYON_NUM_THREADS` and `CANDLE_NUM_THREADS` settings. Restart the service to apply a changed CPU budget.

In the 10 December 2026 Candle comparison, the original eight-pair reference request took 449 ms on the development workstation (Threadripper PRO 5975WX) and 807 ms on Mac Neo. Both runs used four inference threads. [Measured inputs](../campaigns/workbench-v2/onnx-removal-plan.md#native-measurements-on-10-december-2026)

If scoring produces zero scores, AIRK gives the reason and returns ordinary Search order or unscored Screen context. Relevance can vary with the query and the indexed content (decision 52). MiniLM still builds the semantic index. [Scoring contract](../campaigns/workbench-v2/scoring-contract.md)

The licence and attribution to Alibaba-NLP (gte), Answer.AI and LightOn (ModernBERT) ship with the model. The old Arbiter and Focus models, `airk arbiter` commands, Answer and Gather Context are removed (decision 72).

### Keep-data uninstall and copy-only setup

Windows uninstall asks whether to **Keep my indexes and settings (recommended)** or **Remove everything** (decision 77). Silent uninstall keeps data by default. Deleting data needs both `/PURGE=1` and `/ACKNOWLEDGE-RESET=1`. A successful Keep uninstall removes the program, the login registration and the PATH entry.

A later installer setup or copy-only (portable) setup under the same account can adopt kept data at its original locations, in either direction, after its format checks pass. Choose separate locations to start fresh and leave the kept data in place. If an index contains vectors from the previous engine, open Management and choose **Reindex** to search it again. Data in a format this build cannot read is refused with a clear message, and is never reset without your consent. [Keep indexes when uninstalling](../product/setup/service-installation.md#keep-indexes-and-settings-when-uninstalling-on-windows)

The signed Windows uninstaller can stop with “file in use” (OS error 32). Indexes and settings survive, but a subsequent setup can refuse with `kept_program_cleanup_incomplete`. Close AIRK and follow the [program-file, shortcut and registry cleanup instructions](../campaigns/workbench-v2/known-issues.md#windows-uninstall-stops-with-file-in-use) before installing again.

Setup can recover a Keep uninstall from setup history after an intervening install elsewhere, provided Keep is the latest recorded operation at the original locations.

Copy-only setup runs AIRK from an extracted archive. Point setup at the archive root. The programs live under `runtime/`, and the service contains both models on every platform. [Portable package contract](../../installers/CONTRACT.md#portable-packages)

### Record browsing and multi-index transfer (portable v3)

- **Browsing.** Browser and VS Code Records, the console and `airk records` list a project's saved records across its indexes. Select an index set to browse records across its readable members, or narrow the selection to specific indexes. A set-only selection resolves members at the reviewed catalog revision. If that revision changes while the selection is being applied, refresh the workspace choices and apply again. You no longer need recent local history or a record ID. The list is filtered, paged and bounded. Each continuation and detail read rechecks the live scope. If a record is outside the live scope or its scope cannot be verified, the list marks it as omitted with a typed reason (`outside_scope` or `scope_unverifiable`). Open an admitted row to view its details (decision 82).
- **Transfer.** A record that cites several indexes can be exported and imported on its own or in bulk. Each cited index's identity and snapshot are kept. Every Records export uses the portable v3 schema, `airk.workbench.transfer/3`. A citation to an index outside the exporting scope is disclosed only as a typed omission. Local case witnesses and MCP read witnesses stay on the machine. [Recorded transfer contract](../campaigns/workbench-v2/record-transfer-v3-proposal.md) · [Decision 82](../campaigns/workbench-v2/decisions.md)
- **Import.** Import previews against the destination project and your live scope. It resolves each citation separately, as an exact revision, matching bytes or a typed unresolved reason. It creates no index, grant or source root.
- **Earlier bundles.** A v1 file returns `unsupported_bundle_version` and names the supported v3 format.

### Imported Records

Records imports and exports use `airk.workbench.transfer/3`. New private archives use `airk.workbench.import-store/4` and record the sender envelope for every imported item. Earlier archives lack that provenance. AIRK refuses them with `unsupported_archive_version` and preserves their bytes.

### Index split removed

Version 1.9 removes the operation that moved part of an index into a new destination index (decision 85). The Admin and VS Code controls, native operations, split jobs and recovery, and Help are removed with it. To work with groups that have different lifecycles, use query filters or set up a separate index. [Decision 85](../campaigns/workbench-v2/decisions.md)

### Index names

Setup and rename refuse names already held by a live index, including case variants (decision 90). The refusal identifies the existing index. Retired names can be reused and existing duplicates remain readable. [Index library](../product/setup/admin-pages.md)

### Reads across indexes

Each read across indexes resolves its approved selection once, including source restrictions when an index belongs to more than one selected set. Eligible indexes read from their pinned published views. An index with work to do starts its share of execution time when it is ready, within the overall request deadline. A read in progress keeps its Window alive until it finishes or reaches that deadline. Closing the Window or changing its grant prevents delivery under the old grant. Status and job queries can use committed data during storage maintenance. CLI, MCP, Admin and both Workbench hosts preserve native ranks, qualified locations and per-index coverage, including why an index could not contribute. [Decision 89](../campaigns/workbench-v2/combined-read-rework.md)

Three full-workspace Windows runs on unchanged inputs each passed 6,083 active tests with zero retries, including all 106 combined-read cases in each run. Installed 1.8.227 also completed concurrent Search and Records reads in two VS Code windows with the same reviewed set. [Full-workspace proof receipts](../campaigns/workbench-v2/ledger.md#8-december-2026--decision-89-phases-8-and-9--three-full-workspace-windows-runs)

### Startup status and resident-project caps

When a scoped index status read reaches its deadline during the service startup window, AIRK reports **Service starting** (decision 84). Index readiness and counts are unknown until the service supplies an observation. After the startup window, a read that reaches its deadline reports the timeout.

AIRK offers at least two resident project slots, including on a one- or two-CPU machine. The default Balanced preset offers two slots on 8 GiB and 16 GiB machines. Each worker still needs memory admission, and queued work waits for memory when the next worker cannot fit. Service resources shows the effective slot count. [Decision 98](../campaigns/workbench-v2/decisions.md#workbench-v2-decisions) · [Service resource limits](../architecture/service/service-resources.md)

### Contributor guidance

`AGENTS.md` is the repository’s sole agent rules file. The root `CLAUDE.md` was removed. Claude Code 2.1.277 and later can read `AGENTS.md` directly. [Workbench decision 87](../campaigns/workbench-v2/decisions.md)

## Fixes

- **Dependency security.** Updates the JSON and URL parsers and the VS Code packaging tools. The MCP SDK no longer brings in the unmaintained Chrono library. [Dependency advisory dispositions](../development/dependency-advisories.md#190-dependency-repair)

- **Index sets.** Reads respect the selected memberships, including when a direct index and an index set overlap. A failed set creation clears the incomplete registration.
- **VS Code.** Search can recover after a saved selection becomes unavailable. Management accepts a reviewed selection containing only index sets and asks you to refresh if the catalog changes while it resolves the members. Workbench labels the actual read scope separately from the history project.
- **Agent turns and Trail.** Claude Stop can interrupt a turn while its prompt awaits acknowledgment and preserves the first terminal outcome in a race. The gate observes the selected process and its descendants, recognizes Copilot's streamed read-only refusal, and checks browser and Trail behavior against the installed service.
- **Registry requests.** CLI and session clients report when a mutation's result is unknown and recover with the original request key where supported. Registry fixtures now settle every request against its original service instance and report the exact outcome.
- **Service exit records.** After an unexpected exit, `airk service status`, browser Admin and VS Code **Jobs and logs** report the previous instance and its last recorded activity. When AIRK could not observe the exit status, the record says it is unavailable. A clean Stop has its own service log entry.
- **Index retirement.** Retirement retries transient failures while verifying a running engine and preserves the underlying refusal when it still cannot verify the engine. In the installed 1.8.228 Records transfer recheck, both fixture indexes retired immediately after record removal.
- **Scoring readiness.** A resource or settings change during warm-up queues a replacement load after the previous session releases its reservation. Native fixtures wait for warm-up to settle before comparing scoring results.
- **Help and qualification.** Records Help explains browsing and opening saved records. The Admin Edge test harness fixes the bookmark and Evidence watch deadlines. The hook evidence recheck now uses a controlled clock in its regression test.
- AIRK publishes quota reservations atomically so readers see only complete
  records. Reinstall can retire an owned index root after a stopped writer
  leaves an unfinished quota reservation or an empty lease. It reports torn
  quota records written by older builds and continues retiring the owned root.

## Upgrade and compatibility

- **From 1.8.213 or earlier.** Uninstall the old version through Windows Settings or its own uninstaller first. If Setup finds verified leftovers, it describes the reset and asks for consent in the wizard, or `/ACKNOWLEDGE-RESET=1` for silent setup. The new installation starts with an empty catalog. Index your source folders again. [1.8.218 notes](release-1.8.218.md)
- **From a current-format installation.** Windows Setup upgrades an `airk-install-record/2` installation in place. It keeps the install ID and the indexes, and refuses a downgrade. [In-place upgrade](../development/testing/integrated-suite.md#10-in-place-upgrade)
- **Executable names.** The service is `airksvc` and the CLI is `airk` (decision 19). `airkctl` is no longer installed, and there are no compatibility aliases. Setup offers `rk` as a shortcut for `airk`. Update scripts that call `airkctl`.
- **CLI tree.** General commands are top-level `airk` commands, and `--index` narrows the scope. `--output json` replaces `--json`. Index pause and resume still require `--index` (decisions 32 and 34). `airk records` can now browse the selected project across its indexes (decision 82).
- **Service registry.** On first start after upgrading a supported 1.8.x installation, AIRK converts its SQLite registry to write-ahead logging (WAL) once on a fixed local volume (decision 91). Registry writes can commit while readers use a saved view. Keep-data uninstall preserves the database and its two sidecars together. Use the supported registry backup to obtain a single portable SQLite file. The upgrade cannot be rolled back to an older AIRK version because older builds cannot open the converted registry.
- **Index split state.** Setup refuses a catalog with source-policy contract 2 or higher or with retired split tables. It reports `index_catalog_split_retired` and leaves the catalog unchanged. Current-format catalogs without these markers remain eligible for an in-place upgrade.
- **Index store.** The plain index store is format 2. An index built before it reports that it needs a rebuild and is not migrated. AIRK keeps no change history, so use Git to see what changed.
- **Workbench records.** Workbench records use their own versioned formats, separate from `airk-state/1`. A store of an unknown version is refused, not converted. Records from the old Explorer store are not migrated (decisions 11 and 37).
- **Portable installations.** An earlier flat portable install record is refused with `install_file_malformed`. Set up from the new archive (decision 75).
- **VS Code extension.** The extension needs AIRK Service installed separately and VS Code 1.140 or later. It checks compatibility by contract range (decision 13). For manual installation, download the universal VSIX and choose **Extensions → … → Install from VSIX…** in VS Code, or run `code --install-extension airk-1.9.0.vsix` from the download folder.
- **Agent entries and hooks.** Regenerate an agent's MCP entry if the service port changes. Existing hook entries only record activity now.
- **macOS.** The release workflow signs and notarizes the Apple silicon and Intel x64 installers. Both require macOS 13.3 or later.

## Platforms and packages

The downloads page lists the published installers and archives. Use the release manifest to identify each asset and the checksum file to verify your download. [Downloads](https://airk.ioka.io/) · [release.json](https://github.com/iokaio/airk/releases/download/v1.9.0/release.json) · [SHA256SUMS](https://github.com/iokaio/airk/releases/download/v1.9.0/SHA256SUMS) · [Publication checks](#publication-2026-12-13)

| Platform | Release workflow outputs |
| --- | --- |
| Windows x64 | Signed EXE installer, portable ZIP and developer ZIP |
| macOS Apple silicon | Signed and notarized DMG installer, portable ZIP and developer ZIP |
| macOS Intel x64 | Signed and notarized DMG installer, portable ZIP and developer ZIP |
| Linux x64 | Unsigned installer and portable tar.gz, plus developer ZIP |
| VS Code | Universal `airk-1.9.0.vsix` |

## Known issues

The Workbench issue register also retains dated candidate findings and test-harness exceptions. [Workbench known issues](../campaigns/workbench-v2/known-issues.md)

- **Windows Keep uninstall.** A locked uninstaller file can block reinstall. Indexes and settings survive. [Recovery steps](../campaigns/workbench-v2/known-issues.md#windows-uninstall-stops-with-file-in-use)
- **Configured storage quotas.** New plain indexes can exceed root and collection quotas. Watch size and free space. Disk-full protection and the hard maximum still apply. [Storage quotas](../campaigns/workbench-v2/known-issues.md#storage-quotas-for-new-plain-indexes)
- **Constrained Linux systems.** After extensive reading, reclaimable file cache can make the service report “Waiting for memory.” Restart the service or container, or give it more memory. [Linux memory issue](../campaigns/workbench-v2/known-issues.md#linux-file-cache-and-memory)
- **Agent scope over MCP.** An MCP read that has only a workspace path returns `scope_required` until you save a default with `airk scope default` or pass an explicit index or set. CLI reads can infer the single index that covers the current folder.
- **Grok and Antigravity.** Both run in Full access only. Workbench-managed child start and limits, vendor resume and read-only Help chat are unavailable for both. Antigravity's startup allowance is 45 seconds. [Agent CLI limits](../history/campaigns/arbiter/knownissues.md#workbench-agent-cli-limits-in-the-19-candidate)
- **Agent answer text in full-text trails.** The streamed answer is shown to you unchanged. With full-text recording on, the retained trail uses its existing partial secret filter rather than the shared diagnostic redactor. Deferred until after 1.9.
- **Scoring speed.** A long request can reach the time limit before all 10 results are scored. The result says how many were scored.
- **Intel Mac qualification.** The hosted Intel release canary indexed and searched with the real models. The install lifecycle passed on hosted Intel on 12 December and is not run for every release. Physical Intel hardware remains unqualified. [Intel Mac coverage](../campaigns/workbench-v2/known-issues.md#intel-mac-qualification)
- **Case witnesses.** Version 1 supports only a direct native executable that reads the fixture on stdin and writes Manuscript DOCX on stdout, within 60 seconds, a 256 MiB executable, a 1 MiB fixture and an 8 MiB document. Other cases return `custody_unavailable` before launch.
- **Python test counts.** Python `unittest` has no qualified runner, and a pytest console report does not establish its pass count. Review these runs as indexed logs.
- **Under heavy load.** Retirement can return `registry_response_unknown_retry_with_key` or `combined_read_unavailable`. One index in a project search can occasionally report unavailable before its query starts; Coverage by index shows it.
- **Linux process observation.** If a security policy denies the executable-link read, setup or removal can miss AIRK started through a renamed link. Stop AIRK before setup or removal.
- **Model replacement interruption.** A process exit or quota refusal between vector setup and configuration publication can leave the previous model configuration with an empty or replacement vector generation.
- **Accepted Windows test exceptions.** Several native and browser-harness failures are accepted with owners and next steps. They are listed with their receipts in the known-issues files.

## Validation

Installed 1.8.227 also verified CPU scoring, the live appearance switch and clean and forced exit records. Installed 1.8.228 verified the in-place upgrade with its existing WAL registry, the same-panel Stop and Start followed by Restart review, all 17 browser project routes and the Records transfer and retirement fixes. The 1.8.228 Restart recheck covered review only. These results cover the recorded Windows configurations. [Workbench ledger](../campaigns/workbench-v2/ledger.md)

The [Windows 1.8.233 suite](../campaigns/workbench-v2/ledger.md#11-december-2026--installed-windows-18233-comparison-and-default-adoption-refusal) recorded 66 passes, 22 failed or unresolved cases, 33 unreached cases and one retired case. The [1.8.234 check](../campaigns/workbench-v2/ledger.md#11-december-2026--windows-18234-adopted-the-owners-kept-munarium-index) covered retained data, search and the VSIX. These are scoped installed results. The [publication record](#publication-2026-12-13) identifies the signed rehearsal and the checks on downloaded assets.

The installed 1.8.229 gate result above covers the release acceptance decision, including the relevant browser, console, editor, scoring and setup cases and any accepted exceptions.

## Development history

The material below is the earlier 1.9.0 candidate record, kept unchanged. It describes the source and evidence of its own dates. Failed model experiments remain failed, and none of it implies a release or a model promotion.

### Browser Admin source, 6 December 2026

The Agents page shows the installed Workbench CLI roster. After Stop, the
Service page reports missing confirmation and checks for recovery at the saved
address. When it observes a replacement service, it closes the old session
and prompts the user to open Admin again with `airk open` to sign in.

### Workbench source, 3 December 2026

Workbench decision 64 adds `read_document` to the six-tool agent MCP catalog. The tool returns indexed document text with original page, section, cell or paragraph locators and the checked revision. The terminal command is `airk read-document`. [Workbench decisions](../campaigns/workbench-v2/decisions.md)

### Windows source candidate, 28 November 2026

The service and extension source manifests and lockfiles are at 1.8.209. The Windows machine used for this review has service and extension 1.8.206 installed. Candidate installation and qualification remain open. Version 1.9.0 is reserved for final delivery. [Windows acceptance plan](../history/campaigns/arbiter/back-to-rust.md) · [Execution ledger](../history/campaigns/simplify/one-process-ledger.md)

- **Coding agents.** `find_code` searches indexed definitions, uses and text. `related_code` returns locations relevant to a change or a trace. `airk_help` answers questions from the bundled help. These three tools form the agent-facing MCP catalog. [Native tool catalog](../../crates/airk-core/src/tool_names.rs)
- **Session maps and hooks.** AIRK can supply an index-derived map at session start, a verified representative test on a relevant read, and fresh test information after edits. `hooks.covering.onRead` controls early delivery. Delivery varies by client. Codex requires trust in `/hooks`. In Copilot CLI, neither tested sub-agent received tool facts and map delivery varied by sub-agent. Existing ordinary client profiles require manual setup, repair and removal. [Known client limits](../history/campaigns/arbiter/knownissues.md#agent-hooks-in-the-19-candidate) · [Manual hook instructions](../../crates/airk-core/src/agent_assist/CONTRACT.md#manual-hook-setup-repair-and-removal)
- **Explorer and Workbench.** Explorer’s Code → Outline view exposes the map, covering tests and related locations. Management → Agents shows tracked sessions. Workbench exposes agent facts for inspection. [Implementation and validation checklist](../history/campaigns/arbiter/back-to-rust.md#phase-5-the-same-facts-for-people-1)

- **No change history (29 November 2026).** AIRK keeps no record of past publications' changes. `airk_changes`, `airkctl changes`, the change retention window, the Explorer and Admin Indexed changes views and `related_code`'s `since` input are removed. The plain index store is format 2: an index built before this change is reported as needing a rebuild and is not migrated. A location an agent tool states is checked against the file itself; use Git for what changed. [Plan step 7.5](../history/campaigns/arbiter/back-to-rust.md#retiring-retained-change-history-75)

### Historical status, 15 November 2026

The manifests at that checkpoint were 1.8.207. Work then followed the [Arbiter final plan](../history/campaigns/arbiter/final-plan.md). Earlier packages and model evaluations retain their recorded identities and results.

### Historical advanced split candidate (14 November 2026)

At that checkpoint, native and extension manifests and lockfiles were synchronized at **1.9.0**. Official GitHub release/tag inventories and the Marketplace version inventory contained no 1.9.0 collision when selected. The retained decision receipt is `artifacts/advanced-split/release-version-decision.json`.

That checkpoint was an unpublished, unqualified source candidate. The [active plan](../split/codex-plan.md) and [execution ledger](../history/campaigns/simplify/one-process-ledger.md) record implementation and qualification status. Earlier artifact receipts retain their original source and version identities. Cross-platform qualification, installed journeys and verification of published installers, portable ZIPs, VSIX and Help remain required. Current source changes include the shared editor/browser destinations and generated offline Help catalog; explicit portable setup and same-request recovery; one online CLI admission policy that preserves saved Stop and mismatch refusals; private native Admin custody with bounded full-result chunks, original deadlines and nonretryable unknown outcomes; and typed request-key projection/recovery rather than exposing held keys. Optional Arbiter adds explicit configuration/provisioning controls and the canonical contextual answer path inside the service, with per-index enrollment and model availability/qualification gates. These descriptions identify implemented source paths, not completed platform, artifact or model acceptance.

The first complete native six-family retrieval campaign failed its frozen absolute quality gates. Both trained candidates reached 52.3% mean fact recall and 35.1% complete-support recall against required 85% and 70%, despite improving complete-support recall by 13.66 percentage points over the shipped baseline. Separate byte-set verification matched all 1,230 graded queries. The result remains failed; no model promotion or completed release is claimed. The ledger retains the source identities, exact scores and other qualification work.

At source checkpoint `0b3f48ee`, A6 fixture R7's development baselines on
14 November completed 1/9 goals with ordinary follow-up and 3/9 with deterministic
packets. Fresh R8 development conditions completed 1/9, 3/9 and 2/9 respectively
for ordinary follow-up, deterministic packets and `arbiter-small-intern-08b`,
without infrastructure errors. Other development conditions and final-100
acceptance remain outstanding. Original-deadline and initial-evidence repairs
have 29 passing IPC tests and six packet regressions. Mac R11's eight-crate
Clippy passed in 86.51 seconds with unchanged inputs. Its Nextest batch never
launched because the receipt runner treated the filter as a filename; the
test-only follow-up remains outstanding.
These scoped source checks do not override A1's failed gate or establish platform
or release qualification.

A later native authentication refusal ends the captured editor Admin context while preserving uncertainty about the original operation. It never fabricates an I3 response, silently opens another session or replays a mutation. Recovery availability belongs to the original owning session and native receipt; process death is not fake persistence.

The material below is retained historical planning and development evidence.

Post-P14 removed-source/storage retirement and fresh 1.8.7 legacy upgrade
recovery are implemented in the working source with selected local validation.
The [1.8.8 working-build record](release-1.8.8.md#post-p14-removed-source-recovery-6-november-2026-qualification-in-progress)
separates this follow-up and its local Windows test package from the retained
P14 checkpoints below. Manual acceptance remains separate; no promotion is claimed.

### Retained phase-plan record

This is the planned promotion record, not a published release. The current
working version remains **1.8.8**. P9 exclusions, P10 splitting and P11a/P11b
profile work are accepted for unpublished local development. P12's explicit
[reference refresh/requery](../archives/product/interfaces/source-verification.md#explicit-reference-refresh)
passed 39 focused Windows native tests, all 12 final release qualification
stages and 19 scoped Neo tests with successful cleanup. Primary review accepted
P12 for unpublished local development; installed-editor and final plan acceptance
remain separate. P13 review retained current ranking and diversity; no candidate
was adopted. This retained P14 checkpoint evaluated source `237f8969...` / 960 native inputs, adding bounded lifecycle
installation-lock admission after the cold
bundled-default and typed quota-read admission corrections. Prior source `5d8912b1...` passed 2,626 Windows tests with 50 selection exclusions,
focused checks, five Neo tests, fresh ARM64 release and Developer ID/copy checks,
isolated installed lifecycle and cleanup. Ten selected broader stages passed; the corpus deadline failure and partial editor results retain their scoped results. Selected local observations retain their documented scope. Dated D4e core passes do not qualify
the newer source. At this checkpoint, deleted-source recovery and the local
test installer were unfinished; later results are in the working-build record.
No promotion or publication is implied. Exact accepted and historical evidence is in the
[working-build record](release-1.8.8.md) and [ledger](../research/implementation-v190.md).

**Prior source `5d8912b1...` evidence (6 November 2026):** Windows full Nextest passed **2,626 tests** with **50 selection exclusions**; its fresh producer took **764.1665 s**, and all **15 final R4 stages / 84 unchanged gates** passed, including **459 Python tests / 9 expected skips**. All **10 selected broader stages** passed by exact evidence adoption; the original failed queue stays failed. The real-corpus campaign remains a deadline failure with partial coverage. Its native/extension/VSIX package stages, `same`, `different`, `multi` and `untrusted` editor scenarios passed on their original native/package identities. Failed usage Stop and initial legacy attempts are retained. These observations do not become current-source qualification by relabeling.

Checkpoint native source `237f8969...` / **960 inputs** adds bounded native installation-lock admission before accepting lifecycle work. Only typed installation-lock contention can wait within the **60-second admission budget** before Stop/Restart mutation acceptance. After acquiring the lock, native code rechecks the same instance/runtime and retains the lock through authority checks and completion. Submitted actions are never replayed; generic text and other failures do not become retryable. Scoped CLI Clippy passed in **32.292 s**, the unaccepted-state timeout regression passed in **36.053 s**, a fresh matched debug pair built in **90.262 s**, and the actual held-lock Stop integration passed in **29.522 s**. The current optimized producer passed in **734.0468 s**; native packaging passed in **15.255 s** and VSIX packaging in **17.183 s**. The fresh current-source legacy fixture passed in **68.399 s** and its whole installed-editor scenario in **33.561 s**, including native Stop and canonical cleanup. The subsequent whole usage scenario passed in **97.960 s**, including its native Stop and cleanup. A preceding **259.85 s** quick-pick failure remains unresolved and intermittent; the successful rerun used observational diagnostics, with no product picker correction or cause claim. All six selected editor scenarios are covered using four retained old-source scenarios and fresh current-source usage/legacy. Current-source Windows qualification passed formatting (**6.244 s**), strict workspace Clippy (**24.3543 s**) and full Nextest: **2,627 passed / 0 failed / 51 skipped**, with no retries. All four restored long campaigns passed: compact reads (**246.170 s**), retention plateau (**146.632 s**), sparse catalog edits (**29.658 s**) and manual backlog (**108.021 s**). Nextest ran for **1,542.644 s**; its wrapper took **1,617.6504 s**. Serial doctests passed across **8 crate targets** in **18.6745 s**; there were **0 eligible examples**, not eight executed examples. Immutable JUnit and Cargo timing reports retain this current-source run. These are selected local qualification results; manual acceptance and release promotion remain separate.

P7 implements [combined Project reads](../product/interfaces/combined-reads.md) with complete
native, CLI, MCP, Workbench, plan/session, verification and export support.
Windows release and Apple Silicon debug native suites passed, as did all 84
unchanged legacy latency gates and 120 Windows fan-out trials. Exact evidence
and unrun platform/release checks are in the
[implementation ledger](../research/implementation-v190.md#p7--combined-retrieval-and-consumers).
The unpublished working version remains **1.8.8**.

P6c's [search execution contract](../product/interfaces/search-execution.md) discloses policy-qualified lexical results when the embedding helper is unavailable, preserving strict explicit semantic requests and independent source-verification receipts. Local Windows/Mac ARM gates and all 84 unchanged-bound latency comparisons passed; the ledger records exact coverage and remaining release limits.

Started 2 November 2026 on `feat/finetuning`, from the 1.8.7 source baseline.
Native workspace/local lock entries, extension manifest/npm lock entries and
versioned MCP catalogs initially used **1.9.0**. On 3 November the maintainer
selected **1.8.8** as the working version for completion and manual testing before
later promotion to **1.9.0**. See the [current working-build record](release-1.8.8.md).
The checkpoint identities and measurements below retain their original tested
versions. Publication and installed-artifact acceptance require separate gates.

P6b adds durable helper cooldown recovery, measured healthy reset, native exit
codes and isolated worker-grant repair. Local Windows/Mac ARM gates and all 84
unchanged-bound latency comparisons passed;
see the [recovery contract](https://github.com/iokaio/airk/blob/239da52e9def5407b79b49013605315c5365441a/docs/architecture/service/service-embedding.md#helper-recovery) and ledger.

### Accepted work and current behavior

P5's foundation passed local isolated qualification at working version 1.8.8.
P6f enables guarded authority-1 activation in the 1.8.8 working candidate.
Its catalog upgrade fixtures exercise candidate-owned migration, retained predecessor
refusal, bounded backup/import/recovery and the no-restore barrier after writes.
The [storage boundary](../product/indexing/storage-formats.md#development-catalog-boundary)
and [ledger](../research/implementation-v190.md) record qualified coordinator and
performance results, including completed local UI/grant qualification and the
completed full Neo checkpoint before P7. Installing
the working candidate requires qualified native Genesis/upgrade readiness;
full release acceptance remains separate.

P6a implements the copied Mac launcher correction, shared signed release
producer and offline contributor bootstrap. Local tests, actual Developer ID
signed installation and all 60 latency comparisons passed. The current [working-build record](release-1.8.8.md)
and [ledger](../research/implementation-v190.md) retain its tests and pending
qualification separately from the completed P5 checkpoint.

The maintainer also requested committed dependency policy and review checks using
`cargo-deny` and `cargo-vet`. The [working-build rationale](release-1.8.8.md#dependency-supply-chain-checks)
explains their distinct roles, visible unreviewed baseline and non-Rust limits.
Their validated implementation will carry forward into 1.9.0.

- **P0a — baseline:** signed commit `60f5c9d` freezes original relevance fixtures,
  source/runtime identities and uncontended native MCP measurements. It reproduces
  the compact chained-plan failure and retains negative cases and all failures.
- **P0b — candidate identity:** version synchronization and extension activation
  policy include the supported 1.9 line. Downgrades, unknown lines and malformed
  versions remain refused. Validation passed at this checkpoint in the
  [implementation ledger](../research/implementation-v190.md).
- **P1 — compact plans:** compact shared file/provenance
  bindings now produce self-contained cited evidence and dependent reads without
  extra implicit queries. Invalid tables, scope/revision mismatches, ambiguity,
  truncation and output limits retain their guards. Nested parse inputs are
  advertised as optional objects. Symbol-ID follow-ups use an explicit rich
  lookup when compact rows omit IDs. Ordinary direct read defaults are unchanged.
- **P2a — independent replies:** native reads accept
  `reply_detail: lean|rich`; CLI aliases expose `--reply-detail`, and Workbench
  forms/slash commands retain choices in sessions and exports. Explicit choices
  are independent of retained indexing detail; omission preserves legacy defaults.
  Conflicting old/new flags reject. No storage/profile migration or implicit
  enrichment occurs. Rich search keeps focused snippets; `full_chunks` remains
  an independent explicit choice. See [the reply guide](../archives/product/interfaces/reply-detail.md).

- **P2b — evidence guidance:** optional bounded reasons
  distinguish returned capability, retention, work, selection and truncation
  observations. Empty results remain unknown. Workbench displays inert next-read
  advice and retains it in exports. No profile/storage or hidden scan changes.
  See [evidence guidance](../archives/product/interfaces/evidence-guidance.md).

- **P3 - design safeguards:** [ADRs, schemas and original fixtures](../research/contracts-v190/README.md) fix explicit many-to-many scope, persistent denial ownership, migration/recovery boundaries and dated verification contracts. This phase changes documentation/design validation only; it activates no schema, source verification, trim, split or new profile.

Existing read behavior inherits [1.8.7](release-1.8.7.md). P0a changes contributor
measurement tooling; P0b changes candidate identity and forward activation policy.
They add no registry migration, new Project/index hierarchy, split/trim operation,
recommendation screen or source-verification guarantee. Those capabilities remain
planned until their implementation, parity and performance phases are accepted.

### P4 locally qualified: dated saved-source verification

Evidence reads now implement Report by default with a bounded native preset of
8 sources, 16 MiB aggregate raw bytes and a cooperative 2-second deadline. Off
explicitly skips checks; Require preserves full attempted evidence and a
nonretryable failure when checks do not satisfy the requirement. Plans deduplicate
final references, and Workbench/Inspector/Checker preserve original dates and
uncertainty. No source refresh or schema upgrade occurs in P4. See the
[guide](../archives/product/interfaces/source-verification.md) and [phase ledger](../research/implementation-v190.md).
P4 passed local native/transport checks and frozen/preceding latency and relevance
gates. Report adds intentional checking cost: small-file median 135.76 ms versus
66.67 ms with Off in the final warm-cache campaign. This does not qualify installed
editors, concurrent editor saves, physical disk I/O or other platforms. Earlier
failures and their corrections remain in the ledger. At that P4 checkpoint,
Project/index management, upgrade activation and combined scope remained planned;
P6f and P7 now implement those paths, and P8 adds Recommendations. Trim and split
remain planned for P9/P10.

### Performance and validation evidence

The [frozen 1.8.7 baseline](../research/baseline-v190.json) records 270 measured
MCP task trials and 2,430 calls with no errors/retries and complete required
coverage/cleanup. The original graded corpus separately reports lexical/vector/
hybrid nDCG@10 and Recall@10. These are baseline observations, not a measured
1.9.0 speedup, general relevance result or installed-editor benchmark.

The initial unfiltered Windows workspace test command reported five temporary
private-boundary failures; each failed identity subsequently passed using a fresh
owner-only fixture base. Original failures, declared ignores, corrected commands
and limitations remain in the ledger. P0b passed 1,836 native tests under the
unchanged CI profile (35 skipped), workspace doctests, formatting/Clippy, 307 Python
tests (six skipped) and 541 extension tests (19 skipped). Its staged 1.9.0 runtime
retains all frozen relevance scores and passes the legacy latency sentinel:
90 trials/810 calls, zero errors/retries. These isolated local checks do not
qualify installed-editor upgrades, other platforms or physical I/O.

P1 passed 1,843 workspace tests under the unchanged CI profile (35 skipped),
doctests, formatting/Clippy, all 11 actual CLI/MCP transport tests, 307 Python tests
(six skipped) and 542 extension tests (19 skipped). One staged four-CPU native
smoke/client repetition passed. Its 75-query relevance scores exactly match both
preceding checkpoints. All median/p95 latency limits pass against both 1.8.7 and
P0b across 90 trials/810 calls, with zero errors/retries. The captured compact and
rich dependent workflows now both complete with equivalent citations. See the
ledger for exact identities, original failures, commands and qualification limits.

P2a passed 1,847 workspace CI tests (35 skipped), workspace doctests,
formatting/Clippy, 307 Python tests (six skipped) and 543 extension tests
(19 skipped). Post-review checks passed all 84 MCP cases, 204 Core/Kernel CI
library cases (two skipped), all 11 CLI/MCP process cases and a final four-CPU
staged smoke/client repetition. Frozen relevance scores remain identical to 1.8.7
and P1; 90 trials/810 calls pass both latency reference gates with zero errors or
retries. Default response byte counts match P1; the input catalog intentionally
grows by 5,699 bytes. Superseded attempts and qualification limits remain recorded
in the ledger.

P2b passed 1,851 workspace CI tests (35 skipped), doctests, formatting/Clippy,
307 Python tests (six skipped) and 544 extension tests (19 skipped). Final affected
Core/MCP and all 14 CLI/MCP/tools cases passed after catalog/message review; the
qualified runtime passed one four-CPU smoke/client repetition. Its matched frozen
75-query campaign preserves all quality outcomes. The 90-trial/810-call sentinel
passes both latency references with zero errors/retries. Guidance intentionally
adds bounded metadata: measured minimal symbol/outline replies grow 360 bytes,
affected search replies up to 427 bytes, and discovery grows 168 bytes. The
initial affinity-uncertain chained campaign is retained as unmatched and excluded
from acceptance. See the ledger for final hashes, conditions and limitations.

### Delivery and compatibility gates

Follow the [approved plan](../research/plan-v190.md) and ledger. Native registry,
collection-policy and receipt formats retain independent compatibility checks.
The numeric candidate increment does not admit a live schema migration. The
Project/index upgrade must complete its U0–U6 safety path before P6 activation;
combined retrieval must include complete consumers before P7 advertisement.

Each phase preserves the frozen performance/quality guards and current behavior
when new features are off. Keep changed local test builds isolated and identified
by commit/payload hashes. Do not distribute different installable artifacts under
the same numeric version or relabel tested binaries. Push, PR, merge and release
publication remain separate authorized actions.


### Conditional P13 decision: current ranker retained

After the accepted local P12 checkpoint, P13 follows the plan's retain-current
path. No ranking or diversity candidate is enabled. The prospective research
lacks qualified held-out quality/resource results and native ranker/window
disclosure; this is an unqualified candidate, not a measured quality failure or
gain. Current lexical eligibility/order and vector/hybrid behavior remain intact.
The [dated decision](../research/implementation-v190.md#p13--conditional-decision-retain-current-ranking-6-november-2026)
records frozen research identities, label-independence limits and remaining gates.
At the P13 checkpoint, P14, missing-source cleanup and final manual installer
acceptance were pending. Selected local P14 results are recorded above; missing-source
cleanup and final manual installer acceptance remain required.
