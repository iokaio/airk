# Workbench read semantic cases

cases-v1.json states independent expectations for the Core read draft.
The native test uses synthetic scope and availability observations and the
retained 1D events and records. review-v1.json covers disclosure changes,
cursor bindings, expiry, redaction and complete result envelopes. The
native tests can emit evaluated cases for review.
See the [read contract](../../../src/workbench_records/READ_CONTRACT.md).

Run the focused vectors from the repository root.

```powershell
cargo nextest run --offline --profile ci -p airk-core --no-default-features --test workbench_read_vectors --locked --timings -E 'test(workbench_read_)'
```

Set AIRK_WORKBENCH_READ_CASES_OUTPUT to an absolute file path to emit the
evaluated cases. Set AIRK_WORKBENCH_READ_REVIEW_OUTPUT to emit the
evaluated result envelopes. Set AIRK_WORKBENCH_READ_SCHEMA_OUTPUT to emit the native
schema instead of comparing it with the retained schema. The declaration
renderer uses the checked-in schema in packages/contracts-gen.

```powershell
python scripts/dev/contract_types.py workbench_reads --write
```
