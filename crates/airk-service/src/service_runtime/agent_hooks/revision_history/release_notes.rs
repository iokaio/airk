// SPDX-License-Identifier: Apache-2.0
//! Bearing N12. Report rooted, tagged history without quoting commit messages.

use super::{
    RESOLUTION,
    recognizers::normalized,
    stable_version,
    store::{Error, Id, Ref, Store},
    verified::{Markdown, push_commit, witnessed},
};
use crate::service_runtime::agent_hooks::{
    Context, HookReason, HookReply, Wording, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits},
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
};
use airk_core::{
    agent_assist::{
        hook::Observation,
        session::{
            ReleaseNotesRequest, SessionKey, Sessions, TaskId, TaskKind, TaskPayload, Ticket,
        },
        valid_history_path,
    },
    identity::{Sha256Digest, framed_digest},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};
use tokio::time::Instant;

const COMMITS_SHOWN: usize = 32;
const DOCUMENT_BYTES: u64 = 256 * 1024;
const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: 32 * 1024,
    bytes: 2 * DOCUMENT_BYTES as usize + 8 * 1024,
};

#[cfg(test)]
type Refusal = Option<(&'static str, String)>;

// Production discards the error and keeps the existing fail-open result.
macro_rules! record_refusal {
    ($observer:ident, $step:literal, $result:expr) => {{
        let result = $result;
        #[cfg(test)]
        if let Err(error) = &result
            && let Some(refusal) = $observer.as_deref_mut()
        {
            *refusal = Some(($step, format!("{error:?}")));
        }
        result.ok()
    }};
}

fn request_for<'a>(
    enabled: bool,
    sessions: &'a Sessions,
    key: &SessionKey,
    root: &str,
    ticket: &Ticket,
) -> Option<(TaskId, &'a ReleaseNotesRequest)> {
    if !enabled || sessions.ticket(key).as_ref() != Some(ticket) {
        return None;
    }
    let slot = sessions.task_slot(key, TaskKind::ReleaseNotes, root)?;
    let TaskPayload::ReleaseNotes(request) = slot.payload else {
        return None;
    };
    Some((slot.id, request))
}

pub(in crate::service_runtime::agent_hooks) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let (slot_id, request, gate) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let (slot, request) = request_for(
            cx.s.fact_release_notes,
            &hooks.sessions,
            cx.key,
            root,
            ticket,
        )?;
        (slot, request.clone(), hooks.generated.clone())
    };
    let mut anchors = returned.iter().filter(|item| release_document(&item.path));
    let anchor = anchors.next()?.clone();
    if anchors.any(|item| item.path != anchor.path) {
        return None;
    }
    let ordinary = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let deadline = deadline.min(Instant::now() + RESOLUTION + FALLBACK_RESERVE);
    let Ok(mut resolution) =
        Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)
    else {
        return ordinary();
    };
    let cutoff = resolution.deadline();
    let root_path = PathBuf::from(root);
    let wording = cx.wording;
    let Ok(Some(fact)) = resolution
        .blocking(SCAN_LIMITS, move |scan| {
            prepare(
                &root_path,
                &request,
                &anchor,
                scan,
                cutoff,
                wording,
                #[cfg(test)]
                None,
            )
        })
        .await
    else {
        return ordinary();
    };
    let reply = admit_after_read(cx, &fact.id(index, root), fact.text, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::ReleaseNotes, root)
            .is_some_and(|slot| slot.id == slot_id)
    });
    if reply.reason == HookReason::Late {
        ordinary()
    } else {
        Some(Ok(reply))
    }
}

/// Keep the existing filename classification used by N13's upgrade guide.
pub(super) fn eligible(path: &str) -> bool {
    if !valid_history_path(path) {
        return false;
    }
    let name = path
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let Some((base, extension)) = name.rsplit_once('.') else {
        return false;
    };
    if !matches!(extension, "md" | "rst" | "txt" | "adoc") {
        return false;
    }
    let parts: Vec<_> = base.split(['-', '_', '.']).collect();
    parts
        .iter()
        .any(|part| matches!(*part, "changelog" | "changes" | "releases"))
        || parts
            .windows(2)
            .any(|p| matches!(p, ["release", "notes" | "guide"]))
        || parts.starts_with(&["change", "log"])
}

