// SPDX-License-Identifier: Apache-2.0
//! N8, decision A20: fact-check documentation against the working folder.
//!
//! After an explicit fact-check request and a completed read of Markdown prose, a statement in a
//! closed set of shapes is resolved to the source that owns it and reported only when that source
//! contradicts it:
//!
//! - a table row `| \`ENV_NAME\` | \`default\` | ... |` (also the `NAME / _SUFFIX` list form) whose
//!   name is read exactly once, with a literal or constant-profile default, in non-test Rust code;
//! - "source version is X.Y.Z" or "current version is X.Y.Z" against the nearest Cargo manifest;
//! - "requires Rust X.Y" against the nearest `rust-version`.
//!
//! A correct statement, an unverifiable one and anything under a released version's heading or
//! scoped by "since", "as of" or "before" gets nothing: a true historical statement needs no
//! present-version correction, and the release tag is not read here. Output holds paths, lines,
//! short names and values, never source or prose excerpts. A name or value that looks like a
//! credential drops the claim.

use super::{Context, HookReason, HookReply, admit_legacy_after_read, generated};
use airk_core::agent_assist::{hook::Observation, settings::AssistSettings};
use airk_core::identity::framed_digest;
use std::collections::BTreeSet;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;
use tokio::time::Instant;

pub(super) const MAX_DOC_BYTES: u64 = 256 * 1024;
const MAX_FILE_BYTES: u64 = 512 * 1024;
const MAX_TOTAL_BYTES: u64 = 8 * 1024 * 1024;
const MAX_FILES: usize = 400;
const MAX_ENTRIES: usize = 4_000;
const MAX_DEPTH: usize = 8;
const MAX_MISMATCHES: usize = 6;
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

/// A short token that cannot carry a credential or break a code span.
fn safe_value(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    (1..=32).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
        && ![
            "sk-", "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "akia", "eyj", "xox",
            "secret", "passw", "token", "bearer",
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
}

type Stamp = (u64, Option<SystemTime>);

fn stamp(metadata: &std::fs::Metadata) -> Stamp {
    (metadata.len(), metadata.modified().ok())
}

/// Bounded, read-only, contained file access for one resolution.
pub(super) struct Tree<'a> {
    root: PathBuf,
    cancel: &'a AtomicBool,
    files: usize,
    bytes: u64,
    pub(super) over: bool,
    stamps: Vec<(String, PathBuf, Stamp)>,
}

impl<'a> Tree<'a> {
    pub(super) fn new(root: &Path, cancel: &'a AtomicBool) -> Option<Self> {
        Some(Self {
            root: std::fs::canonicalize(root).ok()?,
            cancel,
            files: 0,
            bytes: 0,
            over: false,
            stamps: Vec::new(),
        })
    }

    fn halted(&mut self) -> bool {
        if self.cancel.load(Ordering::Relaxed) {
            self.over = true;
        }
        self.over
    }

    fn read_file(&mut self, absolute: &Path, relative: &str, limit: u64) -> Option<String> {
        if self.halted() || self.files >= MAX_FILES {
            self.over = true;
            return None;
        }
        let before = std::fs::symlink_metadata(absolute).ok()?;
        if !before.file_type().is_file() || before.len() > limit {
            return None;
        }
        let remaining = MAX_TOTAL_BYTES.saturating_sub(self.bytes);
        if before.len() > remaining {
            self.over = true;
            return None;
        }
        self.files += 1;
        let file = File::open(absolute).ok()?;
        let opened = file.metadata().ok()?;
        if !opened.is_file() || opened.len() != before.len() {
            return None;
        }
        let (read, bytes) = generated::read_bounded(file, limit.min(remaining));
        self.bytes += read;
        let text = String::from_utf8(bytes?).ok()?;
        let after = std::fs::symlink_metadata(absolute).ok()?;
        if stamp(&before) != stamp(&after) {
            return None;
        }
        self.stamps
            .push((relative.to_owned(), absolute.to_owned(), stamp(&before)));
        Some(text)
    }

    pub(super) fn read(&mut self, relative: &str, limit: u64) -> Option<String> {
        if !safe_path(relative) {
            return None;
        }
        let absolute = std::fs::canonicalize(self.root.join(relative)).ok()?;
        if !absolute.starts_with(&self.root) {
            return None;
        }
        self.read_file(&absolute, relative, limit)
    }

