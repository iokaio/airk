// SPDX-License-Identifier: Apache-2.0
//! The everyday reads for people: plain text and the Markdown preview. An
//! overview has claims instead of passages, so [`super::overview`] writes its
//! page.
//!
//! Both say what the reply says: the resolved scope, coverage and its gaps,
//! index freshness, a source that no longer matches, matches that filters
//! hid, cells that were withheld, content the index cannot supply and the
//! ranges of an ambiguous column. Neither adds a fact. Markdown and JSON carry
//! the reference of each citation. Text says once how to get it.
use super::{
    super::{
        Selection,
        printed::{Shell, command, next_page, option, options, unrepeatable, with_member},
    },
    map, overview,
};
use crate::contract::{
    literal::{Style, literal, printable, quoted, visible},
    markdown::{
        MarkdownItem, MarkdownPage, freshness_text, gap_text_with_names, member_name,
        render_with_names, total_text,
    },
    reads::{CheckedRead, ReadRequest, line_range},
};
use airk_core::{
    DocumentLocation,
    agent_assist::{
        document::{DocumentExcerpt, DocumentOutcome, DocumentReply, UnavailableKind},
        tools::LimitReached,
    },
    change_map::ChangeMapReply,
    evidence_read::{
        CodeRead, DEFAULT_READ_LINES, EvidenceReadReply, EvidenceResult, MAX_READ_LINES,
        OutlineRead, ReadOutput, SearchOutput, SearchResult,
    },
    evidence_reference::{EvidenceReference, ReferenceOutcome, UncheckedCause, VerifyOutput},
    evidence_report::{ContentStaleness, CoverageState, ReadStatus},
    index_catalog::IndexId,
    index_freshness::IndexFreshness,
    location::RegionLocation,
    location_selection::Location,
    project_profile::CitedSource,
    result_page::{HitKind, MatchMode, ResultCategory, ResultTotal},
    verification::SourceCheckState,
};
use serde_json::json;
use std::{collections::BTreeMap, fmt::Write};

/// The page of an overview. [`super::native::ask`] took only the answer to
/// the operation that it sent, so an overview reply has overview arguments.
fn overview_page(
    selection: &Selection,
    read: &CheckedRead,
    reply: &EvidenceReadReply,
    style: Style,
    folder_names: &BTreeMap<IndexId, String>,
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
    Some(overview::render(&asked, &page, style, folder_names))
}

/// The Markdown preview of one page.
pub(super) fn markdown(
    selection: &Selection,
    read: &CheckedRead,
    reply: &EvidenceReadReply,
    folder_names: &BTreeMap<IndexId, String>,
) -> String {
    if let Some(page) = overview_page(selection, read, reply, Style::Markdown, folder_names) {
        return page;
    }
    let items = items(reply);
    let notes = notes(selection, read, reply, Style::Markdown);
    render_with_names(
        &MarkdownPage {
            command: read.request.command(),
            status: &reply.status,
            total: match &reply.result {
                EvidenceResult::Search(output) => Some(output.total),
                EvidenceResult::Map(output) => Some(output.total),
                EvidenceResult::Read(output) => match output.as_ref() {
                    ReadOutput::Outline(outline) => Some(outline.total),
                    ReadOutput::Code(_) | ReadOutput::Document(_) => None,
                },
                EvidenceResult::Overview(_) | EvidenceResult::Verify(_) => None,
            },
            items: &items,
            selected: read.select.as_deref(),
            more: reply.continuation.is_some(),
            notes: &notes,
        },
        folder_names,
    )
}

/// How many results `--select` can name on this page.
pub(super) fn returned(reply: &EvidenceReadReply) -> usize {
    match &reply.result {
        EvidenceResult::Search(output) => output.results.len(),
        EvidenceResult::Read(output) => match output.as_ref() {
            ReadOutput::Code(_) => 1,
            ReadOutput::Document(document) => document.locations.len(),
            ReadOutput::Outline(outline) => outline.entries.len(),
        },
        EvidenceResult::Overview(output) => output.claims.len(),
        EvidenceResult::Map(output) => output.relationships.len(),
        EvidenceResult::Verify(_) => 1,
    }
}

