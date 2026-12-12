// SPDX-License-Identifier: Apache-2.0
//! Bearing A32. Cite Rust declaration facts from a checked source read and
//! stable release tags using the A22 single-path Git reader.

mod schema;
#[cfg(test)]
mod tests;

use super::{
    Context, HookReason, HookReply, Wording, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits},
    generated,
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
    revision_history,
};
use airk_core::{
    agent_assist::{
        hook::Observation,
        session::{TaskKind, TaskPayload},
    },
    identity::framed_digest,
};
use revision_history::{DeclarationIntroduction, DeclarationRead, DeclarationRevision};
use std::path::Path;
use tokio::time::Instant;

const SOURCE_BYTES: u64 = 192 * 1024;
const READ_LIMITS: ReadLimits = ReadLimits {
    files: 1,
    file_bytes: SOURCE_BYTES,
    total_bytes: SOURCE_BYTES,
};
const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: 256 * 1024,
    bytes: 10 * SOURCE_BYTES as usize,
};

fn source_path(path: &str) -> bool {
    path.ends_with(".rs") && render_token(TokenKind::Path, path).is_some()
}

fn cite(text: &mut FactText, path: &str, line: Option<u32>, style: CitationStyle) -> Option<()> {
    let anchor = line.map(|line| LineAnchor {
        first: u64::from(line),
        through: None,
        outside: false,
    });
    text.push(&render_citation(path, anchor, style)?)
}

fn render(
    text: &mut FactText,
    path: &str,
    declaration: &schema::Declaration,
    revision: DeclarationRevision,
    style: CitationStyle,
    scan: &ScanBudget<'_>,
) -> Option<()> {
    cite(text, path, Some(declaration.line), style)?;
    text.literal(" — Rust declaration ")?;
    text.push(&render_token(TokenKind::Identifier, &declaration.owner)?)?;
    text.literal(".")?;
    text.push(&render_token(TokenKind::Identifier, &declaration.field)?)?;
    text.literal(": ")?;
    for part in scan.iter(&declaration.rust_type) {
        match part.ok()?.as_str() {
            "::" => text.literal("::")?,
            "<" => text.literal("<")?,
            ">" => text.literal(">")?,
            "," => text.literal(",")?,
            name => text.push(&render_token(TokenKind::Identifier, name)?)?,
        }
    }
    text.literal(".\nSource revision: ")?;
    if let Some(tag) = revision.tag {
        text.push(&render_token(TokenKind::Value, &tag)?)?;
    } else {
        text.literal("HEAD")?;
    }
    text.literal(" (verified file).\n")?;
    declaration.render_notes(text, path, style, scan)?;
    match revision.introduction {
        DeclarationIntroduction::Present { tag, line } => {
            cite(text, path, None, style)?;
            text.literal(" — Earliest verified release: ")?;
            text.push(&render_token(TokenKind::Identifier, &declaration.owner)?)?;
            text.literal(".")?;
            text.push(&render_token(TokenKind::Identifier, &declaration.field)?)?;
            text.literal(" at line ")?;
            text.push(&render_token(TokenKind::Value, &line.to_string())?)?;
            text.literal(" of ")?;
            text.push(&render_token(TokenKind::Value, &tag)?)?;
            text.literal(".")?;
        }
        DeclarationIntroduction::AbsentAtLatest(tag) => {
            cite(text, path, None, style)?;
            text.literal(" — Declaration absent from this path at latest stable tag ")?;
            text.push(&render_token(TokenKind::Value, &tag)?)?;
            text.literal(".")?;
        }
        DeclarationIntroduction::Unknown => {
            text.literal("Introduction release: not determined from the available tags.")?;
        }
    }
    Some(())
}

fn eligible(enabled: bool, returned: &[Observation]) -> bool {
    enabled && returned.iter().any(|item| source_path(&item.path))
}

fn prepare(
    root: &Path,
    (field, tag): (&str, Option<&str>),
    returned: &[Observation],
    scan: &ScanBudget<'_>,
    cutoff: Instant,
    wording: Wording,
) -> Option<VerifiedFact> {
    let mut path = None;
    let mut observed = Vec::new();
    for item in scan.iter(returned) {
        let item = item.ok()?;
        if !item.path.ends_with(".rs") {
            continue;
        }
        if !source_path(&item.path) || path.is_some_and(|prior| prior != item.path.as_str()) {
            return None;
        }
        path = Some(item.path.as_str());
        observed.push(item.clone());
    }
    let path = path?;
    let mut files = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    let source = files.load(path).ok()??;
    scan.charge_bytes(source.len()).ok()?;
    let (declaration, revision) = revision_history::declaration_history(
        DeclarationRead {
            root,
            path,
            requested: tag,
            source: &source,
        },
        scan,
        cutoff,
        |source| {
            let lines = generated::observed_lines(source, &observed)?;
            schema::inspect(source, field, &lines, scan)
        },
        |source, declaration| schema::history_line(source, declaration, scan),
    )?;
    let mut text = FactText::new(wording.max_bytes);
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Plain
    };
    render(&mut text, path, &declaration, revision, style, scan)?;
    text.finish(files.verify_cited(root)?)
}

pub(super) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    if !eligible(cx.s.fact_api_declarations, returned) {
        return None;
    }
    let ticket = cx.ticket.as_ref()?;
    let (field, tag, slot_id) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::ApiDeclaration, root)?;
        let TaskPayload::ApiDeclaration { field, tag } = slot.payload else {
            return None;
        };
        (field.clone(), tag.clone(), slot.id)
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let mut job =
        Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE).ok()?;
    let cutoff = job.deadline();
    let root_path = Path::new(root).to_owned();
    let returned = returned.to_vec();
    let wording = cx.wording;
    let fact = job
        .blocking(SCAN_LIMITS, move |scan| {
            prepare(
                &root_path,
                (&field, tag.as_deref()),
                &returned,
                scan,
                cutoff,
                wording,
            )
        })
        .await
        .ok()??;
    let digest = framed_digest(
        b"airk.bearing.n11/1",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let reply = admit_after_read(
        cx,
        &format!("api-declaration:{digest}"),
        fact,
        cutoff,
        |sessions| {
            sessions
                .task_slot(cx.key, TaskKind::ApiDeclaration, root)
                .is_some_and(|slot| slot.id == slot_id)
        },
    );
    (reply.reason != HookReason::Late).then_some(Ok(reply))
}
