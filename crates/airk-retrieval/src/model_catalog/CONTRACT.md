# Predecessor MiniLM catalog

Retrieval retains the schema 3 manifest for the predecessor profile
`minilm-l6-v2-candle-fp16-v1`. The manifest identifies the publisher revision and the SHA-256
digests of the checkpoint, configuration, tokenizer and Apache license.
The retained policy tests check the manifest and its asset bindings. The
catalog has no runtime inspection command or CPU profile selection.

Current indexing and search use the lexical engine. The service reports
the presence of saved model material when it opens an affected collection.
An explicit purge owns removal. See the [index contract](../../../airk-store/src/index/CONTRACT.md)
and the [rebuild procedure](../../../airk-kernel/src/current/indexing/CONTRACT.md).
