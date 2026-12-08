# How AIRK works

Part of the [agent entry set](README.md). Labels: **[current]**, **[plan]**, **[historical]**, as defined there. The maintained owner of this subject is the [architecture guide](../architecture/airk-architecture.md); read its caveats under "Known drift" below before quoting it.

## Processes

- **[current]** One resident process per user and installation: the service, `airksvc`. Project workers, cleanup and the source watcher run inside it. Source: [process model](../architecture/process-model.md).
- **[current]** Temporary processes only: `airk` commands, one helper per VS Code window, installer steps, at most one PDF parser child, and the Workbench host. Source: process model; [AGENTS.md](../../AGENTS.md), "Source and architecture".
- **[current]** The Workbench host is a temporary process started by `airk workbench`. It, not the service, launches the agent CLI a user selects for a turn, and any sub-agents that agent starts while the user's Allow sub-agents setting is on. Source: [Workbench decisions](../campaigns/workbench-v2/decisions.md) 1, 2, 16 and 31.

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

Storage detail is in motion: the [indexing performance plan](../indexing/performance-plan.md) of 24 November 2026 replaced the earlier store with a plain index store, and the [store index contract](../../crates/airk-store/src/index/CONTRACT.md) is the owner. Treat backend names in older documents as **[historical]** unless that contract confirms them.

### 2. Retrieval

1. **[current]** Every interface calls the same canonical read handlers in `airk-mcp`. The command line, MCP, Admin and Workbench must return the same fields, including provenance, readiness, coverage, continuations and errors. Source: [read parity](../product/interfaces/read-interface-parity.md), AGENTS.md.
2. **[current]** A read names its scope: indexes, index sets, or `workspace`. Source: [MCP tools](../product/interfaces/mcp.md).
3. **[current]** Retrieval combines lexical search, code facts and vector search with the bundled MiniLM encoder. Source: [local models](../product/indexing/local-models.md), [kernel](../../crates/airk-kernel/src/current.rs).
4. **[current]** Scoring may reorder a bounded candidate set with the bundled gte reranker. If scoring cannot finish, the service reports why and returns the original order. Source: [release 1.8.214](../releases/release-1.8.214.md), [scoring contract](../campaigns/workbench-v2/scoring-contract.md).
5. **[current]** A reply carries citations with original locators and the checked revision. Saved evidence is a snapshot: AIRK records where each citation came from and warns when it may have changed, instead of refusing. Source: decision 69.

### 3. Workbench

1. **[current]** A person searches and curates evidence. Search works before any agent is set up. Source: [implementation plan](../campaigns/workbench-v2/implementation-plan.md), phase 2.
2. **[current]** The person previews exactly what will be sent. Secrets are filtered before the preview, so the preview, the sent bytes and the receipt match. Evidence per turn defaults to 4,096 bytes. Source: decisions 3, 5 and 56.
3. **[current]** On Send, the Workbench host starts the selected agent CLI under the user's normal profile, at a permission level the user chose. Source: decisions 22, 53 and 80.
4. **[current]** The agent receives a private MCP connection limited to the turn's approved scope and revoked when the turn ends. Source: decision 78.
5. **[current]** The turn is recorded in a trail (an outline by default). The person saves a record, such as a recommendation or a hold decision, with its citations. `trail_query` and `read_work` read these back. Source: decisions 6, 26, 57 and 63; [records contract](../../crates/airk-core/src/workbench_records/CONTRACT.md).

Whether each step is qualified on an installed product is recorded in the [ledger](../campaigns/workbench-v2/ledger.md) and [known issues](../campaigns/workbench-v2/known-issues.md), not here.

## Known drift in the architecture guide

The [architecture guide](../architecture/airk-architecture.md) was reviewed before Workbench v2. On 6 December 2026 it still:

- says agents connect over HTTPS and discusses TLS trust. **[historical]**: loopback has been plain HTTP since 23 November 2026 ([local HTTP API](../product/interfaces/local-http-api.md));
- describes Arbiter enrollment and a Qwen reranker. **[historical]**: decisions 72 and 74 removed and replaced them;
- names both executables `airk` in several sentences, after an automated rename. Read "service" as `airksvc` and "client" as `airk` (decision 19).

Its crate ownership, dependency direction, contract map and glossary remain the maintained source.
