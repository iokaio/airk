# Workbench local scoring contract

The resident service uses `Alibaba-NLP/gte-reranker-modernbert-base` to rank a bounded set of passages from an existing Search or Screen context read. It runs offline. Search reranking and Screen context selection each default on. The owner can change either setting independently with `airk scoring on` or `airk scoring off`, adding `--screen-context` for Screen context. [Decision 74](decisions.md)

## Native reads, settings and lifetime

MiniLM continues to retrieve candidates. Scoring preserves each candidate's original text, source locator, indexed revision, scope and ordinary position. Search can reorder up to eight hits at the front of the page. It scores them in ordinary rank order, discloses the scored prefix and how many of the eligible hits were scored, and retains the ordinary suffix and continuation. The user can restore ordinary order from the same response. Screen context can score up to eight eligible optional passages before packing the same budget. It identifies the items scored, preserves pins, required evidence and user edits, and leaves attachment review and Send with the user.

Both operations share one resident instance and retain the original read deadline, resource bounds, revocation checks and single-flight admission. If the time limit arrives while pairs are still being scored, the service keeps the pairs already scored and leaves the rest in ordinary order. If no pair finishes in time, verification fails or the route cannot run, the service returns the still-authorized ordinary order or unscored selection and its typed reason. A revoked source read follows its own refusal. Reranking results may vary with the query, indexed content, and scoring model. Missing platform qualification never disables scoring.

All interfaces project the native settings, model name and revision, observed verification state and actual execution route. Status reads observe the existing state. The service may pre-warm at startup or when scoring is enabled, subject to resource limits. Settings changes use the authenticated owner channel and the reviewed configuration revision.

## CPU-only scoring in 1.9 (decision 86)

