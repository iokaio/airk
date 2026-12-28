// SPDX-License-Identifier: Apache-2.0
//! One pinned indexed document, with guarded live verification and bounded delivery.
use crate::{Kernel, current::runtime::revision};
use airk_core::{
    Artifact, Chunk, DocumentLocation, Fact,
    agent_assist::{
        document::{
            CONTINUATION_PREFIX, DOCUMENT_SCHEMA, DocumentExcerpt, DocumentOutcome, DocumentReply,
            DocumentRequest, TIME_LIMIT, UnavailableContent, UnavailableKind, continuation_parts,
            document_error,
        },
        tools::{AgentToolErrorCode::*, LimitReached},
    },
    evidence_report::ContentStaleness,
    identity::{RevisionToken, Sha256Digest, framed_digest},
    scoped_reads::ScopeReadRefused,
    verification::{DEFAULT_BYTES, SourceCheckState},
};
use airk_store::current::CurrentRead;
use anyhow::{Context, Result};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;
mod worksheet;

/// The original deadline of one read. Every loop over the document ticks it once a
/// step, so a test can count the work of a page or end it at any step.
struct Clock<'c> {
    expired: &'c dyn Fn() -> bool,
}

impl Clock<'_> {
    /// `None` when the deadline has passed.
    fn tick(&self) -> Option<()> {
        (!(self.expired)()).then_some(())
    }
}

impl Kernel {
    /// One page of an indexed document in at most `max_bytes` of serialized
    /// reply, which T10's own cap may lower. `bound` ties the excerpt token to
    /// the caller's request and scope (`evidence_read::document_binding`).
    pub fn read_document(
        &self,
        request: &DocumentRequest,
        bound: Sha256Digest,
        max_bytes: usize,
        deadline: Instant,
    ) -> Result<DocumentReply> {
        request.validate()?;
        self.check_document_time(deadline)?;
        let read = self.current_reader().map_err(document_read_error)?;
        self.document_from(&read, request, bound, max_bytes, deadline, &|stop| {
            Instant::now() >= stop
        })
    }

