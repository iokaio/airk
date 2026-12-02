// SPDX-License-Identifier: Apache-2.0
//! N8, decision A20: fact-check documentation against the working folder.
//!
//! After an explicit fact-check request and a completed read of Markdown prose, a statement in a
//! closed set of shapes is resolved to the source that owns it and reported only when that source
//! contradicts it:
//!
//! - a table row `| \`ENV_NAME\` | \`default\` | ... |` (also the `NAME / _SUFFIX` list form) whose
//!   name is read exactly once, in non-test, non-comment Rust code, through a verified environment
//!   read: `env::var(..)` with `unwrap_or`, or a helper defined once whose body reads the
//!   environment. The setting name's unit suffix, the source's unit and the claimed number's
//!   plain decimal form must agree exactly, and a constant profile must resolve uniquely;
//! - "source version is X.Y.Z" or "current version is X.Y.Z" against the nearest manifest binding
//!   (a literal, or an explicit workspace inheritance);
//! - "requires Rust X.Y" against the same binding of `rust-version`.
//!
//! A correct statement, an unverifiable one, anything under any ancestor heading naming a
//! released version, a fenced block or HTML comment, or scoped by "since", "as of" or "before"
//! gets nothing. Any ambiguity, unit mismatch or unreadable eligible source file refuses.
//! Files are read through an owned directory handle and rechecked by identity before delivery.
//! Output holds paths, lines, short names and values, never source or prose excerpts or a commit.
//! A path, name or value that looks like a credential drops the claim.

#[cfg(test)]
use super::budget::StopToken;
use super::budget::{Resolution, ScanBudget, ScanLimits};
use super::evidence::{Evidence, ReadLimits};
use super::render::{
    CitationStyle, FactText, Guarded, LineAnchor, TokenKind, VerifiedFact, render_citation,
    render_token,
};
use super::{Context, HookReason, HookReply, admit_after_read, generated};
use airk_core::agent_assist::session::TaskKind;
use airk_core::agent_assist::{hook::Observation, secret_marker, settings::AssistSettings};
use airk_core::identity::framed_digest;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
#[cfg(test)]
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use tokio::time::Instant;

pub(super) const MAX_DOC_BYTES: u64 = 256 * 1024;
const MAX_FILE_BYTES: u64 = 512 * 1024;
const MAX_TOTAL_BYTES: u64 = 8 * 1024 * 1024;
const MAX_FILES: usize = 400;
const MAX_ENTRIES: usize = 4_000;
const MAX_DEPTH: usize = 8;
const MAX_MISMATCHES: usize = 6;
/// Charges for rescanning loaded sources during lookups: one per file plus one per 4 KiB.
const MAX_LOOKUP_WORK: usize = 400_000;
const SKIPPED_DIRECTORIES: [&str; 8] = [
    "target",
    "node_modules",
    "vendor",
    "tests",
    "benches",
    "examples",
    "dist",
    "build",
];
const SECRET_SEGMENTS: [&str; 9] = [
    "PASSWORD",
    "PASSWD",
    "SECRET",
    "CREDENTIAL",
    "CREDENTIALS",
    "KEY",
    "TOKEN",
    "APIKEY",
    "PRIVATE",
];
const SCOPING_WORDS: [&str; 5] = [" since ", " as of ", " before ", " until ", " prior to "];

pub(super) fn safe_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 512
        && !path.starts_with('/')
        && !path
            .chars()
            .any(|c| c.is_control() || "\\:*?\"<>|`".contains(c))
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// A path that may be read and shown: contained, and nothing credential-shaped in any part.
fn shown_path(path: &str) -> bool {
    safe_path(path) && !secret_marker(path)
}

/// A short token that cannot carry a credential or break a code span.
fn safe_value(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    (1..=32).contains(&value.len())
        && !secret_marker(value)
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
        && ![
            "sk-",
            "ghp_",
            "gho_",
            "ghu_",
            "ghs_",
            "ghr_",
            "github_pat_",
            "akia",
            "eyj",
            "xox",
            "secret",
            "passw",
            "token",
            "bearer",
        ]
        .iter()
        .any(|marker| lower.contains(marker))
        && !(value.len() >= 16
            && value.bytes().all(|b| b.is_ascii_alphanumeric())
            && value.bytes().any(|b| b.is_ascii_digit()))
}

fn env_name(name: &str) -> bool {
    (3..=64).contains(&name.len())
        && name.contains('_')
        && name.as_bytes()[0].is_ascii_uppercase()
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        && !name.split('_').any(|part| SECRET_SEGMENTS.contains(&part))
        && !secret_marker(name)
        && !SECRET_SEGMENTS.iter().any(|segment| name.contains(segment))
}

/// Each listed directory's entries: name and whether it is a directory.
type Listing = BTreeMap<String, Vec<(String, bool)>>;

/// One directory's entries under the worktree. An unreadable entry, a link, an entry that is
/// neither a file nor a directory, or a directory that does not resolve to its own place under the
/// root refuses the listing (A20).
fn list(root: &Path, relative: &str, budget: &ScanBudget<'_>) -> Option<Vec<(String, bool)>> {
    let directory = relative
        .split('/')
        .filter(|part| !part.is_empty())
        .fold(root.to_path_buf(), |path, part| path.join(part));
    let meta = std::fs::symlink_metadata(&directory).ok()?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return None;
    }
    if std::fs::canonicalize(&directory).ok()? != directory {
        return None;
    }
    let mut out = Vec::new();
    for entry in budget.iter(std::fs::read_dir(&directory).ok()?) {
        let entry = entry.ok()?.ok()?;
        let kind = entry.file_type().ok()?;
        let name = entry.file_name().into_string().ok()?;
        if kind.is_symlink() {
            return None;
        } else if kind.is_dir() {
            out.push((name, true));
        } else if kind.is_file() {
            out.push((name, false));
        } else {
            return None;
        }
    }
    out.sort();
    Some(out)
}

