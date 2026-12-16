// SPDX-License-Identifier: Apache-2.0
//! Human-readable views of native saved-work results.

use super::super::{Context, written};
use airk_core::workbench_records::{
    ActivityState, Authority, Disposition, ExcerptState, RecordClass, RecordReference,
    ReportStatement, RetentionMode, SourceLocator, StatementBasis,
    reads::{
        CitationRelation, ProjectWorkListItem, ProjectWorkListOutcome, ProjectWorkListPage,
        ProjectWorkListResult, ProjectWorkOmission, ReadRefusal, ReadWorkOutcome, ReadWorkResponse,
        SavedWorkBody, SavedWorkRecord, SavedWorkText, WorkDisclosureLevel, WorkListOutcome,
        WorkListPage, WorkPage, WorkReadRef, WorkStatus, WorkTraceStatus, WorkView,
    },
};
use std::{
    borrow::Cow,
    io::{self, Write},
};

pub(super) fn render(cx: &mut Context, result: &ReadWorkResponse) -> u8 {
    let out = &mut cx.io.stdout;
    let result = match result {
        ReadWorkResponse::Record(result) => match &result.result {
            ReadWorkOutcome::Page(page) => render_page(out, page),
            ReadWorkOutcome::Refused(refusal) => render_refusal(out, refusal),
        },
        ReadWorkResponse::List(result) => match &result.result {
            WorkListOutcome::Page(page) => render_list(out, page),
            WorkListOutcome::Refused(refusal) => render_refusal(out, refusal),
        },
    };
    written(cx, result)
}

pub(super) fn render_project(cx: &mut Context, result: &ProjectWorkListResult) -> u8 {
    let out = &mut cx.io.stdout;
    let printed = match &result.result {
        ProjectWorkListOutcome::Page(page) => render_project_list(out, page),
        ProjectWorkListOutcome::Refused(refusal) => render_refusal(out, refusal),
    };
    written(cx, printed)
}

fn render_refusal(out: &mut dyn Write, refusal: &ReadRefusal) -> io::Result<()> {
    match refusal {
        ReadRefusal::ByteLimit {
            required_bytes: Some(bytes),
        } => writeln!(out, "Saved work requires {bytes} bytes to render."),
        ReadRefusal::ByteLimit {
            required_bytes: None,
        } => writeln!(out, "Saved work exceeds the read byte budget."),
        ReadRefusal::CursorExpired => writeln!(out, "Saved work continuation has expired."),
    }
}

fn disclosure_label(disclosure: WorkDisclosureLevel) -> &'static str {
    match disclosure {
        WorkDisclosureLevel::TitlesOnly => "Titles and metadata",
        WorkDisclosureLevel::FullText => "Full text",
    }
}

fn render_list(out: &mut dyn Write, page: &WorkListPage) -> io::Result<()> {
    writeln!(out, "Saved records for Project {}", page.project_id)?;
    writeln!(out, "Index: {}", page.index_id)?;
    writeln!(out, "Disclosure: {}", disclosure_label(page.disclosure))?;
    if page.records.is_empty() {
        writeln!(out, "No saved records on this page.")?;
    }
    for item in &page.records {
        render_list_record(out, item.reference, item.owner.as_deref(), &item.record)?;
    }
    render_continuation(out, page.next_cursor.as_deref())
}

fn render_project_list(out: &mut dyn Write, page: &ProjectWorkListPage) -> io::Result<()> {
    writeln!(out, "Saved records for Project {}", page.project_id)?;
    writeln!(out, "Disclosure: {}", disclosure_label(page.disclosure))?;
    if page.records.is_empty() {
        writeln!(out, "No saved records on this page.")?;
    }
    for item in &page.records {
        match item {
            ProjectWorkListItem::Found {
                index_id,
                reference,
                owner,
                record,
                // The full text, which an owner list always has, prints it.
                saved_at_ms: _,
            } => {
                render_list_record(out, *reference, owner.as_deref(), record)?;
                writeln!(out, "Index: {index_id}")?;
            }
            ProjectWorkListItem::Omitted { reason } => {
                let message = match reason {
                    ProjectWorkOmission::OutsideScope => {
                        "A record is outside the current scope (outside_scope)."
                    }
                    ProjectWorkOmission::ScopeUnverifiable => {
                        "A record has no location that verifies its scope (scope_unverifiable)."
                    }
                };
                writeln!(out, "\n{message}")?;
            }
        }
    }
    render_continuation(out, page.next_cursor.as_deref())
}

fn render_list_record(
    out: &mut dyn Write,
    reference: WorkReadRef,
    owner: Option<&str>,
    record: &SavedWorkRecord,
) -> io::Result<()> {
    let class = RecordClass::from(reference.class);
    writeln!(out, "\n{}", safe(&record.title, false))?;
    writeln!(out, "Record: {} {}", class.code(), reference.id)?;
    writeln!(out, "Status: Found")?;
    if let Some(owner) = owner {
        writeln!(out, "Owner: {}", safe(owner, false))?;
    }
    render_saved_record(out, record)
}

