// SPDX-License-Identifier: Apache-2.0
//! Bearing N12. Report tagged history after an observed release-document read.

use super::{
    Observation, Path, SessionKey, Sessions, Ticket, framed_digest,
    recognizers::{normalized, read_anchor},
    store::{self, Error, Range, Ref, Store},
};
use airk_core::agent_assist::{secret_marker, valid_history_path};
use std::{fmt::Write, sync::atomic::AtomicBool};
use tokio::time::Instant;

const MAX_SUBJECTS: usize = 32;
const MAX_SUBJECT_BYTES: usize = 160;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Tags {
    pub(super) release: String,
    pub(super) previous: Option<String>,
}

impl Tags {
    pub(super) fn still_requested(
        &self,
        sessions: &Sessions,
        key: &SessionKey,
        root: &str,
    ) -> bool {
        sessions.release_notes(key, root) == Some((&self.release, self.previous.as_deref()))
    }
}

pub(super) fn request_for(
    enabled: bool,
    sessions: &Sessions,
    key: &SessionKey,
    root: &str,
    ticket: &Ticket,
) -> Option<Tags> {
    if !enabled || sessions.ticket(key).as_ref() != Some(ticket) {
        return None;
    }
    let (release, previous) = sessions.release_notes(key, root)?;
    Some(Tags {
        release: release.to_owned(),
        previous: previous.map(str::to_owned),
    })
}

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

pub(super) struct Fact {
    previous: store::Id,
    release: store::Id,
    pub(super) text: String,
}

impl Fact {
    pub(super) fn id(&self, index: &str, root: &str) -> String {
        format!(
            "n12:{}",
            framed_digest(
                b"airk.bearing.n12/1",
                &[
                    index.as_bytes(),
                    root.as_bytes(),
                    &self.previous,
                    &self.release,
                    self.text.as_bytes()
                ],
            )
        )
    }
}

fn document_status(
    store: &mut Store<'_>,
    release: &Ref,
    path: &str,
    live: &str,
) -> Result<&'static str, Error> {
    match store.handoff_blob(release.commit, path) {
        Ok(Some(blob)) => match normalized(&blob) {
            Some(at_tag) if at_tag == live => Ok("matches tag (same_normalized_text)"),
            Some(_) => Ok("differs from tag (blob_mismatch)"),
            None => Ok("unverified at tag (non_utf8_blob)"),
        },
        Ok(None) => Ok("absent at tag (missing_path)"),
        Err(Error::Late) => Err(Error::Late),
        Err(Error::Limit) => Ok("unverified at tag (object_limit)"),
        Err(_) => Ok("unverified at tag (invalid_blob)"),
    }
}

fn head_relation(store: &mut Store<'_>, release: &Ref, head: &Ref) -> Result<String, Error> {
    if release.commit == head.commit {
        return Ok("HEAD is at the release tag.".into());
    }
    let detail = match store.count_after(release, head) {
        Ok(count) => {
            let unit = if count == 1 { "commit" } else { "commits" };
            format!("HEAD is {count} {unit} after the tag.")
        }
        Err(Error::NonAncestor) => "HEAD does not descend from the tag (non_ancestor).".into(),
        Err(Error::Limit) => "HEAD distance is unverified (range_limit).".into(),
        Err(err) => return Err(err),
    };
    Ok(format!(
        "{detail} Changes after the tag are outside this release."
    ))
}

