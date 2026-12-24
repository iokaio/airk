# Embedded CPU models in AIRK 1.9

> **Archived page.** It describes AIRK 1.9, whose models 1.10 removed. For AIRK 1.10, read [search execution](../../../product/interfaces/search-execution.md).

AIRK 1.9 shipped MiniLM for vector retrieval and gte for Workbench reranking. The December 2026 engine change and the offline verification results are recorded in the [1.9.12 release notes](../../../releases/release-1.9.12.md).

## Reindex after upgrading

Trim builds a fresh index from approved source folders when replacing a 1.9 installation. It uses local lexical search and preserves the indexed source locations. See [Decision 176](../../../campaigns/workbench-v2/decisions.md#decision-176--rebuild-every-index-for-110) and [Decision 177](../../../campaigns/workbench-v2/decisions.md#decision-177--remove-gte-scoring-local-inference-and-vector-search-in-trim).

## Prepare an offline build

The Trim build needs the pinned toolchain and reviewed package inputs. The service and CLI need no model cache. Follow the [current build and qualification commands](../../../development/ci-and-builds.md).

## Verify the service

Use the matched CLI pair for the [client process preflight](../../../product/interfaces/read-interface-parity.md#current-per-surface-selections). The fixture compares lexical results, source hashes and service lifecycle across the supported client paths.
