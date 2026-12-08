# macOS gte scoring performance options

> **Superseded on 7 December 2026.** [Decision 86](decisions.md) made 1.9 scoring CPU-only and removed the macOS GPU scoring options from the build and the product. This document is kept as history; the source it describes is in Git at `88b73ac99`.

Written 6 December 2026 for the coordinator. The user chose to keep ORT's Core ML
execution provider for 1.9 and improve it later. This note evaluates the
graph rewrite for 1.9 and records the other options for a later release. Only
the graph rewrite is implemented. No Mac measurement in this note is new. The
baseline numbers come from the Mac Neo run in the
[Workbench ledger](ledger.md), "5 December 2026 — Core ML diagnostic and macOS
CPU decision".

## Baseline on the Mac Neo

The Neo has an A18 Pro and 8 GiB of unified memory, and runs macOS 26.5.1. It
uses ORT 1.30.0 with Core ML `MLProgram` and `CPUAndGPU`.

| Shape | Core ML warm p50 ms | INT8 CPU warm p50 ms | Core ML peak footprint |
| --- | ---: | ---: | ---: |
| 4 × 111 | 106.14 | 214.40 | 1.11 GB |
| 4 × 512 | 565.53 | 1,259.85 | 2.11 GB |
| 8 × 512 | 1,213.49 | two four-pair CPU calls | 3.51 GB |

ORT assigned 1,334 nodes to 23 Core ML partitions and 47 nodes to CPU: 44
`Neg`, plus one each of `Expand`, `LessOrEqual` and `Unsqueeze`. Each layer's
two rotary `Neg` nodes split the graph, so every layer boundary copies
activations between Core ML and CPU. Core ML's own plan also preferred CPU
for 20 of 1,335 operations, including one `MatMul` and one `Erf`. The graph
has 23 `Erf` nodes and one `MatMul` on a `[batch, 768]` tensor. Both belong
to the classification head, which is too small to matter. That reading is
an inference from the graph and has not been confirmed on the Neo.

## Graph rewrite for 1.9

`coreml_graph.py` (removed by decision 86; `git show 88b73ac99:scripts/workbench-scoring/gte-mac/coreml_graph.py`)
makes three exact rewrites of the catalog FP16 graph:

1. Each `Neg` becomes `Mul` by an FP16 `-1`.
2. The mask `Expand` is removed, because every consumer already broadcasts.
3. The boolean sliding-window chain becomes a `Slice` of a constant
   512 × 512 table.

The script README (the section was removed by decision 86; `git show 88b73ac99:scripts/workbench-scoring/gte-mac/README.md`)
explains each change.

| Item | Value |
| --- | --- |
| Source `model_fp16.onnx` SHA-256 | `18acede2913b05211687cfd627d8b3d85bbb91ad36b44252263322760eb68d7b` |
| Rewritten graph SHA-256 | `3a6ba3ca8f917579e483f9db2699622bfbbd49003b83ea1f974abafb39c20f3f` |
| Rewritten graph bytes | 299,850,484 |
| Nodes | 1,484 before the rewrite, 1,475 after |
| Tool versions | onnx 1.23.2, onnxruntime 1.30.0 (Windows x64 CPython 3.13), numpy 2.5.5 |

Two runs produced the same SHA-256. The private virtual environment used these
Windows x64 CPython 3.13 wheels from PyPI. Their SHA-256 digests are:

- onnxruntime 1.30.0: `4b63041bd623a9a9ac5e353948436c6fa7f43edd12d6b4a4ebc340bca959ba93`.
  This is the same wheel as the scoring README's logits panel.
- onnx 1.23.2: `9b382ba898a7c142a0801d03cf04ecabced96c1543c7b643a86f0928143802de`
- numpy 2.5.5: `e0608d1585557b68dcb6a70a41654f7536567960afad79d91752d2863b242b68`
- protobuf 7.36.2: `a300819d441e078a5608c0d3c709796bb548136058fda017ae51d425b44fd353`
- ml_dtypes 0.7.0: `8251e1bd8f68ebf9be6b0cad5ff6acee0e1768f2f45d55addda1a727e81503bf`

**Static buckets.** With batch 4 and sequence 128 fixed, ORT basic
optimization on the original graph still leaves `Neg` × 44, `Expand`,
`LessOrEqual` and the boolean window `Unsqueeze`. Fixed dimensions with
`with_dimension_override` alone therefore remove none of the 47 CPU nodes.
On the rewritten graph, none of those operators remain. The only leftovers
are data-path `Unsqueeze` and `Where` nodes on the attention mask and the
rotary tables. The baseline run already placed those on Core ML.

