// SPDX-License-Identifier: Apache-2.0
//! Bearing C10. Prove a recorded reversal still applies to the source that was read.

use super::{
    RESOLUTION,
    recognizers::normalized,
    store::{self, Id, Store},
};
use crate::service_runtime::agent_hooks::{
    Context, HookReason, HookReply, Wording, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits},
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
    text::{OperandKind, TextFormat, structural_spans},
};
use airk_core::{
    agent_assist::{
        hook::{Observation, line_sha256},
        secret_marker,
        session::{SessionKey, Sessions, TaskId, TaskKind, TaskPayload, Ticket},
        valid_history_path,
    },
    identity::framed_digest,
};
use std::{
    collections::BTreeSet,
    ops::RangeInclusive,
    path::{Path, PathBuf},
};
use tokio::time::Instant;

const MAX_WALK: usize = 1024;
const MAX_LATER: usize = 8;
const MAX_REASON_LINES: usize = 6;
const MAX_PREREQUISITES: usize = 4;
const MAX_FILE_BYTES: usize = 64 * 1024;
const MAX_HUNK_LINES: usize = 32;
const MAX_COMMIT_LINES: usize = 8192;
const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: 64 * 1024,
    bytes: 2 * 1024 * 1024,
};
const READ_LIMITS: ReadLimits = ReadLimits {
    files: 1 + MAX_PREREQUISITES,
    file_bytes: MAX_FILE_BYTES as u64,
    total_bytes: (MAX_FILE_BYTES * (1 + MAX_PREREQUISITES)) as u64,
};

fn request_for<'a>(
    enabled: bool,
    sessions: &'a Sessions,
    key: &SessionKey,
    root: &str,
    ticket: &Ticket,
) -> Option<(TaskId, &'a str)> {
    if !enabled || sessions.ticket(key).as_ref() != Some(ticket) {
        return None;
    }
    let slot = sessions.task_slot(key, TaskKind::RestoreReverted, root)?;
    let TaskPayload::RestoreReverted(revision) = slot.payload else {
        return None;
    };
    Some((slot.id, revision))
}

fn eligible(observed: &Observation) -> bool {
    observed.valid()
        && !observed.line_sha256.is_empty()
        && valid_history_path(&observed.path)
        && observed.path.rsplit_once('.').is_some_and(|(_, ext)| {
            [
                "rs", "py", "go", "java", "cs", "ts", "tsx", "js", "jsx", "c", "cc", "cpp", "h",
                "hpp", "rb", "swift", "kt",
            ]
            .contains(&ext)
        })
}

pub(in crate::service_runtime::agent_hooks) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    observations: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let (id, request, gate) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let (id, request) = request_for(
            cx.s.fact_reverted_change,
            &hooks.sessions,
            cx.key,
            root,
            ticket,
        )?;
        (id, request.to_owned(), hooks.generated.clone())
    };
    let observation = observations.iter().find(|item| eligible(item))?.clone();
    let ordinary = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let until = deadline.min(Instant::now() + RESOLUTION + FALLBACK_RESERVE);
    let Ok(mut resolution) =
        Resolution::begin(&gate, format!("{:?}", cx.key), until, FALLBACK_RESERVE)
    else {
        return ordinary();
    };
    let root_path = PathBuf::from(root);
    let cutoff = resolution.deadline();
    let wording = cx.wording;
    let Ok(Some(fact)) = resolution
        .blocking(SCAN_LIMITS, move |scan| {
            prepare(&root_path, &request, &observation, scan, cutoff, wording)
        })
        .await
    else {
        return ordinary();
    };
    let fact_id = format!(
        "c10:{}",
        framed_digest(
            b"airk.bearing.c10/1",
            &[
                index.as_bytes(),
                fact.root().as_os_str().as_encoded_bytes(),
                fact.text().as_bytes()
            ]
        )
    );
    let reply = admit_after_read(cx, &fact_id, fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::RestoreReverted, root)
            .is_some_and(|slot| slot.id == id)
    });
    if reply.reason == HookReason::Late {
        ordinary()
    } else {
        Some(Ok(reply))
    }
}

fn blob(store: &mut Store<'_>, id: Id, path: &str, scan: &ScanBudget<'_>) -> Option<String> {
    let contents = store.observed_blob(id, path).ok()??;
    if contents.len() > MAX_FILE_BYTES {
        return None;
    }
    scan.charge_bytes(contents.len()).ok()?;
    normalized(&contents)
}