fn safe_subject(subject: &str) -> bool {
    subject.len() <= MAX_SUBJECT_BYTES
        && !secret_marker(subject)
        && !subject.chars().any(|ch| {
            ch.is_control()
                || matches!(ch, '<' | '>' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        && !subject
            .split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|token| token.len() >= 24 && token.bytes().any(|byte| byte.is_ascii_digit()))
}

fn append_subjects(
    store: &mut Store<'_>,
    ids: &[store::Id],
    text: &mut String,
    max_bytes: usize,
) -> Result<(), Error> {
    // Reserve room for the longest possible omission note before adding details.
    let footer_reserve = format!("\n{} subject entries omitted by bounds.", ids.len()).len();
    let mut shown = 0;
    for &id in ids.iter().take(MAX_SUBJECTS) {
        store.tick()?;
        let subject = store.subject(id)?;
        let detail = match subject.as_deref() {
            Some(subject) if safe_subject(subject) => format!("{subject:?}"),
            Some(_) => "(subject withheld)".into(),
            None => "(subject unavailable)".into(),
        };
        let short = store::hex(id);
        let line = format!("\n- {} {detail}", &short[..12]);
        let last = shown + 1 == ids.len();
        if text.len() + line.len() + if last { 0 } else { footer_reserve } > max_bytes {
            break;
        }
        text.push_str(&line);
        shown += 1;
    }
    if ids.len() > shown {
        let _ = write!(
            text,
            "\n{} subject entries omitted by bounds.",
            ids.len() - shown
        );
    }
    Ok(())
}

fn render(
    store: &mut Store<'_>,
    release: &Ref,
    previous: &Ref,
    anchor: &Observation,
    live: &str,
    inferred: bool,
    max_bytes: usize,
) -> Result<(String, Option<Ref>), Error> {
    let Range { commits, .. } = match store.range(previous, release) {
        Ok(range) => range,
        Err(Error::NonAncestor) => return Ok(("Release range: non_ancestor.".into(), None)),
        Err(err) => return Err(err),
    };
    let count = commits.len();
    let date = store.release_date(release)?;
    let head = store.resolve("HEAD")?;
    let relation = head_relation(store, release, &head)?;
    let line = anchor.first_line.ok_or(Error::IncompleteHistory)?;
    let status = document_status(store, release, &anchor.path, live)?;
    let inferred = if inferred { " (inferred)" } else { "" };
    let unit = if count == 1 { "commit" } else { "commits" };
    let mut text = format!(
        "Release {} at {} ({date} UTC).\nPrevious tag {} at {}{inferred} is an ancestor.\nTagged range: {count} {unit}.\n{relation}\n{}:{line} {status}.\nCommit subjects are history evidence. Verify feature state and artifact availability before claiming shipment.",
        release.tag_name(),
        store::hex(release.commit),
        previous.tag_name(),
        store::hex(previous.commit),
        anchor.path,
    );
    append_subjects(store, &commits, &mut text, max_bytes)?;
    Ok((text, Some(head)))
}

pub(super) fn prepare(
    root: &Path,
    request: &Tags,
    anchor: &Observation,
    cancel: &AtomicBool,
    deadline: Instant,
    max_bytes: usize,
) -> Result<Fact, Error> {
    if !eligible(&anchor.path) {
        return Err(Error::IncompleteHistory);
    }
    let mut store = Store::open(root, cancel, deadline)?;
    let live = read_anchor(&mut store, anchor).ok_or(Error::IncompleteHistory)?;
    let tags = store.tags()?;
    let release = store.release_tag(&request.release, &tags)?;
    let previous = match &request.previous {
        Some(tag) => store.release_tag(tag, &tags)?,
        None => store.previous_tag(&release, &tags)?,
    };
    let (text, head) = render(
        &mut store,
        &release,
        &previous,
        anchor,
        &live,
        request.previous.is_none(),
        max_bytes,
    )?;
    if text.len() > max_bytes
        || !store.same_root(root)?
        || read_anchor(&mut store, anchor).as_ref() != Some(&live)
        || tags != store.tags()?
    {
        return Err(Error::IncompleteHistory);
    }
    if let Some(head) = head
        && head != store.resolve("HEAD")?
    {
        return Err(Error::IncompleteHistory);
    }
    store.tick()?;
    Ok(Fact {
        previous: previous.commit,
        release: release.commit,
        text,
    })
}