fn release_document(path: &str) -> bool {
    if !valid_history_path(path) {
        return false;
    }
    let mut parts = path.rsplit('/');
    let Some(name) = parts.next() else {
        return false;
    };
    if parts.any(|part| {
        [
            "vendor",
            "vendored",
            "third_party",
            "third-party",
            "node_modules",
        ]
        .iter()
        .any(|excluded| part.eq_ignore_ascii_case(excluded))
    }) {
        return false;
    }
    let name = name.to_ascii_lowercase();
    matches!(
        name.as_str(),
        "changelog.md"
            | "change-log.md"
            | "changes.md"
            | "releases.md"
            | "release-notes.md"
            | "release-guide.md"
    )
}

fn heading_matches(line: &str, tag: &str) -> bool {
    let marks = line.bytes().take_while(|&byte| byte == b'#').count();
    if !(1..=6).contains(&marks) || !line[marks..].starts_with([' ', '\t']) {
        return false;
    }
    let mut words = line[marks..].split_ascii_whitespace();
    let Some(mut first) = words.next() else {
        return false;
    };
    if first.eq_ignore_ascii_case("release") {
        let Some(value) = words.next() else {
            return false;
        };
        first = value;
    }
    let label = first
        .split_once("](")
        .map_or(first, |(label, _)| label)
        .trim_matches(['[', ']', '\x60', ':']);
    label == tag
        || stable_version(label)
            .zip(stable_version(tag))
            .is_some_and(|(label, tag)| label == tag)
}

fn section_line(text: &str, tag: &str, scan: &ScanBudget<'_>) -> Option<u64> {
    let mut markdown = Markdown::default();
    let mut line = None;
    for item in scan.iter(text.lines().enumerate()) {
        let (index, source) = item.ok()?;
        if markdown
            .visible(source)?
            .is_some_and(|heading| heading_matches(heading, tag))
        {
            if line.is_some() {
                return None;
            }
            line = Some(index as u64 + 1);
        }
    }
    line
}

fn previous_tag(
    store: &mut Store<'_>,
    request: &ReleaseNotesRequest,
    release: &Ref,
    tags: &BTreeMap<String, Id>,
) -> Result<Ref, Error> {
    if let Some(tag) = &request.previous {
        return store.release_tag(tag, tags);
    }
    let version = stable_version(release.tag_name()).ok_or(Error::Unsupported)?;
    store.previous_tag_matching(release, tags, |tag| {
        stable_version(tag).is_some_and(|candidate| candidate < version)
    })
}

struct Fact {
    key: Sha256Digest,
    text: VerifiedFact,
}

impl Fact {
    fn id(&self, index: &str, root: &str) -> String {
        format!(
            "n12:{}",
            framed_digest(
                b"airk.bearing.n12/2",
                &[index.as_bytes(), root.as_bytes(), self.key.as_bytes()]
            )
        )
    }
}

fn push_value(text: &mut FactText, value: &str) -> Option<()> {
    text.push(&render_token(TokenKind::Value, value)?)
}

fn push_count(text: &mut FactText, count: usize) -> Option<()> {
    push_value(text, &count.to_string())?;
    text.literal(if count == 1 { " commit" } else { " commits" })
}

fn document_status(
    store: &mut Store<'_>,
    release: &Ref,
    path: &str,
    live: &str,
    scan: &ScanBudget<'_>,
    #[cfg(test)] mut refusal: Option<&mut Refusal>,
) -> Option<&'static str> {
    match record_refusal!(
        refusal,
        "tagged tree lookup",
        store.handoff_blob(release.commit, path)
    )? {
        Some(blob) => {
            record_refusal!(
                refusal,
                "charge tagged document bytes",
                scan.charge_bytes(blob.len())
            )?;
            let tagged = record_refusal!(
                refusal,
                "normalize tagged document",
                normalized(&blob).ok_or("invalid UTF-8")
            )?;
            if tagged == live.replace("\r\n", "\n") {
                Some("matches tag (same_normalized_text)")
            } else {
                // A different document must still identify the same release.
                record_refusal!(
                    refusal,
                    "find tagged release heading",
                    section_line(&tagged, release.tag_name(), scan)
                        .ok_or("heading could not be verified")
                )?;
                Some("differs from tag (blob_mismatch)")
            }
        }
        None => Some("absent at tag (missing_path)"),
    }
}

