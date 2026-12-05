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

Use a fresh private output directory on the verified Mac. Current portable
archives need the matching universal VSIX for the selected channel. Each
output's `unsigned-candidate.json` records the artifact identity, complete
inventory, and unsigned and unnotarized status.
