# Case witness I4 executable fixture

The disposable I4 journey builds `exporter.rs` as a native executable with
the pinned repository toolchain. Its only argument selects Manuscript DOCX.
It reads the synthetic indexed fixture from stdin and creates a fresh ZIP
document from those bytes. It has no output-path argument, network access,
or retained input or output. The test runs it through the installed native
case witness and retains the real service binding and receipts.