fn items(reply: &EvidenceReadReply) -> Vec<MarkdownItem> {
    let item =
        |position: usize, title: String, reference: &Option<String>, text: String| MarkdownItem {
            position: position + 1,
            title,
            reference: reference.clone(),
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
                if let Some(state) =
                    checked_with_staleness(&output.verification, &result.at, result.staleness)
                {
                    let _ = write!(title, "; {state}");
                }
                item(
                    position,
                    title,
                    &result.reference,
                    result.text.clone().unwrap_or_default(),
                )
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
                if let Some(state) = unmatched_with_staleness(read.verification, read.staleness) {
                    let _ = write!(title, "; {state}");
                }
                vec![item(0, title, &read.reference, read.text.clone())]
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
                    if let Some(note) = staleness_text(document.staleness) {
                        let _ = write!(title, "; {note}");
                    }
                    for detail in excerpt_details(excerpt, Style::Markdown) {
                        let _ = write!(title, "; {detail}");
                    }
                    item(position, title, &None, excerpt.text.clone())
                })
                .collect(),
            ReadOutput::Outline(outline) => outline
                .entries
                .iter()
                .enumerate()
                .map(|(position, entry)| {
                    let mut title = format!(
                        "{} {}",
                        Style::Markdown.name(&spelled(&reply.status, &outline.at, &outline.path)),
                        place(
                            &entry.citation.location,
                            entry.citation.cells.as_deref(),
                            Style::Markdown
                        )
                    );
                    if let Some(state) =
                        unmatched_with_staleness(outline.verification, outline.staleness)
                    {
                        let _ = write!(title, "; {state}");
                    }
                    let text = format!(
                        "{} [{}, level {}]",
                        literal(&entry.name),
                        entry.kind,
                        entry.level
                    );
                    item(position, title, &entry.reference, text)
                })
                .collect(),
        },
        EvidenceResult::Map(output) => output
            .relationships
            .iter()
            .enumerate()
            .map(|(position, row)| {
                let (path, spot) = map::near(&reply.status, row, Style::Markdown);
                let mut title = path;
                if let Some(spot) = spot {
                    let _ = write!(title, " {spot}");
                }
                let _ = write!(title, "; {}", map::label(row));
                if let Some(citation) = row.citations.first()
                    && let Some(state) = state_of(&output.verification, &citation.at)
                {
                    let _ = write!(title, "; {state}");
                }
                let mut lines = map::lines(&reply.status, output, row);
                if let Some(reference) = &row.target_reference {
                    lines.push(format!("Reference of the other end: {reference}"));
                }
                item(position, title, &row.reference, lines.join("\n"))
            })
            .collect(),
        EvidenceResult::Verify(output) => vec![item(
            0,
            format!(
                "{} {}; {}",
                Style::Markdown.name(&spelled(
                    &reply.status,
                    &output.cited.at,
                    &output.cited.path
                )),
                place(&output.location, output.cells.as_deref(), Style::Markdown),
                outcome(output.outcome)
            ),
            &Some(output.reference.clone()),
            verdict(&reply.status, output),
        )],
        // `overview_page` writes it.
        EvidenceResult::Overview(_) => Vec::new(),
    }
}

/// The scope as it was resolved, its freshness and its coverage.
pub(in crate::cli) fn header_with_names(
    status: &ReadStatus,
    folder_names: &BTreeMap<IndexId, String>,
) -> String {
    let mut out = String::new();
    let folders = match status.members.len() {
        1 => "1 folder".to_owned(),
        count => format!("{count} folders"),
    };
    let _ = write!(out, "{}   {folders}", visible(&status.scope));
    if let Some(freshness) = freshness_text(status, |index_id| {
        Style::Text.name(&member_name(status, index_id))
    }) {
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
        let _ = writeln!(
            out,
            "Gap   {}",
            gap_text_with_names(status, gap, Style::Text, folder_names)
        );
    }
    out
}

/// The text a person reads. It ends with the command of the following page.
pub(super) fn text(
    selection: &Selection,
    read: &CheckedRead,
    reply: &EvidenceReadReply,
    folder_names: &BTreeMap<IndexId, String>,
) -> String {
    if let Some(page) = overview_page(selection, read, reply, Style::Text, folder_names) {
        return page;
    }
    let status = &reply.status;
    let mut out = header_with_names(status, folder_names);
    match &reply.result {
        EvidenceResult::Search(output) => search_text(&mut out, status, output),
        EvidenceResult::Read(output) => match output.as_ref() {
            ReadOutput::Code(read) => code_text(&mut out, status, read),
            ReadOutput::Document(document) => document_text(&mut out, document),
            ReadOutput::Outline(outline) => outline_text(&mut out, status, outline),
        },
        EvidenceResult::Map(output) => map_text(&mut out, status, output),
        EvidenceResult::Verify(output) => {
            let _ = writeln!(
                out,
                "\n{}  {}  {}\n     {}",
                literal(&spelled(status, &output.cited.at, &output.cited.path)),
                place(&output.location, output.cells.as_deref(), Style::Text),
                outcome(output.outcome),
                verdict(status, output)
            );
        }
        // `overview_page` writes it.
        EvidenceResult::Overview(_) => {}
    }
    for note in notes(selection, read, reply, Style::Text) {
        let _ = writeln!(out, "\nNote  {note}");
    }
    if refers(&reply.result) {
        let _ = writeln!(
            out,
            "\nRefs  --json and --markdown give each citation a reference for airk read --ref and airk verify."
        );
    }
    if let Some(token) = &reply.continuation {
        let next = next_page(&selection.arguments, token, Shell::host());
        let _ = writeln!(out, "\nMore  {next}");
    }
    printable(&out).into_owned()
}

