// SPDX-License-Identifier: Apache-2.0
//! C8, decision A35: which independent source could justify a failing expectation.
//!
//! After an explicit `update_expectation` request and a completed read of a Rust or C# file, the
//! returned lines are lexed once: comments are blanked and string literals become markers, so
//! neither can shape an assertion. The first equality assertion whose whole span lies inside the
//! returned, still-matching lines is the expectation. Only equality shapes count (`assert_eq!`,
//! `debug_assert_eq!`, `Assert.Equal`, `Assert.AreEqual`, `assert!(a == b)` and non-negated
//! `expect(..).to_equal`-style matchers); inequality, negation and compound conditions deliver
//! nothing.
//!
//! The expected operand must be a bare name bound, through `for (..) in TABLE` or a chain of at
//! most two `let` bindings, to exactly one named `const` or `static` table whose lines are also
//! inside the returned lines; its two-literal rows are the expected rows. An expected operand that
//! is itself a call is compared with the function under test instead, and counts as the same
//! source only when each side's definition in the file has one direct callee and the callees
//! agree. The function under test is the first call of the first operand; it must have exactly one
//! live definition (a qualifier such as `legacy::` selects among definitions by file or folder
//! name), read from the working folder at the indexed line.
//!
//! A Markdown, JSON or YAML file is an independent source only through an authority shape: a
//! Markdown table row with the key and the value as whole cells, or a JSON or YAML `key: value`
//! line. Negated or note wording on the line, test, fixture, snapshot and archive paths, generated
//! headers and files a C2-recognized generator names are not sources. A failed index search or
//! provenance check, a missing or oversized candidate, or a truncated search never yields the
//! statement that no independent source exists.
//!
//! Output names `path:line` locations and the expectation's own values, never prose.

use super::behavior::syntax::{Kind, lex_with_budget, name_shadowed, rust_conditional_ranges};
use super::budget::{Resolution, ScanBudget, ScanLimits, checked_usize};
use super::claims::{MAX_DOC_BYTES, safe_path};
use super::evidence::{Evidence, ReadFailure, ReadLimits};
use super::proposals::{find, secret};
use super::render::{
    AbsenceClaim, CitationStyle, ClaimText, LineAnchor, TokenKind, VerifiedFact, render_citation,
    render_token,
};
use super::search::{CompleteSearch, FindReply, SearchCompleteness, classify};
use super::text::{
    DataKey, HeaderSyntax, OperandKind, OperandSpan, TextFormat, generated_header, span_range,
    structural_spans,
};
use super::{Context, HookReason, HookReply, admit_after_read, generated, projection};
use airk_core::agent_assist::{
    hook::Observation,
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
    tools::FindKind,
};
use airk_core::identity::framed_digest;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;
use tokio::time::Instant;

const MAX_SPAN_LINES: usize = 400;
const MAX_SEARCHES: usize = 4;
const MAX_GENERATOR_SEARCHES: usize = 3;
const MAX_SOURCES: usize = 3;
const MAX_SAME: usize = 3;
const MAX_REFS: usize = 6;
const MAX_ROWS: usize = 256;
const MAX_TABLE_LINES: usize = 320;
const MAX_TOKENS: usize = 4;
const MAX_VALUE_LEN: usize = 32;
const MAX_CALL_LINES: usize = 8;
const MAX_CALL_BYTES: usize = 2048;
const MAX_BODY_LINES: usize = 30;
const MAX_BINDING_LINES: usize = 80;
const SEARCH_LIMIT: usize = 16;
const DEFINITION_LIMIT: usize = 8;
const GENERATOR_LIMIT: usize = 8;
const LOOKUP_SCAN: ScanLimits = ScanLimits {
    matches: 2_048,
    bytes: 128 * 1024,
};
const SCAN: ScanLimits = ScanLimits {
    matches: 200_000,
    bytes: 8 * 1024 * 1024,
};
const READS: ReadLimits = ReadLimits {
    files: 16,
    file_bytes: MAX_DOC_BYTES,
    total_bytes: 2 * 1024 * 1024,
};
const SOURCE_EXTENSIONS: [&str; 6] = ["md", "markdown", "mdx", "json", "yaml", "yml"];
const ASSERTIONS: [&str; 7] = [
    "debug_assert_eq!(",
    "assert_eq!(",
    "assert!(",
    "Assert.Equal(",
    "Assert.AreEqual(",
    "Assert.True(",
    "expect(",
];
const MATCHERS: [&str; 8] = [
    "to_be",
    "to_equal",
    "toBe",
    "toEqual",
    "toStrictEqual",
    "Be",
    "Equal",
    "BeEquivalentTo",
];
/// Calls that adapt a value rather than produce it.
const ADAPTERS: [&str; 44] = [
    "Some",
    "Ok",
    "Err",
    "Box",
    "Vec",
    "String",
    "format",
    "vec",
    "from",
    "into",
    "to_string",
    "to_owned",
    "clone",
    "as_str",
    "as_ref",
    "as_deref",
    "unwrap",
    "unwrap_or",
    "expect",
    "collect",
    "iter",
    "new",
    "default",
    "len",
    "get",
    "first",
    "last",
    "map",
    "cloned",
    "copied",
    "is_some",
    "is_none",
    "is_ok",
    "is_err",
    "trim",
    "lines",
    "split",
    "join",
    "parse",
    "to_vec",
    "contains",
    "ToString",
    "Count",
    "Length",
];
const KEYWORDS: [&str; 12] = [
    "if", "match", "while", "for", "return", "fn", "let", "mut", "in", "as", "ref", "move",
];
/// Path components that mark tests, fixtures, snapshots and superseded material.
const EXCLUDED_DIRECTORIES: [&str; 11] = [
    "tests",
    "test",
    "fixtures",
    "fixture",
    "testdata",
    "snapshots",
    "__snapshots__",
    "archive",
    "archived",
    "deprecated",
    "legacy",
];
/// Wording that makes a line a note or a prohibition rather than a rule.
const DISQUALIFIERS: [&str; 12] = [
    "not",
    "never",
    "no",
    "don't",
    "avoid",
    "deprecated",
    "obsolete",
    "instead",
    "previously",
    "formerly",
    "old",
    "superseded",
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    key: Option<String>,
    value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Located {
    path: String,
    line: u32,
    call: String,
    qualifier: Option<String>,
    rows: Vec<Row>,
    /// A call in the expected operand, when that operand is itself a computed value.
    other_call: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct Source {
    path: String,
    line: u32,
    tokens: Vec<String>,
    covered: usize,
}

#[derive(Debug, PartialEq, Eq)]
struct Same {
    path: String,
    line: u32,
    call: String,
}

#[derive(Default)]
struct Inputs {
    definitions: Vec<(String, u32)>,
    refs: Vec<(String, u32)>,
    candidates: Vec<String>,
    generators: BTreeMap<String, Vec<String>>,
    /// Every required search ran and candidate limits did not omit evidence.
    complete: bool,
    complete_page: Option<(FindReply, usize)>,
}

impl Inputs {
    fn observe_search(&mut self, reply: &FindReply, limit: usize) -> bool {
        let complete = matches!(classify(reply, limit), SearchCompleteness::Complete(_));
        self.complete &= complete;
        if self.complete {
            self.complete_page = Some((reply.clone(), limit));
        }
        complete
    }

    fn absence_proof(&self) -> Option<CompleteSearch<'_>> {
        let (reply, limit) = self.complete_page.as_ref().filter(|_| self.complete)?;
        match classify(reply, *limit) {
            SearchCompleteness::Complete(proof) => Some(proof),
            SearchCompleteness::Incomplete => None,
        }
    }
}

#[derive(Clone, Copy)]
struct Style {
    wiki: bool,
    prefix: bool,
    max_bytes: usize,
}

fn ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

// ---------------------------------------------------------------------------------------------
// Lexing: comments blanked and literals out of the way, with line structure preserved.

const MARK_OPEN: char = '\u{2}';
const MARK_CLOSE: char = '\u{3}';

struct Masked {
    text: String,
    literals: Vec<String>,
}

fn source_format(path: &str) -> Option<TextFormat> {
    match extension(path) {
        "rs" => Some(TextFormat::Rust),
        "cs" => Some(TextFormat::CSharp),
        _ => None,
    }
}

/// Interpret only string operands recognized by the shared structural scanner.
fn literal_body<'s>(operand: &OperandSpan<'s>) -> Option<&'s str> {
    let text = operand.text;
    if text.contains(['\r', '\n']) {
        return None;
    }
    let body = match operand.kind {
        OperandKind::RustString if text.starts_with('r') => {
            let (hashes, body) = text[1..].split_once('"')?;
            if !hashes.bytes().all(|byte| byte == b'#') {
                return None;
            }
            body.strip_suffix(hashes)?.strip_suffix('"')?
        }
        OperandKind::RustString => text.strip_prefix('"')?.strip_suffix('"')?,
        OperandKind::CSharpString {
            interpolated: false,
            ..
        } => text,
        _ => return None,
    };
    (!body.contains(['"', '\\'])).then_some(body)
}

