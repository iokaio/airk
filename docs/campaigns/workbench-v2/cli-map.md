# AIRK CLI cutover map

[Decisions 31, 32 and 34](decisions.md) of 3 December 2026 set the command layout and the first-release CLI contract. The renamed `airk` uses top-level commands for project reads and management. Bare `airk workbench` and `airk workbench --console` open the terminal console. It follows the terminal background. Set `AIRK_WORKBENCH_THEME=light` or `AIRK_WORKBENCH_THEME=dark` to choose a palette, or set `NO_COLOR` for monochrome output. `airk workbench --web` launches the browser. Workbench also keeps `clients`, `preview`, `send` and the coordinator's agent commands. The executable and artifact cutover remains in the [rename plan](rename-plan.md).

The old command tree is frozen at `tylerje/wb-integ` commit `3dfb69cb522c7f24c82f078585493bab1a644a4a`. The inventory includes the root, 190 visible command paths, two parser aliases and one hidden command. The tables describe the proposed implementation. Parser flags such as `-h/--help` and `-V/--version` and positional choices such as `watch on` are covered with their parent commands. [Generated CLI reference](../../cli-reference.md) · [Client parser](../../../crates/airkctl/src/cli.rs) · [Workbench parser](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench.rs)

## Scope

- Reserve `--project <prj_…>` for a catalog project ID across the client. `--service-project <BINDING>` carries a native registration binding. Agent setup commands use `--project-folder <PATH>` for a configuration folder. Resolve project-aware commands through the explicit catalog project, the admitted editor selection, or the project owning the current folder or explicit `--root`. Require an explicit catalog project when folder resolution is ambiguous.
- Resolve IDs, registration bindings and admitted editor grants with the native selection owner. If more than one is present, verify that the registration identifies a backing index admitted by the selected project and that the request stays within the editor's admitted project, indexes and roots. Refuse conflicting or unprovable selections with the typed selection error before dispatching the requested operation. Preserve live-grant, namespace and revision checks. An explicit flag cannot override an admitted editor selection or broaden its authority.
- `parse` currently accepts an opaque `ProjectBinding` through its local `--project` alias. Remove that alias and retarget binding inputs to the existing `--service-project`. Use `parse --project <prj_…>` for a catalog selection. Route both through the selection check above. Keep the request file or stdin, plan-only default and explicit `--execute`. Parse argument · [Legacy binding check](../../../crates/airkctl/src/cli.rs)
- With no `--index`, a project read uses that project's admitted index members and source roots through the canonical selection and combined-read owners. `--index <idx_…|name>` narrows that selection to admitted project members. Preserve repeatable selection where the operation supports it. An outside or ambiguous index gets a typed refusal. Narrowing to one index cannot grant extra source roots. Apply `--set` and `--workspace` through their native resolution where supported and reject conflicting selectors. The generic `tools call` retains its existing Open and workspace-default path for callers deliberately using that API.
- Use the project selection for the existing evidence commands, including files, code facts, tests, imports and references. For a file or symbol found in several members, preserve the native disambiguation and origin. Bind member and root narrowing before the call reaches the native owner. Preserve capabilities, revision, availability, provenance and continuations from that same selection. Native subset controls such as `index_ids` stay subject to the combined owner's validation. A single backing index still uses the resulting project authority.
- `index status` reads publication and coverage. `index pause` and `index resume` require one admitted backing index in the first release. With a multi-index selection, return a typed refusal asking for `--index` and leave every member unchanged. Queue and watch keep their native ownership. Where watch requires one registration, use the existing single-target policy. First indexing still requires the explicit reviewed action.
- `records list` takes or derives a catalog project ID. A cross-index listing returns a typed refusal asking for `--index` in the first release. `records show`, `records trace` and `records read` keep the retained record's index custody and bound cursors. Where the native read requires one backing index, require `--index` when several indexes remain. Keep private owner disclosure and pagination. Service lifecycle, global settings, scoring and Help before setup retain their service or owner scope.

The baseline has different routes for legacy M3 registration selection, W4 window selection and explicit Open reads. Route the new project invocation to the existing authoritative project/combined operation and retain each transport's grant checks. Any required wire or persisted-format change goes through its native contract owner. [Client routing](../../../crates/airkctl/src/cli.rs) · [Native selection](../../../crates/airk-service/src/service_runtime/tools_call.rs) · [M3 contract](../../../crates/airk-core/src/service.rs)

## Command map

