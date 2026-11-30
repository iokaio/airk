// SPDX-License-Identifier: Apache-2.0
//! Guard source text before admitting it to a bounded hook fact.

use super::{
    evidence::{VerifiedEvidence, valid_relative_path},
    revision_history::VerifiedCommitId,
};
use airk_core::agent_assist::secret_marker;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy)]
pub(super) enum TokenKind {
    Identifier,
    Path,
    Value,
    GitCommit(VerifiedCommitId),
    Role(&'static [&'static str]),
    Prose(&'static [&'static str]),
}

pub(super) struct Guarded<T> {
    content: T,
    citation: Option<String>,
}

impl<T: AsRef<str>> Guarded<T> {
    pub(super) fn text(&self) -> &str {
        self.content.as_ref()
    }
}

// High-entropy hex and base64-like runs can occur inside otherwise readable values.
fn opaque_value(text: &str) -> bool {
    text.split(|ch: char| !ch.is_ascii_hexdigit())
        .any(|run| high_entropy(run, 3.0))
        || text
            .split(|ch: char| !ch.is_ascii_alphanumeric() && !"+/-_".contains(ch))
            .any(|run| high_entropy(run, 4.0))
}

fn high_entropy(run: &str, threshold: f64) -> bool {
    if run.len() < 24 {
        return false;
    }

    let mut counts = [0_u8; 128];
    for byte in run.bytes() {
        counts[usize::from(byte)] += 1;
    }
    let total = run.len() as f64;
    let entropy: f64 = counts
        .into_iter()
        .filter(|&count| count > 0)
        .map(|count| {
            let frequency = f64::from(count) / total;
            -frequency * frequency.log2()
        })
        .sum();
    entropy >= threshold
}

fn token_shape(kind: TokenKind, text: &str) -> bool {
    match kind {
        TokenKind::Path => valid_relative_path(text),
        TokenKind::GitCommit(id) => id.matches(text),
        TokenKind::Identifier => text.replace("::", ".").split('.').all(|part| {
            part.starts_with(|ch: char| ch.is_ascii_alphabetic() || ch == '_')
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        }),
        TokenKind::Value => {
            text.bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-+%/#".contains(&byte))
                && !opaque_value(text)
        }
        TokenKind::Role(allowed) => {
            text.split_ascii_whitespace().count() <= 4 && token_shape(TokenKind::Prose(allowed), text)
        }
        TokenKind::Prose(allowed) => {
            allowed.contains(&text)
                && text.starts_with(|ch: char| ch.is_ascii_alphabetic())
                && text.split_ascii_whitespace().count() <= 12
                && text
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b" -_,.'()#".contains(&byte))
        }
    }
}

pub(super) fn render_token(kind: TokenKind, text: &str) -> Option<Guarded<&str>> {
    let cap = match kind {
        TokenKind::Path => 512,
        TokenKind::GitCommit(_) => 40,
        TokenKind::Identifier | TokenKind::Value => 160,
        TokenKind::Role(_) => 64,
        TokenKind::Prose(_) => 96,
    };
    (!text.is_empty()
        && text.len() <= cap
        && !text.chars().any(char::is_control)
        && !secret_marker(text)
        && token_shape(kind, text))
    .then(|| Guarded {
        content: text,
        citation: matches!(kind, TokenKind::Path).then(|| text.to_owned()),
    })
}

#[derive(Clone, Copy)]
pub(super) enum CitationStyle {
    Plain,
    Code,
    Wiki,
}

#[derive(Clone, Copy)]
pub(super) struct LineAnchor {
    pub(super) first: u64,
    pub(super) through: Option<u64>,
    /// Preserve cases that put the numeric anchor after the inline span.
    pub(super) outside: bool,
}

impl LineAnchor {
    fn suffix(self) -> Option<String> {
        if self.first == 0 {
            return None;
        }
        match self.through {
            Some(last) if last >= self.first => Some(format!(":{}-{last}", self.first)),
            Some(_) => None,
            None => Some(format!(":{}", self.first)),
        }
    }
}

fn code_span(text: &str) -> String {
    let longest = text.split(|ch| ch != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let pad = text.starts_with(['`', ' ']) || text.ends_with(['`', ' ']);
    if pad && text.bytes().any(|byte| byte != b' ') {
        format!("{fence} {text} {fence}")
    } else {
        format!("{fence}{text}{fence}")
    }
}

pub(super) fn render_citation(
    path: &str,
    anchor: Option<LineAnchor>,
    style: CitationStyle,
) -> Option<Guarded<String>> {
    let path = render_token(TokenKind::Path, path)?;
    let path = path.text();
    let suffix = match anchor {
        Some(anchor) => anchor.suffix()?,
        None => String::new(),
    };
    let unsafe_markup = path.contains(['[', ']', '|', '`', '\\']);
    let text = if matches!(style, CitationStyle::Wiki) && !unsafe_markup {
        format!("[[{path}]]{suffix}")
    } else if matches!(style, CitationStyle::Plain) && !unsafe_markup {
        format!("{path}{suffix}")
    } else if anchor.is_some_and(|anchor| anchor.outside) && !unsafe_markup {
        format!("{}{suffix}", code_span(path))
    } else {
        code_span(&format!("{path}{suffix}"))
    };
    Some(Guarded {
        content: text,
        citation: Some(path.to_owned()),
    })
}

/// The constructor is confined to FactText and consumes completed evidence verification.
pub(super) struct VerifiedFact {
    text: String,
    root: PathBuf,
}

impl VerifiedFact {
    pub(super) fn root(&self) -> &Path {
        &self.root
    }

    pub(super) fn text(&self) -> &str {
        &self.text
    }

    pub(super) fn into_text(self) -> String {
        self.text
    }
}

/// Pieces are compile-time literals, numeric values, or validated text.
pub(super) struct FactText {
    limit: usize,
    text: String,
    citations: BTreeSet<String>,
    failed: bool,
}

impl FactText {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            limit,
            text: String::new(),
            citations: BTreeSet::new(),
            failed: false,
        }
    }

    pub(super) fn remaining_bytes(&self) -> usize {
        self.limit.saturating_sub(self.text.len())
    }

    pub(super) fn literal(&mut self, text: &'static str) -> Option<()> {
        self.append(text)
    }

    pub(super) fn push<T: AsRef<str>>(&mut self, guarded: &Guarded<T>) -> Option<()> {
        self.append(guarded.text())?;
        if let Some(citation) = &guarded.citation {
            self.citations.insert(citation.clone());
        }
        Some(())
    }

    pub(super) fn finish(self, evidence: VerifiedEvidence) -> Option<VerifiedFact> {
        if self.failed
            || self.text.is_empty()
            || !self
                .citations
                .iter()
                .all(|path| evidence.contains_file(path))
        {
            return None;
        }
        Some(VerifiedFact {
            text: self.text,
            root: evidence.root().to_owned(),
        })
    }

    #[cfg(test)]
    pub(super) fn preview(self) -> String {
        self.text
    }

    fn append(&mut self, text: &str) -> Option<()> {
        if self.failed || text.len() > self.limit.saturating_sub(self.text.len()) {
            self.failed = true;
            return None;
        }
        self.text.push_str(text);
        Some(())
    }
}

#[cfg(test)]
mod tests;