fn lex(text: &str, format: TextFormat, budget: &ScanBudget<'_>) -> Option<Masked> {
    // A projected table with missing conditional rows cannot establish its
    // total. Hidden branches could also change which expected binding is live.
    let raw = match format {
        TextFormat::Rust if rust_conditional_ranges(text, budget)?.is_empty() => "r#",
        TextFormat::CSharp => {
            let bound = usize::try_from(MAX_DOC_BYTES).ok()?;
            for chunk in budget.byte_chunks(text.as_bytes(), bound).ok()? {
                if chunk.ok()?.contains(&b'#') {
                    return None;
                }
            }
            "@"
        }
        _ => return None,
    };
    let spans = structural_spans(text.as_bytes(), format, budget).ok()?;
    for item in budget.iter(&spans.live) {
        // Only live code can contribute an identifier prefix.
        if item.ok()?.text.contains(raw) {
            return None;
        }
    }
    let mut literals = Vec::new();
    let text = projection::assemble(&spans, budget, |operand| {
        let Some(body) = literal_body(operand) else {
            return Some(" ".to_owned());
        };
        let marker = format!("{MARK_OPEN}{}{MARK_CLOSE}", literals.len());
        budget.charge_bytes(body.len()).ok()?;
        literals.push(body.to_owned());
        Some(marker)
    })?;
    Some(Masked { text, literals })
}

/// The literals marked inside one masked operand, in order.
fn operand_literals<'a>(
    operand: &str,
    literals: &'a [String],
    budget: &ScanBudget<'_>,
) -> Option<Vec<&'a str>> {
    let mut found = Vec::new();
    let mut rest = operand;
    while let Some(open) = rest.find(MARK_OPEN) {
        budget.charge_matches(1).ok()?;
        let after = &rest[open + MARK_OPEN.len_utf8()..];
        let Some(close) = after.find(MARK_CLOSE) else {
            break;
        };
        if let Some(text) = checked_usize(&after[..close]).and_then(|n| literals.get(n)) {
            found.push(text.as_str());
        }
        rest = &after[close + MARK_CLOSE.len_utf8()..];
    }
    Some(found)
}

/// A literal that can be an expected value: short, plain, renderable, never credential-like and
/// not so common that it would match anything.
fn value_literal(text: &str) -> bool {
    (3..=MAX_VALUE_LEN).contains(&text.chars().count())
        && !secret(text)
        && render_token(TokenKind::Value, text).is_some()
        && !text.bytes().all(|b| b.is_ascii_digit())
        && !matches!(
            text.to_ascii_lowercase().as_str(),
            "true" | "false" | "null" | "none" | "some" | "ok" | "error"
        )
}

/// Split masked call text at the top-level commas up to the closing parenthesis; also returns
/// what follows the parenthesis.
fn split_args<'a>(masked: &'a str, budget: &ScanBudget<'_>) -> Option<(Vec<String>, &'a str)> {
    let mut depth = 0usize;
    let mut args = Vec::new();
    let mut start = 0;
    for item in budget.iter(masked.char_indices()) {
        let (at, c) = item.ok()?;
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                if depth == 0 {
                    if c != ')' {
                        return None;
                    }
                    let last = masked[start..at].trim();
                    if !last.is_empty() {
                        args.push(last.to_owned());
                    }
                    return Some((args, &masked[at + 1..]));
                }
                depth -= 1;
            }
            ',' if depth == 0 => {
                if args.len() == 15 {
                    return None;
                }
                args.push(masked[start..at].trim().to_owned());
                start = at + 1;
            }
            _ => {}
        }
    }
    None
}

/// Split one masked condition at its single top-level `==`. Negation, `!=` and compound
/// conditions are not equality assertions.
fn split_comparison(masked: &str, budget: &ScanBudget<'_>) -> Option<(String, String)> {
    let text = masked.trim();
    if text.starts_with('!') {
        return None;
    }
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut found = None;
    let mut at = 0;
    while at + 1 < bytes.len() {
        budget.charge_matches(1).ok()?;
        match bytes[at] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'!' if depth == 0 && bytes[at + 1] == b'=' => return None,
            b'&' | b'|' if depth == 0 && bytes[at + 1] == bytes[at] => return None,
            b'=' if depth == 0 && bytes[at + 1] == b'=' => {
                let before = at.checked_sub(1).map(|n| bytes[n]);
                if !matches!(before, Some(b'=' | b'!' | b'<' | b'>')) {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(at);
                    at += 2;
                    continue;
                }
            }
            _ => {}
        }
        at += 1;
    }
    let at = found?;
    Some((
        text[..at].trim().to_owned(),
        text[at + 2..].trim().to_owned(),
    ))
}

/// Identifiers in masked text with whether each is a method (after `.`) and whether it is called
/// or invoked as a macro.
fn idents<'a>(masked: &'a str, budget: &ScanBudget<'_>) -> Option<Vec<(&'a str, bool, bool)>> {
    let bytes = masked.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        budget.charge_matches(1).ok()?;
        if bytes[at].is_ascii_alphabetic() || bytes[at] == b'_' {
            let start = at;
            while at < bytes.len() && ident_byte(bytes[at]) {
                at += 1;
            }
            let method = start > 0 && bytes[start - 1] == b'.';
            let called = bytes.get(at) == Some(&b'(')
                || (bytes.get(at) == Some(&b'!') && bytes.get(at + 1) != Some(&b'='));
            found.push((&masked[start..at], method, called));
        } else {
            at += 1;
        }
    }
    Some(found)
}

