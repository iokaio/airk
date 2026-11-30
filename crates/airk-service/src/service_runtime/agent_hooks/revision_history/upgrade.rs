// SPDX-License-Identifier: Apache-2.0
//! Bearing N13. Cite a verified tag range, migration inventory and observed recovery cues.
use super::{
    recognizers::normalized,
    release_notes,
    store::{self, Error, Id, Ref, Store},
};
use crate::service_runtime::agent_hooks::{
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
        secret_marker,
        session::{SessionKey, Sessions, TaskId, TaskKind, TaskPayload, Ticket},
        valid_history_path, valid_release_tag, version_tag,
    },
    identity::framed_digest,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};
use tokio::time::Instant;

const READ_LIMITS: ReadLimits = ReadLimits {
    files: 33,
    file_bytes: 128 * 1024,
    total_bytes: 512 * 1024,
};
const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: 256,
    bytes: READ_LIMITS.total_bytes as usize + 8192,
};

const MAX_TAG_PATH: usize = 16;
const MAX_CUE_LINES: usize = 16;
const MIGRATION_DIRECTORIES: [&str; 3] = ["migrations", "schema-migrations", "schema_migrations"];
const RECOVERY: [&str; 4] = ["backup", "restore", "snapshot", "rollback"];

struct Request {
    from: String,
    to: String,
}

fn requested(
    enabled: bool,
    sessions: &Sessions,
    key: &SessionKey,
    root: &str,
    ticket: &Ticket,
) -> Option<(TaskId, Request)> {
    if !enabled || sessions.ticket(key).as_ref() != Some(ticket) {
        return None;
    }
    let slot = sessions.task_slot(key, TaskKind::UpgradeGuide, root)?;
    let TaskPayload::UpgradeGuide { from, to } = slot.payload else {
        return None;
    };
    Some((
        slot.id,
        Request {
            from: from.clone(),
            to: to.clone(),
        },
    ))
}

fn safe_path(path: &str) -> bool {
    valid_history_path(path)
        && !secret_marker(path)
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/_.-".contains(&b))
}

fn listing_scope(path: &str) -> Option<&str> {
    let (directory, name) = path.rsplit_once('/')?;
    let leaf = directory.rsplit('/').next()?;
    (MIGRATION_DIRECTORIES.contains(&leaf)
        && matches!(
            name.to_ascii_lowercase().as_str(),
            "readme.md" | "index.md" | "listing.txt"
        ))
    .then_some(directory)
}

fn eligible(path: &str) -> bool {
    safe_path(path)
        && (release_notes::eligible(path)
            || listing_scope(path).is_some()
            || path.rsplit_once('/').is_some_and(|(dir, name)| {
                name.ends_with(".md")
                    && (dir.rsplit('/').next() == Some("guides")
                        || name
                            .split(['-', '_', '.'])
                            .any(|word| matches!(word, "upgrade" | "migrations")))
            })
            || path.starts_with("upgrade.") && path.ends_with(".md"))
}

fn bare_version(tag: &str) -> &str {
    tag.strip_prefix(['v', 'V']).unwrap_or(tag)
}

fn resolve_version(
    store: &mut Store<'_>,
    selector: &str,
    tags: &BTreeMap<String, Id>,
) -> Result<Ref, Error> {
    let name = if selector.starts_with(['v', 'V']) {
        selector
    } else {
        let mut matches = tags.keys().filter(|tag| bare_version(tag) == selector);
        let first = matches.next().ok_or(Error::MissingRef)?;
        if matches.next().is_some() {
            return Err(Error::AmbiguousRef);
        }
        first
    };
    store.release_tag(name, tags)
}

