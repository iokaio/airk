# Built-in Workbench scorer verification

Run `airksvc --verify-workbench-scoring-runtime` on the private service image.
The command authenticates its embedded model and checks the token IDs and
raw logit for frozen row zero. The JSON identifies the model, revision,
catalog, scoring profile, engine, observed logit, reference and peak RSS.

Add `--timing` to measure one ten-pair request and grade all 30 rows.
The receipt identifies zero-based panel rows and groups, reports each raw
logit and public score, the largest errors with their row IDs, and every
three-way order mismatch. A failed gate exits with an error. The per-row
limits are 0.02 against the publisher logit, 0.005 against the publisher
sigmoid and 0.000001 against the sigmoid of the observed logit. The
platform-specific legacy bound equals its reference difference plus 0.02,
capped at 1.217 on Windows and 1.431 on Darwin arm64. [Frozen panel](../../../../fixtures/inference-reference/)

Enable `gte-model-tests` for native scorer and tokenizer tests. Set
`AIRK_BUNDLED_MODEL_DIR` to the cache containing both converted models and
`AIRK_TEST_GTE_PAYLOAD` to its `gte-reranker-modernbert-base` directory.
Run the ignored `gte_measure_ten_short_and_long_pairs` test in the
`release-local` profile to measure the wall time and scored count for ten
short pairs and ten long pairs of about 6 KB each.
[Scorer ownership and admission](../service_runtime/workbench_scoring/README.md)
