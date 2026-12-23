// SPDX-License-Identifier: Apache-2.0
use super::{
    Key, MAX_EXPRESSION_BYTES, SearchExpressionError as Error, SearchExpressionErrorCode as Code,
    SearchExpressionField as Field, SearchExpressionFields, check_query_terms, read_key, read_kind,
    read_match, read_type, validate_query_text,
};
use crate::result_page::{
    HitKind, MAX_FILTER_VALUES, MatchMode, ResultCategory, ResultFilters, validate_extension,
    validate_language,
};
use std::{borrow::Cow, ops::Range};

pub(super) fn parse(expr: &str) -> Result<SearchExpressionFields, Error> {
    if expr.len() > MAX_EXPRESSION_BYTES {
        return Err(too_long(None).at(expr.floor_char_boundary(MAX_EXPRESSION_BYTES)..expr.len()));
    }

    let mut scanner = Scanner { expr, pos: 0 };
    let mut parsed = Parsed::default();
    scanner.skip_spaces();
    while scanner.peek().is_some() {
        let first = scanner.atom(None)?;
        if !first.quoted && first.value.eq_ignore_ascii_case("not") {
            if first.value != "NOT" {
                return Err(Error::new(
                    Code::NotCase,
                    "Use uppercase NOT to exclude a category or file extension.",
                    None,
                )
                .at(first.span)
                .replace_with("NOT"));
            }
            scanner.separator()?;
            if scanner.peek().is_none() {
                return Err(invalid_negation().at(scanner.pos..scanner.pos));
            }
            let key = scanner.atom(None)?;
            if key.quoted || !scanner.eat(':') {
                return Err(invalid_negation().at(key.span));
            }
            parsed.qualifier(key, true, &mut scanner)?;
        } else if !first.quoted && scanner.eat(':') {
            parsed.qualifier(first, false, &mut scanner)?;
        } else {
            parsed.target(first)?;
        }
        scanner.separator()?;
    }
    parsed.finish(scanner.pos)
}

#[derive(Default)]
struct Parsed {
    query: String,
    target_span: Option<Range<usize>>,
    quoted_target: bool,
    qualifiers_started: bool,
    match_mode: Option<MatchMode>,
    kind: Option<HitKind>,
    filters: ResultFilters,
}

impl Parsed {
    fn target(&mut self, atom: Atom<'_>) -> Result<(), Error> {
        if self.qualifiers_started
            || (self.target_span.is_some() && (atom.quoted || self.quoted_target))
        {
            return Err(Error::new(
                Code::InvalidTarget,
                "Put either plain words or one quoted target before the qualifiers.",
                Some(Field::Query),
            )
            .at(atom.span));
        }
        if !atom.quoted {
            if reserved(&atom.value) {
                return Err(reserved_word(Some(Field::Query)).at(atom.span));
            }
            if !bare_target_word(&atom.value) {
                return Err(Error::new(
                    Code::InvalidTarget,
                    "Quote a target that starts with a minus or looks like a slash-delimited pattern.",
                    Some(Field::Query),
                ).at(atom.span));
            }
        }
        if let Some(span) = &mut self.target_span {
            self.query.push(' ');
            span.end = atom.span.end;
        } else {
            self.target_span = Some(atom.span);
        }
        self.query.push_str(&atom.value);
        self.quoted_target = atom.quoted;
        Ok(())
    }