**Stays** means the same command tail and owner under the new executable. **Merges** means one public route with the inputs and outcomes described below. **Renames** moves a command or launch mode. **Retires spelling** drops an alias and retains its operation. Empty notes keep the current options and scope. The executable itself still requires a command. The console default applies to `airk workbench`.

### Case verification

| Previous path | First-release path | Change | Notes |
| --- | --- | --- | --- |
| — | `case run` | Adds | Foreground native case witness. Runs one exact executable with the reviewed fixture and checks the fresh Manuscript DOCX. |
| — | `case show <run-id>` | Adds | Read-only lookup of one retained, scoped case receipt. |

### General commands and evidence

| After `airkctl` | After `airk` | Change | Scope, owner or option change |
| --- | --- | --- | --- |
| `(bare executable)` | `(bare executable)` | Renames | `airk` is the client. `airksvc` is the separate service executable. |
| `code-facts` | `code-facts` | Stays |  |
| `configure` | `configure` | Stays | Guarded project draft from file or stdin. Separate from global settings CAS. |
| `context` | `context` | Stays |  |
| `facts` | `facts` | Stays |  |
| `feedback` | `feedback` | Stays |  |
| `files` | `files` | Stays |  |
| `find` | `find` | Merges | Keep query, kind, path, limit and detail. |
| New in decision 64 | `read-document` | Adds | Read one indexed document. Keep section, page, sheet, cell range, phrase, document index, detail and continuation. |
| `folders` | `folders` | Stays | Owner-side folder browser with cursor and path checks. |
| `hook` | `hook` | Stays | Keep silent adapter ABI. Generate the verified new client path. |
| `imports` | `imports` | Stays |  |
| `index` | `index` | Stays | Bare `index` explicitly queues indexing. Add the status and control children below. Full rebuild requires the reviewed maintenance path. |
| `info` | `info` | Stays |  |
| `init` | `init` | Stays | Acknowledge an existing reviewed mapping. Keep explicit setup for new indexes. |
| `inspect` | `inspect` | Stays |  |
| `map` | `map` | Stays |  |
| `model-catalog` | `model-catalog` | Stays |  |
| `open` | `open` | Merges | One Admin launcher with `--path` or the old Admin page selectors. |
| `outline` | `outline` | Stays |  |
| `parse` | `parse` | Stays | Replace the local binding alias with `--service-project <BINDING>`. `--project <prj_…>` selects a catalog project. |
| `pause` | `index pause` | Merges | One native project pause route. |
| `progress` | `progress` | Stays | Typed live scheduler progress. `index status` reads publication status. |
| `projects` | `projects` | Stays | Native registration inventory. `project` describes a catalog project. |
| `read` | `read` | Stays |  |
| `refs` | `refs` | Stays |  |
| `related` | `related` | Merges | Keep target/change, purpose, deadline and detail. |
| `relationships` | `relationships` | Stays |  |
| `resume` | `index resume` | Merges | One native project resume route. |
| `rotate` | `rotate` | Stays |  |
| `search` | `search` | Merges | Keep old typed search options and full native JSON input. |
| `session` | `session` | Stays | I2 framed stdin/stdout, window label and owner watch. |
| `settings` | `settings project <VIEW>` | Renames | Keep the seven project views and `--validate-file`. Global settings use `settings show`. |
| `setup-model` | `setup-model` | Stays |  |
| `status` | `index status` | Merges | Project publication, coverage and freshness. Service status stays under `service`. |
| `symbol` | `symbol` | Stays |  |
| `tests` | `tests` | Stays |  |
| `version` | `version` | Stays | Keep the client/installation contract document. Render the new executable name in human text. |
| `watch` | `index watch` | Merges | Keep `on`, `off` and `status`. |
| `rotate-token` | `rotate` | Retires spelling | Parser alias. Token rotation stays on the native owner route. |

### Tools, configuration and catalog

