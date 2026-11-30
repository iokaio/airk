// SPDX-License-Identifier: Apache-2.0
//! A closed SQL subset for table identity, bound columns and lock shapes.

use super::super::budget::{ScanBudget, checked_i64, checked_usize};
use std::collections::BTreeSet;

const MAX_TOKENS: usize = 2_048;
pub(super) type BoundColumns = Vec<(String, usize)>;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Part<'a> {
    Word(String),
    Literal(&'a str),
    Bind(usize),
    Number(i64),
    Punct(&'a str),
}

#[derive(Clone, Debug)]
struct Token<'a> {
    part: Part<'a>,
    next: usize,
}

fn lex<'a>(source: &'a str, scan: &ScanBudget<'_>) -> Option<Vec<Token<'a>>> {
    let mut tokens: Vec<Token<'_>> = Vec::new();
    let mut opens = Vec::new();
    let mut i = 0;
    let bytes = source.as_bytes();
    while i < bytes.len() {
        scan.charge_matches(1).ok()?;
        if tokens.len() >= MAX_TOKENS {
            return None;
        }
        let c = bytes[i];
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        let part = if c.is_ascii_alphabetic() || c == b'_' {
            while bytes
                .get(i)
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
            {
                scan.checkpoint().ok()?;
                i += 1;
            }
            if i - start > 63 {
                return None;
            }
            Part::Word(source[start..i].to_ascii_lowercase())
        } else if c == b'\'' {
            loop {
                scan.checkpoint().ok()?;
                if *bytes.get(i)? == b'\'' {
                    if bytes.get(i + 1) == Some(&b'\'') {
                        i += 2;
                    } else {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            let value = &source[start + 1..i];
            i += 1;
            Part::Literal(value)
        } else if c == b'$'
            || c.is_ascii_digit()
            || c == b'-' && bytes.get(i).is_some_and(u8::is_ascii_digit)
        {
            while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                scan.checkpoint().ok()?;
                i += 1;
            }
            if c == b'$' {
                Part::Bind(checked_usize(&source[start + 1..i])?.checked_sub(1)?)
            } else {
                Part::Number(checked_i64(&source[start..i])?)
            }
        } else if b"(),.=<>+-*/;|:".contains(&c) {
            if matches!(
                bytes.get(start..i + 1),
                Some(b"||" | b"::" | b"<=" | b">=" | b"<>" | b"!=")
            ) {
                i += 1;
            } else if matches!(bytes.get(start..i + 1), Some(b"--" | b"/*")) {
                return None;
            }
            Part::Punct(&source[start..i])
        } else {
            return None;
        };
        let pos = tokens.len();
        match part {
            Part::Punct("(") => {
                if opens.len() == 32 {
                    return None;
                }
                opens.push(pos);
            }
            Part::Punct(")") => {
                let open: usize = opens.pop()?;
                tokens[open].next = pos + 1;
            }
            Part::Punct(";") if bytes[i..].iter().any(|c| !c.is_ascii_whitespace()) => return None,
            _ => (),
        }
        tokens.push(Token {
            part,
            next: pos + 1,
        });
    }
    if matches!(tokens.last().map(|t| &t.part), Some(Part::Punct(";"))) {
        tokens.pop();
    }
    (!tokens.is_empty() && opens.is_empty()).then_some(tokens)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Operation {
    Insert,
    Update,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Conflict {
    Ignore,
    Update,
}

#[derive(Clone, Debug)]
pub(super) struct Write {
    pub table: String,
    pub operation: Operation,
    pub scope: Option<BoundColumns>,
    pub bound: BoundColumns,
    pub conflict: Option<(Vec<String>, Conflict)>,
    pub fence: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Read {
    pub table: String,
    pub bound: BoundColumns,
    pub projection: Vec<String>,
    pub row_lock: bool,
    pub aggregate: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LockKind {
    Transaction,
    Session,
    Release,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Lock {
    pub kind: LockKind,
    pub binds: Vec<usize>,
    pub seed: Option<i64>,
    pub hashed: bool,
    pub separators: Vec<char>,
}

#[derive(Clone, Debug)]
pub(super) enum Statement {
    Write(Write),
    Read(Read),
    Lock(Lock),
    Serializable,
}

struct Sql<'a>(Vec<Token<'a>>);

impl Sql<'_> {
    fn is(&self, i: usize, text: &str) -> bool {
        match self.0.get(i).map(|t| &t.part) {
            Some(Part::Word(word)) => word == text,
            Some(Part::Punct(punct)) => *punct == text,
            _ => false,
        }
    }

    fn word(&self, i: usize) -> Option<&str> {
        match &self.0.get(i)?.part {
            Part::Word(word) => Some(word),
            _ => None,
        }
    }

    fn bind(&self, i: usize) -> Option<usize> {
        match self.0.get(i)?.part {
            Part::Bind(bind) => Some(bind),
            _ => None,
        }
    }

    fn next(&self, i: usize) -> usize {
        self.0[i].next
    }

    fn top(&self, mut i: usize, end: usize, stops: &[&str]) -> Option<usize> {
        while i < end {
            if stops.iter().any(|stop| self.is(i, stop)) {
                return Some(i);
            }
            i = self.next(i);
        }
        None
    }

    fn list(&self, mut start: usize, end: usize, sep: &str) -> Vec<(usize, usize)> {
        let mut result = Vec::new();
        while start < end {
            let stop = self.top(start, end, &[sep]).unwrap_or(end);
            result.push((start, stop));
            start = stop + 1;
        }
        result
    }

    fn table(&self, start: usize) -> Option<(String, usize)> {
        let first = self.word(start)?;
        if self.is(start + 1, ".") {
            Some((format!("{first}.{}", self.word(start + 2)?), start + 3))
        } else {
            Some((first.to_owned(), start + 1))
        }
    }

    fn simple_columns(&self, start: usize, end: usize) -> Option<Vec<String>> {
        let columns = self
            .list(start, end, ",")
            .into_iter()
            .map(|(a, b)| {
                (b == a + 1)
                    .then(|| self.word(a).map(str::to_owned))
                    .flatten()
            })
            .collect::<Option<Vec<_>>>()?;
        let unique: BTreeSet<_> = columns.iter().collect();
        (!columns.is_empty() && unique.len() == columns.len()).then_some(columns)
    }

    fn bound_at(&self, at: usize, end: usize) -> Option<usize> {
        let bound = self.bind(at)?;
        (at + 1 == end || at + 3 == end && self.is(at + 1, "::") && self.word(at + 2).is_some())
            .then_some(bound)
    }

    fn predicate(&self, where_at: usize) -> Option<BoundColumns> {
        let start = where_at + 1;
        let end = self
            .top(
                start,
                self.0.len(),
                &[
                    ")",
                    "for",
                    "returning",
                    "order",
                    "limit",
                    "group",
                    "having",
                    "on",
                ],
            )
            .unwrap_or(self.0.len());
        if (start..end).any(|i| self.is(i, "or")) {
            return None;
        }
        let mut found = Vec::new();
        let mut seen = BTreeSet::new();
        for (a, b) in self.list(start, end, "and") {
            let column_end = if self.is(a + 1, ".") { a + 3 } else { a + 1 };
            if self.is(column_end, "=")
                && let Some(param) = self.bound_at(column_end + 1, b)
            {
                let column = self.word(column_end - 1)?;
                if !seen.insert(column) {
                    return None;
                }
                found.push((column.to_owned(), param));
            } else if (a..b).any(|i| self.bind(i).is_some()) {
                return None;
            }
        }
        Some(found)
    }

    fn admission_scope(&self, start: usize, table: &str) -> Option<BoundColumns> {
        let mut matching = (start..self.0.len()).filter_map(|i| {
            if !self.is(i, "from") {
                return None;
            }
            let (name, next) = self.table(i + 1)?;
            (name == table && self.is(next, "where")).then_some(next)
        });
        let first = matching.next()?;
        if matching.next().is_some() {
            return None;
        }
        self.predicate(first).filter(|key| !key.is_empty())
    }

    fn insert(&self) -> Option<Write> {
        if !self.is(1, "into") {
            return None;
        }
        let (table, open) = self.table(2)?;
        if !self.is(open, "(") {
            return None;
        }
        let at = self.next(open);
        let columns = self.simple_columns(open + 1, at - 1)?;
        let (values_start, values_end, scope) = if self.is(at, "values") && self.is(at + 1, "(") {
            let after = self.next(at + 1);
            if self.is(after, ",") {
                return None;
            }
            (at + 2, after - 1, None)
        } else if self.is(at, "select") {
            let end = self
                .top(at + 1, self.0.len(), &["from", "where", "on", "returning"])
                .unwrap_or(self.0.len());
            (at + 1, end, Some(self.admission_scope(at + 1, &table)?))
        } else {
            return None;
        };
        let values = self.list(values_start, values_end, ",");
        if values.len() != columns.len() {
            return None;
        }
        let bound = columns
            .into_iter()
            .zip(values)
            .filter_map(|(column, (a, b))| self.bound_at(a, b).map(|bind| (column, bind)))
            .collect::<Vec<_>>();
        let conflict = if let Some(on) = self.top(values_end, self.0.len(), &["on"]) {
            if !self.is(on + 1, "conflict") || !self.is(on + 2, "(") {
                return None;
            }
            let after = self.next(on + 2);
            if !self.is(after, "do") {
                return None;
            }
            let kind = match self.word(after + 1)? {
                "nothing" => Conflict::Ignore,
                "update" => Conflict::Update,
                _ => return None,
            };
            Some((self.simple_columns(on + 3, after - 1)?, kind))
        } else {
            None
        };
        Some(Write {
            table,
            operation: Operation::Insert,
            scope,
            bound,
            conflict,
            fence: false,
        })
    }

    fn changed(&self, start: usize, operation: Operation) -> Option<Write> {
        let (table, next) = self.table(start)?;
        if operation == Operation::Update && !self.is(next, "set")
            || operation == Operation::Delete && !self.is(next, "where")
        {
            return None;
        }
        let where_at = self.top(next, self.0.len(), &["where"])?;
        if self.top(next, where_at, &["from", "using"]).is_some() {
            return None;
        }
        let bound = self.predicate(where_at)?;
        let fence = operation == Operation::Update
            && bound.iter().any(|(column, _)| {
                matches!(column.as_str(), "generation" | "version" | "revision")
            });
        Some(Write {
            table,
            operation,
            scope: Some(bound.clone()),
            bound,
            conflict: None,
            fence,
        })
    }

    fn read(&self) -> Option<Read> {
        let from = self.top(1, self.0.len(), &["from"])?;
        let (table, next) = self.table(from + 1)?;
        if !self.is(next, "where") {
            return None;
        }
        let bound = self.predicate(next)?;
        let row_lock = self
            .top(next + 1, self.0.len(), &["for"])
            .is_some_and(|i| self.is(i + 1, "update"));
        let aggregate = (1..from).any(|i| {
            self.word(i)
                .is_some_and(|part| matches!(part, "sum" | "count" | "max" | "min"))
                && self.is(i + 1, "(")
        });
        Some(Read {
            table,
            bound,
            projection: self.simple_columns(1, from).unwrap_or_default(),
            row_lock,
            aggregate,
        })
    }

    fn lock(&self, kind: LockKind) -> Option<Lock> {
        if !self.is(2, "(") || self.next(2) != self.0.len() {
            return None;
        }
        let stop = self.next(2) - 1;
        let (begin, end, seed) =
            if self.is(3, "hashtextextended") && self.is(4, "(") && self.next(4) == stop {
                let comma = self.top(5, stop - 1, &[","])?;
                let Part::Number(seed) = self.0.get(comma + 1)?.part else {
                    return None;
                };
                if comma + 3 != stop {
                    return None;
                }
                (5, comma, Some(seed))
            } else if self.is(3, "hashtext") && self.is(4, "(") && self.next(4) == stop {
                (5, stop - 1, None)
            } else {
                if stop != 4 {
                    return None;
                }
                return Some(Lock {
                    kind,
                    binds: vec![self.bind(3)?],
                    seed: None,
                    hashed: false,
                    separators: Vec::new(),
                });
            };
        let parts = self.list(begin, end, "||");
        let mut binds = Vec::new();
        let mut separators = Vec::new();
        if parts.is_empty() || parts.len().is_multiple_of(2) {
            return None;
        }
        for (i, (from, to)) in parts.into_iter().enumerate() {
            if from + 1 != to {
                return None;
            }
            if i.is_multiple_of(2) {
                binds.push(self.bind(from)?);
            } else {
                let Part::Literal(separator) = self.0.get(from)?.part else {
                    return None;
                };
                let mut chars = separator.chars();
                let char = chars.next()?;
                if !matches!(char, '/' | ':' | '|' | '_' | '-') || chars.next().is_some() {
                    return None;
                }
                separators.push(char);
            }
        }
        Some(Lock {
            kind,
            binds,
            seed,
            hashed: true,
            separators,
        })
    }
}

pub(super) fn protection_marker(source: &str) -> bool {
    let words = source
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>();
    words.iter().any(|word| {
        matches!(
            word.as_str(),
            "pg_advisory_xact_lock" | "pg_advisory_lock" | "serializable"
        )
    }) || words
        .windows(2)
        .any(|pair| pair == ["for", "update"] || pair == ["on", "conflict"])
}

pub(super) fn parse(source: &str, scan: &ScanBudget<'_>) -> Option<Statement> {
    let sql = Sql(lex(source, scan)?);
    match sql.word(0)? {
        "insert" => sql.insert().map(Statement::Write),
        "update" => sql.changed(1, Operation::Update).map(Statement::Write),
        "delete" if sql.is(1, "from") => sql.changed(2, Operation::Delete).map(Statement::Write),
        "select" => match sql.word(1) {
            Some("pg_advisory_xact_lock") => sql.lock(LockKind::Transaction).map(Statement::Lock),
            Some("pg_advisory_lock") => sql.lock(LockKind::Session).map(Statement::Lock),
            Some("pg_advisory_unlock") => sql.lock(LockKind::Release).map(Statement::Lock),
            _ => sql.read().map(Statement::Read),
        },
        "set"
            if sql.0.len() == 5
                && ["transaction", "isolation", "level", "serializable"]
                    .iter()
                    .enumerate()
                    .all(|(i, word)| sql.is(i + 1, word)) =>
        {
            Some(Statement::Serializable)
        }
        _ => None,
    }
}
