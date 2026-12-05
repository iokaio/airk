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
The pinned native test uses the product's ORT 1.30.0 and
checks the same tensors, INT8 scalar results, FP32 ranks and the native
resource limits. [Native smoke](../../crates/airk-service/src/service_runtime/workbench_scoring/README.md)

## Historical Windows Qwen build recipes

The following recipes describe the Windows staging workflow before Decision
74. Refer to that workflow's source revision for retired release inputs.

This directory owns the Windows x64 Qwen3-Reranker-4B export and provider
recipes for the Workbench scoring contract. Run them from a checked same-human
PowerShell session. Reserve disk space and audit the produced files before
consuming them. Keep the retained checkpoint, ORT source and baseline receipt
read-only. Generated weights, libraries and receipts belong under the worker's
private output roots.

## Export

`qwen-source-lock.json` pins the publisher, revision, file lengths, SHA-256
digests and publisher blob IDs used by the offline exporter. Use the retained
Windows CPython 3.13 reference environment with Torch 2.6.0+cu124, NumPy
2.5.5 and Safetensors 0.8.0. Install the supplemental wheels with
`pip install --require-hashes --no-deps --no-cache-dir --only-binary=:all:
--target <checked-dependency-directory> -r scripts/workbench-scoring/export-wheels-win-x64.txt`.
Apply the dependency directory as `PYTHONPATH` in the exporter child only.

```powershell
python -B scripts/workbench-scoring/export_qwen.py cuda --checkpoint <retained-checkpoint> --license LICENSE --output <empty-checked-cuda-directory>
python -B scripts/workbench-scoring/export_qwen.py webgpu --checkpoint <retained-checkpoint> --license LICENSE --output <empty-checked-webgpu-directory>
```

Each export writes the ONNX graph, ordered external weight parts of at most
1 GiB, pinned tokenizer and license, and a receipt containing exact inputs,
exporter digests, tensor census, output digests and elapsed time. CUDA uses
uint8 codes and FP16 scale and offsets. Its graph explicitly performs the
contract's float32 decoding before FP16 matrix multiplication. WebGPU uses the
pinned ORT symmetric Int4 packing and `com.microsoft::MatMulNBits`.
`smoke-profile-inputs.json` records the frozen exports for the private harness.

## Native providers

`provision_windows.py <cuda|webgpu> configure --base-env <verified-env>
--output <checked-directory>` reuses the canonical static ORT source and
toolchain. CUDA also takes `--cuda`, `--cudnn` and `--frontend`. The `sample`
stage compiles one representative provider object and build prerequisites.
`sample-cuda-kernel` exercises NVCC on a CUDA elementwise kernel. The `build`
stage compiles the complete CMake closure. Keep separate output directories.
The WebGPU build uses the native static provider, Dawn and D3D12. The
Release cache prevents DXC from starting a program database server.
`windows-provider-lock.json` records the Dawn archive, pinned ORT patches
and resolved dependent source commits.

After a successful complete build, preflight an empty `aggregate` directory
inside that provider's output. Preserve earlier attempts with the optional
attempt label and select the successful build receipt when sealing. Run `seal_windows.py --base-env <verified-env>
--output <provider-output>`. Its receipt records the native archive, provider
dependencies, exact commands and the child-only link environment.

## Staging product pair

The Windows x64 product build enables the native CUDA and Dawn D3D12
providers in one CMake configuration. Use the verified static ORT baseline
and the same pinned CUDA, cuDNN and Dawn inputs described above.

```powershell
python -B scripts/workbench-scoring/provision_windows.py dual configure --base-env $base --output $dual --cuda $cuda --cudnn $cudnn --frontend $frontend
python -B scripts/workbench-scoring/provision_windows.py dual build --base-env $base --output $dual --cuda $cuda --cudnn $cudnn --frontend $frontend
python -B scripts/workbench-scoring/seal_windows.py --base-env $base --output $dual
```

Reserve and preflight fresh `$dual` and `$dual/aggregate` on the approved
volume at their respective steps. Preserve both receipts for independent
review. The Windows product pair cannot link the two earlier smoke archives.

The ephemeral staging jobs use `build_windows_candidate.ps1` and
`qualify_windows_candidate.ps1`. Their checked per-attempt owner supplies
`control/inputs` before starting either runner. Provision these files for the
build runner.

- `product-build.json` names absolute `baseline`, `sealed_provider_dir` and
  `bundled_model_dir` paths. The embedding model is authenticated by the
  existing MiniLM catalog. ORT environment values apply only to Cargo children.
- `catalog.json` and `release-lock.json` are pinned in the dispatch. The lock
  binds the exact checkout, catalog, compiled source and provider build receipt.
