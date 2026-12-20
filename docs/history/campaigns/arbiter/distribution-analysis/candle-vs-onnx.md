# Candle versus ONNX Runtime for AIRK

*20 November 2026 · Source and evidence review*

## What AIRK uses today

- **Bundled semantic retrieval.** AIRK ships two pinned MiniLM-L6-v2 variants with original unsigned and signed INT8 graphs, platform selection, per-text dynamic activation semantics, attention-mask mean pooling and L2 normalization. The embedding identity includes runtime, OS and architecture, along with the model, tokenizer, preprocessing and pooling. A different runtime therefore creates a different vector pipeline even if the vector dimension stays the same. Existing semantic indexes and caches need the current upgrade and regeneration path or an explicitly approved compatibility decision. [MiniLM catalog contract](../../../../../crates/airk-retrieval/src/model_catalog/CONTRACT.md) · [Embedding identity owner](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airk-retrieval/src/model.rs)
- **Optional Arbiter.** Focus is a Qwen3-0.6B pair reranker with the current 1,024-token static pair target and a sparse no/yes readout. Context Compact and Large use the selected Qwen3-1.7B and 4B weights, with a batch-one causal input and up to eight ordered card logits at the decision position. The campaign exercises Context at 32, 128, 1,024 and 8,192 tokens. AIRK's Rust compilers own tokenization, escaping, positions, masks and readout rows. The model runtime consumes their output. Compiler contract (`git show 609d3ae1e:crates/airk-retrieval/src/arbiter/compiler/CONTRACT.md`) · [Current assignment](../../../../campaigns/agent-current-work.md)

## Where Candle fits

| Area | Current ONNX Runtime strategy | Native Candle strategy |
| --- | --- | --- |
| Model representation | Reuses pinned graphs, external weights, schemas and ORT graph optimizers. Vendor-specific attention nodes still need provider-specific lowering and evidence. | Loads weights into explicit Rust models, for example from pinned SafeTensors. AIRK would own the forward, architecture variants, sparse scoring heads and precision boundaries. |
| CPU | Existing MiniLM INT8 path, Qwen CPU profiles, cold/warm observations and per-model admission. | A smaller dependency boundary becomes possible after ORT is removed from every in-process user. Matching the current U8/S8 activation math and CPU thread and memory behavior requires its own implementation and evidence. |

Candle also has a `candle-onnx` evaluator. The inspected implementation directly interprets a protobuf graph and constructs initializers from embedded tensor data on CPU. That code gives no basis for assuming compatibility with AIRK's external-weight format, signed and unsigned INT8 operators, contrib attention or ORT placement and optimizer evidence. If explored, first inventory the exact graph operators, dtypes and storage and test a real artifact. A native Candle forward is the better experiment for testing the claimed benefits of explicit execution. [Candle evaluator source](https://github.com/huggingface/candle/blob/main/candle-onnx/src/eval.rs)

## Work required

## Alternative Approach

### Arbiter on Candle: implementation and comparison plan

Nov 20, 2026 · @Tyler Jensen

#### Summary

- **Stays on ORT:** the bundled MiniLM INT8 embedder, CPU only. This plan does not touch it.
- **Decision it feeds:** adopt Candle for Arbiter, keep ORT, or stop. It is a comparison, not a commitment to switch.

The plan is based on a read of `feat/arbiter-final` at `afb0245`. Nothing here has been built or run.

#### Scope and constraints

**In scope**

- The same compiler, tokenizer, `CompiledInput`, budgets, deadlines and device reservation as today.
- Spike profiles that are unqualified and evaluation-only, admitted through the existing `EvaluationCatalog` and `for_qualification` paths.

**Out of scope**

- Changes to wire shapes, digest inputs, persisted state or the release catalog.
- New processes, sidecars or a runtime found through an ambient DLL path.

**Repo rules that shape the design**

- No new crate without approval, so the backend is a feature-gated module inside `airk-retrieval` (suggested feature `arbiter-candle`).
- Mechanical restructuring and behavior changes go in separate commits.
- Model assets are read once as verified bytes. Native loading never reopens a path.

**Decisions needed from you before starting**

- [ ] Approve `candle-core` and `candle-nn` as workspace dependencies, pinned to an exact revision.
- [ ] Confirm the spike avoids Intel MKL, so the CPU numbers reflect a pure-Rust build.
- [ ] Set a time box for the spike.

#### Target design

Callers keep using `Scorer::open`, `compile` and `score_with_deadline`. Only what sits behind the session changes.

| Concern | Today on ORT | Candle spike |
| --- | --- | --- |
| Entry point | `Scorer` owns an ORT `Session` | Same `Scorer`, with an internal backend enum: ORT or Candle |
| Weights | Derived ONNX graphs plus external data, 44 parts on one GitHub prerelease | Publisher safetensors, hash-checked and loaded from the verified buffer |
| Model code | Inside the exported graph | Qwen3 forward pass in Rust: embedding, RMSNorm, grouped-query attention with RoPE, MLP |
| Readout | Baked into the graph: Focus `logits[1,2]`, Context `scores[1,N]` | Rust functions that implement the readout in the two export contracts |
| Input shapes | Focus graph is static `[1, 512]` | Dynamic; the profile's token ceiling is the only limit |
| Placement proof | `placement.rs`, graph metadata and strict-placement gates | Not needed: every tensor is created on the named device |
| Runtime identity | `onnxruntime-cpu/1.30.0` | A new engine string and separate spike profile manifests |

