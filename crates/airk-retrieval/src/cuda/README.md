# Native CUDA runtime for embeddings

This module owns the installed CUDA provider and driver, adapter and device
custody, native allocation accounting, and transfer completion for MiniLM
embeddings. Admission authenticates the same-build provider files and runtime
manifest carried by the native package. The MiniLM adapter checks its exact
model, graph, runtime, adapter and driver fingerprints before running work.

Runtime descriptors contain the provider closure and build provenance. Empty
fit and requirement rosters maintain the runtime descriptor envelope while
rejecting retired model qualifications. Workbench scoring uses its own owner
and its own pinned model files.
