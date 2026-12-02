// SPDX-License-Identifier: Apache-2.0
//! C6, decision A25: the units of one field across one command-line boundary, before a
//! conversion is changed.
//!
//! After an explicit request to fix a wrong size, timeout or limit and a completed read of a Rust
//! file, one unit-evidenced field on the returned lines is followed through at most six more Rust
//! files that the index names for it. The rules are deliberately narrow; anything outside them is
//! silence, never a guess.
//!
//! - **Code only.** Matching runs on the bounded live Rust token pass (`behavior::syntax::lex_live`).
//!   Comments, string bodies and raw strings are never code, and the interior of every macro
//!   invocation and `macro_rules!` definition is opaque, except `assert_eq!` arguments, which are
//!   read only for known values.
//! - **Units.** A closed identifier suffix (`_bytes`, `_kib`, `_mib`, `_gib`, `_ms`, `_millis`,
//!   `_secs`, `_seconds`, `_us`, `_ns`), also on environment names and flags, or a
//!   `std::time::Duration` constructor or accessor syntactically resolved to the standard type.
//! - **Endpoints.** Exactly one sender, `.arg("--flag").arg(<receiver>.field...)`, and exactly one
//!   receiver, a `"--flag" => local = ...` arm whose local initializes one field of one struct,
//!   joined by the same literal flag, with no other writer or parser of that flag. Receivers
//!   resolve only through `self`, one typed parameter or one top-level `let` in lexical scope; a
//!   shadowed or nested binding is unresolved. Otherwise nothing is delivered.
//! - **Producer.** Exactly one non-constant initializer of the sending field, reading one
//!   environment-style literal with a unit suffix. The conversion warning is given only when the
//!   helper it calls returns exactly `parameter * CONSTANT` with the expected factor.
//! - **Known values.** A constant default, and test assertions cited only as values they pin.
//!
//! Reads use the shared rooted evidence reader (A64) with one aggregate byte budget, and every
//! cited file is reverified immediately before admission. The whole resolution (selection, index
//! search and analysis) holds one `Resolution` admission, and every loop checks cancellation and
//! the absolute deadline. Every rendered piece is a fixed literal or a guarded token or
//! citation; string values and source excerpts never appear.

use super::behavior::syntax::{self, Kind, Token};
use super::budget::{Resolution, ScanBudget, ScanLimits, StopToken, checked_u64};
use super::evidence::{Evidence, ReadLimits};
use super::render::{
    CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
};
use super::{
    Context, HookReason, HookReply, Wording, admit_after_read, generated, open_call, open_reads,
};
use airk_core::agent_assist::session::{TaskKind, TaskPayload};
use airk_core::agent_assist::{hook::Observation, settings::AssistSettings};
use airk_core::identity::framed_digest;
use serde_json::{Map, Value, json};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::time::Instant;

/// Files read after the opened one, from the index's hits for the field name.
const MAX_FOLLOW_UPS: usize = 6;
const MAX_CANDIDATES: usize = 8;
const MAX_SITES: usize = 2;
const MAX_TESTS: usize = 2;
const MAX_ENDPOINTS: usize = 16;
/// Largest single file and the aggregate bytes read across one resolution.
const MAX_FILE_BYTES: u64 = 128 * 1024;
const MAX_TOTAL_BYTES: u64 = 512 * 1024;
/// The opened file and its follow-ups.
const READ_LIMITS: ReadLimits = ReadLimits {
    files: 1 + MAX_FOLLOW_UPS,
    file_bytes: MAX_FILE_BYTES,
    total_bytes: MAX_TOTAL_BYTES,
};
/// Follow-up candidates and bytes charged to the resolution's scan budget.
const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: MAX_FOLLOW_UPS,
    bytes: MAX_TOTAL_BYTES as usize,
};
/// Bound the source passes, including the opened file's initial selection
/// and the second pass that binds it to the other files.
const SOURCE_SCANS: ScanLimits = ScanLimits {
    matches: 2_000_000,
    bytes: (MAX_TOTAL_BYTES + MAX_FILE_BYTES) as usize,
};
const SEARCH_LIMIT: u64 = 16;
const SECRET_SEGMENTS: [&str; 9] = [
    "password",
    "passwd",
    "secret",
    "credential",
    "credentials",
    "key",
    "token",
    "apikey",
    "private",
];
const NOT_CALLS: [&str; 6] = ["Some", "Ok", "Err", "if", "while", "match"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Bytes,
    KiB,
    MiB,
    GiB,
    Nanos,
    Micros,
    Millis,
    Secs,
}

impl Unit {
    const ALL: [Unit; 8] = [
        Self::Bytes,
        Self::KiB,
        Self::MiB,
        Self::GiB,
        Self::Nanos,
        Self::Micros,
        Self::Millis,
        Self::Secs,
    ];

    fn time(self) -> bool {
        matches!(self, Self::Nanos | Self::Micros | Self::Millis | Self::Secs)
    }

    fn scale(self) -> u64 {
        match self {
            Self::Bytes | Self::Nanos => 1,
            Self::KiB => 1 << 10,
            Self::MiB => 1 << 20,
            Self::GiB => 1 << 30,
            Self::Micros => 1_000,
            Self::Millis => 1_000_000,
            Self::Secs => 1_000_000_000,
        }
    }

    fn of(time: bool, scale: u64) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|u| u.time() == time && u.scale() == scale)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Bytes => "bytes",
            Self::KiB => "KiB",
            Self::MiB => "MiB",
            Self::GiB => "GiB",
            Self::Nanos => "nanoseconds",
            Self::Micros => "microseconds",
            Self::Millis => "milliseconds",
            Self::Secs => "seconds",
        }
    }
}

const SUFFIXES: [(&str, Unit); 10] = [
    ("_bytes", Unit::Bytes),
    ("_kib", Unit::KiB),
    ("_mib", Unit::MiB),
    ("_gib", Unit::GiB),
    ("_ms", Unit::Millis),
    ("_millis", Unit::Millis),
    ("_secs", Unit::Secs),
    ("_seconds", Unit::Secs),
    ("_us", Unit::Micros),
    ("_ns", Unit::Nanos),
];
const DURATION_CTORS: [(&str, Unit); 4] = [
    ("from_secs", Unit::Secs),
    ("from_millis", Unit::Millis),
    ("from_micros", Unit::Micros),
    ("from_nanos", Unit::Nanos),
];
const DURATION_ACCESSORS: [(&str, Unit); 4] = [
    ("as_secs", Unit::Secs),
    ("as_millis", Unit::Millis),
    ("as_micros", Unit::Micros),
    ("as_nanos", Unit::Nanos),
];
/// Factors a unit constant may have: one binary or decimal size or time step and its powers.
const FACTORS: [u64; 6] = [1 << 10, 1 << 20, 1 << 30, 1_000, 1_000_000, 1_000_000_000];

/// The unit a name's closed suffix gives (`heap_bytes`, `HEAP_MIB`, `--heap-bytes`).
fn unit_of_name(name: &str) -> Option<Unit> {
    let lower = name
        .trim_start_matches('-')
        .to_ascii_lowercase()
        .replace('-', "_");
    SUFFIXES
        .iter()
        .find(|(suffix, _)| lower.len() > suffix.len() && lower.ends_with(suffix))
        .map(|(_, unit)| *unit)
}