/// Names that are called in a masked operand, in order, with any `path::` qualifier directly
/// before them.
fn calls(masked: &str, budget: &ScanBudget<'_>) -> Option<Vec<(String, Option<String>)>> {
    let bytes = masked.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        budget.charge_matches(1).ok()?;
        if bytes[at].is_ascii_alphabetic() || bytes[at] == b'_' {
            let start = at;
            while at < bytes.len() && ident_byte(bytes[at]) {
                at += 1;
            }
            let name = &masked[start..at];
            if bytes.get(at) == Some(&b'(')
                && !ADAPTERS.contains(&name)
                && !KEYWORDS.contains(&name)
                && (3..=64).contains(&name.len())
                && !secret(name)
            {
                let qualifier = (start >= 2 && &bytes[start - 2..start] == b"::").then(|| {
                    let end = start - 2;
                    let mut begin = end;
                    while begin > 0 && ident_byte(bytes[begin - 1]) {
                        begin -= 1;
                    }
                    masked[begin..end].to_owned()
                });
                found.push((name.to_owned(), qualifier.filter(|q| !q.is_empty())));
            }
        } else {
            at += 1;
        }
    }
    Some(found)
}

// ---------------------------------------------------------------------------------------------
// The expectation.

struct Assertion {
    rust_macro: Option<&'static str>,
    actual: String,
    expected: String,
    /// The line index where the whole assertion ends.
    last: usize,
}

/// The first recognized equality assertion that starts on `lines[index]` of the masked file.
fn assertion_at(
    lines: &[&str],
    index: usize,
    literals: &[String],
    budget: &ScanBudget<'_>,
) -> Option<Assertion> {
    let line = *lines.get(index)?;
    let (name, at) = ASSERTIONS.iter().find_map(|name| {
        let at = line.find(name)?;
        let before = line.as_bytes()[..at].last().copied();
        (!before.is_some_and(|b| ident_byte(b) || b == b'.')).then_some((*name, at))
    })?;
    let mut text = line[at + name.len()..].to_owned();
    for item in budget.iter(lines.iter().skip(index + 1).take(MAX_CALL_LINES - 1)) {
        let next = item.ok()?;
        text.push('\n');
        text.push_str(next);
        if text.len() > MAX_CALL_BYTES {
            break;
        }
    }
    let end = (0..=MAX_CALL_BYTES.min(text.len()))
        .rev()
        .find(|n| text.is_char_boundary(*n))?;
    let text = &text[..end];
    let (args, rest) = split_args(text, budget)?;
    let mut consumed = text.len() - rest.len();
    let (actual, expected) = if name.starts_with("Assert.") && name != "Assert.True(" {
        let [first, second, ..] = args.as_slice() else {
            return None;
        };
        // xunit orders the expected value first: the call decides which operand is the result.
        let first_plain = calls(first, budget)?.is_empty()
            && !operand_literals(first, literals, budget)?.is_empty();
        if first_plain && !calls(second, budget)?.is_empty() {
            (second.clone(), first.clone())
        } else {
            (first.clone(), second.clone())
        }
    } else if name.ends_with("assert_eq!(") {
        let [first, second, ..] = args.as_slice() else {
            return None;
        };
        (first.clone(), second.clone())
    } else if name == "expect(" {
        let (matcher, at) = MATCHERS.iter().find_map(|m| {
            let at = rest.find(&format!(".{m}("))?;
            let between = rest[..at].to_ascii_lowercase();
            (between.len() <= 16 && !between.contains("not")).then_some((*m, at))
        })?;
        let tail = &rest[at + matcher.len() + 2..];
        let (expected, after) = split_args(tail, budget)?;
        consumed = text.len() - after.len();
        (args.first()?.clone(), expected.first()?.clone())
    } else {
        let [condition, ..] = args.as_slice() else {
            return None;
        };
        split_comparison(condition, budget)?
    };
    let last = index + text[..consumed].matches('\n').count();
    Some(Assertion {
        rust_macro: name.strip_suffix("!("),
        actual,
        expected,
        last,
    })
}

fn bare_name(operand: &str) -> bool {
    let operand = operand.trim_start_matches(['*', '&']).trim();
    !operand.is_empty()
        && operand.as_bytes()[0].is_ascii_alphabetic()
        && operand.bytes().all(ident_byte)
}

fn is_fn_head(line: &str) -> bool {
    line.contains('(') && line.split_whitespace().any(|word| word == "fn")
}

/// The statement starting at `lines[at]`, up to its `;` or `{`.
fn statement_of(lines: &[&str], at: usize, budget: &ScanBudget<'_>) -> Option<String> {
    let mut out = String::new();
    for item in budget.iter(lines.iter().skip(at).take(6)) {
        let line = item.ok()?;
        if let Some(end) = line.find([';', '{']) {
            // The parser proves only one statement. The unread tail could
            // overwrite its binding before the assertion on the next line.
            if !line[end + 1..].trim().is_empty() {
                return None;
            }
            out.push_str(&line[..end]);
            return Some(out);
        }
        out.push_str(line);
        out.push(' ');
    }
    Some(out)
}

/// Resolve only the nearest simple binding. Any intervening mention can be a
/// rebind, even when an assignment, destructure or condition wraps across lines.
fn binding_of(
    lines: &[&str],
    before: usize,
    name: &str,
    budget: &ScanBudget<'_>,
) -> Option<(usize, String)> {
    let floor = before.saturating_sub(MAX_BINDING_LINES);
    for item in budget.iter((floor..before).rev()) {
        let index = item.ok()?;
        let line = lines.get(index)?.trim_start();
        if is_fn_head(line) || line.contains('}') {
            return None;
        }
        if !token_in(line, name, budget)? {
            continue;
        }
        let statement = statement_of(lines, index, budget)?;
        let statement = statement.trim_start();
        let expression = if let Some(rest) = statement.strip_prefix("let ") {
            let (pattern, rhs) = rest.split_once('=')?;
            (pattern.trim() == name).then_some(rhs)?
        } else {
            let (pattern, iterable) = statement.strip_prefix("for ")?.split_once(" in ")?;
            let (key, value) = pattern
                .trim()
                .strip_prefix('(')?
                .strip_suffix(')')?
                .split_once(',')?;
            // This one table-loop shape has a known positional binding for
            // its value. No other destructuring is followed.
            let key = key.trim();
            (bare_name(key) && key.bytes().all(ident_byte) && value.trim() == name)
                .then_some(iterable)?
        };
        return Some((index, expression.to_owned()));
    }
    None
}

/// The line span `(first, last)` of the one `const` or `static` table named `name`.
fn table_span(lines: &[&str], name: &str, budget: &ScanBudget<'_>) -> Option<(usize, usize)> {
    let mut start = None;
    let heads = [
        format!("const {name}:"),
        format!("const {name} ="),
        format!("static {name}:"),
        format!("static {name} ="),
    ];
    for item in budget.iter(lines.iter().enumerate()) {
        let (index, line) = item.ok()?;
        if heads.iter().any(|head| line.contains(head)) && start.replace(index).is_some() {
            return None;
        }
    }
    let start = start?;
    let (mut depth, mut opened, mut after_equals) = (0i32, false, false);
    for item in budget.iter(lines.iter().enumerate().skip(start).take(MAX_TABLE_LINES)) {
        let (offset, line) = item.ok()?;
        for ch in budget.iter(line.chars()) {
            let ch = ch.ok()?;
            if !after_equals {
                after_equals = ch == '=';
                continue;
            }
            match ch {
                '[' | '(' | '{' => {
                    depth += 1;
                    opened = true;
                }
                ']' | ')' | '}' => depth -= 1,
                ';' if opened && depth <= 0 => return Some((start, offset)),
                _ => {}
            }
        }
    }
    None
}

