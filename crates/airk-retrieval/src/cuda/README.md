# Native CUDA runtime for embeddings

This code sits behind the `gpu-cuda` embedding feature, which no 1.9 build enables.

This module owns the installed CUDA provider and driver, adapter and device
custody, native allocation accounting, and transfer completion for MiniLM
embeddings. Admission authenticates the same-build provider files and runtime
manifest carried by the native package. The MiniLM adapter checks its exact
model, graph, runtime, adapter and driver fingerprints before running work.

Runtime descriptors contain the provider closure and build provenance. Empty
fit and requirement rosters maintain the runtime descriptor envelope while
rejecting retired model qualifications.

Workbench scoring uses the same native loader, service lease, mapping census
and capacity claims with its own pinned model. The approved descriptor pins
the shipped AIRK provider pair and the NVIDIA dependencies. Windows checks
the provider signatures and resolves the exact NVIDIA files in protected
machine locations. Linux rejects loader interposition settings, verifies each
ELF input and reconciles the actual mappings. The dependency rows cover file
sizes, hashes, imports and preload order.

On Linux the descriptor's NVIDIA rows are held only from
`/usr/local/cuda-12.8/targets/x86_64-linux/lib` and `/usr/lib/x86_64-linux-gnu`.
Host libraries (glibc, libstdc++, `libcuda.so.1` and the WSL and PTX JIT
companions) are a SONAME allow-list. They are admitted by trusted root-owned
location and SONAME, following DT_NEEDED from the payload and the driver, so
driver and OS updates keep the route. An absent prerequisite raises
`PrerequisiteMissing`. Different bytes, size, SONAME or imports raise
`PrerequisiteMismatch`. `linux_cuda_provenance --product` emits the
descriptor from the actual ELF images (see
`docs/campaigns/workbench-v2/linux-cuda-release-runbook.md`).

With debug assertions and the I4 fixture feature, the native Windows and
Linux loaders can hold one explicitly selected developer directory. Each
library in that directory must match an NVIDIA row in the compiled approved
descriptor before the same mapping checks run. Release builds use the
machine location policy.