    /// The same page from the publication that the caller already reads. The
    /// reply names that publication, and a later one does not end the read.
    /// `past` says whether the time for looking through the document is over.
    pub(super) fn document_from(
        &self,
        read: &CurrentRead,
        request: &DocumentRequest,
        bound: Sha256Digest,
        max_bytes: usize,
        deadline: Instant,
        past: &dyn Fn(Instant) -> bool,
    ) -> Result<DocumentReply> {
        let started = Instant::now();
        let deadline = deadline.min(started + TIME_LIMIT);
        request.validate()?;
        self.check_document_time(deadline)?;
        read.require_path(&request.path)
            .map_err(document_read_error)?;
        let current = revision(read.token().map_err(document_read_error)?);
        let compact = read
            .artifact(&request.path)
            .map_err(document_read_error)?
            .ok_or_else(|| document_error(missing_document(&request.path)))?;
        let source = self
            .document_source(read, &request.path)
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
        let opening_staleness = self.verify_document(&compact, &source, deadline)?;
        let binding = document_binding(&bound, current, request)?;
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
        let max_bytes = max_bytes.min(request.max_bytes());
        let mut reply = document_page(
            &artifact,
            request,
            current,
            position,
            &binding,
            max_bytes,
            opening_staleness,
            &Clock {
                expired: &|| past(scan_deadline),
            },
        )?;
        // A page that ends for size where it began would never end.
        if matches!(reply.limit_reached, Some(LimitReached::Size))
            && reply.continuation == Some(position.encode(&binding))
        {
            return Err(document_error(InvalidInput).into());
        }
        // Whatever form the page took, it is not longer than was asked for.
        if serde_json::to_vec(&reply)?.len() > max_bytes {
            return Err(document_error(InvalidInput).into());
        }
        let closing_staleness = self.verify_document(&compact, &source, deadline)?;
        if let Some(staleness) = closing_staleness
            && reply.staleness.is_none()
        {
            reply.staleness = Some(staleness);
            if serde_json::to_vec(&reply)?.len() > max_bytes {
                reply = document_page(
                    &artifact,
                    request,
                    current,
                    position,
                    &binding,
                    max_bytes,
                    Some(staleness),
                    &Clock {
                        expired: &|| past(scan_deadline),
                    },
                )?;
                if matches!(reply.limit_reached, Some(LimitReached::Size))
                    && reply.continuation == Some(position.encode(&binding))
                {
                    return Err(document_error(InvalidInput).into());
                }
                if serde_json::to_vec(&reply)?.len() > max_bytes {
                    return Err(document_error(InvalidInput).into());
                }
            }
        }
        // A permission that was withdrawn during the read still refuses it.
        read.token().map_err(document_read_error)?;
        self.check_document_time(deadline)?;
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
    ) -> Result<Option<ContentStaleness>> {
        self.check_document_time(deadline)?;
        let expected = artifact
            .content_hash
            .parse()
            .map_err(|_| document_error(IndexUnavailable))?;
        let result = airk_ingest::verify_saved_source(
            Path::new(&source.root),
            Path::new(&source.relative_path),
            &self.remembered_folders(),
            expected,
            DEFAULT_BYTES,
            deadline,
            &|| self.document_canceled(),
        );
        match result.state {
            SourceCheckState::Matched => Ok(None),
            SourceCheckState::FileInUse => Ok(Some(ContentStaleness::FileInUse)),
            // The caller's scope admitted this path before the check began.
            SourceCheckState::Missing => Err(document_error(SourceMissing).into()),
            SourceCheckState::Mismatch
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

/// Which reads one indexed language accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReadForm {
    /// Lines only.
    Code,
    /// A document that is stored and cited by lines: a page of it, or the lines
    /// that are asked for.
    TextDocument,
    /// A document whose places are blocks, sheets or slides and never lines.
    PackagedDocument,
}

pub(super) fn read_form(language: &str) -> ReadForm {
    match language {
        "markdown" | "instruction-markdown" | "csv" | "tsv" | "xml" | "html" | "svg" => {
            ReadForm::TextDocument
        }
        "docx" | "xlsx" | "pptx" => ReadForm::PackagedDocument,
        _ => ReadForm::Code,
    }
}

fn document_format(language: &str) -> bool {
    read_form(language) != ReadForm::Code
}

/// The error for a file that the index does not hold: a format it cannot read,
/// or simply not indexed.
pub(super) fn absent(path: &str) -> anyhow::Error {
    document_error(missing_document(path)).into()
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

/// The caller's binding, the publication and the document's own selectors. It
/// names no grant, so an unchanged request continues after a reconnect.
fn document_binding(
    bound: &Sha256Digest,
    revision: RevisionToken,
    request: &DocumentRequest,
) -> Result<String> {
    let filters = serde_json::to_vec(&(
        (&request.path, &request.index),
        &request.section,
        (request.slide, request.block, request.table, request.row),
        &request.sheet,
        &request.range,
        &request.header,
        &request.phrase,
    ))?;
    Ok(framed_digest(
        b"airk.agent.document.cursor/2",
        &[bound.as_bytes(), revision.to_string().as_bytes(), &filters],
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
        let (identity, row, offset) =
            continuation_parts(token).ok_or_else(|| document_error(InvalidInput))?;
        if identity != binding {
            return Err(document_error(Stale).into());
        }
        Ok(Self { row, offset })
    }

    fn encode(self, binding: &str) -> String {
        format!(
            "{CONTINUATION_PREFIX}{binding}:{}:{}",
            self.row, self.offset
        )
    }
}

fn heading_path(fact: &Fact) -> &[String] {
    fact.document
        .as_ref()
        .map_or(&[], |doc| doc.heading_path.as_slice())
}

/// Indexed headings in document order, with the line where each slide ends.
struct Headings<'a> {
    facts: Vec<&'a Fact>,
    slides: BTreeMap<usize, usize>,
}

impl<'a> Headings<'a> {
    fn new(artifact: &'a Artifact) -> Self {
        let mut facts: Vec<_> = artifact
            .facts
            .iter()
            .filter(|fact| fact.kind == "section" && !heading_path(fact).is_empty())
            .collect();
        facts.sort_by_key(|fact| fact.start_line);
        facts.dedup_by_key(|fact| fact.start_line);
        let slides = artifact
            .chunks
            .iter()
            .filter_map(|chunk| match chunk.location {
                DocumentLocation::Slide { number } => Some((number, chunk.end_line)),
                _ => None,
            })
            .collect();
        Self { facts, slides }
    }

    /// The heading that governs `line`. A slide title governs its own slide only.
    fn governing(&self, line: usize, location: &DocumentLocation) -> Option<usize> {
        let at = self
            .facts
            .partition_point(|fact| fact.start_line <= line)
            .checked_sub(1)?;
        (!matches!(location, DocumentLocation::Slide { .. })
            || self.facts[at].location == *location)
            .then_some(at)
    }

    fn span(&self, at: usize) -> (usize, usize) {
        let heading = self.facts[at];
        let depth = heading_path(heading).len();
        let mut end = self.facts[at + 1..]
            .iter()
            .find(|next| heading_path(next).len() <= depth)
            .map_or(usize::MAX, |next| next.start_line - 1);
        if let DocumentLocation::Slide { number } = &heading.location {
            end = end.min(self.slides.get(number).copied().unwrap_or(end));
        }
        (heading.start_line, end)
    }

    fn section(&self, section: Option<&str>) -> Result<(usize, usize)> {
        let Some(section) = section else {
            return Ok((1, usize::MAX));
        };
        let mut matches = self.facts.iter().enumerate().filter(|(_, heading)| {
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
        Ok(self.span(at))
    }
}

fn location_selected(location: &DocumentLocation, request: &DocumentRequest) -> bool {
    let row_selected = |row: &usize| request.row.is_none_or(|wanted| wanted == *row);
    if let Some(slide) = request.slide {
        return matches!(location, DocumentLocation::Slide { number } if *number == slide);
    }
    if let Some(block) = request.block {
        return matches!(location, DocumentLocation::Block { number } if *number == block);
    }
    if let Some(wanted) = request.table {
        return matches!(location, DocumentLocation::TableRow { table, row }
            if *table == wanted && row_selected(row));
    }
    if let Some(wanted) = &request.sheet {
        return matches!(location, DocumentLocation::WorksheetRow { sheet, row }
            if sheet == wanted && row_selected(row));
    }
    true
}

/// An excerpt and the line that places it under a heading. Word table rows follow
/// every paragraph in the index, so a row takes the place of its last paragraph.
struct Placed {
    anchor: usize,
    excerpt: DocumentExcerpt,
    /// The index cannot tell whether the workbook hides a cell of this row.
    visibility_unknown: bool,
}

/// Use the retained native chunk ranges. A range never crosses a native locator.
struct Chunks<'a> {
    artifact: &'a Artifact,
    headings: &'a Headings<'a>,
    span: (usize, usize),
}

impl Chunks<'_> {
    fn excerpts(&self, request: &DocumentRequest, clock: &Clock) -> Option<Vec<Placed>> {
        let mut paragraphs = BTreeMap::new();
        for chunk in &self.artifact.chunks {
            if let DocumentLocation::Block { number } = chunk.location {
                paragraphs.insert(number, chunk.start_line);
            }
        }
        let row_blocks: BTreeMap<usize, [usize; 2]> = self
            .artifact
            .facts
            .iter()
            .filter(|fact| fact.kind == "table_row")
            .filter_map(|fact| {
                let blocks = fact.document.as_ref()?.table.as_ref()?.blocks?;
                Some((fact.start_line, blocks))
            })
            .collect();
        let visibility = worksheet::hidden_lines(self.artifact, request.sheet.as_deref(), clock)?;
        let mut source: Vec<(usize, &Chunk)> = self
            .artifact
            .chunks
            .iter()
            .map(|chunk| {
                let anchor = row_blocks
                    .get(&chunk.start_line)
                    .and_then(|[_, last]| paragraphs.range(..=last).next_back())
                    .map_or(chunk.start_line, |(_, line)| *line);
                (anchor, chunk)
            })
            .collect();
        source.sort_by_key(|(anchor, chunk)| (*anchor, chunk.start_line));
        let mut excerpts: Vec<Placed> = Vec::new();
        for (anchor, chunk) in source {
            clock.tick()?;
            let moved = anchor != chunk.start_line;
            let (start, end) = if moved {
                (chunk.start_line, chunk.end_line)
            } else {
                (
                    self.span.0.max(chunk.start_line),
                    self.span.1.min(chunk.end_line),
                )
            };
            if start > end
                || (moved && !(self.span.0..=self.span.1).contains(&anchor))
                || !location_selected(&chunk.location, request)
                // The placeholder line of a slide that holds no text.
                || (matches!(chunk.location, DocumentLocation::Slide { .. })
                    && chunk.text.trim().is_empty())
            {
                continue;
            }
            let anchor = if moved { anchor } else { start };
            let heading_path = self
                .headings
                .governing(anchor, &chunk.location)
                .map_or(&[][..], |at| heading_path(self.headings.facts[at]));
            let existing = excerpts.last_mut().filter(|placed| {
                let row = &placed.excerpt;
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
            let hidden = visibility.known.contains(&chunk.start_line);
            let unknown = visibility.unknown.contains(&chunk.start_line);
            if let Some(placed) = existing {
                placed.excerpt.text.push_str(&text);
                placed.excerpt.end_line = end;
                placed.excerpt.hidden |= hidden;
                placed.visibility_unknown |= unknown;
            } else {
                excerpts.push(Placed {
                    anchor,
                    visibility_unknown: unknown,
                    excerpt: DocumentExcerpt {
                        text,
                        start_line: start,
                        end_line: end,
                        location: indexed_location,
                        heading_path: heading_path.to_vec(),
                        cell: None,
                        header: None,
                        formula: None,
                        blocks: row_blocks.get(&chunk.start_line).copied(),
                        hidden,
                    },
                });
            }
        }
        Some(excerpts)
    }
}

/// Keep each matching row. Without a native row, slide or paragraph selector, a
/// match under a heading keeps its whole section.
fn keep_matches(
    excerpts: &mut Vec<Placed>,
    headings: &Headings,
    request: &DocumentRequest,
    phrase: &str,
    clock: &Clock,
) -> Option<()> {
    let exact = request.slide.is_some() || request.block.is_some() || request.table.is_some();
    let mut sections: Vec<(usize, usize)> = Vec::new();
    let mut rows = BTreeSet::new();
    for (index, row) in excerpts.iter().enumerate() {
        clock.tick()?;
        if !row.excerpt.text.to_lowercase().contains(phrase) {
            continue;
        }
        let heading = headings.governing(row.anchor, &row.excerpt.location);
        let Some(at) = heading.filter(|_| !exact) else {
            rows.insert(index);
            continue;
        };
        let area = headings.span(at);
        if let Some(last) = sections.last_mut().filter(|last| area.0 <= last.1) {
            last.1 = last.1.max(area.1);
        } else {
            sections.push(area);
        }
    }
    let mut index = 0;
    excerpts.retain(|row| {
        let at = sections.partition_point(|(start, _)| *start <= row.anchor);
        let in_section = at
            .checked_sub(1)
            .is_some_and(|at| row.anchor <= sections[at].1);
        index += 1;
        in_section || rows.contains(&(index - 1))
    });
    Some(())
}

/// Content the deck links to but the index does not hold, within the selection.
/// After a phrase selection only the slides it kept count. At most a quarter of the
/// reply lists the content. A cut list is reported as limited.
fn unavailable_content(
    artifact: &Artifact,
    request: &DocumentRequest,
    headings: &Headings,
    span: (usize, usize),
    kept: Option<&[Placed]>,
    max_bytes: usize,
) -> Result<(Vec<UnavailableContent>, bool)> {
    if artifact.language != "pptx" {
        return Ok((Vec::new(), false));
    }
    let kept: Option<BTreeSet<usize>> = kept.map(|excerpts| {
        excerpts
            .iter()
            .filter_map(|placed| match placed.excerpt.location {
                DocumentLocation::Slide { number } => Some(number),
                _ => None,
            })
            .collect()
    });
    let mut limited = false;
    let mut slides: BTreeMap<usize, BTreeSet<UnavailableKind>> = BTreeMap::new();
    for fact in &artifact.facts {
        let DocumentLocation::Slide { number } = fact.location else {
            continue;
        };
        if fact.kind != UnavailableKind::FACT
            || !location_selected(&fact.location, request)
            || kept.as_ref().is_some_and(|kept| !kept.contains(&number))
            || (request.section.is_some()
                && !headings
                    .slides
                    .get(&number)
                    .is_some_and(|line| (span.0..=span.1).contains(line)))
        {
            continue;
        }
        match UnavailableKind::parse(&fact.name) {
            Some(kind) => {
                slides.entry(number).or_default().insert(kind);
            }
            None => limited = true,
        }
    }
    let mut listed = Vec::new();
    let mut bytes = 0;
    for (number, content) in slides {
        let row = UnavailableContent {
            location: DocumentLocation::Slide { number },
            cell: None,
            content: content.into_iter().collect(),
        };
        bytes += serde_json::to_vec(&row)?.len() + 1;
        if bytes > max_bytes / 4 {
            limited = true;
            break;
        }
        listed.push(row);
    }
    Ok((listed, limited))
}

/// Build candidate ranges and evidence gaps straight into the reply until it is full.
/// The continuation names the next one by its indexed line and ordinal.
fn choice_page(
    reply: &mut DocumentReply,
    choices: &worksheet::Choices,
    position: Position,
    binding: &str,
    budget: usize,
    clock: &Clock,
) -> Result<()> {
    let start = (position.row, position.offset);
    if start != (0, 0) && !choices.holds(position.row, position.offset) {
        return Err(document_error(InvalidInput).into());
    }
    // Gaps alone name no range, so such a reply stays incomplete.
    let outcome = if choices.any_candidate() {
        DocumentOutcome::Ambiguous
    } else {
        DocumentOutcome::Incomplete
    };
    let place = |(row, offset)| Position { row, offset };
    let mut rest = choices.from(position.row, position.offset).peekable();
    while let Some((at, choice)) = rest.next() {
        if clock.tick().is_none() {
            mark_cut(reply, place(at), binding, LimitReached::Time);
            return Ok(());
        }
        let candidate = matches!(choice, worksheet::Choice::Candidate(_));
        match choice {
            worksheet::Choice::Candidate(range) => reply.candidates.push(range),
            worksheet::Choice::Gap(gap) => reply.unavailable.push(gap),
        }
        reply.outcome = outcome;
        match rest.peek() {
            Some((next, _)) => mark_cut(reply, place(*next), binding, LimitReached::Size),
            None => clear_cut(reply),
        }
        if serde_json::to_vec(&reply)?.len() > budget {
            if candidate {
                reply.candidates.pop();
            } else {
                reply.unavailable.pop();
            }
            mark_cut(reply, place(at), binding, LimitReached::Size);
            return Ok(());
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn document_page(
    artifact: &Artifact,
    request: &DocumentRequest,
    revision: RevisionToken,
    position: Position,
    binding: &str,
    max_bytes: usize,
    staleness: Option<ContentStaleness>,
    clock: &Clock,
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
        candidates: Vec::new(),
        hidden_cells_omitted: false,
        unavailable: Vec::new(),
        staleness,
    };
    if request.slide.is_some() && artifact.language != "pptx"
        || (request.block.is_some() || request.table.is_some()) && artifact.language != "docx"
        || request.sheet.is_some() && artifact.language != "xlsx"
        || request.section.is_some() && artifact.language == "xlsx"
    {
        return Err(document_error(InvalidInput).into());
    }
    if clock.tick().is_none() {
        mark_cut(&mut reply, position, binding, LimitReached::Time);
        return Ok(reply);
    }
    let phrase = request.phrase.as_ref().map(|value| value.to_lowercase());
    let mut excerpts: Vec<worksheet::CellExcerpt> = if artifact.language == "xlsx"
        && (request.range.is_some() || request.header.is_some() || phrase.is_some())
    {
        let Some(selection) = worksheet::select(artifact, request, phrase.as_deref(), clock) else {
            mark_cut(&mut reply, position, binding, LimitReached::Time);
            return Ok(reply);
        };
        reply.indexed_detail_limited = selection.detail_limited;
        reply.hidden_cells_omitted = selection.hidden_cells_omitted;
        if let Some(choices) = &selection.choices {
            choice_page(&mut reply, choices, position, binding, max_bytes, clock)?;
            return Ok(reply);
        }
        selection.excerpts
    } else {
        let headings = Headings::new(artifact);
        let span = headings.section(request.section.as_deref())?;
        let chunks = Chunks {
            artifact,
            headings: &headings,
            span,
        };
        let Some(mut excerpts) = chunks.excerpts(request, clock) else {
            mark_cut(&mut reply, position, binding, LimitReached::Time);
            return Ok(reply);
        };
        if let Some(phrase) = &phrase
            && keep_matches(&mut excerpts, &headings, request, phrase, clock).is_none()
        {
            mark_cut(&mut reply, position, binding, LimitReached::Time);
            return Ok(reply);
        }
        let kept = phrase.is_some().then_some(excerpts.as_slice());
        (reply.unavailable, reply.indexed_detail_limited) =
            unavailable_content(artifact, request, &headings, span, kept, max_bytes)?;
        reply.indexed_detail_limited |= excerpts.iter().any(|placed| placed.visibility_unknown);
        excerpts
            .into_iter()
            .map(|placed| worksheet::CellExcerpt {
                excerpt: placed.excerpt,
                formula_withheld: false,
            })
            .collect()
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
    for (row, cell) in excerpts.drain(position.row..).enumerate() {
        let mut excerpt = cell.excerpt;
        let row = row + position.row;
        let offset = if row == position.row {
            position.offset
        } else {
            0
        };
        if !excerpt.text.is_char_boundary(offset) || (offset != 0 && offset == excerpt.text.len()) {
            return Err(document_error(InvalidInput).into());
        }
        if clock.tick().is_none() {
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
        if cell.formula_withheld {
            reply.unavailable.push(UnavailableContent {
                location: excerpt.location.clone(),
                cell: excerpt.cell.clone(),
                content: vec![UnavailableKind::Formula],
            });
        }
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
        let fitting = fit_text(&mut reply, &text, max_bytes)?;
        if fitting < text.len() || serde_json::to_vec(&reply)?.len() > max_bytes {
            mark_cut(
                &mut reply,
                Position {
                    row,
                    offset: offset + fitting,
                },
                binding,
                LimitReached::Size,
            );
            let fitting = fit_text(&mut reply, &text[..fitting], max_bytes)?;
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
                if cell.formula_withheld {
                    reply.unavailable.pop();
                }
            }
            if reply.locations.is_empty() {
                reply.outcome = DocumentOutcome::Incomplete;
            }
            return Ok(reply);
        }
    }
    clear_cut(&mut reply);
    if reply.locations.is_empty() {
        reply.outcome = DocumentOutcome::NothingFound;
    }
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
