# AIRK: Local Search for Coding Agents

AIRK (Artifact Indexing and Retrieval Kernel) builds a searchable index of your code and documents on your own machine. You and your coding agents search it for definitions, uses, passages and document facts, and each result keeps its source location and indexed revision.

**Who it is for.** Developers who want their coding agents to cite the source they read, and anyone who needs exact search across several local projects. Use it from a terminal, a browser or VS Code.

**What it does not do.** AIRK needs no account, cloud service, API key or AI model. Search is deterministic: it finds the words you type and does not interpret a question. AIRK reads the folders you approve and never changes them. It starts no agent programs and keeps no change history, so use Git for that. It does not index PDF files and does not run inside a Docker container.

**Status.** AIRK 1.10.2 is the current release, for Windows x64, macOS on Apple silicon and Intel, and Linux x64. Search expressions are a preview and their syntax may change. [Release notes](docs/releases/release-1.10.2.md) · [Known issues](docs/releases/known-issues.md)

## From a folder to a cited result

With AIRK installed, approve one folder and search it. Admin and Workbench offer the same steps in a browser: run `airk open`.

```console
airk folder add ./exporter --name Exporter
airk index status --in Exporter
airk search "settlement date" --in Exporter
airk read <path> --lines 10:24 --in Exporter
```

1. `folder add` shows the folder, what is left out and where the index is stored, and asks before it starts. AIRK indexes nothing that you have not approved.
2. `index status` says when the index is ready.
3. `search` finds passages that contain every word. Each result carries its original location, its revision and a citation.
4. `read` opens a bounded passage of an indexed file, here lines 10 to 24. Later, `airk verify <reference>` checks whether a cited file still has its place and content.

## Install

**If AIRK 1.9 is installed,** download the 1.10 standalone installer for your computer from [Downloads](https://airk.ioka.io/#downloads) and run it. The VS Code extension cannot use or upgrade 1.9. Setup leaves the old indexes and settings in place and starts with an empty folder list, so add your folders again and review agent access. [Moving from AIRK 1.9](installers/guide/upgrades.md#moving-from-airk-19)

**For a new installation,** choose one package. Each works offline.

- **VS Code extension.** Install [AIRK: Local Search for Coding Agents](https://marketplace.visualstudio.com/items?itemName=iokaio.airk) from **Extensions** in VS Code 1.140 or later. It includes the AIRK installer for your platform. Then open **AIRK Nav** in the Activity Bar, choose **Set up AIRK** and approve the review. Offline, install the VSIX for your platform with **Extensions → … → Install from VSIX…**.
- **Standalone installer.** Use it to run AIRK without VS Code. It installs the AIRK service, the `airk` command and the browser pages.
- **Portable ZIP.** Run AIRK from an extracted folder. Follow the [portable instructions](installers/guide/installation.md#use-the-portable-zip) exactly, because AIRK refuses a folder that other accounts can use.

| Your computer | Standalone installer on [Downloads](https://airk.ioka.io/#downloads) |
| --- | --- |
| Windows x64 | `airk-<version>-x86_64-pc-windows-msvc-installer.exe` |
| Mac with Apple silicon | `airk-<version>-aarch64-apple-darwin-installer.dmg` |
| Mac with an Intel processor | `airk-<version>-x86_64-apple-darwin-installer.dmg` |
| Linux x64, or Ubuntu under WSL | `airk-<version>-x86_64-unknown-linux-gnu-installer.tar.gz` |

The VSIX and the portable ZIP carry the same platform name. Opening a folder in VS Code does not index it: add it in Admin under **Folders** or with `airk folder add`. [Installation guide](installers/guide/installation.md) · [Upgrades](installers/guide/upgrades.md) · [Installation and recovery](docs/product/setup/service-installation.md)

## Connect a coding agent

Claude Code, Codex, GitHub Copilot, Grok and Google Antigravity connect through their own MCP client. In Admin or in VS Code, open **Agent setup** to review and save AIRK's MCP entry and to manage optional skills. In a terminal, `airk mcp connect codex --in <folder-or-group>` does the same after a review, and `airk mcp config codex --in <folder-or-group>` prints the entry for manual setup.

Agents read only the folders that you share with agents. They connect to `http://127.0.0.1:<port>/mcp` without a token, so any process that AIRK admits under your OS account can request evidence from those folders.

The six read-only tools are `project_overview`, `search`, `read_source`, `map_change`, `related_code` and `airk_help`. [MCP tools](docs/product/interfaces/mcp.md) · [Agent setup](docs/product/setup/agent-integration.md)

## Use AIRK

- **Manual.** `airk help` in a terminal, or `airk open help` for the same Help in the browser.
- **Command line.** The [CLI guide](docs/cli.md), the [CLI reference](docs/cli-reference.md) with every command, and [running AIRK without VS Code](docs/headless-cli.md). The installer offers `rk` as a short name for `airk`.
- **Agents.** The [MCP tools](docs/product/interfaces/mcp.md) and [agent setup](docs/product/setup/agent-integration.md). To try AIRK in the VS Code Agents window, see [Using AIRK in the VS Code Agents window](docs/agents-window.md).
- **Everything else.** The [documentation hub](docs/README.md) has one route each for users, testers, contributors and agents.

## Evaluate AIRK

- [For reviewers](docs/README.md#for-reviewers): what AIRK claims, what was checked for 1.10.2 and what was not, with the boundaries, the security model and the decisions behind them.
- [Known issues](docs/releases/known-issues.md): every open issue with its workaround and status.
- [Testing guide](docs/testing/guide.md): try 1.10 yourself in VS Code or with the service alone, and send feedback.

## Contribute

Read [CONTRIBUTING.md](CONTRIBUTING.md) first, then the [architecture guide](docs/architecture/airk-architecture.md) for the components and their dependency boundaries. For scoped Clippy, persistent targets and timed local builds, follow the [local Rust workflow](CONTRIBUTING.md#local-rust-iteration). [Build tooling](scripts/README.md) documents the native producers and their verification. The [project history](docs/HISTORY.md) lists each effort and release in order.

AIRK is [Apache-2.0 licensed](LICENSE). Preserve [NOTICE](NOTICE), [third-party notices](THIRD_PARTY_NOTICES.md), original SPDX headers and dependency license bundles. Commits use the authorized human contributor's DCO sign-off.

<a id="development-and-records"></a>
**Research credits.** Arbiter research credits include [CoSQA (Huang et al., 2021)](https://aclanthology.org/2021.acl-long.442/), [CodeSearchNet (Husain et al., 2019)](https://arxiv.org/abs/1909.09436), ContextBench, [TechQA (Castelli et al., 2020)](https://aclanthology.org/2020.acl-main.117/), QASPER, HotpotQA and Requests contributors. The [Arbiter README](docs/history/campaigns/arbiter/README.md) records full authors, separate code/data terms and historical versus candidate use; [research notices](docs/history/campaigns/arbiter/ARBITER-RESEARCH-NOTICES.md) preserve the original attribution for that research. No raw research corpus is bundled, and acknowledgement of a candidate dataset does not assert training admission or qualified models.

## For AI agents

To answer questions about AIRK, read [docs/ai/README.md](docs/ai/README.md); [llms.txt](llms.txt) lists the same entry points. To change this repository, follow [AGENTS.md](AGENTS.md).
