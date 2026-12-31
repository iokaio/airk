# AIRK: Local Search for Coding Agents

AIRK (Artifact Indexing and Retrieval Kernel) builds a searchable index of your code and documents on your own machine. You and your coding agents search it for definitions, uses, passages and document facts, and each result keeps its source location and indexed revision.

**Who it is for.** Developers who want their coding agents to cite the source they read, and anyone who needs exact search across several local projects. Use it from a terminal, from VS Code or from its two browser pages: Admin for folders and settings, and Workbench for searching.

**What it does not do.** AIRK needs no account, cloud service or API key, and it has no embedding model to choose, download or change. It sends no source text, questions or usage data off your machine. A coding agent that you connect is a separate program, and it may send the passages it reads to its own model provider. Search is deterministic: it finds the words you type and does not interpret a question. AIRK reads the folders you approve and never changes them. It starts no agent programs and keeps no change history, so use Git for that. It does not index PDF files and does not run inside a Docker container.

**Status.** This checkout contains AIRK 1.10.6 for Windows x64, macOS on Apple silicon and Intel, and Linux x64. Search expressions are a preview and their syntax may change. [1.10.6 release notes](docs/releases/release-1.10.6.md) · [Earlier releases](docs/releases/README.md) · [Latest published release](https://github.com/iokaio/airk/releases/latest) · [Known issues](docs/releases/known-issues.md)

## From a folder to a cited result

First [install AIRK](#install) with the VS Code extension or the standalone installer, and open a new terminal. If the terminal cannot find `airk`, use the full command path that Setup printed or the [default path for your system](docs/testing/guide.md#if-your-terminal-cant-find-airk). The portable ZIP cannot run these commands; use its Admin and Workbench pages instead.

Make a folder named `trip` and save a file `trip.txt` in it with the one line `The orchard opens at nine.` From the folder that contains `trip`, add it and check its index. Admin and Workbench offer the same steps in a browser: run `airk open`.

```console
airk folder add ./trip --name Trip
airk index status --in Trip
```

1. `folder add` shows the folder, what is left out and where the index is stored, and asks before it starts. Type `y` to approve. AIRK indexes nothing that you have not approved.
2. Repeat `index status` until it shows `Index: ready`.

Then search and read:

```console
airk search orchard --in Trip
airk read trip.txt --lines 1:1 --in Trip
```

3. `search` finds passages that contain every word and prints each with its file and place. This example shows the layout; it is not a captured run:

   ```text
   folder:Trip   1 folder   Index last checked 2 min ago, later changes may be missing   Coverage complete

     1  trip.txt  line 1  [misc, text]
        The orchard opens at nine.

   Total 1

   Refs  --json and --markdown give each citation a reference for airk read --ref and airk verify.
   ```

4. `read` opens a bounded passage of an indexed file, here line 1. To reopen exactly what a search found, run the search with `--markdown` or `--json` and pass a result's reference to `airk read --ref <reference> --in Trip`. `airk verify <reference> --in Trip` checks whether the file still has that place and content.

Add a folder of your own code the same way.

## Install

**If AIRK 1.9 is installed,** download the 1.10 standalone installer for your computer from [Downloads](https://airk.ioka.io/#downloads) and run it. The VS Code extension cannot use or upgrade 1.9. AIRK 1.10 does not read 1.9 indexes. Setup leaves the old indexes and settings where they are and starts with an empty folder list, so add your folders again, let AIRK index them anew and review agent access. [Moving from AIRK 1.9](installers/guide/upgrades.md#moving-from-airk-19)

**If you use folder exclusions in AIRK 1.10,** leave those folders in place while upgrading. After updating, run Refresh now and wait for it to finish before moving or renaming an excluded folder. If you already moved or renamed it, exclude its new path too. [Why this matters for agent searches](docs/releases/known-issues.md#moving-an-excluded-folder-before-the-first-refresh)

**For a new installation,** choose one package. Each works offline.

- **VS Code extension.** Install [AIRK: Local Search for Coding Agents](https://marketplace.visualstudio.com/items?itemName=iokaio.airk) from **Extensions** in VS Code 1.140 or later. It includes the AIRK installer for your platform. Then open **AIRK Nav** in the Activity Bar, choose **Set up AIRK** and approve the review. Offline, install the VSIX (the extension as one file) for your platform with **Extensions → … → Install from VSIX…**.
- **Standalone installer.** Use it to run AIRK without VS Code. It installs the AIRK service, the `airk` command and the browser pages.
- **Portable ZIP.** Run AIRK from an extracted folder without installing it. Follow the [portable instructions](installers/guide/installation.md#use-the-portable-zip) exactly, because AIRK refuses a folder that other accounts can use.

| Your computer | Standalone installer on [Downloads](https://airk.ioka.io/#downloads) | To install |
| --- | --- | --- |
| Windows x64 | `airk-<version>-x86_64-pc-windows-msvc-installer.exe` | Run the file |
| Mac with Apple silicon | `airk-<version>-aarch64-apple-darwin-installer.dmg` | For 1.10.4 or later, open the disk image and double-click **Install AIRK** |
| Mac with an Intel processor | `airk-<version>-x86_64-apple-darwin-installer.dmg` | For 1.10.4 or later, open the disk image and double-click **Install AIRK** |
| Linux x64, or Ubuntu under WSL | `airk-<version>-x86_64-unknown-linux-gnu-installer.tar.gz` | `tar -xzf <file>`, `cd` into the extracted folder, then `./install.sh` |

If macOS says it cannot verify **Install AIRK**, close the alert and download a fresh disk image for your Mac. If the alert returns, stop and report the message. For AIRK 1.10.3 and earlier, or to install from Terminal, use the [Mac installation steps](installers/guide/installation.md#install-the-standalone-package-on-a-mac).

No installer needs an administrator password or `sudo`. On a new Linux installation with a working systemd user manager, `./install.sh --login-startup` makes AIRK start when you sign in. To start it yourself, run `airk service start`. The Linux archive and the Mac disk image each hold a README with the full steps. The VSIX and the portable ZIP carry the same platform name. Opening a folder in VS Code does not index it: add it in Admin under **Folders** or with `airk folder add`. [Installation guide](installers/guide/installation.md) · [Upgrades](installers/guide/upgrades.md) · [Installation and recovery](docs/product/setup/service-installation.md)

## Connect a coding agent

Claude Code, Codex, GitHub Copilot, Grok and Google Antigravity connect through their own MCP client. MCP (Model Context Protocol) is the standard way a coding agent calls outside tools. In Admin or in VS Code, open **Agent setup** to review and save AIRK's MCP entry and to manage optional skills, for one client or for all of them at once. In a terminal, `airk mcp connect codex --in <folder-or-group>` does the same after a review, and `airk mcp config codex --in <folder-or-group>` prints the entry for manual setup.

Agents read only the folders that you share with agents. They connect to `http://127.0.0.1:<port>/mcp` without a token, so any process that AIRK admits under your OS account can request evidence from those folders.

The six read-only tools are `project_overview`, `search`, `read_source`, `map_change`, `related_code` and `airk_help`. [MCP tools](docs/product/interfaces/mcp.md) · [Agent setup](docs/product/setup/agent-integration.md)

## Use AIRK

- **Manual.** `airk help` in a terminal, or `airk open help` for the same Help in the browser.
- **Command line.** The [CLI guide](docs/cli.md), the [CLI reference](docs/cli-reference.md) with every command, and [running AIRK without VS Code](docs/headless-cli.md). The installer offers `rk` as a short name for `airk`.
- **Agents.** The [MCP tools](docs/product/interfaces/mcp.md) and [agent setup](docs/product/setup/agent-integration.md). In VS Code, use AIRK in an [ordinary window](docs/product/setup/vscode-extension.md); the [Agents window note](docs/agents-window.md) records the 1.9 experiment.
- **Everything else.** The [documentation hub](docs/README.md) has one route each for users, testers, contributors and agents.

## Evaluate AIRK

- [For reviewers](docs/README.md#for-reviewers): the 1.10.6 changes, earlier test records, security boundaries and design decisions.
- [Known issues](docs/releases/known-issues.md): every open issue with its workaround and status.
- [Testing guide](docs/testing/guide.md): try 1.10 yourself in VS Code or with the service alone, and send feedback.

## Contribute

Read [CONTRIBUTING.md](CONTRIBUTING.md) first, then the [architecture guide](docs/architecture/airk-architecture.md) for the components and their dependency boundaries. For scoped Clippy, persistent targets and timed local builds, follow the [local Rust workflow](CONTRIBUTING.md#local-rust-iteration). [Build tooling](scripts/README.md) documents the native producers and their verification. The [project history](docs/HISTORY.md) lists each effort and release in order.

AIRK is [Apache-2.0 licensed](LICENSE). Preserve [NOTICE](NOTICE), [third-party notices](THIRD_PARTY_NOTICES.md), original SPDX headers and dependency license bundles. Commits use the authorized human contributor's DCO sign-off.

<a id="development-and-records"></a>
**Research credits.** Arbiter research credits include [CoSQA (Huang et al., 2021)](https://aclanthology.org/2021.acl-long.442/), [CodeSearchNet (Husain et al., 2019)](https://arxiv.org/abs/1909.09436), ContextBench, [TechQA (Castelli et al., 2020)](https://aclanthology.org/2020.acl-main.117/), QASPER, HotpotQA and Requests contributors. The [Arbiter README](docs/history/campaigns/arbiter/README.md) records full authors, separate code/data terms and historical versus candidate use; [research notices](docs/history/campaigns/arbiter/ARBITER-RESEARCH-NOTICES.md) preserve the original attribution for that research. No raw research corpus is bundled, and acknowledgement of a candidate dataset does not assert training admission or qualified models.

## For AI agents

To answer questions about AIRK, read [docs/ai/README.md](docs/ai/README.md); [llms.txt](llms.txt) lists the same entry points. To change this repository, follow [AGENTS.md](AGENTS.md).
