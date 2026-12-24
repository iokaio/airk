// SPDX-License-Identifier: Apache-2.0
//! Exact worksheet cells from retained table facts. A header read answers with one
//! row's cell only when the index holds complete evidence for it. Otherwise it lists
//! candidate ranges and the rows it cannot settle, without cell text.
use super::Clock;
use airk_core::{
    Artifact, DocumentLocation, HiddenColumns, TableCellEvidence, TableEvidence,
    agent_assist::document::{
        CellCandidate, CellFormula, CellHeader, CellRange, DocumentExcerpt, DocumentRequest,
        UnavailableContent, UnavailableKind, column_letters, normalized_header,
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

type Columns = (usize, usize);

#[derive(Clone, Copy)]
struct Cell<'a> {
    evidence: &'a TableCellEvidence,
    /// Some retained detail of the fact around this cell was shortened.
    shortened: bool,
}

impl<'a> Cell<'a> {
    /// The stored value may continue past the retained text. A shortened value ends
    /// on a character boundary, at most three bytes before the limit.
    fn value_cut(&self) -> bool {
        self.shortened && self.evidence.value.len() + 4 > TableEvidence::MAX_VALUE_BYTES
    }

    /// Something a reply shows for this cell may be shortened.
    fn cut(&self) -> bool {
        let near = |text: &Option<String>, limit: usize| {
            text.as_ref().is_some_and(|text| text.len() + 4 > limit)
        };
        self.value_cut()
            || (self.shortened
                && (near(&self.evidence.formula, TableEvidence::MAX_VALUE_BYTES)
                    || near(&self.evidence.header, TableEvidence::MAX_HEADER_BYTES)))
    }

    fn stored(&self) -> bool {
        !self.evidence.value.trim().is_empty() || self.evidence.formula.is_some()
    }

    fn contains(&self, phrase: &str) -> bool {
        self.evidence.value.to_lowercase().contains(phrase)
    }

    /// Where `needle` appears in the parts of this cell that the row text repeats.
    fn occurrences(&self, needle: &str) -> usize {
        let formula = self.evidence.formula.as_deref().unwrap_or_default();
        occurrences(&normalized_header(&self.evidence.value), needle)
            + occurrences(&normalized_header(formula), needle)
    }
}

/// Every position where `needle` starts, including overlapping ones.
fn occurrences(text: &str, needle: &str) -> usize {
    let mut count = 0;
    let mut from = 0;
    while let Some(at) = text[from..].find(needle) {
        count += 1;
        from += at + text[from + at..].chars().next().map_or(1, char::len_utf8);
    }
    count
}

/// One indexed line: one worksheet row of one table. Side-by-side tables hold
/// separate lines.
struct Line<'a> {
    number: usize,
    sheet: &'a str,
    row: usize,
    text: &'a str,
    location: &'a DocumentLocation,
    /// Absent when the index keeps no table evidence, as in a Search Only index.
    table: Option<&'a TableEvidence>,
    cells: BTreeMap<usize, Cell<'a>>,
    /// Columns whose cells the index did not keep.
    dropped: Option<Columns>,
    /// What the index recorded about hidden columns. Records combine.
    recorded: Vec<Rc<HiddenColumns>>,
}

impl<'a> Line<'a> {
    /// The workbook hides a stored cell in these columns. A kept cell says so itself.
    /// A hidden row stores a cell somewhere in its table's columns.
    fn hides(&self, columns: Columns) -> bool {
        self.recorded
            .iter()
            .any(|record| record.exact && record.meets(columns))
            || self
                .cells
                .range(columns.0..=columns.1)
                .any(|(_, cell)| cell.stored() && (self.hidden_row() || cell.evidence.hidden))
            || self
                .table
                .filter(|table| table.hidden)
                .and_then(|table| CellRange::parse(table.range.as_deref()?))
                .is_some_and(|all| columns.0 <= all.start().1 && all.end().1 <= columns.1)
    }

