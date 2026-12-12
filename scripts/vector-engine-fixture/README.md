# Predecessor vector publication fixture

The capture program links to the kernel and store at `3f2d6dbd814d48147d91854c80a62ad8b05a7469`. It copies `sample.md` into a fresh private source directory and indexes it through the native kernel twice. One publication uses collection-local model objects. The other uses the service's installed shared set. Both use the predecessor's actual MiniLM tokenizer, computation and vector writer.

Build the pinned predecessor kernel with its authenticated static CPU inputs, its pinned toolchain and Cargo JSON output. Link `capture.rs` against the rlibs and native search paths in that output. Run the capture with three arguments in order: a fresh output path under the private fixture root, the verified predecessor MiniLM directory and this directory's `sample.md`. The output contains private model copies and machine-bound registrations. Retain only the reviewed index evidence and fixture provenance for redistribution. The generator prints each indexed revision, vector count, pipeline digest and model identity.

Build and capture in a private, empty destination. Use the historical build environment documented at the pinned revision for the static native library. The target, captured model copies and compiler log belong outside the reviewed fixture.

```text
cargo build --manifest-path PREDECESSOR/Cargo.toml --offline --locked --timings -p airk-kernel --features airk-kernel/test-support --message-format=json-render-diagnostics > BUILD.jsonl
python -B scripts/vector-engine-fixture/build_capture.py PREDECESSOR BUILD.jsonl CAPTURE_EXE
CAPTURE_EXE FRESH_PRIVATE_RUN VERIFIED_MODEL_DIRECTORY scripts/vector-engine-fixture/sample.md
python -B scripts/vector-engine-fixture/freeze.py FRESH_PRIVATE_RUN EMPTY_REVIEW_DIRECTORY
```

The freezer reads SQLite in immutable mode after checking for an empty write-ahead log. It verifies the file list, SQLite integrity, model manifest, pipeline digest, vector dimensions and committed row count. The retained publications keep their original absolute root, random incarnation and shared runtime owner. A new run produces a new registration and publication identity. Use the checked-in capture as the oracle.
