# Shared embedding runtime

> **Archived page.** It describes AIRK 1.4 to 1.9, whose models 1.10 removed. For AIRK 1.10, read [search execution](../../../product/interfaces/search-execution.md).

The service embeds MiniLM and gte and runs both on the CPU with Candle 0.11.1. The native CLI uses the service for inference. An index published by a previous vector engine requires a reindex from Management before it can serve searches.

See the [resource contract](../../../architecture/service/service-resources.md) for memory and thread allocation, the [vector regeneration contract](service-vector-regeneration.md) for index upgrades, and the [archived protocol 1 contract](https://github.com/iokaio/airk/blob/239da52e9def5407b79b49013605315c5365441a/docs/architecture/service/service-embedding.md) for the former helper process.
