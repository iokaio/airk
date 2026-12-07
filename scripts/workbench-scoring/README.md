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

## Reproduce the Darwin arm64 INT8 witness

Use the [C++ probe](gte-mac/probe.mm), the authenticated INT8 graph from
[gte-catalog.json](gte-catalog.json), and the exact committed
[30-pair tensor file](gte-panel-tensors.json). Set `ort` to a verified arm64
static ONNX Runtime 1.30.0 build directory with its pinned nlohmann headers.
The Mac Neo replay used macOS 26.5.1, Command Line Tools and SDK 26.5, Apple
Clang 21.0.0 (`clang-2100.1.1.101`) and macOS deployment target 13.3. Its
ORT archive SHA-256 was
`d6bebed75eb18f83ce2eacb04fd150025a8d50f9c52268008dfa8a935798245a`.

From the repository root, set `model` to the verified model directory and
`run` to a private writable directory outside the repository's build target.

```sh
xcrun clang++ -std=c++20 -O2 -fobjc-arc -mmacosx-version-min=13.3 \
  -I "$ort/source/include/onnxruntime/core/session" \
  -I "$ort/b/Release/_deps/nlohmann_json-src/include" \
  scripts/workbench-scoring/gte-mac/probe.mm "$ort/aggregate/libonnxruntime.a" \
  -framework Foundation -framework Metal -o "$run/gte-mac-cpu"
"$run/gte-mac-cpu" cpu "$model/model_int8.onnx" \
  scripts/workbench-scoring/gte-panel-tensors.json > "$run/cpu-serial.json"
python3 -B - "$run/cpu-serial.json" scripts/workbench-scoring/gte-panel-darwin-arm64-int8.json <<'PY'
import json
import sys
from pathlib import Path

observed, witness = [json.loads(Path(path).read_text()) for path in sys.argv[1:]]
samples = observed["samples"]
assert len(samples) == len(witness["scores_in_panel_order"]) == 30
assert observed["ort_version"] == witness["ort_version"]
assert [sample["indices"] for sample in samples] == [[index] for index in range(30)]
assert [sample["logits"] for sample in samples] == [
    [score] for score in witness["scores_in_panel_order"]
]
print("All 30 logits match the Darwin arm64 witness.")
PY
```

The probe receives the frozen unpadded IDs and masks directly. Its outputs
are diagnostic and stay in the private run directory.

## Thread policy measurement

`measure-threads.ps1` times the built-in scorer under several thread
policies (decision 86, item 4). Inputs: a built `airksvc` with the five
catalog files in `models/` beside its parent folder, a list of policies as
sessions by threads, and processor-affinity masks that approximate smaller
machines. Before each run it waits until the mean processor load over 60
seconds is below 10 percent. Outputs, in a private ignored folder: one JSON
report per mask from `airksvc --verify-workbench-scoring-threads`, and the
load and busiest processes observed before it. It changes no setting.

```powershell
pwsh -NoProfile -File scripts/workbench-scoring/measure-threads.ps1 -Service target/release-local/airksvc.exe -Out temp/cpu-only/threads -Affinity @('all','0xFFFF','0xFF')
```

## Native Windows provider build

Decision 86 (7 December 2026) removed gte CUDA scoring from the product. The provider build below now serves only the opt-in `gpu-cuda` embedding build, which 1.9 does not ship. Steps that name the gte CUDA route or the FP16 graph are history.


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

The native build bundles the pinned Alibaba-NLP gte INT8 graph,
tokenizer and configuration (decision 86 removed the FP16 graph). The service and package validators use the same
[catalog](gte-catalog.json). The package includes the adjacent Apache
license and attribution.

From the repository root, run
`python -B scripts/package-workbench-model.py` to prepare or verify the
ignored build cache. Use `AIRK_GTE_MODEL_CACHE` to select an existing
verified cache. Service builds stage the five catalog files before signing
and packaging. The installers and portable archives carry the model for
offline use. [Build and release commands](../../docs/ci-and-builds.md)

The Windows-only Qwen producer, its hosted signing transfer and its
ephemeral scoring runner were retired by Decision 74. Earlier tool and
qualification records are available at `36196d255`.

## Windows CUDA candidate (decision 76)

These steps build the Windows service pair with the gte CUDA route. They use the verified R7 base environment, a private patched ORT source copy and the user-local cuDNN 9.10.2.21 archive extraction for headers and import libraries. Run them as the verified human, with every output parent checked by `scripts/dev/assert-human-execution.ps1`.

1. `provision_windows.py cuda prepare-source`, then `configure` and `build` (8 workers, NVCC threads 2). `prepare-source` copies the base source and applies the loader, final-placement and R12 initialization patches with `core.autocrlf=false`. `verify-source` unwinds the patches on a scratch copy and records `source-patches.json`. Use `--attempt <label>` to resume a build after a fix.
2. `seal_windows.py --build-receipt build[-<label>].json` writes the static archive under `aggregate/` and `sealed-provider.json`.
3. Sign both provider DLLs with `scripts/local_signing.py sign` (C10 Artifact Signing).
4. Build the producer example: `cargo build --release -p airk-retrieval --features gpu-cuda,test-support --example windows_cuda_descriptor`, with the sealed environment.
5. `windows_cuda_package.py produce` hashes the signed providers, the CUDA 12.8.1 toolkit images and the cuDNN archive images. It writes the descriptor, provenance and notices, and the receipt for the runtime builder. It never copies an NVIDIA image.
6. `build-service-runtime.py --cuda-decision76 <receipt> --cuda-decision76-sha256 <sha>` compiles `airk-cli/gpu-cuda,airk-cli/gte-cuda` with the sealed static core and the two compile pins, then stages the roster. Packaging then follows the CPU release steps.

`airksvc --verify-workbench-scoring-runtime --gpu --timing` checks the packaged FP16 route on the admitted GPU. Without `--gpu` it checks the INT8 CPU route of the same binary.
