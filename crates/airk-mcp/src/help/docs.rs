// SPDX-License-Identifier: Apache-2.0
//! The help documents (`docs.md`): small documents, one question each, with a title and the words
//! people use for it (`docs/history/campaigns/arbiter/back-to-rust.md` step 5.3; contract `help/CONTRACT.md`).
//! `airk_help question=...` returns the documents that best match a plain-language question.
use super::Topic;
use airk_core::help_search::Guide;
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
    Ok(Doc {
        topic: Topic {
            id,
            title,
            text: body,
        },
        words,
        #[cfg(test)]
        action_title,
    })
}

/// The documents for a question, best first, each with its score; only those that match at all.
pub(super) fn search(question: &str) -> Vec<(&'static Doc, f64)> {
    static GUIDES: OnceLock<Vec<Guide<'static>>> = OnceLock::new();
    let docs = docs();
    let guides = GUIDES.get_or_init(|| {
        docs.iter()
            .map(|doc| Guide::new(doc.topic.id, doc.topic.title, &doc.words, doc.topic.text))
            .collect()
    });
    airk_core::help_search::rank(question, guides)
        .into_iter()
        .map(|(position, score)| (&docs[position], score))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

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

    /// A reply names the rule of each row, and Help explains that name.
    #[test]
    fn every_rule_of_a_map_leads_to_its_guide() {
        for rule in airk_core::change_map::RULES {
            let ranked = search(rule.id);
            assert_eq!(
                ranked.first().map(|(doc, _)| doc.topic.id),
                Some("map-rules"),
                "{}",
                rule.id
            );
        }
    }

    #[test]
    fn help_search_ranks_everyday_questions() {
        // Each expected guide explains the action or setting named in the question.
        for (question, expected) in [
            ("index a folder", "indexing"),
            ("my folder is too large to index", "folder-size"),
            (
                "choose what to leave out because of the size",
                "folder-size",
            ),
            ("why are my logs missing", "generated-files"),
            ("keep generated files in the index", "generated-files"),
            ("move an index to another drive", "index-move"),
            ("free disk space", "index-remove"),
            ("connect an agent", "agents"),
            ("stop the service", "service"),
            ("search several folders together", "groups"),
            ("exclude Markdown from a search", "search-hide-files"),
            ("ignore all pdf files", "ignore-files"),
            ("update to a new version", "upgrades"),
            ("uninstall AIRK", "uninstall-airk"),
            ("what does this change touch", "map-change"),
            ("old command names in my scripts", "moving-to-1-10"),
            ("why is this reference unchecked", "verify-outcomes"),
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
}
