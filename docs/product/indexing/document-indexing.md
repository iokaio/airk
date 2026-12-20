# Document requirements and design indexing

AIRK adds deterministic document facts alongside lexical text. Markdown, plain/other UTF-8 text, DOCX, XLSX and PPTX share a prose-cue parser. Code grammar profiles and structured configuration/XML/SVG adapters retain their own syntax facts; strings and comments in recognized code files do not become prose requirements. This is local parsing with no model, provider call or document execution.

## What is extracted

Structured XML/SVG parsing and expanded Office XML parts reject elements with more than 1,024 attributes. Duplicate attribute names remain errors. MSBuild retains its stricter 256-attribute limit. These limits supplement the patched XML parser and existing extraction byte/depth limits; rejected input is reported as an extraction failure rather than silently truncated evidence.

| Evidence | Parsing and returned details |
|---|---|
| Headers | Markdown heading hierarchy, DOCX built-in Heading1–Heading9/Title styles or direct outline levels, PPTX title/centered-title placeholders, and conservative plain-text section cues |
| Requirements | Paragraph/list/table-row candidates carrying source statements, heading paths, REQ/FR/NFR/AC/R identifiers when present, and explicit must/shall/should/required-to/need-to wording, including negative forms |
| Numeric requirements | Written bounds such as less than, at most, at least, <= and >=; ranges such as 5–10 MiB; counts, durations, storage, frequencies and percentages |
| Qualitative requirements | Recognized wording such as accessible, intuitive, maintainable, secure, reliable, scalable, easy to use and loosely coupled; mixed quantitative/qualitative candidates retain both |
| Design and architecture | Heading context and explicit design/component/interface/layer/boundary/pipeline/rationale/trade-off wording |
| Features and user stories | Feature/capability headings or wording, supports/allows/enables/provides, and the “As a … I want …” pattern |
| Decisions and acceptance | Decision-heading/choice wording and acceptance headings or Given/When/Then cues |
| Dates | Explicit ISO calendar dates and English month-name dates; source spelling plus a validated ISO normalization when possible |

These are evidence categories, not proof of mandatory obligations, implemented features, accepted architectural decisions or measured compliance. A paragraph can have several categories. Requirements under a requirements/constraints heading may be candidates even without a modal verb. The parser preserves the source statement; an agent should inspect its cited context before interpreting it. Classification is currently English-oriented.

Markdown parsing follows its native syntax for headings, paragraphs, list items and table rows. Fenced/indented code and raw HTML do not contribute prose cues; inline code does not contribute modality/date/quantity cues. Table headers do not become requirement statements. Markdown source text remains available through lexical search and read/context tools. Text-only documents use blank-line/list boundaries and a small section-title vocabulary; ordinary typography alone does not establish a heading.

DOCX heading context persists across main-body paragraph blocks. Built-in style names and direct outline levels are supported; resolving custom styles through styles.xml is not implemented. PPTX title context is isolated per slide and comes from explicit title placeholders when available. Office facts retain original block, slide or worksheet locations. Each slide that links speaker notes, a chart or a picture gets an `unavailable_content` fact named `notes`, `chart` or `image_text`, because AIRK does not extract that text. A picture linked from outside the deck counts too, and AIRK never opens its address. A deck without any text stays indexed when it has such facts. Normalized line ranges are secondary coordinates and may cover the containing paragraph or row.

## DOCX tables and XLSX requirements

DOCX tables add `table_row` and `table_cell` facts alongside searchable paragraph blocks. Each row retains its original table/row ordinal, logical column positions and header mapping. Explicit `tblHeader` rows supply headers and carry `is_header: true`; these rows do not become requirement candidates. Table prose cues are classified once from structured rows, so table headers cannot change later body-paragraph heading context. Otherwise the first row is labeled a header **candidate** and remains eligible for prose cues. Horizontal spans and vertical merge restarts/continuations remain evidence. Empty cells keep their positions; continuation cells are never populated with an inferred value. Nested tables have distinct table ordinals. Each row also records its first and last original paragraph numbers.

XLSX extraction follows workbook relationships and sheet order. It reads stored shared strings, inline rich text, numbers, booleans, errors, dates and formula text/results without Office. A row citation contains the original worksheet name and row number; `document.table.cells` includes original addresses such as `B14`. Hidden sheets, rows and columns remain searchable. Their cells carry a hidden marker, and the row text shows `[hidden]` after each hidden cell's label. A hidden header appears only in its own row. Other rows use cell addresses in its place. When the text of a hidden header occurs anywhere in a formula, the whole formula is left out of the index. The cell keeps its cached value, the row text says `stored formula withheld`, and `read_document` lists the cell's `formula` under `unavailable`. `hidden_cells` facts record the hidden columns of each row at every detail level, including Search Only. Columns that do not fit the fact limits are recorded as `unknown_cells`, and AIRK never reports those as hidden. Sparse coordinates and merged ranges are annotated without expanding missing cells. A table that the sheet references supplies its own range and header row, and overlapping declared tables make the file malformed. Other stored cells form blocks bounded by blank rows or columns, and the first row of a block with two or more stored values supplies its header candidates. A lone title or header row joins the one block below it. Rows of side-by-side tables are indexed separately, so one table's header never labels another table's cells. When a sheet has several undeclared tables, the row text labels cells by address and the header stays in the structured evidence. Multirow header inference is not implemented.

Cell fact names retain their A1 addresses even when a header supplies the human-readable label. For example, `airk facts requirements.xlsx --kind table_cell --name B14` retrieves matching indexed cell facts; inspect the returned worksheet name to distinguish the same address on multiple sheets.

