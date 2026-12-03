# Windows Workbench scoring inputs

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
authenticated acquisition and release qualification require the
release-workflow proof for the exact signed images.
[Scoring contract](../../docs/Workbench-v2/scoring-contract.md)
