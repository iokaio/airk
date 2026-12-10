# Built-in gte reranker

Decision 74 selected `Alibaba-NLP/gte-reranker-modernbert-base` at revision `f7481e6055501a30fb19d090657df9ec1f79ab2c`. The service embeds the 299,225,378-byte FP16 checkpoint with its tokenizer and configuration. Candle widens the weights to FP32 at load. The native package includes the publisher’s license and attribution. The [scoring catalog](../../../scripts/workbench-scoring/gte-catalog.json) pins their sizes and SHA-256 digests. Indexing and scoring run on the CPU on every platform.

MiniLM builds the semantic index. The gte cross-encoder scores query and passage pairs already selected by retrieval. It returns a finite logit per pair. Ties retain ordinary position. The original text, locations and provenance remain available when the model input is shortened. Search and Screen context report partial coverage if the time limit interrupts scoring. The [scoring contract](scoring-contract.md) records the token limits, independent rank witnesses and ordinary-order behavior.

[Workbench decisions](decisions.md)
