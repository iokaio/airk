# VS Code retirement test register

The initial case names come from the pre-retirement checkout at `618cb98e1`. The Strategy follow-up adds the remaining editor cases from after the browser cutover at `dfa878d60`. Each group gives the reason for removing those cases and the surviving owner where applicable. Cases whose assertions moved under a new name also appear here. Focused results are recorded in the [Workbench ledger](ledger.md).

This register covers 511 removed or renamed case titles across 72 files. A parameterized title counts once, independently of how many cases it expands to.

## packages/ui/test/evidenceTools.dom.test.mjs

The retired editor host, its controls or its embedded Admin bundle supplied the fixture. Browser routes and Workbench and Management entry points have separate coverage.

- editor Evidence tools routes to original guided owner and preserves same-owner form full result and return position only

## packages/ui/test/generatedHelp.dom.test.mjs

The Explorer Help drawer was removed. Bundled offline tool JSON and guide navigation now have cases for the standalone Workbench Help panel and browser Admin.

- actual generated Explorer module keeps offline Help and the whole native tool definition after escaped-string codegen

## packages/ui/test/help.dom.test.mjs

The Explorer Help drawer was removed. Bundled offline tool JSON and guide navigation now have cases for the standalone Workbench Help panel and browser Admin.

- shared Help ${host}: real full-text selection, article focus and complete native tool definition at390px

## packages/ui/test/management.dom.test.mjs

The retired editor host, its controls or its embedded Admin bundle supplied the fixture. Browser routes and Workbench and Management entry points have separate coverage.

- real shared editor Service uses native port, the scoring handoff and early401 without browser credentials

## packages/ui/test/managementBundle.test.mjs

The retired editor host, its controls or its embedded Admin bundle supplied the fixture. Browser routes and Workbench and Management entry points have separate coverage.

- actual shared management bundles the same presentation with exactly one consuming Preact owner
- shared management source CSS remains scoped and includes actual folder-dialog styles

## packages/ui/test/managementNavigation.test.mjs

The fixture mounted browser Management inside the Explorer. Navigation now runs in browser Admin or the native Management panel.

- actual shared native page changes preserve existing inert editor routes and one owning shell

## packages/ui/test/navigation.test.mjs

The retired editor host, its controls or its embedded Admin bundle supplied the fixture. Browser routes and Workbench and Management entry points have separate coverage.

- both hosts retain the twelve intended main destinations and exact existing route targets
- retained editor evidence workflows and management links still parse without authority changes
- Evidence tools retains every guided route and browser limitations without inventing a generic runner
- browser Evidence tools Help next steps resolve actual complete bundled topics
- owning native Explorer catalog includes the inert hub while retaining every literal old navigation target

## packages/ui/test/outerManagement.dom.test.mjs

The retired editor host, its controls or its embedded Admin bundle supplied the fixture. Browser routes and Workbench and Management entry points have separate coverage.

- actual outer Explorer preserves draft nodes and pending outcomes through shared pages Help and Overview, then resets for a new native epoch

## packages/ui/test/pilotBuild.test.mjs

The embedded editor pilot and its controller no longer ship. Browser pilot admission and its retained shared request contract remain under test.

- shared editor pilot uses one existing Preact runtime and no browser/session implementation

## packages/ui/test/pilotIntegration.test.mjs

The embedded editor pilot and its controller no longer ship. Browser pilot admission and its retained shared request contract remain under test.

- C9 integrated pilot admission ${row.name}
- C9 pilot stays a bounded read without mutation or interactive replay semantics

## packages/ui/test/workbenchComposer.dom.test.mjs

The secondary renderer and dashboard no longer exist. Main-panel, Management and Help renderer checks use their production entry points.

- compact evidence menu keeps keyboard navigation, outside dismissal and focus return
- the legacy composer displays the read scope and the separate active-file notice
- tool forms load only on request and scope/recipe choices preserve existing session draft messages
- without a project the Plus menu disables read actions and keeps help keyboard reachable

## packages/vscode/src/test/adminUiController.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- Admin controller retains native epoch across repeated metadata probes and evidence selection changes
- Admin controller trust/native revocation closes captured host owner without opening another
- Admin controller close advances view epoch so an old close/401 cannot address the replacement

## packages/vscode/src/test/agentFacts.test.ts

These cases dispatched messages to the Explorer controller or rendered its fact cards. The independent native request and reply cases remain, and Management Impact tests cover the live route and its retained exports.

- each read goes through airkctl tools call with the exact arguments and the reviewed selection, and keeps the complete reply
- a typed native refusal returns its view with the complete refusal; an unreachable service throws
- the shared renderer shows cuts, refusals and rows as text and never builds markup from index text
- the Explorer and Workbench accept exactly the new read messages
- Explorer reads use the active file, an outline row and the index, with the transport deadline and supersession
- Explorer refuses a read with no file, a conflicting target or an unknown reference before any native call
- Explorer tracked sessions come from airkctl agents sessions and are read only

## packages/vscode/src/test/agentInstructions.test.ts

The retired Editor Studio, Planner and Answer actions opened or wrote files through the Explorer controller. Browser strategy codecs and main Workbench citation tests retain their respective coverage.

- instruction buttons open only the named project files; missing files stay unsaved and folders are not created
- existing instructions and dirty editor contents are preserved
- instruction opening refuses other roots, invalid agents, lost trust and superseded selection
- instruction paths cannot follow a redirected parent or open a directory as a file
- the Explorer accepts no instruction-file message and the instruction text stays current

## packages/vscode/src/test/combinedWorkbench.test.ts

These cases exercised the secondary notebook, form decoder, display or export. Native metadata and publication checks remain in their owning tests. The main Evidence controller and native retained-result exporter own the surviving reads and exports.

- advisory details and complete exports preserve the entire canonical recommendation
- combined cards retain distinct index origins for identical paths and complete native results in exports
- member verification never crosses identical paths from separate originating indexes
- combined definition followups keep one explicit originating index and exact member publication
- selected combined copies preserve canonical scope observation and exact selection identity
- selected source coverage keeps each member index name and elapsed time (U108)

