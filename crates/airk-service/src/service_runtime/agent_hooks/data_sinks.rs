// SPDX-License-Identifier: Apache-2.0
//! Bearing N5 (decision A37). After an explicit data-handling review that names one Rust struct
//! field, and a completed read of the file that declares it, follow the index's uses of the field
//! into at most six reading functions. A reader counts only with typed evidence: a parameter whose
//! type is exactly the declaring struct, `self` inside `impl` of that struct, or a `Type { field }`
//! pattern. In each reader, a sink from a closed set (an `INSERT`/`UPDATE` literal passed to
//! `query(...)` with the value in a `.bind(...)`, `serde_json::to_*` or `<path>::to_vec`, a log
//! macro, `fs::write` or `.write_all`) is reached when one of its arguments carries the field, either
//! directly or through the latest assignment of a local. A sink is reported as redacted only when
//! every value that reaches it passed a call named like `redact`, `mask`, `hash`, `digest` or
//! `truncate` on that path (or `String::truncate` in place after the last write). A serde skip on the
//! field applies only to serializing the whole typed parameter. Anything ambiguous delivers nothing.
//! Output is built only from guarded tokens and verified citations.

#[cfg(test)]
mod tests;

use super::behavior::syntax::{self, Kind, Token};
use super::{
    Context, HookReason, HookReply, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits, Stop},
    evidence::{Evidence, ReadLimits},
    generated,
    render::{CitationStyle, FactText, LineAnchor, TokenKind, render_citation, render_token},
};
use airk_core::agent_assist::{
    hook::Observation,
    secret_marker,
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
    tools::{FIND_SCHEMA, FindKind, FindReply, Live},
};
use airk_core::identity::{RevisionToken, framed_digest};
use serde_json::{Map, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use tokio::time::Instant;

/// Returned Rust files considered for the declaration.
const MAX_READ_PATHS: usize = 4;
/// Reading functions followed; more means the field is too widely read to trace here.
const MAX_READERS: usize = 6;
/// Distinct reader files opened, besides the declaration.
const MAX_READER_FILES: usize = 8;
/// Indexed uses requested; a full or cut list is over the bound.
const MAX_USES: usize = 32;
const MAX_FILE_BYTES: u64 = 128 * 1024;
const MAX_TOTAL_BYTES: u64 = 512 * 1024;
/// Local assignments followed back from one sink argument.
const MAX_DEPTH: usize = 4;
/// Sinks rendered; the rest are counted.
const MAX_SINKS: usize = 8;
/// Other-path redactions rendered for each sink; the rest are counted.
const MAX_OTHER: usize = 3;
/// Occurrence evaluations and candidate sinks charged to one resolution.
const MAX_WORK: usize = 8_192;
const REDACTION_CUES: [&str; 5] = ["redact", "mask", "hash", "digest", "truncate"];

fn rust_path(path: &str) -> bool {
    path.ends_with(".rs")
        && path.len() <= 512
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
        && !secret_marker(path)
}

fn eligible(settings: &AssistSettings, returned: &[Observation]) -> bool {
    settings.fact_data_sinks && returned.iter().any(|item| rust_path(&item.path))
}

/// A name that may be followed and rendered.
fn name_ok(name: &str) -> bool {
    render_token(TokenKind::Identifier, name).is_some() && name.len() <= 64
}

/// The prompt's field selector: an optional type name and the field.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Field {
    ty: Option<String>,
    name: String,
}