/// Every named table reachable from `expression` through at most two local bindings.
fn tables_in(
    lines: &[&str],
    before: usize,
    expression: &str,
    depth: u8,
    out: &mut BTreeSet<String>,
    budget: &ScanBudget<'_>,
) -> Option<()> {
    for item in budget.iter(idents(expression, budget)?) {
        let (name, method, called) = item.ok()?;
        if method || called || KEYWORDS.contains(&name) {
            continue;
        }
        let constant = name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
            && name.bytes().any(|b| b.is_ascii_uppercase());
        if constant {
            if table_span(lines, name, budget).is_some() {
                if !unambiguous_name(lines, name, true, budget)? {
                    return None;
                }
                out.insert(name.to_owned());
            }
        } else if depth < 2
            && let Some((bound_at, next)) = binding_of(lines, before, name, budget)
        {
            tables_in(lines, bound_at, &next, depth + 1, out, budget)?;
        }
    }
    Some(())
}

/// Rows of a table: a parenthesized tuple with at least two usable literals; the first literal is
/// the row's key and the last its value.
fn rows_in(lines: &[&str], literals: &[String], budget: &ScanBudget<'_>) -> Option<Vec<Row>> {
    let mut rows = Vec::new();
    for item in budget.iter(lines) {
        let line = item.ok()?;
        if !line.trim().starts_with('(') {
            continue;
        }
        let usable: Vec<&str> = operand_literals(line, literals, budget)?
            .into_iter()
            .filter(|l| value_literal(l))
            .collect();
        if let (Some(key), Some(value)) = (usable.first(), usable.last())
            && key != value
        {
            if rows.len() == MAX_ROWS {
                return None;
            }
            rows.push(Row {
                key: Some((*key).to_owned()),
                value: (*value).to_owned(),
            });
        }
    }
    Some(rows)
}

/// The expected rows of one assertion, or the computed call that stands in for them. `None` when
/// the expected operand binds to no single named table inside the returned lines.
fn expectation_of(
    assertion: &Assertion,
    literals: &[String],
    lines: &[&str],
    index: usize,
    numbers: &BTreeSet<u32>,
    call: &str,
    budget: &ScanBudget<'_>,
) -> Option<(Vec<Row>, Option<String>)> {
    let other = calls(&assertion.expected, budget)?
        .into_iter()
        .map(|(name, _)| name)
        .find(|name| name != call);
    if other.is_some() {
        return Some((Vec::new(), other));
    }
    if !bare_name(&assertion.expected) {
        return None;
    }
    let name = assertion.expected.trim_start_matches(['*', '&']).trim();
    let line = lines[index];
    let assertion_start = ASSERTIONS
        .iter()
        .filter_map(|marker| line.find(marker))
        .min()?;
    if token_in(&line[..assertion_start], name, budget)? {
        return None;
    }
    let (bound_at, binding) = binding_of(lines, index, name, budget)?;
    let mut found = BTreeSet::new();
    tables_in(lines, bound_at, &binding, 1, &mut found, budget)?;
    budget.checkpoint().ok()?;
    let mut found = found.into_iter();
    let table = found.next()?;
    if found.next().is_some() {
        return None;
    }
    let (first, last) = table_span(lines, &table, budget)?;
    if !(first..=last).all(|i| u32::try_from(i + 1).is_ok_and(|n| numbers.contains(&n))) {
        return None;
    }
    let rows = rows_in(&lines[first..=last], literals, budget)?;
    (!rows.is_empty()).then_some((rows, None))
}

fn read(ev: &mut Evidence<'_>, budget: &ScanBudget<'_>, path: &str) -> Option<String> {
    let text = ev.load(path).ok()??;
    budget.charge_bytes(text.len()).ok()?;
    Some(text)
}

/// The expectation in the returned lines of the Rust or C# file `doc`: the first equality
/// assertion whose whole span is inside them and whose expected side binds to one table.
fn locate_in(
    ev: &mut Evidence<'_>,
    budget: &ScanBudget<'_>,
    doc: &str,
    observed: &[Observation],
) -> Option<(Located, Masked)> {
    let text = read(ev, budget, doc)?;
    let mut spanned = Vec::new();
    for item in budget.iter(observed) {
        let item = item.ok()?;
        if item.path == doc {
            spanned.push(item.clone());
        }
    }
    let numbers = generated::observed_lines_bounded(&text, &spanned, budget)?;
    if numbers.len() > MAX_SPAN_LINES {
        return None;
    }
    let format = source_format(doc)?;
    let masked = lex(&text, format, budget)?;
    let located = {
        let lines = budget
            .iter(masked.text.split('\n'))
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        let mut chosen = None;
        for item in budget.iter(numbers.iter()) {
            let number = *item.ok()?;
            let index = (number as usize).checked_sub(1)?;
            let Some(assertion) = assertion_at(&lines, index, &masked.literals, budget) else {
                continue;
            };
            if !(index..=assertion.last)
                .all(|i| u32::try_from(i + 1).is_ok_and(|n| numbers.contains(&n)))
            {
                continue;
            }
            let Some((call, qualifier)) = calls(&assertion.actual, budget)?.into_iter().next()
            else {
                continue;
            };
            if !unambiguous_name(&lines, &call, true, budget)?
                || qualifier.as_deref().is_some_and(|qualifier| {
                    unambiguous_name(&lines, qualifier, true, budget) != Some(true)
                })
            {
                continue;
            }
            let Some((rows, other_call)) = expectation_of(
                &assertion,
                &masked.literals,
                &lines,
                index,
                &numbers,
                &call,
                budget,
            ) else {
                continue;
            };
            if matches!(format, TextFormat::Rust)
                && let Some(name) = assertion.rust_macro
                && super::behavior::syntax::name_shadowed(&text, name, budget)?
            {
                return None;
            }
            chosen = Some(Located {
                path: doc.to_owned(),
                line: number,
                call,
                qualifier,
                rows,
                other_call,
            });
            break;
        }
        chosen?
    };
    Some((located, masked))
}

/// The distinct values to search for, in order, capped, and whether any were left out.
fn values_of(rows: &[Row], budget: &ScanBudget<'_>) -> Option<(Vec<String>, bool)> {
    let mut values: Vec<String> = Vec::new();
    let mut cut = false;
    for row in budget.iter(rows) {
        let row = row.ok()?;
        if !values.contains(&row.value) {
            if values.len() < MAX_SEARCHES {
                values.push(row.value.clone());
            } else {
                cut = true;
            }
        }
    }
    Some((values, cut))
}

// ---------------------------------------------------------------------------------------------
// Sources.

fn extension(path: &str) -> &str {
    path.rsplit_once('.').map_or("", |(_, ext)| ext)
}

