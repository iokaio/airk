# AIRK command-line guide

`airk` is the command-line client for AIRK Service. Use it to add folders, build indexes, read evidence and configure MCP clients. The [CLI reference](cli-reference.md) is generated from the same parser as `airk <command> --help`. To change a command, read the parser in `crates/airkctl/src/cli.rs` and its owner. Evidence commands turn parsed arguments into typed operations in [the native read adapter](../crates/airkctl/src/cli/reads/native.rs). The [service executor](../crates/airk-service/src/service_runtime/evidence_read.rs) owns the shared evidence path. After a parser change, run `AIRK_WRITE_CLI_REFERENCE=1 cargo test -p airkctl --lib cli_reference` to regenerate the reference and review its diff.

1. Install AIRK for your platform. [Installation](product/setup/service-installation.md)
2. Verify the installation with `airk doctor`. Add one source folder with `airk folder add <path> --name <name>` and approve the review.
3. Check readiness with `airk index status --in <name>`. Use `airk search <query> --in <name>` to find a known term in that folder.
4. Use `airk read <path> --lines 10:24 --in <name>` to read a source range. A prior result's citation reference can be reopened with `airk read --ref <reference>` or checked with `airk verify <reference>`.

Where a command offers `--json`, it writes one `airk.cli/1` JSON document. Add `--strict` to `airk map`, `airk overview`, `airk read`, `airk search` or `airk verify` to fail with `strict_unmet` unless coverage, freshness and verification meet the read's needs. When one of the first four prints a continuation token, repeat the same command with `--continue <token>` for the next page. If you lose the reply to a reviewed change, `airk doctor --request <request-id>` shows whether it was applied.

For search expressions, a 1.10 preview, pass the expression as one argument.
For example, use `airk search --expr "'settlement date' NOT ext:.md" --in group:Payments`.
Use either an expression or the plain query and its match, kind and filter
options. See `airk help searching` for the expression syntax.

Use `airk group` to name scopes over folders and paths. Open the browser Workbench with `airk open workbench`. For agent setup, `airk mcp status` shows the endpoint and `airk mcp tools` lists the six agent tools over loopback HTTP. `airk mcp call` uses the same catalog under the named scope. `airk search` and `airk index status` use the service's typed owner reads. [Agent setup](product/setup/agent-integration.md) · [Running AIRK headless](headless-cli.md)

## Run commands with rk

The 1.9.0 installer offers `rk` as the default shortcut for the canonical
`airk` executable. For example, `rk service status` and
`airk service status` run the same CLI operation with the same arguments,
output and exit status. Help and executable identities may still say `airk`.
If `rk` already exists anywhere on PATH, interactive setup offers a different
alias name or no alias. Unattended setup automatically selects the first
available name: `rk`, then `rk1`, `rk2`, and so on. The installed
`airkctl-aliases.txt` records the selected alias. Windows uses a `.cmd` launcher;
macOS and Linux use a shell launcher. Examples below use the default `rk`;
substitute the selected name, or use `airk` when you chose no alias. The
canonical `airk` remains available with every choice. Earlier payloads may
only provide `airk`.

For an explicit choice, the Linux installer and macOS `Install AIRK.command`
accept `--cli-alias NAME` or `--no-cli-alias`. The Windows installer accepts
`/CLIALIAS=name` or `/NOCLIALIAS=1`; `/AUTOCLIALIAS=1` explicitly selects its
normal automatic choice. Choose only one alias option. An explicitly requested
occupied name refuses installation. Recovery uses the original saved choice:
do not add alias options to `--resume` (Unix) or `/AIRKOPERATION` (Windows).

After installation, open a new terminal. The following examples assume the
installation's command directory is on that terminal's `PATH`:

