# Built-in Workbench scoring

Search reranking and screen-context selection use the same configurable
gte scorer. Both switches start on. The status read shows model verification
and the active route. Verified means all five installed files matched the
signed build's length and SHA-256 pins at load. Relevance can vary with the
query, passages and model.

The running service image locates the model directory. Windows and Linux
installers put `models/` beside `service/`, while portable archives put it beside
`runtime/`. The macOS bundle places it under
`Contents/Resources/`. The service refuses redirected paths, opens regular
single-linked files through the held directory, and supplies the authenticated
graph bytes directly to ORT. Missing or mismatched files yield a typed fallback
to the ordinary result.

Scoring runs on CPU on every platform (decision 86). It uses the publisher
INT8 graph and a capped ORT allocator. There is no GPU route.

A request offers up to eight candidates. The service scores them in
ordinary rank order, each pair alone at its natural width. AIRK's pair
compiler builds `[CLS] query [SEP] passage [SEP]` with the pinned
publisher's special tokens and never pads. A pair over 512 tokens is
shortened for scoring only: the query keeps its first 256 tokens and the
passage keeps the leading tokens that fit. The result names each item
scored this way and keeps its full text.

One read may wait for the active scorer. The read deadline, cancellation
and settings or scope changes fence delivery. At the deadline the service
stops the pair in flight and returns the scored prefix; with no finished
pair it returns `timed_out`. A finite scalar logit ranks each pair and a
sigmoid provides the display score. Ordinary positions break ties.

The thread policy comes from the logical processor count and the service
resource preset: at most half of the processors (a quarter under
Responsive), at most eight threads, split across two sessions from four
threads up. On a Threadripper PRO 5975WX, eight 512-token pairs took a
median 1,239 ms with two sessions of four threads, and 1,867 ms with two
sessions of two threads when limited to 4 cores. Peak working set was
549 MiB. `airksvc --verify-workbench-scoring-threads` times chosen
policies and checks each against the INT8 witness. See the
[scoring contract](../../../../../docs/campaigns/workbench-v2/scoring-contract.md#cpu-only-scoring-in-19-decision-86).

The required native model lane enables `gte-model-tests`. Set
`AIRK_TEST_GTE_PAYLOAD` to the verified five-file model directory and run
the service and retrieval tests with the static ORT build inputs.
The tokenizer and inference witnesses fail if the model directory is absent.
[Catalog and staging](../../../../../scripts/workbench-scoring/gte-catalog-review.md)