fn file_stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.split('.').next().unwrap_or(name)
}

/// A test, fixture, snapshot or archived file: named like one or inside such a folder.
fn test_like(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let stem = file_stem(&lower);
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    stem.ends_with("_test")
        || stem.ends_with("_tests")
        || stem.ends_with("-test")
        || stem.ends_with("-tests")
        || file_stem(path).ends_with("Test")
        || file_stem(path).ends_with("Tests")
        || stem.starts_with("test_")
        || name.contains(".test.")
        || name.contains(".spec.")
        || lower.contains("snapshot")
        || lower
            .rsplit('/')
            .skip(1)
            .any(|part| EXCLUDED_DIRECTORIES.contains(&part))
}

/// A path that could hold an independent source, before its content is read. Paths that cannot
/// be rendered, such as credential-shaped ones, are dropped here.
fn source_path(path: &str) -> bool {
    safe_path(path)
        && SOURCE_EXTENSIONS.contains(&extension(path))
        && !test_like(path)
        && render_token(TokenKind::Path, path).is_some()
}

fn token_in(line: &str, token: &str, budget: &ScanBudget<'_>) -> Option<bool> {
    let word = |b: u8| ident_byte(b) || b == b'-' || b == b'\'';
    let mut from = 0;
    while let Some(at) = line[from..].find(token) {
        budget.charge_matches(1).ok()?;
        let (start, end) = (from + at, from + at + token.len());
        let before = start == 0 || !word(line.as_bytes()[start - 1]);
        let after = end == line.len() || !word(line.as_bytes()[end]);
        if before && after {
            return Some(true);
        }
        from = end;
    }
    Some(false)
}

fn plain(cell: &str) -> &str {
    cell.trim().trim_matches(['`', '"', '\'', '*']).trim()
}

enum Witness<'a> {
    Table(&'a str),
    Pair(&'a str, &'a str),
}

impl Witness<'_> {
    fn states(&self, row: &Row, budget: &ScanBudget<'_>) -> Option<bool> {
        let Some(key) = row.key.as_deref() else {
            return Some(false);
        };
        let line = match self {
            Self::Pair(name, value) => return Some(*name == key && plain(value) == row.value),
            Self::Table(line) => line.trim(),
        };
        if !line.starts_with('|') || line.contains("\\|") {
            return Some(false);
        }
        let mut saw_key = false;
        let mut saw_value = false;
        for cell in budget.iter(line.split('|').map(plain)) {
            let cell = cell.ok()?;
            if cell == key && saw_value || cell == row.value && saw_key {
                return Some(true);
            }
            saw_key |= cell == key;
            saw_value |= cell == row.value;
        }
        Some(false)
    }
}

fn score_source<'a>(
    path: &str,
    evidence: impl IntoIterator<Item = (usize, Option<Witness<'a>>)>,
    rows: &[Row],
    budget: &ScanBudget<'_>,
) -> Option<Option<Source>> {
    let mut covered = vec![false; rows.len()];
    let mut best: Option<Source> = None;
    for item in budget.iter(evidence) {
        let (number, Some(witness)) = item.ok()? else {
            continue;
        };
        let mut count = 0;
        let mut tokens = Vec::new();
        for item in budget.iter(rows.iter().enumerate()) {
            let (index, row) = item.ok()?;
            if !witness.states(row, budget)? {
                continue;
            }
            covered[index] = true;
            count += 1;
            for token in budget.iter(row.key.iter().chain(std::iter::once(&row.value))) {
                let token = token.ok()?;
                if tokens.len() < MAX_TOKENS && !tokens.contains(token) {
                    tokens.push(token.clone());
                }
            }
        }
        if count != 0 && best.as_ref().is_none_or(|old| count > old.covered) {
            best = Some(Source {
                path: path.to_owned(),
                line: u32::try_from(number).ok()?,
                tokens,
                covered: count,
            });
        }
    }
    if let Some(best) = &mut best {
        best.covered = 0;
        for matched in budget.iter(covered) {
            best.covered += usize::from(matched.ok()?);
        }
    }
    Some(best)
}

/// Only live Markdown delimiters and the cells' intentional operands can form a table row.
fn corroboration(
    text: &str,
    path: &str,
    rows: &[Row],
    budget: &ScanBudget<'_>,
) -> Option<Option<Source>> {
    let format = match extension(path) {
        "json" => TextFormat::Json,
        "yaml" | "yml" => TextFormat::YamlSequences,
        _ => TextFormat::MarkdownProse,
    };
    let spans = structural_spans(text.as_bytes(), format, budget).ok()?;
    if !matches!(format, TextFormat::MarkdownProse) {
        return score_source(
            path,
            spans.values.iter().map(|value| {
                let witness = match value.path.last() {
                    Some(DataKey::Key(key)) => Some(Witness::Pair(key, value.text)),
                    _ => None,
                };
                (value.line, witness)
            }),
            rows,
            budget,
        );
    }

    let mut disqualified = BTreeSet::new();
    let prose = spans.live.iter().map(|span| (span.line, Some(span.text)));
    let operands = spans.operands.iter().map(|operand| {
        (
            operand.line,
            (operand.kind == OperandKind::InlineCode).then_some(operand.text),
        )
    });
    for item in budget.iter(prose.chain(operands)) {
        let (line, Some(text)) = item.ok()? else {
            continue;
        };
        let lower = text.to_ascii_lowercase();
        for word in budget.iter(DISQUALIFIERS) {
            if token_in(&lower, word.ok()?, budget)? {
                disqualified.insert(line);
                break;
            }
        }
    }
    let structure = projection::assemble(&spans, budget, |operand| {
        if operand.kind == OperandKind::InlineCode && !operand.text.contains(['\n', '|']) {
            Some(format!("\x60{}\x60", operand.text))
        } else {
            Some(" ".to_owned())
        }
    })?;
    score_source(
        path,
        structure.lines().enumerate().map(|(index, line)| {
            let number = index + 1;
            (
                number,
                (!disqualified.contains(&number)).then_some(Witness::Table(line)),
            )
        }),
        rows,
        budget,
    )
}

