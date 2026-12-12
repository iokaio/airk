# Revision bindings

Storyboard revision strings are scenario labels. Cite the SHA-256 of the fixture bytes. A label alone does not identify a revision.

The label `b83e219` means this pair:

- `workspace/manuscript/src/docx_writer.rs` `77aad80427721d934676f35a3ee462c00f56bd7de2f3edfcc2e61218cd6c04a4`
- `workspace/qa-exports/out/manuscript-old.docx` `541470147b69dcea0b4b904720d597339805c2b03f9e81abbf7bf7b735e31677`

The label `c41d7a0` means this pair:

- `workspace/manuscript/revisions/patched/docx_writer.rs` `404bc11ba380991995a0ede39841c4ec607a8f5efd9d1bd32d3ad4562f3f02a6`
- `workspace/qa-exports/out/manuscript-patched.docx` `fa3bda293c08058b01709122f3e2772728bdea959e35f2521625e019f7e75fa4`

The label `f42bc80` means `workspace/exporter/src/csv.rs` `dc55fc9ffc2f5e313518e49a3dfdd53ce0331b85d7f6af057744339dcb241b84`.

The storyboard also prints `r-22c7`, `r-4f2a`, and `r-81d0` on more than one file. Those strings are not fixture identities. Cite the file hash from the table.

Section 4 of the export contract is the heading `4. Manuscript DOCX`. Two page breaks precede it, which is the storyboard's page 3. The heading is the stable locator.

| File | SHA-256 |
| --- | --- |
| `workspace/contracts/export-contract.docx` | `cb06e561e9639e7e96cf2815eff03b08b5ac2c63e9a07a6d1799b19c8334c92d` |
| `workspace/exporter/checks/test_csv_export.py` | `85fc5db9ec9656f59cf4f4eb92b037285457968b2a302e4b6c7367e670dd9aaa` |
| `workspace/exporter/docs/export.md` | `e0884fb945a5c2abfca697e91b103704c9b8a0cdb3f41955ef2a6d8c5a5beea5` |
| `workspace/exporter/reviews/candidate-v2.rs` | `928d54f62e895dd7858a98942c3bf0ec82d904bf0fdf4a71957fc30b049a0b52` |
| `workspace/exporter/src/csv.rs` | `dc55fc9ffc2f5e313518e49a3dfdd53ce0331b85d7f6af057744339dcb241b84` |
| `workspace/importer/tests/payout.rs` | `97591eefa45a66ea174a8f3f93cacd2ff1fd557b7a16d11265c7d28e1dae39da` |
| `workspace/manuscript/docs/compatibility.md` | `e3ecb51f2aeb06c5dfb2177ba70f34375ac2c783ef665846a3bdfe006a5dc7e6` |
| `workspace/manuscript/revisions/patched/docx_writer.rs` | `404bc11ba380991995a0ede39841c4ec607a8f5efd9d1bd32d3ad4562f3f02a6` |
| `workspace/manuscript/src/docx_writer.rs` | `77aad80427721d934676f35a3ee462c00f56bd7de2f3edfcc2e61218cd6c04a4` |
| `workspace/payments/Payments.xlsx` | `0f944b9b74fa1713a48bae1c1148e671a8bbfbe9388b14424e0b167adcc67fc8` |
| `workspace/payments/payments-spec.md` | `c9f1b80cfe365d85a9852a0c05c6021bbb1ff6c9bdf11f2db324b344caac52e7` |
| `workspace/qa-exports/fixtures/two-scene.fixture.json` | `7c7e7d5497bf699b69b47a57590f47716b5a8f7cb852c0c5d4324347fcc11c13` |
| `workspace/qa-exports/out/manuscript-old.docx` | `541470147b69dcea0b4b904720d597339805c2b03f9e81abbf7bf7b735e31677` |
| `workspace/qa-exports/out/manuscript-patched.docx` | `fa3bda293c08058b01709122f3e2772728bdea959e35f2521625e019f7e75fa4` |
| `workspace/qa-exports/runs/command-launched.md` | `24021e0ccf07c3c92b5ee59570f9b7724113b89f502865ef1362c2ef3639e5e5` |
| `workspace/qa-exports/runs/qa-17.md` | `915cde1459d287f9bf88b6e49fba634b35aa3705314bcc35872dae30cd674bd4` |
| `workspace/qa-exports/runs/qa-18.md` | `4eb6bcf11dd8637958908c12d54cdc9512cb8ea6668017ae21765862723101ef` |
| `workspace/qa-exports/runs/receipt-cited-earlier-output.md` | `7e890c74aecac7f89268fdfd02dd4c0bef1e5005431eaf1225751b861f58b3f9` |
| `workspace/qa-exports/runs/retest-exit-zero.md` | `93325f4e83f43e4fabc8f22c8f57226f811d0c061a165a228a9b830fdbe51550` |
