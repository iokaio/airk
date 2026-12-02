<!-- SPDX-License-Identifier: Apache-2.0 -->
# AIRK help documents

## what-is-airk
title: What is AIRK and what does it do?
words: what is airk, overview, introduction, artifact indexing and retrieval kernel, local search, code index, cited evidence, coding agent, how it works

AIRK is the Artifact Indexing and Retrieval Kernel. It builds a searchable local index of your code and documents, then gives you and your coding agent bounded, cited evidence with original file locations, hashes and the exact indexed revision. Your source files are only read, never changed.

Everything runs on your machine: indexing, text search and semantic search use bundled models, and AIRK needs no cloud service or API key. One per-user service does the work. airkctl is the command-line client; the browser Admin, VS Code and coding agents all talk to that service.

AIRK returns evidence. Your agent still does the reasoning and the editing. AIRK does not promise complete language understanding, live-file freshness or universal token savings.

## about-ioka
title: Who makes AIRK, and under what license?
words: license, licence, apache, apache-2.0, ioka, iokaio, open source, who made airk, notice, legal, copyright

AIRK is the independent Artifact Indexing and Retrieval Kernel: local indexed evidence for coding agents, with original locations, hashes and exact revision identities.

AIRK is an open-source project by Ioka LLC under the iokaio identity. Coding agents assist implementation under human design, verification and release authority. Original source and documentation are Apache-2.0; dependency notices retain their licenses.

Website: https://ioka.io/airk
Downloads: https://airk.ioka.io/index.html
Source and issues: https://github.com/iokaio/airk
Contribution guidance: https://github.com/iokaio/airk/blob/main/CONTRIBUTING.md

## about-inspiration
title: Where did AIRK's design come from?
words: munarium, vcp, inspiration, history, attribution, design origin, credits, notice file

Munarium's extraction and provenance work and VCP's coding-agent retrieval experiments informed the design. Ioka's history records VCP paused on October 6, 2026 as its scope became too extensive alongside Munarium. Their implementation and orchestration stacks are not incorporated. The inspiration record and the NOTICE file preserve attribution.

## what-agents-get
title: What does AIRK give my coding agent?
words: agent assistance, what does the agent get, agent context, automatic facts, benefits, fewer round trips, claude code, tools and hooks

AIRK helps a coding agent in two ways.

Tools the agent can call over MCP:
- find_code: where a name or phrase is, with its definition, uses and covering tests.
- related_code: what belongs with a file, a symbol or a described change, or the call path when tracing.
- airk_help: how AIRK itself works, answered from these help documents.

Facts AIRK adds by itself, through hooks (Claude Code today):
- a short map of the repository when a session starts;
- the tests that cover a file, and the command that runs only them, after the agent edits it;
- a few related locations while the agent is tracing code.

Tool results are confirmed against the current file bytes before they are sent. A failing hook never blocks the agent.

## three-agent-tools
title: Which tools does AIRK offer an agent over MCP?
words: mcp tools, tool list, which tools, find_code, related_code, airk_help, agent surface, five tools, available tools, trail_query, read_work

The resident MCP connection offers exactly five tools:
- find_code: definitions, uses and text matches for a name or phrase, each with the range of its enclosing definition, the file's role and the covering tests.
- related_code: the locations that belong with a target or a described change (callers, callees, configuration, documents, tests), or the ordered call path when tracing.
- airk_help: asks how AIRK works and returns the best-matching help documents.
- trail_query: reads a bounded Workbench trail with witnesses, capture gaps and revisions.
- read_work: reopens a saved Workbench decision, brief, review note or evidence reference. Loopback shows titles and citation metadata by default. The owner can enable text for local programs.

The tools take no scope argument. An agent reads the scope its connection was configured with, else the default of its working folder; see scope-which-index. The older evidence operations are no longer MCP tools; see old-tools-gone. airkctl tools list shows the operations the CLI can call.

## old-tools-gone
title: What happened to gather_context, search_passages and the other old tools?
words: gather_context, search_passages, find_definition, find_identifier_occurrences, read_indexed_range, outline_file, list_indexed_files, removed tools, unknown tool, old tools

Since 28 November 2026 these seven are no longer MCP tools: gather_context, search_passages, find_definition, find_identifier_occurrences, read_indexed_range, outline_file and list_indexed_files. An agent that calls one is refused as an unknown tool; there is no replacement notice. Agents use find_code and related_code instead.

The operations still exist for people, in the CLI, Explorer, Workbench and Admin, and stay in the native catalog for airkctl tools call. Terminal commands that do the same jobs:
- airkctl search: search indexed evidence
- airkctl symbol: find definitions by exact name
- airkctl refs: find textual uses of an identifier
- airkctl read: read lines of an indexed file, with a citation
- airkctl outline: a file's structure
- airkctl files: list indexed files

## install-airk
title: How do I install AIRK?
words: install, installation, download, installer, setup, get started, getting started, quick start, windows installer, first steps

1. Download the installer, or the manual ZIP, for your system from https://airk.ioka.io/index.html and verify the release digests and signatures.
2. Run it. AIRK Service installs by itself. The VS Code extension is a separate, optional product; neither installs or updates the other silently.
3. Open a fresh terminal so PATH changes apply. Run airkctl version --output json and airkctl service status --output json.
4. Start the service on purpose with airkctl service start, then open Admin with airkctl admin open.
5. Create an index (see index-folder), then connect an agent (see connect-agent).

The service, the CLI, Admin and standalone agents all work without VS Code.

Native finalization, readiness and PATH failures exit nonzero; on Windows a finalization failure is exit 11 and keeps private recovery material.

## install-silent
title: How do I install AIRK without prompts?
words: silent install, unattended, silent, no prompts, scripted install, command line install, acknowledge reset, no-start, automated install

Standard installers support an explicit silent mode and never prompt on stdin.
- Windows: run the AIRK Service installer with --silent. It relays the native Inno switches. Replacing a predecessor build that needs a reset also needs /ACKNOWLEDGE-RESET.
- Linux: sh ./install.sh --silent
- macOS: bash "./Install AIRK.command" --silent

On Linux and macOS --yes is an alias, a predecessor reset needs --acknowledge-reset and --no-start suppresses the final start. Linux also has --no-login-startup; macOS login startup is not available. Read the installer's --help for exact defaults. A failure while finishing setup is a nonzero exit (Windows: 11); read the original failure before retrying.

## verify-install
title: How do I check that AIRK installed correctly?
words: verify install, check version, airkctl not found, command not found, path, rk, installation check, which version, terminal

Open a new terminal (an old one keeps its old PATH) and run:
- airkctl version --output json: the CLI version, its contracts and the discovered installation.
- airkctl service status --output json: whether the service is installed and running.

Neither command starts the service. If airkctl is not found, see how it resolves: Get-Command airkctl -All or where.exe airkctl on Windows. Setup may also offer the shortcut rk for airkctl and records the alias it chose in airkctl-aliases.txt; if you chose no alias, use airkctl. A version shown in Help or in the extension does not identify the installed service; these commands do.

## upgrade-airk
title: How do I upgrade AIRK?
words: upgrade, update, new version, replace, reinstall, newer build, after upgrade, update service, update extension

Run the matching installer, or the documented portable flow, for the new version. Update the VS Code extension separately; one product's update never installs or updates the other.

