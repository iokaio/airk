# AIRK Architecture

This is a source-level map of the **current unpublished branch**, reviewed against
the current crate manifests and owning contracts. It describes implemented
owners and request paths, not a released artifact or a claim that all platforms,
models, installed journeys and transports are qualified. The [current release
record](../releases/release-1.9.0.md) and [execution
ledger](../history/campaigns/simplify/one-process-ledger.md) carry that evidence separately.

AIRK is a local Artifact Indexing and Retrieval Kernel. Original workspaces are
authoritative; indexes are derived. Users and AI agents obtain scoped evidence
through native service APIs. Optional Workbench scoring uses a built-in local
model, is on by default, can be switched off and runs inside the existing service.
It does not execute coding goals, run an agent, route cloud models or give a
client direct access to a store.

The figures use blue for ordinary components, teal for authority/source
boundaries and amber for optional model work. Arrows show the named request,
data or dependency relation, not a count of operating-system processes.

## Principles and vocabulary

AIRK separates **source authority**, **derived state**, **permission** and
**presentation**. Source authority means the user's original files are the
reference bytes. Derived state means extracted text, facts, search postings and
vectors can be rebuilt from those files. Permission means a native service
owner has admitted a particular caller and selection. Presentation means a
client may summarize an admitted result without becoming its authority.

An **index** has an immutable native identity, source roots and an independently
published current view. An **index set** is a named selection of indexes, not a
merged store. A **publication** identifies one observed indexed revision; it
does not mean the live workspace has stopped changing. A **namespace** binds a
catalog to its owning installation/state. A **grant** is native authority to
read a selection under an owner and lifetime. An index name, file path or saved
preference is not a grant.

The boundaries have practical consequences:

- Clients call the service. They do not open SQLite, DiskANN or model assets.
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

The browser and editor share management, Search and guided workflows. The
editor additionally has workspace capabilities such as guarded saves and
opening source locations. Browser imports, downloads and clipboard operations
do not establish an editor workspace save. Review, Strategies and Planner
assemble bounded evidence and human/agent instructions; they do not execute an
agent. Copies and exports retain the complete native results and disclose any
selected subset.

`airk` provides commands, diagnostics, setup, an interactive tool shell and
the framed session used by the editor. External agents ordinarily connect
directly to the service's loopback HTTP `/mcp` endpoint, which takes no token
(U110); no AIRK process runs per agent.

### Typical journeys

**A person prepares a source.** They install/verify the native pair, create an
index from an explicit source selection, review its setup and readiness, and
run indexing. They then select existing indexes or sets in Search. Changing
Search selection does not create an index. Progress, paused jobs, failures and
actual readiness are exposed by the native job/catalog owners.

**An AI agent asks a question.** The owner writes the agent's endpoint entry
(no token since U110) and may store a workspace default by applying a search
scope in the Explorer. The agent calls a listed MCP tool with bounded
arguments, naming indexes or index sets or passing its `workspace` folder.
Native admission resolves that scope; the query returns cited evidence,
metadata, the resolved `scope` and disclosed gaps. AIRK does not execute the
agent's proposed code change. The agent may name any index of the
installation; workspace defaults are convenience, not an access-control list
(ACL).

**A person reviews evidence.** Search and guided tools expose native results
alongside readable citations. Review can assemble an impact/test checklist;
Strategies can run a closed bounded retrieval recipe and compile a prompt;
Planner can store task dependencies and evidence snapshots. Completed is
reviewed user task state, not proof an autonomous agent ran or that a source
still matches.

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
source-watch and inference owners run inside that service, with bounded
thread/runtime/resource ownership.

Each editor window owns one `airk session` helper that exits with its owner.
Other permitted short-lived processes include CLI/installer one-shots,
the user-opened shell and bounded isolated PDF extraction. There is no public
worker executable, model sidecar, separate database server or agent proxy.

| Boundary | What crosses it | Owning implementation |
|---|---|---|
| I1 | Same-user local control requests, scoped reads and private native Admin calls | [IPC framing and peer admission](../../crates/airk-ipc/CONTRACT.md) |
| I2 | CLI results and protocol-2 framed editor/session requests and events | [airk contract](../../crates/airkctl/src/contract/CONTRACT.md) |
| I3 | Browser Admin HTTP authentication, operation admission and envelopes | [AdminPlane](../../crates/airk-https/src/admin_plane/CONTRACT.md) |
| Evidence HTTP / MCP | Authenticated read tools and their complete canonical results | [Read-surface parity](../product/interfaces/read-interface-parity.md), [canonical MCP](../../crates/airk-mcp/src/lib.rs) |

