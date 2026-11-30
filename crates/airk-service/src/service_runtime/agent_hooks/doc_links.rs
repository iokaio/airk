// SPDX-License-Identifier: Apache-2.0
//! Bearing N18. Verify a local Markdown link and its fragment in the working tree.

mod markdown;
#[cfg(test)]
mod tests;

use super::{
    Context, HookReason, HookReply, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits},
    generated,
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
};
use airk_core::{
    agent_assist::{
        hook::Observation,
        session::{SessionKey, Sessions, TaskId, TaskKind, Ticket},
    },
    identity::framed_digest,
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use tokio::time::Instant;

const MAX_TARGETS: usize = 4;
const MAX_LINKS: usize = 16;
const READ_LIMITS: ReadLimits = ReadLimits {
    files: 1 + MAX_TARGETS,
    file_bytes: 96 * 1024,
    total_bytes: 256 * 1024,
};
const SCAN_LIMITS: ScanLimits = ScanLimits {
    bytes: READ_LIMITS.total_bytes as usize,
    matches: 2048,
};

fn requested(
    enabled: bool,
    sessions: &Sessions,
    key: &SessionKey,
    root: &str,
    ticket: &Ticket,
) -> Option<TaskId> {
    if !enabled || sessions.ticket(key).as_ref() != Some(ticket) {
        return None;
    }
    Some(sessions.task_slot(key, TaskKind::DocLinkRepair, root)?.id)
}

fn safe_segment(segment: &str) -> bool {
    !segment.starts_with('.')
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && render_token(TokenKind::Value, segment).is_some()
}

fn unversioned(path: &str) -> bool {
    path.split('/').all(|segment| {
        let lower = segment.to_ascii_lowercase();
        !matches!(
            lower.as_str(),
            "archive" | "archived" | "historical" | "legacy" | "releases" | "versions"
        ) && !lower.split(['-', '_']).any(|word| {
            let word = word.strip_prefix('v').unwrap_or(word);
            word.split_once('.').is_some_and(|(before, after)| {
                !before.is_empty()
                    && before.bytes().all(|b| b.is_ascii_digit())
                    && after.as_bytes().first().is_some_and(u8::is_ascii_digit)
            })
        })
    })
}

fn eligible(path: &str) -> bool {
    path.len() <= 240
        && path.ends_with(".md")
        && path.split('/').all(safe_segment)
        && unversioned(path)
        && render_token(TokenKind::Path, path).is_some()
}

fn local_destination<'a>(source: &str, href: &'a str) -> Option<Option<(String, &'a str)>> {
    let Some((file, fragment)) = href.split_once('#') else {
        return Some(None);
    };
    if file.starts_with('/') || file.contains(':') || (!file.is_empty() && !file.ends_with(".md")) {
        return Some(None);
    }
    if !fragment
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-".contains(&b))
        || render_token(TokenKind::Value, fragment).is_none()
    {
        return None;
    }
    if file.is_empty() {
        return Some(Some((source.to_owned(), fragment)));
    }
    let mut parts: Vec<_> = source.split('/').collect();
    parts.pop();
    for segment in file.split('/') {
        match segment {
            "." => {}
            ".." => {
                parts.pop()?;
            }
            _ if safe_segment(segment) => parts.push(segment),
            _ => return None,
        }
    }
    let path = parts.join("/");
    if !unversioned(&path) {
        return Some(None);
    }
    eligible(&path).then_some(Some((path, fragment)))
}

fn load(files: &mut Evidence<'_>, path: &str, scan: &ScanBudget<'_>) -> Option<String> {
    let body = files.load(path).ok()??;
    scan.charge_bytes(body.len()).ok()?;
    Some(body)
}

fn render(
    source: &str,
    line: u32,
    target: &str,
    fragment: &str,
    limit: usize,
    style: CitationStyle,
) -> Option<FactText> {
    let mut text = FactText::new(limit);
    text.literal("Documentation link at ")?;
    text.push(&render_citation(
        source,
        Some(LineAnchor {
            first: u64::from(line),
            through: None,
            outside: true,
        }),
        style,
    )?)?;
    text.literal(" points to an existing page ")?;
    text.push(&render_citation(target, None, style)?)?;
    text.literal(". No matching local heading slug or explicit anchor for \x60#")?;
    text.push(&render_token(TokenKind::Value, fragment)?)?;
    text.literal("\x60 was found in the working-tree page.")?;
    Some(text)
}

fn prepare(
    root: &Path,
    returned: &[Observation],
    scan: &ScanBudget<'_>,
    limit: usize,
    style: CitationStyle,
) -> Option<VerifiedFact> {
    let mut source = None;
    let mut ranges = Vec::new();
    for observation in scan.iter(returned) {
        let observation = observation.ok()?;
        if !eligible(&observation.path) {
            continue;
        }
        if source
            .replace(observation.path.as_str())
            .is_some_and(|path| path != observation.path)
        {
            return None;
        }
        let (first, last) = (observation.first_line?, observation.last_line?);
        if first == 0
            || last.checked_sub(first)?.checked_add(1)? as usize != observation.line_sha256.len()
        {
            return None;
        }
        scan.charge_matches(1).ok()?;
        ranges.push(observation.clone());
    }
    let source = source?;
    let mut files = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    let body = load(&mut files, source, scan)?;
    let observed = generated::observed_lines(&body, &ranges)?;
    let page = markdown::Page::parse(&body, scan)?;
    if !page.can_contain_links(scan)? {
        return None;
    }
    let mut anchors = BTreeMap::new();
    let mut broken = None;
    let mut count = 0;
    for item in scan.iter(page.lines()) {
        let (number, line) = item.ok()?;
        if !observed.contains(number) || !markdown::ordinary_link_line(line) {
            continue;
        }
        for href in scan.iter(markdown::links(line, scan)?) {
            let href = href.ok()?;
            let Some((path, fragment)) = local_destination(source, href)? else {
                continue;
            };
            count += 1;
            if count > MAX_LINKS {
                return None;
            }
            if !anchors.contains_key(&path) {
                if anchors.len() == MAX_TARGETS {
                    return None;
                }
                let headings = if path == source {
                    page.anchors(scan)?
                } else {
                    let target = load(&mut files, &path, scan)?;
                    markdown::Page::parse(&target, scan)?.anchors(scan)?
                };
                anchors.insert(path.clone(), headings);
            }
            if !anchors.get(&path)?.contains(fragment)
                && broken.replace((*number, path, fragment)).is_some()
            {
                return None;
            }
        }
    }
    let (line, path, fragment) = broken?;
    let text = render(source, line, &path, fragment, limit, style)?;
    text.finish(files.verify_cited(root)?)
}

pub(super) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let (slot, gate) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        (
            requested(cx.s.fact_doc_links, &hooks.sessions, cx.key, root, ticket)?,
            hooks.generated.clone(),
        )
    };
    if !returned.iter().any(|item| eligible(&item.path)) {
        return None;
    }
    let Ok(mut resolution) =
        Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let cutoff = resolution.deadline();
    let root_dir = PathBuf::from(root);
    let observations = returned.to_vec();
    let limit = cx.wording.max_bytes;
    let style = if cx.wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    };
    let Ok(Some(fact)) = resolution
        .blocking(SCAN_LIMITS, move |scan| {
            prepare(&root_dir, &observations, scan, limit, style)
        })
        .await
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let id = framed_digest(
        b"airk.bearing.n18/1",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let reply = admit_after_read(cx, &format!("n18:{id}"), fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::DocLinkRepair, root)
            .is_some_and(|current| current.id == slot)
    });
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}
