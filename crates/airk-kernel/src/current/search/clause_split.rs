// SPDX-License-Identifier: Apache-2.0
//! Independent search clauses established by explicit textual boundaries.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum BreakKind {
    /// A line-start `1.`, `2)`, `-`, `*`, `(a)`, or `first|second|third|finally,`.
    Enum,
    /// A `?` followed by at least three more words.
    Question,
    /// `. `, `! ` or a newline before an uppercase letter, three words each side.
    Sentence,
    /// `, and also`, `; also`, ` and then `, ` as well as `.
    Join,
    /// ` and ` between two clauses that each start with an imperative.
    Verbs,
}

/// A proposed start of a new part, as a UTF-8 offset into the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Break {
    at: usize,
    kind: BreakKind,
}

const IMPERATIVES: [&str; 15] = [
    "explain", "update", "add", "fix", "find", "write", "describe", "document", "refactor", "test",
    "show", "list", "change", "remove", "rename",
];
const JOINS: [&str; 4] = [", and also ", "; also ", " and then ", " as well as "];
const ABBREVIATIONS: [&str; 10] = [
    "e.g", "i.e", "etc", "vs", "mr", "mrs", "dr", "fig", "no", "cf",
];
const ENUM_WORDS: [&str; 4] = ["first,", "second,", "third,", "finally,"];

fn words(text: &str) -> usize {
    text.split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .count()
}

fn skip_space(text: &str, mut at: usize) -> usize {
    while let Some(c) = text[at..].chars().next() {
        if !c.is_whitespace() {
            break;
        }
        at += c.len_utf8();
    }
    at
}

fn enumerator(line: &str) -> bool {
    let line = line.trim_start();
    let lower = line.to_ascii_lowercase();
    if ENUM_WORDS.iter().any(|word| lower.starts_with(word)) {
        return true;
    }
    let bytes = line.as_bytes();
    if matches!(bytes.first(), Some(b'-' | b'*')) && bytes.get(1) == Some(&b' ') {
        return true;
    }
    if let Some(rest) = line.strip_prefix('(') {
        let label: String = rest
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        return (1..=3).contains(&label.len()) && rest[label.len()..].starts_with(')');
    }
    let digits = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    (1..=2).contains(&digits)
        && matches!(bytes.get(digits), Some(b'.' | b')'))
        && bytes.get(digits + 1) == Some(&b' ')
}

/// Every proposed break, in offset order, one per offset.
fn breaks(question: &str) -> Vec<Break> {
    let mut found = Vec::new();
    // Enumerations at line starts.
    let mut offset = 0;
    for line in question.split_inclusive('\n') {
        let indent = line.len() - line.trim_start().len();
        if enumerator(line) && offset + indent > 0 {
            found.push(Break {
                at: offset + indent,
                kind: BreakKind::Enum,
            });
        }
        offset += line.len();
    }
    // Separate questions: after a `?`, and where a sentence ending in `?` starts.
    for (at, _) in question.match_indices('?') {
        let next = skip_space(question, at + 1);
        if next < question.len() && words(&question[next..]) >= 3 {
            found.push(Break {
                at: next,
                kind: BreakKind::Question,
            });
        }
        let start = question[..at]
            .rfind(['.', '?', '!', '\n'])
            .map_or(0, |end| skip_space(question, end + 1));
        if start > 0 && start < at && words(&question[..start]) >= 3 {
            found.push(Break {
                at: start,
                kind: BreakKind::Question,
            });
        }
    }
    // Sentences.
    for (at, mark) in question.char_indices() {
        if !matches!(mark, '.' | '!' | '\n') {
            continue;
        }
        let next = skip_space(question, at + mark.len_utf8());
        let Some(first) = question[next..].chars().next() else {
            continue;
        };
        let spaced = mark == '\n' || next > at + 1;
        let before = &question[..at];
        let last = before
            .rsplit(|c: char| c.is_whitespace())
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let abbreviation = mark == '.'
            && (ABBREVIATIONS.contains(&last.as_str())
                || last.len() == 1
                || last.chars().all(|c| c.is_ascii_digit()));
        if spaced
            && first.is_uppercase()
            && !abbreviation
            && words(before) >= 3
            && words(&question[next..]) >= 3
        {
            found.push(Break {
                at: next,
                kind: BreakKind::Sentence,
            });
        }
    }
    // Joins.
    let lower = question.to_ascii_lowercase();
    for join in JOINS {
        for (at, _) in lower.match_indices(join) {
            let next = at + join.len();
            if words(&question[..at]) >= 3 && words(&question[next..]) >= 2 {
                found.push(Break {
                    at: at + usize::from(join.starts_with([',', ';'])),
                    kind: BreakKind::Join,
                });
            }
        }
    }
    // Two imperative clauses joined by ` and `.
    for (at, _) in lower.match_indices(" and ") {
        let after = lower[at + 5..].split_whitespace().next().unwrap_or("");
        let clause_start = lower[..at]
            .rfind(['.', '?', '!', '\n', ';', ','])
            .map_or(0, |end| end + 1);
        let leading = lower[clause_start..at]
            .split_whitespace()
            .next()
            .unwrap_or("");
        if IMPERATIVES.contains(&after) && IMPERATIVES.contains(&leading) {
            found.push(Break {
                at: at + 1,
                kind: BreakKind::Verbs,
            });
        }
    }
    found.sort();
    // One offset may carry several kinds, so each class-only card can cut there.
    found.dedup();
    found.retain(|item| {
        item.at > 0 && item.at < question.len() && question.is_char_boundary(item.at)
    });
    found
}

/// The leading join words a part does not repeat.
const LEADING: [&str; 5] = ["and also ", "also ", "and then ", "as well as ", "and "];

/// A part's text: the trimmed slice of its range without a leading join.
fn part_span(question: &str, (start, end): (usize, usize)) -> (usize, usize) {
    let slice = &question[start..end];
    let mut from = start + (slice.len() - slice.trim_start().len());
    let rest = question[from..end].to_ascii_lowercase();
    if let Some(join) = LEADING.iter().find(|join| rest.starts_with(**join)) {
        from = skip_space(question, from + join.len()).min(end);
    }
    let to = from + question[from..end].trim_end().len();
    (from, to.max(from))
}

/// Independent clauses for a second text or vector lookup.
/// Require substantial text on either side of a confident boundary.
pub(super) fn independent_parts(question: &str) -> Vec<&str> {
    let cuts: Vec<_> = breaks(question)
        .into_iter()
        .filter(|cut| {
            matches!(
                cut.kind,
                BreakKind::Enum | BreakKind::Question | BreakKind::Verbs
            )
        })
        .map(|cut| cut.at)
        .take(2)
        .collect();
    if cuts.is_empty() {
        return Vec::new();
    }
    let mut parts: Vec<&str> = Vec::with_capacity(cuts.len() + 1);
    let mut start = 0;
    for end in cuts.into_iter().chain(std::iter::once(question.len())) {
        let (from, to) = part_span(question, (start, end));
        let part = &question[from..to];
        if words(part) < 3 || parts.iter().any(|prior| prior.eq_ignore_ascii_case(part)) {
            return Vec::new();
        }
        parts.push(part);
        start = end;
    }
    parts
}
