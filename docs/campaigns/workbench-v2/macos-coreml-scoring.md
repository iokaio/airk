# Core ML gte scoring on Apple silicon: build and check runbook

> **Superseded on 7 December 2026.** [Decision 86](decisions.md) made 1.9 scoring CPU-only and removed Core ML scoring from the build and the product. This document is kept as history; the source it describes is in Git at `88b73ac99`.

This runbook builds and checks the macOS arm64 service with GPU scoring for
the built-in gte scorer. It follows [decision 83](decisions.md) and the user's
decisions of 6 December 2026. ONNX Runtime's Core ML execution provider runs
the placement-rewritten FP16 graph through Metal on the GPU, in static
batch-1 buckets of 32, 64, 128, 256 and 512 tokens. The built-in INT8 graph on
CPU stays the fallback. The [scoring contract](scoring-contract.md#core-ml-route-on-apple-silicon)
records the chosen route and every measured variant.

## What the user needs

Nothing extra. Core ML is part of macOS. The GPU route needs an Apple silicon
Mac with macOS 15 or later. Earlier macOS versions and Intel Macs score on CPU.
Run `airk scoring status`. `Active route: Metal · shape helpers on CPU` means
Core ML is active. Otherwise a `CPU fallback:` line gives the typed reason.
The `workbench.scoring.gpu` setting turns GPU scoring off. It defaults on.

| `fallback_reason` | When it appears on macOS |
| --- | --- |
| `no_gpu_route` | Intel Macs, or a build without the Core ML route |
| `disabled_by_setting` | `workbench.scoring.gpu` is off |
| `os_unsupported` | macOS older than 15.0 |
| `model_verification_failed` | `model_fp16.onnx` failed its pinned length or SHA-256, or the four admission pairs differ from FP32 by more than 0.05 |
| `provider_load_failed` | ORT could not register the Core ML provider |
| `session_failed` | The Core ML session failed to open, an inference failed, the warm-up missed its budget twice, or a compiled-cache purge failed |
| `insufficient_memory` | The scorer's memory arena could not be registered, or a background bucket open found memory pressure or less than 768 MiB free plus inactive pages |
| `gpu_warming` | The route is loading in the background after a start or settings change, or a bucket a request needed is opening in the background; CPU scores until it is ready |

The Core ML route uses the same owner as CUDA: requests never open it, a
background warm-up admits it with its own 30 s budget, and CPU carries
scoring until it is resident. Requests never compile a bucket either. When a
request needs a bucket that is not open, it scores on the resident INT8 CPU
session, status reports `gpu_warming`, and the bucket opens in the background
under the same memory admission, compile lock and cancellation. Later requests
use it. A failure keeps scoring on CPU until the owner next changes a scoring
setting. After a GPU inference failure, the same request is rescored on CPU
when its deadline allows.

## How the route is built

- `scripts/provision-static-onnx-runtime.py --provider coreml` builds the
  pinned ORT 1.30.0 source with `onnxruntime_USE_COREML=ON`, for
  `aarch64-apple-darwin` only. The extra inputs, coremltools 7.1 and psimd,
  are pinned in `scripts/static-onnx-coreml-lock.json`. The CPU lock and the
  CPU receipts do not change. The owner and build receipts record
  `"provider": "coreml"`, and the aggregate adds the provider archive.
- The pinned `model.mm` uses macOS 14.4 and 15.0 APIs without availability
  guards. `-Wno-error=unguarded-availability-new` in the C++ flags keeps them
  as warnings, so they are weak-linked and the 13.3 deployment floor stays.
  The service admits Core ML only on macOS 15.0 or later.
- `scripts/build-service-runtime.py` reads the provider from the verified
  static ORT owner. It compiles `airksvc` with
  `local-inference,gpu-coreml` only for the Core ML variant. The CLI stays
  free of ORT.
- The service links the CoreML system framework. No vendor library ships.

- `scripts/package-workbench-model.py` stages the macOS catalog
  (`gte-catalog-macos.json`). It derives the `model_fp16.onnx` slot from the
  pinned publisher graph with `gte-mac/coreml_graph.py rewrite`, run by the
  interpreter in `AIRK_GTE_COREML_PYTHON`, and refuses unless the output is
  299,850,484 bytes with SHA-256 `3a6ba3ca…0f3f`. Create that interpreter in a
  private virtual environment with
  `pip install --require-hashes --no-deps --only-binary=:all: -r scripts/workbench-scoring/gte-mac/coreml-graph-requirements.txt`.

## Build on the Mac Neo

Follow the identity, disk and lane rules in [AGENTS.md](../../../AGENTS.md) and
the macOS build guide. Compare `id -u` with `stat -f %u /dev/console` before
each batch. Keep one Cargo owner, and clean its target after every batch.

1. Prepare an empty owned destination. Run the provisioner once without
   inputs so that it writes `owner.json`. Then copy the verified offline
   archives into `downloads/`: the CPU destination's files, plus
   `coremltools.zip` and `psimd.zip`. The provisioner checks each file
   against its lock.
2. Build and aggregate with two jobs:

   ```sh
   python3 -B -I scripts/provision-static-onnx-runtime.py --provider coreml \
     --destination "$ort" --build --parallel 2 --cmake "$cmake" --ninja "$ninja" \
     --patch /usr/bin/patch --cc /usr/bin/cc --cxx /usr/bin/c++ \
     --environment-file "$lane/evidence/static-environment-coreml.json"
   ```

3. Build the runtime through the verified environment, exactly as for the CPU
   runtime: `static-runtime-environment.py --environment-file` followed by
   `build-service-runtime.py --profile release`.
4. Package the runtime with `scripts/package-native.py`, then
   `scripts/workbench-scoring/gte-mac/package-unsigned.py dmg` and `portable`.

## Check GPU scoring and the CPU fallback

- `AIRK.app/Contents/MacOS/airksvc --verify-workbench-scoring-runtime` is the
  unchanged CPU packaging gate.
- `--verify-workbench-scoring-gpu` prints diagnostic evidence. It shows the
  shipped admission result, each bucket session's load time and resident
  growth, the 30-pair panel against FP32 on Core ML and INT8 CPU, and the
  pinned timing plan. `--static-widths`, `--units all`, `--dynamic`,
  `--graph` and `--cpu-threads` select diagnostic-only variants. `--verbose`
  prints ORT's Core ML partitioning to stderr. Core ML writes its own messages
  to stdout, so read the JSON document that starts with `{"catalog_sha256"`.
  It never gates packaging. `--dynamic` with the rewritten graph aborts the
  process.
- `scripts/workbench-scoring/gte-mac/check-private-journey.py --expect-route metal`
  requires Metal with vendor `apple` and no fallback reason. It then turns
  `workbench.scoring.gpu` off through the owner settings channel, and
  requires scored search on CPU with `disabled_by_setting`.

## Results

Recorded in the [Workbench ledger](ledger.md) under "Core ML gte scoring on
the Mac Neo".