fn stem(name: &str) -> Vec<String> {
    let lower = name.to_ascii_lowercase().replace('-', "_");
    let cut = SUFFIXES
        .iter()
        .find(|(suffix, _)| lower.len() > suffix.len() && lower.ends_with(suffix))
        .map_or(lower.len(), |(suffix, _)| lower.len() - suffix.len());
    lower[..cut]
        .split('_')
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A name that may be shown: short, plain and without a credential-like segment.
fn safe_name(name: &str) -> bool {
    let name = name.trim_start_matches('-');
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && !name
            .to_ascii_lowercase()
            .split(['_', '-'])
            .any(|part| SECRET_SEGMENTS.contains(&part))
}

fn safe_path(path: &str) -> bool {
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

fn is_rust(path: &str) -> bool {
    path.ends_with(".rs")
}

fn integer(token: &str) -> Option<u64> {
    let digits = ["u8", "u16", "u32", "u64", "u128", "usize"]
        .iter()
        .find_map(|suffix| token.strip_suffix(suffix))
        .unwrap_or(token)
        .trim_end_matches('_');
    (!digits.is_empty()
        && digits.bytes().next().is_some_and(|b| b.is_ascii_digit())
        && digits.bytes().all(|b| b.is_ascii_digit() || b == b'_'))
    .then(|| checked_u64(&digits.replace('_', "")))?
}

fn env_like(text: &str) -> bool {
    text.len() >= 3
        && text.contains('_')
        && text
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// A bare command-line flag literal, `--heap-bytes`, and its name.
fn flag(literal: &str) -> Option<&str> {
    let name = literal.strip_prefix("--")?;
    (!name.is_empty()
        && name.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
    .then_some(name)
}

/// The shared budget for C6's source and analysis scans. The test seam
/// cancels at the first scan of a specific analysis stage.
struct Clock<'c> {
    scan: ScanBudget<'c>,
    stage: Cell<&'static str>,
    cancel_in: Option<&'static str>,
}

impl<'c> Clock<'c> {
    fn new(
        cancel: &'c AtomicBool,
        deadline: std::time::Instant,
        cancel_in: Option<&'static str>,
    ) -> Self {
        Self {
            scan: ScanBudget::new(
                StopToken::new(cancel, Some(Instant::from_std(deadline))),
                SOURCE_SCANS,
            ),
            stage: Cell::new(""),
            cancel_in,
        }
    }

    fn enter(&self, stage: &'static str) -> bool {
        self.stage.set(stage);
        !self.stopped()
    }

    fn go(&self) -> bool {
        if self
            .cancel_in
            .is_some_and(|stage| stage == self.stage.get())
        {
            self.scan.token().flag().store(true, Ordering::Relaxed);
        }
        self.scan.charge_matches(1).is_ok()
    }

    fn stopped(&self) -> bool {
        self.scan.checkpoint().is_err()
    }
}

struct Fun {
    name: usize,
    params: (usize, usize),
    ret: (usize, usize),
    body: (usize, usize),
}

/// A struct's named fields: name, token, last type segment and whether it is the standard
/// `Duration`.
type Fields<'a> = Vec<(&'a str, usize, &'a str, bool)>;

/// One tokenized Rust source and the item structure C6 needs.
struct Rust<'a> {
    path: &'a str,
    source: &'a str,
    t: Vec<Token<'a>>,
    test: Vec<bool>,
    fns: Vec<Fun>,
    impls: Vec<(usize, usize, &'a str)>,
    structs: BTreeMap<&'a str, Fields<'a>>,
    duplicate_structs: BTreeSet<&'a str>,
    consts: BTreeMap<&'a str, Option<u64>>,
    /// An unambiguous standard library root and an unambiguous bare import.
    std_shadowed: bool,
    std_duration: bool,
}

impl<'a> Rust<'a> {
    fn parse(path: &'a str, text: &'a str, clock: &Clock<'_>) -> Option<Self> {
        let mut t = syntax::lex_live(text, &clock.scan)?;
        // Macro interiors are opaque: invocations other than `assert_eq!`, and every
        // `macro_rules!` definition.
        for i in 0..t.len() {
            if !clock.go() {
                return None;
            }
            let opens = t[i].kind == Kind::Punct && matches!(t[i].text, "(" | "[" | "{");
            let invoked = i >= 2 && t[i - 1].text == "!" && t[i - 1].kind == Kind::Punct;
            let defined = i >= 3 && t[i - 2].text == "!" && t[i - 3].text == "macro_rules";
            if opens && (invoked && t[i - 2].text != "assert_eq" || defined) {
                let close = t[i].close;
                for token in clock.scan.iter(&mut t[i + 1..close]) {
                    let token = token.ok()?;
                    token.kind = Kind::Opaque;
                    token.text = "";
                }
            }
        }
        let name = path.rsplit('/').next().unwrap_or(path);
        let whole = name == "tests.rs"
            || name.ends_with("_tests.rs")
            || name.ends_with("_test.rs")
            || path.starts_with("tests/")
            || path.contains("/tests/");
        let mut rust = Self {
            path,
            source: text,
            test: vec![whole; t.len()],
            t,
            fns: Vec::new(),
            impls: Vec::new(),
            structs: BTreeMap::new(),
            duplicate_structs: BTreeSet::new(),
            consts: BTreeMap::new(),
            std_shadowed: true,
            std_duration: false,
        };
        rust.index(text, clock)?;
        Some(rust)
    }

    fn word(&self, i: usize) -> Option<&'a str> {
        self.t
            .get(i)
            .filter(|t| t.kind == Kind::Word)
            .map(|t| t.text)
    }

    fn is(&self, i: usize, text: &str) -> bool {
        self.t
            .get(i)
            .is_some_and(|t| t.kind != Kind::Literal && t.kind != Kind::Opaque && t.text == text)
    }

    fn literal(&self, i: usize) -> Option<&'a str> {
        self.t
            .get(i)
            .filter(|t| t.kind == Kind::Literal)
            .map(|t| t.text)
    }

    fn opens(&self, i: usize) -> bool {
        self.t
            .get(i)
            .is_some_and(|t| t.kind == Kind::Punct && matches!(t.text, "(" | "[" | "{"))
    }

    fn grouped_binding(&self, at: usize, body: usize, clock: &Clock<'_>) -> Option<bool> {
        let mut parent = self.t[at].parent;
        while let Some(group) = parent.filter(|&group| group > body) {
            clock.scan.charge_matches(1).ok()?;
            let after = self.next(group);
            if ["=", "=>", ":", "in", "if"]
                .iter()
                .any(|text| self.is(after, text))
                || matches!(self.word(group.saturating_sub(1)), Some("let" | "for"))
            {
                return Some(true);
            }
            parent = self.t[group].parent;
        }
        Some(false)
    }

    /// The index after token `i`, skipping a whole group when `i` opens one.
    fn next(&self, i: usize) -> usize {
        if self.opens(i) {
            self.t[i].close + 1
        } else {
            i + 1
        }
    }

    fn line(&self, i: usize) -> u32 {
        self.t[i].line
    }

    /// The first of `texts` at this nesting level in `[from, end)`.
    fn find(
        &self,
        mut from: usize,
        end: usize,
        texts: &[&str],
        clock: &Clock<'_>,
    ) -> Option<usize> {
        while from < end {
            if !clock.go() {
                return None;
            }
            if texts.iter().any(|t| self.is(from, t)) {
                return Some(from);
            }
            from = self.next(from);
        }
        None
    }

    fn texts(&self, a: usize, b: usize) -> Vec<&'a str> {
        (a..b.min(self.t.len())).map(|j| self.t[j].text).collect()
    }

    fn duration_import(&self, clock: &Clock<'_>) -> Option<Option<(usize, usize)>> {
        for step in clock.scan.iter(0..self.t.len()) {
            let i = step.ok()?;
            if self.t[i].parent.is_some()
                || !self.is(i, "use")
                || self.texts(i + 1, i + 5) != ["std", "::", "time", "::"]
            {
                continue;
            }
            if self.is(i + 5, "Duration") && self.is(i + 6, ";") {
                return Some(Some((i, i + 6)));
            }
            // Only an unaliased singleton group can prove this import.
            if self.is(i + 5, "{") && self.is(i + 6, "Duration") {
                let end = i + 7 + usize::from(self.is(i + 7, ","));
                if self.is(end, "}") && self.is(end + 1, ";") {
                    return Some(Some((i, end + 1)));
                }
            }
        }
        Some(None)
    }

    fn index(&mut self, source: &str, clock: &Clock<'_>) -> Option<()> {
        let mut duration = false;
        for token in clock.scan.iter(&self.t) {
            let token = token.ok()?;
            if token.kind == Kind::Word && token.text == "Duration" {
                duration = true;
                break;
            }
        }
        if duration {
            self.std_shadowed = syntax::name_shadowed(source, "std", &clock.scan)?;
            if !self.std_shadowed
                && let Some((first, last)) = self.duration_import(clock)?
            {
                let start = super::text::span_range(source, self.t[first].raw)?.start;
                let end = super::text::span_range(source, self.t[last].raw)?.end;
                // The exact import is the one binding that supports the claim.
                // The rest of the original source includes conditional bindings.
                self.std_duration =
                    !syntax::name_shadowed(&source[..start], "Duration", &clock.scan)?
                        && !syntax::name_shadowed(&source[end..], "Duration", &clock.scan)?;
            }
        }

        let n = self.t.len();
        let mut i = 0;
        while i < n {
            if !clock.go() {
                return None;
            }
            if self.is(i, "#") && self.is(i + 1, "[") {
                let close = self.t[i + 1].close;
                let inner = self.texts(i + 2, close);
                if matches!(inner.as_slice(), ["test"] | ["cfg", "(", "test", ")"])
                    && let Some(open) = self.find(close + 1, n, &["{", ";"], clock)
                    && self.is(open, "{")
                {
                    let end = self.t[open].close;
                    self.test[i..=end].iter_mut().for_each(|t| *t = true);
                }
            }
            if self.is(i, "fn")
                && self.word(i + 1).is_some()
                && let Some(params) = self.find(i + 2, n, &["("], clock)
                && let Some(body) = self.find(self.t[params].close + 1, n, &["{", ";"], clock)
                && self.is(body, "{")
            {
                self.fns.push(Fun {
                    name: i + 1,
                    params: (params, self.t[params].close),
                    ret: (self.t[params].close + 1, body),
                    body: (body, self.t[body].close),
                });
            }
            if self.is(i, "impl")
                && let Some(open) = self.find(i + 1, n, &["{", ";"], clock)
                && self.is(open, "{")
                && let Some(ty) = self.impl_type(i + 1, open, clock)
            {
                self.impls.push((open, self.t[open].close, ty));
            }
            if self.is(i, "struct")
                && let Some(name) = self.word(i + 1)
                && let Some(open) = self.find(i + 2, n, &["{", ";", "("], clock)
                && self.is(open, "{")
            {
                if self.structs.contains_key(name) {
                    self.duplicate_structs.insert(name);
                }
                // Preserve the name for ambiguity checks, but generic or
                // constrained fields do not establish concrete units.
                let fields = if open == i + 2 && self.t[i].parent.is_none() {
                    self.fields(open, clock)?
                } else {
                    Vec::new()
                };
                self.structs.insert(name, fields);
            }
            if self.is(i, "const")
                && let Some(name) = self.word(i + 1)
                && self.is(i + 2, ":")
                && let Some(eq) = self.find(i + 3, n, &["=", ";"], clock)
                && self.is(eq, "=")
                && let Some(end) = self.find(eq + 1, n, &[";"], clock)
            {
                let value = self.evaluate(eq + 1, end, &self.consts, clock);
                let entry = self.consts.entry(name).or_insert(value);
                if *entry != value {
                    *entry = None;
                }
            }
            i += 1;
        }
        Some(())
    }

    fn impl_type(&self, from: usize, open: usize, clock: &Clock<'_>) -> Option<&'a str> {
        let mut target = from;
        for item in clock.scan.iter(from..open) {
            let i = item.ok()?;
            if self.is(i, "for") {
                target = i + 1;
            }
            if self.is(i, "<") || self.is(i, "where") {
                return None;
            }
        }
        (target + 1 == open).then(|| self.word(target)).flatten()
    }

    fn simple_type(&self, mut start: usize, end: usize) -> Option<&'a str> {
        if self.is(start, "&") {
            start += 1;
            if self.is(start, "'") && self.word(start + 1).is_some() {
                start += 2;
            }
            start += usize::from(self.is(start, "mut"));
        }
        (start + 1 == end).then(|| self.word(start)).flatten()
    }

    fn fields(&self, open: usize, clock: &Clock<'_>) -> Option<Fields<'a>> {
        let mut out = Vec::new();
        let close = self.t[open].close;
        let mut j = open + 1;
        while j < close {
            if !clock.go() {
                return None;
            }
            if self.t[j].parent == Some(open) && self.word(j).is_some() && self.is(j + 1, ":") {
                let end = self.find(j + 2, close, &[","], clock).unwrap_or(close);
                clock
                    .scan
                    .charge_matches(end.saturating_sub(j + 2).saturating_mul(2))
                    .ok()?;
                let ty = self.texts(j + 2, end);
                let last = self.simple_type(j + 2, end).unwrap_or("");
                let standard = !self.std_shadowed
                    && (ty == ["std", "::", "time", "::", "Duration"]
                        || ty == ["Duration"] && self.std_duration);
                out.push((self.t[j].text, j, last, standard));
                j = end;
            }
            j = self.next(j);
        }
        Some(out)
    }

    /// A product or quotient of integer literals and known constants over `[a, b)`.
    fn evaluate(
        &self,
        a: usize,
        b: usize,
        consts: &BTreeMap<&str, Option<u64>>,
        clock: &Clock<'_>,
    ) -> Option<u64> {
        if a >= b || b - a > 15 || (b - a).is_multiple_of(2) {
            return None;
        }
        let mut value: Option<u64> = None;
        let mut op = "*";
        for item in clock.scan.iter((a..b).enumerate()) {
            let (n, j) = item.ok()?;
            let text = self.t[j].text;
            if n % 2 == 1 {
                if !matches!(text, "*" | "/") || self.t[j].kind != Kind::Punct {
                    return None;
                }
                op = text;
                continue;
            }
            let word = self.word(j)?;
            let k = integer(word).or_else(|| consts.get(word).copied().flatten())?;
            value = Some(match value {
                None => k,
                Some(v) if op == "*" => v.checked_mul(k)?,
                Some(v) => v.checked_div(k)?,
            });
        }
        value
    }

    fn factor(&self, j: usize) -> Option<(String, u64)> {
        let text = self.word(j)?;
        let value = integer(text).or_else(|| self.consts.get(text).copied().flatten())?;
        FACTORS.contains(&value).then(|| (text.to_owned(), value))
    }

    fn enclosing_fn(&self, k: usize) -> Option<&Fun> {
        self.fns
            .iter()
            .filter(|f| f.body.0 < k && k < f.body.1)
            .max_by_key(|f| f.body.0)
    }

    fn enclosing_impl(&self, k: usize) -> Option<&'a str> {
        self.impls
            .iter()
            .filter(|(o, c, _)| *o < k && k < *c)
            .max_by_key(|(o, _, _)| *o)
            .map(|(_, _, t)| *t)
    }
}

