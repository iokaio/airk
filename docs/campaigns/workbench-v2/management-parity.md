# Workbench management parity

This audit covers the 84 Preserve dispositions in the Phase 0 inventory, including
mixed Preserve/Retire rows. The implementation is based on
`5839198260ab64f525f52ca6204fea25e03b2c5b`. It closes selected export, error and
recovery display gaps. Explorer retirement remains blocked by the open rows.

- **Fixed** records an implemented correction. A remaining validation gap is
  identified in the same row.
- **Partial** records a reachable replacement for part of a row.
- **Gap** identifies a missing replacement. Existing legacy entry points are
  included here so their coverage is not lost when they are retired.
- **Contract** identifies a native or host-specific boundary. Compare the
  equivalent observable behavior where the operation belongs to that surface.
- **Transport case** references a passing Windows case below. The result
  covers the tested runtime and route. Source
  inspection establishes reachability. Native evidence and UI tests have
  distinct scopes.

Commands use the names on this base. The resident service is `airk` and the
CLI is `airk`. Decision 18 applies to every user operation. Administrative
changes retain their owner check, revision, review handle, and original outcome
where the native operation issues them. The browser's read-only agent policy is
a recorded owner boundary. [Decision 18](decisions.md) ·
[Phase 4](implementation-plan.md#phase-4--complete-the-release-scope-and-retire-the-old-ui) ·
[Native contract](../../../crates/airk-core/src/native_admin/CONTRACT.md)

## Preserve inventory

“Legacy” identifies an existing route that still needs replacement or real
parity evidence. An operation name in the editor management JSON form shows
that the route is reachable. It does not establish the complete task workflow.

| Inventory row | Browser | VS Code | CLI | State | Finding or next evidence |
| --- | --- | --- | --- | --- | --- |
| [37. Overview](phase0/surface-inventory.md#L37) | Service Overview | Management › Indexes health and lists | service health, projects, progress | Partial | The editor landing omits progress and workers from its default overview. Check a ready and unindexed member together. |
| [38. Search query](phase0/surface-inventory.md#L38) | Project Search | Workbench Search | workbench search and find | Partial | Browser and editor use different default reads. Match hybrid filters, combined scope, full results and continuations. |
| [39. Saved searches](phase0/surface-inventory.md#L39) | Legacy recipes only | Legacy Explorer recipes | No v2 CRUD found | Gap | Carry over save, rerun, import, export and delete with validation. |
| [41. Symbols, facts and relationships](phase0/surface-inventory.md#L41) | Legacy guided Code tools | Legacy Explorer Code | symbol, code-facts, relationships | Gap | The v2 project search and evidence screens need explicit filters and native continuation. |
| [42. Textual references](phase0/surface-inventory.md#L42) | Legacy guided Code | Legacy Explorer Code | refs | Gap | Carry over exact identifier and path filtering with textual-only disclosure. |
| [43. Outline](phase0/surface-inventory.md#L43) | Legacy guided Code and project source viewer | Legacy Explorer outline | outline | Gap | Add v2 Current-source outline with native line basis and limit. |
| [44. Document facts](phase0/surface-inventory.md#L44) | Legacy guided Documents and cited search results | Legacy Explorer facts and cited search results | facts | Gap | Add the canonical fact kind, name, path and document coordinate workflow. |
| [45. Citation inspector](phase0/surface-inventory.md#L45) | Project Search cited source viewer | Workbench cited-source open and context | info, read and context | Partial | Verify full source-state observations, hash and location export. |
| [46. Citation checker](phase0/surface-inventory.md#L46) | Legacy checker | Legacy Explorer checker | info primitives | Gap | Add the reviewed report's bounded citation batch and preserve each verification state. |
| [47. Review changes](phase0/surface-inventory.md#L47) | Legacy review with manual input | Legacy Explorer Git view | Native evidence primitives | Gap | The v2 Run activity replacement needs staged, unstaged or manual input and full outputs. |
| [48. Review impact](phase0/surface-inventory.md#L48) | Legacy review | Legacy Explorer review | related and relationships primitives | Gap | Add the v2 candidate workflow with the same native requests and bounded receipts. |
| [49. Review tests](phase0/surface-inventory.md#L49) | Legacy review | Legacy Explorer review | tests and covering-tests tools | Gap | Add v2 changed-file classification and shared pattern, with no test execution. |
| [50. Agent fact views](phase0/surface-inventory.md#L50) | Legacy guided evidence | Legacy agent-fact views | tests, related and map | Gap | Add the v2 Evidence desk entry and all map, tests and related-code parameters. |
| [51. Runnable strategy recipes](phase0/surface-inventory.md#L51) | Legacy Strategies | Legacy Explorer Strategies | tools call with native plan | Gap | Expose bug, API and explain recipes in v2 with publication and receipt binding. |
| [54. Scope and workspace switching](phase0/surface-inventory.md#L54) | Project picker and coverage | Management › Workspace switching | scope defaults and workbench scope selection | Partial | Check combined ready and missing roots, persistence and stable write scope on active turns. |
| [55. Index library and index sets](phase0/surface-inventory.md#L55) | Service and Project Index Library | Management › Indexes native actions | library, index, jobs and service rpc | Partial | Exercise reviewed create, browse, recover and source mutation from real entry points with matching receipts. Index split was removed by decision 85. |
| [56. Management overview](phase0/surface-inventory.md#L56) | Index Library and Overview | Management › Indexes | projects, progress and watch | Partial | The editor provides catalog reads and native actions. Bring watch and reindex to its management flow. |
| [57. Jobs, logs and usage](phase0/surface-inventory.md#L57) | Service Activity, Logs and Usage | Management › Jobs and logs | jobs, service logs, service requests and usage | Partial | T1 compares usage. Job actions, events, logs and client-request paging still need dedicated cases. |
| [58. Agents and policy](phase0/surface-inventory.md#L58) | Agents and read-only Agent settings | Management › Agents and native settings | agents list, connect, repair, hooks and settings | Partial | Browser policy writes use the privileged CLI or editor by contract. Verify actual connect, exact disconnect, stale revision and provider badges. |
| [59. Service, storage and recovery](phase0/surface-inventory.md#L59) | Service, Storage, Recovery and model controls | Management › Service and Scoring | service and workbench settings scoring | Partial | Compare typed purge, recovery and model plans. Keep lifecycle changes within the native owner. |
| [60. Workbench Help](phase0/surface-inventory.md#L60) | Service and Project Help | Bundled Help plus management | workbench help | Partial | Published Help coverage exists. The project-free ranking and 20 edit trials stay on the Help qualification roster. |
| [61. Precise recovery](phase0/surface-inventory.md#L61) | Prepared actions and saved requests | Management exact outcomes and per-screen action history | service requests, lifecycle and receipts | Fixed | Editor now reports native retryability and delays, preserves uncertainty and retains explicit observations. Full recovery journey remains open. |
| [64. HTTP Admin and events](phase0/surface-inventory.md#L64) | Local bearer or browser-cookie I3 and NDJSON | Private I2 Admin session | admin open and native control | Contract | Decision 25 replaces old launch and session URLs. Native fixtures test refusals and bookmarks. Cross-platform proof remains open. |
| [74. Evidence cards and source verification](phase0/surface-inventory.md#L74) | Project Search source viewer | Workbench source open | info and read | Partial | Check original publication, file drift and line basis end to end. |
| [75. Complete and selected export](phase0/surface-inventory.md#L75) | Legacy evidence exports and v2 result display | Legacy Workbench export and v2 management exports | Native JSON and record Markdown | Partial | Editor management and browser catalog exports now carry complete and selected artifacts. General v2 evidence export still needs transport proof. |
| [76. Search editor selection](phase0/surface-inventory.md#L76) | Project Search has typed query | Search Selection in Workbench | workbench search or find query | Contract | The selected text is editor context. Compare its normalized query with browser and CLI and verify the same native read. |
| [77. Agent fact turns](phase0/surface-inventory.md#L77) | Legacy guided evidence | Legacy Workbench fact turns | map, tests, related and agents sessions | Gap | Expose the native settings-enabled read set in the v2 evidence and composer workflow. |
| [78. Plan review and reuse](phase0/surface-inventory.md#L78) | Legacy Strategies | Legacy Workbench and Explorer | Native plan execution | Gap | Carry over preview, reuse, exact approved inputs and receipt export. |
| [80. Open selection and switching](phase0/surface-inventory.md#L80) | Project picker | Management › Workspace and WindowScope | scope defaults and explicit index or set | Partial | Check live and saved grants including foreign selections and missing members. |
| [94. Open AIRK Admin](phase0/surface-inventory.md#L94) | Real browser bookmark | Open AIRK Admin command | admin open and url | Transport case T2 | T2 passed bookmark admission and registered-helper discovery. The installed editor command remains open. |
| [95. Service and extension lifecycle commands](phase0/surface-inventory.md#L95) | Service controls and explicit CLI guidance | Existing lifecycle commands and Management › Service | service lifecycle and setup commands | Partial | Workspace trust, output channel and native execution are editor-owned. Browser lifecycle and exact recovery need expanded native cases. |
| [96. Agent setup, reconnect and VS Code MCP](phase0/surface-inventory.md#L96) | Agents and manual connect | Management › Agents and existing commands | agents connect, repair and manual | Partial | Verify native config receipts in disposable client profiles. Keep VS Code MCP ownership local. |
| [99. Search-selection command](phase0/surface-inventory.md#L99) | Project Search | airk.workbench2.searchSelection | workbench query | Contract | The carried editor selection has no browser object. Exercise one equal query across owners. |
| [101. Activity Bar, walkthrough and MCP provider](phase0/surface-inventory.md#L101) | Browser navigation and Help | Management v2 plus surviving dashboard, walkthrough and provider | Help and agents endpoint | Partial | Old sidebar still live. Repoint walkthrough before retirement. Editor MCP provider stays in its owner. |
| [107. Version, model catalog, init, projects and folders](phase0/surface-inventory.md#L107) | Service and Index Library | Management › Service and Indexes | Named CLI commands | Partial | Compare setup drafts, folder continuation and pre-setup model readiness. Version is diagnostic. |
| [108. Tools list, help, call and shell](phase0/surface-inventory.md#L108) | Help and selected Workbench reads | Help and selected Workbench reads | tools list, help, call and shell | Partial | CLI shell is a process role. Exhaustive tool forms and full responses in both UIs remain open. |
| [109. Window session owner](phase0/surface-inventory.md#L109) | Browser project and Admin lease | Native window session with owner watch | session and terminal owner | Contract | Keep browser authentication separate. Exercise expiry and late-frame refusal before closing. |
| [111. Silent hook entry](phase0/surface-inventory.md#L111) | Manage Agents status | Manage Agents status | hook CLIENT EVENT | Contract | Hook is a client callback. Verify no stdout, bounded capture, and no automatic execution from picker. |
| [112. Agent endpoint, manual and config commands](phase0/surface-inventory.md#L112) | Agents and policy display | Management › Agents | Native agents commands | Partial | Complete UI parity for hook/session operations and run dedicated profile-safe round trips. |
| [113. Scope defaults](phase0/surface-inventory.md#L113) | Project picker and saved catalog | Management › Workspace | scope default and defaults | Partial | Compare ordered default selections and scope revision refusals. |
| [114. Admin open and URL](phase0/surface-inventory.md#L114) | Bookmark and project route | Open AIRK Admin | admin open and url | Transport case T2 | The browser bookmark and CLI URL matched in the private Windows fixture. Native browser launch and installed editor entry remain open. |
| [116. Index and usage CLI family](phase0/surface-inventory.md#L116) | Index Library and Activity | Management › Indexes and Jobs | Native named CLI commands and service rpc | Partial | T1 covers usage. Remaining index configuration, jobs, and watch need exact action and pagination cases. |
| [117. Service management CLI family](phase0/surface-inventory.md#L117) | Service, Storage, Recovery, Activity | Management › Service and Jobs | Named service commands | Partial | Setup and uninstall stay installed lifecycle actions. Reconcile UI and CLI against disposable purge and recovery plans. |
| [118. Local model management CLI family](phase0/surface-inventory.md#L118) | Service/Qwen local controls | Management › Scoring | arbiter and workbench settings scoring | Partial | Separate obsolete Arbiter stages from recorded scoring contract. Validate missing weights and independent toggles without downloads. |
| [119. Evidence convenience CLI commands](phase0/surface-inventory.md#L119) | Project Search and legacy guided reads | Workbench Search and legacy Explorer reads | Named evidence commands | Partial | Native CLI remains. V2 must expose the full input set and canonical evidence exports. |
| [129. MCP response detail default](phase0/surface-inventory.md#L129) | Full evidence requests where supported | Existing VS Code MCP default | tools call response mode | Contract | Client preference differs from an explicit request. Compare full and terse payload per operation. |
| [130. Native execution gate](phase0/surface-inventory.md#L130) | Dedicated browser trust and service lifecycle | User-only nativeExecution gate | Explicit executable invocation | Contract | The setting is editor-specific. Verify that global false starts no processes even if workspace true. |
| [131. MCP registration gate](phase0/surface-inventory.md#L131) | Agent endpoint guidance | User setting and provider | agents list and repair | Contract | The server-definition provider is editor-specific. Verify trust and enabled-state combinations. |
| [135. Review test path pattern](phase0/surface-inventory.md#L135) | Legacy Review input | Explorer-only setting | Native test tool filters | Gap | Move the user-controlled classifier to a shared owner and qualify malformed regex. |
| [143. Profile and tracing](phase0/surface-inventory.md#L143) | Agent policy display | Management › Agents native settings | agents settings | Partial | Tie exact revision check and digest to one safe test settings root. |
| [144. Hook event and timeout settings](phase0/surface-inventory.md#L144) | Agent policy display | Management › Agents native settings | agents hooks and settings | Partial | Exercise muted event recording and a client-specific bounded timeout. |
| [150. Local model settings and CPU resources](phase0/surface-inventory.md#L150) | Service and Local scoring controls | Management › Scoring and Service | workbench settings scoring and arbiter | Partial | Validate independent toggles, status, resource limits and missing model behavior. |
| [151. Session map settings](phase0/surface-inventory.md#L151) | Legacy agent tool settings | Management › Agents and legacy Agent facts | map and agents settings | Partial | Add v2 map entry and test per-field budget and parts behavior. |
| [152. Retrieval and Help settings](phase0/surface-inventory.md#L152) | Read-only Agent policy plus Help | Management › Agents | agents settings and tool commands | Partial | Compare actual settings stamps and native reads after revision-checked edit. |
| [154. Project settings](phase0/surface-inventory.md#L154) | Index Library policy panes | Management › Indexes native policy actions | settings and configure | Partial | Check all project configuration views and native apply receipts. |
| [162. Evidence export complete and selected](phase0/surface-inventory.md#L162) | Legacy evidence export, v2 result and record views | Legacy evidence export; v2 management copy/save both formats | Native evidence JSON and record Markdown | Partial | Prove selected and complete exports across v2 evidence and records with exact native receipts. |
| [163. Source-open JSON export](phase0/surface-inventory.md#L163) | Project source viewer | Workbench source opening and legacy verification export | info, read and context | Gap | Expose v2 verification observation export with scope, hash, timestamp and location. |
| [164. Review JSON and Markdown](phase0/surface-inventory.md#L164) | Legacy Review | Legacy Explorer review | Related and covering-tests primitives | Gap | V2 review composite output and selected receipts need real entry points. |
| [165. Catalog and split JSON and Markdown](phase0/surface-inventory.md#L165) | Index Library full inspection and JSON | Management JSON and Markdown | library or service rpc | Partial | Browser catalog JSON and Markdown retain accepted pages, their exact requests and envelopes, and the native continuation. Filtered exports disclose omitted rows. Compare live catalogs. Index split (decision 85) was removed. |
| [166. Usage report JSON, CSV and Markdown](phase0/surface-inventory.md#L166) | Usage format and export controls | Management › Jobs calls usage.document | usage report | Transport case T1 | T1 passed exact JSON, CSV, Markdown and native refusal parity through HTTP, I2 and CLI. Clipboard and save interaction remain open. |
| [167. Saved searches import and export](phase0/surface-inventory.md#L167) | Legacy-only recipes | Legacy Explorer import/export | No v2 recipe CLI found | Gap | Implement strict schema and oversized input refusal with a new v2 round trip. |
| [179. Public find_code](phase0/surface-inventory.md#L179) | Project Search and caller MCP | Workbench Search and MCP | find and workbench find | Partial | Verify full collision cases and missing-member coverage across selected project authority. |
| [180. Public related_code](phase0/surface-inventory.md#L180) | Legacy guided tool | Legacy agent facts and MCP | related and workbench related | Partial | Expose v2 evidence route and prove settings-disabled refusal and multi-root output. |
| [181. Public airk_help](phase0/surface-inventory.md#L181) | Bundled and native Help | VSIX Help and native tool | workbench help and tools help | Partial | Test exact topics and citations on a Help-only setup. Keep chat gated by its owner. |
| [184. Session map and covering tests](phase0/surface-inventory.md#L184) | Legacy guided evidence | Legacy Explorer fact routes | map, tests and tools call | Gap | Expose settings-enabled v2 evidence controls. Preserve non-advertised tool policy. |
| [185. Sixteen native evidence tool families](phase0/surface-inventory.md#L185) | Project Search subset, legacy guided catalog | Workbench Search subset, legacy Explorer catalog | tools call and evidence commands | Partial | Strong native canonical owner. Still need complete new forms and real cross-host input roster; existing tests do not close this row. |
| [186. Parse and read plans](phase0/surface-inventory.md#L186) | Legacy evidence and strategies | Legacy Workbench and Explorer | parse and native plan tool | Gap | Add v2 runnable recipes using retained canonical plan execution. |
| [194. Structural Help](phase0/surface-inventory.md#L194) | Bundled Workbench Help | Bundled VSIX Help | workbench help and tool catalog | Partial | Validate seven structural topics against published citations and aliases. |
| [195. Native product and support Help](phase0/surface-inventory.md#L195) | Bundled and Native Help | Bundled and Native Help | workbench help | Partial | Retain approved Help dispositions and finish real no-project and project-aware cases. |
| [196. On-demand tool Help](phase0/surface-inventory.md#L196) | Workbench Help | Workbench Help | workbench help and tools help | Partial | Check the retained map, tests, find and related guides against native input contracts. |
| [198. Settings and model Help](phase0/surface-inventory.md#L198) | Workbench Help | Workbench Help | workbench help | Partial | Check applicable settings topics and exclude historical stages where decisions retire them. |
| [211. Claude hooks](phase0/surface-inventory.md#L211) | Agents management status | Agents management and configured client | agents hooks and hook CLAUDE | Contract | Capture-only registration contract. Validate exact entries and zero injection on a disposable profile. |
| [212. Codex hooks](phase0/surface-inventory.md#L212) | Agents management status | Agents management and configured client | agents hooks and hook CODEX | Contract | Check retained event caps and removal of additionalContextLimit. |
| [213. Copilot hooks](phase0/surface-inventory.md#L213) | Agents management status | Agents management and configured client | agents hooks and hook COPILOT | Contract | Verify both shell registrations and continued omission of preToolUse. |
| [221. Hook extractors](phase0/surface-inventory.md#L221) | Records and trail consumers | Record consumers | workbench trail | Contract | Extractor is a native boundary. Compare safe metadata and verify private inputs stay private. |
| [228. Failure links and console receipts](phase0/surface-inventory.md#L228) | Run activity target | Run activity target | workbench trail | Partial | Decisions retire injected prose. Qualify surviving selected receipt evidence with safe content rules. |
| [232. Supplied facts, trace and silence controls](phase0/surface-inventory.md#L232) | Records and agent policy | Management agents and records | agents silence, settings and workbench trail | Partial | Check durable trace observations and retired cache disposition without reusing legacy state. |
| [240. Resident service](phase0/surface-inventory.md#L240) | Authenticated I3 and status | I2 status and management | service status and lifecycle | Contract | Single resident is process policy. Exercise exact native startup, peer authority and teardown. |
| [241. Setup lifecycle role](phase0/surface-inventory.md#L241) | Readiness and manual setup guidance | Install and setup commands | Service setup and internal role flags | Contract | Use separate setup qualification for coordinated cleanup and clean break. |
| [242. PDF child](phase0/surface-inventory.md#L242) | PDF citation viewer where indexed | Native source opening | facts and read | Contract | PDF child is native extraction, not a UI action. Verify page locations and process drain. |
| [243. One-shot CLI and silent hook roles](phase0/surface-inventory.md#L243) | User-facing management actions | Verified runner and agent wiring | CLI and hook commands | Contract | Production clients invoke the same native owner. Verify finite execution and no cross-project writes. |
| [244. Per-window owner-watch session](phase0/surface-inventory.md#L244) | Separate browser helper | Verified airk session | Typed session and terminal host | Transport case T1 | T1 passed framed I2 native Admin. Verify window owner-watch loss and installed editor delivery separately. |
| [246. Interactive tools shell](phase0/surface-inventory.md#L246) | No shell surface expected | No shell surface expected | tools shell | Contract | User-opened terminal role. Compare exact tool replies against the one-shot CLI. |
| [249. Legacy launchers and uninstall cleanup](phase0/surface-inventory.md#L249) | No legacy browser launcher | Surviving uninstall cleanup | service uninstall | Contract | Retire only after owner-checked cleanup and zero legacy callers. |

## Executable evidence

- **Windows embedded-inference run.** Both native fixtures passed on the
  same `local-inference` build using the verified static ORT handoff.
  The earlier lightweight run stopped before dispatch at native self-test.
  These cases exercise the isolated service's actual transports. Installed
  VS Code, browser cookie entry, and other platforms have separate gates.
- **T1.** `management_usage_preserves_reports_and_refusals_over_http_i2_and_cli`
  drives authenticated browser HTTP, the real framed I2 native Admin session,
  and the one-shot CLI parser over the control pipe against the same private
  service and project. It compares both complete Admin envelopes and the
  CLI document for exact 30-day JSON, CSV and Markdown requests. It also sends
  an out-of-range day count to preserve the native refusal and retry decision.
- **T2.** `paired_browser_bookmark_reads_record_and_reaches_registered_helper`
  exercises a real browser bookmark and authenticated project after setup
  against the isolated service. It compares retained record disclosure and
  registered-helper behavior at the native browser entry point.
- **Editor rendering.** `management.test.ts` covers complete and selected
  JSON and Markdown, original inputs and outputs, and retry information.
  Markdown embeds exactly the JSON document using a fence wider than any
  backtick run in the result. This check exercises the formatter and message
  parser. Installed editor and clipboard interaction remain separate.
- **Remaining release case.** Run the complete native reads selection with
  its provisioned model and matched runtime, then drive the browser and
  installed VS Code controls using the same immutable scope. Compare every
  supplied selector and result field, first and continued pages, partial
  coverage, error code, native response and retry delay. For export cases,
  capture complete and selected clipboard and saved-file bytes from both
  hosts and disclose omitted selections. For writes, use only isolated
  profiles and verify the original receipt without replay. [Parity validation](../../product/interfaces/read-interface-parity.md)

## Work packets and Explorer retirement

Row numbers refer to the Preserve inventory above. Each of the 79 Partial,
Gap, and Contract rows has one primary packet. Packet owners coordinate
changes with the listed consumer layers. The CLI is currently named
`airk`. Apply the existing native contracts and generated consumers.
Dependencies are integration order. Seats can develop independent packets
against the same reviewed native fixtures while their prerequisites land.
Dispatch Scope, Service, Agents, and Runtime first. Keep shared controller
changes in packet-owned modules, or sequence them through a single owner.
Regenerate common Admin assets after the corresponding sources are integrated.

**Blocks** means the last Explorer entry, consumer, or safety boundary for the
row stays until the packet passes. **Defer** applies only to Explorer
retirement. Those rows remain on their own release or platform checklist and
their existing entry points stay available. If a deferred row's surviving
entry point or native owner changes during removal, qualify it before deleting
the caller. Row 61 is already implemented and still needs its live recovery
journey. The four T1/T2 rows retain their separate transport receipts.

### WB-MGMT-SCOPE · Scope ownership and switching

**Owner** Native service, with the airk CLI, Browser Admin, and VS Code management as consumers.\
**Blocks** 54, 80, 109, 113.\
**Dependencies** None.

Make Project selection, explicit index and set selection, and saved defaults
use the same native read-scope owner. Exercise two indexed roots containing
the same relative path and one unindexed root. Switch the selection in each
host, reopen the default in a new session, and compare native grants, root
coverage, revisions, and missing-member detail. Present a stale selection and
a foreign cursor, then close the genuine window owner and verify refusal or
lease cleanup. Changing or losing read scope must preserve the write-root
binding of an already admitted turn. [Scope and owner parity](../../product/interfaces/read-interface-parity.md)

### WB-MGMT-CATALOG · Overview, index library, and source settings

**Owner** Browser Admin, with the native service owning catalog operations, and VS Code management and the airk CLI consuming them.\
**Blocks** 37, 55, 56, 107, 116, 154, 165.\
**Dependencies** WB-MGMT-SCOPE.

Use real Index Library and management entry points to open the overview,
browse with continuation, create an index and set, inspect source status,
add and remove a source, pause and resume, and review a policy change
and recovery in disposable roots. Compare exact request bodies and full
native health, catalog, progress, worker, project settings, and receipt
documents. Compare a stale revision refusal and original receipt recovery.
Exercise complete and filtered JSON and Markdown exports across a two-page
catalog, then repeat with a failed reload and source movement. Include the
CLI commands for each operator action represented here. Route job controls
and reports to WB-MGMT-SERVICE. [Native catalog ownership](../../../crates/airk-service/src/service_runtime/CONTRACT.md)

### WB-MGMT-SERVICE · Jobs, logs, service health, and recovery

**Owner** VS Code management, with Browser Admin and the airk CLI consuming native service operations.\
**Blocks** 57, 59, 95, 117.\
**Dependencies** None.

From the new Jobs and Service surfaces and the CLI, inspect a stopped and a
ready service, an accepted job, its retry successor, cancellation, paged events
and client requests, and scoped logs and usage. Compare full status, typed
errors, retry delays, and original identities. Exercise a reviewed cache or
closed-log purge and recovery plan on a disposable service root. Lose a
response after dispatch and recover by the original receipt, with zero replay.
Retain the editor lifecycle and trust commands at their verified owner.
Use the usage T1 receipt for report bodies and refusals. Installed setup and
uninstall qualification belongs to WB-MGMT-RUNTIME. [Admin action custody](../../../crates/airk-https/src/admin_plane/CONTRACT.md)

### WB-MGMT-EVIDENCE · Query, code, documents, and citations

**Owner** Browser Admin, with VS Code management implementing the IDE-native entry points and the native service owning the reads.\
**Blocks** 38, 41, 42, 43, 44, 45, 46, 74, 76, 99, 163, 179, 185.\
**Dependencies** WB-MGMT-SCOPE.

Drive one reviewed request roster through Browser Project Search, editor
Workbench Search and Evidence, and the airk CLI using equivalent scoped
inputs. Include hybrid filters, code symbols and textual references,
relationships in both directions, outlines, document facts with cell and page
locations, and batch citation checks for valid, changed, moved, and missing
sources. Compare original inputs and full native result and continuation,
including line basis, extraction limits, coverage, and source-open verification
with hash, publication, and location. Verify the editor selection command
routes the normalized selection to one read. Provide the operation roster and
fixture to WB-MGMT-CLI and WB-MGMT-EXPORTS. [Evidence parity selections](../../product/interfaces/read-interface-parity.md)

### WB-MGMT-IMPACT · Changes, impact, covering tests, and agent facts

**Owner** VS Code management, with Browser Admin supplying explicit path or diff input and the native service owning fact reads and settings.\
**Blocks** 47, 48, 49, 50, 77, 135, 151, 164, 180, 184.\
**Dependencies** WB-MGMT-SCOPE, WB-MGMT-EVIDENCE.

Use the same changed-file set from staged and unstaged changes in the editor,
explicit paths or a unified diff in the browser, and the CLI. Compare retained
native results and complete and selected review exports, including candidate
labels, truncation, readiness, and the editor's dirty-buffer or browser's
manual-input disclosure. Verify that a custom test-path pattern is applied
consistently and that an invalid pattern refuses. Compare tagged disabled
and enabled results for the session-map, covering-tests, and related-code
reads. Exercise window scope across a missing index and confirm zero tests
run. [On-demand tools decision](decisions.md)

### WB-MGMT-CLI · Complete operator commands for native evidence

**Owner** airk CLI, consuming the native service's reviewed operation and input roster.\
**Blocks** 108, 119.\
**Dependencies** WB-MGMT-EVIDENCE, WB-MGMT-IMPACT.

Cover each new Workbench evidence action with a discoverable command or an
explicitly documented equivalent command path. Drive the whole reviewed
input roster through the real CLI parser and control/session transport.
Assert full JSON, readable operator output, limits, continuations, and typed
errors including readiness and retry detail against I2 and I3 results.
Keep the CLI shell's process and ownership checks in WB-MGMT-RUNTIME.
[Decision 18](decisions.md) · [CLI owner](../../../crates/airkctl/src/contract/CONTRACT.md)

### WB-MGMT-EXPORTS · Complete and selected evidence and record exports

**Owner** Browser Admin, with VS Code management and the airk CLI as consumer layers.\
**Blocks** 75, 162.\
**Dependencies** WB-MGMT-EVIDENCE, WB-MGMT-IMPACT.

Load two accepted native pages with citations and one suppressed or missing
member. Copy and save the complete result, then a selected subset, in JSON
and Markdown from both new UI entry points. Compare saved-file and clipboard
content with CLI output and the exact originating request and response.
Retain publication, locators, limits, and omitted-row disclosure. Include a
failed continuation with the prior accepted page retained and a refusal
containing native error details. The catalog receipt exports remain
with WB-MGMT-CATALOG. [Export and transport validation](../../product/interfaces/read-interface-parity.md)

### WB-MGMT-RECIPES · Saved queries and reviewed read plans

**Owner** airk CLI, with the native service owning durable recipe or record state and both UI layers owning selection and review.\
**Blocks** 39, 51, 78, 167, 186.\
**Dependencies** WB-MGMT-EVIDENCE.

Save, rerun, export, import, and delete a filtered search across a new
workspace. Round-trip exact arguments and reject malformed or oversized
imports. Run bug, API, and explain recipes against the same pinned
publication. Compare bounded native read receipts, previewed inputs, and
assembled evidence from real UI and CLI entry points. Assert zero agent
starts before Send. Use the approved v2 state owner or surface a missing
state contract to the coordinator before persisting a new format.
[Phase 4 preservation scope](implementation-plan.md#phase-4--complete-the-release-scope-and-retire-the-old-ui)

### WB-MGMT-AGENTS · Agent connections, policy, and settings

**Owner** VS Code management, with native service and airk CLI owners for policy, exact config mutations, and receipts. Browser Admin consumes the permitted read views and directs privileged actions to the owner.\
**Blocks** 58, 96, 112, 143, 144, 152.\
**Defer** 131. The VS Code MCP registration provider is an extension-owned setting with a surviving contribution outside Explorer. Preserve its provider and qualify its disabled and untrusted states in the VSIX checks.\
**Dependencies** None.

Use disposable agent configuration profiles to list and inspect the endpoint,
connect, repair, and remove exact entries. Compare complete receipts and
manual configuration guidance for CLI and editor. On read-only browser policy
attempts, compare the typed owner refusal. Change one allowlisted setting
under its expected revision and compare the settings digest and post-change
read. Refuse an old revision without changing bytes. Confirm sign-in
disclosure is observed only by the explicit picker action and separate it
from connection success. [Agent configuration owner](../../../crates/airk-ipc/src/agent_clients/CONTRACT.md)

### WB-MGMT-RECORDING · Silent hooks and retained observations

**Owner** Native service, with the airk CLI owning vendor hook registration and both UI layers reading visible observations.\
**Blocks** 228, 232.\
**Defer** 111, 211, 212, 213, 221. These are native hook entry, registration, and extraction contracts with independent callers. Keep the native hook suite and exact vendor registrations through removal.\
**Dependencies** WB-MGMT-AGENTS.

Exercise a supported capture-only hook in each disposable vendor profile.
Compare retained Run activity and trail views across the new surfaces.
Preserve allowed receipt evidence while verifying blank hook output, bounded
completion, event opt-out, and private content omission. Include failures that
formerly surfaced through injected links. A deferred registration matrix
still verifies Claude and Codex event limits and Copilot's approved shell
forms. [Silent hooks and Bearing retirement decisions](decisions.md)

### WB-MGMT-SCORING · Local scoring and resource settings

**Owner** Native service, with Browser Admin, VS Code management, and the airk CLI as consumers.\
**Blocks** 118, 150.\
**Dependencies** WB-MGMT-SERVICE.

From each replacement, read the default off state, change Search and Screen
context scoring independently, and exercise absent and unsupported model
states. Compare the complete model status, policy, resources, scoring refusal,
and readiness details. Use the sealed runtime for installed model and device
qualification. Keep removal and recovery behind their established review and
receipt operations. [Workbench scoring decisions](decisions.md)

### WB-MGMT-HELP · Help, walkthroughs, and editor entry points

**Owner** VS Code management, with Browser Admin and the airk CLI consuming release Help from the native owner.\
**Blocks** 60, 101, 181, 194, 195, 196, 198.\
**Dependencies** WB-MGMT-CATALOG, WB-MGMT-SERVICE, WB-MGMT-EVIDENCE, WB-MGMT-IMPACT, WB-MGMT-CLI, WB-MGMT-RECIPES, WB-MGMT-AGENTS, WB-MGMT-SCORING.

Open Help before setup in both hosts and CLI. Compare searchable topics,
native command and tool citations, first-query delivery, and guidance at the
replacement entry points. Repoint the Activity Bar, walkthrough, and preserved
editor commands only after their targets have acceptance receipts. Keep
project-aware observations explicit. Qualify Help chat separately before any
client can offer it, including no children and the original 20 attempted-edit
trials. Unsupported clients can retain their guide-only Help. [Help plan](help-plan.md)

### WB-MGMT-BOUNDARY · Browser trust and legacy extension handoff

**Owner** Native service for HTTP admission and replay, with Browser Admin and VS Code management owning entry-point wiring and the airk CLI owning launch.\
**Blocks** 64, 130, 249.\
**Dependencies** WB-MGMT-SCOPE.

Exercise the real browser bookmark with and without valid local authority,
then verify Host, Origin, peer and Fetch checks, accepted same-account launch,
and rejected crossed ownership. Drive event replay, overflow, reconnect and
service replacement with explicit gaps and zero automatic replay. In the
editor, verify that User-level native execution off wins over workspace
settings and starts no native process. Confirm zero old launcher callers
after compile and package inspection. Exercise supported uninstall cleanup
through its surviving owner before deleting any legacy launcher. Reuse the
T2 bookmark case and qualify other supported platforms separately.
[Decision 25](decisions.md) · [Admin server contract](../../../crates/airk-https/src/admin_plane/CONTRACT.md)

### WB-MGMT-RUNTIME · Independent process and platform checks

**Owner** Native service and airk CLI, with VS Code management retaining its existing provider preference.\
**Defer** 129, 240, 241, 242, 243, 246. The detail setting, resident service,
setup role, PDF extraction child, one-shot CLI, and interactive tools shell
have surviving entry points or native lifecycle owners outside Explorer.
Their original release and platform gates still apply.\
**Dependencies** None.

With the approved isolated runtime and selected fixture, check full versus
terse output with an explicit override, single-resident startup and exact
teardown, setup cleanup, PDF child exit with retained page citations, finite
one-shot and silent hook invocations, and byte-equivalent native tool output
from the CLI shell and one-shot command. Keep platform-specific refusals,
job witnesses and lifecycle evidence in the owning native receipts.
[Installed qualification](implementation-plan.md#installed-journeys)
