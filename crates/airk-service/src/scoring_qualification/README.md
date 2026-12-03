# Workbench scoring qualification

`verify_staged` checks the signed proof against a staged native package.
`verify_installed` adds the operating system's running-image check. Both take
a runtime root, a package binding and catalog from the native owner. They
hold the verified files through admission. Callers recheck custody when
reading the returned proof.

The verifier uses the exact public-good Sigstore root already pinned by
VSIX bootstrap. The verifier checksum-checks the embedded root before use.
It uses no network, system trust store or helper process. The Windows build
can use the assembly objects distributed with the locked AWS-LC dependency
when NASM is unavailable.

Tests inject a separate synthetic root into private verifier code. To
regenerate the fixtures, run `python -B fixtures/generate.py fixtures` from
this directory with Python's `cryptography` installed. Regeneration uses
ephemeral keys and retains only public certificates, signatures and proofs.
It needs no network. Tests consume the checked-in fixture bytes.

## Downloaded Windows proof

With the exact reviewed Authenticode-signed pair staged as `airksvc.exe` and
`airk.exe`, put the downloaded proof and bundle in the runtime root's
`proofs/` directory. Pass that root in `AIRK_SCORING_VERIFY_RUNTIME`. Pass
the release producer's independently recorded package binding and exact
catalog byte paths in `AIRK_SCORING_VERIFY_BINDING` and
`AIRK_SCORING_VERIFY_CATALOG`. Use the producer's binding to check the
download against the candidate selected for admission.

Run the ignored Windows `verify_downloaded_windows_qualification` test to
exercise the native staged verifier against the embedded root. Running-image
admission is a separate installed-service check.

## Windows staging handoff

The staging workflow splits product build, hosted Authenticode signing,
native qualification and hosted proof signing. The Windows build adapter
must stage a production scoring runtime at the requested runtime directory
for the existing CI transfer verifier. The qualification adapter consumes
the final signed runtime and the hosted signing receipt digest. It verifies
the exact Windows image and runtime custody before running the reviewed
native qualification suite. Keep private inputs and raw evidence on that host.

The qualification job transfers the compact admission descriptor, catalog,
Windows evidence and two export receipts. The admitted files and SHA-256
are the inputs to the native scoring qualification producer. The same run
and attempt must supply the source-bound pair, evidence and proof. The
proof job checks producer output before requesting a Sigstore signature.

## Windows qualification producer

The build-only example reads the exact output of the existing hosted Windows
pair signer and independently admitted native qualification evidence. The
workflow supplies the independently observed raw SHA-256 of admission.json.
The hosted signing lane independently supplies the signing and final build
receipt digests. Release review independently supplies the catalog and release
lock digests. The producer checks those digests against the bytes it consumes.
The Authenticode assertions come from the existing Windows signing owner and
are bound by this digest and the signed pair receipt. The hosted producer
checks the bound files and signer-policy fields and does not substitute its
own platform trust check during assembly.

```text
cargo run --locked -p airk-service --example scoring_qualification -- --signed-dir SIGNED --evidence-dir EVIDENCE --admission-sha256 DIGEST --signing-sha256 SIGNING_DIGEST --build-sha256 BUILD_DIGEST --catalog-sha256 CATALOG_DIGEST --release-lock-sha256 LOCK_DIGEST --source-commit COMMIT --source-tree TREE --run-id RUN --run-attempt ATTEMPT --output RUNNER_TEMP/airk-scoring-qualification/proofs/scoring-qualification.json
```

Use absolute directories. SIGNED contains signing.json from
`ci-windows-sign.py record --pair` and its unchanged runtime/ folder. The
producer checks airk-build.json, airk-runtime.json, airk-install.json and
both final images at the names owned by C7 metadata. It validates byte
lengths and raw SHA-256 from held file handles. The workflow creates the
output parent. The producer creates the output file exclusively, after
validating all receipts.

EVIDENCE contains the native qualification inputs and independently reviewed release-lock.json.

| Input | Purpose |
| --- | --- |
| admission.json | `airk.workbench.scoring-admission/1` with `schema`, `release_tag`, `source_commit`, `source_tree`, `target` and `files`. The files object has exactly seven keys. They are signing.json, runtime/airk-build.json, runtime/airk-install.json, catalog.json, windows-evidence.json, export-cuda.json and export-d3d12.json. Each value has `bytes` and lowercase raw `sha256`. |
| catalog.json | The package-target `airk.workbench.scoring-catalog/1` for the exact signed candidate, including all offered rows. |
| windows-evidence.json | The reviewed same-attempt `airk.workbench.windows-scoring-evidence/1`. The Rust schema is in [producer/evidence.rs](producer/evidence.rs). It binds the exact final image lengths and hashes, signing, build and catalog digests, frozen suite and reference pins, independently reviewed compact evidence, and a row per catalog profile in the same order. |
| export-cuda.json and export-d3d12.json | The unmodified W8 and W4 exporter receipts for the frozen INT-54 graph closures. The producer checks their checkpoint sources, frozen graph outputs, source implementations and matching catalog asset pins. The profile exporter digest is the raw SHA-256 of the compact typed exporter roster in receipt order with fields file, bytes and sha256. Each frozen exported file matches a complete logical asset. The validated catalog provides the ordered part pins, and every part source must belong to the immutable AIRK Hugging Face repository first, followed by the exact AIRK GitHub release tag. |

