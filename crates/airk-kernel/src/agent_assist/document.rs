// SPDX-License-Identifier: Apache-2.0
//! One pinned indexed document, with guarded live verification and bounded delivery.
use crate::{Kernel, current::runtime::revision};
use airk_core::{
    Artifact, Chunk, DocumentLocation, Fact,
    agent_assist::{
        document::{
            CellRange, DOCUMENT_SCHEMA, DocumentExcerpt, DocumentOutcome, DocumentReply,
            DocumentRequest, TIME_LIMIT, document_error,
        },
        tools::{AgentToolErrorCode::*, LimitReached},
    },
    identity::{RevisionToken, framed_digest},
    scoped_reads::ScopeReadRefused,
    verification::{DEFAULT_BYTES, SourceCheckState},
};
use airk_store::current::CurrentRead;
use anyhow::{Context, Result};
use std::{
    path::Path,
    time::{Duration, Instant},
};

impl Kernel {
    pub fn read_document(
        &self,
        request: &DocumentRequest,
        deadline: Instant,
    ) -> Result<DocumentReply> {
        let started = Instant::now();
        let deadline = deadline.min(started + TIME_LIMIT);
        request.validate()?;
        self.check_document_time(deadline)?;
        let read = self.current_reader().map_err(document_read_error)?;
        read.require_path(&request.path)
            .map_err(document_read_error)?;
        let current = revision(read.token().map_err(document_read_error)?);
        let compact = read
            .artifact(&request.path)
            .map_err(document_read_error)?
            .ok_or_else(|| document_error(missing_document(&request.path)))?;
        let source = self
            .document_source(&read, &request.path)
            .map_err(document_read_error)?;
        let attribution = self
            .scoped_source_attribution(&source.root, &source.relative_path)
            .map_err(document_read_error)?;
        if let Some(index) = &request.index
            && attribution
                .as_ref()
                .is_none_or(|(id, _, _)| id.to_string() != *index)
        {
            return Err(document_error(ScopeRefused).into());
        }
        if !document_format(&compact.language) {
            return Err(document_error(UseFileTools).into());
        }
        self.verify_document(&compact, &source, deadline)?;
        let binding = document_binding(&read, current, request)?;
        let position = Position::decode(request.continuation.as_deref(), &binding)?;
        let artifact = read
            .load_retained_bounded(&compact, 64 * 1024 * 1024)
            .map_err(document_read_error)?;
        if artifact.chunks.is_empty() {
            return Err(document_error(UnsupportedFormat).into());
        }

        let elapsed = started.elapsed();
        let reserve = elapsed.clamp(Duration::from_millis(100), Duration::from_secs(2));
        let scan_deadline = deadline.checked_sub(reserve).unwrap_or(started);
        let mut reply = document_page(
            &artifact,
            request,
            current,
            position,
            &binding,
            scan_deadline,
        )?;
        self.verify_document(&compact, &source, deadline)?;
        // The document contract checks the live head after its second saved-source check.
        let now = self.open_current_reader().map_err(document_read_error)?;
        now.require_path(&request.path)
            .map_err(document_read_error)?;
        if revision(now.token().map_err(document_read_error)?) != current {
            return Err(document_error(Stale).into());
        }
        self.check_document_time(deadline)?;
        if reply.locations.is_empty() && reply.continuation.is_none() {
            reply.outcome = DocumentOutcome::NothingFound;
        }
        Ok(reply)
    }

    fn document_source(
        &self,
        read: &CurrentRead,
        path: &str,
    ) -> Result<airk_store::roots::SourceLocation> {
        let state = read
            .collection_state()?
            .context("current source configuration missing")?;
        airk_store::roots::source_location(&self.root_id(), &state.configuration.roots, path)
    }

    fn check_document_time(&self, deadline: Instant) -> Result<()> {
        if Instant::now() >= deadline || self.document_canceled() {
            return Err(document_error(SourceUnverified).into());
        }
        Ok(())
    }

    fn document_canceled(&self) -> bool {
        self.verification_cancellation
            .as_ref()
            .is_some_and(|cancel| cancel.load(std::sync::atomic::Ordering::Relaxed))
    }

