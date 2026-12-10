# Remove ONNX Runtime and run both AIRK models in Candle

**10 December 2026 · Implementation plan for `239da52e9def5407b79b49013605315c5365441a`.** Ship one CPU inference engine, two build-pinned FP16 safetensors checkpoints and FP32 compute. MiniLM supplies indexing and query vectors. The gte cross-encoder orders already-retrieved passages. A user with an index containing old-engine vectors must explicitly reindex it in Management.

The eight-candidate limit and timing workload below record the migration baseline. The [scoring contract](scoring-contract.md) defines the current request budget.

The Windows reference capture is complete. All 218 MiniLM inputs produced 384 finite components. All 30 freshly captured gte logits equal the independent Windows INT8 witness, and all ten three-passage rankings agree with both the FP32 and Darwin arm64 witnesses. The largest difference between legacy INT8 and FP32 is **1.196006082 raw logit units**. A scalar tolerance of 0.0001 against the INT8 graph would reject the publisher's own FP32 result. [Frozen inputs, expected values and provenance](../../../fixtures/inference-reference/provenance.json) · [Capture and replay](../../../scripts/inference-reference/README.md)

## Dependency and checkpoint choices

Pin `candle-core`, `candle-nn` and `candle-transformers` to **exactly 0.11.1**, with `default-features = false` and no optional features. All three were published on 31 October 2026, before the 26 November eligibility cutoff. They are the newest eligible non-yanked stable releases in the registry on the plan date. Use `Device::Cpu` explicitly. The native build of candle-core already requests tokenizers 0.23.1-compatible with `fancy-regex` and defaults disabled. Resolve to AIRK's existing exact `tokenizers = 0.23.2` with that feature. Audit the resolved feature union for every shipping target, including absence of `onig`, `onig_sys`, `esaxx_fast`, `esaxx-rs/cpp`, CUDA, cuDNN, Metal, MKL, Accelerate and flash attention. The lightweight CLI and VSIX must remain outside the inference dependency tree. [Core registry record](https://crates.io/api/v1/crates/candle-core/0.11.1) · [NN registry record](https://crates.io/api/v1/crates/candle-nn/0.11.1) · [Transformers registry record](https://crates.io/api/v1/crates/candle-transformers/0.11.1)

| Registry package | SHA-256 of published crate |
| --- | --- |
| candle-core | `d11c8be87cfbaef9ebb62fb3f850d1fc8e00cc1d11d393fdbe55a4d5c2cdb325` |
| candle-nn | `437fabe77547c2447c7bdf3cc946e19db29a2832440176b419f77c80b0a9a05e` |
| candle-transformers | `2b1e1abeac23d7df4f94e8a3852b3dbb661d332e37c3bef479507bac867187b2` |

Each crate declares MIT OR Apache-2.0. Use the Apache-2.0 option, retain the applicable texts and attributions, and verify ancillary licenses in the actual closure. AIRK already permits both licenses. Every *new package identity*, including numerical kernels, threading, safetensors and proc macros, still needs exact-version source review, checksum, cargo-vet audit/import or reviewed scoped exception with expiry. Regenerate the lock, source-policy and notices from the actual graph. Retire the two obsolete registry rows and their now-unneeded imported audits through the normal tooling. Run the locked source guard, cargo-vet, advisory, license and deny checks on the existing all-feature/target scope. An SPDX expression alone does not confer a source review. [AIRK policy](../../../supply-chain/README.md) · [Source baseline](../../../supply-chain/source-policy.json) · [cargo-vet](../../../supply-chain/config.toml) · [License allowlist](../../../deny.toml)

| Model and immutable revision | Publisher file | Exact input bytes and SHA-256 | Tensor header |
| --- | --- | --- | --- |
| `sentence-transformers/all-MiniLM-L6-v2`, `10dbd2f06a8baf40ad285b037edda610c1b9a57c` | `model.safetensors` | 90,868,376 · `53aa51172d142c89d9012cce15ae4d6cc0ca6895895114379cacb4fab128d9db` | 22,713,216 FP32 parameters and 512 I64 position IDs |
| `Alibaba-NLP/gte-reranker-modernbert-base`, `f7481e6055501a30fb19d090657df9ec1f79ab2c` | `model.safetensors` | 598,436,708 · `13c533d902d6a48fa97375c6856c3e60854f9228ea760e3fc18ebde057e0cf31` | 149,605,633 FP32 parameters |

