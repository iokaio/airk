// SPDX-License-Identifier: Apache-2.0
//! Human-readable views of native saved-work results.

use super::super::{Context, written};
use airk_core::workbench_records::{
    Authority, Disposition, ExcerptState, RecordClass, RecordReference, RetentionMode,
    SourceLocator,
    reads::{
        CitationRelation, ReadRefusal, ReadWorkOutcome, SavedWorkBody, SavedWorkText,
        WorkDisclosureLevel, WorkPage, WorkStatus, WorkTraceStatus, WorkView,
    },
};
use std::{
    borrow::Cow,
    io::{self, Write},
};

pub(super) fn render(cx: &mut Context, outcome: &ReadWorkOutcome) -> u8 {
    let out = &mut cx.io.stdout;
    let result = match outcome {
        ReadWorkOutcome::Page(page) => render_page(out, page),
        ReadWorkOutcome::Refused(ReadRefusal::ByteLimit {
            required_bytes: Some(bytes),
        }) => {
            writeln!(out, "Saved work requires {bytes} bytes to render.")
        }
        ReadWorkOutcome::Refused(ReadRefusal::ByteLimit {
            required_bytes: None,
        }) => {
            writeln!(out, "Saved work exceeds the read byte budget.")
        }
        ReadWorkOutcome::Refused(ReadRefusal::CursorExpired) => {
            writeln!(out, "Saved work continuation has expired.")
        }
    };
    written(cx, result)
}

fn render_page(out: &mut dyn Write, page: &WorkPage) -> io::Result<()> {
    let status = match page.status {
        WorkStatus::Found => "Found",
        WorkStatus::Expired => "Expired",
        WorkStatus::NotFound => "Not found",
    };
    let disclosure = match page.disclosure {
        WorkDisclosureLevel::TitlesOnly => "Titles and metadata",
        WorkDisclosureLevel::FullText => "Full text",
    };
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
    if let Some(cursor) = &page.next_cursor {
        writeln!(out, "Continue with --cursor {}", safe(cursor, false))?;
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
pub(super) fn safe(value: &str, multiline: bool) -> Cow<'_, str> {
    let allowed = |ch: char| !ch.is_control() || (multiline && matches!(ch, '\n' | '\t'));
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
            rendered.extend(ch.escape_debug());
        }
    }
    Cow::Owned(rendered)
}