fn intermediates(
    store: &mut Store<'_>,
    from: &Ref,
    to: &Ref,
    tags: &BTreeMap<String, Id>,
    scan: &ScanBudget<'_>,
) -> Result<Vec<Ref>, Error> {
    let range = store.range(from, to)?;
    if range.commits.is_empty() {
        return Err(Error::IncompleteHistory);
    }
    let commits: BTreeSet<_> = range.commits.into_iter().collect();
    let mut ordered = Vec::new();
    for item in scan.iter(tags.keys()) {
        let tag = item.map_err(|_| Error::Limit)?;
        if !version_tag(tag) {
            continue;
        }
        scan.charge_matches(1).map_err(|_| Error::Limit)?;
        if !valid_release_tag(tag) || secret_marker(tag) {
            return Err(Error::Unsupported);
        }
        let release = store.release_tag(tag, tags)?;
        if release.commit == to.commit || !commits.contains(&release.commit) {
            continue;
        }
        match store.count_after(from, &release) {
            Ok(distance) => ordered.push((distance, release)),
            Err(Error::NonAncestor) => {}
            Err(error) => return Err(error),
        }
        if ordered.len() > MAX_TAG_PATH {
            return Err(Error::Limit);
        }
    }
    ordered
        .sort_unstable_by(|(left, a), (right, b)| (left, a.tag_name()).cmp(&(right, b.tag_name())));
    let mut previous = from;
    for item in scan.iter(&ordered) {
        let (_, tag) = item.map_err(|_| Error::Limit)?;
        if previous.commit != tag.commit {
            store.count_after(previous, tag)?;
        }
        previous = tag;
    }
    Ok(ordered
        .into_iter()
        .map(|(_, reference)| reference)
        .collect())
}

fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-')))
        .map(|word| word.trim_matches(['.', '-']))
        .filter(|word| !word.is_empty())
}

#[derive(Default)]
struct Cues {
    recovery: Vec<u32>,
    required: Vec<(u32, String)>,
    new_install_from_empty: bool,
}

fn cues(
    live: &str,
    anchor: &Observation,
    seen: &BTreeSet<u32>,
    request: &Request,
    releases: &[Ref],
    scan: &ScanBudget<'_>,
) -> Result<Cues, Error> {
    let from = bare_version(&request.from).to_ascii_lowercase();
    let to = bare_version(&request.to).to_ascii_lowercase();
    let mut result = Cues::default();
    let mut fence = None;
    let mut comment = false;
    let mut section = None;
    let mut scoped = false;
    for item in scan.iter(live.lines().enumerate()) {
        let (index, line) = item.map_err(|_| Error::Limit)?;
        let indented = line.starts_with("    ") || line.starts_with('\t');
        let line = line.trim_start();
        let marker = ["\x60\x60\x60", "~~~"]
            .into_iter()
            .find(|mark| line.starts_with(mark));
        if let Some(open) = fence {
            if marker == Some(open) {
                fence = None;
            }
            continue;
        }
        if marker.is_some() {
            fence = marker;
            continue;
        }
        if comment || line.contains("<!--") {
            comment = !line.contains("-->");
            continue;
        }
        if indented || line.starts_with('>') {
            continue;
        }
        let line = line.to_ascii_lowercase();
        let tokens: Vec<_> = words(&line).collect();
        let level = line.bytes().take_while(|&b| b == b'#').count();
        let recovery_subsection = section.is_some_and(|(heading, _)| level > heading)
            && (tokens.contains(&"rollback")
                || tokens.windows(2).any(|part| part == ["rolling", "back"]));
        if level > 0 && line.as_bytes().get(level) == Some(&b' ') && !recovery_subsection {
            let versions: Vec<_> = tokens.iter().filter(|word| version_tag(word)).collect();
            if let [version] = versions.as_slice() {
                section = Some((level, bare_version(version) == to));
            } else if versions.len() == 2
                && versions.iter().any(|word| bare_version(word) == from)
                && versions.iter().any(|word| bare_version(word) == to)
                && tokens
                    .iter()
                    .any(|word| matches!(*word, "upgrade" | "migration"))
            {
                section = Some((level, true));
            } else if section.is_some_and(|(heading, _)| level <= heading) {
                section = None;
            }
        }
        let active =
            listing_scope(&anchor.path).is_some() || section.is_some_and(|(_, relevant)| relevant);
        let number = u32::try_from(index + 1).map_err(|_| Error::Limit)?;
        if !active || !seen.contains(&number) || secret_marker(&line) {
            continue;
        }
        scoped = true;
        if tokens.iter().any(|word| RECOVERY.contains(word)) {
            scan.charge_matches(1).map_err(|_| Error::Limit)?;
            result.recovery.push(number);
        }
        let tokens_without_article = tokens.strip_prefix(&["a"]).unwrap_or(&tokens);
        if let [
            "fresh",
            "install",
            "of",
            install,
            "runs" | "applies",
            "all",
            "migrations",
            "from",
            "empty",
        ] = tokens_without_article
            && bare_version(install) == to
        {
            result.new_install_from_empty = true;
        }
        // A prerequisite belongs to this upgrade only when stated as a standalone directive.
        let required = match tokens.as_slice() {
            ["upgrade", "to", candidate, "first"]
            | ["this" | "the", "upgrade", "requires", candidate]
            | ["requires", candidate] => Some(*candidate),
            _ => None,
        };
        if let Some(candidate) = required.filter(|word| version_tag(word)) {
            let mut matching = releases.iter().filter(|tag| {
                bare_version(tag.tag_name()).eq_ignore_ascii_case(bare_version(candidate))
            });
            let tag = matching.next().ok_or(Error::IncompleteHistory)?;
            if matching.next().is_some() {
                return Err(Error::AmbiguousRef);
            }
            scan.charge_matches(1).map_err(|_| Error::Limit)?;
            result.required.push((number, tag.tag_name().to_owned()));
        }
        if result.recovery.len() + result.required.len() > MAX_CUE_LINES {
            return Err(Error::Limit);
        }
    }
    scoped.then_some(result).ok_or(Error::IncompleteHistory)
}

