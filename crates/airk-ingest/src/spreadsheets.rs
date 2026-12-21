// SPDX-License-Identifier: Apache-2.0
//! Bounded SpreadsheetML extraction. No Excel, formula execution or external reads.
use crate::{
    documents::{Extracted, MAX_EXTRACTED, attribute, entity, read_part, require_root, within},
    tables::{append_row, bounded},
};
use airk_core::{
    DocumentLocation, Fact, TableCellEvidence, TableEvidence,
    agent_assist::document::{CellRange, column_letters},
};
use anyhow::{Context, Result, ensure};
use quick_xml::{Reader, events::Event};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Cursor,
};

mod layout;

const MAX_XML: usize = 16 * 1024 * 1024;
const MAX_CELLS: usize = 100_000;
const MAX_FACTS: usize = 10_000;
/// Formula bytes compared with hidden headers in one workbook.
const MAX_COMPARED: usize = 256 * 1024 * 1024;

pub(crate) struct Relationship {
    /// Empty for an external target. Extraction names no file outside the package.
    pub(crate) target: String,
    pub(crate) kind: String,
    external: bool,
}

/// The relationships part that belongs to one package part.
pub(crate) fn relationships_path(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((parent, name)) => format!("{parent}/_rels/{name}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

/// The parts inside the package that a relationships part names.
pub(crate) fn relationships(xml: &str) -> Result<BTreeMap<String, Relationship>> {
    let mut values = declared_relationships(xml)?;
    values.retain(|_, relationship| !relationship.external);
    Ok(values)
}

/// Every declared relationship, external ones by kind only.
pub(crate) fn declared_relationships(xml: &str) -> Result<BTreeMap<String, Relationship>> {
    require_root(xml, b"Relationships")?;
    let mut reader = Reader::from_str(xml);
    let mut values = BTreeMap::new();
    let mut ids = BTreeSet::new();
    loop {
        match reader.read_event()? {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"Relationship" => {
                let id = attribute(&e, b"Id")?.context("missing OOXML relationship ID")?;
                ensure!(
                    !id.is_empty() && ids.insert(id.clone()),
                    "invalid/duplicate OOXML relationship ID"
                );
                let mode = attribute(&e, b"TargetMode")?;
                ensure!(
                    matches!(mode.as_deref(), None | Some("Internal" | "External")),
                    "invalid OOXML relationship target mode"
                );
                let external = mode.as_deref() == Some("External");
                let (target, kind) = if external {
                    (String::new(), attribute(&e, b"Type")?.unwrap_or_default())
                } else {
                    (
                        attribute(&e, b"Target")?.context("missing OOXML relationship target")?,
                        attribute(&e, b"Type")?.context("missing OOXML relationship type")?,
                    )
                };
                let relationship = Relationship {
                    target,
                    kind,
                    external,
                };
                ensure!(
                    values.insert(id, relationship).is_none(),
                    "duplicate OOXML relationship"
                );
            }
            Event::DocType(_) => anyhow::bail!("XLSX DTDs are unsupported"),
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(values)
}

fn part_path(base: &str, target: &str) -> Result<String> {
    ensure!(
        !target.is_empty() && !target.contains(['\\', ':', '\0', '?', '#', '%']),
        "unsupported XLSX relationship path"
    );
    let mut parts: Vec<&str> = if target.starts_with('/') {
        Vec::new()
    } else {
        base.rsplit_once('/')
            .map_or(Vec::new(), |(parent, _)| parent.split('/').collect())
    };
    for part in target.trim_start_matches('/').split('/') {
        match part {
            "" | "." => {}
            ".." => {
                ensure!(parts.pop().is_some(), "XLSX relationship escapes package");
            }
            value => parts.push(value),
        }
    }
    ensure!(!parts.is_empty(), "empty XLSX part path");
    Ok(parts.join("/"))
}

fn read_xml(
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    path: &str,
    total: &mut usize,
) -> Result<String> {
    let text = read_part(archive, path)?;
    *total += text.len();
    within(*total <= MAX_XML, "XLSX parts exceed 16 MiB XML budget")?;
    Ok(text)
}

pub(crate) fn extract(bytes: &[u8]) -> Result<Extracted> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).context("invalid XLSX archive")?;
    within(
        archive.len() <= 10_000,
        "XLSX archive exceeds 10000 entries",
    )?;
    ensure!(
        !archive.has_duplicate_names(),
        "duplicate XLSX archive parts"
    );
    let names: BTreeSet<_> = archive
        .file_names()
        .map(|name| name.map(|name| name.into_owned()))
        .collect::<zip::result::ZipResult<_>>()
        .context("invalid XLSX archive part name")?;
    ensure!(names.len() == archive.len(), "duplicate XLSX archive parts");
    let mut total = 0;
    let workbook_path = if names.contains("_rels/.rels") {
        let root = relationships(&read_xml(&mut archive, "_rels/.rels", &mut total)?)?;
        let offices: Vec<_> = root
            .values()
            .filter(|rel| rel.kind.ends_with("/officeDocument"))
            .collect();
        ensure!(
            offices.len() == 1,
            "XLSX requires one internal workbook relationship"
        );
        part_path("", &offices[0].target)?
    } else {
        "xl/workbook.xml".into()
    };
    let workbook = read_xml(&mut archive, &workbook_path, &mut total)?;
    require_root(&workbook, b"workbook")?;
    let rel_path = relationships_path(&workbook_path);
    let rels = relationships(&read_xml(&mut archive, &rel_path, &mut total)?)?;
    let mut reader = Reader::from_str(&workbook);
    let mut sheets = Vec::new();
    let mut sheet_names = BTreeSet::new();
    let mut date1904 = false;
    loop {
        match reader.read_event()? {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"workbookPr" => {
                date1904 = matches!(attribute(&e, b"date1904")?.as_deref(), Some("1" | "true"))
            }
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"sheet" => {
                let name = attribute(&e, b"name")?.context("XLSX sheet name missing")?;
                ensure!(
                    !name.is_empty() && name.len() <= 256 && sheet_names.insert(name.clone()),
                    "invalid/duplicate XLSX sheet name"
                );
                let id = attribute(&e, b"r:id")?.context("XLSX sheet relationship missing")?;
                let rel = rels
                    .get(&id)
                    .context("XLSX sheet relationship unresolved/external")?;
                ensure!(
                    rel.kind.ends_with("/worksheet"),
                    "XLSX non-worksheet sheet is unsupported"
                );
                let hidden = matches!(
                    attribute(&e, b"state")?.as_deref(),
                    Some("hidden" | "veryHidden")
                );
                sheets.push((name, part_path(&workbook_path, &rel.target)?, hidden));
                within(sheets.len() <= 128, "XLSX exceeds 128 sheets")?;
            }
            Event::DocType(_) => anyhow::bail!("XLSX DTDs are unsupported"),
            Event::Eof => break,
            _ => {}
        }
    }
    ensure!(!sheets.is_empty(), "XLSX workbook has no worksheets");
    let mut shared = Vec::new();
    let mut formats = Vec::new();
    for (suffix, destination) in [("/sharedStrings", 0), ("/styles", 1)] {
        let matches: Vec<_> = rels
            .values()
            .filter(|rel| rel.kind.ends_with(suffix))
            .collect();
        ensure!(matches.len() <= 1, "duplicate XLSX global part");
        if let Some(rel) = matches.first() {
            let xml = read_xml(
                &mut archive,
                &part_path(&workbook_path, &rel.target)?,
                &mut total,
            )?;
            if destination == 0 {
                shared = shared_strings(&xml)?;
            } else {
                formats = styles(&xml)?;
            }
        }
    }
    let mut output = Extracted {
        chunks: Vec::new(),
        facts: Vec::new(),
        semantic_seeds: None,
        language: "xlsx".into(),
        method: "xlsx-worksheet-rows".into(),
        parse_status: "extracted-spreadsheet; formulas-not-evaluated".into(),
    };
    let mut count = 0;
    let mut decoded_bytes = 0usize;
    let mut arranged = Vec::new();
    let mut hidden_headers = BTreeSet::new();
    for (sheet, filename, hidden) in sheets {
        let xml = read_xml(&mut archive, &filename, &mut total)?;
        let rows = worksheet(
            &xml,
            &shared,
            &formats,
            date1904,
            &mut count,
            &mut decoded_bytes,
        )?;
        let mut declared = Vec::new();
        let parts = layout::table_parts(&xml)?;
        if !parts.is_empty() {
            let rels = relationships(&read_xml(
                &mut archive,
                &relationships_path(&filename),
                &mut total,
            )?)?;
            let mut targets = BTreeSet::new();
            for id in parts {
                let rel = rels
                    .get(&id)
                    .context("XLSX table relationship unresolved/external")?;
                ensure!(
                    rel.kind.ends_with("/table"),
                    "XLSX table part is not a table"
                );
                let table = part_path(&filename, &rel.target)?;
                ensure!(targets.insert(table.clone()), "duplicate XLSX table part");
                declared.push(layout::declared_table(&read_xml(
                    &mut archive,
                    &table,
                    &mut total,
                )?)?);
            }
        }
        arranged.push(arrange(sheet, hidden, rows, declared, &mut hidden_headers)?);
    }
    let mut budget = MAX_COMPARED;
    let mut runs = Vec::new();
    for mut sheet in arranged {
        withhold_formulas(&mut sheet.rows, &hidden_headers, &mut budget);
        append_sheet(&mut output, sheet, &mut runs)?;
    }
    append_hidden(&mut output, runs)?;
    ensure!(
        !output.chunks.is_empty(),
        "XLSX contains no stored cell evidence"
    );
    Ok(output)
}

/// One worksheet with its tables resolved, before any text is written.
struct Sheet {
    name: String,
    hidden: bool,
    rows: Rows,
    areas: Vec<layout::Area>,
    owners: layout::Owners,
    /// Labels the workbook shows, by table and column. The only source of header
    /// text for row text, facts and document reads.
    headers: BTreeMap<(usize, usize), String>,
    headers_truncated: BTreeSet<usize>,
}

/// Find each table's header row. A header in a hidden sheet, row or column labels
/// nothing. Its text joins `hidden_headers`, for the formulas that repeat it.
fn arrange(
    name: String,
    hidden: bool,
    rows: Rows,
    declared: Vec<layout::Area>,
    hidden_headers: &mut BTreeSet<String>,
) -> Result<Sheet> {
    let (areas, owners) = layout::areas(&rows, declared)?;
    let mut headers = BTreeMap::new();
    let mut headers_truncated = BTreeSet::new();
    for (index, area) in areas.iter().enumerate() {
        let Some(row) = area.header_row else {
            continue;
        };
        let Some((row_hidden, cells)) = rows.get(&row) else {
            continue;
        };
        for cell in cells {
            if owners.get(&(row, cell.column)) != Some(&index)
                || cell.formula.is_some()
                || cell.value.trim().is_empty()
            {
                continue;
            }
            if hidden || *row_hidden || cell.hidden {
                hidden_headers.extend(spellings(&cell.value));
                continue;
            }
            if cell.value.len() > TableEvidence::MAX_HEADER_BYTES {
                headers_truncated.insert(index);
            }
            headers.insert(
                (index, cell.column),
                bounded(&cell.value, TableEvidence::MAX_HEADER_BYTES),
            );
        }
    }
    Ok(Sheet {
        name,
        hidden,
        rows,
        areas,
        owners,
        headers,
        headers_truncated,
    })
}

/// The ways a formula can spell one text. They leave out case and repeated spaces.
/// The second also leaves out quotes, which Excel doubles in a string and puts
/// before special characters in a column name.
fn spellings(text: &str) -> impl Iterator<Item = String> {
    let fold = |text: &str| -> String {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        // Upper case first, so that every form of a letter folds alike.
        text.chars()
            .flat_map(char::to_uppercase)
            .flat_map(char::to_lowercase)
            .collect()
    };
    [fold(text), fold(&text.replace(['\'', '"'], ""))]
        .into_iter()
        .filter(|text| !text.is_empty())
}

/// Leave out every formula that holds the text of a hidden header anywhere. The
/// cached value stays. A formula that the budget cannot check is left out too.
fn withhold_formulas(rows: &mut Rows, hidden_headers: &BTreeSet<String>, budget: &mut usize) {
    if hidden_headers.is_empty() {
        return;
    }
    for cell in rows.values_mut().flat_map(|(_, cells)| cells) {
        let Some(formula) = cell.formula.as_mut().filter(|text| !text.is_empty()) else {
            continue;
        };
        let cost = formula.len().saturating_mul(hidden_headers.len());
        cell.formula_withheld = match budget.checked_sub(cost) {
            Some(rest) => {
                *budget = rest;
                spellings(formula)
                    .any(|text| hidden_headers.iter().any(|header| text.contains(header)))
            }
            None => true,
        };
        if cell.formula_withheld {
            formula.clear();
        }
    }
}

/// Append each worksheet row once for every table or block it crosses, so cells of
/// side-by-side tables never share headers or text.
fn append_sheet(output: &mut Extracted, sheet: Sheet, runs: &mut Vec<HiddenRun>) -> Result<()> {
    let Sheet {
        name,
        hidden,
        rows,
        areas,
        owners,
        headers,
        headers_truncated,
    } = sheet;
    let tables = areas.iter().filter(|a| a.header_row.is_some()).count();
    for (row, (row_hidden, cells)) in rows {
        let mut parts: Vec<(usize, Vec<TableCellEvidence>)> = Vec::new();
        let mut blanks = Vec::new();
        for mut cell in cells {
            let Some(index) = owners.get(&(row, cell.column)).copied() else {
                blanks.push(cell);
                continue;
            };
            if areas[index].header_row.is_some_and(|header| row > header) {
                cell.header = headers.get(&(index, cell.column)).cloned();
            }
            match parts.iter_mut().find(|(area, _)| *area == index) {
                Some((_, cells)) => cells.push(cell),
                None => parts.push((index, vec![cell])),
            }
        }
        // A stored blank keeps its merge and style evidence inside the block around it.
        for mut blank in blanks {
            if let Some((index, cells)) = parts.iter_mut().find(|(index, _)| {
                let area = &areas[*index];
                (area.start.1..=area.end.1).contains(&blank.column)
            }) {
                if areas[*index].header_row.is_some_and(|header| row > header) {
                    blank.header = headers.get(&(*index, blank.column)).cloned();
                }
                let place = cells.partition_point(|cell| cell.column < blank.column);
                cells.insert(place, blank);
            }
        }
        for (index, cells) in parts {
            let area = &areas[index];
            let row_hidden = hidden || row_hidden;
            let hidden_columns: Vec<_> = cells
                .iter()
                .filter(|cell| (row_hidden || cell.hidden) && layout::stored(cell))
                .map(|cell| cell.column)
                .collect();
            let location = DocumentLocation::WorksheetRow {
                sheet: name.clone(),
                row,
            };
            append_row(
                output,
                TableEvidence {
                    sheet: Some(name.clone()),
                    row,
                    range: Some(CellRange::describe(area.start, area.end)),
                    header_row: area.header_row,
                    header_basis: if area.declared && area.header_row.is_some() {
                        "declared-table-header"
                    } else {
                        "first-nonempty-row-candidate"
                    }
                    .into(),
                    is_header: area.declared && area.header_row == Some(row),
                    hidden: row_hidden,
                    cells,
                    headers_truncated: headers_truncated.contains(&index),
                    ..Default::default()
                },
                location.clone(),
                area.declared || tables == 1,
            )?;
            if let Some(chunk) = output.chunks.last() {
                record_hidden(runs, &hidden_columns, chunk.start_line, location);
            }
        }
    }
    Ok(())
}

/// Consecutive indexed lines that hide the same columns.
struct HiddenRun {
    /// The kind and name of each fact that records them.
    facts: Vec<(&'static str, String)>,
    /// The first and last hidden column.
    columns: (usize, usize),
    lines: (usize, usize),
    location: DocumentLocation,
}

impl HiddenRun {
    fn fact(&self, (kind, name): (&str, String)) -> Fact {
        Fact {
            code: None,
            name,
            kind: kind.into(),
            syntax_kind: "xlsx-hidden-columns".into(),
            start_line: self.lines.0,
            end_line: self.lines.1,
            location: self.location.clone(),
            document: None,
        }
    }
}

/// Record which columns of one indexed line the workbook hides. A run keeps the
/// location of its first line.
fn record_hidden(
    runs: &mut Vec<HiddenRun>,
    columns: &[usize],
    line: usize,
    location: DocumentLocation,
) {
    let (Some(first), Some(last)) = (columns.first(), columns.last()) else {
        return;
    };
    let facts = TableEvidence::hidden_columns(columns.iter().copied());
    if let Some(run) = runs.last_mut()
        && run.lines.1 + 1 == line
        && run.facts == facts
    {
        run.lines.1 = line;
        return;
    }
    runs.push(HiddenRun {
        facts,
        columns: (*first, *last),
        lines: (line, line),
        location,
    });
}

/// Remove one cell fact that repeats its row, searching the rows from the end. The row
/// fact must keep the same column. A workbook without such a fact stays as it is.
fn free_fact(facts: &mut Vec<Fact>) {
    fn cells(fact: &Fact) -> &[TableCellEvidence] {
        let document = fact.document.as_ref();
        let table = document.and_then(|document| document.table.as_ref());
        table.map_or(&[], |table| &table.cells)
    }
    let repeated = (0..facts.len())
        .rev()
        .filter(|row| facts[*row].kind == "table_row")
        .find_map(|row| {
            // The facts of a row's own cells follow its row fact.
            let kept = cells(&facts[row]);
            (row + 1..facts.len())
                .take_while(|index| facts[*index].kind == "table_cell")
                .find(|index| {
                    cells(&facts[*index])
                        .first()
                        .is_some_and(|cell| kept.iter().any(|other| other.column == cell.column))
                })
        });
    if let Some(index) = repeated {
        facts.remove(index);
    }
}

/// Append the visibility facts within the document's fact limit. When ordinary facts
/// fill it, one fact that repeats a kept cell makes room. When the visibility facts do
/// not all fit, the last one says that visibility is unknown from there on.
fn append_hidden(output: &mut Extracted, mut runs: Vec<HiddenRun>) -> Result<()> {
    if !runs.is_empty() && output.facts.len() >= MAX_FACTS {
        free_fact(&mut output.facts);
    }
    let room = MAX_FACTS.saturating_sub(output.facts.len());
    let mut kept = runs.len();
    if runs.iter().map(|run| run.facts.len()).sum::<usize>() > room {
        let mut used = 1;
        kept = runs
            .iter()
            .take_while(|run| {
                used += run.facts.len();
                used <= room
            })
            .count();
    }
    let unknown = runs.drain(kept..).reduce(|mut all, run| {
        all.columns = (
            all.columns.0.min(run.columns.0),
            all.columns.1.max(run.columns.1),
        );
        all.lines.1 = run.lines.1;
        all
    });
    for run in &runs {
        let facts = run.facts.iter().cloned().map(|fact| run.fact(fact));
        output.facts.extend(facts);
    }
    if let Some(run) = unknown {
        output
            .facts
            .push(run.fact(TableEvidence::unknown_columns(run.columns)));
    }
    within(
        output.facts.len() <= MAX_FACTS,
        "document exceeds 10000 facts",
    )
}

fn shared_strings(xml: &str) -> Result<Vec<String>> {
    require_root(xml, b"sst")?;
    let mut reader = Reader::from_str(xml);
    let mut strings = Vec::new();
    let mut value = None::<String>;
    let mut text = false;
    let mut phonetic = false;
    loop {
        match reader.read_event()? {
            Event::Start(e) if e.local_name().as_ref() == b"si" => {
                ensure!(value.is_none(), "nested shared string");
                value = Some(String::new());
            }
            Event::Empty(e) if e.local_name().as_ref() == b"si" => strings.push(String::new()),
            Event::Start(e) if e.local_name().as_ref() == b"rPh" => phonetic = true,
            Event::End(e) if e.local_name().as_ref() == b"rPh" => phonetic = false,
            Event::Start(e) if e.local_name().as_ref() == b"t" => text = !phonetic,
            Event::End(e) if e.local_name().as_ref() == b"t" => text = false,
            Event::Text(e) if text => value
                .as_mut()
                .context("shared text outside string")?
                .push_str(&e.decode()?),
            Event::CData(e) if text => value
                .as_mut()
                .context("shared text outside string")?
                .push_str(&e.decode()?),
            Event::GeneralRef(e) if text => value
                .as_mut()
                .context("shared entity outside string")?
                .push_str(&entity(&e.decode()?)?),
            Event::End(e) if e.local_name().as_ref() == b"si" => {
                strings.push(value.take().context("shared string end without start")?)
            }
            Event::DocType(_) => anyhow::bail!("XLSX DTDs are unsupported"),
            Event::Eof => break,
            _ => {}
        }
        within(
            strings.len() <= MAX_CELLS,
            "XLSX shared-string limit exceeded",
        )?;
    }
    ensure!(value.is_none(), "unterminated shared string");
    Ok(strings)
}

fn styles(xml: &str) -> Result<Vec<(u32, Option<String>)>> {
    require_root(xml, b"styleSheet")?;
    let mut reader = Reader::from_str(xml);
    let mut custom = BTreeMap::new();
    let mut ids = Vec::new();
    let mut cell_xfs = false;
    loop {
        match reader.read_event()? {
            Event::Start(e) if e.local_name().as_ref() == b"cellXfs" => cell_xfs = true,
            Event::End(e) if e.local_name().as_ref() == b"cellXfs" => cell_xfs = false,
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"numFmt" => {
                let id: u32 = attribute(&e, b"numFmtId")?
                    .context("number format ID missing")?
                    .parse()?;
                let code = attribute(&e, b"formatCode")?.context("number format code missing")?;
                ensure!(
                    code.len() <= 1024 && custom.insert(id, code).is_none(),
                    "invalid/duplicate number format"
                );
            }
            Event::Start(e) | Event::Empty(e) if cell_xfs && e.local_name().as_ref() == b"xf" => {
                ids.push(
                    attribute(&e, b"numFmtId")?
                        .unwrap_or_else(|| "0".into())
                        .parse::<u32>()?,
                );
                within(ids.len() <= 10_000, "XLSX style count exceeded")?;
            }
            Event::DocType(_) => anyhow::bail!("XLSX DTDs are unsupported"),
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(ids
        .into_iter()
        .map(|id| (id, custom.get(&id).cloned()))
        .collect())
}

fn address(value: &str) -> Result<(usize, usize)> {
    let split = value.bytes().take_while(u8::is_ascii_uppercase).count();
    ensure!((1..=3).contains(&split), "invalid XLSX cell address");
    let mut column = 0usize;
    for byte in value[..split].bytes() {
        column = column * 26 + usize::from(byte - b'A' + 1);
    }
    ensure!(
        !value[split..].starts_with('0') && value[split..].bytes().all(|b| b.is_ascii_digit()),
        "invalid XLSX row address"
    );
    let row: usize = value[split..].parse().context("invalid XLSX row address")?;
    ensure!(
        (1..=16_384).contains(&column) && (1..=1_048_576).contains(&row),
        "XLSX cell outside worksheet bounds"
    );
    Ok((row, column))
}

#[derive(Default)]
struct Cell {
    address: String,
    kind: String,
    style: Option<usize>,
    value: String,
    value_seen: bool,
    inline: String,
    inline_seen: bool,
    formula: Option<String>,
}
type Rows = BTreeMap<usize, (bool, Vec<TableCellEvidence>)>;

fn worksheet(
    xml: &str,
    shared: &[String],
    formats: &[(u32, Option<String>)],
    date1904: bool,
    count: &mut usize,
    decoded_bytes: &mut usize,
) -> Result<Rows> {
    require_root(xml, b"worksheet")?;
    let mut reader = Reader::from_str(xml);
    reader.config_mut().expand_empty_elements = true;
    let mut rows = Rows::new();
    let mut row = 0usize;
    let mut in_row = false;
    let mut column = 0;
    let mut cell = None::<Cell>;
    let mut text_kind = 0;
    let mut phonetic = false;
    let mut merges = Vec::new();
    let mut hidden_columns = Vec::new();
    let mut path: Vec<Vec<u8>> = Vec::new();
    let mut sheet_data_seen = false;
    loop {
        let event = reader.read_event()?;
        let opening = match &event {
            Event::Start(element) => Some(element.local_name().as_ref().to_vec()),
            _ => None,
        };
        let closing = matches!(&event, Event::End(_));
        let parent = path.last().map(Vec::as_slice);
        match event {
            Event::Start(e) if e.local_name().as_ref() == b"sheetData" => {
                ensure!(
                    parent == Some(b"worksheet".as_slice()) && !sheet_data_seen,
                    "invalid/duplicate XLSX sheetData"
                );
                sheet_data_seen = true;
            }
            Event::Start(e)
                if parent == Some(b"cols".as_slice()) && e.local_name().as_ref() == b"col" =>
            {
                if matches!(attribute(&e, b"hidden")?.as_deref(), Some("1" | "true")) {
                    let first: usize = attribute(&e, b"min")?
                        .context("XLSX hidden column start missing")?
                        .parse()?;
                    let last: usize = attribute(&e, b"max")?
                        .context("XLSX hidden column end missing")?
                        .parse()?;
                    ensure!(
                        (1..=last).contains(&first) && last <= 16_384,
                        "invalid XLSX hidden columns"
                    );
                    hidden_columns.push(first..=last);
                    within(
                        hidden_columns.len() <= 1_024,
                        "XLSX hidden column limit exceeded",
                    )?;
                }
            }
            Event::Start(e) if e.local_name().as_ref() == b"row" => {
                ensure!(
                    !in_row && parent == Some(b"sheetData".as_slice()),
                    "XLSX row outside sheetData or nested row"
                );
                row = attribute(&e, b"r")?
                    .map(|n| n.parse())
                    .transpose()?
                    .unwrap_or(row + 1);
                ensure!((1..=1_048_576).contains(&row), "invalid XLSX row");
                let hidden = matches!(attribute(&e, b"hidden")?.as_deref(), Some("1" | "true"));
                ensure!(
                    rows.insert(row, (hidden, Vec::new())).is_none(),
                    "duplicate XLSX row"
                );
                within(rows.len() <= 10_000, "XLSX row limit exceeded")?;
                in_row = true;
                column = 0;
            }
            Event::End(e) if e.local_name().as_ref() == b"row" => {
                ensure!(cell.is_none(), "unterminated XLSX cell");
                in_row = false;
            }
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"mergeCell" => {
                ensure!(
                    parent == Some(b"mergeCells".as_slice()),
                    "XLSX merged range outside mergeCells"
                );
                let value = attribute(&e, b"ref")?.context("missing merged range")?;
                let (start, end) = value.split_once(':').context("invalid merged range")?;
                let (r1, c1) = address(start)?;
                let (r2, c2) = address(end)?;
                ensure!(
                    r1 <= r2 && c1 <= c2 && merges.len() < 10_000,
                    "invalid/excess XLSX merged ranges"
                );
                merges.push((r1, c1, r2, c2, value));
            }
            Event::Start(e) if e.local_name().as_ref() == b"c" => {
                ensure!(
                    in_row && cell.is_none() && parent == Some(b"row".as_slice()),
                    "XLSX cell outside row/nested cell"
                );
                let cell_address = attribute(&e, b"r")?
                    .unwrap_or_else(|| format!("{}{row}", column_letters(column + 1)));
                let (cell_row, cell_column) = address(&cell_address)?;
                ensure!(
                    cell_row == row && cell_column > column,
                    "XLSX cell address differs from row or is duplicated/unordered"
                );
                column = cell_column;
                *count += 1;
                within(*count <= MAX_CELLS, "XLSX cell limit exceeded")?;
                cell = Some(Cell {
                    address: cell_address,
                    kind: attribute(&e, b"t")?.unwrap_or_else(|| "n".into()),
                    style: attribute(&e, b"s")?.map(|n| n.parse()).transpose()?,
                    ..Default::default()
                });
            }
            Event::Empty(e) if e.local_name().as_ref() == b"c" => {
                ensure!(in_row && cell.is_none(), "empty XLSX cell outside row");
                let cell_address = attribute(&e, b"r")?
                    .unwrap_or_else(|| format!("{}{row}", column_letters(column + 1)));
                let (cell_row, cell_column) = address(&cell_address)?;
                ensure!(
                    cell_row == row && cell_column > column,
                    "invalid empty XLSX cell address"
                );
                column = cell_column;
                *count += 1;
                within(*count <= MAX_CELLS, "XLSX cell limit exceeded")?;
            }
            Event::Start(e) if e.local_name().as_ref() == b"rPh" => phonetic = true,
            Event::End(e) if e.local_name().as_ref() == b"rPh" => phonetic = false,
            Event::Start(e) if e.local_name().as_ref() == b"is" => {
                let cell = cell.as_mut().context("inline string outside XLSX cell")?;
                ensure!(
                    parent == Some(b"c".as_slice())
                        && cell.kind == "inlineStr"
                        && !cell.inline_seen
                        && !cell.value_seen,
                    "invalid/duplicate XLSX inline string"
                );
                cell.inline_seen = true;
            }
            Event::Start(e) if e.local_name().as_ref() == b"v" => {
                let cell = cell.as_mut().context("value outside XLSX cell")?;
                ensure!(
                    parent == Some(b"c".as_slice())
                        && !cell.value_seen
                        && !cell.inline_seen
                        && text_kind == 0,
                    "invalid/duplicate XLSX cell value"
                );
                cell.value_seen = true;
                text_kind = 1;
            }
            Event::Start(e) if e.local_name().as_ref() == b"t" && !phonetic => {
                ensure!(
                    cell.as_ref().is_some_and(|cell| cell.inline_seen) && text_kind == 0,
                    "XLSX text outside inline string or nested text"
                );
                text_kind = 2;
            }
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"f" => {
                let cell = cell.as_mut().context("formula outside XLSX cell")?;
                ensure!(
                    parent == Some(b"c".as_slice())
                        && cell.formula.is_none()
                        && cell.kind != "inlineStr"
                        && text_kind == 0,
                    "invalid/duplicate XLSX formula"
                );
                cell.formula = Some(String::new());
                text_kind = 3;
            }
            Event::End(e) if matches!(e.local_name().as_ref(), b"v" | b"t" | b"f") => text_kind = 0,
            Event::Text(e) if text_kind > 0 => push_text(
                cell.as_mut().context("text outside XLSX cell")?,
                text_kind,
                &e.decode()?,
            ),
            Event::CData(e) if text_kind > 0 => push_text(
                cell.as_mut().context("text outside XLSX cell")?,
                text_kind,
                &e.decode()?,
            ),
            Event::GeneralRef(e) if text_kind > 0 => push_text(
                cell.as_mut().context("entity outside XLSX cell")?,
                text_kind,
                &entity(&e.decode()?)?,
            ),
            Event::End(e) if e.local_name().as_ref() == b"c" => {
                let cell = cell.take().context("XLSX cell end without start")?;
                let decoded = decode_cell(cell, shared, formats, date1904)?;
                *decoded_bytes = decoded_bytes
                    .saturating_add(decoded.value.len())
                    .saturating_add(decoded.formula.as_ref().map_or(0, String::len))
                    .saturating_add(decoded.number_format.as_ref().map_or(0, String::len))
                    .saturating_add(decoded.address.as_ref().map_or(0, String::len));
                within(
                    *decoded_bytes <= MAX_EXTRACTED,
                    "XLSX decoded cell text exceeds 32 MiB",
                )?;
                rows.get_mut(&row)
                    .context("XLSX row missing")?
                    .1
                    .push(decoded);
                text_kind = 0;
            }
            Event::DocType(_) => anyhow::bail!("XLSX DTDs are unsupported"),
            Event::Eof => break,
            _ => {}
        }
        if let Some(name) = opening {
            path.push(name);
        }
        if closing {
            path.pop().context("unmatched XLSX closing element")?;
        }
    }
    ensure!(
        cell.is_none() && !in_row && path.is_empty(),
        "unterminated XLSX row/cell"
    );
    for cell in rows.values_mut().flat_map(|(_, cells)| cells) {
        cell.hidden = hidden_columns
            .iter()
            .any(|columns| columns.contains(&cell.column));
    }
    // Only annotate actual stored cells; never expand sparse or merged ranges.
    let mut merge_checks = 0usize;
    for (row, (_, cells)) in &mut rows {
        for cell in cells {
            for (r1, c1, r2, c2, range) in &merges {
                merge_checks += 1;
                within(
                    merge_checks <= 2_000_000,
                    "XLSX merge lookup budget exceeded",
                )?;
                if (*r1..=*r2).contains(row) && (*c1..=*c2).contains(&cell.column) {
                    ensure!(
                        cell.merged_range.is_none(),
                        "overlapping XLSX merged ranges"
                    );
                    cell.merged_range = Some(range.clone());
                    // The range width belongs to its anchor, not every stored continuation.
                    cell.column_span = if *row == *r1 && cell.column == *c1 {
                        c2 - c1 + 1
                    } else {
                        1
                    };
                }
            }
        }
    }
    Ok(rows)
}

fn push_text(cell: &mut Cell, kind: u8, text: &str) {
    match kind {
        1 => cell.value.push_str(text),
        2 => cell.inline.push_str(text),
        3 => cell
            .formula
            .as_mut()
            .expect("formula started")
            .push_str(text),
        _ => {}
    }
}

fn decode_cell(
    cell: Cell,
    shared: &[String],
    formats: &[(u32, Option<String>)],
    date1904: bool,
) -> Result<TableCellEvidence> {
    let (_, column) = address(&cell.address)?;
    let value = match cell.kind.as_str() {
        "s" | "b"
            if !cell.value_seen || (cell.formula.is_some() && cell.value.trim().is_empty()) =>
        {
            String::new()
        }
        "s" => shared
            .get(cell.value.trim().parse::<usize>()?)
            .context("XLSX shared-string index outside inventory")?
            .clone(),
        "inlineStr" => cell.inline,
        "b" => match cell.value.trim() {
            "1" => "true".into(),
            "0" => "false".into(),
            _ => anyhow::bail!("invalid XLSX boolean"),
        },
        "n" | "str" | "e" | "d" => cell.value,
        _ => anyhow::bail!("unsupported XLSX cell type"),
    };
    let format = cell
        .style
        .map(|style| formats.get(style).context("XLSX style outside inventory"))
        .transpose()?;
    let normalized_value = format
        .filter(|(id, custom)| cell.kind == "n" && custom.is_none() && matches!(id, 14..=17 | 22))
        .and_then(|_| excel_date(&value, date1904));
    Ok(TableCellEvidence {
        column,
        address: Some(cell.address),
        cached_value: cell.formula.is_some()
            && cell.value_seen
            && (cell.kind == "str" || !value.trim().is_empty()),
        value,
        value_type: cell.kind,
        formula: cell.formula,
        column_span: 1,
        number_format: format.map(|(id, custom)| {
            format!(
                "{};date-system={}",
                custom
                    .as_deref()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("builtin:{id}")),
                if date1904 { "1904" } else { "1900" }
            )
        }),
        normalized_value,
        ..Default::default()
    })
}

/// Explicit built-in calendar formats only. Excel's fictitious 1900 leap day stays raw.
fn excel_date(value: &str, date1904: bool) -> Option<String> {
    let serial = value.parse::<f64>().ok()?;
    if !serial.is_finite() || !(0.0..=2_958_465.0).contains(&serial) {
        return None;
    }
    let mut days = serial.floor() as usize;
    let epoch_year = if date1904 { 1904 } else { 1900 };
    if !date1904 {
        if days == 0 || days == 60 {
            return None;
        }
        days -= if days > 60 { 2 } else { 1 };
    }
    // Prefix day counts and a bounded binary search avoid thousands of iterations
    // per distant date in a worksheet containing many date-formatted numeric cells.
    let before_year = |year: usize| {
        let previous = year - 1;
        previous * 365 + previous / 4 - previous / 100 + previous / 400
    };
    let absolute = before_year(epoch_year) + days;
    if absolute >= before_year(10_000) {
        return None;
    }
    let mut year = epoch_year;
    let mut upper = 10_000;
    while year + 1 < upper {
        let middle = year + (upper - year) / 2;
        if before_year(middle) <= absolute {
            year = middle;
        } else {
            upper = middle;
        }
    }
    days = absolute - before_year(year);
    let months = [
        31,
        if leap(year) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 1;
    for length in months {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    Some(format!("{year:04}-{month:02}-{:02}", days + 1))
}
fn leap(year: usize) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn workbook(sheet: &str) -> Result<Vec<u8>> {
        workbook_with(sheet, &[])
    }

    fn workbook_with(sheet: &str, extra: &[(&str, &str)]) -> Result<Vec<u8>> {
        package("visible", sheet, extra)
    }

    /// A workbook of one sheet, with its visibility as Excel spells it. The sheet's
    /// name makes every row but a declared header a requirement, with a fact of its own.
    fn package(state: &str, sheet: &str, extra: &[(&str, &str)]) -> Result<Vec<u8>> {
        package_named("Requirements", state, sheet, extra)
    }

    /// A workbook whose sheet name adds no facts, for tests that count them.
    fn plain_workbook(sheet: &str, extra: &[(&str, &str)]) -> Result<Vec<u8>> {
        package_named("Data", "visible", sheet, extra)
    }

    fn package_named(
        name: &str,
        state: &str,
        sheet: &str,
        extra: &[(&str, &str)],
    ) -> Result<Vec<u8>> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let names = format!(
            r#"<workbook xmlns:r="r"><sheets><sheet name="{name}" r:id="r1" state="{state}"/></sheets></workbook>"#
        );
        for (name, content) in [
            ("xl/workbook.xml", names.as_str()),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<Relationships><Relationship Id="r1" Type="o/worksheet" Target="worksheets/sheet7.xml"/><Relationship Id="s" Type="o/sharedStrings" Target="sharedStrings.xml"/><Relationship Id="f" Type="o/styles" Target="styles.xml"/></Relationships>"#,
            ),
            (
                "xl/sharedStrings.xml",
                r#"<sst><si><r><t>Ident</t></r><rPh><t>ignored pronunciation</t></rPh><r><t>ifier</t></r></si><si><t>Requirement</t></si></sst>"#,
            ),
            (
                "xl/styles.xml",
                r#"<styleSheet><cellXfs><xf numFmtId="0"/><xf numFmtId="14"/></cellXfs></styleSheet>"#,
            ),
            ("xl/worksheets/sheet7.xml", sheet),
        ]
        .iter()
        .chain(extra)
        {
            let (name, content) = (*name, *content);
            writer.start_file(name, zip::write::SimpleFileOptions::default())?;
            writer.write_all(content.as_bytes())?;
        }
        Ok(writer.finish()?.into_inner())
    }

    #[test]
    fn legacy_zip_names_preserve_evidence_and_duplicate_parts_fail_early() -> Result<()> {
        fn archive(names: &[&str]) -> Result<Vec<u8>> {
            let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
            for name in names {
                writer.start_file(*name, zip::write::SimpleFileOptions::default())?;
                writer.write_all(b"<root/>")?;
            }
            Ok(writer.finish()?.into_inner())
        }
        let base = workbook(
            r#"<worksheet><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Requirement</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>The service must respond.</t></is></c></row></sheetData></worksheet>"#,
        )?;
        let reference = extract(&base)?;
        let mut writer = zip::ZipWriter::new_append(Cursor::new(base))?;
        writer.start_file("\u{e9}.xml", zip::write::SimpleFileOptions::default())?;
        writer.write_all(b"<root/>")?;
        let mut legacy = writer.finish()?.into_inner();
        let offsets: Vec<_> = legacy
            .windows(2)
            .enumerate()
            .filter_map(|(i, bytes)| (bytes == [0xc3, 0xa9]).then_some(i))
            .collect();
        assert_eq!(offsets.len(), 2);
        for offset in offsets {
            // Convert the extra member name to valid CP437 in both headers.
            let flags = if &legacy[offset - 30..offset - 26] == b"PK\x03\x04" {
                offset - 24
            } else {
                assert_eq!(&legacy[offset - 46..offset - 42], b"PK\x01\x02");
                offset - 38
            };
            legacy[flags + 1] &= !0x08; // Clear the UTF-8 filename flag.
            legacy[offset..offset + 2].copy_from_slice(&[0x82, b'x']);
        }
        let result = extract(&legacy)?;
        assert_eq!(
            result.chunks.iter().map(|c| &c.text).collect::<Vec<_>>(),
            reference.chunks.iter().map(|c| &c.text).collect::<Vec<_>>()
        );
        assert_eq!(
            serde_json::to_value(result.facts)?,
            serde_json::to_value(reference.facts)?
        );

        let mut duplicate = archive(&["a.xml", "b.xml"])?;
        let offsets: Vec<_> = duplicate
            .windows(5)
            .enumerate()
            .filter_map(|(i, bytes)| (bytes == b"b.xml").then_some(i))
            .collect();
        assert_eq!(offsets.len(), 2);
        for offset in offsets {
            duplicate[offset] = b'a';
        }
        assert!(
            format!(
                "{:#}",
                extract(&duplicate).err().expect("duplicate part must fail")
            )
            .contains("duplicate XLSX archive parts")
        );
        Ok(())
    }

    #[test]
    fn requirements_keep_headers_addresses_dates_and_stored_formula_evidence() -> Result<()> {
        let bytes = workbook(
            r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row><row r="4"><c r="A4" t="inlineStr"><is><t>REQ-9</t></is></c><c r="B4" t="inlineStr"><is><r><t>The service must respond in at most </t></r><r><t>200 ms.</t></r></is></c><c r="C4" s="1"><v>61</v></c><c r="D4"><f>SUM(1,1)</f><v>2</v></c><c r="E4"><f t="shared" si="0"/> </c></row></sheetData><mergeCells><mergeCell ref="A4:A5"/></mergeCells></worksheet>"#,
        )?;
        let result = extract(&bytes)?;
        assert_eq!(result.chunks.len(), 2);
        let row = result
            .facts
            .iter()
            .find(|f| {
                f.kind == "table_row"
                    && matches!(&f.location, DocumentLocation::WorksheetRow { row: 4, .. })
            })
            .expect("row evidence");
        let table = row.document.as_ref().unwrap().table.as_ref().unwrap();
        assert!(!table.hidden);
        assert_eq!(table.sheet.as_deref(), Some("Requirements"));
        assert_eq!(table.cells[0].header.as_deref(), Some("Identifier"));
        assert_eq!(table.cells[0].address.as_deref(), Some("A4"));
        assert!(
            result.facts.iter().any(|fact| {
                fact.kind == "table_cell"
                    && fact.name.starts_with("B4 ")
                    && fact.name.contains("200 ms")
            }),
            "header-mapped cells remain searchable by their A1 address"
        );
        assert_eq!(table.cells[0].merged_range.as_deref(), Some("A4:A5"));
        assert_eq!(table.cells[2].value, "61");
        assert_eq!(
            table.cells[2].normalized_value.as_deref(),
            Some("1900-03-01")
        );
        assert_eq!(table.cells[3].formula.as_deref(), Some("SUM(1,1)"));
        assert!(table.cells[3].cached_value);
        assert_eq!(table.cells[4].formula.as_deref(), Some(""));
        assert!(!table.cells[4].cached_value);
        assert!(result.chunks[1].text.contains("no cached result"));
        let requirement = result
            .facts
            .iter()
            .find(|f| {
                f.kind == "requirement"
                    && f.document
                        .as_ref()
                        .is_some_and(|d| d.requirement_id.as_deref() == Some("REQ-9"))
            })
            .expect("requirement");
        assert!(
            requirement
                .document
                .as_ref()
                .unwrap()
                .quantities
                .iter()
                .any(|q| q.value == "200" && q.comparator == "lte")
        );
        assert_eq!(
            result
                .facts
                .iter()
                .filter(|f| f.kind == "table_cell")
                .count(),
            7
        );
        Ok(())
    }

    #[test]
    fn empty_sparse_rows_and_cells_preserve_coordinates_without_expansion() -> Result<()> {
        let result = extract(&workbook(
            r#"<worksheet><sheetData><row r="99"/><row><c/><c t="inlineStr"><is><t>needle</t></is></c></row><row r="1048576"><c r="XFD1048576" t="inlineStr"><is><t>last</t></is></c></row></sheetData></worksheet>"#,
        )?)?;
        assert_eq!(result.chunks.len(), 2);
        assert!(matches!(
            &result.chunks[0].location,
            DocumentLocation::WorksheetRow { row: 100, .. }
        ));
        assert!(
            result
                .facts
                .iter()
                .filter_map(|f| f.document.as_ref()?.table.as_ref())
                .flat_map(|t| &t.cells)
                .any(|c| c.address.as_deref() == Some("B100"))
        );
        assert!(matches!(
            &result.chunks[1].location,
            DocumentLocation::WorksheetRow { row: 1048576, .. }
        ));
        Ok(())
    }

    #[test]
    fn malformed_packages_cells_and_paths_fail_closed() -> Result<()> {
        for xml in [
            r#"<worksheet><sheetData><row><c t="s"><v>9</v></c></row></sheetData></worksheet>"#,
            r#"<worksheet><sheetData><row r="1"><c r="A2"><v>1</v></c></row></sheetData></worksheet>"#,
            r#"<worksheet><sheetData><row><c r="A1"><v>1</v></c><c r="A1"/></row></sheetData></worksheet>"#,
            r#"<!DOCTYPE worksheet SYSTEM 'file:///private'><worksheet/>"#,
            r#"<worksheet><sheetData><row><c><v>1</v></c></row></sheetData>"#,
            r#"<comments><sheetData><row><c><v>1</v></c></row></sheetData></comments>"#,
            r#"<worksheet><row><c><v>1</v></c></row></worksheet>"#,
            r#"<worksheet><sheetData><row><c><v>1</v><v>2</v></c></row></sheetData></worksheet>"#,
            r#"<worksheet><sheetData><row><c><f>1+1</f><f>2+2</f><v>4</v></c></row></sheetData></worksheet>"#,
            r#"<worksheet><sheetData><row><c t="inlineStr"><v>wrong</v><is><t>value</t></is></c></row></sheetData></worksheet>"#,
        ] {
            assert!(extract(&workbook(xml)?).is_err(), "{xml}");
        }
        assert!(part_path("xl/workbook.xml", "../../private.xml").is_err());
        assert!(part_path("xl/workbook.xml", "https://example.com/x.xml").is_err());
        assert_eq!(
            part_path("xl/workbook.xml", "../worksheets/a.xml")?,
            "worksheets/a.xml"
        );
        assert!(address("A01").is_err());
        assert!(address("XFE1").is_err());
        assert!(relationships(r#"<Relationships><Relationship Id="r1" TargetMode="External" Target="https://example.com" Type="o/worksheet"/><Relationship Id="r1" Target="sheet.xml" Type="o/worksheet"/></Relationships>"#).is_err());
        assert!(relationships(r#"<Relationships><Relationship Id="r1" TargetMode="unknown" Target="sheet.xml" Type="o/worksheet"/></Relationships>"#).is_err());
        assert!(shared_strings("<comments><si><t>wrong part</t></si></comments>").is_err());
        assert!(styles("<comments><cellXfs><xf numFmtId=\"14\"/></cellXfs></comments>").is_err());
        Ok(())
    }

    #[test]
    fn formula_cache_presence_distinguishes_empty_text_missing_and_empty_numeric_results()
    -> Result<()> {
        let result = extract(&workbook(
            r#"<worksheet><sheetData><row r="1"><c r="A1" t="str"><f>IF(1=1,&quot;&quot;,&quot;x&quot;)</f><v/></c><c r="B1" t="b"><f>TRUE()</f></c><c r="C1"><f>1+1</f><v/></c><c r="D1" t="str"><f>&quot;text&quot;</f></c><c r="E1" t="b"><f>TRUE()</f><v>1</v></c></row></sheetData></worksheet>"#,
        )?)?;
        let table = result
            .facts
            .iter()
            .find(|fact| fact.kind == "table_row")
            .unwrap()
            .document
            .as_ref()
            .unwrap()
            .table
            .as_ref()
            .unwrap();
        assert!(table.cells[0].cached_value);
        assert!(table.cells[0].value.is_empty());
        assert!(!table.cells[1].cached_value);
        assert!(!table.cells[2].cached_value);
        assert!(!table.cells[3].cached_value);
        assert!(table.cells[4].cached_value);
        assert_eq!(table.cells[4].value, "true");
        assert!(table.cells.iter().all(|cell| cell.formula.is_some()));
        Ok(())
    }

    #[test]
    fn merged_continuations_do_not_extend_the_range_from_their_own_columns() -> Result<()> {
        let result = extract(&workbook(
            r#"<worksheet><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>anchor</t></is></c></row><row r="2"><c r="B2" t="inlineStr"><is><t>stored continuation</t></is></c></row></sheetData><mergeCells><mergeCell ref="A1:C2"/></mergeCells></worksheet>"#,
        )?)?;
        let cell = |row| {
            result.facts.iter().find(|fact| fact.kind == "table_row" && matches!(fact.location,DocumentLocation::WorksheetRow {row:r,..} if r==row)).unwrap().document.as_ref().unwrap().table.as_ref().unwrap().cells.first().unwrap()
        };
        assert_eq!(cell(1).column_span, 3);
        assert_eq!(cell(2).column_span, 1);
        assert_eq!(cell(2).merged_range.as_deref(), Some("A1:C2"));
        assert_eq!(cell(2).value, "stored continuation");
        Ok(())
    }

    #[test]
    fn excel_calendar_evidence_handles_both_epochs_without_inventing_leap_day() {
        assert_eq!(excel_date("1", false).as_deref(), Some("1900-01-01"));
        assert_eq!(excel_date("59", false).as_deref(), Some("1900-02-28"));
        assert_eq!(excel_date("60", false), None);
        assert_eq!(excel_date("61", false).as_deref(), Some("1900-03-01"));
        assert_eq!(excel_date("0", true).as_deref(), Some("1904-01-01"));
        assert_eq!(excel_date("NaN", true), None);
        assert_eq!(excel_date("2958465", false).as_deref(), Some("9999-12-31"));
        assert_eq!(excel_date("2958465", true), None);
    }

    #[test]
    fn cdata_preserves_literal_cell_text_and_shared_strings() -> Result<()> {
        assert_eq!(
            shared_strings("<sst><si><t><![CDATA[stored & literal <text>]]></t></si></sst>")?,
            vec!["stored & literal <text>"]
        );
        let rows = worksheet(
            "<worksheet><sheetData><row><c t=\"inlineStr\"><is><t><![CDATA[cell & literal <text>]]></t></is></c></row></sheetData></worksheet>",
            &[],
            &[],
            false,
            &mut 0,
            &mut 0,
        )?;
        assert_eq!(rows[&1].1[0].value, "cell & literal <text>");
        Ok(())
    }

    #[test]
    fn blank_styled_rows_do_not_steal_headers_and_text_is_not_a_calendar_serial() -> Result<()> {
        let result = extract(&workbook(
            r#"<worksheet><sheetData><row r="1"><c r="A1" s="0"/></row><row r="2"><c r="A2" t="inlineStr"><is><t>Identifier</t></is></c></row><row r="3"><c r="A3" t="str" s="1"><v>61</v></c><c r="B3" s="1"><v>61</v></c></row></sheetData></worksheet>"#,
        )?)?;
        let table = result
            .facts
            .iter()
            .find(|fact| {
                fact.kind == "table_row"
                    && matches!(fact.location, DocumentLocation::WorksheetRow { row: 3, .. })
            })
            .unwrap()
            .document
            .as_ref()
            .unwrap()
            .table
            .as_ref()
            .unwrap();
        assert_eq!(table.cells[0].header.as_deref(), Some("Identifier"));
        assert!(table.cells[0].normalized_value.is_none());
        assert_eq!(
            table.cells[1].normalized_value.as_deref(),
            Some("1900-03-01")
        );
        Ok(())
    }

    #[test]
    fn shared_string_expansion_is_capped_during_cell_decoding() {
        let shared = vec!["original fixture ".repeat(500_000)];
        let xml = r#"<worksheet><sheetData><row><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>0</v></c><c r="C1" t="s"><v>0</v></c><c r="D1" t="s"><v>0</v></c><c r="E1" t="s"><v>0</v></c></row></sheetData></worksheet>"#;
        let error = worksheet(xml, &shared, &[], false, &mut 0, &mut 0).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("decoded cell text exceeds 32 MiB")
        );
    }

    #[test]
    fn long_worksheet_headers_are_bounded_with_visible_truncation() -> Result<()> {
        let label = "original unicode β ".repeat(100);
        let sheet = format!(
            r#"<worksheet><sheetData><row r="1"><c t="inlineStr"><is><t>{label}</t></is></c></row><row r="2"><c t="inlineStr"><is><t>value</t></is></c></row></sheetData></worksheet>"#
        );
        let result = extract(&workbook(&sheet)?)?;
        let details = result
            .facts
            .iter()
            .find(|fact| {
                fact.kind == "table_row"
                    && matches!(fact.location, DocumentLocation::WorksheetRow { row: 2, .. })
            })
            .unwrap()
            .document
            .as_ref()
            .unwrap();
        let table = details.table.as_ref().unwrap();
        assert!(table.headers_truncated && details.details_truncated);
        assert!(table.cells[0].header.as_ref().unwrap().len() <= TableEvidence::MAX_HEADER_BYTES);
        assert!(result.chunks[0].text.contains(label.trim_end()));
        Ok(())
    }

    /// A sheet from its rows of text cells, each given as an address and a value.
    fn grid(rows: &[&[(&str, &str)]]) -> String {
        let mut body = String::new();
        for cells in rows {
            let row = cells[0].0.trim_start_matches(char::is_alphabetic);
            body.push_str(&format!(r#"<row r="{row}">"#));
            for (address, value) in *cells {
                body.push_str(&format!(
                    r#"<c r="{address}" t="inlineStr"><is><t>{value}</t></is></c>"#
                ));
            }
            body.push_str("</row>");
        }
        format!("<worksheet><sheetData>{body}</sheetData></worksheet>")
    }

    /// The sheet, with a reference to each table part by relationship ID.
    fn holding(sheet: &str, tables: &[&str]) -> String {
        let parts: String = tables
            .iter()
            .map(|id| format!(r#"<tablePart r:id="{id}"/>"#))
            .collect();
        sheet.replace(
            "</worksheet>",
            &format!("<tableParts>{parts}</tableParts></worksheet>"),
        )
    }

    /// The columns recorded as hidden, with the indexed lines they cover.
    fn hidden(result: &Extracted) -> Vec<(&str, usize, usize)> {
        result
            .facts
            .iter()
            .filter(|fact| fact.kind == "hidden_cells")
            .map(|fact| (fact.name.as_str(), fact.start_line, fact.end_line))
            .collect()
    }

    /// Each indexed row as its first cell, table range and header row.
    fn layout(result: &Extracted) -> Vec<(&str, &str, Option<usize>)> {
        result
            .facts
            .iter()
            .filter(|fact| fact.kind == "table_row")
            .map(|fact| {
                let table = fact.document.as_ref().unwrap().table.as_ref().unwrap();
                (
                    table.cells[0].address.as_deref().unwrap(),
                    table.range.as_deref().unwrap(),
                    table.header_row,
                )
            })
            .collect()
    }

    #[test]
    fn blank_rows_and_columns_separate_tables_and_titles_join_the_table_below() -> Result<()> {
        let stacked = extract(&workbook(&grid(&[
            &[("A1", "ID"), ("B1", "Status")],
            &[("A2", "PAY-1"), ("B2", "Open")],
            &[("A4", "ID"), ("B4", "Owner")],
            &[("A5", "PAY-2"), ("B5", "Avery")],
        ]))?)?;
        assert_eq!(
            layout(&stacked),
            [
                ("A1", "A1:B2", Some(1)),
                ("A2", "A1:B2", Some(1)),
                ("A4", "A4:B5", Some(4)),
                ("A5", "A4:B5", Some(4)),
            ]
        );
        // Two undeclared tables leave the header uncertain, so text uses addresses.
        assert!(stacked.chunks[3].text.contains("B5: Avery"));

        let beside = extract(&workbook(&grid(&[
            &[
                ("A1", "ID"),
                ("B1", "Status"),
                ("D1", "ID"),
                ("E1", "Owner"),
            ],
            &[
                ("A2", "PAY-1"),
                ("B2", "Open"),
                ("D2", "PAY-2"),
                ("E2", "Avery"),
            ],
        ]))?)?;
        assert_eq!(
            layout(&beside),
            [
                ("A1", "A1:B2", Some(1)),
                ("D1", "D1:E2", Some(1)),
                ("A2", "A1:B2", Some(1)),
                ("D2", "D1:E2", Some(1)),
            ]
        );
        assert!(!beside.chunks[2].text.contains("PAY-2"));

        // The title and the set-apart header belong to the one table below them.
        let titled = extract(&workbook(&grid(&[
            &[("A1", "Payment requirements")],
            &[("A3", "ID"), ("B3", "Status")],
            &[("A5", "PAY-1"), ("B5", "Open")],
            &[("A6", "PAY-2"), ("B6", "Done")],
        ]))?)?;
        assert_eq!(
            layout(&titled),
            [
                ("A1", "A1:B6", Some(3)),
                ("A3", "A1:B6", Some(3)),
                ("A5", "A1:B6", Some(3)),
                ("A6", "A1:B6", Some(3)),
            ]
        );
        assert!(titled.chunks[2].text.contains("Status: Open"));

        // Nothing shows which table a lone row under another one continues.
        let trailing = extract(&workbook(&grid(&[
            &[("A1", "ID"), ("B1", "Status")],
            &[("A2", "PAY-1"), ("B2", "Open")],
            &[("A4", "PAY-2"), ("B4", "Done")],
        ]))?)?;
        assert_eq!(layout(&trailing)[2], ("A4", "A4:B4", None));
        Ok(())
    }

    #[test]
    fn a_declared_table_supplies_its_own_range_and_header() -> Result<()> {
        let sheet = holding(
            &grid(&[
                &[("A1", "Draft"), ("B1", "Totals")],
                &[("A2", "ID"), ("B2", "Status")],
                &[("A3", "PAY-1"), ("B3", "Open")],
            ]),
            &["t"],
        );
        let part = |table: &str| {
            workbook_with(
                &sheet,
                &[
                    (
                        "xl/worksheets/_rels/sheet7.xml.rels",
                        r#"<Relationships><Relationship Id="t" Type="o/table" Target="../tables/table1.xml"/></Relationships>"#,
                    ),
                    ("xl/tables/table1.xml", table),
                ],
            )
        };
        let result = extract(&part(r#"<table name="Payments" ref="A2:B3"/>"#)?)?;
        assert_eq!(
            layout(&result),
            [
                ("A1", "A1:B1", None),
                ("A2", "A2:B3", Some(2)),
                ("A3", "A2:B3", Some(2)),
            ]
        );
        let row = result.facts.iter().rfind(|fact| fact.kind == "table_row");
        let table = row.unwrap().document.as_ref().unwrap().table.as_ref();
        let table = table.unwrap();
        assert_eq!(table.header_basis, "declared-table-header");
        assert_eq!(table.cells[1].header.as_deref(), Some("Status"));

        let plain = extract(&part(r#"<table ref="A2:B3" headerRowCount="0"/>"#)?)?;
        assert_eq!(layout(&plain)[2], ("A3", "A2:B3", None));
        for invalid in [
            "<table/>",
            r#"<table ref="B3:A2"/>"#,
            r#"<comments ref="A2:B3"/>"#,
            r#"<table ref="A2:B3" headerRowCount="2"/>"#,
        ] {
            assert!(extract(&part(invalid)?).is_err(), "{invalid}");
        }
        Ok(())
    }

    #[test]
    fn only_the_tables_a_sheet_references_own_cells() -> Result<()> {
        const RELS: &str = "xl/worksheets/_rels/sheet7.xml.rels";
        const ONE: &str = "xl/tables/table1.xml";
        const TWO: &str = "xl/tables/table2.xml";
        let body = grid(&[
            &[("A1", "ID"), ("B1", "Status")],
            &[("A2", "PAY-1"), ("B2", "Open")],
            &[("A3", "PAY-2"), ("B3", "Done")],
        ]);
        let links = r#"<Relationships><Relationship Id="t1" Type="o/table" Target="../tables/table1.xml"/><Relationship Id="t2" Type="o/table" Target="../tables/table2.xml"/><Relationship Id="t3" Type="o/drawing" Target="../tables/table2.xml"/><Relationship Id="t4" Type="o/table" Target="https://example.com/table.xml" TargetMode="External"/><Relationship Id="t5" Type="o/table" Target="../tables/table1.xml"/></Relationships>"#;
        let read = |ids: &[&str], second: &str| {
            extract(&workbook_with(
                &holding(&body, ids),
                &[
                    (RELS, links),
                    (ONE, r#"<table ref="A1:B2"/>"#),
                    (TWO, second),
                ],
            )?)
        };
        // The sheet links a second table but does not say it holds one.
        let one = read(&["t1"], "<comments/>")?;
        assert_eq!(
            layout(&one),
            [
                ("A1", "A1:B2", Some(1)),
                ("A2", "A1:B2", Some(1)),
                ("A3", "A3:B3", None),
            ]
        );
        // Both tables claim B2, so neither can be the one that owns it.
        let conflict = read(&["t1", "t2"], r#"<table ref="B2:B3"/>"#);
        assert!(
            format!("{:#}", conflict.err().expect("conflicting ranges")).contains("overlapping")
        );
        assert!(read(&["t1", "t2"], r#"<table ref="A3:B3" headerRowCount="0"/>"#).is_ok());
        for malformed in [
            &["missing"][..],
            &["t3"],
            &["t4"],
            &["t1", "t1"],
            &["t1", "t5"],
        ] {
            assert!(
                read(malformed, "<comments/>").is_err(),
                "{malformed:?} must be malformed"
            );
        }
        // A reference without any relationships part is malformed too.
        assert!(extract(&workbook(&holding(&body, &["t1"]))?).is_err());
        Ok(())
    }

    #[test]
    fn a_hidden_header_row_labels_nothing_and_withholds_formulas_that_repeat_it() -> Result<()> {
        let result = extract(&workbook(
            r#"<worksheet><sheetData><row r="1" hidden="1"><c r="A1" t="inlineStr"><is><t>Secret Plan</t></is></c><c r="B1" t="inlineStr"><is><t>Owner</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>PAY-1</t></is></c><c r="B2"><f>IF(A2="","Ask about the secret  plan first",3)</f><v>3</v></c><c r="C2"><f>LEN(Plans[Secret Plan])</f></c><c r="D2"><f>1+2</f><v>3</v></c></row></sheetData></worksheet>"#,
        )?)?;
        assert_eq!(
            result.chunks[0].text,
            "A1 [hidden]: Secret Plan | B1 [hidden]: Owner\n"
        );
        assert_eq!(
            result.chunks[1].text,
            "A2: PAY-1 | B2: 3 [stored formula withheld; cached result, not recalculated] | C2:  [stored formula withheld; no cached result] | D2: 3 [stored formula=1+2; cached result, not recalculated]\n"
        );
        assert_eq!(hidden(&result), [("A:B", 1, 1)]);
        for fact in result.facts.iter().filter(|fact| fact.start_line == 2) {
            let fact = serde_json::to_string(fact)?.to_lowercase();
            assert!(
                !fact.contains("secret") && !fact.contains("owner") && !fact.contains("ask about"),
                "{fact}"
            );
        }
        let cell = |address: &str| {
            result
                .facts
                .iter()
                .filter(|fact| fact.kind == "table_cell")
                .filter_map(|fact| fact.document.as_ref()?.table.as_ref()?.cells.first())
                .find(|cell| cell.address.as_deref() == Some(address))
                .expect("cell fact")
        };
        // The cell keeps its cached value and says that its formula is left out.
        for (address, formula, withheld, value, cached) in [
            ("B2", "", true, "3", true),
            ("C2", "", true, "", false),
            ("D2", "1+2", false, "3", true),
        ] {
            let cell = cell(address);
            assert_eq!(cell.formula.as_deref(), Some(formula), "{address}");
            assert_eq!(cell.formula_withheld, withheld, "{address}");
            assert_eq!(cell.value, value, "{address}");
            assert_eq!(cell.cached_value, cached, "{address}");
        }
        Ok(())
    }

    #[test]
    fn hidden_columns_and_sheets_conceal_their_headers_at_every_row() -> Result<()> {
        let body = grid(&[
            &[("A1", "ID"), ("B1", "Reviewer")],
            &[("A2", "PAY-1"), ("B2", "Avery")],
            &[("A3", "PAY-2")],
            &[("A4", "PAY-3"), ("B4", "Blake")],
            &[("A5", "PAY-4"), ("B5", "Casey")],
        ]);
        let column = body.replace(
            "<sheetData>",
            r#"<cols><col min="2" max="2" hidden="1"/></cols><sheetData>"#,
        );
        let result = extract(&workbook(&column)?)?;
        let text: Vec<_> = result.chunks.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(
            text,
            [
                "A1: ID | B1 [hidden]: Reviewer\n",
                "ID: PAY-1 | B2 [hidden]: Avery\n",
                "ID: PAY-2\n",
                "ID: PAY-3 | B4 [hidden]: Blake\n",
                "ID: PAY-4 | B5 [hidden]: Casey\n",
            ]
        );
        // Row 3 stores nothing in the hidden column, so it hides nothing.
        assert_eq!(hidden(&result), [("B", 1, 2), ("B", 4, 5)]);

        for state in ["hidden", "veryHidden"] {
            let result = extract(&package(state, &body, &[])?)?;
            assert_eq!(
                result.chunks[1].text,
                "A2 [hidden]: PAY-1 | B2 [hidden]: Avery\n"
            );
            assert_eq!(hidden(&result), [("A:B", 1, 2), ("A", 3, 3), ("A:B", 4, 5)]);
        }
        Ok(())
    }

    #[test]
    fn a_formula_with_hidden_header_text_anywhere_is_withheld_whole() {
        let rows = |formula: &str| -> Rows {
            let cell = TableCellEvidence {
                formula: Some(formula.into()),
                value: "7".into(),
                ..Default::default()
            };
            BTreeMap::from([(1, (false, vec![cell]))])
        };
        let hidden_headers: BTreeSet<String> =
            ["Secret Plan", "Cost [EUR]", "It's \"due\"", "ΟΔΟΣ"]
                .into_iter()
                .flat_map(spellings)
                .collect();
        for (formula, withheld) in [
            ("SUM(T[Secret Plan])", true),
            ("[@Secret Plan]*2", true),
            ("T[[#This Row],[SECRET  plan]]", true),
            (r#"IF(A1="","See the secret plan before you pay",1)"#, true),
            // The text can be part of a longer name.
            ("SUM(T[Secret Plans])", true),
            // Excel escapes brackets and quotes, and doubles quotes in a string.
            ("T[Cost '[EUR']]", true),
            (r#"T[It''s "due"]"#, true),
            (r#"A1&"it's ""due"" now""#, true),
            // A letter folds alike wherever it stands in a word.
            (r#""ΟΔΟΣΑ""#, true),
            ("SUM(A1:B2)", false),
            (r#"A1&"a plan""#, false),
            ("T[Cost]", false),
            ("", false),
        ] {
            let mut rows = rows(formula);
            withhold_formulas(&mut rows, &hidden_headers, &mut 100_000);
            let cell = &rows[&1].1[0];
            assert_eq!(cell.formula_withheld, withheld, "{formula}");
            let kept = if withheld { "" } else { formula };
            assert_eq!(cell.formula.as_deref(), Some(kept), "{formula}");
            assert_eq!(cell.value, "7");
        }
        // A formula that cannot be checked within the budget is not shown.
        let mut unchecked = rows("1+2");
        withhold_formulas(&mut unchecked, &hidden_headers, &mut 5);
        assert!(unchecked[&1].1[0].formula_withheld);
        // Without hidden headers there is nothing to check.
        let mut open = rows("1+2");
        withhold_formulas(&mut open, &BTreeSet::new(), &mut 0);
        assert_eq!(open[&1].1[0].formula.as_deref(), Some("1+2"));
    }

    #[test]
    fn hidden_columns_past_the_fact_limit_are_recorded_as_unknown() -> Result<()> {
        // Odd rows fill the hidden column B and even rows the hidden column C, so every
        // row needs its own record beside its row fact and its cell fact.
        let mut body = String::new();
        for row in 1..=4000 {
            let column = if row % 2 == 1 { "B" } else { "C" };
            body.push_str(&format!(
                r#"<row r="{row}"><c r="{column}{row}"><v>1</v></c></row>"#
            ));
        }
        let sheet = format!(
            r#"<worksheet><cols><col min="2" max="3" hidden="1"/></cols><sheetData>{body}</sheetData></worksheet>"#
        );
        let result = extract(&plain_workbook(&sheet, &[])?)?;
        assert_eq!(result.facts.len(), 10_000);
        let hidden = hidden(&result);
        assert_eq!(hidden.len(), 1999);
        assert_eq!(hidden[..2], [("B", 1, 1), ("C", 2, 2)]);
        assert_eq!(hidden[1998], ("B", 1999, 1999));
        let unknown: Vec<_> = result
            .facts
            .iter()
            .filter(|fact| fact.kind == "unknown_cells")
            .map(|fact| (fact.name.as_str(), fact.start_line, fact.end_line))
            .collect();
        assert_eq!(unknown, [("B:C", 2000, 4000)]);
        Ok(())
    }

    #[test]
    fn ordinary_facts_that_fill_the_limit_leave_room_for_hidden_columns() -> Result<()> {
        let worksheet = |rows: &str| {
            format!(
                r#"<worksheet><cols><col min="2" max="3" hidden="1"/></cols><sheetData>{rows}</sheetData></worksheet>"#
            )
        };
        let sheet = |rows: &str| plain_workbook(&worksheet(rows), &[]);
        let named = |result: &Extracted, kind: &str| -> Vec<(String, usize, usize)> {
            let facts = result.facts.iter().filter(|fact| fact.kind == kind);
            facts
                .map(|fact| (fact.name.clone(), fact.start_line, fact.end_line))
                .collect()
        };
        // 4,998 rows of one cell and one row of three cells make 10,000 row and cell
        // facts. The hidden column alternates, so the records need more than one fact.
        let mut body = String::new();
        for row in 1..=4998 {
            let column = if row % 2 == 1 { "B" } else { "C" };
            body.push_str(&format!(
                r#"<row r="{row}"><c r="{column}{row}"><v>1</v></c></row>"#
            ));
        }
        body.push_str(
            r#"<row r="4999"><c r="A4999"><v>7</v></c><c r="B4999"><v>8</v></c><c r="C4999"><v>9</v></c></row>"#,
        );
        let result = extract(&sheet(&body)?)?;
        assert_eq!(result.facts.len(), 10_000);
        assert_eq!(named(&result, "table_row").len(), 4999);
        assert!(hidden(&result).is_empty());
        assert_eq!(
            named(&result, "unknown_cells"),
            [("B:C".to_owned(), 1, 4999)]
        );
        // A4999 gave up its own fact. Its row fact still holds the cell.
        let cell_facts = named(&result, "table_cell");
        assert_eq!(cell_facts.len(), 5000);
        let last: Vec<_> = cell_facts.iter().filter(|fact| fact.1 == 4999).collect();
        assert_eq!(last.len(), 2);
        assert!(last.iter().all(|fact| !fact.0.contains("A4999")));
        let row = result
            .facts
            .iter()
            .find(|fact| fact.kind == "table_row" && fact.start_line == 4999)
            .and_then(|fact| fact.document.as_ref()?.table.as_ref())
            .expect("last row");
        let kept: Vec<_> = row
            .cells
            .iter()
            .map(|cell| (cell.address.as_deref(), cell.value.as_str(), cell.hidden))
            .collect();
        assert_eq!(
            kept,
            [
                (Some("A4999"), "7", false),
                (Some("B4999"), "8", true),
                (Some("C4999"), "9", true),
            ]
        );

        // One hidden column for every row fits the freed place, so nothing is unknown.
        let body: String = (1..=5000)
            .map(|row| format!(r#"<row r="{row}"><c r="B{row}"><v>1</v></c></row>"#))
            .collect();
        let result = extract(&sheet(&body)?)?;
        assert_eq!(result.facts.len(), 10_000);
        assert_eq!(hidden(&result), [("B", 1, 5000)]);
        assert!(named(&result, "unknown_cells").is_empty());

        // On a sheet of requirements each row also has a requirement fact: 3,332 rows
        // of one cell and one row of two cells fill the limit, and room is left too.
        let mut body = String::new();
        for row in 1..=3332 {
            let column = if row % 2 == 1 { "B" } else { "C" };
            body.push_str(&format!(
                r#"<row r="{row}"><c r="{column}{row}"><v>1</v></c></row>"#
            ));
        }
        body.push_str(r#"<row r="3333"><c r="A3333"><v>7</v></c><c r="B3333"><v>8</v></c></row>"#);
        let result = extract(&workbook(&worksheet(&body))?)?;
        assert_eq!(result.facts.len(), 10_000);
        assert_eq!(named(&result, "table_row").len(), 3333);
        assert_eq!(named(&result, "requirement").len(), 3333);
        assert_eq!(named(&result, "table_cell").len(), 3333);
        assert_eq!(
            named(&result, "unknown_cells"),
            [("B:C".to_owned(), 1, 3333)]
        );
        Ok(())
    }

    /// Worksheet rows of 32 empty cells, A to AF, and then `width` cells that hold 1.
    fn late_values(rows: std::ops::RangeInclusive<usize>, width: usize) -> String {
        rows.map(|row| {
            let cells: String = (1..=32 + width)
                .map(|column| {
                    let address = format!("{}{row}", column_letters(column));
                    if column <= 32 {
                        format!(r#"<c r="{address}"/>"#)
                    } else {
                        format!(r#"<c r="{address}"><v>1</v></c>"#)
                    }
                })
                .collect();
            format!(r#"<row r="{row}">{cells}</row>"#)
        })
        .collect()
    }

    #[test]
    fn a_freed_cell_fact_is_always_a_duplicate_and_row_facts_never_change() -> Result<()> {
        let tables = |result: &[Fact]| -> Vec<(String, usize, Vec<String>)> {
            result
                .iter()
                .map(|fact| {
                    let table = fact.document.as_ref().unwrap().table.as_ref().unwrap();
                    let cells = table.cells.iter().filter_map(|cell| cell.address.clone());
                    (fact.kind.clone(), fact.start_line, cells.collect())
                })
                .collect()
        };
        // Row 1 spans the table. Row 2 stores its one value past the 32 kept cells.
        let wide: String = (1..=33)
            .map(|column| format!(r#"<c r="{}1"><v>5</v></c>"#, column_letters(column)))
            .collect();
        let sheet = format!(
            r#"<worksheet><sheetData><row r="1">{wide}</row>{}</sheetData></worksheet>"#,
            late_values(2..=2, 1)
        );
        let mut facts = extract(&plain_workbook(&sheet, &[])?)?.facts;
        let mut expected = tables(&facts);
        assert_eq!(expected.len(), 36);
        assert_eq!(expected[34].2.last().map(String::as_str), Some("AF2"));
        assert_eq!(
            expected[35],
            ("table_cell".to_owned(), 2, vec!["AG2".into()])
        );
        // AG2 is nowhere else, so row 1 gives up the fact of A1, which its row fact keeps.
        assert_eq!(
            expected.remove(1),
            ("table_cell".to_owned(), 1, vec!["A1".into()])
        );
        free_fact(&mut facts);
        assert_eq!(tables(&facts), expected);
        Ok(())
    }

    #[test]
    fn a_full_workbook_without_a_repeated_cell_fact_is_refused_when_it_hides_a_column() -> Result<()>
    {
        // 100 rows of one row fact and 99 cell facts. The row facts keep only empty cells.
        let rows = late_values(1..=100, 99);
        let book = |columns: &str| {
            plain_workbook(
                &holding(
                    &format!("<worksheet>{columns}<sheetData>{rows}</sheetData></worksheet>"),
                    &["t"],
                ),
                &[
                    (
                        "xl/worksheets/_rels/sheet7.xml.rels",
                        r#"<Relationships><Relationship Id="t" Type="o/table" Target="../tables/table1.xml"/></Relationships>"#,
                    ),
                    (
                        "xl/tables/table1.xml",
                        r#"<table ref="A1:EA100" headerRowCount="0"/>"#,
                    ),
                ],
            )
        };
        assert_eq!(extract(&book("")?)?.facts.len(), 10_000);
        let refused = extract(&book(
            r#"<cols><col min="33" max="33" hidden="1"/></cols>"#,
        )?)
        .err()
        .context("a workbook with no repeated cell fact must be refused")?;
        assert_eq!(refused.to_string(), "document exceeds 10000 facts");
        Ok(())
    }

    #[test]
    fn hidden_columns_mark_only_their_own_cells() -> Result<()> {
        let mut count = 0;
        let mut bytes = 0;
        let rows = worksheet(
            r#"<worksheet><cols><col min="2" max="3" hidden="1"/><col min="4" max="4" width="9"/></cols><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c><c r="C1"><v>3</v></c><c r="D1"><v>4</v></c></row></sheetData></worksheet>"#,
            &[],
            &[],
            false,
            &mut count,
            &mut bytes,
        )?;
        let hidden: Vec<_> = rows[&1].1.iter().map(|cell| cell.hidden).collect();
        assert_eq!(hidden, [false, true, true, false]);
        assert!(!rows[&1].0, "the row itself is visible");
        Ok(())
    }
}