fn render_page(out: &mut dyn Write, page: &WorkPage) -> io::Result<()> {
    let status = match page.status {
        WorkStatus::Found => "Found",
        WorkStatus::Expired => "Expired",
        WorkStatus::NotFound => "Not found",
    };
    let disclosure = disclosure_label(page.disclosure);
    let class = RecordClass::from(page.reference.class);
    let title = page
        .record
        .as_ref()
        .map_or(class.code(), |record| record.title.as_str());
    writeln!(out, "{}", safe(title, false))?;
    writeln!(out, "Record: {} {}", class.code(), page.reference.id)?;
    writeln!(out, "Status: {status}")?;
    writeln!(out, "Disclosure: {disclosure}")?;
    let view = match page.view {
        WorkView::Detail => "Record detail",
        WorkView::Trace => "Direct reference trace",
    };
    writeln!(out, "View: {view}")?;
    if let Some(record) = &page.record {
        if let Some(owner) = &record.decision_owner {
            writeln!(out, "Decision owner: {}", safe(owner, false))?;
        }
        render_saved_record(out, record)?;
    }
    for item in &page.references {
        let label = match item.status {
            WorkTraceStatus::Resolved => "Reference (resolved)",
            WorkTraceStatus::Expired => "Reference (expired)",
            WorkTraceStatus::Missing => "Reference (missing)",
            WorkTraceStatus::Unresolved => "Reference (unresolved)",
        };
        render_reference(out, label, &item.reference)?;
        if let Some(locator) = &item.retained_locator
            && item.reference.locator.as_ref() != Some(locator)
        {
            render_locator(out, locator)?;
        }
    }
    render_continuation(out, page.next_cursor.as_deref())
}

fn render_continuation(out: &mut dyn Write, cursor: Option<&str>) -> io::Result<()> {
    if let Some(cursor) = cursor {
        writeln!(out, "Continue with --cursor {}", safe(cursor, false))?;
    }
    Ok(())
}

fn render_saved_record(out: &mut dyn Write, record: &SavedWorkRecord) -> io::Result<()> {
    if let Some(locator) = &record.locator {
        render_locator(out, locator)?;
    }
    if let Some(text) = &record.full_text {
        render_saved_text(out, text)?;
    }
    for citation in &record.citations {
        let label = match citation.relation {
            CitationRelation::Reference => "Citation",
            CitationRelation::Correction => "Corrects",
        };
        render_reference(out, label, &citation.reference)?;
    }
    Ok(())
}

fn render_saved_text(out: &mut dyn Write, text: &SavedWorkText) -> io::Result<()> {
    writeln!(out, "Saved at (Unix ms): {}", text.saved_at_ms)?;
    let retention = match text.retention.mode {
        RetentionMode::Days90 => "90 days",
        RetentionMode::UntilRemoved => "Keep until I remove it",
    };
    writeln!(out, "Retention: {retention}")?;
    if let Some(expires) = text.retention.expires_at_ms {
        writeln!(out, "Expires at (Unix ms): {expires}")?;
    }
    match &text.body {
        SavedWorkBody::Decision {
            text,
            authority,
            scope,
        } => {
            let authority = match authority {
                Authority::Unverified => "Unverified",
            };
            writeln!(out, "Authority: {authority}")?;
            writeln!(out, "Scope: {}", safe(scope, false))?;
            writeln!(out, "\n{}\n", safe(text, true))?;
        }
        SavedWorkBody::Brief {
            version,
            purpose,
            recipient,
            text,
        } => {
            writeln!(out, "Version: {version}")?;
            writeln!(out, "Purpose: {}", safe(purpose, false))?;
            writeln!(out, "Recipient: {}", safe(recipient, false))?;
            writeln!(out, "\n{}\n", safe(text, true))?;
        }
        SavedWorkBody::ReviewNote {
            text,
            author,
            disposition,
        } => {
            writeln!(out, "Author: {}", safe(author, false))?;
            if let Some(disposition) = disposition {
                let disposition = match disposition {
                    Disposition::RequestOwnerApproval => "Request owner approval",
                    Disposition::OfferPatch => "Offer patch",
                    Disposition::HoldSignOff => "Hold sign-off",
                    Disposition::AcceptWording => "Accept wording",
                };
                writeln!(out, "Disposition: {disposition}")?;
            }
            writeln!(out, "\n{}\n", safe(text, true))?;
        }
        SavedWorkBody::SelectedEvidence {
            excerpt,
            excerpt_state,
            witnesses,
        } => {
            let state = match excerpt_state {
                ExcerptState::LocationOnly => "Location only",
                ExcerptState::SourceExcerpt => "Source excerpt",
                ExcerptState::EditedExcerpt => "Edited excerpt",
            };
            writeln!(out, "Excerpt state: {state}")?;
            if let Some(excerpt) = excerpt {
                writeln!(out, "\n{}\n", safe(excerpt, true))?;
            }
            for witness in witnesses {
                writeln!(out, "Witness event: {}", witness.event_id)?;
            }
        }
        SavedWorkBody::ChangeReport {
            requested,
            decided_by,
            rationale,
            changes,
            evidence,
            remaining,
        } => {
            for (question, statements) in [
                ("What was requested?", requested),
                ("Who decided?", decided_by),
                ("Why this approach?", rationale),
                ("What was done?", changes),
                ("What does the evidence establish?", evidence),
                ("What remains?", remaining),
            ] {
                render_report_section(out, question, statements)?;
            }
        }
        SavedWorkBody::SavedQuery { recipe } => render_recipe_input(out, recipe.inputs.as_ref())?,
        SavedWorkBody::ReusableReadPlan { recipe } => {
            render_recipe_input(out, recipe.inputs.as_ref())?
        }
        SavedWorkBody::Activity {
            session_id,
            through_sequence,
            state,
            witnesses,
        } => {
            let state = match state {
                ActivityState::Reviewed => "Reviewed",
                ActivityState::Reverted => "Reverted",
                ActivityState::Observed => "Observed",
                ActivityState::Passed => "Passed",
                ActivityState::Unknown => "Unknown",
            };
            writeln!(out, "Activity state: {state}")?;
            writeln!(out, "Session: {session_id}")?;
            writeln!(out, "Through sequence: {through_sequence}")?;
            for witness in witnesses {
                writeln!(out, "Witness event: {}", witness.event_id)?;
            }
        }
    }
    Ok(())
}