    fn verify_document(
        &self,
        artifact: &Artifact,
        source: &airk_store::roots::SourceLocation,
        deadline: Instant,
    ) -> Result<()> {
        self.check_document_time(deadline)?;
        let expected = artifact
            .content_hash
            .parse()
            .map_err(|_| document_error(IndexUnavailable))?;
        let result = airk_ingest::verify_saved_source(
            Path::new(&source.root),
            Path::new(&source.relative_path),
            expected,
            DEFAULT_BYTES,
            deadline,
            &|| self.document_canceled(),
        );
        match result.state {
            SourceCheckState::Matched => Ok(()),
            SourceCheckState::Missing
            | SourceCheckState::Mismatch
            | SourceCheckState::ChangedDuringCheck
            | SourceCheckState::PublicationExpired => Err(document_error(Stale).into()),
            SourceCheckState::OutOfScope => Err(document_error(ScopeRefused).into()),
            _ => Err(document_error(SourceUnverified).into()),
        }
    }
}

fn document_read_error(error: anyhow::Error) -> anyhow::Error {
    document_error(if error.is::<ScopeReadRefused>() {
        ScopeRefused
    } else {
        IndexUnavailable
    })
    .into()
}

fn document_format(language: &str) -> bool {
    matches!(
        language,
        "docx"
            | "xlsx"
            | "pptx"
            | "markdown"
            | "instruction-markdown"
            | "csv"
            | "tsv"
            | "xml"
            | "html"
            | "svg"
    )
}

fn missing_document(path: &str) -> airk_core::agent_assist::tools::AgentToolErrorCode {
    if Path::new(path)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
    {
        return UnsupportedFormat;
    }
    let registry = airk_ingest::adapters::registry::AdapterRegistry::baseline();
    let policy = airk_ingest::adapters::profile::ExtractionPolicy {
        version: 1,
        rules: Vec::new(),
        detail: None,
        legacy_fallback_detail: None,
        retained_profile: None,
    };
    match policy.select(&registry, path) {
        Ok(selection) if document_format(&selection.profile.language) => NotIndexed,
        Ok(selection) if selection.profile.language != "text" => NotIndexed,
        _ if Path::new(path)
            .extension()
            .is_none_or(|ext| ext.eq_ignore_ascii_case("txt")) =>
        {
            NotIndexed
        }
        _ => UnsupportedFormat,
    }
}

fn document_binding(
    read: &CurrentRead,
    revision: RevisionToken,
    request: &DocumentRequest,
) -> Result<String> {
    let filters = serde_json::to_vec(&(
        &request.path,
        &request.section,
        request.page,
        &request.sheet,
        &request.range,
        &request.phrase,
    ))?;
    Ok(framed_digest(
        b"airk.agent.document.cursor/1",
        &[
            read.scope_bound_cursor_identity(&revision.to_string())
                .as_bytes(),
            &filters,
        ],
    )
    .to_string())
}

#[derive(Clone, Copy, Default)]
struct Position {
    row: usize,
    offset: usize,
}

impl Position {
    fn decode(token: Option<&str>, binding: &str) -> Result<Self> {
        let Some(token) = token else {
            return Ok(Self::default());
        };
        let (identity, rest) = token
            .strip_prefix("airk-doc1:")
            .and_then(|value| value.split_once(':'))
            .ok_or_else(|| document_error(InvalidInput))?;
        let (row, offset) = rest
            .split_once(':')
            .ok_or_else(|| document_error(InvalidInput))?;
        let position = Self {
            row: row.parse().map_err(|_| document_error(InvalidInput))?,
            offset: offset.parse().map_err(|_| document_error(InvalidInput))?,
        };
        if identity != binding {
            return Err(document_error(Stale).into());
        }
        Ok(position)
    }

    fn encode(self, binding: &str) -> String {
        format!("airk-doc1:{binding}:{}:{}", self.row, self.offset)
    }
}

fn heading_path(fact: &Fact) -> &[String] {
    fact.document
        .as_ref()
        .map_or(&[], |doc| doc.heading_path.as_slice())
}

