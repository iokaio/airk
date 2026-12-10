# Workbench local scoring contract

The resident service uses `Alibaba-NLP/gte-reranker-modernbert-base` to rank a bounded set of passages from an existing Search or Screen context read. It runs offline. Search reranking and Screen context selection each default on. The owner can change either setting independently with `airk scoring on` or `airk scoring off`, adding `--screen-context` for Screen context. [Decision 74](decisions.md)

## Native reads, settings and lifetime

MiniLM continues to retrieve candidates. Scoring preserves each candidate's original text, source locator, indexed revision, scope and ordinary position. Search can reorder up to eight hits at the front of the page. It scores them in ordinary rank order, discloses the scored prefix and how many of the eligible hits were scored, and retains the ordinary suffix and continuation. The user can restore ordinary order from the same response. Screen context can score up to eight eligible optional passages before packing the same budget. It identifies the items scored, preserves pins, required evidence and user edits, and leaves attachment review and Send with the user.

Both operations share one resident instance and retain the original read deadline, resource bounds, revocation checks and single-flight admission. If the time limit arrives while pairs are still being scored, the service keeps the pairs already scored and leaves the rest in ordinary order. If no pair finishes in time, verification fails or the route cannot run, the service returns the still-authorized ordinary order or unscored selection and its typed reason. A revoked source read follows its own refusal. Reranking results may vary with the query, indexed content, and scoring model. Missing platform qualification never disables scoring.

All interfaces project the native settings, model name and revision, observed verification state and actual execution route. Status reads observe the existing state. The service may pre-warm at startup or when scoring is enabled, subject to resource limits. Settings changes use the authenticated owner channel and the reviewed configuration revision.

## CPU-only scoring in 1.9 (decision 86)

AIRK 1.9 runs indexing and scoring on the CPU on every supported platform. MiniLM produces the index embeddings. The built-in INT8 gte model scores the candidates. [Decision 86](decisions.md)

**Pair limit and order.** A request offers its leading candidates, at most eight (`eligible_count`). The service scores them in ordinary rank order. `GTE_WARM_MS` (2 s) and `GTE_COLD_MS` (10 s) are unchanged, and so is the single-flight lane.

**Background load.** The service loads the model in the background at start and again after a scoring-setting or resource change. A read that arrives while a load holds the lane waits `GTE_WARM_MS` and is then answered in ordinary order with the reason `busy`. A change during a load cancels it, but its worker keeps the lane until the load returns, and that model is dropped. The replacement load therefore waits for the lane with no time limit of its own, and its `GTE_COLD_MS` budget starts when the lane is free, so the model ends up resident after the change (fixed 7 December 2026; before, the replacement gave up after `GTE_WARM_MS` and the next read paid for the cold load). The worker releases its session and that session's memory reservation before it releases the lane, so a waiting load never reserves memory beside a superseded session. Each change starts the load with the ticket that change minted; when two changes overlap, the earlier load is already cancelled and one load runs.

**Deadline.** At the deadline the service stops the pair in flight and returns the pairs already scored. They are a prefix of the ordinary order: with several sessions, a later pair that finished before an earlier one is not part of it. The rest keep their ordinary order, and the result says how many were scored. If no pair has finished, the result is ordinary with `timed_out`.

**Truncation.** The model input is 512 tokens: `[CLS] query [SEP] passage [SEP]`. A longer pair is shortened for scoring only.

- The query keeps its first 256 tokens, so every passage keeps at least 253.
- The passage keeps the leading tokens that fit after the query.
- A passage over 8,192 bytes is first cut at a character boundary, which bounds the tokenizer's work.

Scoring the head of the passage is what the model's publisher does by default. The returned result keeps each candidate's full original text, locator, indexed revision, provenance and ordinary position.

**Disclosure.** A result says, for each scored item, when it was scored on a shortened passage, and how many leading passage tokens were scored:

| Field | Where | Meaning |
| --- | --- | --- |
| `eligible_count` | Scored Search metadata and scored Screen context | The leading candidates offered for scoring, at most eight. Fewer scored items means the time limit ended scoring. |
| `scored_passage_tokens` | Each scored Search position | Present when that hit was scored on the first N tokens of its passage. |
| `truncated` | Scored Screen context | The items scored on a shortened passage, each with `item_id` and `scored_passage_tokens`. |
| `scored_query_tokens` | Scored Search metadata and scored Screen context | Present when the query was scored on its first N tokens. |

