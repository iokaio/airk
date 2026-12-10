# Built-in Workbench scoring

Search reranking and screen-context selection share a resident gte classifier.
Both settings default on. The service verifies the five embedded files
against the build catalog before parsing the weights, configuration or
tokenizer. The verified status records that check. [Catalog](../../../../../scripts/workbench-scoring/gte-catalog.json)

The first lane reserves 1,280 MiB for FP16 storage, FP32 weights and scratch.
A second lane adds 256 MiB and shares the classifier and tokenizer. Admission
checks the service limit and observed free memory, including 256 MiB of OS
headroom. If two lanes cannot fit, the owner tries one. Unknown or insufficient
headroom yields `insufficient_host_memory`. The service's `model_failed`
log record gives the required host bytes (`host`), requested service bytes
(`charge`), service limit, reserved bytes and last observed available bytes.
An unknown observation is marked `unknown`. The model holds the reservation
through synchronous compute and teardown.

The compiler offers up to ten pairs at their natural width. It limits
queries to 16,384 bytes and 256 tokens, and takes a UTF-8-safe passage prefix
of at most 8,192 bytes. The pair includes three special tokens and at most
512 tokens in total. The request has 6 seconds when every compiled pair is
at most 256 tokens, or 12 seconds when any is longer. Results disclose
shortened queries and passages.

The CPU backbone checks cancellation between attention and feed-forward
operations. On deadline, the service may deliver the completed prefix in
ordinary rank order. A settings change fences the old result. A replacement
waits for the active worker to settle. The scoring head mean-pools real
tokens, applies its dense layer, exact GELU, normalization and biased
classifier. Search sorts raw logits, breaks ties by ordinary rank and applies
a sigmoid once to produce each display score.

Both models use the service's process-wide Candle CPU pool. A change to its
thread budget takes effect at service restart. [Native qualification](../../scoring_qualification/README.md)
