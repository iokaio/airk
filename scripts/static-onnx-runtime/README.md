# Static ONNX Runtime projection

[CONTRACT.md](CONTRACT.md) governs source projection and archive verification.
`cpu-discovery-probe.cc` links the verified monolithic ORT archive directly. It
checks the runtime version, available providers, discovered hardware, and real
ONNX inference through the default CPU provider.

Compile the probe as C++20 against the projected source's
`include/onnxruntime/core/session` directory and link its aggregate archive.
Use the same target toolchain and native library dependencies as the archive.
Pass the catalog-verified MiniLM `model.onnx` and gte `model_int8.onnx` paths to
the executable. Supply four whitespace-separated groups on standard input:
the width and reference logit, then the input IDs and attention mask, all for
one row in the [frozen gte panel](../workbench-scoring/gte-panel-tensors.json).
The corresponding logit is in the [independent CPU witness](../workbench-scoring/gte-panel-int8.json).

The probe reports the CPU provider and device, MiniLM output shape and pooled
norm, and gte logit and reference. A mismatched device, model output or
reference exits nonzero. Keep the executable, linker map and logs with the
native build receipts. Inspect the Windows PE import table and the Linux
common archive and linked symbols separately.