The same requirement/date/quantity rules analyze each normalized row, with the header mapping attached. For example, `A14=REQ-9` and `B14=The API must respond in at most 200 ms` produce a requirement candidate retaining `REQ-9`, the `lte` quantity and both cell addresses. Cell boundaries stay explicit so separate numeric/unit cells are not accidentally joined into a fabricated constraint.

Formula text and cached values are separate fields. A cached value can be stale, and an absent cache is labeled explicitly. An explicit empty string result is a cache; an absent value or empty numeric value is not. Invalid worksheet part roots, duplicate cell values/formulas and ambiguous relationship IDs fail extraction rather than producing plausible evidence. AIRK never recalculates formulas, resolves shared-formula expressions, loads external workbooks or executes macros. Supported built-in Excel calendar formats also expose an ISO date with the original serial, format and 1900/1904 epoch retained. The fictitious 1900-02-29 stays unnormalized; custom/locale-dependent formats stay raw. Date-time serials retain the raw fraction; the normalized value is a calendar date only.

Row metadata carries at most 32 cells; individual cell facts retain their own coordinate/evidence. Text and metadata truncation are explicit. All row/cell/prose facts share the file's 10,000-fact bound, so a large workbook can exceed it even with fewer than 10,000 rows. See [format limits](formats.md). The table layout follows [WordprocessingML tables](https://learn.microsoft.com/en-us/office/open-xml/word/working-with-wordprocessingml-tables) and [SpreadsheetML shared strings](https://learn.microsoft.com/en-us/office/open-xml/spreadsheet/working-with-the-shared-string-table); these are stored document structures, not inferred requirements semantics.

## Unsupported documents

AIRK reports PDFs as unsupported and skips them before extraction. OCR was retired for 1.10. Rebuild indexes from their original sources when upgrading from 1.9.x. [Decision 176](../../campaigns/workbench-v2/decisions.md#decision-176--rebuild-every-index-for-110)

## Metadata and interpretation

Facts have their existing name/kind/syntax_kind/citation fields plus optional `document` metadata. It records parser_version (`document-cues/1`), basis (explicit heading/date text or heuristic candidate), heading_path, requirement_id, modality, requirement_type, dates, quantities and truncation flags. Requirement types are numeric, qualitative, mixed or functional. A “may” cue is treated as permissive wording only in requirement context; a month name inside a recognized date does not become modality.

For `REQ-1: The API must respond in less than 200 ms by 13 October 2026`, the requirement fact retains `REQ-1`, `must`, the written `lt` bound, decimal value `200`, source unit `ms` and date `2026-10-13`. Values stay decimal strings, source units stay unchanged and ranges carry a separate upper_value. AIRK does not convert units, infer inclusive range endpoints, combine negation into a constraint expression or evaluate whether a requirement is met. A bare quantity has comparator `unspecified`; a prose comparator records recognized written wording rather than a solved logical constraint.

Numeric slash dates such as `10/11/2026` retain an unknown locale and no normalized value. Invalid calendar dates retain their source spelling and an invalid-calendar label. Relative dates, two-digit years, locale-specific month names and a deadline's relationship to an event are not inferred. Regex parsing is a bounded initial vocabulary, not complete natural-language understanding.

Facts are capped at 10,000 per file, statements at 1,024 UTF-8 bytes and date/quantity details at 32 each per unit. Long statements/details expose truncation flags. Document metadata counts against the fact payload budget along with names/paths; ordinary envelope/citation framing is additional. A file exceeding its fact/event bound is explicitly skipped by ingestion rather than publishing an apparently complete partial fact set.

## Query and upgrade

For the indexed text of one exact document, use the public MCP tool `read_document` in the admitted index or saved workspace scope. Supply the canonical indexed path, including its root alias when present. An optional `index` narrows the selection. Use `section`, `slide`, `block`, `table` with `row`, or `sheet` with `range`, `row` or `header`, to select a span. When the byte or time budget cuts the reply, repeat the selection with the returned `continuation`. [Request and reply](../../../crates/airk-core/src/agent_assist/CONTRACT.md#workbench-decision-64--the-read_document-reply-airkagentdocument2)

~~~json
{"name":"read_document","arguments":{"path":"docs/design.md","section":"Requirements"}}
~~~

To read a spreadsheet requirement without knowing its workbook, run `airk search PAY-1047`. The hit cites the workbook, sheet and row. `find_code` gives the workbook path, and a `read_document` call with that path and the ID as `phrase` returns the sheet and cell. Then read the column by its header. A repeated header, several tables or several matching rows return `ambiguous` with candidate ranges and no cell text. When the index did not keep every cell that could match, or a matching row has no header, the reply names that row under `unavailable` instead of choosing a cell.

~~~json
{"name":"read_document","arguments":{"path":"payments/requirements.xlsx","sheet":"Payouts","phrase":"PAY-1047","header":"Requirement"}}
~~~

For filtered facts, use `airk facts` from the project folder or pass `--project` with its catalog project ID. [Native fact filters](../../cli-reference.md#airk-facts)

~~~console
airk facts docs/ --kind requirement
airk facts docs/ --kind date
airk facts docs/ --kind architecture
~~~

The `kind` filter is exact; `name` matches a case-insensitive substring of the source statement or fact name, and path_prefix is literal. Date fact names expose normalized dates when available, so a date substring can find English dates with an ISO representation. Unknown categories return no matches; there is no date-range, unit-converting numeric predicate, project-wide requirements graph or conflict-resolution service yet. Outline also returns these facts and their document metadata.

[MCP contracts](../interfaces/mcp.md), [code storage](code-facts-and-relationships.md) and [format support](formats.md) describe the shared limits.