## packages/vscode/src/test/explorerAdminTheme.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- the embedded Admin CSS keeps no fixed page palette
- every Admin token the stylesheet uses is mapped to a VS Code theme variable
- a reintroduced fixed palette fails the build

## packages/vscode/src/test/explorerAgentFactsUi.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- the Outline panel posts the contract-valid reads for the chosen file, symbol, change and map focus
- the panel offers no read without a file or a ready connection, and the map needs no file
- outline rows offer tests and related code only for a located definition, naming the row by its handle
- tracked sessions read on open and on refresh, and only when the host is ready

## packages/vscode/src/test/explorerApi.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- lost reads release waiting state, explain recovery and discard late replies
- lost action acknowledgments report uncertainty and never replay the action
- revision notifications reserve no pending slot; closed bridges and request overload fail promptly
- new native and local writes keep outcome uncertainty after timeout or bridge closure without replay
- native draft and receipt reads retain read deadlines while actual pickers retain interactive deadlines

## packages/vscode/src/test/explorerAssistance.test.ts

The editor Assistance server, external suggestions and their session lifecycle were retired. The main composer reviews proposed context in the Workbench panel.

- role, purpose, format and native engine guidance plus About are available offline through the real help tools
- the server answers help offline with no process, socket or file effects
- unshipped screens are labeled and invalid requests are refused, never coerced

## packages/vscode/src/test/explorerAssistanceSessionProjection.test.ts

The editor Assistance server, external suggestions and their session lifecycle were retired. The main composer reviews proposed context in the Workbench panel.

- Assistance MCP preserves every present error detail from raw one-shot ToolResult serialization

## packages/vscode/src/test/explorerAssistanceTools.test.ts

The editor Assistance server, external suggestions and their session lifecycle were retired. The main composer reviews proposed context in the Workbench panel.

- template discovery is offline, paginated by exact bytes, and exposes the actual complete contracts
- strategy drafts reject unavailable operators consistently in schema, offline validation and host admission
- management and review validation identify the invalid field instead of reporting a count error
- direct adapter errors retain the same specific diagnostic as standalone MCP errors
- dry-run validation distinguishes offline schema checks from authoritative live conflicts and reserves nothing
- navigation accepts supported route-specific fields and cannot smuggle execution, paths or filters into another screen
- legacy Management navigation drafts retain their reviewed body and resolve to current tabs
- handoff tokens reveal exact shared text only, expire and revoke on revision, binding, trust and evidence changes
- the real bundled MCP server reaches its project window for validation, navigation, status and shared handoff
- template paging preserves the original serialized prospective budget at every boundary offline
- template paging never serializes a growing admitted array

## packages/vscode/src/test/explorerBackpressure.test.ts

The editor Assistance server, external suggestions and their session lifecycle were retired. The main composer reviews proposed context in the Workbench panel.

- Assistance bounds queued work and reports overload after draining accepted responses

## packages/vscode/src/test/explorerBoundaries.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- shared guided management bundles complete pure evidence workflows while refusing host controllers
- Explorer contract modules depend only on other contract modules
- bundle and source audits retain the same exact pure contracts including the error registry
- manual setup admits only its exact generated native DTO type import
- Explorer webview sources import only Preact, their own files and contracts
- Explorer Assistance sources never reach host, service or retrieval modules
- Built Explorer bundles contain no host implementation copies

## packages/vscode/src/test/explorerCombined.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- Inspector uses one explicit originating index and retains its full combined receipt
- failed combined native facts and Inspector retain the complete attempted response

## packages/vscode/src/test/explorerContracts.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- routes resolve default tabs, focus and reject anything outside the manifest
- every route has an availability and unknown keys are unsupported
- Manage Workspace Trust is a strict zero-argument host action
- webview messages require the exact declared fields
- library loads accept relative paths only; workspace and filesystem admission remain host-owned
- live help accepts bounded read-only selectors and About accepts fixed destinations only
- Explorer commands are fixed AIRK commands and management actions are not Explorer messages (U6, U97)

## packages/vscode/src/test/explorerControl.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- cached console rows become project summaries without inventing values
- connection state separates trust, version, acceptance and reachability
- control actions run through the shared console controller
- catalog policy read and resume retain the shared native controller owner
- removed-project browsing preserves active Explorer choices and excludes removed rows
- project summaries retain unavailable native semantic metadata

## packages/vscode/src/test/explorerEvidence.test.ts

The retired controller dispatched these evidence and inspection requests. The native publication-bound Workbench Evidence follow-ups, source verification, citation parsing and browser evidence-core cases cover the surviving operations.

- missing reviewed scope has actionable scope guidance even while the service is running
- Explorer evidence preserves read retryability separately from the native start outcome
- the session identifies as the Explorer and returns parsed payloads with publication tokens
- native references retain their nested publication and conflicting identities fail closed
- the evidence queue refuses overload without growing unbounded or losing accepted calls
- only explicit native retry hints repeat the same read; tool errors are classified
- at most three calls are outstanding and newer searches supersede older ones
- timeouts and closed sessions map to Explorer errors, and a closed session is reopened
- a project without a native service binding cannot open an evidence session
- native refusals retain the exact original MCP envelope and transport failures invent none
- native ingress materializes metadata once and preserves original encoded receipts for copies
- unresolvable metadata refuses derived evidence and retains the complete original reply without retry
- new native header template slots decode at ingress without altering raw metadata tables
- selection retry ${mode} binds original live authority and never restarts a submitted plan
- selection retry revalidates ${boundary} after the native requested delay
- initial read deadline expires while the native connection is being prepared
- selection retry retains the original arguments when a caller edits its input object
- the default evidence deadline admits a full 120-second operation plus delivery without resetting it

## packages/vscode/src/test/explorerHelp.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- every route has exactly one help topic and applicability follows the feature manifest
- offline help includes every native engine topic, four role journeys, indexing/format guidance and public About links
- the catalog build rejects unknown routes, unknown engine topics, links and stale planned text
- Workbench guide inherits its canonical published ID and its exact no-project section

