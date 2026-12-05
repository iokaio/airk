# Built-in Workbench scoring

Search reranking and screen-context selection use the same configurable,
CPU-only resident gte scorer. Both switches start on. The status read shows
verification and the active route. Verified means the installed files used at
load matched the signed build's length and SHA-256 pins. Ranking can vary with
the query, passages and model.

The running service image locates the model directory. Windows and Linux
packages put `models/` beside `service/`. The macOS bundle places it under
`Contents/Resources/`. The service refuses redirected paths, opens regular
single-linked files through the held directory, and supplies the authenticated
graph bytes directly to ORT. Missing or mismatched files yield a typed fallback
to the ordinary result.

One resident session scores at most four pairs of up to 512 tokens each.
The pinned tokenizer reads query then passage and adds the publisher's special
tokens. AIRK overrides the tokenizer's embedded 8,000-position padding.
An over-budget pair refuses the attempt. ORT receives one unpadded pair at a
time within its capped allocator. One read may wait for the active scorer.
The original read deadline, cancellation, and settings or scope changes fence
delivery. A finite scalar logit ranks each pair and a sigmoid provides the
display score. Ordinary positions break ties.

The private native smoke is ignored by default. To run it, set
`AIRK_TEST_GTE_PAYLOAD` to the staged five-file model directory and run the
named service test with the static ORT build inputs and `local-inference`.
Use `AIRK_TEST_GTE_TOKENIZER` for the independent retrieval witness.
[Catalog and staging](../../../../../scripts/workbench-scoring/gte-catalog-review.md)