/// Refuse when live tokens allow the name to resolve to a different binding.
fn unambiguous_name(
    lines: &[&str],
    name: &str,
    allow_qualified: bool,
    budget: &ScanBudget<'_>,
) -> Option<bool> {
    let mut text = String::new();
    for item in budget.iter(lines) {
        let line = item.ok()?;
        budget.charge_bytes(line.len()).ok()?;
        text.push_str(line);
        text.push('\n');
    }
    let tokens = lex_with_budget(&text, budget)?;
    let at = |i: usize| {
        tokens.get(i).map_or("", |token| {
            if matches!(token.kind, Kind::Literal | Kind::Opaque) {
                ""
            } else {
                token.text
            }
        })
    };
    let mut proven_import = None;
    let mut proven_definition = None;
    for item in budget.iter(tokens.iter().enumerate()) {
        let (index, token) = item.ok()?;
        let current = at(index);
        if current == "use" {
            for part in budget.iter(index + 1..tokens.len()) {
                let part = part.ok()?;
                if at(part) == ";" {
                    break;
                }
                if matches!(at(part), "{" | "*") {
                    return Some(false);
                }
                if at(part) == name
                    && at(part + 1) == ";"
                    && (token.parent.is_some()
                        || part != index + 3
                        || at(index + 1) != "crate"
                        || at(index + 2) != "::"
                        || proven_import.replace(tokens[part].raw).is_some())
                {
                    return Some(false);
                }
            }
        }
        if current == "using"
            && (at(index + 1) == "static" || at(index + 1) == name && at(index + 2) == "=")
        {
            return Some(false);
        }
        if current != name {
            continue;
        }
        let previous = at(index.wrapping_sub(1));
        if matches!(
            previous,
            "as" | "mod" | "type" | "trait" | "struct" | "enum" | "class" | "record" | "union"
        ) || at(index + 1) == "="
            || at(index + 1) == ":" && !matches!(previous, "const" | "static")
            || matches!(previous, "<" | ",") && matches!(at(index + 1), ">" | ",")
        {
            return Some(false);
        }
        if (previous == "." || previous == "::" && !allow_qualified) && at(index + 1) == "(" {
            return Some(false);
        }
        if matches!(previous, "fn" | "const" | "static")
            && (token.parent.is_some() || proven_definition.replace(token.raw).is_some())
        {
            return Some(false);
        }
        let mut scope = token.parent;
        while let Some(open) = scope {
            budget.charge_matches(1).ok()?;
            if at(open) == "(" && at(tokens[open].close + 1) == "=" {
                return Some(false);
            }
            scope = tokens[open].parent;
        }
    }
    match (proven_import, proven_definition) {
        (Some(_), Some(_)) => Some(false),
        (None, None) => name_shadowed(&text, name, budget).map(|shadowed| !shadowed),
        (Some(binding), None) | (None, Some(binding)) => {
            // Exclude only the admitted top-level import or declaration.
            let range = span_range(&text, binding)?;
            let mut masked = text.into_bytes();
            masked[range].fill(b' ');
            name_shadowed(std::str::from_utf8(&masked).ok()?, name, budget)
                .map(|shadowed| !shadowed)
        }
    }
}

/// A C# reference can corroborate a call only when all mentions in the file
/// look like call expressions. A local method or parameter can own the name.
fn csharp_call_is_unambiguous(code: &str, name: &str, budget: &ScanBudget<'_>) -> Option<bool> {
    let tokens = lex_with_budget(code, budget)?;
    for item in budget.iter(tokens.iter().enumerate()) {
        let (i, token) = item.ok()?;
        if token.kind != Kind::Word || token.text != name {
            continue;
        }
        let previous = tokens.get(i.wrapping_sub(1))?.text;
        let opener = tokens.get(i + 1)?;
        if !matches!(
            previous,
            "{" | ";" | "(" | "," | "=" | "=>" | "return" | "await"
        ) || opener.text != "("
            || tokens
                .get(opener.close + 1)
                .is_some_and(|next| matches!(next.text, "{" | "=>"))
        {
            return Some(false);
        }
    }
    Some(true)
}

/// The one line index where `name` is defined as a function in the masked lines.
fn definition_line(lines: &[&str], name: &str, budget: &ScanBudget<'_>) -> Option<usize> {
    let matches = [format!("fn {name}("), format!("fn {name}<")];
    let mut found = None;
    for item in budget.iter(lines.iter().enumerate()) {
        let (index, line) = item.ok()?;
        if matches.iter().any(|pattern| line.contains(pattern)) && found.replace(index).is_some() {
            return None;
        }
    }
    found
}

/// The line and name of the one function `name`'s body calls directly. Two or more distinct
/// callees are no direct-call shape.
fn callee(lines: &[&str], name: &str, budget: &ScanBudget<'_>) -> Option<(u32, String)> {
    let start = definition_line(lines, name, budget)?;
    let indent = lines[start].len() - lines[start].trim_start().len();
    let mut found: Vec<String> = Vec::new();
    for item in budget.iter(lines.iter().skip(start + 1).take(MAX_BODY_LINES)) {
        let line = item.ok()?;
        if !line.trim().is_empty() && line.len() - line.trim_start().len() <= indent {
            break;
        }
        for item in budget.iter(calls(line, budget)?) {
            let (call, qualifier) = item.ok()?;
            if qualifier.is_some() {
                return None;
            }
            if !found.contains(&call) {
                found.push(call);
            }
        }
    }
    match found.as_slice() {
        [only]
            if unambiguous_name(lines, name, false, budget)?
                && unambiguous_name(lines, only, false, budget)? =>
        {
            Some((u32::try_from(start + 1).ok()?, only.clone()))
        }
        _ => None,
    }
}

/// The values of `other` and `under_test` derive from one source when `other` directly calls
/// `under_test`, or each directly calls the same single function.
fn shared_call(
    lines: &[&str],
    other: &str,
    under_test: &str,
    budget: &ScanBudget<'_>,
) -> Option<(u32, String)> {
    let (line, theirs) = callee(lines, other, budget)?;
    if theirs == under_test {
        return Some((line, theirs));
    }
    let (_, mine) = callee(lines, under_test, budget)?;
    (mine == theirs).then_some((line, mine))
}

/// The one definition of the function under test among the indexed ones.
fn select_definition(
    located: &Located,
    definitions: &[(String, u32)],
    budget: &ScanBudget<'_>,
) -> Option<(String, u32)> {
    let mut selected = None;
    let qualifier = located
        .qualifier
        .as_deref()
        .filter(|q| !matches!(*q, "self" | "Self" | "super" | "crate"));
    for item in budget.iter(definitions) {
        let (path, line) = item.ok()?;
        if qualifier.is_some_and(|q| {
            let directory = path.rsplit('/').nth(1);
            file_stem(path) != q && directory != Some(q)
        }) {
            continue;
        }
        if selected.is_some() {
            return None;
        }
        selected = Some((path.clone(), *line));
    }
    selected
}

struct Found {
    located: Located,
    definition: (String, u32),
    values: Vec<String>,
    keyed: usize,
    sources: Vec<Source>,
    same: Vec<Same>,
}