/// Non-test Rust sources below `base`, with test items blanked so line numbers hold, and the
/// listing they came from. Names are listed from the folder under the entry budget and every file
/// is read through `files`; a source file that qualifies but cannot be read, or a listing that
/// cannot be completed, leaves the whole set unresolved.
fn sources(
    files: &mut Evidence<'_>,
    budget: &ScanBudget<'_>,
    base: &str,
) -> Option<(Vec<(String, String)>, Listing)> {
    if !base.is_empty() && !safe_path(base) {
        return None;
    }
    let root = files.root().to_path_buf();
    let mut found = Vec::new();
    let mut listing = Listing::new();
    let mut pending = vec![(base.to_owned(), 0usize)];
    while let Some((relative, depth)) = pending.pop() {
        let entries = list(&root, &relative, budget)?;
        for (name, is_dir) in &entries {
            let child = if relative.is_empty() {
                name.clone()
            } else {
                format!("{relative}/{name}")
            };
            if *is_dir {
                if depth < MAX_DEPTH
                    && !name.starts_with('.')
                    && !SKIPPED_DIRECTORIES.contains(&name.as_str())
                {
                    pending.push((child, depth + 1));
                }
            } else if name.ends_with(".rs")
                && name != "tests.rs"
                && !name.ends_with("_tests.rs")
                && !name.ends_with("_test.rs")
            {
                let text = files.load(&child).ok()??;
                budget.charge_bytes(text.len()).ok()?;
                found.push((child, blank_tests(&mask_comments(&text))));
            }
        }
        listing.insert(relative, entries);
    }
    found.sort();
    Some((found, listing))
}

/// Whether every listed directory still lists the same entries.
fn unchanged(root: &Path, listing: &Listing, budget: &ScanBudget<'_>) -> bool {
    listing
        .iter()
        .all(|(relative, entries)| list(root, relative, budget).as_ref() == Some(entries))
}

