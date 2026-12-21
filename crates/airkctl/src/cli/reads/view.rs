// SPDX-License-Identifier: Apache-2.0
//! `search`, `read` and `overview` for people: plain text and the Markdown
//! preview. An overview has claims instead of passages, so [`super::overview`]
//! writes its page.
//!
//! Both say what the reply says: the resolved scope, coverage and its gaps,
//! index freshness, a source that no longer matches, matches that filters
//! hid, cells that were withheld, content the index cannot supply and the
//! ranges of an ambiguous column. Neither adds a fact.
use super::{
    super::{
        Selection,
        printed::{Shell, next_page, options},
    },
    overview,
};
use crate::contract::{
    literal::Style,
    markdown::{
        MarkdownItem, MarkdownPage, freshness_text, gap_text, member_name, render, total_text,
    },
    reads::{CheckedRead, ReadRequest},
};
use airk_core::{
    DocumentLocation,
    agent_assist::{
        document::{DocumentExcerpt, DocumentOutcome, DocumentReply, UnavailableKind},
        tools::LimitReached,
    },
    evidence_read::{
        CodeRead, EvidenceReadReply, EvidenceResult, ReadOutput, SearchOutput, SearchResult,
    },
    evidence_report::{CoverageState, ReadStatus},
    location::RegionLocation,
    location_selection::Location,
    result_page::{HitKind, ResultCategory},
    verification::SourceCheckState,
};
use std::fmt::Write;

/// The page of an overview. [`super::native::ask`] took only the answer to
/// the operation that it sent, so an overview reply has overview arguments.
fn overview_page(
    selection: &Selection,
    read: &CheckedRead,
    reply: &EvidenceReadReply,
    style: Style,
) -> Option<String> {
    let (ReadRequest::Overview(args), EvidenceResult::Overview(profile)) =
        (&read.request, &reply.result)
    else {
        return None;
    };
    let asked = overview::Asked {
        args,
        options: &read.typed,
        control: selection.control.as_deref(),
    };
    let page = overview::OverviewPage {
        status: &reply.status,
        reply: profile,
        continuation: reply.continuation.as_deref(),
    };
    Some(overview::render(&asked, &page, style))
}

/// The Markdown preview of one page.
pub(super) fn markdown(
    selection: &Selection,
    read: &CheckedRead,
    reply: &EvidenceReadReply,
) -> String {
    if let Some(page) = overview_page(selection, read, reply, Style::Markdown) {
        return page;
    }
    let items = items(reply);
    let notes = notes(reply, Style::Markdown);
    render(&MarkdownPage {
        command: read.request.command(),
        status: &reply.status,
        total: match &reply.result {
            EvidenceResult::Search(output) => Some(output.total),
            EvidenceResult::Read(_) | EvidenceResult::Overview(_) => None,
        },
        items: &items,
        selected: read.select.as_deref(),
        more: reply.continuation.is_some(),
        notes: &notes,
    })
}

/// How many results `--select` can name on this page.
pub(super) fn returned(reply: &EvidenceReadReply) -> usize {
    match &reply.result {
        EvidenceResult::Search(output) => output.results.len(),
        EvidenceResult::Read(output) => match output.as_ref() {
            ReadOutput::Code(_) => 1,
            ReadOutput::Document(document) => document.locations.len(),
        },
        EvidenceResult::Overview(output) => output.claims.len(),
    }
}

