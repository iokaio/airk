# Semantic indexing and model qualification in AIRK 1.9

> **Archived page.** It describes AIRK 1.6 to 1.9, whose models 1.10 removed. For AIRK 1.10, read [search execution](../../../product/interfaces/search-execution.md).

AIRK 1.9 qualified local CPU vector retrieval and reranking before Trim retired those features. The predecessor's evidence used 218 MiniLM input texts, 30 gte pairs and 10 ordering groups. Its build receipts identified the service image that produced each smoke result.

## Upgrade and cache reuse

Trim rebuilds indexes from approved sources in fresh managed storage and uses lexical retrieval. See [reindexing after an upgrade](embedded-models.md#reindex-after-upgrading).

## Qualification

Use the [current validation matrix](../../../../CONTRIBUTING.md#agent-validation-matrix) for the model-free service and CLI.

The measurements from 28 October 2026 are retained in the original revision of this document. Use `git show 239da52e9:docs/product/indexing/semantic-index-optimization.md` to inspect them with their original model identities.
