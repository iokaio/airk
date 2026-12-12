# Workbench lifecycle semantic cases

The [airk Cargo test](../../../../crates/airkctl/tests/workbench_lifecycle_cases.rs)
owns and emits `cases.json`. The retained file pins the
[lifecycle contract](../../../../crates/airkctl/src/workbench/CONTRACT.md)
and the [I2 Workbench contract](../../../../crates/airkctl/src/contract/CONTRACT.md#workbench-lifecycle).

- `frames` holds the exact private owner I2 examples.
- `agent_frames` holds the exact v1 coordinator envelopes, argv and stdin
  for all six commands and the exact stdout reply for an authority refusal.
The nested start packet is a test placeholder for
  the separately owned 1B payload.
- `refusals` lists the closed lifecycle refusal codes and retryability.
- `cases` holds synthetic steps and independently chosen outcomes.
  Friendly labels such as `page_a` stand for distinct identities and do not
  appear in production frames. The privacy vector requires positive private
  witnesses and zero sentinel appearances in every public or log sink.

The test validates JSON, checks fixture references, and compares fresh
emission against the retained artifact. It exercises the contract examples.
The future host and its actual transports must still run the same acceptance
cases, including capture of the real public and log sinks.

Run from the repository root with the pinned toolchain, the worktree's
checked Cargo target, and the checked Windows execution procedure. To
regenerate, preflight the exact retained output and set
`AIRK_WRITE_WORKBENCH_LIFECYCLE_CASES=1` for this invocation only. Audit the
new file and repeat without that variable to verify it.

```powershell
cargo nextest run --profile ci -p airkctl --test workbench_lifecycle_cases --locked --offline --timings --target-dir target -E 'test(=workbench_lifecycle_semantic_cases)'
```

The output uses the test-fixture schema `airk.i2.workbench-lifecycle-cases/1`.
It introduces no persisted runtime format.

## Native admission claim

`native-admission-claim.json` pins the adopted payload, I2 request, I3
projection, and single-use refusal scenarios. The native Windows tests run
the private I2 process path. The I3 projection describes the 1E handoff.

Use the same checked procedure and write switch with the selector
`test(=workbench_native_admission_claim_vectors)` to regenerate this file.
Preflight and audit this JSON as the output.

`agent_permissions.json` records the six Windows factory choices and the saved and draft Codex choices. The native `agent_profile_permission_semantic_cases` test emits complete reviews from isolated settings. The browser and editor consume the same cases. Regenerate with `AIRK_WRITE_PERMISSION_CASES=1` on the native test.
