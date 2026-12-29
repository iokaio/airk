# AIRK CLI reference

<!-- Generated from the client parser by `cargo test -p airkctl --lib cli_reference`; do not edit. Set AIRK_WRITE_CLI_REFERENCE=1 to regenerate. -->

Every public `airk` command and subcommand, exactly as `airk <command> --help` prints it. For concepts and workflows, see [Running AIRK headless](headless-cli.md) and [the CLI guide](cli.md).

## Contents

- [`airk`](#airk)
- [`airk batch`](#airk-batch)
- [`airk completion`](#airk-completion)
- [`airk doctor`](#airk-doctor)
- [`airk folder`](#airk-folder)
- [`airk folder add`](#airk-folder-add)
- [`airk folder edit`](#airk-folder-edit)
- [`airk folder list`](#airk-folder-list)
- [`airk folder remove`](#airk-folder-remove)
- [`airk folder show`](#airk-folder-show)
- [`airk folder tree`](#airk-folder-tree)
- [`airk group`](#airk-group)
- [`airk group create`](#airk-group-create)
- [`airk group default`](#airk-group-default)
- [`airk group edit`](#airk-group-edit)
- [`airk group list`](#airk-group-list)
- [`airk group remove`](#airk-group-remove)
- [`airk group show`](#airk-group-show)
- [`airk help`](#airk-help)
- [`airk index`](#airk-index)
- [`airk index pause`](#airk-index-pause)
- [`airk index purge`](#airk-index-purge)
- [`airk index rebuild`](#airk-index-rebuild)
- [`airk index refresh`](#airk-index-refresh)
- [`airk index resume`](#airk-index-resume)
- [`airk index status`](#airk-index-status)
- [`airk index watch`](#airk-index-watch)
- [`airk job`](#airk-job)
- [`airk job cancel`](#airk-job-cancel)
- [`airk job list`](#airk-job-list)
- [`airk job show`](#airk-job-show)
- [`airk job wait`](#airk-job-wait)
- [`airk map`](#airk-map)
- [`airk mcp`](#airk-mcp)
- [`airk mcp access`](#airk-mcp-access)
- [`airk mcp access list`](#airk-mcp-access-list)
- [`airk mcp call`](#airk-mcp-call)
- [`airk mcp config`](#airk-mcp-config)
- [`airk mcp connect`](#airk-mcp-connect)
- [`airk mcp describe`](#airk-mcp-describe)
- [`airk mcp disconnect`](#airk-mcp-disconnect)
- [`airk mcp status`](#airk-mcp-status)
- [`airk mcp test`](#airk-mcp-test)
- [`airk mcp tools`](#airk-mcp-tools)
- [`airk open`](#airk-open)
- [`airk overview`](#airk-overview)
- [`airk read`](#airk-read)
- [`airk search`](#airk-search)
- [`airk service`](#airk-service)
- [`airk service logs`](#airk-service-logs)
- [`airk service repair`](#airk-service-repair)
- [`airk service restart`](#airk-service-restart)
- [`airk service settings`](#airk-service-settings)
- [`airk service start`](#airk-service-start)
- [`airk service status`](#airk-service-status)
- [`airk service stop`](#airk-service-stop)
- [`airk skills`](#airk-skills)
- [`airk skills compare`](#airk-skills-compare)
- [`airk skills guide`](#airk-skills-guide)
- [`airk skills install`](#airk-skills-install)
- [`airk skills list`](#airk-skills-list)
- [`airk skills remove`](#airk-skills-remove)
- [`airk skills show`](#airk-skills-show)
- [`airk skills update`](#airk-skills-update)
- [`airk verify`](#airk-verify)
- [`airk version`](#airk-version)

## airk

```text
AIRK: search, read and manage your indexed folders

Usage: airk <COMMAND>

Commands:
  search      Search code and documents; results carry original locators, revisions and citations
  read        Read a bounded original passage of an indexed document, or reopen a citation
  map         Map what a change to a target touches: edit sites, requirements, tests and consumers
  overview    Summarize a project: stack, components, dependencies, tests, guidance, requirements and gaps, with citations
  verify      Check whether a cited file still has its place and its whole content
  batch       Run read requests from newline-delimited JSON under one scope and deadline
  folder      Add, list and change the folders AIRK indexes
  group       Define named scopes over folders, directories and repositories
  index       Check, refresh, rebuild, pause and watch indexes
  job         List, show, wait for and cancel indexing jobs
  service     Start, stop and inspect the AIRK service
  open        Open AIRK in the browser
  doctor      Check the installation, the service, storage and indexes. Changes nothing
  mcp         Connect other programs to AIRK and see what they may read
  skills      Read, install, update and remove the AIRK skills for coding agents
  help        Show Help for a command or topic. Needs no service
  completion  Print a completion script for your shell
  version     Show the version of airk, its contracts and the installation

Options:
  -h, --help
          Print help

  -V, --version
          Print version

Start with: airk folder add <path> --name <name>, then airk search <query>.
More: airk help <command>, airk help --all
```

## airk batch

```text
Run read requests from newline-delimited JSON under one scope and deadline

Usage: airk batch [OPTIONS] --input <FILE-OR-DASH>

Options:
      --input <FILE-OR-DASH>
          The request file, or - for stdin

      --in <FOLDER-OR-GROUP>
          The folder or group to read: NAME, folder:NAME, group:NAME or a stable ID

      --path <DIRECTORY>
          Include an indexed subtree, relative to its folder; qualify as FOLDER:PATH (repeatable)

      --repo <DIRECTORY>
          Include one detected repository up to its nested repositories; . is the folder itself (repeatable)

      --exclude-path <DIRECTORY>
          Subtract a subtree from every inclusion (repeatable)

      --timeout <DURATION>
          Lower the batch's one deadline, such as 30s (at most 120s)

  -h, --help
          Print help (see a summary with '-h')

Limits:
  At most 64 requests, 64 KiB per line (without its line ending) and 1 MiB of input in total.
  At most 8 MiB of output, including room for one closing line per unfinished ID.
  One deadline of 120 seconds for the whole batch, from reading the input to the last reply;
  --timeout can only shorten it. A request without a delivered reply by then closes with
  batch_stopped and reason deadline.
  Input from a file, including opening it, stops waiting at the deadline. Input from stdin
  (--input -) is checked against the deadline each time a read returns, so standard input
  that stays open and stops sending blocks the batch until its next byte or end of input,
  before or after the first byte.

Each line is {"id": "<1 to 64 bytes>", "command": "<overview|search|map|read|verify>", "args": {...}}.
Output is always one airk.cli/1 JSON line per request, in input order; a whole-batch refusal is
one document without an id. Exit 0 when every request succeeded, 1 otherwise, 2 for an invalid batch.
```

## airk completion

```text
Print a completion script for your shell

Usage: airk completion [OPTIONS] <SHELL>

Arguments:
  <SHELL>
          [possible values: powershell, bash, zsh, fish]

Options:
      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk doctor

```text
Check the installation, the service, storage and indexes. Changes nothing

Usage: airk doctor [OPTIONS]

Options:
      --in <FOLDER-OR-GROUP>
          Also check the indexes of this folder or group: NAME, folder:NAME, group:NAME or a stable ID

      --request <REQUEST-ID>
          Also show whether the reviewed change with this request ID was applied

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk folder

```text
Add, list and change the folders AIRK indexes

Usage: airk folder <COMMAND>

Commands:
  list    List every folder in the library
  show    Show one folder, its source roots and what MCP clients may read
  add     Add a folder to the library and index it
  edit    Change one thing about a folder: its name, watching, an excluded path, generated files, the storage of its index or MCP access
  remove  Remove a folder from the library. Your files and the stored index stay on disk
  tree    Show the indexed directories and repositories of a scope

Options:
  -h, --help
          Print help
```

## airk folder add

```text
Add a folder to the library and index it.

AIRK keeps the index current after edits unless --watch is off.

Usage: airk folder add [OPTIONS] --name <NAME> <PATH>

Arguments:
  <PATH>
          The folder on disk

Options:
      --name <NAME>
          The name shown in AIRK

      --storage <PATH>
          Where AIRK keeps the index (default: the installation's data folder)

      --exclude <PATH>
          Leave this path of the folder out of the index (repeatable). End it with / for a directory

      --leave-out-generated <LEAVE_OUT_GENERATED>
          Leave out generated files: files that a program wrote by itself, such as logs. A new folder starts with on

          [possible values: on, off]

      --keep-generated <DIRECTORY>
          Index the generated files of this directory (repeatable). 'runs/*/logs/' stands for every logs directory in a subfolder of runs

      --watch <WATCH>
          Keep the index current after edits

          [default: on]
          [possible values: on, off]

      --preview
          Print the proposal and its request ID. Changes nothing

      --apply <REQUEST-ID>
          Apply the proposal with this request ID, if it is still the same

      --confirm <NAME>
          The current name, when the proposal asks for it

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help (see a summary with '-h')
```

## airk folder edit

```text
Change one thing about a folder: its name, watching, an excluded path, generated files, the storage of its index or MCP access

Usage: airk folder edit [OPTIONS] <FOLDER>

Arguments:
  <FOLDER>
          The folder's name or stable ID

Options:
      --rename <NAME>
          Give the folder a new name

      --exclude <PATH>
          Leave this path out of the index. End it with / for a directory. Repeatable only with --replace-size-exclusion

      --replace-size-exclusion <DIRECTORY>
          Index this folder again, which AIRK left out because of a size limit, and leave out the --exclude paths instead (repeatable). A folder above several of them stands for all of them

      --leave-out-generated <LEAVE_OUT_GENERATED>
          Leave out generated files: files that a program wrote by itself, such as logs. A new folder starts with on

          [possible values: on, off]

      --keep-generated <DIRECTORY>
          Index the generated files of this directory (repeatable). 'runs/*/logs/' stands for every logs directory in a subfolder of runs

      --stop-keeping-generated <DIRECTORY>
          Leave out the generated files of this directory again (repeatable). Write it as the index status shows it

      --storage <PATH>
          Keep the index in this empty or new folder. AIRK builds it again there

      --watch <WATCH>
          Keep the index current after edits. Needs no review

          [possible values: on, off]

      --mcp <MCP>
          Let MCP clients read this folder

          [possible values: on, off]

      --mcp-exclude <DIRECTORY>
          Withhold this directory from MCP clients (repeatable)

      --mcp-remove-exclusion <DIRECTORY>
          Stop withholding this directory from MCP clients (repeatable)

      --preview
          Print the proposal and its request ID. Changes nothing

      --apply <REQUEST-ID>
          Apply the proposal with this request ID, if it is still the same

      --confirm <NAME>
          The current name, when the proposal asks for it

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk folder list

```text
List every folder in the library

Usage: airk folder list [OPTIONS]

Options:
      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk folder remove

```text
Remove a folder from the library. Your files and the stored index stay on disk

Usage: airk folder remove [OPTIONS] <FOLDER>

Arguments:
  <FOLDER>
          The folder's name or stable ID

Options:
      --preview
          Print the proposal and its request ID. Changes nothing

      --apply <REQUEST-ID>
          Apply the proposal with this request ID, if it is still the same

      --confirm <NAME>
          The current name, when the proposal asks for it

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk folder show

```text
Show one folder, its source roots and what MCP clients may read

Usage: airk folder show [OPTIONS] <FOLDER>

Arguments:
  <FOLDER>
          The folder's name or stable ID

Options:
      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk folder tree

```text
Show the indexed directories and repositories of a scope

Usage: airk folder tree [OPTIONS]

Options:
      --in <FOLDER-OR-GROUP>
          The folder or group to read: NAME, folder:NAME, group:NAME or a stable ID

      --path <DIRECTORY>
          Include an indexed subtree, relative to its folder; qualify as FOLDER:PATH (repeatable)

      --repo <DIRECTORY>
          Include one detected repository up to its nested repositories; . is the folder itself (repeatable)

      --exclude-path <DIRECTORY>
          Subtract a subtree from every inclusion (repeatable)

      --parent <DIRECTORY>
          Show what lies below this directory: PATH or FOLDER:PATH

      --repos-only
          Show detected repositories only, at any depth

      --depth <DEPTH>
          Levels below each start, 1 to 16

          [default: 1]

      --limit <LIMIT>
          Rows on one page, 1 to 500

          [default: 100]

      --continue <TOKEN>
          Continue after the page that printed this token

      --timeout <DURATION>
          Lower the time limit, such as 500ms, 30s or 2m (at most 120s)

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk group

```text
Define named scopes over folders, directories and repositories

Usage: airk group <COMMAND>

Commands:
  list     List every group with its members
  show     Show one group and the rules that define it
  create   Create a group from whole folders, directories and repositories
  edit     Rename a group, or change what it covers
  remove   Remove a group. Its folders stay in the library
  default  Choose the scope that reads use in a workspace when they name none

Options:
  -h, --help
          Print help
```

## airk group create

```text
Create a group from whole folders, directories and repositories

Usage: airk group create [OPTIONS] <NAME>

Arguments:
  <NAME>
          The group's name

Options:
      --member <FOLDER>
          Include a whole folder (repeatable)

      --path <FOLDER:DIRECTORY>
          Include a directory and everything below it: FOLDER:DIRECTORY (repeatable)

      --repo <FOLDER:DIRECTORY>
          Include one detected repository without repositories inside it: FOLDER:DIRECTORY (repeatable)

      --exclude-path <FOLDER:DIRECTORY>
          Leave a directory out: FOLDER:DIRECTORY (repeatable)

      --preview
          Print the proposal and its request ID. Changes nothing

      --apply <REQUEST-ID>
          Apply the proposal with this request ID, if it is still the same

      --confirm <NAME>
          The current name, when the proposal asks for it

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk group default

```text
Choose the scope that reads use in a workspace when they name none

Usage: airk group default [OPTIONS] --workspace <PATH>

Options:
      --workspace <PATH>
          The workspace folder (repeatable)

      --in <FOLDER-OR-GROUP>
          The folder or group: NAME, folder:NAME, group:NAME or a stable ID

      --clear
          Remove the workspace's default

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk group edit

```text
Rename a group, or change what it covers

Usage: airk group edit [OPTIONS] <GROUP>

Arguments:
  <GROUP>
          The group's name or stable ID

Options:
      --rename <NAME>
          Give the group a new name

      --add <FOLDER>
          Include a whole folder (repeatable)

      --path <FOLDER:DIRECTORY>
          Include a directory and everything below it: FOLDER:DIRECTORY (repeatable)

      --repo <FOLDER:DIRECTORY>
          Include one detected repository without repositories inside it: FOLDER:DIRECTORY (repeatable)

      --exclude-path <FOLDER:DIRECTORY>
          Leave a directory out: FOLDER:DIRECTORY (repeatable)

      --remove <RULE-ID>
          Remove the rule with this ID, as airk group show prints it (repeatable)

      --preview
          Print the proposal and its request ID. Changes nothing

      --apply <REQUEST-ID>
          Apply the proposal with this request ID, if it is still the same

      --confirm <NAME>
          The current name, when the proposal asks for it

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk group list

```text
List every group with its members

Usage: airk group list [OPTIONS]

Options:
      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk group remove

```text
Remove a group. Its folders stay in the library

Usage: airk group remove [OPTIONS] <GROUP>

Arguments:
  <GROUP>
          The group's name or stable ID

Options:
      --preview
          Print the proposal and its request ID. Changes nothing

      --apply <REQUEST-ID>
          Apply the proposal with this request ID, if it is still the same

      --confirm <NAME>
          The current name, when the proposal asks for it

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk group show

```text
Show one group and the rules that define it

Usage: airk group show [OPTIONS] <GROUP>

Arguments:
  <GROUP>
          The group's name or stable ID

Options:
      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help (see a summary with '-h')

AIRK lists confirmed missing exclusions. Exclude a renamed or moved path under its new name. JSON includes missing_exclusions when AIRK confirms at least one missing path.
```

## airk help

```text
Show Help for a command or topic. Needs no service

Usage: airk help [OPTIONS] [COMMAND-TOPIC-OR-QUESTION]...

Arguments:
  [COMMAND-TOPIC-OR-QUESTION]...
          A command, such as folder add, a topic from airk help --all, or a question

Options:
      --all
          List every command and every topic

      --web
          Open this page in the browser

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk index

```text
Check, refresh, rebuild, pause and watch indexes

Usage: airk index <COMMAND>

Commands:
  status   Show what is indexed, how current it is, and what runs now
  refresh  Index the changes in each folder. Prints the job of each
  rebuild  Build one folder's index again from its files. The old index answers until then
  pause    Stop indexing until it is resumed. Reads keep working
  resume   Resume indexing
  purge    Delete the stored index and the usage counts of a removed folder. Your files stay
  watch    Keep one folder's index current after edits, or stop doing so

Options:
  -h, --help
          Print help
```

## airk index pause

```text
Stop indexing until it is resumed. Reads keep working

Usage: airk index pause [OPTIONS] --in <FOLDER-OR-GROUP>

Options:
      --in <FOLDER-OR-GROUP>
          The folder or group: NAME, folder:NAME, group:NAME or a stable ID

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk index purge

```text
Delete the stored index and the usage counts of a removed folder. Your files stay

Usage: airk index purge [OPTIONS] --in <REMOVED-FOLDER>

Options:
      --in <REMOVED-FOLDER>
          The removed folder: its stable ID, or a name that no other removed folder has

      --preview
          Print the proposal and its request ID. Changes nothing

      --apply <REQUEST-ID>
          Apply the proposal with this request ID, if it is still the same

      --confirm <NAME>
          The current name, when the proposal asks for it

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk index rebuild

```text
Build one folder's index again from its files. The old index answers until then

Usage: airk index rebuild [OPTIONS] --in <FOLDER-OR-GROUP>

Options:
      --in <FOLDER-OR-GROUP>
          The folder or group: NAME, folder:NAME, group:NAME or a stable ID

      --preview
          Show the disk space that the rebuild needs. Rebuild nothing

      --wait
          Wait until the work has finished. Failed work exits 1

      --timeout <DURATION>
          Stop waiting after this time, such as 30s, 10m or 2h. The work goes on

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk index refresh

```text
Index the changes in each folder. Prints the job of each

Usage: airk index refresh [OPTIONS] --in <FOLDER-OR-GROUP>

Options:
      --in <FOLDER-OR-GROUP>
          The folder or group: NAME, folder:NAME, group:NAME or a stable ID

      --wait
          Wait until the work has finished. Failed work exits 1

      --timeout <DURATION>
          Stop waiting after this time, such as 30s, 10m or 2h. The work goes on

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk index resume

```text
Resume indexing

Usage: airk index resume [OPTIONS] --in <FOLDER-OR-GROUP>

Options:
      --in <FOLDER-OR-GROUP>
          The folder or group: NAME, folder:NAME, group:NAME or a stable ID

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk index status

```text
Show what is indexed, how current it is, and what runs now

Usage: airk index status [OPTIONS] --in <FOLDER-OR-GROUP>

Options:
      --in <FOLDER-OR-GROUP>
          The folder or group: NAME, folder:NAME, group:NAME or a stable ID

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help (see a summary with '-h')

After index status succeeds, AIRK takes up to one second to check for missing or renamed exclusions. Review them in Admin under Exclusions. JSON can include `missing_exclusions` and `renamed` alongside `index_status` for each affected folder.
```

## airk index watch

```text
Keep one folder's index current after edits, or stop doing so

Usage: airk index watch [OPTIONS] --in <FOLDER-OR-GROUP> <STATE>

Arguments:
  <STATE>
          [possible values: on, off]

Options:
      --in <FOLDER-OR-GROUP>
          The folder or group: NAME, folder:NAME, group:NAME or a stable ID

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk job

```text
List, show, wait for and cancel indexing jobs

Usage: airk job <COMMAND>

Commands:
  list    List running and waiting jobs
  show    Show one job
  wait    Wait until a job has finished. A failed or canceled job exits 1
  cancel  Cancel a waiting or running job

Options:
  -h, --help
          Print help
```

## airk job cancel

```text
Cancel a waiting or running job

Usage: airk job cancel [OPTIONS] <ID>

Arguments:
  <ID>
          The job ID

Options:
      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk job list

```text
List running and waiting jobs

Usage: airk job list [OPTIONS]

Options:
      --in <FOLDER-OR-GROUP>
          Only the jobs of this folder or group: NAME, folder:NAME, group:NAME or a stable ID

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk job show

```text
Show one job

Usage: airk job show [OPTIONS] <ID>

Arguments:
  <ID>
          The job ID

Options:
      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk job wait

```text
Wait until a job has finished. A failed or canceled job exits 1

Usage: airk job wait [OPTIONS] <ID>

Arguments:
  <ID>
          The job ID

Options:
      --timeout <DURATION>
          Stop waiting after this time, such as 30s, 10m or 2h. The job goes on

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk map

```text
Map what a change to a target touches: edit sites, requirements, tests and consumers

Usage: airk map [OPTIONS] [TARGET]

Arguments:
  [TARGET]
          A symbol, indexed path, path:line, phrase or requirement ID

Options:
      --change <DESCRIPTION>
          A written change to map instead of a target

      --focus <FOCUS>
          Follow one relationship

          [possible values: callers, callees, tests, contracts, consumers, trace]

      --type <TYPE>
          Keep results of this category (repeatable)

          [possible values: code, tests, configuration, documents, misc]

      --exclude-type <TYPE>
          Remove results of this category (repeatable). Exclusions win

          [possible values: code, tests, configuration, documents, misc]

      --language <LANGUAGE>
          Keep results with this exact indexed language label (repeatable)

      --ext <SUFFIX>
          Keep files ending with this lower-case suffix, such as .xlsx (repeatable)

      --exclude-ext <SUFFIX>
          Remove files ending with this lower-case suffix (repeatable)

      --code-only
          Keep code, including test code

      --hide-documents
          Remove documents; configuration stays visible

      --sort <ORDER>
          Result order

          [possible values: best, code-first, documents-first, category, path]

      --limit <N>
          Results per page, 1 to 32 (default 8 for search, 4 for map)

      --continue <TOKEN>
          Continue from the previous page's continuation with the same request

      --strict
          Fail with strict_unmet unless coverage, freshness and verification meet this read's needs

      --detail
          Add supporting reasons, rule IDs and provenance

      --max-bytes <BYTES>
          The reply byte limit of this read, 16384 to 1048576 (default 262144)

      --in <FOLDER-OR-GROUP>
          The folder or group to read: NAME, folder:NAME, group:NAME or a stable ID

      --path <DIRECTORY>
          Include an indexed subtree, relative to its folder; qualify as FOLDER:PATH (repeatable)

      --repo <DIRECTORY>
          Include one detected repository up to its nested repositories; . is the folder itself (repeatable)

      --exclude-path <DIRECTORY>
          Subtract a subtree from every inclusion (repeatable)

      --refresh
          Refresh the selected whole folders and wait, then read the new publication within a minute, so that its check dates the reply. --timeout limits the wait and then the read

      --select <POSITIONS>
          Limit Markdown to these one-based positions on this page, such as 1,4

      --json
          Write one airk.cli/1 JSON document to stdout

      --markdown
          Write the citation preview in Markdown

      --timeout <DURATION>
          Lower the time limit, such as 500ms, 30s or 2m (at most 120s)

  -h, --help
          Print help
```

## airk mcp

```text
Connect other programs to AIRK and see what they may read

Usage: airk mcp <COMMAND>

Commands:
  status      Show the endpoint, the connected clients and the saved default scopes
  config      Print the entry to add to a client's settings by hand. Changes nothing
  connect     Add or update AIRK's entry in a client's settings, after a review
  disconnect  Remove AIRK's entries from a client's settings, after a review
  test        Test a client's connection the way the client uses it. Changes nothing and never starts AIRK
  tools       List the tools that an agent gets. Needs no service
  describe    Print the full definition of one tool. Needs no service
  call        Call one tool and get the reply that an agent gets
  access      See what MCP clients may read

Options:
  -h, --help
          Print help
```

## airk mcp access

```text
See what MCP clients may read

Usage: airk mcp access <COMMAND>

Commands:
  list  List each folder and whether MCP clients may read it

Options:
  -h, --help
          Print help
```

## airk mcp access list

```text
List each folder and whether MCP clients may read it

Usage: airk mcp access list [OPTIONS]

Options:
      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk mcp call

```text
Call one tool and get the reply that an agent gets

Usage: airk mcp call [OPTIONS] --input <FILE> <TOOL>

Arguments:
  <TOOL>


Options:
      --in <FOLDER-OR-GROUP>
          The folder or group to read (default: the saved default of the current folder)

      --input <FILE>
          The tool's arguments, one JSON object. `-` reads standard input

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk mcp config

```text
Print the entry to add to a client's settings by hand. Changes nothing

Usage: airk mcp config [OPTIONS] <CLIENT>

Arguments:
  <CLIENT>
          [possible values: codex, claude, vscode, copilot, grok, antigravity]

Options:
      --in <FOLDER-OR-GROUP>
          Where the client starts to search: NAME, folder:NAME, group:NAME or a stable ID. This gives no access

      --project-folder <PATH>
          Use this project's settings file instead of your user settings

      --setup
          Use the Agent setup JSON view of personal settings

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk mcp connect

```text
Add or update AIRK's entry in a client's settings, after a review

Usage: airk mcp connect [OPTIONS] --in <FOLDER-OR-GROUP> <CLIENT>

Arguments:
  <CLIENT>
          [possible values: codex, claude, vscode, copilot, grok, antigravity]

Options:
      --in <FOLDER-OR-GROUP>
          Where the client starts to search: NAME, folder:NAME, group:NAME or a stable ID. This gives no access

      --project-folder <PATH>
          Use this project's settings file instead of your user settings

      --setup
          Use the Agent setup JSON view of personal settings

      --preview
          Print the change and its request ID. Changes nothing

      --apply <REQUEST-ID>
          Make the change with this request ID, if it is still the same

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk mcp describe

```text
Print the full definition of one tool. Needs no service

Usage: airk mcp describe [OPTIONS] <TOOL>

Arguments:
  <TOOL>


Options:
      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk mcp disconnect

```text
Remove AIRK's entries from a client's settings, after a review

Usage: airk mcp disconnect [OPTIONS] <CLIENT>

Arguments:
  <CLIENT>
          [possible values: codex, claude, vscode, copilot, grok, antigravity]

Options:
      --project-folder <PATH>
          Use this project's settings file instead of your user settings

      --setup
          Use the Agent setup JSON view of personal settings

      --preview
          Print the change and its request ID. Changes nothing

      --apply <REQUEST-ID>
          Make the change with this request ID, if it is still the same

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk mcp status

```text
Show the endpoint, the connected clients and the saved default scopes

Usage: airk mcp status [OPTIONS]

Options:
      --project-folder <PATH>
          Also check the client files of this project folder (repeatable; default: the current folder)

      --setup
          Use the Agent setup JSON view of personal settings and default locations

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk mcp test

```text
Test a client's connection the way the client uses it. Changes nothing and never starts AIRK

Usage: airk mcp test [OPTIONS] <CLIENT>

Arguments:
  <CLIENT>
          [possible values: codex, claude, vscode, copilot, grok, antigravity]

Options:
      --project-folder <PATH>
          Test this project's settings file instead of your user settings

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk mcp tools

```text
List the tools that an agent gets. Needs no service

Usage: airk mcp tools [OPTIONS]

Options:
      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk open

```text
Open AIRK in the browser

Usage: airk open [OPTIONS] [PAGE] [QUERY]...

Arguments:
  [PAGE]
          The page to open (default: the start page)

          Possible values:
          - admin:       Folders, groups and settings
          - workbench:   Search and read in the browser
          - diagnostics: Service, jobs, storage and logs
          - help:        The bundled Help

  [QUERY]...
          Search for this in the Workbench

Options:
      --in <FOLDER-OR-GROUP>
          The folder or group to read: NAME, folder:NAME, group:NAME or a stable ID

      --path <DIRECTORY>
          Include an indexed subtree, relative to its folder; qualify as FOLDER:PATH (repeatable)

      --repo <DIRECTORY>
          Include one detected repository up to its nested repositories; . is the folder itself (repeatable)

      --exclude-path <DIRECTORY>
          Subtract a subtree from every inclusion (repeatable)

      --url
          Print the address instead of opening it. The browser must already be signed in to AIRK

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help (see a summary with '-h')
```

## airk overview

```text
Summarize a project: stack, components, dependencies, tests, guidance, requirements and gaps, with citations

Usage: airk overview [OPTIONS] [COMPONENT]

Arguments:
  [COMPONENT]
          Start from one component

Options:
      --brief
          The compact briefing

      --at <PATH>
          Start from a known indexed path instead of a component

      --focus <FOCUS>
          Narrow to one part of the profile

          [possible values: locations, stack, components, interfaces, dependencies, deployment, tests, guidance, requirements]

      --continue <TOKEN>
          Continue from the previous reply's continuation with the same request

      --strict
          Fail with strict_unmet unless coverage, freshness and verification meet this read's needs

      --detail
          Add supporting reasons, rule IDs and provenance

      --max-bytes <BYTES>
          The reply byte limit of this read, 16384 to 1048576 (default 262144)

      --in <FOLDER-OR-GROUP>
          The folder or group to read: NAME, folder:NAME, group:NAME or a stable ID

      --path <DIRECTORY>
          Include an indexed subtree, relative to its folder; qualify as FOLDER:PATH (repeatable)

      --repo <DIRECTORY>
          Include one detected repository up to its nested repositories; . is the folder itself (repeatable)

      --exclude-path <DIRECTORY>
          Subtract a subtree from every inclusion (repeatable)

      --json
          Write one airk.cli/1 JSON document to stdout

      --markdown
          Write the citation preview in Markdown

      --timeout <DURATION>
          Lower the time limit, such as 500ms, 30s or 2m (at most 120s)

  -h, --help
          Print help
```

## airk read

```text
Read a bounded original passage of an indexed document, or reopen a citation

Usage: airk read [OPTIONS] [PATH]

Arguments:
  [PATH]
          Indexed document path, relative to its folder; qualify it as FOLDER:PATH

Options:
      --ref <CITATION>
          Reopen the span of a citation reference

      --lines <START:END>
          Inclusive one-based line range, such as 81:97

      --outline
          The definitions of a code file or the headings of a document instead of its text

      --section <HEADING>
          Exact heading, or heading path joined with " / "

      --slide <N>
          One-based slide number

      --block <N>
          One-based original paragraph number

      --table <N>
          One-based original table number

      --row <N>
          One-based original row number, with --table or --sheet

      --sheet <NAME>
          Exact worksheet name

      --range <CELLS>
          A1 cell or inclusive A1 rectangle, with --sheet

      --column <HEADER>
          Worksheet column header, with --sheet; add --row or --phrase to choose the row

      --phrase <TEXT>
          Literal phrase within the document

      --continue <TOKEN>
          Continue a long passage from the previous reply's continuation

      --strict
          Fail with strict_unmet unless coverage, freshness and verification meet this read's needs

      --detail
          Add supporting reasons, rule IDs and provenance

      --max-bytes <BYTES>
          The reply byte limit of this read, 16384 to 1048576 (default 262144)

      --in <FOLDER-OR-GROUP>
          The folder or group to read: NAME, folder:NAME, group:NAME or a stable ID

      --path <DIRECTORY>
          Include an indexed subtree, relative to its folder; qualify as FOLDER:PATH (repeatable)

      --repo <DIRECTORY>
          Include one detected repository up to its nested repositories; . is the folder itself (repeatable)

      --exclude-path <DIRECTORY>
          Subtract a subtree from every inclusion (repeatable)

      --json
          Write one airk.cli/1 JSON document to stdout

      --markdown
          Write the citation preview in Markdown

      --timeout <DURATION>
          Lower the time limit, such as 500ms, 30s or 2m (at most 120s)

  -h, --help
          Print help
```

## airk search

```text
Search code and documents; results carry original locators, revisions and citations

Usage: airk search [OPTIONS] [QUERY]

Arguments:
  [QUERY]
          The text to find. Shell quotes only group words

Options:
      --expr <EXPRESSION>
          Search expression preview. Give the expression as one shell argument

      --match <MODE>
          terms (default) finds passages with every word, so use a few words, not a question; phrase finds contiguous text; exact finds one identifier or requirement ID

          [possible values: terms, phrase, exact]

      --kind <KIND>
          Keep hits of this kind

          [possible values: definition, reference, file, text]

      --type <TYPE>
          Keep results of this category (repeatable)

          [possible values: code, tests, configuration, documents, misc]

      --exclude-type <TYPE>
          Remove results of this category (repeatable). Exclusions win

          [possible values: code, tests, configuration, documents, misc]

      --language <LANGUAGE>
          Keep results with this exact indexed language label (repeatable)

      --ext <SUFFIX>
          Keep files ending with this lower-case suffix, such as .xlsx (repeatable)

      --exclude-ext <SUFFIX>
          Remove files ending with this lower-case suffix (repeatable)

      --code-only
          Keep code, including test code

      --hide-documents
          Remove documents; configuration stays visible

      --sort <ORDER>
          Result order

          [possible values: best, code-first, documents-first, category, path]

      --limit <N>
          Results per page, 1 to 32 (default 8 for search, 4 for map)

      --continue <TOKEN>
          Continue from the previous page's continuation with the same request

      --strict
          Fail with strict_unmet unless coverage, freshness and verification meet this read's needs

      --detail
          Add supporting reasons, rule IDs and provenance

      --max-bytes <BYTES>
          The reply byte limit of this read, 16384 to 1048576 (default 262144)

      --in <FOLDER-OR-GROUP>
          The folder or group to read: NAME, folder:NAME, group:NAME or a stable ID

      --path <DIRECTORY>
          Include an indexed subtree, relative to its folder; qualify as FOLDER:PATH (repeatable)

      --repo <DIRECTORY>
          Include one detected repository up to its nested repositories; . is the folder itself (repeatable)

      --exclude-path <DIRECTORY>
          Subtract a subtree from every inclusion (repeatable)

      --refresh
          Refresh the selected whole folders and wait, then read the new publication within a minute, so that its check dates the reply. --timeout limits the wait and then the read

      --select <POSITIONS>
          Limit Markdown to these one-based positions on this page, such as 1,4

      --json
          Write one airk.cli/1 JSON document to stdout

      --markdown
          Write the citation preview in Markdown

      --timeout <DURATION>
          Lower the time limit, such as 500ms, 30s or 2m (at most 120s)

  -h, --help
          Print help
```

## airk service

```text
Start, stop and inspect the AIRK service

Usage: airk service <COMMAND>

Commands:
  start     Start the installed service and wait until it is healthy
  stop      Stop the service and wait until its process exits. Automatic starts stay off until it is started again
  restart   Stop the service, then start the installed one
  status    Show the installation and whether the service runs. Never starts it
  logs      Read the service's recent log records
  settings  Show or change when the service starts and how long it runs
  repair    Check the installed program files. With --installer, repair them with AIRK's released installer

Options:
  -h, --help
          Print help
```

## airk service logs

```text
Read the service's recent log records

Usage: airk service logs [OPTIONS]

Options:
      --limit <LIMIT>
          Records to show, 1 to 32

          [default: 32]

      --in <FOLDER>
          Only the records of this folder: NAME, folder:NAME or a stable ID

      --export <FILE>
          Write every retained record to this new file as JSON

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk service repair

```text
Check the installed program files. With --installer, repair them with AIRK's released installer

Usage: airk service repair [OPTIONS]

Options:
      --installer <FILE>
          The released installer of the installed version

      --sha256 <DIGEST>
          The installer's SHA-256 digest on the release page. Linux requires it

      --yes
          Repair without questions. Any other action is refused

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk service restart

```text
Stop the service, then start the installed one

Usage: airk service restart [OPTIONS]

Options:
      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk service settings

```text
Show or change when the service starts and how long it runs

Usage: airk service settings [OPTIONS]

Options:
      --login <LOGIN>
          Start the service when you sign in. An installed AIRK on Windows or macOS can change this. On Linux, only a new installation sets it, with --login-startup

          [possible values: on, off]

      --keep-running <KEEP_RUNNING>
          Keep the service running while nothing uses it. With off it ends after 3 minutes without use. A watched folder keeps it running, and AIRK watches every folder you add

          [possible values: on, off]

      --setup
          Use the Agent setup JSON view

      --preview
          Review one Agent setup startup setting without saving it

      --apply <REQUEST-ID>
          Save the single setting named by this Agent setup review

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk service start

```text
Start the installed service and wait until it is healthy

Usage: airk service start [OPTIONS]

Options:
      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk service status

```text
Show the installation and whether the service runs. Never starts it

Usage: airk service status [OPTIONS]

Options:
      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk service stop

```text
Stop the service and wait until its process exits. Automatic starts stay off until it is started again

Usage: airk service stop [OPTIONS]

Options:
      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk skills

```text
Read, install, update and remove the AIRK skills for coding agents

Usage: airk skills <COMMAND>

Commands:
  list     List the skills of this release, or their state in a client's personal folder. Changes nothing
  show     Show what a skill does, its complete guide or its files. Changes nothing
  compare  Compare the files of a skill in a client's personal folder with this release. Changes nothing
  guide    Print how to add, check and remove a client's skills by hand. Changes nothing
  install  Add skills that the client's personal folder does not have yet
  update   Replace unchanged copies that an earlier AIRK installed
  remove   Remove unchanged copies that AIRK installed

Options:
  -h, --help
          Print help
```

## airk skills compare

```text
Compare the files of a skill in a client's personal folder with this release. Changes nothing

Usage: airk skills compare [OPTIONS] <CLIENT> <NAME>

Arguments:
  <CLIENT>
          The client whose personal folder has the skill

          [possible values: codex, claude, vscode, copilot, grok, antigravity]

  <NAME>
          The exact name, such as airk-review

Options:
      --shared
          Look into ~/.agents/skills, which several clients read

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk skills guide

```text
Print how to add, check and remove a client's skills by hand. Changes nothing

Usage: airk skills guide [OPTIONS] <CLIENT> [NAME]

Arguments:
  <CLIENT>
          The client, or other for one that AIRK does not know

          [possible values: codex, claude, vscode, copilot, grok, antigravity, other]

  [NAME]
          Print the steps for this skill

Options:
      --shared
          Use ~/.agents/skills, which several clients read

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk skills install

```text
Add skills that the client's personal folder does not have yet

Usage: airk skills install <CLIENT> <--all|--recommended|NAME...> [OPTIONS]

Arguments:
  <CLIENT>
          The client whose personal folder changes

          [possible values: codex, claude, vscode, copilot, grok, antigravity]

  [NAME]...
          Exact names, such as airk-plan airk-review

Options:
      --all
          Every skill. An update or removal covers only those that AIRK installed

      --recommended
          The recommended skills. An update or removal covers only those that AIRK installed

      --shared
          Use ~/.agents/skills, which several clients read

      --preview
          Print the proposal and its request ID. Changes nothing

      --apply <REQUEST-ID>
          Apply the proposal with this request ID, if it is still the same

      --confirm <NAME>
          The current name, when the proposal asks for it

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk skills list

```text
List the skills of this release, or their state in a client's personal folder. Changes nothing

Usage: airk skills list [OPTIONS]

Options:
      --client <CLIENT>
          Look into this client's personal folder

          [possible values: codex, claude, vscode, copilot, grok, antigravity]

      --shared
          Look into ~/.agents/skills, which several clients read

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk skills remove

```text
Remove unchanged copies that AIRK installed

Usage: airk skills remove <CLIENT> <--all|--recommended|NAME...> [OPTIONS]

Arguments:
  <CLIENT>
          The client whose personal folder changes

          [possible values: codex, claude, vscode, copilot, grok, antigravity]

  [NAME]...
          Exact names, such as airk-plan airk-review

Options:
      --all
          Every skill. An update or removal covers only those that AIRK installed

      --recommended
          The recommended skills. An update or removal covers only those that AIRK installed

      --shared
          Use ~/.agents/skills, which several clients read

      --preview
          Print the proposal and its request ID. Changes nothing

      --apply <REQUEST-ID>
          Apply the proposal with this request ID, if it is still the same

      --confirm <NAME>
          The current name, when the proposal asks for it

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk skills show

```text
Show what a skill does, its complete guide or its files. Changes nothing

Usage: airk skills show [OPTIONS] <NAME>

Arguments:
  <NAME>
          The exact name, such as airk-review

Options:
      --guide
          Print the complete procedure, to use once without installing it

      --files
          Print the text of every file of the skill

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk skills update

```text
Replace unchanged copies that an earlier AIRK installed

Usage: airk skills update <CLIENT> <--all|--recommended|NAME...> [OPTIONS]

Arguments:
  <CLIENT>
          The client whose personal folder changes

          [possible values: codex, claude, vscode, copilot, grok, antigravity]

  [NAME]...
          Exact names, such as airk-plan airk-review

Options:
      --all
          Every skill. An update or removal covers only those that AIRK installed

      --recommended
          The recommended skills. An update or removal covers only those that AIRK installed

      --shared
          Use ~/.agents/skills, which several clients read

      --preview
          Print the proposal and its request ID. Changes nothing

      --apply <REQUEST-ID>
          Apply the proposal with this request ID, if it is still the same

      --confirm <NAME>
          The current name, when the proposal asks for it

      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```

## airk verify

```text
Check whether a cited file still has its place and its whole content

Usage: airk verify [OPTIONS] <CITATION>

Arguments:
  <CITATION>
          The reference (ref_…) of a cited place in an earlier reply, given with --json and --markdown

Options:
      --strict
          Fail with strict_unmet unless coverage, freshness and verification meet this read's needs

      --detail
          Add supporting reasons, rule IDs and provenance

      --max-bytes <BYTES>
          The reply byte limit of this read, 16384 to 1048576 (default 262144)

      --in <FOLDER-OR-GROUP>
          The folder or group to read: NAME, folder:NAME, group:NAME or a stable ID

      --path <DIRECTORY>
          Include an indexed subtree, relative to its folder; qualify as FOLDER:PATH (repeatable)

      --repo <DIRECTORY>
          Include one detected repository up to its nested repositories; . is the folder itself (repeatable)

      --exclude-path <DIRECTORY>
          Subtract a subtree from every inclusion (repeatable)

      --json
          Write one airk.cli/1 JSON document to stdout

      --markdown
          Write the citation preview in Markdown

      --timeout <DURATION>
          Lower the time limit, such as 500ms, 30s or 2m (at most 120s)

  -h, --help
          Print help
```

## airk version

```text
Show the version of airk, its contracts and the installation

Usage: airk version [OPTIONS]

Options:
      --json
          Write one airk.cli/1 JSON document to stdout

  -h, --help
          Print help
```
