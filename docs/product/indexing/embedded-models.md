# Embedded CPU models

AIRK uses MiniLM to turn text into 384-dimensional vectors. The service embeds pinned FP16 weights, widens them to FP32 at load, and runs the encoder on the CPU with Candle 0.11.1.

## Reindex after upgrading

When a search returns `vector_engine_reindex_required`, open Management, select the affected index and choose **Reindex**. Search resumes after the replacement publication succeeds. Upgrading the service leaves existing vectors in place until you start that reindex.

## Prepare an offline build

Place each model's publisher `model.safetensors`, `config.json` and `tokenizer.json` under `<inputs>/minilm/` or `<inputs>/gte/`. Use CPython 3.13.7 with NumPy 2.3.2 to convert both checkpoints and verify the cache.

```console
python -I -B scripts/provision-local-model.py --source-directory <inputs> --destination <cache>
```

Set `AIRK_BUNDLED_MODEL_DIR` to the absolute cache path before running Cargo. To verify an existing cache, run the same command with only `--destination <cache>`. The native build checks the MiniLM file sizes and SHA-256 digests against the pinned catalog. [MiniLM catalog](../../../crates/airk-retrieval/src/model_catalog.json)

## Verify the service

Run `airksvc --verify-model-smoke` on the built service. The report records the Candle version, MiniLM profile, weight and pipeline digests, vector dimension and agreement between two runs on the same text.

AIRK sizes its inference thread pools from the service CPU budget at startup. Restart the service after changing that budget. If `RAYON_NUM_THREADS` or `CANDLE_NUM_THREADS` is already set, AIRK keeps its value.
