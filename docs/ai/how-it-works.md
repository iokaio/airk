# How AIRK works

Part of the [agent entry set](README.md). Labels: **[current]**, **[plan]**, **[historical]**, as defined there. The [architecture guide](../architecture/airk-architecture.md) maps the components to their owning contracts.

## Processes

- **[current]** One resident process per user and installation: the service, `airksvc`. Project workers, cleanup and the source watcher run inside it. Source: [process model](../architecture/process-model.md).
- **[current]** Temporary processes only: `airk` commands, one helper per VS Code window, installer steps, at most one PDF parser child,. Source: process model; [AGENTS.md](../../AGENTS.md), "Source and architecture".
- **[historical]** AIRK 1.9 had a temporary Workbench host that launched the agent CLI a user selected for a turn. AIRK 1.10 removed it and starts no agent. Source: [Workbench decisions](../campaigns/workbench-v2/decisions.md) 1, 2, 16 and 31.

## Components

Nineteen Rust crates, in three layers. Source: [crate owners](../architecture/airk-architecture.md#the-19-crate-owners) and the Cargo manifests; allowed edges are enforced by [`scripts/dev/boundary_check.py`](../../scripts/dev/boundary_check.py).

| Layer | Crates | Role |
| --- | --- | --- |
| Foundations | `airk-core`, `airk-process` | Shared contracts and types; process and operating system primitives. No AIRK dependencies |
| Engine | `airk-ingest`, `airk-store`, `airk-retrieval`, `airk-kernel` | Extract, persist, retrieve; the kernel composes them per index |
| Canonical reads | `airk-mcp` | One implementation of each read, the tool schemas and bundled Help |
| Service | `airk-service`, `airk-https`, `airk-frontend`, `airk-supervisor`, `airk-catalog-control`, `airk-inference`, `airk-installer`, `airk-endpoint`, `airk-host`, `airk-ipc` | The resident product: transports, admission, workers, catalog changes, models, installation |
| Executables | `airk-cli` (builds `airksvc`), `airkctl` (builds `airk`) | Entry points. The client depends only on core, process and IPC and never opens a store |

Interface packages are TypeScript: `packages/vscode` (extension), `packages/admin` (browser shell), `packages/ui` (shared components) and `packages/contracts-gen` (types generated from Rust schemas). Shared contracts have one Rust owner; TypeScript mirrors are generated, not handwritten. Source: AGENTS.md.

Three numbered contracts define the boundaries between programs. Source: [agent workflow glossary](../architecture/airk-architecture.md#agent-workflow-glossary).

- **I1**: same-user local IPC between `airk` and the service, owned by `airk-ipc`.
- **I2**: the `airk` caller contract: commands, exit codes, documents and the session protocol.
- **I3**: the browser Admin HTTP envelope, admission and operations.

The [component contract map](../architecture/airk-architecture.md#component-contract-map) lists the `CONTRACT.md` that owns each area. Read the owning contract before describing or changing a behavior.

## Data flow

### 1. Indexing

1. **[current]** A person creates an index over reviewed source folders. Opening a folder does not index it. Source: [project setup](../product/setup/service-project-setup.md).
2. **[current]** Ingest discovers files under ignore and source policy, hashes them, and extracts text, chunks, code facts and document facts with their original locations (line, page, section, cell). Source: [architecture guide, section 4](../architecture/airk-architecture.md#4-read-only-sources-and-derived-publication), [formats](../product/indexing/formats.md).
3. **[current]** The kernel publishes an indexed revision. Readers see one current publication per index; a publication identifies what was indexed, not the live state of the workspace. Source: architecture guide, "Principles and vocabulary".
4. **[current]** The service watches saved sources and keeps the index current. Source: [source watching](../architecture/service/service-source-watching.md).
5. **[current]** No change history is kept (retired 29 November 2026). Source: [retired contract](../architecture/service/service-change-retention.md).

The plain index store holds indexed publications. The separate local SQLite registry uses write-ahead logging (WAL) for catalog and service metadata. A backup of the registry is one portable database file. [Store index contract](../../crates/airk-store/src/index/CONTRACT.md) · [Registry upgrade](../releases/release-1.9.0.md#upgrade-and-compatibility)

### 2. Retrieval

1. **[current]** The CLI and its session protocol, Admin, MCP and Workbench share the same native read behavior. Each surface preserves the full native results, including provenance, readiness, coverage, continuations and errors. [Read parity](../product/interfaces/read-interface-parity.md)
2. **[current]** A read names its scope using indexes, index sets or `workspace`. For a combined read, the service admits one membership-aware plan per request. It allocates time only to runnable members and reads each eligible member through its own scoped published reader. Management observations use a separate path from storage-bound maintenance. [Combined-read design (decision 89)](../campaigns/workbench-v2/combined-read-rework.md)
3. **[current]** Retrieval combines lexical search, code facts and vector search with the bundled MiniLM encoder. Source: [local models](../product/indexing/local-models.md), [kernel](../../crates/airk-kernel/src/current.rs).
4. **[current]** Passage Search and Find Code retain the canonical native ordering, full evidence, and source citations across Workbench and other clients.

### 3. Workbench

Workbench searches selected indexes, compares results and opens cited source.
AIRK 1.10 leaves the former Workbench records, agent sessions and agent trace
files in place. The service has no reader for those files.

Whether each step is qualified on an installed product is recorded in the [ledger](../campaigns/workbench-v2/ledger.md) and [known issues](../campaigns/workbench-v2/known-issues.md), not here.