Editor management uses the same native Admin owner through a private I1/I2
bridge; it does not forge browser HTTP credentials. Cookie/anti-forgery custody
stays in Rust and is excluded from public results. The [native Admin
contract](../../crates/airk-core/src/native_admin/CONTRACT.md) defines bounded
chunking, original deadlines, cancellation, session replacement and honest
unknown outcomes. A lost reply does not authorize automatic mutation replay.

Control work and evidence work have separate bounded admission lanes. A slow
optional model must not become the owner of health, ordinary lexical work or
all indexing progress. A worker is an in-process native owner with its own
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
in-process worker lifetime. Catalog mutations, shared inference, installation,
host adapters and endpoint contracts have separate owners. These are Rust
components inside the matched native product, not separately deployed services.

`airk-mcp` owns the canonical read handlers and tool schemas. Kernel owns
collection-scoped execution, publication, gathering and plans. Ingest owns
discovery/extraction; Store owns persisted state and its native filesystem
ownership; Retrieval owns retrieval algorithms, model assets and native
inference primitives. Core and Process have no AIRK dependencies. `airk`
depends only on Core, Process and IPC among AIRK crates, and does not open
Kernel stores. The figure deliberately selects edges for readability; the
following inventory records all direct production AIRK edges in these crate
manifests, including optional and target-specific dependencies, excluding
development dependencies. It is not a feature-resolution or linker graph.

### The 19 crate owners

| Crate | Owned responsibility |
|---|---|
| `airk-core` | Shared typed identities, artifacts, budgets, citations, service/catalog and install contracts; pure validators. |
| `airk-process` | Raw native process containment, object/directory identity, bounded platform commands and low-level OS adapters. |
| `airk-host` | Shared host-facing install/layout, checkpoint, native-command and original read-clock adapters. |
| `airk-endpoint` | Endpoint and Admin admission contracts, typed routes and response-boundary definitions. |
| `airk-ipc` | Same-user native endpoints, peer checks and bounded length-prefixed I1 frames. |
| `airk-ingest` | Ignore-aware discovery, hashing, extraction, parsing, chunks and original document locations. |
| `airk-store` | Persisted catalogs/current state, SQLite/FTS5, leases, locks, quotas, journals and guarded filesystem ownership. |
| `airk-retrieval` | Retrieval algorithms, DiskANN primitives, local inference/model assets and optional-model execution primitives. |
| `airk-kernel` | Index-scoped execution, publication, retrieval/rank fusion, bounded gathering and Workbench plans. |
| `airk-mcp` | Canonical evidence handlers, schemas, result conversion and official MCP SDK adapters. |
| `airk-inference` | Shared service inference lifetime and bounded model/session orchestration inside the resident process. |
| `airk-catalog-control` | Native catalog mutations, setup/index jobs and revision/ownership-controlled management. |
| `airk-installer` | Native installation/replacement adapters and predecessor ownership/retirement responsibilities. |
| `airk-supervisor` | In-process worker lifecycle, admission and service execution/resource supervision. |
| `airk-frontend` | Service-side clients, scope resolution, combined composition and canonical read adapters. |
| `airk-https` | Loopback HTTP ingress, browser/native Admin handlers, sessions and bounded response delivery. |
| `airk-service` | Resident composition, native dispatch, source policy and private setup/login roles. |
| `airk-cli` | The `airksvc` executable entry and role admission; public user commands belong to `airk`. |
| `airkctl` | The `airk` executable: user commands, the I2 session, native client custody and reviewed agent-configuration editing. |

These are code owners, not deployment units. Browser/editor packages consume
Rust-generated contracts and shared presentation/validation algorithms; they
do not implement another native catalog, source authority or model worker.

### Direct production dependencies

