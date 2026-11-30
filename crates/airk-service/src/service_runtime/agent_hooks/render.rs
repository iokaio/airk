// SPDX-License-Identifier: Apache-2.0
//! Guard source text before admitting it to a bounded hook fact.

use super::{
    evidence::{VerifiedEvidence, VerifiedInvocationRoot, valid_relative_path},
    revision_history::VerifiedCommitId,
    search::CompleteSearch,
};
use airk_core::agent_assist::secret_marker;
use std::{
    collections::BTreeSet,
    fs::File,
    ops::Range,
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
            text.split_ascii_whitespace().count() <= 4
                && token_shape(TokenKind::Prose(allowed), text)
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

/// A citation-free A21 receipt. It cannot be admitted as a verified file fact.
pub(super) struct VerifiedInvocationFact(String);

impl VerifiedInvocationFact {
    pub(super) fn text(&self) -> &str {
        &self.0
    }

    pub(super) fn into_text(self) -> String {
        self.0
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

    pub(super) fn finish_invocation(
        self,
        _verified: VerifiedInvocationRoot,
    ) -> Option<VerifiedInvocationFact> {
        if self.failed || self.text.is_empty() || !self.citations.is_empty() {
            return None;
        }
        Some(VerifiedInvocationFact(self.text))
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

#[derive(Clone, Copy)]
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
pub(super) enum AbsenceClaim {
    NotFound,
    NoResults,
    Unmeasured,
    NoIndependentSource,
    NoMatchingTestName,
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
enum ProtectionKind<'f> {
    Redacted,
    Masked,
    Protected(&'f File),
    Skipped,
}

/// Proof of a specific suppression or an owner-private file handle.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
pub(super) struct ProtectionProof<'f>(ProtectionKind<'f>);

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
impl ProtectionProof<'static> {
    pub(super) fn redacted(original: &str, rendered: &str) -> Option<Self> {
        (!original.is_empty() && original != rendered && rendered == "[redacted]")
            .then_some(Self(ProtectionKind::Redacted))
    }

    pub(super) fn masked(original: &str, rendered: &str) -> Option<Self> {
        (!original.is_empty() && original != rendered && rendered == "***")
            .then_some(Self(ProtectionKind::Masked))
    }

    pub(super) fn skipped(kind: TokenKind, original: &str) -> Option<Self> {
        render_token(kind, original)
            .is_none()
            .then_some(Self(ProtectionKind::Skipped))
    }
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
impl<'f> ProtectionProof<'f> {
    pub(super) fn owner_private(file: &'f File) -> Option<Self> {
        airk_ipc::endpoint::require_private_metadata_handle(file).ok()?;
        Some(Self(ProtectionKind::Protected(file)))
    }
}

#[derive(Clone, Copy)]
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
pub(super) enum EquivalenceDimension {
    Period,
    Unit,
    Scope,
    Precision,
}

/// An exact match between two guarded, normalized operands in the specified dimension.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
pub(super) struct EquivalenceProof(EquivalenceDimension);

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
impl EquivalenceProof {
    pub(super) fn compare<L: AsRef<str>, R: AsRef<str>>(
        dimension: EquivalenceDimension,
        left: &Guarded<L>,
        right: &Guarded<R>,
    ) -> Option<Self> {
        (left.text() == right.text()).then_some(Self(dimension))
    }
}

/// Proof-gated output for new and migrated cases. Only a finished fact can leave the builder.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
pub(super) struct ClaimText {
    inner: FactText,
    proved: Vec<Range<usize>>,
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
impl ClaimText {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            inner: FactText::new(limit),
            proved: Vec::new(),
        }
    }

    pub(super) fn remaining_bytes(&self) -> usize {
        self.inner.remaining_bytes()
    }

    pub(super) fn literal(&mut self, text: &'static str) -> Option<()> {
        self.inner.literal(text)
    }

    pub(super) fn push<T: AsRef<str>>(&mut self, token: &Guarded<T>) -> Option<()> {
        self.inner.push(token)
    }

    pub(super) fn absence(
        &mut self,
        claim: AbsenceClaim,
        _proof: &CompleteSearch<'_>,
    ) -> Option<()> {
        // The case owns the predicate and uses its scoped reply as the proof.
        self.claim(match claim {
            AbsenceClaim::NotFound => "not found in the completed search",
            AbsenceClaim::NoResults => "no matching result found in the completed search",
            AbsenceClaim::Unmeasured => "unmeasured in the checked evidence",
            AbsenceClaim::NoMatchingTestName => "no inspected test is named for both",
            AbsenceClaim::NoIndependentSource => {
                "no independent source found in the completed search"
            }
        })
    }

    pub(super) fn protection(&mut self, proof: &ProtectionProof<'_>) -> Option<()> {
        self.claim(match proof.0 {
            ProtectionKind::Redacted => "redacted",
            ProtectionKind::Masked => "masked",
            ProtectionKind::Protected(file) => {
                if airk_ipc::endpoint::require_private_metadata_handle(file).is_err() {
                    self.inner.failed = true;
                    return None;
                }
                "protected by owner-private file permissions"
            }
            ProtectionKind::Skipped => "skipped by the token guard",
        })
    }

    pub(super) fn equivalence(&mut self, proof: &EquivalenceProof) -> Option<()> {
        self.claim(match proof.0 {
            EquivalenceDimension::Period => "same period",
            EquivalenceDimension::Unit => "same unit",
            EquivalenceDimension::Scope => "same scope",
            EquivalenceDimension::Precision => "same precision",
        })
    }

    pub(super) fn finish(self, evidence: VerifiedEvidence) -> Option<VerifiedFact> {
        if has_unproved_claim(&self.inner.text, &self.proved) {
            return None;
        }
        self.inner.finish(evidence)
    }

    fn claim(&mut self, text: &'static str) -> Option<()> {
        let start = self.inner.text.len();
        self.inner.literal(text)?;
        self.proved.push(start..self.inner.text.len());
        Some(())
    }
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
fn has_unproved_claim(text: &str, proved: &[Range<usize>]) -> bool {
    let mut previous: (&str, usize) = ("", 0);
    let mut earlier: (&str, usize) = ("", 0);
    let mut last_no = None;
    for word in text
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        let start = word.as_ptr().addr() - text.as_ptr().addr();
        let end = start + word.len();
        let is = |expected: &str| word.eq_ignore_ascii_case(expected);
        let single = ["redacted", "masked", "protected", "skipped", "unmeasured"]
            .into_iter()
            .any(is);
        let equivalence = previous.0.eq_ignore_ascii_case("same")
            && [
                "period",
                "periods",
                "unit",
                "units",
                "scope",
                "scopes",
                "precision",
            ]
            .into_iter()
            .any(is);
        let independent = earlier.0.eq_ignore_ascii_case("no")
            && previous.0.eq_ignore_ascii_case("independent")
            && (is("source") || is("sources"));
        let not_found = is("found") && previous.0.eq_ignore_ascii_case("not");
        let no_result = previous.0.eq_ignore_ascii_case("no")
            && ["result", "results", "match", "matches"]
                .into_iter()
                .any(is);
        let no_matching_result = earlier.0.eq_ignore_ascii_case("no")
            && previous.0.eq_ignore_ascii_case("matching")
            && (is("result") || is("results"));
        let no_named_test = earlier.0.eq_ignore_ascii_case("no")
            && previous.0.eq_ignore_ascii_case("inspected")
            && is("test");
        let candidate_starts = [
            single.then_some(start),
            (equivalence || not_found || no_result).then_some(previous.1),
            (independent || no_matching_result || no_named_test).then_some(earlier.1),
            last_no.filter(|_| is("found")),
        ];
        if candidate_starts.into_iter().flatten().any(|begin| {
            let next = proved.partition_point(|span| span.start <= begin);
            next == 0 || proved[next - 1].end < end
        }) {
            return true;
        }
        if is("found") {
            last_no = None;
        } else if is("no") {
            last_no = Some(start);
        }
        earlier = previous;
        previous = (word, start);
    }
    false
}

#[cfg(test)]
mod tests;
