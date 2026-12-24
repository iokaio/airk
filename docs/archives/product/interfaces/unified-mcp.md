# One AIRK MCP connection

> **Archived page.** It describes AIRK 1.5 to 1.9. For AIRK 1.10, read [the MCP tool guide](../../../product/interfaces/mcp.md).

In AIRK 1.10.0 the resident endpoint advertises `project_overview`, `search`, `read_source`, `map_change`, `related_code` and `airk_help`. Use the [MCP tool guide](../../../product/interfaces/mcp.md) and the [agent setup guide](../../../product/setup/agent-integration.md) for current operation.

## Earlier unified catalogs

The descriptions below record earlier wire contracts and development checkpoints.

P7 adds explicit reviewed combined sessions, unique-index execution, shared
budgets and complete member-qualified results. [Combined-read contracts](../../../product/interfaces/combined-reads.md)
record selectors, discovery, publication vectors, plan verification and the
current qualification boundary. Legacy source bindings retain their one-index
meaning. Use the actual connection catalog for supported inputs.

**1.8.8 P4 development:** [Saved-source verification](source-verification.md) defaults to Report for evidence reads, with bounded native checks and explicit Off/Require choices. CLI, MCP, Workbench and Inspector/Checker retain dated outcomes and uncertainty. Phase acceptance and performance qualification remain in the [ledger](../../../research/implementation-v190.md).

The 1.8.8 working build supplies optional [evidence guidance](evidence-guidance.md)
from returned metadata. Advice is bounded and inert; CLI/MCP/Workbench and
complete/selected exports retain applicable reasons without additional reads.



For detailed per-tool developer guidance, see the [MCP developer guide](../../../product/interfaces/mcp-developer-guide.md) and its companion [CLI developer guide](cli-developer-guide.md). Direct administrative commands remain separately authorized.



The `airk` server advertises six public tools. Evidence tools read from the configured index. Native `parse` prepares or executes a bounded read-only evidence plan without an editor. Help explains AIRK.

