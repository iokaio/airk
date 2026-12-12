// SPDX-License-Identifier: Apache-2.0
//! Opt-in request cues and exact spellings. Existing detectors retain their own rules.
#![cfg_attr(not(test), expect(dead_code, reason = "Phase 6C adopts these helpers"))]

use super::{request::RequestView, sentences};

const OPAQUE: &str = "airk-opaque-request-text";

pub(super) fn normalize(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '‘' | '’' => '\'',
            '‐' | '‑' => '-',
            other => other.to_ascii_lowercase(),
        })
        .collect()
}

fn word_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '-' | '\'')
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|ch| !word_char(ch))
        .filter(|word| !word.is_empty())
}

pub(super) fn negated(word: &str) -> bool {
    matches!(
        word,
        "not" | "no" | "never" | "without" | "skip" | "avoid" | "dont"
    ) || word.ends_with("n't")
}

/// Match an opening imperative (optionally polite) and its first object phrase in one clause.
/// Verbs are individual words and object cues may be contiguous phrases. The first coordination,
/// modifier or opaque span ends the object phrase. Negation anywhere in the clause refuses it.
pub(super) fn has_request_cue(prompt: &str, verbs: &[&str], cues: &[&str]) -> bool {
    RequestView::new(prompt)
        .is_some_and(|view| has_request_cue_in_view(view.keywords(), verbs, cues))
}

/// Check an already classified request view without starting another detector pass.
pub(super) fn has_request_cue_in_view(keywords: &str, verbs: &[&str], cues: &[&str]) -> bool {
    let cues: Vec<_> = cues.iter().map(|cue| normalize(cue)).collect();
    match_request_cue(keywords, verbs, |_, object| {
        cues.iter().any(|cue| {
            let cue: Vec<_> = words(cue).collect();
            !cue.is_empty() && object.windows(cue.len()).any(|part| part == cue)
        })
    })
}

/// Apply a case's object grammar after the shared direct-request and negation checks.
pub(super) fn has_request_cue_matching(
    prompt: &str,
    verbs: &[&str],
    accept: impl Fn(&str, &[&str]) -> bool,
) -> bool {
    let Some(view) = RequestView::new(prompt) else {
        return false;
    };
    match_request_cue(view.keywords(), verbs, accept)
}

fn match_request_cue(
    keywords: &str,
    verbs: &[&str],
    accept: impl Fn(&str, &[&str]) -> bool,
) -> bool {
    let keywords = normalize(keywords);
    let verbs: Vec<_> = verbs.iter().map(|verb| normalize(verb)).collect();
    for clause in keywords.split(';').flat_map(sentences) {
        let tokens: Vec<_> = words(clause).collect();
        if tokens.iter().any(|word| negated(word)) {
            continue;
        }
        let mut opening = tokens.as_slice();
        opening = opening.strip_prefix(&["please"]).unwrap_or(opening);
        if let ["can" | "could" | "would", "you", rest @ ..]
        | ["i", "need" | "want", "you", "to", rest @ ..] = opening
        {
            opening = rest.strip_prefix(&["please"]).unwrap_or(rest);
        }
        let Some((&verb, _)) = opening.split_first() else {
            continue;
        };
        if !verbs.iter().any(|wanted| wanted == verb) {
            continue;
        }
        let verb_end = verb.as_ptr() as usize - clause.as_ptr() as usize + verb.len();
        let object = clause[verb_end..]
            .split([',', ':', '(', ')', '—', '–'])
            .next()
            .unwrap_or("");
        let object: Vec<_> = words(object)
            .take_while(|word| {
                !matches!(
                    *word,
                    OPAQUE
                        | "and"
                        | "or"
                        | "but"
                        | "then"
                        | "for"
                        | "in"
                        | "on"
                        | "about"
                        | "with"
                        | "from"
                        | "to"
                        | "by"
                        | "after"
                        | "before"
                        | "because"
                        | "if"
                )
            })
            .collect();
        if accept(verb, &object) {
            return true;
        }
    }
    false
}

// Treat unfamiliar non-ASCII punctuation as a possible identifier continuation. That fails
// closed for Unicode marks and for languages with broader identifier rules.
fn identifier_part(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || !ch.is_ascii() && !ch.is_whitespace()
}

fn identifier_spelling(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|ch| ch == '_' || ch.is_alphabetic())
        && chars.all(identifier_part)
}

fn adjacent_identifier(before: &str, after: &str) -> bool {
    before.chars().next_back().is_some_and(identifier_part)
        || after.chars().next().is_some_and(identifier_part)
}

/// Match a complete, case-sensitive identifier in caller-supplied live text.
pub(super) fn has_identifier(text: &str, identifier: &str) -> bool {
    identifier_spelling(identifier)
        && text
            .match_indices(identifier)
            .any(|(at, _)| !adjacent_identifier(&text[..at], &text[at + identifier.len()..]))
}