| After `airkctl` | After `airk` | Change | Scope, owner or option change |
| --- | --- | --- | --- |
| `admin` | `admin` | Stays |  |
| `admin open` | `open` | Merges | Keep `--page` and project bookmark arguments. Translate `--runtime-dir` to `--service-runtime-dir`. |
| `admin url` | `admin url` | Stays | Print the verified bookmark, with no browser launch. |
| `agents` | `agents` | Stays |  |
| `agents connect` | `agents connect` | Stays | Rename `--airkctl` to `--client-executable` for an explicit verified client path. Use `--project-folder` for a configuration folder. |
| `agents endpoint` | `agents endpoint` | Stays |  |
| `agents hooks` | `agents hooks` | Stays |  |
| `agents list` | `agents list` | Stays | Use repeatable `--project-folder` for configuration folders. |
| `agents manual` | `agents manual` | Stays | Use `--project-folder` for a configuration folder. |
| `agents record-disclosure` | `records settings disclosure` | Merges | Same policy operation. Keep old tri-state read/on/off semantics. |
| `agents remove` | `agents remove` | Stays | Use repeatable `--project-folder` for configuration folders. |
| `agents repair` | `agents repair` | Stays | Rename `--airkctl` to `--client-executable` for the same role. Use repeatable `--project-folder` for configuration folders. |
| `agents sessions` | `agents sessions` | Stays |  |
| `agents settings` | `settings show` | Merges | Global owner document. Translate `--runtime-dir` to `--service-runtime-dir`. |
| `agents settings-apply` | `settings apply` | Renames | Keep bounded typed stdin, expected revision and native owner authorization. |
| `agents silence` | `agents silence` | Stays |  |
| `explorer` | `explorer` | Stays |  |
| `explorer draft-plan` | `explorer draft-plan` | Stays |  |
| `explorer draft-search` | `explorer draft-search` | Stays |  |
| `explorer draft-strategy` | `explorer draft-strategy` | Stays |  |
| `explorer get-handoff` | `explorer get-handoff` | Stays |  |
| `explorer get-template` | `explorer get-template` | Stays |  |
| `explorer list-templates` | `explorer list-templates` | Stays |  |
| `explorer proposal-status` | `explorer proposal-status` | Stays |  |
| `explorer suggest-view` | `explorer suggest-view` | Stays |  |
| `explorer validate-draft` | `explorer validate-draft` | Stays |  |
| `jobs` | `jobs` | Stays |  |
| `jobs cancel` | `jobs cancel` | Stays |  |
| `jobs get` | `jobs get` | Stays |  |
| `jobs retry` | `jobs retry` | Stays |  |
| `library` | `library` | Stays |  |
| `library change` | `library change` | Stays |  |
| `library describe` | `library describe` | Stays |  |
| `library list` | `library list` | Stays |  |
| `library rename` | `library rename` | Stays |  |
| `library retire` | `library retire` | Stays |  |
| `library set-create` | `library set-create` | Stays |  |
| `library set-delete` | `library set-delete` | Stays |  |
| `library set-rename` | `library set-rename` | Stays |  |
| `library setup` | `library setup` | Stays |  |
| `library setup-apply` | `library setup-apply` | Stays |  |
| `library show` | `library show` | Stays |  |
| `scope` | `scope` | Stays |  |
| `scope default` | `scope default` | Stays | Owner setting for agents’ workspace defaults. Separate from the CLI's current project. |
| `scope defaults` | `scope defaults` | Stays |  |
| `tools` | `tools` | Stays |  |
| `tools call` | `tools call` | Stays | Keep the generic envelope and existing explicit Open selector semantics. |
| `tools help` | `tools help` | Stays | Tool schema and argument template. Use `--output json` for JSON. AIRK Help topics use `help`. |
| `tools list` | `tools list` | Stays | Use `--output json` to request the complete schema catalog. |
| `tools shell` | `tools shell` | Stays | Generic MCP tool console. The Workbench console is `workbench`. |
| `usage` | `usage` | Stays |  |
| `usage calibrate` | `usage calibrate` | Stays |  |
| `usage clear` | `usage clear` | Stays |  |
| `usage configure` | `usage configure` | Stays |  |
| `usage feedback` | `usage feedback` | Stays |  |
| `usage import` | `usage import` | Stays |  |
| `usage policy` | `usage policy` | Stays |  |
| `usage report` | `usage report` | Stays |  |
| `usage set` | `usage configure` | Retires spelling | Parser alias. The configure operation and `--mode` survive. |

### Service management

