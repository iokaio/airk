# Agent evidence facts: contract

Owner: `airk-core/src/agent_assist.rs` (shapes and the compiled catalog) and
`airk-kernel/src/agent_assist.rs` (the lookup). Plan:
[back-to-rust.md](../../../../docs/history/campaigns/arbiter/back-to-rust.md), section 10,
Phases 1 and 2. Recorded 28 November 2026 as the contract decisions those
phases require before their transports.

AIRK 1.10 starts no agent, serves no hook, holds no conversation and keeps no
record of what an agent did. The decisions about hook events, session records,
command receipts, prompt evidence and the additions a hook made (A4 to A6 and
A16 to A73) are deleted with their code. Read them with
`git show dc5b12225:crates/airk-core/src/agent_assist/CONTRACT.md`. The files an
older AIRK wrote for them (`agent-sessions.json`, `agent-silent-folders.json`,
`agent-trace.jsonl`, `agent-trace.1.jsonl`) stay where they are. No code opens,
moves or deletes them.

## Decision A1: the test-run catalog, `airk.test-catalog/1`

- One data file, `test_catalog.json`, compiled into the product with
  `include_str!` and validated when first used. Correcting an entry is a data
  change with a test.
- The `shader-assembly` entry groups shader and assembly source files. Its
  languages and test-convention lookup are unchanged in 1.9.
- An entry groups languages that share test conventions. Each language of the
  indexer's adapter registry is in exactly one entry; the conformance test
  `airk-ingest/tests/test_catalog_conformance.rs` fails when a registered
  language has none, or the catalog names a language the registry does not.
- An entry either says `none` (no test convention of its own, with the
  reason) or gives: frameworks (literal markers and imports), test paths
  (folder segments, file-stem suffixes and prefixes, test-only extensions),
  pairing templates over `{stem}`, the project file that marks a test project,
  command templates for all tests, a file, a class and one test, whether a
  test file's stem names its class, a verification level and a note.
- Command templates may use only `{project}`, `{package}`, `{file}`,
  `{file_stem}`, `{dir}`, `{class}` and `{test}`; any other placeholder is
  refused when the catalog loads. A command is given only when every
  placeholder it uses has a value (no command without confidence).