fn render_recipe_input(
    out: &mut dyn Write,
    inputs: Option<&impl serde::Serialize>,
) -> io::Result<()> {
    if let Some(inputs) = inputs {
        serde_json::to_writer_pretty(&mut *out, inputs)?;
        writeln!(out)
    } else {
        writeln!(out, "This record was saved with outline capture.")
    }
}

fn render_report_section(
    out: &mut dyn Write,
    question: &str,
    statements: &[ReportStatement],
) -> io::Result<()> {
    writeln!(out, "\n{question}")?;
    if statements.is_empty() {
        writeln!(out, "No saved answer.")?;
    }
    for statement in statements {
        let basis = match statement.basis {
            StatementBasis::ObservedResult => "Observed result",
            StatementBasis::StatedRationale => "Stated rationale",
            StatementBasis::InferredRisk => "Inferred risk",
            StatementBasis::OpenQuestion => "Open question",
        };
        writeln!(out, "{basis}: {}", safe(&statement.text, true))?;
        for reference in &statement.references {
            render_reference(out, "Record link", reference)?;
        }
    }
    Ok(())
}

fn render_reference(
    out: &mut dyn Write,
    label: &str,
    reference: &RecordReference,
) -> io::Result<()> {
    writeln!(out, "{label}: {} {}", reference.class.code(), reference.id)?;
    if let Some(locator) = &reference.locator {
        render_locator(out, locator)?;
    }
    Ok(())
}

fn render_locator(out: &mut dyn Write, locator: &SourceLocator) -> io::Result<()> {
    write!(
        out,
        "  Source: {}",
        safe(&locator.source_relative_path, false)
    )?;
    if let Some(lines) = &locator.lines {
        write!(out, " (lines {}–{})", lines.first, lines.last)?;
    }
    writeln!(out)?;
    writeln!(out, "  Index: {}", locator.index_id)?;
    writeln!(out, "  Root: {}", locator.source_root_id)?;
    writeln!(out, "  Publication: {}", locator.publication)?;
    if let Some(hash) = &locator.content_sha256 {
        writeln!(out, "  Content SHA-256: {hash}")?;
    }
    Ok(())
}

// Prose keeps its visual lines. Escaping other control characters keeps record
// text and metadata from acting as terminal commands.
pub(in crate::cli) fn safe(value: &str, multiline: bool) -> Cow<'_, str> {
    let bidi = |ch: char| matches!(ch, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{206f}');
    let allowed =
        |ch: char| (!ch.is_control() && !bidi(ch)) || (multiline && matches!(ch, '\n' | '\t'));
    if value.chars().all(allowed) {
        return Cow::Borrowed(value);
    }
    let value = if multiline {
        Cow::Owned(value.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(value)
    };
    let mut rendered = String::new();
    for ch in value.chars() {
        if allowed(ch) {
            rendered.push(ch);
        } else {
            if bidi(ch) {
                rendered.extend(ch.escape_unicode());
            } else {
                rendered.extend(ch.escape_debug());
            }
        }
    }
    Cow::Owned(rendered)
}