fn headings(artifact: &Artifact) -> Vec<&Fact> {
    let mut headings: Vec<_> = artifact
        .facts
        .iter()
        .filter(|fact| fact.kind == "section" && !heading_path(fact).is_empty())
        .collect();
    headings.sort_by_key(|fact| fact.start_line);
    headings.dedup_by_key(|fact| fact.start_line);
    headings
}

fn section_span(headings: &[&Fact], at: usize) -> (usize, usize) {
    let heading = headings[at];
    let depth = heading_path(heading).len();
    let end = headings[at + 1..]
        .iter()
        .find(|next| heading_path(next).len() <= depth)
        .map_or(usize::MAX, |next| next.start_line - 1);
    (heading.start_line, end)
}

fn section_filter(headings: &[&Fact], section: Option<&str>) -> Result<(usize, usize)> {
    let Some(section) = section else {
        return Ok((1, usize::MAX));
    };
    let mut matches = headings.iter().enumerate().filter(|(_, heading)| {
        if section.contains(" / ") {
            heading_path(heading).join(" / ") == section
        } else {
            heading.name == section
        }
    });
    let Some((at, _)) = matches.next() else {
        return Ok((1, 0));
    };
    if matches.next().is_some() {
        return Err(document_error(InvalidInput).into());
    }
    Ok(section_span(headings, at))
}

fn location_selected(location: &DocumentLocation, request: &DocumentRequest) -> bool {
    if let Some(page) = request.page {
        return matches!(location, DocumentLocation::Page { number } if *number == page);
    }
    if let Some(sheet_name) = &request.sheet {
        return matches!(location, DocumentLocation::WorksheetRow { sheet, .. } if sheet == sheet_name);
    }
    true
}

fn worksheet_excerpts(
    artifact: &Artifact,
    request: &DocumentRequest,
    phrase: Option<&str>,
    deadline: Instant,
    limited: &mut bool,
) -> Option<Vec<DocumentExcerpt>> {
    let range = request.range.as_deref().and_then(CellRange::parse);
    let targets_row = |location: &DocumentLocation| {
        location_selected(location, request)
            && matches!(location, DocumentLocation::WorksheetRow { row, .. }
                if range.is_none_or(|range| range.contains_row(*row)))
    };
    let mut cells = std::collections::BTreeMap::new();
    let mut observed_rows = std::collections::BTreeSet::new();
    for fact in &artifact.facts {
        if Instant::now() >= deadline {
            return None;
        }
        let individual = fact.kind == "table_cell";
        if (!individual && fact.kind != "table_row") || !targets_row(&fact.location) {
            continue;
        }
        let Some(document) = &fact.document else {
            continue;
        };
        let Some(table) = &document.table else {
            continue;
        };
        observed_rows.insert(fact.start_line);
        let may_omit_cells = !individual && document.details_truncated;
        *limited |= may_omit_cells;
        for cell in &table.cells {
            let Some(address) = &cell.address else {
                continue;
            };
            if range.is_some_and(|range| !range.contains(address)) {
                continue;
            }
            let key = (fact.start_line, cell.column);
            let value = (fact, cell, document.details_truncated);
            // Agent Lean retains exact cell addresses inside each table-row fact.
            // Richer profiles also retain individual cells, including later columns.
            if individual {
                cells.insert(key, value);
            } else {
                cells.entry(key).or_insert(value);
            }
        }
    }
    *limited |= artifact
        .chunks
        .iter()
        .any(|chunk| targets_row(&chunk.location) && !observed_rows.contains(&chunk.start_line));
    let mut excerpts = Vec::new();
    for (fact, cell, truncated) in cells.into_values() {
        if Instant::now() >= deadline {
            return None;
        }
        *limited |= truncated;
        if phrase.is_some_and(|phrase| !cell.value.to_lowercase().contains(phrase)) {
            continue;
        }
        excerpts.push(DocumentExcerpt {
            text: cell.value.clone(),
            start_line: fact.start_line,
            end_line: fact.end_line,
            location: fact.location.clone(),
            heading_path: Vec::new(),
            cell: cell.address.clone(),
        });
    }
    Some(excerpts)
}