impl Field {
    fn parse(spec: &str) -> Option<Self> {
        let (ty, name) = match spec.split_once('.') {
            Some((ty, name)) => (Some(ty.to_owned()), name),
            None => (None, spec),
        };
        (ty.as_deref().is_none_or(name_ok) && name_ok(name)).then(|| Self {
            ty,
            name: name.to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Declaration {
    path: String,
    content: [u8; 32],
    ty: String,
    line: u32,
    /// `#[serde(skip)]` or `#[serde(skip_serializing)]` on the field.
    serde_skip: Option<u32>,
}

fn serde_skip(tokens: &[Token<'_>], start: usize, end: usize) -> bool {
    tokens.get(start).is_some_and(|t| t.text == "serde")
        && tokens.get(start + 1).is_some_and(|t| t.text == "(")
        && tokens.get(start + 2..end).is_some_and(|inner| {
            inner
                .iter()
                .any(|t| t.kind == Kind::Word && matches!(t.text, "skip" | "skip_serializing"))
        })
}

/// Struct fields named like `field` (in its type when named): the type, the line and any skip.
fn declarations(tokens: &[Token<'_>], field: &Field) -> Vec<(String, u32, Option<u32>)> {
    let mut found = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        if token.kind != Kind::Word || token.text != "struct" || token.opaque {
            continue;
        }
        let Some(name) = tokens.get(i + 1).filter(|t| t.kind == Kind::Word) else {
            continue;
        };
        if field.ty.as_deref().is_some_and(|ty| ty != name.text) {
            continue;
        }
        let mut j = i + 2;
        while let Some(next) = tokens.get(j) {
            if next.kind == Kind::Punct && matches!(next.text, "{" | ";" | "(") {
                break;
            }
            j = next.close.max(j) + 1;
        }
        if tokens.get(j).is_none_or(|t| t.text != "{") {
            continue;
        }
        let end = tokens[j].close;
        let (mut at, mut skip) = (j + 1, None);
        while at < end {
            let t = &tokens[at];
            if t.text == "#" && tokens.get(at + 1).is_some_and(|n| n.text == "[") {
                let close = tokens[at + 1].close;
                if serde_skip(tokens, at + 2, close) {
                    skip = Some(t.line);
                }
                at = close + 1;
                continue;
            }
            if t.text == "," {
                skip = None;
            } else if t.kind == Kind::Word
                && t.text == field.name
                && tokens.get(at + 1).is_some_and(|n| n.text == ":")
            {
                found.push((name.text.to_owned(), t.line, skip));
            }
            at = t.close.max(at) + 1;
        }
    }
    found
}

fn read_limits(files: usize) -> ReadLimits {
    ReadLimits {
        files,
        file_bytes: MAX_FILE_BYTES,
        total_bytes: MAX_TOTAL_BYTES,
    }
}

/// The struct declaring the field, inside the verified returned lines of one returned file.
fn prepare(
    root: &Path,
    field: &Field,
    returned: &[Observation],
    budget: &ScanBudget<'_>,
) -> Option<Declaration> {
    let mut observations: BTreeMap<&str, Vec<Observation>> = BTreeMap::new();
    for item in returned.iter().filter(|item| rust_path(&item.path)) {
        observations
            .entry(&item.path)
            .or_default()
            .push(item.clone());
        if observations.len() > MAX_READ_PATHS {
            return None;
        }
    }
    let mut evidence = Evidence::open(root, budget.token(), read_limits(MAX_READ_PATHS)).ok()?;
    let mut found = Vec::new();
    for entry in budget.iter(observations) {
        let (path, observed) = entry.ok()?;
        let content = evidence.load(path).ok()??;
        budget.charge_bytes(content.len()).ok()?;
        let lines = generated::observed_lines(&content, &observed)?;
        let tokens = syntax::lex(&content, budget.token().flag())?;
        for (ty, line, serde_skip) in declarations(&tokens, field) {
            if lines.contains(&line) {
                found.push(Declaration {
                    path: path.to_owned(),
                    content: Sha256::digest(content.as_bytes()).into(),
                    ty,
                    line,
                    serde_skip,
                });
            }
        }
    }
    if found.len() != 1 || !name_ok(&found[0].ty) {
        return None;
    }
    found.pop()
}

/// One indexed function that names the field, with the indexed use lines inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Function {
    path: String,
    name: String,
    start: u32,
    end: u32,
    lines: BTreeSet<u32>,
}

#[derive(Debug, PartialEq, Eq)]
struct Uses {
    functions: Vec<Function>,
    /// Uses outside Rust or outside any indexed function, which are not traced.
    untraced: usize,
}

/// The complete, current list of indexed uses, or `None` when it is cut, stale or too wide.
fn uses_of(reply: FindReply, field: &str) -> Option<Uses> {
    if reply.revision.parse::<RevisionToken>().is_err()
        || reply.query != field
        || reply.limit_reached.is_some()
        || reply.dropped != 0
        || reply.total != reply.results.len()
        || reply.total >= MAX_USES
    {
        return None;
    }
    let mut functions: BTreeMap<(String, String, u32, u32), BTreeSet<u32>> = BTreeMap::new();
    let mut untraced = 0;
    for found in reply.results {
        if found.kind != FindKind::Uses {
            continue;
        }
        let (Some(name), Some(range)) = (found.name, found.range) else {
            untraced += 1;
            continue;
        };
        if !rust_path(&found.path) {
            untraced += 1;
            continue;
        }
        if found.live != Live::Current {
            return None;
        }
        let key = (
            found.path,
            name,
            u32::try_from(range.start).ok()?,
            u32::try_from(range.end).ok()?,
        );
        functions
            .entry(key)
            .or_default()
            .insert(u32::try_from(found.line).ok()?);
    }
    let files: BTreeSet<&str> = functions.keys().map(|k| k.0.as_str()).collect();
    (files.len() <= MAX_READER_FILES).then(|| Uses {
        functions: functions
            .into_iter()
            .map(|((path, name, start, end), lines)| Function {
                path,
                name,
                start,
                end,
                lines,
            })
            .collect(),
        untraced,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Site {
    path: String,
    line: u32,
}

/// What a value reaching a sink carries.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Carry {
    No,
    Raw,
    Redacted(BTreeSet<usize>),
}

impl Carry {
    fn combine(self, other: Carry) -> Carry {
        match (self, other) {
            (Carry::Raw, _) | (_, Carry::Raw) => Carry::Raw,
            (Carry::No, other) | (other, Carry::No) => other,
            (Carry::Redacted(mut a), Carry::Redacted(b)) => {
                a.extend(b);
                Carry::Redacted(a)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SinkKind {
    SqlInsert { table: String, column: bool },
    SqlUpdate { table: String, column: bool },
    Serialize(String),
    ToVec(String),
    Log(&'static str),
    FsWrite(&'static str),
    WriteAll,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Sink {
    at: Site,
    kind: SinkKind,
    /// The whole struct was serialized; with a serde skip it does not carry the field.
    whole: bool,
    reader: String,
    reader_at: Site,
    /// Redaction sites when every reaching value passed one; empty for a raw sink.
    on_path: Vec<Site>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Trace {
    readers: usize,
    sinks: Vec<Sink>,
    redactions: BTreeSet<Site>,
}

const LOG_MACROS: [&str; 10] = [
    "trace", "debug", "info", "warn", "error", "event", "println", "eprintln", "print", "eprint",
];

/// The token reader over one file.
struct Rust<'t, 'a> {
    tokens: &'t [Token<'a>],
}

impl<'a> Rust<'_, 'a> {
    fn text(&self, i: usize) -> &'a str {
        self.tokens.get(i).map_or("", |t| t.text)
    }

    fn word(&self, i: usize) -> Option<&'a str> {
        self.tokens
            .get(i)
            .filter(|t| t.kind == Kind::Word)
            .map(|t| t.text)
    }

    fn punct(&self, i: usize, text: &str) -> bool {
        self.tokens
            .get(i)
            .is_some_and(|t| t.kind == Kind::Punct && t.text == text)
    }

    fn before(&self, i: usize, text: &str) -> bool {
        i > 0 && self.punct(i - 1, text)
    }

    fn close(&self, i: usize) -> usize {
        self.tokens[i].close.max(i)
    }

    fn next(&self, i: usize) -> usize {
        self.close(i) + 1
    }

    fn line(&self, i: usize) -> u32 {
        self.tokens[i].line
    }

    /// `fn name` declared within the indexed lines: its token, parameter group and body.
    fn function(&self, function: &Function) -> Option<(usize, usize, (usize, usize))> {
        let mut found = (0..self.tokens.len().saturating_sub(1)).filter(|&k| {
            !self.tokens[k].opaque
                && self.word(k) == Some("fn")
                && self.word(k + 1) == Some(function.name.as_str())
                && (function.start..=function.end).contains(&self.line(k))
        });
        let k = found.next()?;
        if found.next().is_some() {
            return None;
        }
        let mut j = k + 2;
        let mut params = None;
        while j < self.tokens.len() {
            if self.punct(j, ";") {
                return None;
            }
            if self.punct(j, "(") && params.is_none() {
                params = Some(j);
            }
            if self.punct(j, "{") {
                return Some((k, params?, (j, self.close(j))));
            }
            j = self.next(j);
        }
        None
    }

    /// Parameters typed exactly as the struct: `name: [&][mut] [lifetime] [path::]Type`.
    fn typed_parameters(&self, params: usize, ty: &str) -> BTreeSet<&'a str> {
        let end = self.close(params);
        let mut found = BTreeSet::new();
        let mut at = params + 1;
        while at < end {
            let item_end = (at..end)
                .find(|&i| self.punct(i, ",") && self.tokens[i].parent == Some(params))
                .unwrap_or(end);
            let start = at + usize::from(self.word(at) == Some("mut"));
            if let Some(name) = self.word(start)
                && self.punct(start + 1, ":")
            {
                let mut t = start + 2;
                if self.punct(t, "&") {
                    t += 1;
                    if self.punct(t, "'") {
                        t += 2;
                    }
                    if self.word(t) == Some("mut") {
                        t += 1;
                    }
                }
                while self.word(t).is_some() && self.punct(t + 1, "::") {
                    t += 2;
                }
                if self.word(t) == Some(ty) && t + 1 == item_end && name != "self" {
                    found.insert(name);
                }
            }
            at = item_end + 1;
        }
        found
    }

    /// Whether the function sits directly in `impl Type` or `impl Trait for Type`.
    fn in_impl_of(&self, fn_token: usize, ty: &str) -> bool {
        let Some(brace) = self.tokens[fn_token].parent else {
            return false;
        };
        if !self.punct(brace, "{") || brace == 0 || self.word(brace - 1) != Some(ty) {
            return false;
        }
        (brace.saturating_sub(12)..brace).any(|i| self.word(i) == Some("impl"))
    }

    fn redaction_call(&self, i: usize) -> bool {
        self.word(i).is_some_and(|w| {
            let lower = w.to_ascii_lowercase();
            REDACTION_CUES.iter().any(|cue| lower.contains(cue))
        }) && self.punct(i + 1, "(")
            && !(i > 0 && self.word(i - 1) == Some("fn"))
    }

    /// A redaction-shaped call enclosing `occurrence` within `from..`, or a method call on its
    /// value expression (`value.field.mask()`), whose result is the value used.
    fn redaction_around(&self, occurrence: usize, from: usize) -> Option<usize> {
        let mut at = occurrence;
        while let Some(parent) = self.tokens[at].parent {
            if parent < from {
                break;
            }
            if self.punct(parent, "(") && parent > 0 && self.redaction_call(parent - 1) {
                return Some(parent - 1);
            }
            at = parent;
        }
        let mut tail = occurrence + 1;
        while self.punct(tail, ".") && self.word(tail + 1).is_some() {
            if self.redaction_call(tail + 1) {
                return Some(tail + 1);
            }
            tail = if self.punct(tail + 2, "(") {
                self.next(tail + 2)
            } else {
                tail + 2
            };
        }
        None
    }

    /// The end of the statement or expression that starts after `from` in `from`'s parent.
    fn expression_end(&self, from: usize) -> usize {
        let parent = self.tokens[from].parent;
        let limit = parent.map_or(self.tokens.len(), |p| self.close(p));
        let mut at = from + 1;
        while at < limit {
            if self.punct(at, ";") || self.punct(at, ",") && self.tokens[at].parent == parent {
                return at;
            }
            at = self.next(at);
        }
        limit
    }
}

/// One reading function: its receivers, its body and the read evidence.
struct Reader<'w> {
    receivers: BTreeSet<&'w str>,
    /// Locals bound by a `Type { field[: local] }` pattern, with their token.
    patterns: BTreeMap<&'w str, usize>,
    body: (usize, usize),
}

struct Walk<'r, 't, 'a> {
    rust: &'r Rust<'t, 'a>,
    reader: &'r Reader<'a>,
    field: &'r str,
    budget: &'r ScanBudget<'r>,
}

impl Walk<'_, '_, '_> {
    /// `receiver.field` on a typed receiver, not a method call or a longer chain.
    fn is_read(&self, i: usize) -> bool {
        let rust = self.rust;
        rust.word(i) == Some(self.field)
            && rust.before(i, ".")
            && !rust.punct(i + 1, "(")
            && i >= 2
            && rust
                .word(i - 2)
                .is_some_and(|recv| self.reader.receivers.contains(recv))
            && !rust.before(i - 2, ".")
            && !rust.before(i - 2, "::")
    }

    /// A word used as a local value.
    fn local(&self, i: usize) -> Option<&str> {
        let rust = self.rust;
        let name = rust.word(i)?;
        (!rust.before(i, ".")
            && !rust.before(i, "::")
            && !rust.punct(i + 1, "(")
            && !rust.punct(i + 1, "!")
            && !rust.punct(i + 1, "::")
            && !(rust.punct(i + 1, ":") && !rust.punct(i + 1, "::")))
        .then_some(name)
    }

    /// The latest write of `name` before `at` in the body: (value start, value end).
    fn latest_write(&self, name: &str, at: usize) -> Option<Result<(usize, usize), ()>> {
        let rust = self.rust;
        for j in (self.reader.body.0 + 1..at).rev() {
            if rust.word(j) != Some(name) || rust.before(j, ".") {
                continue;
            }
            if let Some(&pattern) = self.reader.patterns.get(name)
                && pattern == j
            {
                return Some(Err(()));
            }
            let let_binding = rust.word(j.wrapping_sub(1)) == Some("let") || {
                rust.word(j.wrapping_sub(1)) == Some("mut")
                    && rust.word(j.wrapping_sub(2)) == Some("let")
            };
            let mut eq = j + 1;
            if let_binding && rust.punct(eq, ":") {
                while eq < at && !rust.punct(eq, "=") && !rust.punct(eq, ";") {
                    eq = rust.next(eq);
                }
            }
            let assign = rust.punct(eq, "=")
                && !rust.punct(eq + 1, "=")
                && !rust.punct(eq.wrapping_sub(1), "!")
                && (let_binding || matches!(rust.text(j.wrapping_sub(1)), ";" | "{" | "}"));
            if assign {
                return Some(Ok((eq + 1, rust.expression_end(eq))));
            }
        }
        None
    }

    /// What the value at occurrence `i` carries, given the occurrences' context start `from`.
    fn carried(&self, i: usize, from: usize, depth: usize) -> Result<Carry, Stop> {
        self.budget.charge_matches(1)?;
        if self.is_read(i) {
            return Ok(match self.rust.redaction_around(i, from) {
                Some(call) => Carry::Redacted(BTreeSet::from([call])),
                None => Carry::Raw,
            });
        }
        let Some(name) = self.local(i) else {
            return Ok(Carry::No);
        };
        if self.reader.receivers.contains(name) {
            return Ok(Carry::No);
        }
        let Some(write) = self.latest_write(name, i) else {
            return Ok(Carry::No);
        };
        let mut carry = match write {
            // A `Type { field: local }` pattern binds the raw field.
            Err(()) => Carry::Raw,
            Ok((start, end)) => {
                if depth >= MAX_DEPTH {
                    return Ok(Carry::Raw);
                }
                let mut inner = Carry::No;
                for j in start..end {
                    if self.is_read(j) || self.local(j).is_some_and(|n| n != name) {
                        let value = match self.rust.redaction_around(j, start) {
                            Some(call) => {
                                if matches!(self.carried(j, start, depth + 1)?, Carry::No) {
                                    Carry::No
                                } else {
                                    Carry::Redacted(BTreeSet::from([call]))
                                }
                            }
                            None => self.carried(j, start, depth + 1)?,
                        };
                        inner = inner.combine(value);
                    }
                }
                inner
            }
        };
        // Writes after the latest assignment: `name.truncate(n);` redacts in place; any other
        // method or compound assignment that takes a carried value makes the local raw.
        let after = match write {
            Ok((_, end)) => end,
            Err(()) => self.reader.patterns.get(name).copied().unwrap_or(i),
        };
        for j in after..i {
            if self.rust.word(j) != Some(name) || self.rust.before(j, ".") {
                continue;
            }
            if self.rust.punct(j + 1, ".")
                && self.rust.word(j + 2) == Some("truncate")
                && self.rust.punct(j + 3, "(")
                && matches!(self.rust.text(j.wrapping_sub(1)), ";" | "{" | "}")
                && carry == Carry::Raw
            {
                carry = Carry::Redacted(BTreeSet::from([j + 2]));
            } else if self.rust.punct(j + 1, ".") && self.rust.punct(j + 3, "(") {
                let args = (j + 3, self.rust.close(j + 3));
                for k in args.0..args.1 {
                    if self.is_read(k) || self.local(k).is_some_and(|n| n != name) {
                        let value = self.carried(k, args.0, depth + 1)?;
                        if value != Carry::No {
                            carry = carry.combine(Carry::Raw);
                        }
                    }
                }
            } else if self.rust.punct(j + 1, "+") && self.rust.punct(j + 2, "=") {
                carry = carry.combine(Carry::Raw);
            }
        }
        Ok(carry)
    }

    /// The combined carry of every value in `range`.
    fn reach(&self, range: (usize, usize)) -> Result<Carry, Stop> {
        let mut carry = Carry::No;
        for i in range.0..range.1 {
            if self.is_read(i) || self.local(i).is_some() {
                carry = carry.combine(self.carried(i, range.0, 0)?);
                if carry == Carry::Raw {
                    break;
                }
            }
        }
        Ok(carry)
    }
}

/// An SQL `INSERT INTO t (cols)` or `UPDATE t SET col =` literal: the kind words and table.
fn sql_literal(raw: &str, field: &str) -> Option<SinkKind> {
    if !raw.starts_with(['"', 'r']) {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .collect();
    let insert = words.windows(2).position(|w| w == ["insert", "into"]);
    let (table, columns, is_insert) = if let Some(at) = insert {
        let table = (*words.get(at + 2)?).to_owned();
        let rest = &lower[lower.find("into")? + 4..];
        let open = rest.find('(')?;
        let list = &rest[open + 1..open + rest[open..].find(')')?];
        let columns: Vec<String> = list
            .split(',')
            .map(|c| c.trim().trim_matches('"').to_owned())
            .collect();
        (table, columns, true)
    } else {
        let at = words
            .windows(3)
            .position(|w| w[0] == "update" && w[2] == "set")?;
        let table = words[at + 1].to_owned();
        let rest = &lower[lower.find(" set")? + 4..];
        let columns: Vec<String> = rest
            .split(',')
            .filter_map(|part| part.split('=').next())
            .map(|c| c.trim().trim_matches('"').to_owned())
            .collect();
        (table, columns, false)
    };
    if columns.is_empty() || columns.iter().any(|c| !name_ok(c)) || !name_ok(&table) {
        return None;
    }
    let column = columns.iter().any(|c| *c == field.to_ascii_lowercase());
    Some(if is_insert {
        SinkKind::SqlInsert { table, column }
    } else {
        SinkKind::SqlUpdate { table, column }
    })
}

/// A sink shape at `i`: its kind and the argument ranges its value must reach.
fn sink(rust: &Rust<'_, '_>, i: usize, field: &str) -> Option<(SinkKind, Vec<(usize, usize)>)> {
    let word = rust.word(i)?;
    // `[sqlx::]query[_as|_scalar]("INSERT ...")` with the value in a `.bind(...)` of the chain.
    if matches!(word, "query" | "query_as" | "query_scalar")
        && rust.punct(i + 1, "(")
        && !rust.before(i, ".")
        && (rust.close(i + 1) == i + 3 || rust.close(i + 1) == i + 4 && rust.punct(i + 3, ","))
        && let Some(literal) = rust.tokens.get(i + 2)
        && matches!(literal.kind, Kind::Literal | Kind::Opaque)
        && let Some(kind) = sql_literal(literal.raw, field)
    {
        let mut binds = Vec::new();
        let mut at = rust.next(i + 1);
        while rust.punct(at, ".") && rust.word(at + 1).is_some() && rust.punct(at + 2, "(") {
            if rust.word(at + 1) == Some("bind") {
                binds.push((at + 2, rust.close(at + 2)));
            }
            at = rust.next(at + 2);
        }
        return (!binds.is_empty()).then_some((kind, binds));
    }
    if rust.punct(i + 1, "::")
        && let Some(callee) = rust.word(i + 2)
        && rust.punct(i + 3, "(")
    {
        let args = vec![(i + 3, rust.close(i + 3))];
        if word == "serde_json" && callee.starts_with("to_") && name_ok(callee) {
            return Some((SinkKind::Serialize(callee.to_owned()), args));
        }
        if callee == "to_vec" && name_ok(word) {
            return Some((SinkKind::ToVec(word.to_owned()), args));
        }
        if word == "fs" && callee == "write" {
            return Some((SinkKind::FsWrite("fs::write"), args));
        }
    }
    if word == "write_all" && rust.before(i, ".") && rust.punct(i + 1, "(") {
        return Some((SinkKind::WriteAll, vec![(i + 1, rust.close(i + 1))]));
    }
    if let Some(name) = LOG_MACROS.iter().find(|m| **m == word)
        && rust.punct(i + 1, "!")
        && matches!(rust.text(i + 2), "(" | "{" | "[")
    {
        let module = (i >= 2 && rust.punct(i - 1, "::"))
            .then(|| rust.word(i - 2))
            .flatten();
        let label = match (module, *name) {
            (None, name) => name,
            (Some("tracing"), name) => match name {
                "trace" => "tracing::trace",
                "debug" => "tracing::debug",
                "info" => "tracing::info",
                "warn" => "tracing::warn",
                "error" => "tracing::error",
                "event" => "tracing::event",
                _ => return None,
            },
            (Some("log"), name) => match name {
                "trace" => "log::trace",
                "debug" => "log::debug",
                "info" => "log::info",
                "warn" => "log::warn",
                "error" => "log::error",
                _ => return None,
            },
            _ => return None,
        };
        return Some((SinkKind::Log(label), vec![(i + 2, rust.close(i + 2))]));
    }
    None
}

/// A serializer whose single argument is exactly a typed parameter (`&param` or `param`).
fn whole_argument(rust: &Rust<'_, '_>, args: (usize, usize), receivers: &BTreeSet<&str>) -> bool {
    let inner: Vec<usize> = (args.0 + 1..args.1).collect();
    match inner.as_slice() {
        [one] => rust.word(*one).is_some_and(|w| receivers.contains(w)),
        [amp, one] => {
            rust.punct(*amp, "&") && rust.word(*one).is_some_and(|w| receivers.contains(w))
        }
        _ => false,
    }
}

fn reader_of<'a>(
    rust: &Rust<'_, 'a>,
    function: &Function,
    ty: &str,
    field: &str,
) -> Option<Reader<'a>> {
    let (fn_token, params, body) = rust.function(function)?;
    let mut receivers = rust.typed_parameters(params, ty);
    if rust.in_impl_of(fn_token, ty) && rust.word(params + 1).is_some_and(|w| w == "self")
        || rust.in_impl_of(fn_token, ty)
            && rust.punct(params + 1, "&")
            && (rust.word(params + 2) == Some("self")
                || rust.word(params + 2) == Some("mut") && rust.word(params + 3) == Some("self"))
    {
        receivers.insert("self");
    }
    // `Type { field[: local], .. }` patterns of a `let` or a match arm.
    let mut patterns = BTreeMap::new();
    for i in body.0 + 1..body.1 {
        if rust.word(i) != Some(field) {
            continue;
        }
        let Some(parent) = rust.tokens[i].parent else {
            continue;
        };
        let typed = parent > 0 && rust.word(parent - 1) == Some(ty) && rust.punct(parent, "{");
        let after = rust.next(parent);
        let bound = (rust.punct(after, "=") && !rust.punct(after + 1, "="))
            || rust.text(after) == "="
            || rust.punct(after, "=") && rust.punct(after + 1, ">");
        if !typed || !bound || !matches!(rust.text(i - 1), "{" | ",") {
            continue;
        }
        if rust.punct(i + 1, ":")
            && let Some(local) = rust.word(i + 2)
            && matches!(rust.text(i + 3), "," | "}")
        {
            patterns.insert(local, i + 2);
        } else if matches!(rust.text(i + 1), "," | "}") {
            patterns.insert(rust.text(i), i);
        }
    }
    let reader = Reader {
        receivers,
        patterns,
        body,
    };
    let walk_reads = (body.0 + 1..body.1).filter(|&i| {
        rust.word(i) == Some(field)
            && rust.before(i, ".")
            && !rust.punct(i + 1, "(")
            && i >= 2
            && rust
                .word(i - 2)
                .is_some_and(|recv| reader.receivers.contains(recv))
            && !rust.before(i - 2, ".")
    });
    // The index's use lines must still hold a typed read or pattern of the field.
    let lines: BTreeSet<u32> = walk_reads
        .map(|i| rust.line(i))
        .chain(reader.patterns.values().map(|&i| rust.line(i)))
        .collect();
    (!lines.is_empty() && function.lines.iter().any(|line| lines.contains(line))).then_some(reader)
}

/// The struct's field read through typed evidence in the indexed readers, and its sinks.
fn trace(
    evidence: &mut Evidence<'_>,
    budget: &ScanBudget<'_>,
    field: &Field,
    declaration: &Declaration,
    uses: &Uses,
) -> Option<Trace> {
    let mut contents: BTreeMap<String, String> = BTreeMap::new();
    let paths = std::iter::once(declaration.path.as_str())
        .chain(uses.functions.iter().map(|f| f.path.as_str()));
    for path in paths {
        if !contents.contains_key(path) {
            let text = evidence.load(path).ok()??;
            budget.charge_bytes(text.len()).ok()?;
            contents.insert(path.to_owned(), text);
        }
    }
    let digest: [u8; 32] = Sha256::digest(contents.get(&declaration.path)?.as_bytes()).into();
    if digest != declaration.content {
        return None;
    }
    let mut lexed = BTreeMap::new();
    for (path, content) in &contents {
        lexed.insert(path.as_str(), syntax::lex(content, budget.token().flag())?);
    }
    let mut result = Trace::default();
    for (path, tokens) in &lexed {
        let rust = Rust { tokens };
        for i in 0..tokens.len() {
            if rust.redaction_call(i) {
                result.redactions.insert(Site {
                    path: (*path).to_owned(),
                    line: rust.line(i),
                });
            }
        }
    }
    for entry in budget.iter(&uses.functions) {
        let function = entry.ok()?;
        let tokens = lexed.get(function.path.as_str())?;
        let rust = Rust { tokens };
        let Some(reader) = reader_of(&rust, function, &declaration.ty, &field.name) else {
            continue;
        };
        result.readers += 1;
        if result.readers > MAX_READERS {
            return None;
        }
        let walk = Walk {
            rust: &rust,
            reader: &reader,
            field: &field.name,
            budget,
        };
        let reader_at = Site {
            path: function.path.clone(),
            line: rust.line(reader.body.0),
        };
        for i in reader.body.0 + 1..reader.body.1 {
            let Some((kind, ranges)) = sink(&rust, i, &field.name) else {
                continue;
            };
            budget.charge_matches(1).ok()?;
            let whole = matches!(kind, SinkKind::Serialize(_) | SinkKind::ToVec(_))
                && ranges.len() == 1
                && whole_argument(&rust, ranges[0], &reader.receivers);
            let carry = if whole {
                if declaration.serde_skip.is_some() {
                    Carry::No
                } else {
                    Carry::Raw
                }
            } else {
                let mut carry = Carry::No;
                for range in &ranges {
                    carry = carry.combine(walk.reach(*range).ok()?);
                }
                carry
            };
            if carry == Carry::No && !(whole && declaration.serde_skip.is_some()) {
                continue;
            }
            let on_path = match &carry {
                Carry::Redacted(calls) => calls
                    .iter()
                    .map(|&call| Site {
                        path: function.path.clone(),
                        line: rust.line(call),
                    })
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
                _ => Vec::new(),
            };
            let at = Site {
                path: function.path.clone(),
                line: rust.line(i),
            };
            if !result
                .sinks
                .iter()
                .any(|s| s.at == at && s.kind == kind && s.whole == whole)
            {
                result.sinks.push(Sink {
                    at,
                    kind,
                    whole,
                    reader: function.name.clone(),
                    reader_at: reader_at.clone(),
                    on_path,
                });
            }
        }
    }
    result.sinks.sort_by(|a, b| a.at.cmp(&b.at));
    Some(result)
}

fn style(wiki: bool) -> CitationStyle {
    if wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    }
}

fn cite(text: &mut FactText, site: &Site, wiki: bool) -> Option<()> {
    text.push(&render_citation(
        &site.path,
        Some(LineAnchor {
            first: u64::from(site.line),
            through: None,
            outside: false,
        }),
        style(wiki),
    )?)
}

fn identifier(text: &mut FactText, value: &str) -> Option<()> {
    text.push(&render_token(TokenKind::Identifier, value)?)
}

fn number(text: &mut FactText, value: usize) -> Option<()> {
    let value = value.to_string();
    text.push(&render_token(TokenKind::Value, &value)?)
}

fn kind_text(text: &mut FactText, kind: &SinkKind) -> Option<()> {
    match kind {
        SinkKind::SqlInsert { table, column } | SinkKind::SqlUpdate { table, column } => {
            text.literal(if matches!(kind, SinkKind::SqlInsert { .. }) {
                "SQL INSERT into "
            } else {
                "SQL UPDATE of "
            })?;
            identifier(text, table)?;
            if *column {
                text.literal(" (a column named like the field)")?;
            }
        }
        SinkKind::Serialize(callee) => {
            text.literal("serialization serde_json::")?;
            identifier(text, callee)?;
        }
        SinkKind::ToVec(module) => {
            text.literal("serialization ")?;
            identifier(text, module)?;
            text.literal("::to_vec")?;
        }
        SinkKind::Log(label) => {
            text.literal("log ")?;
            identifier(text, label)?;
            text.literal("!")?;
        }
        SinkKind::FsWrite(_) => text.literal("file write fs::write")?,
        SinkKind::WriteAll => text.literal("file write write_all")?,
    }
    Some(())
}

fn render(
    field: &Field,
    declaration: &Declaration,
    uses: &Uses,
    traced: &Trace,
    limit: usize,
    wiki: bool,
) -> Option<FactText> {
    let sinks: Vec<&Sink> = traced
        .sinks
        .iter()
        .filter(|sink| name_ok(&sink.reader))
        .collect();
    if sinks.is_empty() {
        return None;
    }
    let mut text = FactText::new(limit);
    text.literal("Data-handling path (completed read)\nField: ")?;
    identifier(&mut text, &declaration.ty)?;
    text.literal(".")?;
    identifier(&mut text, &field.name)?;
    text.literal(" declared at ")?;
    cite(
        &mut text,
        &Site {
            path: declaration.path.clone(),
            line: declaration.line,
        },
        wiki,
    )?;
    text.literal(".\n")?;
    for sink in sinks.iter().take(MAX_SINKS) {
        text.literal("Sink: ")?;
        kind_text(&mut text, &sink.kind)?;
        text.literal(" at ")?;
        cite(&mut text, &sink.at, wiki)?;
        if sink.whole {
            text.literal(", serializing the whole ")?;
            identifier(&mut text, &declaration.ty)?;
        }
        text.literal(", in ")?;
        identifier(&mut text, &sink.reader)?;
        text.literal(" (")?;
        cite(&mut text, &sink.reader_at, wiki)?;
        text.literal(").\n")?;
        if sink.whole
            && let Some(line) = declaration.serde_skip
        {
            text.literal("  The serde skip at ")?;
            cite(
                &mut text,
                &Site {
                    path: declaration.path.clone(),
                    line,
                },
                wiki,
            )?;
            text.literal(" omits the field from this serialization.\n")?;
            continue;
        }
        if sink.on_path.is_empty() {
            text.literal("  On this path: no redaction on this path.\n")?;
        } else {
            for site in &sink.on_path {
                text.literal(
                    "  On this path: every value reaching the sink passed the redaction call at ",
                )?;
                cite(&mut text, site, wiki)?;
                text.literal(".\n")?;
            }
        }
        if let Some(line) = declaration.serde_skip {
            text.literal("  The serde skip at ")?;
            cite(
                &mut text,
                &Site {
                    path: declaration.path.clone(),
                    line,
                },
                wiki,
            )?;
            text.literal(
                " applies to serializing the whole struct only and does not cover this sink.\n",
            )?;
        }
        let on: BTreeSet<&Site> = sink.on_path.iter().collect();
        let other: Vec<&Site> = traced
            .redactions
            .iter()
            .filter(|site| !on.contains(site))
            .collect();
        for site in other.iter().take(MAX_OTHER) {
            text.literal("  Redaction at ")?;
            cite(&mut text, site, wiki)?;
            text.literal(" is on a different path and does not cover this sink.\n")?;
        }
        if other.len() > MAX_OTHER {
            text.literal("  ")?;
            number(&mut text, other.len() - MAX_OTHER)?;
            text.literal(" more redaction call(s) are on other paths.\n")?;
        }
    }
    if sinks.len() > MAX_SINKS {
        number(&mut text, sinks.len() - MAX_SINKS)?;
        text.literal(" more sink(s) are not listed.\n")?;
    }
    text.literal("Condition: traced syntactically through ")?;
    number(&mut text, traced.readers)?;
    text.literal(
        " reading function(s) that the index's use list names, with typed receivers only",
    )?;
    if uses.untraced > 0 {
        text.literal("; ")?;
        number(&mut text, uses.untraced)?;
        text.literal(" other use(s) outside Rust functions were not traced")?;
    }
    text.literal("; uses the index did not list, calls into other functions, whole-body captures and retention after storage are not traced.")?;
    Some(text)
}

async fn index_uses(cx: &Context<'_>, index: &str, field: &str, deadline: Instant) -> Option<Uses> {
    let mut args = Map::new();
    args.insert("query".into(), json!(field));
    args.insert("kind".into(), json!(FindKind::Uses));
    args.insert("limit".into(), json!(MAX_USES));
    args.insert("assist_hook".into(), json!(true));
    if let Some(profile) = &cx.profile {
        args.insert("assist_profile".into(), json!(profile));
    }
    let result = super::read_within(
        cx,
        index,
        "airk_find_code",
        args,
        deadline.saturating_duration_since(Instant::now()),
    )
    .await?;
    let reply: FindReply = serde_json::from_value(super::tool_reply(&result, FIND_SCHEMA)?).ok()?;
    uses_of(reply, field)
}

pub(super) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    if !eligible(cx.s, returned) {
        return None;
    }
    let ticket = cx.ticket.as_ref()?;
    let (spec, slot_id) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::DataHandling, root)?;
        let TaskPayload::DataHandling(spec) = slot.payload else {
            return None;
        };
        (spec.clone(), slot.id)
    };
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let Some(field) = Field::parse(&spec) else {
        return nothing();
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)
    else {
        return nothing();
    };
    let cutoff = job.deadline();
    let limits = ScanLimits {
        matches: MAX_WORK,
        bytes: MAX_TOTAL_BYTES as usize,
    };
    let (root_path, read_field, observed) =
        (Path::new(root).to_owned(), field.clone(), returned.to_vec());
    let Ok(Some(declaration)) = job
        .blocking(limits, move |budget| {
            prepare(&root_path, &read_field, &observed, budget)
        })
        .await
    else {
        return nothing();
    };
    let Ok(Some(uses)) = job
        .search(Box::pin(index_uses(cx, index, &field.name, cutoff)))
        .await
    else {
        return nothing();
    };
    let (root_path, wording) = (Path::new(root).to_owned(), cx.wording);
    let Ok(Some(fact)) = job
        .blocking(limits, move |budget| {
            let mut evidence = Evidence::open(
                &root_path,
                budget.token(),
                read_limits(1 + MAX_READER_FILES),
            )
            .ok()?;
            let traced = trace(&mut evidence, budget, &field, &declaration, &uses)?;
            let text = render(
                &field,
                &declaration,
                &uses,
                &traced,
                wording.max_bytes,
                wording.wiki,
            )?;
            text.finish(evidence.verify_cited(&root_path)?)
        })
        .await
    else {
        return nothing();
    };
    let digest = framed_digest(
        b"data-sinks/2",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let reply = admit_after_read(
        cx,
        &format!("data-sinks:{digest}"),
        fact,
        cutoff,
        |sessions| {
            sessions
                .task_slot(cx.key, TaskKind::DataHandling, root)
                .is_some_and(|slot| slot.id == slot_id)
        },
    );
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}