    /// A cell that the index did not keep may be hidden in these columns.
    fn may_hide(&self, (mut first, mut last): Columns) -> bool {
        if self.table.is_some() {
            let Some(dropped) = self.dropped else {
                return false;
            };
            (first, last) = (first.max(dropped.0), last.min(dropped.1));
        }
        first <= last
            && self
                .recorded
                .iter()
                .any(|record| !record.exact && record.meets((first, last)))
    }

    fn hidden_row(&self) -> bool {
        self.table.is_some_and(|table| table.hidden)
    }

    /// Cells a read may show. A range withholds hidden ones.
    fn shown(&self, range: Option<CellRange>) -> impl Iterator<Item = &Cell<'a>> {
        self.cells.values().filter(move |cell| {
            range.is_none_or(|range| {
                range.contains_column(cell.evidence.column)
                    && !self.hidden_row()
                    && !cell.evidence.hidden
            })
        })
    }

    /// Part of the selection on this line is missing from the retained cells.
    fn incomplete(&self, range: Option<CellRange>) -> bool {
        if range.is_some() && self.hidden_row() {
            return false;
        }
        self.table.is_none()
            || self
                .dropped
                .is_some_and(|span| range.is_none_or(|range| range.meets_columns(span)))
    }

    /// The row text holds every stored value, so an occurrence that the retained
    /// cells do not account for belongs to a cell the index did not keep.
    fn unexplained(&self, needle: &str) -> bool {
        let needle = normalized_header(needle);
        let total = occurrences(&normalized_header(self.text), &needle);
        let kept: usize = self
            .cells
            .values()
            .map(|cell| cell.occurrences(&needle))
            .sum();
        total != kept
    }

    fn matches(&self, phrase: &str, range: Option<CellRange>) -> Match {
        if self.shown(range).any(|cell| cell.contains(phrase)) {
            Match::Yes
        } else if (self.incomplete(range) || self.shown(range).any(Cell::value_cut))
            && self.unexplained(phrase)
        {
            Match::Unknown
        } else {
            Match::No
        }
    }
}

enum Match {
    Yes,
    No,
    Unknown,
}

/// The indexed lines of the requested sheet, or of every sheet.
struct Worksheet<'a> {
    lines: BTreeMap<usize, Line<'a>>,
    rows: BTreeMap<(&'a str, usize), Vec<usize>>,
}

impl<'a> Worksheet<'a> {
    fn read(artifact: &'a Artifact, sheet: Option<&str>, clock: &Clock) -> Option<Self> {
        let mut lines = BTreeMap::new();
        let mut rows: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for chunk in &artifact.chunks {
            clock.tick()?;
            let DocumentLocation::WorksheetRow { sheet: name, row } = &chunk.location else {
                continue;
            };
            if sheet.is_some_and(|sheet| sheet != name) {
                continue;
            }
            rows.entry((name.as_str(), *row))
                .or_default()
                .push(chunk.start_line);
            lines.insert(
                chunk.start_line,
                Line {
                    number: chunk.start_line,
                    sheet: name,
                    row: *row,
                    text: &chunk.text,
                    location: &chunk.location,
                    table: None,
                    cells: BTreeMap::new(),
                    dropped: None,
                    recorded: Vec::new(),
                },
            );
        }
        // Richer indexes also keep one fact for every stored cell of a row.
        let mut individual = BTreeSet::new();
        for fact in &artifact.facts {
            clock.tick()?;
            if let Some(record) = HiddenColumns::parse(&fact.kind, &fact.name) {
                let record = Rc::new(record);
                for (_, line) in lines.range_mut(fact.start_line..=fact.end_line) {
                    clock.tick()?;
                    line.recorded.push(record.clone());
                }
                continue;
            }
            let cell_fact = fact.kind == "table_cell";
            if !cell_fact && fact.kind != "table_row" {
                continue;
            }
            let Some((document, table)) = fact
                .document
                .as_ref()
                .and_then(|document| Some((document, document.table.as_ref()?)))
            else {
                continue;
            };
            let Some(line) = lines.get_mut(&fact.start_line) else {
                continue;
            };
            let shortened = document.details_truncated;
            if cell_fact {
                individual.insert(fact.start_line);
            } else {
                line.table = Some(table);
                if shortened && table.cells.len() >= TableEvidence::MAX_CELLS {
                    let first = table.cells.last().map_or(1, |cell| cell.column + 1);
                    let last = table
                        .range
                        .as_deref()
                        .and_then(CellRange::parse)
                        .map_or(usize::MAX, |range| range.end().1);
                    line.dropped = (first <= last).then_some((first, last));
                }
            }
            for evidence in table.cells.iter().filter(|cell| cell.address.is_some()) {
                let cell = Cell {
                    evidence,
                    shortened,
                };
                if cell_fact {
                    line.cells.insert(evidence.column, cell);
                } else {
                    line.cells.entry(evidence.column).or_insert(cell);
                }
            }
        }
        for number in individual {
            if let Some(line) = lines.get_mut(&number) {
                line.dropped = None;
            }
        }
        Some(Self { lines, rows })
    }

