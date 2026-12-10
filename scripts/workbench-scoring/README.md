# Workbench scoring inputs

The service embeds the classifier, tokenizer, configuration and notices from
the authenticated build cache. The converter prepares the pinned FP16
checkpoint. [Catalog and provenance](gte-catalog-review.md) · [Build inputs](../indexing-plan/README.md)

The native qualification command scores the frozen panel and checks every
raw logit, public score and three-passage ranking. Its production copy of
the publisher score list omits capture metadata. The native test compares
every value against the frozen publisher file. The paired tokenizer witness
preserves the reference token IDs and attention masks. [Frozen inputs and controls](../../fixtures/inference-reference/) · [Native qualification](../../crates/airk-service/src/scoring_qualification/README.md)

On Windows, run the measurement script with the path to a private service
binary and a new output directory. Each requested thread count starts a
separate diagnostic process and produces one JSON receipt.

```powershell
pwsh -File scripts/workbench-scoring/measure-threads.ps1 -Service target/release-local/airksvc.exe -Out artifacts/gte-timing -Threads 4
```