/// Match a complete, case-sensitive Rust-style path in caller-supplied live text.
/// Whitespace around separators is allowed. A parent path, member access or suffix is distinct.
/// Callers supply live text with literals and comments excluded.
pub(super) fn has_path(text: &str, path: &str) -> bool {
    let path = path.trim();
    let absolute = path.starts_with("::");
    let relative = path.strip_prefix("::").unwrap_or(path);
    let mut names = relative.split("::").map(str::trim);
    let Some(first) = names.next().filter(|name| identifier_spelling(name)) else {
        return false;
    };
    let remainder: Vec<_> = names.collect();
    if !remainder.iter().all(|name| identifier_spelling(name)) {
        return false;
    }

    let anchor = if absolute { "::" } else { first };
    text.match_indices(anchor).any(|(at, _)| {
        let before = &text[..at];
        let trimmed = before.trim_end();
        if trimmed.ends_with("::")
            || trimmed.ends_with('.')
            || (absolute && trimmed.chars().next_back().is_some_and(identifier_part))
        {
            return false;
        }
        let candidate = if absolute {
            text[at + 2..].trim_start()
        } else {
            &text[at..]
        };
        let Some(mut tail) = candidate.strip_prefix(first) else {
            return false;
        };
        if adjacent_identifier(before, tail) {
            return false;
        }
        for name in &remainder {
            let Some(after) = tail
                .trim_start()
                .strip_prefix("::")
                .and_then(|part| part.trim_start().strip_prefix(name))
                .filter(|after| !after.chars().next().is_some_and(identifier_part))
            else {
                return false;
            };
            tail = after;
        }
        let tail = tail.trim_start();
        !tail.starts_with("::") && !tail.starts_with('.')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cue_truth_table() {
        for (prompt, want) in [
            ("Review the QA matrix.", true),
            ("Please, review the QA matrix.", true),
            ("Can you please review the QA matrix?", true),
            ("Could you review the QA matrix named ‘release’?", true),
            ("Summarize the log; review the QA matrix.", true),
            ("Do not edit. Review the QA matrix.", true),
            ("Review the QA‑matrix.", true),
            ("Do you review the QA matrix?", false),
            ("Please don’t review the QA matrix.", false),
            ("Review the QA matrix but don’t edit it.", false),
            ("Review the QA matrix without changing it.", false),
            ("Review no QA matrix.", false),
            ("Never review the QA matrix.", false),
            ("Review the QA matrix and avoid editing it.", false),
            ("Review the QA matrix but skip the results.", false),
            ("The note says: review the QA matrix.", false),
            (
                "An issue reports that we should review the QA matrix.",
                false,
            ),
            ("“Review the QA matrix.”", false),
            ("Review the ‘QA matrix’.", false),
            ("Review logs; the QA matrix is archived.", false),
            ("Review the log and draft a QA matrix.", false),
            ("Review the log, draft a QA matrix.", false),
            ("Review the log for a QA matrix.", false),
            ("Review QA matrices.", false),
            ("Review tooling for a QA-matrix-like output.", false),
            ("Preview the QA matrix.", false),
            ("Review the log. A ‘QA matrix was pasted below.", false),
        ] {
            assert_eq!(
                has_request_cue(prompt, &["review"], &["qa matrix", "qa-matrix"]),
                want,
                "{prompt}"
            );
        }
    }

    #[test]
    fn token_and_path_truth_table() {
        for (text, token, want) in [
            ("VecMap::new()", "Vec", false),
            ("map_err()", "err", false),
            ("_Vec", "Vec", false),
            ("Vec\u{301}", "Vec", false),
            ("Vec::new()", "Vec", true),
            ("err()", "err", true),
            ("Err()", "err", false),
        ] {
            assert_eq!(has_identifier(text, token), want, "{text} / {token}");
        }
        for (text, path, want) in [
            ("x = std :: vec::Vec :: new()", "std::vec::Vec::new", true),
            ("x = ::std::vec::Vec::new()", "::std::vec::Vec::new", true),
            ("x = ::std::vec::Vec::new()", "std::vec::Vec::new", false),
            (
                "tenant :: std::vec::Vec::new()",
                "std::vec::Vec::new",
                false,
            ),
            (
                "tenant :: std::vec::Vec::new()",
                "::std::vec::Vec::new",
                false,
            ),
            ("tenant::Vec::new()", "Vec::new", false),
            ("Vec::new::deeper()", "Vec::new", false),
            ("VecMap::new()", "Vec::new", false),
            ("Vec::newline()", "Vec::new", false),
            ("map_err()", "err", false),
            ("value.err()", "err", false),
            ("err()", "err", true),
        ] {
            assert_eq!(has_path(text, path), want, "{text} / {path}");
        }
    }
}