/// Whether the reply holds a reference that this text leaves out.
fn refers(result: &EvidenceResult) -> bool {
    match result {
        EvidenceResult::Search(output) => {
            (output.results.iter()).any(|result| result.reference.is_some())
        }
        EvidenceResult::Read(output) => match output.as_ref() {
            ReadOutput::Code(read) => read.reference.is_some(),
            ReadOutput::Document(_) => false,
            ReadOutput::Outline(outline) => {
                (outline.entries.iter()).any(|entry| entry.reference.is_some())
            }
        },
        EvidenceResult::Map(output) => (output.relationships.iter())
            .any(|row| row.reference.is_some() || row.target_reference.is_some()),
        EvidenceResult::Overview(_) | EvidenceResult::Verify(_) => false,
    }
}

fn map_text(out: &mut String, status: &ReadStatus, output: &ChangeMapReply) {
    for target in map::targets(status, output) {
        let _ = writeln!(out, "Target   {target}");
    }
    if output.relationships.is_empty() {
        let _ = writeln!(out, "\nNo results.");
    }
    for (position, row) in output.relationships.iter().enumerate() {
        let (path, spot) = map::near(status, row, Style::Text);
        let _ = write!(out, "\n{:>3}  {path}", position + 1);
        if let Some(spot) = spot {
            let _ = write!(out, "  {spot}");
        }
        let _ = write!(out, "  [{}]", map::label(row));
        if let Some(citation) = row.citations.first()
            && let Some(state) = state_of(&output.verification, &citation.at)
        {
            let _ = write!(out, "  {state}");
        }
        let _ = writeln!(out);
        for line in map::lines(status, output, row) {
            let _ = writeln!(out, "     {line}");
        }
    }
    let _ = writeln!(out, "\nTotal {}", total_text(output.total));
}

fn outline_text(out: &mut String, status: &ReadStatus, outline: &OutlineRead) {
    let _ = write!(
        out,
        "\n{}  outline",
        literal(&spelled(status, &outline.at, &outline.path))
    );
    if let Some(state) = unmatched_with_staleness(outline.verification, outline.staleness) {
        let _ = write!(out, "  {state}");
    }
    let _ = writeln!(out);
    if outline.entries.is_empty() {
        let _ = writeln!(out, "\nNo results.");
    }
    for entry in &outline.entries {
        let _ = writeln!(
            out,
            "  {:indent$}{}  {}  [{}]",
            "",
            literal(&entry.name),
            place(
                &entry.citation.location,
                entry.citation.cells.as_deref(),
                Style::Text
            ),
            entry.kind,
            indent = 2 * entry.level as usize
        );
    }
    let _ = writeln!(out, "\nTotal {}", total_text(outline.total));
}

/// The outcome of a verification in one word.
const fn outcome(outcome: ReferenceOutcome) -> &'static str {
    match outcome {
        ReferenceOutcome::Matched => "matched",
        ReferenceOutcome::Moved => "moved",
        ReferenceOutcome::Changed => "changed",
        ReferenceOutcome::Missing => "missing",
        ReferenceOutcome::Unchecked => "unchecked",
    }
}

/// Why nothing was settled.
const fn cause(cause: UncheckedCause) -> &'static str {
    match cause {
        UncheckedCause::NotIndexed => {
            "The index does not hold a file at this place, so none was read."
        }
        UncheckedCause::Unreadable => {
            "The file could not be read, or not proved to be the one of this folder."
        }
        UncheckedCause::SearchIncomplete => {
            "The file is gone, and the search among the files that the index lists with this content was not complete."
        }
    }
}

