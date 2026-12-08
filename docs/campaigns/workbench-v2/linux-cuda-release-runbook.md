<!-- SPDX-License-Identifier: Apache-2.0 -->
# Linux CUDA release build runbook

> **Superseded on 7 December 2026.** [Decision 86](decisions.md) made 1.9 scoring CPU-only and removed gte CUDA scoring from the build and the product. This document is kept as history; the source it describes is in Git at `88b73ac99`.

This runbook builds the Linux x86_64 Workbench candidate with gte CUDA scoring under [decision 76](decisions.md). It produces the installer and the portable archive. AIRK ships its own ONNX Runtime provider images (`libonnxruntime_providers_shared.so` and `libonnxruntime_providers_cuda.so`), the Rust-emitted `airk-cuda-runtime.json` descriptor, `airk-linux-cuda-build-provenance.json` and the original notices. NVIDIA CUDA and cuDNN are user-installed prerequisites and never enter an AIRK artifact. The first build was on 6 December 2026, in the WSL2 `Ubuntu` distribution on the reference workstation.

## Host and identity

- Use the registered WSL distribution `Ubuntu` (Ubuntu 24.04), as the logged-in human `tyler` (UID 1000). The `Ubuntu-24.04` distribution fails the identity preflight; do not use it. Never use `sudo` for build outputs.
- Before starting WSL, check the VHD and swap locations. The `Ubuntu` VHD is `C:\Users\tdotn\AppData\Local\Packages\CanonicalGroupLimited.Ubuntu_79rhkp1fndgsc\LocalState\ext4.vhdx` on C:. `%USERPROFILE%\.wslconfig` sets 96 GB of memory, 16 processors and a 16 GB swap file in the user's Temp folder on C:. Keep C: above its 150 GiB floor. On 6 December 2026, the VHD was 87.6 GB with 1,209 GiB free on C:.
- Only one Cargo owner per host and target. The build root is `/home/tyler/airk-builds/wb-gpu-linux-cuda`. It has its own Cargo target `target/`, and the build-dir layout puts test binaries under `target/debug/build/<crate>/<hash>/out/`.
- On a shared workstation, keep Ninja and Cargo at 12 jobs and use `nice`.

## Inputs

These are reused from the 5 December Linux gte preparation in `/home/tyler/airk-builds/wb-gte-linux`. Verify them against their receipts before use.

| Input | Location | Identity |
| --- | --- | --- |
| Static ORT source and dependency archives | `toolchains/ort-static-cpu` (`--baseline`) | ORT 1.30.0 `f2c39fe2f838cf35ce7da92824f5a5e3ee6e88a7`, archive `1b4ec55fa26ee8fe622ea256894dfe9381bdfa99d41489994a1961720f556c48` |
| NVIDIA redistributable archives, CUTLASS, cuDNN frontend | `cuda-downloads` (`--archives`) | `scripts/workbench-scoring/linux-provider-lock.json` |
| GCC 13 sysroot, CMake 3.31.6, Ninja 1.12.1, Rust 1.100.1, Node 24.15.0 | `toolchains/` | `toolchains/airk-build-tools-r2/tools/tool-receipt.json` |
| gte payload | `inputs/models` (`AIRK_GTE_MODEL_CACHE`) | INT8 `ecc6a0ae…179d`, FP16 `18acede2…8d7b` |
| MiniLM payload | `inputs/local-vector-model` (`AIRK_BUNDLED_MODEL_DIR`) | pinned by the native build |

Copy `scripts/workbench-scoring/linux_user_compiler.sh` to `<root>/wrappers/cc` and `<root>/wrappers/c++` (LF line endings, mode 0700). Source `scripts/workbench-scoring/linux_cuda_env.sh <toolchains> <core-output> <model-parent> <target> <root>/wrappers` for every Cargo step.

## Steps

All commands run in the guest, from the repository checkout, with `/usr/bin/python3.12 -B`. `$A` stands for `--baseline … --archives … --output <root>/core-r1 --cmake … --ninja … --sysroot … --wrappers <toolchains>/compiler-wrappers`.