The lock uses airk.workbench.scoring-release-lock/1 and requires
release_qualification=true. The Rust ReleaseLock declaration owns the schema.
It binds Windows target, release version and source, the catalog, build source
digest, the checked-in static ORT lock and the sealed Windows provider build
receipt digest from the C7 static_ort receipt. The two unused supplement
and recovery digest fields are null. The build receipt
also binds the approved scoring-runtime.json and its aggregate link closure. The lock pins both raw export receipts, the
frozen suite, publisher reference, review, native tolerances and comparison
policy. The catalog digest binds every allowed ordered part. The producer
refuses a shared release URL with conflicting pins. Local graph filenames
live in profile-specific directories.

Repository results are ordered ServiceWire, askthefiles, munarium. The
measurements are ppm for proportions and thousandths for first useful ranks.
CUDA and WebGPU use the same ordinary controls. Head-to-head deltas are
case-weighted, with division truncated toward zero. The signed row includes
its disposition, comparison metrics and thresholds for WebGPU, and the
measured discrete or shared-memory class. Shared-memory certification
requires the adapter's available shared system budget, system RAM headroom
and a remaining 2 GiB margin.
Aggregate deltas use each repository's case count as its weight. CUDA
requires improving Search and Screen context. WebGPU permits equality on the
ordinary floor; its two head-to-head comparisons and the frozen limits also
record any reference gap. Each target row requires native prompt, tensor and
ranking parity plus the actual live resource and behavior observations.
The CUDA row includes its pinned FP16 publisher parity reference as well as
the record for the exact exported model. A forced D3D12 smoke on an NVIDIA
adapter is an input for validating that export. It cannot supply the
separately offered Intel or other adapter fit. The evidence producer owns
the independently frozen cases, raw results and review; the build-only
example checks the compact reviewed input closure. It does not run
inference or produce those observations.

A successful example writes the unsigned canonical Rust proof. The workflow
adds its own detached Sigstore attestation. A staged package check cannot
authorize a live offer. The installed verifier checks the running image and
can resolve an authenticated profile only for an exact observed adapter and
driver under the current backend policy. Production acquisition and
presentation still need the actual resident scorer, installer wiring and
reviewed workbench evidence.

## Windows resident qualification entry

The Windows candidate feature registers --workbench-scoring-qualification in
the native service executable. The command takes --signed-dir, --input-dir,
--scratch-dir, --output, --signing-sha256, --build-sha256, --catalog-sha256,
--release-lock-sha256, --source-commit, --source-tree, --run-id and
--run-attempt. The output basename is windows-evidence.json. The Python
wrapper generates admission.json after reading a successful service receipt.

Native admission holds the present Windows image and the paired client.
It checks their reported release identities and offline Authenticode trust.
It also holds and hashes the installed provider closure and the independently
pinned review inputs. The copied catalog must match the catalog bytes
compiled into the current image.

The input codec in producer/quality.rs defines the bounded case and reference
records. It reads frozen-suite.json, publisher-fp16-reference.json and
frozen-tolerances.json from the independently pinned input directory. Provide
each profile's complete logical asset roster, including model.onnx, under
assets/<profile_sha256>/ in that same directory. The service holds those
files and verifies them against the compiled catalog before loading.
The suite covers Search and Screen context cases for ServiceWire, askthefiles
and munarium, with at least one case at each profile's maximum candidate
count. The FP16 ranking must cover the exact frozen candidates. Ordinary
and reference context selections must preserve required passages within the
frozen byte budget.

The command runs the exact graph in the held service process. It records
prompt and tensor hashes, no/yes logits, provider assignment, cold latency,
warm p95 latency and sampled dedicated, shared and host memory. The quality
receipt contains per-case results and both WebGPU reference comparisons.
Each comparison uses the pinned policy. A shortfall against the W8 or FP16
reference can produce a noted gap. Each scoring use must still preserve
required passages and avoid aggregate regression against ordinary retrieval.
The installed foreground/control and in-flight cancellation observations
remain required for a final windows-evidence.json.

For local development, the ignored
measure_dual_provider_qwen_in_resident_test_image unit test requires both
workbench-scoring-windows and workbench-scoring-smoke and the sealed
dual-provider runtime. Pass the verified retained export directories in
AIRK_WB_DUAL_EXPORT_CUDA and AIRK_WB_DUAL_EXPORT_D3D12 and an empty owned
directory in AIRK_WB_DUAL_SCRATCH. For a separate diagnostic against an
already sealed single-provider archive, set AIRK_WB_DEVELOPMENT_ARM to cuda
or d3d12. Leave it unset for the dual-provider run. Set
AIRK_WB_DEVELOPMENT_MODE to smoke for a separate two-candidate diagnostic.
The default still exercises the full eight-candidate maximum, and the
receipt records which workload ran. The forced D3D12 route and private
receipts cannot supply release qualification.