**Expected placement.** With fixed dimensions, the whole graph should be one
Core ML partition and no node should be on ORT's CPU. This is a hypothesis
until the Neo probe reports it. The pinned ORT Core ML op list could not be
fetched here, because GitHub source access is blocked from this machine. The
inference rests on the operator types that the baseline run placed on Core ML.
With dynamic dimensions, the new `Slice` and its `Concat` read the runtime
sequence length. They may fall back to CPU next to the input, which splits
the graph at most once rather than 23 times.

**Expected speed.** The partition copies and the 44 CPU `Neg` kernels are
removed. A clearly lower time than the 106 ms at 4 × 111 is plausible,
perhaps 30 to 50 percent lower, but that figure is an estimate. One
partition should also lower the peak footprint, which ORT currently spends
on 23 compiled sub-models. Only the Neo can measure either effect.

**Correctness.** All three rewrites give bitwise-identical logits on ORT
CPU with four intra-op threads. The run covered 10 cases: the 30 frozen
pairs at natural width, and padded buckets of batch 1 and 4 at widths 128
and 512. Each case ran with optimization disabled and fully enabled. All 10
had `all_bitwise_identical: true`. The panel SHA-256 was `95f407e4…01a3`, and
the FP32 reference SHA-256 was `454a3526…fc3e`. Against the FP32 reference,
the FP16 CPU maximum absolute difference was 0.0058 to 0.0066. The receipt
is private, in `temp/gte-coreml/equivalence.json` in this worktree. Core ML itself still computes
in FP16, so its logits must still meet the existing FP32-reference tolerance
and rank checks. The rewrite adds no new numerical path. `MLComputeUnits`
`ALL` admits the Neural Engine, whose FP16 arithmetic differs from the GPU's.
It needs its own comparison against the FP32 reference.

**Shipping.** The rewritten graph changes the bytes that the service pins.
To ship it, add it to the model catalog as a third graph or derive it at
build time from the pinned FP16 graph and pin the output SHA-256. Either way,
the service then verifies it exactly as it verifies `model_fp16.onnx` now. A
build-time derivation keeps the publisher graph as the only download, but it
adds Python and onnx to the macOS build. A catalog entry adds about 300 MB
to the cache but keeps the build unchanged. Recommendation: derive the
graph at packaging time on the build host. Pin the output SHA-256 in the
catalog, and ship only the rewritten graph in the macOS package in place of
`model_fp16.onnx`. That keeps the package size unchanged. This changes the
packaging input catalog and needs a recorded contract decision.

## Options

The expected speeds are compared with INT8 CPU at 4 × 111, which takes
214 ms. The Neo measured the current Core ML route at 106 ms.

| Option | Expected placement | Expected speed | Correctness risk | Effort | When | Neo proof needed |
| --- | --- | --- | --- | --- | --- | --- |
| 1. Graph rewrite with fixed-dimension buckets on ORT Core ML | 1 partition, 0 ORT CPU nodes (hypothesis) | Below 106 ms. Estimate 55–75 ms; not measured | Low. Bitwise equal on ORT CPU; Core ML FP16 checked against the FP32 reference | Small: script done; catalog or packaging pin and bucket overrides remain | 1.9.x | Placement, timings, logits and footprint for variant (d) |
| 2. Native Core ML `.mlpackage` through a Swift or Objective-C shim | All on GPU or the Neural Engine, with enumerated shapes | Likely the fastest. The Neural Engine may beat the GPU for 4 × 128 | Medium. A new converter path and Neural Engine FP16 need a new witness | Large: conversion pipeline, shim, Rust FFI, signing, a compiled-model hash manifest | Later (1.10+) | Conversion on macOS, then placement, timings and parity |
| 3. MLX or MPSGraph | GPU only | Similar to option 2 on the GPU, without the Neural Engine | Medium to high. ModernBERT reimplemented by hand | Very large: a hand-written model, weight conversion, no mature Rust binding | Later; not recommended | A full new qualification |
| 4. A newer ONNX Runtime | Depends on its Core ML op coverage; not checked | Same as option 1 at best | Medium: the pin moves on every platform | Large: re-qualification on Windows, Linux and macOS | Later | Not needed if option 1 succeeds |
| 5. CPU tuning on Apple silicon | CPU | Small gains possible: threads matched to the performance cores, FP16 CPU or KleidiAI/SME kernels where present | Low for thread count; medium for a different precision | Small to measure | 1.9.x if a quick thread change helps | A thread sweep (2, 4 and 6) on INT8; check `FEAT_SME2` |
| 6. The existing WebGPU (Dawn on Metal) route with the rewritten graph | Possibly full GPU | Unknown | Known score failure on WebGPU | Medium | Later | Not now; the earlier WebGPU logits failed parity |