    fn qualifier(
        &mut self,
        name: Atom<'_>,
        exclude: bool,
        scanner: &mut Scanner<'_>,
    ) -> Result<(), Error> {
        self.qualifiers_started = true;
        let key = read_key(&name.value).ok_or_else(|| {
            let error = Error::new(
                Code::UnknownKey,
                "Use lowercase match, kind, language, type or ext before a colon. If the colon belongs to your search text, quote the text and add match:terms to keep terms matching.",
                None,
            )
            .at(name.span.clone());
            let lowercase = name.value.to_ascii_lowercase();
            if read_key(&lowercase).is_some() {
                error.replace_with(&lowercase)
            } else {
                error
            }
        })?;
        let field = key.field(exclude);
        if exclude && !key.may_exclude() {
            return Err(if key == Key::Language {
                Error::new(
                    Code::InvalidNegation,
                    "You can exclude a type or file extension. To exclude Rust source files by suffix, use NOT ext:.rs.",
                    Some(field),
                )
            } else {
                invalid_negation()
            }.at(name.span));
        }
        if matches!(scanner.peek(), None | Some(' ' | ':')) {
            return Err(Error::new(
                Code::MissingValue,
                "Put a value immediately after the colon.",
                Some(field),
            )
            .at(scanner.pos..scanner.pos));
        }
        let atom = scanner.atom(Some(field))?;
        if !atom.quoted && reserved(&atom.value) {
            return Err(reserved_word(Some(field)).at(atom.span));
        }
        let span = atom.span;
        let value = atom.value;
        let result = match (key, exclude) {
            (Key::Match, _) => scalar(
                &mut self.match_mode,
                read_match(&value),
                field,
                "Use terms, phrase or exact for match.",
            ),
            (Key::Kind, _) => scalar(
                &mut self.kind,
                read_kind(&value),
                field,
                "Use definition, reference, file or text for kind.",
            ),
            (Key::Language, _) => language_value(&value)
                .and_then(|()| append(&mut self.filters.languages, value.into_owned(), field)),
            (Key::Type, false) => category(&mut self.filters.categories, &value, field),
            (Key::Type, true) => category(&mut self.filters.exclude_categories, &value, field),
            (Key::Ext, false) => extension(&mut self.filters.extensions, value, field),
            (Key::Ext, true) => extension(&mut self.filters.exclude_extensions, value, field),
        };
        result.map_err(|error| error.at(span))
    }

    fn finish(self, end: usize) -> Result<SearchExpressionFields, Error> {
        let target = self.target_span.ok_or_else(|| {
            Error::new(
                Code::MissingTarget,
                "Add the words to find before the qualifiers.",
                Some(Field::Query),
            )
            .at(if self.qualifiers_started {
                0..0
            } else {
                end..end
            })
        })?;
        check_target(&self.query).map_err(|error| error.at(target))?;
        Ok(SearchExpressionFields {
            query: self.query,
            match_mode: self.match_mode.unwrap_or(if self.quoted_target {
                MatchMode::Phrase
            } else {
                MatchMode::Terms
            }),
            kind: self.kind,
            filters: self.filters,
        })
    }
}

fn scalar<T>(
    slot: &mut Option<T>,
    value: Option<T>,
    field: Field,
    guidance: &str,
) -> Result<(), Error> {
    if slot.is_some() {
        return Err(Error::new(
            Code::DuplicateValue,
            "Use this qualifier only once.",
            Some(field),
        ));
    }
    *slot = Some(value.ok_or_else(|| Error::new(Code::InvalidValue, guidance, Some(field)))?);
    Ok(())
}

fn append<T: PartialEq>(list: &mut Vec<T>, value: T, field: Field) -> Result<(), Error> {
    if list.contains(&value) {
        return Err(Error::new(
            Code::DuplicateValue,
            "Remove the repeated value from this list.",
            Some(field),
        ));
    }
    if list.len() >= MAX_FILTER_VALUES {
        return Err(Error::new(
            Code::TooManyValues,
            &format!("Use at most {MAX_FILTER_VALUES} values in each filter list."),
            Some(field),
        ));
    }
    list.push(value);
    Ok(())
}

fn category(list: &mut Vec<ResultCategory>, value: &str, field: Field) -> Result<(), Error> {
    let category = read_type(value).ok_or_else(|| {
        Error::new(
            Code::InvalidValue,
            "Use code, tests, configuration, documents or misc for type.",
            Some(field),
        )
    })?;
    append(list, category, field)
}

fn extension(list: &mut Vec<String>, value: Cow<'_, str>, field: Field) -> Result<(), Error> {
    extension_value(&value, field)?;
    append(list, value.into_owned(), field)
}

pub(super) fn language_value(value: &str) -> Result<(), Error> {
    validate_language(value).map_err(|error| {
        Error::new(
            Code::InvalidValue,
            &error.to_string(),
            Some(Field::Language),
        )
    })
}

pub(super) fn extension_value(value: &str, field: Field) -> Result<(), Error> {
    validate_extension(value).map_err(|_| {
        Error::new(
            Code::InvalidValue,
            "Use a literal lower-case file suffix starting with a dot, such as .rs.",
            Some(field),
        )
    })
}

pub(super) fn check_target(target: &str) -> Result<(), Error> {
    validate_query_text(target)
        .map_err(|error| Error::new(Code::InvalidTarget, &error.to_string(), Some(Field::Query)))?;
    check_query_terms(target).map_err(|_| {
        Error::new(
            Code::TooManyTerms,
            &format!(
                "Use at most {} distinct terms.",
                crate::lexical::MAX_QUERY_TERMS
            ),
            Some(Field::Query),
        )
    })
}

