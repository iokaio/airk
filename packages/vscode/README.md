# AIRK: Local Search for Coding Agents

## Requires AIRK Service

This extension is the VS Code front end of **AIRK Service**, a separately installed local program that indexes your code and documents and answers searches on this computer. The extension contains no service and no native code. **Installing or updating this extension never installs, updates, repairs or removes AIRK Service.** The service has its own installer and uninstaller.

When the service is absent, **Install AIRK Service** offers **Download and install automatically**, **Install manually** and **Not now**. Automatic installation shows the version, platform and default locations for your review before anything downloads. It uses the official compatible GitHub release, verifies its digest, its GitHub build provenance and the platform publisher signature where one applies, and runs the installer without prompts. **Install manually** and **Not now** never download anything. A stopped, damaged or incompatible installation shows **Start** or **Check again** instead.

To install the service yourself, get your platform's AIRK Service installer from the [AIRK downloads page](https://airk.ioka.io/index.html) or [GitHub Releases](https://github.com/iokaio/airk/releases).

- **Windows:** run the installer (`.exe`). No administrator rights are needed.
- **macOS:** choose the disk image for Apple silicon or Intel and follow its steps. The release workflow signs and notarizes both installers.
- **Linux:** extract the archive and run its `install.sh`.

Each platform also has a portable archive that runs without an installer. The service registry uses SQLite WAL. AIRK converts the supported registry format from earlier versions once after upgrade. Older versions cannot open the converted registry. Confirm the service with `airk service status`. The extension finds the service only through the installer's per-user install record, verifies the installed `airk` before running it, and reaches the service only through `airk`.

## What's new in AIRK 1.9

AIRK 1.9 introduces **AIRK Workbench**: check an agent's work against cited evidence from your own indexes, in VS Code, in the browser and in the terminal.

- **Workbench in VS Code, the browser and the console.** Search your indexes, inspect cited passages and choose which evidence goes with an agent turn.
- **A redesigned interface** for Workbench, Management and Help, with an IDE-style layout and a single Dark/Light switch.
- **Better ranking, offline.** The bundled gte scorer re-ranks the top results on your CPU. Nothing to download or configure.
- **Six agent tools over MCP** for Claude Code, Codex, GitHub Copilot and other MCP clients, including `read_document` for whole documents.
- **Safer setup and upgrades.** Upgrades keep your indexes, an uninstall can keep your data, and setup can reuse it once program cleanup succeeds.

