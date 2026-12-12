# Semantic indexing and model qualification

The service runs a single MiniLM profile on the CPU on every supported architecture. Its weights occupy 45,441,912 bytes in the executable and widen to FP32 at load. Embeddings have 384 dimensions. The catalog pins the tokenizer, config and learned weights. [Model catalog](../../../crates/airk-retrieval/src/model_catalog.json)

## Upgrade and cache reuse

An embedding can be reused only when the prepared input and the complete embedding pipeline match. An index built by the previous engine requires a reindex from Management. That operation builds a new publication from its configured source. [Embedded models](embedded-models.md#reindex-after-upgrading)

## Qualification

The independent reference set contains 218 MiniLM input texts, 30 gte pairs and 10 ordering groups. Verify its recorded hashes with `python -B scripts/inference-reference/verify.py fixtures/inference-reference`. Native qualification compares each model's output against those frozen values. Build receipts identify the exact service that produced each smoke result. [Reference fixtures](../../../fixtures/inference-reference/)

The measurements from 28 October 2026 are retained in the original revision of this document. Use `git show 239da52e9:docs/product/indexing/semantic-index-optimization.md` to inspect them with their original model identities.
