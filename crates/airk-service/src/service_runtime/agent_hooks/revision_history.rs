// SPDX-License-Identifier: Apache-2.0
//! Bearing N32. Resolve a named committed range on a checked read of the handoff
//! or its evidence, then reuse the shared turn and byte admission.

mod handoff;
mod readiness;
mod recognizers;
mod release_notes;
mod store;
mod tutorial;
mod upgrade;

pub(super) use upgrade::after_read as upgrade_after_read;

use super::budget::ScanBudget;
use super::{Context, HookReason, HookReply, admit_legacy_after_read, generated};
use airk_core::{
    agent_assist::{
        hook::Observation,
        session::{SessionKey, Sessions, Ticket},
    },
    identity::framed_digest,
};
pub(super) use handoff::after_read as handoff_after_read;
pub(super) use store::VerifiedCommitId;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::Instant;
pub(super) use tutorial::after_read as tutorial_after_read;

const RESOLUTION: Duration = Duration::from_millis(500);
const FALLBACK: Duration = Duration::from_millis(100);

pub(super) fn resolution_deadline(now: Instant, deadline: Instant) -> Option<Instant> {
    let cutoff = deadline.checked_sub(FALLBACK)?.min(now + RESOLUTION);
    (now < cutoff).then_some(cutoff)
}

pub(super) async fn release_notes_after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let (request, gate) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        (
            release_notes::request_for(
                cx.s.fact_release_notes,
                &hooks.sessions,
                cx.key,
                root,
                ticket,
            )?,
            hooks.generated.clone(),
        )
    };
    let anchor = returned
        .iter()
        .find(|item| release_notes::eligible(&item.path))?
        .clone();
    let cutoff = resolution_deadline(Instant::now(), deadline)?;
    let root_path = PathBuf::from(root);
    let resolve = request.clone();
    let max_bytes = cx.wording.max_bytes;
    let outcome = generated::run(&gate, format!("{:?}", cx.key), cutoff, move |cancel| {
        release_notes::prepare(&root_path, &resolve, &anchor, cancel, cutoff, max_bytes).ok()
    })
    .await;
    let generated::Run::Done(Some(fact)) = outcome else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let id = fact.id(index, root);
    let reply = admit_legacy_after_read(cx, &id, fact.text, cutoff, |sessions| {
        request.still_requested(sessions, cx.key, root)
    });
    let reply = if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    };
    Some(Ok(reply))
}

/// A22 history view for N1's bounded roster of index-nominated paths.
pub(super) struct ReviewRange<'a> {
    store: store::Store<'a>,
    base: store::Ref,
    head: store::Ref,
}

impl<'a> ReviewRange<'a> {
    pub(super) fn open(
        root: &Path,
        selectors: (&str, &str),
        cancel: &'a std::sync::atomic::AtomicBool,
        deadline: Instant,
    ) -> Option<Self> {
        let mut store = store::Store::open_verified(root, cancel, deadline).ok()?;
        let base = store.resolve(selectors.0).ok()?;
        let head = store.resolve(selectors.1).ok()?;
        if store.range(&base, &head).ok()?.commits.is_empty() {
            return None;
        }
        Some(Self { store, base, head })
    }

    pub(super) fn commits(&self) -> Option<[(VerifiedCommitId, String); 2]> {
        let proved = |id| Some((self.store.commit_proof(id)?, store::hex(id)));
        Some([proved(self.base.commit)?, proved(self.head.commit)?])
    }

    pub(super) fn blobs(&mut self, path: &str) -> Option<(Vec<u8>, Vec<u8>)> {
        Some((
            self.store.handoff_blob(self.base.commit, path).ok()??,
            self.store.handoff_blob(self.head.commit, path).ok()??,
        ))
    }

    pub(super) fn current(&mut self, root: &Path, selectors: (&str, &str)) -> bool {
        self.store.same_root(root) == Ok(true)
            && self.store.resolve(selectors.0).is_ok_and(|base| self.base == base)
            && self.store.resolve(selectors.1).is_ok_and(|head| self.head == head)
            && self.store.tick().is_ok()
    }
}

pub(super) async fn readiness_after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let (request, gate) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        (
            readiness::request_for(
                cx.s.fact_release_readiness,
                &hooks.sessions,
                cx.key,
                root,
                ticket,
            )?,
            hooks.generated.clone(),
        )
    };
    if !returned.iter().any(|item| readiness::eligible(&item.path)) {
        return None;
    }
    let observed = returned.to_vec();
    let cutoff = resolution_deadline(Instant::now(), deadline)?;
    let root_path = PathBuf::from(root);
    let resolve = request.clone();
    let generated::Run::Done(Some(fact)) =
        generated::run(&gate, format!("{:?}", cx.key), cutoff, move |cancel| {
            readiness::prepare(&root_path, &resolve, &observed, cancel, cutoff).ok()
        })
        .await
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let id = fact.id(index, root);
    let reply = admit_legacy_after_read(cx, &id, fact.text, cutoff, |sessions| {
        request.still_requested(sessions, cx.key, root)
    });
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}

