# Built-in Workbench scorer verification

The service binary embeds the five-file gte catalog at compile time.
`airksvc --verify-workbench-scoring-runtime` reports its SHA-256, publisher
revision and CPU backend without opening a model session. Packaging uses
this read to bind the staged files to the signed service.

The native smoke opens a private copy of the complete model payload through
the resident model owner. It checks the frozen token IDs, masks, independent
INT8 logits, FP32 rankings, cold and warm deadlines and Windows working set.
[Catalog pins](../../../../scripts/workbench-scoring/gte-catalog.json) ·
[Scorer tests and custody](../service_runtime/workbench_scoring/README.md)