1. **Configure** a fresh output: `scripts/workbench-scoring/provision_linux.py configure $A`.
2. **Static core:** `provision_linux.py core --jobs 12 $A`. This patches the ORT source for the protected Linux loader through `linux_core_projection.py`, builds the static components and aggregates `aggregate/libonnxruntime.a`. It then checks the four exports. It took 519 s at 12 jobs. Receipt: `static-core.json`.
3. **Widen and build the providers:** `provision_linux.py widen $A`, `provision_linux.py build --jobs 12 $A`, then `provision_linux.py seal $A`. The widen step reconfigures the same graph with CUDA architectures `86-real;86-virtual` (SM 86 machine code plus compute_86 PTX). It also limits the provider's cuDNN and cuFFT loaders to images that are already mapped. The provider build took 1,644 s at 12 jobs. The sealed pair is in `provider-pair/`, recorded in `sealed-providers.json`.
4. **Product descriptor:** build the producer with `cargo build --locked -p airk-retrieval --features gpu-cuda,test-support --example linux_cuda_provenance`. Copy the binary to a private directory, because the producer requires a single hard link. Then run `scripts/workbench-scoring/linux_cuda_product.py --core <root>/core-r1 --archives <cuda-downloads> --baseline <ort-static-cpu> --producer <copy> --output <root>/product-r1`. The Rust producer inspects the 18 ELF images. These are the two providers, plus the 16 NVIDIA libraries from the build's vendor tree, which are byte-identical to NVIDIA's apt packages. It emits the descriptor and provenance. The script stages the providers, descriptor, provenance and original notices, and writes `projection.json` and `execution.json`. No NVIDIA library is staged.
5. **Runtime pair:** `scripts/build-admin-assets.py` (with Node on PATH), then run `scripts/build-service-runtime.py --profile release --destination <root>/runtime-r1 --admin-inventory artifacts/admin/admin-assets.json` with the six CUDA pins: `--cuda-environment` `static-core.json`, `--cuda-projection` `projection.json` and `--cuda-native-execution-receipt` `execution.json`, each with its SHA-256, plus `--cuda-verification-seconds 600`. The builder compiles `airk-cli/gpu-cuda,airk-cli/gte-cuda` against the static core. It passes the descriptor and static-core digests to Cargo as `AIRK_APPROVED_LINUX_CUDA_MANIFEST_SHA256` and `AIRK_STATIC_LINUX_CUDA_BUILD_SHA256`.
6. **Packages:** `scripts/package-native.py`, then `scripts/package-standalone-linux.py` (installer) and `scripts/package-portable.py` (portable `tar.gz`), each with the same six CUDA pins. See the package receipts in the [Workbench ledger](ledger.md).

## Validation

- Linux unit tests for the loader and descriptor: `cargo test --locked -p airk-retrieval --features gpu-cuda,test-support --lib --no-run`. Then run the built test binary with a clean environment, for example `env -i HOME=$HOME PATH=/usr/bin:/bin <binary> cuda::`. `cargo test` exports `LD_LIBRARY_PATH`, and the loader's interposition check refuses it by design.
- Python: `python3 -B -m unittest scripts.tests.test_linux_cuda_package scripts.tests.test_service_runtime_build`.
- CPU fallback: run the packaged service on a host without the prerequisites. `airk scoring status` reports the CPU route with `fallback_reason` `prerequisite_missing`.
- GPU: install the prerequisites (next section). From an extracted installer, run `env -i HOME=$HOME PATH=/usr/bin:/bin payload/service/airksvc --verify-workbench-scoring-runtime --gpu`, then repeat with `--timing`. With `--timing` it also reports warm batch latency and the 30-pair panel against the FP32 reference. On 6 December 2026 (A6000, WSL2) the result was:
  - FP16 logit 3.26367 against 3.26584, with 960 GPU nodes and 9 CPU shape helpers;
  - p50 of 34 to 44 ms against 1,176 to 1,294 ms on INT8 CPU for four pairs;
  - all 10 panel groups in FP32 order, with maximum error 0.0089.
- Service: `./install.sh --silent --no-login-startup --no-cli-alias` with private `--program-dir`, `--data-dir`, `--state-dir`, `--cache-dir` and `--logs-dir`. Then `airk scoring status` shows `gpu_warming`, then the CPU route, then `NVIDIA CUDA` within about 5 s. Remove the test service with `airk service uninstall --yes --purge-indexes`.
## User prerequisites (Help)

- Ubuntu 24.04 x86_64, or Ubuntu 24.04 in WSL2. The NVIDIA driver must support CUDA 12.8 (version 570 or newer). In WSL2, use the Windows driver.
- The GPU needs compute capability 8.6 or newer. SM 86 runs native code; newer GPUs JIT the compute_86 PTX. Older GPUs fall back with `device_unavailable`.
- Install from NVIDIA's `ubuntu2404` repository (`cuda-keyring_1.1-1_all.deb`): `cuda-cudart-12-8=12.8.90-1 libcublas-12-8=12.8.4.1-1 libcufft-12-8=11.3.3.83-1 libcurand-12-8=10.3.9.90-1 cuda-nvrtc-12-8=12.8.93-1 libnvjitlink-12-8=12.8.93-1 libcudnn9-cuda-12=9.10.2.21-1`. These packages install CUDA in `/usr/local/cuda-12.8/targets/x86_64-linux/lib` and cuDNN in `/usr/lib/x86_64-linux-gnu`. On 6 December 2026, all 20 extracted libraries matched the redistributable tarballs byte for byte.
- The loader admits CUDA and cuDNN only from those two root-owned folders and only with the descriptor's SHA-256. It admits glibc, libstdc++ and `libcuda.so.1` by trusted root-owned location and SONAME, so a driver or OS update does not break the route. Any `LD_` variable disables the GPU route.
- The `workbench.scoring.gpu` setting (default on) turns the route off (`disabled_by_setting`).