/// Whether byte `at` lies inside a raw string literal (`r"..."`, `r#"..."#`, `br"..."`).
fn in_raw_string(text: &str, at: usize) -> bool {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() && i < at {
        let starts = b[i] == b'r'
            && (i == 0
                || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_')
                || b[i - 1] == b'b' && (i < 2 || !b[i - 2].is_ascii_alphanumeric()));
        if starts {
            let hashes = b[i + 1..].iter().take_while(|c| **c == b'#').count();
            if b.get(i + 1 + hashes) == Some(&b'"') {
                let open = i + 2 + hashes;
                let close: Vec<u8> = std::iter::once(b'"')
                    .chain(std::iter::repeat_n(b'#', hashes))
                    .collect();
                let end = b[open..]
                    .windows(close.len())
                    .position(|w| w == close.as_slice())
                    .map_or(b.len(), |p| open + p + close.len());
                if at >= open && at < end {
                    return true;
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    false
}

/// Block comments and trailing or full-line `//` comments replaced by spaces, so offsets and
/// lines hold. Doc comments (`///`) stay for the frozen-profile note; lookups skip them.
fn mask_comments(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let (mut i, mut block, mut string) = (0, 0usize, false);
    while i < b.len() {
        let c = b[i];
        let next = b.get(i + 1).copied();
        if block > 0 {
            if c == b'*' && next == Some(b'/') {
                block -= 1;
                out.extend(b"  ");
                i += 2;
            } else if c == b'/' && next == Some(b'*') {
                block += 1;
                out.extend(b"  ");
                i += 2;
            } else {
                out.push(if c == b'\n' { b'\n' } else { b' ' });
                i += 1;
            }
        } else if string {
            out.push(c);
            if c == b'\\' && i + 1 < b.len() {
                out.push(b[i + 1]);
                i += 2;
                continue;
            }
            string = c != b'"';
            i += 1;
        } else if c == b'"' {
            string = true;
            out.push(c);
            i += 1;
        } else if c == b'\'' && (next == Some(b'\\') || b.get(i + 2) == Some(&b'\'')) {
            let end = b[i + 2..]
                .iter()
                .position(|x| *x == b'\'')
                .map_or(b.len(), |p| i + 3 + p);
            out.extend_from_slice(&b[i..end.min(b.len())]);
            i = end.min(b.len());
        } else if c == b'/' && next == Some(b'*') {
            block = 1;
            out.extend(b"  ");
            i += 2;
        } else if c == b'/' && next == Some(b'/') {
            let doc = b.get(i + 2) == Some(&b'/') && b.get(i + 3) != Some(&b'/');
            let end = b[i..]
                .iter()
                .position(|x| *x == b'\n')
                .map_or(b.len(), |p| i + p);
            if doc {
                out.extend_from_slice(&b[i..end]);
            } else {
                out.extend(std::iter::repeat_n(b' ', end - i));
            }
            i = end;
        } else {
            out.push(c);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// `#[cfg(test)]` items replaced by empty lines.
fn blank_tests(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut blanking, mut depth, mut opened) = (false, 0i64, false);
    for line in text.split('\n') {
        if !blanking && line.trim() == "#[cfg(test)]" {
            blanking = true;
            (depth, opened) = (0, false);
        }
        if blanking {
            for c in line.chars() {
                match c {
                    '{' => {
                        depth += 1;
                        opened = true;
                    }
                    '}' => depth -= 1,
                    _ => {}
                }
            }
            if opened && depth <= 0 {
                blanking = false;
            }
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out.pop();
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Actual {
    Text(String),
    Number(u64),
}

impl Actual {
    fn shown(&self) -> Option<String> {
        match self {
            Self::Number(n) => Some(n.to_string()),
            Self::Text(text) => safe_value(text).then(|| text.clone()),
        }
    }
}

struct Site {
    path: String,
    line: u32,
    actual: Actual,
    /// Where a constant profile gave the value, and a comment there calling it frozen.
    via: Option<(String, u32)>,
    frozen: Option<u32>,
}

fn line_of(text: &str, offset: usize) -> u32 {
    text[..offset].bytes().filter(|b| *b == b'\n').count() as u32 + 1
}

/// The argument beginning `text`, up to a top-level `,` or `)`.
fn argument(text: &str) -> &str {
    let mut depth = 0;
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return text[..i].trim(),
            ')' => depth -= 1,
            ',' if depth == 0 => return text[..i].trim(),
            _ => {}
        }
    }
    text.trim()
}

fn integer(text: &str) -> Option<u64> {
    let digits = text.trim().replace('_', "");
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())?
}

fn literal(text: &str) -> Option<String> {
    let inner = text.trim().strip_prefix('"')?.strip_suffix('"')?;
    (!inner.contains(['"', '\\'])).then(|| inner.to_owned())
}

/// A constant struct field: seconds from `Duration::from_secs(N)`, or a product of integers and
/// a `MIB` constant defined as 1024 * 1024 in the same file.
fn evaluate(expr: &str, file: &str) -> Option<(u64, bool)> {
    let expr = expr.trim().trim_end_matches(',').trim();
    if let Some(inner) = expr
        .strip_prefix("Duration::from_secs(")
        .or_else(|| expr.strip_prefix("std::time::Duration::from_secs("))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return Some((integer(inner)?, true));
    }
    let mib = file.lines().any(|l| {
        let l = l.trim();
        l.starts_with("const MIB:") && l.ends_with("= 1024 * 1024;")
    });
    expr.split('*')
        .map(|factor| match factor.trim() {
            "MIB" if mib => Some(1024 * 1024),
            other => integer(other),
        })
        .try_fold(1u64, |product, factor| product.checked_mul(factor?))
        .map(|value| (value, false))
}

/// Whether `callee` is defined once in non-test code as `fn callee(key, fallback, ..)` whose body
/// reads the process environment only for its first parameter and uses its second as a value,
/// with no raw string literal. Scanning charges the budget and checks cancellation per file.
fn reads_environment(
    sources: &[(String, String)],
    callee: &str,
    budget: &ScanBudget<'_>,
) -> Option<bool> {
    let definition = format!("fn {callee}");
    let mut defined: Vec<&str> = Vec::new();
    for entry in budget.iter(sources) {
        let (_, text) = entry.ok()?;
        budget.charge_matches(text.len() / 4096).ok()?;
        for (at, _) in text.match_indices(&definition) {
            let after = text[at + definition.len()..].chars().next();
            let before = text[..at].chars().next_back();
            if matches!(after, Some('(' | '<'))
                && before.is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
            {
                defined.push(&text[at..]);
            }
        }
    }
    let [body] = defined.as_slice() else {
        return Some(false);
    };
    let Some(params) = body.find('(') else {
        return Some(false);
    };
    let mut names = Vec::new();
    let mut rest = &body[params + 1..];
    loop {
        let item = argument(rest);
        let name = item.split(':').next().unwrap_or("").trim();
        let name = name.strip_prefix("mut ").unwrap_or(name).trim();
        if !name.is_empty() {
            names.push(name);
        }
        let Some(next) = rest[item.len()..].trim_start().strip_prefix(',') else {
            break;
        };
        rest = next;
        if names.len() > 4 {
            break;
        }
    }
    let (Some(key), Some(fallback)) = (names.first().copied(), names.get(1).copied()) else {
        return Some(false);
    };
    let Some(open) = body.find('{') else {
        return Some(false);
    };
    let mut depth = 0i64;
    let mut end = body.len();
    for (index, c) in body[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = open + index;
                    break;
                }
            }
            _ => {}
        }
    }
    let inner = &body[open..end];
    if (0..inner.len()).any(|at| in_raw_string(inner, at)) {
        return Some(false);
    }
    let word = |text: &str, name: &str| {
        text.match_indices(name).any(|(at, _)| {
            let before = text[..at].chars().next_back();
            let after = text[at + name.len()..].chars().next();
            before.is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
                && after.is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
        })
    };
    let mut reads = 0;
    for (at, _) in inner.match_indices("env::var") {
        let tail = &inner[at + "env::var".len()..];
        let Some(args) = tail.strip_prefix('(').or_else(|| tail.strip_prefix("_os(")) else {
            continue;
        };
        let read = argument(args).trim_start_matches('&');
        if read != key {
            return Some(false);
        }
        reads += 1;
    }
    Some(reads > 0 && word(inner, fallback))
}

/// The one exact quoted occurrence of `name` outside test code and comments, read as an
/// environment default through a verified shape, and its default.
fn lookup(sources: &[(String, String)], name: &str, budget: &ScanBudget<'_>) -> Option<Site> {
    let quoted = format!("\"{name}\"");
    let mut hits = Vec::new();
    for entry in budget.iter(sources) {
        let (path, text) = entry.ok()?;
        budget.charge_matches(text.len() / 4096).ok()?;
        for (at, _) in text.match_indices(&quoted) {
            let start = text[..at].rfind('\n').map_or(0, |n| n + 1);
            if !text[start..at].trim_start().starts_with("//") {
                hits.push((path, text, at));
            }
            if hits.len() > 1 {
                return None;
            }
        }
    }
    let [(path, text, at)] = <[_; 1]>::try_from(hits).ok()?;
    // A name inside a raw string literal is not a live read.
    if in_raw_string(text, at) {
        return None;
    }
    let before = text[..at].trim_end();
    let function = before.strip_suffix('(')?.trim_end();
    let name_start = function
        .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
        .map_or(0, |i| i + 1);
    let callee = &function[name_start..];
    if callee.is_empty() {
        return None;
    }
    let direct = callee == "var" && function[..name_start].ends_with("env::");
    let function = callee;
    let rest = text[at + quoted.len()..].trim_start();
    let mut site = Site {
        path: path.clone(),
        line: line_of(text, at),
        actual: Actual::Number(0),
        via: None,
        frozen: None,
    };
    if let Some(after) = rest.strip_prefix(',') {
        if direct || function == "var" || !reads_environment(sources, function, budget)? {
            return None;
        }
        let arg = argument(after);
        if let Some(text) = literal(arg) {
            site.actual = Actual::Text(text);
        } else if let Some(number) = integer(arg) {
            site.actual = Actual::Number(number);
        } else {
            let arg = arg.strip_suffix(" as u64").unwrap_or(arg);
            let (arg, seconds) = arg
                .strip_suffix(".as_secs()")
                .map_or((arg, false), |a| (a, true));
            let (variable, field) = arg.split_once('.')?;
            if ![variable, field]
                .iter()
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
            {
                return None;
            }
            // The binding must be the only one of that name in the enclosing function.
            let binding = format!("let {variable} = ");
            let function_start = text[..at].rfind("fn ")?;
            let scope = &text[function_start..at];
            if scope.matches(&binding).count() != 1 {
                return None;
            }
            let definition = &scope[scope.find(&binding)? + binding.len()..];
            let constant = definition[..definition.find(';')?].trim();
            let mut parts: Vec<&str> = constant.split("::").collect();
            let (const_name, owner) = (parts.pop()?, parts.pop()?);
            let header = format!("impl {owner} {{");
            budget
                .charge_matches(sources.iter().map(|(_, t)| 1 + t.len() / 4096).sum())
                .ok()?;
            let mut owners = sources
                .iter()
                .flat_map(|(p, t)| t.match_indices(&header).map(move |(at, _)| (p, t, at)));
            let ((def_path, def_text, impl_at), None) = (owners.next()?, owners.next()) else {
                return None;
            };
            let impl_body = &def_text[impl_at..];
            let impl_body = &impl_body[..impl_body.find("\n}").unwrap_or(impl_body.len())];
            let marker = format!("const {const_name}:");
            if impl_body.matches(&marker).count() != 1 {
                return None;
            }
            let def_at = impl_at + impl_body.find(&marker)?;
            let body = &def_text[def_at..];
            let body = &body[..body.find("\n    };")?];
            let prefix = format!("{field}:");
            let expr = body.lines().find_map(|l| l.trim().strip_prefix(&prefix))?;
            let (value, is_seconds) = evaluate(expr, def_text)?;
            let field_line = def_text[..def_at].lines().count() as u32
                + body.lines().position(|l| l.trim().starts_with(&prefix))? as u32;
            // The unit in the name, the helper and the constant must agree exactly.
            site.actual = if name.ends_with("_MIB")
                && function.contains("mebibytes")
                && !is_seconds
                && !seconds
            {
                Actual::Number(
                    value
                        .checked_div(1024 * 1024)
                        .filter(|_| value % (1024 * 1024) == 0)?,
                )
            } else if (name.ends_with("_SECS") || name.ends_with("_SECONDS"))
                && !function.contains("mebibytes")
                && is_seconds == seconds
                && (is_seconds || field.contains("sec"))
            {
                Actual::Number(value)
            } else {
                return None;
            };
            site.via = Some((def_path.clone(), field_line));
            let const_line = def_text[..def_at].lines().count();
            site.frozen = def_text
                .lines()
                .take(const_line)
                .skip(const_line.saturating_sub(3))
                .position(|l| {
                    let l = l.trim();
                    l.starts_with("///") && l.to_ascii_lowercase().contains("frozen")
                })
                .map(|p| (const_line.saturating_sub(3) + p + 1) as u32);
        }
        return Some(site);
    }
    // `var("NAME").as_deref().unwrap_or("default")` on one statement, through `env::var` itself.
    if !direct {
        return None;
    }
    let mut chain = rest.strip_prefix(')')?;
    loop {
        chain = chain.trim_start();
        if let Some(next) = chain
            .strip_prefix(".as_deref()")
            .or_else(|| chain.strip_prefix(".ok()"))
        {
            chain = next;
        } else {
            break;
        }
    }
    let default = chain.strip_prefix(".unwrap_or(")?;
    site.actual = Actual::Text(literal(argument(default))?);
    Some(site)
}

/// Whether the documented and actual defaults are comparable, and equal. A number must be written
/// as a plain decimal in the same form as the source.
fn same_default(claimed: &str, actual: &Actual) -> Option<bool> {
    let claimed_number = claimed.parse::<u64>().ok();
    if claimed_number.is_some()
        && (claimed.len() > 1 && claimed.starts_with('0') || claimed.starts_with('+'))
    {
        return None;
    }
    let actual_number = match actual {
        Actual::Number(n) => Some(*n),
        Actual::Text(text) => text.parse().ok(),
    };
    match (claimed_number, actual_number, actual) {
        (Some(c), Some(a), _) => Some(c == a),
        (None, None, Actual::Text(text)) => {
            (safe_value(claimed) && safe_value(text)).then_some(claimed == text)
        }
        _ => None,
    }
}

struct Row {
    line: u32,
    names: Vec<String>,
    claimed: Vec<String>,
    prose: String,
    allowed: Vec<String>,
}

enum Claim {
    Row(Row),
    Version {
        line: u32,
        claimed: String,
        unreleased: bool,
    },
    Rust {
        line: u32,
        claimed: String,
    },
}

fn backticks(cell: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = cell;
    while let Some(start) = rest.find('`') {
        let Some(len) = rest[start + 1..].find('`') else {
            break;
        };
        found.push(&rest[start + 1..start + 1 + len]);
        rest = &rest[start + len + 2..];
    }
    found
}

fn only_spans(cell: &str) -> bool {
    let mut rest = cell;
    let mut bare = String::new();
    while let Some(start) = rest.find('`') {
        bare.push_str(&rest[..start]);
        let Some(len) = rest[start + 1..].find('`') else {
            return false;
        };
        rest = &rest[start + len + 2..];
    }
    bare.push_str(rest);
    bare.chars()
        .all(|c| c.is_whitespace() || "/|\\".contains(c))
}

fn cells(line: &str) -> Option<Vec<String>> {
    let inner = line.trim().strip_prefix('|')?.strip_suffix('|')?;
    let mut out = vec![String::new()];
    let mut previous = ' ';
    for c in inner.chars() {
        if c == '|' && previous != '\\' {
            out.push(String::new());
        } else {
            out.last_mut()?.push(c);
        }
        previous = c;
    }
    Some(out)
}

fn version_in(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let start = (0..bytes.len()).find(|i| {
        bytes[*i].is_ascii_digit() && (*i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
    })?;
    let token: String = text[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let token = token.trim_end_matches('.').to_owned();
    (token.contains('.') && token.split('.').all(|p| !p.is_empty() && p.len() <= 6))
        .then_some(token)
}

fn has_version(text: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .any(|t| t.split('.').filter(|p| !p.is_empty()).count() >= 3)
}

/// A claim under a released version's heading, or scoped by a word such as "since", is historical.
/// Headings inside fences or comments do not count.
fn release_scoped(lines: &[&str], hidden: &[bool], index: usize) -> bool {
    let own = format!(" {} ", lines[index].to_ascii_lowercase());
    if SCOPING_WORDS.iter().any(|word| own.contains(word)) {
        return true;
    }
    // Every ancestor heading counts, not only the nearest one.
    let mut level = usize::MAX;
    for (at, line) in lines[..index].iter().enumerate().rev() {
        if hidden[at] {
            continue;
        }
        let depth = line.bytes().take_while(|b| *b == b'#').count();
        if depth == 0
            || !line
                .as_bytes()
                .get(depth)
                .is_some_and(u8::is_ascii_whitespace)
            || depth >= level
        {
            continue;
        }
        level = depth;
        if has_version(line) && !line.to_ascii_lowercase().contains("unreleased") {
            return true;
        }
    }
    false
}

/// A fence marker: its character and length, at least three.
fn fence_of(trimmed: &str) -> Option<(u8, usize)> {
    let c = *trimmed.as_bytes().first()?;
    if c != b'`' && c != b'~' {
        return None;
    }
    let n = trimmed.bytes().take_while(|b| *b == c).count();
    (n >= 3).then_some((c, n))
}

/// Lines inside fenced code blocks or HTML comments never state a current claim. A fence closes
/// only on the same character, at least as long, with nothing after it.
fn hidden_lines(lines: &[&str]) -> Vec<bool> {
    let mut hidden = Vec::with_capacity(lines.len());
    let (mut fence, mut comment): (Option<(u8, usize)>, bool) = (None, false);
    for line in lines {
        let trimmed = line.trim_start();
        match fence {
            None => {
                if !comment && let Some(open) = fence_of(trimmed) {
                    fence = Some(open);
                    hidden.push(true);
                    continue;
                }
            }
            Some((c, n)) => {
                if let Some((close, length)) = fence_of(trimmed)
                    && close == c
                    && length >= n
                    && trimmed[length..].trim().is_empty()
                {
                    fence = None;
                }
                hidden.push(true);
                continue;
            }
        }
        let was = comment;
        {
            if trimmed.contains("<!--") && !trimmed.contains("-->") {
                comment = true;
            }
            if comment && trimmed.contains("-->") {
                comment = false;
            }
        }
        hidden.push(was || comment || trimmed.starts_with("<!--"));
    }
    hidden
}

fn recognize(doc: &str, seen: &BTreeSet<u32>) -> Vec<Claim> {
    let lines: Vec<&str> = doc.lines().collect();
    let hidden = hidden_lines(&lines);
    let mut claims = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let number = index as u32 + 1;
        if claims.len() >= 24 {
            break;
        }
        if !seen.contains(&number) || hidden[index] || release_scoped(&lines, &hidden, index) {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(row) = row(line, number) {
            claims.push(Claim::Row(row));
            continue;
        }
        if let Some(at) = ["source version is", "current version is"]
            .iter()
            .find_map(|p| lower.find(p).map(|i| i + p.len()))
            && let Some(claimed) = version_in(&line[at..])
        {
            let tail = &lower[lower.find(&claimed).map_or(at, |i| i + claimed.len())..];
            let unreleased = tail
                .chars()
                .take(24)
                .collect::<String>()
                .contains("unreleased");
            claims.push(Claim::Version {
                line: number,
                claimed,
                unreleased,
            });
        }
        if let Some(at) = lower
            .find("requires rust")
            .map(|i| i + "requires rust".len())
            && let Some(claimed) = version_in(&line[at..])
        {
            claims.push(Claim::Rust {
                line: number,
                claimed,
            });
        }
    }
    claims
}

fn row(line: &str, number: u32) -> Option<Row> {
    let cells = cells(line)?;
    if cells.len() < 3 {
        return None;
    }
    let spans = backticks(&cells[0]);
    if spans.is_empty() || spans.len() > 6 || !only_spans(&cells[0]) || !env_name(spans[0]) {
        return None;
    }
    if !spans[1..]
        .iter()
        .all(|s| s.starts_with('_') && s.len() > 1 && env_name(&format!("X{s}")))
    {
        return None;
    }
    let claimed: Vec<String> = cells[1]
        .split(" / ")
        .map(|entry| entry.replace(['`', '*'], "").trim().to_owned())
        .collect();
    if claimed.len() != spans.len()
        || claimed
            .iter()
            .any(|c| c.is_empty() || "—-–".contains(c.as_str()))
    {
        return None;
    }
    let prose = cells[2..].join(" ");
    let allowed = if cells.len() == 3 && only_spans(&prose) {
        backticks(&prose)
            .into_iter()
            .filter(|v| safe_value(v))
            .take(6)
            .map(str::to_owned)
            .collect()
    } else {
        Vec::new()
    };
    Some(Row {
        line: number,
        names: spans.iter().map(|s| (*s).to_owned()).collect(),
        claimed,
        prose,
        allowed,
    })
}

struct Mismatch {
    name: String,
    claimed: String,
    actual: String,
    site: Site,
}

/// The mismatching names of one row; empty when every default is correct or unverifiable.
fn check_row(row: &Row, sources: &[(String, String)], budget: &ScanBudget<'_>) -> Vec<Mismatch> {
    let named = |name: &str| {
        budget
            .charge_matches(sources.iter().map(|(_, t)| 1 + t.len() / 4096).sum())
            .is_ok()
            && sources
                .iter()
                .any(|(_, t)| t.contains(&format!("\"{name}\"")))
    };
    let names: Vec<String> = if row.names.len() == 1 {
        row.names.clone()
    } else {
        let first = &row.names[0];
        let segments: Vec<&str> = first.split('_').collect();
        let Some(prefix) = (1..segments.len())
            .rev()
            .map(|k| segments[..k].join("_"))
            .find(|p| row.names[1..].iter().all(|s| named(&format!("{p}{s}"))))
        else {
            return Vec::new();
        };
        std::iter::once(first.clone())
            .chain(row.names[1..].iter().map(|s| format!("{prefix}{s}")))
            .collect()
    };
    let mut found = Vec::new();
    for (name, claimed) in names.iter().zip(&row.claimed) {
        if budget.token().checkpoint().is_err() {
            return Vec::new();
        }
        let Some(site) = lookup(sources, name, budget) else {
            continue;
        };
        if same_default(claimed, &site.actual) == Some(false)
            && safe_value(claimed)
            && let Some(actual) = site.actual.shown()
            && shown_path(&site.path)
            && site.via.as_ref().is_none_or(|(p, _)| shown_path(p))
        {
            found.push(Mismatch {
                name: name.clone(),
                claimed: claimed.clone(),
                actual,
                site,
            });
        }
    }
    found
}

#[derive(PartialEq, Eq)]
enum Keep {
    Allowed(Vec<String>),
    AppliesTo(String),
    Provisional,
    OffByDefault,
    Floor(u64),
    Platforms(Vec<&'static str>),
    FailClosed {
        stable: bool,
        line: u32,
    },
    Requires {
        name: String,
        value: String,
        target: String,
        path: String,
        first: u32,
        last: u32,
    },
    Frozen {
        path: String,
        line: u32,
    },
    Unreleased,
    ToolchainPin,
}

struct Qualifiers(Vec<Keep>);

impl Qualifiers {
    fn add(&mut self, keep: Keep) {
        if !self.0.contains(&keep) {
            self.0.push(keep);
        }
    }
}

/// The scope a correction must keep, or `None` when a nearby qualifier's polarity or binding cannot
/// be established and the row is refused (A20).
fn row_qualifiers(
    row: &Row,
    lines: &[&str],
    found: &[Mismatch],
    sources: &[(String, String)],
) -> Option<Vec<Keep>> {
    let mut kept = Qualifiers(Vec::new());
    if !row.allowed.is_empty() {
        kept.add(Keep::Allowed(row.allowed.clone()));
    }
    let prose = row.prose.as_str();
    if let Some(at) = prose.find("` only")
        && let Some(span) = backticks(&prose[..at + 1]).last().filter(|s| safe_value(s))
    {
        kept.add(Keep::AppliesTo((*span).to_owned()));
    }
    let lower = prose.to_ascii_lowercase();
    let affirmed = |word: &str| {
        lower.match_indices(word).any(|(at, _)| {
            let before = lower[..at].trim_end();
            !(lower[..at].ends_with("non-")
                || ["not", "no longer", "isn't", "was", "never"]
                    .iter()
                    .any(|n| before.ends_with(n)))
        })
    };
    if affirmed("provisional") {
        kept.add(Keep::Provisional);
    }
    if affirmed("off by default") {
        kept.add(Keep::OffByDefault);
    }
    if let Some(at) = lower.find("floor ")
        && let Some(n) = integer(
            lower[at + 6..]
                .split(|c: char| !c.is_ascii_digit())
                .next()
                .unwrap_or(""),
        )
    {
        kept.add(Keep::Floor(n));
    }
    let platforms: Vec<&'static str> = ["Linux", "Windows", "macOS"]
        .into_iter()
        .filter(|p| prose.contains(p))
        .collect();
    if !platforms.is_empty() {
        kept.add(Keep::Platforms(platforms));
    }
    let index = row.line as usize - 1;
    let section: Vec<(usize, &&str)> = lines[..index]
        .iter()
        .enumerate()
        .rev()
        .take_while(|(_, l)| !l.starts_with('#'))
        .take(12)
        .collect();
    if let Some((at, text)) = section.iter().find(|(_, l)| {
        let l = l.to_ascii_lowercase();
        l.contains("fail closed") || l.contains("fails closed")
    }) {
        let lower = format!(" {} ", text.to_ascii_lowercase());
        // A negated or unstable statement reverses the qualifier: refuse rather than keep it.
        if [
            " not ",
            "n't ",
            " never ",
            " no longer ",
            "unstable",
            " no ",
        ]
        .iter()
        .any(|word| lower.contains(word))
        {
            return None;
        }
        let stable = lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| word == "stable");
        kept.add(Keep::FailClosed {
            stable,
            line: *at as u32 + 1,
        });
    }
    for item in found {
        let (_, text) = match sources.iter().find(|(p, _)| *p == item.site.path) {
            Some(source) => source,
            None => continue,
        };
        let source_lines: Vec<&str> = text.lines().collect();
        let from = item.site.line as usize;
        let marker = format!("{}=", item.name);
        for (offset, line) in source_lines
            .iter()
            .enumerate()
            .skip(from.saturating_sub(1))
            .take(16)
        {
            let Some(at) = line.find(&marker) else {
                continue;
            };
            let Some(req) = line[at..].find(" requires ") else {
                continue;
            };
            // Only an error returned under a guard states a requirement; a message elsewhere
            // (an example or an unused diagnostic) refuses the row.
            let returned = ["return Err(", "bail!(", "Err(", "anyhow!("]
                .iter()
                .any(|form| line[..at].contains(form));
            let guarded = offset > 0 && source_lines[offset - 1].trim_start().starts_with("if ");
            if !(returned && guarded) {
                return None;
            }
            let value: String = line[at + marker.len()..at + req]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || "_.-".contains(*c))
                .collect();
            let target: String = line[at + req + 10..]
                .chars()
                .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
                .collect();
            if safe_value(&value) && env_name(&target) {
                let first =
                    if offset > 0 && source_lines[offset - 1].trim_start().starts_with("if ") {
                        offset
                    } else {
                        offset + 1
                    };
                kept.add(Keep::Requires {
                    name: item.name.clone(),
                    value,
                    target,
                    path: item.site.path.clone(),
                    first: first as u32,
                    last: offset as u32 + 1,
                });
                break;
            }
        }
        if let (Some(line), Some((path, _))) = (item.site.frozen, &item.site.via)
            && affirmed("provisional")
        {
            kept.add(Keep::Frozen {
                path: path.clone(),
                line,
            });
        }
    }
    Some(kept.0)
}

fn numbers(version: &str) -> Option<[u64; 3]> {
    let mut out = [0; 3];
    let mut parts = version.split('.');
    for slot in &mut out {
        match parts.next() {
            Some(p) => *slot = p.parse().ok()?,
            None => break,
        }
    }
    parts.next().is_none().then_some(out)
}

/// The manifest value of `key` bound to `directory`: the nearest manifest decides. A literal in
/// `[package]` wins, `key.workspace = true` climbs to the workspace declaration, and a manifest
/// that does neither refuses.
fn manifest(files: &mut Evidence<'_>, directory: &str, key: &str) -> Option<(String, u32, String)> {
    let mut dir = directory.to_owned();
    let mut inheriting = false;
    loop {
        let path = if dir.is_empty() {
            "Cargo.toml".to_owned()
        } else {
            format!("{dir}/Cargo.toml")
        };
        let loaded = files.load(&path).ok()?;
        if let Some(text) = loaded {
            let mut section = String::new();
            let (mut has_package, mut inherits) = (false, false);
            let mut package_value = None;
            let mut workspace_value = None;
            let mut has_workspace = false;
            for (index, line) in text.lines().enumerate() {
                let line = line.trim();
                if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                    section = name.trim().to_owned();
                    has_package |= section == "package";
                    has_workspace |= section == "workspace.package" || section == "workspace";
                } else if let Some((k, v)) = line.split_once('=') {
                    let (k, v) = (k.trim(), v.trim());
                    let value = literal(v.split('#').next().unwrap_or("").trim());
                    if section == "package" {
                        if k == key
                            && let Some(value) = value
                        {
                            package_value = Some((index as u32 + 1, value));
                        }
                        inherits |= k == format!("{key}.workspace") && v == "true";
                    } else if section == "workspace.package"
                        && k == key
                        && let Some(value) = value
                    {
                        workspace_value = Some((index as u32 + 1, value));
                    }
                }
            }
            if !inheriting && let Some((line, value)) = package_value {
                return Some((path, line, value));
            }
            if has_package && !inheriting {
                if !inherits {
                    return None;
                }
                inheriting = true;
            } else if let (true, Some((line, value))) = (has_workspace, workspace_value) {
                return Some((path, line, value));
            }
        }
        if dir.is_empty() {
            return None;
        }
        dir = dir
            .rsplit_once('/')
            .map_or(String::new(), |(parent, _)| parent.to_owned());
    }
}

struct Shown {
    style: CitationStyle,
    prefix: bool,
    limit: usize,
}

enum Subject {
    Env(String),
    Version,
    Rust,
}

struct Finding {
    doc_line: u32,
    subject: Subject,
    claimed: String,
    actual: String,
    at: (String, u32),
    via: Option<(String, u32)>,
}

struct Group {
    findings: Vec<Finding>,
    kept: Vec<Keep>,
}

fn prepare(
    root: &Path,
    shown: &Shown,
    returned: &[Observation],
    budget: &ScanBudget<'_>,
) -> Option<VerifiedFact> {
    let token = budget.token();
    let mut files = Evidence::open(
        root,
        token,
        ReadLimits {
            files: MAX_FILES,
            file_bytes: MAX_FILE_BYTES,
            total_bytes: MAX_TOTAL_BYTES,
        },
    )
    .ok()?;
    let mut groups: Vec<Group> = Vec::new();
    let mut count = 0;
    let doc_path = returned
        .iter()
        .find(|o| is_prose(&o.path) && shown_path(&o.path))?
        .path
        .clone();
    let observed: Vec<Observation> = returned
        .iter()
        .filter(|o| o.path == doc_path)
        .cloned()
        .collect();
    let doc = files.load(&doc_path).ok()??;
    if doc.len() as u64 > MAX_DOC_BYTES {
        return None;
    }
    budget.charge_bytes(doc.len()).ok()?;
    let seen = generated::observed_lines(&doc, &observed)?;
    let claims = recognize(&doc, &seen);
    if claims.is_empty() {
        return None;
    }
    let doc_dir = doc_path.rsplit_once('/').map_or("", |(d, _)| d).to_owned();
    let lines: Vec<&str> = doc.lines().collect();
    let mut found_sources: Option<(Vec<(String, String)>, Listing)> = None;
    for claim in &claims {
        token.checkpoint().ok()?;
        if count >= MAX_MISMATCHES {
            break;
        }
        match claim {
            Claim::Row(row) => {
                if found_sources.is_none() {
                    let base = source_base(&mut files, &doc_dir)?;
                    found_sources = Some(sources(&mut files, budget, &base)?);
                }
                let found_sources = &found_sources.as_ref()?.0;
                let found = check_row(row, found_sources, budget);
                token.checkpoint().ok()?;
                if found.is_empty() {
                    continue;
                }
                let Some(kept) = row_qualifiers(row, &lines, &found, found_sources) else {
                    continue;
                };
                let mut findings = Vec::new();
                for item in found.into_iter().take(MAX_MISMATCHES - count) {
                    findings.push(Finding {
                        doc_line: row.line,
                        subject: Subject::Env(item.name),
                        claimed: item.claimed,
                        actual: item.actual,
                        at: (item.site.path, item.site.line),
                        via: item.site.via,
                    });
                    count += 1;
                }
                groups.push(Group { findings, kept });
            }
            Claim::Version {
                line,
                claimed,
                unreleased,
            } => {
                let Some((path, at, actual)) = manifest(&mut files, &doc_dir, "version") else {
                    continue;
                };
                if numbers(claimed)
                    .zip(numbers(&actual))
                    .is_some_and(|(a, b)| a != b)
                {
                    let kept = if *unreleased {
                        vec![Keep::Unreleased]
                    } else {
                        Vec::new()
                    };
                    groups.push(Group {
                        findings: vec![Finding {
                            doc_line: *line,
                            subject: Subject::Version,
                            claimed: claimed.clone(),
                            actual,
                            at: (path, at),
                            via: None,
                        }],
                        kept,
                    });
                    count += 1;
                }
            }
            Claim::Rust { line, claimed } => {
                let Some((path, at, actual)) = manifest(&mut files, &doc_dir, "rust-version")
                else {
                    continue;
                };
                if numbers(claimed)
                    .zip(numbers(&actual))
                    .is_some_and(|(a, b)| a != b)
                {
                    groups.push(Group {
                        findings: vec![Finding {
                            doc_line: *line,
                            subject: Subject::Rust,
                            claimed: claimed.clone(),
                            actual,
                            at: (path, at),
                            via: None,
                        }],
                        kept: vec![Keep::ToolchainPin],
                    });
                    count += 1;
                }
            }
        }
    }
    let mut text = FactText::new(shown.limit);
    text.literal("Fact check")?;
    if shown.prefix {
        text.literal(" (AIRK, read from the working folder)")?;
    }
    text.literal(": the source contradicts what ")?;
    text.push(&render_citation(&doc_path, None, shown.style)?)?;
    text.literal(" states.")?;
    let mut written = 0;
    for group in &groups {
        // A group whose text cannot be rendered safely is dropped whole.
        let mut probe = FactText::new(shown.limit);
        if !group
            .findings
            .iter()
            .all(|f| write_finding(&mut probe, f, &doc_path, shown.style).is_some())
        {
            continue;
        }
        for finding in &group.findings {
            write_finding(&mut text, finding, &doc_path, shown.style)?;
        }
        let kept: Vec<&Keep> = group
            .kept
            .iter()
            .filter(|keep| {
                write_keep(
                    &mut FactText::new(shown.limit),
                    keep,
                    &doc_path,
                    shown.style,
                )
                .is_some()
            })
            .collect();
        if !kept.is_empty() {
            text.literal("\n  Keep: ")?;
            for (index, keep) in kept.iter().enumerate() {
                if index > 0 {
                    text.literal("; ")?;
                }
                write_keep(&mut text, keep, &doc_path, shown.style)?;
            }
            text.literal(".")?;
        }
        written += 1;
    }
    if written == 0 {
        return None;
    }
    // A directory that gained, lost or replaced an entry since it was listed is not the evidence.
    if let Some((_, listing)) = &found_sources
        && !unchanged(files.root(), listing, budget)
    {
        return None;
    }
    text.finish(files.verify_cited(root)?)
}

fn cite(path: &str, line: u32, style: CitationStyle) -> Option<Guarded<String>> {
    render_citation(
        path,
        Some(LineAnchor {
            first: u64::from(line),
            through: None,
            outside: false,
        }),
        style,
    )
}

fn write_finding(
    out: &mut FactText,
    finding: &Finding,
    doc_path: &str,
    style: CitationStyle,
) -> Option<()> {
    out.literal("\n- ")?;
    out.push(&render_citation(
        doc_path,
        Some(LineAnchor {
            first: u64::from(finding.doc_line),
            through: None,
            outside: true,
        }),
        style,
    )?)?;
    out.literal(" ")?;
    match &finding.subject {
        Subject::Env(name) => out.push(&render_token(TokenKind::Identifier, name)?)?,
        Subject::Version => out.literal("source version")?,
        Subject::Rust => out.literal("required Rust")?,
    }
    out.literal(": documented `")?;
    out.push(&render_token(TokenKind::Value, &finding.claimed)?)?;
    out.literal("`, source `")?;
    out.push(&render_token(TokenKind::Value, &finding.actual)?)?;
    out.literal("` at ")?;
    out.push(&cite(&finding.at.0, finding.at.1, style)?)?;
    if let Some((path, line)) = &finding.via {
        out.literal(", constant at ")?;
        out.push(&cite(path, *line, style)?)?;
    }
    out.literal(".")
}

fn write_keep(out: &mut FactText, keep: &Keep, doc_path: &str, style: CitationStyle) -> Option<()> {
    match keep {
        Keep::Allowed(values) => {
            out.literal("allowed values ")?;
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    out.literal("|")?;
                }
                out.push(&render_token(TokenKind::Value, value)?)?;
            }
            Some(())
        }
        Keep::AppliesTo(value) => {
            out.literal("applies to ")?;
            out.push(&render_token(TokenKind::Value, value)?)?;
            out.literal(" only")
        }
        Keep::Provisional => out.literal("documented as provisional"),
        Keep::OffByDefault => out.literal("documented as off by default"),
        Keep::Floor(n) => {
            out.literal("floor ")?;
            out.push(&render_token(TokenKind::Value, &n.to_string())?)
        }
        Keep::Platforms(names) => {
            out.literal("platform note for ")?;
            for (index, name) in names.iter().enumerate() {
                if index > 0 {
                    out.literal(", ")?;
                }
                out.literal(name)?;
            }
            Some(())
        }
        Keep::FailClosed { stable, line } => {
            out.literal("section states ")?;
            if *stable {
                out.literal("a stable contract with ")?;
            }
            out.literal("fail-closed behavior (")?;
            out.push(&cite(doc_path, *line, style)?)?;
            out.literal(")")
        }
        Keep::Requires {
            name,
            value,
            target,
            path,
            first,
            last,
        } => {
            out.push(&render_token(TokenKind::Identifier, name)?)?;
            out.literal("=")?;
            out.push(&render_token(TokenKind::Value, value)?)?;
            out.literal(" requires ")?;
            out.push(&render_token(TokenKind::Identifier, target)?)?;
            out.literal(" (")?;
            let anchor = LineAnchor {
                first: u64::from(*first),
                through: (last > first).then_some(u64::from(*last)),
                outside: false,
            };
            out.push(&render_citation(path, Some(anchor), style)?)?;
            out.literal(")")
        }
        Keep::Frozen { path, line } => {
            out.literal("source comment calls the profile frozen (")?;
            out.push(&cite(path, *line, style)?)?;
            out.literal("); owner to reconcile")
        }
        Keep::Unreleased => out.literal("documented as unreleased"),
        Keep::ToolchainPin => out.literal("a minimum toolchain pin (rust-version)"),
    }
}