/// Every source of one resolution and the cross-file lookups on them.
struct World<'a, 'c> {
    files: Vec<Rust<'a>>,
    clock: &'c Clock<'c>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct At {
    path: String,
    line: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Op {
    multiplies: bool,
    name: String,
    value: u64,
}

impl<'a> World<'a, '_> {
    fn at(&self, file: usize, token: usize) -> At {
        At {
            path: self.files[file].path.to_owned(),
            line: self.files[file].line(token),
        }
    }

    /// The one declaration of struct `name`, if it is declared exactly once.
    fn decl(&self, name: &str) -> Option<(usize, &Fields<'a>)> {
        self.clock.scan.charge_matches(self.files.len()).ok()?;
        let mut found = self
            .files
            .iter()
            .enumerate()
            .filter(|(_, f)| f.structs.contains_key(name));
        let (file, rust) = found.next()?;
        (found.next().is_none() && !rust.duplicate_structs.contains(name))
            .then(|| (file, &rust.structs[name]))
    }

    fn field(&self, ty: &str, field: &str) -> Option<(usize, usize, String, bool)> {
        let (file, fields) = self.decl(ty)?;
        self.clock.scan.charge_matches(fields.len()).ok()?;
        let (_, at, field_type, standard) = fields.iter().find(|(n, ..)| *n == field)?;
        Some((file, *at, (*field_type).to_owned(), *standard))
    }

    fn is_struct(&self, name: &str) -> bool {
        self.decl(name).is_some()
    }

    /// The type spelling must still identify the unique declaration in this scope.
    /// Across files this reader supports only the defining crate's direct import.
    fn type_in_scope(&self, file: usize, at: usize, name: &str) -> Option<bool> {
        let (defining_file, _) = self.decl(name)?;
        let r = &self.files[file];
        let crate_name = self.files[defining_file]
            .path
            .rsplit_once("/src/")
            .and_then(|(prefix, _)| prefix.rsplit('/').next());
        let mut found = file == defining_file;
        for item in self.clock.scan.iter(r.t.iter().enumerate()) {
            let (i, token) = item.ok()?;
            if token.kind != Kind::Word
                || token.opaque
                || token.parent.is_some_and(|p| !(p < at && at < r.t[p].close))
            {
                continue;
            }
            if token.text == name
                && matches!(
                    r.word(i.wrapping_sub(1)),
                    Some("type" | "enum" | "union" | "trait" | "mod" | "as")
                )
            {
                return Some(false);
            }
            if token.text != "use" {
                continue;
            }
            let end = r.find(i + 1, r.t.len(), &[";"], self.clock)?;
            let direct = token.parent.is_none()
                && r.word(i + 1).is_some_and(|root| Some(root) == crate_name)
                && r.is(i + 2, "::")
                && r.word(i + 3) == Some(name)
                && end == i + 4;
            if direct {
                if found {
                    return Some(false);
                }
                found = true;
                continue;
            }
            let start = super::text::span_range(r.source, token.raw)?.start;
            let finish = super::text::span_range(r.source, r.t[end].raw)?.end;
            if syntax::name_shadowed(&r.source[start..finish], name, &self.clock.scan)? {
                return Some(false);
            }
        }
        Some(found)
    }

    /// The struct a value expression starting at `j` constructs: `T::...`, `match T::...`,
    /// `T { ... }` or a call of a same-file function whose return type names one struct.
    fn value_type(&self, file: usize, mut j: usize, end: usize) -> Option<String> {
        let r = &self.files[file];
        while j < end && (r.is(j, "&") || r.is(j, "mut") || r.is(j, "match")) {
            if !self.clock.go() {
                return None;
            }
            j += 1;
        }
        let first = r.word(j)?;
        if (r.is(j + 1, "::") || r.is(j + 1, "{")) && self.is_struct(first) {
            return Some(first.to_owned());
        }
        if r.is(j + 1, "(") {
            self.clock.scan.charge_matches(r.fns.len()).ok()?;
            let mut found = r.fns.iter().filter(|f| r.word(f.name) == Some(first));
            let f = found.next()?;
            if found.next().is_some() {
                return None;
            }
            self.clock
                .scan
                .charge_matches(f.ret.1.saturating_sub(f.ret.0))
                .ok()?;
            let mut names = (f.ret.0..f.ret.1)
                .filter_map(|k| r.word(k))
                .filter(|w| self.is_struct(w));
            let ty = names.next()?;
            return names.next().is_none().then(|| ty.to_owned());
        }
        None
    }

    /// The type of a local name at `k`: `self`, or exactly one binding in the enclosing function
    /// (one typed parameter or one top-level `let` before `k`). A shadowed, nested, closure or
    /// later binding is unresolved.
    fn local_type(&self, file: usize, k: usize, name: &str) -> Option<String> {
        let r = &self.files[file];
        self.clock.scan.charge_matches(r.fns.len()).ok()?;
        let f = r.enclosing_fn(k)?;
        if f.params.0 != f.name + 1 {
            return None;
        }
        if name == "self" {
            self.clock.scan.charge_matches(r.impls.len()).ok()?;
            return r.enclosing_impl(k).map(str::to_owned);
        }
        let mut bindings = Vec::new();
        let (open, close) = f.params;
        let mut j = open + 1;
        while j < close {
            if !self.clock.go() {
                return None;
            }
            if r.word(j) == Some(name) && r.is(j + 1, ":") {
                bindings.push((true, j));
            }
            j = r.next(j);
        }
        let mut has_pipe = false;
        for j in f.body.0..f.body.1 {
            if !self.clock.go() {
                return None;
            }
            has_pipe |= r.is(j, "|");
            if r.word(j) != Some(name) {
                continue;
            }
            if r.is(j.wrapping_sub(1), "let")
                || (r.is(j.wrapping_sub(1), "mut") && r.is(j.wrapping_sub(2), "let"))
            {
                bindings.push((false, j));
                continue;
            }
            // Refuse patterns and reassignments the simple binding reader cannot follow.
            if r.is(j.wrapping_sub(1), "|")
                || r.is(j + 1, "|")
                || r.is(j.wrapping_sub(1), "for")
                || r.is(j + 1, "=")
                || r.is(j + 1, "=>")
                || r.is(j + 1, "@")
                || r.grouped_binding(j, f.body.0, self.clock)?
            {
                return None;
            }
        }
        let [(parameter, at)] = bindings.as_slice() else {
            return None;
        };
        let at = *at;
        let keyword = if *parameter {
            None
        } else {
            Some(if r.is(at - 1, "mut") { at - 2 } else { at - 1 })
        };
        if let Some(keyword) = keyword
            && (at > k || r.t[keyword].parent != Some(f.body.0))
        {
            return None;
        }
        if has_pipe {
            let start = super::text::span_range(r.source, r.t[f.body.0].raw)?.end;
            let end = super::text::span_range(r.source, r.t[f.body.1].raw)?.start;
            let scan_body = |body: &str| syntax::name_shadowed(body, name, &self.clock.scan);
            let shadowed = if keyword.is_some() {
                // Retain both sides of the body. The accepted top-level let
                // is the only binding exempt from the shared shadow check.
                let proven = super::text::span_range(r.source, r.t[at].raw)?;
                scan_body(&r.source[start..proven.start])? || scan_body(&r.source[proven.end..end])?
            } else {
                scan_body(&r.source[start..end])?
            };
            if shadowed {
                return None;
            }
        }
        if *parameter {
            let end = r.find(at + 2, close, &[","], self.clock).unwrap_or(close);
            let ty = r.simple_type(at + 2, end)?;
            return self.is_struct(ty).then(|| ty.to_owned());
        }
        let eq = r.find(at + 1, f.body.1, &["=", ";"], self.clock)?;
        if r.is(at + 1, ":") {
            return r
                .simple_type(at + 2, eq)
                .filter(|w| self.is_struct(w))
                .map(str::to_owned);
        }
        if !r.is(eq, "=") {
            return None;
        }
        self.value_type(file, eq + 1, f.body.1)
    }

    /// The struct a field access `path.field` at token `k` (the field word) reads.
    fn receiver(&self, file: usize, k: usize) -> Option<String> {
        let r = &self.files[file];
        if k < 2 || !r.is(k - 1, ".") {
            return None;
        }
        // Words joined by `.` before the field, nearest first.
        let mut path = Vec::new();
        let mut dot = k - 1;
        loop {
            if !self.clock.go() || path.len() == 16 {
                return None;
            }
            let word = r.word(dot.checked_sub(1)?)?;
            path.push(word);
            match dot.checked_sub(2) {
                Some(before) if r.is(before, ".") => dot = before,
                _ => break,
            }
        }
        let start = k - 2 * path.len();
        // A receiver reached through `::`, a call or an index is unresolved.
        if start >= 1 && (r.is(start - 1, "::") || r.is(start - 1, ")") || r.is(start - 1, "]")) {
            return None;
        }
        path.reverse();
        let mut ty = self.local_type(file, k, path[0])?;
        if !self.type_in_scope(file, k, &ty)? {
            return None;
        }
        for step in self.clock.scan.iter(&path[1..]) {
            let (declaration, field_at, field_type, _) = self.field(&ty, step.ok()?)?;
            if !self.type_in_scope(declaration, field_at, &field_type)? {
                return None;
            }
            ty = field_type;
        }
        Some(ty)
    }

    /// The unit of `[a, b)` when it is `path.field` followed only by multiplications or
    /// divisions by unit factors, and the operations applied.
    fn propagate(
        &self,
        file: usize,
        a: usize,
        b: usize,
        field: &str,
        unit: Unit,
    ) -> Option<(Unit, Vec<Op>)> {
        let r = &self.files[file];
        let mut j = a;
        while j < b
            && r.word(j).is_some()
            && r.is(j + 1, ".")
            && r.word(j + 2).is_some()
            && !r.is(j + 3, "(")
        {
            if !self.clock.go() {
                return None;
            }
            j += 2;
        }
        if r.word(j) != Some(field) || j < a + 2 {
            return None;
        }
        j += 1;
        let mut scale = unit.scale();
        let mut ops = Vec::new();
        while j < b {
            if !self.clock.go() {
                return None;
            }
            let multiplies = if r.is(j, "*") {
                true
            } else if r.is(j, "/") {
                false
            } else {
                return None;
            };
            let (name, value) = r.factor(j + 1)?;
            scale = if multiplies {
                scale.is_multiple_of(value).then(|| scale / value)?
            } else {
                scale.checked_mul(value)?
            };
            ops.push(Op {
                multiplies,
                name,
                value,
            });
            j += 2;
        }
        Some((Unit::of(unit.time(), scale)?, ops))
    }

    /// Whether the `Duration` word at `j` names the standard type.
    fn standard_duration(&self, file: usize, j: usize) -> bool {
        let r = &self.files[file];
        !r.std_shadowed
            && r.word(j) == Some("Duration")
            && if r.is(j.wrapping_sub(1), "::") {
                j >= 4
                    && r.texts(j - 4, j) == ["std", "::", "time", "::"]
                    && !r.is(j.wrapping_sub(5), "::")
            } else {
                r.std_duration
            }
    }
}

/// The field chosen on the returned lines of the opened file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Field {
    name: String,
    /// The prompt identifier that chose it among several, which its producer must then name.
    linked: Option<String>,
}

