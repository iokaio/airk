// SPDX-License-Identifier: Apache-2.0
//! Recognize bounded handoff and receipt evidence. Rendering uses paths,
//! line numbers and typed results, with no excerpts from source documents.

use super::store;
use airk_core::agent_assist::hook::{Observation, line_sha256};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Comparison {
    Same,
    Different,
    Unknown,
}

impl Comparison {
    pub(super) fn label(self) -> &'static str {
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

pub(super) fn compare(source: &str, clean: bool, head: &str) -> Comparison {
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

pub(super) fn compare_json(text: &str, head: &str) -> Option<Comparison> {
    if text.len() > 4096 {
        return None;
    }
    let receipt = serde_json::from_str::<Receipt>(text).ok()?;
    Some(compare(&receipt.source_commit, receipt.clean, head))
}