    /// Whether a contained relative path names an existing file or directory. `None` when the path
    /// is unsafe, leaves the root through a link, or the work was cancelled.
    pub(super) fn exists(&self, relative: &str) -> Option<bool> {
        if !safe_path(relative) || self.cancel.load(Ordering::Relaxed) {
            return None;
        }
        match std::fs::canonicalize(self.root.join(relative)) {
            Ok(absolute) => absolute.starts_with(&self.root).then_some(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(false),
            Err(_) => None,
        }
    }

    /// Every cited file is still the file that was read.
    pub(super) fn current(&self, cited: &[&str]) -> bool {
        !self.cancel.load(Ordering::Relaxed)
            && cited.iter().all(|relative| {
                self.stamps.iter().any(|(path, absolute, seen)| {
                    path == relative
                        && std::fs::symlink_metadata(absolute)
                            .is_ok_and(|now| stamp(&now) == *seen)
                })
            })
    }

    /// Non-test Rust sources below `base`, with test items blanked so line numbers hold.
    fn sources(&mut self, base: &str) -> Option<Vec<(String, String)>> {
        let start = if base.is_empty() {
            self.root.clone()
        } else {
            let absolute = std::fs::canonicalize(self.root.join(base)).ok()?;
            absolute.starts_with(&self.root).then_some(absolute)?
        };
        let mut found = Vec::new();
        let mut entries = 0usize;
        let mut pending = vec![(start, base.to_owned(), 0usize)];
        while let Some((directory, relative, depth)) = pending.pop() {
            let mut listing: Vec<_> = std::fs::read_dir(&directory)
                .ok()?
                .filter_map(Result::ok)
                .collect();
            listing.sort_by_key(|entry| entry.file_name());
            for entry in listing {
                entries += 1;
                if entries > MAX_ENTRIES || self.halted() {
                    self.over = true;
                    return None;
                }
                let (Ok(kind), Some(name)) = (entry.file_type(), entry.file_name().to_str().map(str::to_owned))
                else {
                    continue;
                };
                let child = if relative.is_empty() {
                    name.clone()
                } else {
                    format!("{relative}/{name}")
                };
                if kind.is_dir() {
                    if depth < MAX_DEPTH
                        && !name.starts_with('.')
                        && !SKIPPED_DIRECTORIES.contains(&name.as_str())
                    {
                        pending.push((entry.path(), child, depth + 1));
                    }
                } else if kind.is_file()
                    && name.ends_with(".rs")
                    && name != "tests.rs"
                    && !name.ends_with("_tests.rs")
                    && !name.ends_with("_test.rs")
                    && let Some(text) = self.read_file(&entry.path(), &child, MAX_FILE_BYTES)
                {
                    found.push((child, blank_tests(&text)));
                }
            }
        }
        found.sort();
        Some(found)
    }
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

/// The one exact quoted occurrence of `name` outside test code and its default.
fn lookup(sources: &[(String, String)], name: &str) -> Option<Site> {
    let quoted = format!("\"{name}\"");
    let mut hits = sources.iter().flat_map(|(path, text)| {
        text.match_indices(&quoted)
            .filter(|(at, _)| {
                let start = text[..*at].rfind('\n').map_or(0, |n| n + 1);
                !text[start..*at].trim_start().starts_with("//")
            })
            .map(move |(at, _)| (path, text, at))
    });
    let (path, text, at) = hits.next()?;
    if hits.next().is_some() {
        return None;
    }
    let before = text[..at].trim_end();
    let function = before.strip_suffix('(')?.trim_end();
    let function = function
        .rsplit(|c: char| !(c.is_alphanumeric() || c == '_'))
        .next()
        .filter(|f| !f.is_empty())?;
    let rest = text[at + quoted.len()..].trim_start();
    let mut site = Site {
        path: path.clone(),
        line: line_of(text, at),
        actual: Actual::Number(0),
        via: None,
        frozen: None,
    };
    if let Some(after) = rest.strip_prefix(',') {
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
            let binding = format!("let {variable} = ");
            let definition = &text[text[..at].rfind(&binding)? + binding.len()..];
            let constant = definition[..definition.find(';')?].trim();
            let mut parts: Vec<&str> = constant.split("::").collect();
            let (name, owner) = (parts.pop()?, parts.pop()?);
            let (def_path, def_text, def_at) = sources.iter().find_map(|(p, t)| {
                let impl_at = t.find(&format!("impl {owner} {{"))?;
                let at = impl_at + t[impl_at..].find(&format!("const {name}:"))?;
                Some((p, t, at))
            })?;
            let body = &def_text[def_at..];
            let body = &body[..body.find("\n    };")?];
            let prefix = format!("{field}:");
            let expr = body
                .lines()
                .find_map(|l| l.trim().strip_prefix(&prefix))?;
            let (value, is_seconds) = evaluate(expr, def_text)?;
            let field_line = def_text[..def_at].lines().count() as u32
                + body.lines().position(|l| l.trim().starts_with(&prefix))? as u32;
            site.actual = if function.contains("mebibytes") && !is_seconds {
                Actual::Number(value.checked_div(1024 * 1024).filter(|_| value % (1024 * 1024) == 0)?)
            } else if is_seconds == seconds {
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
    // `var("NAME").as_deref().unwrap_or("default")` on one statement.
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

/// Whether the documented and actual defaults are comparable, and equal.
fn same_default(claimed: &str, actual: &Actual) -> Option<bool> {
    let claimed_number = claimed.parse::<u64>().ok();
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
    Version { line: u32, claimed: String, unreleased: bool },
    Rust { line: u32, claimed: String },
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
    bare.chars().all(|c| c.is_whitespace() || "/|\\".contains(c))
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
fn release_scoped(lines: &[&str], index: usize) -> bool {
    let own = format!(" {} ", lines[index].to_ascii_lowercase());
    if SCOPING_WORDS.iter().any(|word| own.contains(word)) {
        return true;
    }
    lines[..index]
        .iter()
        .rev()
        .find(|l| l.starts_with('#'))
        .is_some_and(|heading| {
            has_version(heading) && !heading.to_ascii_lowercase().contains("unreleased")
        })
}

fn recognize(doc: &str, seen: &BTreeSet<u32>) -> Vec<Claim> {
    let lines: Vec<&str> = doc.lines().collect();
    let mut claims = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let number = index as u32 + 1;
        if !seen.contains(&number) || release_scoped(&lines, index) {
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
            let unreleased = tail.chars().take(24).collect::<String>().contains("unreleased");
            claims.push(Claim::Version { line: number, claimed, unreleased });
        }
        if let Some(at) = lower.find("requires rust").map(|i| i + "requires rust".len())
            && let Some(claimed) = version_in(&line[at..])
        {
            claims.push(Claim::Rust { line: number, claimed });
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
    if spans.is_empty() || !only_spans(&cells[0]) || !env_name(spans[0]) {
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
    if claimed.len() != spans.len() || claimed.iter().any(|c| c.is_empty() || "—-–".contains(c.as_str())) {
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
fn check_row(row: &Row, sources: &[(String, String)]) -> Vec<Mismatch> {
    let named = |name: &str| sources.iter().any(|(_, t)| t.contains(&format!("\"{name}\"")));
    let names: Vec<String> = if row.names.len() == 1 {
        row.names.clone()
    } else {
        let first = &row.names[0];
        let segments: Vec<&str> = first.split('_').collect();
        let Some(prefix) = (1..segments.len()).rev().map(|k| segments[..k].join("_")).find(|p| {
            row.names[1..].iter().all(|s| named(&format!("{p}{s}")))
        }) else {
            return Vec::new();
        };
        std::iter::once(first.clone())
            .chain(row.names[1..].iter().map(|s| format!("{prefix}{s}")))
            .collect()
    };
    let mut found = Vec::new();
    for (name, claimed) in names.iter().zip(&row.claimed) {
        let Some(site) = lookup(sources, name) else {
            continue;
        };
        if same_default(claimed, &site.actual) == Some(false)
            && safe_value(claimed)
            && let Some(actual) = site.actual.shown()
            && safe_path(&site.path)
            && site.via.as_ref().is_none_or(|(p, _)| safe_path(p))
        {
            found.push(Mismatch { name: name.clone(), claimed: claimed.clone(), actual, site });
        }
    }
    found
}

struct Qualifiers(Vec<String>);

impl Qualifiers {
    fn add(&mut self, text: String) {
        if !self.0.contains(&text) {
            self.0.push(text);
        }
    }
}

fn row_qualifiers(
    row: &Row,
    doc_path: &str,
    lines: &[&str],
    found: &[Mismatch],
    sources: &[(String, String)],
) -> Vec<String> {
    let mut kept = Qualifiers(Vec::new());
    if !row.allowed.is_empty() {
        kept.add(format!("allowed values {}", row.allowed.join("|")));
    }
    let prose = row.prose.as_str();
    if let Some(at) = prose.find("` only")
        && let Some(span) = backticks(&prose[..at + 1]).last().filter(|s| safe_value(s))
    {
        kept.add(format!("applies to {span} only"));
    }
    let lower = prose.to_ascii_lowercase();
    if lower.contains("provisional") {
        kept.add("documented as provisional".to_owned());
    }
    if lower.contains("off by default") {
        kept.add("documented as off by default".to_owned());
    }
    if let Some(at) = lower.find("floor ")
        && let Some(n) = integer(lower[at + 6..].split(|c: char| !c.is_ascii_digit()).next().unwrap_or(""))
    {
        kept.add(format!("floor {n}"));
    }
    let platforms: Vec<&str> = ["Linux", "Windows", "macOS"]
        .into_iter()
        .filter(|p| prose.contains(p))
        .collect();
    if !platforms.is_empty() {
        kept.add(format!("platform note for {}", platforms.join(", ")));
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
        let stable = text.to_ascii_lowercase().contains("stable");
        kept.add(format!(
            "section states {}fail-closed behavior ({doc_path}:{})",
            if stable { "a stable contract with " } else { "" },
            at + 1
        ));
    }
    for item in found {
        let (_, text) = match sources.iter().find(|(p, _)| *p == item.site.path) {
            Some(source) => source,
            None => continue,
        };
        let source_lines: Vec<&str> = text.lines().collect();
        let from = item.site.line as usize;
        let marker = format!("{}=", item.name);
        for (offset, line) in source_lines.iter().enumerate().skip(from.saturating_sub(1)).take(16) {
            let Some(at) = line.find(&marker) else { continue };
            let Some(req) = line[at..].find(" requires ") else { continue };
            let value: String = line[at + marker.len()..at + req]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || "_.-".contains(*c))
                .collect();
            let target: String = line[at + req + 10..]
                .chars()
                .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
                .collect();
            if safe_value(&value) && env_name(&target) {
                let first = if offset > 0 && source_lines[offset - 1].trim_start().starts_with("if ") {
                    offset
                } else {
                    offset + 1
                };
                let span = if first == offset + 1 { format!("{first}") } else { format!("{first}-{}", offset + 1) };
                kept.add(format!("{}={value} requires {target} ({}:{span})", item.name, item.site.path));
                break;
            }
        }
        if let (Some(line), Some((path, _))) = (item.site.frozen, &item.site.via)
            && lower.contains("provisional")
        {
            kept.add(format!("source comment calls the profile frozen ({path}:{line}); owner to reconcile"));
        }
    }
    kept.0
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

/// The nearest manifest value of `key` at or above `directory`: path, line and value.
fn manifest(tree: &mut Tree<'_>, directory: &str, key: &str) -> Option<(String, u32, String)> {
    let mut dir = directory.to_owned();
    loop {
        let path = if dir.is_empty() { "Cargo.toml".to_owned() } else { format!("{dir}/Cargo.toml") };
        if let Some(text) = tree.read(&path, MAX_FILE_BYTES) {
            let mut section = String::new();
            let mut inherited = false;
            for (index, line) in text.lines().enumerate() {
                let line = line.trim();
                if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                    section = name.trim().to_owned();
                } else if matches!(section.as_str(), "package" | "workspace.package")
                    && let Some((k, v)) = line.split_once('=')
                {
                    let (k, v) = (k.trim(), v.trim());
                    if k == key
                        && let Some(value) = literal(v.split('#').next().unwrap_or("").trim())
                    {
                        return Some((path, index as u32 + 1, value));
                    }
                    inherited |= k == format!("{key}.workspace") && v == "true";
                }
            }
            let _ = inherited;
        }
        if dir.is_empty() {
            return None;
        }
        dir = dir.rsplit_once('/').map_or(String::new(), |(parent, _)| parent.to_owned());
    }
}

fn small(path: &Path) -> Option<String> {
    let (_, bytes) = generated::read_bounded(File::open(path).ok()?, 1024 * 1024);
    String::from_utf8(bytes?).ok()
}

fn hex_id(text: &str) -> Option<String> {
    let id = text.trim();
    (id.len() == 40 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))).then(|| id.to_owned())
}

/// The seven-character commit the working folder is based on, from plain files only.
pub(super) fn head_commit(root: &Path) -> Option<String> {
    let dot = root.join(".git");
    let metadata = std::fs::symlink_metadata(&dot).ok()?;
    let (git_dir, common) = if metadata.is_dir() {
        (dot.clone(), dot)
    } else if metadata.is_file() {
        let text = small(&dot)?;
        let git_dir = root.join(text.trim().strip_prefix("gitdir:")?.trim());
        let common = small(&git_dir.join("commondir")).map_or_else(|| git_dir.clone(), |c| git_dir.join(c.trim()));
        (git_dir, common)
    } else {
        return None;
    };
    let head = small(&git_dir.join("HEAD"))?;
    let head = head.trim();
    let id = match head.strip_prefix("ref: ") {
        None => hex_id(head)?,
        Some(reference) => {
            let reference = reference.trim();
            if reference.contains("..") || !reference.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b)) {
                return None;
            }
            [&git_dir, &common]
                .iter()
                .find_map(|dir| hex_id(&small(&dir.join(reference))?))
                .or_else(|| {
                    small(&common.join("packed-refs"))?.lines().find_map(|l| {
                        let (id, name) = l.split_once(' ')?;
                        (name == reference).then(|| hex_id(id))?
                    })
                })?
        }
    };
    Some(id[..7].to_owned())
}

struct Prepared {
    worktree: PathBuf,
    text: String,
}

struct Evidence {
    doc_line: u32,
    subject: String,
    claimed: String,
    actual: String,
    at: String,
    via: Option<String>,
}

fn prepare(
    root: &Path,
    wiki: bool,
    prefix: bool,
    returned: &[Observation],
    cancel: &AtomicBool,
) -> Option<Prepared> {
    let mut tree = Tree::new(root, cancel)?;
    let mut cited: BTreeSet<String> = BTreeSet::new();
    let mut groups: Vec<(Vec<Evidence>, Vec<String>)> = Vec::new();
    let mut count = 0;
    let doc_path = returned.iter().find(|o| is_prose(&o.path))?.path.clone();
    let observed: Vec<Observation> = returned.iter().filter(|o| o.path == doc_path).cloned().collect();
    let doc = tree.read(&doc_path, MAX_DOC_BYTES)?;
    let seen = generated::observed_lines(&doc, &observed)?;
    let claims = recognize(&doc, &seen);
    if claims.is_empty() {
        return None;
    }
    let doc_dir = doc_path.rsplit_once('/').map_or("", |(d, _)| d).to_owned();
    let lines: Vec<&str> = doc.lines().collect();
    let mut sources: Option<Vec<(String, String)>> = None;
    for claim in &claims {
        if count >= MAX_MISMATCHES {
            break;
        }
        match claim {
            Claim::Row(row) => {
                if sources.is_none() {
                    let base = source_base(&mut tree, &doc_dir);
                    sources = Some(tree.sources(&base)?);
                }
                let sources = sources.as_ref()?;
                let found = check_row(row, sources);
                if found.is_empty() {
                    continue;
                }
                let kept = row_qualifiers(row, &doc_path, &lines, &found, sources);
                let mut evidence = Vec::new();
                for item in found.into_iter().take(MAX_MISMATCHES - count) {
                    cited.insert(item.site.path.clone());
                    if let Some((path, _)) = &item.site.via {
                        cited.insert(path.clone());
                    }
                    evidence.push(Evidence {
                        doc_line: row.line,
                        subject: item.name,
                        claimed: item.claimed,
                        actual: item.actual,
                        at: format!("{}:{}", item.site.path, item.site.line),
                        via: item.site.via.map(|(p, l)| format!("{p}:{l}")),
                    });
                    count += 1;
                }
                groups.push((evidence, kept));
            }
            Claim::Version { line, claimed, unreleased } => {
                let Some((path, at, actual)) = manifest(&mut tree, &doc_dir, "version") else { continue };
                if numbers(claimed).zip(numbers(&actual)).is_some_and(|(a, b)| a != b)
                    && safe_value(claimed)
                    && safe_value(&actual)
                {
                    cited.insert(path.clone());
                    let kept = if *unreleased { vec!["documented as unreleased".to_owned()] } else { Vec::new() };
                    groups.push((vec![Evidence {
                        doc_line: *line,
                        subject: "source version".to_owned(),
                        claimed: claimed.clone(),
                        actual,
                        at: format!("{path}:{at}"),
                        via: None,
                    }], kept));
                    count += 1;
                }
            }
            Claim::Rust { line, claimed } => {
                let Some((path, at, actual)) = manifest(&mut tree, &doc_dir, "rust-version") else { continue };
                if numbers(claimed).zip(numbers(&actual)).is_some_and(|(a, b)| a != b)
                    && safe_value(claimed)
                    && safe_value(&actual)
                {
                    cited.insert(path.clone());
                    groups.push((vec![Evidence {
                        doc_line: *line,
                        subject: "required Rust".to_owned(),
                        claimed: claimed.clone(),
                        actual,
                        at: format!("{path}:{at}"),
                        via: None,
                    }], vec!["a minimum toolchain pin (rust-version)".to_owned()]));
                    count += 1;
                }
            }
        }
    }
    if groups.is_empty() {
        return None;
    }
    cited.insert(doc_path.clone());
    let cited: Vec<&str> = cited.iter().map(String::as_str).collect();
    let worktree = std::fs::canonicalize(root).ok()?;
    if tree.over || !tree.current(&cited) {
        return None;
    }
    let p = |path: &str| if wiki { format!("[[{path}]]") } else { format!("`{path}`") };
    let label = match (prefix, head_commit(&worktree)) {
        (true, Some(commit)) => format!(" (AIRK, working copy at commit {commit})"),
        (true, None) => " (AIRK, read from the working folder)".to_owned(),
        (false, Some(commit)) => format!(" (commit {commit})"),
        (false, None) => String::new(),
    };
    let mut text = format!("Fact check{label}: the source contradicts what {} states.", p(&doc_path));
    for (evidence, kept) in &groups {
        for item in evidence {
            let via = item.via.as_deref().map_or(String::new(), |v| format!(", constant at {}", p(v)));
            text.push_str(&format!(
                "\n- {}:{} {}: documented `{}`, source `{}` at {}{via}.",
                p(&doc_path), item.doc_line, item.subject, item.claimed, item.actual, p(&item.at),
            ));
        }
        if !kept.is_empty() {
            text.push_str(&format!("\n  Keep: {}.", kept.join("; ")));
        }
    }
    Some(Prepared { worktree, text })
}

/// The package directory the documented names belong to: the nearest manifest directory at or
/// above the document, or the document's own directory.
fn source_base(tree: &mut Tree<'_>, doc_dir: &str) -> String {
    let mut dir = doc_dir.to_owned();
    loop {
        let manifest = if dir.is_empty() { "Cargo.toml".to_owned() } else { format!("{dir}/Cargo.toml") };
        if tree.root.join(&manifest).is_file() || dir.is_empty() {
            return if tree.root.join(&manifest).is_file() { dir } else { doc_dir.to_owned() };
        }
        dir = dir.rsplit_once('/').map_or(String::new(), |(parent, _)| parent.to_owned());
    }
}

pub(super) fn is_prose(path: &str) -> bool {
    path.ends_with(".md") || path.ends_with(".markdown")
}

/// Whether this event may start a fact check: the switch, an open request and a prose read.
fn admitted(settings: &AssistSettings, requested: bool, returned: &[Observation]) -> bool {
    settings.fact_claim_sources && requested && returned.iter().any(|o| is_prose(&o.path) && safe_path(&o.path))
}

pub(in crate::service_runtime::agent_hooks) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket)
            || !admitted(cx.s, hooks.sessions.claim_check(cx.key, root), returned)
        {
            return None;
        }
    }
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    if Instant::now() >= deadline {
        return Some(Ok(HookReply::nothing(HookReason::Late)));
    }
    let root_path = Path::new(root).to_owned();
    let returned = returned.to_vec();
    let (wiki, prefix) = (cx.wording.wiki, cx.wording.prefix);
    let prepared = match generated::run(&gate, format!("{:?}", cx.key), deadline, move |cancel| {
        prepare(&root_path, wiki, prefix, &returned, cancel)
    })
    .await
    {
        generated::Run::Done(Some(prepared)) => prepared,
        generated::Run::Late => return Some(Ok(HookReply::nothing(HookReason::Late))),
        _ => return Some(Ok(HookReply::nothing(HookReason::NothingToAdd))),
    };
    let digest = framed_digest(
        b"claim-source/1",
        &[
            index.as_bytes(),
            prepared.worktree.as_os_str().as_encoded_bytes(),
            prepared.text.as_bytes(),
        ],
    );
    let fact = format!("claims:{digest}");
    Some(Ok(admit_legacy_after_read(cx, &fact, prepared.text, deadline, |sessions| {
        sessions.claim_check(cx.key, root)
    })))
}

#[cfg(test)]
mod tests;