The compiler, task policies, calibration assets, budgets and the service-side admission code are unchanged.

#### Implementation steps

Each step ends with a check that must pass before the next one starts. CPU FP32 comes first because it is the cheapest place to prove the model code is right.

1. **Dependency review.** Pin the Candle revision, run it through `deny.toml` and the supply-chain checks, and add its notices.
   - Exit: the workspace builds with the new feature off and nothing else changes.
2. **Backend seam.** Move the ORT session behind an internal backend enum inside `arbiter/runtime.rs`. This is a mechanical commit with no behavior change.
   - Exit: existing Arbiter tests pass unchanged with the feature off and on.
3. **Weight loading.** Add spike profile manifests that name the publisher safetensors with size and SHA-256. Load tensors from the verified in-memory bytes.
   - Exit: every expected tensor is found with the right shape and dtype for all three models.
4. **Qwen3 forward on CPU, FP32.** Write the forward pass at batch one. Use the Candle `qwen3.rs` revision already pinned in your research inventory as a reference, under the repo's attribution rules.
   - Exit: per-layer outputs match ORT CPU FP32 on the frozen 32-token case.
5. **Readouts.** Implement the Focus yes/no readout and the Context single-choice readout from the export contracts, including the option mask.
   - Exit: final scores match the retained ORT FP32 references on every frozen case within the 0.001 raw-score limit.
6. **Tiled attention.** Compute attention in query-row blocks so memory stays bounded at 8,192 tokens.
   - Exit: tiled and untiled results agree at 128 and 1,024 tokens, and the 8,192-token case runs inside the host cap.
   - Exit: the run completes and settles at all widths, and parity is recorded against the same limits the campaign used.
9. **Linux build.** Build and run the same code on the WSL2 instance.
10. **Harness adapter.** Let the existing qualification harness select the backend and write the backend identity into each receipt.
    - Exit: one command produces ORT and Candle receipts for the same frozen input.

Prefix KV reuse and GGUF-quantized weights are follow-on experiments. Run them only after the like-for-like numbers exist, because both change model or execution identity.

#### Comparison test steps

The comparison is only fair if both backends see identical inputs on identical hardware, so the first two steps fix the baseline before any Candle number is taken.

3. **CPU numerical parity.** Run Candle CPU FP32 against the ORT CPU FP32 references on the frozen cases: `diagnostic-all-live-32`, `all-live-1` at 128 tokens, `native-all-live-1024` and `native-all-live-8192`.
6. **CPU fallback.** Time Focus and Compact on CPU at the admitted thread fit, on both backends. This matters because automatic CPU fallback is a product requirement.
7. **Cold and warm timing.** For every configuration, take cold load in fresh processes and repeated warm scores in one loaded session. Use the same repetition counts the campaign used, and report p50 and p95.
8. **Composed path.** Run the composed Answer scenarios through the service with the Candle backend selected. Compare end-to-end latency with the campaign's figures.
9. **Judged agreement.** Score the campaign's judged cohort on both backends and compute paired agreement.
11. **Write up.** Put ORT and Candle side by side for every row in the next section, with receipts under their own identities. No Candle result is relabelled as qualification evidence.

#### Comparative data and decision criteria

Candle is worth adopting only if it matches ORT on correctness and stays close on speed and memory. The numerical bars are the ones already in `final-plan.md`. The two marked "proposed" are my suggestions and need your approval.

| Measure | Recorded for each backend | Bar for Candle |
| --- | --- | --- |
| Raw score error against the FP32 reference | Maximum absolute error per frozen case and width | 0.001 or less for qualification; 0.010 is the development screen |
| Normalized mass drift | Against the matching reference and original FP32 | 0.05 or less |
| Winner and order | Top choice and full order per case; top-two margin | Same winner on every case; margins of 0.020 or less flagged as near ties |
| Judged agreement | Paired agreement on the judged cohort | 98% or more |
| Warm latency | p50 and p95 per model, precision and width | Proposed: within 15% of ORT |
| End-to-end Answer latency | p95 through the service | 120 seconds or less |
| Cold load | Seconds from open to first score | Reported; no bar |
| Peak device memory | Per model and width | Inside the campaign's device budget for that model |
| Peak host memory | Working set per process | Inside the 32 GiB Compact and 48 GiB Large caps |
| CPU fallback latency | Focus and Compact on CPU | Proposed: within 25% of ORT |
| Engineering | Build time, binary size, native libraries, download bytes | Reported; no bar |

**Reading the result**

- **Keep ORT:** Candle misses numerical parity, or CPU fallback is much slower with no fix in sight.

#### Risks and open questions

| Risk | Why it matters | How the spike answers it |
| --- | --- | --- |
| Memory at 8,192 tokens | Plain attention would materialize the score tensor the plan avoids | Implementation step 6; Candle's flash-attention kernels are a fallback on Linux |
| Evidence reset | Every existing receipt is bound to an ORT graph identity | Accepted cost; the spike produces new receipts, not replacements |
| Two runtimes in one binary | MiniLM keeps ORT CPU, so the static ORT build remains | Measure binary size and build time in test step 10 |
| Readout fidelity | The exact readout is defined by the export contracts, which I have not traced line by line | Implementation step 5 gates on the retained references |

**Open questions**

- Do the publisher's licenses and your notice rules allow loading their safetensors directly, with Hugging Face as the primary source?