fn items(reply: &EvidenceReadReply) -> Vec<MarkdownItem> {
    let item = |position: usize, title: String, text: String| MarkdownItem {
        position: position + 1,
        title,
        // References arrive with the citation tokens of T11.
        reference: None,
        text,
    };
    match &reply.result {
        EvidenceResult::Search(output) => output
            .results
            .iter()
            .enumerate()
            .map(|(position, result)| {
                let mut title =
                    Style::Markdown.name(&spelled(&reply.status, &result.at, &result.path));
                if let Some(place) = result_place(result, Style::Markdown) {
                    let _ = write!(title, " {place}");
                }
                if let Some(state) = result.verification.and_then(unmatched) {
                    let _ = write!(title, "; {state}");
                }
                item(position, title, result.text.clone().unwrap_or_default())
            })
            .collect(),
        EvidenceResult::Read(output) => match output.as_ref() {
            ReadOutput::Code(read) => {
                let mut title = format!(
                    "{} lines {} to {}",
                    Style::Markdown.name(&spelled(&reply.status, &read.at, &read.path)),
                    read.lines.start,
                    read.lines.end
                );
                if let Some(state) = unmatched(read.verification) {
                    let _ = write!(title, "; {state}");
                }
                vec![item(0, title, read.text.clone())]
            }
            ReadOutput::Document(document) => document
                .locations
                .iter()
                .enumerate()
                .map(|(position, excerpt)| {
                    let mut title = format!(
                        "{}, {}",
                        Style::Markdown.name(&document.path),
                        place(&excerpt.location, excerpt.cell.as_deref(), Style::Markdown)
                    );
                    for detail in excerpt_details(excerpt, Style::Markdown) {
                        let _ = write!(title, "; {detail}");
                    }
                    item(position, title, excerpt.text.clone())
                })
                .collect(),
        },
        // `overview_page` writes it.
        EvidenceResult::Overview(_) => Vec::new(),
    }
}

/// The scope as it was resolved, its freshness and its coverage.
pub(in crate::cli) fn header(status: &ReadStatus) -> String {
    let mut out = String::new();
    let folders = match status.members.len() {
        1 => "1 folder".to_owned(),
        count => format!("{count} folders"),
    };
    let _ = write!(out, "{}   {folders}", status.scope);
    if let Some(freshness) = freshness_text(status, |index_id| member_name(status, index_id)) {
        let _ = write!(out, "   Index {freshness}");
    }
    let _ = writeln!(
        out,
        "   Coverage {}",
        match status.coverage {
            CoverageState::Complete => "complete",
            CoverageState::Partial => "partial",
        }
    );
    for gap in &status.coverage_gaps {
        let _ = writeln!(out, "Gap   {}", gap_text(status, gap, Style::Text));
    }
    out
}

/// The text a person reads. It ends with the command of the following page.
pub(super) fn text(selection: &Selection, read: &CheckedRead, reply: &EvidenceReadReply) -> String {
    if let Some(page) = overview_page(selection, read, reply, Style::Text) {
        return page;
    }
    let status = &reply.status;
    let mut out = header(status);
    match &reply.result {
        EvidenceResult::Search(output) => search_text(&mut out, status, output),
        EvidenceResult::Read(output) => match output.as_ref() {
            ReadOutput::Code(read) => code_text(&mut out, status, read),
            ReadOutput::Document(document) => document_text(&mut out, document),
        },
        // `overview_page` writes it.
        EvidenceResult::Overview(_) => {}
    }
    for note in notes(reply, Style::Text) {
        let _ = writeln!(out, "\nNote  {note}");
    }
    if let Some(token) = &reply.continuation {
        let next = next_page(&selection.arguments, token, Shell::host());
        let _ = writeln!(out, "\nMore  {next}");
    }
    out
}

fn search_text(out: &mut String, status: &ReadStatus, output: &SearchOutput) {
    if output.results.is_empty() {
        let _ = writeln!(out, "\nNo results.");
    }
    for (position, result) in output.results.iter().enumerate() {
        let _ = write!(
            out,
            "\n{:>3}  {}",
            position + 1,
            spelled(status, &result.at, &result.path)
        );
        if let Some(place) = result_place(result, Style::Text) {
            let _ = write!(out, "  {place}");
        }
        let _ = write!(
            out,
            "  [{}, {}]",
            category(result.category),
            hit(result.hit)
        );
        if let Some(state) = result.verification.and_then(unmatched) {
            let _ = write!(out, "  {state}");
        }
        let _ = writeln!(out);
        for line in result.text.iter().flat_map(|text| text.lines()) {
            let _ = writeln!(out, "     {line}");
        }
        if let Some(definition) = &result.definition {
            let _ = writeln!(
                out,
                "     in {}, lines {} to {}",
                definition.name, definition.start_line, definition.end_line
            );
        }
    }
    let _ = writeln!(out, "\nTotal {}", total_text(output.total));
}