fn head_relation(
    text: &mut FactText,
    store: &mut Store<'_>,
    release: &Ref,
    head: &Ref,
) -> Option<()> {
    if release.commit == head.commit {
        return text.literal("HEAD is at the release tag.");
    }
    match store.count_after(release, head) {
        Ok(count) => {
            text.literal("HEAD is ")?;
            push_count(text, count)?;
            text.literal(" after the tag.")?;
        }
        Err(Error::NonAncestor) => {
            text.literal("HEAD does not descend from the tag (non_ancestor).")?
        }
        Err(Error::Limit) => text.literal("HEAD distance is unverified (range_limit).")?,
        Err(_) => return None,
    }
    text.literal(" Changes after the tag are outside this release.")
}

fn append_commits(
    text: &mut FactText,
    store: &Store<'_>,
    ids: &[Id],
    scan: &ScanBudget<'_>,
) -> Option<()> {
    const PREFIX: &str = "\nCommit IDs:";
    const ENTRY: usize = 1 + 40;
    const FOOTER: usize = 40;
    let shown = ids
        .len()
        .min(COMMITS_SHOWN)
        .min(text.remaining_bytes().saturating_sub(PREFIX.len() + FOOTER) / ENTRY);
    if shown != 0 {
        text.literal(PREFIX)?;
        for id in scan.iter(ids.iter().copied().take(shown)) {
            text.literal(" ")?;
            push_commit(text, store, id.ok()?)?;
        }
    }
    if ids.len() > shown {
        text.literal("\n")?;
        push_value(text, &(ids.len() - shown).to_string())?;
        text.literal(" commit IDs omitted by bounds.")?;
    }
    Some(())
}