    fn at(&self, sheet: &'a str, row: usize) -> impl Iterator<Item = &Line<'a>> {
        self.rows
            .get(&(sheet, row))
            .into_iter()
            .flatten()
            .filter_map(|line| self.lines.get(line))
    }

    /// The header row above this line, when its table has one.
    fn header_lines(&self, line: &Line<'a>) -> impl Iterator<Item = &Line<'a>> {
        let row = line
            .table
            .and_then(|table| table.header_row)
            .filter(|row| line.row > *row);
        row.into_iter().flat_map(|row| self.at(line.sheet, row))
    }
}

/// Indexed lines of worksheet rows with hidden content, and lines with a cell whose
/// visibility the index cannot tell. One line can be both.
#[derive(Default)]
pub(super) struct HiddenLines {
    pub(super) known: BTreeSet<usize>,
    pub(super) unknown: BTreeSet<usize>,
}

/// Whole rows answer from the same evidence as a range: the visibility records and the
/// kept row and cell facts.
pub(super) fn hidden_lines(
    artifact: &Artifact,
    sheet: Option<&str>,
    clock: &Clock,
) -> Option<HiddenLines> {
    const EVERY_COLUMN: Columns = (1, usize::MAX);
    let mut found = HiddenLines::default();
    for (number, line) in &Worksheet::read(artifact, sheet, clock)?.lines {
        clock.tick()?;
        if line.hidden_row() || line.hides(EVERY_COLUMN) {
            found.known.insert(*number);
        }
        if line.may_hide(EVERY_COLUMN) {
            found.unknown.insert(*number);
        }
    }
    Some(found)
}

/// One cell of the reply.
pub(super) struct CellExcerpt {
    pub(super) excerpt: DocumentExcerpt,
    /// The index left out the cell's formula.
    pub(super) formula_withheld: bool,
}

#[derive(Default)]
pub(super) struct Selection<'a> {
    pub(super) excerpts: Vec<CellExcerpt>,
    /// Set instead of excerpts when a header read cannot settle on one cell.
    pub(super) choices: Option<Choices<'a>>,
    pub(super) hidden_cells_omitted: bool,
    pub(super) detail_limited: bool,
}

/// `None` means the deadline passed before the scan finished.
pub(super) fn select<'a>(
    artifact: &'a Artifact,
    request: &DocumentRequest,
    phrase: Option<&str>,
    clock: &Clock,
) -> Option<Selection<'a>> {
    let worksheet = Worksheet::read(artifact, request.sheet.as_deref(), clock)?;
    let range = request.range.as_deref().and_then(CellRange::parse);
    let lines: Vec<&Line> = worksheet
        .lines
        .values()
        .filter(|line| {
            request.row.is_none_or(|row| row == line.row)
                && range.is_none_or(|range| range.contains_row(line.row))
        })
        .collect();
    let mut selection = Selection::default();
    if let Some(range) = range {
        let columns = (range.start().1, range.end().1);
        for line in &lines {
            clock.tick()?;
            selection.hidden_cells_omitted |= line.hides(columns);
            selection.detail_limited |= line.may_hide(columns);
        }
    }
    if let Some(header) = &request.header {
        let read = HeaderRead {
            wanted: normalized_header(header),
            phrase,
            row: request.row.is_some(),
            range,
        };
        read.select(&worksheet, &lines, &mut selection, clock)?;
        return Some(selection);
    }
    for line in lines {
        clock.tick()?;
        selection.detail_limited |=
            line.incomplete(range) && phrase.is_none_or(|phrase| line.unexplained(phrase));
        for cell in line.shown(range) {
            if phrase.is_none_or(|phrase| cell.contains(phrase)) {
                clock.tick()?;
                selection.detail_limited |= cell.cut();
                // Extraction attached every header that it knew to be visible.
                let column = (cell.evidence.column, cell.evidence.column);
                if cell.evidence.header.is_none() {
                    for header in worksheet.header_lines(line) {
                        selection.hidden_cells_omitted |= header.hides(column);
                        selection.detail_limited |= header.may_hide(column);
                    }
                }
                selection.excerpts.push(excerpt(line, cell));
            } else if cell.value_cut() {
                selection.detail_limited |= phrase.is_some_and(|phrase| line.unexplained(phrase));
            }
        }
    }
    Some(selection)
}