pub(super) fn too_long(field: Option<Field>) -> Error {
    Error::new(
        Code::TooLong,
        &format!("Use at most {MAX_EXPRESSION_BYTES} UTF-8 bytes for the expression."),
        field,
    )
}

fn reserved_word(field: Option<Field>) -> Error {
    Error::new(
        Code::ReservedWord,
        "Quote AND, OR or NOT to search for it as text. Use uppercase NOT only before type or ext.",
        field,
    )
}

fn invalid_negation() -> Error {
    Error::new(Code::InvalidNegation, "Use NOT before type or ext.", None)
}

fn reserved(word: &str) -> bool {
    ["and", "or", "not"]
        .iter()
        .any(|reserved| word.eq_ignore_ascii_case(reserved))
}

fn word_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '.' | '+' | '-' | '/')
}

pub(super) fn bare_target_word(word: &str) -> bool {
    !word.starts_with('-')
        && !word
            .strip_prefix('/')
            .is_some_and(|rest| rest.ends_with('/'))
}

pub(super) fn bare_word(word: &str) -> bool {
    !word.is_empty() && word.chars().all(word_char) && !reserved(word)
}

struct Atom<'a> {
    value: Cow<'a, str>,
    span: Range<usize>,
    quoted: bool,
}

struct Scanner<'a> {
    expr: &'a str,
    pos: usize,
}

impl<'a> Scanner<'a> {
    fn peek(&self) -> Option<char> {
        self.expr[self.pos..].chars().next()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn eat(&mut self, ch: char) -> bool {
        if self.peek() != Some(ch) {
            return false;
        }
        self.pos += ch.len_utf8();
        true
    }

    fn skip_spaces(&mut self) {
        while self.eat(' ') {}
    }

    fn separator(&mut self) -> Result<(), Error> {
        match self.peek() {
            None => Ok(()),
            Some(' ') => {
                self.skip_spaces();
                Ok(())
            }
            Some(ch) => Err(Error::new(
                Code::ExpectedSpace,
                "Separate the search target and qualifiers with a space.",
                None,
            )
            .at(self.pos..self.pos + ch.len_utf8())),
        }
    }

    fn atom(&mut self, field: Option<Field>) -> Result<Atom<'a>, Error> {
        let start = self.pos;
        let (value, quoted) = if let Some(quote @ ('"' | '\'')) = self.peek() {
            self.next();
            (Cow::Owned(self.quoted(quote, start, field)?), true)
        } else {
            while let Some(ch) = self.peek() {
                if matches!(ch, ' ' | ':') {
                    break;
                }
                if !word_char(ch) {
                    return Err(invalid_word(field, self.pos..self.pos + ch.len_utf8()));
                }
                self.next();
            }
            if start == self.pos {
                return Err(invalid_word(
                    field,
                    start..start + self.peek().map_or(0, char::len_utf8),
                ));
            }
            (Cow::Borrowed(&self.expr[start..self.pos]), false)
        };
        Ok(Atom {
            value,
            span: start..self.pos,
            quoted,
        })
    }

    fn quoted(
        &mut self,
        quote: char,
        opening: usize,
        field: Option<Field>,
    ) -> Result<String, Error> {
        let mut decoded = String::new();
        loop {
            let start = self.pos;
            match self.next() {
                Some(ch) if ch == quote => return Ok(decoded),
                Some('\\') => match self.next() {
                    Some(ch) if ch == quote || ch == '\\' => decoded.push(ch),
                    _ => {
                        return Err(Error::new(
                            Code::InvalidEscape,
                            "Escape only the opening quote character or a backslash.",
                            field,
                        )
                        .at(start..self.pos));
                    }
                },
                Some(ch) if ch.is_control() => {
                    return Err(invalid_word(field, start..self.pos));
                }
                Some(ch) => decoded.push(ch),
                None => {
                    return Err(Error::new(
                        Code::UnterminatedQuote,
                        "Close the quoted text with the same quote character that opened it.",
                        field,
                    )
                    .at(opening..self.pos));
                }
            }
        }
    }
}

fn invalid_word(field: Option<Field>, span: Range<usize>) -> Error {
    Error::new(
        Code::InvalidWord,
        "Use words, or quote punctuation. Remove control characters.",
        field,
    )
    .at(span)
}