Both repositories declare Apache-2.0. The Hub file inventories and binary headers at those revisions show **no FP16 safetensors file**. The active MiniLM is the original publisher encoder, distinct from the superseded trained-v2 catalog. The gte identity agrees in the Python catalog and the Rust `GTE_MODEL` and `GTE_REVISION` constants. The owner already provided the conversion path and previously accepted gte provenance in decision 74. [MiniLM revision](https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2/tree/10dbd2f06a8baf40ad285b037edda610c1b9a57c) · [gte revision](https://huggingface.co/Alibaba-NLP/gte-reranker-modernbert-base/tree/f7481e6055501a30fb19d090657df9ec1f79ab2c) · [Scoring decisions 71 and 74](decisions.md)

A owns a maintained converter under `scripts/`. Accept only the two pinned inputs, tokenizer/config bytes and reviewed license material. Parse the safe tensor index, validate names, shapes, types, bounds, nonoverlap and finite values. Convert floating weights using IEEE binary16 round-to-nearest, ties-to-even. Preserve integer buffers, including the MiniLM position IDs. Preserve tensor names and dimensions. Emit deterministic, little-endian `model.fp16.safetensors` for each model, with a fixed tensor/key order, documented header padding and no timestamp in the file. Pin the converter, interpreter and library versions. Record upstream revision and byte hashes, complete tensor/dtype manifest, rounding policy, resulting sizes and SHA-256. Compare two independent clean conversions byte for byte before freezing the output pins. No made-up output hash belongs in a catalog. Provision the resulting files from the verified build cache. Do not check in weights or fetch them during inference.

## Native execution and distribution

**Embedding.** Open a single immutable FP32 `bert::BertModel` per admitted model from the unprefixed publisher tensor keys and pinned config. Six layers, hidden width 384, 12 heads, intermediate width 1,536. Use the unpooled last hidden state. Preserve the present byte/token contract from `airk-retrieval/src/onnx.rs`: a UTF-8 boundary at 16,384 bytes, blank prefix returns no vector, raw WordPiece once, right truncate to make room for special tokens, apply the reviewed template once, cap at 256 tokens. Pad to the smallest applicable 32/64/128/256 bucket, preserve type IDs, mask padding, include real special tokens. Accumulate real-token hidden values in f64, L2 normalize in f64 and cast each component to f32, as the Rust path does today. Normalizing the masked sum is equivalent to normalizing its mean. Keep one text per forward, stable input order, offsets, token/truncation counters and native-owner admission. An index vector and its query must take the same code path. [Candle BERT at the release commit](https://github.com/huggingface/candle/blob/59f8e903ca80a32ea7f8514b39748fc979e69e82/candle-transformers/src/models/bert.rs)

**Scoring.** Retain the gte compiler in retrieval. Use `[CLS] query [SEP] passage [SEP]`, natural width without padding, query byte limit 16,384 and first 256 query tokens, passage prefix up to 8,192 UTF-8-safe bytes, at most 512 pair tokens and eight candidates per request. Keep truncation disclosures, ordinary ranks and contiguous completed prefix under a deadline. Load `modernbert::ModernBert` with the publisher's 22 layers, width 768, 12 heads, global attention every third layer, local window 128 and the config's two RoPE bases. Masked **mean** pool the final sequence. Apply `head.dense.weight` without bias, exact GELU, then layer normalization using `head.norm.weight` and epsilon 1e-5. Finish with `classifier.weight` [1,768] **and** `classifier.bias` [1], both confirmed in the checkpoint header. Read the single finite FP32 logit. Candle 0.11.1's classification wrapper applies softmax on the last dimension, which yields 1 for every one-label result. Compose its public backbone with those head operations directly. Validate the complete tensor roster, including the intentionally absent first-layer attention norm. The service's existing presentation owner sorts raw logits descending, breaks ties by ascending ordinary rank and applies its stable sigmoid once for the public score. [Release implementation](https://github.com/huggingface/candle/blob/59f8e903ca80a32ea7f8514b39748fc979e69e82/candle-transformers/src/models/modernbert.rs) · [Pinned gte config](https://huggingface.co/Alibaba-NLP/gte-reranker-modernbert-base/blob/f7481e6055501a30fb19d090657df9ec1f79ab2c/config.json)

**Loading and admission.** Authenticate all bytes against the immutable table inside the signed service before the first parse or allocation based on the header. Store F16 on disk. On first admitted open, widen learned weights to F32 **once per model**, validate dtype and shape, and retain the materialized tensors behind the resident model. Where Candle loaders take a VarBuilder, supply the verified FP32 tensors. Drop conversion temporaries before opening worker lanes. Restrict parallel work to the existing service CPU budget and test the numerical backend's own thread pools for oversubscription. Share weights across lanes. Hold the lease and reservation until the last synchronous compute call and teardown finish. Replace the scorer's `RunOptions::terminate` path with cooperative deadline and cancellation checks at bounded work boundaries. If the public whole-backbone forward cannot meet the existing stop/settlement contract, expose layer-granularity execution in the owning adapter or obtain an upstream change. Exercise cancellation during a longest-width pair and pending settings change before qualifying it.

| Proposed admission charge | First lane, including widening peak | Each extra concurrent lane | Existing reference |
| --- | ---: | ---: | --- |
| MiniLM, one shared encoder | 384 MiB | 96 MiB, including worker state | 512 MiB first, then 192 + 8 MiB |
| gte, one shared classifier | 1,280 MiB | 256 MiB | 512 MiB first, then 256 MiB, with a 1 GiB native arena |

These are **initial reservations**, pending native measurements. FP16 + FP32 learned tensor payloads alone cost 129.97 MiB for MiniLM and 856.05 MiB for gte. The allowance above those amounts covers tokenizers, scratch, attention matrices, load overlap and allocator behavior. A loader that copies the full envelope twice must budget the extra copy or stream it out. With today's 256 MiB OS headroom, gte requires at least 1,536 MiB observed free for one lane and 1,792 MiB for two, subject also to the service-wide limit and other charges. Try two, then one before allocation. Refuse unknown or insufficient headroom with `InsufficientHostMemory`, including required/available bytes when known. Test at each boundary minus one byte, exactly on it, under concurrent embedding, after failed open and after eviction. Compare the reservations with the observed peak on Windows and Mac Neo. Revise an underestimated charge before release. Preserve the existing deadline and shutdown behavior.

**Embedded assets.** MiniLM already enters the service through `airk-host/build.rs` and `bundled_assets.rs`. gte currently ships as five sidecar files and opens relative to the executable, under `models/` or macOS `Contents/Resources/models/`. Apply the owner's embedded-weights decision to **both**. Let Core own the gte catalog contract and retrieval own the MiniLM catalog. The offline build reads both reviewed catalogs, verifies exact lengths and SHA-256 of weights, configuration, tokenizers and notices and embeds the approved inference inputs once, in the service only. Verify the bound bytes on use through the existing asset-source interface. Keep model attribution, executable signing, artifact inventories and platform code-signature verification. Remove the runtime-specific archive, toolchain and link fingerprints, plus all redundant external weight copies from native installer, portable and VSIX lists. Check Windows/macOS binary size, signing, memory-mapping and installer limits with the real enlarged service. Package inspection must detect duplicate model payloads even inside a renamed archive. Keep generic cleanup of earlier legitimately owned package members through the predecessor's authenticated inventory.

**Smoke.** Version the `--verify-model-smoke` JSON at its native owner. Emit `"engine":"candle-cpu"`, the exact Candle version, embedding profile, weight and pipeline digests, `dimensions:384` and `repeat_equal:true`. Remove `execution_providers` and its typed roster failure. Bind the CPU device actually used to a successful embedded forward. Exercise the separately build-bound scorer on a frozen pair with its own model identity and finite logit. All machine consumers, CLI help, integrated suite, receipts, packaging, native import inspection and generated Help must consume the reviewed new schema. Replace old signed-receipt readers or version-gate them, with retained predecessor fixtures covering the normal upgrade path.

## Index refusal and recovery

Today Core's `EmbeddingDescriptor.inference` commits runtime, architecture and OS. The descriptor identity is part of cache keys, and `ModelObjectSet.pipeline_digest` and `legacy_identity` travel with configuration/publication. Some older manifests also carry `model_sha256`, which alone cannot distinguish engines for the same weights. The current kernel can silently downgrade default search to lexical. A pending `ModelSetup` job can call `upgrade_service_semantics` and start vector regeneration. Both behaviors would conceal this migration.

C owns the versioned native decision. For a new vector-bearing publication, record the engine ID and pipeline digest with the indexed revision **atomically** when publishing its graph and model reference. Include engine implementation/version, frozen weight/config/tokenizer hashes, pooling, normalization and preprocessing semantics in the descriptor. Keep platform qualifiers where the existing contract requires them. Use the same identity in index, query, cache, worker handoff and historical read selection. A settings change or upgrade must never relabel existing vectors. Retain the existing generic SHA fields when their schema calls for them.

At open, inspect publication metadata *before* decoding legacy model asset names into a current-only enum, loading tensors, cache lookup, ANN search, enrichment, graph mutation or scheduling setup. Recognize an authenticated pre-marker vector publication using its supported version, vector count and retained model/descriptor evidence. A versioned compatibility reader can treat old asset-map keys as opaque and verify sealed bytes by digest. Preserve integrity, foreign-scope and unsupported-format errors. New missing identities are corruption. A lexical-only index with zero old vectors continues to work. For **any index with old-engine vectors**, reject ordinary use, including lexical/default/hybrid shortcuts on that index. Keep inspection, export of settings and the Management reindex action available. For a multi-index selection identify each affected index and apply the documented scope/error contract without mixing vector spaces.

Propose the stable Core error **`vector_engine_reindex_required`** with index identity, indexed revision, expected engine, recorded engine when available and action `reindex`. Legacy state can report `previous` in the UI. Display **“This index was built with a previous vector engine. Open Management and reindex it to search again.”** Derive CLI, MCP, Admin, Workbench and VS Code presentations from the single native result. Add a Rust semantic case and generate shared TypeScript. Record the versioned wire/state/digest decision before changing contracts. Test frozen old shared and collection-local sets, missing retired weights, old pending setup work, paused projects, concurrent reads and restart. Evaluate the optional-install clean-break logic against a real retained index. The new upgrade must preserve the index registration, sources and settings long enough to show this refusal.

Only an explicit Management reindex creates a new operation. Use the existing rebuild owner for source read-only work, budgets, progress, cancellation, restart and atomic new revision publication. Block old background setup/recovery/watch triggers before queuing or writing. While a rebuild is incomplete, retain the refusal on the old publication. On successful completion expose the new engine/digest and search results. Prove no embeddings, cache writes, enqueued rebuilds or generation change occur on installation, service restart, opening Management or attempted search.

### Contract decision, 10 December 2026

Core owns `CANDLE_ENGINE_ID` (`candle-cpu`) and `CANDLE_ENGINE_VERSION` (`0.11.1`). New MiniLM publications use model object set version 2. The set records `engine_id`, `legacy_identity` and `pipeline_digest = descriptor.identity()`. Its five assets are `model.json`, `config.json`, `model.fp16.safetensors`, `tokenizer.json` and `LICENSE`. MiniLM manifest schema 3 binds the config hash along with the other assets. The word-vector provider has a separate identity.

Embedding descriptor version 1 keeps its digest framing. For MiniLM the inference frame commits `candle-cpu/0.11.1/airk-minilm-fp16-f32/1`, architecture and OS. The model frame authenticates the whole manifest. The other frames bind tokenization, input preparation, masked f64 pooling and f64 normalization. Architecture and OS distinguish pipelines. The publication engine marker and version distinguish engines.

A vector-bearing publication with a previous engine returns `vector_engine_reindex_required`, its collection and indexed revision, expected engine, recorded engine when known, and action `reindex`. Every surface displays “This index was built with a previous vector engine. Open Management and reindex it to search again.” Multi-index requests retain the existing per-member scope rules. Management uses the existing replacement rebuild job. The previous publication stays selected until the replacement commits. Management inspection reports the refusal in the optional `vector_engine_error` field and preserves the indexed revision. Full and summary index status report `vector_identity` with `engine_id` and `pipeline_digest` from the selected committed matrix when it has rows.

## Acceptance and qualification

The coordinator will schedule the installed Windows split-to-split upgrade after the owner approves the backup and uninstall procedure for the occupied per-user installation. Use the signed AIRK Service 1.8.229 predecessor at `C:\Users\tdotn\orca\workspaces\airk\wb-gte-packaging\artifacts\windows-gte-1.8.229-rc\installer\airk-service-1.8.229-x86_64-pc-windows-msvc-installer.exe`. On 10 December its Authenticode signature verified as Ioka LLC and its SHA-256 was `4d73578d138202d0c5b6938c0a0b0dd828a02233c58c6078a1d79033a7c0955c`. The installed run must preserve the existing indexed revision through the refusal and observe a replacement only after the user selects Reindex in Management.

| Check | Evidence required from the finished migration |
| --- | --- |
| MiniLM fidelity | Exactly 218 vectors in fixture order, 384 finite f32 per vector, absolute L2 norm error ≤ 1e-5. Compute cosine in f64 for **every** row and require ≥ 0.999. Report minimum and worst row ID. Check the blank-prefix case separately, exact truncation counts and stable results for indexed/query and multi-lane paths. |
| gte fidelity | Raw logits and public sigmoid scores for all 30 rows. All ten per-query three-way orders, including second and third positions, must exactly equal the native fixture. Package B reads `scores_in_panel_order` from the [frozen publisher FP32 oracle](../../../fixtures/inference-reference/gte-panel-fp32.json). Absolute logit error must be ≤ **0.02 per row**. Against the captured legacy logit use the predeclared row bound `abs(FP32_reference - legacy_reference) + 0.02`, globally ≤ **1.217** on the Windows capture. For the retained Darwin arm64 INT8 control, its corresponding ceiling is **1.431**. The tighter publisher-FP32 gate applies on every target. Require public score within **0.005** of sigmoid(FP32 reference), and reported score within 1e-6 of sigmoid(actual logit). Test exact ties and zero independently. Report maximum errors, group/row IDs and all order mismatches. |
| Retirement | Zero old crate/package identities in Cargo.lock, Cargo feature graph, source policy or shipping dependencies. Zero runtime-specific names, imports, env keys, package members, model files or tool invocations in current source, docs, Help, notices, workflows, Dockerfile and released artifacts. Scan tracked basenames and bounded identifiers case-insensitively, including embedded text and script names. Check extracted executable imports and contents on each target. Maintain an explicit path-only allowance for dated records. Move this dated plan and capture provenance to history at cutover and retire the capture harness from active scripts after review. Frozen inputs/expected numerical values survive. Byte-array types, generic SHA fields and parser quantization have separate meanings. |
| Native build inputs | Require zero `ort` and `ort-sys` entries in Cargo.lock and zero CMake, Ninja or MSVC-toolset provisioning steps in scripts, workflows and the Dockerfile. Build from a clean target on Windows, macOS and Linux with stable Rust and the platform’s default C toolchain. Keep the platform compiler and SDK for SQLite, tree-sitter grammars and scanners, and the macOS login helper. |
| Measured cost | On this Windows host and on Mac Neo, record service binary, installer and portable zip sizes in bytes, one cold model load time, peak process memory with both models loaded, MiniLM texts per second for the frozen 218 texts, and elapsed time for one eight-pair gte request. Name the loaded model and eight-pair input in the receipt. Use one baseline run on the current build. Report the measurements without a performance threshold. [Native measurements](#native-measurements-on-10-december-2026) |
| Shipping paths | Match native executable identity, SHA pins and smoke outputs across installer, portable, container and signed macOS image. Verify all notices; verify the VSIX contains only client code/approved notices. Test bad length, wrong digest, truncated/wrong dtype/shape tensors, old indexed state and explicit reindex across actual transports. Cross-platform model/installation qualification belongs to implementation. |

### Native measurements on 10 December 2026

The Windows Threadripper PRO 5975WX and the arm64 Mac Neo each used four inference threads. Each process loaded MiniLM, embedded the 218 frozen texts, kept the encoder resident, and then loaded gte and scored query zero with passages zero through seven from the frozen panel. [Gte inputs](../../../fixtures/inference-reference/gte-inputs.json)

The previous Windows dry run at `cc1d394ce` measured a gte-only load and produced a native ZIP. Its portable build stopped before creating an archive.

| Measurement | Previous Windows | Windows | Mac Neo |
| --- | ---: | ---: | ---: |
| Service before distribution signing, bytes | 326,536,192 | 611,842,048 | 577,146,816 |
| Installer, bytes | 194,520,357 unsigned EXE | 348,644,136 signed EXE | 381,253,120 unsigned DMG |
| Native ZIP, bytes | 221,390,054 | 380,535,978 | 373,033,686 |
| Portable ZIP, bytes | Unavailable | 381,556,493 | 374,056,047 |
| MiniLM cold load, ms | Unmeasured | 132.15 | 158.86 |
| MiniLM texts per second | Unmeasured | 57.28 | 47.97 |
| Gte cold load, ms | 949.38 | 747.33 | 951.23 |
| Eight-pair gte request, ms | Unmeasured | 449.31 | 806.57 |
| Process peak with both models loaded, bytes | Unmeasured | 1,085,427,712 | 1,217,609,728 |

The Windows packaging receipts identify `56667babf`. The Mac portable helper ran at `93903640e`. The local Mac archives are unsigned. The GitHub release workflow owns Developer ID signing and notarization for both Mac architectures.

### Test removals reviewed on 10 December 2026

The owner's 10 December decision retired ONNX Runtime, INT8 inference and the graph export tools. Commit `fbd4c4cc9` removed the nine tests below from `tools/retrieval-train/`. Its parent, `8db39ccf2`, retains the original assertions. Seven tested operations specific to the retired pipeline and have no direct successor. For model outputs, `minilm_fidelity_against_all_frozen_windows_vectors` compares 218 embeddings with `minilm.f32le`. The gte fixtures retain all 30 logits and ten rankings. [Frozen evidence and provenance](../../../fixtures/inference-reference/provenance.json)

| Removed test | Behavior and disposition |
| --- | --- |
| `test_signed_split_adversarial_extrema_at_exact_accumulation_bound` | Exercised the split INT8 dot product at its maximum supported inner dimension, 32,768. The split kernel retired. |
| `test_signed_storage_recode_and_split_match_independent_integer_matrix` | Checked signed weight and zero-point recoding against an integer matrix product. The graph rewrite retired. |
| `test_split_refuses_unreviewed_inner_dimension` | Required the split rewrite to reject inner dimension 32,769 to protect its int32 accumulator. The rewrite and its bound retired together. |
| `test_safe_integer_ranges_match_independent_scalar_sums` | Checked the runtime's signed and unsigned `MatMulInteger` kernels against scalar sums. Candle uses FP32 arithmetic for these models. |
| `test_recurrence_output_types_are_explicit_without_computation_changes` | Checked that the exporter annotated `LinearAttention` output types and ranks while preserving the node bytes. That exporter retired. |
| `test_centered_correction_extrema_at_k32768` | Checked per-token zero-point correction at the int32 accumulation limit. The per-token quantizer retired. |
| `test_outlier_negative_and_zero_rows_match_independent_centered_integer_algebra` | Checked per-row scales, zero points and centered products for outlier, negative and zero rows. The per-token quantizer retired. |
| `test_session_uses_retained_approved_bytes_and_reports_all_model_drift` | The Python evaluator stopped creating inference sessions and sealing their on-disk inputs. `test_retained_ranking_binds_original_source_bytes` checks the retained evaluator's source binding. `borrowed_weights_stay_bounded_and_digest_checked_without_fallback_copy` checks length and digest on the bytes supplied to native inference. |
| `test_reserved_marker_and_control_ids_are_refused_before_tokenization` | The deleted module also held a runtime-independent check. The retained compiler still rejects reserved decision markers and control characters in option IDs before tokenization. The [restored compiler test](../../../tools/retrieval-train/test_compile_reference.py) exercises both refusals for all three original candidate families. |

## Four Astra packages

The appendix assigns one file owner per migration edit. A owns all Cargo manifests and the lock, including B's dependency requests. D owns generated UI/Help artifacts and release inventories. Share schema and manifest examples before integration. Each worker uses its own target with at most six jobs. The coordinator integrates and assigns independent review of contract, custody and fixture changes.

| Package | Owned work and dependency | Checks for handoff |
| --- | --- | --- |
| **A · Checkpoints, dependency graph and MiniLM** | Start immediately. Own deterministic conversion for both models, source-policy/vet, catalogs' build inputs, host embedding/smoke, retrieval MiniLM and remote-only facade. Supply B the verified FP32 materialization interface and gte input bytes. Coordinate the Core asset-name/version with C. | Reproduce both FP16 pins twice, consume them offline, prove no extra copy in service and none in CLI. Locked review and feature checks, all 218 cosine gates, reload/concurrency, wrong bytes and native smoke. |
| **B · gte runtime and numerical parity** | Start with the frozen panel and upstream code. Own Core scoring contract, retrieval pair compiler, model/head, resident admission/policy/cancellation and native scorer qualification. Consume A's verified embedded bytes. Give D final smoke and score evidence. | Compare all 30 raw logits to `fixtures/inference-reference/gte-panel-fp32.json` under the gte fidelity gate. Check all ten rankings, public scores, long-input truncation, deadline prefix, settings changes, memory refusal/release and warm reuse. |
| **C · Index state and explicit recovery** | Start with retained old state and the current registry/scheduler. Own Core publication/error contract, store, kernel compatibility gate, worker setup/recovery and Management action. Agree the descriptor and asset-set changes with A before either writes current state. | Typed refusal for every old vector-bearing read mode, no auto-reindex or work after restart, retained settings/source isolation, successful explicit reindex and parity on equivalent interfaces. Run retained schema and generated semantic cases. |
| **D · Build, packaging, Help and qualification** | Inventory/prepare matrix immediately. Own removal of static build and packaging stages, installer lists, CI, release receipts, signed and portable delivery, remaining clients, generated assets and current documentation. Integrate A–C after their contracts and fixtures freeze. | Verify dependency, text and payload removal. Run the clean native builds, Help/CLI/VSIX parity, package/signature checks and installed refusal/reindex journey. Record the Windows and Mac Neo measurements in the acceptance table. |

No model identity or license choice is outstanding for the two upstream checkpoints. Derived weight digests, audited transitive dependencies, calibrated admission charges and platform results are implementation deliverables. Neither this plan nor its Windows reference run qualifies a Candle release.

## Repository inventory

The inventory uses the committed tree at `239da52e9`. The first pass searched tracked text case-insensitively for delimited `ort` (including `ORT_`), `onnx` (including `.onnx`, `onnxruntime` and `static-onnx`), provider names, `vctip`, `model_sha256`, `int8` and `quantiz`. It also searched path names and scanned all 74 `CONTRACT.md` files. There are **396 distinct direct text hits**. Following catalog, build-receipt, model-object, feature, memory, smoke, packaging and Help consumers and recording historical/incidental matches gives **562 distinct paths** below. The base tracks zero weight files ending in `.onnx` or `.safetensors`. Existing model files enter through ignored provisioned inputs.

| Disposition | Files | What changes |
| --- | ---: | --- |
| Delete | 45 | Remove the implementation, locks or tests for the retired native runtime/export pipeline after closing its callers. |
| Replace | 23 | Supply the named Candle, safetensors or versioned fixture successor. A replacement may take a new path. |
| Rewrite | 236 | Change the listed file's engine-specific pieces. Preserve independent responsibilities. |
| Retain | 143 | A verified caller, contract, model-name reference, generic data type or SHA field can survive. Check it against the package's acceptance criteria. |
| Record | 115 | Keep dated evidence under its original identity. Move legacy research provenance currently served as product content into a dated archive and remove it from shipped notice lists where inapplicable. |

**Native and packaging boundaries.** Drop both `ort` and `ort-sys`. Replace MiniLM's macOS global environment teardown and session pool with Rust ownership. Preserve the remote metadata-only path and native service lease. Remove both the old dynamic NuGet catalog and static source route, Ninja/CMake/MSVC provisioning, pinned archives, aggregate/link closure, source projection, CPU-discovery probe, narrowly authorized VCTIP exception, fingerprints and notice-tree attestation. Keep the generic process custodian's normal child settlement. Regenerate artifact manifests and dependency notices, retire the old receipt fields and schema-specific smoke validators, and retain predecessor uninstall duties. Preserve the application signing identity and sign the new binaries through the existing process.

**Container and installed files.** Remove the Dockerfile's `static-inference` stage, its source/receipt COPYs, obsolete cache keys, build environment and dynamic library filters. Rewrite the downstream test/build/smoke stages with verified embedded weights. Trace CI, qualification and standalone macOS signing through their wrappers, including GitHub release collection. Remove Inno's five gte sidecar entries where superseded by embedding, Linux/portable model staging and the macOS app-bundle resource copy. Preserve required attribution in all distributed formats. Replace the VSIX weight blacklist with an allowlisted client file inventory, model notices and negative package-content tests for both safetensors and native binaries. The site, Marketplace, generated Help and sealed browser assets must match the changed sources.

**Compatibility and false positives.** Some script tests label retained predecessor cases by their old model profile. Retain old inputs as dated compatibility evidence when needed and assert the new typed refusal. Keep `model_sha256` when it is an opaque hash in a persisted or parity contract. The parser classifier's separate integer representation, numeric reconciliation of decimal bounds and TypeScript `Uint8Array` do not depend on this inference runtime. The four package letters below identify change owners. Retain/Record entries assign verification responsibility only.

### Delete

**Astra A · 15 paths**

```text
crates/airk-retrieval/src/model_catalog_v1.json
crates/airk-retrieval/src/onnx_macos.rs
crates/airk-retrieval/src/ort_runtime_catalog.json
tools/retrieval-train/consolidate_onnx.py
tools/retrieval-train/export_encoder.py
tools/retrieval-train/ort130_probe.py
tools/retrieval-train/ort130_shapes.py
tools/retrieval-train/prepare_encoder_baselines.py
tools/retrieval-train/quantize_optional.py
tools/retrieval-train/requirements-ort130.txt
tools/retrieval-train/row_quant.py
tools/retrieval-train/safe_int8.py
tools/retrieval-train/signed_dynamic.py
tools/retrieval-train/test_quantized_runtime.py
tools/retrieval-train/test_row_quant.py
```

**Astra B · 4 paths**

```text
scripts/workbench-scoring/gte-mac/probe.mm
scripts/workbench-scoring/gte-reference.py
scripts/workbench-scoring/linux_gte_probe.c
scripts/workbench-scoring/linux_gte_probe.py
```

**Astra D · 26 paths**

```text
scripts/adopt-neo-static-onnx-runtime.py
scripts/dev/check-msvc-processes.py
scripts/provision-onnx-runtime.py
scripts/provision-static-cmake-source.py
scripts/provision-static-onnx-runtime.py
scripts/provision-static-onnx-tools.py
scripts/static-cmake-source-lock.json
scripts/static-onnx-aggregate.py
scripts/static-onnx-link-closure.py
scripts/static-onnx-runtime-lock.json
scripts/static-onnx-runtime/CONTRACT.md
scripts/static-onnx-runtime/README.md
scripts/static-onnx-runtime/cpu-discovery-probe.cc
scripts/static-onnx-tools-lock.json
scripts/static-runtime-environment.py
scripts/tests/test_neo_static_onnx_adoption.py
scripts/tests/test_static_cmake_source.py
scripts/tests/test_static_onnx_link_closure.py
scripts/tests/test_static_onnx_provisioning.py
scripts/tests/test_static_onnx_tools.py
scripts/tests/test_static_onnx_unix_owner.py
scripts/tests/test_static_ort130_notices.py
scripts/tests/test_static_ort_aggregate.py
scripts/tests/test_static_runtime_environment.py
scripts/tests/test_static_stream_digest.py
scripts/tests/test_windows_static_entrypoints.py
```

### Replace

**Astra A · 8 paths**

```text
crates/airk-retrieval/src/model_catalog.json
crates/airk-retrieval/src/model_catalog/baseline_emitter.rs
crates/airk-retrieval/src/onnx.rs
crates/airk-retrieval/src/remote_onnx.rs
fixtures/models/model-policy.json
scripts/indexing-plan/export_minilm_fp16.py
scripts/indexing-plan/provision_minilm_fp16.py
scripts/workbench-scoring/gte-catalog.json
```

**Astra B · 3 paths**

```text
scripts/workbench-scoring/gte-panel-darwin-arm64-int8.json
scripts/workbench-scoring/gte-panel-int8.json
scripts/workbench-scoring/gte-reference.json
```

**Astra D · 12 paths**

```text
docs/product/indexing/onnx-models.md
fixtures/cli-golden/windows/airk.json
fixtures/models/native-smoke-observations.json
fixtures/split/parity/airkctl_model_catalog_matches_airk.json
fixtures/split/receipts/build_receipt_2.json
fixtures/split/receipts/native_candidate_3.json
scripts/check-transformer-model.py
scripts/int8-policy.py
scripts/qualify-local-model.py
scripts/tests/test_int8_distribution.py
scripts/tests/test_static_notice_packaging.py
scripts/tests/test_trained_model_inputs.py
```

### Rewrite

**Astra A · 38 paths**

```text
Cargo.lock
Cargo.toml
crates/airk-host/build.rs
crates/airk-host/src/bundled_assets.rs
crates/airk-retrieval/Cargo.toml
crates/airk-retrieval/src/embedding_batch.rs
crates/airk-retrieval/src/lib.rs
crates/airk-retrieval/src/model.rs
crates/airk-retrieval/src/model/borrowed_asset_tests.rs
crates/airk-retrieval/src/model/object_metadata_tests.rs
crates/airk-retrieval/src/model_catalog.rs
crates/airk-retrieval/src/model_catalog/CONTRACT.md
crates/airk-retrieval/src/model_catalog/policy_cases.rs
crates/airk-retrieval/src/remote_model.rs
crates/airk-retrieval/src/vector_units.rs
crates/airk-service/Cargo.toml
scripts/indexing-plan/README.md
scripts/model-build-inputs.py
scripts/package-workbench-model.py
scripts/provision-local-model.py
scripts/workbench-scoring/NOTICE.md
supply-chain/README.md
supply-chain/audits.toml
supply-chain/config.toml
supply-chain/imports.lock
supply-chain/source-policy.json
tools/retrieval-train/README.md
tools/retrieval-train/aggregate_native_retrieval.py
tools/retrieval-train/baseline.py
tools/retrieval-train/compile_reference.py
tools/retrieval-train/development_retrieval.py
tools/retrieval-train/grade_native_retrieval.py
tools/retrieval-train/provision.py
tools/retrieval-train/requirements-baseline.txt
tools/retrieval-train/resource_probe.py
tools/retrieval-train/test_baseline.py
tools/retrieval-train/verify_encoder_fp32.py
tools/retrieval-train/verify_encoder_inputs.py
```

**Astra B · 16 paths**

```text
crates/airk-core/src/workbench_scoring/README.md
crates/airk-core/src/workbench_scoring/bundle.rs
crates/airk-core/src/workbench_scoring/control.rs
crates/airk-service/src/scoring_qualification/README.md
crates/airk-service/src/scoring_qualification/mod.rs
crates/airk-service/src/service_runtime/workbench_scoring/README.md
crates/airk-service/src/service_runtime/workbench_scoring/mod.rs
crates/airk-service/src/service_runtime/workbench_scoring/model.rs
crates/airk-service/src/service_runtime/workbench_scoring/qualification.rs
crates/airk-service/src/service_runtime/workbench_scoring/runtime.rs
fixtures/split/i3/cpu-scoring.json
scripts/integrated-suite/scoring-acceptance.json
scripts/workbench-scoring/README.md
scripts/workbench-scoring/gte-catalog-review.md
scripts/workbench-scoring/gte-mac/README.md
scripts/workbench-scoring/measure-threads.ps1
```

**Astra C · 31 paths**

```text
crates/airk-core/src/embedding.rs
crates/airk-core/src/model_objects.rs
crates/airk-core/src/readiness.rs
crates/airk-kernel/src/current/enrichment.rs
crates/airk-kernel/src/current/enrichment/CONTRACT.md
crates/airk-kernel/src/current/enrichment/tests.rs
crates/airk-kernel/src/current/indexing.rs
crates/airk-kernel/src/current/indexing/CONTRACT.md
crates/airk-kernel/src/current/runtime.rs
crates/airk-kernel/src/current/search.rs
crates/airk-kernel/src/inference_owner.rs
crates/airk-kernel/src/service_configuration.rs
crates/airk-kernel/src/service_resources.rs
crates/airk-kernel/src/shared_models.rs
crates/airk-kernel/src/shared_models/embedded_tests.rs
crates/airk-kernel/src/vectors.rs
crates/airk-kernel/tests/integration/embedding_reuse_v2.rs
crates/airk-kernel/tests/integration/model_objects_v2.rs
crates/airk-kernel/tests/vector_performance.rs
crates/airk-store/src/index/CONTRACT.md
crates/airk-store/src/model_objects.rs
crates/airk-store/src/service/embedded_model.rs
crates/airk-store/src/service/embedded_model/tests.rs
crates/airk-store/src/service/registry.rs
crates/airk-store/src/service/registry/background.rs
crates/airk-store/src/service/registry/jobs.rs
crates/airk-store/src/service/registry/predecessor_schema8_tests.rs
crates/airk-store/src/service/registry/recovery.rs
crates/airk-supervisor/src/project_worker.rs
packages/admin/src/CatalogProjectSettings.tsx
packages/admin/src/indexLibrary.tsx
```

**Astra D · 151 paths**

```text
.dockerignore
.gitattributes
.github/workflows/ci.yml
.github/workflows/github-release.yml
.github/workflows/macos-signing.yml
.github/workflows/qualification.yml
CONTRIBUTING.md
Dockerfile
README.md
THIRD_PARTY_NOTICES.md
crates/airk-cli/admin-assets/app.18afbe8e.js
crates/airk-cli/admin-assets/index.html
crates/airk-cli/admin-assets/manifest.json
crates/airk-cli/src/help_guide.txt
crates/airk-cli/src/main.rs
crates/airk-cli/tests/bearing/README.md
crates/airk-cli/tests/bundled_model.rs
crates/airk-cli/tests/catalog_management/README.md
crates/airk-cli/tests/combined_reads/README.md
crates/airk-cli/tests/combined_reads/retention.rs
crates/airk-cli/tests/model_catalog.rs
crates/airk-cli/tests/tools.rs
crates/airk-installer/src/runtime_install.rs
crates/airk-mcp/src/help/content.json
crates/airk-mcp/src/help/content_cases.rs
crates/airk-mcp/src/help/docs.md
crates/airk-mcp/src/lib.rs
crates/airk-service/src/service_runtime/CONTRACT.md
crates/airk-service/src/setup_role/in_place_journey.rs
crates/airk-supervisor/src/project_supervisor/guarded_qualification_tests/modern_checkpoint_tests.rs
crates/airk-supervisor/src/runtime_metadata/build_tests.rs
crates/airk-supervisor/src/runtime_metadata/split_build.rs
crates/airkctl/src/cli/tests.rs
crates/airkctl/src/portable/tests.rs
docs/README.md
docs/ai/current-and-historical.md
docs/ai/how-it-works.md
docs/ai/overview.md
docs/architecture/architecture.md
docs/architecture/current-index-runtime.md
docs/architecture/extraction/v2-model-objects.md
docs/architecture/scale-qualification.md
docs/architecture/service/service-embedding.md
docs/architecture/service/service-resources.md
docs/architecture/service/service-vector-regeneration.md
docs/campaigns/workbench-v2/known-issues.md
docs/campaigns/workbench-v2/scorer-switch-assessment.md
docs/campaigns/workbench-v2/scoring-contract.md
docs/cli-reference.md
docs/development/ci-and-builds.md
docs/development/macos-build.md
docs/development/native-signing.md
docs/development/testing/fixture-compatibility.md
docs/development/testing/ignore-triage.md
docs/development/testing/integrated-suite.md
docs/development/windows-local-build.md
docs/product/indexing/code-indexing-options.md
docs/product/indexing/extraction-policy.md
docs/product/indexing/local-models.md
docs/product/indexing/semantic-index-optimization.md
docs/product/interfaces/mcp.md
docs/product/interfaces/read-interface-parity.md
docs/product/interfaces/search-execution.md
docs/product/interfaces/source-verification.md
docs/product/setup/service-installation.md
docs/product/setup/vscode-extension.md
docs/releases/README.md
docs/releases/workbench-v2-installer.md
docs/split/codex-plan.md
docs/split/contracts.md
docs/split/inventory/build.md
docs/split/split-plan.md
installers/CONTRACT.md
installers/windows/README.md
installers/windows/airk-service.iss
packages/ui/generated/help-manifest.json
packages/vscode/README.md
packages/vscode/package.json
packages/vscode/src/test/readmeService.test.ts
packages/vscode/src/test/vectorModel.test.ts
packages/vscode/src/vectorModel.ts
scripts/README.md
scripts/arbiter-answer-eval/fixture.py
scripts/arbiter-answer-eval/topical_index.py
scripts/benchmark-indexing.py
scripts/benchmark-real-corpora.py
scripts/benchmark-service.py
scripts/benchmark-v2.py
scripts/bootstrap.py
scripts/build-local-service-installer.py
scripts/build-portable-i4-fixture.py
scripts/build-service-container.py
scripts/build-service-runtime.py
scripts/build-windows.ps1
scripts/check-retrieval-quality.py
scripts/check-runtime-upgrade.py
scripts/check-service-clients.py
scripts/check-service-pool.py
scripts/ci-local.ps1
scripts/ci-macos-sign.py
scripts/ci-plan.py
scripts/container-inputs.json
scripts/dev/bearing-grade.ps1
scripts/dev/boundary-exceptions.json
scripts/dev/cutover/rules.py
scripts/dev/docs-reorg/docs_reorg.py
scripts/dev/receipt_runner.py
scripts/github-release.py
scripts/integrated-suite/Invoke-IntegratedSuite.ps1
scripts/integrated-suite/SuiteBinding.ps1
scripts/integrated-suite/Test-SuiteBinding.ps1
scripts/integrated-suite/expected-vsix-files.txt
scripts/integrated-suite/installed-probe.ps1
scripts/license-notices.py
scripts/local-build-README.md
scripts/local-build.py
scripts/package-extension.py
scripts/package-native.py
scripts/package-portable.py
scripts/package-standalone-linux.py
scripts/package-standalone-macos.py
scripts/package-standalone-windows.py
scripts/setup-local-test.py
scripts/sign-native.py
scripts/split_receipts.py
scripts/tests/test_benchmark_service_http.py
scripts/tests/test_bootstrap.py
scripts/tests/test_ci_macos_signing.py
scripts/tests/test_ci_plan.py
scripts/tests/test_container_inputs.py
scripts/tests/test_container_runtime_build.py
scripts/tests/test_current_macos_install.py
scripts/tests/test_current_model_consumers.py
scripts/tests/test_github_release.py
scripts/tests/test_local_build.py
scripts/tests/test_local_wrappers.py
scripts/tests/test_model_build_inputs.py
scripts/tests/test_model_legal_payloads.py
scripts/tests/test_model_provisioning.py
scripts/tests/test_package_extension.py
scripts/tests/test_package_native.py
scripts/tests/test_package_portable.py
scripts/tests/test_real_corpora_benchmark.py
scripts/tests/test_runtime_staging.py
scripts/tests/test_runtime_upgrade.py
scripts/tests/test_service_clients.py
scripts/tests/test_service_runtime_build.py
scripts/tests/test_standalone_windows.py
scripts/ui-review/README.md
scripts/verify-published-release.py
site/index.html
```

### Retain

**Astra A · 16 paths**

```text
crates/airk-catalog-control/Cargo.toml
crates/airk-cli/Cargo.toml
crates/airk-endpoint/Cargo.toml
crates/airk-frontend/Cargo.toml
crates/airk-host/Cargo.toml
crates/airk-https/Cargo.toml
crates/airk-inference/Cargo.toml
crates/airk-installer/Cargo.toml
crates/airk-kernel/Cargo.toml
crates/airk-retrieval/src/vector.rs
crates/airk-supervisor/Cargo.toml
crates/airkctl/Cargo.toml
deny.toml
scripts/workbench-scoring/LICENSE-Apache-2.0.txt
supply-chain/guard.py
supply-chain/tool.json
```

**Astra B · 10 paths**

```text
crates/airk-core/src/workbench_scoring/mod.rs
crates/airk-retrieval/src/workbench_scoring.rs
crates/airk-retrieval/src/workbench_scoring/gte.rs
crates/airk-service/src/service_runtime/workbench_scoring/presentation.rs
scripts/workbench-scoring/gte-mac/check-private-journey.py
scripts/workbench-scoring/gte-mac/package-unsigned.py
scripts/workbench-scoring/gte-mac/panel.py
scripts/workbench-scoring/gte-panel-fp32.json
scripts/workbench-scoring/gte-panel-tensors.json
scripts/workbench-scoring/gte-panel.tsv
```

**Astra C · 33 paths**

```text
crates/airk-core/src/inference_provider.rs
crates/airk-core/src/inference_provider/CONTRACT.md
crates/airk-core/src/rebuild.rs
crates/airk-core/src/service_records/CONTRACT.md
crates/airk-core/src/service_resources.rs
crates/airk-endpoint/src/admin_contract/local.rs
crates/airk-frontend/src/combined_frontend.rs
crates/airk-inference/src/inference_engine/pool/mod.rs
crates/airk-inference/src/inference_engine/request.rs
crates/airk-installer/src/runtime_install/activation/rebuild.rs
crates/airk-kernel/src/rebuild_observation.rs
crates/airk-kernel/src/workbench.rs
crates/airk-kernel/tests/integration/persistent.rs
crates/airk-kernel/tests/shared_calibration.rs
crates/airk-mcp/src/readiness.rs
crates/airk-mcp/src/remote/http.rs
crates/airk-store/src/blobs.rs
crates/airk-store/src/current/plain.rs
crates/airk-store/src/history.rs
crates/airk-store/src/index/schema.rs
crates/airk-store/src/lib.rs
crates/airk-store/src/maintenance.rs
crates/airk-store/src/service/model_files.rs
crates/airk-store/src/service/model_files/tests.rs
crates/airk-store/src/vector_cache/tests.rs
crates/airk-store/src/vector_cache/update.rs
crates/airk-store/tests/continuity_catalog_v2.rs
crates/airk-store/tests/embedding_gc_v2.rs
crates/airk-store/tests/historical_storage.rs
crates/airk-store/tests/history_controls.rs
crates/airk-store/tests/lineage_queries_v2.rs
crates/airk-store/tests/maintenance_faults_v2.rs
crates/airk-store/tests/v2_publication.rs
```

**Astra D · 84 paths**

```text
.github/workflows/dependency-audit.yml
.github/workflows/downloads.yml
.github/workflows/extension-release.yml
crates/airk-cli/tests/combined_reads.rs
crates/airk-cli/tests/common/README.md
crates/airk-cli/tests/common/i4_fixture.rs
crates/airk-cli/tests/i4_fixture.rs
crates/airk-cli/tests/parity_normalization.rs
crates/airk-core/src/agent_assist/CONTRACT.md
crates/airk-core/src/install_record/payload_inventory.rs
crates/airk-host/src/install_layout/CONTRACT.md
crates/airk-mcp/src/help/CONTRACT.md
crates/airk-service/src/service_runtime/agent_hooks/reconcile.rs
crates/airk-service/src/service_runtime/agent_hooks/reconcile/tests.rs
crates/airkctl/src/cli/workbench/tests.rs
docs/architecture/airk-architecture.md
docs/architecture/diagram_layouts.py
docs/architecture/images/sources/02-processes-and-planes.svg
docs/architecture/images/sources/05-query-and-answer.svg
docs/architecture/process-model.md
docs/architecture/service/service-console.md
docs/architecture/service/service-jobs.md
docs/architecture/service/service-protocol.md
docs/architecture/service/service-publication.md
docs/campaigns/workbench-v2/cli-parity.md
docs/product/setup/agent-integration.md
docs/product/usage/usage-reporting.md
docs/split/inventory/commands.md
installers/linux/README.txt.in
installers/linux/install.sh.in
installers/macos/README.txt.in
packages/admin/src/BrowserProjectPage.tsx
packages/admin/src/WorkbenchRecipes.tsx
packages/admin/src/composerApi.ts
packages/admin/src/operations.ts
packages/admin/src/reviewRead.ts
packages/admin/test/workbenchScoring.dom.test.mjs
packages/admin/test/workbenchSearch.dom.test.mjs
packages/ui/src/nativeMetadataCodec.ts
packages/ui/src/workbench/caseReview.ts
packages/vscode/src/airkctl/adminChunks.ts
packages/vscode/src/airkctl/bootstrap/CONTRACT.md
packages/vscode/src/airkctl/bootstrap/system.ts
packages/vscode/src/generated/i2.schema.json
packages/vscode/src/nativeMetadataCodec.d.ts
packages/vscode/src/nativeMetadataCodec.js
packages/vscode/src/test/installerDownload.test.ts
packages/vscode/src/test/workbenchSearch.test.ts
packages/vscode/src/workbenchSpike/bundleLoader.ts
scripts/build-local-vsix.ps1
scripts/build-local-vsix.py
scripts/check-macos-direct-runtime.py
scripts/check-repo.ps1
scripts/check-service-source-fairness.py
scripts/ci-runtime.py
scripts/dependency-audit.py
scripts/dev/boundary_check.py
scripts/dev/contract_types.py
scripts/install-local-vsix.ps1
scripts/install-local-vsix.sh
scripts/integrated-suite/extension-inventory.py
scripts/promote-vsix.py
scripts/refresh-license-texts.py
scripts/tests/test_ci_runtime.py
scripts/tests/test_dependency_audit.py
scripts/tests/test_install_local_vsix.py
scripts/tests/test_license_declarations.py
scripts/tests/test_package_standalone_linux.py
scripts/tests/test_supply_chain.py
scripts/ui-review/capture.mjs
third_party/models/minilm-LICENSE.txt
third_party/models/minilm-v2-LICENSE.txt
tools/parser-train/README.md
tools/parser-train/TRAINING.md
tools/parser-train/broaden.py
tools/parser-train/data/catalog.json
tools/parser-train/export_datasets.py
tools/parser-train/fit-saved.py
tools/parser-train/install_review.py
tools/parser-train/manifest.json
tools/parser-train/qualification-broader-v5.json
tools/parser-train/qualify.py
tools/parser-train/replay-v5.json
tools/parser-train/train.py
```

### Record

**Astra A · 6 paths**

```text
tools/retrieval-train/a0-freeze.json
tools/retrieval-train/encoder-baseline-freeze.json
tools/retrieval-train/encoder-native-parity-freeze.json
tools/retrieval-train/pilot.json
tools/retrieval-train/resource-cpu16-proposal.json
tools/retrieval-train/software-v2-freeze.json
```

**Astra D · 109 paths**

```text
docs/HISTORY.md
docs/architecture/decisions/001-local-retrieval-kernel.md
docs/campaigns/agent-current-work.md
docs/campaigns/workbench-v2/analysis/neon/summary.md
docs/campaigns/workbench-v2/decisions.md
docs/campaigns/workbench-v2/hooks-retirement.md
docs/campaigns/workbench-v2/ledger.md
docs/campaigns/workbench-v2/macos-gte-performance-options.md
docs/campaigns/workbench-v2/management-parity.md
docs/campaigns/workbench-v2/native-test-removals.md
docs/campaigns/workbench-v2/phase0/build-baseline.md
docs/campaigns/workbench-v2/portable-i4-fixture-proposal.md
docs/history/airk-feature-review.md
docs/history/airkimprovements.md
docs/history/airkservice-architecture.md
docs/history/antigravity-review.md
docs/history/architecture-log-2026-11-09.md
docs/history/architecture-v2-ledger.md
docs/history/campaigns/arbiter/README.md
docs/history/campaigns/arbiter/analysis/AIRK_Arbiter_Opinion_Analysis.md
docs/history/campaigns/arbiter/analysis/AIRK_Model_Weights_Explainer_and_Tutorial.md
docs/history/campaigns/arbiter/answer-evaluation/00-setup.md
docs/history/campaigns/arbiter/answer-loop-changes.md
docs/history/campaigns/arbiter/completion-plan.md
docs/history/campaigns/arbiter/concept.md
docs/history/campaigns/arbiter/distribution-analysis/arbiter-cdn.md
docs/history/campaigns/arbiter/distribution-analysis/candle-vs-onnx.md
docs/history/campaigns/arbiter/final-plan.md
docs/history/campaigns/arbiter/knownissues.md
docs/history/campaigns/arbiter/search-improvement-plan.md
docs/history/campaigns/arbiter/software-v2-data-audit.md
docs/history/campaigns/arbiter/source-rescue.md
docs/history/campaigns/arbiter/topical-index-research.md
docs/history/campaigns/arbiter/training.md
docs/history/campaigns/arbiter/user-guide.md
docs/history/campaigns/arbiter/weights-v2-plan.md
docs/history/campaigns/arbiter/whatsleft.md
docs/history/campaigns/bearing/analysis/phase2-route-proof.md
docs/history/campaigns/bearing/installed-journey.md
docs/history/campaigns/bearing/ledger.md
docs/history/campaigns/explorer/guidance-plan.md
docs/history/campaigns/one-airk/one-airk-completion-plan.md
docs/history/campaigns/one-airk/one-airk.md
docs/history/campaigns/simplify/handoff-2026-11-10.md
docs/history/campaigns/simplify/one-process-ledger.md
docs/history/campaigns/simplify/qualification-evidence.md
docs/history/campaigns/simplify/records/metrics-s1-after.json
docs/history/campaigns/simplify/records/metrics-s1-before.json
docs/history/campaigns/simplify/records/metrics-s7-after.json
docs/history/campaigns/simplify/release-readiness.md
docs/history/campaigns/simplify/s1-review.md
docs/history/campaigns/simplify/s6-s7-plan.md
docs/history/campaigns/workbench-1.7/design.md
docs/history/extension-content.md
docs/history/index-sharding-review.md
docs/history/indexing-follow-up-2026-10-21.md
docs/history/indexing-speed-review-2026-10-21.md
docs/history/indexingenhancements.md
docs/history/mcp-prioritization.md
docs/history/mcp-recommendations.md
docs/history/optimizations.md
docs/history/review-0.1.0.md
docs/history/reviews/grok-analysis-2026-12-01/summary.md
docs/history/reviews/macos-build-before-static-main-2026-11-07.md
docs/history/reviews/service-installation-before-http-2026-11-07.md
docs/history/reviews/shark-tank-todos.md
docs/history/reviews/vscode-extension-before-http-2026-11-07.md
docs/history/service-cutover-qualification.md
docs/history/service-implementation-checklist.md
docs/history/service-macos-login.md
docs/history/superseded/agent-rules-migration.md
docs/history/superseded/alt-installers.md
docs/history/superseded/documentation-index-2026-12-06.md
docs/history/superseded/roadmap.md
docs/history/v2-final-qualification.md
docs/history/v2-identity-contract.md
docs/history/validation.md
docs/indexing/performance-plan.md
docs/product/setup/upgrade-rebuild-fallback.md
docs/releases/announcement-1.9-draft.md
docs/releases/announcement-1.9.md
docs/releases/pr-1.9.0-description.md
docs/releases/release-1.2.5.md
docs/releases/release-1.3.0.md
docs/releases/release-1.3.1.md
docs/releases/release-1.4.0.md
docs/releases/release-1.5.3.md
docs/releases/release-1.5.7.md
docs/releases/release-1.6.0.md
docs/releases/release-1.6.1.md
docs/releases/release-1.6.4.md
docs/releases/release-1.8.14.md
docs/releases/release-1.8.207.md
docs/releases/release-1.8.214.md
docs/releases/release-1.8.215.md
docs/releases/release-1.8.216.md
docs/releases/release-1.8.217.md
docs/releases/release-1.8.8.md
docs/releases/release-1.9.0.md
docs/research/baseline-v190.json
docs/research/copilot-search-analysis.md
docs/research/implementation-v190.md
docs/research/one-airk-completion-stop-2026-11-08.md
docs/research/one-airk-implementation.md
fixtures/split/arbiter/answer_loop_cases.json
scripts/dev/docs-reorg/move-map.txt
third_party/models/minilm-v2-TRAINING-NOTICES.md
third_party/models/minilm-v2-provenance.json
third_party/research/ARBITER-RESEARCH-NOTICES.md
```
