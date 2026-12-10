# gte macOS qualification probe

The probe reproduces the Darwin arm64 INT8 witness with the static CPU runtime. It records process memory, timing and logits for each frozen batch.

Build from a verified arm64 ONNX Runtime 1.30.0 source and static archive and
the matching locked nlohmann JSON headers. The CPU build command is:

```sh
xcrun clang++ -std=c++20 -O2 -fobjc-arc -mmacosx-version-min=13.3 \
  -I "$ort/source/include/onnxruntime/core/session" \
  -I "$ort/b/Release/_deps/nlohmann_json-src/include" \
  scripts/workbench-scoring/gte-mac/probe.mm "$ort/aggregate/libonnxruntime.a" \
  -framework Foundation -o "$probe"
```

```sh
"$probe" cpu "$inputs/model_int8.onnx" "$inputs/padded4.json"
```

Use `padded8.json` for the eight-pair diagnostic and `serial.json` to
compare scalar logits across all pairs. Each timing plan has 22 batches.
The percentiles exclude the first batch and use the remaining 21 samples.
Store reports under the private run root. Native scorer and installed-client
qualification use the service and package owners.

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
