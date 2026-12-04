# Workbench scoring service

The service observes supported hardware without starting inference. On
Windows, the resident offers eligible profiles from its build-pinned scoring
manifest. The build script embeds the manifest bytes, their length and their
SHA-256. Verified means the acquired model matches this build's pinned
fingerprints. Provision and import require the authenticated owner channel, the
current settings revision and the selected digest.

The owner keeps one cancellable acquisition in flight. The private
workbench-scoring-v1 directory separates profiles by their SHA-256. The
owner publishes verified logical assets and then a private readiness record.
Each part uses the immutable AIRK Hugging Face source first. A transport
failure may try the pinned GitHub Release source under the original part
deadline. A content length or digest mismatch refuses the acquisition.
Status exposes the fallback source and typed failures. Explicit recovery
checks durable assets and removes interrupted staging. Removal clears
readiness before deleting the exact profile assets. Ordinary retrieval
remains available while the model is absent.

For a manual test, copy the intact INT-54 export directory to the test
machine. Use the CUDA export for a CUDA offer and the WebGPU export for a
WebGPU offer. Read `airk scoring status` on that machine, then run
`airk scoring import --expected-revision <revision> --profile-sha256 <offer> <directory>`
with the reported values. If the export has no compiler file, the service
reconstructs the exact compiler from the pinned tokenizer and verifies it
against the embedded profile. The graph, weights, tokenizer and notice must
match that same profile. A subsequent status reports the result under
`acquisition`.

Human Search keeps the scoped base result and uses the same selected profile
that status offers. A verified cache and live Search/GPU policy admit the
one native model session. Acquisition takes the same lane before altering
those assets. Scope revocation fences delivery, and shutdown joins native
work before releasing its pins. The Search envelope carries scored positions
or the typed reason for ordinary retrieval, including insufficient host
memory. Consumers retain both original passage text and the original order.

The ignored Windows service smoke selector uses one statically linked
native provider and one pinned local export per private test process. It
checks the compiler tensors against the frozen independent witness, exercises
cold and warm scoring, and records the selected provider and its kernel
assignments. The D3D12 test uses the private NVIDIA force selector and the smoke observer matches process allocations to the physical NVIDIA adapter.
[Build and smoke inputs](../../../../../scripts/workbench-scoring/README.md)

## Pair compiler and downloads

Retrieval owns the fixed Workbench query-and-passage prompt and the 1,024-token
tensors emitted by the pinned tokenizer. The source text is quoted before
tokenization and has no template authority. The exact compiler asset retains
its reviewed format marker, field order and bytes. The independent reference
fixture checks every token, mask and position through frozen tensor digests.

Core owns the immutable model asset URLs, lengths and SHA-256 digests. The
service verifies each response's exact Content-Length and streamed bytes. It
enforces the original shared redirect and time budgets across a source
fallback. Acquisition verifies the whole asset before publishing it.
