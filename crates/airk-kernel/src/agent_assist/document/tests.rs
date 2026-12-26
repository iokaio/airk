// SPDX-License-Identifier: Apache-2.0
//! Work, deadline and visibility cases on hand-built worksheet evidence.
use super::*;
use airk_core::{
    DocumentEvidence, TableCellEvidence, TableEvidence, agent_assist::document::CellRange,
};
use serde_json::{Value, json};
use std::cell::Cell;

/// The reply does not outlive the permission it was read under.
#[test]
fn a_grant_that_is_withdrawn_during_a_page_refuses_it() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    std::fs::write(root.path().join("notes.md"), "# Notes\nKeep receipts.\n")?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let mut authority = crate::scoped_reads::tests::fixture(&kernel.root_id());
    authority.backing = airk_core::service::ProjectRegistration::new(
        kernel.root_id(),
        kernel.data_root.to_str().context("data")?.into(),
        kernel.collection.clone(),
    )?
    .binding;
    let reader = kernel.with_selection_reads(authority)?;
    let request: DocumentRequest = serde_json::from_value(json!({"path": "notes.md"}))?;
    let bound = Sha256Digest::from_bytes([9; 32]);
    let page = |withdraw: bool| {
        let read = reader.current_reader()?;
        let deadline = Instant::now() + TIME_LIMIT;
        reader.document_from(&read, &request, bound, 12_288, deadline, &|_| {
            if withdraw {
                reader.revoke_scoped_reads();
            }
            false
        })
    };
    assert!(!page(false)?.locations.is_empty());
    let error = page(true).expect_err("the grant is gone");
    let code = error.downcast_ref::<airk_core::agent_assist::tools::AgentToolError>();
    assert_eq!(code.context("typed refusal")?.code, ScopeRefused);
    Ok(())
}

/// The document read answers from the publication it opened. One that arrives
/// while a page is being collected ends neither the first page nor a later one,
/// and only the next request sees it.
#[test]
fn a_publication_during_a_page_leaves_the_page_with_its_own_publication() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let text = format!("# Long\n\n{}", "One cited paragraph.\n".repeat(1500));
    std::fs::write(root.path().join("long.md"), &text)?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let selected = || -> Result<RevisionToken> { Ok(revision(kernel.current_reader()?.token()?)) };
    let mut request: DocumentRequest = serde_json::from_value(json!({"path": "long.md"}))?;
    let bound = Sha256Digest::from_bytes([9; 32]);
    // Asks for one page. The first step of its collection publishes `added`.
    let page = |request: &DocumentRequest, added: Option<&str>| {
        let read = kernel.current_reader()?;
        let added = Cell::new(added);
        let max = request.max_bytes();
        let deadline = Instant::now() + TIME_LIMIT;
        let reply = kernel.document_from(&read, request, bound, max, deadline, &|_| {
            if let Some(name) = added.take() {
                std::fs::write(root.path().join(name), "# Added\n").expect("write");
                kernel
                    .index_paths(&[name.to_owned()])
                    .expect("publish added path");
            }
            false
        });
        assert_eq!(added.get(), None, "the page was being collected");
        reply
    };
    let first = selected()?;
    let quiet = page(&request, None)?;
    let reply = page(&request, Some("b.md"))?;
    let second = selected()?;
    assert_ne!(first, second);
    assert_eq!(reply.revision, first);
    assert_eq!(serde_json::to_value(&reply)?, serde_json::to_value(&quiet)?);

    // That token names the replaced publication, so the next request refuses it.
    request.continuation = reply.continuation;
    let error = page(&request, None).expect_err("a page of another publication");
    let code = error.downcast_ref::<airk_core::agent_assist::tools::AgentToolError>();
    assert_eq!(code.context("typed refusal")?.code, Stale);

    // A later page is no different from the first.
    request.continuation = None;
    request.continuation = page(&request, None)?.continuation;
    let quiet = page(&request, None)?;
    let reply = page(&request, Some("c.md"))?;
    assert_ne!(selected()?, second);
    assert_eq!(reply.revision, second);
    assert!(!reply.locations.is_empty());
    assert_eq!(serde_json::to_value(&reply)?, serde_json::to_value(&quiet)?);
    Ok(())
}