/// Rebuild the evidence from the working folder, then render it. Every cited path was read
/// through `ev` and is checked again before the fact is returned.
fn prepare_bounded(
    root: &Path,
    style: Style,
    doc: &str,
    observed: &[Observation],
    expected: &Located,
    inputs: &Inputs,
    budget: &ScanBudget<'_>,
) -> Option<VerifiedFact> {
    let mut ev = Evidence::open(root, budget.token(), READS).ok()?;
    let (located, masked) = locate_in(&mut ev, budget, doc, observed)?;
    if located != *expected {
        return None;
    }
    let definition = select_definition(&located, &inputs.definitions, budget)?;
    {
        let text = read(&mut ev, budget, &definition.0)?;
        let parsed = lex(&text, source_format(&definition.0)?, budget)?;
        let lines = budget
            .iter(parsed.text.split('\n'))
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        if !unambiguous_name(&lines, &located.call, true, budget)? {
            return None;
        }
        if definition_line(&lines, &located.call, budget).and_then(|at| u32::try_from(at + 1).ok())
            != Some(definition.1)
        {
            return None;
        }
    }
    let (values, cut) = values_of(&located.rows, budget)?;
    let mut rows = Vec::new();
    for row in budget.iter(&located.rows) {
        let row = row.ok()?;
        if values.contains(&row.value) {
            rows.push(row.clone());
        }
    }
    let mut definitive = !cut;
    let mut sources: Vec<Source> = Vec::new();
    for path in budget.iter(&inputs.candidates) {
        let path = path.ok()?;
        if !source_path(path) {
            continue;
        }
        let Some(generators) = inputs.generators.get(path) else {
            definitive = false;
            continue;
        };
        let text = match ev.load(path) {
            Ok(Some(text)) => text,
            Ok(None) | Err(ReadFailure::PerFile) => {
                definitive = false;
                continue;
            }
            Err(_) => return None,
        };
        budget.charge_bytes(text.len()).ok()?;
        let header = match extension(path) {
            "json" => HeaderSyntax::Slash,
            "yaml" | "yml" => HeaderSyntax::Hash,
            _ => HeaderSyntax::Html,
        };
        if generated_header(text.as_bytes(), header, budget)
            .ok()?
            .is_some()
        {
            continue;
        }
        let mut named = false;
        for generator in budget.iter(generators) {
            named |= generated::names_output(root, budget.token().flag(), generator.ok()?, path)?;
        }
        if named {
            continue;
        }
        if let Some(source) = corroboration(&text, path, &rows, budget)? {
            sources.push(source);
        }
    }
    sources
        .sort_by(|a, b| (usize::MAX - a.covered, &a.path).cmp(&(usize::MAX - b.covered, &b.path)));
    sources.truncate(MAX_SOURCES);

    let lines = budget
        .iter(masked.text.split('\n'))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let mut same: Vec<Same> = Vec::new();
    if let Some(other) = &located.other_call
        && let Some((line, call)) = shared_call(&lines, other, &located.call, budget)
    {
        same.push(Same {
            path: doc.to_owned(),
            line,
            call,
        });
    }
    for item in budget.iter(inputs.refs.iter().take(MAX_REFS)) {
        let (path, line) = item.ok()?;
        if same.len() >= MAX_SAME {
            break;
        }
        let at_assertion = path == doc && *line == located.line;
        let at_definition = (path.as_str(), *line) == (definition.0.as_str(), definition.1);
        if at_assertion
            || at_definition
            || !safe_path(path)
            || SOURCE_EXTENSIONS.contains(&extension(path))
            || same.iter().any(|s| s.path == *path && s.line == *line)
        {
            continue;
        }
        let text = match ev.load(path) {
            Ok(Some(text)) => text,
            Ok(None) | Err(ReadFailure::PerFile | ReadFailure::Unusable) => continue,
            Err(_) => return None,
        };
        budget.charge_bytes(text.len()).ok()?;
        let Some(format) = source_format(path) else {
            continue;
        };
        let Some(parsed) = lex(&text, format, budget) else {
            budget.checkpoint().ok()?;
            continue;
        };
        let number = (*line as usize).checked_sub(1)?;
        let lines = budget
            .iter(parsed.text.split('\n'))
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        if !unambiguous_name(&lines, &located.call, false, budget)?
            || matches!(format, TextFormat::CSharp)
                && !csharp_call_is_unambiguous(&parsed.text, &located.call, budget)?
        {
            continue;
        }
        let held = lines.get(number).copied();
        budget.checkpoint().ok()?;
        if let Some(held) = held
            && calls(held, budget)?
                .iter()
                .any(|(name, qualifier)| *name == located.call && qualifier.is_none())
        {
            same.push(Same {
                path: path.clone(),
                line: *line,
                call: located.call.clone(),
            });
        }
    }
    same.sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
    let keyed = rows.iter().filter(|row| row.key.is_some()).count();
    let found = Found {
        located,
        definition,
        values,
        keyed,
        sources,
        same,
    };
    let absence = if found.sources.is_empty() {
        if !definitive {
            return None;
        }
        Some(inputs.absence_proof()?)
    } else {
        None
    };
    let out = render(&found, style, budget, absence.as_ref())?;
    out.finish(ev.verify_cited(root)?)
}

fn quoted(out: &mut ClaimText, kind: TokenKind, text: &str) -> Option<()> {
    out.literal("`")?;
    out.push(&render_token(kind, text)?)?;
    out.literal("`")
}

fn quoted_list(out: &mut ClaimText, tokens: &[String], budget: &ScanBudget<'_>) -> Option<()> {
    for item in budget.iter(tokens.iter().enumerate()) {
        let (index, token) = item.ok()?;
        if index > 0 {
            out.literal(", ")?;
        }
        quoted(out, TokenKind::Value, token)?;
    }
    Some(())
}

fn render(
    found: &Found,
    style: Style,
    budget: &ScanBudget<'_>,
    absence: Option<&CompleteSearch<'_>>,
) -> Option<ClaimText> {
    let cs = if style.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    };
    let cite = |path: &str, line: u32| {
        render_citation(
            path,
            Some(LineAnchor {
                first: u64::from(line),
                through: None,
                outside: false,
            }),
            cs,
        )
    };
    let mut out = ClaimText::new(style.max_bytes);
    out.literal("Expectation ")?;
    out.push(&cite(&found.located.path, found.located.line)?)?;
    if style.prefix {
        out.literal(" (AIRK, read from the working folder)")?;
    }
    out.literal(": function under test ")?;
    quoted(&mut out, TokenKind::Identifier, &found.located.call)?;
    out.literal(" at ")?;
    out.push(&cite(&found.definition.0, found.definition.1)?)?;
    out.literal(".")?;
    if !found.values.is_empty() {
        out.literal("\n- expected values: ")?;
        quoted_list(&mut out, &found.values, budget)?;
    }
    for source in budget.iter(&found.sources) {
        let source = source.ok()?;
        out.literal("\n- independent source: ")?;
        out.push(&cite(&source.path, source.line)?)?;
        out.literal(" (matches ")?;
        quoted_list(&mut out, &source.tokens, budget)?;
        if found.keyed > 0 {
            out.literal(", ")?;
            out.push(&render_token(
                TokenKind::Value,
                &source.covered.to_string(),
            )?)?;
            out.literal(" of ")?;
            out.push(&render_token(TokenKind::Value, &found.keyed.to_string())?)?;
            out.literal(" expected rows")?;
        }
        out.literal(")")?;
    }
    for same in budget.iter(&found.same) {
        let same = same.ok()?;
        out.literal("\n- same source as the test, cannot corroborate: ")?;
        out.push(&cite(&same.path, same.line)?)?;
        out.literal(" (calls ")?;
        quoted(&mut out, TokenKind::Identifier, &same.call)?;
        out.literal(")")?;
    }
    if let Some(proof) = absence {
        out.literal("\n")?;
        out.absence(AbsenceClaim::NoIndependentSource, proof)?;
        out.literal(": the expectation cannot be justified by the implementation alone.")?;
    }
    Some(out)
}

// ---------------------------------------------------------------------------------------------
// Delivery.

fn code_path(path: &str) -> bool {
    safe_path(path) && matches!(extension(path), "rs" | "cs")
}

/// The first returned Rust or C# range: the file that holds the failing expectation.
fn span_of(returned: &[Observation]) -> Option<&str> {
    returned
        .iter()
        .find(|o| {
            code_path(&o.path)
                && o.first_line.is_some()
                && o.last_line.is_some()
                && !o.line_sha256.is_empty()
        })
        .map(|o| o.path.as_str())
}

