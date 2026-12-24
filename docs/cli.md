# AIRK command-line guide

Use `airk` to add folders, check indexing and read cited evidence. The [CLI reference](cli-reference.md) lists every public command and option. Bundled Help matches your installation. Run `airk help` to open it or `airk help searching` for search examples.

1. [Install AIRK](product/setup/service-installation.md) and run `airk doctor`.
2. Run `airk folder add <path> --name <name>` and approve the review. Run `airk index status --in folder:<name>` to check readiness.
3. Run `airk search <query> --in folder:<name> --markdown` and copy a result's reference. Reopen it with `airk read --ref <citation> --in folder:<name>`, or check the saved file with `airk verify <citation> --in folder:<name>`. To find a definition, run `airk search <symbol> --match exact --kind definition --in folder:<name>`. For a known range, run `airk read <path> --lines 10:24 --in folder:<name>`.

A folder has its own index. A group is a named selection of folders or parts of folders. Use `--in folder:<name>` or `--in group:<name>` to make your selection explicit. Open Workbench with `airk open workbench`. See [running AIRK headless](headless-cli.md) and [agent setup](product/setup/agent-integration.md).

## Search and scripting

Search expressions are a preview. Pass an expression as one argument to `airk search --expr`, or use a plain query with typed options. See `airk help search-expressions`.

A command that supports `--json` writes one `airk.cli/1` document. [`airk batch`](cli-reference.md#airk-batch) reads and writes newline-delimited JSON with one reply per request. For a bounded read that returns a continuation, repeat the same request with `--continue <token>`. Use `--strict` where offered to fail when coverage, freshness or verification does not meet the read's requirements. Use `airk doctor --request <request-id>` to recover the outcome of a reviewed change when its reply is lost.

## Run commands with rk

Setup offers the optional `rk` shortcut for `airk`. Use `airk` if you chose a different shortcut or none at all. Open a new terminal after setup. On macOS and Linux, add `$HOME/.local/bin` to your `PATH` if needed. For a [portable ZIP](../installers/guide/installation.md#use-the-portable-zip), use its own launcher with `open`, then add and search folders in Admin and Workbench.

## Changing the CLI

The parser is in [`airkctl/src/cli.rs`](../crates/airkctl/src/cli.rs). The [native read adapter](../crates/airkctl/src/cli/reads/native.rs) builds typed requests for the [shared service evidence executor](../crates/airk-service/src/service_runtime/evidence_read.rs). Follow the [contributor checks](../CONTRIBUTING.md#agent-validation-matrix). After a parser change, regenerate the reference with `AIRK_WRITE_CLI_REFERENCE=1 cargo test -p airkctl --lib cli_reference` (set the environment variable separately in PowerShell).

## Earlier CLI contracts

To update 1.9 scripts, run `airk help moving-to-1-10`. For the original AIRK 1.8 and 1.9 procedure, read the [archived CLI guide](archives/cli.md).

<a id="reviewed-index-and-project-setup-in-188"></a>

[Reviewed index and Project setup in AIRK 1.8.8](archives/cli.md#reviewed-index-and-project-setup-in-188).