## packages/vscode/src/test/explorerIndexingUi.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- Indexing tabs reach native management while retaining the catalog read view
- Search scope says it is not available only when the service lacks window-scope/1, keeping the native text in details
- Search scope failures show their own message and keep the code in details
- an out-of-date scope asks to reselect, and Clear releases it by applying nothing
- the Overview and Search headers show the active scope with Clear
- the read-only library reads pages through the session relay, continues with the native cursor and keeps every response
- index set rows link to Explorer management and opening a row reads detail, memberships, sources and policy only
- a failed library read shows its native code and is never an empty library
- the library reads only when ready and refreshes after Check again or window focus
- with no index the library and its links offer Create an index for this folder
- Search scope loads local index and set choices once without an association prerequisite
- real WorkspaceView keeps scope Apply ownership across project and evidence-epoch changes
- Search scope checkboxes apply explicit indexes and sets including an empty selection
- Search scope lists every index set and marks edited choices as unapplied
- U104 Apply follows the union: changed or automatic selections apply; outside and set-less indexes are listed, never refused
- U104 checking an index in no index set keeps Apply enabled and says Apply creates a set named after it
- U104 the automatic scope enables Apply unchanged; Save as index set sends the checked choice; Connect an agent opens Management › Agents
- U110 Management › Agents puts the task first: pick an agent, Connect, see its status; then the endpoint line with Copy and the scope note
- U110 Connect works without an applied scope; the page links to Search scope and reports endpoint and default failures
- U105 Search scope shows each index and set description as escaped text and edits it within 1 KiB
- Refresh choices is suggested only while it is enabled, and Dismiss only with loaded recommendations
- Index actions send the selected index and the exact job for retry and cancel
- Management › Usage reads the usage report of the selected index and renders it with the complete response
- U108 the search scope notes when the pending union exceeds the reported query concurrency; Apply and Save as index set still work
- Agents shows and copies native manual bytes, and typed automatic refusal opens manual setup

## packages/vscode/src/test/explorerInspect.test.ts

The retired controller dispatched these evidence and inspection requests. The native publication-bound Workbench Evidence follow-ups, source verification, citation parsing and browser evidence-core cases cover the surviving operations.

- Inspector preserves complete predecessor provenance for details and copies without inventing current readiness
- selected-file inspection creates a project-bound reference from one indexed record
- checking citations reports real statuses from the index and the saved files
- the retired changes messages are refused at the webview boundary
- Checker never converts tool failures to absence and rejects mixed publications

## packages/vscode/src/test/explorerLifecycle.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- Studio rejects delayed runs after edits/replacement/project switches and invalidates generated prompts
- dialog keyboard focus cycles and returns to its invoking control
- Planner refuses oversized/stale Studio instructions instead of truncating completion gates
- Inbox never changes a local draft on failed/expired admission or on a target revision race

## packages/vscode/src/test/explorerLiveStatus.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- Explorer actions send exactly these airkctl commands, each selecting the index with --service-project
- a command outcome keeps the parsed result, the error line and every channel, refused or not
- live Progress and Watch reads fill the console row: summaries, work progress and the overview facts show them
- a refused live read keeps its code beside the previous complete response and never invents an empty one
- progress is polled every 2 s while a job runs and the Explorer is visible; it stops when hidden or idle
- session status and job events are recorded as activity and refresh the live reads
- the header names running work, a pause and a missing index set; index unavailable stays for a native unavailable state
- consoleState builds rows from the live reads and this window events (vscode stubbed)
- the ninth selected index is monitored and every omitted or stale observation is explicit

## packages/vscode/src/test/explorerManagement.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- Management retains the entire multi-index clean-break observation and hides it after trust loss
- semantic cleanup and copy reports retain publication counts separately from attempt counters
- storage format and cleanup progress do not infer compatibility from application version
- finished repair plans report aggregate outcome even when the failed row is on another page
- storage inventory exhaustion explains the index-storage restriction
- service events retain the failed job and reason in displayed and copied details
- configured ingestion limits explain the restriction and preserve the native reason
- queued repair is distinct from a finished recovery sample
- queued maintenance gates identify a paused plan separately from project pause and reject foreign job gates
- copyable activity retains exact request identities and unknown progress without requesting native work
- recovery explains source waits and helper exhaustion while preserving pause and disconnected observations
- shared helper retry history does not obscure a healthy helper or text-only project
- queued preferences distinguish requested and saved settings and reject another job preference
- management rows mirror the console wording and keep unknown values unobserved
- enabled actions follow the console rules for lifecycle, trust and plan pages
- management exposes bounded traversal diagnostics and clears the current list on recovery
- storage observations preserve missing measurements, zero, quota reservations and per-project scope
- executable versions distinguish approved payloads from running health observations
- Management always names the extension version and reports the service version only from a connected health observation
- exhausted worker startup exposes the project restart beside a retained running job
- progress matches project, service, worker generation and job before being called current
- health separates pause, restart acceptance, terminal jobs, removed projects and source failures
- completed cleanup is distinguished from a captured preview and project history stays isolated
- idle semantic mode without published coverage offers complete setup and unavailable sources get recheck guidance
- in-service inference keeps identity, complete counters and failures without a process PID
- copied resource diagnostics keep the preset and concurrency and omit unrelated or removed resource data
- unavailable historical semantics are disclosed in health and complete copied details

## packages/vscode/src/test/explorerNoticesUi.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- notice dismissal waits for persistence and survives panel recreation with host preferences
- failed preference writes keep the notice visible and allow an explicit retry
- screen notices preserve exact content and project identity while ignoring navigation
- late dismissal outcomes belong to their original notice after its content changes

## packages/vscode/src/test/explorerPanelLifecycle.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- repeated Explorer opens reveal one panel, including after closing it
- successor CommonJS graphs close the previous Explorer owner before creating a replacement
- orphan cleanup coalesces opens and delivers queued navigation/state to the single new panel
- disposing during orphan cleanup prevents a late Explorer from reopening
- failed orphan cleanup reports failure and does not create duplicate Explorer tabs
- closing the exact editor tab clears a retained webview handle and permits reopening
- closing the owned editor group also clears a retained Explorer handle