fn observed_lines(
    live: &str,
    item: &Observation,
    scan: &ScanBudget<'_>,
) -> Option<RangeInclusive<u64>> {
    let first = u64::from(item.first_line?);
    let last = u64::from(item.last_line?);
    let mut hashes = item.line_sha256.iter();
    for item in scan.iter(live.split('\n').enumerate().take(last as usize)) {
        let (offset, line) = item.ok()?;
        if offset + 1 < first as usize {
            continue;
        }
        if line_sha256(line) != *hashes.next()? {
            return None;
        }
    }
    hashes.next().is_none().then_some(first..=last)
}

struct Reversal {
    revision: Id,
    parent: Id,
    message: String,
    later: Vec<Id>,
}

enum Branch {
    Reversal(Reversal),
    NoReversal,
    Outside,
}

fn exact_pointer(message: &str, named: &str, scan: &ScanBudget<'_>) -> Option<bool> {
    scan.charge_matches(1).ok()?;
    let Some((_, body)) = message.split_once('\n') else {
        return Some(false);
    };
    let spans = structural_spans(body.as_bytes(), TextFormat::Markdown, scan).ok()?;
    let mut pointer = None;
    for item in scan.iter(spans.live) {
        let line = item.ok()?.text;
        let offset = line.as_ptr() as usize - body.as_ptr() as usize;
        if (offset != 0 && body.as_bytes()[offset - 1] != b'\n')
            || body
                .as_bytes()
                .get(offset + line.len())
                .is_some_and(|&byte| !matches!(byte, b'\r' | b'\n'))
        {
            continue;
        }
        let Some(hash) = line.strip_prefix("This reverts commit ") else {
            continue;
        };
        let Some(hash) = hash.strip_suffix('.') else {
            return Some(false);
        };
        if hash.len() != 40
            || !hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            || pointer.replace(hash).is_some()
        {
            return Some(false);
        }
    }
    Some(pointer.is_some_and(|hash| hash.eq_ignore_ascii_case(named)))
}

fn history(
    store: &mut Store<'_>,
    head: Id,
    named: Id,
    limit: usize,
    scan: &ScanBudget<'_>,
) -> Option<Branch> {
    let name = store::hex(named);
    let mut cursor = head;
    let mut walked = Vec::new();
    let mut reversal = None;
    for step in scan.iter(0..limit) {
        step.ok()?;
        if cursor == named {
            return Some(reversal.map_or(Branch::NoReversal, Branch::Reversal));
        }
        let (parent, message) = store.linear_revision(cursor).ok()?;
        scan.charge_bytes(message.len()).ok()?;
        if exact_pointer(&message, &name, scan)? {
            if reversal.is_some() {
                return None;
            }
            reversal = Some(Reversal {
                revision: cursor,
                parent: parent?,
                message,
                later: std::mem::take(&mut walked),
            });
        } else if reversal.is_none() {
            walked.push(cursor);
        }
        let Some(parent) = parent else {
            return Some(Branch::Outside);
        };
        cursor = parent;
    }
    None
}

fn present_at(lines: &[&str], wanted: &[&str], scan: &ScanBudget<'_>) -> Option<Option<usize>> {
    let mut position = None;
    for slice in scan.iter(lines.windows(wanted.len()).enumerate()) {
        let (at, slice) = slice.ok()?;
        scan.charge_matches(wanted.len()).ok()?;
        if slice == wanted && position.replace(at).is_some() {
            return None;
        }
    }
    Some(position)
}

fn checked_lines<'a>(text: &'a str, scan: &ScanBudget<'_>) -> Option<Vec<&'a str>> {
    let mut lines = Vec::new();
    for line in scan.iter(text.split_inclusive('\n')) {
        if lines.len() == MAX_COMMIT_LINES {
            return None;
        }
        lines.push(line.ok()?);
    }
    Some(lines)
}

fn retained_hunk(
    before: &str,
    after: &str,
    head: &str,
    scan: &ScanBudget<'_>,
) -> Option<RangeInclusive<u64>> {
    let before_lines = checked_lines(before, scan)?;
    let after_lines = checked_lines(after, scan)?;
    let head_lines = checked_lines(head, scan)?;
    let mut common_prefix = 0;
    for pair in scan.iter(before_lines.iter().zip(&after_lines)) {
        let (before, after) = pair.ok()?;
        if before != after {
            break;
        }
        common_prefix += 1;
    }
    let mut common_suffix = 0;
    for pair in scan.iter(
        before_lines[common_prefix..]
            .iter()
            .rev()
            .zip(after_lines[common_prefix..].iter().rev()),
    ) {
        let (before, after) = pair.ok()?;
        if before != after {
            break;
        }
        common_suffix += 1;
    }
    let old_end = before_lines.len() - common_suffix;
    let new_end = after_lines.len() - common_suffix;
    let old_core = &before_lines[common_prefix..old_end];
    let new_core = &after_lines[common_prefix..new_end];
    if old_core.len().max(new_core.len()) > MAX_HUNK_LINES
        || (old_core.is_empty() && new_core.is_empty())
    {
        return None;
    }
    if !new_core.is_empty() && present_at(&head_lines, new_core, scan)?.is_some() {
        return None;
    }
    if common_prefix > 0 && common_suffix > 0 {
        let marked = &before_lines[common_prefix - 1..=old_end];
        let start = present_at(&head_lines, marked, scan)?? as u64 + 1;
        return Some(start..=start + marked.len() as u64 - 1);
    }
    (head == before && !head_lines.is_empty()).then_some(1..=head_lines.len() as u64)
}