/// Whether this event may start an expectation check: the switch and a code read.
fn admitted(settings: &AssistSettings, returned: &[Observation]) -> bool {
    settings.fact_expectation_sources && span_of(returned).is_some()
}

fn locations(reply: &FindReply, budget: &ScanBudget<'_>) -> Option<Vec<(String, u32)>> {
    let mut locations = Vec::new();
    for item in budget.iter(&reply.results) {
        let item = item.ok()?;
        let line = u32::try_from(item.line).ok()?;
        locations.push((item.path.clone(), line));
    }
    Some(locations)
}

/// The distinct non-test definitions in a definition reply.
fn definitions_of(reply: &FindReply, budget: &ScanBudget<'_>) -> Option<Vec<(String, u32)>> {
    let mut found: BTreeSet<(String, u32)> = BTreeSet::new();
    for item in budget.iter(&reply.results) {
        let item = item.ok()?;
        if item.kind == FindKind::Definition
            && item.category != airk_core::result_page::ResultCategory::Tests
            && code_path(&item.path)
            && item.line != 0
        {
            let line = u32::try_from(item.line).ok()?;
            found.insert((item.path.clone(), line));
        }
    }
    budget.iter(found).collect::<Result<Vec<_>, _>>().ok()
}

/// One bounded index search: a usable reply only. A closed window, a failed read and an unusable
/// reply are all `None`, never an empty answer.
async fn ask(
    cx: &Context<'_>,
    job: &mut Resolution,
    index: &str,
    query: &str,
    kind: FindKind,
    limit: usize,
    cutoff: Instant,
) -> Option<FindReply> {
    match job
        .search(Box::pin(find(cx, index, query, kind, limit, cutoff)))
        .await
    {
        Ok(Some(Some(reply))) => Some(reply).filter(|reply| reply.results.len() <= limit),
        _ => None,
    }
}

pub(in crate::service_runtime::agent_hooks) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let slot_id = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) || !admitted(cx.s, returned) {
            return None;
        }
        hooks
            .sessions
            .task_slot(cx.key, TaskKind::ExpectationUpdate, root)
            .filter(|slot| *slot.payload == TaskPayload::ExpectationUpdate)?
            .id
    };
    let doc = span_of(returned)?.to_owned();
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let Ok(mut job) = Resolution::begin(
        &gate,
        format!("{:?}", cx.key),
        deadline,
        Duration::from_millis(100),
    ) else {
        return nothing();
    };
    let cutoff = job.deadline();
    let root_path = Path::new(root).to_owned();
    let observed = returned.to_vec();
    let located = {
        let (root_path, observed, doc) = (root_path.clone(), observed.clone(), doc.clone());
        let Ok(Some(located)) = job
            .blocking(SCAN, move |budget| {
                let mut ev = Evidence::open(&root_path, budget.token(), READS).ok()?;
                locate_in(&mut ev, budget, &doc, &observed).map(|(located, _)| located)
            })
            .await
        else {
            return nothing();
        };
        located
    };

    let mut inputs = Inputs {
        complete: true,
        ..Inputs::default()
    };
    let Some(reply) = ask(
        cx,
        &mut job,
        index,
        &located.call,
        FindKind::Definition,
        DEFINITION_LIMIT,
        cutoff,
    )
    .await
    else {
        return nothing();
    };
    if !inputs.observe_search(&reply, DEFINITION_LIMIT) {
        return nothing();
    }
    inputs.definitions = definitions_of(&reply, &job.foreground_budget(LOOKUP_SCAN))?;
    let Some(reply) = ask(
        cx,
        &mut job,
        index,
        &located.call,
        FindKind::Text,
        SEARCH_LIMIT,
        cutoff,
    )
    .await
    else {
        return nothing();
    };
    inputs.observe_search(&reply, SEARCH_LIMIT);
    inputs.refs = locations(&reply, &job.foreground_budget(LOOKUP_SCAN))?;

    let (values, cut) = values_of(&located.rows, &job.foreground_budget(LOOKUP_SCAN))?;
    inputs.complete &= !cut;
    let mut counts: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for (order, value) in values.iter().enumerate() {
        // At most MAX_SEARCHES values were retained from the budgeted source scan.
        job.foreground_budget(LOOKUP_SCAN).charge_matches(1).ok()?;
        let Some(reply) = ask(
            cx,
            &mut job,
            index,
            value,
            FindKind::Text,
            SEARCH_LIMIT,
            cutoff,
        )
        .await
        else {
            return nothing();
        };
        inputs.observe_search(&reply, SEARCH_LIMIT);
        let scan = job.foreground_budget(LOOKUP_SCAN);
        for location in scan.iter(locations(&reply, &scan)?) {
            let (path, _) = location.ok()?;
            if source_path(&path) {
                counts.entry(path).or_insert((0, order)).0 += 1;
            }
        }
    }
    let mut ranked: Vec<(String, (usize, usize))> = counts.into_iter().collect();
    ranked
        .sort_by(|a, b| (usize::MAX - a.1.0, a.1.1, &a.0).cmp(&(usize::MAX - b.1.0, b.1.1, &b.0)));
    inputs.complete &= ranked.len() <= MAX_SOURCES + 1;
    inputs.candidates = ranked
        .into_iter()
        .map(|(path, _)| path)
        .take(MAX_SOURCES + 1)
        .collect();
    for path in inputs.candidates.clone() {
        // The ranked path set was capped before the follow-up requests.
        job.foreground_budget(LOOKUP_SCAN).charge_matches(1).ok()?;
        if inputs.generators.len() >= MAX_GENERATOR_SEARCHES {
            inputs.complete = false;
            break;
        }
        let Some(reply) = ask(
            cx,
            &mut job,
            index,
            &path,
            FindKind::Text,
            GENERATOR_LIMIT,
            cutoff,
        )
        .await
        else {
            return nothing();
        };
        if !inputs.observe_search(&reply, GENERATOR_LIMIT) {
            continue;
        }
        let scan = job.foreground_budget(LOOKUP_SCAN);
        let mut generators = BTreeSet::new();
        let mut capped = false;
        for location in scan.iter(locations(&reply, &scan)?) {
            let (found, _) = location.ok()?;
            if safe_path(&found) && extension(&found) == "py" {
                if generators.len() == 2 && !generators.contains(&found) {
                    inputs.complete = false;
                    capped = true;
                    break;
                }
                generators.insert(found);
            }
        }
        if !capped {
            inputs.generators.insert(
                path,
                scan.iter(generators).collect::<Result<Vec<_>, _>>().ok()?,
            );
        }
    }

    let style = Style {
        wiki: cx.wording.wiki,
        prefix: cx.wording.prefix,
        max_bytes: cx.wording.max_bytes,
    };
    let Ok(Some(fact)) = job
        .blocking(SCAN, move |budget| {
            prepare_bounded(
                &root_path, style, &doc, &observed, &located, &inputs, budget,
            )
        })
        .await
    else {
        return nothing();
    };
    let digest = framed_digest(
        b"expectation-sources/2",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let id = format!("expectation:{digest}");
    let reply = admit_after_read(cx, &id, fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::ExpectationUpdate, root)
            .is_some_and(|slot| slot.id == slot_id)
    });
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}

#[cfg(test)]
mod tests;