fn migration_scope(path: &str) -> &str {
    if let Some(scope) = listing_scope(path) {
        return scope;
    }
    path.split_once("/docs/").map_or("", |(scope, _)| scope)
}

fn value(out: &mut FactText, value: &str) -> Option<()> {
    out.push(&render_token(TokenKind::Value, value)?)
}

fn citation(out: &mut FactText, path: &str, line: u32, style: CitationStyle) -> Option<()> {
    out.push(&render_citation(
        path,
        Some(LineAnchor {
            first: u64::from(line),
            through: None,
            outside: true,
        }),
        style,
    )?)
}

fn tagged_text(
    store: &mut Store<'_>,
    files: &mut Evidence<'_>,
    scan: &ScanBudget<'_>,
    commit: Id,
    path: &str,
) -> Result<String, Error> {
    if !safe_path(path) {
        return Err(Error::Unsupported);
    }
    let live = files
        .load(path)
        .map_err(|_| Error::IncompleteHistory)?
        .ok_or(Error::IncompleteHistory)?;
    scan.charge_bytes(live.len()).map_err(|_| Error::Limit)?;
    let live = normalized(live.as_bytes()).ok_or(Error::IncompleteHistory)?;
    let tagged = store
        .observed_blob(commit, path)?
        .ok_or(Error::IncompleteHistory)?;
    if live.is_empty() || normalized(&tagged).as_ref() != Some(&live) {
        return Err(Error::IncompleteHistory);
    }
    Ok(live)
}

struct UpgradeFacts<'a> {
    from: &'a Ref,
    to: &'a Ref,
    intermediate: &'a [Ref],
    migrations: &'a [store::Migration],
    cues: &'a Cues,
    path: &'a str,
}

fn render(
    facts: &UpgradeFacts<'_>,
    style: CitationStyle,
    max_bytes: usize,
    scan: &ScanBudget<'_>,
) -> Option<FactText> {
    let UpgradeFacts {
        from,
        to,
        intermediate,
        migrations,
        cues,
        path,
    } = *facts;
    let mut text = FactText::new(max_bytes);
    text.literal("Upgrade tag path")?;
    for item in scan.iter(
        std::iter::once(from)
            .chain(intermediate)
            .chain(std::iter::once(to)),
    ) {
        let tag = item.ok()?;
        text.literal("\n- ")?;
        value(&mut text, tag.tag_name())?;
    }
    text.literal("\nMigrations added in range: ")?;
    value(&mut text, &migrations.len().to_string())?;
    for item in scan.iter(migrations) {
        let migration = item.ok()?;
        text.literal("\n- ")?;
        citation(&mut text, &migration.path, 1, style)?;
        if !migration.has_reverse {
            text.literal(" (irreversible by file evidence)")?;
        }
    }
    if !cues.recovery.is_empty() {
        text.literal("\nRecovery cues")?;
        for item in scan.iter(&cues.recovery) {
            text.literal("\n- ")?;
            citation(&mut text, path, *item.ok()?, style)?;
        }
    }
    for item in scan.iter(&cues.required) {
        let (line, tag) = item.ok()?;
        text.literal("\nRequired intermediate ")?;
        value(&mut text, tag)?;
        text.literal(" at ")?;
        citation(&mut text, path, *line, style)?;
        text.literal(".")?;
    }
    text.literal("\nFresh install of ")?;
    value(&mut text, to.tag_name())?;
    if cues.new_install_from_empty {
        text.literal(" runs all migrations from empty.")?;
    } else {
        text.literal(".")?;
    }
    text.literal(" Upgrade-only steps do not apply to it.")?;
    Some(text)
}

