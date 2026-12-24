# Running AIRK headless

For headless use, install AIRK with the [standalone installer](product/setup/service-installation.md). Run `airk doctor` and `airk service status` to check the installation.

Add folders with `airk folder add <path> --name <name>` and approve the review. Check each index with `airk index status --in <name>`. Use `airk overview`, `airk search`, `airk read`, `airk map` and `airk verify` for evidence. Add `--json` for the CLI JSON envelope. The [CLI reference](cli-reference.md) describes each command and selector.

Connect a coding agent with `airk mcp connect <client> --in <folder-or-group>` once you have shared the folder with agents. Use `airk mcp test <client>` to test the reviewed entry against AIRK. [Agent setup](product/setup/agent-integration.md)

The portable ZIP opens the browser pages and offers `open`, `doctor`, `service stop`, `skills list`, `skills show NAME` and `skills guide CLIENT` through `.\rk.cmd` on Windows or `./rk` on Linux and macOS. [Use the portable ZIP](../installers/guide/installation.md#use-the-portable-zip)

## Earlier headless feature map

**AIRK 1.8 and 1.9.** Use the 1.10 commands above for a current headless setup.

The following tables document earlier AIRK command-line and editor features. For current work, use the commands above and the parser reference.

## Feature map

**AIRK 1.8 and 1.9 feature inventory.**

| Extension feature | Headless equivalent |
|---|---|
| Start, stop and inspect the service | `airk service start` or `rk service start`; `rk service stop`, `restart` and `status`. From a local build, the private role `airksvc __airk_role service-foreground --runtime-dir <control>` runs a foreground service for development and tests |
| Set up a new index and query Project | Use `service rpc` with native catalog draft, review, apply and receipt methods; see [AIRK 1.8.8 headless setup](archives/cli.md#reviewed-index-and-project-setup-in-188). Legacy `init`/`service register` cannot create new indexes in an authority-1 catalog. |
| List projects | `rk projects` (installed runtime) or `rk projects --runtime-dir <control>` |
| Index, pause, resume, watch | `rk <scope> index`, `pause`, `resume`, `watch on`/`watch off`, `inspect` |
| Project settings | `rk <scope> settings <view>` to read; `configure --file`/`--stdin` to change |
| Search and navigation | `search`, `files`, `read`, `info`, `outline`, `symbol`, `imports`, `facts`, `refs`, `context`, `code-facts`, `relationships`, or any tool through `tools call` |
| Workbench evidence plans | `rk <scope> parse "<request>"` (plan only) and `--execute` |
| Agent connection | `rk agents connect --client claude` (or `codex`, `vscode`) writes AIRK's entry; use `rk scope default` to set a workspace default (see [agent integration](product/setup/agent-integration.md#connect-from-a-terminal)); `airk agents list`, `airk agents repair` and `airk agents remove` manage entries. Check a scoped read over the loopback HTTP connection |
| Management status and logs | `rk service status`, `service health`, `service logs`, `service rpc`, `tools call airk_status` and `airk_diagnostics` |
| Retire an index | Prepare `catalog_source_mutation_draft` with `change: {"operation":"retire_index"}`, then explicitly apply its exact native request and preview digest through `catalog_apply`; inspect the exact receipt. [Retirement and physical cleanup](product/setup/service-project-retirement.md) are separate. |
| Inspect, install or remove AIRK | In AIRK 1.8 and 1.9, `airk service inventory` listed locations, `airk service setup` installed a portable copy and `airk service uninstall` described removal. For 1.10 use [installation and recovery](product/setup/service-installation.md) or [`airk service repair`](cli-reference.md#airk-service-repair). |

Use `--index` or `--set` to select the index or set for a read, or save a workspace selection with `airk scope default`. A native CLI read can infer the single index covering the working folder. An MCP read with only a workspace path needs a saved default. [Scope and agent setup](product/setup/agent-integration.md#select-scope-and-provision-the-actual-client)

## Editor-only features

**AIRK 1.8 and 1.9 editor guidance.**

Headless reads and executed plans retain the same complete native results as MCP and Workbench. Direct status/diagnostics include configured `query_concurrency`; completed plan steps carry that field inside their result. CLI `tools call` preserves the MCP envelope and the interactive tools shell renders its text content. See [read interface parity](product/interfaces/read-interface-parity.md) for all operations, input defaults, scoped observations and result/export limits.

Status replies can carry the explicit `status_timeout` setup stage with unknown readiness and null evidence. Later polls retain that deadline outcome after accepted setup work settles. Genuine setup failures and ordinary session cancellation keep their failure behavior; follow only the bounded typed read-retry contract with the original scope.

These belong to the editor integration and have no headless meaning:

- the first-use setup review;
- the `airk.runtime.nativeExecution` gate;
- the main Workbench editor, Management and Help, including saved Workbench sessions;
- the editor's terminal-command integration and **Remove Terminal Command**;
- reporting the extension's uninstall cleanup result.

## Known gaps

**AIRK 1.8 and 1.9 evidence gaps.** See [current known issues](releases/known-issues.md) for 1.10.

- **Guarded maintenance** (rebuild, repair and verify previews with plans) has no dedicated command. The extension creates and executes plans through `service rpc` requests (`plan_create`, `plan_items`, `plan_execute`). Headless users can send the same JSON with `rk service rpc --runtime-dir <control> --stdin`, but there is no friendlier wrapper yet. `rk index --full` deliberately refuses and points to this path.
- **Durable request retries** use `rk service requests prepare|list|retry|forget`, which exposes the raw request model.
- **Current catalog setup and retirement** use `service rpc` with the native
  catalog contracts; there is no dedicated friendly CLI wizard. A successful
  metadata transport exit is not proof of application success: inspect the
  returned native `status`, complete receipt and readiness/cleanup observations.

These gaps are recorded for a follow-up; the CLI is not claimed to be friendlier than the extension for them.