The CLI, the console, Admin, Workbench and VS Code show the same sentences, from one native owner (`coverage_notes` in `airk-core`) and one shared TypeScript presentation. MCP carries the fields in the `airk.workbench.search-scoring/1` metadata. Rust owns the types; the I2 and I3 schemas and TypeScript types are generated from them.

**Callers.** Neither caller shortens text before scoring. Search passes each hit's whole text, or the name and signature for a code result. Screen context passes each eligible item's whole original text and the whole prompt as the query. Before decision 86, one pair over 512 tokens, or one passage over 8,192 bytes, returned the whole request in ordinary order with `budget`.

**Status.** The status schema is `airk.workbench.scoring-status/3`. The required `availability` field reports `verified` when the CPU scorer is ready and `null` when idle.

**Threads (item 4).** The thread policy is a pure function of the logical processor count and the service resource preset.

- Scoring uses at most half of the logical processors under the Balanced and Throughput presets, and a quarter under Responsive. It never uses more than eight threads or fewer than one. Indexing therefore always keeps at least half of the processors.
- From four threads up, the threads are split evenly across two sessions that score pairs side by side. Below four, one session has them all.
- Thread spinning stays off.
- A change to the preset or the memory limit resets the resident session, so the next request opens it under the new policy.
- **Memory.** Before any session opens, scoring charges the sessions to the service resource reservation (`reserve_optional`), which also checks freshly observed free memory: 512 MiB for the first session and 256 MiB for the second. The charge is held until the sessions close. When two sessions do not fit, one session opens with all of the threads. When one does not fit, the request is ordinary with `insufficient_host_memory`.

| Logical processors | Balanced or Throughput | Responsive |
| ---: | --- | --- |
| 4 | 1 session × 2 threads | 1 × 1 |
| 6 | 1 × 3 | 1 × 1 |
| 8 | 2 × 2 | 1 × 2 |
| 12 | 2 × 3 | 1 × 3 |
| 16 or more | 2 × 4 | 2 × 2 (2 × 4 from 32) |

Measured on 7 December 2026 on the Threadripper PRO 5975WX (32 cores, 64 logical processors, Zen 3 without VNNI), with the `release-local` `airksvc` and `airksvc --verify-workbench-scoring-threads`, run by [measure-threads.ps1](../../../scripts/workbench-scoring/measure-threads.ps1). Each figure is the median of ten warm requests of eight pairs, in milliseconds. The 4-core and 8-core rows limit the whole process to 8 and 16 logical processors with an affinity mask, which approximates a laptop but keeps this machine's memory and cache. The mean processor load in the 60 seconds before each run was 8.4, 6.4 and 5.7 percent, with no build running.

| Sessions × threads | 4 cores, 8 × 512 tokens | 8 cores, 8 × 512 | All cores, 8 × 512 | All cores, 8 × 256 | All cores, 8 × 128 | Peak working set |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 × 1 | 6,027 | 6,052 | 6,177 | 2,638 | 1,223 | 374 MiB |
| 1 × 2 | 3,239 | 3,251 | 3,358 | 1,433 | 685 | 380 MiB |
| 1 × 4 (before decision 86) | 2,046 | 1,922 | 2,031 | 892 | 448 | 381 MiB |
| 1 × 8 | 2,066 | 1,434 | 1,588 | 723 | 375 | 382 MiB |
| 1 × 16 | 2,106 | 1,452 | 1,353 | 664 | 359 | 384 MiB |
| **2 × 2** | **1,867** | 1,844 | 1,872 | 775 | 360 | 548 MiB |
| **2 × 4** | 1,728 | **1,215** | **1,239** | 554 | 265 | 549 MiB |
| 4 × 1 | 1,732 | 1,750 | 1,760 | 728 | 330 | 1,033 MiB |
| 4 × 2 | 1,601 | 1,162 | 1,114 | 453 | 216 | 1,044 MiB |
| 1 × 4, spinning | 1,869 | 1,850 | 1,850 | 752 | 365 | — |
| 2 × 4, spinning | 1,717 | 1,185 | 1,142 | 456 | 200 | — |

What the numbers show:

