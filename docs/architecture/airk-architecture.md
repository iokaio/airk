# AIRK Architecture

AIRK indexes approved code and document folders with one resident service, `airksvc` (entry point in `airk-cli`). The command-line client, `airk` (in `airkctl`), browser and VS Code read through service interfaces. Coding agents use the six scoped MCP tools over loopback. Clients share the service's [combined evidence reads](../../crates/airk-service/src/service_runtime/evidence_read.rs). Indexes are derived from the original sources. Trim uses deterministic retrieval, replacing the model-based retrieval and scoring of 1.9.

- **Clients:** Browser Workbench and Admin, VS Code and the CLI read through service interfaces. Coding agents use the [public MCP tools](../product/interfaces/mcp.md) through the loopback gateway.
- **Service and worker:** The service owns admissions, scope, jobs and the resident project workers. The source watcher is supervised separately within the service. [Process ownership](process-model.md)
- **Index:** Ingest reads eligible source files, Store publishes and protects derived state, and Kernel runs canonical retrieval. [Component contracts](#component-contract-map)

The diagrams retain the 1.9 architecture, including its per-window helper and model paths. Refer to the prose and current component contracts for Trim. [AIRK 1.10.0 release notes](../releases/release-1.10.0.md)

## Principles and vocabulary

AIRK separates **source authority**, **derived state**, **permission** and
**presentation**. Source authority means the user's original files are the
reference bytes. Derived state means extracted text, facts and search postings can be rebuilt from those files. Permission means a native service
owner has admitted a particular caller and selection. Presentation means a
client may summarize an admitted result without becoming its authority.

An **index** has an immutable native identity, source roots and an independently
published current view. An **index set** is a named selection of indexes, not a
merged store. A **publication** identifies one observed indexed revision; it
does not mean the live workspace has stopped changing. A **namespace** binds a
catalog to its owning installation/state. A **grant** is native authority to
read a selection under an owner and lifetime. An index name, file path or saved
preference is not a grant.

Ingest checks the source again when it opens it. It walks an approved root read-only, refuses redirected path components and non-files, and checks file identity and size or change observations before using bytes. Windows holds the relevant handles during the read. Detection of replacement or a concurrent change can fail the scan and leave the previous publication. These checks do not make a transactional snapshot of a live filesystem. [Source-read implementation](../../crates/airk-ingest/src/source_read.rs) · [Source-scope contract](../../crates/airk-ingest/src/source_scope/CONTRACT.md)

The boundaries have practical consequences:

- Clients call the service. The service owns index storage.
- The service owns jobs after a UI window closes. A canceled caller does not
  prove accepted native work stopped.
- Canonical result bodies preserve source locations, errors and uncertainty.
  A successful transport exchange is not a completeness or freshness claim.
- Budgets limit the original operation; nested calls cannot reset them.
  Unknown work remains charged until its owner observes settlement.
- Destructive operations need actual ownership proof. A familiar pathname or
  executable name is insufficient permission to remove it.

## 1. People, agents and the product

![People use the shared browser/editor UI or airk; external AI agents request scoped evidence over loopback HTTP; all paths reach the AIRK service.](images/01-product-interaction.png)

[Open full-size PNG](images/01-product-interaction.png)

The browser and editor share Admin and Workbench. Workbench offers **Overview**, **Find** and **Map change**. The editor can open cited files. `airk` provides commands, diagnostics and reviewed setup. External agents connect directly to the loopback `/mcp` endpoint, which takes no token. [VS Code guide](../product/setup/vscode-extension.md)

### Typical journeys

**A person prepares a source.** They install/verify the native pair, create an
index from an explicit source selection, review its setup and readiness, and
run indexing. They then select existing indexes or sets in Search. Changing
Search selection does not create an index. Progress, paused jobs, failures and
actual readiness are exposed by the native job/catalog owners.

**An AI agent asks a question.** The user reviews the MCP entry in **Agent setup** in Admin or VS Code Management, or with `airk mcp connect`. The configured scope takes precedence over the workspace default saved with `airk group default`. Folder sharing and path exceptions govern access. Admin **Usage** shows counts from the calls AIRK receives. [MCP setup](../product/setup/agent-integration.md)

**A person reviews evidence.** Search and guided tools expose native results
alongside readable citations. Review can assemble an impact and test checklist. Saved citations identify the indexed publication used for each observation.

**A person changes service state.** Admin or `airk` requests a native
management operation. Admission, immutable preparation, confirmation and
recovery belong to that operation's native owner. If submission may have
executed but its reply is lost, the UI retains the original identity and offers
only supported same-operation observation/recovery. A fresh key or automatic
resubmission is not recovery.

Owners: [shared UI contracts](../split/contracts.md), [I2
contract](../../crates/airkctl/src/contract/CONTRACT.md), [I3
contract](../../crates/airk-https/src/admin_plane/CONTRACT.md).

## 2. Processes and protocol planes

![The matched airksvc and airk executables, per-window helper, browser and agent connections, and owners inside one resident airksvc process.](images/02-processes-and-planes.png)

[Open full-size PNG](images/02-processes-and-planes.png)

The installed native distribution is a **matched pair: `airksvc` and `airk`**.
`airksvc` is the service executable. Its ordinary no-argument entry starts or
observes the installed service; user command parsing belongs to `airk`.
Exactly one service stays resident per user and installation. Stable, preview
and custom installations have separate ownership. Index, query, cleanup,
source-watch owners run inside that service, with bounded
thread/runtime/resource ownership.

The editor runs scoped CLI requests and uses native Admin operations. Temporary native processes handle installer steps. The supported document adapters and file limits are listed under [Formats](../product/indexing/formats.md).

| Boundary | What crosses it | Owning implementation |
|---|---|---|
| I1 | Same-user local control requests, scoped reads and private native Admin calls | [IPC framing and peer admission](../../crates/airk-ipc/CONTRACT.md) |
| I2 | CLI results, exit codes and reviewed request identities | [airk contract](../../crates/airkctl/src/contract/CONTRACT.md) |
| I3 | Browser Admin HTTP authentication, operation admission and envelopes | [AdminPlane](../../crates/airk-https/src/admin_plane/CONTRACT.md) |
| Evidence HTTP / MCP | Scoped read tools and cited results | [Read-surface parity](../product/interfaces/read-interface-parity.md), [MCP adapter](../../crates/airk-mcp/src/remote/CONTRACT.md), [evidence executor](../../crates/airk-service/src/service_runtime/evidence_read.rs) |

Editor management uses the same native Admin owner through a private I1/I2
bridge; it does not forge browser HTTP credentials. Cookie/anti-forgery custody
stays in Rust and is excluded from public results. The [native Admin
contract](../../crates/airk-core/src/native_admin/CONTRACT.md) defines bounded
chunking, original deadlines, cancellation, session replacement and honest
unknown outcomes. A lost reply does not authorize automatic mutation replay.

Control work and evidence work have separate bounded admission lanes. A worker is an in-process native owner with its own
runtime and leases, not a new public executable. If accepted work cannot be
observed to drain, its circuit can refuse new work while its resources remain
owned. Killing a UI does not make those resources available for reuse.

The protocol planes solve different problems. I1 authenticates the local OS
peer and frames native control. I2 binds the CLI/session caller contract,
request identities, events and exit/error conventions. I3 authenticates
browser management requests and enforces its operation/confirmation rules.
MCP exposes evidence tools to compatible clients. An adapter may carry the
same canonical result across a boundary without creating another query owner.

## 3. Native components and dependency direction

![Selected production dependencies from the thin entry and service owners through canonical MCP and Kernel to ingest, store and retrieval, with independent Core and Process foundations.](images/03-native-ownership.png)

[Open full-size PNG](images/03-native-ownership.png)

The process boundary and the crate boundary are different. `airk-service`
composes the resident product. `airk-https` owns HTTP/Admin adapters;
`airk-frontend` owns scoped client/composition paths; `airk-supervisor` owns
in-process worker lifetime. Catalog mutations, installation,
host adapters and endpoint contracts have separate owners. These are Rust
components inside the matched native product, not separately deployed services.

`airk-mcp` owns the MCP adapter, bundled Help and the reads that a private
worker runs on one index. The combined evidence executor is in `airk-service`,
and Core defines the six agent tool schemas. Kernel owns
collection-scoped execution, publication, gathering and plans. Ingest owns
discovery/extraction; Store owns persisted state and its native filesystem
ownership; Retrieval owns retrieval algorithms. Core and Process have no AIRK dependencies. `airk`
depends only on Core, Process and IPC among AIRK crates, and does not open
Kernel stores. The figure deliberately selects edges for readability; the
following inventory records all direct production AIRK edges in these crate
manifests, including optional and target-specific dependencies, excluding
development dependencies. It is not a feature-resolution or linker graph.

<a id="the-19-crate-owners"></a>
### Native crate owners

| Crate | Owned responsibility |
|---|---|
| `airk-core` | Shared typed identities, artifacts, budgets, citations, service/catalog and install contracts; pure validators. |
| `airk-process` | Raw native process containment, object/directory identity, bounded platform commands and low-level OS adapters. |
| `airk-host` | Shared host-facing install/layout, checkpoint, native-command and original read-clock adapters. |
| `airk-endpoint` | Endpoint and Admin admission contracts, typed routes and response-boundary definitions. |
| `airk-ipc` | Same-user native endpoints, peer checks and bounded length-prefixed I1 frames. |
| `airk-ingest` | Ignore-aware discovery, hashing, extraction, parsing, chunks and original document locations. |
| `airk-store` | Persisted catalogs/current state, SQLite/FTS5, leases, locks, quotas, journals and guarded filesystem ownership. |
| `airk-retrieval` | Deterministic retrieval algorithms. |
| `airk-kernel` | Index-scoped execution, publication, retrieval/rank fusion, bounded gathering and Workbench plans. |
| `airk-mcp` | MCP SDK adapter, bundled Help, result conversion and the private worker's reads on one index. |
| `airk-catalog-control` | Native catalog mutations, setup/index jobs and revision/ownership-controlled management. |
| `airk-installer` | Native installation/replacement adapters and predecessor ownership/retirement responsibilities. |
| `airk-supervisor` | In-process worker lifecycle, admission and service execution/resource supervision. |
| `airk-frontend` | Service-side clients, scope resolution, combined composition and canonical read adapters. |
| `airk-https` | Loopback HTTP ingress, browser/native Admin handlers, sessions and bounded response delivery. |
| `airk-service` | Resident composition, native dispatch, source policy and private setup/login roles. |
| `airk-cli` | Service entry and private native role admission. |
| `airkctl` | User commands, I2 sessions, native client custody and reviewed agent-configuration editing. |

These are code owners, not deployment units. Browser/editor packages consume
Rust-generated contracts and shared presentation/validation algorithms; they
do not implement another native catalog, source authority or model worker.

### Direct production dependencies

<!-- native-dependencies:start -->
| Crate | Direct production AIRK dependencies |
|---|---|
| [airk-catalog-control](../../crates/airk-catalog-control/Cargo.toml) | `airk-core`, `airk-host`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store` |
| [airk-cli](../../crates/airk-cli/Cargo.toml) | `airk-catalog-control`, `airk-core`, `airk-endpoint`, `airk-frontend`, `airk-host`, `airk-https`, `airk-installer`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-service`, `airk-store`, `airk-supervisor` |
| [airk-core](../../crates/airk-core/Cargo.toml) | None |
| [airk-endpoint](../../crates/airk-endpoint/Cargo.toml) | `airk-core`, `airk-host`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store` |
| [airk-frontend](../../crates/airk-frontend/Cargo.toml) | `airk-catalog-control`, `airk-core`, `airk-endpoint`, `airk-host`, `airk-installer`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store`, `airk-supervisor` |
| [airk-host](../../crates/airk-host/Cargo.toml) | `airk-core`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store` |
| [airk-https](../../crates/airk-https/Cargo.toml) | `airk-catalog-control`, `airk-core`, `airk-endpoint`, `airk-host`, `airk-installer`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store` |
| [airk-ingest](../../crates/airk-ingest/Cargo.toml) | `airk-core`, `airk-process` |
| [airk-installer](../../crates/airk-installer/Cargo.toml) | `airk-catalog-control`, `airk-core`, `airk-endpoint`, `airk-host`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store` |
| [airk-ipc](../../crates/airk-ipc/Cargo.toml) | `airk-core`, `airk-process` |
| [airk-kernel](../../crates/airk-kernel/Cargo.toml) | `airk-core`, `airk-ingest`, `airk-retrieval`, `airk-store` |
| [airk-mcp](../../crates/airk-mcp/Cargo.toml) | `airk-core`, `airk-kernel` |
| [airk-process](../../crates/airk-process/Cargo.toml) | None |
| [airk-retrieval](../../crates/airk-retrieval/Cargo.toml) | `airk-core` |
| [airk-service](../../crates/airk-service/Cargo.toml) | `airk-catalog-control`, `airk-core`, `airk-endpoint`, `airk-frontend`, `airk-host`, `airk-https`, `airk-installer`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store`, `airk-supervisor` |
| [airk-store](../../crates/airk-store/Cargo.toml) | `airk-core`, `airk-process` |
| [airk-supervisor](../../crates/airk-supervisor/Cargo.toml) | `airk-catalog-control`, `airk-core`, `airk-endpoint`, `airk-host`, `airk-installer`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store` |
| [airkctl](../../crates/airkctl/Cargo.toml) | `airk-core`, `airk-ipc`, `airk-process` |
<!-- native-dependencies:end -->

The manifests and [boundary gate](../../scripts/dev/boundary_check.py) remain
the enforcement sources; this explanatory inventory creates no new permitted
edge. Follow the [component contracts](#component-contract-map) for current ownership. The [pre-split architecture reference](architecture.md) and [split decisions](../split/split-plan.md) record how the boundaries changed.

## 4. Read-only sources and derived publication

![Read-only source discovery and extraction produce staged derived artifacts; Kernel publishes an isolated current view; Store supplies lexical and DiskANN-backed state to leased readers.](images/04-source-and-publication.png)

[Open full-size PNG](images/04-source-and-publication.png)

A reviewed source root passes native identity, traversal, ignore and privacy
policy checks before capture. Ingest hashes and extracts bounded artifacts,
facts, chunks and original document locations. Derived staging and publication
write only AIRK-owned state. The durable publication journal and current-view
owners govern application and recovery; readers retain scoped publication and
object leases. Maintenance cannot treat a pathname alone as proof that an
object is safe to delete.

The lexical backend is SQLite/FTS5. Readiness and coverage describe the evidence in the current publication.

Original sources remain unchanged. Saved-source verification is a separate
bounded observation of cited files, not permission to write the workspace.
AIRK-private roots are excluded from evidence capture. Agent setup and installation can write their separately reviewed destinations.

Owners: [source admission](../../crates/airk-ingest/src/source_scope.rs),
[source policy](../../crates/airk-core/src/source_policy.rs), [Store filesystem
contract](../../crates/airk-store/src/store_fs/CONTRACT.md),
[current Kernel](../../crates/airk-kernel/src/current.rs),
[reviewed configuration edits](../../crates/airk-ipc/src/agent_clients/CONTRACT.md).

## 5. Canonical queries and delivery

**The figure shows AIRK 1.9.** AIRK 1.10 has no gte scoring step.

![One admitted read feeds canonical per-index retrieval, optional built-in gte scoring of a bounded candidate prefix, whole-selection composition, source verification and guarded delivery.](images/05-query-and-answer.png)

[Open full-size PNG](images/05-query-and-answer.png)

CLI/session, MCP, Admin and Workbench read paths converge on canonical native
handlers. Their adapters preserve supported arguments and full outputs:
publication identity, original citations, provenance, readiness, coverage,
continuations, partial results, errors and retry details. A renderer summary
is not the export authority. The [parity
matrix](../product/interfaces/read-interface-parity.md) distinguishes handler evidence from actual
transport and packaged-client qualification.

A combined read uses one original deadline and cancellation context. The
combined reply preserves member results, the publication vector, ranking,
accounting and delivery metadata. Saved-source verification uses a shared
budget and applies the selected Report, Require or Off mode. The transport
checks the original source grant before handing off the result.

Search and Map change use the service's deterministic retrieval and rules. The six MCP tool names and their argument schemas are defined in Core. [Canonical evidence reads](../../crates/airk-service/src/service_runtime/evidence_read.rs) · [Agent tool schemas](../../crates/airk-core/src/agent_tools.rs)

## 6. Scope, trust and isolation

![Agent per-call scope, editor W4 grants and Admin A2 grants remain separate authority owners; native enforcement preserves installation and immutable-index isolation.](images/06-scope-and-trust.png)

[Open full-size PNG](images/06-scope-and-trust.png)

MCP uses the configured connection scope or the saved default for the client's workspace. If neither resolves, a project call returns `scope_required`. A local process admitted under the same OS account can request evidence from folders shared with AI agents. The folder's access setting and path exceptions apply before delivery. [Sharing and agent setup](../product/setup/agent-integration.md)

The editor's W4 grant binds its live window lease and checked catalog
selection. Browser Admin admits each request's explicit selection at the
current catalog revision and holds that grant through delivery. Every
continuation receives a fresh grant under the same admission checks.
A browser that opens Admin or Workbench holds a signed session cookie, which
lasts less than 400 days. Sign-out ends all browser sessions at once; if AIRK
cannot save it, an old cookie in another browser can work after a restart. The [Admin HTTP
contract](../../crates/airk-https/src/admin_plane/CONTRACT.md) defines it. Native Admin
through the editor bridge binds A2 to its own session.
Lease/session end, replacement, service restart and revocation have explicit
native consequences. The service checks namespace, immutable index, actual
worker authority, publication and source policy. Combined replies retain the
complete member publication vector: permission for one member cannot authorize
another.

Authorizing an evidence scope and confirming a destructive management action are separate decisions. Neither a loopback
connection nor shared UI presentation merges
those permissions. See the [split authority
contracts](../split/contracts.md), [Admin admission
contract](../../crates/airk-endpoint/src/admin_contract/CONTRACT.md) and
[native Admin custody](../../crates/airk-core/src/native_admin/CONTRACT.md).

## 7. Installation, updates and offline operation

Installation is a native transaction, not copying a binary over a live store.
The placed payload inventory binds the matched executables, version, platform,
Admin assets, file digests and signing facts. An owner-private setup operation
has one immutable identity. The native install owner verifies locations and
actual predecessor ownership, drains owned processes, verifies placement,
writes the install record and publishes the fixed install pointer last.
Concurrent clients cannot independently repeat that same replacement.

The install record describes what was installed; the pointer selects that
verified installation. Neither file's existence alone proves safe native
ownership: readers also verify exact paths, image bytes, links and applicable
platform signing/permission facts. Startup uses the installed service image;
the optional VS Code extension is a client distributed separately.

Setup verifies the existing installation before any replacement. Compatible upgrades use the recorded installation. A managed 1.9 replacement keeps the verified program location and builds new indexes in fresh storage after the user approves source folders. Earlier Workbench records stay on disk. Uninstall and data purge are separate actions. [Installation and recovery](../product/setup/service-installation.md)

The portable ZIP runs from its extracted folder and uses its own storage.
Its launcher verifies the packaged runtime and leaves login startup and
system trust alone. Standard
wrappers have platform-specific startup, PATH/link and trust behavior with
separate ownership receipts. Consent, unsupported OS facilities and actual
failures remain visible. No diagram claims all of those installed paths are
qualified on every target.

Bundled Help works offline. A release VSIX contains the matching standalone installer for its platform. Setup refuses retired portable registrations and preserves the extracted files. [Retired portable registrations](../product/setup/service-installation.md#retired-portable-registrations)

## 8. Data, privacy, proof and model limits

AIRK owns derived index/state roots, protected credentials, bounded diagnostic
records and native operation receipts. The user's source workspaces remain
read-only to indexing/retrieval. Explicit agent-configuration editing and
installer operations have their own narrow write targets and ownership rules;
they are not exceptions allowing arbitrary source writes. Source admission
also excludes AIRK-private state, retained edit archives and forbidden alias
paths. Ignore defaults are convenience policy, not a guarantee that all secrets
in arbitrary source files will be detected.

The service listens on loopback over plain HTTP. Same-account peer and Host checks apply to both browser and agent routes. Browser requests use local credentials. MCP uses folder sharing, path exceptions and the selected scope. [Local HTTP API](../product/interfaces/local-http-api.md)

A citation identifies an indexed revision and an original source location. Verify a citation with `airk verify <reference>` to check its saved source. Coverage, freshness and verification describe separate observations. A saved-source check cannot inspect unsaved editor buffers. [CLI verify](../cli-reference.md#airk-verify)

**Agent usage.** AIRK stores the UTC day, client family, tool, folder identity and call and failure counts for up to 30 days. Agent setup reviews changes to AIRK's MCP entry or skills. AIRK starts, contacts and searches for no agent program. [Usage](../product/usage/usage-reporting.md)

Routine usage aggregates are bounded and content-free; they do not turn source
text or prompts into external telemetry. Explicit diagnostics, exports and
authorized local evaluation traces can contain original content and need
private handling. AIRK's local architecture implies no cloud provider,
external database or downstream agent service. A user may choose a separate
AI client; that client's own transmission/data policy is outside AIRK's local
store boundary.

**Implementation is not qualification.** A compiled handler, rendered UI,
verified asset or successful smoke test proves only its measured boundary.
Actual transport parity compares complete equivalent inputs/results. Installed
journeys cover real processes, ownership and cleanup on identified artifacts.
Model qualification additionally requires frozen quality/uncertainty,
downstream task, resource and platform gates. The original failed model gate
remains failed; later development work cannot relabel it. This guide makes no
release, universal hardware-support, independent accuracy or turn-saving claim.

## 9. Terms used in this guide

| Term | Meaning |
|---|---|
| Canonical handler | The single native implementation that validates a read and produces its complete result. |
| Scope | The specific native-authorized index selection for the original caller and lifetime. |
| Immutable index ID | An index identity that cannot be replaced by a friendly name or another root. |
| Publication vector | The complete list of selected members and their observed publication identities. |
| Citation | A source location tied to indexed evidence; not by itself a live-file freshness proof. |
| Lease / pin | Held native ownership preventing premature reuse/removal while accepted work still depends on an object. |
| Absolute deadline | The original attempt's expiry; queueing and child calls cannot restart its duration. |
| Reservation | Capacity held for admitted work, including uncertain work whose completion has not been observed. |
| Receipt | A retained native observation/result bound to the original operation/source/artifact; not automatically a replay capability. |
| Journal | Durable transition state used to settle or resume an interrupted owned operation. |
| CAS | Compare-and-swap: publish a mutation only if the expected native revision still matches. |
| FTS5 | SQLite full-text-search indexing for the lexical path. |
| DiskANN | Vector-search design retained in the AIRK 1.9 diagrams. AIRK 1.10 uses lexical retrieval. |
| Calibration | Measured policy/threshold preparation for a specified model/task; not evidence of independent final qualification. |
| Admission / delivery fence | Native checks at work acceptance and at actual result delivery; a renderer cannot replace them. |
| Qualified artifact | An identified build/package with the required checks actually observed, not merely current source. |

## Diagram sources and regeneration

Every image above links to an actual PNG under [images](images/). Editable
vector sources are retained under [images/sources](images/sources/); they
contain no external image, network or private-state reference. The deterministic
[generator](render_diagrams.py) uses Python's standard library and ImageMagick
7's SVG rasterizer with explicit [print layouts](diagram_layouts.py). It emits
3200 x 2100 PNGs with 44-pixel body text and a
[render manifest](images/render-manifest.json) with tool identity, dimensions
and source/output hashes:

```powershell
python docs/architecture/render_diagrams.py
python docs/architecture/build_docx.py
python docs/architecture/inspect_docx.py
```

Use the same renderer version and Segoe UI font for byte-identical PNGs;
fallback fonts can change glyph metrics and raster bytes. SVG layout and
explicit arrow endpoints are reproducible without a layout-engine heuristic.
Regeneration does not build AIRK or open indexes, models, credentials or live
service state. Review the owning source/contracts when changing the diagrams;
updating a picture is not validation of a new capability.

The optional Word builder produces a standalone landscape print/share document.
The generated Word file is not retained in the repository.
It embeds all six 3200 x 2100 PNGs, preserves their aspect ratio and gives each
figure its own US Letter landscape page. Body text is 11 pt, with half-inch
left/right and 0.45-inch top/bottom margins, repeated table headers and numbered
footers. The Word builder uses existing Pandoc plus Python's standard-library
OOXML finishing; python-docx and network downloads are not required. Source
references in Word point to the branch's public repository URLs and remain
optional: the operating narrative and glossary are contained in the document.


## Component contract map

Paths below are repository-relative unless qualified by a crate. Private roots and host details are in the [current campaign instructions](../campaigns/agent-current-work.md).

| Path | What it owns | Contract |
|---|---|---|
| `crates/airk-core/` | Shared native types and read/service contracts | `src/read_limits/CONTRACT.md`, `src/service_records/CONTRACT.md`, `src/install_record/CONTRACT.md`, `src/skill_catalog/CONTRACT.md`, `src/change_map/CONTRACT.md` |
| `crates/airk-process/`, `crates/airk-host/` | Native processes, platform adapters, install files/layout and checkpoint fences | Host `src/{native_command,install_files,install_layout,checkpoint_fence}/CONTRACT.md` |
| `crates/airk-ingest/`, `crates/airk-store/`, `crates/airk-retrieval/` | Extraction, persisted indexes and retrieval | Store `src/store_fs/CONTRACT.md`; otherwise owning source/tests |
| `crates/airk-kernel/` | Publication, query execution, budgets and Workbench plans | Owning source/tests and `docs/architecture/architecture.md` |
| `crates/airk-mcp/` | MCP adapter, SDK transport, bundled Help and the private worker's reads on one index. The agent tool schemas are in `airk-core` and the canonical evidence executor is in `airk-service`. | [HTTP read contract](../../crates/airk-mcp/src/remote/CONTRACT.md) |
| `crates/airk-ipc/` | Same-user transport, frames and I1 control protocol | `CONTRACT.md` |
| `crates/airkctl/` | CLI, session and agent-config writing | `src/contract/CONTRACT.md` (I2) |
| `crates/airk-endpoint/`, `crates/airk-https/` | Endpoint contracts, loopback HTTP gateway and Admin handlers | Endpoint `src/admin_contract/CONTRACT.md`; HTTPS `src/admin_plane/CONTRACT.md` (I3) |
| `crates/airk-catalog-control/`, `crates/airk-frontend/` | Catalog mutations and service-side client/read adapters | Owning source/tests; I1/I2/I3 where crossed |
| `crates/airk-supervisor/` | In-process workers | Owning source/tests and `docs/architecture/process-model.md` |
| `crates/airk-installer/`, `crates/airk-service/`, `crates/airk-cli/` | Installation, resident service/setup, canonical evidence reads and the thin service executable | [Service runtime contract](../../crates/airk-service/src/service_runtime/CONTRACT.md), including [agent sharing and scope](../../crates/airk-service/src/service_runtime/CONTRACT.md#agent-tools-t15); Service `src/setup_role/CONTRACT.md`; Core install-record contract |
| `packages/vscode/` | VS Code host of the shared Workbench, Admin and Help, the folder list and setup | I2, section "The VS Code extension", plus `docs/split/contracts.md` |
| `packages/admin/` | Browser/Admin presentation and shared UI workflows | I3 plus `docs/split/contracts.md` |
| `skills/` | Source of the shipped skills and their behavior cases | Core `src/skill_catalog/CONTRACT.md` and `skills/README.md` |
| `scripts/`, `.github/workflows/` | Checks, packaging, installers and release workflows | `CONTRIBUTING.md`, `docs/development/ci-and-builds.md`, script tests |
| `temp/`, `.airk/` and private fixture/state subpaths under `artifacts/` (listed in the current campaign instructions) | Local scratch and private/index state. Never staged, packaged or published. | none |

Contract paths in the table are relative to their named crate. Dependency direction: clients/transports call owning service/kernel APIs; kernel uses ingest/store/retrieval, which use Core contracts. Core and process foundations have no AIRK dependencies. Exact edges live in Cargo manifests and `scripts/dev/boundary-exceptions.json`; architectural rationale is in docs/architecture/architecture.md.

## Agent workflow glossary

- **Receipt**: A retained result/evidence record tied to request, source or artifact identity; native operation receipts and local validation-run receipts have different owners.
- **Qualification**: Evidence from the required runtime, transport, package and platform checks on identified inputs; compilation alone is insufficient.
- **Plane**: A protocol/authority boundary, such as evidence reads, local control or browser Admin management.
- **Fence order**: The owning contract's order of locks and revision/authority checks that prevents stale or unauthorized publication or delivery.
- **Arbiter**: The former optional local evidence-gathering/answer capability, removed by Workbench decision 72 (4 December 2026).
- **P10**: The Arbiter package in the advanced-split plan. Historical build receipts also used this name for a Cargo target; call that directory the **isolated target** in new records.
- **Mac Neo**: The macOS arm64 qualification and signing host recorded in the current campaign instructions.
- **I1**: Same-user local IPC control request/frame contract owned by airk-ipc.
- **I2**: airk caller contract: commands, exit/error/version documents and session protocol.
- **I3**: Browser Admin HTTP envelope, authentication/admission and operation contract.
- **Generation pilot**: The approved Rust schema-to-TypeScript generation path for I2/I3; semantic rules remain tested against Rust-emitted cases.
- **Compatibility row**: A reviewed compatibility-inventory entry identifying retained behavior, its surviving owner and preservation evidence.
- **Installed journey**: An end-to-end test against an installed product, including its actual host/process and cleanup behavior.
- **Matched debug pair**: airksvc and airk built/staged together by the runtime builder with matching source, version, contract and artifact metadata.
- **Isolated target**: The persistent Cargo build/cache directory assigned to this campaign; its path is in the current campaign instructions.
