// SPDX-License-Identifier: Apache-2.0
//! The help documents (`docs.md`): small documents, one question each, with a title and the words
//! people use for it (`docs/history/campaigns/arbiter/back-to-rust.md` step 5.3; contract `help/CONTRACT.md`).
//! `airk_help question=...` returns the documents that best match a plain-language question.
use super::Topic;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

const SOURCE: &str = include_str!("docs.md");
// Current installed names. Update both here when the executable rename lands.
const EXECUTABLES: [(&str, &str); 2] = [("{{client}}", "airk"), ("{{service}}", "airksvc")];

fn rendered_source() -> &'static str {
    static RENDERED: OnceLock<String> = OnceLock::new();
    RENDERED.get_or_init(|| {
        EXECUTABLES
            .iter()
            .fold(SOURCE.to_owned(), |text, (token, name)| {
                text.replace(token, name)
            })
    })
}
/// The longest question accepted.
pub(super) const MAX_QUESTION_BYTES: usize = 500;

/// One parsed document.
pub(super) struct Doc {
    pub(super) topic: Topic,
    pub(super) words: Vec<&'static str>,
    #[cfg(test)]
    action_title: bool,
    title_terms: BTreeSet<String>,
    word_terms: BTreeSet<String>,
    body_terms: BTreeMap<String, usize>,
}

/// The documents, parsed once. A malformed document is skipped, never served half-read; the
/// `docs_are_well_formed` test keeps the file clean.
pub(super) fn docs() -> &'static [Doc] {
    static DOCS: OnceLock<Vec<Doc>> = OnceLock::new();
    DOCS.get_or_init(|| {
        parse(rendered_source())
            .into_iter()
            .filter_map(Result::ok)
            .collect()
    })
}

/// Every document of `source`, or why one is malformed.
pub(super) fn parse(source: &'static str) -> Vec<Result<Doc, String>> {
    let mut out = Vec::new();
    for block in source.split("\n## ").skip(1) {
        out.push(parse_one(block));
    }
    out
}

fn parse_one(block: &'static str) -> Result<Doc, String> {
    let (id, rest) = block.split_once('\n').ok_or("a document needs a body")?;
    let id = id.trim();
    if id.is_empty()
        || id.len() > 40
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(format!("bad id {id:?}"));
    }
    let rest = rest.trim_start_matches('\n');
    let (title_line, rest) = rest.split_once('\n').ok_or(format!("{id}: no title"))?;
    let (title, action_title) = title_line
        .strip_prefix("title:")
        .map(|title| (title.trim(), false))
        .or_else(|| {
            title_line
                .strip_prefix("action:")
                .map(|title| (title.trim(), true))
        })
        .ok_or(format!("{id}: no title line"))?;
    let (words_line, body) = rest.split_once('\n').ok_or(format!("{id}: no words"))?;
    let words: Vec<&'static str> = words_line
        .strip_prefix("words:")
        .ok_or(format!("{id}: no words line"))?
        .split(',')
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .collect();
    let body = body.trim();
    if title.is_empty() || words.is_empty() || body.is_empty() {
        return Err(format!("{id}: empty title, words or body"));
    }
    if action_title == title.ends_with('?') {
        return Err(format!(
            "{id}: use title: for a question or action: for an action"
        ));
    }
    let mut body_terms = BTreeMap::new();
    for term in terms(body) {
        *body_terms.entry(term).or_insert(0) += 1;
    }
    Ok(Doc {
        topic: Topic {
            id,
            title,
            text: body,
        },
        title_terms: terms(title).collect(),
        word_terms: words.iter().flat_map(|w| terms(w)).collect(),
        words,
        #[cfg(test)]
        action_title,
        body_terms,
    })
}

pub(super) const STOP: &[&str] = &[
    "a", "an", "the", "and", "or", "of", "to", "in", "on", "for", "is", "it", "be", "do", "does",
    "how", "what", "why", "when", "where", "which", "who", "can", "i", "my", "me", "we", "you",
    "your", "with", "this", "that", "are", "was", "not", "no", "from", "at", "by", "as", "if",
    "so", "there", "about", "airk", "get", "use", "using", "should", "would", "will", "into",
    "out", "up", "any",
];

/// Lower-case word stems, without the commonest words.
fn terms(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .filter(|w| !STOP.contains(&w.as_str()))
        .map(|w| stem(&w))
}

pub(super) const STEM_SUFFIXES: &[&str] = &["ing", "ed", "es", "s"];
pub(super) const MIN_STEM_BYTES: usize = 4;

fn stem(word: &str) -> String {
    for &suffix in STEM_SUFFIXES {
        if word.len() >= suffix.len() + MIN_STEM_BYTES
            && let Some(base) = word.strip_suffix(suffix)
        {
            return base.to_owned();
        }
    }
    word.to_owned()
}

