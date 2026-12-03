# Workbench v2 local Qwen scoring contract proposal

**WB-4-SCORING, step 1.** The resident service owns optional
Qwen3-Reranker-4B scoring for reranking human search results and selecting
screen context. Decisions 23 and 30 assign CUDA to discrete NVIDIA adapters on Windows and to NVIDIA on Linux x64,
and WebGPU to the other supported GPU scenarios. Each route has its own native
profile. The service loads at most one instance. Both settings start off. Ordinary search and context remain available
from the same scoped native reads in every scoring state. At this baseline the
resident executable is `airk` and the lightweight client is `airkctl`. Decision
19 renames them `airksvc` and `airk` respectively. The ownership rule applies
throughout the cutover. The proposed identities and numerical limits below
require recorded contract review before implementation. [Decisions 12, 13, 18–21, 23 and 30](decisions.md) · [Phase 4 and 5 plan](implementation-plan.md) ·
[Phase 0 build baseline](phase0/build-baseline.md)

## Target scoring profiles

Use the Qwen-published `Qwen/Qwen3-Reranker-4B` checkpoint at
`22e683669bc0f0bd69640a1354a6d0aebcfeede5`. It is the checkpoint pinned by the
prior 8-bit/FP16 research, which supplies source identity and a reference
recipe. Workbench requires fresh task, target and installed-image evidence.
The model card declares Apache-2.0. Record reviewed redistribution rights and
exact SHA-256 and byte lengths for the applicable license and notices, including
the export and redistributed runtime. [Pinned publisher files](https://huggingface.co/Qwen/Qwen3-Reranker-4B/tree/22e683669bc0f0bd69640a1354a6d0aebcfeede5) ·
[Publisher metadata](https://huggingface.co/api/models/Qwen/Qwen3-Reranker-4B/tree/22e683669bc0f0bd69640a1354a6d0aebcfeede5) ·
[Maintained reference pin set](../../scripts/arbiter-answer-eval/qwen_replay_conformance.py) ·
[Working weight and compute choice](../arbiter/retrieval-strategy-combined.md)

| Publisher file | Bytes | Raw SHA-256 |
| --- | ---: | --- |
| `model-00001-of-00002.safetensors` | 4,058,781,760 | `cf2e87cbf71fa628961532232e04dd6c19702a0a057f5e2aff95ea1aca4fd488` |
| `model-00002-of-00002.safetensors` | 3,984,833,200 | `78946d22b7f6456ea7a5358dbdf3982de36c5bac1f166a5fd58e18e31db8048a` |
| `tokenizer.json` | 11,422,654 | `aeb13307a71acd8fe81861d94ad54ab689df773318809eed3cbe794b4492dae4` |

| Small checkpoint file | Bytes | Publisher Git blob ID |
| --- | ---: | --- |
| `config.json` | 727 | `b0d564fb244100a8bbcb6499da05485440bae0d2` |
| `generation_config.json` | 214 | `e4f1d3193e99a3e5d7047edf56e93a6e933fa31b` |
| `tokenizer_config.json` | 9,706 | `7345216a0785dc7086e8c245b2a9d3896ce2b756` |
| `special_tokens_map.json` | 613 | `ac23c0aaa2434523c494330aeb79c58395378103` |
| `vocab.json` | 2,776,833 | `4783fe10ac3adce15ac8f358ef5462739852c569` |
| `merges.txt` | 1,671,853 | `31349551d90c7606f325fe0f11bbb8bd5fa0d7c7` |
| `chat_template.jinja` | 741 | `63b97f268a9ddb9c6b34e6d7d8ef531d1fee9cf4` |
| `model.safetensors.index.json` | 32,819 | `c8dc285661c390e68d4864b34cbe7ec6f755b776` |

The checkpoint comprises those eight small files, the two shards and
`tokenizer.json`. The pinned model tree lists no `LICENSE` file. Include a
twelfth input named `LICENSE` from the maintained
Apache-2.0 text (11,357 bytes, SHA-256
`c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4`).
Retain the pinned Qwen model card's license declaration and the reviewed
attribution and redistribution evidence alongside the receipt. The license
text and rights evidence have distinct pins. [Apache-2.0 text](../../LICENSE) ·
[Pinned Qwen model card](https://huggingface.co/Qwen/Qwen3-Reranker-4B/blob/22e683669bc0f0bd69640a1354a6d0aebcfeede5/README.md)

Before reference work or export, authenticate every input from held local files
offline. A reviewed source roster binds the publisher/revision, exact names,
raw SHA-256 and byte lengths. Check the eight small files against the publisher
Git blob IDs as well, and check the shards and tokenizer against their publisher
LFS SHA-256 pins. Record all 12 observed raw digests and lengths, plus the
reviewed source-roster digest and license/notice pins, in the export receipt.
Fail on missing, unexpected or substituted inputs and keep network and alternate
checkpoint lookup disabled. The reviewed raw SHA-256 pins for the eight small
files must be established from authenticated bytes before admission.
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
offer. [Core origin and part validation](../../crates/airk-core/src/arbiter/downloads.rs) ·
[Native asset owner](../../crates/airk-service/src/service_runtime/arbiter/assets/CONTRACT.md)

**Shared scoring contract.** Every target serves the same
`airk.workbench.passage-relevance/1` task and `qwen_no_yes_logits/1` readout.
Each qualified combination of OS/architecture, execution provider, backend and
hardware fit has a distinct profile ID, graph/asset closure and proof. The same
publisher checkpoint underlies every export. Identical asset bytes may share
content-addressed storage after verification. Qualification stays with the exact
target profile.

| Route | Profile ID pattern | Runtime and execution provider |
| --- | --- | --- |
| Windows x64 and Linux x64 on NVIDIA | `workbench-qwen3-reranker-4b-cuda-w8-fp16-<target>-v1` | Statically pinned ONNX Runtime 1.30.0 with the native CUDA execution provider and Rust `ort` 2.0.0-rc.10. Pin the respective Windows or Linux CUDA toolchain, provider and driver/compute fit. |
| Every other supported GPU scenario, including Apple Silicon and Intel macOS, Windows or Linux Radeon, Intel and other GPU vendors | `workbench-qwen3-reranker-4b-webgpu-w4-fp16-<target>-<backend>-<adapter-class>-v1` | Propose the in-process, statically built ONNX Runtime 1.30.0 native WebGPU execution provider with Dawn, using Metal on macOS, Direct3D 12 on Windows and Vulkan on Linux. |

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
never initializes a model session. [AIRK ORT source lock](../../scripts/static-onnx-runtime-lock.json) ·
[ORT native WebGPU provider](https://onnxruntime.ai/docs/execution-providers/WebGPU-ExecutionProvider.html) ·
[Pinned upstream build flags](https://github.com/microsoft/onnxruntime/blob/f2c39fe2f838cf35ce7da92824f5a5e3ee6e88a7/tools/ci_build/build.py) ·
[Runtime builder](../../scripts/build-service-runtime.py)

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
[Prior quantization reference](../../scripts/arbiter-answer-eval/arbiter_pair_probe.py)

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
text or suggested operation. [Native compiler contract](../../crates/airk-retrieval/src/arbiter/compiler/CONTRACT.md) ·
[Publisher readout](https://huggingface.co/Qwen/Qwen3-Reranker-4B/blob/22e683669bc0f0bd69640a1354a6d0aebcfeede5/README.md)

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
[Reference alignment and pins](../../scripts/arbiter-answer-eval/qwen_replay_conformance.py)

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
| Catalog and qualification | Raw SHA-256 of embedded scoring catalog bytes binds the release tag and ordered, unique target/profile digest rows or explicit absence. Versioned native qualification binds the same catalog SHA and a separate evidence row for every offered profile, including target/fit, provider/backend/build, task, numeric reference, exact service/client images, source/build inputs and the evidence pins below. The detached qualification and its digest stay outside the embedded catalog so qualification can observe the same bytes that ship. |
| Scoring attempt | `airk.workbench.scoring-attempt/1` binds purpose, exact scope/publication and authorization snapshot, configuration revision, profile/policy, request budgets, ordinary order and the ordered native candidate IDs and original windows. A compiled-input identity also binds the exact tokenizer/compiler, transformed text, tensor axes/bytes, and readout. Both stay in native custody. |

### Target detection, selection and fit

Only the resident service probes targets and loads model sessions. It first
checks the operation's scoring setting, existing service-wide GPU opt-in,
the installed proof, and native build and OS/architecture. Status may report
verified capability and device observations without loading weights. Use the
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

The following are proposed starting admission floors and measured peak
ceilings for qualification. Freeze exact byte limits in each profile's
operating policy. Include initialization, provider staging, bounded workloads
and release. Preserve the existing service/OS headroom.

| Target memory class | Minimum observed free before reservation | Maximum incremental scorer peak |
| --- | --- | --- |
| Windows x64 NVIDIA CUDA | 16 GiB usable device memory and 8 GiB available host RAM | 12 GiB device and 6 GiB host |
| Linux x64 NVIDIA CUDA | 16 GiB usable device memory and 8 GiB available host RAM | 12 GiB device and 6 GiB host, measured independently on Linux |
| WebGPU discrete memory | 8 GiB usable device memory and 6 GiB available host RAM | 5 GiB device and 4 GiB host |
| WebGPU integrated/unified memory, including Apple Silicon | 6 GiB usable combined headroom | 4 GiB combined, with at least 2 GiB headroom left throughout |

The RTX A6000 eight-candidate CUDA run measured 12,595,552,256 bytes
of incremental peak host memory (11.73 GiB). The Windows CUDA qualification
profile sets `max_peak_host_bytes` to 6,442,450,944 bytes (6 GiB), from the
Windows CUDA row above. The observer takes the larger of the increase in
scorer private commit and the loss of available physical RAM. Decisions 36
and 42 record this overage as a noted gap for unverified scoring. CUDA
admission compares currently available physical RAM to the observed demand
plus a 2 GiB safety margin. Insufficient physical RAM returns the typed
`insufficient_host_memory` reason and leads to ordinary retrieval. The
6 GiB peak ceiling and 8 GiB floor remain qualification inputs. They do not
cap runtime use. A signed qualification remains subject to its frozen limits.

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

The CPU has no approved execution profile for these GPU-assigned graphs or
evidence for equivalent provider math and resource bounds. Where CUDA or
WebGPU is unavailable, unqualified, disabled or out of fit, plain search and
ordinary screen context are the fallback. Bundled MiniLM retains its existing
retrieval role. [Decision 23](decisions.md) ·
[Supported service matrix](phase0/build-baseline.md#targets-signing-and-phase-6-windows-location) ·
[Existing native resource policy](../../crates/airk-core/src/arbiter/resource_policy/CONTRACT.md)

## Native reads, settings and lifetime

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
Under decisions 20 and 21, changing either scoring toggle, acquiring a model,
provisioning, importing, removing, and all cache management including cancel
and recovery require the authenticated I1 owner channel from the CLI or VS Code.
The service refuses these mutations on the cookieless browser and Admin web
surface, including same-account calls and attempts to invoke the older model
management route. Scoring-related browser views may only read status and
availability and consume scoped ordinary or scored results under the current
owner settings. CLI and the VSIX's I2/Workbench host use the private service
route. The same scoped native path owns ordering and selection across
surfaces. Client fallback on unsupported capability is the ordinary operation.
[Decisions 20 and 21](decisions.md)

## Unverified scoring and release integrity

Decisions 35 and 36 separate model integrity from qualification. Windows
ships with CUDA scoring available on eligible discrete NVIDIA adapters
before the staging proof. macOS, Radeon WebGPU and Windows shared-memory
GPU routes can also run while unverified. Use the same Search and Screen
context settings and defaults for every route. Show the unverified label
in capability and status and across the browser, VS Code and CLI.

The service admits identical model pins and resource bounds in either
state. A reviewed release lock or an authenticated Windows qualification
proof binds the pinned part roster. Only the two approved origins may
supply those bytes. Reject any digest mismatch. Disabled settings keep the
ordinary retrieval contract. Missing model bytes, a memory fit refusal or
a runtime error yields ordinary retrieval with its typed reason.
Qualification evidence upgrades the label only after the exact route has
passed. Do not require a staging proof for the Windows manual-test
installer. macOS qualification and Radeon testing follow the full release.

Decision 40 records the D3D12 A6000 maximum-batch diagnostic as a resource
gap. It measured 10,428 ms cold p95, 6,135 ms warm p95, 6,087,561,216
dedicated GPU bytes and 6,548,602,880 host bytes. This evidence leaves the
WebGPU route unverified and does not block shipping it. The service still
checks model integrity and live memory fit and returns ordinary results on
an actual scoring failure.

## Service package and editor bootstrap

### Detached qualification and offline verification

The proof is detached from the service image so it can name the bytes that ship.
The native producer records `proofs/scoring-qualification.json` in canonical
Rust form under schema `airk.workbench.scoring-qualification/1`. It binds
release tag, source commit/tree, producer run/attempt, package target triple,
exact final service/client SHA-256 and lengths, build receipt and catalog.
For that package target it includes the complete ordered, unique offered
profile rows. Each row binds its profile digest, provider/backend/build,
hardware/driver fit, task, policies, complete asset closure and passing
evidence and review pins. The same proof format covers a package with both
CUDA and WebGPU rows. The rows retain separate qualification identities.
On Windows and macOS, measure and hash the final signed pair. Produce the
proof after pair signing and qualification and before wrapper assembly,
outer signing or notarization. The proof and the attestation stay outside
the image digest. The release inventory binds the completed wrapper bytes.

Decision 29 assigns the Windows GPU qualification job to the interactive
RTX A6000 workstation. Admit only the staging release workflow and the
approved qualification attempt through a workflow-restricted ephemeral
runner group. The Windows product build uses a separate ephemeral runner
registration and an exclusive build label. The same A6000 host can run the
two jobs in sequence under that staging-only group. Keep the
signed pair's exact-image binding, local GPU evidence and hosted Sigstore
signer gates in the same dispatch attempt.

Decision 35 restricts the Actions signing transfers to the two AIRK-built
executables, AIRK's notices and digest receipts. The A6000 retains the NVIDIA
and Microsoft SDK files and reassembles the exact signed pair with those
local inputs. The qualification proof binds the provider manifest through
the build receipt. The installer inventory includes every staged vendor
file. Apply the upstream toolchain and license requirements locally.

The approved release workflow attests the raw SHA-256 of the proof file as
the only subject, named `scoring-qualification.json`. Retain the full
`proofs/scoring-qualification.sigstore.json` bundle, with media type
`application/vnd.dev.sigstore.bundle.v0.3+json`, one DSSE signature, payload
type `application/vnd.in-toto+json` and an in-toto Statement v1 with exact
predicate type
`https://github.com/iokaio/airk/attestations/scoring-qualification/v1`.
The predicate also binds the release tag, package target, source commit/tree and
release workflow invocation. Packaging binds the verified qualification
producer to the authorized source/run lineage. A local test fixture cannot
supply the production signer. [Sigstore bundle format](https://docs.sigstore.dev/about/bundle/) ·
[GitHub attestation action](https://github.com/actions/attest/tree/59d89421af93a897026c735860bf21b6eb4f7b26)

Embed the same public-good Sigstore root in the resident and native setup
roles of the service image. The initial pin is the existing TUF-verified
bootstrap root's canonical UTF-8 JSON, 5,747 bytes, SHA-256
`844a1c6de3986c9f02070266b25e0d1a2fa99ceccc89f6b9ad90aae47b62a16e`.
Use its Fulcio, CT, Rekor and timestamp authority material. Verify the
chain, DSSE signature, SCT, Rekor inclusion proof and signed checkpoint, and
authenticated signing timestamp against the embedded keys and signing-time
validity. Require at least one valid proof of each kind. Verification reads
only the held local proof and bundle and compiled policy. It performs zero
network, OS trust-store discovery or helper-process calls.

Pin GitHub's OIDC issuer `https://token.actions.githubusercontent.com` and
Fulcio workflow SAN `https://github.com/iokaio/airk/.github/workflows/github-release.yml@refs/heads/staging`.
Check certificate repository ID `1418150478`, repository owner ID `152147161`,
`github-hosted` runner, `workflow_dispatch` event, source commit and invocation
URI against the signed predicate and approved producer binding. The user
approved the staging signing ref on 2 December 2026. Require active
repository rules on staging that limit ref creation and updates to repository
administrators, prevent force pushes and deletion, and require linear
history. Use a direct admin push and verify every new commit's human DCO
sign-off locally before pushing. Reject agent trailers. Reserve this ref's
manual release workflow for the Windows qualification pipeline. Keep the
workflow path and
require a recorded policy update before another ref can sign Workbench
scoring qualification. Missing root material, an
unknown or mismatched signer, proof from another publisher/run, or any
fallback to bundle-supplied trust refuses. [Pinned public-good root](../../packages/vscode/src/airkctl/bootstrap/provenanceTrust.ts) ·
[Existing bootstrap provenance policy](../../packages/vscode/src/airkctl/bootstrap/CONTRACT.md#publisher-provenance)

Each route carries the same two entries at the relative paths above in
the verifier-owned runtime payload. The native setup role verifies both files
from held, no-follow payload handles and checks the installed pair bytes and
target through the existing setup inventory. Bound the proof and bundle at
2 MiB each and accept exactly one of each fixed inventory entry. It preserves both entries
through placement and rechecks the placed handles before reporting completion.
Standalone wrapper signature verification and official archive provenance
remain independent entry checks.

| Route | Offline proof placement and admission |
| --- | --- |
| Windows EXE | Include both entries in the signed Inno payload inventory. After wrapper signature admission, native setup verifies the proof and the staged Authenticode-signed service/client pair before committing placement. |
| Windows ZIP | Place both entries in the portable ZIP's `runtime/` C7 payload and seal them in the portable inventory. Portable native setup verifies the proof and the held signed pair under the extracted runtime root. |
| macOS DMG, both architectures | Include both entries in the DMG's native runtime payload inventory at `payload/proofs/`, beside `AIRK.app`. Keep the sealed app bytes untouched. Native setup verifies the proof against the exact Developer ID–signed pair after existing DMG signature/notarization admission. |
| macOS ZIP, both architectures | Place both entries in the portable ZIP's `runtime/proofs/`, beside `runtime/AIRK.app`. Portable native setup verifies the proof and exact signed pair and enforces the existing macOS package trust policy. |
| Linux tarball | Include both entries in the standalone tarball's native runtime payload inventory. Native setup checks the Linux target and installed pair against the Sigstore proof offline, including where the native pair itself carries no OS signature. |
| Linux ZIP | Place both entries in the portable ZIP's `runtime/` C7 payload. Portable native setup verifies them against the promoted Linux pair. The locally supplied ZIP or its checksum list cannot authorize scoring on its own. |

The resident service independently re-verifies the installed proof and
bundle before it publishes an offer. It resolves the owned runtime root,
opens the expected service image without following links, binds the held
file to the running image and streams the exact on-disk executable bytes
and length from that file object. On Windows, qualify the
`NtQueryInformationProcess(ProcessImageFileMapping)` handle comparison
against the current process on every supported Windows build and filesystem.
Open the file with read and execute access and deny write/delete sharing
while comparing and hashing. This native information class requires
target evidence and must fail closed if unavailable. On macOS, compare
device/inode from `proc_pidinfo(PROC_PIDREGIONPATHINFO)` at the main
Mach-O mapping with the held file's identity and recheck after hashing.
On Linux, open the kernel's `/proc/self/exe` and require its device/inode to
equal the descriptor-relative installed file before hashing it. A path
string, a previous startup digest or a setup receipt is insufficient.
Recheck held/rooted file, proof and inventory identity before publishing
availability, and invalidate the offer on mismatch or replacement. Compare
the measured image digest/length and embedded release, catalog and complete
package-target profile roster to the authenticated proof. Select a live offer
only from those verified rows. Failure yields a typed
unavailable scoring state and ordinary reads. [Windows native API status](https://learn.microsoft.com/en-us/windows/win32/api/winternl/nf-winternl-ntqueryinformationprocess) ·
[macOS mapped vnode data](https://github.com/apple/darwin-xnu/blob/main/bsd/sys/proc_info.h) ·
[Linux executable descriptor](https://man7.org/linux/man-pages/man5/proc_pid_exe.5.html) ·
[Installer wrapper contract](../../installers/CONTRACT.md)

A private test entry exercises the same execution path before qualification
and grants no public offer, download or publication authority. A candidate
route can claim an offer only after the exact offline checks above pass.

### Final packaging and the VSIX

The native release producer obtains a versioned build-only projection of the
embedded capability from the exact service image. The projection identifies
the release tag, catalog and either explicit scoring absence or the exact
offered profile rows for the package target, with provider/backend, hardware
fit, task and complete asset roster. The final package gate compares this
native projection and all detached evidence rows against the actual images,
build receipt and every offer-bearing inventory. Require one complete proof
row per offered profile, with equal profile digest, runtime and target/fit.
Reject extra, duplicate, missing or cross-target rows. An otherwise complete
CUDA proof cannot authorize WebGPU and a valid WebGPU row cannot rescue a
missing CUDA row in the same advertised package. Shared model parts are
included once only when names, bytes and SHA-256 pins agree across all rows.
The package and release record must report the actual qualification
disposition for each offered route. Under decision 36, an unverified row
can advertise the same download inventory as a qualified row when the
embedded release lock authenticates its complete model roster and fit.
Only native evidence authorizes a qualified label.

Apply the gate before distributable output in the direct native packager,
standalone installers, portable/container lanes with an offer, and signed
release assembly and readback. Independently compare what the service projects
with what package manifests and release metadata advertise. Refuse a claimed
qualification for absent, wrong-schema, stale, incomplete or failing proof,
mismatched tag, image, source/build, catalog, profile, policy or evidence.
Refuse any offer with an unsupported target or unapproved provenance,
profile, task, policy or file/part pin. The same refusal applies when
outer metadata has been resealed. A genuine qualification for an older
release or different image cannot be reused, even with identical weights and
scoring policy. Require the current tag, exact service/client bytes, source,
approved producer lineage and native profile. An edited legacy selected-slot
count or renamed Focus/Context profile cannot satisfy the new gate. Validate
schema, model/task/readout identity and evidence closure before interpreting
a qualification. Base-only output requires an explicit absence in the
native projection and a packaging policy that permits it, with no model
download parts or offer in its inventory. Deliver scoring weights only as
separate authenticated optional assets.
Keep model bytes out of the native installer and VSIX. [Native packager](../../scripts/package-native.py) ·
[Release assembler](../../scripts/github-release.py) ·
[Published readback](../../scripts/verify-published-release.py)

The universal VSIX verifies the supported versioned bootstrap and operation
ranges, the complete installer/bootstrap artifact inventory, exact installer
digest, platform signature/notarization and GitHub/Sigstore publisher
authority. The build verifies its deterministic bootstrap source and shipped UI
bundle identity. The successor release record binds the native proof and
installer inventory. The VSIX consumes the bootstrap projection and delegates
model offer, status, acquisition and runtime validation to the installed
service. Decision 13 puts the IDE UI in the VSIX and the browser UI in the
service. Retain the existing strict decoder and sealed roster for any supported
predecessor release pairing. Current publication `/3` remains subject to the
legacy capture and full selected-profile check. Record the complete successor
schema, downgrade rules and producer/consumer fixtures before removing that
dependency from successor extension, container, downloads and release paths.
The VSIX retains `extension/out/help-manifest.json` as its single published
Help payload. It and the service Help index use the same validated release
corpus. Downloads and the hosted Help verifier keep extracting the exact
entry from the authenticated VSIX. Qualify packaged extraction, topic and
provenance parity, and offline Help. [Approved Help
plan](help-plan.md#release-packaging-and-static-help) · [Bootstrap trust contract](../../packages/vscode/src/airkctl/bootstrap/CONTRACT.md) ·
[Publication producer](../../crates/airk-retrieval/src/arbiter/publication.rs)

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
   If an export exceeds a degradation ceiling or falls below an agreement
   floor against either reference, offer it as `qualified-with-noted-gap`
   once it meets the ordinary-retrieval floor, native W4 parity and other
   qualification requirements. The recorded reference gap permits the
   WebGPU offer and release. Surface the affected metrics, measured values,
   limits and reference identities in capability, status, release notes
   and Help. Bind the disposition and measured gap to the offered profile
   in the signed release record. Address native per-platform improvements
   in a later release. Qualify any revised quantizer or recipe from a fresh
   frozen step 2.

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
4. Exercise the real direct native packaging and signed assembly gates with
   independent refusal cases. Reuse a genuine older-release proof against the
   current candidate, then a genuine same-tag proof for a different image.
   Reseal the outer metadata in both cases. Edit the legacy profile count and
   test a one-row legacy capture, including a renamed legacy profile. All
   must fail before distributable output. On a mixed-provider target, test a
   fully qualified roster and refuse a missing, duplicate or extra row, a
   CUDA proof substituted for WebGPU, D3D12 substituted for Vulkan, wrong
   adapter/driver fit, and any conflicting shared-part pins. Exercise a
   complete `qualified-with-noted-gap` offer and check measured-gap agreement
   across capability, status, the release record, release notes and Help.
   Refuse an offer with a missing comparison or a mismatched gap claim.
   Verify that an unverified Radeon entry has the same offer and scoring behavior as a qualified entry with the same approved assets and fit, and that its label still reports unverified. Check each
   offering installation route offline with the valid bundle and refuse altered images, same-path
   replacements, missing or invalid bundle material, wrong signed subject,
   foreign signer and unsupported running-image identity. For every supported
   base-only route, confirm that it stages no scoring offer. Drive one
   real qualified installed service/profile through explicit authenticated
   acquisition and both scoring uses. Check clean absence, corrupt/partial
   state, disabled switches independently, stale offer/configuration and
   unsupported fit. Confirm base order, original source bytes and locators,
   manual edits, expected network/load counts, and teardown. Exercise the real
   packaged VSIX's supported/unsupported bootstrap metadata and unauthorized
   native payload refusals and the supported predecessor routes. Exercise
   both setting changes and each model/cache mutation through authenticated
   I1, then submit each directly to Workbench and Admin web routes as the
   same OS account. Assert a native refusal before settings, cache,
   provisioning or network effects, including through retained aliases.
   Compare full responses through CLI text/JSON, VS Code and browser native paths, with the
   canonical read surfaces exercising ordinary behavior where scoring does
   not apply. [Phase 5 and 6 plan](implementation-plan.md) ·
   [Read interface parity](../read-interface-parity.md)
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
   [Earlier Mac Neo hardware observation](../arbiter/knownissues.md)

### Deferred Radeon qualification on Azure

Radeon support uses only the native WebGPU profile, with an explicit
`unverified` disposition until native evidence qualifies an exact row. On
matching hardware, capability and status show **Radeon WebGPU — unverified**.
The release record repeats that disposition for the relevant package targets.
An unverified row uses the same scoring offer, defaults, settings and artifact
checks as a qualified row. Status separately reports whether ordinary
retrieval is in use because scoring is off or an actual failure occurred.
The service identifies the backend without loading weights. Qualified entries
carry proof.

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
   concurrency and installed-package checks. No run promotes public offers
   through the private candidate entry. Only the independently verified
   release proof promotes a row.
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
   peak resource observations, release proof disposition, Azure operation IDs
   and timestamps for deallocation and deletion, final resource census, and
   observed billing/settlement. Keep credentials and indexed content out
   of receipts. A failed or interrupted test retains its evidence and
   unverified disposition. Its cleanup must still settle.

## Legacy callers and replacements

| Retire from current product paths | Observed callers and surviving owner |
| --- | --- |
| Core `FocusQwenReranker06B`, `ContextQwenCompact`, `ContextQwenLarge`, the selected Focus/Context stage roster, FocusRank and Context Action/card tasks and learned decision/calibration receipts | `arbiter/stages.rs`, `device.rs`, `answer_loop` and `context_action` feed retrieval, Store, service dispatch and generated Admin/editor views. Use the new scoring contract for the two Workbench operations. Preserve versioned legacy decode and state handling wherever the compatibility inventory requires them. [Core contract](../../crates/airk-core/src/arbiter/CONTRACT.md) |
| Retrieval embedded two-row `release-catalog.json`, Focus proof/CPU source-transition and Context closed-choice/loop profile bindings, runtime CUDA/CPU variant admission and optional publication selected-slot routing | `runtime.rs`, `runtime/cpu_source_transition.rs`, `runtime/cuda`, `compiler/focus.rs`, `compiler/qwen.rs`, `context_action.rs`, `loop_*` and `publication.rs` serve native admission, the inference pool and the current producer. Move the reusable pair compiler, validated asset loader and bounded runtime primitives to the single new owner. Retain exact older release decoders and independently qualified predecessor routes as required. [Retrieval owners](../../crates/airk-retrieval/src/arbiter) |
| Service's two StageOwners and stage-specific load/restore/manage, Focus pair scoring, Context card/next-read scoring and old three-slot final-distribution tooling | `service_runtime.rs` dispatches into `arbiter.rs`, `focus_scoring.rs`, `card_scoring.rs`, `scoring.rs`, `lifecycle.rs`, `device_management.rs` and `final_distribution`; the inference pool owns worker lanes. Use the single resident scorer and current-revision owner. Keep authentic joined download, verification, cache/recovery, cleanup and release observation; rewire real shutdown callers before pruning. [Service owner](../../crates/airk-service/src/service_runtime/arbiter.rs) · [Inference contract](../../crates/airk-inference/src/inference_engine/pool/arbiter/CONTRACT.md) |
| Learned Answer and related-location callers | Kernel `arbiter/{focus,joint,answer}` calls native Focus/Context hooks; `agent_assist/related.rs` uses optional Focus beneath related code. Existing CLI, Admin, project/session and MCP callers need a compatibility disposition. Keep deterministic related-code and verified locations through the current native API. Move Workbench search/context to canonical bounded reads and evidence packing. Review native Answer operation/discovery and predecessor read/decode obligations with their owners before removing execution. Silent hooks perform zero scoring. [Kernel owner](../../crates/airk-kernel/src/arbiter/CONTRACT.md) · [Related code](../../crates/airk-kernel/src/agent_assist/related.rs) |
| Stage settings and product offers | Store configuration/3–5 and assets/3–4, `airkctl` Arbiter management, Admin `arbiter.tsx`, VS Code model UI, generated contracts and Help know stage controls. Rewire the native admission table in `service_management.rs` and the response and mutation path in `admin_plane/mutations.rs` so protected scoring management only enters through authenticated I1. Preserve old state bytes and verified cleanup/discovery until the compatibility disposition is exercised. Remove the legacy capture and stage-only inputs from successor `Dockerfile` and `scripts/container-inputs.json` in lockstep, retaining inputs still required by supported predecessor fixtures or current consumers. Update signed metadata and downloads consumers while preserving the VSIX's single Help manifest. [Store contract](../../crates/airk-store/src/service/arbiter/CONTRACT.md) · [CLI caller](../../crates/airkctl/src/cli/arbiter.rs) · [Admin successor](../../packages/admin/src/pages.tsx) · [VS Code caller](../../packages/vscode/src/model.ts) · [Native service admission](../../crates/airk-service/src/service_management.rs) · [Admin mutation path](../../crates/airk-https/src/admin_plane/mutations.rs) · [Container build](../../Dockerfile) · [Container input roster](../../scripts/container-inputs.json) |

Delete a retired implementation only once compiled consumers and the reviewed
compatibility rows establish the surviving behavior. Keep historical
qualification, study tooling and receipts under their original identities.
The next action is coordinator review of this decision and the owner proposals,
including the proposed target policy, runtime limits, offline trust policy and
Windows image-identity witness, unverified Radeon disposition, and new native
wire/digest inputs.