/// A sheet named Grid with one table. Row 1 labels every column after the first as
/// `Status`. Every other row starts with `PAY-1`. A row fact keeps `kept` cells.
fn grid(rows: usize, columns: usize, kept: usize) -> Artifact {
    let last = CellRange::describe((rows, columns), (rows, columns));
    let mut artifact = Artifact {
        path: "grid.xlsx".into(),
        content_hash: String::new(),
        bytes: 0,
        chunks: Vec::new(),
        language: "xlsx".into(),
        extraction_method: String::new(),
        parse_status: String::new(),
        facts: Vec::new(),
        retained: None,
    };
    for row in 1..=rows {
        let location = DocumentLocation::WorksheetRow {
            sheet: "Grid".into(),
            row,
        };
        let cells: Vec<_> = (1..=columns)
            .map(|column| TableCellEvidence {
                column,
                address: Some(CellRange::describe((row, column), (row, column))),
                value: match (row, column) {
                    (1, 1) => "ID",
                    (1, _) => "Status",
                    (_, 1) => "PAY-1",
                    _ => "x",
                }
                .into(),
                ..Default::default()
            })
            .collect();
        let text: Vec<_> = cells.iter().map(|cell| cell.value.as_str()).collect();
        artifact.chunks.push(Chunk {
            start_line: row,
            end_line: row,
            text: text.join(" | ") + "\n",
            location: location.clone(),
        });
        let keep = if row == 1 { columns } else { kept };
        artifact.facts.push(Fact {
            name: String::new(),
            kind: "table_row".into(),
            syntax_kind: "xlsx-table-row".into(),
            start_line: row,
            end_line: row,
            location,
            code: None,
            document: Some(DocumentEvidence {
                details_truncated: keep < columns,
                table: Some(TableEvidence {
                    sheet: Some("Grid".into()),
                    row,
                    range: Some(format!("A1:{last}")),
                    header_row: Some(1),
                    header_basis: "declared-table-header".into(),
                    cells: cells.into_iter().take(keep).collect(),
                    ..Default::default()
                }),
                ..Default::default()
            }),
        });
    }
    artifact
}

fn visibility(kind: &str, name: &str, lines: (usize, usize)) -> Fact {
    Fact {
        name: name.into(),
        kind: kind.into(),
        syntax_kind: "xlsx-hidden-columns".into(),
        start_line: lines.0,
        end_line: lines.1,
        location: DocumentLocation::WorksheetRow {
            sheet: "Grid".into(),
            row: lines.0,
        },
        document: None,
        code: None,
    }
}

const BINDING: &str = "fixture";

fn page(
    artifact: &Artifact,
    selectors: &Value,
    position: Position,
    expired: &dyn Fn() -> bool,
) -> DocumentReply {
    let mut request = selectors.clone();
    request["path"] = json!("grid.xlsx");
    request["sheet"] = json!("Grid");
    let request: DocumentRequest = serde_json::from_value(request).expect("request");
    let revision = json!(format!("airk-r1:{}:1:{}", "01".repeat(16), "02".repeat(32)));
    document_page(
        artifact,
        &request,
        serde_json::from_value(revision).expect("revision"),
        position,
        BINDING,
        request.max_bytes(),
        None,
        &Clock { expired },
    )
    .expect("page")
}

fn next(reply: &DocumentReply) -> Position {
    Position::decode(reply.continuation.as_deref(), BINDING).expect("position")
}

#[test]
fn the_work_of_a_page_grows_with_rows_plus_columns_at_every_position() {
    const ROWS: usize = 201;
    const COLUMNS: usize = 200;
    let request = json!({"header": "Status", "phrase": "PAY-1"});
    // With 40 kept cells, every data row also has to be checked for dropped ones.
    for kept in [COLUMNS, 40] {
        let artifact = grid(ROWS, COLUMNS, kept);
        let mut overhead = Vec::new();
        let late = Position {
            row: 150,
            offset: 100,
        };
        for (mut position, first) in [(Position::default(), "B2"), (late, "CX150")] {
            for number in 0..4 {
                let steps = Cell::new(0);
                let reply = page(&artifact, &request, position, &|| {
                    steps.set(steps.get() + 1);
                    false
                });
                assert!(reply.candidates.len() > 50 && reply.truncated);
                if number == 0 {
                    assert_eq!(reply.candidates[0].range, first);
                }
                let listed = reply.candidates.len() + reply.unavailable.len();
                overhead.push(steps.get() - listed);
                position = next(&reply);
            }
        }
        // 200 rows under 199 repeated headers make 39,800 pairs.
        assert!(overhead[0] <= 5 * (ROWS + COLUMNS), "{overhead:?}");
        assert!(
            overhead.iter().all(|steps| *steps == overhead[0]),
            "{overhead:?}"
        );
    }
}