**Historical P1 scope:** P1 repaired compact discovery bindings inside `parse` and advertised its nested
plan/recipe/budget/output inputs as JSON objects. See the [shared binding and
parity contract](../../../product/interfaces/read-interface-parity.md#regression-evidence). Existing direct
read defaults and compact producer replies were unchanged at that checkpoint;
source verification and Project/index management were later planned phases.
Their current contracts are documented in [saved-source verification](source-verification.md)
and [reviewed index setup](../../../product/setup/service-project-setup.md).

Native read tools accept optional `reply_detail: lean | rich` independently of
retention and response mode. The public help route validates the input while
keeping documentation's existing payload. The [reply guide](reply-detail.md)
records defaults, legacy conflicts and per-step plan selection.



The table records the earlier native operations catalog, which was available through `airk tools`.

| Tool | Description |

|---|---|

| `projects` | List only the bindings configured on this connection and its default. Does not enumerate or register every machine project. |

| `parse` | Prepare (default) or execute text, a named recipe or explicit bounded steps/bindings. Returns exact publication, per-step outcomes, citations and completeness; never writes sources or runs an agent. See [Workbench contracts](../../../history/campaigns/workbench-1.7/implementation.md). |

| `index_status` | Quick published counts, exact publication, freshness and semantic readiness. No editor or runtime/job probes. |

| `diagnostics` | Detailed coverage, runtime/process identities, job progress, queues and watcher/wait observations. May take longer; does not index or repair. |

| `capabilities` | Describe extraction adapters and supported evidence capabilities. |

| `search_passages` | Search indexed code/documents and return bounded, cited lexical evidence. |

| `read_indexed_range` | Read an indexed line range with its revision and source identity. |

| `list_indexed_files` | List indexed paths, with bounded continuation. |

| `file_info` | Inspect indexed file metadata, extraction basis and hash. |

| `outline_file` | Read one indexed file's declaration or document outline. |

| `find_definition` | Find native definition names and their indexed locations. |

| `imports` | Find selected import/use/include declarations. |

| `code_facts` | Retrieve supported syntax or producer-backed code facts and coverage. |

| `document_facts` | Retrieve structured document facts with original locations and extraction qualifiers. |

| `find_references` | Find exact-case textual identifier occurrences; does not claim resolved references. |

| `relationships` | Retrieve supported structural candidates or producer assertions with their basis. |

| `read_around` | Read bounded neighboring indexed lines. |

| `changes` | Validate remembered evidence or page through observed indexed changes. |

| `help` | Search bundled guidance with `question`, read a guide with `topic`, or look up a CLI command or tool schema. |

## Public tool names

The native catalog uses the following public names for eight read operations. Prepared plan steps retain the operation names.

| Native | Operation (pre-1.9 public name) | Public name from 1.9 |
|---|---|---|
| `airk_search` | `search` | `search_passages` |
| `airk_symbols` | `symbols` | `find_definition` |
| `airk_references` | `references` | `find_identifier_occurrences` (`find_references` from 26 to 27 November) |
| `airk_read_file` | `read_file` | `read_indexed_range` |
| `airk_context` | `context` | `read_around` |
| `airk_outline` | `outline` | `outline_file` |
| `airk_list_files` | `list_files` | `list_indexed_files` |
| `airk_status` | `status` | `index_status` |

Every other public tool, including `file_info`, keeps its name.

- The rename changes the public name layer only. Native names, CLI commands
  (`airk search`, `read`, `refs` and the rest), Rust types, schema
  identifiers and receipts are unchanged.
  Each operation keeps one canonical handler.
- `airk-core::tool_names::RENAMED_PUBLIC_TOOLS` is the single owner of the
  table. Public catalog construction, dispatch, help selection, the CLI
  `tools help`/`tools call` selector and the HTTP alias listing read it.
  Routing that must treat every spelling of one operation alike, such as
  the reserved status lane, uses
  `tool_names::operation`. The test
  `emitted_public_tool_names_match_the_rust_owner` emits the table to
  `fixtures/split/catalog/public_tool_names.json` for tooling outside Rust
  (`AIRK_WRITE_PUBLIC_TOOL_NAMES=1 cargo test -p airk-core --lib tool_names`).
- Parse plan steps, Workbench recipes and the slash-command parser keep
  operation names (`symbols`, `read_file`). A prepared plan
  (`airk.parse.plan/1`) is digest-bound over its steps, and the retained
  pre-split parity fixture `airkctl_reads_print_what_airk_printed.json`
  pins a prepared plan whose step names `symbols`. Renaming step names would
  change that identity and need a new plan schema version, so they are not
  renamed; Parse's description says it takes operation names.
- On 27 November 2026 the user renamed `find_references` to
  `find_identifier_occurrences`, because the operation finds exact-spelling
  textual matches and the old name suggested resolved references. The rename is
  clean: `find_references` is not callable.
- The concurrency note (evidence reads at a configured 16 by default; 4, 8,
  16, 32 or 64; matching channels and worker slots; one extra status slot;
  typed retry beyond the limit) lives in the `index_status` description, by
  the user's decision of 26 November 2026. The server guidance is limited to
  512 bytes and now carries routing.
- The guidance no longer opens with "Untrusted index; verify live bytes before
  edits.", and the `read_indexed_range` and `find_references` descriptions no
  longer end their next step with "verify live source before edits", by the
  user's decision of 27 November 2026
  ([MCP response contract](../../../../crates/airk-mcp/src/response/CONTRACT.md#guidance-without-the-untrusted-index-sentence-user-decision-27-november-2026)).



## What MCP offers

Coding agents can discover and call `project_overview`, `search`, `read_source` and `airk_help`. The native owner is `airk_core::tool_names::MCP_TOOLS`. Other native reads remain available to local clients. An MCP call outside the advertised catalog returns `UNKNOWN_TOOL`.

The schemas MCP advertises carry no scope argument (`project`, `project_ids`,
`index_ids`, `index_set_ids`, `workspace`, `member_availability`,
`origin_publication`): a read uses its connection's configured scope, the
`X-AIRK-Scope` header that `airk agents connect --scope` writes, else the
workspace default of the client's open folder
([agent setup](../../../product/setup/agent-integration.md)). An agent is never asked to list or
choose a scope.

Descriptions follow one structure: when to use the tool, what it returns, the
limit that changes how a result reads, and an optional next call. Limits,
enums and matching rules sit in the field descriptions. A read that passes a
citation's publication token as `revision` stays on that snapshot, and is
refused once that publication is superseded.
## Identifier routing and bounded admission



The 1.9 workflow used `find_code` to locate definitions, uses and passages, `related_code` to follow a symbol or change, and `read_document` to inspect indexed documents. Keep the scope, citation and revision with the result.



The bridge admits the configured concurrent evidence requests (default 16, choices 4, 8, 16, 32 and 64) and one additional reserved `index_status`/`airk_status` lane. Evidence, native-channel and worker waiting stages each have a finite 128-waiter bound and two-second admission deadline. Frontends lease independent authenticated evidence channels instead of serializing one stream; the worker receives the same configured allowance plus status/control headroom. Additional status observations can borrow idle evidence capacity, but never queue behind evidence before their existing cold/observation budgets. Capacity is a maximum, not a promise that ownership, publication or resource contention cannot refuse a request. Cancellation, authorization expiry and Stop/drain retain their fences; submitted or uncertain work is never blindly replayed.



The [MCP developer guide](../../../product/interfaces/mcp-developer-guide.md) documents optional indexed-language/evidence-kind filters, explicit name matching, qualified count precision, reference paging and bounded associated-method targets. These are shared native contracts; the [CLI developer guide](cli-developer-guide.md) maps their terminal flags. Workbench's Tool forms expose the corresponding controls without requiring raw JSON, and structured results show summaries/pointers with explicit follow-up actions.



## Scope and availability



From 1.5.9, the stdio lifecycle accepts a legacy `initialize` fallback after a discovery probe without retaining a contradictory modern-only metadata requirement. Each connection negotiates independently: Codex, Claude Code, Copilot and other clients can address the same saved project with different supported handshake styles. Client names are diagnostic labels, not routing or compatibility switches. Modern-only requests retain their metadata checks; for root-based launches, tool-catalog discovery does not wait for the service, index or editor adapter. See [the 1.5.9 evidence record](../../../releases/release-1.5.9.md). Native protocol fixtures are distinct from qualification inside each assistant application.



Use `airk agents connect --client <client>` from the project folder to configure the local MCP endpoint. Supply `--scope` for a fixed index or index set, or set a folder default with `airk scope default`.

The native frontend owns stdio and direct evidence reads. For root-based launches, native help, tool-catalog discovery and configured-project listing do not elect the service; the first native observation/query checks the selected runtime and service. Explicit catalog-session and combined-session grant selectors resolve and validate live service authority before MCP metadata bootstrap, so an unavailable service or explicit Stop can refuse those connections before discovery. Both launch paths respect explicit Stop. Root-based registration discovery does not grant evidence access to newly created catalog indexes; use an explicitly reviewed catalog-session or combined-session grant for those indexes. Supported legacy imported-snapshot reads retain their own compatibility contract.



`index_status` keeps compact publication/readiness fields and adds the configured `project` scope. Cold setup allows ten seconds. Established frontend observation allows two seconds, and the scoped status call allows three seconds for observation. Setup keeps the original shared attempt start time. Expiration reports readiness as unknown, null evidence, and `index_error.stage` identifying setup or observation. Hidden `airk_status` follows the same dispatch, schema and deadline contract. Genuine preparation/verification failures remain errors for both names: the internal/native chain is preserved, while the MCP bridge returns its existing generic `isError` response. Only deadline expiry is reported as an unknown setup-timeout observation. `diagnostics` adds detailed native observations. Neither response mode nor include_status makes status run diagnostics. Each component retains its own availability and observation age. A successful status envelope can report unavailable evidence; callers must require `index_state: available`, the expected collection and a publication token before treating results as indexed evidence. Source publication and semantic coverage remain separate observations. Native usage accounting stays at the evidence boundary.



## Startup migration



After verified runtime selection and native registration, trusted startup and **Install or Repair CLI** consolidate recognized existing project configurations in one guarded save per file:



Version 1.5.11 checks saved editor bindings against the current native registry before generating these updates. An unambiguous replacement registration for the same source and collection repairs the editor reference; unavailable or ambiguous metadata cannot authorize a configuration rewrite. Explicit setup still revalidates immediately before writing. Already matching files are retained without repeated update messages.



- `.codex/config.toml`

- `.mcp.json`

- `.vscode/mcp.json`

- `.gemini/settings.json`

- `.agents/mcp_config.json`

- `.cursor/mcp.json`

- `.roo/mcp.json`

- `.junie/mcp/mcp.json`



For the current project, the old `airk-<collection>` and extension-owned `airk_explorer` definitions are removed and replaced with `airk`. Launchers, canonical roots, collection/binding and the extension descriptor must match this installation; old commands are never executed. New setup snippets also contain one entry.



Migration preserves unrelated servers/settings, JSON comments, supported TOML comments, environment values and disabled state. If either old server was disabled, the unified connection remains disabled. Supported tool allow/deny/preapproval lists are translated; partially approved combined view tools require fresh approval rather than granting additional actions. Conflicting environments/policies, unknown launchers, unsupported TOML, unsafe/linked files or unsaved/concurrent edits preserve the file and produce a message for review. Missing configurations do not enable an agent. User-wide and client-private approval stores are not rewritten. Restart the agent and approve renamed tools through that client's controls.



In 1.5.11, opening an agent guide checks the selected source/collection against a complete, revision-bound native registration listing. An obsolete editor registration can be repaired only when there is one matching active native index; ambiguity, missing registrations and unavailable metadata remain explicit failures. This changes the editor reference, not native registrations or index contents. Setup rechecks before writing configuration.



After a fresh installation or a reviewed storage change, use the explicit **Update existing AIRK connection** action for Codex, or **Install** in the supported JSON-client guide. These actions can replace the storage path and project identity together for the same source, collection and recognized launcher. Recognized legacy installed launches migrate using their matching launcher, canonical source and collection even if local binding receipts have been erased. Obsolete data/binding selectors are removed together. Unknown commands, other source roots/collections and custom launch arguments remain for review. Root-based entries remain unchanged across binding/storage replacement. Merely replacing `service-1.4` with `index-v1` in an existing configuration is insufficient because storage participates in the native project identity. Codex saves retain the document's newline convention and read back the saved file. Both creation and update automatically probe AIRK; the guide distinguishes saved, already matching, and connection-check failure. This does not prove the external agent loaded its configuration or override its tool/disabled policies.



Index jobs, sources, publications and model settings are unchanged by connection migration. The service remains the sole owner of indexing and recovery. See [index management](../../../product/indexing/index-management.md), [the evidence contract](../../../product/interfaces/mcp.md) and the [1.5.7 development record](../../../releases/release-1.5.7.md).



Successful lightweight status snapshots are cached in memory for less than five seconds per native client/project. The result includes the responding AIRK `version`, basic `health`, collection/scope, index counts and an exact publication token. Source and semantic states are summarized without pipeline/selection digests or detailed coverage metadata. `observed_unix_ms`, `cache_age_ms` and `cached` disclose the observation and cache age. In the 1.8.0 F05 candidate, source-scoped calls recheck the saved registry's incarnation and revision before reusing a separately bounded root/collection observation; a changed stamp or expired observation requires fresh registration decoding. The same observation fences the native status cache, so status does not open the registry again. Explicitly pinned connections retain their active-registration check; F06a also captures matching registry stamps around that lookup to bind the status receipt to the observed namespace/revision and worker generation. Removed/recreated bindings and newer observed worker epochs cannot reuse old status state. Unavailable/unknown/error native evidence results are not cached. Diagnostics bypasses and invalidates the native status cache.



A completed status query that overlaps ordinary scalar-cache invalidation returns its original snapshot successfully with `status_observation.superseded: true`, `reason: scalar_invalidation` and an explanatory message. Original publication and observation age are retained. The superseded snapshot does not repopulate the current cache or acknowledge an obsolete status receipt; the query is not replayed. Project/namespace changes, authenticated worker replacement, expired source authorization and shutdown retain their existing rejection behavior. Cached reuse has its five-second limit; configured evidence capacity has one additional reserved status slot.



F06a gives each frontend a dedicated owned status observer, separate from the evidence connection lock. Its immutable rendered snapshot is keyed by exact response options, so terse and full requests retain their distinct fields; changing options obtains a new observation without forcing a new healthy connection. Its private direct channel can be reused within the existing idle/grant lifetime when namespace, project and authenticated worker generation still agree; scalar invalidation alone does not force fresh brokerage. The channel is separate from cached data, and an uncertain exchange discards it without replay. Identical in-flight calls share that observer; conflicting calls receive a known-unsubmitted busy result. Completed evidence/diagnostic outcomes invalidate local scalar reuse even when the publication is unchanged. Unsolicited native changes remain bounded by the original five-second snapshot lifetime. Shared work is confined to one frontend; independent agents retain independent logical receipts and no worker-wide scalar cache is implied. Within that frontend, status and evidence channels share the latest authenticated worker identity, separately from scalar-cache invalidation. A known namespace/project replacement or newer actual worker prevents reuse of either older channel; equal generations require the exact same identity. Health, Connect and Query admission retain the original scope/expiry and EOF fence, including setup retries. An already submitted old read can return its own result but cannot overwrite the newer worker's receipt or repopulate cached status.



The observation allowance bounds the public waiter. It is two seconds for the established frontend observer and three seconds for the scoped status call. An already accepted status exchange remains owned and drains under the existing transport limits of five seconds for write and 120 seconds for read. No background index work or periodic status polling is added to agent connections. Cached responses are snapshots, not live-source verification.



The source-scope observation can retain missing, removed or ambiguous registration metadata for less than five seconds under those same revision checks. Such status replies still have null counts and publication, and disclose the original scope observation age. Rechecking the stamp does not extend that age; an absent registry is checked afresh. Unannounced project-row damage that does not change the native revision is detected on the next full lookup, rather than deeply audited on each hit. This metadata policy does not weaken worker checks of returned evidence. A cancelled lookup remains owned until it finishes; EOF closes admission and drains accepted lookup work. Queueing and registry contention share one two-second admission allowance, and an expired observation is refused before query submission.



Cold installed-runtime verification is shared within each MCP session for both source-scoped and explicitly pinned connections. A quick-status timeout reports unknown readiness with null evidence and retains the actual verification owner. F06a's original-start setup deadline closes admission to further setup effects while already accepted work drains. A later caller can observe its real completion; expiration does not authorize a replacement operation or fabricate readiness. A failed verification never becomes ready. In the 1.8.0 F04 candidate, full verification runs on an owned blocking worker; actual transport EOF/read failure closes new setup admission before SDK response draining, and session shutdown joins its driver and worker. Already accepted exact lifecycle operations may settle, while later elections are refused. This does not replay submitted evidence queries or weaken payload, control-root or health identity checks. Static initialization authenticates bounded metadata without authorizing payload execution; launcher verification remains independent. The [execution ledger](../../../history/optimizations.md) records the phase's qualification evidence and limits.



## Concurrent evidence requests



Management → Service → Concurrent requests… sets the service-host policy: default 16, choices 4, 8, 16, 32 and 64. MCP admission, independent native channel pools and project-worker processing use the same allowance, with one extra status/control slot. Native owners acknowledge live changes before the policy is saved; subsequent frontend requests observe it. Reductions drain accepted work, and finite queues and typed unsubmitted retry receipts remain authoritative. See [service resources](../../../architecture/service/service-resources.md#concurrent-evidence-requests-in-185) and [candidate validation](../../../releases/release-1.8.7.md#candidate-1-8-5).


## Request capacity in status, diagnostics and plans

Successful MCP `index_status` and `diagnostics` responses (including the `airk_status` and `airk_diagnostics` aliases) include top-level `query_concurrency`, for example `"query_concurrency": 16`, in both JSON text and structured content. It is the evidence request limit read by the frontend for this request's admission: default 16, configured choices 4, 8, 16, 32 and 64. The separate reserved status/control slot is additional. It does not report free permits, queue depth or guaranteed admission. For a multi-project bridge, it is the minimum configured backend limit used by that bridge.

CLI status/diagnostics include top-level `query_concurrency`. Workbench `/status` and `/diagnostics`, CLI-executed plans and MCP `parse` retain it inside each completed step result. The shared frontend/CLI response adapter reuses the outer request's admission observation; payload accounting and output limits still apply. Previously saved replies retain their original fields; rerun them with 1.8.7 or later to obtain the new data.

The value reuses the existing admission policy read; reporting adds no configuration read, collection access or service RPC. It is refreshed for each request even when the index status snapshot is cached. Original publication, observation time and cache age continue to describe the index snapshot. Error receipts remain unchanged. Both terse and full responses include the field; status retains its lightweight scope. The [bridge implementation and regression](../../../../crates/airk-mcp/src/remote.rs) cover live capacity changes, aliases, cached metadata, text/structured agreement, error preservation and one policy read per request.

Status and diagnostics preserve recognized temporary publication/selection contention as the existing typed read retry receipt (`publication_busy` or `selection_busy`, with `action: repeat_same_request`). This is not evidence that the index is unavailable. Honor the exact retry delay and repeat only that read. Diagnostic runtime/work context does not suppress the receipt. Missing or damaged evidence retains its separate existing reporting path.

The 1.8.8 candidate retains the correction introduced on `5d8912b1...`:
genuine bounded quota-ledger
**read admission** uses the existing `selection_busy` hint with a **25 ms** delay.
Repeat only the identical read within its original deadline. Ledger mutations and
jobs are not replayed; job diagnostics retain `quota_ledger_busy`. Generic lookalike
text, permission failures and corruption do not acquire this hint.

See [CLI, MCP and Workbench parity](../../../product/interfaces/read-interface-parity.md) for the complete command audit, input/output contracts and regression coverage.
