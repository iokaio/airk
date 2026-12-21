// SPDX-License-Identifier: Apache-2.0
//! How a name, a phrase or a requirement ID is written in ordinary text, and
//! the cells that a comment names literally.
use airk_core::change_map::member::CitedCells;

/// The words of a name in order, split as the lexical index splits them.
pub(super) fn words(name: &str) -> Vec<String> {
    tokens(name).into_iter().map(|(_, _, word)| word).collect()
}

/// Each word of a text with its byte range, in lower case.
fn tokens(text: &str) -> Vec<(usize, usize, String)> {
    let mut found = Vec::new();
    let mut open: Option<usize> = None;
    let mut before = None;
    let mut end = |open: &mut Option<usize>, at: usize| {
        if let Some(start) = open.take() {
            found.push((start, at, text[start..at].to_lowercase()));
        }
    };
    for (at, c) in text.char_indices() {
        if !c.is_alphanumeric() {
            end(&mut open, at);
        } else if c.is_uppercase() && before.is_some_and(char::is_lowercase) {
            end(&mut open, at);
            open = Some(at);
        } else if open.is_none() {
            open = Some(at);
        }
        before = Some(c);
    }
    end(&mut open, text.len());
    found
}

/// What the text is searched for.
pub(super) enum Term {
    /// The words of a name or a phrase.
    Words(Vec<String>),
    /// A requirement ID, compared as written.
    Id(String),
}

impl Term {
    pub(super) fn of(written: &str) -> Self {
        let id = !written.contains(char::is_whitespace)
            && written.contains(|c: char| c.is_ascii_digit())
            && written.contains(['-', '_', '.'])
            && !airk_core::change_map::names_symbol(written);
        if id {
            Self::Id(written.to_owned())
        } else {
            Self::Words(words(written))
        }
    }

    /// The text holds the term. A name of one word is an ordinary word, so it
    /// counts only where it is written as code.
    pub(super) fn occurs(&self, text: &str) -> bool {
        match self {
            Self::Id(id) => places(text, id).next().is_some(),
            Self::Words(words) if words.is_empty() => false,
            Self::Words(words) => {
                let tokens = tokens(text);
                tokens.windows(words.len()).any(|window| {
                    same(text, window, words)
                        && (words.len() > 1
                            || text[..window[0].0].ends_with('`')
                                && text[window[0].1..].starts_with(['`', '(']))
                })
            }
        }
    }

    /// The text begins with the term and says what it is: `term: text`,
    /// `term means text`, `term is defined as text`, a table row whose first
    /// cell is the term, or a requirement ID before its statement.
    pub(super) fn defined_by(&self, text: &str) -> bool {
        let text = text.trim();
        if let Some(row) = text.strip_prefix('|') {
            let mut cells = row.split('|').map(str::trim);
            return cells.next().is_some_and(|first| self.whole(first))
                && cells.next().is_some_and(says);
        }
        let text = text.trim_start_matches(|c: char| !c.is_alphanumeric());
        match self {
            Self::Id(id) => places(text, id).next() == Some(0) && says(&text[id.len()..]),
            Self::Words(words) => {
                let text = numbered(text);
                let tokens = tokens(text);
                if words.is_empty()
                    || tokens.len() < words.len()
                    || tokens[0].0 != 0
                    || !same(text, &tokens[..words.len()], words)
                {
                    return false;
                }
                let rest = text[tokens[words.len() - 1].1..]
                    .trim_start_matches(['*', '_', '`', ')', '"', ' ', '\t']);
                rest.strip_prefix(':').is_some_and(says)
                    || ["means ", "is defined as "]
                        .iter()
                        .any(|verb| rest.strip_prefix(verb).is_some_and(says))
            }
        }
    }

    /// The text is the term and nothing else.
    fn whole(&self, text: &str) -> bool {
        let text = text.trim_matches(|c: char| !c.is_alphanumeric());
        match self {
            Self::Id(id) => text == id,
            Self::Words(words) => {
                let tokens = tokens(text);
                !words.is_empty() && tokens.len() == words.len() && same(text, &tokens, words)
            }
        }
    }
}

/// `1.` or `2)` before the text of a list item.
fn numbered(text: &str) -> &str {
    let rest = text.trim_start_matches(|c: char| c.is_ascii_digit());
    match rest.strip_prefix(['.', ')']) {
        Some(item) if rest.len() < text.len() && item.starts_with(' ') => item.trim_start(),
        _ => text,
    }
}

fn says(text: &str) -> bool {
    text.contains(char::is_alphanumeric)
}

/// Consecutive tokens that are the words, with nothing but the marks of one
/// name between them.
fn same(text: &str, tokens: &[(usize, usize, String)], words: &[String]) -> bool {
    tokens
        .iter()
        .zip(words)
        .all(|(token, word)| token.2 == *word)
        && tokens.windows(2).all(|pair| {
            text[pair[0].1..pair[1].0]
                .chars()
                .all(|c| matches!(c, ' ' | '\t' | '_' | '-'))
        })
}

