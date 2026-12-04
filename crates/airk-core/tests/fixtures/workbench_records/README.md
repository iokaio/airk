# Workbench record contract fixtures

These invented payloads pin the exact fields and digest inputs for the
[Core contracts](../../../src/workbench_records/CONTRACT.md). Each JSONL
line is one payload. The delimiter LF is outside the digest. The conversation JSONL has both admitted capture levels. The separate
semantic fixture lists literal interpretation and refusal expectations.

`recipes-v1.jsonl` retains a Saved Query and a Reusable Read Plan.
`recipe-cases-v1.json` specifies exact refusal codes for record and bundle
mutations and expected archive outcomes. Run those cases through
`cargo nextest run --profile ci -p airk-core -p airk-store --no-default-features --locked --timings -E 'test(recipe_)'`.

`case-witness-v2.jsonl` is the proposed foreground-run witness vector.
It uses synthetic build, fixture and output digests and the UTF-8 literals
`BLUE HARBOR` and `AMBER LANTERN`. Its expected framed envelope digest is
`b98f1e23cec7da7394b0314fca6769923623facf1b5f7dee2113951d064a79dc`.
The vector pins encoding and digest inputs before a writer is implemented.

From the repository root, run the Rust contract vectors with

```console
cargo nextest run --profile ci -p airk-core --no-default-features --test workbench_record_contract_vectors --locked --timings -E 'test(workbench_record_contract_vectors)'
```

Set `AIRK_WORKBENCH_EMIT_CASES` to any value and pass `--no-capture` to
print the native semantic cases to stdout. Redirect only the emitted JSON
to an approved path when a consumer needs a file. The vectors are synthetic
and provide contract evidence only.