## packages/vscode/src/test/explorerParity.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- former Service Console commands are retired to the admin pages; their Explorer routes still parse
- the Service Console view is gone: no view, setting, focus command or HTML renderer remains
- the split command set includes the reviewed lifecycle, Explorer, Workbench and management commands
- every command the Explorer may open is one the extension contributes and registers

## packages/vscode/src/test/explorerPlanner.test.ts

The retired Editor Studio, Planner and Answer actions opened or wrote files through the Explorer controller. Browser strategy codecs and main Workbench citation tests retain their respective coverage.

- Studio Save round trips all inputs without a picker and guards edits, names and ownership
- Studio Save checks redirected directories and authorization after collision review
- local plan and strategy imports start in .airk folders, are bounded and preserve the selected file
- workspace libraries browse nested files without creating folders and load each validated format
- plans are saved only through the dialog, inside the workspace, never over unsaved or unconfirmed files
- guarded plan saves reject redirected parents, hard links, changed files and revoked authorization
- denied stat and a concurrent creator cannot become permission to overwrite
- cited sources open beside the Explorer tab but in the main editor from the Workbench

## packages/vscode/src/test/explorerReview.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- without Git or a repository Review says so, and the test-path setting falls back when invalid

## packages/vscode/src/test/explorerSearchSession.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- a search survives tab consumers, keeps edited form/page and consumes incoming runs once
- search pages contain twenty results, and only a replacement result resets the page

## packages/vscode/src/test/explorerShell.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- sharing requires explicit confirmation and rechecks the draft revision after the modal
- management actions and UI-local completions retain their outcomes across evidence changes
- clearing evidence selection rejects late advice before storage while retaining the native management generation
- explicit scope and index-set operations acknowledge their own selection change through the actual panel
- the window search scope is read and applied through the host session path, and an absent capability is CAPABILITY_DISABLED
- a changed window search scope resets evidence, status and search state
- library reads retain native data and standalone Admin only launches from its fixed endpoint
- notice dismissal accepts only exact bounded UTF-8 keys
- notice dismissal persists across controllers and remains available without workspace trust
- rapid notice dismissals retain every key and failed persistence is reported without hiding the notice
- notice preferences validate stored keys and reject capacity exhaustion without evicting dismissals
- Explorer automatically observes native capabilities once per connected runtime without reconnecting
- an open Explorer automatically retries known read-only capability refusals and records the observed capabilities
- window-generation replacement fences a late capability retry even when the control identity stays the same
- capability retry timers stop while hidden, on disposal and after their bounded attempt budget
- capability observation never retries unknown outcomes, terminal codes or lookalike error text
- already complete current native owner does not start an automatic capability read
- retired window and control observations cannot satisfy a replacement native owner
- external missing malformed mismatched or unknown metadata cannot satisfy a waiting observer
- Recommendations copy and temporary scope use revalidate native scope and never mutate catalog or configuration
- advice result is delivered after an unrelated host snapshot during the read
- new advice requests invalidate copy and use even when the same response object is returned
- registered spec-change listener fences same-backing scoped identity even before an evidence client exists
- actual Explorer distinguishes Restricted Mode, revoked authority and native-off while trust review stays inert
- same-panel ready resends the complete retained catalog while scalar updates do not
- copy panel details uses cached metadata, rejects foreign projects and requires trust
- pending update is included in the view and reload dispatch is restricted to a pending update
- visible Explorer observations refresh readiness even when the publication token has not changed
- search results, drafts and page survive closing Explorer without workspace writes
- Max results per index is refused unless the search scope spans several indexes (U107)
- a search finishing after panel recreation restores results without replaying its old request ID
- the host restores the selected search page and resets it for a replacement query
- Inspector without a citation uses only the host-selected file in the selected project
- source context survives Explorer focus and stays isolated by project
- Help offers native context and general choices without retrieving evidence
- activity entry opens Workbench once per reveal, even without a service or trusted snapshot
- activity entry shows the old panel only on an opening failure and can retry
- a recreated activity view waits for the old launch and then opens its own Explorer
- status selection generations load the new project after a pending old request settles
- Expand uses exact hash/revision and bounded context rather than a range beyond EOF
- live help selectors and continuation call only airk_help and preserve its page metadata
- the panel shell uses a nonce CSP, no command URIs and only the out/ bundles
- the controller publishes state, loads published status and rejects invalid or unknown messages
- an untrusted window publishes no projects and never loads evidence
- the sidebar accepts only open and bounded search, escapes values and falls back to setup guidance
- search recipes are validated, kept per workspace, replaced by name and capped
- the Inbox reaches the webview as summaries; review, resolve and discard go through typed messages
- combined Inbox Apply prefills only the host-owned matching Workbench form and never runs a read
- Search posts one complete evidence session and a small correctly correlated acknowledgment
- Search native failure preserves busy/error delivery and a correlated failure without success acknowledgment
- an interrupted Search retains prior evidence and exposes a retryable failure until a new read succeeds
- Search clears old results and fences pending reads after a same-ID canonical record replacement
- superseded Search keeps one winning evidence delivery and independently correlated outcomes
- late Search cannot deliver evidence or success acknowledgment after project spec or trust scope changes
- U103 index actions reach the host with the selected index and return the complete outcome; retry and cancel need a job
- U104 Management › Agents and Save as index set reach their host hooks; their messages are strictly typed
- U105 description editing reaches its host hook; its messages are strictly typed
- U103 an index in no index set is never read through the binding route; the header names the cause
- R02 Explorer blocks ${state} automatic scope before search and status admission
- 13.9 a pre-resolved workspace default keeps a retryable Search through reconnect and re-resolution

## packages/vscode/src/test/explorerPlanFiles.test.ts

The editor no longer imports Explorer plan files. These cases exercised the retired parser and its draft format.

- “JSON import preserves complete plan state and provenance without executing anything” checked imported Explorer plan metadata.
- “AIRK Markdown reloads all task instructions and dependencies as explicitly unverified drafts” checked the retired Planner Markdown round trip.
- “ambiguous Markdown, contradictory dependencies, invalid JSON and oversized plans fail instead of clipping or guessing” checked refusals at the retired plan import boundary.