/// What a page lists, in order, whatever its kind.
fn listed(reply: &DocumentReply) -> Vec<String> {
    let candidates = reply.candidates.iter().map(|row| row.range.clone());
    let cells = reply.locations.iter().filter_map(|row| row.cell.clone());
    let gaps = reply
        .unavailable
        .iter()
        .map(|row| serde_json::to_string(row).expect("json"));
    candidates.chain(cells).chain(gaps).collect()
}

#[test]
fn a_deadline_at_any_step_loses_and_repeats_nothing() {
    let artifact = grid(6, 40, 34);
    for (request, stages) in [
        (
            json!({"header": "Status", "phrase": "PAY-1", "detail": true}),
            60,
        ),
        (json!({"header": "Status", "detail": true}), 60),
        (json!({"range": "A2:C5"}), 15),
    ] {
        let mut whole = listed(&page(&artifact, &request, Position::default(), &|| false));
        whole.sort();
        let mut stops = 0_usize;
        loop {
            let left = Cell::new(stops);
            let first = page(&artifact, &request, Position::default(), &|| {
                let expired = left.get() == 0;
                left.set(left.get().saturating_sub(1));
                expired
            });
            let mut seen = listed(&first);
            if !first.truncated {
                seen.sort();
                assert_eq!(seen, whole, "{request}");
                break;
            }
            assert!(matches!(first.limit_reached, Some(LimitReached::Time)));
            let rest = page(&artifact, &request, next(&first), &|| false);
            assert!(!rest.truncated);
            seen.extend(listed(&rest));
            seen.sort();
            assert_eq!(seen, whole, "{request} stopped at step {stops}");
            stops += 1;
        }
        assert!(
            stops > stages,
            "{request}: the deadline was read {stops} times"
        );
    }
}

#[test]
fn unknown_visibility_limits_the_reply_and_is_never_called_hidden() {
    // The row facts keep A to AH. Columns AI to AN, 35 to 40, were left out.
    let dropped = json!({"range": "AK2:AL3"});
    let read = |artifact: &Artifact, request: &Value| {
        let reply = page(artifact, request, Position::default(), &|| false);
        serde_json::to_value(reply).expect("json")
    };
    let mut unknown = grid(4, 40, 34);
    unknown
        .facts
        .push(visibility("unknown_cells", "AJ:AN", (2, 4)));
    let reply = read(&unknown, &dropped);
    assert_eq!(reply["locations"], json!([]));
    assert_eq!(reply["indexed_detail_limited"], true);
    assert!(reply.get("hidden_cells_omitted").is_none(), "{reply}");
    // A kept cell says itself whether it is hidden, so a wide unknown span is moot.
    let mut kept = grid(4, 40, 34);
    kept.facts.push(visibility("unknown_cells", "A:AN", (1, 4)));
    let reply = read(&kept, &json!({"range": "B2:C2"}));
    assert_eq!(reply["locations"].as_array().map(Vec::len), Some(2));
    assert_eq!(reply["indexed_detail_limited"], false, "{reply}");
    assert!(reply.get("hidden_cells_omitted").is_none());
    // The whole row cannot be called hidden either. It only reports limited detail.
    for (row, limited) in [(1, false), (3, true)] {
        let reply = read(&unknown, &json!({"row": row}));
        assert_eq!(reply["indexed_detail_limited"], limited, "{reply}");
        assert!(reply["locations"][0].get("hidden").is_none());
    }

    // Exact records for one line combine, and the columns between them stay visible.
    let mut exact = grid(4, 40, 34);
    exact
        .facts
        .push(visibility("hidden_cells", "AI,AK", (2, 2)));
    exact.facts.push(visibility("hidden_cells", "AM", (2, 3)));
    for (range, omitted) in [
        ("AI2", true),
        ("AJ2", false),
        ("AK2", true),
        ("AL2", false),
        ("AM2", true),
        ("AK3:AL3", false),
        ("AL3:AM3", true),
    ] {
        let reply = read(&exact, &json!({"range": range}));
        let found = reply.get("hidden_cells_omitted").is_some();
        assert_eq!(found, omitted, "{range}: {reply}");
    }
    let reply = read(&exact, &json!({"row": 2}));
    assert_eq!(reply["locations"][0]["hidden"], true);
}