/// Where the ID is written with no other part of an ID beside it.
fn places<'a>(text: &'a str, id: &'a str) -> impl Iterator<Item = usize> + 'a {
    let part = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
    text.match_indices(id).filter_map(move |(at, _)| {
        let before = text[..at].chars().next_back();
        let mut after = text[at + id.len()..].chars();
        let next = after.next();
        let continues = match next {
            Some('.') => after.next().is_some_and(|c| c.is_ascii_digit()),
            next => next.is_some_and(part),
        };
        (!before.is_some_and(part) && !continues).then_some(at)
    })
}

/// Cells that one comment is read for.
const MAX_CITED_CELLS: usize = 16;

/// Every `folder/File.xlsx … Sheet!Cell` of a comment, given line by line, and
/// whether these are all. A cell belongs to the last workbook named before it
/// in the same block of lines. Each character is looked at once.
pub(super) fn cited_cells(lines: &[(usize, &str)]) -> (Vec<CitedCells>, bool) {
    let mut found = Vec::new();
    let mut open: Option<(String, usize)> = None;
    let mut before = None;
    for (number, line) in lines {
        // Code between two comments ends what the first one says.
        if before.is_some_and(|before| before + 1 < *number) {
            open = None;
        }
        before = Some(*number);
        let mut rest = *line;
        while let Some(at) = rest.find('!') {
            let (text, after) = (&rest[..at], &rest[at + 1..]);
            if let Some(file) = last_workbook(text) {
                open = Some((file, *number));
            }
            if let (Some((file, start)), Some(sheet), Some(cell)) =
                (&open, sheet(text), cell(after))
            {
                let cells = CitedCells {
                    file: file.clone(),
                    sheet: sheet.to_owned(),
                    cell,
                    start_line: *start,
                    end_line: *number,
                };
                let known = found.iter().any(|known: &CitedCells| {
                    (&known.file, &known.sheet, &known.cell)
                        == (&cells.file, &cells.sheet, &cells.cell)
                });
                if !known {
                    if found.len() == MAX_CITED_CELLS {
                        found.sort();
                        return (found, false);
                    }
                    found.push(cells);
                }
            }
            rest = after;
        }
        if let Some(file) = last_workbook(rest) {
            open = Some((file, *number));
        }
    }
    found.sort();
    (found, true)
}

/// The last workbook of a text, with the folders written before it. A path in
/// quotes is taken whole.
fn last_workbook(text: &str) -> Option<String> {
    let mut found = None;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if matches!(c, '"' | '\'' | '`')
            && let Some(end) = rest[1..].find(c)
            && workbook(rest[1..=end].trim())
        {
            found = Some(rest[1..=end].trim());
            rest = &rest[end + 2..];
            continue;
        }
        let ends = |c: char| {
            c.is_whitespace()
                || matches!(
                    c,
                    '[' | ']' | '(' | ')' | '<' | '>' | '"' | '\'' | '`' | ','
                )
        };
        if ends(c) {
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let word = &rest[..rest.find(ends).unwrap_or(rest.len())];
        let named = word.trim_end_matches(['.', ':', ';']);
        if workbook(named) {
            found = Some(named);
        }
        rest = &rest[word.len()..];
    }
    found.map(|file| file.replace('\\', "/"))
}

fn workbook(word: &str) -> bool {
    word.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.is_empty()
            && ["xlsx", "xlsm", "xls", "ods"]
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
    })
}

/// The sheet name that ends the text: `Payouts` or `'Pay outs'`.
fn sheet(before: &str) -> Option<&str> {
    let name = match before.strip_suffix('\'') {
        Some(quoted) => &quoted[quoted.rfind('\'')? + 1..],
        None => {
            let start = before
                .char_indices()
                .rev()
                .take_while(|(_, c)| c.is_alphanumeric() || *c == '_')
                .last()?
                .0;
            &before[start..]
        }
    };
    (!name.trim().is_empty()).then_some(name)
}