| After `airkctl` | After `airk` | Change | Scope, owner or option change |
| --- | --- | --- | --- |
| `service` | `service` | Stays |  |
| `service abandon-lifecycle` | `service abandon-lifecycle` | Stays |  |
| `service health` | `service health` | Stays |  |
| `service inventory` | `service inventory` | Stays |  |
| `service login` | `service login` | Stays |  |
| `service logs` | `service logs` | Stays |  |
| `service prepare-configuration` | `service prepare-configuration` | Stays | Build the typed request from stdin and use `--service-project` for the registration. `requests prepare-configuration` durably records a nonce. |
| `service prepare-registration` | `service prepare-registration` | Stays |  |
| `service prepare-storage` | `service prepare-storage` | Stays | Use `--service-project` for the required registration. |
| `service purge` | `service purge` | Stays | Exact plan digest and confirmation bind the cache or logs purge. |
| `service purge-plan` | `service purge-plan` | Stays |  |
| `service record-error` | `service record-error` | Stays |  |
| `service register` | `service register` | Stays |  |
| `service requests` | `service requests` | Stays |  |
| `service requests forget` | `service requests forget` | Stays |  |
| `service requests list` | `service requests list` | Stays |  |
| `service requests prepare` | `service requests prepare` | Stays | Use `--service-project` for the required registration. |
| `service requests prepare-configuration` | `service requests prepare-configuration` | Stays | Use `--service-project` and `--file` to prepare the saved request. Print the nonce without submitting. |
| `service requests retry` | `service requests retry` | Stays |  |
| `service restart` | `service restart` | Stays |  |
| `service rpc` | `service rpc` | Stays |  |
| `service setup` | `service setup` | Stays | Portable placement and original-operation recovery stay service-owned. |
| `service setup-receipt` | `service setup-receipt` | Stays |  |
| `service shutdown` | `service shutdown` | Stays |  |
| `service start` | `service start` | Stays |  |
| `service status` | `service status` | Merges | Keep `--runtime-dir` and lifecycle outcome. See the Workbench counterpart. |
| `service stop` | `service stop` | Stays |  |
| `service uninstall` | `service uninstall` | Stays | Keep original owned teardown, consent and `--purge-indexes`. |

### Workbench

