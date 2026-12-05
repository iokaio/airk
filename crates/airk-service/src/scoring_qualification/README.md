# Built-in Workbench scorer verification

The packaged service embeds the six-file gte catalog. Run
`airksvc --verify-workbench-scoring-runtime` from either signed layout.
The service resolves the model beside its executable directory on Windows
and Linux, and under Contents/Resources in the macOS bundle. It checks
each file's exact length and SHA-256 fingerprint.

The command evaluates one frozen query and passage through the production
INT8 tokenizer and CPU session. Its JSON includes the catalog identity,
route, observed and expected logits, tolerance result, and peak resident
bytes. A missing file, invalid fingerprint, numerical mismatch, memory
overrun or elapsed deadline causes a nonzero exit code.

Use `--verify-workbench-scoring-runtime --gpu` for the explicit CUDA gate.
It requires the user libraries and the built-in FP16 graph, checks the
same frozen text against the independent FP16 logit and reports observed
provider placement. An unavailable GPU or unverified placement returns
a nonzero exit code.

The feature-enabled native model lane covers the complete panel of tokens,
masks, independent INT8 logits, FP32 rankings and cold and warm deadlines.
[Catalog pins](../../../../scripts/workbench-scoring/gte-catalog.json) ·
[Scorer tests and custody](../service_runtime/workbench_scoring/README.md)
