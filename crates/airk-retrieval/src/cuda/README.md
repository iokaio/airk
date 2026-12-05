# Native CUDA runtime for embeddings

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

With debug assertions and the I4 fixture feature, the native Windows and
Linux loaders can hold one explicitly selected developer directory. Each
library in that directory must match an NVIDIA row in the compiled approved
descriptor before the same mapping checks run. Release builds use the
machine location policy.