<!-- native-dependencies:start -->
| Crate | Direct production AIRK dependencies |
|---|---|
| [airk-catalog-control](../../crates/airk-catalog-control/Cargo.toml) | `airk-core`, `airk-endpoint`, `airk-host`, `airk-inference`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store` |
| [airk-cli](../../crates/airk-cli/Cargo.toml) | `airk-catalog-control`, `airk-core`, `airk-endpoint`, `airk-frontend`, `airk-host`, `airk-https`, `airk-inference`, `airk-installer`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-service`, `airk-store`, `airk-supervisor` |
| [airk-core](../../crates/airk-core/Cargo.toml) | None |
| [airk-endpoint](../../crates/airk-endpoint/Cargo.toml) | `airk-core`, `airk-host`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store` |
| [airk-frontend](../../crates/airk-frontend/Cargo.toml) | `airk-catalog-control`, `airk-core`, `airk-endpoint`, `airk-host`, `airk-inference`, `airk-installer`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store`, `airk-supervisor` |
| [airk-host](../../crates/airk-host/Cargo.toml) | `airk-core`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store` |
| [airk-https](../../crates/airk-https/Cargo.toml) | `airk-catalog-control`, `airk-core`, `airk-endpoint`, `airk-frontend`, `airk-host`, `airk-inference`, `airk-installer`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store`, `airk-supervisor` |
| [airk-inference](../../crates/airk-inference/Cargo.toml) | `airk-core`, `airk-endpoint`, `airk-host`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store` |
| [airk-ingest](../../crates/airk-ingest/Cargo.toml) | `airk-core`, `airk-process` |
| [airk-installer](../../crates/airk-installer/Cargo.toml) | `airk-catalog-control`, `airk-core`, `airk-endpoint`, `airk-host`, `airk-inference`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store` |
| [airk-ipc](../../crates/airk-ipc/Cargo.toml) | `airk-core`, `airk-process` |
| [airk-kernel](../../crates/airk-kernel/Cargo.toml) | `airk-core`, `airk-ingest`, `airk-retrieval`, `airk-store` |
| [airk-mcp](../../crates/airk-mcp/Cargo.toml) | `airk-core`, `airk-kernel` |
| [airk-process](../../crates/airk-process/Cargo.toml) | None |
| [airk-retrieval](../../crates/airk-retrieval/Cargo.toml) | `airk-core`, `airk-process` |
| [airk-service](../../crates/airk-service/Cargo.toml) | `airk-catalog-control`, `airk-core`, `airk-endpoint`, `airk-frontend`, `airk-host`, `airk-https`, `airk-inference`, `airk-installer`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store`, `airk-supervisor` |
| [airk-store](../../crates/airk-store/Cargo.toml) | `airk-core`, `airk-process` |
| [airk-supervisor](../../crates/airk-supervisor/Cargo.toml) | `airk-catalog-control`, `airk-core`, `airk-endpoint`, `airk-host`, `airk-inference`, `airk-installer`, `airk-ipc`, `airk-kernel`, `airk-mcp`, `airk-process`, `airk-retrieval`, `airk-store` |
| [airkctl](../../crates/airkctl/Cargo.toml) | `airk-core`, `airk-ipc`, `airk-process` |
<!-- native-dependencies:end -->

The manifests and [boundary gate](../../scripts/dev/boundary_check.py) remain
the enforcement sources; this explanatory inventory creates no new permitted
edge. Source ownership and allowed direction are also described in the
[architecture reference](architecture.md). Its dated pre-split descriptions
must be read with the current [split decisions](../split/split-plan.md) and
contracts, particularly for extracted crate owners.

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

The current lexical backend is SQLite/FTS5. The selected vector backend is
**DiskANN**, with its current-provider integration reported by the live
[Kernel runtime](../../crates/airk-kernel/src/current/runtime.rs). SQLite lexical
state is not presented as a substitute for that vector engine. Embeddings and
semantic readiness remain explicit capabilities; an index can expose readiness
and gaps rather than claiming vectors exist.

Original sources remain unchanged. Saved-source verification is a separate
bounded observation of cited files, not permission to write the workspace.
AIRK-private roots and retained agent-edit archives are excluded from evidence
capture and public reads. Read-only indexing does not mean agent-configuration
or installer operations cannot write their separately reviewed owned targets.

Owners: [source admission](../../crates/airk-ingest/src/source_scope.rs),
[source policy](../../crates/airk-core/src/source_policy.rs), [Store filesystem
contract](../../crates/airk-store/src/store_fs/CONTRACT.md),
[current Kernel](../../crates/airk-kernel/src/current.rs),
[retained configuration edits](../../crates/airkctl/src/agents/config/CONTRACT.md).

## 5. Canonical queries and delivery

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

Workbench scoring can reorder a bounded set of Search candidates with the
built-in gte-reranker-modernbert-base model (Workbench decision 74). Indexed candidate retrieval uses its
separate bundled encoder. Model files and their manifest are checked against
the fingerprints compiled into the AIRK build.

Owners: [canonical reads](../../crates/airk-mcp/src/lib.rs),
[combined reads](../../crates/airk-frontend/src/combined_frontend.rs),
[original read lifetime](../../crates/airk-mcp/src/read_attempt.rs),
[Workbench scoring](../campaigns/workbench-v2/scoring-contract.md).

## 6. Scope, trust and isolation

![Agent per-call scope, editor W4 grants and Admin A2 grants remain separate authority owners; native enforcement preserves installation and immutable-index isolation.](images/06-scope-and-trust.png)

[Open full-size PNG](images/06-scope-and-trust.png)

Agent scope, editor search selection and Admin session selection are distinct
owners. Since U110 every MCP session is the service's built-in local agent
session: `/mcp` takes no token, and each read names its scope (`index_ids`,
`index_set_ids`) or passes `workspace`, which resolves to the service-stored
workspace default of the most specific containing folder; otherwise the read is
refused `scope_required`. Any local process that can reach 127.0.0.1 may read
**any index of the installation**, subject to native admission; the user
accepted this. Workspace defaults are a convenience, not an access-control
boundary. Selecting an existing index does not create one.

The editor's W4 grant binds its live window lease and checked catalog
selection. Browser Admin admits each request's explicit selection at the
current catalog revision and holds that grant through delivery. Every
continuation receives a fresh grant under the same admission checks.
Decisions 20 and 25 removed browser sessions, leases and expiry. Native Admin
through the editor bridge binds A2 to its own session.
Lease/session end, replacement, service restart and revocation have explicit
native consequences. The service checks namespace, immutable index, actual
worker authority, publication and source policy. Combined replies retain the
complete member publication vector: permission for one member cannot authorize
another. Workbench scoring uses only the candidate passages admitted for the
current request.

Authorizing an evidence scope, confirming a destructive management action and
enabling an optional model are separate decisions. Neither a loopback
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

A newer or same release over a verified current-format installation upgrades
or repairs it in place. Setup first checks the recorded state, catalog and
index formats, then keeps data, state, catalog, indexes, Workbench records and
settings. Uninstall keeps data by default; removing it needs explicit purge
acknowledgement. A later installer or portable setup in the same user account
adopts kept current-format data after its native format checks pass, with no
reindex; an unreadable format is refused and never reset without consent
(Workbench decision 77, [setup role
contract](../../crates/airk-service/src/setup_role/CONTRACT.md)). Older-format
predecessors keep the clean break: a full owned-predecessor uninstall followed
by an empty catalog. Original user sources remain untouched. In-memory
selections, grants and pending jobs are not replayed across a replacement. Ordinary editor reopening reconnects; it does not reinstall or
recreate indexes. An interrupted transaction resumes its original request and
receipt rather than manufacturing a successful cleanup or successor identity.
Unproven or incomplete owned retirement blocks completion and reports preserved
leftovers. An ordinary explicit uninstall follows its requested native
retention/purge rules; retained bytes are not permission to adopt an
older-format catalog.

Portable setup uses the same native verification/receipt owners for an
explicitly selected extracted payload. Its defaults disable login startup,
skip trust changes and do not automatically start the service. Standard
wrappers have platform-specific startup, PATH/link and trust behavior with
separate ownership receipts. Consent, unsupported OS facilities and actual
failures remain visible. No diagram claims all of those installed paths are
qualified on every target.

Bundled Help and bundled model assets support offline use. AIRK makes no
runtime model download: MiniLM and the gte scorer ship in the installer and
portable archives and are checked against fingerprints pinned in the build; a
missing or mismatched file is reported. A new asset or runtime
profile is not trusted because a matching filename exists. Runtime/package
checks, operating-system trust, signing and publication remain distinct from
source implementation.

## 8. Data, privacy, proof and model limits

AIRK owns derived index/state roots, protected credentials, bounded diagnostic
records and native operation receipts. The user's source workspaces remain
read-only to indexing/retrieval. Explicit agent-configuration editing and
installer operations have their own narrow write targets and ownership rules;
they are not exceptions allowing arbitrary source writes. Source admission
also excludes AIRK-private state, retained edit archives and forbidden alias
paths. Ignore defaults are convenience policy, not a guarantee that all secrets
in arbitrary source files will be detected.

The service serves plain HTTP on 127.0.0.1 with no TLS (local trust plan C,
23 November 2026); Host, Origin and same-account peer checks guard it.
Agents are not authenticated (U110);
scope resolution selects what a read covers. Browser pages and Admin API calls
need the decision 25 access token, as a Bearer header or the cookie derived
from it; the editor's native Admin bridge uses its own session proofs. These
are separate checks. Agent
access is intentionally broad; a workspace default is not a confidentiality
boundary.
Unknown outcomes, credential errors and expired grants are explicit results,
not reasons to leak private transport responses into public output.

**Source proof is bounded and contextual.** A citation names indexed content
and its original location. Native verification may compare the saved current
file with the indexed bytes, within the request's source-byte, source-count,
receipt-byte and original-time limits. Report discloses the observation,
including missing/truncated/unavailable checks. Require refuses when its proof
requirements cannot be met. Off makes no live-source claim. None of those modes
proves unsaved editor buffers match or that the source cannot change later.
The browser cannot inspect editor buffers and must retain that uncertainty.

**MiniLM and the Workbench scorer do different work.** MiniLM produces retrieval
embeddings used by semantic/vector search. The built-in gte scorer reorders a
bounded set of retrieved passages for Search and Screen context. It is not
the user's coding agent, a general command executor or a replacement for the
canonical query engine. It scores only the candidates admitted for the
request. Its model files are checked against fingerprints pinned in the
build; static memory fit, live availability and scientific quality
are three different observations.

Model inputs consume actual reserved/observed token and time budgets.
Unknown native work is not recorded as measured zero. Disconnect/timeout may
suppress a reply while native resources remain pinned until observed
completion. Disable/switch must suppress queued or stale delivery through
native policy owners; a preceding UI status check alone is insufficient.
Ordinary retrieval must remain honest when optional advice is absent.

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
| DiskANN | The selected disk-backed vector-search engine, separate from lexical SQLite storage. |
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
| `crates/airk-core/` | Shared native types and read/service contracts | `src/read_limits/CONTRACT.md`, `src/service_records/CONTRACT.md`, `src/install_record/CONTRACT.md` |
| `crates/airk-process/`, `crates/airk-host/` | Native processes, platform adapters, install files/layout and checkpoint fences | Host `src/{native_command,install_files,install_layout,checkpoint_fence}/CONTRACT.md` |
| `crates/airk-ingest/`, `crates/airk-store/`, `crates/airk-retrieval/` | Extraction, persisted indexes and retrieval/inference primitives | Store `src/store_fs/CONTRACT.md`; otherwise owning source/tests |
| `crates/airk-kernel/` | Publication, query execution, budgets and Workbench plans | Owning source/tests and `docs/architecture/architecture.md` |
| `crates/airk-mcp/` | Canonical evidence handlers, MCP schemas and SDK transport | `docs/product/interfaces/read-interface-parity.md`, native schemas/tests |
| `crates/airk-ipc/` | Same-user transport, frames and I1 control protocol | `CONTRACT.md` |
| `crates/airkctl/` | CLI, session and agent-config writing | `src/contract/CONTRACT.md` (I2) |
| `crates/airk-endpoint/`, `crates/airk-https/` | Endpoint contracts, loopback HTTP gateway and Admin handlers | Endpoint `src/admin_contract/CONTRACT.md`; HTTPS `src/admin_plane/CONTRACT.md` (I3) |
| `crates/airk-catalog-control/`, `crates/airk-frontend/` | Catalog mutations and service-side client/read adapters | Owning source/tests; I1/I2/I3 where crossed |
| `crates/airk-inference/`, `crates/airk-supervisor/` | Inference lifetime and in-process workers | Owning source/tests and `docs/architecture/process-model.md` |
| `crates/airk-installer/`, `crates/airk-service/`, `crates/airk-cli/` | Installation, resident service/setup and thin `airksvc` executable | Service `src/setup_role/CONTRACT.md`; Core install-record contract |
| `packages/vscode/` | VS Code host, Explorer and Workbench | I2 plus `docs/split/contracts.md` |
| `packages/admin/` | Browser/Admin presentation and shared UI workflows | I3 plus `docs/split/contracts.md` |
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
- **Mac Neo**: The existing macOS arm64 SSH qualification/signing host; location and ignored connection configuration are in the current campaign instructions.
- **I1**: Same-user local IPC control request/frame contract owned by airk-ipc.
- **I2**: airk caller contract: commands, exit/error/version documents and session protocol.
- **I3**: Browser Admin HTTP envelope, authentication/admission and operation contract.
- **Generation pilot**: The approved Rust schema-to-TypeScript generation path for I2/I3; semantic rules remain tested against Rust-emitted cases.
- **Compatibility row**: A reviewed compatibility-inventory entry identifying retained behavior, its surviving owner and preservation evidence.
- **Installed journey**: An end-to-end test against an installed product, including its actual host/process and cleanup behavior.
- **Matched debug pair**: airksvc and airk built/staged together by the runtime builder with matching source, version, contract and artifact metadata.
- **Isolated target**: The persistent Cargo build/cache directory assigned to this campaign; its path is in the current campaign instructions.
