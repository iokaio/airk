// SPDX-License-Identifier: Apache-2.0
//! Which cells form one table. Declared workbook tables come first. Every other
//! stored cell belongs to a block bounded by blank rows or blank columns. The
//! result is layout evidence: an undeclared header row stays a candidate.
use super::{Rows, address};
use crate::documents::{attribute, require_root, within};
use airk_core::TableCellEvidence;
use anyhow::{Context, Result, ensure};
use quick_xml::{Reader, events::Event};
use std::collections::{BTreeMap, HashMap};

/// Nested blank gaps followed in one worksheet.
const MAX_DEPTH: usize = 64;

/// One table or cell block, as inclusive one-based rows and columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Area {
    pub(super) start: (usize, usize),
    pub(super) end: (usize, usize),
    pub(super) header_row: Option<usize>,
    pub(super) declared: bool,
}

impl Area {
    fn contains(&self, row: usize, column: usize) -> bool {
        (self.start.0..=self.end.0).contains(&row) && self.contains_column(column)
    }

    fn contains_column(&self, column: usize) -> bool {
        (self.start.1..=self.end.1).contains(&column)
    }

    fn shares_columns(&self, other: &Self) -> bool {
        self.start.1 <= other.end.1 && other.start.1 <= self.end.1
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.shares_columns(other) && self.start.0 <= other.end.0 && other.start.0 <= self.end.0
    }

    fn single_row(&self) -> bool {
        self.start.0 == self.end.0
    }
}

/// The relationship IDs of the tables a worksheet says it holds.
pub(super) fn table_parts(xml: &str) -> Result<Vec<String>> {
    let mut reader = Reader::from_str(xml);
    let mut ids = Vec::new();
    loop {
        match reader.read_event()? {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"tablePart" => {
                let id = attribute(&e, b"r:id")?.context("XLSX table part relationship missing")?;
                ensure!(!ids.contains(&id), "duplicate XLSX table part");
                ids.push(id);
                within(ids.len() <= 256, "XLSX sheet exceeds 256 tables")?;
            }
            Event::Eof => return Ok(ids),
            _ => {}
        }
    }
}

/// Read the range that a workbook table part declares.
pub(super) fn declared_table(xml: &str) -> Result<Area> {
    require_root(xml, b"table")?;
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event()? {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"table" => {
                let range = attribute(&e, b"ref")?.context("XLSX table range missing")?;
                let (first, last) = range.split_once(':').unwrap_or((&range, &range));
                let (start, end) = (address(first)?, address(last)?);
                ensure!(
                    start.0 <= end.0 && start.1 <= end.1,
                    "invalid XLSX table range"
                );
                let headers = attribute(&e, b"headerRowCount")?
                    .map(|count| count.parse::<usize>())
                    .transpose()?
                    .unwrap_or(1);
                ensure!(headers <= 1, "invalid XLSX table header count");
                return Ok(Area {
                    start,
                    end,
                    header_row: (headers == 1 && start.0 < end.0).then_some(start.0),
                    declared: true,
                });
            }
            Event::Eof => anyhow::bail!("XLSX table part has no table"),
            _ => {}
        }
    }
}

pub(super) fn stored(cell: &TableCellEvidence) -> bool {
    !cell.value.trim().is_empty() || cell.formula.is_some()
}

/// The area index of each stored cell, by row and column.
pub(super) type Owners = HashMap<(usize, usize), usize>;

