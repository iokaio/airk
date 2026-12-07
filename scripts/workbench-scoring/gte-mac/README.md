# gte macOS qualification probe

The probe runs the publisher gte graphs against the frozen natural-length
tensors from the Workbench scorer spike. It captures session-load time,
per-batch warm latency, logits, process memory and execution-provider
assignment. It also saves the Metal device's working-set recommendation and
allocation snapshots when WebGPU is selected.

Build from a verified arm64 ONNX Runtime 1.30.0 source and static archive and
the matching locked nlohmann JSON headers. The CPU build command is:

```sh
xcrun clang++ -std=c++20 -O2 -fobjc-arc -mmacosx-version-min=13.3 \
  -I "$ort/source/include/onnxruntime/core/session" \
  -I "$ort/b/Release/_deps/nlohmann_json-src/include" \
  scripts/workbench-scoring/gte-mac/probe.mm "$ort/aggregate/libonnxruntime.a" \
  -framework Foundation -framework Metal -o "$probe"
```

The WebGPU build also needs a verified ORT archive with Dawn built for Metal,
plus the Apple framework dependencies in that build's link receipt. Run each
route in a separate process. The GPU probe refuses inference before timing if
the session exceeds the CPU shape-helper limit or assigns any other CPU
operator. Retain its JSON and exit status when placement is refused.

```sh
"$probe" cpu "$inputs/model_int8.onnx" "$inputs/padded4.json"
"$probe" webgpu "$inputs/model_fp16.onnx" "$inputs/padded4.json"
```

Use `padded8.json` for the eight-pair diagnostic and `serial.json` to
compare scalar logits across all pairs. Each timing plan has 22 batches.
The percentiles exclude the first batch and use the remaining 21 samples.
Store reports under the private run root. Native scorer and installed-client
qualification use the service and package owners.

## Metal-only build

Use the retained CPU build receipt and the checked private Neo run root.
Place the files from this directory and the existing
[provider input lock](../windows-provider-lock.json) in the run's
`probe-source` directory. Put the locked Dawn archive at `inputs/dawn.zip`.
The build recipe applies the verified ORT patches and fetches only the three
required, pinned Dawn dependencies. Run each stage with its output in the
run's evidence directory.

```sh
sh "$run/probe-source/build-webgpu.sh" prepare "$ort" "$run"
sh "$run/probe-source/build-webgpu.sh" configure "$ort" "$run"
sh "$run/probe-source/build-webgpu.sh" build "$ort" "$run"
"$run/dawn-ort/gte-mac-probe" webgpu "$inputs/model_fp16.onnx" "$inputs/padded4.json"
```

The probe target links the static WebGPU provider and its transitive CMake
closure into an independent executable. CMake verifies that Metal is the
only Dawn backend. Retain the cache and Ninja file hashes, build log, probe
executable hash and JSON observations with the source identity.

## Unsigned macOS packaging candidates

Use the tested macOS runtime and the unsigned native archive made by
`scripts/package-native.py`. The packaging-only fallback uses the DMG
owner's staging and mounted-payload verifier and the portable owner's
inventory and archive routines. Both output names include `UNSIGNED`.
Setup requires the Developer ID signature on both paths.

```sh
python3 -B scripts/workbench-scoring/gte-mac/package-unsigned.py dmg \
  --target aarch64-apple-darwin --runtime-dir "$runtime" \
  --native-dir "$native_publish" --output artifacts/gte-mac-unsigned-dmg
python3 -B scripts/workbench-scoring/gte-mac/package-unsigned.py portable \
  --target aarch64-apple-darwin --runtime-dir "$runtime" \
  --native-dir "$native_publish" --vsix-dir "$universal_vsix" \
  --output artifacts/gte-mac-unsigned-portable
```

Use a fresh private output directory on the verified Mac. When the helper
lives in a separate worktree, supply `--source-root` pointing to the exact
checkout that built the native runtime. Current portable
archives need the matching universal VSIX for the selected channel. After
a native-only fix, supply `--vsix-source-commit` for the approved ancestor
that built the unchanged VSIX. The helper checks the extension inputs
between those commits and validates the original VSIX receipt. Each
`unsigned-candidate.json` records the archive and source identities, file
inventory, signature status and any VSIX comparison.

## Private managed runtime journey

Extract the verified portable archive and pass its `runtime/` directory.
The harness reuses the offline service-client fixture to stage and activate
the exact tested pair under private roots. It indexes three short documents,
checks CPU reranking and route status, then stops and uninstalls the fixture.
Retain the search, health, Stop and uninstall receipts outside Cargo's target.

```sh
python3 -B scripts/workbench-scoring/gte-mac/check-private-journey.py \
  --source-root "$source" --runtime-dir "$extracted/runtime" \
  --out "$private_evidence/managed-journey"
```

