# Workbench scoring inputs and reference witnesses

The build stages the exact files in [gte-catalog.json](gte-catalog.json).
The [catalog review](gte-catalog-review.md) records the source revision,
payload layout and legal files. Weights stay in the build machine's ignored
cache.

The Python reference uses ONNX Runtime and the pinned publisher INT8 graph.
The first mode encodes mixed query/passage cases with the publisher tokenizer
and freezes exact token IDs, masks and scalar logits. The panel mode reads the
spike's frozen unpadded tensors directly and generates independent INT8
logits. The comparison uses the frozen FP32 ordering for each group of three.

```powershell
python -B scripts/workbench-scoring/gte-reference.py <model-directory> <new-witness-file>
python -B scripts/workbench-scoring/gte-reference.py <model-directory> <new-panel-receipt> --frozen-panel scripts/workbench-scoring/gte-panel-tensors.json
```

The mixed-pair token and mask witness uses tokenizers 0.21.4 and Python
ORT 1.22.1. The logits panel uses the published Windows x64 CPython 3.13
ORT 1.30.0 wheel (SHA-256
`4b63041bd623a9a9ac5e353948436c6fa7f43edd12d6b4a4ebc340bca959ba93`).
Its 30 logits matched the independent static ORT 1.30.0 spike exactly.
The [Darwin arm64 witness](gte-panel-darwin-arm64-int8.json) records the
independent C++ probe's logits on the 8 GiB Mac Neo. The probe used the same
30 frozen tensors, the publisher INT8 graph and the pinned static ORT 1.30.0
CPU build. The witness pins those inputs and the service selects it only
for Darwin arm64. Both witnesses share the 0.0001 scalar tolerance and the
same FP32 order and top-hit checks.
The pinned native test uses the product's ORT 1.30.0 and
checks the same tensors, INT8 scalar results, FP32 ranks and the native
resource limits. [Native smoke](../../crates/airk-service/src/service_runtime/workbench_scoring/README.md)

## Native Windows provider build

`provision_windows.py` configures the maintained static ORT source for CUDA
or Dawn D3D12. `seal_windows.py` records the resulting core and provider
assets. These build tools take a verified environment, use a checked private
output directory and record the native toolchain and source fingerprints.
`windows-provider-lock.json` pins the additional source and build inputs.

```powershell
python -B scripts/workbench-scoring/provision_windows.py cuda configure --base-env $base --output $cudaBuild --cuda $cuda --cudnn $cudnn --frontend $frontend
python -B scripts/workbench-scoring/provision_windows.py cuda build --base-env $base --output $cudaBuild --cuda $cuda --cudnn $cudnn --frontend $frontend
python -B scripts/workbench-scoring/seal_windows.py --base-env $base --output $cudaBuild
```

Preflight a fresh `aggregate` directory under the provider output before
sealing. A provider build receipt records compilation. Model qualification
uses the packaged service's `--verify-workbench-scoring-runtime` command
and the [native model lane](../../CONTRIBUTING.md#built-in-workbench-scoring).

## Build cache

The native build bundles the pinned Alibaba-NLP gte INT8 and FP16 graphs,
tokenizer and configuration. The service and package validators use the same
[catalog](gte-catalog.json). The package includes the adjacent Apache
license and attribution.

From the repository root, run
`python -B scripts/package-workbench-model.py` to prepare or verify the
ignored build cache. Use `AIRK_GTE_MODEL_CACHE` to select an existing
verified cache. Service builds stage the six catalog files before signing
and packaging. The installers and portable archives carry the model for
offline use. [Build and release commands](../../docs/ci-and-builds.md)

The Windows-only Qwen producer, its hosted signing transfer and its
ephemeral scoring runner were retired by Decision 74. Earlier tool and
qualification records are available at `36196d255`.