Notes on the options:

- **Option 2.** coremltools no longer converts ONNX. The path is from the
  PyTorch weights at the pinned revision, through `torch.jit.trace` and
  `coremltools.convert`, with FP16 and `EnumeratedShapes` for the buckets. The
  integrity story is good: compile to `.mlmodelc` at build time, then pin a
  SHA-256 manifest of every file in the bundle. The service checks the
  manifest before `MLModel(contentsOf:)`, which loads the compiled model
  without recompiling it. The package size is about 300 MB of FP16 weights,
  in place of the FP16 ONNX graph.
- **Option 3.** MLX has no Neural Engine path. The Rust bindings are
  community projects.
- **Option 4.** Option 1 removes every CPU node in the observed fallback list,
  so a newer ORT is no longer needed for placement.
- **Option 5.** The A18 Pro has two performance cores and four efficiency
  cores. The probe used four intra-op threads, so it mixed the two core
  types. This check is cheap and worth one batch. Whether the A18 Pro
  exposes SME2, and whether ORT 1.30's MLAS uses KleidiAI for this graph's
  INT8 kernels, have not been checked. `sysctl hw.optional.arm` on the Neo
  answers the first question.

**Recommendation.** For 1.9.x, use option 1 with fixed-dimension buckets on
`CPUAndGPU`, subject to the Neo measurement. Run the option 5 thread sweep in
the same batch, because it costs almost nothing. Plan option 2 for a later
release if the Neural Engine or the footprint matters. Do not pursue
options 3, 4 or 6 now.

## Neo measurement plan for variant (d)

This plan needs the coordinator's go-ahead and the Metal seat's
`coreml-ort` probe build. Before the batch, check that the SSH UID equals the
console UID, using `id -u` and `stat -f %u /dev/console`. Then record the
free space on the volume. The batch adds about 300 MB for the rewritten graph
and needs no new build.

1. **Inputs.** Copy `model_fp16_coreml.onnx` to `$inputs/gte/`. Copy it from
   this Windows machine, or regenerate it on the Neo with `coreml_graph.py
   rewrite` in a private virtual environment. Check the SHA-256
   `3a6ba3ca8f917579e483f9db2699622bfbbd49003b83ea1f974abafb39c20f3f`.
   Regenerating it on the Neo also proves the rewrite on a second platform.
2. **Placement, observe mode.** For each geometry, run:

   ```sh
   GTE_MAC_COREML_COMPUTE_PLAN=1 "$run/coreml-ort/gte-mac-probe" coreml \
     "$inputs/gte/model_fp16_coreml.onnx" "$derived/fixed-padded4.json" \
     --fixed-shape --observe-coreml
   ```

   Repeat it with `fixed-padded8`, `fixed-padded8wide` and `cpu-padded8wide`
   (4 × 512).
   Record the partition count, the `cpu_nodes` and the compute-plan device
   counts. Pass: 0 ORT CPU nodes and 1 partition. Report any leftover node by
   name.
3. **Timing.** Run the same command without `--observe-coreml`, so that any
   CPU assignment refuses. Use 22 batches and 21 warm samples per geometry,
   with the same plans as the baseline table. Record the load time, the
   p50 and p95, and the peak footprint. Pass: p50 below the baseline Core ML
   time and clearly below INT8 CPU at every geometry.
4. **Parity.** Run `panel.py compare` against the CPU receipt with
   `--ranked-panel`, and `compare-reference` against `gte-panel-fp32.json`.
   Pass: the same tolerance, order and top-result checks as the baseline.
   The rewrite is bitwise equal on ORT CPU, so the logits should match the
   variant (c) logits of the original graph under the same Core ML settings.
   A Core ML difference between (c) and (d) would also be a finding.
5. **Compute units.** Repeat steps 3 and 4 with `MLComputeUnits=ALL`, which
   the Metal seat's variant (b) adds. Compare the Neural Engine logits
   against FP32 separately.
6. **Thread sweep, option 5.** Run the INT8 CPU probe at 4 × 111 with
   intra-op threads set to 2, 4 and 6. This needs a probe thread option or
   environment variable, which the Metal seat owns.
7. **Cleanup.** Keep the JSON receipts and the compute-plan stderr hashes.
   Remove the copied graph if the volume needs the space. The original
   inputs stay.

A coremltools conversion for option 2 is not in this batch. It would need
the PyTorch weights at the pinned revision, about 600 MB in FP32, plus torch
and coremltools in a private virtual environment on the Neo. That is roughly
3 GB of disk, which the 8 GiB host can hold, but it is a separate,
later-release spike.