| Platform | Default installed shortcut | Example |
|---|---|---|
| Windows (PowerShell or Command Prompt) | `rk.cmd` beside `airk.exe` in the installed `bin` directory | `rk --help` |
| macOS | `~/.local/bin/rk` forwards to the installed `airk` | `rk --help` |
| Linux | `~/.local/bin/rk` forwards to the installed `airk` | `rk --help` |

On Windows, the installer uses its owned `bin` PATH integration. On macOS and
Linux, setup does not edit your shell profile. If `~/.local/bin` is not already
on `PATH`, invoke `"$HOME/.local/bin/rk" --help` directly, or add it for the
current shell:

```sh
export PATH="$HOME/.local/bin:$PATH"
rk --help
rk service status
```

To make that PATH change persistent, add the export to the startup file used by
your shell. Setup preserves existing commands when it selects another alias
or you choose no alias.

Portable packages leave PATH unchanged. From the extracted folder, run `.\rk.cmd` on Windows or `./rk` on Linux and macOS with `open`, `doctor`, `service stop`, `skills list`, `skills show NAME` or `skills guide CLIENT`. The launcher's `--help` displays the full CLI reference. Commands outside this list need an installed AIRK. [Use the portable ZIP](../installers/guide/installation.md#use-the-portable-zip)

## Earlier CLI contracts

**AIRK 1.8 and 1.9.** The command forms, fixtures and qualification below describe those releases. For current syntax use the [CLI reference](cli-reference.md).

The following sections describe the command line of earlier builds. For scripts moving to 1.10, use `airk help moving-to-1-10` and the [current reference](cli-reference.md).

## Complete read results in 1.8.7

The 1.8.8 working build adds [Lean/Rich reply selection](archives/product/interfaces/reply-detail.md): use
`--reply-detail lean|rich` on read aliases or `reply_detail` in tools-call/shell
JSON. This is independent of retained indexing detail. Omitting it preserves
the inherited defaults described below; conflicts with legacy projection flags
reject instead of choosing precedence.

CLI tool calls, dedicated read commands and Workbench plans share the MCP read handlers. Full results retain provenance, publication, readiness, coverage, continuations and error/retry details. `rk tools call airk_status` returns its MCP envelope, while `rk parse --execute '/status'` places the complete status result under `steps[].result`, including `query_concurrency`. The shell pretty-prints the same tool content. Defaults can differ between convenience commands; use matching arguments and [the parity audit](product/interfaces/read-interface-parity.md) when comparing results.

For explicit plans, put a JSON object in the `plan` field and pass the request through `rk tools call airk_parse --args-file request.json`. Do not encode the plan object as a string. Workbench's complete JSON/Markdown exports retain the full response; selected-evidence exports identify their selected subset.

MCP-compatible status results can report `status_timeout` with `index_error.stage: setup`, unknown readiness and null evidence. During the first five minutes after the service starts, `airk index status` reports `index_error.code: service_starting` with unknown readiness and null evidence instead of a timeout refusal, and exits 0; check again shortly. Later polls preserve that explicit setup-deadline outcome after already accepted work drains. Apply the existing bounded read-retry contract with the same scope; genuine setup failures and ordinary session cancellation retain their failure handling. See the [status contract](product/interfaces/mcp.md).

## Per-file profile metadata — P11a

The unpublished **1.8.8 P11a working build** adds an explicit opt-in to FileInfo:

```sh
rk info src/example.rs --include-profile-families --verification off

rk tools call airk_file_info --args '{"path":"src/example.rs","include_profile_families":true,"verification":"off"}'
```

Inside `rk tools shell`, enter the same JSON directly, without shell quoting:

```text
call airk_file_info {"path":"src/example.rs","include_profile_families":true,"verification":"off"}
```

MCP uses boolean `include_profile_families` on `airk_file_info` or its public
`file_info` alias. This is a FileInfo option, not an option for `read`, `outline`
or other path-taking commands. Omit the CLI flag to retain the existing
representation and validator. In tools/MCP JSON, omission or boolean `false`
preserves compatibility; a string such as `"true"` is invalid.

