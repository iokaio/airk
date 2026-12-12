// SPDX-License-Identifier: Apache-2.0
//! Shared witness, Markdown and commit rendering rules for verified history.

use super::store;
use crate::service_runtime::agent_hooks::{
    budget::ScanBudget,
    evidence::Evidence,
    render::{FactText, TokenKind, render_token},
};
use airk_core::agent_assist::hook::{Observation, line_sha256};

pub(super) fn load_evidence(
    evidence: &mut Evidence<'_>,
    scan: &ScanBudget<'_>,
    path: &str,
) -> Option<String> {
    let text = evidence.load(path).ok()??;
    scan.charge_bytes(text.len()).ok()?;
    Some(text)
}

pub(super) fn witnessed(text: &str, anchor: &Observation, scan: &ScanBudget<'_>) -> Option<()> {
    let (first, last) = (anchor.first_line?, anchor.last_line?);
    if !anchor.valid() || anchor.line_sha256.is_empty() {
        return None;
    }
    let mut hashes = anchor.line_sha256.iter();
    for item in scan.iter(text.split('\n').enumerate().take(last as usize)) {
        let (index, line) = item.ok()?;
        if index + 1 >= first as usize && line_sha256(line) != *hashes.next()? {
            return None;
        }
    }
    hashes.next().is_none().then_some(())
}

#[derive(Default)]
pub(super) struct Markdown {
    fence: Option<(u8, usize)>,
    comment: bool,
}

impl Markdown {
    pub(super) fn visible<'a>(&mut self, line: &'a str) -> Option<Option<&'a str>> {
        let trimmed = line.trim_start_matches(' ');
        let indent = line.len() - trimmed.len();
        if self.comment {
            self.comment = !trimmed.contains("-->");
            return Some(None);
        }
        if let Some((fence, length)) = self.fence {
            let run = trimmed.bytes().take_while(|&byte| byte == fence).count();
            if indent <= 3 && run >= length && trimmed[run..].trim().is_empty() {
                self.fence = None;
            }
            return Some(None);
        }
        if indent > 3 || trimmed.starts_with(['\t', '>']) {
            return Some(None);
        }
        if let Some(mark @ (b'\x60' | b'~')) = trimmed.bytes().next() {
            let run = trimmed.bytes().take_while(|&byte| byte == mark).count();
            if run >= 3 {
                self.fence = Some((mark, run));
                return Some(None);
            }
        }
        if let Some((_, after_open)) = trimmed.split_once("<!--") {
            self.comment = !after_open.contains("-->");
            return Some(None);
        }
        // Other HTML can conceal headings across lines. Decline the document.
        (!trimmed.starts_with('<')).then_some((indent == 0).then(|| trimmed.trim_end()))
    }
}

pub(super) fn push_commit(
    text: &mut FactText,
    store: &store::Store<'_>,
    id: store::Id,
) -> Option<()> {
    let hex = store::hex(id);
    text.push(&render_token(
        TokenKind::GitCommit(store.commit_proof(id)?),
        &hex,
    )?)
}
