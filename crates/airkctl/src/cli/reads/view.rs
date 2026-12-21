// SPDX-License-Identifier: Apache-2.0
//! `search` and `read` for people: plain text and the Markdown preview.
//!
//! Both say what the reply says: the resolved scope, coverage and its gaps,
//! index freshness, a source that no longer matches, matches that filters
//! hid, cells that were withheld, content the index cannot supply and the
//! ranges of an ambiguous column. Neither adds a fact.
use crate::contract::{
    markdown::{MarkdownItem, MarkdownPage, code, freshness_text, gap_text, render, total_text},
    reads::ReadRequest,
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

/// The Markdown preview of one page.
pub(super) fn markdown(
    request: &ReadRequest,
    reply: &EvidenceReadReply,
    selected: Option<&[usize]>,
) -> String {
    let items = items(reply);
    let notes = notes(reply);
    render(&MarkdownPage {
        command: request.command(),
        status: &reply.status,
        freshness: reply.status.index_freshness,
        total: match &reply.result {
            EvidenceResult::Search(output) => Some(output.total),
            EvidenceResult::Read(_) | EvidenceResult::Overview(_) => None,
        },
        items: &items,
        selected,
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
                let mut title = code(&spelled(&reply.status, &result.at, &result.path));
                if let Some(place) = result_place(result) {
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
                    code(&spelled(&reply.status, &read.at, &read.path)),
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
                        code(&document.path),
                        place(&excerpt.location, excerpt.cell.as_deref())
                    );
                    for detail in excerpt_details(excerpt) {
                        let _ = write!(title, "; {detail}");
                    }
                    item(position, title, excerpt.text.clone())
                })
                .collect(),
        },
        // No command of this build asks for an overview.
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
    if let Some(freshness) = status.index_freshness {
        let _ = write!(out, "   Index {}", freshness_text(freshness));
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
        let _ = writeln!(out, "Gap   {}", gap_text(status, gap));
    }
    out
}

/// The text a person reads. `next` is the command of the following page.
pub(super) fn text(reply: &EvidenceReadReply, next: Option<&str>) -> String {
    let status = &reply.status;
    let mut out = header(status);
    match &reply.result {
        EvidenceResult::Search(output) => search_text(&mut out, status, output),
        EvidenceResult::Read(output) => match output.as_ref() {
            ReadOutput::Code(read) => code_text(&mut out, status, read),
            ReadOutput::Document(document) => document_text(&mut out, document),
        },
        // No command of this build asks for an overview.
        EvidenceResult::Overview(_) => {}
    }
    for note in notes(reply) {
        let _ = writeln!(out, "\nNote  {note}");
    }
    if let Some(next) = next {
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
        if let Some(place) = result_place(result) {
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
            place(&excerpt.location, excerpt.cell.as_deref())
        );
        for detail in excerpt_details(excerpt) {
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
fn excerpt_details(excerpt: &DocumentExcerpt) -> Vec<String> {
    let mut details = Vec::new();
    if !excerpt.heading_path.is_empty() {
        details.push(format!("under {}", excerpt.heading_path.join(" / ")));
    }
    if let Some(header) = &excerpt.header {
        details.push(format!(
            "column {:?} from {} ({})",
            header.text,
            header.cell,
            header.basis.replace('_', " ")
        ));
    }
    if let Some(formula) = &excerpt.formula {
        details.push(format!(
            "formula {}{}",
            formula.text,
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
fn notes(reply: &EvidenceReadReply) -> Vec<String> {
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
                        "The reply reached its byte limit. Continue with --lines {}:<end>.",
                        read.lines.end + 1
                    ));
                }
            }
            ReadOutput::Document(document) => document_notes(document, &mut notes),
        },
        EvidenceResult::Overview(_) => {}
    }
    notes
}

fn document_notes(document: &DocumentReply, notes: &mut Vec<String>) {
    if matches!(document.outcome, DocumentOutcome::Ambiguous) {
        notes.push("More than one cell matches. Choose one range:".into());
        for candidate in &document.candidates {
            notes.push(format!(
                "--sheet {:?} --range {} (column {:?} from {})",
                candidate.sheet, candidate.range, candidate.header, candidate.header_cell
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
            place(&entry.location, entry.cell.as_deref()),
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

fn result_place(result: &SearchResult) -> Option<String> {
    result
        .citation
        .as_ref()
        .map(|citation| place(&citation.location, citation.cells.as_deref()))
}

/// One original locator in words.
fn place(location: &DocumentLocation, cell: Option<&str>) -> String {
    match location {
        DocumentLocation::Lines { start, end } if start == end => format!("line {start}"),
        DocumentLocation::Lines { start, end } => format!("lines {start} to {end}"),
        DocumentLocation::Block { number } => format!("paragraph {number}"),
        DocumentLocation::Slide { number } => format!("slide {number}"),
        DocumentLocation::TableRow { table, row } => format!("table {table}, row {row}"),
        DocumentLocation::WorksheetRow { sheet, row } => match cell {
            Some(cell) => format!("sheet {sheet}, {cell}"),
            None => format!("sheet {sheet}, row {row}"),
        },
        DocumentLocation::Mapped { region } => match region {
            RegionLocation::Embedded { region_id, .. } => format!("embedded region {region_id}"),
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

/// The command of the next page: the one that ran, with its page token
/// replaced. `None` when an argument is not text.
pub(in crate::cli) fn next_command(
    arguments: &[std::ffi::OsString],
    token: &str,
) -> Option<String> {
    let mut line = vec!["airk".to_owned()];
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        let argument = argument.to_str()?;
        match argument {
            "--" => {
                line.extend(["--continue".into(), shell_word(token), "--".into()]);
                for argument in rest {
                    line.push(shell_word(argument.to_str()?));
                }
                return Some(line.join(" "));
            }
            // A refreshed first page continues the snapshot it read.
            "--refresh" => {}
            "--continue" => {
                rest.next();
            }
            _ if argument.starts_with("--continue=") => {}
            _ => line.push(shell_word(argument)),
        }
    }
    line.extend(["--continue".into(), shell_word(token)]);
    Some(line.join(" "))
}

/// Quote one word for PowerShell on Windows and for a POSIX shell elsewhere.
fn shell_word(word: &str) -> String {
    let plain = !word.is_empty()
        && word.chars().all(|character| {
            character.is_alphanumeric() || matches!(character, '-' | '_' | '.' | '/' | ':' | '=')
        });
    if plain {
        word.to_owned()
    } else if cfg!(windows) {
        format!("'{}'", word.replace('\'', "''"))
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}