- `scoring-runtime.json` fits `airk.workbench.windows-runtime/1`. It has
  `sealed_sha256` and `provider_build_sha256` for the completed dual ORT
  closure, `catalog_sha256`, and `files`. Keys in `files` are the payload names
  enumerated by `windows_payload.py` and values are exact `bytes` and `sha256`.
  Use [the redistribution lock](windows-redistribution-lock.json) to seed
  `provider-payload/`. Copy each listed binary and notice under its exact
  payload name. Keep upstream bytes, including line endings. For the DXC
  source notices, use the Git blobs from the pinned commit. The Windows SDK
  inputs are the `Redist/D3D/x64/dxil.dll` copy and the two original
  `Licenses/10.0.26100.0` RTFs. Dawn's private SDK-tools copy is excluded
  from the runtime payload. The source-built `dxcompiler.dll` stays with its own
  source license and third-party notices. The static ORT inventory supplies
  the original ORT license and third-party notices.
- The independently reviewed manifest pins and the repository redistribution
  lock must agree for the full local runtime. The build retains that runtime
  at `work/local-scoring-runtime` under the build runner session.
  `signing_transfer.py` checks the exact file list in the Actions signing
  projection. It carries the two AIRK executables, AIRK's LICENSE and NOTICE,
  and compact metadata. The two AIRK binaries are the Authenticode subjects.
- `assemble_windows_candidate.ps1` combines the hosted signed projection with
  the retained local payload for native qualification. Use the same entry
  with explicit `LocalRuntime`, `RuntimeSha256` and `CatalogSha256` for offline
  manual installer staging. Its local `runtime/airk-install.json` binds
  every vendor file. Keep the runtime and its `signing.json` together.

The NVIDIA SDK terms apply to the unmodified CUDA and cuDNN DLLs distributed
with AIRK. The Microsoft SDK terms and its REDIST list apply to the unmodified
x64 DXIL DLL with the classic Windows application. These terms also cover
downstream distribution and use. The distribution owner must check those
conditions for the delivery channel, including the agreement required by
the Windows SDK terms and NVIDIA's application-only use requirement.
[CUDA 12.8.1 EULA](https://docs.nvidia.com/cuda/archive/12.8.1/eula/index.html) ·
[cuDNN 9.10.2 license](https://docs.nvidia.com/deeplearning/cudnn/backend/v9.10.2/reference/eula.html) ·
[Windows SDK REDIST list](https://learn.microsoft.com/en-us/legal/windows-sdk/redist)

For the qualification runner, supply the reviewed catalog, release lock,
`export-cuda.json`, `export-d3d12.json`, `frozen-suite.json`,
`publisher-fp16-reference.json`, `review.json` and `frozen-tolerances.json` in
`control/inputs`. Use the pinned model parts from AIRK's Hugging Face account and the equal GitHub Release backup pins. Keep graph bytes and raw evaluation fixtures local. Select the
reviewed Windows SDK SignTool in `AIRK_SCORING_SIGNTOOL`. The qualification entry
verifies and holds the exact signed runtime roster, confirms the embedded catalog
and passes the current attempt and pins to the resident qualification entry.
The runner requires real `windows-evidence.json` from that invocation. Until the
native qualification entry lands, this step fails before publishing evidence.

## Service smoke

The ignored `score_frozen_pairs_in_service` selector belongs to
`airk-service` and is compiled by the `workbench-scoring-smoke` feature.
It loads one sealed native provider and one frozen Qwen export per process.
The test-only selector is the sole path used to force D3D12 on the NVIDIA
development host. Use the CUDA and D3D12 images in separate processes, each
linked to its corresponding static archive.

Use launch_smoke.py --help for the checked child invocation. It verifies the
sealed provider and export receipt digests, links the private service test,
stages pinned dependencies, and collects the test output and timing receipts.
Use fresh tmp and traces children under the checked output directory. The
CUDA arm takes a pinned DLL roster with local paths, lengths and SHA-256 values.

To run the same steps directly, build the service test binary with `cargo test --no-run --locked
-p airk-service --lib --features workbench-scoring-smoke --timings`. Set the
verified static ORT values from the provider receipt in that Cargo child.
The private Windows selector links the SDK DirectX GUID library for D3D12.
Supply the pinned provider DLLs beside the relevant private test image. Set
`AIRK_WB_SMOKE_EXPORT`, `AIRK_WB_SMOKE_EXPORT_SHA256` and
`AIRK_WB_SMOKE_RECEIPTS` in the test child. These identify the export
directory, its receipt digest and the empty checked trace directory. Set AIRK_WB_SMOKE_PYTHON to the checked
interpreter for the read-only WDDM observer when invoking the test directly.
Run the selected test executable with the following arguments.

```text
--exact service_runtime::workbench_scoring::smoke::score_frozen_pairs_in_service --ignored --nocapture
```

The fixture compares native compiler tensors against `smoke-tensors.json`,
which `smoke_reference.py` produced using the pinned publisher tokenizer.
The test requires finite cold and warm scores, checks relevance ordering,
records observed kernel placement and matches the service process to the
physical NVIDIA adapter through the Windows GPU process counters. An unsigned test image can exercise
the compiled service scorer and its GPU provider. Installed admission,
authenticated acquisition uses the manifest compiled into the service. Its
exact asset and part lengths and SHA-256 values control download verification.
[Scoring contract](../../docs/Workbench-v2/scoring-contract.md)
