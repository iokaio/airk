// SPDX-License-Identifier: Apache-2.0
//! The exact-document contract against real Word and Excel index inputs.
use airk_core::{
    DocumentLocation, Hit, SearchQuery,
    agent_assist::{
        document::{DocumentReply, DocumentRequest, TIME_LIMIT},
        tools::AgentToolError,
    },
    extraction::IndexDetail,
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, IndexId, QueryProjectId, SourceRootId},
    scoped_reads::{SelectionOwnerKind, SelectionScopeRef, SourceDescriptor},
    service::ProjectRegistration,
};
use airk_kernel::{Kernel, current::CurrentSearchMode, scoped_reads::SelectionReadAuthority};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    fs,
    time::{Duration, Instant},
};

mod office_package;
use office_package::package;

const CASES: &str = include_str!("../../../fixtures/split/agent_document/contract.json");
const DOCX: &[u8] = include_bytes!("../../../fixtures/split/agent_document/export.docx");
const PDF: &[u8] = include_bytes!("../../../fixtures/split/agent_document/policy.pdf");
const XLSX: &[u8] =
    include_bytes!("../../../fixtures/workbench-v2/workspace/payments/Payments.xlsx");

/// The caller's binding of every direct document read here.
const BOUND: Sha256Digest = Sha256Digest::from_bytes([9; 32]);

fn read(kernel: &Kernel, request: Value) -> Result<DocumentReply> {
    let request: DocumentRequest = serde_json::from_value(request)?;
    kernel.read_document(
        &request,
        BOUND,
        request.max_bytes(),
        Instant::now() + TIME_LIMIT,
    )
}

fn expect_code(kernel: &Kernel, request: Value, code: &str) -> Result<()> {
    let error = read(kernel, request).expect_err("document must be refused");
    assert_eq!(
        error
            .downcast_ref::<AgentToolError>()
            .context("typed document refusal")?
            .code
            .as_str(),
        code
    );
    Ok(())
}

#[test]
fn read_document_real_locators_phrase_and_refusals() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    for (path, bytes) in [
        ("export.docx", DOCX),
        ("policy.pdf", PDF),
        ("Payments.xlsx", XLSX),
        ("src.rs", b"fn main() {}\n" as &[u8]),
        ("legacy.doc", b"\x00legacy\x00" as &[u8]),
    ] {
        fs::write(root.path().join(path), bytes)?;
    }
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    let report = kernel.index()?;

    let cases: Value = serde_json::from_str(CASES)?;
    for expected in cases["index_skips"].as_array().context("index skips")? {
        let skipped = report
            .skipped
            .iter()
            .find(|skip| expected["path"] == skip.path.as_str())
            .context("missing ordinary indexing refusal")?;
        assert_eq!(serde_json::to_value(skipped)?, *expected);
    }
    for case in cases["cases"].as_array().context("success cases")? {
        let reply = read(&kernel, case["request"].clone())
            .with_context(|| format!("document request: {}", case["request"]))?;
        let observed = serde_json::to_value(reply)?;
        assert_eq!(observed["schema"], cases["schema"]);
        assert!(
            observed["revision"]
                .as_str()
                .is_some_and(|revision| revision.starts_with("airk-r1:"))
        );
        assert_eq!(observed["truncated"], false);
        assert_eq!(
            observed["outcome"],
            case.get("outcome").cloned().unwrap_or(json!("found")),
            "request: {}, reply: {observed}",
            case["request"]
        );
        if let Some(expected) = case.get("locations") {
            assert_eq!(
                &observed["locations"], expected,
                "input: {}",
                case["request"]
            );
        }
        if let Some(expected) = case.get("locators") {
            let locators: Vec<_> = observed["locations"]
                .as_array()
                .context("locations")?
                .iter()
                .map(|row| row["location"].clone())
                .collect();
            assert_eq!(json!(locators), *expected);
        }
    }
    for case in cases["refusals"].as_array().context("refusals")? {
        expect_code(
            &kernel,
            case["request"].clone(),
            case["code"].as_str().context("code")?,
        )?;
    }
    fs::write(root.path().join("export.docx"), b"changed")?;
    expect_code(&kernel, json!({"path":"export.docx"}), "stale")?;
    Ok(())
}

#[test]
fn read_document_refuses_unavailable_publication_and_expired_deadline_without_text() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::write(root.path().join("export.docx"), DOCX)?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    let arguments = json!({"path": "export.docx"});

    expect_code(&kernel, arguments.clone(), "index_unavailable")?;
    kernel.index()?;
    assert!(
        read(&kernel, arguments.clone())?
            .locations
            .iter()
            .any(|location| !location.text.is_empty())
    );

    let request = serde_json::from_value(arguments)?;
    let expired = Instant::now() - Duration::from_secs(1);
    let error = kernel
        .read_document(&request, BOUND, 12_288, expired)
        .expect_err("an expired read must return no document reply");
    let refusal = error
        .downcast_ref::<AgentToolError>()
        .context("typed deadline refusal")?;
    assert_eq!(
        refusal.body(),
        json!({"error": {
            "code": "source_unverified",
            "message": "Could not verify the live document within the read budget."
        }})
    );
    Ok(())
}

#[test]
fn read_document_resumes_utf8_without_skipping_text_or_exceeding_budget() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let source = format!(
        "# Long text\n\n{}",
        "A cited paragraph with em dashes — and quotes \".\n".repeat(1800)
    );
    fs::write(root.path().join("long.md"), &source)?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let cases: Value = serde_json::from_str(CASES)?;
    let mut request = cases["pagination"]["request"].clone();
    let reply = read(&kernel, request.clone())?;
    assert_eq!(
        reply.truncated,
        cases["pagination"]["continuation_required"]
    );
    assert!(serde_json::to_vec(&reply)?.len() <= 12 * 1024);
    let revision = reply.revision;
    let mut reconstructed = String::new();
    let consume = |reply: &DocumentReply, text: &mut String| {
        for location in &reply.locations {
            text.push_str(&location.text);
        }
    };
    consume(&reply, &mut reconstructed);
    let mut next = reply.continuation.context("first page continuation")?;
    let mut stale = request.clone();
    stale["phrase"] = json!("cited paragraph");
    stale["continuation"] = json!(next);
    expect_code(&kernel, stale, "stale")?;
    for _ in 0..32 {
        request["continuation"] = json!(next);
        let reply = read(&kernel, request.clone())?;
        assert_eq!(reply.revision, revision);
        assert!(!reply.locations.is_empty(), "continuation did not advance");
        assert!(serde_json::to_vec(&reply)?.len() <= 12 * 1024);
        consume(&reply, &mut reconstructed);
        let Some(continuation) = reply.continuation else {
            assert!(!reply.truncated);
            assert_eq!(reconstructed, source);
            return Ok(());
        };
        assert_ne!(continuation, next);
        next = continuation;
    }
    anyhow::bail!("document did not reach its end");
}

const REQUIREMENTS: &str = "payments/requirements.xlsx";
const CONTRACT: &str = "payments/contract.docx";
const DECK: &str = "payments/review.pptx";

