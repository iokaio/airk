# Native MiniLM catalog

Retrieval owns the `minilm-l6-v2-candle-fp16-v1` profile. The schema 3 manifest
binds the publisher revision and the SHA-256 of the checkpoint, configuration,
tokenizer and Apache license. Host builds read the approved cache offline.
The service authenticates these bytes before loading the encoder.

The native compute owner widens learned weights to FP32 on the CPU at open.
Concurrent lanes share one immutable six-layer BERT encoder. Each forward handles
one text. Admission reserves 384 MiB for the first lane and 96 MiB for each
additional lane. The remote facade requests the same service operations and can
inspect model metadata without loading a checkpoint.

Index and query use the same UTF-8 prefix of at most 16,384 bytes. A blank prefix
returns no vector. The tokenizer reserves room for special tokens, truncates on
the right to 256 tokens, applies the template once, and pads to the first fitting
width among 32, 64, 128 and 256. Pooling sums unmasked tokens in f64, including
special tokens, normalizes in f64 and casts all 384 components to f32.

The embedding descriptor authenticates the manifest, tokenizer, preprocessing,
pooling, normalization and the versioned CPU implementation for the platform.
Its identity is the published pipeline digest. Core owns the engine marker and
persisted model-object set. Service workers accept only the selected catalog
under their native compute lease. Metadata-only readiness checks verify the
complete asset roster, lengths and hashes before reporting an active model.

The fidelity test compares every row against the frozen Windows reference.
The separate multi-lane and reload case compares vectors bit for bit and checks
that results retain their input order. The reference files and their verifier
are in [fixtures/inference-reference](../../../../fixtures/inference-reference).