The report binds the exact applied file profile/publication and distinguishes
configured and published collection policy. Restricted Project callers receive
explicit unavailable policy observations. Reporting uses saved metadata; it does
not select a new profile, reindex, invoke producers or reopen originals. The
examples independently turn source verification Off; its default and controls
remain unchanged. Full/Terse encoding and Lean/Rich replies preserve the report.
A legacy validator cannot suppress a newly opted report; repeat an opted validator
with the same representation controls.

The console prints a banner, prompts and `Result:` before canonical JSON content;
it is not a JSON-only stream. One-shot tools calls retain the MCP envelope and
error flag. See the [profile-family guide](archives/product/indexing/profile-family-reporting.md) for the
18-family observations and [qualification evidence and limits](research/implementation-v190.md#p11a--local-phase-checkpoint-6-november-2026).
P11a qualification and primary review passed. P11a is accepted for unpublished local development; the working version remains 1.8.8.

## Identifier navigation

For a known type/function, use compact `rk symbol` first, scoped `rk refs` for textual uses, and `rk read`/`context` to inspect a selected location. `rk outline` reads one file's structure in source order. Search remains useful for concepts and supplementary passages, with bounded same-publication definition pointers where available.

`symbol` and `code-facts` keep exact matching by default; `--name-match suffix|contains` explicitly expands simple/qualified names case-sensitively. `--include-count` requests a qualified count, whose total can remain unknown under bounded scanning. `code-facts --path <file> --start-line N --end-line M` returns the facts whose own lines overlap that inclusive range (the definition containing a line, the calls inside a body); `--minimal` returns small rows with each fact's enclosing scope (`owner`) and states the file's path, content hash and provenance once. Search and refs accept indexed `--language` and `--evidence-kind code|document|configuration|unknown`, applied before candidate ranking rather than to a tiny returned top-k.

References add `--order index|path|code_first`, `--include-files`, `--include-count`, `--cursor`, `--limit` and `--max-bytes`. New selectors opt into a paged response; omitted selectors preserve the preceding response contract. Continue with the same identifier, scope, filters and ordering. File summaries count matching lines returned on this page, not every occurrence or every matching file. A too-small byte budget can produce an empty page with required bytes and a resumable cursor; terminal scan/absolute-record limits instead remain explicit coverage gaps. See the [developer guide](archives/product/interfaces/cli-developer-guide.md#identifier-investigations-and-bounded-discovery) for the full contract and examples.

## Conventions

- Ordinary one-shot commands print JSON on stdout. Help, text/CSV/Markdown exports and interactive `tools shell` have their own output formats. `airk session` is a framed protocol stream for one editor window.
- A failure exits non-zero and writes a message to stderr. Add `--output json` to get JSON results and a structured JSON error line instead. Query commands can return a typed busy or retry refusal while workers start; repeat the same call after the reported delay.
- Source files are never modified. Commands that change AIRK state (registering, configuring, pausing, purging) say so in their help.
- Agents can read the same help through MCP: `rk tools call airk_help --args '{"command":"search"}'`.

## Services, projects and scope

One **service** owns a control directory: its registry, job queue and worker
processes. In the current catalog, an **index** has an independent native backing
registration; a query **Project** is a saved group of reviewed folder rules from
one or more indexes. A legacy lowercase **project** is the source/data/collection
registration with a 64-character hexadecimal **binding**. These identities are
not interchangeable.

There are two ways to reach a service:

- **Installed service.** `airk` finds the installation from its install record. Start the service with `airk` (no arguments) or `rk service start`; `rk service status` and `rk service stop` report and stop it. Select a project with `--root <folder>`, plus `--data-dir` and `--collection` when they are not the defaults.
- **A service you start yourself** (development, tests, external supervisors). The private role `airksvc __airk_role service-foreground --runtime-dir <control>` runs the service in the foreground; it replaces `airk serve --runtime-dir` and is not a user interface. Then add `--service-runtime-dir <control> --service-project <binding> --root … --data-dir … --collection …` to project commands.

## Reviewed index and Project setup in 1.8.8

The working build activates authority-1 catalogs through the qualified native
installer. New indexes require the catalog setup flow; `init` and `service register`
cannot bypass it. Query Project rules are separate from
creating an index. [Reviewed setup](product/setup/service-project-setup.md) describes those
boundaries; [combined reads](product/interfaces/combined-reads.md) describes evidence selection.

Headless administration uses the same native methods as the editor. Save one
method JSON value in a file and run:

```console
rk service rpc --runtime-dir <control> --request-file <method.json>
```

For example, this read-only method lists a bounded first page of indexes:

```json
{"catalog_page":{"request":{"kind":"indexes","index_id":null,"project_id":null,"after":null,"expected_catalog_revision":null,"limit":16,"max_bytes":16384}}}
```

Use the returned revision and continuation for later pages; do not infer a
complete library from one page. Current setup follows these separate steps:

1. Read `"request_epoch"` through `service rpc` and retain its namespace/epoch.
   Choose one new 32-hex nonce for the request key. Submit
   `catalog_index_setup_draft` with a `selection` containing that key, the current
   `expected_catalog_revision`, `name`, `primary_root`, `data_root`, `collection`,
   `additional_roots` (an array of alias/path objects) and `setup_watch`.
2. Inspect the returned complete native `draft`, canonical registration and
   storage action. Only after review, send
   `{"catalog_index_setup_apply":{"draft":<exact returned draft>}}`.
   Keep the original draft and its request caller/key for
   `catalog_index_setup_receipt`; uncertain outcomes do not permit a new key.
3. Create a query Project with its folder rules in one `create_group` operation,
   using `catalog_preview` and explicit `catalog_apply` of the same
   request/preview digest. Change the rules later with `set_group_rules`, which
   replaces the whole set at `expected_scope_revision`. The complete method and request shapes are in
   [native metadata methods](../crates/airk-core/src/service.rs),
   [index setup](../crates/airk-core/src/catalog_setup.rs) and
   [catalog operations](../crates/airk-core/src/catalog_management.rs).
4. Select that grant explicitly with `--catalog-session <reviewed-session-json>`
   for one index or `--combined-session <reviewed-session-json>` for a Project
   selection. Do not mix these flags with root/data/collection/project selectors.
   Native validation still checks the grant, catalog revision and complete scope.
   Management and indexing jobs use the native backing registration separately.

These are raw metadata APIs: inspect the native `status` and complete receipt,
not just the CLI exit code. A ready index, a saved grant and a currently authorized
evidence session are distinct outcomes. Missing/expired receipts are unknown;
never regenerate request identities to replay an uncertain mutation.

For removal, request `catalog_source_mutation_draft` with the current index ID,
catalog revision and request key, and `change: {"operation":"retire_index"}`.
Review and explicitly apply its exact `request` and `preview_digest` through
`catalog_apply`, then read `catalog_receipt` using the original caller/key.
Retirement removes current references while preserving frozen grants; physical
cleanup has its own proof. See [guarded index retirement](product/setup/service-project-retirement.md).
The legacy `configure`/`unregister` path does not replace this catalog review.

## Legacy authority-zero registration examples

For current authority-1 indexes, source additions/removals and index retirement
require a reviewed `CatalogSourceMutationDraft` through `service rpc`, followed
by its exact apply and fenced receipt. Legacy `configure` operations such as
`unregister` refuse with `source_change_review_required`; retrying that request
does not replace review. Ordinary watch preferences remain separate from this
source-authority boundary.

The following retained commands apply to authority-zero services. They are not
setup instructions for new indexes in the current authority-1 catalog. Indexes
and settings live in the data directory; the source folder is only read.

```text
# A service you started:
rk --root /path/to/folder --data-dir /path/to/index --collection mydocs service prepare-registration   # read-only: prints the binding
rk --root /path/to/folder --data-dir /path/to/index --collection mydocs service register --runtime-dir <control>
rk projects --runtime-dir <control>

# The installed service (the default data directory is used when --data-dir is omitted):
rk --root /path/to/folder init
rk projects
```

Then queue indexing with `rk <scope> index`. Run `rk <scope> watch on` to keep the index current, and check progress with `rk <scope> tools call airk_status --args '{}'`.

On macOS and Linux, keep the data directory private to your account (for example `mkdir -m 700`). AIRK creates new storage directories with mode 0700 and never changes the permissions of an existing one. If other accounts may be able to read a project's storage, the pre-split `runtime inventory` reports a `storage_not_private` warning for it (reachable only through the interim setup role until its `airk` replacement); registration is not refused. The source folder and the data directory must not contain each other. To remove a project's index and settings, leaving the sources untouched, run `rk <scope> configure --stdin` with `{"operation":"unregister"}`.

## Command families

Current MCP clients use the service's authenticated HTTPS endpoint.
`rk agents connect` enrolls a reviewed selection and writes AIRK's entry for
Codex, Claude Code or VS Code; `agents list`, `repair`, `remove` and `verify`
classify, fix, remove and probe those entries. Writing an entry does not prove
that a client connected. See [native agent setup](product/setup/agent-integration.md#native-setup-output).
The `mcp` and `bridge` stdio commands are retired.
After complete known-client migration, current installation must finish native
legacy-launcher cleanup and retire all approved superseded executable versions,
including later modern-to-modern updates. Preserve the selected runtime and all
source/index state; blocked cleanup leaves a resumable incomplete transaction.

| Family | Commands | Purpose |
|---|---|---|
| Service | `service start`, `stop`, `restart`, `status`, `health`, `shutdown`, `logs`, `abandon-lifecycle`, `register`, `prepare-registration`, `prepare-configuration`, `prepare-storage`, `record-error`, `rpc`, `requests …` | Run and manage the service and its registry |
| Projects | `projects`, `init`, `index`, `inspect`, `pause`, `resume`, `watch`, `settings`, `configure`, `status` | Register, index and configure projects |
| Evidence | `search`, `files`, `read`, `info`, `outline`, `symbol`, `imports`, `facts`, `refs`, `context`, `changes`, `code-facts`, `relationships`, `parse` | Read-only, cited queries; `parse` plans or runs multi-step requests |
| MCP tools | `tools list`, `tools help`, `tools call`, `tools shell` | Canonical tool discovery and reads from the terminal; current agent transport is native HTTPS |
| Agents | `agents endpoint`, `info`, `list`, `connect`, `repair`, `remove`, `verify`, `credential`, `launch`, `revoke` | Agent connections and their configuration entries for Codex, Claude Code and VS Code |
| Other | `version`, `session` | Version document and the per-window framed session |

The pre-split `runtime …`, `setup`, `uninstall`, `host` and `service legacy …` operations are not `airk` commands. Until the Phase 7 setup role and installer replace them (U93, a non-shippable interim), they are reachable only as `airksvc __airk_role setup-interim <arguments>`. Some were renamed: `runtime http-*` became `airk agents …` (`runtime http-trust` and `http-issuer-rotation`, and their later `airk service trust|issuer-rotation`, were removed with loopback TLS by local trust plan C on 23 November 2026), `setup` enrollment became `agents connect`, `runtime lifecycle` became `service stop|restart`, and `runtime inspect|diagnose` became `service status`. `mcp`, `bridge`, `service session`, `service console` and `runtime launch` are retired.

## Tests

`crates/airk-cli/tests/cli_commands.rs` exercises the query and management commands through `airk` against a private service started with the `service-foreground` role. For commands that need an installed runtime, a login manager, legacy state or an editor, it names the native test or qualification script that covers them, and it fails if any command in the reference has no listed test.
