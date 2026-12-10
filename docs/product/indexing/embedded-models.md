# Embedded CPU models

AIRK uses MiniLM to turn text into 384-dimensional vectors and gte to rerank Workbench results. The service embeds each publisher's pinned FP16 safetensors, widens the learned weights to FP32 once at load and runs inference on the CPU with Candle 0.11.1. Installed clients use the models in the service. AIRK re-ranks up to the top 10 results within 6 seconds, or 12 seconds when any result is long. The same limits apply to Screen context. The service counts the query and passage together after truncation and uses 12 seconds if any pair exceeds 256 tokens.

## Reindex after upgrading

When a search returns `vector_engine_reindex_required`, open Management, select the affected index and choose **Reindex**. Search resumes after the replacement publication succeeds. Upgrading the service leaves existing vectors in place until you start that reindex.

## Prepare an offline build

Place each model's publisher `model.safetensors`, `config.json` and `tokenizer.json` under `<inputs>/minilm/` or `<inputs>/gte/`. Use CPython 3.13.7 with NumPy 2.3.2 to convert both checkpoints and verify the cache.

```console
python -I -B scripts/provision-local-model.py --source-directory <inputs> --destination <cache>
```

Set `AIRK_BUNDLED_MODEL_DIR` to the absolute cache path before running Cargo. To verify an existing cache, run the same command with only `--destination <cache>`. The build checks the file sizes and SHA-256 digests in the two model catalogs. [MiniLM catalog](../../../crates/airk-retrieval/src/model_catalog.json) · [gte catalog](../../../scripts/workbench-scoring/gte-catalog.json)

## Verify the service

Run `airksvc --verify-model-smoke` on the built service. The report records the Candle version, MiniLM profile, weight and pipeline digests, vector dimension and agreement between two runs on the same text. The gte result records its model, revision, catalog and profile digests, and the raw logit for a fixed input pair.

AIRK sizes its inference thread pools from the service CPU budget at startup. Restart the service after changing that budget. If `RAYON_NUM_THREADS` or `CANDLE_NUM_THREADS` is already set, AIRK keeps its value.
