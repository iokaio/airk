# CPU inference dependency review, 10 December 2026

The Windows package build used the 32 new registry identities listed in [the source inventory](candle-cpu-2026-12-10.json). Each compressed archive matched its Cargo.lock SHA-256. All 922 archived files matched the extracted sources used by the compiler. The inventory records the upstream URL, license, build-script and proc-macro entry points and a digest over the sorted file hashes for each package.

Run the inventory comparison from the workspace root with `python -I -B supply-chain/reviews/candle_cpu_inventory.py <cargo-home> <new-file.json>`. The script reads the lock at revision `3f2d6dbd8` to identify additions. The CPU build uses Candle 0.11.1 from revision `59f8e903ca80a32ea7f8514b39748fc979e69e82` and byteorder 1.5.0. These versions meet the 26 November publication cutoff.

## Inputs and execution

The host verifies both weight blobs against compile-time length and SHA-256 before the safetensors reader processes the index. AIRK widens the learned weights to FP32 on CPU and constructs the model from named tensors. The reviewed MiniLM input contains one additional I64 position buffer. The loader uses borrowed bytes and leaves Candle's mmap, pickle, network and accelerator APIs outside this path.

| Dependencies | Scope of review |
| --- | --- |
| candle-core, candle-nn, candle-transformers, safetensors | Tensor storage, dtype conversion, BertModel and ModernBert construction, slice loader and CPU execution. Each model receives the catalog's authenticated bytes. |
| gemm, gemm-common, gemm-f32, gemm-f64, gemm-f16, gemm-c32, gemm-c64, pulp, raw-cpuid, pulp-wasm-simd-flag, float8 | CPU dispatch, feature detection, packed buffers, SIMD arithmetic and precision formats. Platform intrinsics and unsafe pointer operations are concentrated in this group. |
| allocator-api2, dyn-stack, reborrow, memmap2 | Allocation, aligned scratch, scoped reference reuse and optional mapped storage. |
| parking_lot, parking_lot_core, lock_api, num_cpus, sysctl, hermit-abi, redox_syscall | Shared CPU workers and platform-specific CPU and synchronization primitives including bindings on unfiltered targets. |
| dyn-stack-macros, enum-as-inner, seq-macro | Compile-time token generation for scratch storage, enum accessors and repeated kernel code. |
| serde_plain, fancy-regex, byteorder | Configuration scalar parsing, the transformer's regex dependency and endian decoding. The tokenizer retains its independently pinned regex backend. |

The two build scripts are `pulp/build.rs`, which generates masked CPU instructions under Cargo's output directory, and `parking_lot_core/build.rs`, which emits target sanitizer configuration. The source inventory includes the three proc macros and the license and notice files from every archive. The Candle packages use the Apache-2.0 option. The core archive contains the Apache text. The nn and transformers crates come from the same upstream tree and omit a standalone copy. The wasm SIMD flag belongs to the MIT-licensed pulp workspace. The other archives include their license texts. The distribution notice generator must include the applicable upstream text for packages that omit a copy.

## Vet and feature scope

The locked, all-feature, unfiltered cargo-vet check covered 429 third-party versions. It classified 41 as fully vetted, one as partially vetted and 387 as covered by exceptions. Google's pinned import covers byteorder 1.5.0. Each of the other 31 additions has an exact-version exception and an individual rationale in [config.toml](../config.toml). The exceptions require review by 10 March 2027 or before any version or feature change. These record the limits of this package review. Independent acceptance remains with the campaign reviewer. Cargo-vet pruned unused imports using the existing three pinned audit sources.

`cargo tree -e features` for the service's local-inference feature resolved all three Candle crates at 0.11.1 and tokenizers 0.23.2 with fancy-regex on Windows x64, macOS x64 and arm64, and Linux x64. The four trees excluded onig, the C++ tokenizer feature, CUDA, cuDNN, Metal, MKL, Accelerate and flash attention. The four airkctl dependency trees contained no Candle, gemm, safetensors or tokenizers runtime.

The Windows 218-vector comparison exercised the linked MiniLM path. The minimum cosine was 0.999999999998 on row m161. It ran alongside reload, multi-lane equality and bounded-input checks. This measurement covers the Windows CPU build.

Fresh cargo-audit 0.22.2 used RustSec revision `b6bd079d7ce4e1ea314929f0f34728f9a4bef488`. It returned zero vulnerabilities and the existing unmaintained advisories for paste 1.0.15 and ttf-parser 0.25.1. Cargo-deny 0.20.2 returned zero errors for advisories, bans, licenses and sources, with 19 duplicate-version warnings and one manifest license warning for tree-sitter-graphql. The existing paste exception describes only tokenizers. The resolved inverse tree now includes gemm, its numerical kernels and pulp using the same compile-time proc macro. The maintainer should review this expanded use before integration.