/// Historical evidence for a declaration at a verified source revision.
pub(super) struct DeclarationRevision {
    pub(super) tag: Option<String>,
    pub(super) introduction: DeclarationIntroduction,
}

pub(super) enum DeclarationIntroduction {
    Present { tag: String, line: u32 },
    AbsentAtLatest(String),
    Unknown,
}

const DECLARATION_SOURCE_BYTES: usize = 192 * 1024;
const DECLARATION_TAG_PROBES: usize = 8;

fn stable_version(tag: &str) -> Option<[u32; 3]> {
    let mut parts = tag.strip_prefix(['v', 'V']).unwrap_or(tag).split('.');
    let mut version = [0; 3];
    for number in &mut version {
        let part = parts.next()?;
        if part.is_empty()
            || part.len() > 9
            || part.len() > 1 && part.starts_with('0')
            || !part.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        *number = part.parse().ok()?;
    }
    parts.next().is_none().then_some(version)
}

fn declaration_introduction(
    tags: &[(&str, [u32; 3])],
    selected: Option<(&str, u32)>,
    mut probe: impl FnMut(&str) -> Option<Option<u32>>,
) -> DeclarationIntroduction {
    use DeclarationIntroduction::{AbsentAtLatest, Present, Unknown};
    let mut remaining = DECLARATION_TAG_PROBES - usize::from(selected.is_some());
    let latest = if let Some((tag, line)) = selected {
        (tag, line)
    } else {
        let Some(&(tag, _)) = tags.last() else {
            return Unknown;
        };
        remaining -= 1;
        match probe(tag) {
            Some(Some(line)) => (tag, line),
            Some(None) => return AbsentAtLatest(tag.to_owned()),
            None => return Unknown,
        }
    };
    for &(tag, _) in tags {
        if tag == latest.0 {
            return Present {
                tag: tag.to_owned(),
                line: latest.1,
            };
        }
        if remaining == 0 {
            break;
        }
        remaining -= 1;
        match probe(tag) {
            Some(Some(line)) => {
                return Present {
                    tag: tag.to_owned(),
                    line,
                };
            }
            Some(None) => (),
            None => return Unknown,
        }
    }
    Unknown
}

pub(super) struct DeclarationRead<'a> {
    pub(super) root: &'a Path,
    pub(super) path: &'a str,
    pub(super) requested: Option<&'a str>,
    pub(super) source: &'a str,
}

/// Compare the rooted live declaration against HEAD or the requested release.
/// Both the source check and tag probes use the A22 single-path Git reader.
pub(super) fn declaration_history<T>(
    read: DeclarationRead<'_>,
    scan: &ScanBudget<'_>,
    cutoff: Instant,
    inspect: impl FnOnce(&str) -> Option<T>,
    declaration_line: impl Fn(&str, &T) -> Option<Option<u32>>,
) -> Option<(T, DeclarationRevision)> {
    let DeclarationRead {
        root,
        path,
        requested,
        source,
    } = read;
    let mut store = store::Store::open(root, scan.token().flag(), cutoff).ok()?;
    let tag_map = store.tags().ok()?;
    let head = store.resolve("HEAD").ok()?;
    let selected = match requested {
        Some(tag) => store.release_tag(tag, &tag_map).ok()?,
        None => head.clone(),
    };
    let original = store.handoff_blob(selected.commit, path).ok()??;
    scan.charge_bytes(original.len()).ok()?;
    if original.len() > DECLARATION_SOURCE_BYTES {
        return None;
    }
    let text = recognizers::normalized(source.as_bytes())?;
    if recognizers::normalized(&original)? != text {
        return None;
    }
    let facts = inspect(&text)?;

    let selected_version = requested
        .map(stable_version)
        .unwrap_or(Some([u32::MAX; 3]))?;
    let mut tags = Vec::new();
    for entry in scan.iter(tag_map.keys()) {
        let tag = entry.ok()?;
        if let Some(version) = stable_version(tag)
            && version <= selected_version
        {
            tags.push((tag.as_str(), version));
        }
    }
    tags.sort_by_key(|(_, version)| *version);
    let selected_line = match requested {
        Some(tag) => Some((tag, declaration_line(&text, &facts)??)),
        None => None,
    };
    let introduction = if tags.windows(2).any(|pair| pair[0].1 == pair[1].1) {
        DeclarationIntroduction::Unknown
    } else {
        declaration_introduction(&tags, selected_line, |tag| {
            let reference = store.release_tag(tag, &tag_map).ok()?;
            let blob = store.handoff_blob(reference.commit, path).ok()??;
            scan.charge_bytes(blob.len()).ok()?;
            if blob.len() > DECLARATION_SOURCE_BYTES {
                return None;
            }
            declaration_line(&recognizers::normalized(&blob)?, &facts)
        })
    };
    if !store.same_root(root).ok()?
        || store.resolve("HEAD").ok()? != head
        || store.tags().ok()? != tag_map
    {
        return None;
    }
    store.tick().ok()?;
    Some((
        facts,
        DeclarationRevision {
            tag: requested.map(str::to_owned),
            introduction,
        },
    ))
}

#[cfg(test)]
pub(super) mod tests;