- Verification levels: `verified` (run on a real project), `consistent`
  (checked against a real project's files and documentation), `catalog`
  (general knowledge only). All entries start at `catalog`; Phase 1 step 1.8
  raises them with its evidence.

## Decision A2: the `covering_tests` reply, `airk.agent.tests/1`

Input: `path` (an indexed file) and optional `symbol` (one name the file
defines). Under Trim Decision 180, the native argument decoder refuses
`assist_rank_permit` as an unknown field. Output, `CoveringTests`:

| Field | Meaning |
| --- | --- |
| `schema` | `airk.agent.tests/1` |
| `target` | The input, echoed |
| `role` | `source`, `test`, `configuration`, `build` or `document`, from the catalog and the indexed language |
| `language`, `catalog_entry` | The file's indexed language and its catalog entry |
| `symbols` | The definitions links were sought for (names of 3 or more characters, common names left out) |
| `links` | At most 8 test files, strongest first, each with `evidence` (`reference`, `mention`, `naming`), `confidence` (`high`, `medium`, `low`), the target names it `uses`, the test definitions whose ranges use them (at most 6) and the framework recognized |
| `more_links` | Further linked test files beyond the 8 |
| `commands` | One command per selector, with `trust` (`verified`, `consistent`, `catalog`), the `project` file, the test files it `selects` and stated `preconditions` |
| `note` | Why there is no link, or no command; absent when both exist |
| `examined`, `examination_truncated` | Test files examined (at most 600) and whether the bound was reached |

Rules:

- A derived view of the current publication: nothing is stored, no index
  format or digest input changes (question 24 of section 6.10). It honors the
  read scope: the target must be readable in the scope.
- Evidence strength: a use inside a test definition is `reference`; a use
  elsewhere in a test file is `mention`; a paired file name with no use is
  `naming`. Confidence is `high` for a reference with two or more names used
  or with a paired name, `medium` for one name or a paired mention, `low`
  otherwise.
- A test file is never its own target: asking for one returns no links and
  says so. Languages whose entry is `none` return its reason.
- Static reading only. A test that reaches code through HTTP, reflection or
  generated clients is not seen, and the note says so. Nothing runs a test.
- Preconditions are listed only when the repository states them; the first
  version states none.

## Decision A3: what the operation is called and where it is served

The native operation is `airk_covering_tests`, a read in the evidence plane
with the same scope, admission and usage accounting as `airk_file_info`.
It is reachable from `airk tools call` for people and tools. It is not in
`MCP_TOOLS`: the agent surface changes only in Phase 4.

## Decision A7: the hook entries of an older AIRK

AIRK writes no hook entry. An older AIRK added groups to the user settings of
Claude Code, Codex and GitHub Copilot, and three duties remain:

- `airk agents hooks remove-all` removes AIRK's groups. The Windows uninstaller
  and `airk service uninstall` run it, and it needs no installation. A group is AIRK's
  when every hook in it runs a command that names `airk` and ends in
  ` hook <client>`. An event key or the `hooks` object that this leaves empty is
  removed too. Every other hook and the layout of the file are preserved.
- `airk hook <client> [event]`, the command of a remaining entry, reads nothing,
  writes nothing and exits with 0.
- `HookClient` names the three clients whose settings can hold such entries.

[The writer contract](../../../airkctl/src/agents/config/CONTRACT.md) owns the edit.

## Decision A8: removed

The session map, its operation and its settings were removed in 1.10.0. The
`overview` read (`airk.profile/1`, [read contract](../../../../docs/campaigns/trim/t06-t11-read-contract.md))
says what a folder or a group holds, and its `brief` form is the short answer
for the start of a session. The setting `map.entryNames` stays, because the
overview reads it. A settings file that still names one of the removed keys is
read as before: each such key is reported as `unknown_key` and ignored.

## Decision A9: the `find_code` reply, `airk.agent.find/2`

Recorded 28 November 2026 for Phase 4 (plan section 10.4). Version 2 replaced
version 1 in Trim T07 (contract row 16 of
`docs/campaigns/trim/t06-t11-read-contract.md`). Nothing produces or reads
version 1 in the service or the CLI; only the Workbench search view
still decodes it, until T12 replaces that view.

Input, `FindRequest`: `query` (a name, a dotted or `::` name, or a phrase; 1 to
512 bytes, no NUL), optional `kind` (`definition`, `uses`, `text`), optional
`path` (an indexed file or folder, matched by whole path components, never
absolute), optional `limit` (1 to 32, default 8) and `detail` (default false).
A continuing call also sends `continuation` and may send `context`, both from
the previous reply. `max_bytes` bounds the reply.

Output: `schema` and one `EvidenceReadReply` of a search
(`airk-core/src/evidence_read.rs`), produced by the service's one executor:

| Field | Meaning |
| --- | --- |
| `schema` | `airk.agent.find/2` |
| `status` | The scope, the folders read at which revisions, coverage with its gaps, and freshness |
| `result.output.results` | At most `limit` results, each with `at` (index, source root, path within it), `path` (the indexed spelling), `revision`, `content_hash`, `category`, `hit`, and when known `text`, `definition`, `verification` and `citation` |
| `result.output.total` | The number of results, exact or at least |
| `result.output.filtered` | Present when filters hid matches |
| `continuation` | The token of the next page, absent on the last |
| `context` | The scope digest and the publications this page describes |

`detail` adds each definition's `syntax_kind` and `signature` when indexed. An
empty result is a success. The version 1 fields `uses`, `first_uses`, `tests`,
`live`, `dropped`, `changed` and `settings` have no successor. The query is not
echoed.

## Decision A10: the `related_code` reply, `airk.agent.related/1`

Input, `RelatedRequest`: exactly one of `target` (a path, a `path:line`, or a
symbol name) or `change` (1 to 1,024 bytes saying what is to be changed);
optional `purpose` (`change` or `trace`, default `change`); optional
`deadline_ms` (1 to 30,000) and `detail`. There is no `since` (decision A15).

Output, `RelatedReply`:

| Field | Meaning |
| --- | --- |
| `schema`, `purpose`, `revision` | `airk.agent.related/1`, the purpose served, the index revision |
| `target` | What the input resolved to (`path:start-end` and name), or absent with `outcome` `nothing_found` / `not_indexed` |
| `locations` | For `change`: 5 to 10 locations, each with `path`, `range`, `name`, `role` (`definition`, `caller`, `callee`, `configuration`, `document`), the file's role, `why` (one line built from index structure, never copied prose), `basis` (`fact` or `candidate`) and `live`. For `trace`: the path in order, entry point to outcome, with role `step` |
| `more` | Further locations found beyond the cut |
| `tests`, `commands` | The covering test files (path, tests inside, evidence) and the commands that run only those, from `covering_tests` of the target |
| `changed` | Cited files whose live bytes differ from the index, found by the freshness check (decision A15) |
| `order` | `rule` for the related-location order |
| `dropped`, `limit_reached`, `note` | As in A9; `note` says why nothing was found |

Rules for both tools:

- **A candidate edge is a fact only when the called name has exactly one
  definition in scope.** Otherwise it is sent with `basis: candidate`, at most
  two per name.
- **Live confirmation (capability 7).** Before a location is sent, its file is
  compared with the indexed bytes in the registered source root, read-only. An
  unchanged file is `current`. A changed file is read (at most 4 MiB) and the
  location is re-located by its first indexed line, else by its name, nearest
  the indexed line: found is `moved` with the shifted range; not found, a
  missing file, or a file that cannot be read is dropped and counted.
- **Short by default.** A concise `related_code` reply is at most 12 KiB of
  JSON; `detail` raises it to 32 KiB. A `find_code` reply is fitted to its
  byte limit by the evidence executor.
  Entries are cut from the end and the cut is stated.
- Scope is the connection's; a path outside it is refused as for every read.
  Built from index structure only: no passage text is returned.
- Nothing runs a test, writes into a repository or reads outside registered
  roots.

### Workbench combined reads

This section describes `related_code`, until T11 replaces it. Find runs on the
evidence executor and has no combined composition. The A10 single-index reply
schema retains its established fields.
The combined agent-code path captures its additional provenance during the
same native read. It uses the authenticated revision and source projection
for that read and preserves the original indexed range before live
relocation. A live range describes the working file. A source mismatch,
missing file or incomplete check remains visible through the native
`changed`, `dropped`, limit and error fields and combined member
coverage. Supporting test and target references remain indexed
unless they have their own live observation. The full native payload stays
available in its own member result.

[Combined agent evidence and scope](../combined_reads/CONTRACT.md#workbench-agent-code-evidence)

## Decision A11: time limits and typed errors

- `find_code` has the time limit of the evidence executor and refuses with its
  typed error (`EvidenceReadError`); the rest of this decision is about
  `related_code`. It works for at most 15 s, or the caller's
  `deadline_ms` up to 30 s (section 6.10, "Time limits"). At the limit the
  reply holds what was found, with `limit_reached: time`. A late reply is
  never padded with unconfirmed locations.
- Errors are typed, as `{"error": {"code", "message"}}` in an error tool
  result: `invalid_input` (a field out of bounds, both or neither of `target`
  and `change`), `scope_refused` (the existing scope
  refusal) and `index_unavailable` (no current publication). "Not indexed" and
  "nothing found" are outcomes of a successful reply, not errors.

## Workbench decision 64 · The `read_document` reply, `airk.agent.document/2`

The Core agent-assist contract owns the request, reply and refusal shapes.
The kernel serves one document from an authorized current publication
using the native outline, document facts and indexed range reads. No
calls to an extractor, passage ranker or model are needed at read time.
The public name is `read_document`, the native name is
`airk_read_document`, and the CLI entry is `airk read-document`. The
operation needs no rename-table row. [Workbench decision 64](../../../../docs/campaigns/workbench-v2/decisions.md)

Version 2 replaces version 1 without a compatibility reader. Decision 182
removed the `page` selector, which had no extractor behind it, and added the
native Office selectors, header reads, candidates and disclosures below.

### Request

| Field | Meaning |
| --- | --- |
| `path` | Required exact canonical indexed path, 1 to 4,096 UTF-8 bytes. Relative to the index namespace, including a registered root alias when the index uses one. |
| `index` | Optional native index ID or unambiguous index name within the admitted selection. It only narrows that selection. |
| `section` | Optional indexed heading, 1 to 512 UTF-8 bytes. An exact heading or its full indexed heading path selects its section, ending at the next heading of equal or higher level. Multiple identical matches require a more specific heading path. |
| `slide` | Optional PowerPoint slide number in presentation order, from 1. |
| `block` | Optional original Word paragraph number, from 1. It counts every paragraph, including empty ones and those inside tables. |
| `table` | Optional original Word table number, from 1. |
| `row` | Optional original row number, from 1, in the named `table` or `sheet`. |
| `sheet` | Optional exact indexed worksheet name, 1 to 256 UTF-8 bytes. |
| `range` | Optional A1 cell address or inclusive A1 rectangle within the named sheet, for example `B2:D5`. |
| `header` | Optional worksheet column header, 1 to 512 UTF-8 bytes, in the named sheet. The comparison ignores case and repeated whitespace. Add `phrase` or `row` to choose the row. |
| `phrase` | Optional literal phrase, 1 to 512 UTF-8 bytes, compared case-insensitively in the selected document span. A match returns its enclosing indexed section, slide, paragraph or cell. With `slide`, `block` or `table` it returns only the matching paragraphs or rows. With `header` it chooses the rows to read. Multiple matching locations are in document order. Matching uses indexed addressable text, with no cross-document lookup or ranking. |
| `detail` | Optional boolean, false by default. |
| `continuation` | Optional opaque token from the previous reply. Repeat the path and selection fields. |

`section`, `slide`, `block`, `table` and `sheet` are mutually exclusive. A
`range` or `header` requires a `sheet`. A `row` requires a `table` or
`sheet` and excludes `range`. `slide` applies to PPTX, `block` and `table` to
DOCX, and `sheet` to XLSX. The optional phrase narrows the selected span. A request without
selectors reads from the beginning. Unknown fields, NUL, blank selectors,
invalid ranges and selectors incompatible with the document format are
`invalid_input`.

### Reply

| Field | Meaning |
| --- | --- |
| `schema` | `airk.agent.document/2`. The typed reply does not decode with any other value. |
| `path`, `revision` | The one resolved indexed path and its verified publication token (`airk-r1:…`). |
| `outcome` | `found` when a selected location is established, `nothing_found` after a completed selection yields no locations within the reported coverage, `ambiguous` when a header read could mean more than one cell, or `incomplete` if a deadline stops the selection before its first match or a header read can name only evidence gaps. |
| `locations` | Ordered rows with `text`, one-based inclusive indexed `start_line` and `end_line`, and the exact native `location`. A row carries `heading_path` when known and `cell` when the text comes from a specific indexed worksheet cell. A cell row also carries `header` (its `text`, its own `cell` address and the `basis` that chose it) and `formula` (`text`, and `cached` when the row text is the stored result). A DOCX table row carries `blocks`, its first and last original paragraph numbers. `hidden` marks content the workbook hides. |
| `candidates` | Present with `ambiguous`. Each entry names the `sheet`, an exact A1 `range`, the matching `header` text and its `header_cell`. It carries no other cell text, and `locations` is empty. |
| `hidden_cells_omitted` | Present and true when the requested `range` holds a stored cell that the workbook hides, or when the reply leaves out the text of a hidden header. |
| `unavailable` | Selected content the reply cannot supply, by native location. For a slide: `notes`, `chart` or `image_text` that indexing did not extract. The list covers the selected slides, or only the slides a `phrase` matched, and uses at most a quarter of the reply. A longer list is cut and sets `indexed_detail_limited`. For a worksheet row in a header read: `header` when no header can be shown for the row, because none labels it or the workbook hides the one that does, and `cells` when the index did not keep every cell of the row that the read needs. Every such row has its own entry, and these entries page together with `candidates`. For a worksheet cell in `locations`: `formula`, with the cell's address in `cell`, when the index left the formula out because of a hidden header. The same page returns the cell with its cached value and without a `formula` object. An entry whose `cell` lies outside its own sheet row does not decode. |
| `truncated`, `limit_reached`, `continuation` | `truncated` is always present. A cut due to a response budget sets it to true, sets `limit_reached` to `size` or `time`, and supplies a token at the next unread location or UTF-8 boundary. |
| `indexed_detail_limited` | Boolean indicating whether retained index detail limits coverage, independently of reply pagination. |

Native locations preserve DOCX blocks (original paragraph
ordinals) and table rows, PPTX slides, worksheet rows and native line
coordinates for structured text documents. A DOCX section carries the
indexed heading path and keeps the locator for each constituent row.
DOCX table rows appear where the document has them and belong to the
heading above them. A PPTX heading governs its own slide only.
A deck with no text but with notes, charts or pictures stays indexed. Its read
is `nothing_found` with the `unavailable` list. A picture linked from outside
the deck is listed from its relationship, and AIRK never opens its target.
A worksheet-only or whole-workbook read can return indexed worksheet
row text. A cell-range read or spreadsheet phrase match uses retained
cell facts with exact A1 addresses. Native facts may contain a bounded
cell excerpt. Report limited detail when the selected cell text or
phrase coverage is limited by the retained facts. A range must never
substitute full row text, which could disclose adjacent cells. An omitted
value has no continuation beyond the text the index retained.

### Worksheet headers, ambiguity and hidden cells

Extraction records which table a row belongs to. A table the workbook
declares supplies its own range and header row. Only a table part that the
sheet references counts, and overlapping declared ranges make the workbook
malformed. Every other stored cell
belongs to a block bounded by blank rows or columns, so tables stacked or
side by side stay separate. A lone title or header row joins the one block
below it. The header of an undeclared block is its first row with two or
more stored values, and its `basis` says it is a candidate.

A header read returns cell text only when the selected rows belong to one
table, that table has one column with the header, and the phrase, if any,
matches one row. The index must hold complete evidence for the header row, the
phrase and every selected cell inside the selected coordinates. That includes a
read of a whole column. Otherwise the reply gives the
candidate ranges it knows and an `unavailable` entry for each row it cannot
settle. Its outcome is `ambiguous`, or `incomplete` when it knows no range.
This covers a repeated header, stacked or
side-by-side tables, a phrase that matches several rows, a matching row
outside every table, and cells the index did not keep. Shortened detail
elsewhere does not matter: a `range` whose cells are all kept still resolves.
The indexed row text holds every stored value, so a missing cell counts only
when that text repeats the header or phrase more often than the kept cells do.
Read a candidate's `range` to choose it. A matched row that
stores nothing in the column returns the empty cell's address and empty
text. Merged cells never supply a value.

A formula's text is never presented as its result. AIRK does not
recalculate, so `cached` true means the row text is the result the workbook
last stored, and `cached` false means it stored none.

Search and reads treat hidden content the same way. Hidden sheets, rows and
columns stay searchable, because a saved filter hides ordinary rows. Every
hidden cell in indexed row text has `[hidden]` after its label, so a search
hit shows it. A read by phrase, header, row, or sheet returns hidden content
with `hidden` true. A `range` read withholds each hidden cell, sets
`hidden_cells_omitted`, and never carries `hidden` true. To read a withheld
cell, select its `row` or a `phrase` in the sheet. Every detail level,
including Search Only, records which columns of a row are hidden. A
`hidden_cells` fact names them exactly, in spans such as `B:C,F` of at most
1,024 bytes, and up to eight such facts combine for one row. What does not fit
those facts or the 10,000 facts of a document becomes an `unknown_cells` fact with
the same spelling. When the other facts of a workbook already fill the 10,000,
one `table_cell` fact gives its place to these records. Only a fact whose column
the `table_row` fact of the same row also keeps can do so, and row facts never
change, so reads still find the cell. A workbook without such a fact is refused
because the document exceeds 10000 facts. A cell the index kept
states its own visibility, so an unknown span matters only for cells it did not
keep. No reply calls such a cell hidden. The reply sets `indexed_detail_limited`
instead. A whole row is `hidden` when an exact record, its kept row fact or a
kept cell says so, whatever else about the row is unknown. A `range` over every
column of a hidden row's table sets `hidden_cells_omitted` on the row fact alone.
A narrower one needs evidence for a cell inside it.

A header in a hidden sheet, row or column is a hidden cell like any other. Its
own row shows it, marked `[hidden]`. Nothing else repeats its text. Extraction
attaches a header to a cell only when the workbook shows the header, and row
text, range replies and candidates all use that one label. The other rows of
the table use cell addresses instead. A column that matches only a hidden header
is reported as a `header` gap, not as a candidate.

A formula can repeat a header as a column name or inside quoted text. When the
text of a hidden header occurs anywhere in a formula of the workbook, AIRK leaves
the whole formula out of the index. The comparison ignores case, repeated spaces
and the quotes that escape special characters. A short hidden header can therefore
withhold formulas that only happen to contain its letters. A formula is also
withheld when the workbook has too many hidden headers and formulas to compare
within 256 MiB of text. The cell keeps its cached value, its evidence says
`formula_withheld`, and a withheld formula with text does not decode. Row text
says `stored formula withheld` in place of the formula.

### Authority and bounds

Use the same live window scope admission as `find_code` and keep it
through delivery. Resolve the path exactly in the authorized selection
before loading document text. In a multi-index scope admit the unique
matching indexed document. An ambiguous match asks the caller to retry
with `index`. A selector outside the admitted selection is `scope_refused`, whether or not the file exists. Enforce the
virtual path and original source root restrictions and make no
out-of-scope existence checks. Pin one publication across native reads.
The reply answers from that publication and names it in `revision`. A
publication that is committed during the read does not end it. Confirm the live
source digest using the native guarded verification, without relocation, and
recheck authority and the saved file before delivering text. An edited or
missing live file cannot yield old text. The operation is read-only.

The tokenless same-user loopback returns the bounded indexed document
text under the same admission as the other MCP agent tools. Workbench
decisions 8 and 21 govern saved records. Decision 25's loopback peer,
Host and Origin checks still govern document requests. The seven
retrieval tools removed by A13 remain unknown on MCP, including
`search_passages` and `read_indexed_range`.

The complete serialized reply body is capped at 12 KiB, or 32 KiB with
`detail`. The five-second deadline includes scope admission, guarded
source verification, lookup and reply construction. An incomplete scan
cannot yield `nothing_found`. If a deadline expires before authority or
freshness can be confirmed, return the typed refusal and no text. A
continuation is bound to the selected publication, scope, exact path
and selectors, including `index` exactly as the caller sent it. An index ID, its
name and no `index` are three different selectors, even when they reach the
same document. It grants no authority, requires current admission and
freshness on every call and cannot change the selected document.

A continuation is stateless and it is not a secret. The service keeps no record
of it and does not authenticate it. It checks the version, the bounds and the
bindings. The same continuation with a changed, added or removed `index` is
refused before the reply holds any document text: `stale` for another admitted
index or spelling, `originating_index_required` when the read now needs an
`index`, and `scope_refused` for an index outside the scope. In a combined scope
the frontend seals the selector into the token it delivers, because the member
index receives the read without it.

A caller who builds or edits a token can choose the position where a page of
their own current read starts, and can resume that read under another spelling of
the same index. A first request with those selectors returns the same text to the
same caller. The caller cannot reach another index, path, publication or scope,
select hidden cells in a range, read a changed source or exceed a budget, because
every page goes through the same admission and checks as a first request. A
position outside the reply is `invalid_input`.

The service's one evidence executor runs this read since Trim T07. It decides
the selection, the folder that holds `path` and every refusal below that is
about scope, freshness or the page token, and returns them as its typed
`EvidenceReadError` (`invalid_arguments`, `scoped_read_unavailable`,
`stale_continuation`, `continuation_invalid`, `read_attempt_expired`). The codes
in this table are the kernel's reasons for one document; the executor passes on
those that reach it, and names a code file `use_file_tools`.

In that executor a continuation is bound to the digest of the whole request and
to the scope digest, not to a grant. An unchanged request therefore continues
after a reconnect, and a changed selector, limit, `detail`, scope or publication
refuses it. Every page also holds to the bytes that the service leaves for it
(`payload_bytes`), which may be less than the caps above. A page that cannot
deliver anything new is refused with `invalid_input` and issues no token.

Refusals use the A11 `{"error":{"code","message"}}` tool-error form, with
stable messages that disclose no other source roots or file content.

| Code | Condition |
| --- | --- |
| `invalid_input` | Invalid request, incompatible or ambiguous selector, or malformed continuation. |
| `scope_refused` | The path or read falls outside the admitted live scope, or that authority changes. |
| `originating_index_required` | The same path matches multiple selected indexes, or the index name is ambiguous. The message names `index` and asks for the native ID. |
| `index_unavailable` | The current publication is unavailable or its native read cannot be verified. |
| `not_indexed` | An admissible document path has no indexed document in the eligible publication. |
| `source_missing` | The path is indexed in the admitted scope, but its live source is gone. A caller without access to the path gets `scope_refused` or `not_indexed` instead. |
| `stale` | The live source differs from indexed bytes, or the continuation's publication, scope or selectors no longer match. |
| `unsupported_format` | The known format has no supported document extraction. |
| `use_file_tools` | The indexed content is code or plain text. The message directs the caller to its own file tools. |
| `source_unverified` | A guarded source check cannot establish freshness within its budget or deadline. |

Retain independent request and reply cases in
`fixtures/split/agent_document/contract.json` for a DOCX section, an XLSX
cell range, one-document phrase lookup, a paginated reply, and typed
refusals. The kernel test builds its own workbook, document and deck for
header, ambiguity, hidden-cell, table-row and slide cases. The expected text and coordinates come from the
document fixtures. Normalize only test-assigned publication and
continuation identities when comparing snapshots. Require exact field
and value equality across MCP, CLI and native when they use the same
publication and scope. The reply and cursor are transient and add no
persisted state format.

## Related-location order

`find_code` and `related_code` use ordinary retrieval, rule order and role
weights. Related locations list the definition first, followed by callers
and callees, configuration and documents. Structural facts precede
candidates, with paths and lines ordering equivalent locations. The reply
identifies its rule order.

## Decision A13: the agent surface becomes the two tools

The user's decision on question 22 (28 November 2026): the seven tools
`gather_context`, `search_passages`, `find_definition`,
`find_identifier_occurrences`, `read_indexed_range`, `outline_file` and
`list_indexed_files` are dropped from MCP outright, with no period of overlap
and no replacement notice. `MCP_TOOLS` (`airk-core/src/tool_names.rs`) is
exactly `find_code` and `related_code`, native `airk_find_code` and
`airk_related_code`; their public and operation names are the same, so they
need no rename row. The surviving native reads remain in the catalog for the CLI (`airk tools call`),
Admin and Workbench.

The resident MCP instructions describe its tools. `airk agents connect`
writes MCP configuration. Help documents the current tools.

Amended 28 November 2026 (question 29, approved for Phase 5): `airk_help` is
a third MCP tool. It answers how AIRK works from the bundled help documents
(`airk-mcp/src/help/CONTRACT.md`) and retrieves no code, so it does not compete
with the two agent tools. Its cost is one short definition in each session's
cached prefix.

## Decision A14: agent settings, `airk.agent.settings/1`

Decided by the user on 28 November 2026 (`docs/history/campaigns/arbiter/back-to-rust.md`
question 30): the tuning levers become settings, kept in one JSON file and
edited on an Admin page, so experiments change behavior without a rebuild.
Owner: `airk-core/src/agent_assist/settings.rs`.

**The file.** `agent-settings.json` in the service's control root, read and
written owner-private (`airk-ipc` private records). It is shaped like a VS Code
settings file: flat dotted keys, only values that differ from the default are
stored, and `//` and `/* */` comments and trailing commas are accepted when
read. Sections `[profile:NAME]` (letters, digits, `.`, `_`, `-`) and
`[repository:PATH]` override the global part. A write from Admin or
`AgentSettingsApply` rewrites the file whole, in catalog order, without
comments. At most 256 KiB and 64 sections.

**Resolution.** Compiled defaults, then the global part, then the repository
section whose path is the longest prefix of the index root, then the profile
that `profile.active` names. Keys
marked global-only are refused in sections. A value outside its limit, an
unknown key, a broken pair (`find.defaultLimit` ≤ `find.maxLimit`, `related.timeLimitMs` ≤ `related.maxDeadlineMs`) or an
unknown profile is reported in `problems` and the default is used. The file
is read again when its size or modification time changes, so a hand edit
takes effect on the next call.

**The catalog.** The `settings!` macro in `settings.rs` declares each key with a
description, kind (`boolean`, `integer`, `number`, `choice`, `text`, `words`),
default and hard limit. An absent file means every default, and the defaults are
pinned in the tests of `settings.rs`. Values that stay compiled: reply schemas,
the security rules (maps from structure only, root isolation, read-only sources)
and the hard limits themselves.

**Methods.** `ControlMethod::AgentSettings { section }` answers
`ControlResponse::AgentSettings { document }` (`SettingsDocument`: path,
existence, revision, digest, every entry with its value in force and whether
the file stores it, the sections, the problems).
`ControlMethod::AgentSettingsApply { request }` (`SettingsApply`:
`expected_revision`, `section`, `changes` of key and optional value,
`restore_all`, `remove_section`) applies against the revision read; a change
without a value restores that key's default, `restore_all` restores every
value of the section. Refusals: `settings_revision_changed`,
`settings_unknown_key`, `settings_invalid_value`, `settings_global_only`,
`settings_section_invalid`, `settings_too_many_changes`,
`settings_too_many_sections`, `settings_too_large`, `settings_file_unreadable`,
`settings_write_failed`, `agent_settings_unavailable`. Both are Admin rows
(`agents.settings`, read; `agents.settings_apply`, natural mutation) in
`fixtures/split/i3/admin_operations.json`; the I3 schema carries both shapes.
The Admin page is the "Agent settings" view of the Agents destination, with
Restore Default on each row and Restore All Defaults for a section.

**Retired keys.** AIRK 1.10 removed the keys whose reader is gone:
`workbench.scoring.*`, `hooks.*`, `sessions.*`, `trace.*`, `tools.map.enabled`, every
`map.*` key except `map.entryNames`, `workbench.childLimit` and
`workbench.childLimitCautionAcceptedFor`. A file that still has such a key loads
and stays usable. The key is reported in `problems` as `unknown_key`.

- On every route that applies changes, one that names a key that does not exist is
  refused with `settings_unknown_key`. This check comes before the owner check.
  The browser is not such a route: it refuses the whole operation with
  `settings_owner_required`. A key below `workbench.permissions.` always needs the
  owner.
- An ordinary change keeps every retired key and its value. The write renders the
  document again, so comments and layout are not kept.
- Restore All deletes the retired keys of its section with the rest, except the keys
  that the route protects: `workbench.readWork.loopbackFullText` and
  `workbench.permissions.*` on every route and, on a route without owner authority,
  every `workbench.*`, `tools.coveringTests.enabled` and `tools.related.enabled` key.
  Removing a section deletes all of its keys.

The resolved digest covers the remaining settings in their declared order, so it
differs from the digest of AIRK 1.9 for the same file. Tests:
`a_settings_file_of_1_9_loads_and_an_ordinary_change_keeps_its_retired_keys`,
`retired_workbench_settings_are_ignored_on_load_and_unknown_on_apply` and
`native_admin_settings_refuse_unknown_keys_before_owner_keys`.
[Decision 177](../../../../docs/campaigns/workbench-v2/decisions.md#decision-177--remove-gte-scoring-local-inference-and-vector-search-in-trim)

**Receipts.** Every `related_code` and `covering_tests` reply carries
`settings` (`SettingsStamp`: the profile in force and the 16-hex digest of the
values).

**Amendments to earlier decisions.**
- A9, A10: `Live::Unchecked` when `tools.liveCheck` samples or is off. A custom
  role weight can reorder text matches and related locations. Vector fallback
  follows `find.vectorFallback`.
- No request names a profile. A read uses `profile.active` and the repository
  section.

### Workbench v2 settings

The AgentSettings owner declares these global keys in the catalog and stores them in
`agent-settings.json`. A profile or repository override is refused under A14. The
default is compiled into every setting reader.
[Workbench decisions](../../../../docs/campaigns/workbench-v2/decisions.md)

| Key | Type and accepted values | Default |
| --- | --- | --- |
| `tools.coveringTests.enabled` | Boolean for `airk_covering_tests` | false |
| `tools.related.enabled` | Boolean for `related_code` and `airk_related_code` | false |
| `workbench.review.testPathPattern` | Nonempty Rust regex, at most 512 UTF-8 bytes, without control characters, subject to a bounded regex compile | Match test directories and common test file names |
| `workbench.records.activity.capture` | Choice `outline` or `full_text` | outline |
| `workbench.records.conversation.capture` | Choice `outline` or `full_text` | outline |
| `workbench.records.conversation.retention` | Choice `days_90` or `until_removed` | days_90 |
| `workbench.records.brief.retention` | Same retention choices | days_90 |
| `workbench.records.decision.retention` | Same retention choices | days_90 |
| `workbench.records.selectedEvidence.retention` | Same retention choices | days_90 |
| `workbench.records.changeReport.retention` | Same retention choices | days_90 |
| `workbench.records.reviewNote.retention` | Same retention choices | days_90 |
| `workbench.records.activity.retention` | Same retention choices | days_90 |
| `workbench.readWork.loopbackFullText` | Boolean, with the owner-only access rules below | false |

Workbench review captures the effective test-path pattern in each result. The
pattern controls review classification and stays outside the retrieval
settings digest. Use the revision-checked owner settings operation to change
it. A rejected pattern leaves the prior revision in place.

The six keys `workbench.permissions.<agent>`, the acknowledgement
`workbench.permissions.fullAccessAcknowledgedV1` and the counter
`workbench.permissions.generation` belonged to the agent host. Nothing writes them
any more. They leave the catalog with the browser routes of the old Workbench.

Use the authenticated owner I1 channel for every write to the keys of this section:
`AgentSettingsApplyOwner` with the revision-checked `SettingsApply` body. The
cookieless Admin `agents.settings_apply` operation and every generic
`AgentSettingsApply` request refuse an explicit change to such a key with
`settings_owner_required`, and restoring all defaults on those routes preserves
them. Those routes can still apply the other settings. Administrator HTTP origins
and the native Admin broker convey no owner authority. An agent client and a frozen
packet can supply none of these values.

The tool flags gate the explicit canonical operation across the surfaces
and aliases that serve it. A disabled invocation returns `tool_disabled`
in the existing error response for that transport. The service takes a
settings snapshot at admission, together with the native scope.
Covering tests is a native catalog operation. Public MCP
advertises `related_code` and reports a disabled call explicitly.

The service takes one current global settings observation for capture
and retention at each record write. Apply both within the admitted write
alongside the class recording gate. Activity policies apply to trail
events and Activity records. Conversation capture projects prompt, reply,
attachment and attachment hash to null under outline. On-demand tools
confer no capture authority. An absent or invalid capture selection uses
outline. An absent or invalid retention selection uses days_90. Stamp
retention and admitted capture on the accepted row through the record
format owner. **Keep until I remove it** selects until_removed. A change
applies to new writes. Retained rows and retries use their original
acceptance metadata and the narrower capture rule. The resident service
takes capture and retention from AgentSettings, including when old
Workbench Store class-policy fields contain different values.
[Core Workbench record contract](../workbench_records/CONTRACT.md)

No operation writes `workbench.readWork.loopbackFullText` any more. A value that an
older AIRK stored still governs the saved-work reads until they are removed. Generic
AgentSettings documents omit the entry and its stored value. Generic
AgentSettingsApply refuses explicit changes to the key and preserves it during
restore-all.

Sample the effective disclosure from the current authoritative settings
at loopback read and delivery admission. Serialize owner changes and
loopback delivery admission. Turning the setting off immediately admits
titles only and invalidates prior loopback cursors. The runtime binds each
cursor to the effective mode and an instance-local policy generation that
advances on every observed mode change, including off followed by on.
An identical accepted apply preserves the generation. On an unreadable or
invalid policy, use titles only. Read the current owner-private settings
bytes at the disclosure boundary so a file cache stamp cannot authorize
stale prose. Scope, retention and conversation exclusions apply to both
loopback disclosures. [Saved-work read contract](../workbench_records/READ_CONTRACT.md#read_work)

The A14 settings digest is the first 16 lowercase hex characters of
SHA-256 over the compact UTF-8 JSON of the typed, resolved AssistSettings
in its declared field order. Every value, including a default, enters that
serialization, except the fields that `settings.rs` marks as skipped. Their serialized field
names use the listed keys with dots replaced by underscores and each camelCase
segment converted to snake_case. A missing key and an explicit default
produce the same resolved digest. Changing the accepted
value changes that digest, even when the setting will only be sampled by a
later turn or write. The file revision is the separate SHA-256 prefix of
the actual file bytes, or the existing `absent` sentinel. It is the
compare-and-apply condition. Neither value authorizes the owner-only read
or mutation. Pin the default resolved digest and independent changed-value
vectors. Test atomic writes against stale revisions, refusal of section overrides and generic
workbench writes including restore-all, runtime revocation, and each
tool flag through its real entry points.

## Decision A15: no change history; freshness from the file itself

Recorded 29 November 2026 with the user's approval of
[back-to-rust.md step 7.5](../../../../docs/history/campaigns/arbiter/back-to-rust.md#retiring-retained-change-history-75).
It amends A9 and A10.

- **History is retired.** AIRK keeps no record of past publications' changes.
  There is no `changes` operation, CLI change command.
- **`related_code` loses `since`.** A request that carries it is refused as an
  unknown field. `changed` lists cited files whose freshness check found the
  live file different from the index.
- **Freshness before authority.** Every location, test and fact that
  `find_code` or `related_code` states as fact passes one
  check of its file first:
  1. Size, modification time in nanoseconds and file identity equal the
     stored values, and the stored modification time is more than 2 seconds
     older than the indexing moment: current.
  2. Otherwise the live bytes, within the capability 7 bound, are hashed with
     SHA-256 and compared with `source_hash`. Equal: current, and the stored
     stat is refreshed without a publication.
  3. Different: the reply is built from the live file. A location is
     re-located as capability 7 does (`moved`) or dropped; a derived fact for
     that file is sent with `basis: candidate`, never as fact from the
     stored rows.
  4. Missing, unreadable or over the bound: dropped and counted.
- Each location reports `live` as `current`, `moved` or, for text read live,
  `live`. The checker takes an injected clock and file observer, so its
  decisions are tested without the filesystem's timing.
- Saved evidence is checked the same way. Exact current conditional reads
  (`not_modified` for an unchanged token) are kept; they are not history.
