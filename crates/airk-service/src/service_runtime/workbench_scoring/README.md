# Built-in Workbench scoring

Search reranking and screen-context selection use the same configurable
gte scorer. Both switches start on. The status read shows model verification
and the active route. Verified means all six installed files matched the
signed build's length and SHA-256 pins at load. Relevance can vary with the
query, passages and model.

The running service image locates the model directory. Windows and Linux
installers put `models/` beside `service/`, while portable archives put it beside
`runtime/`. The macOS bundle places it under
`Contents/Resources/`. The service refuses redirected paths, opens regular
single-linked files through the held directory, and supplies the authenticated
graph bytes directly to ORT. Missing or mismatched files yield a typed fallback
to the ordinary result.

CPU runs the publisher INT8 graph, one unpadded pair at a time. It scores
up to four pairs of at most 512 tokens each using a capped ORT allocator.
The optional Windows and Linux CUDA route uses the publisher FP16 graph and
scores up to eight pairs of 512 tokens. Before admitting CUDA the service
requires its 2 GiB arena plus 512 MiB of free device headroom and the exact reviewed profile. It
allows up to nine shape helpers on CPU and requires CUDA placement for
model math. A provider, placement or memory refusal sends the attempt to
the CPU graph within the same deadline. The owner reports the refusal
and the actual active route.

The four-thread INT8 spike on a Threadripper PRO 5975WX measured
warm p50 and p95 of 489 and 509 ms for four 256-token pairs, and 1,088
and 1,197 ms for four 512-token pairs. Peak working set was 414 and
752 MiB respectively. The A6000 FP16 spike measured 37.0 and 38.1 ms
for eight 512-token pairs and about 1.3 GiB of additional device
memory. The CUDA placement check uses the measured 969-node graph
and allows only Concat, Equal, Gather, Unsqueeze and Where on CPU.

On Windows and Linux, the CUDA route requires CUDA 12.8 and cuDNN 9
installed with NVIDIA's installers in protected system locations. AIRK
authenticates the exact dependency versions and the signed ORT provider
modules beside the service. Other configurations use the CPU route.
On Windows the pins are CUDA 12.8.1 and cuDNN 9.10.2.21 for CUDA 12, a
compute capability of 8.6 or newer and a driver for CUDA 12.8. The route
is on unless `workbench.scoring.gpu` is off, and status reports the typed
`fallback_reason` when CPU carries scoring. The scorer creates the ORT
environment through AIRK's owner before any session, so protected CUDA
admission finds it. See the
[scoring contract](../../../../../docs/Workbench-v2/scoring-contract.md).
The package carries the AIRK provider modules and the model files.
On Apple silicon with macOS 15 or later, the Core ML route runs the
placement-rewritten FP16 graph in static buckets of 32 to 512 tokens.
A request never compiles one: a request whose bucket is closed scores on
the resident INT8 CPU session while the bucket opens in the background, and
later requests use it. The route must match four frozen FP32 panel pairs
within 0.05 at
admission. Both GPU routes share one owner: the `workbench.scoring.gpu`
setting, the background warm-up (`gpu_warming`), the status fields and
the typed `fallback_reason`. See the
[Core ML route](../../../../../docs/Workbench-v2/scoring-contract.md#core-ml-route-on-apple-silicon).
[NVIDIA cuDNN installation](https://docs.nvidia.com/cudnn/latest/installation/)

AIRK's pair compiler reads query then passage and adds the pinned
publisher's special tokens. It overrides the tokenizer's embedded
8,000-position padding. An over-budget pair refuses the attempt. CUDA
right-pads to the longest pair in the batch. One read may wait for the
active scorer. The read deadline, cancellation and settings or scope
changes fence delivery. A finite scalar logit ranks each pair and a
sigmoid provides the display score. Ordinary positions break ties, and
the result identifies the scored prefix.

The required native model lane enables `gte-model-tests`. Set
`AIRK_TEST_GTE_PAYLOAD` to the verified six-file model directory and run
the service and retrieval tests with the static ORT build inputs.
The tokenizer and inference witnesses fail if the model directory is absent.
[Catalog and staging](../../../../../scripts/workbench-scoring/gte-catalog-review.md)