#[test]
fn a_whole_row_is_hidden_when_kept_evidence_says_so_and_still_reports_its_gap() {
    let table = |artifact: &mut Artifact, row: usize| -> TableEvidence {
        let document = artifact.facts[row - 1].document.as_mut();
        document.and_then(|it| it.table.take()).expect("table")
    };
    let whole = |artifact: &Artifact, row: usize| {
        let reply = page(artifact, &json!({"row": row}), Position::default(), &|| {
            false
        });
        assert_eq!(reply.locations.len(), 1);
        (reply.locations[0].hidden, reply.indexed_detail_limited)
    };
    // The row facts keep A to AH, and the visibility records were cut to one span.
    let mut lean = grid(5, 40, 34);
    lean.facts.push(visibility("unknown_cells", "A:AN", (2, 5)));
    // Row 2 keeps a hidden cell. Row 3 is a hidden row. Row 4 keeps visible cells only.
    let mut cell = table(&mut lean, 2);
    cell.cells[1].hidden = true;
    lean.facts[1].document.as_mut().expect("document").table = Some(cell);
    let mut row = table(&mut lean, 3);
    row.hidden = true;
    lean.facts[2].document.as_mut().expect("document").table = Some(row);
    assert_eq!(whole(&lean, 2), (true, true));
    assert_eq!(whole(&lean, 3), (true, true));
    assert_eq!(whole(&lean, 4), (false, true));
    assert_eq!(whole(&lean, 1), (false, false));

    // A cell fact counts like a row fact, and a fully kept row has no gap.
    let mut rich = lean.clone();
    let mut fact = rich.facts[4].clone();
    fact.kind = "table_cell".into();
    let cells = &mut fact.document.as_mut().expect("document").table;
    let cells = &mut cells.as_mut().expect("table").cells;
    cells.truncate(1);
    cells[0].column = 40;
    cells[0].address = Some("AN5".into());
    cells[0].hidden = true;
    rich.facts.push(fact);
    assert_eq!(whole(&rich, 5), (true, false));

    // Search Only keeps the records and no cells.
    let mut bare = lean;
    bare.facts.retain(|fact| fact.kind != "table_row");
    assert_eq!(whole(&bare, 2), (false, true));
}

#[test]
fn a_range_over_a_whole_hidden_row_agrees_with_the_whole_row() {
    // Row 2 is hidden. Its row fact keeps the empty cells A2 to AH2, and a stored cell
    // lies somewhere in the six columns after them.
    let mut artifact = grid(3, 40, 34);
    let document = artifact.facts[1].document.as_mut().expect("document");
    let table = document.table.as_mut().expect("table");
    table.hidden = true;
    for cell in &mut table.cells {
        cell.value.clear();
    }
    artifact
        .facts
        .push(visibility("unknown_cells", "AI:AN", (2, 2)));
    let read = |request: Value| page(&artifact, &request, Position::default(), &|| false);

    let whole = read(json!({"row": 2}));
    assert_eq!(whole.locations.len(), 1);
    assert!(whole.locations[0].hidden);
    assert!(whole.indexed_detail_limited);
    for (range, omitted, limited) in [
        ("A2:AN2", true, true),
        ("A1:AZ3", true, true),
        // A narrower range can miss the stored cell.
        ("B2:AN2", false, true),
        ("A2:AM2", false, true),
        ("A2:AH2", false, false),
        // The other rows are visible.
        ("A3:AH3", false, false),
    ] {
        let reply = read(json!({"range": range}));
        assert_eq!(reply.hidden_cells_omitted, omitted, "{range}");
        assert_eq!(reply.indexed_detail_limited, limited, "{range}");
        assert!(reply.locations.iter().all(|row| !row.hidden), "{range}");
    }
}

/// The one list that says how each document language is read. A language that
/// is not a document is code.
#[test]
fn each_document_language_has_one_read_form() {
    for language in [
        "markdown",
        "instruction-markdown",
        "csv",
        "tsv",
        "xml",
        "html",
        "svg",
    ] {
        assert_eq!(read_form(language), ReadForm::TextDocument, "{language}");
        assert!(document_format(language), "{language}");
    }
    for language in ["docx", "xlsx", "pptx"] {
        assert_eq!(
            read_form(language),
            ReadForm::PackagedDocument,
            "{language}"
        );
        assert!(document_format(language), "{language}");
    }
    for language in ["rust", "json", "text", "unknown"] {
        assert_eq!(read_form(language), ReadForm::Code, "{language}");
        assert!(!document_format(language), "{language}");
    }
}