The fixture uses explicit organization-digest admission. The separate macOS
installer acceptance requires Developer ID signing and Apple's notarization.

## Frozen parity panel and Core ML

`panel.py prepare` builds fixed-width inputs from the frozen plan and keeps each
original pair and mask in order. The separately scored CPU quads preserve the
four-pair CPU limit. Ordinary full panels use widths 111 and 512. For parity,
`panel.py compare` requires the same pair order and tensor width. The
`compare-reference` command compares the same 30 pairs with the retained FP32
reference from the prior spike.

```sh
python3 -B panel.py prepare "$inputs" "$derived"
"$probe" webgpu "$inputs/model_fp16.onnx" "$derived/fixed-padded4.json" --fixed-shape --int64
python3 -B panel.py compare "$cpu_receipt" "$gpu_receipt" --ranked-panel
```

The Core ML variant uses the same ORT source and toolchain. Its CMake input
lock fetches and validates coremltools 7.1 and psimd. The two provider builds
have separate output directories. Use the optional `coreml` argument for
`prepare`, `configure` and `build` in `build-webgpu.sh`, then run
`"$run/coreml-ort/gte-mac-probe" coreml MODEL PLAN`. The probe requests
`MLProgram` and `CPUAndGPU`. Set `GTE_MAC_COREML_COMPUTE_PLAN=1` on a separate
probe to record preferred devices. The `--observe-coreml` option records a
mixed-provider diagnostic and includes the placement refusal in its output.

The WebGPU trace is separate from timing. Set `GTE_MAC_PROBE_PROFILE` to a
fresh prefix under the private evidence folder. The `--basic` diagnostic
selects basic ORT optimization. `GTE_MAC_PROBE_VALIDATION` and
`GTE_MAC_PROBE_DISABLE_STORAGE_CACHE` select the provider diagnostics.

The Core ML probe executable targets macOS 15.0. The pinned provider's
Objective-C++ sources use 14.4 and 15.0 APIs, and the 13.3 build failed its
availability checks. The diagnostic uses its own deployment flags for those
sources and the executable. The common ORT objects still target 13.3.

## Core ML placement graph

`coreml_graph.py` derives a Core ML placement variant of the catalog FP16
graph. Under ORT 1.30, the original graph left 47 nodes on CPU and split the
rest into 23 Core ML partitions. The script makes three exact rewrites:

- Each of the 44 rotary `Neg` nodes becomes `Mul` by an FP16 `-1`. The sign
  flip is exact, including signed zero.
- The attention-mask `Expand` to `[batch, 1, seq, seq]` is removed. Every
  consumer already broadcasts `[batch, 1, 1, seq]`. The sliding-window
  `Range` reads the sequence length from `attention_mask` instead of from the
  expanded shape.
- The boolean sliding-window chain (`Range`, `Sub`, `Abs`, `LessOrEqual`,
  boolean `Unsqueeze`, `Not`) becomes a `Slice` of a constant
  `[1, 1, 512, 512]` table of positions more than 64 apart. ORT does not fold
  `LessOrEqual` or the boolean `Unsqueeze`, even with fixed dimensions, but it
  does fold the `Slice`. The table size is the route's 512-token pair limit.

Inputs: the catalog `model_fp16.onnx`, checked against its pinned SHA-256, the
frozen [panel tensors](../gte-panel-tensors.json) and the
[FP32 reference](../gte-panel-fp32.json). Outputs: a new graph and JSON
receipts. Keep both in a private ignored directory, for example
`temp/gte-coreml/`. Use a virtual environment with `onnx` and `onnxruntime`
1.30.0.

```sh
python -I -B coreml_graph.py rewrite "$model/model_fp16.onnx" "$out/model_fp16_coreml.onnx"
python -I -B coreml_graph.py verify "$model/model_fp16.onnx" "$out/model_fp16_coreml.onnx" \
  --panel ../gte-panel-tensors.json --reference ../gte-panel-fp32.json --out "$out/equivalence.json"
python -I -B coreml_graph.py fold "$out/model_fp16_coreml.onnx" "$out/fold-b4-s128.onnx" --batch 4 --sequence 128
```

`rewrite` is deterministic and prints the output SHA-256. `verify` runs both
graphs with the ORT CPU provider, with optimization disabled and fully
enabled. It uses the 30 frozen pairs at natural width and padded static
buckets: batch 1 and 4, at widths 128 and 512. It fails unless every logit is
bitwise identical. `fold` applies fixed dimensions with basic optimization
and lists the shape and comparison operators that remain. It is a diagnostic.
The CPU provider inserts its own FP16 casts, so the folded file is not a
deployable graph. Placement and timing need the Core ML probe on the Mac.