/// Extraction attaches a header only when the workbook shows it.
fn excerpt(line: &Line, cell: &Cell) -> CellExcerpt {
    let evidence = cell.evidence;
    let formula = evidence
        .formula
        .as_ref()
        .filter(|_| !evidence.formula_withheld);
    let excerpt = DocumentExcerpt {
        text: evidence.value.clone(),
        start_line: line.number,
        end_line: line.number,
        location: line.location.clone(),
        heading_path: Vec::new(),
        cell: evidence.address.clone(),
        header: evidence.header.as_ref().and_then(|text| {
            let table = line.table?;
            let at = (table.header_row?, evidence.column);
            Some(CellHeader {
                text: text.clone(),
                cell: CellRange::describe(at, at),
                basis: table.header_basis.clone(),
            })
        }),
        formula: formula.map(|text| CellFormula {
            text: text.clone(),
            cached: evidence.cached_value,
        }),
        blocks: None,
        hidden: line.hidden_row() || evidence.hidden,
    };
    CellExcerpt {
        excerpt,
        formula_withheld: evidence.formula_withheld,
    }
}

/// A table the selection crosses. One request reads its header row once.
struct Table<'a> {
    /// The indexed line of the header row, when that row stores anything.
    line: usize,
    row: usize,
    last_row: usize,
    basis: &'a str,
    /// Matching headers in column order. No reply may repeat the text of a hidden one.
    visible: Vec<&'a TableCellEvidence>,
    hidden: Vec<&'a TableCellEvidence>,
    /// No header of the selected columns is missing from the evidence.
    complete: bool,
}

impl Table<'_> {
    /// The index did not keep this line's cell under one of the matching headers, so
    /// that cell is unknown, not blank.
    fn unsettled(&self, line: &Line) -> bool {
        line.dropped.is_some_and(|(first, last)| {
            [&self.visible, &self.hidden].into_iter().any(|headers| {
                let at = headers.partition_point(|header| header.column < first);
                headers.get(at).is_some_and(|header| header.column <= last)
            })
        })
    }
}

struct HeaderRead<'r> {
    wanted: String,
    phrase: Option<&'r str>,
    /// One worksheet row was named.
    row: bool,
    range: Option<CellRange>,
}

