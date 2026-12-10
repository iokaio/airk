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

The v1 transfer file pins the typed refusal. The single-index v3 bundle
and `transfer-cases-v3.json` pin the required empty omissions array and
the manifest digest under the v3 domain, computed with Python SHA-256
from the published framing and the hand-specified item bytes.

The Decision 82 transfer fixtures use fixed portable identity inputs from
`transfer-cases-v1.json`. The v2 bundle retains a Saved Query using the
legacy `/1` envelope. The complete v3 bundle pins a mixed-index
disposition and trail event, a legacy item, and a colliding evidence ID
and path. The partial v3 bundle pins the omitted bodies and one retained
locator. The byte counts and SHA-256 values were computed from the
hand-specified compact objects with .NET SHA-256 and the published
big-endian framing, independently of the Rust encoder.

`trail-event-v6.jsonl` retains four decision 88 rows: a modified file with
line counts, a sensitive addition, a modification whose before hash is
withheld as `changed_before_hashed`, and a partial coverage row. Their
framed SHA-256 digests were computed with .NET from the fixture bytes and
are pinned in `tests/workbench_workspace_change_vectors.rs`.

From the repository root, run the Rust contract vectors with

```console
cargo nextest run --profile ci -p airk-core --no-default-features --test workbench_record_contract_vectors --locked --timings -E 'test(workbench_record_contract_vectors)'
```

Set `AIRK_WORKBENCH_EMIT_CASES` to any value and pass `--no-capture` to
print the native semantic cases to stdout. Redirect only the emitted JSON
to an approved path when a consumer needs a file. The vectors are synthetic
and provide contract evidence only.