- Two sessions beat one session with the same total threads: 9 percent at four threads (1,867 against 2,046 ms on 4 cores) and 15 to 22 percent at eight (1,215 against 1,434 ms on 8 cores).
- One session gains nothing from hyper-threads: on 4 cores, eight threads are no faster than four.
- Four sessions are a little faster again but hold about 1 GiB, against 549 MiB for two. Two sessions were chosen.
- Spinning gains 3 to 9 percent. It was left off, because it keeps processors busy between nodes.
- Every policy reproduced the frozen x64 INT8 witness exactly (maximum error 0.0 against the 0.0001 tolerance) on every session. Each session runs the same graph alone, so the thread count does not change the arithmetic.

At these rates eight 512-token pairs take about 1.9 s on a 4-core machine of this speed, which is inside the 2 s warm limit with little to spare. A slower machine, or the Responsive preset, will stop early and report the scored prefix. Not measured: VNNI processors, efficiency cores and battery throttling.

Mac Neo (A18 Pro, 6 logical processors, 8 GiB, macOS 26.5.1), debug `airksvc` at `8138e9dd2` with the Release static ORT, medians of five warm requests of eight pairs. Every policy reproduced the Darwin arm64 INT8 witness exactly.

| Sessions × threads | 8 × 512 tokens | 8 × 256 | 8 × 128 | Peak resident |
| --- | ---: | ---: | ---: | ---: |
| 1 × 1 | 5,061 | 2,040 | 907 | 521 MiB |
| 1 × 2 | 3,417 | 1,366 | 611 | 528 MiB |
| **1 × 3** (the Neo's policy) | 3,064 | 1,234 | 566 | 528 MiB |
| 1 × 4 (before decision 86) | 2,668 | 1,112 | 536 | 528 MiB |
| 1 × 6 | 2,295 | 958 | 478 | 529 MiB |
| 2 × 2 | 2,606 | 1,045 | 464 | 764 MiB |
| 2 × 3 | 2,228 | 884 | 390 | 774 MiB |

On the Neo no policy scores eight 512-token pairs inside 2 s. Its policy, one session of three threads, scores about five of eight such pairs before the limit and all eight pairs of 256 tokens. That is three threads where the service used four before, about 13 percent slower per pair, in exchange for leaving half of the processors to indexing.

## Service package and editor bootstrap

The installer and portable archives include the scorer under `models/workbench-scoring/gte-reranker-modernbert-base/`. In the Windows installer, `models/` sits beside `service/`. In the Windows and Linux portable archives, it sits beside `runtime/` at the archive root. The macOS portable archive carries it in `runtime/AIRK.app/Contents/Resources/models/`. [Decision 75](decisions.md)

The build fetches the publisher's files at revision `f7481e6055501a30fb19d090657df9ec1f79ab2c`. The directory contains `model_int8.onnx`, `tokenizer.json`, `config.json`, `LICENSE-Apache-2.0.txt` and `NOTICE.md`. The notice credits Alibaba-NLP for gte and Answer.AI and LightOn for ModernBERT. Decision 74 records acceptance of the model cards' Apache-2.0 declarations and residual training-data risk.

Packaging checks each file against `scripts/workbench-scoring/gte-catalog.json` and includes it in the signed payload inventory. The service verifies the exact lengths and SHA-256 values at load against the catalog embedded in the signed build. Only a successful check warrants “Verified: matches this build's fingerprints”. Hardware qualification is reported independently. The editor reads status from the service. AIRK makes no runtime model download.

The service uses static ONNX Runtime 1.30.0 through `ort` 2.0.0-rc.10. The INT8 graph (about 151 MB) runs on CPU on every platform. AIRK owns truncation and never pads: each pair runs alone at its natural width. Embedded tokenizer padding stays disabled. [Decision 86](decisions.md)

The CPU qualification selects an INT8 logit witness for Darwin arm64 because
ONNX Runtime's ARM64 MLAS INT8 kernels produce different scalar logits from
x64. On the frozen 30-pair panel, the Mac Neo differed from the x64 INT8
witness by 0.148237 mean and 0.675369 maximum absolute logit error. All ten
groups retained the same full ordering and top hit against both x64 INT8 and
FP32. The Darwin arm64 witness binds the exact frozen tensors, INT8 graph
SHA-256 and static ORT identity. Both targets use the same 0.0001 tolerance
and the independently frozen FP32 ordering assertions.
[Decision 74](decisions.md)