/// An inline text cell.
fn text(address: &str, value: &str) -> String {
    format!(r#"<c r="{address}" t="inlineStr"><is><t>{value}</t></is></c>"#)
}

/// Worksheet rows, given as `(row, hidden, cells)`.
fn rows(rows: &[(usize, bool, &str)]) -> String {
    rows.iter()
        .map(|(row, hidden, cells)| {
            let hidden = if *hidden { r#" hidden="1""# } else { "" };
            format!(r#"<row r="{row}"{hidden}>{cells}</row>"#)
        })
        .collect()
}

fn workbook(sheets: &[(&str, String)]) -> Vec<u8> {
    let mut names = String::new();
    let mut links = String::new();
    let mut parts: Vec<(String, String)> = Vec::new();
    for (index, (name, body)) in sheets.iter().enumerate() {
        let id = index + 1;
        names.push_str(&format!(r#"<sheet name="{name}" r:id="r{id}"/>"#));
        links.push_str(&format!(
            r#"<Relationship Id="r{id}" Type="o/worksheet" Target="worksheets/sheet{id}.xml"/>"#
        ));
        parts.push((
            format!("xl/worksheets/sheet{id}.xml"),
            format!("<worksheet>{body}</worksheet>"),
        ));
    }
    parts.push((
        "xl/workbook.xml".into(),
        format!(r#"<workbook xmlns:r="r"><sheets>{names}</sheets></workbook>"#),
    ));
    parts.push((
        "xl/_rels/workbook.xml.rels".into(),
        format!("<Relationships>{links}</Relationships>"),
    ));
    let parts: Vec<_> = parts
        .iter()
        .map(|(name, body)| (name.as_str(), body.as_str()))
        .collect();
    package(&parts)
}

/// The Payouts sheet: one header row, a formula with a cached result, one without,
/// a merged empty cell, a hidden reviewer column and a hidden row.
fn payouts() -> String {
    let header = [
        text("A1", "ID"),
        text("B1", "Requirement"),
        text("C1", "Acceptance criteria"),
        text("D1", "Limit"),
        text("E1", "Reviewer"),
    ]
    .concat();
    let first = [
        text("A2", "PAY-1046"),
        text("B2", "Refunds keep the original currency."),
        text("C2", "Currency matches the receipt."),
    ]
    .concat();
    let wanted = [
        text("A3", "PAY-1047"),
        text("B3", "Bank transfers settle within two days."),
        text("C3", "Settlement date is on the statement."),
        r#"<c r="D3"><f>24*2</f><v>48</v></c>"#.into(),
        text("E3", "Private reviewer note"),
    ]
    .concat();
    let merged = [
        text("A4", "PAY-1048"),
        text("B4", "Retries stop after one week."),
        r#"<c r="D4"><f>7*24</f></c>"#.into(),
    ]
    .concat();
    let hidden = [text("A5", "PAY-1049"), text("B5", "Filtered requirement")].concat();
    format!(
        r#"<cols><col min="5" max="5" hidden="1"/></cols><sheetData>{}</sheetData><mergeCells><mergeCell ref="C3:C4"/></mergeCells>"#,
        rows(&[
            (1, false, &header),
            (2, false, &first),
            (3, false, &wanted),
            (4, false, &merged),
            (5, true, &hidden),
        ])
    )
}

/// Sheets where a header read cannot name one cell.
fn ambiguous_sheets() -> Vec<(&'static str, String)> {
    let pair = |row: usize, left: &str, right: &str, id: &str, value: &str| {
        [
            text(&format!("{left}{row}"), id),
            text(&format!("{right}{row}"), value),
        ]
        .concat()
    };
    let sheet = |body: &[(usize, bool, &str)]| format!("<sheetData>{}</sheetData>", rows(body));
    let repeated_header = [text("A1", "ID"), text("B1", "Owner"), text("C1", "Owner")].concat();
    let repeated_row = [
        text("A2", "PAY-2001"),
        text("B2", "Avery"),
        text("C2", "Blake"),
    ]
    .concat();
    let beside = |row: usize, left: (&str, &str), right: (&str, &str)| {
        [
            pair(row, "A", "B", left.0, left.1),
            pair(row, "D", "E", right.0, right.1),
        ]
        .concat()
    };
    vec![
        (
            "Repeated header",
            sheet(&[(1, false, &repeated_header), (2, false, &repeated_row)]),
        ),
        (
            "Stacked",
            sheet(&[
                (1, false, &pair(1, "A", "B", "ID", "Status")),
                (2, false, &pair(2, "A", "B", "PAY-3001", "Planned")),
                (3, false, &pair(3, "A", "B", "PAY-3002", "Shipped")),
                (5, false, &pair(5, "A", "B", "ID", "Status")),
                (6, false, &pair(6, "A", "B", "PAY-3003", "Refused")),
                (7, false, &pair(7, "A", "B", "PAY-3004", "Deferred")),
            ]),
        ),
        (
            "Side by side",
            sheet(&[
                (1, false, &beside(1, ("ID", "Status"), ("ID", "Status"))),
                (
                    2,
                    false,
                    &beside(2, ("PAY-4001", "Planned"), ("PAY-4002", "Shipped")),
                ),
            ]),
        ),
        (
            "Repeated phrase",
            sheet(&[
                (1, false, &pair(1, "A", "B", "ID", "Status")),
                (2, false, &pair(2, "A", "B", "PAY-5001", "Planned")),
                (3, false, &pair(3, "A", "B", "PAY-5001", "Shipped")),
            ]),
        ),
    ]
}

/// Paragraph numbers: heading 1, body 2, table cells 3 to 6, tail 7, heading 8, body 9.
fn contract() -> Vec<u8> {
    let heading = |value: &str| {
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>{value}</w:t></w:r></w:p>"#
        )
    };
    let plain = |value: &str| format!("<w:p><w:r><w:t>{value}</w:t></w:r></w:p>");
    let row = |id: &str, value: &str| {
        format!(
            "<w:tr><w:tc>{}</w:tc><w:tc>{}</w:tc></w:tr>",
            plain(id),
            plain(value)
        )
    };
    let body = [
        heading("Settlement"),
        plain("Payouts follow the bank calendar."),
        "<w:tbl>".into(),
        row("ID", "Rule"),
        row("PAY-6001", "Settle on the next business day."),
        "</w:tbl>".into(),
        plain("Holidays are listed elsewhere."),
        heading("Archive"),
        plain("Keep statements for seven years."),
    ]
    .concat();
    package(&[(
        "word/document.xml",
        &format!(r#"<w:document xmlns:w="word"><w:body>{body}</w:body></w:document>"#),
    )])
}

/// Presentation order is slide2.xml, slide1.xml, slide3.xml. The first slide links
/// notes and a chart. The last holds a picture and no text.
fn deck() -> Vec<u8> {
    let slide = |title: &str, body: &str| {
        format!(
            r#"<p:sld xmlns:p="p" xmlns:a="a"><p:sp><p:nvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>{title}</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:txBody><a:p><a:r><a:t>{body}</a:t></a:r></a:p></p:txBody></p:sp></p:sld>"#
        )
    };
    package(&[
        (
            "ppt/presentation.xml",
            r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst><p:sldId r:id="r2"/><p:sldId r:id="r1"/><p:sldId r:id="r3"/></p:sldIdLst></p:presentation>"#,
        ),
        (
            "ppt/_rels/presentation.xml.rels",
            r#"<Relationships><Relationship Id="r1" Type="p/slide" Target="slides/slide1.xml"/><Relationship Id="r2" Type="p/slide" Target="slides/slide2.xml"/><Relationship Id="r3" Type="p/slide" Target="slides/slide3.xml"/></Relationships>"#,
        ),
        (
            "ppt/slides/slide1.xml",
            &slide("Rollout", "PAY-7002 ships in March."),
        ),
        (
            "ppt/slides/slide2.xml",
            &slide("Goals", "PAY-7001 halves settlement time."),
        ),
        (
            "ppt/slides/slide3.xml",
            r#"<p:sld xmlns:p="p" xmlns:a="a"><p:pic/></p:sld>"#,
        ),
        (
            "ppt/slides/_rels/slide1.xml.rels",
            r#"<Relationships><Relationship Id="r1" Type="p/hyperlink" Target="https://example.com" TargetMode="External"/></Relationships>"#,
        ),
        (
            "ppt/slides/_rels/slide2.xml.rels",
            r#"<Relationships><Relationship Id="r1" Type="p/chart" Target="../charts/chart1.xml"/><Relationship Id="r2" Type="p/notesSlide" Target="../notesSlides/notesSlide1.xml"/></Relationships>"#,
        ),
        (
            "ppt/slides/_rels/slide3.xml.rels",
            r#"<Relationships><Relationship Id="r1" Type="p/image" Target="../media/image1.png"/></Relationships>"#,
        ),
    ])
}

struct Office {
    root: tempfile::TempDir,
    _data: tempfile::TempDir,
    kernel: Kernel,
}

fn office() -> Result<Office> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::create_dir(root.path().join("payments"))?;
    let mut sheets = vec![("Payouts", payouts())];
    sheets.extend(ambiguous_sheets());
    for (path, bytes) in [
        (REQUIREMENTS, workbook(&sheets)),
        (CONTRACT, contract()),
        (DECK, deck()),
    ] {
        fs::write(root.path().join(path), bytes)?;
    }
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    let report = kernel.index()?;
    assert!(report.skipped.is_empty());
    Ok(Office {
        root,
        _data: data,
        kernel,
    })
}

fn search(kernel: &Kernel, text: &str) -> Result<Vec<Hit>> {
    let query = SearchQuery {
        text: text.into(),
        path_prefix: None,
        limit: 10,
        max_bytes: 4096,
    };
    Ok(kernel
        .search_response(&query, CurrentSearchMode::Lexical, None)?
        .hits)
}

/// The JSON reply for `path`, with `selectors` added to the request.
fn select(kernel: &Kernel, path: &str, selectors: &Value) -> Result<Value> {
    let mut request = selectors.clone();
    request["path"] = json!(path);
    Ok(serde_json::to_value(read(kernel, request)?)?)
}

/// The JSON reply for one sheet of the requirements workbook.
fn sheet(kernel: &Kernel, name: &str, mut selectors: Value) -> Result<Value> {
    selectors["sheet"] = json!(name);
    select(kernel, REQUIREMENTS, &selectors)
}

fn cells(reply: &Value) -> Vec<(&str, &str)> {
    reply["locations"]
        .as_array()
        .expect("locations")
        .iter()
        .map(|row| {
            (
                row["cell"].as_str().expect("cell address"),
                row["text"].as_str().expect("cell text"),
            )
        })
        .collect()
}

fn locators(reply: &Value) -> Value {
    reply["locations"]
        .as_array()
        .expect("locations")
        .iter()
        .map(|row| row["location"].clone())
        .collect()
}

#[test]
fn a_requirement_id_leads_to_its_workbook_and_then_to_the_cell_under_a_header() -> Result<()> {
    let office = office()?;
    let found = search(&office.kernel, "PAY-1047")?;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].citation.path, REQUIREMENTS);
    let row = DocumentLocation::WorksheetRow {
        sheet: "Payouts".into(),
        row: 3,
    };
    assert_eq!(found[0].citation.location, row);

    // A path and the ID are enough to learn the sheet and the cell.
    let by_phrase = select(&office.kernel, REQUIREMENTS, &json!({"phrase": "PAY-1047"}))?;
    assert_eq!(cells(&by_phrase), [("A3", "PAY-1047")]);
    assert_eq!(locators(&by_phrase), json!([row]));

    let reply = sheet(
        &office.kernel,
        "Payouts",
        json!({"phrase": "PAY-1047", "header": "acceptance  CRITERIA"}),
    )?;
    assert_eq!(reply["outcome"], "found");
    assert_eq!(
        cells(&reply),
        [("C3", "Settlement date is on the statement.")]
    );
    assert_eq!(locators(&reply), json!([row]));
    assert_eq!(
        reply["locations"][0]["header"]["text"],
        "Acceptance criteria"
    );
    assert_eq!(reply["locations"][0]["header"]["cell"], "C1");

    let by_row = sheet(
        &office.kernel,
        "Payouts",
        json!({"row": 3, "header": "Acceptance criteria"}),
    )?;
    assert_eq!(by_row["locations"], reply["locations"]);

    // The merge over C3:C4 must not lend C3's text to the next requirement.
    let merged = sheet(
        &office.kernel,
        "Payouts",
        json!({"phrase": "PAY-1048", "header": "Acceptance criteria"}),
    )?;
    assert_eq!(merged["outcome"], "found");
    assert_eq!(cells(&merged), [("C4", "")]);

    let unknown = sheet(
        &office.kernel,
        "Payouts",
        json!({"phrase": "PAY-1047", "header": "Owner"}),
    )?;
    assert_eq!(unknown["outcome"], "nothing_found");
    Ok(())
}

#[test]
fn repeated_headers_tables_and_phrases_return_candidate_ranges_without_cell_text() -> Result<()> {
    let office = office()?;
    // Each expected pair is a candidate range and the address of its header.
    for (name, selectors, expected) in [
        (
            "Repeated header",
            json!({"header": "Owner"}),
            vec![("B2", "B1"), ("C2", "C1")],
        ),
        (
            "Repeated header",
            json!({"header": "Owner", "phrase": "PAY-2001"}),
            vec![("B2", "B1"), ("C2", "C1")],
        ),
        (
            "Stacked",
            json!({"header": "Status"}),
            vec![("B2:B3", "B1"), ("B6:B7", "B5")],
        ),
        (
            "Stacked",
            json!({"header": "Status", "phrase": "PAY-3004"}),
            vec![("B7", "B5")],
        ),
        (
            "Side by side",
            json!({"header": "Status"}),
            vec![("B2", "B1"), ("E2", "E1")],
        ),
        (
            "Repeated phrase",
            json!({"header": "Status", "phrase": "PAY-5001"}),
            vec![("B2", "B1"), ("B3", "B1")],
        ),
    ] {
        let reply = sheet(&office.kernel, name, selectors.clone())?;
        let context = format!("{name} {selectors}: {reply}");
        assert_eq!(reply["outcome"], "ambiguous", "{context}");
        assert_eq!(reply["locations"], json!([]), "{context}");
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(range, header)| {
                json!({
                    "sheet": name,
                    "range": range,
                    "header": selectors["header"],
                    "header_cell": header,
                })
            })
            .collect();
        assert_eq!(reply["candidates"], json!(expected), "{context}");
        for value in [
            "Avery", "Blake", "Planned", "Shipped", "Refused", "Deferred",
        ] {
            assert!(!reply.to_string().contains(value), "{context}");
        }
    }
    // A candidate range settles the question.
    let chosen = sheet(&office.kernel, "Stacked", json!({"range": "B7"}))?;
    assert_eq!(cells(&chosen), [("B7", "Deferred")]);
    // A range over one of two tables leaves one header to read.
    let narrowed = sheet(
        &office.kernel,
        "Side by side",
        json!({"range": "D1:E2", "header": "Status", "phrase": "PAY-4002"}),
    )?;
    assert_eq!(cells(&narrowed), [("E2", "Shipped")]);
    Ok(())
}

#[test]
fn side_by_side_tables_never_share_search_text() -> Result<()> {
    let office = office()?;
    let hits = search(&office.kernel, "PAY-4001")?;
    assert_eq!(hits.len(), 1);
    assert!(hits[0].text.contains("Planned"), "{}", hits[0].text);
    assert!(!hits[0].text.contains("Shipped"), "{}", hits[0].text);
    Ok(())
}

#[test]
fn a_formula_stays_distinct_from_its_cached_value() -> Result<()> {
    let office = office()?;
    let stored = sheet(&office.kernel, "Payouts", json!({"range": "D3"}))?;
    assert_eq!(cells(&stored), [("D3", "48")]);
    assert_eq!(
        stored["locations"][0]["formula"],
        json!({"text": "24*2", "cached": true})
    );
    // The workbook stored no result for D4, so the reply invents none.
    let missing = sheet(&office.kernel, "Payouts", json!({"range": "D4"}))?;
    assert_eq!(cells(&missing), [("D4", "")]);
    assert_eq!(
        missing["locations"][0]["formula"],
        json!({"text": "7*24", "cached": false})
    );
    let typed = sheet(&office.kernel, "Payouts", json!({"range": "A3"}))?;
    assert!(typed["locations"][0].get("formula").is_none());
    Ok(())
}

#[test]
fn an_exact_range_returns_no_neighboring_or_hidden_cell() -> Result<()> {
    let office = office()?;
    let range = sheet(&office.kernel, "Payouts", json!({"range": "B3:C3"}))?;
    assert_eq!(
        cells(&range),
        [
            ("B3", "Bank transfers settle within two days."),
            ("C3", "Settlement date is on the statement."),
        ]
    );
    for neighbor in ["PAY-1047", "24*2", "Private", "Refunds", "Retries"] {
        assert!(!range.to_string().contains(neighbor), "{range}");
    }
    assert!(range.get("hidden_cells_omitted").is_none());

    for (selection, expected) in [("D3:E3", vec![("D3", "48")]), ("A5:B5", vec![])] {
        let reply = sheet(&office.kernel, "Payouts", json!({"range": selection}))?;
        assert_eq!(cells(&reply), expected);
        assert_eq!(reply["hidden_cells_omitted"], true);
        for withheld in ["Private", "Filtered", "PAY-1049"] {
            assert!(!reply.to_string().contains(withheld), "{reply}");
        }
    }
    Ok(())
}

#[test]
fn hidden_cells_are_marked_the_same_way_in_search_and_reads() -> Result<()> {
    let office = office()?;
    for (text, row, cell) in [("Private reviewer note", 3, "E3"), ("PAY-1049", 5, "A5")] {
        let hits = search(&office.kernel, text)?;
        assert_eq!(hits.len(), 1);
        assert!(
            hits[0].text.contains(&format!("[hidden]: {text}")),
            "{}",
            hits[0].text
        );
        let phrase = sheet(&office.kernel, "Payouts", json!({"phrase": text}))?;
        assert_eq!(cells(&phrase), [(cell, text)]);
        assert_eq!(phrase["locations"][0]["hidden"], true);
        let whole = sheet(&office.kernel, "Payouts", json!({"row": row}))?;
        assert_eq!(whole["locations"][0]["hidden"], true);
        assert!(
            whole["locations"][0]["text"]
                .as_str()
                .is_some_and(|indexed| indexed.contains(text)),
            "{whole}"
        );
    }
    // Row 3 hides only its reviewer column.
    let visible = sheet(&office.kernel, "Payouts", json!({"phrase": "PAY-1047"}))?;
    assert!(visible["locations"][0].get("hidden").is_none());
    Ok(())
}

#[test]
fn a_word_table_row_keeps_its_section_and_original_ordinals() -> Result<()> {
    let office = office()?;
    let contract = |selectors: Value| select(&office.kernel, CONTRACT, &selectors);
    let table_row = |row: usize| json!({"TableRow": {"table": 1, "row": row}});
    let block = |number: usize| json!({"Block": {"number": number}});

    let row = contract(json!({"table": 1, "row": 2}))?;
    assert_eq!(locators(&row), json!([table_row(2)]));
    let found = &row["locations"][0];
    assert_eq!(found["blocks"], json!([5, 6]));
    assert_eq!(found["heading_path"], json!(["Settlement"]));
    for value in ["PAY-6001", "Settle on the next business day."] {
        assert!(
            found["text"]
                .as_str()
                .is_some_and(|text| text.contains(value)),
            "{found}"
        );
    }

    // The table stays between the paragraphs around it and out of the next section.
    let settlement = locators(&contract(json!({"section": "Settlement"}))?);
    assert_eq!(
        settlement,
        json!([
            block(1),
            block(2),
            block(3),
            block(4),
            table_row(1),
            block(5),
            block(6),
            table_row(2),
            block(7),
        ])
    );
    assert_eq!(
        locators(&contract(json!({"section": "Archive"}))?),
        json!([block(8), block(9)])
    );
    assert_eq!(locators(&contract(json!({"block": 9}))?), json!([block(9)]));
    assert_eq!(
        locators(&contract(json!({"table": 1, "phrase": "PAY-6001"}))?),
        json!([table_row(2)])
    );
    Ok(())
}

#[test]
fn slides_follow_presentation_order_and_disclose_content_without_text() -> Result<()> {
    let office = office()?;
    let deck = |selectors: Value| select(&office.kernel, DECK, &selectors);
    // A phrase discloses only what its own slides left out.
    let matched = deck(json!({"phrase": "PAY-7002"}))?;
    assert_eq!(locators(&matched), json!([{"Slide": {"number": 2}}]));
    assert!(matched.get("unavailable").is_none(), "{matched}");
    let matched = deck(json!({"phrase": "PAY-7001"}))?;
    assert_eq!(
        matched["unavailable"],
        json!([{"location": {"Slide": {"number": 1}}, "content": ["notes", "chart"]}])
    );
    let slide = |number: usize| json!({"Slide": {"number": number}});

    let whole = deck(json!({}))?;
    assert_eq!(locators(&whole), json!([slide(1), slide(2)]));
    for (index, title, body) in [
        (0, "Goals", "PAY-7001 halves settlement time."),
        (1, "Rollout", "PAY-7002 ships in March."),
    ] {
        let text = whole["locations"][index]["text"]
            .as_str()
            .context("slide")?;
        assert!(text.starts_with(title) && text.contains(body), "{text}");
        assert_eq!(whole["locations"][index]["heading_path"], json!([title]));
    }
    let first = json!({"location": slide(1), "content": ["notes", "chart"]});
    let picture = json!({"location": slide(3), "content": ["image_text"]});
    assert_eq!(whole["unavailable"], json!([first, picture]));

    let second = deck(json!({"slide": 2}))?;
    assert_eq!(locators(&second), json!([slide(2)]));
    assert!(second.get("unavailable").is_none(), "{second}");
    // A picture slide has no text. The reply says why instead of looking clean.
    let third = deck(json!({"slide": 3}))?;
    assert_eq!(third["outcome"], "nothing_found");
    assert_eq!(third["unavailable"], json!([picture]));
    let titled = deck(json!({"section": "Goals"}))?;
    assert_eq!(locators(&titled), json!([slide(1)]));
    assert_eq!(titled["unavailable"], json!([first]));
    Ok(())
}

#[test]
fn a_deleted_source_is_missing_only_for_an_indexed_path() -> Result<()> {
    let office = office()?;
    let path = office.root.path().join(REQUIREMENTS);
    fs::remove_file(&path)?;
    let request = json!({"path": REQUIREMENTS, "sheet": "Payouts", "range": "A3"});
    expect_code(&office.kernel, request.clone(), "source_missing")?;
    fs::write(&path, b"changed")?;
    expect_code(&office.kernel, request, "stale")?;
    // The answer for an unindexed path does not depend on whether the file exists.
    let late = json!({"path": "payments/late.xlsx"});
    expect_code(&office.kernel, late.clone(), "not_indexed")?;
    fs::write(office.root.path().join("payments/late.xlsx"), b"late")?;
    expect_code(&office.kernel, late, "not_indexed")?;
    Ok(())
}

#[test]
fn selectors_that_name_no_native_location_are_refused() -> Result<()> {
    let office = office()?;
    assert!(
        serde_json::from_value::<DocumentRequest>(json!({"path": CONTRACT, "page": 1})).is_err(),
        "no extractor produces pages"
    );
    for request in [
        json!({"path": REQUIREMENTS, "header": "ID"}),
        json!({"path": REQUIREMENTS, "row": 3}),
        json!({"path": REQUIREMENTS, "sheet": "Payouts", "row": 3, "range": "A3"}),
        json!({"path": REQUIREMENTS, "sheet": "Payouts", "row": 0}),
        json!({"path": REQUIREMENTS, "slide": 1}),
        json!({"path": REQUIREMENTS, "table": 1}),
        json!({"path": CONTRACT, "table": 1, "block": 5}),
        json!({"path": CONTRACT, "slide": 1}),
        json!({"path": DECK, "block": 1}),
        json!({"path": DECK, "slide": 1, "section": "Goals"}),
    ] {
        expect_code(&office.kernel, request, "invalid_input")?;
    }
    Ok(())
}

#[test]
fn candidate_pages_resume_without_loss_and_bind_the_header() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let row = |number: usize, id: &str, status: &str, owner: &str| {
        let cells = [("A", id), ("B", status), ("C", owner)]
            .map(|(column, value)| text(&format!("{column}{number}"), value));
        format!(r#"<row r="{number}">{}</row>"#, cells.concat())
    };
    let mut body = row(1, "ID", "Status", "Owner");
    for number in 2..=301 {
        body.push_str(&row(number, "PAY-8001", "Planned", "Avery"));
    }
    let sheets = [("Repeats", format!("<sheetData>{body}</sheetData>"))];
    fs::write(root.path().join("repeats.xlsx"), workbook(&sheets))?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let mut request = json!({
        "path": "repeats.xlsx",
        "sheet": "Repeats",
        "header": "Status",
        "phrase": "PAY-8001",
    });
    let mut ranges = Vec::new();
    for page in 0..32 {
        let reply = read(&kernel, request.clone())?;
        assert!(serde_json::to_vec(&reply)?.len() <= 12 * 1024);
        assert!(reply.locations.is_empty());
        assert!(!reply.candidates.is_empty(), "page {page} did not advance");
        ranges.extend(reply.candidates.into_iter().map(|row| row.range));
        let Some(next) = reply.continuation else {
            assert!(page > 0, "300 candidates must exceed one page");
            let expected: Vec<_> = (2..=301).map(|row| format!("B{row}")).collect();
            assert_eq!(ranges, expected);
            return Ok(());
        };
        let mut other = request.clone();
        other["header"] = json!("Owner");
        other["continuation"] = json!(next);
        expect_code(&kernel, other, "stale")?;
        request["continuation"] = json!(next);
    }
    anyhow::bail!("candidates did not reach their end");
}

/// One file indexed at one detail level.
fn indexed(path: &str, bytes: &[u8], detail: IndexDetail) -> Result<Office> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let file = root.path().join(path);
    fs::create_dir_all(file.parent().context("parent")?)?;
    fs::write(file, bytes)?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.configure_index_detail(detail)?;
    let report = kernel.index()?;
    assert!(report.skipped.is_empty());
    Ok(Office {
        root,
        _data: data,
        kernel,
    })
}

const EVERY_DETAIL: [IndexDetail; 4] = [
    IndexDetail::Essential,
    IndexDetail::AgentLean,
    IndexDetail::Balanced,
    IndexDetail::Detailed,
];

fn gap(sheet: &str, row: usize, content: &[&str]) -> Value {
    json!({"location": {"WorksheetRow": {"sheet": sheet, "row": row}}, "content": content})
}

fn withheld_formula(sheet: &str, cell: &str, row: usize) -> Value {
    json!({"location": {"WorksheetRow": {"sheet": sheet, "row": row}}, "cell": cell,
        "content": ["formula"]})
}

fn candidate(sheet: &str, range: &str, header: &str, header_cell: &str) -> Value {
    json!({"sheet": sheet, "range": range, "header": header, "header_cell": header_cell})
}

/// Row 1 is hidden. It labels visible cells, one of which repeats a label inside a
/// longer message of its formula.
fn hidden_header_row() -> Vec<u8> {
    let labels = [
        text("A1", "ID"),
        text("B1", "Codename"),
        text("C1", "Codename"),
    ]
    .concat();
    let cells = [
        text("A2", "PAY-9001"),
        text("B2", "Falcon"),
        r#"<c r="C2"><f>IF(B2="","Enter the CODENAME first",2)</f><v>2</v></c>"#.into(),
    ]
    .concat();
    let body = rows(&[(1, true, &labels), (2, false, &cells)]);
    workbook(&[("Plan", format!("<sheetData>{body}</sheetData>"))])
}

#[test]
fn text_from_a_hidden_header_row_reaches_no_row_range_or_candidate() -> Result<()> {
    for detail in EVERY_DETAIL {
        let office = indexed(REQUIREMENTS, &hidden_header_row(), detail)?;
        let hits = search(&office.kernel, "PAY-9001")?;
        assert_eq!(hits.len(), 1, "{detail:?}");
        assert_eq!(
            hits[0].text.trim_end(),
            "A2: PAY-9001 | B2: Falcon | C2: 2 [stored formula withheld; cached result, not recalculated]",
            "{detail:?}"
        );
        // Whole rows carry the hidden mark at every detail level.
        for (row, hidden) in [(1, json!(true)), (2, Value::Null)] {
            let whole = sheet(&office.kernel, "Plan", json!({"row": row}))?;
            assert_eq!(whole["locations"][0]["hidden"], hidden, "{detail:?} {row}");
        }
        if detail == IndexDetail::Essential {
            continue;
        }
        let range = sheet(&office.kernel, "Plan", json!({"range": "A2:C2"}))?;
        assert_eq!(
            range["locations"],
            json!([
                {"text": "PAY-9001", "start_line": 2, "end_line": 2, "cell": "A2",
                 "location": {"WorksheetRow": {"sheet": "Plan", "row": 2}}},
                {"text": "Falcon", "start_line": 2, "end_line": 2, "cell": "B2",
                 "location": {"WorksheetRow": {"sheet": "Plan", "row": 2}}},
                {"text": "2", "start_line": 2, "end_line": 2, "cell": "C2",
                 "location": {"WorksheetRow": {"sheet": "Plan", "row": 2}}},
            ]),
            "{detail:?}"
        );
        assert_eq!(
            range["unavailable"],
            json!([withheld_formula("Plan", "C2", 2)])
        );
        assert_eq!(range["hidden_cells_omitted"], true);

        // One hidden label settles the read, but the reply does not repeat it.
        let labelled = sheet(
            &office.kernel,
            "Plan",
            json!({"range": "A2:C2", "header": "ID", "phrase": "PAY-9001"}),
        )?;
        assert_eq!(cells(&labelled), [("A2", "PAY-9001")]);
        assert!(labelled["locations"][0].get("header").is_none());
        assert_eq!(labelled["hidden_cells_omitted"], true);

        // Two hidden labels leave nothing to name, so the reply gives the row only.
        for selectors in [
            json!({"range": "A2:C2", "header": "Codename"}),
            json!({"header": "Codename"}),
        ] {
            let reply = sheet(&office.kernel, "Plan", selectors)?;
            assert_eq!(reply["outcome"], "incomplete", "{reply}");
            assert_eq!(reply["unavailable"], json!([gap("Plan", 1, &["header"])]));
            assert_eq!(reply["hidden_cells_omitted"], true);
            assert!(reply.get("candidates").is_none());
            for text in ["Codename", "Falcon", "PAY-9001"] {
                assert!(!reply.to_string().contains(text), "{reply}");
            }
        }
    }
    Ok(())
}

#[test]
fn a_withheld_formula_is_named_beside_its_cached_value_on_every_page() -> Result<()> {
    let mut body = format!(
        r#"<row r="1">{}{}{}</row>"#,
        text("A1", "ID"),
        text("B1", "Salary band"),
        text("C1", "Note")
    );
    // Odd rows repeat the hidden header in a message. Even rows do not.
    for row in 2..=161 {
        let formula = if row % 2 == 1 {
            format!(r#"A{row}&amp;" keeps its salary  band""#)
        } else {
            format!(r#"A{row}&amp;" is open""#)
        };
        body.push_str(&format!(
            r#"<row r="{row}">{}{}<c r="C{row}" t="str"><f>{formula}</f><v>Result {row}</v></c></row>"#,
            text(&format!("A{row}"), "PAY-9700"),
            text(&format!("B{row}"), "Private"),
        ));
    }
    let bytes = workbook(&[(
        "Bands",
        format!(r#"<cols><col min="2" max="2" hidden="1"/></cols><sheetData>{body}</sheetData>"#),
    )]);
    let office = indexed(REQUIREMENTS, &bytes, IndexDetail::AgentLean)?;
    for hit in search(&office.kernel, "PAY-9700")? {
        assert!(!hit.text.to_lowercase().contains("salary"), "{}", hit.text);
    }
    let mut request = json!({"range": "C2:C161"});
    let (mut delivered, mut pages) = (0, 0);
    loop {
        let reply = sheet(&office.kernel, "Bands", request.clone())?;
        assert!(
            !reply.to_string().to_lowercase().contains("salary"),
            "{reply}"
        );
        let mut gaps = Vec::new();
        for found in reply["locations"].as_array().context("locations")? {
            let row = delivered + 2;
            let cell = format!("C{row}");
            assert_eq!(found["cell"], json!(cell));
            assert_eq!(found["text"], json!(format!("Result {row}")));
            if row % 2 == 1 {
                assert!(found.get("formula").is_none(), "{found}");
                gaps.push(withheld_formula("Bands", &cell, row));
            } else {
                assert_eq!(
                    found["formula"],
                    json!({"text": format!(r#"A{row}&" is open""#), "cached": true})
                );
            }
            delivered += 1;
        }
        // The page names exactly the formulas that its own cells lack.
        assert_eq!(reply["unavailable"], json!(gaps));
        pages += 1;
        let Some(next) = reply.get("continuation") else {
            break;
        };
        request["continuation"] = next.clone();
    }
    assert_eq!(delivered, 160);
    assert!(pages > 1, "160 cells must exceed one page");
    Ok(())
}

#[test]
fn a_visible_column_between_many_hidden_ones_is_neither_lost_nor_called_hidden() -> Result<()> {
    // Every even column up to 702 is hidden. Their list is longer than one record.
    let hidden: String = (2..=702)
        .step_by(2)
        .map(|column| format!(r#"<col min="{column}" max="{column}" hidden="1"/>"#))
        .collect();
    let mut body = String::new();
    for row in 1..=2 {
        let cells: String = (1..=702)
            .map(|column| {
                let value = match (row, column) {
                    (1, 1) => "ID".into(),
                    // Column 601 is WC.
                    (1, 3 | 601) => "Status".into(),
                    (2, 1) => "PAY-9800".into(),
                    (2, 3) => "Open".into(),
                    (2, 601) => "Refused".into(),
                    _ => format!("r{row}c{column}"),
                };
                text(&at(column, row), &value)
            })
            .collect();
        body.push_str(&format!(r#"<row r="{row}">{cells}</row>"#));
    }
    let bytes = workbook(&[(
        "Sparse",
        format!("<cols>{hidden}</cols><sheetData>{body}</sheetData>"),
    )]);
    for detail in EVERY_DETAIL {
        let office = indexed(REQUIREMENTS, &bytes, detail)?;
        // WB, WD and the rest are hidden. WC between them is not.
        for (range, omitted) in [("WC2", false), ("WB2", true), ("WD2", true), ("WC1", false)] {
            let reply = sheet(&office.kernel, "Sparse", json!({"range": range}))?;
            assert_eq!(
                reply.get("hidden_cells_omitted").is_some(),
                omitted,
                "{detail:?} {range}: {reply}"
            );
        }
    }
    let rich = indexed(REQUIREMENTS, &bytes, IndexDetail::Detailed)?;
    let reply = sheet(
        &rich.kernel,
        "Sparse",
        json!({"header": "Status", "phrase": "PAY-9800"}),
    )?;
    assert_eq!(reply["outcome"], "ambiguous");
    assert_eq!(
        reply["candidates"],
        json!([
            candidate("Sparse", "C2", "Status", "C1"),
            candidate("Sparse", "WC2", "Status", "WC1"),
        ])
    );
    assert!(reply.get("unavailable").is_none(), "{reply}");
    let chosen = sheet(&rich.kernel, "Sparse", json!({"range": "WC2"}))?;
    assert_eq!(cells(&chosen), [("WC2", "Refused")]);
    assert_eq!(chosen["locations"][0]["header"]["text"], "Status");
    Ok(())
}

#[test]
fn a_workbook_whose_facts_fill_the_limit_keeps_its_cells_and_discloses_lost_visibility()
-> Result<()> {
    // 4,998 rows of one cell and a last row of three cells make 10,000 row and cell
    // facts. B and C are hidden and alternate, so their records do not fit any more.
    let mut body = String::new();
    for row in 1..=4998 {
        let column = if row % 2 == 1 { "B" } else { "C" };
        body.push_str(&format!(
            r#"<row r="{row}"><c r="{column}{row}"><v>1</v></c></row>"#
        ));
    }
    let last = r#"<c r="A4999"><v>7</v></c><c r="B4999"><v>8</v></c><c r="C4999"><v>9</v></c>"#;
    let bytes = workbook(&[(
        "Full",
        format!(
            r#"<cols><col min="2" max="3" hidden="1"/></cols><sheetData>{body}<row r="4999">{last}</row></sheetData>"#
        ),
    )]);
    for detail in [
        IndexDetail::Essential,
        IndexDetail::AgentLean,
        IndexDetail::Detailed,
    ] {
        let office = indexed(REQUIREMENTS, &bytes, detail)?;
        let keeps_cells = detail != IndexDetail::Essential;
        for (row, marker) in [(5, "B5 [hidden]: 1"), (4999, "C4999 [hidden]: 9")] {
            let whole = sheet(&office.kernel, "Full", json!({"row": row}))?;
            let place = &whole["locations"][0];
            assert!(
                place["text"]
                    .as_str()
                    .is_some_and(|text| text.contains(marker)),
                "{detail:?}: {whole}"
            );
            // A kept hidden cell marks its row. Search Only keeps none and says so.
            assert_eq!(
                place.get("hidden").is_some(),
                keeps_cells,
                "{detail:?}: {whole}"
            );
            assert_eq!(
                whole["indexed_detail_limited"], !keeps_cells,
                "{detail:?}: {whole}"
            );
        }
        let withheld = sheet(&office.kernel, "Full", json!({"range": "B5:C5"}))?;
        assert_eq!(withheld["locations"], json!([]));
        assert_eq!(withheld.get("hidden_cells_omitted").is_some(), keeps_cells);
        assert_eq!(withheld["indexed_detail_limited"], !keeps_cells);
        if keeps_cells {
            // The cell whose own fact made room is still found and read.
            let kept = sheet(&office.kernel, "Full", json!({"range": "A4999:C4999"}))?;
            assert_eq!(cells(&kept), [("A4999", "7")], "{detail:?}");
            assert_eq!(kept["hidden_cells_omitted"], true);
            assert_eq!(kept["indexed_detail_limited"], false);
        }
    }
    Ok(())
}

#[test]
fn a_column_read_names_every_row_whose_cell_the_index_did_not_keep() -> Result<()> {
    // The header row and the last row are sparse. Row 2 fills 40 columns, so Agent
    // Lean keeps its cells up to AF and leaves out AN2.
    let wide_row: String = (1..=40)
        .map(|column| text(&at(column, 2), &format!("r2c{column}")))
        .collect();
    let body = rows(&[
        (1, false, &[text("A1", "ID"), text("AN1", "Limit")].concat()),
        (2, false, &wide_row),
        (
            3,
            false,
            &[text("A3", "PAY-9901"), text("AN3", "48")].concat(),
        ),
    ]);
    let bytes = workbook(&[("Limits", format!("<sheetData>{body}</sheetData>"))]);
    let lean = indexed(REQUIREMENTS, &bytes, IndexDetail::AgentLean)?;
    for (selectors, range) in [
        (json!({"header": "Limit"}), "AN2:AN3"),
        (json!({"header": "Limit", "range": "A2:AN2"}), "AN2"),
    ] {
        let reply = sheet(&lean.kernel, "Limits", selectors)?;
        assert_eq!(reply["outcome"], "ambiguous", "{reply}");
        assert_eq!(reply["locations"], json!([]));
        assert_eq!(
            reply["candidates"],
            json!([candidate("Limits", range, "Limit", "AN1")])
        );
        assert_eq!(reply["unavailable"], json!([gap("Limits", 2, &["cells"])]));
        assert_eq!(reply["indexed_detail_limited"], true);
    }
    // The index kept everything this range selects.
    let kept = sheet(
        &lean.kernel,
        "Limits",
        json!({"header": "Limit", "range": "A3:AN3"}),
    )?;
    assert_eq!(kept["outcome"], "found", "{kept}");
    assert_eq!(cells(&kept), [("AN3", "48")]);
    assert_eq!(kept["indexed_detail_limited"], false);

    let rich = indexed(REQUIREMENTS, &bytes, IndexDetail::Detailed)?;
    let reply = sheet(&rich.kernel, "Limits", json!({"header": "Limit"}))?;
    assert_eq!(cells(&reply), [("AN2", "r2c40"), ("AN3", "48")]);
    // Search Only keeps no cells, so no row of the sheet is settled.
    let bare = indexed(REQUIREMENTS, &bytes, IndexDetail::Essential)?;
    let reply = sheet(&bare.kernel, "Limits", json!({"header": "Limit"}))?;
    assert_eq!(reply["outcome"], "incomplete");
    let every: Vec<_> = (1..=3).map(|row| gap("Limits", row, &["cells"])).collect();
    assert_eq!(reply["unavailable"], json!(every));
    Ok(())
}

#[test]
fn unresolved_rows_of_a_column_read_continue_on_later_pages() -> Result<()> {
    let bytes = workbook(&[("Wide", wide(201, &[("AN1", "Limit")]))]);
    // The header row is as wide as the others, so its own last labels are dropped too.
    let office = indexed(REQUIREMENTS, &bytes, IndexDetail::AgentLean)?;
    let reply = sheet(&office.kernel, "Wide", json!({"header": "Limit"}))?;
    assert_eq!(reply["unavailable"], json!([gap("Wide", 1, &["cells"])]));

    let sparse = wide(201, &[]);
    let first = sparse.find("</row>").context("header row")? + "</row>".len();
    let header = [text("A1", "ID"), text("AN1", "Limit")].concat();
    let body = format!(
        r#"<sheetData><row r="1">{header}</row>{}"#,
        &sparse[first..]
    );
    let office = indexed(
        REQUIREMENTS,
        &workbook(&[("Wide", body)]),
        IndexDetail::AgentLean,
    )?;
    let mut request = json!({"header": "Limit"});
    let (mut candidates, mut gaps, mut pages) = (Vec::new(), Vec::new(), 0);
    loop {
        let reply = sheet(&office.kernel, "Wide", request.clone())?;
        assert_eq!(reply["outcome"], "ambiguous");
        for (list, key) in [(&mut candidates, "candidates"), (&mut gaps, "unavailable")] {
            list.extend(reply[key].as_array().into_iter().flatten().cloned());
        }
        pages += 1;
        let Some(next) = reply.get("continuation") else {
            break;
        };
        request["continuation"] = next.clone();
    }
    assert!(pages > 1, "200 rows must exceed one page");
    assert_eq!(candidates, [candidate("Wide", "AN2:AN201", "Limit", "AN1")]);
    let every: Vec<_> = (2..=201).map(|row| gap("Wide", row, &["cells"])).collect();
    assert_eq!(gaps, every);
    Ok(())
}

#[test]
fn a_repeated_header_in_a_hidden_column_is_never_named_on_any_page() -> Result<()> {
    let cells = |row: usize, values: [&str; 3]| {
        ["A", "B", "C"]
            .into_iter()
            .zip(values)
            .map(|(column, value)| text(&format!("{column}{row}"), value))
            .collect::<String>()
    };
    let mut body = format!(r#"<row r="1">{}</row>"#, cells(1, ["ID", "Owner", "OWNER"]));
    for row in 2..=201 {
        body.push_str(&format!(
            r#"<row r="{row}">{}</row>"#,
            cells(row, ["PAY-9100", "Avery", "Private"])
        ));
    }
    let bytes = workbook(&[(
        "Owners",
        format!(r#"<cols><col min="3" max="3" hidden="1"/></cols><sheetData>{body}</sheetData>"#),
    )]);
    let office = indexed(REQUIREMENTS, &bytes, IndexDetail::AgentLean)?;
    let mut request = json!({"header": "owner", "phrase": "PAY-9100", "range": "A1:C201"});
    let (mut candidates, mut gaps) = (Vec::new(), Vec::new());
    for page in 0..64 {
        let reply = sheet(&office.kernel, "Owners", request.clone())?;
        assert_eq!(reply["outcome"], "ambiguous");
        assert_eq!(reply["hidden_cells_omitted"], true);
        assert_eq!(reply["locations"], json!([]));
        for text in ["OWNER", "C1", "Private", "Avery"] {
            assert!(!reply.to_string().contains(text), "page {page}: {reply}");
        }
        candidates.extend(
            reply["candidates"]
                .as_array()
                .into_iter()
                .flatten()
                .cloned(),
        );
        gaps.extend(
            reply["unavailable"]
                .as_array()
                .into_iter()
                .flatten()
                .cloned(),
        );
        let Some(next) = reply.get("continuation") else {
            assert!(page > 0, "200 candidates and 200 gaps must exceed one page");
            let expected: Vec<_> = (2..=201)
                .map(|row| candidate("Owners", &format!("B{row}"), "Owner", "B1"))
                .collect();
            assert_eq!(candidates, expected);
            let expected: Vec<_> = (2..=201)
                .map(|row| gap("Owners", row, &["header"]))
                .collect();
            assert_eq!(gaps, expected);
            return Ok(());
        };
        request["continuation"] = next.clone();
    }
    anyhow::bail!("the choices did not reach their end");
}

/// The A1 address of a one-based column, for sheets wider than Z.
fn at(column: usize, row: usize) -> String {
    let letter = |index: usize| char::from(b'A' + u8::try_from(index).expect("letter"));
    if column > 26 {
        format!(
            "{}{}{row}",
            letter((column - 1) / 26 - 1),
            letter((column - 1) % 26)
        )
    } else {
        format!("{}{row}", letter(column - 1))
    }
}

/// A sheet of 40 filled columns, with named cells replaced. Agent Lean keeps the
/// cells of a row up to AF, its 32nd column. AN is the 40th.
fn wide(height: usize, named: &[(&str, &str)]) -> String {
    let mut body = String::new();
    for row in 1..=height {
        let cells: String = (1..=40)
            .map(|column| {
                let address = at(column, row);
                let value = named
                    .iter()
                    .find(|(name, _)| *name == address)
                    .map_or_else(|| format!("r{row}c{column}"), |(_, value)| (*value).into());
                text(&address, &value)
            })
            .collect();
        body.push_str(&format!(r#"<row r="{row}">{cells}</row>"#));
    }
    format!("<sheetData>{body}</sheetData>")
}

#[test]
fn hidden_cells_past_the_kept_columns_still_mark_the_row() -> Result<()> {
    let body = format!(
        r#"<cols><col min="40" max="40" hidden="1"/></cols>{}"#,
        wide(3, &[("AN2", "Private note")]).replace(&text("AN3", "r3c40"), "")
    );
    for detail in EVERY_DETAIL {
        let office = indexed(REQUIREMENTS, &workbook(&[("Wide", body.clone())]), detail)?;
        for (row, hidden) in [(2, json!(true)), (3, Value::Null)] {
            let whole = sheet(&office.kernel, "Wide", json!({"row": row}))?;
            assert_eq!(whole["locations"][0]["hidden"], hidden, "{detail:?} {row}");
        }
        let withheld = sheet(&office.kernel, "Wide", json!({"range": "AN2"}))?;
        assert_eq!(withheld["locations"], json!([]), "{detail:?}");
        assert_eq!(withheld["hidden_cells_omitted"], true, "{detail:?}");
        assert!(!withheld.to_string().contains("Private"), "{withheld}");
    }
    Ok(())
}

#[test]
fn a_header_repeated_past_the_kept_columns_is_not_called_unique() -> Result<()> {
    let named = [
        ("A2", "PAY-9201"),
        ("B1", "Status"),
        ("B2", "Open"),
        ("AN1", "Status"),
        ("AN2", "Refused"),
        ("C1", "Limit"),
        ("C2", "48"),
    ];
    let bytes = workbook(&[("Wide", wide(3, &named))]);
    let status = json!({"header": "Status", "phrase": "PAY-9201"});

    let lean = indexed(REQUIREMENTS, &bytes, IndexDetail::AgentLean)?;
    let reply = sheet(&lean.kernel, "Wide", status.clone())?;
    assert_eq!(reply["outcome"], "ambiguous");
    assert_eq!(reply["locations"], json!([]));
    assert_eq!(
        reply["candidates"],
        json!([candidate("Wide", "B2", "Status", "B1")])
    );
    assert_eq!(reply["unavailable"], json!([gap("Wide", 1, &["cells"])]));
    assert_eq!(reply["indexed_detail_limited"], true);
    assert!(!reply.to_string().contains("Open"), "{reply}");

    // The same rows settle once the range holds only kept columns.
    let mut kept = status.clone();
    kept["range"] = json!("A1:AF3");
    let reply = sheet(&lean.kernel, "Wide", kept)?;
    assert_eq!(reply["outcome"], "found", "{reply}");
    assert_eq!(cells(&reply), [("B2", "Open")]);
    assert_eq!(reply["indexed_detail_limited"], false);
    // A label that the whole header row holds once is unique at any width.
    let reply = sheet(
        &lean.kernel,
        "Wide",
        json!({"header": "Limit", "phrase": "PAY-9201"}),
    )?;
    assert_eq!(cells(&reply), [("C2", "48")], "{reply}");

    let rich = indexed(REQUIREMENTS, &bytes, IndexDetail::Detailed)?;
    let reply = sheet(&rich.kernel, "Wide", status)?;
    assert_eq!(reply["outcome"], "ambiguous");
    assert_eq!(
        reply["candidates"],
        json!([
            candidate("Wide", "B2", "Status", "B1"),
            candidate("Wide", "AN2", "Status", "AN1"),
        ])
    );
    assert!(reply.get("unavailable").is_none(), "{reply}");
    Ok(())
}

#[test]
fn a_phrase_in_text_the_index_did_not_keep_prevents_a_unique_match() -> Result<()> {
    let long = format!("{} PAY-9302", "x".repeat(300));
    let named = [
        ("A2", "PAY-9301"),
        ("B1", "Status"),
        ("B2", "Open"),
        ("AN3", "Replaces PAY-9301"),
        ("A4", "PAY-9302"),
        ("B4", "Planned"),
        ("C5", long.as_str()),
    ];
    let bytes = workbook(&[("Wide", wide(5, &named))]);
    let office = indexed(REQUIREMENTS, &bytes, IndexDetail::AgentLean)?;
    for (phrase, range, header_row_gap, missing, value) in [
        ("PAY-9301", "B2", "B1", 3, "Open"),
        ("PAY-9302", "B4", "B1", 5, "Planned"),
    ] {
        let reply = sheet(
            &office.kernel,
            "Wide",
            json!({"header": "Status", "phrase": phrase}),
        )?;
        assert_eq!(reply["outcome"], "ambiguous", "{reply}");
        assert_eq!(reply["locations"], json!([]));
        assert_eq!(
            reply["candidates"],
            json!([candidate("Wide", range, "Status", header_row_gap)])
        );
        assert_eq!(
            reply["unavailable"],
            json!([gap("Wide", missing, &["cells"])])
        );
        assert!(!reply.to_string().contains(value), "{reply}");
    }
    // Row 3 repeats the phrase outside these coordinates, so they are complete.
    let reply = sheet(
        &office.kernel,
        "Wide",
        json!({"header": "Status", "phrase": "PAY-9301", "range": "A1:AF5"}),
    )?;
    assert_eq!(cells(&reply), [("B2", "Open")], "{reply}");
    assert_eq!(reply["indexed_detail_limited"], false);
    Ok(())
}

#[test]
fn a_search_only_index_names_the_row_it_cannot_read() -> Result<()> {
    let bytes = workbook(&[("Payouts", payouts())]);
    let office = indexed(REQUIREMENTS, &bytes, IndexDetail::Essential)?;
    let reply = sheet(
        &office.kernel,
        "Payouts",
        json!({"header": "Limit", "phrase": "PAY-1047"}),
    )?;
    assert_eq!(reply["outcome"], "incomplete");
    assert_eq!(reply["locations"], json!([]));
    assert_eq!(reply["unavailable"], json!([gap("Payouts", 3, &["cells"])]));
    assert_eq!(reply["indexed_detail_limited"], true);
    // The row text is complete, so a phrase that it lacks is nowhere in the sheet.
    let absent = sheet(
        &office.kernel,
        "Payouts",
        json!({"header": "Limit", "phrase": "PAY-404"}),
    )?;
    assert_eq!(absent["outcome"], "nothing_found");
    Ok(())
}

#[test]
fn a_matching_row_without_a_header_is_a_gap_with_its_coordinates() -> Result<()> {
    let pair = |row: usize, left: &str, right: &str| {
        [
            text(&format!("A{row}"), left),
            text(&format!("B{row}"), right),
        ]
        .concat()
    };
    let body = rows(&[
        (1, false, &pair(1, "ID", "Status")),
        (2, false, &pair(2, "PAY-9401", "Planned")),
        (3, false, &pair(3, "PAY-9402", "Shipped")),
        (5, false, &pair(5, "PAY-9402", "Loose")),
    ]);
    let bytes = workbook(&[("Trailing", format!("<sheetData>{body}</sheetData>"))]);
    let office = indexed(REQUIREMENTS, &bytes, IndexDetail::AgentLean)?;
    let reply = sheet(
        &office.kernel,
        "Trailing",
        json!({"header": "Status", "phrase": "PAY-9402"}),
    )?;
    assert_eq!(reply["outcome"], "ambiguous");
    assert_eq!(reply["locations"], json!([]));
    assert_eq!(
        reply["candidates"],
        json!([candidate("Trailing", "B3", "Status", "B1")])
    );
    assert_eq!(
        reply["unavailable"],
        json!([gap("Trailing", 5, &["header"])])
    );
    Ok(())
}

#[test]
fn a_large_repeated_header_is_listed_page_by_page_in_order() -> Result<()> {
    let mut body = String::new();
    for row in 1..=61 {
        let cells: String = (1..=40)
            .map(|column| {
                let value = match (row, column) {
                    (1, 1) => "ID",
                    (1, _) => "Status",
                    (_, 1) => "PAY-9501",
                    _ => "Planned",
                };
                text(&at(column, row), value)
            })
            .collect();
        body.push_str(&format!(r#"<row r="{row}">{cells}</row>"#));
    }
    let bytes = workbook(&[("Grid", format!("<sheetData>{body}</sheetData>"))]);
    let office = indexed(REQUIREMENTS, &bytes, IndexDetail::Detailed)?;
    // Row by row, then left to right: 60 rows under 39 repeated labels.
    let expected: Vec<_> = (2..=61)
        .flat_map(|row| (2..=40).map(move |column| at(column, row)))
        .collect();
    let mut request = json!({
        "path": REQUIREMENTS,
        "sheet": "Grid",
        "header": "Status",
        "phrase": "PAY-9501",
    });
    let mut listed = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for page in 0..expected.len() {
        let reply = read(&office.kernel, request.clone())?;
        assert!(serde_json::to_vec(&reply)?.len() <= 12 * 1024);
        assert!(reply.locations.is_empty() && reply.unavailable.is_empty());
        assert!(!reply.candidates.is_empty(), "page {page} did not advance");
        // The first candidate continues exactly where the last page stopped.
        assert_eq!(reply.candidates[0].range, expected[listed.len()]);
        listed.extend(reply.candidates.into_iter().map(|row| row.range));
        let Some(next) = reply.continuation else {
            assert!(page >= 10, "2,340 candidates cannot fit in {page} pages");
            assert_eq!(listed, expected);
            break;
        };
        assert!(seen.insert(next.clone()), "a continuation repeated");
        request["continuation"] = json!(next);
    }
    assert_eq!(listed.len(), expected.len());
    // A position outside the list is refused, whatever its numbers.
    let last = seen.last().context("a continuation")?;
    let binding = last.rsplitn(3, ':').nth(2).context("binding")?;
    for position in ["2:39", "62:0", "1:0", "0:5", "18446744073709551615:0"] {
        request["continuation"] = json!(format!("{binding}:{position}"));
        expect_code(&office.kernel, request.clone(), "invalid_input")?;
    }
    Ok(())
}

#[test]
fn a_deck_of_pictures_reads_as_its_exclusions() -> Result<()> {
    let picture = r#"<p:sld xmlns:p="p" xmlns:a="a"><p:pic/></p:sld>"#;
    let bytes = package(&[
        (
            "ppt/presentation.xml",
            r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst><p:sldId r:id="r1"/><p:sldId r:id="r2"/></p:sldIdLst></p:presentation>"#,
        ),
        (
            "ppt/_rels/presentation.xml.rels",
            r#"<Relationships><Relationship Id="r1" Type="p/slide" Target="slides/slide1.xml"/><Relationship Id="r2" Type="p/slide" Target="slides/slide2.xml"/></Relationships>"#,
        ),
        ("ppt/slides/slide1.xml", picture),
        ("ppt/slides/slide2.xml", picture),
        (
            "ppt/slides/_rels/slide1.xml.rels",
            r#"<Relationships><Relationship Id="r1" Type="p/image" Target="https://example.com/private.png" TargetMode="External"/></Relationships>"#,
        ),
        (
            "ppt/slides/_rels/slide2.xml.rels",
            r#"<Relationships><Relationship Id="r1" Type="p/image" Target="../media/image1.png"/></Relationships>"#,
        ),
    ]);
    let image = |number: usize| json!({"location": {"Slide": {"number": number}}, "content": ["image_text"]});
    for detail in EVERY_DETAIL {
        let office = indexed(DECK, &bytes, detail)?;
        let whole = select(&office.kernel, DECK, &json!({}))?;
        assert_eq!(whole["outcome"], "nothing_found", "{detail:?}");
        assert_eq!(whole["locations"], json!([]));
        assert_eq!(whole["unavailable"], json!([image(1), image(2)]));
        assert!(!whole.to_string().contains("example.com"));
        let second = select(&office.kernel, DECK, &json!({"slide": 2}))?;
        assert_eq!(second["unavailable"], json!([image(2)]));
    }
    Ok(())
}

/// A reader that may see one subtree of the index, as the service grants it.
fn restricted(owner: &Kernel, index_id: IndexId, subtree: &str) -> Result<Kernel> {
    let project = QueryProjectId::from_identity(Incarnation::from_bytes([1; 16]));
    let source = SourceRootId::from_identity(Incarnation::from_bytes([3; 16]));
    let root = owner.root().to_string_lossy().into_owned();
    owner
        .with_selection_reads(SelectionReadAuthority {
            schema: 2,
            backing: ProjectRegistration::new(
                root.clone(),
                owner.data_dir().to_string_lossy().into_owned(),
                owner.collection().to_owned(),
            )?
            .binding,
            index_id,
            project_ids: vec![project],
            selection: SelectionScopeRef {
                owner: SelectionOwnerKind::Window,
                grant_nonce: Incarnation::from_bytes([10; 16]),
                service_instance: Incarnation::from_bytes([11; 16]),
                scope_identity: Sha256Digest::from_bytes([12; 32]),
                catalog_revision: CatalogRevision::try_from(5_u64)?,
            },
            arms: vec![(
                project,
                airk_core::scoped_reads::ReadArm::below(airk_core::location_selection::Location {
                    index_id,
                    source_root_id: source,
                    path: subtree.into(),
                }),
            )],
            exclude: Vec::new(),
            withheld: Vec::new(),
            availability_revision: None,
            scope: airk_core::identity::Sha256Digest::from_bytes([13; 32]),
            sources: vec![SourceDescriptor {
                source_root_id: source,
                original_root: root,
            }],
            membership_revisions: vec![(project, CatalogRevision::INITIAL)],
            source_revision: CatalogRevision::INITIAL,
            policy_epoch: 0,
            policy_digest: None,
        })?
        .for_scoped_read_request()
}

#[test]
fn a_restricted_caller_cannot_tell_whether_an_indexed_source_still_exists() -> Result<()> {
    const OUTSIDE: &str = "private/plan.xlsx";
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    for path in [REQUIREMENTS, OUTSIDE] {
        let file = root.path().join(path);
        fs::create_dir_all(file.parent().context("parent")?)?;
        fs::write(file, workbook(&[("Payouts", payouts())]))?;
    }
    let owner = Kernel::open_service_collection(root.path(), Some(data.path().into()), "default")?;
    owner.configure_vectors(false)?;
    owner.index()?;
    let index_id = IndexId::from_identity(Incarnation::from_bytes([2; 16]));
    let reader = restricted(&owner, index_id, "payments")?;
    let cell = |path: &str| json!({"path": path, "sheet": "Payouts", "range": "A3"});
    let code = |path: &str, code: &str| expect_code(&reader, cell(path), code);

    let admitted = read(&reader, cell(REQUIREMENTS))?;
    assert_eq!(admitted.locations[0].text, "PAY-1047");
    // Present, deleted and changed sources give the caller the same answer.
    code(OUTSIDE, "scope_refused")?;
    fs::remove_file(root.path().join(OUTSIDE))?;
    code(OUTSIDE, "scope_refused")?;
    fs::write(root.path().join(OUTSIDE), b"changed")?;
    code(OUTSIDE, "scope_refused")?;

    // The admitted caller still learns which of the two happened.
    fs::remove_file(root.path().join(REQUIREMENTS))?;
    code(REQUIREMENTS, "source_missing")?;
    fs::write(root.path().join(REQUIREMENTS), b"changed")?;
    code(REQUIREMENTS, "stale")?;
    Ok(())
}

#[test]
fn a_continuation_is_bound_to_every_selector_that_produced_it() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let long = format!("# Long text\n\n{}", "A cited paragraph.\n".repeat(1800));
    fs::write(root.path().join("long.md"), &long)?;
    fs::write(root.path().join("other.md"), &long)?;
    let owner = Kernel::open_service_collection(root.path(), Some(data.path().into()), "default")?;
    owner.configure_vectors(false)?;
    owner.index()?;
    let index_id = IndexId::from_identity(Incarnation::from_bytes([2; 16]));
    let reader = restricted(&owner, index_id, "")?;

    let named = json!({"path": "long.md", "index": index_id});
    let open = json!({"path": "long.md"});
    for (sent, other) in [(&named, &open), (&open, &named)] {
        let next = read(&reader, sent.clone())?.continuation;
        let next = json!(next.context("first page continuation")?);
        let resumed = |request: &Value, change: &Value| {
            let mut request = request.clone();
            request["continuation"] = next.clone();
            for (key, value) in change.as_object().expect("selector change") {
                request[key] = value.clone();
            }
            request
        };
        // The index selector alone decides whether the same read may continue.
        assert!(
            !read(&reader, resumed(sent, &json!({})))?
                .locations
                .is_empty()
        );
        expect_code(&reader, resumed(other, &json!({})), "stale")?;
        for change in [
            json!({"path": "other.md"}),
            json!({"section": "Long text"}),
            json!({"slide": 1}),
            json!({"block": 1}),
            json!({"table": 1}),
            json!({"table": 1, "row": 1}),
            json!({"sheet": "Long"}),
            json!({"sheet": "Long", "row": 1}),
            json!({"sheet": "Long", "range": "A1"}),
            json!({"sheet": "Long", "header": "ID"}),
            json!({"phrase": "cited"}),
        ] {
            expect_code(&reader, resumed(sent, &change), "stale")?;
        }
        // A larger page is the same read, so it may continue.
        let detailed = read(&reader, resumed(sent, &json!({"detail": true})))?;
        assert!(!detailed.locations.is_empty());
    }
    Ok(())
}

/// One worker read of `path` with `selectors`, as the evidence executor
/// sends it to the member whose session holds the whole primary root.
fn member_read(
    owner: &Kernel,
    index_id: IndexId,
    selectors: Value,
    lines: Option<airk_core::evidence_read::LineSpan>,
) -> Result<airk_core::evidence_read::EvidenceMemberReply> {
    use airk_core::{
        evidence_read::{DEFAULT_REPLY_BYTES, EvidenceMember, MemberOperation},
        location_tree::TreeRoot,
        scoped_reads::{MemberSelection, ReadArm},
    };
    let source = SourceRootId::from_identity(Incarnation::from_bytes([3; 16]));
    let binding = ProjectRegistration::new(
        owner.root().to_string_lossy().into_owned(),
        owner.data_dir().to_string_lossy().into_owned(),
        owner.collection().to_owned(),
    )?
    .binding;
    let member = EvidenceMember {
        audience: airk_core::read_scope::ReadAudience::Owner,
        index_id,
        roots: vec![TreeRoot {
            source_root_id: source,
            aliases: Vec::new(),
        }],
        selection: MemberSelection {
            index_id,
            arms: vec![ReadArm::below(airk_core::location_selection::Location {
                index_id,
                source_root_id: source,
                path: String::new(),
            })],
            exclude: Vec::new(),
            withheld: Vec::new(),
        },
        included: Vec::new(),
        excluded: Vec::new(),
        repositories: Vec::new(),
        refresh: None,
        operation: MemberOperation::Read {
            request: serde_json::from_value(selectors)?,
            lines,
            binding: BOUND,
            payload_bytes: DEFAULT_REPLY_BYTES,
        },
    };
    restricted(owner, index_id, "")?.scoped_evidence_member(
        binding,
        &member,
        Instant::now() + TIME_LIMIT,
    )
}

#[test]
fn the_worker_read_keeps_t10s_typed_outcomes_and_its_next_page() -> Result<()> {
    use airk_core::{
        agent_assist::tools::AgentToolErrorCode,
        evidence_read::{EvidenceMemberReply, EvidenceRefused, LineSpan, MemberOutput, ReadOutput},
    };
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::create_dir(root.path().join("payments"))?;
    fs::write(
        root.path().join(REQUIREMENTS),
        workbook(&ambiguous_sheets()),
    )?;
    fs::write(root.path().join("policy.pdf"), PDF)?;
    let long = format!("# Long text\n\n{}", "A cited paragraph.\n".repeat(1800));
    fs::write(root.path().join("long.md"), &long)?;
    let owner = Kernel::open_service_collection(root.path(), Some(data.path().into()), "default")?;
    owner.configure_vectors(false)?;
    owner.index()?;
    let index_id = IndexId::from_identity(Incarnation::from_bytes([2; 16]));
    let document = |selectors: Value| -> Result<Value> {
        match member_read(&owner, index_id, selectors, None)? {
            EvidenceMemberReply::Page(page) => match page.output {
                MemberOutput::Read(output) => match *output {
                    ReadOutput::Document(reply) => Ok(serde_json::to_value(*reply)?),
                    ReadOutput::Code(_) => anyhow::bail!("a document is never read as code"),
                },
                MemberOutput::Search(_) | MemberOutput::Overview(_) | MemberOutput::Located(_) => {
                    anyhow::bail!("a read returns read output")
                }
            },
            other => anyhow::bail!("expected a page, got {other:?}"),
        }
    };
    let refused = |selectors: Value, lines: Option<LineSpan>| -> Result<EvidenceMemberReply> {
        member_read(&owner, index_id, selectors, lines)
    };

    // An ambiguous header keeps T10's candidates and gives no cell text.
    let ambiguous = document(json!({
        "path": REQUIREMENTS, "sheet": "Repeated header", "header": "Owner"
    }))?;
    assert_eq!(ambiguous["outcome"], "ambiguous");
    assert_eq!(ambiguous["locations"], json!([]));
    assert_eq!(ambiguous["candidates"].as_array().map(Vec::len), Some(2));

    // A document that needs another page continues with T10's own token.
    let first = document(json!({"path": "long.md"}))?;
    let next = first["continuation"].clone();
    assert!(next.is_string(), "{first}");
    let second = document(json!({"path": "long.md", "continuation": next}))?;
    assert!(
        second["locations"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty())
    );

    // Lines name a place in a document that is stored by lines, and never one
    // in a workbook.
    let span = Some(LineSpan { start: 1, end: 3 });
    let EvidenceMemberReply::Page(page) = refused(json!({"path": "long.md"}), span)? else {
        anyhow::bail!("the lines of a Markdown file open");
    };
    let MemberOutput::Read(output) = page.output else {
        anyhow::bail!("a read returns read output");
    };
    let ReadOutput::Code(lines) = *output else {
        anyhow::bail!("lines were asked for");
    };
    assert_eq!(lines.text, "# Long text\n\nA cited paragraph.");
    assert!(matches!(
        refused(json!({"path": REQUIREMENTS}), span)?,
        EvidenceMemberReply::Refused {
            code: EvidenceRefused::InvalidArguments,
            ..
        }
    ));
    // T10 tells an unsupported format from a path that is not indexed.
    assert!(matches!(
        refused(json!({"path": "policy.pdf"}), None)?,
        EvidenceMemberReply::DocumentRefused {
            code: AgentToolErrorCode::UnsupportedFormat,
            ..
        }
    ));
    assert!(matches!(
        refused(json!({"path": "absent.docx"}), None)?,
        EvidenceMemberReply::Refused {
            code: EvidenceRefused::LocationNotFound,
            ..
        }
    ));
    // A source that changed after publication is T10's `stale`.
    fs::write(root.path().join(REQUIREMENTS), b"changed")?;
    assert!(matches!(
        refused(
            json!({"path": REQUIREMENTS, "sheet": "Stacked", "header": "Status"}),
            None
        )?,
        EvidenceMemberReply::DocumentRefused {
            code: AgentToolErrorCode::Stale,
            ..
        }
    ));
    Ok(())
}