/// The documents for a question, best first, each with its score; only those that match at all.
pub(super) fn search(question: &str) -> Vec<(&'static Doc, f64)> {
    let docs = docs();
    let question_terms: Vec<_> = terms(question).collect();
    let asked: BTreeSet<_> = question_terms.iter().collect();
    let n = docs.len().max(1) as f64;
    let term_weights: Vec<_> = asked
        .into_iter()
        .map(|term| {
            let df = docs
                .iter()
                .filter(|d| {
                    d.title_terms.contains(term)
                        || d.word_terms.contains(term)
                        || d.body_terms.contains_key(term)
                })
                .count()
                .max(1) as f64;
            (term, (1.0 + n / df).ln())
        })
        .collect();
    let mut scored: Vec<(&'static Doc, f64)> = docs
        .iter()
        .map(|doc| {
            let mut score = 0.0;
            for &(term, idf) in &term_weights {
                let mut weight = 0.0;
                if doc.title_terms.contains(term) {
                    weight += 4.0;
                }
                if doc.word_terms.contains(term) {
                    weight += 3.0;
                }
                weight += 0.5 * doc.body_terms.get(term).copied().unwrap_or(0).min(3) as f64;
                score += idf * weight;
            }
            // An authored alias for the whole question carries more intent than
            // scattered matches. Repeated aliases contribute only once.
            let phrase_score = doc
                .words
                .iter()
                .map(|phrase| terms(phrase).collect::<Vec<_>>())
                .filter(|phrase| !phrase.is_empty())
                .map(|phrase| {
                    if phrase == question_terms {
                        14
                    } else if phrase.len() > 1
                        && question_terms
                            .windows(phrase.len())
                            .any(|window| window == phrase)
                    {
                        4
                    } else {
                        0
                    }
                })
                .max()
                .unwrap_or(0);
            (doc, score + f64::from(phrase_score))
        })
        .filter(|(_, score)| *score > 0.0)
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.topic.id.cmp(b.0.topic.id)));
    scored
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_help_topics_fit_source_byte_limit() {
        let mut starts = SOURCE
            .match_indices("## ")
            .map(|(start, _)| start)
            .filter(|&start| start == 0 || SOURCE.as_bytes()[start - 1] == b'\n')
            .peekable();
        assert!(starts.peek().is_some(), "no authored Help topics");
        while let Some(start) = starts.next() {
            let end = starts.peek().copied().unwrap_or(SOURCE.len());
            let bytes = end - start;
            let heading = SOURCE[start..end].lines().next().unwrap();
            assert!(
                bytes <= 2_000,
                "{heading} is {bytes} bytes, above the 2,000-byte limit"
            );
        }
    }

    #[test]
    fn docs_are_well_formed_unique_and_small() {
        let source = rendered_source();
        assert!(!source.contains("{{client}}") && !source.contains("{{service}}"));
        let parsed = parse(source);
        let bad: Vec<_> = parsed.iter().filter_map(|r| r.as_ref().err()).collect();
        assert!(bad.is_empty(), "malformed help documents: {bad:?}");
        let mut ids = BTreeSet::new();
        for doc in docs() {
            assert!(
                ids.insert(doc.topic.id),
                "duplicate help document id {}",
                doc.topic.id
            );
            assert!(
                doc.topic.text.len() <= 2_000,
                "{} is {} bytes; split it",
                doc.topic.id,
                doc.topic.text.len()
            );
            assert_ne!(
                doc.action_title,
                doc.topic.title.ends_with('?'),
                "{}",
                doc.topic.id
            );
        }
        assert!(docs().len() >= 20, "only {} help documents", docs().len());
    }

    #[test]
    fn help_search_ranks_everyday_questions() {
        // Each expected guide explains the action or setting named in the question.
        for (question, expected) in [
            ("add an index", "index-folder"),
            ("How do I make a folder searchable?", "index-folder"),
            ("reindex", "index-rebuild"),
            ("connect an agent", "connect-agent"),
            ("why is scoring off", "model-enable"),
            ("stop the service", "service-start-stop"),
            ("records export", "workbench-transfer-records"),
            ("workspace trust", "workbench-workspace-trust"),
            ("screen context", "workbench-local-scoring"),
            ("set of indexes", "index-sets"),
            ("update AIRK", "upgrade-airk"),
            ("open terminal Workbench", "workbench-terminal-chat"),
            (
                "prepare and send an interactive terminal turn",
                "workbench-terminal-send",
            ),
            ("terminal Workbench recovery", "workbench-terminal-recovery"),
        ] {
            let ranked: Vec<_> = search(question)
                .iter()
                .take(3)
                .map(|(doc, _)| doc.topic.id)
                .collect();
            assert_eq!(
                ranked.first().copied(),
                Some(expected),
                "{question}: {ranked:?}"
            );
        }
    }

    #[test]
    fn stems_and_stop_words() {
        assert_eq!(
            terms("How do I install the hooks?").collect::<Vec<_>>(),
            ["install", "hook"]
        );
        assert_eq!(stem("indexing"), "index");
        assert_eq!(stem("runs"), "runs", "short words keep their ending");
    }
}
