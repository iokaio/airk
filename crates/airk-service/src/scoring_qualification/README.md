# Built-in Workbench scorer verification

The packaged service embeds the five-file gte catalog. Run
`airksvc --verify-workbench-scoring-runtime` from either signed layout.
The service resolves the model beside its executable directory on Windows
and Linux, and under Contents/Resources in the macOS bundle. It checks
each file's exact length and SHA-256 fingerprint.

The command evaluates one frozen query and passage through the production
INT8 tokenizer and CPU session. Its JSON includes the catalog identity,
route, observed and expected logits, tolerance result, and peak resident
bytes. A missing file, invalid fingerprint, numerical mismatch, memory
overrun or elapsed deadline causes a nonzero exit code.

`--verify-workbench-scoring-threads` is a diagnostic. It times eight-pair
requests under the thread policies named with `--policies` (for example
`1x4,2x2`, sessions by threads) and checks every session against the INT8
witness. It never gates packaging. Decision 86 removed the `--gpu` gate.

The feature-enabled native model lane covers the complete panel of tokens,
masks, independent INT8 logits, FP32 rankings and cold and warm deadlines.
[Catalog pins](../../../../scripts/workbench-scoring/gte-catalog.json) ·
[Scorer tests and custody](../service_runtime/workbench_scoring/README.md)
