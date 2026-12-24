// SPDX-License-Identifier: Apache-2.0
//! Ranks the bundled Help guides for a plain-language question. The service's
//! Help tool and `airk help` use this one rule, and the browser receives its
//! word lists with the generated Help.
use std::collections::{BTreeMap, BTreeSet};

/// Common words that carry no meaning in a question.
pub const STOP: &[&str] = &[
    "a", "an", "the", "and", "or", "of", "to", "in", "on", "for", "is", "it", "be", "do", "does",
    "how", "what", "why", "when", "where", "which", "who", "can", "i", "my", "me", "we", "you",
    "your", "with", "this", "that", "are", "was", "not", "no", "from", "at", "by", "as", "if",
    "so", "there", "about", "airk", "get", "use", "using", "should", "would", "will", "into",
    "out", "up", "any",
];
pub const STEM_SUFFIXES: &[&str] = &["ing", "ed", "es", "s"];
pub const MIN_STEM_BYTES: usize = 4;

/// One guide, prepared for searching.
pub struct Guide<'a> {
    id: &'a str,
    title_terms: BTreeSet<String>,
    word_terms: BTreeSet<String>,
    phrases: Vec<Vec<String>>,
    body_terms: BTreeMap<String, usize>,
}

impl<'a> Guide<'a> {
    /// `words` are the author's phrases for the guide's subject.
    pub fn new(
        id: &'a str,
        title: &str,
        words: impl IntoIterator<Item: AsRef<str>>,
        text: &str,
    ) -> Self {
        let phrases: Vec<Vec<String>> = words
            .into_iter()
            .map(|phrase| terms(phrase.as_ref()).collect())
            .collect();
        let mut body_terms = BTreeMap::new();
        for term in terms(text) {
            *body_terms.entry(term).or_insert(0) += 1;
        }
        Self {
            id,
            title_terms: terms(title).collect(),
            word_terms: phrases.iter().flatten().cloned().collect(),
            phrases,
            body_terms,
        }
    }

    fn mentions(&self, term: &str) -> bool {
        self.title_terms.contains(term)
            || self.word_terms.contains(term)
            || self.body_terms.contains_key(term)
    }
}

/// Lower-case word stems, without the commonest words.
fn terms(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .filter(|w| !STOP.contains(&w.as_str()))
        .map(|w| stem(&w))
}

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

/// The positions in `guides` that match `question` at all, best first, each
/// with its score. Equal scores follow the guide IDs.
pub fn rank(question: &str, guides: &[Guide]) -> Vec<(usize, f64)> {
    let question_terms: Vec<_> = terms(question).collect();
    let asked: BTreeSet<_> = question_terms.iter().collect();
    let n = guides.len().max(1) as f64;
    let term_weights: Vec<_> = asked
        .into_iter()
        .map(|term| {
            let holders = guides.iter().filter(|guide| guide.mentions(term)).count();
            (term, (1.0 + n / holders.max(1) as f64).ln())
        })
        .collect();
    let mut scored: Vec<(usize, f64)> = guides
        .iter()
        .enumerate()
        .map(|(position, guide)| {
            let mut score = 0.0;
            for &(term, idf) in &term_weights {
                let mut weight = 0.0;
                if guide.title_terms.contains(term) {
                    weight += 4.0;
                }
                if guide.word_terms.contains(term) {
                    weight += 3.0;
                }
                weight += 0.5 * guide.body_terms.get(term).copied().unwrap_or(0).min(3) as f64;
                score += idf * weight;
            }
            // An authored alias for the whole question carries more intent than
            // scattered matches. Repeated aliases contribute only once.
            let phrase_score = guide
                .phrases
                .iter()
                .filter(|phrase| !phrase.is_empty())
                .map(|phrase| {
                    if *phrase == question_terms {
                        14
                    } else if phrase.len() > 1
                        && question_terms
                            .windows(phrase.len())
                            .any(|window| window == phrase.as_slice())
                    {
                        4
                    } else {
                        0
                    }
                })
                .max()
                .unwrap_or(0);
            (position, score + f64::from(phrase_score))
        })
        .filter(|(_, score)| *score > 0.0)
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then(guides[a.0].id.cmp(guides[b.0].id)));
    scored
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stems_and_stop_words() {
        assert_eq!(
            terms("How do I install the hooks?").collect::<Vec<_>>(),
            ["install", "hook"]
        );
        assert_eq!(stem("indexing"), "index");
        assert_eq!(stem("runs"), "runs", "short words keep their ending");
    }

    #[test]
    fn an_authored_phrase_leads_and_a_guide_without_a_match_is_left_out() {
        let none: [&str; 0] = [];
        let guides = [
            Guide::new("c", "Colors", none, "Nothing here."),
            Guide::new("b", "Files", none, "Hide files, or hide markdown files."),
            Guide::new("a", "Search", ["hide markdown files"], "Filters."),
        ];
        let ranked: Vec<_> = rank("hide markdown files", &guides)
            .into_iter()
            .map(|(position, _)| position)
            .collect();
        assert_eq!(ranked, [2, 1]);
        assert_eq!(rank("the and of", &guides), []);
    }
}