impl HeaderRead<'_> {
    /// `None` means the deadline passed.
    fn table<'a>(
        &self,
        worksheet: &Worksheet<'a>,
        line: &Line<'a>,
        (table, row, area): (&'a TableEvidence, usize, CellRange),
        clock: &Clock,
    ) -> Option<Table<'a>> {
        let mut found = Table {
            line: 0,
            row,
            last_row: area.end().0,
            basis: &table.header_basis,
            visible: Vec::new(),
            hidden: Vec::new(),
            complete: true,
        };
        let header = worksheet.at(line.sheet, row).find(|header| {
            header
                .table
                .is_some_and(|labels| labels.range == table.range)
        });
        // A declared header row can be blank. Then no column has a label.
        let Some(header) = header else {
            return Some(found);
        };
        found.line = header.number;
        let selected = |column: usize| self.range.is_none_or(|range| range.contains_column(column));
        let dropped = header
            .dropped
            .is_some_and(|span| self.range.is_none_or(|range| range.meets_columns(span)));
        found.complete = !(dropped && header.unexplained(&self.wanted));
        for cell in header.cells.values() {
            clock.tick()?;
            let evidence = cell.evidence;
            if !selected(evidence.column) || evidence.formula.is_some() {
                continue;
            }
            let label = normalized_header(&evidence.value);
            if label == self.wanted && !cell.value_cut() {
                if header.hidden_row() || evidence.hidden {
                    found.hidden.push(evidence);
                } else {
                    found.visible.push(evidence);
                }
            } else if cell.value_cut() {
                // The last kept letter can change case form with what follows it.
                let mut kept = label;
                kept.pop();
                found.complete &= !self.wanted.starts_with(&kept);
            }
        }
        Some(found)
    }

    fn select<'a>(
        &self,
        worksheet: &Worksheet<'a>,
        lines: &[&Line<'a>],
        selection: &mut Selection<'a>,
        clock: &Clock,
    ) -> Option<()> {
        let mut tables: BTreeMap<&'a str, Table<'a>> = BTreeMap::new();
        for line in lines {
            clock.tick()?;
            let Some((name, table)) = line
                .table
                .and_then(|table| Some((table.range.as_deref()?, table)))
                .filter(|(name, _)| !tables.contains_key(name))
            else {
                continue;
            };
            if let (Some(row), Some(area)) = (table.header_row, CellRange::parse(name))
                && self
                    .range
                    .is_none_or(|range| range.meets_columns((area.start().1, area.end().1)))
            {
                let table = self.table(worksheet, line, (table, row, area), clock)?;
                tables.insert(name, table);
            }
        }
        let table_of = |line: &Line<'a>| tables.get(line.table?.range.as_deref()?);
        let mut matched = Vec::new();
        let mut unknown = Vec::new();
        let mut settled = true;
        for line in lines.iter().copied() {
            clock.tick()?;
            let table = table_of(line);
            // Complete evidence that no column has the header settles every row under it.
            if table.is_some_and(|table| {
                line.row <= table.row
                    || (table.complete && table.visible.is_empty() && table.hidden.is_empty())
            }) {
                continue;
            }
            match self.phrase {
                Some(phrase) => match line.matches(phrase, self.range) {
                    Match::Yes => matched.push(line),
                    Match::Unknown => unknown.push(line),
                    Match::No => continue,
                },
                None if line.table.is_none() => unknown.push(line),
                None if table.is_some() && !(self.range.is_some() && line.hidden_row()) => {
                    matched.push(line);
                }
                None => continue,
            }
            settled &= table.is_some_and(|table| !table.unsettled(line));
        }
        settled &= unknown.is_empty() && (self.phrase.is_none() || matched.len() == 1);
        let only = tables
            .values()
            .next()
            .filter(|table| settled && tables.len() == 1 && table.complete)
            .and_then(
                |table| match (table.visible.as_slice(), table.hidden.as_slice()) {
                    ([header], []) => Some((table, *header, false)),
                    ([], [header]) => Some((table, *header, true)),
                    _ => None,
                },
            );
        if let Some((table, header, hidden)) = only {
            return self.deliver(&matched, table, (header, hidden), selection, clock);
        }
        let choices = self.choices(tables, &matched, &unknown, clock)?;
        selection.detail_limited |= choices.missing;
        selection.hidden_cells_omitted |= choices.withheld;
        selection.choices = choices.any().then_some(choices);
        Some(())
    }

    fn deliver(
        &self,
        matched: &[&Line],
        table: &Table,
        (header, hidden): (&TableCellEvidence, bool),
        selection: &mut Selection,
        clock: &Clock,
    ) -> Option<()> {
        let one_row = self.phrase.is_some() || self.row;
        for line in matched {
            clock.tick()?;
            let delivered = match line.cells.get(&header.column) {
                Some(cell)
                    if self.range.is_some() && (line.hidden_row() || cell.evidence.hidden) =>
                {
                    continue;
                }
                Some(cell) if cell.stored() || one_row => {
                    selection.detail_limited |= cell.cut();
                    excerpt(line, cell)
                }
                None if one_row && !(self.range.is_some() && header.hidden) => {
                    blank(line, table, header, hidden)
                }
                // A column read lists stored cells only.
                _ => continue,
            };
            selection.hidden_cells_omitted |= hidden;
            selection.excerpts.push(delivered);
        }
        Some(())
    }

    /// What the reply can offer instead of a cell, one group for each indexed line.
    /// Groups name tables and rows. No pair of a row and a column is built here.
    fn choices<'a>(
        &self,
        tables: BTreeMap<&'a str, Table<'a>>,
        matched: &[&Line<'a>],
        unknown: &[&Line<'a>],
        clock: &Clock,
    ) -> Option<Choices<'a>> {
        let mut choices = Choices::default();
        let one_row = self.phrase.is_some() || self.row;
        let area = |line: &Line<'a>| line.table.and_then(|table| table.range.as_deref());
        for line in matched {
            clock.tick()?;
            let Some((area, table)) = area(line).and_then(|area| tables.get_key_value(area)) else {
                choices.gap(line.number, line, UnavailableKind::Header);
                continue;
            };
            let (number, row, rows) = if one_row {
                (line.number, line.row, (line.row, line.row))
            } else {
                let (first, last) = (table.row + 1, table.last_row);
                let rows = self.range.map_or((first, last), |range| {
                    (first.max(range.start().0), last.min(range.end().0))
                });
                (table.line, table.row, rows)
            };
            if !table.visible.is_empty() {
                choices.group(number, line.sheet, row).ranges = Some((*area, rows));
            }
            if !table.hidden.is_empty() {
                choices.withheld = true;
                choices
                    .group(number, line.sheet, row)
                    .gaps
                    .insert(UnavailableKind::Header);
            }
            if table.unsettled(line) {
                choices.gap(line.number, line, UnavailableKind::Cells);
            }
        }
        for line in unknown {
            clock.tick()?;
            choices.gap(line.number, line, UnavailableKind::Cells);
        }
        for line in matched.iter().chain(unknown) {
            clock.tick()?;
            if let Some(table) = area(line).and_then(|area| tables.get(area))
                && !table.complete
            {
                choices.missing = true;
                choices
                    .group(table.line, line.sheet, table.row)
                    .gaps
                    .insert(UnavailableKind::Cells);
            }
        }
        choices.tables = tables;
        Some(choices)
    }
}