fn code_text(out: &mut String, status: &ReadStatus, read: &CodeRead) {
    let _ = write!(
        out,
        "\n{}  lines {} to {} of {}",
        spelled(status, &read.at, &read.path),
        read.lines.start,
        read.lines.end,
        read.total_lines
    );
    if let Some(state) = unmatched(read.verification) {
        let _ = write!(out, "  {state}");
    }
    let _ = writeln!(out);
    let width = read.lines.end.to_string().len();
    for (offset, line) in read.text.lines().enumerate() {
        let _ = writeln!(out, "{:>width$}  {line}", read.lines.start + offset);
    }
}

fn document_text(out: &mut String, document: &DocumentReply) {
    let _ = writeln!(out, "\n{}", document.path);
    if document.locations.is_empty() && matches!(document.outcome, DocumentOutcome::NothingFound) {
        let _ = writeln!(out, "\nNo results.");
    }
    for excerpt in &document.locations {
        let _ = write!(
            out,
            "\n  {}",
            place(&excerpt.location, excerpt.cell.as_deref(), Style::Text)
        );
        for detail in excerpt_details(excerpt, Style::Text) {
            let _ = write!(out, "; {detail}");
        }
        let _ = writeln!(out);
        for line in excerpt.text.lines() {
            let _ = writeln!(out, "    {line}");
        }
    }
}

/// What qualifies one excerpt: its headings, column header, formula, Word
/// paragraphs and whether the workbook hides it.
fn excerpt_details(excerpt: &DocumentExcerpt, style: Style) -> Vec<String> {
    let mut details = Vec::new();
    if !excerpt.heading_path.is_empty() {
        let headings: Vec<String> = (excerpt.heading_path.iter())
            .map(|heading| style.name(heading))
            .collect();
        details.push(format!("under {}", headings.join(" / ")));
    }
    if let Some(header) = &excerpt.header {
        details.push(format!(
            "column {} from {} ({})",
            label(&header.text, style),
            header.cell,
            header.basis.replace('_', " ")
        ));
    }
    if let Some(formula) = &excerpt.formula {
        details.push(format!(
            "formula {}{}",
            style.name(&formula.text),
            if formula.cached {
                ", showing its stored result"
            } else {
                ", with no stored result"
            }
        ));
    }
    if let Some([first, last]) = excerpt.blocks {
        details.push(if first == last {
            format!("paragraph {first}")
        } else {
            format!("paragraphs {first} to {last}")
        });
    }
    if excerpt.hidden {
        details.push("hidden in the workbook".into());
    }
    details
}

/// What the reply left out or asks the reader to choose.
fn notes(reply: &EvidenceReadReply, style: Style) -> Vec<String> {
    let mut notes = Vec::new();
    match &reply.result {
        EvidenceResult::Search(output) => {
            if let Some(filtered) = &output.filtered {
                if filtered.hid_every_match {
                    notes.push("Every match was hidden by this search's filters.".into());
                }
                if !filtered.hidden.is_empty() {
                    let hidden: Vec<&str> = filtered.hidden.iter().copied().map(category).collect();
                    notes.push(format!(
                        "The filters hid matches in {}.",
                        hidden.join(" and ")
                    ));
                }
            }
        }
        EvidenceResult::Read(output) => match output.as_ref() {
            ReadOutput::Code(read) => {
                if read.truncated {
                    notes.push(format!(
                        "The reply reached its byte limit. Continue with {}.",
                        style.exact(&format!("--lines {}:<end>", read.lines.end + 1))
                    ));
                }
            }
            ReadOutput::Document(document) => document_notes(document, style, &mut notes),
        },
        EvidenceResult::Overview(_) => {}
    }
    notes
}