/// What the outcome means. A lookup for a file that is gone covers what the
/// index lists with the cited content, and the text claims no more.
fn verdict(status: &ReadStatus, output: &VerifyOutput) -> String {
    let mut text = match (output.outcome, output.copies) {
        (ReferenceOutcome::Matched, _) => {
            "The file is at its place and has the cited content.".to_owned()
        }
        (ReferenceOutcome::Changed, _) => "The file is at its place with other content. The whole file is compared, so the change can lie outside the cited passage.".to_owned(),
        (ReferenceOutcome::Moved, _) => "The file is gone. One file that the index lists with this content still has it.".to_owned(),
        (ReferenceOutcome::Missing, None) => "The file is gone, and no file that the index lists with this content still has it.".to_owned(),
        (ReferenceOutcome::Missing, Some(copies)) => format!("The file is gone, and {copies} files that the index lists with this content still have it."),
        (ReferenceOutcome::Unchecked, _) => "Nothing was settled.".to_owned(),
    };
    if let Some(unsettled) = output.cause {
        let _ = write!(text, " {}", cause(unsettled));
    }
    if let Some(moved) = &output.moved_to {
        let _ = write!(
            text,
            " It is at {}.",
            literal(&spelled(status, &moved.at, &moved.path))
        );
    }
    let searched = matches!(
        output.outcome,
        ReferenceOutcome::Moved | ReferenceOutcome::Missing
    ) || output.cause == Some(UncheckedCause::SearchIncomplete);
    if searched && status.index_freshness != Some(IndexFreshness::Current) {
        text.push_str(" Files that changed since the last index run were not searched.");
    }
    text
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
            Style::Text.name(&spelled(status, &result.at, &result.path))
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
        if let Some(state) =
            checked_with_staleness(&output.verification, &result.at, result.staleness)
        {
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
                literal(&definition.name),
                definition.start_line,
                definition.end_line
            );
        }
    }
    let _ = writeln!(out, "\nTotal {}", total_text(output.total));
}

fn code_text(out: &mut String, status: &ReadStatus, read: &CodeRead) {
    let _ = write!(
        out,
        "\n{}  lines {} to {} of {}",
        Style::Text.name(&spelled(status, &read.at, &read.path)),
        read.lines.start,
        read.lines.end,
        read.total_lines
    );
    if let Some(state) = unmatched_with_staleness(read.verification, read.staleness) {
        let _ = write!(out, "  {state}");
    }
    let _ = writeln!(out);
    let width = read.lines.end.to_string().len();
    for (offset, line) in read.text.lines().enumerate() {
        let _ = writeln!(out, "{:>width$}  {line}", read.lines.start + offset);
    }
}