fn candidates(rust: &Rust<'_>, seen: &BTreeSet<u32>, clock: &Clock<'_>) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for (j, token) in rust.t.iter().enumerate() {
        if !clock.go() {
            return None;
        }
        if token.kind != Kind::Word
            || !seen.contains(&token.line)
            || rust.is(j + 1, "(")
            || rust.is(j + 1, "!")
        {
            continue;
        }
        let name = token.text;
        let snake = name.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
        clock.scan.charge_matches(out.len()).ok()?;
        if snake && unit_of_name(name).is_some() && !out.iter().any(|n| n == name) {
            if out.len() == MAX_CANDIDATES {
                return None;
            }
            out.push(name.to_owned());
        }
    }
    Some(out)
}

/// One field from the returned lines: the only candidate, or the only one whose name stem is
/// contained in a prompt identifier.
fn choose(found: Vec<String>, identifiers: &[String], clock: &Clock<'_>) -> Option<Field> {
    if let [one] = found.as_slice() {
        return Some(Field {
            name: one.clone(),
            linked: None,
        });
    }
    let mut matches = Vec::new();
    for identifier in clock.scan.iter(identifiers) {
        let identifier = identifier.ok()?;
        let words: Vec<String> = identifier
            .to_ascii_lowercase()
            .split(['_', '-'])
            .map(str::to_owned)
            .collect();
        for name in clock.scan.iter(&found) {
            let name = name.ok()?;
            let stem = stem(name);
            if !stem.is_empty()
                && stem.iter().all(|w| words.contains(w))
                && !matches.iter().any(|(n, _)| n == name)
            {
                matches.push((name.clone(), identifier.clone()));
            }
        }
    }
    match matches.as_slice() {
        [(name, identifier)] => Some(Field {
            name: name.clone(),
            linked: Some(identifier.clone()),
        }),
        _ => None,
    }
}