fn document_notes(document: &DocumentReply, style: Style, notes: &mut Vec<String>) {
    if matches!(document.outcome, DocumentOutcome::Ambiguous) {
        notes.push("More than one cell matches. Choose one range:".into());
        for candidate in &document.candidates {
            notes.push(format!(
                "{} (column {} from {})",
                options(
                    &[("--sheet", &candidate.sheet), ("--range", &candidate.range)],
                    Shell::host(),
                    style,
                ),
                label(&candidate.header, style),
                candidate.header_cell
            ));
        }
    }
    if matches!(document.outcome, DocumentOutcome::Incomplete) {
        notes.push("The index did not keep enough of this document to answer fully.".into());
    }
    if document.hidden_cells_omitted {
        notes.push("Hidden cells or a hidden header of this selection were left out.".into());
    }
    for entry in &document.unavailable {
        let content: Vec<&str> = entry.content.iter().copied().map(unavailable).collect();
        notes.push(format!(
            "Not available at {}: {}.",
            place(&entry.location, entry.cell.as_deref(), style),
            content.join(", ")
        ));
    }
    if document.indexed_detail_limited {
        notes.push("The index holds limited detail for this document.".into());
    }
    if document.truncated {
        notes.push(
            match document.limit_reached {
                Some(LimitReached::Time) => "The passage was cut at the time limit.",
                Some(LimitReached::Size) => "The passage was cut at the reply size limit.",
                None => "The passage was cut.",
            }
            .into(),
        );
    }
}

/// The path as the caller can paste it back: qualified by its folder when the
/// reply covers more than one.
fn spelled(status: &ReadStatus, at: &Location, path: &str) -> String {
    match status
        .members
        .iter()
        .find(|member| member.index_id == at.index_id)
    {
        Some(member) if status.members.len() > 1 => format!("{}:{path}", member.name),
        _ => path.to_owned(),
    }
}

fn result_place(result: &SearchResult, style: Style) -> Option<String> {
    result
        .citation
        .as_ref()
        .map(|citation| place(&citation.location, citation.cells.as_deref(), style))
}

/// A column header, which stands in quotes in plain text.
fn label(header: &str, style: Style) -> String {
    match style {
        Style::Text => format!("{header:?}"),
        Style::Markdown => style.name(header),
    }
}

/// One original locator in words.
fn place(location: &DocumentLocation, cell: Option<&str>, style: Style) -> String {
    match location {
        DocumentLocation::Lines { start, end } if start == end => format!("line {start}"),
        DocumentLocation::Lines { start, end } => format!("lines {start} to {end}"),
        DocumentLocation::Block { number } => format!("paragraph {number}"),
        DocumentLocation::Slide { number } => format!("slide {number}"),
        DocumentLocation::TableRow { table, row } => format!("table {table}, row {row}"),
        DocumentLocation::WorksheetRow { sheet, row } => {
            let sheet = style.name(sheet);
            match cell {
                Some(cell) => format!("sheet {sheet}, {cell}"),
                None => format!("sheet {sheet}, row {row}"),
            }
        }
        DocumentLocation::Mapped { region } => match region {
            RegionLocation::Embedded { region_id, .. } => {
                format!("embedded region {}", style.name(region_id))
            }
            RegionLocation::NotebookCell {
                position,
                local_start_line,
                local_end_line,
                ..
            } => format!("notebook cell {position}, lines {local_start_line} to {local_end_line}"),
        },
    }
}

/// Why a source no longer supports its result; `None` when it matched.
fn unmatched(state: SourceCheckState) -> Option<&'static str> {
    Some(match state {
        SourceCheckState::Matched => return None,
        SourceCheckState::Mismatch => "source changed since indexing",
        SourceCheckState::Missing => "source missing",
        SourceCheckState::ChangedDuringCheck => "source changed during the check",
        SourceCheckState::PublicationExpired => "index changed during the check",
        SourceCheckState::Unreadable
        | SourceCheckState::OutOfScope
        | SourceCheckState::BudgetExhausted
        | SourceCheckState::Unsupported => "source not checked",
    })
}

const fn category(category: ResultCategory) -> &'static str {
    match category {
        ResultCategory::Code => "code",
        ResultCategory::Tests => "tests",
        ResultCategory::Configuration => "configuration",
        ResultCategory::Documents => "documents",
        ResultCategory::Misc => "misc",
    }
}

const fn hit(kind: HitKind) -> &'static str {
    match kind {
        HitKind::Definition => "definition",
        HitKind::Reference => "reference",
        HitKind::File => "file",
        HitKind::Text => "text",
    }
}

const fn unavailable(kind: UnavailableKind) -> &'static str {
    match kind {
        UnavailableKind::Notes => "notes",
        UnavailableKind::Chart => "chart",
        UnavailableKind::ImageText => "image text",
        UnavailableKind::Header => "column header",
        UnavailableKind::Cells => "some cells of the row",
        UnavailableKind::Formula => "formula",
    }
}