/// Use the retained native chunk ranges. A range never crosses a native locator.
struct Chunks<'a> {
    source: &'a [Chunk],
    headings: &'a [&'a Fact],
    span: (usize, usize),
}

impl Chunks<'_> {
    fn excerpts(
        &self,
        request: &DocumentRequest,
        deadline: Instant,
    ) -> Option<Vec<DocumentExcerpt>> {
        let mut excerpts: Vec<DocumentExcerpt> = Vec::new();
        for chunk in self.source {
            if Instant::now() >= deadline {
                return None;
            }
            let start = self.span.0.max(chunk.start_line);
            let end = self.span.1.min(chunk.end_line);
            if start > end || !location_selected(&chunk.location, request) {
                continue;
            }
            let heading = self
                .headings
                .partition_point(|fact| fact.start_line <= start);
            let heading_path = heading
                .checked_sub(1)
                .map_or(&[][..], |at| heading_path(self.headings[at]));
            let existing = excerpts.last_mut().filter(|row| {
                row.location == chunk.location
                    && row.end_line + 1 == start
                    && row.heading_path == heading_path
            });
            let lines = chunk
                .text
                .split_inclusive('\n')
                .enumerate()
                .map(|(offset, line)| (chunk.start_line + offset, line));
            let (text, _) = Kernel::indexed_range_text(start, end, lines, chunk.text.len());
            let indexed_location = match &chunk.location {
                DocumentLocation::Lines { .. } => DocumentLocation::Lines { start, end },
                location => location.clone(),
            };
            if let Some(row) = existing {
                row.text.push_str(&text);
                row.end_line = end;
            } else {
                excerpts.push(DocumentExcerpt {
                    text,
                    start_line: start,
                    end_line: end,
                    location: indexed_location,
                    heading_path: heading_path.to_vec(),
                    cell: None,
                });
            }
        }
        Some(excerpts)
    }
}