[Full 1.9.0 release notes](https://github.com/iokaio/airk/blob/d824a9d85de4d655ced6bc795d5156cd89d34cdf/docs/releases/release-1.9.0.md#publication-2026-12-13)

## Install the VS Code extension from a VSIX

Download [airk-1.9.0.vsix](https://github.com/iokaio/airk/releases/download/v1.9.0/airk-1.9.0.vsix). In VS Code, open **Extensions**, then **…** and **Install from VSIX…**, and choose the downloaded file. You can also run `code --install-extension airk-1.9.0.vsix` from the download folder. The same VSIX works on every supported platform.

For a private test build, use the supplied VSIX with the same steps, or run `code --install-extension` with its file name from its folder.

## What AIRK does

AIRK indexes your code and documents on your own machine. AIRK Workbench lets you search that evidence from VS Code, send exactly the passages you choose to the coding agent you pick, and keep a record the next person can reopen. Indexing, search and scoring run locally, with no cloud service or API key.

![AIRK Workbench in VS Code with outgoing evidence from a fictional fixture](https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/host/w08-outgoing-evidence-human-readable-covering-tests-and-exact-attachment-disclosure/dark-wide.png)

## Workbench

Workbench starts from what you are trying to settle:

- **Architect.** Find which behavior governs when a contract and its implementation disagree, and record a recommendation that names the owner who must decide.
- **Developer.** Find the definition behind a field, even in a workbook outside the repository. Send the selected evidence to an agent and review the patch.
- **QA.** Compare an agent's report with what was observed on a build. Hold sign-off until a receipt covers the case, then accept it.
- **Writer.** Check which sentence the sources support, and accept wording with a citation.

Select **AIRK** in the Activity Bar or run **AIRK: Open Workbench**. To search from a file, select text and run **AIRK: Search selection in Workbench**. Results cite the file, the location and the indexed revision, and open at the cited line.

How an agent turn works:

- Searching, indexing, editing evidence and reopening a record start no agent. An agent runs only when you click **Send**, under its own signed-in profile. Sub-agents start only while **Allow sub-agents** is on.
- Before Send, Workbench shows the destination and the exact evidence that will leave, with secrets filtered out.
- AIRK writes nothing to your workspace. The agent's permission level decides what it can change. **Full access** is the default after you acknowledge the risk, and you can save **Auto**, **Ask before editing** or **Read-only** where the client supports them.
- Each turn gets its own private AIRK tool connection, limited to the indexes approved for that turn and closed when the turn ends. The turn's trail records every AIRK tool call and lists file changes observed in the turn's write folder. The trail says when that view is incomplete.
- When an agent asks about folder trust, a permission or sign-in, or stops with a reason, Workbench shows the agent's own message and relays only the option you pick.
- Saved evidence is a snapshot. A citation whose source has changed shows "may be out of date".

Use **Records** to open a saved decision and its citations or to start a review. **Activity** lists recorded sessions under the chosen folder. **Help** offers guides for Architect, Developer, QA and Writer tasks.

The same Workbench opens in the browser with `airk workbench --web` and in the terminal with `airk workbench`.

![AIRK Workbench in the browser with cited search results from a fictional fixture](https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/workbench/005-search-scored-matches-and-inspected-passage/dark-wide.png)

![AIRK Workbench console in a terminal with search results from a fictional fixture](https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/host/c07-search-indexed-passages-and-pagination/dark-120-columns.png)

## Agent CLIs

These versions were checked on Windows x64:

| Agent CLI | Workbench permission levels |
| --- | --- |
| Claude Code 2.1.330 | Full access, Auto, Ask before editing, Read-only |
| Codex 0.171.0 | Full access, Auto, Ask before editing, Read-only |
| GitHub Copilot CLI 1.0.121 | Full access, Ask before editing, Read-only (Auto resolves to Ask) |
| Grok 1.0.100 | Full access only |
| Antigravity 1.5.21 | Full access only |

Workbench never signs in for you. A CLI that is not signed in shows as unavailable with the command to run. Use **Choose or refresh clients** in Workbench to see the levels each installed CLI offers.

## Connect a coding agent over MCP

Agents can also call AIRK directly. Run **AIRK: Connect Coding Agent…**, choose a client and review its folder, configuration entry and user-level activity recording hooks. Choose **Connect**, then reconnect the client if AIRK changed its entry. Agents connect to the service at `http://127.0.0.1:<port>/mcp` over plain HTTP, with no token and no certificate step. Because there is no token, any local program that can reach that address can read the indexes this installation serves. An agent reads the scope in its entry or the saved workspace default; it cannot widen its own scope.

The agent tools are `find_code`, `related_code`, `read_document`, `airk_help`, `trail_query` and `read_work`. Other MCP clients can use the same endpoint with manual configuration. [Agent setup](https://github.com/iokaio/airk/blob/v1.9.0/docs/product/setup/agent-integration.md)

## Manage AIRK from VS Code

The **AIRK Management** editor panel brings together indexes and sources, jobs and logs, service status, agent connections, Records and local scoring. **Open Management in Browser** opens AIRK Management in your browser.

Use **Records** to find saved evidence, recommendations, holds and accepted wording. Read across the indexes in a selected index set, or narrow the read to specific member indexes. Reopen a record to see its saved evidence and citations.

Use the **Dark** switch at the right of the AIRK title bar to choose Dark or Light. Dark is the default. VS Code saves `airk.appearance` in your user settings. It applies across Workbench, Management and Help. The browser remembers its own choice. VS Code high-contrast themes use editor colors.

In Management, **Copy or save…** offers JSON and Markdown for either the complete results or the rows you select.

![AIRK Management in VS Code: indexes and sources for fictional projects](https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/management/008-indexes-and-sources-index-list/dark-wide.png)

![AIRK Admin in the browser: service overview with fictional indexes](https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/admin/001-overview-service-running-and-named-index-observations/dark-wide.png)

AIRK Service bundles the gte reranker. Search reranking and Screen context selection work offline and are on by default. **AIRK: Local Scoring Status** shows the model and CPU scoring readiness. You can turn off either scoring setting independently.

Indexing and scoring run on the CPU on every platform. The service embeds MiniLM for retrieval and gte for scoring. Nothing else needs to be installed. AIRK re-ranks up to the top 10 results within 6 seconds, or 12 seconds when any result is long. The same limits apply to Screen context. If a query and passage exceed the model's 512-token input, AIRK scores the leading passage tokens that fit and reports the shortened span. At the deadline, AIRK keeps the scores for the consecutive leading candidates that finished, reports how many scored, and keeps the rest in ordinary order. If scoring cannot run at all, AIRK gives the reason and keeps ordinary order.

## Code and documents in one index

AIRK combines lexical and local semantic search with bounded reads. Supported formats include source code, Markdown, text, PDF, DOCX, XLSX and PPTX. Document citations keep original locations such as pages, slides, paragraphs and worksheet cells where extraction supports them. [Formats and limits](https://github.com/iokaio/airk/blob/v1.9.0/docs/product/indexing/document-indexing.md)

Results identify the indexed revision and source hash. Unsaved edits, pending indexing, skipped extraction and parser limits can affect what is available. Code references are candidates, not complete language understanding or impact analysis.

## Known limits

- An MCP agent needs a saved scope or folder default (`airk scope default`); otherwise its reads return `scope_required`.
- Grok and Antigravity run only in Full access. Workbench-managed sub-agent limits are unavailable for both.
- The release canary tested model search on hosted Intel macOS. Physical Intel hardware and a per-release Intel install lifecycle remain outside that coverage.
- The signed Windows uninstaller can leave program files locked. Indexes and settings survive. If setup reports `kept_program_cleanup_incomplete`, follow the [Windows uninstall recovery instructions](https://github.com/iokaio/airk/blob/main/docs/campaigns/workbench-v2/known-issues.md#windows-uninstall-stops-with-file-in-use).

The complete list is in the [known issues](https://github.com/iokaio/airk/blob/v1.9.0/docs/campaigns/workbench-v2/known-issues.md).

## Privacy

AIRK does not use a remote inference service. When you send evidence to a coding agent, that agent's provider, privacy and approval policies apply. Local retrieval does not make the agent itself offline.

AIRK stands for **Artifact Indexing and Retrieval Kernel**. It is an independent local indexing and retrieval engine, licensed under Apache-2.0.

[Source and issues](https://github.com/iokaio/airk) · [Documentation](https://github.com/iokaio/airk/blob/v1.9.0/docs/README.md) · [Release notes](https://github.com/iokaio/airk/blob/d824a9d85de4d655ced6bc795d5156cd89d34cdf/docs/releases/release-1.9.0.md#publication-2026-12-13) · [Installation and troubleshooting](https://github.com/iokaio/airk/blob/v1.9.0/docs/product/setup/service-installation.md)