/// The package directory the documented names belong to: the nearest manifest directory at or
/// above the document, or the document's own directory.
fn source_base(files: &mut Evidence<'_>, doc_dir: &str) -> Option<String> {
    let mut dir = doc_dir.to_owned();
    loop {
        let manifest = if dir.is_empty() {
            "Cargo.toml".to_owned()
        } else {
            format!("{dir}/Cargo.toml")
        };
        if files.load(&manifest).ok()?.is_some() {
            return Some(dir);
        }
        if dir.is_empty() {
            return Some(doc_dir.to_owned());
        }
        dir = dir
            .rsplit_once('/')
            .map_or(String::new(), |(parent, _)| parent.to_owned());
    }
}

pub(super) fn is_prose(path: &str) -> bool {
    path.ends_with(".md") || path.ends_with(".markdown")
}

/// Whether this event may start a fact check: the switch and a prose read. The open request is
/// the installed `ClaimCheck` slot.
fn admitted(settings: &AssistSettings, returned: &[Observation]) -> bool {
    settings.fact_claim_sources
        && returned
            .iter()
            .any(|o| is_prose(&o.path) && shown_path(&o.path))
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
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::ClaimCheck, root)?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) || !admitted(cx.s, returned) {
            return None;
        }
        slot.id
    };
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
    let returned = returned.to_vec();
    let shown = Shown {
        style: if cx.wording.wiki {
            CitationStyle::Wiki
        } else {
            CitationStyle::Code
        },
        prefix: cx.wording.prefix,
        limit: cx.wording.max_bytes,
    };
    let Ok(Some(prepared)) = job
        .blocking(
            ScanLimits {
                matches: MAX_ENTRIES * 2 + MAX_FILES + 64 + MAX_LOOKUP_WORK,
                bytes: MAX_TOTAL_BYTES as usize,
            },
            move |budget| prepare(&root_path, &shown, &returned, budget),
        )
        .await
    else {
        return nothing();
    };
    let digest = framed_digest(
        b"claim-source/1",
        &[
            index.as_bytes(),
            prepared.root().as_os_str().as_encoded_bytes(),
            prepared.text().as_bytes(),
        ],
    );
    let fact = format!("claims:{digest}");
    let reply = admit_after_read(cx, &fact, prepared, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::ClaimCheck, root)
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
