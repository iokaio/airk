# Case witness I4 executable fixture

The disposable I4 journey builds `exporter.rs` as a native executable with
the pinned repository toolchain. Its only argument selects Manuscript DOCX.
It reads the synthetic indexed fixture from stdin and creates a fresh ZIP
document from those bytes. It has no output-path argument, network access,
or retained input or output. The test runs it through the installed native
case witness and retains the real service binding and receipts.


Board 11 builds `role_exporter.rs` with the patched writer from the Manuscript
role workspace and the same DOCX encoder. It parses the indexed two-scene
fixture, applies the writer's scene selection and emits a new document on
stdout. The native case witness checks both literals in that run’s output.
The capture selects the compiled serde_json library from its local Cargo
artifact receipt using `AIRK_UI_REVIEW_SERDE_JSON`.