#[derive(Debug)]
struct Producer {
    at: At,
    source: String,
    unit: Unit,
    helper: Option<String>,
    wrapper: Option<(At, Op)>,
    direct: Vec<Op>,
}

#[derive(Debug, Default)]
struct Facts {
    producer: Option<Producer>,
    written: Option<(At, String, Unit, Unit, Vec<Op>)>,
    parsed: Option<At>,
    consumers: Vec<At>,
    constant: Option<(At, u64)>,
    tests: Vec<(At, u64)>,
    durations: Vec<(At, Unit, Unit)>,
}

type Writer<'a> = (&'a str, usize, usize, usize);
type Parser<'a> = (&'a str, usize, String, String);

/// Writers `.arg("--flag").arg(<expr>)` outside macros: flag, literal token and the expression
/// range without a trailing `.to_string()` and one enclosing parenthesis.
fn writers<'a>(world: &World<'a, '_>, file: usize) -> Option<Vec<Writer<'a>>> {
    let r = &world.files[file];
    let mut out = Vec::new();
    for j in 0..r.t.len() {
        if !world.clock.go() {
            return None;
        }
        if r.test[j] || !(r.is(j, ".") && r.word(j + 1) == Some("arg") && r.is(j + 2, "(")) {
            continue;
        }
        let Some(name) = r.literal(j + 3).and_then(flag) else {
            continue;
        };
        if r.t[j + 2].close != j + 4 {
            continue;
        }
        let k = j + 5;
        if !(r.is(k, ".") && r.word(k + 1) == Some("arg") && r.is(k + 2, "(")) {
            continue;
        }
        let (mut a, mut b) = (k + 3, r.t[k + 2].close);
        if b >= a + 4
            && r.is(b - 4, ".")
            && r.word(b - 3) == Some("to_string")
            && r.is(b - 2, "(")
            && r.is(b - 1, ")")
        {
            b -= 4;
        }
        if r.is(a, "(") && r.t[a].close + 1 == b {
            (a, b) = (a + 1, b - 1);
        }
        out.push((name, j + 3, a, b));
    }
    Some(out)
}

/// Parser arms `"--flag" => local = ...` outside macros, with the one struct field that local
/// initializes in the same function (empty when it reaches none or several).
fn parsers<'a>(world: &World<'a, '_>, file: usize) -> Option<Vec<Parser<'a>>> {
    let r = &world.files[file];
    let mut out = Vec::new();
    for j in 0..r.t.len() {
        if !world.clock.go() {
            return None;
        }
        let Some(name) = r.literal(j).and_then(flag) else {
            continue;
        };
        if r.test[j] || !r.is(j + 1, "=>") {
            continue;
        }
        let local = r.word(j + 2).filter(|_| r.is(j + 3, "="));
        let mut targets = BTreeSet::new();
        if let (Some(local), Some(f)) = (local, r.enclosing_fn(j)) {
            if f.params.0 != f.name + 1 {
                return None;
            }
            for item in world.clock.scan.iter(f.body.0 + 1..f.body.1) {
                let at = item.ok()?;
                if r.word(at) == Some(local) && r.grouped_binding(at, f.body.0, world.clock)? {
                    return None;
                }
            }
            for open in f.body.0..f.body.1 {
                if !world.clock.go() {
                    return None;
                }
                let Some(ty) = r.word(open.wrapping_sub(1)).filter(|_| r.is(open, "{")) else {
                    continue;
                };
                let ty = if ty == "Self" {
                    r.enclosing_impl(open).unwrap_or("")
                } else {
                    ty
                };
                if !world.is_struct(ty)
                    || r.is(open.wrapping_sub(2), "::")
                    || !world.type_in_scope(file, open, ty)?
                {
                    continue;
                }
                let close = r.t[open].close;
                for x in open + 1..close {
                    if !world.clock.go() {
                        return None;
                    }
                    if r.t[x].parent == Some(open)
                        && r.word(x).is_some()
                        && (r.is(x - 1, "{") || r.is(x - 1, ","))
                    {
                        let reaches = (r.is(x + 1, ":") && r.word(x + 2) == Some(local))
                            || (r.word(x) == Some(local) && (r.is(x + 1, ",") || x + 1 == close));
                        if reaches {
                            targets.insert((ty.to_owned(), r.t[x].text.to_owned()));
                        }
                    }
                }
            }
        }
        // A parser of the flag that reaches no single field still counts, so it competes.
        let (ty, field) = match targets.into_iter().collect::<Vec<_>>().as_slice() {
            [(ty, field)] => (ty.clone(), field.clone()),
            _ => (String::new(), String::new()),
        };
        out.push((name, j, ty, field));
    }
    Some(out)
}

/// Non-test initializers of `ty.field` in struct literals of `ty` (or `Self` inside `impl ty`).
fn initializers(
    world: &World<'_, '_>,
    ty: &str,
    field: &str,
) -> Option<Vec<(usize, usize, usize)>> {
    let mut out = Vec::new();
    for entry in world.clock.scan.iter(world.files.iter().enumerate()) {
        let (file, r) = entry.ok()?;
        for open in 1..r.t.len() {
            if !world.clock.go() {
                return None;
            }
            if !r.is(open, "{") || r.test[open] {
                continue;
            }
            let Some(name) = r.word(open - 1) else {
                continue;
            };
            let named = if name == "Self" {
                r.enclosing_impl(open) == Some(ty)
            } else {
                name == ty
            };
            let header = open >= 2
                && (r.word(open - 2).is_some_and(|w| {
                    matches!(
                        w,
                        "struct" | "impl" | "enum" | "for" | "fn" | "mod" | "trait"
                    )
                }) || r.is(open - 2, "->"));
            if !named || header {
                continue;
            }
            if r.is(open.wrapping_sub(2), "::") || !world.type_in_scope(file, open, ty)? {
                return None;
            }
            let close = r.t[open].close;
            let mut j = open + 1;
            while j < close {
                if !world.clock.go() {
                    return None;
                }
                if r.t[j].parent == Some(open)
                    && r.word(j) == Some(field)
                    && (r.is(j - 1, "{") || r.is(j - 1, ","))
                {
                    if r.is(j + 1, ":") {
                        let end = r.find(j + 2, close, &[","], world.clock).unwrap_or(close);
                        out.push((file, j + 2, end));
                    } else {
                        out.push((file, j, j + 1));
                    }
                }
                j = r.next(j);
            }
            if out.len() > MAX_ENDPOINTS {
                return None;
            }
        }
    }
    Some(out)
}

/// The conversion of the uniquely resolved helper `name` in `file`, only when its whole return
/// expression is `parameter * CONSTANT` (or `CONSTANT * parameter`) with exactly `expected`.
fn helper_conversion(
    world: &World<'_, '_>,
    file: usize,
    name: &str,
    expected: u64,
) -> Option<(usize, Op)> {
    let r = &world.files[file];
    let mut found = Vec::new();
    for f in &r.fns {
        if !world.clock.go() {
            return None;
        }
        if r.word(f.name) == Some(name) {
            let param =
                (f.params.0 + 1..f.params.1).find(|&j| r.word(j).is_some() && r.is(j + 1, ":"))?;
            found.push((r.t[param].text, f.body.0 + 1, f.body.1));
        }
    }
    for j in 0..r.t.len().saturating_sub(4) {
        if !world.clock.go() {
            return None;
        }
        if r.is(j, "let") && r.word(j + 1) == Some(name) && r.is(j + 2, "=") && r.is(j + 3, "|") {
            let end_pipe = (j + 4..r.t.len().min(j + 64)).find(|&k| r.is(k, "|"))?;
            let param = r.word(j + 4)?;
            let mut start = end_pipe + 1;
            if r.is(start, "->") {
                start = r.find(start, r.t.len(), &["{"], world.clock)?;
            }
            let (a, b) = if r.is(start, "{") {
                (start + 1, r.t[start].close)
            } else {
                (start, r.find(start, r.t.len(), &[";"], world.clock)?)
            };
            found.push((param, a, b));
        }
    }
    let [(param, a, b)] = found.as_slice() else {
        return None;
    };
    if b - a != 3 || !r.is(a + 1, "*") {
        return None;
    }
    let at = if r.word(*a) == Some(*param) {
        a + 2
    } else if r.word(a + 2) == Some(*param) {
        *a
    } else {
        return None;
    };
    let (factor, value) = r.factor(at)?;
    (integer(&factor).is_none() && value == expected).then_some((
        at,
        Op {
            multiplies: true,
            name: factor,
            value,
        },
    ))
}

