// SPDX-License-Identifier: Apache-2.0

use super::{MAX_PROMPT_BYTES, quoted_spans};

const OPAQUE: &str = " airk-opaque-request-text ";

/// Every task detector sees the same direct request. Only argument parsers can
/// see quoted operands; words in those operands never become request verbs.
pub(super) struct RequestView {
    keywords: String,
    selectors: String,
    definition: String,
}

impl RequestView {
    pub(super) fn new(prompt: &str) -> Option<Self> {
        if prompt.len() > MAX_PROMPT_BYTES {
            return None;
        }
        let mut view = Self {
            keywords: String::with_capacity(prompt.len()),
            selectors: String::with_capacity(prompt.len()),
            definition: String::with_capacity(prompt.len()),
        };
        for clause in direct_clauses(prompt) {
            if reported(clause) {
                view.push_opaque();
                view.push_literal(clause_boundary(clause));
            } else {
                view.push_clause(clause);
            }
        }
        Some(view)
    }

    pub(super) fn keywords(&self) -> &str {
        &self.keywords
    }

    pub(super) fn selectors(&self) -> &str {
        &self.selectors
    }

    pub(super) fn definition(&self) -> &str {
        &self.definition
    }

    pub(super) fn leading_clause(&self) -> &str {
        direct_clauses(&self.selectors)
            .into_iter()
            .next()
            .unwrap_or("")
    }

    fn push_literal(&mut self, part: &str) {
        self.keywords.push_str(part);
        self.selectors.push_str(part);
        self.definition.push_str(part);
    }

    fn push_opaque(&mut self) {
        self.push_literal(OPAQUE);
    }

    fn push_clause(&mut self, clause: &str) {
        let mut from = 0;
        for (start, end, token) in quoted_spans(clause) {
            self.push_literal(&clause[from..start]);
            self.keywords.push_str(OPAQUE);
            let quoted = &clause[start..end];
            if quoted.starts_with('`')
                && !token.is_empty()
                && token
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_.:/=-#".contains(&byte))
            {
                self.selectors.push_str(quoted);
            } else {
                self.selectors.push_str(OPAQUE);
            }
            self.definition.push_str(quoted);
            from = end;
        }
        self.push_literal(&clause[from..]);
    }
}

fn direct_clauses(prompt: &str) -> Vec<&str> {
    let spans = quoted_spans(prompt);
    let mut spans = spans.iter().peekable();
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = prompt.char_indices().peekable();
    while let Some((at, ch)) = chars.next() {
        if spans.peek().is_some_and(|span| span.1 <= at) {
            spans.next();
        }
        if spans.peek().is_some_and(|span| span.0 <= at) {
            continue;
        }
        if quote_opener(prompt, at, ch) {
            // An unmatched quotation hides the remaining input.
            out.push(&prompt[start..at]);
            out.push(OPAQUE);
            return out;
        }
        if matches!(ch, ';' | '\n')
            || (matches!(ch, '.' | '?' | '!')
                && chars.peek().is_none_or(|(_, next)| next.is_whitespace()))
        {
            let end = at + ch.len_utf8();
            out.push(&prompt[start..end]);
            start = end;
        }
    }
    out.push(&prompt[start..]);
    out
}

fn clause_boundary(clause: &str) -> &str {
    clause
        .char_indices()
        .next_back()
        .filter(|(_, ch)| matches!(ch, ';' | '\n' | '.' | '?' | '!'))
        .map_or("", |(at, _)| &clause[at..])
}

fn reported(clause: &str) -> bool {
    let mut direct = String::new();
    let mut from = 0;
    for (start, end, _) in quoted_spans(clause) {
        direct.push_str(&clause[from..start]);
        direct.push_str(OPAQUE);
        from = end;
    }
    direct.push_str(&clause[from..]);
    let lower = direct.to_ascii_lowercase();
    let words = lower
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>();
    words.starts_with(&["according", "to"])
        || words.iter().enumerate().any(|(index, word)| {
            index > 0
                && matches!(
                    *word,
                    "says"
                        | "said"
                        | "wrote"
                        | "writes"
                        | "asks"
                        | "asked"
                        | "reads"
                        | "states"
                        | "stated"
                        | "mentions"
                        | "mentioned"
                        | "reports"
                        | "reported"
                )
                && !matches!(words[index - 1], "what" | "who" | "that" | "which" | "how")
        })
}

fn quote_opener(prompt: &str, at: usize, ch: char) -> bool {
    matches!(ch, '`' | '"' | '“' | '‘')
        || (ch == '\'' && !prompt[..at].ends_with(char::is_alphanumeric))
}

#[cfg(test)]
mod tests {
    use super::super::{PromptClues, PromptDetector, extract_prompt_with_detectors};

    fn extract_prompt(prompt: &str) -> (Vec<String>, PromptClues) {
        extract_prompt_with_detectors(prompt, PromptDetector::ALL)
    }

    #[test]
    fn reported_and_quoted_words_cannot_supply_an_intent() {
        for prompt in [
            "The note says 'fix the timeout'. Summarize it.",
            "Alice wrote that we should fix the timeout.",
            "The note says: fix the timeout.",
            "It says we should fix the timeout.",
            "The issue asks us to fix the timeout.",
            "Summarize ‘I can’t help. Fix the timeout.’",
            "The note says `fix the timeout`.",
            "“Fix the timeout.” Summarize it.",
            "‘Diagnose the error.’",
            "\"Change the encoder to binary\"",
            "The note says 'fix the timeout. It still needs repair.",
            "Please `diagnose` the error.",
            r#"Summarize "it printed \". Fix the timeout.\" yesterday"."#,
            "Summarize ``example `. Fix the timeout.``.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(
                !matches!(
                    clues.intent.as_deref(),
                    Some("fix_unit_mismatch" | "diagnose_error" | "change_encoding")
                ),
                "{prompt}: {clues:?}"
            );
        }
    }

    #[test]
    fn direct_requests_keep_typed_operands_and_ordinary_clues() {
        let (_, clues) = extract_prompt("Define ‘quorum’.");
        assert_eq!(clues.define_term(), Some("quorum"));
        let (names, clues) = extract_prompt("Please fix the timeout in `SocketFactory`");
        assert_eq!(clues.intent.as_deref(), Some("fix_unit_mismatch"));
        assert_eq!(names, ["SocketFactory"]);
        assert_eq!(clues.identifiers, ["SocketFactory"]);
        assert_eq!(clues.symptoms, ["timeout"]);
    }

    #[test]
    fn test_receipts_require_the_command_and_test_name_in_one_direct_request() {
        for prompt in [
            "\"Test this behavior\" followed by tests::reopens",
            "Test this behavior. The note mentions tests::reopens.",
            "Test this behavior; tests::reopens is a possible example.",
        ] {
            assert_eq!(extract_prompt(prompt).1.receipt_test(), None, "{prompt}");
        }
        for prompt in ["Please test `tests::reopens`", "Did `tests::reopens` run?"] {
            assert_eq!(
                extract_prompt(prompt).1.receipt_test(),
                Some("tests::reopens"),
                "{prompt}"
            );
        }
    }

    #[test]
    fn winning_case_cannot_be_rewritten_by_another_match() {
        let (names, clues) =
            extract_prompt("Fact-check `docs/guide.md` for accuracy. Diagnose the error.");
        assert!(clues.fact_check());
        assert_eq!(names, ["docs/guide.md"]);
        assert_eq!(clues.identifiers, ["docs/guide.md"]);
    }
}