fn document_text(out: &mut String, document: &DocumentReply) {
    let _ = write!(out, "\n{}", Style::Text.name(&document.path));
    if let Some(note) = staleness_text(document.staleness) {
        let _ = write!(out, "  {note}");
    }
    let _ = writeln!(out);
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
            // A formula often holds quotes, which are not worth an escape.
            match style {
                Style::Text => visible(&formula.text),
                Style::Markdown => style.name(&formula.text),
            },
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
fn notes(
    selection: &Selection,
    read: &CheckedRead,
    reply: &EvidenceReadReply,
    style: Style,
) -> Vec<String> {
    let mut notes = Vec::new();
    match &reply.result {
        EvidenceResult::Search(output) => {
            let mut hid_every_match = false;
            if let Some(filtered) = &output.filtered {
                if filtered.hid_every_match {
                    hid_every_match = true;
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
            let whole_words = match &read.request {
                ReadRequest::Search(args) => {
                    args.expr.is_none()
                        && args.kind != Some(HitKind::File)
                        && matches!(
                            args.match_mode.unwrap_or_default(),
                            MatchMode::Terms | MatchMode::Exact
                        )
                }
                _ => false,
            };
            if output.results.is_empty()
                && matches!(output.total, ResultTotal::Exact { count: 0 })
                && reply.status.coverage == CoverageState::Complete
                && !reply.status.members.is_empty()
                && !hid_every_match
                && whole_words
            {
                notes.push("Search matches whole words. Try the full word.".into());
            }
        }
        EvidenceResult::Read(output) => match output.as_ref() {
            ReadOutput::Code(code) => {
                if code.truncated {
                    notes.push(match rest_of(selection, read, code, style) {
                        Some(rest) => format!("The passage was cut. Continue with: {rest}"),
                        None => "The passage was cut.".into(),
                    });
                }
            }
            ReadOutput::Document(document) => document_notes(document, style, &mut notes),
            ReadOutput::Outline(_) => {}
        },
        EvidenceResult::Map(output) => notes = map::notes(&reply.status, output),
        EvidenceResult::Overview(_) | EvidenceResult::Verify(_) => {}
    }
    notes
}

/// The command that reads on from the line where a passage was cut, up to the
/// line that was asked for. It names the folder by its ID, so it means the same
/// file in every scope. There is none when the reply does not say where the
/// asked passage ends.
fn rest_of(
    selection: &Selection,
    read: &CheckedRead,
    code: &CodeRead,
    style: Style,
) -> Option<String> {
    let args = match &read.request {
        ReadRequest::Read(args) => Some(args),
        _ => None,
    };
    let args = args?;
    let asked = match (args.lines.as_deref(), args.reference.as_deref()) {
        (Some(lines), _) => line_range(lines).ok()?.end,
        (None, Some(reference)) => match EvidenceReference::parse(reference).ok()?.location {
            DocumentLocation::Lines { end, .. } => end,
            _ => return None,
        },
        (None, None) => DEFAULT_READ_LINES,
    };
    let start = code.lines.end + 1;
    let end = (asked.min(code.total_lines)).min(start + MAX_READ_LINES - 1);
    if end < start {
        return None;
    }
    let strict = read.request.controls().strict;
    let mut words = Vec::new();
    if let Some(control) = &selection.control {
        words.extend(option("--service-runtime-dir", control));
    }
    words.push("read".into());
    // The parser would take such a path for an option.
    let trailing = code.path.starts_with('-');
    if !trailing {
        words.push(code.path.clone().into());
    }
    words.extend(option("--lines", format!("{start}:{end}")));
    words.extend(option("--in", code.at.index_id.to_string()));
    if strict {
        words.push("--strict".into());
    }
    if let Some(bytes) = read.request.controls().max_bytes {
        words.extend(option("--max-bytes", bytes.to_string()));
    }
    if let Some(timeout) = &read.typed.timeout {
        words.extend(option("--timeout", timeout));
    }
    if trailing {
        words.extend(["--".into(), code.path.clone().into()]);
    }
    Some(match command(&words, Shell::host()) {
        Ok(line) => style.exact(&line),
        Err(reason) => {
            let mut request = json!({
                "in": code.at.index_id,
                "path": code.path,
                "lines": format!("{start}:{end}"),
            });
            if strict {
                request["strict"] = true.into();
            }
            unrepeatable(reason, &style.exact(&with_member(&request, None)))
        }
    })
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
pub(super) fn spelled(status: &ReadStatus, at: &Location, path: &str) -> String {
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
        Style::Text => quoted(header),
        Style::Markdown => style.name(header),
    }
}

/// One original locator in words.
pub(super) fn place(location: &DocumentLocation, cell: Option<&str>, style: Style) -> String {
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

/// Why the cited file at `at` does not support its row. A file that the page
/// does not state was not checked.
pub(super) fn state_of(checks: &[CitedSource], at: &Location) -> Option<&'static str> {
    match checks.iter().find(|file| file.at == *at) {
        Some(file) => unmatched(file.check),
        None => Some("source not checked"),
    }
}

/// The same for a search result, which can name a file that nothing cites.
fn checked_with_staleness(
    checks: &[CitedSource],
    at: &Location,
    staleness: Option<ContentStaleness>,
) -> Option<&'static str> {
    match checks.iter().find(|file| file.at == *at) {
        Some(file) => unmatched_with_staleness(file.check, staleness),
        None => staleness_text(staleness),
    }
}

fn staleness_text(staleness: Option<ContentStaleness>) -> Option<&'static str> {
    match staleness {
        Some(ContentStaleness::FileInUse) => {
            Some("another program is using this file; indexed content may be out of date")
        }
        None => None,
    }
}

fn unmatched_with_staleness(
    state: SourceCheckState,
    staleness: Option<ContentStaleness>,
) -> Option<&'static str> {
    if state == SourceCheckState::Matched {
        return None;
    }
    if staleness == Some(ContentStaleness::FileInUse) {
        return match state {
            SourceCheckState::FileInUse
            | SourceCheckState::Unreadable
            | SourceCheckState::BudgetExhausted
            | SourceCheckState::OutOfScope
            | SourceCheckState::Unsupported => {
                Some("another program is using this file; indexed content may be out of date")
            }
            _ => unmatched(state),
        };
    }
    unmatched(state)
}

/// Why a source no longer supports its result; `None` when it matched.
fn unmatched(state: SourceCheckState) -> Option<&'static str> {
    Some(match state {
        SourceCheckState::Matched => return None,
        SourceCheckState::Mismatch => "source changed since indexing",
        SourceCheckState::Missing => "source missing",
        SourceCheckState::FileInUse => {
            "another program is using this file; indexed content may be out of date"
        }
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
