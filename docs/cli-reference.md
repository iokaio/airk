# AIRK CLI reference

<!-- Generated from airkctl's parser by `cargo test -p airkctl --lib cli_reference`; do not edit. Set AIRK_WRITE_CLI_REFERENCE=1 to regenerate. -->

Every public `airkctl` command and subcommand, exactly as `airkctl <command> --help` prints it. `airk` itself is the service and takes no commands. For concepts and workflows, see [Running AIRK headless](headless-cli.md) and [the CLI guide](cli.md).

## Contents

- [`airkctl`](#airkctl)
- [`airkctl admin`](#airkctl-admin)
- [`airkctl admin open`](#airkctl-admin-open)
- [`airkctl admin url`](#airkctl-admin-url)
- [`airkctl agents`](#airkctl-agents)
- [`airkctl agents connect`](#airkctl-agents-connect)
- [`airkctl agents endpoint`](#airkctl-agents-endpoint)
- [`airkctl agents hooks`](#airkctl-agents-hooks)
- [`airkctl agents list`](#airkctl-agents-list)
- [`airkctl agents manual`](#airkctl-agents-manual)
- [`airkctl agents record-disclosure`](#airkctl-agents-record-disclosure)
- [`airkctl agents remove`](#airkctl-agents-remove)
- [`airkctl agents repair`](#airkctl-agents-repair)
- [`airkctl agents sessions`](#airkctl-agents-sessions)
- [`airkctl agents settings`](#airkctl-agents-settings)
- [`airkctl agents settings-apply`](#airkctl-agents-settings-apply)
- [`airkctl agents silence`](#airkctl-agents-silence)
- [`airkctl arbiter`](#airkctl-arbiter)
- [`airkctl arbiter cancel`](#airkctl-arbiter-cancel)
- [`airkctl arbiter configure`](#airkctl-arbiter-configure)
- [`airkctl arbiter import`](#airkctl-arbiter-import)
- [`airkctl arbiter initialize`](#airkctl-arbiter-initialize)
- [`airkctl arbiter migrate`](#airkctl-arbiter-migrate)
- [`airkctl arbiter provision`](#airkctl-arbiter-provision)
- [`airkctl arbiter recover`](#airkctl-arbiter-recover)
- [`airkctl arbiter remove`](#airkctl-arbiter-remove)
- [`airkctl arbiter status`](#airkctl-arbiter-status)
- [`airkctl arbiter status-legacy`](#airkctl-arbiter-status-legacy)
- [`airkctl code-facts`](#airkctl-code-facts)
- [`airkctl configure`](#airkctl-configure)
- [`airkctl context`](#airkctl-context)
- [`airkctl explorer`](#airkctl-explorer)
- [`airkctl explorer draft-plan`](#airkctl-explorer-draft-plan)
- [`airkctl explorer draft-search`](#airkctl-explorer-draft-search)
- [`airkctl explorer draft-strategy`](#airkctl-explorer-draft-strategy)
- [`airkctl explorer get-handoff`](#airkctl-explorer-get-handoff)
- [`airkctl explorer get-template`](#airkctl-explorer-get-template)
- [`airkctl explorer list-templates`](#airkctl-explorer-list-templates)
- [`airkctl explorer proposal-status`](#airkctl-explorer-proposal-status)
- [`airkctl explorer suggest-view`](#airkctl-explorer-suggest-view)
- [`airkctl explorer validate-draft`](#airkctl-explorer-validate-draft)
- [`airkctl facts`](#airkctl-facts)
- [`airkctl feedback`](#airkctl-feedback)
- [`airkctl files`](#airkctl-files)
- [`airkctl find`](#airkctl-find)
- [`airkctl folders`](#airkctl-folders)
- [`airkctl hook`](#airkctl-hook)
- [`airkctl imports`](#airkctl-imports)
- [`airkctl index`](#airkctl-index)
- [`airkctl info`](#airkctl-info)
- [`airkctl init`](#airkctl-init)
- [`airkctl inspect`](#airkctl-inspect)
- [`airkctl jobs`](#airkctl-jobs)
- [`airkctl jobs cancel`](#airkctl-jobs-cancel)
- [`airkctl jobs get`](#airkctl-jobs-get)
- [`airkctl jobs retry`](#airkctl-jobs-retry)
- [`airkctl library`](#airkctl-library)
- [`airkctl library change`](#airkctl-library-change)
- [`airkctl library describe`](#airkctl-library-describe)
- [`airkctl library list`](#airkctl-library-list)
- [`airkctl library rename`](#airkctl-library-rename)
- [`airkctl library retire`](#airkctl-library-retire)
- [`airkctl library set-create`](#airkctl-library-set-create)
- [`airkctl library set-delete`](#airkctl-library-set-delete)
- [`airkctl library set-rename`](#airkctl-library-set-rename)
- [`airkctl library setup`](#airkctl-library-setup)
- [`airkctl library setup-apply`](#airkctl-library-setup-apply)
- [`airkctl library show`](#airkctl-library-show)
- [`airkctl map`](#airkctl-map)
- [`airkctl model-catalog`](#airkctl-model-catalog)
- [`airkctl open`](#airkctl-open)
- [`airkctl outline`](#airkctl-outline)
- [`airkctl parse`](#airkctl-parse)
- [`airkctl pause`](#airkctl-pause)
- [`airkctl progress`](#airkctl-progress)
- [`airkctl projects`](#airkctl-projects)
- [`airkctl read`](#airkctl-read)
- [`airkctl records`](#airkctl-records)
- [`airkctl records list`](#airkctl-records-list)
- [`airkctl records owner`](#airkctl-records-owner)
- [`airkctl records settings`](#airkctl-records-settings)
- [`airkctl records settings disclosure`](#airkctl-records-settings-disclosure)
- [`airkctl records settings set`](#airkctl-records-settings-set)
- [`airkctl records settings show`](#airkctl-records-settings-show)
- [`airkctl records show`](#airkctl-records-show)
- [`airkctl records trace`](#airkctl-records-trace)
- [`airkctl refs`](#airkctl-refs)
- [`airkctl related`](#airkctl-related)
- [`airkctl relationships`](#airkctl-relationships)
- [`airkctl resume`](#airkctl-resume)
- [`airkctl rotate`](#airkctl-rotate)
- [`airkctl scope`](#airkctl-scope)
- [`airkctl scope default`](#airkctl-scope-default)
- [`airkctl scope defaults`](#airkctl-scope-defaults)
- [`airkctl scope select`](#airkctl-scope-select)
- [`airkctl search`](#airkctl-search)
- [`airkctl service`](#airkctl-service)
- [`airkctl service abandon-lifecycle`](#airkctl-service-abandon-lifecycle)
- [`airkctl service health`](#airkctl-service-health)
- [`airkctl service inventory`](#airkctl-service-inventory)
- [`airkctl service login`](#airkctl-service-login)
- [`airkctl service logs`](#airkctl-service-logs)
- [`airkctl service prepare-configuration`](#airkctl-service-prepare-configuration)
- [`airkctl service prepare-registration`](#airkctl-service-prepare-registration)
- [`airkctl service prepare-storage`](#airkctl-service-prepare-storage)
- [`airkctl service purge`](#airkctl-service-purge)
- [`airkctl service purge-plan`](#airkctl-service-purge-plan)
- [`airkctl service record-error`](#airkctl-service-record-error)
- [`airkctl service register`](#airkctl-service-register)
- [`airkctl service requests`](#airkctl-service-requests)
- [`airkctl service requests forget`](#airkctl-service-requests-forget)
- [`airkctl service requests list`](#airkctl-service-requests-list)
- [`airkctl service requests prepare`](#airkctl-service-requests-prepare)
- [`airkctl service requests prepare-configuration`](#airkctl-service-requests-prepare-configuration)
- [`airkctl service requests retry`](#airkctl-service-requests-retry)
- [`airkctl service restart`](#airkctl-service-restart)
- [`airkctl service rpc`](#airkctl-service-rpc)
- [`airkctl service setup`](#airkctl-service-setup)
- [`airkctl service setup-receipt`](#airkctl-service-setup-receipt)
- [`airkctl service shutdown`](#airkctl-service-shutdown)
- [`airkctl service start`](#airkctl-service-start)
- [`airkctl service status`](#airkctl-service-status)
- [`airkctl service stop`](#airkctl-service-stop)
- [`airkctl service uninstall`](#airkctl-service-uninstall)
- [`airkctl session`](#airkctl-session)
- [`airkctl settings`](#airkctl-settings)
- [`airkctl setup-model`](#airkctl-setup-model)
- [`airkctl status`](#airkctl-status)
- [`airkctl symbol`](#airkctl-symbol)
- [`airkctl tests`](#airkctl-tests)
- [`airkctl tools`](#airkctl-tools)
- [`airkctl tools call`](#airkctl-tools-call)
- [`airkctl tools help`](#airkctl-tools-help)
- [`airkctl tools list`](#airkctl-tools-list)
- [`airkctl tools shell`](#airkctl-tools-shell)
- [`airkctl usage`](#airkctl-usage)
- [`airkctl usage calibrate`](#airkctl-usage-calibrate)
- [`airkctl usage clear`](#airkctl-usage-clear)
- [`airkctl usage configure`](#airkctl-usage-configure)
- [`airkctl usage feedback`](#airkctl-usage-feedback)
- [`airkctl usage import`](#airkctl-usage-import)
- [`airkctl usage policy`](#airkctl-usage-policy)
- [`airkctl usage report`](#airkctl-usage-report)
- [`airkctl version`](#airkctl-version)
- [`airkctl watch`](#airkctl-watch)
- [`airkctl workbench`](#airkctl-workbench)
- [`airkctl workbench agent`](#airkctl-workbench-agent)
- [`airkctl workbench agent list`](#airkctl-workbench-agent-list)
- [`airkctl workbench agent read`](#airkctl-workbench-agent-read)
- [`airkctl workbench agent send`](#airkctl-workbench-agent-send)
- [`airkctl workbench agent start`](#airkctl-workbench-agent-start)
- [`airkctl workbench agent stop`](#airkctl-workbench-agent-stop)
- [`airkctl workbench agent wait`](#airkctl-workbench-agent-wait)
- [`airkctl workbench brief`](#airkctl-workbench-brief)
- [`airkctl workbench brief open`](#airkctl-workbench-brief-open)
- [`airkctl workbench citation`](#airkctl-workbench-citation)
- [`airkctl workbench citation open`](#airkctl-workbench-citation-open)
- [`airkctl workbench citation verify`](#airkctl-workbench-citation-verify)
- [`airkctl workbench clients`](#airkctl-workbench-clients)
- [`airkctl workbench decision`](#airkctl-workbench-decision)
- [`airkctl workbench decision open`](#airkctl-workbench-decision-open)
- [`airkctl workbench evidence`](#airkctl-workbench-evidence)
- [`airkctl workbench evidence open`](#airkctl-workbench-evidence-open)
- [`airkctl workbench find`](#airkctl-workbench-find)
- [`airkctl workbench help`](#airkctl-workbench-help)
- [`airkctl workbench index`](#airkctl-workbench-index)
- [`airkctl workbench index pause`](#airkctl-workbench-index-pause)
- [`airkctl workbench index resume`](#airkctl-workbench-index-resume)
- [`airkctl workbench index status`](#airkctl-workbench-index-status)
- [`airkctl workbench index watch`](#airkctl-workbench-index-watch)
- [`airkctl workbench note`](#airkctl-workbench-note)
- [`airkctl workbench note open`](#airkctl-workbench-note-open)
- [`airkctl workbench open`](#airkctl-workbench-open)
- [`airkctl workbench preview`](#airkctl-workbench-preview)
- [`airkctl workbench project`](#airkctl-workbench-project)
- [`airkctl workbench read-work`](#airkctl-workbench-read-work)
- [`airkctl workbench record`](#airkctl-workbench-record)
- [`airkctl workbench record list`](#airkctl-workbench-record-list)
- [`airkctl workbench record show`](#airkctl-workbench-record-show)
- [`airkctl workbench record trace`](#airkctl-workbench-record-trace)
- [`airkctl workbench records`](#airkctl-workbench-records)
- [`airkctl workbench records owner`](#airkctl-workbench-records-owner)
- [`airkctl workbench records settings`](#airkctl-workbench-records-settings)
- [`airkctl workbench records settings disclosure`](#airkctl-workbench-records-settings-disclosure)
- [`airkctl workbench records settings set`](#airkctl-workbench-records-settings-set)
- [`airkctl workbench records settings show`](#airkctl-workbench-records-settings-show)
- [`airkctl workbench related`](#airkctl-workbench-related)
- [`airkctl workbench result`](#airkctl-workbench-result)
- [`airkctl workbench result export`](#airkctl-workbench-result-export)
- [`airkctl workbench result export catalog`](#airkctl-workbench-result-export-catalog)
- [`airkctl workbench result export management`](#airkctl-workbench-result-export-management)
- [`airkctl workbench result export retained`](#airkctl-workbench-result-export-retained)
- [`airkctl workbench scoring`](#airkctl-workbench-scoring)
- [`airkctl workbench scoring cancel`](#airkctl-workbench-scoring-cancel)
- [`airkctl workbench scoring import`](#airkctl-workbench-scoring-import)
- [`airkctl workbench scoring off`](#airkctl-workbench-scoring-off)
- [`airkctl workbench scoring on`](#airkctl-workbench-scoring-on)
- [`airkctl workbench scoring provision`](#airkctl-workbench-scoring-provision)
- [`airkctl workbench scoring recover`](#airkctl-workbench-scoring-recover)
- [`airkctl workbench scoring remove`](#airkctl-workbench-scoring-remove)
- [`airkctl workbench scoring status`](#airkctl-workbench-scoring-status)
- [`airkctl workbench search`](#airkctl-workbench-search)
- [`airkctl workbench send`](#airkctl-workbench-send)
- [`airkctl workbench service`](#airkctl-workbench-service)
- [`airkctl workbench service status`](#airkctl-workbench-service-status)
- [`airkctl workbench settings`](#airkctl-workbench-settings)
- [`airkctl workbench settings child-limit`](#airkctl-workbench-settings-child-limit)
- [`airkctl workbench settings scoring`](#airkctl-workbench-settings-scoring)
- [`airkctl workbench settings scoring cancel`](#airkctl-workbench-settings-scoring-cancel)
- [`airkctl workbench settings scoring import`](#airkctl-workbench-settings-scoring-import)
- [`airkctl workbench settings scoring off`](#airkctl-workbench-settings-scoring-off)
- [`airkctl workbench settings scoring on`](#airkctl-workbench-settings-scoring-on)
- [`airkctl workbench settings scoring provision`](#airkctl-workbench-settings-scoring-provision)
- [`airkctl workbench settings scoring recover`](#airkctl-workbench-settings-scoring-recover)
- [`airkctl workbench settings scoring remove`](#airkctl-workbench-settings-scoring-remove)
- [`airkctl workbench settings scoring status`](#airkctl-workbench-settings-scoring-status)
- [`airkctl workbench settings show`](#airkctl-workbench-settings-show)
- [`airkctl workbench settings tool`](#airkctl-workbench-settings-tool)
- [`airkctl workbench trail`](#airkctl-workbench-trail)

## airkctl

```text
AIRK command-line client: reaches the AIRK service through its local control endpoint

Usage: airkctl [OPTIONS] <COMMAND>

Commands:
  open           Open the AIRK project picker or a saved browser screen
  rotate         Replace the browser HTTP access token and invalidate browser cookies
  feedback       Review and submit a public bug report, feature request or feedback
  records        List, read and manage saved Workbench records
  workbench      Open the interactive Workbench or run a scoped Workbench operation
  arbiter        Explicit optional model configuration, provisioning and recovery
  version        Print the version document: airkctl, its contracts and the installation
  tools          The unified tools: list, help and call
  init           Acknowledge an existing reviewed index mapping and prepare its reserved storage
  model-catalog  Print the offline model catalog and the CPU choice for this host
  session        Serve one editor window's framed session (protocol 2) on stdin/stdout
  hook           The hook adapter a client runs for one event (`airk.agent.hook/1`): reads the client's event on stdin, sends an observation to the service and exits 0 without output
  agents         Agent configuration: endpoint, manual, list, connect, repair and remove; agents need no token (U110)
  scope          Workspace default scopes agents read when a call names no index or index set (U110)
  admin          Open AIRK Admin in the browser or print its local bookmark
  explorer       Offline Explorer drafts, validation and templates; results go to a new --output-file
  settings       Read one project setting view; read-only
  configure      Apply a guarded project configuration draft from --file or --stdin (JSON with an "operation")
  usage          Local usage reporting for the selected project: report, policy, configure (mode), clear, feedback, import, calibrate
  index          Queue indexing for the project (full rebuilds need a reviewed maintenance preview)
  setup-model    Queue the explicit model setup job for the project
  inspect        Queue an inspection of the project's configuration and index
  pause          Pause work for the project
  resume         Resume work paused with `pause`
  watch          Turn native source watching on or off for the project (on keeps the index current after edits), or print its watch status
  progress       Print the project's live indexing progress: the running job's phase and counts, pending and queued jobs, and pause state
  jobs           Read, retry or cancel one job by its ID
  library        The index library: list, show and set up indexes (the admin pages' Index library)
  folders        List the folders in PATH (folders only, links never followed), or the starting list without one (M24: AIRK Admin's Browse dialog)
  projects       List the projects registered with the service (same fields as the MCP `projects` tool)
  service        The AIRK service: start, stop, status, logs, requests and management
  parse          Plan, and with --execute run, a multi-step read-only evidence request
  code-facts     Inspect code facts and signatures with exact default name matching and bounded continuation
  relationships  Follow indexed relationships of a symbol in --direction, optionally of one --kind, up to --hops levels
  status         Print the project's publication, freshness, coverage and job status
  tests          The tests that cover an indexed file, or one symbol it defines, and the command that runs only those (`airk_covering_tests`). Static reading; runs nothing
  find           Where a name or phrase is in the indexed code: definitions, then uses, then text (`find_code`), each with the range of its enclosing definition and the file's role
  related        What belongs with a target or a described change (`related_code`): definition, callers, callees, configuration and documents, each with a role and a reason, then covering tests
  map            Request the indexed repository map (`airk_session_map`). Enable tools.map.enabled in Agent settings
  search         Search indexed evidence; results carry file, line and revision citations
  files          List indexed files under an optional path prefix, with continuation cursors
  read           Read an indexed file's lines (--start-line/--end-line) from the published revision, with a citation
  info           Show what the index knows about one file: language, size, extraction method and parse status
  outline        Read one indexed file's structure in file order; this returns evidence, not an Explorer page proposal
  symbol         Find definitions by exact name by default; use --name-match for suffix/contains variants
  imports        List import and dependency statements found under a path prefix
  facts          List document facts (requirements, dates, decisions, features) extracted from indexed documents
  refs           Find exact-case textual identifier uses; these are candidates, not resolved language references
  context        Read lines around --line in a file (--before/--after), with a citation

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help

  -V, --version
          Print version
```

## airkctl admin

```text
Open AIRK Admin in the browser or print its local bookmark

Usage: airkctl admin [OPTIONS] <COMMAND>

Commands:
  open  Open AIRK Admin in this computer's default browser
  url   Print the local AIRK Admin bookmark

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl admin open

```text
Open AIRK Admin in this computer's default browser.

Needs a local graphical session (refused over SSH).

Usage: airkctl admin open [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --page <PAGE>
          The page to open

          [possible values: overview, index-library, activity, agents, storage, recovery, service, logs, usage, search, help]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --for-folder <FOR_FOLDER>
          Open the index library from a folder action

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --show-index <SHOW_INDEX>
          Open the index library from an index action

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --show-set <SHOW_SET>
          Open this project space (`prj_…`)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl admin url

```text
Print the local AIRK Admin bookmark

Usage: airkctl admin url [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --page <PAGE>
          The page to open

          [possible values: overview, index-library, activity, agents, storage, recovery, service, logs, usage, search, help]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --for-folder <FOR_FOLDER>
          Open the index library from a folder action

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --show-index <SHOW_INDEX>
          Open the index library from an index action

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --show-set <SHOW_SET>
          Open this project space (`prj_…`)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl agents

```text
Agent configuration: endpoint, manual, list, connect, repair and remove; agents need no token (U110)

Usage: airkctl agents [OPTIONS] <COMMAND>

Commands:
  settings           Read the canonical agent settings and revision
  settings-apply     Apply revision-checked agent settings from a JSON request on standard input
  record-disclosure  Read or change the Workbench loopback saved-record policy from the owner CLI
  endpoint           Read the local HTTPS endpoint agents use (URL and TLS issuer); no token is needed (U110)
  manual             Print exact manual setup text for a selected client and file, without editing it
  list               Classify AIRK's entries in agent configuration files; read-only
  connect            Write the AIRK entry for Claude Code, Codex or VS Code: the live loopback endpoint URL, the X-AIRK-Response-Mode header and, with --scope, the X-AIRK-Scope header; no credential (U110)
  repair             Rewrite AIRK entries that name another endpoint or still carry legacy credential fields (Authorization, headersHelper, http_headers_helper, bearer_token_env_var) to the URL-only form (U110)
  hooks              AIRK's hooks in a client's user-level configuration: install (also done by connect), repair (rewrite existing entries to the installed airkctl and current limits; the installer runs it), remove or status. Without --client, install is Claude Code's and the others run for Claude Code, Codex and Copilot
  sessions           List retained Workbench trail sessions or preview and apply one Activity removal
  silence            Folders where AIRK's hooks add nothing: list them, add one, or --remove one
  remove             Remove AIRK entries, optionally selecting exact list rows or a connection

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl agents connect

```text
Write the AIRK entry for Claude Code, Codex or VS Code: the live loopback endpoint URL, the X-AIRK-Response-Mode header and, with --scope, the X-AIRK-Scope header; no credential (U110).

An agent never chooses its scope. Its calls read the configured scope, else the workspace default of the folder its client has open (`scope default`).

Usage: airkctl agents connect [OPTIONS] --client <CLIENT>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --client <CLIENT>
          [possible values: claude, codex, vscode]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --user
          Write the user-level file instead of the project's

      --project <PROJECT>
          The project folder (default: the current directory)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --server-key <SERVER_KEY>
          [default: airk]

      --collection <COLLECTION>
          [default: default]

      --scope <CONFIGURED_SCOPE>
          The index set or index this agent reads, by id or name; written as the entry's X-AIRK-Scope header. Connecting again with another --scope replaces it

      --airkctl <AIRKCTL>
          Unused since U110 (no credential helper is written)

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl agents endpoint

```text
Read the local HTTPS endpoint agents use (URL and TLS issuer); no token is needed (U110)

Usage: airkctl agents endpoint [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl agents hooks

```text
AIRK's hooks in a client's user-level configuration: install (also done by connect), repair (rewrite existing entries to the installed airkctl and current limits; the installer runs it), remove or status. Without --client, install is Claude Code's and the others run for Claude Code, Codex and Copilot

Usage: airkctl agents hooks [OPTIONS] <ACTION>

Arguments:
  <ACTION>
          [possible values: install, repair, remove, status]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>


      --client <CLIENT>
          The client: claude (settings.json), codex (hooks.json) or copilot (Copilot's settings.json, read by its CLI and VS Code)

          [possible values: claude, codex, copilot]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --development
          Write this airkctl's own path instead of the installed airkctl's (a development build)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl agents list

```text
Classify AIRK's entries in agent configuration files; read-only

Usage: airkctl agents list [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --project <PROJECTS>
          A project folder to check (repeatable; default: the current directory)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --no-user
          Leave this user's agent configuration files out

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl agents manual

```text
Print exact manual setup text for a selected client and file, without editing it

Usage: airkctl agents manual [OPTIONS] --client <CLIENT>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>


      --client <CLIENT>
          [possible values: claude, codex, vscode]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --user
          Use this user's configuration file instead of the project file

      --project <PROJECT>
          The project folder (default: the current directory)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --server-key <SERVER_KEY>
          [default: airk]

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl agents record-disclosure

```text
Read or change the Workbench loopback saved-record policy from the owner CLI

Usage: airkctl agents record-disclosure [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory

      --full-text <FULL_TEXT>
          Local programs running as you can read saved records when full text is enabled

          [possible values: true, false]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl agents remove

```text
Remove AIRK entries, optionally selecting exact list rows or a connection

Usage: airkctl agents remove [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --connection-id <CONNECTION_ID>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --entry <ENTRIES>
          Remove exactly this complete agents-list Entry JSON (repeatable); changed targets refuse

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECTS>
          A project folder to check (repeatable; default: the current directory)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --no-user
          Leave this user's agent configuration files out

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl agents repair

```text
Rewrite AIRK entries that name another endpoint or still carry legacy credential fields (Authorization, headersHelper, http_headers_helper, bearer_token_env_var) to the URL-only form (U110)

Usage: airkctl agents repair [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --connection-id <CONNECTION_ID>
          Ignored since U110: agent connections no longer exist

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --project <PROJECTS>
          A project folder to check (repeatable; default: the current directory)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --no-user
          Leave this user's agent configuration files out

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --airkctl <AIRKCTL>
          Unused since U110 (no credential helper is written)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl agents sessions

```text
List retained Workbench trail sessions or preview and apply one Activity removal

Usage: airkctl agents sessions [OPTIONS] --index <INDEX>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>


      --index <INDEX>
          The exact admitted index

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --after <AFTER>
          Continue after the last visible session returned by the previous list

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --clear
          Preview removal of the selected session, or apply a reviewed preview

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --session <SESSION>


      --collection <COLLECTION>
          [default: default]

      --review <REVIEW>
          Apply the exact removal preview issued by this service

  -h, --help
          Print help
```

## airkctl agents settings

```text
Read the canonical agent settings and revision

Usage: airkctl agents settings [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>


      --section <SECTION>
          Read a named profile or repository section instead of the global view

          [default: ""]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl agents settings-apply

```text
Apply revision-checked agent settings from a JSON request on standard input

Usage: airkctl agents settings-apply [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl agents silence

```text
Folders where AIRK's hooks add nothing: list them, add one, or --remove one

Usage: airkctl agents silence [OPTIONS] [FOLDER]

Arguments:
  [FOLDER]


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>


      --remove


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl arbiter

```text
Explicit optional model configuration, provisioning and recovery

Usage: airkctl arbiter [OPTIONS] <COMMAND>

Commands:
  status         Inspect optional model readiness, selection and exact per-index enrollment
  status-legacy  Inspect retained CPU configuration/3 and status/2 without device migration
  initialize     Explicitly create disabled Focus/Context state, preserving retained old consent and assets
  migrate        Migrate the exact current CPU configuration to the device configuration under native custody
  configure      Apply an exact current or retained CPU native Configure request
  provision      Explicitly acquire the compiled qualified profile asset closure
  import         Import the exact compiled qualified asset closure from a read-only local bundle
  cancel         Cancel this native optional operation; running native calls drain before removal
  remove         Explicitly remove one optional profile after actual native pins drain
  recover        Recover a retained optional model operation under the current configuration revision

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl arbiter cancel

```text
Cancel this native optional operation; running native calls drain before removal

Usage: airkctl arbiter cancel [OPTIONS] --expected-revision <EXPECTED_REVISION> --stage <STAGE>

Options:
      --legacy
          Use retained CPU configuration/3 only; current device state refuses this path

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --expected-revision <EXPECTED_REVISION>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --stage <STAGE>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl arbiter configure

```text
Apply an exact current or retained CPU native Configure request

Usage: airkctl arbiter configure [OPTIONS] --file <FILE>

Options:
      --legacy
          Use retained CPU configuration/3 only; current device state refuses this path

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --file <FILE>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl arbiter import

```text
Import the exact compiled qualified asset closure from a read-only local bundle

Usage: airkctl arbiter import [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile <PROFILE> --directory <DIRECTORY>

Options:
      --legacy
          Use retained CPU configuration/3 only; current device state refuses this path

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --expected-revision <EXPECTED_REVISION>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --profile <PROFILE>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --directory <DIRECTORY>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl arbiter initialize

```text
Explicitly create disabled Focus/Context state, preserving retained old consent and assets

Usage: airkctl arbiter initialize [OPTIONS]

Options:
      --legacy
          Use retained CPU configuration/3 only; current device state refuses this path

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --expected-legacy-configuration <EXPECTED_LEGACY_CONFIGURATION>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl arbiter migrate

```text
Migrate the exact current CPU configuration to the device configuration under native custody

Usage: airkctl arbiter migrate [OPTIONS] --expected-revision <EXPECTED_REVISION> --expected-configuration <EXPECTED_CONFIGURATION>

Options:
      --expected-revision <EXPECTED_REVISION>


      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --expected-configuration <EXPECTED_CONFIGURATION>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl arbiter provision

```text
Explicitly acquire the compiled qualified profile asset closure

Usage: airkctl arbiter provision [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile <PROFILE>

Options:
      --legacy
          Use retained CPU configuration/3 only; current device state refuses this path

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --expected-revision <EXPECTED_REVISION>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --profile <PROFILE>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl arbiter recover

```text
Recover a retained optional model operation under the current configuration revision

Usage: airkctl arbiter recover [OPTIONS] --expected-revision <EXPECTED_REVISION> --stage <STAGE>

Options:
      --legacy
          Use retained CPU configuration/3 only; current device state refuses this path

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --expected-revision <EXPECTED_REVISION>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --stage <STAGE>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl arbiter remove

```text
Explicitly remove one optional profile after actual native pins drain

Usage: airkctl arbiter remove [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile <PROFILE>

Options:
      --legacy
          Use retained CPU configuration/3 only; current device state refuses this path

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --expected-revision <EXPECTED_REVISION>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --profile <PROFILE>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl arbiter status

```text
Inspect optional model readiness, selection and exact per-index enrollment

Usage: airkctl arbiter status [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl arbiter status-legacy

```text
Inspect retained CPU configuration/3 and status/2 without device migration

Usage: airkctl arbiter status-legacy [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl code-facts

```text
Inspect code facts and signatures with exact default name matching and bounded continuation

Usage: airkctl code-facts [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --verification <VERIFICATION>
          Dated saved-source checks; default Report, bounded to 8 sources, 16 MiB and 2000 ms. Off skips checking

          [possible values: off, report, require]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --verification-max-sources <VERIFICATION_MAX_SOURCES>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --verification-max-bytes <VERIFICATION_MAX_BYTES>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --collection <COLLECTION>
          [default: default]

      --name-match <NAME_MATCH>
          Default exact lookup; suffix/contains match simple or qualified names case-sensitively

          [possible values: exact, suffix, contains]

      --include-count
          Request qualified match counts; a bounded partial scan can report an unknown total

      --compact [<COMPACT>]
          False includes rich facts and durable IDs; independent of response mode

          [possible values: true, false]

      --cursor <CURSOR>
          Continue the same revision-bound discovery with unchanged filters

      --symbol-key <SYMBOL_KEY>
          Durable symbol key from indexed continuity evidence; excludes textual filters

      --name <NAME>


      --kind <KIND>


      --language <LANGUAGE>


      --path-prefix <PATH_PREFIX>
          [default: ""]

      --path <PATH>
          Exact indexed file path; takes precedence over --path-prefix

      --start-line <START_LINE>
          First line (1-based, inclusive) of a range in --path; facts whose lines overlap it match

      --end-line <END_LINE>
          Last line (1-based, inclusive) of the --path range

      --minimal
          Minimal rows with their enclosing scope; path, hash and provenance once per file

      --limit <LIMIT>
          [default: 10]

      --max-bytes <MAX_BYTES>
          [default: 8192]

  -h, --help
          Print help
```

## airkctl configure

```text
Apply a guarded project configuration draft from --file or --stdin (JSON with an "operation")

Usage: airkctl configure [OPTIONS]

Options:
      --file <FILE>


      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --stdin


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl context

```text
Read lines around --line in a file (--before/--after), with a citation

Usage: airkctl context [OPTIONS] <PATH> <LINE>

Arguments:
  <PATH>


  <LINE>


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --verification <VERIFICATION>
          Dated saved-source checks; default Report, bounded to 8 sources, 16 MiB and 2000 ms. Off skips checking

          [possible values: off, report, require]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --verification-max-sources <VERIFICATION_MAX_SOURCES>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --verification-max-bytes <VERIFICATION_MAX_BYTES>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --collection <COLLECTION>
          [default: default]

      --revision <REVISION>


      --if-evidence <IF_EVIDENCE>


      --follow-moves


      --known-hash <KNOWN_HASH>


      --artifact-id <ARTIFACT_ID>


      --before <BEFORE>
          [default: 5]

      --after <AFTER>
          [default: 5]

      --max-bytes <MAX_BYTES>
          [default: 8192]

  -h, --help
          Print help
```

## airkctl explorer

```text
Offline Explorer drafts, validation and templates; results go to a new --output-file

Usage: airkctl explorer [OPTIONS] <COMMAND>

Commands:
  draft-search     Write a proposed Explorer Search form (MCP draft_search) after schema validation
  draft-strategy   Write a proposed Explorer strategy (MCP draft_strategy)
  draft-plan       Write a proposed Explorer plan (MCP draft_plan)
  suggest-view     Write a proposed Explorer view (MCP suggest_view)
  validate-draft   Validate a draft without writing a proposal
  list-templates   List the bundled strategy templates
  get-template     Write one bundled template
  proposal-status  Report the status of a written draft
  get-handoff      Write a handoff a VS Code window shared through its session (M12)

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl explorer draft-plan

```text
Write a proposed Explorer plan (MCP draft_plan)

Usage: airkctl explorer draft-plan [OPTIONS] --output-file <OUTPUT_FILE>

Options:
      --args <ARGS>
          Tool arguments as one JSON object, exactly as for the MCP tool of the same name

          [default: {}]

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --output-file <OUTPUT_FILE>
          New file for the result (must not exist). Results are never sent to an Explorer Inbox

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl explorer draft-search

```text
Write a proposed Explorer Search form (MCP draft_search) after schema validation

Usage: airkctl explorer draft-search [OPTIONS] --output-file <OUTPUT_FILE>

Options:
      --args <ARGS>
          Tool arguments as one JSON object, exactly as for the MCP tool of the same name

          [default: {}]

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --output-file <OUTPUT_FILE>
          New file for the result (must not exist). Results are never sent to an Explorer Inbox

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl explorer draft-strategy

```text
Write a proposed Explorer strategy (MCP draft_strategy)

Usage: airkctl explorer draft-strategy [OPTIONS] --output-file <OUTPUT_FILE>

Options:
      --args <ARGS>
          Tool arguments as one JSON object, exactly as for the MCP tool of the same name

          [default: {}]

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --output-file <OUTPUT_FILE>
          New file for the result (must not exist). Results are never sent to an Explorer Inbox

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl explorer get-handoff

```text
Write a handoff a VS Code window shared through its session (M12)

Usage: airkctl explorer get-handoff [OPTIONS] --handoff-id <HANDOFF_ID> --output-file <OUTPUT_FILE>

Options:
      --handoff-id <HANDOFF_ID>
          The handoff id the window published

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --output-file <OUTPUT_FILE>
          New file for the handoff (must not exist)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl explorer get-template

```text
Write one bundled template

Usage: airkctl explorer get-template [OPTIONS] --output-file <OUTPUT_FILE>

Options:
      --args <ARGS>
          Tool arguments as one JSON object, exactly as for the MCP tool of the same name

          [default: {}]

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --output-file <OUTPUT_FILE>
          New file for the result (must not exist). Results are never sent to an Explorer Inbox

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl explorer list-templates

```text
List the bundled strategy templates

Usage: airkctl explorer list-templates [OPTIONS] --output-file <OUTPUT_FILE>

Options:
      --args <ARGS>
          Tool arguments as one JSON object, exactly as for the MCP tool of the same name

          [default: {}]

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --output-file <OUTPUT_FILE>
          New file for the result (must not exist). Results are never sent to an Explorer Inbox

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl explorer proposal-status

```text
Report the status of a written draft

Usage: airkctl explorer proposal-status [OPTIONS] --draft <DRAFT> --output-file <OUTPUT_FILE>

Options:
      --draft <DRAFT>
          The draft file (at most 1 MiB)

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --output-file <OUTPUT_FILE>
          New file for the result (must not exist)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl explorer suggest-view

```text
Write a proposed Explorer view (MCP suggest_view)

Usage: airkctl explorer suggest-view [OPTIONS] --output-file <OUTPUT_FILE>

Options:
      --args <ARGS>
          Tool arguments as one JSON object, exactly as for the MCP tool of the same name

          [default: {}]

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --output-file <OUTPUT_FILE>
          New file for the result (must not exist). Results are never sent to an Explorer Inbox

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl explorer validate-draft

```text
Validate a draft without writing a proposal

Usage: airkctl explorer validate-draft [OPTIONS] --output-file <OUTPUT_FILE>

Options:
      --args <ARGS>
          Tool arguments as one JSON object, exactly as for the MCP tool of the same name

          [default: {}]

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --output-file <OUTPUT_FILE>
          New file for the result (must not exist). Results are never sent to an Explorer Inbox

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl facts

```text
List document facts (requirements, dates, decisions, features) extracted from indexed documents

Usage: airkctl facts [OPTIONS] [PATH_PREFIX]

Arguments:
  [PATH_PREFIX]
          [default: ""]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --verification <VERIFICATION>
          Dated saved-source checks; default Report, bounded to 8 sources, 16 MiB and 2000 ms. Off skips checking

          [possible values: off, report, require]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --verification-max-sources <VERIFICATION_MAX_SOURCES>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --verification-max-bytes <VERIFICATION_MAX_BYTES>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --collection <COLLECTION>
          [default: default]

      --compact [<COMPACT>]
          False includes rich facts and durable IDs; independent of response mode

          [possible values: true, false]

      --cursor <CURSOR>
          Continue the same revision-bound discovery with unchanged filters

      --document-key <DOCUMENT_KEY>
          Durable document key; excludes textual filters

      --name <NAME>


      --kind <KIND>
          Exact document fact category, such as requirement, date, architecture or feature

      --limit <LIMIT>
          [default: 50]

      --max-bytes <MAX_BYTES>
          [default: 8192]

  -h, --help
          Print help
```

## airkctl feedback

```text
Review and submit a public bug report, feature request or feedback

Usage: airkctl feedback [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl files

```text
List indexed files under an optional path prefix, with continuation cursors

Usage: airkctl files [OPTIONS] [PREFIX]

Arguments:
  [PREFIX]
          [default: ""]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --verification <VERIFICATION>
          Dated saved-source checks; default Report, bounded to 8 sources, 16 MiB and 2000 ms. Off skips checking

          [possible values: off, report, require]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --verification-max-sources <VERIFICATION_MAX_SOURCES>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --verification-max-bytes <VERIFICATION_MAX_BYTES>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --collection <COLLECTION>
          [default: default]

      --cursor <CURSOR>
          Continue the same revision-bound discovery with unchanged filters

      --limit <LIMIT>
          [default: 10]

      --max-bytes <MAX_BYTES>
          [default: 8192]

  -h, --help
          Print help
```

## airkctl find

```text
Where a name or phrase is in the indexed code: definitions, then uses, then text (`find_code`), each with the range of its enclosing definition and the file's role

Usage: airkctl find [OPTIONS] <QUERY>

Arguments:
  <QUERY>
          A name, a dotted name, or a phrase

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --kind <KIND>
          Only definition, uses or text

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --path <PATH>
          Indexed path prefix to look under

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --limit <LIMIT>
          Locations to return (default and maximum from the agent settings)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --detail
          Add each definition's syntax kind and signature

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl folders

```text
List the folders in PATH (folders only, links never followed), or the starting list without one (M24: AIRK Admin's Browse dialog)

Usage: airkctl folders [OPTIONS] [PATH]

Arguments:
  [PATH]
          An absolute folder path; omit it for drives, your home folder and the AIRK data location

Options:
      --hidden
          Include hidden folders

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --after <AFTER>
          Continue after this folder name (the previous page's `continuation`)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl hook

```text
The hook adapter a client runs for one event (`airk.agent.hook/1`): reads the client's event on stdin, sends an observation to the service and exits 0 without output

Usage: airkctl hook [OPTIONS] <CLIENT> [EVENT]

Arguments:
  <CLIENT>
          The client whose event format stdin carries: claude-code, codex or copilot

  [EVENT]
          The client's event name, for a client whose input names none (copilot)

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl imports

```text
List import and dependency statements found under a path prefix

Usage: airkctl imports [OPTIONS] [PATH_PREFIX]

Arguments:
  [PATH_PREFIX]
          [default: ""]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --verification <VERIFICATION>
          Dated saved-source checks; default Report, bounded to 8 sources, 16 MiB and 2000 ms. Off skips checking

          [possible values: off, report, require]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --verification-max-sources <VERIFICATION_MAX_SOURCES>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --verification-max-bytes <VERIFICATION_MAX_BYTES>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --collection <COLLECTION>
          [default: default]

      --compact [<COMPACT>]
          False includes rich facts and durable IDs; independent of response mode

          [possible values: true, false]

      --cursor <CURSOR>
          Continue the same revision-bound discovery with unchanged filters

  -h, --help
          Print help
```

## airkctl index

```text
Queue indexing for the project (full rebuilds need a reviewed maintenance preview)

Usage: airkctl index [OPTIONS]

Options:
      --full


      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl info

```text
Show what the index knows about one file: language, size, extraction method and parse status

Usage: airkctl info [OPTIONS] <PATH>

Arguments:
  <PATH>


Options:
      --include-profile-families
          Include eighteen metadata-only effective profile family observations for this file. Collection policy is unavailable under partial Project scopes. Reporting adds no source reads or profile migration; existing verification remains independent.

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --verification <VERIFICATION>
          Dated saved-source checks; default Report, bounded to 8 sources, 16 MiB and 2000 ms. Off skips checking

          [possible values: off, report, require]

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --verification-max-sources <VERIFICATION_MAX_SOURCES>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --verification-max-bytes <VERIFICATION_MAX_BYTES>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --collection <COLLECTION>
          [default: default]

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --revision <REVISION>


      --if-evidence <IF_EVIDENCE>


      --follow-moves


      --known-hash <KNOWN_HASH>


      --artifact-id <ARTIFACT_ID>


  -h, --help
          Print help
```

## airkctl init

```text
Acknowledge an existing reviewed index mapping and prepare its reserved storage.

In an authority-1 catalog, --root/--data-dir/--collection must exactly match an existing ready index. New indexes use the reviewed index setup: `airkctl library setup` (or the admin pages' Index library); init creates no index or grant. Authority-zero services retain their legacy registration behavior. For a service on an explicit control directory (the `service-foreground` role), use `airkctl service register --runtime-dir <control>` instead.

Usage: airkctl init [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl inspect

```text
Queue an inspection of the project's configuration and index

Usage: airkctl inspect [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl jobs

```text
Read, retry or cancel one job by its ID

Usage: airkctl jobs [OPTIONS] <COMMAND>

Commands:
  get     Print one job's record
  retry   Retry a failed job
  cancel  Cancel a pending or running job

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl jobs cancel

```text
Cancel a pending or running job

Usage: airkctl jobs cancel [OPTIONS] <ID>

Arguments:
  <ID>


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl jobs get

```text
Print one job's record

Usage: airkctl jobs get [OPTIONS] <ID>

Arguments:
  <ID>


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl jobs retry

```text
Retry a failed job

Usage: airkctl jobs retry [OPTIONS] <ID>

Arguments:
  <ID>


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl library

```text
The index library: list, show and set up indexes (the admin pages' Index library)

Usage: airkctl library [OPTIONS] <COMMAND>

Commands:
  list         One catalog page (or every page with --all): indexes, index sets (projects), memberships, sources, grants or contexts
  show         One catalog entity: an index or an index set
  setup        Draft a new index for --root (and --data-dir) and print the service's review; --apply also creates it
  setup-apply  Apply a draft `setup` printed (the whole `catalog_index_setup_draft` line or its `draft`)
  change       Preview any catalog operation (JSON, as the admin pages send it); --yes applies the preview
  set-create   Create an index set; with --index, add each index with every enabled source root, whole (an empty set with the same name is reused instead of creating another)
  set-rename   Rename an index set
  set-delete   Delete an index set (its indexes stay); needs --confirm <set name>
  rename       Rename an index
  retire       Retire an index (stop tracking it); needs --confirm <index name>
  describe     Set or clear the description of an index or an index set; agents read it in list_scopes (without one, a description is generated from the name and paths)

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl library change

```text
Preview any catalog operation (JSON, as the admin pages send it); --yes applies the preview

Usage: airkctl library change [OPTIONS] --operation <OPERATION>

Options:
      --operation <OPERATION>
          The `CatalogOperation` JSON, for example {"operation":"rename_index",…}

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --yes
          Apply the previewed change

      --confirm <CONFIRM>
          The target's current name (or a context's id), typed to confirm a delete, removal or retirement (U98)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --runtime-dir <RUNTIME_DIR>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl library describe

```text
Set or clear the description of an index or an index set; agents read it in list_scopes (without one, a description is generated from the name and paths)

Usage: airkctl library describe [OPTIONS]

Options:
      --index <INDEX>
          The index (`idx_…`)

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --set <SET>
          The index set (`prj_…`)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --text <TEXT>
          The description: at most 1 KiB, newlines allowed, no other control characters

      --clear
          Remove the stored description

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --yes
          Apply the previewed change

      --collection <COLLECTION>
          [default: default]

      --confirm <CONFIRM>
          The target's current name (or a context's id), typed to confirm a delete, removal or retirement (U98)

      --runtime-dir <RUNTIME_DIR>


  -h, --help
          Print help
```

## airkctl library list

```text
One catalog page (or every page with --all): indexes, index sets (projects), memberships, sources, grants or contexts

Usage: airkctl library list [OPTIONS]

Options:
      --kind <KIND>
          [default: indexes]
          [possible values: indexes, projects, memberships, sources, grants, contexts]

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --index <INDEX>
          Limit memberships or sources to one index (`idx_…`)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --set <SET>
          Limit memberships to one index set (`prj_…`)

      --after <AFTER>
          A continuation cursor a previous page printed (JSON)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --revision <REVISION>
          Pin the page to this catalog revision (defaults to the continuation's revision)

      --collection <COLLECTION>
          [default: default]

      --limit <LIMIT>
          Maximum rows returned in one page

          [default: 32]

      --max-bytes <MAX_BYTES>
          Maximum serialized bytes in one page

          [default: 49152]

      --all
          Follow every continuation at the first page's revision

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

  -h, --help
          Print help
```

## airkctl library rename

```text
Rename an index

Usage: airkctl library rename [OPTIONS] --index <INDEX> --name <NAME>

Options:
      --index <INDEX>


      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --name <NAME>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --yes
          Apply the previewed change

      --confirm <CONFIRM>
          The target's current name (or a context's id), typed to confirm a delete, removal or retirement (U98)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --runtime-dir <RUNTIME_DIR>


      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl library retire

```text
Retire an index (stop tracking it); needs --confirm <index name>

Usage: airkctl library retire [OPTIONS] --index <INDEX>

Options:
      --index <INDEX>


      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --yes
          Apply the previewed change

      --confirm <CONFIRM>
          The target's current name (or a context's id), typed to confirm a delete, removal or retirement (U98)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --runtime-dir <RUNTIME_DIR>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl library set-create

```text
Create an index set; with --index, add each index with every enabled source root, whole (an empty set with the same name is reused instead of creating another)

Usage: airkctl library set-create [OPTIONS] --name <NAME>

Options:
      --name <NAME>


      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --index <INDEXES>
          An index (`idx_…`) to add to the set (repeatable); the memberships apply with --yes

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --yes
          Apply the previewed change

      --confirm <CONFIRM>
          The target's current name (or a context's id), typed to confirm a delete, removal or retirement (U98)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --runtime-dir <RUNTIME_DIR>


      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl library set-delete

```text
Delete an index set (its indexes stay); needs --confirm <set name>

Usage: airkctl library set-delete [OPTIONS] --set <SET>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --set <SET>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --yes
          Apply the previewed change

      --confirm <CONFIRM>
          The target's current name (or a context's id), typed to confirm a delete, removal or retirement (U98)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --runtime-dir <RUNTIME_DIR>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl library set-rename

```text
Rename an index set

Usage: airkctl library set-rename [OPTIONS] --set <SET> --name <NAME>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --set <SET>


      --name <NAME>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --yes
          Apply the previewed change

      --confirm <CONFIRM>
          The target's current name (or a context's id), typed to confirm a delete, removal or retirement (U98)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --runtime-dir <RUNTIME_DIR>


      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl library setup

```text
Draft a new index for --root (and --data-dir) and print the service's review; --apply also creates it

Usage: airkctl library setup [OPTIONS] --name <NAME>

Options:
      --name <NAME>
          The index's display name

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --index-collection <INDEX_COLLECTION>
          The index's collection (default: from the name, lowercase letters, digits and dashes)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --additional <ADDITIONAL>
          An additional source root as ALIAS=PATH (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --watch <WATCH>
          Keep the index current after edits (native source watching)

          [default: on]
          [possible values: on, off]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --revision <REVISION>
          Draft against this catalog revision (default: the current one)

      --apply
          Apply the draft right after printing it

      --collection <COLLECTION>
          [default: default]

      --runtime-dir <RUNTIME_DIR>


  -h, --help
          Print help
```

## airkctl library setup-apply

```text
Apply a draft `setup` printed (the whole `catalog_index_setup_draft` line or its `draft`)

Usage: airkctl library setup-apply [OPTIONS] --draft-file <DRAFT_FILE>

Options:
      --draft-file <DRAFT_FILE>


      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl library show

```text
One catalog entity: an index or an index set

Usage: airkctl library show [OPTIONS]

Options:
      --index <INDEX>


      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --set <SET>


      --revision <REVISION>
          Refuse unless the catalog is at this revision

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --runtime-dir <RUNTIME_DIR>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl map

```text
Request the indexed repository map (`airk_session_map`). Enable tools.map.enabled in Agent settings

Usage: airkctl map [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --focus <FOCUS>
          Choose the full map or focus it on components or testing

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl model-catalog

```text
Print the offline model catalog and the CPU choice for this host

Usage: airkctl model-catalog [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl open

```text
Open the AIRK project picker or a saved browser screen

Usage: airkctl open [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --path <PATH>
          [default: /admin]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl outline

```text
Read one indexed file's structure in file order; this returns evidence, not an Explorer page proposal

Usage: airkctl outline [OPTIONS] <PATH>

Arguments:
  <PATH>


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --verification <VERIFICATION>
          Dated saved-source checks; default Report, bounded to 8 sources, 16 MiB and 2000 ms. Off skips checking

          [possible values: off, report, require]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --verification-max-sources <VERIFICATION_MAX_SOURCES>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --verification-max-bytes <VERIFICATION_MAX_BYTES>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --collection <COLLECTION>
          [default: default]

      --cursor <CURSOR>
          Continue the same revision-bound discovery with unchanged filters

      --compact [<COMPACT>]
          Return minimal names/kinds/lines/signatures with shared original file/provenance bindings

          [possible values: true, false]

      --revision <REVISION>


      --if-evidence <IF_EVIDENCE>


      --follow-moves


      --known-hash <KNOWN_HASH>


      --artifact-id <ARTIFACT_ID>


      --limit <LIMIT>
          [default: 50]

      --max-bytes <MAX_BYTES>
          [default: 8192]

  -h, --help
          Print help
```

## airkctl parse

```text
Plan, and with --execute run, a multi-step read-only evidence request.

Give a natural-language request as the TEXT argument, or a structured plan with --request FILE ('-' for stdin). Without --execute it only prints the plan; same contract as the MCP `parse` tool. Never writes sources.

Usage: airkctl parse [OPTIONS] [TEXT]

Arguments:
  [TEXT]


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --verification <VERIFICATION>
          Dated saved-source checks; default Report, bounded to 8 sources, 16 MiB and 2000 ms. Off skips checking

          [possible values: off, report, require]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --verification-max-sources <VERIFICATION_MAX_SOURCES>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --verification-max-bytes <VERIFICATION_MAX_BYTES>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --collection <COLLECTION>
          [default: default]

      --project <PROJECT>
          Configured native project binding (alias for global --service-project)

      --execute


      --request <REQUEST>
          Structured request file; '-' reads bounded JSON from stdin

      --path-prefix <PATH_PREFIX>
          [default: ""]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl pause

```text
Pause work for the project

Usage: airkctl pause [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl progress

```text
Print the project's live indexing progress: the running job's phase and counts, pending and queued jobs, and pause state

Usage: airkctl progress [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl projects

```text
List the projects registered with the service (same fields as the MCP `projects` tool)

Usage: airkctl projects [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl read

```text
Read an indexed file's lines (--start-line/--end-line) from the published revision, with a citation

Usage: airkctl read [OPTIONS] --start-line <START_LINE> --end-line <END_LINE> <PATH>

Arguments:
  <PATH>


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --verification <VERIFICATION>
          Dated saved-source checks; default Report, bounded to 8 sources, 16 MiB and 2000 ms. Off skips checking

          [possible values: off, report, require]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --verification-max-sources <VERIFICATION_MAX_SOURCES>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --verification-max-bytes <VERIFICATION_MAX_BYTES>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --collection <COLLECTION>
          [default: default]

      --revision <REVISION>


      --if-evidence <IF_EVIDENCE>


      --follow-moves


      --known-hash <KNOWN_HASH>


      --artifact-id <ARTIFACT_ID>


      --start-line <START_LINE>


      --end-line <END_LINE>


      --max-bytes <MAX_BYTES>
          [default: 8192]

  -h, --help
          Print help
```

## airkctl records

```text
List, read and manage saved Workbench records

Usage: airkctl records [OPTIONS] <COMMAND>

Commands:
  list      List one page of saved records for a catalog Project
  show      Show one saved record and its citations
  trace     Trace one page of direct references, including retained locators
  settings  Inspect or change record capture, retention and loopback disclosure
  owner     Run an explicit record operation from a JSON request on stdin

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl records list

```text
List one page of saved records for a catalog Project.

A one-shot command needs --index, --set or --workspace resolving to one index. An I2 session can reuse its admitted window scope.

Usage: airkctl records list [OPTIONS] --project <PROJECT>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --project <PROJECT>
          Catalog Project to list within the admitted index

      --class <CLASSES>
          Restrict results to these record classes (repeatable)

          [possible values: decision, brief, review-note, selected-evidence, change-report, activity, saved-query, reusable-read-plan]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --retention <RETENTION>
          Restrict results to this saved retention mode

          [possible values: days_90, until_removed]

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --limit <LIMIT>
          Native record page size

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --max-bytes <MAX_BYTES>
          Native response byte budget

      --collection <COLLECTION>
          [default: default]

      --cursor <CURSOR>
          Continue a list page with the same native selection and filters

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl records owner

```text
Run an explicit record operation from a JSON request on stdin

Usage: airkctl records owner [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl records settings

```text
Inspect or change record capture, retention and loopback disclosure

Usage: airkctl records settings [OPTIONS] [COMMAND]

Commands:
  show        Show the global settings document with the record policies and revision
  set         Set capture or retention for new records of one class on the owner channel
  disclosure  Read or change saved-work disclosure on the owner channel

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl records settings disclosure

```text
Read or change saved-work disclosure on the owner channel

Usage: airkctl records settings disclosure [OPTIONS]

Options:
      --full-text <FULL_TEXT>
          Local programs running as you can read saved records when full text is enabled

          [possible values: true, false]

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl records settings set

```text
Set capture or retention for new records of one class on the owner channel

Usage: airkctl records settings set [OPTIONS] --expected-revision <EXPECTED_REVISION> <CLASS>

Arguments:
  <CLASS>
          [possible values: activity, conversation, brief, decision, selected-evidence, change-report, review-note, saved-query, reusable-read-plan]

Options:
      --expected-revision <EXPECTED_REVISION>
          Revision returned by records settings show

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --capture <CAPTURE>
          Activity and conversation capture level

          [possible values: outline, full_text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --retention <RETENTION>
          Retention for this record class

          [possible values: days_90, until_removed]

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl records settings show

```text
Show the global settings document with the record policies and revision

Usage: airkctl records settings show [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl records show

```text
Show one saved record and its citations.

A one-shot command needs --index, --set or --workspace resolving to one index. An I2 session can reuse its admitted window scope.

Usage: airkctl records show [OPTIONS] <CLASS> <ID>

Arguments:
  <CLASS>
          [possible values: decision, brief, review-note, selected-evidence, change-report, activity, saved-query, reusable-read-plan]

  <ID>
          ID of the accepted record snapshot

Options:
      --limit <LIMIT>
          Native reference page size

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --max-bytes <MAX_BYTES>
          Native response byte budget

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl records trace

```text
Trace one page of direct references, including retained locators.

A one-shot command needs --index, --set or --workspace resolving to one index. An I2 session can reuse its admitted window scope.

Usage: airkctl records trace [OPTIONS] <CLASS> <ID>

Arguments:
  <CLASS>
          [possible values: decision, brief, review-note, selected-evidence, change-report, activity, saved-query, reusable-read-plan]

  <ID>
          ID of the accepted record snapshot

Options:
      --limit <LIMIT>
          Native reference page size

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --max-bytes <MAX_BYTES>
          Native response byte budget

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --collection <COLLECTION>
          [default: default]

      --cursor <CURSOR>
          Continue a reference page from the same native selection

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl refs

```text
Find exact-case textual identifier uses; these are candidates, not resolved language references

Usage: airkctl refs [OPTIONS] <NAME>

Arguments:
  <NAME>


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --verification <VERIFICATION>
          Dated saved-source checks; default Report, bounded to 8 sources, 16 MiB and 2000 ms. Off skips checking

          [possible values: off, report, require]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --verification-max-sources <VERIFICATION_MAX_SOURCES>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --verification-max-bytes <VERIFICATION_MAX_BYTES>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --collection <COLLECTION>
          [default: default]

      --language <LANGUAGE>
          Exact indexed extraction-language label; not a filename-extension filter

      --evidence-kind <EVIDENCE_KIND>
          Indexed evidence classification; unknown includes unclassified extraction

          [possible values: code, document, configuration, unknown]

      --exclude-path-prefix <EXCLUDE_PATH_PREFIX>
          Exclude one literal collection-relative prefix from this query only

      --cursor <CURSOR>
          Continue one exact publication with identical identifier, filters and ordering

      --order <ORDER>
          Omit for the legacy response; paged index order uses stable IDs, with path/code_first alternatives

          [possible values: index, path, code_first]

      --include-files
          Summarize returned page records by file; bounded metadata is additional to the text-byte budget

      --include-count
          Request candidate-scoped counts; the whole-query total remains unknown

      --path-prefix <PATH_PREFIX>
          [default: ""]

      --limit <LIMIT>
          [default: 10]

      --max-bytes <MAX_BYTES>
          [default: 8192]

  -h, --help
          Print help
```

## airkctl related

```text
What belongs with a target or a described change (`related_code`): definition, callers, callees, configuration and documents, each with a role and a reason, then covering tests

Usage: airkctl related [OPTIONS] [TARGET]

Arguments:
  [TARGET]
          A path, a path:line, or a symbol

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --change <CHANGE>
          One or two sentences saying what is to be changed

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --purpose <PURPOSE>
          change (default) or trace: the call path in order

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --deadline-ms <DEADLINE_MS>
          Milliseconds the call may take (default and maximum from the agent settings)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --detail


      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl relationships

```text
Follow indexed relationships of a symbol in --direction, optionally of one --kind, up to --hops levels

Usage: airkctl relationships [OPTIONS] <SYMBOL>

Arguments:
  <SYMBOL>


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --verification <VERIFICATION>
          Dated saved-source checks; default Report, bounded to 8 sources, 16 MiB and 2000 ms. Off skips checking

          [possible values: off, report, require]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --verification-max-sources <VERIFICATION_MAX_SOURCES>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --verification-max-bytes <VERIFICATION_MAX_BYTES>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --collection <COLLECTION>
          [default: default]

      --direction <DIRECTION>
          [default: incoming]

      --kind <KIND>


      --path-prefix <PATH_PREFIX>
          [default: ""]

      --hops <HOPS>
          [default: 1]

      --limit <LIMIT>
          [default: 10]

      --max-bytes <MAX_BYTES>
          [default: 8192]

  -h, --help
          Print help
```

## airkctl resume

```text
Resume work paused with `pause`

Usage: airkctl resume [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl rotate

```text
Replace the browser HTTP access token and invalidate browser cookies

Usage: airkctl rotate [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl scope

```text
Workspace default scopes agents read when a call names no index or index set (U110)

Usage: airkctl scope [OPTIONS] <COMMAND>

Commands:
  select    Apply an exact catalog selection for this invocation, optionally running one scoped read
  default   Set the default scope of each --workspace folder; with no --index and no --set, clear it
  defaults  Print every stored workspace default: {"schema":1,"entries":[...]}

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl scope default

```text
Set the default scope of each --workspace folder; with no --index and no --set, clear it.

An agent read that names no index or index set and passes a workspace path (or whose client offers MCP roots) reads the default of the most specific folder containing it. Prints {"schema":1,"entries":[...]} with every stored default.

Usage: airkctl scope default [OPTIONS] --workspace <WORKSPACES>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --workspace <WORKSPACES>
          An absolute workspace folder (repeatable)

      --index <INDEXES>
          An index (`idx_...`, exact name or unique case-insensitive name) (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          An index set (`prj_...`, exact name or unique case-insensitive name) (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl scope defaults

```text
Print every stored workspace default: {"schema":1,"entries":[...]}

Usage: airkctl scope defaults [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl scope select

```text
Apply an exact catalog selection for this invocation, optionally running one scoped read

Usage: airkctl scope select [OPTIONS] --namespace <NAMESPACE> --revision <REVISION> --index <INDEXES> --set <SETS>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --namespace <NAMESPACE>
          Catalog namespace shown by the index library

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --revision <REVISION>
          Exact catalog revision the indexes and sets were selected from

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --index <INDEXES>
          Selected index ID (repeatable, in the order selected)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --set <SETS>
          Selected index set ID (repeatable, in the order selected)

      --collection <COLLECTION>
          [default: default]

      --tool <TOOL>
          Optionally run a native read under the exact selection

      --args <ARGS>
          Complete native tool argument object

      --args-file <ARGS_FILE>
          Read the complete native tool argument object from a JSON file

  -h, --help
          Print help
```

## airkctl search

```text
Search indexed evidence; results carry file, line and revision citations.

Without --mode the saved search policy applies. Eligible policies can return lexical matches during helper outages; execution reports the served mode and semantic incompleteness. Explicit vector/hybrid and saved RequireComplete refuse helper outages. Hybrid can still serve lexical evidence during a pending index upgrade, with that separate limitation disclosed. --mode lexical uses normalized AND terms: punctuation and quotation marks separate terms; quotes do not enable phrase matching. Lexical order is stable index identity, not relevance.

Usage: airkctl search [OPTIONS] <QUERY>

Arguments:
  <QUERY>


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --verification <VERIFICATION>
          Dated saved-source checks; default Report, bounded to 8 sources, 16 MiB and 2000 ms. Off skips checking

          [possible values: off, report, require]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --verification-max-sources <VERIFICATION_MAX_SOURCES>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --verification-max-bytes <VERIFICATION_MAX_BYTES>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --collection <COLLECTION>
          [default: default]

      --language <LANGUAGE>
          Exact indexed extraction-language label; not a filename-extension filter

      --evidence-kind <EVIDENCE_KIND>
          Indexed evidence classification; unknown includes unclassified extraction

          [possible values: code, document, configuration, unknown]

      --exclude-path-prefix <EXCLUDE_PATH_PREFIX>
          Exclude one literal collection-relative prefix from this query only

      --mode <MODE>
          [possible values: lexical, vector, hybrid]

      --semantic
          Use the configured local embedding model and disk-backed vector graph

      --path-prefix <PATH_PREFIX>


      --limit <LIMIT>
          Maximum number of results. Omit to let Search choose the count

      --max-bytes <MAX_BYTES>
          [default: 8192]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl service

```text
The AIRK service: start, stop, status, logs, requests and management

Usage: airkctl service [OPTIONS] <COMMAND>

Commands:
  setup                  Register this extracted portable runtime without login startup or automatic start
  setup-receipt          Validate the native setup receipt for the current verified installation, without starting it
  start                  Start the installed service (the install record's verified airk) and wait until it is healthy
  stop                   Stop the service and wait until its process exits; a saved Stop keeps automatic starts off
  restart                Stop the service, wait until its process exits, then start the installed service again
  uninstall              Remove this AIRK Service installation through its signed setup step: stop the service, remove login startup, the certificate trust an older HTTPS build added, and the install pointer and record
  logs                   Read the service's diagnostic logs (recent from the running service; all, raw or stopped-service reads from the local files)
  abandon-lifecycle      Mark a stuck stop or restart record abandoned (U80); a finished record is printed unchanged
  status                 Report the installation and whether the service is running, with its saved Stop and any unfinished stop or restart
  record-error           Record a bounded client error (JSON on stdin) without needing the service to run
  register               Register --root/--data-dir/--collection with the service at --runtime-dir. The data directory must exist
  prepare-registration   Print the canonical registration for --root/--data-dir/--collection, including its binding. Read-only
  prepare-configuration  Prepare a guarded configuration request for a project; submit it with `requests retry`
  prepare-storage        Create the reserved index storage for an already reserved project (owner-only on Unix)
  requests               Saved client requests: list, prepare, retry or forget by nonce
  rpc                    Send one raw management request (ControlMethod JSON) and print the service's answer
  inventory              The service's locations (program, data, state, cache, logs) with sizes (U100)
  purge-plan             The exact files a purge of the cache or the closed logs would delete now, and its plan digest
  purge                  Delete exactly the plan --plan-digest names; --confirm must be the location's path as `inventory` lists it
  login                  Login startup on Windows: status, install or uninstall (U101)
  health                 Check that the service for --runtime-dir is running and healthy; exits non-zero otherwise
  shutdown               Ask the service for --runtime-dir to drain its workers and exit

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service abandon-lifecycle

```text
Mark a stuck stop or restart record abandoned (U80); a finished record is printed unchanged

Usage: airkctl service abandon-lifecycle [OPTIONS] --request-id <REQUEST_ID>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --request-id <REQUEST_ID>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service health

```text
Check that the service for --runtime-dir is running and healthy; exits non-zero otherwise

Usage: airkctl service health [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service inventory

```text
The service's locations (program, data, state, cache, logs) with sizes (U100)

Usage: airkctl service inventory [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service login

```text
Login startup on Windows: status, install or uninstall (U101)

Usage: airkctl service login [OPTIONS] <ACTION>

Arguments:
  <ACTION>
          [possible values: status, install, uninstall]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service logs

```text
Read the service's diagnostic logs (recent from the running service; all, raw or stopped-service reads from the local files)

Usage: airkctl service logs [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --limit <LIMIT>
          [default: 32]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --project-binding <PROJECT_BINDING>
          Read only this registered service project from the live service

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --all
          Export retained logs locally (200 MB high-water, FIFO purge to 100 MB)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --raw
          Open the separate local raw job-error ring (may contain paths/error values)

      --collection <COLLECTION>
          [default: default]

      --output-file <OUTPUT_FILE>
          Capture raw retained diagnostics into a new local file without buffering stdout (U79)

      --format <FORMAT>
          [default: json]
          [possible values: json, text]

  -h, --help
          Print help
```

## airkctl service prepare-configuration

```text
Prepare a guarded configuration request for a project; submit it with `requests retry`

Usage: airkctl service prepare-configuration [OPTIONS] --runtime-dir <RUNTIME_DIR> --project <PROJECT>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>


      --project <PROJECT>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service prepare-registration

```text
Print the canonical registration for --root/--data-dir/--collection, including its binding. Read-only

Usage: airkctl service prepare-registration [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service prepare-storage

```text
Create the reserved index storage for an already reserved project (owner-only on Unix)

Usage: airkctl service prepare-storage [OPTIONS] --runtime-dir <RUNTIME_DIR> --project <PROJECT>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>


      --project <PROJECT>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service purge

```text
Delete exactly the plan --plan-digest names; --confirm must be the location's path as `inventory` lists it

Usage: airkctl service purge [OPTIONS] --kind <KIND> --plan-digest <PLAN_DIGEST>

Options:
      --kind <KIND>
          [possible values: cache, logs]

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --plan-digest <PLAN_DIGEST>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --confirm <CONFIRM>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --runtime-dir <RUNTIME_DIR>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service purge-plan

```text
The exact files a purge of the cache or the closed logs would delete now, and its plan digest

Usage: airkctl service purge-plan [OPTIONS] --kind <KIND>

Options:
      --kind <KIND>
          [possible values: cache, logs]

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service record-error

```text
Record a bounded client error (JSON on stdin) without needing the service to run

Usage: airkctl service record-error [OPTIONS] --operation <OPERATION>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --operation <OPERATION>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service register

```text
Register --root/--data-dir/--collection with the service at --runtime-dir. The data directory must exist

Usage: airkctl service register [OPTIONS] --runtime-dir <RUNTIME_DIR>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service requests

```text
Saved client requests: list, prepare, retry or forget by nonce

Usage: airkctl service requests [OPTIONS] <COMMAND>

Commands:
  prepare-configuration  Save a configuration request for a project from a draft --file, without submitting it
  prepare                Save a job request (--kind index, inspect, reconcile, vectors, model_setup, verify, recover or maintain)
  list                   List saved client requests and their outcomes
  retry                  Submit, or resubmit after an unknown outcome, a saved request by its nonce
  forget                 Discard a saved request record by its nonce

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service requests forget

```text
Discard a saved request record by its nonce

Usage: airkctl service requests forget [OPTIONS] <NONCE>

Arguments:
  <NONCE>


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service requests list

```text
List saved client requests and their outcomes

Usage: airkctl service requests list [OPTIONS]

Options:
      --full
          Return the complete native journal observation, including capacity

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service requests prepare

```text
Save a job request (--kind index, inspect, reconcile, vectors, model_setup, verify, recover or maintain)

Usage: airkctl service requests prepare [OPTIONS] --project <PROJECT>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --project <PROJECT>


      --kind <KIND>
          [default: index]
          [possible values: index, inspect, reconcile, vectors, model_setup, verify, recover, maintain]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service requests prepare-configuration

```text
Save a configuration request for a project from a draft --file, without submitting it

Usage: airkctl service requests prepare-configuration [OPTIONS] --project <PROJECT> --file <FILE>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --project <PROJECT>


      --file <FILE>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service requests retry

```text
Submit, or resubmit after an unknown outcome, a saved request by its nonce

Usage: airkctl service requests retry [OPTIONS] <NONCE>

Arguments:
  <NONCE>


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service restart

```text
Stop the service, wait until its process exits, then start the installed service again

Usage: airkctl service restart [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service rpc

```text
Send one raw management request (ControlMethod JSON) and print the service's answer.

The metadata relay's filter applies: evidence credentials and private setup methods are never relayed. Transport success and the service's own status are reported separately.

Usage: airkctl service rpc [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --request-file <REQUEST_FILE>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --stdin
          Read bounded management JSON from stdin instead of a request file

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl service setup

```text
Register this extracted portable runtime without login startup or automatic start

Usage: airkctl service setup [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --portable


      --program <PROGRAM>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --resume <RESUME>
          Reconcile the exact retained original portable operation; never creates a new request

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --skip-path-alias-check
          Skip only CLI alias probing and record the opt-out in the setup receipt

      --data <DATA>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

      --state <STATE>


      --cache <CACHE>


      --logs <LOGS>


  -h, --help
          Print help
```

## airkctl service setup-receipt

```text
Validate the native setup receipt for the current verified installation, without starting it

Usage: airkctl service setup-receipt [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service shutdown

```text
Ask the service for --runtime-dir to drain its workers and exit

Usage: airkctl service shutdown [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service start

```text
Start the installed service (the install record's verified airk) and wait until it is healthy

Usage: airkctl service start [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service status

```text
Report the installation and whether the service is running, with its saved Stop and any unfinished stop or restart

Usage: airkctl service status [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service stop

```text
Stop the service and wait until its process exits; a saved Stop keeps automatic starts off

Usage: airkctl service stop [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl service uninstall

```text
Remove this AIRK Service installation through its signed setup step: stop the service, remove login startup, the certificate trust an older HTTPS build added, and the install pointer and record.

Index data, service state, cache and logs are kept unless --purge-indexes. airkctl hands the work to setup and exits; `airkctl service status` and the printed receipt report the outcome. On Windows, Settings > Apps > AIRK Service also removes the program files.

Usage: airkctl service uninstall [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --yes
          Confirm the uninstall without an interactive prompt

      --purge-indexes
          Also delete index data, service state, cache and logs

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl session

```text
Serve one editor window's framed session (protocol 2) on stdin/stdout

Usage: airkctl session [OPTIONS]

Options:
      --label <LABEL>
          The window label shown to agents (at most 128 bytes)

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --owner-watch
          Exit when the parent process (the editor's extension host) exits

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl settings

```text
Read one project setting view; read-only

Usage: airkctl settings [OPTIONS] <VIEW>

Arguments:
  <VIEW>
          [possible values: extraction_policy, vector_selection, vector_status, roots, scan_limits, quota_policy, quota_status]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --validate-file <VALIDATE_FILE>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl setup-model

```text
Queue the explicit model setup job for the project

Usage: airkctl setup-model [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl status

```text
Print the project's publication, freshness, coverage and job status

Usage: airkctl status [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl symbol

```text
Find definitions by exact name by default; use --name-match for suffix/contains variants

Usage: airkctl symbol [OPTIONS] <NAME>

Arguments:
  <NAME>


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --verification <VERIFICATION>
          Dated saved-source checks; default Report, bounded to 8 sources, 16 MiB and 2000 ms. Off skips checking

          [possible values: off, report, require]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --verification-max-sources <VERIFICATION_MAX_SOURCES>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --verification-max-bytes <VERIFICATION_MAX_BYTES>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --collection <COLLECTION>
          [default: default]

      --name-match <NAME_MATCH>
          Default exact lookup; suffix/contains match simple or qualified names case-sensitively

          [possible values: exact, suffix, contains]

      --include-count
          Request qualified match counts; a bounded partial scan can report an unknown total

      --compact [<COMPACT>]
          False includes rich facts and durable IDs; independent of response mode

          [possible values: true, false]

      --cursor <CURSOR>
          Continue the same revision-bound discovery with unchanged filters

      --language <LANGUAGE>


      --path-prefix <PATH_PREFIX>
          [default: ""]

      --limit <LIMIT>
          [default: 10]

      --max-bytes <MAX_BYTES>
          [default: 8192]

  -h, --help
          Print help
```

## airkctl tests

```text
The tests that cover an indexed file, or one symbol it defines, and the command that runs only those (`airk_covering_tests`). Static reading; runs nothing

Usage: airkctl tests [OPTIONS] <PATH>

Arguments:
  <PATH>
          Collection-relative indexed path of the code under test

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --symbol <SYMBOL>
          One name the file defines, to narrow the links to that symbol

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl tools

```text
The unified tools: list, help and call

Usage: airkctl tools [OPTIONS] <COMMAND>

Commands:
  list   List the connection's unified tools; --json includes complete schemas and annotations
  help   Show a tool's description, input schema, defaults and argument template
  call   Invoke an MCP tool and print its unchanged result envelope as JSON
  shell  Open a connection-bound interactive console with help and examples

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl tools call

```text
Invoke an MCP tool and print its unchanged result envelope as JSON.

--index and --set read whole indexes and index sets (id, exact name or unique case-insensitive name) through the open read path an agent uses; --workspace reads the default scope stored for that folder (U110), and with neither the read is refused scope_required, exactly as an agent's MCP call. list_scopes always takes that path and lists indexes, index sets and workspace defaults.

Usage: airkctl tools call [OPTIONS] <TOOL>

Arguments:
  <TOOL>


Options:
      --args <ARGS>
          JSON object; omit for {}. Maximum 64 KiB

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --args-file <ARGS_FILE>
          Read a UTF-8 JSON object from a regular file (maximum 64 KiB)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --index <INDEXES>
          An index to read whole: `idx_…`, exact name or unique case-insensitive name (repeatable, at most 32)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          An index set to read as its member indexes: `prj_…`, exact name or unique case-insensitive name (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          An absolute workspace folder: with no --index/--set, its stored default scope applies (U110), as for an agent's MCP call

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl tools help

```text
Show a tool's description, input schema, defaults and argument template

Usage: airkctl tools help [OPTIONS] <TOOL>

Arguments:
  <TOOL>


Options:
      --json


      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl tools list

```text
List the connection's unified tools; --json includes complete schemas and annotations.

Agents on the HTTPS endpoint see read tools that take index_ids, index_set_ids or workspace, plus list_scopes (U110).

Usage: airkctl tools list [OPTIONS]

Options:
      --json


      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl tools shell

```text
Open a connection-bound interactive console with help and examples

Usage: airkctl tools shell [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl usage

```text
Local usage reporting for the selected project: report, policy, configure (mode), clear, feedback, import, calibrate

Usage: airkctl usage [OPTIONS] <COMMAND>

Commands:
  report     Summarize recorded usage for the last --days (json, csv or markdown; optional price scenario file)
  policy     Show the project's usage recording mode and retention
  clear      Delete recorded usage for the project
  configure  Set the recording mode: disabled, aggregates_only or diagnostic_events
  feedback   Record whether one returned request was useful, partly useful or not useful
  import     Import a usage export; --preview shows what would change and --if-sha256 pins the file
  calibrate  Calibrate token estimates against a tokenizer and baseline/returned samples (advanced)

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl usage calibrate

```text
Calibrate token estimates against a tokenizer and baseline/returned samples (advanced)

Usage: airkctl usage calibrate [OPTIONS] --tokenizer <TOKENIZER> --baseline <BASELINE> --returned <RETURNED> --generation <GENERATION> --content-kind <CONTENT_KIND>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --tokenizer <TOKENIZER>


      --baseline <BASELINE>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --returned <RETURNED>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --generation <GENERATION>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --content-kind <CONTENT_KIND>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

      --record


  -h, --help
          Print help
```

## airkctl usage clear

```text
Delete recorded usage for the project

Usage: airkctl usage clear [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl usage configure

```text
Set the recording mode: disabled, aggregates_only or diagnostic_events

Usage: airkctl usage configure [OPTIONS] --mode <MODE>

Options:
      --mode <MODE>
          [possible values: disabled, aggregates_only, diagnostic_events]

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl usage feedback

```text
Record whether one returned request was useful, partly useful or not useful

Usage: airkctl usage feedback [OPTIONS] --usefulness <USEFULNESS> <REQUEST_ID>

Arguments:
  <REQUEST_ID>


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --usefulness <USEFULNESS>
          [possible values: useful, partly_useful, not_useful, partly-useful, not-useful]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl usage import

```text
Import a usage export; --preview shows what would change and --if-sha256 pins the file

Usage: airkctl usage import [OPTIONS] <FILE>

Arguments:
  <FILE>


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --preview


      --if-sha256 <IF_SHA256>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl usage policy

```text
Show the project's usage recording mode and retention

Usage: airkctl usage policy [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl usage report

```text
Summarize recorded usage for the last --days (json, csv or markdown; optional price scenario file)

Usage: airkctl usage report [OPTIONS]

Options:
      --days <DAYS>
          [default: 7]

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --format <FORMAT>
          [default: json]
          [possible values: json, csv, markdown]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --price-scenario <PRICE_SCENARIO>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl version

```text
Print the version document: airkctl, its contracts and the installation

Usage: airkctl version [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl watch

```text
Turn native source watching on or off for the project (on keeps the index current after edits), or print its watch status

Usage: airkctl watch [OPTIONS] <MODE>

Arguments:
  <MODE>
          [possible values: on, off, status]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench

```text
Open the interactive Workbench or run a scoped Workbench operation.

With no subcommand, opens the console. Use --web for the browser. Console JSON events use stdout and the interactive screen uses stderr.

Usage: airkctl workbench [OPTIONS] [COMMAND]

Commands:
  open       Open the Workbench browser, or serve an authenticated editor owner channel
  project    Describe a Workbench project and its index and source readiness
  clients    List adapter destinations, sign-in status and available edit modes
  agent      Control children under the live coordinating agent
  search     Search indexed passages with the native selection read
  find       Find definitions, uses or text with the combined code read
  related    Follow related code and evidence through the native read
  citation   Open an exact indexed citation or inspect its dated saved-source witness
  index      Read and control indexing for the selected scope or project
  trail      Read a scoped Workbench activity trail
  read-work  Reopen a saved Workbench record
  result     Export an exact subset of retained UI results
  decision   Reopen a saved decision
  brief      Reopen a saved brief
  note       Reopen a saved review note
  evidence   Reopen saved evidence at its retained source location
  record     Show a saved record or trace its retained references
  help       Read AIRK Help without starting an agent
  service    Observe service and installation status
  settings   Inspect or change global Workbench settings
  scoring    Observe scoring and manage its local model over the owner channel
  records    Save, reopen or transfer local records
  preview    Prepare a local 1B preview without sending or acquiring owner authority
  send       Send a reviewed preview using a verified live terminal owner

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --console
          Explicitly open the interactive terminal console

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --web
          Open the browser Workbench using the existing project route

      --project <PROJECT>
          Catalog project. The terminal can also choose a project interactively

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --index <INDEX>
          Included catalog index ID (repeatable)

      --adapter <ADAPTER>
          Adapter ID from workbench clients (default: claude)

      --collection <COLLECTION>
          [default: default]

      --edit-mode <EDIT_MODE>
          Requested edit mode (default: automatic)

          [possible values: automatic, ask-before-editing, read-only]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl workbench agent

```text
Control children under the live coordinating agent

Usage: airkctl workbench agent [OPTIONS] <COMMAND>

Commands:
  start
  send
  read
  wait
  stop
  list

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench agent list

```text
Usage: airkctl workbench agent list [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench agent read

```text
Usage: airkctl workbench agent read [OPTIONS] --child-id <CHILD_ID>

Options:
      --child-id <CHILD_ID>


      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --cursor <CURSOR>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench agent send

```text
Usage: airkctl workbench agent send [OPTIONS] --child-id <CHILD_ID> --message-id <MESSAGE_ID> --message-stdin

Options:
      --child-id <CHILD_ID>


      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --message-id <MESSAGE_ID>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --message-stdin


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench agent start

```text
Usage: airkctl workbench agent start [OPTIONS] --adapter <ADAPTER> --child-request-id <CHILD_REQUEST_ID> --prompt-stdin

Options:
      --adapter <ADAPTER>


      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --child-request-id <CHILD_REQUEST_ID>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --prompt-stdin


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench agent stop

```text
Usage: airkctl workbench agent stop [OPTIONS] --child-id <CHILD_ID>

Options:
      --child-id <CHILD_ID>


      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench agent wait

```text
Usage: airkctl workbench agent wait [OPTIONS] --child-id <CHILD_ID> --deadline-ms <DEADLINE_MS>

Options:
      --child-id <CHILD_ID>


      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --deadline-ms <DEADLINE_MS>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --cursor <CURSOR>


      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench brief

```text
Reopen a saved brief

Usage: airkctl workbench brief [OPTIONS] <COMMAND>

Commands:
  open  Reopen this accepted record snapshot

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench brief open

```text
Reopen this accepted record snapshot.

A one-shot command needs --index, --set or --workspace resolving to one index. An I2 session can reuse its admitted window scope.

Usage: airkctl workbench brief open [OPTIONS] <ID>

Arguments:
  <ID>
          ID of the accepted record snapshot

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --limit <LIMIT>
          Native reference page size

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --max-bytes <MAX_BYTES>
          Native response byte budget

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl workbench citation

```text
Open an exact indexed citation or inspect its dated saved-source witness

Usage: airkctl workbench citation [OPTIONS] <COMMAND>

Commands:
  open    Open retained lines at the cited pathname and publication, with saved-source verification
  verify  Read the cited source location and its native saved-source observation

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench citation open

```text
Open retained lines at the cited pathname and publication, with saved-source verification

Usage: airkctl workbench citation open [OPTIONS] --index <INDEX> --revision <REVISION> --known-hash <KNOWN_HASH> --start-line <START_LINE> --end-line <END_LINE> <PATH>

Arguments:
  <PATH>
          Exact collection-relative indexed path from the citation

Options:
      --index <INDEX>
          Originating catalog index ID

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --revision <REVISION>
          Exact cited publication token

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --known-hash <KNOWN_HASH>
          Expected content hash retained in the citation

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --start-line <START_LINE>
          First retained line, one-based

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --end-line <END_LINE>
          Last retained line, inclusive

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench citation verify

```text
Read the cited source location and its native saved-source observation

Usage: airkctl workbench citation verify [OPTIONS] --index <INDEX> --revision <REVISION> --known-hash <KNOWN_HASH> <PATH>

Arguments:
  <PATH>
          Exact collection-relative indexed path from the citation

Options:
      --index <INDEX>
          Originating catalog index ID

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --revision <REVISION>
          Exact cited publication token

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --known-hash <KNOWN_HASH>
          Expected content hash retained in the citation

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --require-match
          Refuse when current saved bytes cannot be verified

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench clients

```text
List adapter destinations, sign-in status and available edit modes

Usage: airkctl workbench clients [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench decision

```text
Reopen a saved decision

Usage: airkctl workbench decision [OPTIONS] <COMMAND>

Commands:
  open  Reopen this accepted record snapshot

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench decision open

```text
Reopen this accepted record snapshot.

A one-shot command needs --index, --set or --workspace resolving to one index. An I2 session can reuse its admitted window scope.

Usage: airkctl workbench decision open [OPTIONS] <ID>

Arguments:
  <ID>
          ID of the accepted record snapshot

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --limit <LIMIT>
          Native reference page size

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --max-bytes <MAX_BYTES>
          Native response byte budget

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl workbench evidence

```text
Reopen saved evidence at its retained source location

Usage: airkctl workbench evidence [OPTIONS] <COMMAND>

Commands:
  open  Reopen this accepted record snapshot

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench evidence open

```text
Reopen this accepted record snapshot.

A one-shot command needs --index, --set or --workspace resolving to one index. An I2 session can reuse its admitted window scope.

Usage: airkctl workbench evidence open [OPTIONS] <ID>

Arguments:
  <ID>
          ID of the accepted record snapshot

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --limit <LIMIT>
          Native reference page size

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --max-bytes <MAX_BYTES>
          Native response byte budget

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl workbench find

```text
Find definitions, uses or text with the combined code read

Usage: airkctl workbench find [OPTIONS] [QUERY]

Arguments:
  [QUERY]
          Query text. Use --args or --args-file to select the native Find controls

Options:
      --args <ARGS>
          Native JSON argument object, up to 64 KiB

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --args-file <ARGS_FILE>
          Read the native JSON argument object from a regular file

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench help

```text
Read AIRK Help without starting an agent

Usage: airkctl workbench help [OPTIONS] [TOPIC]

Arguments:
  [TOPIC]
          Topic name. Use --args or --args-file to ask a question or select a continuation

Options:
      --args <ARGS>
          Native JSON argument object, up to 64 KiB

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --args-file <ARGS_FILE>
          Read the native JSON argument object from a regular file

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench index

```text
Read and control indexing for the selected scope or project

Usage: airkctl workbench index [OPTIONS] <COMMAND>

Commands:
  status  Read the selected index's publication, coverage and progress
  pause   Pause indexing for this project
  resume  Resume indexing for this project
  watch   Read or configure watch for this project

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench index pause

```text
Pause indexing for this project

Usage: airkctl workbench index pause [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench index resume

```text
Resume indexing for this project

Usage: airkctl workbench index resume [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench index status

```text
Read the selected index's publication, coverage and progress

Usage: airkctl workbench index status [OPTIONS]

Options:
      --args <ARGS>
          Native JSON argument object, up to 64 KiB

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --args-file <ARGS_FILE>
          Read the native JSON argument object from a regular file

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench index watch

```text
Read or configure watch for this project

Usage: airkctl workbench index watch [OPTIONS] <MODE>

Arguments:
  <MODE>
          [possible values: status, on, off]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench note

```text
Reopen a saved review note

Usage: airkctl workbench note [OPTIONS] <COMMAND>

Commands:
  open  Reopen this accepted record snapshot

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench note open

```text
Reopen this accepted record snapshot.

A one-shot command needs --index, --set or --workspace resolving to one index. An I2 session can reuse its admitted window scope.

Usage: airkctl workbench note open [OPTIONS] <ID>

Arguments:
  <ID>
          ID of the accepted record snapshot

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --limit <LIMIT>
          Native reference page size

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --max-bytes <MAX_BYTES>
          Native response byte budget

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl workbench open

```text
Open the Workbench browser, or serve an authenticated editor owner channel

Usage: airkctl workbench open [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --project <PROJECT>
          Select the catalog project explicitly when opening the browser

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench preview

```text
Prepare a local 1B preview without sending or acquiring owner authority

Usage: airkctl workbench preview [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --scope-id <SCOPE_ID>
          Canonical scope identity for the local draft. This does not admit the scope

      --destination <DESTINATION>
          Proposed route to show in the draft preview. The host verifies the route before Send

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --prompt-file <PROMPT_FILE>
          Read exact UTF-8 prompt bytes from a file on the direct CLI. Omit to read stdin

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --draft
          Read a complete native TurnDraft JSON from stdin, including evidence and history

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench project

```text
Describe a Workbench project and its index and source readiness

Usage: airkctl workbench project [OPTIONS] <ID>

Arguments:
  <ID>
          Catalog project ID, including its prj_ prefix

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench read-work

```text
Reopen a saved Workbench record.

A one-shot command needs --index, --set or --workspace resolving to one index. An I2 session can reuse its admitted window scope.

Usage: airkctl workbench read-work [OPTIONS]

Options:
      --args <ARGS>
          Native JSON argument object, up to 64 KiB

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --args-file <ARGS_FILE>
          Read the native JSON argument object from a regular file

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl workbench record

```text
Show a saved record or trace its retained references

Usage: airkctl workbench record [OPTIONS] <COMMAND>

Commands:
  list   List one page of saved records for a catalog Project
  show   Show one saved record and its citations
  trace  Trace one page of direct references, including retained locators

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench record list

```text
List one page of saved records for a catalog Project.

A one-shot command needs --index, --set or --workspace resolving to one index. An I2 session can reuse its admitted window scope.

Usage: airkctl workbench record list [OPTIONS] --project <PROJECT>

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --project <PROJECT>
          Catalog Project to list within the admitted index

      --class <CLASSES>
          Restrict results to these record classes (repeatable)

          [possible values: decision, brief, review-note, selected-evidence, change-report, activity, saved-query, reusable-read-plan]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --retention <RETENTION>
          Restrict results to this saved retention mode

          [possible values: days_90, until_removed]

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --limit <LIMIT>
          Native record page size

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --max-bytes <MAX_BYTES>
          Native response byte budget

      --collection <COLLECTION>
          [default: default]

      --cursor <CURSOR>
          Continue a list page with the same native selection and filters

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl workbench record show

```text
Show one saved record and its citations.

A one-shot command needs --index, --set or --workspace resolving to one index. An I2 session can reuse its admitted window scope.

Usage: airkctl workbench record show [OPTIONS] <CLASS> <ID>

Arguments:
  <CLASS>
          [possible values: decision, brief, review-note, selected-evidence, change-report, activity, saved-query, reusable-read-plan]

  <ID>
          ID of the accepted record snapshot

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --limit <LIMIT>
          Native reference page size

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --max-bytes <MAX_BYTES>
          Native response byte budget

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl workbench record trace

```text
Trace one page of direct references, including retained locators.

A one-shot command needs --index, --set or --workspace resolving to one index. An I2 session can reuse its admitted window scope.

Usage: airkctl workbench record trace [OPTIONS] <CLASS> <ID>

Arguments:
  <CLASS>
          [possible values: decision, brief, review-note, selected-evidence, change-report, activity, saved-query, reusable-read-plan]

  <ID>
          ID of the accepted record snapshot

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --limit <LIMIT>
          Native reference page size

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --max-bytes <MAX_BYTES>
          Native response byte budget

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --collection <COLLECTION>
          [default: default]

      --cursor <CURSOR>
          Continue a reference page from the same native selection

  -h, --help
          Print help (see a summary with '-h')
```

## airkctl workbench records

```text
Save, reopen or transfer local records

Usage: airkctl workbench records [OPTIONS] <COMMAND>

Commands:
  settings  Inspect or change record capture, retention and loopback disclosure
  owner     Run an explicit record operation from a JSON request on stdin

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench records owner

```text
Run an explicit record operation from a JSON request on stdin

Usage: airkctl workbench records owner [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench records settings

```text
Inspect or change record capture, retention and loopback disclosure

Usage: airkctl workbench records settings [OPTIONS] [COMMAND]

Commands:
  show        Show the global settings document with the record policies and revision
  set         Set capture or retention for new records of one class on the owner channel
  disclosure  Read or change saved-work disclosure on the owner channel

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench records settings disclosure

```text
Read or change saved-work disclosure on the owner channel

Usage: airkctl workbench records settings disclosure [OPTIONS]

Options:
      --full-text <FULL_TEXT>
          Local programs running as you can read saved records when full text is enabled

          [possible values: true, false]

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench records settings set

```text
Set capture or retention for new records of one class on the owner channel

Usage: airkctl workbench records settings set [OPTIONS] --expected-revision <EXPECTED_REVISION> <CLASS>

Arguments:
  <CLASS>
          [possible values: activity, conversation, brief, decision, selected-evidence, change-report, review-note, saved-query, reusable-read-plan]

Options:
      --expected-revision <EXPECTED_REVISION>
          Revision returned by records settings show

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --capture <CAPTURE>
          Activity and conversation capture level

          [possible values: outline, full_text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --retention <RETENTION>
          Retention for this record class

          [possible values: days_90, until_removed]

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench records settings show

```text
Show the global settings document with the record policies and revision

Usage: airkctl workbench records settings show [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench related

```text
Follow related code and evidence through the native read

Usage: airkctl workbench related [OPTIONS]

Options:
      --args <ARGS>
          Native JSON argument object, up to 64 KiB

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --args-file <ARGS_FILE>
          Read the native JSON argument object from a regular file

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench result

```text
Export an exact subset of retained UI results

Usage: airkctl workbench result [OPTIONS] <COMMAND>

Commands:
  export  Read one complete retained UI export from stdin and emit selected results

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench result export

```text
Read one complete retained UI export from stdin and emit selected results

Usage: airkctl workbench result export [OPTIONS] <COMMAND>

Commands:
  retained    Render complete or selected Workbench evidence or records from a retained capture on stdin
  catalog     Filter the browser's accepted index or index-set pages by ID or name
  management  Select observations from a complete VS Code Management export

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench result export catalog

```text
Filter the browser's accepted index or index-set pages by ID or name

Usage: airkctl workbench result export catalog [OPTIONS] --filter <FILTER>

Options:
      --filter <FILTER>
          The browser's substring filter. Matching ignores case and surrounding whitespace

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --format <FORMAT>
          Output format for the selected rows

          [default: json]
          [possible values: json, markdown]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench result export management

```text
Select observations from a complete VS Code Management export

Usage: airkctl workbench result export management [OPTIONS] --select <SELECT>

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --select <SELECT>
          Observation ID to keep. Repeat for multiple observations

      --format <FORMAT>
          Output format for the selected observations

          [default: json]
          [possible values: json, markdown]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench result export retained

```text
Render complete or selected Workbench evidence or records from a retained capture on stdin

Usage: airkctl workbench result export retained [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench scoring

```text
Observe scoring and manage its local model over the owner channel

Usage: airkctl workbench scoring [OPTIONS] <COMMAND>

Commands:
  on         Review the exact profile and confirm or cancel the download
  off        Turn scoring off and review optional cache removal
  status     Show enabled settings, local availability and ordinary retrieval
  provision  Request an explicit model download for the offered profile
  import     Import an exact offer from a local directory
  cancel     Cancel acquisition for the offered profile
  recover    Recover an interrupted acquisition
  remove     Remove the offered profile's local cached assets

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench scoring cancel

```text
Cancel acquisition for the offered profile

Usage: airkctl workbench scoring cancel [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile-sha256 <PROFILE_SHA256>

Options:
      --expected-revision <EXPECTED_REVISION>
          Configuration revision returned by scoring status

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --profile-sha256 <PROFILE_SHA256>
          Profile digest offered by the service on this machine

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench scoring import

```text
Import an exact offer from a local directory

Usage: airkctl workbench scoring import [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile-sha256 <PROFILE_SHA256> <DIRECTORY>

Arguments:
  <DIRECTORY>
          Directory containing the profile files

Options:
      --expected-revision <EXPECTED_REVISION>
          Configuration revision returned by scoring status

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --profile-sha256 <PROFILE_SHA256>
          Profile digest offered by the service on this machine

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench scoring off

```text
Turn scoring off and review optional cache removal

Usage: airkctl workbench scoring off [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --screen-context


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench scoring on

```text
Review the exact profile and confirm or cancel the download

Usage: airkctl workbench scoring on [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --screen-context


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench scoring provision

```text
Request an explicit model download for the offered profile

Usage: airkctl workbench scoring provision [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile-sha256 <PROFILE_SHA256>

Options:
      --expected-revision <EXPECTED_REVISION>
          Configuration revision returned by scoring status

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --profile-sha256 <PROFILE_SHA256>
          Profile digest offered by the service on this machine

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench scoring recover

```text
Recover an interrupted acquisition

Usage: airkctl workbench scoring recover [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile-sha256 <PROFILE_SHA256>

Options:
      --expected-revision <EXPECTED_REVISION>
          Configuration revision returned by scoring status

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --profile-sha256 <PROFILE_SHA256>
          Profile digest offered by the service on this machine

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench scoring remove

```text
Remove the offered profile's local cached assets

Usage: airkctl workbench scoring remove [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile-sha256 <PROFILE_SHA256>

Options:
      --expected-revision <EXPECTED_REVISION>
          Configuration revision returned by scoring status

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --profile-sha256 <PROFILE_SHA256>
          Profile digest offered by the service on this machine

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench scoring status

```text
Show enabled settings, local availability and ordinary retrieval

Usage: airkctl workbench scoring status [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench search

```text
Search indexed passages with the native selection read

Usage: airkctl workbench search [OPTIONS] [QUERY]

Arguments:
  [QUERY]
          Query text. Use --args or --args-file to pass the full native argument object

Options:
      --args <ARGS>
          Native JSON argument object, up to 64 KiB

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --args-file <ARGS_FILE>
          Read the native JSON argument object from a regular file

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench send

```text
Send a reviewed preview using a verified live terminal owner

Usage: airkctl workbench send [OPTIONS] --preview-file <PREVIEW_FILE>

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --preview-file <PREVIEW_FILE>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench service

```text
Observe service and installation status

Usage: airkctl workbench service [OPTIONS] <COMMAND>

Commands:
  status  Observe service and installation status without starting the service

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench service status

```text
Observe service and installation status without starting the service

Usage: airkctl workbench service status [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench settings

```text
Inspect or change global Workbench settings

Usage: airkctl workbench settings [OPTIONS] <COMMAND>

Commands:
  scoring      Review and change local reranking or screen-context scoring
  show         Show the global settings document and its revision
  child-limit  Set the limit for child starts per turn on the owner channel
  tool         Enable or disable an on-demand tool that replaces hook output

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench settings child-limit

```text
Set the limit for child starts per turn on the owner channel

Usage: airkctl workbench settings child-limit [OPTIONS] --expected-revision <EXPECTED_REVISION> <LIMIT>

Arguments:
  <LIMIT>
          Maximum logical child starts per turn with Allow sub-agents enabled

Options:
      --expected-revision <EXPECTED_REVISION>
          Revision returned by settings show

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --accept-caution-for <ACCEPT_CAUTION_FOR>
          Confirm the exact limit above four after reviewing the model use and cost caution

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench settings scoring

```text
Review and change local reranking or screen-context scoring

Usage: airkctl workbench settings scoring [OPTIONS] <COMMAND>

Commands:
  on         Review the exact profile and confirm or cancel the download
  off        Turn scoring off and review optional cache removal
  status     Show enabled settings, local availability and ordinary retrieval
  provision  Request an explicit model download for the offered profile
  import     Import an exact offer from a local directory
  cancel     Cancel acquisition for the offered profile
  recover    Recover an interrupted acquisition
  remove     Remove the offered profile's local cached assets

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench settings scoring cancel

```text
Cancel acquisition for the offered profile

Usage: airkctl workbench settings scoring cancel [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile-sha256 <PROFILE_SHA256>

Options:
      --expected-revision <EXPECTED_REVISION>
          Configuration revision returned by scoring status

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --profile-sha256 <PROFILE_SHA256>
          Profile digest offered by the service on this machine

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench settings scoring import

```text
Import an exact offer from a local directory

Usage: airkctl workbench settings scoring import [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile-sha256 <PROFILE_SHA256> <DIRECTORY>

Arguments:
  <DIRECTORY>
          Directory containing the profile files

Options:
      --expected-revision <EXPECTED_REVISION>
          Configuration revision returned by scoring status

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --profile-sha256 <PROFILE_SHA256>
          Profile digest offered by the service on this machine

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench settings scoring off

```text
Turn scoring off and review optional cache removal

Usage: airkctl workbench settings scoring off [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --screen-context


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench settings scoring on

```text
Review the exact profile and confirm or cancel the download

Usage: airkctl workbench settings scoring on [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --screen-context


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench settings scoring provision

```text
Request an explicit model download for the offered profile

Usage: airkctl workbench settings scoring provision [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile-sha256 <PROFILE_SHA256>

Options:
      --expected-revision <EXPECTED_REVISION>
          Configuration revision returned by scoring status

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --profile-sha256 <PROFILE_SHA256>
          Profile digest offered by the service on this machine

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench settings scoring recover

```text
Recover an interrupted acquisition

Usage: airkctl workbench settings scoring recover [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile-sha256 <PROFILE_SHA256>

Options:
      --expected-revision <EXPECTED_REVISION>
          Configuration revision returned by scoring status

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --profile-sha256 <PROFILE_SHA256>
          Profile digest offered by the service on this machine

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench settings scoring remove

```text
Remove the offered profile's local cached assets

Usage: airkctl workbench settings scoring remove [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile-sha256 <PROFILE_SHA256>

Options:
      --expected-revision <EXPECTED_REVISION>
          Configuration revision returned by scoring status

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --profile-sha256 <PROFILE_SHA256>
          Profile digest offered by the service on this machine

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench settings scoring status

```text
Show enabled settings, local availability and ordinary retrieval

Usage: airkctl workbench settings scoring status [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench settings show

```text
Show the global settings document and its revision

Usage: airkctl workbench settings show [OPTIONS]

Options:
      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench settings tool

```text
Enable or disable an on-demand tool that replaces hook output

Usage: airkctl workbench settings tool [OPTIONS] --expected-revision <EXPECTED_REVISION> <TOOL> <STATE>

Arguments:
  <TOOL>
          [possible values: session-map, covering-tests, related]

  <STATE>
          [possible values: on, off]

Options:
      --expected-revision <EXPECTED_REVISION>
          Revision returned by settings show

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airkctl workbench trail

```text
Read a scoped Workbench activity trail

Usage: airkctl workbench trail [OPTIONS]

Options:
      --args <ARGS>
          Native JSON argument object, up to 64 KiB

      --json
          Emit complete JSON results and typed JSON errors

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --args-file <ARGS_FILE>
          Read the native JSON argument object from a regular file

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```
