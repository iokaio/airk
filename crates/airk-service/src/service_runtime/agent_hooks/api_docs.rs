// SPDX-License-Identifier: Apache-2.0
//! Bearing A32. Cite Rust declaration facts from a checked source read and
//! stable release tags using the A22 single-path Git reader.

mod schema;
#[cfg(test)]
mod tests;

use super::{Context, HookReason, HookReply, admit_legacy_after_read, generated, revision_history};
use airk_core::{
    agent_assist::{hook::Observation, secret_marker},
    identity::framed_digest,
};
use revision_history::{DeclarationIntroduction, DeclarationRevision};
use std::{fmt::Write, path::Path, sync::atomic::AtomicBool};
use tokio::time::Instant;

fn source_path(path: &str) -> bool {
    path.ends_with(".rs")
        && path.len() <= 240
        && !secret_marker(path)
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn render(
    path: &str,
    declaration: schema::Evidence,
    revision: DeclarationRevision,
) -> Option<String> {
    let mut text = String::new();
    let schema::Evidence {
        owner,
        field,
        rust_type,
        line,
        notes,
    } = declaration;
    writeln!(
        text,
        "{path}:{line} — Rust declaration {owner}.{field}: {rust_type}."
    )
    .ok()?;
    match revision.tag {
        Some(tag) => writeln!(text, "Source revision: {tag} ({}).", revision.commit).ok()?,
        None => writeln!(text, "Source revision: HEAD ({}).", revision.commit).ok()?,
    }
    for (line, note) in notes {
        writeln!(text, "{path}:{line} — {note}").ok()?;
    }
    match revision.introduction {
        DeclarationIntroduction::Present { tag, line } => {
            write!(
                text,
                "{path}:{line} — Earliest verified release containing the declaration: {tag}."
            )
            .ok()?;
        }
        DeclarationIntroduction::AbsentAtLatest(tag) => {
            write!(
                text,
                "{path} — Declaration absent at latest stable tag {tag}."
            )
            .ok()?;
        }
        DeclarationIntroduction::Unknown => {
            write!(
                text,
                "Introduction release: not determined from the available tags."
            )
            .ok()?;
        }
    }
    Some(text)
}

fn eligible(enabled: bool, returned: &[Observation]) -> bool {
    enabled && returned.iter().any(|item| source_path(&item.path))
}

fn prepare(
    root: &Path,
    field: &str,
    tag: Option<&str>,
    returned: &[Observation],
    cancel: &AtomicBool,
    cutoff: Instant,
) -> Option<String> {
    let path = returned
        .iter()
        .find_map(|item| source_path(&item.path).then_some(item.path.as_str()))?;
    if returned
        .iter()
        .any(|item| item.path != path && source_path(&item.path))
    {
        return None;
    }
    let observed = returned
        .iter()
        .filter(|item| item.path == path)
        .cloned()
        .collect::<Vec<_>>();
    let (declaration, revision) = revision_history::declaration_history(
        root,
        path,
        tag,
        cancel,
        cutoff,
        |source| {
            let lines = generated::observed_lines(source, &observed)?;
            schema::inspect(source, field, &lines, cancel)
        },
        |source, declaration| schema::history_line(source, declaration, cancel),
    )?;
    render(path, declaration, revision)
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
    let ((field, tag), gate) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let (field, tag) = hooks.sessions.api_declaration(cx.key, root)?;
        (
            (field.to_owned(), tag.map(str::to_owned)),
            hooks.generated.clone(),
        )
    };
    let cutoff = revision_history::resolution_deadline(Instant::now(), deadline)?;
    let read_root = Path::new(root).to_owned();
    let read_field = field.clone();
    let read_tag = tag.clone();
    let returned = returned.to_vec();
    let outcome = generated::run(&gate, format!("{:?}", cx.key), cutoff, move |cancel| {
        prepare(
            &read_root,
            &read_field,
            read_tag.as_deref(),
            &returned,
            cancel,
            cutoff,
        )
    })
    .await;
    let generated::Run::Done(Some(text)) = outcome else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let digest = framed_digest(
        b"airk.bearing.n11/1",
        &[index.as_bytes(), root.as_bytes(), text.as_bytes()],
    );
    let reply = admit_legacy_after_read(
        cx,
        &format!("api-declaration:{digest}"),
        text,
        cutoff,
        |sessions| sessions.api_declaration(cx.key, root) == Some((field.as_str(), tag.as_deref())),
    );
    (reply.reason != HookReason::Late).then_some(Ok(reply))
}