fn prepare(
    root: &Path,
    request: &ReleaseNotesRequest,
    anchor: &Observation,
    scan: &ScanBudget<'_>,
    deadline: Instant,
    wording: Wording,
    #[cfg(test)] mut refusal: Option<&mut Refusal>,
) -> Option<Fact> {
    record_refusal!(
        refusal,
        "classify release document",
        release_document(&anchor.path)
            .then_some(())
            .ok_or("unrecognized release document")
    )?;
    let token = scan.token();
    let mut evidence = record_refusal!(
        refusal,
        "Evidence::open",
        Evidence::open(
            root,
            token,
            ReadLimits {
                files: 1,
                file_bytes: DOCUMENT_BYTES,
                total_bytes: DOCUMENT_BYTES,
            },
        )
    )?;
    let live = record_refusal!(refusal, "Evidence::load", evidence.load(&anchor.path))?;
    let live = record_refusal!(
        refusal,
        "find live release document",
        live.ok_or("document missing")
    )?;
    record_refusal!(
        refusal,
        "charge live document bytes",
        scan.charge_bytes(live.len())
    )?;
    record_refusal!(
        refusal,
        "verify live document witness",
        witnessed(&live, anchor, scan).ok_or("witness refused")
    )?;

    let mut store = record_refusal!(
        refusal,
        "Store::open_verified",
        Store::open_verified(root, token.flag(), deadline)
    )?;
    let tags = record_refusal!(refusal, "Store::tags", store.tags())?;
    let mut folded = BTreeSet::new();
    for tag in scan.iter(tags.keys()) {
        let tag = record_refusal!(refusal, "scan tag names", tag)?;
        if !folded.insert(tag.to_ascii_lowercase()) {
            return record_refusal!(refusal, "fold tag names", Err("duplicate case-folded tag"));
        }
    }
    let release = record_refusal!(
        refusal,
        "Store::release_tag",
        store.release_tag(&request.release, &tags)
    )?;
    let previous = record_refusal!(
        refusal,
        "select previous tag",
        previous_tag(&mut store, request, &release, &tags)
    )?;
    let line = record_refusal!(
        refusal,
        "find live release heading",
        section_line(&live, release.tag_name(), scan).ok_or("heading could not be verified")
    )?;
    let mut text = FactText::new(wording.max_bytes);
    let mut head = None;
    let status = match store.range(&previous, &release) {
        Err(Error::NonAncestor) => {
            record_refusal!(
                refusal,
                "render non-ancestor result",
                text.literal("Release range: non_ancestor.")
                    .ok_or("wording limit")
            )?;
            "non_ancestor"
        }
        Err(error) => return record_refusal!(refusal, "Store::range", Err(error)),
        Ok(range) => {
            let date =
                record_refusal!(refusal, "Store::release_date", store.release_date(&release))?
                    .to_string();
            let selected_head =
                record_refusal!(refusal, "Store::resolve HEAD", store.resolve("HEAD"))?;
            let status = document_status(
                &mut store,
                &release,
                &anchor.path,
                &live,
                scan,
                #[cfg(test)]
                refusal.as_deref_mut(),
            )?;
            let rendered = (|| {
                text.literal("Release ")?;
                push_value(&mut text, release.tag_name())?;
                text.literal(" at ")?;
                push_commit(&mut text, &store, release.commit)?;
                text.literal(if release.is_annotated() {
                    " (tagger date "
                } else {
                    " (commit date "
                })?;
                push_value(&mut text, &date)?;
                text.literal(" UTC).\nPrevious tag ")?;
                push_value(&mut text, previous.tag_name())?;
                text.literal(" at ")?;
                push_commit(&mut text, &store, previous.commit)?;
                if request.previous.is_none() {
                    text.literal(" (inferred)")?;
                }
                text.literal(" is an ancestor.\nTagged range: ")?;
                push_count(&mut text, range.commits.len())?;
                text.literal(".\n")?;
                head_relation(&mut text, &mut store, &release, &selected_head)?;
                text.literal("\n")?;
                let style = if wording.wiki {
                    CitationStyle::Wiki
                } else {
                    CitationStyle::Plain
                };
                text.push(&render_citation(
                    &anchor.path,
                    Some(LineAnchor {
                        first: line,
                        through: None,
                        outside: false,
                    }),
                    style,
                )?)?;
                text.literal(" ")?;
                text.literal(status)?;
                text.literal(".\nCommit IDs identify the changes for review. Verify feature state and artifact availability before claiming shipment.")?;
                append_commits(&mut text, &store, &range.commits, scan)
            })();
            record_refusal!(
                refusal,
                "render release fact",
                rendered.ok_or("wording, citation, or commit rendering refused")
            )?;
            head = Some(selected_head);
            status
        }
    };

    let same_root = record_refusal!(refusal, "Store::same_root", store.same_root(root))?;
    if !same_root {
        return record_refusal!(
            refusal,
            "Store::same_root",
            Err("root identity check returned false")
        );
    }
    let current_tags = record_refusal!(refusal, "Store::tags recheck", store.tags())?;
    if tags != current_tags {
        return record_refusal!(refusal, "Store::tags recheck", Err("tag catalog changed"));
    }
    if let Some(head) = &head {
        let current_head = record_refusal!(
            refusal,
            "Store::resolve HEAD recheck",
            store.resolve("HEAD")
        )?;
        if current_head.ne(head) {
            return record_refusal!(refusal, "Store::resolve HEAD recheck", Err("HEAD changed"));
        }
    }
    let key = framed_digest(
        b"airk.bearing.n12.evidence/1",
        &[
            &release.commit,
            release.tag_name().as_bytes(),
            &previous.commit,
            previous.tag_name().as_bytes(),
            head.as_ref().map_or(&[][..], |head| &head.commit),
            anchor.path.as_bytes(),
            &line.to_le_bytes(),
            status.as_bytes(),
            &[u8::from(request.previous.is_none())],
        ],
    );
    let verified = record_refusal!(
        refusal,
        "verify cited evidence",
        evidence
            .verify_cited(root)
            .ok_or("root or cited file verification refused")
    )?;
    let text = record_refusal!(
        refusal,
        "finish release fact",
        text.finish(verified)
            .ok_or("wording or citation verification refused")
    )?;
    record_refusal!(
        refusal,
        "charge rendered fact bytes",
        scan.charge_bytes(text.text().len())
    )?;
    Some(Fact { key, text })
}

#[cfg(test)]
mod tests;
