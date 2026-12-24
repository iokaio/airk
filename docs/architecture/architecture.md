# Architecture

> **Historical reference; current guide updated 14 November 2026.** The body
> below retains the earlier crate map, pre-split CLI ownership and no-answer
> description. For the authoritative current branch overview, use the
> [advanced-split visual architecture guide](airk-architecture.md)
> and its six diagrams. Owning source/contracts define enforcement; the
> current guide distinguishes implemented behavior from qualification.

AIRK is an independent local indexing and retrieval kernel. Source workspaces
are authoritative and all index state is derived from them. AIRK does not
reason, generate answers, manage agents, route model calls or require an
external database or cloud provider.

This page describes current boundaries: which crate owns what, which way
dependencies point, and which component contracts govern each concern. It
does not record status, qualification or history. The phase log this page
used to hold (through 9 November 2026) is kept in
[docs/history/architecture-log-2026-11-09.md](../history/architecture-log-2026-11-09.md).
Release state and qualification evidence are in the
[documentation index](../README.md) and [release records](../releases/).

## Dependency boundaries

| Crate | Responsibility | AIRK dependencies |
|---|---|---|
| airk-core | Artifact, query, fact and citation contracts; transport-neutral service, catalog and read contracts; storage and embedding traits | None |
| airk-process | Native owned-process containment and confirmed descendant cleanup, bounded native commands, per-user folders, detached spawn and the remove-only OS certificate-trust adapter that retires the CA an HTTPS build installed (local trust plan C), so `airk` and the service share one implementation; no indexing or service policy | None |
| airk-ingest | Ignore-aware discovery, hashing, native grammars, document extraction and chunking | core, process |
| airk-store | Content-addressed sources and extractions; authenticated SQLite catalogs, FTS5, postings and graph records; the service registry and index catalog; usage ledgers, durable intents, locks, quotas and current-object cleanup; Windows optional-asset deletion reuses Process opened-object mutation and default-stream proof | core, process (Windows raw cleanup only) |
| airk-retrieval | Local Candle CPU and word-vector inference, the embedded qualified model catalog, mutable DiskANN algorithms and retrieval primitives; process supplies the host's usable physical-core observation for explicit execution fits | core, process |
| airk-kernel | Collection-scoped publication, retrieval and rank fusion, response budgets, coverage, scheduling, usage and maintenance services, and the Workbench plan runner | core, ingest, store, retrieval |
| airk-mcp | MCP schemas, the official SDK transport, canonical read handlers and result conversion | core, kernel |
| airk-ipc | Same-user local transport: owner-only endpoints and peer checks, the length-prefixed JSON frame codec and the I1 control request ([contract](../../crates/airk-ipc/CONTRACT.md)); process owns descriptor-relative private record publication | core, process |
| airk-cli | The `airk` executable: the native service and its workers, local HTTPS ingress, installation and lifecycle, process adapters and the private roles (`service-foreground`, and the interim `setup-interim` until Phase 7). It has no user command tree | core, process, ipc, kernel, mcp, store, retrieval |
| airk | The split's command-line client ([split plan](../split/split-plan.md) §6). It carries every user command and owns the I2 contract: exit classes, the error line, the version document and session protocol 2. It reaches the service only over the local control endpoint, apart from the narrow exceptions in split plan §6.3. It may depend only on core, process and airk-ipc (U27) | core, process, ipc |

Rules:

- Core stays free of parser, filesystem, inference and transport
  implementations. Adapters call kernel services rather than bypassing
  validation or collection scope.
- The crate edges above are the allowed set. `scripts/dev/boundary_check.py`
  enforces them, together with module honesty and a ratchet on module
  cycles, against the reviewed `scripts/dev/boundary-exceptions.json`. A new
  edge or crate is a reviewed change against this page and
  [simplify-plan.md](../history/campaigns/simplify/simplify-plan.md) §4.1.
- Shared contracts live in Core only where they cross owners. Contract
  changes land as their own step, before the component work that consumes
  them.
- Scope stays local: file discovery, native extraction, indexes and bounded
  retrieval. No agent reasoning, orchestration layer, gateway process,
  external database or cloud provider.
- DiskANN is the selected disk-backed vector engine.
- Components with a `CONTRACT.md` (currently
  `crates/airk-cli/src/checkpoint_fence/`,
  `crates/airk-cli/src/install_files/`,
  `crates/airk-cli/src/install_layout/`,
  `crates/airk-cli/src/native_command/`,
  `crates/airk-core/src/read_limits/`,
  `crates/airk-core/src/service_records/` and
  `crates/airk-store/src/store_fs/`) state their interface, owned state,
  invariants and test command there.

## Runtime topology

One per-user AIRK service hosts independent collections. Workspace MCP
configuration selects which collection a client reads. Native operation
targets Windows, macOS and Linux. Each platform's manager launches the
sealed main executable directly.

Exactly one `airk` process stays resident per installation: the service. Project owners, cleanup owners and the source watcher run inside it.
The temporary processes are:

- one window helper per VS Code window (`airk session` after the split;
  the extension moves to it in split Phase 6);
- CLI and installer one-shots;
- a user-opened `tools shell`.

See [process ownership](process-model.md).

~~~mermaid
flowchart TD
    C[VS Code, Codex and other MCP clients] -->|Authenticated loopback HTTPS / MCP| H
    T[Local developer tools] -->|Authenticated HTTPS JSON API| H
    X[CLI one-shots and the per-window session] -->|Owner-checked named pipe or Unix socket| M
    subgraph S[One per-user AIRK service: single executable, single resident process]
        H[Bounded HTTPS listener and isolated sessions]
        H --> A[Canonical MCP read handlers and shared admission]
        A --> P[Bounded native worker connection pools]
        M[Metadata and lifecycle actor]
        E[Shared in-process MiniLM inference owner]
        M -. supervises .-> W
        P --> W[In-process project, cleanup and source-watch owners]
        W -->|Bounded embedding requests| E
    end
    W --> D[Independent collection storage]
    W --> R[Bounded evidence and original locations]