| After `airkctl` | After `airk` | Change | Scope, owner or option change |
| --- | --- | --- | --- |
| `workbench` | `workbench` | Stays | Bare command and `--console` open the console and take the former `chat` options. |
| `workbench agent` | `workbench agent` | Stays | Coordinator child ABI. |
| `workbench agent list` | `workbench agent list` | Stays | Keep typed reply and actual child inventory. |
| `workbench agent read` | `workbench agent read` | Stays | Keep child ID, cursor and gap reporting. |
| `workbench agent send` | `workbench agent send` | Stays | Keep message ID and stdin. This is a child message. |
| `workbench agent start` | `workbench agent start` | Stays | Keep adapter, child request ID and stdin. |
| `workbench agent stop` | `workbench agent stop` | Stays | Keep child ID and stop confirmation. |
| `workbench agent wait` | `workbench agent wait` | Stays | Keep child ID, deadline and cursor. |
| `workbench brief` | `records show brief` | Merges | The old group had only `open`. |
| `workbench brief open` | `records show brief <ID>` | Merges | Keep detail view, byte/page bounds and retained locators. |
| `workbench chat` | `workbench` or `workbench --console` | Renames | Preserve `--plain`, prompt binding, edit mode, history and explicit send controls. |
| `workbench clients` | `workbench clients` | Stays | Adapter availability, sign-in and edit modes. |
| `workbench decision` | `records show decision` | Merges | The old group had only `open`. |
| `workbench decision open` | `records show decision <ID>` | Merges | Keep detail view, byte/page bounds and retained locators. |
| `workbench evidence` | `records show selected-evidence` | Merges | The old group had only `open`. |
| `workbench evidence open` | `records show selected-evidence <ID>` | Merges | Keep detail view, byte/page bounds and retained locators. |
| `workbench find` | `find` | Merges | `airk_find_code`. Full result and project scope. |
| `workbench help` | `help` | Renames | `airk_help` topic, question or command reference. Works before project setup. |
| `workbench index` | `index` | Merges | Add the four status and control children to the top-level index family. |
| `workbench index pause` | `index pause` | Merges | Shares the existing `Pause { paused: true }` route. |
| `workbench index resume` | `index resume` | Merges | Shares the existing `Pause { paused: false }` route. |
| `workbench index status` | `index status` | Merges | `airk_status`. Preserve raw argument input and full native coverage. |
| `workbench index watch` | `index watch` | Merges | Shares the `Watch` and `ConfigureWatch` routes. |
| `workbench note` | `records show review-note` | Merges | The old group had only `open`. |
| `workbench note open` | `records show review-note <ID>` | Merges | Keep detail view, byte/page bounds and retained locators. |
| `workbench open` | `workbench --web [--project <ID>]` | Renames | Browser launch. The old framed pipe branch becomes private `workbench owner-stdio`. |
| `workbench preview` | `workbench preview` | Stays | Keep exact UTF-8 prompt input, `--draft`, bound inputs and local preview. |
| `workbench project` | `project [ID]` | Renames | Explicit catalog project ID or resolved current project. Preserve `project.describe`. |
| `workbench read-work` | `records read` | Renames | Keep raw `read_work` arguments and native response. See [record scope](#scope). |
| `workbench record` | `records` | Renames | Record reads and the private owner entry. |
| `workbench record list` | `records list` | Renames | Keep project, classes, retention, limits and cursor. Refuse cross-index listing with typed `--index` guidance. |
| `workbench record show` | `records show <CLASS> <ID>` | Merges | One `read_work` detail command for all record classes. |
| `workbench record trace` | `records trace` | Renames | Keep detail class, reference page, byte cap and cursor. |
| `workbench records` | `records` | Merges | One family owns record reads, policy and the private owner entry. |
| `workbench records owner` | `records owner` | Renames | Keep private one-shot typed JSON stdin and the owner control operation. |
| `workbench records settings` | `records settings` | Renames | Select `set` or `disclosure`. The former bare settings view moves to `settings show`. |
| `workbench records settings disclosure` | `records settings disclosure` | Merges | Keep owner-only read/change, `--full-text` and the enable warning. |
| `workbench records settings set` | `records settings set` | Renames | Keep revision, class, capture and retention. |
| `workbench records settings show` | `settings show` | Merges | Same global revisioned document. |
| `workbench related` | `related` | Merges | `airk_related_code`. Full result and project scope. |
| `workbench scoring` | `scoring` | Renames | Workbench scoring profile owner. |
| `workbench scoring cancel` | `scoring cancel` | Renames | Keep offer profile digest and expected revision. |
| `workbench scoring import` | `scoring import` | Renames | Keep offer stamp and exact local directory. |
| `workbench scoring provision` | `scoring provision` | Renames | Keep offer stamp and explicit acquisition. |
| `workbench scoring recover` | `scoring recover` | Renames | Keep exact interrupted offer. |
| `workbench scoring remove` | `scoring remove` | Renames | Keep offer stamp and asset ownership. |
| `workbench scoring status` | `scoring status` | Renames | Keep native status and ordinary retrieval availability. |
| `workbench search` | `search` | Merges | `airk_search`. Full result and project scope. |
| `workbench send` | `workbench send` | Stays | Keep `--preview-file` and live owner admission. This baseline refuses standalone send. |
| `workbench service` | `service` | Merges | Use the existing service family. |
| `workbench service status` | `service status` | Merges | Same installed/service lifecycle snapshot, including stopped state. |
| `workbench settings` | `settings` | Merges | Use one settings family for global owner operations and scoped project views. |
| `workbench settings child-limit` | `settings child-limit` | Renames | Keep expected revision and exact confirmation above four. |
| `workbench settings show` | `settings show` | Merges | Same `AgentSettings` document and revision. |
| `workbench settings tool` | `settings tool` | Renames | Keep tool key, on/off and expected revision. |
| `workbench trail` | `trail` | Renames | Keep `trail_query`, witnesses, gaps, revisions and cursors. |
| `workbench child-mcp` | `workbench child-mcp` | Stays private | Generated coordinator MCP argv. Keep it out of public Help and completion. |

## Shared operations and output

Decision 34 sets the JSON contract, the settings and record command names, and the first-release multi-index limits.

| Merge | Current difference | Cutover output |
| --- | --- | --- |
| `search`, `find`, `related`, `index status` | Each pair dispatches to the same native tool. `EvidenceCommand` supplies typed legacy flags and requests M3 `Terse` by default. Workbench accepts native argument objects and requests `Full`. Legacy renders the tool envelope even in text mode and commonly reports `tool_failed`. Workbench text renders the native result body and preserves typed native failures. | Use the full native tool envelope as the single `--output json` document. Preserve structured content, exact evidence, index and revision identities, completeness, coverage, limits, continuations, provenance and native refusal details. Text renders that same body. When the owner returns a tool-error envelope, preserve it on stdout and write the typed error on stderr with the appropriate nonzero status. Pre-result admission failures retain the typed error and exit without a result. |
| `index pause`, `index resume`, `index watch` and `service status` | Workbench forwards these to the same legacy dispatch. Its service status passes no local `--runtime-dir`. | Keep the native control response, pause/watch state, and stopped or unresolved service lifecycle state. Retain the existing explicit runtime override for service status. A merged route must not turn status into an implicit service start. |
| `settings show` | `agents settings`, `workbench settings show` and both forms of `workbench records settings` call the same `AgentSettings` owner with the empty section. Agents always prints one JSON line. Workbench text pretty-prints the same document. The former top-level `settings <VIEW>` calls `UsageDocument` for a registered project and can return a view or file-validation result. | `settings show` returns the complete global revisioned document. `settings project <VIEW>` returns the native project view or validation result. Text formatting and JSON selection do not change either document's contents. Keep the distinct guarded project configuration owner for `configure`. |
| `records settings disclosure` | Both callers get `{full_text, warning}` through `WorkbenchRecordDisclosure`. The Workbench caller also warns on stderr when enabling full text. | Return the shared policy document. Keep the explicit enable warning and owner consent/authorization on every path. |
| `records show` | `brief/decision/evidence/note open` are fixed-class builders for the same `read_work` detail request as `records show`. They share the Workbench projection. | Return the full native record result in JSON. Text keeps the existing record renderer and exact owner-visible text, citations and typed absences. The fixed class becomes the first positional argument. |
| `open` | `open --path` asks for a launch proof for a saved route. `admin open` derives the route from page/project selectors. Both launch a browser with no success document. `admin url` only prints a bookmark. | One Admin launch path. Accept `--path` or a page selection and resolve both through the native proof flow. Use `--project` for the former `--show-set` project target. Preserve accepted caller inputs `--for-folder` and `--show-index` while the owning Admin route has uses for them. Successful launch remains exit zero. `admin url` retains its text URL or JSON `{url}`. |

A legacy single-index body could place fields such as `hits` or `publication` at the top level. The project result uses the existing native combined body where that operation composes members. Keep its `selection`, `publication_vector`, `members`, `ranking`, `partial`, `truncated` and tool-specific fields, including the observations under each member. Scripts should consume that body through the full envelope. A narrowed project read uses the same authority and output contract, including its member and provenance fields. [Native combined result](../../../crates/airk-kernel/src/combined_reads.rs)

For the four evidence merges, keep all typed legacy flags and the mutually exclusive `--args` and `--args-file` forms for complete native inputs. Normalize equivalent inputs once before dispatch. Preserve legacy search filters, source verification, budgets and reply controls through their native meanings. A native JSON selection cannot override the admitted CLI scope. Use `--output json` for JSON on `airk`, including the surviving Workbench paths and tool catalog commands. Remove their CLI `--json` spellings. Scripts expecting a text-only envelope must switch to JSON and read the same structured result. [Legacy response projection](../../../crates/airkctl/src/cli.rs) · [Workbench response projection](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/cli/workbench.rs) · Legacy evidence arguments

Three near matches have different owners. `projects` emits a registration inventory with binding, name, collection, root and data root. `project` emits the catalog project's native description and readiness through `project.describe`. `scoring` returns the Workbench model offer and status and requires its own revision and profile digest. `progress` returns the scheduler's live progress document. `index status` is a publication, freshness and coverage tool read. Keep each shape so callers can choose the operation they actually use.

## MCP name continuity

The executable and CLI command changes leave the public MCP catalog and its accepted spellings unchanged. `tool_names::on_mcp` admits the advertised names and the native spellings below. For Help, `MCP_ALIASES` maps the unified catalog key `help` to `airk_help`. MCP accepts `airk_help` and refuses bare `help`. The nine earlier tool renames in `RENAMED_PUBLIC_TOOLS` stay outside this five-tool MCP surface. The CLI equivalents use the same native operation under their own admitted selection and disclosure rules. [Name and alias owner](../../../crates/airk-core/src/tool_names.rs) · [MCP admission](../../../crates/airk-mcp/src/remote.rs)

| Advertised MCP name | Accepted native spelling | Surviving handler | CLI equivalent |
| --- | --- | --- | --- |
| `find_code` | `airk_find_code` | Native `find_code` evidence read, with the canonical combined owner for project selections | `airk find` |
| `related_code` | `airk_related_code` | Native `related_code` evidence read, with the canonical combined owner for project selections | `airk related` |
| `airk_help` | `airk_help` | Unified catalog `help` and the native Help handler | `airk help` |
| `trail_query` | `airk_trail_query` | Resident Workbench read owner through `service_runtime::workbench_reads::call` | `airk trail` |
| `read_work` | `airk_read_work` | Resident Workbench read owner through `service_runtime::workbench_reads::call` | `airk records read` for native arguments. `records list`, `records show` and `records trace` select their typed views. |

[Native evidence handlers](../../../crates/airk-mcp/src/lib.rs) · [Resident Workbench reads](https://github.com/iokaio/airk/blob/a100a4efbe39455f8963de665699ecf48e27ddf6/crates/airk-service/src/service_runtime/workbench_reads.rs)

### Private child tools

The generated `airk-child` configuration launches the verified client with `workbench child-mcp`, so the new hidden entry is `airk workbench child-mcp`. Its stdio server and the six `workbench agent` commands submit the same framed requests through the private child pipe to the admitted coordinator. The server uses the private locator and verifies the live child route before serving. These six tools remain in the coordinator's private server and outside the shared MCP catalog. [Child server and configuration](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench/children/mcp.rs) · [CLI projection](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench/children.rs) · [Private pipe admission](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench/children/pipe.rs)

| Private `airk-child` tool | Coordinator CLI equivalent | Shared request |
| --- | --- | --- |
| `start` | `airk workbench agent start` | `WorkbenchAgentRequest::Start` |
| `send` | `airk workbench agent send` | `WorkbenchAgentRequest::Send` |
| `read` | `airk workbench agent read` | `WorkbenchAgentRequest::Read` |
| `wait` | `airk workbench agent wait` | `WorkbenchAgentRequest::Wait` |
| `stop` | `airk workbench agent stop` | `WorkbenchAgentRequest::Stop` |
| `list` | `airk workbench agent list` | `WorkbenchAgentRequest::List` |

## Retired spellings and private launch

`rotate-token` and `usage set` are the two command aliases at the frozen head. The client literal search found `rotate-token` only at its alias definition. The other code hit is the old service's explicit name guard in `crates/airk-cli/src/main.rs`. Retain that older role guard where needed for predecessor ownership. The token decision and current callers use `rotate`. The exact `usage set` argument array appears in a parity fixture in `crates/airk-cli/tests/tools.rs`. Move its current-client arm to `usage configure` and retain predecessor expectations where they represent the actual old binary. Production usage runners use `usage configure`. Repeat the literal and argument-array search at cutover and update every live caller before dropping the alias entries. No native operation is removed by this map.

`workbench open` currently uses a Windows non-terminal/no-project branch for a framed owner process. Its public project/browser invocation becomes `workbench --web`. Move the pipe branch to an explicit hidden `workbench owner-stdio` command with the original owner proof and frame rules. Update the broker's subprocess argv and owner tests in the same patch. Bare `workbench`, browser launch and agent child paths have separate admission. Preserve `workbench child-mcp`, which is emitted by `workbench/children/mcp.rs` and exercised by the Claude and child-route tests. Treat `--console` and `--web` as exclusive launch modes. A non-TTY invocation of the console returns its typed refusal and one-shot guidance. The private owner route verifies its framed caller independently of TTY state. [Launcher dispatch](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/cli/workbench.rs) · [Owner broker](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench/broker.rs) · [Child MCP producer](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench/children/mcp.rs)

## Callers to change in the cutover

| Caller | Required change |
| --- | --- |
| Clap help and CLI reference | Update the program name, help/error examples, parse snapshots, `requested_output` and root help. `airk --help` and `airk <command> --help` are parser help. `airk help [TOPIC]` calls `airk_help`, including before setup, and `tools help` continues to describe tool schemas. Regenerate the two parser artifacts using `AIRK_WRITE_CLI_REFERENCE=1 cargo test -p airkctl --lib cli_reference` and `AIRK_WRITE_CLI_HELP=1 cargo test -p airkctl --lib help_catalog`. Update `fixtures/cli-golden/cases.json` and report nonzero test selections. |
| Project selector callers | Retarget Parse binding argv to `--service-project`. Update `parse_project_conflicts_are_refused_before_the_service` in `crates/airkctl/src/cli/tests.rs`, generated Help/reference and every live binding caller. For the registration prepare commands, update the current-client lanes in `scripts/check-service-clients.py`, `scripts/check-service-frontend.cjs` and the native configuration/request tests. Agent folder callers in VS Code (`airkctl/agents/index.ts`, `windowAgents.ts`, `explorerHost.ts`, `management/native.ts`) and `scripts/setup-local-test.py` use `--project-folder`. Keep original argument fixtures that run the predecessor executable. |
| Completion | The frozen checkout has no shell completion generator, registered completer or `completion` command. If the cutover adds or ships completion, derive it from the same Clap tree and expose only the new executable, public tails and selectors. Omit retired aliases and private owner/child MCP entries. Check the tool console's `tools shell` help independently. |
| Native AIRK Help, browser Help and published Help | Update examples and search terms in `crates/airk-mcp/src/help/docs.md`, including `cli-overview`, `cli-read-commands`, `help-cli`, `find-cli`, `related-cli`, `index-health`, `scope-required`, `workbench-cli`, `workbench-start`, `workbench-terminal-chat`, `workbench-open-help`, `workbench-record-settings` and `workbench-local-scoring`. Apply the map to every live `airkctl` example while keeping the stable topic and section IDs used by links and ranking. Regenerate `cli_commands.json`, then `content.json`, `packages/ui/generated/help-manifest.json` and the native Help projections under the Help contract. Re-key the `cli_command` rows in `fixtures/split/workbench_help/coverage.json`, check deduplication after merges and run `scripts/dev/check-workbench-help.py --check`. Historical published guides retain their original executable strings. |
| VS Code command transport | In `packages/vscode/src/airkctl/index.ts` and `features/adminOpener.ts`, change Admin open argv and one-shot classification. In `management/native.ts`, move record settings to `settings show`, `records settings set` and `records settings disclosure` and scoring to `scoring`. In `workbench/index.ts`, change record operations to `records owner`. Recheck `session.ts`, `workbenchOwner.ts`, `windowScope.ts`, `runner.ts` and install verification against the new executable. Keep extension command IDs, I2 frame names, operation IDs and verified project/window selections. Update the corresponding tests and expected argv. |
| I2 native dispatch and child launch | In `crates/airkctl/src/cli/session.rs`, update one-shot and owner-only rules for the new command paths and flag values. Bare Workbench, `--console`, `--web`, owner stdio, `records owner`, scoring, settings mutations that were one-shot, and coordinator operations retain their boundaries. Recheck `workbench/broker.rs`, `workbench/children/mcp.rs`, `workbench/claude.rs`, owner spawn and feedback CLI tests. The framed editor session must never recurse into a console, browser or owner helper through Invoke. |
| Browser instructions and hook producers | Replace `airkctl workbench open --project` in `packages/admin/src/BrowserComposer.tsx` and `BrowserFeedback.tsx` with `airk workbench --web --project`. Update Admin command copy and support links, including `packages/admin/src/usage.tsx`. Update `crates/airkctl/src/agents/config/hooks.rs`, the agent config/help in the extension and indexed command observation cases to emit the verified `airk hook` and classify the new current read commands without accepting `airksvc` as a client. Existing owned predecessor entries still use their historical identity for cleanup. |
| Scripts, fixtures and active CLI guides | Retarget current CLI argv and executable selection in `scripts/check-service-clients.py`, `check-workbench-window-scope.py`, `check-native-editor.cjs`, `check-retrieval-quality.py`, `check-usage-inputs.py`, `benchmark-usage.py` and the other harnesses listed in the rename plan. Audit response extraction across native calls and `AIRK_MCP_RESPONSE_MODE`. Move current `workbench … --json` and `tools list/help --json` argv to `--output json`. Check current-client fixtures such as `crates/airkctl/tests/feedback_cli.rs`, `crates/airk-cli/tests/combined_reads.rs`, `scripts/benchmark-source-verification.py` and `scripts/check-container.py`. Retest full envelope, typed refusal and selector cases. `check-document-tables.py` includes old pre-split search assertions. Preserve those in the historical lane and apply the new projection only to a current-client lane. Update current usage in `docs/cli.md`, `docs/headless-cli.md`, `docs/archives/product/interfaces/cli-developer-guide.md`, `docs/campaigns/workbench-v2/cli-parity.md`, onboarding, support and installer examples. |
| Installer and release argv | Keep `service setup\|start\|status\|uninstall` client command tails. Switch current client paths in the Linux and Mac templates, Windows Inno wrapper, supported shortcut, package smoke tests and CI. Private native I4 and recovery argv target the verified `airksvc` role. Preserve the predecessor command lines, Cargo package names and existing wire and custody identifiers where the owning contract uses them. |

[Help ownership and generation](../../../crates/airk-mcp/src/help/CONTRACT.md) · [Hook and packaging file roster](rename-plan.md) · [I2 session dispatch](../../../crates/airkctl/src/cli/session.rs)

Before packaging, compare the implemented Clap tree with every row. Exercise the same admitted project through the CLI, editor and browser for equivalent read inputs, then repeat with one admitted and one refused `--index`. Compare full revision, provenance, coverage, pagination and refusal fields from the canonical owners. Test agreeing and conflicting combinations of catalog ID, service binding and editor scope. Verify that multi-index pause/resume and cross-index record listing refuse with `--index` guidance and leave all members unchanged. Compare the public MCP catalog and both accepted spellings of each applicable tool against the frozen owner. Verify that the private child tools travel through the admitted coordinator pipe and refuse outside it. Check both console forms and the browser flag, then check that renamed and retired public spellings refuse, that private entries remain hidden, and that browser, console, framed editor ownership and child operations still select their intended route.