Decided by the user on 7 December 2026; the coordinator recorded the contract details. Scoring runs on CPU with the INT8 graph on every platform. The GPU routes described under [Superseded GPU routes](#superseded-gpu-routes-history) are removed from the build and the product.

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

**No GPU options.** 1.9 offers and mentions no GPU option. The MiniLM embedding GPU settings and the `service.allow_gpu` operation are removed with the scoring routes, and embeddings always run on CPU ([decision 86](decisions.md), point 7).

**Status.** The status schema is `airk.workbench.scoring-status/3`. The active route is CPU or absent. `fallback_reason`, `active_route.detail` and the `workbench.scoring.gpu` setting are removed, together with the GPU-only read refusal values listed in [decision 86](decisions.md).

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

The build fetches the publisher's files at revision `f7481e6055501a30fb19d090657df9ec1f79ab2c`. The directory contains `model_int8.onnx`, `tokenizer.json`, `config.json`, `LICENSE-Apache-2.0.txt` and `NOTICE.md`. Decision 86 removed `model_fp16.onnx`. The notice credits Alibaba-NLP for gte and Answer.AI and LightOn for ModernBERT. Decision 74 records acceptance of the model cards' Apache-2.0 declarations and residual training-data risk.

Packaging checks each file against `scripts/workbench-scoring/gte-catalog.json` and includes it in the signed payload inventory. The service verifies the exact lengths and SHA-256 values at load against the catalog embedded in the signed build. Only a successful check warrants “Verified: matches this build's fingerprints”. Hardware qualification is reported independently. The editor reads status from the service. AIRK makes no runtime model download.

The service uses static ONNX Runtime 1.30.0 through `ort` 2.0.0-rc.10. The INT8 graph (about 151 MB) runs on CPU on every platform. AIRK owns truncation and never pads: each pair runs alone at its natural width. Embedded tokenizer padding stays disabled. AIRK ships no vendor libraries and 1.9 has no GPU scoring route. [Decision 86](decisions.md)

The CPU qualification selects an INT8 logit witness for Darwin arm64 because
ONNX Runtime's ARM64 MLAS INT8 kernels produce different scalar logits from
x64. On the frozen 30-pair panel, the Mac Neo differed from the x64 INT8
witness by 0.148237 mean and 0.675369 maximum absolute logit error. All ten
groups retained the same full ordering and top hit against both x64 INT8 and
FP32. The Darwin arm64 witness binds the exact frozen tensors, INT8 graph
SHA-256 and static ORT identity. Both targets use the same 0.0001 tolerance
and the independently frozen FP32 ordering assertions.
[Decision 74](decisions.md)

## Historical proposal through 4 December 2026

The following proposal records the retired Qwen design, its measurements, and qualification procedures. Decision 74 above governs the current release.

<details>
<summary>Archived Qwen proposal and measurements</summary>

**WB-4-SCORING, step 1.** The resident service owns optional
Qwen3-Reranker-0.6B scoring for reranking human search results and selecting
screen context. Decisions 23 and 30 assign CUDA to discrete NVIDIA adapters on Windows and to NVIDIA on Linux x64,
and WebGPU to the other supported GPU scenarios. Each route has its own native
profile. The service loads at most one instance. Both settings start off. Ordinary search and context remain available
from the same scoped native reads in every scoring state. At this baseline the
resident executable is `airk` and the lightweight client is `airk`. Decision
19 renames them `airksvc` and `airk` respectively. The ownership rule applies
throughout the cutover. The proposed identities and numerical limits below
require recorded contract review before implementation. [Decisions 12, 13, 18–21, 23 and 30](decisions.md) · [Phase 4 and 5 plan](implementation-plan.md) ·
[Phase 0 build baseline](phase0/build-baseline.md)

## Decision 49 opt-in

Scoring starts off for every target. A fresh install downloads no scoring
model. The owner reviews the selected profile, exact catalog bytes, GPU
use and detected adapter before choosing Download or Cancel. Confirmation
on the authenticated owner channel binds the offer and settings revision.
Cancel leaves settings unchanged and makes no model request. Decision 51
lets the user confirm Download in the browser Workbench opened by the native
helper. The project-scoped call carries only the profile ID and affirmative
confirmation. The helper checks the reviewed profile, byte count, digest and
settings revision against a fresh owner-channel read before enabling Search.
Browser Management shows read-only status and download progress. The
resident offers eligible profiles before their files are downloaded. Ordinary Search stays available during downloads.
Disable returns ordinary results and leaves cache removal as a separate choice.

## Target scoring profiles

Decision 48 selects the Qwen-published [Qwen3-Reranker-0.6B checkpoint](https://huggingface.co/Qwen/Qwen3-Reranker-0.6B/tree/e61197ed45024b0ed8a2d74b80b4d909f1255473)
at e61197ed45024b0ed8a2d74b80b4d909f1255473. The original weights file is
1,191,588,280 bytes and has raw SHA-256
27cd75a405b9c1b46b59abfd88aaa209e6fed2a1972cde9b70e7659537c5e65b.
The nine authenticated export inputs include that single weights file, the
tokenizer JSON, six small checkpoint files and the Apache-2.0 license. Six
additional publisher metadata files establish provenance. The source lock gives
raw SHA-256 and byte lengths for every file and Git blob IDs for the publisher
Git files. The maintained attribution travels with each export.
The archived lock is available with `git show 89e11ac67:scripts/workbench-scoring/qwen-06b-source-lock.json`.

Before export or reference work, authenticate the files locally and offline.
The exporter records the roster digest, tokenizer, prompt wrapper, script
digests and complete output closure. Decision 47 authorizes publication of
the 0.6B parts. The 4B research files stay on disk for a possible future profile.
The release catalog only admits the 0.6B publisher, source and profile identities.


Bind the served tokenizer to the exact publisher JSON and the native
`tokenizers` 0.23.2 build. Preserve the existing archive/part limits, including
1 GiB per part and up to 16 parts per logical asset. Source checkpoint shards
are export inputs. The offered bytes are the independently pinned native
graph, ordered external weight data, compiler and tokenizer assets, and
required notices. Approve the exact native part roster at the release tag. Decision 35 uses
the AIRK Hugging Face model repository iokaio/airk-arbiter-models at an
immutable commit as the primary source, with the matching AIRK GitHub
Release as the backup. A source change is visible in scoring status.
Refuse an integrity mismatch from either source. Each logical file and its ordered
parts bind their byte lengths and SHA-256 values. Every declared backup supplies
the same complete logical asset with equal ordered part pins. A source pin, an
estimated packed size or a structurally valid URL grants no downloadable
offer. Core origin and part validation (`git show 609d3ae1e:crates/airk-core/src/arbiter/downloads.rs`) ·
Native asset owner (`git show 609d3ae1e:crates/airk-service/src/service_runtime/arbiter/assets/CONTRACT.md`)

**Shared scoring contract.** Every target serves the same
`airk.workbench.passage-relevance/1` task and `qwen_no_yes_logits/1` readout.
Each combination of OS/architecture, execution provider, backend and
hardware fit has a distinct profile ID and asset roster. The same publisher
checkpoint underlies every export. Identical asset bytes may share
content-addressed storage after verification. Hardware measurements apply
to the exact target profile.

| Route | Profile ID pattern | Runtime and execution provider |
| --- | --- | --- |
| Windows x64 and Linux x64 on NVIDIA | `workbench-qwen3-reranker-0.6b-cuda-w8-fp16-<target>-v1` | Statically pinned ONNX Runtime 1.30.0 with the native CUDA execution provider and Rust `ort` 2.0.0-rc.10. Pin the respective Windows or Linux CUDA toolchain, provider and driver/compute fit. |
| Every other supported GPU scenario, including Apple Silicon and Intel macOS, Windows or Linux Radeon, Intel and other GPU vendors | `workbench-qwen3-reranker-0.6b-webgpu-w4-fp16-<target>-<backend>-<adapter-class>-v1` | Propose the in-process, statically built ONNX Runtime 1.30.0 native WebGPU execution provider with Dawn, using Metal on macOS, Direct3D 12 on Windows and Vulkan on Linux. |

| Host CPU fallback | workbench-qwen3-reranker-0.6b-cpu-w4-fp32-<target>-cpu-x86-64-v1 | Native ONNX Runtime CPU provider. Block-32 Int4 MatMulNBits weights, FP32 operands and activations, and the same float32 two-logit output. The CPU graph, asset pins and fit are independent. |

Use the full Rust target triple for `<target>`. Core owns the finite
adapter-class and backend labels that appear in each release. Windows and
Linux builds may contain both providers so the same service install can serve
independently qualified profiles. Freeze the exact linkage, backend build
flags, provider options, runtime identity and binary and license closure per
target. Resolve optional GPU dependencies inside verified provider admission.
Require the service image to start and serve base retrieval without GPU
libraries, including when the other provider is present. For WebGPU start from the pinned ORT source
`f2c39fe2f838cf35ce7da92824f5a5e3ee6e88a7` with native `--use_webgpu`. Pin that
build's Dawn revision, transitives, patches, toolchain and archive hashes
before qualification. WebGPU runs in the resident service. The editor/browser
never initializes a model session. [AIRK ORT source lock](../../../scripts/static-onnx-runtime-lock.json) ·
[ORT native WebGPU provider](https://onnxruntime.ai/docs/execution-providers/WebGPU-ExecutionProvider.html) ·
[Pinned upstream build flags](https://github.com/microsoft/onnxruntime/blob/f2c39fe2f838cf35ce7da92824f5a5e3ee6e88a7/tools/ci_build/build.py) ·
[Runtime builder](../../../scripts/build-service-runtime.py)

**CUDA W8/FP16.** Apply unsigned affine 8-bit quantization to linear weights in
row-major blocks of 32 input weights. Zero-pad a short final block for statistics
and discard its padded elements at execution. In float32 compute
`scale = max((high - low) / 255, 1e-12)` and
`code = clamp(round_ties_even((weight - low) / scale), 0, 255)` with no clip
search. Store unsigned byte codes and FP16 scale and lower-bound offset.
Dequantize as float32 `code * stored_scale + stored_offset`, then round once to
FP16 for compute. The research reference uses float32 scale and offset before
its final FP16 cast. Qualify the proposed stored-scale math independently.
Preserve the tied embedding/output weights and unquantized tensors in FP16.
Prior quantization reference (`git show 609d3ae1e:scripts/arbiter-answer-eval/arbiter_pair_probe.py`)

**WebGPU W4/FP16.** Propose the pinned ORT weight-only symmetric round-to-nearest
Int4 export for constant linear weights, with 32-input blocks along the
reduction axis, packed nibbles, FP16 scales and the corresponding
`com.microsoft::MatMulNBits` weight encoding. Preserve the tied embedding/output
weights and unquantized tensors in FP16. Use FP16 operands and activations and
float32 output logits. Record and qualify the exact provider accumulator and
epilogue precision, quantizer and zero-point packing against an independently
decoded reference. Keep the packed weight representation resident and prove
the actual allocation bounds, including any transient expansion. Select a
physical adapter with the `shader-f16` feature and the limits the graph needs.
Use the same task/ABI and input budgets on both routes. Freeze the exporter,
graph and data pins, tensor census and wider accumulator behavior per target.
Refuse unsupported operators, wrong-device assignment or hidden CPU/software
execution before accepting a scored result. [ORT weight-only Int4 export](https://onnxruntime.ai/docs/performance/model-optimizations/quantization.html#quantize-to-int4uint4) ·
[WebGPU device and limits specification](https://www.w3.org/TR/2026/CRD-webgpu-20261116/)

Reuse the maintained `QwenRerankYesNoV1` pair-building semantics. One input pair
binds the original question and one native source window. Use its fixed
publisher instruction, nonthinking wrapper, injective escaping and separate
prefix/body/suffix tokenization without added special tokens. Left-pad with
token 151643 and use masked padding and explicit positions. The proposed
graph ABI takes int64 `input_ids`, `attention_mask`, `position_ids` of shape
`[B,1024]`, where `1 <= B <= 8`, and returns finite float32 `scores[B,2]` in
`[no=2152, yes=9693]` order from the final live position. Compute the two-logit
softmax in stable arithmetic for display and rank by the unrounded
float64 difference `yes − no`, which preserves the order of the exact
softmax. Preserve ordinary rank on exact ties.
Reject malformed output, size violations or nonfinite scores for the entire
optional result. Score communicates relative relevance. The graph emits no
text or suggested operation. Native compiler contract (`git show 609d3ae1e:crates/airk-retrieval/src/arbiter/compiler/CONTRACT.md`) ·
[Publisher readout](https://huggingface.co/Qwen/Qwen3-Reranker-0.6B/blob/e61197ed45024b0ed8a2d74b80b4d909f1255473/README.md)

Pin the exact UTF-8 wrapper components before export or reference comparison.
The prefix SHA-256 is
`b09144c543bfe3e0dcde88b2bf54986c50060c9f31d9fe98916e1b7f1ad3b80b`.
The suffix SHA-256 is
`5ca215121bd0820099042d7d3949d5b77533e17ad13bb8e6104d37029e7ea54d`.
Retain both in the export receipt with the pinned tokenizer and independent
native/reference token-vector witnesses. Require exact prefix, escaped pair body
and suffix token alignment, including the final decision position and the
single-token `no` and `yes` IDs. The checkpoint's Jinja file is authenticated
input evidence. The native fixed wrapper supplies the executable prompt policy.
Reference alignment and pins (`git show 609d3ae1e:scripts/arbiter-answer-eval/qwen_replay_conformance.py`)

### Identities and target fit

Core owns canonical Rust types and validation. Use the existing
`framed_digest` for proposed versioned domains. Canonical JSON for a framed
record is UTF-8 compact Rust serialization in the record's declared field
order, with sorted keyed collections, no trailing LF, duplicate/unknown fields
refused and no floating point fields in identity records. Hash transport files
and embedded catalog bytes as-is with raw SHA-256. Freeze field names, order,
canonical fixtures and refusal cases at review before wiring consumers.

| Identity | Proposed binding |
| --- | --- |
| Task policy | `airk.workbench.scoring-policy/1` over LF-canonical owning compiler and ranking/selection policy bytes in declared order, including the exact wrapper, escaping, tokenizer handling, tie, overflow and omission rules. |
| Profile | `airk.workbench.scoring-profile/1` over one canonical descriptor with fields in order: profile ID, publisher and revision, ordered source pins, quantization/exporter identity, tokenizer/compiler IDs and pins, target OS/architecture and adapter/fit class, runtime/provider/backend and ABI, task and readout IDs, policy SHA, operating limits, ordered logical file/part pins and source locations, license/notice pins. The profile digest itself and target qualification are outside this descriptor. |
| Catalog and hardware measurements | The compiled manifest pins its own exact length and SHA-256 and lists the release tag, target, profiles, and each file's length and SHA-256. The staging hardware measurements record the same catalog hash and a separate evidence row for each measured profile, together with the exact service/client images and reviewed inputs. |
| Scoring attempt | `airk.workbench.scoring-attempt/1` binds purpose, exact scope/publication and authorization snapshot, configuration revision, profile/policy, request budgets, ordinary order and the ordered native candidate IDs and original windows. A compiled-input identity also binds the exact tokenizer/compiler, transformed text, tensor axes/bytes, and readout. Both stay in native custody. |

### Target detection, selection and fit

Only the resident service probes targets and loads model sessions. It first
checks the operation's scoring setting, existing service-wide GPU opt-in,
the native build, and OS/architecture. Status can report eligible profiles and
device observations before it loads weights. Use the
native adapter inventory and the provider's device enumeration in the service.
Capture vendor/device and stable adapter identity (PCI/UUID or OS registry
identity as applicable), backend and driver/build, hardware versus software
flags, supported compute features, buffer limits and current measured memory
headroom. On CUDA, match the selected physical NVIDIA device to its provider
device and compute capability. On WebGPU, use Dawn's native hardware adapter
and actual registered device identity. Require an explicit provider/device
binding with observed assignment. A browser-reported adapter, provider
availability string or vendor name alone supplies no authority.

Map each eligible NVIDIA adapter on Windows x64 or Linux x64 to CUDA.
Map other eligible GPU scenarios to WebGPU on their approved native backend.
WinML, DirectML and ROCm providers are never built, linked, probed or admitted.
Reject software adapters and unrecognized assignments. Match the live
provider, OS, driver, adapter/compute and memory-fit row in the authenticated
target roster. Preserve an existing eligible resident selection. Otherwise use
the verified native adapter preference, with qualified CUDA ahead of qualified
WebGPU on mixed-adapter Windows/Linux systems and stable adapter identity
breaking remaining ties. Establish the chosen offer and digest before owner
acquisition. An unavailable CUDA row for an NVIDIA device on Windows/Linux
cannot confer WebGPU authority on that device. Before load, recheck the
selected row, asset pins, live measurements and configuration revision under
one shared reservation. One admitted read gets one provider and one attempt.
A lost device, expired row or changed fit yields ordinary results, subject to
canonical read liveness. Settle the old instance and its reservation before
admitting a different profile. Never load a second target in parallel.

The initial fit limits apply to the 0.6B exports. Native measurements are
required before claiming a qualified fit.

| Target memory class | Minimum available before reservation | Incremental peak budget |
| --- | --- | --- |
| NVIDIA CUDA | 6 GiB dedicated device memory and 4 GiB host RAM | 5 GiB device and 3 GiB host |
| WebGPU discrete | 4 GiB dedicated device memory and 4 GiB host RAM | 3 GiB device and 3 GiB host |
| WebGPU integrated or unified | 5 GiB in the lower of the adapter budget and live host RAM | 3 GiB combined and at least 2 GiB headroom |
| CPU | 4 GiB host RAM | 2 GiB host and at least 2 GiB headroom |

Decision 42 still requires live physical RAM to cover the admitted CUDA
working set plus a 2 GiB safety margin. CUDA keeps separate arena and
device headroom and splits batches into sequential chunks when needed.
CPU admission uses live host RAM and the same safety margin. Fit failures
retain the typed reason and the full ordinary results. The historical
4B peak of 11.73 GiB is evidence only for that checkpoint.


Windows shared-memory adapters use WebGPU W4/FP16. The target catalog
marks them unverified until a native run qualifies the exact adapter,
driver and provider fit. Under decision 36, unverified profiles use the
same defaults and may be offered with the unverified label. Model asset
integrity checks still apply. Each
signed qualification row records its memory class and must match the
catalog fit. The shared-memory reservation uses the lower of the
adapter's observed available shared system-memory budget and the
system's available RAM. Keep at least 2 GiB unreserved throughout the
operation, with a 6 GiB minimum before admission and a 4 GiB combined
peak ceiling. Missing telemetry and insufficient headroom have separate
typed refusal reasons and lead to ordinary search or context.

For shared memory count host and GPU allocations together without counting
shared pages twice. Record device-reported limits alongside observed available
memory and model-free controls. Require the exact tensor/buffer sizes and the
`maxBufferSize` and `maxStorageBufferBindingSize` required by the WebGPU
export. A total installed memory or graphics brand is insufficient.
Unavailable or unreliable telemetry refuses optional load. Reserve disk from
the independently measured full asset, staging and cache closure before any
acquisition. The common approved query, token, concurrency and elapsed limits
continue to apply to every row. Freeze and qualify any narrower row limits.

Offer the authenticated CPU profile if GPU use is off or no GPU route
matches the hardware. CPU uses the same resident and single-model allowance.
GPU providers still forbid implicit CPU execution. A matching GPU attempt
that fails fit or execution falls back to the ordinary results for that read.

## Earlier native reads, settings and lifetime

- **Search.** Freeze the complete ordinary response, including the stable
  candidate identity, publication, original order and continuation. Score the
  first at most eight available hits of its current page. Reorder only that
  prefix by score, retain the rest in ordinary order, and disclose coverage
  and any unscored suffix. Preserve the actual returned text, locators,
  provenance, readiness and paging semantics. The person can switch to the
  exact original order from this response without a new retrieval or inference.
- **Screen context.** Start from the same native context candidates and budget
  as ordinary assembly. Reorder the first at most eight eligible optional
  passages and run the existing deterministic budget/packing rule. Preserve
  required evidence, pins and user edits. Keep both ordinary and scored
  selections from the frozen read and let the person inspect either and edit
  the final evidence before a send. Automatic work ends with presentation.
  [Search and context design](design-recommendations.md#7-local-qwen-inference)
- **Operating bounds.** One native attempt, at most eight pairs and 8,192
  padded model tokens, up to 16,384 UTF-8 query bytes and 8,192 UTF-8 bytes per
  original source window. Reuse the existing canonical source window. A pair
  outside the bounds or the 1,024-token compiled width falls back for the full
  attempt. One running optional attempt per service and at most one waiting
  attempt sharing the same model lane. Propose at most 2 s of optional warm
  wait/work and 10 s for cold initialization plus work, bounded by the earlier
  original read deadline measured before entering the queue. No extra canonical
  read, refill, retry, generation or outbound model call. Decision 40 lets
  CUDA execute the same request in consecutive arena-sized chunks. Each
  candidate is scored once. The service rejoins logits in original candidate
  order before ranking, so chunk boundaries do not change tie-breaking.
  The measured CUDA arena supports two rows per chunk with margin. A smaller
  live arena reduces the chunk to one row when it fits, then refuses scoring
  if even one row would leave too little headroom.
- **User choices.** Persist separate Search and Screen context booleans, both
  false for fresh installs and upgrades. Each live setting authorizes only its
  supported operation. Returning to ordinary order in a displayed Search
  result uses its existing base response without another request. The service owns the settings CAS and revision; old stage selections,
  enrollments, enabled flags and cache bytes confer no scoring consent. Define
  the new versioned settings record at review with the Store owner before its
  first write. Preserve existing formats and retained predecessor state.
- **Load and delivery.** Settings changes, health, discovery, install and explicit
  acquisition perform zero model loads. The first eligible, enabled read after
  verified acquisition admits a single-flight load. Concurrent CLI, VS Code and
  browser reads share that resident instance. The service fences new work on
  revocation and shutdown, and joins the actual native work before dropping its
  lease and asset pins. Each residency starts only after both the prior instance
  and in-flight work have settled. Preserve one instance while authorized and
  useful. Any reload policy must preserve decision 19 and receive review with
  the lifecycle contract. An expired or canceled caller can receive ordinary
  output only if the canonical read remains deliverable. Unknown native work
  keeps its reservation until observed settlement. Recheck configuration and
  source/publication liveness before delivering optional results. If only the
  scoring cut changed, return ordinary results with the applicable reason.
  A revoked canonical read follows its own refusal.
- **Fallback and acquisition.** Disabled, missing/corrupt assets, unsupported
  target or fit, revoked configuration, busy lane, overflow, timeout or failed
  scoring leave the verified ordinary result available within its own contract.
  Give typed readiness, refusal and recovery details and label the actual
  scoring state. The service alone admits explicitly requested downloads under
  current configuration revision, installation and offered profile, even for
  targets with cached assets. Reuse verified cache without reopening source
  trust. Verify the complete native descriptor, ordered parts, full logical
  files and license/notice closure before atomic visibility. Status, enabling
  a setting and a search with missing assets make zero acquisition requests.
  Preserve joined cancellation, recover/remove custody and origin restrictions.
  Keep bundled MiniLM and ordinary index retrieval in their existing roles.

Human Search attaches `airk.workbench.search-scoring/1` under the existing
tool envelope's `_meta`. It binds the exact native scope and carries either
the profile and scored prefix positions or a typed ordinary-retrieval
reason. The canonical body and delivery receipt retain the same original
passages, locators and order. The service measures the full encoded
envelope after adding metadata. If the scored annotation exceeds that
budget, it can still send the existing ordinary body. The console displays
the score order by original position. Browser and VS Code present the
scored prefix and ordinary suffix and can restore the original order
from the same reply. A Windows CUDA `insufficient_host_memory` refusal
is visible beside those ordinary results.

Core owns the additive capability, status/offer, management and optional
scoring-result contracts. The service is the sole authority for their values.
Capability identifies the operation and version range. Status identifies the
authenticated installation, profile SHA when offered, target/fit, configuration
revision and both settings, readiness and typed failure/recovery. Configuration
and provisioning carry the expected revision, and provisioning carries the
selected profile SHA. Scored emits the actual profile, candidate IDs, ordinary
ranks, scores and omissions. Ordinary returns the base result and the reason
when optional scoring was requested. Keep native source records and opaque
continuations intact. Generate shared interface types and semantic cases from
Rust at review. The browser uses the service's local scope and peer checks.
Decisions 20, 21 and 51 keep acquisition and cache changes on the authenticated
owner channel. CLI and VS Code use the native owner. Browser Workbench confirms
the reviewed offer through its native helper. Admin Management reads status
and links to the project Workbench. The service refuses direct web mutations.
All surfaces use the service's scoring and ordinary retrieval results.
## Build-pinned model verification

Verified means the model matches this build's pinned fingerprints. The
code-signed AIRK service embeds the scoring manifest, its exact byte length
and its SHA-256. The manifest records lengths and SHA-256 values for every
logical model asset and each ordered download part. It also pins the
tokenizer, compiler and notices. The service reads these fingerprints from
its own build. Settings, offers and downloaded metadata supply no authority
to replace them.

Use the immutable Hugging Face source first and the GitHub Release fallback
on a source failure. A wrong length, wrong digest or filename outside the
manifest refuses the affected acquisition. The cache publishes a readiness
record after checking all model assets. Before loading a model, the service
rechecks its exact bytes under held file custody.

Verification status does not gate scoring eligibility or add an opt-in
under decision 36. Scoring starts off under decision 49. A missing model,
integrity failure, insufficient memory or runtime failure returns ordinary
results with its typed reason. Windows staging can retain hardware and
quality measurements for the signed native candidate. Those measurements
describe the tested provider, fit and behavior independently of the model
fingerprint status.

## Earlier service package and editor bootstrap

The native service and its exact model manifest travel as part of the
platform package. Installer and VSIX bootstrap continue using their native
payload trust and placement checks. The VSIX retains
`extension/out/help-manifest.json` as its single published Help payload. It
and the service Help index use the same validated release corpus.

[Approved Help plan](help-plan.md#release-packaging-and-static-help) ·
[Bootstrap trust contract](../../../packages/vscode/src/airkctl/bootstrap/CONTRACT.md)
## Qualification and release disposition

1. After contract approval, use the published pins and maintained exporter to
   produce fresh native assets and record the rights, reproducible export,
   manifest and dependency evidence. Freeze the scoring policy, limits,
   platform route, exact candidate images and case rubrics. Use the guarded
   same-owner fixtures, reviewed storage budget and exact test scopes.
2. Use independently authored expectations on munarium, askthefiles and
   ServiceWire real human searches and screen-context tasks. Seal graded
   relevance, required source locators and evidence before running any arm.
   Compare ordinary and scored results from identical queries, candidate sets,
   publications, settings cuts and budgets. Record search nDCG@8, first useful
   rank, correctly selected evidence within the context budget and critical
   passage losses, per repository and overall. Inspect changed cases against
   exact source windows and citations. Each exact frozen WebGPU W4/FP16
   export must independently preserve required evidence on every critical
   case and show zero aggregate regression in either use against ordinary
   search and ordinary screen context. Equal results meet the WebGPU floor.
   CUDA promotion also requires a measured improvement in both uses.

   Before any WebGPU target qualifies, compare that same W4/FP16 export
   head to head with the qualified CUDA W8/FP16 profile and the pinned
   FP16 publisher reference on the same suite. Bind the exact export and both
   reference identities. For each reference, record search nDCG@8 delta,
   first-useful-rank delta, top-8 rank agreement on stable candidate IDs,
   screen-context selection agreement on source IDs, and critical-passage
   loss delta. Freeze the metric definitions, aggregation, maximum allowed
   degradation for each delta and minimum agreement for each agreement metric
   before observing results. Run and record both comparisons for every
   export. Bind the frozen limits, per-case results, per-repository and
   aggregate comparisons, and exact run identities into the qualification
   receipt. Missing comparisons or limits leave qualification incomplete.
   Record any degradation beyond the frozen limits and the measured provider
   fit in the hardware evidence. Track native per-platform improvements
   separately from the model fingerprint status. Qualify a revised
   quantizer or recipe against a fresh frozen comparison suite.
3. On each offered target, qualify the exact signed service where applicable,
   provider stack and fit row. For CUDA, compare native prompt, tensors,
   logits, tie behavior and ranking against the pinned independent publisher
   and exact W8 references. For each WebGPU batch, including Metal, D3D12,
   Vulkan and Radeon V620, prove native prompt and tensor equality and
   logit, tie and ranking parity to the independently evaluated reference
   for the exact W4/FP16 export with completed step 2 evidence, including
   exports with a noted reference gap. Freeze numeric tolerances and ranking
   acceptance rules before any target run. A different export
   or native drift outside these tolerances blocks the target and requires a
   fresh step 2 on the intended export and execution behavior before
   repeating target qualification. Retain the prior comparison evidence.
   Use native cold/warm and concurrent traces for initialization count, queue and end-to-end
   p50/p95, model work, peak host/device/disk usage, foreground retrieval and
   control noninterference, cancellation and actual release. Exercise max
   width/batch, limits, warm sharing across matching transports and all-off
   load/network counts. Apply the policy ceilings and verify the lightweight
   client's dependency and packaged-image roster.
4. Verify the compiled manifest length and SHA-256. Acquire the matching
   bytes by the primary and fallback routes. Refuse a wrong length, wrong
   digest or unlisted filename. Check empty and partially acquired caches,
   independent settings switches, stale offer and configuration, and
   unsupported fit. Compare exact model and status results across CLI,
   VS Code and browser Workbench. Verify that a matching model is labeled
   Verified and that the opt-in and typed fallback behave the same for
   offers without a verified acquisition. Check original result bytes and
   order, expected network and load counts, and teardown. Exercise the
   existing native package and VSIX bootstrap trust checks.
   [Phase 5 and 6 plan](implementation-plan.md) ·
   [Read interface parity](../../product/interfaces/read-interface-parity.md)
5. The build and qualification owner runs a separate native batch for each
   offered target/backend and hardware fit. A Windows result grants no Linux
   CUDA or WebGPU evidence. Apple Silicon evidence grants no Intel macOS
   coverage. Windows D3D12 evidence grants no Linux Vulkan coverage, and
   neither Radeon nor Intel evidence grants another vendor fit.

   | Qualification route | Host and scope |
   | --- | --- |
   | Windows x64 CUDA | This Windows x64 workstation with the NVIDIA RTX A6000. Observe the live CUDA driver, adapter and headroom before launch. Use a private test installation and the exact signed candidate. |
   | Linux x64 CUDA | An authorized native Linux x64 machine with an NVIDIA CUDA-capable GPU such as an RTX A6000 or another intended fit with adequate device/host headroom. Use its own Linux driver/runtime and exact candidate. WSL or a VM without the intended native GPU/driver evidence supplies no Linux release qualification. |
   | macOS arm64 WebGPU/Metal | After the full release, use the 8 GiB Apple Silicon Mac Neo over the existing SSH route. Verify the SSH UID against the logged-in human before each batch, budget its physical storage and unified memory, retain receipts outside target, and clean that target after the batch. If the Neo cannot fit, record that outcome and obtain an authorized higher-memory Apple Silicon host for the row actually offered. |
   | macOS x86_64 WebGPU/Metal | After the full release, use an authorized physical Intel Mac with the specific Metal GPU class/driver it will cover. Run the x86_64 signed service natively and test the actual GPU. |
   | Windows x64 WebGPU/D3D12 | This RTX A6000 workstation runs the frozen W4 quality and CUDA comparison and exercises D3D12 via forced selection compiled into the test harness only. An authorized Windows host with the exact supported Intel or shared-memory fit is needed to qualify that fit. Radeon is deferred until after the full release. |
   | Linux x64 WebGPU/Vulkan | An authorized native Linux x64 host with the intended Intel hardware and Vulkan driver stack. Separate native boots on the same physical host are acceptable with independent driver/backend and image receipts. Radeon is deferred to the V620 run below. |
   | Other WebGPU scenarios | A native host with the actual intended GPU class, backend, OS/architecture, driver, shader features and memory configuration. Qualify discrete and shared-memory rows independently wherever both are advertised. |

   Windows and Mac Neo are identified hosts. Linux CUDA, the Intel and
   other WebGPU hosts, and Intel Mac access must be confirmed. No local
   Radeon host is available. Reserve physical storage, protected staging/cache and OS headroom
   before any write-heavy batch. Record the first representative peak where
   unknown and settle model and build writers before handoff. Report base-only
   package and ordinary search behavior on each shipped target that cannot
   advertise scoring. The coordinator records accepted coverage. Exact
   native exports, artifact pins and qualification for all rows are still
   pending. [Mac Neo execution procedure](../agent-current-work.md) ·
   [Earlier Mac Neo hardware observation](../../history/campaigns/arbiter/knownissues.md)

### Deferred Radeon qualification on Azure

Radeon uses the native WebGPU profile. Workbench offers the same opt-in and
asset checks for an eligible adapter as it does on the other supported
routes. Hardware measurements describe the exact Radeon backend, driver
and fit covered by that run.
Run the rehearsed Radeon harness after the full release, following the other native qualification batches.
Use one hourly rented Azure NGads V620-series VM at a time with the AMD
Radeon PRO V620. Use separate Windows D3D12 and Linux Vulkan batches for any
Radeon rows to be promoted. A passing V620 guest qualifies the exact guest
GPU partition, backend, driver, OS and fit covered by its evidence. Other
Radeon classes keep the unverified label until independently covered.
[Azure V620 sizes](https://learn.microsoft.com/en-us/azure/virtual-machines/sizes/gpu-accelerated/ngadsv620-series) ·
[Windows AMD driver guidance](https://learn.microsoft.com/en-us/azure/virtual-machines/windows/n-series-amd-driver-setup) ·
[Linux AMD driver guidance](https://learn.microsoft.com/en-us/azure/virtual-machines/linux/azure-n-series-amd-gpu-driver-linux-installation-guide)

1. Prepare the maintained provisioning, test and teardown scripts and run
   no-resource rehearsals for normal exit, failed or ambiguous creation,
   interruption and cleanup handoff. Freeze the approved subscription,
   region/quota, exact SKU/GPU partition, hourly rate and Windows/Linux image
   and driver pins, private access path, a fresh run-tagged resource group,
   protected off-VM receipt location and one absolute expiry. Select a SKU
   with enough usable memory above the admission floor. Verify rate and quota
   when scheduling. Obtain the user's all-in cost ceiling and maximum runtime
   at that time, accounting for both OS runs, VM time, disk, network, and
   teardown margin. Missing budget, quota, verified human authorization or
   independent cleanup coverage blocks provisioning.
2. Persist the subscription, exact new resource group, run/expiry tags and
   expected resource IDs before any create. Arm an independent, already
   authorized deadline cleanup controller outside the VM and worker, using
   the approved human Azure identity. Verify that it has access through
   expiry and can act on the journal after the worker disconnects, and
   configure Azure VM auto-shutdown as an additional safeguard. Give both
   controllers the same immutable deadline and resource boundaries. Keep the
   script's cleanup path active from the first create request and give
   teardown its reserved time by stopping new workload early.
3. Observe the actual V620 GPU, partition size, guest identity, driver,
   Dawn backend, FP16 features and fit on the authorized native guest before
   inference. Use the exact candidate images, authenticated checkpoint/export,
   frozen expected results and reviewed test fixtures. Execute the same
   per-target provider-placement, numeric and ranking/selection comparisons,
   cold/warm latency and resource limits, owner-channel, fallback,
   concurrency and installed-package checks. Retain the hardware observations for the exact candidate.
4. On success, failure or interruption, stop guest writers, preserve small
   receipts off the VM where available, deallocate the owned VM and delete
   the dedicated run resource group. Reconcile all created and in-flight
   Azure operations first, including an ambiguous create. Use exact resource
   IDs and verify subscription, group and run ownership before deletion.
   Use `az vm deallocate --ids <owned-vm-id>` and confirm
   `PowerState/deallocated` or verified absence. Then use
   `az group delete --subscription <approved-id> --name <owned-group> --yes`
   and confirm the group and every run-owned VM, managed disk, NIC, IP and
   other billable resource are absent. Guest shutdown alone does not end
   compute billing. The independent controller enforces the same teardown
   on deadline, worker loss or interruption and owns unresolved cleanup
   until Azure confirms deletion. Distinguish outage or unknown state from
   absence. During an Azure outage or authorization loss, record cleanup
   pending, escalate to the human owner and continue reconciliation when
   access returns. Never report completion before verification.
   [Azure deallocation command](https://learn.microsoft.com/en-us/cli/azure/vm#az-vm-deallocate) ·
   [Azure VM and attached-resource deletion](https://learn.microsoft.com/en-us/azure/virtual-machines/delete)
5. Retain the authorized spend ceiling and runtime, sanitized commands,
   source/asset/image and provider/driver pins, exact guest and GPU fit,
   per-case counts and timings, model-free and native comparison results,
   peak resource observations, measured hardware disposition, Azure operation IDs
   and timestamps for deallocation and deletion, final resource census, and
   observed billing/settlement. Keep credentials and indexed content out
   of receipts. A failed or interrupted test retains its evidence and
   unverified disposition. Its cleanup must still settle.

## Legacy callers and replacements

| Retire from current product paths | Observed callers and surviving owner |
| --- | --- |
| Core `FocusQwenReranker06B`, `ContextQwenCompact`, `ContextQwenLarge`, the selected Focus/Context stage roster, FocusRank and Context Action/card tasks and learned decision/calibration receipts | `arbiter/stages.rs`, `device.rs`, `answer_loop` and `context_action` feed retrieval, Store, service dispatch and generated Admin/editor views. Use the new scoring contract for the two Workbench operations. Preserve versioned legacy decode and state handling wherever the compatibility inventory requires them. Core contract (`git show 609d3ae1e:crates/airk-core/src/arbiter/CONTRACT.md`) |
| Retrieval embedded two-row `release-catalog.json`, Focus proof/CPU source-transition and Context closed-choice/loop profile bindings, runtime CUDA/CPU variant admission and optional publication selected-slot routing | `runtime.rs`, `runtime/cpu_source_transition.rs`, `runtime/cuda`, `compiler/focus.rs`, `compiler/qwen.rs`, `context_action.rs`, `loop_*` and `publication.rs` serve native admission, the inference pool and the current producer. Move the reusable pair compiler, validated asset loader and bounded runtime primitives to the single new owner. Retain exact older release decoders and independently qualified predecessor routes as required. Retrieval owners (`git show 609d3ae1e:crates/airk-retrieval/src/arbiter`) |
| Service's two StageOwners and stage-specific load/restore/manage, Focus pair scoring, Context card/next-read scoring and old three-slot final-distribution tooling | `service_runtime.rs` dispatches into `arbiter.rs`, `focus_scoring.rs`, `card_scoring.rs`, `scoring.rs`, `lifecycle.rs`, `device_management.rs` and `final_distribution`; the inference pool owns worker lanes. Use the single resident scorer and current-revision owner. Keep authentic joined download, verification, cache/recovery, cleanup and release observation; rewire real shutdown callers before pruning. Service owner (`git show 609d3ae1e:crates/airk-service/src/service_runtime/arbiter.rs`) · Inference contract (`git show 609d3ae1e:crates/airk-inference/src/inference_engine/pool/arbiter/CONTRACT.md`) |
| Learned Answer and related-location callers | Kernel `arbiter/{focus,joint,answer}` calls native Focus/Context hooks; `agent_assist/related.rs` uses optional Focus beneath related code. Existing CLI, Admin, project/session and MCP callers need a compatibility disposition. Keep deterministic related-code and verified locations through the current native API. Move Workbench search/context to canonical bounded reads and evidence packing. Review native Answer operation/discovery and predecessor read/decode obligations with their owners before removing execution. Silent hooks perform zero scoring. Kernel owner (`git show 609d3ae1e:crates/airk-kernel/src/arbiter/CONTRACT.md`) · [Related code](../../../crates/airk-kernel/src/agent_assist/related.rs) |
| Stage settings and product offers | Store configuration/3–5 and assets/3–4, `airk` Arbiter management, Admin `arbiter.tsx`, VS Code model UI, generated contracts and Help know stage controls. Rewire the native admission table in `service_management.rs` and the response and mutation path in `admin_plane/mutations.rs` so protected scoring management only enters through authenticated I1. Preserve old state bytes and verified cleanup/discovery until the compatibility disposition is exercised. Remove the legacy capture and stage-only inputs from successor `Dockerfile` and `scripts/container-inputs.json` in lockstep, retaining inputs still required by supported predecessor fixtures or current consumers. Update signed metadata and downloads consumers while preserving the VSIX's single Help manifest. Store contract (`git show 609d3ae1e:crates/airk-store/src/service/arbiter/CONTRACT.md`) · [Workbench scoring command](../../../crates/airkctl/src/cli/workbench.rs) · [Admin successor](../../../packages/admin/src/pages.tsx) · [VS Code caller](../../../packages/vscode/src/model.ts) · [Native service admission](../../../crates/airk-service/src/service_management.rs) · [Admin mutation path](../../../crates/airk-https/src/admin_plane/mutations.rs) · [Container build](../../../Dockerfile) · [Container input roster](../../../scripts/container-inputs.json) |

Delete a retired implementation only once compiled consumers and the reviewed
compatibility rows establish the surviving behavior. Keep historical
qualification, study tooling and receipts under their original identities.
The next action is coordinator review of this decision and the owner proposals,
including the proposed target policy, runtime limits, offline trust policy and
Windows image-identity witness, unverified Radeon disposition, and new native
wire/digest inputs.

</details>

## Superseded GPU routes (history)

Decision 86 removed everything in this section from 1.9. It is kept as the record of decisions 74, 76, 83 and 84 and of the measurements behind them. The source is in Git at `88b73ac99`.

### GPU fallback reason

Coordinator contract decision of 6 December 2026, under decisions 76 and 83. The scoring status carries an optional `fallback_reason` beside `active_route`. It is absent while a GPU route is active. Otherwise it gives the typed reason that the built-in INT8 CPU route carries scoring. Rust owns the `WorkbenchScoringFallbackReason` enum in `airk-core`. The I3 schema and TypeScript types are generated from it. The status payload is not part of I2. The values are:

| Value | Meaning |
| --- | --- |
| `no_gpu_route` | This build or architecture has no GPU route, so installing something cannot enable one. It keeps CPU-only builds and Intel Macs from being told to install prerequisites. |
| `disabled_by_setting` | The owner turned the GPU scoring route off in settings. |
| `os_unsupported` | The operating system is older than the route requires, for example Core ML below macOS 15. |
| `prerequisite_missing` | A user-installed prerequisite, such as CUDA or cuDNN, is absent. |
| `prerequisite_mismatch` | A prerequisite is present but is not the pinned version or bytes. |
| `provider_load_failed` | The execution provider could not be loaded or registered. |
| `model_verification_failed` | The FP16 graph failed its pinned length and SHA-256 check. |
| `device_unavailable` | No admissible GPU device was found. |
| `insufficient_memory` | The host or device lacks the memory the GPU route needs. It is separate from a device that is absent, because the user's remedy is different. |
| `session_failed` | The GPU session failed to open, or its inference failed. |
| `gpu_warming` | The GPU route is loading in the background. CPU carries scoring until the GPU session is resident. |

Apple silicon Core ML reports backend `metal` with vendor `apple`. See [the Core ML route](#core-ml-route-on-apple-silicon) for the placement exemption and its conditions. The field is additive, and older readers ignore it. The semantic cases are in `crates/airk-core/tests/workbench_scoring_status.rs`.

### Core ML route on Apple silicon

**Decision 83 amendment, approved by the user on 6 December 2026, with correctness and speed conditions.** On Apple silicon with macOS 15 or later, the FP16 slot runs through ONNX Runtime's Core ML provider. The user chose the following route after the Neo measurements below:

- **Graph.** The macOS catalog, `scripts/workbench-scoring/gte-catalog-macos.json`, pins the Core ML placement rewrite of the publisher FP16 graph in the `model_fp16.onnx` slot. It is 299,850,484 bytes, SHA-256 `3a6ba3ca8f917579e483f9db2699622bfbbd49003b83ea1f974abafb39c20f3f`. The rewrite (`scripts/workbench-scoring/gte-mac/coreml_graph.py`) replaces the 44 rotary `Neg` nodes with `Mul` by an FP16 `-1`, removes the redundant mask `Expand`, and replaces the boolean sliding-window chain with a slice of a constant table. Its logits are bitwise identical on ORT CPU. The packager derives it from the pinned publisher graph and refuses on any mismatch. The service verifies it at load like every other scoring file (decision 71). The other five catalog rows are unchanged.
- **Session.** MLProgram with compute units CPUAndGPU. Static shapes only: one batch-1 session per width bucket, 32, 64, 128, 256 and 512 tokens. A request never compiles a bucket. Admission opens the buckets its four gate pairs need. When a request needs a bucket that is not open, that request scores on the resident INT8 CPU session, status reports `gpu_warming`, and the bucket opens in the background under the same memory admission, compile lock and cancellation as the warm-up. Later requests use it. Each pair is right-padded to the smallest bucket that holds it, with a zero attention mask. Dynamic shapes and compute units ALL are never used.
- **Correctness condition.** At admission, the route scores the first four frozen panel pairs. Each logit must be within 0.05 of the FP32 reference (`gte-panel-fp32.json`), or the route is refused with `model_verification_failed`, or with `session_failed` if it cannot score. Any later Core ML failure keeps scoring on INT8 CPU until the next settings change.
- **Speed condition.** On the Neo, the route must be faster than INT8 CPU on the pinned timing plan: the 30-pair panel at natural widths, one warm-up pass, then five timed passes, comparing the medians. It is: 426.8 ms against 837.1 ms.
- **Compiled-model cache and trust boundary.** Core ML keeps compiled bundles under `~/Library/Caches/io.iokaio.airk.service/com.apple.e5rt.e5bundlecache`, which is mutable user state outside the signed payload. Every Core ML compile and purge in the service holds one process-wide lock. Before a resident's first compile, the service purges the cache and confirms it is absent or empty, or refuses with `session_failed`. Removal refuses when the caches folder, the bundle directory or the cache is a link, or is not a directory owned by the user, at removal time, and it never traverses links inside the cache. The service purges again after the sessions close. A failed cleanup retires the route with `session_failed` until the owner changes a scoring setting. A process running as the same user can change this cache, the model files and AIRK's own state at any time. Such a process is outside AIRK's local trust model (decision 24 and the local trust simplification), so the purge is a consistency step, not an fd-bound filesystem transaction (coordinator ruling on the Copilot recheck, 7 December 2026).
- **Placement.** With the rewrite and static shapes, ORT places all 1,378 nodes in one Core ML partition, with none on its CPU provider. Core ML's own compute plan still chooses devices internally, so status keeps the "shape helpers on CPU" disclosure, and the nine-helper placement proof below does not apply to Core ML in 1.9.

Mac Neo measurements (A18 Pro, 8 GiB, macOS 26.5.1, static ORT 1.30.0 with Core ML, service `6d60d67d…f353`):

| Variant | ORT placement | Panel pass, median | Max / mean error against FP32 | Groups in FP32 order | Result |
| --- | --- | ---: | --- | ---: | --- |
| INT8 CPU, 4 threads | CPU | 837.1 ms | 1.41 (INT8) | 10/10 | Baseline |
| Original graph, dynamic, CPUAndGPU | 89 partitions, 316 CPU nodes | 20,422 ms | 0.0153 / 0.0053 | 10/10 | 25 times slower than CPU |
| Original graph, dynamic, ALL | 89 partitions, 316 CPU nodes | 20,406 ms | 0.0153 / 0.0053 | 10/10 | Slower than CPU |
| Original graph, static, CPUAndGPU | 23 partitions, 138 CPU nodes | 728 ms | 3.26 / 0.219 | 8/10 | Fails the gate |
| Original graph, static, ALL | 23 partitions, 138 CPU nodes | 500 ms | 0.0252 / 0.0047 | 10/10 | Each bucket takes about 13 s to load |
| Rewritten graph, dynamic, either | — | — | — | — | Core ML aborts the process |
| Rewritten graph, static, ALL (Neural Engine) | 1 partition | 200 ms | 3.27 / 0.327 | 7/10 | Fails the gate |
| **Rewritten graph, static, CPUAndGPU (shipped)** | **1 partition, 0 CPU nodes** | **426.8 ms** | **0.0118 / 0.0022** | **10/10** | **Shipped** |

Each shipped bucket loaded in 1.7 to 2.6 s. Admission, including the bundle read and three buckets for the four gate pairs, took 8.0 s. With every panel pair padded to one bucket, a pass took 1,551 ms at 256 tokens and 3,432 ms at 512 tokens, both within the gate (0.0137 maximum error). That is about 52 and 114 ms per pair. The earlier probe measured INT8 CPU at about 315 ms per 512-token pair. Peak process memory with all five buckets and a CPU session was 2.43 GB. INT8 CPU with 2, 4 and 6 threads took 930, 833 and 770 ms per pass. The Neo reports `FEAT_SME2`, which the static ORT build does not use because KleidiAI is off.

### Linux CUDA prerequisites

Decision 76 on Linux x86_64. The installer and portable archive ship the AIRK-built `libonnxruntime_providers_shared.so` and `libonnxruntime_providers_cuda.so` (SM 86 code plus compute_86 PTX), the Rust-emitted `airk-cuda-runtime.json` descriptor (`airk.native.linux-cuda-runtime-manifest/2`), `airk-linux-cuda-build-provenance.json` and the original notices beside `airksvc`. The descriptor pins the 16 NVIDIA libraries from CUDA 12.8 Update 1 and cuDNN 9.10.2.21 by length, SHA-256, SONAME and imports. The loader admits them only from `/usr/local/cuda-12.8/targets/x86_64-linux/lib` and `/usr/lib/x86_64-linux-gnu`, which NVIDIA's apt packages populate with the same bytes as its redistributable tarballs. Host libraries (glibc, libstdc++, libgcc, `libcuda.so.1` and the WSL companions) are admitted by trusted root-owned location and SONAME, so that driver and OS updates keep the route. An absent NVIDIA library or host library reports `prerequisite_missing`. A different version, size, SONAME or import list reports `prerequisite_mismatch`. A GPU below compute capability 8.6, or a driver older than CUDA 12.8, reports `device_unavailable`. Any `LD_` variable in the service environment refuses the route. The [Linux runbook](linux-cuda-release-runbook.md) gives the build and install commands.
### Windows CUDA route (decision 76)

The Windows CUDA candidate links a CUDA-capable static ONNX Runtime 1.30.0 core into `airksvc` and ships two AIRK-built provider images beside it: `onnxruntime_providers_shared.dll` and `onnxruntime_providers_cuda.dll`. Both are signed with AIRK's C10 Artifact Signing identity. They are built for compute capability 8.6 as machine code plus compute_86 PTX (`CMAKE_CUDA_ARCHITECTURES=86-real;86-virtual`). Beside them are the Rust-emitted descriptor `airk-cuda-runtime.json` (`airk.native.cuda-runtime-manifest/2`), its public provenance `airk-cuda-build-provenance.json` and `airk-cuda-notice-*` license texts. The installer places these files in `service/` and the portable archive in `runtime/`. No NVIDIA library ships.

The descriptor pins the length, SHA-256 and PE imports of every image the provider loads, in dependency order with the CUDA provider last. These are the two AIRK providers, the CUDA 12.8 Update 1 (12.8.1) images `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll`, `cufft64_11.dll`, `curand64_10.dll`, `nvrtc64_120_0.dll` and `nvrtc-builtins64_128.dll`, and the cuDNN 9.10.2.21 (CUDA 12) images `cudnn64_9.dll` and its seven `cudnn_*64_9.dll` sub-libraries. The service build compiles in the descriptor digest (`AIRK_APPROVED_CUDA_MANIFEST_SHA256`) and the static build identity (`AIRK_STATIC_CUDA_BUILD_SHA256`).

At admission the protected loader opens each image from one validated location only and checks it before mapping:

- AIRK providers: beside the running service image, with a valid Authenticode signature.
- CUDA: `%ProgramFiles%\NVIDIA GPU Computing Toolkit\CUDA\v12.8\bin`, where NVIDIA's installer puts it.
- cuDNN: `%ProgramFiles%\NVIDIA\CUDNN\v9.<minor>\bin\12.<minor>`, where NVIDIA's cuDNN 9 Windows installer puts the CUDA 12 images, or `%ProgramFiles%\NVIDIA\CUDNN\v9.<minor>\bin`, the archive layout. Every candidate directory must pass the protected-directory check. Exactly one copy may match the pinned bytes.
- Driver: `nvcuda.dll` from System32, signed, with driver API 12.8 or newer.

The loader never uses the working directory, `PATH` or another ambient search, and it refuses the vendor search in an elevated process.

The GPU route is on by default and follows the owner's `workbench.scoring.gpu` setting. A GPU at compute capability 8.6 or newer is admitted: machine code runs on 8.6 and the driver compiles the PTX for newer GPUs. Older GPUs fall back. Any refusal sends scoring to the INT8 CPU route within the same deadline and sets `fallback_reason`:

| Condition | `fallback_reason` |
| --- | --- |
| Setting off | `disabled_by_setting` |
| A pinned CUDA or cuDNN image is absent from its location | `prerequisite_missing` |
| A pinned image exists with different bytes, such as another CUDA or cuDNN version | `prerequisite_mismatch` |
| Provider image absent or unsigned, or provider registration failed | `provider_load_failed` |
| No NVIDIA adapter, driver older than CUDA 12.8, or compute capability below 8.6 | `device_unavailable` |
| GPU memory admission failed | `insufficient_memory` |
| FP16 graph failed its pin | `model_verification_failed` |
| Placement proof, warmup or inference failed | `session_failed` |

`airksvc --verify-workbench-scoring-runtime --gpu [--timing]` runs the packaged FP16 graph on the admitted GPU and checks the independent FP16 reference logit, placement, memory and, with `--timing`, cold and warm batch timings. The build steps are in [scripts/workbench-scoring](../../../scripts/workbench-scoring/README.md).


### GPU warm-up off the request path

Coordinator contract decision of 6 December 2026, under decision 76. Admitting the GPU route hashes every byte of the pinned NVIDIA libraries (about 2.5 GB on Linux) before the session opens. That does not fit the 10 s cold request budget. The route is therefore admitted and warmed off the request path, in the background, when the service starts, when settings change and when resources are reset. Its own budget is `GTE_GPU_COLD_MS` (30 s). Requests keep `GTE_WARM_MS` (2 s) and `GTE_COLD_MS` (10 s). They never cold-open the GPU route, and they score on the built-in INT8 CPU route until the GPU session is resident. While the warm-up runs, status reports `fallback_reason` `gpu_warming`. A deadline hit retries the background admission once. A second deadline hit is recorded as `session_failed`, and any other refusal is recorded at once with its own reason. A recorded refusal keeps CPU until the next settings change or resource reset starts a fresh warm-up. When the GPU session is ready, it replaces the resident CPU session under the scoring lane. The two sessions share one capped gte CPU arena registration. On Linux, the NVIDIA libraries are mapped from their held original descriptors after hashing, not copied into sealed memory. Their roots are root-owned and not user-writable, and the held descriptor pins the inode. The AIRK provider images remain sealed copies. `airksvc --verify-workbench-scoring-runtime --gpu` uses the 30 s budget.