~~~

- **Ingress.** `airk-cli` owns the plain-HTTP loopback listener (`127.0.0.1`
  only; no TLS identity since local trust plan C) and native scope validation.
  `airk-mcp` owns the Streamable HTTP adapter and the canonical read handlers.
  The [local HTTP API](../product/interfaces/local-http-api.md) exposes those same handlers to
  local programs. HTTP exposes no lifecycle or index-management commands.
- **Management.** Bootstrap and management stay on owner-checked IPC. The
  metadata actor is metadata-only and never opens project indexes. Evidence
  does not queue behind it.
- **Workers.** Only the native project and cleanup owners open project
  kernels and stores. Each runs on its own service thread with its own
  runtime, lock and execution scope. Evidence travels from those owners
  through the service's connection pools to the caller. An owner that does not
  drain by its deadline is quarantined: it keeps its project lease, that
  project's circuit opens and its status reports the stuck owner. Other
  projects keep running, and an explicit service restart recovers. See [process ownership](process-model.md),
  [service processes](../archives/architecture/service/service-processes.md) and
  [request execution](../archives/architecture/request-execution.md).
- **Admission.** Connections share bounded native query admission. A
  disconnecting caller suppresses delivery but does not release capacity for
  accepted native work. A typed refusal before native acceptance may be
  retried once within its original budget. Uncertain executions and
  management mutations are never replayed.
- **Inference.** MiniLM inference runs inside the service through one shared,
  bounded model owner. Retrieval owns the model catalog and shares one CPU encoder across embedding requests. See [service embedding](../archives/architecture/service/service-embedding.md).

## Read parity

CLI, Workbench and MCP reads share the canonical native handlers and return
the same complete result data: status, provenance, readiness, coverage,
continuations, and error and retry details. Workbench's read operations call
the canonical MCP handlers through an in-process callback inside the outer
admitted lifetime. They do not recursively call MCP or add a scheduler.
[Read-interface parity](../product/interfaces/read-interface-parity.md) maps every read and its
inputs. [Combined reads](../product/interfaces/combined-reads.md) and the
[unified MCP endpoint](../archives/product/interfaces/unified-mcp.md) define multi-collection and composed
reads.

## State ownership

- **Registry and catalog.** Store owns the service registry and index catalog
  under the control root: transactional source and data isolation, durable
  jobs and receipts, and catalog Genesis. See
  [service storage ownership](../archives/architecture/service/service-storage-ownership.md).
- **Collections.** Each collection's current store is isolated. Publication
  runs through a durable Prepared/Applying journal and a multiprocess request
  gate. Reads hold request-scoped object leases. Store owns the authenticated
  current map, FTS5 and DiskANN state, quota admission and owned cleanup.
  Kernel owns collection-scoped publication and retrieval. See
  [current index runtime](../archives/architecture/current-index-runtime.md) and
  [service publication](../archives/architecture/service/service-publication.md).
- **Scheduling.** Kernel owns admission and traversal, and the native CLI owns
  supervision of the in-process owners. See [service source watching](service/service-source-watching.md)
  and [service maintenance](../archives/architecture/service/service-maintenance.md).
- **Usage.** Usage reporting uses Core contracts, a bounded store ledger and
  kernel estimation. It keeps no query or source content and sends no external
  telemetry. See [usage reporting](../product/usage/usage-reporting.md).
- **Diagnostics.** CLI owns the bounded process diagnostic ring. A logging
  failure cannot block health or shutdown. See
  [service logging](../archives/architecture/service/service-logging.md).
- **Extension.** The extension hosts presentation, reviewed workspace
  selection and guarded request preparation. It never owns a running index
  job, and native service and index ownership is independent of extension
  disposal. Each window reaches native code through one window helper
  (`airk session` after split Phase 6), which exits with the window's
  extension host.

## Compatibility boundary

Installations through 1.9.0 inclusive first complete the owned predecessor
uninstall and create an empty catalog. Installing the same build also requires
a full uninstall first. Source selections and pending jobs do not trigger new
indexes. Ordinary editor reopening reconnects; an installation operation and its
host generation are separate identities, deduplicated by native installer
receipts outside the removed roots. Reconnect waits for explicit Index library
setup. These installer rules supersede the historical automatic rebuild policy
below without changing the `airk-state/1` persisted schema.

1.8.16 established the `airk-state/1` state contract. Every earlier
installation goes through a native clean reset and fresh indexing; old index
IDs, grants, credentials and accepted operations are never translated. CLI
owns version and state-contract admission, reviewed capture of sources and
preferences, shutdown, reset recovery and cleanup of ownership-proven legacy
artifacts. Store owns fresh namespace and catalog Genesis. Original sources
are read-only.

There is no standalone adoption and no in-place catalog upgrade. A pending
predecessor upgrade is refused with a typed error. An interrupted adoption
left by an earlier release is settled when encountered, and its pre-Ready
catalog rows are reported for a rebuild. The catalog schema is built in
layers (Genesis, authority, armed contract, policy and split layers), and
existing installations upgrade lazily through those layers. Retained schema
fixtures prove the current code still produces each layer exactly; see
[S3 schema](../history/campaigns/simplify/s3-schema.md). Later ordinary upgrades are governed by
the state contract, independent of application version. See
[upgrade and rebuild fallback](../product/setup/upgrade-rebuild-fallback.md) and
[service installation](../product/setup/service-installation.md).
