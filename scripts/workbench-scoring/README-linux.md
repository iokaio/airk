# Linux Workbench scoring

Not used by AIRK 1.9 (decision 86, CPU-only scoring); kept as a record.

## Linux CUDA provider build

`provision_linux.py` builds ORT's Linux x86-64 CUDA provider and shared
provider from the same commit as the pinned static core. The recipe targets
SM 86 and uses the authenticated CUDA 12.8.1 toolchain and cuDNN 9.10.2.21.
The CUDA archives, CUTLASS and cuDNN frontend belong in a private, verified
input directory. See `linux-provider-lock.json` for the exact versions,
source digests, compiler digests and flags.

Prepare the static ORT source with its maintained provisioner first. On
Linux, run the following for `configure`, `sample`, `build` and `seal` with the
same paths. Use a fresh case directory under a checked output parent and
review the sample before starting the complete build.

```sh
python3 -B scripts/workbench-scoring/provision_linux.py "$STAGE" \
  --baseline "$VERIFIED_ORT_INPUTS" --archives "$PRIVATE_CUDA_ARCHIVES" \
  --output "$PRIVATE_PROVIDER_BUILD" --cmake "$CMAKE" --ninja "$NINJA" \
  --sysroot "$VERIFIED_UBUNTU_SYSROOT" --wrappers "$OWNED_COMPILER_DIRECTORY"
```

Configure records the CMake cache and Ninja graph. The sample builds the
shared provider and one real CUDA kernel object. The complete build checks
the ELF architecture, SONAME, provider export and dynamic dependencies.
Sealing links the provider again from the verified compiled objects and
omits the CUDA static support archives CMake adds by default.
The two ORT images in `provider-pair/` and their hashes are recorded in
`sealed-providers.json`.
Review them against the lock before staging. CUDA and cuDNN files are
private build and test inputs. The product consumes the reviewed ORT
provider pair and resolves the vendor libraries on the target host.

For the CUDA-capable native pair, the `core` stage builds the static ORT
archive from the same CUDA-enabled CMake graph. It records the verified
archive inputs and linker environment in `static-core.json`. It uses the
canonical GNU archive assembly and checks for the ORT C API export.

Run `core` in a fresh output that has only been through `configure`, with
`--jobs` set to the worker count the shared host allows (at most 16).
Before compiling, `linux_core_projection.py` patches the extracted source
for the protected Linux loader in `crates/airk-retrieval/src/cuda/linux.rs`.
It applies the reviewed final-placement, initialized-public-API and
final-graph collector patches from `scripts/cuda-static-runtime/`, rewrites
their export guards for Linux x86-64, limits the POSIX Env's provider
`dlopen` to images that are already mapped, and adds the sealed-memfd
bootstrap in `ort_bootstrap_linux.inc`. The original, patch and projected
digests are pinned and written to `core-projection.json`. The aggregate
must export `OrtGetApiBase`, `airk_ort_bootstrap_linux_cuda_v1`,
`airk_ort_collect_final_placement_v1` and
`airk_ort_collect_final_graph_metadata_v1`. A provider rebuild also uses
`project_provider`, which limits the provider's cuDNN and cuFFT loaders to
libraries the protected loader has already mapped.

After `core`, run `widen` once. It reconfigures the same graph for the lock's
CUDA architectures (`86-real;86-virtual`) and applies `project_provider`.
Then run `build` and `seal`, so that the providers and the static core come
from one graph. `linux_cuda_product.py` turns that output into the shipped
product projection. The [Linux CUDA runbook](../../docs/campaigns/workbench-v2/linux-cuda-release-runbook.md)
gives the full order, inputs and timings.

## Linux gte model probe

`linux_gte_probe.c` runs the frozen token IDs and attention masks with the
ONNX Runtime C API. Build it on Linux with GCC 13 and the headers and
`libonnxruntime.so` from Microsoft's 1.30.0 CUDA 12 distribution. For a
system compiler, use `cc -std=gnu17 -O2 -Wall -Wextra -Werror -I"$ORT_DIR"
scripts/workbench-scoring/linux_gte_probe.c -L"$ORT_DIR" -lonnxruntime
-o "$PROBE"`. The runtime directory must resolve the library's
`libonnxruntime.so.1` SONAME.

Run `python3 -B scripts/workbench-scoring/linux_gte_probe.py CASE --binary
"$PROBE" --inputs "$INPUTS" --output "$RECEIPTS" --ort-dir "$ORT_DIR"
--cuda-dir "$CUDA_LIB_DIR"`. Use `cpu`, `cuda`, then `compare` after both
routes have produced their receipts. The inputs are the spike's frozen
`panel.tsv`, `tensors-natural/` and `models/model_{int8,fp16}.onnx`. Verify
their SHA-256 fingerprints before use. Run in an existing private output
directory owned by the current Linux user. The runner retains raw logs,
CUDA placement, timings, device memory samples and panel-order parity.

The CPU timings cover four-pair natural-width batches. CUDA timings cover
eight-pair natural-width and separately generated 8×512 batches. The CUDA
profile rejects placements beyond nine CPU shape helpers and runs separately
from the warm timed samples. Device readings are device-wide. This model
probe uses Microsoft's shared ORT distribution. Test the AIRK static runtime
and installer separately with the native service smoke.

For an extracted Ubuntu GCC 13 and glibc sysroot, copy
`linux_user_compiler.sh` as two executable files named `cc` and `c++` in
a private compiler directory. Set `AIRK_LINUX_SYSROOT` to the verified
sysroot and use the compiler paths explicitly with the native ORT build
owners. The sysroot needs `lib` and `lib64` entries resolving to its
verified glibc libraries and ELF interpreter. Set the compiler's loader
path to the sysroot's `usr/lib/x86_64-linux-gnu` if GCC's dependencies
are available only there.
