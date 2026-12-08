<!-- SPDX-License-Identifier: Apache-2.0 -->
# Decision 76 proposal · Protected Workbench CUDA packaging

> **Superseded on 7 December 2026.** [Decision 86](decisions.md) made 1.9 scoring CPU-only and removed gte CUDA scoring from the build and the product. This document is kept as history; the source it describes is in Git at `88b73ac99`.

The first installer and portable candidate uses CPU on every platform and includes both gte graphs. This proposal covers the later Windows and Linux CUDA candidate. It needs one Rust-owned closure descriptor per target and approved library set.

## Closure and package contents

| Input | Evidence | Package placement |
| --- | --- | --- |
| AIRK-built ORT providers | Windows Authenticode publisher, identity EKU and timestamp, then exact length, SHA-256 and PE imports. Linux same-build ELF identity, SONAME, length, SHA-256 and dependencies. | `onnxruntime_providers_{shared,cuda}.dll` or `libonnxruntime_providers_{shared,cuda}.so` beside `airksvc`. |
| Native descriptor seal | Target, ORT revision, verified static build receipt and complete, dependency-ordered closure. The seal includes the descriptor's pinned public provenance record. | `airk-cuda-runtime.json` and the public provenance member beside the provider images. Both are covered by the payload inventory. |
| NVIDIA CUDA and cuDNN | Exact length, SHA-256, native imports and dependency order, including libraries the provider opens at runtime. | Machine prerequisites. The projection marks these rows as external. |
| OS libraries and NVIDIA driver | Existing protected loader's system dependency and driver policy. | System prerequisites. |

Installers use `service/` for these files. Windows and Linux portable archives use `runtime/`. The static ORT core remains linked into the service. Standard payload notices carry the applicable attribution.

## Producer and approval

A build-only Rust entry point shares the protected loader's parsers and dependency rules. It consumes authenticated same-build archive and provider receipts and an exact set of staged providers and approved machine prerequisites. On Windows the C10 process signs fresh provider copies from the verified sealed build before the producer inspects them. The retained signing receipts bind the original and final bytes. Linux binds the exact two provider ELFs to its native static-core and build receipts.

The producer opens and retains the source file handles while reading metadata and hashing. It refuses path aliases, duplicate names, substituted bytes, unexpected imports and incomplete closures. It emits the descriptor, its public provenance and a projection of the exact shipped bytes, together with the private receipt binding their digests to the verified static build. The projection is descriptive. The approved descriptor digest and static build digest enter Cargo only through the existing pinned-input verification boundary. Windows uses `AIRK_APPROVED_CUDA_MANIFEST_SHA256` and `AIRK_STATIC_CUDA_BUILD_SHA256`. Linux uses `AIRK_APPROVED_LINUX_CUDA_MANIFEST_SHA256` and `AIRK_STATIC_LINUX_CUDA_BUILD_SHA256`. Python reopens the approved inputs and copies the Rust-emitted roster into signing and package staging.

At runtime the protected loader checks the installed provider bytes and the approved machine copies before loading them from validated locations. It uses neither the working directory nor ambient library search paths. A distinct prerequisite version needs its own verified closure. If admission fails, Workbench uses the built-in INT8 CPU route and reports the actual route and typed refusal. MiniLM keeps its existing loader contract and its separate feature.

## Release evidence

The first producer batch must record the static core, both provider images, the emitted descriptor and the signed inventory. Test input substitution, unsigned Windows providers, missing or mismatched prerequisites, omitted imports, incorrect dependency order and attempts to ship an external row. Inspect each installer and archive for the exact native projection. On CUDA hosts, qualify the packaged FP16 route with the pinned placement and memory rules. On hosts without the approved prerequisites, verify INT8 scoring and CPU status from the same package.