/// Group every stored cell of a worksheet, plus the area index of each cell.
pub(super) fn areas(rows: &Rows, declared: Vec<Area>) -> Result<(Vec<Area>, Owners)> {
    within(declared.len() <= 256, "XLSX sheet exceeds 256 tables")?;
    for (index, area) in declared.iter().enumerate() {
        ensure!(
            !declared[..index].iter().any(|other| area.overlaps(other)),
            "XLSX sheet declares overlapping table ranges"
        );
    }
    let mut areas = declared;
    let mut owners = Owners::new();
    let mut free = Vec::new();
    for (row, (_, cells)) in rows {
        for cell in cells.iter().filter(|cell| stored(cell)) {
            match areas
                .iter()
                .position(|area| area.contains(*row, cell.column))
            {
                Some(area) => {
                    owners.insert((*row, cell.column), area);
                }
                None => free.push((*row, cell.column)),
            }
        }
    }
    let mut blocks = Vec::new();
    let mut work = vec![(free, 0usize)];
    while let Some((mut cells, depth)) = work.pop() {
        if cells.is_empty() {
            continue;
        }
        within(
            depth <= MAX_DEPTH,
            "XLSX sheet layout exceeds 64 nested gaps",
        )?;
        cells.sort_unstable();
        let mut parts = split(cells, |cell| cell.0);
        if parts.len() == 1 {
            let mut cells = parts.remove(0);
            cells.sort_unstable_by_key(|cell| (cell.1, cell.0));
            parts = split(cells, |cell| cell.1);
        }
        if parts.len() == 1 {
            blocks.push(parts.remove(0));
        } else {
            work.extend(parts.into_iter().map(|part| (part, depth + 1)));
        }
    }
    let first_block = areas.len();
    let boxes = blocks.iter().map(|cells| bounds(cells)).collect();
    let (joined, merged) = join_single_rows(boxes);
    for (block, cells) in blocks.into_iter().enumerate() {
        for cell in cells {
            owners.insert(cell, first_block + joined[block]);
        }
    }
    areas.extend(merged);
    let mut widths: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for (row, (_, cells)) in rows {
        for cell in cells {
            if cell.formula.is_none()
                && stored(cell)
                && let Some(area) = owners.get(&(*row, cell.column))
            {
                *widths.entry((*area, *row)).or_default() += 1;
            }
        }
    }
    for (index, area) in areas.iter_mut().enumerate().skip(first_block) {
        // A title fills one cell; a header row labels at least two columns. A row
        // with nothing below it labels nothing.
        let mut labels = widths
            .range((index, 0)..(index, area.end.0))
            .map(|((_, row), count)| (*row, *count));
        area.header_row = labels
            .clone()
            .find(|(_, count)| *count > 1)
            .or_else(|| labels.next())
            .map(|(row, _)| row);
    }
    Ok((areas, owners))
}

/// Split ordered cells wherever `position` skips at least one row or column.
fn split(
    cells: Vec<(usize, usize)>,
    position: impl Fn(&(usize, usize)) -> usize,
) -> Vec<Vec<(usize, usize)>> {
    let mut parts: Vec<Vec<(usize, usize)>> = Vec::new();
    let mut previous = None;
    for cell in cells {
        let at = position(&cell);
        if previous.is_none_or(|previous| at > previous + 1) {
            parts.push(Vec::new());
        }
        previous = Some(at);
        parts.last_mut().expect("part started").push(cell);
    }
    parts
}

fn bounds(cells: &[(usize, usize)]) -> Area {
    let mut area = Area {
        start: cells[0],
        end: cells[0],
        header_row: None,
        declared: false,
    };
    for (row, column) in cells {
        area.start = (area.start.0.min(*row), area.start.1.min(*column));
        area.end = (area.end.0.max(*row), area.end.1.max(*column));
    }
    area
}

/// A single row cannot be a table, so a title or a header set apart by blank rows
/// joins the one block below it. A row under an earlier table stays on its own,
/// because nothing shows which table it continues. Returns each block's area index.
fn join_single_rows(boxes: Vec<Area>) -> (Vec<usize>, Vec<Area>) {
    let mut order: Vec<_> = (0..boxes.len()).collect();
    order.sort_by_key(|index| (boxes[*index].start, boxes[*index].end));
    let mut areas: Vec<Option<Area>> = boxes.iter().cloned().map(Some).collect();
    let mut target: Vec<_> = (0..boxes.len()).collect();
    // Only a nearby block can be the next one below. The bound keeps a sheet of
    // scattered single cells linear; anything skipped stays a separate block.
    const NEARBY: usize = 256;
    for (place, index) in order.iter().copied().enumerate().rev() {
        let row = &boxes[index];
        if !row.single_row()
            || order[place.saturating_sub(NEARBY)..place]
                .iter()
                .any(|above| !boxes[*above].single_row() && boxes[*above].shares_columns(row))
        {
            continue;
        }
        let mut below = order[place + 1..]
            .iter()
            .copied()
            .take(NEARBY)
            .filter(|next| {
                areas[*next]
                    .as_ref()
                    .is_some_and(|area| area.start.0 > row.end.0 && area.shares_columns(row))
            });
        let Some(next) = below.next() else { continue };
        let area = areas[next].clone().expect("live area");
        if below.any(|other| {
            areas[other]
                .as_ref()
                .is_some_and(|other| other.start.0 <= area.end.0)
        }) {
            continue;
        }
        areas[next] = Some(Area {
            start: (row.start.0, row.start.1.min(area.start.1)),
            end: (area.end.0, row.end.1.max(area.end.1)),
            ..area
        });
        areas[index] = None;
        target[index] = next;
    }
    let mut places = vec![0; boxes.len()];
    let mut kept = Vec::new();
    for (index, area) in areas.into_iter().enumerate() {
        if let Some(area) = area {
            places[index] = kept.len();
            kept.push(area);
        }
    }
    let joined = (0..boxes.len())
        .map(|mut index| {
            while target[index] != index {
                index = target[index];
            }
            places[index]
        })
        .collect();
    (joined, kept)
}
