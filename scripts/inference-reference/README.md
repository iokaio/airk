# Frozen CPU inference reference

This directory reproduces the Windows CPU outputs captured at `239da52e9def5407b79b49013605315c5365441a`. Use the frozen files as expected values for the engine migration. The reference run selected one native service test, filtered out 1,175 and used the approved model/asset owners. The Rust observer adds no product command. [Inputs and output hashes](../../fixtures/inference-reference/provenance.json)

## Read the fixture

`minilm-inputs.json` contains ordered IDs, text, input category and source. The excerpts come from the named lines of AIRK's Apache-2.0 source at the reference commit. Other rows are original synthetic text. `minilm.f32le` is a headerless array of 218 rows by 384 columns, IEEE 754 binary32 little endian. Row zero corresponds to `m001`. Repeated vectors can occur when different inputs normalize or truncate to the same token sequence.

`gte-inputs.json` retains queries, original passage order, source IDs and existing relevance labels. `gte-scores.json` stores native logits in input order plus public sigmoid scores in descending rank order. The one-based `ordinary_rank` points back into the input group. `gte-precision-controls.json` retains the 30 source scalars from each of the earlier Windows INT8, Darwin arm64 INT8 and publisher-model FP32 panel witnesses. Their source paths and byte hashes are in the provenance file. Only the Windows scores were newly executed in this capture. Package B reads `scores_in_panel_order` directly from the byte-for-byte copy of the baseline publisher FP32 oracle. [Frozen FP32 oracle](../../fixtures/inference-reference/gte-panel-fp32.json)

Run the standard-library reader from the repository root. It checks byte identities, dimensions, finite unit vectors, exact independent Windows logits, public scores and all three reference orders.

```console
python -B scripts/inference-reference/verify.py fixtures/inference-reference
```

## Reproduce the capture on Windows

Use the [checked Windows execution procedure](../../CONTRIBUTING.md#checked-windows-execution) with the verified human and an isolated worktree. Keep at least 150 GiB free on C and 200 GiB on D after all reservations. The retained CPU archive, toolchain, graph and tokenizer hashes are in the provenance file. Reproduce against the original source revision, with this directory overlaid from the fixture commit. Use a private Cargo target and private child temporary directory. Never point the lease or model paths at a running installation.

1. Set the five verified static runtime environment values from the original CPU-only provisioner's receipt. Verify the archive hash. Set `AIRK_BUNDLED_MODEL_DIR` to the provisioned MiniLM parent, `AIRK_TEST_MODEL_DIR` to its `minilm-l6-v2-fp16-v1` child, and `AIRK_TEST_GTE_PAYLOAD` to a verified directory containing exactly the five entries in the baseline gte catalog. The service checks file contents before use.
2. Set `AIRK_CAPTURE_INPUT`, `AIRK_CAPTURE_OUT` and `AIRK_CAPTURE_LEASE` to separate, fresh, approved directories. Create the two input files with `python -B scripts/inference-reference/panels.py <input-directory>` or use a verified read-only copy of the frozen inputs. The output writer uses exclusive creation. After a partial write, use a fresh output directory.
3. In the disposable source checkout, concatenate the exact baseline bytes of `crates/airk-service/src/service_runtime/workbench_scoring/model.rs`, one LF byte and this directory's `capture.rs`. Build the service library test from that projection. Before and after the build, verify the original module and observer digests against the provenance. Restore the exact baseline module bytes after the build. The sole addition is a cfg-gated, ignored observer test. It opens the real service lease, calls the service-owned MiniLM path and invokes the production gte resident, compiler and presentation paths.
4. Set `CARGO_TARGET_DIR`, `CARGO_INCREMENTAL=1`, `CARGO_PROFILE_TEST_DEBUG=0`, `CARGO_BUILD_JOBS=6`, and set both `TEMP` and `TMP` to the verified child directory. Build with the pinned Rust toolchain. Read the executable from the Cargo JSON `compiler-artifact` for the `airk_service` library test. Audit generated outputs and verify its owner before running it.

```console
cargo test --offline --locked -j 6 -p airk-service --features gte-model-tests --lib --no-run --timings --message-format=json-render-diagnostics
<test-executable> --ignored --exact service_runtime::workbench_scoring::model::capture_migration_reference --nocapture
```

5. Require exactly one passing test. Compare the two freshly written files against the receipt. The original capture used one MiniLM lane, one gte session with four intra-op threads and the static CPU-only runtime. Comparing a different host or compiler uses the tolerances in the migration plan. Keep the old expectations immutable. [Acceptance criteria](../../docs/campaigns/workbench-v2/onnx-removal-plan.md#acceptance-and-qualification)
