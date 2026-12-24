# ADR 001: focused local retrieval kernel

**Partial supersession, AIRK 1.10.** AIRK 1.10 removed the embedding and reranking models, local inference and vector search, including DiskANN. The model and vector statements below describe AIRK 1.9 and earlier. [Decision 177](../../campaigns/workbench-v2/decisions.md#decision-177--remove-gte-scoring-local-inference-and-vector-search-in-trim)

**Partial supersession, 2026-10-21 (1.2.5 candidate):** The Tantivy choice below is historical. SQLite FTS5 now owns lexical retrieval inside the current database; DiskANN remains the vector engine. See the [replacement rationale](../../history/index-sharding-review.md#decision-replace-tantivy-with-sqlite-fts5) and [current runtime](../../archives/architecture/current-index-runtime.md).

**Partial supersession, 10 December 2026.** Candle 0.11.1 replaces ONNX for local transformer inference. The service embeds the MiniLM encoder and gte scorer as FP16 weights and runs them on the CPU at FP32. [Embedded CPU models](../../archives/product/indexing/embedded-models.md)

Status: accepted for the scaffold and intended architecture.

## Context

Coding agents need narrow code/document evidence with low setup overhead. Reference projects demonstrate useful indexing, provenance and local retrieval patterns, but their larger product stacks are outside AIRK's scope.

## Decision

Implement an independent Rust kernel with a CLI and read-only stdio MCP. Use memory caches and user-controlled local disk. Source-specific extraction produces facts and original locations. Generic UTF-8 fallback retains unsupported-language coverage. Do not import Munarium, VCP or temp/ implementations.

Use segregated collections selected by workspace MCP configuration. Container deployment has one host per user/machine and one persistent data volume. Native deployment targets Windows, macOS and Linux. Explore a thin VS Code extension for native install/setup/scheduling rather than another retrieval implementation.

DiskANN with an actual disk provider is the selected vector design; preserve persistent lexical and exact-fact retrieval alongside it. AIRK now supplies a portable disk provider and local word-vector and CPU ONNX transformer inference from verified user-provisioned assets. Embedded SQLite owns source revisions, exact facts and relationships, with legacy JSON migration; persistent Tantivy owns lexical retrieval for published disk generations. [Code storage contracts](../../product/indexing/code-facts-and-relationships.md) and [local models](../../archives/product/indexing/local-models.md) describe the implementation and current limits.

## Consequences

Clients need no Python bridge, model API key or database service. Source files stay authoritative and derived state is removable/rebuildable per collection. Native and container delivery require their own qualification. Disk-backed behavior, cross-platform provider APIs, large-repository performance and semantic quality must be demonstrated before release claims.