## packages/vscode/src/test/explorerStrategies.test.ts

Workbench workflow guides and Management recipes use the native read and record owners. [Management recipe tests](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/test/workbenchRecipeScope.test.ts)

- “the core pack has 25 versioned templates in 6 categories; exactly three are runnable and every other one says why” counted and validated the removed template pack.
- “validation refuses unknown fields and operators, forward edges, cycles, bad bindings, paths and budgets” checked the retired strategy language validator.
- “the prompt compiler is deterministic regardless of service result order” checked the removed Studio prompt compiler and its two text goldens.
- “plans validate dependencies, derive Blocked and Stale, render front matter and hand off one task” checked Planner dependency state, Markdown export and the old task handoff.
- “search recipes accept only the documented fields” parsed the old Explorer recipe schema. Current recipes use the native Management path.
- “evidence and schema limits measure serialized UTF-8 bytes, including escaping” checked clipping and file size limits in the removed strategy and plan formats.

## packages/vscode/src/test/explorerStrategyRunner.test.ts

The editor dispatcher and the browser Strategy pages no longer call the pure runner. Current browser Review checks publication identity and retains native replies through its own adapter. Native recipe and explicit saved-source checks have their own tests. [Browser Review reads](https://github.com/iokaio/airk/blob/v1.9.0/packages/admin/test/reviewRead.test.mjs), [Management recipes](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/test/workbenchRecipeScope.test.ts), [saved-source checks](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/test/sourceVerification.test.ts)

- JSON message fields accept bounded plain objects only
- “a runnable template pins one publication and is a verified snapshot only when every cited file matches” checked the retired template snapshot path.
- “a republish during the run fails closed: later steps are skipped and the run is partial” checked publication fencing between old runner steps.
- “live mismatches, budgets and unchecked files make the run partial with reasons” checked the runner's removed snapshot verdict.
- “Preview templates, missing parameters and unsafe scopes are refused before any call” checked admission to the removed template pack and runner.
- “a failing fan-out settles started siblings and stops admitting new items before finalizing” checked worker custody inside the retired strategy graph.
- “explicit saved-source checks bypass cached locations and never fall back to host hashing after native refusal” checked source verification in the removed runner adapter.
- “native source checks share remaining byte/time budgets and retain complete original replies” checked accounting and exports owned by the removed runner.
- “missing native receipt accounting stops further capture and dirty buffers remain uncertain” checked the runner's receipt gate and dirty-buffer snapshot status.

## packages/vscode/src/test/explorerSuggestions.test.ts

The editor Assistance server, external suggestions and their session lifecycle were retired. The main composer reviews proposed context in the Workbench panel.

- a valid search draft is admitted for review only: never accepted, applied or executed
- combined search drafts retain exact selectors and target the matching Workbench form
- proposal status reports admitted, current and acknowledged application revisions without claiming execution
- changing the window binding cannot retarget or apply a retained proposal
- the same idempotency key and body replays the proposal; a different body conflicts (AT-14)
- payload security: unknown fields, actions, paths, nesting, size and schema versions are refused (AT-17)
- strategy and plan drafts are validated exactly like Studio and Planner (AT-07, AT-09)
- binding, target revision, evidence and expiry are enforced (AT-13, AT-15, AT-16)
- rate, count and byte limits bound the Inbox; Discard all rejects every open draft
- Inbox cards collapse duplicates and cap what is shown, so a looping agent cannot bury other drafts
- appending suggested tasks renumbers them after the existing plan and keeps their dependencies
- strategy drafts may only carry the parameters their steps use
- review and management drafts only open a screen; management never runs an operation (AT-12)
- no draft path can reach a management action, a command or the shared console
- receipt projection formats dates once while status, target and TTL remain live
- status avoids resolved sorting below retention and preserves oldest eviction above it

## packages/vscode/src/test/explorerUpgradeUi.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- global error and permission notices use the same keys on all screens and do not replace their content

## packages/vscode/src/test/extensionUpdateLoader.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- automatic handoff disposes only the AIRK context, preserves its route and forwards the original API
- a closed Explorer stays closed after a same-version update
- failure to reopen Explorer does not roll back or leak an activated successor context
- disposal while successor activation waits closes its completed context without reopening Explorer

## packages/vscode/src/test/installedCompletion.test.ts

These cases exercised the secondary notebook, form decoder, display or export. Native metadata and publication checks remain in their owning tests. The main Evidence controller and native retained-result exporter own the surviving reads and exports.

- installed input catalog refuses dropped operations and changed supported field constraints
- installed full and selected UI copies preserve native future fields and explicitly selected origins

## packages/vscode/src/test/nativeMetadata.test.ts

These cases exercised the secondary notebook, form decoder, display or export. Native metadata and publication checks remain in their owning tests. The main Evidence controller and native retained-result exporter own the surviving reads and exports.

- Workbench display/cache/export adapter uses derived headers but retains raw templates, typed slots and receipt only in full original response

## packages/vscode/src/test/nativeOpenOrigins.test.ts

The retired controller dispatched these evidence and inspection requests. The native publication-bound Workbench Evidence follow-ups, source verification, citation parsing and browser evidence-core cases cover the surviving operations.

- EvidenceClient decodes projectless Open file_info while retaining exact raw metadata and unchanged request selectors

## packages/vscode/src/test/profileFamilies.test.ts

These cases exercised the secondary notebook, form decoder, display or export. Native metadata and publication checks remain in their owning tests. The main Evidence controller and native retained-result exporter own the surviving reads and exports.

- native-schema form keeps Default absent and explicit false/true typed
- flat native and historical nested details and full/selected exports preserve every family
- absent family report does not invent details or suppress other native metadata
- actual session save/load preserves opt-in draft and full report without rebuilding it
- Selected retained identity survives canonical flat and historical nested full/selected details and exports without legacy alias

## packages/vscode/src/test/searchExecutionPresentation.test.ts

These cases exercised the secondary notebook, form decoder, display or export. Native metadata and publication checks remain in their owning tests. The main Evidence controller and native retained-result exporter own the surviving reads and exports.

- search modes, execution limitations and indexed coverage survive details and all exports
- strict helper and required-verification refusals retain complete contextual metadata
- unknown execution metadata remains visible without inventing modes or helper health
- unavailable legacy semantic readiness and compatibility survive full and selected exports

## packages/vscode/src/test/sourceVerification.test.ts

These cases exercised the secondary notebook, form decoder, display or export. Native metadata and publication checks remain in their owning tests. The main Evidence controller and native retained-result exporter own the surviving reads and exports.

- selected exports rebind every association and preserve original failed-request uncertainty
- typed error receipts and per-step metadata survive structured details and form/session export
- actual response-wide combined verification receipts follow native member bindings into selected exports

## packages/vscode/src/test/viewMessageSplit.test.ts

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- every webview message type is classified exactly once
- side counts match the reviewed totals
- capabilities are reviewed flags available on the message side
- management messages never stay in the editor
- native management and read-pilot postMessage bridges belong only to the editor adapter

## packages/vscode/src/test/windowScope.test.ts

Assistance subscriptions and handoffs have no window consumer. Native grant restoration and explicit or transient scope changes remain covered by windowScope and windowScopeAgents.

- a scoped_read_unavailable read says the search scope is out of date with its native code
- assistance drafts are subscribed only with assistance/1, fed to the Inbox and acknowledged through their sequence
- a handoff is published through the window with only the reviewed text and its identity
- Recommendations and agent search drafts select their scope after reading the catalog at its current revision
- assistance generation retirement releases pending subscribe and fences old completions and acknowledgments

## packages/vscode/src/test/windowScopeAgents.test.ts

Assistance subscriptions and handoffs have no window consumer. Native grant restoration and explicit or transient scope changes remain covered by windowScope and windowScopeAgents.

- draft and recommended Search Apply preserve the saved default while Search scope Apply and Clear write it

## packages/vscode/src/test/workbench.test.ts

These cases exercised the secondary notebook, form decoder, display or export. Native metadata and publication checks remain in their owning tests. The main Evidence controller and native retained-result exporter own the surviving reads and exports.

- per-session form choices survive real storage before any query and old sessions load defaults
- form storage and messages validate bounds while retaining incomplete inert inputs
- Strategy saving preserves compatible inputs and refuses to weaken native ambiguity checks
- revision-bound literal symbol IDs cannot lose their publication through reuse or Strategy conversion
- Remember rejects unsafe IDs before writing and legacy shortcut loading cannot bypass that guard
- Workbench message boundary accepts bounded inert plans and refuses unrelated actions
- session retention, optimistic revisions and result privacy preserve unrelated future files
- result privacy controls reach saved excerpts in every project, not only the selected one
- session limits count UTF-8 and trim envelopes before old inputs
- exports keep citations, source locations and warnings, and use valid fences and JSON
- Workbench has separate identity and allowlist; execute requests are never replayed automatically
- save returns bounded recent summaries from its existing prune scan
- privacy opt-out and byte trimming clear failure payloads alongside successful evidence
- selected Markdown and JSON share the complete selected response including future fields
- Workbench rejects retired Gather Context messages

## packages/vscode/src/test/workbenchAgentFacts.test.ts

These cases exercised the secondary notebook, form decoder, display or export. Native metadata and publication checks remain in their owning tests. The main Evidence controller and native retained-result exporter own the surviving reads and exports.

- an agent fact becomes a turn with its exact request, the complete reply and a view stating the cut
- read again sends the recorded request; a tampered saved request is refused before any call
- tracked sessions are one read of airkctl agents sessions with the complete outcome as the reply, and no tool call
- a refused read keeps the native refusal; an invalid input adds no turn; a late reply never crosses the window authority fence

## packages/vscode/src/test/workbenchClientLifetime.test.ts

These cases exercised the secondary notebook, form decoder, display or export. Native metadata and publication checks remain in their owning tests. The main Evidence controller and native retained-result exporter own the surviving reads and exports.

- Workbench uses the exact Window grant for the read label and file list of a different history project
- Workbench marks an active file outside the Window grant without relabeling the read
- Workbench replaces the read scope on grant change and discards the old active-file observation
- Workbench follows a replaced grant from its transient Window history
- Workbench discloses a stale Window scope after discarding its old file observation
- Workbench retries an inconclusive active-file observation for the same file and grant
- changing a workspace route or its default invalidates legacy Workbench status
- Workbench scope review opens Management while index setup keeps its Explorer entry
- host draft updates are session-fenced, inert, coalesced and cannot be rolled back by queued result saves
- actual host rerun rejects exact symbol IDs before dropping publication or submitting another read
- stored literal-ID form inputs need an original publication before host Prepare or Run
- actual host rerun refreshes ordinary selectors and retains durable keys without mutating saved inputs
- returning to the retained Workbench reconciles hidden results without recreating its document or client
- New and Clear keep one exact client while held old query and first status cannot attach to the new transcript
- a held remembered shortcut cannot label a New transcript or submit its old request
- Clear on the same project keeps its exact client and still probes status for the new transcript
- a late session list cannot restore a superseded project or repeat its early status
- a rejected old list is ignored after supersession without repeating its early status
- accepted Clear drains its original deletion after save/remove waits without restoring an old selection
- delayed old empty-save list cannot replace a New transcript recent projection
- Clear confirmation cannot delete after the transcript or selected project is superseded
- hidden provider retains unrelated specs but synchronously closes changed selected specs, trust and native opt-out
- selected spec replacement during a held list disposes and fences its already-started status
- selected readiness resolves while history remains held and starts exactly one status request
- view and provider disposal close once and discard a held status; new results retain full export values
- native opt-out closes native admission while local export and Clear remain available
- actual provider status/save messages omit retained bodies and replay through the real webview consumer exactly
- history loading cannot restore an old transcript across either save-queue or load waits
- accepted history deletion keeps its exact project and cannot reset a superseding transcript
- history load errors remain visible only to the transcript that requested them
- live host publication relations preserve separately observed status and immutable query evidence
- saved and forked turns lack authority; changing a live launcher never fabricates publication age
- explicit held status replies remain fenced across same-project launcher replacement
- error-only turns retain canonical native refusals in full copies and actual export handlers
- actual Workbench host verifies shared capability display while durable/native copies retain exact references
- actual evidence failure through Workbench and durable privacy paths never saves native details as guidance
- actual host forwards opt-in and preserves flat native and historical nested reports
- default Workbench project invalidates implicit window authority without changing the project spec

## packages/vscode/src/test/workbenchDisplay.test.ts

These cases exercised the secondary notebook, form decoder, display or export. Native metadata and publication checks remain in their owning tests. The main Evidence controller and native retained-result exporter own the surviving reads and exports.

- display projection reuses exact results, invalidates envelope replacement and evicts beyond bounded ownership
- actual webview update consumer retains exact bodies/cursors and rejects cross-session scalar completion
- materialized compact evidence keeps original locations and self-contained bindings in cards and exports

## packages/vscode/src/test/workbenchFormDraftHost.test.ts

These cases exercised the secondary notebook, form decoder, display or export. Native metadata and publication checks remain in their owning tests. The main Evidence controller and native retained-result exporter own the surviving reads and exports.

- host saves local form choices per operator and resets only the active tool values
- host ignores stale project, session, epoch and revision messages without query execution
- New, Clear and Fork start with default form preferences; history restores its own choices
- session persistence off retains local choices without touching storage or native clients
- same-session history loading retires old UI edits before asynchronous storage completes
- webview rejects stale scalar acknowledgements and full snapshots without leaking preferences into new sessions
- actual Workbench host keeps encoded native metadata raw while presenting verified per-member headers

## packages/vscode/src/test/workbenchMcpOptimizations.test.ts

These cases exercised the secondary notebook, form decoder, display or export. Native metadata and publication checks remain in their owning tests. The main Evidence controller and native retained-result exporter own the surviving reads and exports.

- change selector forms preserve typed JSON arrays and reject malformed input
- full Markdown exports retain every native field even when evidence cards are present
- native forms keep optional booleans and enums typed without injecting defaults
- invalid native field values fail before crossing the host boundary
- native nullable enum definitions and booleans are exposed by the actual form helpers
- reply detail uses an optional enum and survives plans and full exports
- typed discovery options survive Workbench run-message validation
- continuation discovers flattened fact and nested reference pages
- Markdown keeps count precision, file summaries and qualified targets beside evidence
- discovery display preserves unknown totals and bounds summaries without changing native results
- explicit discovery follow-up accepts only retained targets and exact definition pointers
- native catalog lengths permit opaque cursors while rejecting overlong languages
- empty resumable pages disclose required bytes while terminal omissions do not invent continuation
- terminal truncated reference metadata remains explicit in Markdown and native JSON
- exact candidate counts retain unknown whole-query and token-boundary coverage even at zero
- fragment results retain qualified unit and partial coverage without inventing a next page
- selected exports retain only their source uncertainty and omit unrelated metadata and counts
- scope observations survive selected copy when only the native root envelope carries them
- bounded inert guidance survives structured details and complete and selected exports

## packages/vscode/src/test/workbenchOpenSelection.test.ts

These cases exercised the secondary notebook, form decoder, display or export. Native metadata and publication checks remain in their owning tests. The main Evidence controller and native retained-result exporter own the surviving reads and exports.

- an explicit selection sends --index/--set through the session invoke; the default paths are unchanged
- stored workspace defaults send the same Open selector from Explorer and Workbench
- explicit selections are validated before they are sent
- R02 per-call admission refuses checking and failed automatic routes without sending a fallback read
- "Max results per index" follows limit only when the catalog declares combined_controls.limit_per_index
- Explorer search sends limit_per_index only for a search scope spanning several indexes
- the Workbench reads a named selection as its own entry with complete results, copies and exports
- exports and Markdown keep the explicit selection beside the complete result

## packages/vscode/src/test/workbenchSourceOpenFence.test.ts

The retired Editor Studio, Planner and Answer actions opened or wrote files through the Explorer controller. Browser strategy codecs and main Workbench citation tests retain their respective coverage.

- answer source Open rechecks host authority after asynchronous source path resolution before editor effects

## scripts/tests/check-explorer-hot-update.test.cjs

The case asserted the retired Explorer controller, view, messages, routes or embedded presentation. The preserve inventory identifies the canonical Workbench, Management or browser owner for each reachable feature.

- actual hot update qualification rejects restart, duplicate panels, wrong assets, lost route or lost dismissal

## scripts/tests/check-vsix-upgrade-editor.test.cjs

The pre-split installed probes required a native runtime inside each VSIX or an unbuilt editor test entry point. The isolated extension driver owns service health, exact cited source, folder-free Help, singleton Activity Bar launch, and multi-root Management checks. The final installed gate authenticates the separate native installer. Upgrade from 1.8.7 was retired by the owner.

- old recovery must reproduce authenticated copied-main invalid Info.plist defect
- safe read retries share one elapsed deadline and never renew a late request budget
- importing qualification is inert; public historical checksum is pinned
- recovery accepts only fresh typed old-runtime activation failure, never text or a timeout
- between-phase public setting gate preserves exact install and unrelated settings
- transport teardown waits for real owned OS exit, including bounded forced termination
- native JSON subprocess byte/deadline failures retain observed OS exit receipts
- MCP full contract rejects errors and divergent text/structured data
- original citation must retain both path and exact source hash
- only complete public Stop with current authenticated runtime/namespace qualifies cleanup
- modern upgrade provider snapshot preserves full native authority and freezes actual header without persisting bearer
- actual provider capture refuses crossed native authority, credential, URL, and retired stdio shape

## scripts/tests/editor-ui.test.cjs

These cases drove retired notebook and Explorer DOM controls. The isolated driver now operates the main Workbench and Management. CDP target ownership, deadlines, failure diagnostics and single dispatch remain covered here.

- cached CDP client observes each current action deadline after the first action expires
- Search scope waits for the native apply and its subsequent complete choices
- cleared scope accepts the canonical active empty choice and rejects retained authority
- Apply dispatches once and observes exact public receipts with canonical full worker/provider validators
- immediate Apply success retains the actual response and performs no receipt reads
- Apply refuses generic and crossed unknown before any receipt observation
- Apply receipt observations reject missing, expired, crossed, regressed, or incomplete native proofs
- accepted Apply shared deadline, request and evidence budgets fail without mutation replay
- Apply transport uncertainty and expired preconditions never trigger another dispatch
- full initial catalog snapshot is charged before cloning or recording accepted Apply evidence
- historical setup driver labels preserve exact reviewed locations without submitting
- missing later field causes no earlier write, not partial fill or a submit
- old label and duplicate labels refuse without writes
- readonly readback catches lost exact values before a separate submit
- Apply waits for the exact current review receipt, preserving nonce/digest/fence binding
- current checkbox selection sets every row exactly before a separate Apply dispatch
- ambiguous, absent or disabled checkbox groups refuse before any field changes
- checkbox booleans retain type and change event; invalid input types refuse
- historical usage driver chooses exact native combined Index before observing report
- invalid usage selection refuses before any UI action
- unknown usage picker outcome is not replayed or replaced with report observation
- usage report failure preserves exact error without reopening or choosing again

## scripts/tests/native-editor-failure.test.cjs

The pre-split installed probes required a native runtime inside each VSIX or an unbuilt editor test entry point. The isolated extension driver owns service health, exact cited source, folder-free Help, singleton Activity Bar launch, and multi-root Management checks. The final installed gate authenticates the separate native installer. Upgrade from 1.8.7 was retired by the owner.

- actual installed driver stops its owned native fixture ${boundary}
- successful client leaves the ordinary final Stop owner in control
- failed client publishes exactly the real one-dispatch Stop receipt and rethrows
- failed ${phase} is retained without replay or a manufactured receipt
- retention failure keeps both the original error and evidence failure
- actual failure owner persists intent then one canonical Stop and the complete separate receipt
- failure owner refuses crossed ${field} before any Stop
- uncertain Stop keeps original intent/error and never dispatches again (${mode})
- crossed returned native request is retained verbatim without publishing completion
- an existing exclusive intent refuses mutation instead of overwriting prior uncertain evidence
- actual receipt publication failure retains the complete native response without replay
- actual evidence retention failure reports both failures and preserves the original intent
- complete actual UI Stop proof is reused for disposal with zero mutation
- crossed existing UI proof refuses a replacement Stop
- actual driver both consumes and freezes its failure owner and retains normal cleanup semantics
- actual driver preserves the complete existing consumed-input roster when adding failure disposal
- bounded native adapter preserves raw failed output without accepting JSON or retrying (${code})
- actual failure driver passes closure and exact fixture to real disposal boundary (${editorsClosed})

## scripts/tests/native-editor-idle.test.cjs

The pre-split installed probes required a native runtime inside each VSIX or an unbuilt editor test entry point. The isolated extension driver owns service health, exact cited source, folder-free Help, singleton Activity Bar launch, and multi-root Management checks. The final installed gate authenticates the separate native installer. Upgrade from 1.8.7 was retired by the owner.

- repeated idle observations retain distinct evidence across requests, indexes and windows
- real public Health DTO qualifies identity without inventing mutation admission
- idle requires explicit complete queue and a succeeded current native work observation
- crossed worker/backing, absent completeness, and failed/canceled work never qualify
- later idle may opt into canonical maintenance kinds without qualifying initial indexing
- later idle mode is explicit in the waiter and retains its actual maintenance observation
- precondition polls only read observations, retains every complete sample, then permits one caller review
- paused/pending work exhausts bounded reads without a policy retry or cancellation
- initial index-work proof observed earlier in the same wait survives automatic maintenance replacing the latest observation

## scripts/tests/native-editor-workbench-render.test.cjs

The pre-split installed probes required a native runtime inside each VSIX or an unbuilt editor test entry point. The isolated extension driver owns service health, exact cited source, folder-free Help, singleton Activity Bar launch, and multi-root Management checks. The final installed gate authenticates the separate native installer. Upgrade from 1.8.7 was retired by the owner.

- audited form selectors/catalog and setters execute against actual generated ToolForm fields
- actual generated DOM catalog passes the compiled installed journey catalog assertion for every field kind
- actual Turn output buttons retain full envelope and separate subset-copy messages from full exports
- actual session Settings controls send whole-session copy/export messages without a subset
- actual selected-card click handlers must render selected copy state before the helper accepts it

## scripts/tests/native-editor-workbench.test.cjs

The pre-split installed probes required a native runtime inside each VSIX or an unbuilt editor test entry point. The isolated extension driver owns service health, exact cited source, folder-free Help, singleton Activity Bar launch, and multi-root Management checks. The final installed gate authenticates the separate native installer. Upgrade from 1.8.7 was retired by the owner.

- actual field expressions set exact accessible inputs and enum values without a submit
- duplicate accessible labels fail before any field mutation
- rendered operation catalog retains full field constraints and default enum option
- Workbench read submits one Run form and retains raw complete response/catalog
- unknown Run dispatch is never replayed
- rendered native error and superseded turn fail instead of adopting another response
- actual native refusal frame is retained before the rendered Workbench error propagates
- actual editor UI wires Workbench refusal capture to its existing bounded diagnostic owner
- complete copies use session controls and selected copies use exactly one selected card
- actual Workbench source still contains the audited accessible DOM controls

## scripts/tests/test_package_extension.py

The package no longer carries secondary webviews, embedded browser Admin, the UI pilot or Assistance. The packaging tests check the release module and Help bundle inventories.

- test_listing_product_screenshots_are_explicit_bounded_public_assets
- test_ui_pilot_runtime_requires_current_source_and_no_extra_loader
- test_ui_pilot_runtime_missing_refuses_before_any_staging


## packages/vscode/src/test/workbenchSearch.test.ts

The empty-workspace test now names its observed behavior explicitly. It checks routing from the main Workbench to Workbench Help. Compiled-panel and browser cases exercise guide selection.

- Workbench Help opens the frozen guide with an empty editor workspace