After an upgrade:
- Open a new terminal and run airkctl version --output json and airkctl service status.
- The Windows installer repairs AIRK's Claude Code hooks for you. Elsewhere run airkctl agents hooks repair.
- Run airkctl agents list. For an old entry (a token, a helper, an https:// address) run airkctl agents repair.
- Reload external agents that cached an older tool list.

An interrupted or failed setup keeps recovery evidence. Do not delete installation files by hand.

## uninstall-airk
title: How do I uninstall AIRK?
words: uninstall, remove airk, delete airk, purge, remove service, clean removal, keep indexes, purge indexes

Run airkctl service uninstall --yes (without --yes it asks first). It stops the service, removes login startup, any certificate trust an older HTTPS build added, and the install pointer and record, then hands the work to setup. airkctl service status and the printed receipt report the outcome. On Windows, Settings > Apps > AIRK Service also removes the program files.

Index data, service state, cache and logs are kept unless you add --purge-indexes. Your source files are never touched. Before removing, airkctl service uninstall and the Windows installer take AIRK's own hook entries out of Claude Code's settings. Agent entries in files such as .mcp.json stay until you run airkctl agents remove.

## portable-setup
title: How do I run AIRK without the installer?
words: portable, zip, manual zip, no installer, portable setup, extract, service setup, resume setup, no vs code

The manual ZIP is a verified native payload, not an installed service.
1. Extract the complete matching pair of airk and airkctl with its inventory, and verify the release identity.
2. Run the extracted airkctl service setup --portable --program ABSOLUTE_EXTRACTED_RUNTIME_FOLDER. Optional --data, --state, --cache and --logs paths are in airkctl service setup --help.
3. Check with airkctl version and airkctl service status, then start the service with airkctl service start.

Portable setup adds no PATH entry and no login startup, so call airkctl by its path. Never copy only one executable. To resume an interrupted setup run airkctl service setup --resume ABSOLUTE_ORIGINAL_PRIVATE_REQUEST; do not supply replacement paths. VS Code is not needed.

Portable setup uses the native transaction without adding PATH or OS login startup.

## service-what
title: What is the AIRK service?
words: service, airk.exe, resident process, daemon, background process, one process, what runs, airk service

Exactly one airk service per user and installation stays resident. Index owners, source watching, cleanup and local model inference run inside it, so there is no process per index or per agent. Stable, preview and custom installations each have their own service.

airkctl is the client. Other AIRK processes are temporary: one airkctl session helper for each VS Code window, commands you type, installer steps and, at most, one isolated PDF parser. The airk program itself takes no commands. Agents and browser Admin connect straight to the service over loopback HTTP at 127.0.0.1.

## service-check
title: How do I check that the service is running?
words: service status, is it running, health, service health, check service, running, status, is airk up

- airkctl service status: the installation, whether the service runs, a saved Stop, and any unfinished stop or restart. It never starts the service.
- airkctl service health: exits nonzero unless the service is running and healthy.
- airkctl status: the selected index's publication, freshness, coverage and job status.

A healthy service answers requests; that alone does not show that indexing is advancing. Use airkctl progress for that. If the service is down, see service-start-stop.

## service-start-stop
title: How do I start, stop or restart the service?
words: start service, stop service, restart service, saved stop, explicit stop, shutdown, restart airk, service not starting

- airkctl service start: starts the installed service and waits until it is healthy. It also clears a saved Stop.
- airkctl service stop: stops it and waits for the process to exit. The saved Stop keeps automatic starts off.
- airkctl service restart: stop, wait, then start.

Ordinary online commands may start an exited service, but never one you stopped on purpose. Browser Admin cannot start a stopped service; start it from the CLI or VS Code, then reopen Admin. Never kill a guessed process id.

## service-login
title: Does the service start when I sign in?
words: login startup, start at sign-in, autostart, start on boot, task scheduler, systemd, service login, start automatically

Installing registers per-user login startup (Windows Task Scheduler, or a Linux user systemd unit) unless you turned it off. The service then runs without VS Code and starts again after a reboot. If the operating system refuses the registration, AIRK starts on demand and says why. Portable setup registers none, and macOS login registration is not available.

On Windows: airkctl service login status, install or uninstall, or the Start at sign-in control on the Admin Service page. Turning it off is refused while the service itself was started at sign-in; stop the service first, then run airkctl service login uninstall.

## service-logs
title: Where do I find the service logs and files?
words: logs, log files, diagnostic logs, error log, service logs, where is the log, inventory, locations, disk usage

- airkctl service logs: recent diagnostic logs from the running service; options read all, raw or stopped-service logs from the local files.
- Admin Logs page: the same logs in the browser.
- airkctl service inventory: the program, data, state, cache and logs locations with their sizes. The Admin Storage page lists them too and can clean the cache or closed logs after showing the exact plan and asking you to type the location's path.

Raw logs can contain paths and error values; review them before sharing.

## index-folder
title: How do I index a folder?
words: index a folder, create index, new index, index my project, add folder, register folder, index setup, library setup, first index, index my code

Opening a folder does not index it. Choose one way:
- Admin: airkctl admin open --page index-library --for-folder FOLDER, review the draft, then Create index.
- VS Code: Indexes > Index library > Create an index for this folder.
- CLI: from the folder, or with --root FOLDER, run airkctl library setup --name NAME. It prints a draft for review. Add --apply to apply it at once, or later run airkctl library setup-apply --draft-file FILE. Extra folders: --additional ALIAS=PATH. Watching: --watch on|off (on by default).

Setup also creates an index set named after the index, so agents and the Explorer can read it at once. If indexing has not started, queue it with airkctl index and follow it with airkctl progress (see index-progress).

## index-progress
title: How do I see indexing progress and whether it finished?
words: progress, indexing status, is it done, finished, how long, indexing progress, readiness, job, queued, percentage

- airkctl progress: the running job's phase and counts, pending and queued jobs and the pause state.
- airkctl status: the published revision, freshness, coverage and job status.
- Admin Overview and Activity pages show the same, refreshed while work runs.

A job that is accepted or pending is scheduled, not finished. Unknown totals stay unknown; AIRK does not invent a percentage. Text search can work before semantic (vector) work finishes. For one job use airkctl jobs get JOB_ID, which also has retry and cancel.

## index-what-indexed
title: What gets indexed?
words: what is indexed, supported languages, file types, which files, coverage, skipped files, missing files, languages, file_info

- Code in many languages (Rust, Python, JavaScript and TypeScript, Go, Java, C, C++, C#, Ruby, PHP, Kotlin, Swift, SQL and more) with facts such as declarations, imports and call candidates.
- Unknown file extensions still get plain UTF-8 text search.
- Documents: Markdown, plain text, and text-layer PDF, DOCX, XLSX and PPTX.
- Scanned PDFs and images only with explicit local OCR.

Source ignores, scan limits, file-size limits, byte budgets and permanent exclusions can leave files out. A file count is not full coverage. Check one file with airkctl info PATH (language, size, extraction method, parse status) and list files with airkctl files [PREFIX].

## index-documents
title: Can AIRK index PDFs, Word files and spreadsheets?
words: pdf, docx, word, xlsx, excel, spreadsheet, pptx, powerpoint, ocr, scanned, office documents, page numbers

Yes, text-layer PDF, DOCX, XLSX and PPTX are read natively, with no Office installation needed. Excerpts keep the original document path. For PDF, DOCX and PPTX the line numbers are extracted-text lines inside a page, block or slide, not page numbers. Spreadsheet formulas are read from their cached values; macros are not run and nothing is recalculated.

Scanned PDFs and images need explicit local OCR with provisioned assets; OCR text is marked as recognized, not original. Raising the index detail cannot recover text that is not there. airkctl facts lists requirements, dates, decisions and features found in documents.

## index-detail
title: Which index detail level should I choose?
words: index detail, essential, agent lean, agent_lean, balanced, detailed, search only, rich structure, evidence detail, detail level

There are four levels:
- essential (Search Only): text and citation lookup. Good for known phrases and quotations.
- agent_lean (Agent Lean): the default for new indexes. Selected declarations, imports, call candidates and useful prose facts. A good start for developers and testers.
- balanced (Rich Structure): broader structure, document and table inventories and declaration continuity.
- detailed: everything the adapters support.

Richer levels cost more extraction time and storage. Look at the current choice with airkctl settings extraction_policy and change it in the Admin Index library; a change is not published until indexing finishes, so check airkctl status afterwards.

## index-watching
title: How do I keep an index up to date after I edit files?
words: watching, watch, auto update, keep current, fresh, stale index, source watcher, automatic indexing, manual watching

- airkctl watch on: native source watching keeps the index current after edits.
- airkctl watch off: nothing is indexed until you run airkctl index.
- airkctl watch status: prints the watch status.

Watching enabled does not prove every folder is covered. Check watch status for a failure such as root_limit (a source-watcher traversal limit, not a full disk). Turning watching off does not cancel work that was already accepted. Ordinary source edits need ordinary indexing, never a repair or full rebuild.

## index-pause
title: How do I pause or resume indexing?
words: pause, resume, stop indexing, cancel job, cancel indexing, paused, hold indexing, retry job

- airkctl pause: pauses work for the project. It does not stop the service or delete data.
- airkctl resume: resumes work paused with pause.
- airkctl jobs cancel JOB_ID: cancels one pending or running job. airkctl jobs retry JOB_ID retries a failed job; airkctl jobs get JOB_ID prints its record.

Pause, watch off, canceling a job and stopping the service are four different things. Take the job id from airkctl progress. The Admin Activity page offers the same retry and cancel controls.

## index-rebuild
title: How do I rebuild or repair an index?
words: rebuild, reindex, repair, full rebuild, index --full, corrupt index, start over, recreate index, inspect

- airkctl index queues ordinary indexing. Run it after changing what is indexed or when watching is off.
- airkctl index --full is not a shortcut: a full rebuild needs a reviewed maintenance preview and separate approval, and the command refuses an unreviewed one.
- airkctl inspect queues an inspection of the index and its configuration.
- Repair plans are guarded native previews (Admin Recovery page, or Explorer Service); review every preview page before running one.

Do not delete index folders by hand. Your sources are never changed by a repair or rebuild.

## index-exclude
title: How do I leave files or folders out of an index?
words: exclude, exclusions, ignore, skip files, node_modules, permanent exclusion, source policy, do not index, leave out

Permanent exclusions belong to one index. In the Explorer open Indexes > Index detail > Sources, select a source root, an exact file or a directory subtree, review the complete operation and apply it. A subtree also blocks future files under it. An exclusion wins over includes and ignore rules, and evidence already published for it is removed. Original files are untouched.

Query filters such as airkctl search --exclude-path-prefix apply to that query only. Another index covering the same folder has its own policy.

## index-sets
title: What is an index set?
words: index set, project set, group indexes, set create, memberships, combine indexes, list indexes, library list, library show

An index set groups indexes under one name. Reading a set reads each member index whole. Setup creates a set named after a new index. Deleting a set keeps its indexes.
- airkctl library list --kind indexes|projects|memberships|sources lists the catalog (projects are index sets).
- airkctl library show --index ID or --set ID shows one entry.
- airkctl library set-create --name NAME --index ID adds indexes; add --yes to apply the previewed change.
- airkctl library set-rename and set-delete (set-delete needs --confirm with the set's name).
- airkctl library describe --index ID|--set ID --text TEXT sets the description.

An index that belongs to no set is not readable; Admin offers Make readable for it.

## index-remove
title: How do I remove an index?
words: remove index, delete index, retire index, drop index, stop tracking, unregister, free disk space

Run airkctl library retire --index ID --confirm INDEX_NAME, which previews the change; add --yes to apply it. The Admin Index library asks you to type the index's name instead. Retiring stops tracking the index, and after its workers drain AIRK deletes the index files, usage ledger and saved settings it owns. Source files and shared models are kept. Interrupted cleanup resumes by itself.

## search-modes
title: How do I search by meaning instead of exact words?
words: semantic search, vector, hybrid, lexical, search modes, conceptual search, airkctl search, embedding, similar code

airkctl search QUERY searches indexed evidence; every result carries file, line and revision.
- --mode lexical: exact terms, joined with AND. Punctuation and quotes separate terms; quotes do not make a phrase. Order is stable, not by relevance.
- --mode vector and --mode hybrid: similarity search for conceptual questions. They need the local model and selected vectors to be ready, and refuse rather than fall back when they are not.
Without --mode the index's saved search policy applies.

Other filters: --path-prefix, --language, --evidence-kind code|document|configuration|unknown, --limit. Querying never downloads a model; airkctl setup-model queues model setup on purpose. Semantic search uses the bundled MiniLM encoder, separate from the optional local model in model-what.

## scope-which-index
title: Which index does my agent read?
words: scope, which index, agent scope, read scope, index set, default scope, workspace default, x-airk-scope, what can the agent see

An agent never chooses its scope. Each read resolves it in this order:
1. The scope written when you connected the agent (airkctl agents connect --scope NAME), stored as the X-AIRK-Scope header. A name resolves as an index set first, else an index.
2. Otherwise the workspace default of the most specific stored folder that contains the client's open folder (the client's MCP roots tell AIRK which folder). Windows paths compare without case.
3. Otherwise the call is refused scope_required.

Names resolve by id (idx_ or prj_), then exact name, then a unique case-insensitive name. Connecting again with another --scope replaces it. Scopes are a convenience: the CLI can name any index.

## scope-default
title: How do I set the default scope for a folder?
words: scope default, workspace default, set scope, change scope, search scope, scope defaults, default index for folder

- airkctl scope default --workspace ABSOLUTE_FOLDER --index ID --set ID sets the default of each --workspace folder (all options repeat). With no --index and no --set it clears the default.
- airkctl scope defaults prints every stored default.

The Explorer stores a window's applied search scope as the default of every folder in that window. Defaults persist across restarts and closed windows, and a change applies to the agent's next call without reconnecting. Run airkctl tools call --workspace FOLDER to see how an agent's call would resolve.

## scope-required
title: Why is a read refused with scope_required or scope_refused?
words: scope_required, scope required, scope_refused, scope_name_unknown, scope_name_ambiguous, no scope, read refused, refused read

scope_required: the connection has no configured scope and its folder has no stored default. Reconnect with airkctl agents connect --client claude|codex|vscode --scope NAME, or set a default with airkctl scope default (see scope-default).

scope_name_unknown or scope_name_ambiguous: the configured name matched no index or index set, or more than one. Use the exact id (idx_... or prj_...); airkctl library list shows them.

scope_refused: the requested path is outside the connection's scope. AIRK never widens or switches the scope by itself.

## connect-agent
title: How do I connect Claude Code, Codex or VS Code to AIRK?
words: connect agent, connect claude code, connect codex, connect vs code, copilot, agents connect, mcp setup, add airk to claude, enable airk, register mcp

Start the service and create an index first. Then run:
airkctl agents connect --client claude|codex|vscode [--user] [--project FOLDER] [--scope NAME]

By default it writes the project's configuration file; --user writes the user-level file instead. --scope sets the index set or index the agent reads. The Explorer's Agents page has the same Connect button.

Reload the entry in the client itself: Claude Code may need its MCP reconnect action, Codex a restart and VS Code a server restart. A saved entry does not prove the client loaded it. Connecting for Claude Code also installs AIRK's hooks (see hooks-what). To confirm, ask the agent something that needs find_code.

## connect-writes
title: What does agents connect write into my configuration?
words: what does connect write, mcp.json, config.toml, .codex, .vscode, claude settings, configuration file, agent entry, header, x-airk-response-mode

It writes only AIRK's entry: the endpoint URL (http://127.0.0.1:PORT/mcp), the header X-AIRK-Response-Mode: terse and, with --scope, the header X-AIRK-Scope. No token, credential or helper.
- Claude Code: .mcp.json in the project, entry mcpServers.airk.
- Codex: .codex/config.toml, entry mcp_servers.airk.
- VS Code and Copilot Chat: .vscode/mcp.json, entry servers.airk.
- With --user: the user-level file of that client (for example ~/.claude.json or ~/.codex/config.toml).

Other servers, comments, disabled states and policies are kept. For Claude Code it also adds AIRK's hooks to your user-level Claude settings, never to a repository; a refused hook edit is reported beside the result. airkctl agents list shows every AIRK entry it finds.

## connect-manual
title: How do I set up the agent connection by hand?
words: manual setup, manual entry, copy entry, agents manual, edit config myself, set up manually, paste config

Run airkctl agents manual --client claude|codex|vscode --project FOLDER --output json (add --user for the user-level file). It prints the exact file, its format and the complete entry without editing anything. Merge that entry into the file without replacing other settings. The Explorer and the Admin Agents page show the same text. Automatic setup can refuse a folder whose file and recovery copy cannot be protected; the manual entry is the way around that. Regenerate the entry if the service port changes (airkctl agents endpoint).

## connect-repair
title: My agent entry is old or broken. How do I fix it?
words: repair, agents repair, broken entry, https entry, token, headershelper, wrong port, port changed, reconnect, agents list

Run airkctl agents list (read-only) to classify AIRK's entries, then airkctl agents repair. Repair rewrites entries that name another endpoint, or that still carry legacy credential fields (Authorization, headersHelper, http_headers_helper, bearer_token_env_var), to the current URL-only form. An old https:// entry becomes the current http:// one. Both accept --project FOLDER (repeatable) and --no-user.

airkctl agents endpoint prints the current URL; the port can change when the preferred one is taken. Afterward reload the client, and run airkctl agents hooks status for Claude Code's hooks.

## connect-remove
title: How do I remove AIRK from my agent's configuration?
words: disconnect agent, remove agent, remove entry, agents remove, unplug, delete mcp entry, undo connect

airkctl agents remove removes AIRK's entries. Narrow it with --project FOLDER, --no-user, or --entry with a complete entry copied from airkctl agents list; a target that changed since you listed it is refused. The Explorer's Agents page also removes an agent. Other servers and settings stay. Claude Code's hooks are separate: use airkctl agents hooks remove (see hooks-remove).

## agent-endpoint
title: What is the MCP endpoint, and does it need a token?
words: endpoint, mcp endpoint, url, port, token, authentication, authorization header, http, https, certificate, loopback, 127.0.0.1

Agents connect to http://127.0.0.1:PORT/mcp. It is plain HTTP on the loopback address only, so there is no certificate and no AIRK certificate-trust step. The port can differ from run to run if the preferred one is busy; airkctl agents endpoint prints the live URL.

It takes no token. Any Authorization header is ignored, and any local process that can reach 127.0.0.1 can read every index of this installation. Host and Origin checks guard it against web pages. An agent needs the service running; a saved entry does not start it.

## map-session
title: What is the session map?
words: session map, repository map, map, session start, orientation, startup context, project map, what does the agent see at start

When a Claude Code session starts, AIRK adds a short map of the indexed repository: its languages and file counts, each test project with the command that tests it, where tests live, and the main components and entry points. It is added once per session, again after a compaction, and not when a session resumes.

The map is built from index structure only (paths, languages, roles, project files). No free text from a file is copied in, so a file cannot plant instructions in it, and it is labeled as facts from the index, not instructions. The same index revision gives the same bytes. A sub-agent gets a smaller map: components for sub-agents that explore, search, plan or research, otherwise testing.

## map-size
title: How big is the session map, and why were parts left out?
words: map size, map budget, map tokens, map cut, map too long, large repository, map truncated

The budget follows the index size: under 500 files 1,000 tokens; under 5,000 files 2,500; under 50,000 files 4,000; otherwise 6,000. Tokens are counted as bytes divided by four. Parts that did not fit are cut and named in the map text. Change the sizes and parts in the agent settings (see settings-map).

## map-cli
title: How do I see the session map myself?
words: airkctl map, show map, preview map, print map, map command, what will the agent get

Run airkctl map from the indexed folder (or with --root FOLDER). It prints the same map a session gets. --focus full|components|testing shows the smaller map a sub-agent of that kind gets. --reply-detail lean|rich and --output json change the presentation, not the content. The operation is airk_session_map; people use it through the CLI, and agents receive it from the session-start hook.

## tests-after-edit
title: What does my agent get after it edits a file?
words: covering tests, tests after edit, run tests, which tests, after edit, edit hook, test command, posttooluse, tests that cover, test hint after read

When the agent reads relevant source in an indexed folder, AIRK can suggest one test whose connection to the code is confirmed in the working copy. The read hint gives the relationship. After an edit AIRK can suggest additional covering tests and commands that select those tests. It checks session observations to avoid repeating relationships the agent has already seen. The default limit after an edit is four test files and 1,600 bytes.

Nothing runs a test. The hook never denies a tool, rewrites arguments or replaces a result. It adds nothing when the folder is not indexed or is silenced, when no test is linked, or when the same fact was already given in the session. Turn off hooks.facts.coveringTests to disable both kinds of suggestion. Turn off hooks.covering.onRead for edit-only suggestions. The default for both is on. hooks.prompt.ranking controls the order of verified read suggestions: off preserves the original order, literal matches bounded clues from the latest prompt, and qwen requests eligible local reranking. The service keeps clues only in session memory. hooks.covering.includeCommand controls commands after edits. hooks.covering.maxTests and hooks.addition.maxBytes set the limits.

## tests-cli
title: How do I find the tests that cover a file or a symbol?
words: airkctl tests, covering tests, which tests cover, tests for a file, tests for a function, test command, find tests, test links

Run airkctl tests PATH [--symbol NAME], where PATH is the collection-relative path of an indexed file and --symbol narrows the links to one name the file defines. The reply gives:
- role: source, test, configuration, build or document;
- links: at most 8 test files, strongest first, each with evidence (reference, mention or naming), confidence (high, medium or low), the names it uses and up to 6 test definitions;
- commands: one per selector, with a trust label (verified, consistent or catalog), the project file and the test files it selects;
- a note saying why there is no link or no command.

It reads the index only; it runs nothing. The operation is airk_covering_tests.

## tests-no-link
title: Why does AIRK not find tests for my code?
words: no tests found, tests not found, test link missing, covering tests empty, tests not linked, test not detected, no covering tests

Common reasons:
- The file is not indexed (check airkctl info PATH), or it is itself a test file; a test file is never its own target.
- Its language has no test convention in AIRK's test catalog; the reply's note gives the reason.
- Linking uses names of 3 or more characters and skips very common ones such as new, default, main, test, run, get, set, init and Config. See covering.minName and covering.commonNames.
- Reading is static. A test that reaches the code through HTTP, reflection or generated clients is not seen.
- At most 600 test files are examined (covering.maxExamined); the reply says when that bound was reached.
- The hook names only test files present in the working folder.

## tests-catalog
title: Which languages and test commands does AIRK know?
words: test catalog, test frameworks, pytest, cargo test, test commands, supported test languages, test conventions, verified commands

AIRK ships one test catalog: every language the indexer supports is in exactly one entry. An entry says either that the language has no test convention of its own, with the reason, or gives its frameworks, where test files live, how source and test file names pair, the project file that marks a test project and command templates for all tests, a file, a class and one test.

A command is given only when every placeholder in it has a value. Each command carries a trust label: verified (run on a real project), consistent (checked against a real project's files and documentation) or catalog (general knowledge only). Treat catalog commands as a starting point to check.

## related-tracing-hook
title: What does my agent get while it is tracing code?
words: related locations, tracing, trace code, call path, reading code, after search, after read, related hook, hooks.related

After the agent has searched or read for a while (by default 3 reads or searches in a session, hooks.related.tracingReads), AIRK offers two to four related_code locations. Only facts qualify, never candidates. Each is confirmed in the working folder, offered once in a session, and is never a file the agent already read. Nothing is added when the search or read named no indexed definition.

Related settings: hooks.facts.related, hooks.related.tools (readAndSearch, read or search), hooks.related.min and max, hooks.related.skipRead and hooks.prompt.useNames.

## find-code-what
title: What does find_code do?
words: find_code, find code, where is, definition lookup, find definition, find uses, where is it used, locate symbol, name lookup

find_code answers where a name or phrase is in the indexed code. Without kind it gives definitions first, then uses, then text matches. Each result has path, line, what matched, the file's role (source, test, configuration, build or document) and the range and name of the enclosing definition when one is indexed. A definition also carries a count of its uses, up to 3 first uses (path:line) and up to 3 covering test files.

It returns locations, not file contents; read the file normally. total shows how many were found before the cut. A phrase, anything that is not a single name, is searched as text only.

## find-code-args
title: What can I ask find_code for?
words: find_code arguments, find_code parameters, query, kind, path prefix, limit, detail, definition uses text

- query: a name, a dotted or :: name, or a phrase; 1 to 512 bytes.
- kind: definition, uses or text. Leave it out for definitions, then uses, then text.
- path: an indexed path prefix, never an absolute path.
- limit: 1 to 32 results, default 8.
- detail: true adds each definition's syntax kind and signature.

A concise reply is at most 8 KiB and the work stops at 5 seconds, then says limit_reached. Nothing found is the answer outcome nothing_found, not an error. The defaults are the settings find.defaultLimit, find.maxLimit and find.timeLimitMs.

## find-cli
title: How do I run find_code from the terminal?
words: airkctl find, find command, cli find, search definition, terminal find, find from cli

Run airkctl find QUERY [--kind definition|uses|text] [--path PREFIX] [--limit N] [--detail] from the indexed folder, or with --root FOLDER. Add --output json for the complete reply. --reply-detail lean|rich changes the presentation. It returns the same reply an agent gets from find_code, including the live check of each location. Limit defaults and maximums come from the agent settings.

## related-code-what
title: What does related_code do?
words: related_code, related code, what belongs together, callers, callees, change impact, impact analysis, what to change, call path, trace

related_code answers what belongs with a target (a path, path:line or symbol) or with a described change. For a change it returns 5 to 10 locations. Each has a role (definition, caller, callee, configuration or document), a one-line reason built from index structure, and a basis: fact, or candidate. A called name counts as a fact only when it has exactly one definition in scope; otherwise it is a candidate, at most two per name. Covering tests and the commands that run only them follow.

With purpose trace it returns the call path in order, from entry point to outcome.

## related-code-args
title: What can I ask related_code for?
words: related_code arguments, related_code parameters, target, change, purpose, deadline_ms, trace, change request

- target: a path, a path:line or a symbol name. Give exactly one of target and change; giving both or neither is invalid_input.
- change: one or two sentences, 1 to 1,024 bytes, saying what is to be changed.
- purpose: change (default) or trace.
- deadline_ms: 1 to 30,000; the default is 15 seconds.
- detail: true gives a larger reply (up to 32 KiB; concise is 12 KiB).

When the local model is ready and there are enough candidates the reply's order says model, otherwise rule (see model-when).

## related-cli
title: How do I run related_code from the terminal?
words: airkctl related, related command, cli related, change impact cli, trace from cli, related from terminal

Run airkctl related TARGET, or airkctl related --change "what to change", with optional --purpose change|trace, --deadline-ms N and --detail. Run it from the indexed folder or add --root FOLDER, and use --output json for the complete reply. It returns what an agent gets from related_code.

## reply-live
title: What do current, moved and dropped mean in results?
words: live check, current, moved, dropped, changed, stale location, live confirmation, edited file, line moved

Before a location is sent, AIRK compares its file with the indexed bytes in the registered source folder, read-only. An unchanged file is current. If the file changed, AIRK reads it (up to 4 MiB) and re-locates the entry by its first indexed line, else by its name nearest the old line. Found: moved, with the shifted range. Not found, missing or unreadable: the location is dropped and counted in dropped. changed lists cited files whose bytes differ from the index.

An agent therefore does not get a stale line number for a file edited since it was indexed. tools.liveCheck can sample or switch the check off, for experiments only.

## reply-limits
title: How long and how large can a find_code or related_code reply be?
words: reply size, time limit, timeout, limit_reached, too slow, truncated, cut, reply bytes, more results, total

- find_code works for at most 5 seconds.
- related_code works for 15 seconds, or the caller's deadline_ms up to 30 seconds.
- At the limit the reply holds what was found, with limit_reached set to time. A late reply is never padded with unconfirmed locations.
- A concise reply is at most 8 KiB for find_code and 12 KiB for related_code; detail raises both to 32 KiB. Entries are cut from the end and the cut is stated: total is larger than the results, or more is set.

## reply-outcomes
title: What do found, nothing_found, not_indexed and the error codes mean?
words: nothing_found, not_indexed, found, outcome, error code, invalid_input, index_unavailable, scope_refused, empty result, no results

found, nothing_found and not_indexed are answers, not failures. nothing_found says nothing matched, and a note says why. not_indexed means the path filter names nothing that is indexed.

Errors are typed: {"error":{"code","message"}} in an error tool result.
- invalid_input: a field out of bounds, or both or neither of target and change.
- scope_refused: the existing scope refusal.
- index_unavailable: no current publication yet; check airkctl status.

## help-airk-help
title: What is airk_help and how do I use it?
words: airk_help, help tool, ask help, how does airk work, question, documentation, help documents, topic

airk_help is the third MCP tool. Pass question in plain words, for example "how do I install the hooks?". It returns the best-matching help documents (id, title and text) plus the titles of a few more. By default up to 3 documents are returned within 8,192 bytes; max_bytes accepts 4,096 to 32,768. Read one in full with topic set to its id.

The tool also takes command (an airkctl command path such as service status) and tool (a tool name, for its schema). question cannot be combined with topic, command or tool. Help answers from bundled text and never runs a command. Settings: help.documents and help.maxBytes.

## help-cli
title: How do I read AIRK help myself?
words: help, help command, cli help, --help, documentation, reference, where is the manual, command help

- airkctl --help, or airkctl COMMAND --help, prints the exact flags of this build's parser.
- airkctl tools call airk_help --args '{"question":"how do I install the hooks?"}' asks these documents.
- Admin's Help page and the Explorer's Help screen are bundled and work offline.
- docs/cli-reference.md in the source holds every airkctl command and its help text.

## hooks-what
title: What are AIRK's hooks?
words: hooks, claude code hooks, hook, airkctl hook, hook claude-code, hook adapter, events, what are hooks, sessionstart, posttooluse

Hooks are commands Claude Code runs on its own events. AIRK registers one command, airkctl hook claude-code, for seven: SessionStart, SubagentStart, UserPromptSubmit, PreToolUse, PostToolUse, PreCompact and SessionEnd. The command reads Claude's JSON on standard input (at most 1 MiB), asks the service and prints context for the events that take it, or nothing.

They live only in your user-level Claude settings (CLAUDE_CONFIG_DIR/settings.json, else ~/.claude/settings.json), never in a repository. They add the session map, covering tests after an edit and related locations while tracing. The client time limits are 5, 5, 3, 3, 10, 3 and 3 seconds. Only Claude Code has hooks today.

## hooks-install
title: How do I install the hooks?
words: install hooks, hooks install, add hooks, enable hooks, agents hooks install, claude code hooks setup, set up hooks

Run airkctl agents hooks install. airkctl agents connect --client claude does the same. AIRK adds its own group for each of the seven events and keeps every other hook and the file's layout.

The entries name the installation's own airkctl, a path with no version in it, so an upgrade does not leave them stale. Without a verified installation the command refuses; --development writes the path of the airkctl you are running instead (for a development build). Check the result with airkctl agents hooks status.

## hooks-status
title: How do I check that the hooks are installed?
words: hooks status, check hooks, are hooks installed, hooks current, verify hooks, hook entries, agents hooks status

Run airkctl agents hooks status. It reports each of the seven events as installed and current, or not. An entry that names an old or deleted airkctl is not current; airkctl agents hooks repair fixes it. The check only reports and edits nothing. Run it after an upgrade, after changing a hooks.timeoutSeconds value, or when Claude Code's settings file was replaced. It also helps when hooks seem silent (see hooks-not-firing).

## hooks-repair
title: How do I repair the hooks after an upgrade?
words: repair hooks, hooks repair, hooks stale, hook path wrong, after upgrade, hooks not current, fix hooks, timeout change

Run airkctl agents hooks repair. It rewrites AIRK's existing hook entries to the installed airkctl and the current hooks.timeoutSeconds values, and changes nothing where AIRK has no hooks, so it never adds hooks for someone who did not connect. The Windows installer runs it after every install or upgrade. The Linux and macOS installers do not yet, so run it yourself there. A refused or failed edit is reported and never fails an install or upgrade.

## hooks-remove
title: How do I remove the hooks?
words: remove hooks, uninstall hooks, hooks remove, disable hooks, delete hooks, turn off hooks, agents hooks remove

Run airkctl agents hooks remove. It removes only AIRK's groups (those running a command that names airkctl and ends in hook claude-code) and an event key, or the hooks object, left empty by that. Other hooks stay. It needs no installation, so it works even when the entry names a deleted program. To stop additions without removing anything, silence a folder (hooks-silence) or turn events off in the agent settings (settings-events).

## hooks-fail-safe
title: Can a hook break or block my agent?
words: hook failure, hook blocks agent, fail open, hook error, hook crash, hook timeout, safe hooks, exit code, unreachable service

No. The hook command always exits 0 and prints nothing on any failure, refusal or unreachable service. The service never answers a hook with an error: a failure is reported as failed with nothing added. Hooks never deny a tool, rewrite its arguments, replace its result or run a test, and a late addition is dropped (hooks.deadlineMs.*). The client's time limit for each event bounds any delay.

## hooks-silence
title: How do I stop hooks adding anything in one folder?
words: silence, silent folder, silence folder, quiet folder, no hooks here, mute hooks, agents silence, disable in folder

- airkctl agents silence lists the silent folders.
- airkctl agents silence FOLDER adds one.
- airkctl agents silence FOLDER --remove removes it.

Under a silent folder the hooks add nothing; the trace reason is silenced. Everything else, including the MCP tools, keeps working. The list is kept in agent-silent-folders.json, owner-private, in the service's control folder.

## hooks-not-firing
title: Why are the hooks not adding anything?
words: hooks not working, hook not firing, no map, no tests added, hooks silent, hooks do nothing, nothing added, hook reason

Check in this order:
1. airkctl agents hooks status: install or repair if not current.
2. The service must be running (airkctl service status).
3. The working folder must be inside an indexed source folder (a worktree finds its main checkout) and not silenced (airkctl agents silence).
4. The settings: hooks.events.* off, hooks.shadow on, or a budget spent (hooks.budget.*).
5. Set trace.level to summary and read agent-trace.jsonl. Each event has a reason: added, not_indexed, silenced, nothing_to_add, already_supplied, budget_spent, observed, ended, failed, disabled, late or shadow.

Covering tests appear only after an edit, and only when a test is linked.

## hooks-other-clients
title: Do hooks work with Codex and Copilot?
words: codex hooks, copilot hooks, vs code hooks, other clients, hooks support, which clients have hooks, gemini, cursor

Not yet. airkctl hook accepts only claude-code, and airkctl agents hooks manages Claude Code's settings only. Codex and VS Code with Copilot can still connect to the MCP tools through airkctl agents connect, but no session map or after-edit facts. Size-cap settings for those clients (map.clientCap.codex and map.clientCap.copilot) are already in the settings catalog.

## sessions-list
title: How do I see, or clear, what AIRK gave each session?
words: sessions, agents sessions, session record, what was given, session list, facts given, supplied facts, clear sessions, reset sessions, forget sessions

Run airkctl agents sessions. Each record is keyed by client, session and sub-agent and shows the folder, the last event, whether working state is held and the facts already given. A sub-agent has its own record, so a fact given to its parent may be given to it once.

Working state (files read and edited) stays in service memory and ends an hour after the session's last event. The list of facts given ends after 24 hours and is kept in agent-sessions.json, owner-private, holding keys, times and fact identifiers only: no prompt text, file content or folder. Both end at once when the client ends the session. Up to 256 sessions are kept; the oldest go first.

To clear every record run airkctl agents sessions --clear; for one, add --client claude-code --session SESSION_ID. The hooks may then give that session's facts, such as the map, again.

## sessions-no-repeat
title: Why does the agent not get the same fact twice?
words: repeat, duplicate, same fact twice, already supplied, once per session, budget per prompt, compaction, already_supplied

A fact, such as the map or the tests for a file, is added once. The exception is after a compaction: the before-compaction event marks earlier additions as possibly forgotten, so each may be given once more (hooks.repeat.factsAfterCompact, hooks.repeat.mapAfterCompact). Budgets also apply: 6 additions between two prompts and 60 a session by default (hooks.budget.perPrompt, hooks.budget.perSession), and 8,000 bytes between prompts. The trace reason is already_supplied or budget_spent.

## settings-where
title: Where are the agent settings kept?
words: agent settings, settings file, agent-settings.json, where are settings, settings location, tuning, configuration file, agent assistance settings

Agent assistance (hooks, the session map, the local model and the find and related tools) is tuned by one JSON file, agent-settings.json, in the service's control folder. The Admin Agent settings page shows its exact path. It is shaped like a VS Code settings file: flat dotted keys such as find.defaultLimit, and only values that differ from the default are stored. With no file every value is its default.

The settings are grouped as Settings, Hooks, Hook timeouts, Hook deadlines, Hook facts, Hook budgets, Hook repeats, Hook related locations, Hook covering tests, Hook wording, Hook behavior, Session record, Local model, Session map, Covering tests, find_code, related_code, Tools and Help. Explorer has no settings editor; use Admin.

## settings-admin
title: How do I change agent settings in Admin?
words: admin agent settings, edit settings, change setting, apply changes, settings page, agent settings page, admin settings, tune agent

1. Run airkctl admin open and choose Agent settings in the page list (it is a view of the Agents destination).
2. Pick a section (Global, or a profile or repository section), then edit values. Each row shows its key, its description, its default and a Changed marker when the file stores a different value.
3. Press Apply changes. Discard edits drops unsaved edits; Refresh reads the file again.

Edits are sent together against the revision you read. If the file changed meanwhile, the apply is refused (settings_revision_changed); refresh and redo. Invalid values are marked and the page lists values in the file that could not be used. A change takes effect on the next call, with no restart.

## settings-restore
title: How do I restore default settings?
words: restore default, restore defaults, restore all defaults, reset settings, undo setting, back to default, reset to default, default value

- Restore Default, on each row, removes that key's stored value so the default applies again. It is enabled only for a key the file stores.
- Restore All Defaults restores every value of the selected section after you confirm with Confirm restore all.
- Remove section deletes a profile or repository section with all its values.

Restoring edits the file the same way as any other change and takes effect on the next call.

## settings-profiles
title: How do I use settings profiles?
words: profile, profiles, settings profile, airk_assist_profile, profile.active, experiment, compare settings, switch settings

A profile is a named set of overrides, written [profile:NAME] in the file (letters, digits, dot, underscore and hyphen, up to 64 characters). It holds only the values it changes. A session picks its profile by AIRK_ASSIST_PROFILE in the environment of the hook command; with none, the global profile.active applies, and empty means no profile. MCP calls from an agent carry no profile and use profile.active.

Resolution order: compiled defaults, the global part, the repository section for the index root, then the profile. In Admin, type a New profile name and Use profile, then edit and apply. Keys marked Global only cannot be overridden in a profile. A reply's settings receipt names the profile and a digest of the values used.

## settings-repository
title: How do I set different settings for one repository?
words: repository settings, per repository, repository section, per project settings, different settings per folder, [repository:path]

A section named [repository:PATH] applies to indexes whose root is under PATH; the longest matching path wins. Write paths with forward slashes or escaped backslashes; Windows paths compare without case. Add the section to agent-settings.json by hand, for example:
"[repository:D:\\Work\\Repo]": { "find.defaultLimit": 6 }
Once it exists, Admin lists it in the section menu and can edit or remove it. Global only keys are not allowed inside it.

## settings-hook-budgets
title: How do I change how much the hooks add?
words: hook budget, hooks add too much, reduce hook output, hook size, hook bytes, additions per prompt, hooks.budget, limit hooks

- hooks.budget.perPrompt (6) and hooks.budget.perSession (60): additions between two prompts and in one session.
- hooks.addition.maxBytes (1,600) and hooks.addition.maxBytesPerPrompt (8,000): size of one addition and of all additions between prompts, the map excluded.
- hooks.facts.map, hooks.facts.subagentMap, hooks.facts.coveringTests, hooks.facts.related, hooks.facts.generatedOwner and the Bearing task facts (see "Which task-specific hook facts can I turn on?") control each kind of addition. hooks.facts.generatedOwner (default off; included in the settings digest) names the maintained source of a generated file the agent just read, only when its generator's output map is verified in the working folder. hooks.covering.onRead independently enables a single early test suggestion. hooks.covering.includeCommand controls commands after edits.
- hooks.covering.maxTests (4) and hooks.related.min (2) and max (4).
- hooks.wording.style: terse (one line per fact) or full (a sentence saying why).
- hooks.wording.factsPrefix: the label saying the text is facts, not instructions.

## settings-hook-task-facts
title: Which task-specific hook facts can I turn on?
words: bearing facts, task facts, configuration overrides, command receipts, test receipts, diagnostic branches, contention siblings, hooks.facts

Each of these switches defaults off and enters the settings digest.
- hooks.facts.configurationOverrides. After an explicit request to change Knowledge:AllowLocalHttp for the documented knowledge or private Compose launch, a verified loader, setting or profile read can identify the winning assignment. If a higher-priority source is unobservable, the hint gives the configured value and the condition under which it applies. The hook reads the working folder and never runs Compose.
- hooks.facts.profileConditionals. After a behavioral question and a verified read of a supported Rust mode selector, the hook cites the setting, default and accepted branches. If the question names no mode, the fact preserves the condition on the launch environment.
- hooks.facts.diagnosticBranches defaults off. One read names one method's .Debug branches and a trigger. The message selects nothing.
- hooks.facts.commandReceipts is global. An attributable Cargo libtest result can report selected and executed counts for an explicitly named test. Incomplete results and unverified candidate revisions are labeled. Live Claude Code capture qualification is pending.
- hooks.facts.contentionSiblings cites a protected Rust SQL writer for the same key and its contention test.
- hooks.facts.supportSources: for a support answer naming one version, a Markdown read cites public lines by version fit and counts internal notes excluded.
- hooks.facts.contributorPins compares documented setup commands, tool pins and literal CI steps after an onboarding request.

## settings-hook-code-facts
title: Which code and data hook facts can I turn on?
words: code facts, data facts, unit boundaries, persisted formats, API declarations, data sinks, data handling, redaction, hooks.facts

Each of these switches defaults off and enters the settings digest.
- hooks.facts.unitBoundaries: on a unit-fix request, a Rust read cites a field's units on each side.
- hooks.facts.persistedFormats cites the old decoder arm, golden fixtures and compatibility policy after a verified codec read for an encoding change.
- hooks.facts.apiDeclarations cites a requested Rust field at HEAD or a named release, with Serde defaults, enum values and available tag history.
- hooks.facts.dependencyTargets cites a Cargo target's locked dependency and local uses.
- hooks.facts.reproSteps cites a verified test recipe and an attributable session result when available.
- hooks.facts.docLinks cites an unresolved local Markdown fragment after an explicit doc-link repair request.
- hooks.facts.dataSinks. After an explicit data-handling review naming one Rust field, reading its declaration lists the SQL, serde, log and file-write sinks its typed readers reach, and labels the input at each sink raw or not established.

## settings-hook-release-facts
title: Which release and history hook facts can I turn on?
words: release facts, history facts, change handoff, release notes, changelog, release readiness, rollback, hooks.facts, benchmark comparison, measure denominators

Each of these switches defaults off and enters the settings digest.
- hooks.facts.changeHandoff. On a verified read for an explicit change handoff with named base and head, the supported history slice gives the committed range, compares named receipt sources, and cites the unfinished step. Dirty and untracked edits are outside the range. Incomplete history leaves ordinary hook handling available.
- hooks.facts.releaseNotes. An explicit request naming a release tag and a verified release document with a matching heading can yield the tagged range, verified commit IDs, later HEAD commits and document consistency. Use artifact and feature evidence to decide what shipped.
- hooks.facts.releaseReadiness. After an explicit candidate request and a verified gate, checklist or migration read, report the component's committed range, receipt coverage, migration ordinals lacking paired rollback filenames and a sole owner citation.
- hooks.facts.releaseParameters. For a tutorial naming a tag, a verified guide command and matching script read give literal parameters at the tag and changes at HEAD.
- hooks.facts.upgradePath. After an explicit request naming two releases and a verified upgrade-document read, cite the peeled tag path, added migrations and observed recovery cues. Each cited file must agree with the destination tag.
- hooks.facts.measureDenominators. After an explicit question comparing two benchmark values of a named row, reading the Markdown table gives each cell, the difference and which conditions are stated and equal. Unstated cache state never matches, and no cause is given.

## settings-hook-review-facts
title: Which review and documentation hook facts can I turn on?
words: review facts, documentation facts, claim sources, fact check hook, term definitions, define term, proposal decisions, review proposal, prose invariants, edit prose, hooks.facts, rollout compatibility, rollout order, mixed version, hooks.facts.rolloutCompatibility

Each of these switches defaults off and enters the settings digest.
- hooks.facts.optionEvidence cites measurements, constraints and counterevidence for options named in a comparison request.
- hooks.facts.claimSources. After an explicit fact-check request, reading a Markdown file can name a documented environment-variable default, version or Rust requirement that the source or Cargo manifest contradicts, with its path:line, commit and qualifiers. Correct, unverifiable or release-scoped statements get no hint.
- hooks.facts.termDefinitions. After a quoted-term request, a Markdown read lists definition sites with status markers.
- hooks.facts.proposalDecisions. After an explicit proposal review request, a Markdown read cites up to six decisions with explicit status and exception markers. Ambiguous records stay unresolved.
- hooks.facts.proseInvariants. After an explicit request to shorten or reword prose, reading a Markdown span lists, with path:line, its defined terms, exception clauses, placeholders and MUST/SHALL/SHOULD/MAY keywords, to keep when rewriting. A span without any gets nothing.
- hooks.facts.rolloutCompatibility. After an explicit rollout or compatibility review naming two versions, reading a Markdown guide cites, by path:line, its rollout-order statements, a verified version pairing table, and lines naming both versions with rollback or failure wording as unclassified references. Negated, conflicting or other-version order statements get nothing. The code is not verified and no prose is quoted.

## settings-hook-change-review-facts
title: Which change review hook facts can I turn on?
words: change review, caller regressions, review change, audit requirement, requirement obligations, expectation sources, update expectation, hooks.facts, reverted change, finding review

Each of these switches defaults off and enters the settings digest.
- hooks.facts.callerRegressions. After a base/head review request, cite a changed conditional or constant and unchanged direct callers. Behavior is unobserved.
- hooks.facts.requirementObligations. After an explicit audit request, reading a Markdown policy or inventory lists up to eight MUST or SHALL obligations with ID and path:line, each exception labeled expired, in force until a date, or no expiry stated, and each evidence path present or missing. An expired exception or missing evidence cannot close an obligation. No prose is quoted.
- hooks.facts.expectationSources. After an explicit request to update a failing expectation, reading a Rust or C# test span with an assertion lists, with path:line, the function under test, independent Markdown, JSON or YAML sources holding the expected values, and same-source items. Generated or test files do not count. With none, it says so.
- hooks.facts.revertedChange. After an explicit restore request naming a commit and a verified source read, show a proved revert, the remaining source hunk and visible prerequisites.
- hooks.facts.findingReview. Re-review a named witness at two revisions and compare recorded runs on matching clean commits.

## settings-hook-evidence-facts
title: Which evidence and measurement hook facts can I turn on?
words: evidence facts, measurement facts, reconcile reports, report reconciliation, discrepancy, rounding, hooks.facts, speaker attribution, meeting notes, decisions, action items, demo checkpoints, prepare demo, workshop, prerequisites, version pins

Each of these switches defaults off and enters the settings digest.
- hooks.facts.reportReconciliation. After an explicit request to reconcile reported numbers, reading two Markdown or SVG sources in one turn pairs their percent and ratio figures with the same metric, unit and direction. A pair that agrees at the coarser precision with the same stated scope is rounding only; otherwise both values and their qualifiers are cited by path:line, with no cause.
- hooks.facts.speakerAttribution. After a request to summarize decisions or action items, reading Markdown or text notes cites who spoke at each line by path:line. A decision needs an explicit decision cue, and an owner needs a first-person commitment, with a due date only when one valid date is stated. Questions, proposals and replies never count as approval.
- hooks.facts.captionMeasures: for an audience brief, a headline or chart claim is compared with its linked source's denominator, scope and opposite result.
- hooks.facts.renderedAccessibility: on an accessibility review, says whether alt or aria-label names an image as embedded; a rendered check must confirm.
- hooks.facts.demoCheckpoints. After a request to prepare a demo or workshop that states an audience constraint (no cloud account, no GPU, Linux, a length in minutes), reading a Markdown doc lists its prerequisites, install version pins and learner-visible outcome lines by path:line. It flags a cloud-account, Windows-only or GPU prerequisite that conflicts with the constraint, and an unpinned install. It never chooses the demo.

## settings-hook-log-facts
title: Which log hook facts can I turn on?
words: log facts, incident timeline, clock offsets, hooks.facts.incidentTimeline

Each of these switches defaults off and enters the settings digest.
- hooks.facts.incidentTimeline. After a timeline request, two to four timestamped logs read in that turn group events by shared ID and cite stated clock offsets. Only a verified counter increment orders events across logs.

## settings-hook-test-facts
title: Which testing hook facts can I turn on?
words: testing facts, test matrix, QA matrix, combinations, hooks.facts

Each of these switches defaults off and enters the settings digest.
- hooks.facts.testMatrix. After a request to design a QA or test matrix, reading a Markdown table with at least two named dimensions (platform, OS, version, mode, database and similar) lists each combination a row states, with the Rust tests whose names contain both values by path:line, or says no inspected test is named for it. Incomplete searches, ignored or cfg-gated tests and prose without a table give nothing. It never names an oracle.

## settings-hook-research-facts
title: Which research hook facts can I turn on?
words: research facts, research synthesis, experiment evidence, research sources, hooks.facts.researchSources

Each of these switches defaults off and enters the settings digest.
- hooks.facts.researchSources. After a synthesis request, cite matching current-turn links to one verified single-run table. Count that result artifact once.

## settings-hook-acceptance-facts
title: Which acceptance review hook fact can I turn on?
words: acceptance criteria, review against requirement, review change, acceptance review, requirement references, hooks.facts.acceptanceCriteria

This switch defaults off and enters the settings digest.
- hooks.facts.acceptanceCriteria. After an explicit request to review a change against a requirement, reading a Markdown requirements file lists up to eight criteria with ID, path:line and exceptions or exclusions, and where their backticked names occur in code, tests or docs, or that no reference was found. A reference is an index locator, not evidence about the change, and a missing reference is never reported as a missing feature. No prose is quoted.

## settings-hook-plan-facts
title: Which plan prerequisite hook fact can I turn on?
words: plan prerequisites, plan next step, completion condition, dependency order, plan implementation, estimate duration, hooks.facts.planPrerequisites

This switch defaults off and enters the settings digest.
- hooks.facts.planPrerequisites. After a plan request, cite prerequisites and their marked status from explicit ledger rows. Ambiguous rows and partial searches deliver nothing.

## settings-events
title: How do I turn a hook event off, or change hook timeouts?
words: disable hook event, hook events, hooks.events, hook timeout, timeoutseconds, hook deadline, turn off session start, turn off prompt hook

Each event has a switch, all on by default: hooks.events.sessionStart, subagentStart, userPromptSubmit, preToolUse, postToolUse, preCompact and sessionEnd. A disabled event answers with the reason disabled.

hooks.timeoutSeconds.* are the seconds Claude Code waits (5, 5, 3, 3, 10, 3, 3). They are global only and are written into Claude's settings by install or repair, so run airkctl agents hooks repair after changing one. hooks.deadlineMs.start (5,000), afterTool (3,000) and afterToolWithModel (8,000) are service-side: an addition not ready by then is dropped.

## settings-map
title: How do I change the session map?
words: map settings, map budget, map.budget, map parts, map components, large repository map, map center, map entry names, subagent map

- map.budget.under500 (1,000), under5000 (2,500), under50000 (4,000) and over (6,000): token budgets by index size; map.budget.scale multiplies them all.
- map.parts.repository, testCommands, testFolders, components and entryPoints: include or leave out a part.
- map.components (24): most components listed. map.entryNames: file stems that mark an entry point.
- map.center.enabled and map.center.minFiles: in a large index, list the working folder's part in full and the rest at the top level.
- map.subagent.exploreWords: sub-agent types that get the components map.
- map.clientCap.claude, codex and copilot: the most tokens a client accepts from one hook; 0 means no cap.
- hooks.repeat.mapAfterCompact and mapOnResume.

## settings-shadow
title: What is shadow mode?
words: shadow mode, hooks.shadow, dry run, test hooks without adding, measure hooks, compare, what would be added, experiment

With hooks.shadow on, AIRK works out every hook addition and records it in the trace, but adds nothing to the session. Use it to see what the hooks would do before they change an agent's context, or to compare settings. Also set trace.level to summary or full; the reason in the trace is shadow. Turn it off again to deliver additions.

## settings-trace
title: How do I turn on the trace log?
words: trace, trace log, agent-trace.jsonl, trace.level, debug hooks, log hook events, trace label, receipts, settings stamp

Set trace.level (global only) to summary or full; the default is off. Each hook event then appends one JSON line to agent-trace.jsonl, beside agent-settings.json: event, reason, bytes, time, shadow, profile, settings digest and label. full also stores the text that was added, so treat the file as private. A file past 16 MiB is renamed agent-trace.1.jsonl.

trace.label is free text stamped on every trace record and reply receipt, such as an experiment name. Every hook reply, find_code, related_code, covering-tests and map reply carries a settings receipt: the profile, a 16-hex digest of the values in force and the label.

## settings-tools
title: How do I change find_code and related_code limits?
words: find limit, related limit, tool settings, find.defaultlimit, related.locations, tools.livecheck, role weights, time limit setting, vector fallback

- find.defaultLimit (8) and find.maxLimit (32); find.timeLimitMs (5,000); find.textFallback and find.vectorFallback (off).
- related.locations (10), related.tests (4), related.timeLimitMs (15,000) and related.maxDeadlineMs (30,000).
- tools.detailBytes (32 KiB) and the concise sizes find.conciseBytes and related.conciseBytes.
- tools.liveCheck: on, sampled or off (off for experiments only).
- tools.roleWeights.source, test, configuration and document: ranking weights of file roles.

Each key has a hard limit shown in Admin. A broken pair (a minimum above its maximum) falls back to both defaults.

## settings-by-hand
title: Can I edit the settings file by hand?
words: edit settings file, hand edit, json settings, comments, trailing commas, invalid setting, setting ignored, problems, unknown key

Yes. Comments (// and /* */) and trailing commas are accepted when read, and the file is read again when its size or modification time changes, so an edit applies on the next call. The file is at most 256 KiB with at most 64 sections. A write from Admin rewrites the whole file in catalog order without comments.

A value that cannot be used (an unknown key, a value outside its limit, a global only key in a section, an unknown profile, or a broken pair such as hooks.related.min above max) is listed under problems on the Admin Agent settings page and its default is used.

## model-what
title: What is the local model for?
words: local model, arbiter, reranking, rerank, optional model, model order, order rule, focus, local ai model

AIRK can run an optional local model (the Arbiter models). In agent assistance its one job is to reorder candidates: related_code for a change, the related-locations hook and, if you turn it on, find_code text matches. It never adds or invents locations. Without it, order is by rule: definition, then callers and callees (facts before candidates), then configuration, then documents, each by path and line. A reply's order says rule or model.

The models are off by default and are not in the installer. Semantic search uses the separate bundled MiniLM encoder.

## model-when
title: When does AIRK use the local model?
words: when is model used, model reranking, model cold, model ready, mincandidates, model loads, hooks model, model skipped

related_code for a change uses the model only when the service reports it ready, since no load is waited for, and there are at least 12 candidates (model.minCandidates; up to 40 are scored). The hook uses it only with model.hook, not while another call is using it (model.hooksYield), and not on a CPU unless model.hooksOnCpu. find_code uses it only with model.find (off by default). It is skipped when less than model.reserveMs (1,500 ms) remains before the deadline.

If the model is cold, this call uses rule order and starts loading it for the next one (model.loadWhenCold).

## model-idle
title: When does the local model unload?
words: idle unload, unload model, model memory, free memory, model idle, idleunloadseconds, 30 minutes, model reload

The model unloads after it has gone unused for 30 minutes. The setting is model.idleUnloadSeconds (default 1,800; 0 never unloads; global only). The next call finds it cold, uses rule order and starts a reload when model.loadWhenCold is on. The Arbiter idle rule applies at each model use. To keep the model loaded, set model.idleUnloadSeconds to 0; to free memory sooner, lower it. It is global only, so a profile or repository section cannot change it. Edit it on the Admin Agent settings page.

## model-enable
title: How do I turn on the local model?
words: enable model, arbiter status, arbiter provision, arbiter configure, enroll index, download model, model setup, arbiter import

Start with airkctl arbiter status. It reports the requirements, availability and reasons for your version. The model weights are not in the installer. Provisioning is explicit and verified (airkctl arbiter provision --expected-revision REVISION --profile PROFILE, or airkctl arbiter import from an offline bundle), then airkctl arbiter configure --file FILE applies a native configuration. Each index must be enrolled separately.

Nothing downloads on a read. The published profiles of this 1.8.x series are labeled unqualified local test profiles. There is no universal memory minimum; account for the model and ordinary indexing together. If a stage is off, reads keep ordinary ordering.

## model-settings
title: Which settings control the local model?
words: model settings, model.related, model.hook, model.find, model.order, model.blendweight, model.instruction, model.keep, reranker settings

- model.related (on) and model.hook (on): let related_code and the hook rerank. model.find (off) is for find_code text matches.
- model.minCandidates (12) and model.maxCandidates (40); model.queryChars (512); model.totalBytes (65,536).
- model.querySource: change, name or definition.
- model.instruction: default, code, tests or trace.
- model.order: replace, or blend with model.blendWeight (0.5).
- model.definitionsFirst (on) and model.keep (0 keeps all).
- model.reserveMs, model.hooksOnCpu, model.loadWhenCold and model.idleUnloadSeconds.

## explorer-what
title: What is the AIRK Explorer?
words: explorer, vs code extension, airk explorer, open explorer, extension, editor ui, explorer screens, vscode

The Explorer is the VS Code extension's window for AIRK; open it with AIRK: Open Explorer. Its main destinations are Overview, Search, Indexes, Activity, Agents, Service and Help; Explore evidence adds Code, Documents, Evidence, Review and Strategies. Indexes holds Search scope and the Index library. Agents connects Claude Code, Codex and VS Code. Advanced management opens browser Admin.

Applying a search scope stores it as the default of every folder in that window (see scope-default). Editing agent settings is done in Admin, not the Explorer. The extension is separate from the service and needs VS Code 1.140 or later; the CLI, Admin and agents work without it.

## workbench-what
title: What is the AIRK Workbench?
words: workbench, open workbench, evidence plan, parse, sidebar, plan steps, slash files, evidence transcript, airkctl parse

The Workbench is AIRK in VS Code's secondary sidebar (AIRK: Open Workbench). Ask a question, inspect cited sources, review an editable plan and copy or export cited results without a coding agent. Try /files, then a term from your project.

A plan has at most six steps, twelve reads, twelve fan-out targets and 512 KiB; it is read-only, never writes sources, and a learned suggestion waits until you submit it. In the terminal, airkctl parse TEXT prepares a plan and --execute runs it. Sessions can hold source excerpts, so review copy and export destinations.

## admin-what
title: What is Admin and how do I open it?
words: admin, browser admin, admin console, open admin, admin url, sign in, admin page, management ui, airkctl admin

Admin is AIRK's browser interface, served by the service at http://127.0.0.1:PORT/admin/. Open it with airkctl admin open, which needs a local graphical session and is refused over SSH. Add --page overview, index-library, activity, agents, storage, recovery, service, logs, usage, search or help to land on a page.

airkctl admin url prints a single-use sign-in URL valid for 60 seconds. It is a secret: open it only in your own browser and never paste it anywhere. Bookmarks do not work. A session ends after 30 idle minutes or 12 hours, on sign-out or when the service restarts. The service must be running. On macOS the Admin API currently answers admin_peer_refused.

## admin-pages
title: What pages does Admin have?
words: admin pages, admin overview, index library, activity, storage, recovery, usage page, logs page, agent settings page, search page

- Overview: index state and live indexing progress.
- Index library: set up, rename, split and retire indexes and index sets.
- Activity: recent events, jobs with retry and cancel, saved requests, pause and resume.
- Agents: your endpoint, connection steps and manual entries for Claude Code, Codex and VS Code.
- Agent settings: the agent assistance settings (see settings-admin).
- Storage: locations and sizes, with guarded cache and log cleanup.
- Recovery: repair previews and plans. Service: lifecycle and sign-in startup. Logs.
- Usage: calls and failures per client and operation.
- Search and Help.

Every page keeps the complete native result under Complete result (JSON).

## cli-overview
title: What can airkctl do?
words: airkctl, cli, command line, commands, list of commands, rk, terminal, what commands exist

airkctl is the public command-line client; airk is only the service. List commands with airkctl --help and flags with airkctl COMMAND --help. Common global options: --output json|text, --root FOLDER (the project folder, default the current one), --service-project, --service-runtime-dir, --data-dir and --collection.

Groups: service (start, stop, status, logs), library (indexes and index sets), index, progress, status, watch, agents (connect, hooks, sessions, silence), scope, admin, arbiter, usage, the read commands (see cli-read-commands) and tools (list, help, call, shell). Keep complete --output json results when reporting a problem.

## cli-read-commands
title: Which airkctl commands read the index?
words: read commands, cli search, files, read, outline, symbol, refs, context, info, facts, imports, code-facts, relationships

- search, files, read PATH --start-line N --end-line N, context PATH LINE, info PATH
- outline PATH, symbol NAME, refs NAME, imports, code-facts, relationships SYMBOL, facts
- find, related, tests and map: the agent-assistance views (find-cli, related-cli, tests-cli, map-cli)
- parse: a multi-step read-only plan; tools call OPERATION --args JSON runs any native operation, with --args-file for longer input (up to 64 KiB)

References are textual occurrences and relationships are candidates, not resolved calls. Results cite file, line and revision.

## usage-report
title: How do I see how much AIRK was used?
words: usage, usage report, savings, statistics, how often used, calls, usage recording, airkctl usage, token savings

Run airkctl usage report --days N (1 to 30) for json, csv or markdown, or open the Admin Usage page (1, 7, 14 or 30 days). Usage is recorded locally for the selected project. Query text and source content are not needed for the counters. Estimates are labeled as estimates and missing measurements stay unknown. airkctl usage policy shows the recording mode and retention.

Native report windows are 1..30 days; a 31-day request refuses rather than silently widening the window. Wide native totals remain decimal strings; missing measurements stay unknown.

## privacy-local
title: What stays on my machine?
words: privacy, local, cloud, data leaves, telemetry, offline, private, upload, api key, what is sent

Indexing, search and the bundled models run locally. AIRK adds no cloud provider, external database or telemetry service and needs no API key. Downloading model weights is explicit, verified and separate from using them; a read never downloads anything.

What AIRK returns to your agent goes to that agent's provider under its own policies. Review exports, diagnostics and logs before sharing: they can hold excerpts, paths and error values.

## privacy-written
title: What does AIRK write, and where?
words: files written, what does airk write, state folder, control folder, data folder, hook trace, session file, disk usage, private files

- Index data, state, cache and logs in the service's own locations (airkctl service inventory lists them).
- agent-settings.json, agent-sessions.json (fact ids, no prompt text), agent-silent-folders.json and, if you turn it on, agent-trace.jsonl, in the service's control folder.
- AIRK's entry in your agent's configuration file, and Claude Code's hooks in your user-level settings.

Nothing is written into your repositories by connect or the hooks, and source files are only read. airkctl service uninstall keeps data unless --purge-indexes is given.

## privacy-sources
title: Does AIRK change my source files?
words: read only, source files, modify files, write to repository, safe, does it edit, delete files, original files

No. Sources are read-only to AIRK. Indexes are separate derived storage that cannot overlap your sources. Retiring an index, rebuilding, repairing or uninstalling never changes or deletes source files. Tools return evidence; they cannot edit, run commands or run tests. The hooks only add text to an agent's context.

## ts-not-indexed
title: Why does the agent say my project is not indexed?
words: not indexed, not_indexed, nothing found, no results, project not indexed, empty results, index missing, no index

1. Run airkctl status in the project folder (or with --root FOLDER), and airkctl library list.
2. No index for the folder: create one (index-folder). Opening a folder does not index it.
3. An index exists but is empty: airkctl progress; run airkctl index if nothing is queued.
4. The file is indexed? airkctl info PATH. Source ignores, limits and exclusions can leave files out.
5. Wrong scope: see scope-which-index; a path outside the scope is refused.

not_indexed means the path filter names nothing indexed; nothing_found means the index holds no match.

## ts-stale
title: Why are results stale or missing my latest edit?
words: stale results, out of date, latest edit missing, not updated, old results, changed file, index behind, moved line

Results describe the last published index. find_code and related_code check each location against the current file and mark it moved or drop it (see reply-live). To bring the index up to date: airkctl watch status (turn watching on with airkctl watch on), or run airkctl index and follow airkctl progress. Check airkctl pause was not left on. AIRK keeps no change history: each location is checked against the file itself. Freshness in status is observed indexing progress, not proof that every current byte matches.

## ts-service-down
title: The service is not running. What do I do?
words: service not running, service down, cannot connect, connection refused, service stopped, no response, agent cannot connect, restart

Run airkctl service status. Start it with airkctl service start; a saved Stop stays until you do. If it fails to start, read airkctl service logs and check for an old or mismatched installation (airkctl version --output json). A running agent may need a reconnect afterward, and the endpoint port can change (airkctl agents endpoint, then airkctl agents repair for old entries). Admin pages cannot start a stopped service.

## ts-agent-no-tools
title: Why does my agent not show find_code and related_code?
words: tools missing, agent no tools, mcp not loaded, tool not found, airk not connected, agent does not use airk, connection check, reload mcp

1. airkctl agents list: is there an AIRK entry in the file your client reads (project or user)?
2. The service must be running; a saved entry does not start it.
3. Reload the entry in the client (Claude Code MCP reconnect, Codex restart, VS Code server restart) and complete its trust prompts.
4. If the entry is old: airkctl agents repair.
5. Reads need a scope: see scope-required.

A client with a cached tool list may show old tools; reconnect it. The resident catalog offers find_code, related_code, airk_help, trail_query and read_work.

## support-help
title: Where do I get support or report a problem?
words: support, help me, report bug, issue, discord, community, contact, github issues, ask for help, feedback

- Issues and source: https://github.com/iokaio/airk
- Community: https://discord.gg/sJase5FbE
- Website: https://ioka.io/airk
- Contribution guidance: https://github.com/iokaio/airk/blob/main/CONTRIBUTING.md

Useful evidence: airkctl version --output json, airkctl service status --output json, the failing command with --output json and airkctl service logs. Review paths, excerpts, logs and share tokens before posting support evidence.

## index-health
title: How do I tell whether an index is healthy and ready?
words: index health, ready, readiness, not readable, publication, counts, semantic readiness, watcher failure, index status

Read airkctl status (or airk_status through airkctl tools call) for the selected collection. Publication identity and file/chunk counts describe committed queryable evidence. Discovery readiness and semantic readiness are independent; lexical evidence may be useful while selected vectors are pending or partial.
An index with no index set can report not readable: no index set. Review its memberships in Explorer's Indexes > Search scope or in Admin before requesting evidence. Creating a set groups indexes; deleting that grouping keeps its member indexes and their data.
Freshness watermarks, timestamps and failures describe observed source intent and indexing completion. A source watcher being enabled is not complete coverage: check watch.failure, including root_limit or unavailable roots.
The work bundle reports the active or latest job, its phase and counters, queued jobs, pause state, the source watcher and the progress sample's age. A successful health response and a rising heartbeat do not prove that work is advancing; unknown totals stay unknown, and one stale sample does not prove a deadlock or corruption.

## request-recovery
title: What happens if a management request's answer is lost?
words: unknown outcome, lost response, recovery, retry, replay, request receipt, uncertain result, did it run

AIRK management requests keep durable caller, key and scope identities before they are submitted. A lost response can leave an unknown outcome even when native work was accepted or completed. The extension keeps the original keys, logs unresolved outcomes and checks read-only native receipts in the background.
Recovery keeps the exact original operation and target and tells a retained receipt apart from permission for a new mutation. Unknown outcomes are never replayed automatically and do not block unrelated actions. For explicit CLI recovery, inspect the saved request and use only its exact identity. Replaying a completed request returns its retained effects rather than repeating them.
Canceling queued work, pausing an index and stopping the service are different operations. Changed selections, expired epochs, stale previews and unproven ownership are explicit refusals: inspect again rather than editing journal files or weakening guards.

## model-stages
title: What do the optional local models Focus and Arbiter do?
words: focus, arbiter, reranker, local model, qwen3-reranker-0.6b, qwen3-1.7b, minilm, two stages, separate switches

MiniLM is the bundled candidate-retrieval encoder: it makes the document and question vectors for indexed search. Two further optional models, each with its own switch, serve Answer: Focus and Arbiter. Stage controls and profiles depend on actual native support; inspect airkctl arbiter status rather than assuming a service implements them.
Focus uses Qwen3-Reranker-0.6B to score a question and each retrieved passage together, improving the order of a bounded candidate set; related_code and the related-locations hook use it the same way when it is loaded. It cannot recover evidence retrieval never selected, and relevance is not correctness.
Arbiter uses Qwen3-1.7B to assess gathered evidence and choose justified additional reads; it is the Context stage's one model. The larger Qwen3-4B Context model was retired. Focus and Arbiter are separate switches: Answer runs with neither, either or both.

## model-enrollment
title: Which indexes may the local models read?
words: enrollment, enroll index, immutable-index, excluded indexes, consent, model off by default, stage enrollment

Both optional stages are off by default and need explicit immutable-index enrollment for their own content processing. Enabling Focus does not enable Context or enroll every index; deleting, recreating or importing an index does not inherit consent. Enrollment never widens an agent's read scope. For excluded indexes, no content contributes to that stage. Turning both stages off keeps ordinary native retrieval.
Answer gathering stays within the original scope and publications and its read, round, byte, token and deadline budgets, keeps source receipts and gaps, and cannot write sources, run commands or become an autonomous agent loop. Model assessments stay distinct from source facts.

## model-limits
title: What does the local model need, and what is not promised?
words: model requirements, ram, memory, gpu, device, selected versus active, offline import, qualification, model limits

Use airkctl arbiter status for the actual native requirements, supported tasks, configuration revision, selected versus active profiles, availability and reasons. Downloaded weights, a visible choice or source code are not verified readiness or device qualification. There is no universal RAM minimum, assumed GPU support or silent model, precision or device switch; count Focus, Arbiter, MiniLM and ordinary indexing together.
The default Answer request shares 8192 input tokens and one 120-second deadline across all stages; Focus keeps its 512-token pair graph. These are limits, not measured latency.
Read command="arbiter" and each subcommand for served inputs. airkctl arbiter configure --file takes a complete Configure request; never invent stage fields from prose. Provision, remove, cancel and recover are explicit native operations; a status read never downloads or enrolls anything. Verified offline import has the same checks, and inference then stays local in the service.
If a stage is off, unsupported or unavailable, ordinary retrieval runs with an explicit not-applied reason; recover an uncertain request instead of replaying it.