fn document_page(
    artifact: &Artifact,
    request: &DocumentRequest,
    revision: RevisionToken,
    position: Position,
    binding: &str,
    deadline: Instant,
) -> Result<DocumentReply> {
    let mut reply = DocumentReply {
        schema: DOCUMENT_SCHEMA.into(),
        path: request.path.clone(),
        revision,
        outcome: DocumentOutcome::Incomplete,
        locations: Vec::new(),
        truncated: false,
        limit_reached: None,
        continuation: None,
        indexed_detail_limited: false,
    };
    if request.page.is_some() && artifact.language != "pdf"
        || request.sheet.is_some() && artifact.language != "xlsx"
        || request.section.is_some() && artifact.language == "xlsx"
    {
        return Err(document_error(InvalidInput).into());
    }
    if Instant::now() >= deadline {
        mark_cut(&mut reply, position, binding, LimitReached::Time);
        return Ok(reply);
    }
    let phrase = request.phrase.as_ref().map(|value| value.to_lowercase());
    let mut excerpts: Vec<_> = if artifact.language == "xlsx"
        && (request.range.is_some() || phrase.is_some())
    {
        let Some(excerpts) = worksheet_excerpts(
            artifact,
            request,
            phrase.as_deref(),
            deadline,
            &mut reply.indexed_detail_limited,
        ) else {
            mark_cut(&mut reply, position, binding, LimitReached::Time);
            return Ok(reply);
        };
        excerpts
    } else {
        let headings = headings(artifact);
        let span = section_filter(&headings, request.section.as_deref())?;
        let chunks = Chunks {
            source: &artifact.chunks,
            headings: &headings,
            span,
        };
        let Some(mut excerpts) = chunks.excerpts(request, deadline) else {
            mark_cut(&mut reply, position, binding, LimitReached::Time);
            return Ok(reply);
        };
        if let Some(phrase) = &phrase {
            let mut matched_ranges: Vec<(usize, usize)> = Vec::new();
            for row in &excerpts {
                if Instant::now() >= deadline {
                    mark_cut(&mut reply, position, binding, LimitReached::Time);
                    return Ok(reply);
                }
                if !row.text.to_lowercase().contains(phrase) {
                    continue;
                }
                let heading = headings.partition_point(|fact| fact.start_line <= row.start_line);
                let area = if request.page.is_none()
                    && let Some(at) = heading.checked_sub(1)
                {
                    section_span(&headings, at)
                } else {
                    (row.start_line, row.end_line)
                };
                if let Some(last) = matched_ranges.last_mut().filter(|last| area.0 <= last.1) {
                    last.1 = last.1.max(area.1);
                } else {
                    matched_ranges.push(area);
                }
            }
            excerpts.retain(|row| {
                let index = matched_ranges.partition_point(|(start, _)| *start <= row.start_line);
                index
                    .checked_sub(1)
                    .is_some_and(|index| row.start_line <= matched_ranges[index].1)
            });
        }
        excerpts
    };
    if position.row > excerpts.len() || (position.row == excerpts.len() && position.offset != 0) {
        return Err(document_error(InvalidInput).into());
    }
    let length = excerpts.len();
    mark_cut(
        &mut reply,
        Position {
            row: position.row,
            offset: position.offset,
        },
        binding,
        LimitReached::Time,
    );
    for (row, mut excerpt) in excerpts.drain(position.row..).enumerate() {
        let row = row + position.row;
        let offset = if row == position.row {
            position.offset
        } else {
            0
        };
        if !excerpt.text.is_char_boundary(offset) || (offset != 0 && offset == excerpt.text.len()) {
            return Err(document_error(InvalidInput).into());
        }
        if Instant::now() >= deadline {
            mark_cut(
                &mut reply,
                Position { row, offset },
                binding,
                LimitReached::Time,
            );
            return Ok(reply);
        }
        excerpt.start_line += excerpt.text.as_bytes()[..offset]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count();
        excerpt.text.drain(..offset);
        let text = std::mem::take(&mut excerpt.text);
        reply.outcome = DocumentOutcome::Found;
        reply.locations.push(excerpt);
        mark_cut(
            &mut reply,
            Position {
                row: row + 1,
                offset: 0,
            },
            binding,
            LimitReached::Size,
        );
        if row + 1 == length {
            clear_cut(&mut reply);
        }
        let fitting = fit_text(&mut reply, &text, request.max_bytes())?;
        if fitting < text.len() || serde_json::to_vec(&reply)?.len() > request.max_bytes() {
            mark_cut(
                &mut reply,
                Position {
                    row,
                    offset: offset + fitting,
                },
                binding,
                LimitReached::Size,
            );
            let fitting = fit_text(&mut reply, &text[..fitting], request.max_bytes())?;
            mark_cut(
                &mut reply,
                Position {
                    row,
                    offset: offset + fitting,
                },
                binding,
                LimitReached::Size,
            );
            if fitting == 0 {
                reply.locations.pop();
            }
            if reply.locations.is_empty() {
                reply.outcome = DocumentOutcome::Incomplete;
            }
            return Ok(reply);
        }
    }
    clear_cut(&mut reply);
    Ok(reply)
}

fn mark_cut(reply: &mut DocumentReply, position: Position, binding: &str, limit: LimitReached) {
    reply.truncated = true;
    reply.limit_reached = Some(limit);
    reply.continuation = Some(position.encode(binding));
}

fn clear_cut(reply: &mut DocumentReply) {
    reply.truncated = false;
    reply.limit_reached = None;
    reply.continuation = None;
}

fn fit_text(reply: &mut DocumentReply, text: &str, budget: usize) -> Result<usize> {
    let mut low = 0;
    let mut high = text.len().min(budget);
    while low < high {
        let middle = low + (high - low).div_ceil(2);
        let mut end = middle;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        reply.locations.last_mut().expect("excerpt exists").text = text[..end].into();
        if serde_json::to_vec(&reply)?.len() <= budget {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    while !text.is_char_boundary(low) {
        low -= 1;
    }
    let row = reply.locations.last_mut().expect("excerpt exists");
    row.text = text[..low].into();
    if row.cell.is_none() {
        row.end_line = row.start_line + row.text.split_inclusive('\n').count().saturating_sub(1);
        if matches!(row.location, DocumentLocation::Lines { .. }) {
            row.location = DocumentLocation::Lines {
                start: row.start_line,
                end: row.end_line,
            };
        }
    }
    Ok(low)
}
