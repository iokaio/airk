// SPDX-License-Identifier: Apache-2.0
//! Recognize bounded handoff and receipt evidence. Rendering uses paths,
//! line numbers and typed results, with no excerpts from source documents.

use super::store;
use airk_core::agent_assist::{
    history_receipt_selector,
    hook::{Observation, line_sha256},
    valid_history_path,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

#[derive(Clone, Eq, PartialEq)]
pub(super) struct Request {
    pub(super) base: String,
    pub(super) head: String,
    pub(super) handoff: Option<String>,
    pub(super) receipts: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Comparison {
    Same,
    Different,
    Unknown,
}

impl Comparison {
    fn label(self) -> &'static str {
        match self {
            Self::Same => "same",
            Self::Different => "different",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    source_commit: String,
    clean: bool,
}

fn full_oid(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn compare(source: &str, clean: bool, head: &str) -> Comparison {
    if !full_oid(source) {
        Comparison::Unknown
    } else if !source.eq_ignore_ascii_case(head) {
        Comparison::Different
    } else if clean {
        Comparison::Same
    } else {
        Comparison::Unknown
    }
}

pub(super) fn normalized(data: &[u8]) -> Option<String> {
    Some(std::str::from_utf8(data).ok()?.replace("\r\n", "\n"))
}

fn digest(text: &str) -> [u8; 32] {
    Sha256::digest(text.as_bytes()).into()
}

fn inferred_handoff(path: &str) -> bool {
    valid_history_path(path)
        && path.ends_with(".md")
        && path.rsplit('/').next().is_some_and(|name| {
            name.split(['-', '_', '.'])
                .any(|part| part.eq_ignore_ascii_case("handoff"))
        })
}

pub(super) fn eligible(path: &str, request: &Request) -> bool {
    match &request.handoff {
        Some(handoff) => {
            handoff == path
                || request.receipts.iter().any(|name| {
                    history_receipt_selector(name).is_some_and(|(receipt, _)| receipt == path)
                })
                || (path.ends_with(".diff") && valid_history_path(path))
        }
        None => inferred_handoff(path),
    }
}

pub(super) fn read_anchor(store: &mut store::Store<'_>, anchor: &Observation) -> Option<String> {
    let text = normalized(&store.source(&anchor.path).ok()??)?;
    witnessed(&text, anchor).then_some(text)
}

fn witnessed(text: &str, anchor: &Observation) -> bool {
    let Some(first) = anchor.first_line else {
        return false;
    };
    let Some(skip) = first.checked_sub(1) else {
        return false;
    };
    let lines = text
        .split('\n')
        .skip(skip as usize)
        .take(anchor.line_sha256.len());
    !anchor.line_sha256.is_empty()
        && lines
            .zip(&anchor.line_sha256)
            .filter(|(line, hash)| line_sha256(line) == **hash)
            .count()
            == anchor.line_sha256.len()
}

fn pending_lines(text: &str, store: &store::Store<'_>) -> Option<Vec<usize>> {
    let mut fenced = None;
    let mut action = false;
    let mut pending = Vec::new();
    for (index, line) in text.lines().enumerate() {
        store.tick().ok()?;
        let trimmed = line.trim_start();
        let mark = trimmed.as_bytes().first().copied();
        if matches!(mark, Some(b'\x60' | b'~')) {
            let count = trimmed
                .as_bytes()
                .iter()
                .take_while(|b| Some(**b) == mark)
                .count();
            if count >= 3 {
                match fenced {
                    None => fenced = Some(mark),
                    Some(active)
                        if active == mark
                            && trimmed.as_bytes()[count..]
                                .iter()
                                .all(u8::is_ascii_whitespace) =>
                    {
                        fenced = None
                    }
                    _ => {}
                }
                continue;
            }
        }
        if fenced.is_some() {
            continue;
        }
        if let Some(heading) = trimmed
            .strip_prefix("## ")
            .or_else(|| trimmed.strip_prefix("### "))
        {
            let lower = heading.to_ascii_lowercase();
            action = [
                "next ",
                "next steps",
                "remaining ",
                "pending ",
                "resume ",
                "re-establish ",
                "run ",
            ]
            .iter()
            .any(|prefix| lower.starts_with(prefix));
            continue;
        }
        let ordered = trimmed.split_once(". ").is_some_and(|(number, body)| {
            !body.is_empty()
                && !number.is_empty()
                && number.len() < 4
                && number.bytes().all(|b| b.is_ascii_digit())
        });
        if trimmed.starts_with("- [ ] ") || (action && ordered) {
            pending.push(index + 1);
            action = false;
            if pending.len() == 4 {
                break;
            }
        }
    }
    (!pending.is_empty()).then_some(pending)
}

pub(super) fn read_receipt(
    store: &mut store::Store<'_>,
    name: &str,
    head: &str,
) -> ReceiptEvidence {
    let result = (|| {
        let (path, line) = history_receipt_selector(name)?;
        let bytes = store.source(path).ok()??;
        let text = normalized(&bytes)?;
        let comparison = if path.ends_with(".json") && bytes.len() <= 4096 {
            serde_json::from_str::<Receipt>(&text)
                .ok()
                .map(|r| compare(&r.source_commit, r.clean, head))
        } else if let Some(number) = line {
            // A Markdown citation can establish an explicitly declared source
            // at the requested line, but supplies no clean-build witness.
            let mut lines = text.lines().skip(number.saturating_sub(2) as usize);
            let preceding = lines.next()?.to_ascii_lowercase();
            let oid = lines
                .next()?
                .trim()
                .strip_prefix('\x60')?
                .strip_suffix('\x60')?;
            (number > 1
                && ["built from ", "source commit ", "tested commit "]
                    .iter()
                    .any(|phrase| preceding.contains(phrase)))
            .then(|| compare(oid, false, head))
        } else {
            None
        };
        Some((comparison.unwrap_or(Comparison::Unknown), digest(&text)))
    })();
    ReceiptEvidence {
        name: name.to_owned(),
        comparison: result.map_or(Comparison::Unknown, |(state, _)| state),
        observed: result.map(|(_, stamp)| stamp),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verification {
    Verified,
    MissingBlob,
    DifferentBlob,
    TreeLimit,
    InvalidBlob,
}

impl Verification {
    fn label(self) -> &'static str {
        match self {
            Self::Verified => "verified at head",
            Self::MissingBlob => "unverified at head (missing_blob)",
            Self::DifferentBlob => "unverified at head (different_blob)",
            Self::TreeLimit => "unverified at head (tree_limit)",
            Self::InvalidBlob => "unverified at head (invalid_blob)",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct ReceiptEvidence {
    name: String,
    pub(super) comparison: Comparison,
    observed: Option<[u8; 32]>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Evidence {
    observation: [u8; 32],
    handoff: String,
    handoff_digest: [u8; 32],
    pending: Vec<usize>,
    verification: Verification,
    receipts: Vec<ReceiptEvidence>,
}

impl Evidence {
    pub(super) fn render(&self, range: &store::Range) -> String {
        let base = store::hex(range.base);
        let head = store::hex(range.head);
        let count = range.commits.len();
        let unit = if count == 1 { "commit" } else { "commits" };
        let mut result = format!(
            "Committed range: {base}..{head} ({count} {unit}). Dirty and untracked changes are outside this range."
        );
        if range.commits.len() > 1 {
            result.push_str("\nCommit IDs:");
            for id in &range.commits {
                result.push(' ');
                result.push_str(&store::hex(*id));
            }
        }
        for receipt in &self.receipts {
            let Some((path, line)) = history_receipt_selector(&receipt.name) else {
                continue;
            };
            let _ = write!(result, "\n- Receipt {path}");
            if let Some(line) = line {
                let _ = write!(result, ":{line}");
            }
            let _ = write!(result, " — {}", receipt.comparison.label());
        }
        let _ = write!(result, "\n- Pending steps ({}):", self.verification.label());
        for line in &self.pending {
            let _ = write!(result, " {}:{line}", self.handoff);
        }
        result
    }
}

pub(super) fn evidence(
    store: &mut store::Store<'_>,
    request: &Request,
    range: &store::Range,
    anchor: &Observation,
) -> Option<Evidence> {
    if !eligible(&anchor.path, request) {
        return None;
    }
    let handoff = request.handoff.as_deref().unwrap_or(&anchor.path);
    let anchor_text = read_anchor(store, anchor)?;
    let head = store::hex(range.head);
    if anchor.path.ends_with(".diff") {
        let base = format!("base {}", store::hex(range.base));
        let head_line = format!("head {head}");
        let mut lines = anchor_text.lines();
        if lines.next() != Some(base.as_str())
            || lines.next() != Some(head_line.as_str())
            || !lines
                .next()
                .is_some_and(|line| line.starts_with("diff --git "))
        {
            return None;
        }
    }
    let handoff_text = if anchor.path == handoff {
        anchor_text.clone()
    } else {
        normalized(&store.source(handoff).ok()??)?
    };
    let pending = pending_lines(&handoff_text, store)?;
    let verification = match store.handoff_blob(range.head, handoff) {
        Ok(Some(blob)) if normalized(&blob).as_ref() == Some(&handoff_text) => {
            Verification::Verified
        }
        Ok(Some(_)) => Verification::DifferentBlob,
        Ok(None) => Verification::MissingBlob,
        Err(store::Error::Late) => return None,
        Err(store::Error::Limit) => Verification::TreeLimit,
        Err(_) => Verification::InvalidBlob,
    };
    let receipts = request
        .receipts
        .iter()
        .map(|receipt| read_receipt(store, receipt, &head))
        .collect();
    Some(Evidence {
        observation: digest(&anchor_text),
        handoff: handoff.to_owned(),
        handoff_digest: digest(&handoff_text),
        pending,
        verification,
        receipts,
    })
}