/// One cell at the start of the text, as `D18`.
fn cell(after: &str) -> Option<String> {
    let after = after.strip_prefix('$').unwrap_or(after);
    let letters = after
        .find(|c: char| !c.is_ascii_alphabetic())
        .filter(|count| (1..=3).contains(count))?;
    let rest = after[letters..]
        .strip_prefix('$')
        .unwrap_or(&after[letters..]);
    let digits = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    let row = &rest[..digits];
    let single = !rest[digits..].starts_with(|c: char| c.is_alphanumeric() || c == ':');
    (single && (1..=7).contains(&digits) && !row.starts_with('0'))
        .then(|| format!("{}{row}", after[..letters].to_ascii_uppercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_found_as_words_and_a_single_word_only_as_code() {
        let term = Term::of("settlement_date");
        for text in [
            "the Settlement date is late",
            "`settlement_date`",
            "settlementDate = 1",
            "a settlement-date",
        ] {
            assert!(term.occurs(text), "{text}");
        }
        for text in ["settlement. Date", "settlement or date", "settlement_dates"] {
            assert!(!term.occurs(text), "{text}");
        }
        let term = Term::of("total");
        assert!(term.occurs("call `total()` first") && term.occurs("`total`"));
        assert!(!term.occurs("the total is high"));
    }

    #[test]
    fn a_definition_begins_with_the_term_and_says_something() {
        let term = Term::of("settlement_date");
        for text in [
            "Settlement date: the date the bank posts the payout.",
            "- **Settlement date**: the date",
            "- **Settlement date:** the date",
            "2. Settlement date means the date",
            "`settlement_date` is defined as the date",
            "| Settlement date | the date |",
        ] {
            assert!(term.defined_by(text), "{text}");
        }
        for text in [
            "Settlement date:",
            "Settlement date",
            "The settlement date: late",
            "Settlement date column: text",
            "| Settlement date | |",
            "Settlement date meanses",
        ] {
            assert!(!term.defined_by(text), "{text}");
        }
        assert!(Term::of("total").defined_by("Total: the sum"));
    }

    #[test]
    fn a_requirement_is_one_whole_id() {
        let term = Term::of("REQ-12");
        assert!(term.defined_by("### REQ-12 The export is complete"));
        assert!(term.defined_by("[REQ-12] The export is complete"));
        assert!(!term.defined_by("REQ-12"));
        assert!(!term.defined_by("See REQ-12 for more"));
        assert!(term.occurs("See REQ-12."));
        for text in ["REQ-123", "XREQ-12", "REQ-12.4", "REQ-12-b"] {
            assert!(!term.occurs(text), "{text}");
        }
    }

    /// File, sheet, cell and the lines of the comment, each written by hand.
    fn cited(lines: &[(usize, &str)]) -> Vec<(String, String, String, usize, usize)> {
        let (found, all) = cited_cells(lines);
        assert!(all);
        found
            .into_iter()
            .map(|one| (one.file, one.sheet, one.cell, one.start_line, one.end_line))
            .collect()
    }

    fn one(
        file: &str,
        sheet: &str,
        cell: &str,
        (start, end): (usize, usize),
    ) -> (String, String, String, usize, usize) {
        (file.into(), sheet.into(), cell.into(), start, end)
    }

    #[test]
    fn cells_belong_to_the_last_workbook_before_them() {
        assert_eq!(
            cited(&[(
                7,
                "// The bank date is defined at Payments.xlsx cell Payouts!D18."
            )]),
            [one("Payments.xlsx", "Payouts", "D18", (7, 7))]
        );
        assert_eq!(
            cited(&[(1, "# docs\\A.xlsx 'My Sheet'!$b$2 and [B.xlsm]Two!C3")]),
            [
                one("B.xlsm", "Two", "C3", (1, 1)),
                one("docs/A.xlsx", "My Sheet", "B2", (1, 1)),
            ]
        );
        assert_eq!(
            cited(&[(1, "// \"old files/A.xlsx\": One!A1")]),
            [one("old files/A.xlsx", "One", "A1", (1, 1))]
        );
        // The comment may go on over lines, but not over code between them.
        assert_eq!(
            cited(&[(3, "/// See Payments.xlsx,"), (4, "/// Payouts!D18.")]),
            [one("Payments.xlsx", "Payouts", "D18", (3, 4))]
        );
        assert!(cited(&[(3, "// See Payments.xlsx,"), (5, "// Payouts!D18.")]).is_empty());
        // No workbook, no cell, and a range are not one literal cell.
        for text in ["Payouts!D18", "A.xlsx is late! D18", "A.xlsx One!A1:B2"] {
            assert!(cited(&[(1, text)]).is_empty(), "{text}");
        }
    }

    #[test]
    fn a_comment_with_too_many_cells_says_that_some_are_left_out() {
        let cells: String = (1..=17).map(|row| format!(" One!A{row}")).collect();
        let text = format!("A.xlsx{cells}");
        let (found, all) = cited_cells(&[(1, &text)]);
        assert_eq!((found.len(), all), (16, false));
        // The same cell again is not one more.
        let text = "A.xlsx One!A1".to_owned() + &" One!A1".repeat(20);
        assert!(cited_cells(&[(1, &text)]).1);
    }

    #[test]
    fn a_written_path_names_only_the_files_that_end_with_it() {
        let named = |file: &str, path: &str| {
            CitedCells {
                file: file.into(),
                sheet: "One".into(),
                cell: "A1".into(),
                start_line: 1,
                end_line: 1,
            }
            .may_name(path)
        };
        assert!(named("Payments.xlsx", "live/payments.XLSX"));
        assert!(named("archive/Payments.xlsx", "docs/archive/Payments.xlsx"));
        assert!(named("../archive/Payments.xlsx", "archive/Payments.xlsx"));
        assert!(!named("archive/Payments.xlsx", "live/Payments.xlsx"));
        assert!(!named("archive/Payments.xlsx", "Payments.xlsx"));
        assert!(!named("Payments.xlsx", "live/OldPayments.xlsx"));
        assert!(!named("..", "a"));
    }
}