fn reason_tokens<'a>(message: &'a str, scan: &ScanBudget<'_>) -> Option<BTreeSet<&'a str>> {
    let (_, body) = message.split_once('\n')?;
    let spans = structural_spans(body.as_bytes(), TextFormat::Markdown, scan).ok()?;
    let mut tokens = BTreeSet::new();
    for operand in scan.iter(spans.operands) {
        let operand = operand.ok()?;
        let token = operand.text;
        if operand.kind != OperandKind::InlineCode
            || operand.line > MAX_REASON_LINES + 1
            || token.len() > 160
            || token.contains('\n')
            || secret_marker(token)
        {
            continue;
        }
        let mut valid = true;
        for part in scan.iter(token.split("::")) {
            if render_token(TokenKind::Value, part.ok()?).is_none() {
                valid = false;
                break;
            }
        }
        let kind = if valid_history_path(token) {
            TokenKind::Path
        } else {
            TokenKind::Identifier
        };
        if valid && render_token(kind, token).is_some() && !tokens.contains(token) {
            if tokens.len() == MAX_PREREQUISITES {
                return None;
            }
            tokens.insert(token);
        }
    }
    Some(tokens)
}

fn mentions(source: &str, token: &str, rust: bool, scan: &ScanBudget<'_>) -> Option<bool> {
    let bytes = source.as_bytes();
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80;
    for item in scan.iter(source.match_indices(token)) {
        let (at, name) = item.ok()?;
        let end = at.checked_add(name.len())?;
        if rust
            && token == "r"
            && bytes.get(end) == Some(&b'#')
            && bytes
                .get(end + 1)
                .is_some_and(|&byte| word(byte) && !byte.is_ascii_digit())
        {
            continue;
        }
        if (at == 0 || !word(bytes[at - 1])) && bytes.get(end).is_none_or(|&byte| !word(byte)) {
            return Some(true);
        }
    }
    Some(false)
}

fn identifier_present(
    source: &str,
    path: &str,
    token: &str,
    scan: &ScanBudget<'_>,
) -> Option<bool> {
    let format = match path.rsplit_once('.')?.1 {
        "rs" => TextFormat::Rust,
        "cs" => TextFormat::CSharp,
        "java" | "c" | "cc" | "cpp" | "h" | "hpp" => TextFormat::CFamily,
        _ => return Some(false),
    };
    let spans = structural_spans(source.as_bytes(), format, scan).ok()?;
    for span in scan.iter(spans.live) {
        if mentions(
            span.ok()?.text,
            token,
            matches!(format, TextFormat::Rust),
            scan,
        )? {
            return Some(true);
        }
    }
    Some(false)
}

fn commit(text: &mut FactText, store: &Store<'_>, id: Id) -> Option<()> {
    let proof = store.commit_proof(id)?;
    text.push(&render_token(TokenKind::GitCommit(proof), &store::hex(id))?)
}

fn later_edits(
    store: &mut Store<'_>,
    path: &str,
    head: &str,
    reversal: &Reversal,
    scan: &ScanBudget<'_>,
) -> Option<Vec<Id>> {
    let mut next = head.to_owned();
    let mut changed = Vec::new();
    let parents = reversal
        .later
        .iter()
        .skip(1)
        .copied()
        .chain([reversal.revision]);
    for item in scan.iter(reversal.later.iter().copied().zip(parents)) {
        let (revision, parent) = item.ok()?;
        let previous = blob(store, parent, path, scan)?;
        if previous != next {
            changed.push(revision);
        }
        next = previous;
    }
    Some(changed)
}

