# Workbench scoring contract

This contract records the 1.9 Workbench scorer. [Decision 177](decisions.md#decision-177--remove-gte-scoring-local-inference-and-vector-search-in-trim) retires it in Trim.

The resident service uses `Alibaba-NLP/gte-reranker-modernbert-base` to rank a bounded set of passages from an existing Search or Screen context read. It runs offline. Search reranking and Screen context selection each default on. The owner can change either setting independently with `airk scoring on` or `airk scoring off`, adding `--screen-context` for Screen context. [Decision 74](decisions.md)

## Native reads, settings and lifetime

MiniLM continues to retrieve candidates. Scoring preserves each candidate's original text, source locator, indexed revision, scope and ordinary position. Search can reorder up to ten hits at the front of the page. It scores them in ordinary rank order, discloses the scored prefix and how many of the eligible hits were scored, and retains the ordinary suffix and continuation. The user can restore ordinary order from the same response. Screen context can score up to ten eligible optional passages before packing the same budget. It identifies the items scored, preserves pins, required evidence and user edits, and leaves attachment review and Send with the user.

Both operations share one resident instance and retain the original read deadline, resource bounds, revocation checks and single-flight admission. If the time limit arrives while pairs are still being scored, the service keeps the pairs already scored and leaves the rest in ordinary order. If no pair finishes in time, verification fails or the route cannot run, the service returns the still-authorized ordinary order or unscored selection and its typed reason. A revoked source read follows its own refusal. Reranking results may vary with the query, indexed content, and scoring model. Missing platform qualification never disables scoring.

All interfaces project the native settings, model name and revision, observed verification state and actual execution route. Status reads observe the existing state. The service may pre-warm at startup or when scoring is enabled, subject to resource limits. Settings changes use the authenticated owner channel and the reviewed configuration revision.

## CPU-only scoring in 1.9 (decision 86)

MiniLM produces the index embeddings. The service scores retrieved candidates with gte using Candle 0.11.1 on the CPU. For each pair, the classifier mean-pools the final token states, applies a dense layer, exact GELU and layer normalization, then uses a linear classifier with bias to produce one finite FP32 logit. The service ranks by descending logit, breaks ties by ordinary rank and applies a sigmoid once for the public score.

**Pair limit and order.** A request offers its leading candidates, at most ten (`eligible_count`). The service scores them in ordinary rank order. One request holds the scorer at a time. The request has one 6-second scoring budget when every compiled query-passage pair has at most 256 tokens, or one 12-second budget when any pair exceeds 256 tokens. The compiler counts the actual input after truncation, including delimiters. The budget starts when scoring is requested and covers lane wait, any on-demand load, compilation and inference.

**Background load.** The service loads the model in the background at start and again after a scoring-setting or resource change. A read that arrives while a load holds the lane waits `GTE_LANE_WAIT_MS` (2 seconds) and is then answered in ordinary order with the reason `busy`. A change during a load cancels it, but its worker keeps the lane until the load returns, and that model is dropped. The replacement load therefore waits for the lane with no time limit of its own, and its separate `GTE_COLD_MS` budget (10 seconds) starts when the lane is free, so the model ends up resident after the change (fixed 7 December 2026; before, the replacement gave up after `GTE_LANE_WAIT_MS` (2 seconds) and the next read paid for the cold load). The worker releases the retired model and its memory reservation before it hands the lane to a waiting load. Each change starts the load with the ticket that change minted; when two changes overlap, the earlier load is already cancelled and one load runs.

**Deadline and cancellation.** The scorer checks the deadline and cancellation between the attention and feed-forward operations in each of its 22 layers. When the deadline expires, the worker can return the consecutive prefix of completed pairs in ordinary rank order. Later candidates keep their ordinary order, including any pair that finished ahead of a gap. If the worker cannot return a prefix in time, the service reports `timed_out`. A settings change revokes the old result. The active worker holds the lane and memory reservation until its synchronous compute settles.

**Truncation.** Each pair runs at its natural width, up to 512 tokens including the delimiters in `[CLS] query [SEP] passage [SEP]`. A longer pair is shortened for scoring only.

- The scorer accepts queries up to 16,384 UTF-8 bytes. A longer query returns `budget` before tokenization. For an accepted query, the scorer keeps at most 256 tokens, leaving room for at least 253 passage tokens.
- The passage keeps the leading tokens that fit after the query.
- A passage over 8,192 bytes is first cut at a character boundary, which bounds the tokenizer's work.

Scoring the head of the passage is what the model's publisher does by default. The returned result keeps each candidate's full original text, locator, indexed revision, provenance and ordinary position.

**Disclosure.** A result says, for each scored item, when it was scored on a shortened passage, and how many leading passage tokens were scored:

| Field | Where | Meaning |
| --- | --- | --- |
| `eligible_count` | Scored Search metadata and scored Screen context | The leading candidates offered for scoring, at most ten. Fewer scored items means the time limit ended scoring. |
| `scored_passage_tokens` | Each scored Search position | Present when that hit was scored on the first N tokens of its passage. |
| `truncated` | Scored Screen context | The items scored on a shortened passage, each with `item_id` and `scored_passage_tokens`. |
| `scored_query_tokens` | Scored Search metadata and scored Screen context | Present when the query was scored on its first N tokens. |

The CLI, the console, Admin, Workbench and VS Code show the same sentences, from one native owner (`coverage_notes` in `airk-core`) and one shared TypeScript presentation. MCP carries the fields in the `airk.workbench.search-scoring/1` metadata. Rust owns the types; the I2 and I3 schemas and TypeScript types are generated from them.

**Callers.** Neither caller shortens text before scoring. Search passes each hit's whole text, or the name and signature for a code result. Screen context passes each eligible item's whole original text and the whole prompt as the query. Before decision 86, one pair over 512 tokens, or one passage over 8,192 bytes, returned the whole request in ordinary order with `budget`.

**Status.** The status schema is `airk.workbench.scoring-status/3`. The required `availability` field reports `verified` when the CPU scorer is ready and `null` when idle.

## CPU pool and memory admission

MiniLM and gte share Candle's process-wide CPU pool. The `airksvc` startup code in `airk-cli/src/candle_startup.rs` (commit `2253dea16`) reads the service resource policy through `airk-host`. Before any worker threads start, it sets each of `RAYON_NUM_THREADS` and `CANDLE_NUM_THREADS` to the service's inference thread budget unless the operator already set that variable. Startup preserves and reports each override. The scorer in `airk-service` reads `candle_core::utils::get_num_threads()` when choosing how many lanes to admit. A changed CPU budget takes effect for Candle at the next service restart.

Within one request, two scoring lanes can process separate pairs using the same weights, tokenizer and CPU pool. The service considers a second lane when the pool has at least two threads and the host has at least eight logical processors under Balanced or Throughput, or sixteen under Responsive. Otherwise it uses one lane. A change to the preset or service memory limit retires the resident scorer and triggers a new admission decision.

Before loading weights, the service checks its memory limit, existing reservations and freshly observed available host memory. On macOS the observation estimates free and pageable file-backed memory from Mach counters. It reserves 1,280 MiB for the first lane, including weight conversion and scratch space, and 256 MiB for a second lane. The host must also have 256 MiB available for the operating system.

| Scoring lanes | Service reservation | Minimum observed available host memory |
| ---: | ---: | ---: |
| 1 | 1,280 MiB | 1,536 MiB |
| 2 | 1,536 MiB | 1,792 MiB |

When two lanes are eligible, the service tries to reserve both, then tries one if the larger charge fails. If even one cannot be admitted, including when host headroom is unknown, the public reason is `insufficient_host_memory`. The service's `model_failed` log records the required host headroom, requested service charge, service limit, existing reservations and last observed available bytes, or `unknown`. The reservation covers synchronous scoring and teardown.

## Service package and editor bootstrap

The service embeds five files from the build catalog. The converter produces `model.fp16.safetensors` reproducibly from the publisher's FP32 checkpoint at revision `f7481e6055501a30fb19d090657df9ec1f79ab2c`. The other four files are `tokenizer.json`, `config.json`, `LICENSE-Apache-2.0.txt` and `NOTICE.md`. The notice credits Alibaba-NLP for gte and Answer.AI and LightOn for ModernBERT. [Model catalog](../../../scripts/workbench-scoring/gte-catalog.json) · [Decision 74](decisions.md)

The `airk.workbench.gte-catalog/2` catalog binds each filename to its exact byte count and SHA-256 digest. On an admitted load the service authenticates all five embedded files before parsing the model inputs, then widens the learned weights to FP32 once for the resident classifier. The editor reads the service's verification status. Hardware qualification is reported separately.

The CPU scoring profile uses AIRK's framed SHA-256 digest with the domain `airk.workbench.gte-route/2`. Its inputs, in order, are the raw SHA-256 digest bytes of the embedded catalog, the engine name `candle-cpu`, the version `0.11.1` and the filename `model.fp16.safetensors`. The 1.9 implementation lived in `crates/airk-core/src/workbench_scoring/bundle.rs`.

## Native qualification

`airksvc --verify-workbench-scoring-runtime` verifies the embedded scorer on the first frozen query and passage. It reports the model, revision, catalog and profile digests, and the raw logit. Adding `--timing` grades all 30 query-passage pairs and measures one ten-pair request. The 1.9 procedure lived in `crates/airk-service/src/scoring_qualification/README.md`.

Every row must meet all four absolute-error limits. The independent publisher FP32 logit is the reference on every platform. [Frozen publisher logits](../../../fixtures/inference-reference/gte-panel-fp32.json) · [Frozen native rankings](../../../fixtures/inference-reference/gte-scores.json) · [Platform controls](../../../fixtures/inference-reference/gte-precision-controls.json)

| Quantity | Maximum absolute error |
| --- | --- |
| Raw logit versus publisher logit | 0.02 |
| Public score versus sigmoid of the publisher logit | 0.005 |
| Public score versus sigmoid of the observed logit | 0.000001 |
| Raw logit versus captured legacy logit | The absolute difference between that row's publisher and legacy logits plus 0.02, capped at 1.431 for the Darwin arm64 capture and 1.217 for the Windows capture. |

All three positions must match the frozen native ranking in each of the ten query groups. The report identifies the worst row for each limit, every failing row and every ranking mismatch.

The dated Windows and Mac Neo benchmark record preserves the measurements and thread policies used for those runs. [Original measurements and interpretation](https://github.com/iokaio/airk/blob/3d0cafd5840d78fd41f55f60194f910e0125b9ea/docs/campaigns/workbench-v2/scoring-contract.md#L46-L100)
