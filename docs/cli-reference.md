# AIRK CLI reference

<!-- Generated from the client parser by `cargo test -p airkctl --lib cli_reference`; do not edit. Set AIRK_WRITE_CLI_REFERENCE=1 to regenerate. -->

Every public `airk` command and subcommand, exactly as `airk <command> --help` prints it. For concepts and workflows, see [Running AIRK headless](headless-cli.md) and [the CLI guide](cli.md).

## Contents

- [`airk`](#airk)
- [`airk admin`](#airk-admin)
- [`airk admin url`](#airk-admin-url)
- [`airk agents`](#airk-agents)
- [`airk agents connect`](#airk-agents-connect)
- [`airk agents endpoint`](#airk-agents-endpoint)
- [`airk agents hooks`](#airk-agents-hooks)
- [`airk agents list`](#airk-agents-list)
- [`airk agents manual`](#airk-agents-manual)
- [`airk agents remove`](#airk-agents-remove)
- [`airk agents repair`](#airk-agents-repair)
- [`airk agents sessions`](#airk-agents-sessions)
- [`airk agents silence`](#airk-agents-silence)
- [`airk agents skills`](#airk-agents-skills)
- [`airk arbiter`](#airk-arbiter)
- [`airk arbiter cancel`](#airk-arbiter-cancel)
- [`airk arbiter configure`](#airk-arbiter-configure)
- [`airk arbiter import`](#airk-arbiter-import)
- [`airk arbiter initialize`](#airk-arbiter-initialize)
- [`airk arbiter migrate`](#airk-arbiter-migrate)
- [`airk arbiter provision`](#airk-arbiter-provision)
- [`airk arbiter recover`](#airk-arbiter-recover)
- [`airk arbiter remove`](#airk-arbiter-remove)
- [`airk arbiter status`](#airk-arbiter-status)
- [`airk arbiter status-legacy`](#airk-arbiter-status-legacy)
- [`airk case`](#airk-case)
- [`airk case run`](#airk-case-run)
- [`airk case show`](#airk-case-show)
- [`airk citation`](#airk-citation)
- [`airk citation open`](#airk-citation-open)
- [`airk citation verify`](#airk-citation-verify)
- [`airk code-facts`](#airk-code-facts)
- [`airk configure`](#airk-configure)
- [`airk context`](#airk-context)
- [`airk explorer`](#airk-explorer)
- [`airk explorer draft-plan`](#airk-explorer-draft-plan)
- [`airk explorer draft-search`](#airk-explorer-draft-search)
- [`airk explorer draft-strategy`](#airk-explorer-draft-strategy)
- [`airk explorer get-handoff`](#airk-explorer-get-handoff)
- [`airk explorer get-template`](#airk-explorer-get-template)
- [`airk explorer list-templates`](#airk-explorer-list-templates)
- [`airk explorer proposal-status`](#airk-explorer-proposal-status)
- [`airk explorer suggest-view`](#airk-explorer-suggest-view)
- [`airk explorer validate-draft`](#airk-explorer-validate-draft)
- [`airk facts`](#airk-facts)
- [`airk feedback`](#airk-feedback)
- [`airk files`](#airk-files)
- [`airk find`](#airk-find)
- [`airk folders`](#airk-folders)
- [`airk help`](#airk-help)
- [`airk hook`](#airk-hook)
- [`airk imports`](#airk-imports)
- [`airk index`](#airk-index)
- [`airk index pause`](#airk-index-pause)
- [`airk index resume`](#airk-index-resume)
- [`airk index status`](#airk-index-status)
- [`airk index watch`](#airk-index-watch)
- [`airk info`](#airk-info)
- [`airk init`](#airk-init)
- [`airk inspect`](#airk-inspect)
- [`airk jobs`](#airk-jobs)
- [`airk jobs cancel`](#airk-jobs-cancel)
- [`airk jobs get`](#airk-jobs-get)
- [`airk jobs retry`](#airk-jobs-retry)
- [`airk library`](#airk-library)
- [`airk library change`](#airk-library-change)
- [`airk library describe`](#airk-library-describe)
- [`airk library list`](#airk-library-list)
- [`airk library rename`](#airk-library-rename)
- [`airk library retire`](#airk-library-retire)
- [`airk library set-create`](#airk-library-set-create)
- [`airk library set-delete`](#airk-library-set-delete)
- [`airk library set-rename`](#airk-library-set-rename)
- [`airk library setup`](#airk-library-setup)
- [`airk library setup-apply`](#airk-library-setup-apply)
- [`airk library show`](#airk-library-show)
- [`airk map`](#airk-map)
- [`airk model-catalog`](#airk-model-catalog)
- [`airk open`](#airk-open)
- [`airk outline`](#airk-outline)
- [`airk parse`](#airk-parse)
- [`airk progress`](#airk-progress)
- [`airk project`](#airk-project)
- [`airk projects`](#airk-projects)
- [`airk read`](#airk-read)
- [`airk read-document`](#airk-read-document)
- [`airk records`](#airk-records)
- [`airk records list`](#airk-records-list)
- [`airk records read`](#airk-records-read)
- [`airk records settings`](#airk-records-settings)
- [`airk records settings disclosure`](#airk-records-settings-disclosure)
- [`airk records settings set`](#airk-records-settings-set)
- [`airk records show`](#airk-records-show)
- [`airk records trace`](#airk-records-trace)
- [`airk refs`](#airk-refs)
- [`airk related`](#airk-related)
- [`airk relationships`](#airk-relationships)
- [`airk result`](#airk-result)
- [`airk result export`](#airk-result-export)
- [`airk result export catalog`](#airk-result-export-catalog)
- [`airk result export management`](#airk-result-export-management)
- [`airk result export retained`](#airk-result-export-retained)
- [`airk rotate`](#airk-rotate)
- [`airk scope`](#airk-scope)
- [`airk scope default`](#airk-scope-default)
- [`airk scope defaults`](#airk-scope-defaults)
- [`airk scope select`](#airk-scope-select)
- [`airk scoring`](#airk-scoring)
- [`airk scoring cancel`](#airk-scoring-cancel)
- [`airk scoring import`](#airk-scoring-import)
- [`airk scoring off`](#airk-scoring-off)
- [`airk scoring on`](#airk-scoring-on)
- [`airk scoring provision`](#airk-scoring-provision)
- [`airk scoring recover`](#airk-scoring-recover)
- [`airk scoring remove`](#airk-scoring-remove)
- [`airk scoring status`](#airk-scoring-status)
- [`airk search`](#airk-search)
- [`airk service`](#airk-service)
- [`airk service abandon-lifecycle`](#airk-service-abandon-lifecycle)
- [`airk service health`](#airk-service-health)
- [`airk service inventory`](#airk-service-inventory)
- [`airk service login`](#airk-service-login)
- [`airk service logs`](#airk-service-logs)
- [`airk service prepare-configuration`](#airk-service-prepare-configuration)
- [`airk service prepare-registration`](#airk-service-prepare-registration)
- [`airk service prepare-storage`](#airk-service-prepare-storage)
- [`airk service purge`](#airk-service-purge)
- [`airk service purge-plan`](#airk-service-purge-plan)
- [`airk service record-error`](#airk-service-record-error)
- [`airk service register`](#airk-service-register)
- [`airk service requests`](#airk-service-requests)
- [`airk service requests forget`](#airk-service-requests-forget)
- [`airk service requests list`](#airk-service-requests-list)
- [`airk service requests prepare`](#airk-service-requests-prepare)
- [`airk service requests prepare-configuration`](#airk-service-requests-prepare-configuration)
- [`airk service requests retry`](#airk-service-requests-retry)
- [`airk service restart`](#airk-service-restart)
- [`airk service rpc`](#airk-service-rpc)
- [`airk service setup`](#airk-service-setup)
- [`airk service setup-receipt`](#airk-service-setup-receipt)
- [`airk service shutdown`](#airk-service-shutdown)
- [`airk service start`](#airk-service-start)
- [`airk service status`](#airk-service-status)
- [`airk service stop`](#airk-service-stop)
- [`airk service uninstall`](#airk-service-uninstall)
- [`airk session`](#airk-session)
- [`airk settings`](#airk-settings)
- [`airk settings apply`](#airk-settings-apply)
- [`airk settings child-limit`](#airk-settings-child-limit)
- [`airk settings permission`](#airk-settings-permission)
- [`airk settings project`](#airk-settings-project)
- [`airk settings show`](#airk-settings-show)
- [`airk settings tool`](#airk-settings-tool)
- [`airk setup-model`](#airk-setup-model)
- [`airk symbol`](#airk-symbol)
- [`airk tests`](#airk-tests)
- [`airk tools`](#airk-tools)
- [`airk tools call`](#airk-tools-call)
- [`airk tools help`](#airk-tools-help)
- [`airk tools list`](#airk-tools-list)
- [`airk tools shell`](#airk-tools-shell)
- [`airk trail`](#airk-trail)
- [`airk usage`](#airk-usage)
- [`airk usage calibrate`](#airk-usage-calibrate)
- [`airk usage clear`](#airk-usage-clear)
- [`airk usage configure`](#airk-usage-configure)
- [`airk usage feedback`](#airk-usage-feedback)
- [`airk usage import`](#airk-usage-import)
- [`airk usage policy`](#airk-usage-policy)
- [`airk usage report`](#airk-usage-report)
- [`airk version`](#airk-version)
- [`airk workbench`](#airk-workbench)
- [`airk workbench agent`](#airk-workbench-agent)
- [`airk workbench agent list`](#airk-workbench-agent-list)
- [`airk workbench agent read`](#airk-workbench-agent-read)
- [`airk workbench agent send`](#airk-workbench-agent-send)
- [`airk workbench agent start`](#airk-workbench-agent-start)
- [`airk workbench agent stop`](#airk-workbench-agent-stop)
- [`airk workbench agent wait`](#airk-workbench-agent-wait)
- [`airk workbench clients`](#airk-workbench-clients)
- [`airk workbench preview`](#airk-workbench-preview)
- [`airk workbench send`](#airk-workbench-send)

## airk

```text
AIRK command-line client: reaches the AIRK service through its local control endpoint

Usage: airk [OPTIONS] <COMMAND>

Commands:
  open           Open the AIRK project picker or a saved browser screen
  rotate         Replace the browser HTTP access token and invalidate browser cookies
  feedback       Review and submit a public bug report, feature request or feedback
  case           Run and inspect bounded native QA cases
  workbench      Open the interactive Workbench or run a scoped Workbench operation
  arbiter        Explicit optional model configuration, provisioning and recovery
  version        Print the version document: airk, its contracts and the installation
  tools          The unified tools: list, help and call
  init           Acknowledge an existing reviewed index mapping and prepare its reserved storage
  model-catalog  Print the offline model catalog and the CPU choice for this host
  session        Serve one editor window's framed session (protocol 2) on stdin/stdout
  hook           The hook adapter a client runs for one event (`airk.agent.hook/1`): reads the client's event on stdin, sends an observation to the service and exits 0 without output
  agents         Agent configuration: endpoint, manual, list, connect, repair and remove; agents need no token (U110)
  scope          Workspace default scopes agents read when a call names no index or index set (U110)
  admin          Open AIRK Admin in the browser or print its local bookmark
  explorer       Offline Explorer drafts, validation and templates; results go to a new --output-file
  settings       Read global and project settings, or apply an owner settings request
  records        Read records and manage their retention or disclosure
  scoring        Inspect and manage the Workbench scoring model
  project        Describe a Workbench project and its index and source readiness
  citation       Open an exact indexed citation or inspect its dated saved-source witness
  trail          Read a scoped Workbench activity trail
  result         Export an exact subset of retained UI results
  help           Read AIRK Help without starting an agent
  configure      Apply a guarded project configuration draft from --file or --stdin (JSON with an "operation")
  usage          Local usage reporting for the selected project: report, policy, configure (mode), clear, feedback, import, calibrate
  index          Queue indexing, inspect publication status or control indexing
  setup-model    Queue the explicit model setup job for the project
  inspect        Queue an inspection of the project's configuration and index
  progress       Print the project's live indexing progress: the running job's phase and counts, pending and queued jobs, and pause state
  jobs           Read, retry or cancel one job by its ID
  library        The index library: list, show and set up indexes (the admin pages' Index library)
  folders        List the folders in PATH (folders only, links never followed), or the starting list without one (M24: AIRK Admin's Browse dialog)
  projects       List the projects registered with the service (same fields as the MCP `projects` tool)
  service        The AIRK service: start, stop, status, logs, requests and management
  parse          Plan, and with --execute run, a multi-step read-only evidence request
  code-facts     Inspect code facts and signatures with exact default name matching and bounded continuation
  relationships  Follow indexed relationships of a symbol in --direction, optionally of one --kind, up to --hops levels
  tests          The tests that cover an indexed file, or one symbol it defines, and the command that runs only those (`airk_covering_tests`). Static reading; runs nothing
  find           Where a name or phrase is in the indexed code: definitions, then uses, then text (`find_code`), each with the range of its enclosing definition and the file's role
  read-document  Read one indexed document with its original location and current revision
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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk admin

```text
Open AIRK Admin in the browser or print its local bookmark

Usage: airk admin [OPTIONS] <COMMAND>

Commands:
  url  Print the local AIRK Admin bookmark

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk admin url

```text
Print the local AIRK Admin bookmark

Usage: airk admin url [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --page <PAGE>
          The page to open

          [possible values: overview, index-library, activity, agents, storage, recovery, service, logs, usage, records, scoring, search, help]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --for-folder <FOR_FOLDER>
          Open the index library from a folder action

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --show-index <SHOW_INDEX>
          Open the index library from an index action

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

## airk agents

```text
Agent configuration: endpoint, manual, list, connect, repair and remove; agents need no token (U110)

Usage: airk agents [OPTIONS] <COMMAND>

Commands:
  skills    Inspect, install, update, remove or restore AIRK activity skills in a personal agent profile
  endpoint  Read the local HTTPS endpoint agents use (URL and TLS issuer); no token is needed (U110)
  manual    Print exact manual setup text for a selected client and file, without editing it
  list      Classify AIRK's entries in agent configuration files; read-only
  connect   Write the AIRK entry for Claude Code, Codex or VS Code: the live loopback endpoint URL, the X-AIRK-Response-Mode header and, with --scope, the X-AIRK-Scope header; no credential (U110)
  repair    Rewrite AIRK entries that name another endpoint or still carry legacy credential fields (Authorization, headersHelper, http_headers_helper, bearer_token_env_var) to the URL-only form (U110)
  hooks     AIRK's hooks in a client's user-level configuration: install (also done by connect), repair (rewrite existing entries to the installed airk and current limits; the installer runs it), remove or status. Without --client, install is Claude Code's and the others run for Claude Code, Codex and Copilot
  sessions  List retained Workbench trail sessions or preview and apply one Activity removal
  silence   Folders where AIRK's hooks add nothing: list them, add one, or --remove one
  remove    Remove AIRK entries, optionally selecting exact list rows or a connection

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk agents connect

```text
Write the AIRK entry for Claude Code, Codex or VS Code: the live loopback endpoint URL, the X-AIRK-Response-Mode header and, with --scope, the X-AIRK-Scope header; no credential (U110).

An agent never chooses its scope. Its calls read the configured scope, else the workspace default of the folder its client has open (`scope default`).

Usage: airk agents connect [OPTIONS] --client <CLIENT>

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
          Catalog project ID, including its prj_ prefix

      --project-folder <PROJECT>
          The project folder (default: the current directory)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --server-key <SERVER_KEY>
          [default: airk]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --scope <CONFIGURED_SCOPE>
          The index set or index this agent reads, by id or name; written as the entry's X-AIRK-Scope header. Connecting again with another --scope replaces it

      --client-executable <AIRKCTL>
          Unused since U110 (no credential helper is written)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airk agents endpoint

```text
Read the local HTTPS endpoint agents use (URL and TLS issuer); no token is needed (U110)

Usage: airk agents endpoint [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk agents hooks

```text
AIRK's hooks in a client's user-level configuration: install (also done by connect), repair (rewrite existing entries to the installed airk and current limits; the installer runs it), remove or status. Without --client, install is Claude Code's and the others run for Claude Code, Codex and Copilot

Usage: airk agents hooks [OPTIONS] <ACTION>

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
          Write this airk's own path instead of the installed airk's (a development build)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk agents list

```text
Classify AIRK's entries in agent configuration files; read-only

Usage: airk agents list [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --runtime-dir <RUNTIME_DIR>
          The service's control directory (default: --service-runtime-dir, else the installation's)

      --project-folder <PROJECTS>
          A project folder to check (repeatable; default: the current directory)

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --no-user
          Leave this user's agent configuration files out

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk agents manual

```text
Print exact manual setup text for a selected client and file, without editing it

Usage: airk agents manual [OPTIONS] --client <CLIENT>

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
          Catalog project ID, including its prj_ prefix

      --project-folder <PROJECT>
          The project folder (default: the current directory)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --server-key <SERVER_KEY>
          [default: airk]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airk agents remove

```text
Remove AIRK entries, optionally selecting exact list rows or a connection

Usage: airk agents remove [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --project-folder <PROJECTS>
          A project folder to check (repeatable; default: the current directory)

      --no-user
          Leave this user's agent configuration files out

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

## airk agents repair

```text
Rewrite AIRK entries that name another endpoint or still carry legacy credential fields (Authorization, headersHelper, http_headers_helper, bearer_token_env_var) to the URL-only form (U110)

Usage: airk agents repair [OPTIONS]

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

      --project-folder <PROJECTS>
          A project folder to check (repeatable; default: the current directory)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --no-user
          Leave this user's agent configuration files out

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --client-executable <AIRKCTL>
          Unused since U110 (no credential helper is written)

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

## airk agents sessions

```text
List retained Workbench trail sessions or preview and apply one Activity removal

Usage: airk agents sessions [OPTIONS] --index <INDEX>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --session <SESSION>


      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --review <REVIEW>
          Apply the exact removal preview issued by this service

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airk agents silence

```text
Folders where AIRK's hooks add nothing: list them, add one, or --remove one

Usage: airk agents silence [OPTIONS] [FOLDER]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk agents skills

```text
Inspect, install, update, remove or restore AIRK activity skills in a personal agent profile

Usage: airk agents skills [OPTIONS] [ACTION]

Arguments:
  [ACTION]
          [default: list]
          [possible values: list, install, update, remove, restore]

Options:
      --agent <AGENT>
          Select a personal skill home. List without this option inspects all six

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --skill <SKILL>
          Stable AIRK skill ID returned by list

      --expected-revision <EXPECTED_REVISION>
          Match the exact location and ownership reviewed by list

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk arbiter

```text
Explicit optional model configuration, provisioning and recovery

Usage: airk arbiter [OPTIONS] <COMMAND>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk arbiter cancel

```text
Cancel this native optional operation; running native calls drain before removal

Usage: airk arbiter cancel [OPTIONS] --expected-revision <EXPECTED_REVISION> --stage <STAGE>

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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk arbiter configure

```text
Apply an exact current or retained CPU native Configure request

Usage: airk arbiter configure [OPTIONS] --file <FILE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk arbiter import

```text
Import the exact compiled qualified asset closure from a read-only local bundle

Usage: airk arbiter import [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile <PROFILE> --directory <DIRECTORY>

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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk arbiter initialize

```text
Explicitly create disabled Focus/Context state, preserving retained old consent and assets

Usage: airk arbiter initialize [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk arbiter migrate

```text
Migrate the exact current CPU configuration to the device configuration under native custody

Usage: airk arbiter migrate [OPTIONS] --expected-revision <EXPECTED_REVISION> --expected-configuration <EXPECTED_CONFIGURATION>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk arbiter provision

```text
Explicitly acquire the compiled qualified profile asset closure

Usage: airk arbiter provision [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile <PROFILE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk arbiter recover

```text
Recover a retained optional model operation under the current configuration revision

Usage: airk arbiter recover [OPTIONS] --expected-revision <EXPECTED_REVISION> --stage <STAGE>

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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk arbiter remove

```text
Explicitly remove one optional profile after actual native pins drain

Usage: airk arbiter remove [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile <PROFILE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk arbiter status

```text
Inspect optional model readiness, selection and exact per-index enrollment

Usage: airk arbiter status [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk arbiter status-legacy

```text
Inspect retained CPU configuration/3 and status/2 without device migration

Usage: airk arbiter status-legacy [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk case

```text
Run and inspect bounded native QA cases

Usage: airk case [OPTIONS] <COMMAND>

Commands:
  run   Run one version 1 case. Read the reviewed declaration as JSON on stdin
  show  Read one case receipt. Pass the current project, index and scope selection as JSON on stdin

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk case run

```text
Run one version 1 case. Read the reviewed declaration as JSON on stdin

Usage: airk case run [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk case show

```text
Read one case receipt. Pass the current project, index and scope selection as JSON on stdin

Usage: airk case show [OPTIONS] <RUN_ID>

Arguments:
  <RUN_ID>


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk citation

```text
Open an exact indexed citation or inspect its dated saved-source witness

Usage: airk citation [OPTIONS] <COMMAND>

Commands:
  open    Open retained lines at the cited pathname and publication, with saved-source verification
  verify  Read the cited source location and its native saved-source observation

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk citation open

```text
Open retained lines at the cited pathname and publication, with saved-source verification

Usage: airk citation open [OPTIONS] --index <INDEX> --revision <REVISION> --known-hash <KNOWN_HASH> --start-line <START_LINE> --end-line <END_LINE> <PATH>

Arguments:
  <PATH>
          Exact collection-relative indexed path from the citation

Options:
      --index <INDEX>
          Originating catalog index ID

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --start-line <START_LINE>
          First retained line, one-based

      --end-line <END_LINE>
          Last retained line, inclusive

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

## airk citation verify

```text
Read the cited source location and its native saved-source observation

Usage: airk citation verify [OPTIONS] --index <INDEX> --revision <REVISION> --known-hash <KNOWN_HASH> <PATH>

Arguments:
  <PATH>
          Exact collection-relative indexed path from the citation

Options:
      --index <INDEX>
          Originating catalog index ID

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk code-facts

```text
Inspect code facts and signatures with exact default name matching and bounded continuation

Usage: airk code-facts [OPTIONS]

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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --name-match <NAME_MATCH>
          Default exact lookup; suffix/contains match simple or qualified names case-sensitively

          [possible values: exact, suffix, contains]

      --collection <COLLECTION>
          [default: default]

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

## airk configure

```text
Apply a guarded project configuration draft from --file or --stdin (JSON with an "operation")

Usage: airk configure [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk context

```text
Read lines around --line in a file (--before/--after), with a citation

Usage: airk context [OPTIONS] <PATH> <LINE>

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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --revision <REVISION>


      --collection <COLLECTION>
          [default: default]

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

## airk explorer

```text
Offline Explorer drafts, validation and templates; results go to a new --output-file

Usage: airk explorer [OPTIONS] <COMMAND>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk explorer draft-plan

```text
Write a proposed Explorer plan (MCP draft_plan)

Usage: airk explorer draft-plan [OPTIONS] --output-file <OUTPUT_FILE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk explorer draft-search

```text
Write a proposed Explorer Search form (MCP draft_search) after schema validation

Usage: airk explorer draft-search [OPTIONS] --output-file <OUTPUT_FILE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk explorer draft-strategy

```text
Write a proposed Explorer strategy (MCP draft_strategy)

Usage: airk explorer draft-strategy [OPTIONS] --output-file <OUTPUT_FILE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk explorer get-handoff

```text
Write a handoff a VS Code window shared through its session (M12)

Usage: airk explorer get-handoff [OPTIONS] --handoff-id <HANDOFF_ID> --output-file <OUTPUT_FILE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk explorer get-template

```text
Write one bundled template

Usage: airk explorer get-template [OPTIONS] --output-file <OUTPUT_FILE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk explorer list-templates

```text
List the bundled strategy templates

Usage: airk explorer list-templates [OPTIONS] --output-file <OUTPUT_FILE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk explorer proposal-status

```text
Report the status of a written draft

Usage: airk explorer proposal-status [OPTIONS] --draft <DRAFT> --output-file <OUTPUT_FILE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk explorer suggest-view

```text
Write a proposed Explorer view (MCP suggest_view)

Usage: airk explorer suggest-view [OPTIONS] --output-file <OUTPUT_FILE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk explorer validate-draft

```text
Validate a draft without writing a proposal

Usage: airk explorer validate-draft [OPTIONS] --output-file <OUTPUT_FILE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk facts

```text
List document facts (requirements, dates, decisions, features) extracted from indexed documents

Usage: airk facts [OPTIONS] [PATH_PREFIX]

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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --compact [<COMPACT>]
          False includes rich facts and durable IDs; independent of response mode

          [possible values: true, false]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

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

## airk feedback

```text
Review and submit a public bug report, feature request or feedback

Usage: airk feedback [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk files

```text
List indexed files under an optional path prefix, with continuation cursors

Usage: airk files [OPTIONS] [PREFIX]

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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --cursor <CURSOR>
          Continue the same revision-bound discovery with unchanged filters

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

      --limit <LIMIT>
          [default: 10]

      --max-bytes <MAX_BYTES>
          [default: 8192]

  -h, --help
          Print help
```

## airk find

```text
Where a name or phrase is in the indexed code: definitions, then uses, then text (`find_code`), each with the range of its enclosing definition and the file's role

Usage: airk find [OPTIONS] [QUERY]

Arguments:
  [QUERY]
          A name, a dotted name, or a phrase

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --args <ARGS>
          Native JSON argument object, up to 64 KiB

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --args-file <ARGS_FILE>
          Read the native JSON argument object from a regular file

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

      --kind <KIND>
          Only definition, uses or text

      --path <PATH>
          Indexed path prefix to look under

      --limit <LIMIT>
          Locations to return (default and maximum from the agent settings)

      --detail
          Add each definition's syntax kind and signature

  -h, --help
          Print help
```

## airk folders

```text
List the folders in PATH (folders only, links never followed), or the starting list without one (M24: AIRK Admin's Browse dialog)

Usage: airk folders [OPTIONS] [PATH]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk help

```text
Read AIRK Help without starting an agent

Usage: airk help [OPTIONS] [TOPIC]

Arguments:
  [TOPIC]
          Topic name. Use --args or --args-file to ask a question or select a continuation

Options:
      --args <ARGS>
          Native JSON argument object, up to 64 KiB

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airk hook

```text
The hook adapter a client runs for one event (`airk.agent.hook/1`): reads the client's event on stdin, sends an observation to the service and exits 0 without output

Usage: airk hook [OPTIONS] <CLIENT> [EVENT]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk imports

```text
List import and dependency statements found under a path prefix

Usage: airk imports [OPTIONS] [PATH_PREFIX]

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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --compact [<COMPACT>]
          False includes rich facts and durable IDs; independent of response mode

          [possible values: true, false]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

      --cursor <CURSOR>
          Continue the same revision-bound discovery with unchanged filters

  -h, --help
          Print help
```

## airk index

```text
Queue indexing, inspect publication status or control indexing

Usage: airk index [OPTIONS]
       airk index <COMMAND>

Commands:
  status  Read the selected index's publication, coverage and progress
  pause   Pause indexing in one admitted index
  resume  Resume indexing in one admitted index
  watch   Read or configure watch for this project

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk index pause

```text
Pause indexing in one admitted index

Usage: airk index pause [OPTIONS]

Options:
      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk index resume

```text
Resume indexing in one admitted index

Usage: airk index resume [OPTIONS]

Options:
      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk index status

```text
Read the selected index's publication, coverage and progress

Usage: airk index status [OPTIONS]

Options:
      --args <ARGS>
          Native JSON argument object, up to 64 KiB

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airk index watch

```text
Read or configure watch for this project

Usage: airk index watch [OPTIONS] <MODE>

Arguments:
  <MODE>
          [possible values: status, on, off]

Options:
      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk info

```text
Show what the index knows about one file: language, size, extraction method and parse status

Usage: airk info [OPTIONS] <PATH>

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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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


  -h, --help
          Print help
```

## airk init

```text
Acknowledge an existing reviewed index mapping and prepare its reserved storage.

In an authority-1 catalog, --root/--data-dir/--collection must exactly match an existing ready index. New indexes use the reviewed index setup: `airk library setup` (or the admin pages' Index library); init creates no index or grant. Authority-zero services retain their legacy registration behavior. For a service on an explicit control directory (the `service-foreground` role), use `airk service register --runtime-dir <control>` instead.

Usage: airk init [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk inspect

```text
Queue an inspection of the project's configuration and index

Usage: airk inspect [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk jobs

```text
Read, retry or cancel one job by its ID

Usage: airk jobs [OPTIONS] <COMMAND>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk jobs cancel

```text
Cancel a pending or running job

Usage: airk jobs cancel [OPTIONS] <ID>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk jobs get

```text
Print one job's record

Usage: airk jobs get [OPTIONS] <ID>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk jobs retry

```text
Retry a failed job

Usage: airk jobs retry [OPTIONS] <ID>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk library

```text
The index library: list, show and set up indexes (the admin pages' Index library)

Usage: airk library [OPTIONS] <COMMAND>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk library change

```text
Preview any catalog operation (JSON, as the admin pages send it); --yes applies the preview

Usage: airk library change [OPTIONS] --operation <OPERATION>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --runtime-dir <RUNTIME_DIR>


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

## airk library describe

```text
Set or clear the description of an index or an index set; agents read it in list_scopes (without one, a description is generated from the name and paths)

Usage: airk library describe [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --yes
          Apply the previewed change

      --confirm <CONFIRM>
          The target's current name (or a context's id), typed to confirm a delete, removal or retirement (U98)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

      --runtime-dir <RUNTIME_DIR>


  -h, --help
          Print help
```

## airk library list

```text
One catalog page (or every page with --all): indexes, index sets (projects), memberships, sources, grants or contexts

Usage: airk library list [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --revision <REVISION>
          Pin the page to this catalog revision (defaults to the continuation's revision)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --limit <LIMIT>
          Maximum rows returned in one page

          [default: 32]

      --collection <COLLECTION>
          [default: default]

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

## airk library rename

```text
Rename an index

Usage: airk library rename [OPTIONS] --index <INDEX> --name <NAME>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk library retire

```text
Retire an index (stop tracking it); needs --confirm <index name>

Usage: airk library retire [OPTIONS] --index <INDEX>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --runtime-dir <RUNTIME_DIR>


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

## airk library set-create

```text
Create an index set; with --index, add each index with every enabled source root, whole (an empty set with the same name is reused instead of creating another)

Usage: airk library set-create [OPTIONS] --name <NAME>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk library set-delete

```text
Delete an index set (its indexes stay); needs --confirm <set name>

Usage: airk library set-delete [OPTIONS] --set <SET>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --runtime-dir <RUNTIME_DIR>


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

## airk library set-rename

```text
Rename an index set

Usage: airk library set-rename [OPTIONS] --set <SET> --name <NAME>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk library setup

```text
Draft a new index for --root (and --data-dir) and print the service's review; --apply also creates it

Usage: airk library setup [OPTIONS] --name <NAME>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --watch <WATCH>
          Keep the index current after edits (native source watching)

          [default: on]
          [possible values: on, off]

      --revision <REVISION>
          Draft against this catalog revision (default: the current one)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --apply
          Apply the draft right after printing it

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

      --runtime-dir <RUNTIME_DIR>


  -h, --help
          Print help
```

## airk library setup-apply

```text
Apply a draft `setup` printed (the whole `catalog_index_setup_draft` line or its `draft`)

Usage: airk library setup-apply [OPTIONS] --draft-file <DRAFT_FILE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk library show

```text
One catalog entity: an index or an index set

Usage: airk library show [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --runtime-dir <RUNTIME_DIR>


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

## airk map

```text
Request the indexed repository map (`airk_session_map`). Enable tools.map.enabled in Agent settings

Usage: airk map [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk model-catalog

```text
Print the offline model catalog and the CPU choice for this host

Usage: airk model-catalog [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk open

```text
Open the AIRK project picker or a saved browser screen

Usage: airk open [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --path <PATH>
          Open an exact saved Admin route

      --page <PAGE>
          The page to open

          [possible values: overview, index-library, activity, agents, storage, recovery, service, logs, usage, records, scoring, search, help]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --for-folder <FOR_FOLDER>
          Open the index library from a folder action

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --show-index <SHOW_INDEX>
          Open the index library from an index action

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

## airk outline

```text
Read one indexed file's structure in file order; this returns evidence, not an Explorer page proposal

Usage: airk outline [OPTIONS] <PATH>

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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --cursor <CURSOR>
          Continue the same revision-bound discovery with unchanged filters

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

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

## airk parse

```text
Plan, and with --execute run, a multi-step read-only evidence request.

Give a natural-language request as the TEXT argument, or a structured plan with --request FILE ('-' for stdin). Without --execute it only prints the plan; same contract as the MCP `parse` tool. Never writes sources.

Usage: airk parse [OPTIONS] [TEXT]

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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --execute


      --collection <COLLECTION>
          [default: default]

      --request <REQUEST>
          Structured request file; '-' reads bounded JSON from stdin

      --path-prefix <PATH_PREFIX>
          [default: ""]

  -h, --help
          Print help (see a summary with '-h')
```

## airk progress

```text
Print the project's live indexing progress: the running job's phase and counts, pending and queued jobs, and pause state

Usage: airk progress [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk project

```text
Describe a Workbench project and its index and source readiness

Usage: airk project [OPTIONS] [ID]

Arguments:
  [ID]
          Catalog project ID, including its prj_ prefix

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk projects

```text
List the projects registered with the service (same fields as the MCP `projects` tool)

Usage: airk projects [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk read

```text
Read an indexed file's lines (--start-line/--end-line) from the published revision, with a citation

Usage: airk read [OPTIONS] --start-line <START_LINE> --end-line <END_LINE> <PATH>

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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --revision <REVISION>


      --collection <COLLECTION>
          [default: default]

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

## airk read-document

```text
Read one indexed document with its original location and current revision

Usage: airk read-document [OPTIONS] [PATH]

Arguments:
  [PATH]
          Exact indexed document path

Options:
      --args <ARGS>
          Native JSON argument object, up to 64 KiB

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --document-index <DOCUMENT_INDEX>
          Narrow the admitted scope to one index by ID or unambiguous name

      --collection <COLLECTION>
          [default: default]

      --section <SECTION>


      --page <PAGE>


      --sheet <SHEET>


      --range <RANGE>
          A1 cell or inclusive range within --sheet

      --phrase <PHRASE>


      --detail


      --continuation <CONTINUATION>


  -h, --help
          Print help
```

## airk records

```text
Read records and manage their retention or disclosure

Usage: airk records [OPTIONS] <COMMAND>

Commands:
  read      Read saved work using the complete native argument object
  settings  Change record capture, retention or loopback disclosure
  list      List one page of saved records for a catalog Project
  show      Show one saved record and its citations
  trace     Trace one page of direct references, including retained locators

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk records list

```text
List one page of saved records for a catalog Project.

A one-shot command needs --index, --set or --workspace resolving to one index. An I2 session can reuse its admitted window scope.

Usage: airk records list [OPTIONS]

Options:
      --class <CLASSES>
          Restrict results to these record classes (repeatable)

          [possible values: decision, brief, review-note, selected-evidence, change-report, activity, saved-query, reusable-read-plan]

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --retention <RETENTION>
          Restrict results to this saved retention mode

          [possible values: days_90, until_removed]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --limit <LIMIT>
          Native record page size

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --max-bytes <MAX_BYTES>
          Native response byte budget

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --cursor <CURSOR>
          Continue a list page with the same native selection and filters

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --collection <COLLECTION>
          [default: default]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

  -h, --help
          Print help (see a summary with '-h')
```

## airk records read

```text
Read saved work using the complete native argument object

Usage: airk records read [OPTIONS]

Options:
      --args <ARGS>
          Native JSON argument object, up to 64 KiB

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airk records settings

```text
Change record capture, retention or loopback disclosure

Usage: airk records settings [OPTIONS] <COMMAND>

Commands:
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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk records settings disclosure

```text
Read or change saved-work disclosure on the owner channel

Usage: airk records settings disclosure [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk records settings set

```text
Set capture or retention for new records of one class on the owner channel

Usage: airk records settings set [OPTIONS] --expected-revision <EXPECTED_REVISION> <CLASS>

Arguments:
  <CLASS>
          [possible values: activity, conversation, brief, decision, selected-evidence, change-report, review-note, saved-query, reusable-read-plan]

Options:
      --expected-revision <EXPECTED_REVISION>
          Revision returned by settings show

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk records show

```text
Show one saved record and its citations.

A one-shot command needs --index, --set or --workspace resolving to one index. An I2 session can reuse its admitted window scope.

Usage: airk records show [OPTIONS] <CLASS> <ID>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airk records trace

```text
Trace one page of direct references, including retained locators.

A one-shot command needs --index, --set or --workspace resolving to one index. An I2 session can reuse its admitted window scope.

Usage: airk records trace [OPTIONS] <CLASS> <ID>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --cursor <CURSOR>
          Continue a reference page from the same native selection

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airk refs

```text
Find exact-case textual identifier uses; these are candidates, not resolved language references

Usage: airk refs [OPTIONS] <NAME>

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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --language <LANGUAGE>
          Exact indexed extraction-language label; not a filename-extension filter

      --collection <COLLECTION>
          [default: default]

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

## airk related

```text
What belongs with a target or a described change (`related_code`): definition, callers, callees, configuration and documents, each with a role and a reason, then covering tests

Usage: airk related [OPTIONS] [TARGET]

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

      --args <ARGS>
          Native JSON argument object, up to 64 KiB

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --args-file <ARGS_FILE>
          Read the native JSON argument object from a regular file

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --change <CHANGE>
          One or two sentences saying what is to be changed

      --collection <COLLECTION>
          [default: default]

      --purpose <PURPOSE>
          change (default) or trace: the call path in order

      --deadline-ms <DEADLINE_MS>
          Milliseconds the call may take (default and maximum from the agent settings)

      --detail


  -h, --help
          Print help
```

## airk relationships

```text
Follow indexed relationships of a symbol in --direction, optionally of one --kind, up to --hops levels

Usage: airk relationships [OPTIONS] <SYMBOL>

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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --direction <DIRECTION>
          [default: incoming]

      --collection <COLLECTION>
          [default: default]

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

## airk result

```text
Export an exact subset of retained UI results

Usage: airk result [OPTIONS] <COMMAND>

Commands:
  export  Read one complete retained UI export from stdin and emit selected results

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk result export

```text
Read one complete retained UI export from stdin and emit selected results

Usage: airk result export [OPTIONS] <COMMAND>

Commands:
  retained    Render complete or selected Workbench evidence or records from a retained capture on stdin
  catalog     Filter the browser's accepted index or index-set pages by ID or name
  management  Select observations from a complete VS Code Management export

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk result export catalog

```text
Filter the browser's accepted index or index-set pages by ID or name

Usage: airk result export catalog [OPTIONS] --filter <FILTER>

Options:
      --filter <FILTER>
          The browser's substring filter. Matching ignores case and surrounding whitespace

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk result export management

```text
Select observations from a complete VS Code Management export

Usage: airk result export management [OPTIONS] --select <SELECT>

Options:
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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk result export retained

```text
Render complete or selected Workbench evidence or records from a retained capture on stdin

Usage: airk result export retained [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk rotate

```text
Replace the browser HTTP access token and invalidate browser cookies

Usage: airk rotate [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk scope

```text
Workspace default scopes agents read when a call names no index or index set (U110)

Usage: airk scope [OPTIONS] <COMMAND>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk scope default

```text
Set the default scope of each --workspace folder; with no --index and no --set, clear it.

An agent read that names no index or index set and passes a workspace path (or whose client offers MCP roots) reads the default of the most specific folder containing it. Prints {"schema":1,"entries":[...]} with every stored default.

Usage: airk scope default [OPTIONS] --workspace <WORKSPACES>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --set <SETS>
          An index set (`prj_...`, exact name or unique case-insensitive name) (repeatable)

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

## airk scope defaults

```text
Print every stored workspace default: {"schema":1,"entries":[...]}

Usage: airk scope defaults [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk scope select

```text
Apply an exact catalog selection for this invocation, optionally running one scoped read

Usage: airk scope select [OPTIONS] --namespace <NAMESPACE> --revision <REVISION> --index <INDEXES> --set <SETS>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --set <SETS>
          Selected index set ID (repeatable, in the order selected)

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --tool <TOOL>
          Optionally run a native read under the exact selection

      --args <ARGS>
          Complete native tool argument object

      --collection <COLLECTION>
          [default: default]

      --args-file <ARGS_FILE>
          Read the complete native tool argument object from a JSON file

  -h, --help
          Print help
```

## airk scoring

```text
Inspect and manage the Workbench scoring model

Usage: airk scoring [OPTIONS] <COMMAND>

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
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk scoring cancel

```text
Cancel acquisition for the offered profile

Usage: airk scoring cancel [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile-sha256 <PROFILE_SHA256>

Options:
      --expected-revision <EXPECTED_REVISION>
          Configuration revision returned by scoring status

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk scoring import

```text
Import an exact offer from a local directory

Usage: airk scoring import [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile-sha256 <PROFILE_SHA256> <DIRECTORY>

Arguments:
  <DIRECTORY>
          Directory containing the profile files

Options:
      --expected-revision <EXPECTED_REVISION>
          Configuration revision returned by scoring status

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk scoring off

```text
Turn scoring off and review optional cache removal

Usage: airk scoring off [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --screen-context


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk scoring on

```text
Review the exact profile and confirm or cancel the download

Usage: airk scoring on [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --screen-context


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk scoring provision

```text
Request an explicit model download for the offered profile

Usage: airk scoring provision [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile-sha256 <PROFILE_SHA256>

Options:
      --expected-revision <EXPECTED_REVISION>
          Configuration revision returned by scoring status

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk scoring recover

```text
Recover an interrupted acquisition

Usage: airk scoring recover [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile-sha256 <PROFILE_SHA256>

Options:
      --expected-revision <EXPECTED_REVISION>
          Configuration revision returned by scoring status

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk scoring remove

```text
Remove the offered profile's local cached assets

Usage: airk scoring remove [OPTIONS] --expected-revision <EXPECTED_REVISION> --profile-sha256 <PROFILE_SHA256>

Options:
      --expected-revision <EXPECTED_REVISION>
          Configuration revision returned by scoring status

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk scoring status

```text
Show enabled settings, local availability and ordinary retrieval

Usage: airk scoring status [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk search

```text
Search indexed evidence; results carry file, line and revision citations.

Without --mode the saved search policy applies. Eligible policies can return lexical matches during helper outages; execution reports the served mode and semantic incompleteness. Explicit vector/hybrid and saved RequireComplete refuse helper outages. Hybrid can still serve lexical evidence during a pending index upgrade, with that separate limitation disclosed. --mode lexical uses normalized AND terms: punctuation and quotation marks separate terms; quotes do not enable phrase matching. Lexical order is stable index identity, not relevance.

Usage: airk search [OPTIONS] [QUERY]

Arguments:
  [QUERY]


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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --language <LANGUAGE>
          Exact indexed extraction-language label; not a filename-extension filter

      --collection <COLLECTION>
          [default: default]

      --evidence-kind <EVIDENCE_KIND>
          Indexed evidence classification; unknown includes unclassified extraction

          [possible values: code, document, configuration, unknown]

      --exclude-path-prefix <EXCLUDE_PATH_PREFIX>
          Exclude one literal collection-relative prefix from this query only

      --args <ARGS>
          Native JSON argument object, up to 64 KiB

      --args-file <ARGS_FILE>
          Read the native JSON argument object from a regular file

      --index <INDEXES>
          Read a whole index by name or ID (repeatable)

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --mode <MODE>
          [possible values: lexical, vector, hybrid]

      --semantic
          Use the configured local embedding model and disk-backed vector graph

      --path-prefix <PATH_PREFIX>


      --exact-path <EXACT_PATH>
          Search only this exact indexed file in the selected project and index

      --source-root-id <SOURCE_ROOT_ID>
          Search only this canonical source root in the selection

      --limit <LIMIT>
          Maximum number of results. Omit to let Search choose the count

      --max-bytes <MAX_BYTES>
          [default: 8192]

  -h, --help
          Print help (see a summary with '-h')
```

## airk service

```text
The AIRK service: start, stop, status, logs, requests and management

Usage: airk service [OPTIONS] <COMMAND>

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
  prepare-configuration  Prepare a guarded configuration request for --service-project; submit it with `requests retry`
  prepare-storage        Create reserved index storage for --service-project (owner-only on Unix)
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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service abandon-lifecycle

```text
Mark a stuck stop or restart record abandoned (U80); a finished record is printed unchanged

Usage: airk service abandon-lifecycle [OPTIONS] --request-id <REQUEST_ID>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service health

```text
Check that the service for --runtime-dir is running and healthy; exits non-zero otherwise

Usage: airk service health [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service inventory

```text
The service's locations (program, data, state, cache, logs) with sizes (U100)

Usage: airk service inventory [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service login

```text
Login startup on Windows: status, install or uninstall (U101)

Usage: airk service login [OPTIONS] <ACTION>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service logs

```text
Read the service's diagnostic logs (recent from the running service; all, raw or stopped-service reads from the local files)

Usage: airk service logs [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --raw
          Open the separate local raw job-error ring (may contain paths/error values)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --output-file <OUTPUT_FILE>
          Capture raw retained diagnostics into a new local file without buffering stdout (U79)

      --collection <COLLECTION>
          [default: default]

      --format <FORMAT>
          [default: json]
          [possible values: json, text]

  -h, --help
          Print help
```

## airk service prepare-configuration

```text
Prepare a guarded configuration request for --service-project; submit it with `requests retry`

Usage: airk service prepare-configuration [OPTIONS] --runtime-dir <RUNTIME_DIR>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service prepare-registration

```text
Print the canonical registration for --root/--data-dir/--collection, including its binding. Read-only

Usage: airk service prepare-registration [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service prepare-storage

```text
Create reserved index storage for --service-project (owner-only on Unix)

Usage: airk service prepare-storage [OPTIONS] --runtime-dir <RUNTIME_DIR>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service purge

```text
Delete exactly the plan --plan-digest names; --confirm must be the location's path as `inventory` lists it

Usage: airk service purge [OPTIONS] --kind <KIND> --plan-digest <PLAN_DIGEST>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --runtime-dir <RUNTIME_DIR>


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

## airk service purge-plan

```text
The exact files a purge of the cache or the closed logs would delete now, and its plan digest

Usage: airk service purge-plan [OPTIONS] --kind <KIND>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service record-error

```text
Record a bounded client error (JSON on stdin) without needing the service to run

Usage: airk service record-error [OPTIONS] --operation <OPERATION>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service register

```text
Register --root/--data-dir/--collection with the service at --runtime-dir. The data directory must exist

Usage: airk service register [OPTIONS] --runtime-dir <RUNTIME_DIR>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service requests

```text
Saved client requests: list, prepare, retry or forget by nonce

Usage: airk service requests [OPTIONS] <COMMAND>

Commands:
  prepare-configuration  Save a configuration request for --service-project from a draft --file, without submitting it
  prepare                Save a job request for --service-project (--kind index, inspect, reconcile, vectors, model_setup, verify, recover or maintain)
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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service requests forget

```text
Discard a saved request record by its nonce

Usage: airk service requests forget [OPTIONS] <NONCE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service requests list

```text
List saved client requests and their outcomes

Usage: airk service requests list [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service requests prepare

```text
Save a job request for --service-project (--kind index, inspect, reconcile, vectors, model_setup, verify, recover or maintain)

Usage: airk service requests prepare [OPTIONS]

Options:
      --kind <KIND>
          [default: index]
          [possible values: index, inspect, reconcile, vectors, model_setup, verify, recover, maintain]

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service requests prepare-configuration

```text
Save a configuration request for --service-project from a draft --file, without submitting it

Usage: airk service requests prepare-configuration [OPTIONS] --file <FILE>

Options:
      --file <FILE>


      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service requests retry

```text
Submit, or resubmit after an unknown outcome, a saved request by its nonce

Usage: airk service requests retry [OPTIONS] <NONCE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service restart

```text
Stop the service, wait until its process exits, then start the installed service again

Usage: airk service restart [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service rpc

```text
Send one raw management request (ControlMethod JSON) and print the service's answer.

The metadata relay's filter applies: evidence credentials and private setup methods are never relayed. Transport success and the service's own status are reported separately.

Usage: airk service rpc [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service setup

```text
Register this extracted portable runtime without login startup or automatic start

Usage: airk service setup [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --skip-path-alias-check
          Skip only CLI alias probing and record the opt-out in the setup receipt

      --data <DATA>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --state <STATE>


      --cache <CACHE>


      --collection <COLLECTION>
          [default: default]

      --logs <LOGS>


  -h, --help
          Print help
```

## airk service setup-receipt

```text
Validate the native setup receipt for the current verified installation, without starting it

Usage: airk service setup-receipt [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service shutdown

```text
Ask the service for --runtime-dir to drain its workers and exit

Usage: airk service shutdown [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service start

```text
Start the installed service (the install record's verified airk) and wait until it is healthy

Usage: airk service start [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service status

```text
Report the installation and whether the service is running, with its saved Stop and any unfinished stop or restart

Usage: airk service status [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service stop

```text
Stop the service and wait until its process exits; a saved Stop keeps automatic starts off

Usage: airk service stop [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk service uninstall

```text
Remove this AIRK Service installation through its signed setup step: stop the service, remove login startup, the certificate trust an older HTTPS build added, and the install pointer and record.

Uninstall deletes owned index data, service state, cache and logs. Confirm the reset with --purge-indexes. Setup runs after airk exits and reports the outcome in its receipt. On Windows, Settings > Apps > AIRK Service also removes the program files.

Usage: airk service uninstall [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --yes
          Confirm the uninstall without an interactive prompt

      --purge-indexes
          Confirm deletion of owned index data, service state, cache and logs

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk session

```text
Serve one editor window's framed session (protocol 2) on stdin/stdout

Usage: airk session [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk settings

```text
Read global and project settings, or apply an owner settings request

Usage: airk settings [OPTIONS] <COMMAND>

Commands:
  show         Show the global settings document and its revision
  project      Read or validate one project setting view
  apply        Apply the revision-checked owner settings request from stdin
  permission   Review or change a saved agent level or the Full access acknowledgement
  child-limit  Set the limit for child starts per turn on the owner channel
  tool         Enable or disable an on-demand tool that replaces hook output

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk settings apply

```text
Apply the revision-checked owner settings request from stdin

Usage: airk settings apply [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk settings child-limit

```text
Set the limit for child starts per turn on the owner channel

Usage: airk settings child-limit [OPTIONS] --expected-revision <EXPECTED_REVISION> <LIMIT>

Arguments:
  <LIMIT>
          Maximum logical child starts per turn with Allow sub-agents enabled

Options:
      --expected-revision <EXPECTED_REVISION>
          Revision returned by settings show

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk settings permission

```text
Review or change a saved agent level or the Full access acknowledgement

Usage: airk settings permission [OPTIONS] <AGENT> [ACTION]

Arguments:
  <AGENT>


  [ACTION]
          [default: show]
          [possible values: show, full-access, automatic, ask-before-editing, clear, acknowledge-full-access, revoke-full-access]

Options:
      --expected-revision <EXPECTED_REVISION>
          Current revision from settings permission <agent> show. Required for changes

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --accept-risk
          I acknowledge that Full access lets the agent edit files and run commands without asking

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk settings project

```text
Read or validate one project setting view

Usage: airk settings project [OPTIONS] <VIEW>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk settings show

```text
Show the global settings document and its revision

Usage: airk settings show [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk settings tool

```text
Enable or disable an on-demand tool that replaces hook output

Usage: airk settings tool [OPTIONS] --expected-revision <EXPECTED_REVISION> <TOOL> <STATE>

Arguments:
  <TOOL>
          [possible values: session-map, covering-tests, related]

  <STATE>
          [possible values: on, off]

Options:
      --expected-revision <EXPECTED_REVISION>
          Revision returned by settings show

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk setup-model

```text
Queue the explicit model setup job for the project

Usage: airk setup-model [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk symbol

```text
Find definitions by exact name by default; use --name-match for suffix/contains variants

Usage: airk symbol [OPTIONS] <NAME>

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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --verification-deadline-ms <VERIFICATION_DEADLINE_MS>


      --reply-detail <REPLY_DETAIL>
          Lean/Rich reply projection; independent of retained indexing detail

          [possible values: lean, rich]

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --name-match <NAME_MATCH>
          Default exact lookup; suffix/contains match simple or qualified names case-sensitively

          [possible values: exact, suffix, contains]

      --collection <COLLECTION>
          [default: default]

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

## airk tests

```text
The tests that cover an indexed file, or one symbol it defines, and the command that runs only those (`airk_covering_tests`). Static reading; runs nothing

Usage: airk tests [OPTIONS] <PATH>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk tools

```text
The unified tools: list, help and call

Usage: airk tools [OPTIONS] <COMMAND>

Commands:
  list   List the connection's unified tools; --output json includes complete schemas and annotations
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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk tools call

```text
Invoke an MCP tool and print its unchanged result envelope as JSON.

--index and --set read whole indexes and index sets (id, exact name or unique case-insensitive name) through the open read path an agent uses; --workspace reads the default scope stored for that folder (U110), and with neither the read is refused scope_required, exactly as an agent's MCP call. list_scopes always takes that path and lists indexes, index sets and workspace defaults.

Usage: airk tools call [OPTIONS] <TOOL>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --set <SETS>
          An index set to read as its member indexes: `prj_…`, exact name or unique case-insensitive name (repeatable)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --workspace <WORKSPACE>
          An absolute workspace folder: with no --index/--set, its stored default scope applies (U110), as for an agent's MCP call

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help (see a summary with '-h')
```

## airk tools help

```text
Show a tool's description, input schema, defaults and argument template

Usage: airk tools help [OPTIONS] <TOOL>

Arguments:
  <TOOL>


Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk tools list

```text
List the connection's unified tools; --output json includes complete schemas and annotations.

Agents on the HTTPS endpoint see read tools that take index_ids, index_set_ids or workspace, plus list_scopes (U110).

Usage: airk tools list [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk tools shell

```text
Open a connection-bound interactive console with help and examples

Usage: airk tools shell [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk trail

```text
Read a scoped Workbench activity trail

Usage: airk trail [OPTIONS]

Options:
      --args <ARGS>
          Native JSON argument object, up to 64 KiB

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --set <SETS>
          Read an index set by name or ID (repeatable)

      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --workspace <WORKSPACE>
          Read the saved scope of this absolute workspace folder

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airk usage

```text
Local usage reporting for the selected project: report, policy, configure (mode), clear, feedback, import, calibrate

Usage: airk usage [OPTIONS] <COMMAND>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk usage calibrate

```text
Calibrate token estimates against a tokenizer and baseline/returned samples (advanced)

Usage: airk usage calibrate [OPTIONS] --tokenizer <TOKENIZER> --baseline <BASELINE> --returned <RETURNED> --generation <GENERATION> --content-kind <CONTENT_KIND>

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


      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --content-kind <CONTENT_KIND>


      --root <ROOT>
          The project folder (default: the current folder)

          [default: .]

      --data-dir <DATA_DIR>
          The project's data folder (default: the installation's data location)

      --record


      --collection <COLLECTION>
          [default: default]

  -h, --help
          Print help
```

## airk usage clear

```text
Delete recorded usage for the project

Usage: airk usage clear [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk usage configure

```text
Set the recording mode: disabled, aggregates_only or diagnostic_events

Usage: airk usage configure [OPTIONS] --mode <MODE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk usage feedback

```text
Record whether one returned request was useful, partly useful or not useful

Usage: airk usage feedback [OPTIONS] --usefulness <USEFULNESS> <REQUEST_ID>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk usage import

```text
Import a usage export; --preview shows what would change and --if-sha256 pins the file

Usage: airk usage import [OPTIONS] <FILE>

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk usage policy

```text
Show the project's usage recording mode and retention

Usage: airk usage policy [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk usage report

```text
Summarize recorded usage for the last --days (json, csv or markdown; optional price scenario file)

Usage: airk usage report [OPTIONS]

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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk version

```text
Print the version document: airk, its contracts and the installation

Usage: airk version [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk workbench

```text
Open the interactive Workbench or run a scoped Workbench operation.

With no subcommand, opens the console. Use --web for the browser. Console JSON events use stdout and the interactive screen uses stderr.

Usage: airk workbench [OPTIONS] [COMMAND]

Commands:
  clients  List adapter destinations, sign-in status and available edit modes
  agent    Control children under the live coordinating agent
  preview  Prepare a local 1B preview without sending or acquiring owner authority
  send     Send a reviewed preview using a verified live terminal owner

Options:
      --console
          Explicitly open the interactive terminal console

      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --web
          Open the browser Workbench using the existing project route

      --index <INDEX>
          Included catalog index ID (repeatable)

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --adapter <ADAPTER>
          Adapter ID from workbench clients (default: claude)

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

      --edit-mode <EDIT_MODE>
          Override the selected agent's saved or factory permission for this conversation

          [possible values: full-access, automatic, ask-before-editing, read-only]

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

## airk workbench agent

```text
Control children under the live coordinating agent

Usage: airk workbench agent [OPTIONS] <COMMAND>

Commands:
  start
  send
  read
  wait
  stop
  list

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk workbench agent list

```text
Usage: airk workbench agent list [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk workbench agent read

```text
Usage: airk workbench agent read [OPTIONS] --child-id <CHILD_ID>

Options:
      --child-id <CHILD_ID>


      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --cursor <CURSOR>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk workbench agent send

```text
Usage: airk workbench agent send [OPTIONS] --child-id <CHILD_ID> --message-id <MESSAGE_ID> --message-stdin

Options:
      --child-id <CHILD_ID>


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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk workbench agent start

```text
Usage: airk workbench agent start [OPTIONS] --adapter <ADAPTER> --child-request-id <CHILD_REQUEST_ID> --prompt-stdin

Options:
      --adapter <ADAPTER>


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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk workbench agent stop

```text
Usage: airk workbench agent stop [OPTIONS] --child-id <CHILD_ID>

Options:
      --child-id <CHILD_ID>


      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk workbench agent wait

```text
Usage: airk workbench agent wait [OPTIONS] --child-id <CHILD_ID> --deadline-ms <DEADLINE_MS>

Options:
      --child-id <CHILD_ID>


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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk workbench clients

```text
List adapter destinations, sign-in status and available edit modes

Usage: airk workbench clients [OPTIONS]

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk workbench preview

```text
Prepare a local 1B preview without sending or acquiring owner authority

Usage: airk workbench preview [OPTIONS]

Options:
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

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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

## airk workbench send

```text
Send a reviewed preview using a verified live terminal owner

Usage: airk workbench send [OPTIONS] --preview-file <PREVIEW_FILE>

Options:
      --output <OUTPUT>
          Result and error format: json writes one JSON document or error line

          [default: text]
          [possible values: json, text]

      --preview-file <PREVIEW_FILE>


      --service-runtime-dir <SERVICE_RUNTIME_DIR>
          The AIRK service's control directory

      --service-project <SERVICE_PROJECT>
          A registered project binding

      --project <PROJECT>
          Catalog project ID, including its prj_ prefix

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