fn prerequisites(
    text: &mut FactText,
    evidence: &mut Evidence<'_>,
    store: &mut Store<'_>,
    source: (Id, &str, &str),
    message: &str,
    scan: &ScanBudget<'_>,
    style: CitationStyle,
) -> Option<()> {
    let (head, path, live) = source;
    for token in scan.iter(reason_tokens(message, scan)?) {
        let token = token.ok()?;
        if valid_history_path(token) {
            match store.observed_blob(head, token).ok()? {
                Some(committed) => {
                    let file = evidence.load(token).ok()??;
                    scan.charge_bytes(file.len().checked_add(committed.len())?)
                        .ok()?;
                    if normalized(&committed).as_deref() != Some(&file.replace("\r\n", "\n")) {
                        return None;
                    }
                    text.literal("\nPrerequisite path present at HEAD: ")?;
                    text.push(&render_citation(token, None, style)?)?;
                    text.literal(".")?;
                }
                None => text.literal("\nA named prerequisite path is absent at HEAD.")?,
            }
        } else {
            let present = identifier_present(live, path, token, scan)?;
            text.literal("\nPrerequisite identifier ")?;
            text.push(&render_token(TokenKind::Identifier, token)?)?;
            text.literal(if present {
                " appears in the checked HEAD source."
            } else {
                " has unknown state outside the checked HEAD source."
            })?;
        }
    }
    Some(())
}

fn prepare(
    root: &Path,
    request: &str,
    item: &Observation,
    scan: &ScanBudget<'_>,
    cutoff: Instant,
    wording: Wording,
) -> Option<VerifiedFact> {
    if !eligible(item) {
        return None;
    }
    render_token(TokenKind::Path, &item.path)?;
    let mut evidence = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    let mut store = Store::open_verified(root, scan.token().flag(), cutoff).ok()?;
    let head = store.resolve("HEAD").ok()?;
    let named = store.resolve(request).ok()?.commit;
    if !store::hex(named).eq_ignore_ascii_case(request) {
        return None;
    }
    let live = evidence.load(&item.path).ok()??.replace("\r\n", "\n");
    scan.charge_bytes(live.len()).ok()?;
    let span = observed_lines(&live, item, scan)?;
    if live != blob(&mut store, head.commit, &item.path, scan)? {
        return None;
    }
    let (parent, _) = store.linear_revision(named).ok()?;
    let older = blob(&mut store, parent?, &item.path, scan)?;
    let newer = blob(&mut store, named, &item.path, scan)?;
    if older == newer {
        return None;
    }
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Plain
    };
    let mut text = FactText::new(wording.max_bytes);
    match history(&mut store, head.commit, named, MAX_WALK, scan)? {
        Branch::NoReversal => return None,
        Branch::Outside => {
            text.literal("Commit ")?;
            commit(&mut text, &store, named)?;
            text.literal(" is not on this branch.")?;
        }
        Branch::Reversal(reversal) => {
            if blob(&mut store, reversal.parent, &item.path, scan)? != newer
                || blob(&mut store, reversal.revision, &item.path, scan)? != older
            {
                return None;
            }
            let hunk = retained_hunk(&older, &newer, &live, scan)?;
            if hunk.end() < span.start() || span.end() < hunk.start() {
                return None;
            }
            text.literal("Commit ")?;
            commit(&mut text, &store, named)?;
            text.literal(" was reverted by ")?;
            commit(&mut text, &store, reversal.revision)?;
            text.literal(". Both commits are ancestors of HEAD.\nReverted source hunk at ")?;
            text.push(&render_citation(
                &item.path,
                Some(LineAnchor {
                    first: *hunk.start(),
                    through: Some(*hunk.end()),
                    outside: false,
                }),
                style,
            )?)?;
            text.literal(".\nHistorical revert message at ")?;
            commit(&mut text, &store, reversal.revision)?;
            text.literal(".")?;
            prerequisites(
                &mut text,
                &mut evidence,
                &mut store,
                (head.commit, &item.path, &live),
                &reversal.message,
                scan,
                style,
            )?;
            let later = later_edits(&mut store, &item.path, &live, &reversal, scan)?;
            if !later.is_empty() {
                text.literal("\nLater same-file commits to keep separate from the reversal: ")?;
                for row in scan.iter(later.iter().take(MAX_LATER).enumerate()) {
                    let (at, &id) = row.ok()?;
                    if at > 0 {
                        text.literal(", ")?;
                    }
                    commit(&mut text, &store, id)?;
                }
                if later.len() > MAX_LATER {
                    text.literal(" (additional later edits omitted)")?;
                }
                text.literal(".")?;
            }
        }
    }
    if store.resolve("HEAD").ok()? != head || !store.same_root(root).ok()? {
        return None;
    }
    let verified = text.finish(evidence.verify_cited(root)?)?;
    scan.charge_bytes(verified.text().len()).ok()?;
    Some(verified)
}

#[cfg(test)]
mod tests;
