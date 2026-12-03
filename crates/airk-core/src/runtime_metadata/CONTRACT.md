# Split runtime metadata (C7)

Owner: `airk-core::runtime_metadata`. This pure Rust owner consumes the existing
C7 `airk-runtime.json`. Decision 44 gives the renamed executable layout
its own value in the existing `schema` field. No field is added.
The original `fixtures/split/receipts/pair_metadata_3.json` remains available
for predecessor evidence. The current independent cases are in
`fixtures/split/receipts/pair_metadata_4.json`. Python artifact validators remain consumers,
checked against Rust-emitted `runtime_metadata_cases.json` semantic cases.

`SplitRuntimeMetadata` requires exactly `schema`, `version`, `os`, `arch`,
`airk_sha256`, `airkctl_sha256`, `i1_protocol`, `i2_contract` and
`admin_inventory_sha256`. Unknown, duplicate or missing fields refuse.
The current schema is 4. The product version is three canonical unsigned
decimal components. Supported
targets are Windows/Linux/macOS x86_64 and macOS aarch64. Both interfaces are
integers 1–65535. Service, CLI and Admin inventory digests use the Core canonical
lowercase SHA-256 type, and service/CLI identities must differ.

Interface fields are declared artifact identities, not proof that the current
client implements those interface versions. Capability/admission consumers
retain their own version checks. `validate_target` compares an explicitly
supplied approved version and host target; Core reads neither environment nor
filesystem and performs no signature, ownership or execution checks.

The bounded decoder/encoder accepts at most 4096 bytes. Canonical encoding is
compact UTF-8 JSON in declaration order with no trailing newline. Packaging may
indent the file; native maintenance identity uses canonical full metadata.
Schema 1/2 remain owned by Host and keep their exact old serialization and
maintenance digest domain. No new persisted state, wire envelope or digest
domain is introduced here.

The sealed C7 install manifest, `airk-install.json`, uses schema 2 for
this layout. Its complete inventory binds the pair receipt and both paths.
Schema 1 identifies the predecessor manifest.

Schema 4 fixes the service path to `airksvc.exe` on Windows, `airksvc` on
Linux and `AIRK.app/Contents/MacOS/airksvc` on macOS. The client paths are
`airk.exe`, `airk` and `AIRK.app/Contents/MacOS/airk` respectively. The
existing `airk_sha256` field still binds the service and `airkctl_sha256`
still binds the client. Host verifies the actual sibling executable bytes
and the admitted manifest before using either role.

Schema 3 describes the predecessor layout. Its service is `airk` and its
client is `airkctl` with platform-appropriate suffixes and bundle placement.
Current runtime admission requires schema 4. Decision 44 reserves older
records for existing predecessor detection and the clean-break uninstall.
Keep predecessor fixture bytes and digest interpretation.

Focused tests: `cargo nextest run --profile ci -p airk-core --no-default-features --lib --locked --timings -E 'test(runtime_metadata::tests::)'`.
Generate the semantic fixture explicitly with
`AIRK_WRITE_RUNTIME_METADATA_CASES=1` and the single test
`runtime_metadata_independent_c7_cases_and_emitted_semantics`, then rerun with
that variable absent to check drift. Each selection must be nonzero. Existing
C7 fixture outcomes remain independently specified rather than generated from
the new Rust implementation.
