# Indexed document reader fixtures

`export.docx` contains two styled headings and a paragraph under each.
`policy.pdf` contains one text-layer page. Both are synthetic. The XLSX
case uses `fixtures/workbench-v2/workspace/payments/Payments.xlsx`. The
partial worksheet range selects C18 and excludes the adjacent D18.

`contract.json` records the independently chosen arguments, text,
locators and error codes. The kernel test
`crates/airk-kernel/tests/read_document.rs` copies the documents into an
isolated source directory and builds a vector-free index. It also
constructs deterministic Markdown for UTF-8 pagination. The disposable I4 transport test reads the Word document and verifies the PDF refusal through MCP. The kernel test verifies that indexing reports the PDF as unsupported.
