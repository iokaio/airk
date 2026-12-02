# Workbench packet vectors

cases-v1.json contains independently specified UTF-8 attachment strings,
expected byte counts for blocked pins, SHA-256 values and omission rows.
The thread-controlled race captures one draft, replaces the live draft,
then verifies the captured preview, bytes extracted at a simulated host
release boundary, and receipt. It also verifies stale-preview refusal
and the next revision. The data is synthetic.

Run from the repository root. The optional environment variables deliver
native schema and semantic case output. Clear them for the drift check.

```powershell
cargo clippy -p airk-core --no-default-features --test workbench_packet_vectors --locked --timings -- -D warnings
$env:AIRK_WORKBENCH_PACKET_SCHEMA_OUTPUT = 'packages/contracts-gen/workbench_packet.schema.json'
$env:AIRK_WORKBENCH_PACKET_CASES_OUTPUT = 'temp/wb-1b-semantic-cases.json'
cargo nextest run --profile ci -p airk-core --no-default-features --test workbench_packet_vectors --locked --timings -E 'test(workbench_packet_)'
Remove-Item Env:AIRK_WORKBENCH_PACKET_SCHEMA_OUTPUT, Env:AIRK_WORKBENCH_PACKET_CASES_OUTPUT
python scripts/dev/contract_types.py workbench_packet --write
cargo nextest run --profile ci -p airk-core --no-default-features --test workbench_packet_vectors --locked --timings -E 'test(workbench_packet_schema)'
python scripts/dev/contract_types.py workbench_packet --check
```

The repository checker verifies the generated TypeScript against this
Core schema. The native schema test checks the schema against the Rust
types.
