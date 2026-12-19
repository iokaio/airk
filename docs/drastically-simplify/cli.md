# Command line reference for AIRK 1.10.0

[Plan and decisions](../drastically-simplify.md) · [Design gallery](README.md) · [Installer sequence](implementation-plan.md#internal-installer-sequence)

## CLI for people, scripts and coding agents

**Keep `airk` as the executable and `rk` as the optional installer shortcut.** A developer should be able to type `rk map settlement_date`, a build script should be able to check the same evidence without parsing terminal text, and a coding agent should be able to request it directly or through MCP. All three use the same native read, scope checks and budgets.

This section proposes the complete public 1.10 command surface. For commands that work today, use the [generated 1.9 reference](../cli-reference.md) and the installed client's `--help`. Examples below illustrate the proposed interface. They do not establish a new wire or storage contract.

[Open the web UI](product-design.md#opening-the-browser-from-the-cli) · [Help](product-design.md#offline-help) · [Shortcut](#installation-and-the-rk-shortcut) · [Terminal preview](#what-the-terminal-looks-like) · [Reads](#five-everyday-commands) · [Refresh](#refresh-before-a-read) · [Options](#one-vocabulary-for-scope-filters-and-pages) · [Administration](#administration-without-raw-service-requests) · [Scripts](#script-and-agent-interface) · [Agents](#one-investigation-two-agent-entry-points) · [Migration](#replacing-the-19-cli)

### Installation and the rk shortcut

See the [native shortcut screen](shortcut.png). Both managed installation routes present the [existing alias choice](../cli.md#run-commands-with-rk) in the native setup review. Keep `airk` available with every choice.

```text
Command line                              airk
Shortcut     (•) rk    ( ) Custom [          ]    ( ) None
             rk is available. Both commands use the same installation.

After setup  Open a new terminal and run rk version
```

- If `rk` is occupied, identify the conflict and offer a free name or no shortcut. Unattended automatic setup tries `rk`, `rk1`, `rk2` and so on. Refuse an explicitly requested occupied name. Never replace someone else's command.
- Preserve [Windows setup](../../installers/windows/airk-service.iss) options `/CLIALIAS=rk`, `/AUTOCLIALIAS=1` and `/NOCLIALIAS=1`. Retain `--cli-alias rk` and `--no-cli-alias` on macOS and Linux. A resume uses the saved choice.
- Keep the selected launcher and `airkctl-aliases.txt` through repair, upgrade and a later VSIX install. Show the actual path, selected name or “none” and any PATH instructions in the receipt and `airk doctor`. Remove only an owned shortcut during native uninstall.
- Use `rk` for human examples. Scripts and agent integrations should invoke the verified `airk` executable directly, preferably by absolute path. This avoids shell aliases, Windows `.cmd` quoting and an assumed shortcut name.

**Portable ZIP.** From the extracted root, use `.\rk.cmd open` on Windows or `./rk open` on Linux and macOS. Substitute `doctor`, `version`, `help upgrades` or `service stop` for `open` as needed. Keep the explicit path even if an installed `airk` or `rk` exists. The launcher binds to the extracted pair and its private storage. Never register the shortcut or mutate PATH. See [portable startup](installation-and-migration.md#run-the-portable-zip) and [existing VSIX instructions](installation-and-migration.md#if-you-already-installed-the-vsix).

### What the terminal looks like

With no arguments, show the short help below. Do not start a service, scan a folder or enter a shell. The first five verbs cover the daily work.

```text
$ rk
AIRK    Search local code and documents

Usage   rk <command> [arguments] [options]

  overview    What is in this project?
  search      Where does a name, phrase or requirement occur?
  map         What might this change affect?
  read        Show the code, section, slide or cells behind a result.
  verify      Does this citation still match the saved source?

Browser       open     Launch Workbench, Admin or Help
Manage        folder   group   index   job   service   doctor   records
Automate      batch    mcp     skills
Discover      help     version   completion

Try    rk map settlement_date
       rk search "settlement date" --in group:Payments --sort code-first
       rk help map
```

```text
$ rk map settlement_date --in group:Payments
Payments   3 folders   Index current   4 sources verified   4 selected

  Edit site           exporter/src/csv.rs:87–89                  8ab71e2
                      Observed assignment to column two using submitted_at.
  Requirement         payments/Payments.xlsx  Payouts!D18        73be801
                      Settlement date means the bank posting date.
  Test                exporter/checks/test_csv_export.py:27      8ab71e2
                      Checks the source spelling. Not run.
  Possible consumer   importer/tests/payout.rs:31                35c80bd
                      Inferred from a fixture expecting submission date.

Open question   Will the importer accept changed v1 output?
More            rk map settlement_date --in group:Payments --continue p_7Bk2
```

Match the [PowerShell study](console.png). Print a shell-appropriate continuation example with the original options. Wrap long paths without losing characters. Honor `NO_COLOR`, disable decoration when redirected and never require a pager.

### Five everyday commands

The examples assume names resolve uniquely unless qualified. Payments is the group, Exporter, Specs and Importer are its indexed folders and `ref_42` stands for a citation returned by a search. The tables omit the leading `rk`. Angle brackets mark required values and square brackets mark optional parts. Each example is a separate invocation. A script can get the exact accepted options, limits and output schema from `airk help <command> --json`.

| Command | Behavior |
| --- | --- |
| `overview [component]` | Use `--brief` for the [compact briefing](project-profile.md#the-compact-briefing) in text, JSON or Markdown. Summarize the stack, components, interfaces, tests, decisions and gaps. Use `--at <indexed-path>` instead of a component to start from a known file. Narrow with `--focus locations`, `stack`, `components`, `interfaces`, `dependencies`, `deployment`, `tests`, `guidance` or `requirements`. Cite the supporting declarations. |
| `search <query>` | Search terms across code and documents. Use `--match terms` by default. Use `--match phrase` for contiguous text, `--match exact` for an identifier or requirement ID, and `--kind` to restrict hits to `definition`, `reference`, `file` or `text`. Shell quotes alone only group arguments. |
| `map <target>` | Accept a symbol, indexed path, path and line, phrase or requirement ID. Return the diverse change map. Use `--focus callers`, `callees`, `tests`, `contracts`, `consumers` or `trace` to follow one relationship. `map --change <description>` accepts a written change instead of a target. Suggested checks never run. |
| `read <path>` or `read --ref <citation>` | Retrieve a bounded original passage. Use `--lines 81:97`, `--outline`, `--section "Export rules"`, `--slide 4` or `--sheet Payouts --range D18`. A worksheet also accepts `--row 18 --column "Field"` when the header is unambiguous. Reject incompatible selectors. Return only the requested cells. |
| `verify <citation>` | Recheck scope, revision and saved source bytes. Report current, moved, changed, missing or unchecked where authorized. An opaque citation is a pointer with no access rights. A denied read discloses no source details. |

```console
rk overview --brief --in group:Payments --json
rk overview --in group:Payments --focus interfaces
rk overview --in Exporter --at src/csv.rs --focus tests
rk search "settlement date" --in group:Payments --match phrase --sort code-first --exclude-ext .md
rk search PAY-1047 --in group:Payments --ext .xlsx --ext .docx
rk map write_payout_row --in Exporter --focus tests
rk map src/csv.rs:89 --in Exporter --markdown
rk read src/csv.rs --in Exporter --lines 81:97
rk read Payments.xlsx --in Specs --sheet Payouts --range D18
rk verify ref_42 --in group:Payments
```

### Search and save locations from the CLI

Use `airk` or the optional `rk` shortcut. Start with the [Work tree above](search-and-locations.md#search-selected-repositories-and-subfolders). The first two commands show what is available without searching file contents.

```console
rk folder tree --in Work --repos-only
rk folder tree --in Work --path specs --depth 2 --json
rk search PAY-1047 --in Work --path specs/Payments --ext .xlsx
rk search PAY-1047 --in Work --repo apps/payments-api --repo apps/payments-ui --code-only
rk search PAY-1047 --in Work --repo apps/payments-api --path specs/Payments --exclude-path specs/Payments/Drafts --exclude-ext .md --sort code-first
```

Save the last location choice as **Payouts**. Use qualified paths when defining a group so the same syntax works across several indexed roots. These examples assume interactive review of changes.

```console
rk group create Payouts --repo Work:apps/payments-api --path Work:specs/Payments --exclude-path Work:specs/Payments/Drafts
rk group list
rk group show Payouts --json
rk search PAY-1047 --in group:Payouts --exclude-ext .md --sort code-first
rk search PAY-1047 --in group:Payouts --path apps/payments-api/src --language rust --json
rk group edit Payouts --repo Work:apps/payments-ui
rk map settlement_date --in group:Payouts --focus tests
rk search settlement_date --in group:Payments --path Exporter:src --path Importer:tests --type code --type tests
```

The first group search should reproduce the direct mixed search at the same revisions. The next command searches only Rust source under the API's `src`. Editing Payouts adds the UI to future searches. The last example uses two members of the separate **Payments** group.

| Option | Rule |
| --- | --- |
| `--in <folder-or-group>` | Establish the base once. `folder tree` shows only locations available there, with their relative paths, owning folder IDs, repository indicators, coverage and continuation. `--repos-only` lists detected roots at any depth. `--depth N` bounds displayed levels. |
| `--path <directory>` | Include an indexed subtree. Repeat for several. Paths are literal, relative to the indexed root, even inside a group. Use `/` between components and quote spaces. |
| `--repo <directory>` | Include one detected repository up to its nested boundaries. Repeat or mix with `--path`. Use `.` for the indexed root itself when it is a repository. |
| `--exclude-path <directory>` | Subtract a subtree from all inclusions. Repeat as needed. A request cannot undo an exclusion in the base group. |
| `<folder>:<directory>` | Qualify any location with the registered folder name or stable ID. Qualify `--repo`, `--path` and `--exclude-path` when defining groups or narrowing a base that spans multiple roots. Reject ambiguous names, absolute paths, traversal, wildcards and locations outside the base. |

Use the location options on all five reads and once per `batch`. They also carry into `open workbench`. A read or verification target must be inside the effective selection. Use the result filters and sorting below on `search` and `map`. In `batch`, each search or map can set its own result filters inside the shared locations. Return the effective locations, exclusions, filters, revisions and coverage in JSON. Provide the same choices in command help and completion. Reject malformed selectors with exit 2 and unavailable selections with exit 1. Never drop a bad selector and run the rest.

### Refresh before a read

```console
rk index status --in group:Payments
rk search "settlement date" --in group:Payments --refresh
rk map settlement_date --in group:Payments --refresh --strict --json
```

Return [freshness and coverage](search-and-locations.md#index-freshness-and-source-verification) per indexed folder, last reconciliation time, pending changes when known, and any active job from `index status`. Source verification belongs to the cited read. A Search or Map reply carries both kinds of evidence and a separate coverage status.

`--refresh` explicitly asks the CLI to run the same incremental job as `index refresh --wait`, then read the resulting publication. Validate the entire request and authority to refresh every named folder before submitting. Restrict it to a whole indexed folder or a group of whole folders the caller can refresh. A narrower selection, including an exclusion, requires a separate authorized folder refresh first. Result filters like `--ext` still apply only to retrieval. Do not broaden a partial group to its parent.

Only `search` and `map` support this convenience. Reject it with `--continue`, in a read-only batch and in MCP. Refresh once on the first request, then paginate the resulting snapshot without the flag. A repeat starts a new search. If a job fails or times out, exit nonzero, preserve its receipt and any available job ID, and report the prior snapshot separately. Never silently serve the old results as fresh. For a script with restricted read access, use separate job and read steps under the appropriate permissions.

### One vocabulary for scope, filters and pages

- **Where.** `--in <folder-or-group>` accepts one authorized name or stable ID. Without it, resolve the approved default for the working directory, then a unique covering folder. A named default that became unavailable must fail closed. Show the resolved scope. Use `group:` or `folder:` to disambiguate a name, or pass its stable ID. Never fall back to all folders. Resolve relative paths inside that selection. If two members have the same path, require the exact member or a citation.
- **Which results.** Repeat `--type`, `--language`, `--ext` or `--exclude-ext`. Types are `code`, `tests`, `configuration`, `documents` and `misc`. `--code-only` includes test code. `--hide-documents` leaves configuration visible. Repeat `--exclude-type` to remove categories, for example `--code-only --exclude-type tests`. Exclusions win. Use the [Workbench filter rules](search-and-locations.md#sort-filter-and-continue) before paging.
- **Order and size.** `--sort` accepts `best`, `code-first`, `documents-first`, `category` or `path`. Default to four results for Map change and eight for Search. Use the same defaults in Workbench. `--limit N` sets a page size within advertised bounds. Repeat the request with `--continue <token>` for the next page. Preserve stable ordering and the original scope, settings and revisions. An expired token returns a typed error and a fresh-start suggestion.
- **How much to trust.** `--strict` requires current saved evidence and complete coverage of the requested operation within its scope. For discovery reads, also require reconciled index freshness. Exact citation verification checks the named source independently. Refuse stale, unchecked or budget-limited answers while retaining permitted partial results. An ordinary next page is separate from a coverage gap. A script needing every page must also exhaust the continuation. Even a complete search cannot prove there are no other consumers.
- **How much work.** `--timeout <duration>` and `--max-bytes N` can reduce the service limits. Use `--detail` for supporting reasons, rule IDs and provenance. Refuse unsupported option combinations with the nearest valid example.

### Administration without raw service requests

Keep administration available without VS Code. The verbs below are the complete proposed public management surface. Each row lists the subcommands under one noun. An unknown or incomplete command shows relevant help and exits 2 without changing anything.

| Family | Subcommands and purpose |
| --- | --- |
| `folder` | `list`, `show <folder>`, `tree --in <scope>` with [location options](#search-and-save-locations-from-the-cli), `add <path> --name <name>`, `edit <folder>`, `remove <folder>`. Use `--storage <path>`, repeated `--exclude <pattern>` and `--watch on` or `--watch off` on add or edit. Use `--rename <name>` on edit. [MCP availability](#manage-shared-mcp-availability) has separate edit options. Removal unregisters a folder and preserves source files. Use `index purge --in <folder>` separately to remove derived index data with a reviewed preview. Keep records and source files. |
| `group` | `list`, `show <group>`, `create <name> <locations>`, `edit <group>`, `remove <group>` and `default --workspace <path> --in <scope>` (or `--clear`). Use `--member <folder>` for whole folders, `--path` or `--repo` for parts of folders and `--exclude-path` for exceptions. Repeat and combine as needed. On edit, `--add <folder>` adds a whole folder and location options append rules. Use `--remove <rule-id>` from `group show` or `--rename <name>`. Preview the resulting locations before applying. Reject empty groups and nested groups. A group grants no new access. |
| `index` | `status`, `refresh`, `rebuild`, `pause`, `resume`, `watch on`, `watch off` and `purge` for an explicit `--in` selection. Groups with partial folders are for reads. Reject index mutations against them and name the authorized folder commands for review. Refresh is incremental. Rebuild previews disk cost and preserves the previous publication until success. Watch, purge and storage changes target one folder. A purge of an unregistered index requires its retained ID. |
| `job` | `list`, `show <id>`, `wait <id>` and `cancel <id>`. Index work returns a job ID. `--wait` on refresh or rebuild waits for the same job. A client timeout stops waiting and leaves the job recoverable. |
| `service` | `status`, `start`, `stop`, `restart`, `logs`, `settings` and `repair`. Settings show current values. Set `--login on` or `--keep-running on` for sign-in or persistent MCP operation, and `off` to disable either. Respect a saved Stop. Installer-owned repair uses the verified native path. |
| `open [page]` | [Open the service web UI](product-design.md#opening-the-browser-from-the-cli). Choose `workbench`, `admin`, `diagnostics` or `help`. Use `--url` to print the local address without launching a browser. |
| `doctor` | Diagnose the matched pair, actual shortcut, service, effective scope, storage and index readiness. `--request <id>` looks up the receipt for an uncertain operation. No automatic repairs. |
| `records` | `list`, `show <id>` and `export <id>` preserve authorized 1.9 records and trails. Export goes to standard output. No new agent history. |
| `help`, `version`, `completion` | [Offline Help](product-design.md#offline-help) covers commands, topics, free-text searches, `--all` and `--json`. `help --web` opens the browser manual. `version --json` reports local capabilities even when stopped. `completion <shell>` prints a script for PowerShell, Bash, Zsh or Fish without editing a profile. |

**First run in a terminal.** A person reviews the source, estimated storage, exclusions, watching and exact change before applying it. The same native catalog review used by Admin governs the CLI. Adding a folder from a noninteractive stream never counts as consent.

```text
$ rk folder add ./exporter --name Exporter --exclude target/ --watch off
Source       D:\work\exporter
Storage      Private AIRK index   ·   estimated 18 MB
Exclusions   target/ plus standard exclusions
Watching     Off
Approve this folder and start indexing? [y/N] y
Submitted    job_27    Request req_83

$ rk job wait job_27 --timeout 2m
Ready        Exporter    Revision 8ab71e2
```

For reviewed changes, `--preview --json` returns the exact proposal and a request identity. After review, repeat the operation with `--apply <request-id>`. Bind approval to the account, inputs, target, catalog revision and expiry. Refuse changed drafts. Require `--confirm <current-name>` as well for removal or purge. For skill removal, confirm the selected client. Never allow `batch` to submit approvals. On noninteractive input refuse a review-dependent write that lacks its matching approval. Ordinary reads never prompt. An explicitly requested routine refresh of an approved folder needs no new folder grant.

### Manage shared MCP availability

Use the protected management CLI or [Admin](browser-access.png) to choose what **every** local MCP client and equivalent HTTP tool caller may read. The [terminal example](console-access.png) shows the difference between availability and a client's default.

```console
rk mcp access list
rk folder edit Work --mcp on --mcp-exclude specs/Payments/Drafts
rk folder edit Personal --mcp off
rk mcp connect codex --in group:Payouts
rk mcp test codex
```

- `mcp access list` reports each indexed folder's on/off state, pending review and exceptions to the local user. `folder show <folder>` shows the same details for one folder. These management reads are absent from the public MCP catalog.
- Use repeatable `--mcp-exclude <relative-directory>` to add an exception and `--mcp-remove-exclusion <relative-directory>` to remove that exact exception. Reject conflicting edits, unknown removals and paths outside the folder. A parent exclusion still wins. Apply the enablement and all exceptions together after a single review. Switching off retains the exceptions. Use the same preview and approval protocol for scripts.
- `--exclude` keeps files out of the index. `--mcp-exclude` keeps indexed material out of the shared tool results. `--exclude-path` narrows a search or group. None of these can override a broader denial.
- `mcp config` previews and `mcp connect` saves the default search location for a client. Show the shared policy separately. Reject an unusable default and warn on partial coverage. Connecting, testing or disconnecting never changes availability. A client can select another available location by changing its configuration.

### Install and manage skills

**One command can install the available collection.** `rk skills install codex --all` shows the personal destination, who else may discover it, the names and the exact changes. Confirm once. The [Admin review](agents-install.png) and [PowerShell](console-skills.png) use the same local operation. The release supplies the packages. A live MCP connection, marketplace or other agent is unnecessary.

```console
rk skills list
rk skills show airk-review --guide
rk skills guide codex airk-review
rk skills install codex --all
rk skills list --client codex
```

| Command | Contract |
| --- | --- |
| `skills list [--client <client>]` | List shipped names, purposes, versions and recommended status. With a client, inspect the local destination and show installed, missing, older, modified and conflicting entries. Keep discovery and a verified retrieval separate. |
| `skills show <name> [--guide]` | Show a release package's purpose, contents and verification details, or print its [on-demand procedure](skills.md#how-a-guide-works). |
| `skills guide <client> [name]` | Show the client's setup, manual copy, reload, invocation and removal instructions. Output only. |
| `skills install <client> <selection>` | Choose `--all`, `--recommended` or one or more exact names, for example `rk skills install codex airk-plan airk-review`. Require one selection form. Add missing copies only. |
| `skills update <client> <selection>` | Preview a version change for previously installed, unchanged AIRK copies. `--all` selects managed installations. Never add newly published names in an update. |
| `skills remove <client> <selection>` | Preview removal of selected, unchanged managed copies. For scripts, `--confirm <client>` confirms the displayed target in addition to the reviewed request identity. Preserve unrelated and customized files. |

Use the [client's personal folder](mcp-and-skills.md#help-examples-by-client) by default. For example, `rk skills install claude --all` targets Claude Code. The optional `rk` shortcut and `airk` behave identically. Offer `--shared` on client-specific list and management commands for clients verified to read `~/.agents/skills/`. Show when the default already uses that directory. Check discovery overlap and warn about higher-priority copies. Resolve paths locally. Do not accept arbitrary installation destinations. `--all` never selects other clients.

For automation, `rk skills install codex --all --preview --json` returns the exact proposed set and request ID. After review use `rk skills install codex --all --apply <request-id> --json`. Bind the request to release, destination, existing file identities and actions. Reject a changed plan. A rerun with all requested versions current succeeds without writes. When conflicts remain, offer the safe subset explicitly and report every skipped item. For an incomplete request, return exit 1 and `ok=false` with the actions taken and the items left to review. See [recovery and removal](skills.md#install-all-in-one-review). No skill management operation is available through `batch` or an MCP write.

### Script and agent interface

| Family | Subcommands and purpose |
| --- | --- |
| `batch` | `batch --input <file-or-dash>` reads newline-delimited JSON from a file or stdin. Only the five everyday reads are eligible. |
| `mcp` | `status`, `access list`, `config <client> --in <scope>`, `connect <client> --in <scope>`, `test <client>` and `disconnect <client>` handle reviewed setup. `tools`, `describe <tool>` and `call <tool> [--in <scope>] --input <file-or-dash>` expose the public read catalog to local callers. |
| `skills` | `list`, `show` and `guide` are read-only. [Install, update and remove](#install-and-manage-skills) use explicit reviewed local actions. |

**Output contract for discussion.** Default to readable text. `--markdown` on evidence reads produces the exact citation preview for a review or pull request. On Search or Map, `--select 1,4` restricts Markdown to one-based positions on the current page. Reject invalid positions and disclose the subset. `--json` produces one UTF-8 JSON document on stdout with no color, prompts or progress. Preserve the complete native response under `data`, including omission counts, retries and source checks. Keep batch mode explicitly line-oriented. Reject `--json` together with `--markdown`. On failure keep any authorized partial data, set `ok` to false and include a typed `error`. Human diagnostics go to stderr. A startup failure may produce no JSON, so callers must check process status too. Do not silently wrap a legacy protocol or change its existing schema.

A proposed abbreviated `airk search PAY-1047 --in group:Payments --json` reply follows. The identifiers are illustrative. The full reply retains per-member revisions and verification details.

```json
{
  "schema": "airk.cli/1",
  "ok": true,
  "command": "search",
  "data": {
    "scope": "group:Payments",
    "coverage": "complete",
    "index_freshness": "current",
    "results": [
      {
        "ref": "ref_42",
        "path": "Requirements.xlsx",
        "sheet": "Payouts",
        "cell": "B27",
        "revision": "rev_71",
        "source_verification": "verified",
        "match": "PAY-1047"
      }
    ],
    "continuation": null
  }
}
```

No matches is success with an empty list. An inaccessible scope, failed read or expired cursor is an error. For example, if a publication changed between pages, the CLI exits 1 and reports why the caller must start a new search.

```json
{"schema":"airk.cli/1","ok":false,"command":"search","error":{"code":"stale_continuation","retryable":false,"message":"The index changed. Start a new search."}}
```

Keep the useful [exit classes](../../fixtures/split/i2/exit_codes.json) even though command names change. Scripts branch on the numeric exit and stable error code, never localized prose.

| Exit | Meaning and next action |
| --- | --- |
| 0 | Completed as requested. Inspect coverage, results and continuation. For a submitted job, check its terminal status separately. |
| 1 | Refused or failed read, unmet strict check or incomplete skill operation. Inspect the typed reason and any per-skill outcomes. |
| 2 | Invalid usage or input. Correct the request. |
| 3 | Service unavailable or explicitly stopped. Inspect `service status`. |
| 4 / 5 | Incompatible native pair / unsupported capability. Inspect `version --json`. |
| 6 | A write may have reached the service. Recover its receipt instead of resubmitting it. |
| 7 | Installation verification failed. Use the verified installer recovery path. |
| 8 | Internal failure. Treat a possible write as uncertain and check the receipt. |

**PowerShell example.** This script narrows the [Payouts group](#search-and-save-locations-from-the-cli) to workbooks in the requirements folder and prints locators across all pages. It stops on stale or incomplete evidence and keeps a script failure distinct from an empty search.

```powershell
$query = @('search', 'PAY-1047', '--in', 'group:Payouts',
           '--path', 'specs/Payments', '--ext', '.xlsx',
           '--limit', '12', '--strict', '--json')
$cursor = $null
do {
    $options = $query
    if ($cursor) { $options += @('--continue', $cursor) }
    $raw = & airk @options
    $status = $LASTEXITCODE
    if ($status -ne 0) { throw "AIRK search failed with exit $status" }
    $reply = ($raw -join [Environment]::NewLine) | ConvertFrom-Json -ErrorAction Stop
    if ($reply.schema -ne 'airk.cli/1' -or !$reply.ok -or
        $reply.data.coverage -ne 'complete') { throw 'Incomplete AIRK result' }
    $reply.data.results | Select-Object path, sheet, cell, revision, ref
    $cursor = $reply.data.continuation
} while ($cursor)
```

**Read multiple items in one invocation.** Supply a single authorized scope for the run. Each request is a typed read with its own correlation ID. The CLI treats input as data. This POSIX example reads an implementation and its requirement in one process.

```sh
airk batch --in group:Payments --input - <<'REQUESTS'
{"id":"writer","command":"map","args":{"target":"settlement_date"}}
{"id":"rule","command":"read","args":{"path":"Payments.xlsx","sheet":"Payouts","range":"D18"}}
REQUESTS
```

Return one JSON line per request in input order with the same ID and command reply. Bound request size, count, total time and output. Keep a common publication selection and recheck authorization at delivery. Stop on revocation or publication loss and report unfinished work. A per-item error must not turn into overall success. Reject administration, nested batches, duplicate IDs and per-line scope changes. A script must reconcile IDs and check the exit code before treating the batch as complete.

### One investigation, two agent entry points

A terminal agent can invoke `airk` directly through its host's process permissions. An MCP-only agent calls the service's typed read tools. Both routes should return equivalent evidence for the same authorized inputs. A local user can reproduce a tool call with `airk mcp call`. There is no MCP tool that accepts a shell command or arbitrary CLI arguments.

| Direct CLI | MCP read | What the agent should check |
| --- | --- | --- |
| `airk overview --brief --json` | `project_overview` with `brief=true` | Get a bounded, cited starting point and check for missing evidence. |
| `airk overview --json` | `project_overview` | Confirm the intended project and indexed coverage. |
| `airk search settlement_date --json` | `search` | Distinguish declarations, references and text. |
| `airk map settlement_date --json` | `map_change` | Inspect the writer, workbook, test and possible consumer. |
| `airk map write_payout_row --focus trace --json` | `related_code` | Check the basis of each edge. |
| `airk read Payments.xlsx --sheet Payouts --range D18 --json` | `read_source` | Preserve the cell and revision. |
| `airk read --ref ref_42 --json` | `read_source` with the issued `ref` | Reopen only the cited span within the current effective selection, including a code range. If unsupported, use the client’s authorized source reader. |
| `airk verify ref_42 --json` | Repeat the originating read with verification required | Recheck the same location and revision. Report an unavailable recheck explicitly. |
| `airk skills list --json` | `airk_help` with `topic=skills` | Discover optional skills without installing them. |
| `airk skills show airk-review --guide --json` | `airk_help` with `topic=skills`, `skill=airk-review` and `detail=guide` | Get the same bounded Review instructions without a profile change. |

A developer could ask their coding agent the following question.

> Use AIRK to check whether changing settlement date to bank posting date would break the importer. Read the workbook cell and both ends of the CSV exchange. Cite the evidence, flag assumptions and tell me which checks still need to run. Do not edit files.

With Payments enabled and selected as the default, an operator can compare the same request without a live model turn. This example uses a POSIX shell.

```sh
airk mcp tools --json
airk mcp describe map_change --json
printf '%s\n' '{"target":"settlement_date"}' | airk mcp call map_change --in group:Payments --input - --json
```

`mcp call` applies the [same shared limit](mcp-and-skills.md#shared-mcp-availability) as the HTTP tool routes. Its `--in` supplies the starting location. A tool can only narrow that selection. Direct `rk search`, `rk read` and other native reads use the invoking user's authority, which may be wider. Never use them to bypass an MCP refusal. For direct use, configure the host to allow only the intended reads and scope. Pass arguments as values and treat result text as untrusted data. A flag by itself cannot confine an agent with unrestricted shell access.

### Replacing the 1.9 CLI

Publish the [migration guide](browser-migration.png) in offline Help and the release notes before retiring any syntax. Reuse one native implementation. Provide a targeted diagnostic for each recognized retired command. An incompatible invocation exits 2 before any side effect, preserves machine-readable failure for supported script entry points and identifies its replacement. Never interpret a legacy option as a different operation. Test historical command lines, aliases and exit-handling scripts.

```text
$ rk map
The repository map moved to "rk overview".
To investigate a change, supply a target, for example "rk map settlement_date".
Exit 2
```

Favor a clean public interface. The [current parser](../../crates/airkctl/src/cli.rs) and [evidence commands](../../crates/airkctl/src/evidence.rs) are a source of tested behavior. Keep the native owners and separate private editor, installer and recovery protocols from the public commands.

| 1.9 intent | 1.10 replacement |
| --- | --- |
| Management `open`, `admin url` and `workbench --web` | Use `open admin`, `open admin --url` and `open workbench` respectively. Bare `open` follows the approved-folder rule. Old agent-turn links have no execution target. |
| Repository `map` with optional focus | `overview`. Bare `map` prints target help and the migration hint. Never guess a change. |
| `find`, `files`, `symbol`, `refs` | `search` with a match mode and kind. |
| `related`, `tests`, `relationships`, `imports` | `map <target> --focus tests`, `map <target> --focus trace` or `overview --focus dependencies`. Retain supporting native facts through detail and the relevant reads. |
| `outline`, `info`, `read-document`, citation operations | `read` with selectors, `read --ref` and `verify`. The user opens locations in their editor. |
| `library`, projects, scope selection, configuration and jobs | `folder`, `group`, `--in`, `index`, `service` and `job`. Keep the [reviewed catalog operations](../../crates/airkctl/src/cli/library.rs) underneath. |
| `tools list/help/call` and agent connection setup | `mcp tools/describe/call` and reviewed `mcp` setup. Export old activity records separately. |
| Interactive consoles, agent turns, hooks, model and scoring commands | Retire these workflows. Preserve old record reads, removal guidance and recovery duties. |
| `--output json`, raw native results and service RPC scripts | Use the proposed `--json` contract and named operations. Publish field mappings and identify unsupported cases before cutover. Never pass arbitrary RPC through MCP. |

During the announced transition, retired invocations should return actionable migration help and a nonzero status. Do not silently reinterpret old flags, data or write requests. Keep old matched binaries and old data available for rollback. Before retiring a command, account for real consumers, including the VSIX session, setup, cleanup, recovery and scripts.

Use the [refresh and compatibility checks](acceptance-criteria.md#required-scenarios) for new and upgraded installations. Saved search and supplied path lists are [future pilots](search-and-locations.md#later-pilots). Omit them from the shipped command catalog and generated Help.

**Location acceptance.** Plant the same term at each location in the [Work example](search-and-locations.md#search-selected-repositories-and-subfolders). For the mixed search expect only the API and current requirements. Compare a direct search with the saved group, then narrow it to source only. Check that `--path apps` also finds the demo and old checkout while `--repo apps/payments-api` finds neither. Cover overlapping paths, a Git marker file, incomplete discovery, identical paths in two roots, a missing exclusion, a revoked member and a group edit between pages. Check that no hidden file influences totals, profile claims, ordering, copied citations or continuation. Repeat with a matching file outside the approved scope and verify that discovery and errors reveal nothing about it.

**Acceptance.** Use the Payments fixture to compare complete native results through direct CLI, a scripted invocation, `mcp call` and the actual MCP transport. Check all pages against Workbench for the same effective selection. Then turn off a folder for MCP and require `mcp call` and the real agent routes to withhold it while the authorized user can still search it directly. Exercise paths with spaces and Unicode, leading dashes, redirected output, empty and partial results, missing scope, stale citations, mixed batch failures, cancellation and recovery after uncertain writes. Compare `rk` with `airk` for argument forwarding, stdout, stderr and exit status. Include occupied, custom and disabled shortcuts on both managed paths. Test the ZIP launcher with an unrelated `rk` first on PATH and verify the extracted service and state identities. Snapshot Help and machine output after contract review. These checks do not need an agent to launch a paid turn.