fn prepare(
    root: &Path,
    request: &Request,
    anchor: &Observation,
    scan: &ScanBudget<'_>,
    deadline: Instant,
    max_bytes: usize,
    citation_style: CitationStyle,
) -> Result<VerifiedFact, Error> {
    if !eligible(&anchor.path) {
        return Err(Error::Unsupported);
    }
    let mut store = Store::open(root, scan.token().flag(), deadline)?;
    let mut files =
        Evidence::open(root, scan.token(), READ_LIMITS).map_err(|_| Error::IncompleteHistory)?;
    let tags = store.tags()?;
    let from = resolve_version(&mut store, &request.from, &tags)?;
    let to = resolve_version(&mut store, &request.to, &tags)?;
    let intermediate = intermediates(&mut store, &from, &to, &tags, scan)?;
    let live = tagged_text(&mut store, &mut files, scan, to.commit, &anchor.path)?;
    let first = anchor.first_line.ok_or(Error::IncompleteHistory)?;
    let last = anchor.last_line.ok_or(Error::IncompleteHistory)?;
    if last
        .checked_sub(first)
        .and_then(|delta| delta.checked_add(1))
        .is_none_or(|len| len as usize != anchor.line_sha256.len())
    {
        return Err(Error::IncompleteHistory);
    }
    let seen = generated::observed_lines(&live, std::slice::from_ref(anchor))
        .ok_or(Error::IncompleteHistory)?;
    let cues = cues(&live, anchor, &seen, request, &intermediate, scan)?;
    let migrations =
        store.added_migrations(from.commit, to.commit, migration_scope(&anchor.path))?;
    for item in scan.iter(&migrations) {
        let migration = item.map_err(|_| Error::Limit)?;
        scan.charge_matches(1).map_err(|_| Error::Limit)?;
        tagged_text(&mut store, &mut files, scan, to.commit, &migration.path)?;
    }
    let facts = UpgradeFacts {
        from: &from,
        to: &to,
        intermediate: &intermediate,
        migrations: &migrations,
        cues: &cues,
        path: &anchor.path,
    };
    let text = render(&facts, citation_style, max_bytes, scan).ok_or(Error::IncompleteHistory)?;
    if !store.same_root(root)? || tags != store.tags()? {
        return Err(Error::IncompleteHistory);
    }
    let verified = files.verify_cited(root).ok_or(Error::IncompleteHistory)?;
    let fact = text.finish(verified).ok_or(Error::IncompleteHistory)?;
    scan.charge_bytes(fact.text().len())
        .map_err(|_| Error::Limit)?;
    Ok(fact)
}

pub(in crate::service_runtime::agent_hooks) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let ((slot_id, request), gate) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        (
            requested(
                cx.s.fact_upgrade_path,
                &hooks.sessions,
                cx.key,
                root,
                ticket,
            )?,
            hooks.generated.clone(),
        )
    };
    let mut anchors = returned.iter().filter(|item| eligible(&item.path));
    let anchor = anchors.next()?.clone();
    if anchors.next().is_some() {
        return None;
    }
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let cutoff = job.deadline();
    let worktree = PathBuf::from(root);
    let max_bytes = cx.wording.max_bytes;
    let style = if cx.wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Plain
    };
    let Ok(Ok(evidence)) = job
        .blocking(SCAN_LIMITS, move |scan| {
            prepare(&worktree, &request, &anchor, scan, cutoff, max_bytes, style)
        })
        .await
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let fact = format!(
        "n13:{}",
        framed_digest(
            b"airk.bearing.n13/1",
            &[
                index.as_bytes(),
                evidence.root().as_os_str().as_encoded_bytes(),
                evidence.text().as_bytes(),
            ]
        )
    );
    let reply = admit_after_read(cx, &fact, evidence, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::UpgradeGuide, root)
            .is_some_and(|slot| slot.id == slot_id)
    });
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}

#[cfg(test)]
mod tests;