/// Values that test assertions pin for `field` of one of `types`, cited only as values.
fn test_values(world: &World<'_, '_>, types: &[String], field: &str) -> Option<Vec<(At, u64)>> {
    let mut out = Vec::new();
    for entry in world.clock.scan.iter(world.files.iter().enumerate()) {
        let (file, r) = entry.ok()?;
        for function in world.clock.scan.iter(&r.fns) {
            let f = function.ok()?;
            if !r.test[f.name] {
                continue;
            }
            let mut j = f.body.0 + 1;
            while j < f.body.1 {
                if !world.clock.go() {
                    return None;
                }
                if r.is(j, "assert_eq") && r.is(j + 1, "!") && r.is(j + 2, "(") {
                    let close = r.t[j + 2].close;
                    if let Some(comma) = r.find(j + 3, close, &[","], world.clock) {
                        let end = r
                            .find(comma + 1, close, &[","], world.clock)
                            .unwrap_or(close);
                        for ((a, b), (c, d)) in [
                            ((j + 3, comma), (comma + 1, end)),
                            ((comma + 1, end), (j + 3, comma)),
                        ] {
                            if b == a + 3
                                && r.is(a + 1, ".")
                                && r.word(a + 2) == Some(field)
                                && let Some(value) = r.evaluate(c, d, &r.consts, world.clock)
                                && world
                                    .local_type(file, a, r.t[a].text)
                                    .is_some_and(|t| types.contains(&t))
                            {
                                out.push((world.at(file, a + 2), value));
                            }
                            for k in a..b {
                                if !world.clock.go() {
                                    return None;
                                }
                                if !(r.is(k, "{")
                                    && r.word(k.wrapping_sub(1))
                                        .is_some_and(|w| types.iter().any(|t| t == w)))
                                {
                                    continue;
                                }
                                let close = r.t[k].close;
                                for x in k + 1..close {
                                    if !world.clock.go() {
                                        return None;
                                    }
                                    if r.t[x].parent == Some(k)
                                        && r.word(x) == Some(field)
                                        && r.is(x + 1, ":")
                                    {
                                        let end = r
                                            .find(x + 2, close, &[","], world.clock)
                                            .unwrap_or(close);
                                        if let Some(value) =
                                            r.evaluate(x + 2, end, &r.consts, world.clock)
                                        {
                                            out.push((world.at(file, x), value));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    j = close;
                }
                if out.len() >= MAX_TESTS {
                    out.truncate(MAX_TESTS);
                    return Some(out);
                }
                j += 1;
            }
        }
    }
    Some(out)
}

fn analyze(world: &World<'_, '_>, seen: &BTreeSet<u32>, field: &Field) -> Option<(Unit, Facts)> {
    let clock = world.clock;
    let name = field.name.as_str();
    clock.enter("touched").then_some(())?;
    let r = &world.files[0];
    let mut touched = BTreeSet::new();
    for j in 0..r.t.len() {
        if !clock.go() {
            return None;
        }
        if r.word(j) == Some(name) && !r.test[j] && seen.contains(&r.line(j)) {
            if let Some(ty) = world.receiver(0, j) {
                touched.insert(ty);
            } else {
                for declaration in clock.scan.iter(&r.structs) {
                    let (ty, fields) = declaration.ok()?;
                    for field in clock.scan.iter(fields) {
                        let (field, at, ..) = field.ok()?;
                        if *field == name && *at == j {
                            touched.insert((*ty).to_owned());
                        }
                    }
                }
            }
        }
    }
    let touched: Vec<String> = touched.into_iter().collect();
    let [read_type] = touched.as_slice() else {
        return None;
    };
    let unit = |ty: &str| -> Option<Unit> {
        let (_, _, _, standard) = world.field(ty, name)?;
        (!standard).then(|| unit_of_name(name)).flatten()
    };
    let u = unit(read_type)?;

    // Exactly one connected sender and receiver, joined by one literal flag.
    clock.enter("endpoints").then_some(())?;
    let mut all_writers = Vec::new();
    let mut all_parsers = Vec::new();
    for file in clock.scan.iter(0..world.files.len()) {
        let file = file.ok()?;
        let sender = writers(world, file)?;
        let receiver = parsers(world, file)?;
        let count = sender.len() + receiver.len();
        clock.scan.charge_matches(count).ok()?;
        if all_writers.len() + sender.len() > MAX_ENDPOINTS
            || all_parsers.len() + receiver.len() > MAX_ENDPOINTS
        {
            return None;
        }
        all_writers.extend(sender.into_iter().map(|w| (file, w)));
        all_parsers.extend(receiver.into_iter().map(|p| (file, p)));
    }
    let mut sending = Vec::new();
    for writer in clock.scan.iter(&all_writers) {
        let (file, (flag_name, lit, a, b)) = writer.ok()?;
        clock.scan.charge_matches(b.saturating_sub(*a)).ok()?;
        let r = &world.files[*file];
        let Some(k) = (*a..*b).find(|&k| r.word(k) == Some(name) && r.is(k.wrapping_sub(1), "."))
        else {
            continue;
        };
        // A writer of this field whose receiver does not resolve refuses the whole hint.
        sending.push((*file, *flag_name, *lit, *a, *b, world.receiver(*file, k)?));
    }
    clock
        .scan
        .charge_matches(2 * all_parsers.len() + all_writers.len())
        .ok()?;
    let receiving: Vec<_> = all_parsers
        .iter()
        .filter(|(_, (_, _, _, f))| f == name)
        .collect();
    let ([(w_file, flag_name, lit, a, b, sender)], [(p_file, (p_flag, p_at, receiver, _))]) =
        (sending.as_slice(), receiving.as_slice())
    else {
        return None;
    };
    if p_flag != flag_name
        || all_writers
            .iter()
            .filter(|(_, w)| w.0 == *flag_name)
            .count()
            != 1
        || all_parsers
            .iter()
            .filter(|(_, p)| p.0 == *flag_name)
            .count()
            != 1
        || !(read_type == sender || read_type == receiver)
    {
        return None;
    }
    let flag_unit = unit_of_name(flag_name)?;
    if unit(sender)? != u || unit(receiver)? != u {
        return None;
    }
    let mut facts = Facts::default();
    let (written_as, ops) = world
        .propagate(*w_file, *a, *b, name, u)
        .map_or((None, Vec::new()), |(w, o)| (Some(w), o));
    facts.written = Some((
        world.at(*w_file, *lit),
        format!("--{flag_name}"),
        flag_unit,
        written_as.unwrap_or(flag_unit),
        ops,
    ));
    facts.parsed = Some(world.at(*p_file, *p_at));
    let mut types = vec![sender.clone()];
    if receiver != sender {
        types.push(receiver.clone());
    }

    // Exactly one producer of the sending field; at most one constant default is cited.
    clock.enter("producers").then_some(())?;
    let inits = initializers(world, sender, name)?;
    let mut constants = Vec::new();
    let mut producers = Vec::new();
    for init in clock.scan.iter(&inits) {
        let &(file, a, z) = init.ok()?;
        let r = &world.files[file];
        match r.evaluate(a, z, &r.consts, clock) {
            Some(value) => constants.push((world.at(file, a), value)),
            None => producers.push((file, a, z)),
        }
    }
    if let [(at, value)] = constants.as_slice() {
        facts.constant = Some((at.clone(), *value));
    }
    let [(file, a, z)] = producers.as_slice() else {
        return None;
    };
    let (file, a, z) = (*file, *a, *z);
    let r = &world.files[file];
    clock.scan.charge_matches(z.saturating_sub(a)).ok()?;
    let envs: BTreeSet<&str> = (a..z)
        .filter_map(|k| r.literal(k))
        .filter(|l| env_like(l) && unit_of_name(l).is_some())
        .collect();
    let [env] = envs.into_iter().collect::<Vec<_>>()[..] else {
        return None;
    };
    if field.linked.as_deref().is_some_and(|l| l != env) {
        return None;
    }
    let source_unit = unit_of_name(env)?;
    let helper = r
        .word(a)
        .filter(|_| r.is(a + 1, "("))
        .filter(|h| !NOT_CALLS.contains(h));
    let wrapper = helper.and_then(|h| {
        let up = source_unit.time() == u.time() && source_unit.scale() > u.scale();
        let expected = up.then(|| source_unit.scale() / u.scale())?;
        helper_conversion(world, file, h, expected).map(|(at, op)| (world.at(file, at), op))
    });
    let mut direct = Vec::new();
    if helper.is_some() {
        let mut k = r.t[a + 1].close + 1;
        while k < z {
            if !clock.go() {
                return None;
            }
            if r.is(k, "?") {
                k += 1;
            } else if r.is(k, "*")
                && let Some((n, v)) = r.factor(k + 1)
            {
                direct.push(Op {
                    multiplies: true,
                    name: n,
                    value: v,
                });
                k += 2;
            } else {
                direct.clear();
                break;
            }
        }
    }
    // A standard Duration field read through an accessor into this one.
    clock.scan.charge_matches(z.saturating_sub(a)).ok()?;
    if let Some(k) = (a..z).find(|&k| {
        r.is(k, ".")
            && r.word(k + 1)
                .is_some_and(|m| DURATION_ACCESSORS.iter().any(|(n, _)| *n == m))
            && r.is(k + 2, "(")
    }) && r.t[k + 2].close + 1 == z
        && let Some(member) = r.word(k - 1)
        && let Some(owner) = world.receiver(file, k - 1)
        && world
            .field(&owner, member)
            .is_some_and(|(.., standard)| standard)
        && let Some((_, accessor)) = DURATION_ACCESSORS
            .iter()
            .find(|(n, _)| Some(*n) == r.word(k + 1))
        && *accessor != u
    {
        facts.durations.push((world.at(file, k + 1), *accessor, u));
    }
    facts.producer = Some(Producer {
        at: world.at(file, a),
        source: env.to_owned(),
        unit: source_unit,
        helper: helper.map(str::to_owned),
        wrapper,
        direct,
    });

    // Consumers: resolved accesses used as a call argument or compared.
    clock.enter("consumers").then_some(())?;
    let mut consumers: Vec<(bool, At)> = Vec::new();
    'files: for entry in clock.scan.iter(world.files.iter().enumerate()) {
        let (file, r) = entry.ok()?;
        for k in 0..r.t.len() {
            if !clock.go() {
                return None;
            }
            if r.test[k]
                || r.word(k) != Some(name)
                || !r.is(k.wrapping_sub(1), ".")
                || inits.iter().any(|&(f, a, z)| f == file && a <= k && k < z)
            {
                continue;
            }
            let Some(ty) = world.receiver(file, k) else {
                continue;
            };
            if !types.contains(&ty) {
                continue;
            }
            let at = world.at(file, k);
            if facts.written.as_ref().is_some_and(|w| w.0 == at) {
                continue;
            }
            if let Some(open) = r.t[k].parent
                && r.is(open, "(")
                && let Some(ctor) = r.word(open - 1)
                && r.is(open.wrapping_sub(2), "::")
                && world.standard_duration(file, open.wrapping_sub(3))
                && let Some((_, ctor_unit)) = DURATION_CTORS.iter().find(|(n, _)| *n == ctor)
                && let Some((after, _)) = world.propagate(file, open + 1, r.t[open].close, name, u)
                && after != *ctor_unit
                && facts.durations.len() < MAX_SITES
            {
                facts.durations.push((at.clone(), *ctor_unit, after));
            }
            let call = r.t[k].parent.is_some_and(|open| {
                r.is(open, "(")
                    && r.word(open.wrapping_sub(1))
                        .is_some_and(|w| !NOT_CALLS.contains(&w))
            });
            let mut start = k;
            while start >= 2 && r.is(start - 1, ".") && r.word(start - 2).is_some() {
                clock.scan.charge_matches(1).ok()?;
                start -= 2;
            }
            let angle = |x: usize| r.is(x, "<") || r.is(x, ">");
            // The token pass splits `>=` into `>` and `=`.
            let compared = angle(k + 1)
                || (start >= 1 && angle(start - 1))
                || (start >= 2 && r.is(start - 1, "=") && angle(start - 2));
            if (call || compared) && !consumers.iter().any(|(_, c)| *c == at) {
                consumers.push((ty == *receiver && receiver != sender, at));
            }
            if consumers.len() >= 4 * MAX_SITES {
                break 'files;
            }
        }
    }
    consumers.sort_by_key(|(receiving_side, _)| !receiving_side);
    facts.consumers = consumers
        .into_iter()
        .map(|(_, at)| at)
        .take(MAX_SITES)
        .collect();
    clock.enter("tests").then_some(())?;
    facts.tests = test_values(world, &types, name)?;
    (!clock.stopped()).then_some((u, facts))
}

/// A guarded identifier, flag or value inside a code span.
fn code(text: &mut FactText, kind: TokenKind, value: &str) -> Option<()> {
    text.literal("`")?;
    text.push(&render_token(kind, value)?)?;
    text.literal("`")
}

fn number(text: &mut FactText, value: u64) -> Option<()> {
    let value = value.to_string();
    text.push(&render_token(TokenKind::Value, &value)?)
}

fn render(field: &Field, u: Unit, facts: &Facts, wording: &Wording) -> Option<FactText> {
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    };
    let cite = |text: &mut FactText, at: &At| -> Option<()> {
        let anchor = LineAnchor {
            first: u64::from(at.line),
            through: None,
            outside: true,
        };
        text.push(&render_citation(&at.path, Some(anchor), style)?)
    };
    let producer = facts
        .producer
        .as_ref()
        .filter(|p| p.unit.time() == u.time())?;
    let (written_at, flag_name, flag_unit, written_as, writer_ops) = facts.written.as_ref()?;
    let parsed = facts.parsed.as_ref()?;
    let known = facts.constant.is_some() || !facts.tests.is_empty();
    // Every identifier that can be rendered passes the credential-segment guard as well as the
    // shared token guard below.
    let mut names = vec![
        field.name.as_str(),
        producer.source.as_str(),
        flag_name.as_str(),
    ];
    names.extend(producer.helper.as_deref());
    names.extend(producer.wrapper.iter().map(|(_, op)| op.name.as_str()));
    names.extend(producer.direct.iter().map(|op| op.name.as_str()));
    names.extend(writer_ops.iter().map(|op| op.name.as_str()));
    if !known || facts.consumers.is_empty() || !names.into_iter().all(safe_name) {
        return None;
    }
    let mut t = FactText::new(wording.max_bytes);
    t.literal("Unit path")?;
    if wording.prefix {
        t.literal(" (AIRK, read from the working folder)")?;
    }
    t.literal(" for ")?;
    code(&mut t, TokenKind::Identifier, &field.name)?;
    t.literal(" (")?;
    t.literal(u.name())?;
    t.literal("):\n- producer: ")?;
    cite(&mut t, &producer.at)?;
    t.literal(" sets it from ")?;
    code(&mut t, TokenKind::Identifier, &producer.source)?;
    t.literal(" (")?;
    t.literal(producer.unit.name())?;
    t.literal(")")?;
    if let Some(helper) = &producer.helper {
        t.literal(" through ")?;
        code(&mut t, TokenKind::Identifier, helper)?;
    }
    t.literal(".")?;
    if let Some((at, op)) = &producer.wrapper {
        t.literal("\n- conversion: ")?;
        cite(&mut t, at)?;
        t.literal(" multiplies by ")?;
        code(&mut t, TokenKind::Identifier, &op.name)?;
        t.literal(" (")?;
        number(&mut t, op.value)?;
        t.literal(").")?;
    }
    t.literal("\n- boundary: command-line argument ")?;
    code(&mut t, TokenKind::Value, flag_name)?;
    t.literal(" (")?;
    t.literal(flag_unit.name())?;
    t.literal("), written at ")?;
    cite(&mut t, written_at)?;
    t.literal(", parsed at ")?;
    cite(&mut t, parsed)?;
    t.literal(".\n- consumer: ")?;
    for (index, at) in facts.consumers.iter().enumerate() {
        if index > 0 {
            t.literal("; ")?;
        }
        cite(&mut t, at)?;
        t.literal(" (")?;
        t.literal(u.name())?;
        t.literal(")")?;
    }
    t.literal(".\n- known value: ")?;
    let mut first = true;
    if let Some((at, value)) = &facts.constant {
        cite(&mut t, at)?;
        t.literal(" = ")?;
        number(&mut t, *value)?;
        t.literal(" ")?;
        t.literal(u.name())?;
        first = false;
    }
    for (at, value) in &facts.tests {
        if !first {
            t.literal("; ")?;
        }
        first = false;
        t.literal("a test pins ")?;
        number(&mut t, *value)?;
        t.literal(" at ")?;
        cite(&mut t, at)?;
    }
    t.literal(".")?;
    if written_as != flag_unit {
        t.literal("\n- mismatch: ")?;
        cite(&mut t, written_at)?;
        match writer_ops.as_slice() {
            [op] => {
                t.literal(if op.multiplies {
                    " multiplies "
                } else {
                    " divides "
                })?;
                code(&mut t, TokenKind::Identifier, &field.name)?;
                t.literal(" (")?;
                t.literal(u.name())?;
                t.literal(") by ")?;
                code(&mut t, TokenKind::Identifier, &op.name)?;
            }
            _ => {
                t.literal(" writes ")?;
                code(&mut t, TokenKind::Identifier, &field.name)?;
                t.literal(" as ")?;
                t.literal(written_as.name())?;
            }
        }
        t.literal(" although ")?;
        code(&mut t, TokenKind::Value, flag_name)?;
        t.literal(" is in ")?;
        t.literal(flag_unit.name())?;
        t.literal(".")?;
    }
    for (at, read_as, actual) in facts.durations.iter().take(MAX_SITES) {
        t.literal("\n- mismatch: ")?;
        cite(&mut t, at)?;
        t.literal(" reads ")?;
        code(&mut t, TokenKind::Identifier, &field.name)?;
        t.literal(" (")?;
        t.literal(actual.name())?;
        t.literal(") as ")?;
        t.literal(read_as.name())?;
        t.literal(".")?;
    }
    if let Some((at, _)) = &producer.wrapper {
        if !producer.direct.is_empty() {
            t.literal("\n- mismatch: ")?;
            cite(&mut t, &producer.at)?;
            t.literal(" converts again after ")?;
            code(&mut t, TokenKind::Identifier, producer.helper.as_deref()?)?;
            t.literal(" already converted at ")?;
            cite(&mut t, at)?;
            t.literal(".")?;
        }
        t.literal("\n- already converted at ")?;
        cite(&mut t, at)?;
        t.literal("; a second conversion would apply it twice.")?;
    }
    Some(t)
}

struct Prepared {
    fact: VerifiedFact,
}

/// The index search for the follow-up files, run inside the resolution's one gate admission.
type Search = Box<dyn FnOnce(&str, &AtomicBool) -> Option<Vec<String>> + Send>;

/// One resolution's inputs.
struct Job {
    root: PathBuf,
    read: String,
    observed: Vec<Observation>,
    identifiers: Vec<String>,
    search: Search,
    wording: Wording,
    deadline: std::time::Instant,
    /// Test seam: cancel on the first step of this stage.
    cancel_in: Option<&'static str>,
    /// Test seam: runs after every file is read and before the analysis.
    between: Option<fn(&Path)>,
}

/// One resolution outside a `Resolution` admission: tests and the compatibility runner.
#[cfg(test)]
fn resolve(job: Job, cancel: &AtomicBool) -> Option<Prepared> {
    resolve_within(
        job,
        &ScanBudget::new(StopToken::new(cancel, None), SCAN_LIMITS),
    )
}

/// The whole resolution under one admission: selection, index search and analysis. Every file
/// read and follow-up candidate is charged to `scan`; an exhausted budget delivers nothing.
fn resolve_within(job: Job, scan: &ScanBudget<'_>) -> Option<Prepared> {
    let cancel = scan.token().flag();
    let clock = Clock::new(cancel, job.deadline, job.cancel_in);
    clock.enter("select").then_some(())?;
    let mut evidence = Evidence::open(&job.root, scan.token(), READ_LIMITS).ok()?;
    let opened = evidence.load(&job.read).ok()??;
    scan.charge_bytes(opened.len()).ok()?;
    let seen = generated::observed_lines_bounded(&opened, &job.observed, &clock.scan)?;
    let field = {
        let rust = Rust::parse(&job.read, &opened, &clock)?;
        choose(candidates(&rust, &seen, &clock)?, &job.identifiers, &clock)?
    };
    if !safe_name(&field.name) || !clock.enter("search") {
        return None;
    }
    let follow = (job.search)(&field.name, cancel)?;
    clock.enter("load").then_some(())?;
    let mut texts = vec![(job.read.clone(), opened)];
    for path in scan.iter(
        follow
            .iter()
            .filter(|p| **p != job.read)
            .take(MAX_FOLLOW_UPS),
    ) {
        let path = path.ok()?;
        if !clock.go() {
            return None;
        }
        // Any refused, over-budget or changed read fails the whole resolution.
        if let Some(text) = evidence.load(path).ok()? {
            scan.charge_bytes(text.len()).ok()?;
            texts.push((path.clone(), text));
        }
    }
    if let Some(between) = job.between {
        between(&job.root);
    }
    clock.enter("parse").then_some(())?;
    let mut parsed = Vec::new();
    for item in clock.scan.iter(&texts) {
        let (path, text) = item.ok()?;
        parsed.push(Rust::parse(path, text, &clock)?);
    }
    let world = World {
        files: parsed,
        clock: &clock,
    };
    let (u, facts) = analyze(&world, &seen, &field)?;
    let text = render(&field, u, &facts, &job.wording)?;
    if clock.stopped() {
        return None;
    }
    let fact = text.finish(evidence.verify_cited(&job.root)?)?;
    Some(Prepared { fact })
}

/// Rust paths the index's lexical hits name, in hit order.
fn search_paths(
    response: &airk_core::service::ControlResponse,
    read: &str,
    scan: &ScanBudget<'_>,
) -> Option<Vec<String>> {
    fn walk(
        value: &Value,
        read: &str,
        out: &mut Vec<String>,
        depth: usize,
        scan: &ScanBudget<'_>,
    ) -> Option<()> {
        scan.charge_matches(1).ok()?;
        if depth > 16 {
            return None;
        }
        match value {
            Value::Object(map) => {
                for item in scan.iter(map) {
                    let (key, value) = item.ok()?;
                    if key == "hits" {
                        let hits = value.as_array()?;
                        if hits.len() > SEARCH_LIMIT as usize {
                            return None;
                        }
                        for hit in scan.iter(hits) {
                            if let Some(path) =
                                hit.ok()?.pointer("/citation/path").and_then(Value::as_str)
                                && is_rust(path)
                                && safe_path(path)
                                && path != read
                                && out.len() < MAX_FOLLOW_UPS
                                && !out.iter().any(|seen| seen == path)
                            {
                                out.push(path.to_owned());
                            }
                        }
                    } else {
                        walk(value, read, out, depth + 1, scan)?;
                    }
                }
            }
            Value::Array(items) => {
                for item in scan.iter(items) {
                    walk(item.ok()?, read, out, depth + 1, scan)?;
                }
            }
            _ => {}
        }
        Some(())
    }
    let airk_core::service::ControlResponse::ToolResult { result } = response else {
        return Some(Vec::new());
    };
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return Some(Vec::new());
    }
    let mut paths = Vec::new();
    for part in scan.iter(
        result
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten(),
    ) {
        if let Some(text) = part.ok()?.get("text").and_then(Value::as_str) {
            scan.charge_bytes(text.len()).ok()?;
            let value = serde_json::from_str::<Value>(text).ok()?;
            walk(&value, read, &mut paths, 0, scan)?;
        }
    }
    Some(paths)
}

/// Whether this event may start a resolution: the switch, an open request and a Rust read.
fn admitted(settings: &AssistSettings, requested: bool, returned: &[Observation]) -> bool {
    settings.fact_unit_boundaries
        && requested
        && returned
            .iter()
            .any(|o| is_rust(&o.path) && safe_path(&o.path))
}

pub(in crate::service_runtime::agent_hooks) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let (identifiers, slot_id) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let slot = hooks.sessions.task_slot(cx.key, TaskKind::UnitFix, root);
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket)
            || !admitted(cx.s, slot.is_some(), returned)
        {
            return None;
        }
        let slot = slot?;
        let TaskPayload::UnitFix(identifiers) = slot.payload else {
            return None;
        };
        (identifiers.clone(), slot.id)
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let read = returned
        .iter()
        .find(|o| is_rust(&o.path) && safe_path(&o.path))?
        .path
        .clone();
    let observed: Vec<Observation> = returned
        .iter()
        .filter(|o| o.path == read)
        .cloned()
        .collect();
    let Ok(mut resolution) = Resolution::begin(
        &gate,
        format!("{:?}", cx.key),
        deadline,
        super::budget::FALLBACK_RESERVE,
    ) else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let cutoff = resolution.deadline();
    // The lexical search runs on this runtime from inside the one blocking admission, bounded by
    // the resolution's cutoff.
    let (state, index_name, runtime, search_read) = (
        cx.state.clone(),
        index.to_owned(),
        tokio::runtime::Handle::current(),
        read.clone(),
    );
    let search: Search = Box::new(move |name: &str, cancel: &AtomicBool| {
        let mut arguments = Map::new();
        arguments.insert("query".into(), json!(name));
        arguments.insert("mode".into(), json!("lexical"));
        arguments.insert("limit".into(), json!(SEARCH_LIMIT));
        arguments.insert("max_bytes".into(), json!(8192));
        arguments.insert("verification".into(), json!("off"));
        let call = open_call(&index_name, "airk_search", arguments);
        let response = runtime
            .block_on(tokio::time::timeout_at(
                cutoff,
                open_reads::response(&state, call),
            ))
            .ok()?;
        let scan = ScanBudget::new(
            StopToken::new(cancel, Some(cutoff)),
            ScanLimits {
                matches: 4096,
                bytes: 128 * 1024,
            },
        );
        search_paths(&response, &search_read, &scan)
    });
    let job = Job {
        root: Path::new(root).to_owned(),
        read,
        observed,
        identifiers,
        search,
        wording: cx.wording,
        deadline: cutoff.into_std(),
        cancel_in: None,
        between: None,
    };
    let Ok(Some(prepared)) = resolution
        .blocking(SCAN_LIMITS, move |scan| resolve_within(job, scan))
        .await
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let digest = framed_digest(
        b"unit-boundary/1",
        &[
            index.as_bytes(),
            prepared.fact.root().as_os_str().as_encoded_bytes(),
            prepared.fact.text().as_bytes(),
        ],
    );
    let fact = format!("units:{digest}");
    let reply = admit_after_read(cx, &fact, prepared.fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::UnitFix, root)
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