struct Group<'a> {
    sheet: &'a str,
    row: usize,
    /// The table whose labels name this group's candidates, and the rows they span.
    ranges: Option<(&'a str, (usize, usize))>,
    gaps: BTreeSet<UnavailableKind>,
}

/// Candidate ranges and evidence gaps in document order. A position is an indexed
/// line and an ordinal on that line, so a page starts without listing earlier ones.
#[derive(Default)]
pub(super) struct Choices<'a> {
    tables: BTreeMap<&'a str, Table<'a>>,
    lines: BTreeMap<usize, Group<'a>>,
    /// A matching header is hidden.
    withheld: bool,
    /// The index did not keep a cell that the read needs.
    missing: bool,
}

pub(super) enum Choice {
    Candidate(CellCandidate),
    Gap(UnavailableContent),
}

impl<'a> Choices<'a> {
    fn group(&mut self, line: usize, sheet: &'a str, row: usize) -> &mut Group<'a> {
        self.lines.entry(line).or_insert_with(|| Group {
            sheet,
            row,
            ranges: None,
            gaps: BTreeSet::new(),
        })
    }

    fn gap(&mut self, number: usize, line: &Line<'a>, kind: UnavailableKind) {
        self.missing |= kind == UnavailableKind::Cells;
        self.group(number, line.sheet, line.row).gaps.insert(kind);
    }

    fn candidates(&self, group: &Group) -> usize {
        group
            .ranges
            .filter(|(_, (first, last))| first <= last)
            .and_then(|(area, _)| self.tables.get(area))
            .map_or(0, |table| table.visible.len())
    }

    fn total(&self, group: &Group) -> usize {
        self.candidates(group) + usize::from(!group.gaps.is_empty())
    }

    fn any(&self) -> bool {
        self.lines.values().any(|group| self.total(group) > 0)
    }

    /// At least one range is known. Otherwise the reply holds gaps only.
    pub(super) fn any_candidate(&self) -> bool {
        self.lines.values().any(|group| self.candidates(group) > 0)
    }

    /// A position that a continuation may name.
    pub(super) fn holds(&self, line: usize, ordinal: usize) -> bool {
        self.lines
            .get(&line)
            .is_some_and(|group| ordinal < self.total(group))
    }

    /// Build one choice at a time, from a position onward.
    pub(super) fn from(
        &self,
        line: usize,
        ordinal: usize,
    ) -> impl Iterator<Item = ((usize, usize), Choice)> {
        self.lines.range(line..).flat_map(move |(at, group)| {
            let candidates = self.candidates(group);
            let total = self.total(group);
            let first = if *at == line { ordinal } else { 0 };
            (first..total).map(move |ordinal| {
                let choice = if ordinal < candidates {
                    self.candidate(group, ordinal)
                } else {
                    None
                };
                let choice = choice.unwrap_or_else(|| {
                    Choice::Gap(UnavailableContent {
                        location: DocumentLocation::WorksheetRow {
                            sheet: group.sheet.into(),
                            row: group.row,
                        },
                        cell: None,
                        content: group.gaps.iter().copied().collect(),
                    })
                });
                ((*at, ordinal), choice)
            })
        })
    }

    fn candidate(&self, group: &Group, ordinal: usize) -> Option<Choice> {
        let (area, (first, last)) = group.ranges?;
        let table = self.tables.get(area)?;
        let header = table.visible.get(ordinal)?;
        let column = header.column;
        Some(Choice::Candidate(CellCandidate {
            sheet: group.sheet.into(),
            range: CellRange::describe((first, column), (last, column)),
            header: header.value.clone(),
            header_cell: CellRange::describe((table.row, column), (table.row, column)),
        }))
    }
}

/// The matched row stores nothing under this header. Merges never supply a value.
fn blank(line: &Line, table: &Table, header: &TableCellEvidence, hidden: bool) -> CellExcerpt {
    let column = header.column;
    let excerpt = DocumentExcerpt {
        text: String::new(),
        start_line: line.number,
        end_line: line.number,
        location: line.location.clone(),
        heading_path: Vec::new(),
        cell: Some(format!("{}{}", column_letters(column), line.row)),
        header: (!hidden).then(|| CellHeader {
            text: header.value.clone(),
            cell: CellRange::describe((table.row, column), (table.row, column)),
            basis: table.basis.into(),
        }),
        formula: None,
        blocks: None,
        hidden: line.hidden_row() || header.hidden,
    };
    CellExcerpt {
        excerpt,
        formula_withheld: false,
    }
}
